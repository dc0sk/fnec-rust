// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// Contract tests for the `fnec sweep --resonance` subcommand (PH3-CHK-008).
//
// VERIFIES: FR-010 (resonance targeting; the convergence study is converge_contract.rs)
//
// Test 1 — worked example converges:
//   Uses examples/resonance-search.nec.toml to search for the resonant
//   half-length of a 14.2 MHz dipole.  Accepts CONVERGED true and a final
//   Z_IM value within 0.5 Ω of zero.
//
// Test 2 — root-not-bracketed error path:
//   Provides a search range where z_im does not change sign (lo and hi both
//   produce positive reactance for a short dipole driven well below resonance).
//   Expects a non-zero exit code and a diagnostic on stderr.
//
// Test 3 — missing --resonance flag:
//   Runs `fnec sweep` with no flags; expects exit code 2 and usage hint.

use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

mod common;

fn temp_nec_toml(prefix: &str, body: &str) -> common::TempDeck {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock before UNIX_EPOCH")
        .as_nanos();
    common::TempDeck::new(&format!("fnec-res-{prefix}-{ts}.nec.toml"), body)
}

/// Extract the value of a named field from the structured output block.
///
/// Requires the field name to appear as a complete word (followed by a space).
/// For example, given stdout containing "CONVERGED true\n",
/// `field_value("CONVERGED", stdout)` returns `Some("true")` and does NOT
/// match the `"CONVERGED_VALUE ..."` line.
fn field_value<'a>(field: &str, stdout: &'a str) -> Option<&'a str> {
    let prefix = format!("{field} ");
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(prefix.as_str()) {
            return Some(rest.trim());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Test 1: worked example converges within tolerance
// ---------------------------------------------------------------------------

#[test]
fn resonance_search_worked_example_converges() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let example_path = workspace_root.join("examples/resonance-search.nec.toml");

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("sweep")
        .arg("--resonance")
        .arg(&example_path)
        .output()
        .unwrap_or_else(|e| panic!("failed to run fnec sweep --resonance: {e}"));

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        output.status.success(),
        "fnec sweep --resonance exited non-zero\nstderr: {stderr}\nstdout: {stdout}"
    );

    // Output must contain the structured result header.
    assert!(
        stdout.contains("RESONANCE_SEARCH_RESULT\n"),
        "missing RESONANCE_SEARCH_RESULT header\nstdout: {stdout}"
    );

    // Must report the searched variable.
    let var_field = field_value("VAR", &stdout);
    assert_eq!(
        var_field,
        Some("HALF_LEN"),
        "VAR field mismatch\nstdout: {stdout}"
    );

    // Must report convergence.
    let converged = field_value("CONVERGED", &stdout);
    assert_eq!(
        converged,
        Some("true"),
        "CONVERGED field should be 'true'\nstdout: {stdout}"
    );

    // The value moves with the basis, so the result names the one it was found in.
    assert_eq!(
        field_value("HALLEN_BASIS", &stdout),
        Some("linear"),
        "{stdout}"
    );

    // Final reactance must be within 0.5 Ω of zero.
    let z_im_str = field_value("Z_IM", &stdout)
        .unwrap_or_else(|| panic!("Z_IM field missing\nstdout: {stdout}"));
    let z_im: f64 = z_im_str
        .parse()
        .unwrap_or_else(|_| panic!("Z_IM not a float: '{z_im_str}'\nstdout: {stdout}"));
    assert!(
        z_im.abs() <= 0.5,
        "Z_IM = {z_im:.4} Ω exceeds 0.5 Ω tolerance\nstdout: {stdout}"
    );

    // Converged value should be a plausible dipole half-length near 5.19 m.
    let val_str = field_value("CONVERGED_VALUE", &stdout)
        .unwrap_or_else(|| panic!("CONVERGED_VALUE field missing\nstdout: {stdout}"));
    let val: f64 = val_str
        .parse()
        .unwrap_or_else(|_| panic!("CONVERGED_VALUE not a float: '{val_str}'\nstdout: {stdout}"));
    assert!(
        (4.5..=6.0).contains(&val),
        "CONVERGED_VALUE {val:.4} m outside plausible [4.5, 6.0] range\nstdout: {stdout}"
    );

    // Iteration count should be reported and reasonable.
    let iters_str = field_value("ITERATIONS", &stdout)
        .unwrap_or_else(|| panic!("ITERATIONS field missing\nstdout: {stdout}"));
    let iters: usize = iters_str
        .parse()
        .unwrap_or_else(|_| panic!("ITERATIONS not an integer: '{iters_str}'\nstdout: {stdout}"));
    assert!(
        (1..=52).contains(&iters),
        "ITERATIONS {iters} outside plausible [1, 52] range\nstdout: {stdout}"
    );
}

// ---------------------------------------------------------------------------
// Test 2: root not bracketed → non-zero exit with diagnostic on stderr
// ---------------------------------------------------------------------------

#[test]
fn resonance_search_unbounded_range_fails_gracefully() {
    // Use a very short range where both endpoints produce the same sign of z_im.
    // A dipole driven at 100 MHz with half-lengths well below resonance will
    // both have strongly negative z_im — no sign change, so bisection fails.
    const TOML: &str = r#"
[search]
var                   = "HALF_LEN"
lo                    = 0.1
hi                    = 0.4
target_reactance_ohm  = 0.0
tolerance_ohm         = 0.5
max_iter              = 20

[deck]
template = """
GW 1 51 0 0 -$HALF_LEN 0 0 $HALF_LEN 0.001
GE
EX 0 1 26 0 1.0 0.0
FR 0 1 0 0 100.0 0.0
EN
"""
"#;

    let path = temp_nec_toml("unbounded", TOML);

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("sweep")
        .arg("--resonance")
        .arg(&path)
        .output()
        .unwrap_or_else(|e| panic!("failed to run fnec sweep --resonance: {e}"));

    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(
        !output.status.success(),
        "expected non-zero exit for unbounded range\nstdout: {stdout}\nstderr: {stderr}"
    );

    // Stderr must mention that z_im does not bracket or similar diagnostic.
    assert!(
        stderr.contains("error:"),
        "expected 'error:' in stderr\nstderr: {stderr}"
    );
    assert!(
        stderr.to_lowercase().contains("z_im")
            || stderr.to_lowercase().contains("bracket")
            || stderr.to_lowercase().contains("resonance"),
        "expected bracket or z_im diagnostic in stderr\nstderr: {stderr}"
    );
}

// ---------------------------------------------------------------------------
// Test 3: missing --resonance flag → usage error (exit 2)
// ---------------------------------------------------------------------------

#[test]
fn resonance_search_missing_resonance_flag_exits_with_usage_error() {
    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("sweep")
        .output()
        .unwrap_or_else(|e| panic!("failed to run fnec sweep: {e}"));

    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(
        output.status.code(),
        Some(2),
        "expected exit code 2 for missing --resonance\nstderr: {stderr}"
    );

    assert!(
        stderr.contains("--resonance") || stderr.contains("Usage"),
        "expected usage hint in stderr\nstderr: {stderr}"
    );
}

// ---------------------------------------------------------------------------
// FND-173: the probe refuses what every other frontend refuses
// ---------------------------------------------------------------------------

/// Run a resonance search over a dipole template with `extra` cards spliced in
/// before `EX`, and `fr` as its frequency card.
fn search(prefix: &str, extra: &str, fr: &str) -> std::process::Output {
    search_ex(prefix, extra, "EX 0 1 26 0 1.0 0.0", fr)
}

/// [`search`] with the template's `EX` cards given.
fn search_ex(prefix: &str, extra: &str, ex: &str, fr: &str) -> std::process::Output {
    let body = format!(
        "[search]\nvar = \"HALF_LEN\"\nlo = 4.5\nhi = 6.0\ntarget_reactance_ohm = 0.0\n\
         tolerance_ohm = 0.5\nmax_iter = 50\n\n[deck]\ntemplate = \"\"\"\n\
         GW 1 51 0 0 -$HALF_LEN 0 0 $HALF_LEN 0.001\n{extra}GE\n{ex}\n{fr}\nEN\n\"\"\"\n"
    );
    let file = temp_nec_toml(prefix, &body);
    Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["sweep", "--resonance"])
        .arg(file.path())
        .output()
        .expect("runs fnec")
}

/// The dipole laid level 3 cm over the ground of [`LOW_GROUND_FR`], its segments too long
/// for that height: solved without the surface wave, with the caveat that says so.
const LOW_OVER_GROUND: &str = "GM 0 0 0 90 0 0 0 0.03\n";
const LOW_GROUND_FR: &str = "GN 2 0 0 0 13 .005\nFR 0 1 0 0 14.2 0";

/// The route called none of `pre_solve_error`'s refusals: an unsupported load
/// solved WITHOUT the load and converged, a negative frequency converged, and
/// crossing wires solved (FND-173). Each must now be refused, with the same
/// sentence the main CLI gives. The unmodified template is the control.
#[test]
fn a_resonance_search_refuses_what_every_frontend_refuses() {
    let fr = "FR 0 1 0 0 14.2 0";
    let cases = [
        ("ld", "LD 9 1 26 26 50 0 0\n", fr, "load type 9"),
        ("negfr", "", "FR 0 1 0 0 -14.2 0", "not a usable frequency"),
        ("cross", "GW 2 11 -3 0 0 3 0 0 0.001\n", fr, "intersecting"),
    ];
    for (name, extra, fr_card, needle) in cases {
        let out = search(name, extra, fr_card);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success(),
            "{name}: must be refused, got success"
        );
        assert!(stderr.contains(needle), "{name}: {stderr}");
        assert_eq!(
            field_value("CONVERGED", &String::from_utf8_lossy(&out.stdout)),
            None,
            "{name}: a refused search must not report convergence"
        );
    }
    let control = search("control", "", fr);
    assert!(
        control.status.success(),
        "the unmodified template must converge"
    );
}

/// `sweep --resonance` takes no option but `--resonance`, so its caveats may not
/// tell the user to "re-run with `--solver mpie`" — a rerun with that flag is
/// refused as an unknown sweep option (FND-218, the sibling of FND-217). The
/// search runs Hallén only, so the remedy is to check the value it finds on the
/// main command. A hook beside the dipole, whose one-segment run is too short to split
/// (FND-504), earns the bent-conductor caveat, which names the MPIE, and is then refused:
/// the linear basis, the only one a search takes, has no rows for it, and the refusal
/// names the main command's way to the pulse basis. A low dipole over ground is the
/// solved run with a caveat, held to the same.
/// (A T with a one-segment arm served, for its topology caveat, until FND-251
/// made Hallén refuse it.)
#[test]
fn a_resonance_search_names_only_remedies_it_can_take() {
    let hook = common::STUB_JOG;
    let out = search("hook", hook, "FR 0 1 0 0 14.2 0");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "refused: {stderr}");
    assert!(
        stderr.contains("solve it in the pulse basis: `fnec --hallen-basis pulse`")
            && !stderr.contains("re-run with `--hallen-basis"),
        "the refusal must name a command that takes the flag: {stderr}"
    );
    let low = search("low", LOW_OVER_GROUND, LOW_GROUND_FR);
    let low_err = String::from_utf8_lossy(&low.stderr);
    assert!(low.status.success(), "the search must run: {low_err}");
    assert_eq!(
        low_err.matches("without its surface wave").count(),
        1,
        "{low_err}"
    );
    assert!(!low_err.contains("re-run with `--"), "{low_err}");
    // Once: the search prints its caveats itself, and its probes used to repeat
    // them, one copy per probe (12 in an 11-iteration search).
    assert_eq!(
        stderr.matches("bent conductor").count(),
        1,
        "the fixture must earn the bent-conductor caveat, once: {stderr}"
    );
    assert!(
        !stderr.contains("re-run with `--solver mpie`"),
        "the search refuses --solver, so it may not be told to re-run with it: {stderr}"
    );
    assert!(
        stderr.contains("`fnec --solver mpie`"),
        "the caveat must still say how to reach the MPIE from here: {stderr}"
    );
    let rerun = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["sweep", "--resonance", "x.nec.toml", "--solver", "mpie"])
        .output()
        .expect("runs fnec");
    assert!(
        String::from_utf8_lossy(&rerun.stderr).contains("unknown sweep option: --solver"),
        "the premise: sweep --resonance refuses --solver"
    );
}

/// FND-417: a resonance search tunes for one frequency, and its result carries
/// none. A template whose governing `FR` card asks for more was searched at the
/// card's first point, exit 0, silent: a five-point card converged to the
/// one-point card's answer, and a descending card searched at its highest
/// frequency. It is refused now, counted from the governing card itself.
#[test]
fn a_resonance_search_refuses_a_governing_fr_card_of_several_points() {
    let refused = [
        ("five", "FR 0 5 0 0 14.2 1.0", "asks for 5"),
        ("mult", "FR 1 3 0 0 14.2 1.1", "asks for 3"),
        ("desc", "FR 0 5 0 0 18.2 -1.0", "asks for 5"),
        ("equal", "FR 0 3 0 0 14.2 0", "asks for 3"),
        // The governing card is the last: an earlier one-point card does not save it,
        // and a refused run prints no caveat, so not the superseded line either.
        (
            "last-many",
            "FR 0 1 0 0 28.0 0\nFR 0 5 0 0 14.2 1.0",
            "asks for 5",
        ),
    ];
    // A hook and a low dipole (as in `a_resonance_search_names_only_remedies_it_can_take`)
    // earn a caveat when the search gets that far; refused here, they earn none.
    let refused = refused.iter().map(|&(n, f, d)| (n, "", f, d)).chain([
        (
            "hook-many",
            common::STUB_JOG,
            "FR 0 5 0 0 14.2 1.0",
            "asks for 5",
        ),
        (
            "low-many",
            LOW_OVER_GROUND,
            "GN 2 0 0 0 13 .005\nFR 0 5 0 0 14.2 1.0",
            "asks for 5",
        ),
    ]);
    for (name, extra, fr, needle) in refused {
        let out = search(name, extra, fr);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.status.code(), Some(1), "{name}: {stderr}");
        assert!(
            stderr.contains("a resonance search tunes for one frequency"),
            "{name}: {stderr}"
        );
        assert!(stderr.contains(needle), "{name}: {stderr}");
        assert!(
            !stdout.contains("RESONANCE_SEARCH_RESULT"),
            "{name}: {stdout}"
        );
        assert!(
            !stderr.contains("warning:"),
            "{name}: no caveat on a refused run: {stderr}"
        );
    }
    // Controls: one point converges, silent; a several-point card superseded by a
    // one-point card is the superseded line once and no refusal.
    let one = search("one", "", "FR 0 1 0 0 14.2 0");
    let stderr = String::from_utf8_lossy(&one.stderr);
    assert!(one.status.success(), "{stderr}");
    assert_eq!(
        field_value("CONVERGED_VALUE", &String::from_utf8_lossy(&one.stdout)),
        Some("5.121094")
    );
    assert!(stderr.is_empty(), "{stderr}");
    let first_many = search("first-many", "", "FR 0 5 0 0 14.2 1.0\nFR 0 1 0 0 14.2 0");
    let stderr = String::from_utf8_lossy(&first_many.stderr);
    assert!(first_many.status.success(), "{stderr}");
    assert_eq!(stderr.matches("is superseded").count(), 1, "{stderr}");
    // An unusable frequency keeps its own sentence: the check runs after
    // `pre_solve_error`.
    let neg = search("neg-many", "", "FR 0 5 0 0 -14.2 1.0");
    let stderr = String::from_utf8_lossy(&neg.stderr);
    assert!(!neg.status.success());
    assert!(stderr.contains("a negative frequency"), "{stderr}");
    assert!(!stderr.contains("tunes for one frequency"), "{stderr}");
}

/// FND-427: a search tunes one port, and a template that drives two segments was
/// tuned at the first and the rest said nothing. Refused, by the report's own
/// count (one per driven segment), before any caveat; a mix of drive kinds and two
/// current sources keep their own sentences, and several `FR` points keep FND-417's.
#[test]
fn a_resonance_search_refuses_a_template_of_several_feedpoints() {
    let fr = "FR 0 1 0 0 14.2 0";
    // The low dipole earns a caveat on a solved run (see FND-417's test), and the hook on
    // one that gets as far as the solve.
    let hook = common::STUB_JOG;
    let low_two = "GN 2 0 0 0 13 .005\nEX 0 1 26 0 1.0 0.0\nEX 0 1 20 0 1.0 0.0";
    let refused = [
        (
            "two-gap",
            "",
            "EX 0 1 26 0 1.0 0.0\nEX 0 1 20 0 1.0 0.0",
            "has 2 feedpoints",
        ),
        (
            "gap-slope",
            "",
            "EX 0 1 26 0 1.0 0.0\nEX 5 1 20 0 1.0 0.0",
            "has 2 feedpoints",
        ),
        (
            "hook-two",
            hook,
            "EX 0 1 26 0 1.0 0.0\nEX 0 1 20 0 1.0 0.0",
            "has 2 feedpoints",
        ),
        ("low-two", LOW_OVER_GROUND, low_two, "has 2 feedpoints"),
        (
            "three-gap",
            "",
            "EX 0 1 26 0 1.0 0.0\nEX 0 1 20 0 1.0 0.0\nEX 0 1 30 0 1.0 0.0",
            "has 3 feedpoints",
        ),
    ];
    for (name, extra, ex, needle) in refused {
        let out = search_ex(name, extra, ex, fr);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.status.code(), Some(1), "{name}: {stderr}");
        assert!(
            stderr.contains("a resonance search tunes one feedpoint's reactance"),
            "{name}: {stderr}"
        );
        assert!(stderr.contains(needle), "{name}: {stderr}");
        assert!(stderr.contains("Drive one segment"), "{name}: {stderr}");
        assert!(
            !stdout.contains("RESONANCE_SEARCH_RESULT"),
            "{name}: {stdout}"
        );
        assert!(
            !stderr.contains("warning:"),
            "{name}: no caveat on a refused run: {stderr}"
        );
    }
    // The controls: one feedpoint, and the caveat is printed, so the refused runs'
    // silence above is the refusal's, not the deck's. The low dipole is solved; the hook
    // is refused by the solve, which comes after its caveat.
    let low_one = "GN 2 0 0 0 13 .005\nEX 0 1 26 0 1.0 0.0";
    for (name, extra, ex, solved) in [
        ("low-one", LOW_OVER_GROUND, low_one, true),
        ("hook-one", hook, "EX 0 1 26 0 1.0 0.0", false),
    ] {
        let one = search_ex(name, extra, ex, fr);
        let stderr = String::from_utf8_lossy(&one.stderr);
        assert_eq!(one.status.success(), solved, "{name}: {stderr}");
        assert!(
            stderr.contains("warning:"),
            "{name} earns a caveat: {stderr}"
        );
    }
    // Two type-0 cards on one segment are one feedpoint (FND-305): solved, with the
    // overridden-source warning and no refusal.
    let one_seg = search_ex(
        "one-seg",
        "",
        "EX 0 1 26 0 1.0 0.0\nEX 0 1 26 0 0.5 0.0",
        fr,
    );
    let stderr = String::from_utf8_lossy(&one_seg.stderr);
    assert!(one_seg.status.success(), "{stderr}");
    assert!(
        field_value("CONVERGED_VALUE", &String::from_utf8_lossy(&one_seg.stdout)).is_some(),
        "{stderr}"
    );
    assert!(stderr.contains("NEC-2 applies only the last"), "{stderr}");
    assert!(!stderr.contains("tunes one feedpoint"), "{stderr}");
    // Refused by `pre_solve_error` first, each with its own sentence.
    let own = [
        (
            "mix",
            "EX 0 1 26 0 1.0 0.0\nEX 4 1 20 0 1.0 0.0",
            fr,
            "both a voltage source",
        ),
        (
            "two-current",
            "EX 4 1 26 0 1.0 0.0\nEX 4 1 20 0 1.0 0.0",
            fr,
            "2 current sources",
        ),
        // Both faults: FND-417's frequency sentence comes first.
        (
            "both-faults",
            "EX 0 1 26 0 1.0 0.0\nEX 0 1 20 0 1.0 0.0",
            "FR 0 5 0 0 14.2 1.0",
            "tunes for one frequency",
        ),
    ];
    for (name, ex, fr_card, needle) in own {
        let out = search_ex(name, "", ex, fr_card);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{name}: {stderr}");
        assert!(stderr.contains(needle), "{name}: {stderr}");
        assert!(!stderr.contains("tunes one feedpoint"), "{name}: {stderr}");
    }
}

/// The search solves with the surface wave as every other run does (FND-526), and its result
/// names the ground. Where a trial's segments are too long for the wire's height the solve
/// leaves the wave out, and says so of the result; a search that ends at that jump says why.
#[test]
fn a_resonance_search_over_real_ground_has_the_surface_wave() {
    let search = |lo: f64, hi: f64, target: f64, up: f64| {
        let toml = temp_nec_toml(
            "ground",
            &format!(
                "[search]\nvar = \"L\"\nlo = {lo}\nhi = {hi}\ntarget_reactance_ohm = {target}\n\
                 tolerance_ohm = 0.5\nmax_iter = 30\n\n[deck]\ntemplate = \"\"\"\n\
                 GW 1 21 -$L 0 {up} $L 0 {up} .001\nGE 0\nGN 2 0 0 0 13 0.005\n\
                 EX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n\"\"\"\n"
            ),
        );
        let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
            .args(["sweep", "--resonance"])
            .arg(&toml)
            .output()
            .expect("run fnec");
        (
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let ground = |out: &str| field_value("GROUND_SOLVER", out).map(str::to_owned);
    // 75.5 Ω at 5.038 m; the reflection coefficient's resonance is another antenna's.
    let (out, err) = search(4.5, 6.0, 0.0, 0.6);
    assert_eq!(ground(&out).as_deref(), Some("sommerfeld-applied"));
    let r: f64 = field_value("Z_RE", &out).expect("R").parse().expect("R");
    assert!((r - 75.5).abs() < 0.5, "{out}");
    assert!(!err.contains("warning"), "{err}");
    // Too coarse at every length.
    let (out, err) = search(4.5, 6.0, 0.0, 0.05);
    let declined = Some("sommerfeld-declined-resolution");
    assert_eq!(ground(&out).as_deref(), declined);
    assert_eq!(err.matches("without its surface wave").count(), 1, "{err}");
    assert!(err.contains("`fnec --solver mpie`"), "{err}");
    assert!(!err.contains("re-run with"), "{err}");
    // Solved below 5.25 m and declined above: no length has the reactance asked for.
    let (out, err) = search(5.2, 5.3, 60.0, 0.1);
    assert_eq!(field_value("CONVERGED", &out), Some("false"), "{out}{err}");
    assert!(err.contains("over two ground models"), "{out}{err}");
}
