// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-547: the default basis between close parallel wires, and the end terms at bends and
//! branches that go with it, against what holds whatever the kernel: a line's inductance is
//! `(μ₀/π) ln(p/a)` for uniform currents, and at 0.1 MHz the current round a loop is the
//! same everywhere.

mod common;

use std::collections::BTreeMap;
use std::process::Command;

/// The input reactance and the currents by (tag, segment), of the default solve.
fn solved(name: &str, wires: &str, feed: (u32, u32), mhz: f64) -> (f64, BTreeMap<(u32, u32), f64>) {
    let (t, s) = feed;
    let text = format!("CE\n{wires}GE 0\nEX 0 {t} {s} 0 1 0\nFR 0 1 0 0 {mhz} 0\nEN\n");
    let deck = common::TempDeck::new(name, &text);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg(deck.path())
        .args(["--exec", "cpu"])
        .output()
        .expect("fnec runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let said = String::from_utf8(out.stdout).expect("text");
    let (z, currents) = said
        .split_once("TAG SEG I_RE")
        .expect("a table of currents");
    let number = |w: &str| w.parse::<f64>().expect("a number");
    let row = z
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .find(|w| w.len() >= 8 && w[0] == t.to_string() && w[1] == s.to_string())
        .expect("the feed's row");
    let table = currents
        .lines()
        .skip(1)
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .take_while(|w| w.len() == 6)
        .map(|w| ((w[0].parse().unwrap(), w[1].parse().unwrap()), number(w[4])))
        .collect();
    (number(row[7]), table)
}

/// Two 1 mm wires `p` radii apart, joined at both ends and fed in the middle of an end: what
/// 1.5 m more of them adds. It was 8.8, 2.35 and 0.43 % high at 3, 5 and 10 radii, and 3 to
/// 5 % low with the new kernel and without the end terms.
#[test]
fn a_line_of_two_close_wires_has_its_inductance() {
    const MHZ: f64 = 1.0;
    let k = 2e6 * std::f64::consts::PI * MHZ / 299_792_458.0;
    for (radii, end) in [(3.0, 1), (5.0, 1), (7.0, 3), (10.0, 3)] {
        let p = radii * 1e-3;
        let x = [1.5, 3.0].map(|l: f64| {
            let n = (l / 0.03).round();
            let wires = format!(
                "GW 1 {end} 0 0 0 {p} 0 0 .001\nGW 2 {n} {p} 0 0 {p} 0 {l} .001\n\
                 GW 3 {end} {p} 0 {l} 0 0 {l} .001\nGW 4 {n} 0 0 {l} 0 0 0 .001\n"
            );
            solved("fnd547_line.nec", &wires, (1, end / 2 + 1), MHZ).0
        });
        // X = (η/π)·ln(p/a)·tan(kl), η/π = 119.9169832 Ω.
        let ln = (x[1] - x[0]) / 119.916_983_2 / ((3.0 * k).tan() - (1.5 * k).tan());
        let off = ln / f64::ln(radii) - 1.0;
        assert!(off.abs() < 2e-4, "{radii} radii: {ln}, {off:e} off");
    }
}

/// A flat rectangle, its sides of 1 and of 3 mm radius in turn, and one with a wire across
/// it a third of the way up. Without the end terms the current dips by some percent within
/// two radii of every corner and branch.
#[test]
fn the_current_round_a_loop_at_low_frequency_is_the_same_everywhere() {
    let ring = "GW 1 3 0 0 0 .02 0 0 .001\nGW 2 30 .02 0 0 .02 0 .3 .003\n\
                GW 3 3 .02 0 .3 0 0 .3 .001\nGW 4 30 0 0 .3 0 0 0 .003\n";
    let crossed = "GW 1 5 0 0 0 .02 0 0 .001\nGW 2 10 .02 0 0 .02 0 .1 .001\n\
                   GW 3 20 .02 0 .1 .02 0 .3 .001\nGW 4 5 .02 0 .3 0 0 .3 .001\n\
                   GW 5 20 0 0 .3 0 0 .1 .001\nGW 6 10 0 0 .1 0 0 0 .001\n\
                   GW 7 5 0 0 .1 .02 0 .1 .001\n";
    // Which tags carry one current.
    for (wires, branches) in [
        (ring, vec![vec![1, 2, 3, 4]]),
        (crossed, vec![vec![1, 2, 6], vec![3, 4, 5], vec![7]]),
    ] {
        let (_, currents) = solved("fnd547_loop.nec", wires, (1, 2), 0.1);
        let largest = currents.values().copied().fold(0.0, f64::max);
        for tags in branches {
            let on = || currents.iter().filter(|(at, _)| tags.contains(&at.0));
            let (lo, hi) = on().fold((f64::MAX, 0.0_f64), |(lo, hi), (_, &i)| {
                (lo.min(i), hi.max(i))
            });
            assert!(
                hi - lo < 1e-4 * largest,
                "tags {tags:?}: {lo:e} to {hi:e} A, the largest {largest:e}"
            );
        }
    }
}
