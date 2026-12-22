// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The linear ("hat") Hallén basis on one straight conductor (FND-504/505, PR 6
//! of the Hallén basis redesign; candidate P4c of design v2.1 §6.2).
//!
//! Pieces `0 … n−1` of one merged conductor, in index order. Column `j` is the
//! piecewise-linear current that is 1 at piece `j`'s midpoint, 0 at every other
//! midpoint and **0 at both free tips** (pinned). The unknown `I_j` stays the
//! current at midpoint `j`, so every consumer of the currents keeps its meaning.
//!
//! Hallén's equation is matched at the `n` midpoints and at the two tips: the
//! tip rows ([`TipRow`]) are full rows, the same sums as a midpoint row with the
//! observer at the tip, and they take the place of the pulse basis's free-end
//! rows. The system is solved by [`crate::linear::solve_hallen_linear`].
//!
//! Every entry is [`crate::hat_elem::hat_elem`]: the matrix ([`assemble_linear_matrix`])
//! and the tip rows both go through [`row_at`], so a tip row and a midpoint row
//! cannot be integrated two ways. The excitation and homogeneous samples come from
//! [`crate::excitation::hallen_sample_at`], the function the midpoint rows' vectors
//! are built by, and a load's entries from [`crate::excitation::hallen_load_entry_at`],
//! which is that function too: a load, an `EX 4` source and a network port are each a
//! gap at a piece's midpoint, a node of this basis ([`PlainLinear`], PR 7).

use num_complex::Complex64;

use crate::constants::C0;
use crate::geometry::Segment;
use crate::hallen_session::{HallenSessionError, ResidualRow};
use crate::hat_elem::{hat_elem, Observer};
use crate::matrix::ZMatrix;

/// One basis column: the pieces it covers, each with its weight at the piece's
/// start, midpoint and end (linear between, kinked at the midpoint).
pub(crate) type HatColumn = Vec<(usize, [f64; 3])>;

/// The pinned hat columns of one conductor whose pieces are `segs`, in order.
///
/// With `v(a, b) = h_a / (h_a + h_b)`, column `j` carries `[0, 0, v(j−1, j)]` on
/// piece `j − 1`, `[v(j−1, j), 1, v(j+1, j)]` on piece `j` (0 at a tip side) and
/// `[v(j+1, j), 0, 0]` on piece `j + 1`. The order of the entries — left
/// neighbour, right neighbour, own piece — is the order the sums are taken in.
pub(crate) fn hat_columns(segs: &[Segment]) -> Vec<HatColumn> {
    let n = segs.len();
    let h: Vec<f64> = segs.iter().map(|s| s.length).collect();
    (0..n)
        .map(|j| {
            let mut own = [0.0, 1.0, 0.0];
            let mut col = Vec::with_capacity(3);
            if j > 0 {
                let v = h[j - 1] / (h[j - 1] + h[j]);
                own[0] = v;
                col.push((j - 1, [0.0, 0.0, v]));
            }
            if j + 1 < n {
                let v = h[j + 1] / (h[j] + h[j + 1]);
                own[2] = v;
                col.push((j + 1, [v, 0.0, 0.0]));
            }
            col.push((j, own));
            col
        })
        .collect()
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

/// The linear-basis matrix of one conductor: row `i` at piece `i`'s midpoint,
/// column `j` hat `j`. Tagged [`crate::HallenBasis::Linear`].
///
/// The only builder of a linear matrix; parallel over rows from
/// [`crate::matrix::FILL_PARALLEL_MIN_SEGS`] pieces, as the pulse fill.
pub(crate) fn assemble_linear_matrix(segs: &[Segment], freq_hz: f64) -> ZMatrix {
    assemble_linear_matrix_from(segs, freq_hz, crate::matrix::FILL_PARALLEL_MIN_SEGS)
}

/// [`assemble_linear_matrix`], parallel from `par_min` pieces (a test forces
/// either arm).
fn assemble_linear_matrix_from(segs: &[Segment], freq_hz: f64, par_min: usize) -> ZMatrix {
    use rayon::prelude::*;
    let k = 2.0 * std::f64::consts::PI * freq_hz / C0;
    let cols = hat_columns(segs);
    let row = |i: usize| row_at(&Observer::midpoint_of(&segs[i]), segs, &cols, k);
    let rows: Vec<Vec<Complex64>> = if segs.len() >= par_min {
        (0..segs.len()).into_par_iter().map(row).collect()
    } else {
        (0..segs.len()).map(row).collect()
    };
    ZMatrix::linear_from_flat(segs, rows.into_iter().flatten().collect())
}

/// Hallén's equation at a free tip: `row · I − cos·C − sin·D = rhs`.
#[derive(Debug, Clone)]
pub(crate) struct TipRow {
    /// Each hat's vector potential at the tip ([`row_at`]).
    pub(crate) row: Vec<Complex64>,
    /// `cos(k·s)` at the tip, `s` in the conductor's frame.
    pub(crate) cos: f64,
    /// `sin(k·s)` at the tip.
    pub(crate) sin: f64,
    /// The source term at the tip.
    pub(crate) rhs: Complex64,
}

/// A tip row less its source term: its entries, loads included, and its
/// homogeneous samples. The same for every excitation of one frequency.
#[derive(Debug, Clone)]
struct TipGeometry {
    point: [f64; 3],
    row: Vec<Complex64>,
    cos: f64,
    sin: f64,
}

/// The plain linear route at one frequency: every solve of it — the deck's own
/// response, each network port's unit-gap response, an `EX 4` deck's unit solve —
/// goes through [`PlainLinear::solve`] with its own list of gaps (FND-504, PR 7).
///
/// The two tip rows are built once, with the loads in them; only their source
/// terms belong to one excitation, and `solve` takes those from the list it is given.
pub(crate) struct PlainLinear<'a> {
    segs: &'a [Segment],
    freq_hz: f64,
    k: f64,
    components: Vec<(usize, usize)>,
    comp_of_seg: Vec<usize>,
    tips: [TipGeometry; 2],
}

impl<'a> PlainLinear<'a> {
    /// The route for the one conductor `segs` with the per-segment series
    /// impedances `loads` (ohms; the diagonal every frontend builds, `LD` and
    /// `--loads-config` alike).
    ///
    /// The matrix it is solved with is [`assemble_linear_matrix`]'s, its midpoint
    /// rows stamped by the call every Hallén matrix takes
    /// ([`crate::stamps::stamp_hallen_load_columns`]). The tip rows are not rows of
    /// that matrix, so their share is added here: a load is a gap of `−Z_p·I_p` at
    /// piece `p`'s midpoint, where the current is the unknown `I_p` itself, and it
    /// enters every row at that piece's column.
    pub(crate) fn new(segs: &'a [Segment], freq_hz: f64, loads: &[Complex64]) -> Self {
        let n = segs.len();
        let k = 2.0 * std::f64::consts::PI * freq_hz / C0;
        let cols = hat_columns(segs);
        let (components, comp_of_seg) = crate::excitation::merged_components(segs);
        let tip = |point: [f64; 3], piece: usize| {
            // The observer is the tip on the end piece's axis, at its radius.
            let obs = Observer {
                point,
                dir: segs[piece].direction,
                radius: segs[piece].radius,
            };
            let comp = comp_of_seg[piece];
            let mut row = row_at(&obs, segs, &cols, k);
            for (p, &z_load) in loads.iter().enumerate().take(n) {
                if z_load != Complex64::new(0.0, 0.0) {
                    row[p] += crate::excitation::hallen_load_entry_at(
                        segs,
                        &components,
                        &comp_of_seg,
                        comp,
                        point,
                        k,
                        p,
                        z_load,
                    );
                }
            }
            let (cos, sin, _) = crate::excitation::hallen_sample_at(
                segs,
                &components,
                &comp_of_seg,
                comp,
                point,
                k,
                &[],
            );
            TipGeometry {
                point,
                row,
                cos,
                sin,
            }
        };
        let tips = [tip(segs[0].start, 0), tip(segs[n - 1].end, n - 1)];
        Self {
            segs,
            freq_hz,
            k,
            components,
            comp_of_seg,
            tips,
        }
    }

    /// The two tip rows for the delta gaps `sources`, start tip first.
    pub(crate) fn tip_rows(&self, sources: &[(usize, Complex64)]) -> [TipRow; 2] {
        let comp = [0, self.segs.len() - 1].map(|piece| self.comp_of_seg[piece]);
        [0, 1].map(|t| {
            let g = &self.tips[t];
            let (_, _, rhs) = crate::excitation::hallen_sample_at(
                self.segs,
                &self.components,
                &self.comp_of_seg,
                comp[t],
                g.point,
                self.k,
                sources,
            );
            TipRow {
                row: g.row.clone(),
                cos: g.cos,
                sin: g.sin,
                rhs,
            }
        })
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
        let rhs =
            crate::excitation::build_hallen_rhs_from_sources(self.segs, self.freq_hz, sources);
        let tips = self.tip_rows(sources);
        let sol =
            crate::linear::solve_hallen_linear(z, &rhs.rhs, &rhs.cos_vec, &rhs.sin_vec, &tips)
                .map_err(HallenSessionError::Solve)?;
        let (c, d) = (sol.c_hom_per_wire[0], sol.c_hom_per_wire[1]);
        Ok(LinearResponse {
            homogeneous: crate::linear::hallen_homogeneous(
                &rhs.cos_vec,
                &rhs.sin_vec,
                &sol.c_hom_per_wire,
                &[(0, self.segs.len() - 1)],
                &[],
            ),
            rhs: rhs.rhs,
            tips: tips
                .into_iter()
                .map(|t| ResidualRow {
                    homogeneous: c * t.cos + d * t.sin,
                    entries: t.row,
                    rhs: t.rhs,
                })
                .collect(),
            currents: sol.currents,
        })
    }
}

/// What one solve of the plain linear route returns: the currents, and what the
/// residual needs of the system they solve.
pub(crate) struct LinearResponse {
    pub(crate) currents: Vec<Complex64>,
    /// `cos(k·s)·C + sin(k·s)·D` at each midpoint.
    pub(crate) homogeneous: Vec<Complex64>,
    /// The source term at each midpoint.
    pub(crate) rhs: Vec<Complex64>,
    /// The two tip rows as solved.
    pub(crate) tips: Vec<ResidualRow>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excitation::build_hallen_rhs_from_sources;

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
        let cols = hat_columns(&segs);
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
        let cols = hat_columns(&segs);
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
        let cols = hat_columns(&segs);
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
        for (j, c) in hat_columns(&segs).iter().enumerate() {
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
        let cols = hat_columns(&segs);
        let n = segs.len();
        let at = |c: &HatColumn, p: usize, side: usize| {
            c.iter().find(|(q, _)| *q == p).map(|(_, w)| w[side])
        };
        assert_eq!(at(&cols[0], 0, 0), Some(0.0));
        assert_eq!(at(&cols[n - 1], n - 1, 2), Some(0.0));
    }

    /// The tip rows are [`row_at`] and [`hallen_sample_at`] at a point: called at
    /// a midpoint they must return that midpoint's matrix row and vectors bit for
    /// bit, or the two kinds of row are not one equation sampled twice.
    #[test]
    fn a_row_at_a_midpoint_is_the_assembled_row_and_vectors_bit_for_bit() {
        let segs = t27_chain();
        let cols = hat_columns(&segs);
        let k = 2.0 * std::f64::consts::PI * FREQ / C0;
        let z = assemble_linear_matrix(&segs, FREQ);
        let sources = vec![
            (6, Complex64::new(1.0, 0.0)),
            (2, Complex64::new(0.3, -0.2)),
        ];
        let rhs = build_hallen_rhs_from_sources(&segs, FREQ, &sources);
        let (components, comp_of_seg) = crate::excitation::merged_components(&segs);
        for (i, s) in segs.iter().enumerate() {
            let row = row_at(&Observer::midpoint_of(s), &segs, &cols, k);
            for (j, v) in row.iter().enumerate() {
                assert_eq!(v.to_bits_pair(), z.get(i, j).to_bits_pair(), "({i}, {j})");
            }
            let (c, sn, r) = crate::excitation::hallen_sample_at(
                &segs,
                &components,
                &comp_of_seg,
                comp_of_seg[i],
                s.midpoint,
                k,
                &sources,
            );
            assert_eq!(c.to_bits(), rhs.cos_vec[i].to_bits(), "cos {i}");
            assert_eq!(sn.to_bits(), rhs.sin_vec[i].to_bits(), "sin {i}");
            assert_eq!(r.to_bits_pair(), rhs.rhs[i].to_bits_pair(), "rhs {i}");
        }
    }

    /// I6 (PR 7 spec §8.1): the load entry a tip row takes, sampled at a midpoint, is
    /// that midpoint's entry of the stamped column, `==`; and a tip row differs from
    /// its unloaded self by that entry at the tip and nowhere else.
    #[test]
    fn a_load_entry_at_a_midpoint_is_the_stamped_columns_and_the_tips_take_it() {
        let segs = t27_chain();
        let k = 2.0 * std::f64::consts::PI * FREQ / C0;
        let (components, comp_of_seg) = crate::excitation::merged_components(&segs);
        let zero = Complex64::new(0.0, 0.0);
        let mut loads = vec![zero; segs.len()];
        loads[1] = Complex64::new(50.0, 0.0);
        loads[7] = Complex64::new(2.0, 176.0);
        let entry = |point: [f64; 3], p: usize| {
            crate::excitation::hallen_load_entry_at(
                &segs,
                &components,
                &comp_of_seg,
                0,
                point,
                k,
                p,
                loads[p],
            )
        };
        let columns = crate::excitation::hallen_load_columns(&segs, FREQ, &loads, None);
        assert_eq!(columns.iter().map(|(p, _)| *p).collect::<Vec<_>>(), [1, 7]);
        for (p, column) in &columns {
            for (m, s) in segs.iter().enumerate() {
                assert_eq!(entry(s.midpoint, *p), column[m], "row {m}, load {p}");
            }
        }
        let bare = PlainLinear::new(&segs, FREQ, &[]);
        let loaded = PlainLinear::new(&segs, FREQ, &loads);
        for (t, point) in [segs[0].start, segs[segs.len() - 1].end].iter().enumerate() {
            for (j, load) in loads.iter().enumerate() {
                let want = if *load == zero {
                    bare.tips[t].row[j]
                } else {
                    assert!(entry(*point, j).norm() > 0.0);
                    bare.tips[t].row[j] + entry(*point, j)
                };
                assert_eq!(loaded.tips[t].row[j], want, "tip {t}, column {j}");
            }
        }
    }

    #[test]
    fn serial_and_parallel_fills_are_bit_equal_and_tagged_linear() {
        let segs = t27_chain();
        let serial = assemble_linear_matrix_from(&segs, FREQ, usize::MAX);
        let parallel = assemble_linear_matrix_from(&segs, FREQ, 0);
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
        let cols = hat_columns(&segs);
        let k = 2.0 * std::f64::consts::PI * FREQ / C0;
        let sources = vec![(6, Complex64::new(1.0, 0.0))];
        let tips = PlainLinear::new(&segs, FREQ, &[]).tip_rows(&sources);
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
        assert!((tips[0].cos - tips[1].cos).abs() < 1e-15);
        assert!((tips[0].sin + tips[1].sin).abs() < 1e-15);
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
        let cols = hat_columns(&segs);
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
        let n = segs.len();
        let k = 2.0 * std::f64::consts::PI * FREQ / C0;
        let z = assemble_linear_matrix(&segs, FREQ);
        let s_of = |zz: f64| k * zz;
        let cos_vec: Vec<f64> = segs.iter().map(|s| s_of(s.midpoint[2]).cos()).collect();
        let sin_vec: Vec<f64> = segs.iter().map(|s| s_of(s.midpoint[2]).sin()).collect();
        let mut tips = PlainLinear::new(&segs, FREQ, &[]).tip_rows(&[]);
        for (t, zz) in [(0, segs[0].start[2]), (1, segs[n - 1].end[2])] {
            tips[t].cos = s_of(zz).cos();
            tips[t].sin = s_of(zz).sin();
        }
        let hom = |c: f64, d: f64, cs: f64, sn: f64| Complex64::new(c * cs + d * sn, 0.0);
        let mut in_span = tips.clone();
        for t in &mut in_span {
            t.rhs = hom(1.0, 2.0, t.cos, t.sin);
        }
        let rhs: Vec<Complex64> = cos_vec
            .iter()
            .zip(&sin_vec)
            .map(|(&c, &s)| hom(1.0, 2.0, c, s))
            .collect();
        let err = solve_hallen_linear(&z, &rhs, &cos_vec, &sin_vec, &in_span);
        assert!(
            matches!(err, Err(SolveError::ExcitationInHomogeneousSpan)),
            "{:?}",
            err.map(|s| s.currents)
        );
        // A gap at the centre is not in the span: it solves.
        let mut gap = vec![Complex64::new(0.0, 0.0); n];
        gap[n / 2] = Complex64::new(1.0, 0.0);
        assert!(solve_hallen_linear(&z, &gap, &cos_vec, &sin_vec, &tips).is_ok());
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
