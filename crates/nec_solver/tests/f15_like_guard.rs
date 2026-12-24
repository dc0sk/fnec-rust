// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The content guard of the Hallén gate's registrations can fail and can pass
//! (FND-504/505; PR 8 spec §8.4, PR 9 spec §7, §15.10): the registered bent antennas,
//! PR 9's reserved ones and their re-spellings panic, every deck the specs clear for a
//! linear run passes, and each tolerance has a deck on both sides of each edge.
//! Geometry and cards only: nothing here is solved.

use nec_solver::{build_geometry, ground_model_from_deck, GroundModel, Segment};

#[path = "support/f15_like.rs"]
mod f15_like;
use f15_like::{
    assert_not_f15_like, assert_not_family_like, assert_not_family_like_under, chains, family_of,
    reserved_family_of, FAMILIES,
};

#[path = "support/reserved_classes.rs"]
mod reserved_classes;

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

// --- PR 9's reserved families -------------------------------------------------

/// The reserved family a deck is like, by its short name, or `None`. `freq_hz` is the
/// deck's; the full guard must panic exactly when this names one.
fn reserved(deck: &str, freq_hz: f64) -> Option<String> {
    let parsed = nec_parser::parse(deck).expect("deck parses").deck;
    let segs = build_geometry(&parsed).expect("geometry builds");
    let ground = ground_model_from_deck(&parsed);
    let what = reserved_family_of(&parsed, &segs, &ground, freq_hz, &[]);
    let guard = || assert_not_family_like(&parsed, &segs, &ground, freq_hz);
    let panicked = std::panic::catch_unwind(guard).is_err();
    let bent = panics(&segs, freq_hz).is_some();
    assert_eq!(panicked, what.is_some() || bent, "{what:?}\n{deck}");
    what.map(|w| w.split(':').next().expect("a name").to_string())
}

/// Wires given by their ends in λ, `after` the geometry, at 14 MHz.
fn cards(wires: &[([f64; 3], [f64; 3])], n: usize, after: &str) -> String {
    let gws: Vec<String> = wires
        .iter()
        .enumerate()
        .map(|(i, (a, b))| {
            gw(
                i + 1,
                n,
                a.map(|x| x * LAMBDA),
                b.map(|x| x * LAMBDA),
                0.001,
            )
        })
        .collect();
    format!("CE\n{}\n{after}\nEN\n", gws.join("\n"))
}

fn named(wires: &[([f64; 3], [f64; 3])], n: usize, after: &str) -> Option<String> {
    reserved(&cards(wires, n, after), 14e6)
}

/// A wire of `len` λ centred at height `h` λ, sloped `deg` from level in the x–z plane.
fn sloped(len: f64, h: f64, deg: f64) -> ([f64; 3], [f64; 3]) {
    let (s, c) = deg.to_radians().sin_cos();
    let (x, z) = (0.5 * len * c, 0.5 * len * s);
    ([-x, 0.0, h - z], [x, 0.0, h + z])
}

/// A vertical wire of `len` λ centred on the origin.
fn upright(len: f64) -> ([f64; 3], [f64; 3]) {
    sloped(len, 0.0, 90.0)
}

/// Two wires `d` λ apart along x, the second turned `deg` about that axis.
fn pair(len: [f64; 2], d: f64, deg: f64) -> Vec<([f64; 3], [f64; 3])> {
    let (s, c) = deg.to_radians().sin_cos();
    let h = 0.5 * len[1];
    vec![upright(len[0]), ([d, -h * s, -h * c], [d, h * s, h * c])]
}

const PEC: &str = "GE 0\nGN 1\nEX 0 1 8 0 1 0";
const FINITE: &str = "GE 0\nGN 2 0 0 0 13 0.005\nEX 0 1 8 0 1 0";
const CONTACT: &str = "GE 1\nGN 1\nEX 0 1 1 0 1 0";
const FED: &str = "GE 0\nEX 0 1 8 0 1 0";

/// Every deck of the gate's reserved classes, as committed, is like its own family.
#[test]
fn every_reserved_gate_deck_panics() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/nec-cli/tests/data/hallen-gate");
    let rows: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("rows.json")).expect("rows.json"))
            .expect("json");
    let mut seen = std::collections::BTreeSet::new();
    for r in rows["rows"].as_array().expect("rows") {
        if reserved_classes::reserved_refusal(r["class"].as_str().expect("class")).is_none() {
            continue;
        }
        let text =
            std::fs::read_to_string(dir.join(r["deck"].as_str().expect("deck"))).expect("the deck");
        let family = r["family"].as_str().expect("family");
        let mhz = if family == "F17" { 29.9 } else { 14.0 };
        assert_eq!(
            reserved(&text, mhz * 1e6).as_deref(),
            Some(family),
            "{}",
            r["id"]
        );
        seen.insert(family.to_string());
    }
    for family in ["F11", "F12", "F13", "F14", "F16", "F17"] {
        assert!(seen.contains(family), "{family}: {seen:?}");
    }
}

/// The two explicit twins and the array family, which no gate deck spells yet or ever:
/// F12's image problem as route row R5's twin wrote it, F13's as two wires fed in
/// opposition (PR 9 spec §15.2), and DA-y, DA-n and DA-d (§15.10).
#[test]
fn the_explicit_twins_and_the_arrays_panic() {
    let h = 0.25;
    let doubled = "CE\nGW 1 22 0 0 -5.3534368 0 0 5.3534368 0.001\nGE 0\n\
                   EX 0 1 11 0 1 0\nEX 0 1 12 0 1 0\nEN\n";
    assert_eq!(reserved(doubled, 14e6).as_deref(), Some("F12"));
    // Written as two cards from the middle out, one of them backwards: the image's gap
    // has the opposite sign on its card and the same along the wire.
    let halves = "CE\nGW 1 11 0 0 0 0 0 5.3534368 0.001\nGW 2 11 0 0 0 0 0 -5.3534368 0.001\n\
                  GE 0\nEX 0 1 1 0 1 0\nEX 0 2 1 0 -1 0\nEN\n";
    assert_eq!(reserved(halves, 14e6).as_deref(), Some("F12"));
    let twin = |second: &str| {
        named(
            &[sloped(0.5, h, 0.0), sloped(0.5, -h, 0.0)],
            15,
            &format!("GE 0\nEX 0 1 8 0 1 0\n{second}"),
        )
    };
    assert_eq!(twin("EX 0 2 8 0 -1 0").as_deref(), Some("F13"));
    assert_eq!(
        twin("EX 0 2 8 0 1 0"),
        None,
        "fed alike it is another antenna"
    );
    assert_eq!(twin(""), None, "one of the two fed");
    // The second card backwards turns its gap round.
    let (a, b) = sloped(0.5, -h, 0.0);
    let back = |v: &str| {
        named(
            &[sloped(0.5, h, 0.0), (b, a)],
            15,
            &format!("GE 0\nEX 0 1 8 0 1 0\nEX 0 2 8 0 {v} 0"),
        )
    };
    assert_eq!(back("1").as_deref(), Some("F13"));
    assert_eq!(back("-1"), None);
    for (name, wires) in [
        ("DA-y", pair([0.5, 0.525], 0.15, 0.0)),
        ("DA-n", pair([0.5, 0.525], 0.15, 45.0)),
        ("DA-n", pair([0.5, 0.525], 0.15, -45.0)),
        ("DA-d", pair([0.5, 0.5], 0.25, 0.0)),
    ] {
        assert_eq!(named(&wires, 15, FED).as_deref(), Some(name));
        let other = FED.replace("EX 0 1", "EX 0 2");
        assert_eq!(
            named(&wires, 15, &other).as_deref(),
            Some(name),
            "fed there"
        );
        let swapped = [wires[1], wires[0]];
        assert_eq!(named(&swapped, 7, FED).as_deref(), Some(name), "swapped");
    }
}

/// The development antennas of PR 9 (spec §7, §15.10) and what the linear tests solve
/// today are not like a reserved family.
#[test]
fn the_development_antennas_and_single_dipoles_pass() {
    let pass = |what: &str, deck: &str, mhz: f64| {
        assert_eq!(reserved(deck, mhz * 1e6), None, "{what}");
    };
    pass(
        "DC-L",
        "CE\nGW 1 6 0 0 0 0 0 3.2120621 0.001\nGW 2 4 0 0 3.2120621 2.1413747 0 3.2120621 0.001\n\
         GE 1\nGN 1\nEX 0 1 1 0 1 0\nEN\n",
        14.0,
    );
    // Its hand-doubled free-space deck, route row R5's twin.
    pass(
        "DC-L doubled",
        "CE\nGW 1 4 2.1413747 0 -3.2120621 0 0 -3.2120621 0.001\n\
         GW 2 12 0 0 -3.2120621 0 0 3.2120621 0.001\n\
         GW 3 4 0 0 3.2120621 2.1413747 0 3.2120621 0.001\n\
         GE 0\nEX 0 2 6 0 1 0\nEX 0 2 7 0 1 0\nEN\n",
        14.0,
    );
    let (low, slope) = (
        "GW 1 15 -5.3534368 0 2.1413747 5.3534368 0 2.1413747 0.001",
        "GW 1 15 -4.6362123 0 3.7474058 4.6362123 0 9.1008426 0.001",
    );
    pass("DG-a", &format!("CE\n{low}\n{PEC}\nEN\n"), 14.0);
    pass("DG-s", &format!("CE\n{slope}\n{PEC}\nEN\n"), 14.0);
    pass("DG-f", &format!("CE\n{low}\n{FINITE}\nEN\n"), 14.0);
    pass(
        "DG-v",
        &format!(
            "CE\nGW 1 7 -3.7854515 0 2.6386726 0 0 6.4241241 0.001\n\
             GW 2 7 0 0 6.4241241 3.7854515 0 2.6386726 0.001\n{}\nEN\n",
            PEC.replace("EX 0 1 8", "EX 0 2 1")
        ),
        14.0,
    );
    pass(
        "DW-v",
        "CE\nGW 1 7 -3.7854515 0 2.6386726 0 0 6.4241241 0.001\n\
         GW 2 7 0 0 6.4241241 3.7854515 0 2.6386726 0.001\n\
         GE 0\nEX 1 1 1 0 60 20 0\nEN\n",
        14.0,
    );
    // The junction work's (PR 9g): nodes of three and four arms, none a T, two loops and a
    // wire of two radius runs. DJ-b and DJ-q are DJ-a and DJ-p fed elsewhere, which the
    // guard does not read.
    pass(
        "DJ-a",
        "CE\nGW 1 6 0 0 -5.3534368 0 0 0 0.001\n\
         GW 2 6 0 0 0 4.6362123 0 2.6767184 0.001\n\
         GW 3 6 0 0 0 -4.6362123 0 2.6767184 0.001\n\
         GE 0\n\
         EX 0 1 6 0 1 0\nEN\n",
        14.0,
    );
    pass(
        "DJ-p",
        "CE\nGW 1 6 0 0 -5.3534368 0 0 0 0.001\n\
         GW 2 6 0 0 0 5.0463716 0 1.7870139 0.001\n\
         GW 3 6 0 0 0 -2.5231858 4.3702860 1.7870139 0.001\n\
         GW 4 6 0 0 0 -2.5231858 -4.3702860 1.7870139 0.001\n\
         GE 0\n\
         EX 0 1 6 0 1 0\nEN\n",
        14.0,
    );
    pass(
        "DJ-n",
        "CE\nGW 1 6 0.8552454 0 -4.8503375 0 0 0 0.001\n\
         GW 2 6 0 0 0 4.1208140 1.4998536 3.0706052 0.001\n\
         GW 3 6 0 0 0 -4.9239990 1.7921891 2.4434569 0.001\n\
         GE 0\n\
         EX 0 1 4 0 1 0\nEN\n",
        14.0,
    );
    pass(
        "DQ-r",
        "CE\nGW 1 5 0 0 0 4.2827494 0 0 0.001\n\
         GW 2 8 4.2827494 0 0 4.2827494 0 6.8523990 0.001\n\
         GW 3 5 4.2827494 0 6.8523990 0 0 6.8523990 0.001\n\
         GW 4 8 0 0 6.8523990 0 0 0 0.001\n\
         GE 0\n\
         EX 0 1 3 0 1 0\nEN\n",
        14.0,
    );
    pass(
        "DQ",
        "CE\nGW 1 7 0 0 0 5.3534368 0 0 0.001\n\
         GW 2 7 5.3534368 0 0 5.3534368 0 5.3534368 0.001\n\
         GW 3 7 5.3534368 0 5.3534368 0 0 5.3534368 0.001\n\
         GW 4 7 0 0 5.3534368 0 0 0 0.001\n\
         GE 0\n\
         EX 0 1 4 0 1 0\nEN\n",
        14.0,
    );
    pass(
        "DS",
        "CE\nGW 1 7 0 0 -5.3534368 0 0 -1.7844789 0.001\n\
         GW 2 14 0 0 -1.7844789 0 0 5.3534368 0.002\n\
         GE 0\n\
         EX 0 2 4 0 1 0\nEN\n",
        14.0,
    );
    // DG-a's explicit two-conductor deck, route row R6's twin.
    pass(
        "DG-a's twin",
        &format!(
            "CE\n{low}\nGW 2 15 -5.3534368 0 -2.1413747 5.3534368 0 -2.1413747 0.001\n\
             GE 0\nEX 0 1 8 0 1 0\nEX 0 2 8 0 -1 0\nEN\n"
        ),
        14.0,
    );
    let r1 = "GW 1 21 0 0 -5.3534368 0 0 5.3534368 0.001";
    pass(
        "DW-a",
        &format!("CE\n{r1}\nGE 0\nEX 1 1 1 0 45 0 0\nEN\n"),
        14.0,
    );
    pass(
        "F1, one gap",
        &format!("CE\n{r1}\nGE 0\nEX 0 1 11 0 1 0\nEN\n"),
        14.0,
    );
    pass(
        "F10, a current",
        &format!("CE\n{r1}\nGE 0\nEX 4 1 11 0 1 0\nEN\n"),
        14.0,
    );
    pass(
        "DB-2",
        "CE\nGW 1 15 0 0 -5.3534368 0 0 5.3534368 0.001\n\
         GW 2 15 2.1413747 0 -4.9251619 2.1413747 0 4.9251619 0.001\n\
         GE 0\nEX 0 1 8 0 1 0\nEN\n",
        14.0,
    );
    pass(
        "DB-n",
        "CE\nGW 1 15 0 0 -5.3534368 0 0 5.3534368 0.001\n\
         GW 2 15 2.1413747 -3.4826154 -3.4826154 2.1413747 3.4826154 3.4826154 0.001\n\
         GE 0\nEX 0 1 8 0 1 0\nEN\n",
        14.0,
    );
    // The pairs the tree asks linear for, to see them refused (spec §15.10, §15.14).
    pass(
        "R3x",
        "CE\nGW 1 21 0 0 -5.3534368 0 0 5.3534368 0.001\n\
         GW 2 21 2 -5.3534368 0 2 5.3534368 0 0.001\nGE 0\nEX 0 1 11 0 1 0\nEN\n",
        14.0,
    );
    pass(
        "two equal wires 2 m apart",
        "CE\nGW 1 21 0 0 -5.3534368 0 0 5.3534368 0.001\n\
         GW 2 21 2 0 -5.3534368 2 0 5.3534368 0.001\nGE 0\nEX 0 1 11 0 1 0\nEN\n",
        14.0,
    );
}

/// The ground is the one the solve is given (PR 9 spec §18.R R1): F13's wire on a deck
/// without a `GN` card is a dipole in free space, F13 over a perfect ground built by hand
/// and F14 over a finite one; DG-a's wire, 0.10 λ up, passes over each. A deck whose own
/// card says perfect ground is refused whatever ground is handed over beside it, since
/// the session reads the card.
#[test]
fn a_ground_built_by_hand_is_the_ground_the_guard_sees() {
    let finite = GroundModel::SimpleFiniteGround {
        eps_r: 13.0,
        sigma: 0.005,
    };
    let refused = |height: f64, cards: &str, ground: &GroundModel| {
        let text = cards_of_one(height, cards);
        let parsed = nec_parser::parse(&text).expect("deck parses").deck;
        let segs = build_geometry(&parsed).expect("geometry builds");
        std::panic::catch_unwind(|| assert_not_family_like(&parsed, &segs, ground, 14e6))
            .err()
            .map(|e| *e.downcast::<String>().expect("a formatted panic"))
    };
    let names = |m: Option<String>, family: &str| {
        let m = m.unwrap_or_else(|| panic!("{family} passes the guard"));
        assert!(m.contains(&format!("family-like, {family}:")), "{m}");
    };
    let pec = GroundModel::PerfectConductor;
    names(refused(0.25, FED, &pec), "F13");
    names(refused(0.25, FED, &finite), "F14");
    assert_eq!(refused(0.25, FED, &GroundModel::FreeSpace), None);
    for ground in [&pec, &finite, &GroundModel::FreeSpace] {
        assert_eq!(refused(0.10, FED, ground), None, "DG-a's height");
    }
    names(refused(0.25, PEC, &GroundModel::FreeSpace), "F13");
    names(refused(0.25, FINITE, &GroundModel::FreeSpace), "F14");
}

/// F11 is one direction of a wave on DW-a's own wire, so the guard reads every direction
/// a solve is given (PR 9 spec §19 item 7, §19.R R3): each row of a sweep, in θ and in φ,
/// and a wave built in code beside a deck without one. An ε 1, σ 0 ground is none.
#[test]
fn every_direction_a_solve_is_given_is_asked() {
    let r1 = "GW 1 21 0 0 -5.3534368 0 0 5.3534368 0.001";
    let under = |ex: &str| reserved(&format!("CE\n{r1}\n{ex}\nEN\n"), 14e6);
    let sweep =
        |n: u32, from: f64, step: f64| under(&format!("GE 0\nEX 1 {n} 1 0 {from} 0 0 {step} 0"));
    // 45, 55, …, 135: the first and the last row pass alone, 75 to 105 do not.
    assert_eq!(sweep(10, 45.0, 10.0).as_deref(), Some("F11"));
    for (n, from) in [(1, 45.0), (1, 135.0), (3, 45.0), (3, 115.0), (4, 20.0)] {
        assert_eq!(sweep(n, from, 10.0), None, "{n} rows from {from}°");
    }
    // The second azimuth of a level wire along x: end-on, then broadside.
    let level = "GW 1 21 -5.3534368 0 0 5.3534368 0 0 0.001\nGE 0";
    let turned = |n: u32| {
        reserved(
            &format!("CE\n{level}\nEX 1 1 {n} 0 90 0 0 0 90\nEN\n"),
            14e6,
        )
    };
    assert_eq!(turned(1), None);
    assert_eq!(turned(2).as_deref(), Some("F11"));
    // A ground that is none, and one that reflects.
    for (gn, want) in [
        ("GN 2 0 0 0 1 0", Some("F11")),
        ("GN 2 0 0 0 1.2 0.0001", Some("F11")),
        ("GN 2 0 0 0 1.3 0", None),
        ("GN 2 0 0 0 1 0.001", None),
        ("GN 1", None),
    ] {
        let got = under(&format!(
            "GM 0 0 0 0 0 0 0 9 0\nGE 0\n{gn}\nEX 1 1 1 0 80 0 0"
        ));
        assert_eq!(got.as_deref(), want, "{gn}");
    }

    // A wave the deck does not carry.
    let parsed = nec_parser::parse(&format!("CE\n{r1}\nGE 0\nEN\n"))
        .expect("deck parses")
        .deck;
    let segs = build_geometry(&parsed).expect("geometry builds");
    let refused = |waves: &[[f64; 2]], ground: &GroundModel| {
        std::panic::catch_unwind(|| {
            assert_not_family_like_under(&parsed, &segs, ground, 14e6, waves);
        })
        .err()
        .map(|e| *e.downcast::<String>().expect("a formatted panic"))
    };
    let free = GroundModel::FreeSpace;
    let none = GroundModel::SimpleFiniteGround {
        eps_r: 1.0,
        sigma: 0.0,
    };
    for ground in [&free, &none] {
        assert_eq!(refused(&[[45.0, 0.0], [135.0, 0.0]], ground), None);
        // The second of the two waves of a twin.
        let m = refused(&[[45.0, 0.0], [100.0, 30.0]], ground).expect("refused");
        assert!(m.contains("family-like, F11:"), "{m}");
    }
    assert_eq!(refused(&[], &free), None);
}

/// A level half-wave wire at `height` λ with `after` behind its geometry.
fn cards_of_one(height: f64, after: &str) -> String {
    cards(&[sloped(0.5, height, 0.0)], 15, after)
}

/// What does not exempt a reserved antenna: a re-spelling, the feed, a load, a move
/// along the ground, a turn about the vertical, the radius, the mesh, a rescaling, a
/// wire beside it, a bend within 20°.
#[test]
fn a_respelled_reserved_antenna_panics() {
    let f13 = |gws: &str, after: &str, mhz: f64| {
        reserved(&format!("CE\n{gws}\n{after}\nEN\n"), mhz * 1e6)
    };
    let is = |got: Option<String>, want: &str| assert_eq!(got.as_deref(), Some(want));
    is(
        f13(
            "GW 1 9 3 7 5.35 3 -3.7 5.35 0.004",
            "GE 0\nGN 1\nEX 0 1 2 0 1 0\nLD 4 1 2 2 50 0",
            14.0,
        ),
        "F13",
    );
    is(
        f13(
            "GW 1 4 0 0 5.35 -5.35 0 5.35 0.001\nGW 2 6 0 0 5.35 5.35 0 5.35 0.001",
            "GE 0\nGN 1\nEX 4 1 1 0 1 0",
            14.0,
        ),
        "F13",
    );
    is(
        f13(
            "GW 1 9 0 0 2.675 5.35 0 2.675 0.001",
            "GE 0\nGN 1\nEX 0 1 5 0 1 0",
            28.0,
        ),
        "F13",
    );
    assert_eq!(
        f13(
            "GW 1 9 0 0 2.675 5.35 0 2.675 0.001",
            "GE 0\nGN 1\nEX 0 1 5 0 1 0",
            14.0
        ),
        None,
        "λ/4 at 14 MHz"
    );
    // The last GN decides, as the solver reads it.
    is(
        f13(
            "GW 1 9 0 0 5.35 10.7 0 5.35 0.001",
            "GE 0\nGN 1\nGN 0 0 0 0 13 0.005\nEX 0 1 5 0 1 0",
            14.0,
        ),
        "F14",
    );
    // Beside another wire.
    is(
        f13(
            "GW 1 9 0 0 5.35 10.7 0 5.35 0.001\nGW 2 5 0 30 9 1 30 9 0.001",
            "GE 0\nGN 1\nEX 0 1 5 0 1 0",
            14.0,
        ),
        "F13",
    );
    // An incidence sweep with one direction near broadside.
    let r1 = "GW 1 21 0 0 -5.3534368 0 0 5.3534368 0.001";
    is(f13(r1, "GE 0\nEX 1 4 1 0 0 0 0 30", 14.0), "F11");
    assert_eq!(
        f13(r1, "GE 0\nEX 1 3 1 0 0 0 0 30", 14.0),
        None,
        "0, 30, 60°"
    );
    // Two cards of one monopole, written tip first.
    is(
        f13(
            "GW 1 3 0 0 5.35 0 0 2 0.001\nGW 2 3 0 0 2 0 0 0 0.001",
            "GE 1\nGN 1\nEX 0 2 3 0 1 0",
            14.0,
        ),
        "F12",
    );
}

/// 25 % on every length, height and spacing: a deck on each side of each edge.
#[test]
fn the_reserved_lengths_have_two_edges() {
    let edges = |what: &str, name: &str, at: &dyn Fn(f64) -> Option<String>| {
        for (k, inside) in [(0.749, false), (0.751, true), (1.249, true), (1.251, false)] {
            let got = at(k);
            assert_eq!(
                got.as_deref() == Some(name),
                inside,
                "{what} × {k}: {got:?}"
            );
        }
    };
    let wave = "GE 0\nEX 1 1 1 0 90 0 0";
    edges("F11's length", "F11", &|k| {
        named(&[upright(0.5 * k)], 15, wave)
    });
    let mono = |l: f64| ([0.0; 3], [0.0, 0.0, l]);
    edges("F12's length", "F12", &|k| {
        named(&[mono(0.25 * k)], 7, CONTACT)
    });
    let gaps = "GE 0\nEX 0 1 7 0 1 0\nEX 0 1 8 0 1 0";
    edges("F12's image's length", "F12", &|k| {
        named(&[upright(0.5 * k)], 14, gaps)
    });
    for (name, over) in [("F13", PEC), ("F14", FINITE)] {
        edges("the length", name, &|k| {
            named(&[sloped(0.5 * k, 0.25, 0.0)], 15, over)
        });
        edges("the height", name, &|k| {
            named(&[sloped(0.5, 0.25 * k, 0.0)], 15, over)
        });
    }
    let twin = "GE 0\nEX 0 1 8 0 1 0\nEX 0 2 8 0 -1 0";
    edges("the twin's half-spacing", "F13", &|k| {
        named(
            &[sloped(0.5, 0.25 * k, 0.0), sloped(0.5, -0.25 * k, 0.0)],
            15,
            twin,
        )
    });
    edges("the twin's length", "F13", &|k| {
        named(
            &[sloped(0.5, 0.25, 0.0), sloped(0.5 * k, -0.25, 0.0)],
            15,
            twin,
        )
    });
    for (name, len, d, deg) in [
        ("DA-y", [0.5, 0.525], 0.15, 0.0),
        ("DA-n", [0.5, 0.525], 0.15, 45.0),
        ("DA-d", [0.5, 0.5], 0.25, 0.0),
    ] {
        // DA-y's and DA-d's spacings share an edge region: each names its own.
        edges("the spacing", name, &|k| {
            named(&pair(len, d * k, deg), 15, FED)
        });
        // The second wire, in either of the pair's two roles: from 0.75 of the shorter
        // to 1.25 of the longer.
        let longest = 1.25 * len[1];
        for (l, inside) in [
            (0.3745, false),
            (0.3755, true),
            (longest - 5e-4, true),
            (longest + 5e-4, false),
        ] {
            let got = named(&pair([len[0], l], d, deg), 15, FED);
            assert_eq!(got.as_deref() == Some(name), inside, "{name} × {l} λ");
        }
    }
    let tee = |a: f64, c: f64| {
        named(
            &[
                ([-0.25 * a, 0.0, 0.0], [0.0; 3]),
                ([0.0; 3], [0.25, 0.0, 0.0]),
                ([0.0; 3], [0.0, 0.0, 0.125 * c]),
            ],
            5,
            "GE 0\nEX 0 1 3 0 1 0",
        )
    };
    edges("F16's arm", "F16", &|k| tee(k, 1.0));
    edges("F16's stub", "F16", &|k| tee(1.0, k));
    let stepped = |outer: f64, inner: f64| {
        let (a, b) = (0.12467 * LAMBDA, 0.12467 * inner * LAMBDA);
        reserved(
            &format!(
                "CE\n{}\n{}\n{}\nGE 0\nEX 0 2 4 0 1 0\nEN\n",
                gw(1, 3, [0.0, -b - a * outer, 0.0], [0.0, -b, 0.0], 0.003),
                gw(2, 7, [0.0, -b, 0.0], [0.0, b, 0.0], 0.006),
                gw(3, 3, [0.0, b, 0.0], [0.0, b + a, 0.0], 0.003),
            ),
            14e6,
        )
    };
    edges("F17's outer run", "F17", &|k| stepped(k, 1.0));
    edges("F17's inner run", "F17", &|k| stepped(1.0, k));
}

/// 20° on every slope, incidence, turn and bend: a deck on each side of each edge.
#[test]
fn the_reserved_angles_have_edges() {
    let edge = |what: &str, name: &str, at: &dyn Fn(f64) -> Option<String>| {
        for (off, inside) in [(19.9, true), (-19.9, true), (20.1, false), (-20.1, false)] {
            let got = at(off);
            assert_eq!(
                got.as_deref() == Some(name),
                inside,
                "{what} {off}°: {got:?}"
            );
        }
    };
    edge("F11's incidence", "F11", &|a| {
        named(
            &[upright(0.5)],
            15,
            &format!("GE 0\nEX 1 1 1 0 {} 0 0", 90.0 + a),
        )
    });
    edge("F12 off vertical", "F12", &|a| {
        let (s, c) = a.to_radians().sin_cos();
        named(&[([0.0; 3], [0.25 * s, 0.0, 0.25 * c])], 7, CONTACT)
    });
    for (name, over) in [("F13", PEC), ("F14", FINITE)] {
        edge("the slope", name, &|a| {
            named(&[sloped(0.5, 0.25, a)], 15, over)
        });
    }
    let twin = "GE 0\nEX 0 1 8 0 1 0\nEX 0 2 8 0 -1 0";
    edge("the twin's slope", "F13", &|a| {
        named(&[sloped(0.5, 0.25, a), sloped(0.5, -0.25, -a)], 15, twin)
    });
    edge("the twin's turn", "F13", &|a| {
        let (s, c) = a.to_radians().sin_cos();
        let turned = ([-0.25 * c, -0.25 * s, -0.25], [0.25 * c, 0.25 * s, -0.25]);
        named(&[sloped(0.5, 0.25, 0.0), turned], 15, twin)
    });
    edge("DA-y's turn", "DA-y", &|a| {
        named(&pair([0.5, 0.525], 0.15, a), 15, FED)
    });
    edge("DA-n's turn", "DA-n", &|a| {
        named(&pair([0.5, 0.525], 0.15, 45.0 + a), 15, FED)
    });
    edge("DA-d's turn", "DA-d", &|a| {
        named(&pair([0.5, 0.5], 0.25, a), 15, FED)
    });
    // A conductor bent within 20° counts as straight; beyond, it is two sections.
    edge("a bend in F13's wire", "F13", &|a| {
        let (s, c) = a.to_radians().sin_cos();
        let node = [0.0, 0.0, 0.25];
        named(
            &[
                ([-0.25, 0.0, 0.25], node),
                (node, [0.25 * c, 0.25 * s, 0.25]),
            ],
            7,
            "GE 0\nGN 1\nEX 0 1 7 0 1 0",
        )
    });
    let tee = |a: f64, c: f64| {
        let ((sa, ca), (sc, cc)) = (a.to_radians().sin_cos(), c.to_radians().sin_cos());
        named(
            &[
                // The bent arm leaves the stub's plane, so one angle moves at a time.
                ([-0.25 * ca, 0.25 * sa, 0.0], [0.0; 3]),
                ([0.0; 3], [0.25, 0.0, 0.0]),
                ([0.0; 3], [0.125 * sc, 0.0, 0.125 * cc]),
            ],
            5,
            "GE 0\nEX 0 1 3 0 1 0",
        )
    };
    edge("F16's arms", "F16", &|a| tee(a, 0.0));
    edge("F16's stub", "F16", &|a| tee(0.0, a));
}

/// DG-a's image problem (route row R6's twin) is DA-d's wires at 0.20 λ fed in
/// opposition: cleared as the image of a cleared antenna. The exemption is narrow, a sum
/// within 25 % of one gap, and for DA-d alone.
#[test]
fn a_pair_fed_in_opposition_is_not_da_d() {
    let at = |d: f64, len: [f64; 2], v: &str| {
        named(
            &pair(len, d, 0.0),
            15,
            &format!("GE 0\nEX 0 1 8 0 1 0\nEX 0 2 8 0 {v}"),
        )
    };
    let half = [0.5, 0.5];
    assert_eq!(at(0.2, half, "-1 0"), None);
    assert_eq!(at(0.2, half, "-0.751 0"), None);
    assert_eq!(at(0.2, half, "-0.749 0").as_deref(), Some("DA-d"));
    assert_eq!(
        at(0.2, half, "0 -1").as_deref(),
        Some("DA-d"),
        "its own feed"
    );
    assert_eq!(at(0.2, half, "1 0").as_deref(), Some("DA-d"));
    assert_eq!(at(0.15, [0.5, 0.525], "-1 0").as_deref(), Some("DA-y"));
}

/// What each family needs beside its wires: a ground of its kind, a plane wave, two gaps
/// in phase, a contact, a radius step, nothing else in the air for a pair.
#[test]
fn what_a_reserved_family_needs_beside_its_wires() {
    let level = [sloped(0.5, 0.25, 0.0)];
    assert_eq!(named(&level, 15, FED), None, "no ground");
    assert_eq!(named(&level, 15, "GE 0\nGN -1\nEX 0 1 8 0 1 0"), None);
    let two = |v: &str| {
        named(
            &[upright(0.5)],
            14,
            &format!("GE 0\nEX 0 1 7 0 1 0\nEX 0 1 8 0 {v}"),
        )
    };
    assert_eq!(two("1 0").as_deref(), Some("F12"));
    assert_eq!(
        two("0.1 0.9").as_deref(),
        Some("F12"),
        "within 90° in phase"
    );
    assert_eq!(two("-1 0"), None, "in opposition");
    let same = "GE 0\nEX 0 1 7 0 1 0\nEX 0 1 7 0 1 0";
    assert_eq!(
        named(&[upright(0.5)], 14, same),
        None,
        "one gap named twice"
    );
    // A monopole held off the ground, and one standing on nothing.
    let raised = [([0.0, 0.0, 0.01], [0.0, 0.0, 0.26])];
    assert_eq!(named(&raised, 7, CONTACT), None);
    assert_eq!(named(&[([0.0; 3], [0.0, 0.0, 0.25])], 7, FED), None);
    // A third wire makes an array another topology; a loop beside a pair does too.
    let mut three = pair([0.5, 0.525], 0.15, 0.0);
    three.push(([3.0, 0.0, 0.0], [3.0, 0.0, 0.2]));
    assert_eq!(named(&three, 15, FED), None);
    let mut loops = pair([0.5, 0.525], 0.15, 0.0);
    let ring = [[3.0, 0.0, 0.0], [3.2, 0.0, 0.0], [3.2, 0.0, 0.2]];
    loops.extend([(ring[0], ring[1]), (ring[1], ring[2]), (ring[2], ring[0])]);
    assert_eq!(named(&loops, 15, FED), None);
    // Over a ground a pair is no longer P9A's.
    let over: Vec<_> = pair([0.5, 0.525], 0.15, 0.0)
        .into_iter()
        .map(|(a, b)| ([a[0], a[1], a[2] + 2.0], [b[0], b[1], b[2] + 2.0]))
        .collect();
    assert_eq!(named(&over, 15, PEC), None);
    // Three runs of one radius are one.
    let plain = "CE\nGW 1 10 0 -2.5 0 0 -1.25 0 0.003\nGW 2 21 0 -1.25 0 0 1.25 0 0.003\n\
                 GW 3 10 0 1.25 0 0 2.5 0 0.003\nGE 0\nEX 0 2 11 0 1 0\nEN\n";
    assert_eq!(reserved(plain, 29.9e6), None);
}
