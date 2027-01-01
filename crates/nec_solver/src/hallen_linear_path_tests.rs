// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The linear basis on a bent conductor path (FND-504/505, PR 8 spec §7, §10): the
//! basis's properties in arc length, one function for every kind of row, and the nudge
//! through collinearity. Every deck solved here is one the spec's §8.4 clears, and
//! [`solve`] asks the content guard first: a deck like the gate's bent families is
//! registered (P8) and is not solved by a test.

use super::*;
use crate::HallenBasis;

const F: f64 = 14e6;

fn segments(gws: &str) -> Vec<Segment> {
    let text = format!("CE\n{gws}GE 0\nEN\n");
    let deck = nec_parser::parse(&text).expect("parses").deck;
    crate::build_geometry(&deck).expect("geometry")
}

/// The feed impedance of `gws` fed at `(tag, segment)`, in `basis`.
fn solve(gws: &str, (tag, seg): (u32, u32), basis: HallenBasis) -> Complex64 {
    let text = format!("CE\n{gws}GE 0\nEX 0 {tag} {seg} 0 1 0\nFR 0 1 0 0 14 0\nEN\n");
    let deck = nec_parser::parse(&text).expect("parses").deck;
    let segs = crate::build_geometry(&deck).expect("geometry");
    if basis == HallenBasis::Linear {
        crate::f15_like::assert_not_family_like(&deck, &segs, &crate::GroundModel::FreeSpace, F);
    }
    let zero = vec![Complex64::new(0.0, 0.0); segs.len()];
    let mut z = crate::assemble_z_matrix(&segs, F);
    let r = crate::solve_hallen_routed(&deck, &segs, &mut z, F, &zero, basis).expect("solves");
    assert_eq!(r.basis, basis);
    let feed = crate::find_deck_segment(&segs, tag, seg).expect("a deck segment");
    Complex64::new(1.0, 0.0) / r.currents[feed]
}

/// The identity deck of the spec's §8.4 (run 5): 0.21, 0.33 and 0.17 λ, bends of 50°
/// and, out of plane, 125°, the middle card written backwards.
fn identity_deck() -> String {
    crate::hallen_session::linear_port_tests::identity_gws()
}

/// Three sections, each of unequal pieces, two cards written backwards and the cards
/// out of order: 40° and 100° bends.
fn uneven_chain() -> Vec<Segment> {
    let at = |p: [f64; 3], l: f64, t: [f64; 3]| [0, 1, 2].map(|i| p[i] + l * t[i]);
    let (s, c) = 40.0_f64.to_radians().sin_cos();
    let t = [s, 0.0, c];
    let p0 = [0.0, 0.0, -2.0];
    let p1 = [0.0, 0.0, -0.4];
    let p2 = [0.0; 3];
    let p3 = at(p2, 1.3, t);
    let p4 = at(p3, 0.35, t);
    let (s, c) = 100.0_f64.to_radians().sin_cos();
    let p5 = at(p4, 1.1, [c * t[0], s, c * t[2]]);
    let gw = |tag: u32, n: u32, a: [f64; 3], b: [f64; 3]| {
        format!(
            "GW {tag} {n} {:.15} {:.15} {:.15} {:.15} {:.15} {:.15} 0.001\n",
            a[0], a[1], a[2], b[0], b[1], b[2]
        )
    };
    segments(
        &[
            gw(1, 3, p3, p2),
            gw(2, 4, p0, p1),
            gw(3, 1, p3, p4),
            gw(4, 1, p2, p1),
            gw(5, 5, p4, p5),
        ]
        .concat(),
    )
}

/// The path-frame value at arc length `s` of the column of piece `j`, 1 A along the
/// walk at its midpoint, on the piece at position `i`.
fn phi_on(segs: &[Segment], p: &PathLinear, i: usize, j: usize, s: f64) -> f64 {
    let path = &p.paths()[0];
    let sign_j = path.signs[path.segs.iter().position(|&m| m == j).expect("on the path")];
    let m = path.segs[i];
    let Some((_, w)) = p.cols[j].iter().find(|(q, _)| *q == m) else {
        return 0.0;
    };
    // Along the piece's own sense, −1 at its start and 1 at its end.
    let u = path.signs[i] * (s - path.s_mid[i]) / (0.5 * segs[m].length);
    let own = if u <= 0.0 {
        w[1] + (w[0] - w[1]) * -u
    } else {
        w[1] + (w[2] - w[1]) * u
    };
    own * path.signs[i] * sign_j
}

/// A2: on a bent, partly reversed, unequal chain the hats sum to one between the end
/// midpoints, reproduce the arc length, are one at their own midpoint and zero at every
/// other, are continuous at every piece boundary, bends included, and are zero at both
/// tips.
#[test]
fn the_hats_are_the_interpolant_in_arc_length_across_every_bend() {
    let segs = uneven_chain();
    let p = PathLinear::new(&segs, &GroundModel::FreeSpace, F, &[]).expect("one path");
    let path = &p.paths()[0];
    let n = path.segs.len();
    assert_eq!(p.section_of.iter().max(), Some(&2), "three sections");
    assert!(path.signs.iter().any(|s| *s < 0.0) && path.signs.iter().any(|s| *s > 0.0));
    let half = |i: usize| 0.5 * segs[path.segs[i]].length;
    let (lo, hi) = (path.s_mid[0], path.s_mid[n - 1]);
    let mut worst = [0.0_f64; 4];
    for i in 0..n {
        for q in 0..=20 {
            let s = path.s_mid[i] + half(i) * (f64::from(q) / 10.0 - 1.0);
            if s < lo || s > hi {
                continue;
            }
            let phi: Vec<f64> = (0..n)
                .map(|j| phi_on(&segs, &p, i, path.segs[j], s))
                .collect();
            let one: f64 = phi.iter().sum();
            let arc: f64 = phi.iter().zip(&path.s_mid).map(|(f, x)| f * x).sum();
            worst[0] = worst[0].max((one - 1.0).abs());
            worst[1] = worst[1].max((arc - s).abs());
        }
        for j in 0..n {
            let want = if i == j { 1.0 } else { 0.0 };
            let got = phi_on(&segs, &p, i, path.segs[j], path.s_mid[i]);
            worst[2] = worst[2].max((got - want).abs());
            if i + 1 < n {
                let node = path.s_mid[i] + half(i);
                let before = phi_on(&segs, &p, i, path.segs[j], node);
                let after = phi_on(&segs, &p, i + 1, path.segs[j], node);
                worst[3] = worst[3].max((before - after).abs());
            }
        }
    }
    println!(
        "A2: unity {:.1e}, arc length {:.1e}, nodal {:.1e}, continuity {:.1e} (tol 1e-12)",
        worst[0], worst[1], worst[2], worst[3]
    );
    assert!(worst.iter().all(|w| *w < 1e-12), "{worst:?}");
    for (i, side) in [(0, -1.0), (n - 1, 1.0)] {
        for &j in &path.segs {
            let tip = phi_on(&segs, &p, i, j, path.s_mid[i] + side * half(i));
            assert!(tip.abs() < 1e-12, "piece {j} at the tip: {tip}");
        }
    }
}

/// A4: the functions the tip and node rows are formed by, called at a midpoint, return
/// that midpoint's assembled row, transverse term and vectors, bit for bit.
#[test]
fn every_kind_of_row_is_the_midpoint_rows_functions_on_a_bent_path() {
    for segs in [segments(&identity_deck()), uneven_chain()] {
        let p = PathLinear::new(&segs, &GroundModel::FreeSpace, F, &[]).expect("one path");
        let z = p.matrix();
        let sources = vec![
            (6, Complex64::new(1.0, 0.0)),
            (2, Complex64::new(0.3, -0.2)),
        ];
        let v = p.midpoint_vectors(&sources);
        let bits = |c: Complex64| (c.re.to_bits(), c.im.to_bits());
        let mut corner = vec![vec![Complex64::new(0.0, 0.0); segs.len()]; segs.len()];
        for &(i, j, x) in p.corner() {
            corner[i][j] = x;
        }
        let starts =
            crate::hallen_session::section_starts(&segs, &p.paths()[0], crate::HallenBasis::Linear);
        assert_eq!(starts.len(), 4, "three sections");
        let mut checked = 0;
        for x in 0..3 {
            let pieces = starts[x]..starts[x + 1];
            let ends = section_ends(&segs, &p.paths()[0], 0, &p.section_of, &starts, x);
            for i in pieces.clone() {
                let m = p.paths()[0].segs[i];
                // A tip's site, moved to the midpoint and written along the walk.
                let sign = p.paths()[0].signs[i];
                let at = Site {
                    obs: Observer {
                        point: segs[m].midpoint,
                        dir: segs[m].direction,
                        radius: segs[m].radius,
                    },
                    section: x,
                    conductor: 0,
                    s: p.paths()[0].s_mid[i],
                    sign,
                    length: segs[m].length,
                };
                for (j, e) in row_at(&at.obs, &p.sources, &p.cols, p.k).iter().enumerate() {
                    assert_eq!(bits(*e), bits(z.get(m, j)), "Z ({m}, {j})");
                }
                let (c, sn, r) = p.sample(&at, &sources);
                assert_eq!(c.to_bits(), v.cos_vec[m].to_bits(), "cos {m}");
                assert_eq!(sn.to_bits(), v.sin_vec[m].to_bits(), "sin {m}");
                assert_eq!(bits(r), bits(v.rhs[m]), "rhs {m}");
                // The transverse term, as the last target of the section's pass.
                let mut targets = ends.targets(&p.paths()[0], &pieces, &p.midpoints);
                targets.push(ends.target(&at));
                let own = &p.paths()[0].segs[pieces.clone()];
                let (rows, _) =
                    section_corner(&p.sources, &p.cols, &ends.frame, own, p.k, &targets)
                        .expect("a bent path has the term");
                for (j, e) in rows.last().expect("a row").iter().enumerate() {
                    // An entry that is zero is not in the list.
                    let want = if e.norm() > 0.0 {
                        checked += 1;
                        e * sign
                    } else {
                        Complex64::new(0.0, 0.0)
                    };
                    assert_eq!(bits(want), bits(corner[m][j]), "Q ({m}, {j})");
                }
            }
        }
        assert!(checked > 100, "{checked} entries of the transverse term");
    }
}

/// The wires a row sums over, written from the physics: the pieces and, with a
/// reflection coefficient, their images as current-carrying wires. A current `J` at height
/// `z` has the image `Γ·(−Jx, −Jy, Jz)` at `−z`, so the image of a piece runs from its
/// mirrored end to its mirrored start and carries `+Γ` times the current, its hat's two
/// ends exchanged. The product writes the same image the other way round, from mirrored
/// start to mirrored end with `−Γ`. Each entry: the pieces, whether ends are exchanged,
/// the coefficient.
pub(super) fn copies(
    segs: &[Segment],
    gamma: Option<Complex64>,
) -> Vec<(Vec<Segment>, bool, Complex64)> {
    let mut out = vec![(segs.to_vec(), false, Complex64::new(1.0, 0.0))];
    if let Some(g) = gamma {
        let under = |p: [f64; 3]| [p[0], p[1], -p[2]];
        let image = |s: &Segment| Segment {
            start: under(s.end),
            end: under(s.start),
            midpoint: under(s.midpoint),
            direction: [-s.direction[0], -s.direction[1], s.direction[2]],
            ..s.clone()
        };
        out.push((segs.iter().map(image).collect(), true, g));
    }
    out
}

/// The pieces the columns' entries number: the wires', then those drawn on their tips
/// ([`crate::tip_current`]), without an image.
pub(super) fn all_pieces(sources: &[CornerSource]) -> Vec<Segment> {
    let real = sources.iter().filter(|s| !s.image);
    real.map(|s| s.seg.clone()).collect()
}

/// A piece's `[start, midpoint, end]` weights on a copy of it.
pub(super) fn weights_on(w: [f64; 3], exchanged: bool) -> [f64; 3] {
    if exchanged {
        [w[2], w[1], w[0]]
    } else {
        w
    }
}

/// The transverse term of the section of `frame` at `reach` from its reference node, for
/// every column, over the ground of `gamma` ([`copies`]): `∫ F(s″) cos k(s − s″) ds″`, and
/// the same with the sine, by panels growing from both ends: the term peaks within a
/// radius or so of a bend. Shares only the integrand (`hat_f_n`) with the product, and not
/// the end terms, here at every end of every piece, which cancel where a wire runs straight
/// on (FND-547); at reach 0 there is nothing to integrate.
pub(super) fn transverse_by_quadrature(
    p: &PathLinear,
    gamma: Option<Complex64>,
    frame: &SectionFrame,
    reach: f64,
    radius: f64,
) -> [Vec<Complex64>; 2] {
    let copies = copies(&all_pieces(&p.sources), gamma);
    // From both ends inwards: at a bend the next section's pieces peak too.
    let mut cuts = vec![0.0, reach];
    // From far inside the radius: the integrand grows as a logarithm toward a bend.
    let mut t = 2.5e-13_f64;
    while t < reach / 2.0 {
        cuts.extend([t, reach - t]);
        t = (t * 1.4).min(t + 0.05);
    }
    let along = frame.tan.map(|x| frame.dir * x);
    for s in copies.iter().flat_map(|c| &c.0) {
        cuts.extend(crate::ring::reference::ring_cuts(
            frame.pt, along, s, radius,
        ));
    }
    cuts.retain(|t| (0.0..=reach).contains(t));
    cuts.sort_by(f64::total_cmp);
    // The pieces of one wire have one line.
    cuts.dedup_by(|b, a| *b - *a < 1e-13);
    let zero = vec![Complex64::new(0.0, 0.0); p.segs.len()];
    let mut want = [zero.clone(), zero];
    for c in cuts.windows(2) {
        let (mid, half) = ((c[0] + c[1]) / 2.0, (c[1] - c[0]) / 2.0);
        for (u, w) in crate::matrix::GL_N8.iter().zip(&crate::matrix::GL_W8) {
            let t = mid + half * u;
            let at = [0, 1, 2].map(|i| frame.pt[i] + frame.dir * t * frame.tan[i]);
            // The sine's argument and the step both change sign with the side.
            let (sin, cos) = (p.k * (reach - t)).sin_cos();
            let kernels = [frame.dir * half * w * cos, half * w * sin];
            for (segs, exchanged, g) in &copies {
                for (j, col) in p.cols.iter().enumerate() {
                    for &(q, weights) in col {
                        let mut unit = crate::ring::reference::end_terms(at, &segs[q], radius, p.k);
                        if !crate::corner::parallel(
                            frame.tan,
                            &segs[q],
                            crate::hallen_session::SLIGHT_TURN,
                        ) {
                            let f = crate::corner::hat_f_n(at, frame.tan, &segs[q], p.k, radius);
                            (0..3).for_each(|i| unit[i] += f[i]);
                        }
                        let f = crate::corner::weighted(&unit, weights_on(weights, *exchanged)) * g;
                        want[0][j] += f * kernels[0];
                        want[1][j] += f * kernels[1];
                    }
                }
            }
        }
    }
    want
}

/// A5, the tip rows: what each carries beyond its elements is its section's transverse
/// term, `∫ F(s″) cos k(s − s″) ds″` from the bend to the tip, here by a quadrature that
/// shares only the integrand (`hat_f_n`) with the product. The residual tests rebuild the
/// row through the product and cannot see a term both leave out: with it gone from the
/// two tip rows alone they stay green, and R3b's Z moves by 13 Ω.
#[test]
fn a_tip_row_carries_the_transverse_term_from_the_bend_to_the_tip() {
    let mut worst = 0.0_f64;
    // A bend of 2e-5 rad, whose sources only this basis' tolerance sees (FND-514). And three
    // sides at 45° in 1 cm wire: the pieces far from a section still have their ring's end in
    // it, two radii from their line, and a pass without a cut there was 1e-5 off (FND-575).
    let sides =
        "GW 1 5 0 0 0 0 0 1 0.01\nGW 2 5 0 0 1 0.7 0 1.7 0.01\nGW 3 5 0.7 0 1.7 1.7 0 1.7 0.01\n";
    // At a slight bend the end terms and the rest cancel to 2e-8 of the row, which is then
    // what the error is taken of: without its sources the term is the end terms alone.
    for (segs, slight) in [
        (segments(&identity_deck()), false),
        (uneven_chain(), false),
        (segments(&nudged(2e-5, false)), true),
        (segments(sides), false),
    ] {
        let p = PathLinear::new(&segs, &GroundModel::FreeSpace, F, &[]).expect("one path");
        let starts =
            crate::hallen_session::section_starts(&segs, &p.paths()[0], crate::HallenBasis::Linear);
        for (x, (tip, row)) in [0, starts.len() - 2].into_iter().zip(&p.tips) {
            let ends = section_ends(&segs, &p.paths()[0], 0, &p.section_of, &starts, x);
            let (frame, reach) = (ends.frame, ends.target(tip).0);
            let [want, _] = transverse_by_quadrature(&p, None, &frame, reach, tip.obs.radius);
            let bare = row_at(&tip.obs, &p.sources, &p.cols, p.k);
            let scale = want.iter().map(|w| w.norm()).fold(0.0, f64::max);
            let bare_scale = bare.iter().map(|b| b.norm()).fold(0.0, f64::max);
            assert!(slight || scale > 1e-3 * bare_scale);
            let scale = if slight { bare_scale } else { scale };
            for ((e, b), w) in row.iter().zip(&bare).zip(&want) {
                worst = worst.max((e - b - w).norm() / scale);
            }
        }
    }
    println!("A5 tip rows' transverse term: {worst:.1e} of its largest entry (tol 1e-9)");
    assert!(worst < 1e-9, "{worst:e}");
}

/// R1's wire with its upper 7 segments turned by `theta` in the x–z plane, 14 below.
pub(super) fn nudged(theta: f64, reversed: bool) -> String {
    const NODE: f64 = 1.784_478_933_333;
    const UPPER: f64 = 3.568_957_866_667;
    let (x, z) = (UPPER * theta.sin(), NODE + UPPER * theta.cos());
    let upper = if reversed {
        format!("{x:.15} 0 {z:.15} 0 0 {NODE:.12}")
    } else {
        format!("0 0 {NODE:.12} {x:.15} 0 {z:.15}")
    };
    format!("GW 1 14 0 0 -5.3534368 0 0 {NODE:.12} 0.001\nGW 2 7 {upper} 0.001\n")
}

/// A7, PR 8 spec §7: the wire bent through collinearity, two feeds.
///
/// - N1: below the angle at which the solve sees two sections, Z does not move.
/// - N2: it does not step where the second section appears. The pulse basis does, by
///   0.111 and 0.553 Ω, and is asserted to: the clause can fail.
/// - N3: from there to 0.03 rad it is never further from the straight wire than the
///   pulse basis is.
/// - N4: a bend to either side, and the upper card written from its tip, answer alike.
/// - N5: printed, not judged: 0.1 rad, and the bend's own effect in both bases.
#[test]
fn a_vanishing_bend_is_the_straight_wire() {
    const ANGLES: [f64; 15] = [
        1e-7, 5e-7, 9e-7, 1.1e-6, 2e-6, 1e-5, 4e-5, 5e-5, 1e-4, 3e-4, 1e-3, 3e-3, 1e-2, 3e-2, 0.1,
    ];
    for (feed, pulse_step) in [((1, 11), 0.111), ((1, 14), 0.553)] {
        let lin = |t: f64, rev: bool| solve(&nudged(t, rev), feed, HallenBasis::Linear);
        let pulse = |t: f64| solve(&nudged(t, false), feed, HallenBasis::Pulse);
        let (l0, p0) = (lin(0.0, false), pulse(0.0));
        if feed == (1, 11) {
            // Known pass: two collinear cards are R1, the route table's recorded value.
            let r1 = Complex64::new(79.334_628_429_009_48, 45.497_182_930_375_33);
            println!("theta = 0 against R1: {:.2e} Ω", (l0 - r1).norm());
            assert!((l0 - r1).norm() < 1e-5, "{l0} against R1's {r1}");
        }
        let tol4 = |z: Complex64| 1e-6 + 1e-9 * z.norm();
        let mut n4 = (l0 - lin(0.0, true)).norm();
        assert!(n4 <= tol4(l0), "N4 at 0: {n4:e}");
        let mut l = Vec::new();
        let mut p = Vec::new();
        for t in ANGLES {
            let z = lin(t, false);
            for other in [lin(-t, false), lin(t, true), lin(-t, true)] {
                let apart = (z - other).norm();
                assert!(apart <= tol4(z), "N4 {feed:?} at {t:e}: {apart:e} Ω");
                n4 = n4.max(apart);
            }
            println!(
                "{feed:?} theta {t:7.1e}: D linear {:.3e}, pulse {:.3e} Ω",
                (z - l0).norm(),
                (pulse(t) - p0).norm()
            );
            l.push(z);
            p.push(pulse(t));
        }
        let at = |t: f64| ANGLES.iter().position(|a| *a == t).expect("in the series");
        let n1 = (0..=at(4e-5))
            .map(|i| (l[i] - l0).norm())
            .fold(0.0, f64::max);
        let step = |z: &[Complex64]| (z[at(5e-5)] - z[at(4e-5)]).norm();
        println!(
            "{feed:?} N1 {n1:.2e}, N2 {:.2e} (pulse {:.4}), N4 {n4:.2e} Ω",
            step(&l),
            step(&p)
        );
        for t in [1e-3, 1e-2, 3e-2, 0.1] {
            let bend = |z: &[Complex64]| (z[at(t)] - z[at(5e-5)]).norm();
            println!(
                "{feed:?} N5 the bend's effect at {t:.0e}: linear {:.4e}, pulse {:.4e} Ω, ratio {:.3}",
                bend(&l),
                bend(&p),
                bend(&l) / bend(&p)
            );
        }
        assert!(n1 <= 1e-5, "N1 {feed:?}: {n1:e} Ω");
        assert!(step(&l) <= 1e-5, "N2 {feed:?}: {:e} Ω", step(&l));
        assert!(
            step(&p) > 1e-5 && (step(&p) - pulse_step).abs() < 2e-3,
            "N2 on the pulse basis is its known step: {}",
            step(&p)
        );
        for i in at(5e-5)..=at(3e-2) {
            let (dl, dp) = ((l[i] - l0).norm(), (p[i] - p0).norm());
            assert!(
                dl <= dp,
                "N3 {feed:?} at {:e}: {dl} against {dp}",
                ANGLES[i]
            );
        }
    }
}

/// T1 of FND-515 for this basis, on `hallen_curved_tests`' random curves: both nodes of
/// every section lie on its frame's line, and the pieces of a section are no sources of
/// its transverse term. A column whose hat lies wholly inside a section has therefore no
/// entry in that section's rows, at its midpoints, at a tip or at its far node.
#[test]
fn t1_a_curved_paths_sections_meet_their_nodes_and_leave_themselves_out() {
    use crate::hallen_session::curved_tests as curve;
    let (mut turned_frames, mut own_off_frame, mut inside) = (0, 0, 0);
    for seed in 0..5 {
        let segs = curve::random_chain(seed);
        let p = PathLinear::new(&segs, &GroundModel::FreeSpace, curve::F_HZ, &[])
            .expect("sections of two pieces");
        let path = &p.paths()[0];
        let starts = crate::hallen_session::section_starts(&segs, path, crate::HallenBasis::Linear);
        curve::check_cuts(
            &curve::walk(&segs, path),
            &starts,
            crate::HallenBasis::Linear,
            &mut curve::Seen::default(),
        );
        for x in 0..starts.len() - 1 {
            let frame = section_ends(&segs, path, 0, &p.section_of, &starts, x).frame;
            let site = |i, side| site_at(&segs, path, 0, &p.section_of, i, side).obs;
            let ends = [site(starts[x], -1.0), site(starts[x + 1] - 1, 1.0)];
            for q in ends {
                let off = curve::off_line(q.point, frame.pt, frame.tan);
                assert!(
                    off <= 1e-4 * 0.001,
                    "seed {seed} section {x}: {off:e} m off"
                );
            }
            turned_frames += usize::from(frame.tan != ends[0].dir);
            own_off_frame += path.segs[starts[x]..starts[x + 1]]
                .iter()
                .filter(|&&m| {
                    let within = crate::hallen_session::SLIGHT_TURN;
                    !crate::corner::parallel(frame.tan, &segs[m], within)
                })
                .count();
        }
        // The section a column's hat lies wholly inside, if any.
        let home: Vec<Option<usize>> = p
            .cols
            .iter()
            .map(|c| {
                let section = |e: &(usize, [f64; 3])| p.section_of[p.sources[e.0].piece];
                let x = section(&c[0]);
                c.iter().all(|e| section(e) == x).then_some(x)
            })
            .collect();
        for &(m, j, _) in p.corner() {
            assert_ne!(home[j], Some(p.section_of[m]), "seed {seed}: ({m}, {j})");
        }
        for (site, row) in &p.tips {
            let bare = row_at(&site.obs, &p.sources, &p.cols, p.k);
            for j in (0..segs.len()).filter(|&j| home[j] == Some(site.section)) {
                inside += 1;
                assert_eq!(row[j], bare[j], "seed {seed}: a tip, column {j}");
            }
        }
        for node in p.nodes.iter().step_by(2) {
            let before = node.terms[0].0;
            for j in (0..segs.len()).filter(|&j| home[j] == Some(before)) {
                inside += 1;
                assert_eq!(node.row[j].norm(), 0.0, "seed {seed}: a node, column {j}");
            }
        }
    }
    println!("T1 linear: frames turned {turned_frames}, own pieces off their frame {own_off_frame}, {inside} columns inside");
    // Off by this basis' own tolerance: without the rule that leaves them out these pieces
    // would act on their own section.
    assert!(turned_frames > 20 && own_off_frame > 0 && inside > 300);
}
