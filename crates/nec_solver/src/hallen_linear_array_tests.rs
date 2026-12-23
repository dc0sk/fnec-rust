// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The linear basis on several separate conductors (FND-504/505, PR 9 spec §15.2, §17):
//! what each row of the system is made of. Conductors meet in the matrix and in the
//! transverse term only: the homogeneous constants, the source terms and the loads of one
//! conductor never enter another's rows.
//!
//! The tests of this half read rows and elements and solve nothing.

use super::*;

const F: f64 = 14e6;
const ZERO: Complex64 = Complex64::new(0.0, 0.0);
/// The pieces of [`three_conductors`]: 8, 30 and 6 segments, each free end piece in thirds.
const PIECES: [usize; 3] = [12, 34, 10];

fn segments(gws: &str) -> Vec<Segment> {
    let text = format!("CE\n{gws}GE 0\nEN\n");
    let deck = nec_parser::parse(&text).expect("parses").deck;
    crate::build_geometry(&deck).expect("geometry")
}

/// Three conductors no two of which are parallel and none of which mirrors another: a
/// straight one of two unequal cards, the second written backwards; the bent identity
/// deck (three sections); and a straight one of a single card.
fn three_conductors() -> Vec<Segment> {
    let bent = crate::hallen_session::linear_port_tests::identity_gws();
    let segs = segments(&format!(
        "GW 7 5 2.5 0.4 -1 2.5 0.4 1.7 0.001\nGW 8 3 2.5 0.4 4.4 2.5 0.4 1.7 0.001\n\
         {bent}GW 9 6 -1.9 2.2 0.3 0.6 4.1 2.6 0.0015\n"
    ));
    let paths = linear_paths(&segs).expect("open chains");
    let sizes: Vec<usize> = paths.iter().map(|p| p.segs.len()).collect();
    assert_eq!(sizes, PIECES);
    segs
}

/// The conductor each piece is on, from the route's own list: what [`PathLinear::paths`]
/// hands the load stamp is under test.
fn conductor_of(p: &PathLinear) -> Vec<usize> {
    let mut of = vec![usize::MAX; p.segs.len()];
    for (c, path) in p.paths.iter().enumerate() {
        path.segs.iter().for_each(|&m| of[m] = c);
    }
    assert!(!of.contains(&usize::MAX));
    of
}

/// The source term of every midpoint and tip row is exactly zero for a source on another
/// conductor and there for one on its own; the rows of a bend have none.
#[test]
fn a_source_enters_the_rows_of_its_own_conductor_only() {
    let segs = three_conductors();
    let p = PathLinear::new(&segs, F, &[]).expect("open chains");
    let of = conductor_of(&p);
    let mut own = 0;
    for f in 0..segs.len() {
        let gap = [(f, Complex64::new(1.0, 0.3))];
        for (m, r) in p.midpoint_vectors(&gap).rhs.iter().enumerate() {
            if of[m] == of[f] {
                own += usize::from(r.norm() > 0.0);
            } else {
                assert_eq!(*r, ZERO, "the row at piece {m}, a source on piece {f}");
            }
        }
        let extra = p.extra_rows(&gap);
        assert_eq!(
            extra.len(),
            6 + 4,
            "two tips per conductor, two rows per bend"
        );
        for (t, x) in extra.iter().enumerate() {
            if t < 6 && t / 2 == of[f] {
                own += usize::from(x.rhs.norm() > 0.0);
            } else {
                assert_eq!(x.rhs, ZERO, "extra row {t}, a source on piece {f}");
            }
        }
    }
    // Every row of the source's conductor but the source's own, where sin(0) = 0.
    let want: usize = PIECES.iter().map(|n| n * (n - 1) + 2 * n).sum();
    assert_eq!(own, want);
}

/// A load is a source by another name: its stamped column and its share of the tip rows
/// are exactly zero on every other conductor, and there on its own, whichever conductor
/// and piece it is on. The column is stamped on the paths the route hands the session.
#[test]
fn a_load_enters_the_rows_of_its_own_conductor_only() {
    let segs = three_conductors();
    let bare = PathLinear::new(&segs, F, &[]).expect("open chains");
    let of = conductor_of(&bare);
    let mut own = 0;
    for f in 0..segs.len() {
        let mut loads = vec![ZERO; segs.len()];
        loads[f] = Complex64::new(50.0, 20.0);
        let p = PathLinear::new(&segs, F, &loads).expect("open chains");
        let mut z = crate::ZMatrix::linear_from_flat(&segs, vec![ZERO; segs.len() * segs.len()]);
        crate::stamps::stamp_hallen_load_columns(&mut z, &segs, F, &loads, Some(p.paths()));
        for m in 0..segs.len() {
            for j in 0..segs.len() {
                let e = z.get(m, j);
                if j == f && of[m] == of[f] {
                    own += usize::from(e.norm() > 0.0);
                } else {
                    assert_eq!(e, ZERO, "the row at piece {m}, column {j}, a load on {f}");
                }
            }
        }
        for (t, (with, without)) in p.tips.iter().zip(&bare.tips).enumerate() {
            for j in 0..segs.len() {
                let e = with.1[j] - without.1[j];
                if j == f && t / 2 == of[f] {
                    own += usize::from(e.norm() > 0.0);
                } else {
                    assert_eq!(e, ZERO, "tip row {t}, column {j}, a load on piece {f}");
                }
            }
        }
        for (with, without) in p.nodes.iter().zip(&bare.nodes) {
            assert_eq!(with.row, without.row, "a bend's row, a load on piece {f}");
        }
    }
    let want: usize = PIECES.iter().map(|n| n * (n - 1) + 2 * n).sum();
    assert_eq!(own, want);
}

/// Each conductor has its own homogeneous origin, its own sections, and rows that take
/// the constants of those sections and no others: tip rows the first and the last
/// section's of their conductor, a bend's rows the two sections that meet there.
#[test]
fn every_row_takes_the_constants_of_its_own_conductors_sections() {
    let segs = three_conductors();
    let p = PathLinear::new(&segs, F, &[]).expect("open chains");
    // The bent conductor's sections are 1 to 3.
    assert_eq!(p.section_of.iter().max(), Some(&4));
    let of = conductor_of(&p);
    let ranges = [0..1, 1..4, 4..5];
    for (m, x) in p.section_of.iter().enumerate() {
        assert!(ranges[of[m]].contains(x), "piece {m} in section {x}");
    }
    for path in p.paths() {
        let (first, last) = (path.s_mid[0], path.s_mid[path.segs.len() - 1]);
        assert!((first + last).abs() < 1e-12, "{first} and {last}");
    }
    let sections = |x: &ExtraRow| x.terms.iter().map(|t| t.0).collect::<Vec<_>>();
    let extra = p.extra_rows(&[(0, Complex64::new(1.0, 0.0))]);
    let got: Vec<Vec<usize>> = extra.iter().map(sections).collect();
    let want = [
        vec![0],
        vec![0],
        vec![1],
        vec![3],
        vec![4],
        vec![4],
        vec![1, 2],
        vec![1, 2],
        vec![2, 3],
        vec![2, 3],
    ];
    assert_eq!(got, want);
    assert_eq!(p.grouping(), Err(p.section_of.clone()));
}

/// A straight conductor has one section, whose transverse term is measured from its last
/// tip: it is zero there, so that tip's row is the vector potential's alone, bit for bit.
/// The first tip's row has the term of the whole length.
#[test]
fn the_reference_tip_of_a_straight_conductor_takes_no_transverse_term() {
    let segs = three_conductors();
    let p = PathLinear::new(&segs, F, &[]).expect("open chains");
    for c in [0, 2] {
        let apart = |t: usize| {
            let (site, row) = &p.tips[2 * c + t];
            let bare = row_at(&site.obs, &segs, &p.cols, p.k);
            let size = bare.iter().map(|b| b.norm()).fold(0.0, f64::max);
            let term = row.iter().zip(&bare).map(|(a, b)| (a - b).norm());
            (row == &bare, term.fold(0.0, f64::max) / size)
        };
        let (first, last) = (apart(0), apart(1));
        println!(
            "conductor {c}: the term is {:.2e} of the first tip's row",
            first.1
        );
        assert!(!first.0 && first.1 > 1e-2, "{first:?}");
        assert_eq!(last, (true, 0.0), "conductor {c}");
    }
}

/// `∫ φ_j(s′) · exp(−jkR)/R · (dir·ŝ′) ds′` at `obs` for every column, by panels that
/// grow from the point of each piece nearest the observer.
fn potential_by_quadrature(p: &PathLinear, obs: &Observer) -> Vec<Complex64> {
    let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
    let unit = |src: &Segment| -> [Complex64; 3] {
        let rel = [0, 1, 2].map(|i| obs.point[i] - src.midpoint[i]);
        let (foot, h) = (dot(rel, src.direction), src.length / 2.0);
        let width = (dot(rel, rel) - foot * foot)
            .max(0.0)
            .sqrt()
            .hypot(obs.radius);
        let mut cuts = vec![-h, 0.0, h, foot];
        for side in [-1.0, 1.0] {
            let mut reach = width / 2.0;
            while reach < 2.0 * h + foot.abs() {
                cuts.push(foot + side * reach);
                reach *= 1.4;
            }
        }
        cuts.retain(|c| c.abs() <= h);
        cuts.sort_by(f64::total_cmp);
        let mut out = [ZERO; 3];
        for c in cuts.windows(2) {
            let (mid, half) = ((c[0] + c[1]) / 2.0, (c[1] - c[0]) / 2.0);
            for (u, w) in crate::matrix::GL_N8.iter().zip(&crate::matrix::GL_W8) {
                let l = mid + half * u;
                let r = [0, 1, 2].map(|i| rel[i] - l * src.direction[i]);
                let r = dot(r, r).sqrt().hypot(obs.radius);
                let g = Complex64::from_polar(half * w / r, -p.k * r);
                let x = l / h;
                let hats = [(-x).max(0.0), 1.0 - x.abs(), x.max(0.0)];
                for (o, hat) in out.iter_mut().zip(hats) {
                    *o += g * hat;
                }
            }
        }
        out.map(|o| o * dot(obs.dir, src.direction))
    };
    let units: Vec<[Complex64; 3]> = p.segs.iter().map(unit).collect();
    p.cols
        .iter()
        .map(|c| {
            c.iter()
                .map(|&(q, w)| (0..3).map(|i| units[q][i] * w[i]).sum::<Complex64>())
                .sum()
        })
        .collect()
}

/// The midpoint and tip rows of two and of three conductors that are not parallel, in
/// full, against a direct quadrature of what they stand for: the vector potential of
/// every conductor along the row's own, and its section's transverse term from the
/// section's reference node to the row, `∫ F(s″) cos k(s − s″) ds″`. The quadrature shares
/// the integrand of the term with the product (`hat_f_n`) and nothing of the potential.
#[test]
fn a_row_is_the_quadrature_of_every_conductors_potential_and_transverse_term() {
    let skew = segments("GW 1 9 0 0 -3.1 0 0 4.2 0.001\nGW 2 7 2.1 -1.7 -0.4 2.1 2.3 3.6 0.002\n");
    let mut worst = 0.0_f64;
    // Every midpoint of the pair, and every fifth of the three conductors.
    for (segs, every) in [(skew, 1), (three_conductors(), 5)] {
        let p = PathLinear::new(&segs, F, &[]).expect("open chains");
        let z = p.matrix();
        let mut corner = vec![vec![ZERO; segs.len()]; segs.len()];
        for &(i, j, x) in p.corner() {
            corner[i][j] += x;
        }
        for (c, path) in p.paths().iter().enumerate() {
            let starts = crate::hallen_session::section_starts(&segs, path);
            for x in 0..starts.len() - 1 {
                let ends = section_ends(&segs, path, c, &p.section_of, &starts, x);
                let mut rows: Vec<(&Site, Vec<Complex64>)> = path.segs[starts[x]..starts[x + 1]]
                    .iter()
                    .step_by(every)
                    .map(|&m| {
                        let row = (0..segs.len()).map(|j| z.get(m, j) + corner[m][j]);
                        (&p.midpoints[m], row.collect())
                    })
                    .collect();
                for (t, at) in [(0, 0), (1, starts.len() - 2)] {
                    if x == at {
                        let (site, row) = &p.tips[2 * c + t];
                        rows.push((site, row.clone()));
                    }
                }
                for (site, row) in rows {
                    let term = path_tests::transverse_by_quadrature(
                        &p,
                        &ends.frame,
                        ends.target(site).0,
                        site.obs.radius,
                    );
                    let potential = potential_by_quadrature(&p, &site.obs);
                    let size = row.iter().map(|e| e.norm()).fold(0.0, f64::max);
                    for ((e, a), q) in row.iter().zip(&potential).zip(&term) {
                        worst = worst.max((e - a - q * site.sign).norm() / size);
                    }
                }
            }
        }
    }
    println!(
        "the full rows against quadrature: {worst:.1e} of each row's largest entry (tol 1e-9)"
    );
    assert!(worst < 1e-9, "{worst:e}");
}

/// What is not a set of open chains is refused by name, and never becomes a route of no
/// conductors (PR 9 spec §17.R7); a conductor of one piece is a section of one piece.
#[test]
fn a_geometry_that_is_no_set_of_open_chains_is_refused_by_name() {
    let slug = |segs: &[Segment]| PathLinear::new(segs, F, &[]).err();
    assert_eq!(slug(&[]), Some("unsupported-topology"));
    let tee = "GW 1 4 0 0 0 0 0 2 0.001\nGW 2 4 0 0 2 1.3 0 2 0.001\nGW 3 4 0 0 2 0 1.1 2 0.001\n";
    assert_eq!(slug(&segments(tee)), Some("unsupported-topology"));
    let beside = "GW 4 4 3 0 0 3 0 2 0.001\n";
    assert_eq!(
        slug(&segments(&format!("{tee}{beside}"))),
        Some("unsupported-topology")
    );
    // A one-segment card is cut in thirds at its free ends, so a piece alone is built here.
    let mut piece = segments("GW 5 1 5 0 0 5 0 0.5 0.001\n")[1].clone();
    piece.global_index = 0;
    assert_eq!(
        slug(std::slice::from_ref(&piece)),
        Some("one-segment-section")
    );
    let mut two = segments(beside);
    piece.global_index = two.len();
    piece.wire = two[0].wire + 1;
    two.push(piece);
    assert_eq!(slug(&two), Some("one-segment-section"));
    assert_eq!(slug(&segments(beside)), None);
}
