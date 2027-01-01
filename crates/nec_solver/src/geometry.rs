// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Geometry builder: converts parsed `GwCard` entries into a flat list of
//! wire [`Segment`]s with precomputed spatial properties.
//!
//! Each NEC `GW` card defines a straight wire subdivided into N equal segments.
//! The builder expands every card into N segments and computes, for each:
//!
//! - `start` / `end` — endpoints in metres
//! - `midpoint`      — centre point (used as the match point in MoM)
//! - `direction`     — unit vector from start to end
//! - `length`        — segment length in metres
//! - `radius`        — wire radius in metres
//! - `tag`           — wire tag number from the GW card
//! - `tag_index`     — 1-based occurrence of this segment's tag, in definition
//!   order: NEC's segment number within a tag, as nec2c's `isegno` counts it
//! - `global_index`  — 0-based index in the flat segment list

use nec_model::card::{Card, GaCard, GhCard, GmCard, GrCard, GwCard, GxCard};
use nec_model::deck::NecDeck;

/// Ground model extracted from a GN card (or absence thereof).
#[derive(Debug, Clone, PartialEq, Default)]
pub enum GroundModel {
    /// No ground — free-space simulation (default when no GN card is present).
    #[default]
    FreeSpace,
    /// Perfect electric conductor (PEC) ground at z = 0.
    ///
    /// Implemented via the image method: for each real segment a mirror image
    /// at z → −z is added to the Green's function kernel.
    PerfectConductor,
    /// Simple finite-ground model (GN type 0) using medium parameters.
    ///
    /// This Phase-1 model is a pragmatic Fresnel-coefficient approximation
    /// used to enable baseline non-PEC ground behavior in impedance solves.
    SimpleFiniteGround {
        /// Relative dielectric constant (EPSE).
        eps_r: f64,
        /// Conductivity in S/m (SIG).
        sigma: f64,
    },
}

/// Extract the ground model from a parsed deck.
///
/// The ground is the **last** `GN` card's, as in nec2c, where each `GN`
/// overwrites the one before and `GN -1` resets to free space. `GE I1` does not
/// select a ground: nec2c reads it only to decide whether wire ends at z = 0 are
/// joined to their images ([`ge_flag`], [`snap_ground_contacts`]). fnec used to
/// infer a perfect ground from `GE 1` with no `GN`, where nec2c solves free space
/// (FND-241); that deck is now refused at the parse.
///
/// - `GN -1` or no `GN` → [`GroundModel::FreeSpace`].
/// - `GN 1` → [`GroundModel::PerfectConductor`].
/// - `GN 0` / `GN 2` → [`GroundModel::SimpleFiniteGround`] using parsed EPSE/SIG
///   (or average-ground defaults when omitted).
///
/// Other `GN` types are refused at the parse (FND-241), so they do not reach here.
pub fn ground_model_from_deck(deck: &NecDeck) -> GroundModel {
    let Some(gn) = deck.cards.iter().rev().find_map(|card| match card {
        Card::Gn(gn) => Some(gn),
        _ => None,
    }) else {
        return GroundModel::FreeSpace;
    };
    match gn.ground_type {
        1 => GroundModel::PerfectConductor,
        0 | 2 => GroundModel::SimpleFiniteGround {
            // Keep GN0 usable even when medium params are omitted.
            // Values are the same "average ground" defaults commonly
            // used in NEC workflows. Both digits name the medium only: how it
            // is solved, `GroundSolver` says.
            eps_r: gn.eps_r.unwrap_or(nec_model::card::AVERAGE_GROUND_EPS_R),
            sigma: gn.sigma.unwrap_or(nec_model::card::AVERAGE_GROUND_SIGMA),
        },
        // -1 is the null ground. Any other type is refused at the parse.
        _ => GroundModel::FreeSpace,
    }
}

/// The deck's `GE I1`: `1` joins wire ends at the ground to their images, `0`
/// and `-1` leave them open (nec2c's `conect`). A deck with no `GE` card reads as
/// `0`; the parser refuses values outside `-1..=1` (FND-241).
pub fn ge_flag(deck: &NecDeck) -> i32 {
    deck.cards
        .iter()
        .find_map(|c| match c {
            Card::Ge(ge) => Some(ge.ground_reflection_flag),
            _ => None,
        })
        .unwrap_or(0)
}

/// nec2c's connection tolerance (`SMIN`, nec2c.h), as a fraction of a segment's
/// length. One number decides both of nec2c's connections in `conect`: a segment
/// end within it of z = 0 is on the ground (FND-243), and two segment ends within
/// it of each other are joined (FND-246, [`snap_junctions`]). fnec used absolute
/// tolerances for both — 1 nm for the ground, so a base 1 µm up was a free end
/// hanging over the plane (a λ/4 monopole on `GN 1` read 29.26 − j5497 Ω where
/// nec2c reads 39.88 + j23.11), and 1 µm for junctions, so two ends 50 µm apart
/// stayed apart (a split dipole read 18.05 − j3487 Ω where nec2c joins it and
/// reads 80.17 + j45.80).
pub const NEC_SMIN: f64 = 1.0e-3;

/// Whether a point at height `z` on a segment of length `len` is on the ground
/// plane, by nec2c's rule: `|z| <= 1e-3 * len`. Below that band it is buried.
pub fn on_ground_plane(z: f64, len: f64) -> bool {
    z.abs() <= NEC_SMIN * len
}

/// Whether NEC puts ends near z = 0 on the ground: `GE 1` over one.
fn ends_join_ground(deck: &NecDeck) -> bool {
    ge_flag(deck) == 1 && !matches!(ground_model_from_deck(deck), GroundModel::FreeSpace)
}

/// Snap every segment end within [`NEC_SMIN`] of its length of z = 0 onto it,
/// as nec2c does under `GE 1` over a ground: there such an end is joined to its
/// image, and the solvers' contact handling keys on z = 0 exactly. Not applied
/// under `GE 0` / `-1`, where a deck reaching the ground is refused instead
/// ([`crate::validate::ground_contact_topology_error`]).
fn snap_ground_contacts(segments: &mut [Segment]) {
    for s in segments {
        let len = s.length;
        let mut moved = false;
        for p in [&mut s.start, &mut s.end] {
            if p[2] != 0.0 && on_ground_plane(p[2], len) {
                p[2] = 0.0;
                moved = true;
            }
        }
        if moved {
            s.rederive_from_ends();
        }
    }
}

/// One segment from its ends, numbered as the `i`-th (0-based) of its card.
fn segment_between(
    tag: u32,
    i: u32,
    start: [f64; 3],
    end: [f64; 3],
    radius: f64,
    at: usize,
) -> Segment {
    let mut s = Segment {
        tag,
        tag_index: i + 1,
        wire: 0,
        abs_index: 0,
        global_index: at,
        start,
        end,
        midpoint: [0.0; 3],
        direction: [0.0; 3],
        length: 0.0,
        radius,
        part: SegmentPart::Whole,
        cut_from: 0.0,
        tapered: false,
    };
    s.rederive_from_ends();
    s
}

/// `GA`: nec2c's `arc`. `NS` segments on a circle of radius `RADA` in the plane
/// y = 0, from `ANG1` toward `ANG2` (degrees, from +x toward +z), each starting at
/// the previous one's end (carried, as nec2c carries it, so the ends are shared
/// floats). The parser refused what nec2c builds wrong.
fn expand_arc(ga: &GaCard, out: &mut Vec<Segment>) -> Result<(), GeometryError> {
    check_segment_budget(out.len(), u64::from(ga.segments), "GA")?;
    let to_rad = std::f64::consts::PI / 180.0;
    let mut ang = ga.ang1_deg * to_rad;
    let dang = (ga.ang2_deg - ga.ang1_deg) * to_rad / f64::from(ga.segments);
    let mut p = [ga.arc_radius * ang.cos(), 0.0, ga.arc_radius * ang.sin()];
    for i in 0..ga.segments {
        ang += dang;
        let q = [ga.arc_radius * ang.cos(), 0.0, ga.arc_radius * ang.sin()];
        let at = out.len();
        out.push(segment_between(ga.tag, i, p, q, ga.radius, at));
        p = q;
    }
    Ok(())
}

/// `GH`: nec2c's `helix`. `NS` segments from z = 0 rising by |`HL`|/`NS` (the
/// heights accumulated as nec2c accumulates them, so the ends are shared floats),
/// `x = a(z)·cos(2πz/S)`, `y = b(z)·sin(2πz/S)`: constant (`A1`, `B1`, `B1 = 0`
/// reading as `A1`) when `A2 = A1`, else linear from (`A1`, `B1`) to (`A2`, `B2`,
/// `B2 = 0` reading as `A2`); `HL < 0` swaps x and y. The parser refused the
/// spellings nec2c reads otherwise than NEC-2 defines.
fn expand_helix(gh: &GhCard, out: &mut Vec<Segment>) -> Result<(), GeometryError> {
    check_segment_budget(out.len(), u64::from(gh.segments), "GH")?;
    let hl = gh.length.abs();
    let zinc = hl / f64::from(gh.segments);
    let uniform = gh.a2 == gh.a1;
    let b1 = if uniform && gh.b1 == 0.0 {
        gh.a1
    } else {
        gh.b1
    };
    let b2 = if !uniform && gh.b2 == 0.0 {
        gh.a2
    } else {
        gh.b2
    };
    let two_pi = 2.0 * std::f64::consts::PI;
    let point = |z: f64| -> [f64; 3] {
        let (a, b) = if uniform {
            (gh.a1, b1)
        } else {
            (gh.a1 + (gh.a2 - gh.a1) * z / hl, b1 + (b2 - b1) * z / hl)
        };
        let t = two_pi * z / gh.turn_spacing;
        let (x, y) = (a * t.cos(), b * t.sin());
        if gh.length > 0.0 {
            [x, y, z]
        } else {
            [y, x, z]
        }
    };
    let mut z1 = 0.0;
    for i in 0..gh.segments {
        let z2 = z1 + zinc;
        let at = out.len();
        out.push(segment_between(
            gh.tag,
            i,
            point(z1),
            point(z2),
            gh.radius,
            at,
        ));
        z1 = z2;
    }
    Ok(())
}

/// `GS`: multiply every segment defined so far — ends and radius — by `scale`,
/// as nec2c's `datagn` does. The midpoint, length and direction are re-derived
/// from the scaled ends rather than scaled themselves, so they agree with the
/// ends exactly, as nec2c's (recomputed at `GE`) do.
fn apply_gs(scale: f64, segments: &mut [Segment]) {
    for s in segments {
        s.start = s.start.map(|c| c * scale);
        s.end = s.end.map(|c| c * scale);
        s.radius *= scale;
        s.rederive_from_ends();
    }
}

/// A single NEC wire segment.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    /// Wire tag number (from GW card).
    pub tag: u32,
    /// NEC's segment number within the tag: the 1-based occurrence of `tag` in
    /// definition order, as nec2c's `isegno` counts it.
    ///
    /// Not the index within one `GW` card. A same-tag `GM` copy (`ITGI = 0`)
    /// numbered its segments from 1 again, so "tag 1 segment 77" on a 51-segment
    /// wire copied once named nothing, and every EX/LD/NT/PT that addressed the
    /// copy reached the original instead (FND-135). Numbered here, once, so the
    /// twenty sites that resolve `(tag, segment)` agree with nec2c unchanged.
    pub tag_index: u32,
    /// The generated wire this segment belongs to: one ordinal per `GW`, `GC`
    /// taper, `GA` or `GH` card, and a fresh one for every wire a `GM`, `GR` or `GX`
    /// copy makes of it, and for every wire's image over a ground (FND-335).
    ///
    /// Where a wire starts and ends is a fact about how the deck was built, not
    /// about its tags: a tag is a label for addressing a segment, and nec2c
    /// connects wires by coincident ends whatever they are called. The wire list
    /// ([`wire_endpoints_from_segs`]) used to break on a tag change, so a loop or a
    /// stepped element written on one tag was solved as one straight uniform run.
    /// Ordinals are non-decreasing along the list and each value is one contiguous
    /// run (`wire_ordinals_are_contiguous_runs`).
    pub wire: u32,
    /// NEC's absolute segment number: the 1-based position of this segment among
    /// the deck's segments in build order, as nec2c's SEGMENTATION DATA numbers
    /// them and as a reference with tag 0 names them (`isegno(0, m)` returns `m`;
    /// FND-282). fnec builds GW, GM, GR, GX, GA and GH in nec2c's order, so the
    /// count is the same (pinned in `gm_nec2c.rs`, `tag_zero_nec2c.rs` and the
    /// GA/GH segmentation test). A refined free end's flank (FND-227) is not a
    /// deck segment and is numbered 0; its centre carries the deck segment's
    /// number.
    pub abs_index: u32,
    /// 0-based index in the global segment list.
    pub global_index: usize,
    /// Segment start point in metres.
    pub start: [f64; 3],
    /// Segment end point in metres.
    pub end: [f64; 3],
    /// Centre (match) point in metres.
    pub midpoint: [f64; 3],
    /// Unit direction vector (start → end).
    pub direction: [f64; 3],
    /// Segment length in metres.
    pub length: f64,
    /// Wire radius in metres.
    pub radius: f64,
    /// What this segment is to the deck: a deck segment, or a piece of one cut in three
    /// (FND-227).
    pub part: SegmentPart,
    /// The length in metres of the deck segment a piece was cut from; unused on a
    /// [`SegmentPart::Whole`] one, which is its own. Read by [`Segment::deck_length`].
    pub cut_from: f64,
    /// The wire it is on is a taper: its radii, from one junction or free end to the next, spread over more than
    /// [`same_radius`] allows, so each of its steps counts, however small (FND-549). Read by
    /// [`one_radius`].
    pub tapered: bool,
}

/// What a [`Segment`] is to the deck it was built from.
///
/// [`build_geometry`] cuts every segment at a free wire end in three (FND-227), at its
/// thirds unless a cut would fall on another wire ([`cut_points`]): Hallén cannot see a source, load or port on a segment with no
/// test point between it and the tip, and the coarse end segment costs every
/// answer accuracy. The deck's numbering is untouched — the centre piece carries
/// the deck segment's tag and number, and its midpoint is the deck segment's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SegmentPart {
    /// A deck segment, as its `GW` card made it.
    #[default]
    Whole,
    /// The centre of a deck segment cut in three. A deck reference to
    /// that segment resolves here.
    Centre,
    /// An outer piece of that segment, numbered 0: no deck card can name it
    /// ([`find_deck_segment`]). `parent` is the deck segment number it belongs to.
    Flank {
        /// The deck segment number (`tag_index`) of the segment this piece is of.
        parent: u32,
        /// How far its centre is in the segment list: positive before the centre, negative
        /// after it, whatever number of pieces is between (FND-588). The pieces of one
        /// segment stay together in every list, an image's included.
        to_centre: i32,
    },
}

impl Segment {
    /// The deck segment number this is, or is a piece of: what a message names.
    pub fn deck_number(&self) -> u32 {
        match self.part {
            SegmentPart::Flank { parent, .. } => parent,
            SegmentPart::Whole | SegmentPart::Centre => self.tag_index,
        }
    }

    /// Recompute `midpoint`, `length` and `direction` from `start` and `end`,
    /// after an operation that moved the ends other than rigidly (the `GS` scale,
    /// the ground-contact snap).
    pub(crate) fn rederive_from_ends(&mut self) {
        let d = [
            self.end[0] - self.start[0],
            self.end[1] - self.start[1],
            self.end[2] - self.start[2],
        ];
        self.length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        self.direction = [d[0] / self.length, d[1] / self.length, d[2] / self.length];
        self.midpoint = [
            0.5 * (self.start[0] + self.end[0]),
            0.5 * (self.start[1] + self.end[1]),
            0.5 * (self.start[2] + self.end[2]),
        ];
    }

    /// Whether this is a segment the deck names — every one but a flank. Outputs
    /// listing segments list these.
    pub fn is_deck_segment(&self) -> bool {
        !matches!(self.part, SegmentPart::Flank { .. })
    }

    /// The length of the deck segment this is, or is any piece of: what NEC measures its
    /// ground band by ([`on_ground_plane`]). A load per metre counts a deck segment once, on
    /// its centre, and takes [`Segment::deck_length`].
    pub(crate) fn whole_length(&self) -> f64 {
        match self.part {
            SegmentPart::Whole => self.length,
            SegmentPart::Centre | SegmentPart::Flank { .. } => self.cut_from,
        }
    }

    /// The share of a load per metre on the whole deck segment that a piece cut round a port
    /// takes, its length's; `None` for a piece of a segment cut in three, whose centre takes
    /// all of it. (`segs[i]` is this segment.)
    pub(crate) fn share_round_a_port(segs: &[Segment], i: usize) -> Option<f64> {
        let centre = match segs[i].part {
            SegmentPart::Whole => return None,
            SegmentPart::Centre => i,
            SegmentPart::Flank { to_centre, .. } => i.checked_add_signed(to_centre as isize)?,
        };
        // Cut round a port, the centre has two pieces or more on each side.
        let second = segs.get(centre.checked_sub(2)?)?;
        let round = matches!(second.part, SegmentPart::Flank { to_centre: 2, .. });
        round.then(|| segs[i].length / segs[i].cut_from)
    }

    /// The length of the deck segment this is, or is the centre of; a flank's own.
    pub fn deck_length(&self) -> f64 {
        match self.part {
            SegmentPart::Centre => self.cut_from,
            _ => self.length,
        }
    }
}

/// The index of the segment a deck card names as `(tag, segment)`, in NEC's
/// numbering; `None` when it names none.
///
/// NEC-2 reads the pair as nec2c's `isegno` does: a tag names the `segment`-th
/// segment carrying it ([`Segment::tag_index`]); **tag 0 names absolute segment
/// number `segment`** ([`Segment::abs_index`]), whatever tag that segment carries
/// (FND-282 — fnec read tag 0 as "the wire tagged 0", so `EX 0 0 32` on two
/// 21-segment dipoles was refused where nec2c feeds segment 32, and with a wire
/// tagged 0 present it fed that wire instead).
///
/// The one place a deck reference becomes a segment. Nineteen sites — feeds,
/// current sources, ports, the gain correction, validation and every front end —
/// each spelled `position(|s| s.tag == t && s.tag_index == n)` inline, so a change
/// to what a reference may name had nineteen places to be made, and the next
/// copy would miss it (FND-135 was a numbering change of that kind). A gate
/// (`apps/nec-cli/tests/deck_reference_resolver.rs`) refuses a new inline copy.
/// Segment 0 names nothing: NEC numbers segments from 1, and the sites that read
/// 0 as "all" or "the middle" (`LD`, `TL`/`NT` ports) do so before calling this.
/// A range of segments (`LD`, `PT`) is resolved by [`deck_segment_in_range`].
pub fn find_deck_segment(segs: &[Segment], tag: u32, segment: u32) -> Option<usize> {
    if segment == 0 {
        return None;
    }
    if tag == 0 {
        return segs.iter().position(|s| s.abs_index == segment);
    }
    segs.iter()
        .position(|s| s.tag == tag && s.tag_index == segment)
}

/// Whether `seg` is one of the segments a deck card names as `(tag, first, last)`
/// — NEC-2's `LD` and `PT` selection, as nec2c's `load()` and its current print
/// read it (FND-282, FND-299):
///
/// - `tag ≠ 0`: the segments carrying `tag`; `first == 0` selects every one of
///   them (`last` is then not read, as in nec2c), otherwise those numbered
///   `first..=last` within the tag, `last == 0` meaning `first` alone;
/// - `tag == 0`, `first == last == 0`: every segment;
/// - `tag == 0`, `first ≠ 0`: the segments whose **absolute** number
///   ([`Segment::abs_index`]) is in `first..=last` (`last == 0` → `first`), of
///   any tag.
///
/// `tag == 0`, `first == 0`, `last ≠ 0` reads as `0 0 0` here (`first == 0` is
/// "all"); NEC-2 has no segment 0 (nec2c reads past its arrays there), and
/// [`crate::loads::ld_card_problem`] refuses that card by name before any solve. A flank of a refined free end
/// (FND-227) is never selected — it is not a deck segment; the one load that
/// belongs on it (a type-5 conductivity, per metre) is given to it by its parent
/// in `loads.rs`.
///
/// The one range resolver: `loads::segment_matches`, the Laplace loads, the `PT`
/// current filter and the NEC-2D "loaded twice" note each had their own copy of
/// the tag-0 rule, and all four read it as "every tag".
pub fn deck_segment_in_range(seg: &Segment, tag: u32, first: u32, last: u32) -> bool {
    if !seg.is_deck_segment() {
        return false;
    }
    let last = if last == 0 { first } else { last };
    if tag == 0 {
        return first == 0 || (first..=last).contains(&seg.abs_index);
    }
    seg.tag == tag && (first == 0 || (first..=last).contains(&seg.tag_index))
}

/// The message for a reference `(tag, segment)` that names no segment, for every
/// card that resolves one (`EX`, `TL`, `NT`): with tag 0 it says what tag 0 means,
/// because the deck's author most likely expected the wire tagged 0 (FND-282).
pub fn missing_reference(card: &str, tag: u32, segment: u32, segs: &[Segment]) -> String {
    missing_reference_text(
        card,
        tag,
        segment,
        Some(segs.iter().filter(|s| s.is_deck_segment()).count()),
    )
}

/// [`missing_reference`] without the geometry at hand (an error type that carries
/// only the reference).
pub fn missing_reference_text(
    card: &str,
    tag: u32,
    segment: u32,
    deck_segments: Option<usize>,
) -> String {
    let count = deck_segments
        .map(|n| format!("; the deck has {n}"))
        .unwrap_or_default();
    if tag == 0 && segment == 0 {
        // Only a network port has fnec's segment-0 shorthand to be confused with.
        let shorthand = if card.starts_with("TL") || card.starts_with("NT") {
            "; only a tagged port may use fnec's segment-0 shorthand for the tag's centre"
        } else {
            ""
        };
        format!(
            "{card}: tag 0 with segment 0 names no segment — tag 0 is an absolute segment \
             number in NEC-2, and segment 0 names none{shorthand}"
        )
    } else if tag == 0 {
        format!(
            "{card}: no segment numbered {segment} (tag 0 names an absolute segment number, \
             as NEC-2 reads it{count})"
        )
    } else {
        format!("{card}: no segment with tag {tag}, index {segment}")
    }
}

/// The largest segment count [`build_geometry`] will produce.
///
/// The binding constraint is not the segment list — a `Segment` is about 128
/// bytes, so even 100 000 of them is ~13 MB — but the dense impedance matrix
/// every solver allocates from it: `ZMatrix::new(n)` is `n * n` `Complex64`,
/// i.e. `16 * N^2` bytes, and its factorisation is `O(N^3)`. At this cap that
/// is 1.6 GB and minutes of arithmetic, which is the last point at which
/// refusing is more use to the caller than trying and dying on allocation.
///
/// The largest deck in `corpus/` is 255 segments (`yagi-5elm-51seg.nec`), so
/// this clears every real fixture by a factor of about 39.
pub const MAX_SEGMENTS: usize = 10_000;

/// Error returned by [`build_geometry`].
#[derive(Debug, Clone, PartialEq)]
pub enum GeometryError {
    /// A GW card specified zero segments.
    ZeroSegments { tag: u32 },
    /// A GW card has zero-length wire (start == end).
    ZeroLengthWire { tag: u32 },
    /// No GW cards were found in the deck.
    NoWires,
    /// A `GM` card's `ITS` names a tag no wire carries.
    ///
    /// nec2c refuses this outright ("NO SEGMENT HAS AN ITAG OF n", exit 255).
    /// fnec used to match nothing, move nothing, and solve the unmoved structure
    /// at exit 0 — a deck asking to move a wire it had mistyped got a confident
    /// answer about a different antenna (FND-119).
    ///
    /// `empty` is a card above every wire. nec2c does not stop there: it ignores
    /// the card and solves the wires after it unmoved, even one carrying the tag
    /// (measured 2026-12-06; why its check does not fire is not known without its
    /// source). fnec refuses it all the same, a stated difference (FND-374,
    /// rejected as a defect), and says that no wire is defined yet.
    StartTagNotFound { tag: u32, empty: bool },
    /// The deck asks for more segments than [`MAX_SEGMENTS`].
    ///
    /// Refused rather than truncated: a silently shortened antenna is a wrong
    /// answer, and the caller asked for something this solver will not build
    /// (FND-125).
    SegmentBudgetExceeded { card: &'static str, projected: u64 },
    /// The deck is within [`MAX_SEGMENTS`], and past it once each of its `runs` straight
    /// runs one segment long is split into thirds: `solved` segments. A wire grid of
    /// one-segment sides becomes three times as large. Hallén's alone, since no other
    /// solver splits them; `mpie` says whether the MPIE takes the deck.
    RunSplitExceedsBudget { runs: u64, solved: u64, mpie: bool },
    /// The Hallén solve cuts this segment in three, and other wires touch it at every place
    /// it would cut (FND-546). Hallén's alone; `mpie` says whether the MPIE takes the deck.
    NoFreeCut { segment: (u32, u32), mpie: bool },
    /// A `GM` or `GR` card's tag arithmetic left the `u32` tag-number space.
    ///
    /// Unchecked, this was an `attempt to multiply with overflow` panic in debug
    /// and a silently wrapped tag in release — and in `fnec worker --stdio` it
    /// killed the process without emitting a result line at all, which the
    /// controller cannot tell from a dead worker (FND-113).
    TagOverflow { card: &'static str, detail: String },
    /// A `GX` reflection of a segment that lies in, or crosses, its plane of
    /// symmetry: the copy would coincide with or overlap the original. nec2c stops
    /// on it ("LIES IN PLANE OF SYMMETRY").
    InSymmetryPlane {
        /// The tag of the segment.
        tag: u32,
        /// Its absolute position in the structure so far (1-based), as nec2c
        /// names it.
        segment: usize,
        /// The coordinate the plane negates: 'x', 'y' or 'z'.
        axis: char,
    },
    /// A radius-0 `GW` without its `GC`, or a `GC` without its `GW` — in a deck
    /// built other than by the parser, which refuses both with a line number.
    TaperPairing(nec_model::card::TaperPairingError),
    /// A `GC` taper whose segment `segment` (1-based within its tag) is shorter
    /// than [`crate::validate::MIN_LENGTH_TO_RADIUS_RATIO`] radii, or than three
    /// junction tolerances — the Hallén refinement thirds an end segment, and a
    /// third under [`crate::hallen_session::JUNCTION_TOL_M`] would join wires
    /// that do not touch.
    TaperTooShort {
        tag: u32,
        segment: u32,
        length: f64,
        radius: f64,
    },
    /// Two segment ends `gap` apart (L1) that NEC joins from the longer segment's
    /// side only: within [`NEC_SMIN`] of its length, not of the shorter one's
    /// (FND-246). nec2c aborts or hangs on it. `a` and `b` are `(tag, segment)`.
    OneSidedJunction {
        a: (u32, u32),
        b: (u32, u32),
        gap: f64,
        band_short: f64,
        band_long: f64,
    },
    /// A chain of near-miss ends, each joined to the next by NEC's rule, whose
    /// ends `a` and `b` are `gap` apart, past the join distance `band` (FND-246).
    /// nec2c hangs on it.
    NonTransitiveJunction {
        a: (u32, u32),
        b: (u32, u32),
        gap: f64,
        band: f64,
    },
    /// Ends of segments `a` and `b` (`(tag, segment)`) are `gap` metres apart: not
    /// joined, and nearer than the solvers tell two points apart (FND-537). The two ends
    /// of one segment where `a` is `b` (FND-543).
    IndistinctEnds {
        a: (u32, u32),
        b: (u32, u32),
        gap: f64,
    },
    /// An end of segment `segment` is `height` metres above the ground: not joined to it,
    /// and nearer its image than the solvers tell two points apart (FND-543).
    IndistinctFromImage { segment: (u32, u32), height: f64 },
    /// Segments `a` and `b` (`(tag, segment)`) are on straight wires that lie along each
    /// other for `length` metres, closer than their radii: one conductor drawn on top of
    /// another (FND-250). `duplicate` when that is the whole of the shorter wire.
    OverlappingSegments {
        a: (u32, u32),
        b: (u32, u32),
        length: f64,
        duplicate: bool,
    },
    /// A closed loop, or a junction where three or more wires meet, with a straight
    /// run one segment long at tag `tag` segment `seg`, asked of the Hallén geometry
    /// (FND-251). Hallén solves loops and junctions on the section graph, which
    /// cannot take a one-segment run; the per-wire fallback it used to take gave no
    /// current at all on a feed on that run, and answers 2 to 18 times off nec2c
    /// elsewhere. `junction` names a junction (a loop otherwise); `mpie` whether the
    /// MPIE takes the deck, so the remedy is named only where it applies.
    OneSegmentRunTopology {
        junction: bool,
        tag: u32,
        seg: u32,
        mpie: bool,
    },
}

impl std::fmt::Display for GeometryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GeometryError::ZeroSegments { tag } => {
                write!(f, "GW tag {tag}: segment count must be ≥ 1")
            }
            GeometryError::ZeroLengthWire { tag } => {
                write!(f, "GW tag {tag}: wire has zero length (start == end)")
            }
            GeometryError::NoWires => write!(f, "deck contains no GW (wire) cards"),
            GeometryError::SegmentBudgetExceeded { card, projected } => write!(
                f,
                "{card} card: the deck reaches {projected} segments, past the \
                 {MAX_SEGMENTS} this solver will build — the impedance matrix is \
                 16*N^2 bytes and its factorisation O(N^3), so the cap is already \
                 about 1.6 GB of matrix"
            ),
            GeometryError::RunSplitExceedsBudget { runs, solved, .. } => write!(
                f,
                "the deck has {runs} straight runs one segment long, and the Hallén solve \
                 splits each into three: that makes {solved} segments, past the \
                 {MAX_SEGMENTS} this solver will build (the impedance matrix is 16*N^2 bytes)"
            ),
            GeometryError::NoFreeCut { segment, .. } => write!(
                f,
                "tag {} segment {} is cut in three by the Hallén solve, as a segment at a free \
                 end or alone between two joints is, and other wires touch it or end on it at \
                 every place it would be cut, where they would be joined to it by mistake. Give \
                 that wire more segments",
                segment.0, segment.1
            ),
            GeometryError::StartTagNotFound { tag, empty: false } => write!(
                f,
                "GM card: no segment has tag {tag}, so there is nothing to move \
                 from there"
            ),
            GeometryError::StartTagNotFound { tag, empty: true } => write!(
                f,
                "GM card: no wire is defined before this card, so tag {tag} names \
                 nothing; a GM moves only the wires above it (nec2c ignores the card \
                 here and solves the wires after it unmoved)"
            ),
            GeometryError::InSymmetryPlane { tag, segment, axis } => write!(
                f,
                "GX card: segment {segment} (tag {tag}) lies in or crosses the plane {axis} = 0 \
                 it reflects in, so its copy would coincide with or overlap it; nec2c stops \
                 on it too. Model the half that lies on one side of the plane"
            ),
            GeometryError::TaperPairing(e) => write!(f, "{e}"),
            GeometryError::TaperTooShort {
                tag,
                segment,
                length,
                radius,
            } => {
                // Each bound says itself, so a test can tell which one refused.
                let ratio = crate::validate::MIN_LENGTH_TO_RADIUS_RATIO;
                let why = if *length < ratio * radius {
                    format!(
                        "shorter than {ratio} radii, where the thin-wire kernel is outside its \
                         validity and nec2c and fnec disagree"
                    )
                } else {
                    format!(
                        "shorter than {MIN_TAPER_SEGMENT_M:.0e} m, three junction tolerances, \
                         under which the Hallén refinement would join it to wires it does not \
                         touch"
                    )
                };
                write!(
                    f,
                    "GC card: segment {segment} of tag {tag} tapers to {length:.3e} m against a \
                     radius of {radius:.3e} m, {why}. Bring the length ratio nearer 1 or use \
                     fewer segments"
                )
            }
            GeometryError::OneSidedJunction {
                a,
                b,
                gap,
                band_short,
                band_long,
            } => write!(
                f,
                "segment {} of tag {} and segment {} of tag {} end {gap:.3e} m apart (by NEC's \
                 measure, the sum of the coordinate differences): within 1e-3 of the longer \
                 segment's length ({band_long:.3e} m) but not of the shorter's \
                 ({band_short:.3e} m), so NEC joins them from one side only, and nec2c aborts \
                 or hangs on it. Move the ends onto one point, or more than {band_long:.3e} m \
                 apart",
                a.1, a.0, b.1, b.0
            ),
            GeometryError::IndistinctEnds { a, b, gap } if a == b => write!(
                f,
                "segment {} of tag {} is {gap:.3e} m long, and fnec takes two points within \
                 {:.0e} m for one. Use fewer, longer segments there; or, for wires without \
                 loss or loads in free space or over perfect ground, draw the whole antenna \
                 a thousand times larger (radii too) and divide the frequencies by a thousand, \
                 which has the same impedance",
                a.1,
                a.0,
                crate::hallen_session::JUNCTION_TOL_M
            ),
            GeometryError::IndistinctFromImage { segment, height } => write!(
                f,
                "an end of segment {} of tag {} is {height:.3e} m above the ground: higher than \
                 NEC joins it to the ground (a thousandth of the segment's length) and nearer \
                 its image than fnec tells two points apart ({:.0e} m); with another wire on the \
                 ground it would be solved as grounded too. Put the end at z = 0, or more than {:.0e} m above it",
                segment.1,
                segment.0,
                crate::hallen_session::JUNCTION_TOL_M,
                0.5 * crate::hallen_session::JUNCTION_TOL_M
            ),
            GeometryError::IndistinctEnds { a, b, gap } => write!(
                f,
                "segment {} of tag {} and segment {} of tag {} have ends {gap:.3e} m apart: \
                 further than NEC joins ends of segments this short (a thousandth of their \
                 length) and nearer than fnec tells two points apart ({:.0e} m), so it would \
                 solve them as joined. If they are meant to be joined, give both ends the same \
                 coordinates; if not, move them further apart, or use fewer, longer segments \
                 there",
                a.1,
                a.0,
                b.1,
                b.0,
                crate::hallen_session::JUNCTION_TOL_M
            ),
            GeometryError::OverlappingSegments {
                a,
                b,
                length,
                duplicate,
            } => {
                let remedy = if *duplicate {
                    "remove the duplicate, or the short wire that lies wholly inside the other"
                } else {
                    "end the second wire where the first ends, or split the first at that point"
                };
                write!(
                    f,
                    "segments overlap: segment {} of tag {} and segment {} of tag {} are on straight \
                     wires that lie along each other for {length:.3e} m and never leave each \
                     other's radii there — one conductor drawn \
                     on top of another, which no solver separates (nec2c answered such a deck \
                     650 + j1453 Ω where the antenna meant reads 203.8 + j383.2); {remedy}. A GR, \
                     GX or GM that copies a wire onto itself or onto the axis is the usual cause",
                    a.1, a.0, b.1, b.0
                )
            }
            GeometryError::NonTransitiveJunction { a, b, gap, band } => write!(
                f,
                "wire ends between segment {} of tag {} and segment {} of tag {} form a chain \
                 of near-misses: each end is within NEC's join distance (1e-3 of a segment's \
                 length) of the next, but these two are {gap:.3e} m apart, past {band:.3e} m, \
                 so the ends do not meet at one point, and nec2c hangs on it. Bring the ends \
                 to one point",
                a.1, a.0, b.1, b.0
            ),
            GeometryError::OneSegmentRunTopology {
                junction, tag, seg, ..
            } => {
                let what = if *junction {
                    "a junction where three or more wires meet"
                } else {
                    "a closed loop"
                };
                write!(
                    f,
                    "geometry contains {what} with a straight run one segment long (tag {tag} \
                     segment {seg}); the Hallén solve models loops and junctions on its section \
                     graph, which cannot take a one-segment run (its single row cannot fix the \
                     run's two constants), and without it the answer is unreliable — measured 2 \
                     to 18 times off nec2c, or no current at all on a feed on that run — so the \
                     deck is refused. Give every straight run at least two segments"
                )
            }
            GeometryError::TagOverflow { card, detail } => write!(
                f,
                "{card} card: {detail} leaves the u32 tag-number space (largest \
                 representable tag is {})",
                u32::MAX
            ),
        }
    }
}

impl std::error::Error for GeometryError {}

impl GeometryError {
    /// Whether only the Hallén geometry refuses this, the deck's own segments being
    /// well formed: a frontend drawing the deck, or solving it with the MPIE, can
    /// take [`build_deck_geometry`] instead. The one list, so a new Hallén-only
    /// refusal cannot be missed by one caller.
    pub fn is_hallen_only(&self) -> bool {
        matches!(
            self,
            GeometryError::OneSegmentRunTopology { .. }
                | GeometryError::RunSplitExceedsBudget { .. }
                | GeometryError::NoFreeCut { .. }
        )
    }

    /// Whether the MPIE solves a deck this refuses: a Hallén-only refusal of a
    /// deck the MPIE takes ([`crate::validate::mpie_compatible_deck`]).
    pub fn mpie_solves_it(&self) -> bool {
        matches!(
            self,
            GeometryError::OneSegmentRunTopology { mpie: true, .. }
                | GeometryError::RunSplitExceedsBudget { mpie: true, .. }
                | GeometryError::NoFreeCut { mpie: true, .. }
        )
    }

    /// The refusal as a frontend shows it, with `remedy` — that frontend's own
    /// way of reaching the MPIE — where the MPIE solves the deck. `Display` names
    /// no remedy: it had the CLI's flag baked in, which the GUI, `sweep
    /// --resonance` and the bindings cannot take (FND-271). The one place the
    /// remedy is joined on, so no frontend states it twice.
    pub fn with_mpie_remedy(&self, remedy: &str) -> String {
        if self.mpie_solves_it() {
            format!("{self}. The MPIE solves this deck: {remedy} (PH9-CHK-007)")
        } else {
            self.to_string()
        }
    }
}

/// Compute per-wire endpoint indices from a flat segment list.
///
/// A wire is a run of segments of one generated wire ([`Segment::wire`]: one
/// `GW`, `GA` or `GH` card, or one copy of one), each starting where the one
/// before it ended. The tag is not read: it is a label for addressing, and a
/// wire boundary that followed it solved a loop or a stepped element written on
/// one tag as one straight uniform run (FND-335). Returns a `Vec` of `(first, last)` inclusive global-index
/// pairs, one per wire, in deck order. An empty segment list returns an empty
/// `Vec`.
///
/// The continuity condition is FND-135's: a run of one tag used to be one wire
/// however far apart its segments were, so a same-tag `GM` copy translated away
/// from its original was solved as ONE conductor jumping the gap. A generated wire
/// is contiguous by construction, so the gap test is now a guard for segments
/// built by hand.
pub fn wire_endpoints_from_segs(segs: &[Segment]) -> Vec<(usize, usize)> {
    let gap = |a: &[f64; 3], b: &[f64; 3]| {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    };
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut current_wire = u32::MAX;
    let mut first = 0usize;
    for (i, seg) in segs.iter().enumerate() {
        let breaks = seg.wire != current_wire
            || (i > 0 && gap(&segs[i - 1].end, &seg.start) > crate::hallen_session::JUNCTION_TOL_M);
        if breaks {
            if current_wire != u32::MAX {
                out.push((first, i - 1));
            }
            current_wire = seg.wire;
            first = i;
        }
    }
    if current_wire != u32::MAX {
        out.push((first, segs.len() - 1));
    }
    split_at_touching_ends(segs, out)
}

/// Break a wire at an interior joint where a segment of ANOTHER wire starts or
/// ends (FND-192).
///
/// NEC connects coincident segment ends, wherever they are on their wires. A stem
/// whose end meets a bar at one of the bar's joints is joined to it — the usual
/// way to draw a T — and two wires crossing at a joint each has are joined into
/// four arms. fnec saw unconnected wires and solved them so, silently: a T drawn
/// that way gave 12.3 − j1123 Ω where nec2c gives 23.0 − j66.9. Breaking the wire
/// at the joint makes it a wire-end meeting like any other, for every consumer of
/// the wire list. A touch in the middle of a segment stays unconnected, as in NEC.
/// One pass: segment end points do not move when a wire is split.
fn split_at_touching_ends(segs: &[Segment], wires: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    let near = |a: &[f64; 3], b: &[f64; 3]| {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
            <= crate::hallen_session::JUNCTION_TOL_M
    };
    let mut out = Vec::with_capacity(wires.len());
    for &(f, l) in &wires {
        let mut start = f;
        for m in f..l {
            let joint = &segs[m].end;
            let touched = segs
                .iter()
                .enumerate()
                .any(|(i, o)| (i < f || i > l) && (near(&o.start, joint) || near(&o.end, joint)));
            if touched {
                out.push((start, m));
                start = m + 1;
            }
        }
        out.push((start, l));
    }
    out
}

/// How close two wire ends must be for [`merge_collinear_wire_endpoints`] to
/// treat them as one conductor, in metres.
///
/// Named, and not a local, because a safety property depends on its *relation*
/// to [`crate::hallen_session::JUNCTION_TOL_M`] rather than on its value: the
/// merged and raw endpoint lists may differ only on geometry the plane-wave
/// builder refuses, and that holds precisely because every merge event is also
/// a detected junction. Widen this past the junction tolerance and the two
/// endpoint lists diverge on geometry that still solves.
/// The `const _: () = assert!(..)` below is the check, and it is a compile error
/// rather than a test so that it cannot be filtered out of a run.
pub const MERGE_POS_TOL_M: f64 = 1e-6;

// Checked where it cannot be skipped: a test can be filtered out, a const
// assertion cannot — widen the merge tolerance past the junction tolerance and
// the crate stops compiling. `merged_and_raw_endpoints_differ_only_on_junctioned_geometry`
// gates the same invariant over real geometry, but it can only see geometry that
// exists, and no corpus deck has an endpoint gap between the two tolerances.
const _: () = assert!(
    MERGE_POS_TOL_M <= crate::hallen_session::JUNCTION_TOL_M,
    "merge tolerance exceeds the junction tolerance: two wire ends could then be merged \
     into one conductor without being detected as a junction, so the merged and raw \
     endpoint lists would differ on geometry the plane-wave builder still accepts"
);

/// From which ratio two radii that meet are a step whatever their difference: 1 %.
/// Hallén's error at a step it does not model grows with the change itself, about
/// ln(a₁/a₂), and is a fifth of an ohm on a dipole's reactance at 1 %.
pub(crate) const RADIUS_STEP_RATIO: f64 = 1.01;

/// Whether two pieces of wire are one conductor's by their radii: apart by less than
/// [`MERGE_POS_TOL_M`] and by no more than [`RADIUS_STEP_RATIO`] (FND-517).
///
/// The ONE rule. Who is merged into one straight wire ([`continues_straight`]), who gets a
/// node on the section graph, which solve a deck takes and what the linear basis does at the
/// node must agree: a step for one and none for the other is a wire solved unmerged. The
/// micrometre alone read every step on thin wire as none, wires of 0.1 and 0.5 µm radius
/// too, 42 % off. From 0.1 mm radius up it is the narrower of the two.
pub(crate) fn same_radius(a: f64, b: f64) -> bool {
    (a - b).abs() < MERGE_POS_TOL_M && a.max(b) <= RADIUS_STEP_RATIO * a.min(b)
}

/// Whether two segments that meet are one conductor's by their radii: [`same_radius`], and
/// on a taper equal but for a rounding (FND-549).
///
/// A taper in many steps, each too small to count, was solved as one radius, and a finer mesh
/// made it so: up to 15 % off. Counting a step only each time the radius has moved by 1 % keeps
/// a tenth of the effect at five pieces a step, as each node models the step at it alone. And
/// counting every step on every wire moves one whose radii are nearly alike by up to 0.8 %,
/// what the two routes are apart.
///
/// So a rounding is no step on a taper either, which may be a plain wire with one step at its
/// far end. The mesh has 10 000 pieces at most and a taper three to a segment, so what is
/// passed over never adds up to 1 %.
pub(crate) fn one_radius(a: &Segment, b: &Segment) -> bool {
    const ROUNDING: f64 = 1e-6;
    let (lo, hi) = (a.radius.min(b.radius), a.radius.max(b.radius));
    same_radius(lo, hi) && (!(a.tapered || b.tapered) || hi - lo <= ROUNDING * hi)
}

/// Mark the segments of every wire whose radii spread over more than [`same_radius`] allows
/// ([`Segment::tapered`]).
///
/// The wire goes on through each point where two segments end, whatever their radii, cards,
/// order and sense, so one antenna has one answer however it is written. Round a bend too: a
/// slanted taper drawn a wire a piece has a kink at every joint where its coordinates are
/// rounded, and where a kink ended the taper such masts were up to 26 % off.
fn mark_tapers(segments: &mut [Segment]) {
    fn root(of: &mut [usize], mut i: usize) -> usize {
        while of[i] != i {
            of[i] = of[of[i]];
            i = of[i];
        }
        i
    }
    let spread = |r: [f64; 2], s: &Segment| [r[0].min(s.radius), r[1].max(s.radius)];
    let none = [f64::INFINITY, 0.0];
    let all = segments.iter().fold(none, spread);
    if segments.is_empty() || same_radius(all[0], all[1]) {
        return;
    }
    // Every end with its segment, in the order of a coordinate along no axis and no common
    // slope; two ends at one point are no further apart in it than `reach`.
    let along = |p: [f64; 3]| 0.36 * p[0] + 0.52 * p[1] + 0.77 * p[2];
    let reach = 1.01 * MERGE_POS_TOL_M;
    let mut ends: Vec<(f64, [f64; 3], usize)> = (segments.iter().enumerate())
        .flat_map(|(i, s)| [s.start, s.end].map(|p| (along(p), p, i)))
        .collect();
    ends.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut wire: Vec<usize> = (0..segments.len()).collect();
    for (e, &(u, p, i)) in ends.iter().enumerate() {
        let after = ends[e + 1..].iter().take_while(|o| o.0 - u < reach);
        let before = ends[..e].iter().rev().take_while(|o| u - o.0 < reach);
        let mut others = after
            .chain(before)
            .filter(|o| dist2(o.1, p) < MERGE_POS_TOL_M * MERGE_POS_TOL_M);
        // Two ends at the point; more are a junction, where every wire ends.
        if let (Some(other), None) = (others.next(), others.next()) {
            let (a, b) = (root(&mut wire, i), root(&mut wire, other.2));
            wire[a] = b;
        }
    }
    let wire: Vec<usize> = (0..wire.len()).map(|i| root(&mut wire, i)).collect();
    let mut radii = vec![none; segments.len()];
    for (s, &w) in segments.iter().zip(&wire) {
        radii[w] = spread(radii[w], s);
    }
    for (s, w) in segments.iter_mut().zip(wire) {
        s.tapered = !same_radius(radii[w][0], radii[w][1]);
    }
}

/// Merge tag-based wire chains that are **collinear continuations** of one another
/// into single logical wires, for the Hallén homogeneous solution (PH9-CHK-002).
///
/// Two consecutive wire blocks are merged when the first block's last segment
/// connects **end-to-start** to the next block's first segment, the two segments
/// share direction (collinear) and radius, and they are contiguous in the segment
/// array. The result is the natural single-wire grouping for a straight conductor
/// that was split across several `GW` cards — so `cos(k·s)` and the homogeneous
/// constant are shared across the whole conductor rather than reset at each split.
///
/// For any geometry without such collinear splits (single wires, parallel arrays,
/// bends, T/Y junctions) this returns exactly [`wire_endpoints_from_segs`] — the
/// merge is a strict no-op there.
pub fn merge_collinear_wire_endpoints(segs: &[Segment]) -> Vec<(usize, usize)> {
    merge_wires(segs, continues_straight)
}

/// [`merge_collinear_wire_endpoints`] by the rule `goes_on` for two segments that meet.
fn merge_wires(segs: &[Segment], goes_on: fn(&Segment, &Segment) -> bool) -> Vec<(usize, usize)> {
    let base = wire_endpoints_from_segs(segs);
    if base.len() < 2 {
        return base;
    }
    // How many wire ends meet at a point. A joint where a third wire ends is a
    // junction, not a continuation, however straight the two halves are: after
    // `wire_endpoints_from_segs` splits a bar where a stem meets it (FND-192),
    // the merge must not weld the halves back over the stem.
    let ends_at = |p: [f64; 3]| {
        base.iter()
            .flat_map(|&(f, l)| [segs[f].start, segs[l].end])
            .filter(|&e| dist2(e, p) < MERGE_POS_TOL_M * MERGE_POS_TOL_M)
            .count()
    };
    let mut merged: Vec<(usize, usize)> = Vec::new();
    let mut cur = base[0];
    for &next in &base[1..] {
        // last segment of the current (possibly merged) block, first of the candidate
        if cur.1 + 1 == next.0
            && goes_on(&segs[cur.1], &segs[next.0])
            && ends_at(segs[cur.1].end) == 2
        {
            cur = (cur.0, next.1); // extend the merged chain
        } else {
            merged.push(cur);
            cur = next;
        }
    }
    merged.push(cur);
    merged
}

/// Whether segment `b` continues segment `a` as the same straight conductor:
/// `b` starts where `a` ends, points the same way, and has the same radius.
///
/// The ONE rule for "straight" (FND-172, FND-175). The collinear merge above and
/// [`ConductorPath::is_trivial`] each had their own: the merge required the
/// direction within 1e-6 rad and equal radii, `is_trivial` the direction within
/// 4.5e-5 rad and no radius at all. A path between the two — a kink of 1e-6 to
/// 4.5e-5 rad, which 4-decimal coordinates produce, or a stepped radius — was
/// called trivial, then not merged, and took the plain basis's pairwise junction
/// row: 0.32 − j930 Ω on a kinked 10 m wire where nec2c gives 119.8 − j71.1.
///
/// By [`one_radius`], as the solve reads it; [`drawn_straight`] is the wire as drawn.
pub(crate) fn continues_straight(a: &Segment, b: &Segment) -> bool {
    drawn_straight(a, b) && one_radius(a, b)
}

/// [`continues_straight`] for the wire as drawn: a taper in small steps is one wire
/// ([`same_radius`]). What judges the drawing asks this one: which wires overlap or touch
/// ([`StraightRuns`]) and what lies beside a free end ([`short_free_ends`]).
fn drawn_straight(a: &Segment, b: &Segment) -> bool {
    const DIR_TOL: f64 = 1e-6;
    dist2(a.end, b.start) < MERGE_POS_TOL_M * MERGE_POS_TOL_M
        && dir_aligned(a.direction, b.direction, DIR_TOL)
        && same_radius(a.radius, b.radius)
}

fn dist2(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

fn dir_aligned(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    // Same direction (not merely parallel): the cross product ~0 and dot > 0.
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    dist2(cross, [0.0, 0.0, 0.0]) < tol * tol && dot > 0.0
}

/// A detected physical junction between two wire endpoints.
///
/// Encodes the current-continuity constraint that must be applied in
/// the Hallén augmented system instead of an I = 0 endpoint constraint.
///
/// The constraint is: `I[seg_a] + sign * I[seg_b] = 0`
///
/// - `sign = -1.0` for an end-to-start connection (current flows continuously
///   from wire A into wire B): `I[A_last] - I[B_first] = 0`.
/// - `sign = +1.0` for an end-to-end or start-to-start connection (current
///   reverses at the junction): `I[A_last] + I[B_last] = 0`.
#[derive(Debug, Clone, PartialEq)]
pub struct WireJunction {
    /// Segment index of the endpoint on wire A (first or last segment of A).
    pub seg_a: usize,
    /// Segment index of the endpoint on wire B (first or last segment of B).
    pub seg_b: usize,
    /// Sign for the continuity constraint. See struct-level docs.
    pub sign: f64,
}

/// Detect physical wire junctions from segment geometry and wire endpoints.
///
/// Two wire endpoints are considered a junction when the physical point
/// represented by each endpoint is within
/// [`crate::hallen_session::JUNCTION_TOL_M`] of the other. The tolerance is not a
/// parameter: it decides which solver runs, and as a parameter it was a bare
/// `1e-6` repeated at every call site (FND-079) — one change away from two
/// callers disagreeing about whether two wires touch.
/// For segment index `first`, the physical point is `segs[first].start`.
/// For segment index `last`, the physical point is `segs[last].end`.
///
/// Returns one `WireJunction` per detected junction pair. Each (seg_a, seg_b)
/// pair appears at most once. Self-junctions (wire A connecting to itself
/// for a degenerate single-segment wire) are not emitted.
pub fn detect_wire_junctions(
    segs: &[Segment],
    wire_endpoints: &[(usize, usize)],
) -> Vec<WireJunction> {
    let tol = crate::hallen_session::JUNCTION_TOL_M;
    // Build the list of (segment_index, point, is_start) for every wire endpoint.
    // is_start = true  → this is the first segment of a wire; its physical node
    //                     is segs[seg].start.
    // is_start = false → this is the last segment of a wire; its physical node
    //                     is segs[seg].end.
    struct EndpointNode {
        seg: usize,
        point: [f64; 3],
        is_start: bool,
    }

    let mut nodes: Vec<EndpointNode> = Vec::with_capacity(wire_endpoints.len() * 2);
    for &(first, last) in wire_endpoints {
        nodes.push(EndpointNode {
            seg: first,
            point: segs[first].start,
            is_start: true,
        });
        nodes.push(EndpointNode {
            seg: last,
            point: segs[last].end,
            is_start: false,
        });
    }

    let pt_dist = |a: &[f64; 3], b: &[f64; 3]| {
        let dx = a[0] - b[0];
        let dy = a[1] - b[1];
        let dz = a[2] - b[2];
        (dx * dx + dy * dy + dz * dz).sqrt()
    };

    let mut junctions: Vec<WireJunction> = Vec::new();

    for i in 0..nodes.len() {
        for j in (i + 1)..nodes.len() {
            // Skip two endpoints that belong to the same segment (degenerate wire).
            if nodes[i].seg == nodes[j].seg {
                continue;
            }
            if pt_dist(&nodes[i].point, &nodes[j].point) > tol {
                continue;
            }
            // Determine sign from the endpoint types.
            //   end-to-start or start-to-end → sign = -1.0 (continuous flow)
            //   end-to-end or start-to-start → sign = +1.0 (anti-parallel)
            let sign = if nodes[i].is_start == nodes[j].is_start {
                1.0_f64
            } else {
                -1.0_f64
            };
            junctions.push(WireJunction {
                seg_a: nodes[i].seg,
                seg_b: nodes[j].seg,
                sign,
            });
        }
    }

    junctions
}

/// A logical conductor: a maximal chain of physical wires connected end-to-end
/// through **degree-2** junctions (bends, start-to-start / end-to-end splits, or
/// collinear continuations), forming a single continuous current path.
///
/// This is the general-junction generalization of [`merge_collinear_wire_endpoints`]
/// (PH9-CHK-002). Where the collinear merge only joins straight end-to-start `GW`
/// chains, a `ConductorPath` walks *any* degree-2 chain — including reversed
/// (start-to-start) and bent connections — and carries the per-segment traversal
/// **sign** and signed **arc-length** needed to make the Hallén homogeneous basis
/// (`cos(k·s)`) continuous across the junction.
///
/// The current on segment `m` in its own (NEC) direction is `sign[m] · I_path(s)`,
/// where `I_path` is the continuous path current and `s = s_mid[m]` is the signed
/// arc-length of the segment midpoint measured from the path's arc-length centre.
#[derive(Debug, Clone, PartialEq)]
pub struct ConductorPath {
    /// Global segment indices along the path, in traversal order.
    pub segs: Vec<usize>,
    /// Per-listed-segment sign: `+1.0` if the segment's own direction aligns with
    /// path traversal, `-1.0` if it is traversed in reverse. Parallel to `segs`.
    pub signs: Vec<f64>,
    /// Signed arc-length at each segment midpoint, measured from the path's
    /// arc-length centre (`s = 0` at the middle of the total path length).
    /// Parallel to `segs`.
    pub s_mid: Vec<f64>,
    /// The two terminal (free-end) segment indices where the `I = 0` boundary
    /// condition applies (the outermost segments of the open chain).
    pub free_ends: (usize, usize),
}

impl ConductorPath {
    /// Whether this path is a plain single wire or a collinear end-to-start chain
    /// — i.e. all segments traversed forward (`sign = +1`) in contiguous ascending
    /// index order. Such a path is handled identically by the pre-existing
    /// collinear-merge Hallén code, so the general path solver is only needed when
    /// at least one path is **not** trivial (a reversed or bent junction).
    pub fn is_trivial(&self, segs: &[Segment]) -> bool {
        if self.signs.iter().any(|&s| s != 1.0) {
            return false;
        }
        // Straight as well as forward and contiguous. Without this, a BENT
        // end-to-start chain — the usual way to write an inverted-V — counted as
        // trivial, took the plain per-wire basis with a pairwise junction row, and
        // came out as garbage (-20.9 - j1274.6 where nec2c and the same antenna
        // written start-to-start give 86.8 + j197.2).
        //
        // And straight by the same rule the collinear merge uses, so a path is
        // trivial exactly when the plain route would merge it into one conductor
        // (FND-172, FND-175): see [`continues_straight`].
        self.segs
            .windows(2)
            .all(|w| w[1] == w[0] + 1 && continues_straight(&segs[w[0]], &segs[w[1]]))
    }
}

/// A reordering of the segments that puts every chain of wires in walk order,
/// for a basis that holds a conductor as one index range (FND-233).
///
/// The plain merged basis (the sinusoidal solve) can only weld wires that are
/// adjacent in the segment array, so three collinear wires written out of order
/// were one conductor when listed in chain order and a "split" refused when the
/// first was listed last. Solving the reordered segments and restoring the
/// currents is the same system re-indexed: every matrix entry, load column and
/// source is a function of the segments, never of their positions — provided the
/// WHOLE solve, from assembly on, runs on [`SegmentOrder::segments`].
///
/// The order is read from [`build_conductor_paths`], so the rule for what joins
/// is that walk's, not a third copy. Each chain is put in walk order, walked so
/// that its lowest deck segment runs forward, and every segment the walk crosses
/// against its own direction is FLIPPED (FND-249): a dipole written as two halves
/// meeting start-to-start — the natural `GX` spelling — becomes one forward chain
/// the plain basis welds. A flip turns the segment end for end, which negates the
/// sign of everything measured along it: a source voltage entering the solve goes
/// in through [`SegmentOrder::flips_source`], and the currents come back through
/// [`SegmentOrder::restore_currents`], so the report keeps each segment's own
/// start→end sense, as nec2c prints it. Loads and radii carry no sign. It is the
/// identity whenever every chain is already contiguous and forward, so a deck that
/// solved before is solved on the same indices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SegmentOrder {
    /// `order[i]` is the deck index of solve index `i`; `None` is the identity.
    order: Option<Vec<usize>>,
    /// `flip[i]`: solve segment `i` runs against its deck direction. Empty when
    /// nothing is flipped.
    flip: Vec<bool>,
}

impl SegmentOrder {
    /// The chain order of `segs`.
    pub fn chains(segs: &[Segment]) -> Self {
        let Some(paths) = build_conductor_paths(segs) else {
            // A junction or loop: no plain-basis chain to restore.
            return Self::default();
        };
        // Each chain as (deck index, flipped) in walk order, walked so that its
        // lowest deck segment is crossed forward: deterministic, and on `GW` + `GX`
        // it keeps the first-written (usually fed) wire in its own frame.
        let mut chains: Vec<Vec<(usize, bool)>> = paths
            .into_iter()
            .map(|p| {
                let mut c: Vec<(usize, bool)> = p
                    .segs
                    .iter()
                    .zip(&p.signs)
                    .map(|(&i, &s)| (i, s < 0.0))
                    .collect();
                let lowest = c.iter().min_by_key(|e| e.0).map(|e| e.1);
                if lowest == Some(true) {
                    c.reverse();
                    for e in &mut c {
                        e.1 = !e.1;
                    }
                }
                c
            })
            .collect();
        chains.sort_by_key(|c| c.iter().map(|e| e.0).min());
        let (order, flip): (Vec<usize>, Vec<bool>) = chains.into_iter().flatten().unzip();
        let mut seen = vec![false; segs.len()];
        let is_permutation = order.len() == segs.len()
            && order
                .iter()
                .all(|&i| i < seen.len() && !std::mem::replace(&mut seen[i], true));
        if !is_permutation {
            return Self::default();
        }
        let identity = order.iter().enumerate().all(|(i, &o)| i == o);
        let flip = if flip.iter().any(|&f| f) {
            flip
        } else {
            Vec::new()
        };
        Self {
            order: (!identity || !flip.is_empty()).then_some(order),
            flip,
        }
    }

    /// Whether solve segment `i` is flipped against its deck direction.
    pub fn is_flipped(&self, i: usize) -> bool {
        self.flip.get(i).copied().unwrap_or(false)
    }

    /// A source on solve segment `i`, as the flipped frame sees it: a gap voltage
    /// drives current along the segment's own direction, so a flipped segment
    /// takes it negated.
    pub fn flips_source(&self, i: usize, v: num_complex::Complex64) -> num_complex::Complex64 {
        if self.is_flipped(i) {
            -v
        } else {
            v
        }
    }

    /// A deck-ordered per-segment SIGNED quantity (a gap-voltage vector) in solve
    /// order and frame.
    pub fn apply_signed(
        &self,
        deck_ordered: &[num_complex::Complex64],
    ) -> Vec<num_complex::Complex64> {
        let mut out = self.apply(deck_ordered);
        for (i, v) in out.iter_mut().enumerate() {
            *v = self.flips_source(i, *v);
        }
        out
    }

    /// Solve-ordered currents back in deck order and each segment's own sense.
    pub fn restore_currents(
        &self,
        solve_ordered: &[num_complex::Complex64],
    ) -> Vec<num_complex::Complex64> {
        let unflipped: Vec<num_complex::Complex64> = solve_ordered
            .iter()
            .enumerate()
            .map(|(i, &c)| self.flips_source(i, c))
            .collect();
        self.restore(&unflipped)
    }

    /// Whether solve order is deck order.
    pub fn is_identity(&self) -> bool {
        self.order.is_none()
    }

    /// A deck-ordered per-segment vector in solve order.
    pub fn apply<T: Clone>(&self, deck_ordered: &[T]) -> Vec<T> {
        match &self.order {
            None => deck_ordered.to_vec(),
            Some(o) => o.iter().map(|&i| deck_ordered[i].clone()).collect(),
        }
    }

    /// A solve-ordered per-segment vector back in deck order.
    pub fn restore<T: Clone>(&self, solve_ordered: &[T]) -> Vec<T> {
        match &self.order {
            None => solve_ordered.to_vec(),
            Some(o) => {
                let mut out = solve_ordered.to_vec();
                for (i, &d) in o.iter().enumerate() {
                    out[d] = solve_ordered[i].clone();
                }
                out
            }
        }
    }

    /// The segments in solve order, each `global_index` its new position and each
    /// flipped one turned end for end (midpoint and length unchanged).
    pub fn segments(&self, segs: &[Segment]) -> Vec<Segment> {
        let mut out = self.apply(segs);
        for (i, s) in out.iter_mut().enumerate() {
            s.global_index = i;
            if self.is_flipped(i) {
                std::mem::swap(&mut s.start, &mut s.end);
                s.direction = [-s.direction[0], -s.direction[1], -s.direction[2]];
            }
        }
        out
    }
}

/// Decompose the geometry into [`ConductorPath`]s for the general-junction Hallén
/// solve (PH9-CHK-002).
///
/// Returns `Some(paths)` **only** when every junction node in the deck is a simple
/// **degree-2** connection and every conductor is an **open chain** (exactly two
/// free ends). This is the supported class for the continuous-basis fix: single
/// wires, collinear splits, bent dipoles / inverted-V, and end-to-end or
/// start-to-start splits.
///
/// Returns `None` when the topology is out of scope for this slice — any node
/// where **three or more** wire ends meet (T/Y junctions), or a **closed loop**
/// (a conductor with no free end). Those cases fall back to the guarded per-wire
/// path and still require the general junction-basis work.
///
/// A single straight wire maps to one path with all `signs = +1` and `s_mid`
/// identical to the straight-axis coordinate used by [`build_hallen_rhs`], so the
/// decomposition is a numeric no-op for the non-junction case.
///
/// [`build_hallen_rhs`]: crate::build_hallen_rhs
pub fn build_conductor_paths(segs: &[Segment]) -> Option<Vec<ConductorPath>> {
    let wires = wire_endpoints_from_segs(segs);
    let w = wires.len();
    if w == 0 {
        return Some(Vec::new());
    }

    const TOL: f64 = crate::hallen_session::JUNCTION_TOL_M;

    // Endpoint identity: 2 per wire. `end = 0` is the wire start (segs[first].start),
    // `end = 1` is the wire end (segs[last].end).
    let ep_point = |wi: usize, end: usize| -> [f64; 3] {
        let (first, last) = wires[wi];
        if end == 0 {
            segs[first].start
        } else {
            segs[last].end
        }
    };

    // Cluster the 2·W endpoints into coincident nodes. `node_of[wi*2 + end]` is the
    // node id; `node_members[node]` lists the (wi, end) endpoints at that node.
    let mut node_of = vec![usize::MAX; 2 * w];
    let mut node_members: Vec<Vec<(usize, usize)>> = Vec::new();
    for wi in 0..w {
        for end in 0..2 {
            let id = wi * 2 + end;
            if node_of[id] != usize::MAX {
                continue;
            }
            let p = ep_point(wi, end);
            let node = node_members.len();
            let mut members = vec![(wi, end)];
            node_of[id] = node;
            // Find all other unassigned endpoints coincident with p.
            for wj in 0..w {
                for endj in 0..2 {
                    let idj = wj * 2 + endj;
                    if node_of[idj] != usize::MAX {
                        continue;
                    }
                    if dist2(p, ep_point(wj, endj)) < TOL * TOL {
                        node_of[idj] = node;
                        members.push((wj, endj));
                    }
                }
            }
            node_members.push(members);
        }
    }

    // Any node where 3+ ends meet is out of scope for this slice (T/Y junction).
    if node_members.iter().any(|m| m.len() >= 3) {
        return None;
    }

    // Group wires into connected chains via degree-2 nodes (union-find).
    let mut parent: Vec<usize> = (0..w).collect();
    fn find(parent: &mut [usize], x: usize) -> usize {
        let mut r = x;
        while parent[r] != r {
            r = parent[r];
        }
        let mut c = x;
        while parent[c] != c {
            let next = parent[c];
            parent[c] = r;
            c = next;
        }
        r
    }
    for members in &node_members {
        if members.len() == 2 {
            let (a, _) = members[0];
            let (b, _) = members[1];
            // A degree-2 node joining a wire to itself is a closed single-wire loop.
            if a == b {
                return None;
            }
            let ra = find(&mut parent, a);
            let rb = find(&mut parent, b);
            parent[ra] = rb;
        }
    }

    // For each component, order the wires into a linear chain and emit a path.
    let mut comp_wires: std::collections::BTreeMap<usize, Vec<usize>> =
        std::collections::BTreeMap::new();
    for wi in 0..w {
        let r = find(&mut parent, wi);
        comp_wires.entry(r).or_default().push(wi);
    }

    let mut paths: Vec<ConductorPath> = Vec::new();
    for (_, group) in comp_wires {
        // Count free ends (degree-1 nodes) in this component. A valid open chain
        // has exactly two; anything else (cycle, isolated closed loop) is skipped.
        let mut free_ends: Vec<(usize, usize)> = Vec::new(); // (wi, end)
        for &wi in &group {
            for end in 0..2 {
                let node = node_of[wi * 2 + end];
                if node_members[node].len() == 1 {
                    free_ends.push((wi, end));
                }
            }
        }
        if free_ends.len() != 2 {
            return None;
        }

        // Walk from one free end through the chain, appending segments with signs
        // and cumulative arc-length. Track visited wires to avoid revisiting.
        let (start_wi, start_end) = free_ends[0];
        let mut ordered_segs: Vec<usize> = Vec::new();
        let mut signs: Vec<f64> = Vec::new();
        let mut u_mid: Vec<f64> = Vec::new(); // arc-length at midpoint (from path start)
        let mut arc = 0.0f64;

        let mut cur_wi = start_wi;
        // Enter from `start_end`; we traverse *away* from the entry node.
        // entry end 0 (wire start) → forward (start→end), sign +1.
        // entry end 1 (wire end)   → reverse (end→start), sign -1.
        let mut enter_end = start_end;
        let mut visited = vec![false; w];
        loop {
            visited[cur_wi] = true;
            let (first, last) = wires[cur_wi];
            let forward = enter_end == 0;
            let sign = if forward { 1.0 } else { -1.0 };
            // Segment order along traversal.
            let seg_iter: Vec<usize> = if forward {
                (first..=last).collect()
            } else {
                (first..=last).rev().collect()
            };
            for m in seg_iter {
                let half = segs[m].length * 0.5;
                u_mid.push(arc + half);
                arc += segs[m].length;
                ordered_segs.push(m);
                signs.push(sign);
            }
            // Exit node is the opposite end of this wire.
            let exit_end = 1 - enter_end;
            let exit_node = node_of[cur_wi * 2 + exit_end];
            // Find the next wire at the exit node (degree-2) that we have not visited.
            let members = &node_members[exit_node];
            if members.len() == 1 {
                break; // reached the other free end
            }
            // degree-2: pick the partner wire.
            let mut next: Option<(usize, usize)> = None;
            for &(mwi, mend) in members {
                if mwi != cur_wi && !visited[mwi] {
                    next = Some((mwi, mend));
                }
            }
            match next {
                Some((nwi, nend)) => {
                    cur_wi = nwi;
                    // We arrive at the partner's `nend`; traverse away from it.
                    enter_end = nend;
                }
                None => break, // no unvisited partner (defensive; should be a free end)
            }
        }

        // Re-centre arc-length so s = 0 is the path midpoint.
        let s_mid: Vec<f64> = u_mid.iter().map(|u| u - arc * 0.5).collect();
        let free_a = *ordered_segs.first().unwrap();
        let free_b = *ordered_segs.last().unwrap();
        paths.push(ConductorPath {
            segs: ordered_segs,
            signs,
            s_mid,
            free_ends: (free_a, free_b),
        });
    }

    Some(paths)
}

/// Why a geometry is out of scope for the [`ConductorPath`] (degree-2) Hallén
/// solve — used for accurate user-facing diagnostics (PH9-CHK-002 guardrail).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsupportedTopology {
    /// A node where **three or more** wire ends meet (a T/Y junction). The current
    /// splits among the arms with a Kirchhoff constraint that the continuous
    /// single-path basis cannot represent.
    HighDegreeJunction,
    /// A **closed loop** — a conductor with no free end. The Hallén homogeneous
    /// solution needs a periodic (rather than `I = 0`) closure that is not yet
    /// modelled.
    ClosedLoop,
}

/// Classify why [`build_conductor_paths`] rejects a geometry, so callers can warn
/// with a class-specific message instead of silently returning an unreliable solve.
///
/// Returns `None` exactly when the geometry **is** supported (single wires,
/// collinear chains, or any degree-2 junctioned conductor path). When
/// [`build_conductor_paths`] returns `None`, the only causes are a node where 3+
/// wire ends meet ([`UnsupportedTopology::HighDegreeJunction`]) or a conductor with
/// no free end ([`UnsupportedTopology::ClosedLoop`]); the high-degree case is
/// reported in preference when both are present.
pub fn classify_unsupported_topology(segs: &[Segment]) -> Option<UnsupportedTopology> {
    if build_conductor_paths(segs).is_some() {
        return None;
    }
    if has_high_degree_node(segs) {
        Some(UnsupportedTopology::HighDegreeJunction)
    } else {
        Some(UnsupportedTopology::ClosedLoop)
    }
}

/// Whether any coincident-endpoint node joins **three or more** wire ends (a T/Y
/// junction), using the same endpoint clustering as [`build_conductor_paths`].
fn has_high_degree_node(segs: &[Segment]) -> bool {
    let wires = wire_endpoints_from_segs(segs);
    let w = wires.len();
    if w == 0 {
        return false;
    }
    const TOL: f64 = crate::hallen_session::JUNCTION_TOL_M;
    let ep_point = |wi: usize, end: usize| -> [f64; 3] {
        let (first, last) = wires[wi];
        if end == 0 {
            segs[first].start
        } else {
            segs[last].end
        }
    };
    let mut assigned = vec![false; 2 * w];
    for wi in 0..w {
        for end in 0..2 {
            let id = wi * 2 + end;
            if assigned[id] {
                continue;
            }
            let p = ep_point(wi, end);
            let mut count = 1;
            assigned[id] = true;
            for wj in 0..w {
                for endj in 0..2 {
                    let idj = wj * 2 + endj;
                    if assigned[idj] {
                        continue;
                    }
                    if dist2(p, ep_point(wj, endj)) < TOL * TOL {
                        assigned[idj] = true;
                        count += 1;
                    }
                }
            }
            if count >= 3 {
                return true;
            }
        }
    }
    false
}

///
/// Cards are processed in deck order:
/// - `GW` appends new segments.
/// - `GM` transforms (rotate + translate) a range of existing wires, optionally
///   creating numbered copies when `tag_increment > 0`.
/// - `GR I1 I2` makes the structure so far occur `I2` times in all, 360°/`I2`
///   apart about z (NEC-2's reading, FND-247).
/// - `GS` scales and `GX` reflects everything defined so far.
///
/// Segments are assigned consecutive `global_index` values in output order.
///
/// The mesh of the `pulse` and `sinusoidal` bases; the linear one's is [`build_port_geometry`].
pub fn build_geometry(deck: &NecDeck) -> Result<Vec<Segment>, GeometryError> {
    build_cut(deck, |_| Vec::new())
}

/// The most segments with a lumped load that are cut round it: past them a deck loads its
/// wires all along, and each cut costs four to some twenty unknowns.
pub const MAX_CUT_LOADS: usize = 64;

/// The geometry the linear Hallén basis solves (FND-588): [`build_geometry`]'s, and each
/// segment with a source, a `TL`/`NT` port or a lumped load on it (`LD` 0, 1, 4 and `laplace`,
/// the `--loads-config` loads) cut round that gap ([`Cut::Port`]), unless it is shorter than
/// the gap.
///
/// Loads stay uncut where there are more than [`MAX_CUT_LOADS`], and every port where the cuts
/// would take the deck past [`MAX_SEGMENTS`]: it solved before, and still does.
pub fn build_port_geometry(
    deck: &NecDeck,
    laplace: &[crate::loads::LaplaceLoad],
) -> Result<Vec<Segment>, GeometryError> {
    build_cut(deck, |segs| {
        let loaded = crate::loads::lumped_load_segments(deck, laplace, segs);
        let mut driven = crate::hallen_session::feed_segments(deck, segs);
        // A card whose ports do not resolve is refused by the solve, in its own words.
        for p in crate::network::port_segments(deck, segs).unwrap_or_default() {
            driven.extend([p.seg_a, p.seg_b]);
        }
        let mut choices = vec![driven.clone()];
        if loaded.len() <= MAX_CUT_LOADS {
            driven.extend(loaded);
            choices.insert(0, driven);
        }
        choices
    })
}

/// How many segments of [`build_port_geometry`]'s with a source, a port or a lumped load on
/// them are as long as the gap and not cut round it: too many loads, too many segments, or
/// another wire in the way of every cut.
pub(crate) fn uncut_ports(
    deck: &NecDeck,
    laplace: &[crate::loads::LaplaceLoad],
    segs: &[Segment],
) -> usize {
    let mut at = crate::loads::lumped_load_segments(deck, laplace, segs);
    at.extend(crate::hallen_session::feed_segments(deck, segs));
    for p in crate::network::port_segments(deck, segs).unwrap_or_default() {
        at.extend([p.seg_a, p.seg_b]);
    }
    at.sort_unstable();
    at.dedup();
    let cut = |i: usize| {
        let second = i.checked_sub(2).map(|j| segs[j].part);
        matches!(second, Some(SegmentPart::Flank { to_centre: 2, .. }))
    };
    at.into_iter()
        .filter(|&i| segs[i].length >= crate::port_gap::GAP_RADII * segs[i].radius && !cut(i))
        .count()
}

/// [`build_geometry`], with the segments of the first of `ports`' choices that stays within
/// [`MAX_SEGMENTS`] cut round a port. It is asked of the deck's segments, numbered.
fn build_cut(
    deck: &NecDeck,
    ports: impl FnOnce(&[Segment]) -> Vec<Vec<usize>>,
) -> Result<Vec<Segment>, GeometryError> {
    let segments = number(build_unnumbered(deck, true)?);
    let mut split = free_end_segments(&segments, ground_joins_wire_ends(deck));
    let cut = runs_to_split(&segments, &split);
    let runs = cut.len() as u64;
    for i in cut {
        split[i] = true;
    }
    // Asked again only of a deck the runs made longer: the ends add four to a wire.
    let solved = segments.len() as u64 + 2 * split.iter().filter(|&&s| s).count() as u64;
    if runs > 0 && solved > MAX_SEGMENTS as u64 {
        return Err(GeometryError::RunSplitExceedsBudget {
            runs,
            solved,
            mpie: crate::validate::mpie_compatible_deck(deck),
        });
    }
    let cut = |ports: &[usize]| {
        let mut at_port = vec![false; segments.len()];
        for &i in ports {
            at_port[i] = true;
        }
        cut_points(&segments, &split, &at_port).map_err(|i| GeometryError::NoFreeCut {
            segment: nec_name(&segments, i),
            mpie: crate::validate::mpie_compatible_deck(deck),
        })
    };
    let mut cuts = None;
    for choice in ports(&segments) {
        let tried = cut(&choice)?;
        let added: usize = tried.iter().flatten().map(|c| c.added()).sum();
        if segments.len() + added <= MAX_SEGMENTS {
            cuts = Some(tried);
            break;
        }
    }
    let cuts = match cuts {
        Some(cuts) => cuts,
        None => cut(&[])?,
    };
    let segs = number(refine(segments, &cuts));
    // What the split is for, asked as it was before there was one: no run of one segment
    // is left that a loop or a junction cannot be solved with.
    match one_segment_run_topology(deck, &segs) {
        Some(e) => Err(e),
        None => Ok(segs),
    }
}

/// The straight runs one segment long that are split for no other reason: not at a free
/// end (`at_free_end`, split since FND-227), and not under [`MIN_SPLIT_SEGMENT_M`].
fn runs_to_split(segments: &[Segment], at_free_end: &[bool]) -> Vec<usize> {
    let mut runs = one_segment_runs(segments);
    // A third under the junction tolerance would join wires that do not touch, so a
    // run that short stays whole, and is refused or caveated as one.
    runs.retain(|&i| !at_free_end[i] && segments[i].length >= MIN_SPLIT_SEGMENT_M);
    runs
}

/// The centre segments, in `segs`, of the deck segments [`build_geometry`] split because
/// each is a straight run by itself; none for a deck's own segments, which are not split.
pub(crate) fn split_run_centres(deck: &NecDeck, segs: &[Segment]) -> Vec<usize> {
    let Ok(own) = build_unnumbered(deck, true) else {
        return Vec::new();
    };
    let split = free_end_segments(&own, ground_joins_wire_ends(deck));
    let runs = runs_to_split(&own, &split);
    if runs.is_empty() {
        return runs;
    }
    // The splits keep the deck's order, one deck segment a centre.
    let deck_segments: Vec<usize> = (0..segs.len())
        .filter(|&i| segs[i].is_deck_segment())
        .collect();
    runs.into_iter()
        .filter_map(|i| deck_segments.get(i).copied())
        .filter(|&i| segs[i].part == SegmentPart::Centre)
        .collect()
}

/// Every straight run of the deck's own segments that is one segment long, between free
/// ends, bends, junctions, radius steps and the ground, in deck order.
///
/// The runs the two solves would find, asked of their own walks and not of a rule beside
/// them: a wire of many cards turning by less than the solver calls a bend is cut where its
/// turns add up (FND-515), which no look at one segment and its neighbours tells. The
/// section graph's walk sees junctions, loops and radius steps; the conductor paths' is the
/// one the linear basis refuses by; on 20 000 random chains with branches it listed no run
/// the graph's did not, and it is asked so that this stays the solves' answer and not ours. A riser standing on the ground is one segment long here;
/// with its image it would be two.
pub fn one_segment_runs(segs: &[Segment]) -> Vec<usize> {
    let mut runs = crate::section_graph::one_segment_runs(segs);
    runs.extend(crate::hallen_linear::single_piece_sections(segs));
    runs.sort_unstable();
    runs.dedup();
    runs
}

/// A loop or junction the Hallén solve has no reliable answer for (FND-251): one
/// the conductor paths cannot carry, so it needs the section graph, which refuses
/// it on a straight run one segment long — its only refusal. Judged on the
/// segments the solve runs on: a deck touching PEC ground is solved as its
/// doubled image problem (FND-082), where a one-segment run standing on the
/// ground becomes two and the graph takes it (FND-179). Every drive's graph is
/// built by the same builder, so no drive takes a deck this refuses.
fn one_segment_run_topology(deck: &NecDeck, segs: &[Segment]) -> Option<GeometryError> {
    let ground = ground_model_from_deck(deck);
    let image = crate::ground_contact::pec_ground_contact(deck, segs, &ground);
    let solved: &[Segment] = match &image {
        Ok(Some(img)) => &img.segs,
        Ok(None) => segs,
        // A contact the image route refuses is refused there, with its own reason.
        Err(_) => return None,
    };
    let kind = classify_unsupported_topology(solved)?;
    let Err(crate::section_graph::GraphRefusal::OneSegmentRun { tag, seg }) =
        crate::section_graph::section_graph(solved)
    else {
        return None;
    };
    Some(GeometryError::OneSegmentRunTopology {
        junction: matches!(kind, UnsupportedTopology::HighDegreeJunction),
        tag,
        seg,
        mpie: crate::validate::mpie_compatible_deck(deck),
    })
}

/// The deck's own segments, without the free-end refinement [`build_geometry`]
/// applies — for the solvers that do not take it (the MPIE, the experimental
/// pulse and continuity bases), so their answers do not change with it.
pub fn build_deck_geometry(deck: &NecDeck) -> Result<Vec<Segment>, GeometryError> {
    Ok(number(build_unnumbered(deck, false)?))
}

/// The geometry `solver` solves: refined at free ends ([`build_geometry`]) for
/// Hallén, and round each gap in its linear basis ([`build_port_geometry`], which reads
/// `laplace`), the deck's own ([`build_deck_geometry`]) for the MPIE.
///
/// Chosen before the geometry is built, not coarsened after: the far and near
/// field weight each segment as a point source, so three thirds carrying one
/// current radiate differently from the whole — the MPIE would change with a
/// refinement it does not take (review of FND-227's design).
pub fn geometry_for(
    deck: &NecDeck,
    solver: crate::validate::SolverKind,
    basis: crate::HallenBasis,
    laplace: &[crate::loads::LaplaceLoad],
) -> Result<Vec<Segment>, GeometryError> {
    match solver {
        crate::validate::SolverKind::Hallen => match basis {
            crate::HallenBasis::Linear => build_port_geometry(deck, laplace),
            crate::HallenBasis::Pulse => build_geometry(deck),
        },
        crate::validate::SolverKind::Mpie => build_deck_geometry(deck),
    }
}

/// The segments the deck's cards make, before they are numbered.
///
/// `pieces_apart` gives each segment of a `GC` taper, a `GA` arc or a `GH` helix a wire of
/// its own, as the same written as one `GW` a piece has: the Hallén geometry's, whose
/// sections end where the radius steps or the wire turns, and whose graph sees either only
/// at a wire's end (FND-587). One antenna then has one
/// answer however it is written. The deck's own segments, which the MPIE solves and the
/// reports name, keep the one wire (`Segment::wire`).
fn build_unnumbered(deck: &NecDeck, pieces_apart: bool) -> Result<Vec<Segment>, GeometryError> {
    let drawn = expand_cards(deck, pieces_apart)?;
    let mut segments = drawn.clone();
    if ends_join_ground(deck) {
        snap_ground_contacts(&mut segments);
    }
    // In any environment, and after the ground snap: an end that joins a ground
    // contact is then already at z = 0 too, so the cluster keeps its contact.
    snap_junctions(&mut segments)?;
    // After the snap, so ends that should meet do; before every topology check,
    // which would otherwise read a duplicate as a junction (FND-250).
    if let Some(e) = overlapping_segments(&segments) {
        return Err(e);
    }
    let perfect = matches!(ground_model_from_deck(deck), GroundModel::PerfectConductor);
    if let Some(e) = indistinct_ends(&segments, perfect) {
        return Err(e);
    }
    // Not where that would make or undo a crossing, which is refused later, or a touch
    // without a joint, which is named in a warning: both are judged on the wires as drawn.
    // The touches are counted: one lost and one gained at once would go unseen.
    if let Some(laid) = laid_straight(&drawn, &segments) {
        let crossing = |s: &[Segment]| crate::validate::segment_intersection_error(s).is_some();
        let touches = |s: &[Segment]| unjoined_touch(s).map(|t| t.others);
        if !crossing(&segments) && !crossing(&laid) && touches(&segments) == touches(&laid) {
            segments = laid;
            if let Some(e) = overlapping_segments(&segments) {
                return Err(e);
            }
            if let Some(e) = indistinct_ends(&segments, perfect) {
                return Err(e);
            }
        }
    }
    mark_tapers(&mut segments);
    Ok(segments)
}

/// The deck's segments as its cards draw them, no end moved onto a joint or the ground.
fn expand_cards(deck: &NecDeck, pieces_apart: bool) -> Result<Vec<Segment>, GeometryError> {
    nec_model::card::taper_pairing(&deck.cards).map_err(GeometryError::TaperPairing)?;
    let mut segments: Vec<Segment> = Vec::new();
    // The segments each GC made, by index: GM, GR and GX only append and GS keeps
    // the order, so the indices hold to the end, where the lengths are final.
    let mut tapered: Vec<std::ops::Range<usize>> = Vec::new();
    // The next generated-wire ordinal (`Segment::wire`): one per wire-making card,
    // stamped here, once; the copy cards take fresh ones for their copies.
    let mut next_wire = 0u32;

    for (i, card) in deck.cards.iter().enumerate() {
        let first = segments.len();
        match card {
            Card::Gw(gw) => match nec_model::card::taper_of(&deck.cards, i) {
                Some(gc) => {
                    expand_tapered_wire(gw, gc, &mut segments)?;
                    tapered.push(first..segments.len());
                }
                None => expand_wire(gw, &mut segments)?,
            },
            Card::Gm(gm) => {
                apply_gm(gm, &mut segments, &mut next_wire)?;
            }
            Card::Gr(gr) => {
                apply_gr(gr, &mut segments, &mut next_wire)?;
            }
            Card::Gs(gs) => apply_gs(gs.scale, &mut segments),
            Card::Gx(gx) => apply_gx(gx, &mut segments, &mut next_wire)?,
            Card::Ga(ga) => expand_arc(ga, &mut segments)?,
            Card::Gh(gh) => expand_helix(gh, &mut segments)?,
            _ => {}
        }
        // A wire-making card made exactly one wire; the copy cards stamped theirs.
        if matches!(card, Card::Gw(_) | Card::Ga(_) | Card::Gh(_)) {
            let apart = pieces_apart
                && (matches!(card, Card::Ga(_) | Card::Gh(_))
                    || tapered.last().is_some_and(|r| r.start == first));
            for s in &mut segments[first..] {
                s.wire = next_wire;
                next_wire += u32::from(apart);
            }
            next_wire += u32::from(!apart);
        }
    }

    if segments.is_empty() {
        return Err(GeometryError::NoWires);
    }
    for s in tapered.into_iter().flat_map(|r| segments[r].iter()) {
        let ratio = crate::validate::MIN_LENGTH_TO_RADIUS_RATIO;
        if s.length < ratio * s.radius || s.length < MIN_TAPER_SEGMENT_M {
            return Err(GeometryError::TaperTooShort {
                tag: s.tag,
                segment: s.tag_index,
                length: s.length,
                radius: s.radius,
            });
        }
    }
    Ok(segments)
}

/// Two segments that lie along each other, closer than their radii, for part of
/// their length: one conductor drawn on top of another (FND-250).
///
/// No solver separates them. A dipole with a second wire laid along its upper half
/// and beyond reads, against the antenna it was meant to be (the dipole and a
/// 0.86 m extension: nec2c 203.8 + j383.2 Ω), Hallén −3.35 − j234.0, the MPIE
/// 176.8 + j334.8 with no caveat, and nec2c 650 + j1453 — and the same with the
/// second wire's axis 0.6 mm off the first's inside a 1 mm radius. Exact duplicates
/// were refused as a junction with a one-segment run, or as "no current flows at
/// the feedpoint", naming the wrong cause.
///
/// Judged in the wires' own scale, not in metres (FND-243, FND-246): `b`'s ends are
/// projected onto `a`'s axis, and where they overlap `a` by more than 1e-6 of the
/// shorter, `b` is within `a.radius + b.radius` of that axis at both ends of the
/// overlap. Asked of two segments and of the whole [`StraightRuns`] they belong to:
/// wires joined at an angle θ stay within the radii for (the radius sum) / sin θ, which
/// holds whole segments once they are short, and segments alone refused every such joint
/// on a fine enough mesh (FND-537). The runs are the wires as drawn, so the answer does
/// not depend on the mesh. A crossing (one point near the axis, the rest far) is
/// `validate::segment_intersection_error`'s; a T onto an interior and the adjacent
/// segments of a wire meet at a point, overlap 0. Wires whose surfaces touch
/// (axes two radii apart) are not refused: a thin-wire validity question.
fn overlapping_segments(segs: &[Segment]) -> Option<GeometryError> {
    let on_top = |a: &Segment, b: &Segment| {
        let reach = a.radius + b.radius;
        overlap_along(a, b).filter(|o| o.off_lo < reach && o.off_hi < reach)
    };
    let mut runs: Option<StraightRuns> = None;
    for (i, a) in segs.iter().enumerate() {
        for (j, b) in segs.iter().enumerate().skip(i + 1) {
            if on_top(a, b).is_none() {
                continue;
            }
            let runs = runs.get_or_insert_with(|| StraightRuns::of(segs));
            let (a, b) = (&runs.runs[runs.run_of[i]], &runs.runs[runs.run_of[j]]);
            if let Some(o) = on_top(a, b) {
                return Some(GeometryError::OverlappingSegments {
                    a: nec_name(segs, i),
                    b: nec_name(segs, j),
                    length: o.length,
                    duplicate: o.length >= (1.0 - 1e-6) * a.length.min(b.length),
                });
            }
        }
    }
    None
}

/// The straight wires a structure is drawn from, whatever their mesh and cards:
/// consecutive segments that go on straight at one radius ([`drawn_straight`]).
///
/// Closing a gap at a joint ([`snap_junctions`]) tilts the one segment beside it by up to
/// [`NEC_SMIN`]; that segment still belongs to the wire it was drawn on, so a deck segment
/// that is straight with nothing goes with a straight neighbour of two or more within that
/// tilt. The chords of a curve have no such neighbour and stay runs of one.
struct StraightRuns {
    /// Each run as one segment from its first end to its last.
    runs: Vec<Segment>,
    /// The run of each segment.
    run_of: Vec<usize>,
}

impl StraightRuns {
    fn of(segs: &[Segment]) -> Self {
        let mut on: Vec<bool> = (0..segs.len())
            .map(|i| i > 0 && drawn_straight(&segs[i - 1], &segs[i]))
            .collect();
        // Whether only one deck segment, whole or in its thirds, is straight around `i`.
        let one = |i: usize| {
            let same = |k: usize| {
                segs[k].tag == segs[i].tag && segs[k].deck_number() == segs[i].deck_number()
            };
            let first = (0..=i).rev().find(|&k| !on[k]).unwrap_or(0);
            let last = (i + 1..segs.len()).find(|&k| !on[k]).unwrap_or(segs.len()) - 1;
            same(first) && same(last)
        };
        let tilted: Vec<usize> = (1..segs.len())
            .filter(|&i| {
                let (a, b) = (&segs[i - 1], &segs[i]);
                !on[i]
                    && dist2(a.end, b.start) < MERGE_POS_TOL_M * MERGE_POS_TOL_M
                    && same_radius(a.radius, b.radius)
                    && dir_aligned(a.direction, b.direction, 1.1 * NEC_SMIN)
                    && one(i - 1) != one(i)
            })
            .collect();
        for i in tilted {
            on[i] = true;
        }
        let mut runs: Vec<Segment> = Vec::new();
        let mut run_of = Vec::with_capacity(segs.len());
        for (s, on) in segs.iter().zip(on) {
            match runs.last_mut() {
                Some(run) if on => run.end = s.end,
                _ => runs.push(s.clone()),
            }
            run_of.push(runs.len() - 1);
        }
        for r in &mut runs {
            r.rederive_from_ends();
        }
        StraightRuns { runs, run_of }
    }
}

/// Two segment ends that are not one point and that the solvers take for one: at or under
/// [`crate::hallen_session::JUNCTION_TOL_M`] apart, an absolute length, yet outside the
/// join band, a thousandth of a segment (FND-537, FND-543). Only segments under about 2 mm
/// can have them. [`snap_junctions`] has moved every joined pair onto one point, so any
/// distance left is two points; the band is not asked again, as the snap changes lengths.
///
/// The two ends of one segment count. So do an end and its own image over a `perfect`
/// ground, but only with a wire standing on it: then wire and image are solved as one
/// structure, joined where they meet. With none, an end at any height is solved as open. What came out was the answer of another antenna: an L of 0.3 m legs in
/// 0.5 mm pieces, 0.6 µm open, read 51.9 − j166 Ω against nec2c's 11.2 − j814, and a dipole
/// in pieces of 0.95 µm 64.7 − j35.5 for 65.0 − j34.4 (`pulse` 61.3 − j50.9 for 64.5 − j39.4).
fn indistinct_ends(segs: &[Segment], perfect: bool) -> Option<GeometryError> {
    let tol = crate::hallen_session::JUNCTION_TOL_M;
    // The band is of the L1 distance, up to √3 times the L2 one the solvers compare.
    let tiny = |s: &Segment| NEC_SMIN * s.length < 3f64.sqrt() * tol;
    if !segs.iter().any(tiny) {
        return None;
    }
    let imaged = perfect && segs.iter().any(|s| s.start[2] == 0.0 || s.end[2] == 0.0);
    let cell = |p: [f64; 3]| p.map(|x| (x / tol).floor() as i64);
    let mut seen: std::collections::HashMap<[i64; 3], Vec<(usize, [f64; 3])>> = Default::default();
    for (i, s) in segs.iter().enumerate() {
        for p in [s.start, s.end] {
            if imaged && p[2] > 0.0 && 2.0 * p[2] <= tol {
                return Some(GeometryError::IndistinctFromImage {
                    segment: nec_name(segs, i),
                    height: p[2],
                });
            }
            let c = cell(p);
            for k in 0..27 {
                let near = [c[0] + k % 3 - 1, c[1] + k / 3 % 3 - 1, c[2] + k / 9 - 1];
                for &(j, q) in seen.get(&near).into_iter().flatten() {
                    let d = [0, 1, 2].map(|x| p[x] - q[x]);
                    let gap = dot(d, d).sqrt();
                    if gap > 0.0 && gap <= tol {
                        return Some(GeometryError::IndistinctEnds {
                            a: nec_name(segs, j),
                            b: nec_name(segs, i),
                            gap,
                        });
                    }
                }
            }
            seen.entry(c).or_default().push((i, p));
        }
    }
    None
}

/// Where segment `b` runs alongside segment `a`: the length of `a`'s axis that
/// `b`'s ends project onto, and `b`'s distance from that axis at each end of it.
struct Overlap {
    length: f64,
    off_lo: f64,
    off_hi: f64,
}

/// `b` projected onto `a`'s axis, or `None` where the projection overlaps `a` by
/// no more than 1e-6 of the shorter segment — `a`'s own neighbours along a wire,
/// a T onto an interior, segments far apart along the axis. The one copy of the
/// projection, for the refusal ([`overlapping_segments`]) and the caveat
/// ([`close_parallel_segments`]).
fn overlap_along(a: &Segment, b: &Segment) -> Option<Overlap> {
    if a.length <= 0.0 {
        return None;
    }
    let along = |p: [f64; 3]| {
        dot(
            [p[0] - a.start[0], p[1] - a.start[1], p[2] - a.start[2]],
            a.direction,
        )
    };
    let (t0, t1) = (along(b.start), along(b.end));
    let (lo, hi) = (t0.min(t1).max(0.0), t0.max(t1).min(a.length));
    if hi - lo <= 1e-6 * a.length.min(b.length) {
        return None;
    }
    // `b`'s point at axis position `t`, and its distance from `a`'s axis.
    let off_axis = |t: f64| {
        let f = (t - t0) / (t1 - t0);
        let p = [
            b.start[0] + f * (b.end[0] - b.start[0]) - a.start[0],
            b.start[1] + f * (b.end[1] - b.start[1]) - a.start[1],
            b.start[2] + f * (b.end[2] - b.start[2]) - a.start[2],
        ];
        let s = dot(p, a.direction);
        let r = [
            p[0] - s * a.direction[0],
            p[1] - s * a.direction[1],
            p[2] - s * a.direction[2],
        ];
        dot(r, r).sqrt()
    };
    Some(Overlap {
        length: hi - lo,
        off_lo: off_axis(lo),
        off_hi: off_axis(hi),
    })
}

/// Two segments that run alongside each other, or one that runs alongside a
/// segment's image in perfect ground (FND-274, FND-516).
#[derive(Debug, Clone, PartialEq)]
pub struct CloseParallel {
    /// The two wires' tags; the second is the imaged wire's when `image`.
    pub tags: (u32, u32),
    /// Their axes' distance, metres: twice the height for a wire and its own image.
    pub spacing: f64,
    /// The sum of their radii, metres.
    pub radii: f64,
    /// The longer of the two segments, metres.
    pub segment: f64,
    /// The second is an image in perfect ground.
    pub image: bool,
}

impl CloseParallel {
    /// So close that the current crowds round the wire, in every solver here. Two wires
    /// nearer than their radii are [`unjoined_touch`]'s.
    pub fn crowds(&self) -> bool {
        self.spacing < CROWDING_RADII * self.radii && (self.image || self.spacing >= self.radii)
    }
    /// Too close for the pulse matrix's sum over a segment.
    pub fn under_pulse_rule(&self) -> bool {
        self.spacing < PULSE_PARALLEL_SEGMENTS * self.segment
    }
}

/// The spacing, in sums of the two radii, under which opposite currents in parallel
/// wires crowd to the facing sides by more than a thin-wire model can leave out. A
/// level wire over `GN 1` as an open line, λ/8 each side of the feed, linear basis at
/// nine times the mesh against the exact −120·acosh(h/a): 24 % at 1.5 radius sums, 9 %
/// at 2, 3 % at 3, under 1 % at 5; a pair of wires fed in antiphase reads the same, and
/// one fed in phase has no such effect. The MPIE shares the assumption, so its agreement
/// with Hallén says nothing about it.
pub const CROWDING_RADII: f64 = 3.0;

/// How far apart the turns of a `GH` are where they are nearest, in wire diameters:
/// from each side of the helix to the sides half a turn to one and a half turns on.
/// Read from the card and not by [`close_parallel_segments`], which sees only sides
/// parallel within 1°: whether the next turn's are depends on the sides a turn has, so it
/// named the turn after next, or none (FND-589). `None` with no turn beside another.
pub(crate) fn helix_turn_spacing(gh: &GhCard) -> Option<f64> {
    let mut sides = Vec::new();
    expand_helix(gh, &mut sides).ok()?;
    let turn = f64::from(gh.segments) * (gh.turn_spacing / gh.length).abs();
    // `turn` is NaN or infinite only on a card the expansion refuses.
    if turn.is_nan() || turn < 3.0 {
        return None;
    }
    let (from, to) = ((turn / 2.0).ceil() as usize, (turn * 1.5).ceil() as usize);
    let mut nearest = f64::INFINITY;
    for (i, a) in sides.iter().enumerate() {
        for b in sides.iter().take(i.saturating_add(to)).skip(i + from) {
            nearest = nearest.min(
                crate::validate::segment_closest_distance_and_params(
                    a.start, a.end, b.start, b.end,
                )
                .0,
            );
        }
    }
    nearest.is_finite().then(|| nearest / (2.0 * gh.radius))
}

/// The spacing, in lengths of the longer segment, under which the pulse matrix's eight
/// points a segment do not resolve a parallel wire: a level wire over `GN 1` is 10 % off
/// at 0.06, 2.6 % at 0.10 and 1.2 % at 0.125; two wires of 1 mm 2.2 cm apart with half
/// metre segments 25 % at 0.02 (FND-274's deck). The linear basis and the MPIE are within
/// their ordinary mesh error at every spacing measured.
pub const PULSE_PARALLEL_SEGMENTS: f64 = 0.1;

/// The gap, in lengths of the longer segment, under which the pulse matrix does not
/// resolve a wire that crosses beside another (FND-532). Of 1200 random runs 140 were
/// more than 5 points further off than with the wires moved apart; this catches 125 of
/// them at 60 degrees and under, and no other rule tried separates better.
pub const PULSE_CROSSING_SEGMENTS: f64 = 0.05;

/// The first pair of segments of different wires that run parallel (within 1°)
/// alongside each other and satisfy `close`; with `perfect_ground`, also of a segment
/// and an image, its own included. Without the ground, pairs on one wire never
/// qualify: a wire's segments do not run alongside each other. A wire is a generated
/// wire ([`Segment::wire`]), whatever its tag (FND-342). A vertical wire is collinear
/// with its image and never beside it.
pub fn close_parallel_segments(
    segs: &[Segment],
    perfect_ground: bool,
    close: impl Fn(&CloseParallel) -> bool,
) -> Option<CloseParallel> {
    let pair = |a: &Segment, b: &Segment, image: bool| {
        if dot(a.direction, b.direction).abs() < 1.0_f64.to_radians().cos() {
            return None;
        }
        let o = overlap_along(a, b)?;
        Some(CloseParallel {
            tags: (a.tag, b.tag),
            spacing: o.off_lo.min(o.off_hi),
            radii: a.radius + b.radius,
            segment: a.length.max(b.length),
            image,
        })
        .filter(&close)
    };
    for (i, a) in segs.iter().enumerate() {
        for b in &segs[i + 1..] {
            // One generated wire, not one tag: wires written on one tag are still
            // wires (FND-342, FND-335).
            if a.wire != b.wire {
                if let Some(p) = pair(a, b, false) {
                    return Some(p);
                }
            }
        }
    }
    if perfect_ground {
        let mirrored: Vec<Segment> = segs.iter().map(crate::matrix::image_segment).collect();
        for (i, a) in segs.iter().enumerate() {
            for b in &mirrored[i..] {
                if let Some(p) = pair(a, b, true) {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Two segments of different wires that pass beside each other, not parallel.
#[derive(Debug, Clone, PartialEq)]
pub struct CloseCrossing {
    /// The two segments, as `(tag, segment number)`.
    pub at: [(u32, u32); 2],
    /// Their axes' distance where they are nearest, metres.
    pub gap: f64,
    /// The longer of the two segments, metres.
    pub segment: f64,
}

/// The first pair of segments of different wires that cross within
/// [`PULSE_CROSSING_SEGMENTS`] of the longer one, at any angle over 1° (under it they are
/// [`close_parallel_segments`]'s) and without a common end (FND-532).
///
/// They cross where the common perpendicular of the two axes meets both segments, ends
/// included: a crossing drawn on a node of a wire, as in most symmetric decks, is as
/// wrong as one inside a segment. A wire's free end beside another wire is not a
/// crossing, and is not wrong either (at most 2.3 points over its control).
pub fn close_crossing(segs: &[Segment]) -> Option<CloseCrossing> {
    let meet = |p: [f64; 3], q: [f64; 3]| {
        let d = [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
        dot(d, d).sqrt() <= crate::hallen_session::JUNCTION_TOL_M
    };
    // The foot at `t` along `s` is on the wire, and not at an end nothing joins.
    let on = |i: usize, t: f64| {
        let s = &segs[i];
        let edge = 1e-6 * s.length;
        if t < -edge || t > s.length + edge {
            return false;
        }
        let end = if t <= edge {
            s.start
        } else if t >= s.length - edge {
            s.end
        } else {
            return true;
        };
        segs.iter()
            .enumerate()
            .any(|(m, o)| m != i && (meet(o.start, end) || meet(o.end, end)))
    };
    for (i, a) in segs.iter().enumerate() {
        for (j, b) in segs.iter().enumerate().skip(i + 1) {
            let c = dot(a.direction, b.direction);
            if a.wire == b.wire || c.abs() >= 1.0_f64.to_radians().cos() {
                continue;
            }
            let w = [
                a.start[0] - b.start[0],
                a.start[1] - b.start[1],
                a.start[2] - b.start[2],
            ];
            let (d, e) = (dot(a.direction, w), dot(b.direction, w));
            let s = (c * e - d) / (1.0 - c * c);
            let t = (e - c * d) / (1.0 - c * c);
            let r = [0, 1, 2].map(|x| w[x] + s * a.direction[x] - t * b.direction[x]);
            let (gap, segment) = (dot(r, r).sqrt(), a.length.max(b.length));
            // Nearer than the radii, the wires' own fault is said: `unjoined_touch`.
            let far = gap >= PULSE_CROSSING_SEGMENTS * segment;
            if far || gap < a.radius + b.radius || !on(i, s) || !on(j, t) {
                continue;
            }
            let joined = [a.start, a.end]
                .iter()
                .any(|&p| meet(p, b.start) || meet(p, b.end));
            if !joined {
                return Some(CloseCrossing {
                    at: [(a.tag, a.deck_number()), (b.tag, b.deck_number())],
                    gap,
                    segment,
                });
            }
        }
    }
    None
}

/// The conductor, in sums of the two radii, by which two segments may be joined and still
/// lie nearer than their radii without a word, where their straight wires have no node in
/// common: a thick bent wire in short pieces needs 1, an arm that thickens away from a
/// joint (each radius a run of its own) up to 3.7 at 30°.
const JOINED_NEARBY_RADII: f64 = 4.0;

/// Two segments nearer than their radii that nothing joins there.
#[derive(Debug, Clone, PartialEq)]
pub struct UnjoinedTouch {
    /// The two segments, as `(tag, segment number)`.
    pub at: [(u32, u32); 2],
    /// Their axes' distance where they are nearest, metres.
    pub gap: f64,
    /// The sum of their radii, metres.
    pub radii: f64,
    /// Halfway between the two nearest points.
    pub point: [f64; 3],
    /// How many further pairs of segments are as close.
    pub others: usize,
}

/// The pair of segments that lies deepest within the sum of its radii although no
/// conductor joins the two near that point (FND-534): wires drawn through each other, or
/// an end on the middle of another wire's segment. NEC joins wires where segment ends
/// meet and nowhere else, so such wires are solved as not connected.
///
/// Whether they are joined is read from the conductor, not from tags or wires (FND-342):
/// two straight wires with a node in common only part from it, so near it they are joined
/// however acute the angle and fine the mesh (FND-537); otherwise neighbours and thick bent
/// wire in short pieces are joined within [`JOINED_NEARBY_RADII`], and the two legs of a
/// hairpin are not. An exact crossing is
/// `validate::segment_intersection_error`'s.
pub fn unjoined_touch(segs: &[Segment]) -> Option<UnjoinedTouch> {
    let mut found: Option<UnjoinedTouch> = None;
    let mut count = 0;
    let mut joints: Option<(Joints, StraightRuns, Vec<std::collections::HashSet<usize>>)> = None;
    for (i, a) in segs.iter().enumerate() {
        for (j, b) in segs.iter().enumerate().skip(i + 1) {
            let radii = a.radius + b.radius;
            let m = [0, 1, 2].map(|x| a.midpoint[x] - b.midpoint[x]);
            let span = 0.5 * (a.length + b.length) + radii;
            if dot(m, m) > span * span {
                continue;
            }
            let (gap, s, t) = crate::validate::segment_closest_distance_and_params(
                a.start, a.end, b.start, b.end,
            );
            if gap >= radii || crate::validate::is_exact_crossing(gap, s, t) {
                continue;
            }
            let (joints, runs, nodes) = joints.get_or_insert_with(|| {
                let (joints, runs) = (Joints::of(segs), StraightRuns::of(segs));
                let mut nodes = vec![std::collections::HashSet::new(); runs.runs.len()];
                for (ends, &r) in joints.ends.iter().zip(&runs.run_of) {
                    nodes[r].extend(ends);
                }
                (joints, runs, nodes)
            });
            let (a_nodes, b_nodes) = (&nodes[runs.run_of[i]], &nodes[runs.run_of[j]]);
            if !a_nodes.is_disjoint(b_nodes) {
                continue;
            }
            if joints.within(segs, (i, s), (j, t), JOINED_NEARBY_RADII * radii) {
                continue;
            }
            count += 1;
            if !found
                .as_ref()
                .is_some_and(|f| gap / radii >= f.gap / f.radii)
            {
                let on = |g: &Segment, u: f64| {
                    [0, 1, 2].map(|x| g.start[x] + u * (g.end[x] - g.start[x]))
                };
                let (p, q) = (on(a, s), on(b, t));
                found = Some(UnjoinedTouch {
                    at: [(a.tag, a.deck_number()), (b.tag, b.deck_number())],
                    gap,
                    radii,
                    point: [0, 1, 2].map(|x| 0.5 * (p[x] + q[x])),
                    others: 0,
                });
            }
        }
    }
    found.map(|f| UnjoinedTouch {
        others: count - 1,
        ..f
    })
}

/// The segments with an end above the ground plane and nearer to it than their own radius
/// that no conductor joins to the ground there (FND-539; an end in [`on_ground_plane`]'s
/// band is at z = 0 by now, or its deck refused): the test of [`unjoined_touch`] put to a wire and its image. An end is joined
/// when segments that stay as low (under the largest radius among these) lead from it to a
/// contact, as on a wire that rises from one at a small angle, however fine its mesh and
/// curved its path, or on a short stub.
pub(crate) fn low_ends(segs: &[Segment]) -> Vec<usize> {
    let low = |p: [f64; 3], s: &Segment| p[2] > 0.0 && p[2] < s.radius;
    let mut found: Vec<usize> = (0..segs.len())
        .filter(|&i| low(segs[i].start, &segs[i]) || low(segs[i].end, &segs[i]))
        .collect();
    if found.is_empty() {
        return found;
    }
    let joints = Joints::of(segs);
    let reach = found.iter().map(|&i| segs[i].radius).fold(0.0, f64::max);
    let mut grounded = vec![false; joints.at.len()];
    let mut queue = Vec::new();
    for (s, ends) in segs.iter().zip(&joints.ends) {
        for (p, q) in [(s.start, ends[0]), (s.end, ends[1])] {
            if p[2] <= 0.0 && !std::mem::replace(&mut grounded[q], true) {
                queue.push(q);
            }
        }
    }
    while let Some(q) = queue.pop() {
        for &i in &joints.at[q] {
            let s = &segs[i];
            if s.start[2].max(s.end[2]) < reach {
                for e in joints.ends[i] {
                    if !std::mem::replace(&mut grounded[e], true) {
                        queue.push(e);
                    }
                }
            }
        }
    }
    found.retain(|&i| {
        let (s, [a, b]) = (&segs[i], joints.ends[i]);
        low(s.start, s) && !grounded[a] || low(s.end, s) && !grounded[b]
    });
    found
}

/// Two segments that leave a node nearly side by side ([`narrow_joints`], FND-541).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NarrowJoint {
    /// The two segments.
    pub at: [usize; 2],
    /// The angle between them, degrees.
    pub angle: f64,
    /// The longer of the two over the shorter.
    pub ratio: f64,
    /// The first of the driven segments beside the joint, where the two are of one length:
    /// it is wrong only with one there.
    pub driven: Option<usize>,
}

/// The largest angle of a narrow joint of two segments of one length, degrees; it grows
/// with the square root of their ratio.
const NARROW_JOINT_DEGREES: f64 = 8.0;

/// The joints at which the pulse basis is off by more than it is at any bend (FND-541), the
/// narrowest first: two segments leaving a node within 8° · √(longer / shorter).
///
/// Where the two differ in length it is off wherever the feed is, by up to 173 % at 3° with
/// the feed on the third segment from the joint and pieces in the ratio 5. Where they are
/// alike, only with a feed, port or load (`driven`) on the segment at the joint, and under
/// 3° on one of the five nearest. EMPIRICAL: on 1039 random joints of 1 to 60° four of the
/// decks left out read more than 10 points worse than at 60°, and a quarter of those named
/// are within 3 %. The lengths are the solved segments'. On the doubled structure of a
/// wire on perfect ground, the wire and its image make a joint too.
pub(crate) fn narrow_joints(segs: &[Segment], driven: &[usize]) -> Vec<NarrowJoint> {
    let joints = Joints::of(segs);
    let StraightRuns { run_of, .. } = StraightRuns::of(segs);
    let mut found = Vec::new();
    for (q, at) in joints.at.iter().enumerate() {
        // The node, and the direction in which segment `i` leaves it.
        let leaves = |i: usize| {
            let s = &segs[i];
            if joints.ends[i][0] == q {
                (s.start, s.direction)
            } else {
                (s.end, s.direction.map(|x| -x))
            }
        };
        for (n, &i) in at.iter().enumerate() {
            for &j in &at[n + 1..] {
                let ((node, u), (_, v)) = (leaves(i), leaves(j));
                let cross = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let angle = dot(cross, cross).sqrt().atan2(dot(u, v)).to_degrees();
                let (a, b) = (segs[i].length, segs[j].length);
                let ratio = a.max(b) / a.min(b);
                if i == j || angle >= NARROW_JOINT_DEGREES * ratio.sqrt() {
                    continue;
                }
                let reach = if angle < 3.0 { 5.0 } else { 1.0 };
                let beside = |&&d: &&usize| {
                    [i, j].iter().any(|&k| {
                        run_of[d] == run_of[k]
                            && dist2(segs[d].midpoint, node).sqrt() < reach * segs[k].whole_length()
                    })
                };
                let driven = driven.iter().find(beside).copied();
                let alike = ratio <= 1.02;
                if alike && driven.is_none() {
                    continue;
                }
                found.push(NarrowJoint {
                    at: [i, j],
                    angle,
                    ratio,
                    driven: driven.filter(|_| alike),
                });
            }
        }
    }
    found.sort_by(|a, b| a.angle.total_cmp(&b.angle));
    found
}

/// The straight wire, or an image, whose metal a segment's middle shares (FND-540).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SharedMetal {
    /// The wire's first segment, as `(tag, segment number)`.
    pub wire: (u32, u32),
    /// Whether it is that wire's image in perfect ground.
    pub image: bool,
    /// The segment's middle from the wire's axis, metres.
    pub depth: f64,
    /// The wire's radius, metres.
    pub radius: f64,
}

/// For each segment of `at`, the straight wire of another run than its own that it lies
/// inside at its middle, or that lies inside it: nearer than the larger radius, the
/// nearest first. Where `imaged`, every wire's image in perfect ground counts too, the
/// segment's own included.
pub(crate) fn shared_metal(
    segs: &[Segment],
    imaged: impl Fn(usize) -> bool,
    at: &[usize],
) -> Vec<Option<SharedMetal>> {
    let StraightRuns { runs, run_of } = StraightRuns::of(segs);
    let up = |p: [f64; 3], image: bool| [p[0], p[1], if image { -p[2] } else { p[2] }];
    let shares = |i: usize, r: usize, image: bool| {
        let (s, w) = (&segs[i], &runs[r]);
        let (from, axis) = (up(w.start, image), up(w.direction, image));
        let d = [0, 1, 2].map(|x| s.midpoint[x] - from[x]);
        let along = dot(d, axis);
        let off = [0, 1, 2].map(|x| d[x] - along * axis[x]);
        let depth = dot(off, off).sqrt();
        // The end planes count, so a square corner reads the same from either side.
        let beside = along >= -1e-6 * w.length && along <= (1.0 + 1e-6) * w.length;
        ((image || r != run_of[i]) && beside && depth < w.radius.max(s.radius)).then_some(depth)
    };
    let nearest = |&i: &usize| {
        let images: &[bool] = if imaged(i) { &[false, true] } else { &[false] };
        let all = images
            .iter()
            .flat_map(|&m| (0..runs.len()).map(move |r| (r, m)));
        let (r, image, depth) = all
            .filter_map(|(r, m)| Some((r, m, shares(i, r, m)?)))
            .min_by(|a, b| a.2.total_cmp(&b.2))?;
        let first = &segs[run_of.iter().position(|&q| q == r)?];
        Some(SharedMetal {
            wire: (first.tag, first.deck_number()),
            image,
            depth,
            radius: runs[r].radius,
        })
    };
    at.iter().map(nearest).collect()
}

/// What a finer mesh joins otherwise than the deck's own mesh ([`joint_change`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JointChange {
    /// A joint or ground contact of the deck's mesh is gone, and stays gone on every finer
    /// mesh; otherwise the finer mesh makes one, which another factor may not.
    pub lets_go: bool,
    /// What changed, where, and what to draw instead.
    pub what: String,
}

/// The first joint or ground contact that `fine`, `deck` meshed `factor` times finer, does
/// not share with `deck` (FND-545), or `None` where both meshes are the same antenna.
///
/// NEC joins ends within a thousandth of the shorter segment, so what is joined depends on
/// the mesh. A finer one lets go of ends drawn a little apart, and has nodes the deck's mesh
/// lacks, which join an end drawn against the middle of a segment. A series over such meshes
/// compares different antennas, and can still settle: a vertical whose base is 0.1 mm above
/// the ground reads 52.8 + j29.7 Ω at 1x, 24.9 − j712 at 3x and 24.9 − j707 at 9x.
///
/// Asked of the ends as drawn, before any is moved onto its joint, and before the finer
/// deck's own refusals, which would name a consequence instead. Segment `i` of the deck is
/// `factor * i ..` of `fine`: the cards that copy or move the structure keep the order.
pub fn joint_change(deck: &NecDeck, fine: &NecDeck, factor: u32) -> Option<JointChange> {
    let s = factor as usize;
    let (Ok(mut own), Ok(mut finer)) = (expand_cards(deck, false), expand_cards(fine, false))
    else {
        return None; // refused by either mesh's own geometry
    };
    if s < 2 || finer.len() != s * own.len() {
        debug_assert!(s < 2, "not the deck at {factor}x");
        return None;
    }
    // Point p is end p % 2 of segment p / 2, 0 the start.
    let at = |segs: &[Segment], p: usize| {
        if p % 2 == 0 {
            segs[p / 2].start
        } else {
            segs[p / 2].end
        }
    };
    // The end of `fine` that a deck end is, and back: `None` for a node inside a segment.
    let image = |p: usize| 2 * (s * (p / 2) + (p % 2) * (s - 1)) + p % 2;
    let source = |q: usize| {
        let p = 2 * (q / 2 / s) + q % 2;
        (image(p) == q).then_some(p)
    };
    let name = |segs: &[Segment], q: usize| {
        let (tag, n) = nec_name(segs, q / 2 / s);
        match source(q) {
            Some(p) => {
                let end = if p % 2 == 0 { "start" } else { "end" };
                format!("the {end} of tag {tag} segment {n}")
            }
            None => format!("a point inside tag {tag} segment {n}"),
        }
    };
    let point = |p: [f64; 3]| format!("({}, {}, {}) m", p[0], p[1], p[2]);

    if ends_join_ground(deck) {
        let on = |segs: &[Segment], p: usize| on_ground_plane(at(segs, p)[2], segs[p / 2].length);
        for p in 0..2 * own.len() {
            let q = image(p);
            if on(&own, p) && !on(&finer, q) {
                let z = at(&own, p)[2];
                return Some(JointChange {
                    lets_go: true,
                    what: format!(
                        "the mesh lets go of a ground contact the deck's mesh makes: {} is \
                         {:.3e} m {} z = 0, and NEC puts an end on the ground within a \
                         thousandth of its segment, {:.3e} m on the deck's mesh and {:.3e} m \
                         at {factor}x. The finer mesh is a different antenna, not connected to \
                         the ground there; draw that end at z = 0",
                        name(&own, q),
                        z.abs(),
                        if z > 0.0 { "above" } else { "below" },
                        NEC_SMIN * own[p / 2].length,
                        NEC_SMIN * finer[q / 2].length,
                    ),
                });
            }
        }
        // A segment with both ends on the ground lies in it, and is refused as that.
        for q in (0..2 * finer.len()).filter(|&q| source(q).is_none() && on(&finer, q)) {
            let parent = q / 2 / s;
            if !(on(&own, 2 * parent) && on(&own, 2 * parent + 1)) {
                return Some(JointChange {
                    lets_go: false,
                    what: format!(
                        "the mesh makes a ground contact the deck's mesh does not have: {} \
                         touches the ground at {}, where only the finer mesh has a segment \
                         end. To ground it on every mesh, end a wire there; to keep it clear, \
                         raise it",
                        name(&own, q),
                        point(at(&finer, q)),
                    ),
                });
            }
        }
        snap_ground_contacts(&mut own);
        snap_ground_contacts(&mut finer);
    }

    let (own_pairs, own_group) = joined_ends(&own);
    let (fine_pairs, fine_group) = joined_ends(&finer);
    for (p, q) in own_pairs {
        let (fp, fq) = (image(p), image(q));
        if fine_group[fp] != fine_group[fq] {
            let (a, b) = (at(&own, p), at(&own, q));
            let band = |segs: &[Segment], p: usize, q: usize| {
                NEC_SMIN * segs[p / 2].length.min(segs[q / 2].length)
            };
            return Some(JointChange {
                lets_go: true,
                what: format!(
                    "the mesh lets go of a joint the deck's mesh makes: {} and {} are {:.3e} m \
                     apart, and NEC joins ends within a thousandth of the shorter segment, \
                     {:.3e} m on the deck's mesh and {:.3e} m at {factor}x. The finer mesh is a \
                     different antenna, with these ends not connected; draw both on one point, \
                     {}, where the deck's mesh solves them",
                    name(&own, fp),
                    name(&own, fq),
                    (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs(),
                    band(&own, p, q),
                    band(&finer, fp, fq),
                    // The earliest end of the joint, at most a band off the snap's anchor.
                    point(at(&own, own_group[p])),
                ),
            });
        }
    }
    for (p, q) in fine_pairs {
        let same = match (source(p), source(q)) {
            (Some(a), Some(b)) => own_group[a] == own_group[b],
            _ => p / 2 / s == q / 2 / s,
        };
        if !same {
            return Some(JointChange {
                lets_go: false,
                what: format!(
                    "the mesh makes a joint the deck's mesh does not have: {} and {} meet at \
                     {}, and only the finer mesh has a segment end there on both, which is \
                     where NEC joins wires. To join them on every mesh, end a wire of each at \
                     that point; to keep them apart, move one away",
                    name(&own, p),
                    name(&own, q),
                    point(at(&finer, p)),
                ),
            });
        }
    }
    None
}

/// The pairs of segment ends (`2 * segment + end`) the solvers join, in order: within NEC's
/// band ([`snap_junctions`]); and for each end the earliest one its joint reaches. Ends past
/// the band and still within a micrometre are refused ([`indistinct_ends`]), not joined.
fn joined_ends(segs: &[Segment]) -> (Vec<(usize, usize)>, Vec<usize>) {
    let ends: Vec<[f64; 3]> = segs.iter().flat_map(|s| [s.start, s.end]).collect();
    let longest = segs.iter().map(|s| s.length).fold(0.0, f64::max);
    let cell = NEC_SMIN * longest;
    let key = |p: [f64; 3]| p.map(|x| (x / cell).floor() as i64);
    let mut grid: std::collections::HashMap<[i64; 3], Vec<usize>> = Default::default();
    let mut pairs = Vec::new();
    for (q, &b) in ends.iter().enumerate() {
        let k = key(b);
        for n in 0..27 {
            let near = [k[0] + n % 3 - 1, k[1] + n / 3 % 3 - 1, k[2] + n / 9 - 1];
            for &p in grid.get(&near).into_iter().flatten() {
                let d = [0, 1, 2].map(|x| ends[p][x] - b[x]);
                let band = NEC_SMIN * segs[p / 2].length.min(segs[q / 2].length);
                let l1 = d[0].abs() + d[1].abs() + d[2].abs();
                if p / 2 != q / 2 && l1 <= band {
                    pairs.push((p, q));
                }
            }
        }
        grid.entry(k).or_default().push(q);
    }
    pairs.sort_unstable();
    let mut group: Vec<usize> = (0..ends.len()).collect();
    let mut changed = true;
    while changed {
        changed = false;
        for &(p, q) in &pairs {
            let g = group[p].min(group[q]);
            changed |= group[p] != g || group[q] != g;
            (group[p], group[q]) = (g, g);
        }
    }
    (pairs, group)
}

/// Which segment ends meet: the joint of each segment's start and end, and the segments
/// at each joint.
pub(crate) struct Joints {
    pub(crate) ends: Vec<[usize; 2]>,
    pub(crate) at: Vec<Vec<usize>>,
}

impl Joints {
    /// Ends within the junction tolerance meet, or within a quarter of the shortest segment
    /// where that is less: the thirds of an end segment are let down to half the tolerance
    /// (FND-543), and the two ends of one must not be one joint.
    pub(crate) fn of<'s>(segs: impl IntoIterator<Item = &'s Segment>) -> Self {
        let segs: Vec<&Segment> = segs.into_iter().collect();
        let shortest = segs.iter().map(|s| s.length).fold(f64::INFINITY, f64::min);
        let tol = crate::hallen_session::JUNCTION_TOL_M.min(0.25 * shortest);
        let cell = |p: [f64; 3]| p.map(|x| (x / (2.0 * tol)).floor() as i64);
        let mut cells: std::collections::HashMap<[i64; 3], Vec<usize>> = Default::default();
        let mut points: Vec<[f64; 3]> = Vec::new();
        let mut at: Vec<Vec<usize>> = Vec::new();
        let mut joint = |p: [f64; 3], i: usize| {
            let c = cell(p);
            let near = (0..27).find_map(|k| {
                let n = [c[0] + k % 3 - 1, c[1] + k / 3 % 3 - 1, c[2] + k / 9 - 1];
                cells.get(&n)?.iter().copied().find(|&q| {
                    let d = [0, 1, 2].map(|x| p[x] - points[q][x]);
                    dot(d, d).sqrt() <= tol
                })
            });
            let q = near.unwrap_or_else(|| {
                points.push(p);
                at.push(Vec::new());
                cells.entry(c).or_default().push(points.len() - 1);
                points.len() - 1
            });
            at[q].push(i);
            q
        };
        let ends = segs
            .into_iter()
            .enumerate()
            .map(|(i, s)| [joint(s.start, i), joint(s.end, i)])
            .collect();
        Joints { ends, at }
    }

    /// Whether at most `limit` metres of conductor lie between a point on one segment
    /// and a point on another, each given as a fraction of its segment.
    fn within(&self, segs: &[Segment], a: (usize, f64), b: (usize, f64), limit: f64) -> bool {
        let to_ends = |(i, s): (usize, f64)| {
            let l = segs[i].length;
            [(self.ends[i][0], s * l), (self.ends[i][1], (1.0 - s) * l)]
        };
        let target = to_ends(b);
        let mut best: std::collections::HashMap<usize, f64> = Default::default();
        let mut queue: std::collections::VecDeque<(usize, f64)> = to_ends(a).into();
        while let Some((q, d)) = queue.pop_front() {
            if d > limit || best.get(&q).is_some_and(|&known| known <= d) {
                continue;
            }
            if target.iter().any(|&(e, rest)| e == q && d + rest <= limit) {
                return true;
            }
            best.insert(q, d);
            for &i in &self.at[q] {
                let [s, e] = self.ends[i];
                queue.push_back((if s == q { e } else { s }, d + segs[i].length));
            }
        }
        false
    }
}

fn dot(p: [f64; 3], q: [f64; 3]) -> f64 {
    p[0] * q[0] + p[1] * q[1] + p[2] * q[2]
}

/// Join segment ends as nec2c's `conect` joins them, and move each joined group
/// onto one point (FND-246).
///
/// nec2c joins an end of segment `i` to the first end of another segment within
/// [`NEC_SMIN`] × `i`'s length, by the sum of the coordinate differences (the L1
/// distance), and then moves every end of a junction to the group's centroid.
/// Its band is the searching segment's own, so between a long and a short segment
/// it can reach from one side only; nec2c then aborts (`SBF - SEGMENT CONNECTION
/// ERROR`) or hangs, depending on the shape. A chain of near-misses — A within
/// the band of B, B of C, A not of C — hangs it. The outcomes for two ends `d`
/// apart are therefore:
/// - `d <= NEC_SMIN · min(len_i, len_j)`: joined;
/// - within the longer segment's band only: refused ([`GeometryError::OneSidedJunction`]);
/// - beyond both: free.
///
/// A joined group must be a clique — every pair of its ends joined by that rule —
/// or it is refused ([`GeometryError::NonTransitiveJunction`]). Each group moves
/// onto its earliest member (lowest segment, start before end), the earliest inside a
/// wire where there is one, so that no wire bends there (FND-536), and not onto nec2c's
/// centroid: an exactly drawn joint, the usual case, then never moves, and the two
/// differ by under the band (about 1e-5 of the impedance on a 50 µm gap).
/// Afterwards every junction is exact to float noise, which is what every
/// consumer's [`crate::hallen_session::JUNCTION_TOL_M`] comparison relies on.
fn snap_junctions(segments: &mut [Segment]) -> Result<(), GeometryError> {
    let n = segments.len();
    // Point p is end (p % 2) of segment p / 2: 0 the start, 1 the end.
    let point = |segs: &[Segment], p: usize| {
        let s = &segs[p / 2];
        if p % 2 == 0 {
            s.start
        } else {
            s.end
        }
    };
    let l1 =
        |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs();
    let max_len = segments.iter().map(|s| s.length).fold(0.0_f64, f64::max);
    // No band exceeds the cell and the L1 distance bounds each coordinate's
    // difference, so a partner is always in the point's cell or a neighbour.
    let cell = NEC_SMIN * max_len;
    // Zero-length segments are refused upstream; a NaN length is no geometry.
    if cell.is_nan() || cell <= 0.0 {
        return Ok(());
    }
    let key = |p: [f64; 3]| {
        [
            (p[0] / cell).floor() as i64,
            (p[1] / cell).floor() as i64,
            (p[2] / cell).floor() as i64,
        ]
    };
    let mut grid: std::collections::HashMap<[i64; 3], Vec<usize>> =
        std::collections::HashMap::new();
    for p in 0..2 * n {
        grid.entry(key(point(segments, p))).or_default().push(p);
    }
    let mut parent: Vec<usize> = (0..2 * n).collect();
    fn root(parent: &mut [usize], mut p: usize) -> usize {
        while parent[p] != p {
            parent[p] = parent[parent[p]];
            p = parent[p];
        }
        p
    }
    let band = |segs: &[Segment], i: usize, j: usize| {
        let (a, b) = (segs[i].length, segs[j].length);
        (NEC_SMIN * a.min(b), NEC_SMIN * a.max(b))
    };
    for p in 0..2 * n {
        let pp = point(segments, p);
        let k = key(pp);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(cands) = grid.get(&[k[0] + dx, k[1] + dy, k[2] + dz]) else {
                        continue;
                    };
                    for &q in cands {
                        let (i, j) = (p / 2, q / 2);
                        if q <= p || i == j {
                            continue;
                        }
                        let d = l1(pp, point(segments, q));
                        let (short, long) = band(segments, i, j);
                        if d <= short {
                            let (rp, rq) = (root(&mut parent, p), root(&mut parent, q));
                            parent[rp.max(rq)] = rp.min(rq);
                        } else if d <= long {
                            return Err(GeometryError::OneSidedJunction {
                                a: nec_name(segments, i),
                                b: nec_name(segments, j),
                                gap: d,
                                band_short: short,
                                band_long: long,
                            });
                        }
                    }
                }
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> =
        std::collections::BTreeMap::new();
    for p in 0..2 * n {
        let r = root(&mut parent, p);
        groups.entry(r).or_default().push(p);
    }
    let mut moved = vec![false; n];
    for members in groups.values().filter(|m| m.len() > 1) {
        // A clique, or refused: report the widest pair the rule does not join.
        let mut worst: Option<(usize, usize, f64, f64)> = None;
        for (x, &p) in members.iter().enumerate() {
            for &q in &members[x + 1..] {
                let d = l1(point(segments, p), point(segments, q));
                let short = if p / 2 == q / 2 {
                    -1.0
                } else {
                    band(segments, p / 2, q / 2).0
                };
                if d > short && worst.map_or(true, |w| d > w.2) {
                    worst = Some((p / 2, q / 2, d, short.max(0.0)));
                }
            }
        }
        if let Some((i, j, gap, short)) = worst {
            return Err(GeometryError::NonTransitiveJunction {
                a: nec_name(segments, i),
                b: nec_name(segments, j),
                gap,
                band: short,
            });
        }
        // A node inside a wire as drawn (its next segment starts there, straight on).
        let inside = |&&p: &&usize| {
            let i = p / 2;
            if p % 2 == 1 {
                segments
                    .get(i + 1)
                    .is_some_and(|b| goes_on(&segments[i], b))
            } else {
                i > 0 && goes_on(&segments[i - 1], &segments[i])
            }
        };
        let anchor = point(
            segments,
            *members.iter().find(inside).unwrap_or(&members[0]),
        );
        for &p in members {
            if point(segments, p) == anchor {
                continue;
            }
            let s = &mut segments[p / 2];
            if p % 2 == 0 {
                s.start = anchor;
            } else {
                s.end = anchor;
            }
            moved[p / 2] = true;
        }
    }
    for (s, m) in segments.iter_mut().zip(moved) {
        if m {
            s.rederive_from_ends();
        }
    }
    Ok(())
}

/// `snapped` with every wire whose end [`snap_junctions`] or [`snap_ground_contacts`] moved
/// from where it is `drawn` laid straight again, or `None` where that moves nothing (FND-536).
///
/// The snap tilts the one segment beside the joint, by up to [`NEC_SMIN`]; over 4.5e-5 rad
/// it counts as a straight run of its own, and `pulse` was up to 18 % off the same antenna
/// drawn closed. Here the end's displacement is spread over the wire: each node between it
/// and the next stop moves by the share of the way, as drawn, that is left from it to there.
///
/// A stop is a node that moved itself, a free end, a node of three ends or more, and a bend
/// as drawn; a wire written as several cards in line goes on through them. What the snaps
/// joined stays joined, and no node moves further than a joint did.
fn laid_straight(drawn: &[Segment], snapped: &[Segment]) -> Option<Vec<Segment>> {
    let at = |segs: &[Segment], p: usize| {
        let s = &segs[p / 2];
        if p % 2 == 0 {
            s.start
        } else {
            s.end
        }
    };
    let ends = 2 * drawn.len();
    let moved: Vec<bool> = (0..ends)
        .map(|p| !one_point(at(drawn, p), at(snapped, p), drawn[p / 2].length))
        .collect();
    if !moved.contains(&true) {
        return None;
    }
    // Every joint is one point to the bit after the snap; -0.0 is 0.0.
    let key = |p: usize| at(snapped, p).map(|x| (x + 0.0).to_bits());
    let mut nodes: std::collections::HashMap<[u64; 3], Vec<usize>> = Default::default();
    for p in 0..ends {
        nodes.entry(key(p)).or_default().push(p);
    }
    // The direction of a segment, as drawn, going in at its end `p`.
    let along = |p: usize| {
        let d = drawn[p / 2].direction;
        if p % 2 == 0 {
            d
        } else {
            d.map(|x| -x)
        }
    };
    // The end the wire goes on at from its end `q`, unless that is a stop.
    let next = |q: usize| match nodes[&key(q)][..] {
        [a, b] if !moved[a] && !moved[b] => {
            let r = if a == q { b } else { a };
            dir_aligned(along(q ^ 1), along(r), 1e-6).then_some(r)
        }
        _ => None,
    };
    let mut shift = vec![[0.0_f64; 3]; ends];
    let mut laid = false;
    for p in (0..ends).filter(|&p| moved[p]) {
        // The inside nodes from `p` to the stop, as the end on each side and the way to it.
        let (mut way, mut inside, mut q) = (drawn[p / 2].length, Vec::new(), p ^ 1);
        while let Some(r) = next(q) {
            inside.push((q, r, way));
            way += drawn[r / 2].length;
            q = r ^ 1;
        }
        let (from, to) = (at(drawn, p), at(snapped, p));
        for (q, r, s) in inside {
            laid = true;
            for x in 0..3 {
                let part = (to[x] - from[x]) * (1.0 - s / way);
                shift[q][x] += part;
                shift[r][x] += part;
            }
        }
    }
    laid.then(|| {
        let mut out = snapped.to_vec();
        for (i, s) in out.iter_mut().enumerate() {
            let (a, b) = (shift[2 * i], shift[2 * i + 1]);
            if (a, b) != ([0.0; 3], [0.0; 3]) {
                for x in 0..3 {
                    s.start[x] += a[x];
                    s.end[x] += b[x];
                }
                s.rederive_from_ends();
            }
        }
        out
    })
}

/// Whether `b` starts where `a` ends as drawn, in one straight line with it.
fn goes_on(a: &Segment, b: &Segment) -> bool {
    one_point(a.end, b.start, a.length) && dir_aligned(a.direction, b.direction, 1e-6)
}

/// Whether two ends are drawn at one point, on a segment of length `len`. A card's last end
/// is its start plus its length, which can miss the next card's start by the last digit.
fn one_point(a: [f64; 3], b: [f64; 3], len: f64) -> bool {
    dist2(a, b) <= (1e-9 * len) * (1e-9 * len)
}

/// `(tag, segment number)` for the `i`-th segment as NEC numbers it: the running
/// occurrence of its tag, which is what [`number`] assigns later.
fn nec_name(segs: &[Segment], i: usize) -> (u32, u32) {
    let tag = segs[i].tag;
    (
        tag,
        segs[..=i].iter().filter(|s| s.tag == tag).count() as u32,
    )
}

/// The centre of the deck segment a flank at `segs[i]` is a piece of (FND-227), for a caller
/// that judges a flank as its deck segment (a type-5 load, per metre) and reads the centre's
/// `tag_index` and `abs_index`. `None` when `segs[i]` is not a flank.
pub(crate) fn flank_centre(segs: &[Segment], i: usize) -> Option<&Segment> {
    let SegmentPart::Flank { to_centre, .. } = segs.get(i)?.part else {
        return None;
    };
    let centre = segs.get(i.checked_add_signed(to_centre as isize)?)?;
    (centre.part == SegmentPart::Centre).then_some(centre)
}

/// Re-number `global_index` in final order, `tag_index` as NEC counts it — the
/// running occurrence of each tag (see `Segment::tag_index`, FND-135) — and
/// `abs_index` as NEC's absolute segment number, the running count of deck
/// segments (FND-282). Both numberings in one loop, so they cannot drift apart. A
/// flank does not count — the deck does not know it — and is numbered 0 in both,
/// its parent the centre it is a piece of.
fn number(mut segments: Vec<Segment>) -> Vec<Segment> {
    let mut seen: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    let mut absolute = 0u32;
    for (i, s) in segments.iter_mut().enumerate() {
        s.global_index = i;
        let tag = s.tag;
        let n = seen.entry(tag).or_insert(0);
        match s.part {
            SegmentPart::Flank { to_centre, .. } => {
                // Before its centre it belongs to the next number.
                let parent = if to_centre > 0 { *n + 1 } else { *n };
                s.tag_index = 0;
                s.abs_index = 0;
                s.part = SegmentPart::Flank { parent, to_centre };
            }
            _ => {
                *n += 1;
                absolute += 1;
                s.tag_index = *n;
                s.abs_index = absolute;
            }
        }
    }
    segments
}

/// `values` (one per solved segment — currents, charges) at the deck's segments
/// only: a refined end's flanks dropped, its centre standing for the deck segment
/// (FND-227). Index `i` of the result is the deck's `i`-th segment, as an output
/// row or a reference solver (nec2c) numbers it.
pub fn deck_values<T: Copy>(segs: &[Segment], values: &[T]) -> Vec<T> {
    segs.iter()
        .zip(values)
        .filter(|(s, _)| s.is_deck_segment())
        .map(|(_, v)| *v)
        .collect()
}

/// For each segment, whether it has a free end: an end point no other segment
/// shares (within [`crate::hallen_session::JUNCTION_TOL_M`]), and — over a ground —
/// not on the ground plane, where its image joins it.
///
/// The rule the Hallén solve applies (`wire_endpoints_from_segs`,
/// `split_at_touching_ends`): wires join where end points meet; a touch in the
/// middle of a segment stays unconnected, as in NEC, so that end is free.
pub fn free_end_segments(segs: &[Segment], grounded: bool) -> Vec<bool> {
    let tol = crate::hallen_session::JUNCTION_TOL_M;
    // End points bucketed on a grid much coarser than the tolerance; a match is
    // looked for in the point's cell and its neighbours.
    let cell = 1e3 * tol;
    let key = |p: &[f64; 3]| {
        [
            (p[0] / cell).floor() as i64,
            (p[1] / cell).floor() as i64,
            (p[2] / cell).floor() as i64,
        ]
    };
    let mut grid: std::collections::HashMap<[i64; 3], Vec<(usize, [f64; 3])>> =
        std::collections::HashMap::new();
    for (i, s) in segs.iter().enumerate() {
        for p in [s.start, s.end] {
            grid.entry(key(&p)).or_default().push((i, p));
        }
    }
    let shared = |i: usize, p: &[f64; 3]| {
        let k = key(p);
        (-1..=1).any(|dx| {
            (-1..=1).any(|dy| {
                (-1..=1).any(|dz| {
                    grid.get(&[k[0] + dx, k[1] + dy, k[2] + dz])
                        .is_some_and(|pts| {
                            pts.iter().any(|&(j, q)| {
                                j != i
                                    && ((p[0] - q[0]).powi(2)
                                        + (p[1] - q[1]).powi(2)
                                        + (p[2] - q[2]).powi(2))
                                    .sqrt()
                                        <= tol
                            })
                        })
                })
            })
        })
    };
    let on_ground = |p: &[f64; 3]| grounded && p[2] <= crate::ground_contact::GROUND_CONTACT_EPS_M;
    segs.iter()
        .enumerate()
        .map(|(i, s)| {
            [s.start, s.end]
                .iter()
                .any(|p| !shared(i, p) && !on_ground(p))
        })
        .collect()
}

/// Whether the deck's ground joins a wire end on the ground plane to its image,
/// so that end is not free: PEC and finite ground alike (`GN 1`, `GN 0`, `GN 2`),
/// as NEC connects a wire to any ground it touches. The `grounded` that
/// [`build_geometry`] refines by, and so the one a caveat about its free ends
/// must judge by.
pub fn ground_joins_wire_ends(deck: &NecDeck) -> bool {
    matches!(
        ground_model_from_deck(deck),
        GroundModel::PerfectConductor | GroundModel::SimpleFiniteGround { .. }
    )
}

/// For each segment, whether it lies at a free wire end — on either geometry.
///
/// On the Hallén geometry ([`build_geometry`]) a deck segment at a free end has
/// been split into thirds and the deck's reference resolves to the centre third,
/// whose own ends are shared with its flanks, so a flank of it that is free
/// answers for it. That it is a centre does not: a straight run one segment long
/// between two nodes is split too. On the deck's own geometry ([`build_deck_geometry`]: the
/// MPIE, the pulse and continuity bases) every part is `Whole` and
/// [`free_end_segments`] answers. One definition of "a feed at a free end" for
/// the Hallén caveat and the MPIE refusal (FND-294).
pub fn at_free_end(segs: &[Segment], grounded: bool) -> Vec<bool> {
    let free = free_end_segments(segs, grounded);
    let mut at_end = free.clone();
    for (i, s) in segs.iter().enumerate() {
        if let SegmentPart::Flank { to_centre, .. } = s.part {
            let centre = i.checked_add_signed(to_centre as isize);
            if let Some(answer) = centre.and_then(|c| at_end.get_mut(c)).filter(|_| free[i]) {
                *answer = true;
            }
        }
    }
    at_end
}

/// FND-505's ratio threshold: a segment at least this many times longer than its
/// distance from a free wire end. EMPIRICAL — fitted on λ/2 dipoles at 14 MHz,
/// radii 0.1–10 mm, not derived; a stopgap that goes with the basis redesign.
pub const SHORT_END_RATIO_MIN: f64 = 7.0;
/// FND-505's floor: `ln(r / SHORT_END_RATIO_REF) · (d + h) / λ` at least this,
/// so a fine mesh whose short end is electrically tiny is not caveated. EMPIRICAL,
/// fitted on the same λ/2 dipoles as [`SHORT_END_RATIO_MIN`].
pub const SHORT_END_FLOOR: f64 = 0.01;
/// The ratio at which FND-505's floor term vanishes. EMPIRICAL, as above.
pub const SHORT_END_RATIO_REF: f64 = 3.0;

/// A free wire end that FND-505 caveats: walking in from the tip, segment `seg`
/// is `ratio` times longer than its distance from the tip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShortFreeEnd {
    /// The segment at the free end: an index into the segments judged.
    pub end: usize,
    /// The segment with the largest ratio of those that trip both clauses.
    pub seg: usize,
    /// `h / d`: that segment's length over its distance from the tip.
    pub ratio: f64,
}

/// FND-505 (a stopgap, removed with the Hallén basis redesign): the free wire
/// ends at which Hallén's pulse basis is off — a short piece at the tip beside a much
/// longer segment. On λ/2 dipoles G came out 2.4–20 % low where nec2c and the MPIE stay
/// within a few percent; on shorter ones it comes out high (FND-552).
///
/// `segs` must be the deck's own segments ([`build_deck_geometry`]), not the
/// Hallén geometry: its free-end thirds are the refinement, not the deck's mesh.
/// From each free end the walk goes inward along the merged straight conductor
/// ([`merge_collinear_wire_endpoints`], which may span several `GW` cards joined
/// end to end) and stops at a bend ([`drawn_straight`]) or at a junction,
/// where a third wire ends. For each segment `j` on the walk, `d` is
/// the distance from the tip to its near end and `h` its length; the end segment
/// itself (`d = 0`) is skipped. An end is returned when some `j` has
/// `h / d ≥` [`SHORT_END_RATIO_MIN`] and
/// `ln((h / d) / SHORT_END_RATIO_REF) · (d + h) / λ ≥` [`SHORT_END_FLOOR`] —
/// once, naming the `j` with the largest ratio.
///
/// The constants are EMPIRICAL: fitted on λ/2 dipoles at 14 MHz with radii of
/// 0.1–10 mm, not derived. `wavelength_m` is the run's shortest, its worst case.
pub fn short_free_ends(segs: &[Segment], grounded: bool, wavelength_m: f64) -> Vec<ShortFreeEnd> {
    let free = free_end_segments(segs, grounded);
    // A joint between two generated wires is a junction when a third wire ends
    // there: the walk stops, as `merge_collinear_wire_endpoints` does not weld it.
    let blocks = wire_endpoints_from_segs(segs);
    let mut block_last = vec![false; segs.len()];
    for &(_, l) in &blocks {
        block_last[l] = true;
    }
    let junction_after = |a: usize| {
        let p = segs[a].end;
        block_last[a]
            && blocks
                .iter()
                .flat_map(|&(f, l)| [segs[f].start, segs[l].end])
                .filter(|&e| dist2(e, p) < MERGE_POS_TOL_M * MERGE_POS_TOL_M)
                .count()
                != 2
    };
    let mut out = Vec::new();
    for (first, last) in merge_wires(segs, drawn_straight) {
        if last <= first {
            continue; // one segment: nothing straight beside the end
        }
        // Within a chain the first segment's end is its neighbour's start, so a
        // free first segment is free at its start, and the last at its end. The
        // walk goes inward from there, as far as the conductor runs straight.
        for (end, step) in [(first, 1isize), (last, -1)] {
            if !free[end] {
                continue;
            }
            let mut d = segs[end].length;
            let mut best: Option<ShortFreeEnd> = None;
            let mut p = end;
            while let Some(j) = p.checked_add_signed(step).filter(|&j| j < segs.len()) {
                // The joint between them, in chain order.
                let a = p.min(j);
                if !drawn_straight(&segs[a], &segs[a + 1]) {
                    break; // a bend (or no joint at all)
                }
                if junction_after(a) {
                    break;
                }
                let h = segs[j].length;
                let r = h / d;
                if r >= SHORT_END_RATIO_MIN
                    && (r / SHORT_END_RATIO_REF).ln() * (d + h) / wavelength_m >= SHORT_END_FLOOR
                    && best.map_or(true, |b| r > b.ratio)
                {
                    best = Some(ShortFreeEnd {
                        end,
                        seg: j,
                        ratio: r,
                    });
                }
                d += h;
                p = j;
            }
            out.extend(best);
        }
    }
    out
}

/// FND-504's scope boundary: a deck segment longer than λ over this is coarse.
///
/// A SCOPE BOUNDARY, not a fitted accuracy constant. The user put 18 segments per
/// wavelength out of the Hallén basis redesign's scope (2026-12-19); the coarsest
/// in-scope gate mesh is 22; 20 is the round value between. FND-504's
/// measurements agree with it as a boundary (on a λ/2 dipole both solvers read G
/// within 10 % of nec2c's limit from 18 segments per wavelength).
///
/// Known limit: the rule is per wavelength. A 0.1 λ wire of 3 segments is not
/// coarse by it, and nothing has been measured there.
pub const COARSE_SEGMENTS_PER_WAVELENGTH: f64 = 20.0;

/// The relative slack on [`COARSE_SEGMENTS_PER_WAVELENGTH`], so a deck written at
/// exactly 20 segments per wavelength to six decimals is not called coarse.
const COARSE_TOLERANCE: f64 = 1e-6;

/// A mesh with segments longer than λ / [`COARSE_SEGMENTS_PER_WAVELENGTH`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoarseMesh {
    /// The longest segment: an index into the segments judged. Ties go to the
    /// first in deck order.
    pub longest: usize,
    /// That segment's length in wavelengths.
    pub length_lambda: f64,
    /// How many segments are longer than the threshold.
    pub count: usize,
}

/// FND-504: whether any of `segs` is longer than λ / [`COARSE_SEGMENTS_PER_WAVELENGTH`]
/// at `wavelength_m`, with a relative tolerance of 1e-6. `None` when none is.
///
/// Every segment counts, on any wire, bent or straight, with or without a free
/// end — arcs and helices by their chord. `segs` must be the deck's own segments
/// ([`build_deck_geometry`]): the Hallén geometry cuts each free-end segment in
/// three, which would hide a coarse end segment.
pub fn coarse_segments(segs: &[Segment], wavelength_m: f64) -> Option<CoarseMesh> {
    let over = |s: &Segment| {
        s.length * COARSE_SEGMENTS_PER_WAVELENGTH / wavelength_m > 1.0 + COARSE_TOLERANCE
    };
    let count = segs.iter().filter(|s| over(s)).count();
    if count == 0 {
        return None;
    }
    let mut longest = 0;
    for (i, s) in segs.iter().enumerate() {
        if s.length > segs[longest].length {
            longest = i;
        }
    }
    Some(CoarseMesh {
        longest,
        length_lambda: segs[longest].length / wavelength_m,
        count,
    })
}

/// Where a segment is cut: in three, at the fraction `t` of its length from each end, or
/// round a port. Symmetric, so that the centre's midpoint is the deck segment's, which every feed, load,
/// port and report relies on.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Cut {
    /// Equal thirds: every segment no other wire touches there.
    Thirds,
    /// `t`, in place of the third.
    At(f64),
    /// Round the gap of a source, a lumped load or a network port (FND-588): a centre, two
    /// pieces as long on each side, then each twice the last, this many a side. The gap then
    /// stands among equal short pieces whatever the deck's mesh, a bend or an end beside it,
    /// which [`crate::port_gap`] rests on.
    Port(u32),
}

impl Cut {
    /// In the order they are tried after the thirds: coarse steps first, since a node of
    /// one wire close beside another's costs the `pulse` basis accuracy.
    const OTHERS: [f64; 10] = [
        0.3, 0.36, 0.27, 0.39, 0.24, 0.315, 0.345, 0.285, 0.375, 0.255,
    ];

    /// The cuts as fractions of the segment. The thirds are divided as they were before
    /// there was another cut, so no other deck moves by a bit.
    fn fractions(self) -> Vec<f64> {
        match self {
            Cut::Thirds => vec![1.0 / 3.0, 2.0 / 3.0],
            Cut::At(t) => vec![t, 1.0 - t],
            Cut::Port(side) => {
                // In centre lengths: the pieces of a side from the centre out are 1, 1, 2,
                // 4, …, so `i` of them reach 2^(i−1) + 1/2 from the middle of `whole`.
                let whole = Cut::port_centres(side);
                let reach = |i: u32| {
                    let from_centre = if i == 0 { 0 } else { 1 << (i - 1) };
                    (f64::from(from_centre) + 0.5) / whole
                };
                let before = (0..side).rev().map(|i| 0.5 - reach(i));
                before.chain((0..side).map(|i| 0.5 + reach(i))).collect()
            }
        }
    }

    /// The length of a segment cut with `side` pieces a side, in lengths of its centre.
    fn port_centres(side: u32) -> f64 {
        f64::from((1u32 << side) + 1)
    }

    /// The pieces this cut adds.
    fn added(self) -> usize {
        match self {
            Cut::Thirds | Cut::At(_) => 2,
            Cut::Port(side) => 2 * side as usize,
        }
    }

    /// The cuts round a port of a segment `radii` long, the one whose centre is nearest the
    /// gap ([`crate::port_gap::GAP_RADII`]) first; none for a segment shorter than the gap,
    /// which is wider than any piece of it. No piece is so short (the segment is `length`
    /// metres) that its two ends would be one node.
    fn round_a_port(radii: f64, length: f64) -> Vec<Cut> {
        let gap = crate::port_gap::GAP_RADII;
        if radii.is_nan() || radii < gap {
            return Vec::new();
        }
        let off = |side: u32| (radii / Cut::port_centres(side) / gap).ln().abs();
        let joint = crate::hallen_session::JUNCTION_TOL_M;
        let mut sides: Vec<u32> = (2..=24)
            .filter(|&side| length / Cut::port_centres(side) > joint)
            .collect();
        sides.sort_by(|&a, &b| off(a).total_cmp(&off(b)));
        sides.truncate(3);
        sides.into_iter().map(Cut::Port).collect()
    }
}

/// How near another wire a cut may come: twice the distance at which the solvers take two
/// nodes for one ([`crate::hallen_session::JUNCTION_TOL_M`]), since they differ in whether
/// the tolerance itself is within it. An end from 1.1 µm to 1 cm from a cut moves nothing.
const CUT_CLEARANCE_M: f64 = 2.0 * crate::hallen_session::JUNCTION_TOL_M;

/// Where each segment `split` marks is cut, `None` for the others; or the first with no
/// place left.
///
/// A cut makes two nodes the deck does not have, and wires are joined where their nodes
/// meet. One that falls on another wire's end, or on its cut or node, would join two wires
/// that only touch, as NEC does not (FND-546): a stem ending on the third of an end segment
/// read 8.59 − j1171 Ω for 2.75 − j2099 beside it. So the cut moves until it is clear of
/// every other wire's axis, on which all of those lie, so that a crossing there is still seen
/// as one. A wire that runs along this segment closer than that, all the way, blocks every
/// place, and joins nothing except at its nodes: of such a one only the ends and cuts count. A segment joined to this one is not in the way: two straight
/// segments that share an end meet nowhere else. Nor is one further along the same
/// straight run, which comes that near only in pieces under two micrometres (FND-543).
///
/// A segment `ports` marks is cut round its port ([`Cut::round_a_port`]), by the same rule; one
/// that has no such place, or is too short for it, is cut as `split` says, or left whole.
fn cut_points(segs: &[Segment], split: &[bool], ports: &[bool]) -> Result<Vec<Option<Cut>>, usize> {
    let marked: Vec<bool> = split.iter().zip(ports).map(|(&s, &p)| s || p).collect();
    let bounds: Vec<[[f64; 3]; 2]> = segs
        .iter()
        .map(|s| {
            [
                [0, 1, 2].map(|k| s.start[k].min(s.end[k])),
                [0, 1, 2].map(|k| s.start[k].max(s.end[k])),
            ]
        })
        .collect();
    let mut cuts: Vec<Option<Cut>> = vec![None; segs.len()];
    let on = |s: &Segment, t: f64| [0, 1, 2].map(|k| s.start[k] + (s.end[k] - s.start[k]) * t);
    let tiny = |(s, &cut): (&Segment, &bool)| cut && s.length <= 2.0 * CUT_CLEARANCE_M;
    let runs = (segs.iter().zip(&marked).any(tiny)).then(|| StraightRuns::of(segs).run_of);
    let one_run = |i: usize, j: usize| runs.as_ref().is_some_and(|r| r[i] == r[j]);
    for (i, s) in segs.iter().enumerate().filter(|&(i, _)| marked[i]) {
        let [lo, hi] = bounds[i];
        let near: Vec<(usize, &Segment)> = segs
            .iter()
            .enumerate()
            .filter(|&(j, o)| {
                let [a, b] = bounds[j];
                j != i
                    && !one_run(i, j)
                    && (0..3)
                        .all(|k| a[k] <= hi[k] + CUT_CLEARANCE_M && b[k] >= lo[k] - CUT_CLEARANCE_M)
                    && !crate::validate::segments_share_endpoint(
                        s,
                        o,
                        crate::hallen_session::JUNCTION_TOL_M,
                    )
            })
            .collect();
        // A piece under the tolerance would itself be a joint: its two ends one node.
        let long_enough =
            |t: f64| t.min(1.0 - 2.0 * t) * s.length > crate::hallen_session::JUNCTION_TOL_M;
        let others = Cut::OTHERS.into_iter().filter(|&t| long_enough(t));
        let round_it = ports[i].then(|| Cut::round_a_port(s.length / s.radius, s.length));
        let mut places: Vec<Cut> = round_it.into_iter().flatten().collect();
        if split[i] {
            places.push(Cut::Thirds);
            places.extend(others.map(Cut::At));
        }
        let off_axis = |o: &Segment, cut: Cut| {
            let near = |t| from_axis(o, on(s, t)) <= CUT_CLEARANCE_M;
            !cut.fractions().into_iter().any(near)
        };
        // The cuts of the segments before this one; those after it will keep clear of this.
        let off_nodes = |j: usize, o: &Segment, cut: Cut| {
            let placed = cuts[j].map_or(Vec::new(), Cut::fractions);
            let nodes = [o.start, o.end]
                .into_iter()
                .chain(placed.into_iter().map(|t| on(o, t)));
            nodes.into_iter().all(|q| {
                cut.fractions().into_iter().all(|t| {
                    let p = on(s, t);
                    let d = [0, 1, 2].map(|k| p[k] - q[k]);
                    dot(d, d).sqrt() > CUT_CLEARANCE_M
                })
            })
        };
        let near: Vec<(usize, &Segment, bool)> = near
            .into_iter()
            .map(|(j, o)| (j, o, !places.iter().any(|&cut| off_axis(o, cut))))
            .collect();
        let cut = places.iter().copied().find(|&cut| {
            near.iter().all(|&(j, o, alongside)| {
                if alongside {
                    off_nodes(j, o, cut)
                } else {
                    off_axis(o, cut)
                }
            })
        });
        if cut.is_none() && split[i] {
            return Err(i);
        }
        cuts[i] = cut;
    }
    Ok(cuts)
}

/// The distance from `p` to the nearest point of the segment.
fn from_axis(s: &Segment, p: [f64; 3]) -> f64 {
    let along = [0, 1, 2].map(|k| s.end[k] - s.start[k]);
    let to = [0, 1, 2].map(|k| p[k] - s.start[k]);
    let t = (dot(to, along) / dot(along, along)).clamp(0.0, 1.0);
    let d = [0, 1, 2].map(|k| to[k] - t * along[k]);
    dot(d, d).sqrt()
}

/// Cut each segment `cuts` names: flanks, centre, flanks.
fn refine(segs: Vec<Segment>, cuts: &[Option<Cut>]) -> Vec<Segment> {
    let added: usize = cuts.iter().flatten().map(|c| c.added()).sum();
    let mut out = Vec::with_capacity(segs.len() + added);
    for (s, cut) in segs.into_iter().zip(cuts) {
        match *cut {
            None => out.push(s),
            // A third is the length divided, as it was before there was another cut, so no
            // other deck moves by a bit.
            Some(cut @ Cut::Thirds) => {
                let third = s.length / 3.0;
                out.extend(pieces(&s, &cut.fractions(), 3.0 * third, |_| third));
            }
            Some(cut) => {
                let length = s.length;
                out.extend(pieces(&s, &cut.fractions(), length, |t| length * t));
            }
        }
    }
    out
}

/// `s` cut at the fractions `at` of its length, an even number of them and symmetric, so that
/// the middle piece is the centre and its midpoint the deck segment's. Every other piece is a
/// flank that knows where its centre is. `length` gives a piece's from its share of `s`.
fn pieces<'a>(
    s: &'a Segment,
    at: &[f64],
    cut_from: f64,
    length: impl Fn(f64) -> f64 + 'a,
) -> impl Iterator<Item = Segment> + 'a {
    debug_assert!(at.len() % 2 == 0, "{} cuts have no middle", at.len());
    let centre = at.len() / 2;
    let nodes: Vec<f64> = [0.0]
        .into_iter()
        .chain(at.iter().copied())
        .chain([1.0])
        .collect();
    let point = move |t: f64| [0, 1, 2].map(|k| s.start[k] + (s.end[k] - s.start[k]) * t);
    (0..=2 * centre).map(move |i| {
        let (t0, t1) = (nodes[i], nodes[i + 1]);
        let (part, midpoint) = if i == centre {
            (SegmentPart::Centre, s.midpoint)
        } else {
            let to_centre = centre as i32 - i as i32;
            (
                SegmentPart::Flank {
                    parent: 0,
                    to_centre,
                },
                point(0.5 * (t0 + t1)),
            )
        };
        Segment {
            start: point(t0),
            end: point(t1),
            midpoint,
            length: length(t1 - t0),
            cut_from,
            part,
            ..s.clone()
        }
    })
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

/// Refuse a card that would take the running segment total past [`MAX_SEGMENTS`].
///
/// A *running* total, checked before each card expands, rather than a per-card
/// limit: `GM` copy cards double the structure, so forty innocent-looking cards
/// compose into a 2^40 blow-up that no per-card check would ever see.
///
/// Done in `u64` on purpose. The deck supplies `u32` counts, and the projections
/// this guards — `have + adding`, and `originals * count` for `GR` — overflow
/// `u32` for exactly the inputs the guard exists to catch, so doing the
/// arithmetic in the input's own type would wrap into a passing number.
fn check_segment_budget(have: usize, adding: u64, card: &'static str) -> Result<(), GeometryError> {
    let projected = have as u64 + adding;
    if projected > MAX_SEGMENTS as u64 {
        return Err(GeometryError::SegmentBudgetExceeded { card, projected });
    }
    Ok(())
}

/// How many copies a `GM` or `GR` card may make of `src_len` segments, `have`
/// segments being in the structure already: `copies` when the structure stays
/// within [`MAX_SEGMENTS`], 0 when there is nothing to copy, an error otherwise.
///
/// The count is a deck-supplied number up to `i32::MAX`, and a loop over it that
/// copies no segment still costs a pass per count: `GM 0 2147483647 …` before any
/// wire spun 4.9 s and `GR 0 2147483647` 32.5 s (FND-340), where the budget check
/// `0 × count` passed. nec2c copies nothing and solves in a millisecond. So an
/// empty source is zero copies, which the budget could not say.
fn bounded_copy_count(
    src_len: usize,
    have: usize,
    copies: u32,
    card: &'static str,
) -> Result<u32, GeometryError> {
    if src_len == 0 {
        return Ok(0);
    }
    check_segment_budget(have, src_len as u64 * u64::from(copies), card)?;
    Ok(copies)
}

// Passes of the copy loops of `apply_gm` and `apply_gr`, counted by their tests:
// a wall-clock assertion on "spins 5 seconds" is a flaky gate, a count is not.
#[cfg(test)]
thread_local! {
    static COPY_PASSES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The shortest segment a `GC` taper may make, absolute: three junction
/// tolerances, since the Hallén refinement splits a free-end segment into thirds
/// before the tolerance is applied to them (FND-227).
const MIN_TAPER_SEGMENT_M: f64 = MIN_SPLIT_SEGMENT_M;

/// The shortest segment whose thirds keep their ends apart, by the junction tolerance:
/// ends closer than that are one point to the solve, so the thirds of a shorter run would
/// join wires that do not touch. No ordinary deck comes near it: a fed segment is refused
/// under two radii, and an unfed one within 1e-3 of the longer segment beside it.
const MIN_SPLIT_SEGMENT_M: f64 = 3.0 * crate::hallen_session::JUNCTION_TOL_M;

/// A `GW` of radius 0 tapered by its `GC`: nec2c's `wire`, in its float order.
/// Each segment `RDEL` times the one before (the first `L(1 − RDEL)/(1 − RDEL^NS)`;
/// within 1e-6 of 1, `NS` equal steps of `(P2 − P1)/NS`), each starting at the
/// previous one's end, the last ending at `P2` exactly; the radii from `RAD1` by
/// `(RAD2/RAD1)^(1/(NS − 1))` per segment, accumulated.
fn expand_tapered_wire(
    gw: &GwCard,
    gc: &nec_model::card::GcCard,
    out: &mut Vec<Segment>,
) -> Result<(), GeometryError> {
    if gw.segments == 0 {
        return Err(GeometryError::ZeroSegments { tag: gw.tag });
    }
    if gw.start == gw.end {
        return Err(GeometryError::ZeroLengthWire { tag: gw.tag });
    }
    check_segment_budget(out.len(), u64::from(gw.segments), "GW")?;
    let ns = gw.segments;
    let mut d: [f64; 3] = std::array::from_fn(|k| gw.end[k] - gw.start[k]);
    let (mut delz, rd) = if (gc.length_ratio - 1.0).abs() >= 1.0e-6 {
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        d = d.map(|c| c / len);
        let r = gc.length_ratio;
        (len * (1.0 - r) / (1.0 - r.powf(f64::from(ns))), r)
    } else {
        let fns = f64::from(ns);
        d = d.map(|c| c / fns);
        (1.0, 1.0)
    };
    // NS = 1 has no step (the parser refused one with RAD2 ≠ RAD1); nec2c's
    // 1/(NS − 1) is then infinite, but only multiplies after the one segment.
    let rrad = if ns > 1 {
        (gc.radius_end / gc.radius_start).powf(1.0 / (f64::from(ns) - 1.0))
    } else {
        1.0
    };
    let mut radz = gc.radius_start;
    let mut p = gw.start;
    for i in 0..ns {
        let mut q = [p[0] + d[0] * delz, p[1] + d[1] * delz, p[2] + d[2] * delz];
        if i + 1 == ns {
            q = gw.end;
        }
        let at = out.len();
        out.push(segment_between(gw.tag, i, p, q, radz, at));
        delz *= rd;
        radz *= rrad;
        p = q;
    }
    Ok(())
}

fn expand_wire(gw: &GwCard, out: &mut Vec<Segment>) -> Result<(), GeometryError> {
    if gw.segments == 0 {
        return Err(GeometryError::ZeroSegments { tag: gw.tag });
    }

    let [x1, y1, z1] = gw.start;
    let [x2, y2, z2] = gw.end;

    let wire_dx = x2 - x1;
    let wire_dy = y2 - y1;
    let wire_dz = z2 - z1;
    let wire_len = (wire_dx * wire_dx + wire_dy * wire_dy + wire_dz * wire_dz).sqrt();

    if wire_len == 0.0 {
        return Err(GeometryError::ZeroLengthWire { tag: gw.tag });
    }

    // Before the loop, not inside it: `gw.segments` is a u32 straight off the
    // card, so `GW 1 4000000000` is a ~512 GB allocation from a one-line deck.
    check_segment_budget(out.len(), u64::from(gw.segments), "GW")?;

    let direction = [wire_dx / wire_len, wire_dy / wire_len, wire_dz / wire_len];
    let n = gw.segments as f64;
    let seg_len = wire_len / n;

    for i in 0..gw.segments {
        let t0 = i as f64 / n;
        let t1 = (i as f64 + 1.0) / n;
        let tm = (t0 + t1) * 0.5;

        let start = [x1 + wire_dx * t0, y1 + wire_dy * t0, z1 + wire_dz * t0];
        let end = [x1 + wire_dx * t1, y1 + wire_dy * t1, z1 + wire_dz * t1];
        let midpoint = [x1 + wire_dx * tm, y1 + wire_dy * tm, z1 + wire_dz * tm];

        out.push(Segment {
            tag: gw.tag,
            tag_index: i + 1,
            wire: 0,
            abs_index: 0,
            global_index: out.len(),
            start,
            end,
            midpoint,
            direction,
            length: seg_len,
            radius: gw.radius,
            part: SegmentPart::Whole,
            cut_from: 0.0,
            tapered: false,
        });
    }

    Ok(())
}

/// Apply a GM card: rotate then translate a suffix of the structure, optionally
/// generating `repeat_count` copies of it.
///
/// The three rules here are NEC-2's, and all three differed from what fnec did
/// before (FND-119). Each is pinned by a test against nec2c.
///
/// - **`ITS` selects a SUFFIX in definition order.** It resolves to the first
///   segment carrying that tag; everything from there to the end of the
///   structure is affected. Not a tag range, and not "every tag ≥ ITS": with
///   wires defined 5, 2, 3, moving from tag 2 moves wires 2 **and** 3 and leaves
///   5 alone. `0` means the whole structure. A tag no wire carries is refused —
///   nec2c exits 255 there, and fnec used to match nothing and carry on.
/// - **`NRPT`, not `ITGI`, decides copy-versus-in-place.** `NRPT == 0` moves the
///   suffix where it stands; fnec keyed this off `ITGI == 0`, a different
///   condition producing a different structure.
/// - **An in-place move applies `ITGI` to the tags as well**, so
///   `GM 10 0 … 1. 0` leaves three segments all tagged 11. Tag-0 segments are
///   never retagged, matching nec2c's `if (itag[i] != 0)` guard.
///
/// Copies are cumulative: copy *k* is the transform applied *k* times, tagged
/// `tag + k·ITGI`. That falls out of building each copy from the PREVIOUS one
/// rather than from the original, which is also what nec2c does — so neither
/// property needs special-casing.
fn apply_gm(
    gm: &GmCard,
    segs: &mut Vec<Segment>,
    next_wire: &mut u32,
) -> Result<(), GeometryError> {
    // Resolve ITS to where the affected suffix begins.
    let start_idx = if gm.start_tag == 0 {
        0
    } else {
        segs.iter()
            .position(|s| s.tag == gm.start_tag)
            .ok_or(GeometryError::StartTagNotFound {
                tag: gm.start_tag,
                empty: segs.is_empty(),
            })?
    };
    let suffix_len = segs.len() - start_idx;

    let retag = |tag: u32| copy_tag(tag, gm.tag_increment, "GM");

    if gm.repeat_count == 0 {
        for seg in segs.iter_mut().skip(start_idx) {
            seg.tag = retag(seg.tag)?;
            seg.start = transform_point(seg.start, gm);
            seg.end = transform_point(seg.end, gm);
            seg.midpoint = transform_point(seg.midpoint, gm);
            seg.direction = recompute_direction(seg.start, seg.end);
        }
        return Ok(());
    }

    // Before the loop, and in u64: NRPT is a deck-supplied multiplier exactly
    // like GR's count, and fifteen composing GM cards was FND-125's lesson. An
    // empty suffix makes no copy, whatever NRPT is (FND-340).
    let copies = bounded_copy_count(suffix_len, segs.len(), gm.repeat_count, "GM")?;

    let mut src = start_idx..segs.len();
    for _ in 0..copies {
        #[cfg(test)]
        COPY_PASSES.with(|c| c.set(c.get() + 1));
        let next_start = segs.len();
        let mut wires = CopyWires::new(next_wire);
        for i in src.clone() {
            let mut seg = segs[i].clone();
            seg.wire = wires.of(seg.wire);
            seg.tag = retag(seg.tag)?;
            seg.start = transform_point(seg.start, gm);
            seg.end = transform_point(seg.end, gm);
            seg.midpoint = transform_point(seg.midpoint, gm);
            seg.direction = recompute_direction(seg.start, seg.end);
            segs.push(seg);
        }
        // The next copy is built from the one just made, which is what makes the
        // transform and the tag increment both cumulative.
        src = next_start..segs.len();
    }
    Ok(())
}

/// The wire ordinals of ONE copy a `GM`, `GR` or `GX` card makes of the structure:
/// each original wire gets a fresh ordinal, the same for all of its segments.
///
/// A copy of one wire that starts where the last copy ended (a `GR` of one side of
/// a loop) is still its own wire, so the ordinal is taken per copy, not inferred
/// from a gap (FND-335).
struct CopyWires<'a> {
    next: &'a mut u32,
    made: std::collections::HashMap<u32, u32>,
}

impl<'a> CopyWires<'a> {
    fn new(next: &'a mut u32) -> Self {
        Self {
            next,
            made: std::collections::HashMap::new(),
        }
    }

    /// The copy's ordinal for the original wire `orig`.
    fn of(&mut self, orig: u32) -> u32 {
        let next = &mut *self.next;
        *self.made.entry(orig).or_insert_with(|| {
            let w = *next;
            *next += 1;
            w
        })
    }
}

/// The tag of a copy that a `GM`, `GR` or `GX` card makes of a segment tagged
/// `tag`: `tag + step`, except that tag 0 stays 0, as nec2c keeps it on all three
/// (its `move`, the rotation branch and `reflc`). One rule, so the three cannot
/// differ: `GR` did — it retagged tag-0 copies (found by Fable's review of `GX`).
fn copy_tag(tag: u32, step: u32, card: &'static str) -> Result<u32, GeometryError> {
    if tag == 0 {
        return Ok(0);
    }
    tag.checked_add(step)
        .ok_or_else(|| GeometryError::TagOverflow {
            card,
            detail: format!("tag {tag} plus tag increment {step}"),
        })
}

/// `GX`: reflect in the selected planes, z then y then x, as nec2c's `reflc`
/// does. Each pass appends a mirrored copy of every segment present, tagged
/// `tag + step` (tag 0 stays 0), and `step` doubles for the next pass. A segment
/// in or across the plane is refused by nec2c's absolute test (`|e1| + |e2| <=
/// 1e-5` m), and fnec refuses any crossing at all: nec2c lets one under
/// 1 mm × 1 mm through (`e1·e2 < -1e-6`) and then solves a structure with
/// overlapping segments (Fable's review measured 4e-11 − j2.9e-4 Ω).
fn apply_gx(
    gx: &GxCard,
    segs: &mut Vec<Segment>,
    next_wire: &mut u32,
) -> Result<(), GeometryError> {
    let mut step = Some(gx.tag_increment);
    for (on, axis) in [(gx.z, 2usize), (gx.y, 1), (gx.x, 0)] {
        if !on {
            continue;
        }
        let step_now = step.ok_or_else(|| GeometryError::TagOverflow {
            card: "GX",
            detail: format!("tag increment {} doubled per plane", gx.tag_increment),
        })?;
        for (i, s) in segs.iter().enumerate() {
            let (e1, e2) = (s.start[axis], s.end[axis]);
            if e1.abs() + e2.abs() <= 1.0e-5 || e1 * e2 < 0.0 {
                return Err(GeometryError::InSymmetryPlane {
                    tag: s.tag,
                    segment: i + 1,
                    axis: ['x', 'y', 'z'][axis],
                });
            }
        }
        check_segment_budget(segs.len(), segs.len() as u64, "GX")?;
        let originals = segs.clone();
        let mut wires = CopyWires::new(next_wire);
        for orig in &originals {
            let mut seg = orig.clone();
            seg.wire = wires.of(seg.wire);
            seg.tag = copy_tag(seg.tag, step_now, "GX")?;
            seg.start[axis] = -seg.start[axis];
            seg.end[axis] = -seg.end[axis];
            seg.rederive_from_ends();
            segs.push(seg);
        }
        step = step_now.checked_mul(2);
    }
    Ok(())
}

/// Apply a GR card as NEC-2 reads it (FND-247): the structure so far occurs
/// `occurrences` times in all, copy `k` rotated `k·360°/occurrences` about z and
/// tagged `+ k·I1` (tag 0 kept). nec2c builds each copy from the one before by one
/// step; the direct `k·360/n` agrees with it far below printed digits (its own
/// TP carries 2e-10 rad of error) and is exact at 90°, 180°, 270°.
fn apply_gr(
    gr: &GrCard,
    segs: &mut Vec<Segment>,
    next_wire: &mut u32,
) -> Result<(), GeometryError> {
    if gr.occurrences <= 1 {
        return Ok(());
    }
    // Snapshot original set of segments (before any copies).
    let originals: Vec<Segment> = segs.clone();
    // A card before any wire repeats nothing: no copy, no tag arithmetic, and so no
    // tag-overflow refusal about a structure that has no tags (FND-340).
    let copies = bounded_copy_count(originals.len(), segs.len(), gr.occurrences - 1, "GR")?;
    let step_deg = 360.0 / f64::from(gr.occurrences);
    for copy_idx in 1..=copies {
        #[cfg(test)]
        COPY_PASSES.with(|c| c.set(c.get() + 1));
        // Loop-invariant, and the multiply is where the overflow actually happens.
        let step =
            gr.tag_increment
                .checked_mul(copy_idx)
                .ok_or_else(|| GeometryError::TagOverflow {
                    card: "GR",
                    detail: format!("tag increment {} times copy {copy_idx}", gr.tag_increment),
                })?;
        let total_angle_deg = step_deg * copy_idx as f64;
        let cos_a = total_angle_deg.to_radians().cos();
        let sin_a = total_angle_deg.to_radians().sin();
        let mut wires = CopyWires::new(next_wire);
        for orig in &originals {
            let mut seg = orig.clone();
            seg.wire = wires.of(seg.wire);
            seg.tag = copy_tag(seg.tag, step, "GR")?;
            seg.start = rotate_z(seg.start, cos_a, sin_a);
            seg.end = rotate_z(seg.end, cos_a, sin_a);
            seg.midpoint = rotate_z(seg.midpoint, cos_a, sin_a);
            seg.direction = recompute_direction(seg.start, seg.end);
            segs.push(seg);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Geometry helpers
// ---------------------------------------------------------------------------

/// Apply GM rotation (Rx Ry Rz) then translation to a point.
///
/// Rotation order follows NEC convention: Rx, then Ry, then Rz.
fn transform_point(p: [f64; 3], gm: &GmCard) -> [f64; 3] {
    let p = rotate_x(
        p,
        gm.rot_x_deg.to_radians().cos(),
        gm.rot_x_deg.to_radians().sin(),
    );
    let p = rotate_y(
        p,
        gm.rot_y_deg.to_radians().cos(),
        gm.rot_y_deg.to_radians().sin(),
    );
    let p = rotate_z(
        p,
        gm.rot_z_deg.to_radians().cos(),
        gm.rot_z_deg.to_radians().sin(),
    );
    [
        p[0] + gm.translate_x,
        p[1] + gm.translate_y,
        p[2] + gm.translate_z,
    ]
}

fn rotate_x(p: [f64; 3], c: f64, s: f64) -> [f64; 3] {
    [p[0], c * p[1] - s * p[2], s * p[1] + c * p[2]]
}

fn rotate_y(p: [f64; 3], c: f64, s: f64) -> [f64; 3] {
    [c * p[0] + s * p[2], p[1], -s * p[0] + c * p[2]]
}

fn rotate_z(p: [f64; 3], c: f64, s: f64) -> [f64; 3] {
    [c * p[0] - s * p[1], s * p[0] + c * p[1], p[2]]
}

fn recompute_direction(start: [f64; 3], end: [f64; 3]) -> [f64; 3] {
    let dx = end[0] - start[0];
    let dy = end[1] - start[1];
    let dz = end[2] - start[2];
    let len = (dx * dx + dy * dy + dz * dz).sqrt();
    if len == 0.0 {
        [0.0, 0.0, 1.0] // degenerate — direction undefined
    } else {
        [dx / len, dy / len, dz / len]
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use nec_model::card::{Card, GmCard, GnCard, GrCard, GwCard};
    use nec_model::deck::NecDeck;

    fn deck_with_gw(tag: u32, segs: u32, start: [f64; 3], end: [f64; 3], r: f64) -> NecDeck {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag,
            segments: segs,
            start,
            end,
            radius: r,
        }));
        deck
    }

    /// Dipole along Z: 11-segment half-wave dipole at 28 MHz.
    /// Total length = 5.354 m; each segment ≈ 0.4867 m.
    /// FND-545: every card that makes, copies or moves wires keeps its joints on a finer
    /// mesh when they are drawn on one point, and is caught when one is drawn a little off.
    #[test]
    fn a_finer_mesh_joins_the_same_ends_under_every_geometry_card() {
        let change = |wires: &str| {
            let deck = nec_parser::parse(&format!("{wires}EX 0 1 2 0 1 0\nFR 0 1 0 0 14 0\nEN\n"))
                .unwrap()
                .deck;
            build_deck_geometry(&deck).unwrap_or_else(|e| panic!("{wires}: {e}"));
            let fine = crate::refine::refine_deck(&deck, 3, crate::refine::EndRule::Keep)
                .unwrap()
                .deck;
            joint_change(&deck, &fine, 3)
        };
        // `{g}` is the gap: 0.6 thousandths of a 1 m segment, over a third of one at 1x.
        let cases = [
            (
                "GW",
                "GW 1 5 0 0 0 5 0 0 .001\nGW 2 5 5 0 {g} 5 5 0 .001\nGE 0\n",
            ),
            // The copy 5 m on starts on the original's end.
            (
                "GM",
                "GW 1 5 0 0 0 5 0 0 .001\nGM 1 1 0 0 0 5 0 {g} 0\nGE 0\n",
            ),
            // A quarter turn about z: each side starts where the last one ends.
            ("GR", "GW 1 5 5 {g} 0 0 5 0 .001\nGR 1 4\nGE 0\n"),
            // Mirrored at x = 0, so the gap counts twice.
            ("GX", "GW 1 5 {g} 0 5 10 0 5 .001\nGX 1 100\nGE 0\n"),
            (
                "GS",
                "GW 1 5 0 0 0 5 0 0 .002\nGW 2 5 5 0 {g} 5 5 0 .002\nGS 0 0 .5\nGE 0\n",
            ),
            (
                "GC",
                "GW 1 5 0 0 0 5 0 0 0\nGC 0 0 1 .001 .001\nGW 2 5 5 0 {g} 5 5 0 .001\nGE 0\n",
            ),
            (
                "GA",
                "GA 1 6 4 0 180 .001\nGW 2 8 -4 0 {g} -12 0 0 .001\nGE 0\n",
            ),
            (
                "GH",
                "GH 1 20 4 8 2 2 2 2 .001\nGW 2 8 2 0 {g} 10 0 0 .001\nGE 0\n",
            ),
        ];
        for (card, wires) in cases {
            assert_eq!(change(&wires.replace("{g}", "0")), None, "{card}");
            let off = change(&wires.replace("{g}", "0.0006")).unwrap_or_else(|| panic!("{card}"));
            assert!(
                off.lets_go && off.what.contains("lets go of a joint"),
                "{card}: {}",
                off.what
            );
        }

        // On the ground: a contact is let go, or made where an arc's finer mesh dips to it.
        let over = |wires: &str, ge: u8| change(&format!("{wires}GE {ge}\nGN 1\n"));
        let mast = |z: &str| format!("GW 1 5 0 0 {z} 0 0 5 .001\n");
        assert_eq!(over(&mast("0"), 1), None);
        let off = over(&mast("0.0006"), 1).unwrap();
        assert!(
            off.lets_go && off.what.contains("ground contact"),
            "{}",
            off.what
        );
        // Two feet on the ground at every mesh, one a hair above it and one below: they meet
        // on it, though they are drawn further apart than the finer mesh joins.
        let feet = "GW 1 5 0 0 .0003 3 0 4 .001\nGW 2 5 0 0 -.0003 -3 0 4 .001\n";
        assert_eq!(over(feet, 1), None);
        // An arc whose lowest point is on the ground, a third along its middle segment.
        let made = over("GA 1 3 5 190 370 .001\nGM 0 0 0 0 0 0 0 5 0\n", 1).unwrap();
        assert!(
            !made.lets_go
                && made
                    .what
                    .contains("a point inside tag 1 segment 2 touches the ground"),
            "{}",
            made.what
        );
        // GE 0 connects nothing to the ground, so there is no contact to let go of.
        assert_eq!(over(&mast("0.0006"), 0), None);
    }

    #[test]
    fn dipole_segment_count_and_length() {
        let deck = deck_with_gw(1, 11, [0.0, 0.0, -2.677], [0.0, 0.0, 2.677], 0.001);
        // The deck's expansion; the free-end refinement is tested separately.
        let segs = build_deck_geometry(&deck).expect("should succeed");

        assert_eq!(segs.len(), 11);

        let expected_len = 5.354 / 11.0;
        for s in &segs {
            let diff = (s.length - expected_len).abs();
            assert!(diff < 1e-10, "segment length off: {}", s.length);
        }
    }

    #[test]
    fn direction_is_unit_vector() {
        let deck = deck_with_gw(1, 5, [0.0, 0.0, -1.0], [0.0, 0.0, 1.0], 0.001);
        let segs = build_geometry(&deck).unwrap();
        for s in &segs {
            let [dx, dy, dz] = s.direction;
            let mag = (dx * dx + dy * dy + dz * dz).sqrt();
            assert!((mag - 1.0).abs() < 1e-12, "direction not unit: {mag}");
        }
    }

    #[test]
    fn midpoint_is_centre_of_segment() {
        let deck = deck_with_gw(1, 3, [0.0, 0.0, 0.0], [3.0, 0.0, 0.0], 0.001);
        // The deck's expansion; the free-end refinement is tested separately.
        let segs = build_deck_geometry(&deck).unwrap();
        // Segments at x=[0,1], [1,2], [2,3]; midpoints at x=0.5, 1.5, 2.5
        let expected_midpoints = [0.5_f64, 1.5, 2.5];
        for (s, &ex) in segs.iter().zip(expected_midpoints.iter()) {
            assert!((s.midpoint[0] - ex).abs() < 1e-12);
        }
    }

    #[test]
    fn tag_and_indices_are_correct() {
        let deck = deck_with_gw(7, 4, [0.0, 0.0, 0.0], [4.0, 0.0, 0.0], 0.001);
        // The deck's expansion; the free-end refinement is tested separately.
        let segs = build_deck_geometry(&deck).unwrap();
        for (i, s) in segs.iter().enumerate() {
            assert_eq!(s.tag, 7);
            assert_eq!(s.tag_index, i as u32 + 1);
            assert_eq!(s.global_index, i);
        }
    }

    #[test]
    fn two_wires_global_indices_are_contiguous() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 1,
            segments: 3,
            start: [0.0, 0.0, 0.0],
            end: [3.0, 0.0, 0.0],
            radius: 0.001,
        }));
        deck.cards.push(Card::Gw(GwCard {
            tag: 2,
            segments: 2,
            start: [0.0, 1.0, 0.0],
            end: [2.0, 1.0, 0.0],
            radius: 0.001,
        }));
        // The deck's expansion; the free-end refinement is tested separately.
        let segs = build_deck_geometry(&deck).unwrap();
        assert_eq!(segs.len(), 5);
        for (i, s) in segs.iter().enumerate() {
            assert_eq!(s.global_index, i);
        }
    }

    #[test]
    fn zero_segments_is_error() {
        let deck = deck_with_gw(1, 0, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0.001);
        assert!(matches!(
            build_geometry(&deck),
            Err(GeometryError::ZeroSegments { tag: 1 })
        ));
    }

    #[test]
    fn zero_length_wire_is_error() {
        let deck = deck_with_gw(1, 3, [1.0, 1.0, 1.0], [1.0, 1.0, 1.0], 0.001);
        assert!(matches!(
            build_geometry(&deck),
            Err(GeometryError::ZeroLengthWire { tag: 1 })
        ));
    }

    #[test]
    fn no_wires_is_error() {
        let deck = NecDeck::new();
        assert!(matches!(build_geometry(&deck), Err(GeometryError::NoWires)));
    }

    #[test]
    fn ground_model_defaults_to_free_space_without_gn() {
        let deck = NecDeck::new();
        assert_eq!(ground_model_from_deck(&deck), GroundModel::FreeSpace);
    }

    #[test]
    fn ground_model_detects_perfect_conductor_gn1() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gn(GnCard {
            ground_type: 1,
            eps_r: None,
            sigma: None,
            radials: 0,
            screen: None,
            medium2: None,
        }));
        assert_eq!(ground_model_from_deck(&deck), GroundModel::PerfectConductor);
    }

    #[test]
    fn ground_model_maps_gn0_to_simple_finite_ground() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gn(GnCard {
            ground_type: 0,
            eps_r: None,
            sigma: None,
            radials: 0,
            screen: None,
            medium2: None,
        }));
        assert_eq!(
            ground_model_from_deck(&deck),
            GroundModel::SimpleFiniteGround {
                eps_r: 13.0,
                sigma: 0.005,
            }
        );
    }

    #[test]
    fn ground_model_gn0_uses_explicit_medium_params() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gn(GnCard {
            ground_type: 0,
            eps_r: Some(5.0),
            sigma: Some(0.001),
            radials: 0,
            screen: None,
            medium2: None,
        }));
        assert_eq!(
            ground_model_from_deck(&deck),
            GroundModel::SimpleFiniteGround {
                eps_r: 5.0,
                sigma: 0.001,
            }
        );
    }

    #[test]
    fn ground_model_maps_gn2_to_simple_finite_ground() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gn(GnCard {
            ground_type: 2,
            eps_r: None,
            sigma: None,
            radials: 0,
            screen: None,
            medium2: None,
        }));
        assert_eq!(
            ground_model_from_deck(&deck),
            GroundModel::SimpleFiniteGround {
                eps_r: 13.0,
                sigma: 0.005,
            }
        );
    }

    #[test]
    fn ground_model_gn_negative1_returns_free_space() {
        // GN -1 is the NEC "null ground" card — it cancels a previous GN
        // statement and should produce FreeSpace with no warning.
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gn(GnCard {
            ground_type: -1,
            eps_r: None,
            sigma: None,
            radials: 0,
            screen: None,
            medium2: None,
        }));
        assert_eq!(ground_model_from_deck(&deck), GroundModel::FreeSpace);
    }

    #[test]
    fn ground_model_gn2_uses_explicit_medium_params() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gn(GnCard {
            ground_type: 2,
            eps_r: Some(13.0),
            sigma: Some(0.005),
            radials: 0,
            screen: None,
            medium2: None,
        }));
        assert_eq!(
            ground_model_from_deck(&deck),
            GroundModel::SimpleFiniteGround {
                eps_r: 13.0,
                sigma: 0.005,
            }
        );
    }

    // -------------------------------------------------------------------------
    // GM / GR tests
    // -------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn make_gm(
        tag_increment: u32,
        repeat_count: u32,
        start_tag: u32,
        rx: f64,
        ry: f64,
        rz: f64,
        tx: f64,
        ty: f64,
        tz: f64,
    ) -> GmCard {
        GmCard {
            tag_increment,
            repeat_count,
            start_tag,
            rot_x_deg: rx,
            rot_y_deg: ry,
            rot_z_deg: rz,
            translate_x: tx,
            translate_y: ty,
            translate_z: tz,
        }
    }

    /// GM with NRPT=0 translates segments in place (ITGI=0 here, so no retag).
    #[test]
    fn gm_inplace_translate() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 1,
            segments: 1,
            start: [0.0, 0.0, 0.0],
            end: [1.0, 0.0, 0.0],
            radius: 0.001,
        }));
        // Translate +2 m along z
        deck.cards
            .push(Card::Gm(make_gm(0, 0, 0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0)));
        // The deck's expansion; the free-end refinement is tested separately.
        let segs = build_deck_geometry(&deck).unwrap();
        assert_eq!(segs.len(), 1);
        assert!((segs[0].start[2] - 2.0).abs() < 1e-12);
        assert!((segs[0].end[2] - 2.0).abs() < 1e-12);
    }

    // -------------------------------------------------------------------------
    // FND-125 — geometry must refuse before it allocates
    // -------------------------------------------------------------------------

    fn one_segment_wire(tag: u32) -> GwCard {
        GwCard {
            tag,
            segments: 1,
            start: [0.0, 0.0, 0.0],
            end: [1.0, 0.0, 0.0],
            radius: 0.001,
        }
    }

    /// The largest hole, and the one needing no GM or GR at all: a single GW
    /// card with a u32 segment count is a ~512 GB allocation from a one-line
    /// deck. Measured before the fix under `ulimit -v 2000000`: SIGABRT, exit
    /// 134, "memory allocation of 2147483648 bytes failed" — still growing when
    /// it hit the ceiling.
    #[test]
    fn a_single_gw_card_cannot_ask_for_more_segments_than_the_cap() {
        let mut deck = NecDeck::new();
        // 100 000, not 4e9: over the cap by 10x, but only ~13 MB if the guard is
        // removed. A cap test whose sabotage run is itself an unbounded
        // allocation cannot be sabotage-verified safely — the u32-overflow half
        // of this guard is proven below against `check_segment_budget` directly,
        // where nothing is allocated at all.
        deck.cards.push(Card::Gw(GwCard {
            segments: 100_000,
            ..one_segment_wire(1)
        }));
        let err = build_geometry(&deck).expect_err("100k segments must be refused");
        assert!(
            matches!(err, GeometryError::SegmentBudgetExceeded { card: "GW", .. }),
            "{err:?}"
        );
    }

    /// The GR form: the count multiplies the whole structure, so the projection
    /// must be computed in u64 — `originals * count` overflows u32 for exactly
    /// the input being guarded against.
    #[test]
    fn a_gr_card_cannot_replicate_past_the_cap() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(one_segment_wire(1)));
        deck.cards.push(Card::Gr(GrCard {
            tag_increment: 1,
            occurrences: 100_001,
        }));
        let err = build_geometry(&deck).expect_err("100k copies must be refused");
        assert!(
            matches!(err, GeometryError::SegmentBudgetExceeded { card: "GR", .. }),
            "{err:?}"
        );
    }

    /// The reason the budget is a RUNNING total rather than a per-card limit.
    /// Each GM copy card doubles the structure, and every one of these cards is
    /// individually innocent — a per-card check passes all of them.
    #[test]
    fn gm_copy_cards_cannot_compose_their_way_past_the_cap() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(one_segment_wire(1)));
        // 2^15 = 32 768 segments if nothing is watching the total: past the cap,
        // but ~4 MB rather than a memory bomb when the guard is sabotaged away.
        for i in 0..15 {
            deck.cards
                .push(Card::Gm(make_gm(i + 1, 1, 0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0)));
        }
        let err = build_geometry(&deck).expect_err("15 doublings must be refused");
        assert!(
            matches!(err, GeometryError::SegmentBudgetExceeded { card: "GM", .. }),
            "{err:?}"
        );
    }

    /// The projection arithmetic must not wrap. `originals * count` and
    /// `have + adding` both overflow u32 for exactly the inputs this guard
    /// exists to catch, so a projection computed in the deck's own type would
    /// wrap into a small number and pass. Asserted directly against the helper,
    /// because reaching this through `build_geometry` would mean actually
    /// allocating the thing being refused.
    #[test]
    fn the_budget_projection_does_not_wrap_at_u32() {
        // 4e9 + 4e9 wraps to ~3.7e9 in u32 — still over the cap, so use the case
        // that wraps to a PASSING value: 2^32 exactly.
        let err = check_segment_budget(0, u64::from(u32::MAX) + 1, "GW")
            .expect_err("2^32 segments must be refused, not wrapped to 0");
        assert!(
            matches!(
                err,
                GeometryError::SegmentBudgetExceeded {
                    card: "GW",
                    projected: 4_294_967_296
                }
            ),
            "{err:?}"
        );
        // And a GR-shaped product that overflows u32: 100 000 * 100 000 = 1e10.
        let err = check_segment_budget(100_000, 100_000u64 * 100_000u64, "GR")
            .expect_err("1e10 segments must be refused");
        assert!(
            matches!(
                err,
                GeometryError::SegmentBudgetExceeded {
                    card: "GR",
                    projected: 10_000_100_000
                }
            ),
            "{err:?}"
        );
    }

    /// Negative control, and the reason the cap sits where it does: the largest
    /// deck in `corpus/` is 255 segments (`yagi-5elm-51seg.nec`). A cap that
    /// refused real decks would pass all three tests above.
    #[test]
    fn the_largest_corpus_deck_is_far_inside_the_cap() {
        let mut deck = NecDeck::new();
        // Five parallel elements 0.2 m apart, as a Yagi's are: five coincident
        // wires would meet at both ends, a degenerate deck no Yagi is (and one the
        // Hallén geometry now refuses as a junction, FND-251).
        for tag in 1..=5u32 {
            let y = 0.2 * f64::from(tag - 1);
            deck.cards.push(Card::Gw(GwCard {
                segments: 51,
                start: [0.0, y, 0.0],
                end: [1.0, y, 0.0],
                ..one_segment_wire(tag)
            }));
        }
        // The cap counts the deck's own segments; the solved mesh adds the free
        // ends' thirds (FND-227), four a wire.
        let own = build_deck_geometry(&deck).expect("its own segments").len();
        assert_eq!(own, 255);
        let segs = build_geometry(&deck).expect("a 5-element yagi is an ordinary deck");
        assert_eq!(segs.len(), 255 + 5 * 4);
        assert!(
            own * 39 < MAX_SEGMENTS,
            "the cap must clear the largest real fixture by a wide margin, \
             or it is a limit on antennas rather than on allocations"
        );
    }

    // -------------------------------------------------------------------------
    // FND-113 — tag arithmetic must not leave the u32 tag space
    // -------------------------------------------------------------------------

    /// A GM tag increment that overflows u32 is refused, not panicked on.
    ///
    /// Unchecked this was `attempt to add with overflow` in debug and a wrapped
    /// tag in release. In `fnec worker --stdio` the panic took the process down
    /// with no result line at all, which a controller cannot distinguish from a
    /// dead worker — so the deck-driven failure looked like an infrastructure
    /// one.
    #[test]
    fn gm_tag_increment_overflow_is_refused_not_panicked() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 7,
            segments: 1,
            start: [0.0, 0.0, 0.0],
            end: [1.0, 0.0, 0.0],
            radius: 0.001,
        }));
        deck.cards.push(Card::Gm(make_gm(
            u32::MAX,
            0,
            0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
        )));
        let err = build_geometry(&deck).expect_err("tag 7 + increment u32::MAX overflows");
        assert!(
            matches!(err, GeometryError::TagOverflow { card: "GM", .. }),
            "{err:?}"
        );
    }

    /// The GR overflow is in the MULTIPLY, one copy before the add, so a test
    /// that only exercises the addition would miss it.
    #[test]
    fn gr_tag_increment_multiply_overflow_is_refused_not_panicked() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 1,
            segments: 1,
            start: [0.0, 0.0, 0.0],
            end: [1.0, 0.0, 0.0],
            radius: 0.001,
        }));
        // increment * copy_idx overflows on the second copy: 3e9 * 2 > u32::MAX.
        deck.cards.push(Card::Gr(GrCard {
            tag_increment: 3_000_000_000,
            occurrences: 3,
        }));
        let err = build_geometry(&deck).expect_err("3e9 * 2 overflows u32");
        assert!(
            matches!(err, GeometryError::TagOverflow { card: "GR", .. }),
            "{err:?}"
        );
    }

    /// FND-340: a count on an empty structure copies nothing, and the helper that
    /// bounds a copy says so directly: an empty source is 0 copies whatever the
    /// count, a non-empty one is the count inside the budget, and past it an error.
    #[test]
    fn bounded_copy_count_is_zero_for_an_empty_source() {
        assert_eq!(bounded_copy_count(0, 0, u32::MAX, "GM").unwrap(), 0);
        assert_eq!(bounded_copy_count(0, 7, i32::MAX as u32, "GR").unwrap(), 0);
        assert_eq!(bounded_copy_count(3, 0, 2, "GM").unwrap(), 2);
        let err = bounded_copy_count(1, 0, 10_001, "GM").expect_err("past the budget");
        assert!(
            matches!(err, GeometryError::SegmentBudgetExceeded { card: "GM", .. }),
            "{err:?}"
        );
    }

    /// FND-340: `GM`/`GR` before any wire make no pass of their copy loop, so the
    /// card costs nothing, and neither writes `next_wire`. Before, `GM 0
    /// 2147483647` spun 4.9 s and `GR 0 2147483647` 32.5 s, empty passes both. The
    /// pass counter is the gate, not the clock: if either function stops asking the
    /// helper, this fails (after the spin) on the count.
    #[test]
    fn a_copy_card_on_an_empty_structure_makes_no_pass() {
        let mut segs: Vec<Segment> = Vec::new();
        let mut next_wire = 0;
        COPY_PASSES.with(|c| c.set(0));
        apply_gm(
            &make_gm(0, i32::MAX as u32, 0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0),
            &mut segs,
            &mut next_wire,
        )
        .expect("GM on nothing is a no-op");
        assert_eq!(COPY_PASSES.with(std::cell::Cell::get), 0, "GM passes");
        apply_gr(
            &GrCard {
                tag_increment: 0,
                occurrences: i32::MAX as u32,
            },
            &mut segs,
            &mut next_wire,
        )
        .expect("GR on nothing is a no-op");
        assert_eq!(COPY_PASSES.with(std::cell::Cell::get), 0, "GR passes");
        assert!((segs.is_empty(), next_wire) == (true, 0));
        // A named start tag that does not exist is still refused.
        let err = apply_gm(
            &make_gm(0, 3, 5, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0),
            &mut segs,
            &mut next_wire,
        )
        .expect_err("ITS names no wire");
        assert!(
            matches!(
                err,
                GeometryError::StartTagNotFound {
                    tag: 5,
                    empty: true
                }
            ),
            "{err:?}"
        );
    }

    /// FND-340, the deterministic one: `GR 5 2147483647` before the wire refused
    /// with a tag overflow about a structure that has no tags, after 6 s; nec2c
    /// repeats nothing and solves the wire (79.004 + j41.448 at 21 segments, 5 m,
    /// 29.9 MHz, measured 2026-12-05). A wall clock is not the test; the refusal is.
    #[test]
    fn a_gr_before_the_wire_does_not_refuse_the_wire() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gr(GrCard {
            tag_increment: 5,
            occurrences: i32::MAX as u32,
        }));
        deck.cards.push(Card::Gw(GwCard {
            segments: 21,
            start: [0.0, 0.0, -2.5],
            end: [0.0, 0.0, 2.5],
            ..one_segment_wire(1)
        }));
        let segs = build_geometry(&deck).expect("the wire is built");
        // The wire alone, whatever the free-end refinement makes of 21 segments.
        let mut alone = NecDeck::new();
        alone.cards.push(deck.cards[1].clone());
        assert_eq!(segs.len(), build_geometry(&alone).unwrap().len());
        assert!(segs.iter().all(|s| s.tag == 1));
    }

    /// The controls of FND-340: a real GR still tags 1, 6, 11; a real tag overflow
    /// on an off-axis wire (so the overlap check is not what refuses it) still
    /// refuses; a huge count on a wire still fails the budget.
    #[test]
    fn the_copy_cards_keep_their_refusals_on_a_real_structure() {
        let wire = |deck: &mut NecDeck| {
            deck.cards.push(Card::Gw(GwCard {
                start: [1.0, 0.0, 0.0],
                end: [2.0, 0.0, 0.0],
                ..one_segment_wire(1)
            }));
        };
        let mut deck = NecDeck::new();
        wire(&mut deck);
        deck.cards.push(Card::Gr(GrCard {
            tag_increment: 5,
            occurrences: 3,
        }));
        let tags: Vec<u32> = build_geometry(&deck)
            .unwrap()
            .iter()
            .filter(|s| s.is_deck_segment())
            .map(|s| s.tag)
            .collect();
        assert_eq!(tags, [1, 6, 11]);

        let mut deck = NecDeck::new();
        wire(&mut deck);
        deck.cards.push(Card::Gr(GrCard {
            tag_increment: 2_000_000_000,
            occurrences: 4,
        }));
        let err = build_geometry(&deck).expect_err("2e9 * 3 overflows u32");
        assert!(
            matches!(err, GeometryError::TagOverflow { card: "GR", .. }),
            "{err:?}"
        );

        let mut deck = NecDeck::new();
        wire(&mut deck);
        deck.cards.push(Card::Gm(make_gm(
            0,
            i32::MAX as u32,
            0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
        )));
        let err = build_geometry(&deck).expect_err("past the budget");
        assert!(
            matches!(err, GeometryError::SegmentBudgetExceeded { card: "GM", .. }),
            "{err:?}"
        );
    }

    /// A GR copy of a tag-0 segment keeps tag 0, as nec2c's rotation branch keeps
    /// it and as GM always did; GR alone retagged it, before `copy_tag` made the
    /// three copying cards share one rule. A tagged wire's copy is still retagged.
    #[test]
    fn a_gr_copy_of_tag_zero_keeps_tag_zero() {
        let mut deck = NecDeck::new();
        for (tag, x) in [(0, 1.0), (7, 3.0)] {
            deck.cards.push(Card::Gw(GwCard {
                tag,
                segments: 1,
                start: [x, 0.0, -1.0],
                end: [x, 0.0, 1.0],
                radius: 0.001,
            }));
        }
        deck.cards.push(Card::Gr(GrCard {
            tag_increment: 5,
            occurrences: 2,
        }));
        let segs = build_geometry(&deck).expect("builds");
        let tags: Vec<u32> = segs
            .iter()
            .filter(|s| s.is_deck_segment())
            .map(|s| s.tag)
            .collect();
        assert_eq!(tags, vec![0, 7, 0, 12], "{tags:?}");
    }

    /// Negative control: the ordinary GR replication a real deck uses still
    /// works. Without this, a fix that refused every GR card would pass the two
    /// tests above.
    #[test]
    fn ordinary_gr_replication_is_unaffected() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 1,
            segments: 1,
            start: [0.0, 0.0, 0.0],
            end: [1.0, 0.0, 0.0],
            radius: 0.001,
        }));
        deck.cards.push(Card::Gr(GrCard {
            tag_increment: 1,
            occurrences: 4,
        }));
        // The deck's expansion; the free-end refinement is tested separately.
        let segs = build_deck_geometry(&deck).expect("a 4-fold turnstile is an ordinary deck");
        assert_eq!(segs.len(), 4);
        assert_eq!(
            segs.iter().map(|s| s.tag).collect::<Vec<_>>(),
            vec![1, 2, 3, 4]
        );
    }

    /// GM with NRPT>=1 creates a copy, tagged `tag + ITGI`.
    ///
    /// It is NRPT and not ITGI that decides copy-versus-in-place: this card was
    /// `make_gm(1, 0, ..)` until FND-119, which NEC-2 reads as an in-place move
    /// that retags, not a copy.
    #[test]
    fn gm_copy_increments_tag() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 1,
            segments: 1,
            start: [0.0, 0.0, 0.0],
            end: [1.0, 0.0, 0.0],
            radius: 0.001,
        }));
        // Copy with tag_increment=1, translate +1 m along y
        deck.cards
            .push(Card::Gm(make_gm(1, 1, 0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0)));
        // The deck's expansion; the free-end refinement is tested separately.
        let segs = build_deck_geometry(&deck).unwrap();
        assert_eq!(segs.len(), 2);
        // Original (tag=1) unchanged
        assert_eq!(segs[0].tag, 1);
        assert!((segs[0].start[1]).abs() < 1e-12);
        // Copy (tag=2) translated
        assert_eq!(segs[1].tag, 2);
        assert!((segs[1].start[1] - 1.0).abs() < 1e-12);
    }

    /// GR with count=3 and 90-degree steps produces 4 wires (original + 3 copies).
    #[test]
    fn gr_repeat_produces_correct_count() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 1,
            segments: 1,
            start: [1.0, 0.0, 0.0],
            end: [2.0, 0.0, 0.0],
            radius: 0.001,
        }));
        deck.cards.push(Card::Gr(GrCard {
            tag_increment: 1,
            occurrences: 4,
        }));
        // The deck's expansion; the free-end refinement is tested separately.
        let segs = build_deck_geometry(&deck).unwrap();
        // 1 original + 3 copies = 4 segments (each wire has 1 segment)
        assert_eq!(segs.len(), 4);
        assert_eq!(segs[0].tag, 1);
        assert_eq!(segs[1].tag, 2);
        assert_eq!(segs[2].tag, 3);
        assert_eq!(segs[3].tag, 4);
    }

    /// GR 1 4 (four occurrences, 90° apart) moves (1,0,0) to (0,1,0) first.
    #[test]
    fn gr_rotation_is_correct() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 1,
            segments: 1,
            start: [1.0, 0.0, 0.0],
            end: [2.0, 0.0, 0.0],
            radius: 0.001,
        }));
        deck.cards.push(Card::Gr(GrCard {
            tag_increment: 1,
            occurrences: 4,
        }));
        // The deck's expansion; the free-end refinement is tested separately.
        let segs = build_deck_geometry(&deck).unwrap();
        assert_eq!(segs.len(), 4, "GR 1 4: four occurrences in all");
        // The first copy is a quarter turn on: y=1..2, x≈0
        assert!((segs[1].start[0]).abs() < 1e-12, "x should be ~0");
        assert!((segs[1].start[1] - 1.0).abs() < 1e-12, "y should be ~1");
        assert!((segs[1].end[0]).abs() < 1e-12);
        assert!((segs[1].end[1] - 2.0).abs() < 1e-12);
    }

    /// global_index values are contiguous 0..N-1 after GR expansion.
    #[test]
    fn gr_global_indices_are_contiguous() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 1,
            segments: 3,
            start: [1.0, 0.0, 0.0],
            end: [2.0, 0.0, 0.0],
            radius: 0.001,
        }));
        deck.cards.push(Card::Gr(GrCard {
            tag_increment: 1,
            occurrences: 3,
        }));
        // The deck's expansion; the free-end refinement is tested separately.
        let segs = build_deck_geometry(&deck).unwrap();
        assert_eq!(segs.len(), 9); // 3 wires × 3 segments
        for (i, s) in segs.iter().enumerate() {
            assert_eq!(s.global_index, i);
        }
    }

    // -----------------------------------------------------------------------
    // Free-end refinement (FND-227)
    // -----------------------------------------------------------------------

    fn parsed(text: &str) -> NecDeck {
        nec_parser::parse(text).expect("parses").deck
    }

    /// GA / GH segment tables against nec2c 1.3.1's printed SEGMENTATION DATA
    /// (centre x, y, z and length, to its 1e-4 print), captured 2026-10-14. The
    /// arc's angle convention, the helix's defaults, taper, cone and handedness all
    /// show here — nec2c's impedance cannot see handedness (a circular helix reads
    /// the same for HL = ±0.5), so this table is the handedness test.
    #[test]
    fn ga_and_gh_segments_match_nec2cs_segmentation_table() {
        let cases: [(&str, &[[f64; 4]]); 7] = [
            (
                "GA 1 6 0.5 0 180 .001",
                &[
                    [0.4665, 0.0, 0.1250, 0.2588],
                    [0.3415, 0.0, 0.3415, 0.2588],
                    [0.1250, 0.0, 0.4665, 0.2588],
                    [-0.1250, 0.0, 0.4665, 0.2588],
                    [-0.3415, 0.0, 0.3415, 0.2588],
                    [-0.4665, 0.0, 0.1250, 0.2588],
                ],
            ),
            (
                "GA 1 8 0.5 0 360 .001",
                &[
                    [0.4268, 0.0, 0.1768, 0.3827],
                    [0.1768, 0.0, 0.4268, 0.3827],
                    [-0.1768, 0.0, 0.4268, 0.3827],
                    [-0.4268, 0.0, 0.1768, 0.3827],
                    [-0.4268, 0.0, -0.1768, 0.3827],
                    [-0.1768, 0.0, -0.4268, 0.3827],
                    [0.1768, 0.0, -0.4268, 0.3827],
                    [0.4268, 0.0, -0.1768, 0.3827],
                ],
            ),
            (
                "GA 1 4 0.5 90 -30 .001",
                &[
                    [0.1250, 0.0, 0.4665, 0.2588],
                    [0.3415, 0.0, 0.3415, 0.2588],
                    [0.4665, 0.0, 0.1250, 0.2588],
                    [0.4665, 0.0, -0.1250, 0.2588],
                ],
            ),
            (
                "GH 1 8 0.2 0.4 0.1 0.1 0.1 0.1 .0005",
                &[
                    [0.0500, 0.0500, 0.0250, 0.1500],
                    [-0.0500, 0.0500, 0.0750, 0.1500],
                    [-0.0500, -0.0500, 0.1250, 0.1500],
                    [0.0500, -0.0500, 0.1750, 0.1500],
                    [0.0500, 0.0500, 0.2250, 0.1500],
                    [-0.0500, 0.0500, 0.2750, 0.1500],
                    [-0.0500, -0.0500, 0.3250, 0.1500],
                    [0.0500, -0.0500, 0.3750, 0.1500],
                ],
            ),
            (
                "GH 1 8 0.2 0.4 0.1 0.1 0.05 0.05 .0005",
                &[
                    [0.0500, 0.0469, 0.0250, 0.1459],
                    [-0.0438, 0.0469, 0.0750, 0.1376],
                    [-0.0437, -0.0406, 0.1250, 0.1295],
                    [0.0375, -0.0406, 0.1750, 0.1214],
                    [0.0375, 0.0344, 0.2250, 0.1134],
                    [-0.0313, 0.0344, 0.2750, 0.1055],
                    [-0.0312, -0.0281, 0.3250, 0.0978],
                    [0.0250, -0.0281, 0.3750, 0.0904],
                ],
            ),
            (
                "GH 1 8 0.2 -0.4 0.1 0.15 0.1 0.15 .0005",
                &[
                    [0.0750, 0.0500, 0.0250, 0.1871],
                    [0.0750, -0.0500, 0.0750, 0.1871],
                    [-0.0750, -0.0500, 0.1250, 0.1871],
                    [-0.0750, 0.0500, 0.1750, 0.1871],
                    [0.0750, 0.0500, 0.2250, 0.1871],
                    [0.0750, -0.0500, 0.2750, 0.1871],
                    [-0.0750, -0.0500, 0.3250, 0.1871],
                    [-0.0750, 0.0500, 0.3750, 0.1871],
                ],
            ),
            (
                "GH 1 8 0.2 0.4 0 0 0.1 0.1 .0005",
                &[
                    [0.0, 0.0063, 0.0250, 0.0515],
                    [-0.0125, 0.0062, 0.0750, 0.0573],
                    [-0.0125, -0.0188, 0.1250, 0.0673],
                    [0.0250, -0.0187, 0.1750, 0.0800],
                    [0.0250, 0.0313, 0.2250, 0.0944],
                    [-0.0375, 0.0312, 0.2750, 0.1097],
                    [-0.0375, -0.0438, 0.3250, 0.1256],
                    [0.0500, -0.0437, 0.3750, 0.1420],
                ],
            ),
        ];
        // B1 = 0 in a uniform helix reads as A1 (nec2c's default): the same table
        // as B1 = A1, which nec2c prints for it too.
        let defaulted = ("GH 1 8 0.2 0.4 0.1 0 0.1 0 .0005", cases[3].1);
        for (card, table) in cases.into_iter().chain([defaulted]) {
            let segs =
                build_deck_geometry(&parsed(&format!("{card}\nGE 0\nEN\n"))).expect("builds");
            assert_eq!(segs.len(), table.len(), "{card}");
            for (i, (s, row)) in segs.iter().zip(table).enumerate() {
                let got = [s.midpoint[0], s.midpoint[1], s.midpoint[2], s.length];
                for k in 0..4 {
                    assert!(
                        (got[k] - row[k]).abs() <= 5.1e-5,
                        "{card} segment {}: {got:?} vs nec2c {row:?}",
                        i + 1
                    );
                }
                // Each segment starts where the last ended, exactly (shared ends).
                if i > 0 {
                    assert_eq!(s.start, segs[i - 1].end, "{card} segment {}", i + 1);
                }
            }
        }
    }

    /// A `GC` taper as nec2c builds it: its segmentation table for a slanted
    /// wire tapered by length (RDEL 1.2) and radius (0.1 → 0.3, large so its
    /// 4-decimal radius column resolves the steps), nec2c 1.3.1, 2026-10-15. Ends
    /// shared, the last at P2 exactly.
    #[test]
    fn a_gc_taper_matches_nec2cs_segmentation_table() {
        let nec2c: [[f64; 5]; 5] = [
            [0.1202, -0.1664, -0.8320, 0.3450, 0.1000],
            [0.1645, -0.0925, -0.4625, 0.4140, 0.1316],
            [0.2177, -0.0038, -0.0190, 0.4968, 0.1732],
            [0.2816, 0.1026, 0.5131, 0.5961, 0.2280],
            [0.3582, 0.2303, 1.1517, 0.7153, 0.3000],
        ];
        let deck = "GW 3 5 0.1 -0.2 -1 0.4 0.3 1.5 0\nGC 0 0 1.2 .1 .3\nGE 0\nEN\n";
        let segs = build_deck_geometry(&parsed(deck)).expect("builds");
        assert_eq!(segs.len(), 5);
        for (i, (s, row)) in segs.iter().zip(&nec2c).enumerate() {
            let got = [
                s.midpoint[0],
                s.midpoint[1],
                s.midpoint[2],
                s.length,
                s.radius,
            ];
            for k in 0..5 {
                assert!(
                    (got[k] - row[k]).abs() <= 5.1e-5,
                    "segment {}: {got:?} vs nec2c {row:?}",
                    i + 1
                );
            }
            assert_eq!(s.tag, 3);
            if i > 0 {
                assert_eq!(s.start, segs[i - 1].end, "segment {}", i + 1);
            }
        }
        assert_eq!(segs[4].end, [0.4, 0.3, 1.5]);
        // RDEL 1 with equal radii is the plain GW, to round-off.
        let tapered = build_deck_geometry(&parsed(
            "GW 1 7 0 0 -1 0.3 0 1 0\nGC 0 0 1 .002 .002\nGE 0\nEN\n",
        ))
        .expect("builds");
        let plain =
            build_deck_geometry(&parsed("GW 1 7 0 0 -1 0.3 0 1 .002\nGE 0\nEN\n")).expect("builds");
        for (t, p) in tapered.iter().zip(&plain) {
            for k in 0..3 {
                assert!(
                    (t.midpoint[k] - p.midpoint[k]).abs() < 1e-15,
                    "{t:?} vs {p:?}"
                );
            }
            assert_eq!(t.radius, p.radius);
        }
    }

    /// The pairing is the builder's rule as well as the parser's: a deck built
    /// in code with a radius-0 GW and no GC, or a GC and no GW, is refused, not
    /// built with the wire vanished or the taper given to another card.
    #[test]
    fn the_builder_refuses_a_broken_taper_pairing() {
        let mut deck = parsed("GW 1 5 0 0 -1 0 0 1 .001\nGE 0\nEN\n");
        let Card::Gw(gw) = &mut deck.cards[0] else {
            unreachable!()
        };
        gw.radius = 0.0;
        assert!(matches!(
            build_deck_geometry(&deck),
            Err(GeometryError::TaperPairing(
                nec_model::card::TaperPairingError::WireWithoutTaper { index: 0, tag: 1 }
            ))
        ));
        let mut deck = parsed("GW 1 5 0 0 -1 0 0 1 .001\nGE 0\nEN\n");
        deck.cards.insert(
            1,
            Card::Gc(nec_model::card::GcCard {
                length_ratio: 1.0,
                radius_start: 0.001,
                radius_end: 0.002,
            }),
        );
        assert!(matches!(
            build_geometry(&deck),
            Err(GeometryError::TaperPairing(
                nec_model::card::TaperPairingError::TaperWithoutWire { index: 1 }
            ))
        ));
    }

    /// A taper may not make a segment shorter than two radii (the thin-wire
    /// limit: nec2c and fnec read RDEL 0.6 19 Ω apart in X, fed far from its end) or
    /// three junction tolerances — judged on the final structure, so a taper
    /// drawn small and scaled up by GS builds. Each refusal beside one that builds.
    #[test]
    fn a_taper_too_short_for_the_kernel_or_the_junction_tolerance_is_refused() {
        let build = |cards: &str| build_deck_geometry(&parsed(&format!("{cards}\nGE 0\nEN\n")));
        // Refused by the bound whose words are `says`.
        let short = |r: Result<Vec<Segment>, GeometryError>, says: &str| match r {
            Err(e @ GeometryError::TaperTooShort { .. }) => e.to_string().contains(says),
            _ => false,
        };
        // Δ/a alone: RDEL 0.6 on 21 segments of a 5 m wire ends at 73 µm, over the
        // absolute bound and 0.07 radii; 0.8 ends at 12 mm.
        assert!(short(
            build("GW 1 21 0 0 -2.5 0 0 2.5 0\nGC 0 0 0.6 .001 .001"),
            "2 radii"
        ));
        assert!(build("GW 1 21 0 0 -2.5 0 0 2.5 0\nGC 0 0 0.8 .001 .001").is_ok());
        // Absolute: 2.5 µm segments of a 1 µm wire pass Δ/a but not 3 µm.
        assert!(short(
            build("GW 1 3 0 0 0 0 0 7.5e-6 0\nGC 0 0 1 1e-6 1e-6"),
            "three junction tolerances"
        ));
        assert!(build("GW 1 3 0 0 0 0 0 1.2e-5 0\nGC 0 0 1 1e-6 1e-6").is_ok());
        assert!(build("GW 1 3 0 0 0 0 0 7.5e-6 0\nGC 0 0 1 1e-6 1e-6\nGS 0 0 1000").is_ok());
    }

    /// A GA or GH is the wires its segments written as `GW` cards are, in the Hallén mesh
    /// and after a copy (FND-587): the section graph takes each wire as straight. The
    /// deck's own segments keep the card's one wire.
    #[test]
    fn an_arc_and_a_helix_are_one_wire_a_piece_for_hallen() {
        for (card, n) in [
            ("GA 1 10 0.5 0 180 .001", 10),
            ("GA 1 10 0.5 0 360 .001", 10),
            ("GH 1 8 0.2 0.4 0.1 0.1 0.1 0.1 .0005", 8),
        ] {
            for (copy, times) in [("", 1), ("GM 1 1 0 0 0 0 3 0 0\n", 2)] {
                let deck = parsed(&format!("{card}\n{copy}GE 0\nEN\n"));
                let wires = |segs: &[Segment]| {
                    let mut w: Vec<u32> = segs.iter().map(|s| s.wire).collect();
                    w.dedup();
                    w.len()
                };
                assert_eq!(wires(&build_geometry(&deck).unwrap()), times * n, "{card}");
                assert_eq!(wires(&build_deck_geometry(&deck).unwrap()), times, "{card}");
            }
        }
    }

    /// Exactly the two tips of a dipole are free; inside the wire nothing is.
    #[test]
    fn a_dipole_has_two_free_end_segments() {
        let segs = build_deck_geometry(&parsed(
            "CE\nGW 1 11 0 0 -2.5 0 0 2.5 .001\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 30 0\nEN\n",
        ))
        .unwrap();
        let free = free_end_segments(&segs, false);
        let marked: Vec<usize> = (0..segs.len()).filter(|&i| free[i]).collect();
        assert_eq!(marked, vec![0, 10]);
    }

    /// At a T the tips are free and the segments at the node are not; an end on
    /// the ground plane is joined to its image, so it is not free over a ground
    /// and is in free space.
    #[test]
    fn junctions_and_grounded_ends_are_not_free() {
        let tee = build_deck_geometry(&parsed(
            "CE\nGW 1 5 0 0 1 0 0 3 .001\nGW 2 5 0 0 3 2 0 3 .001\nGW 3 5 0 0 3 -2 0 3 .001\n\
             GE 0\nEX 0 1 2 0 1 0\nFR 0 1 0 0 30 0\nEN\n",
        ))
        .unwrap();
        let free = free_end_segments(&tee, false);
        let marked: Vec<usize> = (0..tee.len()).filter(|&i| free[i]).collect();
        // The stem's foot, and each arm's tip; nothing at the node.
        assert_eq!(marked, vec![0, 9, 14]);

        let mono = build_deck_geometry(&parsed(
            "CE\nGW 1 5 0 0 0 0 0 2.5 .001\nGE 1\nGN 1\nEX 0 1 1 0 1 0\nFR 0 1 0 0 30 0\nEN\n",
        ))
        .unwrap();
        assert_eq!(
            free_end_segments(&mono, true),
            [false, false, false, false, true]
        );
        assert_eq!(
            free_end_segments(&mono, false),
            [true, false, false, false, true]
        );
    }

    /// FND-294: `at_free_end` answers "is this deck segment at a free end" alike on
    /// the refined Hallén geometry (its centre third) and on the deck's own; a
    /// base on PEC or finite ground is joined (`ground_joins_wire_ends`).
    #[test]
    fn at_free_end_is_one_answer_on_both_geometries() {
        let wire =
            parsed("CE\nGW 1 5 0 0 0 0 0 2.5 .001\nGE 0\nEX 0 1 1 0 1 0\nFR 0 1 0 0 30 0\nEN\n");
        assert!(!ground_joins_wire_ends(&wire));
        for segs in [
            build_geometry(&wire).unwrap(),
            build_deck_geometry(&wire).unwrap(),
        ] {
            let at = at_free_end(&segs, false);
            let deck: Vec<bool> = (1..=5)
                .map(|n| at[crate::find_deck_segment(&segs, 1, n).unwrap()])
                .collect();
            assert_eq!(
                deck,
                [true, false, false, false, true],
                "{} segments",
                segs.len()
            );
        }
        for gn in ["GN 1", "GN 0 0 0 0 13 .005", "GN 2 0 0 0 13 .005"] {
            let mono = parsed(&format!(
                "CE\nGW 1 5 0 0 0 0 0 2.5 .001\nGE 1\n{gn}\nEX 0 1 1 0 1 0\nFR 0 1 0 0 30 0\nEN\n"
            ));
            assert!(ground_joins_wire_ends(&mono), "{gn}");
            let segs = build_geometry(&mono).unwrap();
            let at = at_free_end(&segs, ground_joins_wire_ends(&mono));
            let base = crate::find_deck_segment(&segs, 1, 1).unwrap();
            let tip = crate::find_deck_segment(&segs, 1, 5).unwrap();
            assert!(!at[base] && at[tip], "{gn}");
        }
    }

    /// The centre of a segment split away from every free end is at none: a source on
    /// the one-piece feed wire of an inverted V is not an end feed. The V's tips are, on
    /// both geometries.
    #[test]
    fn a_split_segment_between_two_bends_is_at_no_free_end() {
        let own = build_deck_geometry(&parsed(
            "CE\nGW 1 3 -4 0 7 -.1 0 10 .001\nGW 2 1 -.1 0 10 .1 0 10 .001\n\
             GW 3 3 .1 0 10 4 0 7 .001\nGE 0\nEX 0 2 1 0 1 0\nFR 0 1 0 0 14 0\nEN\n",
        ))
        .unwrap();
        let mut split = free_end_segments(&own, false);
        assert_eq!(split, [true, false, false, false, false, false, true]);
        split[3] = true;
        let segs = number(refine(
            own.clone(),
            &cut_points(&own, &split, &vec![false; own.len()]).unwrap(),
        ));
        let at = at_free_end(&segs, false);
        let of = |tag, n| at[crate::find_deck_segment(&segs, tag, n).unwrap()];
        assert!(!of(2, 1), "the feed wire's centre");
        assert!(of(1, 1) && of(3, 3), "the tips' centres");
        assert_eq!(
            at.iter().filter(|&&a| a).count(),
            4,
            "each tip's flank and centre"
        );
    }

    /// A touch in the middle of a segment is no junction, as in NEC: that end
    /// stays free.
    #[test]
    fn an_end_touching_a_segment_middle_is_free() {
        let segs = build_deck_geometry(&parsed(
            "CE\nGW 1 3 -1 0 0 1 0 0 .001\nGW 2 4 0 0 0 0 0 2 .001\nGE 0\n\
             EX 0 1 2 0 1 0\nFR 0 1 0 0 30 0\nEN\n",
        ))
        .unwrap();
        // GW 2 starts at the midpoint of GW 1's middle segment.
        assert!(free_end_segments(&segs, false)[3]);
    }

    /// Where each cut segment of a deck is cut, in order.
    fn cuts_of(text: &str) -> Vec<Cut> {
        let deck = parsed(text);
        let own = build_unnumbered(&deck, true).unwrap();
        let mut split = free_end_segments(&own, ground_joins_wire_ends(&deck));
        for i in runs_to_split(&own, &split) {
            split[i] = true;
        }
        cut_points(&own, &split, &vec![false; own.len()])
            .unwrap()
            .into_iter()
            .flatten()
            .collect()
    }

    /// A wire of three 3 m segments along x, and wires that touch it.
    fn touched(others: &str) -> String {
        format!("CE\nGW 1 3 0 0 10 9 0 10 .001\n{others}GE 0\nEX 0 2 3 0 1 0\nFR 0 1 0 0 7 0\nEN\n")
    }

    fn stem(tag: u32, x: f64) -> String {
        format!("GW {tag} 5 {x} 0 {} {x} 0 10 .001\n", tag + 12)
    }

    /// FND-546: a cut that would fall on another wire moves off it, whichever third it is,
    /// and looks again; every other stays on its third. The pieces keep the deck segment's
    /// length and midpoint.
    #[test]
    fn a_cut_moves_off_another_wire() {
        use Cut::{At, Thirds};
        let first = |others: &str| cuts_of(&touched(others))[0];
        assert_eq!(first(&stem(2, 1.5)), Thirds);
        for x in [1.0, 2.0] {
            assert_eq!(
                cuts_of(&touched(&stem(2, x))),
                [At(0.3), Thirds, Thirds, Thirds],
                "{x}"
            );
        }
        // Within the clearance, and just outside it.
        assert_eq!(first(&stem(2, 2.0 + 1.9e-6)), At(0.3));
        assert_eq!(first(&stem(2, 2.0 + 2.1e-6)), Thirds);
        // A second wire where the first moved cut would go.
        assert_eq!(first(&(stem(2, 2.0) + &stem(4, 2.1))), At(0.36));
        assert_eq!(first(&(stem(2, 2.0) + &stem(4, 0.9))), At(0.36));
        // The wire drawn the other way round is cut in the same places.
        let turned = touched(&stem(2, 2.0)).replace("0 0 10 9 0 10", "9 0 10 0 0 10");
        assert_eq!(cuts_of(&turned)[1], At(0.3));
        // Two wires whose cuts would fall on each other.
        assert_eq!(
            cuts_of(&touched("GW 2 3 2 -2 10 2 7 10 .001\n")),
            [At(0.3), Thirds, At(0.3), Thirds]
        );

        let deck = parsed(&touched(&stem(2, 2.0)));
        let own = build_deck_geometry(&deck).unwrap();
        let segs = build_geometry(&deck).unwrap();
        assert_eq!(segs[1].part, SegmentPart::Centre);
        assert_eq!(segs[1].midpoint, own[0].midpoint);
        for (s, length) in segs.iter().zip([0.9, 1.2, 0.9]) {
            assert!((s.length - length).abs() < 1e-12, "{}", s.length);
            assert_eq!(s.whole_length(), own[0].length);
        }
        assert_eq!(segs[1].deck_length(), own[0].length);
        assert_eq!((segs[0].end, segs[1].end), (segs[1].start, segs[2].start));
    }

    /// A wire that runs along the whole segment within the clearance leaves no cut clear of
    /// its axis, but joins nothing except at its nodes: solved, as two wires at a third of a
    /// degree through one point were before there was a clearance.
    #[test]
    fn a_wire_along_the_whole_segment_is_no_obstacle_to_its_cuts() {
        use Cut::{At, Thirds};
        let seg = |x0: f64, x1: f64, y: f64| Segment {
            start: [x0, y, 0.0],
            end: [x1, y, 0.0],
            length: x1 - x0,
            ..build_unnumbered(&parsed(&touched(&stem(2, 1.5))), true).unwrap()[0].clone()
        };
        let cuts = |other: Segment, split: bool| {
            cut_points(&[seg(0.0, 3.0, 0.0), other], &[true, split], &[false; 2]).unwrap()
        };
        assert_eq!(cuts(seg(-3.0, 6.0, 1e-6), false), [Some(Thirds), None]);
        // Two wires that meet on the third: the first is off 0.36, the second is all along
        // the far half and has no node there. A cut placed before is a node too.
        let halves = [
            seg(-3.0, 1.0, 1e-6),
            seg(1.0, 6.0, 1e-6),
            seg(0.0, 3.0, 0.0),
        ];
        assert_eq!(
            cut_points(&halves, &[false, false, true], &[false; 3]).unwrap()[2],
            Some(At(0.36))
        );
        assert_eq!(
            cuts(seg(1e-5, 3.0 + 1e-5, 1e-6), true),
            [Some(Thirds), Some(Thirds)]
        );
        assert_eq!(
            cuts(seg(5e-7, 3.0 + 5e-7, 1e-6), true),
            [Some(Thirds), Some(At(0.3))]
        );
    }

    /// Wires touching a segment at every place it can be cut: refused by name.
    #[test]
    fn a_segment_with_no_free_cut_is_refused_by_name() {
        let mut stems = stem(2, 1.0);
        for (n, t) in Cut::OTHERS.into_iter().enumerate() {
            stems += &stem(n as u32 + 3, 3.0 * t);
        }
        let deck = parsed(&touched(&stems));
        let e = build_geometry(&deck).unwrap_err();
        assert!(
            matches!(
                e,
                GeometryError::NoFreeCut {
                    segment: (1, 1),
                    mpie: true
                }
            ),
            "{e:?}"
        );
        assert!(e.is_hallen_only() && e.mpie_solves_it());
        let said = e.to_string();
        assert!(
            said.contains("tag 1 segment 1") && said.contains("more segments"),
            "{said}"
        );
        // What it says to do.
        build_geometry(&parsed(&touched(&stems).replace("GW 1 3", "GW 1 4"))).unwrap();
    }

    /// A moved cut leaves no piece under the tolerance, which would be one node.
    #[test]
    fn a_moved_cut_leaves_pieces_longer_than_the_tolerance() {
        let seg = |start: [f64; 3], end: [f64; 3]| {
            let mut s = build_deck_geometry(&parsed(
                "CE\nGW 1 1 0 0 0 1 0 0 1e-7\nGE 0\nEX 0 1 1 0 1 0\nFR 0 1 0 0 30 0\nEN\n",
            ))
            .unwrap()
            .remove(0);
            (s.start, s.end) = (start, end);
            s.rederive_from_ends();
            s
        };
        let at = |l: f64| {
            let wire = seg([0.0; 3], [l, 0.0, 0.0]);
            // Beside the first third by just less than the clearance.
            let other = seg([l / 3.0, 1.99e-6, 0.0], [l / 3.0, 1.0, 0.0]);
            cut_points(&[wire, other], &[true, false], &[false; 2]).map(|c| c[0])
        };
        // 0.3 of 3.2 µm is under a micrometre, 0.36 leaves a centre of 0.9.
        assert_eq!(at(3.2e-6), Err(0));
        // Long enough for 0.3 and 0.27; the first is still too near the other wire.
        assert_eq!(at(4e-6), Ok(Some(Cut::At(0.27))));
        // A run so short that its cuts are within the clearance of the wire joined to it:
        // that one is no obstacle, or such runs would refuse themselves.
        let run = seg([0.0; 3], [4.5e-6, 0.0, 0.0]);
        let bend = seg([0.0; 3], [0.0, 1.0, 0.0]);
        assert_eq!(
            cut_points(&[run, bend], &[true, false], &[false; 2]),
            Ok(vec![Some(Cut::Thirds), None])
        );
    }

    /// Where no wire is in the way the thirds are what they always were, to the bit, and no
    /// deck of this repository has a wire in the way.
    #[test]
    fn no_deck_in_the_repository_moves_a_cut() {
        assert_eq!(
            Cut::Thirds
                .fractions()
                .iter()
                .map(|t| t.to_bits())
                .collect::<Vec<_>>(),
            [1.0f64 / 3.0, 2.0 / 3.0].map(f64::to_bits)
        );
        for s in &build_geometry(&parsed(&touched(&stem(2, 1.5)))).unwrap()[..3] {
            assert_eq!(s.length, 3.0 / 3.0);
            assert_eq!(s.whole_length(), 3.0 * (3.0 / 3.0));
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut dirs: Vec<_> = ["corpus", "examples", "apps/nec-cli/tests"]
            .iter()
            .map(|d| root.join(d))
            .collect();
        let mut decks = 0;
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    dirs.push(p);
                    continue;
                }
                if p.extension().map_or(true, |x| x != "nec") {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap();
                let Ok(deck) = nec_parser::parse(&text) else {
                    continue; // a family's template
                };
                let Ok(own) = build_unnumbered(&deck.deck, true) else {
                    continue;
                };
                let mut split = free_end_segments(&own, ground_joins_wire_ends(&deck.deck));
                for i in runs_to_split(&own, &split) {
                    split[i] = true;
                }
                for cut in cut_points(&own, &split, &vec![false; own.len()])
                    .unwrap()
                    .into_iter()
                    .flatten()
                {
                    assert_eq!(cut, Cut::Thirds, "{}", p.display());
                }
                decks += 1;
            }
        }
        assert!(decks > 300, "{decks} decks read");
    }

    /// The deck's numbering survives: deck segments keep their numbers in
    /// order, flanks are 0 and name their deck segment, the centre's midpoint is
    /// the deck segment's exactly, and each third is a third.
    #[test]
    fn refinement_keeps_the_decks_numbering_and_midpoints() {
        let text =
            "CE\nGW 1 21 0 0 -2.5 0 0 2.5 .001\nGE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 30 0\nEN\n";
        let deck_segs = build_deck_geometry(&parsed(text)).unwrap();
        let segs = build_geometry(&parsed(text)).unwrap();
        assert_eq!(segs.len(), 25);
        let numbers: Vec<u32> = segs
            .iter()
            .filter(|s| s.is_deck_segment())
            .map(|s| s.tag_index)
            .collect();
        assert_eq!(numbers, (1..=21).collect::<Vec<_>>());
        let flanks: Vec<(usize, SegmentPart)> = segs
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.is_deck_segment())
            .map(|(i, s)| (i, s.part))
            .collect();
        assert_eq!(
            flanks,
            vec![
                (0, flank(1, 1)),
                (2, flank(1, -1)),
                (22, flank(21, 1)),
                (24, flank(21, -1)),
            ]
        );
        let flank_numbers: Vec<u32> = segs
            .iter()
            .filter(|s| !s.is_deck_segment())
            .map(|s| s.tag_index)
            .collect();
        assert_eq!(flank_numbers, [0, 0, 0, 0]);
        for (i, s) in segs.iter().enumerate() {
            assert_eq!(s.global_index, i);
        }
        let (c, d) = (&segs[1], &deck_segs[0]);
        assert_eq!(c.part, SegmentPart::Centre);
        assert_eq!(
            c.midpoint, d.midpoint,
            "the centre stands at the deck segment's midpoint"
        );
        assert!((c.length - d.length / 3.0).abs() < 1e-15);
        assert!((c.deck_length() - d.length).abs() < 1e-12);
        assert_eq!(segs[0].start, d.start);
        assert_eq!(segs[2].end, d.end);
        // A reference resolves to the centre; segment 0 names nothing.
        assert_eq!(find_deck_segment(&segs, 1, 1), Some(1));
        assert_eq!(find_deck_segment(&segs, 1, 21), Some(23));
        assert_eq!(find_deck_segment(&segs, 1, 0), None);
        // The absolute numbering skips the flanks too (FND-282).
        let absolute: Vec<u32> = segs.iter().map(|s| s.abs_index).collect();
        assert_eq!(
            absolute,
            [vec![0, 1, 0], (2..=20).collect(), vec![0, 21, 0]].concat()
        );
        assert_eq!(find_deck_segment(&segs, 0, 1), Some(1));
        assert_eq!(find_deck_segment(&segs, 0, 21), Some(23));
        assert_eq!(find_deck_segment(&segs, 0, 0), None);
        // Values at the deck's segments come back in the deck's order.
        let idx: Vec<usize> = (0..segs.len()).collect();
        assert_eq!(
            deck_values(&segs, &idx),
            [vec![1], (3..=21).collect(), vec![23]].concat()
        );
    }

    fn flank(parent: u32, to_centre: i32) -> SegmentPart {
        SegmentPart::Flank { parent, to_centre }
    }

    /// FND-588: a source, a port and a lumped load are each cut round, in a centre near four
    /// radii and pieces that double away from it; a load along the wire is not.
    #[test]
    fn a_port_is_cut_round_its_gap() {
        let deck = |cards: &str| {
            parsed(&format!(
                "CE\nGW 1 11 0 0 0 0 0 5.5 .005\nGW 2 11 2 0 0 2 0 5.5 .005\nGE 0\n{cards}\
                 EX 0 1 6 0 1 0\nFR 0 1 0 0 30 0\nEN\n"
            ))
        };
        let pieces_of = |cards: &str, laplace: &[crate::loads::LaplaceLoad]| -> Vec<usize> {
            let segs = build_port_geometry(&deck(cards), laplace).unwrap();
            let of = |k: u32| {
                let at = |s: &&Segment| (s.tag - 1) * 11 + s.deck_number() == k;
                segs.iter().filter(at).count()
            };
            (1..=22).map(of).collect()
        };
        // 100 radii: 33 centres make 3 radii, 17 make 5.9. Four doublings a side and the centre.
        let only = |at: &[usize]| -> Vec<usize> {
            let whole = |k| if [1, 11, 12, 22].contains(&k) { 3 } else { 1 };
            (1..=22)
                .map(|k| if at.contains(&k) { 11 } else { whole(k) })
                .collect()
        };
        assert_eq!(pieces_of("", &[]), only(&[6]));
        for card in ["LD 0 2 3 3 5 0 0", "LD 1 2 3 3 5 0 0", "LD 4 2 3 3 0 0"] {
            assert_eq!(
                pieces_of(&format!("{card}\n"), &[]),
                only(&[6, 14]),
                "{card}"
            );
        }
        for card in ["LD 2 2 3 3 5 0 0", "LD 3 2 3 3 5 0 0", "LD 5 2 3 3 1e5"] {
            assert_eq!(pieces_of(&format!("{card}\n"), &[]), only(&[6]), "{card}");
        }
        for card in ["TL 1 3 2 4 300 1", "NT 1 3 2 4 0 0 .01 0 0 0"] {
            assert_eq!(
                pieces_of(&format!("{card}\n"), &[]),
                only(&[3, 6, 15]),
                "{card}"
            );
        }
        let segs = build_port_geometry(&deck(""), &[]).unwrap();
        let fed: Vec<&Segment> = segs
            .iter()
            .filter(|s| s.tag == 1 && s.deck_number() == 6)
            .collect();
        let own = build_deck_geometry(&deck("")).unwrap();
        assert_eq!(fed[5].part, SegmentPart::Centre);
        assert_eq!(fed[5].midpoint, own[5].midpoint);
        let centre = fed[5].length;
        assert!((centre / 0.02).ln().abs() < 0.5, "{centre}");
        for (k, times) in [(4, 1.0), (3, 1.0), (2, 2.0), (1, 4.0), (0, 8.0)] {
            for s in [fed[k], fed[10 - k]] {
                assert!(
                    (s.length / centre - times).abs() < 1e-9,
                    "{k}: {}",
                    s.length
                );
            }
        }
        // The pulse and sinusoidal bases' mesh has none of it.
        assert_eq!(build_geometry(&deck("LD 4 2 3 3 5 0\n")).unwrap().len(), 30);
        // No piece is so short that its ends are one node, 1 µm: a drawing that small is cut
        // coarser than its larger twin, or not at all.
        for (length, some) in [(1.0, true), (1.2e-5, true), (3e-6, false)] {
            let cuts = Cut::round_a_port(100.0, length);
            assert_eq!(!cuts.is_empty(), some, "{length}");
            for cut in cuts {
                let Cut::Port(side) = cut else {
                    panic!("{cut:?}")
                };
                let piece = length / Cut::port_centres(side);
                assert!(piece > crate::hallen_session::JUNCTION_TOL_M, "{length}");
            }
        }
        // A segment shorter than the gap is not cut.
        let short = parsed("CE\nGW 1 11 0 0 0 0 0 .5 .0125\nGE 0\nEX 0 1 6 0 1 0\nEN\n");
        let (a, b) = (build_port_geometry(&short, &[]), build_geometry(&short));
        assert_eq!(a.unwrap().len(), b.unwrap().len());
    }

    /// FND-588: past 64 loaded segments the loads stay whole and the feed does not, and a deck
    /// the cuts would take past the limit solves without any. Both are said, in the linear
    /// basis only.
    #[test]
    fn too_many_loads_are_left_whole_and_said() {
        let said = |deck: &NecDeck, segs: &[Segment], basis| -> Vec<String> {
            let none = crate::validate::Remedies {
                mpie: None,
                mpie_low_ground: None,
                sommerfeld: None,
                linear: None,
            };
            let free = GroundModel::FreeSpace;
            let all = crate::validate::hallen_geometry_caveats_swept(
                deck,
                segs,
                &[],
                &free,
                &[30e6],
                true,
                none,
                basis,
            );
            all.into_iter().filter(|w| w.contains("FND-588")).collect()
        };
        for (to, added) in [(64, 4 * 64 + 4), (65, 4)] {
            let deck = parsed(&format!(
                "CE\nGW 1 101 0 0 0 0 0 5.05 .005\nGE 0\nLD 4 1 11 {} 5 0\nEX 0 1 5 0 1 0\n\
                 FR 0 1 0 0 30 0\nEN\n",
                10 + to
            ));
            let whole = build_geometry(&deck).unwrap().len();
            let segs = build_port_geometry(&deck, &[]).unwrap();
            assert_eq!(segs.len(), whole + added, "{to} loads");
            let note = said(&deck, &segs, crate::HallenBasis::Linear);
            assert_eq!(note.len(), usize::from(to > 64), "{note:?}");
            assert!(note.iter().all(|w| w.contains("round 65 of")), "{note:?}");
            assert!(said(&deck, &segs, crate::HallenBasis::Pulse).is_empty());
        }
        let n = MAX_SEGMENTS - 4;
        let long = parsed(&format!(
            "CE\nGW 1 {n} 0 0 0 0 0 {n} .005\nGE 0\nEX 0 1 50 0 1 0\nEN\n"
        ));
        assert_eq!(build_port_geometry(&long, &[]).unwrap().len(), MAX_SEGMENTS);
    }

    /// A segment cut in five beside one cut in three: every outer piece is numbered by its own
    /// centre, found by it, loaded per metre with it, and answers for it at a free end. By the
    /// neighbour alone, an outer piece had no centre, or the other segment's.
    #[test]
    fn a_piece_two_from_its_centre_belongs_to_it() {
        let text = "CE\nGW 1 2 0 0 0 0 0 1 .001\nGE 0\nLD 5 1 1 1 5.8E7\nEX 0 1 1 0 1 0\n\
                    FR 0 1 0 0 30 0\nEN\n";
        let deck = parsed(text);
        let own = build_deck_geometry(&deck).unwrap();
        let fifths = [0.1, 0.3, 0.7, 0.9];
        let five = pieces(&own[0], &fifths, own[0].length, |t| own[0].length * t);
        let three = pieces(&own[1], &[0.25, 0.75], own[1].length, |t| own[1].length * t);
        let segs = number(five.chain(three).collect());
        let (c, parts): (_, Vec<_>) = (SegmentPart::Centre, segs.iter().map(|s| s.part).collect());
        let (one, two) = (|to| flank(1, to), |to| flank(2, to));
        assert_eq!(
            parts,
            [one(2), one(1), c, one(-1), one(-2), two(1), c, two(-1)]
        );
        let centre_of = |i| flank_centre(&segs, i).map(|s| s.global_index);
        let centres: Vec<_> = (0..8).map(centre_of).collect();
        let (a, b) = (Some(2), Some(6));
        assert_eq!(centres, [a, a, None, a, a, b, None, b]);
        for (k, d) in own.iter().enumerate() {
            let of = |s: &&Segment| s.deck_number() == k as u32 + 1;
            let length: f64 = segs.iter().filter(of).map(|s| s.length).sum();
            assert!((length - d.length).abs() < 1e-15, "{length}");
            assert!(segs.iter().filter(of).all(|s| s.whole_length() == d.length));
            assert_eq!(segs[[2, 6][k]].midpoint, d.midpoint);
        }
        // LD 5 on the deck's segment 1: all five of its pieces and no other.
        let (loads, _) = crate::loads::build_loads(&deck, &segs, 30e6);
        let loaded: Vec<bool> = loads.iter().map(|z| z.norm() > 0.0).collect();
        assert_eq!(loaded, [[true; 5].as_slice(), &[false; 3]].concat());
        let (t, f) = (true, false);
        assert_eq!(at_free_end(&segs, false), [t, f, t, f, f, f, t, t]);
    }

    /// A one-segment wire with two free ends is split once, not twice.
    #[test]
    fn a_one_segment_wire_is_split_once() {
        let segs = build_geometry(&parsed(
            "CE\nGW 1 1 0 0 -0.5 0 0 0.5 .001\nGE 0\nEX 0 1 1 0 1 0\nFR 0 1 0 0 30 0\nEN\n",
        ))
        .unwrap();
        let parts: Vec<SegmentPart> = segs.iter().map(|s| s.part).collect();
        assert_eq!(parts, [flank(1, 1), SegmentPart::Centre, flank(1, -1)]);
    }

    /// Refinement runs on the final structure: a GM copy's free ends are refined
    /// too, and its numbering is the copy's.
    #[test]
    fn a_gm_copy_is_refined_as_the_original() {
        let segs = build_geometry(&parsed(
            "CE\nGW 1 5 0 0 -1 0 0 1 .001\nGM 1 1 0 0 0 2 0 0 0\nGE 0\nEX 0 1 3 0 1 0\n\
             FR 0 1 0 0 30 0\nEN\n",
        ))
        .unwrap();
        assert_eq!(segs.len(), 18, "two 5-segment wires, four free ends");
        for tag in [1, 2] {
            let numbers: Vec<u32> = segs
                .iter()
                .filter(|s| s.tag == tag && s.is_deck_segment())
                .map(|s| s.tag_index)
                .collect();
            assert_eq!(numbers, vec![1, 2, 3, 4, 5], "tag {tag}");
        }
    }

    // -------------------------------------------------------------------------
    // FND-233 — the chain order the plain merged basis solves in
    // -------------------------------------------------------------------------

    /// Three collinear wires along z (tags 1..3 bottom to top), written in `order`.
    fn chain_in_order(order: [usize; 3]) -> Vec<Segment> {
        let wires = [(1, 4, -1.0, 0.0), (2, 3, 0.0, 0.5), (3, 5, 0.5, 1.5)];
        let mut deck = NecDeck::new();
        for i in order {
            let (tag, segments, z0, z1) = wires[i];
            deck.cards.push(Card::Gw(GwCard {
                tag,
                segments,
                start: [0.0, 0.0, z0],
                end: [0.0, 0.0, z1],
                radius: 0.001,
            }));
        }
        build_deck_geometry(&deck).unwrap()
    }

    #[test]
    fn segment_order_is_the_identity_on_a_chain_already_in_order() {
        assert!(SegmentOrder::chains(&chain_in_order([0, 1, 2])).is_identity());
    }

    #[test]
    fn segment_order_walks_a_scrambled_chain_bottom_to_top_and_restores_it() {
        for order in [[1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            let segs = chain_in_order(order);
            let so = SegmentOrder::chains(&segs);
            assert!(!so.is_identity(), "{order:?}");
            let solved = so.segments(&segs);
            // Contiguous and forward: what the merge welds into one conductor.
            assert_eq!(
                merge_collinear_wire_endpoints(&solved),
                vec![(0, 11)],
                "{order:?}"
            );
            let positions: Vec<usize> = solved.iter().map(|s| s.global_index).collect();
            assert_eq!(positions, (0..12).collect::<Vec<_>>(), "{order:?}");
            // A per-segment vector survives the round trip, element for element.
            let tagged: Vec<(u32, u32)> = segs.iter().map(|s| (s.tag, s.tag_index)).collect();
            assert_eq!(so.restore(&so.apply(&tagged)), tagged, "{order:?}");
        }
    }

    #[test]
    fn segment_order_leaves_a_junction_in_deck_order() {
        let mut deck = deck_with_gw(1, 5, [0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.001);
        for (tag, x) in [(2, -1.0), (3, 1.0)] {
            deck.cards.push(Card::Gw(GwCard {
                tag,
                segments: 3,
                start: [0.0, 0.0, 1.0],
                end: [x, 0.0, 1.0],
                radius: 0.001,
            }));
        }
        let segs = build_deck_geometry(&deck).unwrap();
        assert!(SegmentOrder::chains(&segs).is_identity());
    }

    /// FND-249: a chain with a wire written backwards (a start-to-start split) is
    /// one forward conductor once that wire is flipped, and only it: the chain is
    /// walked so its lowest deck segment runs forward. A flip negates what is
    /// measured along the segment, and nothing else.
    #[test]
    fn segment_order_flips_a_reversed_wire_and_only_it() {
        let mut deck = NecDeck::new();
        for (tag, segments, z0, z1) in [(1, 4, -1.0, 0.0), (2, 3, 0.5, 0.0), (3, 5, 0.5, 1.5)] {
            deck.cards.push(Card::Gw(GwCard {
                tag,
                segments,
                start: [0.0, 0.0, z0],
                end: [0.0, 0.0, z1],
                radius: 0.001,
            }));
        }
        let segs = build_deck_geometry(&deck).unwrap();
        let so = SegmentOrder::chains(&segs);
        let solved = so.segments(&segs);
        assert_eq!(merge_collinear_wire_endpoints(&solved), vec![(0, 11)]);
        assert!(solved.iter().all(|s| s.direction == [0.0, 0.0, 1.0]));
        let flipped: Vec<u32> = (0..12)
            .filter(|&i| so.is_flipped(i))
            .map(|i| solved[i].tag)
            .collect();
        assert_eq!(flipped, vec![2, 2, 2], "exactly the reversed wire");
        for (s, d) in solved.iter().zip(so.apply(&segs)) {
            assert_eq!((s.midpoint, s.length), (d.midpoint, d.length));
        }
        // Signed quantities come back in their own sense; unsigned ones as they were.
        let v: Vec<num_complex::Complex64> = (0..12)
            .map(|i| num_complex::Complex64::new(i as f64 + 1.0, 0.5))
            .collect();
        assert_eq!(so.restore_currents(&so.apply_signed(&v)), v);
        let in_solve = so.apply_signed(&v);
        for (i, (s, d)) in in_solve.iter().zip(so.apply(&v)).enumerate() {
            assert_eq!(*s, if so.is_flipped(i) { -d } else { d });
        }

        // The `GX` shape: a half and its mirror meeting start-to-start. The walk
        // starts at the first wire's far end, so it crosses that wire backwards;
        // the orientation rule turns the walk round, and the mirror is flipped.
        let mut deck = NecDeck::new();
        for (tag, z1) in [(1, 1.0), (2, -1.0)] {
            deck.cards.push(Card::Gw(GwCard {
                tag,
                segments: 3,
                start: [0.0, 0.0, 0.0],
                end: [0.0, 0.0, z1],
                radius: 0.001,
            }));
        }
        let segs = build_deck_geometry(&deck).unwrap();
        let so = SegmentOrder::chains(&segs);
        let solved = so.segments(&segs);
        let flipped: Vec<u32> = (0..6)
            .filter(|&i| so.is_flipped(i))
            .map(|i| solved[i].tag)
            .collect();
        assert_eq!(
            flipped,
            vec![2, 2, 2],
            "the mirror, not the first-written half"
        );
    }

    // -----------------------------------------------------------------------
    // snap_junctions (FND-246). The answers against nec2c are in
    // apps/nec-cli/tests/junction_band_nec2c.rs; these hold what an impedance at
    // 1e-4 cannot see.

    /// The T with its stem top 50 µm short of the bar's joint at y = 0.
    const NEAR_MISS_TEE: &str = "CE\nGW 1 24 0 -3 4 0 3 4 .001\nGW 2 16 0 0 0 0 0 3.99995 .001\n\
                                 GE 0\nEX 0 2 8 0 1 0\nFR 0 1 0 0 7.0 0\nEN\n";

    /// A moved segment is re-derived from its new ends: a stale midpoint is 25 µm
    /// off on a 0.25 m segment, about 1e-5 in the impedance, under any Z gate.
    #[test]
    fn a_snapped_segment_is_rederived_from_its_ends() {
        let segs = build_deck_geometry(&parsed(NEAR_MISS_TEE)).unwrap();
        let top = segs.iter().rfind(|s| s.tag == 2).unwrap();
        assert_eq!(
            top.end,
            [0.0, 0.0, 4.0],
            "the stem top moves onto the bar's joint"
        );
        for s in &segs {
            let d = [
                s.end[0] - s.start[0],
                s.end[1] - s.start[1],
                s.end[2] - s.start[2],
            ];
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            assert!((s.length - len).abs() < 1e-15, "{s:?}");
            for (k, dk) in d.iter().enumerate() {
                assert!(
                    (s.midpoint[k] - 0.5 * (s.start[k] + s.end[k])).abs() < 1e-15,
                    "{s:?}"
                );
                assert!((s.direction[k] * len - dk).abs() < 1e-14, "{s:?}");
            }
        }
    }

    /// An exactly drawn deck comes out bitwise as its cards expand: the snap moves
    /// nothing that already meets (a centroid or "latest member" anchor would).
    #[test]
    fn an_exactly_drawn_junction_is_not_moved() {
        let deck = parsed(&NEAR_MISS_TEE.replace("3.99995", "4"));
        let mut expanded = Vec::new();
        for (wire, gw) in deck
            .cards
            .iter()
            .filter_map(|c| match c {
                Card::Gw(gw) => Some(gw),
                _ => None,
            })
            .enumerate()
        {
            let first = expanded.len();
            expand_wire(gw, &mut expanded).unwrap();
            // The ordinal is stamped by the build's card loop, one per card.
            for s in &mut expanded[first..] {
                s.wire = wire as u32;
            }
        }
        assert_eq!(build_unnumbered(&deck, false).unwrap(), expanded);
    }

    /// The group moves onto its earliest end: the bar (tag 1) stays where its
    /// card put it, and the stem's end goes to it.
    #[test]
    fn the_earliest_end_anchors_the_group() {
        let segs = build_deck_geometry(&parsed(NEAR_MISS_TEE)).unwrap();
        let mut bar = Vec::new();
        expand_wire(
            &GwCard {
                tag: 1,
                segments: 24,
                start: [0.0, -3.0, 4.0],
                end: [0.0, 3.0, 4.0],
                radius: 0.001,
            },
            &mut bar,
        )
        .unwrap();
        for (a, b) in segs.iter().filter(|s| s.tag == 1).zip(&bar) {
            assert_eq!((a.start, a.end), (b.start, b.end));
        }
    }

    /// A stem drawn first, a gap off a node inside a later wire: the stem moves, the wire is
    /// not bent (FND-536).
    #[test]
    fn a_node_inside_a_wire_does_not_move_to_a_wire_end() {
        let deck = parsed(
            "CE\nGW 9 7 .8 0 7 .8 .0002 5 .001\nGW 1 7 0 0 5 2.8 0 5 .001\nGE 0\n\
             EX 0 1 4 0 1 0\nFR 0 1 0 0 30 0\nEN\n",
        );
        let (drawn, segs) = (
            expand_cards(&deck, false).unwrap(),
            build_unnumbered(&deck, false).unwrap(),
        );
        assert_eq!(drawn[7..], segs[7..]);
        assert_eq!(segs[6].end, segs[8].end);
    }

    /// The wire whose end moved is laid straight, no node further than the gap, and what did
    /// not move comes out to the bit (FND-536).
    #[test]
    fn a_moved_end_takes_its_wire_along() {
        let deck = parsed(
            "CE\nGW 1 5 0 0 5 2 0 5 .001\nGW 2 4 0 .0002 5 0 0 9 .001\nGW 3 5 0 0 9 3 0 9 .001\n\
             GE 0\nEX 0 1 3 0 1 0\nFR 0 1 0 0 30 0\nEN\n",
        );
        let (drawn, segs) = (
            expand_cards(&deck, false).unwrap(),
            build_unnumbered(&deck, false).unwrap(),
        );
        for (a, b) in drawn.iter().zip(&segs).filter(|(a, _)| a.tag != 2) {
            assert_eq!(a, b);
        }
        for w in segs[5..9].windows(2) {
            assert_eq!(w[0].end, w[1].start);
            assert!(dir_aligned(w[0].direction, w[1].direction, 1e-12));
            assert!((w[0].length - w[1].length).abs() < 1e-12);
        }
        assert_eq!(
            (segs[5].start, segs[8].end),
            ([0.0, 0.0, 5.0], [0.0, 0.0, 9.0])
        );
    }

    /// Two ends within the band on either side of a grid-cell boundary — at
    /// x = 1 cell and across x = 0, where the floor changes sign — still join: the
    /// search looks in the neighbouring cells. 1 m segments, so the cell is 1 mm.
    #[test]
    fn ends_straddling_a_grid_cell_boundary_join() {
        for (xa, xb) in [(0.99e-3, 1.01e-3), (-10e-6, 10e-6)] {
            let deck = parsed(&format!(
                "CE\nGW 1 1 {xa} 0 -1 {xa} 0 0 .001\nGW 2 1 {xb} 0 0 {xb} 0 1 .001\nGE 0\n\
                 EX 0 1 1 0 1 0\nFR 0 1 0 0 100 0\nEN\n"
            ));
            let segs = build_unnumbered(&deck, false).unwrap();
            assert_eq!(segs[1].start, segs[0].end, "{xa} / {xb}");
        }
    }

    // -----------------------------------------------------------------------
    // FND-250: overlapping segments, refused at the builder every solver uses.

    /// A dipole (11 × 0.48 m along z, 1 mm) and `second`, a card or two.
    fn with_dipole(second: &str) -> NecDeck {
        parsed(&format!(
            "CE\nGW 1 11 0 0 -2.64 0 0 2.64 .001\n{second}\nGE 0\nEX 0 1 5 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n"
        ))
    }

    fn overlap_of(deck: &NecDeck) -> Option<(u32, u32, u32, u32, bool)> {
        // Both builders: the Hallén geometry and the MPIE's deck geometry.
        let (h, m) = (build_geometry(deck), build_deck_geometry(deck));
        match (h, m) {
            (
                Err(GeometryError::OverlappingSegments {
                    a, b, duplicate, ..
                }),
                Err(GeometryError::OverlappingSegments { .. }),
            ) => Some((a.0, a.1, b.0, b.1, duplicate)),
            (Err(GeometryError::OverlappingSegments { .. }), other)
            | (other, Err(GeometryError::OverlappingSegments { .. })) => {
                panic!("one builder refused the overlap, the other gave {other:?}")
            }
            _ => None,
        }
    }

    #[test]
    fn segments_drawn_on_top_of_each_other_are_refused_by_name() {
        let cases = [
            (
                "the same wire twice",
                "GW 2 11 0 0 -2.64 0 0 2.64 .001",
                (1, 1, 2, 1, true),
            ),
            (
                "a wire along the upper half and beyond",
                "GW 2 6 0 0 0 0 0 3.5 .001",
                (1, 6, 2, 1, false),
            ),
            (
                "the same, 100 um off the axis",
                "GW 2 6 0.0001 0 0 0.0001 0 3.5 .001",
                (1, 6, 2, 1, false),
            ),
            (
                "the same, 0.6 mm off, inside the radius",
                "GW 2 6 0.0006 0 0 0.0006 0 3.5 .001",
                (1, 6, 2, 1, false),
            ),
            (
                "a copy tilted inside the radius",
                "GW 2 11 0 0 -2.64 0.00001 0 2.64 .001",
                (1, 1, 2, 1, true),
            ),
            (
                "a GM that moves nothing, same tag",
                "GM 0 1 0 0 0 0 0 0",
                (1, 1, 1, 12, true),
            ),
        ];
        for (name, second, want) in cases {
            assert_eq!(overlap_of(&with_dipole(second)), Some(want), "{name}");
        }
        // A GX reflecting a wire that crosses its plane onto itself, reversed.
        let gx = parsed("CE\nGW 1 10 0 0 -2.64 0 0 2.64 .001\nGX 2 001\nGE 0\nEX 0 1 5 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n");
        assert!(
            overlap_of(&gx).is_some_and(|o| o.4),
            "the GX copy is a duplicate"
        );
        // A GR whose wire lies on the rotation axis: every copy on top of it.
        let gr = parsed("CE\nGW 1 10 0 0 0.1 0 0 5.1 .001\nGW 2 5 0 0 0.1 2 0 0.1 .001\nGR 0 4\nGE 0\nEX 0 1 1 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n");
        assert!(overlap_of(&gr).is_some(), "a GR copy on the axis");
        let msg = build_geometry(&with_dipole("GW 2 6 0 0 0 0 0 3.5 .001"))
            .unwrap_err()
            .to_string();
        assert!(
            msg.contains("segment 6 of tag 1 and segment 1 of tag 2")
                && msg.contains("end the second wire where the first ends"),
            "{msg}"
        );
    }

    /// FND-537: whether wires overlap is a fact of the wires, not of their mesh.
    #[test]
    fn an_overlap_is_judged_alike_at_every_mesh() {
        let polar = |l: f64, deg: f64| (l * deg.to_radians().cos(), l * deg.to_radians().sin());
        // `gap`: a joint drawn a little open, which closing tilts the first segment.
        let vee = |deg: f64, r: f64, n: u32, gap: f64| {
            let (x, z) = polar(2.5, deg);
            format!("GW 1 {n} 0 0 0 2.5 0 0 {r}\nGW 2 {n} 0 {gap} 0 {x} 0 {z} {r}\n")
        };
        let mut cases: Vec<(String, String, bool)> = Vec::new();
        for (deg, r, on_top) in [
            (60.0, 0.0125, false),
            (10.0, 0.001, false),
            (1.5, 0.0125, false),
            (0.5, 0.001, false),
            // The legs end 22 mm apart, their axes nearer than two radii all the way.
            (0.5, 0.0125, true),
        ] {
            for n in [11, 101, 297] {
                for gap in [0.0, 5e-6] {
                    let what = format!("V, {deg} deg, radius {r}, {n} pieces, gap {gap}");
                    cases.push((what, vee(deg, r, n, gap), on_top));
                }
            }
        }
        for n in [10, 100, 400] {
            let guy = format!("GW 1 {n} 0 0 0 0 0 10 .05\nGW 2 {n} 0 0 10 2.5 0 5.67 .001\n");
            cases.push((format!("a guy from a fat mast, {n}"), guy, false));
        }
        for n in [21, 189, 567] {
            let ((a, b), (c, d)) = (polar(1.03, 5.0), polar(1.31, 5.0));
            let x = format!(
                "GW 1 {n} -2.5 0 0 2.5 0 0 .001\n\
                 GW 2 {} {} {} .001 {} {d} .001 .001\n",
                n / 2,
                0.7 - a,
                -b,
                0.7 + c
            );
            cases.push((format!("an unjoined crossing at 5 deg, {n}"), x, false));
        }
        // One straight wire in fifty cards is one straight wire.
        let cards: String = (0..50)
            .map(|k| {
                let x = 0.01 * f64::from(k);
                format!("GW 1 1 {x:.2} 0 0 {:.2} 0 0 .001\n", x + 0.01)
            })
            .collect();
        let (x, z) = polar(0.5, 3.0);
        let leg = format!("{cards}GW 2 50 0 0 0 {x} 0 {z} .001\n");
        cases.push(("a leg at 3 deg from fifty cards".into(), leg, false));
        for n in [1, 3, 12] {
            let stub = format!("GW 1 20 0 0 0 0 0 10 .05\nGW 2 {n} 0 0 10 .015 0 9.974 .001\n");
            cases.push((format!("a stub inside a mast, {n}"), stub, true));
        }
        for (what, cards, on_top) in cases {
            let deck = parsed(&format!(
                "CE\n{cards}GE 0\nEX 0 1 5 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n"
            ));
            for built in [build_geometry(&deck), build_deck_geometry(&deck)] {
                match built {
                    Ok(_) => assert!(!on_top, "{what}: solved"),
                    Err(GeometryError::OverlappingSegments { .. }) => {
                        assert!(on_top, "{what}: refused");
                    }
                    Err(e) => panic!("{what}: {e}"),
                }
            }
        }
    }

    /// FND-537: a curve drawn twice with two meshes, whose chords are not parallel, is
    /// still one conductor drawn twice.
    #[test]
    fn a_curve_drawn_twice_is_refused_whatever_the_two_meshes() {
        for (first, second) in [
            ("GA 1 20 .5 0 180 .01", "GA 2 40 .5 0 180 .01"),
            ("GA 1 20 .5 0 180 .03", "GA 2 30 .5 0 180 .03"),
            (
                "GH 1 40 .2 .6 .3 .3 .3 .3 .01",
                "GH 2 60 .2 .6 .3 .3 .3 .3 .01",
            ),
        ] {
            let deck = parsed(&format!(
                "CE\n{first}\n{second}\nGE 0\nEX 0 1 5 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n"
            ));
            let built = build_deck_geometry(&deck);
            assert!(
                matches!(built, Err(GeometryError::OverlappingSegments { .. })),
                "{first} / {second}: {built:?}"
            );
        }
    }

    /// FND-537: two nodes that are not joined and that the solvers would take for one are
    /// refused by name; the same antenna a hundred times larger, and a joint, are not.
    #[test]
    fn ends_too_near_to_tell_apart_are_refused_by_name() {
        let vee = |scale: f64, n: u32| {
            let l = 3e-4 * scale;
            let (s, c) = 5.0_f64.to_radians().sin_cos();
            parsed(&format!(
                "CE\nGW 1 {n} 0 0 0 {l:e} 0 0 {:e}\nGW 2 {n} 0 0 0 {:e} 0 {:e} {:e}\n\
                 GE 0\nEX 0 1 2 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n",
                1e-6 * scale,
                l * c,
                l * s,
                1e-6 * scale
            ))
        };
        for built in [
            build_geometry(&vee(1.0, 33)),
            build_deck_geometry(&vee(1.0, 33)),
        ] {
            let msg = built.unwrap_err().to_string();
            assert!(
                msg.contains("segment 1 of tag 1 and segment 1 of tag 2 have ends 7.931e-7 m"),
                "{msg}"
            );
        }
        for (scale, n) in [(100.0, 33), (1.0, 11)] {
            assert!(build_deck_geometry(&vee(scale, n)).is_ok(), "{scale} {n}");
        }
    }

    /// FND-517: one radius is within a micrometre and within 1 %, either way round. From
    /// 0.1 mm up the micrometre decides, as it always did.
    #[test]
    fn one_radius_is_within_a_micrometre_and_within_one_per_cent() {
        for (a, b, same) in [
            (1e-3, 1e-3, true),
            (1e-3, 1.000999e-3, true),
            (1e-3, 1.001001e-3, false),
            (1e-4, 1.00999e-4, true),
            (1e-4, 1.01001e-4, false),
            (5e-5, 5.0499e-5, true),
            (5e-5, 5.0501e-5, false),
            (1e-7, 5e-7, false),
        ] {
            assert_eq!(
                (same_radius(a, b), same_radius(b, a)),
                (same, same),
                "{a} {b}"
            );
        }
    }

    /// Every question whether a wire goes on past a radius step has [`same_radius`]'s answer:
    /// the merge, the straight runs (also where a closed gap tilts the segment beside it)
    /// and the linear basis's path. A deck is solved unmerged where two of them differ.
    #[test]
    fn a_step_on_thin_wire_ends_the_straight_wire_for_every_rule() {
        let wire = |second: f64, gap: f64| {
            build_deck_geometry(&parsed(&format!(
                "CE\nGW 1 5 0 0 0 0 0 .005 1e-7\nGW 2 1 0 {gap:e} .005 0 0 .006 {second:e}\n\
                 GW 3 4 0 0 .006 0 0 .01 {second:e}\nGW 4 5 0 0 .006 .005 0 .006 1e-7\n\
                 GE 0\nEX 0 1 3 0 1 0\nFR 0 1 0 0 3000 0\nEN\n"
            )))
            .unwrap()
        };
        for (second, one) in [
            (1e-7, true),
            (1.005e-7, true),
            (1.02e-7, false),
            (5e-7, false),
        ] {
            let segs = wire(second, 0.0);
            assert_eq!(continues_straight(&segs[4], &segs[5]), one, "{second}");
            // 0.8 µm off line is closed at the joint, which tilts the piece from there to the
            // stem (tag 4): between two joints there is nothing to spread it over.
            for gap in [0.0, 8e-7] {
                let segs = wire(second, gap);
                let runs = StraightRuns::of(&segs).runs.len() - 1;
                assert_eq!(runs == 1, one, "{second} {gap}: {runs}");
            }
            let changes = crate::hallen_linear::radius_changes(&segs, &(0..10).collect::<Vec<_>>());
            assert_eq!(!changes, one, "{second}");
        }
    }

    /// FND-549: the solve reads every step of a taper of 21 pieces, 1.12:1 in steps of 0.6 %,
    /// and the drawing is one straight wire to what judges it as drawn. Its two halves count
    /// by themselves on either side of a stem, whose own radius is not theirs.
    #[test]
    fn a_taper_is_many_wires_to_the_solve_and_one_as_drawn() {
        let build = |from: f64, to: f64, more: &str| {
            build_geometry(&parsed(&format!(
                "CE\nGW 1 21 0 0 0 0 0 2.1 0\nGC 0 0 1 {from:e} {to:e}\n{more}GE 0\n\
                 EX 0 1 11 0 1 0\nFR 0 1 0 0 70 0\nEN\n"
            )))
            .unwrap()
        };
        let count = |segs: &[Segment]| segs.iter().filter(|s| s.tapered).count();
        let plain = build(1e-4, 1.009e-4, "");
        assert_eq!(
            (count(&plain), merge_collinear_wire_endpoints(&plain).len()),
            (0, 1)
        );
        let segs = build(1e-4, 1.12e-4, "");
        assert_eq!(count(&segs), segs.len());
        assert_eq!(merge_collinear_wire_endpoints(&segs).len(), 21);
        assert_eq!(StraightRuns::of(&segs).runs.len(), 1);
        assert_eq!(merge_wires(&segs, drawn_straight).len(), 1);
        // A stem in the middle: 1.015:1 in all, under 1 % on either side.
        let stem = "GW 2 5 0 0 1 .5 0 1 3e-4\n";
        assert_eq!(count(&build(1e-4, 1.015e-4, stem)), 0);
        assert_eq!(count(&build(1e-4, 1.015e-4, "")), 3 * 21);
        // The path route asks the same: it leaves such a wire to the graph.
        let changes = |segs: &[Segment]| {
            crate::hallen_linear::radius_changes(segs, &(0..segs.len()).collect::<Vec<_>>())
        };
        assert_eq!((changes(&plain), changes(&segs)), (false, true));
        // Round a corner, 0.8 % on either side of it: one wire, and a taper.
        let round = "GW 2 21 0 0 2.1 2.1 0 2.1 0\nGC 0 0 1 1.008e-4 1.016e-4\n";
        let bent = build(1e-4, 1.008e-4, round);
        assert_eq!(count(&bent), bent.len());
    }

    /// FND-549: how coarse the mesh is beside a free end is read off the drawing, so a taper
    /// of small steps in radius hides no long piece from it.
    #[test]
    fn a_taper_in_radius_hides_no_coarse_piece_beside_a_free_end() {
        // One card, and a wire a piece.
        let ends = |to: f64, apiece: bool| {
            let mut cards = format!("GW 1 4 0 0 0 0 0 10 0\nGC 0 0 8 1e-4 {to:e}\n");
            if apiece {
                cards.clear();
                let mut z = 0.0;
                for i in 0..4 {
                    let next = z + 10.0 * 8f64.powi(i) / 585.0;
                    let r = 1e-4 * (to / 1e-4).powf(f64::from(i) / 3.0);
                    cards += &format!("GW 1 1 0 0 {z:e} 0 0 {next:e} {r:e}\n");
                    z = next;
                }
            }
            let deck = format!("CE\n{cards}GE 0\nEX 0 1 3 0 1 0\nFR 0 1 0 0 14 0\nEN\n");
            let segs = build_deck_geometry(&parsed(&deck)).unwrap();
            assert_eq!(segs[0].tapered, to > 1.01e-4);
            let ends = short_free_ends(&segs, false, 21.4);
            ends.iter().map(|e| (e.end, e.seg)).collect::<Vec<_>>()
        };
        let plain = ends(1e-4, false);
        assert!(!plain.is_empty());
        for apiece in [false, true] {
            assert_eq!(ends(1.025e-4, apiece), plain, "{apiece}");
        }
    }

    /// FND-543: every two ends at or under the tolerance that are not joined are refused,
    /// by both geometries: a joint left open, one segment's own ends, an end and its image.
    /// Just over the tolerance, and where NEC joins, nothing is.
    #[test]
    fn no_two_points_the_solvers_take_for_one_are_solved() {
        let bend = |n: u32, gap: f64| {
            format!(
                "GW 1 {n} .3 0 0 0 0 0 1e-4\nGW 2 {n} 0 {gap:e} 0 0 .3 0 1e-4\nGE 0\n\
                 EX 0 1 5 0 1 0\nFR 0 1 0 0 250 0\n"
            )
        };
        let wire = |piece: f64| {
            format!(
                "GW 1 11 0 0 0 {:e} 0 0 1e-9\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 1e6 0\n",
                11.0 * piece
            )
        };
        let foot = |z: f64, ge: i32, gn: &str| {
            format!(
                "GW 1 100 0 0 {z:e} 0 0 .02 1e-6\nGE {ge}\n{gn}\nEX 0 1 50 0 1 0\n\
                 FR 0 1 0 0 3000 0\n"
            )
        };
        let mast = |cards: String| format!("GW 2 20 .01 0 0 .01 0 .02 1e-6\n{cards}");
        // The snap lengthens the first leg by 0.9 µm, and its band with it, past the
        // 1.0005 µm (as NEC adds it) that kept its corner open.
        let hairline = "GW 1 10 -.0110009 0 0 -.0010009 0 0 1e-5\n\
                        GW 2 10 5.0025e-7 .01100140025 0 5.0025e-7 .00100140025 0 1e-5\n\
                        GW 3 1 -.001 0 0 0 0 0 1e-5\n\
                        GW 4 1 5.0025e-7 .00100050025 0 5.0025e-7 5.0025e-7 0 1e-5\n\
                        GE 0\nEX 0 1 5 0 1 0\nFR 0 1 0 0 3000 0\n"
            .to_string();
        let own = "segment 1 of tag 1 is";
        let image = "an end of segment 1 of tag 1 is";
        let (pec, finite) = ("GN 1", "GN 2 0 0 0 13 .005");
        for (cards, said) in [
            (bend(600, 6e-7), Some("have ends 6.000e-7 m apart")),
            (bend(600, 1e-6), Some("have ends 1.000e-6 m apart")),
            (bend(600, 1.001e-6), None),
            // Within a thousandth of the segment: one point, as in NEC.
            (bend(600, 4e-7), None),
            (bend(60, 6e-7), None),
            (wire(1e-7), Some(own)),
            (wire(9.99e-7), Some(own)),
            (wire(1.001e-6), None),
            (wire(1.4e-6), None),
            (hairline, Some("have ends 7.07")),
            (mast(foot(4e-7, 1, pec)), Some(image)),
            (mast(foot(5e-7, 1, pec)), Some(image)),
            // The mast drawn from the top down.
            (
                format!("GW 2 20 .01 0 .02 .01 0 0 1e-6\n{}", foot(4e-7, 1, pec)),
                Some(image),
            ),
            (mast(foot(5.01e-7, 1, pec)), None),
            (mast(foot(1e-7, 1, pec)), None),
            // No wire on the ground: an open end, and solved as one.
            (foot(4e-7, 1, pec), None),
            (foot(4e-7, 0, pec), None),
            (foot(4e-7, 1, finite), None),
            (mast(foot(4e-7, 0, "GN -1")), None),
        ] {
            let deck = parsed(&format!("CE\n{cards}EN\n"));
            for built in [build_geometry(&deck), build_deck_geometry(&deck)] {
                match (said, built) {
                    (None, Ok(_)) => {}
                    (Some(said), Err(e)) => {
                        let e = e.to_string();
                        assert!(e.contains(said), "{cards}: {e}");
                    }
                    (_, built) => panic!("{cards}: {built:?}"),
                }
            }
        }
        // Both ends of one segment exactly the tolerance apart, whatever a card rounds to.
        let mut one = build_deck_geometry(&parsed(&format!("CE\n{}EN\n", wire(1.4e-6)))).unwrap();
        one.truncate(1);
        for (length, refused) in [(1e-6, true), (1.0000001e-6, false)] {
            (one[0].start, one[0].end) = ([0.0; 3], [length, 0.0, 0.0]);
            one[0].rederive_from_ends();
            assert_eq!(indistinct_ends(&one, false).is_some(), refused, "{length}");
        }
    }

    #[test]
    fn wires_that_only_meet_or_run_beside_each_other_are_not_overlaps() {
        let cases = [
            (
                "a parallel wire 10 mm away",
                "GW 2 11 0.01 0 -2.64 0.01 0 2.64 .001",
            ),
            // Surfaces touching or just clear: a thin-wire validity question, not
            // this refusal. Pinned either side of the two radii, not on them.
            (
                "axes 2.001 mm apart",
                "GW 2 11 0.002001 0 -2.64 0.002001 0 2.64 .001",
            ),
            ("a T onto the dipole's interior", "GW 2 5 0 0 0 2 0 0 .001"),
            (
                "a crossing at right angles",
                "GW 2 5 -1 0 0.24 1 0 0.24 .001",
            ),
            (
                "a wire carrying on from the top",
                "GW 2 5 0 0 2.64 0 0 4 .001",
            ),
            // Near the axis at one end of the overlap only: it leaves the
            // dipole's interior at 30°, unconnected, as in nec2c.
            (
                "a wire leaving the interior at 30°",
                "GW 2 5 0 0 0 1 0 1.732 .001",
            ),
        ];
        for (name, second) in cases {
            assert_eq!(overlap_of(&with_dipole(second)), None, "{name}");
        }
        assert!(
            overlap_of(&with_dipole(
                "GW 2 11 0.001999 0 -2.64 0.001999 0 2.64 .001"
            ))
            .is_some(),
            "axes 1.999 mm apart overlap"
        );
        // A second wire starting 0.1 mm back inside the first's end: within the
        // junction band, so the snap joins them end to end first (FND-246).
        let touch = parsed("CE\nGW 1 5 0 0 -2.64 0 0 0 .001\nGW 2 5 0 0 -0.0001 0 0 2.64 .001\nGE 0\nEX 0 1 5 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n");
        assert_eq!(overlap_of(&touch), None);
    }

    /// Tag 0 names an absolute segment number, as nec2c's `isegno` reads it
    /// (FND-282): on `GW 1 21` + `GW 2 21`, `(0, 32)` is tag 2's 11th; with a wire
    /// tagged 0 present it is still the 11th segment built, not the tag-0 wire's.
    /// The range resolver reads `LD`/`PT` selections the same way.
    #[test]
    fn tag_zero_names_an_absolute_segment() {
        let two =
            parsed("CE\nGW 1 21 0 0 -2.5 0 0 2.5 .001\nGW 2 21 1 0 -2.5 1 0 2.5 .001\nGE 0\nEN\n");
        let segs = build_deck_geometry(&two).unwrap();
        assert_eq!(
            find_deck_segment(&segs, 0, 32),
            find_deck_segment(&segs, 2, 11)
        );
        assert_eq!(find_deck_segment(&segs, 0, 43), None);
        let zero =
            parsed("CE\nGW 1 21 0 0 -2.5 0 0 2.5 .001\nGW 0 21 1 0 -2.5 1 0 2.5 .001\nGE 0\nEN\n");
        let segs0 = build_deck_geometry(&zero).unwrap();
        assert_eq!(find_deck_segment(&segs0, 0, 11), Some(10));
        assert_eq!(segs0[10].tag, 1, "absolute 11 is on the first wire");
        assert_eq!(find_deck_segment(&segs0, 0, 32), Some(31));
        assert_eq!(segs0[31].tag, 0);
        // Ranges: a tag's own numbering, or absolute with tag 0; `0 0 0` is all.
        let sel = |tag, first, last| -> Vec<u32> {
            segs.iter()
                .filter(|s| deck_segment_in_range(s, tag, first, last))
                .map(|s| s.abs_index)
                .collect()
        };
        assert_eq!(sel(2, 1, 3), [22, 23, 24]);
        assert_eq!(sel(2, 11, 0), [32]);
        assert_eq!(sel(2, 0, 5), (22..=42).collect::<Vec<_>>(), "last unread");
        assert_eq!(sel(0, 20, 24), [20, 21, 22, 23, 24]);
        assert_eq!(sel(0, 32, 0), [32]);
        assert_eq!(sel(0, 0, 0), (1..=42).collect::<Vec<_>>());
        // `0 0 k` reads as "all" here; `ld_card_problem` refuses the card.
        assert_eq!(sel(0, 0, 5), (1..=42).collect::<Vec<_>>());
        // A refined deck: flanks are never selected, the centre stands for the
        // deck segment, and the absolute range crosses the wires.
        let refined = build_geometry(&two).unwrap();
        let abs: Vec<u32> = refined
            .iter()
            .filter(|s| deck_segment_in_range(s, 0, 21, 22))
            .map(|s| s.abs_index)
            .collect();
        assert_eq!(abs, [21, 22]);
        assert!(refined
            .iter()
            .filter(|s| !s.is_deck_segment())
            .all(|f| !deck_segment_in_range(f, 0, 0, 0)));
    }

    /// The missing-reference message says what tag 0 means (FND-282).
    #[test]
    fn a_missing_tag_zero_reference_is_explained() {
        let segs =
            build_deck_geometry(&parsed("CE\nGW 1 21 0 0 -2.5 0 0 2.5 .001\nGE 0\nEN\n")).unwrap();
        let m = missing_reference("EX", 0, 32, &segs);
        assert!(
            m.contains("no segment numbered 32") && m.contains("the deck has 21"),
            "{m}"
        );
        let m = missing_reference("TL 0 0 2 11", 0, 0, &segs);
        assert!(m.contains("segment 0 names none"), "{m}");
        assert_eq!(
            missing_reference("EX", 3, 4, &segs),
            "EX: no segment with tag 3, index 4"
        );
    }
}

/// FND-335: the wire ordinal is the unit of a wire, whatever the tags say.
#[cfg(test)]
mod wire_ordinal_tests {
    use super::*;

    /// The deck's own segments (not Hallén's refined free ends), so counts and
    /// ranges are the cards'.
    fn built(text: &str) -> Vec<Segment> {
        let deck = nec_parser::parse(text).expect("parses").deck;
        build_deck_geometry(&deck).expect("geometry")
    }

    /// The same deck as the Hallén solve builds it: free ends refined, a wire
    /// ordinal inherited by every third.
    fn refined(text: &str) -> Vec<Segment> {
        let deck = nec_parser::parse(text).expect("parses").deck;
        build_geometry(&deck).expect("geometry")
    }

    /// The invariant every consumer of the wire list leans on, checked over built
    /// and doubled geometry: ordinals never go down along the list, each value is
    /// ONE contiguous run, and the segments of a run chain end to start. It reads
    /// every site that makes a wire — `GW`, `GC`, `GA`, `GH`, and each copy a `GM`,
    /// `GR` or `GX` makes — and the image offset, so a copy that kept its original's
    /// ordinal, or an image that collided with its original, fails here.
    fn assert_wire_runs(segs: &[Segment], what: &str) {
        let mut seen: Vec<u32> = Vec::new();
        for (i, s) in segs.iter().enumerate() {
            if i > 0 && segs[i - 1].wire == s.wire {
                let gap: f64 = (0..3)
                    .map(|k| (segs[i - 1].end[k] - s.start[k]).powi(2))
                    .sum::<f64>()
                    .sqrt();
                assert!(
                    gap < 1e-9,
                    "{what}: segments {} and {i} share wire {} but do not chain",
                    i - 1,
                    s.wire
                );
            } else {
                assert!(
                    !seen.contains(&s.wire),
                    "{what}: wire {} is not one contiguous run (segment {i})",
                    s.wire
                );
                if let Some(&last) = seen.last() {
                    assert!(s.wire > last, "{what}: ordinals go down at segment {i}");
                }
                seen.push(s.wire);
            }
        }
    }

    const DECKS: [(&str, &str); 9] = [
        (
            "GW + GR 0 4 (one wire copied: copy k starts where copy k-1 ends)",
            "GW 1 5 1 -1 0 1 1 0 0.001\nGR 0 4\nGE 0\nEX 0 1 3 0 1 0\nEN\n",
        ),
        (
            "a multi-wire GR",
            "GW 1 5 1 -1 0 1 1 0 0.001\nGW 2 5 1 1 0 -1 1 0 0.001\nGR 1 2\nGE 0\nEX 0 1 3 0 1 0\nEN\n",
        ),
        (
            "GX on a multi-wire structure",
            "GW 1 5 1 1 1 2 1 1 0.001\nGW 2 5 2 1 1 2 1 2 0.001\nGX 1 100\nGE 0\nEX 0 1 3 0 1 0\nEN\n",
        ),
        (
            "GM copies of a suffix",
            "GW 1 5 0 0 1 0 0 2 0.001\nGW 2 5 0 0 2 1 0 2 0.001\nGM 0 3 0 0 0 0 0 1 1 0\nGE 0\nEX 0 1 3 0 1 0\nEN\n",
        ),
        (
            "an in-place GM moves, it does not copy",
            "GW 1 5 0 0 1 0 0 2 0.001\nGW 2 5 0 0 2 1 0 2 0.001\nGM 0 0 0 0 90 0 0 0 0 0\nGE 0\nEX 0 1 3 0 1 0\nEN\n",
        ),
        (
            "a GC taper is one wire",
            "GW 1 21 0 0 -2.5 0 0 2.5 0\nGC 0 0 1 0.0005 0.002\nGE 0\nEX 0 1 11 0 1 0\nEN\n",
        ),
        (
            "GA then GW on one tag",
            "GA 1 8 1.0 0 90 0.001\nGW 1 5 0 0 1 0 0 2 0.001\nGE 0\nEX 0 1 3 0 1 0\nEN\n",
        ),
        (
            "a deck on one tag",
            "GW 1 5 0 0 0 0 0 1 0.001\nGW 1 5 0 0 1 0 0 2 0.001\nGE 0\nEX 0 1 3 0 1 0\nEN\n",
        ),
        (
            "all tags 0",
            "GW 0 5 0 0 0 0 0 1 0.001\nGW 0 5 0 0 1 1 0 1 0.001\nGE 0\nEX 0 0 3 0 1 0\nEN\n",
        ),
    ];

    #[test]
    fn wire_ordinals_are_contiguous_runs() {
        for (what, text) in DECKS {
            assert_wire_runs(&built(text), what);
            assert_wire_runs(&refined(text), what);
        }
    }

    #[test]
    fn the_image_of_a_wire_is_its_own_wire() {
        // A delta loop on its apex over a ground, every wire tag 0: the image tag
        // `tag + max_tag` is 0 again, and only the ordinal tells the image from the
        // original where they meet.
        let text = "GW 0 11 0 0 0 -1.25 0 2.165 0.001\nGW 0 11 -1.25 0 2.165 1.25 0 2.165 0.001\n\
                    GW 0 11 1.25 0 2.165 0 0 0 0.001\nGE 1\nGN 1\nEX 0 0 17 0 1 0\nEN\n";
        let deck = nec_parser::parse(text).expect("parses").deck;
        let segs = build_geometry(&deck).expect("geometry");
        assert_eq!(wire_endpoints_from_segs(&segs).len(), 3);
        let (doubled, n) =
            crate::ground_contact::pec_ground_contact(&deck, &segs, &ground_model_from_deck(&deck))
                .expect("contact")
                .map(|img| (img.segs, img.n_orig))
                .expect("a ground contact");
        assert_eq!(n, segs.len());
        assert_wire_runs(&doubled, "the doubled structure");
        assert_eq!(wire_endpoints_from_segs(&doubled).len(), 6);
    }

    #[test]
    fn one_tag_decks_get_the_wire_list_of_their_distinct_tag_renumbering() {
        let steps = |tags: [u32; 3]| {
            format!(
                "GW {} 5 0 -2.5 0 0 -1.25 0 0.003\nGW {} 10 0 -1.25 0 0 1.25 0 0.006\n\
                 GW {} 5 0 1.25 0 0 2.5 0 0.003\nGE 0\nEN\n",
                tags[0], tags[1], tags[2]
            )
        };
        let want = wire_endpoints_from_segs(&built(&steps([1, 2, 3])));
        assert_eq!(want, vec![(0, 4), (5, 14), (15, 19)]);
        for tags in [[1, 1, 1], [0, 0, 0], [1, 1, 2], [1, 2, 1]] {
            assert_eq!(
                wire_endpoints_from_segs(&built(&steps(tags))),
                want,
                "tags {tags:?}"
            );
        }
        // `GW` + `GR 0 4`: four sides, however the copies are tagged.
        for gr in ["GR 0 4", "GR 1 4"] {
            let sq = format!("GW 1 11 1 -1 0 1 1 0 0.001\n{gr}\nGE 0\nEN\n");
            assert_eq!(
                wire_endpoints_from_segs(&built(&sq)),
                vec![(0, 10), (11, 21), (22, 32), (33, 43)],
                "{gr}"
            );
        }
        // A `GC` taper stays one wire.
        let taper = "GW 1 21 0 0 -2.5 0 0 2.5 0\nGC 0 0 1 0.0005 0.002\nGE 0\nEN\n";
        assert_eq!(wire_endpoints_from_segs(&built(taper)), vec![(0, 20)]);
    }

    /// The gap test stays as a guard for segments built by hand: one ordinal does
    /// not weld two runs that do not touch (FND-135).
    #[test]
    fn a_gap_still_breaks_a_hand_built_wire() {
        let mut segs = built("GW 1 4 0 0 0 0 0 1 0.001\nGE 0\nEN\n");
        for s in segs.iter_mut().skip(2) {
            for k in 0..3 {
                s.start[k] += 5.0;
                s.end[k] += 5.0;
            }
        }
        assert_eq!(wire_endpoints_from_segs(&segs), vec![(0, 1), (2, 3)]);
    }
}

#[cfg(test)]
mod coarse_mesh_tests {
    use super::{build_deck_geometry, build_geometry, coarse_segments};

    /// λ at 14 MHz, m.
    const LAM14: f64 = 21.413747;

    fn deck(body: &str) -> nec_model::deck::NecDeck {
        nec_parser::parse(&format!("CE\n{body}GE 0\nFR 0 1 0 0 14 0\nEN\n"))
            .expect("parses")
            .deck
    }

    /// FND-504: a λ/2 dipole of 9 segments is coarse in all 9, of 11 in none.
    #[test]
    fn a_dipole_of_nine_is_coarse_and_of_eleven_is_not() {
        let nine = build_deck_geometry(&deck("GW 1 9 0 0 -5.353437 0 0 5.353437 0.001\n"))
            .expect("builds");
        let c = coarse_segments(&nine, LAM14).expect("coarse");
        assert_eq!((c.longest, c.count), (0, 9));
        assert!((c.length_lambda - 1.0 / 18.0).abs() < 1e-6, "{c:?}");
        let eleven = build_deck_geometry(&deck("GW 1 11 0 0 -5.353437 0 0 5.353437 0.001\n"))
            .expect("builds");
        assert_eq!(coarse_segments(&eleven, LAM14), None);
    }

    /// Ties go to the first in deck order; only the coarse ones are counted.
    #[test]
    fn the_longest_is_the_first_of_equals() {
        let segs = build_deck_geometry(&deck(
            "GW 1 21 0 0 -5 0 0 0 0.001\nGW 2 1 0 0 0 0 0 2 0.001\nGW 3 1 0 0 2 0 0 4 0.001\n",
        ))
        .expect("builds");
        let c = coarse_segments(&segs, LAM14).expect("coarse");
        assert_eq!((c.longest, c.count), (21, 2), "{c:?}");
    }

    /// Why the rule reads the deck's mesh: the Hallén geometry cuts a coarse
    /// free-end segment in three and so hides it.
    #[test]
    fn the_hallen_geometry_hides_a_coarse_end_segment() {
        let d = deck(
            "GW 1 1 0 0 -5.353437 0 0 -4.068612 0.001\nGW 2 21 0 0 -4.068612 0 0 5.353437 0.001\n",
        );
        let own = build_deck_geometry(&d).expect("builds");
        let c = coarse_segments(&own, LAM14).expect("coarse");
        assert_eq!((c.longest, c.count), (0, 1));
        assert_eq!(
            coarse_segments(&build_geometry(&d).expect("builds"), LAM14),
            None
        );
    }
}
