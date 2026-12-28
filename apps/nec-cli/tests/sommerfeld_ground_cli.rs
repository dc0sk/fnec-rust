// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// PH9-CHK-006: `fnec --ground-solver sommerfeld` must correct the near-ground
// feedpoint impedance of a low horizontal dipole to the surface-wave-inclusive
// (nec2c GN2) value, flipping the radiation-resistance delta positive where the
// default `--ground-solver rcm` gives the wrong-signed reflection-coefficient result.
//
// nec2c reference (14.2 MHz, horizontal λ/2 dipole 0.025 λ over εr=13/σ=0.005),
// ΔR = R(ground) − R(free space): GN2 (truth) = +9.0, GN0 (RCM) = −24.

use std::process::Command;

mod common;

fn feedpoint_r(extra_args: &[&str], deck: &str) -> f64 {
    let path = common::TempDeck::new("somm-cli.nec", deck);
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
    cmd.arg("--solver").arg("hallen");
    for a in extra_args {
        cmd.arg(a);
    }
    let out = cmd.arg(&path).output().expect("run fnec");
    assert!(
        out.status.success(),
        "fnec failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    stdout
        .lines()
        .find_map(|line| {
            let p: Vec<&str> = line.split_whitespace().collect();
            // FEEDPOINTS row: TAG SEG V_RE V_IM I_RE I_IM Z_RE Z_IM
            if p.len() >= 8 && p[0] == "1" && p[1] == "11" {
                p[6].parse::<f64>().ok()
            } else {
                None
            }
        })
        .expect("no feedpoint row")
}

const FREE: &str =
    "GW 1 21 -5.278 0 0 5.278 0 0 0.001\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
const GROUND: &str =
    "GW 1 21 -5.278 0 0.528 5.278 0 0.528 0.001\nGN 0 0 0 0 13 0.005\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";

#[test]
fn ground_solver_sommerfeld_flips_low_dipole_delta_r_positive() {
    let r_free = feedpoint_r(&[], FREE);
    let r_rcm = feedpoint_r(&["--ground-solver", "rcm"], GROUND);
    let r_somm = feedpoint_r(&["--ground-solver", "sommerfeld"], GROUND);

    let dr_rcm = r_rcm - r_free;
    let dr_somm = r_somm - r_free;

    // Default RCM undershoots: ΔR strongly negative.
    assert!(
        dr_rcm < -20.0,
        "rcm ΔR should be strongly negative; got {dr_rcm:.1} (free {r_free:.1}, rcm {r_rcm:.1})"
    );
    // Sommerfeld flips it positive, matching nec2c GN2 truth (+9).
    assert!(
        dr_somm > 0.0 && (dr_somm - 9.0).abs() < 7.0,
        "sommerfeld ΔR should be positive near nec2c GN2 +9; got {dr_somm:.1} (somm {r_somm:.1})"
    );
    // The surface-wave correction is a large, opposite-sign shift from RCM.
    assert!(
        dr_somm - dr_rcm > 30.0,
        "surface-wave correction should be a large positive shift; got {:.1}",
        dr_somm - dr_rcm
    );
}

#[test]
fn the_default_ground_goes_with_the_basis() {
    // The surface wave where the solve has it, and the reflection coefficient in the pulse
    // basis, where it would only correct the impedance.
    let r = |args: &[&str]| feedpoint_r(args, GROUND);
    let (rcm, wave) = (
        ["--ground-solver", "rcm"],
        ["--ground-solver", "sommerfeld"],
    );
    assert_eq!(r(&[]), r(&wave));
    assert!((r(&[]) - r(&rcm)).abs() > 50.0);
    let pulse = ["--hallen-basis", "pulse"];
    let pulse_with = |g: [&'static str; 2]| r(&[&pulse[..], &g[..]].concat());
    assert_eq!(r(&pulse), pulse_with(rcm));
    assert_ne!(r(&pulse), pulse_with(wave));
}

/// Run a deck and return stderr, for the diagnostics contracts below.
fn stderr_of(extra_args: &[&str], deck: &str) -> String {
    let path = common::TempDeck::new("somm-warn.nec", deck);
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
    cmd.arg("--solver").arg("hallen");
    for a in extra_args {
        cmd.arg(a);
    }
    let out = cmd.arg(&path).output().expect("run fnec");
    assert!(out.status.success(), "fnec failed: {out:?}");
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// A λ/2 dipole 0.05 λ over GN 2 — inside the low-height band the warning guards.
const LOW_STRAIGHT: &str = "GW 1 21 -5.278 0 1.056 5.278 0 1.056 0.001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
/// The same wire length bent into an apex-fed inverted-V at the same low height —
/// geometry the Sommerfeld correction declines.
const LOW_BENT: &str = "GW 1 10 -3.732 0 1.056 0 0 4.788 0.001\nGW 2 10 0 0 4.788 3.732 0 1.056 0.001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 10 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";

/// The correction after the solve, which is the pulse basis's (FND-526).
const CORRECTED: [&str; 4] = ["--ground-solver", "sommerfeld", "--hallen-basis", "pulse"];
/// The solve with the surface wave in it.
const SOLVED: [&str; 4] = ["--ground-solver", "sommerfeld", "--hallen-basis", "linear"];
const RCM: [&str; 4] = ["--ground-solver", "rcm", "--hallen-basis", "pulse"];

const MISSING_SURFACE_WAVE: &str = "does not model the Sommerfeld surface wave";
const DECLINED: &str = "declined this deck";

/// The low-height warning says the reported impedance misses the surface wave.
/// When `--ground-solver sommerfeld` actually applied its correction that sentence
/// is false, so it must not be printed.
///
/// Regression: the warning was unconditional on height, ignoring `--ground-solver`,
/// and so contradicted the very correction the user had asked for and received.
#[test]
fn low_ground_warning_is_silent_once_sommerfeld_applies() {
    let with_rcm = stderr_of(&["--ground-solver", "rcm"], LOW_STRAIGHT);
    assert!(
        with_rcm.contains(MISSING_SURFACE_WAVE),
        "rcm over a low finite ground must still warn:\n{with_rcm}"
    );
    for args in [CORRECTED, SOLVED] {
        let with_somm = stderr_of(&args, LOW_STRAIGHT);
        assert!(
            !with_somm.contains(MISSING_SURFACE_WAVE),
            "the surface wave WAS modelled here; the warning must not claim otherwise:\n{with_somm}"
        );
    }
}

/// `--ground-solver sommerfeld` covers straight wires only and used to decline
/// everything else in silence, leaving the user believing they had the surface wave
/// when they had the reflection-coefficient result. A decline must now say so — and
/// must keep the low-height warning, because the reported `Z` really does miss it.
#[test]
fn declined_sommerfeld_geometry_is_reported_not_silent() {
    let bent_somm = stderr_of(&CORRECTED, LOW_BENT);
    assert!(
        bent_somm.contains(DECLINED),
        "a declined sommerfeld request must be reported:\n{bent_somm}"
    );
    assert!(
        bent_somm.contains(MISSING_SURFACE_WAVE),
        "a declined request still misses the surface wave, so keep that warning:\n{bent_somm}"
    );

    // Not asking for it is not a decline.
    let bent_rcm = stderr_of(&["--ground-solver", "rcm"], LOW_BENT);
    assert!(
        !bent_rcm.contains(DECLINED),
        "rcm never requested the correction, so must not report a decline:\n{bent_rcm}"
    );
    let straight_somm = stderr_of(&CORRECTED, LOW_STRAIGHT);
    assert!(
        !straight_somm.contains(DECLINED),
        "an applied correction must not report a decline:\n{straight_somm}"
    );
}

/// A plane-wave receive deck over finite ground with `--ground-solver sommerfeld`:
/// the pulse basis's correction is of a feedpoint, and a receive solve has none; since plane waves over finite ground solve
/// (FND-170), that decline must be said, not passed over as "not requested".
#[test]
fn a_receive_deck_says_the_sommerfeld_correction_does_not_apply() {
    const RECEIVE: &str = "GW 1 21 -5 0 5 5 0 5 0.001\nGE 1\nGN 2 0 0 0 13 0.005\n\
                           EX 1 1 1 0 45 0 0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    const RECEIVE_DECLINED: &str = "does not cover a plane-wave receive solve";
    let somm = stderr_of(&CORRECTED, RECEIVE);
    assert!(somm.contains(RECEIVE_DECLINED), "{somm}");
    assert!(
        !somm.contains(DECLINED),
        "not the bent-geometry reason:\n{somm}"
    );
    let rcm = stderr_of(&["--ground-solver", "rcm"], RECEIVE);
    assert!(!rcm.contains(RECEIVE_DECLINED), "rcm asked nothing:\n{rcm}");
}

/// Every feedpoint row's `(R, X)`.
fn feedpoint_zs(extra_args: &[&str], deck: &str) -> Vec<(f64, f64)> {
    let path = common::TempDeck::new("somm-zs.nec", deck);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--solver", "hallen"])
        .args(extra_args)
        .arg(&path)
        .output()
        .expect("run fnec");
    assert!(out.status.success(), "fnec failed: {out:?}");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.split_whitespace().collect();
            if p.len() == 8 && p[0].parse::<u32>().is_ok() && p[1].parse::<u32>().is_ok() {
                Some((p[6].parse().ok()?, p[7].parse().ok()?))
            } else {
                None
            }
        })
        .collect()
}

const LOW_GN2: &str = "GE 1\nGN 2 0 0 0 13 0.005\nFR 0 1 0 0 14.2 0\n";

/// FND-206 / FND-208: the correction is a one-port reaction over currents along
/// one line. Two broadside wires both fed got 2(ΔZ11 ± ΔZ12) on each port —
/// 76.29 − j65.29 against nec2c's 75.01 − j30.15, rcm 65.39 − j33.57 — and a
/// network's branch current entered the antenna's reaction sum. These decks must
/// now decline: the rcm answer, and the warning that says so.
#[test]
fn several_feeds_parallel_wires_and_networks_decline_the_correction() {
    for (label, deck) in [
        (
            "two fed broadside wires",
            format!("GW 1 21 -5 0 2 5 0 2 .001\nGW 2 21 -5 5 2 5 5 2 .001\n{LOW_GN2}EX 0 1 11 0 1 0\nEX 0 2 11 0 1 0\nEN\n"),
        ),
        (
            // One line, so the feed count alone declines it.
            "two fed collinear wires",
            format!("GW 1 21 -10.5 0 2 -0.5 0 2 .001\nGW 2 21 0.5 0 2 10.5 0 2 .001\n{LOW_GN2}EX 0 1 11 0 1 0\nEX 0 2 11 0 1 0\nEN\n"),
        ),
        (
            "a fed wire beside a parasitic one",
            format!("GW 1 21 -5 0 2 5 0 2 .001\nGW 2 21 -5 5 2 5 5 2 .001\n{LOW_GN2}EX 0 1 11 0 1 0\nEN\n"),
        ),
        (
            // The stub is on the dipole's own axis, so the network alone declines it.
            "a dipole with a collinear TL stub",
            format!("GW 1 21 -5 0 1.5 5 0 1.5 .001\nGW 2 3 7 0 1.5 8 0 1.5 .001\n{LOW_GN2}TL 1 11 2 2 50 1\nEX 0 1 11 0 1 0\nEN\n"),
        ),
    ] {
        let rcm = feedpoint_zs(&RCM, &deck);
        let somm = feedpoint_zs(&CORRECTED, &deck);
        assert!(!rcm.is_empty(), "{label}: no feedpoint rows");
        assert_eq!(somm, rcm, "{label}: the correction was applied, not declined");
        let err = stderr_of(&CORRECTED, &deck);
        assert!(err.contains(DECLINED), "{label}: declined in silence:\n{err}");
    }
}

/// The class the correction is for still gets it: two collinear wires end to
/// end, one fed — one line, one port.
#[test]
fn a_collinear_pair_with_one_feed_is_still_corrected() {
    let deck = format!(
        "GW 1 21 -10.5 0 2 -0.5 0 2 .001\nGW 2 21 0.5 0 2 10.5 0 2 .001\n{LOW_GN2}EX 0 1 11 0 1 0\nEN\n"
    );
    let rcm = feedpoint_zs(&RCM, &deck);
    for args in [CORRECTED, SOLVED] {
        let somm = feedpoint_zs(&args, &deck);
        assert!(
            (somm[0].0 - rcm[0].0).abs() > 5.0,
            "the collinear pair was not corrected: {somm:?} vs rcm {rcm:?}"
        );
        let err = stderr_of(&args, &deck);
        assert!(
            !err.contains(DECLINED),
            "declined a collinear one-port deck:\n{err}"
        );
    }
}

/// A 5 m vertical wire, its centre 3 m up, 21 segments, at 29.9 MHz over `ground`.
fn upright_deck(ground: &str) -> String {
    format!(
        "GW 1 21 0 0 0.5 0 0 5.5 0.001\nGE 0\n{ground}\nEX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
    )
}

/// `Z(GN 2 0 0 0 13 σ) − Z(GN 1)` of [`upright_deck`].
fn upright_offset_from_perfect(args: &[&str], sigma: &str) -> (f64, f64) {
    let pec = feedpoint_zs(args, &upright_deck("GN 1"))[0];
    let z = feedpoint_zs(args, &upright_deck(&format!("GN 2 0 0 0 13 {sigma}")))[0];
    (z.0 - pec.0, z.1 - pec.1)
}

/// FND-366, limit tier, the correction path end to end: a vertical wire over a
/// near-perfect ground reads the perfect ground's impedance. The remainder
/// integrals' ungraded ends at grazing incidence left −0.236 − j0.396 Ω at σ = 1e7
/// that no σ removed; graded, −0.0002 − j0.0003.
#[test]
fn a_vertical_wire_over_a_near_perfect_ground_reads_the_perfect_ones_impedance() {
    for args in [CORRECTED, SOLVED] {
        let (dr, dx) = upright_offset_from_perfect(&args, "1e7");
        assert!(dr.hypot(dx) < 0.02, "Z − Z(GN 1) = {dr:.4} {dx:+.4}j");
    }
}

/// FND-366, the transition (σ = 5 … 1e3 at 29.9 MHz), where the grazing width
/// is a few uniform steps and an end-interval-only repair is worse than none.
/// Self-consistency tier: the references are fnec's own, the graded rule with 16×
/// the samples, which agrees with a brute-force 64× uniform rule to 1e-4 Ω
/// wherever that has converged; no other code computes these. Shipped (uniform):
/// −0.4239 + j0.0164 and −0.2898 − j0.3336. At σ = 5 the value is moved by the 0.003 Ω that
/// FND-529's currents moved both runs' difference, the rule being the same.
#[test]
fn the_vertical_correction_through_the_transition_holds_its_converged_values() {
    for (sigma, want, tol) in [
        ("1e3", (-0.0196, -0.0247), 0.002),
        ("5", (-0.2796, -0.3469), 0.003),
    ] {
        for args in [CORRECTED, SOLVED] {
            let got = upright_offset_from_perfect(&args, sigma);
            let err = (got.0 - want.0).hypot(got.1 - want.1);
            assert!(
                err < tol,
                "σ {sigma}: Z − Z(GN 1) = {:.4} {:+.4}j against {want:?} (off {err:.4})",
                got.0,
                got.1
            );
        }
    }
}

/// A vertical wire, 0.5 m to 5.5 m, fed at its centre, at 29.9 MHz over `GN 2`
/// with εr 13 and `sigma` (FND-416's deck).
fn vertical_over(sigma: &str, fr: &str) -> String {
    format!(
        "CE\nGW 1 21 0 0 0.5 0 0 5.5 0.001\nGE 1\nGN 2 0 0 0 13 {sigma}\n\
         EX 0 1 11 0 1 0\n{fr}\nEN\n"
    )
}

fn run_fnec(args: &[&str], deck: &str) -> std::process::Output {
    let path = common::TempDeck::new("somm-nonfinite.nec", deck);
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
    cmd.args(args).arg(&path);
    cmd.output().expect("run fnec")
}

/// FND-416: past the range of f64 the surface-wave correction is NaN, and it was
/// printed as the corrected impedance (`NaN NaN`, and bare `NaN` in the JSON),
/// exit 0, under "Z includes the surface-wave correction". Every route that
/// applies the correction refuses it now with the correction's own sentence:
/// the main command (text and JSON), an `FR` sweep, `fnec converge` (which
/// printed `Z_RE NaN` and `SETTLED undecided`) and `fnec match` (which failed
/// reading its child's JSON, naming the wrong cause). A horizontal wire takes the
/// other public entry point. σ = 1e100 is the finite control.
#[test]
fn a_non_finite_sommerfeld_correction_is_refused_on_every_route() {
    // 95.069605 + j33.340136 in the pulse basis; 95.741109 + j36.136648 in the linear one
    // until FND-529's current at a wire's tip.
    refused_past_f64(CORRECTED, (95.069597, 33.340134));
    refused_past_f64(SOLVED, (95.920937, 36.888796));
}

fn refused_past_f64(somm: [&str; 4], want: (f64, f64)) {
    let one = "FR 0 1 0 0 29.9 0";
    let horizontal = "CE\nGW 1 21 -2.5 0 3 2.5 0 3 0.001\nGE 1\nGN 2 0 0 0 13 1e300\n\
                      EX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n";
    let vertical = vertical_over("1e300", one);
    let sweep = vertical_over("1e300", "FR 0 3 0 0 29.9 0.1");
    let cases: [(&str, Vec<&str>, &str); 6] = [
        ("vertical", somm.to_vec(), &vertical),
        ("horizontal", somm.to_vec(), horizontal),
        (
            "json",
            [&somm[..], &["--output-format", "json"]].concat(),
            &vertical,
        ),
        ("fr sweep", somm.to_vec(), &sweep),
        (
            "converge",
            [&["converge"][..], &somm[..]].concat(),
            &vertical,
        ),
        ("match", [&["match"][..], &somm[..]].concat(), &vertical),
    ];
    for (name, args, deck) in cases {
        let out = run_fnec(&args, deck);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success(),
            "{name}: must be refused\n{stdout}\n{stderr}"
        );
        assert!(
            stderr.contains("the surface-wave correction is not a finite number"),
            "{name}: the refusal's own sentence: {stderr}"
        );
        assert!(stderr.contains("`GN 1`"), "{name}: {stderr}");
        assert!(
            !stdout.contains("NaN"),
            "{name}: no NaN on stdout: {stdout}"
        );
        assert!(
            !stdout.contains("FEEDPOINTS"),
            "{name}: no impedance row: {stdout}"
        );
        assert!(
            !stderr.contains("Z includes the surface-wave correction"),
            "{name}: {stderr}"
        );
    }
    // The main command's refusal says the reflection-coefficient Z is finite here.
    let out = run_fnec(&somm, &vertical);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("re-run with `--ground-solver rcm`"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Control: σ = 1e100 is far past any real ground and still finite, and applied.
    let out = run_fnec(&somm, &vertical_over("1e100", one));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    common::assert_diag_field(&stderr, "gsolver", "sommerfeld-applied");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let z: Vec<f64> = stdout
        .lines()
        .find_map(|l| {
            let p: Vec<&str> = l.split_whitespace().collect();
            (p.len() == 8 && p[0] == "1" && p[1] == "11")
                .then(|| p[6..8].iter().map(|v| v.parse().expect("number")).collect())
        })
        .expect("the feedpoint row");
    assert!(
        (z[0] - want.0).abs() < 1e-5 && (z[1] - want.1).abs() < 1e-5,
        "{z:?}"
    );
}

/// Run `--solver hallen --ground-solver sommerfeld --output-format json` on a
/// deck; `(stdout, stderr)`.
fn sommerfeld_json(basis: &str, deck: &str) -> (String, String) {
    let path = common::TempDeck::new("somm-json.nec", deck);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args([
            "--solver",
            "hallen",
            "--ground-solver",
            "sommerfeld",
            "--hallen-basis",
            basis,
            "--output-format",
            "json",
        ])
        .arg(&path)
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "fnec failed:\n{stderr}");
    (String::from_utf8_lossy(&out.stdout).into_owned(), stderr)
}

/// FND-488: a plain decline is named in the JSON record as on the `diag:` line —
/// on the two-feed broadside deck, whose record carries both feedpoints and one
/// record-level value, and on the apex-fed inverted-V.
#[test]
fn a_declined_record_names_its_decline() {
    let two_feeds = format!(
        "GW 1 21 -5 0 2 5 0 2 .001\nGW 2 21 -5 5 2 5 5 2 .001\n{LOW_GN2}EX 0 1 11 0 1 0\nEX 0 2 11 0 1 0\nEN\n"
    );
    let (stdout, stderr) = sommerfeld_json("pulse", &two_feeds);
    assert_eq!(
        common::assert_json_gsolver_matches_diag(&stdout, &stderr),
        [Some("sommerfeld-declined".to_string())]
    );
    let recs: Vec<serde_json::Value> = serde_json::from_str(&stdout).expect("json");
    assert_eq!(
        recs[0]["feedpoints"].as_array().map(Vec::len),
        Some(2),
        "{stdout}"
    );

    let (stdout, stderr) = sommerfeld_json("pulse", LOW_BENT);
    assert_eq!(
        common::assert_json_gsolver_matches_diag(&stdout, &stderr),
        [Some("sommerfeld-declined".to_string())]
    );
}

/// FND-488's receive pin: a plane-wave receive deck has no feedpoint, so no
/// record, and `sommerfeld-declined-receive` is on the `diag:` line alone — the
/// value the schema says a record cannot carry.
#[test]
fn a_receive_deck_has_no_record_to_carry_its_decline() {
    let rx = "CE\nGW 1 21 -5.278 0 1.056 5.278 0 1.056 0.001\nGE 1\nGN 2 0 0 0 13 0.005\n\
              EX 1 1 1 0 45 0 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let (stdout, stderr) = sommerfeld_json("pulse", rx);
    assert_eq!(stdout.trim(), "[]", "{stdout}");
    common::assert_diag_field(&stderr, "gsolver", "sommerfeld-declined-receive");
}

/// The feedpoint (R, X) of a single-source deck's text report.
fn feed_z(stdout: &str) -> (f64, f64) {
    stdout
        .lines()
        .find_map(|l| {
            let p: Vec<&str> = l.split_whitespace().collect();
            (p.len() == 8 && p[0] == "1" && p[1] == "11")
                .then(|| (p[6].parse().expect("number"), p[7].parse().expect("number")))
        })
        .unwrap_or_else(|| panic!("the feedpoint row:\n{stdout}"))
}

/// FND-430: toward a perfect ground the remainder integrals keep a σ-independent
/// floor — the quadrature error of the subtracted static term, which the exact
/// add-back does not cancel — where the correction should vanish. It is about
/// 1e-4 Ω (9e-5 measured on these wires), recorded rather than removed, since
/// the cure would undo FND-239's tail subtraction. This bounds it, so the floor
/// cannot grow unseen: at σ = 1e30, where the reflection-coefficient image is
/// exact, the corrected Z stays within 5e-4 Ω of the uncorrected one on FND-416's
/// vertical and horizontal wires.
#[test]
fn the_perfect_ground_floor_of_the_correction_stays_bounded() {
    let one = "FR 0 1 0 0 29.9 0";
    let vertical = vertical_over("1e30", one);
    let horizontal = "CE\nGW 1 21 -2.5 0 3 2.5 0 3 0.001\nGE 1\nGN 2 0 0 0 13 1e30\n\
                      EX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n";
    let decks = [("vertical", vertical.as_str()), ("horizontal", horizontal)];
    for ((name, deck), args) in decks.iter().flat_map(|d| [(d, CORRECTED), (d, SOLVED)]) {
        let somm = run_fnec(&args, deck);
        let somm_err = String::from_utf8_lossy(&somm.stderr);
        assert!(somm.status.success(), "{name}: {somm_err}");
        common::assert_diag_field(&somm_err, "gsolver", "sommerfeld-applied");
        let rcm = run_fnec(&args[2..], deck);
        assert!(
            rcm.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&rcm.stderr)
        );
        let (rs, xs) = feed_z(&String::from_utf8_lossy(&somm.stdout));
        let (rr, xr) = feed_z(&String::from_utf8_lossy(&rcm.stdout));
        let dz = (rs - rr).hypot(xs - xr);
        assert!(
            dz <= 5e-4,
            "{name}: corrected {rs} + j{xs} vs reflection-coefficient {rr} + j{xr}: \
             abs(dZ) = {dz:e} Ω past the 5e-4 Ω floor bound (FND-430)"
        );
    }
}
