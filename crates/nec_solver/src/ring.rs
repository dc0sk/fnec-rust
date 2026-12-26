// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The mean of the thin-wire kernel round the wire's surface (FND-524), and beside it
//! (FND-547).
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
//! which is the exact kernel of a tube for two points on one axis. An integral of `G` over
//! a source piece is one of these at every `φ`, with `b² = p² + 4a² sin²(φ/2)` for
//! `p² + a²`, `p` the observer's distance from the piece's line.
//!
//! For an observer on ANOTHER wire that is wrong: uniform currents round two tubes act on
//! each other as their axes do, `ln p`, where this gives `ln p + a²/p²`. No function of the
//! distance alone is right for both. So the ring shrinks as the observer leaves the piece's
//! line ([`Ring::beside`]): whole on it, nothing from two radii on, and between them of the
//! size that gives the exact mean over both tubes.
//!
//! The kernel then belongs to the source's line, and the lines that meet at a bend have
//! two. The divergence of the vector potential, which the transverse term takes for the
//! charge's potential, is that only where the end terms `I·K` of the pieces at a node
//! cancel. [`crate::corner::run_end_terms`] takes out what is left; without it the current
//! dips beside every bend and a branch is several percent off.
//!
//! This module holds the average over `φ`; [`crate::hat_elem`] and
//! [`crate::corner::hat_f_n`] hold the integrals.

use num_complex::Complex64;

use crate::matrix::{GL_N8, GL_W8};

/// Relative error the number of angles is chosen for, in the static part of the kernel. The
/// phase adds about `(k·a·a/2d)²` where one angle is left (`d > 340a`): 2e-9 on 5 cm wire at
/// 30 MHz. Fine beside coarse pieces at a node cost more, in the integral along the section
/// and not here: 1e-9 with source pieces of one radius, 3e-6 with 0.03 radii beside 250.
const TOL: f64 = 1e-12;

/// Width in `t` of an 8-point panel of the near rule. The integrand's branch points lie at
/// `Im t = π/2`, 4.8 panel half-widths away: an error of about `10⁻¹⁶`. At twice the width
/// it is 8e-11 of a term near 1, which is 1e-8 of a piece 0.003 radii long, whose
/// logarithms cancel to 0.007.
const PANEL: f64 = 0.65;

/// A length under this share of the radius is read as zero: the rounding of an observer
/// that is on the piece's line or at its end.
pub(crate) const ZERO: f64 = 1e-12;

/// The ring for an observer beside a piece's line.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ring {
    /// Its radius `r`: the wire's on the line, 0 from two radii on.
    pub(crate) radius: f64,
    /// What its shrinking adds to the kernel's slope away from the line, as a share of
    /// `G′(R)·p/R` for each `4r² sin²(φ/2)`: `(r²)′/(2p·r²)`.
    pub(crate) shrink: f64,
}

impl Ring {
    /// For wire radius `a` at the distance `p`. With `x = p/a` and
    /// `ln m = (1/π)∫₀^π ln max(x, 2 sin(φ/2)) dφ`, the mean of `ln|p + a·e₁ − a·e₂|` over
    /// both tubes, `r² = a²·m(m − x)` makes [`mean_ln`] equal to `ln(a·m)`.
    pub(crate) fn beside(a: f64, p: f64) -> Self {
        const PI: f64 = std::f64::consts::PI;
        let x = p / a;
        if x >= 2.0 {
            return Self {
                radius: 0.0,
                shrink: 0.0,
            };
        }
        if x < ZERO {
            return Self {
                radius: a,
                shrink: 0.0,
            };
        }
        // `x` is the larger up to `t`, and beyond it the integral is Clausen's Cl₂(t),
        // `−∫₀ᵗ ln(2 sin(u/2)) du`: `ln u` by hand, the smooth rest by the rule.
        let t = 2.0 * (0.5 * x).asin();
        let rest: f64 = (0..8)
            .map(|q| {
                let u = 0.5 * t * (1.0 + GL_N8[q]);
                0.5 * t * GL_W8[q] * (2.0 * (0.5 * u).sin() / u).ln()
            })
            .sum();
        let m = ((t * x.ln() + t - t * t.ln() - rest) / PI).exp();
        let share = m * (m - x);
        // Where it ends the difference is rounding.
        if share < 1e-14 {
            return Self {
                radius: 0.0,
                shrink: 0.0,
            };
        }
        // m′ = m·t/(πx).
        let slope = m * t / (PI * x) * (2.0 * m - x) - m;
        Self {
            radius: a * share.sqrt(),
            shrink: slope / (2.0 * x * share * a * a),
        }
    }
}

/// `(1/π) ∫₀^π f(b(φ), c(φ)) dφ` with `c = 4a² sin²(φ/2)`, `b² = p² + c`, `a` the
/// [`Ring`]'s radius: `f(p, 0)` where it is 0.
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
    f: impl Fn(f64, f64) -> [Complex64; N],
) -> [Complex64; N] {
    if a == 0.0 {
        return f(p2.sqrt(), 0.0);
    }
    let mut out = [Complex64::new(0.0, 0.0); N];
    let mut add = |phi: f64, w: f64| {
        let c = 2.0 * a * (0.5 * phi).sin();
        for (o, v) in out.iter_mut().zip(f((p2 + c * c).sqrt(), c * c)) {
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

    /// The kernel beside a piece's line, at the distance `p` from it.
    pub(crate) struct Beside {
        p: f64,
        /// The ring's radius.
        r: f64,
        /// `a·(s²)′/p`, `s` the ring's share and the prime in radii.
        turn: f64,
    }

    impl Beside {
        pub(crate) fn new(a: f64, p: f64) -> Self {
            use std::f64::consts::PI;
            let x = p / a;
            let (r, turn) = if x >= 2.0 {
                (0.0, 0.0)
            } else if x < 1e-13 {
                (a, 0.0)
            } else {
                // ∫_t^π ln(2 sin(u/2)) du, by panels in ln u; the product goes by ∫₀ᵗ.
                let t = 2.0 * (0.5 * x).asin();
                let panels = 60;
                let h = (PI / t).ln() / f64::from(panels);
                let mut beyond = 0.0;
                for q in 0..panels {
                    for (y, w) in crate::matrix::GL_N8.iter().zip(&crate::matrix::GL_W8) {
                        let u = t * (h * (f64::from(q) + 0.5 + 0.5 * y)).exp();
                        beyond += 0.5 * h * w * u * (2.0 * (0.5 * u).sin()).ln();
                    }
                }
                let m = ((t * x.ln() + beyond) / PI).exp();
                let dm = m * t / (PI * x);
                (
                    a * (m * (m - x)).max(0.0).sqrt(),
                    (dm * (m - x) + m * (dm - 1.0)) / x,
                )
            };
            Self { p, r, turn }
        }

        /// The mean of `exp(−jkR)/R` for a point `u` along the line from the foot.
        pub(crate) fn green(&self, u: f64, k: f64) -> Complex64 {
            let d = self.p.hypot(u);
            if self.r == 0.0 {
                return Complex64::from_polar(1.0 / d, -k * d);
            }
            statics(d, self.r).0
                + rest(d, self.r, |r| {
                    let x = 0.5 * k * r;
                    // exp(−2jx) − 1 = −2j sin x·exp(−jx).
                    Complex64::from_polar(1.0, -x) * Complex64::new(0.0, -2.0 * x.sin() / r)
                })
        }

        /// Its gradient at the point `d` from the source's, along `e`, the source's line along
        /// `s`: `K′(u)/u` along the line is the mean of `G′(R)/R = −(1 + jkR)exp(−jkR)/R³`,
        /// and away from it, over `p`, that of `G′(R)/R·(1 + turn·2 sin²(φ/2))`.
        pub(crate) fn slope(&self, d: [f64; 3], s: [f64; 3], e: [f64; 3], k: f64) -> Complex64 {
            let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
            let u = dot(d, s);
            let (along, away) = self.slopes(u, k);
            along * u * dot(e, s) + away * (dot(e, d) - u * dot(e, s))
        }

        fn slopes(&self, u: f64, k: f64) -> (Complex64, Complex64) {
            let d = self.p.hypot(u);
            if self.r == 0.0 {
                let v = -Complex64::new(1.0, k * d) * Complex64::from_polar(1.0, -k * d);
                return (v / (d * d * d), v / (d * d * d));
            }
            let (one, three) = statics(d, self.r);
            let half_k2 = 0.5 * k * k;
            let still = -three
                - half_k2 * one
                - rest(d, self.r, |r| {
                    let x = k * r;
                    let part = if x < 1e-2 {
                        // (1 + jx)e^(−jx) − 1 − x²/2 = Σ_{n≥3} (1 − n)(−jx)ⁿ/n!.
                        let y = Complex64::new(0.0, -x);
                        y * y * y * (-1.0 / 3.0 - y * (0.125 + y * (1.0 / 30.0 + y / 144.0)))
                    } else {
                        Complex64::new(1.0, x) * Complex64::from_polar(1.0, -x) - 1.0 - 0.5 * x * x
                    };
                    part / (r * r * r)
                });
            // 2 sin²(φ/2) = (R² − d²)/2r², and the mean of G′(R)·R.
            let whole = -one
                - rest(d, self.r, |r| {
                    (Complex64::new(1.0, k * r) * Complex64::from_polar(1.0, -k * r) - 1.0) / r
                });
            let more = self.turn * (whole - d * d * still) / (2.0 * self.r * self.r);
            (still, still + more)
        }
    }

    /// Cuts for a quadrature along `at + t·along`, growing from where the line of `src` is
    /// two radii `a` off and the ring ends, and from where it crosses close by.
    pub(crate) fn ring_cuts(
        at: [f64; 3],
        along: [f64; 3],
        src: &crate::geometry::Segment,
        a: f64,
    ) -> Vec<f64> {
        let cross = |a: [f64; 3], b: [f64; 3]| {
            [0, 1, 2].map(|i| a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3])
        };
        let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
        let from = cross([0, 1, 2].map(|i| at[i] - src.start[i]), src.direction);
        let by = cross(along, src.direction);
        let (nearest, off) = (-dot(from, by) / dot(by, by), cross(from, by));
        // Where the lines are nearest, their distance and the way from there to 2a.
        let gap2 = dot(off, off) / dot(by, by);
        if dot(by, by) < 1e-18 {
            return Vec::new();
        }
        let mut cuts = Vec::new();
        // The peak where a crossing wire is close beside the way.
        let there = [0, 1, 2].map(|i| at[i] + nearest * along[i] - src.midpoint[i]);
        let gap = gap2.sqrt();
        if gap < 0.05 * src.length && dot(there, src.direction).abs() < 0.6 * src.length {
            cuts.push(nearest);
            let mut u = 0.25 * gap.max(a);
            while u < src.length {
                cuts.extend([nearest - u, nearest + u]);
                u *= 1.4;
            }
        }
        if gap2 >= 4.0 * a * a {
            return cuts;
        }
        let way = ((4.0 * a * a - gap2) / dot(by, by)).sqrt();
        for c in [nearest - way, nearest + way] {
            cuts.push(c);
            for e in 0..7 {
                let u = way * 0.25_f64.powi(e);
                cuts.extend([c - u, c + u]);
            }
        }
        cuts
    }

    /// `[w K]` over a piece's two ends for its three unit weights, at `r`.
    pub(crate) fn end_terms(
        r: [f64; 3],
        src: &crate::geometry::Segment,
        a: f64,
        k: f64,
    ) -> [Complex64; 3] {
        let rel = [0, 1, 2].map(|i| r[i] - src.midpoint[i]);
        let foot: f64 = (0..3).map(|i| rel[i] * src.direction[i]).sum();
        let off: f64 = (0..3)
            .map(|i| (rel[i] - foot * src.direction[i]).powi(2))
            .sum();
        let at = Beside::new(a, off.sqrt());
        let h = 0.5 * src.length;
        [
            -at.green(foot + h, k),
            Complex64::new(0.0, 0.0),
            at.green(foot - h, k),
        ]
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
        (0.003, 0.00105, 0.3, 2.528226934098e-03, -8.741836247220e-06),
        (0.003, 0.0, 0.01, 4.952362462323e-03, -8.741833331807e-06),
        (0.003, 0.0015, 0.01, 4.946690032026e-03, -8.741833331774e-06),
        (
            0.003,
            0.0019500000000000001,
            2.0,
            1.162466613419e-03,
            -8.741791988590e-06,
        ),
        (0.003, 30.0015, 5.0, 7.594305858304e-05, -8.722832484213e-06),
        (0.3, 0.0, 0.0, 3.789422349692e-01, -8.741833051652e-04),
        (0.3, 0.15, 0.0, 3.292824634398e-01, -8.741832727739e-04),
        (0.3, 0.55, 0.0, 1.998839717603e-01, -8.741827332514e-04),
        (
            0.3,
            0.10499999999999998,
            0.3,
            2.478992057174e-01,
            -8.741835985774e-04,
        ),
        (0.3, 0.0, 0.01, 3.699986665494e-01, -8.741833199763e-04),
        (0.3, 0.15, 0.01, 3.252633191150e-01, -8.741832875850e-04),
        (0.3, 0.195, 2.0, 1.157345420588e-01, -8.741791254779e-04),
        (0.3, 30.15, 5.0, 7.563001084558e-03, -8.722676336602e-04),
        (2.1, 0.0, 0.0, 1.631774825402e+00, -6.119278699050e-03),
        (2.1, 1.05, 0.0, 1.274524958438e+00, -6.119267588860e-03),
        (
            2.1,
            1.4500000000000002,
            0.0,
            9.633359247644e-01,
            -6.119254993836e-03,
        ),
        (2.1, 0.735, 0.3, 1.340958835554e+00, -6.119276404576e-03),
        (2.1, 0.0, 0.01, 1.623857776055e+00, -6.119278802728e-03),
        (2.1, 1.05, 0.01, 1.271368777839e+00, -6.119267692538e-03),
        (
            2.1,
            1.3650000000000002,
            2.0,
            6.927050855492e-01,
            -6.119229219865e-03,
        ),
        (2.1, 31.05, 5.0, 5.166197117741e-02, -6.105197658188e-03),
        (20.0, 0.0, 0.0, 5.206480553909e+00, -5.827497525418e-02),
        (20.0, 10.0, 0.0, 3.232872665581e+00, -5.826537953033e-02),
        (20.0, 10.4, 0.0, 2.790601306913e+00, -5.826442460847e-02),
        (
            20.0,
            6.999999999999999,
            0.3,
            4.610765546331e+00,
            -5.827116173845e-02,
        ),
        (20.0, 0.0, 0.01, 5.199912426512e+00, -5.827497624155e-02),
        (20.0, 10.0, 0.01, 3.230020250222e+00, -5.826538051760e-02),
        (20.0, 13.0, 2.0, 1.652439697528e+00, -5.825687251449e-02),
        (20.0, 40.0, 5.0, 4.018501784357e-01, -5.806888986322e-02),
        (160.0, 0.0, 0.0, 9.233063450224e+00, -4.642328750564e-01),
        (160.0, 80.0, 0.0, 5.054861592693e+00, -4.593742234719e-01),
        (160.0, 80.4, 0.0, 4.598394552538e+00, -4.593151589970e-01),
        (
            160.0,
            55.99999999999999,
            0.3,
            8.393577330636e+00,
            -4.622893350688e-01,
        ),
        (160.0, 0.0, 0.01, 9.226672553574e+00, -4.642328829354e-01),
        (160.0, 80.0, 0.01, 5.051999523283e+00, -4.593742313013e-01),
        (160.0, 104.0, 2.0, 1.658735402608e+00, -4.552255403407e-01),
        (160.0, 110.0, 5.0, 1.477760699260e+00, -4.539760130225e-01),
        (1000.0, 0.0, 0.0, 1.290544847447e+01, -2.909071872548e-01),
        (1000.0, 500.0, 0.0, 6.741228823229e+00, -2.897127916222e-01),
        (1000.0, 500.4, 0.0, 6.284202994404e+00, -2.897104703252e-01),
        (
            1000.0,
            349.99999999999994,
            0.3,
            1.182694722009e+01,
            -2.904297421810e-01,
        ),
        (1000.0, 0.0, 0.01, 1.289907829455e+01, -2.909071873041e-01),
        (1000.0, 500.0, 0.01, 6.738364469581e+00, -2.897127916714e-01),
        (1000.0, 650.0, 2.0, 1.708297347814e+00, -2.886901229937e-01),
        (1000.0, 530.0, 5.0, 3.064153576464e+00, -2.895325057456e-01),
    ];

    /// (piece / a, bend in rad, distance along the section / a, re, im)
    const CORNER: [(f64, f64, f64, f64, f64); 27] = [
        (0.3, 0.1, 0.2, -6.271726016086e-01, 2.596994147611e-08),
        (0.3, 0.1, 1.5, -1.350428790124e-01, 2.800945743795e-08),
        (0.3, 0.1, 40.0, -7.676548845379e-07, 8.699441000229e-10),
        (0.3, 1.0, 0.2, -1.468885987270e+01, 1.874796516507e-07),
        (0.3, 1.0, 1.5, -2.190509909726e+00, 2.479746969097e-07),
        (0.3, 1.0, 40.0, -5.485586998261e-05, 6.180472121178e-08),
        (0.3, 2.5, 0.2, -2.848727526450e+01, -9.737920047856e-08),
        (0.3, 2.5, 1.5, 1.139753876784e+00, -1.509868126503e-07),
        (0.3, 2.5, 40.0, -2.823446720420e-05, 3.126386720300e-08),
        (2.1, 0.1, 0.2, -2.391270869562e+00, 2.184101518608e-07),
        (2.1, 0.1, 1.5, -6.044747847417e-01, 2.326859094377e-07),
        (2.1, 0.1, 40.0, -3.489235192336e-05, 4.262215687539e-08),
        (2.1, 1.0, 0.2, -7.100984780744e+01, 3.914046785687e-06),
        (2.1, 1.0, 1.5, -1.819294519625e+01, 4.337498215794e-06),
        (2.1, 1.0, 40.0, -2.576495312714e-03, 3.028231163222e-06),
        (2.1, 2.5, 0.2, -8.469754258013e+01, 6.343763609679e-07),
        (2.1, 2.5, 1.5, -2.149726898001e+01, 2.591232897641e-07),
        (2.1, 2.5, 40.0, -1.473469774999e-03, 1.532070664206e-06),
        (20.0, 0.1, 0.2, -3.356979853791e+00, 5.547329903072e-06),
        (20.0, 0.1, 1.5, -1.090099207003e+00, 5.683047264527e-06),
        (20.0, 0.1, 40.0, -1.706264536009e-03, 3.860609681377e-06),
        (20.0, 1.0, 0.2, -1.130124589977e+02, 2.836187333668e-04),
        (20.0, 1.0, 1.5, -4.569652399384e+01, 2.876442130815e-04),
        (20.0, 1.0, 40.0, -1.523113500150e-01, 2.744360843126e-04),
        (20.0, 2.5, 0.2, -1.045840376343e+02, 1.306532854451e-04),
        (20.0, 2.5, 1.5, -7.004846660264e+01, 1.270840916667e-04),
        (20.0, 2.5, 40.0, -2.615363347075e-01, 1.390639093184e-04),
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
