// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The current of the linear basis between a free tip and the midpoint of its piece (FND-529).
//!
//! The basis is linear between midpoints and went to zero at a tip in a straight line. A
//! tube's current ends as the square root of the distance: a straight line has too little of
//! it, the tip too little charge, and that was most of what a mesh of common size had left
//! to gain. The unknown stays the piece's midpoint current `I`; toward the tip the current is
//! `I·u(d)/u(h/2)`, with `u` the open tube's own near its end, `d` from it and `h` the piece's
//! length. `u` is one function of `d` in radii while the piece is short against the wavelength
//! (`scripts/tip-current-table.py`).
//!
//! It is drawn as the straight line of before plus what is beyond it, which is zero at the
//! midpoint and at the tip. That share has pieces of its own, shorter and shorter toward the
//! tip, after the wires' in the list every row sums over, so an image, a bend elsewhere and
//! every kind of row take it as they take a wire's piece.

use crate::geometry::Segment;
use crate::hallen_linear::HatColumn;

/// The current `u` of an open tube at `FIRST·2^(i/2)` radii from its end, up to a factor.
/// `python3 scripts/tip-current-table.py --check` holds it to its derivation.
const CURRENT: [f64; 41] = [
    0.399_977_976,
    0.476_239_03,
    0.567_410_846,
    0.676_755_222,
    0.808_590_847,
    0.968_934_542,
    1.166_613_52,
    1.414_944_21,
    1.733_637_55,
    2.150_211_11,
    2.701_189_63,
    3.434_901_61,
    4.416_666_74,
    5.735_814_86,
    7.514_901_62,
    9.922_321_59,
    13.189_761_1,
    17.636_380_7,
    23.702_347,
    31.995_357_7,
    43.355_237_5,
    58.943_675_1,
    80.368_957_4,
    109.859_441,
    150.504_928,
    206.592_675,
    284.075_37,
    391.223_16,
    539.532_498,
    744.993_453,
    1_029.857_5,
    1_425.104_34,
    1_973.885_18,
    2_736.330_76,
    3_796.266_85,
    5_270.596_65,
    7_322.413_18,
    10_179.328_9,
    14_159.105_2,
    19_705.497_8,
    27_438.401_3,
];

/// Where the table starts, in radii.
const FIRST: f64 = 0.125;

/// `u` at `d` radii from the end. Its logarithm is linear in `ln d` between the table's
/// values, which is right to 0.2 %; below them it goes as the root of `d`, and beyond them,
/// 131072 radii out, as between the last two.
pub(crate) fn current(d: f64) -> f64 {
    if d <= FIRST {
        return CURRENT[0] * (d / FIRST).sqrt();
    }
    let t = 2.0 * (d / FIRST).log2();
    let i = (t as usize).min(CURRENT.len() - 2);
    CURRENT[i] * (CURRENT[i + 1] / CURRENT[i]).powf(t - i as f64)
}

/// The drawing ends with the piece that is left inside this many radii of the tip or up to
/// three times as many. Against a drawing by halves to 0.01 radii the impedance of dipoles
/// of 11 to 41 pieces is within 0.04 % on wire of up to 6 mm radius and 0.14 % on 25 mm.
const SMALLEST: f64 = 0.1;

/// A piece of what the current of a tip piece has beyond the straight line.
pub(crate) struct Drawn {
    pub(crate) seg: Segment,
    /// The tip piece it is on.
    pub(crate) piece: usize,
}

/// The pieces that draw the current of the tip pieces `tips`, each `(piece, its tip is its
/// end)`, and their weights, entered in the columns of those pieces.
///
/// Each reaches from its distance from the tip to a third of it, the last ([`SMALLEST`]) to
/// the tip, and is linear between its ends and its midpoint.
pub(crate) fn draw(
    segs: &[Segment],
    tips: impl IntoIterator<Item = (usize, bool)>,
    cols: &mut [HatColumn],
) -> Vec<Drawn> {
    let mut out = Vec::new();
    for (piece, at_end) in tips {
        let s = &segs[piece];
        let half = s.length / 2.0;
        let full = current(half / s.radius);
        let beyond = |d: f64| {
            if d <= 0.0 || d >= half {
                0.0
            } else {
                current(d / s.radius) / full - d / half
            }
        };
        let at = |d: f64| {
            let f = if at_end {
                1.0 - d / s.length
            } else {
                d / s.length
            };
            [0, 1, 2].map(|k| s.start[k] + (s.end[k] - s.start[k]) * f)
        };
        let mut far = half;
        while far > 0.0 {
            let near = if far > 3.0 * SMALLEST * s.radius {
                far / 3.0
            } else {
                0.0
            };
            let mid = (far + near) / 2.0;
            let (from, to) = if at_end { (far, near) } else { (near, far) };
            cols[piece].push((segs.len() + out.len(), [from, mid, to].map(beyond)));
            out.push(Drawn {
                seg: Segment {
                    start: at(from),
                    end: at(to),
                    midpoint: at(mid),
                    length: far - near,
                    ..s.clone()
                },
                piece,
            });
            far = near;
        }
    }
    out
}
