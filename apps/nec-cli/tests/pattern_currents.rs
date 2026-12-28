//! FND-511: the pattern of a coarse mesh against the same antenna's on a mesh nine times
//! finer, in the default basis. The feed stays in the middle of the same piece of wire.

use std::process::Command;

/// The gains of an elevation cut in 1° steps, both sides of the vertical.
fn gains(name: &str, wires: &[(&str, usize)], feed: (usize, usize), cards: &str) -> Vec<f64> {
    let gw: String = wires
        .iter()
        .enumerate()
        .map(|(i, (ends, n))| format!("GW {} {n} {ends}\n", i + 1))
        .collect();
    let deck = format!(
        "CE\n{gw}{cards}EX 0 {} {} 0 1 0\nFR 0 1 0 0 29.9792458 0\n\
         RP 0 91 2 1000 0 0 1 90\nEN\n",
        feed.0, feed.1
    );
    let dir = std::env::temp_dir().join(format!("fnec-pattern-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("d.nec");
    std::fs::write(&path, deck).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu"])
        .arg(&path)
        .output()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(
        out.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    let table = &text[text.find("RADIATION_PATTERN").expect("a pattern")..];
    let gains: Vec<f64> = table
        .lines()
        .skip(3)
        .take_while(|l| !l.trim().is_empty())
        .map(|l| l.split_whitespace().nth(2).unwrap().parse().unwrap())
        .collect();
    assert_eq!(gains.len(), 182, "{name}");
    gains
}

fn top(g: &[f64]) -> f64 {
    g.iter().copied().fold(f64::MIN, f64::max)
}

/// The top gain's error and the largest within 20 dB of the top.
fn off(coarse: &[f64], fine: &[f64]) -> (f64, f64) {
    let lobes = coarse
        .iter()
        .zip(fine)
        .filter(|(_, f)| **f > top(fine) - 20.0)
        .map(|(c, f)| (c - f).abs())
        .fold(0.0, f64::max);
    (top(coarse) - top(fine), lobes)
}

fn check(name: &str, coarse: &[f64], fine: &[f64], most_top: f64, most_lobes: f64) {
    let (t, l) = off(coarse, fine);
    println!("{name}: top {t:+.4} dB, lobes {l:.4} dB");
    assert!(t.abs() < most_top, "{name}: top gain {t:+.4} dB off");
    assert!(l < most_lobes, "{name}: {l:.4} dB off within 20 dB");
}

/// With one element a segment these were 1.43, 0.39 and 0.64 dB off.
#[test]
fn a_long_wires_side_lobes_hold_on_a_coarse_mesh() {
    let up = "0 0 -15 0 0 15 .001";
    let level = "-15 0 10 15 0 10 .001";
    let soil = "GE\nGN 2 0 0 0 13 .005\n";
    for (name, wire, n, cards, most_top, most_lobes) in [
        ("3wl-31", up, 31, "GE\n", 0.02, 0.25),
        ("3wl-61", up, 61, "GE\n", 0.01, 0.1),
        ("3wl-soil", level, 31, soil, 0.18, 0.18),
    ] {
        let run = |n: usize| gains(name, &[(wire, n)], (1, n.div_ceil(2)), cards);
        check(name, &run(n), &run(9 * n), most_top, most_lobes);
    }
}

/// The efficiency is the loads' loss over the input: by the pattern's integral a lossy
/// dipole in five segments had 0.19 dB too much gain, a lossy Yagi in eleven 0.05.
#[test]
fn a_lossy_antennas_gain_holds_on_a_coarse_mesh() {
    let lossy = "GE\nLD 5 0 0 0 2e5\n";
    let dipole = |n: usize| {
        gains(
            "lossy",
            &[("0 0 -2.4 0 0 2.4 .001", n)],
            (1, n.div_ceil(2)),
            lossy,
        )
    };
    check("lossy dipole", &dipole(5), &dipole(45), 0.04, 0.04);
    let yagi = |n: usize| {
        let wires = [
            ("-1.8 -2.45 0 -1.8 2.45 0 .003", n),
            ("0 -2.35 0 0 2.35 0 .003", n),
            ("1.6 -2.2 0 1.6 2.2 0 .003", n),
        ];
        gains("yagi", &wires, (2, n.div_ceil(2)), lossy)
    };
    check("lossy Yagi", &yagi(11), &yagi(99), 0.012, 0.012);
}

/// A foot on a perfect ground carries its image's current on. Read as a free end, a
/// quarter wave in five segments had 0.6 dB too little gain. The base feed gets finer
/// with the mesh, which a lossless pattern hardly sees.
#[test]
fn a_vertical_on_perfect_ground_keeps_its_foot() {
    for (n, most) in [(5, 0.01), (15, 0.004)] {
        let run = |n: usize| {
            let wire = [("0 0 0 0 0 2.4 .001", n)];
            gains("foot", &wire, (1, 1), "GE 1\nGN 1\n")
        };
        check(
            &format!("quarter wave, {n}"),
            &run(n),
            &run(9 * n),
            most,
            most,
        );
    }
}
