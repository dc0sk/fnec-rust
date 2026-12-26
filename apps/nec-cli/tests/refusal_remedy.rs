// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// FND-271: a Hallén-only geometry refusal names the MPIE the way each run can
// reach it. The refusal text had "`--solver mpie` on a local run" baked in, which
// `--hosts` and `sweep --resonance` refuse as a flag. Each remedy is joined on in
// one place (`GeometryError::with_mpie_remedy`), so each must appear exactly once.

use std::process::Command;

mod common;

/// A half-circle arc fed one segment in from its end: refused by the Hallén
/// geometry (`CurvedForHallen`), solved by the MPIE. At the end the MPIE refuses
/// the feed (FND-228), and the remedy is not offered (FND-276).
const ARC: &str = "CE\nGA 1 10 0.5 0 180 .001\nGE 0\nEX 0 1 2 0 1 0\nFR 0 1 0 0 30 0\nEN\n";

const CLI: &str = "re-run with `--solver mpie`";
const HOSTS: &str = "run it without `--hosts`, as `fnec --solver mpie`";
const RESONANCE: &str = "solve the deck at the values you want with `fnec --solver mpie`";

fn stderr_of(args: &[&str], deck: &str, name: &str) -> (Option<i32>, String) {
    let deck = common::TempDeck::new(name, deck);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .arg(&deck)
        .output()
        .expect("run fnec");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn a_local_run_is_told_the_flag_once() {
    let (code, err) = stderr_of(&[], ARC, "fnec-remedy-local.nec");
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("bend at every segment"), "{err}");
    assert_eq!(err.matches(CLI).count(), 1, "{err}");
    assert!(!err.contains("on a local run"), "{err}");
}

/// A sinusoidal run builds the same Hallén geometry, so the same remedy.
#[test]
fn a_sinusoidal_run_is_told_the_flag_once() {
    let (code, err) = stderr_of(&["--solver", "sinusoidal"], ARC, "fnec-remedy-sin.nec");
    assert_eq!(code, Some(1), "{err}");
    assert_eq!(err.matches(CLI).count(), 1, "{err}");
}

/// The MPIE solves the arc: the remedy is true for this deck.
#[test]
fn the_remedy_solves_the_deck() {
    let (code, err) = stderr_of(&["--solver", "mpie"], ARC, "fnec-remedy-mpie.nec");
    assert_eq!(code, Some(0), "{err}");
}

/// A deck the MPIE cannot take (a plane wave) is refused without a remedy.
#[test]
fn a_deck_the_mpie_cannot_take_names_no_remedy() {
    let wave = ARC.replace("EX 0 1 2 0 1 0", "EX 1 1 1 0 0 0");
    let (code, err) = stderr_of(&[], &wave, "fnec-remedy-wave.nec");
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("bend at every segment"), "{err}");
    assert!(!err.contains("MPIE solves this deck"), "{err}");
}

/// RFC 5737 TEST-NET-3: never routed, and the refusal must come before any dial.
#[test]
fn a_distributed_run_is_told_to_run_locally() {
    let hosts = common::TempDeck::new(
        "fnec-remedy-hosts.toml",
        "[[worker]]\nhostname = \"203.0.113.1\"\n",
    );
    let hosts_path = hosts.path().to_str().expect("utf-8 path").to_string();
    let (code, err) = stderr_of(&["--hosts", &hosts_path], ARC, "fnec-remedy-dist.nec");
    assert_eq!(code, Some(1), "{err}");
    assert_eq!(err.matches(HOSTS).count(), 1, "{err}");
    assert!(!err.contains(CLI), "{err}");
    assert!(!err.contains("203.0.113.1"), "{err}");
}

/// `sweep --resonance` takes no `--solver`: it names the MPIE as a separate run.
#[test]
fn a_resonance_search_is_told_to_solve_separately() {
    let toml = "[search]\nvar = \"R\"\nlo = 0.4\nhi = 0.6\ntarget_reactance_ohm = 0.0\n\
                tolerance_ohm = 0.5\nmax_iter = 20\n\n[deck]\ntemplate = \"\"\"\n\
                CE\nGA 1 10 $R 0 180 .001\nGE 0\nEX 0 1 2 0 1 0\nFR 0 1 0 0 30 0\nEN\n\"\"\"\n";
    let file = common::TempDeck::new("fnec-remedy-res.nec.toml", toml);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["sweep", "--resonance"])
        .arg(file.path())
        .output()
        .expect("run fnec");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{err}");
    assert_eq!(err.matches(RESONANCE).count(), 1, "{err}");
    assert!(!err.contains(CLI), "{err}");
}

/// The remedy asks the MPIE's own refusals, on the MPIE's own mesh (FND-276).
/// Each of these was told "The MPIE solves this deck", and the MPIE then refused
/// it: fed at the arc's end (FND-228), fed on a one-segment bar between two
/// junctions (no interior node), and the arc standing on perfect ground.
#[test]
fn a_deck_the_mpie_refuses_by_its_geometry_names_no_remedy() {
    // An H of 5 mm legs whose bar is 2.5 µm: too short to split (FND-504), so Hallén
    // refuses the deck, and the MPIE has no node on the bar to feed.
    let h_bar = "CE\nGW 1 10 0 0 0 0 0 .005 1e-7\nGW 2 10 2.5e-6 0 0 2.5e-6 0 .005 1e-7\n\
                 GW 3 1 0 0 .0025 2.5e-6 0 .0025 1e-7\nGE 0\nEX 0 3 1 0 1 0\nFR 0 1 0 0 6000 0\nEN\n";
    let grounded = ARC
        .replace("GE 0", "GE 1\nGN 1")
        .replace("EX 0 1 2", "EX 0 1 5");
    for (name, deck, refusal) in [
        (
            "end",
            ARC.replace("EX 0 1 2", "EX 0 1 1"),
            "a segment at a free wire end",
        ),
        (
            "bar",
            h_bar.to_string(),
            "EX on tag 3 segment 1, which has a junction of three or more",
        ),
        ("ground", grounded, "above the ground plane"),
    ] {
        let (code, err) = stderr_of(&[], &deck, &format!("fnec-remedy-{name}.nec"));
        assert_eq!(code, Some(1), "{name}: {err}");
        assert!(!err.contains("MPIE solves this deck"), "{name}: {err}");
        // And the MPIE does refuse it: the remedy was false.
        let (code, err) = stderr_of(
            &["--solver", "mpie"],
            &deck,
            &format!("fnec-remedy-{name}-m.nec"),
        );
        assert_eq!(code, Some(1), "{name}: {err}");
        assert!(err.contains(refusal), "{name}: {err}");
    }
}

/// The caveats ask the same predicate. A dipole 0.6 m over `GN 2` fed at its end
/// solves on Hallén with the low-ground caveat, which named `--solver mpie`; the
/// MPIE refuses the end feed, and the Sommerfeld correction is not to be trusted
/// there (FND-415), so none is named. Fed at its centre (the control) both are.
#[test]
fn a_caveat_names_the_mpie_only_where_the_mpie_takes_the_deck() {
    let low = |seg: u32| {
        format!(
            "CE\nGW 1 21 0 -2.5 .6 0 2.5 .6 .001\nGE 0\nGN 2 0 0 0 13 .005\n\
             EX 0 1 {seg} 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n"
        )
    };
    let (code, err) = stderr_of(&["--solver", "hallen"], &low(1), "fnec-remedy-low-end.nec");
    assert_eq!(code, Some(0), "{err}");
    assert!(err.contains("above finite ground"), "{err}");
    assert!(!err.contains("--ground-solver sommerfeld"), "{err}");
    assert!(!err.contains(CLI), "{err}");
    let (code, err) = stderr_of(&["--solver", "hallen"], &low(11), "fnec-remedy-low-mid.nec");
    assert_eq!(code, Some(0), "{err}");
    assert!(err.contains("--ground-solver sommerfeld"), "{err}");
    assert!(err.contains(CLI), "{err}");
}
