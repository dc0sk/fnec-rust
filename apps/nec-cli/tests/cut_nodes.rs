// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-546: the Hallén solve cuts a segment at a free end, or alone between two joints, in
//! three. A cut that would fall on another wire joined the two, which only touch, or refused
//! the deck; it moves off that wire, and the answer is what it is a little to either side.

mod common;

use std::process::Command;

const BASES: [&[&str]; 2] = [&[], &["--hallen-basis", "pulse"]];

fn run(name: &str, cards: &str, args: &[&str]) -> (Option<(f64, f64)>, String) {
    let deck = common::TempDeck::new(name, &format!("CE\n{cards}\nFR 0 1 0 0 7 0\nEN\n"));
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg(deck.path())
        .args(["--exec", "cpu", "--output-format", "json"])
        .args(args)
        .output()
        .expect("fnec runs");
    let z = out.status.success().then(|| {
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
        let r = v.get(0).unwrap_or(&v).clone();
        (r["z_re"].as_f64().unwrap(), r["z_im"].as_f64().unwrap())
    });
    (z, String::from_utf8_lossy(&out.stderr).into_owned())
}

/// `deck(x)` between its neighbours `deck(x ± step)`, both bases: `linear` to 5e-4 of |Z|,
/// `pulse` to 1e-2, and R to 3 % and 5 %. A cut moved by a thirtieth of its segment is a
/// slightly different mesh: 1.6 % and 3.9 % of R at worst, on a fed segment with `LD 5`.
/// Joined, R was two to five times as large, or half.
fn as_beside(what: &str, x: f64, step: f64, deck: impl Fn(f64) -> String) {
    for (args, (tol, tol_r)) in BASES.into_iter().zip([(5e-4, 0.03), (1e-2, 0.05)]) {
        let z = |x: f64| {
            let (z, said) = run("fnd546.nec", &deck(x), args);
            (
                z.unwrap_or_else(|| panic!("{what} {args:?} {x}: {said}")),
                said,
            )
        };
        let ((r, i), said) = z(x);
        let ((a, _), (b, _)) = (z(x - step), z(x + step));
        let mean = (0.5 * (a.0 + b.0), 0.5 * (a.1 + b.1));
        let off = (r - mean.0).hypot(i - mean.1) / mean.0.hypot(mean.1);
        assert!(
            off < tol && (r - mean.0).abs() < tol_r * mean.0,
            "{what} {args:?} at {x}: {r} {i}, beside it {a:?} {b:?}"
        );
        assert_eq!(said.matches("without a joint").count(), 1, "{what}: {said}");
    }
}

/// A wire of `n` segments, a stem whose end touches it at `x`, and cards for both.
fn stem(n: u32, x: f64, tail: &str) -> String {
    format!("GW 1 {n} 0 0 10 9 0 10 .001\nGW 2 5 {x} 0 5 {x} 0 10 .001\nGE 0\n{tail}")
}

#[test]
fn a_wire_ending_where_another_is_cut_is_not_joined_to_it() {
    let on_stem = "EX 0 2 3 0 1 0";
    for x in [1.0, 2.0] {
        as_beside("the stem fed", x, 0.06, |x| stem(3, x, on_stem));
        as_beside("the cut segment fed", x, 0.06, |x| {
            stem(3, x, "EX 0 1 1 0 1 0")
        });
    }
    as_beside("a finer wire", 2.0 / 3.0, 0.02, |x| stem(9, x, on_stem));
    // A second stem on the first place the cut would move to.
    as_beside("two stems", 2.1, 0.04, |x| {
        format!("GW 3 5 {x} 0 15 {x} 0 10 .001\n{}", stem(3, 2.0, on_stem))
    });
    // Alone between two joints, at the end of a mast on the ground, and over the ground.
    as_beside("a one-segment run", 9.0, 0.1, |z| {
        format!(
            "GW 1 5 0 0 10 3 0 10 .001\nGW 2 1 3 0 10 3 0 7 .001\nGW 3 5 3 0 7 6 0 7 .001\n\
             GW 4 5 3 4 {z} 3 0 {z} .001\nGE 0\nEX 0 4 3 0 1 0"
        )
    });
    as_beside("a mast", 8.0, 0.1, |z| {
        format!("GW 1 3 0 0 0 0 0 9 .001\nGW 2 5 4 0 {z} 0 0 {z} .001\nGE 1\nGN 1\nEX 0 1 1 0 1 0")
    });
    as_beside("over ground", 2.0, 0.06, |x| {
        stem(3, x, &format!("GN 1\n{on_stem}"))
    });
}

/// Loads and ports on the segment whose cut moved: per metre they take the deck segment's
/// length, whatever its pieces measure.
#[test]
fn loads_and_ports_on_a_segment_whose_cut_moved_keep_their_size() {
    for card in [
        "LD 0 1 1 1 50 0 0",
        "LD 2 1 1 1 2 0 0",
        "LD 3 1 1 1 500 1e-5 0",
        "LD 4 1 1 1 20 300",
        "LD 5 1 0 0 1e5",
    ] {
        as_beside(card, 2.0, 0.06, |x| {
            stem(3, x, &format!("{card}\nEX 0 1 1 0 1 0"))
        });
    }
    for card in ["NT 1 1 2 1 0 0.02 0 0 0 0", "TL 1 1 2 1 50 3 0 0 0 0"] {
        as_beside(card, 2.0, 0.06, |x| {
            stem(3, x, &format!("{card}\nEX 0 2 3 0 1 0"))
        });
    }
}

/// Two wires that cross where one of them, or both, would be cut are refused as any crossing
/// is: a crossing on a node was solved, one on two nodes as a junction of four.
#[test]
fn wires_that_cross_at_a_cut_are_refused_as_a_crossing() {
    for (x, y) in [(2.0, -2.0), (1.9, -2.0), (1.9, -2.1), (1.0, -1.0)] {
        for args in BASES {
            let (z, said) = run(
                "fnd546_cross.nec",
                &format!(
                    "GW 1 3 0 0 10 9 0 10 .001\nGW 2 3 {x} {y} 10 {x} {} 10 .001\nGE 0\n\
                     EX 0 2 2 0 1 0",
                    y + 9.0
                ),
                args,
            );
            assert!(
                z.is_none() && said.contains("intersecting-wire"),
                "{args:?} {x} {y}: {z:?} {said}"
            );
        }
    }
    // One crosses on the third, ten more pass 1.5 µm over every other place to cut. None runs
    // along the segment, so the crossing stays in sight: named, not solved.
    let mut cards = String::from("GW 1 3 0 0 10 9 0 10 .001\nGW 2 4 2 -2 10 2 2.5 10 .001\n");
    for (n, t) in [
        0.3, 0.36, 0.27, 0.39, 0.24, 0.315, 0.345, 0.285, 0.375, 0.255,
    ]
    .iter()
    .enumerate()
    {
        let (x, y) = (3.0 * t, 2.0 + 0.1 * n as f64);
        cards += &format!(
            "GW {} 4 {x} -{y} 10.0000015 {x} {} 10.0000015 .001\n",
            n + 3,
            y + 0.7
        );
    }
    cards += "GE 0\nEX 0 2 2 0 1 0";
    for args in BASES {
        let (z, said) = run("fnd546_eleven.nec", &cards, args);
        assert!(z.is_none() && said.contains("cut in three"), "{z:?} {said}");
    }
}
