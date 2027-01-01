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
            // `linear` cuts a fed segment round its gap in no pieces under a micrometre
            // (FND-588), so coarser in the small drawing.
            let same = if args.is_empty() { 1e-3 } else { 1e-6 };
            assert!(off < same, "{name} {args:?}: {small:?} {large:?} {off}");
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

/// A taper of `n` pieces from radius `r0` to `r1` up `z`, from `z0` on, as one wire a piece.
fn taper(n: u32, z0: f64, len: f64, r0: f64, r1: f64) -> Vec<(u32, [f64; 6], f64)> {
    let at = |i: u32| z0 + len * f64::from(i) / f64::from(n);
    (0..n)
        .map(|i| {
            let r = r0 * (r1 / r0).powf(f64::from(i) / f64::from(n - 1));
            (1, [0.0, 0.0, at(i), 0.0, 0.0, at(i + 1)], r)
        })
        .collect()
}

/// FND-549: a taper of 41 pieces, each step 0.6 % and under a micrometre, reads as the larger
/// drawing, where each is a step by itself: up one way, up and down again (its ends alike),
/// with a corner in it, beside a plain wire, and on the ground, where it was 15 % off.
#[test]
fn a_taper_in_many_small_steps_reads_as_the_larger_drawing() {
    let up = taper(41, 0.0, 5.0, 1e-4, 1.27e-4);
    let mut both = taper(21, 0.0, 2.5, 1e-4, 1.12e-4);
    both.extend(taper(20, 2.5, 2.5, 1.12e-4, 1e-4));
    let mut corner = up.clone();
    corner.push((15, [0.0, 0.0, 5.0, 3.0, 0.0, 5.0], 1.27e-4));
    let mut beside = up.clone();
    beside.push((15, [0.0, 0.0, 5.0, 0.0, 0.0, 7.0], 1.27e-4));
    let ground = "GE 1\nGN 1\nEX 0 1 1 0 1 0\n";
    let free = "GE 0\nEX 0 9 1 0 1 0\n";
    for (name, gw, rest, least) in [
        ("mast", &up, ground, 3.0),
        ("free", &up, free, 0.2),
        ("up and down", &both, free, 0.2),
        ("corner", &corner, free, 0.2),
        ("beside", &beside, free, 0.2),
    ] {
        for args in [&[][..], &["--hallen-basis", "pulse"]] {
            let [small, large] = [1.0, 1e3].map(|s| z(name, &drawn(gw, rest, 13.72, s), args));
            assert!(
                apart(small, large) < 1e-4,
                "{name} {args:?}: {small:?} {large:?}"
            );
            // And the taper matters: the plain wire is somewhere else.
            let plain: Vec<_> = gw.iter().map(|&(n, p, _)| (n, p, 1e-4)).collect();
            let plain = z(name, &drawn(&plain, rest, 13.72, 1.0), args);
            assert!(
                apart(small, plain) > least,
                "{name} {args:?}: {plain:?} {small:?}"
            );
        }
    }
}

/// A slanted taper whose coordinates are rounded has a kink at every joint, here of up to
/// 1e-3 rad, and is a taper all the same: 16 of its 677 Ω were lost.
#[test]
fn a_taper_goes_on_through_the_kinks_of_rounded_coordinates() {
    let at = |i: u32, u: f64| (5.3534368 * f64::from(i) / 63.0 * u * 1e4).round() / 1e4;
    let p = |i: u32| [at(i, 0.3005), at(i, 0.2003), at(i, 0.9325)];
    let gw: Vec<_> = (0..63)
        .map(|i| {
            let (a, b) = (p(i), p(i + 1));
            let r = 3e-5 * (2.0_f64 / 3.0).powf(f64::from(i) / 62.0);
            (1, [a[0], a[1], a[2], b[0], b[1], b[2]], r)
        })
        .collect();
    let rest = "GE 1\nGN 1\nEX 0 1 1 0 1 0\n";
    for args in [&[][..], &["--hallen-basis", "pulse"]] {
        let [small, large] = [1.0, 1e3].map(|s| z("kinks", &drawn(&gw, rest, 7.0, s), args));
        assert!(apart(small, large) < 1e-4, "{args:?}: {small:?} {large:?}");
        assert!((-677.5..-676.5).contains(&small.1), "{args:?}: {small:?}");
    }
}

/// One taper has one answer as a `GC` card, a wire a piece, and those wires out of order and
/// every third turned round.
#[test]
fn a_taper_has_one_answer_however_it_is_written() {
    let n = 21;
    let pieces = taper(n, 0.0, 5.0, 1e-4, 1.12e-4);
    let rest = |tag: u32, seg: u32| format!("GE 1\nGN 1\nEX 0 {tag} {seg} 0 1 0\n");
    let card = |i: usize, turned: bool| {
        let (_, p, r) = pieces[i];
        let (a, b) = if turned { (p[5], p[2]) } else { (p[2], p[5]) };
        format!("GW {} 1 0 0 {a:e} 0 0 {b:e} {r:e}\n", i + 1)
    };
    let fr = "FR 0 1 0 0 13.72 0\n";
    let gc = format!(
        "GW 1 {n} 0 0 0 0 0 5 0\nGC 0 0 1 1e-4 1.12e-4\n{}{fr}",
        rest(1, 1)
    );
    let apiece: String = (0..n as usize).map(|i| card(i, false)).collect();
    let shuffled: String = (0..n as usize)
        .map(|i| card(i * 8 % n as usize, i * 8 % n as usize % 3 == 2))
        .collect();
    for args in [&[][..], &["--hallen-basis", "pulse"]] {
        let one = z("gc", &gc, args);
        for cards in [&apiece, &shuffled] {
            let other = z("gw", &format!("{cards}{}{fr}", rest(1, 1)), args);
            assert!(
                apart(one, other) < 1e-4,
                "{args:?}: {one:?} {other:?}\n{cards}"
            );
        }
    }
}

/// Every step counts from a spread of 1 % on, over the whole straight wire; a taper of less
/// is one radius, as before.
#[test]
fn a_taper_counts_from_one_per_cent_on() {
    for (ratio, counts) in [(1.009, false), (1.011, true)] {
        let gw = taper(21, 0.0, 5.0, 5e-5, 5e-5 * ratio);
        let rest = "GE 1\nGN 1\nEX 0 1 1 0 1 0\n";
        let [small, large] = [1.0, 1e3].map(|s| z("mast", &drawn(&gw, rest, 13.72, s), &[]));
        // In the larger drawing the spread is over a micrometre in both.
        let off = apart(small, large);
        assert_eq!(off < 1e-4, counts, "{ratio}: {small:?} {large:?}");
        assert!(off < 0.5, "{ratio}: {off}");
    }
}

/// Two halves of a wire whose radii differ by a rounding are one wire, also where the antenna
/// has a real step elsewhere: counted, it moved `pulse` by 1.6 Ω.
#[test]
fn a_rounding_in_the_radius_is_no_step_beside_a_real_one() {
    let bent = |second: f64| {
        [
            (11, [0.0, 0.0, 9.0, 0.0, 0.0, 14.0], 5e-3),
            (11, [0.0, 0.0, 14.0, 3.0, 0.0, 14.0], 1e-3),
            (11, [3.0, 0.0, 14.0, 6.0, 0.0, 14.0], second),
        ]
    };
    let rest = "GE 0\nEX 0 1 6 0 1 0\n";
    for args in [&[][..], &["--hallen-basis", "pulse"]] {
        let [equal, rounded, step] = [1e-3, 1.0000002e-3, 1.0005e-3]
            .map(|r| z("rounding", &drawn(&bent(r), rest, 14.0, 1.0), args));
        assert!(
            apart(equal, rounded) < 1e-2,
            "{args:?}: {equal:?} {rounded:?}"
        );
        assert_ne!(equal, step, "{args:?}");
    }
}
