// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// PH9-CHK-002 (general junction case): a single physical conductor whose two arms
// meet at a degree-2 junction — start-to-start splits and bent inverted-V feeds —
// must solve to a physical impedance via the conductor-path Hallén solver.
//
// The unimpeachable gate is the split dipole: a λ/2 dipole cut at the feed into
// two wires that both *start* at the join is the identical antenna to the
// single-wire dipole, so it must recover the single-wire impedance exactly.
// (nec2c confirms the two models are the same antenna: 79.4 + j46.3 Ω for both.)

use nec_model::card::{Card, ExCard, GwCard};
use nec_model::deck::NecDeck;
use nec_solver::*;
use num_complex::Complex64;

const FREQ: f64 = 14.2e6;

fn ex0(tag: u32, seg: u32) -> ExCard {
    ExCard {
        excitation_type: 0,
        tag,
        segment: seg,
        i4: 0,
        voltage_real: 1.0,
        voltage_imag: 0.0,
        polarization_deg: 0.0,
        polarization_ratio: 0.0,
        theta_inc: 0.0,
        phi_inc: 0.0,
    }
}

/// Solve feedpoint impedance through the general conductor-path Hallén solver.
fn solve_z_paths(deck: &NecDeck, feed_tag: u32, feed_seg: u32) -> Complex64 {
    let segs = build_geometry(deck).unwrap();
    let z = assemble_z_matrix_with_ground(&segs, FREQ, &GroundModel::FreeSpace);
    let paths = build_conductor_paths(&segs).expect("supported degree-2 topology");
    let h = build_hallen_rhs_paths(deck, &segs, FREQ, &paths).unwrap();

    let mut path_of = vec![0usize; segs.len()];
    for (pi, p) in paths.iter().enumerate() {
        for &m in &p.segs {
            path_of[m] = pi;
        }
    }
    let free_ends = path_end_rows(&segs, &paths);
    let sol = solve_hallen_paths(
        &z,
        &h.rhs,
        &h.cos_vec,
        &h.sin_vec,
        &path_of,
        &free_ends,
        &BendLayout::default(),
    )
    .unwrap();
    let idx = segs
        .iter()
        .position(|s| s.tag == feed_tag && s.tag_index == feed_seg)
        .unwrap();
    Complex64::new(1.0, 0.0) / sol.currents[idx]
}

fn dipole_single() -> NecDeck {
    // 52 segments so a segment BOUNDARY sits at the feed, matching the 26+26 split
    // mesh (fed at seg 27, the boundary segment).
    let mut d = NecDeck::new();
    d.cards.push(Card::Gw(GwCard {
        tag: 1,
        segments: 52,
        start: [0.0, 0.0, -5.282],
        end: [0.0, 0.0, 5.282],
        radius: 0.001,
    }));
    d.cards.push(Card::Ex(ex0(1, 27)));
    d
}

#[test]
fn start_to_start_split_recovers_single_wire() {
    // Reference: the single-wire λ/2 dipole through the same path solver, same mesh.
    let z_single = solve_z_paths(&dipole_single(), 1, 27);

    // The same dipole split at the feed into two wires that BOTH start at the
    // origin (start-to-start). One arm is therefore traversed in reverse — the
    // exact case the collinear merge cannot handle. Fed at wire 1 segment 1.
    let mut split = NecDeck::new();
    split.cards.push(Card::Gw(GwCard {
        tag: 1,
        segments: 26,
        start: [0.0, 0.0, 0.0],
        end: [0.0, 0.0, 5.282],
        radius: 0.001,
    }));
    split.cards.push(Card::Gw(GwCard {
        tag: 2,
        segments: 26,
        start: [0.0, 0.0, 0.0],
        end: [0.0, 0.0, -5.282],
        radius: 0.001,
    }));
    split.cards.push(Card::Ex(ex0(1, 1)));
    let z_split = solve_z_paths(&split, 1, 1);

    assert!(
        z_split.re > 0.0,
        "split resistance must be positive (was -34.5 Ω before the fix): {z_split:.3}"
    );
    assert!(
        (z_split - z_single).norm() < 0.5,
        "start-to-start split {z_split:.3} must recover single wire {z_single:.3}"
    );
}

#[test]
fn bent_inverted_v_matches_nec2c_resistance() {
    // A near-resonant 30° inverted-V fed at the apex (both arms start at the top,
    // ~5.15 m each). nec2c: 57.7 - j4.3 Ω. Radiation resistance is the direction-
    // independent physical quantity, so we gate resistance tightly against nec2c
    // (within ~15%). Reactance is gated only for sanity (bounded, not the
    // -17 - j1283 Ω garbage produced before the fix): on this bent path fnec reads
    // +j12.86 against nec2c's -j4.29, a +17 Ω overshoot tracked as FND-158. (Before
    // FND-156 it read -j11.94 and the gap was blamed on a "systematic offset".)
    let mut vee = NecDeck::new();
    vee.cards.push(Card::Gw(GwCard {
        tag: 1,
        segments: 26,
        start: [0.0, 0.0, 5.0],
        end: [4.46, 0.0, 2.42],
        radius: 0.001,
    }));
    vee.cards.push(Card::Gw(GwCard {
        tag: 2,
        segments: 26,
        start: [0.0, 0.0, 5.0],
        end: [-4.46, 0.0, 2.42],
        radius: 0.001,
    }));
    vee.cards.push(Card::Ex(ex0(1, 1)));
    let z = solve_z_paths(&vee, 1, 1);

    // nec2c radiation resistance is 57.7 Ω; fnec gives 58.7 Ω (~2%; 55.5 before FND-156).
    assert!(
        (z.re - 57.7).abs() < 9.0,
        "inverted-V resistance must match nec2c 57.7 Ω within ~15%; got {z:.3}"
    );
    assert!(
        z.im.abs() < 60.0,
        "inverted-V near resonance must have bounded reactance; got {z:.3}"
    );
}

fn geom(cards: Vec<Card>) -> Vec<Segment> {
    let mut d = NecDeck::new();
    d.cards = cards;
    build_geometry(&d).unwrap()
}

/// The deck's own expansion, unsplit at free ends (FND-227).
fn deck_geom(cards: Vec<Card>) -> Vec<Segment> {
    let mut d = NecDeck::new();
    d.cards = cards;
    build_deck_geometry(&d).unwrap()
}

#[test]
fn single_wire_is_one_trivial_path() {
    // Tests the deck expansion's path indices, so the deck geometry (FND-227).
    let segs = deck_geom(vec![Card::Gw(GwCard {
        tag: 1,
        segments: 21,
        start: [0.0, 0.0, -5.0],
        end: [0.0, 0.0, 5.0],
        radius: 0.001,
    })]);
    let paths = build_conductor_paths(&segs).unwrap();
    assert_eq!(paths.len(), 1);
    assert!(paths[0].is_trivial(&segs));
    assert_eq!(paths[0].free_ends, (0, 20));
}

#[test]
fn collinear_end_to_start_is_one_trivial_path() {
    let segs = geom(vec![
        Card::Gw(GwCard {
            tag: 1,
            segments: 10,
            start: [0.0, 0.0, -5.0],
            end: [0.0, 0.0, 0.0],
            radius: 0.001,
        }),
        Card::Gw(GwCard {
            tag: 2,
            segments: 10,
            start: [0.0, 0.0, 0.0],
            end: [0.0, 0.0, 5.0],
            radius: 0.001,
        }),
    ]);
    let paths = build_conductor_paths(&segs).unwrap();
    assert_eq!(paths.len(), 1);
    assert!(
        paths[0].is_trivial(&segs),
        "collinear end-to-start reduces to a single wire"
    );
}

#[test]
fn start_to_start_is_one_nontrivial_path() {
    // Both wires start at the origin → one arm traversed in reverse (sign flip).
    // Tests the deck expansion's path segment counts, so the deck geometry (FND-227).
    let segs = deck_geom(vec![
        Card::Gw(GwCard {
            tag: 1,
            segments: 10,
            start: [0.0, 0.0, 0.0],
            end: [0.0, 0.0, 5.0],
            radius: 0.001,
        }),
        Card::Gw(GwCard {
            tag: 2,
            segments: 10,
            start: [0.0, 0.0, 0.0],
            end: [0.0, 0.0, -5.0],
            radius: 0.001,
        }),
    ]);
    let paths = build_conductor_paths(&segs).unwrap();
    assert_eq!(paths.len(), 1);
    assert!(
        !paths[0].is_trivial(&segs),
        "start-to-start requires a sign flip → non-trivial"
    );
    // Exactly one of the two arms is reversed.
    let flipped = paths[0].signs.iter().filter(|&&s| s < 0.0).count();
    assert_eq!(flipped, 10, "one 10-segment arm is traversed in reverse");
    // Free ends are the two physical tips (the +z tip and the -z tip).
    let (a, b) = paths[0].free_ends;
    assert!(
        (a == 9 && b == 19) || (a == 19 && b == 9),
        "free ends must be the two tips, got ({a}, {b})"
    );
}

#[test]
fn t_junction_is_unsupported() {
    // Three wires meeting at the origin (degree-3) — out of scope for this slice.
    let segs = geom(vec![
        Card::Gw(GwCard {
            tag: 1,
            segments: 5,
            start: [0.0, 0.0, 0.0],
            end: [5.0, 0.0, 0.0],
            radius: 0.001,
        }),
        Card::Gw(GwCard {
            tag: 2,
            segments: 5,
            start: [0.0, 0.0, 0.0],
            end: [-5.0, 0.0, 0.0],
            radius: 0.001,
        }),
        Card::Gw(GwCard {
            tag: 3,
            segments: 5,
            start: [0.0, 0.0, 0.0],
            end: [0.0, 0.0, 5.0],
            radius: 0.001,
        }),
    ]);
    assert!(
        build_conductor_paths(&segs).is_none(),
        "degree-3 T/Y junction must fall back (return None)"
    );
}

#[test]
fn classify_supported_topologies_return_none() {
    // Every geometry that build_conductor_paths accepts is "supported" → None.
    let single = geom(vec![Card::Gw(GwCard {
        tag: 1,
        segments: 21,
        start: [0.0, 0.0, -5.0],
        end: [0.0, 0.0, 5.0],
        radius: 0.001,
    })]);
    assert_eq!(classify_unsupported_topology(&single), None);

    let start_to_start = geom(vec![
        Card::Gw(GwCard {
            tag: 1,
            segments: 10,
            start: [0.0, 0.0, 0.0],
            end: [0.0, 0.0, 5.0],
            radius: 0.001,
        }),
        Card::Gw(GwCard {
            tag: 2,
            segments: 10,
            start: [0.0, 0.0, 0.0],
            end: [0.0, 0.0, -5.0],
            radius: 0.001,
        }),
    ]);
    assert_eq!(classify_unsupported_topology(&start_to_start), None);
}

#[test]
fn classify_tee_junction_is_high_degree() {
    let segs = geom(vec![
        Card::Gw(GwCard {
            tag: 1,
            segments: 5,
            start: [0.0, 0.0, 0.0],
            end: [5.0, 0.0, 0.0],
            radius: 0.001,
        }),
        Card::Gw(GwCard {
            tag: 2,
            segments: 5,
            start: [0.0, 0.0, 0.0],
            end: [-5.0, 0.0, 0.0],
            radius: 0.001,
        }),
        Card::Gw(GwCard {
            tag: 3,
            segments: 5,
            start: [0.0, 0.0, 0.0],
            end: [0.0, 0.0, 5.0],
            radius: 0.001,
        }),
    ]);
    assert_eq!(
        classify_unsupported_topology(&segs),
        Some(UnsupportedTopology::HighDegreeJunction)
    );
}

#[test]
fn classify_square_loop_is_closed_loop() {
    // Four wires forming a closed square (all degree-2 nodes, no free end).
    let h = 2.639;
    let s = 5.278;
    let segs = geom(vec![
        Card::Gw(GwCard {
            tag: 1,
            segments: 6,
            start: [-h, 0.0, 0.0],
            end: [h, 0.0, 0.0],
            radius: 0.001,
        }),
        Card::Gw(GwCard {
            tag: 2,
            segments: 6,
            start: [h, 0.0, 0.0],
            end: [h, 0.0, s],
            radius: 0.001,
        }),
        Card::Gw(GwCard {
            tag: 3,
            segments: 6,
            start: [h, 0.0, s],
            end: [-h, 0.0, s],
            radius: 0.001,
        }),
        Card::Gw(GwCard {
            tag: 4,
            segments: 6,
            start: [-h, 0.0, s],
            end: [-h, 0.0, 0.0],
            radius: 0.001,
        }),
    ]);
    assert!(
        build_conductor_paths(&segs).is_none(),
        "loop must fall back"
    );
    assert_eq!(
        classify_unsupported_topology(&segs),
        Some(UnsupportedTopology::ClosedLoop)
    );
}

/// FND-167. A BENT end-to-start chain is not a trivial path: it must take the
/// conductor-path basis. `is_trivial` checked only that the signs were +1 and
/// the segments contiguous, so the usual way to write an inverted-V counted as
/// "straight", took the plain per-wire basis with a pairwise junction row, and
/// solved to -20.911 - j1274.572 Ω.
///
/// Gated two ways. The identity needs no reference: the same antenna written
/// start-to-start (apex first on both wires), fed on the same segment next to
/// the apex, is the same problem. And nec2c 1.3.1 gives 86.786 + j197.230 Ω for
/// BOTH spellings (captured 2026-09-27).
#[test]
fn a_bent_end_to_start_chain_takes_the_path_basis() {
    let z_in = |text: &str, feed: (u32, u32)| {
        let deck = nec_parser::parse(text).expect("parses").deck;
        let segs = build_geometry(&deck).expect("geometry");
        let mut z = assemble_z_matrix_with_ground(&segs, 14.2e6, &ground_model_from_deck(&deck));
        let routed = solve_hallen_routed(
            &deck,
            &segs,
            &mut z,
            14.2e6,
            &[],
            nec_solver::HallenBasis::Pulse,
        )
        .expect("solves");
        let idx = segs
            .iter()
            .position(|s| s.tag == feed.0 && s.tag_index == feed.1)
            .expect("feed segment");
        (
            Complex64::new(1.0, 0.0) / routed.source_current(idx),
            routed.route.paths,
        )
    };
    let tail = "GE 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let (end_to_start, paths) = z_in(
        &format!(
            "CE\nGW 1 21 -5 0 0 0 0 3 .001\nGW 2 21 0 0 3 5 0 0 .001\nEX 0 1 21 0 1 0\n{tail}"
        ),
        (1, 21),
    );
    assert!(paths, "a bent chain must take the conductor-path basis");
    let (start_to_start, _) = z_in(
        &format!("CE\nGW 1 21 0 0 3 -5 0 0 .001\nGW 2 21 0 0 3 5 0 0 .001\nEX 0 1 1 0 1 0\n{tail}"),
        (1, 1),
    );
    assert!(
        (end_to_start - start_to_start).norm() < 1e-9 * start_to_start.norm(),
        "end-to-start {end_to_start} vs start-to-start {start_to_start}"
    );
    // The band is the discretisation error, measured converging: with the bend
    // modelled (FND-162 stage 1b) this deck is 4.0 % from nec2c at 21 segments
    // per arm, 3.0 % at 41 and 2.5 % at 81. (Before the bend rows it read 0.7 %
    // here and DIVERGED under refinement — two errors cancelling at one mesh.)
    let nec2c = Complex64::new(86.786, 197.230);
    assert!(
        (end_to_start - nec2c).norm() / nec2c.norm() < 0.05,
        "{end_to_start:.3}, nec2c {nec2c}"
    );
}
