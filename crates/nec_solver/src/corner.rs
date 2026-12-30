// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The corner term of the Hallén bend condition (FND-162, stage 1b).
//!
//! Hallén's rows hold the TANGENTIAL vector potential `A_s` of each segment, and
//! integrate `(∂²_s + k²) A_s = −jωμε V δ` along a straight run. At a bend that
//! equation is incomplete: `∇·A = ∂A_s/∂s + F`, where `F` is the transverse
//! divergence contributed by every source segment NOT parallel to the observation
//! section (Mei 1965's curved-wire term). On each section the missing part of
//! `A_s` is `Q(s) = −∫_{s₀}^{s} F(s″) cos k(s − s″) ds″`, referenced at a node
//! `s₀` of that section, and it enters the matrix: row `m` gains
//! `sign_m · ∫_{s₀}^{s_m} f_n(s″) cos k(s_m − s″) ds″` in column `n`.
//!
//! Formulation by the design review (Fable, 2026-09-27); prototyped in numpy and
//! gated before this was written: with the term, a 90° L goes from 45 % off
//! nec2c to 5.2 % (21 segments per arm) and 3.1 % (41), converging; an
//! inverted-V fed away from its apex from 38 % to 9.2 % and 5.0 %.
//!
//! Per unit current on source segment `n` (code units, ×4π/μ₀):
//!
//! ```text
//! f_n(r) = [G(R(r, start_n)) − G(R(r, end_n))]
//!          − cos α · ∫_n G′(R) · (ŝ·(r − r′)) / R dl′
//! G(R) = e^{−jkR}/R,  G′(R) = −(1 + jkR) e^{−jkR}/R²,  R = √(|r − r′|² + a²)
//! ```
//!
//! The first bracket is the pulse-edge charge term; for a parallel source the two
//! terms cancel identically, so parallel pairs are skipped. The integral's part
//! along the source is that bracket times cos²α, so it is taken in closed form
//! and only the perpendicular part is integrated numerically ([`f_n`], FND-281).

use num_complex::Complex64;

use crate::geometry::Segment;

/// 8-point Gauss–Legendre on [−1, 1].
const GL8: [(f64, f64); 8] = [
    (-0.960_289_856_497_536_3, 0.101_228_536_290_376_26),
    (-0.796_666_477_413_626_7, 0.222_381_034_453_374_47),
    (-0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (-0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (0.796_666_477_413_626_7, 0.222_381_034_453_374_47),
    (0.960_289_856_497_536_3, 0.101_228_536_290_376_26),
];

fn green(r: f64, k: f64) -> Complex64 {
    Complex64::new(0.0, -k * r).exp() / r
}

fn green_prime(r: f64, k: f64) -> Complex64 {
    -(Complex64::new(1.0, k * r)) * Complex64::new(0.0, -k * r).exp() / (r * r)
}

fn dist(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Two directions whose cosine is within this of 1 are one, 4.47e-5 rad: the pulse basis's
/// tolerance, and in both bases what decides the wires of a chain and the route of a deck.
/// The linear basis has a finer one ([`crate::hallen_session::sources_with_tips`]).
pub(crate) const ONE_DIRECTION: f64 = 1e-9;

/// Whether a source segment is parallel (or antiparallel) to a section tangent to
/// `within`, in which case its corner contribution is left out.
pub(crate) fn parallel(tan: [f64; 3], src: &Segment, within: f64) -> bool {
    dot(tan, src.direction).abs() > 1.0 - within
}

/// `f_n` at observation point `r` on a section with tangent `tan`, whose
/// segment there has radius `obs_radius`.
///
/// The reduced kernel takes the OBSERVER's radius, as the Hallén element does
/// (`matrix.rs::elem`, FND-362): the corner term is part of the potential on the
/// observing section's surface. With the source's radius a bend between a 3 mm
/// and a 6 mm arm read 85.302 + j19.325 ohm at 181 segments per arm against the
/// MPIE's 83.685 + j18.786; with the observer's 83.926 + j19.190.
pub(crate) fn f_n(r: [f64; 3], tan: [f64; 3], src: &Segment, k: f64, obs_radius: f64) -> Complex64 {
    let a = obs_radius;
    let reff = |p: [f64; 3]| {
        let d = dist(r, p);
        (dot(d, d) + a * a).sqrt()
    };
    // The integral's part along the source, `cos α · (ŝ·d)`, is exact:
    // `∫ G′(R)(ŝ·d)/R dl′ = G(R_start) − G(R_end)`, since `dR/dl′ = −(ŝ·d)/R`.
    // Taken out, what is left is `(1 − cos²α)` times the edge term and the
    // perpendicular part `t⊥ = tan − cos α · ŝ`, both of order sin α: the term
    // vanishes with the bend. Integrated whole, by Gauss–Legendre, the parallel
    // part's error near the source's end did not (143 against an exact 9e-6 two
    // radii from a 2e-4 rad bend), so a vanishing bend was not the straight join
    // (FND-281).
    let ca = dot(src.direction, tan);
    let edge = green(reff(src.start), k) - green(reff(src.end), k);
    let mut val = (1.0 - ca * ca) * edge;
    if ca.abs() > 1e-12 {
        let t_perp = [
            tan[0] - ca * src.direction[0],
            tan[1] - ca * src.direction[1],
            tan[2] - ca * src.direction[2],
        ];
        let half = src.length / 2.0;
        let mut acc = Complex64::new(0.0, 0.0);
        for &(u, w) in &GL8 {
            let rp = [
                src.midpoint[0] + u * half * src.direction[0],
                src.midpoint[1] + u * half * src.direction[1],
                src.midpoint[2] + u * half * src.direction[2],
            ];
            let d = dist(r, rp);
            let re = (dot(d, d) + a * a).sqrt();
            acc += w * green_prime(re, k) * (dot(t_perp, d) / re);
        }
        val -= ca * half * acc;
    }
    val
}

/// [`f_n`] for a current that is linear on each half of the source piece
/// (FND-504/505, PR 8): the value for a unit weight at the piece's start, at its
/// midpoint and at its end, in that order. The term is linear in the weights, so a
/// basis column's value on this piece is [`weighted`] with the column's weights.
///
/// The same integral as [`f_n`]'s, with the weight `w` under it, and the same split:
///
/// ```text
/// F(r) = ∫ w G′(R) [(ŝ − cos α t̂)·(r − r′)]/R dl′
///      = (1 − cos²α)·(−[w G]_start^end + Σ_halves β_h ∫_h G dl′)
///        − cos α ∫ w G′(R) (t⊥·(r − r′))/R dl′,      t⊥ = t̂ − cos α ŝ
/// ```
///
/// `β_h` is the slope of `w` on a half. With flat weights `β = 0`, and what is left is
/// `f_n`'s formula. A hat has no edge charge: summed over one column the `[w G]` of
/// adjacent collinear pieces cancel, and the distributed charge `β∫G` remains.
///
/// Unlike `f_n` the last integral is not left to 8 points: `t⊥·ŝ = 0` makes
/// `t⊥·(r − r′)` constant along the piece, and the near part of `G′(R)/R` has a closed
/// form ([`green_prime_over_r_moments`]).
pub(crate) fn hat_f_n(
    r: [f64; 3],
    tan: [f64; 3],
    src: &Segment,
    k: f64,
    obs_radius: f64,
) -> [Complex64; 3] {
    let h = 0.5 * src.length;
    let rel = dist(r, src.midpoint);
    // Foot of the perpendicular, along the piece, and the kernel's width there.
    let ax = dot(rel, src.direction);
    let perp = [
        rel[0] - ax * src.direction[0],
        rel[1] - ax * src.direction[1],
        rel[2] - ax * src.direction[2],
    ];
    let ca = dot(src.direction, tan);
    let sin2 = 1.0 - ca * ca;
    // `t⊥·(r − r′) = t⊥·perp`: `t⊥` is normal to the piece. `t̂·perp` is the same
    // number, `perp` being normal to it too.
    let across = dot(tan, perp);
    // The kernel's mean round the wire, as the hat element takes it (FND-524).
    let p2 = dot(perp, perp);
    let p = p2.sqrt();
    let outside = (ax.abs() - h).max(0.0);
    let s = [-h, 0.0, h]
        .into_iter()
        .map(|l| (l - ax).hypot(p))
        .fold(if outside > 0.0 { f64::INFINITY } else { p }, f64::min);
    let ring = crate::ring::Ring::beside(obs_radius, p);
    crate::ring::mean(
        ring.radius,
        p2,
        outside.hypot(p),
        s / ring.radius,
        |b, c| hat_f_n_at(h, ax, b, ca, sin2, across * (1.0 + c * ring.shrink), k),
    )
}

/// `[w K]` over the ends of a piece that `at` marks, for unit weights at its start, midpoint
/// and end (FND-547), at the observation point `r`.
///
/// [`hat_f_n`] is a share of the divergence of the vector potential. That is the potential
/// of the charge, `∫ w′ K`, less `[w K]` of every piece: nothing where the pieces that meet
/// have one kernel, by Kirchhoff's law, and `I·(K₁ − K₂)` at a bend, whose two lines have
/// one each ([`crate::ring::Ring`]). Added at every node but a free end and one that runs
/// straight on ([`crate::hallen_session::CornerSource::ends`]), for every section, those
/// parallel to the piece too. An observer on the piece's own section is on its line: a bend
/// too small to be seen puts it a fraction of a radius off, and the ring is taken whole
/// there, as it is on the line.
pub(crate) fn run_end_terms(
    r: [f64; 3],
    src: &Segment,
    Share { ends, own, .. }: Share,
    k: f64,
    obs_radius: f64,
) -> [Complex64; 3] {
    let h = 0.5 * src.length;
    let rel = dist(r, src.midpoint);
    let ax = dot(rel, src.direction);
    let perp = [0, 1, 2].map(|i| rel[i] - ax * src.direction[i]);
    let p2 = dot(perp, perp);
    let beside = if own { 0.0 } else { p2.sqrt() };
    let ring = crate::ring::Ring::beside(obs_radius, beside).radius;
    let end = |z: f64| {
        let d = z.hypot(p2.sqrt());
        crate::ring::mean(ring, p2, d, d / ring, |b, _| [green(z.hypot(b), k)])[0]
    };
    let mut out = [Complex64::new(0.0, 0.0); 3];
    if ends[0] {
        out[0] = -end(ax + h);
    }
    if ends[1] {
        out[2] = end(ax - h);
    }
    out
}

/// [`hat_f_n`] at one angle round the wire: `R² = (l − ax)² + b²`.
fn hat_f_n_at(h: f64, ax: f64, b: f64, ca: f64, sin2: f64, across: f64, k: f64) -> [Complex64; 3] {
    let g_start = green((-h - ax).hypot(b), k);
    let g_end = green((h - ax).hypot(b), k);
    // ∫ G over each half, over the half's length: the slope of a unit weight is ±1/h.
    let int_g = [(-h, 0.0), (0.0, h)]
        .map(|(l0, l1)| crate::hat_elem::half_piece(l0, l1, 1.0, 0.0, ax, b, k) / h);
    let mut out = [
        sin2 * (g_start - int_g[0]),
        sin2 * (int_g[0] - int_g[1]),
        sin2 * (int_g[1] - g_end),
    ];
    if ca.abs() > 1e-12 {
        let [(p0, p1), (q0, q1)] =
            [(-h, 0.0), (0.0, h)].map(|(l0, l1)| green_prime_over_r_moments(l0, l1, ax, b, k));
        // Unit weights: start −l/h on the first half, end l/h on the second, the
        // midpoint 1 less those.
        let start = -p1 / h;
        let end = q1 / h;
        let whole = p0 + q0;
        for (slot, m) in out.iter_mut().zip([start, whole - start - end, end]) {
            *slot -= ca * across * m;
        }
    }
    out
}

/// A piece's corner term for the weights `w` from its unit values ([`hat_f_n`]).
pub(crate) fn weighted(unit: &[Complex64; 3], w: [f64; 3]) -> Complex64 {
    unit[0] * w[0] + unit[1] * w[1] + unit[2] * w[2]
}

/// `(∫ G′(R)/R dl, ∫ l·G′(R)/R dl)` over `[l0, l1]`, `R = √((l − ax)² + b²)`.
///
/// `G′(R)/R = −(1 + jkR)e^{−jkR}/R³ = −[1/R³ + (k²/2)/R − jk³/3 − (k⁴/8)R + …]`. Near
/// the piece the three terms that are not smooth there are integrated in closed form
/// and the 8-point rule sees the remainder, as in [`crate::hat_elem::half_piece`]; far
/// from it the rule takes the integrand whole, by the same switch.
fn green_prime_over_r_moments(l0: f64, l1: f64, ax: f64, b: f64, k: f64) -> (Complex64, Complex64) {
    let hh = 0.5 * (l1 - l0);
    let lc = 0.5 * (l0 + l1);
    let far = (lc - ax).hypot(b) >= crate::hat_elem::FAR_PANEL_RATIO * hh;
    let (k2, k4) = (0.5 * k * k, 0.125 * k * k * k * k);
    let mut m0 = Complex64::new(0.0, 0.0);
    let mut m1 = Complex64::new(0.0, 0.0);
    for &(x, w) in &GL8 {
        let l = lc + x * hh;
        let r = (l - ax).hypot(b);
        let mut v = green_prime(r, k) / r;
        if !far {
            v += 1.0 / (r * r * r) + k2 / r - k4 * r;
        }
        m0 += w * v;
        m1 += w * v * l;
    }
    m0 *= hh;
    m1 *= hh;
    if !far {
        let (u0, u1) = (l0 - ax, l1 - ax);
        let (r0, r1) = (u0.hypot(b), u1.hypot(b));
        let (a0, a1) = ((u0 / b).asinh(), (u1 / b).asinh());
        // ∫ du/R³ = u/(b²R), written so that two ends on one side of the foot do not
        // cancel: u/(b²R) = sgn(u)·[1/b² − 1/(R(R + |u|))].
        let tail = |u: f64, r: f64| u.signum() / (r * (r + u.abs()));
        let sides = if u0.signum() == u1.signum() {
            0.0
        } else {
            (u1.signum() - u0.signum()) / (b * b)
        };
        let inv_r3 = sides - (tail(u1, r1) - tail(u0, r0));
        let inv_r = a1 - a0;
        let r_int = 0.5 * ((u1 * r1 + b * b * a1) - (u0 * r0 + b * b * a0));
        // The same three with the weight u = l − ax.
        let u_inv_r3 = 1.0 / r0 - 1.0 / r1;
        let u_inv_r = r1 - r0;
        let u_r = (r1 * r1 * r1 - r0 * r0 * r0) / 3.0;
        let c0 = inv_r3 + k2 * inv_r - k4 * r_int;
        let c1 = u_inv_r3 + k2 * u_inv_r - k4 * u_r;
        m0 -= c0;
        m1 -= c1 + ax * c0;
    }
    (m0, m1)
}

/// `∫_{from}^{to} g(s) ds` along a section, with the integrand's width-`a` peaks
/// at either end resolved: each half of the interval is mapped by
/// `u = a·sinh t` toward its end, then integrated with composite 8-point
/// Gauss–Legendre. `to < from` gives the signed (negated) integral.
pub(crate) fn graded(from: f64, to: f64, a: f64, g: impl Fn(f64) -> Complex64) -> Complex64 {
    const PANELS: usize = 12;
    let (lo, hi, sgn) = if to >= from {
        (from, to, 1.0)
    } else {
        (to, from, -1.0)
    };
    let len = hi - lo;
    if len <= 0.0 {
        return Complex64::new(0.0, 0.0);
    }
    let half_len = len / 2.0;
    let tmax = (half_len / a).asinh();
    let mut total = Complex64::new(0.0, 0.0);
    // Two halves, each graded toward its own end: u measured inward from that end.
    for (end, dir) in [(lo, 1.0), (hi, -1.0)] {
        let dt = tmax / PANELS as f64;
        for p in 0..PANELS {
            let (t0, t1) = (p as f64 * dt, (p + 1) as f64 * dt);
            let (mid, hw) = ((t0 + t1) / 2.0, (t1 - t0) / 2.0);
            for &(x, w) in &GL8 {
                let t = mid + hw * x;
                let u = a * t.sinh();
                total += w * hw * a * t.cosh() * g(end + dir * u);
            }
        }
    }
    sgn * total
}

/// [`graded`] with the interval also split at `breaks`: each piece is graded
/// toward both of its ends. The integrand peaks wherever a source segment's
/// endpoint comes close to the section, which for a source on another wire (or
/// an image) can be anywhere along it, not only at the section's own nodes. A
/// crossing 5 cm apart left its peak inside one wide panel and broke the
/// crossing's antisymmetry (FND-162 stage 4 design review). The sinh grading is
/// logarithmic from `a` upward, so it resolves any peak width at a breakpoint.
pub(crate) fn graded_breaks(
    from: f64,
    to: f64,
    a: f64,
    breaks: &[f64],
    g: impl Fn(f64) -> Complex64,
) -> Complex64 {
    let (lo, hi, sgn) = if to >= from {
        (from, to, 1.0)
    } else {
        (to, from, -1.0)
    };
    let mut cuts: Vec<f64> = breaks
        .iter()
        .copied()
        .filter(|&b| b > lo + a && b < hi - a)
        .collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|x, y| (*x - *y).abs() <= a);
    let mut edges = Vec::with_capacity(cuts.len() + 2);
    edges.push(lo);
    edges.extend(cuts);
    edges.push(hi);
    let total: Complex64 = edges.windows(2).map(|w| graded(w[0], w[1], a, &g)).sum();
    sgn * total
}

/// Where along a section a source segment's endpoints fall, as arc lengths `s`:
/// the projection of each endpoint onto the line through `pt` (at `s_ref`) with
/// direction `tan`, kept only when the endpoint lies within `near` of that line.
/// Those are the integrand's interior peaks ([`graded_breaks`]).
pub(crate) fn source_breaks(
    s_ref: f64,
    pt: [f64; 3],
    tan: [f64; 3],
    src: &Segment,
    near: f64,
) -> [Option<f64>; 2] {
    let at = |p: [f64; 3]| {
        let d = dist(p, pt);
        let along = dot(d, tan);
        let perp2 = (dot(d, d) - along * along).max(0.0);
        (perp2 < near * near).then_some(s_ref + along)
    };
    [at(src.start), at(src.end)]
}

/// Where along a section the INSIDE of a source segment comes nearest to its line, as an
/// arc length `s`, if within `near` of it (FND-531): the integrand's peak where a wire
/// crosses close by with both ends far off. It is `gap/sin` of the crossing angle wide.
/// With it the foot of the segment's middle, where the hat has its kink: up to
/// 1e-6 of an impedance at 1 to 3 degrees.
fn crossing_break(
    s_ref: f64,
    pt: [f64; 3],
    tan: [f64; 3],
    src: &Segment,
    near: f64,
) -> Option<[f64; 2]> {
    let e = src.direction;
    let m = [
        src.midpoint[0] - pt[0],
        src.midpoint[1] - pt[1],
        src.midpoint[2] - pt[2],
    ];
    let (along_tan, along_e, c) = (dot(m, tan), dot(m, e), dot(tan, e));
    let sin2 = 1.0 - c * c;
    if sin2 < 1e-9 {
        // Parallel: no nearest point, and no transverse term to have a peak. In the linear
        // basis a source between 4.5e-6 and 3.2e-5 rad has one, as small as that angle, and
        // is integrated without a break here.
        return None;
    }
    let l = (c * along_tan - along_e) / sin2;
    if l.abs() >= 0.5 * src.length * (1.0 - 1e-9) {
        // Nearest at an end, as at every bend but for rounding: `source_breaks` has it.
        return None;
    }
    let s = along_tan + c * l;
    let gap = dist(
        [m[0] + l * e[0], m[1] + l * e[1], m[2] + l * e[2]],
        [s * tan[0], s * tan[1], s * tan[2]],
    );
    (dot(gap, gap) < near * near).then_some([s_ref + s, s_ref + along_tan])
}

/// Where a section's corner integrals are measured from (FND-456): the
/// reference node at arc length `s_ref` and point `pt`, the tangent `tan`, the
/// side `dir` (±1) on which the section lies (`s = s_ref + dir·t`, `t ≥ 0`),
/// the far node at `t_far`, and the section length's tenth `near` that
/// [`source_breaks`] keeps endpoints within.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SectionFrame {
    pub s_ref: f64,
    pub pt: [f64; 3],
    pub tan: [f64; 3],
    pub dir: f64,
    pub t_far: f64,
    pub near: f64,
}

/// The running corner integrals of one source along one section (FND-456):
/// `(C(t), S(t)) = (∫₀ᵗ f_n cos kt′ dt′, ∫₀ᵗ f_n sin kt′ dt′)`, `t` measured
/// from the section's reference node, at every `targets[i]` (in that order;
/// each `≥ 0`). One pass serves every target, where the per-row form
/// ([`graded_breaks`] from `s_ref` to each row) integrated each from scratch;
/// [`cos_kernel`] and [`sin_kernel`] turn a pair into a row's or a node's
/// integral.
///
/// The pass is cut at every target (carried with its index, never searched
/// for), at 0, and at the source's breakpoints inside the range. The
/// integrand's width-`a` peaks are at 0, at the far node `t_far`, and at the
/// breakpoints wherever they fall: the far node is a peak even though no target
/// reaches it, since a non-parallel source attached there (a Z, a U, a section
/// between two junctions) peaks half a segment past the last row, which the
/// per-row form's grading toward its own `s_m` happened to resolve (Fable,
/// FND-456 design review: 1e-9 without it). Every piece is at most
/// `min(λ/16, near/2)` long, so the oscillation is resolved however long the
/// section (the per-row form's 192 points were not, past about 2 λ: FND-487),
/// and a source end just outside `near` is not left inside one wide panel.
/// A piece within `len/12` of a peak takes the sinh grading toward both of its
/// ends ([`graded`]'s nodes); any other takes composite 8-point Gauss–Legendre
/// with panels no wider than half its distance to the nearest peak (at most 24
/// of them, which is what `len/12` bounds; a peak at the piece itself, `d = 0`,
/// always grades).
pub(crate) fn running_cs(
    frame: &SectionFrame,
    src: &Segment,
    k: f64,
    obs_radius: f64,
    targets: &[f64],
) -> Vec<(Complex64, Complex64)> {
    running(frame, src, k, targets, None, |r| {
        [f_n(r, frame.tan, src, k, obs_radius)]
    })
    .into_iter()
    .map(|[pair]| pair)
    .collect()
}

/// What a source piece gives to a section's transverse term.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Share {
    /// [`hat_f_n`]: it lies at an angle to the section.
    pub(crate) acts: bool,
    /// [`run_end_terms`] at its start and its end.
    pub(crate) ends: [bool; 2],
    /// It is one of the section's own pieces.
    pub(crate) own: bool,
}

/// [`running_cs`] of [`hat_f_n`] and of [`run_end_terms`], as `share` says:
/// at every target the pair of a unit weight at the source piece's start, midpoint and end
/// (FND-504/505, PR 8), so one pass per source piece serves the two or three columns that
/// cover it.
pub(crate) fn running_hat_cs(
    frame: &SectionFrame,
    src: &Segment,
    k: f64,
    obs_radius: f64,
    targets: &[f64],
    share: Share,
) -> Vec<[(Complex64, Complex64); 3]> {
    running(frame, src, k, targets, Some(obs_radius), |r| {
        let mut unit = [Complex64::new(0.0, 0.0); 3];
        if share.acts {
            unit = hat_f_n(r, frame.tan, src, k, obs_radius);
        }
        if share.ends != [false; 2] {
            for (u, e) in unit
                .iter_mut()
                .zip(run_end_terms(r, src, share, k, obs_radius))
            {
                *u += e;
            }
        }
        unit
    })
}

/// Where along the section, as `t`, the line of `src` is two radii `a` off: the ring ends
/// there ([`crate::ring::Ring`]) as `(2 − x)^(3/2)`, which moved a current by 6e-9 between
/// two spellings of one loop while no panel ended at it.
fn ring_ends(frame: &SectionFrame, src: &Segment, a: f64) -> [Option<f64>; 2] {
    let u = frame.tan.map(|x| frame.dir * x);
    let m = dist(frame.pt, src.midpoint);
    let (c, l) = (dot(u, src.direction), dot(m, src.direction));
    // The distance's square is `|q + t·v|²`.
    let v = [0, 1, 2].map(|i| u[i] - c * src.direction[i]);
    let q = [0, 1, 2].map(|i| m[i] - l * src.direction[i]);
    let (vv, qv) = (dot(v, v), dot(q, v));
    let square = qv * qv - vv * (dot(q, q) - 4.0 * a * a);
    // Parallel, or never as near.
    if vv < 1e-18 || square <= 0.0 {
        return [None; 2];
    }
    [-1.0, 1.0].map(|side| Some((side * square.sqrt() - qv) / vv))
}

/// The pass of [`running_cs`], for `N` integrands taken at the same nodes. `ring`: they are
/// means round a wire of that radius, which grow as a logarithm toward a peak
/// ([`crate::ring`]), where the reduced kernel's are smooth within a radius of it.
fn running<const N: usize>(
    frame: &SectionFrame,
    src: &Segment,
    k: f64,
    targets: &[f64],
    ring: Option<f64>,
    f: impl Fn([f64; 3]) -> [Complex64; N],
) -> Vec<[(Complex64, Complex64); N]> {
    let log = ring.is_some();
    let zero = Complex64::new(0.0, 0.0);
    let a = src.radius;
    let SectionFrame {
        s_ref,
        pt,
        tan,
        dir,
        t_far,
        near,
    } = *frame;
    let ring_ends = ring.map_or([None; 2], |a| ring_ends(frame, src, a));
    let mut breaks: Vec<f64> = source_breaks(s_ref, pt, tan, src, near)
        .into_iter()
        .flatten()
        // The pulse basis has no use for it: it sums a piece as eight points, each with a
        // peak of its own beside a crossing wire.
        .chain(
            log.then(|| crossing_break(s_ref, pt, tan, src, near))
                .flatten()
                .into_iter()
                .flatten(),
        )
        .map(|b| dir * (b - s_ref))
        .chain(ring_ends.into_iter().flatten())
        .collect();
    let t_end = targets.iter().copied().fold(0.0, f64::max);
    // The linear basis: how far the source is from the whole range, at the least. A far one
    // has no peak at the range's ends, and its own distance sets the panels (FND-575). Its
    // ring has its ends all the same: they lie by the source's line, not by the source.
    let far = log.then(|| {
        let middle = [0, 1, 2].map(|i| pt[i] + 0.5 * dir * t_end * tan[i]);
        let d = dist(middle, src.midpoint);
        dot(d, d).sqrt() - 0.5 * (t_end + src.length)
    });
    let far = far.filter(|&gap| gap > 2.0 * near);
    // Halfway between the ring's ends the source's line is nearest, and where it meets the
    // axis the integrand is not smooth: too little to see where the ends are many ranges apart, as
    // at every joint of a wire with rounded coordinates.
    if let [Some(from), Some(to)] = ring_ends {
        if to - from < 20.0 * t_end {
            breaks.push(0.5 * (from + to));
        }
    }
    let mut peaks = if far.is_some() {
        vec![]
    } else {
        vec![0.0, t_far]
    };
    peaks.extend(&breaks);
    // Cuts: 0, every target with its index, every breakpoint inside the range.
    let mut cuts: Vec<(f64, Option<usize>)> = Vec::with_capacity(targets.len() + 4);
    cuts.push((0.0, None));
    cuts.extend(targets.iter().enumerate().map(|(i, &t)| (t, Some(i))));
    cuts.extend(
        breaks
            .iter()
            .copied()
            .filter(|&b| b > 0.0 && b < t_end)
            .map(|b| (b, None)),
    );
    cuts.sort_by(|x, y| x.0.total_cmp(&y.0));
    let lambda = 2.0 * std::f64::consts::PI / k;
    let h_max = (lambda / 16.0).min(far.unwrap_or(near) / 2.0);
    let g = |t: f64| {
        let r = [
            pt[0] + dir * t * tan[0],
            pt[1] + dir * t * tan[1],
            pt[2] + dir * t * tan[2],
        ];
        f(r)
    };
    let mut pairs = [(zero, zero); N];
    let mut out = vec![pairs; targets.len()];
    let mut prev = 0.0;
    // Two cuts at one point but for rounding (the far node and the end of the piece that
    // starts there) leave a sliver. The mean round the wire pays hundreds of angles at each
    // of its nodes, and it holds nothing: it is left to the piece after it.
    let sliver = if log {
        crate::ring::ZERO * a + 16.0 * f64::EPSILON * t_far.abs()
    } else {
        0.0
    };
    for &(t, idx) in &cuts {
        if t - prev > sliver {
            let len = t - prev;
            let parts = (len / h_max).ceil().max(1.0) as usize;
            let step = len / parts as f64;
            for q in 0..parts {
                let lo = prev + q as f64 * step;
                let hi = if q + 1 == parts { t } else { lo + step };
                piece(lo, hi, a, log, &peaks, &mut |x: f64, w: f64| {
                    let (sn, cs) = (k * x).sin_cos();
                    for ((c, s), v) in pairs.iter_mut().zip(g(x)) {
                        let v = v * w;
                        *c += v * cs;
                        *s += v * sn;
                    }
                });
            }
            prev = t;
        }
        if let Some(i) = idx {
            out[i] = pairs;
        }
    }
    out
}

/// One piece of [`running_cs`]: graded toward both ends when a peak lies
/// within `len/12` of it, else uniform panels no wider than half the distance.
fn piece(lo: f64, hi: f64, a: f64, log: bool, peaks: &[f64], add: &mut impl FnMut(f64, f64)) {
    let len = hi - lo;
    let d = peaks
        .iter()
        .map(|&p| {
            if p < lo {
                lo - p
            } else if p > hi {
                p - hi
            } else {
                0.0
            }
        })
        .fold(f64::INFINITY, f64::min);
    if len > 12.0 * d {
        graded_nodes(lo, hi, a, log, add);
        return;
    }
    let panels = (len / (d / 2.0)).ceil().max(1.0) as usize;
    let w = len / panels as f64;
    for p in 0..panels {
        let mid = lo + (p as f64 + 0.5) * w;
        for &(x, gw) in &GL8 {
            add(mid + 0.5 * w * x, gw * 0.5 * w);
        }
    }
}

/// The nodes and weights [`graded`] integrates `[lo, hi]` with: each half
/// mapped by `u = a·sinh t` toward its own end, 12 panels of 8-point
/// Gauss–Legendre. With `log` the panel at each end is taken in `t = dt·y⁵`, `y` in two
/// halves, which leaves `y⁴ ln y` of a logarithm there.
fn graded_nodes(lo: f64, hi: f64, a: f64, log: bool, add: &mut impl FnMut(f64, f64)) {
    const PANELS: usize = 12;
    let half_len = (hi - lo) / 2.0;
    let tmax = (half_len / a).asinh();
    let dt = tmax / PANELS as f64;
    for (end, dir) in [(lo, 1.0), (hi, -1.0)] {
        let mut at = |t: f64, w: f64| add(end + dir * a * t.sinh(), w * a * t.cosh());
        for p in 0..PANELS {
            if log && p == 0 {
                for half in [0.0, 0.5] {
                    for &(x, w) in &GL8 {
                        let y = half + 0.25 + 0.25 * x;
                        at(dt * y.powi(5), w * 0.25 * dt * 5.0 * y.powi(4));
                    }
                }
                continue;
            }
            let (t0, t1) = (p as f64 * dt, (p + 1) as f64 * dt);
            let (mid, hw) = ((t0 + t1) / 2.0, (t1 - t0) / 2.0);
            for &(x, w) in &GL8 {
                at(mid + hw * x, w * hw);
            }
        }
    }
}

/// A row's corner integral `∫_{s_ref}^{s_m} f_n(s) cos k(s_m − s) ds` from the
/// running pair at `t = dir·(s_m − s_ref)`: `cos k(s_m − s)` is even in the
/// side, the `ds = dir·dt` is not.
pub(crate) fn cos_kernel(dir: f64, t: f64, (c, s): (Complex64, Complex64), k: f64) -> Complex64 {
    let (sn, cs) = (k * t).sin_cos();
    dir * (cs * c + sn * s)
}

/// A node's `∫_{s_ref}^{σ} f_n(s) sin k(σ − s) ds` from the running pair at
/// `t = dir·(σ − s_ref)`: `sin` is odd in the side, so the two `dir`s cancel.
pub(crate) fn sin_kernel(t: f64, (c, s): (Complex64, Complex64), k: f64) -> Complex64 {
    let (sn, cs) = (k * t).sin_cos();
    sn * c - cs * s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A piece at an angle, neither the section's own nor at a bend.
    const ACTS: Share = Share {
        acts: true,
        ends: [false; 2],
        own: false,
    };
    const K: f64 = 2.0 * std::f64::consts::PI * 28.4e6 / crate::constants::C0;
    const A: f64 = 0.001;
    const H: f64 = 0.264;

    /// A source segment on the z axis ending at the node at the origin.
    fn source() -> Segment {
        Segment {
            tag: 1,
            tag_index: 10,
            wire: 1,
            abs_index: 0,
            global_index: 9,
            start: [0.0, 0.0, -H],
            end: [0.0, 0.0, 0.0],
            midpoint: [0.0, 0.0, -H / 2.0],
            direction: [0.0, 0.0, 1.0],
            length: H,
            radius: A,
            part: crate::geometry::SegmentPart::Whole,
            cut_from: 0.0,
            tapered: false,
        }
    }

    /// The tangent of a section leaving the node at `theta` from the source.
    fn tangent(theta: f64) -> [f64; 3] {
        [theta.sin(), 0.0, theta.cos()]
    }

    /// FND-575: a pass over a source far from its section takes a few panels, one over a
    /// source beside it hundreds of points: most of the time of a wire in many short sections.
    #[test]
    fn a_far_source_costs_a_pass_of_few_points() {
        let frame = SectionFrame {
            s_ref: 0.0,
            pt: [0.0; 3],
            tan: tangent(3e-5),
            dir: 1.0,
            t_far: 0.1,
            near: 0.01,
        };
        let points = |down: f64| {
            let mut src = source();
            for p in [&mut src.start, &mut src.end, &mut src.midpoint] {
                p[2] -= down;
            }
            let n = std::cell::Cell::new(0);
            let f = |_: [f64; 3]| {
                n.set(n.get() + 1);
                [Complex64::new(1.0, 0.0)]
            };
            let got = running(&frame, &src, K, &[0.05, 0.1], Some(A), f);
            // The panels cover the section: the integral of cos(kx).
            for (t, [(c, _)]) in [0.05, 0.1].into_iter().zip(got) {
                assert!((c.re - (K * t).sin() / K).abs() < 1e-14, "{down}: {c}");
            }
            n.get()
        };
        let (beside, far) = (points(0.0), points(0.05));
        println!("beside {beside}, far {far}");
        assert!(far <= 64 && beside > 200);
    }

    /// FND-575: the far pass and the graded one at the change from one to the other, against
    /// 400 even panels. The source leads away past the section's far end, 3 cm beside it: too
    /// far for its end to be a breakpoint, and no ring ends in the section, so nothing but
    /// the source's distance sets the panels. 5.4 cm off, the pass is the far one; 3 cm, not.
    #[test]
    fn a_pass_is_its_integral_on_both_sides_of_the_far_rule() {
        const T: f64 = 0.2;
        let frame = SectionFrame {
            s_ref: 0.0,
            pt: [0.0; 3],
            tan: [0.0, 0.0, 1.0],
            dir: 1.0,
            t_far: T,
            near: 0.1 * T,
        };
        for beyond in [0.045, 0.005] {
            let (mut src, dir) = (source(), tangent(0.3));
            let at = |l: f64| [l * dir[0], 0.03, T + beyond + l * dir[2]];
            (src.start, src.midpoint, src.end) = (at(0.0), at(H / 2.0), at(H));
            src.direction = dir;
            let got = running_hat_cs(&frame, &src, K, A, &[T], ACTS);
            let mut want = [(Complex64::new(0.0, 0.0), Complex64::new(0.0, 0.0)); 3];
            let half = T / 800.0;
            for panel in 0..400 {
                for &(u, w) in &GL8 {
                    let t = (2 * panel + 1) as f64 * half + u * half;
                    let (sin, cos) = (K * t).sin_cos();
                    let f = hat_f_n([0.0, 0.0, t], frame.tan, &src, K, A);
                    for ((c, s), v) in want.iter_mut().zip(f) {
                        *c += v * w * half * cos;
                        *s += v * w * half * sin;
                    }
                }
            }
            let size = want.iter().map(|w| w.0.norm()).fold(0.0, f64::max);
            let off = got[0].iter().zip(&want);
            let off = off.map(|(g, w)| (g.0 - w.0).norm().max((g.1 - w.1).norm()));
            let off = off.fold(0.0, f64::max) / size;
            println!("source {beyond} m beyond the section: {off:.1e}");
            assert!(off < 1e-10, "{beyond}: {off:e}");
        }
    }

    /// FND-575: a far source whose line meets the section's axis inside it, at one radian.
    /// There the integrand is not smooth, however far the source: the integral is cut at it and at
    /// the ring's two ends, with panels shrinking toward all three.
    #[test]
    fn a_far_sources_line_through_the_section_is_a_break() {
        const T: f64 = 0.06;
        const WIRE: f64 = 0.006;
        // So near the section's start that one end of the ring lies before it: with both
        // inside, the foot is halfway between two cuts, where panels meet anyway.
        const FOOT: f64 = 0.01;
        let frame = SectionFrame {
            s_ref: 0.0,
            pt: [0.0; 3],
            tan: [0.0, 0.0, 1.0],
            dir: 1.0,
            t_far: T,
            near: 0.1 * T,
        };
        let dir = tangent(1.0);
        for beside in [0.0, 0.5] {
            let mut src = source();
            let at = |l: f64| [l * dir[0], beside * WIRE, FOOT + l * dir[2]];
            (src.start, src.midpoint, src.end) = (at(0.05), at(0.06), at(0.07));
            (src.direction, src.length, src.radius) = (dir, 0.02, WIRE);
            let got = running_hat_cs(&frame, &src, K, WIRE, &[T], ACTS);
            let zone = WIRE * (4.0 - beside * beside).sqrt() / 1.0_f64.sin();
            let mut cuts = vec![0.0, FOOT, T];
            let mut u = 0.25 * zone;
            while u > 1e-13 {
                for p in [FOOT - zone, FOOT, FOOT + zone] {
                    cuts.extend([p - u, p, p + u]);
                }
                u *= 0.6;
            }
            cuts.retain(|t| (0.0..=T).contains(t));
            cuts.sort_by(f64::total_cmp);
            let mut want = [Complex64::new(0.0, 0.0); 3];
            for c in cuts.windows(2) {
                let (mid, half) = ((c[0] + c[1]) / 2.0, (c[1] - c[0]) / 2.0);
                for &(u, w) in &GL8 {
                    let t = mid + u * half;
                    let f = hat_f_n([0.0, 0.0, t], frame.tan, &src, K, WIRE);
                    for (c, v) in want.iter_mut().zip(f) {
                        *c += v * w * half * (K * t).cos();
                    }
                }
            }
            let size = want.iter().map(|w| w.norm()).fold(0.0, f64::max);
            let off = got[0].iter().zip(&want).map(|(g, w)| (g.0 - w).norm());
            let off = off.fold(0.0, f64::max) / size;
            println!("line {beside} radii beside the axis: {off:.1e}");
            assert!(off < 1e-9, "{beside}: {off:e}");
        }
    }

    /// The defining formula, integrated finely and graded toward both ends.
    fn f_n_reference(r: [f64; 3], tan: [f64; 3], src: &Segment) -> Complex64 {
        let reff = |p: [f64; 3]| {
            let d = dist(r, p);
            (dot(d, d) + A * A).sqrt()
        };
        let edge = green(reff(src.start), K) - green(reff(src.end), K);
        let half = src.length / 2.0;
        let along = graded(-half, half, A, |u| {
            let rp = [
                src.midpoint[0] + u * src.direction[0],
                src.midpoint[1] + u * src.direction[1],
                src.midpoint[2] + u * src.direction[2],
            ];
            let d = dist(r, rp);
            let re = (dot(d, d) + A * A).sqrt();
            green_prime(re, K) * (dot(tan, d) / re)
        });
        edge - dot(src.direction, tan) * along
    }

    /// FND-281: at a vanishing bend the term vanishes, even two radii past the
    /// node, where the source's end peaks on the scale of the radius. Integrated
    /// whole by Gauss–Legendre it read 143 there at 2e-4 rad, and 143.1 at 0.02.
    #[test]
    fn the_corner_term_vanishes_with_the_bend() {
        let src = source();
        for theta in [2e-4, 2e-2] {
            let tan = tangent(theta);
            for dist_out in [2.0 * A, 10.0 * A, H / 2.0] {
                let r = [dist_out * tan[0], 0.0, dist_out * tan[2]];
                let got = f_n(r, tan, &src, K, src.radius);
                let exact = f_n_reference(r, tan, &src);
                assert!(
                    got.norm() < 1e-2 * theta * (1.0 / A),
                    "θ = {theta}, {dist_out} m out: f_n = {got} (exact {exact})"
                );
            }
        }
    }

    /// The parallel part is taken in closed form: a segment length or more from
    /// the source, where 8 points resolve the integrand, the split equals the
    /// formula.
    #[test]
    fn the_split_corner_term_is_the_formula() {
        let src = source();
        for theta in [0.3, 1.0, std::f64::consts::FRAC_PI_2, 2.5] {
            let tan = tangent(theta);
            for dist_out in [H, 2.0 * H] {
                let r = [dist_out * tan[0], 0.0, dist_out * tan[2]];
                let got = f_n(r, tan, &src, K, src.radius);
                let want = f_n_reference(r, tan, &src);
                assert!(
                    (got - want).norm() < 1e-5 * want.norm() + 1e-9,
                    "θ = {theta}, {dist_out} m out: {got} against {want}"
                );
            }
        }
    }

    /// The hat corner element (FND-504/505, PR 8 spec §10 A3) against an independent
    /// reference: 400 Gauss–Legendre points per panel on the defining line of
    /// [`hat_f_n`], the weight and the vector taken as they stand there (no split, no
    /// closed form, no near/far switch), the piece cut at its midpoint and at the foot
    /// of the perpendicular, `l − ax = b·sinh t`.
    mod hat {
        use super::*;
        use std::f64::consts::PI;

        const F: f64 = 14.0e6;
        const DELTA: f64 = 0.9734;
        const TOL: f64 = 1e-9;
        const WEIGHTS: [[f64; 3]; 5] = [
            [0.0, 1.0, 0.75],
            [0.2, 1.0, 0.9],
            [0.0, 0.0, 0.5],
            [0.5, 0.0, 0.0],
            [1.0, 1.0, 1.0],
        ];

        fn k() -> f64 {
            2.0 * PI * F / crate::constants::C0
        }

        fn gauss_legendre(n: usize) -> Vec<(f64, f64)> {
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
            (0..n)
                .map(|i| {
                    let mut t = -(PI * (i as f64 + 0.75) / (n as f64 + 0.5)).cos();
                    for _ in 0..100 {
                        let (p, dp) = legendre(t);
                        t -= p / dp;
                        if (p / dp).abs() < 1e-16 {
                            break;
                        }
                    }
                    let (_, dp) = legendre(t);
                    (t, 2.0 / ((1.0 - t * t) * dp * dp))
                })
                .collect()
        }

        /// The source: a piece of `length` along z whose end is the node at the origin.
        fn piece(length: f64, radius: f64) -> Segment {
            Segment {
                start: [0.0, 0.0, -length],
                midpoint: [0.0, 0.0, -length / 2.0],
                length,
                radius,
                ..source()
            }
        }

        fn reference(
            rule: &[(f64, f64)],
            r: [f64; 3],
            tan: [f64; 3],
            src: &Segment,
            a: f64,
            w: [f64; 3],
        ) -> Complex64 {
            let h = src.length / 2.0;
            let e = src.direction;
            let ca = e[0] * tan[0] + e[1] * tan[1] + e[2] * tan[2];
            let v = [e[0] - ca * tan[0], e[1] - ca * tan[1], e[2] - ca * tan[2]];
            let m: Vec<f64> = (0..3).map(|i| r[i] - src.midpoint[i]).collect();
            let ax = m[0] * e[0] + m[1] * e[1] + m[2] * e[2];
            let p2: f64 = (0..3).map(|i| (m[i] - ax * e[i]).powi(2)).sum();
            let b = p2.sqrt().max(1e-3 * a);
            let kernel = crate::ring::reference::Beside::new(a, p2.sqrt());
            let mut total = Complex64::new(0.0, 0.0);
            for (half, slope) in [
                ((-h, 0.0), (w[1] - w[0]) / h),
                ((0.0, h), (w[2] - w[1]) / h),
            ] {
                total += crate::ring::reference::from_the_foot(rule, half, ax, b, |l, u| {
                    // v·∇K, with r − r′ by the foot, which `l` rounds away.
                    let side = if l < ax { u } else { -u };
                    let d = [0, 1, 2].map(|i| m[i] - ax * e[i] + side * e[i]);
                    (w[1] + slope * l) * kernel.slope(d, e, v, k())
                });
            }
            total
        }

        /// (what, observer, tangent, source, radius) of the spec's run 7: two pieces at
        /// 20°, 75°, 130° (and 90°, where cos α is 0), 2 radii to 3 lengths apart.
        type Case = (String, [f64; 3], [f64; 3], Segment, f64);

        fn cases() -> Vec<Case> {
            let mut out = Vec::new();
            for deg in [20.0_f64, 75.0, 90.0, 130.0] {
                let tan = tangent(deg.to_radians());
                for a in [1e-4, 1e-3, 1e-2] {
                    for length in [DELTA, DELTA / 81.0] {
                        for d in [
                            2.0 * a,
                            10.0 * a,
                            0.25 * length,
                            0.5 * length,
                            length,
                            3.0 * length,
                        ] {
                            out.push((
                                format!("{deg}°, a = {a}, L = {length:.4}, {d:.4} m out"),
                                [d * tan[0], 0.0, d * tan[2]],
                                tan,
                                piece(length, a),
                                a,
                            ));
                        }
                    }
                }
            }
            out
        }

        #[test]
        fn hat_corner_element_matches_the_reference() {
            let (rule, half) = (gauss_legendre(400), gauss_legendre(200));
            let mut worst = (0.0, String::new());
            for (what, r, tan, src, a) in cases() {
                let unit = hat_f_n(r, tan, &src, k(), a);
                for w in WEIGHTS {
                    let want = reference(&rule, r, tan, &src, a, w);
                    let coarser = reference(&half, r, tan, &src, a, w);
                    assert!(
                        (coarser - want).norm() <= 1e-11 * want.norm(),
                        "{what}, {w:?}: the reference is not converged"
                    );
                    let e = (weighted(&unit, w) - want).norm() / want.norm();
                    if e > worst.0 {
                        worst = (e, format!("{what}, w {w:?}"));
                    }
                    assert!(e <= TOL, "{what}, w {w:?}: rel {e:.2e}");
                }
            }
            println!(
                "A3 hat corner element: worst {:.2e} on {}",
                worst.0, worst.1
            );
        }

        /// Flat weights are [`f_n`], to rounding where its 8 points resolve the
        /// piece; nearer the node `f_n` is the one that is off, by the amount printed
        /// (FND-513).
        #[test]
        fn flat_weights_are_f_n_where_its_eight_points_are_converged() {
            let (mut apart, mut near) = (0.0_f64, 0.0_f64);
            for (what, r, tan, src, a) in cases() {
                // The closed forms with the reduced kernel `f_n` has, `b² = p² + a²`.
                let m = dist(r, src.midpoint);
                let (ax, ca) = (dot(m, src.direction), dot(src.direction, tan));
                let b = (dot(m, m) - ax * ax + a * a).sqrt();
                let h = src.length / 2.0;
                let across = dot(tan, m) - ax * ca;
                let unit = hat_f_n_at(h, ax, b, ca, 1.0 - ca * ca, across, k());
                let flat = weighted(&unit, [1.0; 3]);
                let pulse = f_n(r, tan, &src, k(), a);
                let e = (flat - pulse).norm() / pulse.norm();
                let d = dot(r, r).sqrt();
                if d >= 3.0 * src.length {
                    apart = apart.max(e);
                    assert!(e <= 1e-12, "{what}: rel {e:.2e}");
                } else {
                    near = near.max(e);
                }
            }
            println!("A3 flat weights against f_n: {apart:.2e} at 3 lengths; {near:.2e} nearer");
        }

        #[test]
        fn a_parallel_piece_gives_zero() {
            for tan in [[0.0, 0.0, 1.0], [0.0, 0.0, -1.0]] {
                for r in [[0.0, 0.0, 0.002], [0.05, 0.0, -0.3], [0.0, 0.0, 2.0]] {
                    let unit = hat_f_n(r, tan, &piece(DELTA, 1e-3), k(), 1e-3);
                    assert_eq!(unit, [Complex64::new(0.0, 0.0); 3], "{tan:?} {r:?}");
                }
            }
        }

        /// FND-281's test, for the hat: the term vanishes as sin α. The ring's shrinking
        /// adds `(1 − 2/π)/2 · sin α/a` on the line; the most here is 0.030 `θ/a`, two radii out.
        #[test]
        fn the_hat_corner_term_vanishes_with_the_bend() {
            let src = source();
            for theta in [2e-4, 2e-2] {
                let tan = tangent(theta);
                for dist_out in [2.0 * A, 10.0 * A, H / 2.0] {
                    let r = [dist_out * tan[0], 0.0, dist_out * tan[2]];
                    let unit = hat_f_n(r, tan, &src, K, src.radius);
                    for w in WEIGHTS {
                        let got = weighted(&unit, w);
                        assert!(
                            got.norm() < 4e-2 * theta * (1.0 / A),
                            "θ = {theta}, {dist_out} m out, w {w:?}: {got}"
                        );
                    }
                }
            }
        }
    }

    /// FND-456: a section on the x axis from arc length `S_REF` (the node at the
    /// origin) to `len`, `n` equal segments, and sources around it.
    mod running {
        use super::*;

        const F: f64 = 14.0e6;
        const S_REF: f64 = 3.7;

        fn k() -> f64 {
            2.0 * std::f64::consts::PI * F / crate::constants::C0
        }

        fn seg(start: [f64; 3], end: [f64; 3], radius: f64) -> Segment {
            let d = dist(end, start);
            let length = dot(d, d).sqrt();
            Segment {
                tag: 9,
                tag_index: 1,
                wire: 9,
                abs_index: 0,
                global_index: 0,
                start,
                end,
                midpoint: [
                    (start[0] + end[0]) / 2.0,
                    (start[1] + end[1]) / 2.0,
                    (start[2] + end[2]) / 2.0,
                ],
                direction: [d[0] / length, d[1] / length, d[2] / length],
                length,
                radius,
                part: crate::geometry::SegmentPart::Whole,
                cut_from: 0.0,
                tapered: false,
            }
        }

        /// A section of `n` segments over `[0, len]` on the x axis, referenced
        /// at its start (`dir = 1`) or its end (`dir = −1`): the frame and the
        /// rows' `t`.
        fn section(len: f64, n: usize, dir: f64) -> (SectionFrame, Vec<f64>) {
            let h = len / n as f64;
            let pt = if dir > 0.0 {
                [0.0, 0.0, 0.0]
            } else {
                [len, 0.0, 0.0]
            };
            let frame = SectionFrame {
                s_ref: S_REF,
                pt,
                tan: [1.0, 0.0, 0.0],
                dir,
                t_far: len,
                near: 0.1 * len,
            };
            let rows = (0..n).map(|i| (i as f64 + 0.5) * h).collect();
            (frame, rows)
        }

        /// A target one rounding past the end of the piece that starts at the far node is no
        /// piece of its own: a closed square of 20 segments took ten times as long for it.
        #[test]
        fn a_sliver_between_two_cuts_costs_the_hat_nothing() {
            let far = 5.3_f64;
            let src = seg([far, 0.0, 0.0], [far, 1.0, 0.0], 1e-3);
            let frame = SectionFrame {
                s_ref: 0.0,
                pt: [0.0; 3],
                tan: [1.0, 0.0, 0.0],
                dir: 1.0,
                t_far: far,
                near: 0.1 * far,
            };
            let run = |target: f64| {
                let count = std::cell::Cell::new(0);
                let out = running(&frame, &src, k(), &[target], Some(src.radius), |r| {
                    count.set(count.get() + 1);
                    hat_f_n(r, frame.tan, &src, k(), 1e-3)
                });
                (count.get(), out[0][0].0)
            };
            let (n, z) = run(far);
            let (n1, z1) = run(far.next_up());
            assert_eq!(n, n1);
            assert!((z - z1).norm() <= 1e-12 * z.norm(), "{z} {z1}");
        }

        /// Every source's peaks along the section in `t`: the reference node,
        /// the far node, and its endpoints within `near` of the line.
        fn peaks(frame: &SectionFrame, src: &Segment) -> Vec<f64> {
            let mut p = vec![0.0, frame.t_far];
            for b in source_breaks(frame.s_ref, frame.pt, frame.tan, src, frame.near)
                .into_iter()
                .flatten()
            {
                p.push(frame.dir * (b - frame.s_ref));
            }
            p
        }

        /// The point of the section nearest to a source, by bisection of a convex distance
        /// and not by the formula under test.
        fn nearest(frame: &SectionFrame, src: &Segment) -> f64 {
            let away = |t: f64| {
                let r: [f64; 3] = std::array::from_fn(|i| {
                    frame.pt[i] + frame.dir * t * frame.tan[i] - src.start[i]
                });
                let l = dot(r, src.direction).clamp(0.0, src.length);
                let q: [f64; 3] = std::array::from_fn(|i| r[i] - l * src.direction[i]);
                dot(q, q)
            };
            let (mut lo, mut hi) = (0.0, frame.t_far);
            for _ in 0..200 {
                let (x, y) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
                if away(x) < away(y) {
                    hi = y;
                } else {
                    lo = x;
                }
            }
            0.5 * (lo + hi)
        }

        /// `∫₀^tm f(t)·kernel(k(tm − t)) dt` with panels that double away from the nearest point and
        /// from the feet of the piece's middle, where the hat has its kink, and ends.
        fn doubling(
            frame: &SectionFrame,
            src: &Segment,
            tm: f64,
            kernel: impl Fn(f64) -> f64,
            f: impl Fn([f64; 3]) -> Complex64,
        ) -> Complex64 {
            let mid: [f64; 3] = std::array::from_fn(|i| src.midpoint[i] - frame.pt[i]);
            let mut cuts = vec![0.0, tm];
            let foot = frame.dir * dot(mid, frame.tan);
            let end = 0.5 * src.length * dot(src.direction, frame.tan);
            for c in [nearest(frame, src), foot, foot - end, foot + end] {
                cuts.push(c);
                for e in -24..15 {
                    let u = src.radius * 2f64.powi(e);
                    cuts.extend([c - u, c + u]);
                }
            }
            let along = frame.tan.map(|x| frame.dir * x);
            cuts.extend(crate::ring::reference::ring_cuts(
                frame.pt, along, src, src.radius,
            ));
            cuts.retain(|t| (0.0..=tm).contains(t));
            cuts.sort_by(f64::total_cmp);
            let mut total = Complex64::new(0.0, 0.0);
            for w in cuts.windows(2) {
                let hw = 0.25 * (w[1] - w[0]);
                for mid in [w[0] + hw, w[1] - hw] {
                    for &(x, wt) in &GL8 {
                        let t = mid + hw * x;
                        let r = std::array::from_fn(|i| frame.pt[i] + frame.dir * t * frame.tan[i]);
                        total += wt * hw * kernel(k() * (tm - t)) * f(r);
                    }
                }
            }
            frame.dir * total
        }

        /// FND-531: a piece that crosses close beside the section away from its own middle,
        /// its ends far off, at 90, 60 and 5 degrees, 2 radii away between two rows and 30 at
        /// one, from both ends of the section.
        #[test]
        fn a_piece_crossing_beside_a_section_is_the_reference_integral() {
            let k = k();
            let len = 0.33 * 2.0 * std::f64::consts::PI / k;
            let n = 7;
            for deg in [90.0_f64, 60.0, 5.0] {
                for dir in [1.0, -1.0] {
                    let (frame, mut ts) = section(len, n, dir);
                    ts.push(frame.t_far);
                    for (gap, at) in [(2.0 * A, 0.43 * len), (-30.0 * A, 3.5 * len / n as f64)] {
                        let (sn, cs) = deg.to_radians().sin_cos();
                        let half = 0.4 * len;
                        let end = |l: f64| [at + cs * l, sn * l, gap];
                        // Nearest at 0.6 of the half from its middle.
                        let src = seg(end(-0.4 * half), end(1.6 * half), A);
                        let got = running_hat_cs(&frame, &src, k, A, &ts, ACTS);
                        let w = [0.2, 1.0, 0.9];
                        let f = |r| weighted(&hat_f_n(r, frame.tan, &src, k, A), w);
                        let (mut err, mut peak) = (0.0_f64, 0.0_f64);
                        for (&t, pair) in ts.iter().zip(&got) {
                            let want = doubling(&frame, &src, t, f64::cos, f);
                            let v = weighted(&pair.map(|p| cos_kernel(dir, t, p, k)), w);
                            err = err.max((v - want).norm());
                            peak = peak.max(want.norm());
                        }
                        println!("{deg} degrees, dir {dir}, gap {gap}: {:.2e}", err / peak);
                        assert!(err < 1e-10 * peak, "{deg} degrees: {:e}", err / peak);
                    }
                }
            }
        }

        /// The row integral `∫_{s_ref}^{s_m} f_n cos k(s_m − s) ds`, formed
        /// independently of [`running_cs`]: cut at every peak inside, each
        /// piece split into at least 64 sub-pieces no longer than λ/32, each
        /// graded toward both its ends ([`graded`]).
        fn reference(frame: &SectionFrame, src: &Segment, tm: f64, obs: f64) -> Complex64 {
            let k = k();
            reference_of(frame, src, tm, f64::cos, |r| f_n(r, frame.tan, src, k, obs))
        }

        /// [`reference`] for any integrand `f` under the kernel `kernel(k(s_m − s))`.
        fn reference_of(
            frame: &SectionFrame,
            src: &Segment,
            tm: f64,
            kernel: impl Fn(f64) -> f64,
            f: impl Fn([f64; 3]) -> Complex64,
        ) -> Complex64 {
            let k = k();
            let lambda = 2.0 * std::f64::consts::PI / k;
            let g = |t: f64| {
                let r = [
                    frame.pt[0] + frame.dir * t * frame.tan[0],
                    frame.pt[1] + frame.dir * t * frame.tan[1],
                    frame.pt[2] + frame.dir * t * frame.tan[2],
                ];
                f(r) * kernel(k * (tm - t))
            };
            let mut edges: Vec<f64> = peaks(frame, src)
                .into_iter()
                .filter(|&p| p > 0.0 && p < tm)
                .collect();
            edges.push(0.0);
            edges.push(tm);
            edges.sort_by(f64::total_cmp);
            let mut total = Complex64::new(0.0, 0.0);
            for w in edges.windows(2) {
                let len = w[1] - w[0];
                let subs = ((len / (lambda / 32.0)).ceil() as usize).max(64);
                for q in 0..subs {
                    let lo = w[0] + len * q as f64 / subs as f64;
                    let hi = w[0] + len * (q + 1) as f64 / subs as f64;
                    total += graded(lo, hi, src.radius, g);
                }
            }
            frame.dir * total
        }

        /// The largest error of the running form over a section's rows,
        /// relative to the largest row value (a per-row relative error is
        /// meaningless where the integral crosses zero).
        fn worst(
            frame: &SectionFrame,
            rows: &[f64],
            src: &Segment,
            against: impl Fn(f64) -> Complex64,
        ) -> f64 {
            let k = k();
            let cs = running_cs(frame, src, k, A, rows);
            let mut err: f64 = 0.0;
            let mut peak: f64 = 0.0;
            for (&t, pair) in rows.iter().zip(cs) {
                let want = against(t);
                err = err.max((cos_kernel(frame.dir, t, pair, k) - want).norm());
                peak = peak.max(want.norm());
            }
            err / peak
        }

        /// The sources: an L at the reference node, a crossing 5 cm off the
        /// line with an end inside, an image below ground, one whose end
        /// projects half a radius from a row point, and the Z/U one attached
        /// at the far node.
        fn sources(len: f64, n: usize) -> Vec<(&'static str, Segment)> {
            let h = len / n as f64;
            let row3 = 3.5 * h;
            vec![
                (
                    "L at the reference",
                    seg([0.0, 0.0, -2.0], [0.0, 0.0, 0.0], A),
                ),
                (
                    "crossing",
                    seg([0.37 * len, 0.05, -1.5], [0.37 * len, 0.05, 0.0], A),
                ),
                (
                    "image",
                    seg([0.3 * len, 0.0, -2.0], [0.3 * len + 0.3, 0.0, -1.6], A),
                ),
                (
                    "end by a row",
                    seg([row3 + 0.5 * A, 0.0, -1.0], [row3 + 0.5 * A, 0.0, -0.01], A),
                ),
                ("far node (Z/U)", seg([len, 0.0, 0.0], [len, 0.0, 2.0], A)),
            ]
        }

        /// FND-456, Fable's change 4: the running form against the independent
        /// reference at 1e-12 of the row maximum, every source, both sides of
        /// the reference, a short and a long section, the U's far-node peak,
        /// and a wire end just outside `near` (where the per-row form is 5e-8).
        #[test]
        fn running_is_the_reference_integral() {
            let k = k();
            let lambda = 2.0 * std::f64::consts::PI / k;
            let mut cases: Vec<(String, f64, usize, f64, Segment)> = Vec::new();
            for dir in [1.0, -1.0] {
                for (len, n) in [(0.6 * lambda, 21), (3.0 * lambda, 30)] {
                    for (name, src) in sources(len, n) {
                        let src = if dir < 0.0 {
                            // Mirror the source so it sits at the same place
                            // relative to the reference.
                            let m = |p: [f64; 3]| [len - p[0], p[1], p[2]];
                            seg(m(src.start), m(src.end), A)
                        } else {
                            src
                        };
                        cases.push((format!("{name}, {len:.1} m, dir {dir}"), len, n, dir, src));
                    }
                    // A wire end 0.101 of the section off the line, mid-section.
                    let off = 0.101 * len;
                    cases.push((
                        format!("near miss, {len:.1} m, dir {dir}"),
                        len,
                        n,
                        dir,
                        seg([0.45 * len, off, -1.0], [0.45 * len, off, 0.0], A),
                    ));
                }
            }
            // Long and coarse sections, whose pieces only the caps bound: 10 λ
            // at λ/4 and at 3.3 λ per row, a source 3 λ off a 10 λ section
            // (λ/16), and 0.6 λ at 0.2 λ per row with a wire end just outside
            // `near` (near/2).
            for n in [40, 3] {
                let len = 10.0 * lambda;
                let src = seg([0.0, 0.0, -2.0], [0.0, 0.0, 0.0], A);
                cases.push((format!("L, 10 λ, {n} rows"), len, n, 1.0, src));
            }
            // A source 3 λ off a 10 λ section: no peak near it, the integrand
            // spread along it, so only λ/16 bounds a piece (near/2 is λ/2).
            let len = 10.0 * lambda;
            let src = seg(
                [5.0 * lambda, 3.0 * lambda, 0.0],
                [5.0 * lambda + 1.0, 3.0 * lambda + 1.5, 0.7],
                A,
            );
            cases.push(("distant oblique, 10 λ, 3 rows".into(), len, 3, 1.0, src));
            let len = 0.6 * lambda;
            let off = 0.101 * len;
            let src = seg([0.45 * len, off, -1.0], [0.45 * len, off, 0.0], A);
            cases.push(("near miss, 0.6 λ, 3 rows".into(), len, 3, 1.0, src));
            for (name, len, n, dir, src) in &cases {
                let (frame, rows) = section(*len, *n, *dir);
                // Referenced at its end, a section's rows come in falling `t`
                // (the path route's first section): each pair must reach its
                // own row, whatever order the cuts sort into.
                let rows: Vec<f64> = if *dir < 0.0 {
                    rows.into_iter().rev().collect()
                } else {
                    rows
                };
                let e = worst(&frame, &rows, src, |t| reference(&frame, src, t, A));
                assert!(
                    e < 1e-12,
                    "{name}: running is {e:e} of the row maximum off the reference"
                );
            }
        }

        /// FND-504, PR 8: the running form of the hat element ([`running_hat_cs`])
        /// against the same independent reference, for the weights of a hat's three
        /// kinds of piece, at the rows and at the section's far node, both kernels.
        #[test]
        fn the_hat_form_runs_to_the_reference() {
            let k = k();
            let lambda = 2.0 * std::f64::consts::PI / k;
            let mut found: f64 = 0.0;
            for dir in [1.0, -1.0] {
                for (len, n) in [(0.33 * lambda, 7), (1.0 * lambda, 11)] {
                    let (frame, mut ts) = section(len, n, dir);
                    ts.push(frame.t_far);
                    for (name, src) in sources(len, n) {
                        let src = if dir < 0.0 {
                            let m = |p: [f64; 3]| [len - p[0], p[1], p[2]];
                            seg(m(src.start), m(src.end), A)
                        } else {
                            src
                        };
                        let got = running_hat_cs(&frame, &src, k, A, &ts, ACTS);
                        for w in [[0.2, 1.0, 0.9], [0.0, 0.0, 0.5], [0.5, 0.0, 0.0]] {
                            let f = |r| weighted(&hat_f_n(r, frame.tan, &src, k, A), w);
                            let (mut err, mut peak) = (0.0_f64, 0.0_f64);
                            for (&t, pair) in ts.iter().zip(&got) {
                                let want = doubling(&frame, &src, t, f64::cos, f);
                                let v = weighted(&pair.map(|p| cos_kernel(dir, t, p, k)), w);
                                err = err.max((v - want).norm());
                                peak = peak.max(want.norm());
                                if t == frame.t_far {
                                    // `dt = dir·ds` and the odd kernel's sign cancel.
                                    let want = dir * doubling(&frame, &src, t, f64::sin, f);
                                    let v = weighted(&pair.map(|p| sin_kernel(t, p, k)), w);
                                    err = err.max((v - want).norm());
                                }
                            }
                            found = found.max(err / peak);
                            assert!(
                                err < 2e-10 * peak,
                                "{name}, {len:.1} m, dir {dir}, w {w:?}: {:e}",
                                err / peak
                            );
                        }
                    }
                }
            }
            println!("the hat's running form: worst {found:.2e} of the row maximum");
        }

        /// FND-456: the running form computes the per-row form's quantity
        /// ([`graded_breaks`] from the reference to each row), at 1e-11 of the
        /// row maximum, on sections under 1 λ with no source end just outside
        /// `near`: the per-row form is itself 2e-11 off at 1 λ, 5e-8 with a
        /// near miss, and order 1 at 10 λ (FND-487), so only there is it a
        /// reference. The image is left out for the same reason: its ends sit
        /// 1.6 m off a line whose `near` is 1.3 m, a near miss whose bump the
        /// per-row form's widest sinh panel spans (1.4e-6 off), while the
        /// running form is within 1e-12 of the independent reference there.
        #[test]
        fn running_is_the_per_row_form_where_that_is_resolved() {
            let k = k();
            let lambda = 2.0 * std::f64::consts::PI / k;
            for dir in [1.0, -1.0] {
                let (len, n) = (0.6 * lambda, 21);
                let (frame, rows) = section(len, n, dir);
                for (name, src) in sources(len, n) {
                    if name == "image" {
                        continue;
                    }
                    let src = if dir < 0.0 {
                        let m = |p: [f64; 3]| [len - p[0], p[1], p[2]];
                        seg(m(src.start), m(src.end), A)
                    } else {
                        src
                    };
                    let breaks: Vec<f64> =
                        source_breaks(frame.s_ref, frame.pt, frame.tan, &src, frame.near)
                            .into_iter()
                            .flatten()
                            .collect();
                    let e = worst(&frame, &rows, &src, |t| {
                        let sm = frame.s_ref + frame.dir * t;
                        graded_breaks(frame.s_ref, sm, src.radius, &breaks, |s| {
                            let r = [
                                frame.pt[0] + (s - frame.s_ref) * frame.tan[0],
                                frame.pt[1] + (s - frame.s_ref) * frame.tan[1],
                                frame.pt[2] + (s - frame.s_ref) * frame.tan[2],
                            ];
                            f_n(r, frame.tan, &src, k, A) * (k * (sm - s)).cos()
                        })
                    });
                    assert!(
                        e < 1e-11,
                        "{name}, dir {dir}: {e:e} of the row maximum off the per-row form"
                    );
                }
            }
        }

        /// FND-456: a node's sin-kernel integral from the running pair is the
        /// reference's, to the far node itself (a peak at the target).
        #[test]
        fn the_node_integral_is_the_reference() {
            let k = k();
            let lambda = 2.0 * std::f64::consts::PI / k;
            for dir in [1.0, -1.0] {
                for len in [0.6 * lambda, 3.0 * lambda, 10.0 * lambda] {
                    let (frame, _) = section(len, 21, dir);
                    for (name, src) in sources(len, 21) {
                        let src = if dir < 0.0 {
                            let m = |p: [f64; 3]| [len - p[0], p[1], p[2]];
                            seg(m(src.start), m(src.end), A)
                        } else {
                            src
                        };
                        let pair = running_cs(&frame, &src, k, A, &[frame.t_far])[0];
                        let got = sin_kernel(frame.t_far, pair, k);
                        let g = |t: f64| {
                            let r = [
                                frame.pt[0] + frame.dir * t * frame.tan[0],
                                frame.pt[1] + frame.dir * t * frame.tan[1],
                                frame.pt[2] + frame.dir * t * frame.tan[2],
                            ];
                            f_n(r, frame.tan, &src, k, A) * (k * (frame.t_far - t)).sin()
                        };
                        let mut edges: Vec<f64> = peaks(&frame, &src)
                            .into_iter()
                            .filter(|&p| p > 0.0 && p < frame.t_far)
                            .collect();
                        edges.push(0.0);
                        edges.push(frame.t_far);
                        edges.sort_by(f64::total_cmp);
                        let mut want = Complex64::new(0.0, 0.0);
                        for w in edges.windows(2) {
                            let subs = ((w[1] - w[0]) / (lambda / 32.0)).ceil().max(64.0) as usize;
                            for q in 0..subs {
                                let lo = w[0] + (w[1] - w[0]) * q as f64 / subs as f64;
                                let hi = w[0] + (w[1] - w[0]) * (q + 1) as f64 / subs as f64;
                                want += graded(lo, hi, src.radius, g);
                            }
                        }
                        let e = (got - want).norm() / want.norm().max(1e-300);
                        assert!(
                            e < 1e-11,
                            "{name}, {len:.1} m, dir {dir}: node integral {e:e} off"
                        );
                    }
                }
            }
        }
    }
}
