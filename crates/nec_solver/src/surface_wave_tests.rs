// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The surface wave inside the solve (FND-526). The references are nec2c 1.3.1, `GN 2`, on
//! nine times the segments (567 on the straight wires), feeds held in place, 29.9 MHz,
//! 13 / 0.005 S/m, 1 mm wire. nec2c itself moves by up to 0.4 % between five and nine times.

use super::*;
use crate::hallen_linear::LinearRoute;
use crate::{HallenRouted, HallenSessionError};

const F: f64 = 29.9e6;
const SOIL: (f64, f64) = (13.0, 0.005);

struct Antenna {
    deck: nec_model::deck::NecDeck,
    segs: Vec<Segment>,
}

/// `cards` (the wires, `GE`, loads and feeds) over the module's soil.
fn antenna(cards: &str) -> Antenna {
    let text = format!("CE\n{cards}GN 2 0 0 0 13 0.005\nFR 0 1 0 0 29.9 0\nEN\n");
    let deck = nec_parser::parse(&text).expect("parses").deck;
    let segs = crate::build_geometry(&deck).expect("builds");
    Antenna { deck, segs }
}

impl Antenna {
    fn solved(&self, wave: bool) -> Result<HallenRouted, HallenSessionError> {
        let ground = crate::ground_model_from_deck(&self.deck);
        let mut z = crate::assemble_z_matrix_with_ground(&self.segs, F, &ground);
        let (loads, _) = crate::build_loads(&self.deck, &self.segs, F);
        if wave {
            crate::solve_hallen_with_surface_wave(&self.deck, &self.segs, &mut z, F, &loads)
        } else {
            let basis = crate::DEFAULT_HALLEN_BASIS;
            crate::solve_hallen_routed(&self.deck, &self.segs, &mut z, F, &loads, basis)
        }
    }

    /// The impedance at each feed, in deck order.
    fn z(&self, wave: bool) -> Vec<Complex64> {
        let r = self.solved(wave).expect("solves");
        crate::driven_segments(&self.deck, &self.segs)
            .expect("fed")
            .sources()
            .iter()
            .map(|&(s, v)| v / r.source_current(s))
            .collect()
    }
}

fn c(re: f64, im: f64) -> Complex64 {
    Complex64::new(re, im)
}

/// A level 5 m wire.
fn level(n: u32, height: f64, feed: u32) -> Antenna {
    antenna(&format!(
        "GW 1 {n} -2.5 0 {height} 2.5 0 {height} 0.001\nGE 0\nEX 0 1 {feed} 0 1 0\n"
    ))
}

const VEE: &str = "GW 1 21 -2.3 0 0.3 0 0 1.3 0.001\nGW 2 21 0 0 1.3 2.3 0 0.3 0.001\nGE 0\n";
const ELL: &str = "GW 1 21 0 0 0.4 2.6 0 0.4 0.001\nGW 2 21 2.6 0 0.4 2.6 2.6 0.4 0.001\nGE 0\n";
const LOOP: &str = "GW 1 16 -1.3 0 0.3 1.3 0 0.3 0.001\nGW 2 16 1.3 0 0.3 1.3 0 2.9 0.001\n\
    GW 3 16 1.3 0 2.9 -1.3 0 2.9 0.001\nGW 4 16 -1.3 0 2.9 -1.3 0 0.3 0.001\nGE 0\n";
const RADIALS: &str = "GW 1 21 0 0 0.2 0 0 2.6 0.001\nGW 2 15 0 0 0.2 2.45 0 0.2 0.001\n\
    GW 3 15 0 0 0.2 0 2.45 0.2 0.001\nGW 4 15 0 0 0.2 -2.45 0 0.2 0.001\n\
    GW 5 15 0 0 0.2 0 -2.45 0.2 0.001\nGE 0\n";

/// FND-526's wire, and antennas the correction after the solve gets wrong or does not take:
/// each within `limit` of nec2c, and the default ground at least five times as far off.
#[test]
fn antennas_near_real_ground_read_as_nec2c_does() {
    let tilted = "GW 1 63 -2.4965738 0 0.1691601 2.4965738 0 0.4308399 0.001\nGE 0\n";
    let pair =
        "GW 1 25 0 -2.5 0.5 0 2.5 0.5 0.001\nGW 2 25 1.2 -2.35 0.5 1.2 2.35 0.5 0.001\nGE 0\n";
    let fed = |wires: &str, seg: u32| antenna(&format!("{wires}EX 0 1 {seg} 0 1 0\n"));
    let cases = [
        ("tilted wire", fed(tilted, 32), c(89.216, 62.576), 0.002),
        ("0.1 m up", level(63, 0.1, 32), c(125.96, 116.40), 0.005),
        // The first-order correction: 243 + j175.
        (
            "fed off centre",
            level(63, 0.15, 16),
            c(291.45, 147.67),
            0.005,
        ),
        ("inverted V", fed(VEE, 21), c(70.16, 74.99), 0.005),
        ("two elements", fed(pair, 13), c(47.51, 39.80), 0.005),
        ("loop", fed(LOOP, 8), c(112.37, -29.09), 0.005),
        ("bent wire", fed(ELL, 10), c(173.83, 184.32), 0.005),
        // Where the feed at the node has 1.0 % of its own.
        ("radials", fed(RADIALS, 1), c(30.16, -24.29), 0.015),
    ];
    for (name, a, nec2c, limit) in cases {
        let off = |wave| (a.z(wave)[0] - nec2c).norm() / nec2c.norm();
        let (with, without) = (off(true), off(false));
        assert!(with < limit, "{name}: {with:.4} from nec2c");
        assert!(without > 4.0 * with, "{name}: {without:.4} without");
    }
}

/// Segments longer than their height: 1.2 and 2.4 heights, where one cut a segment reads
/// 20 Ω high and sign-wrong. Above the limit they are refused by name.
#[test]
fn a_segment_longer_than_its_height_is_cut() {
    for (n, height, nec2c, limit) in [
        (41, 0.1, c(125.96, 116.40), 0.005),
        (21, 0.1, c(125.96, 116.40), 0.01),
        (41, 0.05, c(149.36, 171.22), 0.015),
    ] {
        let z = level(n, height, n / 2 + 1).z(true)[0];
        let off = (z - nec2c).norm() / nec2c.norm();
        assert!(off < limit, "{n} segments {height} m up: {z}, {off:.4}");
    }
    let refused = level(21, 0.04, 11).solved(true).expect_err("5.95 heights");
    let text = refused.to_string();
    assert!(text.contains("tag 1 segment"), "{text}");
    assert!(text.contains("over 5 times its height"), "{text}");
}

/// FND-571: a cut is as long as its own height allows, whatever the segment's slope, and the
/// cuts are the whole segment, end to end. A level segment is cut in equal parts.
#[test]
fn each_cut_of_a_segment_is_sized_by_its_own_height() {
    let one = |x: f64, z: [f64; 2]| {
        let [lo, hi] = z;
        let a = antenna(&format!(
            "GW 1 3 0 0 {lo} {x} 0 {hi} 0.001\nGE 0\nEX 0 1 2 0 1 0\n"
        ));
        a.segs[if lo < hi { 0 } else { 2 }].clone()
    };
    for s in [
        one(3.0, [0.02, 3.2]),
        one(3.0, [3.2, 0.02]),
        one(0.0, [0.0002, 2.5]),
        one(5.0, [0.4, 0.400001]),
        one(5.0, [0.4, 0.4]),
        one(5.0, [6.0, 9.0]),
    ] {
        let parts = cuts(&s);
        let mut at = 0.0;
        for (p, len) in &parts {
            assert!(
                *len <= CUT_TO_HEIGHT * p[2] * (1.0 + 1e-9),
                "{len} at {p:?}"
            );
            let mid: [f64; 3] =
                std::array::from_fn(|x| s.start[x] + (at + 0.5 * len) * s.direction[x]);
            let off: [f64; 3] = std::array::from_fn(|x| p[x] - mid[x]);
            assert!(off.iter().all(|v| v.abs() < 1e-9), "{off:?}");
            at += len;
        }
        assert!((at - s.length).abs() < 1e-9 * s.length);
        // No more than needed: one fewer would be too long.
        let shortest = CUT_TO_HEIGHT * s.start[2].min(s.end[2]) * 0.5;
        assert!(parts.len() == 1 || parts.iter().all(|(_, len)| *len > shortest));
    }
}

/// What no part of the solve is asked for elsewhere: the solved currents drive the plain
/// solve with the deck's volts less `D·I` and come back. On a path, on a graph with its node
/// rows, under loads, and for every feed of two.
#[test]
fn the_currents_are_the_plain_solves_under_the_grounds_voltages() {
    let decks = [
        format!("{VEE}EX 0 1 21 0 1 0\nEX 0 2 5 0 0.3 0.7\n"),
        format!("{RADIALS}EX 0 1 1 0 1 0\nLD 4 2 4 4 30 -200\n"),
        format!("{LOOP}EX 0 1 8 0 1 0\nLD 4 3 8 8 500 0\n"),
    ];
    for cards in &decks {
        let a = antenna(cards);
        let i = a.solved(true).expect("solves").currents;
        let d = GroundReaction::new(&a.segs, F, SOIL).expect("finite");
        let mut volts = vec![c(0.0, 0.0); a.segs.len()];
        for (s, v) in crate::driven_segments(&a.deck, &a.segs)
            .expect("fed")
            .sources()
        {
            volts[s] += v;
        }
        for (v, row) in volts.iter_mut().zip(d.rows()) {
            *v -= row.iter().zip(&i).map(|(d, i)| d * i).sum::<Complex64>();
        }
        let ground = crate::ground_model_from_deck(&a.deck);
        let (loads, _) = crate::build_loads(&a.deck, &a.segs, F);
        let route = LinearRoute::new(&a.segs, &ground, F, &loads).expect("a linear route");
        let mut z = route.matrix();
        crate::stamps::stamp_hallen_load_columns(&mut z, &a.segs, F, &loads, Some(route.paths()));
        let gaps: Vec<(usize, Complex64)> = volts.into_iter().enumerate().collect();
        let plain = route.factor(&z).expect("factors");
        let back = plain.solve(&gaps).expect("solves");
        let peak = i.iter().map(|v| v.norm()).fold(0.0, f64::max);
        for (p, q) in i.iter().zip(&back.currents) {
            assert!((p - q).norm() < 1e-9 * peak, "{cards}: {p} {q}");
        }
    }
}

/// The residual is the coupled system's, on both routes.
#[test]
fn the_residual_is_of_the_system_solved() {
    for wires in [VEE, RADIALS] {
        let a = antenna(&format!("{wires}EX 0 1 21 0 1 0\n"));
        let (_, rel) = a.solved(true).expect("solves").residual.expect("computed");
        assert!(rel < 1e-10, "{rel:e}");
    }
}

/// An entry is the direct integral's, each way: sloped pieces at different heights and
/// headings, where source and observer cannot change places unseen in the kernel's terms.
#[test]
fn an_entry_is_the_direct_integral_in_both_directions() {
    use crate::sommerfeld::{reflected_e_projected_fast, scalar_gamma};
    let a = antenna(
        "GW 1 1 0 0 0.4 0.02 0.01 0.45 0.0001\nGW 2 1 0.5 0.2 0.3 0.54 0.23 0.31 0.0001\nGE 0\n\
         EX 0 1 1 0 1 0\n",
    );
    let d = GroundReaction::new(&a.segs, F, SOIL).expect("finite");
    let gamma = scalar_gamma(F, SOIL.0, SOIL.1);
    // The middle pieces of the two wires, each cut in three.
    assert_eq!((a.segs.len(), a.segs[4].tag), (6, 2));
    for (m, k) in [(1, 1), (1, 4), (4, 1), (4, 4)] {
        let (p, q) = (&a.segs[m], &a.segs[k]);
        // The pieces are short against their distances: the module's one cut is enough.
        let cut = |s: &Segment| -> Vec<[f64; 3]> {
            let at = |i: usize| (i as f64 + 0.5) / 6.0 - 0.5;
            (0..6)
                .map(|i| std::array::from_fn(|x| s.midpoint[x] + at(i) * s.length * s.direction[x]))
                .collect()
        };
        let mut sum = c(0.0, 0.0);
        for o in cut(p) {
            for s in cut(q) {
                let field = |pec| {
                    let (dx, dy, h) = (o[0] - s[0], o[1] - s[1], o[2] + s[2]);
                    reflected_e_projected_fast(
                        q.direction,
                        p.direction,
                        dx,
                        dy,
                        h,
                        F,
                        SOIL.0,
                        SOIL.1,
                        pec,
                    )
                };
                sum += field(false) - gamma * field(true);
            }
        }
        let direct = sum * p.length * q.length / 36.0;
        let got = d.rows()[m][k];
        assert!(
            (got - direct).norm() < 2e-3 * direct.norm(),
            "{m} {k}: {got} {direct}"
        );
    }
}

/// A current source and a network see the ground too: the port voltage over the impressed
/// current is the voltage-fed impedance, and a network of two shorts changes nothing.
#[test]
fn a_current_source_and_a_network_see_the_ground() {
    let z = antenna(&format!("{VEE}EX 0 1 21 0 1 0\n")).z(true)[0];
    let driven = antenna(&format!("{VEE}EX 4 1 21 0 2 0\n"));
    let port = driven
        .solved(true)
        .expect("solves")
        .port_voltage
        .expect("priced");
    assert!((port / 2.0 - z).norm() < 1e-9 * z.norm(), "{port} {z}");
    // Two shorts: the undriven port's segment stays whole, the driven one's is in parallel
    // with its source, whose own current is left out here.
    let shorted = antenna(&format!(
        "{VEE}EX 0 1 21 0 1 0\nNT 1 21 2 5 1e9 0 0 0 1e9 0\n"
    ));
    let fed = crate::driven_segments(&shorted.deck, &shorted.segs)
        .expect("fed")
        .sources()[0]
        .0;
    let with = shorted.solved(true).expect("solves").currents[fed].inv();
    assert!((with - z).norm() < 1e-6 * z.norm(), "{with} {z}");
}

#[test]
fn what_has_no_surface_wave_is_refused_by_name() {
    let text = |a: Antenna| a.solved(true).expect_err("refused").to_string();
    let foot = antenna("GW 1 21 0 0 0 0 0 2.5 0.001\nGE 0\nEX 0 1 11 0 1 0\n");
    assert!(text(foot).contains("tag 1 segment 1 touches the ground"));
    for ground in [GroundModel::FreeSpace, GroundModel::PerfectConductor] {
        let segs = level(21, 1.0, 11).segs;
        let refusal = surface_wave_ground(&segs, &ground).expect_err("refused");
        assert_eq!(refusal, SurfaceWaveRefusal::NoFiniteGround);
    }
}

/// The currents a wave from outside drives, at three places of each antenna, over the
/// largest of the antenna. Without the surface wave they are 4 to 306 % off. Directions near
/// grazing and elliptic waves of both hands are in the table, the wave's own reflection being
/// the exact one either way. Measured: 0.1 % at most; of the two wires' share most is nec2c's
/// own, which on a finer mesh still moves by 0.13 %.
#[test]
fn a_receiving_antenna_near_real_ground_reads_as_nec2c_does() {
    type Row = (&'static str, f64, [(f64, f64); 3]);
    let table: [(&str, &str, &[Row]); 7] = [
        (
            "level 0.1 m",
            "GW 1 41 -2.5 0 .1 2.5 0 .1 .001\nGE\n",
            &[
                (
                    "EX 1 1 1 0 30 90 90 0 0 0",
                    8.157e-03,
                    [
                        (-5.1311e-03, 2.7773e-03),
                        (-7.1198e-03, 3.9797e-03),
                        (-5.1311e-03, 2.7773e-03),
                    ],
                ),
                (
                    "EX 1 1 1 0 80 35 35 0 0 0",
                    1.889e-03,
                    [
                        (1.0421e-03, -1.0266e-03),
                        (1.2458e-03, -1.4086e-03),
                        (7.6584e-04, -9.9901e-04),
                    ],
                ),
            ],
        ),
        (
            "level 0.3 m",
            "GW 1 41 -2.5 0 .3 2.5 0 .3 .001\nGE\n",
            &[
                (
                    "EX 1 1 1 0 30 90 90 0 0 0",
                    1.554e-02,
                    [
                        (-1.1273e-02, -3.8594e-04),
                        (-1.5536e-02, -4.1828e-04),
                        (-1.1273e-02, -3.8594e-04),
                    ],
                ),
                (
                    "EX 1 1 1 0 80 35 35 0 0 0",
                    3.020e-03,
                    [
                        (1.7043e-03, -1.5370e-03),
                        (2.1770e-03, -2.0855e-03),
                        (1.4732e-03, -1.4971e-03),
                    ],
                ),
                (
                    "EX 2 1 1 0 50 20 25 0 0 0.6",
                    1.013e-02,
                    [
                        (5.4695e-03, -5.3594e-03),
                        (7.0259e-03, -7.2825e-03),
                        (4.7908e-03, -5.2150e-03),
                    ],
                ),
                (
                    "EX 3 1 1 0 50 20 25 0 0 0.6",
                    8.612e-03,
                    [
                        (6.3000e-03, 1.6347e-03),
                        (8.3826e-03, 1.9255e-03),
                        (5.8974e-03, 1.2037e-03),
                    ],
                ),
            ],
        ),
        (
            "tilted",
            "GW 1 41 -2.3 0 .3 2.3 0 2.3 .001\nGE\n",
            &[
                (
                    "EX 1 1 1 0 30 90 90 0 0 0",
                    3.214e-02,
                    [
                        (-2.1146e-02, -1.1901e-02),
                        (-2.7862e-02, -1.5975e-02),
                        (-1.9830e-02, -1.1627e-02),
                    ],
                ),
                (
                    "EX 1 1 1 0 80 35 35 0 0 0",
                    4.643e-03,
                    [
                        (-3.6276e-03, 1.8795e-04),
                        (-4.6136e-03, 3.4013e-04),
                        (-3.1824e-03, 3.7008e-04),
                    ],
                ),
                (
                    "EX 2 1 1 0 50 20 25 0 0 0.6",
                    6.495e-03,
                    [
                        (4.7370e-03, 1.4153e-03),
                        (6.1815e-03, 1.9591e-03),
                        (4.3165e-03, 1.4163e-03),
                    ],
                ),
                (
                    "EX 3 1 1 0 50 20 25 0 0 0.6",
                    1.165e-02,
                    [
                        (-2.8259e-03, 8.4537e-03),
                        (-3.6064e-03, 1.1059e-02),
                        (-2.4198e-03, 7.8300e-03),
                    ],
                ),
            ],
        ),
        (
            "upright",
            "GW 1 41 0 0 .3 0 0 5.3 .001\nGE\n",
            &[(
                "EX 1 1 1 0 80 35 35 0 0 0",
                2.084e-02,
                [
                    (-1.5651e-02, 8.3720e-04),
                    (-2.0811e-02, 9.8466e-04),
                    (-1.5024e-02, 6.1935e-04),
                ],
            )],
        ),
        (
            "inverted V",
            "GW 1 21 -2.3 0 .3 0 0 1.3 .001\nGW 2 20 0 0 1.3 2.3 0 .3 .001\nGE\n",
            &[
                (
                    "EX 1 1 1 0 30 90 90 0 0 0",
                    2.674e-02,
                    [
                        (-1.8695e-02, -5.7433e-03),
                        (-2.5528e-02, -7.8993e-03),
                        (-1.9348e-02, -5.9465e-03),
                    ],
                ),
                (
                    "EX 1 1 1 0 80 35 35 0 0 0",
                    3.428e-03,
                    [
                        (2.4339e-03, -9.6447e-04),
                        (3.3168e-03, -8.1195e-04),
                        (2.2980e-03, -2.0858e-04),
                    ],
                ),
            ],
        ),
        (
            "50 ohm load",
            "GW 1 41 -2.5 0 .3 2.5 0 .3 .001\nGE\nLD 4 1 21 21 50 0\n",
            &[
                (
                    "EX 1 1 1 0 30 90 90 0 0 0",
                    1.092e-02,
                    [
                        (-7.6609e-03, -2.0513e-03),
                        (-1.0670e-02, -2.3009e-03),
                        (-7.6609e-03, -2.0513e-03),
                    ],
                ),
                (
                    "EX 1 1 1 0 80 35 35 0 0 0",
                    2.126e-03,
                    [
                        (1.4413e-03, -8.1176e-04),
                        (1.7728e-03, -1.1576e-03),
                        (1.2102e-03, -7.7186e-04),
                    ],
                ),
            ],
        ),
        (
            "two wires",
            "GW 1 41 -2.5 0 .3 2.5 0 .3 .001\nGW 2 41 -2 1.5 .6 2.2 1.5 .6 .001\nGE\n",
            &[
                (
                    "EX 1 1 1 0 30 90 90 0 0 0",
                    1.702e-02,
                    [
                        (-1.2198e-02, 1.7551e-03),
                        (-1.6830e-02, 2.5132e-03),
                        (1.0942e-02, -1.9577e-03),
                    ],
                ),
                (
                    "EX 1 1 1 0 80 35 35 0 0 0",
                    3.104e-03,
                    [
                        (1.5011e-03, -1.8008e-03),
                        (1.9012e-03, -2.4492e-03),
                        (-5.1758e-04, 1.5048e-03),
                    ],
                ),
            ],
        ),
    ];
    for (name, wires, waves) in table {
        for (wave, peak, want) in waves {
            let a = antenna(&format!("{wires}{wave}\n"));
            let got = a.solved(true).expect("solves").currents;
            // The deck's segments, whose ends the solve cuts finer.
            let places = match name {
                "inverted V" => [(1, 11), (1, 21), (2, 10)],
                "two wires" => [(1, 11), (1, 21), (2, 21)],
                _ => [(1, 11), (1, 21), (1, 31)],
            };
            let off = places
                .iter()
                .zip(want)
                .map(|(&(tag, segment), w)| {
                    let at = crate::find_deck_segment(&a.segs, tag, segment).expect("there");
                    (got[at] - c(w.0, w.1)).norm() / peak
                })
                .fold(0.0, f64::max);
            println!("{name}, {wave}: {:.3} %", 100.0 * off);
            assert!(off < 0.002, "{name}, {wave}: {:.3} %", 100.0 * off);
        }
    }
}

/// One plan serves every direction of a sweep, and a single run makes its own: the same
/// currents, of the same ground. Two unlike wires, whose currents the ground changes
/// differently from every side.
#[test]
fn a_receive_plan_keeps_the_surface_wave_for_every_direction() {
    let wires = "GW 1 21 -2.5 0 .3 2.5 0 .3 .001\nGW 2 21 -2 1.5 .6 2.2 1.5 .6 .001\nGE\n";
    let at = |wave: &str| antenna(&format!("{wires}{wave}\n"));
    let first = at("EX 1 1 1 0 30 90 90");
    let ground = crate::ground_model_from_deck(&first.deck);
    let plan = |basis, reflected| {
        crate::plan_hallen_planewave(&first.segs, F, &ground, &[], basis, reflected)
    };
    let linear = plan(crate::DEFAULT_HALLEN_BASIS, ReflectedField::SurfaceWave).expect("plans");
    let z = crate::assemble_z_matrix_with_ground(&first.segs, F, &ground);
    for wave in ["EX 1 1 1 0 30 90 90", "EX 1 1 1 0 70 20 35"] {
        let a = at(wave);
        let planned = crate::solve_hallen_planewave_planned(&a.deck, &a.segs, &z, F, &linear);
        assert_eq!(
            planned.expect("solves"),
            a.solved(true).expect("solves").currents
        );
    }
    let e = plan(crate::HallenBasis::Pulse, ReflectedField::SurfaceWave).expect_err("refused");
    assert!(
        matches!(
            e,
            HallenSessionError::SurfaceWave(SurfaceWaveRefusal::PulseBasis)
        ),
        "{e:?}"
    );
}

/// The one choice every frontend solves through: what is asked for, in which basis, over
/// which ground, comes to one of the two solves, exactly, and says which.
#[test]
fn the_ground_asked_for_is_the_ground_solved() {
    use crate::HallenBasis::{Linear, Pulse};
    use GroundSolver::{Rcm, Sommerfeld};
    let run = |a: &Antenna, basis, asked| {
        let ground = crate::ground_model_from_deck(&a.deck);
        let mut z = crate::assemble_z_matrix_with_ground(&a.segs, F, &ground);
        let (loads, _) = crate::build_loads(&a.deck, &a.segs, F);
        let (r, g) =
            crate::solve_hallen_over_ground(&a.deck, &a.segs, &mut z, F, &loads, basis, asked)
                .expect("solves");
        (r.currents, g.label())
    };
    let low = level(21, 0.5, 11);
    let coarse = level(5, 0.1, 3);
    let plain = |a: &Antenna| a.solved(false).expect("solves").currents;
    let wave = low.solved(true).expect("solves").currents;
    assert_ne!(plain(&low), wave);
    assert_eq!(run(&low, Linear, Rcm), (plain(&low), Some("rcm")));
    assert_eq!(
        run(&low, Linear, Sommerfeld),
        (wave, Some("sommerfeld-applied"))
    );
    assert_eq!(
        run(&coarse, Linear, Sommerfeld),
        (plain(&coarse), Some("sommerfeld-declined-resolution"))
    );
    assert_eq!(
        run(&low, Pulse, Sommerfeld),
        run(&low, Pulse, Rcm),
        "the pulse basis has no surface wave in its solve"
    );
    assert_eq!(run(&low, Pulse, Sommerfeld).1, Some("rcm"));
    for ground in [GroundModel::FreeSpace, GroundModel::PerfectConductor] {
        let g = GroundSolved::plan(Sommerfeld, Linear, &low.segs, &ground, F);
        assert_eq!((g, g.label()), (GroundSolved::NoRealGround, None));
    }
}

/// A decline names a mesh that is enough and not far more than enough, for every wire that
/// needs one, and only the remedies the caller has.
#[test]
fn a_decline_names_a_mesh_that_resolves_the_surface_wave() {
    let plan = |a: &Antenna| {
        let ground = crate::ground_model_from_deck(&a.deck);
        let (asked, basis) = (GroundSolver::Sommerfeld, crate::HallenBasis::Linear);
        GroundSolved::plan(asked, basis, &a.segs, &ground, F)
    };
    let takes = |a: &Antenna| matches!(plan(a), GroundSolved::SurfaceWave(_));
    let said = |a: &Antenna, hz, mpie| {
        assert!(matches!(plan(a), GroundSolved::Declined(_)));
        let said = plan(a).caveats(&a.segs, hz, mpie);
        assert_eq!(said.len(), 1, "{said:?}");
        said[0].clone()
    };
    let named = |text: &str, tag: u32| -> u32 {
        text.split_once(&format!(" {tag}: "))
            .and_then(|(_, t)| t.split_once(" segments or more"))
            .and_then(|(n, _)| n.parse().ok())
            .unwrap_or_else(|| panic!("no count for tag {tag}: {text}"))
    };

    let text = said(&level(5, 0.05, 3), F, Some("switch the solver to MPIE"));
    assert!(text.contains("switch the solver to MPIE") && !text.contains("--ground-solver"));
    let n = named(&text, 1);
    assert!(takes(&level(n, 0.05, 1)) && !takes(&level(n - 2, 0.05, 1)));
    // At a higher frequency the wavelength asks for more than the height does.
    assert_eq!(named(&said(&level(5, 0.05, 3), 10.0 * F, None), 1), 100);

    let sloping = |n: u32| {
        antenna(&format!(
            "GW 1 {n} -2.5 0 0.05 2.5 0 0.4 0.001\nGE 0\nEX 0 1 1 0 1 0\n"
        ))
    };
    // At a frequency whose wavelength asks for less, so that the height decides.
    let text = said(&sloping(3), 0.1 * F, None);
    assert!(!text.contains("MPIE") && !text.contains("; or "), "{text}");
    let n = named(&text, 1);
    assert!(takes(&sloping(n)) && !takes(&sloping(n / 2)));

    // Every wire too coarse, at once, and none that is not.
    let two = |a: u32, b: u32| {
        antenna(&format!(
            "GW 1 {a} -2.4 0 0.05 2.4 0 0.05 0.001\nGW 2 {b} -2.4 1 0.02 2.4 1 0.02 0.001\n\
             GW 3 5 0 2 3 0 2 5 0.001\nGE 0\nEX 0 1 1 0 1 0\n"
        ))
    };
    let text = said(&two(7, 7), F, None);
    assert!(takes(&two(named(&text, 1), named(&text, 2))), "{text}");
    assert!(!text.contains(" 3: "), "{text}");
    let many: String = (1..=8)
        .map(|t| format!("GW {t} 5 -2.4 {t} 0.05 2.4 {t} 0.05 0.001\n"))
        .collect();
    let text = said(&antenna(&format!("{many}GE 0\nEX 0 1 1 0 1 0\n")), F, None);
    assert!(
        text.ends_with("each wire of tags 1, 2, 3, 4, 5, 6 and 2 more: 20 segments or more"),
        "{text}"
    );

    // More segments on a taper leave its longest as long, so none are named.
    for n in [9, 20] {
        let text = said(
            &antenna(&format!(
                "GW 1 {n} -2.4 0 0.1 2.4 0 0.1 0\nGC 0 0 1.3 0.001 0.001\n\
                 GW 2 7 -2.4 1 0.05 2.4 1 0.05 0.001\nGE 0\nEX 0 1 1 0 1 0\n"
            )),
            F,
            None,
        );
        let taper = "tag 1: shorter segments where it is low, or no taper; tag 2: 20 segments";
        assert!(text.contains(taper), "{text}");
    }
    // Wires of one tag and unequal length are no taper: end to end, side by side, or of one
    // segment each with a gap between.
    for (wires, n) in [
        (
            "GW 1 3 -2.4 0 0.05 0 0 0.05 0.001\nGW 1 2 0 0 0.05 1.4 0 0.05 0.001\n",
            10,
        ),
        (
            "GW 1 3 -2.4 0 0.05 2.4 0 0.05 0.001\nGW 1 3 -2 1 0.05 2 1 0.05 0.001\n",
            20,
        ),
        (
            "GW 1 1 -2 0 0.05 -1 0 0.05 0.001\nGW 1 1 0 0 0.05 2 0 0.05 0.001\n",
            9,
        ),
    ] {
        let text = said(&antenna(&format!("{wires}GE 0\nEX 0 1 1 0 1 0\n")), F, None);
        assert_eq!(named(&text, 1), n, "{text}");
    }
}
