// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The surface wave of a real ground inside the solve (FND-526).
//!
//! The simpler ground model (`rcm`) images every piece with one reflection coefficient. What the
//! ground reflects beyond that is a voltage across each piece, `−Σ_k D_mk·I_k`: a series load
//! with a mutual part ([`GroundReaction`]). It enters the linear basis's system as a load does
//! ([`crate::hallen_linear::LinearRoute::couple`]), so the current answers to it, and feeds,
//! ports, loads and current sources need no code of their own.
//!
//! The correction after the solve ([`crate::sommerfeld::price_correction`]) keeps the current
//! of the simpler ground: it is the first order of this. A 1 λ wire 0.012 λ up reads
//! −2717 + j2235 Ω there and 1023 − j1303 here, for nec2c's 1062 − j1385 (on nine
//! times the mesh).

use crate::geometry::{GroundModel, Segment};
use crate::sommerfeld::{GroundDifference, NonFiniteCorrection};
use num_complex::Complex64;

/// The longest a segment may be, in heights of its midpoint. The current is taken as level
/// along a segment here; that costs 1.1 % of the impedance on a level wire at 4.6 heights and
/// 2.5 % at 5.9, against nec2c on nine times the mesh.
pub const MAX_SEGMENT_TO_HEIGHT: f64 = 5.0;

/// A cut of a segment is at most this many of its own heights long ([`cuts`]).
///
/// Its own, not the segment's: sized by the segment's midpoint, the cuts at the low end of a
/// sloping segment were far longer than their height, and a 40 m loop with a corner 5 cm up
/// read 93 − j3 Ω for nec2c's 109 − j88 (FND-571).
///
/// A row of `D` cancels to a thirtieth of its diagonal, so every pair of segments must be cut
/// alike: with the cut chosen by the pair's distance, radials 5 cm up read worse than without
/// the surface wave. One cut a segment is 20 Ω off at 1.2 heights and right to 0.8.
const CUT_TO_HEIGHT: f64 = 0.5;

/// Why a deck is not solved with the surface wave.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SurfaceWaveRefusal {
    /// Free space or a perfect conductor: there is none.
    NoFiniteGround,
    /// A wire touches the ground or is below it.
    TouchesGround { tag: u32, segment: u32 },
    /// A segment is longer than [`MAX_SEGMENT_TO_HEIGHT`] heights: the worst of them.
    Unresolved {
        tag: u32,
        segment: u32,
        length: f64,
        height: f64,
    },
    /// The pulse basis was asked for: it only has the correction after the solve.
    PulseBasis,
    /// The ground is beyond the range of the arithmetic (FND-416).
    NonFinite(NonFiniteCorrection),
}

impl std::fmt::Display for SurfaceWaveRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoFiniteGround => write!(f, "there is no real ground (`GN 0` or `GN 2`)"),
            Self::TouchesGround { tag, segment } => write!(
                f,
                "tag {tag} segment {segment} touches the ground or is below it"
            ),
            Self::Unresolved {
                tag,
                segment,
                length,
                height,
            } => write!(
                f,
                "tag {tag} segment {segment} is {length:.4} m long and {height:.4} m up, over \
                 {MAX_SEGMENT_TO_HEIGHT} times its height; use more segments"
            ),
            Self::PulseBasis => write!(f, "the pulse basis cannot have it in the solve"),
            Self::NonFinite(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for SurfaceWaveRefusal {}

/// What a solve takes of the field a real ground reflects. Without a real ground there is
/// nothing to choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReflectedField {
    /// The image times one reflection coefficient.
    ScalarImage,
    /// The whole field, the surface wave included (FND-526). In the linear basis only.
    SurfaceWave,
}

/// How the ground of a `GN 0` or `GN 2` deck is asked to be solved: `--ground-solver`, the
/// bindings' `ground_solver`, a worker task's `ground_model`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroundSolver {
    /// The image times one reflection coefficient.
    Rcm,
    /// The surface wave too.
    Sommerfeld,
}

impl GroundSolver {
    /// The values a user may write.
    pub const FLAG_ALTERNATION: &'static str = "rcm|sommerfeld";

    /// `rcm` or `sommerfeld`.
    pub fn from_flag(s: &str) -> Option<Self> {
        match s {
            "rcm" => Some(Self::Rcm),
            "sommerfeld" => Some(Self::Sommerfeld),
            _ => None,
        }
    }

    /// What a Hallén solve in `basis` takes when the user asked for `asked`. The one place
    /// the default is decided: it goes with the basis, so no caller can hold it without one.
    ///
    /// The surface wave in the linear basis, whose solve has it. The pulse basis can only
    /// correct a solved impedance by it, and the currents would not be those of the
    /// impedance: there it is the reflection coefficient.
    pub fn or_default(asked: Option<Self>, basis: crate::HallenBasis) -> Self {
        asked.unwrap_or(match basis {
            crate::HallenBasis::Linear => Self::Sommerfeld,
            crate::HallenBasis::Pulse => Self::Rcm,
        })
    }
}

/// The ground a Hallén solve answers over.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GroundSolved {
    /// Free space or a perfect conductor.
    NoRealGround,
    /// The reflection coefficient, as asked.
    Rcm,
    /// With the surface wave in the solve, and what that is not confirmed at.
    SurfaceWave(SurfaceWaveLimits),
    /// The surface wave was to be had and these segments cannot take it
    /// ([`SurfaceWaveRefusal::Unresolved`]): the reflection coefficient.
    Declined(SurfaceWaveRefusal),
}

impl GroundSolved {
    /// What `asked` comes to for these segments in `basis`. The pulse basis has no surface
    /// wave in its solve and answers over the reflection coefficient. A wire on or below the
    /// ground, which every frontend refuses before a solve, is left to the solve to refuse.
    pub fn plan(
        asked: GroundSolver,
        basis: crate::HallenBasis,
        segs: &[Segment],
        ground: &GroundModel,
        freq_hz: f64,
    ) -> Self {
        if !matches!(ground, GroundModel::SimpleFiniteGround { .. }) {
            return Self::NoRealGround;
        }
        if asked == GroundSolver::Rcm || basis == crate::HallenBasis::Pulse {
            return Self::Rcm;
        }
        match surface_wave_ground(segs, ground) {
            Ok(g) => Self::SurfaceWave(SurfaceWaveLimits::of(segs, g, freq_hz)),
            Err(e @ SurfaceWaveRefusal::Unresolved { .. }) => Self::Declined(e),
            Err(_) => Self::SurfaceWave(SurfaceWaveLimits::default()),
        }
    }

    /// The name a result carries, or `None` where there is no real ground.
    pub fn label(&self) -> Option<&'static str> {
        match self {
            Self::NoRealGround => None,
            Self::Rcm => Some("rcm"),
            Self::SurfaceWave(_) => Some("sommerfeld-applied"),
            Self::Declined(_) => Some("sommerfeld-declined-resolution"),
        }
    }

    /// What the user is told of it. `mpie` is how the frontend's user reaches the MPIE, and
    /// `highest_hz` the run's highest frequency, whose wavelength the mesh must resolve too.
    pub fn caveats(&self, segs: &[Segment], highest_hz: f64, mpie: Option<&str>) -> Vec<String> {
        match self {
            Self::NoRealGround | Self::Rcm => Vec::new(),
            Self::SurfaceWave(limits) => limits.caveats(),
            Self::Declined(e) => vec![declined_caveat(e, Some((segs, highest_hz)), mpie)],
        }
    }
}

/// What a solve without the surface wave says, which `why` kept out of it. With the run's
/// mesh and highest frequency it names the segments that would take it.
pub fn declined_caveat(
    why: &SurfaceWaveRefusal,
    mesh: Option<(&[Segment], f64)>,
    mpie: Option<&str>,
) -> String {
    let mpie = mpie
        .map(|m| format!("; or {m}, which takes it at this mesh"))
        .unwrap_or_default();
    let what = match *why {
        SurfaceWaveRefusal::Unresolved {
            tag,
            segment,
            length,
            height,
        } => format!(
            "tag {tag} segment {segment} is {length:.4} m long and {height:.4} m up, \
                         more than {MAX_SEGMENT_TO_HEIGHT} times its height"
        ),
        _ => why.to_string(),
    };
    let advice = match mesh {
        Some((segs, highest_hz)) => remesh_advice(segs, highest_hz),
        None => "Use more segments there".to_string(),
    };
    format!(
        "solved by the ground's reflection coefficient alone, without its surface \
                     wave, which is far off for a wire this low: {what}. {advice}{mpie}"
    )
}

/// How many tags [`remesh_advice`] names for one count, and how many counts.
const NAMED: usize = 6;

/// The segments every wire over [`MAX_SEGMENT_TO_HEIGHT`] needs, by tag; tags that need the
/// same, a ground plane's radials or the copies of a `GM` card, together.
fn remesh_advice(segs: &[Segment], highest_hz: f64) -> String {
    let coarse = |s: &Segment| s.length > MAX_SEGMENT_TO_HEIGHT * s.midpoint[2];
    // Each tag with the most any wire of it needs; `None` where no count helps.
    let mut tags: Vec<(u32, Option<usize>)> = Vec::new();
    let mut from = 0;
    while let Some(first) = segs.get(from) {
        // A wire's segments are one run of the list.
        let run = segs[from..].iter().take_while(|s| s.wire == first.wire);
        let on = from..from + run.count();
        from = on.end;
        let wire = &segs[on.clone()];
        if !wire.iter().any(coarse) {
            continue;
        }
        let need = segments_to_resolve(wire, highest_hz).filter(|_| !on_a_drawn_taper(segs, on));
        match tags.iter_mut().find(|(t, _)| *t == first.tag) {
            Some((_, n)) => *n = n.zip(need).map(|(a, b)| a.max(b)),
            None => tags.push((first.tag, need)),
        }
    }
    let mut counts: Vec<(Option<usize>, Vec<u32>)> = Vec::new();
    for (tag, need) in tags {
        match counts.iter_mut().find(|(n, _)| *n == need) {
            Some((_, same)) => same.push(tag),
            None => counts.push((need, vec![tag])),
        }
    }
    let rest = |n: usize, what: &str| match n.saturating_sub(NAMED) {
        0 => String::new(),
        more => format!(" and {more} more{what}"),
    };
    let named: Vec<String> = counts
        .iter()
        .take(NAMED)
        .map(|(need, tags)| {
            let list: Vec<String> = tags.iter().take(NAMED).map(u32::to_string).collect();
            let what = match need {
                Some(n) => format!("{n} segments or more"),
                None => "shorter segments where it is low, or no taper".to_string(),
            };
            let s = if tags.len() == 1 { "" } else { "s" };
            format!("tag{s} {}{}: {what}", list.join(", "), rest(tags.len(), ""))
        })
        .collect();
    let more = rest(counts.len(), " counts for other tags");
    format!(
        "To resolve it, give each wire of {}{more}",
        named.join("; ")
    )
}

/// Whether the wire at `on` is one segment of a taper, which a `GC` card draws a wire a
/// segment: the next or the last segment of its tag is the whole of another wire, goes on
/// from it in its direction and has another length. More segments on the card need not
/// shorten the longest of them.
fn on_a_drawn_taper(segs: &[Segment], on: std::ops::Range<usize>) -> bool {
    // A wire of one deck segment, whole or cut in three at a free end.
    let one = |s: &[Segment]| s.iter().all(|p| p.deck_number() == s[0].deck_number());
    let joined = |a: &[Segment], b: &[Segment]| {
        let (Some(last), Some(first)) = (a.last(), b.first()) else {
            return false;
        };
        let length = |w: &[Segment]| w.iter().map(|s| s.length).sum::<f64>();
        let near = |p: [f64; 3], q: [f64; 3]| (0..3).all(|x| (p[x] - q[x]).abs() < 1e-6);
        one(a)
            && one(b)
            && last.tag == first.tag
            && near(last.end, first.start)
            && near(last.direction, first.direction)
            && (length(a) / length(b) - 1.0).abs() > 1e-6
    };
    let wire = &segs[on.clone()];
    let (before, after) = (&segs[..on.start], &segs[on.end..]);
    let start = before
        .iter()
        .rposition(|s| Some(s.wire) != before.last().map(|l| l.wire));
    let last = &before[start.map_or(0, |i| i + 1)..];
    let end = after.iter().position(|s| s.wire != after[0].wire);
    let next = &after[..end.unwrap_or(after.len())];
    joined(last, wire) || joined(wire, next)
}

/// The equal segments `wire` needs to have none over [`MAX_SEGMENT_TO_HEIGHT`] heights long,
/// nor over the length the coarse-mesh warning allows. With `n` of them on a wire `len` long
/// from `low` up by `rise`, the lowest is `len/n` long and `low + rise/2n` up.
fn segments_to_resolve(wire: &[Segment], highest_hz: f64) -> Option<usize> {
    let (mut len, mut low, mut high) = (0.0, f64::INFINITY, f64::NEG_INFINITY);
    for s in wire {
        len += s.length;
        low = low.min(s.start[2]).min(s.end[2]);
        high = high.max(s.start[2]).max(s.end[2]);
    }
    let by_height = (len / MAX_SEGMENT_TO_HEIGHT - 0.5 * (high - low)) / low;
    let by_wave =
        len * highest_hz / crate::constants::C0 * crate::geometry::COARSE_SEGMENTS_PER_WAVELENGTH;
    let n = by_height.max(by_wave);
    // A hair over, so that rounding in the deck does not leave the wire at the limit.
    (n.is_finite() && n > 0.0).then(|| (n * 1.001).ceil() as usize)
}

/// Puts what the ground reflects beyond the scalar image into `route` and its matrix `z`.
/// Before the loads are stamped and the route is factored.
pub(crate) fn couple_surface_wave(
    route: &mut crate::hallen_linear::LinearRoute<'_>,
    z: &mut crate::ZMatrix,
    segs: &[Segment],
    ground: &GroundModel,
    freq_hz: f64,
) -> Result<(), SurfaceWaveRefusal> {
    let reaction = GroundReaction::new(segs, freq_hz, surface_wave_ground(segs, ground)?)?;
    route.couple(z, &reaction);
    Ok(())
}

/// The ground's `(εr, σ)` where `segs` can be solved with the surface wave over it.
pub fn surface_wave_ground(
    segs: &[Segment],
    ground: &GroundModel,
) -> Result<(f64, f64), SurfaceWaveRefusal> {
    let GroundModel::SimpleFiniteGround { eps_r, sigma } = *ground else {
        return Err(SurfaceWaveRefusal::NoFiniteGround);
    };
    let contact = crate::ground_contact::GROUND_CONTACT_EPS_M;
    if let Some(s) = segs.iter().find(|s| s.start[2].min(s.end[2]) <= contact) {
        return Err(SurfaceWaveRefusal::TouchesGround {
            tag: s.tag,
            segment: s.deck_number(),
        });
    }
    let ratio = |s: &Segment| s.length / s.midpoint[2];
    let worst = segs.iter().max_by(|a, b| ratio(a).total_cmp(&ratio(b)));
    match worst.filter(|s| ratio(s) > MAX_SEGMENT_TO_HEIGHT) {
        Some(s) => Err(SurfaceWaveRefusal::Unresolved {
            tag: s.tag,
            segment: s.deck_number(),
            length: s.length,
            height: s.midpoint[2],
        }),
        None => Ok((eps_r, sigma)),
    }
}

/// Below this many radii up a wire has no reference: nec2c itself moves by 5 to 8 % from one
/// fine mesh to the next at 2.4 and 6 radii, and this solve is 6 and 10 % from it there.
const MIN_HEIGHT_TO_RADIUS: f64 = 10.0;

/// Above this `σ/(ω·ε0)` nec2c's `GN 2` is no reference close to the ground (FND-555).
const MAX_CONDUCTION_RATIO: f64 = 100.0;

/// What a solve with the surface wave has not been compared with anything at.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SurfaceWaveLimits {
    /// The segment fewest radii up, below ten: `(tag, segment, radii)`.
    pub thick: Option<(u32, u32, f64)>,
    /// The ground's `σ/(ω·ε0)`, above a hundred, under a wire below 0.15 λ.
    pub conductive: Option<f64>,
}

impl SurfaceWaveLimits {
    /// Of `segs` over the ground `(eps_r, sigma)`.
    pub fn of(segs: &[Segment], (eps_r, sigma): (f64, f64), freq_hz: f64) -> Self {
        let up = |s: &Segment| s.midpoint[2] / s.radius;
        let thick = segs.iter().min_by(|a, b| up(a).total_cmp(&up(b)));
        let lowest = segs
            .iter()
            .map(|s| s.start[2].min(s.end[2]))
            .fold(f64::INFINITY, f64::min);
        let near = lowest < 0.15 * crate::constants::C0 / freq_hz;
        let ratio = -crate::sommerfeld::complex_permittivity(freq_hz, eps_r, sigma).im;
        Self {
            thick: thick
                .filter(|s| up(s) < MIN_HEIGHT_TO_RADIUS)
                .map(|s| (s.tag, s.deck_number(), up(s))),
            conductive: Some(ratio).filter(|r| near && *r > MAX_CONDUCTION_RATIO),
        }
    }

    /// The caveats, for a user.
    pub fn caveats(&self) -> Vec<String> {
        let thick = self.thick.map(|(tag, segment, radii)| {
            format!(
                "tag {tag} segment {segment} is {radii:.1} wire radii above the ground; below \
                 about {MIN_HEIGHT_TO_RADIUS} the result has no reliable reference and may be \
                 off by 10 %, and by more below 2 (16 % at 1.05, where the MPIE was \
                 within 3 %) (FND-526)"
            )
        });
        let conductive = self.conductive.map(|ratio| {
            format!(
                "the ground conducts well (σ/ωε0 = {ratio:.0}), as sea water does; over such a \
                 ground, nec2c is no reliable reference for a wire this low, and the result \
                 is unconfirmed (FND-555)"
            )
        });
        thick.into_iter().chain(conductive).collect()
    }
}

/// Whether a low-ground warning may send this deck to the solve with the surface wave: it
/// takes the deck, and has been compared with nec2c on its like.
pub fn surface_wave_recommendable(segs: &[Segment], ground: &GroundModel, freq_hz: f64) -> bool {
    surface_wave_ground(segs, ground)
        .is_ok_and(|g| SurfaceWaveLimits::of(segs, g, freq_hz) == SurfaceWaveLimits::default())
}

/// A segment cut for the integrals of [`GroundReaction`]: the middle and the length of each
/// cut, [`CUT_TO_HEIGHT`] of its height at most. The cuts of a sloping segment grow with the
/// height in a constant ratio; those of a level one are equal.
fn cuts(s: &Segment) -> Vec<([f64; 3], f64)> {
    debug_assert!(s.start[2] > 0.0 && s.end[2] > 0.0, "above the ground");
    let climb = (s.end[2] / s.start[2]).ln();
    let sloping = climb.abs() > 1e-6;
    let count = if sloping {
        // A cut from `z` to `q·z` is `CUT_TO_HEIGHT` of its middle's height long.
        let half = 0.5 * CUT_TO_HEIGHT * (s.end[2] - s.start[2]).abs() / s.length;
        climb.abs() / ((1.0 + half) / (1.0 - half)).ln()
    } else {
        s.length / (CUT_TO_HEIGHT * s.midpoint[2])
    };
    let count = count.ceil().max(1.0);
    // How far along the segment cut `i` starts.
    let start = |i: usize| {
        let share = i as f64 / count;
        if sloping {
            (share * climb).exp_m1() / climb.exp_m1()
        } else {
            share
        }
    };
    (0..count as usize)
        .map(|i| {
            let (from, to) = (start(i), start(i + 1));
            let off = (0.5 * (from + to) - 0.5) * s.length;
            (
                std::array::from_fn(|x| s.midpoint[x] + off * s.direction[x]),
                (to - from) * s.length,
            )
        })
        .collect()
}

/// Which ends of each segment, start and end, no other segment meets.
fn free_ends(segs: &[Segment]) -> Vec<[bool; 2]> {
    let meets = |p: [f64; 3], t: &Segment| {
        [t.start, t.end]
            .iter()
            .any(|q| (0..3).all(|x| (p[x] - q[x]).abs() < 1e-6))
    };
    let free = |i: usize, p: [f64; 3]| {
        let mut others = segs.iter().enumerate().filter(|(j, _)| *j != i);
        !others.any(|(_, t)| meets(p, t))
    };
    let ends = segs.iter().enumerate();
    ends.map(|(i, s)| [free(i, s.start), free(i, s.end)])
        .collect()
}

/// The level direction square to a segment; any, for an upright one.
fn sideways(s: &Segment) -> [f64; 2] {
    let [x, y, _] = s.direction;
    let level = x.hypot(y);
    if level > 1e-9 {
        [-y / level, x / level]
    } else {
        [1.0, 0.0]
    }
}

/// `D`: `−Σ_k D_mk·I_k` volts is what the ground's reflection beyond the scalar-Γ image puts
/// across segment `m`, each current in its own segment's sense.
pub(crate) struct GroundReaction {
    n: usize,
    rows: Vec<Vec<Complex64>>,
}

impl GroundReaction {
    /// Over the ground of [`surface_wave_ground`], which has refused what this cannot take.
    pub(crate) fn new(
        segs: &[Segment],
        freq_hz: f64,
        (eps_r, sigma): (f64, f64),
    ) -> Result<Self, SurfaceWaveRefusal> {
        use rayon::prelude::*;
        // The current is level along a segment, but falls to zero in a straight line over the
        // half next to a free end, as the basis has it (without the tube's share of
        // [`crate::tip_current`]). Level to the end, it left a charge there that a tip a few
        // millimetres up does not have: an inverted V with such tips was 141 % off (FND-570).
        // Rows and columns alike: the voltage across a segment is the field weighted by its
        // current, and `D` stays symmetric.
        let mut cuts: Vec<_> = segs.iter().map(cuts).collect();
        for ((s, free), cuts) in segs.iter().zip(free_ends(segs)).zip(&mut cuts) {
            for (end, _) in [s.start, s.end].iter().zip(free).filter(|(_, free)| *free) {
                for (p, len) in cuts.iter_mut() {
                    let off: f64 = (0..3).map(|x| (p[x] - end[x]).powi(2)).sum();
                    *len *= (off.sqrt() / (0.5 * s.length)).min(1.0);
                }
            }
        }
        let span = |x: usize| {
            cuts.iter()
                .flatten()
                .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], (p, _)| {
                    [lo.min(p[x]), hi.max(p[x])]
                })
        };
        let [xs, ys, zs] = [0, 1, 2].map(span);
        let thickest = segs.iter().map(|s| s.radius).fold(0.0, f64::max);
        let across = (xs[1] - xs[0]).hypot(ys[1] - ys[0]) + thickest;
        let difference = GroundDifference::new(freq_hz, eps_r, sigma, zs, across);
        // The field is taken on the wire's surface, as the image's is: at a radius to either
        // side, level and square to the wire, the mean of both segments' sides (which keeps
        // `D` symmetric). From axis to axis it outgrew the image it corrects where an end is
        // under a third of a radius up, and the system had a false resonance there: 17.6 −
        // j790 Ω for 30 − j715 (FND-570). The surface of a level wire is above and below its
        // axis too; that is left out, so the height sum is the axes' and never below zero.
        let sides: Vec<_> = segs.iter().map(sideways).collect();
        let entry = |m: usize, k: usize| -> Complex64 {
            let a = segs[m].radius.max(segs[k].radius);
            let around = [sides[m], sides[k]].map(|[x, y]| [a * x, a * y]);
            let mut sum = Complex64::new(0.0, 0.0);
            for (p, p_len) in &cuts[m] {
                for (q, q_len) in &cuts[k] {
                    let (dx, dy, d) = (p[0] - q[0], p[1] - q[1], p[2] + q[2]);
                    for [x, y] in around {
                        for (dx, dy) in [(dx + x, dy + y), (dx - x, dy - y)] {
                            let field =
                                difference.kernel(segs[k].direction, segs[m].direction, dx, dy, d);
                            sum += field * (0.25 * p_len * q_len);
                        }
                    }
                }
            }
            sum
        };
        // Reciprocal: the lower triangle has it all.
        let n = segs.len();
        let mut rows: Vec<Vec<Complex64>> = (0..n)
            .into_par_iter()
            .map(|m| (0..=m).map(|k| entry(m, k)).collect())
            .collect();
        for m in 0..n {
            let (above, below) = rows.split_at_mut(m + 1);
            above[m].extend(below.iter().map(|r| r[m]));
        }
        if rows.iter().flatten().any(|v| !v.is_finite()) {
            let eps_c = crate::sommerfeld::complex_permittivity(freq_hz, eps_r, sigma);
            return Err(SurfaceWaveRefusal::NonFinite(NonFiniteCorrection { eps_c }));
        }
        Ok(Self { n, rows })
    }

    /// Adds `Σ_m gap(m)·D_mk` to entry `k` of a row whose source term is `gap(m)` for 1 V
    /// across segment `m`: the voltages of the ground, on the row's left side.
    pub(crate) fn add_to(&self, row: &mut [Complex64], gap: impl Fn(usize) -> Complex64) {
        for (m, d) in self.rows.iter().enumerate() {
            let g = gap(m);
            if g != Complex64::new(0.0, 0.0) {
                for (e, v) in row[..self.n].iter_mut().zip(d) {
                    *e += g * v;
                }
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn rows(&self) -> &[Vec<Complex64>] {
        &self.rows
    }
}

#[cfg(test)]
#[path = "surface_wave_tests.rs"]
mod tests;
