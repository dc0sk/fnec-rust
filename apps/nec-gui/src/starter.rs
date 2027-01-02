// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! A new antenna from its type, band and height (GUI-CHK-012).
//!
//! Each type has one length, as a part of the wavelength at the middle of the
//! band, found with this program's own solver so that the lowest SWR falls within
//! about 2.5 % of the middle, from 160 m to 2 m, with 1.6 mm wire, in free space
//! and over average soil. It is a start: soil, height and wire move the dip, and
//! a real antenna is cut to length.

use crate::bands::Band;
use crate::radio_swr::Transformer;

/// Wire radius of every built antenna (m).
const RADIUS_M: f64 = 0.0008;
/// A level wire lower than this is refused: under it the lowest bands earn the
/// solver's own warning about the ground model.
const LEVEL_MIN_M: f64 = 1.0;
/// Ends of an inverted V stay out of reach from the ground.
const V_END_MIN_M: f64 = 1.5;
const RADIAL_END_MIN_M: f64 = 0.5;
const LOOP_SIDE_MIN_M: f64 = 1.0;
/// Taller than any mast, and short of numbers that make the picture useless.
const HEIGHT_MAX_M: f64 = 500.0;
/// A level wire lower than this part of a wavelength is detuned by the soil.
const LOW_WAVELENGTHS: f64 = 0.02;

/// Total length of the dipole in wavelengths.
const DIPOLE: f64 = 0.483;
/// Both legs of the inverted V together.
const INVERTED_V: f64 = 0.487;
/// The radiator of the vertical, and each radial.
const VERTICAL: f64 = 0.239;
/// The long side of the end-fed wire, from the feed.
const END_FED: f64 = 0.470;
/// Its counterpoise, from the feed the other way.
const COUNTERPOISE: f64 = 0.05;
/// The wire that carries its source, centred on the feed point. The impedance at
/// the end of a half wave follows the distance from source to joint, so the
/// source sits ON the joint: in a segment beside it, the answer moved with the
/// number of segments.
const END_FED_FEED: f64 = 0.01;
/// Once round the delta loop.
const DELTA_LOOP: f64 = 1.06;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Dipole,
    InvertedV,
    Vertical,
    EndFed,
    DeltaLoop,
}

impl Kind {
    pub const ALL: [Kind; 5] = [
        Kind::Dipole,
        Kind::InvertedV,
        Kind::Vertical,
        Kind::EndFed,
        Kind::DeltaLoop,
    ];

    /// The name in the list and in the session file.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Dipole => "Dipole",
            Kind::InvertedV => "Inverted V",
            Kind::Vertical => "Vertical with 4 radials",
            Kind::EndFed => "End-fed half wave",
            Kind::DeltaLoop => "Delta loop",
        }
    }

    /// What the height is the height of.
    pub fn height_of(self) -> &'static str {
        match self {
            Kind::Dipole | Kind::EndFed => "of the wire",
            Kind::InvertedV | Kind::DeltaLoop => "of the top",
            Kind::Vertical => "of the feed",
        }
    }

    /// The transformer such an antenna is fed through.
    pub fn transformer(self) -> Transformer {
        match self {
            Kind::EndFed => Transformer::To49,
            Kind::DeltaLoop => Transformer::To2,
            _ => Transformer::None,
        }
    }

    /// The kind a stored label names, or the default.
    pub fn from_label(label: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|k| k.label() == label)
            .unwrap_or_default()
    }
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Soil {
    #[default]
    Average,
    FreeSpace,
}

impl Soil {
    pub const ALL: [Soil; 2] = [Soil::Average, Soil::FreeSpace];

    pub fn label(self) -> &'static str {
        match self {
            Soil::Average => "average soil",
            Soil::FreeSpace => "free space",
        }
    }

    /// The soil a stored label names, or the default.
    pub fn from_label(label: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.label() == label)
            .unwrap_or_default()
    }
}

impl std::fmt::Display for Soil {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// The choices of the form.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub kind: Kind,
    pub band: Band,
    /// As typed, in metres.
    pub height: String,
    pub soil: Soil,
    /// Length of the wires that set the frequency, over the type's own: 1 until
    /// the antenna is trimmed.
    pub trim: f64,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            kind: Kind::default(),
            band: Band::from_label("20 m"),
            height: "10".into(),
            soil: Soil::default(),
            trim: 1.0,
        }
    }
}

/// An antenna ready for the editor.
#[derive(Debug, Clone, PartialEq)]
pub struct Built {
    /// The NEC deck.
    pub deck: String,
    /// What it is, with the lengths to cut.
    pub summary: String,
}

type Point = [f64; 3];

/// The wires and the sentence about them, for a height already known to fit.
struct Wires {
    /// Segments, start and end; the tag is the place in the list, from 1.
    wires: Vec<(usize, Point, Point)>,
    /// Tag and segment of the source.
    feed: (usize, usize),
    text: String,
}

impl Choice {
    /// Length of the wire that sets the frequency (m), with the trim.
    pub fn main_length(&self) -> f64 {
        main_length(self.kind, self.wavelength()) * self.trim
    }

    fn wavelength(&self) -> f64 {
        nec_model::constants::C0 / (self.band.centre() * 1e6)
    }

    /// The antenna, or why there is none in words for the user.
    pub fn build(&self) -> Result<Built, String> {
        let height: f64 = self
            .height
            .trim()
            .replace(',', ".")
            .parse()
            .ok()
            .filter(|h: &f64| h.is_finite())
            .ok_or("Type the height in metres, for example 10.")?;
        if height > HEIGHT_MAX_M {
            return Err(format!("The height can be at most {HEIGHT_MAX_M} m."));
        }
        let freq = self.band.centre();
        let wavelength = self.wavelength();
        let needed = needed_height(self.kind, wavelength, self.trim);
        if height < needed {
            return Err(format!(
                "{} for {} needs a height of at least {needed:.2} m ({}).",
                self.kind.label(),
                self.band.label,
                self.kind.height_of(),
            ));
        }
        let w = wires(self.kind, wavelength, height, self.trim);
        let mut summary = format!("{} for {}: {}", self.kind, self.band, w.text);
        // Only a level wire can be this low: the others need more height.
        if self.soil == Soil::Average && height < LOW_WAVELENGTHS * wavelength {
            summary.push_str(" So low over soil the dip moves: expect to change the length.");
        }
        // At the ends of the range of bands the end of a half wave is far from
        // 50 Ω times 49.
        if self.kind == Kind::EndFed && matches!(self.band.label, "160 m" | "2 m") {
            summary.push_str(" On this band the SWR can stay a little above 2 through 49:1.");
        }
        let mut deck = format!(
            "CM {} for {}, {height} m high, {}\nCM {}\nCE\n",
            self.kind, self.band, self.soil, w.text
        );
        for (i, (segments, a, b)) in w.wires.iter().enumerate() {
            let p = |v: &Point| format!("{:.4} {:.4} {:.4}", v[0] + 0.0, v[1] + 0.0, v[2] + 0.0);
            deck.push_str(&format!(
                "GW {} {segments} {} {} {RADIUS_M}\n",
                i + 1,
                p(a),
                p(b)
            ));
        }
        deck.push_str("GE 0\n");
        if self.soil == Soil::Average {
            deck.push_str("GN 2 0 0 0 13 0.005\n");
        }
        let (tag, segment) = w.feed;
        deck.push_str(&format!(
            "EX 0 {tag} {segment} 0 1 0\nFR 0 1 0 0 {freq} 0\nEN\n"
        ));
        Ok(Built { deck, summary })
    }
}

/// The length that sets the frequency, before a trim: the whole dipole, a leg of
/// the V, the upright and each radial, the long end-fed wire, once round the loop.
fn main_length(kind: Kind, wavelength: f64) -> f64 {
    match kind {
        Kind::Dipole => DIPOLE * wavelength,
        Kind::InvertedV => INVERTED_V * wavelength / 2.0,
        Kind::Vertical => VERTICAL * wavelength,
        Kind::EndFed => END_FED * wavelength,
        Kind::DeltaLoop => DELTA_LOOP * wavelength,
    }
}

/// The lowest height that fits, rounded up to a centimetre.
fn needed_height(kind: Kind, wavelength: f64, trim: f64) -> f64 {
    let wavelength = trim * wavelength;
    let m = match kind {
        Kind::Dipole | Kind::EndFed => LEVEL_MIN_M,
        Kind::InvertedV => v_drop(INVERTED_V * wavelength / 2.0) + V_END_MIN_M,
        Kind::Vertical => radial_reach(VERTICAL * wavelength) + RADIAL_END_MIN_M,
        Kind::DeltaLoop => loop_height(DELTA_LOOP * wavelength / 3.0) + LOOP_SIDE_MIN_M,
    };
    (m * 100.0).ceil() / 100.0
}

/// How far the end of a leg 30° below level lies under the top.
fn v_drop(leg: f64) -> f64 {
    leg * 30f64.to_radians().sin()
}

/// How far a radial 45° below level reaches out, and down.
fn radial_reach(radial: f64) -> f64 {
    radial * std::f64::consts::FRAC_1_SQRT_2
}

/// Height of a triangle with three equal sides.
fn loop_height(side: f64) -> f64 {
    side * 60f64.to_radians().sin()
}

fn wires(kind: Kind, wavelength: f64, h: f64, trim: f64) -> Wires {
    let l = main_length(kind, wavelength) * trim;
    match kind {
        Kind::Dipole => Wires {
            wires: vec![(21, [-l / 2.0, 0.0, h], [l / 2.0, 0.0, h])],
            feed: (1, 11),
            text: format!("one wire of {l:.2} m, fed in the middle."),
        },
        Kind::InvertedV => {
            let leg = l;
            let (x, z) = (leg * 30f64.to_radians().cos(), h - v_drop(leg));
            let top = [0.0, 0.0, h];
            Wires {
                wires: vec![(11, [-x, 0.0, z], top), (11, top, [x, 0.0, z])],
                feed: (2, 1),
                text: format!(
                    "two legs of {leg:.2} m, 30° below level, fed at the top; the ends are {z:.2} m up."
                ),
            }
        }
        Kind::Vertical => {
            let r = radial_reach(l);
            let base = [0.0, 0.0, h];
            let mut wires = vec![(11, base, [0.0, 0.0, h + l])];
            for (x, y) in [(r, 0.0), (0.0, r), (-r, 0.0), (0.0, -r)] {
                wires.push((11, base, [x, y, h - r]));
            }
            Wires {
                wires,
                feed: (1, 1),
                text: format!(
                    "an upright of {l:.2} m and four radials of {l:.2} m, 45° below level; \
                     the top is {:.2} m up.",
                    h + l
                ),
            }
        }
        Kind::EndFed => {
            // The counterpoise and the feed hardly count, and stay.
            let (long, short) = (l, COUNTERPOISE * wavelength);
            let half_feed = END_FED_FEED * wavelength / 2.0;
            let (a, b) = ([-half_feed, 0.0, h], [half_feed, 0.0, h]);
            Wires {
                wires: vec![(1, a, b), (41, b, [long, 0.0, h]), (5, a, [-short, 0.0, h])],
                feed: (1, 1),
                text: format!(
                    "a wire of {long:.2} m and a counterpoise of {short:.2} m the other way, \
                     fed between them through 49:1."
                ),
            }
        }
        Kind::DeltaLoop => {
            let side = l / 3.0;
            let low = h - loop_height(side);
            let (left, right, top) = (
                [-side / 2.0, 0.0, low],
                [side / 2.0, 0.0, low],
                [0.0, 0.0, h],
            );
            Wires {
                wires: vec![(15, left, right), (15, right, top), (15, top, left)],
                feed: (1, 8),
                text: format!(
                    "{:.2} m of wire in three sides of {side:.2} m, point up, fed in the middle \
                     of the level side through 2:1; that side is {low:.2} m up.",
                    3.0 * side
                ),
            }
        }
    }
}
