// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The linear ("hat") Hallén basis on one conductor path (FND-504/505, PR 6 to PR 8
//! of the Hallén basis redesign; candidate P4c of design v2.1 §6.2).
//!
//! The pieces of one open chain in walk order, each with its sign (+1 walked start to
//! end) and the arc length of its midpoint. Column `j` is the piecewise-linear current
//! that is 1 at piece `j`'s midpoint, 0 at every other midpoint and **0 at both free
//! tips** (pinned), linear in arc length between them. The unknown `I_j` stays the
//! current at midpoint `j` in piece `j`'s own sense, so every consumer of the currents
//! keeps its meaning and the matrix stays in deck order.
//!
//! Hallén's equation is matched at the `n` midpoints and at the two tips: the tip rows
//! are full rows, the same sums as a midpoint row with the observer at the tip, and
//! they take the place of the pulse basis's free-end rows. The system is solved by
//! [`crate::linear::solve_hallen_linear`].
//!
//! Every row is one [`Site`], a point on the path with the tangent it is seen along:
//! its entries are [`row_at`]'s, its `cos`, `sin` and source term
//! [`PathLinear::sample`]'s, so no kind of row can be integrated or sampled two ways. A
//! load, an `EX 4` source and a network port are each a gap at a piece's midpoint, a
//! node of this basis (PR 7), and enter through
//! [`crate::excitation::path_gap_entry`], the function the pulse basis's path vectors
//! are built by.

use num_complex::Complex64;

use crate::constants::C0;
use crate::excitation::HallenRhs;
use crate::geometry::{ConductorPath, Segment};
use crate::hallen_session::{HallenSessionError, ResidualRow};
use crate::hat_elem::{hat_elem, Observer};
use crate::matrix::ZMatrix;

/// One basis column: the pieces it covers, each with its weight at the piece's
/// start, midpoint and end (linear between, kinked at the midpoint), in the piece's
/// own sense.
pub(crate) type HatColumn = Vec<(usize, [f64; 3])>;

/// The pinned hat columns of one conductor path, by deck index.
///
/// In walk order, with `v(a, b) = h_a / (h_a + h_b)`, column `j` carries
/// `[0, 0, v(j−1, j)]` on piece `j − 1`, `[v(j−1, j), 1, v(j+1, j)]` on piece `j` (0 at
/// a tip side) and `[v(j+1, j), 0, 0]` on piece `j + 1`, whether or not the wire bends
/// between them. In a piece's own sense those weights are multiplied by the product of
/// the two signs, and the start and end swapped on a piece walked in reverse: the only
/// place a sign enters the fill. The order of the entries — previous neighbour, next
/// neighbour, own piece — is the order the sums are taken in.
pub(crate) fn hat_columns(segs: &[Segment], path: &ConductorPath) -> Vec<HatColumn> {
    let n = path.segs.len();
    let h: Vec<f64> = path.segs.iter().map(|&m| segs[m].length).collect();
    let mut cols = vec![HatColumn::new(); segs.len()];
    for j in 0..n {
        // `w` in walk sense, on the piece at position `p`.
        let entry = |p: usize, w: [f64; 3]| {
            let sign = path.signs[p] * path.signs[j];
            let w = if path.signs[p] < 0.0 {
                [w[2], w[1], w[0]]
            } else {
                w
            };
            (path.segs[p], w.map(|x| x * sign))
        };
        let mut own = [0.0, 1.0, 0.0];
        let col = &mut cols[path.segs[j]];
        if j > 0 {
            let v = h[j - 1] / (h[j - 1] + h[j]);
            own[0] = v;
            col.push(entry(j - 1, [0.0, 0.0, v]));
        }
        if j + 1 < n {
            let v = h[j + 1] / (h[j] + h[j + 1]);
            own[2] = v;
            col.push(entry(j + 1, [v, 0.0, 0.0]));
        }
        col.push(entry(j, own));
    }
    cols
}

/// One row of the linear system at an observer: entry `j` is column `j`'s
/// vector potential there.
pub(crate) fn row_at(
    obs: &Observer,
    segs: &[Segment],
    cols: &[HatColumn],
    k: f64,
) -> Vec<Complex64> {
    cols.iter()
        .map(|c| c.iter().map(|&(p, w)| hat_elem(obs, &segs[p], k, w)).sum())
        .collect()
}

/// A point on the path at which Hallén's equation is written.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Site {
    /// The point, the direction the vector potential is taken along, and the radius.
    obs: Observer,
    /// The straight section whose `(C, D)` the row takes.
    section: usize,
    /// Arc length, from the path's homogeneous origin.
    s: f64,
    /// `obs.dir` against the walk: −1 at the midpoint of a piece walked in reverse,
    /// whose row is written in its own sense; +1 at a tip.
    sign: f64,
}

/// A row of the linear system that is not a row of its matrix:
/// `row · I − Σ (cos·C_g + sin·D_g) = rhs` over `terms`, each `(section g, cos, sin)`.
#[derive(Debug, Clone)]
pub(crate) struct ExtraRow {
    pub(crate) row: Vec<Complex64>,
    pub(crate) terms: Vec<(usize, f64, f64)>,
    pub(crate) rhs: Complex64,
}

/// The one path of `segs` the linear route solves, or the slug of what it is instead:
/// `several-conductors` for anything but one open chain of two or more pieces (user
/// decision D1 of 2026-12-21: no family of several is registered).
pub(crate) fn linear_path(segs: &[Segment]) -> Result<ConductorPath, &'static str> {
    let mut paths = crate::geometry::build_conductor_paths(segs).unwrap_or_default();
    match paths.pop() {
        Some(p) if paths.is_empty() && p.segs.len() >= 2 => {
            if crate::hallen_session::section_starts(segs, &p).len() > 2 {
                return Err("conductor-paths");
            }
            Ok(p)
        }
        _ => Err("several-conductors"),
    }
}

/// The linear route at one frequency: every solve of it — the deck's own response, each
/// network port's unit-gap response, an `EX 4` deck's unit solve — goes through
/// [`PathLinear::solve`] with its own list of gaps (FND-504, PR 7).
///
/// The rows beyond the matrix's are built once, with the loads in them; only their
/// source terms belong to one excitation, and `solve` takes those from the list it is
/// given.
pub(crate) struct PathLinear<'a> {
    segs: &'a [Segment],
    k: f64,
    /// The path, its arc lengths measured from the mean of its first and last
    /// midpoints': the homogeneous origin.
    path: ConductorPath,
    cols: Vec<HatColumn>,
    /// The section of each piece, by deck index.
    section_of: Vec<usize>,
    /// The midpoint of each piece, by deck index.
    midpoints: Vec<Site>,
    /// The free tips, in walk order, and their rows' entries, loads included.
    tips: [(Site, Vec<Complex64>); 2],
}

impl<'a> PathLinear<'a> {
    /// The route for the one conductor path of `segs` with the per-segment series
    /// impedances `loads` (ohms; the diagonal every frontend builds, `LD` and
    /// `--loads-config` alike), or [`linear_path`]'s slug.
    ///
    /// The matrix it is solved with is [`Self::matrix`]'s, its midpoint rows stamped by
    /// the call every Hallén matrix takes ([`crate::stamps::stamp_hallen_load_columns`])
    /// on [`Self::path`]. The tip rows are not rows of that matrix, so their share is
    /// added here: a load is a gap of `−Z_p·I_p` at piece `p`'s midpoint, where the
    /// current is the unknown `I_p` itself, and it enters every row at that piece's
    /// column.
    pub(crate) fn new(
        segs: &'a [Segment],
        freq_hz: f64,
        loads: &[Complex64],
    ) -> Result<Self, &'static str> {
        let k = 2.0 * std::f64::consts::PI * freq_hz / C0;
        let mut path = linear_path(segs)?;
        let n = path.segs.len();
        let origin = (path.s_mid[0] + path.s_mid[n - 1]) / 2.0;
        path.s_mid.iter_mut().for_each(|s| *s -= origin);
        let cols = hat_columns(segs, &path);
        let section_of = vec![0; segs.len()];

        // The site at position `i`'s midpoint (0), entry (−1) or exit (+1), along the
        // walk.
        let site = |i: usize, side: f64| {
            let sg = &segs[path.segs[i]];
            let sign = path.signs[i];
            let point = if side == 0.0 {
                sg.midpoint
            } else if side * sign > 0.0 {
                sg.end
            } else {
                sg.start
            };
            Site {
                obs: Observer {
                    point,
                    dir: sg.direction.map(|d| d * sign),
                    radius: sg.radius,
                },
                section: section_of[path.segs[i]],
                s: path.s_mid[i] + side * sg.length / 2.0,
                sign: 1.0,
            }
        };
        let mut midpoints = vec![site(0, 0.0); segs.len()];
        for (i, &m) in path.segs.iter().enumerate() {
            midpoints[m] = Site {
                obs: Observer::midpoint_of(&segs[m]),
                sign: path.signs[i],
                ..site(i, 0.0)
            };
        }
        let tips = [site(0, -1.0), site(n - 1, 1.0)].map(|t| {
            let mut row = row_at(&t.obs, segs, &cols, k);
            for (p, &z_load) in loads.iter().enumerate().take(n) {
                if z_load != Complex64::new(0.0, 0.0) {
                    row[p] += gap_at(&midpoints, &t, p, z_load, k);
                }
            }
            (t, row)
        });
        Ok(Self {
            segs,
            k,
            path,
            cols,
            section_of,
            midpoints,
            tips,
        })
    }

    /// The path the route solves on, in its own frame: what the loads are stamped on.
    pub(crate) fn path(&self) -> &ConductorPath {
        &self.path
    }

    /// The matrix of the route, unloaded: row `i` at piece `i`'s midpoint, column `j`
    /// hat `j`. Tagged [`crate::HallenBasis::Linear`].
    ///
    /// The only builder of a linear matrix; parallel over rows from
    /// [`crate::matrix::FILL_PARALLEL_MIN_SEGS`] pieces, as the pulse fill.
    pub(crate) fn matrix(&self) -> ZMatrix {
        self.matrix_from(crate::matrix::FILL_PARALLEL_MIN_SEGS)
    }

    /// [`Self::matrix`], parallel from `par_min` pieces (a test forces either arm).
    fn matrix_from(&self, par_min: usize) -> ZMatrix {
        use rayon::prelude::*;
        let row = |i: usize| row_at(&self.midpoints[i].obs, self.segs, &self.cols, self.k);
        let rows: Vec<Vec<Complex64>> = if self.segs.len() >= par_min {
            (0..self.segs.len()).into_par_iter().map(row).collect()
        } else {
            (0..self.segs.len()).map(row).collect()
        };
        ZMatrix::linear_from_flat(self.segs, rows.into_iter().flatten().collect())
    }

    /// `(cos(k·s), sin(k·s), P(s))` of Hallén's equation at a site, each times the
    /// site's sign: `P` is the source term of the delta gaps `sources` (segment,
    /// volts), one function of arc length along the whole path.
    pub(crate) fn sample(
        &self,
        at: &Site,
        sources: &[(usize, Complex64)],
    ) -> (f64, f64, Complex64) {
        let mut rhs = Complex64::new(0.0, 0.0);
        for &(f, v) in sources {
            rhs += gap_at(&self.midpoints, at, f, v, self.k);
        }
        let (sin, cos) = (self.k * at.s).sin_cos();
        (at.sign * cos, at.sign * sin, rhs)
    }

    /// The midpoint rows' vectors for the delta gaps `sources`.
    pub(crate) fn midpoint_vectors(&self, sources: &[(usize, Complex64)]) -> HallenRhs {
        let mut out = HallenRhs {
            rhs: Vec::new(),
            cos_vec: Vec::new(),
            sin_vec: Vec::new(),
        };
        for m in &self.midpoints {
            let (c, s, r) = self.sample(m, sources);
            out.cos_vec.push(c);
            out.sin_vec.push(s);
            out.rhs.push(r);
        }
        out
    }

    /// The rows beyond the matrix's for the delta gaps `sources`: the two tip rows, in
    /// walk order.
    pub(crate) fn extra_rows(&self, sources: &[(usize, Complex64)]) -> Vec<ExtraRow> {
        self.tips
            .iter()
            .map(|(t, row)| {
                let (cos, sin, rhs) = self.sample(t, sources);
                ExtraRow {
                    row: row.clone(),
                    terms: vec![(t.section, cos, sin)],
                    rhs,
                }
            })
            .collect()
    }

    /// The residual's row grouping ([`crate::hallen_session::ResidualInputs::grouping`]).
    pub(crate) fn grouping(&self) -> Result<Vec<(usize, usize)>, Vec<usize>> {
        Ok(vec![(0, self.segs.len() - 1)])
    }

    /// The response to the delta gaps `sources` (segment, volts); `z` is the linear
    /// matrix with the same loads stamped.
    ///
    /// An empty list is an error, not a zero answer: a current-driven deck has no
    /// delta gap, so a caller that read the deck's gaps there would solve nothing.
    pub(crate) fn solve(
        &self,
        z: &ZMatrix,
        sources: &[(usize, Complex64)],
    ) -> Result<LinearResponse, HallenSessionError> {
        if sources.is_empty() {
            return Err(HallenSessionError::Excitation(
                "the linear Hallén route was asked for the response to no source".into(),
            ));
        }
        let v = self.midpoint_vectors(sources);
        let extra = self.extra_rows(sources);
        let sol = crate::linear::solve_hallen_linear(z, &v, &self.section_of, &extra)
            .map_err(HallenSessionError::Solve)?;
        let c = &sol.c_hom_per_wire;
        let sections = c.len() / 2;
        Ok(LinearResponse {
            homogeneous: crate::linear::hallen_homogeneous_paths(
                &v.cos_vec,
                &v.sin_vec,
                c,
                &self.section_of,
            ),
            rhs: v.rhs,
            extra_rows: extra
                .into_iter()
                .map(|t| ResidualRow {
                    homogeneous: t
                        .terms
                        .iter()
                        .map(|&(g, cos, sin)| c[g] * cos + c[sections + g] * sin)
                        .sum(),
                    entries: t.row,
                    rhs: t.rhs,
                })
                .collect(),
            currents: sol.currents,
        })
    }
}

/// The source term of a gap of `volts` across piece `f`'s midpoint, in its own sense,
/// at the site `at`. A load `Z_p` there is a gap of `Z_p` volts per ampere.
fn gap_at(midpoints: &[Site], at: &Site, f: usize, volts: Complex64, k: f64) -> Complex64 {
    let src = &midpoints[f];
    crate::excitation::path_gap_entry(k, (at.s - src.s).abs(), volts, at.sign * src.sign)
}

/// What one solve of the linear route returns: the currents, and what the residual
/// needs of the system they solve.
pub(crate) struct LinearResponse {
    pub(crate) currents: Vec<Complex64>,
    /// `cos(k·s)·C + sin(k·s)·D` of each midpoint's section.
    pub(crate) homogeneous: Vec<Complex64>,
    /// The source term at each midpoint.
    pub(crate) rhs: Vec<Complex64>,
    /// The rows beyond the matrix's, as solved ([`PathLinear::extra_rows`]).
    pub(crate) extra_rows: Vec<ResidualRow>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The route on `segs`, which must be one path.
    fn route<'a>(segs: &'a [Segment], loads: &[Complex64]) -> PathLinear<'a> {
        PathLinear::new(segs, FREQ, loads).expect("one conductor path")
    }

    fn columns(segs: &[Segment]) -> Vec<HatColumn> {
        hat_columns(segs, &linear_path(segs).expect("one conductor path"))
    }

    const FREQ: f64 = 14.0e6;
    const RADIUS: f64 = 1e-3;

    /// One straight conductor along z from `z0`, pieces of the given lengths.
    fn chain(z0: f64, lengths: &[f64]) -> Vec<Segment> {
        let mut segs = Vec::new();
        let mut z = z0;
        for (i, &l) in lengths.iter().enumerate() {
            segs.push(Segment {
                tag: 1,
                tag_index: u32::try_from(i + 1).expect("a short chain"),
                wire: 1,
                abs_index: u32::try_from(i + 1).expect("a short chain"),
                global_index: i,
                start: [0.0, 0.0, z],
                end: [0.0, 0.0, z + l],
                midpoint: [0.0, 0.0, z + l / 2.0],
                direction: [0.0, 0.0, 1.0],
                length: l,
                radius: RADIUS,
                part: crate::geometry::SegmentPart::Whole,
            });
            z += l;
        }
        segs
    }

    /// A non-uniform chain with a T27 end at each side (PR 5 §6): a uniform chain
    /// cannot see `v(a, b)` written as `v(b, a)`, both being 1/2.
    fn t27_chain() -> Vec<Segment> {
        let d = 0.97;
        let mut l = vec![d / 81.0, d / 81.0, d / 81.0, d * 26.0 / 27.0];
        l.extend([d; 5]);
        l.extend([d * 26.0 / 27.0, d / 81.0, d / 81.0, d / 81.0]);
        chain(-3.0, &l)
    }

    /// `φ_j(z)` from the columns: the weight of column `j` at axial position `z`.
    fn phi(segs: &[Segment], col: &HatColumn, z: f64) -> f64 {
        for &(p, w) in col {
            let s = &segs[p];
            let (a, m, b) = (s.start[2], s.midpoint[2], s.end[2]);
            if z >= a && z <= b {
                return if z <= m {
                    w[0] + (w[1] - w[0]) * (z - a) / (m - a)
                } else {
                    w[1] + (w[2] - w[1]) * (z - m) / (b - m)
                };
            }
        }
        0.0
    }

    fn samples(segs: &[Segment]) -> Vec<f64> {
        let lo = segs[0].midpoint[2];
        let hi = segs[segs.len() - 1].midpoint[2];
        let mut zs: Vec<f64> = (0..=400)
            .map(|i| lo + (hi - lo) * f64::from(i) / 400.0)
            .collect();
        zs.extend(segs.iter().map(|s| s.start[2]));
        zs.extend(segs.iter().map(|s| s.midpoint[2]));
        zs.retain(|z| *z >= lo && *z <= hi);
        zs
    }

    #[test]
    fn hats_are_a_partition_of_unity_between_the_end_midpoints_and_zero_at_the_tips() {
        let segs = t27_chain();
        let cols = columns(&segs);
        for z in samples(&segs) {
            let sum: f64 = cols.iter().map(|c| phi(&segs, c, z)).sum();
            assert!((sum - 1.0).abs() < 1e-12, "Σφ({z}) = {sum}");
        }
        for tip in [segs[0].start[2], segs[segs.len() - 1].end[2]] {
            let sum: f64 = cols.iter().map(|c| phi(&segs, c, tip)).sum();
            assert!(sum.abs() < 1e-15, "Σφ at the tip {tip} = {sum}");
        }
    }

    #[test]
    fn hat_j_is_one_at_its_own_midpoint_and_zero_at_every_other() {
        let segs = t27_chain();
        let cols = columns(&segs);
        for (j, c) in cols.iter().enumerate() {
            for (i, s) in segs.iter().enumerate() {
                let want = if i == j { 1.0 } else { 0.0 };
                let got = phi(&segs, c, s.midpoint[2]);
                assert!((got - want).abs() < 1e-12, "φ_{j}(m_{i}) = {got}");
            }
        }
    }

    #[test]
    fn hats_reproduce_a_linear_function_between_the_end_midpoints() {
        let segs = t27_chain();
        let cols = columns(&segs);
        for z in samples(&segs) {
            let sum: f64 = cols
                .iter()
                .zip(&segs)
                .map(|(c, s)| s.midpoint[2] * phi(&segs, c, z))
                .sum();
            assert!((sum - z).abs() < 1e-12, "Σ m_j φ_j({z}) = {sum}");
        }
    }

    #[test]
    fn each_hat_is_continuous_across_every_piece_boundary() {
        let segs = t27_chain();
        for (j, c) in columns(&segs).iter().enumerate() {
            let weight = |p: usize, side: usize| {
                c.iter()
                    .find(|(q, _)| *q == p)
                    .map_or(0.0, |(_, w)| w[side])
            };
            for p in 0..segs.len() - 1 {
                assert_eq!(
                    weight(p, 2),
                    weight(p + 1, 0),
                    "column {j}: piece {p}'s end against piece {}'s start",
                    p + 1
                );
            }
        }
    }

    #[test]
    fn the_end_hats_are_pinned_to_zero_at_their_tips() {
        let segs = t27_chain();
        let cols = columns(&segs);
        let n = segs.len();
        let at = |c: &HatColumn, p: usize, side: usize| {
            c.iter().find(|(q, _)| *q == p).map(|(_, w)| w[side])
        };
        assert_eq!(at(&cols[0], 0, 0), Some(0.0));
        assert_eq!(at(&cols[n - 1], n - 1, 2), Some(0.0));
    }

    /// Every kind of row is [`row_at`] and [`PathLinear::sample`] at a site. Called at a
    /// midpoint they must return that midpoint's matrix row and vectors bit for bit, or
    /// the kinds of row are not one equation sampled twice.
    #[test]
    fn a_row_at_a_midpoint_is_the_assembled_row_and_vectors_bit_for_bit() {
        let segs = t27_chain();
        let p = route(&segs, &[]);
        let z = p.matrix();
        let sources = vec![
            (6, Complex64::new(1.0, 0.0)),
            (2, Complex64::new(0.3, -0.2)),
        ];
        let v = p.midpoint_vectors(&sources);
        for (i, s) in segs.iter().enumerate() {
            // A tip's site, moved to the midpoint.
            let at = Site {
                obs: Observer {
                    point: s.midpoint,
                    ..p.tips[0].0.obs
                },
                s: p.path.s_mid[i],
                ..p.tips[0].0
            };
            let row = row_at(&at.obs, &segs, &p.cols, p.k);
            for (j, x) in row.iter().enumerate() {
                assert_eq!(x.to_bits_pair(), z.get(i, j).to_bits_pair(), "({i}, {j})");
            }
            let (c, sn, r) = p.sample(&at, &sources);
            assert_eq!(c.to_bits(), v.cos_vec[i].to_bits(), "cos {i}");
            assert_eq!(sn.to_bits(), v.sin_vec[i].to_bits(), "sin {i}");
            assert_eq!(r.to_bits_pair(), v.rhs[i].to_bits_pair(), "rhs {i}");
        }
    }

    /// I6 (PR 7 spec §8.1): the load entry a tip row takes, sampled at a midpoint, is
    /// that midpoint's entry of the stamped column, `==`; and a tip row differs from
    /// its unloaded self by that entry at the tip and nowhere else.
    #[test]
    fn a_load_entry_at_a_midpoint_is_the_stamped_columns_and_the_tips_take_it() {
        let segs = t27_chain();
        let zero = Complex64::new(0.0, 0.0);
        let mut loads = vec![zero; segs.len()];
        loads[1] = Complex64::new(50.0, 0.0);
        loads[7] = Complex64::new(2.0, 176.0);
        let bare = route(&segs, &[]);
        let loaded = route(&segs, &loads);
        let entry = |at: &Site, p: usize| gap_at(&bare.midpoints, at, p, loads[p], bare.k);
        let paths = std::slice::from_ref(bare.path());
        let columns = crate::excitation::hallen_load_columns(&segs, FREQ, &loads, Some(paths));
        assert_eq!(columns.iter().map(|(p, _)| *p).collect::<Vec<_>>(), [1, 7]);
        for (p, column) in &columns {
            for (m, at) in bare.midpoints.iter().enumerate() {
                assert_eq!(entry(at, *p), column[m], "row {m}, load {p}");
            }
        }
        for t in 0..2 {
            let at = &bare.tips[t].0;
            for (j, load) in loads.iter().enumerate() {
                let want = if *load == zero {
                    bare.tips[t].1[j]
                } else {
                    assert!(entry(at, j).norm() > 0.0);
                    bare.tips[t].1[j] + entry(at, j)
                };
                assert_eq!(loaded.tips[t].1[j], want, "tip {t}, column {j}");
            }
        }
    }

    #[test]
    fn serial_and_parallel_fills_are_bit_equal_and_tagged_linear() {
        let segs = t27_chain();
        let p = route(&segs, &[]);
        let serial = p.matrix_from(usize::MAX);
        let parallel = p.matrix_from(0);
        assert_eq!(serial.basis(), crate::HallenBasis::Linear);
        assert_eq!(parallel.basis(), crate::HallenBasis::Linear);
        assert_eq!(serial.seg_lengths().len(), segs.len());
        for i in 0..segs.len() {
            for j in 0..segs.len() {
                assert_eq!(
                    serial.get(i, j).to_bits_pair(),
                    parallel.get(i, j).to_bits_pair()
                );
            }
        }
    }

    /// The tip observer sits at the physical end, on the end piece's axis.
    #[test]
    fn the_tip_rows_sample_at_the_physical_ends() {
        let segs = t27_chain();
        let cols = columns(&segs);
        let k = 2.0 * std::f64::consts::PI * FREQ / C0;
        let sources = vec![(6, Complex64::new(1.0, 0.0))];
        let tips = route(&segs, &[]).extra_rows(&sources);
        assert_eq!(tips.len(), 2);
        let n = segs.len();
        for (t, (point, piece)) in [(segs[0].start, 0), (segs[n - 1].end, n - 1)]
            .iter()
            .enumerate()
        {
            let obs = Observer {
                point: *point,
                dir: segs[*piece].direction,
                radius: segs[*piece].radius,
            };
            assert_eq!(tips[t].row, row_at(&obs, &segs, &cols, k), "tip {t}");
        }
        // A centred feed on a symmetric chain: the two tips see the same source
        // term and cos, and opposite sin.
        assert!((tips[0].rhs - tips[1].rhs).norm() < 1e-15);
        let [(_, c0, s0), (_, c1, s1)] = [tips[0].terms[0], tips[1].terms[0]];
        assert!((c0 - c1).abs() < 1e-15);
        assert!((s0 + s1).abs() < 1e-15);
    }

    /// A10 (v2.1 §5.3; PR 6 spec §4.8): the far field reads the currents as pulses
    /// (`farfield.rs`: `Σ Iₙ·Lₙ·e^{jk r̂·mₙ}`). On F1.U.n11's linear currents, the
    /// broadside directivity that integration gives against the one from the
    /// currents integrated along the hats themselves; above 0.01 dB is a finding.
    /// The pattern is normalised by its own integral, so an error common to every
    /// angle cancels: this sees the pattern's shape only.
    #[test]
    fn the_pulse_read_far_field_of_linear_currents_is_within_0p01_db() {
        let deck = nec_parser::parse(
            "GW 1 11 0 0 -5.3534368 0 0 5.3534368 0.001\nGE 0\nEX 0 1 6 0 1 0\n\
             FR 0 1 0 0 14 0\nEN\n",
        )
        .expect("parses")
        .deck;
        let segs = crate::build_geometry(&deck).expect("geometry");
        let zero = vec![Complex64::new(0.0, 0.0); segs.len()];
        let mut z = crate::assemble_z_matrix(&segs, FREQ);
        let r = crate::solve_hallen_routed(
            &deck,
            &segs,
            &mut z,
            FREQ,
            &zero,
            crate::HallenBasis::Linear,
        )
        .expect("solves");
        let i = &r.currents;
        let k = 2.0 * std::f64::consts::PI * FREQ / crate::constants::C0;
        let cols = columns(&segs);
        let current_at = |zz: f64| -> Complex64 {
            cols.iter()
                .zip(i)
                .map(|(c, ij)| ij * phi(&segs, c, zz))
                .sum()
        };
        // |F(θ)|² for a z-directed wire, both ways.
        let pulse = |th: f64| -> f64 {
            let f: Complex64 = segs
                .iter()
                .zip(i)
                .map(|(s, ij)| {
                    ij * s.length * Complex64::from_polar(1.0, k * s.midpoint[2] * th.cos())
                })
                .sum();
            (f * th.sin()).norm_sqr()
        };
        let hats = |th: f64| -> f64 {
            let mut f = Complex64::new(0.0, 0.0);
            for s in &segs {
                let q = 400;
                let h = s.length / f64::from(q);
                for m in 0..q {
                    let zz = s.start[2] + (f64::from(m) + 0.5) * h;
                    f += current_at(zz) * h * Complex64::from_polar(1.0, k * zz * th.cos());
                }
            }
            (f * th.sin()).norm_sqr()
        };
        let directivity_db = |p: &dyn Fn(f64) -> f64| {
            let n = 720;
            let dth = std::f64::consts::PI / f64::from(n);
            let total: f64 = (0..n)
                .map(|m| {
                    let th = (f64::from(m) + 0.5) * dth;
                    p(th) * th.sin() * dth
                })
                .sum();
            10.0 * (2.0 * p(std::f64::consts::FRAC_PI_2) / total).log10()
        };
        let (dp, dh) = (directivity_db(&pulse), directivity_db(&hats));
        println!(
            "F1.U.n11 linear currents, broadside: pulse-read {dp:.4} dBi, hat-read {dh:.4} dBi"
        );
        assert!(
            (dp - dh).abs() < 0.01,
            "{dp} against {dh}: a finding (v2.1 §5.3)"
        );
        assert!(
            (dp - 2.16).abs() < 0.05,
            "a half-wave dipole's directivity: {dp}"
        );
    }

    /// The linear solve refuses an excitation its two homogeneous columns absorb
    /// whole (the span check, FND-227), tip rows included, and solves one they
    /// do not.
    #[test]
    fn the_linear_solve_refuses_an_excitation_in_the_homogeneous_span() {
        use crate::linear::{solve_hallen_linear, SolveError};
        let segs = chain(-3.0, &[0.6; 10]);
        let p = route(&segs, &[]);
        let z = p.matrix();
        // Every term, midpoints and tips, set to a combination of the two.
        let hom = |c: f64, s: f64| Complex64::new(c + 2.0 * s, 0.0);
        let mut v = p.midpoint_vectors(&[]);
        v.rhs = v
            .cos_vec
            .iter()
            .zip(&v.sin_vec)
            .map(|(&c, &s)| hom(c, s))
            .collect();
        let mut tips = p.extra_rows(&[]);
        for t in &mut tips {
            let (_, c, s) = t.terms[0];
            t.rhs = hom(c, s);
        }
        let err = solve_hallen_linear(&z, &v, &p.section_of, &tips);
        assert!(
            matches!(err, Err(SolveError::ExcitationInHomogeneousSpan)),
            "{:?}",
            err.map(|s| s.currents)
        );
        // A gap at the centre is not in the span: it solves.
        let gap = [(segs.len() / 2, Complex64::new(1.0, 0.0))];
        assert!(p.solve(&z, &gap).is_ok());
    }

    trait Bits {
        fn to_bits_pair(&self) -> (u64, u64);
    }
    impl Bits for Complex64 {
        fn to_bits_pair(&self) -> (u64, u64) {
            (self.re.to_bits(), self.im.to_bits())
        }
    }
}
