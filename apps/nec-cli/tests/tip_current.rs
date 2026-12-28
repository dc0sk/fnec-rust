// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-529: the current of the default solve near a wire's tip, seen from the outside.
//!
//! It went to zero at a tip in a straight line, and on a mesh of common size that was most
//! of the error left: 0.9 dB in the back gain of a Yagi of 11 segments an element.

use std::process::Command;

mod common;

/// What `fnec` prints for `body`.
fn run(name: &str, body: &str, args: &[&str]) -> String {
    let deck = common::TempDeck::new(&format!("fnec-tip-{name}-{}", std::process::id()), body);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu"])
        .args(args)
        .arg(&deck)
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{stderr}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The feed's impedance in a report: the row after the `FEEDPOINTS` header.
fn impedance(report: &str) -> (f64, f64) {
    let mut lines = report.lines().skip_while(|l| *l != "FEEDPOINTS");
    let row = lines.nth(2).expect("a feed row");
    let v: Vec<f64> = row
        .split_whitespace()
        .map(|t| t.parse().expect("a number"))
        .collect();
    (v[6], v[7])
}

/// The gain of a three-element Yagi of `n` segments an element, forward and back, in dBi.
fn yagi(n: usize) -> [f64; 2] {
    let card = |tag: u32, x: f64, h: f64| format!("GW {tag} {n} {x} {} 0 {x} {h} 0 0.005\n", -h);
    let wires = card(1, -1.8, 2.63) + &card(2, 0.0, 2.49) + &card(3, 1.3, 2.35);
    let body = format!(
        "CE\n{wires}GE 0\nEX 0 2 {} 0 1 0\nFR 0 1 0 0 28.5 0\nRP 0 1 2 1000 90 0 0 180\nEN\n",
        n / 2 + 1
    );
    let text = run(&format!("yagi{n}"), &body, &[]);
    let rows: Vec<f64> = text
        .lines()
        .skip_while(|l| !l.starts_with("THETA PHI"))
        .skip(1)
        .take(2)
        .map(|l| {
            let gain = l.split_whitespace().nth(2).expect("a gain");
            gain.parse().expect("a number")
        })
        .collect();
    rows.try_into().expect("two directions")
}

/// A Yagi's back gain is a difference of nearly equal fields, so it shows what the
/// impedance hides. At 11 segments an element it is within 0.1 dB of nine times as many,
/// where it was 0.93 dB off; those agree with a mesh graded toward the tips, whose current
/// takes nothing from the drawn shape, −14.851 dBi.
#[test]
fn a_yagis_back_gain_is_right_on_a_common_mesh() {
    let (coarse, fine) = (yagi(11), yagi(99));
    println!("11 segments {coarse:?}, 99 segments {fine:?} dBi");
    assert!((fine[1] + 14.851).abs() < 0.05, "{fine:?}");
    assert!((coarse[1] - fine[1]).abs() < 0.1, "{coarse:?}, {fine:?}");
    assert!((coarse[0] - fine[0]).abs() < 0.01, "{coarse:?}, {fine:?}");
}

/// The horizontal dipole a quarter wave over ground of the comparison with the converged
/// values (`hallen-gate`, F13 and F14), at 31 segments: 1.3 and under 2 of the limit's own
/// uncertainties off, where 3.0 and 3.3 were left. Over real ground with the surface
/// wave in the solve: the default ground model is itself 1.6 Ω from the limit there.
#[test]
fn a_dipole_over_ground_is_near_its_limit_at_31_segments() {
    for (ground, args, limit, unit, most) in [
        ("GN 1", &[][..], (96.384_214, 77.277_213), 0.252_447, 1.5),
        (
            "GN 2 0 0 0 13 0.005",
            &["--ground-solver", "sommerfeld"][..],
            (90.893_095, 61.309_901),
            0.207_511,
            2.0,
        ),
    ] {
        let body = format!(
            "CE\nGW 1 31 -5.3534368 0 5.3534368 5.3534368 0 5.3534368 0.001\nGE 0\n{ground}\n\
             EX 0 1 16 0 1 0\nFR 0 1 0 0 14 0\nEN\n"
        );
        let (re, im) = impedance(&run("ground", &body, args));
        let off = (re - limit.0).hypot(im - limit.1) / unit;
        println!("{ground}: {re} + j{im}, {off:.2} units off (tol {most})");
        assert!(off < most, "{ground}: {off} units");
    }
}
