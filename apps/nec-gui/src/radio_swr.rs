// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! What a sweep says about the 50 Ω side of the feed (GUI-CHK-011): the SWR there,
//! directly or through a transformer, where it is lowest and where it is usable.
//!
//! Everything here is a view of impedances already solved. The transformer is
//! ideal and there is no cable: both lose power, and a real one also adds
//! reactance, so the figures describe the antenna and not a whole installation.

use crate::plot::{self, PlotMetric};
use crate::solve::SweepPoint;

/// The impedance of the radio and its cable (Ω).
pub const RADIO_OHM: f64 = 50.0;
/// The SWR up to which a frequency counts as usable.
pub const USABLE_SWR: f64 = 2.0;
/// SWR above this is drawn at it: an infinite one would flatten the rest of the
/// curve against the axis.
pub const SWR_DISPLAY_MAX: f64 = 10.0;
/// With fewer swept points than this inside a usable range, the lowest one can be
/// well above the true minimum, and the summary asks for a smaller step.
const ENOUGH_POINTS: usize = 5;
/// A sweep whose lowest SWR is at its end is told to widen only below this SWR.
/// Above it the antenna does not fit the ratio, and a wider sweep does not help.
const WORTH_WIDENING: f64 = 5.0;
/// Ranges named one by one in the summary.
const MAX_RANGES: usize = 4;

/// The transformer between the antenna and the 50 Ω side, as an impedance ratio
/// with the antenna on the high side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Transformer {
    #[default]
    None,
    To2,
    To4,
    To6,
    To9,
    To49,
    To64,
}

impl Transformer {
    pub const ALL: [Transformer; 7] = [
        Transformer::None,
        Transformer::To2,
        Transformer::To4,
        Transformer::To6,
        Transformer::To9,
        Transformer::To49,
        Transformer::To64,
    ];

    /// Antenna impedance over the impedance on the 50 Ω side.
    pub fn ratio(self) -> u32 {
        match self {
            Transformer::None => 1,
            Transformer::To2 => 2,
            Transformer::To4 => 4,
            Transformer::To6 => 6,
            Transformer::To9 => 9,
            Transformer::To49 => 49,
            Transformer::To64 => 64,
        }
    }

    /// The name in the list and in the session file.
    pub fn label(self) -> String {
        match self {
            Transformer::None => "none".into(),
            t => format!("{}:1 (antenna side high)", t.ratio()),
        }
    }

    /// The transformer a stored label names; none for a label this build does not
    /// know, so that a session of another build still opens.
    pub fn from_label(label: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|t| t.label() == label)
            .unwrap_or_default()
    }

    /// An antenna impedance as the 50 Ω side has it.
    pub fn to_radio(self, z_re: f64, z_im: f64) -> (f64, f64) {
        let n = f64::from(self.ratio());
        (z_re / n, z_im / n)
    }

    /// "SWR at 50 Ω", with the ratio if there is one.
    pub fn swr_name(self) -> String {
        match self {
            Transformer::None => format!("SWR at {RADIO_OHM} Ω"),
            t => format!("SWR at {RADIO_OHM} Ω through {}:1", t.ratio()),
        }
    }
}

impl std::fmt::Display for Transformer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label())
    }
}

/// The SWR on the 50 Ω side for an antenna impedance.
pub fn swr_at_radio(z_re: f64, z_im: f64, t: Transformer) -> f64 {
    let (r, x) = t.to_radio(z_re, z_im);
    plot::swr(r, x, RADIO_OHM)
}

/// The value the sweep chart draws for a point.
pub fn plotted_value(metric: PlotMetric, p: &SweepPoint, t: Transformer) -> f64 {
    match metric {
        PlotMetric::Swr => swr_at_radio(p.z_re, p.z_im, t).min(SWR_DISPLAY_MAX),
        PlotMetric::ZMag => plot::z_mag(p.z_re, p.z_im),
    }
}

/// The title above the sweep chart. |Z| is the antenna's own, whatever the ratio.
pub fn chart_title(metric: PlotMetric, t: Transformer) -> String {
    match metric {
        PlotMetric::Swr => format!("{} vs f (MHz)", t.swr_name()),
        PlotMetric::ZMag => format!("{} vs f (MHz)", metric.label()),
    }
}

fn swr_text(swr: f64) -> String {
    if swr.is_infinite() {
        "∞".into()
    } else if swr > 100.0 {
        "over 100".into()
    } else {
        format!("{swr:.2}")
    }
}

fn z_text(re: f64, im: f64, digits: usize) -> String {
    let sign = if im < 0.0 { "-" } else { "+" };
    format!("{re:.digits$} {sign} j{:.digits$} Ω", im.abs())
}

/// The line that reads out the swept point under the frequency cursor.
pub fn cursor_text(p: &SweepPoint, t: Transformer) -> String {
    let mut s = format!(
        "cursor: {:.3} MHz   Z = {}   |Z| = {:.1} Ω   {} = {}",
        p.freq_mhz,
        z_text(p.z_re, p.z_im, 2),
        plot::z_mag(p.z_re, p.z_im),
        t.swr_name(),
        swr_text(swr_at_radio(p.z_re, p.z_im, t)),
    );
    if t != Transformer::None {
        let (r, x) = t.to_radio(p.z_re, p.z_im);
        s.push_str(&format!("   50 Ω side: {}", z_text(r, x, 2)));
    }
    s
}

/// Where the SWR is [`USABLE_SWR`] or less, in MHz.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UsableRange {
    pub low: f64,
    pub high: f64,
    /// The range reaches the first (last) swept point, so it may go on beyond it.
    pub open_low: bool,
    pub open_high: bool,
    /// Swept points inside.
    pub points: usize,
}

/// Where the straight line from `a` to `b` in the impedance plane is inside the
/// circle SWR = [`USABLE_SWR`]: the two parameters along it, 0 at `a` and 1 at `b`.
///
/// Impedances of one SWR or less fill a disc, so a line enters it and leaves it
/// at most once.
fn through_the_circle(a: (f64, f64), b: (f64, f64)) -> Option<(f64, f64)> {
    let centre = RADIO_OHM * (USABLE_SWR + 1.0 / USABLE_SWR) / 2.0;
    let radius = RADIO_OHM * (USABLE_SWR - 1.0 / USABLE_SWR) / 2.0;
    let (ax, ay) = (a.0 - centre, a.1);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (aa, bb) = (dx * dx + dy * dy, ax * dx + ay * dy);
    let root = (bb * bb - aa * (ax * ax + ay * ay - radius * radius)).sqrt();
    // NaN for a line that misses the disc, or an impedance that is not a number.
    (root > 0.0 && aa > 0.0).then(|| ((-bb - root) / aa, (-bb + root) / aa))
}

/// The usable ranges of a sweep in order of frequency, and the pairs of swept
/// neighbours with a dip that may hide between them.
///
/// Between two swept points the impedance is taken as a straight line. The SWR is
/// not: it has a kink at a match.
pub fn usable_ranges(points: &[SweepPoint], t: Transformer) -> (Vec<UsableRange>, Vec<(f64, f64)>) {
    let z = |i: usize| t.to_radio(points[i].z_re, points[i].z_im);
    let inside = |i: usize| swr_at_radio(points[i].z_re, points[i].z_im, t) <= USABLE_SWR;
    let between = |i: usize, s: f64| {
        let (a, b) = (points[i].freq_mhz, points[i + 1].freq_mhz);
        a + s.clamp(0.0, 1.0) * (b - a)
    };
    let (mut ranges, mut hidden) = (Vec::<UsableRange>::new(), Vec::new());
    for i in 0..points.len() {
        let f = points[i].freq_mhz;
        let was_inside = i > 0 && inside(i - 1);
        if inside(i) {
            if !was_inside {
                // An edge next to a point that is no number is the point itself.
                let low = (i > 0)
                    .then(|| through_the_circle(z(i - 1), z(i)))
                    .flatten()
                    .map_or(f, |(enter, _)| between(i - 1, enter));
                ranges.push(UsableRange {
                    low,
                    high: f,
                    open_low: i == 0,
                    open_high: false,
                    points: 0,
                });
            }
            let r = ranges.last_mut().expect("a range is open");
            r.high = f;
            r.points += 1;
            r.open_high = i + 1 == points.len();
        } else if i > 0 {
            let line = through_the_circle(z(i - 1), z(i));
            if was_inside {
                if let (Some(r), Some((_, leave))) = (ranges.last_mut(), line) {
                    r.high = between(i - 1, leave);
                }
            } else if line.is_some_and(|(enter, leave)| enter > 0.0 && leave < 1.0) {
                hidden.push((points[i - 1].freq_mhz, f));
            }
        }
    }
    (ranges, hidden)
}

fn range_text(r: &UsableRange) -> String {
    let khz = (r.high - r.low) * 1000.0;
    let digits = usize::from(khz < 9.95);
    let from = if r.open_low { "from below " } else { "" };
    let to = if r.open_high { "above " } else { "" };
    let least = if r.open_low || r.open_high {
        "at least "
    } else {
        ""
    };
    format!(
        "{from}{:.3} to {to}{:.3} MHz ({least}{khz:.digits$} kHz)",
        r.low, r.high
    )
}

/// What the sweep says about the 50 Ω side, one sentence a line. Empty without
/// points. `stopped` is for a sweep that failed after the last of them.
pub fn summary(points: &[SweepPoint], t: Transformer, stopped: bool) -> Vec<String> {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return Vec::new();
    };
    let feeds = points.iter().map(|p| p.feeds.len()).max().unwrap_or(0);
    // The range first: the fields above may say another by now.
    let mut lines = vec![format!(
        "Swept {:.3} to {:.3} MHz, {} point{}{}{}. {}, {}.",
        first.freq_mhz,
        last.freq_mhz,
        points.len(),
        if points.len() == 1 { "" } else { "s" },
        if feeds > 1 {
            format!(", feed 1 of {feeds}")
        } else {
            String::new()
        },
        if stopped {
            "; the sweep stopped there"
        } else {
            ""
        },
        t.swr_name(),
        if t == Transformer::None {
            "no cable loss"
        } else {
            "ideal transformer, no cable loss"
        },
    )];

    let swr: Vec<f64> = points
        .iter()
        .map(|p| swr_at_radio(p.z_re, p.z_im, t))
        .collect();
    let lowest = (0..points.len())
        .filter(|&i| swr[i].is_finite())
        .min_by(|&a, &b| swr[a].total_cmp(&swr[b]));
    let Some(best) = lowest else {
        lines.push("The SWR is infinite at every swept point.".into());
        return lines;
    };
    lines.push(format!(
        "Lowest swept SWR: {} at {:.3} MHz (antenna {}).",
        swr_text(swr[best]),
        points[best].freq_mhz,
        z_text(points[best].z_re, points[best].z_im, 1),
    ));
    if points.len() == 1 {
        return lines;
    }

    let (ranges, hidden) = usable_ranges(points, t);
    if ranges.is_empty() {
        lines.push(format!("No swept point has SWR {USABLE_SWR} or less."));
    } else {
        let mut named: Vec<String> = ranges.iter().take(MAX_RANGES).map(range_text).collect();
        if ranges.len() > MAX_RANGES {
            named.push(format!("and {} more", ranges.len() - MAX_RANGES));
        }
        lines.push(format!("SWR {USABLE_SWR} or less: {}.", named.join(", ")));
    }
    if ranges.iter().any(|r| r.points < ENOUGH_POINTS) {
        lines.push("Few swept points in the dip: a smaller step gives better figures.".into());
    }
    if let Some((a, b)) = hidden.first() {
        lines.push(format!(
            "A dip may lie between {a:.3} and {b:.3} MHz: use a smaller step."
        ));
    }
    if (best == 0 || best + 1 == points.len()) && swr[best] < WORTH_WIDENING {
        lines.push(
            "The lowest point is at the end of the sweep: the dip may lie beyond it. Try Wider."
                .into(),
        );
    }
    lines
}
