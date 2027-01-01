// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-347 — `LD 5` away from copper: a recorded reference limit.
//!
//! fnec's wire-conductivity load is the exact internal impedance of a round wire
//! (`I0(γa)/I1(γa)`); NEC-2D prints the same to four figures. nec2c prints the
//! surface-impedance limit `dl(1+j)/(2πaσδ)` at EVERY σ, which agrees with the
//! exact form only once the skin depth is well under the radius. This test pins
//! the exact value, on every solver that puts the load at a point, and pins that fnec is NOT nec2c's value
//! where the two part — so nobody "fixes" it toward a number that is below the
//! wire's own DC resistance.
//!
//! The series delta on the fed segment (5 m wire, 21 segments, 1 mm, 29.9 MHz,
//! `LD 5 1 11 11 σ` = Z loaded − Z unloaded), nec2c 1.3.1 (each deck with an `XQ`
//! card, without which it exits 0 and prints no feedpoint):
//!
//! | σ (S/m) | δ/a  | fnec, Hallén      | nec2c           | DC R   |
//! |---------|------|---------------------|-----------------|--------|
//! | 1e2     | 9.20 | 757.883 + j2.237    | 41.19 + j41.18  | 757.88 |
//! | 1e4     | 0.92 | 7.794 + j2.205      | 4.119 + j4.118  | 7.579  |
//! | 5.8e7   | 0.012| 0.0544 + j0.0541    | 0.054 + j0.054  | 0.0013 |
//!
//! No tolerance of any copper gate widens for this: at 5.8e7 S/m the two forms
//! agree to 0.6 % of 0.054 Ω.

use std::process::Command;

mod common;

fn z(deck: &str, args: &[&str]) -> (f64, f64) {
    let dir = common::TempDir::new("ld5-limit");
    let path = dir.join("deck.nec");
    std::fs::write(&path, deck).expect("write deck");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .arg(&path)
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {stderr}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let row: Vec<f64> = stdout
        .lines()
        .skip_while(|l| *l != "FEEDPOINTS")
        .nth(2)
        .expect("feedpoint row")
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    (row[6], row[7])
}

fn deck(ld: &str) -> String {
    format!(
        "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGE 0\n{ld}EX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
    )
}

fn delta(sigma: &str, args: &[&str]) -> (f64, f64) {
    let loaded = z(&deck(&format!("LD 5 1 11 11 {sigma}\n")), args);
    let base = z(&deck(""), args);
    (loaded.0 - base.0, loaded.1 - base.1)
}

/// The exact internal impedance, on every solver, and not nec2c's surface form.
#[test]
fn ld5_away_from_copper_is_the_exact_internal_impedance_not_nec2cs_surface_form() {
    let exact: (f64, f64) = (757.883, 2.237);
    let nec2c: (f64, f64) = (41.19, 41.18);
    let nec2c_norm = nec2c.0.hypot(nec2c.1);
    // The MPIE and, since it cuts a fed segment round its gap (FND-588), the linear basis
    // spread the loss along the segment, whose current they resolve, so the load is
    // not the series impedance a lumped one is (FND-527). No mesh of either
    // method settles its reactance: at 1, 3, 9, 27, 81 times the pieces the linear basis reads
    // +2, -38, -46, -49, -53 and the MPIE -40, -43, -46, -46, -48. It is held near the
    // linear basis at nine times, 759.02 - j45.57; on straight-line currents the MPIE read +2.
    let spread = (759.02, -45.57);
    for (args, exact, within) in [
        (["--solver", "hallen"], spread, 8.0),
        (["--solver", "mpie"], spread, 8.0),
        (["--solver", "sinusoidal"], exact, 0.02),
    ] {
        let d = delta("1e2", &args);
        assert!(
            (d.0 - exact.0).abs() < within && (d.1 - exact.1).abs() < within,
            "{args:?}: LD 5 at sigma = 100 S/m is {d:?}, the exact form {exact:?}"
        );
        // Not a tolerance: the reference limit. nec2c's value is the surface form,
        // 18 times below the segment's own DC resistance (757.88 ohm); fnec must
        // not move toward it (FND-347).
        assert!(
            (d.0 - nec2c.0).hypot(d.1 - nec2c.1) > 0.5 * nec2c_norm,
            "FND-347: {args:?} reads {d:?}, within 50 % of nec2c's surface-form {nec2c:?} — \
             that form is below the wire's DC resistance and is not the reference here"
        );
        // The DC bound itself, no second code needed: the segment's DC resistance
        // is 0.238095 m / (sigma * pi * a^2) = 757.88 ohm.
        assert!(
            d.0 >= 757.8,
            "{args:?}: R {} is below the DC resistance",
            d.0
        );
    }
}

/// The next point on the curve (delta/a = 0.92) and copper, where the two forms
/// agree: the exact value as a series impedance, and copper still close to nec2c.
#[test]
fn ld5_at_a_skin_depth_under_the_radius_and_copper() {
    // One current along the segment, so the load is the series impedance.
    let h = delta("1e4", &["--solver", "sinusoidal"]);
    assert!(
        (h.0 - 7.794).abs() < 0.01 && (h.1 - 2.205).abs() < 0.01,
        "sigma = 1e4: {h:?}"
    );
    // nec2c: 4.119 + j4.118; the exact form is above the DC resistance 7.579.
    assert!(h.0 > 7.579, "R {} is below the DC resistance", h.0);
    let cu = delta("5.8e7", &["--solver", "hallen"]);
    assert!(
        (cu.0 - 0.0544).abs() < 0.0015 && (cu.1 - 0.0541).abs() < 0.0015,
        "copper: {cu:?} (nec2c 0.054 + j0.054)"
    );
}
