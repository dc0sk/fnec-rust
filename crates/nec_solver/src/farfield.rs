// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Far-field radiation-pattern computation.
//!
//! The far-field vector potential (up to the `e^{-jkr}/(4πr)` factor) for a
//! wire MoM structure with pulse-basis currents is:
//!
//! ```text
//! F_α(θ,φ) = Σ_n  I_n · (l̂_n · α̂) · Lₙ · exp(jk r̂ · r_mid,n)
//! ```
//!
//! where α̂ is either θ̂ or φ̂, `r̂` is the unit observation vector, `l̂_n`
//! is the segment unit direction, `Lₙ` is the segment length, `r_mid,n` is
//! the segment midpoint, and `k = 2πf/c`.
//!
//! The radiation intensity pattern is proportional to `|F_θ|² + |F_φ|²`.
//! Directivity (dBi) is obtained by normalising against the total radiated
//! power, integrated numerically over the sphere.

use num_complex::Complex64;
use std::f64::consts::PI;

use crate::geometry::GroundModel;
use crate::geometry::Segment;

use crate::constants::{C0, ETA0};
/// 4.34294481903... = 10 / ln(10)
const DB_FACTOR: f64 = 10.0_f64;
/// Minimum normalised pattern value before clamping to -999.99 dB.
const MIN_NORM_PATTERN: f64 = 1e-20;

/// The far field's wavenumber, `2π / (C0 / f)`: the one expression the radiation
/// pattern, its power integral and the radiation efficiency use (FND-412).
///
/// **Not the solve's `k`.** Every other site in the repository (the matrix fill,
/// the near fields, the excitation, the Sommerfeld and plane-wave code, the device
/// fill) forms `2πf / C0`, and the two differ in the last bit for about a third of
/// all frequencies — neither is the more accurate (each rounds twice). The far
/// field keeps this one because the pattern has always used it, so unifying on it
/// moved only η's bits; making the matrix use it would move every impedance. Do
/// not "unify" the two without measuring that.
///
/// The radiation efficiency used `2πf / C0` before FND-412, so the pattern and the
/// gain correction integrated the same sphere twice with `k` one bit apart.
pub fn farfield_wavenumber(freq_hz: f64) -> f64 {
    2.0 * PI / (C0 / freq_hz)
}

thread_local! {
    /// How many far-field power integrals this thread has run (FND-412).
    static POWER_INTEGRALS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The number of far-field power integrals (the 181 x 360 sphere, or 91 x 360
/// hemisphere, over every segment) entered on the calling thread so far.
///
/// For tests that pin "one integral per frequency point" (FND-412) through the
/// real callers. Thread-local, so tests running beside each other do not count
/// each other's integrals; the integral is entered on its caller's thread (it
/// fans its rows out to the rayon pool from there). Always compiled: a
/// `#[cfg(test)]` counter would be absent when another crate's tests link this one.
#[doc(hidden)]
pub fn power_integrals_on_this_thread() -> u64 {
    POWER_INTEGRALS.with(std::cell::Cell::get)
}

/// Far-field observation angles (both in degrees).
#[derive(Debug, Clone, Copy)]
pub struct FarFieldPoint {
    /// Zenith angle θ (0 = +z axis, 90 = equatorial plane), in degrees.
    pub theta_deg: f64,
    /// Azimuth angle φ (0 = +x axis), in degrees.
    pub phi_deg: f64,
}

/// Far-field result for one (θ, φ) point.
#[derive(Debug, Clone, Copy)]
pub struct FarFieldResult {
    pub theta_deg: f64,
    pub phi_deg: f64,
    /// Total directivity (dBi).
    pub gain_total_dbi: f64,
    /// Theta-polarised (vertical) component directivity (dBi).
    pub gain_theta_dbi: f64,
    /// Phi-polarised (horizontal) component directivity (dBi).
    pub gain_phi_dbi: f64,
    /// Polarization axial ratio (NEC-2 convention): signed minor/major axis ratio
    /// of the polarization ellipse in `[-1, 1]` — 0 = linear, ±1 = circular, sign
    /// = rotation sense. See [`polarization_axial_ratio`].
    pub axial_ratio: f64,
    /// The far field's θ component as NEC-2 prints it: `R·E_θ` in volts, the
    /// `e^{-jkR}` factor of the range dropped, so a field at range `R` is this
    /// divided by `R` (NEC's `RP` with no range given). Zero below a ground plane.
    pub e_theta: Complex64,
    /// The far field's φ component, as [`FarFieldResult::e_theta`].
    pub e_phi: Complex64,
}

/// The polarization ellipse of a far-field point, as NEC-2 prints it in its
/// pattern table (PAR-011): the tilt of the major axis, the unsigned axial
/// ratio, and the rotation sense.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PolarizationEllipse {
    /// The major axis's angle from the θ direction, in degrees, in `[-90, 90]`.
    pub tilt_deg: f64,
    /// Minor over major axis, in `[0, 1]`: 0 linear, 1 circular.
    pub axial_ratio: f64,
    pub sense: PolarizationSense,
}

/// NEC-2's rotation sense of a polarization ellipse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolarizationSense {
    /// No field at all (both components below NEC's 1e-20 threshold): NEC
    /// prints a blank.
    None,
    /// An axial ratio of at most 1e-5.
    Linear,
    Right,
    Left,
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

/// Convert (θ, φ) in degrees to the three spherical-coordinate unit vectors.
fn pec_image_farfield(seg: &Segment) -> Segment {
    // For far-field PEC image at z = 0 (Balanis Table 4-1):
    //   position: (x, y, −z)
    //   direction: (−dx, −dy, +dz)
    // Horizontal components negate (opposite image) and vertical keeps sign
    // (same-direction image). This ensures constructive interference for vertical
    // sources and the standard pattern reinforcement above the ground plane.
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

/// Convert (θ, φ) in degrees to the three spherical-coordinate unit vectors.
fn unit_vectors(theta_deg: f64, phi_deg: f64) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let th = theta_deg.to_radians();
    let ph = phi_deg.to_radians();
    let (st, ct) = (th.sin(), th.cos());
    let (sp, cp) = (ph.sin(), ph.cos());
    let r_hat = [st * cp, st * sp, ct];
    let theta_hat = [ct * cp, ct * sp, -st];
    let phi_hat = [-sp, cp, 0.0];
    (r_hat, theta_hat, phi_hat)
}

#[inline]
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A near-field observation point (metres).
#[derive(Debug, Clone, Copy)]
pub struct NearFieldPoint {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Complex electric field vector `(Ex, Ey, Ez)` at a near-field point (V/m).
#[derive(Debug, Clone, Copy)]
pub struct NearFieldE {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub e: [Complex64; 3],
}

/// Complex magnetic field vector `(Hx, Hy, Hz)` at a near-field point (A/m).
#[derive(Debug, Clone, Copy)]
pub struct NearFieldH {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub h: [Complex64; 3],
}

#[inline]
fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The longest segment, in wavelengths, up to which the near field's node rule holds as
/// written ([`stretches`]). On longer ones the field printed is finite, and no more.
pub(crate) const NEAR_FIELD_LONGEST_SEGMENT: f64 = 1.0 / 3.0;

/// Half a segment, from a node to the segment's midpoint, with the current
/// `node·cos k·t + slope·sin k·t` at `t` metres from the node, along `u`.
pub(crate) struct Stretch {
    pub(crate) from: [f64; 3],
    pub(crate) u: [f64; 3],
    pub(crate) length: f64,
    pub(crate) radius: f64,
    pub(crate) node: Complex64,
    pub(crate) slope: Complex64,
}

/// The halves of every segment, two a segment, each carrying the sinusoid through its
/// midpoint's current and the current at its node, which is continuous there.
///
/// Seen outward from a node, arm `e` has the current `I_e = J_e·c_e + q·w_e·s_e` at its
/// midpoint, `c_e` and `s_e` the cosine and sine of half its electrical length. The `J_e` add
/// to nothing, which gives `q`; `q·w_e` is the arm's charge per length at the node. Between
/// arms of one radius it is the same. Between unlike ones `w_e = 1/(ln(2/ka_e) − 0.5772)`,
/// NEC-2's split at a junction: a thick wire holds more charge. One rule for every node: a
/// free end carries no current, a joint of two like arms lies on the sinusoid through both
/// midpoints, and a foot on perfect ground meets its image.
pub(crate) fn stretches(segs: &[Segment], i_vec: &[Complex64], k: f64) -> Vec<Stretch> {
    let joints = crate::geometry::Joints::of(segs);
    // On a segment of half a wavelength `c_e` is 0 and the rule divides by it. From a third of
    // one the angle stays: such a mesh has no field to give, but it must not be a pole's.
    let half = |s: &Segment| {
        (0.5 * k * s.length)
            .min(PI * NEAR_FIELD_LONGEST_SEGMENT)
            .sin_cos()
    };
    // Each segment's two halves: which of its ends, where, and its sense against the segment.
    let sides = |s: &Segment| [(0, s.start, 1.0), (1, s.end, -1.0)];
    let share = |s: &Segment| {
        const EULER: f64 = 0.577_215_664_901_532_9;
        // Not where the wire is no longer thin.
        1.0 / ((2.0 / (k * s.radius)).ln() - EULER).max(1.0)
    };
    let mut sums = vec![(Complex64::new(0.0, 0.0), 0.0); joints.at.len()];
    for (seg, (&i, ends)) in segs.iter().zip(i_vec.iter().zip(&joints.ends)) {
        let (sin, cos) = half(seg);
        for (e, _, out) in sides(seg) {
            let sum = &mut sums[ends[e]];
            sum.0 += i * (out / cos);
            sum.1 += share(seg) * sin / cos;
        }
    }
    let mut all = Vec::with_capacity(2 * segs.len());
    for (seg, (&i, ends)) in segs.iter().zip(i_vec.iter().zip(&joints.ends)) {
        let (sin, cos) = half(seg);
        for (e, from, out) in sides(seg) {
            let (current, charge) = sums[ends[e]];
            let slope = current / charge * share(seg);
            all.push(Stretch {
                from,
                u: seg.direction.map(|x| x * out),
                length: 0.5 * seg.length,
                radius: seg.radius,
                node: (i * out - slope * sin) / cos,
                slope,
            });
        }
    }
    all
}

/// The electric field over `η0` and the magnetic field of a stretch at `p`, each times `4π`.
///
/// Closed, because `I″ = −k²I`: with `u` from the point to the end along the wire, `ρ` across
/// it, `R² = u² + ρ²` and `[·]` the far end less the near one,
///
/// ```text
/// jk·E_z   = [ −(I·u/R·(1/R + jk) + I′)·e^{-jkR}/R ]
/// jk·ρ·E_ρ = [ (I·ρ²/R³ − jk·I·u²/R² − I′·u/R)·e^{-jkR} ]
/// ρ·H_φ    = [ (I·u/R + I′/jk)·e^{-jkR} ]
/// ```
///
/// This is the field with the point charge a current leaves where it stops. The outward
/// currents at a node add to nothing ([`stretches`]), so those charges do too. `ρ` is no
/// less than the wire's radius: in a wire the field is its surface's.
fn stretch_field(st: &Stretch, p: [f64; 3], k: f64) -> ([Complex64; 3], [Complex64; 3]) {
    let jk = Complex64::new(0.0, k);
    let d = [0, 1, 2].map(|i| p[i] - st.from[i]);
    let z = dot3(d, st.u);
    let across = [0, 1, 2].map(|i| d[i] - z * st.u[i]);
    let off = dot3(across, across).sqrt();
    let rho = off.max(st.radius);
    let [mut ez, mut er, mut h] = [Complex64::new(0.0, 0.0); 3];
    for (t, sign) in [(0.0, -1.0), (st.length, 1.0)] {
        let (sin, cos) = (k * t).sin_cos();
        let i = (st.node * cos + st.slope * sin) * sign;
        let di = (st.slope * cos - st.node * sin) * (k * sign);
        let u = t - z;
        let r = u.hypot(rho);
        let phase = Complex64::from_polar(1.0, -k * r);
        ez -= (i * (u / r) * (1.0 / r + jk) + di) * phase / r;
        er += (i * (rho * rho / (r * r * r) - jk * (u * u / (r * r))) - di * (u / r)) * phase;
        h += (i * (u / r) + di / jk) * phase;
    }
    ez /= jk;
    // On the axis there is no direction across it, and by symmetry no such field.
    let out = if off > 0.0 {
        across.map(|x| x / off)
    } else {
        [0.0; 3]
    };
    er /= jk * rho;
    h /= rho;
    let round = cross3(st.u, out);
    (
        [0, 1, 2].map(|i| ez * st.u[i] + er * out[i]),
        round.map(|x| h * x),
    )
}

/// The sum over `sts` of one of the two fields of [`stretch_field`], times `scale`.
pub(crate) fn sum_field(
    sts: &[Stretch],
    p: &NearFieldPoint,
    k: f64,
    scale: f64,
    pick: impl Fn(([Complex64; 3], [Complex64; 3])) -> [Complex64; 3],
) -> [Complex64; 3] {
    let mut sum = [Complex64::new(0.0, 0.0); 3];
    for st in sts {
        let f = pick(stretch_field(st, [p.x, p.y, p.z], k));
        for (s, f) in sum.iter_mut().zip(f) {
            *s += f * scale;
        }
    }
    sum
}

/// How many of `points` lie inside a wire: nearer its axis than its radius, where a near
/// field is given as the surface's.
pub fn points_inside_wires(segs: &[Segment], points: &[NearFieldPoint]) -> usize {
    let inside = |p: &NearFieldPoint| {
        segs.iter().any(|s| {
            let d = [
                p.x - s.midpoint[0],
                p.y - s.midpoint[1],
                p.z - s.midpoint[2],
            ];
            let z = dot3(d, s.direction);
            let across = [0, 1, 2].map(|i| d[i] - z * s.direction[i]);
            // By a part in a billion: a point written on the surface is not inside.
            z.abs() <= 0.5 * s.length && dot3(across, across).sqrt() < s.radius * (1.0 - 1e-9)
        })
    };
    points.iter().filter(|p| inside(p)).count()
}

/// Near electric field at each observation point, as the sum of the fields of the segment
/// currents (PH9-CHK-004): each segment carries a continuous sinusoidal current
/// ([`stretches`]), whose field is closed ([`stretch_field`]).
///
/// Until FND-558 a segment was one Hertzian element at its midpoint. The charges at such an
/// element's ends do not cancel against its neighbours', so within about two segment lengths
/// of a wire the field was far off: 839 V/m for 7 at 5 cm from a dipole of 24 cm segments.
///
/// What is left near a wire is the current's own error. Its slope jumps at each midpoint, a
/// charge that fills a null of the field to about 1 % of the field beside it; within a
/// centimetre of a tip and within a segment of a source, a lumped load or a joint of
/// unequal pieces the field is known to 10 to 60 %.
///
/// Over PEC ground ([`GroundModel::PerfectConductor`]) the sum includes every
/// segment's image ([`with_pec_images`]). It once took no ground at all, so a
/// dipole over GN 1 read 0.0234 V/m where nec2c reads 0.0387 (FND-201). Over a
/// finite ground it includes the field that ground reflects, surface wave and all
/// ([`crate::near_ground`], FND-562).
pub fn near_e_field(
    segs: &[Segment],
    i_vec: &[Complex64],
    freq_hz: f64,
    points: &[NearFieldPoint],
    ground: &GroundModel,
) -> Vec<NearFieldE> {
    use crate::sommerfeld::RemainderField::Electric;
    use rayon::prelude::*;
    let (segs, i_vec) = with_pec_images(segs, i_vec, ground);
    let k = 2.0 * PI * freq_hz / C0;
    let sts = stretches(&segs, &i_vec, k);
    let mut fields: Vec<_> = points
        .par_iter()
        .map(|p| NearFieldE {
            x: p.x,
            y: p.y,
            z: p.z,
            e: sum_field(&sts, p, k, ETA0 / (4.0 * PI), |f| f.0),
        })
        .collect();
    let reflected = crate::near_ground::reflected(&sts, points, freq_hz, ground, Electric);
    for (f, r) in fields.iter_mut().zip(reflected) {
        for (e, r) in f.e.iter_mut().zip(r) {
            *e += r;
        }
    }
    fields
}

/// The electric field of one Hertzian current element, at displacement
/// `d = P − midpoint` from it: the element's axis is `u`, `il` is its current
/// moment already multiplied by `η0/4π` (so `il = I·L·η0/4π`), `k` the free-space
/// wavenumber. `None` within a nanometre of the element, where the field is
/// singular.
///
/// The ground correction takes the perfect ground's image from it
/// ([`crate::sommerfeld`], FND-354). No sum over segments: near a wire that is not its
/// field (FND-558, [`near_e_field`]). The unit moment's value is pinned against the independent
/// free-space dyadic in the `sommerfeld` tests.
pub(crate) fn hertzian_element_field(
    u: [f64; 3],
    d: [f64; 3],
    k: f64,
    il: Complex64,
) -> Option<[Complex64; 3]> {
    let r = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if r < 1e-9 {
        return None;
    }
    let r_hat = [d[0] / r, d[1] / r, d[2] / r];
    let c = dot3(u, r_hat); // cosθ
    let phase = Complex64::new((k * r).cos(), -(k * r).sin()); // e^{-jkr}
    let pref = il * phase;
    let jkr = Complex64::new(0.0, k * r);
    let inv_jkr = Complex64::new(1.0, 0.0) / jkr;
    let inv_kr2 = 1.0 / (k * r * k * r);
    // radial term coefficient
    let rad = (2.0 * c / (r * r)) * (Complex64::new(1.0, 0.0) + inv_jkr);
    // theta term coefficient (multiplies (c·r̂ − û)): jk/r = jkr/r²
    let theta =
        (jkr / (r * r)) * (Complex64::new(1.0, 0.0) + inv_jkr - Complex64::new(inv_kr2, 0.0));
    let mut e = [Complex64::new(0.0, 0.0); 3];
    for a in 0..3 {
        let tan = c * r_hat[a] - u[a];
        e[a] = pref * (rad * r_hat[a] + theta * tan);
    }
    Some(e)
}

/// Near magnetic field at each observation point: the companion of [`near_e_field`], of the
/// same currents and with the same limits and ground treatment.
pub fn near_h_field(
    segs: &[Segment],
    i_vec: &[Complex64],
    freq_hz: f64,
    points: &[NearFieldPoint],
    ground: &GroundModel,
) -> Vec<NearFieldH> {
    use crate::sommerfeld::RemainderField::Magnetic;
    use rayon::prelude::*;
    let (segs, i_vec) = with_pec_images(segs, i_vec, ground);
    let k = 2.0 * PI * freq_hz / C0;
    let sts = stretches(&segs, &i_vec, k);
    let mut fields: Vec<_> = points
        .par_iter()
        .map(|p| NearFieldH {
            x: p.x,
            y: p.y,
            z: p.z,
            h: sum_field(&sts, p, k, 1.0 / (4.0 * PI), |f| f.1),
        })
        .collect();
    let reflected = crate::near_ground::reflected(&sts, points, freq_hz, ground, Magnetic);
    for (f, r) in fields.iter_mut().zip(reflected) {
        for (h, r) in f.h.iter_mut().zip(r) {
            *h += r;
        }
    }
    fields
}

/// The direction of a current element's image in the perfectly conducting plane
/// `z = 0`: the horizontal components reverse, the vertical one is kept. The one
/// statement of the rule, read by [`with_pec_images`] and by the ground correction's
/// image term ([`crate::sommerfeld`], FND-354).
pub(crate) fn pec_image_direction(u: [f64; 3]) -> [f64; 3] {
    [-u[0], -u[1], u[2]]
}

/// The segments plus, over PEC ground, their images: each mirrored in `z = 0`,
/// carrying the same current with its horizontal components reversed (the
/// image direction is `(−u_x, −u_y, u_z)`). Over any other ground, the segments
/// alone. A deck whose wires touch the plane is solved on its doubled structure,
/// but its currents are reported for the originals only, so this restores the
/// image half there too.
fn with_pec_images<'a>(
    segs: &'a [Segment],
    i_vec: &'a [Complex64],
    ground: &GroundModel,
) -> (
    std::borrow::Cow<'a, [Segment]>,
    std::borrow::Cow<'a, [Complex64]>,
) {
    use std::borrow::Cow;
    if !matches!(ground, GroundModel::PerfectConductor) {
        return (Cow::Borrowed(segs), Cow::Borrowed(i_vec));
    }
    let mirror = |p: [f64; 3]| [p[0], p[1], -p[2]];
    let mut all = segs.to_vec();
    all.extend(segs.iter().map(|s| {
        let mut img = s.clone();
        // Its direction runs from the mirrored end to the mirrored start.
        img.start = mirror(s.end);
        img.end = mirror(s.start);
        img.midpoint = mirror(s.midpoint);
        img.direction = pec_image_direction(s.direction);
        img
    }));
    let mut currents = i_vec.to_vec();
    currents.extend_from_slice(i_vec);
    (Cow::Owned(all), Cow::Owned(currents))
}

/// Compute the complex far-field θ and φ components for one observation
/// direction.  Returns `(F_θ, F_φ)` — the normalised far-field sums.
fn far_field_components(
    segs: &[Segment],
    i_vec: &[Complex64],
    k: f64,
    theta_deg: f64,
    phi_deg: f64,
) -> (Complex64, Complex64) {
    let (r_hat, theta_hat, phi_hat) = unit_vectors(theta_deg, phi_deg);

    let mut f_theta = Complex64::new(0.0, 0.0);
    let mut f_phi = Complex64::new(0.0, 0.0);

    for (n, seg) in segs.iter().enumerate() {
        let i_n = i_vec[n];
        let phase_arg = k * dot3(seg.midpoint, r_hat);
        // exp(j * phase_arg)
        let phase = Complex64::new(phase_arg.cos(), phase_arg.sin());
        let weighted = i_n * (seg.length * phase);
        // Project segment direction onto theta_hat and phi_hat.
        let proj_theta = dot3(seg.direction, theta_hat);
        let proj_phi = dot3(seg.direction, phi_hat);
        f_theta += weighted * proj_theta;
        f_phi += weighted * proj_phi;
    }

    (f_theta, f_phi)
}

/// NEC-2's STRUCTURE LOSS: the power the series loads dissipate,
/// `½·Σ |Iₙ|²·Re Zₙ` over the per-segment load impedances (peak amplitudes, as
/// [`feedpoint_input_power`] prices the input). NEC-2 reports the radiated power
/// as the input less this and the network loss (PAR-011), not as a pattern
/// integral.
pub fn structure_loss_w(i_vec: &[Complex64], load_diagonal: &[Complex64]) -> f64 {
    i_vec
        .iter()
        .zip(load_diagonal)
        .map(|(i, z)| 0.5 * i.norm_sqr() * z.re)
        .sum()
}

/// The dB to add to a directivity to make it a **gain**: `10·log10 η`, with
/// `η = P_radiated / P_input` from [`radiation_efficiency`].
///
/// `compute_radiation_pattern` returns directivity: it normalises by the power
/// the antenna radiates, not by the power put into it. Over a lossy ground those
/// differ by the ground loss, and PH9-CHK-003 corrects for it — in the CLI only,
/// so the same deck's pattern read as gain there and as directivity in the GUI,
/// with nothing saying which (FND-053). Measured on
/// `corpus/dipole-gn2-near-ground-51seg.nec`: the CLI's peak is 0.2997 dBi and
/// the GUI's was 6.3355, a 6.04 dB overstatement. Shared so there is one
/// correction rather than one per frontend.
///
/// It applies over EVERY ground. This used to return `None` unless the ground
/// was lossy, on the reasoning that "free space and PEC have no loss" — but a
/// lossy `LD` load, a Laplace load or a lossy network dissipates power whatever
/// the ground, and the decision keyed on the ground card rather than on the
/// power the solve actually loses. A λ/2 dipole with a 100 Ω load reported
/// 2.17 dBi in free space against nec2c's −1.20 (efficiency 45.89 %), exit 0
/// (FND-200). Over a lossless deck η clamps to 1, so the correction is 0 dB.
///
/// `None` when a non-positive input power means no feedpoint is delivering any,
/// so the ratio is undefined rather than zero.
pub fn gain_correction_db(
    segs: &[Segment],
    i_vec: &[Complex64],
    freq_hz: f64,
    ground: &GroundModel,
    input_power: f64,
) -> Option<f64> {
    if input_power <= 0.0 {
        return None;
    }
    let eta = radiation_efficiency(segs, i_vec, freq_hz, ground, input_power);
    correction_from_efficiency(eta)
}

/// [`gain_correction_db`] from a power integral already in hand (FND-412): the
/// pattern computes the same integral for its normalisation, so a caller that has
/// both passes it here instead of integrating the sphere a second time.
/// `integral` is [`integrate_power`]'s value for this point. The same `None`
/// rules: no input power, or η not positive and finite.
pub fn gain_correction_db_from_integral(
    integral: f64,
    freq_hz: f64,
    input_power: f64,
) -> Option<f64> {
    if input_power <= 0.0 {
        return None;
    }
    correction_from_efficiency(efficiency_from_integral(integral, freq_hz, input_power))
}

/// `10·log10 η`, or `None` when η is not positive and finite.
fn correction_from_efficiency(eta: f64) -> Option<f64> {
    if eta <= 0.0 || !eta.is_finite() {
        return None;
    }
    Some(10.0 * eta.log10())
}

/// The power delivered into the deck's feedpoints, for [`gain_correction_db`].
///
/// `0.5 * Re(V * conj(I))` summed over the driven segments, where `V` comes from
/// [`crate::feedpoint_drive_voltage`] — the same seam the CLI's feedpoint rows
/// use, so the two frontends cannot disagree about what a feedpoint's voltage is.
///
/// It did disagree. This function read `v_vec` for every drive, and `v_vec` is
/// all zeros on a current-source deck, so `P_in` was exactly `0.0` and the whole
/// correction silently vanished on the one frontend that calls this (FND-114).
///
/// `port_voltage` is the solved port voltage for a current-source drive, from
/// `HallenRouted::port_voltage`. Pass `None` only when there is genuinely none:
/// a current-source feedpoint is then SKIPPED rather than priced with the
/// delta-gap expression, so a caller that forgets to thread it gets no
/// correction instead of a wrong one.
pub fn feedpoint_input_power(
    deck: &nec_model::deck::NecDeck,
    segs: &[Segment],
    v_vec: &[Complex64],
    i_vec: &[Complex64],
    port_voltage: Option<Complex64>,
) -> f64 {
    // One term per driven SEGMENT (FND-305): `v_vec` already carries each
    // segment's applied drive, so a per-card sum counted a segment two cards name
    // twice. nec2c's INPUT POWER does exactly that — it sums one row per card — and
    // its gain on such a deck is not a reference: 3.55 mW and −2.61 dBi where the
    // deck with the overridden card deleted, whose E-field is identical, prints
    // 1.18 mW and 2.16 dBi.
    // Unreachable with an error: every caller has solved the deck, which resolved
    // these same cards first. A 0 W return makes `gain_correction_db` decline
    // (no correction), never divide by it.
    let Ok(drives) = crate::feed_drives(deck, segs, v_vec, i_vec, port_voltage) else {
        return 0.0;
    };
    // The shared walk and the shared `½Re(V·I*)`: a feedpoint with no drive
    // voltage (a current source the caller gave no port for) is skipped, never
    // priced with the delta-gap expression.
    drives
        .iter()
        .filter_map(|d| d.v.map(|v| crate::accepted_power_w(v, d.current)))
        .sum()
}

/// Radiation efficiency `η = P_radiated / P_input` for an antenna over the given
/// ground, from the far-field integral and the delivered input power.
///
/// `P_radiated = (k²·η₀/32π²)·∮|F|²dΩ` (ground-aware: upper hemisphere over a
/// ground plane), where `F` is the [`compute_radiation_pattern`] far-field sum.
/// `input_power` is the real power delivered at the feed,
/// `½·Re(Σ V_m·conj(I_m))`. Over a lossless deck η ≈ 1 (the quadrature reads
/// up to ~0.7 % high at 21 segments per λ/2, so it clamps to 1); lossy loads,
/// lossy networks and a lossy finite ground each make η < 1. Used to convert the pattern
/// **directivity** to **gain** (`gain_dBi = directivity_dBi + 10·log10 η`).
///
/// Returns 1.0 when `input_power <= 0` (no meaningful reference).
pub fn radiation_efficiency(
    segs: &[Segment],
    i_vec: &[Complex64],
    freq_hz: f64,
    ground: &GroundModel,
    input_power: f64,
) -> f64 {
    if input_power <= 0.0 {
        return 1.0;
    }
    efficiency_from_integral(
        integrate_power(segs, i_vec, freq_hz, ground),
        freq_hz,
        input_power,
    )
}

/// [`radiation_efficiency`] from a power integral already in hand (FND-412):
/// `P_radiated = (k²·η₀/32π²)·integral` over `input_power`, clamped to `[0, 1]`,
/// with `k` the far field's own ([`farfield_wavenumber`]). Returns 1.0 when
/// `input_power <= 0`, as [`radiation_efficiency`] does.
pub fn efficiency_from_integral(integral: f64, freq_hz: f64, input_power: f64) -> f64 {
    if input_power <= 0.0 {
        return 1.0;
    }
    let k = farfield_wavenumber(freq_hz);
    let p_rad = k * k * ETA0 / (32.0 * PI * PI) * integral;
    (p_rad / input_power).clamp(0.0, 1.0)
}

/// Fresnel reflection coefficients for a wave reflecting off a homogeneous
/// ground of relative permittivity `eps_r` and conductivity `sigma` (S/m), at an
/// observation polar angle `theta` (degrees from zenith — equal to the incidence
/// angle from the ground normal).
///
/// Returns `(Γ_v, Γ_h)` — the vertical (parallel, E in the plane of incidence)
/// and horizontal (perpendicular) reflection coefficients. In the PEC limit
/// (`eps_r → ∞`) these tend to `(+1, −1)`; at grazing (`theta → 90°`) both tend
/// to `−1`, giving the horizon null.
fn fresnel_coeffs(theta_deg: f64, eps_r: f64, sigma: f64, k: f64) -> (Complex64, Complex64) {
    let freq_hz = k * C0 / (2.0 * PI);
    let eps_c = crate::sommerfeld::complex_permittivity(freq_hz, eps_r, sigma);
    let th = theta_deg.to_radians();
    let cos_i = Complex64::new(th.cos(), 0.0);
    let sin2 = th.sin() * th.sin();
    let root = (eps_c - Complex64::new(sin2, 0.0)).sqrt();
    let gamma_v = (eps_c * cos_i - root) / (eps_c * cos_i + root);
    let gamma_h = (cos_i - root) / (cos_i + root);
    (gamma_v, gamma_h)
}

/// Far-field θ/φ components over a finite (imperfect) ground, using the Fresnel
/// reflection-coefficient approximation.
///
/// The reflected ray is the PEC image contribution scaled per polarization by the
/// Fresnel coefficients: `E_θ = E_θ_direct + Γ_v · (image θ)` and
/// `E_φ = E_φ_direct − Γ_h · (image φ)`. This recovers the PEC image exactly for
/// `Γ_v = +1, Γ_h = −1` (see `fresnel_coeffs` and `far_field_components_with_image`).
fn far_field_components_fresnel(
    segs: &[Segment],
    i_vec: &[Complex64],
    k: f64,
    theta_deg: f64,
    phi_deg: f64,
    eps_r: f64,
    sigma: f64,
) -> (Complex64, Complex64) {
    let (r_hat, theta_hat, phi_hat) = unit_vectors(theta_deg, phi_deg);
    let (gamma_v, gamma_h) = fresnel_coeffs(theta_deg, eps_r, sigma, k);

    let mut f_theta = Complex64::new(0.0, 0.0);
    let mut f_phi = Complex64::new(0.0, 0.0);

    for (n, seg) in segs.iter().enumerate() {
        let i_n = i_vec[n];

        // Direct contribution.
        let phase_arg = k * dot3(seg.midpoint, r_hat);
        let phase = Complex64::new(phase_arg.cos(), phase_arg.sin());
        let weighted = i_n * (seg.length * phase);
        f_theta += weighted * dot3(seg.direction, theta_hat);
        f_phi += weighted * dot3(seg.direction, phi_hat);

        // Fresnel-reflected image contribution (PEC image, scaled per polarization).
        let img = pec_image_farfield(seg);
        let img_phase_arg = k * dot3(img.midpoint, r_hat);
        let img_phase = Complex64::new(img_phase_arg.cos(), img_phase_arg.sin());
        let img_weighted = i_n * (img.length * img_phase);
        f_theta += gamma_v * (img_weighted * dot3(img.direction, theta_hat));
        f_phi -= gamma_h * (img_weighted * dot3(img.direction, phi_hat));
    }

    (f_theta, f_phi)
}

// ---------------------------------------------------------------------------
// Normalisation integral
// ---------------------------------------------------------------------------

/// Compute the total radiated power proportionality constant by integrating
/// `(|F_θ|² + |F_φ|²) sin θ` over the sphere (or upper hemisphere for PEC).
///
/// For free space: integrates θ ∈ [0°, 180°] (full sphere).
/// For PEC ground: integrates θ ∈ [0°, 90°] (upper hemisphere only, since
/// no radiation exists below the ground plane).
///
/// Returns the normalisation denominator `∫ U dΩ` (in sr × [|F|²] units).
/// Compute the total radiated power normalisation integral.
///
/// Used by GPU acceleration paths (e.g. wgpu RP kernel) to obtain the same
/// `total_radiated` value that `compute_radiation_pattern` uses internally for
/// gain normalisation.
///
/// * `pec_ground` — `true` for a perfect-electric-conductor ground plane.
pub fn integrate_radiated_power(
    segs: &[Segment],
    i_vec: &[Complex64],
    freq_hz: f64,
    pec_ground: bool,
) -> f64 {
    integrate_radiated_power_inner(segs, i_vec, farfield_wavenumber(freq_hz), pec_ground)
}

/// The pattern's power normalisation integral `∫ U dΩ` over any ground (the upper
/// hemisphere over a ground plane, with its image or Fresnel field; the sphere in
/// free space), at the far field's wavenumber. It is the value
/// [`compute_radiation_pattern`] normalises by and [`radiation_efficiency`] turns
/// into η: compute it once per point and hand it to
/// [`compute_radiation_pattern_with_total`] and
/// [`gain_correction_db_from_integral`] (FND-412).
pub fn integrate_power(
    segs: &[Segment],
    i_vec: &[Complex64],
    freq_hz: f64,
    ground: &GroundModel,
) -> f64 {
    integrate_power_for_ground(segs, i_vec, farfield_wavenumber(freq_hz), ground)
}

/// Total-radiated-power normalisation integral that is aware of the ground
/// model. Ground planes (PEC or finite) integrate the upper hemisphere with the
/// corresponding far-field (image / Fresnel); free space integrates the sphere.
///
/// The one copy of the loop (FND-412): `integrate_radiated_power`, the device
/// route's entry, had its own, identical for free space and PEC. Each of the
/// 181 x 360 (91 x 360 over ground) terms is computed independently, a θ row per
/// task across the rayon pool, and the terms are then added serially in the
/// original `(it, ip)` order from `0.0`, so the sum is bit-identical to the serial
/// loop. Summing per-row partial sums instead would change the bits; the unit
/// test compares the result with the serial loop word for word. Measured at 1201
/// segments: 600 ms serial, 35 ms on 32 threads.
fn integrate_power_for_ground(
    segs: &[Segment],
    i_vec: &[Complex64],
    k: f64,
    ground: &GroundModel,
) -> f64 {
    use rayon::prelude::*;
    POWER_INTEGRALS.with(|c| c.set(c.get() + 1));
    let has_ground = !matches!(ground, GroundModel::FreeSpace);
    let (n_theta, theta_max_deg): (usize, f64) = if has_ground { (91, 90.0) } else { (181, 180.0) };
    let n_phi = 360usize;
    let d_theta = theta_max_deg.to_radians() / (n_theta as f64 - 1.0);
    let d_phi = 2.0 * PI / n_phi as f64;

    // One θ row's terms, in φ order. A row whose sin θ is zero (θ = 0°, 180°)
    // contributes nothing, as the serial loop skipped it.
    let row_terms = |it: usize| -> Vec<f64> {
        let theta_deg = it as f64 * theta_max_deg / (n_theta as f64 - 1.0);
        let sin_theta = theta_deg.to_radians().sin();
        if sin_theta == 0.0 {
            return Vec::new();
        }
        let w_theta = if it == 0 || it == n_theta - 1 {
            0.5 * d_theta
        } else {
            d_theta
        };
        (0..n_phi)
            .map(|ip| {
                let phi_deg = ip as f64;
                let (f_t, f_p) = match ground {
                    GroundModel::PerfectConductor => {
                        far_field_components_with_image(segs, i_vec, k, theta_deg, phi_deg)
                    }
                    GroundModel::SimpleFiniteGround { eps_r, sigma } => {
                        far_field_components_fresnel(
                            segs, i_vec, k, theta_deg, phi_deg, *eps_r, *sigma,
                        )
                    }
                    _ => far_field_components(segs, i_vec, k, theta_deg, phi_deg),
                };
                (f_t.norm_sqr() + f_p.norm_sqr()) * sin_theta * w_theta * d_phi
            })
            .collect()
    };
    let rows: Vec<Vec<f64>> = (0..n_theta).into_par_iter().map(row_terms).collect();
    let mut total = 0.0_f64;
    for row in &rows {
        for term in row {
            total += term;
        }
    }
    total
}

/// [`integrate_radiated_power`]'s integral: free space or a PEC ground, through
/// the one loop.
fn integrate_radiated_power_inner(
    segs: &[Segment],
    i_vec: &[Complex64],
    k: f64,
    pec_ground: bool,
) -> f64 {
    let ground = if pec_ground {
        GroundModel::PerfectConductor
    } else {
        GroundModel::FreeSpace
    };
    integrate_power_for_ground(segs, i_vec, k, &ground)
}

/// Compute the complex far-field θ and φ components with PEC ground image.
///
/// Adds the image contribution for each segment using the far-field PEC
/// image convention (position reflected about z=0, direction with x/y
/// components negated and z kept — see `pec_image_farfield`).
fn far_field_components_with_image(
    segs: &[Segment],
    i_vec: &[Complex64],
    k: f64,
    theta_deg: f64,
    phi_deg: f64,
) -> (Complex64, Complex64) {
    let (r_hat, theta_hat, phi_hat) = unit_vectors(theta_deg, phi_deg);

    let mut f_theta = Complex64::new(0.0, 0.0);
    let mut f_phi = Complex64::new(0.0, 0.0);

    for (n, seg) in segs.iter().enumerate() {
        let i_n = i_vec[n];

        // Direct contribution.
        let phase_arg = k * dot3(seg.midpoint, r_hat);
        let phase = Complex64::new(phase_arg.cos(), phase_arg.sin());
        let weighted = i_n * (seg.length * phase);
        f_theta += weighted * dot3(seg.direction, theta_hat);
        f_phi += weighted * dot3(seg.direction, phi_hat);

        // PEC image contribution.
        let img = pec_image_farfield(seg);
        let img_phase_arg = k * dot3(img.midpoint, r_hat);
        let img_phase = Complex64::new(img_phase_arg.cos(), img_phase_arg.sin());
        let img_weighted = i_n * (img.length * img_phase);
        f_theta += img_weighted * dot3(img.direction, theta_hat);
        f_phi += img_weighted * dot3(img.direction, phi_hat);
    }

    (f_theta, f_phi)
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Compute the far-field radiation pattern at a set of (θ, φ) points.
///
/// The returned [`FarFieldResult`] slice has the same length as `points`.
///
/// # Arguments
/// * `segs`     — flat segment list from [`crate::geometry::build_geometry`].
/// * `i_vec`    — solved current vector (one entry per segment).
/// * `freq_hz`  — operating frequency in Hz.
/// * `points`   — observation directions (θ, φ in degrees).
/// * `ground`   — ground model; `PerfectConductor` adds PEC image contribution
///   and restricts the pattern to the upper hemisphere (θ ≤ 90°).
pub fn compute_radiation_pattern(
    segs: &[Segment],
    i_vec: &[Complex64],
    freq_hz: f64,
    points: &[FarFieldPoint],
    ground: &GroundModel,
) -> Vec<FarFieldResult> {
    let total_radiated = integrate_power(segs, i_vec, freq_hz, ground);
    compute_radiation_pattern_with_total(segs, i_vec, freq_hz, points, ground, total_radiated)
}

/// What a solve's current per segment stands for, which decides how a pattern reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurrentShape {
    /// The value at the segment's middle of a current close to a sine between the nodes:
    /// the linear Hallén basis and the MPIE.
    Sine,
    /// One value for the whole segment: the pulse basis and the experimental solvers.
    Step,
}

impl CurrentShape {
    /// The shape of the currents a Hallén solve in `basis` gives.
    pub fn of_basis(basis: crate::HallenBasis) -> Self {
        match basis {
            crate::HallenBasis::Linear => Self::Sine,
            crate::HallenBasis::Pulse => Self::Step,
        }
    }
}

/// What a pattern is summed from, and what prices its gain: the one step between a solve
/// and [`radiation_pattern_and_gain_correction`], the same for every frontend (FND-511).
#[derive(Debug, Clone, Default)]
pub struct PatternInput {
    /// The elements the far field sums, each with one current over its length.
    pub segs: Vec<Segment>,
    /// The current of each.
    pub currents: Vec<Complex64>,
    /// The power the loads take, where it alone separates the input from what is radiated.
    loss_w: Option<f64>,
}

impl PatternInput {
    /// Currents close to a sine are read as the near field reads them ([`stretches`]):
    /// two elements a segment, each with the current at its middle. With one a segment the
    /// side lobes of a wire of three wavelengths are 1.4 dB off at ten segments a
    /// wavelength, with two 0.2 dB. Its efficiency is `1 − loss/input` where nothing but
    /// the loads takes power: no finite ground, and no network, whose loss is not known
    /// here. The other solvers keep a segment an element and the pattern's integral as
    /// their efficiency: measured, the pulse basis's patterns do not get better this way.
    /// The MPIE's do since its own basis is sines (FND-527): a full-wave wire in seven
    /// segments radiates 0.97 of its input read so and 0.91 with one element a segment,
    /// and its gain is 3.93 dBi and 3.63 where a fine mesh gives 3.90.
    pub fn of(
        segs: &[Segment],
        i_vec: &[Complex64],
        freq_hz: f64,
        ground: &GroundModel,
        shape: CurrentShape,
        stamps: &crate::DeckStamps,
    ) -> Self {
        if shape == CurrentShape::Step {
            return Self {
                segs: segs.to_vec(),
                currents: i_vec.to_vec(),
                loss_w: None,
            };
        }
        let lossy_ground = matches!(ground, GroundModel::SimpleFiniteGround { .. });
        let (elements, currents) = half_elements(segs, i_vec, farfield_wavenumber(freq_hz), ground);
        Self {
            segs: elements,
            currents,
            loss_w: (!lossy_ground && !stamps.has_networks)
                .then(|| structure_loss_w(i_vec, &stamps.diagonal)),
        }
    }

    /// The dB from directivity to gain. `total` is [`integrate_power`]'s value for these
    /// elements. `None` when no power goes in, or no more than the loads take.
    ///
    /// Above 0 dB where a negative resistance feeds the antenna: gain is over the input
    /// power, and more than that is radiated.
    pub fn gain_correction_db(&self, total: f64, freq_hz: f64, input_power: f64) -> Option<f64> {
        match self.loss_w {
            // A NaN input falls through to the check of η.
            Some(_) if input_power <= 0.0 => None,
            Some(loss) => correction_from_efficiency(1.0 - loss / input_power),
            None => gain_correction_db_from_integral(total, freq_hz, input_power),
        }
    }

    /// The dB from the average of the gains to the average power gain that checks the solve.
    ///
    /// That average is what the pattern radiates over what goes in: short of the loads' share
    /// it tells a bad mesh. Gains priced by the loads' loss average to `1 − loss/input` on any
    /// mesh, so the average is put back on the pattern's integral.
    pub fn average_gain_shift_db(&self, total: f64, freq_hz: f64, input_power: f64) -> f64 {
        let by_loss = self
            .loss_w
            .and_then(|_| self.gain_correction_db(total, freq_hz, input_power));
        match (
            by_loss,
            gain_correction_db_from_integral(total, freq_hz, input_power),
        ) {
            (Some(loss), Some(integral)) => integral - loss,
            _ => 0.0,
        }
    }
}

/// Two elements a segment, each half with the current [`stretches`] gives at its middle.
///
/// The stretches are taken with the images in place: a wire's foot on a perfect ground
/// carries its image's current on, and without them it is a free end with none (a quarter
/// wave in five segments then has 0.6 dB too little gain). The images' own elements are
/// left out, because the far field's sums add them.
fn half_elements(
    segs: &[Segment],
    i_vec: &[Complex64],
    k: f64,
    ground: &GroundModel,
) -> (Vec<Segment>, Vec<Complex64>) {
    let (all, i_all) = with_pec_images(segs, i_vec, ground);
    let halves = stretches(&all, &i_all, k);
    halves
        .iter()
        .take(2 * segs.len())
        .enumerate()
        .map(|(n, st)| {
            let seg = &segs[n / 2];
            // The first half runs along the segment, the second against it.
            let along = if n % 2 == 0 { 1.0 } else { -1.0 };
            let t = 0.5 * st.length;
            let at = |t: f64| [0, 1, 2].map(|i| st.from[i] + t * st.u[i]);
            let mut half = seg.clone();
            (half.start, half.end) = if n % 2 == 0 {
                (seg.start, seg.midpoint)
            } else {
                (seg.midpoint, seg.end)
            };
            half.midpoint = at(t);
            half.length = st.length;
            let current = st.node * (k * t).cos() + st.slope * (k * t).sin();
            (half, current * along)
        })
        .unzip()
}

/// The radiation pattern of one point and its gain correction, from ONE power
/// integral (FND-412).
///
/// The pattern's normalisation and the gain correction's efficiency are the same
/// sphere integral; each frontend used to compute it twice per point (once in
/// [`compute_radiation_pattern`], once in [`gain_correction_db`]). The CLI's CPU
/// pattern and both GUI pattern views go through here, so the integral is shared
/// in one place rather than per frontend. The results are
/// [`compute_radiation_pattern`]'s of the same elements, bit for bit; the correction is
/// [`PatternInput::gain_correction_db`]'s.
pub fn radiation_pattern_and_gain_correction(
    input: &PatternInput,
    freq_hz: f64,
    points: &[FarFieldPoint],
    ground: &GroundModel,
    input_power: f64,
) -> (Vec<FarFieldResult>, Option<f64>) {
    let (segs, i_vec) = (&input.segs[..], &input.currents[..]);
    let total = integrate_power(segs, i_vec, freq_hz, ground);
    (
        compute_radiation_pattern_with_total(segs, i_vec, freq_hz, points, ground, total),
        input.gain_correction_db(total, freq_hz, input_power),
    )
}

/// [`compute_radiation_pattern`] with its power integral already in hand:
/// `total_radiated` must be [`integrate_power`]'s value for the same currents,
/// frequency and ground (FND-412), so a caller that also needs the gain
/// correction or a device pattern's normalisation integrates the sphere once.
pub fn compute_radiation_pattern_with_total(
    segs: &[Segment],
    i_vec: &[Complex64],
    freq_hz: f64,
    points: &[FarFieldPoint],
    ground: &GroundModel,
    total_radiated: f64,
) -> Vec<FarFieldResult> {
    let k = farfield_wavenumber(freq_hz);

    let pec = matches!(ground, GroundModel::PerfectConductor);
    let finite = matches!(ground, GroundModel::SimpleFiniteGround { .. });
    // Any ground plane confines radiation to the upper hemisphere.
    let has_ground = pec || finite;
    // NEC-2's far field from the current moments (its `ffld`): R·E = -j·(η₀/4π)·k
    // times the sums `far_field_components` returns.
    let field_scale = Complex64::new(0.0, -ETA0 * k / (4.0 * PI));

    points
        .iter()
        .map(|pt| {
            // Below-ground points are null for any ground plane.
            if has_ground && pt.theta_deg > 90.0 {
                return FarFieldResult {
                    theta_deg: pt.theta_deg,
                    phi_deg: pt.phi_deg,
                    gain_total_dbi: -999.99,
                    gain_theta_dbi: -999.99,
                    gain_phi_dbi: -999.99,
                    axial_ratio: 0.0,
                    e_theta: Complex64::new(0.0, 0.0),
                    e_phi: Complex64::new(0.0, 0.0),
                };
            }

            let (f_t, f_p) = match ground {
                GroundModel::PerfectConductor => {
                    far_field_components_with_image(segs, i_vec, k, pt.theta_deg, pt.phi_deg)
                }
                GroundModel::SimpleFiniteGround { eps_r, sigma } => far_field_components_fresnel(
                    segs,
                    i_vec,
                    k,
                    pt.theta_deg,
                    pt.phi_deg,
                    *eps_r,
                    *sigma,
                ),
                _ => far_field_components(segs, i_vec, k, pt.theta_deg, pt.phi_deg),
            };
            let u_total = f_t.norm_sqr() + f_p.norm_sqr();
            let u_theta = f_t.norm_sqr();
            let u_phi = f_p.norm_sqr();

            let norm = if total_radiated > 0.0 {
                4.0 * PI / total_radiated
            } else {
                0.0
            };

            let gain_total_dbi = if u_total * norm > MIN_NORM_PATTERN {
                DB_FACTOR * (u_total * norm).log10()
            } else {
                -999.99
            };
            let gain_theta_dbi = if u_theta * norm > MIN_NORM_PATTERN {
                DB_FACTOR * (u_theta * norm).log10()
            } else {
                -999.99
            };
            let gain_phi_dbi = if u_phi * norm > MIN_NORM_PATTERN {
                DB_FACTOR * (u_phi * norm).log10()
            } else {
                -999.99
            };

            let axial_ratio = polarization_axial_ratio(f_t, f_p);

            FarFieldResult {
                theta_deg: pt.theta_deg,
                phi_deg: pt.phi_deg,
                gain_total_dbi,
                gain_theta_dbi,
                gain_phi_dbi,
                axial_ratio,
                e_theta: field_scale * f_t,
                e_phi: field_scale * f_p,
            }
        })
        .collect()
}

/// NEC-2's average power gain over an `RP` grid (RDPAT, nec2c `rdpat`): each
/// sample's linear gain weighted by the solid angle it stands for — its θ band
/// (half a band at the first and last θ) times its φ step (half at the first and
/// last φ) — over the sum of those weights. For a grid with θ ≥ 0 the sum is
/// NEC-2's own normalisation, the grid's solid angle; a grid through negative θ
/// covers the sphere twice and the sum counts it twice, which 4nec2's kernel
/// matches (FND-262). A null (−999.99 dB, also every point below a ground plane)
/// is a zero gain with its weight, not a skipped point. `None` when an axis has
/// fewer than two samples, where NEC-2 does not average.
///
/// `gains_dbi` are in the grid's order: φ outer, θ inner.
pub fn average_power_gain(
    gains_dbi: &[f64],
    n_theta: usize,
    n_phi: usize,
    theta0_deg: f64,
    d_theta_deg: f64,
    d_phi_deg: f64,
) -> Option<f64> {
    if n_theta < 2 || n_phi < 2 || gains_dbi.len() != n_theta * n_phi {
        return None;
    }
    let (mut sum, mut weights) = (0.0_f64, 0.0_f64);
    for (k, &g) in gains_dbi.iter().enumerate() {
        let (kth, kph) = (k % n_theta, k / n_theta);
        let theta = theta0_deg + kth as f64 * d_theta_deg;
        let lo = if kth == 0 {
            theta
        } else {
            theta - 0.5 * d_theta_deg
        };
        let hi = if kth == n_theta - 1 {
            theta
        } else {
            theta + 0.5 * d_theta_deg
        };
        let mut da =
            (d_phi_deg.to_radians() * (lo.to_radians().cos() - hi.to_radians().cos())).abs();
        if kph == 0 || kph == n_phi - 1 {
            da *= 0.5;
        }
        let linear = if g <= -900.0 {
            0.0
        } else {
            10f64.powf(g / 10.0)
        };
        sum += linear * da;
        weights += da;
    }
    (weights > 0.0).then(|| sum / weights)
}

/// Polarization axial ratio of a far-field point from its complex `E_θ`/`E_φ`
/// components, in NEC-2's convention: the **signed minor/major axis ratio** of the
/// polarization ellipse, in `[-1, 1]` — `0` = linear, `±1` = circular, and the
/// sign encodes the rotation sense.
///
/// Computed from the Stokes parameters: with `S0 = |E_θ|²+|E_φ|²` and
/// `S3 = 2·Im(E_θ·conj(E_φ))`, the ellipticity angle is `χ = ½·asin(S3/S0)` and
/// the axial ratio is `tan(χ)`. (The previous code reported `|E_θ|/|E_φ|`, which
/// is not an axial ratio at all — it ignored the relative phase that defines the
/// ellipse.)
pub fn polarization_axial_ratio(e_theta: Complex64, e_phi: Complex64) -> f64 {
    let s0 = e_theta.norm_sqr() + e_phi.norm_sqr();
    if s0 <= 1e-30 {
        return 0.0;
    }
    let s3 = 2.0 * (e_theta * e_phi.conj()).im;
    let chi = 0.5 * (s3 / s0).clamp(-1.0, 1.0).asin();
    chi.tan()
}

/// The polarization ellipse of `(E_θ, E_φ)` exactly as NEC-2's pattern routine
/// computes it (`RDPAT`; nec2c `rdpat`), so that a NEC-2D report prints NEC's own
/// tilt, axial ratio and sense: with `Δ` the phase of `E_φ` minus that of `E_θ`,
/// wrapped to the shorter way round, the tilt is `½·atan2(2|E_θ||E_φ|cos Δ,
/// |E_θ|² − |E_φ|²)`, the axis powers follow from it, and the sense is right-hand
/// for `Δ ≤ 0`. The axial ratio equals the magnitude of
/// [`polarization_axial_ratio`]; its sign is the sense.
pub fn polarization_ellipse(e_theta: Complex64, e_phi: Complex64) -> PolarizationEllipse {
    let ethm2 = e_theta.norm_sqr();
    let ephm2 = e_phi.norm_sqr();
    if ethm2 <= 1e-20 && ephm2 <= 1e-20 {
        return PolarizationEllipse {
            tilt_deg: 0.0,
            axial_ratio: 0.0,
            sense: PolarizationSense::None,
        };
    }
    let (etha, epha) = (e_theta.arg().to_degrees(), e_phi.arg().to_degrees());
    let mut dfaz = epha - etha;
    let dfaz2 = if epha >= 0.0 {
        dfaz - 360.0
    } else {
        dfaz + 360.0
    };
    if dfaz.abs() > dfaz2.abs() {
        dfaz = dfaz2;
    }
    let tstor1 = ethm2 - ephm2;
    let tstor2 = 2.0 * ethm2.sqrt() * ephm2.sqrt() * dfaz.to_radians().cos();
    let tilt = 0.5 * tstor2.atan2(tstor1);
    let (s, c) = tilt.sin_cos();
    let emajr2 = -tstor1 * s * s + tstor2 * s * c + ethm2;
    let eminr2 = (tstor1 * s * s - tstor2 * s * c + ephm2).max(0.0);
    let axial_ratio = (eminr2 / emajr2).sqrt();
    let sense = if axial_ratio <= 1e-5 {
        PolarizationSense::Linear
    } else if dfaz <= 0.0 {
        PolarizationSense::Right
    } else {
        PolarizationSense::Left
    };
    PolarizationEllipse {
        tilt_deg: tilt.to_degrees(),
        axial_ratio,
        sense,
    }
}

/// Build the list of (θ, φ) sample points described by an RP card.
///
/// The NEC RP card grid is:
///   θ ∈ [θ₀, θ₀ + (Nθ−1)·Δθ]  (Nθ points)
///   φ ∈ [φ₀, φ₀ + (Nφ−1)·Δφ]  (Nφ points)
///
/// The full set is the Cartesian product, row-major in φ (outer) then θ
/// (inner) — consistent with the NEC2 printout order.
pub fn rp_card_points(
    n_theta: u32,
    n_phi: u32,
    theta0: f64,
    phi0: f64,
    d_theta: f64,
    d_phi: f64,
) -> Vec<FarFieldPoint> {
    let nt = n_theta.max(1) as usize;
    let np = n_phi.max(1) as usize;
    let mut pts = Vec::with_capacity(nt * np);
    for ip in 0..np {
        let phi = phi0 + ip as f64 * d_phi;
        for it in 0..nt {
            let theta = theta0 + it as f64 * d_theta;
            pts.push(FarFieldPoint {
                theta_deg: theta,
                phi_deg: phi,
            });
        }
    }
    pts
}

// ---------------------------------------------------------------------------
// Pattern-grid bilinear interpolation
// ---------------------------------------------------------------------------

/// A regular (θ, φ) RP gain grid suitable for bilinear interpolation.
///
/// The grid covers:
///   θ ∈ [theta0_deg, theta0_deg + (n_theta−1) · d_theta_deg]  (n_theta points)
///   φ ∈ [phi0_deg,   phi0_deg   + (n_phi−1)   · d_phi_deg  ]  (n_phi   points)
///
/// Samples are stored in the same row-major order as [`rp_card_points`]:
/// outer index φ (0..n_phi), inner index θ (0..n_theta).
/// `gains[ip * n_theta + it]` is the total-gain (dBi) at θ index `it` and φ index `ip`.
#[derive(Debug, Clone)]
pub struct RpGainGrid {
    pub theta0_deg: f64,
    pub phi0_deg: f64,
    pub d_theta_deg: f64,
    pub d_phi_deg: f64,
    pub n_theta: usize,
    pub n_phi: usize,
    /// Total gain (dBi) values, stored in (φ-outer, θ-inner) row-major order.
    pub gains: Vec<f64>,
}

/// Bilinearly interpolate total gain (dBi) within an [`RpGainGrid`].
///
/// Returns `None` if the query point falls outside the grid bounds or if any
/// of the four surrounding grid corners holds a clamped null value (< −900 dBi).
///
/// # Documented tolerance
///
/// For a 10° grid step in both θ and φ, bilinear interpolation of smooth
/// radiation patterns (Hertzian dipole, half-wave dipole) away from axial
/// nulls stays within **0.5 dBi** of directly-computed values.  Near deep
/// nulls (surrounding corners ≤ −900 dBi) the function returns `None`; the
/// caller must handle that region separately.
pub fn bilinear_interp_gain(grid: &RpGainGrid, theta_deg: f64, phi_deg: f64) -> Option<f64> {
    let t_rel = (theta_deg - grid.theta0_deg) / grid.d_theta_deg;
    let p_rel = (phi_deg - grid.phi0_deg) / grid.d_phi_deg;

    if t_rel < 0.0 || p_rel < 0.0 {
        return None;
    }

    let it0 = t_rel.floor() as usize;
    let ip0 = p_rel.floor() as usize;
    let it1 = it0 + 1;
    let ip1 = ip0 + 1;

    if it1 >= grid.n_theta || ip1 >= grid.n_phi {
        return None;
    }

    let ft = t_rel - it0 as f64; // fractional position in θ cell
    let fp = p_rel - ip0 as f64; // fractional position in φ cell

    let idx = |ip: usize, it: usize| ip * grid.n_theta + it;
    let g00 = grid.gains[idx(ip0, it0)];
    let g10 = grid.gains[idx(ip0, it1)];
    let g01 = grid.gains[idx(ip1, it0)];
    let g11 = grid.gains[idx(ip1, it1)];

    // Reject any cell containing a clamped null corner.
    if g00 < -900.0 || g10 < -900.0 || g01 < -900.0 || g11 < -900.0 {
        return None;
    }

    let gain = (1.0 - ft) * (1.0 - fp) * g00
        + ft * (1.0 - fp) * g10
        + (1.0 - ft) * fp * g01
        + ft * fp * g11;

    Some(gain)
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Segment;
    use num_complex::Complex64;

    // -------------------------------------------------------------------------
    // FND-114 — a current source delivers power too
    // -------------------------------------------------------------------------

    fn one_metre_segment() -> Segment {
        Segment {
            tag: 1,
            tag_index: 1,
            wire: 1,
            abs_index: 0,
            global_index: 0,
            start: [0.0, 0.0, 0.0],
            end: [1.0, 0.0, 0.0],
            midpoint: [0.5, 0.0, 0.0],
            direction: [1.0, 0.0, 0.0],
            length: 1.0,
            radius: 0.001,
            part: crate::geometry::SegmentPart::Whole,
            cut_from: 0.0,
            tapered: false,
        }
    }

    /// The two serial copies of the sphere integral as they were before FND-412:
    /// the reference the parallel terms must sum to, bit for bit.
    fn power_for_ground_reference(
        segs: &[Segment],
        i_vec: &[Complex64],
        k: f64,
        ground: &GroundModel,
    ) -> f64 {
        let has_ground = !matches!(ground, GroundModel::FreeSpace);
        let (n_theta, theta_max_deg): (usize, f64) =
            if has_ground { (91, 90.0) } else { (181, 180.0) };
        let n_phi = 360usize;
        let d_theta = theta_max_deg.to_radians() / (n_theta as f64 - 1.0);
        let d_phi = 2.0 * PI / n_phi as f64;
        let mut total = 0.0_f64;
        for it in 0..n_theta {
            let theta_deg = it as f64 * theta_max_deg / (n_theta as f64 - 1.0);
            let sin_theta = theta_deg.to_radians().sin();
            if sin_theta == 0.0 {
                continue;
            }
            let w_theta = if it == 0 || it == n_theta - 1 {
                0.5 * d_theta
            } else {
                d_theta
            };
            for ip in 0..n_phi {
                let phi_deg = ip as f64;
                let (f_t, f_p) = match ground {
                    GroundModel::PerfectConductor => {
                        far_field_components_with_image(segs, i_vec, k, theta_deg, phi_deg)
                    }
                    GroundModel::SimpleFiniteGround { eps_r, sigma } => {
                        far_field_components_fresnel(
                            segs, i_vec, k, theta_deg, phi_deg, *eps_r, *sigma,
                        )
                    }
                    _ => far_field_components(segs, i_vec, k, theta_deg, phi_deg),
                };
                total += (f_t.norm_sqr() + f_p.norm_sqr()) * sin_theta * w_theta * d_phi;
            }
        }
        total
    }

    fn radiated_power_inner_reference(
        segs: &[Segment],
        i_vec: &[Complex64],
        k: f64,
        pec_ground: bool,
    ) -> f64 {
        let (n_theta, theta_max_deg): (usize, f64) =
            if pec_ground { (91, 90.0) } else { (181, 180.0) };
        let n_phi = 360usize;
        let d_theta = theta_max_deg.to_radians() / (n_theta as f64 - 1.0);
        let d_phi = 2.0 * PI / n_phi as f64;
        let mut total = 0.0_f64;
        for it in 0..n_theta {
            let theta_deg = it as f64 * theta_max_deg / (n_theta as f64 - 1.0);
            let th = theta_deg.to_radians();
            let sin_theta = th.sin();
            if sin_theta == 0.0 {
                continue;
            }
            let w_theta = if it == 0 || it == n_theta - 1 {
                0.5 * d_theta
            } else {
                d_theta
            };
            for ip in 0..n_phi {
                let phi_deg = ip as f64;
                let (f_t, f_p) = if pec_ground {
                    far_field_components_with_image(segs, i_vec, k, theta_deg, phi_deg)
                } else {
                    far_field_components(segs, i_vec, k, theta_deg, phi_deg)
                };
                let u = f_t.norm_sqr() + f_p.norm_sqr();
                total += u * sin_theta * w_theta * d_phi;
            }
        }
        total
    }

    /// FND-412: the one sphere integral, its terms computed across the pool and
    /// added in the serial order, is both old copies bit for bit — over free
    /// space, PEC and a finite ground, and through the device route's entry. A
    /// slanted 7-segment wire above ground with uneven complex currents, so no
    /// symmetry hides an ordering change.
    #[test]
    fn sphere_integral_is_bit_identical_to_the_serial_sum() {
        let dir = [0.6, 0.0, 0.8];
        let segs: Vec<Segment> = (0..7)
            .map(|m| {
                let t = m as f64 * 0.7 - 2.1;
                let mid = [dir[0] * t, 0.1 * t, 3.0 + dir[2] * t];
                let mut s = one_metre_segment();
                s.tag_index = m as u32 + 1;
                s.global_index = m;
                s.midpoint = mid;
                s.direction = dir;
                s.length = 0.7;
                s.start = [mid[0] - 0.35 * dir[0], mid[1], mid[2] - 0.35 * dir[2]];
                s.end = [mid[0] + 0.35 * dir[0], mid[1], mid[2] + 0.35 * dir[2]];
                s
            })
            .collect();
        let i_vec: Vec<Complex64> = (0..7)
            .map(|m| Complex64::new(1.0 / (1.0 + m as f64), 0.3 * (m as f64 - 2.5)))
            .collect();
        let k = 2.0 * PI / (C0 / 14.2e6);
        for ground in [
            GroundModel::FreeSpace,
            GroundModel::PerfectConductor,
            GroundModel::SimpleFiniteGround {
                eps_r: 13.0,
                sigma: 0.005,
            },
        ] {
            let got = integrate_power_for_ground(&segs, &i_vec, k, &ground);
            let want = power_for_ground_reference(&segs, &i_vec, k, &ground);
            assert_eq!(got.to_bits(), want.to_bits(), "{ground:?}: {got} != {want}");
        }
        for pec in [false, true] {
            let got = integrate_radiated_power_inner(&segs, &i_vec, k, pec);
            let want = radiated_power_inner_reference(&segs, &i_vec, k, pec);
            assert_eq!(got.to_bits(), want.to_bits(), "pec {pec}: {got} != {want}");
        }
    }

    /// FND-412: the gain correction's efficiency and the pattern's normalisation
    /// use the far field's one wavenumber, `2π/(C0/f)`, at a frequency where it
    /// and `2πf/C0` differ in the last bit (10 MHz), over a lossy ground with an
    /// input power that keeps η well inside (0, 1), so neither the clamp nor a
    /// coincidence of the two `k` hides a change. The expected values are formed
    /// here from the integral at the literal `k`, not through the functions under
    /// test, so restoring `2πf/C0` in the efficiency turns this red.
    #[test]
    fn efficiency_and_pattern_share_the_far_field_wavenumber_bit_for_bit() {
        let freq_hz = 10.0e6;
        let k_far = 2.0 * PI / (C0 / freq_hz);
        let k_solve = 2.0 * PI * freq_hz / C0;
        assert_ne!(
            k_far.to_bits(),
            k_solve.to_bits(),
            "the pinned frequency must separate the two expressions"
        );
        assert_eq!(farfield_wavenumber(freq_hz).to_bits(), k_far.to_bits());

        let dir = [0.6, 0.0, 0.8];
        let segs: Vec<Segment> = (0..5)
            .map(|m| {
                let t = m as f64 * 0.9 - 1.8;
                let mid = [dir[0] * t, 0.1 * t, 4.0 + dir[2] * t];
                let mut s = one_metre_segment();
                s.tag_index = m as u32 + 1;
                s.global_index = m;
                s.midpoint = mid;
                s.direction = dir;
                s.length = 0.9;
                s
            })
            .collect();
        let i_vec: Vec<Complex64> = (0..5)
            .map(|m| Complex64::new(1.0 / (1.0 + m as f64), 0.2 * (m as f64 - 2.0)))
            .collect();
        let ground = GroundModel::SimpleFiniteGround {
            eps_r: 13.0,
            sigma: 0.005,
        };

        let integral_far = integrate_power_for_ground(&segs, &i_vec, k_far, &ground);
        let p_rad = |k: f64, integral: f64| k * k * ETA0 / (32.0 * PI * PI) * integral;
        let input_power = 1.7 * p_rad(k_far, integral_far);
        let want = p_rad(k_far, integral_far) / input_power;
        assert!(want > 0.1 && want < 0.9, "η must not clamp: {want}");
        // The other expression gives other bits here, so the assertion below can
        // tell them apart.
        let integral_solve = integrate_power_for_ground(&segs, &i_vec, k_solve, &ground);
        let other = p_rad(k_solve, integral_solve) / input_power;
        assert_ne!(other.to_bits(), want.to_bits(), "the two k must give two η");

        let got = radiation_efficiency(&segs, &i_vec, freq_hz, &ground, input_power);
        assert_eq!(got.to_bits(), want.to_bits(), "η: {got} != {want}");
        assert_eq!(
            efficiency_from_integral(integral_far, freq_hz, input_power).to_bits(),
            want.to_bits()
        );
        // The pattern normalises by the same integral.
        assert_eq!(
            integrate_power(&segs, &i_vec, freq_hz, &ground).to_bits(),
            integral_far.to_bits()
        );
        // And the shared helper's correction is the wrapper's.
        let (_, delta) = radiation_pattern_and_gain_correction(
            &an_element_a_segment(&segs, &i_vec),
            freq_hz,
            &[FarFieldPoint {
                theta_deg: 45.0,
                phi_deg: 0.0,
            }],
            &ground,
            input_power,
        );
        let wrapper = gain_correction_db(&segs, &i_vec, freq_hz, &ground, input_power);
        assert_eq!(delta.map(f64::to_bits), wrapper.map(f64::to_bits));
        assert_eq!(
            delta.map(f64::to_bits),
            Some((10.0 * want.log10()).to_bits())
        );
    }

    /// The pattern input of a solver whose currents are steps.
    fn an_element_a_segment(segs: &[Segment], i_vec: &[Complex64]) -> PatternInput {
        let none = crate::DeckStamps::default();
        PatternInput::of(
            segs,
            i_vec,
            10.0e6,
            &GroundModel::FreeSpace,
            CurrentShape::Step,
            &none,
        )
    }

    /// FND-511, FND-527: only sine-shaped currents are read as halves and priced by their
    /// loss. The pulse basis's go to the sums as they are.
    #[test]
    fn only_sine_shaped_currents_are_read_from_halves() {
        use CurrentShape::{Sine, Step};
        assert_eq!(CurrentShape::of_basis(crate::HallenBasis::Linear), Sine);
        assert_eq!(CurrentShape::of_basis(crate::HallenBasis::Pulse), Step);
        let (segs, i_vec) = hertzian_segment(0.4);
        let stamps = crate::DeckStamps {
            diagonal: vec![Complex64::new(3.0, 0.0); segs.len()],
            ..Default::default()
        };
        let free = GroundModel::FreeSpace;
        let of = |b| PatternInput::of(&segs, &i_vec, 10.0e6, &free, b, &stamps);
        let same = of(Step);
        assert_eq!(same.currents, i_vec);
        assert_eq!(same.segs.len(), segs.len());
        assert_eq!(same.loss_w, None);
        let halves = of(Sine);
        assert_eq!(halves.segs.len(), 2 * segs.len());
        let pec = GroundModel::PerfectConductor;
        let over_pec = PatternInput::of(&segs, &i_vec, 10.0e6, &pec, Sine, &stamps);
        assert_eq!(over_pec.loss_w, halves.loss_w);
        assert_eq!(
            halves.loss_w,
            Some(structure_loss_w(&i_vec, &stamps.diagonal))
        );
        // The ground's share and a network's are not in the loads' loss.
        let soil = GroundModel::SimpleFiniteGround {
            eps_r: 13.0,
            sigma: 0.005,
        };
        let over = PatternInput::of(&segs, &i_vec, 10.0e6, &soil, Sine, &stamps);
        assert_eq!(over.loss_w, None);
        let net = crate::DeckStamps {
            has_networks: true,
            ..stamps.clone()
        };
        let with_net = PatternInput::of(&segs, &i_vec, 10.0e6, &free, Sine, &net);
        assert_eq!(with_net.loss_w, None);
    }

    /// FND-511: the gain by the loads' loss at its edges. A negative resistance feeds the
    /// antenna, so the gain is above the directivity; with no input power, or less than
    /// the loads take, there is no gain to state.
    #[test]
    fn a_gain_priced_by_the_loss_holds_at_its_edges() {
        let of = |loss| PatternInput {
            loss_w: Some(loss),
            ..Default::default()
        };
        let db = |loss, input| of(loss).gain_correction_db(1.0, 10.0e6, input);
        assert_eq!(db(0.0, 2.0), Some(0.0));
        assert!((db(1.0, 2.0).unwrap() + 3.010_299_956_6).abs() < 1e-9);
        assert!((db(-2.0, 2.0).unwrap() - 3.010_299_956_6).abs() < 1e-9);
        for (loss, input) in [
            (0.0, 0.0),
            (0.0, -1.0),
            (-1.0, -2.0),
            (2.0, 2.0),
            (3.0, 2.0),
        ] {
            assert_eq!(db(loss, input), None, "loss {loss}, input {input}");
        }
        assert_eq!(db(0.0, f64::NAN), None);
    }

    /// FND-412: `compute_radiation_pattern` is `compute_radiation_pattern_with_total`
    /// at its own integral, and the shared helper's pattern is that pattern — bit
    /// for bit, every field of every direction, over each ground — with one
    /// integral for the helper.
    #[test]
    fn the_pattern_with_its_integral_in_hand_is_the_same_pattern() {
        let (segs, i_vec) = hertzian_segment(0.4);
        let pts: Vec<FarFieldPoint> = [(0.0, 0.0), (30.0, 45.0), (90.0, 10.0), (120.0, 200.0)]
            .iter()
            .map(|&(t, p)| FarFieldPoint {
                theta_deg: t,
                phi_deg: p,
            })
            .collect();
        let bits = |r: &FarFieldResult| {
            [
                r.gain_total_dbi.to_bits(),
                r.gain_theta_dbi.to_bits(),
                r.gain_phi_dbi.to_bits(),
                r.axial_ratio.to_bits(),
                r.e_theta.re.to_bits(),
                r.e_theta.im.to_bits(),
                r.e_phi.re.to_bits(),
                r.e_phi.im.to_bits(),
            ]
        };
        for ground in [
            GroundModel::FreeSpace,
            GroundModel::PerfectConductor,
            GroundModel::SimpleFiniteGround {
                eps_r: 13.0,
                sigma: 0.005,
            },
        ] {
            let freq_hz = 10.0e6;
            let plain = compute_radiation_pattern(&segs, &i_vec, freq_hz, &pts, &ground);
            let total = integrate_power(&segs, &i_vec, freq_hz, &ground);
            let with =
                compute_radiation_pattern_with_total(&segs, &i_vec, freq_hz, &pts, &ground, total);
            let before = power_integrals_on_this_thread();
            let input = an_element_a_segment(&segs, &i_vec);
            let (helper, _) =
                radiation_pattern_and_gain_correction(&input, freq_hz, &pts, &ground, 1.0);
            assert_eq!(power_integrals_on_this_thread() - before, 1, "{ground:?}");
            for ((a, b), c) in plain.iter().zip(&with).zip(&helper) {
                assert_eq!(bits(a), bits(b), "{ground:?}");
                assert_eq!(bits(a), bits(c), "{ground:?}");
            }
        }
    }

    fn deck_with_ex(excitation_type: u32) -> nec_model::deck::NecDeck {
        let mut deck = nec_model::deck::NecDeck::new();
        deck.cards
            .push(nec_model::card::Card::Ex(nec_model::card::ExCard {
                excitation_type,
                tag: 1,
                segment: 1,
                i4: 0,
                voltage_real: 1.0,
                voltage_imag: 0.0,
                polarization_deg: 0.0,
                polarization_ratio: 0.0,
                theta_inc: 0.0,
                phi_inc: 0.0,
            }));
        deck
    }

    /// The defect: `apply_ex` never writes `v` for a current source, so `v_vec`
    /// is all zeros and this returned EXACTLY 0.0 — which
    /// `gain_correction_db`'s `input_power <= 0.0` guard reads as "no
    /// correction", and the GUI's `unwrap_or(0.0)` then reports directivity as
    /// gain.
    #[test]
    fn a_current_source_delivers_power_when_its_port_voltage_is_known() {
        let deck = deck_with_ex(4);
        let segs = [one_metre_segment()];
        let v_vec = [Complex64::new(0.0, 0.0)]; // what apply_ex actually leaves
        let i_vec = [Complex64::new(1.0, 0.0)]; // 1 A impressed
        let port = Complex64::new(80.0, 0.0);

        let p = feedpoint_input_power(&deck, &segs, &v_vec, &i_vec, Some(port));
        assert!(
            (p - 40.0).abs() < 1e-12,
            "0.5 * Re(80 * conj(1)) = 40 W, got {p}"
        );
    }

    /// And without a port voltage it must decline, NOT fall back to the
    /// delta-gap expression. The fallback is the bug: it would price this
    /// feedpoint from an excitation vector that is all zeros and hand back a
    /// confident 0.0.
    #[test]
    fn a_current_source_without_a_port_voltage_is_skipped_not_guessed() {
        let deck = deck_with_ex(4);
        let segs = [one_metre_segment()];
        let v_vec = [Complex64::new(7.0, 0.0)]; // deliberately NOT zero
        let i_vec = [Complex64::new(1.0, 0.0)];

        let p = feedpoint_input_power(&deck, &segs, &v_vec, &i_vec, None);
        assert_eq!(
            p, 0.0,
            "a current source with no port voltage must contribute nothing, \
             not 0.5 * Re(7 * conj(1)) = 3.5 from the wrong formula"
        );
    }

    /// Negative control: the delta-gap drive, which always worked, must be
    /// untouched — and must ignore the port voltage entirely.
    #[test]
    fn a_delta_gap_still_uses_its_excitation_vector() {
        let deck = deck_with_ex(0);
        let segs = [one_metre_segment()];
        let v_vec = [Complex64::new(2.0, 0.0)];
        let i_vec = [Complex64::new(1.0, 0.0)];

        let p = feedpoint_input_power(&deck, &segs, &v_vec, &i_vec, None);
        assert!((p - 1.0).abs() < 1e-12, "0.5 * Re(2 * 1) = 1 W, got {p}");
        let with_port = feedpoint_input_power(
            &deck,
            &segs,
            &v_vec,
            &i_vec,
            Some(Complex64::new(999.0, 0.0)),
        );
        assert!(
            (with_port - 1.0).abs() < 1e-12,
            "a delta gap must ignore the port voltage, got {with_port}"
        );
    }

    #[test]
    fn axial_ratio_linear_circular_limits() {
        let c = Complex64::new;
        // Purely θ-polarized (E_φ = 0) → linear → 0.
        assert!(polarization_axial_ratio(c(1.0, 0.0), c(0.0, 0.0)).abs() < 1e-12);
        // Purely φ-polarized → linear → 0.
        assert!(polarization_axial_ratio(c(0.0, 0.0), c(2.0, 0.0)).abs() < 1e-12);
        // Two components in phase → linear (tilted) → 0.
        assert!(polarization_axial_ratio(c(1.0, 0.0), c(1.0, 0.0)).abs() < 1e-12);
        // Equal magnitude, 90° out of phase → circular → |AR| = 1.
        assert!((polarization_axial_ratio(c(1.0, 0.0), c(0.0, 1.0)).abs() - 1.0) < 1e-9);
        // Opposite handedness flips the sign.
        let rh = polarization_axial_ratio(c(1.0, 0.0), c(0.0, 1.0));
        let lh = polarization_axial_ratio(c(1.0, 0.0), c(0.0, -1.0));
        assert!(
            (rh + lh).abs() < 1e-9,
            "opposite senses cancel: {rh} vs {lh}"
        );
        // A 2:1 elliptical case stays within [-1, 1].
        let ar = polarization_axial_ratio(c(2.0, 0.0), c(0.0, 1.0));
        assert!(
            ar.abs() > 0.0 && ar.abs() < 1.0,
            "elliptical AR {ar} in (0,1)"
        );
    }

    /// Build a simple z-axis λ/2 dipole segment list (single segment, centred
    /// at origin).  In the far-field this is the textbook Hertzian-dipole
    /// limit: maximum gain at θ = 90°, zero at θ = 0° / 180°.
    fn hertzian_segment(length: f64) -> (Vec<Segment>, Vec<Complex64>) {
        let half = length / 2.0;
        let seg = Segment {
            tag: 1,
            tag_index: 1,
            wire: 1,
            abs_index: 0,
            global_index: 0,
            start: [0.0, 0.0, -half],
            end: [0.0, 0.0, half],
            midpoint: [0.0, 0.0, 0.0],
            direction: [0.0, 0.0, 1.0],
            length,
            radius: 1e-4,
            part: crate::geometry::SegmentPart::Whole,
            cut_from: 0.0,
            tapered: false,
        };
        let i = vec![Complex64::new(1.0, 0.0)];
        (vec![seg], i)
    }

    #[test]
    fn hertzian_dipole_max_gain_at_equator() {
        let (segs, i_vec) = hertzian_segment(0.01); // very short → Hertzian limit
        let freq_hz = 14.2e6;
        let pts = vec![
            FarFieldPoint {
                theta_deg: 90.0,
                phi_deg: 0.0,
            },
            FarFieldPoint {
                theta_deg: 0.0,
                phi_deg: 0.0,
            },
        ];
        let results =
            compute_radiation_pattern(&segs, &i_vec, freq_hz, &pts, &GroundModel::FreeSpace);

        // θ = 90° → maximum, should be close to Hertzian-dipole directivity ≈ 1.76 dBi.
        assert!(
            results[0].gain_total_dbi > 1.0 && results[0].gain_total_dbi < 3.0,
            "θ=90° gain = {} dBi, expected ≈ 1.76 dBi",
            results[0].gain_total_dbi
        );
        // θ = 0° → null
        assert!(
            results[1].gain_total_dbi < -10.0,
            "θ=0° gain = {} dBi, expected deep null",
            results[1].gain_total_dbi
        );
    }

    #[test]
    fn hertzian_dipole_only_theta_polarised() {
        let (segs, i_vec) = hertzian_segment(0.01);
        let pts = vec![FarFieldPoint {
            theta_deg: 90.0,
            phi_deg: 0.0,
        }];
        let results =
            compute_radiation_pattern(&segs, &i_vec, 14.2e6, &pts, &GroundModel::FreeSpace);

        // z-axis dipole at equator: all energy in E_θ, zero in E_φ.
        assert!(
            results[0].gain_phi_dbi < -10.0,
            "phi component should be negligible: {} dBi",
            results[0].gain_phi_dbi
        );
        assert!(
            results[0].gain_theta_dbi > 0.0,
            "theta component should be positive: {} dBi",
            results[0].gain_theta_dbi
        );
    }

    #[test]
    fn rp_card_points_count() {
        let pts = rp_card_points(3, 4, 0.0, 0.0, 45.0, 90.0);
        assert_eq!(pts.len(), 12); // 3 × 4
    }

    #[test]
    fn rp_card_points_values() {
        let pts = rp_card_points(2, 2, 10.0, 20.0, 30.0, 40.0);
        // outer loop = phi, inner = theta
        assert!((pts[0].theta_deg - 10.0).abs() < 1e-10);
        assert!((pts[0].phi_deg - 20.0).abs() < 1e-10);
        assert!((pts[1].theta_deg - 40.0).abs() < 1e-10);
        assert!((pts[1].phi_deg - 20.0).abs() < 1e-10);
        assert!((pts[2].theta_deg - 10.0).abs() < 1e-10);
        assert!((pts[2].phi_deg - 60.0).abs() < 1e-10);
    }

    #[test]
    fn pec_ground_image_direction_vertical() {
        let seg = Segment {
            tag: 1,
            tag_index: 1,
            wire: 1,
            abs_index: 0,
            global_index: 0,
            start: [0.0, 0.0, 1.0],
            end: [0.0, 0.0, 3.0],
            midpoint: [0.0, 0.0, 2.0],
            direction: [0.0, 0.0, 1.0],
            length: 2.0,
            radius: 1e-4,
            part: crate::geometry::SegmentPart::Whole,
            cut_from: 0.0,
            tapered: false,
        };
        let img = pec_image_farfield(&seg);
        // Position reflected about z = 0.
        assert!((img.midpoint[2] + 2.0).abs() < 1e-12);
        // Vertical component: same sign (+z → +z).
        assert!((img.direction[2] - 1.0).abs() < 1e-12);
        // Horizontal components: negated (0 → 0 here, trivially).
        assert!(img.direction[0].abs() < 1e-12);
    }

    #[test]
    fn pec_ground_image_direction_horizontal() {
        let seg = Segment {
            tag: 1,
            tag_index: 1,
            wire: 1,
            abs_index: 0,
            global_index: 0,
            start: [-1.0, 0.0, 2.0],
            end: [1.0, 0.0, 2.0],
            midpoint: [0.0, 0.0, 2.0],
            direction: [1.0, 0.0, 0.0],
            length: 2.0,
            radius: 1e-4,
            part: crate::geometry::SegmentPart::Whole,
            cut_from: 0.0,
            tapered: false,
        };
        let img = pec_image_farfield(&seg);
        // Position reflected: z negated.
        assert!((img.midpoint[2] + 2.0).abs() < 1e-12);
        // Horizontal: x negated (−1), z unchanged (0).
        assert!((img.direction[0] + 1.0).abs() < 1e-12);
        assert!(img.direction[2].abs() < 1e-12);
    }

    #[test]
    fn pec_ground_vertical_dipole_at_origin_doubles_field() {
        // A z-directed Hertzian dipole at the origin above a PEC plane.
        // The image is also at the origin (z=0) with the same direction (+z).
        // At the equator (θ = 90°): field doubles compared to free space.
        // Total radiated power integrates over upper hemisphere only, so
        // the normalisation factor changes too; directivity is 2× the free-space
        // value (≈ +3 dB), giving ≈ 4.77 dBi for a Hertzian dipole at z = 0.
        let (segs, i_vec) = hertzian_segment(0.01);
        let freq_hz = 14.2e6;
        let pts = vec![FarFieldPoint {
            theta_deg: 90.0,
            phi_deg: 0.0,
        }];
        let free = compute_radiation_pattern(&segs, &i_vec, freq_hz, &pts, &GroundModel::FreeSpace);
        let pec =
            compute_radiation_pattern(&segs, &i_vec, freq_hz, &pts, &GroundModel::PerfectConductor);

        // PEC directivity at equator should be ≈ free-space + 3 dB.
        // Hertzian dipole free-space max ≈ 1.76 dBi; with PEC ≈ 4.77 dBi.
        let delta_db = pec[0].gain_total_dbi - free[0].gain_total_dbi;
        assert!(
            (delta_db - 3.0).abs() < 0.1,
            "expected PEC boost ≈ +3 dB at equator, got {:.3} dB",
            delta_db
        );
    }

    #[test]
    fn pec_ground_below_horizon_returns_null() {
        // Points below the ground plane (θ > 90°) must return −999.99 dB for PEC.
        let (segs, i_vec) = hertzian_segment(0.01);
        let pts = vec![FarFieldPoint {
            theta_deg: 120.0,
            phi_deg: 0.0,
        }];
        let results =
            compute_radiation_pattern(&segs, &i_vec, 14.2e6, &pts, &GroundModel::PerfectConductor);
        assert!(
            (results[0].gain_total_dbi + 999.99).abs() < 1e-6,
            "below-ground point should be -999.99 dB, got {}",
            results[0].gain_total_dbi
        );
    }

    // ── Proptest sweeps (BL-IMPR-010) ────────────────────────────────────

    use proptest::prelude::*;

    /// Build a Hertzian-dipole RP grid with 10° step in θ and φ.
    ///
    /// θ range: 10°..170° (17 points), φ range: 0°..360° (37 points).
    /// Gains stored in (φ-outer, θ-inner) order matching [`rp_card_points`].
    fn hertzian_10deg_grid() -> RpGainGrid {
        let (segs, i_vec) = hertzian_segment(0.01);
        let freq_hz = 14.2e6;
        let theta0 = 10.0_f64;
        let phi0 = 0.0_f64;
        let d_theta = 10.0_f64;
        let d_phi = 10.0_f64;
        let n_theta = 17usize;
        let n_phi = 37usize;

        let pts = rp_card_points(n_theta as u32, n_phi as u32, theta0, phi0, d_theta, d_phi);
        let results =
            compute_radiation_pattern(&segs, &i_vec, freq_hz, &pts, &GroundModel::FreeSpace);

        RpGainGrid {
            theta0_deg: theta0,
            phi0_deg: phi0,
            d_theta_deg: d_theta,
            d_phi_deg: d_phi,
            n_theta,
            n_phi,
            gains: results.iter().map(|r| r.gain_total_dbi).collect(),
        }
    }

    proptest! {
        /// Documented tolerance for BL-IMPR-010:
        ///
        /// For the 10° RP grid (θ and φ step), bilinear interpolation of a
        /// Hertzian-dipole pattern at arbitrary interior points stays within
        /// **0.5 dBi** of directly-computed values, provided the query and
        /// all four surrounding grid corners are away from axial nulls.
        ///
        /// Query domain is restricted to θ ∈ [20°, 160°] to keep all four
        /// surrounding corners inside the 10°–170° grid range and well clear
        /// of the on-axis nulls at θ = 0° / 180°.
        #[test]
        fn proptest_pattern_interp_within_tolerance(
            theta_deg in 20.0_f64..=160.0_f64,
            phi_deg in 10.0_f64..=350.0_f64,
        ) {
            let grid = hertzian_10deg_grid();
            let (segs, i_vec) = hertzian_segment(0.01);
            let freq_hz = 14.2e6;

            // Compute gain directly at the query point.
            let pts = vec![FarFieldPoint { theta_deg, phi_deg }];
            let direct = compute_radiation_pattern(
                &segs, &i_vec, freq_hz, &pts, &GroundModel::FreeSpace,
            );
            let direct_gain = direct[0].gain_total_dbi;

            // Obtain bilinear estimate; if a null corner is present, skip.
            if let Some(interp_gain) = bilinear_interp_gain(&grid, theta_deg, phi_deg) {
                // Both values must be non-null for a meaningful comparison.
                if direct_gain > -900.0 {
                    prop_assert!(
                        (interp_gain - direct_gain).abs() <= 0.5,
                        "bilinear interp error {:.4} dBi > 0.5 dBi at θ={:.2}° φ={:.2}° \
                         (interp={:.4}, direct={:.4})",
                        (interp_gain - direct_gain).abs(),
                        theta_deg, phi_deg, interp_gain, direct_gain
                    );
                }
            }
        }
    }

    /// PAR-011: NEC-2's polarization ellipse, from the field nec2c printed to the
    /// tilt, axial ratio and sense it printed beside it (nec2c 1.3.1, 2026-10-15:
    /// two crossed dipoles fed in quadrature, both senses, and the dipole rows of
    /// the nec2dxs fixture `dip_free`). The inputs are rounded as printed, so the
    /// tilt is compared modulo 180° — at exactly ±90° the sign of a rounded cos Δ
    /// picks the branch, and both name the same axis.
    #[test]
    fn the_polarization_ellipse_is_nec2s() {
        use PolarizationSense::*;
        // |E_θ|, ∠E_θ, |E_φ|, ∠E_φ, then NEC's axial ratio, tilt, sense.
        let rows = [
            (
                6.4843e-01, -112.01, 6.8435e-01, -21.56, 0.9470, -85.80, Left,
            ),
            (4.7485e-01, -111.09, 6.8052e-01, -22.46, 0.6972, 88.13, Left),
            (2.3813e-01, -109.88, 6.7618e-01, -23.58, 0.3512, 88.52, Left),
            (4.9479e-01, -76.82, 6.5331e-01, 13.18, 0.7574, -90.00, Left),
            (2.7589e-12, 70.69, 6.7402e-01, -24.27, 0.0, -90.00, Linear),
            (
                4.7652e-01, -133.05, 6.7852e-01, 139.34, 0.7005, 86.71, Right,
            ),
            (
                2.3834e-01, -134.03, 6.7577e-01, 139.89, 0.3516, 88.42, Right,
            ),
            (
                5.0047e-01, -166.82, 6.4591e-01, 103.18, 0.7748, -90.00, Right,
            ),
            (4.63638e-02, -121.89, 0.0, 0.0, 0.0, 0.0, Linear),
            (5.41887e-12, 58.11, 0.0, 0.0, 0.0, 0.0, None),
        ];
        for (mt, at, mp, ap, ar, tilt, sense) in rows {
            let e = polarization_ellipse(
                Complex64::from_polar(mt, f64::to_radians(at)),
                Complex64::from_polar(mp, f64::to_radians(ap)),
            );
            let dt = (e.tilt_deg - tilt).rem_euclid(180.0);
            let dt = dt.min(180.0 - dt);
            assert!(
                e.sense == sense && (e.axial_ratio - ar).abs() < 1e-4 && dt < 0.1,
                "{mt} {at} {mp} {ap}: {e:?}, nec2c {ar} {tilt} {sense:?}"
            );
            // The unsigned ratio is the signed one's magnitude, its sign the sense.
            let signed = polarization_axial_ratio(
                Complex64::from_polar(mt, f64::to_radians(at)),
                Complex64::from_polar(mp, f64::to_radians(ap)),
            );
            assert!(
                (signed.abs() - e.axial_ratio).abs() < 1e-9,
                "{signed} {e:?}"
            );
            match sense {
                Right => assert!(signed > 0.0, "{signed}"),
                Left => assert!(signed < 0.0, "{signed}"),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod near_field_tests {
    //! FND-558: the closed fields of a [`Stretch`], and the currents at the nodes.

    use super::*;

    fn segments(cards: &str) -> Vec<Segment> {
        let deck = nec_parser::parse(&format!("CE\n{cards}GE 0\nEN\n"))
            .expect("parses")
            .deck;
        crate::build_geometry(&deck).expect("geometry")
    }

    /// `(E/η0, H)` times `4π` by quadrature of the current elements' fields. An element's
    /// field is that of its current and of the charges at its ends, so the sum is the
    /// stretch's with a charge where its current stops, which is what the closed form gives.
    fn by_quadrature(st: &Stretch, p: [f64; 3], k: f64) -> ([Complex64; 3], [Complex64; 3]) {
        const PANELS: usize = 2000;
        let step = st.length / PANELS as f64;
        let mut e = [Complex64::new(0.0, 0.0); 3];
        let mut h = e;
        for n in 0..PANELS {
            for m in 0..8 {
                let t = (n as f64 + 0.5 * (1.0 + crate::matrix::GL_N8[m])) * step;
                let i = st.node * (k * t).cos() + st.slope * (k * t).sin();
                let il = i * (0.5 * step * crate::matrix::GL_W8[m]);
                let d = [0, 1, 2].map(|a| p[a] - st.from[a] - t * st.u[a]);
                let f = hertzian_element_field(st.u, d, k, il).expect("off the wire");
                let r = dot3(d, d).sqrt();
                let turn = cross3(st.u, d);
                let g = il
                    * Complex64::from_polar(1.0, -k * r)
                    * Complex64::new(1.0 / (r * r * r), k / (r * r));
                for a in 0..3 {
                    e[a] += f[a];
                    h[a] += g * turn[a];
                }
            }
        }
        (e, h)
    }

    #[test]
    fn a_stretch_s_closed_field_is_the_quadrature_of_its_current_elements() {
        let u = [0.36, 0.48, 0.8];
        let square = [0.8, -0.6, 0.0];
        let st = Stretch {
            from: [0.3, -0.2, 0.5],
            u,
            length: 0.12,
            radius: 1e-3,
            node: Complex64::new(0.7, -0.4),
            slope: Complex64::new(-1.3, 2.1),
        };
        for k in [0.3, 5.0] {
            // Beside the stretch, off either end, and along its own line.
            for (z, rho) in [
                (0.05, 0.01),
                (0.12, 0.03),
                (-0.04, 0.02),
                (0.3, 0.5),
                (0.06, 40.0),
                (0.2, 2e-3),
            ] {
                let p = [0, 1, 2].map(|a| st.from[a] + z * u[a] + rho * square[a]);
                let (got, want) = (stretch_field(&st, p, k), by_quadrature(&st, p, k));
                for (what, g, w) in [("E", got.0, want.0), ("H", got.1, want.1)] {
                    let size = w.iter().map(Complex64::norm_sqr).sum::<f64>().sqrt();
                    let off = (0..3).map(|a| (g[a] - w[a]).norm_sqr()).sum::<f64>().sqrt();
                    assert!(
                        off < 1e-8 * size,
                        "{what} at z {z}, rho {rho}, k {k}: {g:?} for {w:?}"
                    );
                }
            }
        }
    }

    /// A node whose currents did not add to nothing would leave a point charge in the field.
    #[test]
    fn the_currents_into_every_node_add_to_nothing_and_each_half_keeps_its_midpoint_s() {
        let k = 0.6;
        for cards in [
            // A bend, one card written backwards.
            "GW 1 7 0 0 0 1 0 1 .001\nGW 2 5 2 0 0 1 0 1 .001\n",
            // A junction of unlike wires and pieces.
            "GW 1 7 0 0 -2 0 0 0 .01\nGW 2 5 0 0 0 1 0 0 .001\nGW 3 9 0 0 0 -1 0 0 .002\n",
            // A closed loop.
            "GW 1 5 0 0 0 1 0 0 .001\nGW 2 5 1 0 0 0 0 1 .001\nGW 3 5 0 0 1 0 0 0 .001\n",
        ] {
            let segs = segments(cards);
            let currents: Vec<Complex64> = (0..segs.len())
                .map(|n| Complex64::new(1.0 + 0.3 * n as f64, 2.0 - 0.7 * (n * n % 11) as f64))
                .collect();
            let sts = stretches(&segs, &currents, k);
            for a in &sts {
                let out: Complex64 = sts
                    .iter()
                    .filter(|b| (0..3).all(|x| (a.from[x] - b.from[x]).abs() < 1e-9))
                    .map(|b| b.node)
                    .sum();
                assert!(out.norm() < 1e-9, "{cards}: {out} at {:?}", a.from);
            }
            for (n, half) in sts.iter().enumerate() {
                let (sin, cos) = (k * half.length).sin_cos();
                let sense = if n % 2 == 0 { 1.0 } else { -1.0 };
                let mid = (half.node * cos + half.slope * sin) * sense;
                assert!((mid - currents[n / 2]).norm() < 1e-9, "{cards}: half {n}");
            }
        }
    }

    #[test]
    fn a_point_is_inside_a_wire_nearer_its_axis_than_its_radius() {
        let segs = segments("GW 1 3 0 0 0 0 0 3 .01\n");
        let at = |x: f64, z: f64| NearFieldPoint { x, y: 0.0, z };
        let points = [at(0.0, 1.0), at(0.009, 2.2), at(0.01, 1.0), at(0.0, 3.01)];
        assert_eq!(points_inside_wires(&segs, &points), 2);
    }

    /// NEC-2's share has its own pole, at `ka = 1.12`: there it is no longer a share.
    #[test]
    fn a_wire_too_thick_for_the_share_of_charge_still_has_one() {
        let segs = segments("GW 1 5 0 0 0 0 0 .02 .01\nGW 2 5 0 0 .02 0 0 .04 .001\n");
        let currents: Vec<Complex64> = (0..segs.len())
            .map(|n| Complex64::new(n as f64, 0.5))
            .collect();
        let sts = stretches(&segs, &currents, 112.29);
        let at_the_step = |radius: f64| {
            let mut found = sts
                .iter()
                .filter(|s| s.radius == radius && (s.from[2] - 0.02).abs() < 1e-9);
            let one = found.next().expect("an arm").slope;
            assert!(found.next().is_none());
            one
        };
        let (thick, thin) = (at_the_step(0.01), at_the_step(0.001));
        let ratio = thick / thin;
        assert!(
            (1.0..4.0).contains(&ratio.re) && ratio.im.abs() < 1e-9,
            "{ratio}"
        );
    }
}
