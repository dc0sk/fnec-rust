// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The width of a gap in the linear Hallén basis (FND-588).
//!
//! A source, a lumped load and a network port act across a gap. The linear basis knows a gap
//! only as a point whose source term `sin k|s − s_f|` it samples at the midpoints of the
//! pieces, so its width was a share of the piece that holds it and its capacitance had no
//! limit in the mesh. [`self_distance_radii`] gives the gap the width [`GAP_RADII`]: the
//! source term at the gap's own midpoint is taken not at 0 but at that distance, and the
//! current the piece then carries under a voltage is the exact tube's, mean over the gap.
//!
//! # Where the number comes from
//!
//! Nothing is fitted. At low frequency, on an infinite straight wire of radius `a` in equal
//! pieces of `h`, both sides are integrals over the wave number `b`, with the tube's own
//! kernel `G(x) = I₀(x)·K₀(x)`, per `ωεa` and volt:
//!
//! - the tube with a uniform field over the gap `w`, its current averaged over it:
//!   `∫ sinc²(bw/2) / (b²·G(ba)) db`;
//! - the hats, matched at their midpoints, with the gap a point:
//!   `∫ h²/(4·sin²(bh/2)) / S(bh) db` over `|bh| < π`, where
//!   `S(t) = Σ_j G(|t + 2πj|·a/h)·sinc²(t/2 + πj)` is what the pieces' lattice makes of `G`.
//!
//! Moving the gap's own entry by `δ/2` moves the hats' current by `−κ·δ/2` with
//! `κ = 2·∫ dt / S(t)` over `0 < t < π`, so `δ = −2·c/κ` with `c` the first less the second.
//! It rests on the pieces beside the gap being as long as the one that holds it.

use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::sync::{Mutex, PoisonError};

/// The width of the gap a source, a lumped load or a network port acts across, in wire radii:
/// one for both solvers. At a point instead, the MPIE's
/// conductance of a full-wave wire of 1 cm radius drifts 17 % from 9 segments to 361,
/// against 7 %, and segments of two radii could not be halved: a 10° vee's reactance was
/// 5 % off. With the width they can, however short: not halving them moves a full-wave wire
/// of 5 cm radius by 33 Ω where it stops, against 7 Ω for the same step of the mesh
/// (FND-527).
pub(crate) const GAP_RADII: f64 = 4.0;

/// Eight-point Gauss–Legendre nodes and weights on `[-1, 1]`, the positive half.
const GL8: [(f64, f64); 4] = [
    (0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (0.796_666_477_413_626_7, 0.222_381_034_453_374_48),
    (0.960_289_856_497_536_3, 0.101_228_536_290_376_26),
];

/// The integral of `f` from `lo` to `hi` in `panels` equal panels.
fn integral(lo: f64, hi: f64, panels: usize, f: impl Fn(f64) -> f64) -> f64 {
    let half = 0.5 * (hi - lo) / panels as f64;
    (0..panels)
        .map(|p| {
            let mid = lo + half * (2 * p + 1) as f64;
            let pair = |&(x, w): &(f64, f64)| w * (f(mid - half * x) + f(mid + half * x));
            half * GL8.iter().map(pair).sum::<f64>()
        })
        .sum()
}

/// `I₀(x)·K₀(x)`, `x > 0`: the static kernel of a tube of radius 1 at the wave number `x`.
fn tube(x: f64) -> f64 {
    if x < 1.0 {
        // The ascending series of both, with the same terms (x²/4)ⁿ/n!².
        const EULER: f64 = 0.577_215_664_901_532_9;
        let (mut term, mut i0, mut k0, mut harmonic) = (1.0, 1.0, 0.0, 0.0);
        for n in 1..=12 {
            let n = f64::from(n);
            term *= 0.25 * x * x / (n * n);
            harmonic += 1.0 / n;
            i0 += term;
            k0 += term * harmonic;
        }
        return i0 * (k0 - ((0.5 * x).ln() + EULER) * i0);
    }
    if x > 20.0 {
        let q = 1.0 / (x * x);
        return (1.0 + q * (0.125 + q * (27.0 / 128.0 + q * 1125.0 / 1024.0))) / (2.0 * x);
    }
    // e⁻ˣ·I₀ and eˣ·K₀ as their integrals, on which the trapezoid rule is exact to rounding.
    const N: usize = 32;
    let rule = |to: f64, f: &dyn Fn(f64) -> f64| {
        let step = to / N as f64;
        let inner: f64 = (1..N).map(|i| f(i as f64 * step)).sum();
        step * (0.5 * (f(0.0) + f(to)) + inner)
    };
    let i0 = rule(PI, &|t| (x * (t.cos() - 1.0)).exp()) / PI;
    let reach = (1.0 + 40.0 / x).acosh();
    let k0 = rule(reach, &|t| (x * (1.0 - t.cosh())).exp());
    i0 * k0
}

/// `S(t)`: the tube's kernel as the hats of a lattice of pieces `h` radii long see it.
fn lattice(t: f64, h: f64) -> f64 {
    const TERMS: usize = 24;
    let term = |u: f64| tube(u / h) * 4.0 / (u * u);
    let near: f64 = (1..=TERMS)
        .map(|j| {
            let u = 2.0 * PI * j as f64;
            term(u + t) + term(u - t)
        })
        .sum();
    // Past them the sum is its integral from half a term on, and the slope there over 24
    // (the midpoint rule's next term): in ln u until the kernel is (1 + 1/(8x²))/(2x), and that one's from there. So a
    // piece of any length costs as good as the same.
    let past = 2.0 * PI * (TERMS as f64 + 0.5);
    let rest = |from: f64| {
        let to = from.max(6.0 * h);
        let middle = if to > from {
            let panels = (to / from).ln().ceil() as usize;
            integral(from.ln(), to.ln(), panels, |u| term(u.exp()) * u.exp())
        } else {
            0.0
        };
        let x = to / h;
        (middle + (1.0 + 1.0 / (16.0 * x * x)) / (h * x * x)) / (2.0 * PI)
    };
    let slope = |side: f64| {
        let at = |j: usize| term(2.0 * PI * j as f64 + side * t);
        (at(TERMS + 1) - at(TERMS)) / 24.0
    };
    let past = rest(past + t) + slope(1.0) + rest(past - t) + slope(-1.0);
    (term(t) + near + past) * (0.5 * t).sin().powi(2)
}

/// The distance, in wire radii, at which a gap's source term is taken at its own midpoint, on
/// a piece `length` radii long: 1.57 at 4 radii, 1.62 at most, 0 at 29 and less than that on
/// longer ones, where a point gap is wider than [`GAP_RADII`].
pub(crate) fn self_distance_radii(length: f64) -> f64 {
    // Milliseconds each, and a sweep asks for the same few at every frequency. The length is
    // rounded first, so that what is kept depends on nothing but the key.
    static KEPT: Mutex<BTreeMap<u32, f64>> = Mutex::new(BTreeMap::new());
    let key = (length as f32).to_bits();
    let kept = || KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(&d) = kept().get(&key) {
        return d;
    }
    let h = f64::from(f32::from_bits(key));
    // A length that is no number is for the solve to refuse, in its own words.
    let d = if h.is_finite() && h > 0.0 {
        distance(h)
    } else {
        0.0
    };
    let mut kept = kept();
    if kept.len() >= 4096 {
        kept.clear();
    }
    kept.insert(key, d);
    d
}

/// [`self_distance_radii`] on a piece `h` radii long.
fn distance(h: f64) -> f64 {
    let sinc = |x: f64| if x.abs() < 1e-8 { 1.0 } else { x.sin() / x };
    let gap = |b: f64| sinc(0.5 * b * GAP_RADII).powi(2) / (b * b * tube(b));
    // Up to the lattice's edge, in ln b: both have the same 1/(b²·G) at its foot.
    let edge = PI / h;
    let low = integral((1e-5 * edge).ln(), edge.ln(), 24, |u| {
        let b = u.exp();
        let hats = (0.5 * h / (0.5 * b * h).sin()).powi(2) / lattice(b * h, h);
        (gap(b) - hats) * b
    });
    // Past it the tube alone, and from where the kernel is 1/(2x) on, the mean of its square.
    let far = 200.0_f64.max(4.0 * edge);
    let turn = edge.max(1.0);
    let mut high = integral(turn, far, ((far - turn) * 1.3).ceil() as usize, gap);
    if edge < turn {
        high += integral(edge.ln(), 0.0, 12, |u| gap(u.exp()) * u.exp());
    }
    high += 2.0 / (GAP_RADII * far).powi(2);
    let c = 2.0 * (low + high);
    let kappa = 2.0
        * (integral((1e-7_f64).ln(), 0.0, 24, |u| u.exp() / lattice(u.exp(), h))
            + integral(1.0, PI, 4, |t| 1.0 / lattice(t, h)));
    -2.0 * c / kappa
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `I₀·K₀` against scipy 1.16's `i0e·k0e`, on each of its three forms and both seams.
    #[test]
    fn the_tube_kernel_is_i0_k0() {
        for (x, want) in TUBE {
            let got = tube(x);
            assert!((got / want - 1.0).abs() < 2e-9, "{x}: {got} for {want}");
        }
    }

    /// Against the same two integrals by scipy's adaptive rule, with the lattice summed over
    /// 80 001 terms, from a tenth of the gap to 1 m of
    /// 1 mm wire.
    #[test]
    fn a_gaps_own_distance_is_the_integrals() {
        for (h, want) in DISTANCE {
            let got = self_distance_radii(h);
            assert!(
                (got - want).abs() < 2e-6 * (1.0 + want.abs()),
                "{h}: {got} for {want}"
            );
        }
    }

    const TUBE: [(f64, f64); 9] = [
        (1e-06, 1.393144207362988e+01),
        (0.01, 4.721362762017045e+00),
        (0.5, 9.831043098467613e-01),
        (0.999, 5.335692386551442e-01),
        (1.001, 5.325210211090106e-01),
        (5.0, 1.005450455076402e-01),
        (19.9, 2.513_359_326_248_85e-02),
        (20.1, 2.488335093841406e-02),
        (300.0, 1.666668981524887e-03),
    ];
    const DISTANCE: [(f64, f64); 10] = [
        (0.4, 0.462027),
        (0.8, 0.744393),
        (2.0, 1.255853),
        (4.0, 1.569923),
        (6.0, 1.614594),
        (12.0, 1.312015),
        (29.0, -0.001415),
        (80.0, -3.389795),
        (500.0, -20.034761),
        (3000.0, -75.192170),
    ];
}
