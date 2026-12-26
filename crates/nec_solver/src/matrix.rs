// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Hallén A-matrix assembly.
//!
//! Implements Hallén's integral equation with pulse basis functions and
//! point matching.
//!
//! Matrix element A[m,n] = cos(α) · ∫_{seg_n} G(R_eff) dl
//!
//! where G(R) = exp(−jkR)/R is the free-space scalar Green's function,
//! R_eff = sqrt(|r_obs − r_src|² + a²) is the reduced kernel distance,
//! and cos(α) is the dot product of the observation and source unit
//! direction vectors.
//!
//! For the self element (m == n) singularity subtraction is applied:
//!   G(R_eff) = [G(R_eff) − 1/R_eff]  +  1/R_eff
//! The smooth part is integrated with 4-point GL; the singular 1/R_eff
//! part is handled analytically via 2·ln((L/2 + R_end)/a).
//!
//! Off-diagonal elements use 8-point GL with the reduced kernel.

use num_complex::Complex64;

use crate::geometry::{GroundModel, Segment};
use crate::hallen_basis::HallenBasis;

// ---------------------------------------------------------------------------
// Physical constants (SI)
// ---------------------------------------------------------------------------

use crate::constants::{C0, MU0};

// ---------------------------------------------------------------------------
// 4-point Gauss-Legendre quadrature nodes and weights on [-1, 1]
// ---------------------------------------------------------------------------

const GL_N4: [f64; 4] = [
    -0.861_136_311_594_053,
    -0.339_981_043_584_856,
    0.339_981_043_584_856,
    0.861_136_311_594_053,
];
const GL_W4: [f64; 4] = [
    0.347_854_845_137_454,
    0.652_145_154_862_546,
    0.652_145_154_862_546,
    0.347_854_845_137_454,
];

// 8-point Gauss-Legendre quadrature (better accuracy for off-diagonal)
pub(crate) const GL_N8: [f64; 8] = [
    -0.960_289_856_497_536,
    -0.796_666_477_413_627,
    -0.525_532_409_916_329,
    -0.183_434_642_495_650,
    0.183_434_642_495_650,
    0.525_532_409_916_329,
    0.796_666_477_413_627,
    0.960_289_856_497_536,
];
pub(crate) const GL_W8: [f64; 8] = [
    0.101_228_536_290_376,
    0.222_381_034_453_374,
    0.313_706_645_877_887,
    0.362_683_783_378_362,
    0.362_683_783_378_362,
    0.313_706_645_877_887,
    0.222_381_034_453_374,
    0.101_228_536_290_376,
];

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/// Dense N×N complex matrix (row-major).
///
/// Used to store the Hallén A-matrix whose elements are Green's function
/// integrals: A[m,n] = cos(α) · ∫_{seg_n} G(R_eff) dl.
pub struct ZMatrix {
    /// Dimension (number of segments).
    pub n: usize,
    data: Vec<Complex64>,
    /// The lengths of the segments the matrix was assembled from, or empty.
    ///
    /// Carried because the Hallén free-end rows extrapolate the current through
    /// the end segment's neighbour, and the weights depend on both lengths
    /// (FND-159): equal-length weights on a merged chain whose end segment is a
    /// one-segment `GW` four times its neighbour's length put the reactance 26 Ω
    /// off. Empty means equal lengths, the case for a matrix built by hand.
    seg_lengths: Vec<f64>,
    /// Which Hallén current expansion the entries were integrated for (FND-504).
    ///
    /// Every constructor and assembler sets [`HallenBasis::Pulse`]; read by the
    /// Hallén solvers and the residual, which refuse a matrix of another basis
    /// than their own. A Pocklington matrix ([`assemble_pocklington_matrix`]) and
    /// a hand-built test matrix carry `Pulse` too, a label on a thing it does not
    /// describe; harmless, because nothing reads the tag off a Pocklington matrix.
    basis: HallenBasis,
}

impl ZMatrix {
    /// Allocate an N×N zero matrix.
    pub fn new(n: usize) -> Self {
        Self {
            n,
            data: vec![Complex64::new(0.0, 0.0); n * n],
            seg_lengths: Vec::new(),
            basis: HallenBasis::Pulse,
        }
    }

    /// Construct an N×N matrix from a flat row-major `Vec`.
    ///
    /// Panics if `data.len() != n * n`.
    pub fn from_flat(n: usize, data: Vec<Complex64>) -> Self {
        assert_eq!(
            data.len(),
            n * n,
            "ZMatrix::from_flat: expected {n}×{n}={} elements, got {}",
            n * n,
            data.len()
        );
        Self {
            n,
            data,
            seg_lengths: Vec::new(),
            basis: HallenBasis::Pulse,
        }
    }

    /// Which Hallén current expansion the entries were integrated for (FND-504).
    pub fn basis(&self) -> HallenBasis {
        self.basis
    }

    /// This matrix with its basis tag replaced, entries untouched.
    ///
    /// Test apparatus: in this release it is the only way to hold a
    /// [`HallenBasis::Linear`] matrix, and it exists so the solvers' and the
    /// residual's basis checks can be seen to fail. The linear fill (FND-504's
    /// PR 5) replaces any production use; there is none.
    #[doc(hidden)]
    pub fn retagged(mut self, basis: HallenBasis) -> Self {
        self.basis = basis;
        self
    }

    /// A matrix integrated for the linear Hallén basis (FND-504): `data` row-major,
    /// `n × n`, one row per piece midpoint and one column per hat, built by
    /// `hallen_linear::LinearRoute`'s two routes and nothing else. Tagged
    /// [`HallenBasis::Linear`], so a pulse solver refuses it.
    pub(crate) fn linear_from_flat(segs: &[Segment], data: Vec<Complex64>) -> Self {
        let mut z = Self::from_flat(segs.len(), data);
        z.set_segments(segs);
        z.basis = HallenBasis::Linear;
        z
    }

    /// The segment lengths this matrix was assembled from (empty if unknown).
    pub fn seg_lengths(&self) -> &[f64] {
        &self.seg_lengths
    }

    /// Record the segments this matrix belongs to — for a matrix filled
    /// elsewhere (the GPU), so the solve sees the same lengths as a CPU fill.
    pub fn set_segments(&mut self, segs: &[Segment]) {
        self.seg_lengths = segs.iter().map(|s| s.length).collect();
    }

    /// Get element at (row, col).
    pub fn get(&self, row: usize, col: usize) -> Complex64 {
        self.data[row * self.n + col]
    }

    pub(crate) fn set(&mut self, row: usize, col: usize, val: Complex64) {
        self.data[row * self.n + col] = val;
    }

    /// Write an element — exposed for use by unit tests in sibling modules.
    #[cfg(test)]
    pub fn set_test(&mut self, row: usize, col: usize, val: Complex64) {
        self.set(row, col, val);
    }

    /// Add `loads[i]` to the diagonal element [i, i] for each segment.
    ///
    /// Used to apply series lumped or distributed impedance loads to the
    /// assembled MoM matrix. `loads` must have the same length as the matrix
    /// dimension (`n`).
    pub fn add_to_diagonal(&mut self, loads: &[Complex64]) {
        debug_assert_eq!(
            loads.len(),
            self.n,
            "loads length must equal matrix dimension"
        );
        for (i, &z) in loads.iter().enumerate() {
            let cur = self.data[i * self.n + i];
            self.data[i * self.n + i] = cur + z;
        }
    }

    /// Add `delta` to one matrix entry.
    pub fn add_to_entry(&mut self, row: usize, col: usize, delta: Complex64) {
        let idx = row * self.n + col;
        self.data[idx] += delta;
    }

    /// Replace one matrix row with explicit values.
    pub fn replace_row(&mut self, row: usize, values: &[Complex64]) {
        debug_assert_eq!(
            values.len(),
            self.n,
            "row length must equal matrix dimension"
        );
        for (col, &value) in values.iter().enumerate() {
            self.data[row * self.n + col] = value;
        }
    }
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Assemble the N×N Hallén A-matrix for `segs` at frequency `freq_hz` in free space.
///
/// Convenience wrapper around [`assemble_z_matrix_with_ground`] using
/// [`GroundModel::FreeSpace`].
pub fn assemble_z_matrix(segs: &[Segment], freq_hz: f64) -> ZMatrix {
    assemble_z_matrix_with_ground(segs, freq_hz, &GroundModel::FreeSpace)
}

/// Assemble the N×N Hallén A-matrix for `segs` at frequency `freq_hz`,
/// optionally including a ground-plane image contribution.
///
/// For reflective ground models each element A[i,j] gets an additional term
/// from the mirror image of segment j across z = 0:
///
/// ```text
/// A[i,j] = A_free[i,j] + Γ · A_free(segs[i], image(segs[j]))
/// ```
///
/// where `Γ = 1` for PEC and `Γ` is a simple complex Fresnel-style
/// reflection factor for [`GroundModel::SimpleFiniteGround`].
pub fn assemble_z_matrix_with_ground(
    segs: &[Segment],
    freq_hz: f64,
    ground: &GroundModel,
) -> ZMatrix {
    assemble_z_matrix_with_ground_from(segs, freq_hz, ground, FILL_PARALLEL_MIN_SEGS)
}

/// Below this many segments [`assemble_z_matrix_with_ground`] fills on one
/// thread; from it, the rows across the pool (FND-404). A pure scheduling choice:
/// every element is the same `elem` call either way. The same measured reason
/// and value as the normal matrix's threshold (`linear.rs`).
pub(crate) const FILL_PARALLEL_MIN_SEGS: usize = 128;

/// [`assemble_z_matrix_with_ground`], parallel from `par_min` segments (a test
/// forces either arm).
fn assemble_z_matrix_with_ground_from(
    segs: &[Segment],
    freq_hz: f64,
    ground: &GroundModel,
    par_min: usize,
) -> ZMatrix {
    use rayon::prelude::*;
    let n = segs.len();
    let mut z = ZMatrix::new(n);
    z.set_segments(segs);
    if n == 0 {
        return z;
    }

    let k = 2.0 * std::f64::consts::PI * freq_hz / C0;

    let entry = |i: usize, j: usize| {
        let direct = elem(&segs[i], &segs[j], k, i == j);
        let image_contrib = match ground {
            GroundModel::FreeSpace => Complex64::new(0.0, 0.0),
            GroundModel::PerfectConductor => {
                let img = image_segment(&segs[j]);
                // Image is always at a different location than the
                // observation segment, so never treat as self-element.
                elem(&segs[i], &img, k, false)
            }
            GroundModel::SimpleFiniteGround { eps_r, sigma } => {
                let img = image_segment(&segs[j]);
                let gamma = fresnel_reflection_scalar(freq_hz, *eps_r, *sigma);
                gamma * elem(&segs[i], &img, k, false)
            }
        };
        direct + image_contrib
    };
    // Row-major storage: chunk `i` of length `n` is row `i`.
    if n >= par_min {
        z.data.par_chunks_mut(n).enumerate().for_each(|(i, row)| {
            for (j, x) in row.iter_mut().enumerate() {
                *x = entry(i, j);
            }
        });
    } else {
        z.data.chunks_mut(n).enumerate().for_each(|(i, row)| {
            for (j, x) in row.iter_mut().enumerate() {
                *x = entry(i, j);
            }
        });
    }

    z
}

/// Assemble the N×N Pocklington impedance matrix for `segs` at `freq_hz`.
///
/// Z_ij = (j*omega*mu0/4pi) * cos(alpha) * [k^2 * ∫G dl + (gzp2 - gzp1)]
///
/// where gzp terms are source-endpoint derivatives of the scalar Green's
/// function after integration-by-parts treatment of the axial second
/// derivative term.
pub fn assemble_pocklington_matrix(segs: &[Segment], freq_hz: f64) -> ZMatrix {
    let n = segs.len();
    let mut z = ZMatrix::new(n);
    z.set_segments(segs);

    let omega = 2.0 * std::f64::consts::PI * freq_hz;
    let k = omega / C0;
    let pre = Complex64::new(0.0, omega * MU0 / (4.0 * std::f64::consts::PI));

    for i in 0..n {
        for j in 0..n {
            z.set(i, j, elem_pocklington(&segs[i], &segs[j], k, pre, i == j));
        }
    }

    z
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

/// Mirror a segment across the z = 0 ground plane, returning the **image current
/// element** for the method-of-images reflection term (PH9-CHK-006).
///
/// - Endpoints and midpoint have their z-coordinate negated (position mirror).
/// - The current direction is the image of `J = (Jx, Jy, Jz)`, namely
///   `(−Jx, −Jy, +Jz)`: the horizontal components reverse (opposite image) and the
///   vertical component keeps its sign (same-direction image). This is the standard
///   PEC image (Balanis Table 4-1) — a vertical element's image reinforces
///   (`cos α = +1`) and a horizontal element's image opposes (`cos α = −1`), which
///   is what makes a horizontal dipole's radiation resistance *drop* low over
///   ground. It matches the already-validated far-field image
///   ([`crate::farfield`]'s `pec_image_farfield`).
///
/// This corrects a prior sign inversion (`(Jx, Jy, −Jz)`) that gave every
/// near-ground feedpoint impedance the wrong-signed ground effect while the
/// (separately-correct) far-field path still validated — see
/// `docs/ph9-chk-006-sommerfeld-ground.md`.
pub(crate) fn image_segment(seg: &Segment) -> Segment {
    Segment {
        tag: seg.tag,
        tag_index: seg.tag_index,
        wire: seg.wire,
        abs_index: seg.abs_index,
        global_index: seg.global_index,
        start: [seg.start[0], seg.start[1], -seg.start[2]],
        end: [seg.end[0], seg.end[1], -seg.end[2]],
        midpoint: [seg.midpoint[0], seg.midpoint[1], -seg.midpoint[2]],
        direction: [-seg.direction[0], -seg.direction[1], seg.direction[2]],
        length: seg.length,
        radius: seg.radius,
        part: seg.part,
        cut_from: seg.cut_from,
        tapered: seg.tapered,
    }
}

/// Simple scalar reflection coefficient used by GN type 0 ground.
///
/// Uses the complex relative permittivity of
/// [`crate::sommerfeld::complex_permittivity`] (εr − j σ/(ω ε0), or εr − j|σ| for
/// a negative σ) and a normal-incidence Fresnel factor:
/// Γ = (sqrt(εr_complex) - 1) / (sqrt(εr_complex) + 1)
pub(crate) fn fresnel_reflection_scalar(freq_hz: f64, eps_r: f64, sigma: f64) -> Complex64 {
    let eps_c = crate::sommerfeld::complex_permittivity(freq_hz, eps_r, sigma);
    let sqrt_eps_c = eps_c.sqrt();
    (sqrt_eps_c - Complex64::new(1.0, 0.0)) / (sqrt_eps_c + Complex64::new(1.0, 0.0))
}

/// Compute the (obs, src) Hallén A-matrix element:
///   A = cos(α) · ∫_{src} G(R_eff) dl
///
/// For is_self: singularity subtraction + analytic log term.
/// For off-diagonal: 8-point GL with reduced kernel.
///
/// The reduced kernel takes the OBSERVER's radius (FND-362): row `i` is the
/// vector potential on segment `i`'s surface, one line per section, so every
/// source is evaluated at that segment's radius. With the source's radius, a thin
/// section's row summed its own segments at the thin radius and a thick
/// neighbour's at the thick one, the potential on no single line: across a radius
/// step the Hallén series diverged once segments were shorter than about 10 radii
/// of the thicker wire (3 / 6 / 3 mm, 29.9 MHz: X −2.8 to +9.8 ohm over 21 to 201
/// centre segments, where the MPIE settles), and with the observer's it settles
/// within 0.04 ohm of the MPIE's extrapolated value. One-radius decks are
/// unchanged. The self term is the same either way. The GPU copy
/// (`zmatrix_fill.wgsl`) and the corner term (`corner::f_n`) follow the same rule.
pub(crate) fn elem(obs: &Segment, src: &Segment, k: f64, is_self: bool) -> Complex64 {
    let cos_alpha = dot3(obs.direction, src.direction);
    let half = src.length * 0.5;
    let a = obs.radius;

    let int_k = if is_self {
        // Singularity subtraction: smooth (GL) + analytic (log) parts.
        let mut smooth = Complex64::new(0.0, 0.0);
        for m in 0..4 {
            let l = GL_N4[m] * half;
            let r_eff = (l * l + a * a).sqrt();
            let dynamic_part = green_k(r_eff, k) - 1.0 / r_eff;
            smooth += GL_W4[m] * dynamic_part;
        }
        smooth *= half;

        let r_end = (half * half + a * a).sqrt();
        let analytic = 2.0 * ((half + r_end) / a).ln();

        smooth + analytic
    } else {
        // Off-diagonal: 8-point GL with reduced kernel.
        let mut sum = Complex64::new(0.0, 0.0);
        for m in 0..8 {
            let r_src = mad3(src.midpoint, GL_N8[m] * half, src.direction);
            let rho = sub3(obs.midpoint, r_src);
            let r_sq = rho[0] * rho[0] + rho[1] * rho[1] + rho[2] * rho[2];
            let r_eff = (r_sq + a * a).sqrt();
            sum += GL_W8[m] * green_k(r_eff, k);
        }
        sum * half
    };

    int_k * cos_alpha
}

/// The Pocklington element. Its mutual branch takes the bare distance, with no
/// radius in it, so the Hallén element's observer-radius rule (FND-362, [`elem`])
/// has nothing to change here; the self term reads the one segment's radius.
fn elem_pocklington(
    obs: &Segment,
    src: &Segment,
    k: f64,
    pre: Complex64,
    is_self: bool,
) -> Complex64 {
    let cos_alpha = dot3(obs.direction, src.direction);
    let half = src.length * 0.5;
    let a = src.radius;

    let int_k = if is_self {
        let mut smooth = Complex64::new(0.0, 0.0);
        for m in 0..4 {
            let l = GL_N4[m] * half;
            let r_eff = (l * l + a * a).sqrt();
            let dynamic_part = green_k(r_eff, k) - 1.0 / r_eff;
            smooth += GL_W4[m] * dynamic_part;
        }
        smooth *= half;

        let r_end = (half * half + a * a).sqrt();
        let analytic = 2.0 * ((half + r_end) / a).ln();
        smooth + analytic
    } else {
        let mut sum = Complex64::new(0.0, 0.0);
        for m in 0..8 {
            let r_src = mad3(src.midpoint, GL_N8[m] * half, src.direction);
            let rho = sub3(obs.midpoint, r_src);
            let r = (rho[0] * rho[0] + rho[1] * rho[1] + rho[2] * rho[2]).sqrt();
            sum += GL_W8[m] * green_k(r, k);
        }
        sum * half
    };

    let r_plus = mad3(src.midpoint, half, src.direction);
    let r_minus = mad3(src.midpoint, -half, src.direction);
    let gzp = gzp2_minus_gzp1(obs.midpoint, r_plus, r_minus, src.direction, k);

    pre * cos_alpha * (k * k * int_k + gzp)
}

fn gzp2_minus_gzp1(
    p_obs: [f64; 3],
    r_plus: [f64; 3],
    r_minus: [f64; 3],
    t_src: [f64; 3],
    k: f64,
) -> Complex64 {
    let gzp = |r_end: [f64; 3]| -> Complex64 {
        let rho = sub3(r_end, p_obs);
        let r = (rho[0] * rho[0] + rho[1] * rho[1] + rho[2] * rho[2]).sqrt();
        if r < 1e-15 {
            return Complex64::new(0.0, 0.0);
        }
        let cos_src = dot3(rho, t_src) / r;
        let kprime =
            -(Complex64::new(0.0, k * r) + 1.0) * Complex64::new(0.0, -k * r).exp() / (r * r);
        kprime * cos_src
    };
    gzp(r_plus) - gzp(r_minus)
}

/// G(R) = exp(−jkR) / R — free-space scalar Green's function.
fn green_k(r: f64, k: f64) -> Complex64 {
    Complex64::new(0.0, -k * r).exp() / r
}

// --- 3-vector helpers -------------------------------------------------------

pub(crate) fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn mad3(base: [f64; 3], scale: f64, dir: [f64; 3]) -> [f64; 3] {
    [
        base[0] + scale * dir[0],
        base[1] + scale * dir[1],
        base[2] + scale * dir[2],
    ]
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::geometry::Segment;
    use proptest::prelude::*;

    /// The largest error of an n-point Gauss–Legendre table over the monomials it
    /// must integrate exactly, x^0 … x^(2n−1) on [−1, 1] (FND-507).
    pub(crate) fn gauss_legendre_moment_error(nodes: &[f64], weights: &[f64]) -> f64 {
        (0..2 * nodes.len() as i32)
            .map(|k| {
                let exact = if k % 2 == 0 {
                    2.0 / f64::from(k + 1)
                } else {
                    0.0
                };
                let sum: f64 = nodes.iter().zip(weights).map(|(x, w)| w * x.powi(k)).sum();
                (sum - exact).abs()
            })
            .fold(0.0, f64::max)
    }

    /// FND-507: the 4-point table read 0.861 136 311 594 953 for the outer node
    /// (exact 0.861 136 311 594 052 6) and 0.652 145 154 862 626 for the inner
    /// weight (exact 1/2 + √30/36 = 0.652 145 154 862 546 1): 2e-12 and 2e-13 off
    /// on x^6 and x^0. A table that is exact to f64 is within a few ulp.
    #[test]
    fn the_gauss_legendre_tables_integrate_their_monomials_exactly() {
        let e4 = gauss_legendre_moment_error(&GL_N4, &GL_W4);
        assert!(e4 < 4e-15, "GL4: {e4:e}");
        let e8 = gauss_legendre_moment_error(&GL_N8, &GL_W8);
        assert!(e8 < 4e-15, "GL8: {e8:e}");
    }

    fn make_seg(
        tag: u32,
        idx: u32,
        global: usize,
        midpoint: [f64; 3],
        direction: [f64; 3],
        length: f64,
        radius: f64,
    ) -> Segment {
        let half = length * 0.5;
        Segment {
            tag,
            tag_index: idx,
            wire: tag,
            abs_index: 0,
            global_index: global,
            start: mad3(midpoint, -half, direction),
            end: mad3(midpoint, half, direction),
            midpoint,
            direction,
            length,
            radius,
            part: crate::geometry::SegmentPart::Whole,
            cut_from: 0.0,
            tapered: false,
        }
    }

    const FREQ: f64 = 28.0e6; // Hz
    const SEG_LEN: f64 = 5.354 / 11.0; // ~0.487 m
    const RADIUS: f64 = 0.001;
    const DIR_Z: [f64; 3] = [0.0, 0.0, 1.0];

    /// FND-404: the parallel fill gives the serial fill's bits, in free space,
    /// over a perfect ground and over a finite one (the image term is where the
    /// two arms could differ). A slanted wire above ground, 30 segments, filled
    /// with each arm forced.
    #[test]
    fn parallel_fill_is_bit_identical_to_serial() {
        let dir = [0.6, 0.0, 0.8];
        let segs: Vec<Segment> = (0..30)
            .map(|m| {
                let t = (m as f64 + 0.5) * SEG_LEN - 15.0 * SEG_LEN;
                let mid = [dir[0] * t, 0.3 * t, 8.0 + dir[2] * t];
                make_seg(1, m as u32 + 1, m, mid, dir, SEG_LEN, RADIUS)
            })
            .collect();
        for ground in [
            GroundModel::FreeSpace,
            GroundModel::PerfectConductor,
            GroundModel::SimpleFiniteGround {
                eps_r: 13.0,
                sigma: 0.005,
            },
        ] {
            let serial = assemble_z_matrix_with_ground_from(&segs, FREQ, &ground, usize::MAX);
            let parallel = assemble_z_matrix_with_ground_from(&segs, FREQ, &ground, 0);
            let bad = serial
                .data
                .iter()
                .zip(&parallel.data)
                .filter(|(a, b)| {
                    a.re.to_bits() != b.re.to_bits() || a.im.to_bits() != b.im.to_bits()
                })
                .count();
            assert_eq!(bad, 0, "{ground:?}: {bad} elements differ between the arms");
        }
    }

    /// Self element: finite, positive real part (dominated by ln(L/a) ≈ 12).
    #[test]
    fn self_impedance_is_finite_and_positive_real() {
        let s = make_seg(1, 1, 0, [0.0, 0.0, 0.0], DIR_Z, SEG_LEN, RADIUS);
        let z = assemble_z_matrix(&[s], FREQ);
        let z11 = z.get(0, 0);
        assert!(z11.re.is_finite(), "A11.re not finite");
        assert!(z11.im.is_finite(), "A11.im not finite");
        assert!(z11.re > 0.0, "A11.re should be positive, got {}", z11.re);
    }

    /// A mirrored pair of identical segments has equal mutual elements, by
    /// geometry: the two segments have one length, one radius and one direction, so
    /// `A01 = A10` whatever the element confuses about which segment is the
    /// observer and which the source. This is NOT a reciprocity test: the
    /// point-matched pulse-basis Hallén matrix is not symmetric for an unequal pair
    /// (`A[i][j]` integrates over segment *j*), and a reciprocity claim belongs at
    /// the port, where it holds to the mesh (FND-353). What the element reads is
    /// pinned by `mutual_element_reads_the_source_segment_only`.
    #[test]
    fn mirror_image_pair_has_equal_mutual_elements() {
        let s0 = make_seg(1, 1, 0, [0.0, 0.0, -SEG_LEN * 0.5], DIR_Z, SEG_LEN, RADIUS);
        let s1 = make_seg(1, 2, 1, [0.0, 0.0, SEG_LEN * 0.5], DIR_Z, SEG_LEN, RADIUS);
        let z = assemble_z_matrix(&[s0, s1], FREQ);
        let z01 = z.get(0, 1);
        let z10 = z.get(1, 0);
        assert!(
            (z01.re - z10.re).abs() < 1e-6,
            "A01.re={:.8} ≠ A10.re={:.8}",
            z01.re,
            z10.re
        );
        assert!(
            (z01.im - z10.im).abs() < 1e-6,
            "A01.im={:.8} ≠ A10.im={:.8}",
            z01.im,
            z10.im
        );
    }

    proptest! {
        #[test]
        /// The same mirrored identical pair at random geometry: equal mutual
        /// elements by symmetry, not reciprocity (see
        /// `mirror_image_pair_has_equal_mutual_elements`, FND-353).
        fn mirror_image_pairs_have_equal_mutual_elements_at_random(
            freq_mhz in 10.0f64..60.0,
            seg_len in 0.05f64..2.0,
            radius in 1.0e-4f64..5.0e-3,
            gap in 0.01f64..3.0,
        ) {
            prop_assume!(radius < seg_len * 0.25);

            let midpoint_offset = (seg_len + gap) * 0.5;
            let s0 = make_seg(1, 1, 0, [0.0, 0.0, -midpoint_offset], DIR_Z, seg_len, radius);
            let s1 = make_seg(1, 2, 1, [0.0, 0.0, midpoint_offset], DIR_Z, seg_len, radius);
            let z = assemble_z_matrix(&[s0, s1], freq_mhz * 1.0e6);
            let z01 = z.get(0, 1);
            let z10 = z.get(1, 0);

            prop_assert!(
                (z01.re - z10.re).abs() < 1e-6,
                "A01.re={:.8} ≠ A10.re={:.8} for freq_mhz={freq_mhz:.3}, seg_len={seg_len:.6}, radius={radius:.6}, gap={gap:.6}",
                z01.re,
                z10.re
            );
            prop_assert!(
                (z01.im - z10.im).abs() < 1e-6,
                "A01.im={:.8} ≠ A10.im={:.8} for freq_mhz={freq_mhz:.3}, seg_len={seg_len:.6}, radius={radius:.6}, gap={gap:.6}",
                z01.im,
                z10.im
            );
        }
    }

    /// The Hallén element integrates over the SOURCE segment: `A[i][j]` reads the
    /// source's length and the observer's midpoint and direction, so an unequal pair
    /// is not symmetric and the observer's length is not an input (FND-353). Its
    /// RADIUS is the observer's (FND-362, which decides the open radius question
    /// FND-252 left): the source's radius is not an input to a mutual element.
    ///
    /// Run through `assemble_z_matrix`, not `elem`, so the fill's indexing is under
    /// test too. It pins this CPU copy only: `nec_accel::wgpu_device`'s
    /// `fill_zmatrix_wgpu` is a second copy of the element, held to this one on
    /// unequal radii by `gpu_zmatrix_parity.rs`.
    #[test]
    fn mutual_element_reads_the_source_segment_only() {
        let pair_at = |gap: f64, obs_len: f64, src_len: f64, obs_r: f64, src_r: f64| {
            let obs = make_seg(1, 1, 0, [0.0, 0.0, 0.0], DIR_Z, obs_len, obs_r);
            let src = make_seg(2, 1, 1, [gap, 0.0, 0.0], DIR_Z, src_len, src_r);
            assemble_z_matrix(&[obs, src], FREQ)
        };
        let pair = |obs_len: f64, src_len: f64| pair_at(0.9, obs_len, src_len, RADIUS, RADIUS);
        let base = pair(0.5, 0.3).get(0, 1);
        // The radius, side by side 9 mm apart, where it is visible: changing the
        // source's leaves the element bit-identical, changing the observer's
        // moves it.
        let near = |obs_r: f64, src_r: f64| pair_at(0.009, 0.5, 0.3, obs_r, src_r).get(0, 1);
        let (near_base, src_thick) = (near(RADIUS, RADIUS), near(RADIUS, 3.0 * RADIUS));
        assert_eq!(
            (near_base.re.to_bits(), near_base.im.to_bits()),
            (src_thick.re.to_bits(), src_thick.im.to_bits()),
            "A[0][1] changed with the source's radius: {near_base} vs {src_thick}"
        );
        let obs_thick = near(3.0 * RADIUS, RADIUS);
        assert!(
            (obs_thick - near_base).norm() > 1e-3 * near_base.norm(),
            "A[0][1] did not change with the observer's radius: {near_base} vs {obs_thick}"
        );
        // Changing the observer's length leaves the element bit-identical.
        let obs_moved = pair(0.2, 0.3).get(0, 1);
        assert_eq!(
            (base.re.to_bits(), base.im.to_bits()),
            (obs_moved.re.to_bits(), obs_moved.im.to_bits()),
            "A[0][1] changed with the observer's length: {base} vs {obs_moved}"
        );
        // Changing the source's length changes it.
        let src_moved = pair(0.5, 0.45).get(0, 1);
        assert!(
            (src_moved - base).norm() > 1e-3 * base.norm(),
            "A[0][1] did not change with the source's length: {base} vs {src_moved}"
        );
    }

    /// Far apart, `A[i][j]` is the source's length times one Green's function, so
    /// `abs(A01) / abs(A10) = l1 / l0` and the transposed pair reads the inverse:
    /// a fill that writes `z.set(j, i, ..)` flips the ratio from 5/3 to 3/5.
    ///
    /// Broadside at 100 m (two z-directed segments side by side), where the phase
    /// across a source is `k z^2 / 2R` ~ 2e-5, so 1e-3 is a tight bound on the right
    /// reading while the transposed one is 2.8 times away. Collinear segments would carry about 0.2 %
    /// from `sinc(k l / 2)` instead (FND-353).
    #[test]
    fn far_apart_mutual_elements_scale_with_the_source_length() {
        let (l0, l1) = (0.5, 0.3);
        let s0 = make_seg(1, 1, 0, [0.0, 0.0, 0.0], DIR_Z, l0, RADIUS);
        let s1 = make_seg(2, 1, 1, [100.0, 0.0, 0.0], DIR_Z, l1, RADIUS);
        let z = assemble_z_matrix(&[s0, s1], FREQ);
        // A[0][1]: observer 0, source 1 -> proportional to l1.
        let ratio = z.get(0, 1).norm() / z.get(1, 0).norm();
        let want = l1 / l0;
        assert!(
            (ratio / want - 1.0).abs() < 1e-3,
            "abs(A01)/abs(A10) = {ratio}, want l1/l0 = {want} (the transpose reads {})",
            1.0 / want
        );
    }

    /// Identical segments far apart should have the same self element.
    #[test]
    fn identical_segments_have_equal_self_impedance() {
        let s0 = make_seg(1, 1, 0, [0.0, 0.0, 0.0], DIR_Z, SEG_LEN, RADIUS);
        let s1 = make_seg(2, 1, 1, [100.0, 0.0, 0.0], DIR_Z, SEG_LEN, RADIUS);
        let z = assemble_z_matrix(&[s0, s1], FREQ);
        assert!(
            (z.get(0, 0).re - z.get(1, 1).re).abs() < 1e-6,
            "A00={} vs A11={}",
            z.get(0, 0),
            z.get(1, 1)
        );
    }

    /// Mutual element should decay with increasing separation.
    #[test]
    fn mutual_impedance_decays_with_distance() {
        let s0 = make_seg(1, 1, 0, [0.0, 0.0, 0.0], DIR_Z, SEG_LEN, RADIUS);
        let s_near = make_seg(2, 1, 1, [0.5, 0.0, 0.0], DIR_Z, SEG_LEN, RADIUS);
        let s_far = make_seg(3, 1, 2, [5.0, 0.0, 0.0], DIR_Z, SEG_LEN, RADIUS);
        let z = assemble_z_matrix(&[s0, s_near, s_far], FREQ);
        let near_mag = z.get(0, 1).norm();
        let far_mag = z.get(0, 2).norm();
        assert!(
            near_mag > far_mag,
            "|A01|={near_mag:.6} should be > |A02|={far_mag:.6}"
        );
    }

    /// Matrix dimensions must match segment count.
    #[test]
    fn matrix_dimensions_match_segment_count() {
        let segs: Vec<Segment> = (0..5)
            .map(|i| {
                make_seg(
                    1,
                    i + 1,
                    i as usize,
                    [0.0, 0.0, (i as f64) * SEG_LEN],
                    DIR_Z,
                    SEG_LEN,
                    RADIUS,
                )
            })
            .collect();
        let z = assemble_z_matrix(&segs, FREQ);
        assert_eq!(z.n, 5);
    }

    #[test]
    fn pocklington_elements_are_finite() {
        let s = make_seg(1, 1, 0, [0.0, 0.0, 0.0], DIR_Z, SEG_LEN, RADIUS);
        let z = assemble_pocklington_matrix(&[s], FREQ);
        let z11 = z.get(0, 0);
        assert!(z11.re.is_finite(), "Z11.re not finite");
        assert!(z11.im.is_finite(), "Z11.im not finite");
    }

    /// The Pocklington twin of `mirror_image_pair_has_equal_mutual_elements`: a
    /// mirrored identical pair, equal by geometry, not a reciprocity claim
    /// (FND-353). It gets the rename only: its element is not pinned by a
    /// source-only test here.
    #[test]
    fn pocklington_mirror_image_pair_has_equal_mutual_elements() {
        let s0 = make_seg(1, 1, 0, [0.0, 0.0, -SEG_LEN * 0.5], DIR_Z, SEG_LEN, RADIUS);
        let s1 = make_seg(1, 2, 1, [0.0, 0.0, SEG_LEN * 0.5], DIR_Z, SEG_LEN, RADIUS);
        let z = assemble_pocklington_matrix(&[s0, s1], FREQ);
        let z01 = z.get(0, 1);
        let z10 = z.get(1, 0);
        assert!(
            (z01.re - z10.re).abs() < 1e-6,
            "Z01.re={}, Z10.re={}",
            z01.re,
            z10.re
        );
        assert!(
            (z01.im - z10.im).abs() < 1e-6,
            "Z01.im={}, Z10.im={}",
            z01.im,
            z10.im
        );
    }

    #[test]
    fn pec_ground_changes_hallen_matrix_element() {
        let s = make_seg(1, 1, 0, [0.0, 0.0, 1.0], DIR_Z, SEG_LEN, RADIUS);
        let z_free =
            assemble_z_matrix_with_ground(std::slice::from_ref(&s), FREQ, &GroundModel::FreeSpace);
        let z_pec = assemble_z_matrix_with_ground(&[s], FREQ, &GroundModel::PerfectConductor);

        let delta = z_pec.get(0, 0) - z_free.get(0, 0);
        assert!(
            delta.norm() > 1e-8,
            "PEC image term should modify A11, delta={delta}"
        );
    }

    #[test]
    fn gn0_ground_changes_hallen_matrix_element() {
        let s = make_seg(1, 1, 0, [0.0, 0.0, 1.0], DIR_Z, SEG_LEN, RADIUS);
        let z_free =
            assemble_z_matrix_with_ground(std::slice::from_ref(&s), FREQ, &GroundModel::FreeSpace);
        let z_gn0 = assemble_z_matrix_with_ground(
            &[s],
            FREQ,
            &GroundModel::SimpleFiniteGround {
                eps_r: 13.0,
                sigma: 0.005,
            },
        );

        let delta = z_gn0.get(0, 0) - z_free.get(0, 0);
        assert!(
            delta.norm() > 1e-8,
            "GN0 finite-ground image term should modify A11, delta={delta}"
        );
    }

    #[test]
    fn image_segment_reflects_across_z0_plane() {
        let s = make_seg(3, 2, 7, [1.0, -2.0, 4.0], [0.0, 0.6, 0.8], SEG_LEN, RADIUS);
        let img = image_segment(&s);

        // Position mirrors across z = 0.
        assert_eq!(img.start[2], -s.start[2]);
        assert_eq!(img.end[2], -s.end[2]);
        assert_eq!(img.midpoint[2], -s.midpoint[2]);
        // PH9-CHK-006: the image current is (−Jx, −Jy, +Jz) — horizontal
        // components reverse, vertical keeps sign (standard PEC image, Balanis
        // Table 4-1). This matches the far-field `pec_image_farfield` and gives
        // the correct-signed near-ground impedance.
        assert_eq!(img.direction[0], -s.direction[0]);
        assert_eq!(img.direction[1], -s.direction[1]);
        assert_eq!(img.direction[2], s.direction[2]);
    }

    #[test]
    fn add_to_entry_updates_single_element() {
        let mut z = ZMatrix::new(2);
        let d = Complex64::new(3.0, -2.0);
        z.add_to_entry(1, 0, d);
        assert_eq!(z.get(1, 0), d);
        assert_eq!(z.get(0, 1), Complex64::new(0.0, 0.0));
    }
}
