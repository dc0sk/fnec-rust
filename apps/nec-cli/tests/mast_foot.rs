// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-544: a mast and a wire rising from its foot at 30 degrees, on perfect ground. With
//! the feed on the mast's lowest segment, beside the joint, nec2c is no reference: its
//! currents jump when the feed moves by one segment, and refining settles nothing.

mod common;

use std::process::Command;

/// Mast and wire of 2.5 m in `n` pieces, fed on the mast's segment `k`; with `drawn` the
/// ground is replaced by the image, both masts fed.
fn z(n: u32, k: u32, drawn: bool, args: &[&str]) -> (f64, f64) {
    let (s, c) = f64::to_radians(30.0).sin_cos();
    let (x, h) = (2.5 * s, 2.5 * c);
    let mut cards = format!("CE\nGW 1 {n} 0 0 0 0 0 2.5 .001\nGW 2 {n} 0 0 0 {x} 0 {h} .001\n");
    cards += &if drawn {
        format!(
            "GW 3 {n} 0 0 -2.5 0 0 0 .001\nGW 4 {n} {x} 0 -{h} 0 0 0 .001\nGE 0\n\
             EX 0 1 {k} 0 1 0\nEX 0 3 {} 0 1 0\n",
            n + 1 - k
        )
    } else {
        format!("GE 1\nGN 1\nEX 0 1 {k} 0 1 0\n")
    };
    let deck = common::TempDeck::new("fnd544.nec", &(cards + "FR 0 1 0 0 29.9 0\nEN\n"));
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg(deck.path())
        .args(["--exec", "cpu", "--output-format", "json"])
        .args(args)
        .output()
        .expect("fnec runs");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    let r = v.get(0).unwrap_or(&v).clone();
    (r["z_re"].as_f64().unwrap(), r["z_im"].as_f64().unwrap())
}

fn near(a: (f64, f64), b: (f64, f64), rel: f64) {
    let off = (a.0 - b.0).hypot(a.1 - b.1) / b.0.hypot(b.1);
    assert!(off < rel, "{a:?} and {b:?}: {off}");
}

/// Fed at the foot, `linear` and `pulse` agree over the ground, and the MPIE, which refuses
/// that deck, on the image drawn as wire. nec2c reads 39.40 − j93.80 Ω here, for `linear`'s
/// 29.68 − j85.45; do not tune toward it.
#[test]
fn a_feed_at_the_foot_of_a_mast_with_a_sloping_wire_agrees_across_the_solvers() {
    let linear = z(33, 1, false, &[]);
    near(linear, (29.68, -85.45), 0.001);
    near(linear, z(33, 1, true, &[]), 1e-6);
    near(z(33, 1, true, &["--solver", "mpie"]), linear, 0.03);
    near(z(33, 1, false, &["--hallen-basis", "pulse"]), linear, 0.03);
}

/// Moving the feed up by one segment of 297 moves the answer little: nec2c's goes from
/// 44.90 to 28.21 Ω.
#[test]
fn the_answer_is_continuous_in_the_place_of_the_feed() {
    near(z(297, 1, false, &[]), z(297, 2, false, &[]), 0.01);
}

/// Fed away from the joint nec2c is a reference, here on three times the segments (on
/// these it reads 33.45 − j92.25), and `linear` is within 0.1 % of it.
#[test]
fn a_feed_further_up_the_mast_agrees_with_nec2c() {
    near(z(99, 14, false, &[]), (33.212, -91.985), 0.001);
}
