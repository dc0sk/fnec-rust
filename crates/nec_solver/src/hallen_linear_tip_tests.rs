// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The current of a tip piece ([`crate::tip_current`], FND-529):
//!
//! - its table against this basis's own current on a wire whose pieces shrink toward the tip,
//!   which takes nothing from the table but in the last twentieth of a radius;
//! - the drawing against the function drawn, and at the piece's ends;
//! - dipoles against an exact tube, and what the drawing gains there;
//! - a pair of wires side by side, where a shape of the single wire could do harm.
//!
//! The elements of the drawn pieces are held to quadrature with those of all others, by the
//! tests of the rows.

use super::*;
use crate::tip_current::{current, draw};

const ONE: Complex64 = Complex64::new(1.0, 0.0);

/// The wires of `cards` in free space.
fn wires(cards: &str, f: f64) -> Vec<Segment> {
    let deck = nec_parser::parse(&format!("CE\n{cards}GE 0\nEN\n")).expect("parses");
    let segs = crate::build_geometry(&deck.deck).expect("geometry");
    crate::f15_like::assert_not_family_like(&deck.deck, &segs, &GroundModel::FreeSpace, f);
    segs
}

fn route(segs: &[Segment], f: f64) -> PathLinear<'_> {
    PathLinear::new(segs, &GroundModel::FreeSpace, f, &[]).expect("paths")
}

/// The route of parallel straight wires without the drawn pieces: the current goes from the
/// last midpoint to the tip in a straight line, as it did before FND-529.
fn with_straight_tips(segs: &[Segment], f: f64) -> PathLinear<'_> {
    let mut p = route(segs, f);
    assert!(p.nodes.is_empty() && p.corner.is_empty(), "straight wires");
    p.cols
        .iter_mut()
        .for_each(|c| c.retain(|e| e.0 < segs.len()));
    for (site, row) in &mut p.tips {
        *row = row_at(&site.obs, &p.sources, &p.cols, p.k);
    }
    p
}

/// The piece at the middle of segment `seg` of card `tag`: a wire's end segments are cut in
/// three.
fn at(segs: &[Segment], tag: u32, seg: u32) -> usize {
    crate::find_deck_segment(segs, tag, seg).expect("a deck segment")
}

/// The currents of `p` with the gaps `sources`.
fn currents(p: &PathLinear, sources: &[(usize, Complex64)]) -> Vec<Complex64> {
    p.solve(&p.matrix(), sources).expect("solves").currents
}

/// A dipole of `n` segments along z.
fn dipole(length: f64, radius: f64, n: usize, f: f64) -> Vec<Segment> {
    let h = length / 2.0;
    wires(&format!("GW 1 {n} 0 0 {} 0 0 {h} {radius}\n", -h), f)
}

/// The conductance of a [`dipole`] of 21 segments, in mS.
fn conductance(p: &PathLinear) -> f64 {
    let feed = at(&p.segs, 1, 11);
    1e3 * currents(p, &[(feed, ONE)])[feed].re
}

/// The table against the currents this basis finds where a dipole's tip pieces are halved
/// toward the tips down to a tenth of a radius, from 1 radius to 1000. The pieces there are
/// so short that a straight line between their midpoints is the current; the table enters in
/// the last twentieth of a radius only. One factor is free, taken near 30 radii.
#[test]
fn the_table_is_the_current_on_a_wire_with_graded_tips() {
    let (mut worst, mut seen) = (0.0_f64, (f64::MAX, 0.0_f64));
    for (length, radius, f) in [
        (5.0, 1e-4, 29.9e6),
        (5.0, 1e-3, 29.9e6),
        (5.0, 6e-3, 29.9e6),
        (20.0, 1e-3, 7.1e6),
        (5.0, 1e-3, 10.0e6),
    ] {
        let h = length / 21.0;
        let mut graded = Vec::new();
        let mut left = h;
        while left / 2.0 > 0.1 * radius {
            left /= 2.0;
            graded.push(left);
        }
        graded.push(left);
        let mut cards = String::new();
        let mut z = -length / 2.0;
        let inner = [(9.0 * h, 9), (h, 1), (9.0 * h, 9)];
        let tip = graded.iter().map(|&l| (l, 1));
        for (tag, (l, n)) in (tip.clone().rev()).chain(inner).chain(tip).enumerate() {
            cards += &format!(
                "GW {} {n} 0 0 {z:.12} 0 0 {:.12} {radius}\n",
                tag + 1,
                z + l
            );
            z += l;
        }
        let segs = wires(&cards, f);
        let i = currents(
            &route(&segs, f),
            &[(at(&segs, graded.len() as u32 + 2, 1), ONE)],
        );
        // From the tip: distance in radii, and the current over the table's.
        let over: Vec<(f64, f64)> = (0..segs.len())
            .filter(|&p| segs[p].end[2] + length / 2.0 < 0.5 * h * (1.0 + 1e-9))
            .map(|p| {
                let d = (segs[p].midpoint[2] + length / 2.0) / radius;
                (d, i[p].norm() / current(d))
            })
            .collect();
        let near_30 = |a: &&(f64, f64), b: &&(f64, f64)| {
            let off = |x: &&(f64, f64)| (x.0 / 30.0).ln().abs();
            off(a).total_cmp(&off(b))
        };
        let one = over.iter().min_by(near_30).expect("pieces").1;
        for (d, r) in over.iter().filter(|x| (1.0..1000.0).contains(&x.0)) {
            worst = worst.max((r / one - 1.0).abs());
            seen = (seen.0.min(*d), seen.1.max(*d));
        }
    }
    println!("the table is within {worst:.1e} from {seen:?} radii (tol 1e-2)");
    assert!(seen.0 < 1.5 && seen.1 > 800.0, "{seen:?}");
    assert!(worst < 1e-2, "{worst}");
}

/// The table is its derivation's, which no solver enters.
#[test]
fn the_table_is_the_scripts() {
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/tip-current-table.py"
    );
    let out = std::process::Command::new("python3")
        .args([script, "--check"])
        .output()
        .expect("python3 runs");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
}

/// Beyond the table, 131072 radii from the tip, the current goes on as between the last two
/// values: without a step, and within 1 % of the derivation's 201 798 at eight times that.
#[test]
fn the_current_goes_on_beyond_the_table() {
    let end = 131_072.0;
    let step = current(end * (1.0 + 1e-9)) / current(end * (1.0 - 1e-9)) - 1.0;
    assert!((0.0..1e-8).contains(&step), "{step:e}");
    let far = current(8.0 * end) / 201_797.7;
    assert!((far - 1.0).abs() < 0.01, "{far}");
}

/// What is drawn on a tip piece is the function it is drawn for: with the straight line it
/// adds up to `u(d)/u(h/2)` at every kink, it is zero at the piece's midpoint and at its
/// tip, the pieces cover the half without a gap, and they lie the other way round on a card
/// written from its tip.
#[test]
fn a_tips_drawing_is_the_function_from_the_midpoint_to_the_tip() {
    let mut worst = 0.0_f64;
    for (length, radius) in [(0.25, 1e-4), (0.25, 1e-3), (0.25, 0.025), (1e-3, 0.025)] {
        for at_end in [false, true] {
            // The first of the three pieces its end segment is cut in.
            let card = format!("GW 1 1 0 0 1 0 0 {} {radius}\n", 1.0 + 3.0 * length);
            let segs = [wires(&card, 24e6)[0].clone()];
            assert!((segs[0].length / length - 1.0).abs() < 1e-9);
            let mut cols = vec![HatColumn::new()];
            let drawn = draw(&segs, [(0, at_end)], &mut cols);
            assert_eq!(drawn.len(), cols[0].len());
            let tip = if at_end {
                segs[0].end[2]
            } else {
                segs[0].start[2]
            };
            let full = current(length / 2.0 / radius);
            let mut reached = length / 2.0;
            for (n, (d, (q, w))) in drawn.iter().zip(&cols[0]).enumerate() {
                assert_eq!((d.piece, *q), (0, 1 + n));
                let (mut z, mut w) = ([d.seg.start, d.seg.midpoint, d.seg.end], *w);
                if !at_end {
                    z.reverse();
                    w.reverse();
                }
                let from_tip = z.map(|p| (p[2] - tip).abs());
                assert!((from_tip[0] - reached).abs() < 1e-12, "a gap at {reached}");
                reached = from_tip[2];
                for (d, w) in from_tip.iter().zip(w) {
                    let line = d / (length / 2.0);
                    let want = current(d / radius) / full;
                    assert!((line + w - want).abs() < 1e-9, "at {d}: {w}");
                }
                // Between the kinks, where the drawing is straight; the last piece has the
                // root's end, which `SMALLEST` is chosen for.
                for i in (0..2).filter(|_| n + 1 < drawn.len()) {
                    let d = (from_tip[i] + from_tip[i + 1]) / 2.0;
                    let line = d / (length / 2.0) + (w[i] + w[i + 1]) / 2.0;
                    let want = current(d / radius) / full;
                    worst = worst.max((line - want).abs());
                }
                assert!(d.seg.length > 0.0 && d.seg.radius == radius);
            }
            assert!(reached < 1e-15, "the tip itself, {reached}");
            assert_eq!(drawn.len() == 1, length / 2.0 <= 0.3 * radius);
        }
    }
    println!("between its kinks the drawing is {worst:.1e} of the midpoint's current off");
    assert!(worst < 6e-3, "{worst}");
}

/// Dipoles of 21 pieces against the conductance of an exact tube with the same gap, by a
/// Galerkin solve that shares nothing with fnec (FND-529's review), on wire of 0.1 to 25 mm
/// radius. From 0.4 to 0.72 wavelengths within 0.25 % each, where straight tips are up to
/// 1.9 % off. A full wave long within 0.6 %; there straight tips are as good or up to 0.13
/// points better, so what is left there is not the tips'.
#[test]
fn a_dipole_has_an_exact_tubes_conductance() {
    // Length, frequency, radius, conductance in mS.
    let tubes = [
        (5.0, 29.9, 1e-4, 10.190_810),
        (5.0, 24.0, 1e-4, 0.379_138),
        (5.0, 36.0, 1e-4, 0.719_143),
        (7.2, 29.9, 1e-4, 0.280_211),
        (10.0, 29.9, 1e-4, 0.136_986),
        (5.0, 29.9, 0.001, 9.770_536),
        (5.0, 24.0, 0.001, 0.725_559),
        (5.0, 36.0, 0.001, 1.112_322),
        (7.2, 29.9, 0.001, 0.454_719),
        (10.0, 29.9, 0.001, 0.227_864),
        (5.0, 29.9, 0.006, 9.259_388),
        (5.0, 24.0, 0.006, 1.476_200),
        (5.0, 36.0, 0.006, 1.657_438),
        (7.2, 29.9, 0.006, 0.725_439),
        (10.0, 29.9, 0.006, 0.377_115),
        (5.0, 29.9, 0.025, 8.737_643),
        (5.0, 24.0, 0.025, 3.278_212),
        (5.0, 36.0, 0.025, 2.381_124),
        (7.2, 29.9, 0.025, 1.140_982),
        (10.0, 29.9, 0.025, 0.625_951),
    ];
    let mut straight_worst = 0.0_f64;
    for (length, mhz, radius, g) in tubes {
        let f = mhz * 1e6;
        let segs = dipole(length, radius, 21, f);
        let both = [route(&segs, f), with_straight_tips(&segs, f)];
        let [off, straight] = both.map(|p| 100.0 * (conductance(&p) / g - 1.0).abs());
        let what = format!("{length} m, {mhz} MHz, {radius} m");
        println!("{what}: {off:.2} %, straight tips {straight:.2} %");
        let most = if length == 10.0 { 0.6 } else { 0.25 };
        assert!(off < most, "{what}: {off} %");
        straight_worst = straight_worst.max(straight);
    }
    assert!(straight_worst > 1.5, "the tubes tell the two apart");
}

/// Two wires side by side driven against each other: the charge at their tips is a pair's,
/// not the single wire's the table is made for. What the drawing changes there is less than
/// 2 mm of wire at each end, at 6 mm between the wires and more.
#[test]
fn a_close_pair_moves_by_less_than_two_millimetres_an_end() {
    let f = 24e6;
    let pair = |half: f64, apart: f64| {
        let card = |tag, x| format!("GW {tag} 21 {x} 0 {} {x} 0 {half} 0.001\n", -half);
        wires(&(card(1, 0.0) + &card(2, apart)), f)
    };
    let x = |p: PathLinear| {
        let (a, b) = (at(&p.segs, 1, 11), at(&p.segs, 2, 11));
        (ONE / currents(&p, &[(a, ONE), (b, -ONE)])[a]).im
    };
    for apart in [0.006, 0.012, 0.03, 0.1] {
        let segs = pair(2.5, apart);
        let straight = x(with_straight_tips(&segs, f));
        let longer = x(with_straight_tips(&pair(2.501, apart), f)) - straight;
        let moved = (x(route(&segs, f)) - straight) / longer;
        println!("{apart} m apart: {moved:.2} mm an end");
        assert!((0.0..2.0).contains(&moved), "{apart} m: {moved} mm");
    }
}

/// The current in one wire from a gap in another is the current there from the same gap
/// here, to 0.1 % of itself on common pieces, at the tips too: the drawing is part of the
/// current's shape alone, which this point-matched solve does not weigh its rows by.
#[test]
fn a_gap_near_one_tip_is_heard_near_another_as_the_other_way_round() {
    let cards = "GW 1 21 0 0 -2.5 0 0 2.5 0.001\nGW 2 13 1.0 0.3 -1.2 1.9 0.8 1.7 0.001\n";
    let gaps = [(11, 7), (2, 7), (11, 12), (2, 12), (1, 13), (20, 2)];
    // The mesh the product solves, cut round each gap (FND-588): a card of no ohms marks it.
    let marks: String = gaps
        .iter()
        .map(|(a, b)| format!("LD 4 1 {a} {a} 0 0\nLD 4 2 {b} {b} 0 0\n"))
        .collect();
    let deck = nec_parser::parse(&format!("CE\n{cards}GE 0\n{marks}EN\n")).expect("parses");
    let segs = crate::build_port_geometry(&deck.deck, &[]).expect("geometry");
    let p = route(&segs, 29.9e6);
    let mut worst = 0.0_f64;
    for (a, b) in gaps {
        let (a, b) = (at(&segs, 1, a), at(&segs, 2, b));
        let there = currents(&p, &[(a, ONE)])[b];
        let back = currents(&p, &[(b, ONE)])[a];
        worst = worst.max((there - back).norm() / there.norm());
    }
    println!("one way against the other: {worst:.1e} (tol 1e-3)");
    assert!(worst < 1e-3, "{worst:e}");
}

/// What is drawn on a tip piece is that piece to the transverse term: it is no source of
/// its own section however the frame lies, it is one of any other, and it is no wire that
/// another ends at, though on wire of a micrometre's radius its pieces are shorter than the
/// distance within which two ends are one.
#[test]
fn a_drawn_piece_is_its_wires_and_no_neighbour() {
    use crate::hallen_session::{corner_sources, sources_with_tips, RunEnd};
    let cards = "GW 1 5 0 0 0 1 0 0 1e-6\nGW 2 5 0 0 0 0 0.6 0.8 1e-6\n";
    let segs = wires(cards, 30e6);
    let mut cols = vec![HatColumn::new(); segs.len()];
    let tip = segs.iter().position(|s| s.end[0] == 1.0).expect("a tip");
    let drawn = draw(&segs, [(tip, true)], &mut cols);
    for ground in [GroundModel::FreeSpace, GroundModel::PerfectConductor] {
        let sources = sources_with_tips(&segs, &drawn, &ground, 30e6);
        let bare = corner_sources(&segs, &ground, 30e6);
        let copies = sources.chunks(segs.len() + drawn.len());
        assert_eq!(copies.len(), bare.len() / segs.len());
        for (n, copy) in copies.enumerate() {
            for (s, b) in copy.iter().zip(&bare[n * segs.len()..][..segs.len()]) {
                let quiet = |s: &CornerSource| s.ends.map(|e| e == RunEnd::Quiet);
                assert_eq!(quiet(s), quiet(b), "piece {}", s.col);
            }
            for s in &copy[segs.len()..] {
                assert_eq!((s.piece, s.ends), (tip, [RunEnd::Quiet; 2]));
                let askew = [0.999_f64.sqrt(), 0.001_f64.sqrt(), 0.0];
                assert_eq!(s.acts_on(askew, &[tip]), s.image);
                assert!(s.acts_on(askew, &[0]), "another section's");
            }
        }
    }
}
