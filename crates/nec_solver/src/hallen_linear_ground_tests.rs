// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The linear basis over ground (FND-504/505, PR 9 spec §18, §18.R): what the images add
//! to a row. A row sums over the pieces and their images, and over nothing else that the
//! ground knows of.
//!
//! Nothing here is solved: rows and elements are read.

use super::array_tests::{rows_off_quadrature, segments, three_conductors};
use super::*;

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
