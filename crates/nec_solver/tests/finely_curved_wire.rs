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
//! the windows of T2, T6 and T9's residual are set from measurements, with the measured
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
/// the MPIE's, as complex numbers.
///
/// (a) Turns the solve sees (each join is a bend): within 1 % of the MPIE's movement;
/// measured 0.5 %. The accuracy claim.
/// (b) Turns it does not see one by one: the movement is proportional to the turn within
/// 0.1 % and 14 to 18 % from the MPIE's; measured 16 %. A record of what an uncut turn
/// costs (FND-514), not a claim of accuracy.
#[test]
fn t2_a_u_with_a_finely_curved_arm_moves_as_the_mpie_says() {
    const CARDS: usize = 96;
    let u = |turn: f64| u_shape(CARDS, 2, 0.001, arc(CARDS, turn), (49, 1));
    let (l0, m0) = (linear(&u(0.0)), mpie(&u(0.0)));
    let moved = |turn: f64| (linear(&u(turn)) - l0, mpie(&u(turn)) - m0);
    for turn in [5e-5, 7e-5, 1e-4] {
        let (l, m) = moved(turn);
        let off = (l - m).norm() / m.norm();
        println!(
            "T2a {turn:.1e}: linear {l:.6}, MPIE {m:.6}, {:.3} % apart (window 1 %)",
            100.0 * off
        );
        assert!(m.norm() > 0.1, "{m}");
        assert!(off < 0.01, "turn {turn:e}: linear {l}, MPIE {m}, {off:.4}");
    }
    let mut slopes = Vec::new();
    for turn in [3e-5, 4e-5, 4.4e-5] {
        let (l, m) = moved(turn);
        let off = (l - m).norm() / m.norm();
        println!(
            "T2b {turn:.1e}: linear {l:.6}, MPIE {m:.6}, {:.2} % apart (window 14 to 18 %)",
            100.0 * off
        );
        assert!(
            (0.14..0.18).contains(&off),
            "turn {turn:e}: linear {l}, MPIE {m}, {off:.4} apart. Below 0.14, FND-514's error of \
             an uncut turn has shrunk: update its ledger row and this window. Above, it grew"
        );
        slopes.push(l / turn);
    }
    for s in &slopes {
        let spread = (s - slopes[0]).norm() / slopes[0].norm();
        println!("T2b slope {s:.2} Ω/rad, spread {spread:.2e} (window 1e-3)");
        assert!(spread < 1e-3, "{slopes:?}");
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
/// segments. A section that holds an unseen bend is framed from node to node; framed by
/// its first tangent it missed the far bend by 0.13 mm, 7.5 Ω.
///
/// (a) A bend the solve sees: within 0.5 % of the MPIE's movement; measured 0.06 %, and
/// 1 % while the MPIE's currents were straight lines (FND-527).
/// (b) One it does not: FND-514's record, no accuracy claim. The part of its difference
/// from the MPIE's movement that is odd in the turn is proportional to it, 131.9 Ω/rad with
/// this kernel and the reduced one alike. The even part is the kernel's: the uncut bend
/// puts the section's line up to 0.7 radii off the wire's, and the transverse term of the
/// mean round the wire is steeper there (0.98 mΩ at 4.4e-5 rad, 0.22 with the reduced
/// kernel, FND-524); measured 5.0 to 6.1e5 Ω/rad². The end terms at the two
/// real bends take the section's own pieces on its line; taken off it, where the unseen bend
/// puts them, they add 3.51 Ω per radian of the turn's size (FND-547).
#[test]
fn t6_an_unseen_bend_between_two_real_ones_costs_what_fnd_514_says() {
    let u = |turn: f64| u_shape(2, 24, 1e-4, arc(2, turn), (2, 2));
    let (l0, m0) = (linear(&u(0.0)), mpie(&u(0.0)));
    let moved = |turn: f64| (linear(&u(turn)) - l0, mpie(&u(turn)) - m0);
    for turn in [5e-5, 1e-4, 2e-4] {
        let (l, m) = moved(turn);
        let off = (l - m).norm() / m.norm();
        println!(
            "T6a {turn:.0e}: linear {l:.6}, MPIE {m:.6}, {:.2} % apart (window 0.5 %)",
            100.0 * off
        );
        assert!(off < 0.005, "turn {turn:e}: linear {l}, MPIE {m}, {off:.4}");
    }
    for turn in [1e-5, 2e-5, 4.4e-5] {
        let ((lp, mp), (lm, mm)) = (moved(turn), moved(-turn));
        let odd = 0.5 * ((lp - mp) - (lm - mm)).norm() / turn;
        let even = 0.5 * ((lp - mp) + (lm - mm)).norm() / (turn * turn);
        println!("T6b {turn:.1e}: odd {odd:.2} Ω/rad, even {even:.3e} Ω/rad²");
        assert!((odd - 131.9).abs() < 0.3, "{turn:e}: odd {odd}");
        assert!((even - 5.6e5).abs() < 0.8e5, "{turn:e}: even {even}");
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
