// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Excitation vector builder.
//!
//! Converts `EX` cards from the parsed deck into a complex right-hand-side
//! vector V, where V[i] is the impressed voltage on segment i (0 elsewhere).
//!
//! Only excitation type 0 (series voltage source) is implemented in Phase 1.

use num_complex::Complex64;

use nec_model::card::{Card, ExCard, FeedpointRole};
use nec_model::deck::NecDeck;

use crate::geometry::{merge_collinear_wire_endpoints, ConductorPath, Segment};

use crate::constants::{C0, ETA0};

/// Every `EX` card that names a feedpoint, in deck order, with what kind it is.
///
/// The single answer to "which `EX` is the feedpoint" (FND-031). Seven call sites
/// used to decide this for themselves with five different filters, and the
/// differences were load-bearing: the worker refused a type-5 deck it had already
/// solved, while the GUI and the Python bindings would report a plane wave's
/// NTHETA/NPHI as a feedpoint tag and segment.
///
/// Plane waves and unrecognised types are excluded — a plane wave has no
/// feedpoint at all, and an unknown type never reaches a reporting caller because
/// [`build_excitation`] rejects it first. What *is* included is deliberately both
/// classes of driven source, because callers differ on which they can price: the
/// CLI reports a current-source feedpoint as `Z = V_port / i0`, and a caller that
/// filtered on "voltage source" alone would silently delete a corpus-pinned row.
/// Callers match on the role rather than re-deriving it.
pub fn feedpoints(deck: &NecDeck) -> impl Iterator<Item = (&ExCard, FeedpointRole)> + '_ {
    deck.cards.iter().filter_map(|card| {
        let Card::Ex(ex) = card else { return None };
        match ex.kind().feedpoint_role() {
            role @ (FeedpointRole::DeltaGap | FeedpointRole::CurrentSource) => Some((ex, role)),
            FeedpointRole::PlaneWave | FeedpointRole::Unknown => None,
        }
    })
}

/// The first delta-gap feedpoint, for callers that report a single impedance and
/// cannot price a current source.
///
/// The worker, the GUI, the Python bindings and the CLI's distributed diagnostic
/// all want exactly this. Sharing it is what makes the diagnostic's tag/segment
/// agree with the impedance's *by construction* rather than by a comment asking
/// two files to be kept in step.
pub fn first_delta_gap_feedpoint(deck: &NecDeck) -> Option<&ExCard> {
    feedpoints(deck)
        .find(|(_, role)| *role == FeedpointRole::DeltaGap)
        .map(|(ex, _)| ex)
}

/// How many feedpoints the deck has, when that is more than one.
///
/// The refusal predicate for a route that reports a single feedpoint impedance
/// per frequency — today the distributed worker, whose wire protocol carries one
/// (FND-304). Such a route given a two-source deck used to price the first and
/// say nothing, in text and in JSON, while the local run printed both rows. The
/// count is [`driven_segments`]'s — one per driven segment, the rows the local
/// report and its JSON `feedpoints` array carry — so "how many" has one answer:
/// two `EX` cards on one segment are one feedpoint (FND-305), and counting cards
/// here refused a deck the JSON reports with one row. `None` for zero or one, and
/// for a deck whose cards do not resolve, which the solve refuses by name.
pub fn more_than_one_feedpoint(deck: &NecDeck, segs: &[Segment]) -> Option<usize> {
    let n = driven_segments(deck, segs).map_or(0, |d| d.len());
    (n > 1).then_some(n)
}

/// What drives one segment, by NEC-2's rule (FND-305): the last type-0 card on it,
/// plus every type-5 card on it; an earlier type-0 card on the segment is
/// *overridden* and drives nothing.
///
/// That is nec2c 1.3.1's `etmns` (`matrix.c:743-759`): every `EX 0` card
/// **assigns** `e[is] = −V/(Δl·λ)`, so only the last naming a segment survives,
/// and then every `EX 5` card **adds** into `e[]` through `qdsrc`. Measured: two
/// type-0 cards (1 V, then 0.5 V) give a CURRENTS block identical to the 0.5 V
/// card's alone, while `EX 0` + `EX 5` and `EX 5` + `EX 5` superpose. fnec summed
/// every card, so that deck was solved at 1.5 V — three times nec2c's current and
/// power, with the same impedance, which is why Z alone never showed it.
#[derive(Debug, Clone, PartialEq)]
pub struct DrivenSegment<'a> {
    /// The global segment index the cards resolve to.
    pub idx: usize,
    /// [`FeedpointRole::DeltaGap`] or [`FeedpointRole::CurrentSource`].
    pub role: FeedpointRole,
    /// The effective drive: the applied voltage for a delta gap (the last type-0
    /// card's plus every type-5 card's), the impressed current for a current source.
    pub volts: Complex64,
    /// The cards that drive the segment, in deck order. Never empty.
    pub cards: Vec<&'a ExCard>,
    /// Every type-0 card that drives nothing, each with the last type-0 card on the
    /// segment — the one NEC-2 applies instead. Deck order.
    pub overridden: Vec<(&'a ExCard, &'a ExCard)>,
}

/// Every driven segment of a deck, in the deck order of each segment's first card
/// — [`driven_segments`]'s answer, with the views the solvers and reports read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DrivenSegments<'a> {
    pub segments: Vec<DrivenSegment<'a>>,
}

impl<'a> DrivenSegments<'a> {
    pub fn iter(&self) -> std::slice::Iter<'_, DrivenSegment<'a>> {
        self.segments.iter()
    }

    pub fn len(&self) -> usize {
        self.segments.len()
    }

    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    /// The EFIE voltage vector: `V/Δl` at every delta-gap segment, zero elsewhere —
    /// what [`build_excitation`] returns. A series voltage source of `V` over a
    /// segment of length `Δl` impresses a tangential field `E = V/Δl` at its
    /// midpoint.
    pub fn voltage_vector(&self, segs: &[Segment]) -> Vec<Complex64> {
        let mut v = vec![Complex64::new(0.0, 0.0); segs.len()];
        for d in self.delta_gaps() {
            v[d.idx] = d.volts / segs[d.idx].length;
        }
        v
    }

    /// The delta-gap sources as `(index into segs, volts)`, one per segment, in
    /// deck order — what every Hallén right-hand side superposes.
    pub fn sources(&self) -> Vec<(usize, Complex64)> {
        self.delta_gaps().map(|d| (d.idx, d.volts)).collect()
    }

    /// Every overridden card, with its segment and the card applied instead.
    pub fn overridden(
        &self,
    ) -> impl Iterator<Item = (&DrivenSegment<'a>, &'a ExCard, &'a ExCard)> + '_ {
        self.segments
            .iter()
            .flat_map(|d| d.overridden.iter().map(move |&(lost, won)| (d, lost, won)))
    }

    fn delta_gaps(&self) -> impl Iterator<Item = &DrivenSegment<'a>> + '_ {
        self.segments
            .iter()
            .filter(|d| d.role == FeedpointRole::DeltaGap)
    }
}

/// What drives each segment of `deck`, by NEC-2's rule — the single owner of that
/// answer (FND-305). The voltage vector, every Hallén right-hand side, the MPIE's
/// feeds, the network solve, the feedpoint rows and the input power all read it,
/// so the drive the solve applies and the drive a row is priced from cannot differ.
///
/// The cards are resolved to segments first (a tag-0 card names an absolute
/// segment, FND-282), so two spellings of one segment are one segment. Plane waves
/// drive no segment and are skipped; an unrecognised type is an error, as is a
/// driven card naming a segment the geometry lacks — for every card, not just the
/// first (FND-120). A current source is its own entry: FND-036 and FND-129 refuse
/// it beside any other driven card before a solve.
pub fn driven_segments<'a>(
    deck: &'a NecDeck,
    segs: &[Segment],
) -> Result<DrivenSegments<'a>, ExcitationError> {
    use nec_model::card::ExcitationKind;
    let resolve = |ex: &ExCard| {
        crate::find_deck_segment(segs, ex.tag, ex.segment).ok_or(ExcitationError::SegmentNotFound {
            tag: ex.tag,
            segment: ex.segment,
        })
    };
    let mut out: Vec<DrivenSegment<'a>> = Vec::new();
    for card in &deck.cards {
        let Card::Ex(ex) = card else { continue };
        // No wildcard arm: a new `ExcitationKind` must be decided here.
        let adds = match ex.kind() {
            ExcitationKind::PlaneWaveLinear
            | ExcitationKind::PlaneWaveRightElliptic
            | ExcitationKind::PlaneWaveLeftElliptic => continue,
            ExcitationKind::Unknown(_) => {
                return Err(ExcitationError::UnsupportedType {
                    ex_type: ex.excitation_type,
                    tag: ex.tag,
                    segment: ex.segment,
                    i4: ex.i4,
                })
            }
            ExcitationKind::CurrentSource => {
                let idx = resolve(ex)?;
                out.push(DrivenSegment {
                    idx,
                    role: FeedpointRole::CurrentSource,
                    volts: Complex64::new(ex.voltage_real, ex.voltage_imag),
                    cards: vec![ex],
                    overridden: Vec::new(),
                });
                continue;
            }
            // `EX 5` adds into the segment's drive (nec2c's `qdsrc`).
            ExcitationKind::VoltageSourceCurrentSlope => true,
            // `EX 0` replaces the segment's type-0 drive (an assignment).
            ExcitationKind::VoltageSource => false,
        };
        let idx = resolve(ex)?;
        let at = match out
            .iter()
            .position(|d| d.idx == idx && d.role == FeedpointRole::DeltaGap)
        {
            Some(i) => i,
            None => {
                out.push(DrivenSegment {
                    idx,
                    role: FeedpointRole::DeltaGap,
                    volts: Complex64::new(0.0, 0.0),
                    cards: Vec::new(),
                    overridden: Vec::new(),
                });
                out.len() - 1
            }
        };
        let entry = &mut out[at];
        if !adds {
            if let Some(pos) = entry
                .cards
                .iter()
                .position(|c| c.kind() == ExcitationKind::VoltageSource)
            {
                let lost = entry.cards.remove(pos);
                // The winner is the segment's LAST type-0 card, set below.
                entry.overridden.push((lost, ex));
            }
        }
        entry.cards.push(ex);
    }
    for d in &mut out {
        if d.role != FeedpointRole::DeltaGap {
            continue;
        }
        d.volts = d
            .cards
            .iter()
            .map(|c| Complex64::new(c.voltage_real, c.voltage_imag))
            .sum();
        if let Some(winner) = d
            .cards
            .iter()
            .copied()
            .find(|c| c.kind() == ExcitationKind::VoltageSource)
        {
            for pair in &mut d.overridden {
                pair.1 = winner;
            }
        }
    }
    Ok(DrivenSegments { segments: out })
}

/// What NEC-2 divides the input impedance by in its INPUT IMPEDANCE DATA table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImpedanceNorm {
    /// `F3 > 0`: every point's Z over this constant, in ohms.
    Fixed(f64),
    /// `F3 ≤ 0`: every point's Z over the largest `|Z|` of the sweep.
    Max,
}

/// An `EX` card's request for the input impedance over a sweep (FND-309):
/// which feedpoint the table follows and what it is normalized to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImpedancePrint<'a> {
    /// The card the table follows. Its row is found by the segment it resolves to
    /// ([`Self::source_abs_seg`]), never by `(tag, segment)` as written — a tag-0
    /// card's row carries its wire's tag (FND-282) — nor by its index among the
    /// cards: FEEDPOINTS has one row per driven segment, so an overridden card
    /// earlier in the deck shifts every later card's index off its row (FND-305).
    pub source: &'a ExCard,
    /// What every impedance is divided by.
    pub norm: ImpedanceNorm,
}

impl ImpedancePrint<'_> {
    /// The source's absolute segment number, from 1 — nec2c's SOURCE SEGMENT No,
    /// and the key of its FEEDPOINTS row. The source is the last type-5 card or
    /// else the last type-0 card, which no later type-0 card overrides and a
    /// type-5 card never is, so the row always exists. `None` when the card names
    /// no segment of `segs`, which the solve refuses first.
    pub fn source_abs_seg(&self, segs: &[Segment]) -> Option<usize> {
        crate::find_deck_segment(segs, self.source.tag, self.source.segment)
            .map(|i| segs[i].abs_index as usize)
    }
}

/// The input-impedance print a deck asks for, as nec2c 1.3.1 reads it, or `None`.
///
/// - **Whether, and the factor**: the LAST voltage-source card (types 0 and 5)
///   decides, each overwriting the one before (`main.c:565-568`, `:590-593`):
///   its I4 units digit 1 asks for the table, and `F3 > 0` fixes the factor,
///   otherwise it is the sweep's largest `|Z|`. Units digits 2-9 and a negative
///   F3 are refused by the parser, as NEC-2 does not define them.
/// - **Which source**: the last type-5 card, or else the last type-0 card —
///   nec2c's `zped` is overwritten by every ANTENNA INPUT PARAMETERS row, which
///   lists the type-0 sources and then the type-5 ones (`main.c:1806-1809`). That
///   need not be the card carrying the digit.
///
/// Whether the table prints also depends on the run having two or more solved
/// frequencies (nec2c prints none for `nfrq == 1`); that is the caller's to
/// decide, from the points it solved.
pub fn input_impedance_print(deck: &NecDeck) -> Option<ImpedancePrint<'_>> {
    use nec_model::card::ExcitationKind;
    let mut request: Option<&ExCard> = None;
    let mut last_type0: Option<&ExCard> = None;
    let mut last_type5: Option<&ExCard> = None;
    for (ex, _) in feedpoints(deck) {
        match ex.kind() {
            ExcitationKind::VoltageSource => {
                last_type0 = Some(ex);
                request = Some(ex);
            }
            ExcitationKind::VoltageSourceCurrentSlope => {
                last_type5 = Some(ex);
                request = Some(ex);
            }
            _ => {}
        }
    }
    let request = request?;
    if request.i4 % 10 != 1 {
        return None;
    }
    let source = last_type5.or(last_type0)?;
    let f3 = request.polarization_deg;
    let norm = if f3 > 0.0 {
        ImpedanceNorm::Fixed(f3)
    } else {
        ImpedanceNorm::Max
    };
    Some(ImpedancePrint { source, norm })
}

/// A current source's Hallén shape: `(source_shape, cos_vec, sin_vec,
/// src_global_index)`, the homogeneous columns built with the same coordinate as
/// the delta-gap RHS (FND-158).
pub type CurrentSourceShape = (Vec<Complex64>, Vec<f64>, Vec<f64>, usize);

/// Right-hand side data for Hallén's integral equation.
#[derive(Debug)]
pub struct HallenRhs {
    /// Hallén RHS vector b.
    pub rhs: Vec<Complex64>,
    /// cos(k·s_m) samples for the homogeneous-term column.
    pub cos_vec: Vec<f64>,
    /// sin(k·s_m) samples, same coordinate and sign: the second homogeneous
    /// solution of Hallén's equation along a conductor (FND-158).
    pub sin_vec: Vec<f64>,
}

/// Error from the excitation builder.
#[derive(Debug, Clone, PartialEq)]
pub enum ExcitationError {
    /// An EX card referenced a (tag, segment) pair not present in the geometry.
    SegmentNotFound { tag: u32, segment: u32 },
    /// An EX card uses an excitation type not yet supported.
    UnsupportedType {
        ex_type: u32,
        tag: u32,
        segment: u32,
        i4: u32,
    },
}

impl std::fmt::Display for ExcitationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExcitationError::SegmentNotFound { tag, segment } => f.write_str(
                &crate::geometry::missing_reference_text("EX", *tag, *segment, None),
            ),
            ExcitationError::UnsupportedType {
                ex_type,
                tag,
                segment,
                i4,
            } => {
                // Name the NEC2 category so real 4nec2 decks get an accurate
                // diagnostic. The "is not yet supported" substring is a stable
                // contract asserted by the corpus and ex_cards tests.
                let kind = nec_model::card::ExcitationKind::from_type(*ex_type);
                write!(
                    f,
                    "EX: {} (I1={ex_type}, tag {tag}, segment {segment}, I4={i4}) is not yet supported",
                    kind.describe()
                )
            }
        }
    }
}

impl std::error::Error for ExcitationError {}

/// Build the complex excitation (RHS) vector V from `EX` cards in `deck`.
///
/// `segs` is the flat segment list produced by [`crate::geometry::build_geometry`].
/// The returned vector has length `segs.len()`. Each segment carries the drive
/// [`driven_segments`] gives it: two `EX 0` cards on one segment drive it with the
/// last card's voltage, not their sum (FND-305).
pub fn build_excitation(
    deck: &NecDeck,
    segs: &[Segment],
) -> Result<Vec<Complex64>, ExcitationError> {
    Ok(driven_segments(deck, segs)?.voltage_vector(segs))
}

/// Scale a wire-voltage excitation vector for NEC-2 style pulse EFIE solves.
///
/// NEC-2 applies impressed voltage sources as E = -V/(dl*lambda) in the
/// matrix RHS for wire equations. `build_excitation()` provides the V/dl part;
/// this helper applies the 1/lambda factor.
pub fn scale_excitation_for_pulse_rhs(v: &[Complex64], freq_hz: f64) -> Vec<Complex64> {
    let lambda = C0 / freq_hz;
    v.iter().map(|vi| -*vi / lambda).collect()
}

/// Build Hallén RHS data (b and cos(k·s)) for the current geometry.
///
/// For the **driven wire** (the one containing the first type-0 EX source):
/// - `s` is measured along the wire's axis with s=0 at the feed segment midpoint.
/// - `b_m = -j * (2π/η₀) * V_source * sin(k * |s_m|)`
/// - `cos_vec[m] = cos(k * s_m)`
///
/// For **non-driven wires** (no EX source on the wire):
/// - They are coupled only through the Z-matrix; no incident driving field.
/// - `b_m = 0`
/// - `cos_vec[m] = cos(k * s_local_m)` where `s_local` is measured along
///   that wire's own axis with s=0 at the wire's midpoint.
///
/// This formulation supports non-collinear and junctioned multi-wire geometries.
/// The cos_vec column in the Hallén augmented system is shared across all
/// segments; per-wire C constants are handled in `solve_hallen` via the
/// `wire_endpoints` argument (one C column per wire).
pub fn build_hallen_rhs(
    deck: &NecDeck,
    segs: &[Segment],
    freq_hz: f64,
) -> Result<HallenRhs, ExcitationError> {
    let sources = delta_gap_sources(deck, segs)?;
    Ok(build_hallen_rhs_from_sources(segs, freq_hz, &sources))
}

/// The deck's delta-gap sources as `(index into segs, volts)`, in deck order — the
/// half of [`build_hallen_rhs`] that reads the cards. Split out so a caller solving
/// re-oriented segments can sign each source for its frame before the RHS is built
/// (FND-249: [`crate::SegmentOrder::flips_source`]); cloning the deck with negated
/// voltages instead would leak into the report, which prints the deck's `V`.
pub fn delta_gap_sources(
    deck: &NecDeck,
    segs: &[Segment],
) -> Result<Vec<(usize, Complex64)>, ExcitationError> {
    // One source per driven segment, from the owner (FND-305). Every delta-gap
    // card used to be a source of its own, so two cards on one segment were summed
    // where NEC-2 applies the last. Before that, a `BTreeMap` keyed by wire tag
    // held one source per WIRE and dropped a second gap on the same tag in silence
    // (FND-120); the collection, not the superposition, is what decides.
    Ok(driven_segments(deck, segs)?.sources())
}

/// [`build_hallen_rhs`] from sources already collected and signed: an empty list
/// is a deck with no delta gap (every column zero).
pub fn build_hallen_rhs_from_sources(
    segs: &[Segment],
    freq_hz: f64,
    sources: &[(usize, Complex64)],
) -> HallenRhs {
    if sources.is_empty() {
        return HallenRhs {
            rhs: vec![Complex64::new(0.0, 0.0); segs.len()],
            cos_vec: vec![0.0; segs.len()],
            sin_vec: vec![0.0; segs.len()],
        };
    }
    let k = 2.0 * std::f64::consts::PI * freq_hz / C0;

    // Collinear-connected `GW` wires form one logical conductor for the Hallén
    // homogeneous solution (PH9-CHK-002): the `cos(k·s)` coordinate and the source
    // term use the merged conductor's shared axis/origin, not each wire's own — so
    // a straight wire split across several `GW` cards is treated as one wire, as it
    // physically is. For geometry without collinear splits (single wires, parallel
    // arrays, bends, T/Y junctions) the merge is a no-op and this reproduces the
    // per-wire behaviour exactly.
    let (components, comp_of_seg) = merged_components(segs);

    let mut rhs = vec![Complex64::new(0.0, 0.0); segs.len()];
    let mut cos_vec = vec![0.0; segs.len()];
    let mut sin_vec = vec![0.0; segs.len()];

    // One sample per midpoint, through the function the linear basis's tip rows
    // also take theirs from (FND-504), so a tip row and a midpoint row cannot
    // disagree on the conductor's origin, axis or source term.
    for (m, seg) in segs.iter().enumerate() {
        let (c, s, r) = hallen_sample_at(
            segs,
            &components,
            &comp_of_seg,
            comp_of_seg[m],
            seg.midpoint,
            k,
            sources,
        );
        cos_vec[m] = c;
        sin_vec[m] = s;
        rhs[m] = r;
    }

    HallenRhs {
        rhs,
        cos_vec,
        sin_vec,
    }
}

/// The merged conductors ([`merge_collinear_wire_endpoints`]) and the index of
/// each segment's conductor: the frame [`hallen_sample_at`] samples in.
pub(crate) fn merged_components(segs: &[Segment]) -> (Vec<(usize, usize)>, Vec<usize>) {
    let components = merge_collinear_wire_endpoints(segs);
    let mut comp_of_seg = vec![0usize; segs.len()];
    for (ci, &(first, last)) in components.iter().enumerate() {
        for slot in comp_of_seg.iter_mut().take(last + 1).skip(first) {
            *slot = ci;
        }
    }
    (components, comp_of_seg)
}

/// `(cos(k·s), sin(k·s), b)` of Hallén's equation at `point` on merged conductor
/// `comp`: `s` is measured from the conductor's midpoint (the mean of its first
/// and last segment midpoints) along its first segment's axis, and `b` sums
/// `−j·(2π/η₀)·V·sin(k·|s_f|)` over the conductor's own sources, `s_f` measured
/// from each source segment's midpoint along its axis, in source order.
///
/// [`build_hallen_rhs_from_sources`] samples it at every segment midpoint. `cos` and
/// `sin` do not depend on `sources`; with none, `b` is 0. The conductor-path form, in
/// arc length, is [`path_gap_entry`].
pub(crate) fn hallen_sample_at(
    segs: &[Segment],
    components: &[(usize, usize)],
    comp_of_seg: &[usize],
    comp: usize,
    point: [f64; 3],
    k: f64,
    sources: &[(usize, Complex64)],
) -> (f64, f64, Complex64) {
    let scale = 2.0 * std::f64::consts::PI / ETA0;
    let (first, last) = components[comp];
    let wire_dir = segs[first].direction;
    let wire_mid = [
        (segs[first].midpoint[0] + segs[last].midpoint[0]) / 2.0,
        (segs[first].midpoint[1] + segs[last].midpoint[1]) / 2.0,
        (segs[first].midpoint[2] + segs[last].midpoint[2]) / 2.0,
    ];
    let dl = [
        point[0] - wire_mid[0],
        point[1] - wire_mid[1],
        point[2] - wire_mid[2],
    ];
    let s_local = dl[0] * wire_dir[0] + dl[1] * wire_dir[1] + dl[2] * wire_dir[2];
    let mut rhs = Complex64::new(0.0, 0.0);
    for &(fi, vsrc) in sources {
        if comp_of_seg[fi] != comp {
            continue;
        }
        let src_mid = segs[fi].midpoint;
        let src_dir = segs[fi].direction;
        let d = [
            point[0] - src_mid[0],
            point[1] - src_mid[1],
            point[2] - src_mid[2],
        ];
        let s = d[0] * src_dir[0] + d[1] * src_dir[1] + d[2] * src_dir[2];
        rhs += Complex64::new(0.0, -scale * (k * s.abs()).sin()) * vsrc;
    }
    ((k * s_local).cos(), (k * s_local).sin(), rhs)
}

/// The entry a lumped series load `z_load` on segment `p` adds to column `p` in
/// Hallén's equation at `point` on merged conductor `comp`: the source term of a gap
/// of `z_load` volts there, `−j·(2π/η₀)·Z_p·sin(k·|s − s_p|)` (FND-122).
///
/// [`hallen_load_columns`]' merged arm samples it at the segment midpoints.
#[allow(clippy::too_many_arguments)]
pub(crate) fn hallen_load_entry_at(
    segs: &[Segment],
    components: &[(usize, usize)],
    comp_of_seg: &[usize],
    comp: usize,
    point: [f64; 3],
    k: f64,
    p: usize,
    z_load: Complex64,
) -> Complex64 {
    hallen_sample_at(
        segs,
        components,
        comp_of_seg,
        comp,
        point,
        k,
        &[(p, z_load)],
    )
    .2
}

/// The source term of a gap of `volts` on a conductor path, `ds` metres of arc length
/// from it: `−j·(2π/η₀)·V·sin(k·ds)`, times `sign`, the product of the observer's and
/// the gap segment's walk signs. A lumped load `Z_p` is a gap of `Z_p` volts per
/// ampere (FND-122).
///
/// The one copy of the arc-length form: the pulse basis's path vectors and load columns
/// and every row of the linear basis take it from here (FND-504).
pub(crate) fn path_gap_entry(k: f64, ds: f64, volts: Complex64, sign: f64) -> Complex64 {
    let scale = 2.0 * std::f64::consts::PI / ETA0;
    Complex64::new(0.0, -scale * (k * ds).sin()) * volts * sign
}

/// Build Hallén RHS data over **conductor paths** — the general-junction delta-gap
/// path (PH9-CHK-002), used by [`crate::solve_hallen_paths`].
///
/// This is the path-aware counterpart of [`build_hallen_rhs`]. Instead of a
/// per-`GW` straight-axis coordinate, the homogeneous basis uses the **signed
/// arc-length** `s` along each [`ConductorPath`] with the traversal **sign**, so
/// `cos(k·s)` stays continuous across a bent or reversed (start-to-start) junction:
///
/// - `cos_vec[m] = sign[m]·cos(k·s_m)` where `s_m` is the segment's signed
///   arc-length on its path.
/// - Each voltage source drives its whole path; the source term is
///   `sign[m]·(−j·(2π/η)·V·sin(k·|s_m − s_src|))`, with `s` measured as arc-length
///   distance along the path.
///
/// The sign factor is what carries the fix: the current on segment `m` in its own
/// NEC direction is `sign[m]·I_path(s_m)`, so both the homogeneous and the driving
/// term pick up `sign[m]`. For a single straight wire (`sign = +1`, arc-length =
/// straight-axis coordinate) this reduces exactly to [`build_hallen_rhs`].
pub fn build_hallen_rhs_paths(
    deck: &NecDeck,
    segs: &[Segment],
    freq_hz: f64,
    paths: &[ConductorPath],
) -> Result<HallenRhs, ExcitationError> {
    let n = segs.len();
    let k = 2.0 * std::f64::consts::PI * freq_hz / C0;

    // Per-segment path index, sign, and signed arc-length.
    let mut path_of = vec![0usize; n];
    let mut sign_of = vec![1.0f64; n];
    let mut s_of = vec![0.0f64; n];
    for (pi, p) in paths.iter().enumerate() {
        for (j, &m) in p.segs.iter().enumerate() {
            path_of[m] = pi;
            sign_of[m] = p.signs[j];
            s_of[m] = p.s_mid[j];
        }
    }

    let mut cos_vec = vec![0.0; n];
    let mut sin_vec = vec![0.0; n];
    for m in 0..n {
        cos_vec[m] = sign_of[m] * (k * s_of[m]).cos();
        sin_vec[m] = sign_of[m] * (k * s_of[m]).sin();
    }

    // One source per driven segment (FND-305), superposing across segments.
    let sources = driven_segments(deck, segs)?.sources();
    let any_source = !sources.is_empty();
    let mut rhs = vec![Complex64::new(0.0, 0.0); n];
    for (fi, vsrc) in sources {
        let src_path = path_of[fi];
        let s_src = s_of[fi];
        // The EX voltage is applied in the feed segment's own NEC direction, which
        // is `sign_of[fi]` relative to the path traversal. Referencing the driving
        // term to the feed sign keeps V/I[feed] positive regardless of which arm of
        // a start-to-start junction the feed lands on.
        let feed_sign = sign_of[fi];
        for m in 0..n {
            if path_of[m] != src_path {
                continue;
            }
            let ds = (s_of[m] - s_src).abs();
            rhs[m] += path_gap_entry(k, ds, vsrc, sign_of[m] * feed_sign);
        }
    }

    if !any_source {
        return Ok(HallenRhs {
            rhs: vec![Complex64::new(0.0, 0.0); n],
            cos_vec,
            sin_vec,
        });
    }

    Ok(HallenRhs {
        rhs,
        cos_vec,
        sin_vec,
    })
}

/// Build the unit-voltage Hallén source shape `g` at a given segment, for the
/// current-source (EX type 4) solve.
///
/// Returns `(source_shape, cos_vec, sin_vec, src_global_index)` where `source_shape` is
/// [`build_hallen_rhs`]'s RHS for a `V = 1` delta-gap at `(src_tag, src_segment)`
/// — i.e. the coefficient of the (unknown) port voltage in the current-source
/// system. Other EX cards are dropped from the synthesized geometry.
pub fn build_current_source_shape(
    deck: &NecDeck,
    segs: &[Segment],
    freq_hz: f64,
    src_tag: u32,
    src_segment: u32,
) -> Result<CurrentSourceShape, ExcitationError> {
    let src_seg = crate::find_deck_segment(segs, src_tag, src_segment).ok_or(
        ExcitationError::SegmentNotFound {
            tag: src_tag,
            segment: src_segment,
        },
    )?;

    // Synthesize a V=1 delta-gap at the source segment; drop other EX cards so
    // build_hallen_rhs sees a single ordinary voltage source.
    let mut synth = NecDeck::new();
    let mut placed = false;
    for card in &deck.cards {
        match card {
            Card::Ex(_) if !placed => {
                synth.cards.push(Card::Ex(ExCard {
                    excitation_type: 0,
                    tag: src_tag,
                    segment: src_segment,
                    i4: 0,
                    voltage_real: 1.0,
                    voltage_imag: 0.0,
                    polarization_deg: 0.0,
                    polarization_ratio: 0.0,
                    theta_inc: 0.0,
                    phi_inc: 0.0,
                }));
                placed = true;
            }
            Card::Ex(_) => {}
            other => synth.cards.push(other.clone()),
        }
    }

    let h = build_hallen_rhs(&synth, segs, freq_hz)?;
    Ok((h.rhs, h.cos_vec, h.sin_vec, src_seg))
}

/// Build the unit-voltage Hallén source shape `g` over **conductor paths** — the
/// general-junction current-source path (PH9-CHK-002), consumed by
/// [`crate::solve_hallen_current_source_paths`].
///
/// Identical to [`build_current_source_shape`] except the synthesized `V = 1`
/// delta-gap RHS is built with the path-aware [`build_hallen_rhs_paths`] (signed
/// arc-length `cos(k·s)`, source term summed along the conductor path) instead of
/// the per-`GW` [`build_hallen_rhs`], so the source shape stays continuous across a
/// degree-2 junction. Returns `(source_shape, cos_vec, sin_vec, src_global_index)`.
pub fn build_current_source_shape_paths(
    deck: &NecDeck,
    segs: &[Segment],
    freq_hz: f64,
    src_tag: u32,
    src_segment: u32,
    paths: &[ConductorPath],
) -> Result<CurrentSourceShape, ExcitationError> {
    let src_seg = crate::find_deck_segment(segs, src_tag, src_segment).ok_or(
        ExcitationError::SegmentNotFound {
            tag: src_tag,
            segment: src_segment,
        },
    )?;

    // Synthesize a V=1 delta-gap at the source segment; drop other EX cards so
    // build_hallen_rhs_paths sees a single ordinary voltage source.
    let mut synth = NecDeck::new();
    let mut placed = false;
    for card in &deck.cards {
        match card {
            Card::Ex(_) if !placed => {
                synth.cards.push(Card::Ex(ExCard {
                    excitation_type: 0,
                    tag: src_tag,
                    segment: src_segment,
                    i4: 0,
                    voltage_real: 1.0,
                    voltage_imag: 0.0,
                    polarization_deg: 0.0,
                    polarization_ratio: 0.0,
                    theta_inc: 0.0,
                    phi_inc: 0.0,
                }));
                placed = true;
            }
            Card::Ex(_) => {}
            other => synth.cards.push(other.clone()),
        }
    }

    let h = build_hallen_rhs_paths(&synth, segs, freq_hz, paths)?;
    Ok((h.rhs, h.cos_vec, h.sin_vec, src_seg))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

/// The columns a set of lumped series loads contributes to the Hallén matrix.
///
/// A load is not a diagonal term. In Hallén's equation the unknown is the current
/// and the matrix is dimensionless (`A[m,n] = cos α · ∫G dl`), while the driving
/// term carries the `−j·2π/η₀` scale and a `sin(k|s − s'|)` shape — the particular
/// solution of `(d²/ds² + k²)A_s = −jωμε·E_s`, whose kernel is `sin(k|s−s'|)/(2k)`.
///
/// A lumped series impedance `Z_p` at segment `p` imposes
/// `E_s = Z_p·I(s_p)·δ(s − s_p)`, which is *exactly* a delta-gap source of
/// `−I_p·Z_p`. The delta integrates out, so there is no `Δl` and no factor of
/// one half. Because `I_p` is the unknown, the term moves to the left-hand side
/// as a rank-1 update of column `p`, with the same shape the source term uses:
///
/// ```text
/// A[m, p] += −j·(2π/η₀)·Z_p·sin(k·|s_m − s_p|)
/// ```
///
/// Adding `Z_p` to `A[p,p]` instead — ohms onto a dimensionless matrix — was
/// FND-122: a 100 Ω load at the feed shifted Z by +700+j135 where the port
/// identity requires exactly +100, and off-feed series resistors *lowered* the
/// feedpoint resistance.
///
/// The stamp contributes nothing to its own row, since `sin(0) = 0`. That reads
/// wrong and is right: a load's effect on the current at its own position comes
/// through the rest of the column, not through a self term. That is a load at a
/// point: the linear basis adds the term a gap's width makes (FND-588), or a load's spread
/// along the segment (FND-590).
///
/// Returns `(column_index, column)` pairs; segments with a zero load are skipped.
pub fn hallen_load_columns(
    segs: &[Segment],
    freq_hz: f64,
    loads: &[Complex64],
    paths: Option<&[ConductorPath]>,
) -> Vec<(usize, Vec<Complex64>)> {
    let n = segs.len();
    let k = 2.0 * std::f64::consts::PI * freq_hz / C0;
    let zero = Complex64::new(0.0, 0.0);
    let mut out = Vec::new();

    match paths {
        // Conductor-path basis: signed arc length, and the column carries the
        // product of the two signs exactly as the source term carries
        // `sign_of[m] * feed_sign`. Without it a load on a reversed arm of a
        // start-to-start split stamps with the wrong sign — invisible on every
        // straight-wire test.
        Some(paths) => {
            let mut path_of = vec![0usize; n];
            let mut sign_of = vec![1.0f64; n];
            let mut s_of = vec![0.0f64; n];
            for (pi, p) in paths.iter().enumerate() {
                for (j, &m) in p.segs.iter().enumerate() {
                    path_of[m] = pi;
                    sign_of[m] = p.signs[j];
                    s_of[m] = p.s_mid[j];
                }
            }
            for (p_idx, &z_load) in loads.iter().enumerate().take(n) {
                if z_load == zero {
                    continue;
                }
                let mut col = vec![zero; n];
                let load_sign = sign_of[p_idx];
                for (m, slot) in col.iter_mut().enumerate() {
                    if path_of[m] != path_of[p_idx] {
                        continue;
                    }
                    let ds = (s_of[m] - s_of[p_idx]).abs();
                    *slot = path_gap_entry(k, ds, z_load, sign_of[m] * load_sign);
                }
                out.push((p_idx, col));
            }
        }
        // Merged-conductor basis: the straight-axis coordinate the plain source
        // term uses, measured from the loaded segment along its own direction.
        None => {
            let (components, comp_of) = merged_components(segs);
            for (p_idx, &z_load) in loads.iter().enumerate().take(n) {
                if z_load == zero {
                    continue;
                }
                let mut col = vec![zero; n];
                let comp = comp_of[p_idx];
                let (cf, cl) = components[comp];
                for m in cf..=cl {
                    let at = segs[m].midpoint;
                    col[m] = hallen_load_entry_at(
                        segs,
                        &components,
                        &comp_of,
                        comp,
                        at,
                        k,
                        p_idx,
                        z_load,
                    );
                }
                out.push((p_idx, col));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {

    // -----------------------------------------------------------------------
    // The feedpoint seam (FND-031)
    // -----------------------------------------------------------------------

    fn deck_of(src: &str) -> NecDeck {
        nec_parser::parse(src).expect("parse").deck
    }

    /// FND-304's refusal predicate counts the FEEDPOINTS rows — one per driven
    /// segment ([`driven_segments`]): two delta gaps are two, one is none of its
    /// business, a plane wave beside one delta gap is not a second feedpoint (it
    /// has no impedance to drop), and two cards on one segment are one (FND-305).
    #[test]
    fn more_than_one_feedpoint_counts_the_feedpoint_rows() {
        let count = |cards: &str| {
            let deck = deck_of(&format!(
                "GW 1 21 0 0 -2.5 0 0 2.5 0.001\nGW 2 21 1 0 -2.5 1 0 2.5 0.001\nGE 0\n{cards}FR 0 1 0 0 29.9 0\nEN\n"
            ));
            let segs = crate::build_geometry(&deck).expect("geometry");
            super::more_than_one_feedpoint(&deck, &segs)
        };
        assert_eq!(count("EX 0 1 11 0 1 0\nEX 0 2 11 0 0 1\n"), Some(2));
        assert_eq!(
            count("EX 0 1 11 0 1 0\nEX 0 2 11 0 0 1\nEX 0 2 5 0 1 0\n"),
            Some(3)
        );
        assert_eq!(count("EX 0 1 11 0 1 0\n"), None);
        assert_eq!(count("EX 0 1 11 0 1 0\nEX 1 1 1 0 0 0 0\n"), None);
        // Two cards on one segment, one of them spelt by its absolute number.
        assert_eq!(count("EX 0 1 11 0 1 0\nEX 0 0 11 0 0.5 0\n"), None);
        assert_eq!(count("EX 0 1 11 0 1 0\nEX 5 1 11 0 0.5 0\n"), None);
    }

    /// FND-309's chooser, as nec2c 1.3.1 reads EX I4's units digit: the last
    /// voltage-source card decides whether and what to normalize to; the source
    /// is the last type-5 card, else the last type-0 card, named by the absolute
    /// segment it resolves to (nec2c's SOURCE SEGMENT No, FND-305).
    #[test]
    fn input_impedance_print_follows_nec2c_s_last_card_and_last_source() {
        use super::{input_impedance_print, ImpedanceNorm};
        let two_wires = |cards: &str| {
            deck_of(&format!(
                "GW 1 11 0 0 -2.5 0 0 2.5 0.001\nGW 2 11 1 0 -2 1 0 2 0.001\nGE 0\n{cards}FR 0 2 0 0 29.9 1\nEN\n"
            ))
        };
        let segs = crate::build_geometry(&two_wires("")).expect("geometry");
        let abs = |p: &super::ImpedancePrint<'_>| p.source_abs_seg(&segs).expect("resolves");
        // Fixed when F3 > 0, the sweep's max when F3 = 0 (deck `fixed`, `max`).
        let d = two_wires("EX 0 1 6 11 1 0 50\n");
        let p = input_impedance_print(&d).expect("units 1 asks for the table");
        assert_eq!((abs(&p), p.norm), (6, ImpedanceNorm::Fixed(50.0)));
        let d = two_wires("EX 0 1 6 1 1 0 0\n");
        assert_eq!(input_impedance_print(&d).unwrap().norm, ImpedanceNorm::Max);
        // Units 0 and no voltage source: no table.
        assert_eq!(
            input_impedance_print(&two_wires("EX 0 1 6 10 1 0 50\n")),
            None
        );
        assert_eq!(
            input_impedance_print(&two_wires("EX 1 1 1 1 0 0 0\n")),
            None
        );
        // The last card decides (deck `two`): its units 0 cancels the earlier 1.
        let d = two_wires("EX 0 2 6 1 1 0 50\nEX 0 1 6 0 1 0 0\n");
        assert_eq!(input_impedance_print(&d), None);
        // ... and its F3, even when the earlier card's was fixed.
        let d = two_wires("EX 0 1 6 1 1 0 50\nEX 0 2 6 1 1 0 0\n");
        let p = input_impedance_print(&d).unwrap();
        assert_eq!((abs(&p), p.norm), (17, ImpedanceNorm::Max));
        // The last EX 0 is the source (deck `two2`).
        let d = two_wires("EX 0 1 6 0 1 0 0\nEX 0 2 6 1 1 0 50\n");
        let p = input_impedance_print(&d).unwrap();
        assert_eq!((abs(&p), p.source.tag), (17, 2));
        // An EX 5 is preferred to a later EX 0, which still carries the digit
        // (deck `ex5`).
        let d = two_wires("EX 5 1 6 0 1 0 0\nEX 0 2 6 1 1 0 50\n");
        let p = input_impedance_print(&d).unwrap();
        assert_eq!((abs(&p), p.source.excitation_type), (6, 5));
        assert_eq!(p.norm, ImpedanceNorm::Fixed(50.0));
        // A current source is a feedpoint row but never the table's source.
        let d = two_wires("EX 4 1 6 0 1 0 0\nEX 0 2 6 1 1 0 0\n");
        let p = input_impedance_print(&d).unwrap();
        assert_eq!((abs(&p), p.source.excitation_type), (17, 0));
        // A tag-0 card is keyed by the segment it resolves to.
        let d = two_wires("EX 0 1 6 0 1 0 0\nEX 0 0 17 1 1 0 0\n");
        let p = input_impedance_print(&d).unwrap();
        assert_eq!((abs(&p), p.source.tag, p.source.segment), (17, 0, 17));
        // An overridden card before the source does not move its key (FND-305):
        // FEEDPOINTS has one row for segment 6, then segment 17's.
        let d = two_wires("EX 0 1 6 0 1 0 0\nEX 0 1 6 0 0.5 0 0\nEX 0 2 6 1 1 0 0\n");
        let p = input_impedance_print(&d).unwrap();
        assert_eq!(abs(&p), 17);
    }

    // -----------------------------------------------------------------------
    // FND-120 — every delta gap drives the deck, not one per wire tag
    // -----------------------------------------------------------------------

    /// A mirror-symmetric wire driven at two mirror-image segments must present
    /// the SAME impedance at both. It is a symmetry argument, so it holds
    /// whatever the basis does and cannot be satisfied by a formulation quirk.
    ///
    /// Before the fix the second source contributed exactly nothing: the RHS
    /// collection was a `BTreeMap` keyed by wire tag, so one wire could hold one
    /// source. Measured on a 51-segment dipole fed at segments 16 and 36, the two
    /// feedpoints reported 112.18 + j16.63 and 106.72 + j28.78 — visibly
    /// asymmetric on a symmetric problem — and the CURRENTS block was
    /// byte-identical to the same deck with the second `EX` card deleted.
    ///
    /// The asymmetry is the assertion. Pinning one impedance would pass if both
    /// sources were dropped.
    #[test]
    fn two_gaps_on_one_wire_drive_it_symmetrically() {
        let src = "CE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE\n\
                   EX 0 1 16 0 1.0 0.0\nEX 0 1 36 0 1.0 0.0\n\
                   FR 0 1 0 0 14.2 0.0\nEN\n";
        let deck = deck_of(src);
        let segs = crate::build_geometry(&deck).expect("geometry");
        let rhs = build_hallen_rhs(&deck, &segs, 14.2e6).expect("rhs builds");

        let idx =
            |tag_index: u32| crate::find_deck_segment(&segs, 1, tag_index).expect("segment exists");
        let (a, b) = (idx(16), idx(36));

        // Both feed segments must carry the same driving term, since each is the
        // other's mirror image and both sources are 1 V.
        let (ra, rb) = (rhs.rhs[a], rhs.rhs[b]);
        assert!(
            (ra - rb).norm() < 1e-12,
            "symmetric drive must give symmetric RHS at the two feeds: \
             {ra} vs {rb}"
        );

        // And the mirror symmetry must hold across the whole wire, which fails if
        // only one source is present: with one gap at 16 the profile is
        // lopsided.
        for m in 0..segs.len() {
            let mirror = segs.len() - 1 - m;
            let d = (rhs.rhs[m] - rhs.rhs[mirror]).norm();
            assert!(
                d < 1e-9,
                "segment {m} and its mirror {mirror} differ by {d}; a deck \
                 symmetric in geometry and drive cannot have an asymmetric RHS"
            );
        }
    }

    /// The control that stops the test above passing for the wrong reason: with
    /// ONE gap, off centre, the RHS must NOT be mirror-symmetric. Without this, a
    /// change that zeroed the RHS entirely would satisfy every assertion above.
    #[test]
    fn one_off_centre_gap_is_deliberately_asymmetric() {
        let src = "CE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE\n\
                   EX 0 1 16 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
        let deck = deck_of(src);
        let segs = crate::build_geometry(&deck).expect("geometry");
        let rhs = build_hallen_rhs(&deck, &segs, 14.2e6).expect("rhs builds");
        let worst = (0..segs.len())
            .map(|m| (rhs.rhs[m] - rhs.rhs[segs.len() - 1 - m]).norm())
            .fold(0.0f64, f64::max);
        assert!(
            worst > 1e-6,
            "a single off-centre gap must produce an asymmetric RHS, got {worst}"
        );
    }

    /// A second `EX` naming a segment that does not exist was silently skipped
    /// here while the conductor-path sibling refused it. A skipped card is the
    /// FND-026 shape: the deck asked for something and nobody said no.
    #[test]
    fn a_later_gap_on_a_missing_segment_is_refused_not_skipped() {
        let src = "CE\nGW 1 21 0 0 -5.0 0 0 5.0 0.001\nGE\n\
                   EX 0 1 11 0 1.0 0.0\nEX 0 1 99 0 1.0 0.0\n\
                   FR 0 1 0 0 14.2 0.0\nEN\n";
        let deck = deck_of(src);
        let segs = crate::build_geometry(&deck).expect("geometry");
        let err = build_hallen_rhs(&deck, &segs, 14.2e6).expect_err("segment 99 does not exist");
        assert!(
            matches!(
                err,
                ExcitationError::SegmentNotFound {
                    tag: 1,
                    segment: 99
                }
            ),
            "{err:?}"
        );
    }

    #[test]
    fn a_plane_wave_is_never_a_feedpoint() {
        // Its tag/segment fields carry NTHETA/NPHI. Reading them as a feedpoint
        // reports grid dimensions as an antenna location — which the GUI and the
        // Python bindings both did.
        let deck = deck_of(
            "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 1 1 3 0 0.0 0.0\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let ex = first_delta_gap_feedpoint(&deck).expect("the voltage source");
        assert_eq!((ex.tag, ex.segment), (1, 26));
        assert_eq!(feedpoints(&deck).count(), 1, "only the driven source");
    }

    #[test]
    fn a_type_5_source_is_a_feedpoint() {
        // The worker skipped type 5 while `build_hallen_rhs` drove it as a delta
        // gap, so it solved such a deck and then refused to read the answer.
        let deck = deck_of(
            "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 5 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let ex = first_delta_gap_feedpoint(&deck).expect("type 5 is a delta gap");
        assert_eq!((ex.tag, ex.segment), (1, 26));
    }

    #[test]
    fn a_current_source_is_a_feedpoint_but_not_a_delta_gap() {
        // The distinction the seam exists to carry: a filter on "voltage source"
        // would delete the CLI's corpus-pinned current-source row (PH8-CHK-001),
        // and a filter on "any EX" would hand it to callers that cannot price it.
        let deck = deck_of(
            "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 4 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        assert_eq!(feedpoints(&deck).count(), 1);
        assert_eq!(
            feedpoints(&deck).next().map(|(_, r)| r),
            Some(FeedpointRole::CurrentSource)
        );
        assert!(first_delta_gap_feedpoint(&deck).is_none());
    }

    #[test]
    fn the_first_delta_gap_is_the_first_one_in_deck_order() {
        // Without two delta-gap cards in one deck, "first" is untested: a seam
        // returning the LAST delta gap passes every other test here. Demonstrated
        // in review, so this is the test that catches it.
        let deck = deck_of(
            "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 10 0 1.0 0.0\nEX 5 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        assert_eq!(
            first_delta_gap_feedpoint(&deck).map(|e| e.segment),
            Some(10),
            "must be the first delta gap in deck order, not the last"
        );
    }

    #[test]
    fn an_unrecognised_excitation_type_is_not_a_feedpoint() {
        // The seam documents that unknown types are excluded, and nothing tested
        // it: yielding `Unknown` as a `DeltaGap` passed the whole seam block, all
        // the worker tests and all the CLI bin tests. Harmless only because
        // `build_excitation` rejects such a deck first — an invariant that lives
        // in another module and could move.
        let deck = deck_of(
            "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 9 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        assert_eq!(feedpoints(&deck).count(), 0);
        assert!(first_delta_gap_feedpoint(&deck).is_none());
    }

    #[test]
    fn feedpoints_are_yielded_in_deck_order() {
        let deck = deck_of(
            "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 4 1 10 0 1.0 0.0\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let got: Vec<_> = feedpoints(&deck).map(|(ex, r)| (ex.segment, r)).collect();
        assert_eq!(
            got,
            vec![
                (10, FeedpointRole::CurrentSource),
                (26, FeedpointRole::DeltaGap)
            ]
        );
        // "First delta gap" is not "first feedpoint".
        assert_eq!(
            first_delta_gap_feedpoint(&deck).map(|e| e.segment),
            Some(26)
        );
    }

    use super::*;
    use nec_model::card::{Card, ExCard, GwCard};
    use nec_model::deck::NecDeck;

    use crate::geometry::{build_deck_geometry, build_geometry, find_deck_segment};

    const TEST_FREQ_HZ: f64 = 14.2e6;

    fn dipole_deck() -> NecDeck {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 1,
            segments: 11,
            start: [0.0, 0.0, -2.677],
            end: [0.0, 0.0, 2.677],
            radius: 0.001,
        }));
        deck.cards.push(Card::Ex(ExCard {
            excitation_type: 0,
            tag: 1,
            segment: 6, // centre segment (1-based)
            i4: 0,
            voltage_real: 1.0,
            voltage_imag: 0.0,
            polarization_deg: 0.0,
            polarization_ratio: 0.0,
            theta_inc: 0.0,
            phi_inc: 0.0,
        }));
        deck
    }

    #[test]
    fn voltage_placed_at_correct_segment() {
        let deck = dipole_deck();
        // The deck's per-segment layout; the free-end refinement is tested separately.
        let segs = build_deck_geometry(&deck).unwrap();
        let v = build_excitation(&deck, &segs).unwrap();

        assert_eq!(v.len(), 11);
        // Only segment index 5 (0-based) should be excited (tag_index 6).
        // The stored value is V/Δl (V/m), not raw voltage.
        let seg_len = segs[5].length;
        for (i, vi) in v.iter().enumerate() {
            if i == 5 {
                let expected = Complex64::new(1.0, 0.0) / seg_len;
                assert!(
                    (vi - expected).norm() < 1e-12,
                    "segment 6 should have V/Δl={expected}, got {vi}"
                );
            } else {
                assert_eq!(*vi, Complex64::new(0.0, 0.0), "segment {i} should be zero");
            }
        }
    }

    #[test]
    fn complex_voltage_is_stored() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 1,
            segments: 3,
            start: [0.0, 0.0, -1.0],
            end: [0.0, 0.0, 1.0],
            radius: 0.001,
        }));
        deck.cards.push(Card::Ex(ExCard {
            excitation_type: 0,
            tag: 1,
            segment: 2,
            i4: 0,
            voltage_real: 0.5,
            voltage_imag: -0.5,
            polarization_deg: 0.0,
            polarization_ratio: 0.0,
            theta_inc: 0.0,
            phi_inc: 0.0,
        }));
        let segs = build_geometry(&deck).unwrap();
        let v = build_excitation(&deck, &segs).unwrap();
        // Stored value is V/Δl.  Deck segment 2 spans from z=-1/3 to z=+1/3 → length 2/3.
        let feed = find_deck_segment(&segs, 1, 2).expect("deck segment 2");
        let seg_len = segs[feed].length;
        let expected = Complex64::new(0.5, -0.5) / seg_len;
        assert!(
            (v[feed] - expected).norm() < 1e-12,
            "expected {expected}, got {}",
            v[feed]
        );
    }

    #[test]
    fn unknown_ex_type_is_error() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 1,
            segments: 3,
            start: [0.0, 0.0, -1.0],
            end: [0.0, 0.0, 1.0],
            radius: 0.001,
        }));
        deck.cards.push(Card::Ex(ExCard {
            excitation_type: 6, // unknown (types 0,5 are voltage sources)
            tag: 1,
            segment: 2,
            i4: 0,
            voltage_real: 1.0,
            voltage_imag: 0.0,
            polarization_deg: 0.0,
            polarization_ratio: 0.0,
            theta_inc: 0.0,
            phi_inc: 0.0,
        }));
        let segs = build_geometry(&deck).unwrap();
        assert!(matches!(
            build_excitation(&deck, &segs),
            Err(ExcitationError::UnsupportedType {
                ex_type: 6,
                tag: 1,
                segment: 2,
                i4: 0,
            })
        ));
    }

    #[test]
    fn segment_not_found_is_error() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 1,
            segments: 3,
            start: [0.0, 0.0, -1.0],
            end: [0.0, 0.0, 1.0],
            radius: 0.001,
        }));
        deck.cards.push(Card::Ex(ExCard {
            excitation_type: 0,
            tag: 99, // no such tag
            segment: 1,
            i4: 0,
            voltage_real: 1.0,
            voltage_imag: 0.0,
            polarization_deg: 0.0,
            polarization_ratio: 0.0,
            theta_inc: 0.0,
            phi_inc: 0.0,
        }));
        let segs = build_geometry(&deck).unwrap();
        assert!(matches!(
            build_excitation(&deck, &segs),
            Err(ExcitationError::SegmentNotFound { tag: 99, .. })
        ));
    }

    #[test]
    fn hallen_rhs_has_expected_shapes() {
        let deck = dipole_deck();
        let segs = build_geometry(&deck).unwrap();
        let h = build_hallen_rhs(&deck, &segs, TEST_FREQ_HZ).unwrap();
        assert_eq!(h.rhs.len(), segs.len());
        assert_eq!(h.cos_vec.len(), segs.len());
    }

    #[test]
    fn hallen_rhs_feedpoint_cos_is_one_and_rhs_is_zero() {
        let deck = dipole_deck();
        let segs = build_geometry(&deck).unwrap();
        let h = build_hallen_rhs(&deck, &segs, TEST_FREQ_HZ).unwrap();

        // EX is on deck segment 6 (1-based)
        let feed_idx = find_deck_segment(&segs, 1, 6).expect("deck segment 6");
        assert!(
            (h.cos_vec[feed_idx] - 1.0).abs() < 1e-12,
            "cos(feed) expected 1, got {}",
            h.cos_vec[feed_idx]
        );
        assert!(
            h.rhs[feed_idx].norm() < 1e-12,
            "rhs(feed) expected ~0, got {}",
            h.rhs[feed_idx]
        );
    }

    #[test]
    fn hallen_rhs_uses_two_pi_over_eta0_scale() {
        let deck = dipole_deck();
        let segs = build_geometry(&deck).unwrap();
        let h = build_hallen_rhs(&deck, &segs, TEST_FREQ_HZ).unwrap();

        let sample_idx = 0usize;
        let scale = 2.0 * std::f64::consts::PI / ETA0;
        let k = 2.0 * std::f64::consts::PI * TEST_FREQ_HZ / C0;
        let feed_mid = segs[find_deck_segment(&segs, 1, 6).expect("deck segment 6")].midpoint;
        let sample_mid = segs[sample_idx].midpoint;
        let s = sample_mid[2] - feed_mid[2];
        let expected = Complex64::new(0.0, -scale * (k * s.abs()).sin());

        assert!(
            (h.rhs[sample_idx] - expected).norm() < 1e-12,
            "expected {expected}, got {}",
            h.rhs[sample_idx]
        );
    }

    #[test]
    fn hallen_rhs_is_symmetric_for_symmetric_dipole() {
        let deck = dipole_deck();
        let segs = build_geometry(&deck).unwrap();
        let h = build_hallen_rhs(&deck, &segs, TEST_FREQ_HZ).unwrap();

        let n = segs.len();
        for i in 0..n {
            let j = n - 1 - i;
            assert!(
                (h.cos_vec[i] - h.cos_vec[j]).abs() < 1e-12,
                "cos symmetry mismatch at {i}/{j}: {} vs {}",
                h.cos_vec[i],
                h.cos_vec[j]
            );
            assert!(
                (h.rhs[i] - h.rhs[j]).norm() < 1e-12,
                "rhs symmetry mismatch at {i}/{j}: {} vs {}",
                h.rhs[i],
                h.rhs[j]
            );
        }
    }

    #[test]
    fn hallen_rhs_accepts_non_collinear_topology() {
        // Non-collinear multi-wire geometries are now supported; build_hallen_rhs
        // should succeed and return per-wire local cos_vec values.
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 1,
            segments: 11,
            start: [0.0, 0.0, -2.677],
            end: [0.0, 0.0, 2.677],
            radius: 0.001,
        }));
        deck.cards.push(Card::Gw(GwCard {
            tag: 2,
            segments: 9,
            start: [-0.25, 0.0, 2.677],
            end: [0.25, 0.0, 2.677],
            radius: 0.001,
        }));
        deck.cards.push(Card::Gw(GwCard {
            tag: 4,
            segments: 9,
            start: [0.25, 0.0, 2.677],
            end: [0.25, 0.0, 3.177],
            radius: 0.001,
        }));
        deck.cards.push(Card::Ex(ExCard {
            excitation_type: 0,
            tag: 1,
            segment: 6,
            i4: 0,
            voltage_real: 1.0,
            voltage_imag: 0.0,
            polarization_deg: 0.0,
            polarization_ratio: 0.0,
            theta_inc: 0.0,
            phi_inc: 0.0,
        }));

        let segs = build_geometry(&deck).unwrap();
        let h = build_hallen_rhs(&deck, &segs, TEST_FREQ_HZ).unwrap();
        assert_eq!(h.rhs.len(), segs.len());
        assert_eq!(h.cos_vec.len(), segs.len());
        // Non-driven segments should have zero RHS.
        for (idx, seg) in segs.iter().enumerate() {
            if seg.tag != 1 {
                assert_eq!(h.rhs[idx].re, 0.0);
                assert_eq!(h.rhs[idx].im, 0.0);
            }
        }
    }

    #[test]
    fn hallen_rhs_allows_parallel_multi_wire_topology() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 1,
            segments: 11,
            start: [0.0, 0.0, -2.677],
            end: [0.0, 0.0, 2.677],
            radius: 0.001,
        }));
        deck.cards.push(Card::Gw(GwCard {
            tag: 2,
            segments: 11,
            start: [1.0, 0.0, -2.677],
            end: [1.0, 0.0, 2.677],
            radius: 0.001,
        }));
        deck.cards.push(Card::Ex(ExCard {
            excitation_type: 0,
            tag: 1,
            segment: 6,
            i4: 0,
            voltage_real: 1.0,
            voltage_imag: 0.0,
            polarization_deg: 0.0,
            polarization_ratio: 0.0,
            theta_inc: 0.0,
            phi_inc: 0.0,
        }));

        let segs = build_geometry(&deck).unwrap();
        let h = build_hallen_rhs(&deck, &segs, TEST_FREQ_HZ).unwrap();
        assert_eq!(h.rhs.len(), segs.len());
        assert_eq!(h.cos_vec.len(), segs.len());
    }

    // ── Proptest sweeps (BL-IMPR-005) ───────────────────────────────────

    use proptest::prelude::*;

    /// Minimal single-segment geometry for proptest use.
    fn three_seg_deck_with_ex(
        v_re: f64,
        v_im: f64,
        ex_type: u32,
        seg_idx: u32,
    ) -> (NecDeck, Vec<Segment>) {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(GwCard {
            tag: 1,
            segments: 3,
            start: [0.0, 0.0, -1.0],
            end: [0.0, 0.0, 1.0],
            radius: 0.001,
        }));
        deck.cards.push(Card::Ex(ExCard {
            excitation_type: ex_type,
            tag: 1,
            segment: seg_idx,
            i4: 0,
            voltage_real: v_re,
            voltage_imag: v_im,
            polarization_deg: 0.0,
            polarization_ratio: 0.0,
            theta_inc: 0.0,
            phi_inc: 0.0,
        }));
        let segs = build_geometry(&deck).unwrap();
        (deck, segs)
    }

    proptest! {
        #![proptest_config(proptest::test_runner::Config::with_cases(512))]

        /// EX type 0: only the target segment is non-zero; all others are zero.
        #[test]
        fn proptest_ex_type0_only_target_segment_nonzero(
            v_re in -1e6_f64..=1e6_f64,
            v_im in -1e6_f64..=1e6_f64,
            seg_idx in 1_u32..=3_u32,
        ) {
            let (deck, _) = three_seg_deck_with_ex(v_re, v_im, 0, seg_idx);
            // The deck's per-segment layout; the free-end refinement is tested separately.
            let segs = build_deck_geometry(&deck).unwrap();
            let v = build_excitation(&deck, &segs).unwrap();
            prop_assert_eq!(v.len(), 3);
            for (i, vi) in v.iter().enumerate() {
                let one_based = (i + 1) as u32;
                if one_based == seg_idx {
                    // Must be non-zero (V / dl).
                    let dl = segs[i].length;
                    let expected = Complex64::new(v_re, v_im) / dl;
                    prop_assert!((vi - expected).norm() < 1e-12,
                        "seg {seg_idx}: expected {expected}, got {vi}");
                } else {
                    prop_assert_eq!(*vi, Complex64::new(0.0, 0.0),
                        "seg {} should be zero", one_based);
                }
            }
        }

        /// EX type 0: stored value is V / dl (V/m units).
        #[test]
        fn proptest_ex_type0_stored_value_is_v_over_dl(
            v_re in -1e6_f64..=1e6_f64,
            v_im in -1e6_f64..=1e6_f64,
        ) {
            let (deck, segs) = three_seg_deck_with_ex(v_re, v_im, 0, 2);
            let v = build_excitation(&deck, &segs).unwrap();
            let feed = find_deck_segment(&segs, 1, 2).expect("deck segment 2");
            let dl = segs[feed].length;
            let expected = Complex64::new(v_re, v_im) / dl;
            prop_assert!((v[feed] - expected).norm() < 1e-12,
                "expected {expected}, got {}", v[feed]);
        }

        /// EX type 6+ is unknown: build_excitation must return UnsupportedType
        /// error, not panic. Types 1/2/3 (plane wave) and 4 (current source) are
        /// handled by dedicated paths; types 0 and 5 are voltage sources.
        #[test]
        fn proptest_unsupported_ex_types_return_error(
            v_re in -1e6_f64..=1e6_f64,
            v_im in -1e6_f64..=1e6_f64,
        ) {
            let (deck, segs) = three_seg_deck_with_ex(v_re, v_im, 6, 2);
            let result = build_excitation(&deck, &segs);
            prop_assert!(
                matches!(result, Err(ExcitationError::UnsupportedType { ex_type: 6, .. })),
                "expected UnsupportedType(6), got {result:?}"
            );
        }

        /// EX type 6+: build_hallen_rhs must return UnsupportedType error, not panic.
        #[test]
        fn proptest_hallen_rhs_unsupported_ex_types_return_error(
            seg_idx in 1_u32..=3_u32,
        ) {
            let (deck, segs) = three_seg_deck_with_ex(1.0, 0.0, 6, seg_idx);
            let result = build_hallen_rhs(&deck, &segs, TEST_FREQ_HZ);
            prop_assert!(
                matches!(result, Err(ExcitationError::UnsupportedType { ex_type: 6, .. })),
                "expected UnsupportedType(6), got {result:?}"
            );
        }

        /// Plane-wave (1/2/3) and current-source (4) types are skipped by the
        /// delta-gap builders (handled by their dedicated paths), so
        /// build_excitation returns a zero voltage vector rather than an error.
        #[test]
        fn proptest_plane_wave_types_skipped_by_build_excitation(
            ex_type in 1_u32..=4_u32,
        ) {
            let (deck, segs) = three_seg_deck_with_ex(1.0, 0.0, ex_type, 2);
            let v = build_excitation(&deck, &segs).expect("handled types are skipped, not errored");
            prop_assert!(v.iter().all(|x| x.norm() == 0.0), "skipped-type v_vec must be zero");
        }

        /// EX type 0: scale_excitation_for_pulse_rhs is linear — doubling the
        /// voltage doubles the scaled result.
        #[test]
        fn proptest_scale_excitation_is_linear_in_voltage(
            v_re in -1e6_f64..=1e6_f64,
            v_im in -1e6_f64..=1e6_f64,
            freq in 1e4_f64..3e10_f64,
        ) {
            let v = vec![Complex64::new(v_re, v_im)];
            let v2 = vec![Complex64::new(2.0 * v_re, 2.0 * v_im)];
            let scaled = scale_excitation_for_pulse_rhs(&v, freq);
            let scaled2 = scale_excitation_for_pulse_rhs(&v2, freq);
            prop_assert!((scaled2[0] - 2.0 * scaled[0]).norm() < 1e-9,
                "scaling not linear: 2*scaled={}, scaled2={}", 2.0 * scaled[0], scaled2[0]);
        }
    }

    // -----------------------------------------------------------------------
    // FND-305 — what drives a segment two cards name, by NEC-2's rule
    // -----------------------------------------------------------------------

    /// A 21-segment dipole driven by `cards`, and its per-segment deck layout (no
    /// free-end refinement, so deck segment `n` is index `n − 1`).
    fn dipole_with(cards: &str) -> (NecDeck, Vec<Segment>) {
        let deck = deck_of(&format!(
            "GW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\n{cards}FR 0 1 0 0 14.2 0\nEN\n"
        ));
        let segs = build_deck_geometry(&deck).expect("geometry");
        (deck, segs)
    }

    fn c(re: f64, im: f64) -> Complex64 {
        Complex64::new(re, im)
    }

    /// The rule as a table over (type, order, spelling): each deck's driven
    /// segments as `(segment index, volts, cards that apply, cards overridden)`.
    /// nec2c 1.3.1's behaviour on every row was measured (`etmns` assigns a
    /// type-0 card's field, `qdsrc` adds a type-5 card's).
    #[test]
    fn the_last_type0_card_drives_a_segment_and_type5_cards_add() {
        type Row = (usize, Complex64, usize, usize);
        let table: [(&str, Vec<Row>); 9] = [
            (
                "EX 0 1 11 0 1 0\nEX 0 1 11 0 0.5 0\n",
                vec![(10, c(0.5, 0.0), 1, 1)],
            ),
            (
                "EX 0 1 11 0 0.5 0\nEX 0 1 11 0 1 0\n",
                vec![(10, c(1.0, 0.0), 1, 1)],
            ),
            (
                "EX 0 1 11 0 1 0\nEX 0 1 11 0 1 0\n",
                vec![(10, c(1.0, 0.0), 1, 1)],
            ),
            // A tag-0 card names the same segment by its absolute number.
            (
                "EX 0 1 11 0 1 0\nEX 0 0 11 0 0.5 0\n",
                vec![(10, c(0.5, 0.0), 1, 1)],
            ),
            (
                "EX 0 1 11 0 1 0\nEX 5 1 11 0 0.5 0\n",
                vec![(10, c(1.5, 0.0), 2, 0)],
            ),
            (
                "EX 5 1 11 0 0.5 0\nEX 0 1 11 0 1 0\n",
                vec![(10, c(1.5, 0.0), 2, 0)],
            ),
            (
                "EX 5 1 11 0 1 0\nEX 5 1 11 0 0.5 0\n",
                vec![(10, c(1.5, 0.0), 2, 0)],
            ),
            // Three type-0 cards and a type-5 one: the last type-0 plus the type-5.
            (
                "EX 0 1 11 0 1 0\nEX 5 1 11 0 0 1\nEX 0 1 11 0 2 0\nEX 0 1 11 0 0.25 0\n",
                vec![(10, c(0.25, 1.0), 2, 2)],
            ),
            // Different segments superpose, in the order of their first card.
            (
                "EX 0 1 5 0 1 0\nEX 0 1 11 0 2 0\nEX 0 1 5 0 3 0\n",
                vec![(4, c(3.0, 0.0), 1, 1), (10, c(2.0, 0.0), 1, 0)],
            ),
        ];
        for (cards, want) in table {
            let (deck, segs) = dipole_with(cards);
            let got: Vec<Row> = driven_segments(&deck, &segs)
                .expect("resolves")
                .iter()
                .map(|d| (d.idx, d.volts, d.cards.len(), d.overridden.len()))
                .collect();
            assert_eq!(got, want, "{cards}");
        }
        // Every overridden card names the LAST type-0 card as the one applied.
        let (deck, segs) = dipole_with("EX 0 1 11 0 1 0\nEX 0 1 11 0 2 0\nEX 0 1 11 0 0.25 0\n");
        let driven = driven_segments(&deck, &segs).unwrap();
        let pairs: Vec<(f64, f64)> = driven
            .overridden()
            .map(|(_, lost, won)| (lost.voltage_real, won.voltage_real))
            .collect();
        assert_eq!(pairs, vec![(1.0, 0.25), (2.0, 0.25)]);
        // A current source is its own entry, and a plane wave none.
        let (deck, segs) = dipole_with("EX 4 1 11 0 1 0\nEX 1 1 1 0 0 0 0\n");
        let driven = driven_segments(&deck, &segs).unwrap();
        assert_eq!(driven.len(), 1);
        assert_eq!(driven.segments[0].role, FeedpointRole::CurrentSource);
        assert!(driven.sources().is_empty());
        // Every card is resolved, an overridden one included.
        let (deck, segs) = dipole_with("EX 0 1 99 0 1 0\nEX 0 1 11 0 0.5 0\n");
        assert_eq!(
            driven_segments(&deck, &segs),
            Err(ExcitationError::SegmentNotFound {
                tag: 1,
                segment: 99
            })
        );
    }

    /// The builders read the owner: two type-0 cards build the same EFIE vector,
    /// Hallén sources and right-hand side as the last card alone.
    #[test]
    fn every_builder_drives_the_segment_with_the_last_type0_card() {
        let (two, segs) = dipole_with("EX 0 1 11 0 1 0\nEX 0 1 11 0 0.5 0\n");
        let (half, _) = dipole_with("EX 0 1 11 0 0.5 0\n");
        assert_eq!(
            build_excitation(&two, &segs).unwrap(),
            build_excitation(&half, &segs).unwrap()
        );
        assert_eq!(
            delta_gap_sources(&two, &segs).unwrap(),
            vec![(10, c(0.5, 0.0))]
        );
        assert_eq!(
            build_hallen_rhs(&two, &segs, TEST_FREQ_HZ).unwrap().rhs,
            build_hallen_rhs(&half, &segs, TEST_FREQ_HZ).unwrap().rhs
        );
        let paths = crate::geometry::build_conductor_paths(&segs).expect("one path");
        assert_eq!(
            build_hallen_rhs_paths(&two, &segs, TEST_FREQ_HZ, &paths)
                .unwrap()
                .rhs,
            build_hallen_rhs_paths(&half, &segs, TEST_FREQ_HZ, &paths)
                .unwrap()
                .rhs
        );
    }

    proptest! {
        #![proptest_config(proptest::test_runner::Config::with_cases(256))]

        /// For any two voltages: two type-0 cards on one segment build the voltage
        /// vector of the last alone; two type-5 cards that of one card at V1 + V2.
        #[test]
        fn proptest_two_cards_on_one_segment_follow_nec2s_rule(
            v1 in -1e3_f64..=1e3_f64,
            v2 in -1e3_f64..=1e3_f64,
            w2 in -1e3_f64..=1e3_f64,
        ) {
            let (two0, segs) = dipole_with(&format!("EX 0 1 11 0 {v1} 0\nEX 0 1 11 0 {v2} {w2}\n"));
            let (last, _) = dipole_with(&format!("EX 0 1 11 0 {v2} {w2}\n"));
            prop_assert_eq!(
                build_excitation(&two0, &segs).unwrap(),
                build_excitation(&last, &segs).unwrap()
            );
            let (two5, _) = dipole_with(&format!("EX 5 1 11 0 {v1} 0\nEX 5 1 11 0 {v2} {w2}\n"));
            let v = build_excitation(&two5, &segs).unwrap();
            let want = (c(v1, 0.0) + c(v2, w2)) / segs[10].length;
            prop_assert!((v[10] - want).norm() <= 1e-12 * want.norm().max(1.0), "{} vs {}", v[10], want);
            prop_assert_eq!(v.iter().filter(|x| x.norm() != 0.0).count(), usize::from(want.norm() != 0.0));
        }
    }
}
