// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Whether a mesh series has settled (FND-255, FND-256, FND-523).
//!
//! A series is one quantity — a feedpoint resistance, a reactance, a current —
//! at meshes refined by the same factor between points, coarsest first. How far it
//! has still to move is priced in one of two ways, by the ratio of its last two
//! steps:
//!
//! - **It contracts** (each step under [`CONTRACTING`] of the one before): the
//!   geometric tail, the distance to a limit ([`remaining_drift`]).
//! - **It does not**: there is no limit to price. A delta gap's reactance, a feed
//!   beside a node or a junction in NEC-2 (FND-278) moves by a near-constant step at
//!   every refinement. But a wire can only be refined until its pieces reach the
//!   kernel's limit in radii, so the movement left is that step times the refinements
//!   left ([`drift_over_meshes_left`]). An estimate, not a bound: on 42 decks held out
//!   for it, 2 of 32 such series moved further, neither past its tolerance.
//!
//! One module for the corpus gate (`apps/nec-cli/tests/converged_reference.rs`,
//! which asks whether nec2c has a LIMIT to be quoted, so it takes the tail alone) and
//! for `fnec converge`, which asks how far the user's deck can still move and takes
//! both; a copy in each would be the project's dominant defect.

/// A step under this share of the one before is a contraction with a tail worth
/// pricing. Above it a geometric tail is dearer than what the series then does: over
/// the seven five-mesh series at 0.7 to 1 it overshot every time (FND-523).
pub const CONTRACTING: f64 = 0.7;

/// A step over this multiple of the one before is growing, not drifting.
const GROWING: f64 = 1.3;

/// The last two steps of `values`, absolute, the earlier first. Panics on fewer than
/// three points: two points have no trend.
fn last_steps(values: &[f64]) -> (f64, f64) {
    let n = values.len();
    assert!(n >= 3, "a trend needs three points");
    let (a, b, c) = (values[n - 3], values[n - 2], values[n - 1]);
    ((b - a).abs(), (c - b).abs())
}

/// The ratio of the last two steps of `values`: 0 when the last step is zero,
/// infinite when only the one before is. Panics on fewer than three points.
pub fn step_ratio(values: &[f64]) -> f64 {
    let (d1, d2) = last_steps(values);
    if d2 == 0.0 {
        0.0
    } else {
        d2 / d1
    }
}

/// How far `values` (one axis of a series, refined by `factor` between points,
/// coarsest first) has still to move to its limit: the geometric tail of the last two
/// steps, `d₂ q / (1 − q)`, `q` their ratio but never under `1 / factor`. That is
/// first-order convergence; a faster ratio is an error changing sign, and priced as
/// it stands gives a tail of nothing (X steps 0.1755 then 0.0047 Ω, and 0.0115 next,
/// FND-523). Infinite when the ratio is [`CONTRACTING`] or more: no limit is in sight.
///
/// `print_ulp` widens the last step by one unit in the last place the values were
/// printed to, for a series read from a program's rounded output (nec2c prints
/// five significant digits): the step is a difference of two rounded prints. The
/// ratio is not widened: widened both ways, a series that has settled to within a
/// print of its limit — the loaded dipole's R, 1129.3 / 1129.6 / 1129.7 — reads
/// `r = 1` and an infinite tail, which is the rounding speaking, not the series.
/// Pass `0.0` for values held in full precision.
///
/// Panics on fewer than three points.
pub fn remaining_drift(values: &[f64], factor: f64, print_ulp: f64) -> f64 {
    let (_, d2) = last_steps(values);
    if d2 == 0.0 {
        return print_ulp;
    }
    let r = step_ratio(values);
    if r >= CONTRACTING {
        f64::INFINITY
    } else {
        let q = r.max(1.0 / factor);
        (d2 + print_ulp) * q / (1.0 - q)
    }
}

/// How many more times a mesh can be refined by `factor` before its shortest piece,
/// now `length_to_radius` radii long, is under the thin-wire kernel's limit
/// ([`crate::validate::MIN_LENGTH_TO_RADIUS_RATIO`]). A part of a refinement counts
/// as one, and the least is one: a mesh at the limit has not proved it stopped.
pub fn meshes_left(length_to_radius: f64, factor: f64) -> u32 {
    let span = length_to_radius / crate::validate::MIN_LENGTH_TO_RADIUS_RATIO;
    // The margin keeps an exact power of the factor from rounding up to the next.
    let k = (span.max(1.0).ln() / factor.ln() - 1e-9).ceil();
    (k as u32).max(1)
}

/// How far a series that does not contract can be expected to move over the
/// `meshes_left`: the larger of its last two steps at each. Panics on fewer than
/// three points.
pub fn drift_over_meshes_left(values: &[f64], meshes_left: u32) -> f64 {
    let (d1, d2) = last_steps(values);
    f64::from(meshes_left) * d1.max(d2)
}

/// How a mesh series behaves at its last steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trend {
    /// Contracting: the last step is under [`CONTRACTING`] of the one before, and a
    /// tail can be priced by [`remaining_drift`].
    Settling,
    /// Neither contracting nor shown to be one of the two below.
    NotContracting,
    /// A near-constant step — the last two step ratios both within 0.7–1.3 — the
    /// slow convergence NEC-2 shows at a junction, for which no tail exists and a
    /// gate must carry the step itself (FND-256). Needs four points to tell from
    /// a slow contraction.
    LogDrift,
    /// The steps grow, the last over 1.3 times the one before.
    Diverging,
}

impl Trend {
    /// The word the CLI prints and the JSON carries.
    pub fn label(self) -> &'static str {
        match self {
            Trend::Settling => "settling",
            Trend::NotContracting => "not-contracting",
            Trend::LogDrift => "log-drift",
            Trend::Diverging => "diverging",
        }
    }
}

/// The trend of a series of three points or more, by the ratio of its last two steps,
/// and with four points or more the ratio before it (FND-256). It knows no tolerance:
/// a caller that has one should not call steps far under it diverging (FND-523).
/// Panics on fewer than three points: two meshes show a step, not a trend.
pub fn classify(values: &[f64]) -> Trend {
    let r = step_ratio(values);
    let steady = |q: f64| (CONTRACTING..=GROWING).contains(&q);
    let n = values.len();
    if r < CONTRACTING {
        Trend::Settling
    } else if r > GROWING {
        Trend::Diverging
    } else if n >= 4 && steady(step_ratio(&values[..n - 1])) {
        Trend::LogDrift
    } else {
        Trend::NotContracting
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tail of a cleanly halving series is the geometric remainder, and a
    /// print ulp of zero leaves it alone.
    #[test]
    fn a_halving_series_has_the_geometric_tail() {
        let tail = remaining_drift(&[0.0, 1.0, 1.5], 3.0, 0.0);
        assert!((tail - 0.5).abs() < 1e-12, "{tail}");
        // Widened by a print ulp: (d2 + ulp) r / (1 - r).
        let widened = remaining_drift(&[0.0, 1.0, 1.5], 3.0, 0.1);
        assert!((widened - 0.6).abs() < 1e-12, "{widened}");
        // A series that stopped moving has only the print to price.
        assert_eq!(remaining_drift(&[1.0, 2.0, 2.0], 3.0, 0.3), 0.3);
        assert_eq!(remaining_drift(&[1.0, 2.0, 2.0], 3.0, 0.0), 0.0);
        assert_eq!(remaining_drift(&[2.0, 2.0, 2.0], 3.0, 0.0), 0.0);
    }

    /// Not contracting: no tail, on either side of the threshold.
    #[test]
    fn a_growing_or_constant_step_has_no_tail() {
        assert!(remaining_drift(&[0.0, 1.0, 2.0], 3.0, 0.0).is_infinite());
        assert!(remaining_drift(&[0.0, 1.0, 2.5], 3.0, 0.0).is_infinite());
        assert!(remaining_drift(&[1.0, 1.0, 2.5], 3.0, 0.0).is_infinite());
        assert!(remaining_drift(&[0.0, 1.0, 1.71], 3.0, 0.0).is_infinite());
        let t = remaining_drift(&[0.0, 1.0, 1.69], 3.0, 0.0);
        assert!((t - 0.69 * 0.69 / 0.31).abs() < 1e-9, "{t}");
    }

    /// FND-523: a ratio no first-order series can show prices as first order, by the
    /// series' own refinement factor.
    #[test]
    fn a_step_that_nearly_vanished_is_not_a_tail_of_nothing() {
        let x = [0.0, 0.1755, 0.1755 + 0.0047];
        let t = remaining_drift(&x, 3.0, 0.0);
        assert!((t - 0.0047 / 2.0).abs() < 1e-12, "{t}");
        let t = remaining_drift(&x, 5.0, 0.0);
        assert!((t - 0.0047 / 4.0).abs() < 1e-12, "{t}");
    }

    /// The refinements left, by the kernel's limit of two radii.
    #[test]
    fn the_meshes_left_stop_at_two_radii() {
        assert_eq!(meshes_left(53.0, 3.0), 3); // 17.7, 5.9, 1.96: the third counts
        assert_eq!(meshes_left(54.0, 3.0), 3); // exactly 2 radii at the third
        assert_eq!(meshes_left(55.0, 3.0), 4);
        assert_eq!(meshes_left(55.0, 5.0), 3);
        // At or under the limit, one is still priced.
        assert_eq!(meshes_left(2.0, 3.0), 1);
        assert_eq!(meshes_left(1.0, 3.0), 1);
        // The larger of the two steps at each.
        assert!((drift_over_meshes_left(&[0.0, 0.2, 0.5], 3) - 0.9).abs() < 1e-12);
        assert!((drift_over_meshes_left(&[0.0, 0.5, 0.9], 2) - 1.0).abs() < 1e-12);
    }

    /// Three points never read as a log drift; four can.
    #[test]
    fn the_trend_is_the_ratio_of_the_last_steps() {
        assert_eq!(classify(&[0.0, 1.0, 1.5]), Trend::Settling);
        assert_eq!(classify(&[1.0, 2.0, 2.0]), Trend::Settling);
        assert_eq!(classify(&[0.0, 1.0, 2.0]), Trend::NotContracting);
        assert_eq!(classify(&[0.0, 1.0, 2.5]), Trend::Diverging);
        assert_eq!(classify(&[1.0, 1.0, 2.5]), Trend::Diverging);
        // The same constant step on four points is the junction drift.
        assert_eq!(classify(&[0.0, 1.0, 2.0, 3.0]), Trend::LogDrift);
        assert_eq!(classify(&[0.0, 1.0, 1.5, 1.75]), Trend::Settling);
        assert_eq!(classify(&[0.0, 1.0, 1.5, 2.5]), Trend::Diverging);
        // A contraction that slowed, one step ratio of 0.5 and one of 0.8.
        assert_eq!(classify(&[0.0, 1.0, 1.5, 1.9]), Trend::NotContracting);
    }
}
