// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Driving the MPIE solver from a deck.
//!
//! Separate from `mpie.rs`, which holds the numerics, because this is the
//! *routing*: which excitation feeds the geometry, which node it drives, and
//! which decks the MPIE must refuse. That decision lived in the CLI and made the
//! CLI the only frontend that could solve a deck needing the MPIE (FND-007).
//!
//! The refusals travel **with** the solve, in [`MpieSessionError::Unsupported`].
//! They are not advisory: the MPIE has no network solve for `TL`/`NT`, and its
//! delta-gap feed cannot represent an incident field, so a deck carrying either
//! would be solved with the offending card silently ignored. Sharing the solve
//! without its refusals is how one frontend's wrong answer becomes four — the
//! mistake FND-048 caught on the current-source path before it shipped. Loads
//! (`LD`, and `--loads-config`'s Laplace loads) are built here too, for the same
//! reason: a caller that forgot them would solve the antenna unloaded.

use num_complex::Complex64;

use crate::geometry::Segment;
use crate::mpie::{feed_node_for_segment, geometry_from_segments, CutMesh, MpieError};
use crate::GroundModel;
use nec_model::card::Card;
use nec_model::deck::NecDeck;

/// A deck the MPIE cannot solve, and why.
///
/// Typed rather than `String` so each frontend phrases the refusal in its own
/// terms: the CLI names the flag that would work, a GUI names its solver picker,
/// and a Python caller gets an exception — three audiences, one decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MpieUnsupported {
    /// An incident plane wave (`EX` types 1-3). The MPIE drives a delta gap; it
    /// has no incident-field right-hand side.
    PlaneWave,
    /// An impressed current source (`EX` type 4), which the Hallén path solves by
    /// forcing a current and recovering the port voltage.
    CurrentSource,
    /// A card the MPIE has no solve for: `TL` or `NT`.
    UnstampableCard(&'static str),
}

impl MpieUnsupported {
    /// What the deck carries, for a frontend composing its own sentence.
    pub fn subject(&self) -> &'static str {
        match self {
            Self::PlaneWave => "incident plane-wave excitation",
            Self::CurrentSource => "current-source excitation",
            Self::UnstampableCard(card) => card,
        }
    }
}

impl std::fmt::Display for MpieUnsupported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PlaneWave | Self::CurrentSource => {
                write!(
                    f,
                    "EX: {} is not supported by the MPIE solver",
                    self.subject()
                )
            }
            Self::UnstampableCard(card) => {
                write!(f, "{card}: not supported by the MPIE solver")
            }
        }
    }
}

/// Why an MPIE solve could not run.
#[derive(Debug)]
pub enum MpieSessionError {
    /// The deck carries something the MPIE cannot represent.
    Unsupported(MpieUnsupported),
    /// No delta-gap source (`EX` type 0 or 5) to drive.
    NoVoltageSource,
    /// The `EX` card names a segment the geometry does not contain.
    DrivenSegmentNotFound { tag: u32, segment: u32 },
    /// Neither end of the feed segment joins exactly one other segment; only such a
    /// node can host the MPIE's delta gap.
    NoInteriorNode { tag: u32, segment: u32 },
    /// The feed is on a segment at a free wire end, where the MPIE has no basis
    /// to drive (FND-228).
    EndSegmentFeed { tag: u32, segment: u32 },
    /// A segment too long for the MPIE's basis at this frequency (FND-527).
    SegmentTooLong {
        tag: u32,
        segment: u32,
        wavelengths: f64,
    },
    /// A load at a point on a segment too short for the solve to see it (FND-527).
    ShortLoadedSegment { tag: u32, segment: u32, radii: f64 },
    /// An `EX` card the excitation builder refuses (an unrecognised type), with
    /// that builder's own message.
    Excitation(String),
    /// The numerics failed.
    Solve(MpieError),
    /// The solve returned, but not with numbers (FND-126).
    NonFiniteCurrents(crate::NonFiniteCurrents),
    /// A load that cannot be applied: an `LD` card or a Laplace load naming no
    /// segment, or a Laplace load that cannot be evaluated at this frequency.
    Load(String),
}

impl std::fmt::Display for MpieSessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(u) => write!(f, "{u}"),
            Self::NoVoltageSource => write!(
                f,
                "the MPIE solver requires a delta-gap voltage source (EX type 0 or 5)"
            ),
            Self::DrivenSegmentNotFound { tag, segment } => {
                write!(f, "EX: driven segment {tag}/{segment} not found")
            }
            Self::NoInteriorNode { tag, segment } => write!(
                f,
                "EX on tag {tag} segment {segment}, which has a junction of three or more \
                 segments at each end, and the MPIE drives a node where two meet; cut that \
                 stretch of wire into three segments or more and feed the middle one"
            ),
            Self::EndSegmentFeed { tag, segment } => write!(
                f,
                "EX on tag {tag} segment {segment}, a segment at a free wire end, \
                 which the MPIE's basis cannot drive (its answer there is 20-37 % from NEC's, \
                 FND-228); feed a segment one in from the end"
            ),
            Self::SegmentTooLong {
                tag,
                segment,
                wavelengths,
            } => write!(
                f,
                "tag {tag} segment {segment} is {wavelengths:.2} wavelengths long, too long for \
                 the MPIE solver; cut the wire into at least 10 segments a wavelength"
            ),
            Self::ShortLoadedSegment {
                tag,
                segment,
                radii,
            } => write!(
                f,
                "load on tag {tag} segment {segment}, which is {radii:.2} wire radii long: the \
                 MPIE solver loses a load on a segment under {} radii; make that segment longer",
                crate::validate::MIN_LENGTH_TO_RADIUS_RATIO
            ),
            Self::Excitation(e) => write!(f, "{e}"),
            Self::Solve(e) => write!(f, "{e}"),
            Self::NonFiniteCurrents(e) => write!(f, "{e}"),
            Self::Load(e) => write!(f, "{e}"),
        }
    }
}

/// What in this deck the MPIE cannot represent, if anything.
///
/// Exposed separately from the solve so a frontend can refuse *before* offering
/// the MPIE — greying out a picker entry reads better than solving and failing.
/// The first blocker in card order wins. Loads are not among them: the MPIE
/// stamps `LD` and Laplace loads ([`solve_mpie_session`]).
pub fn mpie_unsupported(deck: &NecDeck) -> Option<MpieUnsupported> {
    for card in &deck.cards {
        let found = match card {
            Card::Tl(_) => MpieUnsupported::UnstampableCard("TL (transmission line)"),
            Card::Nt(_) => MpieUnsupported::UnstampableCard("NT (network)"),
            Card::Ex(ex) if ex.kind().is_plane_wave() => MpieUnsupported::PlaneWave,
            Card::Ex(ex) if ex.kind() == nec_model::card::ExcitationKind::CurrentSource => {
                MpieUnsupported::CurrentSource
            }
            _ => continue,
        };
        return Some(found);
    }
    None
}

/// Solve a deck on the MPIE path, returning per-segment currents aligned to
/// `segs` so the reporting machinery consumes them unchanged.
///
/// The feed is NEC's: an `EX` gap at the middle of its segment, where [`CutMesh`] puts a
/// node for it (FND-224, FND-527); a segment at a free wire
/// end is refused (FND-228). The MPIE's value is the topologies the Hallén basis
/// cannot reach (degree-3 junctions, closed loops, near-ground currents).
///
/// Loads are the deck's `LD` cards and `laplace` (`--loads-config`; a frontend
/// without that input passes `&[]`), built here at `freq_hz`: a load at a point across
/// the same width as a source, one along the wire on the currents there. A load naming no segment, or a
/// Laplace load that cannot be evaluated here, is refused rather than dropped.
///
/// Every refusal is [`mpie_plan`]'s, which the remedy check shares
/// ([`mpie_takes_deck`]); only the numerics are here.
pub fn solve_mpie_session(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    freq_hz: f64,
    laplace: &[crate::loads::LaplaceLoad],
) -> Result<Vec<Complex64>, MpieSessionError> {
    let MpiePlan {
        mesh,
        feeds,
        lumped,
        spread,
    } = mpie_plan(deck, segs, ground, freq_hz, laplace)?;
    let currents = mesh
        .solve(ground, &feeds, &lumped, &spread)
        .map_err(MpieSessionError::Solve)?;
    // The MPIE had no finiteness check anywhere: a diverged solve whose feed
    // current happened to stay finite printed NaN rows for every other segment
    // (FND-126).
    crate::check_currents_finite(&currents).map_err(MpieSessionError::NonFiniteCurrents)?;
    Ok(currents)
}

/// Whether the MPIE takes `deck` as written: [`mpie_plan`] on the MPIE's own
/// geometry ([`crate::geometry::build_deck_geometry`] — not the Hallén mesh,
/// whose free-end thirds make an end feed look interior), the deck's ground, its
/// lowest frequency (the ground-contact tolerance, 1e-6 λ, is widest there) and its
/// highest (a segment is longest there in wavelengths), and
/// no loads from outside the deck. False for a deck with no frequency, which
/// nothing solves.
///
/// What a remedy naming the MPIE asks, so the advice cannot outrun the solve: a
/// deck-only check recommended the MPIE for an end-fed arc, a feed between two
/// junctions and a wire on the ground, each of which the MPIE then refused
/// (FND-276). Refusals only the numerics raise (a singular matrix, non-finite
/// currents) are not foreseen.
pub fn mpie_takes_deck(deck: &NecDeck) -> bool {
    let Ok(segs) = crate::geometry::build_deck_geometry(deck) else {
        return false;
    };
    let ground = crate::ground_model_from_deck(deck);
    let frequencies = crate::frequencies_hz(deck);
    [f64::min, f64::max]
        .map(|pick: fn(f64, f64) -> f64| frequencies.iter().copied().reduce(pick))
        .into_iter()
        .all(|f| f.is_some_and(|f| mpie_plan(deck, &segs, &ground, f, &[]).is_ok()))
}

/// What [`solve_mpie_session`] would refuse `deck` for at `freq_hz`, before any
/// numerics run: [`mpie_plan`]'s refusal. `segs` must be the MPIE's geometry
/// ([`crate::geometry::geometry_for`] with the MPIE). For a frontend that refuses
/// before queueing a sweep, so the queue does not fail on its first point.
pub fn mpie_refusal(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    freq_hz: f64,
) -> Option<MpieSessionError> {
    mpie_plan(deck, segs, ground, freq_hz, &[]).err()
}

/// Everything [`solve_mpie_session`] decides before its numerics: the wire graph,
/// the feeds as (segment, volts along it), the loads at a point and those along the wire.
pub(crate) struct MpiePlan {
    mesh: CutMesh,
    feeds: Vec<(usize, Complex64)>,
    lumped: Vec<Complex64>,
    spread: Vec<Complex64>,
}

/// Every refusal of the MPIE solve, in its order, and none of its numerics — the
/// one copy the solve and the remedy check ([`mpie_takes_deck`]) read.
pub(crate) fn mpie_plan(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    freq_hz: f64,
    laplace: &[crate::loads::LaplaceLoad],
) -> Result<MpiePlan, MpieSessionError> {
    if let Some(u) = mpie_unsupported(deck) {
        return Err(MpieSessionError::Unsupported(u));
    }
    // Checked here, not only by `pre_solve_error`: `build_loads` gives a card that
    // names no segment zero load, so a caller that skipped the pre-solve check
    // would solve the antenna unloaded (FND-161, FND-204).
    for card in &deck.cards {
        if let Card::Ld(ld) = card {
            if let Some(problem) = crate::loads::ld_card_problem(ld, segs) {
                return Err(MpieSessionError::Load(problem));
            }
        }
    }
    if let Some(problem) = crate::loads::laplace_load_error(laplace, segs) {
        return Err(MpieSessionError::Load(problem));
    }
    let (loads, laplace_warnings) = crate::loads::run_load_diagonal(deck, segs, freq_hz, laplace);
    if let Some(problem) = laplace_warnings.first() {
        return Err(MpieSessionError::Load(format!("--loads-config: {problem}")));
    }
    // Delta gaps only (`EX` types 0 and 5). The older `!is_plane_wave()` test
    // admitted a type-4 current source and any unrecognised type, and was safe
    // only because callers happened to reject those first (FND-037) — a shared
    // function may not depend on what its callers checked.
    //
    // EVERY delta gap. This drove `first_delta_gap_feedpoint` alone, so a second
    // source was dropped while the reporting still priced it: two parallel
    // dipoles, both fed, answered 42.69 + j77.76 and 15.73 − j118.01 against
    // Hallén's 142.48 + j25.73 on both (nec2c 145.37 + j34.69), exit 0 (FND-202).
    let geom = geometry_from_segments(segs);
    // Before the feeds: a wire touching the ground looks like a free end to the
    // feed placement, which would refuse it for the wrong reason (FND-228).
    if let Some(e) = crate::mpie::ground_contact_error(&geom, freq_hz, ground) {
        return Err(MpieSessionError::Solve(e));
    }
    // "At a free end" is the Hallén caveat's predicate (FND-294), on the deck
    // geometry the MPIE solves. Ungrounded: the plane is not part of the MPIE's
    // wire graph, and a wire touching it was refused just above.
    let at_end = crate::geometry::at_free_end(segs, false);
    let mut feeds: Vec<(usize, Complex64)> = Vec::new();
    // One feed per driven segment, with the drive NEC-2 gives it (FND-305): two
    // type-0 cards on one segment are the last card, not their sum.
    let driven = crate::excitation::driven_segments(deck, segs).map_err(|e| match e {
        crate::excitation::ExcitationError::SegmentNotFound { tag, segment } => {
            MpieSessionError::DrivenSegmentNotFound { tag, segment }
        }
        // An unrecognised `EX` type: refused with the excitation builder's own
        // sentence, as the Hallén route does. Every frontend refuses it first
        // (`build_excitation`), but `NoVoltageSource` here would name a fault the
        // deck does not have — it HAS a voltage source (FND-305 review).
        e @ crate::excitation::ExcitationError::UnsupportedType { .. } => {
            MpieSessionError::Excitation(e.to_string())
        }
    })?;
    for (driven_idx, volts) in driven.sources() {
        // Named as the segment it resolved to: a tag-0 card names an absolute
        // segment (FND-282), and several cards may name this one.
        let (seg_tag, seg_index) = (segs[driven_idx].tag, segs[driven_idx].tag_index);
        // A free end carries no basis, so a source there has nothing to drive but
        // the next node — the current read on the end segment is half of it, and
        // the answer stays 20–37 % from nec2c however fine the mesh (FND-228).
        if at_end[driven_idx] {
            return Err(MpieSessionError::EndSegmentFeed {
                tag: seg_tag,
                segment: seg_index,
            });
        }
        if feed_node_for_segment(&geom, driven_idx).is_none() {
            return Err(MpieSessionError::NoInteriorNode {
                tag: seg_tag,
                segment: seg_index,
            });
        }
        feeds.push((driven_idx, volts));
    }
    if feeds.is_empty() {
        return Err(MpieSessionError::NoVoltageSource);
    }
    // A load at a point sits on a node of its own, as a source does; one along the wire is
    // projected on the currents that are there.
    let mut at_a_point = deck.clone();
    at_a_point
        .cards
        .retain(|c| matches!(c, Card::Ld(ld) if matches!(ld.load_type, 0 | 1 | 4)));
    let (lumped, _) = crate::loads::run_load_diagonal(&at_a_point, segs, freq_hz, laplace);
    let spread = loads.iter().zip(&lumped).map(|(all, l)| all - l).collect();
    let fed: Vec<usize> = feeds.iter().map(|f| f.0).collect();
    let loaded: Vec<usize> = (0..segs.len())
        .filter(|&i| lumped[i] != Complex64::new(0.0, 0.0))
        .collect();
    // On a segment well under a radius the load's current is lost in the reduced kernel: on a
    // 5 cm wire 100 kohm is half lost at 0.5 radii and read as no load at 0.25. The bound is
    // the feed's (`source_risk_geometry_error`), not one measured for loads.
    if let Some((s, radii)) = loaded
        .iter()
        .map(|&i| (&segs[i], segs[i].deck_length() / segs[i].radius))
        .find(|(_, radii)| *radii < crate::validate::MIN_LENGTH_TO_RADIUS_RATIO)
    {
        return Err(MpieSessionError::ShortLoadedSegment {
            tag: s.tag,
            segment: s.tag_index,
            radii,
        });
    }
    let mesh = CutMesh::new(&geom, &fed, &loaded, freq_hz).map_err(|e| match e {
        MpieError::SegmentTooLong {
            segment,
            wavelengths,
        } => MpieSessionError::SegmentTooLong {
            tag: segs[segment].tag,
            segment: segs[segment].tag_index,
            wavelengths,
        },
        e => MpieSessionError::Solve(e),
    })?;
    Ok(MpiePlan {
        mesh,
        feeds,
        lumped,
        spread,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excitation::first_delta_gap_feedpoint;
    use nec_parser::parse;

    fn deck_of(text: &str) -> NecDeck {
        parse(text).expect("deck parses").deck
    }

    const DIPOLE: &str =
        "GW 1 41 0 0 -5.2782 0 0 5.2782 0.001\nGE 0\nFR 0 1 0 0 14.2 0\nEX 0 1 21 0 1.0 0.0\nEN\n";

    #[test]
    fn a_plain_voltage_source_deck_is_supported() {
        assert_eq!(mpie_unsupported(&deck_of(DIPOLE)), None);
    }

    #[test]
    fn a_plane_wave_deck_is_refused() {
        let deck = deck_of(&DIPOLE.replace("EX 0 1 21 0 1.0 0.0", "EX 1 1 1 0 0.0 0.0"));
        assert_eq!(mpie_unsupported(&deck), Some(MpieUnsupported::PlaneWave));
    }

    #[test]
    fn a_current_source_deck_is_refused() {
        // FND-037: the old `!is_plane_wave()` feedpoint test accepted a type-4
        // source, so this deck would have been *solved* — as though the impressed
        // current were a 1 V delta gap — had the refusal stayed in the CLI.
        let deck = deck_of(&DIPOLE.replace("EX 0 1 21 0 1.0 0.0", "EX 4 1 21 0 1.0 0.0"));
        assert_eq!(
            mpie_unsupported(&deck),
            Some(MpieUnsupported::CurrentSource)
        );
    }

    #[test]
    fn unstampable_cards_are_refused_by_name() {
        for (card, name) in [
            ("TL 1 21 1 22 50.0 1.0 0 0 0 0", "TL (transmission line)"),
            ("NT 1 21 1 22 0.0 0.0 0.0 0.0 0.0 0.0", "NT (network)"),
        ] {
            let deck = deck_of(&DIPOLE.replace("GE 0", &format!("GE 0\n{card}")));
            assert_eq!(
                mpie_unsupported(&deck)
                    .as_ref()
                    .map(MpieUnsupported::subject),
                Some(name),
                "{card} must be refused by name"
            );
        }
    }

    #[test]
    fn a_type_5_source_can_drive_the_mpie() {
        // Type 5 is a delta gap everywhere else in the solver; the feedpoint-role
        // seam must agree, or the MPIE refuses a deck the Hallén path solves.
        let deck = deck_of(&DIPOLE.replace("EX 0 1 21 0 1.0 0.0", "EX 5 1 21 0 1.0 0.0"));
        assert_eq!(mpie_unsupported(&deck), None);
        assert!(first_delta_gap_feedpoint(&deck).is_some());
    }

    #[test]
    fn an_unrecognised_excitation_is_not_a_voltage_source() {
        // The old feedpoint lookup took anything that was not a plane wave, so an
        // unrecognised `EX` type was driven as a 1 V delta gap. It must now be a
        // refusal, not a silent reinterpretation.
        let deck = deck_of(&DIPOLE.replace("EX 0 1 21 0 1.0 0.0", "EX 9 1 21 0 1.0 0.0"));
        assert!(
            first_delta_gap_feedpoint(&deck).is_none(),
            "an unrecognised EX type must not be treated as a delta gap"
        );
    }

    #[test]
    fn an_unrecognised_excitation_is_refused_by_the_solve() {
        // FND-037 at the solve, not just at the lookup. `mpie_unsupported` names
        // only plane waves, current sources and unstampable cards, so an
        // unrecognised `EX` type reaches the feedpoint lookup — where the old
        // `!is_plane_wave()` test accepted it and drove the geometry with whatever
        // voltage fields the card happened to carry. Refusal is the only honest
        // answer for an excitation the solver does not recognise.
        let deck = deck_of(&DIPOLE.replace("EX 0 1 21 0 1.0 0.0", "EX 9 1 21 0 1.0 0.0"));
        assert_eq!(
            mpie_unsupported(&deck),
            None,
            "the guard does not cover this"
        );
        let segs = crate::build_geometry(&deck).expect("geometry builds");
        let err = solve_mpie_session(&deck, &segs, &GroundModel::FreeSpace, 14.2e6, &[])
            .expect_err("an unrecognised EX type must not silently drive the MPIE");
        // Refused with the excitation builder's own sentence, naming the card
        // (FND-305 review): `NoVoltageSource` said only that none was found.
        assert!(
            matches!(&err, MpieSessionError::Excitation(m) if m.contains("I1=9")),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn the_refusal_travels_with_the_solve() {
        // The guard is inside `solve_mpie_session`, not merely beside it: a caller
        // that forgets `mpie_unsupported` still cannot solve a network deck.
        let deck = deck_of(&DIPOLE.replace("GE 0", "GE 0\nTL 1 21 1 22 50.0 1.0 0 0 0 0"));
        let segs = crate::build_geometry(&deck).expect("geometry builds");
        let err = solve_mpie_session(&deck, &segs, &GroundModel::FreeSpace, 14.2e6, &[])
            .expect_err("a loaded deck must be refused by the solve itself");
        assert!(
            matches!(
                err,
                MpieSessionError::Unsupported(MpieUnsupported::UnstampableCard(_))
            ),
            "unexpected error: {err}"
        );
    }
}
