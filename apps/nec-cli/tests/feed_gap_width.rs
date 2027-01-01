// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-588: the gap of a source, a port or a lumped load is four wire radii wide in the
//! linear Hallén basis, whatever the mesh.
//!
//! It was as wide as the segment, so a full-wave dipole of 5 mm radius read 593 to 326 Ω on
//! 3 to 75 segments. The references are a boundary-element solve of the tube itself, with the
//! exact kernel and a gap of four radii (465.5 − j667.3 Ω), and the MPIE, whose gap that is.

mod common;

use std::process::Command;

fn run(name: &str, deck: &str, args: &[&str]) -> (Vec<(f64, f64)>, String) {
    let deck = common::TempDeck::new(name, deck);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg(deck.path())
        .args(["--exec", "cpu", "--output-format", "json"])
        .args(args)
        .output()
        .expect("fnec runs");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{name}: {stderr}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    let z = |r: &serde_json::Value| (r["z_re"].as_f64().unwrap(), r["z_im"].as_f64().unwrap());
    (v.as_array().expect("rows").iter().map(z).collect(), stderr)
}

fn z(name: &str, deck: &str, args: &[&str]) -> (f64, f64) {
    run(name, deck, args).0[0]
}

fn off(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1) / b.0.hypot(b.1)
}

/// A 1.5 m wire at 200 MHz with `cards`.
fn dipole(n: usize, radius: f64, cards: &str) -> String {
    format!("CE\nGW 1 {n} 0 0 -.75 0 0 .75 {radius}\nGE 0\n{cards}FR 0 1 0 0 200 0\nEN\n")
}

fn fed(n: usize) -> String {
    format!("EX 0 1 {} 0 1 0\n", n.div_ceil(2))
}

#[test]
fn a_dipole_reads_the_tube_on_every_mesh() {
    for n in [3, 7, 21, 75] {
        let got = z("tube", &dipole(n, 0.005, &fed(n)), &[]);
        assert!(off(got, (465.5, -667.3)) < 0.015, "{n}: {got:?}");
    }
    for n in [17, 51, 153] {
        let got = z("thin", &dipole(n, 0.001, &fed(n)), &[]);
        assert!((got.0 / 950.0 - 1.0).abs() < 0.006, "{n}: {got:?}");
    }
}

/// A current source has the same gap: its voltage over its current is the impedance.
#[test]
fn a_current_source_reads_what_a_voltage_source_does() {
    for n in [7, 21] {
        let v = z("ex0", &dipole(n, 0.005, &fed(n)), &[]);
        let i = z(
            "ex4",
            &dipole(n, 0.005, &fed(n).replace("EX 0", "EX 4")),
            &[],
        );
        assert!(off(i, v) < 1e-9, "{n}: {i:?} {v:?}");
    }
}

/// A load's gap is a port's: on the source's own segment it adds its impedance and no more,
/// beside it it reads the tube's value, and a `--loads-config` load is the card's.
#[test]
fn a_lumped_load_has_the_gap_of_a_source() {
    let bare = z("bare", &dipole(21, 0.005, &fed(21)), &[]);
    let here = format!("LD 4 1 11 11 40 300\n{}", fed(21));
    let here = z("series", &dipole(21, 0.005, &here), &[]);
    let (r, x) = (here.0 - bare.0 - 40.0, here.1 - bare.1 - 300.0);
    assert!(r.hypot(x) < 1e-6, "{here:?} {bare:?}");

    let beside = format!("LD 4 1 24 24 0 800\n{}", fed(45));
    let beside = z("beside", &dipole(45, 0.005, &beside), &[]);
    assert!(off(beside, (1355.1, -535.9)) < 0.015, "{beside:?}");

    let coil = |card: &str| dipole(21, 0.005, &format!("{card}{}", fed(21)));
    let card = z("card", &coil("LD 0 1 7 7 5 1e-6 0\n"), &[]);
    let dir = common::TempDir::new("gap-width-loads");
    let file = dir.join("loads.toml");
    let text = "[[laplace_load]]\ntag = 1\nseg_first = 7\nseg_last = 7\n\
                numerator = [5.0, 1e-6]\ndenominator = [1.0]\n";
    std::fs::write(&file, text).expect("write");
    let args = ["--loads-config", file.to_str().expect("UTF-8")];
    let config = z("config", &coil(""), &args);
    assert!(off(config, card) < 1e-9, "{config:?} {card:?}");
    assert!(off(card, bare) > 0.1, "the load does something: {card:?}");
}

/// A load per metre on the fed segment is spread over its pieces, by their length: it adds on
/// the coarse mesh what it adds on a third of it. Whole on the piece with the gap, `LD 2` was
/// purely real here, as a resistor at the feed.
#[test]
fn a_load_per_metre_on_the_fed_segment_is_spread_over_its_pieces() {
    for card in ["LD 2 1 {a} {b} 20 0 0\n", "LD 5 1 {a} {b} 1e5\n"] {
        let added = |x: usize| {
            let n = 21 * x;
            let card = card
                .replace("{a}", &(10 * x + 1).to_string())
                .replace("{b}", &(11 * x).to_string());
            let at = |cards: &str| {
                let deck = dipole(n, 0.002, cards).replace(" 200 0", " 95 0");
                z("per-metre", &deck, &[])
            };
            let (with, without) = (at(&format!("{card}{}", fed(n))), at(&fed(n)));
            (with.0 - without.0, with.1 - without.1)
        };
        let (coarse, fine) = (added(1), added(3));
        assert!(off(coarse, fine) < 0.002, "{card}: {coarse:?} {fine:?}");
        assert!(fine.1.abs() > 0.01, "{card}: {fine:?}");
    }
}

/// A network's ports have it too. A line from the feed to a parallel wire: on 7 segments a
/// wire it is within a few per cent of 63, and swapping its ends changes nothing.
#[test]
fn a_network_port_has_the_gap_of_a_source() {
    let deck = |n: usize, line: &str| {
        let c = n.div_ceil(2);
        format!(
            "CE\nGW 1 {n} 0 0 -.75 0 0 .75 .005\nGW 2 {n} .5 0 -.75 .5 0 .75 .005\nGE 0\n{}\
             EX 0 1 {c} 0 1 0\nFR 0 1 0 0 200 0\nEN\n",
            line.replace("{c}", &c.to_string())
        )
    };
    let line = "TL 1 {c} 2 {c} 300 .5\n";
    let at = |n: usize| z("line", &deck(n, line), &[]);
    let (coarse, fine) = (at(7), at(63));
    assert!(off(coarse, fine) < 0.02, "{coarse:?} {fine:?}");
    let back = z("back", &deck(7, "TL 2 {c} 1 {c} 300 .5\n"), &[]);
    assert!(off(back, coarse) < 1e-9, "{back:?} {coarse:?}");
}

/// The transfer between two ports at different places is the same both ways to 1.2 % in
/// 136 mm segments, whose neighbours are much longer than the pieces round a gap, and to
/// 0.1 % in a third of that, also where one wire is five times thinner.
#[test]
fn two_ports_are_nearly_reciprocal() {
    let pair = |x: usize, radius: f64, from: u32, to: u32| {
        let seg = |tag: u32| x * if tag == 1 { 3 } else { 5 } + x.div_ceil(2);
        let n = 11 * x;
        let (f, t) = (seg(from), seg(to));
        // The open voltage at `to` is what a large load there drops.
        let deck = format!(
            "CE\nGW 1 {n} 0 0 -.75 0 0 .75 .005\nGW 2 {n} .4 0 -.75 .4 0 .75 {radius}\nGE 0\n\
             LD 4 {to} {t} {t} 1e7 0\nEX 4 {from} {f} 0 1 0\nFR 0 1 0 0 200 0\nEN\n"
        );
        let deck = common::TempDeck::new("pair", &deck);
        let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
            .arg(deck.path())
            .args(["--exec", "cpu"])
            .output()
            .expect("fnec runs");
        assert!(out.status.success(), "{out:?}");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let row = text
            .lines()
            .skip_while(|l| !l.starts_with("CURRENTS"))
            .map(|l| l.split_whitespace().collect::<Vec<_>>())
            .find(|c| c.len() >= 4 && c[0] == to.to_string() && c[1] == t.to_string())
            .unwrap_or_else(|| panic!("{text}"));
        let n = |s: &str| s.parse::<f64>().expect("a number");
        (n(row[2]), n(row[3]))
    };
    for (x, radius, most) in [
        (1, 0.005, 0.01),
        (1, 0.001, 0.013),
        (3, 0.005, 1e-3),
        (3, 0.001, 1e-3),
    ] {
        let (a, b) = (pair(x, radius, 1, 2), pair(x, radius, 2, 1));
        assert!(off(a, b) < most, "{radius}: {a:?} {b:?}");
    }
}
