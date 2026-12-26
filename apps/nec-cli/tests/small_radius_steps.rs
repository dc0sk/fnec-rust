// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-517: a radius step under a micrometre is a step where it is more than 1 % of the
//! wire. The reference is the same lossless antenna drawn larger, with the frequency lowered
//! as much, whose impedance is the same and whose steps are over a micrometre.

mod common;

use std::process::Command;

fn z(name: &str, cards: &str, args: &[&str]) -> (f64, f64) {
    let deck = common::TempDeck::new(name, &format!("CE\n{cards}EN\n"));
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg(deck.path())
        .args(["--exec", "cpu", "--output-format", "json"])
        .args(args)
        .output()
        .expect("fnec runs");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{cards}{said}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    let r = v.get(0).unwrap_or(&v).clone();
    (r["z_re"].as_f64().unwrap(), r["z_im"].as_f64().unwrap())
}

fn apart(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// `cards` with every length times `s` and the frequency (MHz) divided by it.
fn drawn(gw: &[(u32, [f64; 6], f64)], rest: &str, mhz: f64, s: f64) -> String {
    let mut t = String::new();
    for (i, (n, p, r)) in gw.iter().enumerate() {
        let p = p.map(|x| format!("{:e}", x * s)).join(" ");
        t += &format!("GW {} {n} {p} {:e}\n", i + 1, r * s);
    }
    t + rest + &format!("FR 0 1 0 0 {:e} 0\n", mhz / s)
}

/// A corner, a junction, a closed loop and a wire standing on the ground, each of wires of
/// 0.05 and 0.5 µm radius: read as one radius, the corner was 19 % off.
#[test]
fn a_step_under_a_micrometre_on_thin_wire_reads_as_the_larger_drawing() {
    const THICK: f64 = 5e-7;
    const THIN: f64 = 5e-8;
    let corner = [
        (51, [0.0, 0.0, 3e-4, 0.0, 2.24e-4, 3e-4], THICK),
        (51, [0.0, 0.0, 3e-4, -2.44e-4, 5e-5, 4e-4], THIN),
    ];
    let tee = [
        corner[0],
        corner[1],
        (21, [0.0, 0.0, 3e-4, 2e-4, -5e-5, 4e-4], THICK),
    ];
    let line = [
        (21, [0.0, 0.0, 0.0, 0.0, 0.0, 1.5e-4], THICK),
        (21, [0.0, 0.0, 1.5e-4, 0.0, 0.0, 3e-4], THIN),
    ];
    let square = [
        (11, [0.0, 0.0, 3e-4, 1e-4, 0.0, 3e-4], THICK),
        (11, [1e-4, 0.0, 3e-4, 1e-4, 1e-4, 3e-4], THIN),
        (11, [1e-4, 1e-4, 3e-4, 0.0, 1e-4, 3e-4], THIN),
        (11, [0.0, 1e-4, 3e-4, 0.0, 0.0, 3e-4], THIN),
    ];
    for (name, gw, rest) in [
        ("corner", &corner[..], "GE 0\nEX 0 1 3 0 1 0\n"),
        ("tee", &tee[..], "GE 0\nEX 0 1 3 0 1 0\n"),
        ("line", &line[..], "GE 0\nEX 0 1 5 0 1 0\n"),
        ("square", &square[..], "GE 0\nEX 0 1 6 0 1 0\n"),
        ("mast", &line[..], "GE 1\nGN 1\nEX 0 1 3 0 1 0\n"),
    ] {
        for args in [&[][..], &["--hallen-basis", "pulse"]] {
            let [small, large] = [1.0, 1e4].map(|s| z(name, &drawn(gw, rest, 299_000.0, s), args));
            let off = apart(small, large) / large.0.hypot(large.1);
            assert!(off < 1e-6, "{name} {args:?}: {small:?} {large:?} {off}");
        }
    }
}

/// On a dipole of 50 µm wire whose last third is thicker, the step counts from 1 % on. Below
/// it is still read as none, which loses 0.25 Ω here and up to 0.5 elsewhere; the larger drawing has the node.
#[test]
fn the_step_counts_from_one_per_cent_on() {
    let l = 10.7068736 / 3.0;
    let wire = |ratio: f64| {
        [
            (14, [0.0, 0.0, 0.0, 0.0, 0.0, 2.0 * l], 5e-5),
            (7, [0.0, 0.0, 2.0 * l, 0.0, 0.0, 3.0 * l], 5e-5 * ratio),
        ]
    };
    let rest = "GE 0\nEX 0 1 11 0 1 0\n";
    for (ratio, step) in [(1.009, false), (1.011, true), (1.019, true)] {
        let [small, large] =
            [1.0, 1e3].map(|s| z("dipole", &drawn(&wire(ratio), rest, 14.0, s), &[]));
        let off = apart(small, large);
        if step {
            assert!(off < 1e-4, "{ratio}: {small:?} {large:?}");
        } else {
            assert!((0.05..0.25).contains(&off), "{ratio}: {small:?} {large:?}");
        }
    }
}
