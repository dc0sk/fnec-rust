// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-515 — a wire of many pieces that turns by less than the solver's straightness
//! tolerance (4.47e-5 rad) at each join is still a curve, in both Hallén bases.
//!
//! A section was cut where a piece had turned against the piece before it, and its
//! transverse term was framed by the section's first tangent, so a curve of unseen turns
//! was one section whose own pieces were sources beside its own frame: 42 Ω on a λ/2
//! dipole. Every deck here is compared with its straight form in the same basis, which
//! the defect does not touch. nec2c moves by less than it prints on the lone arcs.
//!
//! What each bound is: T3, T4 and the impedance of T9 are derived (1e-5 Ω for each cut,
//! PR 8's bound on a vanishing bend, and 12.5 Ω/rad² of total turn for the curve itself);
//! the windows of T2, T6, T10 to T13 and T9's residual are set from measurements, with the measured
//! value beside them, and are not to be widened.

use nec_solver::{
    build_geometry, find_deck_segment, ground_model_from_deck, solve_hallen_routed,
    solve_mpie_session, GroundModel, HallenBasis, HallenRouted, Segment,
};
use num_complex::Complex64;

#[path = "support/f15_like.rs"]
mod f15_like;

const F: f64 = 14.0e6;
/// λ/2 at 14 MHz, metres.
const HALF_WAVE: f64 = 10.706_873_6;
/// PR 8's bound on what a vanishing bend may do to Z in the linear basis, Ω.
const PER_CUT_OHM: f64 = 1e-5;
/// What a curve of total turn T does to a λ/2 dipole's Z, Ω/rad² (its bent shape).
const CURVE_OHM_PER_RAD2: f64 = 12.5;

/// A deck, and the tag and segment it is fed on.
struct Deck(String, (u32, u32));

fn gw(tag: usize, n: usize, a: [f64; 2], b: [f64; 2], radius: f64) -> String {
    format!(
        "GW {tag} {n} {:.15} 0 {:.15} {:.15} 0 {:.15} {radius}\n",
        a[0], a[1], b[0], b[1]
    )
}

/// The corners of `cards` equal cards in the x–z plane, `length` in all, card `i` at
/// `heading(i)` rad from z, starting at `z = −length/2`.
fn corners(cards: usize, length: f64, heading: impl Fn(usize) -> f64) -> Vec<[f64; 2]> {
    let h = length / cards as f64;
    let mut p = vec![[0.0, -length / 2.0]];
    for i in 0..cards {
        let ([x, z], (s, c)) = (p[i], heading(i).sin_cos());
        p.push([x + h * s, z + h * c]);
    }
    p
}

/// The headings of an arc of `cards` cards, each turned by `turn` against the one before.
fn arc(cards: usize, turn: f64) -> impl Fn(usize) -> f64 {
    move |i| (i as f64 - (cards - 1) as f64 / 2.0) * turn
}

/// The lone λ/2 wire, 1 mm, of `cards` cards of two segments, fed on the second segment
/// of the middle card; `reversed` lists the cards from the far end.
fn dipole(cards: usize, heading: impl Fn(usize) -> f64, reversed: bool) -> Deck {
    let p = corners(cards, HALF_WAVE, heading);
    let tag = |c: usize| if reversed { cards - c } else { c + 1 };
    let mut lines: Vec<(usize, String)> = (0..cards)
        .map(|c| (tag(c), gw(tag(c), 2, p[c], p[c + 1], 0.001)))
        .collect();
    lines.sort_by_key(|l| l.0);
    let fed = u32::try_from(tag(cards / 2 - 1)).expect("a tag");
    Deck(lines.into_iter().map(|l| l.1).collect(), (fed, 2))
}

/// A U: two arms of 3 m square to a middle of 6 m whose `cards` cards of `segs` segments
/// have the headings `heading`; fed on the middle's `fed` = (card, segment), from 1.
/// Sections of 0.14, 0.28 and 0.14 λ: no registered antenna, which [`solve`] asks.
fn u_shape(
    cards: usize,
    segs: usize,
    radius: f64,
    heading: impl Fn(usize) -> f64,
    fed: (u32, u32),
) -> Deck {
    const ARM: f64 = 3.0;
    let p = corners(cards, 6.0, heading);
    let arm = (cards * segs).div_ceil(2);
    let ([x0, z0], [x1, z1]) = (p[0], p[cards]);
    let mut text = gw(1, arm, [x0 - ARM, z0], [x0, z0], radius);
    for c in 0..cards {
        text += &gw(c + 2, segs, p[c], p[c + 1], radius);
    }
    text += &gw(cards + 2, arm, [x1, z1], [x1 - ARM, z1], radius);
    Deck(text, (fed.0 + 1, fed.1))
}

fn parsed(d: &Deck) -> (nec_model::deck::NecDeck, Vec<Segment>, usize) {
    let Deck(gws, (tag, seg)) = d;
    let text = format!("CE\n{gws}GE 0\nEX 0 {tag} {seg} 0 1 0\nFR 0 1 0 0 14 0\nEN\n");
    let deck = nec_parser::parse(&text).expect("parses").deck;
    let segs = build_geometry(&deck).expect("geometry");
    let feed = find_deck_segment(&segs, *tag, *seg).expect("the fed segment");
    (deck, segs, feed)
}

fn solve(d: &Deck, basis: HallenBasis) -> (Complex64, HallenRouted) {
    let (deck, segs, feed) = parsed(d);
    if basis == HallenBasis::Linear {
        f15_like::assert_not_family_like(&deck, &segs, &GroundModel::FreeSpace, F);
    }
    let zero = vec![Complex64::new(0.0, 0.0); segs.len()];
    let mut z = nec_solver::assemble_z_matrix(&segs, F);
    let r = solve_hallen_routed(&deck, &segs, &mut z, F, &zero, basis).expect("solves");
    assert_eq!(r.basis, basis);
    (Complex64::new(1.0, 0.0) / r.currents[feed], r)
}

fn linear(d: &Deck) -> Complex64 {
    solve(d, HallenBasis::Linear).0
}

fn pulse(d: &Deck) -> Complex64 {
    solve(d, HallenBasis::Pulse).0
}

fn mpie(d: &Deck) -> Complex64 {
    let (deck, segs, feed) = parsed(d);
    let i = solve_mpie_session(&deck, &segs, &GroundModel::FreeSpace, F, &[]).expect("the MPIE");
    Complex64::new(1.0, 0.0) / i[feed]
}

/// [`PER_CUT_OHM`] for each of `cuts` and the curve's own share.
fn derived_bound(cuts: usize, cards: usize, turn: f64) -> f64 {
    let total = (cards - 1) as f64 * turn;
    cuts as f64 * PER_CUT_OHM + CURVE_OHM_PER_RAD2 * total * total
}

/// T2: a U whose middle arm is a fine curve, 96 cards of two segments, 1 mm. The arm's
/// own bend moves Z at first order, so the movement from the straight U is compared with
/// the MPIE's, as complex numbers: within 1 % of it, for joins that are bends to both
/// bases (4.47e-5 rad and more) and for slighter ones, which only the linear basis cuts
/// at (FND-514). Measured 0.08 % or less; the slighter ones were 16 % off.
#[test]
fn t2_a_u_with_a_finely_curved_arm_moves_as_the_mpie_says() {
    const CARDS: usize = 96;
    let u = |turn: f64| u_shape(CARDS, 2, 0.001, arc(CARDS, turn), (49, 1));
    let (l0, m0) = (linear(&u(0.0)), mpie(&u(0.0)));
    for turn in [1e-5, 3e-5, 4.4e-5, 5e-5, 7e-5, 1e-4] {
        let (l, m) = (linear(&u(turn)) - l0, mpie(&u(turn)) - m0);
        let off = (l - m).norm() / m.norm();
        println!(
            "T2 {turn:.1e}: linear {l:.6}, MPIE {m:.6}, {:.3} % apart (window 1 %)",
            100.0 * off
        );
        assert!(m.norm() > 1000.0 * turn, "{m}");
        assert!(off < 0.01, "turn {turn:e}: linear {l}, MPIE {m}, {off:.4}");
    }
}

/// T3 and T4: the ledger's reproduction, a lone λ/2 arc in the linear basis, is the
/// straight wire to [`derived_bound`]; its cards listed from the other end agree with it
/// to twice that. It was 42 Ω off on 100 cards. The turns of random size and sign add up
/// less regularly and were 3 to 5 Ω off.
#[test]
fn t3_t4_a_finely_curved_dipole_is_the_straight_one_from_either_end() {
    // cards, turn, cuts: a section spans as many joins as stay within 4.47e-5 rad.
    for (cards, turn, cuts) in [
        (100, 4e-5, 49),
        (100, 2e-5, 33),
        (100, 1e-5, 19),
        (20, 4e-5, 9),
    ] {
        let z0 = linear(&dipole(cards, |_| 0.0, false));
        let z = linear(&dipole(cards, arc(cards, turn), false));
        let r = linear(&dipole(cards, arc(cards, turn), true));
        let bound = derived_bound(cuts, cards, turn);
        println!(
            "T3 {cards} cards, {turn:.0e} rad: {z:.6}, straight {z0:.6}, {:.2e} (bound {bound:.2e}); \
             T4 reversed {:.2e} (bound {:.2e})",
            (z - z0).norm(),
            (z - r).norm(),
            2.0 * bound
        );
        assert!(
            (z - z0).norm() <= bound,
            "{cards} × {turn:e}: {z} against {z0}"
        );
        assert!(
            (z - r).norm() <= 2.0 * bound,
            "{cards} × {turn:e}: {z}, reversed {r}"
        );
    }
    // A walk of uniform turns in ±4e-5 rad, from a fixed generator.
    let mut state = 1u32;
    let mut heading = vec![0.0f64];
    for i in 0..99 {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let u = f64::from(state) / f64::from(u32::MAX);
        heading.push(heading[i] + (2.0 * u - 1.0) * 4e-5);
    }
    let z0 = linear(&dipole(100, |_| 0.0, false));
    let z = linear(&dipole(100, |i| heading[i], false));
    // Fewer cuts and less turn than the arc of the largest step.
    let bound = derived_bound(49, 100, 4e-5);
    println!(
        "T3 random signs: {z:.6}, {:.2e} (bound {bound:.2e})",
        (z - z0).norm()
    );
    assert!((z - z0).norm() <= bound, "{z} against {z0}");
}

/// T5: one-segment cards whose last piece before a bend would be a section of its own.
/// It joins the section before it: the linear basis solves the deck, and the pulse basis
/// keeps its bend rows and prints no bent-conductor caveat. A real one-segment run prints
/// it on the deck's own segments, so the caveat can; the solve splits that run (FND-504).
#[test]
fn t5_a_last_piece_before_a_bend_is_not_a_section_of_its_own() {
    let caveat = |d: &Deck| {
        let (deck, segs, _) = parsed(d);
        nec_solver::validate::bent_conductor_warning(&deck, &segs, None)
    };
    for (cards, turn) in [(96, 1e-5), (97, 2e-5)] {
        let d = u_shape(cards, 1, 0.001, arc(cards, turn), (49, 1));
        let z = linear(&d);
        let p = pulse(&d);
        println!("T5 {cards} cards, {turn:.0e} rad: linear {z:.6}, pulse {p:.6}");
        assert_eq!(caveat(&d), None);
        // The fallback read 39.7 + j261 on both.
        assert!((p - z).norm() < 2.0, "pulse {p}, linear {z}");
    }
    let one = u_shape(1, 1, 0.001, |_| 0.0, (1, 1));
    assert_eq!(caveat(&one), None);
    let (deck, _, _) = parsed(&one);
    let own = nec_solver::build_deck_geometry(&deck).expect("its own segments");
    let text = nec_solver::validate::bent_conductor_warning(&deck, &own, None)
        .expect("a one-segment middle arm is caveated");
    assert!(text.contains("only one segment"), "{text}");
}

/// T6: one bend of `turn` in the middle of a U's middle arm, 0.1 mm wire, two cards of 24
/// segments: within 0.5 % of the MPIE's movement; measured 0.06 %, and 1 % while the
/// MPIE's currents were straight lines (FND-527). The slight ones, under 4.47e-5 rad, cost
/// 132 Ω/rad, three times their own effect, while no cut was made there (FND-514).
#[test]
fn t6_a_slight_bend_between_two_real_ones_moves_z_as_the_mpie_says() {
    let u = |turn: f64| u_shape(2, 24, 1e-4, arc(2, turn), (2, 2));
    let (l0, m0) = (linear(&u(0.0)), mpie(&u(0.0)));
    for turn in [1e-5, 2e-5, 4.4e-5, -4.4e-5, 5e-5, 1e-4, 2e-4] {
        let (l, m) = (linear(&u(turn)) - l0, mpie(&u(turn)) - m0);
        let off = (l - m).norm() / m.norm();
        println!(
            "T6 {turn:.1e}: linear {l:.7}, MPIE {m:.7}, {:.3} % apart (window 0.5 %)",
            100.0 * off
        );
        assert!(off < 0.005, "turn {turn:e}: linear {l}, MPIE {m}, {off:.4}");
    }
}

/// T8: the pulse basis on the lone arc and on T2's U, recorded. Every cut brings the
/// step of its bend rows (FND-512), so these are what that finding costs here and no claim
/// of accuracy: nec2c reads 79.381 + j45.375 on the dipole, the straight one 79.369 +
/// j44.910. Before FND-515 the arc read 75.310 + j2.668.
#[test]
fn t8_the_pulse_basis_on_fine_curves_is_recorded_under_fnd_512() {
    let u = u_shape(96, 2, 0.001, arc(96, 4.4e-5), (49, 1));
    for (name, z, want) in [
        (
            "arc",
            pulse(&dipole(100, arc(100, 4e-5), false)),
            Complex64::new(79.357_966, 44.952_008),
        ),
        ("U", pulse(&u), Complex64::new(60.650_510, 182.991_577)),
    ] {
        println!("T8 {name}: {z:.6}, recorded {want:.6}");
        assert!((z - want).norm() < 1e-5, "{name}: {z} against {want}");
    }
}

/// T9: joins of 9e-7 rad, inside even the collinear merge's 1e-6 rad, on 200 cards. The
/// path is one straight conductor to the merge and still three cuts' worth of curve: the
/// linear basis was 3.0 Ω off. The residual the solve reports is at most twice the
/// straight deck's (a window set from measurement).
#[test]
fn t9_two_hundred_joins_under_the_merge_tolerance_are_the_straight_wire() {
    let (z0, r0) = solve(&dipole(200, |_| 0.0, false), HallenBasis::Linear);
    let (z, r) = solve(&dipole(200, arc(200, 9e-7), false), HallenBasis::Linear);
    let bound = derived_bound(3, 200, 9e-7);
    let rel = |r: &HallenRouted| r.residual.expect("the linear route has a residual").1;
    println!(
        "T9: {z:.6}, straight {z0:.6}, {:.2e} (bound {bound:.2e}); relative residual {:.2e}, straight {:.2e}",
        (z - z0).norm(),
        rel(&r),
        rel(&r0)
    );
    assert!((z - z0).norm() <= bound, "{z} against {z0}");
    assert!(rel(&r0) > 0.0 && rel(&r) <= 2.0 * rel(&r0));
}

/// Z of the deck `text` at a segment in the linear basis, over the deck's own ground.
fn linear_at(text: &str, (tag, seg): (u32, u32)) -> Complex64 {
    let deck = nec_parser::parse(text).expect("parses").deck;
    let segs = build_geometry(&deck).expect("geometry");
    let feed = find_deck_segment(&segs, tag, seg).expect("the fed segment");
    let ground = ground_model_from_deck(&deck);
    f15_like::assert_not_family_like(&deck, &segs, &ground, F);
    let zero = vec![Complex64::new(0.0, 0.0); segs.len()];
    let mut z = nec_solver::assemble_z_matrix_with_ground(&segs, F, &ground);
    let r =
        solve_hallen_routed(&deck, &segs, &mut z, F, &zero, HallenBasis::Linear).expect("solves");
    assert_eq!(r.basis, HallenBasis::Linear);
    Complex64::new(1.0, 0.0) / r.currents[feed]
}

/// T10, the section graph: a square loop one wave round whose four sides are fine arcs of
/// 50 cards of two segments, fed in the middle of the first. Its movement from the straight
/// loop against the MPIE's. Before FND-514 the joins of 4e-5 rad were 0.123 Ω off (80 % of
/// the movement), and in proportion to their number.
#[test]
fn t10_a_loop_with_finely_bowed_sides_moves_as_the_mpie_says() {
    const CARDS: usize = 50;
    let side = HALF_WAVE / 2.0;
    let ring = |turn: f64| {
        let (mut p, mut text, mut tag) = ([0.0, 0.0], String::new(), 0);
        for q in 0..4 {
            let bow = arc(CARDS, turn);
            for i in 0..CARDS {
                let (s, c) = (f64::from(q) * std::f64::consts::FRAC_PI_2 + bow(i)).sin_cos();
                let h = side / CARDS as f64;
                let mut to = [p[0] + h * s, p[1] + h * c];
                if q == 3 && i == CARDS - 1 {
                    to = [0.0, 0.0];
                }
                tag += 1;
                text += &gw(tag, 2, p, to, 0.001);
                p = to;
            }
        }
        Deck(text, (CARDS as u32 / 2, 2))
    };
    let (l0, m0) = (linear(&ring(0.0)), mpie(&ring(0.0)));
    let (l, m) = (linear(&ring(4e-5)) - l0, mpie(&ring(4e-5)) - m0);
    println!(
        "T10: linear {l:.6}, MPIE {m:.6}, {:.2e} apart",
        (l - m).norm()
    );
    assert!(m.norm() > 0.1, "{m}");
    assert!((l - m).norm() < 0.01 * m.norm(), "linear {l}, MPIE {m}");
}

/// T11: a quarter-wave wire 30° from upright on perfect ground, fed at its foot, 50 cards
/// of two segments in a fine arc. The MPIE refuses a wire that touches ground, so the
/// slope of Z in the turn is compared with the slope where every join is a bend. The joins
/// under the bend tolerance read −927 − j261 Ω/rad for −515 − j125 before FND-514.
#[test]
fn t11_a_finely_curved_wire_on_ground_has_the_slope_of_a_seen_one() {
    const CARDS: usize = 50;
    let z = |turn: f64| {
        let h = 0.5 * HALF_WAVE / CARDS as f64;
        let (mut p, mut text) = ([0.0, 0.0], String::from("CE\n"));
        for i in 0..CARDS {
            let (s, c) = (std::f64::consts::FRAC_PI_6 + i as f64 * turn).sin_cos();
            let to = [p[0] + h * s, p[1] + h * c];
            text += &gw(i + 1, 2, p, to, 0.001);
            p = to;
        }
        text += "GE 1\nGN 1\nEX 0 1 1 0 1 0\nFR 0 1 0 0 14 0\nEN\n";
        linear_at(&text, (1, 1))
    };
    let z0 = z(0.0);
    let slope = |turn: f64| (z(turn) - z0) / turn;
    let seen = slope(5e-5);
    for turn in [1e-5, 4e-5] {
        let s = slope(turn);
        println!("T11 {turn:.0e}: {s:.2} Ω/rad, seen {seen:.2}");
        assert!(
            (s - seen).norm() < 0.01 * seen.norm(),
            "{turn:e}: {s} against {seen}"
        );
    }
}

/// T12: a straight-sided U written one card a segment with coordinates rounded to 5
/// decimals, whose joins turn by a few 1e-5 rad, is the unrounded one to 0.02 %. A cut at
/// every such join, one piece a section, made it 0.105 %; without any it was 0.0016 %, and
/// with those that leave two pieces 0.006 % (FND-514).
#[test]
fn t12_rounded_coordinates_do_not_cut_a_straight_wire_to_single_pieces() {
    let unit = |a: f64, e: f64| [e.cos() * a.cos(), e.cos() * a.sin(), e.sin()];
    let (d, e) = (
        unit(0.37, 0.21),
        unit(0.37 + std::f64::consts::FRAC_PI_2, 0.0),
    );
    let o = [0.123_456, 0.234_567, 10.0];
    let at = |a: f64, b: f64| [0, 1, 2].map(|i| o[i] + a * d[i] + b * e[i]);
    let mut p: Vec<[f64; 3]> = (0..10)
        .map(|j| at(-3.0, 3.0 - 0.3 * f64::from(j)))
        .collect();
    p.extend((0..20).map(|j| at(-3.0 + 0.3 * f64::from(j), 0.0)));
    p.extend((0..=10).map(|j| at(3.0, 0.3 * f64::from(j))));
    let z = |decimals: usize| {
        let mut text = String::from("CE\n");
        for (i, w) in p.windows(2).enumerate() {
            text += &format!("GW {} 1", i + 1);
            for v in w[0].iter().chain(&w[1]) {
                text += &format!(" {v:.decimals$}");
            }
            text += " 0.001\n";
        }
        text += "GE 0\nEX 0 20 1 0 1 0\nFR 0 1 0 0 14 0\nEN\n";
        linear_at(&text, (20, 1))
    };
    let (exact, rounded) = (z(15), z(5));
    let off = (rounded - exact).norm() / exact.norm();
    println!("T12: {rounded:.6}, exact {exact:.6}, {:.4} %", 100.0 * off);
    assert!(off < 2e-4, "{rounded} against {exact}: {off:e}");
}

/// T13: two separate wires a hair from parallel, 1 to 4e-5 rad, take the route they took
/// ([`solve_hallen_routed`] decides it at 4.47e-5) and read the parallel pair's Z to
/// first order in the angle: the finer tolerance is the transverse term's alone.
#[test]
fn t13_two_wires_a_hair_from_parallel_read_as_the_parallel_pair() {
    let z = |turn: f64| {
        let (s, c) = turn.sin_cos();
        let text = format!(
            "CE\nGW 1 21 0 0 -5 0 0 5 .001\nGW 2 21 1 {:.15} {:.15} 1 {:.15} {:.15} .001\nGE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14 0\nEN\n",
            -4.8 * s, -4.8 * c, 4.8 * s, 4.8 * c
        );
        linear_at(&text, (1, 11))
    };
    let z0 = z(0.0);
    for turn in [1e-5, 4e-5, 1e-4] {
        let off = (z(turn) - z0).norm();
        println!("T13 {turn:.0e}: {off:.2e} Ω");
        assert!(off < 1.0 * turn, "{turn:e}: {off:e}");
    }
}
