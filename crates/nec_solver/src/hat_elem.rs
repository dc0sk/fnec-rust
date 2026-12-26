// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The Hallén element of a piecewise-linear ("hat") current on one source piece
//! (FND-504/505, PR 5 of the Hallén basis redesign).
//!
//! [`crate::matrix`]'s `elem` integrates a flat (pulse) current. This element
//! integrates a current that is linear on each half of the piece and may kink at
//! the midpoint: the weight is `w[0]` at the start, `w[1]` at the midpoint and
//! `w[2]` at the end. A hat basis function spans parts of two or three pieces; the
//! basis builder ([`crate::hallen_linear`]) splits it into those pieces and calls
//! this once per piece, for every row of the linear matrix and its two tip rows.

use num_complex::Complex64;

use crate::geometry::Segment;
use crate::matrix::{dot3, mad3, sub3, GL_N8, GL_W8};

/// A half piece whose centre is at least this many half-lengths from the observer
/// is integrated by the plain 8-point rule; a nearer one takes 1/R and R in closed
/// form.
///
/// Derived, not tuned. The kernel's nearest singularity sits `z = Rc / hh` panel
/// half-widths from the panel centre, and the 8-point Gauss–Legendre error then
/// falls like `ρ⁻¹⁶` with `ρ = z + sqrt(z² − 1)`. At `z = 4`, `ρ = 7.87` and
/// `ρ⁻¹⁶ = 4.6e-15`. The switch exists because the closed form cancels like
/// `(R/h)²` with a sloped weight: 2e-8 off at 30 m from a 12 mm piece, 3e-5 at 1 km.
pub(crate) const FAR_PANEL_RATIO: f64 = 4.0;

/// Where the vector potential is sampled: a point on a wire axis, the wire's
/// tangent there, and the wire's radius there: a piece midpoint, or a free tip
/// (the linear basis's tip rows).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Observer {
    pub point: [f64; 3],
    pub dir: [f64; 3],
    pub radius: f64,
}

impl Observer {
    /// The observer at a segment's midpoint, on its axis, at its radius.
    pub(crate) fn midpoint_of(s: &Segment) -> Self {
        Self {
            point: s.midpoint,
            dir: s.direction,
            radius: s.radius,
        }
    }
}

/// `cos(α) · ∫_src w(l) · K(d) dl`, with `d = |obs.point − (src.midpoint +
/// l·src.direction)|`, `l ∈ [−L/2, L/2]` and `K` the mean of `exp(−jkR)/R` round the wire,
/// `R² = d² + 4r²·sin²(φ/2)` ([`crate::ring`], FND-524), `r` the observer's radius on the
/// piece's line and less beside it ([`crate::ring::Ring`], FND-547).
///
/// `w` is the weight at the piece's start, midpoint and end; linear on each half,
/// kinked at the midpoint. One formula covers the self term, adjacent and tip
/// observers and off-axis ones: there is no `is_self` and no quadrature mode.
///
/// Reads `src.midpoint`, `src.direction` and `src.length`, never `src.radius`: the
/// observer's radius goes into `R` (FND-362, the rule `elem` follows).
/// Preconditions as `elem`'s self term: `obs.radius > 0`, `src.length > 0`.
pub(crate) fn hat_elem(obs: &Observer, src: &Segment, k: f64, w: [f64; 3]) -> Complex64 {
    let h = src.length * 0.5;
    let rel = sub3(obs.point, src.midpoint);
    // Foot of the perpendicular, along the piece.
    let ax = dot3(rel, src.direction);
    // By subtraction, not as rel·rel − ax²: that difference cancels for a far
    // collinear observer.
    let perp = mad3(rel, -ax, src.direction);
    let p2 = dot3(perp, perp);

    let mid = w[1];
    let halves = [
        (-h, 0.0, (w[1] - w[0]) / h, w[0]),
        (0.0, h, (w[2] - w[1]) / h, w[2]),
    ];
    let mut total = Complex64::new(0.0, 0.0);
    for (l0, l1, beta, w_end) in halves {
        // A half whose two end weights are both zero carries no current.
        if mid == 0.0 && w_end == 0.0 {
            continue;
        }
        total += half_piece_round(l0, l1, mid, beta, ax, p2, obs.radius, k);
    }
    total * dot3(obs.dir, src.direction)
}

/// The mean round the wire ([`crate::ring`]) of [`half_piece`], for wire radius `a`.
///
/// Where the observer's foot is on the half piece the integral grows as `−c·ln b`, `c` the
/// weight at the foot for each side of it the piece extends to: infinite on the axis. That
/// part's mean is known ([`crate::ring::mean_ln`]), so the angles see the rest.
#[allow(clippy::too_many_arguments)]
fn half_piece_round(
    l0: f64,
    l1: f64,
    mid: f64,
    beta: f64,
    ax: f64,
    p2: f64,
    a: f64,
    k: f64,
) -> Complex64 {
    use crate::ring::{mean, mean_ln, Ring, ZERO};
    // An observer at the piece's end, but for rounding, is at its end.
    let ax = [l0, l1]
        .into_iter()
        .find(|l| (l - ax).abs() < ZERO * a)
        .unwrap_or(ax);
    let (u0, u1) = (l0 - ax, l1 - ax);
    let outside = u0.max(-u1).max(0.0);
    let sides = [u0, u1].map(|u| if u == 0.0 { 0.0 } else { u.signum() });
    let log = (mid + beta * ax) * (sides[1] - sides[0]);
    let p = p2.sqrt();
    let a = Ring::beside(a, p).radius;
    // The nearest branch point left is a piece end. One at the foot has it at `p`, from the
    // slope's `r1 − r0`, and none on the piece's line.
    let s = [u0, u1]
        .into_iter()
        .map(|u| u.hypot(p))
        .filter(|r| *r > ZERO * a)
        .fold(f64::INFINITY, f64::min)
        / a;
    let d = outside.hypot(p);
    if d >= a || outside > 0.0 {
        return mean(a, p2, d, s, |b, _| {
            [half_piece(l0, l1, mid, beta, ax, b, k)]
        })[0];
    }
    let [rest] = mean(a, p2, d, s, |b, _| {
        [half_piece(l0, l1, mid, beta, ax, b, k) + log * b.ln()]
    });
    rest - log * mean_ln(a, p2)
}

/// `∫_{l0}^{l1} (mid + beta·l) · exp(−jkR)/R dl` with `R = sqrt((l − ax)² + b²)`.
pub(crate) fn half_piece(
    l0: f64,
    l1: f64,
    mid: f64,
    beta: f64,
    ax: f64,
    b: f64,
    k: f64,
) -> Complex64 {
    let hh = 0.5 * (l1 - l0);
    let lc = 0.5 * (l0 + l1);
    let rc = (lc - ax).hypot(b);
    let weight = |l: f64| mid + beta * l;

    if rc >= FAR_PANEL_RATIO * hh {
        let mut sum = Complex64::new(0.0, 0.0);
        for m in 0..8 {
            let l = lc + GL_N8[m] * hh;
            let r = (l - ax).hypot(b);
            sum += GL_W8[m] * weight(l) * green(r, k);
        }
        return sum * hh;
    }

    // exp(−jkR)/R = 1/R − jk − (k²/2)R + (jk³/6)R² + …: the 1/R and R terms are the
    // ones that are not smooth where the observer is on or near the piece, so both
    // are integrated in closed form and the 8-point rule sees only the remainder,
    // whose first non-polynomial term is (k⁴/24)R³. With 1/R alone removed the rule
    // meets −(k²/2)·sqrt(u² + b²), whose kink of width b at the foot costs 6.9e-9 on
    // a 1 mm self term and 5.2e-7 for an observer 5 cm beside the piece.
    let u0 = l0 - ax;
    let u1 = l1 - ax;
    let c = mid + beta * ax;
    let r0 = u0.hypot(b);
    let r1 = u1.hypot(b);
    let a0 = (u0 / b).asinh();
    let a1 = (u1 / b).asinh();
    // ∫ w / R
    let int_inv_r = c * (a1 - a0) + beta * (r1 - r0);
    // ∫ w · R
    let int_r = 0.5 * c * ((u1 * r1 + b * b * a1) - (u0 * r0 + b * b * a0))
        + beta * (r1 * r1 * r1 - r0 * r0 * r0) / 3.0;
    let half_k2 = 0.5 * k * k;
    let mut rem = Complex64::new(0.0, 0.0);
    for m in 0..8 {
        let l = lc + GL_N8[m] * hh;
        let r = (l - ax).hypot(b);
        rem += GL_W8[m] * weight(l) * (green(r, k) - 1.0 / r + half_k2 * r);
    }
    int_inv_r - half_k2 * int_r + rem * hh
}

/// exp(−jkR)/R.
fn green(r: f64, k: f64) -> Complex64 {
    Complex64::new(0.0, -k * r).exp() / r
}

#[cfg(test)]
mod tests {
    //! The element against an independent reference (spec
    //! `fnd504-505-pr5-hat-element.md` §4–§5): 400-point Gauss–Legendre per panel,
    //! the piece cut at the weight's kink and at the foot of the perpendicular, and
    //! `l − ax = b·sinh t` so the integrand is entire in `t`. The reference shares no
    //! arithmetic helper, quadrature table, closed form or near/far switch with the
    //! element; its one shared mathematical fact (the `asinh` difference) is pinned
    //! by QUADPACK anchors from `scripts/hat-element-anchors.py`.

    use super::*;
    use crate::constants::C0;
    use crate::geometry::SegmentPart;
    use crate::matrix::elem;
    use std::f64::consts::PI;

    const FREQ: f64 = 14.0e6;
    /// λ/22 at 14 MHz: the coarsest in-scope mesh, kΔ = 0.2856.
    const DELTA: f64 = 0.9734;
    const TIP3: f64 = DELTA / 81.0;
    const BIG: f64 = DELTA * 26.0 / 27.0;
    const RADII: [f64; 2] = [1e-4, 1e-2];
    const Z: [f64; 3] = [0.0, 0.0, 1.0];
    /// Every sloped set is asymmetric: a symmetric hat cannot see a left/right swap.
    const WEIGHTS: [[f64; 3]; 5] = [
        [0.0, 1.0, 0.75],
        [0.2, 1.0, 0.9],
        [0.0, 0.0, 0.5],
        [0.5, 0.0, 0.0],
        [1.0, 1.0, 1.0],
    ];
    const TOL: f64 = 1e-9;

    fn k() -> f64 {
        2.0 * PI * FREQ / C0
    }

    /// A source piece centred at `mid` along `dir`.
    fn piece(mid: [f64; 3], dir: [f64; 3], length: f64, radius: f64) -> Segment {
        let half = 0.5 * length;
        Segment {
            tag: 1,
            tag_index: 1,
            wire: 1,
            abs_index: 0,
            global_index: 0,
            start: [
                mid[0] - half * dir[0],
                mid[1] - half * dir[1],
                mid[2] - half * dir[2],
            ],
            end: [
                mid[0] + half * dir[0],
                mid[1] + half * dir[1],
                mid[2] + half * dir[2],
            ],
            midpoint: mid,
            direction: dir,
            length,
            radius,
            part: SegmentPart::Whole,
            cut_from: 0.0,
            tapered: false,
        }
    }

    fn obs(point: [f64; 3], dir: [f64; 3], radius: f64) -> Observer {
        Observer { point, dir, radius }
    }

    /// n-point Gauss–Legendre on [−1, 1], ascending, by Newton iteration on the
    /// Legendre recurrence.
    fn gauss_legendre(n: usize) -> (Vec<f64>, Vec<f64>) {
        // P_n(t) and P_n'(t).
        let legendre = |t: f64| {
            let (mut p0, mut p1) = (1.0, t);
            for j in 2..=n {
                let jf = j as f64;
                let p2 = ((2.0 * jf - 1.0) * t * p1 - (jf - 1.0) * p0) / jf;
                p0 = p1;
                p1 = p2;
            }
            (p1, n as f64 * (t * p1 - p0) / (t * t - 1.0))
        };
        let mut x = vec![0.0; n];
        let mut wt = vec![0.0; n];
        for i in 0..n {
            let mut t = -(PI * (i as f64 + 0.75) / (n as f64 + 0.5)).cos();
            for _ in 0..100 {
                let (p, dp) = legendre(t);
                let step = p / dp;
                t -= step;
                if step.abs() < 1e-16 {
                    break;
                }
            }
            let (_, dp) = legendre(t);
            x[i] = t;
            wt[i] = 2.0 / ((1.0 - t * t) * dp * dp);
        }
        (x, wt)
    }

    /// The reference: own projection, the kernel through a complete elliptic integral
    /// ([`crate::ring::reference`]), panels cut at the kink and the foot, n points per panel.
    fn reference(o: &Observer, src: &Segment, k: f64, w: [f64; 3], n: usize) -> Complex64 {
        let (x, wt) = gauss_legendre(n);
        let h = 0.5 * src.length;
        let d = [
            o.point[0] - src.midpoint[0],
            o.point[1] - src.midpoint[1],
            o.point[2] - src.midpoint[2],
        ];
        let e = src.direction;
        let ax = d[0] * e[0] + d[1] * e[1] + d[2] * e[2];
        let p = [d[0] - ax * e[0], d[1] - ax * e[1], d[2] - ax * e[2]];
        let p2 = p[0] * p[0] + p[1] * p[1] + p[2] * p[2];
        let b = (p2 + o.radius * o.radius).sqrt();
        let kernel = crate::ring::reference::Beside::new(o.radius, p2.sqrt());
        let rule: Vec<(f64, f64)> = x.into_iter().zip(wt).collect();

        let mut total = Complex64::new(0.0, 0.0);
        for (half, slope) in [
            ((-h, 0.0), (w[1] - w[0]) / h),
            ((0.0, h), (w[2] - w[1]) / h),
        ] {
            total += crate::ring::reference::from_the_foot(&rule, half, ax, b, |l, u| {
                (w[1] + slope * l) * kernel.green(u, k)
            });
        }
        total * (o.dir[0] * e[0] + o.dir[1] * e[1] + o.dir[2] * e[2])
    }

    fn rel_err(v: Complex64, r: Complex64) -> f64 {
        (v - r).norm() / r.norm()
    }

    /// The pairs of spec §5, P01–P13, at observer and source radius `a`:
    /// (name, observer point, observer direction, source length).
    fn pairs() -> Vec<(&'static str, [f64; 3], [f64; 3], f64)> {
        let d = DELTA;
        vec![
            ("P01 self, coarse", [0.0, 0.0, 0.0], Z, d),
            ("P02 self, tip third", [0.0, 0.0, 0.0], Z, TIP3),
            ("P03 adjacent, equal", [0.0, 0.0, d], Z, d),
            (
                "P04 short observer beside a long source",
                [0.0, 0.0, BIG / 2.0 + TIP3 / 2.0],
                Z,
                BIG,
            ),
            (
                "P05 long observer beside a short source",
                [0.0, 0.0, TIP3 / 2.0 + BIG / 2.0],
                Z,
                TIP3,
            ),
            (
                "P06a observer at the end, short",
                [0.0, 0.0, TIP3 / 2.0],
                Z,
                TIP3,
            ),
            (
                "P06b observer at the end, coarse",
                [0.0, 0.0, d / 2.0],
                Z,
                d,
            ),
            ("P07 observer at the start", [0.0, 0.0, -d / 2.0], Z, d),
            ("P08 near", [0.0, 0.0, 2.0 * d], Z, d),
            ("P09 far", [0.0, 0.0, 10.0 * d], Z, d),
            ("P10 30 m from a short piece", [0.0, 0.0, 30.0], Z, TIP3),
            (
                "P11a inside the far switch",
                [0.0, 0.0, d / 4.0 + 3.9 * d / 4.0],
                Z,
                d,
            ),
            (
                "P11b outside the far switch",
                [0.0, 0.0, d / 4.0 + 4.1 * d / 4.0],
                Z,
                d,
            ),
            (
                "P12a parallel 5 cm, foot at the midpoint",
                [0.05, 0.0, 0.0],
                Z,
                d,
            ),
            (
                "P12b parallel 5 cm, foot inside a half",
                [0.03, 0.04, 0.2],
                Z,
                d,
            ),
            (
                "P13 skew, cos α = 0.8",
                [0.03, 0.04, 0.2],
                [0.6, 0.0, 0.8],
                d,
            ),
        ]
    }

    /// (name, observer, source) over every pair and both radii, plus P14.
    fn cases() -> Vec<(String, Observer, Segment)> {
        let mut out = Vec::new();
        for a in RADII {
            for (name, point, dir, len) in pairs() {
                out.push((
                    format!("{name} at a = {a}"),
                    obs(point, dir, a),
                    piece([0.0; 3], Z, len, a),
                ));
            }
        }
        // P14: the observer's radius, not the source's, goes into R.
        out.push((
            "P14 mixed radius (observer 1 mm, source 10 mm)".to_string(),
            obs([0.0, 0.0, BIG / 2.0 + TIP3 / 2.0], Z, 1e-3),
            piece([0.0; 3], Z, BIG, 1e-2),
        ));
        out
    }

    /// QUADPACK on the kernel's mean round the wire, no substitution (`anchors.out`):
    /// (observer point, L, radius, w, value). Source along +z at the origin.
    #[allow(clippy::type_complexity)]
    #[allow(clippy::excessive_precision)] // the script's own digits
    const ANCHORS: [([f64; 3], f64, f64, [f64; 3], (f64, f64)); 7] = [
        (
            [0.0, 0.0, 0.0],
            1.0,
            1e-3,
            [0.0, 1.0, 0.5],
            (1.231395071152187e+01, -1.832330195180952e-01),
        ),
        (
            [0.0, 0.0, 0.0],
            1.0,
            1e-4,
            [0.2, 1.0, 0.9],
            (1.751338284625145e+01, -2.271668841537028e-01),
        ),
        (
            [0.0, 0.0, 0.456],
            0.9,
            1e-3,
            [0.2, 1.0, 0.9],
            (4.411216011113603e+00, -2.040616252985510e-01),
        ),
        (
            [0.0, 0.0, 0.5],
            1.0,
            1e-2,
            [0.5, 1.0, 0.0],
            (1.499331074977101e+00, -1.824015167931328e-01),
        ),
        (
            [0.0, 0.0, 10.0],
            1.0,
            1e-3,
            [0.0, 0.0, 0.5],
            (-1.232624534919581e-02, -3.889239070412198e-03),
        ),
        (
            [0.03, 0.04, 0.2],
            1.0,
            1e-3,
            [0.2, 1.0, 0.9],
            (5.217551461036340e+00, -2.271265556462548e-01),
        ),
        (
            [0.0, 0.0, 30.0],
            0.012,
            1e-3,
            [0.2, 1.0, 0.9],
            (-2.518598033866142e-04, -1.807549447300294e-04),
        ),
    ];

    #[test]
    fn reference_reproduces_the_quadpack_anchors() {
        // The anchors were taken at this k; a different C0 would void them.
        assert!(
            (k() - 0.293_418_303_073_235_46).abs() < 1e-16,
            "k = {}",
            k()
        );
        for (i, (point, len, a, w, (re, im))) in ANCHORS.iter().enumerate() {
            let r = reference(
                &obs(*point, Z, *a),
                &piece([0.0; 3], Z, *len, *a),
                k(),
                *w,
                400,
            );
            let e = rel_err(r, Complex64::new(*re, *im));
            assert!(
                e <= 1e-11,
                "anchor A{}: reference {r} against {re}{im:+}j, rel {e:.2e}",
                i + 1
            );
        }
    }

    #[test]
    fn reference_is_converged_at_400_points() {
        for (name, o, src) in cases() {
            for w in WEIGHTS {
                let e = rel_err(
                    reference(&o, &src, k(), w, 200),
                    reference(&o, &src, k(), w, 400),
                );
                assert!(
                    e <= 1e-12,
                    "{name}, w {w:?}: 200 against 400 points, rel {e:.2e}"
                );
            }
        }
    }

    #[test]
    fn reference_nodes_match_the_product_table() {
        let (x, wt) = gauss_legendre(8);
        for m in 0..8 {
            assert!(
                (x[m] - GL_N8[m]).abs() <= 1e-14,
                "node {m}: {} against {}",
                x[m],
                GL_N8[m]
            );
            assert!(
                (wt[m] - GL_W8[m]).abs() <= 1e-14,
                "weight {m}: {} against {}",
                wt[m],
                GL_W8[m]
            );
        }
        let (_, w400) = gauss_legendre(400);
        let s: f64 = w400.iter().sum();
        assert!((s - 2.0).abs() <= 1e-13, "400 weights sum to {s}");
    }

    #[test]
    fn hat_element_matches_the_reference() {
        let mut worst = (0.0, String::new());
        for (name, o, src) in cases() {
            for w in WEIGHTS {
                let e = rel_err(hat_elem(&o, &src, k(), w), reference(&o, &src, k(), w, 400));
                assert!(e <= TOL, "{name}, w {w:?}: rel {e:.2e} > {TOL:.0e}");
                if e > worst.0 {
                    worst = (e, format!("{name}, w {w:?}"));
                }
            }
        }
        eprintln!("hat_elem worst rel err {:.2e} on {}", worst.0, worst.1);
    }

    #[test]
    fn hat_element_is_zero_for_a_perpendicular_observer() {
        let o = obs([0.03, 0.04, 0.2], [1.0, 0.0, 0.0], 1e-3);
        for w in WEIGHTS {
            let v = hat_elem(&o, &piece([0.0; 3], Z, DELTA, 1e-3), k(), w);
            assert_eq!(v, Complex64::new(0.0, 0.0), "w {w:?}");
        }
    }

    /// `elem` takes the observer as a segment; the element takes the observer at
    /// that segment's midpoint. Only the midpoint, direction and radius are read.
    fn observer_pair(point: [f64; 3], dir: [f64; 3], a: f64) -> (Segment, Observer) {
        let seg = piece(point, dir, DELTA, a);
        let o = Observer::midpoint_of(&seg);
        (seg, o)
    }

    /// Flat weights with the reduced kernel, `R² = d² + a²`: the closed forms under
    /// [`hat_elem`] without its mean round the wire, which the pulse element has not.
    fn on_the_axis(o: &Observer, src: &Segment, k: f64) -> Complex64 {
        let h = 0.5 * src.length;
        let rel: Vec<f64> = (0..3).map(|i| o.point[i] - src.midpoint[i]).collect();
        let along = |v: &[f64]| (0..3).map(|i| v[i] * src.direction[i]).sum::<f64>();
        let ax = along(&rel);
        let p2 = (0..3)
            .map(|i| (rel[i] - ax * src.direction[i]).powi(2))
            .sum::<f64>();
        let b = (p2 + o.radius * o.radius).sqrt();
        let half = |l0, l1| half_piece(l0, l1, 1.0, 0.0, ax, b, k);
        (half(-h, 0.0) + half(0.0, h)) * along(&o.dir)
    }

    #[test]
    fn flat_weights_reproduce_elem_where_elem_is_converged() {
        // At least two source lengths from the source's centre: `elem`'s single
        // 8-point panel is then converged to 4.6e-15.
        let skew = [0.6, 0.0, 0.8];
        let points: [([f64; 3], [f64; 3], f64); 4] = [
            ([0.0, 0.0, 2.0 * DELTA], Z, DELTA),
            ([0.0, 0.0, 10.0 * DELTA], Z, DELTA),
            ([0.0, 0.0, 30.0], Z, TIP3),
            ([2.0 * DELTA * 0.6, 0.0, 2.0 * DELTA * 0.8], skew, DELTA),
        ];
        for a in RADII {
            for (point, dir, len) in points {
                let (oseg, o) = observer_pair(point, dir, a);
                let src = piece([0.0; 3], Z, len, a);
                let e = rel_err(on_the_axis(&o, &src, k()), elem(&oseg, &src, k(), false));
                assert!(e <= 1e-12, "{point:?} at a = {a}: rel {e:.2e}");
            }
        }
    }

    #[test]
    fn flat_weights_do_not_reproduce_elem_beside_a_short_piece() {
        // `elem`'s single 8-point panel is not converged for a short observer beside
        // a long source (the FND-505 geometry). The element must be right there and
        // `elem` must not: so clause (a) above is never "repaired" into an equality
        // on every pair.
        for a in RADII {
            let (oseg, o) = observer_pair([0.0, 0.0, BIG / 2.0 + TIP3 / 2.0], Z, a);
            let src = piece([0.0; 3], Z, BIG, a);
            let r = reference(&o, &src, k(), [1.0; 3], 400);
            let e_elem = rel_err(elem(&oseg, &src, k(), false), r);
            let e_hat = rel_err(hat_elem(&o, &src, k(), [1.0; 3]), r);
            assert!(
                e_elem > 1e-3,
                "a = {a}: elem is within {e_elem:.2e} of the reference"
            );
            assert!(e_hat <= TOL, "a = {a}: hat_elem rel {e_hat:.2e}");
        }
    }

    #[test]
    fn hat_element_on_a_coarse_mesh() {
        // 1e-9 holds on in-scope meshes (kΔ ≤ 0.2856). At λ/6 (kΔ = 1.047) the
        // remainder's first rough term, (k⁴/24)R³, scales the error by
        // (1.047/0.2856)⁴ ≈ 180: 2e-7.
        let dc = C0 / FREQ / 6.0;
        for a in RADII {
            let src = piece([0.0; 3], Z, dc, a);
            for (name, point) in [("self", [0.0; 3]), ("beside", [0.03, 0.04, dc / 6.0])] {
                let o = obs(point, Z, a);
                for w in WEIGHTS {
                    let e = rel_err(hat_elem(&o, &src, k(), w), reference(&o, &src, k(), w, 400));
                    assert!(e <= 2e-7, "{name} at λ/6, a = {a}, w {w:?}: rel {e:.2e}");
                }
            }
        }
    }
}
