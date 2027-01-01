// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-504: a straight run one segment long between two bends, junctions, radius steps or
//! the ground is solved in three pieces, in both Hallén bases.
//!
//! Three things are held here. In the linear basis the deck reads what nec2c 1.3.1 reads
//! with nine times the segments (`TABLE`, captured 2026-12-24), within 1 %. In both bases it
//! IS the deck written with three segments there, whatever drives, loads or grounds it.
//! And a run shorter than such a deck may be drawn tends to the run that is not there.
//!
//! nec2c is no reference for a one-segment SOURCE wire between two junctions (FND-522), and
//! nothing here is judged against it there or on a radius step.
use nec_solver::{ground_model_from_deck, GroundModel, Segment};
use std::process::Command;

mod common;
#[path = "../../../crates/nec_solver/tests/support/f15_like.rs"]
#[allow(dead_code)]
mod f15_like;

const MHZ: f64 = 14.2;
const BASES: [&str; 2] = ["pulse", "linear"];

/// The deck of `wires` and `cards`, its runs written with `run` segments: `{n}` in the text
/// is that count and `{c}` its middle one.
fn deck(wires: &str, cards: &str, run: usize) -> String {
    let ge = if cards.contains("GN 1") {
        "GE 1"
    } else {
        "GE 0"
    };
    format!("CE\n{wires}{ge}\n{cards}FR 0 1 0 0 {MHZ} 0\nEN\n")
        .replace("{n}", &run.to_string())
        .replace("{c}", &run.div_ceil(2).to_string())
}

/// fnec's stdout on `text` in `basis`, on the CPU. The content guard first.
fn fnec(text: &str, basis: &str, more: &[&str]) -> String {
    let d = nec_parser::parse(text).expect("parses").deck;
    let segs: Vec<Segment> = nec_solver::build_geometry(&d).expect("geometry");
    let ground: GroundModel = ground_model_from_deck(&d);
    f15_like::assert_not_family_like(&d, &segs, &ground, MHZ * 1e6);
    let dir = common::TempDir::new("one-piece");
    let path = dir.join("deck.nec");
    std::fs::write(&path, text).expect("write deck");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args([
            "--exec",
            "cpu",
            "--solver",
            "hallen",
            "--hallen-basis",
            basis,
        ])
        .args(more)
        .arg(&path)
        .output()
        .expect("run fnec");
    assert!(
        out.status.success(),
        "{basis}: {text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The rows of a text table: its lines of numbers up to the blank line that ends it.
fn rows(stdout: &str, table: &str) -> Vec<Vec<f64>> {
    stdout
        .lines()
        .skip_while(|l| *l != table)
        .skip(1)
        .take_while(|l| !l.trim().is_empty())
        .filter_map(|l| l.split_whitespace().map(|t| t.parse().ok()).collect())
        .collect()
}

fn feed(text: &str, basis: &str) -> (f64, f64) {
    let r = rows(&fnec(text, basis, &[]), "FEEDPOINTS");
    (r[0][6], r[0][7])
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// An inverted V whose feed wire, `g` metres across, is the run (tag 2).
fn vee(g: f64) -> String {
    vee_reaching(g, 4.33)
}

/// [`vee`] with arms that reach `out` metres to the side.
fn vee_reaching(g: f64, out: f64) -> String {
    let (a, b) = (g / 2.0, g / 2.0 + out);
    format!(
        "GW 1 21 -{b} 0 7.5 -{a} 0 10 .001\nGW 2 {{n}} -{a} 0 10 {a} 0 10 .001\n\
         GW 3 21 {a} 0 10 {b} 0 7.5 .001\n"
    )
}

/// An upright wire that steps sideways by `h` metres, the step being the run (tag 2).
fn jog(h: f64) -> String {
    format!(
        "GW 1 21 0 0 -5 0 0 2 .001\nGW 2 {{n}} 0 0 2 {h} 0 2 .001\nGW 3 9 {h} 0 2 {h} 0 5 .001\n"
    )
}

/// Two dipoles joined at their middles by the run (tag 3), between two junctions.
fn aitch(h: f64) -> String {
    format!(
        "GW 1 11 0 0 -2.6 0 0 0 .001\nGW 2 11 0 0 0 0 0 2.6 .001\nGW 3 {{n}} 0 0 0 {h} 0 0 .001\n\
         GW 4 9 {h} 0 0 {h} 0 -2.4 .001\nGW 5 9 {h} 0 0 {h} 0 2.4 .001\n"
    )
}

/// [`aitch`] standing on a perfect ground.
const AITCH_ON_GROUND: &str = "GW 1 11 0 0 0 0 0 2.2 .001\nGW 2 11 0 0 2.2 0 0 5 .001\n\
    GW 3 {n} 0 0 2.2 .3 0 2.2 .001\nGW 4 9 .3 0 0 .3 0 2.2 .001\nGW 5 9 .3 0 2.2 .3 0 4.6 .001\n";
/// A wire sloping up from a riser of one segment on the ground (tag 1).
const RISER: &str = "GW 1 {n} 0 0 0 0 0 .3 .001\nGW 2 15 0 0 .3 3.2 0 3.9 .001\n";
/// Two wires 0.1 m apart, joined at both ends by a run: a closed loop.
const FOLDED: &str = "GW 1 41 -5.1 0 0 5.1 0 0 .001\nGW 2 {n} 5.1 0 0 5.1 0 .1 .001\n\
    GW 3 41 5.1 0 .1 -5.1 0 .1 .001\nGW 4 {n} -5.1 0 .1 -5.1 0 0 .001\n";
/// A second wire beside [`jog`], for a line to it.
const BESIDE: &str = "GW 4 21 3 0 -5 3 0 2 .001\n";
/// A wire far from [`vee`] that feeds it through a line.
const FEEDER: &str = "GW 4 21 20 0 8 20 0 18 .001\n";

/// A closed ring of 16 runs, 3.6 m in radius: every wire of it is one.
fn ring() -> String {
    let p = |i: i32| {
        let a = (f64::from(i) + 0.5) * std::f64::consts::PI / 8.0;
        (3.6 * a.cos(), 3.6 * a.sin())
    };
    (0..16)
        .map(|i| {
            let (a, b) = (p(i), p(i + 1));
            format!(
                "GW {} {{n}} {:.6} {:.6} 0 {:.6} {:.6} 0 .001\n",
                i + 1,
                a.0,
                a.1,
                b.0,
                b.1
            )
        })
        .collect()
}

const FED_1: &str = "EX 0 1 15 0 1 0\n";
const FED_2: &str = "EX 0 2 {c} 0 1 0\n";

type Row = (&'static str, String, String, (f64, f64));

/// (what, wires, cards, nec2c with nine segments for each of the deck's.) nec2c's step from
/// there to 27 times is under 1 % on every row.
fn table() -> Vec<Row> {
    let j = |cards: &str| format!("{cards}{FED_1}");
    vec![
        (
            "a V fed on 200 mm",
            vee(0.2),
            FED_2.into(),
            (55.762, -16.816),
        ),
        (
            "a V fed on 50 mm",
            vee(0.05),
            FED_2.into(),
            (52.622, -39.236),
        ),
        ("a jog of 400 mm", jog(0.4), j(""), (68.644, 0.669)),
        ("a jog of 100 mm", jog(0.1), j(""), (67.292, -28.275)),
        ("a jog of 20 mm", jog(0.02), j(""), (67.080, -33.900)),
        (
            "both ends of a folded dipole",
            FOLDED.into(),
            "EX 0 1 21 0 1 0\n".into(),
            (300.66, 63.031),
        ),
        (
            "a ring of runs",
            ring(),
            "EX 0 1 {c} 0 1 0\n".into(),
            (148.68, 77.41),
        ),
        (
            "a fed riser",
            RISER.into(),
            "GN 1\nEX 0 1 {c} 0 1 0\n".into(),
            (22.788, -9.516),
        ),
        (
            "a load on the run",
            jog(0.4),
            j("LD 4 2 {c} {c} 50 300\n"),
            (192.68, 320.95),
        ),
        (
            "a capacitive one",
            jog(0.4),
            j("LD 4 2 {c} {c} 0 -400\n"),
            (53.573, -181.57),
        ),
        (
            "a lossy run",
            jog(0.4),
            j("LD 5 2 1 {n} 1e5\n"),
            (69.774, 1.612),
        ),
        (
            "a load per metre",
            jog(0.4),
            j("LD 2 2 {c} {c} PERM\n"),
            (100.7, 22.061),
        ),
        (
            "a network from the run",
            jog(0.4),
            j("NT 1 5 2 {c} 0 .002 0 -.001 0 .003\n"),
            (41.555, -318.51),
        ),
        (
            "a line from the run",
            jog(0.4) + BESIDE,
            j("TL 2 {c} 4 11 300 3\n"),
            (41.707, -17.925),
        ),
        (
            "a run fed by a line",
            vee(0.2) + FEEDER,
            "TL 2 {c} 4 11 300 3\nEX 0 4 11 0 1 0\n".into(),
            (71.127, -20.538),
        ),
        (
            "300 mm between junctions",
            aitch(0.3),
            "EX 0 1 6 0 1 0\n".into(),
            (6.532, -883.34),
        ),
        (
            "50 mm between junctions",
            aitch(0.05),
            "EX 0 1 6 0 1 0\n".into(),
            (3.660, -758.77),
        ),
        (
            "over a finite ground",
            vee(0.2),
            "GN 0 0 0 0 13 .005\n".to_string() + FED_2,
            (59.561, -25.896),
        ),
        (
            "over a perfect ground",
            vee(0.2),
            "GN 1\n".to_string() + FED_2,
            (64.069, -31.261),
        ),
    ]
}

/// The deck with `run` segments a run. A load per metre lies whole on a run's middle piece,
/// so the deck written in thirds carries three times it there.
fn written(wires: &str, cards: &str, run: usize) -> String {
    let per_metre = if run == 1 { "100 1e-6 0" } else { "300 3e-6 0" };
    deck(wires, &cards.replace("PERM", per_metre), run)
}

#[test]
fn the_linear_basis_reads_what_nec2c_reads_on_nine_times_the_segments() {
    for (what, wires, cards, nec) in table() {
        let z = feed(&written(&wires, &cards, 1), "linear");
        let off = dist(z, nec) / nec.0.hypot(nec.1);
        assert!(
            off < 0.013,
            "{what}: {z:?} is {:.2} % off {nec:?}",
            100.0 * off
        );
    }
}

/// The deck written with three segments there, to the printed digit, in both bases. Beside
/// the table: what nec2c is no reference for, and a current source, which it prints no
/// impedance of.
#[test]
fn a_deck_with_a_run_is_the_deck_that_writes_it_in_three() {
    let mut all: Vec<(&str, String, String)> =
        table().into_iter().map(|(a, b, c, _)| (a, b, c)).collect();
    let fed_3 = "EX 0 3 {c} 0 1 0\n";
    let fan: String = [(1, 1), (1, -1), (-1, 1), (-1, -1)]
        .iter()
        .enumerate()
        .map(|(i, (x, z))| {
            let (x, z) = (f64::from(*x), f64::from(*z));
            format!(
                "GW {} 15 {} 0 0 {:.4} 0 {} .001\n",
                i + 3,
                0.1 * x,
                4.7 * x,
                1.6 * z
            )
        })
        .collect();
    all.extend([
        ("a current source", vee(0.2), "EX 4 2 {c} 0 1 0\n".into()),
        ("lossy wires", jog(0.4), format!("LD 5 0 0 0 1e5\n{FED_1}")),
        ("fed between junctions", aitch(0.3), fed_3.into()),
        (
            "a fan's feed wire",
            format!("GW 2 {{n}} -.1 0 0 .1 0 0 .001\n{fan}"),
            FED_2.into(),
        ),
        (
            "between junctions on a perfect ground",
            AITCH_ON_GROUND.into(),
            "GN 1\nEX 0 1 1 0 1 0\n".into(),
        ),
        (
            "fed there",
            AITCH_ON_GROUND.into(),
            format!("GN 1\n{fed_3}"),
        ),
        (
            "a thicker run",
            "GW 1 21 0 0 -5 0 0 0 .001\nGW 2 {n} 0 0 0 .3 0 0 .002\nGW 3 21 .3 0 0 .3 0 5 .001\n"
                .into(),
            FED_2.into(),
        ),
        (
            "a riser to a junction",
            format!("{RISER}GW 3 15 0 0 .3 -3.2 0 3.9 .001\n"),
            "GN 1\nEX 0 1 {c} 0 1 0\n".into(),
        ),
    ]);
    for (what, wires, cards) in all {
        for basis in BASES {
            let [a, b] = [1, 3].map(|run| feed(&written(&wires, &cards, run), basis));
            // A fed run is cut round the gap in the linear basis, not in thirds, and a third
            // that is fed is cut again (FND-588): the two meshes are not one.
            let same = if basis == "linear" { 1e-3 } else { 1e-9 };
            assert!(
                dist(a, b) <= same * b.0.hypot(b.1),
                "{what}, {basis}: {a:?} against {b:?} in three"
            );
        }
    }
}

/// The same receiving, by the currents: fnec's equal the three-piece deck's, and the linear
/// ones are within 1 % of nec2c's at nine times the segments at the wire's middle.
#[test]
fn a_run_receives_as_the_deck_that_writes_it_in_three() {
    let wave = "EX 1 1 1 0 60 0 0\n";
    for basis in BASES {
        let [one, three] =
            [1, 3].map(|run| rows(&fnec(&deck(&jog(0.4), wave, run), basis, &[]), "CURRENTS"));
        assert_eq!((one.len(), three.len()), (31, 33));
        let peak = one.iter().map(|r| r[2].hypot(r[3])).fold(0.0, f64::max);
        for r in &one {
            let seg = if r[0] == 2.0 { 2.0 } else { r[1] };
            let twin = three
                .iter()
                .find(|t| t[0] == r[0] && t[1] == seg)
                .expect("twin");
            let off = dist((r[2], r[3]), (twin[2], twin[3]));
            assert!(off <= 1e-9 * peak, "{basis}: {r:?} against {twin:?}");
        }
        if basis == "linear" {
            for (tag, seg, nec) in [
                (1.0, 15.0, (-0.074457, 0.0024794)),
                (2.0, 1.0, (-0.061015, 0.0022908)),
                (3.0, 5.0, (-0.033791, 0.001311)),
            ] {
                let r = one
                    .iter()
                    .find(|r| r[0] == tag && r[1] == seg)
                    .expect("row");
                let off = dist((r[2], r[3]), nec) / nec.0.hypot(nec.1);
                assert!(off < 0.01, "tag {tag} segment {seg}: {r:?} against {nec:?}");
            }
        }
    }
}

/// The report names the deck's own segments: one row a segment in the current table and in
/// the NEC-2D segment list, the run's carrying the middle third's current, and every load,
/// source and row beside the run keeping its number.
#[test]
fn the_tables_name_the_decks_own_segments() {
    let cards = format!("LD 4 2 {{c}} {{c}} 50 300\n{FED_1}");
    let [one, three] = [1, 3].map(|run| deck(&jog(0.4), &cards, run).replace("EN\n", "XQ\nEN\n"));
    for basis in BASES {
        let own: Vec<(f64, f64)> = rows(&fnec(&one, basis, &[]), "CURRENTS")
            .iter()
            .map(|r| (r[0], r[1]))
            .collect();
        let want: Vec<(f64, f64)> = [(1, 21), (2, 1), (3, 9)]
            .iter()
            .flat_map(|&(t, n)| (1..=n).map(move |s| (f64::from(t), f64::from(s))))
            .collect();
        assert_eq!(own, want, "{basis}");
        // NEC-2D's "SEG. TAG" rows: ten columns, the current's four last.
        let [a, b] = [&one, &three].map(|d| {
            let out = fnec(d, basis, &["--output-format", "nec2d"]);
            let at = out
                .find("CURRENTS AND LOCATION")
                .expect("the current table");
            let rows: Vec<Vec<f64>> = out[at..]
                .lines()
                .map(|l| l.split_whitespace().map_while(|t| t.parse().ok()).collect())
                .skip_while(|r: &Vec<f64>| r.len() != 10)
                .take_while(|r| r.len() == 10)
                .collect();
            rows
        });
        assert_eq!((a.len(), b.len()), (31, 33), "{basis}");
        // The run is segment 22; in the written-out deck its middle is 23.
        assert_eq!((a[21][0], a[21][1]), (22.0, 2.0));
        assert_eq!((b[22][0], b[22][1]), (23.0, 2.0));
        assert_eq!(a[21][6..], b[22][6..], "{basis}: the run's current");
        assert_eq!((a[30][0], a[30][1]), (31.0, 3.0));
    }
}

/// The pulse basis says on stderr, once, that it can be far off on such a run, naming the
/// shortest by the deck's tag and segment; the linear basis and the MPIE do not, and the
/// sinusoidal solver, which shares the geometry, refuses the deck as it did.
#[test]
fn the_pulse_basis_warns_of_the_run_and_no_other_solver_does() {
    let run = |text: &str, args: &[&str]| {
        let dir = common::TempDir::new("one-piece-warning");
        let path = dir.join("deck.nec");
        std::fs::write(&path, text).expect("write deck");
        let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
            .args(["--exec", "cpu"])
            .args(args)
            .arg(&path)
            .output()
            .expect("run fnec");
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        let said: Vec<String> = stderr
            .lines()
            .filter(|l| l.contains("solved in three pieces"))
            .map(str::to_string)
            .collect();
        (out.status.success(), said)
    };
    for (text, names) in [
        (
            deck(&jog(0.4), FED_1, 1),
            "tag 2 segment 1, 400 mm long, is one",
        ),
        (
            deck(FOLDED, "EX 0 1 21 0 1 0\n", 1),
            "tag 2 segment 1, 100 mm long (the shortest of 2 such runs), is one",
        ),
    ] {
        fnec(&text, "linear", &[]); // the content guard, and that the remedy solves
        let (ok, said) = run(&text, &["--hallen-basis", "pulse"]);
        assert!(ok && said.len() == 1, "{said:?}");
        assert!(
            said[0].starts_with("warning: ") && said[0].contains(names),
            "{said:?}"
        );
        assert!(
            said[0].ends_with("re-run with `--hallen-basis linear`"),
            "{said:?}"
        );
        assert_eq!(run(&text, &["--hallen-basis", "linear"]), (true, vec![]));
        assert_eq!(run(&text, &["--solver", "mpie"]), (true, vec![]));
        assert!(!run(&text, &["--solver", "sinusoidal"]).0);
    }
    assert_eq!(
        run(&deck(&jog(0.4), FED_1, 3), &["--hallen-basis", "pulse"]),
        (true, vec![])
    );
}

/// Runs shorter than their three-piece deck can be written (its pieces fall under NEC's
/// join tolerance beside 0.33 m) tend to the wire without the jog in the linear basis, and
/// a fed one to a steady value. Printed values of 2026-12-27, held to 0.02 Ω: no reference
/// has settled on them, the step is what is judged.
#[test]
fn shorter_runs_tend_to_none_in_the_linear_basis() {
    let straight = feed(
        &deck(
            "GW 1 21 0 0 -5 0 0 2 .001\nGW 3 9 0 0 2 0 0 5 .001\n",
            FED_1,
            1,
        ),
        "linear",
    );
    assert!(dist(straight, (67.006, -34.546)) < 0.02, "{straight:?}");
    let mut last = f64::INFINITY;
    for h in [0.1, 0.02, 0.006, 0.002, 0.001] {
        let off = dist(feed(&deck(&jog(h), FED_1, 1), "linear"), straight);
        assert!(off < last / 2.0, "{h} m: {off} Ω off after {last}");
        last = off;
    }
    assert!(last < 0.02, "a jog of 1 mm is {last} Ω off none");

    for (g, want) in [
        (0.02, (52.142, -43.755)),
        (0.01, (51.962, -45.301)),
        (0.006, (51.886, -45.928)),
    ] {
        let z = feed(
            &deck(&vee_reaching(g, 75f64.sqrt() / 2.0), FED_2, 1),
            "linear",
        );
        assert!(dist(z, want) < 0.02, "{g} m: {z:?} against {want:?}");
    }
}

/// A telescoping element, one segment a tube, 10.2 m long and 12.5 to 6.5 mm in radius: the
/// linear basis reads it within 2 Ω of its own value on 27 segments a tube (pulse agrees
/// with that to 0.7 Ω, and no other reference exists for radius steps, which both bases
/// say), and one tube written in two segments moves it by less than 0.1 Ω. It was refused
/// in the linear basis, and in pulse that one change moved it by 34 Ω.
#[test]
fn a_telescope_of_one_segment_tubes_does_not_jump() {
    let element = |inner: [usize; 3], tip: usize, centre: usize| {
        let mut text = format!("GW 1 {centre} -1.2 0 10 1.2 0 10 .0125\n");
        let (mut x, mut tag) = (1.2, 2);
        for (len, r, n) in [
            (0.9, 0.011, inner[0]),
            (0.9, 0.0095, inner[1]),
            (0.9, 0.008, inner[2]),
            (1.2, 0.0065, tip),
        ] {
            for side in [1.0, -1.0] {
                text += &format!(
                    "GW {tag} {n} {:.3} 0 10 {:.3} 0 10 {r}\n",
                    side * x,
                    side * (x + len)
                );
                tag += 1;
            }
            x += len;
        }
        deck(&text, &format!("EX 0 1 {} 0 1 0\n", centre.div_ceil(2)), 1)
    };
    let one = feed(&element([1, 1, 1], 1, 3), "linear");
    let fine = feed(&element([27, 27, 27], 27, 27), "linear");
    assert!(dist(fine, (68.712, -24.190)) < 0.02, "{fine:?}");
    assert!(dist(one, fine) < 2.0, "{one:?} against {fine:?}");
    let pulse = feed(&element([27, 27, 27], 27, 27), "pulse");
    assert!(dist(pulse, fine) < 1.0, "{pulse:?} against {fine:?}");
    for inner in [[2, 1, 1], [1, 2, 1], [1, 1, 2]] {
        let two = feed(&element(inner, 1, 3), "linear");
        assert!(dist(one, two) < 0.1, "{inner:?}: {two:?} against {one:?}");
    }
}
