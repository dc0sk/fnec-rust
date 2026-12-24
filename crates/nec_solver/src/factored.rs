// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! One factorisation of a square system, for every excitation of it (FND-504/505, PR 10a):
//! what every square Hallén system is solved by.
//!
//! The matrix is scaled and then factored as `P·A' = L·U`, with no regularisation. The normal
//! equations every Hallén solve once went through carry a Tikhonov term, which on a system
//! with short pieces on a thick wire moves the answer by ohms (FND-518). The pulse basis and
//! the sinusoidal solver come here through [`crate::linear::solve_augmented`].
//!
//! # Scaling
//!
//! First every column is divided by its 2-norm, then every row by its largest entry. The rows
//! are of several kinds and sizes; a large load makes one column larger than the rest by
//! orders, and without the first step the second reads every row by that one entry and the
//! pivots by the load (FND-519).
//!
//! # The same bits on any number of threads
//!
//! The pivot search is sequential and a tie goes to the row of lower index, the block size is a
//! constant, and each entry has its terms subtracted one by one in column order. Only rows
//! are shared out, and a row reads itself and finished pivot rows.

use crate::linear::SolveError;
use num_complex::Complex64;
use rayon::prelude::*;

/// Columns factored at a time, before the rows below take their products at once.
const BLOCK: usize = 48;

/// Entries of a row updated by a whole block before the next ones are: about 4 kB of the row
/// and of each pivot row, so that they stay in the first cache.
const STRIP: usize = 256;

/// Rows below which the elimination within a block runs on one thread, and rows a thread
/// takes at least. Scheduling only: neither enters a bit of the result.
const PANEL_PARALLEL_MIN_ROWS: usize = 256;
const PANEL_ROWS_PER_TASK: usize = 32;

/// The same for the rows below a block.
const TRAILING_PARALLEL_MIN_ROWS: usize = 64;
const TRAILING_ROWS_PER_TASK: usize = 8;

/// A pivot below this is no pivot, after the scaling: the matrix is singular.
const NO_PIVOT: f64 = 1e-30;

/// The factors of a square matrix. They take `16·S²` bytes, 400 MB at `S` = 5000, for as long
/// as the value lives.
pub(crate) struct FactoredSquare {
    size: usize,
    /// Row by row: `L` below the diagonal, its own being 1, and `U` from it on.
    lu: Vec<Complex64>,
    /// The row of the given matrix that each row of `lu` is.
    order: Vec<usize>,
    /// What each given row and each column was divided by.
    row_scale: Vec<f64>,
    col_scale: Vec<f64>,
    pivot_ratio: f64,
}

impl FactoredSquare {
    /// Factors `m`, given by rows, which are freed as they are read.
    pub(crate) fn new(m: Vec<Vec<Complex64>>) -> Result<Self, SolveError> {
        let size = m.len();
        if let Some(row) = m.iter().find(|r| r.len() != size) {
            return Err(SolveError::DimensionMismatch {
                z_n: size,
                v_len: row.len(),
            });
        }
        let mut squares = vec![0.0_f64; size];
        for row in &m {
            for (s, v) in squares.iter_mut().zip(row) {
                *s += v.norm_sqr();
            }
        }
        // A column too small or too large to square has its norm taken over its largest entry:
        // at 1e-200 MHz the sin(k·s) column is 1e-206 and not zero (FND-518).
        let norm = |c: usize, s: f64| {
            if s.is_normal() {
                return s.sqrt();
            }
            let sizes = m.iter().map(|row| row[c].norm());
            let top = sizes.clone().fold(0.0_f64, f64::max);
            if top == 0.0 && !s.is_nan() {
                return 0.0;
            }
            top * sizes.map(|v| (v / top).powi(2)).sum::<f64>().sqrt()
        };
        let col_scale: Vec<f64> = squares
            .iter()
            .enumerate()
            .map(|(c, &s)| norm(c, s))
            .collect();
        if col_scale.contains(&0.0) {
            return Err(SolveError::Singular);
        }
        let mut lu = Vec::with_capacity(size * size);
        let mut row_scale = Vec::with_capacity(size);
        for mut row in m {
            row.iter_mut().zip(&col_scale).for_each(|(v, s)| *v /= s);
            // A NaN stays, or a matrix that is not finite would read as a row of zeros.
            let largest =
                row.iter().map(|v| v.norm()).fold(
                    0.0_f64,
                    |t, v| {
                        if v > t || v.is_nan() {
                            v
                        } else {
                            t
                        }
                    },
                );
            if largest == 0.0 {
                return Err(SolveError::Singular);
            }
            lu.extend(row.iter().map(|v| v / largest));
            row_scale.push(largest);
        }
        let mut order: Vec<usize> = (0..size).collect();
        let [smallest, largest] = eliminate(&mut lu, size, &mut order)?;
        Ok(Self {
            size,
            lu,
            order,
            row_scale,
            col_scale,
            pivot_ratio: smallest / largest,
        })
    }

    /// The smallest pivot over the largest, the matrix scaled: it falls towards zero as the
    /// system nears a singular one, which the residual of an elimination does not show
    /// ([`crate::validate::pivot_ratio_caveat`]).
    pub(crate) fn pivot_ratio(&self) -> f64 {
        self.pivot_ratio
    }

    /// The solution for the right side `y`.
    pub(crate) fn solve(&self, y: &[Complex64]) -> Result<Vec<Complex64>, SolveError> {
        let n = self.size;
        if y.len() != n {
            return Err(SolveError::DimensionMismatch {
                z_n: n,
                v_len: y.len(),
            });
        }
        let mut x: Vec<Complex64> = self
            .order
            .iter()
            .map(|&r| y[r] / self.row_scale[r])
            .collect();
        for i in 0..n {
            let (done, rest) = x.split_at_mut(i);
            let row = &self.lu[i * n..i * n + i];
            row.iter().zip(done).for_each(|(l, v)| rest[0] -= l * *v);
        }
        for i in (0..n).rev() {
            let (rest, done) = x.split_at_mut(i + 1);
            let row = &self.lu[i * n + i..(i + 1) * n];
            row[1..]
                .iter()
                .zip(done)
                .for_each(|(u, v)| rest[i] -= u * *v);
            rest[i] /= row[0];
        }
        x.iter_mut().zip(&self.col_scale).for_each(|(v, s)| *v /= s);
        Ok(x)
    }
}

/// Factors the `n × n` matrix `a` in place with partial pivoting, whole rows exchanged and
/// `order` with them: the magnitudes of the smallest and the largest pivot.
fn eliminate(a: &mut [Complex64], n: usize, order: &mut [usize]) -> Result<[f64; 2], SolveError> {
    let mut pivots = [f64::INFINITY, 0.0_f64];
    for from in (0..n).step_by(BLOCK) {
        let to = (from + BLOCK).min(n);
        // The block's own columns, over every row below.
        for c in from..to {
            let mut pivot = c;
            let mut size = a[c * n + c].norm();
            for r in c + 1..n {
                let v = a[r * n + c].norm();
                // A NaN is taken and kept: it reaches the solution, whose reader refuses it.
                if v > size || (v.is_nan() && !size.is_nan()) {
                    (pivot, size) = (r, v);
                }
            }
            if size < NO_PIVOT {
                return Err(SolveError::Singular);
            }
            pivots = [pivots[0].min(size), pivots[1].max(size)];
            if pivot != c {
                let (above, below) = a.split_at_mut(pivot * n);
                above[c * n..(c + 1) * n].swap_with_slice(&mut below[..n]);
                order.swap(c, pivot);
            }
            let (above, below) = a.split_at_mut((c + 1) * n);
            let row = &above[c * n..];
            let step = |r: &mut [Complex64]| {
                let factor = r[c] / row[c];
                r[c] = factor;
                subtract(&mut r[c + 1..to], factor, &row[c + 1..to]);
            };
            if n - c > PANEL_PARALLEL_MIN_ROWS {
                below
                    .par_chunks_mut(n)
                    .with_min_len(PANEL_ROWS_PER_TASK)
                    .for_each(step);
            } else {
                below.chunks_mut(n).for_each(step);
            }
        }
        // The block's rows, right of it.
        for c in from..to {
            let (above, below) = a.split_at_mut((c + 1) * n);
            let row = &above[c * n..];
            for r in below.chunks_mut(n).take(to - c - 1) {
                let factor = r[c];
                subtract(&mut r[to..], factor, &row[to..]);
            }
        }
        // The rows below, right of it: every pivot row of the block, in order.
        let (above, below) = a.split_at_mut(to * n);
        let rows = &above[from * n..];
        let step = |r: &mut [Complex64]| {
            let (factors, right) = r.split_at_mut(to);
            for (s, strip) in right.chunks_mut(STRIP).enumerate() {
                let at = to + s * STRIP;
                for (factor, row) in factors[from..].iter().zip(rows.chunks(n)) {
                    subtract(strip, *factor, &row[at..at + strip.len()]);
                }
            }
        };
        if n - to > TRAILING_PARALLEL_MIN_ROWS {
            below
                .par_chunks_mut(n)
                .with_min_len(TRAILING_ROWS_PER_TASK)
                .for_each(step);
        } else {
            below.chunks_mut(n).for_each(step);
        }
    }
    Ok(pivots)
}

/// `row -= factor · pivot`, entry by entry.
fn subtract(row: &mut [Complex64], factor: Complex64, pivot: &[Complex64]) {
    row.iter_mut()
        .zip(pivot)
        .for_each(|(x, p)| *x -= factor * p);
}

#[cfg(test)]
#[path = "factored_tests.rs"]
mod tests;
