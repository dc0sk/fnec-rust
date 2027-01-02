// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Sweep ranges of the amateur bands, and widening a range (GUI-CHK-011).
//!
//! The edges are the widest of the three ITU regions, so that the range covers
//! the user's band wherever they are. They are sweep ranges, not permission to
//! transmit: what may be used is in the user's licence.

/// One amateur band as a sweep range, in MHz.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    /// The name on the button, in metres.
    pub label: &'static str,
    pub start: f64,
    pub end: f64,
    /// 41 to 101 points from edge to edge. The lowest bands take the finest step
    /// for their frequency: shortened antennas are narrowest there.
    pub step: f64,
}

impl Band {
    /// The middle of the band (MHz), to the kilohertz.
    pub fn centre(&self) -> f64 {
        ((self.start + self.end) / 2.0 * 1000.0).round() / 1000.0
    }

    /// The band a stored label names, or 20 m.
    pub fn from_label(label: &str) -> Self {
        BANDS
            .into_iter()
            .find(|b| b.label == label)
            .unwrap_or(BANDS[5])
    }
}

impl std::fmt::Display for Band {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label)
    }
}

const fn band(label: &'static str, start: f64, end: f64, step: f64) -> Band {
    Band {
        label,
        start,
        end,
        step,
    }
}

/// The bands the Sweep tab offers, in order of frequency.
pub const BANDS: [Band; 12] = [
    band("160 m", 1.8, 2.0, 0.002),
    band("80 m", 3.5, 4.0, 0.005),
    band("60 m", 5.25, 5.45, 0.005),
    band("40 m", 7.0, 7.3, 0.005),
    band("30 m", 10.1, 10.15, 0.001),
    band("20 m", 14.0, 14.35, 0.005),
    band("17 m", 18.068, 18.168, 0.002),
    band("15 m", 21.0, 21.45, 0.01),
    band("12 m", 24.89, 24.99, 0.002),
    band("10 m", 28.0, 29.7, 0.025),
    band("6 m", 50.0, 54.0, 0.1),
    band("2 m", 144.0, 148.0, 0.1),
];

/// Digits after the decimal point in the shortest text of `v`.
fn decimals(v: f64) -> usize {
    format!("{v}").split_once('.').map_or(0, |(_, d)| d.len())
}

/// Twice the span round the same centre at twice the step, so the same number of
/// points: `(start, end, step)`. `None` for a range of one point, which has no
/// span to double.
///
/// A range that would begin at or below zero begins at its new step instead (or
/// stays where it began, if that is lower) and keeps its doubled span, so it
/// still covers the old range. The results are rounded to the decimals the inputs
/// were written with, plus the one that halving can add: they go into text
/// fields, where `13.825000000000001` would be read as a mistake.
pub fn widen(start: f64, end: f64, step: f64) -> Option<(f64, f64, f64)> {
    let span = end - start;
    if span <= 0.0 || !span.is_finite() {
        return None;
    }
    let digits = (decimals(start).max(decimals(end)).max(decimals(step)) + 1).min(15);
    let round = |v: f64| format!("{v:.digits$}").parse::<f64>().unwrap_or(v);
    let new_step = round(2.0 * step);
    let centred = round(start - span / 2.0);
    let new_start = if centred > 0.0 {
        centred
    } else {
        new_step.min(start)
    };
    Some((new_start, round(new_start + 2.0 * span), new_step))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nec_solver::linear_range_len;

    #[test]
    fn every_band_is_a_range_the_sweep_runs_to_its_end() {
        for b in BANDS {
            let n = linear_range_len(b.start, b.end, b.step).expect(b.label);
            assert!((41..=101).contains(&n), "{}: {n} points", b.label);
            let last = b.start + (n - 1) as f64 * b.step;
            assert!((last - b.end).abs() < 1e-9, "{} ends at {last}", b.label);
        }
        assert!(BANDS.windows(2).all(|w| w[0].end < w[1].start));
    }

    /// The label in metres is the wavelength of the band, roughly: a label on the
    /// wrong row is out by the ratio of two bands.
    #[test]
    fn every_label_names_its_own_band() {
        for b in BANDS {
            let metres: f64 = b.label.trim_end_matches(" m").parse().expect(b.label);
            let wavelength = 299.792458 / (0.5 * (b.start + b.end));
            let off = wavelength / metres;
            assert!((0.91..=1.10).contains(&off), "{}: {wavelength} m", b.label);
        }
    }

    #[test]
    fn widening_doubles_the_span_in_clean_decimals_and_keeps_the_points() {
        assert_eq!(widen(14.0, 14.35, 0.005), Some((13.825, 14.525, 0.01)));
        assert_eq!(widen(18.068, 18.168, 0.002), Some((18.018, 18.218, 0.004)));
        for b in BANDS {
            let n = linear_range_len(b.start, b.end, b.step).unwrap();
            let (mut s, mut e, mut d) = (b.start, b.end, b.step);
            for _ in 0..6 {
                let (s2, e2, d2) = widen(s, e, d).expect(b.label);
                assert!(s2 > 0.0 && s2 <= s && e2 >= e, "{}: {s2} to {e2}", b.label);
                assert_eq!(linear_range_len(s2, e2, d2), Ok(n), "{}", b.label);
                for v in [s2, e2, d2] {
                    assert!(format!("{v}").len() <= 9, "{}: {v}", b.label);
                }
                (s, e, d) = (s2, e2, d2);
            }
        }
    }

    /// Below zero the range moves up and still covers what it covered.
    #[test]
    fn widening_at_zero_moves_the_range_up() {
        assert_eq!(widen(1.0, 4.0, 0.1), Some((0.2, 6.2, 0.2)));
        // The old start is below the new step: it stays.
        assert_eq!(widen(0.05, 4.05, 0.1), Some((0.05, 8.05, 0.2)));
    }

    #[test]
    fn one_point_or_a_backward_range_cannot_be_widened() {
        assert_eq!(widen(14.2, 14.2, 0.1), None);
        assert_eq!(widen(14.2, 14.0, 0.1), None);
        assert_eq!(widen(f64::NAN, 14.0, 0.1), None);
    }
}
