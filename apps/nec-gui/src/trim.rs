// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! How much to cut to move the lowest SWR to another frequency (GUI-CHK-014).
//!
//! One rule: the frequency goes as one over the length. Applied once to the
//! antennas of [`crate::starter`], it left less than 5 % of the wanted move in
//! nearly every case from 160 m to 10 m, and up to 9 % for a V or a loop just off
//! the ground. It needs every wire that sets the frequency to change alike: with
//! the upright of a vertical cut and its radials left, a quarter of the move is
//! missing.

use crate::radio_swr::{swr_at_radio, Transformer};
use crate::solve::SweepPoint;
use crate::starter::{Choice, Kind};

/// Longer moves than this part are refused, in one step and in all.
pub const MAX_CHANGE: f64 = 0.10;
/// Closer than this is not worth a cut: it is 7 kHz on 20 m.
const CLOSE: f64 = 0.0005;

/// A frequency as typed, in MHz; a decimal comma counts.
pub fn parse_mhz(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse()
        .ok()
        .filter(|f: &f64| f.is_finite() && *f > 0.0)
}

/// The swept frequency with the lowest SWR on the 50 Ω side. `None` if that is the
/// first or the last one: the lowest SWR is then outside the sweep.
pub fn lowest(points: &[SweepPoint], t: Transformer) -> Option<f64> {
    let (i, _) = points
        .iter()
        .map(|p| swr_at_radio(p.z_re, p.z_im, t))
        .enumerate()
        .filter(|(_, s)| s.is_finite())
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    (i > 0 && i + 1 < points.len()).then(|| points[i].freq_mhz)
}

/// New length over old for a move of the lowest SWR from `is` to `wanted` (MHz);
/// `None` when it is there already.
pub fn factor(is: f64, wanted: f64) -> Result<Option<f64>, String> {
    let f = is / wanted;
    if (f - 1.0).abs() > MAX_CHANGE {
        return Err(format!(
            "{is:.3} to {wanted:.3} MHz is too far for a trim: build the antenna for that frequency."
        ));
    }
    Ok(((f - 1.0).abs() >= CLOSE).then_some(f))
}

/// What to do to the wires of `choice`, without a full stop: "Cut 5.6 cm off each
/// end of the wire".
pub fn work(choice: &Choice, factor: f64) -> String {
    let length = choice.main_length();
    // A dipole has its change at two ends, a loop in three sides.
    let (parts, place) = match choice.kind {
        Kind::Dipole => (2.0, "each end of the wire"),
        Kind::InvertedV => (1.0, "the end of each leg"),
        Kind::Vertical => (1.0, "the upright and each radial"),
        Kind::EndFed => (1.0, "the far end of the long wire"),
        Kind::DeltaLoop => (3.0, "each side of the loop"),
    };
    let cm = length * (factor - 1.0).abs() / parts * 100.0;
    if factor < 1.0 {
        format!("Cut {cm:.1} cm off {place}")
    } else {
        format!("Add {cm:.1} cm to {place}")
    }
}
