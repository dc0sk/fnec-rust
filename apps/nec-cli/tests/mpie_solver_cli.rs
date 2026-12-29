// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// PH9-CHK-007 MPIE Phase E — `--solver mpie` CLI wiring.
//
// The opt-in mixed-potential EFIE is now reachable from the CLI. It reuses the
// whole feedpoint / far-field / report path (its per-segment currents are aligned
// to the deck segments), so these contract tests drive `fnec --solver mpie`
// end-to-end and check the reported impedance is physical — including the
// degree-3 Y-junction that the Hallén solver returns garbage for.

use std::path::PathBuf;
use std::process::Command;

mod common;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn run_fnec(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .current_dir(workspace_root())
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec: {e}"))
}

/// Write a deck to a unique temp path and return it.
fn write_deck(name: &str, body: &str) -> common::TempDeck {
    common::TempDeck::new(&format!("fnec_mpie_{name}.nec"), body)
}

/// Parse `Z_RE Z_IM` from the FEEDPOINTS data line of a report.
fn feedpoint_z(stdout: &str) -> (f64, f64) {
    let mut lines = stdout.lines();
    while let Some(l) = lines.next() {
        if l.trim_start().starts_with("FEEDPOINTS") {
            let _header = lines.next();
            let data = lines.next().expect("feedpoint data line");
            let f: Vec<f64> = data
                .split_whitespace()
                .filter_map(|t| t.parse().ok())
                .collect();
            assert!(f.len() >= 8, "unexpected feedpoint line: {data}");
            return (f[6], f[7]);
        }
    }
    panic!("no FEEDPOINTS section in:\n{stdout}");
}

const DIPOLE: &str = "\
CM half-wave dipole 14.2 MHz
CE
GW 1 41 0.0 0.0 -5.2782 0.0 0.0 5.2782 0.001
GE 0
FR 0 1 0 0 14.2 0
EX 0 1 21 0 1.0 0.0
XQ
EN
";

/// A straight λ/2 dipole solves to a physical impedance whose reactance tracks
/// nec2c (~+46 Ω). This once contrasted MPIE with "the Hallén ~32 Ω low offset";
/// that was FND-156, a Hallén end-row defect, and fixed Hallén reads +42 Ω too.
#[test]
fn dipole_mpie_reports_physical_impedance() {
    let deck = write_deck("dipole", DIPOLE);
    let out = run_fnec(&["--solver", "mpie", deck.to_str().unwrap()]);
    assert!(out.status.success(), "mpie dipole failed: {:?}", out);
    let (r, x) = feedpoint_z(&String::from_utf8_lossy(&out.stdout));
    assert!((70.0..80.0).contains(&r), "R={r} out of dipole range");
    assert!((35.0..50.0).contains(&x), "X={x} not near nec2c +44.7");
}

/// The degree-3 Y-junction — which the Hallén solver cannot feed at the junction
/// (it returns unphysical R≈8, X≈−960) — solves to a physical impedance on the
/// MPIE path.
#[test]
fn y_junction_mpie_solves() {
    let deck = write_deck(
        "yjunction",
        "\
CM Y-junction, feed mid arm 1
CE
GW 1 20 0.0 0.0 0.0 5.0 0.0 0.0 0.001
GW 2 20 0.0 0.0 0.0 -2.5 4.330127 0.0 0.001
GW 3 20 0.0 0.0 0.0 -2.5 -4.330127 0.0 0.001
GE 0
FR 0 1 0 0 14.2 0
EX 0 1 10 0 1.0 0.0
XQ
EN
",
    );
    let out = run_fnec(&["--solver", "mpie", deck.to_str().unwrap()]);
    assert!(out.status.success(), "mpie Y-junction failed: {:?}", out);
    let (r, _x) = feedpoint_z(&String::from_utf8_lossy(&out.stdout));
    // Physical radiation resistance (nec2c 67.215 Ω on this deck, 67.018 at 27×;
    // feed slightly off-centre here),
    // decisively unlike the Hallén junction-fed garbage (R≈8).
    assert!((40.0..90.0).contains(&r), "Y-junction R={r} not physical");
}

/// The reported feedpoint impedance must be independent of the `EX` source
/// voltage (MoM is linear: Z = V/I with I ∝ V). Regression for the bug where the
/// MPIE always solved at 1 V, so a deck with EX voltage ≠ 1 V had its impedance
/// scaled by that voltage.
#[test]
fn mpie_impedance_is_independent_of_source_voltage() {
    let deck_1v = write_deck("dipole_1v", DIPOLE);
    let deck_2v = write_deck(
        "dipole_2v",
        &DIPOLE.replace("EX 0 1 21 0 1.0 0.0", "EX 0 1 21 0 2.0 0.0"),
    );
    let z1 = feedpoint_z(&String::from_utf8_lossy(
        &run_fnec(&["--solver", "mpie", deck_1v.to_str().unwrap()]).stdout,
    ));
    let z2 = feedpoint_z(&String::from_utf8_lossy(
        &run_fnec(&["--solver", "mpie", deck_2v.to_str().unwrap()]).stdout,
    ));
    assert!(
        (z1.0 - z2.0).abs() < 1e-3 && (z1.1 - z2.1).abs() < 1e-3,
        "impedance must not depend on source voltage: 1V={z1:?} vs 2V={z2:?}"
    );
}

/// A deck joining a fat and a thin wire solves without a caveat that its radii are not
/// modelled on both solvers; Hallén says only that no reference value exists for a step
/// (FND-504), the MPIE nothing. The MPIE models each segment's own radius (PH10-CHK-003), and Hallén
/// takes the step on the section graph (FND-252). The MPIE used one radius for
/// the whole geometry and warned; then Hallén warned, solving the step with one
/// homogeneous solution across it.
#[test]
fn mixed_radii_are_modelled_by_both_solvers() {
    let deck = write_deck(
        "mixed_radii",
        "\
CM mixed-radius collinear dipole (fat + thin halves)
CE
GW 1 20 0.0 0.0 -2.5 0.0 0.0 0.0 0.002
GW 2 20 0.0 0.0 0.0 0.0 0.0 2.5 0.0005
GE 0
FR 0 1 0 0 14.2 0
EX 0 1 10 0 1.0 0.0
XQ
EN
",
    );
    let out = run_fnec(&["--solver", "mpie", deck.to_str().unwrap()]);
    assert!(out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("radius"), "{stderr}");
    let out = run_fnec(&["--solver", "hallen", deck.to_str().unwrap()]);
    assert!(out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    let label = "this radius step, but no trusted reference value exists for radius steps";
    assert_eq!(stderr.matches(label).count(), 1, "{stderr}");
    assert!(!stderr.contains("FND-252"), "{stderr}");
}

/// The MPIE stamps an `LD` load (PH10-CHK-004): a 100 Ω reactance on the fed
/// segment adds exactly j100 to the input impedance. A `TL` it has no solve for,
/// so that deck is refused by name rather than solved with the line ignored.
#[test]
fn loads_solve_and_networks_are_refused_with_mpie() {
    let loaded = "\
CM loaded dipole
CE
GW 1 41 0.0 0.0 -5.2782 0.0 0.0 5.2782 0.001
GE 0
LD 4 1 21 21 0.0 100.0
FR 0 1 0 0 14.2 0
EX 0 1 21 0 1.0 0.0
XQ
EN
";
    let z = |name: &str, text: &str| {
        let deck = write_deck(name, text);
        let out = run_fnec(&["--solver", "mpie", deck.to_str().unwrap()]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        feedpoint_z(&String::from_utf8_lossy(&out.stdout))
    };
    let (r1, x1) = z("loaded", loaded);
    let (r0, x0) = z("unloaded", &loaded.replace("LD 4 1 21 21 0.0 100.0\n", ""));
    assert!(
        (r1 - r0).abs() < 1e-4 && (x1 - x0 - 100.0).abs() < 1e-4,
        "loaded {r1} + j{x1}, unloaded {r0} + j{x0}"
    );
    let deck = write_deck(
        "networked",
        &loaded.replace("LD 4 1 21 21 0.0 100.0", "TL 1 15 1 27 50.0 0.0 0 0 0 0"),
    );
    let out = run_fnec(&["--solver", "mpie", deck.to_str().unwrap()]);
    assert!(!out.status.success(), "expected TL rejection");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("TL") && stderr.contains("not supported with --solver mpie"),
        "missing TL rejection message:\n{stderr}"
    );
}

/// A degree-3 Y junction the section graph refuses is refused on the DEFAULT
/// (Hallén) solver (FND-251) — results are not silently changed, and no longer
/// solved under a warning, 2 to 18 times off nec2c — and the refusal points the
/// user to `--solver mpie` as the fix, which solves it.
#[test]
fn guarded_topology_is_refused_and_recommends_mpie() {
    // A dipole with a T beside it whose one-segment run is too short to split (FND-504):
    // the section graph refuses it (FND-162), so the default solve does (FND-251).
    let stub = common::STUB_TEE;
    let deck = write_deck(
        "yguard",
        &format!(
            "CE\nGW 1 21 0 0 -5.282 0 0 5.282 .001\n{stub}GE 0\nFR 0 1 0 0 14.2 0\n\
             EX 0 1 11 0 1.0 0.0\nEN\n"
        ),
    );
    let out = run_fnec(&[deck.to_str().unwrap()]); // no --solver flag
    let stderr = String::from_utf8_lossy(&out.stderr);
    // The status decides: the warning this replaced also named `--solver mpie`.
    assert!(
        !out.status.success(),
        "the default solver must refuse the T:\n{stderr}"
    );
    assert!(
        stderr.contains("three or more wires meet") && stderr.contains("--solver mpie"),
        "the refusal should name the junction and recommend --solver mpie:\n{stderr}"
    );
    // And using the MPIE explicitly solves it, without the Hallén caveat.
    let out2 = run_fnec(&["--solver", "mpie", deck.to_str().unwrap()]);
    assert!(out2.status.success());
    let stderr2 = String::from_utf8_lossy(&out2.stderr);
    assert!(
        !stderr2.contains("unreliable"),
        "MPIE solve should not emit the unreliable-topology warning:\n{stderr2}"
    );
}

/// `--solver mpie` composes with `--output-format json` — the feedpoint impedance
/// is emitted in the machine-readable stream like any other solver.
#[test]
fn mpie_composes_with_json_output() {
    let deck = write_deck("dipole_json", DIPOLE);
    let out = run_fnec(&[
        "--solver",
        "mpie",
        "--output-format",
        "json",
        deck.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "mpie+json failed: {out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\"z_re\":79.") && stdout.contains("\"z_im\":45."),
        "expected MPIE feedpoint Z in JSON:\n{stdout}"
    );
}

/// `--solver mpie` composes with a multi-point `FR` frequency sweep — one
/// feedpoint section per frequency.
#[test]
fn mpie_composes_with_frequency_sweep() {
    let deck = write_deck(
        "dipole_sweep",
        "\
CM dipole sweep
CE
GW 1 41 0 0 -5.2782 0 0 5.2782 0.001
GE 0
FR 0 3 0 0 14.0 0.2
EX 0 1 21 0 1.0 0.0
EN
",
    );
    let out = run_fnec(&["--solver", "mpie", deck.to_str().unwrap()]);
    assert!(out.status.success(), "mpie+sweep failed: {out:?}");
    let n_feedpoints = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.trim_start().starts_with("FEEDPOINTS"))
        .count();
    assert_eq!(n_feedpoints, 3, "expected 3 swept feedpoint sections");
}

/// `--solver mpie` over finite ground produces a radiation pattern (MPIE currents
/// feed the existing far-field sum) and does NOT emit the reflection-coefficient
/// low-ground warning — the MPIE models the Sommerfeld surface wave in its Z-matrix.
#[test]
fn mpie_ground_pattern_and_no_rcm_warning() {
    let deck = write_deck(
        "dipole_ground_rp",
        "\
CM horizontal dipole over GN2 with pattern
CE
GW 1 41 -5.2782 0 2.1 5.2782 0 2.1 0.001
GE 0
GN 2 0 0 0 13.0 0.005
FR 0 1 0 0 14.2 0
EX 0 1 21 0 1.0 0.0
RP 0 19 1 1000 0 0 10 0
EN
",
    );
    let out = run_fnec(&["--solver", "mpie", deck.to_str().unwrap()]);
    assert!(out.status.success(), "mpie ground+RP failed: {out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("RADIATION_PATTERN"),
        "expected a radiation pattern:\n{stdout}"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("reflection-coefficient approximation"),
        "MPIE models the surface wave; the RCM low-ground warning must not fire:\n{stderr}"
    );
}

// VERIFIES: NFR-004 (numerical compatibility vs reference within tolerances)
/// The same antenna written two legal ways must report the same feedpoint
/// impedance. An apex-fed inverted-V can be entered either as a continuous chain
/// (`GW` 1 runs tip → apex, `GW` 2 runs apex → tip) or "start-to-start" (both
/// `GW` cards run apex → tip). The MPIE's nodal basis takes its reference current
/// direction from the incidence order of the fed node's arms, which opposes the
/// driven segment's own tangent in the second form.
///
/// Regression: the CLI rebuilt `V/I` from the per-segment currents without
/// re-referencing them to the `EX` source polarity, so the start-to-start form
/// reported a *negative* resistance (−40.6 − j8.0 Ω) for an antenna the chain form
/// solved correctly at +40.7 + j8.1 Ω (nec2c 43.5 + j12.4).
#[test]
fn mpie_feedpoint_z_is_independent_of_gw_direction() {
    // λ/4 arms at ±45° in the xz-plane, tips at 0.05 λ, apex above them.
    // (λ = 21.1121 m at 14.2 MHz; arm = 5.2780 m; horizontal/vertical leg 3.7321 m.)
    let chain = write_deck(
        "invv_chain",
        "\
CM apex-fed inverted-V, continuous chain (tip -> apex -> tip)
CE
GW 1 20 -3.732135 0.0 1.055607 0.0 0.0 4.787742 0.001
GW 2 20 0.0 0.0 4.787742 3.732135 0.0 1.055607 0.001
GE 0
FR 0 1 0 0 14.2 0
EX 0 1 20 0 1.0 0.0
XQ
EN
",
    );
    let s2s = write_deck(
        "invv_s2s",
        "\
CM apex-fed inverted-V, both wires written outward from the apex
CE
GW 1 20 0.0 0.0 4.787742 -3.732135 0.0 1.055607 0.001
GW 2 20 0.0 0.0 4.787742 3.732135 0.0 1.055607 0.001
GE 0
FR 0 1 0 0 14.2 0
EX 0 1 1 0 1.0 0.0
XQ
EN
",
    );

    let out_chain = run_fnec(&["--solver", "mpie", chain.to_str().unwrap()]);
    let out_s2s = run_fnec(&["--solver", "mpie", s2s.to_str().unwrap()]);
    assert!(
        out_chain.status.success(),
        "chain form failed: {out_chain:?}"
    );
    assert!(
        out_s2s.status.success(),
        "start-to-start form failed: {out_s2s:?}"
    );

    let (r_chain, x_chain) = feedpoint_z(&String::from_utf8_lossy(&out_chain.stdout));
    let (r_s2s, x_s2s) = feedpoint_z(&String::from_utf8_lossy(&out_s2s.stdout));

    // Both must be passive and near nec2c's 43.5 + j12.4 Ω.
    assert!(
        (30.0..55.0).contains(&r_chain) && (30.0..55.0).contains(&r_s2s),
        "unphysical R: chain={r_chain}, start-to-start={r_s2s}"
    );
    // The two forms feed adjacent nodes (a half-segment apart), so agree to ~1%.
    assert!(
        (r_chain - r_s2s).abs() / r_chain < 0.02 && (x_chain - x_s2s).abs() < 1.0,
        "GW direction changed the answer: chain={r_chain}+j{x_chain}, \
         start-to-start={r_s2s}+j{x_s2s}"
    );

    // And the negative-resistance tripwire must stay silent on a passive antenna.
    let stderr = String::from_utf8_lossy(&out_s2s.stderr);
    assert!(
        !stderr.contains("negative resistance"),
        "unexpected negative-resistance warning:\n{stderr}"
    );
}

// ---------------------------------------------------------------------------
// Pinned acceptance values (FND-007)
// ---------------------------------------------------------------------------
//
// The tests above assert *ranges*, which is the right gate for "is this
// physical" but the wrong one for "does every frontend get the same answer".
// `solve_mpie_session` is now shared, so these pin the CLI's exact digits: any
// other frontend adopting the MPIE must reproduce them, and a refactor that
// quietly moves an answer fails here rather than in a range that still contains
// it. The Y-junction is the load-bearing case — it is the topology the MPIE
// exists for, and the Hallén path answers it with R≈8 garbage, so a mis-routed
// solver fails this loudly instead of passing on a dipole both solvers agree on.

/// Pin: straight λ/2 dipole in free space.
#[test]
fn mpie_dipole_pinned_impedance() {
    let deck = write_deck("pin_dipole", DIPOLE);
    let out = run_fnec(&["--solver", "mpie", deck.to_str().unwrap()]);
    assert!(out.status.success(), "mpie dipole failed: {out:?}");
    let (r, x) = feedpoint_z(&String::from_utf8_lossy(&out.stdout));
    assert!(
        // FND-157: was 74.437414 + j41.753720 until the near-term singularity was
        // extracted; nec2c on this deck gives 79.107 + j45.047.
        (r - 79.452755).abs() < 0.05 && (x - 45.294223).abs() < 0.05,
        "MPIE dipole moved: got {r} + j{x}, pinned 79.452755 + j45.294223"
    );
}

/// Pin: degree-3 Y-junction — the topology the Hallén basis cannot feed.
#[test]
fn mpie_y_junction_pinned_impedance() {
    let deck = write_deck(
        "pin_yjunction",
        "\
CM Y-junction, feed mid arm 1
CE
GW 1 20 0.0 0.0 0.0 5.0 0.0 0.0 0.001
GW 2 20 0.0 0.0 0.0 -2.5 4.330127 0.0 0.001
GW 3 20 0.0 0.0 0.0 -2.5 -4.330127 0.0 0.001
GE 0
FR 0 1 0 0 14.2 0
EX 0 1 10 0 1.0 0.0
XQ
EN
",
    );
    let out = run_fnec(&["--solver", "mpie", deck.to_str().unwrap()]);
    assert!(out.status.success(), "mpie Y-junction failed: {out:?}");
    let (r, x) = feedpoint_z(&String::from_utf8_lossy(&out.stdout));
    assert!(
        // FND-157: was 63.673674 - j322.199211, 260 Ω of reactance off, on the
        // topology MPIE is recommended for; nec2c on this deck: 67.215 - j63.033.
        // FND-224: 65.437925 - j61.604612 (2.9 %) with the one-node feed; the
        // centred feed is 0.9 % from nec2c.
        (r - 66.978320).abs() < 0.05 && (x - -62.550897).abs() < 0.05,
        "MPIE Y-junction moved: got {r} + j{x}, pinned 66.978320 - j62.550897"
    );
}

/// Pin: horizontal dipole 10 m over `GN 2` finite ground — the near-ground
/// currents case, the third frontier the MPIE retired.
#[test]
fn mpie_over_finite_ground_pinned_impedance() {
    let deck = write_deck(
        "pin_ground",
        "\
CM horizontal dipole over GN2
CE
GW 1 41 -5.2782 0.0 10.0 5.2782 0.0 10.0 0.001
GE 0
GN 2 0 0 0 13.0 0.005
FR 0 1 0 0 14.2 0
EX 0 1 21 0 1.0 0.0
XQ
EN
",
    );
    let out = run_fnec(&["--solver", "mpie", deck.to_str().unwrap()]);
    assert!(out.status.success(), "mpie over ground failed: {out:?}");
    let (r, x) = feedpoint_z(&String::from_utf8_lossy(&out.stdout));
    assert!(
        // FND-157: was 73.857642 + j30.548668; nec2c on this deck: 77.619 + j33.224.
        (r - 78.043978).abs() < 0.05 && (x - 33.455108).abs() < 0.05,
        "MPIE over GN2 moved: got {r} + j{x}, pinned 78.043978 + j33.455108"
    );
}

/// The MPIE solves the deck's own segments (`SolverMode::geometry`), so the
/// free-end refinement of FND-227 must not move it: its impedance and pattern
/// are pinned, at the values of FND-527 (79.147332 + j45.954886 with straight-line currents). Checked when it landed: 59
/// repo decks under `--solver mpie`, stdout and stderr, byte-identical to main's
/// binary. Refining here as well would move the pattern (~1e-3: the far field
/// weights each segment as a point source) where the parity sweep's twin runs
/// could not see it.
///
/// The reactance's last digit moved once since, on purpose: FND-297 b gave the
/// MPIE the ε0 consistent with its μ0 (1/(μ0 c²) for CODATA 2018's 8.8541878128e-12,
/// 5·10⁻¹⁰ relative), and 45.954885 became 45.954886.
#[test]
fn the_mpie_is_not_moved_by_the_free_end_refinement() {
    let out = run_fnec(&[
        "--solver",
        "mpie",
        "--exec",
        "cpu",
        "corpus/dipole-freesp-rp-51seg.nec",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout
            .lines()
            .any(|l| l.starts_with("1 26 ") && l.ends_with(" 79.652594 46.438927")),
        "MPIE feedpoint moved:\n{stdout}"
    );
    assert!(
        stdout
            .lines()
            .any(|l| l.starts_with("90.0000 0.0000 2.1675 ")),
        "MPIE broadside gain moved:\n{stdout}"
    );
}

/// FND-229 — a free-space 90° inverted V fed on the segment beside the apex (the
/// parity sweep's deck) converges to nec2c's own converged value: nec2c on a 9×
/// mesh, the feed on the sub-segment at the original segment's midpoint
/// (`scripts/nec2c-fine-mesh.py`), 54.803 + j121.84.
///
/// It was recorded as a 3 % residual that does not shrink with the mesh, measured
/// against nec2c at the same mesh with the feed kept on the apex segment. That
/// residual is nec2c's: with its source on the segment touching the bend, nec2c at
/// N = 21 / 41 / 81 per arm reads 55.55 + j123.93, 56.00 + j124.65, 56.43 +
/// j125.45 — 1.8, 2.6, 3.3 % from its own converged values for those three feed
/// positions (54.80 + j121.84, 54.83 + j121.85, 54.87 + j121.90) — while the MPIE
/// at N reads 53.91 + j120.12, 54.30 + j120.79, 54.56 + j121.23: 1.6, 1.0, 0.6 %,
/// converging. A bend-angle sweep (180° to 60°, nec2c 9×) shows the same: the MPIE
/// at 9× within 0.2 % of nec2c at every angle.
#[test]
fn an_apex_fed_inverted_v_converges_to_nec2c() {
    let reference: (f64, f64) = (54.803, 121.84);
    let z_at = |s: u32| {
        let n = 21 * s;
        let feed = 21 * s - (s - 1) / 2;
        let deck = write_deck(
            &format!("apex_v_{s}"),
            &format!(
                "CE\nGW 1 {n} -4 0 -2 0 0 2 .001\nGW 2 {n} 0 0 2 4 0 -2 .001\nGE 0\n\
                 EX 0 1 {feed} 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n"
            ),
        );
        let out = run_fnec(&["--solver", "mpie", deck.to_str().unwrap()]);
        assert!(out.status.success(), "{out:?}");
        feedpoint_z(&String::from_utf8_lossy(&out.stdout))
    };
    let dist = |a: (f64, f64)| (a.0 - reference.0).hypot(a.1 - reference.1);
    let scale = reference.0.hypot(reference.1);
    let (coarse, fine) = (z_at(1), z_at(3));
    // Measured: 0.08 % at 1×, 0.14 % at 3×; 1.45 and 0.56 % before FND-527.
    assert!(
        dist(coarse) < 0.003 * scale,
        "1x {coarse:?} vs {reference:?}"
    );
    assert!(dist(fine) < 0.003 * scale, "3x {fine:?} vs {reference:?}");
}

/// FND-369: the same L written in either order reads the same impedance. Arm 1
/// is 7 segments along x, arm 2 is 11 up z, fed on arm 1's third segment; the
/// reversed deck writes arm 2 first, top down, then arm 1 from the bend out.
/// The two orders read 138.396238 + j14.035589 and 138.471424 + j14.343288
/// (0.32 ohm apart): the near-pair integral treated observer and source legs
/// differently, and the fill keeps one triangle. With the near pairs averaged
/// both ways round they agree, and lie within 0.01 ohm of 140.3124 + j18.2150, the
/// value the rule converges on as its observer panels go from 8 to 128 (138.4339 +
/// j14.1883 while the currents were straight lines, FND-527). nec2c 139.06 + j19.06, and
/// 140.74 + j20.54 on 9 times the pieces.
#[test]
fn mpie_answer_does_not_depend_on_the_order_the_cards_are_written() {
    let forward = write_deck(
        "l_forward",
        "CE\nGW 1 7 0 0 0 2.5 0 0 .002\nGW 2 11 2.5 0 0 2.5 0 2.5 .002\nGE 0\n\
         EX 0 1 3 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n",
    );
    let reversed = write_deck(
        "l_reversed",
        "CE\nGW 1 11 2.5 0 2.5 2.5 0 0 .002\nGW 2 7 2.5 0 0 0 0 0 .002\nGE 0\n\
         EX 0 2 5 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n",
    );
    let z = |deck: &common::TempDeck| {
        let out = run_fnec(&["--solver", "mpie", deck.to_str().unwrap()]);
        assert!(out.status.success(), "{out:?}");
        feedpoint_z(&String::from_utf8_lossy(&out.stdout))
    };
    let (a, b) = (z(&forward), z(&reversed));
    let d = (a.0 - b.0).hypot(a.1 - b.1);
    assert!(
        d <= 1e-9 * a.0.hypot(a.1),
        "forward {a:?} vs reversed {b:?}"
    );
    let converged = (140.3124, 18.2150);
    let off = (a.0 - converged.0).hypot(a.1 - converged.1);
    assert!(off <= 0.01, "{a:?} is {off} ohm from {converged:?}");
}
