// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! T1 of FND-515: where a finely curved conductor is cut into sections, what each
//! section's frame meets, and which sources act on it, on random chains. The rule is
//! written out here from its definition, by angles from cross products, and shares
//! nothing with [`straight_runs`] and [`section_tangent`]. Nothing here is solved; what
//! the rule is worth in ohms is `tests/finely_curved_wire.rs`. The linear basis's half is
//! in `hallen_linear_path_tests.rs`, the section graph's in `section_graph.rs`, both on
//! [`random_chain`].

use super::*;

/// The straightness tolerance, rad: cos = 1 − 1e-9.
pub(crate) const TOL_RAD: f64 = 4.472_136e-5;
/// How far a turn measured here may be from the product's by rounding, rad.
const SLACK_RAD: f64 = 1e-10;
pub(crate) const F_HZ: f64 = 14e6;

type V = [f64; 3];

fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: V) -> f64 {
    a.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// The angle between two unit vectors, exact for the smallest too.
pub(crate) fn angle(a: V, b: V) -> f64 {
    let c: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    norm(cross(a, b)).atan2(c)
}

/// How far `p` lies off the line through `on` along the unit vector `along`, metres.
pub(crate) fn off_line(p: V, on: V, along: V) -> f64 {
    norm(cross([0, 1, 2].map(|i| p[i] - on[i]), along))
}

/// A fixed generator of numbers in 0..1.
pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    pub(crate) fn unit(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// `t` turned by `by` rad about a random axis square to it.
fn turned_by(t: V, by: f64, rng: &mut Rng) -> V {
    let any = [rng.unit() - 0.5, rng.unit() - 0.5, rng.unit() - 0.5];
    let side = cross(t, any);
    let n = norm(side);
    let q = [0, 1, 2].map(|i| t[i] * by.cos() + side[i] / n * by.sin());
    let n = norm(q);
    q.map(|x| x / n)
}

/// The headings of `cards` pieces of a curve: turns up to `most` of the tolerance, a real
/// bend at about one join in ten, never two in a row.
pub(crate) fn random_headings(cards: usize, most: f64, rng: &mut Rng) -> Vec<V> {
    let mut t = vec![[0.6, 0.0, 0.8]];
    let mut since_bend = 0;
    for i in 1..cards {
        since_bend += 1;
        let by = if since_bend >= 2 && i + 2 < cards && rng.unit() < 0.1 {
            since_bend = 0;
            0.2 + rng.unit()
        } else {
            most * TOL_RAD * rng.unit().sqrt()
        };
        t.push(turned_by(t[i - 1], by, rng));
    }
    t
}

/// The cards of a chain with those headings from `from`, one to three segments each of
/// random length, one on each side of a real bend (the piece rule 2 may join), some
/// written backwards; tags count from `tag`.
pub(crate) fn random_cards(headings: &[V], from: V, tag: usize, rng: &mut Rng) -> Vec<String> {
    let mut at = from;
    headings
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let near = &headings[i.saturating_sub(1)..(i + 2).min(headings.len())];
            let bend = near.iter().any(|q| angle(*t, *q) > 0.1);
            let n = if bend {
                1
            } else {
                1 + (3.0 * rng.unit()) as usize
            };
            let len = n as f64 * (0.05 + 0.1 * rng.unit());
            let to = [0, 1, 2].map(|q| at[q] + len * t[q]);
            let (a, b) = if rng.unit() < 0.3 { (to, at) } else { (at, to) };
            at = to;
            format!(
                "GW {} {n} {:.15} {:.15} {:.15} {:.15} {:.15} {:.15} 0.001\n",
                tag + i,
                a[0],
                a[1],
                a[2],
                b[0],
                b[1],
                b[2]
            )
        })
        .collect()
}

pub(crate) fn segments(gws: &str) -> Vec<Segment> {
    let text = format!("CE\n{gws}GE 0\nEN\n");
    let deck = nec_parser::parse(&text).expect("parses").deck;
    crate::build_geometry(&deck).expect("geometry")
}

/// The headings of one finely curved, bent conductor of `cards` + 39 pieces. No join but
/// the real bends turns by the tolerance, so every section has two pieces.
fn curve_headings(cards: usize, rng: &mut Rng) -> Vec<V> {
    let mut headings = random_headings(cards, 0.99, rng);
    // Rule 4's case, three times: between two bends a straight run, and at each end of it
    // two turns to one side that add up. The last piece alone would be cut off; it joins
    // the run, and lies further off the run's frame than the tolerance. Both ends, since
    // the walk may start at either end of the chain.
    for _ in 0..3 {
        let run = turned_by(headings[headings.len() - 1], 0.5, rng);
        let axis = cross(run, turned_by(run, 1.0, rng));
        let side = cross(axis, run).map(|x| x / norm(axis));
        for turns in [1.94, 0.97, 0., 0., 0., 0., 0., 0., 0., 0., 0.97, 1.94] {
            let (s, c) = (turns * TOL_RAD).sin_cos();
            headings.push([0, 1, 2].map(|i| run[i] * c + side[i] * s));
        }
    }
    let tail = turned_by(headings[headings.len() - 1], 0.5, rng);
    headings.extend([tail; 3]);
    headings
}

/// The segments of `cards`, written in a scrambled order.
fn scrambled(mut cards: Vec<String>, rng: &mut Rng) -> Vec<Segment> {
    for i in (1..cards.len()).rev() {
        cards.swap(i, (rng.unit() * (i + 1) as f64) as usize);
    }
    segments(&cards.concat())
}

/// One such conductor of 79 cards.
pub(crate) fn random_chain(seed: u64) -> Vec<Segment> {
    let mut rng = Rng(seed);
    let headings = curve_headings(40, &mut rng);
    let cards = random_cards(&headings, [0.0; 3], 1, &mut rng);
    scrambled(cards, &mut rng)
}

/// Three of them, of 49 cards each, from one junction 50 m up.
pub(crate) fn random_star(seed: u64) -> Vec<Segment> {
    let mut rng = Rng(seed);
    let mut cards = Vec::new();
    for arm in 0..3 {
        let mut headings = curve_headings(10, &mut rng);
        // The arms leave the junction 2 rad apart, about y.
        let (s, c) = (2.0 * arm as f64).sin_cos();
        for h in &mut headings {
            *h = [c * h[0] + s * h[2], h[1], c * h[2] - s * h[0]];
        }
        cards.extend(random_cards(
            &headings,
            [0.0, 0.0, 50.0],
            1 + 100 * arm,
            &mut rng,
        ));
    }
    scrambled(cards, &mut rng)
}

/// What a set of cuts was seen to hold, summed over chains: a clause that met no case
/// says nothing.
#[derive(Default, Debug)]
pub(crate) struct Seen {
    pub(crate) bends: usize,
    pub(crate) anchored: usize,
    pub(crate) joined: usize,
    pub(crate) single: usize,
}

/// The turn the linear basis cuts at where two pieces stay on either side (FND-514), rad.
const SLIGHT_RAD: f64 = 4.472_136e-6;

/// Rules 1 and 2 on the cuts `starts` of pieces with the walk directions `t`, for `basis`.
pub(crate) fn check_cuts(t: &[V], starts: &[usize], basis: HallenBasis, seen: &mut Seen) {
    let n = t.len();
    assert_eq!((starts[0], starts[starts.len() - 1]), (0, n));
    let bend = |i: usize| i == 0 || i == n || angle(t[i - 1], t[i]) > TOL_RAD;
    // No bend is without a cut.
    for i in (1..n).filter(|&i| bend(i)) {
        assert!(starts.contains(&i), "the bend at piece {i}: {starts:?}");
    }
    for w in starts.windows(2) {
        let (a, b) = (w[0], w[1]);
        assert!(a < b, "{starts:?}");
        // A cut that is no bend is where the first tangent says, and nowhere else.
        if b < n {
            if bend(b) {
                seen.bends += 1;
            } else {
                seen.anchored += 1;
                let least = match basis {
                    HallenBasis::Pulse => TOL_RAD,
                    HallenBasis::Linear => SLIGHT_RAD,
                };
                let turn = match basis {
                    HallenBasis::Pulse => angle(t[a], t[b]),
                    HallenBasis::Linear => angle(t[a], t[b]).max(angle(t[b - 1], t[b])),
                };
                assert!(turn > least - SLACK_RAD, "a needless cut at {b}");
            }
        }
        // Rule 2: one piece alone only between two bends (or ends).
        if b - a == 1 {
            seen.single += 1;
            assert!(bend(a) && bend(b), "piece {a} alone: {starts:?}");
        }
        for i in a..b {
            let off = angle(t[a], t[i]);
            if i == b - 1 && bend(b) && off > TOL_RAD + SLACK_RAD {
                // The joined last piece: within the tolerance of the one before it.
                seen.joined += 1;
                assert!(off <= 2.0 * TOL_RAD + SLACK_RAD, "piece {i}: {off:e} rad");
            } else {
                assert!(
                    off <= TOL_RAD + SLACK_RAD,
                    "piece {i} of the section from {a}: {off:e} rad"
                );
            }
        }
    }
}

/// The walk directions of a path's pieces.
pub(crate) fn walk(segs: &[Segment], p: &ConductorPath) -> Vec<V> {
    p.segs
        .iter()
        .zip(&p.signs)
        .map(|(&m, s)| segs[m].direction.map(|x| x * s))
        .collect()
}

/// Rules 1 and 2 as the function states them, single pieces between two bends included.
#[test]
fn t1_the_cuts_are_the_first_tangents_and_the_bends() {
    let mut seen = Seen::default();
    for seed in 0..200 {
        let mut rng = Rng(seed);
        let mut t = random_headings(80, 1.1, &mut rng);
        // A single piece between two bends, which the generator does not make.
        let extra = turned_by(t[79], 0.7, &mut rng);
        t.push(extra);
        t.push(turned_by(extra, 0.7, &mut rng));
        t.push(t[81]);
        check_cuts(
            &t,
            &straight_runs(t.len(), |i| t[i], HallenBasis::Pulse),
            HallenBasis::Pulse,
            &mut seen,
        );
    }
    println!("{seen:?}");
    assert!(seen.bends > 200 && seen.anchored > 200 && seen.joined > 20);
    assert!(seen.single >= 200, "{seen:?}");
    assert_eq!(
        straight_runs(1, |_| [0.0, 0.0, 1.0], HallenBasis::Pulse),
        [0, 1]
    );
}

/// The path route in the pulse basis: its cuts, both nodes of every section on its
/// frame's line, and no section's own piece among the sources of its transverse term, at
/// its rows or at its far node. Its own ground image stays a source.
#[test]
fn t1_a_curved_paths_sections_meet_their_nodes_and_leave_themselves_out() {
    let k = 2.0 * std::f64::consts::PI * F_HZ / crate::constants::C0;
    let mut seen = Seen::default();
    let (mut turned_frames, mut kept_frames, mut own_off_frame) = (0, 0, 0);
    let (mut at_rows, mut at_nodes) = (0, 0);
    for seed in 0..5 {
        let segs = random_chain(seed);
        let paths = build_conductor_paths(&segs).expect("an open chain");
        let [p] = &paths[..] else {
            panic!("{} paths", paths.len())
        };
        let (t, starts) = (walk(&segs, p), section_starts(&segs, p, HallenBasis::Pulse));
        check_cuts(&t, &starts, HallenBasis::Pulse, &mut seen);
        let node = |i: usize, side: f64| {
            let sg = &segs[p.segs[i]];
            if side * p.signs[i] > 0.0 {
                sg.end
            } else {
                sg.start
            }
        };
        for x in 0..starts.len() - 1 {
            let (first, last) = (starts[x], starts[x + 1] - 1);
            let (a, b) = (node(first, -1.0), node(last, 1.0));
            let (_, pt, tan) = section_ref(&segs, p, &starts, x);
            for q in [a, b] {
                let off = off_line(q, pt, tan);
                assert!(
                    off <= 1e-4 * 0.001,
                    "seed {seed} section {x}: {off:e} m off"
                );
            }
            if off_line(b, a, t[first]) <= 1e-4 * 0.001 {
                kept_frames += 1;
                assert_eq!(tan, t[first], "a straight section's frame, to the bit");
            } else {
                turned_frames += 1;
            }
            own_off_frame += (first..=last)
                .filter(|&i| angle(tan, t[i]) > TOL_RAD + SLACK_RAD)
                .count();
        }
        let gaps = NodeGaps::new(&segs, Vec::new(), &[]);
        let layout = |ground: &crate::GroundModel| {
            let sources = corner_sources(&segs, ground, F_HZ);
            section_layout(&segs, &paths, k, &sources, &gaps, 0).expect("sections fit")
        };
        let (group, free) = layout(&crate::GroundModel::FreeSpace);
        for &(r, c, _) in &free.corner {
            assert_ne!(
                group[r], group[c],
                "seed {seed}: piece {c} acts on its own row {r}"
            );
        }
        at_rows += free.corner.len();
        for row in &free.rows {
            for &(c, _) in &row.phi_currents {
                assert_ne!(
                    group[c], row.group_a,
                    "seed {seed}: piece {c} at its far node"
                );
            }
            at_nodes += row.phi_currents.len();
        }
        if seed == 0 {
            let (group, pec) = layout(&crate::GroundModel::PerfectConductor);
            assert!(pec.corner.iter().any(|&(r, c, _)| group[r] == group[c]));
        }
    }
    println!("{seen:?}, frames turned {turned_frames}, kept {kept_frames}, own pieces off their frame {own_off_frame}");
    assert!(seen.bends > 20 && seen.anchored > 20 && seen.joined >= 15);
    assert!(turned_frames > 20 && kept_frames >= 5 && own_off_frame >= 15);
    assert!(at_rows > 10_000 && at_nodes > 1_000);
}

/// FND-514: where the linear basis cuts at a slight turn and where it does not, piece by
/// piece. Each number is a piece's heading in units of 1e-5 rad (the slight tolerance is
/// 0.45, a bend 4.5); the pulse basis cuts none of them but at the bends.
#[test]
fn slight_turns_cut_the_linear_basis_where_two_pieces_stay_on_either_side() {
    let runs = |h: &[f64], basis| {
        let t = |i: usize| {
            let (s, c) = (1e-5 * h[i]).sin_cos();
            [s, 0.0, c]
        };
        straight_runs(h.len(), t, basis)
    };
    let linear = |h: &[f64]| runs(h, HallenBasis::Linear);
    // Two pieces before it and two from it on.
    assert_eq!(linear(&[0.0, 0.0, 2.0, 2.0]), [0, 2, 4]);
    // Under the slight tolerance it is straight.
    assert_eq!(linear(&[0.0, 0.0, 0.3, 0.3]), [0, 4]);
    // One piece before it: judged again at the next, against the first.
    assert_eq!(linear(&[0.0, 2.0, 2.0, 2.0]), [0, 2, 4]);
    assert_eq!(linear(&[0.0, 2.0, 0.0, 0.0, 0.0, 0.0]), [0, 2, 6]);
    // One piece left after it, before the end and before a bend.
    assert_eq!(linear(&[0.0, 0.0, 0.0, 2.0]), [0, 4]);
    assert_eq!(linear(&[0.0, 0.0, 0.0, 2.0, 900.0, 900.0]), [0, 4, 6]);
    // One piece a card, each turned: every second piece.
    assert_eq!(linear(&[0.0, 2.0, 4.0, 6.0, 8.0, 10.0]), [0, 2, 4, 6]);
    // A single piece between two bends stays one.
    assert_eq!(linear(&[0.0, 0.0, 900.0, 0.0, 0.0]), [0, 2, 3, 5]);
    for h in [
        &[0.0, 0.0, 2.0, 2.0][..],
        &[0.0, 2.0, 2.0, 2.0],
        &[0.0, 0.0, 0.0, 2.0],
    ] {
        assert_eq!(runs(h, HallenBasis::Pulse), [0, 4]);
    }
}

/// A slight cut never leaves a piece alone, on random headings of slight turns and bends:
/// the linear basis refuses a wire with such a section, or cuts it finer.
#[test]
fn slight_cuts_leave_no_piece_alone() {
    let mut slight = 0;
    for seed in 0..200 {
        let mut rng = Rng(seed);
        let mut t = vec![[0.0, 0.0, 1.0]];
        for i in 1..80 {
            let turn = match (seed as usize + i * i) % 11 {
                0 => 0.3,
                1..=3 => 0.0,
                _ => 3e-5,
            };
            t.push(turned_by(t[i - 1], turn, &mut rng));
        }
        let (pulse, linear) = (
            straight_runs(80, |i| t[i], HallenBasis::Pulse),
            straight_runs(80, |i| t[i], HallenBasis::Linear),
        );
        slight += linear.len().saturating_sub(pulse.len());
        for w in linear.windows(2).filter(|w| w[1] - w[0] == 1) {
            let bend = |i: usize| i == 0 || i == 80 || turned(t[i - 1], t[i]);
            assert!(
                bend(w[0]) && bend(w[1]),
                "seed {seed}: piece {} alone",
                w[0]
            );
        }
    }
    assert!(slight > 1000, "{slight} slight cuts");
}

/// A straight skew wire of 400 cards of two pieces, its coordinates rounded to 7 decimals,
/// stays in few sections: each costs passes over the sources, and at a tolerance of
/// 1.4e-6 rad this wire took 4.4 s in place of 0.2 (FND-514).
#[test]
fn a_straight_wire_with_seven_decimals_is_not_cut_at_every_card() {
    let at = |j: usize| {
        let l = 0.026_75 * j as f64 - 5.35;
        [
            0.910_4 * l + 0.123_456,
            0.353_1 * l + 0.234_567,
            0.215_6 * l + 10.0,
        ]
        .map(|v| (v * 1e7).round() / 1e7)
    };
    let mut text = String::from("CE\n");
    for c in 0..400 {
        let (a, b) = (at(c), at(c + 1));
        text += &format!(
            "GW {} 2 {:.7} {:.7} {:.7} {:.7} {:.7} {:.7} .001\n",
            c + 1,
            a[0],
            a[1],
            a[2],
            b[0],
            b[1],
            b[2]
        );
    }
    text += "GE 0\nEX 0 200 2 0 1 0\nFR 0 1 0 0 14 0\nEN\n";
    let deck = nec_parser::parse(&text).expect("parses").deck;
    let segs = crate::build_geometry(&deck).expect("geometry");
    let paths = build_conductor_paths(&segs).expect("a chain");
    let sections = section_starts(&segs, &paths[0], HallenBasis::Linear).len() - 1;
    println!("{sections} sections of 400 cards");
    assert!(sections <= 20, "{sections} sections");
}
