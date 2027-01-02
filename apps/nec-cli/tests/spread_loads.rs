// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-590: a load per metre (`LD` 2, 3 and 5) has its own term in the linear Hallén basis.
//!
//! Its voltage is spread along the segment, and the source term of a spread voltage is not zero
//! at the segment's own midpoint, as a point's is. Left out, a heavy load per metre on a thick
//! wire settled slowly with the mesh. The reference is a boundary-element solve of the tube
//! itself, 1500 elements, with the load spread along it: X = 45.3 Ω.

mod common;

use std::process::Command;

fn z(name: &str, deck: &str, args: &[&str]) -> (f64, f64) {
    let deck = common::TempDeck::new(name, deck);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg(deck.path())
        .args(["--exec", "cpu", "--output-format", "json"])
        .args(args)
        .output()
        .expect("fnec runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{name}: {stderr}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    (
        v[0]["z_re"].as_f64().expect("R"),
        v[0]["z_im"].as_f64().expect("X"),
    )
}

fn off(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1) / b.0.hypot(b.1)
}

/// A dipole of `length` and `radius` in `n` segments, fed in the middle, with `cards`.
fn dipole(length: f64, radius: f64, mhz: f64, n: usize, cards: &str) -> String {
    let h = 0.5 * length;
    format!(
        "CE\nGW 1 {n} 0 0 -{h} 0 0 {h} {radius}\nGE 0\n{cards}EX 0 1 {} 0 1 0\nFR 0 1 0 0 {mhz} 0\nEN\n",
        n.div_ceil(2)
    )
}

/// j4000 Ω/m at 200 MHz on a 1.5 m wire of 5 mm radius.
fn heavy(n: usize, args: &[&str]) -> (f64, f64) {
    let card = "LD 2 1 0 0 0 3.1830989e-6 0\n";
    z("heavy", &dipole(1.5, 0.005, 200.0, n, card), args)
}

/// 105, 67 and 52 Ω before; 61, 52 and 48 with the segment's own term alone, without the
/// `sinc(k·l/2)` of a spread voltage elsewhere.
#[test]
fn a_heavy_load_per_metre_settles_on_the_tube() {
    for (n, most) in [(45, 14.0), (75, 6.0), (141, 2.5)] {
        let (_, x) = heavy(n, &[]);
        assert!((x - 45.3).abs() < most, "{n}: {x}");
    }
}

/// On λ/15 segments no basis here holds such a load (`linear` read 1163 Ω before, the MPIE
/// reads −185): a wrong answer, pinned so that it is not taken for a right one.
#[test]
fn fifteen_segments_are_too_few_for_it() {
    let (_, x) = heavy(15, &[]);
    assert!((x - 118.8).abs() < 1.0, "{x}");
    let (_, x) = heavy(15, &["--solver", "mpie"]);
    assert!((x + 184.7).abs() < 1.0, "{x}");
}

/// 1 µH/m, a thick insulation's worth, on a half-wave dipole for 20 m: 0.45 % off before, and
/// 0.17 % without the `sinc`.
#[test]
fn a_light_load_per_metre_holds_on_a_coarse_mesh() {
    let at = |n: usize| {
        let card = "LD 2 1 0 0 0 1e-6 0\n";
        let loaded = z("light", &dipole(10.3, 0.001, 14.2, n, card), &[]);
        let bare = z("bare", &dipole(10.3, 0.001, 14.2, n, ""), &[]);
        (loaded.0 - bare.0, loaded.1 - bare.1)
    };
    let (coarse, fine) = (at(21), at(189));
    assert!(off(coarse, fine) < 1e-3, "{coarse:?} {fine:?}");
}

/// Three wires at a joint, which the graph's route solves: 683 Ω before, 565 on a fine mesh.
#[test]
fn a_joint_of_loaded_wires_holds_too() {
    let n = 15;
    let wires: String = ["0 0 -.5 0 0 0", "0 0 0 0 0 .5", "0 0 0 .4 0 0"]
        .iter()
        .enumerate()
        .map(|(i, ends)| format!("GW {} {n} {ends} .003\n", i + 1))
        .collect();
    let loads: String = (1..4)
        .map(|t| format!("LD 2 {t} 0 0 0 3.1830989e-6 0\n"))
        .collect();
    let deck = format!("CE\n{wires}GE 0\n{loads}EX 0 1 8 0 1 0\nFR 0 1 0 0 200 0\nEN\n");
    let (_, x) = z("tee", &deck, &[]);
    assert!((x - 565.0).abs() < 40.0, "{x}");
}

/// A receiving antenna is solved on its own route. Against 225 segments it is 6 % off on 31,
/// 9 % without the `sinc` and over 10 % before.
#[test]
fn a_loaded_antenna_receives_alike_on_a_coarse_mesh() {
    let current = |n: usize| {
        let deck = format!(
            "CE\nGW 1 {n} 0 0 -.75 0 0 .75 .005\nGE 0\nLD 2 1 0 0 0 7.95774725e-7 0\n\
             EX 1 1 1 0 60 0 0 0 0 0\nFR 0 1 0 0 200 0\nEN\n"
        );
        let deck = common::TempDeck::new("receive", &deck);
        let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
            .arg(deck.path())
            .args(["--exec", "cpu"])
            .output()
            .expect("fnec runs");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let mid = n.div_ceil(2).to_string();
        let row = text
            .lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>())
            .find(|w| w.len() > 3 && w[0] == "1" && w[1] == mid)
            .unwrap_or_else(|| panic!("no current of segment {mid}: {text}"));
        let part = |i: usize| row[i].parse::<f64>().expect("a current");
        (part(2), part(3))
    };
    let (coarse, fine) = (current(31), current(225));
    assert!(off(coarse, fine) < 0.07, "{coarse:?} {fine:?}");
}
