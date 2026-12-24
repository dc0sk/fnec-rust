// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The one factorisation of a linear route (FND-504/505, PR 10a) on antennas:
//! [`LinearRoute::factor`] and the drives its factors answer. `factored_tests.rs` has the
//! elimination itself.
//!
//! - against the normal equations without their Tikhonov term, which solve the same system
//!   another way;
//! - a thin dipole beside a thick wire in short pieces, where that term moved the answer by
//!   ohms (FND-518);
//! - what the ratio of the pivots says of short pieces and of large loads (FND-519);
//! - one factorisation for many drives.
//!
//! Every deck goes through [`Case::new`], which asks the content guard first.

use super::*;
use crate::linear::normal_equations_with;
use crate::validate::pivot_ratio_caveat;

const F: f64 = 14.2e6;
const ONE: Complex64 = Complex64::new(1.0, 0.0);

/// A deck ready to solve: its segments, its loads and its loaded matrix's route.
struct Case {
    segs: Vec<Segment>,
    loads: Vec<Complex64>,
    feed: usize,
}

impl Case {
    /// `cards` in free space at [`F`], `extra` after `GE`, 1 V at `(tag, segment)`.
    fn new(cards: &str, extra: &str, (tag, seg): (u32, u32)) -> Self {
        let text =
            format!("CE\n{cards}GE 0\n{extra}EX 0 {tag} {seg} 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n");
        let deck = nec_parser::parse(&text).expect("parses").deck;
        let segs = crate::build_geometry(&deck).expect("geometry");
        crate::f15_like::assert_not_family_like(&deck, &segs, &GroundModel::FreeSpace, F);
        let loads = crate::stamps::build_deck_stamps(&deck, &segs, F).diagonal;
        let feed = crate::find_deck_segment(&segs, tag, seg).expect("the fed segment");
        Self { segs, loads, feed }
    }

    fn route(&self) -> LinearRoute<'_> {
        LinearRoute::new(&self.segs, &GroundModel::FreeSpace, F, &self.loads).expect("a route")
    }

    /// The route's matrix, the loads stamped.
    fn loaded(&self, route: &LinearRoute) -> ZMatrix {
        let mut z = route.matrix();
        let paths = Some(route.paths());
        crate::stamps::stamp_hallen_load_columns(&mut z, &self.segs, F, &self.loads, paths);
        z
    }

    fn factored(&self) -> FactoredRoute<'_> {
        let route = self.route();
        let z = self.loaded(&route);
        route.factor(&z).expect("factors")
    }

    /// The feed's impedance and the ratio of the pivots.
    fn solved(&self) -> (Complex64, f64) {
        let r = self.factored().solve(&[(self.feed, ONE)]).expect("solves");
        (ONE / r.currents[self.feed], r.pivot_ratio)
    }
}

/// A thin fed dipole and 1 m from it a parasitic of radius `radius` in `pieces`.
fn beside_a_thick_wire(radius: f64, pieces: usize) -> Case {
    let cards = format!("GW 1 41 0 0 -5 0 0 5 0.001\nGW 2 {pieces} 1 0 -5 1 0 5 {radius}\n");
    Case::new(&cards, "", (1, 21))
}

/// The bent wire of the exact identities (the path route), and a wire with a radius step
/// (the graph).
fn bent(extra: &str) -> Case {
    let cards = crate::hallen_session::linear_port_tests::identity_gws();
    Case::new(&cards, extra, (2, 6))
}

fn stepped(extra: &str) -> Case {
    let cards = "GW 1 21 0 0 -5 0 0 0 0.001\nGW 2 21 0 0 0 0 0 5 0.002\n";
    Case::new(cards, extra, (1, 11))
}

/// Elimination against the normal equations with a Tikhonov weight of zero, on both routes,
/// a load and the thick wire's short pieces included: another way to the same solution, so
/// what the two leave is what rounding does to each. The normal equations square the condition
/// number, so no shorter pieces: at 201 on the thick wire they are 2.5e-7 Ω off themselves.
#[test]
fn elimination_and_the_unweighted_normal_equations_agree() {
    let load = "LD 4 2 10 10 50 20\n";
    for (name, case) in [
        ("bent", bent("")),
        ("bent, loaded", bent(load)),
        ("stepped", stepped("")),
        ("stepped, loaded", stepped(load)),
        ("thick 101", beside_a_thick_wire(0.05, 101)),
    ] {
        let route = case.route();
        let z = case.loaded(&route);
        let gap = [(case.feed, ONE)];
        let of = |s: &dyn LinearSystem| (s.system(&z), s.right_side(Excitation::from(&gap)));
        let (m, y) = match &route {
            LinearRoute::Path(p) => of(p),
            LinearRoute::Graph(g) => of(g),
        };
        let m = m.expect("a system");
        let by = |weight| {
            let x = normal_equations_with(&m, &y, y.len(), weight).expect("solves");
            ONE / x[case.feed]
        };
        let (got, _) = case.solved();
        let (plain, weighted) = ((by(0.0) - got).norm(), (by(1e-12) - got).norm());
        println!("{name}: {plain:.1e} Ω without the weight, {weighted:.1e} Ω with it");
        assert!(plain <= 1e-7 + 1e-9 * got.norm(), "{name}: {plain:e} Ω");
    }
}

/// FND-518: a thin dipole beside a wire of 5 cm radius whose pieces are made shorter, down
/// to a quarter of the radius. The impedance settles; solved through the weighted normal
/// equations it left at 401 pieces and was 8.8 Ω off at 801, with a residual that passed.
#[test]
fn short_pieces_on_a_thick_wire_settle() {
    let mut last: Option<(Complex64, f64)> = None;
    for (pieces, re, im) in [
        (101, 2.456_015_392, -53.702_843_659),
        (201, 2.389_390_675, -52.948_306_197),
        (401, 2.347_823_690, -52.271_339_870),
        (801, 2.324_941_307, -51.655_721_477),
    ] {
        let (z, ratio) = beside_a_thick_wire(0.05, pieces).solved();
        println!("{pieces}: {z:.9}, pivot ratio {ratio:.1e}");
        let off = (z - Complex64::new(re, im)).norm();
        assert!(off < 1e-6, "{pieces}: {off:e} Ω from the value kept");
        if let Some((before, step)) = last {
            let now = (z - before).norm();
            assert!(
                now < 0.95 * step,
                "{pieces}: a step of {now} Ω after {step}"
            );
            last = Some((z, now));
        } else {
            last = Some((z, f64::INFINITY));
        }
    }
}

/// The ratio of the pivots tells short pieces on a thick wire, on the path route too, and
/// is silent on a large load (FND-519), which leaves the answer sound on either route.
#[test]
fn the_pivot_ratio_tells_short_pieces_and_not_a_large_load() {
    let (_, bad) = beside_a_thick_wire(0.2, 801).solved();
    let said = pivot_ratio_caveat(bad);
    println!("0.2 m radius, 801 pieces: {bad:.1e}");
    assert!(
        said.is_some_and(|s| s.contains("nearly singular")),
        "{bad:e}"
    );
    for (name, of) in [("bent", bent as fn(&str) -> Case), ("stepped", stepped)] {
        let (_, bare) = of("").solved();
        let z = ["1e6", "1e8", "1e9"].map(|ohms| {
            let (z, ratio) = of(&format!("LD 4 2 10 10 {ohms} 0\n")).solved();
            println!("{name}, {ohms} Ω: {z:.6}, pivot ratio {ratio:.1e} (none: {bare:.1e})");
            assert_eq!(pivot_ratio_caveat(ratio), None, "{name}, {ohms} Ω");
            z
        });
        // What is left of the current through the load falls as one over the load.
        let steps = [(z[1] - z[0]).norm(), (z[2] - z[1]).norm()];
        println!("{name}: steps of {steps:?} Ω");
        assert!((steps[0] / steps[1] - 110.0).abs() < 5.0, "{steps:?}");
    }
}

/// One factorisation answers every drive with the bits of a factorisation of its own, on
/// both routes, whatever it answered before; and it is the loaded matrix's: factors made
/// before the load is stamped give another antenna's answer.
#[test]
fn one_factorisation_answers_every_drive() {
    let load = "LD 4 2 10 10 50 20\n";
    for (name, case) in [("bent", bent(load)), ("stepped", stepped(load))] {
        let one = case.factored();
        let wave = crate::planewave::IncidentPlaneWave {
            theta_deg: 55.0,
            phi_deg: 20.0,
            eta_deg: 10.0,
            axial_ratio: 0.0,
            sense: 0.0,
            e0: 1.0,
        };
        let field = IncidentField::new(&wave, &GroundModel::FreeSpace, F);
        let gaps: Vec<[(usize, Complex64); 1]> =
            [case.feed, 3, 33].iter().map(|&s| [(s, ONE)]).collect();
        let mut drives: Vec<Excitation> = gaps.iter().map(Excitation::from).collect();
        drives.push(Excitation::Wave(&field));
        for (i, &drive) in drives.iter().enumerate() {
            let own = case.factored().solve(drive).expect("solves");
            let shared = one.solve(drive).expect("solves");
            assert_eq!(own.currents, shared.currents, "{name}, drive {i}");
            assert_eq!(own.rhs, shared.rhs);
            assert_eq!(own.homogeneous, shared.homogeneous);
        }
        let early = case.route();
        let z = early.matrix();
        let early = early.factor(&z).expect("factors");
        let early = early.solve(&gaps[0]).expect("solves").currents;
        let sound = one.solve(&gaps[0]).expect("solves").currents;
        let moved = (early[case.feed] - sound[case.feed]).norm() / sound[case.feed].norm();
        assert!(moved > 1e-3, "{name}: the load moves the feed by {moved:e}");
    }
}
