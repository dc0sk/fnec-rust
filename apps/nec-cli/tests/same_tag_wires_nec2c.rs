// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-335 — a wire is a generated wire, whatever it is tagged.
//!
//! The Hallén wire list broke on a tag change, so a stepped element, a loop or a
//! folded dipole written on ONE tag was solved as one straight uniform run: the
//! square loop read 48.369 + j103.821 where nec2c gives 109.65 − j152.24, exit 0
//! and no word. nec2c connects wires by coincident ends and never reads a tag, so
//! it gives one answer for every numbering; fnec now does too.
//!
//! nec2c 1.3.1 values (each deck with an `XQ` card added, which nec2c needs to
//! print an impedance — without one it exits 0 and prints none), 29.9 MHz, 1 mm
//! wire unless the deck says otherwise:
//!
//! | deck | nec2c |
//! |---|---|
//! | square loop, 2.5 m sides, 11 segments a side | 109.65 − j152.24 |
//! | delta loop, 10/3 m sides, 11 segments a side | 103.73 − j176.44 |
//! | octagon, R 0.16 m, 2 segments a side | 0.017828 + j192.68 |
//! | delta loop, apex on `GN 1`, 2.5 m sides | 41.996 − j1099.2 |
//! | 5/10/5 stepped element (3 / 6 / 3 mm), 20 segments | 77.001 + j19.828 |
//!
//! nec2c is no reference on the stepped element itself (its reactance drifts with
//! the mesh, j19.8 → j38.2 over 20 → 541 segments); the Leeson-equivalent uniform
//! element, `fnec taper --sections "0.012,1.25 0.006,1.25"`, is: 72.469 + j2.186
//! at 189 segments. The invariance assertions need no reference at all.

use std::process::Command;

mod common;

const MPIE: &[&str] = &["--solver", "mpie"];
const HALLEN: &[&str] = &["--solver", "hallen"];

#[derive(Debug)]
struct Run {
    z: (f64, f64),
    stderr: String,
}

/// `fnec` on `deck`: the first feedpoint's impedance and stderr, or the refusal.
fn fnec(deck: &str, args: &[&str]) -> Result<Run, String> {
    let dir = common::TempDir::new("same-tag-wires");
    let path = dir.join("deck.nec");
    std::fs::write(&path, deck).expect("write deck");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .arg(&path)
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.status.success() {
        return Err(stderr);
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let row: Vec<f64> = stdout
        .lines()
        .skip_while(|l| *l != "FEEDPOINTS")
        .nth(2)
        .expect("feedpoint row")
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    Ok(Run {
        z: (row[6], row[7]),
        stderr,
    })
}

fn solve(deck: &str, args: &[&str]) -> Run {
    fnec(deck, args).unwrap_or_else(|e| panic!("{deck}\nwas refused: {e}"))
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// The deck's own warnings, with the numbers that name a tag or a segment made
/// the same, so two numberings of one deck can be compared.
fn warnings(stderr: &str) -> Vec<String> {
    stderr
        .lines()
        .filter(|l| l.starts_with("warning:"))
        .map(|l| {
            let mut out = String::new();
            let mut words = l.split_whitespace().peekable();
            while let Some(w) = words.next() {
                out.push_str(w);
                if matches!(w, "tag" | "tags" | "segment" | "segments") {
                    if let Some(n) = words.peek() {
                        if n.trim_end_matches(&[',', ';', ')'][..])
                            .parse::<u32>()
                            .is_ok()
                        {
                            words.next();
                            out.push_str(" N");
                        }
                    }
                }
                out.push(' ');
            }
            out
        })
        .collect()
}

// ---------------------------------------------------------------------------
// The decks.
// ---------------------------------------------------------------------------

/// 15/31/15 segments, 3 / 6 / 3 mm: the ledger's stepped element at three times
/// the mesh. `tags` per wire; `ex` is the feed reference `tag seg` for the centre.
fn stepped(tags: [u32; 3], ex: &str) -> String {
    format!(
        "CE\nGW {} 15 0 -2.5 0 0 -1.25 0 0.003\nGW {} 31 0 -1.25 0 0 1.25 0 0.006\n\
         GW {} 15 0 1.25 0 0 2.5 0 0.003\nGE 0\nEX 0 {ex} 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n",
        tags[0], tags[1], tags[2]
    )
}

/// The five numberings of the stepped element, with the feed on its centre
/// segment (absolute segment 31 of 61 on a one-tag deck).
fn stepped_numberings() -> Vec<(String, String)> {
    vec![
        ("tags 1,2,3".into(), stepped([1, 2, 3], "2 16")),
        ("tags 1,2,1".into(), stepped([1, 2, 1], "2 16")),
        ("tags 1,1,1".into(), stepped([1, 1, 1], "1 31")),
        ("tags 0,0,0".into(), stepped([0, 0, 0], "0 31")),
        ("tags 1,1,2".into(), stepped([1, 1, 2], "1 31")),
    ]
}

const SIDE: f64 = 1.25;

/// A square loop, 2.5 m sides, 11 segments a side, fed at the middle of the first.
/// `how`: four `GW`s on `tags`, or one `GW` and `GR itg 4`.
fn square(tags: [u32; 4], gr: Option<u32>) -> String {
    let p = [
        (SIDE, -SIDE),
        (SIDE, SIDE),
        (-SIDE, SIDE),
        (-SIDE, -SIDE),
        (SIDE, -SIDE),
    ];
    let geometry = match gr {
        Some(itg) => format!(
            "GW {} 11 {SIDE} {} 0 {SIDE} {SIDE} 0 0.001\nGR {itg} 4\n",
            tags[0], -SIDE
        ),
        None => (0..4)
            .map(|i| {
                format!(
                    "GW {} 11 {} {} 0 {} {} 0 0.001\n",
                    tags[i],
                    p[i].0,
                    p[i].1,
                    p[i + 1].0,
                    p[i + 1].1
                )
            })
            .collect(),
    };
    format!(
        "CE\n{geometry}GE 0\nEX 0 {} 6 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n",
        tags[0]
    )
}

/// A delta loop of 10/3 m sides in the x-y plane, 11 segments a side, fed at the
/// middle of the first.
fn delta(tags: [u32; 3]) -> String {
    let b = 10.0 / 3.0;
    let c = (5.0 / 3.0, b * 3f64.sqrt() / 2.0);
    let v = [(0.0, 0.0), (b, 0.0), c, (0.0, 0.0)];
    let wires: String = (0..3)
        .map(|i| {
            format!(
                "GW {} 11 {} {} 0 {} {} 0 0.001\n",
                tags[i],
                v[i].0,
                v[i].1,
                v[i + 1].0,
                v[i + 1].1
            )
        })
        .collect();
    format!(
        "CE\n{wires}GE 0\nEX 0 {} 6 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n",
        tags[0]
    )
}

/// A folded dipole: two 5 m wires 0.1 m apart, 21 segments each, joined by two
/// 2-segment ends; fed at the middle of the first.
fn folded(tags: [u32; 4]) -> String {
    format!(
        "CE\nGW {} 21 -2.5 0 0 2.5 0 0 0.001\nGW {} 2 2.5 0 0 2.5 0 -0.1 0.001\n\
         GW {} 21 2.5 0 -0.1 -2.5 0 -0.1 0.001\nGW {} 2 -2.5 0 -0.1 -2.5 0 0 0.001\n\
         GE 0\nEX 0 {} 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n",
        tags[0], tags[1], tags[2], tags[3], tags[0]
    )
}

/// A regular octagon of circumradius `r` m, `n` segments a side, as one `GW` and
/// `GR itg 8`.
fn octagon(r: f64, n: u32, itg: u32, tag: u32) -> String {
    let a = 22.5f64.to_radians();
    format!(
        "CE\nGW {tag} {n} {:.9} {:.9} 0 {:.9} {:.9} 0 0.001\nGR {itg} 8\nGE 0\n\
         EX 0 {tag} 1 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n",
        r * a.cos(),
        -r * a.sin(),
        r * a.cos(),
        r * a.sin()
    )
}

/// A delta loop standing on its apex over a perfect ground (`GN 1`), the apex ON
/// the ground, 11 segments a side, fed at the middle of the top side. `tags` per
/// wire; the feed is the top wire's middle segment.
fn delta_on_ground(tags: [u32; 3]) -> String {
    let h = 2.5 * 3f64.sqrt() / 2.0;
    let v = [(0.0, 0.0), (-1.25, h), (1.25, h), (0.0, 0.0)];
    let wires: String = (0..3)
        .map(|i| {
            format!(
                "GW {} 11 {} 0 {} {} 0 {} 0.001\n",
                tags[i],
                v[i].0,
                v[i].1,
                v[i + 1].0,
                v[i + 1].1
            )
        })
        .collect();
    // The top wire is the second: its middle is segment 6 of its tag, or absolute
    // 17 when all three share a tag.
    let ex = if tags[0] == tags[1] {
        format!("{} 17", tags[1])
    } else {
        format!("{} 6", tags[1])
    };
    format!("CE\n{wires}GE 1\nGN 1\nEX 0 {ex} 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n")
}

// ---------------------------------------------------------------------------
// Red without the fix.
// ---------------------------------------------------------------------------

/// The ledger's stepped element on one tag is the element the graph route solves:
/// within 3.5 Ω in R and 6 Ω in X of nec2c's Leeson-equivalent value, within 1.5 Ω
/// of the MPIE, with no caveat that a step is left out. Before: 78.697 + j36.840 and the taper caveat.
#[test]
fn a_stepped_element_on_one_tag_is_its_leeson_equivalent() {
    let deck = stepped([1, 1, 1], "1 31");
    let leeson = (72.469, 2.186);
    let h = solve(&deck, HALLEN);
    assert!(
        (h.z.0 - leeson.0).abs() < 3.5 && (h.z.1 - leeson.1).abs() < 6.0,
        "Hallén {:?} vs nec2c's Leeson-equivalent {leeson:?}",
        h.z
    );
    let m = solve(&deck, MPIE);
    assert!(dist(h.z, m.z) < 1.5, "Hallén {:?} vs MPIE {:?}", h.z, m.z);
    let label = "but no trusted reference value exists for radius steps";
    assert!(
        h.stderr.matches(label).count() == 1 && !h.stderr.contains("FND-252"),
        "a step solved on the graph needs no caveat that it is left out: {}",
        h.stderr
    );
}

/// One geometry, one answer: five numberings of the stepped element. Before: three
/// Hallén values (74.614 − j2.097, 78.697 + j36.840, 75.2 + j15) and a caveat on the
/// one-tag ones. nec2c prints 77.001 + j19.828 for all five at 20 segments.
#[test]
fn tag_numbering_does_not_change_a_stepped_element() {
    let all = stepped_numberings();
    let first = solve(&all[0].1, HALLEN);
    for (name, deck) in &all {
        let r = solve(deck, HALLEN);
        assert!(
            dist(r.z, first.z) < 1e-6,
            "{name}: {:?} vs {:?}",
            r.z,
            first.z
        );
        assert_eq!(
            warnings(&r.stderr),
            warnings(&first.stderr),
            "{name}: the warnings differ"
        );
    }
}

/// A loop on one tag is the loop. Before: 48.369 + j103.821 (the four-`GW` deck)
/// and the same for `GW` + `GR 0 4`, against nec2c's 109.65 − j152.24; the
/// distinct-tag deck is 107.529 − j149.210, 2.2 % off.
#[test]
fn a_square_loop_on_one_tag_is_the_loop() {
    let nec2c = (109.65, -152.24);
    let reference = solve(&square([1, 2, 3, 4], None), HALLEN);
    for (name, deck) in [
        ("four GW, one tag", square([1; 4], None)),
        ("four GW, tag 0", square([0; 4], None)),
        ("GW + GR 0 4", square([1; 4], Some(0))),
        ("GW + GR 1 4", square([1; 4], Some(1))),
    ] {
        let r = solve(&deck, HALLEN);
        assert!(
            dist(r.z, reference.z) < 1e-6,
            "{name}: {:?} vs the four-tag deck {:?}",
            r.z,
            reference.z
        );
        assert!(
            dist(r.z, nec2c) < 0.03 * nec2c.0.hypot(nec2c.1),
            "{name}: {:?} vs nec2c {nec2c:?}",
            r.z
        );
    }
    // The MPIE was right on every numbering; it must still be.
    let m1 = solve(&square([1; 4], None), MPIE);
    let m4 = solve(&square([1, 2, 3, 4], None), MPIE);
    assert!(dist(m1.z, m4.z) < 1e-6, "{:?} vs {:?}", m1.z, m4.z);
}

/// The same for a delta loop (nec2c 103.73 − j176.44; the four-tag deck is 3.2 %
/// off, the one-tag deck read 141.167 + j184.739).
#[test]
fn a_delta_loop_on_one_tag_is_the_loop() {
    let nec2c = (103.73, -176.44);
    let reference = solve(&delta([1, 2, 3]), HALLEN);
    let one = solve(&delta([1, 1, 1]), HALLEN);
    assert!(
        dist(one.z, reference.z) < 1e-6,
        "{:?} vs {:?}",
        one.z,
        reference.z
    );
    assert!(
        dist(one.z, nec2c) < 0.04 * nec2c.0.hypot(nec2c.1),
        "{:?} vs nec2c {nec2c:?}",
        one.z
    );
}

/// A folded dipole on one tag is the one on four, and says what the four-tag deck says
/// (FND-342; here that it is a loop. Its wires 0.1 m apart are no longer cautioned, since
/// every solver resolves them, FND-533). Before: 79.857 +
/// j151.704 and one warning fewer, against 345.808 + j195.248. The linear basis (FND-504)
/// reads 354.764 + j212.151 and is held to nec2c on nine times the pieces,
/// 354.68 + j211.96; it was nec2c on the deck's own mesh, 345.28 + j221.1, which moves
/// 13 Ω under its own refinement.
#[test]
fn a_folded_dipole_on_one_tag_is_solved_and_cautioned_as_on_four() {
    let four = solve(&folded([1, 2, 3, 4]), HALLEN);
    let one = solve(&folded([1; 4]), HALLEN);
    let zero = solve(&folded([0; 4]), HALLEN);
    assert!(dist(one.z, four.z) < 1e-6, "{:?} vs {:?}", one.z, four.z);
    assert!(dist(zero.z, four.z) < 1e-6, "{:?} vs {:?}", zero.z, four.z);
    assert!(
        !warnings(&four.stderr).is_empty() && !four.stderr.contains("run parallel"),
        "the four-tag deck's caveat has moved: {}",
        four.stderr
    );
    assert_eq!(warnings(&one.stderr), warnings(&four.stderr));
    assert_eq!(warnings(&zero.stderr), warnings(&four.stderr));
    let nec2c = (354.68, 211.96);
    assert!(
        (one.z.0 - nec2c.0).abs() < 3.0 && (one.z.1 - nec2c.1).abs() < 30.0,
        "{:?} vs nec2c {nec2c:?}",
        one.z
    );
}

/// An octagon of two segments a side: one tag is the loop (before: 0.351 + j150.2,
/// a tenth of nec2c's R and silent), and so is one segment a side, on every numbering
/// (before FND-335 one tag answered 0.1845 + j147.3 with no warning; from then until each
/// side was split, FND-504, all were refused): nec2c 0.0177 + j193.67. A loop the geometry
/// still refuses, its one-segment run too short to split, is refused on every numbering.
#[test]
fn an_octagon_on_one_tag_is_the_loop_or_is_refused() {
    let nec2c = (0.017828, 192.68);
    for deck in [
        octagon(0.16, 2, 0, 1),
        octagon(0.16, 2, 1, 1),
        octagon(0.16, 2, 0, 0),
    ] {
        let r = solve(&deck, HALLEN);
        assert!(r.z.0 < 0.1 && r.z.0 > 0.0, "R {:?}", r.z);
        assert!(
            (r.z.1 - nec2c.1).abs() < 5.0,
            "{:?} vs nec2c {nec2c:?}",
            r.z
        );
    }
    let one_a_side = (0.0177, 193.67);
    for deck in [
        octagon(0.16, 1, 0, 1),
        octagon(0.16, 1, 1, 1),
        octagon(0.16, 1, 0, 0),
    ] {
        let r = solve(&deck, HALLEN);
        assert!(r.z.0 < 0.1 && r.z.0 > 0.0, "R {:?}", r.z);
        assert!(
            (r.z.1 - one_a_side.1).abs() < 5.0,
            "{:?} vs nec2c {one_a_side:?}",
            r.z
        );
    }
    for tag in ["GW 91 ", "GW 1 ", "GW 0 "] {
        let mut stub = common::STUB_LOOP.to_string();
        for own in ["GW 91 ", "GW 92 ", "GW 93 ", "GW 94 "] {
            stub = stub.replace(own, tag);
        }
        let deck = format!(
            "CE\nGW 5 21 0 0 -2.5 0 0 2.5 .001\n{stub}GE 0\nEX 0 5 11 0 1 0\n\
             FR 0 1 0 0 29.9 0\nEN\n"
        );
        let e = fnec(&deck, HALLEN).expect_err("a loop with an unsplit run is refused");
        assert!(
            e.contains("closed loop with a straight run one segment long"),
            "{tag}: {e}"
        );
    }
}

/// A loop with a vertex on the ground: all-zero tags gave a FOURTH answer, because
/// the image's tag `tag + max_tag` is 0 again and the original and its image chain
/// into one wire. nec2c 41.996 − j1099.2 on every numbering; fnec is 6.8 % off in
/// X on all of them (before: −43.788 + j1672.573, −49.930 − j977.277,
/// 36.870 − j1024.294).
#[test]
fn a_loop_on_the_ground_is_one_answer_on_every_numbering() {
    let nec2c = (41.996, -1099.2);
    let reference = solve(&delta_on_ground([1, 2, 3]), HALLEN);
    for (name, tags) in [
        ("tags 0,0,0", [0; 3]),
        ("tags 1,1,1", [1; 3]),
        ("tags 1,1,2", [1, 1, 2]),
    ] {
        let r = solve(&delta_on_ground(tags), HALLEN);
        assert!(
            dist(r.z, reference.z) < 1e-6,
            "{name}: {:?} vs {:?}",
            r.z,
            reference.z
        );
    }
    assert!(
        dist(reference.z, nec2c) < 0.08 * nec2c.0.hypot(nec2c.1),
        "{:?} vs nec2c {nec2c:?}",
        reference.z
    );
}

// ---------------------------------------------------------------------------
// Controls: green before and after.
// ---------------------------------------------------------------------------

/// A straight uniform conductor split across two cards does not move with the tag:
/// one tag or two (80.902 + j39.846 in the pulse basis before and after FND-335,
/// 81.993 + j44.148 in the linear one, the default since FND-504; 81.741 + j43.072 until
/// FND-529).
#[test]
fn a_straight_uniform_split_does_not_move() {
    let split = |a: u32, b: u32, ex: &str| {
        format!(
            "CE\nGW {a} 10 0 0 -2.5 0 0 0 0.003\nGW {b} 11 0 0 0 0 0 2.5 0.003\nGE 0\n\
             EX 0 {ex} 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
        )
    };
    let one = solve(&split(1, 1, "1 11"), HALLEN);
    let two = solve(&split(1, 2, "2 1"), HALLEN);
    assert!(dist(one.z, two.z) < 1e-6, "{:?} vs {:?}", one.z, two.z);
    assert!(
        (one.z.0 - 81.993).abs() < 1e-3 && (one.z.1 - 44.1475).abs() < 1e-3,
        "{:?}",
        one.z
    );
}

/// An L bend on one tag keeps the path route and its value: 95.073175 + j10.092910
/// on one tag and on two (nec2c 95.940 + j17.489).
#[test]
fn a_bend_on_one_tag_keeps_its_value() {
    let bend = |a: u32, b: u32, ex: &str| {
        format!(
            "CE\nGW {a} 11 0 0 0 0 0 2.5 0.001\nGW {b} 11 0 0 2.5 2.5 0 2.5 0.001\nGE 0\n\
             EX 0 {ex} 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
        )
    };
    let one = solve(&bend(1, 1, "1 1"), HALLEN);
    let two = solve(&bend(1, 2, "1 1"), HALLEN);
    assert!(dist(one.z, two.z) < 1e-6, "{:?} vs {:?}", one.z, two.z);
}

/// A step with a one-segment side is still named on one tag (the graph builder's
/// refusal, not the taper caveat), as on three tags.
#[test]
fn a_run_one_segment_long_on_one_tag_is_named_as_on_three() {
    let deck = |a: u32, b: u32, c: u32, ex: &str| {
        format!(
            "CE\nGW {a} 1 0 -2.5 0 0 -2.2 0 0.003\nGW {b} 10 0 -2.2 0 0 2.2 0 0.006\n\
             GW {c} 1 0 2.2 0 0 2.5 0 0.003\nGE 0\nEX 0 {ex} 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
        )
    };
    let three = fnec(&deck(1, 2, 3, "2 5"), HALLEN);
    let one = fnec(&deck(1, 1, 1, "1 6"), HALLEN);
    match (&three, &one) {
        (Ok(a), Ok(b)) => assert_eq!(warnings(&a.stderr), warnings(&b.stderr)),
        (Err(a), Err(b)) => assert_eq!(a, b),
        _ => panic!("one numbering is refused and the other is not"),
    }
}

// ---------------------------------------------------------------------------
// The standing check for the class: a tag is a label for addressing, and a
// decision about geometry must not read it. Three rows were open on one tag-reading
// decision (FND-335, FND-342, FND-343); this holds the whole family.
// ---------------------------------------------------------------------------

/// A deck as the same geometry under several numberings (distinct tags, one tag,
/// tag 0 with absolute segment references); every numbering must give one
/// impedance and one set of warnings.
#[test]
fn tag_numbering_is_a_label() {
    let bend = |a: u32, b: u32, ex: &str| {
        format!(
            "CE\nGW {a} 11 0 0 0 0 0 2.5 0.001\nGW {b} 11 0 0 2.5 2.5 0 2.5 0.001\nGE 0\n\
             EX 0 {ex} 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
        )
    };
    let split = |a: u32, b: u32, ex: &str| {
        format!(
            "CE\nGW {a} 10 0 0 -2.5 0 0 0 0.003\nGW {b} 11 0 0 0 0 0 2.5 0.003\nGE 0\n\
             EX 0 {ex} 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
        )
    };
    let families: Vec<(&str, Vec<String>)> = vec![
        (
            "stepped element",
            stepped_numberings().into_iter().map(|(_, d)| d).collect(),
        ),
        (
            "square loop, four GW",
            vec![
                square([1, 2, 3, 4], None),
                square([1; 4], None),
                square([0; 4], None),
            ],
        ),
        (
            "square loop, GW + GR",
            vec![
                square([1; 4], Some(1)),
                square([1; 4], Some(0)),
                square([0; 4], Some(0)),
            ],
        ),
        (
            "delta loop",
            vec![delta([1, 2, 3]), delta([1; 3]), delta([0; 3])],
        ),
        (
            "folded dipole",
            vec![folded([1, 2, 3, 4]), folded([1; 4]), folded([0; 4])],
        ),
        (
            "octagon",
            vec![
                octagon(0.16, 2, 1, 1),
                octagon(0.16, 2, 0, 1),
                octagon(0.16, 2, 0, 0),
            ],
        ),
        (
            "delta loop on a ground",
            vec![
                delta_on_ground([1, 2, 3]),
                delta_on_ground([1; 3]),
                delta_on_ground([0; 3]),
            ],
        ),
        (
            "L bend",
            vec![bend(1, 2, "1 1"), bend(1, 1, "1 1"), bend(0, 0, "0 1")],
        ),
        (
            "straight split",
            vec![split(1, 2, "2 1"), split(1, 1, "1 11"), split(0, 0, "0 11")],
        ),
    ];
    for (name, decks) in families {
        let first = solve(&decks[0], HALLEN);
        for (i, deck) in decks.iter().enumerate().skip(1) {
            let r = solve(deck, HALLEN);
            assert!(
                dist(r.z, first.z) < 1e-6,
                "{name}, numbering {i}: {:?} vs {:?}\n{deck}",
                r.z,
                first.z
            );
            assert_eq!(
                warnings(&r.stderr),
                warnings(&first.stderr),
                "{name}, numbering {i}: the warnings differ\n{deck}"
            );
        }
    }
}

/// Two wires that cross at their middles on a conductor each are one unsupported
/// geometry whatever the cards' tags are, however the second wire came to be
/// (FND-343). `segment_intersection_error` skipped equal-tag pairs, so a second
/// card on the first's tag, a `GM` with tag increment 0 (a turnstile) and a `GR 0`
/// rotation were solved and silent, where the same crossing on two tags was refused.
///
/// There is no nec2c reference for the crossing itself: nec2c does not refuse it,
/// and its 116.43 + j32.590 for the asymmetric deck is 41 % in R from its own
/// answer (82.340 + j39.808) for the same conductors JOINED at the crossing —
/// two wire axes through one point with no junction are not a structure either
/// code models. The refusal is the behaviour; the anchor for the remedy it
/// implies is `a_crossing_made_a_junction_solves_against_nec2c`.
#[test]
fn crossing_wires_are_refused_whatever_their_tags() {
    let cross = |b: u32| {
        format!(
            "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGW {b} 21 -2.5 0 0.3 2.5 0 0.3 0.001\nGE 0\n\
             EX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
        )
    };
    let asym = |b: u32| {
        format!(
            "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGW {b} 21 -1.0 0 0.3 4.0 0 0.3 0.001\nGE 0\n\
             EX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
        )
    };
    let gm = |itgi: u32| {
        format!(
            "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGM {itgi} 1 0 90 0 0 0 0 1\nGE 0\n\
             EX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
        )
    };
    // A wire through the axis, copied by 120 degrees about z twice: three lines
    // crossing at the origin, none lying on another (a 90 degree step would put a
    // copy on the original, which is refused as an overlap instead).
    let gr = |itg: u32| {
        format!(
            "CE\nGW 1 21 -2.5 0 0.3 2.5 0 0.3 0.001\nGR {itg} 3\nGE 0\n\
             EX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
        )
    };
    let decks = [
        ("tags 1,2", cross(2)),
        ("tags 1,1", cross(1)),
        (
            "tags 0,0 (EX 0 11 absolute)",
            cross(0)
                .replace("EX 0 1 11", "EX 0 0 11")
                .replace("GW 1 21 0 0", "GW 0 21 0 0"),
        ),
        ("asymmetric, tags 1,2", asym(2)),
        ("asymmetric, tags 1,1", asym(1)),
        ("GM turnstile, ITGI 0 (tag kept)", gm(0)),
        ("GM turnstile, ITGI 1 (new tag)", gm(1)),
        ("GR 0 3 (tag kept)", gr(0)),
        ("GR 1 3 (new tags)", gr(1)),
    ];
    for solver in [HALLEN, MPIE] {
        for (name, deck) in &decks {
            let e = fnec(deck, solver).expect_err(&format!(
                "{name} {solver:?}: crossing wires must be refused\n{deck}"
            ));
            // The pair a refusal names may differ (a one-tag deck's segment
            // numbers are the card's, absolute); the refusal may not.
            assert!(
                e.contains("unsupported intersecting-wire geometry"),
                "{name} {solver:?}: refused, but not for the crossing: {e}"
            );
        }
    }
}

/// The remedy the refusal implies must work, so the fix does not refuse too much:
/// the asymmetric crossing joined at the crossing point (four cards, every wire
/// ending where it meets another) solves, on one tag or four, against nec2c 1.3.1's
/// 82.340 + j39.808 (29.9 MHz, 1 mm). Hallén is 0.7 % in R and 5.8 % of X off at
/// this 21-segment mesh (81.778 + j37.489), the MPIE 0.6 % and 1.7 %
/// (81.810 + j39.134).
#[test]
fn a_crossing_made_a_junction_solves_against_nec2c() {
    let nec2c = (82.340, 39.808);
    let joined = |tags: [u32; 4]| {
        format!(
            "CE\nGW {} 12 0 0 -2.5 0 0 0.3 0.001\nGW {} 9 0 0 0.3 0 0 2.5 0.001\n\
             GW {} 4 -1.0 0 0.3 0 0 0.3 0.001\nGW {} 17 0 0 0.3 4.0 0 0.3 0.001\nGE 0\n\
             EX 0 {} 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n",
            tags[0], tags[1], tags[2], tags[3], tags[0]
        )
    };
    let four = joined([1, 2, 3, 4]);
    let h = solve(&four, HALLEN);
    assert!(
        (h.z.0 - nec2c.0).abs() < 0.01 * nec2c.0 && (h.z.1 - nec2c.1).abs() < 0.075 * nec2c.1,
        "Hallén {:?} vs nec2c {nec2c:?}",
        h.z
    );
    let m = solve(&four, MPIE);
    assert!(
        (m.z.0 - nec2c.0).abs() < 0.01 * nec2c.0 && (m.z.1 - nec2c.1).abs() < 0.025 * nec2c.1,
        "MPIE {:?} vs nec2c {nec2c:?}",
        m.z
    );
    // On one tag the segment numbers are absolute (segment 11 of the first wire).
    let one = solve(&joined([1; 4]), HALLEN);
    assert!(
        dist(one.z, h.z) < 1e-6,
        "one tag {:?} vs four {:?}",
        one.z,
        h.z
    );
}

/// What must not become a refusal (FND-343's negative controls). Each of these is
/// solved today and must stay solved: a full circle on one tag and in two cards
/// meeting at their ends, a helix whose turns do not divide into whole segments
/// (segments of one generated wire, apart except at their shared ends), a `GM`
/// copy beside the wire, a `GR` copy off the axis, and a `GX` reflection in the
/// plane containing the wire (a coincident copy, which is the overlap refusal's
/// business and not the crossing's). A zero-pitch helix, the other overlapping
/// same-wire shape, never reaches the check: the parser refuses `GH` with HL = 0.
///
/// The Hallén solve refuses arcs and helices for their bends (a different, older
/// refusal), so the arc decks are solved on the MPIE and the straight ones on both.
#[test]
fn what_is_not_a_crossing_is_not_refused() {
    let tail = |seg: u32| format!("GE 0\nEX 0 1 {seg} 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n");
    // (name, deck, solved on Hallén too)
    let decks = [
        (
            "GA full circle, one tag",
            format!("CE\nGA 1 36 1.0 0 360 0.001\n{}", tail(18)),
            false,
        ),
        (
            "GA full circle, two cards on one tag, ends meeting",
            format!(
                "CE\nGA 1 18 1.0 0 180 0.001\nGA 1 18 1.0 180 360 0.001\n{}",
                tail(9)
            ),
            false,
        ),
        (
            "GH helix, 37 segments over 2 turns",
            format!("CE\nGH 1 37 0.5 1.0 0.3 0.3 0.3 0.3 0.001\n{}", tail(18)),
            false,
        ),
        (
            "GM copy beside the wire, one tag",
            format!(
                "CE\nGW 1 11 0 0 0.5 2.5 0 0.5 0.001\nGM 0 1 0 0 0 0 0.5 0 0\n{}",
                tail(6)
            ),
            true,
        ),
        (
            "GR copies of a wire off the axis, tag kept",
            format!("CE\nGW 1 11 1.0 0 0.5 2.5 0 0.5 0.001\nGR 0 4\n{}", tail(6)),
            true,
        ),
    ];
    for (name, deck, hallen_too) in &decks {
        let m = fnec(deck, MPIE);
        assert!(m.is_ok(), "{name} MPIE: {m:?}\n{deck}");
        let h = fnec(deck, HALLEN);
        if let Err(e) = &h {
            assert!(
                !e.contains("unsupported intersecting-wire geometry"),
                "{name} Hallén: refused as a crossing — the check is over-eager: {e}"
            );
        }
        if *hallen_too {
            assert!(h.is_ok(), "{name} Hallén: {h:?}\n{deck}");
        }
    }
    // A reflection in the plane containing the wire is a coincident copy: refused
    // as an overlap, as it is on two tags, and not as a crossing.
    let gx = format!("CE\nGW 1 11 0 0 0.5 2.5 0 0.5 0.001\nGX 0 010\n{}", tail(6));
    if let Err(e) = fnec(&gx, HALLEN) {
        assert!(
            !e.contains("intersecting-wire"),
            "GX in the wire's plane: {e}"
        );
    }
}
