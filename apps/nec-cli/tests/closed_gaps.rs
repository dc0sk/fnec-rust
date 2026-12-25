// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-536: a wire end that nearly meets another is joined to it, and the antenna solved is
//! the one drawn with that end on the joint, the whole wire straight, not its last segment
//! tilted. The reference is that drawing.

mod common;

use std::process::Command;

const BASES: [&[&str]; 3] = [&[], &["--hallen-basis", "pulse"], &["--solver", "mpie"]];

fn solve(name: &str, cards: &str, args: &[&str]) -> Result<(f64, f64), String> {
    said(name, cards, args).map(|(z, _)| z)
}

/// The impedance and what the program says of the deck.
fn said(name: &str, cards: &str, args: &[&str]) -> Result<((f64, f64), String), String> {
    let deck = common::TempDeck::new(name, &format!("CE\n{cards}EN\n"));
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg(deck.path())
        .args(["--exec", "cpu", "--output-format", "json"])
        .args(args)
        .output()
        .expect("fnec runs");
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.status.success() {
        return Err(err);
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    let r = v.get(0).unwrap_or(&v).clone();
    let z = (r["z_re"].as_f64().unwrap(), r["z_im"].as_f64().unwrap());
    Ok((z, err))
}

/// `open` reads as `closed` does, in every solver that solves `closed`.
fn same(name: &str, open: &str, closed: &str, solvers: usize) {
    let mut solved = 0;
    for args in BASES {
        let Ok(want) = solve(name, closed, args) else {
            continue;
        };
        solved += 1;
        let got = solve(name, open, args).unwrap_or_else(|e| panic!("{name} {args:?}: {e}"));
        let off = (got.0 - want.0).hypot(got.1 - want.1) / want.0.hypot(want.1);
        assert!(
            off < 1e-7,
            "{name} {args:?}: {got:?} for {want:?}, {off:.1e}"
        );
    }
    assert_eq!(solved, solvers, "{name}");
}

const TAIL: &str = "GE 0\nEX 0 1 4 0 1 0\nFR 0 1 0 0 30 0\n";
const GROUND: &str = "GE 1\nGN 1\nEX 0 1 3 0 1 0\nFR 0 1 0 0 14 0\n";
/// The wire the others are joined to: seven pieces along x, its start at the joint.
const FIRST: &str = "GW 1 7 0 0 5 2.8 0 5 .001\n";

/// The second wire, off the joint by `gap` along y, going up to (1.4, 0, 6.4).
fn second(gap: f64) -> String {
    format!("GW 2 7 0 {gap} 5 1.4 0 6.4 .001\n")
}

#[test]
fn a_wire_whose_end_is_a_gap_off_the_joint_is_straight() {
    // A corner, in line, and a joint of three.
    let line = |g: f64| format!("{FIRST}GW 2 7 0 {g} 5 -2.1 0 5 .001\n{TAIL}");
    let tee = |g: f64| format!("{FIRST}{}GW 3 7 0 0 5 0 2 5 .001\n{TAIL}", second(g));
    let corner = |g: f64| format!("{FIRST}{}{TAIL}", second(g));
    same("corner", &corner(2e-4), &corner(0.0), 3);
    same("line", &line(2e-4), &line(0.0), 3);
    same("tee", &tee(2e-4), &tee(0.0), 3);
    // Both ends of the wire off, by different gaps.
    let both = |a: f64, b: f64| {
        format!("{FIRST}GW 3 7 1.4 0 6.4 3.4 0 7 .001\nGW 2 7 0 {a} 5 1.4 {b} 6.4 .001\n{TAIL}")
    };
    same("both", &both(2e-4, -1e-4), &both(0.0, 0.0), 3);
    // Three in one line, the middle one beside it: each joint is where its laying ends.
    let middle = |g: f64| {
        format!("{FIRST}GW 3 5 4.9 0 5 6.4 0 5 .001\nGW 2 7 2.8 {g} 5 4.9 {g} 5 .001\n{TAIL}")
    };
    same("middle", &middle(2e-4), &middle(0.0), 3);
}

/// A straight wire written as two cards is one wire, whichever way each runs, and also where
/// the last digits of its inner joint differ.
#[test]
fn a_wire_in_several_cards_is_laid_through_them() {
    let y = 2e-4 * 6.0 / 7.0;
    let ahead = |g: f64, y: f64| {
        format!("{FIRST}GW 2 1 0 {g} 5 .2 {y} 5.2 .001\nGW 3 6 .2 {y} 5.2 1.4 0 6.4 .001\n{TAIL}")
    };
    let back = |g: f64, y: f64| {
        format!("{FIRST}GW 3 6 1.4 0 6.4 .2 {y} 5.2 .001\nGW 2 1 0 {g} 5 .2 {y} 5.2 .001\n{TAIL}")
    };
    same("ahead", &ahead(2e-4, y), &ahead(0.0, 0.0), 3);
    same("back", &back(2e-4, y), &back(0.0, 0.0), 3);
    // Cards whose computed end misses the next one's start by a digit, as most decimals do.
    let digits = |g: f64, y: f64| {
        format!(
            "GW 1 7 0 0 5 2.981602276568 0 5 .001\nGW 2 5 0 {g} 5 1.405140692317 {y} \
             6.012729563583 .001\nGW 3 2 1.405140692317 {y} 6.012729563583 1.967196969244 0 \
             6.417821389017 .001\n{TAIL}"
        )
    };
    same("digits", &digits(1.4e-4, 4e-5), &digits(0.0, 0.0), 3);
}

/// A wire with another joined to a node inside it is straight between its joints, and that
/// node stays, whichever card comes first.
#[test]
fn a_node_with_another_wire_on_it_stays_where_it_is() {
    // A stem on node 3 of the second wire, its foot drawn there exactly: the laying ends at
    // it, and the joint holds.
    let k = 3.0 / 7.0;
    let y = 2e-4 * (1.0 - k);
    let open = format!(
        "{FIRST}{}GW 3 7 {} {y} {} .6 2 5.6 .001\n{TAIL}",
        second(2e-4),
        1.4 * k,
        5.0 + 1.4 * k
    );
    // The same drawn as the laying leaves it: the first three pieces from the joint to there.
    let (x, z) = (1.4 * k, 5.0 + 1.4 * k);
    let closed = format!(
        "{FIRST}GW 2 3 0 0 5 {x} {y} {z} .001\nGW 4 4 {x} {y} {z} 1.4 0 6.4 .001\n\
         GW 3 7 {x} {y} {z} .6 2 5.6 .001\n{TAIL}"
    );
    same("stem", &open, &closed, 3);
    // A stem drawn first, ending a gap off a node inside the wire drawn after it: the stem
    // is what moves.
    let first = |g: f64| format!("GW 9 7 .8 0 7 .8 {g} 5 .001\n{FIRST}{TAIL}");
    same("stem first", &first(2e-4), &first(0.0), 3);
}

/// A foot a hair off perfect ground, alone and at a joint there.
#[test]
fn a_foot_a_gap_off_the_ground_stands_on_it_straight() {
    let sloping = |g: f64| format!("GW 1 7 0 0 {g} 2.4 0 1.8 .001\n{GROUND}");
    same("sloping", &sloping(2e-4), &sloping(0.0), 2);
    let two =
        |g: f64| format!("GW 1 7 0 0 0 0 0 2.8 .001\nGW 2 7 0 {g} {g} 1.5 0 1.5 .001\n{GROUND}");
    same("two", &two(1e-4), &two(0.0), 2);
}

/// Wires that cross as drawn are refused, as before: laid straight, the moved one would pass
/// the other by a few micrometres and both would be solved as unconnected.
#[test]
fn wires_that_cross_as_drawn_are_refused_though_one_moves() {
    // Through the middle of the second wire's piece 4, at right angles to it and to the gap.
    let third = |y: f64| format!("GW 3 7 -.3 {y} 6.7 1.8 {y} 4.6 .001\n");
    for (gap, y) in [(0.0, 0.0), (2e-4, 1e-4)] {
        let cards = format!("{FIRST}{}{}{TAIL}", second(gap), third(y));
        for args in BASES {
            let e = solve("cross", &cards, args).expect_err("refused");
            assert!(
                e.contains("intersecting-wire geometry"),
                "{gap} {args:?}: {e}"
            );
        }
    }
}

/// What the program says of a third wire is said of the drawing: laid straight, the moved
/// wire would leave the end drawn on it (thin wire, so by more than the radii), unnamed, or
/// come to cross a wire that it misses as drawn, refused.
#[test]
fn a_third_wire_is_judged_against_the_wires_as_drawn() {
    let deck = |r: f64, g: f64, third: &str| {
        format!(
            "GW 1 11 -3 0 0 0 0 0 {r}\nGW 2 15 0 {g} 0 0 {g} 3 {r}\n{third} {r}\n\
             GE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 21 0\n"
        )
    };
    let on_it = deck(2e-5, 1.8e-4, "GW 3 5 -1 .00018 .9 0 .00018 .9");
    // Where the second wire would lie at that height: 0.3 of the gap from its first end.
    let missed = deck(1e-3, 1e-4, "GW 3 5 -.5 .00003 .9 .5 .00003 .9");
    let undone = deck(2e-5, 1.8e-4, "GW 3 5 -.5 .00018 .9 .5 .00018 .9");
    let made = deck(2e-5, 1.8e-4, "GW 3 5 -.5 .000054 .9 .5 .000054 .9");
    for args in BASES {
        for (name, cards) in [("on it", &on_it), ("missed", &missed)] {
            let (_, err) = said("third", cards, args).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(err.contains("(FND-534)"), "{name} {args:?}: {err}");
        }
        // The same two crossings on the thin wire, where the shift is more than the radii and
        // no touch tells of them.
        let e = solve("undone", &undone, args).expect_err("crosses as drawn");
        assert!(e.contains("intersecting-wire geometry"), "{args:?}: {e}");
        solve("made", &made, args).unwrap_or_else(|e| panic!("misses as drawn, {args:?}: {e}"));
    }
}
