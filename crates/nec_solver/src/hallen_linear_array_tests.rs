// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The linear basis on several separate conductors (FND-504/505, PR 9 spec §15.2, §17):
//! what each row of the system is made of. Conductors meet in the matrix and in the
//! transverse term only: the homogeneous constants, the source terms and the loads of one
//! conductor never enter another's rows.
//!
//! The first half reads rows and elements and solves nothing. The second solves pairs that
//! are none of the gate's arrays (P9A): [`solve`] asks the content guard first. No
//! reference stands behind these numbers; `apps/nec-cli/tests/hallen_dev.rs` holds two
//! development arrays to nec2c's limit.

use super::*;
use crate::hallen_session::linear_port_tests::{self as port, Solved};
use crate::HallenBasis;

const F: f64 = 14e6;
const ZERO: Complex64 = Complex64::new(0.0, 0.0);
/// The pieces of [`three_conductors`]: 8, 30 and 6 segments, each free end piece in thirds.
const PIECES: [usize; 3] = [12, 34, 10];

pub(super) fn segments(gws: &str) -> Vec<Segment> {
    let text = format!("CE\n{gws}GE 0\nEN\n");
    let deck = nec_parser::parse(&text).expect("parses").deck;
    crate::build_geometry(&deck).expect("geometry")
}

/// Three conductors no two of which are parallel and none of which mirrors another: a
/// straight one of two unequal cards, the second written backwards; the bent identity
/// deck (three sections); and a straight one of a single card.
pub(super) fn three_conductors() -> Vec<Segment> {
    let bent = port::identity_gws();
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
    let p = PathLinear::new(&segs, &GroundModel::FreeSpace, F, &[]).expect("open chains");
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
    // Every row of the source's conductor, the source's own included: its gap has a width
    // (FND-588).
    let want: usize = PIECES.iter().map(|n| n * n + 2 * n).sum();
    assert_eq!(own, want);
}

/// A load is a source by another name: its stamped column and its share of the tip rows
/// are exactly zero on every other conductor, and there on its own, whichever conductor
/// and piece it is on. The column is stamped on the paths the route hands the session.
#[test]
fn a_load_enters_the_rows_of_its_own_conductor_only() {
    let segs = three_conductors();
    let bare = PathLinear::new(&segs, &GroundModel::FreeSpace, F, &[]).expect("open chains");
    let of = conductor_of(&bare);
    let mut own = 0;
    for f in 0..segs.len() {
        let mut loads = vec![ZERO; segs.len()];
        loads[f] = Complex64::new(50.0, 20.0);
        let p = PathLinear::new(&segs, &GroundModel::FreeSpace, F, &loads).expect("open chains");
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
    let p = PathLinear::new(&segs, &GroundModel::FreeSpace, F, &[]).expect("open chains");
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
}

/// A straight conductor has one section, whose transverse term is measured from its last
/// tip: it is zero there, so that tip's row is the vector potential's alone, bit for bit.
/// The first tip's row has the term of the whole length.
#[test]
fn the_reference_tip_of_a_straight_conductor_takes_no_transverse_term() {
    let segs = three_conductors();
    let p = PathLinear::new(&segs, &GroundModel::FreeSpace, F, &[]).expect("open chains");
    for c in [0, 2] {
        let apart = |t: usize| {
            let (site, row) = &p.tips[2 * c + t];
            let bare = row_at(&site.obs, &p.sources, &p.cols, p.k);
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

/// `∫ φ_j(s′) · K(d) · (dir·ŝ′) ds′`, `K` the kernel's mean round the wire, at `obs` for every column, over the ground of
/// `gamma` ([`path_tests::copies`]), by panels that grow from the point of each piece
/// nearest the observer.
fn potential_by_quadrature(
    p: &PathLinear,
    gamma: Option<Complex64>,
    obs: &Observer,
) -> Vec<Complex64> {
    let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
    let unit = |src: &Segment| -> [Complex64; 3] {
        let rel = [0, 1, 2].map(|i| obs.point[i] - src.midpoint[i]);
        let (foot, h) = (dot(rel, src.direction), src.length / 2.0);
        // By vectors: the squares' difference leaves 3e-9 m off a line the observer is on.
        let perp = [0, 1, 2].map(|i| rel[i] - foot * src.direction[i]);
        let width = dot(perp, perp).sqrt().max(1e-12 * obs.radius);
        let kernel = crate::ring::reference::Beside::new(obs.radius, width);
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
                let g = half * w * kernel.green(foot - l, p.k);
                let x = l / h;
                let hats = [(-x).max(0.0), 1.0 - x.abs(), x.max(0.0)];
                for (o, hat) in out.iter_mut().zip(hats) {
                    *o += g * hat;
                }
            }
        }
        out.map(|o| o * dot(obs.dir, src.direction))
    };
    let mut out = vec![ZERO; p.segs.len()];
    for (segs, exchanged, g) in path_tests::copies(&path_tests::all_pieces(&p.sources), gamma) {
        let units: Vec<[Complex64; 3]> = segs.iter().map(unit).collect();
        for (o, col) in out.iter_mut().zip(&p.cols) {
            for &(q, w) in col {
                let w = path_tests::weights_on(w, exchanged);
                *o += (0..3).map(|i| units[q][i] * w[i]).sum::<Complex64>() * g;
            }
        }
    }
    out
}

/// The largest difference, as a fraction of its row's largest entry, between the rows of
/// `segs` over `ground` and a direct quadrature of what they stand for with the
/// reflection coefficient `gamma`: every `every`th midpoint row, every tip row and both
/// rows of every bend, by kind.
///
/// A midpoint's and a tip's row are the vector potential of every conductor along the
/// row's own, and its section's transverse term from the section's reference node to the
/// row, `∫ F(s″) cos k(s − s″) ds″`. A bend's two rows are the difference of the potential
/// along the two sections that meet there and, where the first section is not referenced
/// at the bend, its term with the cosine and, alone, with the sine. The quadrature shares
/// the integrand of the term with the product (`hat_f_n`) and nothing of the potential.
pub(super) fn rows_off_quadrature(
    segs: &[Segment],
    ground: &GroundModel,
    gamma: Option<Complex64>,
    every: usize,
) -> [f64; 3] {
    let p = PathLinear::new(segs, ground, F, &[]).expect("open chains");
    let z = p.matrix();
    let mut corner = vec![vec![ZERO; segs.len()]; segs.len()];
    for &(i, j, x) in p.corner() {
        corner[i][j] += x;
    }
    let off = |row: &[Complex64], want: &[Complex64]| {
        let size = row.iter().map(|e| e.norm()).fold(0.0, f64::max);
        let apart = row.iter().zip(want).map(|(e, w)| (e - w).norm());
        assert!(size > 0.0);
        apart.fold(0.0, f64::max) / size
    };
    let mut worst = [0.0_f64; 3];
    let mut nodes = p.nodes.chunks(2);
    for (c, path) in p.paths().iter().enumerate() {
        let starts = crate::hallen_session::section_starts(segs, path, crate::HallenBasis::Linear);
        for x in 0..starts.len() - 1 {
            let ends = section_ends(segs, path, c, &p.section_of, &starts, x);
            let term = |site: &Site| {
                let (reach, radius) = (ends.target(site).0, site.obs.radius);
                path_tests::transverse_by_quadrature(&p, gamma, &ends.frame, reach, radius)
            };
            let mut rows: Vec<(usize, &Site, Vec<Complex64>)> = path.segs[starts[x]..starts[x + 1]]
                .iter()
                .step_by(every)
                .map(|&m| {
                    let row = (0..segs.len()).map(|j| z.get(m, j) + corner[m][j]);
                    (0, &p.midpoints[m], row.collect())
                })
                .collect();
            for (t, at) in [(0, 0), (1, starts.len() - 2)] {
                if x == at {
                    let (site, row) = &p.tips[2 * c + t];
                    rows.push((1, site, row.clone()));
                }
            }
            for (kind, site, row) in rows {
                let [cos, _] = term(site);
                let want: Vec<Complex64> = potential_by_quadrature(&p, gamma, &site.obs)
                    .iter()
                    .zip(&cos)
                    .map(|(a, q)| a + q * site.sign)
                    .collect();
                worst[kind] = worst[kind].max(off(&row, &want));
            }
            // The bend at the section's end.
            if x + 2 < starts.len() {
                let node = nodes.next().expect("two rows per bend");
                let side = |i: usize, s: f64| site_at(segs, path, c, &p.section_of, i, s);
                let (before, after) = (side(starts[x + 1] - 1, 1.0), side(starts[x + 1], -1.0));
                assert_eq!(before.obs.radius, after.obs.radius);
                let along = |dir: [f64; 3]| {
                    let obs = Observer { dir, ..before.obs };
                    potential_by_quadrature(&p, gamma, &obs)
                };
                let (one, two) = (along(before.obs.dir), along(after.obs.dir));
                let mut jump: Vec<Complex64> = one.iter().zip(&two).map(|(a, b)| a - b).collect();
                if x == 0 {
                    // Referenced at this bend: no term, and nothing in the first row.
                    assert!(node[0].row.iter().all(|e| *e == ZERO));
                } else {
                    let [cos, sin] = term(&before);
                    jump.iter_mut().zip(&cos).for_each(|(e, q)| *e += q);
                    worst[2] = worst[2].max(off(&node[0].row, &sin));
                }
                worst[2] = worst[2].max(off(&node[1].row, &jump));
            }
        }
    }
    assert!(nodes.next().is_none());
    worst
}

/// Every kind of row of two and of three conductors that are not parallel, in full,
/// against a direct quadrature of what it stands for ([`rows_off_quadrature`]).
#[test]
fn a_row_is_the_quadrature_of_every_conductors_potential_and_transverse_term() {
    let skew = segments("GW 1 9 0 0 -3.1 0 0 4.2 0.001\nGW 2 7 2.1 -1.7 -0.4 2.1 2.3 3.6 0.002\n");
    // Every midpoint of the pair, and every fifth of the three conductors.
    for (segs, every) in [(skew, 1), (three_conductors(), 5)] {
        let worst = rows_off_quadrature(&segs, &GroundModel::FreeSpace, None, every);
        let shown = worst.map(|w| format!("{w:.1e}"));
        println!(
            "the full rows against quadrature, midpoints, tips, bends: {shown:?} of each \
             row's largest entry (tol 1e-9)"
        );
        assert!(worst.iter().all(|w| *w < 1e-9), "{worst:?}");
    }
}

/// FND-531's and FND-547's cases: rows of a wire that another crosses a few radii off,
/// inside and outside the two radii at which the other's ring ends.
#[test]
fn a_row_beside_a_crossing_wire_is_its_quadrature() {
    for gap in [2.2e-4, 5e-4, 1.5e-3] {
        let segs = segments(&format!(
            "GW 1 5 -2 0 0 2 0 0 0.0001\nGW 2 7 -1.1 -0.31 {gap} 1.9 0.45 {gap} 0.0002\n"
        ));
        let worst = rows_off_quadrature(&segs, &GroundModel::FreeSpace, None, 1);
        let shown = worst.map(|w| format!("{w:.1e}"));
        println!("crossed {gap:e} m apart: {shown:?} (tol 1e-9)");
        assert!(worst.iter().all(|w| *w < 1e-9), "{gap}: {worst:?}");
    }
}

/// What is not a set of open chains is refused by name, and never becomes a route of no
/// conductors (PR 9 spec §17.R7); a conductor of one piece is a section of one piece.
#[test]
fn a_geometry_that_is_no_set_of_open_chains_is_refused_by_name() {
    let slug = |segs: &[Segment]| PathLinear::new(segs, &GroundModel::FreeSpace, F, &[]).err();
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

// ---------------------------------------------------------------------------
// Solved pairs

/// The fed wire of every pair: the route table's R1, and its (5, off-centre) feed.
const FED: &str = "GW 1 21 0 0 -5.3534368 0 0 5.3534368 0.001\n";
/// 0.35 λ, parallel to it and 2 m beside it, shifted along it: nothing maps the fed wire
/// onto itself end for end.
const PARALLEL: &str = "GW 2 15 2 0 -2.7474057 2 0 4.7474057 0.001\n";
/// The same wire turned 45° about its centre, out of the plane of the two.
const SKEW: &str = "GW 2 15 2 -2.649816 -1.649816 2 2.649816 3.649816 0.001\n";

fn deck(gws: &str, cards: &str, ex: &str) -> String {
    format!("CE\n{gws}GE 0\n{cards}{ex}\nFR 0 1 0 0 14 0\nEN\n")
}

/// The routed solve, after the content guard.
fn solve(text: &str, basis: HallenBasis) -> Solved {
    let deck = nec_parser::parse(text).expect("parses").deck;
    let segs = crate::build_geometry(&deck).expect("geometry");
    crate::f15_like::assert_not_family_like(&deck, &segs, &crate::ground_model_from_deck(&deck), F);
    port::solve(text, basis)
}

/// `gws` with `cards`, 1 V at `(tag, segment)`.
fn fed(gws: &str, cards: &str, (t, s): (u32, u32), basis: HallenBasis) -> Solved {
    solve(&deck(gws, cards, &format!("EX 0 {t} {s} 0 1 0")), basis)
}

/// The `GW` card `card` written from its other end.
fn turned(card: &str) -> String {
    let f: Vec<&str> = card.split_whitespace().collect();
    format!(
        "GW {} {} {} {} {} {} {} {} {}\n",
        f[1], f[2], f[6], f[7], f[8], f[3], f[4], f[5], f[9]
    )
}

/// The largest current on wire `tag`, amperes.
fn largest(s: &Solved, tag: u32) -> f64 {
    let on = s
        .segs
        .iter()
        .zip(&s.r.currents)
        .filter(|(g, _)| g.tag == tag);
    on.map(|(_, i)| i.norm()).fold(0.0, f64::max)
}

/// One system in every spelling: the conductors in either order, each wire written from
/// either end, one at a time and both; and a bent conductor's three cards in other orders
/// beside a straight one. 1e-11 of `|Z|`, the bound of every other pair of spellings. The unfed wire's current is the
/// same in size too.
#[test]
fn a_pair_answers_the_same_in_any_spelling() {
    let bent = port::identity_gws();
    let bent: Vec<String> = bent.lines().map(|l| format!("{l}\n")).collect();
    let beside = "GW 9 13 1.4 -1.9 1.1 0.3 -4.8 5.9 0.001\n";
    // Name, spellings each with its feed, the unfed wire.
    type System = (&'static str, Vec<(String, (u32, u32))>, u32);
    let mut systems: Vec<System> = Vec::new();
    for (name, other) in [("parallel", PARALLEL), ("skew", SKEW)] {
        let (a, b) = (turned(FED), turned(other));
        systems.push((
            name,
            vec![
                (format!("{FED}{other}"), (1, 8)),
                (format!("{other}{FED}"), (1, 8)),
                (format!("{a}{other}"), (1, 14)),
                (format!("{FED}{b}"), (1, 8)),
                (format!("{b}{a}"), (1, 14)),
            ],
            2,
        ));
    }
    let (b1, b2, b3) = (&bent[0], &bent[1], &bent[2]);
    systems.push((
        "bent beside straight",
        vec![
            (format!("{b1}{b2}{b3}{beside}"), (2, 6)),
            (format!("{beside}{b1}{b2}{b3}"), (2, 6)),
            (format!("{b3}{b1}{}{b2}", turned(beside)), (2, 6)),
            (format!("{b2}{beside}{b3}{b1}"), (2, 6)),
            (format!("{b1}{}{b3}{beside}", turned(b2)), (2, 9)),
        ],
        9,
    ));
    for (name, spellings, unfed) in &systems {
        let runs: Vec<(Complex64, f64)> = spellings
            .iter()
            .map(|(gws, feed)| {
                let s = fed(gws, "", *feed, HallenBasis::Linear);
                (s.z_in(*feed), largest(&s, *unfed))
            })
            .collect();
        let (z, i) = runs[0];
        let apart = |f: &dyn Fn(&(Complex64, f64)) -> f64| runs.iter().map(f).fold(0.0, f64::max);
        let dz = apart(&|r| (r.0 - z).norm()) / z.norm();
        let di = apart(&|r| (r.1 - i).abs()) / i;
        println!("{name}: Z {z:.6}, spellings {dz:.2e} of |Z|, {di:.2e} of the unfed wire's current (tol 1e-11)");
        assert!(dz <= 1e-11, "{name}: {dz:e} of |Z|");
        assert!(di <= 1e-11, "{name}: {di:e} of the current");
        // The other conductor does something: the identity is not the isolated wire's.
        assert!(i * z.norm() > 1e-2, "{name}: {i:e} A on the unfed wire");
    }
}

/// Two wires 1e4 λ apart are two wires: the fed one reads its isolated impedance to 1e-9,
/// and the other carries less than 1e-3 of the feed current. The coupling itself, by the
/// pulse basis on the same decks, is 4e-8 Ω and 2e-5. It says nothing about how two near
/// conductors couple: a fill that left the coupling out would pass.
#[test]
fn a_wire_far_away_is_not_there() {
    const FAR: &str = "GW 2 21 214137.47 0 -5.3534368 214137.47 0 5.3534368 0.001\n";
    const FAR_SKEW: &str =
        "GW 2 21 214137.47 -3.78545146 -2.78545146 214137.47 3.78545146 4.78545146 0.001\n";
    for basis in [HallenBasis::Pulse, HallenBasis::Linear] {
        let alone = fed(FED, "", (1, 11), basis).z_in((1, 11));
        for (name, far) in [("parallel", FAR), ("skew", FAR_SKEW)] {
            let s = fed(&format!("{FED}{far}"), "", (1, 11), basis);
            let z = s.z_in((1, 11));
            let share = largest(&s, 2) * z.norm();
            println!(
                "{basis:?} {name}: {:.1e} Ω from alone (tol {:.1e}), {share:.1e} of the feed current (tol 1e-3)",
                (z - alone).norm(),
                1e-9 * alone.norm()
            );
            assert!(share <= 1e-3, "{basis:?} {name}: {share:e}");
            assert!(
                (z - alone).norm() <= 1e-9 * alone.norm(),
                "{basis:?} {name}: {z} against {alone}"
            );
        }
    }
}

/// A bend that vanishes is the straight wire beside another wire too, where the straight
/// wire has a transverse term of its own, referenced at a tip, and the bent one's sections
/// are referenced at the bend (PR 9 spec §17.S). The line through Z at 5, 6 and 7e-5 rad,
/// two sections each, read at 0 is the straight wire's Z within 1e-5 Ω: its weights there
/// sum to 6.33 in size, so two spellings' 1e-6 + 1e-9·|Z| gives 6.9e-6, and 1e-7 of
/// curvature.
///
/// Printed, not judged: the step from 4e-5 to 5e-5 rad, where the pulse basis starts to see
/// the bend, and Z's slope on either side. Beside another conductor a bend it does not see is
/// an error of first order in the angle; the linear basis sees both angles (FND-514).
#[test]
fn a_vanishing_bend_beside_a_skew_wire_is_the_straight_wire() {
    let parasite = SKEW.replace("GW 2", "GW 3");
    let judged = |feed: (u32, u32), basis: HallenBasis| {
        let z = |theta: f64| {
            let gws = format!("{}{parasite}", path_tests::nudged(theta, false));
            fed(&gws, "", feed, basis).z_in(feed)
        };
        let (straight, unseen) = (z(0.0), z(4e-5));
        let [a, b, c] = [5e-5, 6e-5, 7e-5].map(z);
        // Least squares: the mean at 6e-5 rad, less six steps of the slope per 1e-5 rad.
        let slope = (c - a) / 2.0;
        let at_zero = (a + b + c) / 3.0 - slope * 6.0;
        let apart = (at_zero - straight).norm();
        println!(
            "{feed:?} {basis:?}: the bend read at 0 is {apart:.2e} Ω from straight; step {:.3e} Ω, slope {:.3} below and {:.3} Ω/rad above",
            (a - unseen).norm(),
            (unseen - straight) / 4e-5,
            slope / 1e-5
        );
        apart
    };
    for feed in [(1, 11), (1, 14)] {
        // The pulse basis steps where the second section appears (FND-512).
        assert!(
            judged(feed, HallenBasis::Pulse) > 1e-2,
            "the clause can fail"
        );
        let apart = judged(feed, HallenBasis::Linear);
        assert!(apart <= 1e-5, "{feed:?}: {apart:e} Ω");
    }
}

/// `Y21 − Y12` between two ports on different wires, over `|Y21|`: printed, not judged.
/// Collocation is not reciprocal, in either basis; what is read is how it falls with the
/// mesh.
#[test]
fn the_reciprocity_of_a_skew_pair_is_printed() {
    let pair = |m: u32| {
        FED.replace("GW 1 21", &format!("GW 1 {}", 21 * m))
            + &SKEW.replace("GW 2 15", &format!("GW 2 {}", 15 * m))
    };
    for basis in [HallenBasis::Pulse, HallenBasis::Linear] {
        for (m, p, q) in [(1, (1, 8), (2, 5)), (3, (1, 23), (2, 14))] {
            let from = |feed, at| {
                let s = fed(&pair(m), "", feed, basis);
                s.r.currents[s.at(at)]
            };
            let (y21, y12) = (from(p, q), from(q, p));
            println!(
                "{basis:?} {m}x: |Y21 - Y12| / |Y21| = {:.2e}",
                (y21 - y12).norm() / y21.norm()
            );
            assert!(y21.norm() > 1e-6 && y12.norm() > 1e-6, "{y21} {y12}");
        }
    }
}

/// `[Y11, Y12, Y21, Y22]` between a port on each wire, from the pair's own unit solves.
fn two_port(gws: &str, p: (u32, u32), q: (u32, u32)) -> [Complex64; 4] {
    let (a, b) = (
        fed(gws, "", p, HallenBasis::Linear),
        fed(gws, "", q, HallenBasis::Linear),
    );
    let (i, j) = (a.at(p), a.at(q));
    [
        a.r.currents[i],
        b.r.currents[i],
        a.r.currents[j],
        b.r.currents[j],
    ]
}

/// What hangs on the unfed wire reaches the fed one through the two-port of the bare pair:
/// a load `Z_L` there (its columns and its share of the tip rows), a transmission line
/// between the wires (the unit-gap port solve on the other conductor). The two-port is
/// combined here, not by the product's network code. 1e-6 Ω, the bound of a load against
/// a network on one wire (I2).
#[test]
fn a_load_and_a_line_on_the_other_wire_are_the_bare_pairs_two_port() {
    let (p, q) = ((1, 8), (2, 5));
    for (name, other) in [("parallel", PARALLEL), ("skew", SKEW)] {
        let gws = format!("{FED}{other}");
        let [y11, y12, y21, y22] = two_port(&gws, p, q);
        let one = Complex64::new(1.0, 0.0);
        // The load is −Z_L·I across its gap, so V2 = −Z_L (Y21 + Y22 V2).
        let zl = Complex64::new(50.0, 20.0);
        let v2 = -zl * y21 / (one + zl * y22);
        let loaded = one / (y11 + y12 * v2);
        // A lossless line's admittances; the port of the unfed wire has no source, so the
        // antenna's and the line's currents there sum to zero.
        let (z0, beta_l) = (50.0, 2.0 * std::f64::consts::PI * F / C0 * 2.0);
        let n11 = Complex64::new(0.0, -1.0 / (z0 * beta_l.tan()));
        let n12 = Complex64::new(0.0, 1.0 / (z0 * beta_l.sin()));
        let v2 = -(y21 + n12) / (y22 + n11);
        let lined = one / (y11 + n11 + (y12 + n12) * v2);
        let bare = one / y11;
        for (what, card, want) in [
            ("LD", "LD 4 2 5 5 50 20\n", loaded),
            ("TL", "TL 1 8 2 5 50 2 0 0 0 0\n", lined),
        ] {
            let z = fed(&gws, card, p, HallenBasis::Linear).z_in(p);
            let (err, moved) = ((z - want).norm(), (z - bare).norm());
            println!("{name} {what}: {err:.2e} Ω from the two-port (tol 1e-6); it moves Z by {moved:.2} Ω");
            assert!(moved > 0.1, "{name} {what} moves Z by {moved:e}");
            assert!(err <= 1e-6, "{name} {what}: {z} against {want}");
        }
    }
}

/// A current source on one wire of a pair reads the voltage source's impedance, and every
/// current of both wires is the voltage source's, scaled: 1e-9.
#[test]
fn a_current_source_on_a_pair_is_the_scaled_voltage_source() {
    let i0 = Complex64::new(0.3, -0.7);
    for (name, other) in [("parallel", PARALLEL), ("skew", SKEW)] {
        let gws = format!("{FED}{other}");
        let v = fed(&gws, "", (1, 8), HallenBasis::Linear);
        let i = solve(&deck(&gws, "", "EX 4 1 8 0 0.3 -0.7"), HallenBasis::Linear);
        let z = v.z_in((1, 8));
        let dz = (i.r.port_voltage.expect("a port voltage") / i0 - z).norm();
        let size = largest(&i, 1);
        let di = i.r.currents.iter().zip(&v.r.currents);
        let di = di.map(|(a, b)| (a - b * z * i0).norm()).fold(0.0, f64::max) / size;
        println!("{name} EX 4: {dz:.2e} Ω, currents {di:.2e} (tol 1e-9)");
        assert!(dz <= 1e-9 && di <= 1e-9, "{name}: {dz:e} Ω, {di:e}");
        assert!(
            largest(&i, 2) > 1e-2 * size,
            "the other wire carries current"
        );
    }
}
