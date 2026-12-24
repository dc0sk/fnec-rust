// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-375 — a finite `GN` with a negative relative permittivity is refused.
//!
//! Before the fix fnec solved every negative ε_r as ε_r = 0 without a word: the
//! permittivity's division guard (`sommerfeld.rs`, `eps_r.max(1e-6)`) clamped it,
//! so `GN 0 0 0 0 -13 0.005` under the vertical dipole below read
//! 79.486665 + j38.155650, digit-identical to its ε_r = 0 card. nec2c 1.3.1
//! (measured 2026-12-06) is no reference there: it gives 80.594 + j40.668 for
//! `GN 0` and −NAN −NAN at exit 0 for `GN 2` with ε_r = −13 (and −80), finite
//! numbers for −1 and −0.5. The controls are unchanged: ε_r = 13, 0.5 and 0 with
//! σ = 0.005 (ε_r = 0 is a pure-conductivity medium, which nec2c solves alike at 0
//! and 1e-6: 79.639 + j40.782), `GN 1` (F1 ignored with its warning) and the
//! negative-σ form of the loss (FND-194).
use std::process::Command;

mod common;

/// nec2c 1.3.1 on the vertical dipole over `GN 0 0 0 0 13 0.005`, on nine times the
/// pieces; it was 80.079 + j41.458, on the deck's own mesh, until the linear basis
/// became the default (FND-504).
const NEC2C_EPS13: (f64, f64) = (80.73, 42.27);

/// A 5 m vertical dipole from z = 5 m, 21 segments, centre-fed, 29.9 MHz.
fn vertical(gn: &str) -> String {
    format!("CE\nGW 1 21 0 0 5 0 0 10 0.001\nGE 0\n{gn}\nEX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n")
}

/// `fnec --solver hallen` on `deck`: Ok((feedpoint Z, stderr)) or Err(stderr).
fn fnec(deck: &str) -> Result<((f64, f64), String), String> {
    let dir = common::TempDir::new("gn-eps");
    let path = dir.join("deck.nec");
    std::fs::write(&path, deck).expect("write deck");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--solver", "hallen"])
        .arg(&path)
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.status.success() {
        return Err(stderr);
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.lines().any(|l| l == "HALLEN_BASIS linear"),
        "the default basis is linear:\n{stdout}"
    );
    let row: Vec<f64> = stdout
        .lines()
        .skip_while(|l| *l != "FEEDPOINTS")
        .nth(2)
        .expect("feedpoint row")
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    Ok(((row[6], row[7]), stderr))
}

#[test]
fn a_negative_permittivity_on_a_finite_ground_is_refused_by_field_and_line() {
    // nec2c: GN 0 -13 80.594 + j40.668, GN 2 -13 NaN, GN 2 -1 80.434 + j40.654;
    // fnec solved each as ε_r = 0 (79.486665 + j38.155650).
    for gn in [
        "GN 0 0 0 0 -13 0.005",
        "GN 2 0 0 0 -13 0.005",
        "GN 2 0 0 0 -80 0.005",
        "GN 0 0 0 0 -1 0.005",
        "GN 0 0 0 0 -0.5 0.005",
        "GN 0 0 0 0 -13",
    ] {
        let d = vertical(gn);
        let err = match fnec(&d) {
            Err(e) => e,
            Ok((z, _)) => panic!("{gn}: solved {z:?}, expected a refusal"),
        };
        let line = err
            .lines()
            .find(|l| l.starts_with("error:"))
            .unwrap_or_else(|| panic!("{gn}: no error line:\n{err}"));
        assert!(
            line.contains("line 4: GN field 5") && line.contains("cannot be negative"),
            "{gn}: {line}"
        );
    }
}

#[test]
fn the_controls_still_solve() {
    let ((r, x), _) = fnec(&vertical("GN 0 0 0 0 13 0.005")).expect("ε_r = 13");
    assert!(
        (r - NEC2C_EPS13.0).abs() <= 0.005 * NEC2C_EPS13.0
            && (x - NEC2C_EPS13.1).abs() <= 0.07 * NEC2C_EPS13.1,
        "ε_r = 13: {r} + j{x} vs nec2c {NEC2C_EPS13:?}"
    );
    for gn in [
        "GN 0 0 0 0 0.5 0.005",
        // A pure-conductivity medium: solved, not refused.
        "GN 0 0 0 0 0 0.005",
        "GN 2 0 0 0 0 0.005",
        // NEC's other form of the loss, a negative σ (FND-194), is read.
        "GN 0 0 0 0 13 -5",
    ] {
        let ((r, x), _) = fnec(&vertical(gn)).unwrap_or_else(|e| panic!("{gn}: refused: {e}"));
        assert!(
            r.is_finite() && x.is_finite() && r > 0.0,
            "{gn}: {r} + j{x}"
        );
    }
    // GN 1 ignores F1, as nec2c does, and says so.
    let (_, stderr) =
        fnec(&vertical("GN 1 0 0 0 -13 0.005")).unwrap_or_else(|e| panic!("GN 1: refused: {e}"));
    assert!(
        stderr.contains("GN field 5 ignored"),
        "GN 1 must warn that F1 is ignored:\n{stderr}"
    );
}
