use std::path::PathBuf;
use std::process::Command;

mod common;

#[test]
fn gn0_is_active_without_deferred_warning() {
    // GN0 is active and should not emit deferred/unknown warnings.
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck =
        "GW 1 51 0 0 4.718 0 0 15.282 0.001\nGN 0\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    let deck_path = common::TempDeck::new("gn0.nec", deck);

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec for GN diagnostics test: {e}"));

    assert!(
        output.status.success(),
        "fnec failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("GN type 0 is not yet supported"),
        "GN0 should not emit deferred-ground warning, got:\n{stderr}"
    );
    assert!(
        !stderr.contains("unknown card 'GN'"),
        "GN should be parsed and not reported as unknown, got:\n{stderr}"
    );

    // GN0 finite ground should alter impedance vs free-space.
    let stdout = String::from_utf8_lossy(&output.stdout);
    let z_re = stdout
        .lines()
        .find_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 8 && parts[0] == "1" && parts[1] == "26" {
                parts[6].parse::<f64>().ok()
            } else {
                None
            }
        })
        .expect("no feedpoint row in output");

    assert!(
        (z_re - 79.33).abs() > 0.5,
        "GN0 should alter impedance vs free-space (~79.33 Ω), got Z_RE={z_re}"
    );
}

#[test]
fn ge1_with_gn1_solves_over_the_pec_ground() {
    // A perfect ground is `GN 1`. Until FND-241 fnec also read `GE 1` with no GN
    // card as one, where nec2c solves free space; that deck is now refused
    // (tests/ground_flags_nec2c.rs), so this one says GN 1.
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck =
        "GW 1 51 0 0 4.718 0 0 15.282 0.001\nGE 1\nGN 1\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    let deck_path = common::TempDeck::new("ge1-pec.nec", deck);

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec for GE1 PEC inference test: {e}"));

    assert!(
        output.status.success(),
        "fnec failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("unknown card 'GE'"),
        "GE should be parsed and not reported as unknown, got:\n{stderr}"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let z_re = stdout
        .lines()
        .find_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 8 && parts[0] == "1" && parts[1] == "26" {
                parts[6].parse::<f64>().ok()
            } else {
                None
            }
        })
        .expect("no feedpoint row in output");
    let z_im = stdout
        .lines()
        .find_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 8 && parts[0] == "1" && parts[1] == "26" {
                parts[7].parse::<f64>().ok()
            } else {
                None
            }
        })
        .expect("no feedpoint row in output");

    // PH9-CHK-006: values corrected after the ground-image current-direction sign
    // fix (was 81.91 + j16.42, the wrong-sign ground effect). FND-156 moved them
    // again (was 73.86 + j12.23): the free-end rows no longer shorten the wire.
    // FND-158 once more (was 77.41 + j41.67): the image makes the current
    // asymmetric, which the cos-only homogeneous term could not represent.
    // FND-227 (was 74.28 + j40.20): free wire ends refined into thirds.
    // FND-504 (was 74.76 + j42.78): the linear basis is the default.
    // FND-529 (was 75.01 + j44.10): the current of a wire's tip.
    // nec2c: 74.79 + j43.94, on nine times the segments 75.07 + j44.38.
    assert!(
        (z_re - 75.071404).abs() < 0.05,
        "Z_RE mismatch for GE1 PEC deck: got {z_re}, expected ~75.07"
    );
    assert!(
        (z_im - 44.462742).abs() < 0.05,
        "Z_IM mismatch for GE1 PEC deck: got {z_im}, expected ~44.46"
    );
}

#[test]
fn gn_type2_runs_without_deferred_warning_and_changes_impedance() {
    // GN type 2 is mapped to the simple finite-ground path and must not use
    // the deferred-ground warning.
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck =
        "GW 1 51 0 0 4.718 0 0 15.282 0.001\nGE\nGN 2 0 0 0 13.0 0.005\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    let deck_path = common::TempDeck::new("gn2.nec", deck);

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec for GN type 2 diagnostics test: {e}"));

    assert!(
        output.status.success(),
        "fnec failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("GN type 2 is not yet supported"),
        "Phase-1 should not emit old deferred GN2 warning, got:\n{stderr}"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let z_re = stdout
        .lines()
        .find_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 8 && parts[0] == "1" && parts[1] == "26" {
                parts[6].parse::<f64>().ok()
            } else {
                None
            }
        })
        .expect("no feedpoint row in output");

    // PH9-CHK-006: corrected after the ground-image sign fix (was 78.17);
    // FND-156 end-row fix (was 72.86); FND-158 sin homogeneous term (was 77.04);
    // FND-227 free ends refined into thirds (was 75.99);
    // FND-504 the linear basis is the default (was 76.47);
    // FND-529 the current of a wire's tip (was 76.73);
    // FND-526 the surface wave is in the default solve (was 76.79).
    assert!(
        (z_re - 76.328293).abs() < 0.05,
        "GN2 regression mismatch: got Z_RE={z_re}, expected ~76.33"
    );
}

#[test]
fn gn_type2_medium_params_run_without_deferred_warning() {
    // Phase-1: GN is not parsed; the old "GN type 2 is not yet supported"
    // deferred-ground warning must NOT appear, even with medium parameters.
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck =
        "GW 1 51 0 0 4.718 0 0 15.282 0.001\nGE\nGN 2 0 0 0 13.0 0.005\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    let deck_path = common::TempDeck::new("gn2-params.nec", deck);

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec for GN medium params test: {e}"));

    assert!(
        output.status.success(),
        "fnec failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("GN type 2 is not yet supported"),
        "GN2 with medium params should not use deferred warning, got:\n{stderr}"
    );
}

#[test]
fn gn_negative1_null_ground_is_silent_free_space() {
    // GN -1 cancels a previous GN statement (NEC spec §3.3); when it is the
    // only GN card the solver must treat it as free-space WITHOUT emitting the
    // deferred-ground warning.
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck =
        "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGN -1\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    let deck_path = common::TempDeck::new("gn-neg1.nec", deck);

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec for GN -1 test: {e}"));

    assert!(
        output.status.success(),
        "fnec failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("warning: GN type -1 is not yet supported"),
        "GN -1 should NOT emit a deferred-ground warning, got:\n{stderr}"
    );

    // GN -1 should produce free-space results matching the free-space dipole.
    let stdout = String::from_utf8_lossy(&output.stdout);
    let z_re = stdout
        .lines()
        .find_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 8 && parts[0] == "1" && parts[1] == "26" {
                parts[6].parse::<f64>().ok()
            } else {
                None
            }
        })
        .expect("no feedpoint row in output");

    assert!(
        (z_re - 79.70).abs() < 0.1,
        "Z_RE mismatch for GN -1 deck: got {z_re}, expected ~79.70 (free-space)"
    );
}

#[test]
fn buried_wire_with_active_ground_fails_fast_with_actionable_error() {
    // Buried wire with active ground must fail fast with actionable diagnostics.
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck =
        "GW 1 51 0 0 -15.282 0 0 -4.718 0.001\nGE\nGN 2 0 0 0 13.0 0.005\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    let deck_path = common::TempDeck::new("gn2-buried.nec", deck);

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec for buried-wire guardrail test: {e}"));

    assert!(
        !output.status.success(),
        "buried-wire deck with active ground should fail, stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error: unsupported buried-wire geometry for active ground model"),
        "expected buried-wire guardrail error, got:\n{stderr}"
    );
}

#[test]
fn interface_touching_wire_with_active_ground_fails_fast_with_material_context() {
    // The scoped finite-ground path only supports strictly above-ground wires.
    // Touching the z=0 interface must fail fast with active-medium context.
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck =
        "GW 1 51 0 0 0.0 0 0 10.564 0.001\nGE 1\nGN 2 0 0 0 13.0 0.005\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    // `GE 1`: with `GE 0` the deck is refused earlier, for leaving the base
    // unjoined (FND-242), before the finite-ground contact refusal it tests here.
    let deck_path = common::TempDeck::new("gn2-interface.nec", deck);

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec for interface-touch guardrail test: {e}"));

    assert!(
        !output.status.success(),
        "interface-touching deck with active ground should fail, stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error: unsupported buried-wire geometry for active ground model"),
        "expected buried-wire guardrail error, got:\n{stderr}"
    );
    assert!(
        stderr.contains("eps_r=13.000") && stderr.contains("sigma=0.005000"),
        "expected finite-ground material context in diagnostic, got:\n{stderr}"
    );
    assert!(
        stderr.contains("z > 0"),
        "expected strict above-ground guidance in diagnostic, got:\n{stderr}"
    );
}

#[test]
fn near_ground_wire_with_active_ground_runs_without_deferred_warning() {
    // Near-ground wire with GN2 is a supported active-ground path.
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck =
        "GW 1 51 0 0 0.5 0 0 11.064 0.001\nGE\nGN 2 0 0 0 13.0 0.005\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    let deck_path = common::TempDeck::new("gn2-near-ground.nec", deck);

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec for near-ground GN2 test: {e}"));

    assert!(
        output.status.success(),
        "near-ground deck should succeed, stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("GN type 2 is not yet supported"),
        "Phase-1 should not emit deferred GN2 warning, got:\n{stderr}"
    );
    assert!(
        !stderr.contains("unsupported buried-wire geometry for active ground model"),
        "Phase-1 should not emit buried-wire error (no active ground), got:\n{stderr}"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let z_re = stdout
        .lines()
        .find_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 8 && parts[0] == "1" && parts[1] == "26" {
                parts[6].parse::<f64>().ok()
            } else {
                None
            }
        })
        .expect("no feedpoint row in output");

    // PH9-CHK-006: corrected after the ground-image sign fix (was 69.44). This
    // near-ground vertical dipole gains resistance from ground: +18.0 Ω in
    // nec2c, and +18.0 here since the surface wave is in the default solve (FND-526;
    // 93.77 Ω by the reflection coefficient, +14.1). (This pin read 97.16, a +18.3
    // delta, between FND-156 and FND-158: the cos-only homogeneous term's error
    // cancelled the RCM model's, and the match was coincidence. 92.73 until
    // FND-227 refined the free ends, 93.37 until the linear basis became the
    // default, FND-504, 93.70 until FND-529's current at a wire's tip, 97.70 until FND-588's width of
    // the feed's gap.)
    assert!(
        (z_re - 97.758077).abs() < 0.05,
        "near-ground GN2 regression mismatch: got Z_RE={z_re}, expected ~97.76"
    );
}

// PH9-CHK-006: low-height finite-ground guard. Below ~0.1 λ the reflection-
// coefficient impedance is only approximate (the Sommerfeld surface wave is not
// modelled), so fnec warns where that solve was asked for; higher antennas and free space
// stay quiet, and so does the default, which has the wave (FND-526).
fn run_deck(deck: &str, name: &str, args: &[&str]) -> String {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = common::TempDeck::new(&format!("{name}.nec"), deck);
    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--solver")
        .arg("hallen")
        .args(args)
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("failed to run fnec: {e}"));
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn low_horizontal_dipole_over_finite_ground_warns() {
    // λ/2 horizontal dipole at 0.1 λ (2.11 m) over GN0 average ground.
    let deck = "GW 1 21 -5.28 0 2.11 5.28 0 2.11 0.001\nGN 0 0 0 0 13 0.005\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let rcm = ["--ground-solver", "rcm"];
    let stderr = run_deck(deck, "lowground", &rcm);
    assert!(
        stderr.contains("above finite ground") && stderr.contains("Sommerfeld"),
        "low antenna over finite ground must warn about the approximate near-ground impedance; \
         stderr:\n{stderr}"
    );
    let stderr = run_deck(deck, "lowground", &[]);
    assert!(!stderr.contains("warning"), "{stderr}");
}

#[test]
fn high_dipole_over_finite_ground_is_quiet() {
    // Same dipole at 0.25 λ (5.28 m): reflection-coefficient ≈ Sommerfeld here, no warning.
    let deck = "GW 1 21 -5.28 0 5.28 5.28 0 5.28 0.001\nGN 0 0 0 0 13 0.005\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let stderr = run_deck(deck, "highground", &["--ground-solver", "rcm"]);
    assert!(
        !stderr.contains("above finite ground"),
        "an antenna ≥ 0.2 λ over finite ground must not trip the low-height guard; stderr:\n{stderr}"
    );
}

#[test]
fn low_dipole_free_space_is_quiet() {
    // No ground → the low-height guard must never fire (free space has no near-ground effect).
    let deck =
        "GW 1 21 -5.28 0 2.11 5.28 0 2.11 0.001\nGE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let stderr = run_deck(deck, "lowfree", &[]);
    assert!(
        !stderr.contains("above finite ground"),
        "free-space deck must not trip the finite-ground low-height guard; stderr:\n{stderr}"
    );
}

/// A deck through the CLI: (exit success, stderr).
fn run_cli(name: &str, args: &[&str], deck: &str) -> (bool, String, String) {
    let path = common::TempDeck::new(&format!("{name}.nec"), deck);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .arg(&path)
        .output()
        .expect("run fnec");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The first feedpoint impedance of a run's report.
fn feed_z(stdout: &str) -> (f64, f64) {
    let f: Vec<f64> = stdout
        .lines()
        .skip_while(|l| *l != "FEEDPOINTS")
        .nth(2)
        .expect("feedpoint row")
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    (f[6], f[7])
}

/// A remedy the refusal names, run at two meshes against nec2c's converged value
/// (its 9× mesh): within `tol` × |Z| at the coarse mesh, within half that at the
/// fine one, and nearer there or within half a percent on both. "It solves" is not enough — a run can be accepted and
/// wrong, and an earlier wording named a remedy one solver answered 200 Ω off
/// (FND-238, FND-240).
fn assert_remedy_converges(
    name: &str,
    args: &[&str],
    decks: [String; 2],
    reference: (f64, f64),
    tol: f64,
) {
    let scale = reference.0.hypot(reference.1);
    let mut errs = Vec::new();
    for deck in &decks {
        let (ok, stdout, stderr) = run_cli(name, args, deck);
        assert!(ok, "{name}: the remedy must solve:\n{stderr}");
        let z = feed_z(&stdout);
        errs.push(((z.0 - reference.0).hypot(z.1 - reference.1), z));
    }
    eprintln!("{name}: {errs:?} against {reference:?}");
    assert!(
        errs[0].0 < tol * scale,
        "{name}: coarse {:?} vs {reference:?}",
        errs[0].1
    );
    assert!(
        errs[1].0 < 0.5 * tol * scale,
        "{name}: fine {:?} vs {reference:?}",
        errs[1].1
    );
    assert!(
        errs[1].0 < errs[0].0 || errs.iter().all(|e| e.0 < 0.005 * scale),
        "{name}: refining moved away from nec2c"
    );
}

/// The finite-ground contact refusal says why — NEC-2's own answer does not
/// converge there — and names two models that do solve; each is run here and
/// checked against nec2c, so the message cannot point at a refusal or a wrong answer.
#[test]
fn the_finite_ground_contact_refusal_names_models_that_solve() {
    let tail = "EX 0 1 1 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let (ok, _, stderr) = run_cli(
        "gn2-contact",
        &[],
        &format!("GW 1 21 0 0 0 0 0 5.28 .001\nGE 1\nGN 2 0 0 0 13 .005\n{tail}"),
    );
    assert!(!ok, "contact with finite ground must be refused:\n{stderr}");
    for says in [
        "does not converge",
        "GN 1 with the ground loss as a series resistance at the base",
        "radials raised strictly above the ground (z > 0) and solved with --solver mpie",
    ] {
        assert!(stderr.contains(says), "missing {says:?} in:\n{stderr}");
    }

    // GN 1 and a 30-ohm base loss: nec2c 69.505+j22.904, 69.657+j22.975 and
    // 69.744+j23.038 at 21, 63 and 189 segments (captured 2026-10-13).
    let base =
        |n: u32| format!("GW 1 {n} 0 0 0 0 0 5.28 .001\nGE 1\nGN 1\nLD 4 1 1 1 30 0\n{tail}");
    assert_remedy_converges(
        "gn1-base-loss",
        &[],
        [base(21), base(63)],
        (69.744, 23.038),
        0.015,
    );

    // A vertical and two radials raised 1 m over GN 2, 11 segments each and three
    // times that: nec2c 35.116+j3.355, 35.193+j3.549 and 35.237+j3.696 at 1x, 3x and
    // 9x (captured 2026-10-13). On --solver mpie, as the refusal says. Since FND-239
    // the segment length near the ground no longer matters: 0.25 m segments 0.05 m
    // and 0.1 m up are gated in mpie_ground_image.rs.
    let raised = |s: u32| {
        let n = 11 * s;
        let feed = 2 * s - (s - 1) / 2;
        format!(
            "GW 1 {n} 0 0 1 0 0 6.28 .001\nGW 2 {n} 0 0 1 5.3 0 1 .001\n\
             GW 3 {n} 0 0 1 -5.3 0 1 .001\nGE 0\nGN 2 0 0 0 13 .005\n\
             EX 0 1 {feed} 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n"
        )
    };
    assert_remedy_converges(
        "gn2-raised-radials",
        &["--solver", "mpie"],
        [raised(1), raised(3)],
        (35.237, 3.696),
        0.04,
    );
}
