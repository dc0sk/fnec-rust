// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The linear basis on a conductor standing on perfect ground (FND-504/505, PR 9b; PR 9
//! spec §4.1, §15.9, A3): the doubled structure is one conductor path, and the grounded
//! deck answers as its image problem written out by hand. The one antenna here is the
//! development antenna DC-L, an inverted L. The gate's own contact family is under a
//! prediction, so [`solve`] asks the content guard before every solve.

use super::*;
use crate::hallen_session::{section_starts, HallenRouted};
use crate::HallenBasis;

const F: f64 = 14e6;
const ONE: Complex64 = Complex64::new(1.0, 0.0);

/// DC-L at one of its two meshes: the riser's and the top wire's segments, and the
/// development row's feed on the riser.
#[derive(Clone, Copy)]
struct Mesh {
    riser: u32,
    top: u32,
    feed: u32,
}

const MESHES: [Mesh; 2] = [
    Mesh {
        riser: 6,
        top: 4,
        feed: 1,
    },
    Mesh {
        riser: 18,
        top: 12,
        feed: 2,
    },
];

impl Mesh {
    /// The four cards: riser, top wire, and their images, each written in the sense and
    /// in the order the solver's own doubling gives them.
    fn gws(self) -> [String; 4] {
        let (r, t) = (self.riser, self.top);
        [
            format!("GW 1 {r} 0 0 0 0 0 3.2120621 0.001\n"),
            format!("GW 2 {t} 0 0 3.2120621 2.1413747 0 3.2120621 0.001\n"),
            format!("GW 3 {r} 0 0 0 0 0 -3.2120621 0.001\n"),
            format!("GW 4 {t} 0 0 -3.2120621 2.1413747 0 -3.2120621 0.001\n"),
        ]
    }

    /// The grounded deck with `cards` and the source card(s) `ex`.
    fn grounded(self, cards: &str, ex: &str) -> String {
        let g = self.gws();
        format!(
            "CE\n{}{}GE 1\nGN 1\n{cards}{ex}FR 0 1 0 0 14 0\nEN\n",
            g[0], g[1]
        )
    }

    /// The hand-doubled free-space deck, its wires in `order`.
    fn doubled(self, order: [usize; 4], cards: &str, ex: &str) -> String {
        let g = self.gws();
        let wires = order.map(|i| g[i].clone()).concat();
        format!("CE\n{wires}GE 0\n{cards}{ex}FR 0 1 0 0 14 0\nEN\n")
    }

    /// The hand-doubled drive: +1 V, and −1 V in the image's own sense, which runs from
    /// the ground down.
    fn pair(self) -> String {
        let s = self.feed;
        format!("EX 0 1 {s} 0 1 0\nEX 0 3 {s} 0 -1 0\n")
    }
}

const SAME_ORDER: [usize; 4] = [0, 1, 2, 3];

struct Solved {
    r: HallenRouted,
    segs: Vec<Segment>,
}

impl Solved {
    fn feed(&self, m: Mesh) -> usize {
        crate::find_deck_segment(&self.segs, 1, m.feed).expect("a deck segment")
    }

    /// The impedance the 1 V source on the riser sees, network branch included.
    fn z(&self, m: Mesh) -> Complex64 {
        ONE / self.r.source_current(self.feed(m))
    }
}

/// The routed solve as every frontend makes it: a fill over the deck's own ground, and
/// the deck's loads.
fn solve(text: &str, basis: HallenBasis) -> Solved {
    let deck = nec_parser::parse(text).expect("parses").deck;
    let segs = crate::build_geometry(&deck).expect("geometry");
    let ground = crate::ground_model_from_deck(&deck);
    crate::f15_like::assert_not_family_like(&deck, &segs, &ground, F);
    let mut z = crate::assemble_z_matrix_with_ground(&segs, F, &ground);
    let loads = crate::stamps::build_deck_stamps(&deck, &segs, F).diagonal;
    let r = crate::solve_hallen_routed(&deck, &segs, &mut z, F, &loads, basis)
        .unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(r.basis, basis);
    Solved { r, segs }
}

/// PR 9 spec §4.1's "not verified": `linear_paths` takes the doubled structure for one
/// path. The original and its image meet start to start at the ground, so one of them is
/// walked backwards; the image's tags do not split the path; and its straight sections
/// are the two top wires and the riser with its image. Nothing is solved.
#[test]
fn a_grounded_wire_and_its_image_are_one_path() {
    for m in MESHES {
        let deck = nec_parser::parse(&m.grounded("", "EX 0 1 1 0 1 0\n"))
            .expect("parses")
            .deck;
        let segs = crate::build_geometry(&deck).expect("geometry");
        let ground = crate::ground_model_from_deck(&deck);
        let img = crate::ground_contact::pec_ground_contact(&deck, &segs, &ground)
            .expect("representable")
            .expect("touches perfect ground");
        let n = segs.len();
        assert_eq!((img.n_orig, img.segs.len()), (n, 2 * n));
        assert!(img.segs[n..].iter().all(|s| s.tag == 3 || s.tag == 4));

        let mut paths = linear_paths(&img.segs).expect("one path");
        let p = paths.remove(0);
        assert!(paths.is_empty());
        // The pulse basis's path, by the function its route walks.
        let pulse = crate::geometry::build_conductor_paths(&img.segs).expect("paths");
        assert_eq!(pulse, vec![p.clone()]);

        // The walk, from the end it starts at: one half in from its tip, the ground, the
        // other half out to its tip.
        let halves = [(0..n).collect::<Vec<_>>(), (n..2 * n).collect()];
        let first = usize::from(p.segs[0] >= n);
        let mut want: Vec<usize> = halves[first].iter().rev().copied().collect();
        want.extend(&halves[1 - first]);
        assert_eq!(p.segs, want);
        // Both halves are written from the ground up, so the inward one is reversed.
        let signs = [vec![-1.0; n], vec![1.0; n]].concat();
        assert_eq!(p.signs, signs);
        // The join: segment 0 and its image, start to start at the origin.
        assert_eq!(
            [p.segs[n - 1], p.segs[n]].map(|i| img.segs[i].start),
            [[0.0; 3]; 2]
        );
        // The arc length runs on through it, measured from the ground.
        for i in 0..n {
            assert!((p.s_mid[n + i] + p.s_mid[n - 1 - i]).abs() < 1e-12);
        }
        // Three straight sections: a free tip's refinement adds two pieces to each top.
        let top = m.top as usize + 2;
        let riser = 2 * m.riser as usize;
        assert_eq!(
            section_starts(&img.segs, &p, crate::HallenBasis::Linear),
            vec![0, top, top + riser, 2 * n]
        );
    }
}

/// The grounded solve's result is the linear basis's own (sabotage S4: the pulse matrix
/// of the doubled structure left in place), on the deck's segments, with the residual of
/// the system it solves (FND-551). The pulse basis's would be the doubled system's: none.
#[test]
fn the_grounded_solve_answers_in_the_linear_basis_with_its_residual() {
    for m in MESHES {
        let text = m.grounded("", &format!("EX 0 1 {} 0 1 0\n", m.feed));
        let (l, p) = (
            solve(&text, HallenBasis::Linear),
            solve(&text, HallenBasis::Pulse),
        );
        for s in [&l, &p] {
            assert_eq!(s.r.currents.len(), s.segs.len());
        }
        assert!(p.r.residual_inputs.is_none() && p.r.residual.is_none());
        assert!(l.r.residual.is_some_and(|(_, rel)| rel < 1e-10));
        let apart = (l.z(m) - p.z(m)).norm();
        println!("DC-L: linear {}, pulse {}", l.z(m), p.z(m));
        assert!(
            apart > 0.05,
            "one value under two labels: {apart:e} Ω apart"
        );
    }
}

/// A3: the grounded deck and its hand-doubled free-space deck, wires in the same order,
/// read the same Z at the +V gap to 1e-9 of it, bare, with a series load, under a current
/// source and with networks, one of them at the feed; and the same current on every
/// segment of the original.
///
/// The current source's doubled spelling is the gap pair, not a pair of `EX 4` cards: a
/// deck with two current sources is refused, and the impedance does not depend on what
/// is impressed. Its currents are therefore compared per ampere at the feed.
///
/// Printed, not judged: the doubled deck with its cards in walk order.
#[test]
fn a3_a_grounded_deck_is_its_hand_doubled_deck() {
    for m in MESHES {
        let (f, r, t) = (m.feed, m.riser - 1, m.top / 2);
        // A card on the original, and the same on its image, whose tags are 2 more.
        let on = |card: &dyn Fn(u32) -> String| (card(0), card(0) + &card(2));
        let bare = (String::new(), String::new());
        let load = on(&|o| format!("LD 4 {} {r} {r} 50 20\n", 1 + o));
        let line = on(&|o| format!("TL {} {r} {} {t} 50 1.5 0 0 0 0\n", 1 + o, 2 + o));
        let shunt = on(&|o| {
            format!(
                "NT {} {f} {} {t} 0.002 0.001 0 0.003 0.004 0\n",
                1 + o,
                2 + o
            )
        });
        let v = format!("EX 0 1 {f} 0 1 0\n");
        let i0 = Complex64::new(0.3, -0.7);
        let i = format!("EX 4 1 {f} 0 {} {}\n", i0.re, i0.im);
        let mut plain: Option<Complex64> = None;
        for (name, (own, both), ex) in [
            ("bare", bare.clone(), &v),
            ("LD 4", load.clone(), &v),
            ("EX 4", bare, &i),
            ("EX 4 + LD 4", load, &i),
            ("TL", line, &v),
            ("NT at the feed", shunt, &v),
        ] {
            let g = solve(&m.grounded(&own, ex), HallenBasis::Linear);
            let d = solve(
                &m.doubled(SAME_ORDER, &both, &m.pair()),
                HallenBasis::Linear,
            );
            let feed = g.feed(m);
            let zg = if name.starts_with("EX 4") {
                assert!((g.r.currents[feed] - i0).norm() < 1e-14, "impressed");
                g.r.port_voltage.expect("a port voltage") / g.r.currents[feed]
            } else {
                g.z(m)
            };
            let zd = d.z(m);
            let (apart, tol) = ((zg - zd).norm(), 1e-9 * zd.norm());
            // The scale of the grounded solve's drive against 1 V.
            let scale = if name.starts_with("EX 4") {
                i0 / d.r.currents[feed]
            } else {
                ONE
            };
            let size = g.r.currents.iter().map(|c| c.norm()).fold(0.0, f64::max);
            let currents =
                g.r.currents
                    .iter()
                    .zip(&d.r.currents)
                    .map(|(a, b)| (a - b * scale).norm() / size)
                    .fold(0.0, f64::max);
            let walk = solve(
                &m.doubled([3, 2, 0, 1], &both, &m.pair()),
                HallenBasis::Linear,
            );
            println!(
                "A3 {} + {} {name}: Z {:.6} + j{:.6}, {apart:.2e} Ω (tol {tol:.1e}), currents \
                 {currents:.1e}; cards in walk order {:.2e} Ω (not judged)",
                m.riser,
                m.top,
                zd.re,
                zd.im,
                (walk.z(m) - zd).norm()
            );
            assert!(apart <= tol, "{name}: {zg} against {zd}, {apart:e} Ω");
            assert!(currents <= 1e-9, "{name}: currents {currents:e} apart");
            // The load and the networks do something: this is not the bare deck twice.
            match plain {
                None => plain = Some(zd),
                Some(z0) if name != "EX 4" => {
                    assert!((zd - z0).norm() > 0.1, "{name} moves nothing");
                }
                Some(z0) => assert!((zd - z0).norm() <= tol, "{name}"),
            }
        }
    }
}
