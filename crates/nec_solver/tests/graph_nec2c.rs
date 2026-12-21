// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-162 stages 2+3 — degree-3 junctions and closed loops on a section graph.
//!
//! The path decomposition refuses a node where three or more wire ends meet and a
//! conductor with no free end, and those decks fell back to one homogeneous term
//! per wire with pairwise junction rows: a stem-fed Y answered −1.83 − j1673 Ω
//! against nec2c's 23.66 − j1756, and a 1 λ square loop 17 − j1163 against
//! 111.01 − j146.27. The section graph gives every straight section its own
//! (C, D) and closes each node with Kirchhoff's current law and equal potential,
//! the corner term included; a loop is a cycle of sections.
//!
//! Expectations are nec2c 1.3.1, captured 2026-09-30. Each deck is gated at two
//! meshes and its error must shrink.
//!
//! The five stem-fed Y / T decks are gated against nec2c on a mesh 27 times finer
//! (27N segments per wire, the feed, load or port on segment 27k − 13: the same
//! point), captured 2026-10-10, under 2.2 % (Y) or 3.5 % (T) at 41 (FND-256; was 2 %) and shrinking. A feed this near a
//! free stem end converges slowly in every code: holding the 21-mesh feed point,
//! nec2c reads 22.58 − j1797.6 / 21.39 − j1746.3 / 20.85 − j1723.1 / 20.53 − j1710.3
//! at 1 / 3 / 9 / 27 × the mesh, slower than 1/N. The old criteria (1 % for a Y,
//! 2 % for a T) compared fnec with nec2c on the SAME mesh, two unconverged values
//! erring the same way. Against 27N, nec2c on the same mesh is 5.1–5.9 % off at 21
//! and 3.1–4.1 % at 41; fnec, with its free ends refined (FND-227), 2.3–2.4 % and
//! 1.8 %. The same-mesh values are noted at each test. The kill criteria are the design review's
//! (Fable), whose prototype these numbers reproduce: the Y at 11 segments per
//! wire 20.74 − j1700, the loop at 21 per side 109.3 − j144.5.
//!
//! FND-256, FND-260: those 27N references were nec2c's thin kernel below its
//! thin-wire limit (segment/radius 2.55–7.05 at 27N); they are now its extended kernel (`EK 0`,
//! up to 0.12 % apart). nec2c has not settled at 27N: its last tripling still moves
//! 0.7–1.2 % (Y41 X −1639.4, −1612.6, −1599.4, −1591.6 at 1 / 3 / 9 / 27 ×), so a
//! 2 % gate spent most of itself on nec2c's own drift. fnec, refined, heads for the
//! same limit (Y41 X −1618.6, −1605.2, −1595.8, about −1574 by its tail, nec2c
//! about −1580; T41 −1584 against −1583): the codes agree, both converge slowly at
//! this junction. The gate at 41 is three times nec2c's tail: 2.2 % for the three
//! Y decks (tails 0.68–0.71 %), 3.5 % for the two T decks (1.07–1.17 %); fnec sits
//! 1.69–1.77 % from nec2c's 27N there. The Y's is kept as tight as its tail allows
//! for a reason: with the corner term dropped the Y reads 2.71 % at 41, which 3.5 %
//! would pass (the T reads 6.75 %).

use nec_solver::{
    assemble_z_matrix_with_ground, build_geometry, ground_model_from_deck, solve_hallen_routed,
};
use num_complex::Complex64;

const FREQ: f64 = 14.2e6;
const FREQ_MHZ: f64 = 14.2;

fn solve(body: &str) -> (Vec<nec_solver::Segment>, Vec<Complex64>) {
    solve_at(body, FREQ_MHZ)
}

fn solve_at(body: &str, mhz: f64) -> (Vec<nec_solver::Segment>, Vec<Complex64>) {
    let deck = nec_parser::parse(&format!("CE\n{body}FR 0 1 0 0 {mhz} 0\nEN\n"))
        .expect("parses")
        .deck;
    let freq = mhz * 1e6;
    let segs = build_geometry(&deck).expect("geometry");
    let mut z = assemble_z_matrix_with_ground(&segs, freq, &ground_model_from_deck(&deck));
    // The deck's lumped loads, as every frontend passes them.
    let loads = nec_solver::build_deck_stamps(&deck, &segs, freq).diagonal;
    let routed = solve_hallen_routed(
        &deck,
        &segs,
        &mut z,
        freq,
        &loads,
        nec_solver::HallenBasis::Pulse,
    )
    .expect("solves");
    // The source currents: the wire current plus any TL/NT branch in parallel at
    // a driven segment, which is what a feedpoint impedance divides by (as every
    // frontend does). Equal to the wire currents on a deck without networks.
    (segs, routed.source_currents())
}

fn current(segs: &[nec_solver::Segment], currents: &[Complex64], tag: u32, seg: u32) -> Complex64 {
    let idx = nec_solver::find_deck_segment(segs, tag, seg).expect("segment");
    currents[idx]
}

fn z_in(body: &str, feed: (u32, u32)) -> Complex64 {
    let (segs, currents) = solve(body);
    Complex64::new(1.0, 0.0) / current(&segs, &currents, feed.0, feed.1)
}

fn rel(a: Complex64, b: Complex64) -> f64 {
    (a - b).norm() / b.norm()
}

fn assert_converges(label: &str, coarse: f64, fine: f64, bound: f64) {
    println!("{label}: {:.2} % -> {:.2} %", coarse * 100.0, fine * 100.0);
    assert!(
        fine < bound,
        "{label}: {:.2} % at the finer mesh",
        fine * 100.0
    );
    assert!(
        fine < coarse,
        "{label}: must shrink, {coarse:.4} -> {fine:.4}"
    );
}

fn y(n: u32) -> String {
    format!(
        "GW 1 {n} 0 0 0 0 0 3 .001\nGW 2 {n} 0 0 3 -2 0 5 .001\nGW 3 {n} 0 0 3 2 0 5 .001\nGE 0\n"
    )
}

fn tee(n: u32) -> String {
    format!(
        "GW 1 {n} 0 0 0 0 0 4 .001\nGW 2 {n} 0 0 4 -3 0 4 .001\nGW 3 {n} 0 0 4 3 0 4 .001\nGE 0\n"
    )
}

/// A 1 λ square loop, side 5.278 m, with its corners at the wire ends.
fn square_loop(n: u32, z0: f64) -> String {
    let (a, z1) = (5.278, z0 + 5.278);
    format!(
        "GW 1 {n} 0 0 {z0} {a} 0 {z0} .001\nGW 2 {n} {a} 0 {z0} {a} 0 {z1} .001\n\
         GW 3 {n} {a} 0 {z1} 0 0 {z1} .001\nGW 4 {n} 0 0 {z1} 0 0 {z0} .001\n"
    )
}

/// Before: −1.83 − j1673 at 11 segments per wire. Kill criterion: under 2.2 % (FND-256; was 2 %) of
/// nec2c at 27N at 41, shrinking (was 1 % of nec2c on the same mesh). Measured 3.19 → 1.68 → 0.74 % at 11 / 21 / 41 against nec2c on
/// the same mesh (22.582 − j1797.6 / 21.434 − j1639.4).
#[test]
fn a_stem_fed_y_converges_to_nec2c() {
    let e21 = rel(
        z_in(&format!("{}EX 0 1 5 0 1 0\n", y(21)), (1, 5)),
        Complex64::new(20.538, -1711.0),
    );
    let e41 = rel(
        z_in(&format!("{}EX 0 1 10 0 1 0\n", y(41)), (1, 10)),
        Complex64::new(20.194, -1591.6),
    );
    assert_converges("stem-fed Y", e21, e41, 0.022);
}

/// Before: about 0 − j1300. Kill criterion: under 3.5 % (FND-256; was 2 %) at 41, shrinking.
/// Measured 6.45 → 2.23 → 1.33 % against nec2c on the same mesh (28.028 − j1621.2
/// / 27.277 − j1664.3).
#[test]
fn a_stem_fed_t_converges_to_nec2c() {
    let e21 = rel(
        z_in(&format!("{}EX 0 1 4 0 1 0\n", tee(21)), (1, 4)),
        Complex64::new(25.385, -1532.1),
    );
    let e41 = rel(
        z_in(&format!("{}EX 0 1 7 0 1 0\n", tee(41)), (1, 7)),
        Complex64::new(25.534, -1601.3),
    );
    assert_converges("stem-fed T", e21, e41, 0.035);
}

/// A dipole fed off-centre on one arm with a 2 m stub hanging from its centre:
/// the feed and the junction are on different sections, and the stub carries the
/// current the junction rows must split. Kill criterion: under 1.5 % at 63,
/// shrinking.
///
/// FND-296: one antenna at 21 and 63 per wire (the feed on segment 5 and 14, the
/// same point) against ONE reference, nec2c's 21-deck at 27 × (`EK 0`,
/// `scripts/nec2c-converged-series.py --ek --to 27`, captured 2026-10-23; 1 / 3 /
/// 9 / 27 ×: 89.832 + j38.39, 90.072 + j38.696, 90.171 + j38.898, 90.179 +
/// j39.049). Its X still moves 0.15 Ω a tripling, a tail of about 0.45 Ω
/// (0.46 %), and the gate is three times that. fnec reads 2.23 → 1.00 %. It was
/// 21 against nec2c's 21-mesh and 41 (feed 8, another point) against its own
/// 41-mesh value, 4 % at 41: nec2c moved 2.8 % between those two antennas.
///
/// A regression gate, not evidence for the graph: the per-wire fallback passes
/// it too (4.29 → 2.87 % against the old same-mesh pair with the route switched
/// off), because a feed mid-arm with the stub at the current maximum leaves the
/// junction rows little to get wrong. The other decks here fail with the route
/// off.
#[test]
fn a_dipole_with_a_centre_stub_converges_to_nec2c() {
    let deck = |n: u32, seg: u32| {
        format!(
            "GW 1 {n} -5.25 0 0 0 0 0 .001\nGW 2 {n} 0 0 0 5.25 0 0 .001\n\
             GW 3 {n} 0 0 0 0 0 -2 .001\nGE 0\nEX 0 2 {seg} 0 1 0\n"
        )
    };
    let nec2c = Complex64::new(90.179, 39.049);
    let e21 = rel(z_in(&deck(21, 5), (2, 5)), nec2c);
    let e63 = rel(z_in(&deck(63, 14), (2, 14)), nec2c);
    assert_converges("T-dipole", e21, e63, 0.015);
}

/// A T fed on the segment touching its node. The junction-feed caveat called
/// this an unreliable V/I; on the section graph it converges like any other
/// feed. Kill criterion: under 5 % at 49 per wire, shrinking. Measured
/// 12.4 → 7.0 → 4.1 % at 13 / 25 / 49.
#[test]
fn a_t_fed_at_its_node_converges_to_nec2c() {
    let deck = |n: u32| {
        format!(
            "GW 1 {n} 0 0 0 5.282 0 0 .001\nGW 2 {n} 0 0 0 -5.282 0 0 .001\n\
             GW 3 {n} 0 0 0 0 0 5.282 .001\nGE 0\nEX 0 1 1 0 1 0\n"
        )
    };
    let e25 = rel(z_in(&deck(25), (1, 1)), Complex64::new(45.43, 13.91));
    let e49 = rel(z_in(&deck(49), (1, 1)), Complex64::new(45.49, 14.06));
    assert_converges("node-fed T", e25, e49, 0.05);
}

/// FND-277: a quarter-wave ground plane (four radials, a degree-5 node) fed on
/// the base segment beside its junction sits no further from converged nec2c than
/// the same antenna fed two segments up, beyond a mesh error that halves with the
/// mesh. Resistance against nec2c 1.3.1 at 27x (thin kernel at 10 per wire; the
/// extended kernel at 20, where 9x thin agrees to 0.004 %), captured 2026-10-21:
/// fed beside 22.476 / 22.413, fed on seg 3 25.632 / 23.066 Ω (each mesh is its
/// own geometry: the feed moves with h). Measured: beside -1.03 / -0.70 %, the
/// control -0.76 / -0.55 %, the excess 0.27 -> 0.15 % (0.078 % at 40). nec2c's
/// own same-mesh excess at 10 is 2.7 %, and the MPIE's is of the same order as
/// fnec's, varying in sign.
///
/// What this cannot catch, and does not claim to: a different junction row. The
/// junction analogue of FND-270's rule (the fed arm's end current from the clean
/// arms' curvature) and every other formulation measured (pulse value, linear,
/// quadratic) moved R by under 0.06 %, so the linear Kirchhoff row stays (Fable's
/// review). Sabotaged, one arm mis-signed in the Kirchhoff row reads -18.6 %;
/// the row dropped 2.18 % at 20, caught by the 1.5 % bound alone; the
/// equal-potential rows' feed constant mis-signed fails the solve.
#[test]
fn a_ground_plane_fed_beside_its_junction_converges_to_nec2c() {
    let deck = |n: u32, feed: u32| {
        format!(
            "GW 1 {n} 0 0 0 0 0 2.64 .001\nGW 2 {n} 0 0 0 2.64 0 0 .001\n\
             GW 3 {n} 0 0 0 -2.64 0 0 .001\nGW 4 {n} 0 0 0 0 2.64 0 .001\n\
             GW 5 {n} 0 0 0 0 -2.64 0 .001\nGE 0\nEX 0 1 {feed} 0 1 0\n"
        )
    };
    let r_err = |n: u32, feed: u32, reference: f64| {
        let (segs, currents) = solve_at(&deck(n, feed), 28.4);
        let z = Complex64::new(1.0, 0.0) / current(&segs, &currents, 1, feed);
        (z.re - reference) / reference
    };
    let (b10, c10) = (r_err(10, 1, 22.476), r_err(10, 3, 25.632));
    let (b20, c20) = (r_err(20, 1, 22.413), r_err(20, 3, 23.066));
    println!(
        "ground plane R: beside {:.3} / {:.3} %, control {:.3} / {:.3} %",
        b10 * 100.0,
        b20 * 100.0,
        c10 * 100.0,
        c20 * 100.0
    );
    for (what, e) in [
        ("beside, 10", b10),
        ("beside, 20", b20),
        ("control, 10", c10),
        ("control, 20", c20),
    ] {
        assert!(e.abs() < 0.015, "{what}: R {:.3} % from nec2c", e * 100.0);
    }
    let (x10, x20) = ((b10 - c10).abs(), (b20 - c20).abs());
    assert!(
        x10 < 0.004,
        "excess beside the junction at 10: {:.3} %",
        x10 * 100.0
    );
    assert!(
        x20 < 0.0025,
        "excess beside the junction at 20: {:.3} %",
        x20 * 100.0
    );
    assert!(
        x20 < x10,
        "the excess must shrink with the mesh: {x10:.5} -> {x20:.5}"
    );
}

/// Before: 17 − j1163 at 11 per side. Kill criterion: under 1 % at 41,
/// shrinking. Measured 1.84 → 1.05 → 0.57 %.
#[test]
fn a_square_loop_converges_to_nec2c() {
    let e21 = rel(
        z_in(
            &format!("{}GE 0\nEX 0 1 11 0 1 0\n", square_loop(21, 0.0)),
            (1, 11),
        ),
        Complex64::new(110.19, -146.23),
    );
    let e41 = rel(
        z_in(
            &format!("{}GE 0\nEX 0 1 21 0 1 0\n", square_loop(41, 0.0)),
            (1, 21),
        ),
        Complex64::new(109.71, -146.21),
    );
    assert_converges("square loop", e21, e41, 0.01);
}

/// A loop with a stub rising from the middle of its top side: two degree-3 nodes
/// on one cycle and a free end. Kill criterion: under 1 % at 41, shrinking.
/// Measured 1.65 → 1.03 → 0.57 %.
#[test]
fn a_loop_with_a_stub_converges_to_nec2c() {
    let deck = |n: u32, stub: u32| {
        let (a, h) = (5.278, 2.639);
        let half = n / 2;
        format!(
            "GW 1 {n} 0 0 0 {a} 0 0 .001\nGW 2 {n} {a} 0 0 {a} 0 {a} .001\n\
             GW 3 {half} {a} 0 {a} {h} 0 {a} .001\nGW 4 {half} {h} 0 {a} 0 0 {a} .001\n\
             GW 5 {n} 0 0 {a} 0 0 0 .001\nGW 6 {stub} {h} 0 {a} {h} 0 7.278 .001\n\
             GE 0\nEX 0 1 {} 0 1 0\n",
            half + 1
        )
    };
    let e21 = rel(z_in(&deck(21, 3), (1, 11)), Complex64::new(110.19, -146.23));
    let e41 = rel(z_in(&deck(41, 7), (1, 21)), Complex64::new(109.71, -146.2));
    assert_converges("loop with stub", e21, e41, 0.01);
}

/// The same loop 3 m over perfect ground: the corner term reaches the images
/// (FND-174) on the graph route too. Kill criterion: under 1 % at 49, shrinking.
/// Measured 1.42 → 0.81 → 0.44 % at 13 / 25 / 49.
#[test]
fn a_square_loop_over_ground_converges_to_nec2c() {
    let e25 = rel(
        z_in(
            &format!("{}GE 1\nGN 1\nEX 0 1 13 0 1 0\n", square_loop(25, 3.0)),
            (1, 13),
        ),
        Complex64::new(122.47, -110.17),
    );
    let e49 = rel(
        z_in(
            &format!("{}GE 1\nGN 1\nEX 0 1 25 0 1 0\n", square_loop(49, 3.0)),
            (1, 25),
        ),
        Complex64::new(122.14, -110.31),
    );
    assert_converges("square loop over GN 1", e25, e49, 0.01);
}

/// Kirchhoff at the Y's node, read off the solved currents rather than the rows
/// that impose it: each wire's current extrapolated linearly from its last two
/// segments to the node. The stem runs into the node and both arms run out, so
/// the stem's current is the arms' sum.
#[test]
fn the_currents_meeting_at_a_y_node_sum_to_zero() {
    let n = 41;
    let (segs, i) = solve(&format!("{}EX 0 1 10 0 1 0\n", y(n)));
    let at = |tag: u32, end: u32, inner: u32| {
        1.5 * current(&segs, &i, tag, end) - 0.5 * current(&segs, &i, tag, inner)
    };
    let stem = at(1, n, n - 1);
    let arms = at(2, 1, 2) + at(3, 1, 2);
    let mismatch = (stem - arms).norm() / stem.norm();
    println!("Y node: stem {stem:.4e}, arms {arms:.4e}, mismatch {mismatch:.2e}");
    assert!(mismatch < 0.02, "KCL at the node: {mismatch:.3e}");
}

// ---- FND-162 stage 5: lumped loads on the section graph ---------------------
//
// A load is a gap its own current drives, `V = −Z_L·I_p`: a column of the graph
// system, the collocation rows of its section and that section's terms in the
// equal-potential rows. Loaded junction and loop decks used to fall back to the
// per-wire basis with pairwise junction rows. Expectations are nec2c 1.3.1,
// captured 2026-10-01; each deck converges at the unloaded decks' rate.

/// A Y with a 10 Ω + 1 µH series load mid-arm. Kill criterion: under 2.2 % (FND-256; was 2 %) of nec2c
/// at 27N at 41, shrinking (was 1 % of nec2c on the same mesh). Measured 1.67 → 0.73 % against nec2c on the same mesh (23.89 −
/// j1791.0 / 22.69 − j1633.0). A regression gate only: the load moves Z
/// by under 2 %, so a missing load passes it — the corner-loaded loop and the
/// feed identity below are the tests that see one.
#[test]
fn a_loaded_y_converges_to_nec2c() {
    let feed = |n: u32| (0.68 / 3.0 * f64::from(n)) as u32 + 1;
    let deck = |n: u32| {
        format!(
            "{}LD 0 2 {m} {m} 10 1e-6 0\nEX 0 1 {} 0 1 0\n",
            y(n),
            feed(n),
            m = n / 2 + 1
        )
    };
    let e21 = rel(
        z_in(&deck(21), (1, feed(21))),
        Complex64::new(21.755, -1705.0),
    );
    let e41 = rel(
        z_in(&deck(41), (1, feed(41))),
        Complex64::new(21.399, -1585.5),
    );
    assert_converges("loaded Y", e21, e41, 0.022);
}

/// A T with a 1 µH coil on the arm segment that touches the node, where the
/// load's term in the equal-potential rows is largest. Kill criterion: under
/// 2 % at 41, shrinking. Measured 2.21 → 1.35 % against nec2c on the same mesh
/// (29.70 − j1592.6 / 28.98 − j1636.3). It sees a load with the wrong
/// sign, not a missing one (the coil moves Z by about 2 %).
#[test]
fn a_t_with_a_coil_at_its_node_converges_to_nec2c() {
    let deck = |n: u32| {
        format!(
            "{}LD 0 2 1 1 0 1e-6 0\nEX 0 1 {} 0 1 0\n",
            tee(n),
            feed_t(n)
        )
    };
    let e21 = rel(
        z_in(&deck(21), (1, feed_t(21))),
        Complex64::new(27.036, -1504.9),
    );
    let e41 = rel(
        z_in(&deck(41), (1, feed_t(41))),
        Complex64::new(27.259, -1573.6),
    );
    assert_converges("T, coil at the node", e21, e41, 0.035);
}

fn feed_t(n: u32) -> u32 {
    (0.68 / 4.0 * f64::from(n)) as u32 + 1
}

/// A 1 λ square loop with a 100 Ω + 2 µH load on the segment beside a corner.
/// The load moves Z by about 85 Ω (unloaded 110 − j146), so this deck sees a
/// load that is wrong or missing. Kill criterion: under 2 % at 41, shrinking.
///
/// Against nec2c converged, each deck its own (the load sits at its segment's
/// midpoint, which differs between the meshes): 21 at 27× 191.01 − j143.87 (1, 3,
/// 9 ×: 191.06 − j140.79, 191.79 − j143.25, 191.29 − j143.69), 41 at 9× 195.70 −
/// j141.67 (194.48 − j138.97, 196.06 − j141.40; 27× is under the thin-wire
/// limit). Measured 0.89 → 0.45 %; 2.86 → 1.51 % before FND-270 marked the load
/// as a gap beside the corner. The same-mesh references read 2.05 → 1.43 % before
/// and 0.40 → 0.85 % after: Hallén's error fell below nec2c's own difference
/// between the meshes, as on the inverted-V (`CONVERGED_LOW_REFS`,
/// parity_sweep.rs).
#[test]
fn a_loop_loaded_at_a_corner_converges_to_nec2c() {
    let deck = |n: u32| {
        format!(
            "{}GE 0\nLD 0 2 1 1 100 2e-6 0\nEX 0 1 {} 0 1 0\n",
            square_loop(n, 0.0),
            n / 2 + 1
        )
    };
    let e21 = rel(z_in(&deck(21), (1, 11)), Complex64::new(191.01, -143.87));
    let e41 = rel(z_in(&deck(41), (1, 21)), Complex64::new(195.70, -141.67));
    assert_converges("loop loaded at a corner", e21, e41, 0.02);
}

/// The port identity, which needs no reference: a load on the feed segment
/// raises the input impedance by exactly Z_L, whatever the rest of the system.
/// Measured to 4e-5 Ω on a T-dipole.
#[test]
fn a_load_at_the_feed_adds_exactly_its_impedance() {
    let n = 21;
    let feed = (1.0 / 5.25 * f64::from(n)) as u32 + 1;
    let wires = format!(
        "GW 1 {n} -5.25 0 0 0 0 0 .001\nGW 2 {n} 0 0 0 5.25 0 0 .001\nGW 3 {n} 0 0 0 0 0 -2 .001\nGE 0\n"
    );
    let unloaded = z_in(&format!("{wires}EX 0 2 {feed} 0 1 0\n"), (2, feed));
    let loaded = z_in(
        &format!("{wires}LD 0 2 {feed} {feed} 50 5e-6 0\nEX 0 2 {feed} 0 1 0\n"),
        (2, feed),
    );
    let z_l = Complex64::new(50.0, 2.0 * std::f64::consts::PI * FREQ * 5e-6);
    assert!(
        ((loaded - unloaded) - z_l).norm() < 1e-3,
        "loaded − unloaded = {} against Z_L = {z_l}",
        loaded - unloaded
    );
}

// ---- FND-162 stage 5: junctions and loops touching perfect ground ------------
//
// A deck touching PEC ground is solved as its doubled image problem (FND-082).
// Doubled, a top-hat monopole is an H and a folded monopole a closed loop; both
// were refused ("cannot represent"), and both are section graphs.

fn top_hat_on_ground(n: u32, m: u32) -> String {
    format!(
        "GW 1 {n} 0 0 0 0 0 5 .001\nGW 2 {m} 0 0 5 -3 0 5 .001\nGW 3 {m} 0 0 5 3 0 5 .001\n\
         GE 1\nGN 1\nEX 0 1 1 0 1 0\n"
    )
}

/// The top-hat with its image written out: a 10 m stem with a hat at each end,
/// fed across the joint by the gap and its image (1 V each).
fn h_in_free_space(n: u32, m: u32) -> String {
    format!(
        "GW 1 {} 0 0 -5 0 0 5 .001\nGW 2 {m} 0 0 5 -3 0 5 .001\nGW 3 {m} 0 0 5 3 0 5 .001\n\
         GW 4 {m} 0 0 -5 -3 0 -5 .001\nGW 5 {m} 0 0 -5 3 0 -5 .001\nGE 0\n\
         EX 0 1 {n} 0 1 0\nEX 0 1 {} 0 1 0\n",
        2 * n,
        n + 1
    )
}

fn z_at_7mhz(body: &str, feed: (u32, u32)) -> Complex64 {
    let deck = nec_parser::parse(&format!("CE\n{body}FR 0 1 0 0 7.1 0\nEN\n"))
        .expect("parses")
        .deck;
    let segs = build_geometry(&deck).expect("geometry");
    let f = 7.1e6;
    let mut z = assemble_z_matrix_with_ground(&segs, f, &ground_model_from_deck(&deck));
    let routed = solve_hallen_routed(&deck, &segs, &mut z, f, &[], nec_solver::HallenBasis::Pulse)
        .expect("solves");
    let idx = nec_solver::find_deck_segment(&segs, feed.0, feed.1).expect("feed");
    Complex64::new(1.0, 0.0) / routed.currents[idx]
}

/// The image problem IS the doubled structure: a top-hat monopole on PEC ground
/// equals its H drawn in free space, to every digit.
#[test]
fn a_grounded_top_hat_equals_its_image_h() {
    let grounded = z_at_7mhz(&top_hat_on_ground(21, 13), (1, 1));
    let explicit = z_at_7mhz(&h_in_free_space(21, 13), (1, 21));
    assert!(
        rel(grounded, explicit) < 1e-9,
        "grounded {grounded} against its image H {explicit}"
    );
}

/// The H at `s` × 15 / 9 segments (stem 30s, hats 9s), fed by two 1 V gaps on
/// the stem segments k → s·k − (s − 1)/2 from 15 and 16: their centres stay at
/// ±1/6 m for every odd `s`, so each `s` solves one antenna. Returns the deck
/// text and the two gap segments.
fn h_at(s: u32) -> (String, (u32, u32)) {
    let (g1, g2) = (15 * s - (s - 1) / 2, 16 * s - (s - 1) / 2);
    let (n, m) = (30 * s, 9 * s);
    let text = format!(
        "CE\nGW 1 {n} 0 0 -5 0 0 5 .001\nGW 2 {m} 0 0 5 -3 0 5 .001\nGW 3 {m} 0 0 5 3 0 5 .001\n\
         GW 4 {m} 0 0 -5 -3 0 -5 .001\nGW 5 {m} 0 0 -5 3 0 -5 .001\nGE 0\n\
         EX 0 1 {g1} 0 1 0\nEX 0 1 {g2} 0 1 0\nFR 0 1 0 0 7.1 0\nEN\n"
    );
    (text, (g1, g2))
}

/// The per-gap impedance at both gaps, Hallén and MPIE, each solver on the
/// geometry its frontend builds; asserts the gaps sit at ±1/6 m on both.
fn h_both_solvers(s: u32) -> ([Complex64; 2], [Complex64; 2]) {
    let (text, gaps) = h_at(s);
    let deck = nec_parser::parse(&text).expect("parses").deck;
    let f = 7.1e6;
    let ground = ground_model_from_deck(&deck);
    let at = |segs: &[nec_solver::Segment], currents: &[Complex64]| {
        [gaps.0, gaps.1].map(|g| {
            let i = nec_solver::find_deck_segment(segs, 1, g).expect("gap");
            let z = segs[i].midpoint[2];
            assert!(
                (z.abs() - 1.0 / 6.0).abs() < 1e-9,
                "s = {s}: gap {g} centred at z = {z}, not ±1/6 m"
            );
            Complex64::new(1.0, 0.0) / currents[i]
        })
    };
    let segs = build_geometry(&deck).expect("geometry");
    let mut z = assemble_z_matrix_with_ground(&segs, f, &ground);
    let routed = solve_hallen_routed(&deck, &segs, &mut z, f, &[], nec_solver::HallenBasis::Pulse)
        .expect("Hallén solves");
    let hallen = at(&segs, &routed.currents);
    let segs = nec_solver::build_deck_geometry(&deck).expect("geometry");
    let currents =
        nec_solver::solve_mpie_session(&deck, &segs, &ground, f, &[]).expect("MPIE solves");
    let mpie = at(&segs, &currents);
    for (name, z) in [("Hallén", hallen), ("MPIE", mpie)] {
        assert!(
            rel(z[0], z[1]) < 1e-6,
            "s = {s}: {name}'s two gaps differ: {} against {}",
            z[0],
            z[1]
        );
    }
    (hallen, mpie)
}

/// FND-191 / FND-264: at the H's two degree-3 nodes fnec closes each node with
/// equal scalar potential, NEC-2 with Wu–King's equal charge density. Two fnec
/// formulations — the Hallén section graph, which imposes the condition, and the
/// MPIE, whose single-valued scalar potential makes it intrinsic — converge
/// together, both solved here from the live code at two meshes of one antenna:
/// measured 2.06 % → 0.47 % → 0.093 % apart at 15 / 45 / 135 per stem half
/// (2026-10-17), Hallén settled (X −49.43, −49.90, −49.94 a gap).
///
/// nec2c has no converged value to arbitrate: its series on the H drifts toward
/// fnec with growing steps (`converged_reference.rs`). pymininec, a third code in
/// MININEC's formulation, extrapolates within its validity regime to about
/// 16.6 − j50.5 a gap, 1–1.5 % from fnec's settled 16.695 − j49.78 on the 41/25
/// antenna (`docs/external/pymininec.md`). Kill criterion: under 1 % at 45 and
/// at least halving.
#[test]
fn the_h_hallen_and_mpie_converge_together() {
    let (h1, m1) = h_both_solvers(1);
    let (h3, m3) = h_both_solvers(3);
    let (e1, e3) = (rel(h1[0], m1[0]), rel(h3[0], m3[0]));
    println!(
        "H: Hallén {} / {}, MPIE {} / {}",
        h1[0], h3[0], m1[0], m3[0]
    );
    assert_converges("the H, Hallén against the MPIE", e1, e3, 0.01);
    assert!(
        e3 < e1 / 2.0,
        "the H: the gap must at least halve a tripling, {e1:.4} -> {e3:.4}"
    );
}

/// The H's gap to nec2c on the same mesh, pinned as a tripwire on fnec's
/// absolute level — the one external anchor the live Hallén–MPIE comparison
/// above lacks, since the two share the parser and the geometry. It is a
/// same-mesh fact, not a converged difference: nec2c's own series on this deck
/// moves toward fnec at every tripling and has not settled (FND-264 withdrew
/// FND-191's "converge to answers 12 % apart"). nec2c 1.3.1: 16.468 − j57.426
/// a gap on `corpus/series/h-top-hat-41-25.nec`; fnec 16.70 − j49.76, 11.9 %.
#[test]
fn the_h_keeps_its_same_mesh_gap_to_nec2c() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/series/h-top-hat-41-25.nec");
    let text = std::fs::read_to_string(&path).expect("the H deck");
    let deck = nec_parser::parse(&text).expect("parses").deck;
    let segs = build_geometry(&deck).expect("geometry");
    let f = 7.1e6;
    let mut z = assemble_z_matrix_with_ground(&segs, f, &ground_model_from_deck(&deck));
    let routed = solve_hallen_routed(&deck, &segs, &mut z, f, &[], nec_solver::HallenBasis::Pulse)
        .expect("solves");
    let idx = nec_solver::find_deck_segment(&segs, 1, 41).expect("feed");
    let hallen = Complex64::new(1.0, 0.0) / routed.currents[idx];
    let gap = rel(hallen, Complex64::new(16.468, -57.426));
    assert!(
        (0.10..0.14).contains(&gap),
        "the H's same-mesh gap to nec2c moved: {:.2} % (was 11.9 %)",
        gap * 100.0
    );
}

/// A folded monopole, both legs grounded: doubled, a closed loop. No degree-3
/// node, so no junction-condition gap. Kill criterion: under 1 % at 63,
/// shrinking.
///
/// FND-296: one antenna at 21 and 63 per leg (the feed at the base, segment 1
/// and its centre point's segment 2) against ONE reference, nec2c GN 1 on the
/// 21-deck at 27 × (`EK 0`, `scripts/nec2c-converged-series.py --ek --to 27`,
/// captured 2026-10-23; 1 / 3 / 9 / 27 ×: 172.38 + j103.84, 173.13 + j103.42,
/// 173.5 + j103.21, 173.65 + j102.95). Its last step is 0.30 Ω (0.15 %), a
/// seventh of the band; X's step grew there (0.21 → 0.26 Ω), so no tail is
/// priced and the band stands at 1 %. fnec reads 0.91 → 0.42 %. It was 21/5
/// and 41/9 each against nec2c on its own mesh, which moved 1.1 % between them —
/// more than the band.
#[test]
fn a_folded_monopole_on_ground_converges_to_nec2c() {
    let deck = |n: u32, m: u32, feed: u32| {
        format!(
            "GW 1 {n} 0 0 0 0 0 5 .001\nGW 2 {m} 0 0 5 1 0 5 .001\nGW 3 {n} 1 0 5 1 0 0 .001\n\
             GE 1\nGN 1\nEX 0 1 {feed} 0 1 0\n"
        )
    };
    let nec2c = Complex64::new(173.65, 102.95);
    let e21 = rel(z_in(&deck(21, 5, 1), (1, 1)), nec2c);
    let e63 = rel(z_in(&deck(63, 15, 2), (1, 2)), nec2c);
    assert_converges("folded monopole on GN 1", e21, e63, 0.01);
}

/// The route flags and the topology caveat ask about the solve that runs — the
/// image problem's graph — so a correct grounded top-hat is neither flagged
/// unsupported (the GPU gate reads that flag) nor warned about.
#[test]
fn a_grounded_top_hat_is_neither_flagged_nor_warned() {
    let deck = nec_parser::parse(&format!(
        "CE\n{}FR 0 1 0 0 7.1 0\nEN\n",
        top_hat_on_ground(21, 13)
    ))
    .expect("parses")
    .deck;
    let segs = build_geometry(&deck).expect("geometry");
    let route = nec_solver::hallen_route(&deck, &segs);
    assert!(!route.unsupported_topology, "{route:?}");
    assert_eq!(
        nec_solver::validate::unsupported_topology_warning(&deck, &segs, Some("re-run with mpie")),
        None
    );
}

// ---- FND-162 stage 5: current sources on the section graph -------------------
//
// A current source is the unit-gap voltage solve scaled to its impressed current,
// exactly (Z = V/i0 is a port property). nec2c cannot arbitrate — its EX 4 is a
// Hertzian point source — so the gate is that property: the current-source
// impedance equals the voltage-gap impedance at the same segment, which the decks
// above already gate against nec2c. They were refused ("unsupported topology").

/// Z = V/i0 of a current source at `feed`, through the library's current-source
/// solve, and the warning set.
fn z_current_source(body: &str, feed: (u32, u32)) -> (Complex64, Option<String>) {
    let deck = nec_parser::parse(&format!(
        "CE\n{body}EX 4 {} {} 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n",
        feed.0, feed.1
    ))
    .expect("parses")
    .deck;
    let segs = build_geometry(&deck).expect("geometry");
    let mut z = assemble_z_matrix_with_ground(&segs, FREQ, &ground_model_from_deck(&deck));
    // Through the production entry: a graph deck's current source is taken
    // before the loads are stamped, which `solve_current_source_hallen` cannot
    // do, and now refuses (FND-211).
    let loads = nec_solver::build_deck_stamps(&deck, &segs, FREQ).diagonal;
    let routed = nec_solver::solve_hallen_routed(
        &deck,
        &segs,
        &mut z,
        FREQ,
        &loads,
        nec_solver::HallenBasis::Pulse,
    )
    .expect("solves");
    let port_voltage = routed
        .port_voltage
        .expect("a current-source solve has a port voltage");
    (
        port_voltage / Complex64::new(1.0, 0.0),
        nec_solver::validate::unsupported_topology_warning(&deck, &segs, Some("mpie")),
    )
}

#[test]
fn a_current_source_on_a_graph_deck_is_its_voltage_gap() {
    for (name, wires, feed, ld) in [
        ("Y", y(21), (1, 5), ""),
        (
            "loop",
            format!("{}GE 0\n", square_loop(21, 0.0)),
            (1, 11),
            "",
        ),
        (
            "loaded T",
            tee(21),
            (1, feed_t(21)),
            "LD 0 2 1 1 0 1e-6 0\n",
        ),
    ] {
        let (z_cs, warning) = z_current_source(&format!("{wires}{ld}"), feed);
        let z_v = z_in(
            &format!("{wires}{ld}EX 0 {} {} 0 1 0\n", feed.0, feed.1),
            feed,
        );
        assert!(
            rel(z_cs, z_v) < 1e-9,
            "{name}: current source {z_cs} against gap {z_v}"
        );
        assert_eq!(warning, None, "{name}: a solved deck must not warn");
    }
}

// ---- FND-162 stage 5: TL/NT networks on the section graph --------------------
//
// Networks are superposed over unit-gap solves of the same graph system (exact:
// the least-squares solution is linear in the forcing for a fixed matrix).
// Junction and loop decks with a TL or NT card were refused.

/// A Y with a 300 Ω TL between its arms' midpoints. Kill criterion: under 2.2 % (FND-256; was 2 %) of
/// nec2c at 27N at 41, shrinking (was 1 % of nec2c on the same mesh). Measured 1.88 → 0.84 % against nec2c on the same mesh (18.201 −
/// j1862.9 / 17.321 − j1702.0).
#[test]
fn a_y_with_a_line_between_its_arms_converges_to_nec2c() {
    let deck = |n: u32| {
        let m = n / 2 + 1;
        format!(
            "{}TL 2 {m} 3 {m} 300 2.5\nEX 0 1 {} 0 1 0\n",
            y(n),
            (0.68 / 3.0 * f64::from(n)) as u32 + 1
        )
    };
    let feed = |n: u32| (0.68 / 3.0 * f64::from(n)) as u32 + 1;
    let e21 = rel(
        z_in(&deck(21), (1, feed(21))),
        Complex64::new(16.509, -1770.0),
    );
    let e41 = rel(
        z_in(&deck(41), (1, feed(41))),
        Complex64::new(16.272, -1650.6),
    );
    assert_converges("Y with a TL", e21, e41, 0.022);
}

/// Two 1 λ square loops 2.5 m apart, the second fed only through a 50 Ω phasing
/// line from the first's feed. The line moves the input from about 110 − j146 Ω
/// to 9.4 − j22, so a missing network cannot pass. Kill criterion: under 1 % at
/// 41, shrinking. Measured 1.54 → 0.83 %.
#[test]
fn two_loops_on_a_phasing_line_converge_to_nec2c() {
    let a = 5.278;
    let deck = |n: u32| {
        let lp = |t: u32, y: f64| {
            format!(
                "GW {t} {n} 0 {y} 0 {a} {y} 0 .001\nGW {} {n} {a} {y} 0 {a} {y} {a} .001\n\
                 GW {} {n} {a} {y} {a} 0 {y} {a} .001\nGW {} {n} 0 {y} {a} 0 {y} 0 .001\n",
                t + 1,
                t + 2,
                t + 3
            )
        };
        format!(
            "{}{}GE 0\nTL 1 {m} 5 {m} 50 3.0\nEX 0 1 {m} 0 1 0\n",
            lp(1, 0.0),
            lp(5, 2.5),
            m = n / 2 + 1
        )
    };
    let e21 = rel(z_in(&deck(21), (1, 11)), Complex64::new(9.3873, -21.997));
    let e41 = rel(z_in(&deck(41), (1, 21)), Complex64::new(9.3596, -21.951));
    assert_converges("two loops on a phasing line", e21, e41, 0.01);
}

/// FND-211: `solve_current_source_hallen` is documented to take a STAMPED
/// matrix, and a section-graph solve needs it unstamped with the loads as graph
/// columns. Its graph arm took the unstamped contract and rebuilt the deck's
/// loads, so a caller following the doc applied loads twice on a junction deck,
/// and Laplace loads were dropped. One entry cannot honour both contracts: it
/// refuses the graph deck by name, and `solve_hallen_routed` solves it.
#[test]
fn a_direct_current_source_call_on_a_graph_deck_is_refused() {
    let deck = nec_parser::parse(
        "CE\nGW 1 21 0 0 0 0 0 4 .001\nGW 2 21 -3 0 4 0 0 4 .001\nGW 3 21 0 0 4 3 0 4 .001\n\
         LD 0 2 1 1 100 2e-6 0\nEX 4 1 4 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n",
    )
    .expect("parses")
    .deck;
    let segs = build_geometry(&deck).expect("geometry");
    let z = assemble_z_matrix_with_ground(&segs, FREQ, &ground_model_from_deck(&deck));
    match nec_solver::solve_current_source_hallen(&deck, &segs, &z, FREQ) {
        Err(e @ nec_solver::CurrentSourceError::NeedsRoutedSolve) => {
            assert!(e.to_string().contains("solve_hallen_routed"), "{e}");
        }
        other => panic!("a graph deck must be refused by name, got {other:?}"),
    }
}
