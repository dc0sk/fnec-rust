// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-172, FND-175 — one rule for "straight".
//!
//! The collinear merge and `ConductorPath::is_trivial` each decided whether two
//! wire cards form one straight conductor, by different rules: the merge needed
//! the direction within 1e-6 rad and equal radii, `is_trivial` the direction
//! within 4.5e-5 rad and no radius at all. A path between the two was called
//! trivial, then not merged, and took the plain basis's pairwise junction row:
//! garbage, silently. Expectations are nec2c 1.3.1, captured 2026-09-28, except at
//! a radius step, where nec2c is no reference and the MPIE stands in (FND-252).

use nec_solver::{
    assemble_z_matrix_with_ground, build_geometry, ground_model_from_deck, solve_hallen_routed,
};
use num_complex::Complex64;

const FREQ: f64 = 14.2e6;

fn z_in(geometry: &str, feed: (u32, u32)) -> Complex64 {
    let text = format!(
        "CE\n{geometry}GE 0\nEX 0 {} {} 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n",
        feed.0, feed.1
    );
    let deck = nec_parser::parse(&text).expect("parses").deck;
    let segs = build_geometry(&deck).expect("geometry");
    let mut z = assemble_z_matrix_with_ground(&segs, FREQ, &ground_model_from_deck(&deck));
    let routed = solve_hallen_routed(
        &deck,
        &segs,
        &mut z,
        FREQ,
        &[],
        nec_solver::HallenBasis::Pulse,
    )
    .expect("solves");
    let idx = segs
        .iter()
        .position(|s| s.tag == feed.0 && s.tag_index == feed.1)
        .expect("feed");
    Complex64::new(1.0, 0.0) / routed.source_current(idx)
}

fn rel(a: Complex64, b: Complex64) -> f64 {
    (a - b).norm() / b.norm()
}

/// A 10 m wire at 63°, split into two cards with 4-decimal coordinates: a kink of
/// 2.7e-5 rad, inside the old window. It was 0.321 − j930.33; it must be the same
/// antenna as the wire written as one card, and track nec2c (119.79 − j71.13).
#[test]
fn a_wire_split_with_rounded_coordinates_is_one_wire() {
    let split = z_in(
        "GW 1 25 0 0 0 2.2361 0 4.4721 .001\nGW 2 25 2.2361 0 4.4721 4.4721 0 8.9443 .001\n",
        (1, 13),
    );
    let one = z_in("GW 1 50 0 0 0 4.4721 0 8.9443 .001\n", (1, 13));
    assert!(
        rel(split, one) < 1e-4,
        "split {split:.4} vs one card {one:.4}"
    );
    let nec2c = Complex64::new(119.79, -71.13);
    assert!(rel(split, nec2c) < 0.06, "{split:.3} vs nec2c {nec2c}");
}

/// A stepped-radius collinear element (4 mm / 8 mm / 4 mm), fed in the thick
/// middle. The merge refuses unequal radii, so it is a conductor path, not one
/// wire; it was −7.35 − j1181 on the plain junction rows. Three meshes, converging.
///
/// Against the MPIE, not nec2c: at a radius step nec2c is no reference (FND-252).
/// This test pinned Hallén within 5 % of nec2c (76.865 + j39.710 on a 3× mesh),
/// and both were wrong the same way: one homogeneous solution across each step
/// made the current jump there, carrying a tenth of the step's reactance or less.
/// The thick centre shortens the element electrically — the first-order closed
/// form puts it about 32 Ω of reactance below the uniform 4 mm wire.
///
/// A series, 13 / 21 / 13, 26 / 41 / 26, 76 / 121 / 76 and 126 / 181 / 126 segments (the
/// finest 2.1 radii of the thick wire per segment): the pulse basis's distance from the MPIE
/// shrinks at every step, in Z 2.61, 1.90, 1.10 and 0.71 %, in conductance 1.39, 0.97, 0.49
/// and 0.28. Both are held: the defect below lowers the pulse conductance, which is above
/// the MPIE's, so on the coarser meshes the two could cancel there. This test used to pin 0.45 % at
/// 30 / 41 / 30 alone, and that was met by a cancellation: with the Hallén kernel
/// on the SOURCE's radius the distance fell to 0.41 % at 61 centre segments and
/// then grew, 1.40 % at 81 and 8.07 % at 181, one solver drifting while the other
/// settled (FND-362; the comment here called it both solvers drifting apart as the
/// thin-wire kernel broke down, which was never ablated).
#[test]
fn a_stepped_radius_element_tracks_the_mpie() {
    let element = |a: u32, b: u32| {
        format!(
            "GW 1 {a} 0 0 -5.282 0 0 -1.5 .004\nGW 2 {b} 0 0 -1.5 0 0 1.5 .008\nGW 3 {a} 0 0 1.5 0 0 5.282 .004\n"
        )
    };
    let mpie = |a: u32, b: u32, feed: u32| {
        let text = format!(
            "CE\n{}GE 0\nEX 0 2 {feed} 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n",
            element(a, b)
        );
        let deck = nec_parser::parse(&text).expect("parses").deck;
        let segs = nec_solver::build_deck_geometry(&deck).expect("geometry");
        let i =
            nec_solver::solve_mpie_session(&deck, &segs, &ground_model_from_deck(&deck), FREQ, &[])
                .expect("solves");
        let idx = segs
            .iter()
            .position(|s| s.tag == 2 && s.tag_index == feed)
            .expect("feed");
        Complex64::new(1.0, 0.0) / i[idx]
    };
    let meshes = [
        (13u32, 21u32, 0.03, 0.02),
        (26, 41, 0.022, 0.012),
        (76, 121, 0.0125, 0.007),
        (126, 181, 0.009, 0.004),
    ];
    let gaps: Vec<(f64, f64)> = meshes
        .iter()
        .map(|&(a, b, z_limit, g_limit)| {
            let feed = b.div_ceil(2);
            let (h, m) = (z_in(&element(a, b), (2, feed)), mpie(a, b, feed));
            let (in_z, in_g) = (rel(h, m), (h.inv().re / m.inv().re - 1.0).abs());
            println!(
                "{b}: {:.2} % in Z, {:.2} % in conductance",
                1e2 * in_z,
                1e2 * in_g
            );
            assert!(
                in_z < z_limit && in_g < g_limit,
                "{b}: {h:.3} vs the MPIE {m:.3}"
            );
            (in_z, in_g)
        })
        .collect();
    assert!(
        gaps.windows(2).all(|w| w[1].0 < w[0].0 && w[1].1 < w[0].1),
        "the gap must shrink at every step: {gaps:?}"
    );
}
