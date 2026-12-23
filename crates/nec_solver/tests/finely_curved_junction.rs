// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-515 on the section graph: a wire of a junction may be a fine curve too, turning by
//! less than the solver's straightness tolerance (4.47e-5 rad) at each join. A T whose top
//! is such a curve is compared with the T whose top is straight, in the pulse basis, the
//! only one the graph has.
//!
//! The bounds are windows set from measurement, with the measured value beside them: every
//! cut brings the small step of the pulse basis's bend rows (FND-512), for which there is
//! no derived bound. They are not to be widened.

use nec_solver::{
    build_geometry, find_deck_segment, hallen_route, solve_hallen_routed, HallenBasis,
};
use num_complex::Complex64;

const F: f64 = 14.0e6;
/// λ/2 at 14 MHz, metres.
const HALF_WAVE: f64 = 10.706_873_6;

/// A λ/2 top along z of `cards` cards of `segs` segments, each card turned by `turn` rad
/// against the one before, and a stem of 3 m along y from its middle joint, fed on the
/// stem's third segment. Its feedpoint impedance, and how many sections the graph has.
fn tee(cards: usize, segs: usize, turn: f64) -> (Complex64, usize) {
    let h = HALF_WAVE / cards as f64;
    let (mut x, mut z) = (0.0, -HALF_WAVE / 2.0);
    let mut joint = (x, z);
    let mut text = String::from("CE\n");
    for c in 0..cards {
        if c == cards / 2 {
            joint = (x, z);
        }
        let (s, k) = ((c as f64 - (cards - 1) as f64 / 2.0) * turn).sin_cos();
        let (x1, z1) = (x + h * s, z + h * k);
        text += &format!(
            "GW {} {segs} {x:.15} 0 {z:.15} {x1:.15} 0 {z1:.15} 0.001\n",
            c + 1
        );
        (x, z) = (x1, z1);
    }
    let ((x, z), tag) = (joint, cards + 1);
    text += &format!("GW {tag} 6 {x:.15} 0 {z:.15} {x:.15} 3 {z:.15} 0.001\n");
    text += &format!("GE 0\nEX 0 {tag} 3 0 1 0\nFR 0 1 0 0 14 0\nEN\n");
    let deck = nec_parser::parse(&text).expect("parses").deck;
    let segs = build_geometry(&deck).expect("geometry");
    let route = hallen_route(&deck, &segs);
    assert!(!route.unsupported_topology, "{route:?}");
    let sections = nec_solver::section_graph::build_section_graph(&segs)
        .expect("a graph")
        .sections
        .len();
    let feed = find_deck_segment(&segs, cards as u32 + 1, 3).expect("the fed segment");
    let zero = vec![Complex64::new(0.0, 0.0); segs.len()];
    let mut m = nec_solver::assemble_z_matrix(&segs, F);
    let r = solve_hallen_routed(&deck, &segs, &mut m, F, &zero, HallenBasis::Pulse)
        .expect("the junction solves");
    (Complex64::new(1.0, 0.0) / r.currents[feed], sections)
}

/// T7: the curved top is cut on its way to the junction, and the T reads as the straight
/// one. As one section per arm it was 16.7 Ω off at 4e-5 rad and 5.1 Ω at 1e-5.
#[test]
fn t7_a_t_with_a_finely_curved_top_is_the_straight_t() {
    let (z0, n0) = tee(100, 2, 0.0);
    assert_eq!(n0, 3);
    for turn in [1e-5, 2e-5, 4e-5] {
        let (z, n) = tee(100, 2, turn);
        let off = (z - z0).norm();
        println!(
            "T7 {turn:.0e} rad: {z:.6} in {n} sections, straight {z0:.6}, {off:.2e} (window 0.02)"
        );
        assert!(n > 10, "{n} sections");
        assert!(off < 0.02, "{turn:e}: {z} against {z0}");
    }
}

/// T10: one-segment cards whose last piece before the junction would be a section of its
/// own, which the graph refuses. It joins the one before, and the T is solved as the
/// straight one: 0.11 Ω off at 1e-5 rad and 0.04 at 4e-5, where one section per arm read
/// 5.2 and 16.8.
#[test]
fn t10_a_last_piece_before_a_junction_is_not_a_section_of_its_own() {
    let (z0, _) = tee(102, 1, 0.0);
    // The arm that reaches the junction has 51 cards; its sections span this many.
    for (turn, span) in [(1e-5, 5), (4e-5, 2)] {
        assert_eq!(51 % span, 1, "the last piece must be left over");
        let (z, n) = tee(102, 1, turn);
        let off = (z - z0).norm();
        println!(
            "T10 {turn:.0e} rad: {z:.6} in {n} sections, straight {z0:.6}, {off:.2e} (window 0.15)"
        );
        // Two arms, the left-over piece joined in the one, and the stem.
        assert_eq!(n, 51 / span + 51_usize.div_ceil(span) + 1, "{turn:e}");
        assert!(off < 0.15, "{turn:e}: {z} against {z0}");
    }
}
