// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

// Numerical matrix algorithms legitimately use index-based loops.
#![allow(clippy::needless_range_loop)]

//! Dense complex linear solver: LU factorisation with partial pivoting.
//!
//! Solves Z·I = V for the segment current vector I.
//!
//! The implementation is a straightforward in-place Gaussian elimination with
//! partial (row) pivoting.  It is adequate for the segment counts expected in
//! Phase 1 (up to a few hundred segments).  A LAPACK or GPU back-end can
//! replace this path later via the `nec_accel` crate.

use num_complex::Complex64;
use rayon::prelude::*;

use crate::basis::{ContinuityTransform, SinusoidalTransform};
use crate::hallen_basis::HallenBasis;
use crate::matrix::ZMatrix;

/// Error returned by the linear solver.
#[derive(Debug, Clone, PartialEq)]
pub enum SolveError {
    /// The matrix is singular (or numerically rank-deficient).
    Singular,
    /// The dimensions of Z and V do not match.
    DimensionMismatch { z_n: usize, v_len: usize },
    /// Hallén vectors do not match matrix dimension.
    HallenDimensionMismatch {
        z_n: usize,
        rhs_len: usize,
        cos_len: usize,
    },
    /// The excitation lies wholly in the span of the homogeneous columns, so the
    /// constants absorb it and the currents solve to zero (FND-227).
    ExcitationInHomogeneousSpan,
    /// A matrix integrated for one Hallén basis reached a solver of another
    /// (FND-504): an internal error, never a silent solve.
    BasisMismatch {
        matrix: HallenBasis,
        solver: HallenBasis,
    },
    /// A section of one segment reached the pulse basis's section graph, which reads two
    /// at each end of a section (FND-535). Only a segment tilted by closing a gap gets
    /// here ([`crate::build_geometry`] splits every other such run in three).
    OnePieceSection { tag: u32, seg: u32 },
}

impl std::fmt::Display for SolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SolveError::Singular => write!(f, "impedance matrix is singular"),
            SolveError::DimensionMismatch { z_n, v_len } => {
                write!(f, "Z is {z_n}×{z_n} but V has length {v_len}")
            }
            SolveError::HallenDimensionMismatch {
                z_n,
                rhs_len,
                cos_len,
            } => write!(
                f,
                "Z is {z_n}×{z_n} but Hallen rhs/cos lengths are {rhs_len}/{cos_len}"
            ),
            SolveError::ExcitationInHomogeneousSpan => write!(
                f,
                "the source lies wholly in the homogeneous solution of Hallén's equation, \
                 so this solve cannot see it — a source or port on the segment at a free \
                 wire end does this; move it one segment in, or make the end segment a \
                 short wire of its own (3 segments) and put it on the middle one"
            ),
            SolveError::BasisMismatch { matrix, solver } => write!(
                f,
                "internal: a {}-basis Hallén matrix reached a {}-basis solver (FND-504)",
                crate::hallen_basis::error_name(*matrix),
                crate::hallen_basis::error_name(*solver)
            ),
            SolveError::OnePieceSection { tag, seg } => write!(
                f,
                "the pulse Hallén basis cannot solve this deck: segment {seg} of tag {tag} is \
                 a straight section by itself, because its end was moved to close a small gap \
                 to another wire and it now turns against the rest of its own; solve it in the \
                 linear basis, the default, or draw the joint exactly (FND-535)"
            ),
        }
    }
}

impl std::error::Error for SolveError {}

/// The basis check every pulse-basis Hallén solver makes first: `z` must have
/// been integrated for the pulse basis ([`ZMatrix::basis`], FND-504).
pub(crate) fn require_pulse_matrix(z: &ZMatrix) -> Result<(), SolveError> {
    match z.basis() {
        HallenBasis::Pulse => Ok(()),
        matrix => Err(SolveError::BasisMismatch {
            matrix,
            solver: HallenBasis::Pulse,
        }),
    }
}

/// Solve Z·I = V using LU factorisation with partial pivoting.
///
/// Returns the segment current vector I (length N).
pub fn solve(z: &ZMatrix, v: &[Complex64]) -> Result<Vec<Complex64>, SolveError> {
    let n = z.n;
    if v.len() != n {
        return Err(SolveError::DimensionMismatch {
            z_n: n,
            v_len: v.len(),
        });
    }

    let mut a: Vec<Vec<Complex64>> = (0..n)
        .map(|i| (0..n).map(|j| z.get(i, j)).collect())
        .collect();
    let mut b = v.to_vec();

    solve_square_in_place(&mut a, &mut b)
}

/// Solve Z*I = V with a continuity-enforcing basis transform.
///
/// For a single segment chain of length N, segment currents are represented as
/// I = T*a where T is the tip-constrained difference transform with N-1
/// unknowns. The transformed least-squares system is solved as:
///
///   min || Z*T*a - V ||
///
/// using regularized normal equations.
pub fn solve_with_continuity_basis(
    z: &ZMatrix,
    v: &[Complex64],
) -> Result<Vec<Complex64>, SolveError> {
    let n = z.n;
    if v.len() != n {
        return Err(SolveError::DimensionMismatch {
            z_n: n,
            v_len: v.len(),
        });
    }

    if n < 2 {
        return solve(z, v);
    }

    let tr = ContinuityTransform::for_single_chain(n);
    let m = tr.n_basis;

    // A = Z * T, dimensions n x m.
    let mut a = vec![vec![Complex64::new(0.0, 0.0); m]; n];
    for (r, a_row) in a.iter_mut().enumerate().take(n) {
        for (c, a_cell) in a_row.iter_mut().enumerate().take(m) {
            let mut sum = Complex64::new(0.0, 0.0);
            for seg in 0..n {
                let t = tr.t[seg][c];
                if t != 0.0 {
                    sum += z.get(r, seg) * t;
                }
            }
            *a_cell = sum;
        }
    }

    // Normal equations: (A^H A + lambda*I) a = A^H v.
    let mut ata = vec![vec![Complex64::new(0.0, 0.0); m]; m];
    let mut atv = vec![Complex64::new(0.0, 0.0); m];
    for i in 0..m {
        for j in 0..m {
            let mut sum = Complex64::new(0.0, 0.0);
            for row in a.iter().take(n) {
                sum += row[i].conj() * row[j];
            }
            ata[i][j] = sum;
        }
        let mut sum = Complex64::new(0.0, 0.0);
        for (row, vv) in a.iter().zip(v.iter()).take(n) {
            sum += row[i].conj() * *vv;
        }
        atv[i] = sum;
    }

    let lambda = regularization_lambda(&ata, 1e-10, 1e-14);
    for (i, row) in ata.iter_mut().enumerate().take(m) {
        row[i] += Complex64::new(lambda, 0.0);
    }

    let a_sol = solve_square_in_place(&mut ata, &mut atv)?;
    Ok(tr.segment_currents(&a_sol))
}

/// Solve Z*I = V with a sine-tapered continuity basis transform.
///
/// This is an incremental milestone toward NEC2-style sinusoidal basis
/// behavior. It keeps the continuity formulation but applies a sinusoidal
/// edge taper on segment currents.
pub fn solve_with_sinusoidal_basis(
    z: &ZMatrix,
    v: &[Complex64],
) -> Result<Vec<Complex64>, SolveError> {
    let n = z.n;
    if v.len() != n {
        return Err(SolveError::DimensionMismatch {
            z_n: n,
            v_len: v.len(),
        });
    }

    if n < 2 {
        return solve(z, v);
    }

    let tr = SinusoidalTransform::for_single_chain(n);
    let (mut projected_z, mut projected_v) = projected_system(z, v, &tr.t);

    let lambda = regularization_lambda(&projected_z, 1e-10, 1e-14);
    for (i, row) in projected_z.iter_mut().enumerate().take(tr.n_basis) {
        row[i] += Complex64::new(lambda, 0.0);
    }

    let a_sol = solve_square_in_place(&mut projected_z, &mut projected_v)?;
    Ok(tr.segment_currents(&a_sol))
}

fn projected_system(
    z: &ZMatrix,
    v: &[Complex64],
    t: &[Vec<f64>],
) -> (Vec<Vec<Complex64>>, Vec<Complex64>) {
    let n = z.n;
    let m = t.first().map_or(0, Vec::len);

    // FND-455: each column of `t` holds a few nonzeros (about two per column on
    // the block continuity and sinusoidal transforms), and every sum below runs
    // over one column. The loops walked all `n` rows of that column, testing
    // each coefficient for zero (n·m·n strided tests); each column's nonzero
    // `(row, coeff)` pairs are listed once instead, in ascending row order, and
    // the sums walk the list. Same terms, same order, the same zero skip, each
    // from `+0.0`: bit for bit what the loops gave, for any `z` and `v`, finite
    // or not (a skipped term was never added).
    let mut cols: Vec<Vec<(usize, f64)>> = vec![Vec::new(); m];
    for (row, t_row) in t.iter().enumerate().take(n) {
        for (col, &coeff) in t_row.iter().enumerate().take(m) {
            if coeff != 0.0 {
                cols[col].push((row, coeff));
            }
        }
    }

    let mut zt = vec![vec![Complex64::new(0.0, 0.0); m]; n];
    for (r, zt_row) in zt.iter_mut().enumerate() {
        for (zt_cell, col) in zt_row.iter_mut().zip(&cols) {
            let mut sum = Complex64::new(0.0, 0.0);
            for &(seg, coeff) in col {
                sum += z.get(r, seg) * coeff;
            }
            *zt_cell = sum;
        }
    }

    let mut projected_z = vec![vec![Complex64::new(0.0, 0.0); m]; m];
    let mut projected_v = vec![Complex64::new(0.0, 0.0); m];
    for ((pz_row, pv), col) in projected_z.iter_mut().zip(&mut projected_v).zip(&cols) {
        for (j, pz_cell) in pz_row.iter_mut().enumerate() {
            let mut sum = Complex64::new(0.0, 0.0);
            for &(row, coeff) in col {
                sum += coeff * zt[row][j];
            }
            *pz_cell = sum;
        }
        let mut sum = Complex64::new(0.0, 0.0);
        for &(row, coeff) in col {
            sum += coeff * v[row];
        }
        *pv = sum;
    }

    (projected_z, projected_v)
}

/// Build a block-diagonal sinusoidal transform for `n` segments split into
/// `wire_endpoints` chains.  Each wire `(first, last)` gets its own
/// `SinusoidalTransform::for_single_chain(n_w)` block placed at the
/// corresponding rows/columns of the global transform.
fn build_block_sinusoidal_transform(n: usize, wire_endpoints: &[(usize, usize)]) -> Vec<Vec<f64>> {
    let m: usize = wire_endpoints
        .iter()
        .map(|&(first, last)| (last - first + 1).saturating_sub(1))
        .sum();
    let mut t = vec![vec![0.0f64; m]; n];
    let mut col_offset = 0;
    for &(first, last) in wire_endpoints {
        let n_w = last - first + 1;
        let tr_w = SinusoidalTransform::for_single_chain(n_w);
        for (local_row, t_row) in tr_w.t.iter().enumerate() {
            let global_row = first + local_row;
            for (local_col, &coeff) in t_row.iter().enumerate() {
                if coeff != 0.0 {
                    t[global_row][col_offset + local_col] = coeff;
                }
            }
        }
        col_offset += tr_w.n_basis;
    }
    t
}

/// Build a block-diagonal continuity transform for `n` segments split into
/// `wire_endpoints` chains.
fn build_block_continuity_transform(n: usize, wire_endpoints: &[(usize, usize)]) -> Vec<Vec<f64>> {
    let m: usize = wire_endpoints
        .iter()
        .map(|&(first, last)| (last - first + 1).saturating_sub(1))
        .sum();
    let mut t = vec![vec![0.0f64; m]; n];
    let mut col_offset = 0;
    for &(first, last) in wire_endpoints {
        let n_w = last - first + 1;
        let tr_w = ContinuityTransform::for_single_chain(n_w);
        for (local_row, t_row) in tr_w.t.iter().enumerate() {
            let global_row = first + local_row;
            for (local_col, &coeff) in t_row.iter().enumerate() {
                if coeff != 0.0 {
                    t[global_row][col_offset + local_col] = coeff;
                }
            }
        }
        col_offset += tr_w.n_basis;
    }
    t
}

/// Apply a basis transform T and recover segment currents I = T·a from
/// basis coefficients `a`.
fn basis_to_currents(t: &[Vec<f64>], a: &[Complex64]) -> Vec<Complex64> {
    let n = t.len();
    let mut currents = vec![Complex64::new(0.0, 0.0); n];
    for (row, t_row) in t.iter().enumerate() {
        for (col, &coeff) in t_row.iter().enumerate() {
            if coeff != 0.0 {
                currents[row] += a[col] * coeff;
            }
        }
    }
    currents
}

/// Solve `Z·I = V` using a sinusoidal basis applied independently to each wire
/// chain described by `wire_endpoints`.
///
/// `wire_endpoints` is a slice of `(first, last)` inclusive segment index
/// ranges, one per wire.  Each wire must contain at least two segments; if any
/// wire has fewer the function falls back to `solve(z, v)`.
///
/// The global transform is block-diagonal: wire `k` with `n_k` segments
/// contributes an `n_k × (n_k − 1)` sinusoidal block at offset
/// `(first_k, col_offset_k)`.  Mutual coupling between wires is preserved
/// because the full `Z` matrix is projected rather than solved per wire.
pub fn solve_with_sinusoidal_basis_per_wire(
    z: &ZMatrix,
    v: &[Complex64],
    wire_endpoints: &[(usize, usize)],
) -> Result<Vec<Complex64>, SolveError> {
    let n = z.n;
    if v.len() != n {
        return Err(SolveError::DimensionMismatch {
            z_n: n,
            v_len: v.len(),
        });
    }
    if n < 2 {
        return solve(z, v);
    }
    if wire_endpoints
        .iter()
        .any(|&(first, last)| last < first || last - first < 1)
    {
        return solve(z, v);
    }
    let global_t = build_block_sinusoidal_transform(n, wire_endpoints);
    let m = global_t.first().map_or(0, Vec::len);
    if m == 0 {
        return solve(z, v);
    }
    let (mut proj_z, mut proj_v) = projected_system(z, v, &global_t);
    let lambda = regularization_lambda(&proj_z, 1e-10, 1e-14);
    for i in 0..m {
        proj_z[i][i] += Complex64::new(lambda, 0.0);
    }
    let a_sol = solve_square_in_place(&mut proj_z, &mut proj_v)?;
    Ok(basis_to_currents(&global_t, &a_sol))
}

/// Solve `Z·I = V` using a continuity basis applied independently to each wire
/// chain described by `wire_endpoints`.
///
/// Semantics and fallback rules mirror [`solve_with_sinusoidal_basis_per_wire`].
pub fn solve_with_continuity_basis_per_wire(
    z: &ZMatrix,
    v: &[Complex64],
    wire_endpoints: &[(usize, usize)],
) -> Result<Vec<Complex64>, SolveError> {
    let n = z.n;
    if v.len() != n {
        return Err(SolveError::DimensionMismatch {
            z_n: n,
            v_len: v.len(),
        });
    }
    if n < 2 {
        return solve(z, v);
    }
    if wire_endpoints
        .iter()
        .any(|&(first, last)| last < first || last - first < 1)
    {
        return solve(z, v);
    }
    let global_t = build_block_continuity_transform(n, wire_endpoints);
    let m = global_t.first().map_or(0, Vec::len);
    if m == 0 {
        return solve(z, v);
    }
    let (mut proj_z, mut proj_v) = projected_system(z, v, &global_t);
    let lambda = regularization_lambda(&proj_z, 1e-10, 1e-14);
    for i in 0..m {
        proj_z[i][i] += Complex64::new(lambda, 0.0);
    }
    let a_sol = solve_square_in_place(&mut proj_z, &mut proj_v)?;
    Ok(basis_to_currents(&global_t, &a_sol))
}

/// One linear constraint on the per-segment currents:
/// `val_a · I[col_a] + val_b · I[col_b] = 0`, the second term absent when `col_b`
/// is `None`.
///
/// Primitive on purpose. The GPU resident solve in `nec_accel` consumes exactly
/// these rows and does not depend on this crate, so a named struct here would force
/// a second definition there — and a second copy of a boundary decision is how the
/// original defect survived (FND-156): the GPU built its own end rows.
pub type ConstraintRow = (usize, Option<usize>, f64, f64);

/// The two rows at a bend on a conductor path — where two straight sections,
/// each with its own homogeneous `(C, D)`, meet (FND-162).
///
/// - **Continuity:** the path current extrapolated to the node from each side
///   is the same, `Σ coef·I[seg] = 0` (four terms, the free-end extrapolation of
///   [`free_end_row`] taken from both sides).
/// - **Equal scalar potential:** `φ ∝ ∂A_s/∂s`, and on each section `A_s` is
///   `C cos(ks) + D sin(ks)` plus the source term. The delta-gap, current-
///   source and plane-wave terms are each one function along the path, smooth at
///   a node (a feed is a segment midpoint, never a node, and the plane-wave term
///   is a sum of such feeds), so their derivatives cancel and the row
///   is `−C_a sin(ks₀) + D_a cos(ks₀) = −C_b sin(ks₀) + D_b cos(ks₀)`.
///
/// The transverse term `∇⊥·A⊥` that non-parallel sections contribute at a
/// corner (Mei 1965) enters through [`BendLayout::corner`] (stage 1b). Each
/// section's corner term is referenced at one of its nodes, where it adds nothing
/// to the potential row; a section referenced at its OTHER node carries the
/// integral into this row as `phi_currents`.
///
/// - **Joined (FND-278):** with a gap on both node-adjacent segments no current
///   row holds, and the first row is A-continuity instead,
///   `C_a cos(ks₀) + D_a sin(ks₀) + Q_a(s₀) = C_b cos(ks₀) + D_b sin(ks₀) + Q_b(s₀)`,
///   `Q` the corner part of `A_s` (zero at a section's reference node, else
///   `a_currents`). The particular terms cancel as in the potential row.
#[derive(Debug, Clone, PartialEq)]
pub struct BendRow {
    /// The first row is A-continuity; `continuity` is then empty.
    pub joined: bool,
    pub continuity: Vec<(usize, f64)>,
    /// Current terms of the joined row (see above); empty unless `joined`.
    pub a_currents: Vec<(usize, Complex64)>,
    /// Extra current terms of the equal-potential row (see above).
    pub phi_currents: Vec<(usize, Complex64)>,
    /// Homogeneous groups (sections) before and after the node, in traversal order.
    pub group_a: usize,
    pub group_b: usize,
    /// `cos(k·s₀)` and `sin(k·s₀)` at the node, in the path's arc-length coordinate.
    pub cos0: f64,
    pub sin0: f64,
}

/// Everything a bent conductor path adds to [`solve_hallen_paths`]: the bend
/// rows, and the corner term as additive matrix entries `(row, col, value)`.
/// Empty for a path without bends.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BendLayout {
    pub rows: Vec<BendRow>,
    pub corner: Vec<(usize, usize, Complex64)>,
}

/// The free-end boundary row: the wire current, extrapolated linearly from the end
/// segment's midpoint through its inner neighbour's to the PHYSICAL wire end, is
/// zero.
///
/// **This replaces `I[end] = 0`, which was the defect in FND-156.** A pulse current
/// is sampled at its segment's midpoint, so pinning `I[end] = 0` put the zero half
/// a segment inside the wire at each end — every wire was modelled one segment
/// short. On the corpus half-wave dipole that is 74.24+j13.90 Ω against nec2c's
/// 79.35+j46.22 Ω; with this row it is 78.83+j42.44 Ω. The remaining reactance gap
/// to nec2c at the same segment count was 7.0, 3.8, 2.2 and 1.4 Ω at N = 25, 51, 101
/// and 201 — first-order in 1/N. Most of it was the coarse end segment, not the
/// pulse basis as this comment once said: refining each free end into thirds
/// (FND-227, `build_geometry`) brings the dipole to 79.33+j45.04 at N = 51, a gap of
/// 1.2 Ω (2.4 / 0.7 Ω at 21 / 101). (Quadratic extrapolation, weights (15, −10, 3)/8,
/// gave 79.15+j43.93 at N = 51 before the refinement, for a third neighbour per end
/// and a three-segment minimum; not shipped.) The offset had been explained three
/// different ways in three documents, and it was never ablated.
///
/// The weights come from the geometry of the extrapolation. The end segment's
/// midpoint lies `h_end/2` inside the physical end and `(h_end + h_inner)/2` from
/// its neighbour's midpoint, so with `t = h_end / (h_end + h_inner)`:
/// `I(end) = (1 + t)·I[end] − t·I[inner]`. For equal lengths that is the familiar
/// `1.5·I[end] − 0.5·I[inner]`. Every solve passes the true lengths — the Z-matrix
/// carries them from assembly (FND-159) — because a merged chain's end segment can
/// be a one-segment `GW` of a different length from its neighbour, where equal
/// weights put the reactance 26 Ω off.
///
/// `rel_sign` is `sign[end]·sign[inner]` for a conductor path, whose rows constrain
/// the path current rather than each segment's own: the row
/// `(1+t)·sign[e]·I[e] − t·sign[nb]·I[nb] = 0`, divided through by `sign[e]`. It is
/// `+1.0` within a wire. One relative sign rather than two separate ones, because
/// two would invite passing them in the wrong order — a mistake visible only on a
/// reversed one-segment end wire, which
/// `a_reversed_one_segment_end_wire_extrapolates_the_path_current` builds.
///
/// With no inner neighbour (a one-segment wire) it falls back to `I[end] = 0`,
/// which is what every site did before.
pub fn free_end_row(
    end: usize,
    inner: Option<(usize, f64)>,
    h_end: f64,
    h_inner: f64,
) -> ConstraintRow {
    let Some((nb, rel_sign)) = inner else {
        return (end, None, 1.0, 0.0);
    };
    let t = h_end / (h_end + h_inner);
    (end, Some(nb), 1.0 + t, -t * rel_sign)
}

/// The constraint rows [`solve_hallen`] imposes, in the order it imposes them: each
/// wire's free ends (a wire end that is a junction endpoint gets no free-end row),
/// then the junction continuity rows `I[a] + sign·I[b] = 0`.
///
/// Public so the GPU resident solve can take the rows it enforces from here rather
/// than re-deriving them from the same inputs — which it used to do, and which is
/// how a CPU-only fix to the end condition would have left `--exec gpu` answering
/// the old, one-segment-short model.
pub fn hallen_constraint_rows(
    wire_endpoints: &[(usize, usize)],
    junction_constraints: &[(usize, usize, f64)],
    seg_lengths: &[f64],
) -> Vec<ConstraintRow> {
    // True lengths where known (FND-159); equal otherwise, which is exact within
    // one `GW` and only approximate where a merged chain's end segment and its
    // neighbour come from different cards.
    let h = |i: usize| seg_lengths.get(i).copied().unwrap_or(1.0);
    let junction_endpoint_set: std::collections::HashSet<usize> = junction_constraints
        .iter()
        .flat_map(|&(a, b, _)| [a, b])
        .collect();
    let mut rows = Vec::new();
    for &(first, last) in wire_endpoints {
        let inner = |nb: usize| (last > first).then_some((nb, 1.0));
        if !junction_endpoint_set.contains(&first) {
            rows.push(free_end_row(
                first,
                inner(first + 1),
                h(first),
                h(first + 1),
            ));
        }
        if !junction_endpoint_set.contains(&last) {
            rows.push(free_end_row(
                last,
                inner(last.wrapping_sub(1)),
                h(last),
                h(last.wrapping_sub(1)),
            ));
        }
    }
    for &(a, b, sign) in junction_constraints {
        rows.push((a, Some(b), 1.0, sign));
    }
    rows
}

/// Which conductors take the second homogeneous solution, `sin(k·s)` (FND-158).
///
/// Hallén's equation along a straight conductor has a two-dimensional homogeneous
/// solution, `C·cos(k·s) + D·sin(k·s)`, and fnec used to carry only the cos term —
/// exact when the current is symmetric about the conductor's midpoint, and a
/// least-squares compromise otherwise: 12% low on an off-centre feed, 10% on a
/// vertical dipole over ground, 18× on a dipole beside an offset parasitic.
///
/// Two constants need two conditions. A conductor with two free ends has them (its
/// two end rows), so it takes both. A conductor touching a junction does not: `W`
/// wires joined by `W−1` current-continuity rows give `W+1` conditions for `2W`
/// constants, underdetermined without the charge-continuity condition fnec does
/// not impose. Those keep the cos term alone, as before — the junction class the
/// Hallén guard already sends to `--solver mpie`. A one-segment conductor has one
/// usable end row and keeps cos only too.
pub fn sin_eligible(
    wire_endpoints: &[(usize, usize)],
    junction_constraints: &[(usize, usize, f64)],
) -> Vec<bool> {
    let junction_end: std::collections::HashSet<usize> = junction_constraints
        .iter()
        .flat_map(|&(a, b, _)| [a, b])
        .collect();
    wire_endpoints
        .iter()
        .map(|&(first, last)| {
            last > first && !junction_end.contains(&first) && !junction_end.contains(&last)
        })
        .collect()
}

/// The homogeneous term of a solved merged-conductor Hallén system, per row:
/// `cos[r]·C[wire] + sin[r]·D[wire]`, with `c_hom` laid out as [`solve_hallen`]
/// returns it (cos constants, then sin constants for [`sin_eligible`] wires).
/// What a residual check subtracts; one function, so it cannot drift from the
/// column map the solvers use.
pub fn hallen_homogeneous(
    cos_vec: &[f64],
    sin_vec: &[f64],
    c_hom: &[Complex64],
    wire_endpoints: &[(usize, usize)],
    junction_constraints: &[(usize, usize, f64)],
) -> Vec<Complex64> {
    let w = wire_endpoints.len();
    let sin_col = sin_columns(&sin_eligible(wire_endpoints, junction_constraints));
    // A constants vector laid out for another column map (cos-only, or another
    // grouping) must not be read as this one.
    assert_eq!(
        c_hom.len(),
        w + sin_col.iter().flatten().count(),
        "homogeneous constants do not match this wire grouping's column map"
    );
    let mut h = vec![Complex64::new(0.0, 0.0); cos_vec.len()];
    for (wi, &(first, last)) in wire_endpoints.iter().enumerate() {
        for r in first..=last {
            h[r] = c_hom[wi] * cos_vec[r];
            if let Some(k) = sin_col[wi] {
                h[r] += c_hom[w + k] * sin_vec[r];
            }
        }
    }
    h
}

/// [`hallen_homogeneous`] for the conductor-path solve ([`solve_hallen_paths`]).
pub fn hallen_homogeneous_paths(
    cos_vec: &[f64],
    sin_vec: &[f64],
    c_hom: &[Complex64],
    path_of_seg: &[usize],
) -> Vec<Complex64> {
    let num_paths = path_of_seg.iter().copied().max().map_or(0, |p| p + 1);
    let mut path_len = vec![0usize; num_paths];
    for &p in path_of_seg {
        path_len[p] += 1;
    }
    let sin_col = sin_columns(&path_len.iter().map(|&l| l >= 2).collect::<Vec<_>>());
    assert_eq!(
        c_hom.len(),
        num_paths + sin_col.iter().flatten().count(),
        "homogeneous constants do not match this path grouping's column map"
    );
    path_of_seg
        .iter()
        .enumerate()
        .map(|(r, &p)| {
            let mut h = c_hom[p] * cos_vec[r];
            if let Some(k) = sin_col[p] {
                h += c_hom[num_paths + k] * sin_vec[r];
            }
            h
        })
        .collect()
}

/// Below this relative residual the excitation is taken to lie in the homogeneous
/// span. A source on a free-end segment measures about 1e-16 there; the segment
/// next to it measures 1e-2 or more at 21–81 segments (FND-227).
pub(crate) const HOMOGENEOUS_SPAN_REL: f64 = 1e-9;

/// The span of a system's homogeneous columns, orthonormal (complex Gram–Schmidt): built
/// once, asked of every excitation.
pub(crate) struct HomogeneousSpan {
    basis: Vec<Vec<Complex64>>,
}

impl HomogeneousSpan {
    fn dot(q: &[Complex64], v: &[Complex64]) -> Complex64 {
        q.iter().zip(v).map(|(a, b)| a.conj() * b).sum()
    }

    fn norm(v: &[Complex64]) -> f64 {
        v.iter().map(Complex64::norm_sqr).sum::<f64>().sqrt()
    }

    pub(crate) fn new(columns: Vec<Vec<Complex64>>) -> Self {
        let mut basis: Vec<Vec<Complex64>> = Vec::new();
        for mut c in columns {
            let before = Self::norm(&c);
            // Twice: the second pass removes what rounding left of the first.
            for _ in 0..2 {
                for q in &basis {
                    let d = Self::dot(q, &c);
                    c.iter_mut().zip(q).for_each(|(a, b)| *a -= d * b);
                }
            }
            let after = Self::norm(&c);
            if after > 1e-12 * before && after > 0.0 {
                basis.push(c.iter().map(|a| a / after).collect());
            }
        }
        Self { basis }
    }

    /// The span of the columns of the augmented system `m` from `n` on, over EVERY row:
    /// bend, junction and equal-potential rows included.
    pub(crate) fn of_augmented(m: &[Vec<Complex64>], n: usize) -> Self {
        let cols = m.first().map_or(0, Vec::len);
        Self::new(
            (n..cols)
                .map(|c| m.iter().map(|row| row[c]).collect())
                .collect(),
        )
    }

    /// Whether `y` lies wholly in the span.
    ///
    /// Then the homogeneous constants absorb the whole excitation and, the system
    /// having full column rank, the currents solve to zero: what rounding (once,
    /// regularisation) leaves of them, 1e-11 A or less, reads as 10¹⁰ Ω or more (FND-227). A zero `y` is not in question.
    pub(crate) fn absorbs(&self, y: &[Complex64]) -> bool {
        let total = Self::norm(y);
        if total == 0.0 {
            return false;
        }
        let mut r = y.to_vec();
        for _ in 0..2 {
            for q in &self.basis {
                let d = Self::dot(q, &r);
                r.iter_mut().zip(q).for_each(|(a, b)| *a -= d * b);
            }
        }
        Self::norm(&r) / total < HOMOGENEOUS_SPAN_REL
    }
}

/// Whether the augmented system `m·x = y` solves to zero currents: `y` lies in
/// the span of `m`'s homogeneous columns (every column from `n` on), over EVERY
/// row — bend, junction and equal-potential rows included.
///
/// A delta gap on the segment at a free wire end does this: every other test
/// point lies on one side of the gap, so `sin(k·|s − s_f|)` there IS a
/// combination of the section's `cos(k·s)` and `sin(k·s)` columns. A gap beside
/// a bend or junction is the same on its collocation rows and is NOT absorbed,
/// because the rows that join the sections then disagree — which is why this is
/// asked of the whole system and not of the segment rows alone. Asked of the
/// vectors, not of the segment index, so a port excitation is caught too.
pub(crate) fn augmented_excitation_in_homogeneous_span(
    m: &[Vec<Complex64>],
    y: &[Complex64],
    n: usize,
) -> bool {
    HomogeneousSpan::of_augmented(m, n).absorbs(y)
}

/// The same question for the merged-conductor system [`solve_hallen`] builds
/// from `wire_endpoints` and `junction_constraints`, without building it — for a
/// caller that hands that system to another solver (the GPU resident solve) and
/// must decline it there as `solve_hallen` refuses it. Its constraint rows hold
/// no homogeneous term and no excitation, so the segment rows decide.
pub fn merged_excitation_in_homogeneous_span(
    rhs: &[Complex64],
    cos_vec: &[f64],
    sin_vec: &[f64],
    wire_endpoints: &[(usize, usize)],
    junction_constraints: &[(usize, usize, f64)],
) -> bool {
    let n = rhs.len();
    let column = |v: &[f64], first: usize, last: usize| -> Vec<Complex64> {
        (0..n)
            .map(|r| {
                Complex64::new(
                    if (first..=last).contains(&r) {
                        v[r]
                    } else {
                        0.0
                    },
                    0.0,
                )
            })
            .collect()
    };
    let has_sin = sin_eligible(wire_endpoints, junction_constraints);
    let mut columns: Vec<Vec<Complex64>> = wire_endpoints
        .iter()
        .map(|&(f, l)| column(cos_vec, f, l))
        .collect();
    for (&(f, l), &e) in wire_endpoints.iter().zip(&has_sin) {
        if e {
            columns.push(column(sin_vec, f, l));
        }
    }
    HomogeneousSpan::new(columns).absorbs(rhs)
}

/// Column offsets (after the cos columns) for the conductors that take a sin column.
fn sin_columns(eligible: &[bool]) -> Vec<Option<usize>> {
    let mut next = 0;
    eligible
        .iter()
        .map(|&e| {
            e.then(|| {
                next += 1;
                next - 1
            })
        })
        .collect()
}

/// Write each constraint row into `m`, starting at row `first_row`, over the given
/// column mapping: `col(i)` yields the matrix entries for the current on segment
/// `i`. The pulse solvers map a segment to its own column; the sinusoidal basis
/// maps it to that segment's row of the basis transform.
fn write_constraint_rows(
    m: &mut [Vec<Complex64>],
    first_row: usize,
    rows: &[ConstraintRow],
    mut col: impl FnMut(usize, f64, &mut [Complex64]),
) {
    for (crow, &(a, b, va, vb)) in (first_row..).zip(rows) {
        col(a, va, &mut m[crow]);
        if let Some(b) = b {
            col(b, vb, &mut m[crow]);
        }
    }
}

/// Solve Hallén's augmented integral equation using a sinusoidal (Galerkin)
/// basis for the segment currents.
///
/// This is the NEC2-style accurate path for `--solver sinusoidal`.
/// Instead of solving for raw segment currents `I` directly, we write
/// `I = T · a` where `T` is the block-diagonal **global-sine** basis transform
/// and `a` is the vector of basis coefficients.  For each wire of length `L`
/// with `n_w` segments, the transform entry is:
///
/// ```text
/// T[j][k] = sin((k+1) · π · pos_j)   k = 0..n_w-2
/// ```
///
/// where `pos_j = (j + 0.5) / n_w` is the normalised midpoint position of
/// segment `j` on that wire (0 < pos < 1).  These are the proper global
/// sinusoidal expansion functions — each one spans the whole wire and
/// automatically satisfies the endpoint condition I(0)=I(L)=0.
///
/// The Galerkin-projected system is assembled directly as `A = T^T Z T` and
/// `b = T^T · rhs`, then the endpoint/junction boundary-condition rows are
/// appended, and the system, square for the session's groupings, is solved by
/// [`solve_augmented`].  Using the Galerkin projection preserves
/// the complex-symmetric structure of the Hallén kernel, yielding results that
/// converge to the Hallén pulse-basis solution as `m → N`.
///
/// Arguments mirror [`solve_hallen`]; see that function for details on
/// `wire_endpoints` and `junction_constraints`.
pub fn solve_hallen_sinusoidal_basis(
    z: &ZMatrix,
    rhs: &[Complex64],
    cos_vec: &[f64],
    sin_vec: &[f64],
    wire_endpoints: &[(usize, usize)],
    junction_constraints: &[(usize, usize, f64)],
) -> Result<HallenSolution, SolveError> {
    require_pulse_matrix(z)?;
    let n = z.n;
    if rhs.len() != n || cos_vec.len() != n || sin_vec.len() != n {
        return Err(SolveError::HallenDimensionMismatch {
            z_n: n,
            rhs_len: rhs.len(),
            cos_len: cos_vec.len(),
        });
    }

    // Resolve effective wire endpoint list.
    let fallback_endpoints;
    let endpoints: &[(usize, usize)] = if wire_endpoints.is_empty() || n == 0 {
        fallback_endpoints = if n > 0 { vec![(0usize, n - 1)] } else { vec![] };
        &fallback_endpoints
    } else {
        wire_endpoints
    };

    // The same null solution as `solve_hallen` (FND-227).
    if merged_excitation_in_homogeneous_span(rhs, cos_vec, sin_vec, endpoints, junction_constraints)
    {
        return Err(SolveError::ExcitationInHomogeneousSpan);
    }

    // If any wire has fewer than 2 segments, fall back to standard Hallén.
    if endpoints.iter().any(|&(first, last)| last <= first) {
        return solve_hallen(
            z,
            rhs,
            cos_vec,
            sin_vec,
            wire_endpoints,
            junction_constraints,
        );
    }

    let w = endpoints.len(); // number of wires (= number of homogeneous constants)

    // Build the global-sine basis transform T (n × m) as a block-diagonal matrix.
    // For wire k with n_k segments:
    //   T[first_k + j][col_offset + p] = sin((p+1) · π · (j+0.5) / n_k)
    let m: usize = endpoints
        .iter()
        .map(|&(first, last)| (last - first + 1).saturating_sub(1))
        .sum();
    if m == 0 {
        return solve_hallen(
            z,
            rhs,
            cos_vec,
            sin_vec,
            wire_endpoints,
            junction_constraints,
        );
    }

    let global_t = global_sine_transform(n, m, endpoints);

    // Determine which wire each segment belongs to.
    let mut seg_wire = vec![0usize; n];
    for (wi, &(first, last)) in endpoints.iter().enumerate() {
        for sw in seg_wire.iter_mut().take(last + 1).skip(first) {
            *sw = wi;
        }
    }

    // The same boundary rows `solve_hallen` imposes, expressed below in the sine
    // basis. The end rows are NOT redundant with the basis: the sine modes vanish
    // at the physical ends, but Galerkin testing with them yields one row fewer than
    // the unknowns per wire, and these rows are what make the system determined —
    // dropping them returns thousands of ohms. So they are extrapolated to the
    // physical end like every other variant's, not removed (FND-156).
    let crows = hallen_constraint_rows(endpoints, junction_constraints, z.seg_lengths());
    let constraint_rows = crows.len();

    // --- Galerkin projection: steps 1-3 (FND-414) ---
    let (a_mat, b_proj) = sine_galerkin_projection(z, &global_t, rhs, m);

    // Step 4: For each wire k, cos_proj[k] = T^T (indicator_k · cos_vec)  (m).
    // The C_k column in the projected system is -cos_proj[k].
    let mut cos_projs = vec![vec![0.0f64; m]; w];
    for r in 0..n {
        let k = seg_wire[r];
        let cv = cos_vec[r];
        for i in 0..m {
            cos_projs[k][i] += global_t[r][i] * cv;
        }
    }

    // The sin homogeneous term (FND-158), projected the same way, for the
    // conductors with two free ends (`sin_eligible`).
    let sin_col = sin_columns(&sin_eligible(endpoints, junction_constraints));
    let n_sin = sin_col.iter().flatten().count();
    let mut sin_projs = vec![vec![0.0f64; m]; n_sin];
    for r in 0..n {
        if let Some(k) = sin_col[seg_wire[r]] {
            for i in 0..m {
                sin_projs[k][i] += global_t[r][i] * sin_vec[r];
            }
        }
    }

    // Assemble the projected + constrained system:
    //   rows: m (Galerkin) + constraint_rows
    //   cols: m + w + n_sin  (basis coefficients, one C per wire, one D per
    //   sin-eligible wire)
    let rows = m + constraint_rows;
    let cols = m + w + n_sin;
    let mut mat = vec![vec![Complex64::new(0.0, 0.0); cols]; rows];
    let mut y_vec = vec![Complex64::new(0.0, 0.0); rows];

    // Galerkin rows.
    for i in 0..m {
        for j in 0..m {
            mat[i][j] = a_mat[i][j];
        }
        for k in 0..w {
            mat[i][m + k] = Complex64::new(-cos_projs[k][i], 0.0);
        }
        for (k, proj) in sin_projs.iter().enumerate() {
            mat[i][m + w + k] = Complex64::new(-proj[i], 0.0);
        }
        y_vec[i] = b_proj[i];
    }

    // Endpoint and junction constraints: a row on segment currents becomes, in the
    // sine basis, the same combination of those segments' rows of `global_t`.
    write_constraint_rows(&mut mat, m, &crows, |seg, v, row| {
        for (c, t) in global_t[seg].iter().enumerate().take(m) {
            row[c] += Complex64::new(v * t, 0.0);
        }
    });

    let (x, pivot_ratio) = solve_augmented(mat, &y_vec)?;
    let a_basis = &x[..m];
    let c_hom_per_wire = x[m..].to_vec();
    let currents = basis_to_currents(&global_t, a_basis);

    Ok(HallenSolution {
        currents,
        c_hom: c_hom_per_wire
            .first()
            .copied()
            .unwrap_or(Complex64::new(0.0, 0.0)),
        c_hom_per_wire,
        pivot_ratio,
    })
}

/// Solves an augmented Hallén system: the solution, and the ratio of the elimination's
/// pivots when it ran. The one solve of every pulse-basis system and of the sinusoidal
/// solver's (FND-518).
///
/// A SQUARE system, which is every one the session builds, is factored directly: `Some`
/// ratio. It is never regularised, and one with no solution is [`SolveError::Singular`],
/// not answered by the arm below. A Tikhonov term of 1e-12 used to be added to the normal
/// matrix of a square system too: on a wire of 5 cm radius in 801 pieces it moved a feed
/// by 13 ohm (14.73 − j58.48 where the system's own solution is 2.33 − j53.49).
///
/// A RECTANGULAR one, which only a caller of the public solvers with constraints of its own
/// can build, is least squares through [`solve_normal_equations`]: `None`.
pub(crate) fn solve_augmented(
    m: Vec<Vec<Complex64>>,
    y: &[Complex64],
) -> Result<(Vec<Complex64>, Option<f64>), SolveError> {
    #[cfg(test)]
    let given = m.clone();
    let cols = m.first().map_or(0, Vec::len);
    let solved = if m.len() == cols {
        let lu = crate::factored::FactoredSquare::new(m)?;
        (lu.solve(y)?, Some(lu.pivot_ratio()))
    } else {
        (solve_normal_equations(&m, y, cols)?, None)
    };
    #[cfg(test)]
    pulse_direct_tests::record(given, y, &solved);
    Ok(solved)
}

/// Tikhonov weight for [`solve_normal_equations`], RELATIVE: it is added after
/// the columns are equilibrated to unit diagonal (FND-164).
///
/// Chosen by measurement, not by analogy with the old absolute value. Swept on a
/// λ/2 dipole, a coupled pair, a steep split-V and a 2 cm dipole, every answer
/// converges smoothly as λ → 0 (stable down to 1e-16). At 1e-12 each sits at
/// that limit to < 1e-5 relative. At 1e-8 — the obvious "same number, now
/// relative" — the dipole moved 0.30 Ω and the pair 9 %: after equilibration a
/// relative 1e-8 is far MORE regularisation than the old absolute 1e-8 was here.
const HALLEN_TIKHONOV_REL: f64 = 1e-12;

/// Least squares `mat · x ≈ y` through its normal equations. Only a RECTANGULAR system comes
/// here ([`solve_augmented`]), and the session builds none: it is reached from the public
/// solvers with a caller's own constraints, and answers those as it always did. Every Hallén
/// solve went through it until FND-518, where its Tikhonov term moved answers by ohms.
///
/// The normal matrix is Jacobi-equilibrated (`D⁻¹ MᴴM D⁻¹`, `D_ii = √(MᴴM)_ii`)
/// before the Tikhonov term is added, so the regularisation is the same
/// RELATIVE size for every column (FND-164). It was an absolute `λ = 1e-8`,
/// whose size relative to a column depended on that column's scale. Measured
/// against the λ → 0 limit, it biased a 2 cm dipole's R by 4.7 % (0.000157 vs
/// 0.000150 Ω — the `sin` column's diagonal is ≈ `N·(kL)²/12`), a coupled pair by
/// 0.25 % (5.4119 vs 5.3982 Ω) and a λ/2 dipole by 0.009 Ω. (The GPU solve adds its λ absolutely too, but its Björck
/// refinement converges on the unregularised residual, which removes the bias.)
pub(crate) fn solve_normal_equations(
    mat: &[Vec<Complex64>],
    y: &[Complex64],
    cols: usize,
) -> Result<Vec<Complex64>, SolveError> {
    normal_equations_with(mat, y, cols, HALLEN_TIKHONOV_REL)
}

/// [`solve_normal_equations`] with the Tikhonov weight given: a test asks for zero.
pub(crate) fn normal_equations_with(
    mat: &[Vec<Complex64>],
    y: &[Complex64],
    cols: usize,
    weight: f64,
) -> Result<Vec<Complex64>, SolveError> {
    let (mut ata, mut aty) = normal_matrix(mat, y, cols);
    // An all-zero column keeps scale 1, so it is regularised exactly as before.
    let d: Vec<f64> = (0..cols)
        .map(|i| {
            let a = ata[i][i].re;
            if a > 0.0 {
                1.0 / a.sqrt()
            } else {
                1.0
            }
        })
        .collect();
    for i in 0..cols {
        for j in 0..cols {
            ata[i][j] *= d[i] * d[j];
        }
        aty[i] *= d[i];
        ata[i][i] += Complex64::new(weight, 0.0);
    }
    let scaled = solve_square_in_place(&mut ata, &mut aty)?;
    Ok(scaled.iter().zip(&d).map(|(v, s)| v * s).collect())
}

/// The global-sine basis transform `T` (n × m) of
/// [`solve_hallen_sinusoidal_basis`], block-diagonal by wire: for wire `k` with
/// `n_k` segments, `T[first_k + j][col_offset + p] = sin((p+1)·π·(j+½)/n_k)`.
/// Each wire must have at least two segments, and `m` is `Σ (n_k − 1)`.
fn global_sine_transform(n: usize, m: usize, endpoints: &[(usize, usize)]) -> Vec<Vec<f64>> {
    let mut global_t = vec![vec![0.0f64; m]; n];
    let mut col_offset = 0usize;
    for &(first, last) in endpoints {
        let n_w = last - first + 1;
        let m_w = n_w - 1;
        for local_row in 0..n_w {
            let pos = (local_row as f64 + 0.5) / (n_w as f64); // 0 < pos < 1
            for p in 0..m_w {
                let coeff = std::f64::consts::PI * ((p + 1) as f64) * pos;
                global_t[first + local_row][col_offset + p] = coeff.sin();
            }
        }
        col_offset += m_w;
    }
    global_t
}

/// The nonzero span `[lo, hi)` of `values`: the first nonzero index and one
/// past the last, or the empty `(0, 0)` when every value is zero (`±0.0`).
fn nonzero_span(values: impl Iterator<Item = f64>) -> (usize, usize) {
    let mut span: Option<(usize, usize)> = None;
    for (i, x) in values.enumerate() {
        if x != 0.0 {
            span = Some(span.map_or((i, i + 1), |(lo, _)| (lo, i + 1)));
        }
    }
    span.unwrap_or((0, 0))
}

/// Output rows formed per pass over the shared operand in
/// [`sine_galerkin_projection`]: each pass reads one operand row once for this
/// many output rows, so the operand is streamed a quarter as often. A pure
/// scheduling choice; every element's sum keeps its terms and their order.
const PROJECTION_ROWS_PER_PASS: usize = 4;

/// Steps 1-3 of the sine-basis Galerkin projection of
/// [`solve_hallen_sinusoidal_basis`]: `ZT = Z·T`, `A = Tᵀ·ZT` and `b = Tᵀ·rhs`,
/// bit for bit what the plain loops gave before FND-414.
///
/// - `ZT[r][c]` is `Σ_j z(r,j)·t[j][c]` over `j` ascending, skipping a zero
///   `t[j][c]`, summed from `+0.0`, as before;
/// - `A[i][c]` is `Σ_r t[r][i]·ZT[r][c]` over `r` ascending, from `+0.0`, as
///   before; the terms outside the block's row hull are left out only while
///   `ZT` is finite, where they cannot change a bit (FND-455);
/// - `b[i]` is `Σ_r t[r][i]·rhs[r]`, the same loop as before.
///
/// Only the memory order changes. The old loops summed one element at a time
/// down a column of row-major arrays (`t[j][c]` for every `j`, `zt[r][j]` for
/// every `r`), a cache miss per term in one dependent add chain: 3.52 s of a
/// 4.40 s single-thread solve of a 1201-segment dipole (2026-12-12, 9950X3D).
/// Here each output row is accumulated as an `axpy` along an operand row, which
/// is contiguous, for [`PROJECTION_ROWS_PER_PASS`] output rows at once; every
/// element still receives its terms in the original order, and Rust neither
/// contracts to FMA nor reassociates. Output rows are independent, so above
/// [`NORMAL_MATRIX_PARALLEL_MIN_COLS`] basis functions they are formed across
/// the pool, and which thread forms a row does not enter its bits.
fn sine_galerkin_projection(
    z: &ZMatrix,
    t: &[Vec<f64>],
    rhs: &[Complex64],
    m: usize,
) -> (Vec<Vec<Complex64>>, Vec<Complex64>) {
    sine_galerkin_projection_with(z, t, rhs, m, NORMAL_MATRIX_PARALLEL_MIN_COLS)
}

/// [`sine_galerkin_projection`] with its parallel threshold as a parameter, so
/// a test can force either arm.
fn sine_galerkin_projection_with(
    z: &ZMatrix,
    t: &[Vec<f64>],
    rhs: &[Complex64],
    m: usize,
    par_min: usize,
) -> (Vec<Vec<Complex64>>, Vec<Complex64>) {
    let n = z.n;
    let zero = Complex64::new(0.0, 0.0);
    let parallel = m >= par_min;

    // FND-455: `T` is block-diagonal by wire, so most of each row and column
    // is zero. The nonzero span `[lo, hi)` of every row and every column is
    // read from `T` itself, not from the wire endpoints, so what follows holds
    // for any `T`; an all-zero row or column has the empty span `(0, 0)`.
    let row_spans: Vec<(usize, usize)> = t
        .iter()
        .map(|row| nonzero_span(row.iter().copied()))
        .collect();
    let col_spans: Vec<(usize, usize)> = (0..m)
        .map(|c| nonzero_span(t.iter().map(|row| row[c])))
        .collect();

    // Step 1: ZT = Z·T (n × m). Block `k` holds rows `k·B ..`; for each `j`,
    // the `t[j]` row is read once and added into every row of the block.
    // Only `t[j][lo..hi]` is walked: every coefficient outside it is zero and
    // was already skipped, and the zero test stays for the zeros inside it, so
    // this is bit-identical for any `Z`, finite or not.
    let mut zt = vec![vec![zero; m]; n];
    let step1 = |(blk, rows): (usize, &mut [Vec<Complex64>])| {
        let r0 = blk * PROJECTION_ROWS_PER_PASS;
        for (j, (t_row, &(lo, hi))) in t.iter().zip(&row_spans).enumerate() {
            for (dr, zt_row) in rows.iter_mut().enumerate() {
                let zrj = z.get(r0 + dr, j);
                for (cell, &coeff) in zt_row[lo..hi].iter_mut().zip(&t_row[lo..hi]) {
                    if coeff != 0.0 {
                        *cell += zrj * coeff;
                    }
                }
            }
        }
    };
    if parallel {
        zt.par_chunks_mut(PROJECTION_ROWS_PER_PASS)
            .enumerate()
            .for_each(step1);
    } else {
        zt.chunks_mut(PROJECTION_ROWS_PER_PASS)
            .enumerate()
            .for_each(step1);
    }

    // Step 2: A = Tᵀ·ZT (m × m). For each `r`, the `zt[r]` row is read once and
    // added, scaled by `t[r][i]`, into every row `i` of the block.
    //
    // `r` runs only over the hull `[min lo, max hi)` of the row spans of the
    // block's columns `i` (a block straddling wires takes the hull of all of
    // them; an empty hull adds nothing). Every term left out is `0·zt[r][c]`.
    // For a finite `zt[r][c]` that is `±0`, and a sum begun at `+0.0` is never
    // `−0.0` (round to nearest gives `x + (−x) = +0`), so adding `±0` changes
    // no bit: dropping it is bit-identical. For a non-finite one, `0·∞` is NaN,
    // which the full loop does propagate. `ZT` can be non-finite with `Z`
    // finite (step 1 overflows), so it is `ZT` that is checked, and if any
    // element is non-finite every block takes the full range `0..n`, as
    // before. When every column's span is already `0..n` (one wire) the hull
    // is the full range anyway and the check is skipped.
    let every_span_full = col_spans.iter().all(|&span| span == (0, n));
    let restrict = !every_span_full
        && zt
            .iter()
            .all(|row| row.iter().all(|v| v.re.is_finite() && v.im.is_finite()));
    let mut a_mat = vec![vec![zero; m]; m];
    let step2 = |(blk, rows): (usize, &mut [Vec<Complex64>])| {
        let i0 = blk * PROJECTION_ROWS_PER_PASS;
        let (r_lo, r_hi) = if restrict {
            col_spans[i0..i0 + rows.len()]
                .iter()
                .filter(|&&(lo, hi)| lo < hi)
                .fold(None, |hull: Option<(usize, usize)>, &(lo, hi)| {
                    Some(hull.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))))
                })
                .unwrap_or((0, 0))
        } else {
            (0, n)
        };
        for (t_row, zt_row) in t[r_lo..r_hi].iter().zip(&zt[r_lo..r_hi]) {
            for (di, a_row) in rows.iter_mut().enumerate() {
                let coeff = t_row[i0 + di];
                for (cell, &v) in a_row.iter_mut().zip(zt_row) {
                    *cell += coeff * v;
                }
            }
        }
    };
    if parallel {
        a_mat
            .par_chunks_mut(PROJECTION_ROWS_PER_PASS)
            .enumerate()
            .for_each(step2);
    } else {
        a_mat
            .chunks_mut(PROJECTION_ROWS_PER_PASS)
            .enumerate()
            .for_each(step2);
    }

    // Step 3: b = Tᵀ·rhs (m), O(n·m): left as it was.
    let mut b_proj = vec![zero; m];
    for (i, b) in b_proj.iter_mut().enumerate() {
        let mut sum = zero;
        for r in 0..n {
            sum += t[r][i] * rhs[r];
        }
        *b = sum;
    }
    (a_mat, b_proj)
}

/// Below this many unknowns [`normal_matrix`] forms its rows on one thread, and
/// below this many rows still to eliminate [`solve_square_in_place`] updates them
/// on one thread. A pure scheduling choice: both arms give the same bits. Without
/// a threshold, a 200-point sweep of a 51-segment deck (every core already busy
/// with its own point) was measured 20 % slower, 14.2 → 17.3 ms median of 15 runs
/// (2026-12-06, 32-thread Ryzen 9 9950X3D): forking a few hundred tiny rows costs
/// more than it saves. 128 and 64 are the values of the measured prototype.
const NORMAL_MATRIX_PARALLEL_MIN_COLS: usize = 128;
const LU_PARALLEL_MIN_ROWS: usize = 64;

/// The normal matrix `MᴴM` and right-hand side `Mᴴy` of [`solve_normal_equations`],
/// bit for bit what the plain triple loop gives (FND-404).
///
/// Every entry is `Σ_r conj(m[r][i])·m[r][j]`, summed over `r` ascending from
/// `+0.0`, exactly as before; only the memory order and the amount of work
/// change, and the rows are formed in parallel above
/// [`NORMAL_MATRIX_PARALLEL_MIN_COLS`]. Measured at 1201 segments (a 1207 x 1207 system) the plain loop was
/// 2.24 s of a 2.86 s point, 78 %: it read `row[i]` and `row[j]` one heap row
/// apart for each of 1.76·10⁹ terms, in one dependent add chain, and formed both
/// triangles of a Hermitian matrix. Here:
///
/// - `mat` is copied once into column-major storage, so a column is contiguous;
/// - only `j ≥ i` is summed, four columns side by side: four independent chains,
///   each still the original terms in the original order (Rust neither contracts
///   to FMA nor reassociates, so they stay four ordered sums);
/// - the lower triangle is the exact mirror. With num-complex's product,
///   `re(j,i)` is the same two products added in the same order as `re(i,j)`, and
///   `im(j,i)` is the negation of `im(i,j)` term by term, so sum by sum. The one
///   trap is the sign of zero: a running sum from `+0.0` is never `−0.0`, but a
///   `.conj()` of a `+0.0` imaginary part is. Hence `0.0 - v.im`, not `.conj()`:
///   the bit-level test catches the difference, the printed report does not.
fn normal_matrix(
    mat: &[Vec<Complex64>],
    y: &[Complex64],
    cols: usize,
) -> (Vec<Vec<Complex64>>, Vec<Complex64>) {
    let zero = Complex64::new(0.0, 0.0);
    let rows = mat.len();
    let mut colm = vec![zero; rows * cols];
    for (r, row) in mat.iter().enumerate() {
        for j in 0..cols {
            colm[j * rows + r] = row[j];
        }
    }
    let mut ata = vec![vec![zero; cols]; cols];
    let mut aty = vec![zero; cols];
    // Rows are independent: each reads `colm` and writes only itself. Which
    // thread forms a row does not enter its bits.
    let form = |(i, (row, rhs)): (usize, (&mut Vec<Complex64>, &mut Complex64))| {
        *rhs = normal_matrix_row(&colm, rows, y, i, row);
    };
    if cols >= NORMAL_MATRIX_PARALLEL_MIN_COLS {
        ata.par_iter_mut()
            .zip(aty.par_iter_mut())
            .enumerate()
            .for_each(form);
    } else {
        ata.iter_mut()
            .zip(aty.iter_mut())
            .enumerate()
            .for_each(form);
    }
    mirror_upper_triangle(&mut ata);
    (ata, aty)
}

/// Row `i` of [`normal_matrix`]: the entries `j ≥ i` into `out[i..]`, returning
/// `(Mᴴy)_i`. Reads only `colm`; writes only its own row.
fn normal_matrix_row(
    colm: &[Complex64],
    rows: usize,
    y: &[Complex64],
    i: usize,
    out: &mut [Complex64],
) -> Complex64 {
    let zero = Complex64::new(0.0, 0.0);
    let cols = out.len();
    let col = |j: usize| &colm[j * rows..(j + 1) * rows];
    let ci = col(i);
    let mut j = i;
    while j + 4 <= cols {
        let (c0, c1, c2, c3) = (col(j), col(j + 1), col(j + 2), col(j + 3));
        let mut s = [zero; 4];
        for r in 0..rows {
            let a = ci[r].conj();
            s[0] += a * c0[r];
            s[1] += a * c1[r];
            s[2] += a * c2[r];
            s[3] += a * c3[r];
        }
        out[j..j + 4].copy_from_slice(&s);
        j += 4;
    }
    while j < cols {
        let cj = col(j);
        let mut sum = zero;
        for r in 0..rows {
            sum += ci[r].conj() * cj[r];
        }
        out[j] = sum;
        j += 1;
    }
    let mut sum = zero;
    for (a, yr) in ci.iter().zip(y) {
        sum += a.conj() * yr;
    }
    sum
}

/// Fill the strict lower triangle of a Hermitian matrix from its upper one,
/// exactly: `(j, i) = (re, 0.0 − im)` of `(i, j)` (see [`normal_matrix`] for why
/// not `.conj()`).
fn mirror_upper_triangle(a: &mut [Vec<Complex64>]) {
    for i in 1..a.len() {
        let (upper, lower) = a.split_at_mut(i);
        for (j, src) in upper.iter().enumerate() {
            let v = src[i];
            lower[0][j] = Complex64::new(v.re, 0.0 - v.im);
        }
    }
}

fn regularization_lambda(a: &[Vec<Complex64>], rel_scale: f64, floor: f64) -> f64 {
    if a.is_empty() {
        return floor;
    }

    let n = a.len();
    let mut diag_sum = 0.0;
    for (i, row) in a.iter().enumerate().take(n) {
        if i < row.len() {
            diag_sum += row[i].norm();
        }
    }

    let diag_avg = diag_sum / (n as f64);
    (diag_avg * rel_scale).max(floor)
}

/// Result of solving Hallén's augmented system.
pub struct HallenSolution {
    /// Solved segment currents.
    pub currents: Vec<Complex64>,
    /// Homogeneous constants: one cos constant per wire, then one sin constant per
    /// wire with two free ends (`sin_eligible`, FND-158).
    pub c_hom_per_wire: Vec<Complex64>,
    /// Homogeneous-constant coefficient of the first wire (compat field).
    pub c_hom: Complex64,
    /// The smallest pivot of the elimination over its largest
    /// ([`crate::validate::pivot_ratio_caveat`]): `Some` exactly when the system was square
    /// and so solved directly, `None` from the least squares of a rectangular one and from
    /// the device (FND-518).
    pub pivot_ratio: Option<f64>,
}

/// Solve Hallén's augmented system in least-squares form.
///
/// Unknown vector x = [I_0 .. I_{N-1}, C_0 .. C_{W-1}]^T.
///
/// Overdetermined augmented system:
///   A · I - C_w(row)·cos_vec = rhs
///   I[seg] = 0  (for each free wire endpoint not in a junction)
///   I[seg_a] + sign·I[seg_b] = 0  (for each junction)
///
/// `wire_endpoints` is a slice of `(first_seg_idx, last_seg_idx)` per wire.
/// An empty slice falls back to constraining only the global first and last segment,
/// which is correct for single-wire decks.
///
/// `junction_constraints` is a slice of `(seg_a, seg_b, sign)` where each entry
/// encodes a current-continuity constraint `I[seg_a] + sign * I[seg_b] = 0` at a
/// geometric wire junction. Wire endpoint indices that appear in at least one
/// junction constraint will NOT receive a free-end row; free endpoints (not in any
/// junction) receive one — the current extrapolated to the PHYSICAL wire end is
/// zero ([`free_end_row`]). Until FND-156 this was `I = 0` at the end segment's
/// midpoint, which modelled every wire one segment short.
/// Pass an empty slice for the single-wire or collinear-multi-wire case.
///
/// Square, and so solved directly, for every grouping the session builds; a caller's
/// constraints can make it rectangular, and then it is least squares ([`solve_augmented`]).
pub fn solve_hallen(
    z: &ZMatrix,
    rhs: &[Complex64],
    cos_vec: &[f64],
    sin_vec: &[f64],
    wire_endpoints: &[(usize, usize)],
    junction_constraints: &[(usize, usize, f64)],
) -> Result<HallenSolution, SolveError> {
    require_pulse_matrix(z)?;
    let n = z.n;
    if rhs.len() != n || cos_vec.len() != n || sin_vec.len() != n {
        return Err(SolveError::HallenDimensionMismatch {
            z_n: n,
            rhs_len: rhs.len(),
            cos_len: cos_vec.len().min(sin_vec.len()),
        });
    }

    // Build the endpoint constraint list: per-wire if supplied, else global endpoints.
    let fallback_endpoints;
    let endpoints: &[(usize, usize)] = if wire_endpoints.is_empty() || n == 0 {
        fallback_endpoints = if n > 0 { vec![(0usize, n - 1)] } else { vec![] };
        &fallback_endpoints
    } else {
        wire_endpoints
    };

    // The boundary rows — a free-end row per wire end that is not a junction
    // endpoint, then one continuity row per junction — built by the one function the
    // GPU resident solve also takes them from (FND-156).
    let crows = hallen_constraint_rows(endpoints, junction_constraints, z.seg_lengths());
    let constraint_rows = crows.len();

    let w = endpoints.len();
    let sin_col = sin_columns(&sin_eligible(endpoints, junction_constraints));
    let n_sin = sin_col.iter().flatten().count();
    let rows = n + constraint_rows;
    let cols = n + w + n_sin;
    let mut m = vec![vec![Complex64::new(0.0, 0.0); cols]; rows];
    let mut y = vec![Complex64::new(0.0, 0.0); rows];

    // Determine wire index for each segment row from endpoint ranges.
    let mut row_wire = vec![0usize; n];
    for (wi, &(first, last)) in endpoints.iter().enumerate() {
        for rw in row_wire.iter_mut().take(last + 1).skip(first) {
            *rw = wi;
        }
    }

    for r in 0..n {
        for c in 0..n {
            m[r][c] = z.get(r, c);
        }
        let c_col = n + row_wire[r];
        m[r][c_col] = Complex64::new(-cos_vec[r], 0.0);
        if let Some(k) = sin_col[row_wire[r]] {
            m[r][n + w + k] = Complex64::new(-sin_vec[r], 0.0);
        }
        y[r] = rhs[r];
    }

    write_constraint_rows(&mut m, n, &crows, |seg, v, row| {
        row[seg] += Complex64::new(v, 0.0);
    });
    if augmented_excitation_in_homogeneous_span(&m, &y, n) {
        return Err(SolveError::ExcitationInHomogeneousSpan);
    }

    let (x, pivot_ratio) = solve_augmented(m, &y)?;
    let c_hom_per_wire = x[n..].to_vec();
    Ok(HallenSolution {
        currents: x[..n].to_vec(),
        c_hom: c_hom_per_wire
            .first()
            .copied()
            .unwrap_or(Complex64::new(0.0, 0.0)),
        c_hom_per_wire,
        pivot_ratio,
    })
}

/// Hallén's system in the linear basis on conductor paths (FND-504/505): the `n`
/// midpoint rows of `z` and `extra`, unknowns
/// `x = [I_0 … I_{n−1}, C_0 … C_{S−1}, D_0 … D_{S−1}]` over the `S` straight
/// sections of all conductors. Midpoint row `r` takes the constants of `section_of[r]`, an extra row
/// those its terms name.
///
/// `corner` are the transverse term's entries of the midpoint rows, added to `z`'s here
/// as [`solve_hallen_paths`] adds [`BendLayout`]'s; an extra row carries its own.
///
/// There are no free-end rows — the pinned hats carry `I = 0` at both tips. The system is
/// square: `2·S` extra rows, the two tips of each conductor and two rows at each bend.
/// Its first act is to refuse a matrix of another basis than [`HallenBasis::Linear`]
/// ([`SolveError::BasisMismatch`]). No excitation is read: `v`'s and `extra`'s right sides
/// are one drive's, and this is every drive's ([`crate::factored::FactoredSquare`]).
pub(crate) fn hallen_linear_system(
    z: &ZMatrix,
    v: &crate::excitation::HallenRhs,
    section_of: &[usize],
    corner: &[(usize, usize, Complex64)],
    extra: &[crate::hallen_linear::ExtraRow],
) -> Result<Vec<Vec<Complex64>>, SolveError> {
    if z.basis() != HallenBasis::Linear {
        return Err(SolveError::BasisMismatch {
            matrix: z.basis(),
            solver: HallenBasis::Linear,
        });
    }
    let n = z.n;
    let sections = section_of.iter().max().map_or(0, |g| g + 1);
    if v.cos_vec.len() != n
        || v.sin_vec.len() != n
        || section_of.len() != n
        || extra.len() != 2 * sections
        || extra.iter().any(|t| t.row.len() != n)
    {
        return Err(SolveError::HallenDimensionMismatch {
            z_n: n,
            rhs_len: v.rhs.len(),
            cos_len: v.cos_vec.len().min(v.sin_vec.len()),
        });
    }
    let cols = n + 2 * sections;
    let mut m = vec![vec![Complex64::new(0.0, 0.0); cols]; n + extra.len()];
    for r in 0..n {
        for c in 0..n {
            m[r][c] = z.get(r, c);
        }
        let g = section_of[r];
        m[r][n + g] = Complex64::new(-v.cos_vec[r], 0.0);
        m[r][n + sections + g] = Complex64::new(-v.sin_vec[r], 0.0);
    }
    for &(r, c, value) in corner {
        m[r][c] += value;
    }
    for (row, x) in m[n..].iter_mut().zip(extra) {
        row[..n].copy_from_slice(&x.row);
        for &(g, cos, sin) in &x.terms {
            row[n + g] += Complex64::new(-cos, 0.0);
            row[n + sections + g] += Complex64::new(-sin, 0.0);
        }
    }
    Ok(m)
}

/// Hallén solve over **conductor paths** — the general-junction delta-gap solver
/// (PH9-CHK-002).
///
/// This generalizes [`solve_hallen`] from contiguous single wires to arbitrary
/// degree-2 conductor chains (bends, start-to-start / end-to-end splits). The
/// difference is entirely in how the homogeneous term and the free-end boundary
/// condition are addressed:
///
/// - `path_of_seg[m]` assigns each segment to a logical conductor path; all
///   segments on a path **share one** homogeneous constant `C`. There is one `C`
///   column per distinct path.
/// - `free_end_rows` are the free-end boundary rows (see [`free_end_row`]) — the two
///   physical free ends of each open chain, *not* every `GW` endpoint. Interior
///   degree-2 junctions receive no constraint (the current flows through them
///   continuously, exactly as inside a single wire).
///
/// The caller must pass a `cos_vec` and `rhs` already built with the path sign and
/// signed arc-length convention (see [`build_hallen_rhs`]): the current on
/// segment `m` in its own direction is `sign[m]·I_path(s_m)`, so
/// `cos_vec[m] = sign[m]·cos(k·s_m)` and the source term carries the same sign.
///
/// Solved as [`solve_hallen`]'s system is, by [`solve_augmented`].
///
/// [`build_hallen_rhs`]: crate::build_hallen_rhs
pub fn solve_hallen_paths(
    z: &ZMatrix,
    rhs: &[Complex64],
    cos_vec: &[f64],
    sin_vec: &[f64],
    path_of_seg: &[usize],
    free_end_rows: &[ConstraintRow],
    bend_layout: &BendLayout,
) -> Result<HallenSolution, SolveError> {
    require_pulse_matrix(z)?;
    let bends = &bend_layout.rows;
    let n = z.n;
    if rhs.len() != n || cos_vec.len() != n || sin_vec.len() != n || path_of_seg.len() != n {
        return Err(SolveError::HallenDimensionMismatch {
            z_n: n,
            rhs_len: rhs.len(),
            cos_len: cos_vec.len(),
        });
    }

    let num_paths = path_of_seg.iter().copied().max().map_or(0, |m| m + 1);
    let constraint_rows = free_end_rows.len();
    let rows = n + constraint_rows + 2 * bends.len();
    // Every path has two free ends (FND-158), so every path takes both
    // homogeneous solutions — unless it is a single segment, whose one row
    // cannot fix two constants.
    let mut path_len = vec![0usize; num_paths];
    for &p in path_of_seg {
        path_len[p] += 1;
    }
    let sin_col = sin_columns(&path_len.iter().map(|&l| l >= 2).collect::<Vec<_>>());
    let cols = n + num_paths + sin_col.iter().flatten().count();
    let mut m = vec![vec![Complex64::new(0.0, 0.0); cols]; rows];
    let mut y = vec![Complex64::new(0.0, 0.0); rows];

    for r in 0..n {
        for c in 0..n {
            m[r][c] = z.get(r, c);
        }
    }
    // The corner term (FND-162 stage 1b): Hallén's tangential rows made whole at
    // a bend. Additive, so a path without bends is untouched.
    for &(r, c, v) in &bend_layout.corner {
        m[r][c] += v;
    }
    for r in 0..n {
        let c_col = n + path_of_seg[r];
        m[r][c_col] = Complex64::new(-cos_vec[r], 0.0);
        if let Some(k) = sin_col[path_of_seg[r]] {
            m[r][n + num_paths + k] = Complex64::new(-sin_vec[r], 0.0);
        }
        y[r] = rhs[r];
    }

    // Free-end rows (the open-chain terminals only), extrapolated to the physical
    // end along the path — built by `path_end_rows`, which knows the path's
    // traversal order, signs and segment lengths (FND-156).
    write_constraint_rows(&mut m, n, free_end_rows, |seg, v, row| {
        row[seg] += Complex64::new(v, 0.0);
    });

    // Two rows per bend (FND-162): path-current continuity and equal potential.
    // Both sections of a bend are ≥ 2 segments (the layout builder guarantees
    // it), so both carry a sin column.
    for (b, bend) in bends.iter().enumerate() {
        let r = n + constraint_rows + 2 * b;
        for &(seg, coef) in &bend.continuity {
            m[r][seg] += Complex64::new(coef, 0.0);
        }
        let d_col = |g: usize| {
            n + num_paths + sin_col[g].expect("a bend's sections carry a sin column (≥ 2 segments)")
        };
        if bend.joined {
            let row = &mut m[r];
            for &(seg, v) in &bend.a_currents {
                row[seg] += v;
            }
            row[n + bend.group_a] += Complex64::new(bend.cos0, 0.0);
            row[d_col(bend.group_a)] += Complex64::new(bend.sin0, 0.0);
            row[n + bend.group_b] += Complex64::new(-bend.cos0, 0.0);
            row[d_col(bend.group_b)] += Complex64::new(-bend.sin0, 0.0);
        }
        let phi = &mut m[r + 1];
        for &(seg, v) in &bend.phi_currents {
            phi[seg] += v;
        }
        phi[n + bend.group_a] += Complex64::new(-bend.sin0, 0.0);
        phi[d_col(bend.group_a)] += Complex64::new(bend.cos0, 0.0);
        phi[n + bend.group_b] += Complex64::new(bend.sin0, 0.0);
        phi[d_col(bend.group_b)] += Complex64::new(-bend.cos0, 0.0);
    }

    if augmented_excitation_in_homogeneous_span(&m, &y, n) {
        return Err(SolveError::ExcitationInHomogeneousSpan);
    }
    let (x, pivot_ratio) = solve_augmented(m, &y)?;
    let c_hom_per_wire = x[n..].to_vec();
    Ok(HallenSolution {
        currents: x[..n].to_vec(),
        c_hom: c_hom_per_wire
            .first()
            .copied()
            .unwrap_or(Complex64::new(0.0, 0.0)),
        c_hom_per_wire,
        pivot_ratio,
    })
}

/// Hallén solve for a **distributed** (asymmetric) excitation such as an
/// incident plane wave.
///
/// Unlike [`solve_hallen`] — which carries a single `cos(k·s)` homogeneous
/// constant per wire, sufficient for the *symmetric* delta-gap source — this
/// path carries **both** homogeneous constants per wire (`cos` and `sin`), the
/// two degrees of freedom classical Hallén needs to satisfy `I = 0` at both wire
/// endpoints for a general asymmetric current. The delta-gap `solve_hallen`
/// path is intentionally left unchanged so the validated corpus is unaffected.
///
/// The per-segment row is `Z·I − C_cos·cos(k·s) − C_sin·sin(k·s) = rhs`, plus a
/// free-end row at each wire end ([`free_end_row`]: zero current at the physical
/// end, not at the end segment's midpoint). The system is square
/// (`N + 2·wires` unknowns and equations) and solved directly, as
/// [`solve_hallen`]'s is. Returns the segment currents.
pub fn solve_hallen_planewave(
    z: &ZMatrix,
    rhs: &[Complex64],
    cos_vec: &[f64],
    sin_vec: &[f64],
    wire_endpoints: &[(usize, usize)],
) -> Result<Vec<Complex64>, SolveError> {
    planewave_solution(z, rhs, cos_vec, sin_vec, wire_endpoints).map(|s| s.currents)
}

/// [`solve_hallen_planewave`] with the constants and the pivot ratio of its system. The
/// constants are `cos` then `sin` wire by wire, not [`HallenSolution`]'s usual order.
pub(crate) fn planewave_solution(
    z: &ZMatrix,
    rhs: &[Complex64],
    cos_vec: &[f64],
    sin_vec: &[f64],
    wire_endpoints: &[(usize, usize)],
) -> Result<HallenSolution, SolveError> {
    require_pulse_matrix(z)?;
    let n = z.n;
    if rhs.len() != n || cos_vec.len() != n || sin_vec.len() != n {
        return Err(SolveError::HallenDimensionMismatch {
            z_n: n,
            rhs_len: rhs.len(),
            cos_len: cos_vec.len().min(sin_vec.len()),
        });
    }

    let fallback_endpoints;
    let endpoints: &[(usize, usize)] = if wire_endpoints.is_empty() || n == 0 {
        fallback_endpoints = if n > 0 { vec![(0usize, n - 1)] } else { vec![] };
        &fallback_endpoints
    } else {
        wire_endpoints
    };

    let w = endpoints.len();
    // Two free-end rows per wire (no junctions on this path — the builder refuses
    // them), built by the same function every other variant uses. The plane-wave
    // sites need this as much as the driven ones and are harder to catch: the
    // reciprocity gates compare pattern SHAPES, and a one-segment-short wire barely
    // moves a normalised pattern, so a fix that missed this site would pass them
    // all (FND-156).
    let crows = hallen_constraint_rows(endpoints, &[], z.seg_lengths());
    let constraint_rows = crows.len();
    let rows = n + constraint_rows;
    // Two homogeneous constants (cos, sin) per wire.
    let cols = n + 2 * w;
    let mut m = vec![vec![Complex64::new(0.0, 0.0); cols]; rows];
    let mut y = vec![Complex64::new(0.0, 0.0); rows];

    let mut row_wire = vec![0usize; n];
    for (wi, &(first, last)) in endpoints.iter().enumerate() {
        for rw in row_wire.iter_mut().take(last + 1).skip(first) {
            *rw = wi;
        }
    }

    for r in 0..n {
        for c in 0..n {
            m[r][c] = z.get(r, c);
        }
        let wi = row_wire[r];
        m[r][n + 2 * wi] = Complex64::new(-cos_vec[r], 0.0);
        m[r][n + 2 * wi + 1] = Complex64::new(-sin_vec[r], 0.0);
        y[r] = rhs[r];
    }

    write_constraint_rows(&mut m, n, &crows, |seg, v, row| {
        row[seg] += Complex64::new(v, 0.0);
    });

    let (x, pivot_ratio) = solve_augmented(m, &y)?;
    let c_hom_per_wire = x[n..].to_vec();
    Ok(HallenSolution {
        currents: x[..n].to_vec(),
        c_hom: c_hom_per_wire
            .first()
            .copied()
            .unwrap_or(Complex64::new(0.0, 0.0)),
        c_hom_per_wire,
        pivot_ratio,
    })
}

/// Result of a current-source Hallén solve (PH8-CHK-001).
#[derive(Debug, Clone)]
pub struct CurrentSourceSolution {
    /// Solved segment currents (the source segment carries the forced current).
    pub currents: Vec<Complex64>,
    /// Port voltage `V` that sustains the forced current — the dual of the
    /// delta-gap source. The feedpoint impedance is `V / I₀`.
    pub port_voltage: Complex64,
}

/// Gaussian elimination with partial pivoting.
pub(crate) fn solve_square_in_place(
    a: &mut [Vec<Complex64>],
    b: &mut [Complex64],
) -> Result<Vec<Complex64>, SolveError> {
    let n = a.len();
    if b.len() != n {
        return Err(SolveError::DimensionMismatch {
            z_n: n,
            v_len: b.len(),
        });
    }

    // Build augmented matrix [A | b].
    let mut aug: Vec<Vec<Complex64>> = (0..n)
        .map(|i| {
            let mut row = a[i].clone();
            row.push(b[i]);
            row
        })
        .collect();

    for col in 0..n {
        // Find pivot row (max |a[row][col]|).
        let pivot = (col..n)
            .max_by(|&r1, &r2| {
                aug[r1][col]
                    .norm()
                    .partial_cmp(&aug[r2][col].norm())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .unwrap();

        if aug[pivot][col].norm() < 1e-30 {
            return Err(SolveError::Singular);
        }

        aug.swap(col, pivot);

        let diag = aug[col][col];
        // Eliminate rows below. Each row's update reads only itself and the pivot
        // row, so the rows run concurrently with no operation or order changed
        // within a row (FND-404); pivot search, swap and back-substitution stay
        // serial.
        let (head, tail) = aug.split_at_mut(col + 1);
        let prow = &head[col];
        if tail.len() >= LU_PARALLEL_MIN_ROWS {
            tail.par_iter_mut()
                .with_min_len(8)
                .for_each(|r| eliminate_row(r, prow, col, diag));
        } else {
            for r in tail {
                eliminate_row(r, prow, col, diag);
            }
        }
    }

    // Back-substitution.
    let mut x = vec![Complex64::new(0.0, 0.0); n];
    for i in (0..n).rev() {
        let mut sum = aug[i][n]; // RHS
        for j in (i + 1)..n {
            sum -= aug[i][j] * x[j];
        }
        x[i] = sum / aug[i][i];
    }

    Ok(x)
}

/// One row's update for pivot column `col`: `row[k] -= (row[col] / diag) ·
/// prow[k]` for `k = col ..` the end of `row` (the augmented column included).
fn eliminate_row(row: &mut [Complex64], prow: &[Complex64], col: usize, diag: Complex64) {
    let factor = row[col] / diag;
    for (x, p) in row[col..].iter_mut().zip(&prow[col..]) {
        let sub = factor * *p;
        *x -= sub;
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "pulse_direct_tests.rs"]
pub(crate) mod pulse_direct_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basis::{ContinuityTransform, SinusoidalTransform};
    use crate::matrix::ZMatrix;
    use num_complex::Complex64;

    /// The normal matrix as it was formed before FND-404: both triangles, row by
    /// row, one sum per entry. The reference the fast form must match bit for bit.
    fn normal_matrix_reference(
        mat: &[Vec<Complex64>],
        y: &[Complex64],
        cols: usize,
    ) -> (Vec<Vec<Complex64>>, Vec<Complex64>) {
        let mut ata = vec![vec![Complex64::new(0.0, 0.0); cols]; cols];
        let mut aty = vec![Complex64::new(0.0, 0.0); cols];
        for i in 0..cols {
            for j in 0..cols {
                let mut sum = Complex64::new(0.0, 0.0);
                for row in mat {
                    sum += row[i].conj() * row[j];
                }
                ata[i][j] = sum;
            }
            let mut sum = Complex64::new(0.0, 0.0);
            for (row, yr) in mat.iter().zip(y) {
                sum += row[i].conj() * yr;
            }
            aty[i] = sum;
        }
        (ata, aty)
    }

    /// A deterministic pseudo-random complex matrix (xorshift), with columns 0
    /// and `real_col` real and the last column all zero, so the sign-of-zero and
    /// empty-sum cases are in every size.
    fn test_matrix(rows: usize, cols: usize, seed: u64) -> (Vec<Vec<Complex64>>, Vec<Complex64>) {
        let mut s = seed | 1;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        let real_col = cols / 2;
        let zero_col = cols.saturating_sub(1);
        let mat = (0..rows)
            .map(|_| {
                (0..cols)
                    .map(|j| {
                        let (re, im) = (next(), next());
                        if cols > 2 && j == zero_col {
                            Complex64::new(0.0, 0.0)
                        } else if j == real_col || j == 0 {
                            Complex64::new(re, 0.0)
                        } else {
                            Complex64::new(re, im)
                        }
                    })
                    .collect()
            })
            .collect();
        let y = (0..rows).map(|_| Complex64::new(next(), next())).collect();
        (mat, y)
    }

    /// Count the words in which two complex arrays differ, comparing bits (so a
    /// `-0.0` against a `+0.0` counts; `==` would call them equal).
    fn bit_mismatches(a: &[Complex64], b: &[Complex64]) -> usize {
        assert_eq!(a.len(), b.len());
        a.iter()
            .zip(b)
            .map(|(x, y)| {
                usize::from(x.re.to_bits() != y.re.to_bits())
                    + usize::from(x.im.to_bits() != y.im.to_bits())
            })
            .sum()
    }

    /// Steps 1-3 of the sine-basis projection exactly as they were before
    /// FND-414: the reference [`sine_galerkin_projection`] must match bit for bit.
    fn sine_galerkin_projection_reference(
        z: &ZMatrix,
        global_t: &[Vec<f64>],
        rhs: &[Complex64],
        m: usize,
    ) -> (Vec<Vec<Complex64>>, Vec<Complex64>) {
        let n = z.n;
        let mut zt = vec![vec![Complex64::new(0.0, 0.0); m]; n];
        for r in 0..n {
            for c in 0..m {
                let mut sum = Complex64::new(0.0, 0.0);
                for (j, t_row) in global_t.iter().enumerate() {
                    let coeff = t_row[c];
                    if coeff != 0.0 {
                        sum += z.get(r, j) * coeff;
                    }
                }
                zt[r][c] = sum;
            }
        }
        let mut a_mat = vec![vec![Complex64::new(0.0, 0.0); m]; m];
        for i in 0..m {
            for j in 0..m {
                let mut sum = Complex64::new(0.0, 0.0);
                for r in 0..n {
                    sum += global_t[r][i] * zt[r][j];
                }
                a_mat[i][j] = sum;
            }
        }
        let mut b_proj = vec![Complex64::new(0.0, 0.0); m];
        for i in 0..m {
            let mut sum = Complex64::new(0.0, 0.0);
            for r in 0..n {
                sum += global_t[r][i] * rhs[r];
            }
            b_proj[i] = sum;
        }
        (a_mat, b_proj)
    }

    /// FND-414: the blocked projection is the old one bit for bit, on the `T`
    /// the solver builds, with one to three wires (other wires' blocks are the
    /// only exact zeros in `T`: no `sin((p+1)π(j+½)/n_w)` is), wire lengths
    /// around the 4-row block remainder, and both arms of the parallel
    /// threshold. `Z` is random with some entries of exactly `±0.0`, so a term
    /// of either sign of zero is summed.
    #[test]
    fn sine_galerkin_projection_is_bit_identical_to_the_reference() {
        let layouts: Vec<Vec<usize>> = vec![
            vec![2],
            vec![3],
            vec![5],
            vec![8],
            vec![9],
            vec![2, 3],
            vec![7, 6],
            vec![4, 9, 5],
            vec![40, 33],
            vec![61, 2, 30],
            // FND-455: a 4-column block spanning three and four wires, so the
            // step-2 row range is a hull over more than two row spans.
            vec![2, 2, 2, 2, 3],
            vec![3, 2, 2, 40],
        ];
        for (seed, wires) in layouts.iter().enumerate() {
            let mut endpoints = Vec::new();
            let mut first = 0;
            for &len in wires {
                endpoints.push((first, first + len - 1));
                first += len;
            }
            let n = first;
            let m: usize = wires.iter().map(|w| w - 1).sum();
            let (mat, rhs) = test_matrix(n, n, 0x5eed_0414 + seed as u64);
            let mut z = ZMatrix::new(n);
            for (r, row) in mat.iter().enumerate() {
                for (c, &v) in row.iter().enumerate() {
                    let v = match (r * 7 + c * 3) % 11 {
                        0 => Complex64::new(0.0, -0.0),
                        1 => Complex64::new(-0.0, 0.0),
                        _ => v,
                    };
                    z.set(r, c, v);
                }
            }
            let t = global_sine_transform(n, m, &endpoints);
            let (ref_a, ref_b) = sine_galerkin_projection_reference(&z, &t, &rhs, m);
            for par_min in [usize::MAX, 0] {
                let (a, b) = sine_galerkin_projection_with(&z, &t, &rhs, m, par_min);
                let bad: usize = a
                    .iter()
                    .zip(&ref_a)
                    .map(|(x, y)| bit_mismatches(x, y))
                    .sum::<usize>()
                    + bit_mismatches(&b, &ref_b);
                assert_eq!(
                    bad, 0,
                    "wires {wires:?}, par_min {par_min}: {bad} words differ from the reference"
                );
            }
        }
    }

    /// `n` segments as consecutive wires of the given lengths: the endpoints the
    /// block transforms take, and `n`.
    fn wire_endpoints(wires: &[usize]) -> (Vec<(usize, usize)>, usize) {
        let mut endpoints = Vec::new();
        let mut first = 0;
        for &len in wires {
            endpoints.push((first, first + len - 1));
            first += len;
        }
        (endpoints, first)
    }

    /// Words of the projected `A` and `b` that differ from the reference's.
    fn projection_mismatches(
        got: &(Vec<Vec<Complex64>>, Vec<Complex64>),
        want: &(Vec<Vec<Complex64>>, Vec<Complex64>),
    ) -> usize {
        got.0
            .iter()
            .zip(&want.0)
            .map(|(x, y)| bit_mismatches(x, y))
            .sum::<usize>()
            + bit_mismatches(&got.1, &want.1)
    }

    /// FND-455: the step-2 row range is left at `0..n` when `ZT` holds a
    /// non-finite element, since an omitted `0·∞` is NaN. Two cases on three
    /// wires, both arms of the parallel threshold: an `∞` in `Z`, and a `Z`
    /// that is finite but whose row 0 (±1.7e308 on the first wire's columns,
    /// one sign) overflows step 1, so only `ZT` is non-finite. Checking `Z`
    /// instead of `ZT` passes the first case and fails the second.
    #[test]
    fn sine_galerkin_projection_keeps_the_full_range_for_a_non_finite_zt() {
        let wires = [8usize, 5, 6];
        let (endpoints, n) = wire_endpoints(&wires);
        let m: usize = wires.iter().map(|w| w - 1).sum();
        let t = global_sine_transform(n, m, &endpoints);
        for case in ["inf in Z", "Z finite, ZT overflows"] {
            let (mat, rhs) = test_matrix(n, n, 0x5eed_0455);
            let mut z = ZMatrix::new(n);
            for (r, row) in mat.iter().enumerate() {
                for (c, &v) in row.iter().enumerate() {
                    z.set(r, c, v);
                }
            }
            if case == "inf in Z" {
                z.set(2, 3, Complex64::new(f64::INFINITY, 0.5));
            } else {
                for c in 0..wires[0] {
                    z.set(0, c, Complex64::new(1.7e308, -1.7e308));
                }
            }
            let zt_finite = (0..n).all(|r| {
                (0..m).all(|c| {
                    let s: Complex64 = (0..n).map(|j| z.get(r, j) * t[j][c]).sum();
                    s.re.is_finite() && s.im.is_finite()
                })
            });
            assert!(!zt_finite, "{case}: the fixture must make ZT non-finite");
            let want = sine_galerkin_projection_reference(&z, &t, &rhs, m);
            assert!(
                want.0
                    .iter()
                    .flatten()
                    .any(|v| v.re.is_nan() || v.im.is_nan()),
                "{case}: the full loop must give a NaN the restricted one would not"
            );
            for par_min in [usize::MAX, 0] {
                let got = sine_galerkin_projection_with(&z, &t, &rhs, m, par_min);
                let bad = projection_mismatches(&got, &want);
                assert_eq!(bad, 0, "{case}, par_min {par_min}: {bad} words differ");
            }
        }
    }

    /// FND-455: the spans are read from `T` itself, so a `T` that is not a
    /// wire-block transform still projects bit for bit: an all-zero row and an
    /// all-zero column (empty spans), a column whose nonzeros are far apart, a
    /// row with zeros inside its span, and a block whose columns' spans do not
    /// touch. Run with a finite `Z` (the restricted step-2 range) and with an
    /// `∞` in `Z`'s column 1: row 1 of `T` is zero at columns 1 and 2 inside
    /// its span `[0, 4)`, so the step-1 zero test inside the span is what keeps
    /// a `0·∞` out of `ZT`.
    #[test]
    fn sine_galerkin_projection_reads_its_spans_from_t() {
        let (n, m) = (9usize, 6usize);
        let mut t = vec![vec![0.0f64; m]; n];
        t[0][0] = 0.5;
        t[1][0] = -0.25;
        t[1][3] = 0.625; // row 1: zeros at columns 1 and 2 inside its span
        t[7][1] = 1.5; // column 1: rows 4 and 7, far apart
        t[4][1] = 2.0;
        // column 2 stays all zero; row 3 stays all zero
        t[4][3] = 0.75;
        t[8][4] = -1.0;
        t[5][5] = 3.0;
        t[6][5] = -0.0; // a negative zero is a zero: row 6's span is empty
        t[2][5] = 0.125;
        for inf in [false, true] {
            let (mat, rhs) = test_matrix(n, n, 0x5eed_7455);
            let mut z = ZMatrix::new(n);
            for (r, row) in mat.iter().enumerate() {
                for (c, &v) in row.iter().enumerate() {
                    z.set(r, c, v);
                }
            }
            if inf {
                z.set(3, 1, Complex64::new(f64::INFINITY, -2.0));
            }
            let want = sine_galerkin_projection_reference(&z, &t, &rhs, m);
            for par_min in [usize::MAX, 0] {
                let got = sine_galerkin_projection_with(&z, &t, &rhs, m, par_min);
                let bad = projection_mismatches(&got, &want);
                assert_eq!(bad, 0, "inf {inf}, par_min {par_min}: {bad} words differ");
            }
        }
    }

    /// [`projected_system`] exactly as it was before FND-455: the reference the
    /// column-list form must match bit for bit.
    fn projected_system_reference(
        z: &ZMatrix,
        v: &[Complex64],
        t: &[Vec<f64>],
    ) -> (Vec<Vec<Complex64>>, Vec<Complex64>) {
        let n = z.n;
        let m = t.first().map_or(0, Vec::len);
        let mut zt = vec![vec![Complex64::new(0.0, 0.0); m]; n];
        for (r, zt_row) in zt.iter_mut().enumerate().take(n) {
            for (c, zt_cell) in zt_row.iter_mut().enumerate().take(m) {
                let mut sum = Complex64::new(0.0, 0.0);
                for (seg, t_row) in t.iter().enumerate().take(n) {
                    let coeff = t_row[c];
                    if coeff != 0.0 {
                        sum += z.get(r, seg) * coeff;
                    }
                }
                *zt_cell = sum;
            }
        }
        let mut projected_z = vec![vec![Complex64::new(0.0, 0.0); m]; m];
        let mut projected_v = vec![Complex64::new(0.0, 0.0); m];
        for i in 0..m {
            for j in 0..m {
                let mut sum = Complex64::new(0.0, 0.0);
                for row in 0..n {
                    let coeff = t[row][i];
                    if coeff != 0.0 {
                        sum += coeff * zt[row][j];
                    }
                }
                projected_z[i][j] = sum;
            }
            let mut sum = Complex64::new(0.0, 0.0);
            for row in 0..n {
                let coeff = t[row][i];
                if coeff != 0.0 {
                    sum += coeff * v[row];
                }
            }
            projected_v[i] = sum;
        }
        (projected_z, projected_v)
    }

    /// FND-455: the column-list [`projected_system`] is the old loops bit for
    /// bit, with the block sinusoidal and block continuity transforms on one to
    /// four wires (a 4-column block across three and four wires included), and
    /// with a dense `T` whose columns hold many terms, so their order counts. `Z`
    /// holds `±0.0` entries and an `∞`, and `v` an `∞`: the old loops skipped a
    /// zero coefficient, so a `0·∞` never formed and no precondition applies.
    #[test]
    fn projected_system_is_bit_identical_to_the_reference() {
        let layouts: Vec<Vec<usize>> = vec![
            vec![2],
            vec![7],
            vec![2, 3],
            vec![9, 4, 6],
            vec![2, 2, 2, 2, 3],
            vec![150, 140],
        ];
        for (seed, wires) in layouts.iter().enumerate() {
            let (endpoints, n) = wire_endpoints(wires);
            let (mat, mut v) = test_matrix(n, n, 0x5eed_9455 + seed as u64);
            let mut z = ZMatrix::new(n);
            for (r, row) in mat.iter().enumerate() {
                for (c, &x) in row.iter().enumerate() {
                    let x = match (r * 5 + c * 3) % 13 {
                        0 => Complex64::new(0.0, -0.0),
                        1 => Complex64::new(-0.0, 0.0),
                        _ => x,
                    };
                    z.set(r, c, x);
                }
            }
            z.set(n - 1, 0, Complex64::new(f64::INFINITY, -1.0));
            v[0] = Complex64::new(-f64::INFINITY, 2.0);
            // The block transforms hold at most two nonzeros per column, and
            // a two-term sum from `+0.0` has the same bits in either order;
            // a dense `T` (every third coefficient zero) pins the row order.
            let m_dense = n.min(7);
            let (t_src, _) = test_matrix(n, m_dense, 0x5eed_a455 + seed as u64);
            let dense: Vec<Vec<f64>> = t_src
                .iter()
                .enumerate()
                .map(|(r, row)| {
                    row.iter()
                        .enumerate()
                        .map(|(c, x)| if (r + c) % 3 == 0 { 0.0 } else { x.re * 1e3 })
                        .collect()
                })
                .collect();
            for (name, t) in [
                (
                    "sinusoidal",
                    build_block_sinusoidal_transform(n, &endpoints),
                ),
                (
                    "continuity",
                    build_block_continuity_transform(n, &endpoints),
                ),
                ("dense", dense),
            ] {
                let want = projected_system_reference(&z, &v, &t);
                let got = projected_system(&z, &v, &t);
                let bad = projection_mismatches(&got, &want);
                assert_eq!(bad, 0, "{name}, wires {wires:?}: {bad} words differ");
            }
        }
    }

    /// FND-404: the fast normal matrix is the old one bit for bit. Square and
    /// tall, every width around the 4-column blocking remainder, with a real
    /// column (whose mirrored imaginary parts are zeros of a definite sign) and an
    /// all-zero one. A report-level test cannot see the mirror's sign of zero:
    /// replacing it by `.conj()` was measured to change one word here and no
    /// printed digit.
    #[test]
    fn normal_matrix_is_bit_identical_to_the_reference() {
        let mut sizes: Vec<(usize, usize)> = (1..=9).map(|c| (c, c)).collect();
        sizes.extend((1..=9).map(|c| (c + 5, c)));
        sizes.extend([(0, 3), (3, 0), (40, 33), (47, 38)]);
        // Either side of the parallel threshold: from 128 columns the rows are
        // formed across the pool.
        let t = NORMAL_MATRIX_PARALLEL_MIN_COLS;
        sizes.extend([(t + 2, t - 1), (t, t), (t + 7, t + 1)]);
        for (seed, &(rows, cols)) in sizes.iter().enumerate() {
            let (mat, y) = test_matrix(rows, cols, 0x9e37_79b9 + seed as u64);
            let (ata, aty) = normal_matrix(&mat, &y, cols);
            let (ref_ata, ref_aty) = normal_matrix_reference(&mat, &y, cols);
            let bad: usize = ata
                .iter()
                .zip(&ref_ata)
                .map(|(a, b)| bit_mismatches(a, b))
                .sum::<usize>()
                + bit_mismatches(&aty, &ref_aty);
            assert_eq!(
                bad, 0,
                "{rows} x {cols}: {bad} words differ from the reference"
            );
        }
    }

    /// Gaussian elimination as it was before FND-404, one row after another: the
    /// reference the parallel row updates must match bit for bit.
    fn solve_square_reference(a: &[Vec<Complex64>], b: &[Complex64]) -> Vec<Complex64> {
        let n = a.len();
        let mut aug: Vec<Vec<Complex64>> = (0..n)
            .map(|i| {
                let mut row = a[i].clone();
                row.push(b[i]);
                row
            })
            .collect();
        for col in 0..n {
            let pivot = (col..n)
                .max_by(|&r1, &r2| {
                    aug[r1][col]
                        .norm()
                        .partial_cmp(&aug[r2][col].norm())
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .unwrap();
            aug.swap(col, pivot);
            let diag = aug[col][col];
            for row in (col + 1)..n {
                let factor = aug[row][col] / diag;
                for k in col..=n {
                    let sub = factor * aug[col][k];
                    aug[row][k] -= sub;
                }
            }
        }
        let mut x = vec![Complex64::new(0.0, 0.0); n];
        for i in (0..n).rev() {
            let mut sum = aug[i][n];
            for j in (i + 1)..n {
                sum -= aug[i][j] * x[j];
            }
            x[i] = sum / aug[i][i];
        }
        x
    }

    /// FND-404: the LU with its rows updated across the pool is the serial one,
    /// bit for bit, either side of the row threshold. Row 0's diagonal is small, so
    /// the first pivot is a swap: the update must read the pivot row after it.
    #[test]
    fn parallel_lu_is_bit_identical_to_serial() {
        let t = LU_PARALLEL_MIN_ROWS;
        for (seed, n) in [5, t - 1, t, t + 1, 2 * t + 3].into_iter().enumerate() {
            let (mut a, _) = test_matrix(n, n, 0x51ed + seed as u64);
            // Diagonally weighted so it is well posed; no zero column here.
            for (i, row) in a.iter_mut().enumerate() {
                for v in row.iter_mut() {
                    if *v == Complex64::new(0.0, 0.0) {
                        *v = Complex64::new(0.25, -0.5);
                    }
                }
                row[i] += Complex64::new(n as f64 * 0.1, 0.0);
            }
            a[0][0] = Complex64::new(1e-3, 0.0);
            let b: Vec<Complex64> = (0..n)
                .map(|i| Complex64::new(1.0 + i as f64, -0.5 * i as f64))
                .collect();
            let reference = solve_square_reference(&a, &b);
            let (mut a2, mut b2) = (a.clone(), b.clone());
            let x = solve_square_in_place(&mut a2, &mut b2).expect("solves");
            let bad = bit_mismatches(&x, &reference);
            assert_eq!(bad, 0, "n = {n}: {bad} words differ from the serial LU");
        }
    }

    /// The row's value on a current: what the solver forces to zero.
    fn row_value(row: ConstraintRow, i: &[f64]) -> f64 {
        let (a, b, va, vb) = row;
        va * i[a] + b.map_or(0.0, |b| vb * i[b])
    }

    /// FND-227: a delta gap at a free wire end lies in the homogeneous span, the
    /// next segment in does not. The vectors are the ones `build_hallen_rhs`
    /// builds for a straight 21-segment λ/2 wire, written out so the predicate is
    /// tested apart from the builder.
    #[test]
    fn only_a_gap_at_a_free_end_lies_in_the_homogeneous_span() {
        let (n, h, k) = (21usize, 5.0 / 21.0, 2.0 * std::f64::consts::PI / 10.0);
        let s: Vec<f64> = (0..n).map(|m| (m as f64 + 0.5) * h - 2.5).collect();
        let cos_vec: Vec<f64> = s.iter().map(|x| (k * x).cos()).collect();
        let sin_vec: Vec<f64> = s.iter().map(|x| (k * x).sin()).collect();
        let gap = |f: usize| -> Vec<Complex64> {
            s.iter()
                .map(|x| Complex64::new(0.0, -(k * (x - s[f]).abs()).sin()))
                .collect()
        };
        let in_span = |rhs: &[Complex64]| {
            merged_excitation_in_homogeneous_span(rhs, &cos_vec, &sin_vec, &[(0, n - 1)], &[])
        };
        for f in [0, n - 1] {
            assert!(in_span(&gap(f)), "a gap on end segment {f} must be caught");
        }
        for f in [1, n / 2, n - 2] {
            assert!(!in_span(&gap(f)), "a gap on segment {f} has a solution");
        }
        // Without the sin column the cos column alone cannot absorb it.
        let real = |v: &[f64]| {
            v.iter()
                .map(|&x| Complex64::new(x, 0.0))
                .collect::<Vec<_>>()
        };
        assert!(!HomogeneousSpan::new(vec![real(&cos_vec)]).absorbs(&gap(0)));
        assert!(HomogeneousSpan::new(vec![real(&cos_vec), real(&sin_vec)]).absorbs(&gap(0)));
        // Nothing to see is not this refusal's business.
        assert!(!in_span(&vec![Complex64::new(0.0, 0.0); n]));
        // The solve refuses it rather than answering with regularisation noise.
        let z = ZMatrix::new(n);
        let err = solve_hallen(&z, &gap(0), &cos_vec, &sin_vec, &[(0, n - 1)], &[]);
        assert!(matches!(err, Err(SolveError::ExcitationInHomogeneousSpan)));
    }

    /// FND-156: the row must vanish on a current that is zero at the PHYSICAL
    /// tip and linear in arc length, whatever the two segment lengths. The old
    /// `I[end] = 0` fails this for every current that is nonzero at the end
    /// segment's midpoint, which is every current that is zero at the tip.
    #[test]
    fn a_free_end_row_vanishes_on_a_current_that_is_zero_at_the_tip() {
        for (h_end, h_inner) in [(1.0, 1.0), (0.3, 0.7), (2.0, 0.5)] {
            // Arc length from the tip to each midpoint, scaled by an arbitrary slope.
            let i = [3.7 * h_end / 2.0, 3.7 * (h_end + h_inner / 2.0)];
            let row = free_end_row(0, Some((1, 1.0)), h_end, h_inner);
            assert!(
                row_value(row, &i).abs() < 1e-12,
                "h = ({h_end}, {h_inner}): row {row:?} leaves {} on a tip-zero current",
                row_value(row, &i)
            );
            let old: ConstraintRow = (0, None, 1.0, 0.0);
            assert!(
                row_value(old, &i).abs() > 0.1,
                "the old row must fail this, or the test cannot tell them apart"
            );
        }
    }

    #[test]
    fn equal_segments_give_the_one_and_a_half_minus_a_half_row() {
        assert_eq!(
            free_end_row(7, Some((6, 1.0)), 0.2, 0.2),
            (7, Some(6), 1.5, -0.5)
        );
    }

    /// A reversed neighbour flips the inner weight's sign and nothing else.
    #[test]
    fn a_relative_sign_flips_only_the_inner_weight() {
        let (a, b, va, vb) = free_end_row(3, Some((4, -1.0)), 0.3, 0.7);
        assert_eq!((a, b), (3, Some(4)));
        assert!(
            (va - 1.3).abs() < 1e-12 && (vb - 0.3).abs() < 1e-12,
            "{va} {vb}"
        );
    }

    /// A one-segment wire has no inner neighbour to extrapolate through.
    #[test]
    fn a_one_segment_end_falls_back_to_a_zero_current() {
        assert_eq!(free_end_row(2, None, 0.5, 0.5), (2, None, 1.0, 0.0));
    }

    /// FND-159: with segment lengths the free-end weights follow them. A merged
    /// chain's 0.8 m end segment beside 0.2 m neighbours extrapolates with
    /// t = 0.8, not the equal-length 0.5.
    #[test]
    fn constraint_rows_use_true_segment_lengths_when_given() {
        let lengths = [0.8, 0.2, 0.2, 0.2];
        let rows = hallen_constraint_rows(&[(0, 3)], &[], &lengths);
        assert_eq!(rows[0], (0, Some(1), 1.8, -0.8));
        assert_eq!(rows[1], (3, Some(2), 1.5, -0.5));
    }

    /// Rows only at ends that are not junctions, each extrapolating INWARD, and
    /// the junction rows after them unchanged.
    #[test]
    fn constraint_rows_extrapolate_inward_and_skip_junction_ends() {
        // Wire 0 = segs 0..=4, wire 1 = segs 5..=9 joined 4↔5, wire 2 = seg 10 alone.
        let rows = hallen_constraint_rows(&[(0, 4), (5, 9), (10, 10)], &[(4, 5, 1.0)], &[]);
        assert_eq!(
            rows,
            vec![
                (0, Some(1), 1.5, -0.5),
                (9, Some(8), 1.5, -0.5),
                (10, None, 1.0, 0.0),
                (10, None, 1.0, 0.0),
                (4, Some(5), 1.0, 1.0),
            ]
        );
    }

    fn c(re: f64, im: f64) -> Complex64 {
        Complex64::new(re, im)
    }

    /// Helper: build ZMatrix from a 2D vec of Complex64.
    fn z_from_2d(rows: Vec<Vec<Complex64>>) -> ZMatrix {
        let n = rows.len();
        let mut z = ZMatrix::new(n);
        for (i, row) in rows.iter().enumerate() {
            for (j, &val) in row.iter().enumerate() {
                z.set_test(i, j, val);
            }
        }
        z
    }

    /// 1×1 trivial: Z=[2+0j], V=[4+0j] → I=[2+0j]
    #[test]
    fn solve_1x1() {
        let z = z_from_2d(vec![vec![c(2.0, 0.0)]]);
        let v = vec![c(4.0, 0.0)];
        let i = solve(&z, &v).unwrap();
        assert!((i[0] - c(2.0, 0.0)).norm() < 1e-12);
    }

    /// 2×2 real: [[3,1],[1,2]]·[1,1]=[4,3]
    #[test]
    fn solve_2x2_real() {
        let z = z_from_2d(vec![
            vec![c(3.0, 0.0), c(1.0, 0.0)],
            vec![c(1.0, 0.0), c(2.0, 0.0)],
        ]);
        let v = vec![c(4.0, 0.0), c(3.0, 0.0)];
        let i = solve(&z, &v).unwrap();
        assert!((i[0] - c(1.0, 0.0)).norm() < 1e-12, "i[0]={}", i[0]);
        assert!((i[1] - c(1.0, 0.0)).norm() < 1e-12, "i[1]={}", i[1]);
    }

    /// 2×2 complex
    #[test]
    fn solve_2x2_complex() {
        // Z = [[1+j, 0],[0, 2+0j]], V=[1+j, 4] → I=[1, 2]
        let z = z_from_2d(vec![
            vec![c(1.0, 1.0), c(0.0, 0.0)],
            vec![c(0.0, 0.0), c(2.0, 0.0)],
        ]);
        let v = vec![c(1.0, 1.0), c(4.0, 0.0)];
        let i = solve(&z, &v).unwrap();
        assert!((i[0] - c(1.0, 0.0)).norm() < 1e-12, "i[0]={}", i[0]);
        assert!((i[1] - c(2.0, 0.0)).norm() < 1e-12, "i[1]={}", i[1]);
    }

    /// Singular matrix returns SolveError::Singular.
    #[test]
    fn singular_matrix_returns_error() {
        let z = z_from_2d(vec![
            vec![c(1.0, 0.0), c(2.0, 0.0)],
            vec![c(2.0, 0.0), c(4.0, 0.0)], // row 2 = 2 × row 1
        ]);
        let v = vec![c(1.0, 0.0), c(2.0, 0.0)];
        assert!(matches!(solve(&z, &v), Err(SolveError::Singular)));
    }

    /// Dimension mismatch.
    #[test]
    fn dimension_mismatch_returns_error() {
        let z = z_from_2d(vec![
            vec![c(1.0, 0.0), c(0.0, 0.0)],
            vec![c(0.0, 0.0), c(1.0, 0.0)],
        ]);
        let v = vec![c(1.0, 0.0)]; // wrong length
        assert!(matches!(
            solve(&z, &v),
            Err(SolveError::DimensionMismatch { z_n: 2, v_len: 1 })
        ));
    }

    /// Verify Z·I ≈ V for a 3×3 random-looking system.
    #[test]
    fn residual_3x3() {
        let z = z_from_2d(vec![
            vec![c(4.0, 1.0), c(1.0, 0.0), c(0.0, -1.0)],
            vec![c(1.0, 0.0), c(5.0, 2.0), c(1.0, 0.0)],
            vec![c(0.0, -1.0), c(1.0, 0.0), c(3.0, 1.0)],
        ]);
        let v = vec![c(2.0, 1.0), c(3.0, -1.0), c(1.0, 0.0)];
        let i = solve(&z, &v).unwrap();

        // Check residual: ||Z·I - V|| < tol
        for row in 0..3 {
            let mut zi: Complex64 = c(0.0, 0.0);
            for col in 0..3 {
                zi += z.get(row, col) * i[col];
            }
            let err = (zi - v[row]).norm();
            assert!(err < 1e-10, "row {row}: residual {err}");
        }
    }

    #[test]
    fn continuity_basis_identity_reconstructs_column_space_vector() {
        let n = 4;
        let mut z = ZMatrix::new(n);
        for i in 0..n {
            for j in 0..n {
                z.set_test(i, j, if i == j { c(1.0, 0.0) } else { c(0.0, 0.0) });
            }
        }

        let tr = ContinuityTransform::for_single_chain(n);
        let a = vec![c(1.0, 0.0), c(2.0, 0.0), c(3.0, 0.0)];
        let v = tr.segment_currents(&a);

        let i = solve_with_continuity_basis(&z, &v).unwrap();
        for k in 0..n {
            assert!((i[k] - v[k]).norm() < 1e-8, "k={k}, i={}, v={}", i[k], v[k]);
        }
    }

    #[test]
    fn sinusoidal_basis_identity_reconstructs_column_space_vector() {
        let n = 5;
        let mut z = ZMatrix::new(n);
        for i in 0..n {
            for j in 0..n {
                z.set_test(i, j, if i == j { c(1.0, 0.0) } else { c(0.0, 0.0) });
            }
        }

        let tr = SinusoidalTransform::for_single_chain(n);
        let a = vec![c(1.0, 0.0), c(0.5, 0.0), c(-0.25, 0.0), c(0.75, 0.0)];
        let v = tr.segment_currents(&a);

        let i = solve_with_sinusoidal_basis(&z, &v).unwrap();
        for k in 0..n {
            assert!((i[k] - v[k]).norm() < 1e-8, "k={k}, i={}, v={}", i[k], v[k]);
        }
    }

    #[test]
    fn hallen_dimension_mismatch_returns_error() {
        let z = z_from_2d(vec![
            vec![c(1.0, 0.0), c(0.0, 0.0)],
            vec![c(0.0, 0.0), c(1.0, 0.0)],
        ]);

        let rhs = vec![c(1.0, 0.0)];
        let cos_vec = vec![1.0, 1.0];
        assert!(matches!(
            solve_hallen(&z, &rhs, &cos_vec, &cos_vec, &[], &[]),
            Err(SolveError::HallenDimensionMismatch {
                z_n: 2,
                rhs_len: 1,
                cos_len: 2
            })
        ));
    }

    #[test]
    fn hallen_solution_changes_with_rhs() {
        let z = z_from_2d(vec![
            vec![c(2.0, 0.0), c(0.3, 0.0), c(0.1, 0.0)],
            vec![c(0.3, 0.0), c(2.0, 0.0), c(0.3, 0.0)],
            vec![c(0.1, 0.0), c(0.3, 0.0), c(2.0, 0.0)],
        ]);
        let cos_vec = vec![1.0, 0.9, 0.7];
        let sin_vec = vec![-0.3, 0.0, 0.3];

        let rhs_a = vec![c(0.0, 0.0), c(0.0, 0.0), c(0.0, 0.0)];
        let rhs_b = vec![c(0.0, -0.1), c(0.0, -0.2), c(0.0, -0.1)];

        let a = solve_hallen(&z, &rhs_a, &cos_vec, &sin_vec, &[], &[]).unwrap();
        let b = solve_hallen(&z, &rhs_b, &cos_vec, &sin_vec, &[], &[]).unwrap();

        let mut diff = 0.0;
        for i in 0..3 {
            diff += (a.currents[i] - b.currents[i]).norm();
        }
        assert!(
            diff > 1e-6,
            "hallén solution should respond to RHS, diff={diff}"
        );
    }

    // ── per-wire block-transform tests ───────────────────────────────────────

    /// Single wire chain: per-wire sinusoidal should give the same result as
    /// the original single-chain solve.
    #[test]
    fn sinusoidal_per_wire_single_chain_matches_original() {
        let n = 5usize;
        let mut z = ZMatrix::new(n);
        for i in 0..n {
            for j in 0..n {
                let diag = if i == j { c(10.0, 0.0) } else { c(0.3, 0.0) };
                z.set_test(i, j, diag);
            }
        }
        let v: Vec<Complex64> = (0..n).map(|i| c(i as f64 + 1.0, 0.0)).collect();
        let wire_ep = vec![(0usize, n - 1)];

        let result_single = solve_with_sinusoidal_basis(&z, &v).unwrap();
        let result_per = solve_with_sinusoidal_basis_per_wire(&z, &v, &wire_ep).unwrap();

        for k in 0..n {
            assert!(
                (result_single[k] - result_per[k]).norm() < 1e-10,
                "k={k}: single={} per_wire={}",
                result_single[k],
                result_per[k]
            );
        }
    }

    /// Single wire chain: per-wire continuity should give the same result as
    /// the original single-chain solve.
    #[test]
    fn continuity_per_wire_single_chain_matches_original() {
        let n = 4usize;
        let mut z = ZMatrix::new(n);
        for i in 0..n {
            for j in 0..n {
                let val = if i == j { c(8.0, 0.0) } else { c(0.5, 0.0) };
                z.set_test(i, j, val);
            }
        }
        let v: Vec<Complex64> = (0..n).map(|i| c(1.0 + i as f64, 0.5)).collect();
        let wire_ep = vec![(0usize, n - 1)];

        let result_single = solve_with_continuity_basis(&z, &v).unwrap();
        let result_per = solve_with_continuity_basis_per_wire(&z, &v, &wire_ep).unwrap();

        for k in 0..n {
            assert!(
                (result_single[k] - result_per[k]).norm() < 1e-10,
                "k={k}: single={} per_wire={}",
                result_single[k],
                result_per[k]
            );
        }
    }

    /// Two-wire block-diagonal: segments 0-2 form wire A, segments 3-5 form
    /// wire B.  Block-diagonal Z (no cross-wire coupling) so each wire is
    /// independent.  The per-wire result must match solving each wire alone.
    #[test]
    fn sinusoidal_per_wire_two_uncoupled_wires() {
        let na = 3usize;
        let nb = 3usize;
        let n = na + nb;

        let mut z_full = ZMatrix::new(n);
        for i in 0..n {
            for j in 0..n {
                let same_block = (i < na) == (j < na);
                let val = if i == j {
                    c(10.0, 0.0)
                } else if same_block {
                    c(0.5, 0.0)
                } else {
                    c(0.0, 0.0)
                };
                z_full.set_test(i, j, val);
            }
        }
        let v_full: Vec<Complex64> = (0..n).map(|i| c(i as f64 + 1.0, 0.0)).collect();
        let wire_ep = vec![(0usize, na - 1), (na, n - 1)];

        let result_full = solve_with_sinusoidal_basis_per_wire(&z_full, &v_full, &wire_ep).unwrap();

        // Solve wire A alone.
        let mut z_a = ZMatrix::new(na);
        for i in 0..na {
            for j in 0..na {
                z_a.set_test(i, j, z_full.get(i, j));
            }
        }
        let v_a: Vec<Complex64> = v_full[..na].to_vec();
        let result_a = solve_with_sinusoidal_basis(&z_a, &v_a).unwrap();

        // Solve wire B alone.
        let mut z_b = ZMatrix::new(nb);
        for i in 0..nb {
            for j in 0..nb {
                z_b.set_test(i, j, z_full.get(na + i, na + j));
            }
        }
        let v_b: Vec<Complex64> = v_full[na..].to_vec();
        let result_b = solve_with_sinusoidal_basis(&z_b, &v_b).unwrap();

        for k in 0..na {
            assert!(
                (result_full[k] - result_a[k]).norm() < 1e-8,
                "wire A k={k}: full={} alone={}",
                result_full[k],
                result_a[k]
            );
        }
        for k in 0..nb {
            assert!(
                (result_full[na + k] - result_b[k]).norm() < 1e-8,
                "wire B k={k}: full={} alone={}",
                result_full[na + k],
                result_b[k]
            );
        }
    }

    /// When a wire has only 1 segment (n_w < 2), per-wire functions fall back
    /// to plain `solve` rather than panicking or returning wrong results.
    #[test]
    fn sinusoidal_per_wire_fallback_on_1seg_wire() {
        let n = 3usize;
        let mut z = ZMatrix::new(n);
        for i in 0..n {
            z.set_test(i, i, c(5.0, 0.0));
        }
        let v = vec![c(1.0, 0.0), c(2.0, 0.0), c(3.0, 0.0)];
        // Wire B has only 1 segment → fallback to plain solve.
        let wire_ep = vec![(0usize, 1), (2, 2)];
        let result = solve_with_sinusoidal_basis_per_wire(&z, &v, &wire_ep).unwrap();
        assert_eq!(result.len(), n);
        // Check result matches plain solve (diagonal system → I[k] = V[k]/Z[k]).
        for k in 0..n {
            let expected = v[k] / c(5.0, 0.0);
            assert!(
                (result[k] - expected).norm() < 1e-10,
                "k={k}: got={} expected={}",
                result[k],
                expected
            );
        }
    }

    /// FND-504: each pulse-basis Hallén solver refuses a matrix tagged for the
    /// linear basis before it solves, with `BasisMismatch` naming both bases.
    mod basis_tag {
        use super::*;
        use crate::hallen_basis::HallenBasis;

        const N: usize = 4;

        /// A well-conditioned 4×4 matrix tagged `basis`.
        fn z(basis: HallenBasis) -> ZMatrix {
            let mut z = ZMatrix::new(N);
            for i in 0..N {
                z.set_test(i, i, Complex64::new(1.0, 0.1));
            }
            z.retagged(basis)
        }

        fn vectors() -> (Vec<Complex64>, Vec<f64>, Vec<f64>) {
            (
                vec![Complex64::new(1.0, 0.0); N],
                (0..N).map(|i| (i as f64).cos()).collect(),
                (0..N).map(|i| (i as f64).sin()).collect(),
            )
        }

        fn mismatch() -> SolveError {
            SolveError::BasisMismatch {
                matrix: HallenBasis::Linear,
                solver: HallenBasis::Pulse,
            }
        }

        #[test]
        fn solve_hallen_refuses_a_linear_matrix() {
            let (rhs, c, s) = vectors();
            assert!(solve_hallen(&z(HallenBasis::Pulse), &rhs, &c, &s, &[], &[]).is_ok());
            assert_eq!(
                solve_hallen(&z(HallenBasis::Linear), &rhs, &c, &s, &[], &[]).err(),
                Some(mismatch())
            );
        }

        #[test]
        fn solve_hallen_paths_refuses_a_linear_matrix() {
            let (rhs, c, s) = vectors();
            let path_of = vec![0usize; N];
            let ends: Vec<ConstraintRow> = Vec::new();
            let bends = BendLayout::default();
            assert!(solve_hallen_paths(
                &z(HallenBasis::Pulse),
                &rhs,
                &c,
                &s,
                &path_of,
                &ends,
                &bends
            )
            .is_ok());
            assert_eq!(
                solve_hallen_paths(
                    &z(HallenBasis::Linear),
                    &rhs,
                    &c,
                    &s,
                    &path_of,
                    &ends,
                    &bends
                )
                .err(),
                Some(mismatch())
            );
        }

        #[test]
        fn solve_hallen_planewave_refuses_a_linear_matrix() {
            let (rhs, c, s) = vectors();
            assert!(solve_hallen_planewave(&z(HallenBasis::Pulse), &rhs, &c, &s, &[]).is_ok());
            assert_eq!(
                solve_hallen_planewave(&z(HallenBasis::Linear), &rhs, &c, &s, &[]).err(),
                Some(mismatch())
            );
        }

        #[test]
        fn solve_hallen_sinusoidal_basis_refuses_a_linear_matrix() {
            let (rhs, c, s) = vectors();
            assert!(
                solve_hallen_sinusoidal_basis(&z(HallenBasis::Pulse), &rhs, &c, &s, &[], &[])
                    .is_ok()
            );
            assert_eq!(
                solve_hallen_sinusoidal_basis(&z(HallenBasis::Linear), &rhs, &c, &s, &[], &[])
                    .err(),
                Some(mismatch())
            );
        }

        #[test]
        fn the_mismatch_text_names_both_bases() {
            assert_eq!(
                mismatch().to_string(),
                "internal: a linear-basis Hallén matrix reached a pulse-basis solver (FND-504)"
            );
        }
    }
}
