// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-543: points within a micrometre are one to the solvers, so a deck that has two of
//! them unjoined is refused by every solver, and the way out the message names is right.

mod common;

use std::process::Command;

const SOLVERS: [&[&str]; 3] = [&[], &["--hallen-basis", "pulse"], &["--solver", "mpie"]];

fn run(cards: &str, args: &[&str]) -> Result<(f64, f64), String> {
    let deck = common::TempDeck::new("fnd543.nec", &format!("CE\n{cards}EN\n"));
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg(deck.path())
        .args(["--exec", "cpu", "--output-format", "json"])
        .args(args)
        .output()
        .expect("fnec runs");
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    let r = v.get(0).unwrap_or(&v).clone();
    Ok((r["z_re"].as_f64().unwrap(), r["z_im"].as_f64().unwrap()))
}

fn near(a: (f64, f64), b: (f64, f64), rel: f64) {
    let off = (a.0 - b.0).hypot(a.1 - b.1) / b.0.hypot(b.1);
    assert!(off < rel, "{a:?} and {b:?}: {off}");
}

/// A dipole of 11 pieces of `piece` metres, as long in wavelengths whatever the piece.
fn dipole(piece: f64) -> String {
    let half = 5.5 * piece;
    format!(
        "GW 1 11 0 0 -{half:e} 0 0 {half:e} {:e}\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 {:e} 0\n",
        piece * 11.0 * 0.0005,
        28.0 * 5.0 / (11.0 * piece)
    )
}

/// Pieces of 0.95 µm read, before the refusal, 64.7 − j35.5 Ω in `linear` and 61.3 − j50.9 in `pulse`; the
/// antenna drawn a thousand times larger, as the refusal says to, reads what it is. Just
/// over a micrometre the pieces are solved, and to the same digits: the wire's own next
/// pieces do not keep its end segment from being cut.
#[test]
fn a_wire_in_pieces_under_a_micrometre_is_refused_and_the_larger_one_is_right() {
    let want = [(65.3397, -33.3201), (64.522, -39.397), (65.3458, -34.2907)];
    for (args, want) in SOLVERS.into_iter().zip(want) {
        let said = run(&dipole(0.95e-6), args).unwrap_err();
        assert!(
            said.contains("draw the whole antenna a thousand times larger"),
            "{said}"
        );
        assert!(
            said.contains("segment 1 of tag 1 is 9.500e-7 m long"),
            "{said}"
        );
        near(run(&dipole(0.95e-3), args).unwrap(), want, 1e-4);
        near(run(&dipole(1.05e-6), args).unwrap(), want, 5e-3);
    }
}

/// An antenna's cards for a length of its pieces.
type Drawn<'a> = &'a dyn Fn(f64) -> String;

/// The end segments are solved in thirds, which are under a micrometre in pieces under three:
/// the thirds' own ends are no joint, so the antenna reads as its larger twin on both sides
/// of every length at which something changes. In `linear` antennas in pieces of 1.2 to 3.3 µm
/// were once up to 150 % off, silently (FND-547's end terms, found before their release).
/// Round a port `linear` makes no piece under a micrometre, so it cuts a small antenna's fed
/// segment coarser than its twin's: 0.3 % (FND-588).
#[test]
fn an_antenna_in_pieces_of_a_few_micrometres_is_its_larger_twin() {
    let bent = |piece: f64, ground: bool| {
        let (l, a) = (11.0 * piece, 11.0 * piece / 200.0);
        let feed = "EX 0 1 6 0 1 0\nFR 0 1 0 0";
        let f = 28.0 * 2.5 / l;
        if ground {
            format!("GW 1 11 0 0 0 0 0 {l:e} {a:e}\nGE 1\nGN 1\n{feed} {f:e} 0\n")
        } else {
            let (x, z) = (0.6 * l, 0.8 * l);
            format!(
                "GW 1 11 {x:e} 0 {z:e} 0 0 0 {a:e}\nGW 2 11 0 0 0 {l:e} 0 0 {a:e}\n\
                 GE 0\n{feed} {f:e} 0\n"
            )
        }
    };
    // Three wires at one point, at right angles, so that no two ends come within 1 µm.
    let tee = |piece: f64| {
        let (l, a) = (11.0 * piece, 11.0 * piece / 400.0);
        format!(
            "GW 1 11 0 0 0 {l:e} 0 0 {a:e}\nGW 2 11 0 0 0 0 {l:e} 0 {a:e}\n\
             GW 3 11 0 0 0 0 0 {l:e} {a:e}\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 {:e} 0\n",
            28.0 * 2.5 / l
        )
    };
    let few: &[f64] = &[1.45, 1.55, 2.0, 2.95, 3.05, 3.3, 3.95, 4.05];
    // A riser of one segment, solved in thirds whatever its length.
    let riser = |piece: f64| {
        let (h, x, a) = (piece, 7.0 * piece, piece / 40.0);
        format!(
            "GW 1 1 0 0 0 0 0 {h:e} {a:e}\nGW 2 9 0 0 {h:e} {x:e} 0 {x:e} {a:e}\n\
             GE 1\nGN 1\nEX 0 1 1 0 1 0\nFR 0 1 0 0 {:e} 0\n",
            28.0 * 2.5 / (10.0 * piece)
        )
    };
    let decks: [(Drawn, &[f64]); 5] = [
        (&dipole, few),
        (&|p| bent(p, false), few),
        (&|p| bent(p, true), few),
        (&tee, &[1.2, 1.55, 2.0, 2.95, 3.05, 3.3]),
        (&riser, &[3.05, 3.3, 3.95]),
    ];
    for (args, same) in [(SOLVERS[0], 5e-3), (SOLVERS[1], 1e-6)] {
        for (deck, sizes) in decks {
            let want = run(&deck(1e-2), args).unwrap();
            for um in sizes {
                near(run(&deck(um * 1e-6), args).unwrap(), want, same);
            }
        }
    }
}

/// An L in 0.5 mm pieces, 0.6 µm open: 51.9 − j166 Ω, as if closed, where nec2c reads
/// 11.18 − j813.7. Closed, and open further than the solvers' tolerance, each is solved.
#[test]
fn a_joint_left_open_by_less_than_a_micrometre_is_refused() {
    let bend = |gap: f64| {
        format!(
            "GW 1 600 .3 0 0 0 0 0 .0001\nGW 2 600 0 {gap:e} 0 0 .3 0 .0001\nGE 0\n\
             EX 0 1 300 0 1 0\nFR 0 1 0 0 230 0\n"
        )
    };
    for args in SOLVERS {
        let said = run(&bend(6e-7), args).unwrap_err();
        assert!(
            said.contains("give both ends the same coordinates"),
            "{said}"
        );
    }
    near(run(&bend(0.0), &[]).unwrap(), (52.07, -166.07), 0.01);
    near(run(&bend(1.1e-6), &[]).unwrap(), (11.18, -813.76), 0.01);
}

/// A wire 0.4 µm above perfect ground beside a grounded mast was solved as grounded:
/// 0.26 − j1255 Ω, where nec2c reads 0.22 − j41158.
#[test]
fn an_end_nearer_its_image_than_a_micrometre_is_refused() {
    let feet = |mast: &str, z: f64| {
        format!(
            "{mast}GW 2 250 .05 0 {z:e} .05 0 {:e} .00002\nGE 1\nGN 1\n\
             EX 0 2 3 0 1 0\nFR 0 1 0 0 300 0\n",
            0.05 + z
        )
    };
    let mast = "GW 1 25 0 0 0 0 0 .25 .0001\n";
    for args in SOLVERS {
        let said = run(&feet(mast, 4e-7), args).unwrap_err();
        assert!(said.contains("is 4.000e-7 m above the ground"), "{said}");
    }
    near(run(&feet(mast, 0.0), &[]).unwrap(), (0.26, -1258.4), 0.01);
    let up = run(&feet(mast, 1e-6), &[]).unwrap();
    assert!(up.1 < -30_000.0, "{up:?}");
    // Without the mast the end is solved as open on both sides of a micrometre.
    let alone = |z: f64| run(&feet("", z), &[]).unwrap();
    near(alone(9e-7), alone(1e-6), 0.01);
}
