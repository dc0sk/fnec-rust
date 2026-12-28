// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// FND-526, FND-561: the default basis has the surface wave of a real ground
// in the solve, so the impedance, the power and the gain are one antenna's. It corrected
// the impedance alone, after a solve over the simpler ground.
//
// nec2c 1.3.1 on nine times each mesh, 2026-12-27, `GN 2` 13 / 0.005, 29.9 MHz: the feed
// row's impedance and the power gains at 20, 40 and 60 degrees, broadside.

use std::process::{Command, Output};

mod common;

const SOMMERFELD: [&str; 2] = ["--ground-solver", "sommerfeld"];
const RCM: [&str; 2] = ["--ground-solver", "rcm"];
const TAIL: &str = "FR 0 1 0 0 29.9 0\nRP 0 3 1 1000 20 90 20 0\nEN\n";
const SOIL: &str = "GN 2 0 0 0 13 0.005\n";

/// A 5 m level wire `h` up, of radius `a`, on `n` segments fed at the middle one.
fn level(h: f64, a: f64, n: u32, ground: &str) -> String {
    let feed = n.div_ceil(2);
    format!("CE\nGW 1 {n} -2.5 0 {h} 2.5 0 {h} {a}\nGE\n{ground}EX 0 1 {feed} 0 1 0\n{TAIL}")
}

fn inverted_v() -> String {
    format!(
        "CE\nGW 1 21 -2.3 0 .3 0 0 1.3 .001\nGW 2 21 0 0 1.3 2.3 0 .3 .001\nGE\n{SOIL}\
         EX 0 1 21 0 1 0\n{TAIL}"
    )
}

fn fnec(args: &[&str], deck: &str) -> (String, String) {
    let path = common::TempDeck::new("surface-wave.nec", deck);
    let o: Output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .arg(path.path())
        .output()
        .expect("run fnec");
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let err = text(&o.stderr);
    assert!(o.status.success(), "{err}");
    (text(&o.stdout), err)
}

/// The numbers of the `n` rows two lines under `heading`.
fn rows(out: &str, heading: &str, n: usize) -> Vec<Vec<f64>> {
    let at = |l: &str| l.split_whitespace().map(|t| t.parse().unwrap()).collect();
    let skip = if heading == "FEEDPOINTS" { 2 } else { 3 };
    let found: Vec<Vec<f64>> = out
        .lines()
        .skip_while(|l| *l != heading)
        .skip(skip)
        .take(n)
        .map(at)
        .collect();
    assert_eq!(found.len(), n, "{heading}: {out}");
    found
}

#[test]
fn impedance_and_gain_over_real_ground_are_nec2cs() {
    for (name, deck, z, gains) in [
        (
            "0.3 m",
            level(0.3, 0.001, 41, SOIL),
            (87.407, 57.457),
            [-3.96, -5.31, -8.35],
        ),
        (
            "0.1 m",
            level(0.1, 0.001, 41, SOIL),
            (125.83, 116.34),
            [-6.85, -8.21, -11.27],
        ),
        (
            "inverted V",
            inverted_v(),
            (70.164, 74.987),
            [1.48, 0.28, -2.59],
        ),
    ] {
        let (out, err) = fnec(&[], &deck);
        common::assert_diag_field(&err, "gsolver", "sommerfeld-applied");
        assert!(
            out.contains("\nGROUND_SOLVER sommerfeld-applied\n"),
            "{out}"
        );
        assert_eq!(out, fnec(&SOMMERFELD, &deck).0);
        let (_, err_rcm) = fnec(&RCM, &deck);
        common::assert_diag_field(&err_rcm, "gsolver", "rcm");
        assert!(!err.contains("warning"), "{name}: {err}");
        let f = &rows(&out, "FEEDPOINTS", 1)[0];
        let off = (f[6] - z.0).hypot(f[7] - z.1) / z.0.hypot(z.1);
        assert!(off < 2e-3, "{name}: {f:?} for {z:?}");
        // The current printed is the current of that impedance.
        let i2 = f[4] * f[4] + f[5] * f[5];
        let vi = (f[4] / i2, -f[5] / i2);
        let off = (vi.0 - f[6]).hypot(vi.1 - f[7]) / f[6].hypot(f[7]);
        assert!(off < 1e-3, "{name}: {f:?}");
        for (row, want) in rows(&out, "RADIATION_PATTERN", 3).iter().zip(gains) {
            assert!((row[2] - want).abs() < 0.02, "{name}: {row:?} for {want}");
        }
    }
}

/// Beyond five heights a segment the run says so, once, with the mesh that would do and
/// the solver that takes this one, and has the simpler ground's result.
#[test]
fn a_segment_over_five_heights_long_is_declined() {
    let deck = level(0.02, 0.001, 21, SOIL);
    let ((out, err), (plain, _)) = (fnec(&[], &deck), fnec(&RCM, &deck));
    common::assert_diag_field(&err, "gsolver", "sommerfeld-declined-resolution");
    assert!(err.contains("more than 5 times its height"), "{err}");
    assert!(err.contains("tag 1: 51 segments or more"), "{err}");
    assert!(err.contains("re-run with `--solver mpie`"), "{err}");
    assert!(!err.contains("--ground-solver"), "{err}");
    assert_eq!(err.matches("warning:").count(), 1, "{err}");
    let numbers = |s: &str| s.split("GROUND_SOLVER").next().unwrap().to_owned();
    assert_eq!(numbers(&out), numbers(&plain));
    assert_ne!(out, plain);
    let (_, err) = fnec(&[], &level(0.02, 0.001, 51, SOIL));
    common::assert_diag_field(&err, "gsolver", "sommerfeld-applied");
    // 4.0 heights: solved.
    let (_, err) = fnec(&SOMMERFELD, &level(0.02, 0.001, 63, SOIL));
    common::assert_diag_field(&err, "gsolver", "sommerfeld-applied");
}

/// Where nothing confirms the result the run warns, once, and still solves; and the
/// low-ground warning does not send a deck there.
#[test]
fn an_unconfirmed_result_is_warned_about_and_not_advised() {
    let sea = "GN 2 0 0 0 80 4\n";
    let sweep = |d: String| d.replace("FR 0 1 0 0 29.9 0", "FR 0 3 0 0 29.9 0.1");
    for (deck, said) in [
        (
            sweep(level(0.05, 0.01, 41, SOIL)),
            Some("5.0 wire radii above the ground"),
        ),
        (sweep(level(0.1, 0.001, 41, sea)), Some("σ/ωε0 = 2405")),
        // The same ground under a wire 0.2 wavelengths up.
        (level(2.0, 0.001, 41, sea), None),
        (level(0.1, 0.001, 41, SOIL), None),
    ] {
        let (_, err) = fnec(&SOMMERFELD, &deck);
        let warned = err.lines().filter(|l| l.contains("no reliable reference"));
        assert_eq!(warned.count(), usize::from(said.is_some()), "{err}");
        assert!(said.is_none_or(|s| err.contains(s)), "{err}");
        common::assert_diag_field(&err, "gsolver", "sommerfeld-applied");
        let (_, plain) = fnec(&RCM, &deck);
        let advice = plain.lines().find(|l| l.contains("above finite ground"));
        if let Some(l) = advice {
            assert_eq!(
                l.contains("--ground-solver sommerfeld"),
                said.is_none(),
                "{l}"
            );
        }
        assert_eq!(advice.is_none(), deck.contains(" 0 2 2.5"), "{plain}");
    }
}

/// A current source gives the voltage source's impedance.
#[test]
fn a_current_source_reads_the_same_antenna() {
    let deck = level(0.3, 0.001, 41, SOIL);
    let z = |d: &str| {
        let f = rows(&fnec(&SOMMERFELD, d).0, "FEEDPOINTS", 1).remove(0);
        (f[6], f[7])
    };
    let (v, i) = (z(&deck), z(&deck.replace("EX 0 1", "EX 4 1")));
    assert!((v.0 - i.0).hypot(v.1 - i.1) < 1e-3, "{v:?} {i:?}");
}

/// A receiving antenna: the current table of one direction and the pattern of many are over
/// the same ground. Two unlike wires, since on one wire the ground changes every direction
/// alike and a pattern in decibels cannot show it.
#[test]
fn a_receiving_antennas_currents_and_pattern_have_the_surface_wave() {
    let deck = |ex: &str| {
        format!(
            "CE\nGW 1 21 -2.5 0 .3 2.5 0 .3 .001\nGW 2 21 -2 1.5 .6 2.2 1.5 .6 .001\nGE\n\
             GN 2 0 0 0 13 0.005\n{ex}\nFR 0 1 0 0 29.9 0\nEN\n"
        )
    };
    let peak = |args: &[&str], theta: u32| {
        let (out, _) = fnec(args, &deck(&format!("EX 1 1 1 0 {theta} 20 35")));
        let table = out.lines().skip_while(|l| *l != "CURRENTS").skip(2);
        table
            .map_while(|l| {
                let t: Vec<f64> = l.split_whitespace().map_while(|t| t.parse().ok()).collect();
                (t.len() >= 4).then(|| t[2].hypot(t[3]))
            })
            .fold(0.0, f64::max)
    };
    let sweep = deck("EX 1 3 1 0 0 20 35 40 0");
    let mut tables = Vec::new();
    for (args, label) in [
        (&SOMMERFELD[..], "sommerfeld-applied"),
        (&RCM[..], "rcm"),
        (
            &["--ground-solver", "sommerfeld", "--hallen-basis", "pulse"][..],
            "sommerfeld-declined-receive",
        ),
    ] {
        let (out, err) = fnec(args, &sweep);
        common::assert_diag_field(&err, "gsolver", label);
        let applied = label == "sommerfeld-applied";
        assert_eq!(err.contains("the received current uses"), !applied, "{err}");
        assert!(!err.contains("feedpoint impedance uses"), "{err}");
        let pattern = rows(&out, "RECEIVE_PATTERN", 3);
        let peaks = [0, 40, 80].map(|t| peak(args, t));
        let most = peaks.iter().copied().fold(0.0, f64::max);
        for (row, p) in pattern.iter().zip(peaks) {
            let want = 20.0 * (p / most).log10();
            assert!((row[2] - want).abs() < 2e-3, "{label}: {row:?} for {want}");
        }
        tables.push(pattern);
    }
    // Too coarse for this height: said of the currents, and without the MPIE, which takes
    // no wave.
    let coarse = sweep.replace("GW 1 21", "GW 1 3");
    let (_, err) = fnec(&SOMMERFELD, &coarse);
    common::assert_diag_field(&err, "gsolver", "sommerfeld-declined-resolution");
    assert!(
        err.contains("solved by the ground's reflection coefficient alone"),
        "{err}"
    );
    assert!(err.contains("give each wire of tag 1"), "{err}");
    assert!(!err.contains("mpie"), "{err}");
    let moved = (0..3).any(|k| (tables[0][k][2] - tables[1][k][2]).abs() > 0.1);
    assert!(moved, "{tables:?}");
}
