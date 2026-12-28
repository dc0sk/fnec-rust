// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Sommerfeld half-space reflected-field kernel for near-ground impedance
//! (PH9-CHK-006).
//!
//! fnec's default finite-ground model multiplies the method-of-images reflection
//! by a single **normal-incidence** scalar Fresnel coefficient
//! ([`crate::matrix`]). That reproduces nec2c's reflection-coefficient method
//! (GN0) for heights ≥ ~0.1 λ but misses the **surface wave** below that, where the
//! exact Sommerfeld solution (nec2c GN2) diverges from it — at 0.025 λ the scalar/RCM
//! radiation-resistance delta has the *wrong sign* (see
//! `docs/ph9-chk-006-sommerfeld-ground.md`).
//!
//! This module implements the exact reflected field for a **horizontal** electric
//! dipole over a lossy half-space as a 1-D Sommerfeld integral. The derivation (plane-
//! wave / angular spectrum, azimuth reduced to `J0 ± J2`; validated in
//! `studies/sommerfeld-ground/`) gives, for an x-directed source element and an
//! observation displaced by `ρ` **along the dipole axis** (both at heights whose sum
//! is `d = z + z'`):
//!
//! ```text
//! E_x^refl(ρ, d) = (k0·η0 / 8π) ∫_0^∞ (λ/kz0) e^{-j kz0 d}
//!                    [ R_TE (J0(λρ)+J2(λρ)) − R_TM (kz0²/k0²)(J0(λρ)−J2(λρ)) ] dλ
//! ```
//!
//! with `kz0 = √(k0²−λ²)` (Im ≤ 0), `R_TE = (kz0−kz1)/(kz0+kz1)`,
//! `R_TM = (εc·kz0−kz1)/(εc·kz0+kz1)`, `kz1 = √(kg²−λ²)`, `kg = k0√εc`,
//! `εc = εr − jσ/(ωε0)`. The horizontal dipole excites both TE and TM; the surface
//! wave lives in the TM (`R_TM`) term's Zenneck pole.
//!
//! The integral is evaluated with the substitution `λ = k0·sinθ` (propagating,
//! θ ∈ [0, π/2]) and `λ = k0·cosh t` (evanescent, t ∈ [0, ∞)), which cancels the
//! integrable `1/kz0` singularity at `λ = k0` analytically — giving machine-precision
//! agreement with the exact opposite-current image field in the PEC limit.

use num_complex::Complex64;

use crate::constants::{C0, EPS0, ETA0};

/// Complex relative permittivity of the ground: `εc = εr − j σ/(ω ε0)`.
///
/// A **negative** `sigma` is NEC's other form of the card: `|SIG|` is the
/// imaginary part of the relative permittivity itself, `εc = εr − j·|SIG|`
/// (nec2c `main.c`: `sig = −sig/(59.96·λ)`, then `εc = εr − j·sig·λ·59.96`).
/// It was clamped to σ = 0 here and in the matrix, and used with its sign flipped
/// in the far field, so a `GN 2 0 0 0 13 -5` deck solved over a lossless ground
/// that nec2c reads as 3.95 mS/m at 14.2 MHz (FND-194).
///
/// The one copy: the matrix, the far field and the incident plane wave take the
/// ground's permittivity from here.
///
/// `eps_r.max(1e-6)` is a division guard for ε_r = 0 exactly (a pure-conductivity
/// medium, which nec2c solves alike at 0 and 1e-6) and nothing more: a negative
/// ε_r cannot reach it from a deck, the parser refuses it on a finite `GN`
/// (FND-375), where before it was solved here as ε_r = 0 without a word.
pub fn complex_permittivity(freq_hz: f64, eps_r: f64, sigma: f64) -> Complex64 {
    let loss = if sigma < 0.0 {
        -sigma
    } else {
        let omega = 2.0 * std::f64::consts::PI * freq_hz;
        sigma / (omega * EPS0)
    };
    Complex64::new(eps_r.max(1.0e-6), -loss)
}

/// The ground's conductivity in S/m, as NEC-2 prints it: `sigma` itself, or, for
/// the negative form of the card (see [`complex_permittivity`]), the conductivity
/// `|SIG|` stands for at this frequency, `|SIG|·ω·ε0` — nec2c prints 3.950E-03 for
/// `GN 0 0 0 0 13 -5` at 14.2 MHz. Beside `complex_permittivity`, so the negative-σ
/// rule lives in one module: the NEC-2D report's ground echo kept its own copy and
/// printed −5 S/m and 13 + j6329 for that card (FND-303).
pub fn conductivity_s_per_m(freq_hz: f64, sigma: f64) -> f64 {
    if sigma < 0.0 {
        -sigma * 2.0 * std::f64::consts::PI * freq_hz * EPS0
    } else {
        sigma
    }
}

/// Normal-incidence scalar Fresnel coefficient `Γ = (√εc − 1)/(√εc + 1)` — the
/// coefficient fnec's default (RCM) ground model applies to the geometric image
/// (mirror of `matrix::fresnel_reflection_scalar`).
pub fn scalar_gamma(freq_hz: f64, eps_r: f64, sigma: f64) -> Complex64 {
    let sq = complex_permittivity(freq_hz, eps_r, sigma).sqrt();
    (sq - Complex64::new(1.0, 0.0)) / (sq + Complex64::new(1.0, 0.0))
}

/// Whether every midpoint lies on the line through `midpoints[0]` along `axis`.
///
/// Both correction paths measure separations along that one line — the
/// horizontal one looks up its kernel by `|ρ|` as if every offset were along the
/// wire, the general one by signed arc position — so "parallel" is not enough. A
/// broadside pair of parallel wires passed the old parallel-only gate and got the
/// along-axis kernel for an across-axis offset (FND-206).
pub(crate) fn collinear(midpoints: &[[f64; 3]], axis: [f64; 3]) -> bool {
    let p0 = midpoints[0];
    let extent = midpoints
        .iter()
        .map(|m| ((m[0] - p0[0]).powi(2) + (m[1] - p0[1]).powi(2) + (m[2] - p0[2]).powi(2)).sqrt())
        .fold(0.0_f64, f64::max);
    // The axis as given need not be exactly unit (the parallel test above only
    // asks |dot| ≥ 1 − 1e-6): projecting on an unnormalised axis left a straight
    // tilted wire with a spurious perpendicular part of ~1e-4 of its extent.
    let norm = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    if norm == 0.0 {
        return false;
    }
    let axis = [axis[0] / norm, axis[1] / norm, axis[2] / norm];
    let tol = 1e-6 * extent.max(1.0);
    midpoints.iter().all(|m| {
        let d = [m[0] - p0[0], m[1] - p0[1], m[2] - p0[2]];
        let along = d[0] * axis[0] + d[1] * axis[1] + d[2] * axis[2];
        let perp2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2] - along * along;
        perp2 <= tol * tol
    })
}

/// The surface-wave correction came out non-finite: the ground is beyond the
/// range of the correction's f64 arithmetic (FND-416). A refusal, not a decline —
/// `Ok(None)` means "declined, keep the reflection-coefficient Z", and a NaN must
/// never fall into that or be printed as an impedance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NonFiniteCorrection {
    /// The ground's complex relative permittivity at the solve's frequency.
    pub eps_c: Complex64,
}

impl std::fmt::Display for NonFiniteCorrection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the surface-wave correction is not a finite number: the ground's \
             εc = {:.3e} {} j{:.3e} is beyond the range of the correction's arithmetic, \
             so the impedance would be meaningless. A ground that conductive is a \
             perfect conductor: model it as `GN 1`",
            self.eps_c.re,
            if self.eps_c.im < 0.0 { "−" } else { "+" },
            self.eps_c.im.abs()
        )
    }
}
/// Surface-wave correction to the near-ground feedpoint impedance of a **straight
/// horizontal wire** over finite ground (PH9-CHK-006).
///
/// Returns `ΔZ_sw = ΔZ_Sommerfeld − ΔZ_scalarΓ`, the ground-effect difference between
/// the exact Sommerfeld reflected field and the scalar-Γ (reflection-coefficient)
/// image fnec's default model already accounts for. Added to fnec's reported
/// near-ground feedpoint `Z` (which ≈ the scalar-Γ / GN0 result), it upgrades that to
/// the surface-wave-inclusive Sommerfeld (nec2c GN2) value — in particular flipping
/// the sign of the radiation-resistance delta below ~0.05 λ.
///
/// Computed as an induced-EMF reaction integral over the solved segment currents
/// (`currents[m]`, moment `currents[m]·lengths[m]`), so it is stationary in the
/// current to first order. `feed_idx` is the driven segment (reference `I`).
///
/// Returns `None` when the geometry is **not** a straight horizontal wire at a single
/// height above the `z = 0` plane — the class the collinear-axis kernel is validated
/// for. (Bent / vertical / mixed geometry needs the full reflected dyadic, deferred.)
#[allow(clippy::too_many_arguments)]
pub fn horizontal_ground_z_correction(
    midpoints: &[[f64; 3]],
    directions: &[[f64; 3]],
    lengths: &[f64],
    currents: &[Complex64],
    feed_idx: usize,
    freq_hz: f64,
    eps_r: f64,
    sigma: f64,
) -> Result<Option<Complex64>, NonFiniteCorrection> {
    let n = midpoints.len();
    if n == 0 || directions.len() != n || lengths.len() != n || currents.len() != n || feed_idx >= n
    {
        return Ok(None);
    }
    const TOL: f64 = 1e-6;
    let h = midpoints[0][2];
    if h <= TOL {
        return Ok(None); // must be above the ground plane
    }
    let axis = directions[0];
    for i in 0..n {
        // horizontal (no vertical component)
        if directions[i][2].abs() > TOL {
            return Ok(None);
        }
        // parallel to a common horizontal axis (straight wire)
        let dot =
            directions[i][0] * axis[0] + directions[i][1] * axis[1] + directions[i][2] * axis[2];
        if dot.abs() < 1.0 - TOL {
            return Ok(None);
        }
        // single height
        if (midpoints[i][2] - h).abs() > TOL {
            return Ok(None);
        }
    }
    // one line, not merely parallel lines (FND-206)
    if !collinear(midpoints, axis) {
        return Ok(None);
    }

    reaction_correction(
        midpoints, directions, lengths, currents, feed_idx, freq_hz, eps_r, sigma,
    )
}

/// Whether the segments form one straight line wholly above `z = 0`: every
/// direction parallel, every midpoint on one line (FND-206), every midpoint above
/// ground. The geometry half of [`correction_verdict`], and the same test
/// [`ground_z_correction`] makes — one function, so the two cannot disagree.
fn one_straight_line_above_ground(midpoints: &[[f64; 3]], directions: &[[f64; 3]]) -> bool {
    const TOL: f64 = 1e-6;
    if midpoints.len() < 2 || directions.len() != midpoints.len() {
        return false;
    }
    let axis = directions[0];
    for (m, d) in midpoints.iter().zip(directions) {
        if m[2] <= TOL {
            return false;
        }
        let dot = d[0] * axis[0] + d[1] * axis[1] + d[2] * axis[2];
        if dot.abs() < 1.0 - TOL {
            return false;
        }
    }
    // One line, not merely parallel lines: both paths measure separations along
    // it (FND-206).
    collinear(midpoints, axis)
}

/// The longest a segment may be, in multiples of its midpoint's height, for the
/// correction's reaction sum to be resolved (FND-325).
///
/// The sum samples the reflected kernel once per segment pair, midpoint to
/// midpoint. Over a ground `h` below the wire that kernel peaks at `ρ = 0` and
/// cancels against a negative lobe out to `ρ ≈ 5h`, its line integral one part in
/// ~5000 of its peak times `2h`: a segment longer than its height keeps every
/// self-pair's peak and samples the lobe nowhere. Measured against nec2c 1.3.1 on
/// a horizontal λ/2 dipole (29.9 MHz and 14.2 MHz, `GN 2` 13 / 0.005): ≤ 2.5 % at
/// a ratio of 1.0, 0.5 % at 1.2, 18–93 % at 1.6, and 2× to 500× wrong from 2 up —
/// frequency-free, as a quasi-static defect is. The tilted wire's grid has the same
/// defect (X sign-wrong at a 3° tilt 0.02 m up, ratio 9.1) and takes the same bound.
pub const MAX_SEGMENT_TO_HEIGHT: f64 = 1.0;

/// Below this height in wavelengths the correction applies but is outside the band
/// it is measured accurate in (FND-325, M3): it is a first-order reaction over the
/// uncorrected currents, and with every quadrature resolved it reads the
/// resistance 6–23 % low at 0.002–0.01 λ against nec2c on a λ/2 dipole, and
/// further off on a longer wire; `--solver mpie` is within 1–3 % of nec2c there on
/// the λ/2 dipole. On a 1.5 λ wire the only comparison is fnec's own MPIE (nec2c's
/// `GN 2` is not a reference once two segments are about a wavelength apart
/// below 0.25 λ, FND-367): against it the correction reads R 15–59 % low below
/// 0.01 λ, and above it the complex difference |Z − Z_MPIE| is 15 % / 9 % / 5 % /
/// 2.5 % of the MPIE's |Z| at 0.012 / 0.02 / 0.03 / 0.05 λ on a mesh with a
/// converged control (GN 1 Hallén-vs-MPIE ≤ 0.9 %); the magnitudes themselves
/// differ by only −1.5 % / +1.3 % (FND-415, re-measured 2026-12-14). It is not a
/// bound for other wires: at 0.012 λ, fed at a current maximum, a 2.5 λ wire is
/// 36 % off, and with the feed at r ≈ 0.7 it is 13–58 % depending on length
/// (FND-415, 2026-12-16, against the MPIE with its feed susceptance removed,
/// FND-482). Near a current minimum
/// it can turn the resistance negative, and is then declined after the solve
/// ([`price_correction`], FND-481).
pub const MEASURED_BAND_WAVELENGTHS: f64 = 0.01;

/// Whether, and how, `--ground-solver sommerfeld` corrects this deck's feedpoint
/// impedance — the one answer the solve, its caveat, the low-ground advice and the
/// `diag:` line all read (FND-217, FND-325), so the four cannot drift.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CorrectionVerdict {
    /// The correction applies and the deck is inside its measured band.
    Applies,
    /// The correction applies, but the structure's lowest point is below
    /// [`MEASURED_BAND_WAVELENGTHS`]: the result carries a caveat, and the
    /// low-ground warning does not recommend it.
    AppliesBelowMeasuredBand {
        /// The lowest point's height, in wavelengths.
        height_wavelengths: f64,
    },
    /// A segment is longer than [`MAX_SEGMENT_TO_HEIGHT`] times its midpoint's
    /// height: the reaction sum is unresolved there, and the correction declines.
    /// The segment named is the one with the largest ratio.
    Unresolved {
        /// Its tag.
        tag: u32,
        /// Its segment number within the tag.
        segment: u32,
        /// Its length in metres.
        length: f64,
        /// Its midpoint's height in metres.
        height: f64,
    },
    /// Not exactly one driven segment: the correction is a one-port quantity
    /// (FND-206). A receive deck, with none, lands here.
    NotOnePort,
    /// A `TL`/`NT` network: the feed current carries the network branch, which is
    /// not antenna current (FND-208).
    Network,
    /// Not one straight wire wholly above ground (bent, mixed or parallel wires).
    NotStraight,
}

impl CorrectionVerdict {
    /// Whether the solve adds the correction.
    pub fn applies(self) -> bool {
        matches!(self, Self::Applies | Self::AppliesBelowMeasuredBand { .. })
    }

    /// Whether a caveat may recommend the correction as the cure: where it
    /// applies inside its measured band, and nowhere else.
    pub fn recommendable(self) -> bool {
        self == Self::Applies
    }
}

/// The segment whose length is the largest multiple of its midpoint's height,
/// when that multiple exceeds [`MAX_SEGMENT_TO_HEIGHT`] — `(tag, segment, length,
/// height)`. Over the solve's own segments: the correction sums over them.
fn coarsest_segment_over_ground(segs: &[crate::Segment]) -> Option<(u32, u32, f64, f64)> {
    segs.iter()
        .filter(|s| s.midpoint[2] > 0.0)
        .map(|s| (s.length / s.midpoint[2], s))
        .fold(
            None,
            |worst: Option<(f64, &crate::Segment)>, (r, s)| match worst {
                Some((w, _)) if w >= r => worst,
                _ => Some((r, s)),
            },
        )
        .filter(|(r, _)| *r > MAX_SEGMENT_TO_HEIGHT)
        .map(|(_, s)| (s.tag, s.tag_index, s.length, s.midpoint[2]))
}

/// Whether `--ground-solver sommerfeld` corrects this deck's feedpoint impedance
/// at `freq_hz`, and whether inside its measured band: one feed (a voltage or
/// current source — the correction is a one-port quantity, FND-206), no `TL`/`NT`
/// network (whose branch current is not antenna current, FND-208), one straight
/// wire above ground, and every segment no longer than its midpoint's height
/// (FND-325).
///
/// The CLI's solve gates the correction on exactly this, and the low-ground caveat
/// names the remedy on exactly this, so the advice cannot outrun the cure
/// (FND-217). Two conditions only the solve can see remain — a feed current of
/// zero, and a feed segment missing from the mesh — and neither is reachable from
/// a valid deck. It holds for `GN 0` as for `GN 2`: fnec models both as finite
/// ground with the scalar reflection coefficient, and the correction adds the
/// surface wave to either (`docs/cli-guide.md`).
pub fn correction_verdict(
    deck: &nec_model::deck::NecDeck,
    segs: &[crate::Segment],
    freq_hz: f64,
) -> CorrectionVerdict {
    use nec_model::card::Card;
    let midpoints: Vec<[f64; 3]> = segs.iter().map(|s| s.midpoint).collect();
    let directions: Vec<[f64; 3]> = segs.iter().map(|s| s.direction).collect();
    // One driven SEGMENT: two `EX` cards on one segment are one feed (FND-305),
    // and counting cards declined the correction for a single feed spelt twice.
    if !crate::driven_segments(deck, segs).is_ok_and(|d| d.len() == 1) {
        return CorrectionVerdict::NotOnePort;
    }
    if deck
        .cards
        .iter()
        .any(|c| matches!(c, Card::Tl(_) | Card::Nt(_)))
    {
        return CorrectionVerdict::Network;
    }
    if !one_straight_line_above_ground(&midpoints, &directions) {
        return CorrectionVerdict::NotStraight;
    }
    if let Some((tag, segment, length, height)) = coarsest_segment_over_ground(segs) {
        return CorrectionVerdict::Unresolved {
            tag,
            segment,
            length,
            height,
        };
    }
    let lowest = segs
        .iter()
        .flat_map(|s| [s.start[2], s.end[2]])
        .fold(f64::INFINITY, f64::min);
    if freq_hz > 0.0 && lowest.is_finite() {
        let height_wavelengths = lowest * freq_hz / C0;
        if height_wavelengths < MEASURED_BAND_WAVELENGTHS {
            return CorrectionVerdict::AppliesBelowMeasuredBand { height_wavelengths };
        }
    }
    CorrectionVerdict::Applies
}

/// The caveat a correction outside its measured band carries, in one place so the
/// main command and `fnec converge` say the same thing (FND-325).
pub fn below_measured_band_caveat(height_wavelengths: f64) -> String {
    format!(
        "the antenna is {height_wavelengths:.4} λ above ground, below the {MEASURED_BAND_WAVELENGTHS} λ \
         the correction is measured accurate to: it is first-order in the current and reads \
         R 6–23 % low at 0.002–0.01 λ on a λ/2 dipole (measured against nec2c), and further \
         off on a longer wire; `--solver mpie` is within 1–3 % of nec2c there on the λ/2 \
         dipole (FND-325, FND-367)"
    )
}

/// Surface-wave ΔZ correction for **any straight wire** over finite ground
/// (PH9-CHK-006 Level 1) — the arbitrary-orientation generalization of
/// [`horizontal_ground_z_correction`]. Horizontal and tilted wires take the same
/// sum ([`reaction_correction`]): the perfect image in closed form plus the
/// MPIE's [`ReflectedRemainder`] table (FND-354 — they used to read two separate
/// grids that disagreed by ohms across a hundredth of a degree of tilt).
///
/// Returns `ΔZ_sw = ΔZ_Sommerfeld − ΔZ_scalarΓ` (induced-EMF reaction over the solved
/// currents), to add to fnec's scalar-Γ feedpoint `Z`. Returns `None` unless the
/// geometry is a **straight** wire (all segment directions parallel) entirely above
/// the `z = 0` plane. Bent / mixed geometry needs the full per-pair dyadic (deferred).
#[allow(clippy::too_many_arguments)]
pub fn ground_z_correction(
    midpoints: &[[f64; 3]],
    directions: &[[f64; 3]],
    lengths: &[f64],
    currents: &[Complex64],
    feed_idx: usize,
    freq_hz: f64,
    eps_r: f64,
    sigma: f64,
) -> Result<Option<Complex64>, NonFiniteCorrection> {
    let n = midpoints.len();
    if n < 2 || directions.len() != n || lengths.len() != n || currents.len() != n || feed_idx >= n
    {
        return Ok(None);
    }
    const TOL: f64 = 1e-6;
    if !one_straight_line_above_ground(midpoints, directions) {
        return Ok(None);
    }
    let axis = directions[0];
    // Horizontal wire: its own entry point (the same sum, with the horizontal checks).
    if axis[2].abs() <= TOL {
        return horizontal_ground_z_correction(
            midpoints, directions, lengths, currents, feed_idx, freq_hz, eps_r, sigma,
        );
    }

    reaction_correction(
        midpoints, directions, lengths, currents, feed_idx, freq_hz, eps_r, sigma,
    )
}

/// The [`first_order_strain`] above which an applied correction is not to be
/// trusted (FND-415).
///
/// Measured 2026-12-26 on straight single wires. "Off" is over 10 % and over twice
/// what the reference itself moves with its mesh. Over soil and dry ground, wires
/// under a wavelength against nec2c `GN 2` (level to 20°, 0.005 to 0.2 λ up): all of
/// 534 decks that were off are over the limit and not exempt
/// ([`correction_is_uncertain`]). Over sea nec2c is not a reference (FND-555);
/// against the MPIE there, 4 of 4. On 1
/// to 2.5 λ against fnec's MPIE: all of 129. The other way it is loose: a fifth of
/// the decks within 5 % under a wavelength are warned about, and most of the long
/// ones. No rule in length, feed place, tilt or height did as well: thicker wire,
/// loads and tilts just past any limit broke them.
pub const FIRST_ORDER_STRAIN_LIMIT: f64 = 0.5;

/// Where on its wire, and how high, the feed of a straight wire sits: what
/// [`correction_is_uncertain`] exempts a deck on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FeedPlace {
    /// The wire's length from end to end, in wavelengths.
    pub wavelengths: f64,
    /// The feed's distance from the nearer end, as a share of that length.
    pub from_end: f64,
    /// The lowest height of any segment, in that segment's radii.
    pub clearance_radii: f64,
}

impl FeedPlace {
    /// Of a wire whose segments lie on one line, fed on segment `feed_idx`.
    pub fn of(segs: &[crate::Segment], feed_idx: usize, freq_hz: f64) -> Self {
        let axis = segs[feed_idx].direction;
        let along = |p: [f64; 3]| p[0] * axis[0] + p[1] * axis[1] + p[2] * axis[2];
        let (mut lo, mut hi, mut clearance_radii) =
            (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY);
        for s in segs {
            for p in [s.start, s.end] {
                lo = lo.min(along(p));
                hi = hi.max(along(p));
                clearance_radii = clearance_radii.min(p[2] / s.radius);
            }
        }
        let feed = along(segs[feed_idx].midpoint);
        Self {
            wavelengths: (hi - lo) * freq_hz / C0,
            from_end: (feed - lo).min(hi - feed) / (hi - lo),
            clearance_radii,
        }
    }

    /// Whether the wire's current keeps its shape under a large correction: about
    /// half a wave or less, fed in its middle fifth, and not a thick wire close to
    /// the ground.
    ///
    /// Drawn on fresh decks (level, 0.01 to 0.035 λ up, soil and dry ground, five
    /// frequencies, 8 to 250 radii up): of 243 that were off, none is exempt. Any
    /// weaker form hides some: without the height limit 18 % on 10 mm wire at 12
    /// radii, without the feed's place 11 % at 80 radii. The worst exempt deck is
    /// 9.0 % off; the λ/2 dipole of `docs/cli-guide.md` is within 2 %.
    fn keeps_its_shape(self) -> bool {
        self.wavelengths <= 0.6 && self.from_end >= 0.4 && self.clearance_radii >= 30.0
    }
}

/// The least `feed_ratio` ([`PricedCorrection::Apply`]) of an exempt deck: the feed
/// is at the current's maximum, as a load can keep it from being.
const EXEMPT_FEED_RATIO: f64 = 0.95;

/// How far a correction is from the small change a first-order one assumes:
/// `|dz| / |z_rcm| / feed_ratio²`, `feed_ratio` as in [`PricedCorrection::Apply`].
///
/// The correction is a reaction divided by the feed current squared, so what the
/// first order leaves out is amplified by the same division: a small change at a
/// feed near a current minimum is as suspect as a large one at a maximum.
pub fn first_order_strain(dz: Complex64, z_rcm: Complex64, feed_ratio: f64) -> f64 {
    dz.norm() / z_rcm.norm() / (feed_ratio * feed_ratio)
}

/// Whether an applied correction is past what a first-order one is good for
/// (FND-415): its [`first_order_strain`] is over [`FIRST_ORDER_STRAIN_LIMIT`], and
/// the wire is not a short one fed at its current maximum near its middle.
pub fn correction_is_uncertain(
    dz: Complex64,
    z_rcm: Complex64,
    feed_ratio: f64,
    place: FeedPlace,
) -> bool {
    let exempt = place.keeps_its_shape() && feed_ratio >= EXEMPT_FEED_RATIO;
    !exempt && first_order_strain(dz, z_rcm, feed_ratio) > FIRST_ORDER_STRAIN_LIMIT
}

/// What [`price_correction`] makes of the correction at one feedpoint, once the
/// solve's currents and the reflection-coefficient impedance are known (FND-481).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PricedCorrection {
    /// Add `dz` to the reflection-coefficient impedance.
    Apply {
        /// The surface-wave correction, `ΔZ_Sommerfeld − ΔZ_scalarΓ`.
        dz: Complex64,
        /// `|I_feed| / max |I|` over the currents the correction summed.
        feed_ratio: f64,
    },
    /// The correction turned a passive impedance into a non-passive one: keep the
    /// reflection-coefficient impedance.
    DeclineNonPhysical {
        /// What the corrected impedance would have been.
        z_corrected: Complex64,
        /// `|I_feed| / max |I|` over the currents the correction summed.
        feed_ratio: f64,
    },
}

/// The correction at one feedpoint, with the post-solve guard the pre-solve
/// [`correction_verdict`] cannot apply: it has no currents (FND-481).
///
/// The correction is a reaction over the uncorrected currents, divided by
/// `I_feed²`. Where the feed carries a small fraction of the wire's peak current —
/// a feed near a current minimum: a centre-fed 1 λ wire, an end-fed λ/2 — the
/// first-order change of the current's shape is amplified by that division, and
/// the corrected resistance came out negative: −1633 Ω on a centre-fed 1 λ wire
/// 0.012 λ over `GN 2` 13 / 0.005, on every mesh to 2349 segments, where fnec's
/// MPIE reads +989 Ω (a cross-solver figure; the MPIE itself needs a fine mesh at
/// such a feed). A passive antenna has no non-positive resistance, so a
/// correction that makes a passive `z_rcm` non-passive is declined.
///
/// The guard asks only that one question, not "is the result accurate": a
/// correction that stays positive can still be several times wrong beside such a
/// feed (FND-415), and no threshold on `feed_ratio` separates the better of the
/// two answers from the worse (FND-481's design review). It is skipped where
/// `z_rcm` itself is not passive (there is nothing to protect) and where the run
/// has a load of negative resistance, which may legitimately make the feedpoint's
/// negative (`RunLoads::negative`).
///
/// Returns `Ok(None)` where [`ground_z_correction`] declines the geometry or the
/// feed current is zero.
#[allow(clippy::too_many_arguments)]
pub fn price_correction(
    midpoints: &[[f64; 3]],
    directions: &[[f64; 3]],
    lengths: &[f64],
    currents: &[Complex64],
    feed_idx: usize,
    freq_hz: f64,
    eps_r: f64,
    sigma: f64,
    z_rcm: Complex64,
    negative_loads: bool,
) -> Result<Option<PricedCorrection>, NonFiniteCorrection> {
    let Some(dz) = ground_z_correction(
        midpoints, directions, lengths, currents, feed_idx, freq_hz, eps_r, sigma,
    )?
    else {
        return Ok(None);
    };
    Ok(Some(guard_correction(
        dz,
        z_rcm,
        currents,
        feed_idx,
        negative_loads,
    )))
}

/// [`price_correction`]'s guard on an already summed correction.
fn guard_correction(
    dz: Complex64,
    z_rcm: Complex64,
    currents: &[Complex64],
    feed_idx: usize,
    negative_loads: bool,
) -> PricedCorrection {
    let peak = currents.iter().map(|c| c.norm()).fold(0.0_f64, f64::max);
    let feed_ratio = match currents.get(feed_idx) {
        Some(i) if peak > 0.0 => i.norm() / peak,
        _ => 0.0,
    };
    let z_corrected = z_rcm + dz;
    if !negative_loads && is_passive(z_rcm) && !is_passive(z_corrected) {
        return PricedCorrection::DeclineNonPhysical {
            z_corrected,
            feed_ratio,
        };
    }
    PricedCorrection::Apply { dz, feed_ratio }
}

/// A resistance a passive, radiating one-port can have: positive. The negative
/// half is the shared predicate ([`crate::validate::is_negative_resistance`]);
/// zero is added here. A NaN real part is neither (and cannot arrive: the
/// correction is checked finite and so is the priced `Z`).
fn is_passive(z: Complex64) -> bool {
    !crate::validate::is_negative_resistance(z.re) && z.re != 0.0 && !z.re.is_nan()
}

/// The induced-EMF reaction `Σ_m Σ_k I_m L_m · [E_Sommerfeld − Γ E_PEC](m, k) · I_k L_k / I_feed²`
/// of one straight wire over finite ground: the body of both correction entry
/// points (FND-354).
///
/// The difference kernel is `(K − Γ) E_image + remainder`, `K` the ground's
/// quasi-static image factor, `Γ` the scalar coefficient the default model already
/// applied. `E_image` is the perfect ground's image field — the point-element field
/// of the mirrored current element, which is closed-form and carries the whole
/// `1/R³` peak at `2H` — and `remainder` is [`ReflectedRemainder`], the table the
/// MPIE fill reads, tabulated in `(ln d, asinh(ρ/d) + k0 ρ)` where the peak is
/// resolved by construction.
///
/// The correction used to tabulate the difference kernel itself, on a uniform
/// 256-point ρ grid (a horizontal wire) or a uniform 40 × 40 `(Δs, Σs)` grid
/// (any other straight wire). A grid of that spacing cannot resolve a peak of width
/// `2H`, and the segment-to-height bound lets a segment be as long as `H`: a 15 m
/// wire on 315 segments 0.10 m up read X 332.5 Ω against the kernel's own 294.7 Ω,
/// and the answer moved with the mesh (FND-354). FND-239 had replaced those same two
/// constructs in the MPIE fill.
///
/// The table spans the *midpoint* heights (`d = z_m + z_k`), not the segment ends
/// the MPIE fill uses: the sum only ever evaluates midpoint pairs, and a wire whose
/// end touches the plane has midpoints above it.
///
/// A current is given along its own segment, and a card may be written towards the
/// one before it, so each is turned to run along the wire's axis first (FND-556).
/// The feed's sign cancels: its current enters squared.
#[allow(clippy::too_many_arguments)]
fn reaction_correction(
    midpoints: &[[f64; 3]],
    directions: &[[f64; 3]],
    lengths: &[f64],
    currents: &[Complex64],
    feed_idx: usize,
    freq_hz: f64,
    eps_r: f64,
    sigma: f64,
) -> Result<Option<Complex64>, NonFiniteCorrection> {
    let n = midpoints.len();
    let axis = directions[0];
    let moments: Vec<Complex64> = directions
        .iter()
        .zip(currents.iter().zip(lengths))
        .map(|(d, (i, len))| {
            let along = d[0] * axis[0] + d[1] * axis[1] + d[2] * axis[2];
            i * len * along.signum()
        })
        .collect();
    let i_feed = currents[feed_idx];
    if i_feed.norm() < 1e-60 {
        return Ok(None);
    }
    let (mut z_lo, mut z_hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut rho_max = 0.0f64;
    for m in 0..n {
        z_lo = z_lo.min(midpoints[m][2]);
        z_hi = z_hi.max(midpoints[m][2]);
        for k in 0..n {
            let dx = midpoints[m][0] - midpoints[k][0];
            let dy = midpoints[m][1] - midpoints[k][1];
            rho_max = rho_max.max((dx * dx + dy * dy).sqrt());
        }
    }
    // The table's constructor asserts a positive height sum; a midpoint on or
    // below the plane has no reflected field to tabulate.
    if z_lo.is_nan() || z_lo <= 0.0 || !z_hi.is_finite() {
        return Ok(None);
    }
    let difference = GroundDifference::new(freq_hz, eps_r, sigma, [z_lo, z_hi], rho_max);

    let mut acc = Complex64::new(0.0, 0.0);
    for m in 0..n {
        for k in 0..n {
            let dx = midpoints[m][0] - midpoints[k][0];
            let dy = midpoints[m][1] - midpoints[k][1];
            let d = midpoints[m][2] + midpoints[k][2];
            acc += difference.kernel(axis, axis, dx, dy, d) * moments[m] * moments[k];
        }
    }
    // FND-416: past the range of f64 the spectral table overflows (`R_TM`'s
    // denominator first, `|εc|·kz0 > √f64::MAX`, then `K` from σ ≈ 2e151) and the
    // sum is NaN. Checked here, on the value, because both public entry points
    // reach it and no partial check covers the window between the two overflows.
    let dz = acc / (i_feed * i_feed);
    if !dz.is_finite() {
        return Err(NonFiniteCorrection {
            eps_c: complex_permittivity(freq_hz, eps_r, sigma),
        });
    }
    Ok(Some(dz))
}

/// The reflected field of the ground less what the scalar-Γ image of the default ground
/// model has of it, `(K − Γ)·E_image + remainder` ([`reaction_correction`]): what a solve
/// over that model still lacks.
pub(crate) struct GroundDifference {
    table: ReflectedRemainder,
    weight: Complex64,
    k0: f64,
}

impl GroundDifference {
    /// For points between the two `heights` (above zero) and at most `rho_max` apart on
    /// the level.
    pub(crate) fn new(
        freq_hz: f64,
        eps_r: f64,
        sigma: f64,
        heights: [f64; 2],
        rho_max: f64,
    ) -> Self {
        let [lo, hi] = heights.map(|z| 2.0 * z);
        Self {
            table: ReflectedRemainder::new(freq_hz, eps_r, sigma, lo, hi, rho_max),
            weight: ground_image_factor(freq_hz, eps_r, sigma)
                - scalar_gamma(freq_hz, eps_r, sigma),
            k0: 2.0 * std::f64::consts::PI * freq_hz / C0,
        }
    }

    /// The field along `obs_dir` of a unit moment along `src_dir`, in the impedance's sign,
    /// at the level offset `(dx, dy)` and the height sum `d`.
    pub(crate) fn kernel(
        &self,
        src_dir: [f64; 3],
        obs_dir: [f64; 3],
        dx: f64,
        dy: f64,
        d: f64,
    ) -> Complex64 {
        // The kernels of this module carry the impedance's sign, `+jωμ0[…]` (see
        // `eproj_freespace` in the tests), which is the *negative* of the radiated field
        // `hertzian_element_field` returns: the reaction `⟨I, E⟩` enters `Z` with a minus.
        let unit_moment = Complex64::new(-ETA0 / (4.0 * std::f64::consts::PI), 0.0);
        let image_dir = crate::farfield::pec_image_direction(src_dir);
        // The image of the source sits at `(x, y, −z)`: the observer's displacement from
        // it is `(dx, dy, d)`.
        let image =
            crate::farfield::hertzian_element_field(image_dir, [dx, dy, d], self.k0, unit_moment)
                .map_or(Complex64::new(0.0, 0.0), |e| {
                    e[0] * obs_dir[0] + e[1] * obs_dir[1] + e[2] * obs_dir[2]
                });
        self.weight * image + self.table.kernel(src_dir, obs_dir, dx, dy, d)
    }
}

/// `√z` on the sheet `Im ≤ 0` (the upgoing/decaying wave `e^{-j kz z}` decays for
/// `z > 0`).
fn sqrt_im_neg(z: Complex64) -> Complex64 {
    let s = z.sqrt();
    if s.im > 0.0 {
        -s
    } else {
        s
    }
}

/// Reflection coefficients `(R_TE, R_TM)` at spectral radial wavenumber, given the
/// vertical wavenumbers `kz0` (air) and `kz1` (ground) and ground `εc`. `pec` forces
/// the perfect-conductor limit `(−1, +1)`.
fn fresnel_spectral(
    kz0: Complex64,
    kz1: Complex64,
    eps_c: Complex64,
    pec: bool,
) -> (Complex64, Complex64) {
    if pec {
        return (Complex64::new(-1.0, 0.0), Complex64::new(1.0, 0.0));
    }
    let r_te = (kz0 - kz1) / (kz0 + kz1);
    let r_tm = (eps_c * kz0 - kz1) / (eps_c * kz0 + kz1);
    (r_te, r_tm)
}

/// The spectral integrand bracket
/// `R_TE (J0+J2) − R_TM (kz0²/k0²)(J0−J2)` at radial wavenumber `lambda`.
fn bracket(
    lambda: f64,
    kz0: Complex64,
    k0: f64,
    rho: f64,
    eps_c: Complex64,
    kg2: Complex64,
    pec: bool,
) -> Complex64 {
    let kz1 = sqrt_im_neg(kg2 - Complex64::new(lambda * lambda, 0.0));
    let (r_te, r_tm) = fresnel_spectral(kz0, kz1, eps_c, pec);
    let x = lambda * rho;
    let j0 = bessel_j0(x);
    let j2 = bessel_j2(x);
    let kz0_rel2 = (kz0 * kz0) / Complex64::new(k0 * k0, 0.0);
    r_te * (j0 + j2) - r_tm * kz0_rel2 * (j0 - j2)
}

/// Number of uniform quadrature steps per branch (propagating / evanescent). The
/// integrand is smooth under the sin/cosh substitution except within
/// `1/√abs(εc)` of grazing incidence (`kz0 = 0`), where `R_TM` turns over: there a
/// uniform step is not precise to any number of digits once that width is below
/// it (abs(εc) of order 1/h², 6.5e6 at 4000 steps), and the vertical–vertical term kept an error
/// that did not vanish with `σ` (FND-366). [`reflected_e_projected_fast`] grades
/// that end ([`graded_trapezoid`]); [`reflected_ex_horizontal`] does not need to —
/// its `R_TM` term carries `kz0²`, which vanishes there.
const N_QUAD: usize = 4000;

/// Reflected `E_x` of an x-directed Hertzian element (unit current moment `I·dl = 1`)
/// over a half-space, at horizontal offset `rho` **along the x-axis** and height-sum
/// `d = z + z' > 0`. `pec = true` gives the perfect-conductor limit.
///
/// This is the exact Sommerfeld reflected field (surface wave included), the
/// replacement for the scalar-Γ image term for a horizontal wire near ground.
pub fn reflected_ex_horizontal(
    rho: f64,
    d: f64,
    freq_hz: f64,
    eps_r: f64,
    sigma: f64,
    pec: bool,
) -> Complex64 {
    let k0 = 2.0 * std::f64::consts::PI * freq_hz / C0;
    let eps_c = complex_permittivity(freq_hz, eps_r, sigma);
    let kg2 = Complex64::new(k0 * k0, 0.0) * eps_c; // kg² = k0² εc

    // Propagating branch: λ = k0 sinθ, kz0 = k0 cosθ, (λ/kz0) dλ = k0 sinθ dθ.
    let mut ip = Complex64::new(0.0, 0.0);
    let a0 = 1e-9;
    let b0 = std::f64::consts::FRAC_PI_2 - 1e-9;
    let h0 = (b0 - a0) / N_QUAD as f64;
    for i in 0..=N_QUAD {
        let theta = a0 + h0 * i as f64;
        let lambda = k0 * theta.sin();
        let kz0 = Complex64::new(k0 * theta.cos(), 0.0);
        let phase = (Complex64::new(0.0, -1.0) * kz0 * d).exp();
        let f = Complex64::new(k0 * theta.sin(), 0.0)
            * phase
            * bracket(lambda, kz0, k0, rho, eps_c, kg2, pec);
        let wgt = if i == 0 || i == N_QUAD { 0.5 } else { 1.0 };
        ip += wgt * f;
    }
    ip *= h0;

    // Evanescent branch: λ = k0 cosh t, kz0 = −j k0 sinh t, (λ/kz0) dλ = j k0 cosh t dt.
    // Truncate where e^{-k0 sinh t · d} ≈ e^{-40}.
    let t_max = if d > 0.0 {
        (40.0 / (k0 * d)).asinh()
    } else {
        8.0
    };
    let mut ie = Complex64::new(0.0, 0.0);
    let a1 = 1e-9;
    let h1 = (t_max - a1) / N_QUAD as f64;
    for i in 0..=N_QUAD {
        let t = a1 + h1 * i as f64;
        let lambda = k0 * t.cosh();
        let kz0 = Complex64::new(0.0, -k0 * t.sinh());
        let phase = (Complex64::new(0.0, -1.0) * kz0 * d).exp();
        let f = Complex64::new(0.0, k0 * t.cosh())
            * phase
            * bracket(lambda, kz0, k0, rho, eps_c, kg2, pec);
        let wgt = if i == 0 || i == N_QUAD { 0.5 } else { 1.0 };
        ie += wgt * f;
    }
    ie *= h1;

    Complex64::new(k0 * ETA0 / (8.0 * std::f64::consts::PI), 0.0) * (ip + ie)
}

/// Azimuth / radial sample counts for the general dyadic (PH9-CHK-006 Levels 1-2).
/// The 2-D integrand is smooth under the sin/cosh radial substitution; these give
/// ~1e-6 PEC agreement (validated in `studies/sommerfeld-ground/general_dyadic.py`).
const NA_DYAD: usize = 96;
const NR_DYAD: usize = 800;

/// Reflected `E` projected on `obs_dir` from a unit current moment along `src_dir`,
/// at horizontal offset `(dx, dy)` and height-sum `d = z_obs + z_src`, over a
/// half-space — the **general reflected dyadic** (arbitrary-orientation
/// generalization of [`reflected_ex_horizontal`]).
///
/// Evaluated as the 2-D angular-spectrum integral (radial `sinθ`/`cosh t`
/// substitution × azimuth grid). Reduces exactly to `reflected_ex_horizontal` for
/// x-source/x-obs on-axis, and to a pure-TM integral for a vertical source. `pec`
/// forces the perfect-conductor limit. This is the shared foundation of the
/// arbitrary-orientation feedpoint correction (Level 1) and the DCIM Z-matrix kernel
/// (Level 2).
///
/// **Limit (FND-366):** its radial steps are uniform (`NR_DYAD`), so above
/// abs(εc) ≈ 1e5 the turn of `R_TM` within `1/√abs(εc)` of grazing incidence is
/// narrower than a step, and a vertical source or observation keeps an error that
/// does not vanish as `σ` grows. This is the slow 2-D test oracle, and resolving
/// that end here would cost about 96× its samples; [`reflected_e_projected_fast`]
/// and the remainder integrals grade it instead.
#[allow(clippy::too_many_arguments)]
pub fn reflected_e_projected(
    src_dir: [f64; 3],
    obs_dir: [f64; 3],
    dx: f64,
    dy: f64,
    d: f64,
    freq_hz: f64,
    eps_r: f64,
    sigma: f64,
    pec: bool,
) -> Complex64 {
    let k0 = 2.0 * std::f64::consts::PI * freq_hz / C0;
    let eps_c = complex_permittivity(freq_hz, eps_r, sigma);
    let kg2 = Complex64::new(k0 * k0, 0.0) * eps_c;
    let [sx, sy, sz] = src_dir;
    let [ox, oy, oz] = obs_dir;

    // Radial node lists (propagating θ ∈ (0,π/2); evanescent t ∈ (0,t_max)).
    let th_lo = 1e-9;
    let th_hi = std::f64::consts::FRAC_PI_2 - 1e-9;
    let hth = (th_hi - th_lo) / NR_DYAD as f64;
    let t_max = if d > 0.0 {
        (45.0 / (k0 * d)).asinh()
    } else {
        8.0
    };
    let ht = (t_max - 1e-9) / NR_DYAD as f64;

    let dal = 2.0 * std::f64::consts::PI / NA_DYAD as f64;
    let mut tot = Complex64::new(0.0, 0.0);
    for ia in 0..NA_DYAD {
        let al = dal * ia as f64;
        let (ca, sa) = (al.cos(), al.sin());
        let s_ds = -sx * sa + sy * ca;
        let s_do = -ox * sa + oy * ca;

        // accumulate both radial branches
        let mut radial = Complex64::new(0.0, 0.0);
        for br in 0..2 {
            let npts = NR_DYAD;
            for i in 0..=npts {
                let (lambda, kz0, wr, hstep, wtrap);
                if br == 0 {
                    let theta = th_lo + hth * i as f64;
                    lambda = k0 * theta.sin();
                    kz0 = Complex64::new(k0 * theta.cos(), 0.0);
                    wr = Complex64::new(k0 * theta.sin(), 0.0);
                    hstep = hth;
                } else {
                    let t = 1e-9 + ht * i as f64;
                    lambda = k0 * t.cosh();
                    kz0 = Complex64::new(0.0, -k0 * t.sinh());
                    wr = Complex64::new(0.0, k0 * t.cosh());
                    hstep = ht;
                }
                wtrap = if i == 0 || i == npts { 0.5 } else { 1.0 };
                let kz1 = sqrt_im_neg(kg2 - Complex64::new(lambda * lambda, 0.0));
                let (r_te, r_tm) = fresnel_spectral(kz0, kz1, eps_c, pec);
                let pi_ds = -(kz0 * (sx * ca + sy * sa) + Complex64::new(sz * lambda, 0.0)) / k0;
                let pr_do = (kz0 * (ox * ca + oy * sa) - Complex64::new(oz * lambda, 0.0)) / k0;
                let proj = Complex64::new(s_ds * s_do, 0.0) * r_te + pi_ds * pr_do * r_tm;
                let phase = (Complex64::new(0.0, -1.0) * kz0 * d).exp()
                    * Complex64::new(0.0, -lambda * (dx * ca + dy * sa)).exp();
                radial += wtrap * hstep * wr * proj * phase;
            }
        }
        tot += radial;
    }
    Complex64::new(
        k0 * ETA0 / (8.0 * std::f64::consts::PI * std::f64::consts::PI),
        0.0,
    ) * tot
        * Complex64::new(dal, 0.0)
}

/// Fast (1-D) general reflected dyadic — the azimuthally-reduced form of
/// [`reflected_e_projected`]. The α-integral of the 2-D angular-spectrum form reduces
/// analytically to a single radial Sommerfeld integral with `J0/J1/J2`
/// (`ρ = √(dx²+dy²)`, `φ = atan2(dy, dx)`):
///
/// ```text
/// E_proj = (k0·η0 / 8π²) ∫ (λ/kz0) e^{-j kz0 d} B(λ) dλ,
/// B = R_TE·π[ SS·J0 + (Dxx·cos2φ + Cxy·sin2φ)·J2 ]
///   + R_TM·{ −P²π[ SS·J0 − (Dxx·cos2φ + Cxy·sin2φ)·J2 ]
///            − 2πj·P·Q·o_z·J1·(s_x cosφ + s_y sinφ)
///            + 2πj·P·Q·s_z·J1·(o_x cosφ + o_y sinφ)
///            + 2π·s_z·o_z·Q²·J0 }
/// ```
///
/// `SS = s_x o_x + s_y o_y`, `Dxx = s_x o_x − s_y o_y`, `Cxy = s_x o_y + s_y o_x`,
/// `P = kz0/k0`, `Q = λ/k0`. Reduces exactly to [`reflected_ex_horizontal`] for
/// x-source/x-obs on-axis. ~100× faster than the 2-D oracle; validated against it to
/// ~1e-5 for all orientations (see `studies/sommerfeld-ground/`).
#[allow(clippy::too_many_arguments)]
pub fn reflected_e_projected_fast(
    src_dir: [f64; 3],
    obs_dir: [f64; 3],
    dx: f64,
    dy: f64,
    d: f64,
    freq_hz: f64,
    eps_r: f64,
    sigma: f64,
    pec: bool,
) -> Complex64 {
    let k0 = 2.0 * std::f64::consts::PI * freq_hz / C0;
    let eps_c = complex_permittivity(freq_hz, eps_r, sigma);
    let kg2 = Complex64::new(k0 * k0, 0.0) * eps_c;
    let [sx, sy, sz] = src_dir;
    let [ox, oy, oz] = obs_dir;
    let rho = (dx * dx + dy * dy).sqrt();
    let phi = dy.atan2(dx);
    let (c2, s2) = ((2.0 * phi).cos(), (2.0 * phi).sin());
    let (cf, sf) = (phi.cos(), phi.sin());
    let ss = sx * ox + sy * oy;
    let dxx = sx * ox - sy * oy;
    let cxy = sx * oy + sy * ox;
    let pi = std::f64::consts::PI;
    let j = Complex64::new(0.0, 1.0);

    // B(λ) at radial wavenumber lambda with kz0 = a.
    let b_of = |lambda: f64, a: Complex64| -> Complex64 {
        let p = a / k0;
        let q = lambda / k0;
        let kz1 = sqrt_im_neg(kg2 - Complex64::new(lambda * lambda, 0.0));
        let (r_te, r_tm) = fresnel_spectral(a, kz1, eps_c, pec);
        let j0 = bessel_j0(lambda * rho);
        let j1 = bessel_j1(lambda * rho);
        let j2 = bessel_j2(lambda * rho);
        let te = r_te * (pi * (ss * j0 + (dxx * c2 + cxy * s2) * j2));
        let tm = r_tm
            * (-(p * p) * (pi * (ss * j0 - (dxx * c2 + cxy * s2) * j2))
                - j * 2.0 * pi * p * q * oz * j1 * (sx * cf + sy * sf)
                + j * 2.0 * pi * p * q * sz * j1 * (ox * cf + oy * sf)
                + Complex64::new(2.0 * pi * sz * oz * q * q * j0, 0.0));
        te + tm
    };

    // Radial substitution (propagating θ + evanescent t); (λ/kz0) dλ is the weight.
    // Both branches are graded toward grazing incidence as the remainder
    // integrals are ([`graded_trapezoid`], FND-366).
    let x0 = grazing_offset(eps_c);
    let mut ip = Complex64::new(0.0, 0.0);
    let th_lo = 1e-9;
    let th_hi = std::f64::consts::FRAC_PI_2 - 1e-9;
    graded_trapezoid(th_hi - th_lo, N_QUAD, x0, &mut |x, w| {
        let theta = th_hi - x;
        let lambda = k0 * theta.sin();
        let a = Complex64::new(k0 * theta.cos(), 0.0);
        let phase = (Complex64::new(0.0, -1.0) * a * d).exp();
        ip += w * Complex64::new(k0 * theta.sin(), 0.0) * phase * b_of(lambda, a);
    });

    let t_max = if d > 0.0 {
        (45.0 / (k0 * d)).asinh()
    } else {
        8.0
    };
    let mut ie = Complex64::new(0.0, 0.0);
    graded_trapezoid(t_max - 1e-9, N_QUAD, x0, &mut |x, w| {
        let t = 1e-9 + x;
        let lambda = k0 * t.cosh();
        let a = Complex64::new(0.0, -k0 * t.sinh());
        let phase = (Complex64::new(0.0, -1.0) * a * d).exp();
        ie += w * Complex64::new(0.0, k0 * t.cosh()) * phase * b_of(lambda, a);
    });

    Complex64::new(k0 * ETA0 / (8.0 * pi * pi), 0.0) * (ip + ie)
}

/// The quasi-static image factor of the ground, `K = (εc − 1)/(εc + 1)`: the
/// large-`λ` limit of `R_TM`. A finite ground's reflected field is split as
/// `K ×` the perfect ground's exact image plus the [`ReflectedRemainder`] (FND-239).
pub fn ground_image_factor(freq_hz: f64, eps_r: f64, sigma: f64) -> Complex64 {
    let eps_c = complex_permittivity(freq_hz, eps_r, sigma);
    (eps_c - 1.0) / (eps_c + 1.0)
}

/// The six radial integrals the reflected field of any source and observation
/// direction is a combination of (see [`reflected_e_projected_fast`]'s `B(λ)`),
/// each `∫ (λ/kz0) e^{−j kz0 d} c(λ) J_n(λρ) dλ`:
/// `c = R_TE` (J0, J2), `R_TM·P²` (J0, J2), `R_TM·P·Q` (J1), `R_TM·Q²` (J0).
const SIX_ORDER: [usize; 6] = [0, 2, 0, 2, 1, 0];

/// How closely [`remainder_nodes`] follows `J_n(λρ)` past `λ_cap`. The electric integrands
/// are down as `1/λ²` there; the magnetic ones as `1/λ`, and coarse steps cost them 5e-3 of
/// the largest at `ρ/d = 1250` (FND-562).
#[derive(Clone, Copy)]
enum TailSteps {
    Coarse,
    Fine,
}

impl TailSteps {
    /// The most `λρ` grows in a step.
    fn radians(self) -> f64 {
        match self {
            Self::Coarse => 0.5,
            Self::Fine => 0.125,
        }
    }
}

/// The nodes of both branches of a Sommerfeld integral over a remainder: `sample` takes, at
/// each, `λ`, `kz0`, `(λ/kz0)dλ` and `dλ`, the last two times the node's weight.
fn remainder_nodes(
    rho: f64,
    d: f64,
    k0: f64,
    eps_c: Complex64,
    tail: TailSteps,
    mut sample: impl FnMut(f64, Complex64, Complex64, f64),
) {
    let kg2 = Complex64::new(k0 * k0, 0.0) * eps_c;
    // Both branches meet at grazing incidence (kz0 = 0), where `R_TM − K` turns
    // over within 1/√abs(εc) of it: their pieces that touch it are graded there
    // (FND-366, [`graded_trapezoid`]).
    let x0 = grazing_offset(eps_c);
    // Propagating: λ = k0 sinθ, kz0 = k0 cosθ, (λ/kz0)dλ = k0 sinθ dθ; grazing at
    // the upper end, so θ = θ_hi − x.
    let n_prop = 1000.max((8.0 * k0 * rho).ceil() as usize);
    let (th_lo, th_hi) = (1e-9, std::f64::consts::FRAC_PI_2 - 1e-9);
    graded_trapezoid(th_hi - th_lo, n_prop, x0, &mut |x, w| {
        let th = th_hi - x;
        sample(
            k0 * th.sin(),
            Complex64::new(k0 * th.cos(), 0.0),
            Complex64::new(k0 * th.sin() * w, 0.0),
            k0 * th.cos() * w,
        );
    });
    // Evanescent: λ = k0 cosh t, kz0 = −j k0 sinh t, (λ/kz0)dλ = j k0 cosh t dt.
    let evanescent = |t: f64| {
        (
            k0 * t.cosh(),
            Complex64::new(0.0, -k0 * t.sinh()),
            Complex64::new(0.0, k0 * t.cosh()),
            k0 * t.sinh(),
        )
    };
    let t_max = (45.0 / (k0 * d)).asinh();
    let scale = kg2.norm().sqrt() + k0;
    let lambda_cap = (45.0 / d).min(4.0 * scale);
    let t_cap = (lambda_cap / k0).max(1.0).acosh().clamp(1e-6, t_max);
    let n_cap = 1000.max((t_cap * rho * lambda_cap / 0.5).ceil() as usize);
    // Grazing at the lower end, so t = 1e-9 + x.
    graded_trapezoid(
        t_cap - 1e-9,
        n_cap.min(MAX_REMAINDER_SAMPLES),
        x0,
        &mut |x, w| {
            let (lambda, kz0, m, dl) = evanescent(1e-9 + x);
            sample(lambda, kz0, m * w, dl * w);
        },
    );
    // Trapezoid over [lo, hi] in n steps of a substitution `at(s) -> (λ, kz0,
    // (λ/kz0)dλ/ds, dλ/ds)`, for the pieces away from grazing incidence.
    let mut trapezoid =
        |lo: f64, hi: f64, n: usize, at: &dyn Fn(f64) -> (f64, Complex64, Complex64, f64)| {
            let h = (hi - lo) / n as f64;
            for i in 0..=n {
                let w = if i == 0 || i == n { 0.5 * h } else { h };
                let (lambda, kz0, m, dl) = at(lo + h * i as f64);
                sample(lambda, kz0, m * w, dl * w);
            }
        };
    // Beyond λ_cap the integrand decays as (|kg|/λ)² but still oscillates as λρ:
    // uniform in λ at under half a radian per step out to 30·(|kg| + k0), then the
    // t-substitution's geometric steps to e^{−45}. Measured: 300 in place of 30
    // moves Z by ≤ 0.06 %, four radials 50 µm over sea water included.
    let lambda_tail = (45.0 / d).min(30.0 * scale);
    if lambda_tail > lambda_cap {
        let n_tail = 200.max(((lambda_tail - lambda_cap) * rho / tail.radians()).ceil() as usize);
        trapezoid(
            lambda_cap,
            lambda_tail,
            n_tail.min(MAX_REMAINDER_SAMPLES),
            &|lambda: f64| {
                let u = (lambda * lambda - k0 * k0).sqrt();
                (
                    lambda,
                    Complex64::new(0.0, -u),
                    Complex64::new(0.0, lambda / u),
                    1.0,
                )
            },
        );
    }
    let t_tail = (lambda_tail / k0).max(1.0).acosh().clamp(t_cap, t_max);
    if t_max > t_tail {
        let n_last = match tail {
            TailSteps::Coarse => 1000,
            TailSteps::Fine => {
                let at_its_start = (t_max - t_tail) * lambda_tail * rho / tail.radians();
                1000.max(at_its_start.ceil() as usize)
            }
        };
        trapezoid(
            t_tail,
            t_max,
            n_last.min(MAX_REMAINDER_SAMPLES),
            &evanescent,
        );
    }
}

/// The six integrals of the **remainder** — the reflected field minus `K ×` the
/// perfect ground's image, i.e. with `(R_TE + K, R_TM − K)` in place of the
/// reflection coefficients (FND-239).
///
/// That remainder is `~1/R` near the image, not `~1/R³`, but its integrand tends
/// to a constant at large `λ` — `c∞ = (K, K, −Kε/(ε+1), −Kε/(ε+1), −jKε/(ε+1),
/// Kε/(ε+1))`, because `R_TM − K ≈ Kεk0²/((ε+1)λ²)` (`kg² = εk0²`) — so its
/// evanescent tail oscillates out to `λ ≈ 45/d` and aliases where `ρ ≫ d` (9 % off
/// at `ρ/d = 1000`, and the full kernel worse). `c∞·j·e^{−λd}·J_n` is subtracted
/// inside the integrand and added back in closed form:
/// `∫e^{−λd}J0(λρ)dλ = 1/R`, `∫e^{−λd}J1 = ρ/(R(R+d))`, `∫e^{−λd}J2 = ρ²/(R(R+d)²)`;
/// far out times `1 − e^{−λ/k0}` ([`STARTED_TAIL_FROM`]).
///
/// The integrand is O(1) and oscillating up to `λ ≈ |kg|` (it decays only beyond
/// the ground's own wavenumber), so the evanescent branch is split at
/// `λ_cap = min(45/d, 4(|kg| + k0))` and sampled finer than half a radian of
/// `λρ` per step below it.
fn remainder_integrals(rho: f64, d: f64, k0: f64, eps_c: Complex64) -> [Complex64; 6] {
    let kg2 = Complex64::new(k0 * k0, 0.0) * eps_c;
    let kk = (eps_c - 1.0) / (eps_c + 1.0);
    let ke = kk * eps_c / (eps_c + 1.0);
    let j = Complex64::new(0.0, 1.0);
    let c_inf = [kk, kk, -ke, -ke, -j * ke, ke];
    let started = k0 * rho.hypot(d) > STARTED_TAIL_FROM;
    let mut out = [Complex64::new(0.0, 0.0); 6];
    remainder_nodes(
        rho,
        d,
        k0,
        eps_c,
        TailSteps::Coarse,
        |lambda, kz0, measure, dl| {
            let kz1 = sqrt_im_neg(kg2 - Complex64::new(lambda * lambda, 0.0));
            let (r_te, r_tm) = fresnel_spectral(kz0, kz1, eps_c, false);
            let (r_te, r_tm) = (r_te + kk, r_tm - kk);
            let p = kz0 / k0;
            let q = lambda / k0;
            let phase = (-j * kz0 * d).exp() * measure;
            let x = lambda * rho;
            let jn = [bessel_j0(x), bessel_j1(x), bessel_j2(x)];
            let c = [
                r_te,
                r_te,
                r_tm * p * p,
                r_tm * p * p,
                r_tm * p * q,
                r_tm * q * q,
            ];
            let start = if started { 1.0 - (-q).exp() } else { 1.0 };
            let tail = j * (start * (-lambda * d).exp() * dl);
            for i in 0..6 {
                out[i] += (phase * c[i] - tail * c_inf[i]) * jn[SIX_ORDER[i]];
            }
        },
    );
    let laplace = [0, 1, 2].map(|n| {
        if started {
            started_laplace(rho, d, k0, n)
        } else {
            whole_laplace(rho, d, n)
        }
    });
    // The add-back is exact; the subtraction above went through the quadrature,
    // so the result carries that quadrature's error on the subtracted term,
    // `−c∞·E[g]` with `g = j·e^{−λd}·J_n(λρ)`, on top of the remainder's own.
    // Toward a perfect ground the true remainder goes to zero and only that
    // term is left, a floor independent of σ (FND-430: Im ≈ 9.3e-6 at d = 1.238,
    // about 1e-4 Ω on FND-416's wires). At σ → ∞, `abs(kg)` exceeds the `45/d`
    // limit, so `c∞` is never the integrand's asymptote inside the range: the
    // subtraction removes nothing and leaves only its own error. Adding the term
    // back through the same quadrature instead would cancel it, but that is
    // `Q[f]`, the integral without the subtraction — FND-239's tail aliasing
    // (9 % at `ρ/d = 1000`) returns. On real grounds the error is the
    // remainder's own, measured 5e-7 to 1.2e-4 of it against 8× the nodes.
    for i in 0..6 {
        out[i] += j * c_inf[i] * laplace[SIX_ORDER[i]];
    }
    out
}

/// `∫(1 − e^{−λ/k0})·e^{−λd}·J_n(λρ) dλ`, for `n` 0 to 2.
///
/// The factor starts at `λ = 0` what the remainder integrals take out of their integrand.
/// Started at full size it had a slope there, `ρ/2` with `J1` and `−d` with `J0`, that the
/// quadrature was a step's error off by (FND-562): 1e-3 of the largest integral at 500 m.
fn started_laplace(rho: f64, d: f64, k0: f64, n: usize) -> f64 {
    whole_laplace(rho, d, n) - whole_laplace(rho, d + 1.0 / k0, n)
}

/// `∫e^{−λd}·J_n(λρ) dλ`, for `n` 0 to 2.
fn whole_laplace(rho: f64, d: f64, n: usize) -> f64 {
    let r = (rho * rho + d * d).sqrt();
    match n {
        0 => 1.0 / r,
        1 => rho / (r * (r + d)),
        _ => rho * rho / (r * (r + d) * (r + d)),
    }
}

/// The electric six start their tail softly ([`started_laplace`]) from this many radians to
/// the image, three wavelengths. The error it cures grows as the square of that distance and
/// is 4e-5 here; nearer, a softer tail would move the solver's values by a millionth for
/// nothing.
const STARTED_TAIL_FROM: f64 = 20.0;

/// The Bessel orders of [`remainder_h_integrals`].
const SIX_H_ORDER: [usize; 6] = [0, 2, 1, 0, 2, 1];

/// The six integrals of the remainder's magnetic field ([`project_six_h`]), each
/// `∫ (λ/kz0) e^{−j kz0 d} c(λ) J_n(λρ) dλ`: `c = (R_TE + K)·P` (J0, J2), `(R_TE + K)·Q`
/// (J1), `(R_TM − K)·P` (J0, J2), `(R_TM − K)·Q` (J1), with `P = kz0/k0`, `Q = λ/k0`.
///
/// `P` and `Q` make the first three grow with `λ`: they tend to `K·(λ/k0 + k0·d/2)·e^{−λd}`,
/// `j` times that for `Q`. The constant is the growing term's share of
/// `e^{−j kz0 d} ≈ e^{−λd}(1 + k0²d/2λ)`; both are taken out of the integrand and added
/// back in closed form, as [`remainder_integrals`] does with its constants and for the same
/// reason; the constant starts as theirs do ([`started_laplace`]). The other three fall as `1/λ` and need nothing.
fn remainder_h_integrals(rho: f64, d: f64, k0: f64, eps_c: Complex64) -> [Complex64; 6] {
    let kg2 = Complex64::new(k0 * k0, 0.0) * eps_c;
    let kk = (eps_c - 1.0) / (eps_c + 1.0);
    let j = Complex64::new(0.0, 1.0);
    let still = 0.5 * k0 * d;
    let mut out = [Complex64::new(0.0, 0.0); 6];
    remainder_nodes(
        rho,
        d,
        k0,
        eps_c,
        TailSteps::Fine,
        |lambda, kz0, measure, dl| {
            let kz1 = sqrt_im_neg(kg2 - Complex64::new(lambda * lambda, 0.0));
            let (r_te, r_tm) = fresnel_spectral(kz0, kz1, eps_c, false);
            let (r_te, r_tm) = (r_te + kk, r_tm - kk);
            let (p, q) = (kz0 / k0, lambda / k0);
            let phase = (-j * kz0 * d).exp() * measure;
            let x = lambda * rho;
            let jn = [bessel_j0(x), bessel_j1(x), bessel_j2(x)];
            let tail = kk * ((q + still * (1.0 - (-q).exp())) * (-lambda * d).exp() * dl);
            out[0] += (phase * r_te * p - tail) * jn[0];
            out[1] += (phase * r_te * p - tail) * jn[2];
            out[2] += (phase * r_te * q - j * tail) * jn[1];
            out[3] += phase * r_tm * p * jn[0];
            out[4] += phase * r_tm * p * jn[2];
            out[5] += phase * r_tm * q * jn[1];
        },
    );
    // `∫λe^{−λd}J_n` for J0, J1, J2.
    let r = (rho * rho + d * d).sqrt();
    let (s, r3) = (r + d, r * r * r);
    let growing = [d / r3, rho / r3, rho * rho * (r + s) / (r3 * s * s)];
    let back = |n: usize| kk * (growing[n] / k0 + still * started_laplace(rho, d, k0, n));
    out[0] += back(0);
    out[1] += back(2);
    out[2] += j * back(1);
    out
}

/// The magnetic field along `obs` of a unit moment along `src`, in the sign of
/// [`project_six`], from [`remainder_h_integrals`]' six.
///
/// For a reflected plane wave going up along `k̂`, `k̂ × p̂ = ŝ` and `k̂ × ŝ = −p̂`
/// (`ŝ` its TE direction, `p̂` its TM one), so `η0·H` is the electric dyadic with the reflected polarisations changed
/// places; the azimuth integrals are done as there.
fn project_six_h(
    src: [f64; 3],
    obs: [f64; 3],
    dx: f64,
    dy: f64,
    six: &[Complex64; 6],
    k0: f64,
) -> Complex64 {
    let pi = std::f64::consts::PI;
    let rho = (dx * dx + dy * dy).sqrt();
    let (cf, sf) = if rho > 0.0 {
        (dx / rho, dy / rho)
    } else {
        (1.0, 0.0)
    };
    let (c2, s2) = (cf * cf - sf * sf, 2.0 * cf * sf);
    let cross = src[0] * obs[1] - src[1] * obs[0];
    let turned =
        (src[0] * obs[1] + src[1] * obs[0]) * c2 - (src[0] * obs[0] - src[1] * obs[1]) * s2;
    let round = |v: [f64; 3]| v[1] * cf - v[0] * sf;
    let j2pi = Complex64::new(0.0, 2.0 * pi);
    let te = six[0] * (pi * cross) + six[1] * (pi * turned) - j2pi * six[2] * (obs[2] * round(src));
    let tm =
        -six[3] * (pi * cross) + six[4] * (pi * turned) + j2pi * six[5] * (src[2] * round(obs));
    (te + tm) * (k0 / (8.0 * pi * pi))
}

/// A bound on one remainder integral's sampling below `λ_cap` (a ground far
/// more conductive than sea water at a long distance would ask for more).
const MAX_REMAINDER_SAMPLES: usize = 400_000;

/// Growth of the quadrature step away from grazing incidence: a step is at most
/// `GRAZING_GRADE` of its distance from it (plus [`grazing_offset`]), FND-366.
const GRAZING_GRADE: f64 = 0.025;

/// The innermost scale of the grading at grazing incidence, as a fraction of the
/// width `abs(δ) = 1/√abs(εc)` over which `R_TM − K` turns over there.
const GRAZING_OFFSET_FRACTION: f64 = 0.125;

/// The least grading offset: an `εc` so large its magnitude overflows (an absurd
/// `σ`) would give 0, and a step of `GRAZING_GRADE · x` never leaves `x = 0`. Ten
/// times the `1e-9` the branches stop short of grazing incidence by.
const GRAZING_OFFSET_MIN: f64 = 1e-10;

/// The grading offset `X0 = abs(δ)/8`, `δ = 1/√εc`, clamped to
/// [`GRAZING_OFFSET_MIN`]: finite and positive for every `εc`, an overflowed or
/// NaN one included.
fn grazing_offset(eps_c: Complex64) -> f64 {
    (GRAZING_OFFSET_FRACTION / eps_c.norm().sqrt()).max(GRAZING_OFFSET_MIN)
}

/// Nodes `0 = x_0 < x_1 < … = len` of a quadrature whose step grows away from
/// grazing incidence at `x = 0`: `step(x) = min(h, GRAZING_GRADE·(x + x0))`, so
/// far from it the nodes are `h` apart and near it they resolve `x0`
/// geometrically. The last interval is between half a step and one and a half.
/// While the node count is under [`MAX_REMAINDER_SAMPLES`] the steps are graded;
/// beyond it they are `h`, so the count is bounded by that plus `len/h` whatever
/// `x0` is.
fn grazing_nodes(len: f64, h: f64, x0: f64) -> Vec<f64> {
    let mut xs = vec![0.0];
    let mut x = 0.0f64;
    loop {
        let step = if xs.len() < MAX_REMAINDER_SAMPLES {
            h.min(GRAZING_GRADE * (x + x0))
        } else {
            h
        };
        if x + 1.5 * step >= len {
            xs.push(len);
            return xs;
        }
        x += step;
        xs.push(x);
    }
}

/// The trapezoid rule over `[0, len]` on [`grazing_nodes`] with the uniform step
/// `len/n`: `f(x, weight)` at each node (FND-366).
///
/// Both branches of a Sommerfeld integral end at grazing incidence (`kz0 = 0`),
/// where `R_TM − K ≈ −2δ/(u + δ)` (`u = kz0/k0`, `δ = 1/√εc`) changes by order one
/// over a width `abs(δ)` on either side. A uniform step wider than that turns each
/// branch's end sample into a whole half step's error, `≈ −k0·(h_prop + j·h_evan)·J0(k0ρ)`
/// in the vertical–vertical integral, independent of the height and of `σ` once
/// `abs(δ)` is below the step: the floor a wire with a vertical part kept as the
/// ground tended to a perfect one. Over soil `GRAZING_GRADE·x0 > h` and the rule is
/// the uniform one.
fn graded_trapezoid(len: f64, n: usize, x0: f64, f: &mut dyn FnMut(f64, f64)) {
    let xs = grazing_nodes(len, len / n as f64, x0);
    let last = xs.len() - 1;
    for i in 0..=last {
        let lo = xs[i.saturating_sub(1)];
        let hi = xs[(i + 1).min(last)];
        f(xs[i], 0.5 * (hi - lo));
    }
}

/// The reflected field projected on `obs_dir` from a unit moment along `src_dir`
/// given the six radial integrals at that `(ρ, d)` — the combination of
/// [`reflected_e_projected_fast`]'s doc comment.
fn project_six(
    src: [f64; 3],
    obs: [f64; 3],
    dx: f64,
    dy: f64,
    six: &[Complex64; 6],
    k0: f64,
) -> Complex64 {
    let pi = std::f64::consts::PI;
    let rho = (dx * dx + dy * dy).sqrt();
    let (cf, sf) = if rho > 0.0 {
        (dx / rho, dy / rho)
    } else {
        (1.0, 0.0)
    };
    let (c2, s2) = (cf * cf - sf * sf, 2.0 * cf * sf);
    let ss = src[0] * obs[0] + src[1] * obs[1];
    let dd = (src[0] * obs[0] - src[1] * obs[1]) * c2 + (src[0] * obs[1] + src[1] * obs[0]) * s2;
    let s_rho = src[0] * cf + src[1] * sf;
    let o_rho = obs[0] * cf + obs[1] * sf;
    let j = Complex64::new(0.0, 1.0);
    let b = (six[0] - six[2]) * (pi * ss)
        + (six[1] + six[3]) * (pi * dd)
        + six[4] * (j * 2.0 * pi * (src[2] * o_rho - obs[2] * s_rho))
        + six[5] * (2.0 * pi * src[2] * obs[2]);
    Complex64::new(k0 * ETA0 / (8.0 * pi * pi), 0.0) * b
}

/// The remainder kernel evaluated directly (no table): the reflected field minus
/// `K ×` the perfect ground's. For the tests that pin the split and the table.
#[allow(clippy::too_many_arguments)]
pub fn reflected_remainder_direct(
    src_dir: [f64; 3],
    obs_dir: [f64; 3],
    dx: f64,
    dy: f64,
    d: f64,
    freq_hz: f64,
    eps_r: f64,
    sigma: f64,
) -> Complex64 {
    let k0 = 2.0 * std::f64::consts::PI * freq_hz / C0;
    let eps_c = complex_permittivity(freq_hz, eps_r, sigma);
    let rho = (dx * dx + dy * dy).sqrt();
    let six = remainder_integrals(rho, d, k0, eps_c);
    project_six(src_dir, obs_dir, dx, dy, &six, k0)
}

/// Node spacing of the [`ReflectedRemainder`] table in both coordinates. Measured
/// (14.2 MHz, εr 13, σ 0.005, d ∈ [0.002, 2] m, ρ ≤ 15 m, 300 points): worst
/// 4.6e-4, mean 1.5e-4 of the largest of the six, on 27 × 50 nodes.
const REMAINDER_STEP: f64 = 0.3;

/// The remainder's six integrals tabulated once per solve (FND-239), so the
/// Z-fill can integrate it as finely as the ground's nearness asks at the cost of
/// an interpolation per sample, not a Sommerfeld integral.
///
/// Coordinates: `x = ln d` and `y = asinh(ρ/d) + k0·ρ` — logarithmic in `ρ` near
/// the image, where the remainder varies on the scale `d`, and linear in `kρ` far
/// from it, where it varies on the wavelength. Each node stores the six times
/// `R·e^{jk0R}`, which takes out the `~e^{−jk0R}/R` behaviour; interpolation is
/// Catmull-Rom (third order measured; bilinear was second order and 60× worse at
/// the same spacing), with one padding node on each side — below `ρ = 0` by parity
/// (`J1` odd, `J0`/`J2` even). A coordinate with no extent — every pair at one
/// height sum (a horizontal wire), or every pair on one vertical (`ρ = 0`) — is a
/// single node and is not interpolated.
pub struct ReflectedRemainder {
    k0: f64,
    field: RemainderField,
    x: Axis,
    y: Axis,
    nodes: Vec<[Complex64; 6]>,
}

/// Which of the remainder's two fields: its six integrals, how they fall off, and how they
/// make a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RemainderField {
    Electric,
    Magnetic,
}

impl RemainderField {
    pub(crate) fn six(self, rho: f64, d: f64, k0: f64, eps_c: Complex64) -> [Complex64; 6] {
        match self {
            Self::Electric => remainder_integrals(rho, d, k0, eps_c),
            Self::Magnetic => remainder_h_integrals(rho, d, k0, eps_c),
        }
    }

    pub(crate) fn project(
        self,
        src_dir: [f64; 3],
        obs_dir: [f64; 3],
        dx: f64,
        dy: f64,
        six: &[Complex64; 6],
        k0: f64,
    ) -> Complex64 {
        match self {
            Self::Electric => project_six(src_dir, obs_dir, dx, dy, six, k0),
            Self::Magnetic => project_six_h(src_dir, obs_dir, dx, dy, six, k0),
        }
    }

    fn bessel_orders(self) -> [usize; 6] {
        match self {
            Self::Electric => SIX_ORDER,
            Self::Magnetic => SIX_H_ORDER,
        }
    }

    /// What a node is multiplied by beside `e^{jk0R}`: near the image the electric six go as
    /// `1/R`, the magnetic as `1/R²`.
    fn falloff(self, r: f64) -> f64 {
        match self {
            Self::Electric => r,
            Self::Magnetic => r * r,
        }
    }
}

/// Whether the remainder's quadrature resolves `J_n(λρ)` at this offset: below
/// [`MAX_REMAINDER_SAMPLES`] in each piece ([`remainder_nodes`]).
pub(crate) fn remainder_resolves(rho: f64, d: f64, k0: f64, eps_c: Complex64) -> bool {
    let scale = k0 * (eps_c.norm().sqrt() + 1.0);
    let cap = (45.0 / d).min(4.0 * scale);
    let tail = (45.0 / d).min(30.0 * scale);
    let t_cap = (cap / k0).max(1.0).acosh();
    let most = (t_cap * rho * cap).max((tail - cap) * rho) / TailSteps::Fine.radians();
    most.max(8.0 * k0 * rho) < MAX_REMAINDER_SAMPLES as f64
}

/// One table coordinate: `n` nodes from `lo` in steps of `REMAINDER_STEP`, plus a
/// padding node on each side; `n == 1` means a collapsed coordinate.
struct Axis {
    lo: f64,
    n: usize,
}

impl Axis {
    fn new(lo: f64, hi: f64) -> Self {
        if hi - lo <= 1e-9 * (1.0 + lo.abs()) {
            return Self { lo, n: 1 };
        }
        let n = ((hi - lo) / REMAINDER_STEP).ceil() as usize + 1;
        Self { lo, n }
    }

    /// Stored node count (with padding).
    fn stored(&self) -> usize {
        if self.n == 1 {
            1
        } else {
            self.n + 2
        }
    }

    /// The coordinate of stored node `i`.
    fn at(&self, i: usize) -> f64 {
        if self.n == 1 {
            self.lo
        } else {
            self.lo + REMAINDER_STEP * (i as f64 - 1.0)
        }
    }

    /// The four stored nodes and Catmull-Rom weights around coordinate `v`.
    fn weights(&self, v: f64) -> ([usize; 4], [f64; 4], usize) {
        if self.n == 1 {
            return ([0; 4], [1.0, 0.0, 0.0, 0.0], 1);
        }
        let f = ((v - self.lo) / REMAINDER_STEP).clamp(0.0, (self.n - 1) as f64);
        let i = (f.floor() as usize).min(self.n - 2);
        let t = f - i as f64;
        let (t2, t3) = (t * t, t * t * t);
        (
            [i, i + 1, i + 2, i + 3],
            [
                0.5 * (-t3 + 2.0 * t2 - t),
                0.5 * (3.0 * t3 - 5.0 * t2 + 2.0),
                0.5 * (-3.0 * t3 + 4.0 * t2 + t),
                0.5 * (t3 - t2),
            ],
            4,
        )
    }
}

impl ReflectedRemainder {
    /// Tabulate for every pair of points whose height sum lies in `[d_min, d_max]`
    /// (`d_min > 0`) and whose horizontal offset is at most `rho_max`.
    pub fn new(freq_hz: f64, eps_r: f64, sigma: f64, d_min: f64, d_max: f64, rho_max: f64) -> Self {
        let ground = (freq_hz, eps_r, sigma);
        Self::of(RemainderField::Electric, ground, d_min, d_max, rho_max)
    }

    /// How many nodes such a table takes.
    pub(crate) fn node_count(k0: f64, d_min: f64, d_max: f64, rho_max: f64) -> usize {
        let (x, y) = Self::axes(k0, d_min, d_max, rho_max);
        x.stored() * y.stored()
    }

    fn axes(k0: f64, d_min: f64, d_max: f64, rho_max: f64) -> (Axis, Axis) {
        let y_hi = if rho_max > 1e-9 * d_min {
            Self::y_of(rho_max, d_min, k0)
        } else {
            0.0
        };
        (Axis::new(d_min.ln(), d_max.ln()), Axis::new(0.0, y_hi))
    }

    /// [`new`](Self::new) for either field, over the ground `(freq_hz, eps_r, sigma)`.
    pub(crate) fn of(
        field: RemainderField,
        (freq_hz, eps_r, sigma): (f64, f64, f64),
        d_min: f64,
        d_max: f64,
        rho_max: f64,
    ) -> Self {
        use rayon::prelude::*;
        assert!(
            d_min > 0.0 && d_max >= d_min,
            "height sums {d_min}..{d_max}"
        );
        let k0 = 2.0 * std::f64::consts::PI * freq_hz / C0;
        let eps_c = complex_permittivity(freq_hz, eps_r, sigma);
        let (x, y) = Self::axes(k0, d_min, d_max, rho_max);
        let orders = field.bessel_orders();
        let nodes = (0..x.stored() * y.stored())
            .into_par_iter()
            .map(|at| {
                let d = x.at(at / y.stored()).exp();
                let yv = y.at(at % y.stored());
                let rho = Self::rho_of(yv.abs(), d, k0);
                let mut six = field.six(rho, d, k0, eps_c);
                if yv < 0.0 {
                    for (v, order) in six.iter_mut().zip(orders) {
                        if order == 1 {
                            *v = -*v; // J1 is odd in ρ
                        }
                    }
                }
                let r = (rho * rho + d * d).sqrt();
                let w = Complex64::from_polar(field.falloff(r), k0 * r);
                six.map(|v| v * w)
            })
            .collect();
        Self {
            k0,
            field,
            x,
            y,
            nodes,
        }
    }

    fn y_of(rho: f64, d: f64, k0: f64) -> f64 {
        (rho / d).asinh() + k0 * rho
    }

    /// The `ρ ≥ 0` at which `y_of` is `y ≥ 0`: bisection, since both terms grow
    /// and the root is below either one's own inverse.
    fn rho_of(y: f64, d: f64, k0: f64) -> f64 {
        let (mut lo, mut hi) = (0.0, (d * y.sinh()).min(y / k0));
        for _ in 0..200 {
            let mid = 0.5 * (lo + hi);
            if Self::y_of(mid, d, k0) < y {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    }

    /// The remainder's reflected field projected on `obs_dir` from a unit moment
    /// along `src_dir`, at horizontal offset `(dx, dy)` and height sum `d`, in
    /// [`reflected_e_projected_fast`]'s normalisation.
    pub fn kernel(
        &self,
        src_dir: [f64; 3],
        obs_dir: [f64; 3],
        dx: f64,
        dy: f64,
        d: f64,
    ) -> Complex64 {
        let six = self.six(dx.hypot(dy), d);
        self.field.project(src_dir, obs_dir, dx, dy, &six, self.k0)
    }

    /// The six integrals at an offset and height sum the table was made for.
    pub(crate) fn six(&self, rho: f64, d: f64) -> [Complex64; 6] {
        let (ix, wx, nx) = self.x.weights(d.ln());
        let (iy, wy, ny) = self.y.weights(Self::y_of(rho, d, self.k0));
        let stride = self.y.stored();
        let mut six = [Complex64::new(0.0, 0.0); 6];
        for a in 0..nx {
            for b in 0..ny {
                let node = &self.nodes[ix[a] * stride + iy[b]];
                let w = wx[a] * wy[b];
                for (s, v) in six.iter_mut().zip(node) {
                    *s += v * w;
                }
            }
        }
        let r = (rho * rho + d * d).sqrt();
        let unweight = Complex64::from_polar(1.0 / self.field.falloff(r), -self.k0 * r);
        six.map(|v| v * unweight)
    }
}

// ---------------------------------------------------------------------------
// Bessel functions J0, J1, J2 (Abramowitz & Stegun 9.4, ~1e-7 accuracy).
// ---------------------------------------------------------------------------

/// Bessel function of the first kind, order 0.
pub fn bessel_j0(x: f64) -> f64 {
    let ax = x.abs();
    if ax < 3.0 {
        let t = (x / 3.0) * (x / 3.0);
        1.0 + t
            * (-2.2499997
                + t * (1.2656208
                    + t * (-0.3163866 + t * (0.0444479 + t * (-0.0039444 + t * 0.0002100)))))
    } else {
        let z = 3.0 / ax;
        let f0 = 0.79788456
            + z * (-0.00000077
                + z * (-0.00552740
                    + z * (-0.00009512 + z * (0.00137237 + z * (-0.00072805 + z * 0.00014476)))));
        // The leading phase constant is π/4 (A&S 9.4.3).
        let theta = ax - std::f64::consts::FRAC_PI_4
            + z * (-0.04166397
                + z * (-0.00003954
                    + z * (0.00262573 + z * (-0.00054125 + z * (-0.00029333 + z * 0.00013558)))));
        f0 * theta.cos() / ax.sqrt()
    }
}

/// Bessel function of the first kind, order 1.
pub fn bessel_j1(x: f64) -> f64 {
    let ax = x.abs();
    if ax < 3.0 {
        let t = (x / 3.0) * (x / 3.0);
        x * (0.5
            + t * (-0.56249985
                + t * (0.21093573
                    + t * (-0.03954289 + t * (0.00443319 + t * (-0.00031761 + t * 0.00001109))))))
    } else {
        let z = 3.0 / ax;
        let f1 = 0.79788456
            + z * (0.00000156
                + z * (0.01659667
                    + z * (0.00017105 + z * (-0.00249511 + z * (0.00113653 + z * (-0.00020033))))));
        // The leading phase constant is 3π/4 (A&S 9.4.6).
        let theta = ax - 3.0 * std::f64::consts::FRAC_PI_4
            + z * (0.12499612
                + z * (0.00005650
                    + z * (-0.00637879 + z * (0.00074348 + z * (0.00079824 + z * (-0.00029166))))));
        let m = f1 * theta.cos() / ax.sqrt();
        if x < 0.0 {
            -m
        } else {
            m
        }
    }
}

/// Bessel function of the first kind, order 2, via the recurrence
/// `J2(x) = (2/x) J1(x) − J0(x)`.
pub fn bessel_j2(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        0.0
    } else {
        2.0 / x * bessel_j1(x) - bessel_j0(x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::MU0;

    /// The clamp's one job (FND-375): ε_r = 0 with σ given is a pure-conductivity
    /// medium, finite and equal to ε_r = 1e-6 to round-off, as nec2c solves the two
    /// alike. A negative ε_r is the parser's to refuse, not this guard's to read.
    #[test]
    fn a_zero_permittivity_is_guarded_and_equals_one_part_in_a_million() {
        let zero = complex_permittivity(29.9e6, 0.0, 0.005);
        let tiny = complex_permittivity(29.9e6, 1.0e-6, 0.005);
        assert!(zero.re.is_finite() && zero.im.is_finite(), "{zero}");
        assert!(
            (zero - tiny).norm() <= 1e-12 * tiny.norm(),
            "{zero} vs {tiny}"
        );
        assert!(zero.re > 0.0, "{zero}");
    }

    /// Where the correction applies, one deck per condition (FND-217): the solve
    /// gates on this and the low-ground caveat names the remedy on it.
    #[test]
    fn the_correction_applies_to_one_straight_singly_fed_wire_above_ground() {
        let applies = |body: &str| {
            let src = format!("{body}GE 1\nGN 2 0 0 0 13 0.005\nFR 0 1 0 0 14.2 0\nEN\n");
            let deck = nec_parser::parse(&src).expect("parse").deck;
            let segs = crate::build_geometry(&deck).expect("geometry");
            correction_verdict(&deck, &segs, 14.2e6) == CorrectionVerdict::Applies
        };
        let dipole = "GW 1 21 -5.28 0 0.6 5.28 0 0.6 .001\n";
        assert!(
            applies(&format!("{dipole}EX 0 1 11 0 1 0\n")),
            "a straight dipole"
        );
        assert!(
            applies(&format!("{dipole}EX 4 1 11 0 1 0\n")),
            "a current source is a feed like any other"
        );
        assert!(
            applies("GW 1 21 -3 0 1 4 0 6 .001\nEX 0 1 11 0 1 0\n"),
            "a tilted straight wire"
        );
        assert!(
            !applies(
                "GW 1 11 0 0 1.6 -3.7 0 0.6 .001\nGW 2 11 0 0 1.6 3.7 0 0.6 .001\nEX 0 1 1 0 1 0\n"
            ),
            "a bent wire"
        );
        assert!(
            !applies(&format!(
                "{dipole}GW 2 21 -5.28 1 0.6 5.28 1 0.6 .001\nEX 0 1 11 0 1 0\n"
            )),
            "parallel wires that are not one line"
        );
        assert!(
            !applies("GW 1 41 -10 0 0.6 10 0 0.6 .001\nEX 0 1 11 0 1 0\nEX 0 1 31 0 1 0\n"),
            "two feeds"
        );
        assert!(
            !applies(&format!(
                "{dipole}GW 9 3 40 40 0.6 41 40 0.6 .001\nNT 1 11 9 2 0 -0.01 0 0 0 0\nEX 0 1 11 0 1 0\n"
            )),
            "a network"
        );
        // A wire touching finite ground never reaches this: it is refused as buried
        // geometry first. (The test is on midpoints, so it would say yes.)
    }

    /// The mesh and height halves of the verdict (FND-325), on the decks the CLI
    /// gates measure against nec2c (`sommerfeld_resolution_bound.rs`).
    #[test]
    fn the_verdict_declines_a_segment_longer_than_its_height_and_caveats_below_the_band() {
        let verdict = |gw: &str, f_mhz: f64| {
            let src = format!(
                "{gw}GE 0\nEX 0 1 11 0 1 0\nGN 2 0 0 0 13 0.005\nFR 0 1 0 0 {f_mhz} 0\nEN\n"
            );
            let deck = nec_parser::parse(&src).expect("parse").deck;
            let segs = crate::build_geometry(&deck).expect("geometry");
            correction_verdict(&deck, &segs, f_mhz * 1e6)
        };
        // Δ = 5/21 = 0.238 m at 0.02 m: 11.9× its height.
        match verdict("GW 1 21 -2.5 0 0.02 2.5 0 0.02 0.001\n", 29.9) {
            CorrectionVerdict::Unresolved {
                tag,
                length,
                height,
                ..
            } => {
                assert_eq!(tag, 1);
                assert!(
                    (length / height - 11.905).abs() < 0.01,
                    "{length} / {height}"
                );
            }
            other => panic!("expected Unresolved, got {other:?}"),
        }
        // The boundary: 0.15 m, 1.59×.
        assert!(matches!(
            verdict("GW 1 21 -2.5 0 0.15 2.5 0 0.15 0.001\n", 29.9),
            CorrectionVerdict::Unresolved { .. }
        ));
        // 0.30 m, 0.79×, at 0.030 λ: inside the bound and the band.
        assert_eq!(
            verdict("GW 1 21 -2.5 0 0.3 2.5 0 0.3 0.001\n", 29.9),
            CorrectionVerdict::Applies
        );
        // 0.05 m with 189 segments (Δ/H 0.53) is resolved, but 0.005 λ up.
        match verdict("GW 1 189 -2.5 0 0.05 2.5 0 0.05 0.001\n", 29.9) {
            CorrectionVerdict::AppliesBelowMeasuredBand { height_wavelengths } => {
                assert!(
                    (height_wavelengths - 0.004987).abs() < 1e-5,
                    "{height_wavelengths}"
                );
            }
            other => panic!("expected AppliesBelowMeasuredBand, got {other:?}"),
        }
        // The tilted branch takes the same bound: 5 m at 3°, its low end 0.02 m up.
        assert!(matches!(
            verdict("GW 1 21 -2.4966 0 0.02 2.4966 0 0.28168 0.001\n", 29.9),
            CorrectionVerdict::Unresolved { .. }
        ));
        assert!(!CorrectionVerdict::Unresolved {
            tag: 1,
            segment: 1,
            length: 1.0,
            height: 0.1
        }
        .applies());
        assert!(
            CorrectionVerdict::AppliesBelowMeasuredBand {
                height_wavelengths: 0.005
            }
            .applies()
                && !CorrectionVerdict::AppliesBelowMeasuredBand {
                    height_wavelengths: 0.005
                }
                .recommendable()
        );
    }

    const FREQ: f64 = 14.2e6;
    const LAM: f64 = C0 / FREQ;
    const FRAC: f64 = std::f64::consts::FRAC_1_SQRT_2;

    fn k0() -> f64 {
        2.0 * std::f64::consts::PI * FREQ / C0
    }

    /// Exact free-space E_x of an x-directed Hertzian element (moment I·dl = 1) at
    /// offset (dx, dy, dz): E_x = jωμ0 (g + ∂²g/∂x²/k0²).
    fn ex_freespace(dx: f64, dy: f64, dz: f64) -> Complex64 {
        let k = k0();
        let omega = 2.0 * std::f64::consts::PI * FREQ;
        let r = (dx * dx + dy * dy + dz * dz).sqrt();
        let e = Complex64::new(0.0, -k * r).exp();
        let g = e / (4.0 * std::f64::consts::PI * r);
        let gp = -(Complex64::new(1.0, k * r)) * e / (4.0 * std::f64::consts::PI * r * r);
        let gpp = e * Complex64::new(2.0 - k * k * r * r, 2.0 * k * r)
            / (4.0 * std::f64::consts::PI * r.powi(3));
        let d2 = Complex64::new(dx * dx / (r * r), 0.0) * gpp
            + Complex64::new(1.0 / r - dx * dx / r.powi(3), 0.0) * gp;
        Complex64::new(0.0, omega * MU0) * (g + d2 / Complex64::new(k * k, 0.0))
    }

    /// Exact free-space E projected on `obs_dir` from a unit current moment along
    /// `src_dir` at offset (dx,dy,dz): E = jωμ0[(ô·ŝ)g + (ô·∇∇g·ŝ)/k0²].
    fn eproj_freespace(src: [f64; 3], obs: [f64; 3], dx: f64, dy: f64, dz: f64) -> Complex64 {
        let k = k0();
        let omega = 2.0 * std::f64::consts::PI * FREQ;
        let rv = [dx, dy, dz];
        let r = (dx * dx + dy * dy + dz * dz).sqrt();
        let e = Complex64::new(0.0, -k * r).exp();
        let g = e / (4.0 * std::f64::consts::PI * r);
        let gp = -(Complex64::new(1.0, k * r)) * e / (4.0 * std::f64::consts::PI * r * r);
        let gpp = e * Complex64::new(2.0 - k * k * r * r, 2.0 * k * r)
            / (4.0 * std::f64::consts::PI * r.powi(3));
        let mut quad = Complex64::new(0.0, 0.0);
        let mut odots = 0.0;
        for i in 0..3 {
            odots += obs[i] * src[i];
            for j in 0..3 {
                let dij = if i == j { 1.0 } else { 0.0 };
                let d2 = Complex64::new(rv[i] * rv[j] / (r * r), 0.0) * gpp
                    + Complex64::new(dij / r - rv[i] * rv[j] / r.powi(3), 0.0) * gp;
                quad += Complex64::new(obs[i] * src[j], 0.0) * d2;
            }
        }
        Complex64::new(0.0, omega * MU0)
            * (Complex64::new(odots, 0.0) * g + quad / Complex64::new(k * k, 0.0))
    }

    /// PEC self-check for the GENERAL reflected dyadic: with (R_TE,R_TM)=(−1,+1) the
    /// 2-D spectral integral must reproduce the free-space image-dyadic field
    /// (image source direction (−sx,−sy,+sz)) for every orientation pair.
    #[test]
    fn pec_general_dyadic_matches_image_for_all_orientations() {
        // Representative pairs (full matrix in the Python study; the oracle is slow).
        let cases: &[([f64; 3], [f64; 3], f64, f64)] = &[
            ([1.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0.2 * LAM, 0.25 * LAM),
            ([0.0, 0.0, 1.0], [0.0, 0.0, 1.0], 0.2 * LAM, 0.0),
            ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.25 * LAM, 0.1 * LAM),
        ];
        for &(src, obs, dx, dy) in cases {
            let d = 2.0 * 0.05 * LAM;
            let somm = reflected_e_projected(src, obs, dx, dy, d, FREQ, 1.0, 0.0, true);
            let img = eproj_freespace([-src[0], -src[1], src[2]], obs, dx, dy, d);
            let rel = (somm - img).norm() / img.norm();
            assert!(
                rel < 1e-3,
                "src={src:?} obs={obs:?} dx={dx} dy={dy} rel={rel:.2e}"
            );
        }
    }

    /// The fast 1-D reduced dyadic must match the 2-D oracle for all orientations.
    #[test]
    fn fast_dyadic_matches_2d_oracle() {
        // Representative orientation pairs (the full matrix is covered in the Python
        // study; the 2-D oracle is slow, so keep the in-Rust cross-check lean).
        let cases: &[([f64; 3], [f64; 3], f64, f64)] = &[
            ([1.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0.2 * LAM, 0.25 * LAM), // horizontal off-axis
            ([0.0, 0.0, 1.0], [0.0, 0.0, 1.0], 0.2 * LAM, 0.0),        // vertical
            ([FRAC, 0.0, FRAC], [0.0, FRAC, FRAC], 0.2 * LAM, 0.15 * LAM), // tilted, cross
        ];
        for &(src, obs, dx, dy) in cases {
            let d = 2.0 * 0.05 * LAM;
            let fast = reflected_e_projected_fast(src, obs, dx, dy, d, FREQ, 13.0, 0.005, false);
            let oracle = reflected_e_projected(src, obs, dx, dy, d, FREQ, 13.0, 0.005, false);
            let rel = (fast - oracle).norm() / oracle.norm();
            assert!(rel < 1e-3, "src={src:?} obs={obs:?} rel={rel:.2e}");
        }
    }

    /// Primary gate for the fast dyadic: its PEC limit must reproduce the exact
    /// free-space image-dyadic field for every orientation — valid everywhere
    /// (unlike the 2-D oracle, which loses accuracy in the low-d/large-ρ pole
    /// corner). Includes x/z AND z/x, whose φ-odd cross term catches sign errors a
    /// symmetric test would miss.
    #[test]
    fn fast_dyadic_pec_matches_image_all_orientations() {
        let cases: &[([f64; 3], [f64; 3], f64, f64)] = &[
            ([1.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0.3 * LAM, 0.0), // x/x on-axis
            ([1.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0.2 * LAM, 0.25 * LAM), // x/x off-axis
            ([0.0, 1.0, 0.0], [0.0, 1.0, 0.0], 0.25 * LAM, 0.0), // y/y offset along x
            ([0.0, 0.0, 1.0], [0.0, 0.0, 1.0], 0.2 * LAM, 0.0), // z/z vertical
            ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.25 * LAM, 0.1 * LAM), // x/z cross
            ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], 0.25 * LAM, 0.1 * LAM), // z/x cross (sign)
            ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 0.15 * LAM, 0.2 * LAM), // bent
            ([FRAC, 0.0, FRAC], [0.0, FRAC, FRAC], 0.2 * LAM, 0.15 * LAM), // tilted
        ];
        for &(src, obs, dx, dy) in cases {
            for &hl in &[0.1, 0.025] {
                let d = 2.0 * hl * LAM;
                let fast = reflected_e_projected_fast(src, obs, dx, dy, d, FREQ, 1.0, 0.0, true);
                let img = eproj_freespace([-src[0], -src[1], src[2]], obs, dx, dy, d);
                let rel = (fast - img).norm() / img.norm();
                assert!(rel < 1e-4, "src={src:?} obs={obs:?} h={hl}λ rel={rel:.2e}");
            }
        }
    }

    /// The fast dyadic must also reduce exactly to the shipped horizontal kernel.
    #[test]
    fn fast_dyadic_reduces_to_horizontal() {
        for &rl in &[0.05, 0.2, 0.4] {
            for &hl in &[0.1, 0.025] {
                let (rho, d) = (rl * LAM, 2.0 * hl * LAM);
                let fast = reflected_e_projected_fast(
                    [1.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0],
                    rho,
                    0.0,
                    d,
                    FREQ,
                    13.0,
                    0.005,
                    false,
                );
                let horiz = reflected_ex_horizontal(rho, d, FREQ, 13.0, 0.005, false);
                let rel = (fast - horiz).norm() / horiz.norm();
                assert!(rel < 1e-6, "ρ={rl}λ h={hl}λ rel={rel:.2e}");
            }
        }
    }

    #[test]
    fn bessel_matches_known_values() {
        // Reference values (Abramowitz & Stegun tables).
        assert!((bessel_j0(0.0) - 1.0).abs() < 1e-7);
        assert!((bessel_j0(1.0) - 0.7651976866).abs() < 1e-6);
        assert!((bessel_j0(5.0) - (-0.1775967713)).abs() < 1e-6);
        assert!((bessel_j1(1.0) - 0.4400505857).abs() < 1e-6);
        assert!((bessel_j1(5.0) - (-0.3275791376)).abs() < 1e-6);
        assert!(bessel_j2(0.0).abs() < 1e-9);
        assert!((bessel_j2(1.0) - 0.1149034849).abs() < 1e-6);
        assert!((bessel_j2(5.0) - 0.0465651163).abs() < 1e-6);
    }

    /// PEC self-check: the reflected-field integral with (R_TE=−1, R_TM=+1) must
    /// reproduce the exact opposite-current image field (x-element of current −1 at
    /// (0,0,−h), observed at (ρ,0,h)). This pins every prefactor/sign and validates
    /// the substitution quadrature. The sin/cosh substitution removes the λ=k0
    /// singularity, so agreement is limited only by the Bessel-approx accuracy.
    #[test]
    fn pec_reflected_field_matches_opposite_current_image() {
        for &hl in &[0.25, 0.1, 0.05, 0.025] {
            let h = hl * LAM;
            for &rl in &[0.05, 0.15, 0.3] {
                let rho = rl * LAM;
                let somm = reflected_ex_horizontal(rho, 2.0 * h, FREQ, 1.0, 0.0, true);
                let image = -ex_freespace(rho, 0.0, 2.0 * h);
                let rel = (somm - image).norm() / image.norm();
                assert!(
                    rel < 1e-4,
                    "h={hl}λ ρ={rl}λ: rel={rel:.2e} somm={somm} image={image}"
                );
            }
        }
    }

    /// The reaction ΔZ correction (ΔZ_Sommerfeld − ΔZ_scalarΓ) must capture the
    /// surface-wave gap: large-positive at 0.025 λ (nec2c GN2−GN0 ΔR ≈ +33, flipping
    /// fnec's ≈−24 toward +9), and negligible at 0.25 λ where the surface wave dies.
    #[test]
    fn ground_correction_captures_surface_wave_gap() {
        let build = |hl: f64| -> Option<Complex64> {
            let l = LAM / 4.0;
            let n = 41usize;
            let k0 = k0();
            let h = hl * LAM;
            let xs: Vec<f64> = (0..n)
                .map(|i| -l + 2.0 * l * i as f64 / (n - 1) as f64)
                .collect();
            let mids: Vec<[f64; 3]> = xs.iter().map(|&x| [x, 0.0, h]).collect();
            let dirs = vec![[1.0, 0.0, 0.0]; n];
            let lens = vec![2.0 * l / (n - 1) as f64; n];
            let curr: Vec<Complex64> = xs
                .iter()
                .map(|&x| Complex64::new((k0 * (l - x.abs())).sin(), 0.0))
                .collect();
            horizontal_ground_z_correction(&mids, &dirs, &lens, &curr, n / 2, FREQ, 13.0, 0.005)
                .expect("a finite correction")
        };
        let low = build(0.025).expect("straight horizontal geometry qualifies");
        let high = build(0.25).expect("straight horizontal geometry qualifies");
        assert!(
            low.re > 15.0,
            "0.025λ correction ΔR must be large-positive (surface-wave gap); got {:.2}",
            low.re
        );
        assert!(
            high.re.abs() < 5.0,
            "0.25λ correction should be negligible; got {:.2}",
            high.re
        );
    }

    /// The general (any straight wire) correction on a 30°-tilted low λ/2 dipole must
    /// recover the surface-wave gap (nec2c GN2−GN0 ΔR ≈ +10.4; Python probe +9.6).
    #[test]
    fn general_correction_tilted_dipole_matches_nec2c_gap() {
        let d_hat = [0.866_025_4_f64, 0.0, 0.5];
        let l = LAM / 4.0;
        let n = 21usize;
        let k = k0();
        let ctr = [0.0, 0.0, 3.0];
        let s: Vec<f64> = (0..n)
            .map(|i| -l + 2.0 * l * i as f64 / (n - 1) as f64)
            .collect();
        let mids: Vec<[f64; 3]> = s
            .iter()
            .map(|&si| {
                [
                    ctr[0] + si * d_hat[0],
                    ctr[1] + si * d_hat[1],
                    ctr[2] + si * d_hat[2],
                ]
            })
            .collect();
        let dirs = vec![d_hat; n];
        let lens = vec![2.0 * l / (n - 1) as f64; n];
        let curr: Vec<Complex64> = s
            .iter()
            .map(|&si| Complex64::new((k * (l - si.abs())).sin(), 0.0))
            .collect();
        let dz = ground_z_correction(&mids, &dirs, &lens, &curr, n / 2, FREQ, 13.0, 0.005)
            .expect("a finite correction")
            .expect("straight tilted wire qualifies");
        assert!(
            (dz.re - 9.6).abs() < 3.0,
            "tilted ΔR should recover the surface-wave gap ~+9.6; got {:.2}",
            dz.re
        );
    }

    /// FND-556: a segment written the other way carries its current the other way, and
    /// that is the same wire. Level, tilted and upright, with any part turned, the first segment
    /// (whose direction is the axis) and the feed among them.
    #[test]
    fn a_segment_written_backwards_does_not_change_the_correction() {
        let n = 21usize;
        for (tilt, height) in [
            (0.0f64, 0.5),
            (3.0, 0.5),
            (60.0, 0.3 * LAM),
            (90.0, 0.3 * LAM),
        ] {
            let (dc, ds) = (tilt.to_radians().cos(), tilt.to_radians().sin());
            let step = 0.5 * LAM / n as f64;
            let at = |i: usize| (i as f64 - 10.0) * step;
            let mids: Vec<[f64; 3]> = (0..n)
                .map(|i| [at(i) * dc, 0.0, height + at(i) * ds])
                .collect();
            let lens = vec![step; n];
            let curr: Vec<Complex64> = (0..n)
                .map(|i| Complex64::new((k0() * at(i)).cos(), -0.02 * i as f64))
                .collect();
            let dz = |turned: std::ops::Range<usize>| {
                let sign = |i: usize| if turned.contains(&i) { -1.0 } else { 1.0 };
                let dirs: Vec<[f64; 3]> =
                    (0..n).map(|i| [sign(i) * dc, 0.0, sign(i) * ds]).collect();
                let i_seg: Vec<Complex64> = (0..n).map(|i| curr[i] * sign(i)).collect();
                ground_z_correction(&mids, &dirs, &lens, &i_seg, 10, FREQ, 13.0, 0.005)
                    .expect("a finite correction")
                    .expect("one straight wire")
            };
            let plain = dz(0..0);
            assert!(plain.norm() > 0.1, "{tilt}°: nothing to compare: {plain}");
            for turned in [0..1, 0..8, 8..13, 13..21, 0..21] {
                let z = dz(turned.clone());
                assert!(
                    (z - plain).norm() < 1e-9 * plain.norm(),
                    "{tilt}°, {turned:?} turned: {z} for {plain}"
                );
            }
        }
    }

    /// Non-horizontal / vertical geometry must be declined (returns None).
    #[test]
    fn ground_correction_declines_vertical_geometry() {
        let mids = vec![[0.0, 0.0, 1.0], [0.0, 0.0, 2.0]];
        let dirs = vec![[0.0, 0.0, 1.0], [0.0, 0.0, 1.0]];
        let lens = vec![1.0, 1.0];
        let curr = vec![Complex64::new(1.0, 0.0), Complex64::new(0.5, 0.0)];
        assert!(
            horizontal_ground_z_correction(&mids, &dirs, &lens, &curr, 0, FREQ, 13.0, 0.005)
                .expect("a finite correction")
                .is_none()
        );
    }

    /// One straight wire `length` long, `n` segments, its centre `height` above the
    /// ground and tilted `tilt_deg` from horizontal in the xz plane, carrying the
    /// standing-wave current of a centre-fed dipole.
    #[allow(clippy::type_complexity)]
    fn tilted_wire(
        length: f64,
        height: f64,
        tilt_deg: f64,
        n: usize,
    ) -> (
        Vec<[f64; 3]>,
        Vec<[f64; 3]>,
        Vec<f64>,
        Vec<Complex64>,
        [f64; 3],
    ) {
        let a = tilt_deg.to_radians();
        let axis = [a.cos(), 0.0, a.sin()];
        let half = length / 2.0;
        let k = k0();
        let s: Vec<f64> = (0..n)
            .map(|i| -half + length * (i as f64 + 0.5) / n as f64)
            .collect();
        let mids = s
            .iter()
            .map(|&si| [si * axis[0], 0.0, height + si * axis[2]])
            .collect();
        let curr = s
            .iter()
            .map(|&si| Complex64::new((k * (half - si.abs())).sin(), 0.0))
            .collect();
        (mids, vec![axis; n], vec![length / n as f64; n], curr, axis)
    }

    /// The correction's own reaction sum with the difference kernel read straight off
    /// the integrals at every pair, no table and no image split: the oracle for the
    /// quadrature (FND-354). Independent of [`reaction_correction`] — it shares only
    /// [`reflected_e_projected_fast`], which `fast_dyadic_pec_matches_image_all_orientations`
    /// and `fast_dyadic_matches_2d_oracle` pin. Memoised by pair geometry, so a
    /// uniform mesh costs one evaluation per distinct separation.
    #[allow(clippy::too_many_arguments)]
    fn direct_correction(
        mids: &[[f64; 3]],
        lens: &[f64],
        curr: &[Complex64],
        axis: [f64; 3],
        feed: usize,
        eps_r: f64,
        sigma: f64,
    ) -> Complex64 {
        let gamma = scalar_gamma(FREQ, eps_r, sigma);
        let mut memo: std::collections::HashMap<(i64, i64, i64), Complex64> = Default::default();
        let q = |v: f64| (v * 1e9).round() as i64;
        let mut acc = Complex64::new(0.0, 0.0);
        for m in 0..mids.len() {
            for k in 0..mids.len() {
                let dx = mids[m][0] - mids[k][0];
                let dy = mids[m][1] - mids[k][1];
                let d = mids[m][2] + mids[k][2];
                let kern = *memo.entry((q(dx), q(dy), q(d))).or_insert_with(|| {
                    reflected_e_projected_fast(axis, axis, dx, dy, d, FREQ, eps_r, sigma, false)
                        - gamma
                            * reflected_e_projected_fast(
                                axis, axis, dx, dy, d, FREQ, eps_r, sigma, true,
                            )
                });
                acc += kern * (curr[m] * lens[m]) * (curr[k] * lens[k]);
            }
        }
        acc / (curr[feed] * curr[feed])
    }

    /// Relative difference of the correction from the direct sum, in `|ΔZ|`.
    fn correction_error(
        length: f64,
        height: f64,
        tilt_deg: f64,
        n: usize,
        eps_r: f64,
        sigma: f64,
    ) -> (f64, Complex64, Complex64) {
        let (mids, dirs, lens, curr, axis) = tilted_wire(length, height, tilt_deg, n);
        let feed = n / 2;
        let got = ground_z_correction(&mids, &dirs, &lens, &curr, feed, FREQ, eps_r, sigma)
            .expect("a finite correction")
            .expect("a straight wire above ground qualifies");
        let want = direct_correction(&mids, &lens, &curr, axis, feed, eps_r, sigma);
        ((got - want).norm() / want.norm(), got, want)
    }

    /// The closed-form image field the correction takes from
    /// [`crate::farfield::hertzian_element_field`] equals the independent free-space
    /// dyadic [`eproj_freespace`] for every orientation pair, so `K − Γ` multiplies
    /// the field `reflected_e_projected_fast(.., pec = true)` returns (FND-354).
    /// `eproj_freespace` stays here, as the oracle: the product has one copy of the
    /// element field, and this is what it is pinned against.
    #[test]
    fn the_corrections_image_field_is_the_free_space_dyadic_of_the_mirrored_element() {
        let unit = Complex64::new(-ETA0 / (4.0 * std::f64::consts::PI), 0.0); // impedance sign
        let cases = [
            ([1.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0.3 * LAM, 0.0, 0.2 * LAM),
            ([0.0, 0.0, 1.0], [0.0, 0.0, 1.0], 0.2 * LAM, 0.0, 0.1 * LAM),
            (
                [1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0],
                0.25 * LAM,
                0.1 * LAM,
                0.2 * LAM,
            ),
            (
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 0.0],
                0.25 * LAM,
                0.1 * LAM,
                0.2 * LAM,
            ),
            (
                [FRAC, 0.0, FRAC],
                [0.0, FRAC, FRAC],
                0.2 * LAM,
                0.15 * LAM,
                0.05 * LAM,
            ),
        ];
        for (src, obs, dx, dy, d) in cases {
            let image_dir = crate::farfield::pec_image_direction(src);
            let e = crate::farfield::hertzian_element_field(image_dir, [dx, dy, d], k0(), unit)
                .expect("away from the element");
            let proj = e[0] * obs[0] + e[1] * obs[1] + e[2] * obs[2];
            let want = eproj_freespace(image_dir, obs, dx, dy, d);
            let rel = (proj - want).norm() / want.norm();
            assert!(rel < 1e-9, "src={src:?} obs={obs:?} rel={rel:.2e}");
        }
    }

    /// FND-354, unit tier: the horizontal correction equals the direct sum of its own
    /// kernel on a wire whose segments are as coarse as the verdict allows. The old
    /// 256-point uniform ρ grid read the peak at `2H` off steps of `L/255`: on the
    /// 15 m wire 0.10 m up, 19.8 % of `|ΔZ|` off on 157 segments and 9.1 % on 315 —
    /// and a different answer on each mesh. Tier: self-consistency against an
    /// independent quadrature, not a validation of the physics (the sea-water row
    /// is a second ground, the `0.20 m` row a control that passed before).
    #[test]
    fn the_horizontal_correction_reads_its_kernel_as_the_direct_sum_does() {
        for &(h, n, eps_r, sigma, label) in &[
            (0.10, 157usize, 13.0, 0.005, "15 m, 0.10 m, 157 segments"),
            (0.10, 315, 13.0, 0.005, "15 m, 0.10 m, 315 segments"),
            (0.10, 315, 81.0, 5.0, "sea water"),
            (0.20, 315, 13.0, 0.005, "control: 0.20 m, passed before"),
        ] {
            let (err, got, want) = correction_error(15.0, h, 0.0, n, eps_r, sigma);
            assert!(
                err < 0.005,
                "{label}: ΔZ {got:.4} against the direct sum {want:.4} ({:.3} % of |ΔZ|)",
                100.0 * err
            );
        }
    }

    /// FND-354, unit tier: the tilted branch had the same defect on a 40 × 40
    /// `(Δs, Σs)` grid. 15 m wire, centre 0.6 m, 3° — inside the verdict's bounds on
    /// 189 segments, deliberately coarse here at 21 (the function does not consult the
    /// verdict): 37.5 % of `|ΔZ|` before, 0.002 % after.
    #[test]
    fn the_tilted_correction_reads_its_kernel_as_the_direct_sum_does() {
        let (err, got, want) = correction_error(15.0, 0.6, 3.0, 21, 13.0, 0.005);
        assert!(
            err < 0.005,
            "ΔZ {got:.4} against the direct sum {want:.4} ({:.3} % of |ΔZ|)",
            100.0 * err
        );
    }

    /// The direct sum on a 30° wire 1.6 m up, where the image's vertical component
    /// matters: this is the detector for that sign (a flipped `z` component of the
    /// mirrored element moves it 118 %), and is green on the old grid (0.22 %).
    #[test]
    fn a_30_degree_wire_agrees_with_the_direct_sum_so_the_images_vertical_sign_is_right() {
        let (err, got, want) = correction_error(5.0, 1.6, 30.0, 21, 13.0, 0.005);
        assert!(
            err < 0.005,
            "ΔZ {got:.4} against the direct sum {want:.4} ({:.3} % of |ΔZ|)",
            100.0 * err
        );
    }

    /// Tilting a horizontal wire by a hundredth of a degree must not move its
    /// correction: the two branches used to read two different grids, 2.5 Ω apart on
    /// the 15 m wire at 0.6 m (FND-354). Needs no oracle.
    #[test]
    fn a_hundredth_of_a_degree_of_tilt_does_not_move_the_correction() {
        let n = 189;
        let (mids, dirs, lens, curr, _) = tilted_wire(15.0, 0.6, 0.0, n);
        let flat =
            horizontal_ground_z_correction(&mids, &dirs, &lens, &curr, n / 2, FREQ, 13.0, 0.005)
                .expect("a finite correction")
                .expect("horizontal");
        let (mids, dirs, lens, curr, _) = tilted_wire(15.0, 0.6, 0.01, n);
        let tilted = ground_z_correction(&mids, &dirs, &lens, &curr, n / 2, FREQ, 13.0, 0.005)
            .expect("a finite correction")
            .expect("tilted");
        assert!(
            (flat - tilted).norm() < 0.05,
            "flat {flat:.4}, 0.01° {tilted:.4}"
        );
    }

    /// Toward a perfect ground the correction vanishes (the scalar-Γ image is then
    /// exact): on a horizontal wire at σ = 1e7 S/m it is 0.005 Ω. An absolute control
    /// on the image split — a `K − Γ` that did not cancel would leave volts here.
    /// [`a_vertical_wire_over_a_near_perfect_ground_needs_no_correction`] is its twin.
    #[test]
    fn a_horizontal_wire_over_a_near_perfect_ground_needs_no_correction() {
        let (_, got, _) = correction_error(5.0, 0.3, 0.0, 21, 13.0, 1.0e7);
        assert!(got.norm() < 0.02, "ΔZ {got:.5}");
    }

    /// The correction of a straight wire `tilt_deg` from horizontal, 5 m long, its
    /// centre 3 m up, 21 segments, over εr 13 and `sigma`.
    fn upright_correction(tilt_deg: f64, sigma: f64) -> Complex64 {
        let n = 21;
        let (mids, dirs, lens, curr, _) = tilted_wire(5.0, 3.0, tilt_deg, n);
        ground_z_correction(&mids, &dirs, &lens, &curr, n / 2, FREQ, 13.0, sigma)
            .expect("a finite correction")
            .expect("a straight wire above ground qualifies")
    }

    /// FND-416: past the range of f64 the correction is refused, not returned as
    /// NaN and not declined. At σ = 1e151 the spectral table's `R_TM` has
    /// overflowed while `K` is still finite (it overflows from σ ≈ 2.2e151), so a
    /// check on `K` alone misses it; at 1e300 both have. Vertical and horizontal
    /// wires take different table extents, so both are pinned; 1e100 is the
    /// finite control. The onset σ is not pinned: it moves with the mesh.
    #[test]
    fn a_correction_beyond_f64_is_refused_on_every_orientation() {
        let n = 21;
        for (tilt, name) in [(90.0, "vertical"), (0.0, "horizontal")] {
            let (mids, dirs, lens, curr, _) = tilted_wire(5.0, 3.0, tilt, n);
            for sigma in [1.0e151, 1.0e300] {
                let got = ground_z_correction(&mids, &dirs, &lens, &curr, n / 2, FREQ, 13.0, sigma);
                let err = got.expect_err(&format!("{name} at σ = {sigma:e}: must be refused"));
                assert!(
                    err.eps_c.is_finite(),
                    "{name}: εc itself is finite: {err:?}"
                );
                assert!(err.to_string().contains("`GN 1`"), "{err}");
            }
            let ok = ground_z_correction(&mids, &dirs, &lens, &curr, n / 2, FREQ, 13.0, 1.0e100)
                .expect("finite at 1e100")
                .expect("a straight wire qualifies");
            assert!(ok.is_finite(), "{name}: {ok}");
        }
        // The horizontal entry point is public too, and refuses the same way.
        let (mids, dirs, lens, curr, _) = tilted_wire(5.0, 3.0, 0.0, n);
        assert!(horizontal_ground_z_correction(
            &mids,
            &dirs,
            &lens,
            &curr,
            n / 2,
            FREQ,
            13.0,
            1.0e151
        )
        .is_err());
    }

    /// FND-366, limit tier: a wire with a vertical part over a near-perfect ground
    /// needs no correction either. The remainder integrals' uniform end samples at
    /// grazing incidence left a floor that did not fall with `σ` — tenths of an ohm
    /// in the vertical–vertical term, about half that at 45° — until both branches
    /// were graded there.
    #[test]
    fn a_vertical_wire_over_a_near_perfect_ground_needs_no_correction() {
        for tilt in [90.0, 45.0] {
            let got = upright_correction(tilt, 1.0e7);
            eprintln!("{tilt}°: ΔZ {got:.5}");
            assert!(got.norm() < 0.02, "{tilt}°: ΔZ {got:.5}");
        }
    }

    /// FND-367: the below-band caveat names only the measurement that reproduces —
    /// the λ/2 dipole against nec2c (R 6–23 % low) — and not the 1.5 λ wire, where
    /// nec2c's `GN 2` is not a reference and the only comparison is fnec's MPIE.
    #[test]
    fn the_below_band_caveat_names_only_the_measurement_that_reproduces() {
        let c = below_measured_band_caveat(0.005);
        assert!(
            c.contains("R 6–23 % low at 0.002–0.01 λ on a λ/2 dipole"),
            "{c}"
        );
        assert!(c.contains("further off on a longer wire"), "{c}");
        assert!(!c.contains("1.5 λ"), "{c}");
        assert!(c.contains("FND-367"), "{c}");
    }

    /// FND-366: the vertical wire's correction falls as `1/√σ`, as the horizontal
    /// one's does — a hundredfold in `σ` is tenfold in `|ΔZ|`. With the floor it
    /// was flat (ratio 1).
    #[test]
    fn the_vertical_correction_falls_as_the_root_of_the_conductivity() {
        let (a, b) = (
            upright_correction(90.0, 1.0e4),
            upright_correction(90.0, 1.0e6),
        );
        let ratio = a.norm() / b.norm();
        eprintln!("|ΔZ(1e4)| / |ΔZ(1e6)| = {ratio:.3} ({a:.5} / {b:.5})");
        assert!(
            (ratio - 10.0).abs() < 1.5,
            "|ΔZ(1e4)| / |ΔZ(1e6)| = {ratio:.3} ({a:.5} / {b:.5})"
        );
    }

    /// A tilted wire whose lower end rests on the ground plane has every midpoint
    /// above it: the table's height range comes from the midpoints, so its
    /// constructor's `d_min > 0` assertion cannot fire on a public function.
    #[test]
    fn a_tilted_wire_resting_on_the_ground_does_not_panic_the_table() {
        let n = 21;
        let (mids, dirs, lens, curr, _) = tilted_wire(5.0, 1.25, 30.0, n);
        let lowest = mids.iter().map(|m| m[2]).fold(f64::INFINITY, f64::min);
        assert!(lowest > 0.0 && lowest < 0.2, "lowest midpoint {lowest}");
        let dz = ground_z_correction(&mids, &dirs, &lens, &curr, n / 2, FREQ, 13.0, 0.005)
            .expect("a finite correction");
        assert!(dz.is_some_and(|z| z.re.is_finite() && z.im.is_finite()));
    }

    /// Lossy ground: the reflected kernel must produce a *positive* real part at the
    /// specular self-point for a very low horizontal dipole — the surface-wave sign
    /// flip that the scalar-Γ (RCM) model gets wrong. This is a coarse smoke gate;
    /// the quantitative ΔZ vs nec2c GN2 is validated in the study.
    #[test]
    fn lossy_ground_kernel_is_finite_and_reasonable() {
        let h = 0.025 * LAM;
        let e = reflected_ex_horizontal(0.05 * LAM, 2.0 * h, FREQ, 13.0, 0.005, false);
        assert!(e.norm().is_finite() && e.norm() > 0.0);
    }
}

#[cfg(test)]
mod permittivity_tests {
    use super::{complex_permittivity, conductivity_s_per_m};

    /// FND-194: a negative σ is NEC's ε'' form — `|SIG|` is the imaginary part of
    /// the relative permittivity, at every frequency — not a lossless ground.
    #[test]
    fn a_negative_sigma_is_the_imaginary_permittivity_itself() {
        for f in [3.5e6, 14.2e6, 144e6] {
            let e = complex_permittivity(f, 13.0, -5.0);
            assert_eq!((e.re, e.im), (13.0, -5.0), "at {f} Hz");
        }
        // The positive form at 14.2 MHz: 0.005 S/m is ε'' = σ/(ωε₀) ≈ 6.33.
        let e = complex_permittivity(14.2e6, 13.0, 0.005);
        assert!((e.im + 6.329).abs() < 1e-3, "{e}");
    }

    /// FND-303: the conductivity a negative σ stands for, as nec2c prints it
    /// (3.950E-03 S/m for `GN 0 0 0 0 13 -5` at 14.2 MHz), and the positive form
    /// unchanged. Round-trips with `complex_permittivity`'s ε''.
    #[test]
    fn a_negative_sigma_prints_as_the_conductivity_it_stands_for() {
        let s = conductivity_s_per_m(14.2e6, -5.0);
        assert!((s - 3.950e-3).abs() < 5e-7, "{s}");
        assert_eq!(conductivity_s_per_m(14.2e6, 0.005), 0.005);
        let back = complex_permittivity(14.2e6, 13.0, s);
        assert!((back.im + 5.0).abs() < 1e-12, "{back}");
    }
}

/// FND-239: the finite ground's reflected field as `K ×` the perfect image plus a
/// tabulated remainder.
#[cfg(test)]
mod remainder_tests {
    use super::*;

    const FREQ: f64 = 14.2e6;
    const GROUNDS: [(f64, f64); 2] = [(13.0, 0.005), (81.0, 5.0)];
    /// The split's tolerance over σ = 1e7 (FND-366).
    const SPLIT_TOL_METAL: f64 = 5e-4;
    const DIRS: [[f64; 3]; 4] = [
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.6, 0.0, 0.8],
        [0.0, 1.0, 0.0],
    ];

    /// The split is an identity: the full reflected kernel equals `K ×` the perfect
    /// ground's plus the remainder, for every orientation pair — vertical against
    /// horizontal included, where the `J1` cross terms carry the sign — at offsets
    /// where the full kernel's own quadrature converges (`ρ/d ≤ 10`).
    #[test]
    fn the_full_kernel_is_k_times_the_image_plus_the_remainder() {
        let mut worst = [0.0f64; 2];
        for (g, (eps_r, sigma)) in GROUNDS.into_iter().enumerate() {
            let k = ground_image_factor(FREQ, eps_r, sigma);
            for (dx, dy, d) in [
                (0.0, 0.0, 0.1),
                (0.05, 0.03, 0.1),
                (0.3, 0.0, 0.1),
                (1.0, 0.5, 0.2),
                (0.2, 0.0, 1.0),
                (3.0, 1.0, 0.5),
            ] {
                for s in DIRS {
                    for o in DIRS {
                        let full =
                            reflected_e_projected_fast(s, o, dx, dy, d, FREQ, eps_r, sigma, false);
                        let pec =
                            reflected_e_projected_fast(s, o, dx, dy, d, FREQ, eps_r, sigma, true);
                        let rem = reflected_remainder_direct(s, o, dx, dy, d, FREQ, eps_r, sigma);
                        worst[g] = worst[g].max((full - k * pec - rem).norm());
                        // Measured (2026-12-06, graded ends): ≤ 7.2e-5 (εr 13)
                        // and ≤ 1.4e-5 (sea water) absolute, against |remainder|
                        // ≥ 0.1 at these points; sea water read 1.5e-3 before
                        // FND-366, the ungraded ends'.
                        assert!(
                            (full - k * pec - rem).norm() < 5e-3,
                            "εr {eps_r} σ {sigma} {s:?}→{o:?} at ({dx}, {dy}, {d}): \
                             full {full}, K·image {}, remainder {rem}",
                            k * pec
                        );
                    }
                }
            }
        }
        eprintln!(
            "worst split residual: εr 13 {:.2e}, sea water {:.2e}",
            worst[0], worst[1]
        );
    }

    /// FND-366: the same identity over a near-perfect ground, where `R_TM` turns
    /// over within `1/√abs(εc) ≈ 1e-4` of grazing incidence — narrower than either
    /// quadrature's uniform step. Both grade that end through one helper; the oracle
    /// left uniform there reads the vertical–vertical term off by its end samples.
    #[test]
    fn the_full_kernel_splits_over_a_near_perfect_ground_too() {
        let (eps_r, sigma) = (13.0, 1.0e7);
        let k = ground_image_factor(FREQ, eps_r, sigma);
        let mut worst = 0.0f64;
        for (dx, dy, d) in [(0.0, 0.0, 0.1), (0.3, 0.0, 0.1), (1.0, 0.5, 0.2)] {
            for s in DIRS {
                for o in DIRS {
                    let full =
                        reflected_e_projected_fast(s, o, dx, dy, d, FREQ, eps_r, sigma, false);
                    let pec = reflected_e_projected_fast(s, o, dx, dy, d, FREQ, eps_r, sigma, true);
                    let rem = reflected_remainder_direct(s, o, dx, dy, d, FREQ, eps_r, sigma);
                    worst = worst.max((full - k * pec - rem).norm());
                    assert!(
                        (full - k * pec - rem).norm() < SPLIT_TOL_METAL,
                        "{s:?}→{o:?} at ({dx}, {dy}, {d}): full − K·image {}, remainder {rem}",
                        full - k * pec
                    );
                }
            }
        }
        eprintln!("worst split residual over σ = 1e7: {worst:.3e}");
    }

    /// FND-366, independent-quadrature tier: `remainder_integrals(ρ, d)[5]`, the
    /// vertical–vertical integral, against scipy's adaptive quadrature of the same
    /// formula (`studies/sommerfeld-ground/remainder_oracle.py`, which regenerates
    /// these constants), at 29.9 MHz over εr 13: from soil through the transition
    /// to a near-perfect ground. Tolerance 1e-4 of the largest of the six as they are
    /// integrated, before the closed-form tail `j·c∞·∫e^{−λd}J_n` is added back (at
    /// ρ = 0 over a near-perfect ground the sum is tiny, the parts are not).
    /// Validates the integration of the formula, not the formula.
    #[test]
    fn the_vertical_remainder_integral_matches_an_independent_quadrature() {
        let f = 29.9e6;
        let k0 = 2.0 * std::f64::consts::PI * f / C0;
        for (sigma, rho, d, want) in [
            (1e7, 0.0, 1.457, Complex64::new(2.621804e-5, 3.845245e-6)),
            (
                1e7,
                2.4536,
                2.5206,
                Complex64::new(-8.678293e-7, -5.751032e-6),
            ),
            (1e3, 0.0, 3.5836, Complex64::new(1.831595e-4, -5.006800e-4)),
            (
                1e2,
                2.4536,
                2.5206,
                Complex64::new(-2.802539e-4, -1.811174e-3),
            ),
            (5.0, 0.0, 1.457, Complex64::new(3.571008e-2, 5.235802e-3)),
            (0.005, 0.0, 1.457, Complex64::new(2.763244e-1, -5.773626e-2)),
        ] {
            let eps_c = complex_permittivity(f, 13.0, sigma);
            let six = remainder_integrals(rho, d, k0, eps_c);
            let scale = before_add_back(&six, rho, d, eps_c)
                .iter()
                .map(|v| v.norm())
                .fold(0.0, f64::max);
            let err = (six[5] - want).norm();
            eprintln!(
                "σ {sigma} ρ {rho} d {d}: off {:.2e} of the largest",
                err / scale
            );
            assert!(
                err < 1e-4 * scale,
                "σ {sigma} ρ {rho} d {d}: six[5] {:.6e} against {want:.6e}, off {err:.3e} \
                 ({:.2e} of the largest, {scale:.3e})",
                six[5],
                err / scale
            );
        }
    }

    /// The six as [`remainder_integrals`] holds them before it adds the closed-form
    /// tail `j·c∞·∫e^{−λd}J_n` back: what the independent quadrature integrates.
    fn before_add_back(six: &[Complex64; 6], rho: f64, d: f64, eps_c: Complex64) -> [Complex64; 6] {
        let kk = (eps_c - 1.0) / (eps_c + 1.0);
        let ke = kk * eps_c / (eps_c + 1.0);
        let j = Complex64::new(0.0, 1.0);
        let c_inf = [kk, kk, -ke, -ke, -j * ke, ke];
        let r = rho.hypot(d);
        let laplace = [
            1.0 / r,
            rho / (r * (r + d)),
            rho * rho / (r * (r + d) * (r + d)),
        ];
        std::array::from_fn(|i| six[i] - j * c_inf[i] * laplace[SIX_ORDER[i]])
    }

    /// FND-367, independent-quadrature tier: all six remainder integrals at ρ of one
    /// and one and a half wavelengths, where nec2c's `GN 2` stops being a reference,
    /// against scipy (`studies/sommerfeld-ground/remainder_oracle.py`,
    /// `six_pre_add_back`, on panels of under 1.5 rad of `λρ`): 29.9 MHz, εr 13 /
    /// 0.005, `d` 0.31 and 1.2 m. Tolerance 1e-4 of the largest of the six. Nothing
    /// in the kernel changes at one wavelength; this pins that, the `J0`/`J1`/`J2`
    /// orders of the horizontal integrals included. Validates the integration of
    /// the formula, not the formula.
    #[test]
    fn the_remainder_integrals_match_an_independent_quadrature_beyond_a_wavelength() {
        let f = 29.9e6;
        let k0 = 2.0 * std::f64::consts::PI * f / C0;
        let eps_c = complex_permittivity(f, 13.0, 0.005);
        let c = Complex64::new;
        let cases: [(f64, f64, [Complex64; 6]); 4] = [
            (
                10.0265,
                0.31,
                [
                    c(2.869558e-3, -9.791354e-2),
                    c(4.220427e-3, -6.892235e-2),
                    c(3.780016e-3, 8.650919e-2),
                    c(-6.999873e-3, 7.047957e-2),
                    c(-5.035366e-2, -1.494093e-2),
                    c(5.216446e-2, -1.682443e-1),
                ],
            ),
            (
                10.0265,
                1.2,
                [
                    c(2.340904e-3, -9.249127e-2),
                    c(1.586569e-3, -6.514989e-2),
                    c(3.019235e-3, 8.163907e-2),
                    c(-3.391564e-3, 6.672175e-2),
                    c(-4.349739e-2, -1.242720e-2),
                    c(3.706153e-2, -1.571904e-1),
                ],
            ),
            (
                15.0398,
                0.31,
                [
                    c(-4.957118e-3, -4.922848e-2),
                    c(3.496955e-3, -6.454116e-2),
                    c(1.719354e-3, 4.976418e-2),
                    c(1.631690e-4, 5.547609e-2),
                    c(-6.750671e-2, 1.417586e-2),
                    c(-4.048069e-2, 1.669640e-2),
                ],
            ),
            (
                15.0398,
                1.2,
                [
                    c(-4.735789e-3, -5.118914e-2),
                    c(2.964027e-3, -5.808241e-2),
                    c(2.225652e-3, 5.141479e-2),
                    c(-4.984083e-5, 4.992641e-2),
                    c(-6.493004e-2, 1.239236e-2),
                    c(-3.195351e-2, 1.047858e-2),
                ],
            ),
        ];
        for (rho, d, want) in cases {
            let got = before_add_back(&remainder_integrals(rho, d, k0, eps_c), rho, d, eps_c);
            let scale = want.iter().map(|v| v.norm()).fold(0.0, f64::max);
            for i in 0..6 {
                let err = (got[i] - want[i]).norm();
                eprintln!(
                    "ρ {rho} d {d} six[{i}]: off {:.2e} of the largest",
                    err / scale
                );
                assert!(
                    err < 1e-4 * scale,
                    "ρ {rho} d {d} six[{i}]: {:.6e} against {:.6e} ({:.2e} of the largest)",
                    got[i],
                    want[i],
                    err / scale
                );
            }
        }
    }

    /// FND-562: the electric six far out, against the same independent quadrature as the
    /// magnetic ones below. A near field there is what a few per cent of the direct wave
    /// leaves of it, so each is held to a part of its own largest.
    #[test]
    fn the_electric_remainder_integrals_hold_far_out() {
        let f = 29.9e6;
        let k0 = 2.0 * std::f64::consts::PI * f / C0;
        let c = Complex64::new;
        #[rustfmt::skip]
        let cases: [(f64, f64, [Complex64; 6]); 4] = [
            (10.0265, 0.31, [c(5.7924641e-03, -1.1839068e-02), c(6.9680934e-03, 1.1991630e-02), c(-2.0518575e-04, 6.3548124e-03), c(-1.0746147e-02, -4.8692450e-03), c(2.7360798e-02, -1.8804823e-02), c(5.6149657e-02, -8.8089958e-02)]),
            (100.0, 2.5, [c(4.7774348e-04, -1.1618249e-03), c(-4.3737880e-04, 1.0838095e-03), c(1.5328377e-04, 1.0852811e-04), c(-1.6003496e-04, -1.0487148e-05), c(8.1309126e-04, -6.7741968e-04), c(5.0372809e-03, -1.5589644e-02)]),
            (500.0, 2.5, [c(2.3651706e-04, -1.3766403e-04), c(-2.3550760e-04, 1.3544591e-04), c(6.5642040e-06, 9.1507395e-06), c(-6.7533549e-06, -5.3812755e-06), c(4.7409622e-05, -1.7285775e-05), c(2.7737621e-03, -2.4013434e-03)]),
            (500.0, 60.5, [c(-1.3466085e-04, -6.0001947e-05), c(1.3871202e-04, 5.8457506e-05), c(-3.4367345e-05, -7.4476470e-06), c(3.0748515e-05, 7.9048795e-06), c(2.0471017e-05, -2.9376643e-04), c(-2.4001112e-03, -3.6876792e-04)]),
        ];
        for (rho, d, want) in cases {
            let got = remainder_integrals(rho, d, k0, complex_permittivity(f, 13.0, 0.005));
            let scale = want.iter().map(|v| v.norm()).fold(0.0, f64::max);
            for i in 0..6 {
                let off = (got[i] - want[i]).norm() / scale;
                eprintln!("E ρ {rho} d {d} six[{i}]: {off:.1e} of the largest");
                assert!(off < 2e-5, "ρ {rho} d {d} six[{i}]: {off:.1e}");
            }
        }
    }

    /// FND-562: the magnetic six against an independent quadrature (scipy's Bessel functions,
    /// Gauss panels in `√` of the distance from grazing incidence, no asymptote taken out;
    /// it moves by under 1e-11 on twice the panels), 29.9 MHz, from beside the image to
    /// 500 m, over soil and sea water.
    #[test]
    fn the_magnetic_remainder_integrals_match_an_independent_quadrature() {
        let f = 29.9e6;
        let k0 = 2.0 * std::f64::consts::PI * f / C0;
        let c = Complex64::new;
        #[rustfmt::skip]
        let cases: [(f64, f64, f64, f64, [Complex64; 6]); 8] = [
            (5.0, 0.004, 13.0, 0.005, [c(7.5064438e-03, 1.5323640e-02), c(2.3379339e-02, 2.6533848e-03), c(-5.1137750e-03, -2.9243993e-02), c(1.8422472e-02, 7.1882960e-02), c(-9.8955195e-02, -6.2832073e-02), c(-1.3617035e-01, -9.8441131e-02)]),
            (30.0, 0.03, 13.0, 0.005, [c(-1.0001103e-03, -1.3007888e-04), c(2.0556529e-03, 3.7352506e-05), c(4.5049108e-03, 1.2474667e-03), c(-4.6030138e-03, -5.3862826e-03), c(4.1410288e-03, 4.9059806e-03), c(4.4933569e-02, 2.0193091e-02)]),
            (0.4, 0.3, 13.0, 0.005, [c(3.2610726e+00, -1.7629565e+00), c(3.8444109e+00, -2.7621416e-01), c(8.6608444e-01, 4.9797325e+00), c(1.2614831e-01, -5.1925286e-01), c(6.6623440e-02, -2.0808864e-02), c(1.4284463e-01, 1.5808797e-01)]),
            (5.0, 0.05, 13.0, 0.005, [c(9.6601689e-03, 1.3080580e-02), c(2.1460230e-02, 4.1071107e-03), c(-6.6505421e-03, -2.7238700e-02), c(1.8106699e-02, 7.1614313e-02), c(-9.8527895e-02, -6.1730673e-02), c(-1.3499934e-01, -9.6377454e-02)]),
            (10.0265, 0.31, 13.0, 0.005, [c(-9.7584184e-03, -1.1650821e-03), c(1.9507646e-02, -3.1437273e-03), c(1.3912213e-02, 4.8268828e-03), c(-1.2435851e-02, -2.8565819e-02), c(1.2132841e-02, 2.6598832e-02), c(8.9359215e-02, 4.9817438e-02)]),
            (15.0398, 1.2, 13.0, 0.005, [c(3.6464115e-03, 5.1811901e-04), c(-7.3644103e-04, -2.4814768e-03), c(-6.4725541e-03, -2.4431570e-03), c(7.5000542e-03, 1.6358947e-02), c(-1.4025239e-02, -1.2187264e-02), c(-6.4447286e-02, -2.6282211e-02)]),
            (500.0, 2.5, 13.0, 0.005, [c(-9.3614464e-07, -3.6275089e-06), c(1.0899609e-06, -1.0614738e-07), c(1.3840409e-04, 2.3608826e-04), c(-1.6978567e-05, -4.7498767e-05), c(1.7151329e-05, 5.1119140e-05), c(2.4012143e-03, 2.7732415e-03)]),
            (5.0, 0.31, 80.0, 4.0, [c(2.4081412e-03, 1.1759602e-03), c(7.8152263e-04, 2.6369118e-03), c(5.6184047e-04, -3.1560333e-04), c(-5.3997739e-03, 6.0567013e-03), c(-2.7712492e-03, -1.2107492e-02), c(-3.4220724e-03, -1.6557220e-02)]),
        ];
        for (rho, d, eps_r, sigma, want) in cases {
            let got = remainder_h_integrals(rho, d, k0, complex_permittivity(f, eps_r, sigma));
            let scale = want.iter().map(|v| v.norm()).fold(0.0, f64::max);
            for i in 0..6 {
                let off = (got[i] - want[i]).norm() / scale;
                eprintln!(
                    "ρ {rho} d {d} σ {sigma} six[{i}]: {off:.1e} of the largest, {:.4e} {:.4e}",
                    got[i], want[i]
                );
                // Most over sea water: 7.7e-5.
                assert!(off < 1e-4, "ρ {rho} d {d} σ {sigma} six[{i}]: {off:.1e}");
            }
        }
    }

    /// FND-366: an absurd `σ` — `abs(εc)` 6e31, 6e301, and overflowed to infinity —
    /// grades the grazing end in a bounded number of nodes: the offset is clamped
    /// finite and positive, and the table builds.
    #[test]
    fn an_absurd_conductivity_grades_the_grazing_end_in_bounded_samples() {
        let len = std::f64::consts::FRAC_PI_2;
        let n = 1000;
        for sigma in [1e30, 1e300, f64::MAX] {
            let eps_c = complex_permittivity(FREQ, 13.0, sigma);
            let x0 = grazing_offset(eps_c);
            assert!(x0.is_finite() && x0 > 0.0, "σ {sigma}: X0 {x0}");
            let nodes = grazing_nodes(len, len / n as f64, x0).len();
            assert!(nodes < n + 1500, "σ {sigma}: {nodes} nodes for {n} steps");
        }
        let table = ReflectedRemainder::new(FREQ, 13.0, 1e30, 0.2, 6.0, 0.0);
        let v = table.kernel([0.0, 0.0, 1.0], [0.0, 0.0, 1.0], 0.0, 0.0, 1.0);
        assert!(v.re.is_finite() && v.im.is_finite(), "{v}");
    }

    /// The table reproduces the direct remainder to 2e-3 of the reflected field at
    /// that point: at fixed-seed random points over the whole admissible
    /// range — down to the 21 µm a wire may sit above the ground, offsets to
    /// `ρ/d ≈ 4·10⁵` — at offsets between the first two `ρ` nodes (the padding
    /// below `ρ = 0`), and on the collapsed tables of a horizontal wire (one `d`)
    /// and a vertical one (`ρ = 0`).
    #[test]
    fn the_remainder_table_reproduces_the_direct_integral() {
        let mut seed = 0x2391_u64;
        let mut rnd = || {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let check = |table: &ReflectedRemainder, rho: f64, phi: f64, d: f64, eps_r, sigma| {
            let (dx, dy) = (rho * phi.cos(), rho * phi.sin());
            let mut err = 0.0_f64;
            let mut mag = 0.0_f64;
            for s in DIRS {
                for o in DIRS {
                    let direct = reflected_remainder_direct(s, o, dx, dy, d, FREQ, eps_r, sigma);
                    err = err.max((table.kernel(s, o, dx, dy, d) - direct).norm());
                    mag = mag.max(direct.norm());
                }
            }
            // The scale is the reflected field's: the remainder, or `K ×` the
            // image's dipole field where that is larger — over sea water the
            // remainder far out is ~1 % of it. Measured worst: 1.1e-3, sea water
            // at d = 57 µm, ρ = 12 m (2.7 % of the remainder alone there); the
            // impedance it moves is gated in `apps/nec-cli/tests/mpie_ground_image.rs`.
            let k0 = 2.0 * std::f64::consts::PI * FREQ / C0;
            let r = (rho * rho + d * d).sqrt();
            let image = ground_image_factor(FREQ, eps_r, sigma).norm() * ETA0 * k0
                / (4.0 * std::f64::consts::PI)
                * (1.0 / r + 1.0 / (k0 * r * r) + 1.0 / (k0 * k0 * r * r * r));
            assert!(
                err < 2e-3 * mag.max(image),
                "εr {eps_r} σ {sigma} ρ {rho} d {d}: table off by {err:.3e} \
                 (remainder {mag:.3e}, image field {image:.3e})"
            );
        };
        for (eps_r, sigma) in GROUNDS {
            let (d_min, d_max, rho_max) = (4.2e-5, 2.0, 15.0);
            let table = ReflectedRemainder::new(FREQ, eps_r, sigma, d_min, d_max, rho_max);
            for i in 0..40 {
                let d = d_min * (d_max / d_min).powf(rnd());
                let rho = if i % 2 == 0 {
                    rho_max * rnd()
                } else {
                    d * (rho_max / d).powf(rnd())
                };
                check(&table, rho, 6.3 * rnd(), d, eps_r, sigma);
            }
            check(&table, 0.05 * 0.3 * d_min, 0.7, d_min, eps_r, sigma);
            check(&table, 0.0, 0.0, 0.3, eps_r, sigma);
            let horizontal = ReflectedRemainder::new(FREQ, eps_r, sigma, 0.2, 0.2, 10.0);
            for rho in [0.0, 0.01, 0.3, 2.0, 9.9] {
                check(&horizontal, rho, 0.4, 0.2, eps_r, sigma);
            }
            let vertical = ReflectedRemainder::new(FREQ, eps_r, sigma, 0.004, 21.0, 0.0);
            for d in [0.004, 0.05, 1.3, 20.0] {
                check(&vertical, 0.0, 0.0, d, eps_r, sigma);
            }
        }
    }
}

#[cfg(test)]
mod price_correction_tests {
    use super::{guard_correction, PricedCorrection};
    use num_complex::Complex64;

    fn c(re: f64, im: f64) -> Complex64 {
        Complex64::new(re, im)
    }

    /// Currents whose feed (index 1) carries a quarter of the peak.
    fn currents() -> Vec<Complex64> {
        vec![c(0.5, 0.0), c(0.0, 0.25), c(1.0, 0.0)]
    }

    #[test]
    fn a_correction_that_makes_a_passive_impedance_non_passive_is_declined() {
        let got = guard_correction(c(-150.0, 20.0), c(100.0, -30.0), &currents(), 1, false);
        assert_eq!(
            got,
            PricedCorrection::DeclineNonPhysical {
                z_corrected: c(-50.0, -10.0),
                feed_ratio: 0.25
            }
        );
    }

    /// FND-415: the change against the impedance, over the feed ratio SQUARED: a
    /// tenth at the current maximum is trusted, the same tenth at a quarter of it
    /// is not.
    #[test]
    fn the_strain_grows_with_the_change_and_with_the_square_of_a_small_feed_current() {
        use super::{first_order_strain, FIRST_ORDER_STRAIN_LIMIT};
        let (dz, z) = (c(6.0, 8.0), c(60.0, -80.0));
        assert!((first_order_strain(dz, z, 1.0) - 0.1).abs() < 1e-15);
        assert!((first_order_strain(dz, z, 0.25) - 1.6).abs() < 1e-14);
        assert!(first_order_strain(dz, z, 1.0) < FIRST_ORDER_STRAIN_LIMIT);
        assert!(first_order_strain(dz, z, 0.25) > FIRST_ORDER_STRAIN_LIMIT);
        // A feed carrying no share of the current is never trusted.
        assert!(first_order_strain(dz, z, 0.0) > FIRST_ORDER_STRAIN_LIMIT);
    }

    /// FND-415: a short wire fed at its current maximum in its middle keeps its
    /// correction however large; each condition of the exemption is needed.
    #[test]
    fn only_a_short_wire_fed_at_its_current_maximum_is_exempt() {
        use super::{correction_is_uncertain, FeedPlace};
        let (dz, z) = (c(60.0, 80.0), c(60.0, -80.0));
        let dipole = FeedPlace {
            wavelengths: 0.5,
            from_end: 0.5,
            clearance_radii: 200.0,
        };
        assert!(!correction_is_uncertain(dz, z, 1.0, dipole));
        assert!(correction_is_uncertain(dz, z, 0.9, dipole));
        let long = FeedPlace {
            wavelengths: 1.5,
            ..dipole
        };
        for place in [
            long,
            FeedPlace {
                from_end: 0.3,
                ..dipole
            },
            FeedPlace {
                clearance_radii: 20.0,
                ..dipole
            },
        ] {
            assert!(correction_is_uncertain(dz, z, 1.0, place), "{place:?}");
        }
        let small = dz * 0.1;
        assert!(!correction_is_uncertain(small, z, 1.0, long));
        assert!(correction_is_uncertain(small, z, 0.3, dipole));
    }

    /// The feed's place on a wire of two cards of unequal length and radius, the
    /// second written towards the first: the whole wire counts, not one card.
    #[test]
    fn the_feed_place_is_measured_on_the_whole_wire() {
        use super::FeedPlace;
        let deck = "GW 1 4 0 0 2 4 0 2 0.01\nGW 2 6 10 0 2 4 0 2 0.02\nGE 0\nEN\n";
        let segs = crate::build_geometry(&nec_parser::parse(deck).unwrap().deck).unwrap();
        // The second segment of each card: x = 1.5 and 8.5 on a wire from 0 to 10.
        for tag in [1, 2] {
            let feed = segs
                .iter()
                .position(|s| (s.tag, s.tag_index) == (tag, 2))
                .unwrap();
            let p = FeedPlace::of(&segs, feed, crate::constants::C0 / 20.0);
            assert!((p.wavelengths - 0.5).abs() < 1e-12, "{p:?}");
            assert!((p.from_end - 0.15).abs() < 1e-12, "{p:?}");
            assert!((p.clearance_radii - 100.0).abs() < 1e-9, "{p:?}");
        }
    }

    #[test]
    fn a_zero_corrected_resistance_is_declined_and_a_positive_one_applied() {
        let z = c(100.0, 0.0);
        assert!(matches!(
            guard_correction(c(-100.0, 5.0), z, &currents(), 1, false),
            PricedCorrection::DeclineNonPhysical { .. }
        ));
        let dz = c(-100.0 + 1e-9, 5.0);
        assert_eq!(
            guard_correction(dz, z, &currents(), 1, false),
            PricedCorrection::Apply {
                dz,
                feed_ratio: 0.25
            }
        );
    }

    #[test]
    fn a_run_with_a_negative_load_keeps_the_correction() {
        let dz = c(-150.0, 0.0);
        assert_eq!(
            guard_correction(dz, c(100.0, 0.0), &currents(), 1, true),
            PricedCorrection::Apply {
                dz,
                feed_ratio: 0.25
            }
        );
    }

    #[test]
    fn an_impedance_already_non_passive_is_not_the_guards_to_decline() {
        let dz = c(-10.0, 0.0);
        for z_rcm in [c(-5.0, 1.0), c(0.0, 1.0)] {
            assert_eq!(
                guard_correction(dz, z_rcm, &currents(), 1, false),
                PricedCorrection::Apply {
                    dz,
                    feed_ratio: 0.25
                },
                "{z_rcm}"
            );
        }
    }
}
