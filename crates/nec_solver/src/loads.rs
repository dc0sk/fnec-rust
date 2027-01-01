// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Load builder: converts LD cards into per-segment complex impedance loads.
//!
//! Load types implemented:
//!
//! | I1 | Description               | Z formula                                          |
//! |----|---------------------------|----------------------------------------------------|
//! |  0 | Series RLC (lumped)       | R + j(ωL − 1/(ωC))  (C=0 ⇒ no capacitor term)     |
//! |  1 | Parallel RLC (lumped)     | 1 / (1/R + 1/(jωL) + jωC)                         |
//! |  2 | Series RLC per metre      | type 0 with R·Δ, L·Δ, C·Δ  (Δ = segment length)  |
//! |  3 | Parallel RLC per metre    | type 1 with R·Δ, L·Δ, C·Δ                         |
//! |  4 | Series impedance Z=R+jX   | R + jX  (flat, frequency-independent)              |
//! |  5 | Wire conductivity (dist.) | Exact round-wire skin-effect Zᵢ (DC↔surface Z)   |
//!
//! Other load types are stored in `LdCard` but emit a warning via the returned
//! `Vec<LoadWarning>` and are otherwise ignored.

use num_complex::Complex64;

use nec_model::card::{Card, LdCard};
use nec_model::deck::NecDeck;

use crate::constants::MU0;
use crate::geometry::{deck_segment_in_range, Segment};

const TWO_PI: f64 = 2.0 * std::f64::consts::PI;

/// Ratio `I0(z)/I1(z)` of modified Bessel functions for complex `z`, used by the
/// round-wire internal-impedance formula. Power series for `|z| ≤ 15`, and the
/// large-argument asymptotic expansion beyond it (where the series would
/// overflow). `I0/I1 → 2/z` as `z → 0` and `→ 1` as `|z| → ∞`.
fn i0_over_i1(z: Complex64) -> Complex64 {
    if z.norm() > 15.0 {
        let inv = Complex64::new(1.0, 0.0) / z;
        // I0/I1 ~ 1 + 1/(2z) + 3/(8z²) + …
        Complex64::new(1.0, 0.0) + inv * 0.5 + inv * inv * 0.375
    } else {
        let half = z * 0.5;
        let half_sq = half * half;
        let mut i0 = Complex64::new(1.0, 0.0);
        let mut term0 = Complex64::new(1.0, 0.0);
        let mut i1 = half;
        let mut term1 = half;
        for k in 1..300 {
            let kf = f64::from(k);
            term0 *= half_sq / (kf * kf);
            i0 += term0;
            term1 *= half_sq / (kf * (kf + 1.0));
            i1 += term1;
            if term0.norm() <= 1e-17 * i0.norm() && term1.norm() <= 1e-17 * i1.norm() {
                break;
            }
        }
        i0 / i1
    }
}

/// Internal (skin-effect) series impedance of a solid round wire of radius `a`
/// (m), conductivity `sigma` (S/m) and length `dl` (m) at angular frequency
/// `omega` (rad/s):
///
/// ```text
///   Z = dl · (γ / (2π a σ)) · I0(γa)/I1(γa),   γ = (1+j)/δ,   δ = √(2/(ω μ0 σ))
/// ```
///
/// This is the exact result for a homogeneous round conductor. It reduces to the
/// DC resistance `dl/(σ π a²)` as `ω → 0` and to the surface impedance
/// `dl·(1+j)/(2π a σ δ)` once the skin depth `δ` falls below the radius.
///
/// Reference limit (FND-347): this is NEC-2D's load (it matches the exact form to
/// four figures), and nec2c's only where `δ ≪ a` — nec2c uses the surface form at
/// every σ, which at σ = 100 S/m, 1 mm, 29.9 MHz (δ/a = 9.2) is 41.19 + j41.18 Ω
/// on a 0.238 m segment against this function's 757.88 + j2.24 and a DC
/// resistance of 757.88 Ω. The surface form is 18 times below the DC bound there,
/// so this is right and nec2c is not the reference; do not move it toward nec2c.
/// At `ω ≤ 0` the DC resistance is returned.
fn wire_internal_impedance(sigma: f64, a: f64, dl: f64, omega: f64) -> Complex64 {
    if omega <= 0.0 {
        return Complex64::new(dl / (sigma * std::f64::consts::PI * a * a), 0.0);
    }
    let delta = (2.0 / (omega * MU0 * sigma)).sqrt();
    let gamma = Complex64::new(1.0 / delta, 1.0 / delta); // (1+j)/δ
    gamma / (TWO_PI * a * sigma) * i0_over_i1(gamma * a) * dl
}

/// A non-fatal warning produced by load processing.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadWarning {
    /// Human-readable description of the issue.
    pub message: String,
}

impl std::fmt::Display for LoadWarning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

/// Why an `LD` card cannot be applied, if it cannot (FND-161).
///
/// A load fnec cannot represent is refused rather than skipped: skipping it
/// solves the antenna without the load and reports that answer as the deck's,
/// which is the reasoning FND-123 applied to `TL`/`NT`. Frequency-independent, so
/// [`crate::validate::pre_solve_error`] checks it once for every frontend.
pub fn ld_card_problem(ld: &LdCard, segs: &[Segment]) -> Option<String> {
    let name = format!(
        "LD {} {} {} {}",
        ld.load_type, ld.tag, ld.seg_first, ld.seg_last
    );
    if ld.load_type < 0 {
        // NEC-2's `LD -1` clears the loads of an earlier run in a multi-run deck
        // (nec2c honours it only as the first LD card after a non-LD card); fnec
        // runs one job, where it changes nothing, and after another LD it is not a
        // load type at all — nec2c loaded a dipole carrying `LD 4 1 11 11 100 0`
        // then `LD -1 0 0 0` to 1039.4 − j374.95 Ω (FND-292). Accepting it as a
        // no-op would depend on its position; refusing is one rule.
        return Some(format!(
            "{name}: LD {t} clears the loads of an earlier run in a multi-run NEC deck; fnec \
             runs one, where as the first LD card it changes nothing and after another LD it \
             is not a load type (nec2c loaded the dipole to 1039.4 − j374.95 Ω on such a \
             deck). Remove the card",
            t = ld.load_type
        ));
    }
    if ld.load_type > 5 {
        return Some(format!(
            "{name}: load type {} is not supported (fnec models LD types 0-5)",
            ld.load_type
        ));
    }
    if ld.load_type == 5 && (ld.f1 <= 0.0 || ld.f1.is_nan()) {
        return Some(format!(
            "{name}: a distributed-conductivity load needs σ > 0, got {}",
            ld.f1
        ));
    }
    if let Some(problem) = range_problem(ld.tag, ld.seg_first, ld.seg_last, |a, b| {
        format!("LD {} 0 {a} {b}", ld.load_type)
    }) {
        return Some(format!("{name}: {problem}"));
    }
    if !(0..segs.len()).any(|i| segment_matches(ld, segs, i)) {
        return Some(format!("{name}: names no segment in the geometry"));
    }
    None
}

/// A segment range `(tag, first, last)` NEC-2 cannot read, for `LD` and the
/// Laplace loads alike (the same selection rule, [`deck_segment_in_range`]).
/// `spell(first, last)` writes a tag-0 range in the caller's own syntax, for the
/// rewrite the message offers.
fn range_problem(
    tag: u32,
    first: u32,
    last: u32,
    spell: impl Fn(u32, u32) -> String,
) -> Option<String> {
    if tag == 0 && first == 0 && last != 0 {
        return Some(format!(
            "with tag 0, NEC-2 reads the segment fields as absolute segment numbers and \
             segment 0 names none (nec2c reads past its arrays here and loads segments \
             1–{last}); write {}, or {} for every segment",
            spell(1, last),
            spell(0, 0)
        ));
    }
    if first != 0 && last != 0 && last < first {
        return Some(format!(
            "segment {first} is after segment {last}; nec2c stops on this card (DATA FAULT) \
             — swap them"
        ));
    }
    None
}

/// Compute a flat vector of per-segment load impedances (Ω) for `freq_hz`.
///
/// The returned `Vec` has the same length as `segs`.  Element `[i]` is the
/// total series load impedance to be added to the diagonal of the MoM matrix
/// for segment `i`.
///
/// Non-fatal issues (unsupported load types, zero-conductivity) are reported
/// via the returned `Vec<LoadWarning>`.
pub fn build_loads(
    deck: &NecDeck,
    segs: &[Segment],
    freq_hz: f64,
) -> (Vec<Complex64>, Vec<LoadWarning>) {
    let n = segs.len();
    let mut loads = vec![Complex64::new(0.0, 0.0); n];
    let mut warnings = Vec::new();

    let omega = TWO_PI * freq_hz;

    for card in &deck.cards {
        let Card::Ld(ld) = card else { continue };

        for (i, seg) in segs.iter().enumerate() {
            if !segment_matches(ld, segs, i) {
                continue;
            }

            // Types 2 and 3 are types 0 and 1 per unit length: R (Ω/m), L (H/m)
            // and C (F/m) each times the deck segment's length, as nec2c applies
            // them (FND-280; measured to its print precision). A refined free end's
            // centre takes the whole deck segment's; of a segment cut round a port each
            // piece takes its share, as its centre is no longer than the gap (FND-588).
            let share = match ld.load_type {
                2 | 3 => Segment::share_round_a_port(segs, i),
                _ => None,
            };
            let per_length = match share {
                Some(_) => seg.whole_length(),
                None => seg.deck_length(),
            };
            let z = match ld.load_type {
                0 => series_rlc(ld.f1, ld.f2, ld.f3, omega),
                1 => parallel_rlc(ld.f1, ld.f2, ld.f3, omega),
                2 => series_rlc(
                    ld.f1 * per_length,
                    ld.f2 * per_length,
                    ld.f3 * per_length,
                    omega,
                ),
                3 => parallel_rlc(
                    ld.f1 * per_length,
                    ld.f2 * per_length,
                    ld.f3 * per_length,
                    omega,
                ),
                4 => {
                    // Series impedance: Z = R + jX (frequency-independent)
                    Complex64::new(ld.f1, ld.f2)
                }
                5 => {
                    // Distributed wire conductivity: exact round-wire internal
                    // (skin-effect) impedance — DC resistance at low frequency,
                    // surface impedance once the skin depth drops below the radius.
                    let sigma = ld.f1;
                    if sigma <= 0.0 {
                        // Refused before any solve (`ld_card_problem`); kept so a
                        // caller that skips `pre_solve_error` is told, not misled.
                        warnings.extend(
                            ld_card_problem(ld, segs).map(|message| LoadWarning { message }),
                        );
                        continue;
                    }
                    wire_internal_impedance(sigma, seg.radius, seg.length, omega)
                }
                _ => {
                    // Refused before any solve (`ld_card_problem`).
                    warnings
                        .extend(ld_card_problem(ld, segs).map(|message| LoadWarning { message }));
                    continue;
                }
            };

            loads[i] += share.map_or(z, |s| z * s);
        }
    }

    (loads, warnings)
}

/// Series RLC: `R + j(ωL − 1/(ωC))`; C = 0 means no capacitor.
fn series_rlc(r: f64, l: f64, c: f64, omega: f64) -> Complex64 {
    let x_c = if c > 0.0 { 1.0 / (omega * c) } else { 0.0 };
    Complex64::new(r, omega * l - x_c)
}

/// Parallel RLC: `1 / (1/R + 1/(jωL) + jωC)`. A zero R, L or C is a branch not
/// there; with none there the load contributes nothing.
fn parallel_rlc(r: f64, l: f64, c: f64, omega: f64) -> Complex64 {
    let mut y = Complex64::new(0.0, 0.0);
    if r > 0.0 {
        y += Complex64::new(1.0 / r, 0.0);
    }
    if l > 0.0 {
        // 1/(jωL) = -j/(ωL)
        y += Complex64::new(0.0, -1.0 / (omega * l));
    }
    if c > 0.0 {
        y += Complex64::new(0.0, omega * c);
    }
    if y.norm() < 1e-30 {
        Complex64::new(0.0, 0.0)
    } else {
        Complex64::new(1.0, 0.0) / y
    }
}

/// Whether `segs[i]` receives the load described by `ld`: NEC-2's selection,
/// through the one range resolver ([`deck_segment_in_range`], FND-282).
///
/// A refined free end's thirds (FND-227): a lumped load belongs to the deck
/// segment and lands on its centre, once; a flank never takes one, even under
/// "all segments". Conductivity (type 5) is per metre, so its loss is on all
/// three thirds — a flank takes it as the deck segment it is part of, judged by
/// its centre. So are types 2 and 3 on a segment cut round a port, whose centre is no
/// longer than the gap ([`Segment::share_round_a_port`], FND-588).
///
/// `pub(crate)` for `refine`, which expands a lumped load over a range into one
/// load per deck segment by this rule, so the two cannot read a range apart.
pub(crate) fn segment_matches(ld: &LdCard, segs: &[Segment], i: usize) -> bool {
    let seg = &segs[i];
    let subject = match seg.part {
        crate::geometry::SegmentPart::Flank { .. }
            if ld.load_type == 5
                || matches!(ld.load_type, 2 | 3)
                    && Segment::share_round_a_port(segs, i).is_some() =>
        {
            match crate::geometry::flank_centre(segs, i) {
                Some(p) => p,
                None => return false,
            }
        }
        crate::geometry::SegmentPart::Flank { .. } => return false,
        _ => seg,
    };
    deck_segment_in_range(subject, ld.tag, ld.seg_first, ld.seg_last)
}

/// A Laplace-domain (rational) series load: `Z(s) = N(s) / D(s)` with `s = jω`,
/// where `numerator = [a0, a1, a2, …]` are the coefficients of
/// `a0 + a1·s + a2·s² + …` and `denominator` likewise.
///
/// This generalises the lumped LD 0, 1 and 4 loads — e.g. a series RLC (`R + jωL −
/// j/(ωC)`) is `N = [1, R·C, L·C]`, `D = [0, C]` — and lets a user model
/// arbitrary matching networks, traps with parasitic resistance, or measured /
/// curve-fitted loads in one entry. It is a fnec-specific extension (there is no
/// NEC-2 card for it); supplied through the CLI `--loads-config` TOML file and
/// stamped on the MoM diagonal exactly like the built-in loads.
#[derive(Debug, Clone, PartialEq)]
pub struct LaplaceLoad {
    /// Wire tag; 0 makes `seg_first`/`seg_last` absolute segment numbers, as on
    /// NEC-2's `LD` card ([`deck_segment_in_range`], FND-282).
    pub tag: u32,
    /// First segment within the tag (0 = all segments of the tag; with tag 0, all
    /// segments).
    pub seg_first: u32,
    /// Last segment within the tag (0 = same as `seg_first`).
    pub seg_last: u32,
    /// Numerator coefficients `[a0, a1, …]` of `a0 + a1·s + …`.
    pub numerator: Vec<f64>,
    /// Denominator coefficients `[b0, b1, …]`.
    pub denominator: Vec<f64>,
}

/// Evaluate a real-coefficient polynomial `c[0] + c[1]·s + c[2]·s² + …` at
/// `s = jω`.
fn eval_poly_at_jomega(coeffs: &[f64], omega: f64) -> Complex64 {
    let s = Complex64::new(0.0, omega);
    let mut acc = Complex64::new(0.0, 0.0);
    let mut power = Complex64::new(1.0, 0.0); // s^0
    for &c in coeffs {
        acc += power * c;
        power *= s;
    }
    acc
}

/// Series impedance of a Laplace load, `Z(jω) = N(jω) / D(jω)`.
pub fn laplace_impedance(numerator: &[f64], denominator: &[f64], omega: f64) -> Complex64 {
    eval_poly_at_jomega(numerator, omega) / eval_poly_at_jomega(denominator, omega)
}

fn laplace_segment_matches(ll: &LaplaceLoad, seg: &Segment) -> bool {
    // Lumped: the deck segment's centre takes it, a flank never (FND-227); the
    // tag/range rule is NEC's, shared with `LD` (FND-282).
    deck_segment_in_range(seg, ll.tag, ll.seg_first, ll.seg_last)
}

/// Why a Laplace load cannot be applied to this geometry, if it cannot: a range
/// written backwards, or one that names no segment.
///
/// The `LD` card's refusal for exactly these (FND-161, `load_card_error`) scans
/// the deck's cards, and a `--loads-config` load is no card — so a wrong tag, a
/// reversed range or an out-of-range segment solved the antenna unloaded, exit 0,
/// nothing on stderr, where the same load as `LD` was refused (FND-204).
pub fn laplace_load_error(laplace: &[LaplaceLoad], segs: &[Segment]) -> Option<String> {
    for (idx, ll) in laplace.iter().enumerate() {
        let what = format!(
            "--loads-config laplace_load[{idx}] (tag {}, seg_first {}, seg_last {})",
            ll.tag, ll.seg_first, ll.seg_last
        );
        if let Some(problem) = range_problem(ll.tag, ll.seg_first, ll.seg_last, |a, b| {
            format!("tag = 0, seg_first = {a}, seg_last = {b}")
        }) {
            return Some(format!("{what}: {problem}"));
        }
        if !segs.iter().any(|seg| laplace_segment_matches(ll, seg)) {
            return Some(format!("{what}: names no segment in the geometry"));
        }
    }
    None
}

/// Add Laplace-load series impedances to a per-segment load vector (as built by
/// [`build_loads`]), in place. Degenerate coefficients (empty vectors, a
/// denominator that vanishes at this frequency) are skipped with a warning
/// rather than producing a non-finite matrix entry.
pub fn add_laplace_loads(
    load_vec: &mut [Complex64],
    laplace: &[LaplaceLoad],
    segs: &[Segment],
    freq_hz: f64,
) -> Vec<LoadWarning> {
    let mut warnings = Vec::new();
    let omega = TWO_PI * freq_hz;
    for ll in laplace {
        if ll.numerator.is_empty() || ll.denominator.is_empty() {
            warnings.push(LoadWarning {
                message: format!(
                    "Laplace load on tag {} has an empty numerator or denominator; ignored",
                    ll.tag
                ),
            });
            continue;
        }
        let z = laplace_impedance(&ll.numerator, &ll.denominator, omega);
        if !z.re.is_finite() || !z.im.is_finite() {
            warnings.push(LoadWarning {
                message: format!(
                    "Laplace load on tag {} is non-finite at {:.6} MHz (denominator zero?); ignored",
                    ll.tag,
                    freq_hz / 1e6
                ),
            });
            continue;
        }
        for (i, seg) in segs.iter().enumerate() {
            if laplace_segment_matches(ll, seg) {
                load_vec[i] += z;
            }
        }
    }
    warnings
}

/// The per-segment series-load diagonal a run solves with at `freq_hz`: the
/// deck's `LD` cards ([`build_loads`]) plus the run's `--loads-config` Laplace
/// loads ([`add_laplace_loads`]), on `segs`.
///
/// The one answer to "which loads does this run have". The solve, the MPIE plan,
/// the FND-278 joined-gaps caveat and the FND-209 negative-load fact each composed
/// it for themselves, and the caveat's copy read the deck's cards alone, so a
/// `--loads-config` load beside a bend solved with the joined row and carried no
/// caveat, where the same load as `LD` did (FND-288).
///
/// The warnings are the Laplace loads' (a degenerate or non-finite one, skipped);
/// a solve refuses on them. The `LD` cards' notes are [`crate::DeckStamps`]'s,
/// and a card that cannot be applied is refused by [`ld_card_problem`] first.
pub fn run_load_diagonal(
    deck: &NecDeck,
    segs: &[Segment],
    freq_hz: f64,
    laplace: &[LaplaceLoad],
) -> (Vec<Complex64>, Vec<LoadWarning>) {
    let (mut diagonal, _) = build_loads(deck, segs, freq_hz);
    let warnings = add_laplace_loads(&mut diagonal, laplace, segs, freq_hz);
    (diagonal, warnings)
}

/// Whether an `LD` card's load is at a point of the wire, across a gap as a source is; the
/// other types are spread along it.
fn is_lumped(ld: &LdCard) -> bool {
    matches!(ld.load_type, 0 | 1 | 4)
}

/// The segments a lumped load is on: the deck's `LD` 0, 1 and 4, and `laplace`'s. By the cards,
/// whatever their value or the frequency, so that a sweep has one mesh.
pub(crate) fn lumped_load_segments(
    deck: &NecDeck,
    laplace: &[LaplaceLoad],
    segs: &[Segment],
) -> Vec<usize> {
    let cards: Vec<&LdCard> = deck
        .cards
        .iter()
        .filter_map(|c| match c {
            Card::Ld(ld) if is_lumped(ld) => Some(ld),
            _ => None,
        })
        .collect();
    (0..segs.len())
        .filter(|&i| {
            cards.iter().any(|ld| segment_matches(ld, segs, i))
                || laplace
                    .iter()
                    .any(|ll| laplace_segment_matches(ll, &segs[i]))
        })
        .collect()
}

/// The part of the diagonal `loads` ([`run_load_diagonal`]) that is at a point of the wire: what
/// is left without the deck's loads per metre (`LD` 2, 3 and 5). Exactly zero on a segment that
/// has only those.
pub fn lumped_part(
    deck: &NecDeck,
    segs: &[Segment],
    freq_hz: f64,
    loads: &[Complex64],
) -> Vec<Complex64> {
    let mut spread = deck.clone();
    spread
        .cards
        .retain(|c| matches!(c, Card::Ld(ld) if !is_lumped(ld)));
    let (spread, _) = build_loads(&spread, segs, freq_hz);
    loads.iter().zip(&spread).map(|(all, s)| all - s).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nec_model::card::{Card, LdCard};
    use nec_model::deck::NecDeck;

    #[test]
    fn laplace_impedance_reproduces_series_rl() {
        // Z(s) = R + L·s  ->  N = [R, L], D = [1]
        let (r, l) = (100.0_f64, 1.0e-6_f64);
        let omega = TWO_PI * 14.2e6;
        let z = laplace_impedance(&[r, l], &[1.0], omega);
        assert!((z.re - r).abs() < 1e-9);
        assert!((z.im - omega * l).abs() < 1e-6);
    }

    #[test]
    fn laplace_impedance_reproduces_series_rlc() {
        // Series RLC Z = R + jωL − j/(ωC), as a rational N=[1, R·C, L·C], D=[0, C].
        let (r, l, c) = (50.0_f64, 2.0e-6_f64, 5.0e-12_f64);
        let omega = TWO_PI * 7.0e6;
        let z = laplace_impedance(&[1.0, r * c, l * c], &[0.0, c], omega);
        let expected = Complex64::new(r, omega * l - 1.0 / (omega * c));
        assert!((z - expected).norm() < 1e-6, "z={z} expected={expected}");
    }

    #[test]
    fn add_laplace_loads_stamps_matching_segments_only() {
        let segs = vec![
            seg(1, 1, 1.0, 1e-3),
            seg(1, 2, 1.0, 1e-3),
            seg(2, 1, 1.0, 1e-3),
        ];
        let mut lv = vec![Complex64::new(0.0, 0.0); 3];
        let ll = LaplaceLoad {
            tag: 1,
            seg_first: 2,
            seg_last: 2,
            numerator: vec![100.0],
            denominator: vec![1.0],
        };
        let w = add_laplace_loads(&mut lv, std::slice::from_ref(&ll), &segs, 14.2e6);
        assert!(w.is_empty());
        assert_eq!(lv[0], Complex64::new(0.0, 0.0));
        assert!((lv[1].re - 100.0).abs() < 1e-9);
        assert_eq!(lv[2], Complex64::new(0.0, 0.0));
    }

    #[test]
    fn add_laplace_loads_warns_on_zero_denominator() {
        let segs = vec![seg(1, 1, 1.0, 1e-3)];
        let mut lv = vec![Complex64::new(0.0, 0.0); 1];
        let ll = LaplaceLoad {
            tag: 0,
            seg_first: 0,
            seg_last: 0,
            numerator: vec![1.0],
            denominator: vec![0.0],
        };
        let w = add_laplace_loads(&mut lv, std::slice::from_ref(&ll), &segs, 14.2e6);
        assert_eq!(w.len(), 1);
        assert_eq!(lv[0], Complex64::new(0.0, 0.0));
    }

    /// FND-288: the run's diagonal is the deck's `LD` loads and the Laplace loads
    /// together — one on a segment the `LD` card also loads, one on a segment it
    /// does not — and its warnings are the Laplace loads' (a vanishing denominator).
    #[test]
    fn run_load_diagonal_is_the_deck_loads_plus_the_laplace_loads() {
        let segs = vec![seg(1, 1, 0.1, 0.001), seg(1, 2, 0.1, 0.001)];
        let deck = deck_with_ld(LdCard {
            load_type: 4,
            tag: 1,
            seg_first: 2,
            seg_last: 2,
            f1: 100.0,
            f2: 50.0,
            f3: 0.0,
        });
        let ll = |seg: u32, numerator: Vec<f64>, denominator: Vec<f64>| LaplaceLoad {
            tag: 1,
            seg_first: seg,
            seg_last: seg,
            numerator,
            denominator,
        };
        let laplace = [
            ll(1, vec![7.0], vec![1.0]),
            ll(2, vec![20.0], vec![1.0]),
            ll(1, vec![1.0], vec![0.0]),
        ];
        let (diagonal, warnings) = run_load_diagonal(&deck, &segs, 14.2e6, &laplace);
        assert_eq!(
            diagonal,
            vec![Complex64::new(7.0, 0.0), Complex64::new(120.0, 50.0)]
        );
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        // And with no Laplace loads it is the deck's own.
        let (alone, warnings) = run_load_diagonal(&deck, &segs, 14.2e6, &[]);
        assert_eq!(alone, build_loads(&deck, &segs, 14.2e6).0);
        assert!(warnings.is_empty());
    }

    fn seg(tag: u32, tag_index: u32, length: f64, radius: f64) -> Segment {
        let half = length / 2.0;
        Segment {
            tag,
            tag_index,
            wire: tag,
            abs_index: tag_index,
            global_index: (tag_index - 1) as usize,
            start: [0.0, 0.0, -half],
            end: [0.0, 0.0, half],
            midpoint: [0.0, 0.0, 0.0],
            direction: [0.0, 0.0, 1.0],
            length,
            radius,
            part: crate::geometry::SegmentPart::Whole,
            cut_from: 0.0,
            tapered: false,
        }
    }

    fn deck_with_ld(ld: LdCard) -> NecDeck {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Ld(ld));
        deck
    }

    #[test]
    fn type4_series_impedance_applies_to_matching_segment() {
        let segs = vec![seg(1, 1, 0.1, 0.001), seg(1, 2, 0.1, 0.001)];
        let deck = deck_with_ld(LdCard {
            load_type: 4,
            tag: 1,
            seg_first: 2,
            seg_last: 2,
            f1: 100.0,
            f2: 50.0,
            f3: 0.0,
        });
        let (loads, warns) = build_loads(&deck, &segs, 14.2e6);
        assert!(warns.is_empty());
        assert_eq!(loads[0], Complex64::new(0.0, 0.0)); // seg 1 untouched
        assert!((loads[1].re - 100.0).abs() < 1e-9); // R=100
        assert!((loads[1].im - 50.0).abs() < 1e-9); // X=50
    }

    #[test]
    fn type0_series_rlc_produces_correct_impedance() {
        let segs = vec![seg(1, 1, 0.1, 0.001)];
        let freq = 14.2e6_f64;
        let omega = TWO_PI * freq;
        let l = 1e-6;
        let c = 1e-12;
        let deck = deck_with_ld(LdCard {
            load_type: 0,
            tag: 1,
            seg_first: 1,
            seg_last: 1,
            f1: 10.0,
            f2: l,
            f3: c,
        });
        let (loads, warns) = build_loads(&deck, &segs, freq);
        assert!(warns.is_empty());
        let expected_x = omega * l - 1.0 / (omega * c);
        assert!((loads[0].re - 10.0).abs() < 1e-6);
        assert!((loads[0].im - expected_x).abs() < 1e-3);
    }

    #[test]
    fn type5_conductivity_matches_dc_and_hf_limits() {
        let sigma = 5.8e7_f64; // copper σ
        let a = 0.001_f64;
        let len = 0.1_f64;
        let segs = vec![seg(1, 1, len, a)];
        let deck = deck_with_ld(LdCard {
            load_type: 5,
            tag: 1,
            seg_first: 1,
            seg_last: 1,
            f1: sigma,
            f2: 0.0,
            f3: 0.0,
        });

        // Low frequency (a ≪ δ): DC resistance dl/(σπa²), negligible reactance.
        let (lo, warns) = build_loads(&deck, &segs, 1e3);
        assert!(warns.is_empty());
        let r_dc = len / (sigma * std::f64::consts::PI * a * a);
        assert!(
            (lo[0].re - r_dc).abs() < 0.05 * r_dc,
            "DC Re {} vs {r_dc}",
            lo[0].re
        );
        assert!(
            lo[0].im.abs() < 0.15 * lo[0].re,
            "reactance small near DC, got {}",
            lo[0].im
        );

        // High frequency (a ≫ δ): surface impedance dl(1+j)/(2πaσδ), Re ≈ Im.
        let f = 1e9_f64;
        let omega = TWO_PI * f;
        let delta = (2.0 / (omega * MU0 * sigma)).sqrt();
        let r_hf = len / (TWO_PI * a * sigma * delta);
        let (hi, _) = build_loads(&deck, &segs, f);
        assert!(
            (hi[0].re - r_hf).abs() < 0.02 * r_hf,
            "HF Re {} vs surface {r_hf}",
            hi[0].re
        );
        assert!(
            (hi[0].im - hi[0].re).abs() < 0.05 * hi[0].re,
            "HF Re≈Im (skin effect), got {} + j{}",
            hi[0].re,
            hi[0].im
        );
        // Skin effect drives the resistance far above the DC value.
        assert!(hi[0].re > 100.0 * r_dc, "HF Re should ≫ DC");
    }

    /// FND-347: `LD 5` per metre of a 1 mm wire at 29.9 MHz, against the closed form
    /// `γ/(2πaσ) · I0(γa)/I1(γa)` evaluated independently:
    ///
    /// ```text
    /// python3 -c "import numpy as np; from scipy.special import iv; \
    ///   mu=4e-7*np.pi; a=1e-3; w=2*np.pi*29.9e6; \
    ///   [print(s, (lambda g: g/(2*np.pi*a*s)*iv(0,g*a)/iv(1,g*a))((1+1j)/np.sqrt(2/(w*mu*s)))) \
    ///    for s in (1e2, 1e4)]"
    /// ```
    ///
    /// This checks the Bessel EVALUATION (`i0_over_i1` at δ/a = 9.2 and 0.92, where
    /// neither the DC nor the surface limit holds). It does not check the formula:
    /// that is `ld5_is_bounded_below_by_the_dc_resistance`'s claim, which needs no
    /// second implementation.
    #[test]
    fn ld5_per_metre_matches_the_independent_bessel_evaluation() {
        let a = 0.001_f64;
        let freq = 29.9e6_f64;
        for (sigma, want) in [
            (1.0e2, Complex64::new(3183.108101790255, 9.393348400632416)),
            (1.0e4, Complex64::new(32.734065099908854, 9.260369345670997)),
        ] {
            let got = wire_internal_impedance(sigma, a, 1.0, TWO_PI * freq);
            assert!(
                (got - want).norm() < 1e-4 * want.norm(),
                "sigma {sigma}: {got} vs {want} (independent evaluation)"
            );
        }
    }

    /// FND-347: the physical bound that carries the claim. A conductor's AC
    /// resistance is at least its DC resistance, at every σ and frequency; the
    /// result tends to the DC value as ω → 0 and to the surface form once δ ≪ a.
    /// nec2c's load is the surface form at every σ (its 41.19 + j41.18 at σ = 100 is
    /// 18 times BELOW the 757.9 Ω DC resistance of that segment, which no
    /// conductor has), so a change that pulled this function "toward nec2c" fails
    /// here while every copper-wire nec2c gate keeps passing — the gates could not
    /// see it, because at 5.8e7 S/m the two forms agree (0.6 % of 0.054 Ω).
    #[test]
    fn ld5_is_bounded_below_by_the_dc_resistance() {
        let a = 0.001_f64;
        let dl = 0.238_f64;
        for sigma in [1.0e2, 1.0e3, 1.0e4, 1.0e5, 1.0e6, 5.8e7] {
            let r_dc = dl / (sigma * std::f64::consts::PI * a * a);
            for freq in [1.0e3, 1.0e5, 1.0e6, 1.0e7, 29.9e6, 1.0e9] {
                let omega = TWO_PI * freq;
                let z = wire_internal_impedance(sigma, a, dl, omega);
                assert!(
                    z.re >= r_dc * (1.0 - 1e-9),
                    "FND-347: R {} below the DC resistance {r_dc} (sigma {sigma}, {freq} Hz)",
                    z.re
                );
                // The surface form, the limit nec2c uses at every σ.
                let delta = (2.0 / (omega * MU0 * sigma)).sqrt();
                let surface = dl / (TWO_PI * a * sigma * delta);
                if delta < 0.02 * a {
                    assert!(
                        (z.re - surface).abs() < 0.01 * surface,
                        "sigma {sigma}, {freq} Hz: R {} vs the surface form {surface}",
                        z.re
                    );
                }
            }
        }
        // The surface form at sigma = 100, 29.9 MHz is below the DC bound: the form
        // nec2c prints (41.19 Ω) cannot be the resistance of this wire.
        let (sigma, omega) = (1.0e2, TWO_PI * 29.9e6);
        let delta = (2.0 / (omega * MU0 * sigma)).sqrt();
        let surface = dl / (TWO_PI * a * sigma * delta);
        assert!(surface < dl / (sigma * std::f64::consts::PI * a * a) / 10.0);
        // And ω → 0 is the DC resistance.
        let z0 = wire_internal_impedance(1.0e2, a, dl, 1.0e-6);
        assert!((z0.re - dl / (1.0e2 * std::f64::consts::PI * a * a)).abs() < 1e-9);
    }

    /// LD 2 is series RLC per metre (FND-280): on a 0.1 m segment, R = 10 Ω/m,
    /// L = 1 µH/m and C = 100 pF/m are 1 Ω, 0.1 µH and 10 pF in series. It was
    /// read as a lumped series RL, length and C ignored.
    #[test]
    fn type2_is_series_rlc_per_metre() {
        let segs = vec![seg(1, 1, 0.1, 0.001)];
        let freq = 14.2e6_f64;
        let omega = TWO_PI * freq;
        let deck = deck_with_ld(LdCard {
            load_type: 2,
            tag: 1,
            seg_first: 1,
            seg_last: 1,
            f1: 10.0,
            f2: 1e-6,
            f3: 1e-10,
        });
        let (loads, warns) = build_loads(&deck, &segs, freq);
        assert!(warns.is_empty());
        let want = Complex64::new(1.0, omega * 1e-7 - 1.0 / (omega * 1e-11));
        assert!(
            (loads[0] - want).norm() < 1e-9 * want.norm(),
            "{}",
            loads[0]
        );
    }

    /// LD 3 is parallel RLC per metre: 1000 Ω/m, 10 µH/m and 10 pF/m on 0.1 m
    /// are 100 Ω, 1 µH and 1 pF in parallel. It was read as a lumped series RC.
    #[test]
    fn type3_is_parallel_rlc_per_metre() {
        let segs = vec![seg(1, 1, 0.1, 0.001)];
        let freq = 14.2e6_f64;
        let omega = TWO_PI * freq;
        let deck = deck_with_ld(LdCard {
            load_type: 3,
            tag: 1,
            seg_first: 1,
            seg_last: 1,
            f1: 1000.0,
            f2: 1e-5,
            f3: 1e-11,
        });
        let (loads, warns) = build_loads(&deck, &segs, freq);
        assert!(warns.is_empty());
        let y = Complex64::new(1.0 / 100.0, omega * 1e-12 - 1.0 / (omega * 1e-6));
        let want = Complex64::new(1.0, 0.0) / y;
        assert!(
            (loads[0] - want).norm() < 1e-9 * want.norm(),
            "{}",
            loads[0]
        );
    }

    /// A refined free end's centre third takes the whole deck segment's length:
    /// the load is the deck segment's, as on the unrefined segment.
    #[test]
    fn a_per_metre_load_on_a_refined_centre_takes_the_deck_segment() {
        let mut centre = seg(1, 1, 0.1 / 3.0, 0.001);
        centre.part = crate::geometry::SegmentPart::Centre;
        centre.cut_from = 0.1;
        let whole = seg(1, 1, 0.1, 0.001);
        for load_type in [2, 3] {
            let deck = deck_with_ld(LdCard {
                load_type,
                tag: 1,
                seg_first: 1,
                seg_last: 1,
                f1: 1000.0,
                f2: 1e-5,
                f3: 1e-11,
            });
            let (a, _) = build_loads(&deck, std::slice::from_ref(&centre), 14.2e6);
            let (b, _) = build_loads(&deck, std::slice::from_ref(&whole), 14.2e6);
            assert!(
                (a[0] - b[0]).norm() < 1e-12 * b[0].norm(),
                "LD {load_type}: {} vs {}",
                a[0],
                b[0]
            );
        }
    }

    #[test]
    fn an_unusable_ld_card_is_named_as_a_problem() {
        let segs = vec![seg(1, 1, 0.1, 0.001)];
        let ld = |load_type, tag, f1| LdCard {
            load_type,
            tag,
            seg_first: 1,
            seg_last: 1,
            f1,
            f2: 0.0,
            f3: 0.0,
        };
        for (card, needle) in [
            (ld(9, 1, 0.0), "not supported"),
            (ld(-1, 1, 0.0), "clears the loads of an earlier run"),
            (ld(-2, 0, 0.0), "clears the loads of an earlier run"),
            (ld(5, 1, 0.0), "σ > 0"),
            (ld(4, 7, 50.0), "names no segment"),
        ] {
            let p = ld_card_problem(&card, &segs).expect("a problem");
            assert!(p.contains(needle), "{p}");
        }
        assert_eq!(ld_card_problem(&ld(4, 1, 50.0), &segs), None);
        assert_eq!(ld_card_problem(&ld(5, 1, 5.8e7), &segs), None);
    }

    /// NEC-2's range rules (FND-282): a tag-0 card with `seg_first = 0` and a
    /// `seg_last` names segment 0, which does not exist; a reversed range is
    /// nec2c's DATA FAULT. Both are refused by name, for `LD` and the Laplace
    /// loads alike; the valid forms around them pass.
    #[test]
    fn a_range_nec2_cannot_read_is_refused() {
        let segs: Vec<Segment> = (1..=3).map(|i| seg(1, i, 0.1, 0.001)).collect();
        let ld = |tag, first, last| LdCard {
            load_type: 4,
            tag,
            seg_first: first,
            seg_last: last,
            f1: 50.0,
            f2: 0.0,
            f3: 0.0,
        };
        let p = ld_card_problem(&ld(0, 0, 2), &segs).expect("refused");
        assert!(
            p.contains("LD 4 0 0 2:") && p.contains("segment 0 names none"),
            "{p}"
        );
        let p = ld_card_problem(&ld(0, 3, 1), &segs).expect("refused");
        assert!(p.contains("DATA FAULT"), "{p}");
        let p = ld_card_problem(&ld(1, 3, 1), &segs).expect("refused");
        assert!(p.contains("segment 3 is after segment 1"), "{p}");
        for ok in [
            ld(0, 0, 0),
            ld(0, 1, 2),
            ld(0, 3, 0),
            ld(1, 0, 2),
            ld(1, 2, 3),
        ] {
            assert_eq!(ld_card_problem(&ok, &segs), None, "{ok:?}");
        }
        let ll = |tag, first, last| LaplaceLoad {
            tag,
            seg_first: first,
            seg_last: last,
            numerator: vec![50.0],
            denominator: vec![1.0],
        };
        let p = laplace_load_error(&[ll(0, 0, 2)], &segs).expect("refused");
        assert!(p.contains("segment 0 names none"), "{p}");
        let p = laplace_load_error(&[ll(1, 3, 1)], &segs).expect("refused");
        assert!(p.contains("DATA FAULT"), "{p}");
        assert_eq!(laplace_load_error(&[ll(0, 2, 3)], &segs), None);
    }

    /// Tag 0 with a segment range names absolute segments, as nec2c's `load()`
    /// reads it (FND-282): on two wires numbered 1-3 and 4-6, `LD 4 0 2 4` loads
    /// segments 2, 3 of the first and 1 of the second, for `LD` and the Laplace
    /// loads alike. fnec read it as "segments 2-4 of every tag".
    #[test]
    fn tag0_with_a_range_names_absolute_segments() {
        let mut segs: Vec<Segment> = (1..=3).map(|i| seg(1, i, 0.1, 0.001)).collect();
        segs.extend((1..=3).map(|i| seg(2, i, 0.1, 0.001)));
        for (k, s) in segs.iter_mut().enumerate() {
            s.abs_index = k as u32 + 1;
            s.global_index = k;
        }
        let deck = deck_with_ld(LdCard {
            load_type: 4,
            tag: 0,
            seg_first: 2,
            seg_last: 4,
            f1: 50.0,
            f2: 0.0,
            f3: 0.0,
        });
        let (loads, warns) = build_loads(&deck, &segs, 14.2e6);
        assert!(warns.is_empty());
        let loaded: Vec<f64> = loads.iter().map(|z| z.re).collect();
        assert_eq!(loaded, [0.0, 50.0, 50.0, 50.0, 0.0, 0.0]);
        let mut lv = vec![Complex64::new(0.0, 0.0); 6];
        let ll = LaplaceLoad {
            tag: 0,
            seg_first: 5,
            seg_last: 0,
            numerator: vec![7.0],
            denominator: vec![1.0],
        };
        let w = add_laplace_loads(&mut lv, std::slice::from_ref(&ll), &segs, 14.2e6);
        assert!(w.is_empty());
        let loaded: Vec<f64> = lv.iter().map(|z| z.re).collect();
        assert_eq!(loaded, [0.0, 0.0, 0.0, 0.0, 7.0, 0.0]);
    }

    #[test]
    fn type1_parallel_r_only_is_inverse_resistance() {
        // Parallel RLC with L=0 C=0: Y = 1/R  →  Z = R
        let segs = vec![seg(1, 1, 0.1, 0.001)];
        let deck = deck_with_ld(LdCard {
            load_type: 1,
            tag: 1,
            seg_first: 1,
            seg_last: 1,
            f1: 200.0, // R = 200 Ω
            f2: 0.0,
            f3: 0.0,
        });
        let (loads, warns) = build_loads(&deck, &segs, 14.2e6);
        assert!(warns.is_empty());
        assert!((loads[0].re - 200.0).abs() < 1e-9);
        assert!(loads[0].im.abs() < 1e-9);
    }

    #[test]
    fn type1_parallel_rlc_admittance_formula() {
        // Parallel RLC: Z = 1 / (1/R + 1/(jωL) + jωC)
        let segs = vec![seg(1, 1, 0.1, 0.001)];
        let freq = 14.2e6_f64;
        let omega = TWO_PI * freq;
        let r = 500.0_f64;
        let l = 1e-6_f64;
        let c = 1e-12_f64;
        let deck = deck_with_ld(LdCard {
            load_type: 1,
            tag: 1,
            seg_first: 1,
            seg_last: 1,
            f1: r,
            f2: l,
            f3: c,
        });
        let (loads, warns) = build_loads(&deck, &segs, freq);
        assert!(warns.is_empty());
        let g = 1.0 / r;
        let b_l = -1.0 / (omega * l); // susceptance of inductor: -1/(ωL)
        let b_c = omega * c; // susceptance of capacitor: ωC
        let y = Complex64::new(g, b_l + b_c);
        let expected_z = Complex64::new(1.0, 0.0) / y;
        assert!(
            (loads[0].re - expected_z.re).abs() < 1e-6,
            "Re: {} vs {}",
            loads[0].re,
            expected_z.re
        );
        assert!(
            (loads[0].im - expected_z.im).abs() < 1e-6,
            "Im: {} vs {}",
            loads[0].im,
            expected_z.im
        );
    }

    #[test]
    fn type1_all_open_branches_produces_zero_load() {
        // All parameters zero → open circuit → no contribution
        let segs = vec![seg(1, 1, 0.1, 0.001)];
        let deck = deck_with_ld(LdCard {
            load_type: 1,
            tag: 1,
            seg_first: 1,
            seg_last: 1,
            f1: 0.0,
            f2: 0.0,
            f3: 0.0,
        });
        let (loads, warns) = build_loads(&deck, &segs, 14.2e6);
        assert!(warns.is_empty());
        assert_eq!(loads[0], Complex64::new(0.0, 0.0));
    }

    #[test]
    fn tag0_applies_to_all_segments() {
        let segs = vec![seg(1, 1, 0.1, 0.001), seg(2, 1, 0.1, 0.001)];
        let deck = deck_with_ld(LdCard {
            load_type: 4,
            tag: 0, // all tags
            seg_first: 0,
            seg_last: 0,
            f1: 50.0,
            f2: 0.0,
            f3: 0.0,
        });
        let (loads, warns) = build_loads(&deck, &segs, 14.2e6);
        assert!(warns.is_empty());
        assert!((loads[0].re - 50.0).abs() < 1e-9);
        assert!((loads[1].re - 50.0).abs() < 1e-9);
    }

    // ── Proptest sweeps (BL-IMPR-005) ───────────────────────────────────

    use proptest::prelude::*;

    /// Fixed geometry used by all proptest cases.
    fn proptest_seg() -> Segment {
        seg(1, 1, 0.1, 0.001)
    }

    proptest! {
        #![proptest_config(proptest::test_runner::Config::with_cases(512))]

        /// LD type 4 (series impedance): Z = R + jX, frequency-independent.
        /// Re and Im must equal f1 and f2 exactly for any finite values.
        #[test]
        fn proptest_ld_type4_is_frequency_independent(
            r in -1e9_f64..=1e9_f64,
            x in -1e9_f64..=1e9_f64,
            freq in 1e4_f64..3e10_f64,
        ) {
            let segs = vec![proptest_seg()];
            let deck = deck_with_ld(LdCard {
                load_type: 4,
                tag: 1, seg_first: 1, seg_last: 1,
                f1: r, f2: x, f3: 0.0,
            });
            let (loads, warns) = build_loads(&deck, &segs, freq);
            prop_assert!(warns.is_empty());
            prop_assert!((loads[0].re - r).abs() < 1e-9,
                "Re expected {r}, got {}", loads[0].re);
            prop_assert!((loads[0].im - x).abs() < 1e-9,
                "Im expected {x}, got {}", loads[0].im);
        }

        /// LD type 0 (series RLC): Re(Z) must equal R for any R≥0, L≥0, C≥0.
        #[test]
        fn proptest_ld_type0_re_equals_resistance(
            r in 0.0_f64..1e9_f64,
            l in 0.0_f64..1e-3_f64,
            c in 0.0_f64..1e-6_f64,
            freq in 1e4_f64..3e10_f64,
        ) {
            let segs = vec![proptest_seg()];
            let deck = deck_with_ld(LdCard {
                load_type: 0,
                tag: 1, seg_first: 1, seg_last: 1,
                f1: r, f2: l, f3: c,
            });
            let (loads, warns) = build_loads(&deck, &segs, freq);
            prop_assert!(warns.is_empty());
            prop_assert!((loads[0].re - r).abs() < 1e-6,
                "Re expected {r}, got {}", loads[0].re);
        }

        /// LD type 0 (series RLC): Im(Z) = ωL − 1/(ωC) for C > 0.
        #[test]
        fn proptest_ld_type0_im_formula(
            r in 0.0_f64..1e6_f64,
            l in 1e-9_f64..1e-3_f64,
            c in 1e-15_f64..1e-6_f64,
            freq in 1e6_f64..1e9_f64,
        ) {
            let segs = vec![proptest_seg()];
            let deck = deck_with_ld(LdCard {
                load_type: 0,
                tag: 1, seg_first: 1, seg_last: 1,
                f1: r, f2: l, f3: c,
            });
            let (loads, warns) = build_loads(&deck, &segs, freq);
            prop_assert!(warns.is_empty());
            let omega = TWO_PI * freq;
            let expected_x = omega * l - 1.0 / (omega * c);
            // Tolerance scales with magnitude due to floating-point cancellation.
            let tol = (expected_x.abs() * 1e-9).max(1e-3);
            prop_assert!((loads[0].im - expected_x).abs() < tol,
                "Im expected {expected_x}, got {}, tol={tol}", loads[0].im);
        }

        /// LD types 2 and 3 are types 0 and 1 with R, L and C each times the
        /// segment length, for any values and any segment (FND-280).
        #[test]
        fn proptest_ld_types_2_and_3_are_0_and_1_per_metre(
            r in 0.0_f64..1e6_f64,
            l in 0.0_f64..1e-3_f64,
            c in 0.0_f64..1e-6_f64,
            len in 1e-3_f64..10.0_f64,
            freq in 1e4_f64..3e10_f64,
        ) {
            let segs = vec![seg(1, 1, len, 0.001)];
            for (per_metre, lumped) in [(2, 0), (3, 1)] {
                let card = |load_type, k: f64| deck_with_ld(LdCard {
                    load_type,
                    tag: 1, seg_first: 1, seg_last: 1,
                    f1: r * k, f2: l * k, f3: c * k,
                });
                let (a, wa) = build_loads(&card(per_metre, 1.0), &segs, freq);
                let (b, _) = build_loads(&card(lumped, len), &segs, freq);
                prop_assert!(wa.is_empty());
                prop_assert!((a[0] - b[0]).norm() <= 1e-9 * b[0].norm() + 1e-12,
                    "LD {per_metre}: {} vs LD {lumped} scaled {}", a[0], b[0]);
            }
        }

        /// LD type 5 (wire conductivity): a lossy conductor is passive and
        /// inductive — Re(Z) > 0 and Im(Z) ≥ 0 (skin reactance) for σ > 0.
        #[test]
        fn proptest_ld_type5_positive_sigma_gives_passive_inductive_impedance(
            sigma in 1.0_f64..1e10_f64,
            freq in 1e4_f64..3e10_f64,
        ) {
            let segs = vec![proptest_seg()];
            let deck = deck_with_ld(LdCard {
                load_type: 5,
                tag: 1, seg_first: 1, seg_last: 1,
                f1: sigma, f2: 0.0, f3: 0.0,
            });
            let (loads, warns) = build_loads(&deck, &segs, freq);
            prop_assert!(warns.is_empty());
            prop_assert!(loads[0].re > 0.0,
                "Re should be positive for σ={sigma}, got {}", loads[0].re);
            prop_assert!(loads[0].im >= 0.0,
                "skin reactance should be non-negative, got {}", loads[0].im);
        }

        /// LD type 5: the internal resistance never drops below the DC value
        /// dl/(σπa²) — skin effect only raises it with frequency.
        #[test]
        fn proptest_ld_type5_never_below_dc_resistance(
            sigma in 1.0_f64..1e10_f64,
            freq in 1e4_f64..3e10_f64,
        ) {
            let segs = vec![proptest_seg()];
            let seg_len = 0.1_f64;
            let seg_radius = 0.001_f64;
            let deck = deck_with_ld(LdCard {
                load_type: 5,
                tag: 1, seg_first: 1, seg_last: 1,
                f1: sigma, f2: 0.0, f3: 0.0,
            });
            let (loads, warns) = build_loads(&deck, &segs, freq);
            prop_assert!(warns.is_empty());
            let r_dc = seg_len / (sigma * std::f64::consts::PI * seg_radius * seg_radius);
            prop_assert!(loads[0].re >= r_dc * (1.0 - 1e-9),
                "Re {} below DC floor {r_dc}", loads[0].re);
        }

        /// LD type 1 (parallel RLC): Re(Z) ≥ 0 for passive element values.
        #[test]
        fn proptest_ld_type1_parallel_rlc_is_passive(
            r in 0.0_f64..1e9_f64,
            l in 0.0_f64..1e-3_f64,
            c in 0.0_f64..1e-6_f64,
            freq in 1e4_f64..3e10_f64,
        ) {
            let segs = vec![proptest_seg()];
            let deck = deck_with_ld(LdCard {
                load_type: 1,
                tag: 1, seg_first: 1, seg_last: 1,
                f1: r, f2: l, f3: c,
            });
            let (loads, _warns) = build_loads(&deck, &segs, freq);
            // A passive parallel network must have non-negative Re(Z).
            prop_assert!(loads[0].re >= -1e-12,
                "Re(Z) of passive parallel RLC should be ≥ 0, got {}", loads[0].re);
        }
    }
}
