// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The mean of the thin-wire kernel round the wire's surface (FND-524).
//!
//! The reduced kernel puts the current on the axis and the observer one radius away,
//! `R² = d² + a²`. It has no limit in the mesh: on a 6 mm dipole the conductance passed
//! the true value at ten radii a piece and was 1.3 % off at two, and still falling. The
//! current runs on the surface, and the mean over it of two points `φ` apart is
//!
//! ```text
//! K(d) = (1/π) ∫₀^π G(√(d² + 4a² sin²(φ/2))) dφ
//! ```
//!
//! which is the exact kernel of a tube for two points on one axis, and a function of the
//! distance alone, so that nothing changes kind at a bend, a junction or an image. An
//! integral of `G` over a source piece is one of these at every `φ`, with
//! `b² = p² + 4a² sin²(φ/2)` for `p² + a²`, `p` the observer's distance from the piece's
//! line. This module holds the average over `φ`; [`crate::hat_elem`] and
//! [`crate::corner::hat_f_n`] hold the integrals.

use num_complex::Complex64;

use crate::matrix::{GL_N8, GL_W8};

/// Relative error the number of angles is chosen for, in the static part of the kernel. The
/// phase adds about `(k·a·a/2d)²` where one angle is left (`d > 340a`): 2e-9 on 5 cm wire at
/// 30 MHz. Fine beside coarse pieces at a node cost more, in the integral along the section
/// and not here: 1e-9 with source pieces of one radius, 3e-6 with 0.03 radii beside 250.
const TOL: f64 = 1e-10;

/// Width in `t` of an 8-point panel of the near rule. The integrand's branch points lie at
/// `Im t = π/2`, 4.8 panel half-widths away: an error of about `10⁻¹⁶`. At twice the width
/// it is 8e-11 of a term near 1, which is 1e-8 of a piece 0.003 radii long, whose
/// logarithms cancel to 0.007.
const PANEL: f64 = 0.65;

/// A length under this share of the radius is read as zero: the rounding of an observer
/// that is on the piece's line or at its end.
pub(crate) const ZERO: f64 = 1e-12;

/// `(1/π) ∫₀^π f(b(φ)) dφ` with `b² = p² + 4a² sin²(φ/2)`.
///
/// `d` is the least distance from the observer's axis point to the source, `p` included.
/// `f` is analytic in `φ` up to where `4a² sin²(φ/2) = −d²`, that is for
/// `|Im φ| < y = 2 asinh(d/2a)`.
///
/// - `d ≥ a`: the midpoint rule, whose error on a periodic function is `e^(−2ny)`: 12
///   angles at one radius, two at twenty and one, `b² = p² + 2a²`, from 340 on.
/// - nearer: `φ = s·sinh t` with 8-point panels in `t`, which resolves `s` however small.
///   `s` must be the nearest branch point, in radii; `f` must have none on the real axis.
pub(crate) fn mean<const N: usize>(
    a: f64,
    p2: f64,
    d: f64,
    s: f64,
    f: impl Fn(f64) -> [Complex64; N],
) -> [Complex64; N] {
    let mut out = [Complex64::new(0.0, 0.0); N];
    let mut add = |phi: f64, w: f64| {
        let c = 2.0 * a * (0.5 * phi).sin();
        for (o, v) in out.iter_mut().zip(f((p2 + c * c).sqrt())) {
            *o += w * v;
        }
    };
    const PI: f64 = std::f64::consts::PI;
    if d >= a {
        let y = 2.0 * (0.5 * d / a).asinh();
        let n = (-TOL.ln() / (2.0 * y)).ceil().max(1.0) as usize;
        for j in 0..n {
            add((j as f64 + 0.5) * PI / n as f64, 1.0 / n as f64);
        }
    } else {
        let s = s.clamp(ZERO, 1.0);
        let t_end = (PI / s).asinh();
        let panels = (t_end / PANEL).ceil();
        let hw = 0.5 * t_end / panels;
        for q in 0..panels as usize {
            let mid = (2 * q + 1) as f64 * hw;
            for m in 0..8 {
                let t = mid + hw * GL_N8[m];
                add(s * t.sinh(), GL_W8[m] * hw * s * t.cosh() / PI);
            }
        }
    }
    out
}

/// The mean of `ln b` over the same angles, in closed form: `ln a` on the axis.
pub(crate) fn mean_ln(a: f64, p2: f64) -> f64 {
    let a2 = a * a;
    0.5 * (0.5 * (p2 + 2.0 * a2 + (p2 * (p2 + 4.0 * a2)).sqrt())).ln()
}

/// The kernel's mean by another road, for the tests' own quadratures: the static part
/// through the arithmetic-geometric mean, the smooth rest by the midpoint rule.
#[cfg(test)]
pub(crate) mod reference {
    use super::Complex64;

    /// `(1/π)∫₀^π R⁻¹ dφ` and `(1/π)∫₀^π R⁻³ dφ`, `R² = d² + 4a² sin²(φ/2)`: complete
    /// elliptic integrals of the first and the second kind.
    fn statics(d: f64, a: f64) -> (f64, f64) {
        let q = d.hypot(2.0 * a);
        // K = π/(2·agm(1, k′)), E = K·(1 − Σ 2ⁿ⁻¹ cₙ²), k′ = d/q.
        let (mut x, mut y, mut sum, mut pow) = (1.0, d / q, 0.5 * (1.0 - (d / q).powi(2)), 1.0);
        while (x - y).abs() > 1e-15 * x {
            let c = 0.5 * (x - y);
            (x, y) = (0.5 * (x + y), (x * y).sqrt());
            sum += pow * c * c;
            pow *= 2.0;
        }
        (1.0 / (q * x), (1.0 - sum) / (x * q * d * d))
    }

    /// The angles' mean of `f(R)`, `f` smooth but for `|R|`.
    fn rest(d: f64, a: f64, f: impl Fn(f64) -> Complex64) -> Complex64 {
        let n = match d / a {
            x if x < 1.0 => 64,
            x if x < 10.0 => 16,
            _ => 4,
        };
        let at = |j: usize| (j as f64 + 0.5) * std::f64::consts::FRAC_PI_2 / n as f64;
        (0..n)
            .map(|j| f(d.hypot(2.0 * a * at(j).sin())))
            .sum::<Complex64>()
            / n as f64
    }

    /// `K(d)`: the mean of `exp(−jkR)/R`.
    pub(crate) fn green(d: f64, a: f64, k: f64) -> Complex64 {
        statics(d, a).0
            + rest(d, a, |r| {
                let x = 0.5 * k * r;
                // exp(−2jx) − 1 = −2j sin x·exp(−jx).
                Complex64::from_polar(1.0, -x) * Complex64::new(0.0, -2.0 * x.sin() / r)
            })
    }

    /// `K′(d)/d`: the mean of `G′(R)/R = −(1 + jkR)exp(−jkR)/R³`.
    pub(crate) fn slope(d: f64, a: f64, k: f64) -> Complex64 {
        let (one, three) = statics(d, a);
        let half_k2 = 0.5 * k * k;
        -three
            - half_k2 * one
            - rest(d, a, |r| {
                let x = k * r;
                let part = if x < 1e-2 {
                    // (1 + jx)e^(−jx) − 1 − x²/2 = Σ_{n≥3} (1 − n)(−jx)ⁿ/n!.
                    let y = Complex64::new(0.0, -x);
                    y * y * y * (-1.0 / 3.0 - y * (0.125 + y * (1.0 / 30.0 + y / 144.0)))
                } else {
                    Complex64::new(1.0, x) * Complex64::from_polar(1.0, -x) - 1.0 - 0.5 * x * x
                };
                part / (r * r * r)
            })
    }

    /// `∫ g(l) dl` over `[lo, hi]` for a `g` that peaks, or grows as a logarithm, at
    /// `foot`, given `l` and `|l − foot|` (which `l` rounds away): cut there, `l − foot = ±b·sinh(τ)` and `τ` itself as a fifth power.
    pub(crate) fn from_the_foot(
        rule: &[(f64, f64)],
        (lo, hi): (f64, f64),
        foot: f64,
        b: f64,
        mut g: impl FnMut(f64, f64) -> Complex64,
    ) -> Complex64 {
        let mut total = Complex64::new(0.0, 0.0);
        for (from, to, side) in [(foot.max(lo), hi, 1.0), (lo, foot.min(hi), -1.0)] {
            if to <= from {
                continue;
            }
            let (near, far) = if side > 0.0 {
                (from - foot, to - foot)
            } else {
                (foot - to, foot - from)
            };
            let [y0, y1] = [near, far].map(|u| (u / b).asinh().powf(0.2));
            for &(x, w) in rule {
                let y = 0.5 * (y0 + y1) + 0.5 * (y1 - y0) * x;
                let t = y.powi(5);
                let dl = b * t.cosh() * 5.0 * y.powi(4) * 0.5 * (y1 - y0);
                let u = b * t.sinh();
                total += w * dl * g(foot + side * u, u);
            }
        }
        total
    }
}

#[cfg(test)]
mod tests {
    //! Against `scripts/tube-kernel-anchors.py`: the kernel through a complete elliptic
    //! integral and QUADPACK, on a 6 mm wire at 29.9 MHz.

    use super::*;
    use crate::corner::{hat_f_n, weighted};
    use crate::geometry::{Segment, SegmentPart};
    use crate::hat_elem::{hat_elem, Observer};

    const A: f64 = 6e-3;
    const W: [f64; 3] = [0.2, 1.0, 0.9];

    fn k() -> f64 {
        2.0 * std::f64::consts::PI * 29.9e6 / crate::constants::C0
    }

    /// A piece along z about the origin, `length` radii long.
    fn piece(length: f64) -> Segment {
        let h = 0.5 * length * A;
        Segment {
            tag: 1,
            tag_index: 1,
            wire: 1,
            abs_index: 0,
            global_index: 0,
            start: [0.0, 0.0, -h],
            end: [0.0, 0.0, h],
            midpoint: [0.0; 3],
            direction: [0.0, 0.0, 1.0],
            length: 2.0 * h,
            radius: A,
            part: SegmentPart::Whole,
            cut_from: 0.0,
            tapered: false,
        }
    }

    /// (piece / a, foot / a, p / a, re, im)
    const ELEMENT: [(f64, f64, f64, f64, f64); 48] = [
        (0.003, 0.0, 0.0, 7.198565264845e-03, -8.741833183695e-06),
        (0.003, 0.0015, 0.0, 6.703770637952e-03, -8.741833183663e-06),
        (0.003, 0.4015, 0.0, 2.200137751631e-03, -8.741829867061e-06),
        (0.003, 0.00105, 0.3, 2.420535160776e-03, -8.741831329904e-06),
        (0.003, 0.0, 0.01, 4.944679020764e-03, -8.741833181636e-06),
        (0.003, 0.0015, 0.01, 4.939016940196e-03, -8.741833181603e-06),
        (
            0.003,
            0.0019500000000000001,
            2.0,
            9.702134200383e-04,
            -8.741750793720e-06,
        ),
        (0.003, 30.0015, 5.0, 7.586008725870e-05, -8.722791342960e-06),
        (0.3, 0.0, 0.0, 3.789422349692e-01, -8.741833051652e-04),
        (0.3, 0.15, 0.0, 3.292824634398e-01, -8.741832727739e-04),
        (0.3, 0.55, 0.0, 1.998839717603e-01, -8.741827332514e-04),
        (
            0.3,
            0.10499999999999998,
            0.3,
            2.374418419752e-01,
            -8.741831068458e-04,
        ),
        (0.3, 0.0, 0.01, 3.694591039183e-01, -8.741833049592e-04),
        (0.3, 0.15, 0.01, 3.248058909449e-01, -8.741832725679e-04),
        (0.3, 0.195, 2.0, 9.670919835688e-02, -8.741750059911e-04),
        (0.3, 30.15, 5.0, 7.554804068693e-03, -8.722635195791e-04),
        (2.1, 0.0, 0.0, 1.631774825402e+00, -6.119278699050e-03),
        (2.1, 1.05, 0.0, 1.274524958438e+00, -6.119267588860e-03),
        (
            2.1,
            1.4500000000000002,
            0.0,
            9.633359247644e-01,
            -6.119254993836e-03,
        ),
        (2.1, 0.735, 0.3, 1.292462257686e+00, -6.119272962457e-03),
        (2.1, 0.0, 0.01, 1.621870314476e+00, -6.119278697608e-03),
        (2.1, 1.05, 0.01, 1.270022599723e+00, -6.119267587418e-03),
        (
            2.1,
            1.3650000000000002,
            2.0,
            5.999564493950e-01,
            -6.119200383527e-03,
        ),
        (2.1, 31.05, 5.0, 5.160853106769e-02, -6.105168861531e-03),
        (20.0, 0.0, 0.0, 5.206480553909e+00, -5.827497525418e-02),
        (20.0, 10.0, 0.0, 3.232872665581e+00, -5.826537953033e-02),
        (20.0, 10.4, 0.0, 2.790601306913e+00, -5.826442460847e-02),
        (
            20.0,
            6.999999999999999,
            0.3,
            4.515816847880e+00,
            -5.827112895895e-02,
        ),
        (20.0, 0.0, 0.01, 5.196490931993e+00, -5.827497524045e-02),
        (20.0, 10.0, 0.01, 3.228371676195e+00, -5.826537951660e-02),
        (20.0, 13.0, 2.0, 1.618011429679e+00, -5.825659794350e-02),
        (20.0, 40.0, 5.0, 4.015548176978e-01, -5.806861582393e-02),
        (160.0, 0.0, 0.0, 9.233063450224e+00, -4.642328750564e-01),
        (160.0, 80.0, 0.0, 5.054861592693e+00, -4.593742234719e-01),
        (160.0, 80.4, 0.0, 4.598394552538e+00, -4.593151589970e-01),
        (
            160.0,
            55.99999999999999,
            0.3,
            8.293544989025e+00,
            -4.622890741447e-01,
        ),
        (160.0, 0.0, 0.01, 9.223064775800e+00, -4.642328749469e-01),
        (160.0, 80.0, 0.01, 5.050361468862e+00, -4.593742233630e-01),
        (160.0, 104.0, 2.0, 1.657951582464e+00, -4.552233744968e-01),
        (160.0, 110.0, 5.0, 1.477267620149e+00, -4.539738507319e-01),
        (1000.0, 0.0, 0.0, 1.290544847447e+01, -2.909071872548e-01),
        (1000.0, 500.0, 0.0, 6.741228823229e+00, -2.897127916222e-01),
        (1000.0, 500.4, 0.0, 6.284202994404e+00, -2.897104703252e-01),
        (
            1000.0,
            349.99999999999994,
            0.3,
            1.172682574100e+01,
            -2.904297405451e-01,
        ),
        (1000.0, 0.0, 0.01, 1.289544872194e+01, -2.909071872541e-01),
        (1000.0, 500.0, 0.01, 6.736728819141e+00, -2.897127916215e-01),
        (1000.0, 650.0, 2.0, 1.708277327572e+00, -2.886901093385e-01),
        (1000.0, 530.0, 5.0, 3.063661842658e+00, -2.895324920666e-01),
    ];

    /// (piece / a, bend in rad, distance along the section / a, re, im)
    const CORNER: [(f64, f64, f64, f64, f64); 27] = [
        (0.3, 0.1, 0.2, -1.287533628644e-01, 8.719291938149e-10),
        (0.3, 0.1, 1.5, -5.631605923763e-03, 8.719259156076e-10),
        (0.3, 0.1, 40.0, -7.662417434915e-07, 8.699416387079e-10),
        (0.3, 1.0, 0.2, -1.146986898729e+01, 6.194520011866e-08),
        (0.3, 1.0, 1.5, -4.390393341405e-01, 6.194498520910e-08),
        (0.3, 1.0, 40.0, -5.475449132862e-05, 6.180454634940e-08),
        (0.3, 2.5, 0.2, -3.145571002217e+01, 3.133410602409e-08),
        (0.3, 2.5, 1.5, -3.135702891611e-01, 3.133402415693e-08),
        (0.3, 2.5, 40.0, -2.818167149095e-05, 3.126377874968e-08),
        (2.1, 0.1, 0.2, -6.997801860241e-01, 4.272440461669e-08),
        (2.1, 0.1, 1.5, -1.009312391408e-01, 4.272408110306e-08),
        (2.1, 0.1, 40.0, -3.483125865430e-05, 4.262203628126e-08),
        (2.1, 1.0, 0.2, -5.939364030206e+01, 3.035306676358e-06),
        (2.1, 1.0, 1.5, -9.414256924000e+00, 3.035289862167e-06),
        (2.1, 1.0, 40.0, -2.571866942436e-03, 3.028222595370e-06),
        (2.1, 2.5, 0.2, -9.574243333088e+01, 1.535368297085e-06),
        (2.1, 2.5, 1.5, -2.953261458739e+01, 1.535368998586e-06),
        (2.1, 2.5, 40.0, -1.470593598661e-03, 1.532066329708e-06),
        (20.0, 0.1, 0.2, -1.222169292477e+00, 3.874369535074e-06),
        (20.0, 0.1, 1.5, -3.602642745557e-01, 3.874193310596e-06),
        (20.0, 0.1, 40.0, -1.704217580870e-03, 3.860598753937e-06),
        (20.0, 1.0, 0.2, -9.860557073576e+01, 2.752509056137e-04),
        (20.0, 1.0, 1.5, -3.302385638413e+01, 2.752437141613e-04),
        (20.0, 1.0, 40.0, -1.521019801080e-01, 2.744353076547e-04),
        (20.0, 2.5, 0.2, -1.184041792823e+02, 1.392329944125e-04),
        (20.0, 2.5, 1.5, -8.097898453061e+01, 1.392373083326e-04),
        (20.0, 2.5, 40.0, -2.607037320603e-01, 1.390635159635e-04),
    ];

    #[test]
    fn the_element_is_the_tube_kernels_integral() {
        for (length, foot, p, re, im) in ELEMENT {
            // The longest piece at a tenth of the frequency, as the script takes it.
            let k = if length > 500.0 { k() / 10.0 } else { k() };
            let obs = Observer {
                point: [p * A, 0.0, foot * A],
                dir: [0.0, 0.0, 1.0],
                radius: A,
            };
            let got = hat_elem(&obs, &piece(length), k, W);
            let want = Complex64::new(re, im);
            let err = (got - want).norm() / want.norm();
            assert!(
                err < 1e-9,
                "{length} {foot} {p}: {got} for {want}, {err:.1e}"
            );
        }
    }

    #[test]
    fn the_corner_term_is_the_tube_kernels_integral() {
        for (length, bend, t, re, im) in CORNER {
            let tan = [bend.sin(), 0.0, bend.cos()];
            let r = [t * A * tan[0], 0.0, 0.5 * length * A + t * A * tan[2]];
            let got = weighted(&hat_f_n(r, tan, &piece(length), k(), A), W);
            let want = Complex64::new(re, im);
            let err = (got - want).norm() / want.norm();
            assert!(
                err < 1e-8,
                "{length} {bend} {t}: {got} for {want}, {err:.1e}"
            );
        }
    }
}
