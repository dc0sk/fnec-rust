// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The content guard of registration P8 can fail and can pass (FND-504/505; PR 8 spec
//! §8.4): the registered bent antennas and their re-spellings panic, every bent deck
//! the spec clears for a linear run passes, and each tolerance has a deck on both sides
//! of each edge. Geometry only: nothing here is solved.

use nec_solver::{build_geometry, Segment};

#[path = "support/f15_like.rs"]
mod f15_like;
use f15_like::{assert_not_f15_like, chains, family_of, FAMILIES};

const F_MHZ: f64 = 14.0;
/// λ at 14 MHz, metres.
const LAMBDA: f64 = 299.792_458 / F_MHZ;

fn segs_of(deck: &str) -> Vec<Segment> {
    let deck = nec_parser::parse(deck).expect("deck parses").deck;
    build_geometry(&deck).expect("geometry builds")
}

fn deck(gws: &[String]) -> Vec<Segment> {
    segs_of(&format!("CE\n{}\nGE 0\nEN\n", gws.join("\n")))
}

fn gw(tag: usize, n: usize, a: [f64; 3], b: [f64; 3], r: f64) -> String {
    format!(
        "GW {tag} {n} {:.12} {:.12} {:.12} {:.12} {:.12} {:.12} {r}",
        a[0], a[1], a[2], b[0], b[1], b[2]
    )
}

/// A planar chain in the x–z plane: sections in λ, turns in degrees (signed).
fn planar(sections: &[f64], turns: &[f64]) -> Vec<[f64; 3]> {
    let mut p = vec![[0.0; 3]];
    let mut dir = 0.0_f64;
    for (i, l) in sections.iter().enumerate() {
        if i > 0 {
            dir += turns[i - 1].to_radians();
        }
        let q = *p.last().expect("a point");
        let l = l * LAMBDA;
        p.push([q[0] + l * dir.sin(), 0.0, q[2] + l * dir.cos()]);
    }
    p
}

/// One `GW` per section, `n` segments each, forward.
fn chain(points: &[[f64; 3]], n: usize) -> Vec<Segment> {
    let gws: Vec<String> = points
        .windows(2)
        .enumerate()
        .map(|(i, w)| gw(i + 1, n, w[0], w[1], 0.001))
        .collect();
    deck(&gws)
}

fn panics(segs: &[Segment], freq_hz: f64) -> Option<String> {
    std::panic::catch_unwind(|| assert_not_f15_like(segs, freq_hz))
        .err()
        .map(|e| *e.downcast::<String>().expect("a formatted panic"))
}

fn flagged(segs: &[Segment]) -> bool {
    panics(segs, F_MHZ * 1e6).is_some()
}

/// The four families as the gate's base decks write them, and `SPLIT_V`, the V with a
/// 61.9° bend the solver's unit tests and the corpus hold.
#[test]
fn the_registered_antennas_and_split_v_panic() {
    let families = [
        (
            "F15V",
            "GW 1 11 -4.6362122 0 -2.6767184 0 0 0 0.001\n\
             GW 2 11 0 0 0 4.6362122 0 -2.6767184 0.001",
        ),
        (
            "F15L",
            "GW 1 6 0 0 0 21.413747 0 0 0.001\nGW 2 6 0 0 0 0 0 -21.413747 0.001",
        ),
        (
            "F15U",
            "GW 1 21 0 0 0 21.413747 0 0 0.001\nGW 2 20 0 0 0 0 0 21.413747 0.001\n\
             GW 3 20 21.413747 0 0 21.413747 0 21.413747 0.001",
        ),
        // F15Z's bends and lengths are F15U's: the guard names the first that fits.
        (
            "F15U",
            "GW 1 21 0 0 0 21.413747 0 0 0.001\nGW 2 20 0 0 0 0 0 21.413747 0.001\n\
             GW 3 20 21.413747 0 0 21.413747 0 -21.413747 0.001",
        ),
    ];
    for (name, gws) in families {
        let segs = segs_of(&format!("CE\n{gws}\nGE 0\nEN\n"));
        let m = panics(&segs, 14e6).unwrap_or_else(|| panic!("{name} passes the guard"));
        assert!(m.contains(&format!("{name}-like")), "{name}: {m}");
    }
    let split_v = segs_of("CE\nGW 1 21 0 0 3 -5 0 0 .001\nGW 2 21 0 0 3 5 0 0 .001\nGE\nEN\n");
    let m = panics(&split_v, 14.2e6).expect("SPLIT_V passes the guard");
    assert!(m.contains("F15V-like"), "{m}");
}

/// `bend_feed_adjacent.rs`' dipole, two halves of 2.64 m at 28.4 MHz, is F15V-like at
/// its 1 rad bend: 0.2501 λ arms and 57.3°. Spec §8.4's table reads it at 14.2 MHz, as
/// 0.125 λ arms, and clears it; by the spec's rule it is not cleared. That file solves
/// it in the pulse basis only.
#[test]
fn the_bent_dipole_of_fnd_270_panics_at_one_radian() {
    let bent = |theta: f64| {
        let tip = [2.64 * theta.sin(), 0.0, 2.64 * theta.cos()];
        deck(&[
            gw(1, 10, [0.0, 0.0, -2.64], [0.0; 3], 0.001),
            gw(2, 10, [0.0; 3], tip, 0.001),
        ])
    };
    let m = panics(&bent(1.0), 28.4e6).expect("the dipole at 1 rad passes the guard");
    assert!(m.contains("F15V-like"), "{m}");
    assert!(panics(&bent(2e-4), 28.4e6).is_none(), "a vanishing bend");
}

/// The bent decks the tree's other tests hold that are F15V-like, found by running this
/// rule over every deck the test suites build and every `.nec` file (2026-12-23), beside
/// `SPLIT_V` and FND-270's dipole above. All are solved in the pulse basis or by the
/// MPIE; none may be taken for a linear solve before P8's one run.
#[test]
fn the_other_bent_decks_of_the_tree_that_are_f15v_like_panic() {
    let v = |a: [f64; 3], apex: [f64; 3], b: [f64; 3]| {
        deck(&[gw(1, 11, a, apex, 0.001), gw(2, 11, apex, b, 0.001)])
    };
    for (whose, segs, freq_hz) in [
        (
            "current_source_junction, general_junction, planewave_junction",
            v([-4.46, 0.0, 2.42], [0.0, 0.0, 5.0], [4.46, 0.0, 2.42]),
            14.2e6,
        ),
        (
            "end_segment_source",
            v([-2.0, 0.0, 0.0], [0.0, 0.0, 1.5], [2.0, 0.0, 0.0]),
            29.98e6,
        ),
        (
            "mpie_loads",
            v([3.6, 0.0, 5.0], [0.0, 0.0, 8.0], [-3.6, 0.0, 5.0]),
            14.2e6,
        ),
    ] {
        let m = panics(&segs, freq_hz).unwrap_or_else(|| panic!("{whose} passes the guard"));
        assert!(m.contains("F15V-like"), "{whose}: {m}");
    }
}

/// What does not exempt a deck: F15V re-spelled, moved, mirrored, re-meshed, thicker,
/// rescaled with the frequency, bent the other way, and beside another wire.
#[test]
fn a_respelled_f15v_panics() {
    let p = planar(&[0.25, 0.25], &[60.0]);
    let mid = |a: [f64; 3], b: [f64; 3]| [0, 1, 2].map(|i| 0.5 * (a[i] + b[i]));
    let (a, m, b) = (p[0], mid(p[1], p[2]), p[2]);
    let r = 0.001;
    assert!(flagged(&chain(&p, 11)));
    // Three cards out of order, one reversed; the split is not a bend.
    assert!(flagged(&deck(&[
        gw(1, 5, m, b, r),
        gw(2, 11, p[1], a, r),
        gw(3, 6, p[1], m, r)
    ])));
    assert!(flagged(&chain(&planar(&[0.25, 0.25], &[-60.0]), 3)));
    let moved: Vec<[f64; 3]> = p.iter().map(|q| [q[2] + 3.0, q[0] - 7.0, q[1]]).collect();
    assert!(flagged(&chain(&moved, 33)));
    assert!(flagged(&deck(&[
        gw(1, 11, p[0], p[1], 0.005),
        gw(2, 11, p[1], p[2], 0.005)
    ])));
    let half: Vec<[f64; 3]> = p.iter().map(|q| q.map(|x| 0.5 * x)).collect();
    assert!(panics(&chain(&half, 11), 28e6).is_some());
    assert!(
        panics(&chain(&half, 11), 14e6).is_none(),
        "λ/8 arms at 14 MHz"
    );
    assert!(flagged(&deck(&[
        gw(1, 21, [9.0, 9.0, 0.0], [9.0, 9.0, 10.0], r),
        gw(2, 11, p[0], p[1], r),
        gw(3, 11, p[1], p[2], r)
    ])));
}

/// Every family reads the same from either end, which is why a chain is compared once.
#[test]
fn the_families_are_symmetric() {
    for (name, sections, bends) in FAMILIES {
        assert!(sections.iter().eq(sections.iter().rev()), "{name}");
        assert!(bends.iter().eq(bends.iter().rev()), "{name}");
        assert_eq!(sections.len(), bends.len() + 1, "{name}");
    }
}

/// Every bent deck the spec clears for a linear run before the one run (§8.4's table,
/// rows 2 to 6 and 9).
#[test]
fn every_deck_the_spec_clears_passes() {
    let h = 5.3534368_f64;
    let d = 2.0 * h / 21.0;
    let z = |p: f64| [0.0, 0.0, p];
    let pass = |what: &str, segs: Vec<Segment>, freq_hz: f64| {
        if let Some(m) = panics(&segs, freq_hz) {
            panic!("{what}: {m}");
        }
    };
    let hz = 14e6;
    // R3 and R3o: R1's straight wire in three cards.
    let c = d / 2.0;
    let r = 0.001;
    pass(
        "R3",
        deck(&[
            gw(1, 10, z(-c), z(-h), r),
            gw(2, 1, z(-c), z(c), r),
            gw(3, 10, z(c), z(h), r),
        ]),
        hz,
    );
    pass(
        "R3o",
        deck(&[
            gw(1, 10, z(c), z(h), r),
            gw(2, 10, z(-h), z(-c), r),
            gw(3, 1, z(-c), z(c), r),
        ]),
        hz,
    );
    // R3b and R3e at 35°, and the nudge series to 0.1 rad; 0.3 rad is the most it may
    // ever be extended to. Forward and reversed, both signs.
    let node = -h + 14.0 * d;
    let bent = |theta: f64, reversed: bool| {
        let tip = [7.0 * d * theta.sin(), 0.0, node + 7.0 * d * theta.cos()];
        let upper = if reversed {
            gw(2, 7, tip, z(node), r)
        } else {
            gw(2, 7, z(node), tip, r)
        };
        deck(&[gw(1, 14, z(-h), z(node), r), upper])
    };
    // DR, the development family PR 8b is held to, at both meshes: R3b's shape. Neither
    // the feed nor the mesh counts.
    for m in [1, 3] {
        let (from, node, tip) = (
            [0.0, 0.0, -5.3534368],
            [0.0, 0.0, 1.7844789],
            [2.0470701, 0.0, 4.7079981],
        );
        let dr = deck(&[gw(1, 14 * m, from, node, r), gw(2, 7 * m, node, tip, r)]);
        pass("DR", dr, hz);
    }
    for reversed in [false, true] {
        pass("R3b", bent(35.0_f64.to_radians(), reversed), hz);
        for theta in [
            0.0, 1e-7, 5e-7, 9e-7, 1.1e-6, 2e-6, 1e-5, 4e-5, 5e-5, 1e-4, 3e-4, 1e-3, 3e-3, 1e-2,
            3e-2, 0.1, 0.3,
        ] {
            pass("the nudge series", bent(theta, reversed), hz);
            pass("the nudge series", bent(-theta, reversed), hz);
        }
    }
    // R3x: R1 and a perpendicular wire 2 m away.
    pass(
        "R3x",
        deck(&[
            gw(1, 21, z(-h), z(h), r),
            gw(2, 21, [2.0, -h, 0.0], [2.0, h, 0.0], r),
        ]),
        hz,
    );
    // The identity deck: 0.21, 0.33, 0.17 λ, bends 50° and 125°, the second out of
    // plane, the middle card reversed.
    let (s50, c50) = 50.0_f64.to_radians().sin_cos();
    let (s125, c125) = 125.0_f64.to_radians().sin_cos();
    let step = |p: [f64; 3], l: f64, t: [f64; 3]| [0, 1, 2].map(|i| p[i] + l * LAMBDA * t[i]);
    let t2 = [s50, 0.0, c50];
    let t3 = [c125 * t2[0], s125, c125 * t2[2]];
    let p1 = z(0.21 * LAMBDA);
    let p2 = step(p1, 0.33, t2);
    let p3 = step(p2, 0.17, t3);
    let identity = deck(&[
        gw(1, 9, z(0.0), p1, 0.002),
        gw(2, 14, p2, p1, 0.002),
        gw(3, 7, p2, p3, 0.002),
    ]);
    let got = &chains(&identity, hz)[0];
    let close = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
    assert!(close(&got.sections, &[0.21, 0.33, 0.17]), "{got:?}");
    assert!(close(&got.bends_deg, &[50.0, 125.0]), "{got:?}");
    pass("the identity deck", identity, hz);
    // DL, both feeds: the rule does not count the feed.
    pass("DL", chain(&planar(&[0.42, 0.28], &[35.0]), 21), hz);
    // The corpus deck with a one-segment section, which the linear basis refuses.
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../corpus/u-one-segment-negative-r-freesp.nec"
    );
    let text = std::fs::read_to_string(path).expect("the corpus deck");
    let mhz = text
        .lines()
        .find(|l| l.starts_with("FR"))
        .and_then(|l| l.split_whitespace().nth(5))
        .and_then(|f| f.parse::<f64>().ok())
        .expect("its frequency");
    pass("u-one-segment", segs_of(&text), mhz * 1e6);
}

/// The bend's tolerance, 20° either side of the family's.
#[test]
fn the_bend_tolerance_has_two_edges() {
    let v = |bend: f64| flagged(&chain(&planar(&[0.25, 0.25], &[bend]), 11));
    assert!(v(60.0 - 19.9), "40.1° is F15V-like");
    assert!(!v(60.0 - 20.1), "39.9° is not");
    assert!(v(60.0 + 19.9), "79.9° is F15V-like");
    assert!(!v(60.0 + 20.1), "80.1° is not");
    // Every bend must be within it: one of two outside clears a U.
    let u = |b: f64| flagged(&chain(&planar(&[1.0, 1.0, 1.0], &[90.0, b]), 11));
    assert!(u(-109.9) && !u(-110.1), "the second bend of three sections");
}

/// The length's tolerance, 25 % of the family's either side, on each section.
#[test]
fn the_length_tolerance_has_two_edges() {
    let v = |a: f64, b: f64| flagged(&chain(&planar(&[a * 0.25, b * 0.25], &[60.0]), 11));
    assert!(v(0.751, 1.0), "0.751 of the arm is F15V-like");
    assert!(!v(0.749, 1.0), "0.749 is not");
    assert!(v(1.249, 1.0), "1.249 of the arm is F15V-like");
    assert!(!v(1.251, 1.0), "1.251 is not");
    assert!(v(1.0, 0.751) && !v(1.0, 0.749), "the other section, short");
    assert!(v(1.0, 1.249) && !v(1.0, 1.251), "the other section, long");
}

/// The number of straight sections must match, and a junction or a loop is no path.
#[test]
fn the_section_count_must_match_and_only_a_path_counts() {
    // F15V with a third section: three sections, no family with these lengths.
    assert!(!flagged(&chain(
        &planar(&[0.25, 0.25, 0.25], &[60.0, 60.0]),
        11
    )));
    let p = planar(&[0.25, 0.25], &[60.0]);
    let tee = deck(&[
        gw(1, 11, p[0], p[1], 0.001),
        gw(2, 11, p[1], p[2], 0.001),
        gw(3, 11, p[1], [0.0, 5.0, p[1][2]], 0.001),
    ]);
    assert!(chains(&tee, 14e6).is_empty(), "a T is no conductor path");
    let looped = deck(&[
        gw(1, 5, [0.0; 3], [5.0, 0.0, 0.0], 0.001),
        gw(2, 5, [5.0, 0.0, 0.0], [0.0, 5.0, 0.0], 0.001),
        gw(3, 5, [0.0, 5.0, 0.0], [0.0; 3], 0.001),
    ]);
    assert!(chains(&looped, 14e6).is_empty(), "a loop has no free end");
    // One straight wire: one section, no family.
    let straight = chain(&planar(&[0.5], &[]), 21);
    let c = chains(&straight, 14e6);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].sections.len(), 1);
    assert_eq!(family_of(&c[0]), None);
}
