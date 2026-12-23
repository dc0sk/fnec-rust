// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The linear basis over ground (FND-504/505, PR 9 spec §18, §18.R): what the images add
//! to a row. A row sums over the pieces and their images, and over nothing else that the
//! ground knows of.
//!
//! The first half reads rows and elements and solves nothing. The second solves the
//! development antennas DG-a, DG-s and DG-v and wires beside them, each through
//! [`solve`], which asks the content guard first, against the same antenna written another
//! way. The gate's own antennas over ground (P9G) are under a prediction: their one run
//! is not a test's.

use super::array_tests::{rows_off_quadrature, segments, three_conductors};
use super::*;
use crate::hallen_session::linear_port_tests::{self as port, assert_residual, Solved};
use crate::HallenBasis;

const F: f64 = 14e6;
const ONE: Complex64 = Complex64::new(1.0, 0.0);
/// εr 13, 0.005 S/m, and its reflection coefficient at [`F`], computed outside the product
/// (Python's `cmath`): `(√εc − 1)/(√εc + 1)`, `εc = εr − jσ/(ωε0)`, `ε0 = 1/(4πe−7·c²)`.
const FINITE: GroundModel = GroundModel::SimpleFiniteGround {
    eps_r: 13.0,
    sigma: 0.005,
};
const GAMMA: Complex64 = Complex64::new(0.589_084_133_604_173_7, -0.075_554_038_583_340_69);

/// `segs` raised so that their lowest point is `low` above the ground.
fn raised(mut segs: Vec<Segment>, low: f64) -> Vec<Segment> {
    let min = segs
        .iter()
        .map(|s| s.start[2].min(s.end[2]))
        .fold(f64::INFINITY, f64::min);
    for s in &mut segs {
        for p in [&mut s.start, &mut s.end, &mut s.midpoint] {
            p[2] += low - min;
        }
    }
    segs
}

/// A4 (PR 9 spec §18.R): the element of an image is `−Γ` times the element of its piece
/// seen from the mirrored observer, on a sloped piece whose hat is not symmetric: with
/// weights that read alike from both ends the image's could be exchanged unseen.
#[test]
fn an_images_element_is_the_pieces_seen_from_the_mirrored_observer() {
    let segs = segments("GW 1 1 0.3 -0.2 1.1 1.4 0.9 2.3 0.001\n");
    let piece = Segment {
        global_index: 0,
        ..segs[1].clone()
    };
    let cols = vec![vec![(0, [0.0, 1.0, 0.3])]];
    let k = 2.0 * std::f64::consts::PI * F / C0;
    let mut worst = 0.0_f64;
    for (ground, gamma) in [(GroundModel::PerfectConductor, ONE), (FINITE, GAMMA)] {
        let one = std::slice::from_ref(&piece);
        let sources = crate::hallen_session::corner_sources(one, &ground, F);
        assert_eq!(sources.len(), 2);
        for (point, dir) in [
            ([0.7, 0.4, 0.9], [0.48, 0.6, 0.64]),
            ([-1.2, 2.5, 3.1], [0.0, 0.0, 1.0]),
            ([0.8, 0.3, 0.05], [1.0, 0.0, 0.0]),
        ] {
            let seen = |sign: f64, sources: &[CornerSource]| {
                let obs = Observer {
                    point: [point[0], point[1], sign * point[2]],
                    dir: [dir[0], dir[1], sign * dir[2]],
                    radius: 0.001,
                };
                row_at(&obs, sources, &cols, k)[0]
            };
            let image = seen(1.0, &sources[1..]);
            let want = -gamma * seen(-1.0, &sources[..1]);
            assert!(want.norm() > 1e-3);
            worst = worst.max((image - want).norm() / want.norm());
            // And a row over ground is the piece's element plus its image's.
            let both = seen(1.0, &sources);
            assert_eq!(both, seen(1.0, &sources[..1]) + image);
        }
    }
    println!("A4 an image's element: {worst:.1e} relative (tol 1e-12)");
    assert!(worst <= 1e-12, "{worst:e}");
}

/// Every kind of row over perfect and over finite ground against direct quadrature, the
/// images written as wires with the physical image current ([`rows_off_quadrature`]):
/// three conductors, sloped, bent and one of two radii's, 1 m up.
#[test]
fn a_row_over_ground_is_the_quadrature_of_the_wires_and_their_image_currents() {
    let segs = raised(three_conductors(), 1.0);
    for (ground, gamma) in [(GroundModel::PerfectConductor, ONE), (FINITE, GAMMA)] {
        let worst = rows_off_quadrature(&segs, &ground, Some(gamma), 7);
        let shown = worst.map(|w| format!("{w:.1e}"));
        println!(
            "{ground:?}: rows against quadrature, midpoints, tips, bends: {shown:?} of \
             each row's largest entry (tol 1e-9)"
        );
        assert!(worst.iter().all(|w| *w < 1e-9), "{worst:?}");
        // The images are in the numbers: without them the same rows are far off.
        let bare = rows_off_quadrature(&segs, &ground, None, 7);
        assert!(bare.iter().all(|w| *w > 1e-3), "{bare:?}");
    }
}

/// R3, the row level (PR 9 spec §18.R): every entry of every row is affine in `Γ`,
/// `free + Γ·(perfect − free)`, with `Γ` a number from outside the product. An image
/// weighted twice, or by the wrong sign, or missing from one kind of row is not.
#[test]
fn every_entry_is_affine_in_the_reflection_coefficient() {
    let segs = raised(three_conductors(), 1.0);
    let n = segs.len();
    // Midpoint rows, their transverse term, tip rows, bend rows.
    let rows = |ground: &GroundModel| -> [Vec<Vec<Complex64>>; 4] {
        let p = PathLinear::new(&segs, ground, F, &[]).expect("open chains");
        let z = p.matrix();
        let mut corner = vec![vec![Complex64::new(0.0, 0.0); n]; n];
        for &(i, j, x) in p.corner() {
            corner[i][j] += x;
        }
        [
            (0..n)
                .map(|i| (0..n).map(|j| z.get(i, j)).collect())
                .collect(),
            corner,
            p.tips.iter().map(|t| t.1.clone()).collect(),
            p.nodes.iter().map(|x| x.row.clone()).collect(),
        ]
    };
    let free = rows(&GroundModel::FreeSpace);
    let perfect = rows(&GroundModel::PerfectConductor);
    let finite = rows(&FINITE);
    for (kind, name) in ["midpoint", "transverse", "tip", "bend"].iter().enumerate() {
        let (mut worst, mut images, mut size) = (0.0_f64, 0.0_f64, 0.0_f64);
        for ((a, b), c) in free[kind].iter().zip(&perfect[kind]).zip(&finite[kind]) {
            for ((a, b), c) in a.iter().zip(b).zip(c) {
                size = size.max(c.norm());
                images = images.max((b - a).norm());
                worst = worst.max((c - (a + GAMMA * (b - a))).norm());
            }
        }
        println!(
            "R3 {name} rows: {:.1e} of the largest entry (tol 1e-12), images {:.1e}",
            worst / size,
            images / size
        );
        assert!(images > 1e-3 * size, "{name}: no image");
        assert!(worst <= 1e-12 * size, "{name}: {worst:e} of {size:e}");
    }
}

/// `Γ` is written twice in the crate, once for the matrix and once for the Sommerfeld
/// correction that is measured from it: one number, to the bit.
#[test]
fn the_two_reflection_coefficients_are_one() {
    for (f, eps_r, sigma) in [
        (F, 13.0, 0.005),
        (1.8e6, 4.0, 0.001),
        (28e6, 80.0, 5.0),
        (F, 1.0, 0.0),
        (14.2e6, 13.0, -5.0),
        (F, 13.0, 1e15),
    ] {
        let a = crate::matrix::fresnel_reflection_scalar(f, eps_r, sigma);
        let b = crate::sommerfeld::scalar_gamma(f, eps_r, sigma);
        assert_eq!(
            (a.re.to_bits(), a.im.to_bits()),
            (b.re.to_bits(), b.im.to_bits()),
            "{f} {eps_r} {sigma}"
        );
    }
    let ours = crate::matrix::fresnel_reflection_scalar(F, 13.0, 0.005);
    assert!((ours - GAMMA).norm() < 1e-12, "{ours} against {GAMMA}");
}

/// A straight wire has a transverse term over ground where it is neither level nor
/// upright: the one its own images give it. In free space it has none, and a level or an
/// upright one has none over ground either.
#[test]
fn a_straight_wires_transverse_term_is_its_own_images() {
    for (name, gw, has) in [
        ("sloped", "GW 1 8 0 0 2 3 0 5 0.001\n", true),
        ("level", "GW 1 8 0 0 2 3 1 2 0.001\n", false),
        ("upright", "GW 1 8 0 0 2 0 0 5 0.001\n", false),
    ] {
        let segs = segments(gw);
        let entries = |ground: &GroundModel| {
            let p = PathLinear::new(&segs, ground, F, &[]).expect("one wire");
            p.corner().len()
        };
        assert_eq!(entries(&GroundModel::FreeSpace), 0, "{name}");
        assert_eq!(entries(&GroundModel::PerfectConductor) > 0, has, "{name}");
        assert_eq!(entries(&FINITE) > 0, has, "{name}");
    }
}

// ---------------------------------------------------------------------------
// Solved antennas

/// DG-a's wire: level, 0.10 λ up.
const LEVEL: &str = "GW 1 15 -5.3534368 0 2.1413747 5.3534368 0 2.1413747 0.001\n";
/// DG-s's: 30° from level, its centre 0.30 λ up.
const SLOPED: &str = "GW 1 15 -4.6362123 0 3.7474058 4.6362123 0 9.1008426 0.001\n";
/// DG-v's: arms of 0.25 λ drooping 45°, the apex 0.30 λ up.
const VEE: &str = "GW 1 7 -3.7854515 0 2.6386726 0 0 6.4241241 0.001\n\
                   GW 2 7 0 0 6.4241241 3.7854515 0 2.6386726 0.001\n";
/// A wire of 0.35 λ beside DG-a's, parallel to nothing.
const BESIDE: &str = "GW 2 15 -2.1 2.5 2.4 3.7 4.9 5.9 0.001\n";

/// The routed solve, after the content guard on the ground the solve takes.
fn solve(text: &str, basis: HallenBasis) -> Solved {
    let deck = nec_parser::parse(text).expect("parses").deck;
    let segs = crate::build_geometry(&deck).expect("geometry");
    crate::f15_like::assert_not_family_like(&deck, &segs, &crate::ground_model_from_deck(&deck), F);
    port::solve(text, basis)
}

/// `gws` with the ground card `gn` (`""`: free space), `cards` and the source `ex`.
fn deck(gws: &str, gn: &str, cards: &str, ex: &str) -> String {
    format!("CE\n{gws}GE 0\n{gn}{cards}{ex}FR 0 1 0 0 14 0\nEN\n")
}

/// The mirror images of the `GW` cards `gws`, each written from the same end, their tags
/// raised by 10.
fn mirrored(gws: &str) -> String {
    gws.lines()
        .map(|l| {
            let mut f: Vec<String> = l.split_whitespace().map(String::from).collect();
            f[1] = (f[1].parse::<u32>().expect("a tag") + 10).to_string();
            for z in [5, 8] {
                f[z] = format!("-{}", f[z]);
            }
            f.join(" ") + "\n"
        })
        .collect()
}

/// `card` with its tags, at the fields `at`, raised by 10: the same card on the images.
fn on_images(card: &str, at: &[usize]) -> String {
    let mut f: Vec<String> = card.split_whitespace().map(String::from).collect();
    for &i in at {
        f[i] = (f[i].parse::<u32>().expect("a tag") + 10).to_string();
    }
    f.join(" ") + "\n"
}

/// A14 (PR 9 spec §15.6, §18.R): an antenna over perfect ground is the free-space deck of
/// the wires and their mirrors, fed +1 V and −1 V, within 1e-7 of `|Z|`: level, sloped,
/// bent, two wires joined by a line whose twin has the line on the mirrored pair too, a
/// load off the centre, and a current source, whose port reads what 1 V sees. The pulse
/// basis is held to the same bound on the same twins. A twin says nothing of what is
/// between conductors in general, nor of a finite ground's coefficient.
#[test]
fn a_wire_over_perfect_ground_is_the_wire_and_its_mirror() {
    let line = "TL 1 4 2 5 50 2.5 0 0 0 0\n";
    let load = "LD 4 1 5 5 50 20\n";
    let pair = format!("{LEVEL}{BESIDE}");
    // Name, wires, feed, cards, the same on the images, an EX 4 in the grounded deck.
    type Case<'a> = (&'a str, &'a str, (u32, u32), &'a str, String, bool);
    let cases: [Case; 6] = [
        ("DG-a", LEVEL, (1, 8), "", String::new(), false),
        ("DG-s", SLOPED, (1, 8), "", String::new(), false),
        ("DG-v", VEE, (2, 1), "", String::new(), false),
        (
            "two wires and a line",
            &pair,
            (1, 8),
            line,
            on_images(line, &[1, 3]),
            false,
        ),
        (
            "DG-s loaded",
            SLOPED,
            (1, 8),
            load,
            on_images(load, &[2]),
            false,
        ),
        ("DG-s, EX 4", SLOPED, (1, 8), "", String::new(), true),
    ];
    let mut failures = Vec::new();
    for (name, gws, (t, s), cards, images, current) in cases {
        let v = format!("EX 0 {t} {s} 0 1 0\n");
        let ex = if current {
            format!("EX 4 {t} {s} 0 0.3 -0.7\n")
        } else {
            v.clone()
        };
        let grounded = deck(gws, "GN 1\n", cards, &ex);
        let twin = deck(
            &format!("{gws}{}", mirrored(gws)),
            "",
            &format!("{cards}{images}"),
            &format!("{v}EX 0 {} {s} 0 -1 0\n", t + 10),
        );
        for basis in [HallenBasis::Pulse, HallenBasis::Linear] {
            let g = solve(&grounded, basis);
            let z = match g.r.port_voltage {
                Some(volts) => volts / g.r.currents[g.at((t, s))],
                None => g.z_in((t, s)),
            };
            assert_eq!(g.r.port_voltage.is_some(), current, "{name}");
            let w = solve(&twin, basis).z_in((t, s));
            let apart = (z - w).norm() / w.norm();
            println!(
                "A14 {name}, {basis:?}: Z {:.6} {:+.6}j, twin {apart:.2e} of |Z| (tol 1e-7)",
                z.re, z.im
            );
            if apart.is_nan() || apart > 1e-7 {
                failures.push(format!("{name}, {basis:?}: {z} against the twin's {w}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The `GW` card `card` written from its other end.
fn turned(card: &str) -> String {
    let mut f: Vec<&str> = card.split_whitespace().collect();
    for i in 3..6 {
        f.swap(i, i + 3);
    }
    f.join(" ") + "\n"
}

/// A13 (PR 9 spec §15.13, §18.R): a card over ground written from its other end is the
/// same antenna, within 1e-7 of `|Z|`: DG-s fed at its centre and off it, over perfect and
/// finite ground, and DG-v's two cards in every sense and order.
#[test]
fn a_card_over_ground_reads_the_same_from_either_end() {
    let mut worst = 0.0_f64;
    let mut failures = Vec::new();
    let mut check = |name: &str, a: &Solved, fa: (u32, u32), b: &Solved, fb: (u32, u32)| {
        let (za, zb) = (a.z_in(fa), b.z_in(fb));
        let apart = (za - zb).norm() / za.norm();
        println!("A13 {name}: {apart:.2e} of |Z| {:.2} (tol 1e-7)", za.norm());
        worst = worst.max(apart);
        if apart.is_nan() || apart > 1e-7 {
            failures.push(format!("{name}: {za} and {zb}"));
        }
    };
    let ex = |(t, s): (u32, u32)| format!("EX 0 {t} {s} 0 1 0\n");
    for gn in ["GN 1\n", "GN 2 0 0 0 13 0.005\n"] {
        for seg in [8, 5] {
            let run = |gws: &str, feed| solve(&deck(gws, gn, "", &ex(feed)), HallenBasis::Linear);
            let (a, b) = (run(SLOPED, (1, seg)), run(&turned(SLOPED), (1, 16 - seg)));
            let name = format!("DG-s's wire fed at {seg}, {}", gn.trim());
            check(&name, &a, (1, seg), &b, (1, 16 - seg));
        }
        let cards: Vec<String> = VEE.lines().map(|l| format!("{l}\n")).collect();
        let run = |gws: String, feed| solve(&deck(&gws, gn, "", &ex(feed)), HallenBasis::Linear);
        let as_is = run(VEE.to_string(), (2, 1));
        for (gws, feed) in [
            (format!("{}{}", cards[1], cards[0]), (2, 1)),
            (format!("{}{}", turned(&cards[0]), cards[1]), (2, 1)),
            (format!("{}{}", cards[0], turned(&cards[1])), (2, 7)),
        ] {
            let b = run(gws, feed);
            check(
                &format!("DG-v respelled, {}", gn.trim()),
                &as_is,
                (2, 1),
                &b,
                feed,
            );
        }
    }
    println!("A13: {worst:.2e} at most");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// R3, the solve level (PR 9 spec §18.R): a ground of εr 1 and no conductivity is no
/// ground, and one of 1e15 S/m is perfect ground, on DG-s's wire, within 1e-7 of `|Z|`.
/// The second falls as `σ^-1/2`: `Γ` is 1.8e-9 short of 1 there. Free space and perfect
/// ground are ohms apart, so neither is the other's.
#[test]
fn a_finite_ground_reaches_free_space_and_perfect_ground() {
    let z = |gn: &str, basis| {
        let text = deck(SLOPED, gn, "", "EX 0 1 8 0 1 0\n");
        solve(&text, basis).z_in((1, 8))
    };
    for basis in [HallenBasis::Pulse, HallenBasis::Linear] {
        let (free, perfect) = (z("", basis), z("GN 1\n", basis));
        assert!((free - perfect).norm() > 1.0, "{free} and {perfect}");
        for (name, gn, want) in [
            ("no ground", "GN 2 0 0 0 1 0\n", free),
            ("perfect ground", "GN 2 0 0 0 13 1e15\n", perfect),
        ] {
            let apart = (z(gn, basis) - want).norm();
            println!(
                "R3 {name}, {basis:?}: {apart:.2e} Ω of |Z| {:.2} (tol 1e-7 of it)",
                want.norm()
            );
            assert!(apart <= 1e-7 * want.norm(), "{name}, {basis:?}: {apart:e}");
        }
    }
}

/// The residual a solve over ground reports is that of its own rows, images in all of
/// them, recomputed from a fresh fill and the returned currents: DG-a, DG-s, DG-v and
/// DG-s loaded, over perfect and finite ground.
#[test]
fn the_residual_over_ground_covers_the_image_rows() {
    for gn in ["GN 1\n", "GN 2 0 0 0 13 0.005\n"] {
        for (name, gws, feed, cards) in [
            ("DG-a", LEVEL, (1, 8), ""),
            ("DG-s", SLOPED, (1, 8), ""),
            ("DG-v", VEE, (2, 1), ""),
            ("DG-s loaded", SLOPED, (1, 8), "LD 4 1 5 5 50 20\n"),
        ] {
            let (t, s) = feed;
            let text = deck(gws, gn, cards, &format!("EX 0 {t} {s} 0 1 0\n"));
            let l = solve(&text, HallenBasis::Linear);
            assert_residual(&format!("{name}, {}", gn.trim()), &l, &[(l.at(feed), ONE)]);
        }
    }
}
