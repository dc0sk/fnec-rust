// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Frontend-agnostic validation and diagnostics.
//!
//! Almost everything here is **pre-solve**: a pure function of
//! `(&NecDeck, &[Segment], &GroundModel, freq_hz)` that answers whether a deck may
//! be solved and what caveats its result will carry. The one exception is
//! [`negative_resistance_warning`], which reads a solved impedance; it lives here
//! because the reasoning it needs already does, and it is documented as the
//! exception rather than quietly widening the module's contract.
//!
//! These checks used to live inside the CLI binary, where the GUI and the Python
//! bindings could not reach them — so a deck that the CLI refused outright (wires
//! crossing mid-span, a source on a degenerate segment, a wire buried in an active
//! ground) solved silently and wrongly on the other two frontends. They are pure
//! functions of `(&NecDeck, &[Segment], &GroundModel, freq_hz)`, the tuple every
//! frontend already has, and they *return* diagnostics rather than printing them,
//! so a CLI can write them to stderr and a GUI can render them in a panel.
//!
//! Severity follows [`nec_model::DiagnosticLevel`]: an `Error` means the geometry
//! is outside the solver's supported class and the solve must not run;
//! a `Warning` means the solve runs but its result carries a caveat.

use nec_model::card::{Card, ExCard, FeedpointRole};
use nec_model::deck::NecDeck;
use nec_model::{DiagnosticLevel, ValidationDiagnostic};

use crate::geometry::{
    classify_unsupported_topology, detect_wire_junctions, merge_collinear_wire_endpoints,
    UnsupportedTopology, RADIUS_STEP_RATIO,
};
use crate::surface_wave::{GroundSolved, GroundSolver};
use crate::{GroundModel, Segment};
use num_complex::Complex64;

use crate::constants::C0;

pub fn points_close(a: [f64; 3], b: [f64; 3], eps: f64) -> bool {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt() <= eps
}

/// Wires nearer than their radii that nothing joins there (FND-534): solved as not
/// connected, as in NEC-2, which a deck drawn so rarely means. A dipole crossed so by a
/// wire reads 45 Ω of reactance for the joined antenna's 101. The same text on every
/// solver and frontend.
pub fn unjoined_touch_warning(segs: &[Segment]) -> Option<String> {
    let t = crate::geometry::unjoined_touch(segs)?;
    let [(ta, sa), (tb, sb)] = t.at;
    let [x, y, z] = t.point;
    let others = match t.others {
        0 => String::new(),
        1 => "; 1 other pair of segments is as close".into(),
        n => format!("; {n} other pairs of segments are as close"),
    };
    Some(format!(
        "wires closer than their radii without a joint: tag {ta} segment {sa} and tag {tb} \
         segment {sb} come within {:.3e} m of each other at ({x:.4}, {y:.4}, {z:.4}) m, less \
         than the sum of their radii ({:.3e} m). Wires are joined only where segment ends \
         meet, as in NEC-2, so these are solved as not connected there. If they should be \
         connected, end both wires at that point; if not, move them more than {:.3e} m apart \
         (FND-534){others}",
        t.gap, t.radii, t.radii,
    ))
}

/// A wire end above an active ground, nearer to it than its radius and not joined to it
/// (FND-539), as in NEC-2, which joins an end to the ground within a thousandth of its
/// segment. Nothing jumps at the radius; it tells an end meant to stand on the ground from
/// one meant to hang over it. A vertical of 2.5 m, 1 mm radius, fed at a third of its
/// height over `GN 1` reads 52.81 + j29.66 Ω standing on it and 25.00 − j719.42 with its
/// base half a millimetre up. The remedy is what the program then does: a contact needs
/// `GE 1`, perfect ground and a Hallén solver.
pub fn low_end_warning(deck: &NecDeck, segs: &[Segment], ground: &GroundModel) -> Option<String> {
    if matches!(ground, GroundModel::FreeSpace) {
        return None;
    }
    let low = crate::geometry::low_ends(segs);
    let height = |i: usize| segs[i].start[2].min(segs[i].end[2]);
    let first = *low
        .iter()
        .min_by(|&&i, &&j| (height(i) / segs[i].radius).total_cmp(&(height(j) / segs[j].radius)))?;
    let s = &segs[first];
    let name = |i: usize| (segs[i].tag, segs[i].deck_number());
    let others: std::collections::BTreeSet<_> = low.iter().map(|&i| name(i)).collect();
    let others = match others.len() - 1 {
        0 => String::new(),
        1 => "; 1 other segment is as low".into(),
        n => format!("; {n} other segments are as low"),
    };
    let ((tag, seg), h, r) = (name(first), height(first), s.radius);
    let level = s.start[2].max(s.end[2]) < r && s.direction[2].abs() < 0.5;
    let what = if level { "lies" } else { "ends" };
    let raise = format!("raise it more than {r:.3e} m above the plane");
    let remedy = if level {
        format!("A wire cannot be solved in the plane itself: {raise}")
    } else if !matches!(ground, GroundModel::PerfectConductor) {
        format!(
            "A wire joined to a finite ground is refused here: {raise}, or use `GN 1` with the \
             ground's loss as a load at the base"
        )
    } else {
        let ge = crate::geometry::ge_flag(deck);
        let stand = match ge {
            1 => "put that end at z = 0".to_string(),
            _ => format!("put that end at z = 0 and set `GE 1` (it is {ge})"),
        };
        format!(
            "If it should stand on the ground, {stand}, which the Hallén solvers take and \
             `--solver mpie` does not; if not, {raise}"
        )
    };
    Some(format!(
        "tag {tag} segment {seg} {what} {h:.3e} m above the ground plane, less than its radius \
         ({r:.3e} m), and is solved as not connected to it: as in NEC-2, only an end within a \
         thousandth of its segment ({:.3e} m) is on the ground. {remedy} (FND-539){others}",
        crate::geometry::NEC_SMIN * s.whole_length()
    ))
}

/// The segments with a feedpoint, a network port or a lumped load, each once, with what it
/// has.
fn gap_segments(deck: &NecDeck, segs: &[Segment]) -> Vec<(&'static str, usize)> {
    let mut on: Vec<(&'static str, usize)> = driven_feeds(deck, segs)
        .iter()
        .map(|d| ("the feedpoint", d.idx))
        .collect();
    let ports = crate::network::port_segments(deck, segs).unwrap_or_default();
    on.extend(
        ports
            .iter()
            .flat_map(|c| [c.seg_a, c.seg_b])
            .map(|i| ("the network port", i)),
    );
    for card in &deck.cards {
        // Types 0, 1 and 4 put a component on each segment; 2, 3 and 5 are the wire's own
        // loss, per metre.
        let nec_model::card::Card::Ld(ld) = card else {
            continue;
        };
        if matches!(ld.load_type, 0 | 1 | 4) {
            let at = (0..segs.len()).filter(|&i| crate::loads::segment_matches(ld, segs, i));
            on.extend(at.map(|i| ("the load", i)));
        }
    }
    let mut seen = std::collections::HashSet::new();
    on.retain(|&(_, i)| seen.insert(i));
    on
}

/// A feedpoint, a network port or a lumped load on a segment that shares its metal with
/// another wire or an image, as beside a joint of a few degrees cut fine or on a thin wire's
/// first piece off a thick mast (FND-540). Where in there the gap acts is nothing a
/// thin-wire model knows. On 400 joints the solvers part by up to eight times at 3 and 10°
/// and agree within 7 % from 30°.
pub fn buried_drive_warning(deck: &NecDeck, segs: &[Segment]) -> Option<String> {
    let on = gap_segments(deck, segs);
    let pec = matches!(
        crate::geometry::ground_model_from_deck(deck),
        GroundModel::PerfectConductor
    );
    let at: Vec<usize> = on.iter().map(|&(_, i)| i).collect();
    // A wire end named by `low_end_warning` lies on its image as a matter of course.
    let low = if pec {
        crate::geometry::low_ends(segs)
    } else {
        Vec::new()
    };
    let shared = crate::geometry::shared_metal(segs, |i| pec && !low.contains(&i), &at);
    let mut found = on.iter().zip(shared).filter_map(|(o, m)| Some((o, m?)));
    let (&(what, i), m) = found.next()?;
    let others = match found.count() {
        0 => String::new(),
        1 => "; 1 other segment with a feed, port or load lies so".into(),
        n => format!("; {n} other segments with a feed, port or load lie so"),
    };
    let s = &segs[i];
    Some(format!(
        "{what} on tag {} segment {} is inside the metal of another wire, or that wire inside \
         its own: the segment's middle is {:.3e} m from the axis of {}the straight wire that \
         starts at tag {} segment {} (radii {:.3e} m and {:.3e} m). No thin-wire solver can \
         say what a gap or component does in there: where the two part by a few degrees the \
         solvers here differ several times over, from 30 degrees by a few percent. Put it on \
         a segment clear of that wire, or use longer segments (FND-540){others}",
        s.tag,
        s.deck_number(),
        m.depth,
        if m.image { "the ground image of " } else { "" },
        m.wire.0,
        m.wire.1,
        s.radius,
        m.radius,
    ))
}

/// Parallel wires, or a level wire over perfect ground, so close that the current
/// crowds to the facing sides (FND-274, FND-516), which no solver here models
/// ([`crate::geometry::CROWDING_RADII`]). A caveat, not a refusal: the deck is legal,
/// and wires that carry like currents are not touched by it. The same text on every
/// solver and frontend.
pub fn current_crowding_warning(segs: &[Segment], ground: &GroundModel) -> Option<String> {
    let pec = matches!(ground, GroundModel::PerfectConductor);
    let crowded = |segs: &[Segment], image: bool| {
        crate::geometry::close_parallel_segments(
            segs,
            image,
            crate::geometry::CloseParallel::crowds,
        )
    };
    // Beside its image, a wire named by `low_end_warning` has had its line.
    let p = crowded(segs, false).or_else(|| {
        let low = if pec {
            crate::geometry::low_ends(segs)
        } else {
            return None;
        };
        let rest = segs.iter().enumerate().filter(|(i, _)| !low.contains(i));
        crowded(&rest.map(|(_, s)| s.clone()).collect::<Vec<_>>(), true)
    })?;
    Some(format!(
        "{}, {:.1} times the sum of their radii: opposite currents crowd to the facing sides \
         of wires this close, which no solver here models; the reactance of such a line reads \
         14 % high at 1.5 times, 5 % at 2 and 2 % at 3 in the default basis, and 20, 8 and \
         2 % in the other solvers (FND-274). Wires that touch are better \
         modelled as one conductor",
        beside(&p),
        p.spacing / p.radii,
    ))
}

/// A `GH` whose turns are so close that charge and current gather on the facing sides
/// (FND-589). Its own sentence, as the turns of a coil are no line with opposite currents:
/// the charge between them is what reads wrong. The figures are from
/// a calculation with charge free to move round the wire, and a second of another build.
fn close_turns_warning(deck: &NecDeck) -> Option<String> {
    let (tag, d) = deck
        .cards
        .iter()
        .filter_map(|c| match c {
            Card::Gh(gh) => Some((gh.tag, crate::geometry::helix_turn_spacing(gh)?)),
            _ => None,
        })
        .filter(|&(_, d)| (1.0..crate::geometry::CROWDING_RADII).contains(&d))
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(format!(
        "the turns of the GH on tag {tag} are {d:.1} wire diameters apart: charge and current \
         gather on the facing sides of turns this close, which no solver here models. The \
         capacitance between turns reads about 30 % low at 1.2 diameters, 12 % at 1.6 and 3 % \
         at 3; a coil of 10 turns read its self-resonance 10, 3.5 and 1 % high and its \
         inductance up to 4 % high (FND-589)"
    ))
}

/// `wires tag 1 and tag 2 run parallel 5.000e-3 m apart`, or the same of an image.
fn beside(p: &crate::geometry::CloseParallel) -> String {
    let (a, b) = p.tags;
    if !p.image {
        format!(
            "wires tag {a} and tag {b} run parallel {:.3e} m apart",
            p.spacing
        )
    } else if a == b {
        format!(
            "wire tag {a} and its image in the ground run parallel {:.3e} m apart",
            p.spacing
        )
    } else {
        format!(
            "wire tag {a} and the image of tag {b} in the ground run parallel {:.3e} m apart",
            p.spacing
        )
    }
}

/// What the pulse matrix does not resolve because two wires are close: it sums each
/// segment as eight points. Parallel wires and wires over perfect ground (FND-274,
/// FND-516), and wires that cross without meeting (FND-532), one line for each kind.
/// The linear basis and the MPIE integrate both, and get neither.
fn close_wires_in_pulse_warnings(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    linear_remedy: Option<&str>,
) -> Vec<String> {
    let pec = matches!(ground, GroundModel::PerfectConductor);
    let remedy = linear_remedy
        .filter(|_| crate::hallen_session::linear_unimplemented(deck, segs).is_none())
        .map(|r| format!("; {r}"))
        .unwrap_or_default();
    let parallel = crate::geometry::close_parallel_segments(
        segs,
        pec,
        crate::geometry::CloseParallel::under_pulse_rule,
    )
    .map(|p| {
        format!(
            "{}, {:.3} of a segment ({:.3e} m): the pulse basis sums a segment as eight \
                 points and can be off by tens of percent or more this close (FND-274){remedy}",
            beside(&p),
            p.spacing / p.segment,
            p.segment
        )
    });
    let crossing = crate::geometry::close_crossing(segs).map(|c| {
        let [(ta, sa), (tb, sb)] = c.at;
        format!(
            "tag {ta} segment {sa} and tag {tb} segment {sb} cross {:.3e} m apart without \
             meeting, {:.3} of a segment ({:.3e} m): the pulse basis sums a segment as eight \
             points and can be off by tens of percent or more this close (FND-532){remedy}",
            c.gap,
            c.gap / c.segment,
            c.segment
        )
    });
    parallel.into_iter().chain(crossing).collect()
}

/// The narrowest joint at which the pulse basis is off ([`crate::geometry::narrow_joints`],
/// FND-541), on perfect ground of a wire with its image too. The linear basis is within 2 %
/// of the MPIE at such joints.
fn narrow_joint_in_pulse_warning(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    linear_remedy: Option<&str>,
) -> Option<String> {
    let on = gap_segments(deck, segs);
    let driven: Vec<usize> = on.iter().map(|&(_, i)| i).collect();
    let doubled = crate::ground_contact::doubled_segments(segs, ground);
    let all = match &doubled {
        Ok(Some((both, _))) => both,
        _ => segs,
    };
    let n = segs.len();
    // Each joint once: not the image of one, nor `b` beside the image of `a` as well.
    let mut found = crate::geometry::narrow_joints(all, &driven)
        .into_iter()
        .filter(|j| {
            let (a, b) = (j.at[0].min(j.at[1]), j.at[0].max(j.at[1]));
            a < n && (b < n || b - n >= a)
        });
    let joint = found.next()?;
    let more = match found.count() {
        0 => String::new(),
        1 => " (1 other joint is as narrow)".into(),
        k => format!(" ({k} other joints are as narrow)"),
    };
    let name = |i: usize| {
        let s = &segs[i % n];
        let of = if i < n { "" } else { "the image of " };
        format!("{of}tag {} segment {}", s.tag, s.deck_number())
    };
    let why = match joint.driven {
        None => format!(" and differ {:.1} times in length", joint.ratio),
        Some(d) => {
            let what = on.iter().find(|o| o.1 == d).map_or("a gap", |o| o.0);
            format!(", with {what} on {} beside the joint", name(d))
        }
    };
    let remedy = linear_where_it_solves(deck, segs, linear_remedy)
        .map(|r| format!("; {r}"))
        .unwrap_or_default();
    Some(format!(
        "{} and {} meet at {:.1} degrees{why}{more}: the pulse basis can be off by several \
         percent at such a joint, and by tens of percent or more where the angle is a few \
         degrees (FND-541){remedy}",
        name(joint.at[0]),
        name(joint.at[1]),
        joint.angle,
    ))
}

/// Every caveat that holds whatever the solver, and the only list of them: the
/// `FR` caveats (`superseded_frequency_warnings`) when the run solves the
/// deck's own `FR` cards, then the geometry's ([`unjoined_touch_warning`],
/// [`current_crowding_warning`], FND-274; `close_turns_warning`, FND-589) and the
/// warning for each `EX` card NEC-2 overrides ([`overridden_source_warnings`],
/// FND-305), which describes the drive every solver applies. The CLI prints it
/// once per run (above `--hosts`, so a distributed run carries it), the probe
/// behind `converge` and `sweep --resonance` prints it, and [`diagnose`] returns
/// it for the GUI and the bindings, on Hallén and the MPIE alike. Last comes
/// the coarse-mesh warning ([`coarse_mesh_warning`], FND-504), which judges the
/// deck's own mesh at the run's highest frequency, not `segs`.
///
/// With [`RunFrequencies::Given`] the `FR` caveats are left out: a list that
/// replaces every `FR` card (`--sweep-config`, the GUI's sweep range) makes a
/// sentence about which card governs name frequencies that never run (FND-210).
/// They were once read separately, beside this list, and the probe that asked
/// for this list alone never printed them (FND-390).
pub fn solver_neutral_warnings(
    deck: &NecDeck,
    segs: &[Segment],
    frequencies: RunFrequencies<'_>,
) -> Vec<String> {
    let mut out = match frequencies {
        RunFrequencies::Deck => superseded_frequency_warnings(deck),
        RunFrequencies::Given { .. } => Vec::new(),
    };
    let ground = crate::geometry::ground_model_from_deck(deck);
    // The line on crowding speaks of opposite currents, and the turns of a coil carry like
    // ones: they have `close_turns_warning`. The Hallén mesh has a wire a piece of a `GH`,
    // so the crowding of a deck with one is asked of its own segments, where a helix is
    // one wire, as the MPIE asks it (FND-587).
    let curved = deck
        .cards
        .iter()
        .any(|c| matches!(c, Card::Ga(_) | Card::Gh(_)));
    let own = curved
        .then(|| crate::geometry::build_deck_geometry(deck).ok())
        .flatten();
    out.extend(unjoined_touch_warning(segs));
    out.extend(current_crowding_warning(
        own.as_deref().unwrap_or(segs),
        &ground,
    ));
    out.extend(close_turns_warning(deck));
    out.extend(low_end_warning(
        deck,
        segs,
        &crate::geometry::ground_model_from_deck(deck),
    ));
    out.extend(buried_drive_warning(deck, segs));
    out.extend(overridden_source_warnings(deck, segs));
    out.extend(coarse_mesh_warning(deck, frequencies));
    out
}

/// FND-504: one line when, at the run's highest usable frequency, some segment
/// of the deck's own mesh ([`crate::geometry::build_deck_geometry`]) is longer
/// than λ / [`crate::geometry::COARSE_SEGMENTS_PER_WAVELENGTH`]
/// ([`crate::geometry::coarse_segments`]). Not the solved segments: the Hallén
/// geometry cuts each free-end segment in three, which would hide a coarse end.
///
/// `None` when the geometry does not build (its error is reported by its own
/// path), when the run has no usable frequency, or when no segment is coarse. On
/// every solver and frontend, through [`solver_neutral_warnings`], so the text gives a
/// figure for each and no remedy that belongs to one frontend (FND-504, FND-527).
pub fn coarse_mesh_warning(deck: &NecDeck, frequencies: RunFrequencies<'_>) -> Option<String> {
    let segs = crate::geometry::build_deck_geometry(deck).ok()?;
    let f = match frequencies {
        RunFrequencies::Deck => {
            crate::frequency::highest_usable_hz(&crate::frequency::frequencies_hz(deck))
        }
        RunFrequencies::Given { hz, .. } => crate::frequency::highest_usable_hz(hz),
    }?;
    let wavelength = C0 / f;
    let c = crate::geometry::coarse_segments(&segs, wavelength)?;
    let s = &segs[c.longest];
    let n_tag = segs.iter().filter(|t| t.tag == s.tag).count();
    let k = (n_tag as f64 * s.length * crate::geometry::COARSE_SEGMENTS_PER_WAVELENGTH / wavelength
        - 1e-6)
        .ceil() as u64;
    // FND-558: past this the near field is finite and no more.
    let near = if c.length_lambda > crate::farfield::NEAR_FIELD_LONGEST_SEGMENT
        && deck
            .cards
            .iter()
            .any(|c| matches!(c, Card::Ne(_) | Card::Nh(_)))
    {
        "; NE/NH fields mean nothing at the frequencies where a segment is longer than λ/3"
    } else {
        ""
    };
    Some(format!(
        "coarse mesh: tag {tag} segment {seg} is {len_lambda:.3} λ long at {f_mhz:.3} MHz, \
         and {n_coarse} of the deck's {n_total} segments are longer than λ/20; such \
         a mesh is less exact — a 1 λ wire in 5 segments reads its admittance 2 % off by \
         default, 4 % in the MPIE and 45 % in the pulse basis (FND-504) — use at least {k} segments on tag {tag}{near}",
        tag = s.tag,
        seg = s.tag_index,
        len_lambda = c.length_lambda,
        f_mhz = f / 1e6,
        n_coarse = c.count,
        n_total = segs.len(),
    ))
}

/// Two segments' nearest points, `dist` apart at the fractions `s` and `t`, are one point
/// inside both: the pair [`segment_intersection_error`] refuses.
pub(crate) fn is_exact_crossing(dist: f64, s: f64, t: f64) -> bool {
    const CROSS_EPS: f64 = 1.0e-7;
    const INTERIOR_EPS: f64 = 1.0e-6;
    let interior = |u: f64| u > INTERIOR_EPS && u < 1.0 - INTERIOR_EPS;
    dist <= CROSS_EPS && interior(s) && interior(t)
}

pub fn segment_intersection_error(segs: &[Segment]) -> Option<String> {
    const TOUCH_EPS: f64 = 1.0e-9;

    for i in 0..segs.len() {
        for j in (i + 1)..segs.len() {
            let a = &segs[i];
            let b = &segs[j];

            // Endpoint junctions are legal, and so are same-wire neighbours (they
            // share an endpoint). No pair is skipped for its TAG (FND-343): two
            // wires crossing on one tag are the same unsupported geometry as on
            // two, and a pair inside one straight wire cannot qualify (collinear
            // pairs take the parallel branch, whose closest point is an end).
            if segments_share_endpoint(a, b, TOUCH_EPS) {
                continue;
            }

            let (dist, s, t) = segment_closest_distance_and_params(a.start, a.end, b.start, b.end);
            if is_exact_crossing(dist, s, t) {
                return Some(format!(
                    "unsupported intersecting-wire geometry between tag {} seg {} and tag {} seg {}; only endpoint junctions are currently supported",
                    a.tag, a.tag_index, b.tag, b.tag_index
                ));
            }
        }
    }

    None
}

/// The shortest segment, in wire radii, that fnec will drive or build from a
/// taper: below it the thin-wire kernel both codes use is outside its validity
/// (a 5 m GC taper of RDEL 0.6, whose last segment is 0.07 radii, reads
/// 125.33 + j56.663 Ω in nec2c and 123.13 + j37.435 in fnec, fed far from it).
/// One bound for the source check and the GC
/// check, so they cannot drift apart.
pub const MIN_LENGTH_TO_RADIUS_RATIO: f64 = 2.0;

pub fn source_risk_geometry_error(deck: &NecDeck, segs: &[Segment]) -> Option<String> {
    // Only a DRIVEN source sits on a segment and carries this risk (FND-035).
    // This used to iterate every `EX` card with no type filter, so a plane wave —
    // whose tag/segment fields carry NTHETA and NPHI, not a driven segment —
    // could collide with a short fat segment's `(tag, index)` and produce a hard
    // rejection of a valid receive deck, on every frontend, complaining about a
    // source that is not there.
    for (ex, _role) in crate::excitation::feedpoints(deck) {
        let Some(seg) = crate::find_deck_segment(segs, ex.tag, ex.segment).map(|i| &segs[i]) else {
            continue;
        };

        if seg.radius <= 0.0 {
            continue;
        }

        // The deck segment's length: refinement (FND-227) makes the fed segment a
        // third as long, and a feed that passed before must pass after.
        let length_to_radius = seg.deck_length() / seg.radius;
        if length_to_radius < MIN_LENGTH_TO_RADIUS_RATIO {
            return Some(format!(
                "unsupported source-risk geometry: EX on tiny segment tag {} seg {} (length={:.6e} m, radius={:.6e} m, L/r={:.3}). Increase segment length or reduce wire radius; tiny-loop/source-risk classes are deferred",
                ex.tag,
                ex.segment,
                seg.deck_length(),
                seg.radius,
                length_to_radius,
            ));
        }
    }

    None
}

pub fn buried_wire_geometry_error(segs: &[Segment], ground: &GroundModel) -> Option<String> {
    // Wires touching PEC ground are solved by explicit images (FND-082); the
    // shapes that cannot be are refused by the same function the solve uses.
    // Finite ground has no trustworthy contact model, and no reference to build
    // one against: nec2c's own answer for a wire reaching a lossy ground does not
    // converge. A base-fed λ/4 vertical (5.28 m, r = 1 mm, 14.2 MHz) on GN 2
    // (εr 13, σ 0.005) reads R = 154, 254, 454, 851, 1627 Ω at 21, 41, 81, 161,
    // 321 segments — about doubling per mesh doubling — and fed 1.32 m up its X
    // still drifts −209 → −854 Ω; on GN 1 the same wire converges to
    // 39.8 + j23.1 Ω (measured 2026-10-13). So contact stays refused, and the
    // message names the models that do solve.
    match ground {
        GroundModel::PerfectConductor => {
            // Only the geometry matters here; the image deck is built at solve time.
            crate::ground_contact::pec_ground_contact(&NecDeck::new(), segs, ground).err()
        }
        GroundModel::SimpleFiniteGround { eps_r, sigma } => segs
            .iter()
            .find(|s| s.start[2].min(s.end[2]) <= crate::ground_contact::GROUND_CONTACT_EPS_M)
            .map(|s| {
                format!(
                    "unsupported buried-wire geometry for active ground model: tag {} seg {} \
                     touches or crosses the finite ground (eps_r={eps_r:.3}, \
                     sigma={sigma:.6}). A wire connected to a lossy ground has no trustworthy \
                     model: NEC-2's own answer does not converge there (a base-fed quarter-wave \
                     vertical on average ground reads 154, 254, 454, 851, 1627 ohm resistance \
                     at 21 to 321 segments). Models that do solve: GN 1 with the ground loss \
                     as a series resistance at the base (an LD card), or the radials raised \
                     strictly above the ground (z > 0) and solved with --solver mpie",
                    s.tag, s.tag_index
                )
            }),
        _ => None,
    }
}

pub(crate) fn segments_share_endpoint(a: &Segment, b: &Segment, eps: f64) -> bool {
    points_close(a.start, b.start, eps)
        || points_close(a.start, b.end, eps)
        || points_close(a.end, b.start, eps)
        || points_close(a.end, b.end, eps)
}

/// The least distance between two segments and where on each it is, as fractions.
pub(crate) fn segment_closest_distance_and_params(
    p1: [f64; 3],
    q1: [f64; 3],
    p2: [f64; 3],
    q2: [f64; 3],
) -> (f64, f64, f64) {
    // Of the squared sine between the two, so that it holds for segments of any length:
    // an absolute one read two 1 mm segments at right angles as parallel.
    const PARALLEL: f64 = 1.0e-12;

    let u = [q1[0] - p1[0], q1[1] - p1[1], q1[2] - p1[2]];
    let v = [q2[0] - p2[0], q2[1] - p2[1], q2[2] - p2[2]];
    let w = [p1[0] - p2[0], p1[1] - p2[1], p1[2] - p2[2]];

    let a = dot3(u, u);
    let b = dot3(u, v);
    let c = dot3(v, v);
    let d = dot3(u, w);
    let e = dot3(v, w);
    let mut s_d = a * c - b * b;
    let mut t_d = s_d;

    let mut s_n;
    let mut t_n;

    if s_d <= PARALLEL * a * c {
        s_n = 0.0;
        s_d = 1.0;
        t_n = e;
        t_d = c;
    } else {
        s_n = b * e - c * d;
        t_n = a * e - b * d;

        if s_n < 0.0 {
            s_n = 0.0;
            t_n = e;
            t_d = c;
        } else if s_n > s_d {
            s_n = s_d;
            t_n = e + b;
            t_d = c;
        }
    }

    if t_n < 0.0 {
        t_n = 0.0;
        if -d < 0.0 {
            s_n = 0.0;
        } else if -d > a {
            s_n = s_d;
        } else {
            s_n = -d;
            s_d = a;
        }
    } else if t_n > t_d {
        t_n = t_d;
        if -d + b < 0.0 {
            s_n = 0.0;
        } else if -d + b > a {
            s_n = s_d;
        } else {
            s_n = -d + b;
            s_d = a;
        }
    }

    let s_c = if s_n == 0.0 { 0.0 } else { s_n / s_d };
    let t_c = if t_n == 0.0 { 0.0 } else { t_n / t_d };

    let dx = w[0] + s_c * u[0] - t_c * v[0];
    let dy = w[1] + s_c * u[1] - t_c * v[1];
    let dz = w[2] + s_c * u[2] - t_c * v[2];
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();

    (dist, s_c, t_c)
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

// ---------------------------------------------------------------------------
// Solver context
// ---------------------------------------------------------------------------

/// Which solver a frontend is about to run.
///
/// Two variants, not the CLI's five: the pulse, continuity and sinusoidal modes
/// are experimental and known-inaccurate for thin-wire antennas, and a diagnostic
/// that branched on them would be inventing advice for solvers no frontend should
/// offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolverKind {
    /// Hallén's integral equation — the default everywhere.
    Hallen,
    /// The mixed-potential EFIE: an independent second solver for the same
    /// antennas, without `TL`/`NT` or a wire touching the ground.
    Mpie,
}

impl SolverKind {
    /// The solvers a frontend may offer, in the order a picker should list them.
    ///
    /// Hallén first because it is the default and the right answer for most
    /// decks; the MPIE is the opt-in second opinion.
    pub const ALL: [SolverKind; 2] = [SolverKind::Hallen, SolverKind::Mpie];

    /// A short human label, for a menu entry or a report line.
    pub fn label(self) -> &'static str {
        match self {
            SolverKind::Hallen => "Hallén",
            SolverKind::Mpie => "MPIE",
        }
    }
}

impl std::fmt::Display for SolverKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// What a frontend must tell the diagnostics about itself.
///
/// `mpie_remedy` exists because the advice "use the MPIE" is *reached* differently
/// in each frontend, and a shared string cannot name a CLI flag to a GUI user who
/// has a picker in front of them. The precedent is
/// [`unpriceable_feedpoint_error`], which takes its remedy the same way.
#[derive(Debug, Clone, Copy)]
pub struct SolverContext<'a> {
    pub kind: SolverKind,
    /// How to reach the MPIE from here — "re-run with `--solver mpie`" for the
    /// CLI, "switch the solver to MPIE" for a GUI with a picker.
    pub mpie_remedy: &'a str,
    /// How to ask for the Sommerfeld surface-wave correction from here, or `None`
    /// where this frontend cannot ask for it: the GUI and the bindings have no such
    /// option, `--hosts` and `sweep --resonance` refuse it, and a run that already
    /// asked must not be told to (FND-217).
    pub sommerfeld_remedy: Option<&'a str>,
    /// How to reach the linear Hallén basis from here (FND-504), named by a caveat on the
    /// pulse basis's own error.
    pub linear_remedy: Option<&'a str>,
    /// What the run's RESOLVED loads are, which the deck alone cannot say.
    pub loads: RunLoads,
    /// The Hallén basis the run solves in (FND-504): a caveat about one basis's
    /// error is not printed over a solve in the other (FND-505's short-tip
    /// caveat under `linear`, PR 6 decision D7). `Pulse` on the MPIE.
    pub hallen_basis: crate::HallenBasis,
    /// The ground [`diagnose`]'s caveats are for: the one the run asks for
    /// ([`GroundSolver::or_default`]), whose outcome for the deck they describe. Read by
    /// nothing else: the command line, which words its ground caveats itself, leaves `Rcm`.
    pub ground_solver: GroundSolver,
}

/// The remedies a frontend can offer, as the geometry caveats name them.
#[derive(Debug, Clone, Copy)]
pub struct Remedies<'a> {
    /// See [`SolverContext::mpie_remedy`]; `None` for a frontend that cannot offer
    /// the MPIE.
    pub mpie: Option<&'a str>,
    /// The MPIE as the low-ground caveat's remedy, or `None` where that advice does
    /// not fit: `sweep --resonance`, whose search itself runs Hallén, so the value
    /// it finds is what the ground error moves — not something the MPIE can check
    /// after the fact.
    pub mpie_low_ground: Option<&'a str>,
    /// See [`SolverContext::sommerfeld_remedy`].
    pub sommerfeld: Option<&'a str>,
    /// See [`SolverContext::linear_remedy`].
    pub linear: Option<&'a str>,
}

impl<'a> Remedies<'a> {
    /// The MPIE and the linear basis, for a path that cannot ask for the surface wave.
    pub const fn without_sommerfeld(mpie: &'a str, linear: &'a str) -> Self {
        Self {
            mpie: Some(mpie),
            mpie_low_ground: Some(mpie),
            sommerfeld: None,
            linear: Some(linear),
        }
    }
}

/// Facts about the loads a run actually solved with — the per-segment diagonal,
/// deck `LD` cards and `--loads-config` loads together — for the diagnostics
/// that must not read them off the deck's cards (FND-209).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RunLoads {
    /// Some resolved load has negative resistance at a solved frequency, so a
    /// negative feedpoint resistance may be the load's own, not a solver defect.
    pub negative: bool,
}

impl RunLoads {
    /// No loads beyond what the deck shows, none negative.
    pub const NONE: Self = Self { negative: false };

    /// From a solved load diagonal (`DeckStamps::diagonal`, with any Laplace
    /// loads added). Whether a load came from outside the deck no longer matters:
    /// the MPIE stamps `--loads-config` loads as it stamps `LD` (FND-222 lifted).
    pub fn of(diagonal: &[Complex64]) -> Self {
        Self {
            negative: diagonal.iter().any(|z| z.re < 0.0),
        }
    }

    /// For a frontend that has not built the diagonal itself (the GUI, the
    /// bindings, the CLI probes, `--hosts`): the run's load diagonal — the deck's
    /// `LD` cards and `laplace` together, [`crate::loads::run_load_diagonal`] — at
    /// each of `freqs_hz`. It read the deck's cards alone, a fourth copy of "which
    /// loads this run has" beside the solve's, the MPIE's and the FND-278
    /// caveat's (FND-288); every such caller passes `&[]` today, as none of them
    /// takes `--loads-config`.
    pub fn of_run(
        deck: &NecDeck,
        segs: &[Segment],
        laplace: &[crate::loads::LaplaceLoad],
        freqs_hz: &[f64],
    ) -> Self {
        Self {
            negative: freqs_hz.iter().any(|&f| {
                Self::of(&crate::loads::run_load_diagonal(deck, segs, f, laplace).0).negative
            }),
        }
    }
}

impl<'a> SolverContext<'a> {
    /// This context, describing the given run's loads.
    pub fn with_loads(self, loads: RunLoads) -> Self {
        Self { loads, ..self }
    }

    /// This context, able to name the Sommerfeld remedy this way.
    pub fn with_sommerfeld_remedy(self, remedy: Option<&'a str>) -> Self {
        Self {
            sommerfeld_remedy: remedy,
            ..self
        }
    }

    /// The remedies this context can offer.
    pub fn remedies(&self) -> Remedies<'a> {
        let mpie = Some(self.mpie_remedy);
        Remedies {
            mpie,
            mpie_low_ground: mpie,
            sommerfeld: self.sommerfeld_remedy,
            linear: self.linear_remedy,
        }
    }
}

impl SolverContext<'static> {
    /// The Hallén path as a command-line tool describes it, for a solve in
    /// `basis`: the one its mode solves in, not the frontend's default.
    pub const fn cli_hallen(basis: crate::HallenBasis) -> Self {
        Self {
            kind: SolverKind::Hallen,
            mpie_remedy: "re-run with `--solver mpie`",
            sommerfeld_remedy: None,
            linear_remedy: Some("re-run with `--hallen-basis linear`"),
            loads: RunLoads::NONE,
            hallen_basis: basis,
            ground_solver: GroundSolver::Rcm,
        }
    }
}

// ---------------------------------------------------------------------------
// Deck capability
// ---------------------------------------------------------------------------

/// Whether a deck can be solved on the MPIE path: every refusal the MPIE solve
/// makes before its numerics, on the MPIE's own geometry
/// ([`crate::mpie_session::mpie_takes_deck`]) — no transmission line, network,
/// plane wave or current source, at least one delta gap (an unrecognised `EX`
/// type is not one, FND-037), no feed at a free wire end (FND-228) or between
/// two junctions, no wire on the ground.
///
/// Used to decide whether a diagnostic may recommend the MPIE as a remedy. It
/// was deck-only, and recommended the MPIE for decks the MPIE then refused
/// (FND-276).
pub fn mpie_compatible_deck(deck: &NecDeck) -> bool {
    crate::mpie_session::mpie_takes_deck(deck)
}

// ---------------------------------------------------------------------------
// Warnings
// ---------------------------------------------------------------------------

/// A radius change of more than [`RADIUS_STEP_RATIO`] along a conductor that the Hallén
/// solve leaves unmodelled (FND-252): a wire whose own radius changes along it (a `GC` taper), or two
/// wires of different radius joined on a deck the section graph does not take.
///
/// A radius change along a wire adds a series reactance, first order in
/// `ln(a₁/a₂)`. One `(C, D)` across a step, which the path solve gave every
/// straight run, forces the current to jump there and carries a tenth of that
/// reactance or less: a Yagi element stepped 2:1 from a thick centre to thin tips
/// (29.9 MHz, 5 m) read 77.65 + j38.85 Ω, where the MPIE gives 76.37 + j13.40 and
/// the Leeson-equivalent uniform element under nec2c 75.11 + j16.52. Where wires
/// join, the section graph puts a node — current continuous, potential equal —
/// and gives 76.40 + j14.16; the solve takes it there
/// ([`crate::hallen_session::takes_graph`]), and this caveat is silent. Not along
/// one wire, where there is no node, and not where the graph refuses the deck (a
/// run one segment long, too short to be split: [`crate::geometry::one_segment_runs`]).
/// The taper's own sentence is for segments no deck builds: since FND-504 a `GC` taper is
/// a wire a segment in the Hallén geometry, so its steps are nodes. A wire is one generated wire — one `GW`, or one copy of
/// it — whatever its tag, so three `GW` cards on ONE tag are three wires, the step
/// is a node, and the caveat is as silent as it is on three tags (FND-335); it
/// speaks of a taper only for a `GC` card. nec2c is no reference on a step: on the same element it
/// drifts with the mesh (j31.8 → j35.7) toward the one-`(C, D)` value.
///
/// Wires of different radius that do not touch — a Yagi's elements — are not a
/// step; conductors are found by clustering wire ends closer than
/// [`crate::hallen_session::JUNCTION_TOL_M`], as the section graph does.
pub fn radius_step_warning(
    deck: &NecDeck,
    segs: &[Segment],
    mpie_remedy: Option<&str>,
) -> Option<String> {
    let wires = crate::geometry::wire_endpoints_from_segs(segs);
    // A taper runs along one wire, and the junction rows never reach inside it.
    let span = |first: usize, last: usize| {
        let (mut lo, mut hi) = (f64::INFINITY, 0.0_f64);
        for s in &segs[first..=last] {
            lo = lo.min(s.radius);
            hi = hi.max(s.radius);
        }
        (lo, hi)
    };
    let taper = wires
        .iter()
        .map(|&(first, last)| (first, span(first, last)))
        .filter(|&(_, (lo, hi))| hi > RADIUS_STEP_RATIO * lo)
        .max_by(|a, b| (a.1 .1 / a.1 .0).total_cmp(&(b.1 .1 / b.1 .0)));
    let or_mpie = if let Some(mpie_remedy) = mpie_remedy.filter(|_| mpie_compatible_deck(deck)) {
        format!("; {mpie_remedy}, which models each segment's own radius")
    } else {
        String::new()
    };
    // A taper's radii are accumulated products: print them to four figures in mm.
    let mm = |r: f64| {
        let t = format!("{:.4}", r * 1e3);
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    if let Some((first, (lo, hi))) = taper {
        return Some(format!(
            "the wire through tag {} tapers in radius along its length, {} mm to {} mm \
             ({:.2}:1); the Hallén solve models a radius change only where two wires join, \
             not along one wire, so the reactance can be far off (FND-252){or_mpie}; or \
             write the taper as one GW per radius, each at least two segments long",
            segs[first].tag,
            mm(lo),
            mm(hi),
            hi / lo
        ));
    }
    if crate::hallen_session::takes_graph(deck, segs) {
        return None;
    }
    let tol2 = crate::hallen_session::JUNCTION_TOL_M * crate::hallen_session::JUNCTION_TOL_M;
    let near = |a: [f64; 3], b: [f64; 3]| {
        let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < tol2
    };
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    // Cluster wire ends into points; the wires meeting at a point are one conductor.
    let mut points: Vec<([f64; 3], usize)> = Vec::new();
    let mut parent: Vec<usize> = (0..wires.len()).collect();
    for (w, &(first, last)) in wires.iter().enumerate() {
        for p in [segs[first].start, segs[last].end] {
            match points.iter().find(|(q, _)| near(p, *q)) {
                Some(&(_, other)) => {
                    let (a, b) = (find(&mut parent, w), find(&mut parent, other));
                    parent[a] = b;
                }
                None => points.push((p, w)),
            }
        }
    }
    // Each conductor's radius range, and its thinnest segment, to name it by.
    let mut range: Vec<Option<(f64, f64, usize)>> = vec![None; wires.len()];
    for (w, &(first, last)) in wires.iter().enumerate() {
        let root = find(&mut parent, w);
        for (i, s) in segs.iter().enumerate().take(last + 1).skip(first) {
            let r = range[root].get_or_insert((s.radius, s.radius, i));
            if s.radius < r.0 {
                (r.0, r.2) = (s.radius, i);
            }
            r.1 = r.1.max(s.radius);
        }
    }
    let (lo, hi, at) = range
        .into_iter()
        .flatten()
        .filter(|&(lo, hi, _)| hi > RADIUS_STEP_RATIO * lo)
        .max_by(|a, b| (a.1 / a.0).total_cmp(&(b.1 / b.0)))?;
    // Why the graph does not take it, in the builder's own words where it has them.
    let why = match crate::section_graph::section_graph(segs) {
        Err(refusal) => format!("{refusal}, so the Hallén solve cannot put a node at the step"),
        Ok(_) => "the Hallén solve cannot put a node at the step on this deck".to_string(),
    };
    Some(format!(
        "the conductor through tag {} changes radius where wires join, {} mm to {} mm \
         ({:.2}:1), but {why}; one homogeneous solution across a step carries a tenth of \
         its reactance or less — measured 25 Ω on a Yagi element stepped 2:1 \
         (FND-252){or_mpie}; for a stepped Yagi element, `fnec taper` gives its uniform \
         equivalent",
        segs[at].tag,
        mm(lo),
        mm(hi),
        hi / lo
    ))
}

/// PH9-CHK-002 / PH9-CHK-005: a **closed loop** or a **degree-3+ (T/Y) junction**
/// that the section-graph solve refuses ([`crate::hallen_session::graph_route`]:
/// a load, a current source, a plane wave, a network, ground contact, or a
/// straight run one segment long). For these fnec falls back to
/// the per-wire basis, which enforces neither the loop's periodic closure nor the
/// Kirchhoff current split at a branching node, so the reported impedance, currents
/// and pattern are unreliable for the *whole* geometry — not only a junction-fed
/// segment. A 1 λ square loop, for instance, reports ≈ 20 − j1210 Ω against the true
/// ≈ 111 − j146 Ω.
///
/// The remedy depends on the deck: the MPIE second solver handles both topologies,
/// so a deck it can take is pointed at it ([`mpie_compatible_deck`]); anything else
/// is told support is deferred.
///
/// This catches the loop case that [`feedpoint_at_junction_warnings`] misses,
/// because a loop's feed need not sit on the junction.
pub fn unsupported_topology_warning(
    deck: &NecDeck,
    segs: &[Segment],
    mpie_remedy: Option<&str>,
) -> Option<String> {
    // A deck the section-graph solve takes is modelled: every junction closes
    // with Kirchhoff and equal potential, and a loop is a cycle of sections
    // (FND-162 stages 2+3). What is left here is the remainder it refuses.
    if crate::hallen_session::takes_graph(deck, segs) {
        return None;
    }
    let kind = match classify_unsupported_topology(segs)? {
        UnsupportedTopology::ClosedLoop => {
            "a closed loop (a conductor with no free end); the Hallén solve does not model \
             the periodic loop closure"
        }
        UnsupportedTopology::HighDegreeJunction => {
            "a junction where three or more wires meet (a T/Y junction); the Hallén solve does \
             not model the Kirchhoff current split there"
        }
    };
    let remedy = if let Some(mpie_remedy) = mpie_remedy.filter(|_| mpie_compatible_deck(deck)) {
        format!(
            "so the reported impedance, currents, and pattern are unreliable — {mpie_remedy}, \
             which solves this geometry correctly (PH9-CHK-007)"
        )
    } else {
        "so the reported impedance, currents, and pattern for this geometry are unreliable \
         (support for this combination is deferred — see PH9-CHK-002)"
            .to_string()
    };
    // When the junction solve refuses the geometry itself, say where and what to
    // change: the fix is usually one edit to the deck (FND-162 stage 5).
    let fix = match crate::section_graph::section_graph(segs) {
        Err(refusal @ crate::section_graph::GraphRefusal::OneSegmentRun { .. }) => {
            format!(". fnec's junction solve takes this geometry once fixed: {refusal}")
        }
        _ => String::new(),
    };
    Some(format!("geometry contains {kind}, {remedy}{fix}"))
}

/// PH9-CHK-002: one warning per driven segment that sits on a genuine wire junction,
/// where the feed current splits across the joined wires so the single-segment `V/I`
/// is not the true feedpoint impedance.
///
/// Silent when the solve that will actually run uses the continuous conductor-path
/// basis, which handles a junction feed (a bend, a start-to-start split, an
/// inverted-V apex) correctly. The merged (collinear-conductor) grouping is used so
/// a straight conductor merely split across `GW` cards is not flagged.
///
/// The condition is the **route**, not whether paths merely decompose. Those are
/// not the same statement, and the difference was FND-121's aggravator: this
/// returned early whenever `build_conductor_paths` succeeded, on the reasoning that
/// such feeds "are solved correctly on a continuous basis" — true only in the CLI,
/// which was the one frontend with a paths arm. The GUI, the bindings and the
/// worker solved that exact class on the plain basis and had their only warning
/// about it suppressed by this line, so the three frontends that most needed the
/// caveat were the ones the shared producer silenced. A suppression may only
/// assume a capability every caller has.
pub fn feedpoint_at_junction_warnings(deck: &NecDeck, segs: &[Segment]) -> Vec<String> {
    if crate::hallen_session::hallen_route(deck, segs).paths {
        return Vec::new();
    }
    let merged = merge_collinear_wire_endpoints(segs);
    let junctions = detect_wire_junctions(segs, &merged);
    if junctions.is_empty() {
        return Vec::new();
    }
    let mut junction_segs = std::collections::HashSet::new();
    for j in &junctions {
        junction_segs.insert(j.seg_a);
        junction_segs.insert(j.seg_b);
    }
    let mut out = Vec::new();
    // Every driven feedpoint, delta gap or current source — a current source on a
    // junction has its feed current split across the joined wires just as a
    // voltage source does. One per driven segment (FND-305), so two cards on one
    // segment earn one warning, named by the first card as written.
    for d in driven_feeds(deck, segs) {
        if junction_segs.contains(&d.idx) {
            let ex = d.cards[0];
            out.push(format!(
                "feedpoint at tag {} segment {} is on a wire junction; \
                 the feed current splits across the joined wires, so the reported \
                 impedance (V/I on one segment) is not accurate and may be unphysical \
                 (junction-fed impedance is deferred — see PH9-CHK-002)",
                ex.tag, ex.segment
            ));
        }
    }
    out
}

/// The deck's driven segments for a caveat: [`crate::excitation::driven_segments`],
/// or none when a card does not resolve — the solve refuses that deck by name, so
/// a caveat has nothing to qualify.
fn driven_feeds<'a>(
    deck: &'a NecDeck,
    segs: &[Segment],
) -> Vec<crate::excitation::DrivenSegment<'a>> {
    crate::excitation::driven_segments(deck, segs)
        .map(|d| d.segments)
        .unwrap_or_default()
}

/// FND-294: one warning per feedpoint on a segment at a free wire end — and,
/// FND-311, per network port there that carries the drive.
///
/// A gap at a free end is singular in the thin-wire model: fed on segment 1 of a
/// 5 m, 1 mm wire at 29.9 MHz, the impedance moves with the mesh in fnec and in
/// nec2c alike — Hallén 1839 − j1839 / 1244 − j5690 / 746 − j11638 Ω at 11 / 33 /
/// 99 segments, nec2c 3078 − j1554 / 2793 − j8345 / 1701 − j17519 — while a feed
/// 0.68 m from the end converges in both (fnec 490.9 + j66.8 → 507.0 + j79.6,
/// nec2c 494.0 + j107.5 → 508.1 + j87.8). A caveat, not a refusal: nec2c answers
/// these decks and end-fed antennas are common (decision D10).
///
/// A `TL`/`NT` port on such a segment is the same gap when its network carries a
/// feed to it — an end-fed wire through a feedline or a matching network. nec2c's
/// own impedance at that port equals the direct end feed's to four digits at
/// every mesh (10 m wire, 14.2 MHz, 11 → 297 segments: 1273 − j1610 … 1954 −
/// j44452 Ω), and the source behind an `NT` diverges in both codes (fnec 673 −
/// j1362 → 55 − j7549 Ω, nec2c 1011 − j1525 → 69 − j8376 Ω). A **passive** port
/// does not: its network only loads the wire, its current falls as the mesh
/// refines and the feed converges onto the deck without it (FND-311). So a port
/// is judged when its network component — the ports joined by cards that couple
/// them ([`crate::network::PortCard::coupled`]: a `TL`, or an `NT` with `Y12 ≠
/// 0`) — holds a feedpoint, and is not one itself. A deck whose network cards
/// cannot be resolved is refused by the solve; the caveat skips them.
///
/// Feeds are a delta gap or a current source, one per driven segment
/// ([`crate::excitation::driven_segments`]). Judged by [`crate::geometry::at_free_end`],
/// the predicate the MPIE's refusal uses, on whichever geometry `segs` is, and with
/// the ground the Hallén refinement used, so a base-fed monopole over a ground is
/// not caveated.
pub fn free_end_feed_warnings(deck: &NecDeck, segs: &[Segment]) -> Vec<String> {
    let at_end = crate::geometry::at_free_end(segs, crate::geometry::ground_joins_wire_ends(deck));
    // One per driven segment (FND-305), named by its first card as written.
    let feeds: Vec<(u32, u32, Option<usize>)> = driven_feeds(deck, segs)
        .into_iter()
        .map(|d| (d.cards[0].tag, d.cards[0].segment, Some(d.idx)))
        .collect();
    let mut out: Vec<String> = feeds
        .iter()
        .filter(|(_, _, i)| i.is_some_and(|i| at_end[i]))
        .map(|(tag, seg, _)| {
            format!(
                "feedpoint tag {tag} segment {seg} is on a segment at a free wire end; a feed there \
                 is singular in the thin-wire model, so the impedance keeps changing as the \
                 mesh is refined (nec2c's does too) and is not a property of the antenna \
                 (FND-294) — feed a segment in from the end, or model the feed's real geometry"
            )
        })
        .collect();
    let Ok(cards) = crate::network::port_segments(deck, segs) else {
        return out;
    };
    // Network components over the coupling cards, by union-find on segments.
    let mut parent: std::collections::BTreeMap<usize, usize> = cards
        .iter()
        .flat_map(|c| [(c.seg_a, c.seg_a), (c.seg_b, c.seg_b)])
        .collect();
    fn root(parent: &mut std::collections::BTreeMap<usize, usize>, mut x: usize) -> usize {
        while parent[&x] != x {
            let up = parent[&parent[&x]];
            parent.insert(x, up);
            x = up;
        }
        x
    }
    for c in cards.iter().filter(|c| c.coupled) {
        let (a, b) = (root(&mut parent, c.seg_a), root(&mut parent, c.seg_b));
        parent.insert(a, b);
    }
    let ports: Vec<usize> = parent.keys().copied().collect();
    for p in ports {
        if !at_end[p] || feeds.iter().any(|f| f.2 == Some(p)) {
            continue;
        }
        let r = root(&mut parent, p);
        let Some((tag, seg, _)) = feeds.iter().find(|f| {
            f.2.is_some_and(|i| parent.contains_key(&i) && root(&mut parent, i) == r)
        }) else {
            continue;
        };
        out.push(format!(
            "network port tag {} segment {} is on a segment at a free wire end and carries the \
             drive from feedpoint tag {tag} segment {seg} through a TL/NT network: a port there \
             is a feed, singular in the thin-wire model, so the impedance keeps changing as the \
             mesh is refined (nec2c's does too) and is not a property of the antenna (FND-311) — \
             connect the network a segment in from the end",
            segs[p].tag, segs[p].tag_index
        ));
    }
    out
}

/// FND-505 (a stopgap, removed with the Hallén basis redesign): one caveat per
/// free wire end where a short piece at the tip sits beside a much longer
/// segment. Hallén's pulse basis is off there, and either way (FND-552): on dipoles
/// against nec2c its conductance is up to 25 % high to 0.47 λ and up to 16 % low from
/// 0.5 λ, with end pieces 10 and 30 times shorter. On 751 dipoles, masts and grounded Ls
/// it solves within 5 % without the short pieces, it is at most 8, 16, 40 and 61 % off in
/// admittance with pieces 10, 30, 100 and 300 times shorter; the linear basis, the remedy
/// where the frontend has it and it solves the deck, at most 4.8 % at every length.
///
/// Judged on the deck's own segments ([`crate::geometry::build_deck_geometry`]),
/// not the Hallén geometry `segs` the other caveats see: the free-end thirds are
/// fnec's refinement, not the mesh the user wrote. `freq_hz` is the frequency
/// judged at: a sweep's highest in [`hallen_geometry_caveats_swept`] — the worst
/// case, since the floor grows with the segments' electrical length — and the
/// point's own where a frontend prints per point. The rule and its constants are
/// [`crate::geometry::short_free_ends`]'s, and EMPIRICAL (λ/2 dipoles, 14 MHz,
/// 0.1–10 mm radii). Hallén only: the caller gates it, as every caveat here.
pub fn short_free_end_warnings(
    deck: &NecDeck,
    hallen_segs: &[Segment],
    freq_hz: f64,
    remedies: Remedies<'_>,
) -> Vec<String> {
    let Ok(segs) = crate::geometry::build_deck_geometry(deck) else {
        return Vec::new();
    };
    let ends = crate::geometry::short_free_ends(
        &segs,
        crate::geometry::ground_joins_wire_ends(deck),
        C0 / freq_hz,
    );
    if ends.is_empty() {
        return Vec::new();
    }
    let others: String = [
        linear_where_it_solves(deck, hallen_segs, remedies.linear),
        remedies.mpie.filter(|_| mpie_compatible_deck(deck)),
    ]
    .into_iter()
    .flatten()
    .map(|r| format!(", or {r}"))
    .collect();
    ends.into_iter()
        .map(|e| {
            let (end, long) = (&segs[e.end], &segs[e.seg]);
            format!(
                "at the free wire end at tag {} segment {}, the piece from the tip to tag {} \
             segment {} is {:.1} times shorter than that segment; on such a mesh the \
             pulse basis can be off by several percent, and by tens of percent where the end \
             piece is a hundred times shorter or more (FND-505) — give the two comparable \
             lengths{others}",
                end.tag, end.tag_index, long.tag, long.tag_index, e.ratio
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Post-solve result check
// ---------------------------------------------------------------------------

/// PH9-CHK-005: a passive antenna cannot have a negative input resistance, so a
/// negative `Re(Z)` on the Hallén path means the reported result is unreliable.
///
/// The one **post-solve** check in this module. It is here rather than in the CLI
/// because the reasoning it needs — is there a genuine junction, and can this deck
/// even be handed to the MPIE — already lives here, and because a frontend that
/// cannot run it reports a physically impossible impedance with no caveat at all
/// (FND-014: the GUI, the Python bindings and the worker all did).
///
/// Deliberately **not** part of [`diagnose`], which is contracted to be solve-free:
/// the GUI calls `diagnose` on every keystroke without a matrix, and adding a check
/// that needs an impedance would either break that or make it lie.
///
/// Returns `None` for a non-negative resistance without touching the geometry, so
/// the junction scan costs nothing on the overwhelmingly common path.
///
/// The MPIE is only offered as a cross-check when the deck can actually be solved
/// that way ([`mpie_compatible_deck`]) — the same rule
/// [`unsupported_topology_warning`] follows. Recommending `--solver mpie` for a
/// deck carrying an `LD` card sends the reader to a solver that rejects it.
///
/// The caller supplies the solver context: this is the **Hallén-basis** diagnosis,
/// and the only one any non-CLI frontend needs, since all three are Hallén-only.
/// The CLI keeps its own MPIE arm, whose message is a claim about that binary's
/// solver arsenal rather than about the deck.
pub fn negative_resistance_warning(
    z_re: f64,
    tag: usize,
    seg: usize,
    deck: &NecDeck,
    segs: &[Segment],
    ctx: SolverContext<'_>,
) -> Option<String> {
    if !is_negative_resistance(z_re) {
        return None;
    }
    Some(negative_resistance_message(
        z_re,
        tag,
        seg,
        &negative_resistance_cause(deck, segs, ctx),
    ))
}

/// One driven port of a frequency point, as the passivity check reads it (FND-330).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FeedPort {
    pub tag: usize,
    pub seg: usize,
    /// The port's own `Re(V/I)` — with several ports, its *active* resistance.
    pub z_re: f64,
}

/// Whether a frequency point's drive is impossible for a passive structure
/// (FND-330).
///
/// "A passive antenna cannot have `Re Z < 0`" is true of the **net** power a
/// passive N-port accepts, `Σ ½Re(V·I*) ≥ 0`. With one port that is `Re Z ≥ 0`,
/// the check as it always was. With several, one port's active impedance
/// `Z_kk + Σ Z_kj I_j/I_k` may be negative while the array is passive: that port
/// absorbs power another port delivers. nec2c prints such a row, and its power
/// budget closes. `net_power_w` is the sum over the driven ports, priced through
/// the same drive seam as the FEEDPOINTS rows; `NaN` is not a violation (FND-030).
pub fn passivity_violated(feeds: usize, lowest_z_re: f64, net_power_w: f64) -> bool {
    if feeds > 1 {
        net_power_w < 0.0
    } else {
        is_negative_resistance(lowest_z_re)
    }
}

/// The value a sweep counter tests with [`is_negative_resistance`] for one point:
/// the lowest port resistance when the point violates passivity, else never
/// negative. Keeps [`swept_negative_resistance_caveat`] a count of negative
/// numbers while the decision stays [`passivity_violated`]'s.
pub fn passivity_witness_re(z_res: &[f64], net_power_w: f64) -> Option<f64> {
    let lowest = z_res.iter().copied().reduce(f64::min)?;
    Some(if passivity_violated(z_res.len(), lowest, net_power_w) {
        lowest.min(-f64::MIN_POSITIVE)
    } else if z_res.len() > 1 {
        0.0
    } else {
        lowest
    })
}

/// The caveat for one frequency point's ports, or `None` (FND-330).
///
/// One port: the per-port sentence, byte for byte as before. Several: nothing
/// unless the ports together deliver negative power, then ONE line naming the net
/// power and the ports whose own resistance is negative — "physically impossible"
/// is true of the sum, not of a row. `ports` may list fewer ports than `feeds`
/// (a frontend that lists a subset); `net_power_w` is the whole point's.
pub fn feed_passivity_warning(
    ports: &[FeedPort],
    feeds: usize,
    net_power_w: f64,
    deck: &NecDeck,
    segs: &[Segment],
    ctx: SolverContext<'_>,
) -> Option<String> {
    let lowest = ports.iter().map(|p| p.z_re).reduce(f64::min)?;
    if !passivity_violated(feeds, lowest, net_power_w) {
        return None;
    }
    if feeds <= 1 {
        let p = ports.iter().find(|p| p.z_re == lowest)?;
        return negative_resistance_warning(p.z_re, p.tag, p.seg, deck, segs, ctx);
    }
    let negative: Vec<String> = ports
        .iter()
        .filter(|p| is_negative_resistance(p.z_re))
        .map(|p| {
            format!(
                "tag {} segment {} {NEGATIVE_RESISTANCE_PHRASE} (Re Z = {:.3} Ω)",
                p.tag, p.seg, p.z_re
            )
        })
        .collect();
    let named = if negative.is_empty() {
        String::new()
    } else {
        format!("; {}", negative.join(", "))
    };
    Some(format!(
        "the {feeds} feedpoints {NEGATIVE_RESISTANCE_PHRASE_MULTI} \
         (Σ ½Re(V·I*) = {net_power_w:.4e} W{named}), \
         which is physically impossible for a passive antenna; the result is unreliable — {}",
        negative_resistance_cause(deck, segs, ctx)
    ))
}

/// The canonical sentence, with the cause supplied by the caller.
///
/// Public so the one caller that supplies its own cause — the CLI's MPIE arm,
/// whose explanation is a claim about that binary's solver arsenal rather than
/// about the deck — composes the *same* sentence rather than hand-copying it.
/// Before this existed the wording lived in two places, and nothing would have
/// caught them drifting apart.
///
/// `z_re` is expected to be negative; callers gate on [`is_negative_resistance`]
/// so that all of them agree on what "negative" means for a non-finite value.
pub fn negative_resistance_message(z_re: f64, tag: usize, seg: usize, cause: &str) -> String {
    format!(
        "feedpoint tag {tag} segment {seg} {NEGATIVE_RESISTANCE_PHRASE} (Re Z = {z_re:.3} Ω), \
         which is physically impossible for a passive antenna; the result is unreliable — {cause}"
    )
}

/// The invariant part of the per-point sentence.
///
/// Shared by the builder and by [`is_negative_resistance_message`], so a caller
/// aggregating a sweep recognises exactly what the builder produces — and cannot
/// stop recognising it because the wording moved.
const NEGATIVE_RESISTANCE_PHRASE: &str = "has negative resistance";

/// The invariant part of the several-port sentence, recognised by
/// [`is_negative_resistance_message`] beside [`NEGATIVE_RESISTANCE_PHRASE`].
const NEGATIVE_RESISTANCE_PHRASE_MULTI: &str = "together deliver negative power";

/// The single predicate for "this resistance earns the negative-resistance
/// caveat", so a sweep counter, a solver-mode arm and the shared seam cannot
/// disagree about one value.
///
/// **`NaN` is deliberately excluded.** A `NaN` impedance is a non-converged solve,
/// not a negative resistance, and the sentence above would read "has negative
/// resistance (Re Z = NaN Ω)" — self-contradictory, and pointing at a
/// junctioned-geometry cause that is not the real one. Reporting non-convergence
/// is a separate diagnostic (FND-030); this one stays silent rather than lying,
/// which is also the behaviour the CLI had before the check was shared.
pub fn is_negative_resistance(z_re: f64) -> bool {
    z_re < 0.0
}

/// Whether a warning string is the per-point negative-resistance sentence.
///
/// A caller aggregating a sweep needs to hold these back, and cannot match on
/// them by identity: the text embeds `Re Z = {z_re:.3}`, so every point differs.
/// Matching on the invariant phrase keeps that knowledge next to the builder that
/// produces it rather than in each frontend's filter.
pub fn is_negative_resistance_message(message: &str) -> bool {
    message.contains(NEGATIVE_RESISTANCE_PHRASE)
        || message.contains(NEGATIVE_RESISTANCE_PHRASE_MULTI)
}

/// The relative Hallén residual above which a solve is caveated (FND-302).
///
/// A tuned constant from a sampled sweep, so its provenance is here. Measured
/// 2026-10-25 with the corner term in the residual, `--exec cpu`, on every
/// `corpus/*.nec` deck as written and, where `scripts/nec2c-fine-mesh.py` maps
/// it, meshed 3×, plus 9× of `yagi-5elm-51seg`, `tl-two-dipoles-linked`,
/// `tl-two-dipoles-linked-seg0-even52`, `split-v-conductor-path-freesp`,
/// `dipole-freesp-51seg` and `u-one-segment-negative-r-freesp` (with `EK`): 72
/// solves with a residual, max 3.55e-8 up to 3× (`tl-two-dipoles-linked-seg0-even52`
/// 3×), max 6.82e-8 at 9× (the same deck; the yagi 6.38e-8). 1e-5 is ~150× above
/// that. Before the corner term the bent decks read 0.68 (the U, 3× and 9×) and
/// 0.96 (the split-V), so no threshold could have told a valid bent deck from a
/// failed solve.
///
/// Measured too, and not judged by it for that reason ([`ResidualKind`]): a
/// GPU-resident solve's currents read 1.46e-5 against the f64 problem on the yagi
/// at 3× (judged at [`DEVICE_REL_RESIDUAL_MAX`]), and the sinusoidal basis 6.6e-4 on the corpus dipole (a
/// projection residual, gated by `--sin-fallback-rel-max`).
///
/// Overridden by `--hallen-residual-caveat` (CLI) and
/// [`HALLEN_REL_RESIDUAL_CAVEAT_ENV`] (every frontend), so the caveat's wiring
/// can be shown to fire; see [`residual_caveat_threshold`].
///
/// A caveat, not a refusal: no deck is known whose residual (of the system the
/// route solves) is large, so a refusal would be untested in the positive
/// direction and its first firing a surprise.
pub const HALLEN_REL_RESIDUAL_CAVEAT: f64 = 1e-5;

/// What a printed residual is the residual of, and so whether the FND-302 caveat
/// judges it. One predicate, so no frontend decides the exclusion by a label
/// compare or by omission (the worker's device arm names it at compile time).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResidualKind {
    /// An f64 Hallén solve of the system the route solved (corner term
    /// included): plain, conductor paths, networks, and the sinusoidal basis's
    /// fallback to Hallén. Judged at [`HALLEN_REL_RESIDUAL_CAVEAT`].
    HallenF64,
    /// The GPU-resident solve's currents (an f32 fill and solve on the device)
    /// against the f64 problem, the CPU's f64 fill (FND-307). Judged at
    /// [`DEVICE_REL_RESIDUAL_MAX`], above which the point declines to the routed
    /// f64 CPU solve, which is then judged; not by the Hallén caveat, which every
    /// large healthy device solve exceeds (1.3e-5 at 1605 segments).
    DeviceSolveF64,
    /// The sinusoidal basis: a Galerkin projection tested at collocation rows it
    /// does not satisfy (~6.6e-4 on the corpus dipole), judged by
    /// `--sin-fallback-rel-max`.
    SinusoidalProjection,
    /// The pulse and continuity bases' `‖Z·I − V‖ / ‖V‖`: printed, not judged.
    Pulse,
}

impl ResidualKind {
    /// Whether [`residual_caveat_at`] judges a residual of this kind.
    pub const fn judged_by_hallen_caveat(self) -> bool {
        matches!(self, Self::HallenF64)
    }
}

/// The environment override of [`HALLEN_REL_RESIDUAL_CAVEAT`], on the pattern of
/// `FNEC_SIN_FALLBACK_REL_MAX`.
pub const HALLEN_REL_RESIDUAL_CAVEAT_ENV: &str = "FNEC_HALLEN_REL_RESIDUAL_CAVEAT";

/// The caveat threshold every frontend uses: [`HALLEN_REL_RESIDUAL_CAVEAT_ENV`]
/// when set (a positive number, else `Err`), else [`HALLEN_REL_RESIDUAL_CAVEAT`].
/// The CLI's `--hallen-residual-caveat` takes precedence over both. The override
/// exists so the caveat's wiring can be shown to fire through every production
/// entry point; no corpus deck reaches the default.
pub fn residual_caveat_threshold() -> Result<f64, String> {
    match env_override(HALLEN_REL_RESIDUAL_CAVEAT_ENV)? {
        Some(raw) => parse_residual_caveat_threshold(&raw).ok_or_else(|| {
            format!("invalid {HALLEN_REL_RESIDUAL_CAVEAT_ENV}='{raw}' (expected: positive number)")
        }),
        None => Ok(HALLEN_REL_RESIDUAL_CAVEAT),
    }
}

/// An environment override's value: `Ok(None)` when unset, `Ok(Some)` when set
/// to text, and `Err` naming it when set to bytes that are not valid Unicode
/// (FND-436). `std::env::var` reports that as an `Err` too, and every reader took
/// any `Err` for unset, so a value the user set was silently not used while a
/// malformed one was refused. Every override is read through here;
/// `scripts/check-env-var.py` holds the workspace to it.
pub fn env_override(name: &str) -> Result<Option<String>, String> {
    override_value(name, std::env::var(name))
}

/// The pure half of [`env_override`], so it is tested without touching the
/// process environment. The raw value is quoted with `Debug`, which shows a byte
/// that is not Unicode escaped (`"1e\xFF-3"`).
fn override_value(
    name: &str,
    value: Result<String, std::env::VarError>,
) -> Result<Option<String>, String> {
    match value {
        Ok(v) => Ok(Some(v)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(raw)) => {
            Err(format!("invalid {name}={raw:?} (not valid Unicode)"))
        }
    }
}

/// A caveat threshold from text: a finite positive number, else `None`.
pub fn parse_residual_caveat_threshold(raw: &str) -> Option<f64> {
    raw.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
}

/// The relative residual, against the f64 problem, above which a GPU-resident
/// solve's currents are declined to the routed f64 CPU solve (FND-307).
///
/// The device fills and solves in f32 and judges its own answer against its own
/// fill; that check is blind to a defect in the fill itself (a planted 1e-4
/// diagonal error read 8e-9 there). This one is against the CPU's f64 fill, on
/// the CLI and the worker alike. Measured 2026-10-30 on an RTX 2080 Ti, 14.2
/// MHz, 1 mm wire, segments counted after the free-end refinement:
///
/// | deck | N | residual vs f64 | ‖ΔZ‖/‖Z‖ vs CPU |
/// |---|--:|--:|--:|
/// | dipole | 205 | 3.14e-6 | 9.3e-7 |
/// | dipole | 805 | 8.42e-6 | 2.2e-6 |
/// | dipole | 1605 | 1.28e-5 | 1.13e-5 |
/// | dipole | 3205 | 2.16e-5 | 1.6e-5 |
/// | dipole | 6405 | 3.11e-5 | — |
/// | yagi 5-el, 3× | 785 | 1.46e-5 | 1.02e-5 |
///
/// It tracks the impedance error within 1–3× and grows about as N^0.5, so the
/// margin is 3.2× at 6405 and about 2.5× extrapolated to `MAX_SEGMENTS`. A
/// healthy decline at a size not in this table means "re-measure the bound",
/// not "the kernel broke". What it catches, on the 805-segment dipole with the
/// device's matrix perturbed: diagonal × (1 + 1e-4) reads 3.4e-4, one row × 1.1
/// reads 4.1e-3 (a row sample would have read 6.5e-6 while Z moved 8 %).
///
/// The same value as `nec_accel`'s own bound, and a different quantity: that is
/// the residual of the device's column-scaled f32 system. A decline costs one
/// CPU solve; under `--exec hybrid` it also ends the GPU lane for the rest of the
/// sweep. Overridden by [`DEVICE_REL_RESIDUAL_MAX_ENV`]; see
/// [`device_residual_max`].
pub const DEVICE_REL_RESIDUAL_MAX: f64 = 1e-4;

/// The environment override of [`DEVICE_REL_RESIDUAL_MAX`], read by the CLI and
/// the worker, so the decline can be shown to fire through each.
pub const DEVICE_REL_RESIDUAL_MAX_ENV: &str = "FNEC_DEVICE_REL_RESIDUAL_MAX";

/// [`DEVICE_REL_RESIDUAL_MAX_ENV`] when set (a positive number, else `Err`), else
/// [`DEVICE_REL_RESIDUAL_MAX`].
pub fn device_residual_max() -> Result<f64, String> {
    match env_override(DEVICE_REL_RESIDUAL_MAX_ENV)? {
        Some(raw) => parse_residual_caveat_threshold(&raw).ok_or_else(|| {
            format!("invalid {DEVICE_REL_RESIDUAL_MAX_ENV}='{raw}' (expected: positive number)")
        }),
        None => Ok(DEVICE_REL_RESIDUAL_MAX),
    }
}

/// The warning that declines a GPU-resident solve whose relative residual `rel`
/// against the f64 problem is above `max` ([`ResidualKind::DeviceSolveF64`]), or
/// `None`. `NaN` declines. The caller then runs the routed f64 CPU solve.
///
/// `origin` names the request that put the point on the device (`--exec gpu`,
/// `--exec hybrid (GPU lane)`, `exec auto`), so the sentence does not name a flag
/// the user never typed (FND-358).
pub fn device_residual_decline(origin: &str, rel: f64, max: f64) -> Option<String> {
    (rel.is_nan() || rel > max).then(|| {
        format!(
            "{origin}: the device's currents miss the f64 problem (relative residual \
             {rel:.3e} > {max:.1e}, FND-307); solving this point on the CPU in f64 — if it \
             recurs on healthy decks, the bound needs re-measuring at this size"
        )
    })
}

/// The caveat for an f64 Hallén solve ([`ResidualKind::HallenF64`]) whose
/// relative residual `rel` is above `threshold`, or `None`.
///
/// One predicate for every frontend: the CLI prints it, the worker appends it to
/// the warnings that cross the wire, the GUI and `fnec_py` add it to theirs. Fed
/// from [`crate::HallenRouted::residual`] and, in the CLI, from every residual
/// whose [`ResidualKind::judged_by_hallen_caveat`] holds. `NaN` is caveated too:
/// a residual that is not a number does not show the equations are satisfied.
///
/// An elimination leaves about 1e-15 on whatever square system it solves, so since FND-518
/// no solve of the session's comes near the default threshold, and [`pivot_ratio_caveat`]
/// is what tells a doubtful one. This stays for the least squares of a rectangular system
/// and for a figure that is `NaN`.
pub fn residual_caveat_at(rel: f64, threshold: f64) -> Option<String> {
    if rel <= threshold {
        return None;
    }
    Some(format!(
        "the Hallén solve does not satisfy its own equations (relative residual {rel:.1e}, \
         above {threshold:.0e}): the matrix is near-singular or the constraints conflict, \
         so the feedpoint impedance and currents are not a solution of this deck (FND-302)"
    ))
}

/// [`residual_caveat_at`] at the default [`HALLEN_REL_RESIDUAL_CAVEAT`].
pub fn residual_caveat(rel: f64) -> Option<String> {
    residual_caveat_at(rel, HALLEN_REL_RESIDUAL_CAVEAT)
}

/// The pivot ratio ([`crate::HallenRouted::pivot_ratio`]) below which
/// [`pivot_ratio_caveat`] speaks. The columns of the matrix are scaled before its rows
/// (PR 10a), so a large load does not lower it (FND-519).
///
/// Measured with that scaling, each ratio with how far a change that should move nothing
/// moves the currents, of the largest. Junctions, loops and radius steps in usual pieces:
/// 3e-2 to 0.33. A 4 mm bar between two junctions on 1 mm wire: 1.9e-3 in pieces of 0.22 mm
/// (6e-10), 4.9e-6 at 0.13 mm (8.6e-6, not announced), 4.0e-7 at 0.12 mm (1.5e-4,
/// announced), 7.9e-11 at 0.074 mm (0.7, `Z` still plausible). A 0.2 m thick wire beside a
/// dipole: 6.6e-14 in pieces of a sixteenth of its radius (0.5).
///
/// Those are the linear basis's with the reduced kernel. With its kernel averaged round the
/// wire ([`crate::ring`], FND-524) short pieces no longer make the system singular: that bar
/// reads 1.2e-2 at 0.12 mm and moves by 1.5e-13, that thick wire 1.1e-3. What is left below
/// the limit is a closed loop far smaller than a wavelength, in either basis: 5 m square,
/// 4.6e-7 at 10 Hz.
///
/// The pulse basis is judged by it too (FND-518), and no deck is known to go below it there:
/// that wire reads 3.1e-6 in the pulse basis, a dipole of 5 cm radius in 801 pieces 3.5e-6
/// (its currents good to 2.1e-8), 1e9 ohm in a dipole 4.8e-2 and a loop at 1 kHz 4.6e-5. The
/// sinusoidal solver has a limit of its own, [`SINUSOIDAL_PIVOT_RATIO_CAVEAT`].
pub const LINEAR_PIVOT_RATIO_CAVEAT: f64 = 1e-6;

/// [`LINEAR_PIVOT_RATIO_CAVEAT`] for the sinusoidal solver, whose projected system a large
/// load brings far lower while its answer stays sound (FND-518).
///
/// Measured with 1e7 to 1e18 ohm in a dipole and a three-element yagi, at the feed and beside
/// it: the ratio falls as one over the load, 5.8e-7 at 1e9 ohm in the feed, and the largest
/// error of a current against a QR of the same system is 1.5e-17 to 1.6e-16 over the ratio
/// down to 1e-15, the same as what a change of one unit in the last place of the matrix does.
/// So at the limit about 1e-6 of the largest current is in doubt: 1.1e-6 at 5.8e-11 (1e13
/// ohm), 1.7e-4 at 5.2e-13 and 8 % at 1.2e-15. The lowest known on a deck anyone might write
/// is 5.4e-7.
///
/// Nothing else watches for it. The residual that sends this solver back to the pulse basis
/// does not see an error along the direction its system sees least (FND-520).
pub const SINUSOIDAL_PIVOT_RATIO_CAVEAT: f64 = 1e-10;

/// A solve's pivot ratio with the solver it is of, which has its own limit: a run may hold
/// both, where the sinusoidal solver fell back at some of its points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PivotRatio {
    /// [`crate::HallenRouted::pivot_ratio`], in either Hallén basis.
    Hallen(f64),
    /// [`crate::HallenSolution::pivot_ratio`] of [`crate::solve_hallen_sinusoidal_basis`].
    Sinusoidal(f64),
}

impl PivotRatio {
    /// The ratio, its limit, and what most likely took it below.
    fn judged(self) -> (f64, f64, &'static str) {
        match self {
            Self::Hallen(r) => (
                r,
                LINEAR_PIVOT_RATIO_CAVEAT,
                "some pieces are probably far shorter than their wire's radius, or a closed \
                 loop is far smaller than a wavelength",
            ),
            Self::Sinusoidal(r) => (
                r,
                SINUSOIDAL_PIVOT_RATIO_CAVEAT,
                "a load is probably far larger than any real one",
            ),
        }
    }

    /// The caveat for a solve whose pivots span more than its limit allows, or `None`. It says
    /// that the answer may be unreliable, not that it is wrong. The residual cannot say it: an
    /// elimination satisfies its equations whatever its answer is worth. `NaN` is caveated.
    pub fn caveat(self) -> Option<String> {
        let (ratio, limit, cause) = self.judged();
        if ratio >= limit {
            return None;
        }
        Some(format!(
            "the linear system is nearly singular; {cause} (smallest over largest pivot \
             {ratio:.1e}, below {limit:.0e}): the currents and the feedpoint impedance may be \
             unreliable though they look plausible (FND-504)"
        ))
    }

    /// How far above its limit the ratio is.
    fn margin(self) -> f64 {
        let (ratio, limit, _) = self.judged();
        ratio / limit
    }
}

/// [`PivotRatio::caveat`] of a solve in either Hallén basis, on conductor paths or on the
/// section graph.
pub fn pivot_ratio_caveat(ratio: f64) -> Option<String> {
    PivotRatio::Hallen(ratio).caveat()
}

/// The caveats about how well a Hallén system was solved, for a run's worst relative
/// residual `rel` against `threshold` ([`residual_caveat_at`]) and its worst pivot ratio
/// ([`PivotRatio::caveat`]), each `None` where no route of the run has one. The one list
/// for the CLI's run and probe, the worker, the bindings and the GUI.
pub fn solved_system_caveats(
    rel: Option<f64>,
    threshold: f64,
    pivot_ratio: Option<PivotRatio>,
) -> Vec<String> {
    rel.and_then(|rel| residual_caveat_at(rel, threshold))
        .into_iter()
        .chain(pivot_ratio.and_then(PivotRatio::caveat))
        .collect()
}

/// The worse of a run's pivot ratio so far and the next point's: the smaller of its own
/// limit, `NaN` the worst there is. `None` (a point whose route has none) changes nothing.
pub fn worst_pivot_ratio(acc: Option<PivotRatio>, next: Option<PivotRatio>) -> Option<PivotRatio> {
    match (acc, next) {
        (Some(a), Some(r)) if a.margin().is_nan() || a.margin() <= r.margin() => Some(a),
        (_, Some(r)) => Some(r),
        (a, None) => a,
    }
}

/// The worse of a run's residual so far and the next point's, for a run's one
/// FND-302 line. `NaN` is the worst there is: it is kept once seen, and taken
/// when it arrives. `None` (a point with no judged residual) changes nothing.
pub fn worst_residual(acc: Option<f64>, next: Option<f64>) -> Option<f64> {
    match (acc, next) {
        (Some(a), Some(r)) if a.is_nan() || (!r.is_nan() && r <= a) => Some(a),
        (_, Some(r)) => Some(r),
        (a, None) => a,
    }
}

/// One line for a whole sweep's negative-resistance points, or `None`.
///
/// The per-point sentence embeds `Re Z = {z_re:.3}`, so every point's text
/// differs and any dedup on message identity fails — a 500-point junctioned
/// sweep raises 500 distinct warnings. The GUI solved that by aggregating and
/// `fnec_py` did not, which made the GUI's fix a local one (FND-032). Shared, so
/// there is one sentence for the situation rather than one per frontend.
///
/// The cause is a property of the geometry, fixed for the whole sweep, so it is
/// stated once rather than repeated with each point's own impedance.
pub fn swept_negative_resistance_caveat(
    z_res: &[f64],
    deck: &NecDeck,
    segs: &[Segment],
    ctx: SolverContext<'_>,
) -> Option<String> {
    let n = z_res.iter().filter(|z| is_negative_resistance(**z)).count();
    if n == 0 {
        return None;
    }
    Some(format!(
        "{n} of {} sweep points report negative feedpoint resistance, which is \
         physically impossible for a passive antenna; those results are unreliable — {}",
        z_res.len(),
        negative_resistance_cause(deck, segs, ctx)
    ))
}

/// The explanation [`negative_resistance_warning`] offers, on its own.
///
/// Public because a caller that reports *many* negative points — a frequency sweep
/// over a junctioned deck goes negative at nearly every point — needs the cause
/// once rather than the whole per-point sentence repeated. The cause depends only
/// on the geometry and the deck, both fixed across a sweep.
///
/// Exposing it beats letting such a caller split the message on its punctuation:
/// two of the three causes contain an em-dash themselves, so that surgery silently
/// returns a fragment.
pub fn negative_resistance_cause(
    deck: &NecDeck,
    segs: &[Segment],
    ctx: SolverContext<'_>,
) -> String {
    // The MPIE models junctions correctly, so a junction is never the reason
    // there — this cause is a claim about the solver, not about the deck. It was
    // an arm in the CLI, which meant the GUI running an MPIE solve would have
    // recommended the solver it was already running.
    // A negative load is the first explanation, whatever the solver: the feed
    // carries the load's resistance. It was diagnosed as "the reason is not
    // identified", and the remedy offered depended on how the load was spelled
    // (FND-209).
    if ctx.loads.negative {
        return "a load in this run has negative resistance (an LD card or a \
                --loads-config load), and the feedpoint resistance includes it — check \
                the loads before suspecting the solver"
            .to_string();
    }
    if ctx.kind == SolverKind::Mpie {
        return "please report it as a solver defect".to_string();
    }
    let mpie_remedy = ctx.mpie_remedy;
    if has_wire_junction(segs) {
        "commonly a junctioned-geometry limitation (see PH9-CHK-002)".to_string()
    } else if mpie_compatible_deck(deck) {
        // Saying "junctioned-geometry limitation" here would send the reader after
        // a cause the deck does not contain.
        format!(
            "this geometry has no wire junction, so the usual junctioned-geometry cause \
             (PH9-CHK-002) does not apply and the reason is not identified — {mpie_remedy} \
             to cross-check, and please report it if it persists"
        )
    } else {
        "this geometry has no wire junction, so the usual junctioned-geometry cause \
         (PH9-CHK-002) does not apply and the reason is not identified — the MPIE \
         cross-check is unavailable for this deck, so please report it"
            .to_string()
    }
}

/// Whether the geometry contains a genuine wire junction — a bend, a T/Y, or a
/// start-to-start split.
///
/// Uses the same merged (collinear-conductor) grouping as
/// [`feedpoint_at_junction_warnings`], so the two cannot disagree: a straight
/// conductor merely split across several `GW` cards is *not* a junction, because
/// the solver does not treat it as one.
///
/// Exists so a diagnostic can check whether a junction-based explanation applies
/// before offering one. Blaming "a junctioned-geometry limitation" on a single
/// straight wire sends the reader after a cause that is not present.
pub fn has_wire_junction(segs: &[Segment]) -> bool {
    let merged = merge_collinear_wire_endpoints(segs);
    !detect_wire_junctions(segs, &merged).is_empty()
}

/// PH9-CHK-006: an antenna **very low over finite ground** has only an approximate
/// feedpoint impedance.
///
/// fnec models finite ground (GN0/GN2) with a reflection-coefficient image, which
/// matches nec2c's reflection-coefficient method (GN0) and, for heights ≥ ~0.2 λ,
/// the exact Sommerfeld solution (GN2) to ~10 %. Below ~0.1 λ the two diverge
/// sharply: the Sommerfeld **surface wave** dominates and the reflection-coefficient
/// approximation becomes unreliable — for a horizontal λ/2 dipole at 0.025 λ its ΔR
/// is −24 Ω where the Sommerfeld truth is **+9 Ω**, a sign error.
///
/// `surface_wave_modelled` suppresses the warning for a caller that *did* model the
/// surface wave (the CLI's `--ground-solver sommerfeld`, once its correction actually
/// applied) — the sentence would otherwise deny the very correction the caller made.
pub fn low_finite_ground_warning(
    segs: &[Segment],
    ground: &GroundModel,
    freq_hz: f64,
    surface_wave_modelled: bool,
) -> Option<String> {
    if !matches!(ground, GroundModel::SimpleFiniteGround { .. })
        || freq_hz <= 0.0
        || surface_wave_modelled
    {
        return None;
    }
    let lambda = C0 / freq_hz;
    let min_z = segs
        .iter()
        .flat_map(|s| [s.start[2], s.end[2]])
        .fold(f64::INFINITY, f64::min);
    if !min_z.is_finite() || min_z < 0.0 {
        return None; // buried / below ground is handled by the geometry error path
    }
    if min_z >= 0.1 * lambda {
        return None;
    }
    Some(format!(
        "antenna is {:.3} λ ({:.3} m) above finite ground (below ~0.1 λ); {LOW_GROUND_FED}",
        min_z / lambda,
        min_z
    ))
}

/// What the low-ground caveat says of a fed antenna.
const LOW_GROUND_FED: &str =
    "the near-ground feedpoint impedance uses a reflection-coefficient approximation and does \
     not model the Sommerfeld surface wave, so it is only approximate here (finite-ground \
     impedance is accurate to ~10% for heights ≥ ~0.2 λ — see PH9-CHK-006)";

/// What it says of a receiving one, which has no feedpoint. On a level half-wave wire the
/// current was 4.1 times nec2c's at 0.01 λ, 2.2 times at 0.03 λ and 1.06 times at 0.1 λ.
const LOW_GROUND_RECEIVING: &str =
    "the received current uses a reflection-coefficient approximation and does not model the \
     Sommerfeld surface wave, and can be several times too large here (on a level half-wave \
     wire 4 times at 0.01 λ, twice at 0.03 λ, FND-526)";

// ---------------------------------------------------------------------------
// Hallén-path caveats, shared by every frontend that runs one
// ---------------------------------------------------------------------------

/// Every caveat a Hallén solve of this deck earns from its *geometry and ground*,
/// in the order the CLI has always printed them.
///
/// The single producer of this set (FND-020). Before it existed, the CLI listed
/// the three calls in one place and the distributed path listed two of them in
/// another, so a deck at 0.03 λ over `GN 2` — or one fed on a junction — came back
/// through `--hosts` as bare numbers.
///
/// **Add a new deck-derived Hallén caveat here, not at a call site.** That is what
/// makes the set reach every frontend by construction rather than by whoever
/// remembers. Caveats that depend on options a particular frontend owns — a
/// declined `--ground-solver sommerfeld` request, an execution-mode fallback —
/// deliberately stay with that frontend, because no other frontend can even make
/// the request.
///
/// Caller-gated on the solver, not gated here: the MPIE models junctions, loops
/// and the surface wave correctly, so none of these apply to it. Passing that in
/// would mean this crate knowing about a CLI-private `SolverMode`.
///
/// `laplace` is the run's `--loads-config` loads (`&[]` for a frontend that has
/// none): a caveat about loads is about the loads the run solves with, not the
/// deck's cards alone (FND-288).
///
/// `basis` is the Hallén basis the run solves in: FND-505's short-tip caveat and
/// FND-278's joined-gaps caveat are the pulse basis's and are left out under `linear`
/// (FND-504, PR 6 decision D7, PR 8 decision D6).
#[allow(clippy::too_many_arguments)]
pub fn hallen_geometry_caveats(
    deck: &NecDeck,
    segs: &[Segment],
    laplace: &[crate::loads::LaplaceLoad],
    ground: &GroundModel,
    freq_hz: f64,
    surface_wave_modelled: bool,
    remedies: Remedies<'_>,
    basis: crate::HallenBasis,
) -> Vec<String> {
    let mut out = frequency_independent_caveats(deck, segs, ground, remedies, basis);
    // Two caveats about a row of the pulse basis, which `linear` does not have.
    // FND-278's joined row drops the jump of `A·t̂` at a bend, which the linear basis
    // carries (PR 8 decision D6). FND-505's short-tip caveat would say the conductance
    // reads low where the linear basis reads it on nec2c's side (PR 6 decision D7).
    if basis == crate::HallenBasis::Pulse {
        out.extend(joined_gaps_at_a_bend_warning(
            deck,
            segs,
            laplace,
            freq_hz,
            remedies.mpie,
        ));
        out.extend(short_free_end_warnings(deck, segs, freq_hz, remedies));
        out.extend(split_run_warning(deck, segs, remedies.linear));
    } else {
        out.extend(uncut_ports_note(deck, segs, laplace));
    }
    out.extend(unreferenced_graph_caveats(deck, segs, basis));
    if let Some(w) = low_finite_ground_warning(segs, ground, freq_hz, surface_wave_modelled) {
        out.push(with_low_ground_remedies(
            w, deck, segs, ground, freq_hz, remedies, basis,
        ));
    }
    out
}

/// The linear basis as a pulse caveat's remedy, where the frontend offers it and it does not
/// refuse the deck for something else.
fn linear_where_it_solves<'a>(
    deck: &NecDeck,
    segs: &[Segment],
    remedy: Option<&'a str>,
) -> Option<&'a str> {
    remedy.filter(|_| crate::hallen_session::linear_unimplemented(deck, segs).is_none())
}

/// A straight run one segment long, which the solve splits into three (FND-504), in the
/// pulse basis: it steps wherever a wire is cut at a bend, a junction or a radius step, and
/// the step on a short run is large. On an inverted V fed on such a run it is 29 Ω from the
/// linear basis at 5 mm and 115 at 2.1 mm, on 1 mm wire at 14.2 MHz.
///
/// Said of every such run, with no length above which it is silent: the best rule found on
/// 705 practice decks, a run shorter than a fifth of the longer segment beside it, was
/// silent on 106 of the 370 other decks where the split leaves pulse further off than one
/// segment did, at up to 1.5 times that segment. Names the shortest run.
fn split_run_warning(
    deck: &NecDeck,
    segs: &[Segment],
    linear_remedy: Option<&str>,
) -> Option<String> {
    let runs = crate::geometry::split_run_centres(deck, segs);
    let &at = runs
        .iter()
        .min_by(|&&a, &&b| segs[a].deck_length().total_cmp(&segs[b].deck_length()))?;
    let s = &segs[at];
    let more = match runs.len() {
        1 => String::new(),
        n => format!(" (the shortest of {n} such runs)"),
    };
    let remedy = linear_where_it_solves(deck, segs, linear_remedy)
        .map(|r| format!("; {r}"))
        .unwrap_or_default();
    Some(format!(
        "the straight run at tag {} segment {}, {} mm long{more}, is one segment and is solved \
         in three pieces; the pulse basis can be off by tens of ohms or more there, most on a \
         short run that carries the source (FND-504){remedy}",
        s.tag,
        s.tag_index,
        (s.deck_length() * 1e6).round() / 1e3
    ))
}

/// What the linear basis solves without a trusted value to compare it with (FND-504,
/// PR 9h): a closed loop, and a place where wires of different radius meet, a junction of
/// unequal wires included. Both rest on exact self-checks and on convergence. Said once
/// for each kind, however many places have it, and like every caveat of a deck's geometry
/// again at each point of an `FR` sweep on the main command; a plain junction and a chain
/// say nothing.
///
/// The pulse basis says the radius-step half, by the same test: it solves the same nodes, is
/// further from its own refined value there (a telescope of one-piece tubes by about 10 Ω),
/// and has no reference either.
///
/// Asked of the graph the solve takes, so a merged step under
/// [`crate::hallen_session::JUNCTION_TOL_M`] is silent, and wires standing on perfect ground
/// are asked with their images (PR 9i): a wire grounded at both ends is a loop, which is
/// said as such. A step is counted once, not with its image.
fn unreferenced_graph_caveats(
    deck: &NecDeck,
    segs: &[Segment],
    basis: crate::HallenBasis,
) -> Vec<String> {
    let linear = basis == crate::HallenBasis::Linear;
    // A graph this basis refuses is not one it solves.
    if !crate::hallen_session::takes_graph(deck, segs)
        || (linear && crate::hallen_session::linear_unimplemented(deck, segs).is_some())
    {
        return Vec::new();
    }
    let ground = crate::ground_model_from_deck(deck);
    let doubled = crate::ground_contact::doubled_segments(segs, &ground);
    let solved = match &doubled {
        Ok(Some((doubled, _))) => doubled.as_slice(),
        _ => segs,
    };
    let Some(graph) = crate::section_graph::build_section_graph(solved) else {
        return Vec::new();
    };
    let name = if linear { "linear" } else { "pulse" };
    let label = |what: &str, kind: &str| {
        format!(
            "the {name} basis solves {what}, but no trusted reference value exists for \
             {kind}: it rests on exact self-checks and convergence only (FND-504)"
        )
    };
    let mut out = Vec::new();
    if !linear {
        // Loops: the linear basis's own label.
    } else if crate::section_graph::build_section_graph(segs).is_some_and(|own| own.has_loop()) {
        out.push(label("this closed loop", "loops"));
    } else if graph.has_loop() {
        out.push(label("this loop closed through the ground", "loops"));
    }
    // No wire of the deck is below a ground it stands on; its images are.
    let own = |p: &[f64; 3]| {
        matches!(ground, GroundModel::FreeSpace) || p[2] > -crate::hallen_session::JUNCTION_TOL_M
    };
    match graph.unequal_radii(solved).filter(own).count() {
        0 => {}
        1 => out.push(label("this radius step", "radius steps")),
        _ => out.push(label("these radius steps", "radius steps")),
    }
    out
}

/// The low-ground caveat with the remedies this frontend can offer and this deck
/// can take — last, after any sweep annotation. It named none (FND-217), then only
/// the Sommerfeld correction, which is a feedpoint-only fix 3–5 % from nec2c GN 2;
/// the MPIE puts the surface wave into the solve and is ~0.5 % (parity sweep,
/// `R-lowground`). The MPIE is named only where that is measured
/// ([`mpie_low_ground_measured`]); the Sommerfeld correction only where it applies
/// inside its measured band — not where a segment is longer than its height, where
/// it declines, nor below 0.01 λ, where it reads R 6–23 % low on a λ/2 dipole
/// and further off on a longer wire (FND-325, FND-367). In the linear basis the same option
/// is no correction but the solve with the surface wave in it (FND-526), named wherever that
/// takes the deck and has been compared with nec2c. `freq_hz`
/// is the frequency the caveat is about: a sweep's lowest, its worst case.
fn with_low_ground_remedies(
    caveat: String,
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    freq_hz: f64,
    remedies: Remedies<'_>,
    basis: crate::HallenBasis,
) -> String {
    let caveat = if crate::deck_has_plane_wave(deck) {
        caveat.replace(LOW_GROUND_FED, LOW_GROUND_RECEIVING)
    } else {
        caveat
    };
    let near = |c: &Card| matches!(c, Card::Ne(_) | Card::Nh(_));
    let caveat = if deck.cards.iter().any(near) {
        format!("{caveat}; NE and NH are the fields of those currents")
    } else {
        caveat
    };
    let in_solve = basis == crate::HallenBasis::Linear;
    let mpie = remedies
        .mpie_low_ground
        .filter(|_| mpie_compatible_deck(deck) && mpie_low_ground_measured(deck, segs));
    let sommerfeld = remedies.sommerfeld.filter(|_| {
        if in_solve {
            crate::surface_wave::surface_wave_recommendable(segs, ground, freq_hz)
        } else {
            crate::sommerfeld::correction_verdict(deck, segs, freq_hz).recommendable()
        }
    });
    match (mpie, sommerfeld) {
        (Some(m), Some(s)) if in_solve => {
            format!("{caveat} — {s}, or {m}; each puts the surface wave into the solve itself")
        }
        (None, Some(s)) if in_solve => {
            format!("{caveat} — {s}, which puts the surface wave into the solve itself")
        }
        (Some(m), Some(s)) => format!(
            "{caveat} — {m}, which puts the surface wave into the solve itself, or {s}, \
             which corrects this straight wire's feedpoint impedance"
        ),
        (Some(m), None) => {
            format!("{caveat} — {m}, which puts the surface wave into the solve itself")
        }
        (None, Some(s)) => format!("{caveat} — {s}, which adds the surface wave for this deck"),
        (None, None) => caveat,
    }
}

/// Where the MPIE's near-ground answer is measured against nec2c GN 2: one feed on one
/// unbranched open wire, straight or bent (the parity sweep's `R-lowground` decks —
/// horizontal and vertical dipoles, an inverted-V). Junctions, loops and several
/// wires are not measured there, and neither is a deck with several feeds: since the
/// centred feed (FND-224) its ports agree, but no two-feed deck over GN 2 has a nec2c
/// reference in `R-lowground` yet — the exclusion stands on evidence, not the feed.
pub(crate) fn mpie_low_ground_measured(deck: &NecDeck, segs: &[Segment]) -> bool {
    // One driven segment: two cards on one segment are one feed (FND-305).
    if driven_feeds(deck, segs).len() != 1 {
        return false;
    }
    let g = crate::mpie::geometry_from_segments(segs);
    let n = g.nodes.len();
    // One open path: n − 1 segments, every node of degree ≤ 2, exactly two ends.
    // (A cycle would need as many segments as nodes; a second path, two more ends.)
    if n < 2 || g.segments.len() + 1 != n {
        return false;
    }
    let mut degree = vec![0usize; n];
    for s in &g.segments {
        degree[s[0]] += 1;
        degree[s[1]] += 1;
    }
    degree.iter().all(|&d| (1..=2).contains(&d)) && degree.iter().filter(|&&d| d == 1).count() == 2
}

/// The low-ground caveat over a sweep, with the remedies — what
/// [`hallen_geometry_caveats_swept`] emits, for a frontend that renders the
/// frequency-independent caveats elsewhere (the GUI's sweep).
pub fn low_ground_caveat_swept(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    freqs_hz: &[f64],
    surface_wave_modelled: bool,
    remedies: Remedies<'_>,
    basis: crate::HallenBasis,
) -> Option<String> {
    let worst = freqs_hz
        .iter()
        .copied()
        .filter(|f| *f > 0.0)
        .fold(f64::INFINITY, f64::min);
    swept_low_ground_caveat(segs, ground, freqs_hz, surface_wave_modelled)
        .map(|w| with_low_ground_remedies(w, deck, segs, ground, worst, remedies, basis))
}

/// Every `EX` card whose type this build does not recognise.
///
/// A **warning**, not an error, and the distinction is the whole point. The deck
/// cannot be solved — `build_excitation` refuses an unrecognised type — but the
/// GUI's keystroke-time strip renders `diagnose`'s *warnings* and deliberately
/// swallows its errors, on the reasoning that a hard rejection is surfaced by the
/// action the user ran. That left a deck with an unknown `EX` type looking clean
/// while typing and failing on Solve, with nothing in between (FND-039).
///
/// So this warns that the solve will refuse, rather than claiming the deck is
/// merely imperfect. Phrased to say what will happen, not to imply it might work.
pub fn unrecognised_excitation_warnings(deck: &NecDeck) -> Vec<String> {
    deck.cards
        .iter()
        .filter_map(|c| match c {
            Card::Ex(ex) => match ex.kind() {
                nec_model::card::ExcitationKind::Unknown(t) => Some(format!(
                    "EX type {t} (tag {}, segment {}) is not a recognised excitation; \
                     NEC-2 defines types 0-5, and the solve will refuse this deck",
                    ex.tag, ex.segment
                )),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// Why a deck's requested frequencies cannot be solved, if they cannot.
///
/// A frequency must be **finite and strictly positive**. Nothing checked this, and
/// the results were not merely wrong but confidently wrong (FND-056), measured at
/// `e5cc774` on a 21-segment dipole:
///
/// - `FR 0 1 0 0 0.0 0` drives the current to exactly zero, so `Z = V/I` takes
///   its zero-current branch and prints the `EX` source voltage back as an
///   impedance — `1.000000 + j0.000000`, exit 0, no warning.
/// - `FR 0 1 0 0 -14.2 0` returns `67.161824 + j32.275596`, the exact complex
///   **conjugate** of the +14.2 MHz answer. A typo'd minus sign flips the
///   reactance between capacitive and inductive and reports it as fact.
///
/// The check is over the **generated** frequencies, not the card's first field: a
/// descending sweep passes any start-value test and still walks into negative
/// frequency. `FR 0 5 0 0 10.0 -3.0` solves and reports `FREQ_MHZ -2.000000`.
///
/// Finiteness is checked in **hertz**, not megahertz, and that is not pedantry:
/// every frontend multiplies by 1e6, so a *finite* field near the top of the range
/// becomes an infinite frequency. `FR 0 1 0 0 1e303 0` — every field finite, so
/// the parser's own finiteness check passes it — produced `FREQ_MHZ inf`, `NaN`
/// currents, and `Z = 1.000000 + j0.000000`: both of the defects this function
/// exists to stop, from a deck it would otherwise have accepted.
pub fn frequency_error(deck: &NecDeck) -> Option<String> {
    // The **governing** card only. An earlier card is superseded and never runs
    // (see `frequency::governing_fr_sweep`), and nec2c answers a deck whose first
    // FR is degenerate and whose last is fine — refusing it would be a rejection
    // the reference does not make. A superseded card that is *also* degenerate is
    // reported by `superseded_frequency_warnings` instead: ignored and broken is
    // a caveat, not a refusal.
    let sweep = crate::frequency::governing_fr_sweep(deck)?;
    // Every expanded value, not the endpoints. The endpoints bracket the rest in
    // magnitude only, so a negative multiplicative ratio hid a negative
    // frequency between two positive extremes (FND-097).
    {
        let f = sweep.unusable_frequency_mhz()?;
        let hz = f * 1e6;
        let what = if sweep.len() > 1 {
            format!(
                "the sweep starting at {} MHz reaches {f} MHz",
                sweep.start_mhz
            )
        } else {
            format!("{f} MHz is not a usable frequency")
        };
        // One cause per case: quoting all three would leave the reader to work
        // out which applies to the deck in front of them.
        let why = if !hz.is_finite() {
            "a frequency at or beyond the limit of the number format overflows \
             to infinity once converted to hertz, and every current solved from \
             it comes out NaN"
        } else if f < 0.0 {
            "a negative frequency returns the complex conjugate of its positive \
             counterpart, which silently flips the reactance between capacitive \
             and inductive"
        } else {
            "a zero frequency drives the current to zero, so the reported \
             impedance becomes the source voltage rather than an impedance"
        };
        Some(format!(
            "FR: {what}; {why}. Frequencies must be > 0{}",
            if f == 0.0 {
                fr_field_hint(deck)
            } else {
                String::new()
            }
        ))
    }
}

/// FND-287: a zero frequency on a card whose I3 or I4 is not zero is almost
/// always fnec's retired `FR I1 I2 F1 F2` shorthand written with integers, which
/// NEC-2 reads by position: the frequency is F1, the fifth field. Read from the
/// deck's record of its program cards, the positional fields as NEC reads them.
fn fr_field_hint(deck: &NecDeck) -> String {
    let Some(([i1, i2, i3, i4], _)) = deck
        .program_cards
        .iter()
        .rev()
        .find(|c| c.mnemonic == "FR")
        .map(|c| c.fields)
    else {
        return String::new();
    };
    if i3 == 0 && i4 == 0 {
        return String::new();
    }
    format!(
        " (the frequency is F1, the fifth field: FR {i1} {i2} {i3} {i4} reads I3 = {i3}, \
         I4 = {i4}, F1 = 0, which nec2c solves to NaN; did you mean FR {i1} {i2} 0 0 {i3} {i4}?)"
    )
}

/// Caveats about `FR` cards that do not govern the solve.
///
/// Two kinds, and both are warnings rather than errors: the card is superseded
/// (so fnec will not run it, though NEC-2 might have), and separately it may be
/// degenerate. A degenerate card that never runs is not grounds to refuse a deck
/// the reference answers — but it is almost certainly a typo, so it is said out
/// loud.
fn superseded_frequency_warnings(deck: &NecDeck) -> Vec<String> {
    let mut out = crate::frequency::superseded_fr_warnings(deck);
    let sweeps = crate::frequency::fr_sweeps(deck);
    if sweeps.len() > 1 {
        for (i, s) in sweeps[..sweeps.len() - 1].iter().enumerate() {
            if s.unusable_frequency_mhz().is_some() {
                out.push(format!(
                    "FR card {} is also not a usable frequency ({} MHz); it is \
                     superseded, so this refuses nothing — but it is very likely a typo",
                    i + 1,
                    s.start_mhz
                ));
            }
        }
    }
    out.extend(fr_truncation_warning(deck));
    out
}

/// A card asking for more points than will be expanded: say so rather than
/// silently returning a shorter sweep than the deck requested.
///
/// Public so a frontend whose views solve one point of the card (the GUI) can
/// leave out this exact sentence, which is false of them, by equality rather than
/// by matching its words (FND-428).
pub fn fr_truncation_warning(deck: &NecDeck) -> Option<String> {
    let g = crate::frequency::governing_fr_sweep(deck)?;
    g.is_truncated().then(|| {
        format!(
            "FR asks for {} frequency points; only the first {} are solved",
            g.len(),
            crate::frequency::MAX_FR_POINTS
        )
    })
}

/// What a view that solves one frequency says of a several-point governing `FR`
/// card: which frequency it solved, of how many, and `remedy` for the rest
/// (FND-428). `None` for a card of one point, or none. `views` names the views,
/// as "the Solve, Currents and Pattern views".
///
/// The count is the governing card's own (`governing_fr_sweep`, FND-417's), not
/// its expansion's, so a card past the expansion cap says how many it asked for;
/// the frequency is the expansion's first, the one those views solve.
pub fn first_frequency_note(deck: &NecDeck, views: &str, remedy: &str) -> Option<String> {
    let n = crate::frequency::governing_fr_sweep(deck)?.len();
    if n <= 1 {
        return None;
    }
    let first_mhz = crate::frequency::frequencies_hz(deck).first()? / 1e6;
    Some(format!(
        "FR: {views} solve one frequency, {first_mhz} MHz, the first of the FR card's \
         {n} points; {remedy}"
    ))
}

/// Why a deck driven by two kinds of source at once cannot be solved, if it is.
///
/// Two mixes, both refused. Voltage + current was FND-036. Plane wave + driven
/// source was deliberately *out* of scope here until nec2c settled it: that deck
/// answers identically with the plane wave deleted, so NEC-2 takes the last `EX`
/// type and discards the rest rather than superposing transmit and receive. A
/// plane-wave-**only** deck is untouched — the mix is the problem, not receive.
///
/// The largest number of observation points one `RP`, `NE` or `NH` card may ask
/// for.
///
/// These grids are cheap per point — a far-field sample is a sum over segments —
/// so the cap is about the ALLOCATION, not the arithmetic. `rp_card_points` sizes
/// its vector with `Vec::with_capacity(n_theta * n_phi)`, which asks the
/// allocator for the whole thing at once: measured, a single
/// `RP 0 65535 65535 …` card requests **68 717 379 600 bytes** and aborts the
/// process (FND-093). `NE 0 500 500 500` asks for 3.2 GB the same way (FND-094).
///
/// The largest grid anywhere in this repository is 2 701 points
/// (`RP 0 37 73 …`, a 5°×5° full sphere), so this clears every real deck by a
/// factor of about 370.
pub const MAX_GRID_POINTS: u64 = 1_000_000;

/// The largest number of incidence angles a plane-wave sweep may ask for.
///
/// Two orders of magnitude tighter than [`MAX_GRID_POINTS`] because the cost is
/// not the same kind: an `RP` point is a sum over segments, but each incidence
/// angle of a receive sweep runs a **complete solve** — `O(N³)` in the segment
/// count — so a million of them is not a large allocation, it is a machine that
/// never answers.
///
/// The largest sweep anywhere in this repository is 63 angles.
pub const MAX_INCIDENCE_ANGLES: u64 = 10_000;

/// Refuse a deck whose observation grids are larger than fnec will build.
///
/// The fifth (and, with the card sum, sixth) appearance of one defect class: a deck-supplied dimension multiplied
/// into an allocation with nothing checking the product (FND-093, FND-094, and
/// before them FND-109 and FND-125). The others were fixed at their own call
/// sites; this one is a deck-level refusal because the products are visible in
/// the cards, and refusing here reaches all four frontends through the gate they
/// already share rather than needing four guards.
///
/// Every product is computed in `u64`. In `u32` — the type the cards arrive in —
/// `65536 * 65536` is 0, so the check that was supposed to catch the biggest
/// request would have waved it through as the smallest. The receive sweep still
/// has that multiply at `solve_session.rs`, where `n_theta * n_phi <= 1` returns
/// an empty pattern; it is now unreachable because this gate refuses first, but
/// unreachable-by-luck is how the next one of these gets written.
pub fn grid_budget_error(deck: &NecDeck) -> Option<String> {
    for card in &deck.cards {
        let (what, dims, cap) = match card {
            Card::Rp(rp) => (
                "RP",
                vec![u64::from(rp.n_theta.max(1)), u64::from(rp.n_phi.max(1))],
                MAX_GRID_POINTS,
            ),
            Card::Ne(ne) => (
                "NE",
                vec![u64::from(ne.nx), u64::from(ne.ny), u64::from(ne.nz)],
                MAX_GRID_POINTS,
            ),
            Card::Nh(nh) => (
                "NH",
                vec![u64::from(nh.nx), u64::from(nh.ny), u64::from(nh.nz)],
                MAX_GRID_POINTS,
            ),
            // A plane-wave EX carries NTHETA and NPHI in its tag and segment
            // fields, not a driven segment — reading them as one is FND-035.
            Card::Ex(ex) if ex.kind().is_plane_wave() => (
                "EX",
                vec![u64::from(ex.tag.max(1)), u64::from(ex.segment.max(1))],
                MAX_INCIDENCE_ANGLES,
            ),
            _ => continue,
        };
        let product: u64 = dims.iter().product();
        if product > cap {
            let shape: Vec<String> = dims.iter().map(ToString::to_string).collect();
            return Some(format!(
                "{what}: this card asks for {product} points ({}), and the limit \
                 is {cap}. fnec sizes the grid in one allocation, so a request \
                 this large aborts the process rather than answering slowly. \
                 Reduce the grid, or split the deck into several runs",
                shape.join(" x ")
            ));
        }
    }
    // The cap above is per card, but a point builds the tables of every card at
    // once: `main.rs` flattens all RP cards into one pattern table, and the NE
    // and NH cards each add one. Four maximal RP cards at ONE frequency held
    // 833 MB and nothing bounded their number (FND-332). The sum is what one
    // frequency point allocates, so it takes the same constant.
    let (total, cards) = deck_grid_points(deck);
    if total > MAX_GRID_POINTS {
        return Some(format!(
            "RP/NE/NH: the {cards} observation-grid cards of this deck ask for {total} \
             points in all, and the limit is {MAX_GRID_POINTS} for one frequency. fnec \
             builds every card's table at once, so a deck this large aborts the process \
             rather than answering slowly. Reduce the grids, or split the deck into \
             several runs"
        ));
    }
    None
}

/// The grid cards of a deck by kind: how many of each and how many observation
/// points they hold per frequency (FND-332, FND-359).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GridCards {
    /// `RP` cards, and their points.
    pub rp: (usize, u64),
    /// `NE` cards, and their points.
    pub ne: (usize, u64),
    /// `NH` cards, and their points.
    pub nh: (usize, u64),
}

/// The deck's grid cards by kind. `u64`, saturating: each card's product is
/// already bounded by the per-card cap in [`grid_budget_error`], but this is also
/// called by callers that run before or without it.
pub fn grid_cards(deck: &NecDeck) -> GridCards {
    let mut g = GridCards::default();
    for card in &deck.cards {
        let (slot, points) = match card {
            Card::Rp(rp) => (
                &mut g.rp,
                u64::from(rp.n_theta.max(1)).saturating_mul(u64::from(rp.n_phi.max(1))),
            ),
            Card::Ne(ne) => (
                &mut g.ne,
                u64::from(ne.nx)
                    .saturating_mul(u64::from(ne.ny))
                    .saturating_mul(u64::from(ne.nz)),
            ),
            Card::Nh(nh) => (
                &mut g.nh,
                u64::from(nh.nx)
                    .saturating_mul(u64::from(nh.ny))
                    .saturating_mul(u64::from(nh.nz)),
            ),
            _ => continue,
        };
        slot.0 += 1;
        slot.1 = slot.1.saturating_add(points);
    }
    g
}

/// The observation points one frequency point of this deck builds, summed over
/// every `RP`, `NE` and `NH` card, and the number of those cards (FND-332).
pub fn deck_grid_points(deck: &NecDeck) -> (u64, usize) {
    let g = grid_cards(deck);
    (
        g.rp.1.saturating_add(g.ne.1).saturating_add(g.nh.1),
        g.rp.0 + g.ne.0 + g.nh.0,
    )
}

impl GridCards {
    /// What a run that computes none of these cards says it did not compute, over
    /// `frequencies` frequency points: `the deck's RP card (2701 points × 3
    /// frequencies)`, one clause per kind present, or `None` for a deck with no
    /// grid card.
    ///
    /// One producer for every run that prints feedpoint impedances only — a JSON
    /// run (FND-359) and a distributed one (FND-360) — so the two cannot describe
    /// the same omission differently. It names the cards and the work, not a flag
    /// of the run's, since `fnec match` reports a JSON child's line to a user who
    /// never typed `--output-format json`.
    pub fn describe_unprinted(&self, frequencies: usize) -> Option<String> {
        let f = if frequencies == 1 {
            "1 frequency".to_string()
        } else {
            format!("{frequencies} frequencies")
        };
        let clauses: Vec<String> = [("RP", self.rp), ("NE", self.ne), ("NH", self.nh)]
            .into_iter()
            .filter(|(_, (cards, _))| *cards > 0)
            .map(|(name, (cards, points))| {
                if cards == 1 {
                    format!("{name} card ({points} points × {f})")
                } else {
                    format!("{cards} {name} cards ({points} points × {f})")
                }
            })
            .collect();
        match clauses.as_slice() {
            [] => None,
            [one] => Some(format!("the deck's {one}")),
            [init @ .., last] => Some(format!("the deck's {} and {last}", init.join(", "))),
        }
    }
}

/// The grid cards a feedpoints-only run leaves uncomputed, or `None` for a deck
/// with none ([`GridCards::describe_unprinted`] words them).
pub fn unprinted_grid_cards(deck: &NecDeck) -> Option<GridCards> {
    let g = grid_cards(deck);
    (g.rp.0 + g.ne.0 + g.nh.0 > 0).then_some(g)
}

/// Two current sources in one deck: fnec drives the first and silently ignores
/// the rest.
///
/// `solve_current_source_hallen` picks its source with a `find_map` over the
/// deck's `EX` cards (`current_source.rs:96`) and `first_current_source` does the
/// same (`hallen_session.rs:101`); the solve then pins the current at that ONE
/// segment and returns ONE port voltage. Every later current source contributes
/// nothing — and because the CLI builds a feedpoint row per `EX` card and prices
/// all of them from that single port voltage, the extra rows are not merely
/// missing, they are wrong.
///
/// Measured on a two-wire deck asking for 1 A on each of two tags, exit 0 with no
/// warning at all: both rows printed the SAME voltage, `42.004192 - j121.198169`,
/// which is the first source's port voltage, while the second row's current came
/// out `-0.250051 - j0.311050` A rather than the 1 A requested. That non-unity
/// current is the decisive part — it is induced current from the other element,
/// so the second source was never impressed, not merely mis-reported. Its
/// reported `170.74 + j272.30 Ω` is a wrong voltage over a current nobody drove
/// (FND-129).
///
/// Refusing is the honest interim, exactly as for the mixed-drive case below.
/// Supporting N current sources is real solver work: it needs N pinned
/// constraints and N port voltages, and `CurrentSourceFeedpoint` carries one of
/// each. The numbers were never meaningful, so nothing is lost by declining to
/// print them. No deck in `corpus/` carries two.
///
/// Deliberately NOT extended to delta gaps: fnec superposes voltage sources
/// across tags, and that path works. The separate defect where a second delta gap
/// on the SAME tag is dropped is FND-120, and sweeping it in here would hide it.
pub fn multiple_current_sources_error(deck: &NecDeck) -> Option<String> {
    let sources: Vec<_> = crate::excitation::feedpoints(deck)
        .filter(|(_, role)| *role == FeedpointRole::CurrentSource)
        .map(|(ex, _)| ex)
        .collect();
    if sources.len() < 2 {
        return None;
    }
    let first = sources[0];
    let second = sources[1];
    Some(format!(
        "EX: this deck has {n} current sources (type 4), and fnec drives only the \
         first (tag {ft} segment {fs}). The Hallén current-source solve pins the \
         current at a single segment and yields a single port voltage, so the one \
         on tag {st} segment {ss} is not driven at all — its feedpoint would be \
         reported from the first source's port voltage over a current its own \
         drive never produced. Solve them as separate decks and superpose the \
         results, or drive the deck with voltage sources (EX type 0)",
        n = sources.len(),
        ft = first.tag,
        fs = first.segment,
        st = second.tag,
        ss = second.segment,
    ))
}

/// A delta gap and a current source in one deck produce a **silently wrong**
/// answer, not merely an ambiguous one. The current-source solve replaces the
/// right-hand side entirely — `build_current_source_shape` drops the other `EX`
/// cards and the Hallén rows for the delta gap are zeroed — so its feedpoint is
/// priced over currents that never saw its drive. Measured on a 51-segment
/// dipole carrying both: the voltage feedpoint reports **0.678 + j0.086 Ω** where
/// the same deck without the current source gives **74.243 + j13.900**, a
/// hundredfold error at exit 0 with no warning (FND-036).
///
/// Superposition would be the physically correct answer and is real solver work.
/// Refusing is the honest interim: the numbers were never meaningful, so nothing
/// is lost by declining to print them.
///
/// Scope is deliberately the two *driven* kinds. A plane wave alongside a driven
/// source is a different mix — receive versus transmit — routed elsewhere, and it
/// has its own wrong answer recorded separately (FND-050) rather than being swept
/// in here on the way past.
pub fn mixed_excitation_error(deck: &NecDeck) -> Option<String> {
    let mut delta_gap = None;
    let mut current_source = None;
    for (ex, role) in crate::excitation::feedpoints(deck) {
        match role {
            FeedpointRole::DeltaGap if delta_gap.is_none() => delta_gap = Some(ex),
            FeedpointRole::CurrentSource if current_source.is_none() => current_source = Some(ex),
            _ => {}
        }
    }
    if let (Some(v), Some(i)) = (delta_gap, current_source) {
        return Some(format!(
            "EX: this deck is driven by both a voltage source (type {} on tag {} segment {}) \
             and a current source (type {} on tag {} segment {}). fnec solves one drive kind \
             at a time — the current-source path replaces the right-hand side, so the voltage \
             source's feedpoint would be reported from currents its own drive never produced. \
             Remove one, or solve them as separate decks",
            v.excitation_type, v.tag, v.segment, i.excitation_type, i.tag, i.segment
        ));
    }

    // A plane wave beside a *driven* source is the same mix one kind over
    // (FND-050). It reached a wrong answer by a different route: the CLI routes
    // any plane-wave-carrying deck to the receive solve, so the driven current
    // came out zero and `V/I` printed the source voltage — 1.000 + j0.000 for
    // `corpus/dipole-planewave-then-source-51seg.nec` — while the GUI and the
    // bindings, having no receive route, skipped the plane wave and answered
    // the plain dipole's Z. Three frontends, three answers, none flagged.
    //
    // Refusing loses nothing the reference offers. Measured: nec2c on that deck
    // with an `XQ` reports 79.348 + j46.223, **bit-identical** to the same deck
    // with the plane wave deleted — NEC-2 takes the last `EX` type and discards
    // the rest rather than superposing transmit and receive. So there is no
    // combined answer to lose; there is only a silent discard to make explicit.
    let driven = crate::excitation::feedpoints(deck)
        .find(|(_, role)| matches!(role, FeedpointRole::DeltaGap | FeedpointRole::CurrentSource));
    let plane_wave = deck.cards.iter().find_map(|c| match c {
        Card::Ex(ex) if ex.kind().is_plane_wave() => Some(ex),
        _ => None,
    });
    if let (Some((d, _)), Some(p)) = (driven, plane_wave) {
        return Some(format!(
            "EX: this deck carries both an incident plane wave (type {}) and a driven \
             source (type {} on tag {} segment {}). fnec solves one at a time, and NEC-2 \
             does not superpose them either — it runs the last EX type and discards the \
             rest. Solve the receive and transmit cases as separate decks",
            p.excitation_type, d.excitation_type, d.tag, d.segment
        ));
    }
    None
}

/// Why a deck has no feedpoint impedance to report — named, with the caller's
/// route to what it *can* have.
///
/// An impedance-shaped frontend (the GUI's Solve tab, `fnec_py.solve_deck_str`,
/// the distributed worker) prices a delta gap as `V / I` and a current source
/// from the solved port voltage (FND-045). It calls this only after both have
/// failed to find anything to price. The deck that then remains is a plane-wave
/// **receive** deck: it has an `EX` card and solves perfectly well for induced
/// currents and a pattern, but a receiving antenna has no feedpoint, so there is
/// no input impedance to return (FND-108).
///
/// This used to name only the current-source case, which every frontend had
/// since learned to price, so it returned `None` at both call sites and each fell
/// back to "no driven feedpoint (EX voltage source) found in deck" — true, but it
/// told the reader neither that the deck is fine nor where to solve it (FND-146).
///
/// `remedy` is the caller's, because the route differs: the GUI has a Currents
/// tab, `fnec_py` a currents entry point, the worker neither. A deck with no `EX`
/// at all never gets here — `pre_solve_error` refuses it first, naming the card.
pub fn unpriceable_feedpoint_error(deck: &NecDeck, remedy: &str) -> String {
    let plane_wave = deck.cards.iter().find_map(|card| match card {
        nec_model::card::Card::Ex(ex) if ex.kind().feedpoint_role() == FeedpointRole::PlaneWave => {
            Some(ex)
        }
        _ => None,
    });
    match plane_wave {
        Some(ex) => format!(
            "EX type {} is an incident plane wave: a receiving antenna has no feedpoint, \
             so there is no input impedance to report; {remedy}",
            ex.excitation_type
        ),
        // Defensive: every other deck is priced or refused before this runs.
        None => format!("no driven feedpoint (EX voltage or current source) in deck; {remedy}"),
    }
}

/// The same set for a whole frequency sweep.
///
/// Only one of these caveats depends on frequency, and it is the reason this
/// function exists: evaluating a sweep at a single frequency reports the wrong
/// answer for every other point. The low-ground check trips below 0.1 λ, so the
/// **lowest** swept frequency is the worst case — if it does not trip there it
/// trips nowhere.
///
/// `basis` is the Hallén basis the run solves in: FND-505's short-tip caveat and
/// FND-278's joined-gaps caveat are the pulse basis's and are left out under `linear`
/// (FND-504, PR 6 decision D7, PR 8 decision D6).
#[allow(clippy::too_many_arguments)]
pub fn hallen_geometry_caveats_swept(
    deck: &NecDeck,
    segs: &[Segment],
    laplace: &[crate::loads::LaplaceLoad],
    ground: &GroundModel,
    freqs_hz: &[f64],
    surface_wave_modelled: bool,
    remedies: Remedies<'_>,
    basis: crate::HallenBasis,
) -> Vec<String> {
    let mut out = frequency_independent_caveats(deck, segs, ground, remedies, basis);
    // The gaps are the run's loads at a frequency; a load's step is the same at
    // every swept point short of a load that vanishes at one, so the lowest
    // usable point stands for the sweep, as it does for the ground caveat.
    // Pulse basis only, as in `hallen_geometry_caveats` (D6 of PR 8).
    if let Some(f) =
        crate::frequency::lowest_usable_hz(freqs_hz).filter(|_| basis == crate::HallenBasis::Pulse)
    {
        out.extend(joined_gaps_at_a_bend_warning(
            deck,
            segs,
            laplace,
            f,
            remedies.mpie,
        ));
    }
    // FND-505's floor grows with frequency: judged once, at the highest. Pulse
    // basis only, as in `hallen_geometry_caveats` (D7).
    if let Some(f) =
        crate::frequency::highest_usable_hz(freqs_hz).filter(|_| basis == crate::HallenBasis::Pulse)
    {
        out.extend(short_free_end_warnings(deck, segs, f, remedies));
    }
    if basis == crate::HallenBasis::Pulse {
        out.extend(split_run_warning(deck, segs, remedies.linear));
    } else {
        out.extend(uncut_ports_note(deck, segs, laplace));
    }
    out.extend(unreferenced_graph_caveats(deck, segs, basis));
    if let Some(w) = low_ground_caveat_swept(
        deck,
        segs,
        ground,
        freqs_hz,
        surface_wave_modelled,
        remedies,
        basis,
    ) {
        out.push(w);
    }
    out
}

/// FND-588: a source, a port or a load on a segment the linear basis did not cut round its
/// gap. It solves as it did before there was a cut, and reads a little differently on a finer
/// mesh: too many loads, or a cut that would touch another wire.
fn uncut_ports_note(
    deck: &NecDeck,
    segs: &[Segment],
    laplace: &[crate::loads::LaplaceLoad],
) -> Option<String> {
    let n = crate::geometry::uncut_ports(deck, laplace, segs);
    (n > 0).then(|| {
        format!(
            "the mesh is not refined round {n} of the sources, ports and loads (more than {} \
             loaded segments, more than {} segments in all, or another wire in the way), so Z \
             depends more on the length of their segments; compare it on a finer mesh (FND-588)",
            crate::geometry::MAX_CUT_LOADS,
            crate::geometry::MAX_SEGMENTS,
        )
    })
}

/// The caveats that hold for the deck regardless of frequency.
fn frequency_independent_caveats(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    remedies: Remedies<'_>,
    basis: crate::HallenBasis,
) -> Vec<String> {
    let mpie_remedy = remedies.mpie;
    let mut out = Vec::new();
    if let Some(w) = unsupported_topology_warning(deck, segs, mpie_remedy) {
        out.push(w);
    } else if let Some(w) = bent_conductor_warning(deck, segs, mpie_remedy) {
        out.push(w);
    }
    if let Some(w) = slanted_over_ground_warning(deck, segs, ground, mpie_remedy) {
        out.push(w);
    }
    if let Some(w) = radius_step_warning(deck, segs, mpie_remedy) {
        out.push(w);
    }
    out.extend(feedpoint_at_junction_warnings(deck, segs));
    out.extend(free_end_feed_warnings(deck, segs));
    if basis == crate::HallenBasis::Pulse {
        out.extend(close_wires_in_pulse_warnings(
            deck,
            segs,
            ground,
            remedies.linear,
        ));
        out.extend(narrow_joint_in_pulse_warning(
            deck,
            segs,
            ground,
            remedies.linear,
        ));
    }
    out
}

/// The tilt band, in degrees from horizontal, in which a wire over ground loses
/// its coupling to its own image (FND-171).
const SLANT_CAVEAT_DEG: (f64, f64) = (15.0, 75.0);

/// A slanted wire over ground (FND-171).
///
/// Hallén's kernel couples two segments through `cos α`, the cosine of the angle
/// between them. A vertical wire's image is parallel to it and a horizontal
/// wire's antiparallel, so both see their image in full; a slanted wire's image
/// is tilted the other way, and at 45° it is perpendicular and contributes
/// nothing. The ground's effect on a sloper then comes only from the other
/// segments' images. Its real coupling to its image runs through the scalar
/// potential, which the tangential kernel does not carry. A 45° dipole 10 m over
/// perfect ground solved to the same value as in free space, to every digit.
///
/// Measured against nec2c on a dipole 10 m over `GN 1`: at 0–10° and 80–90° from
/// horizontal the error shrinks with refinement, as for any wire. At 20–60° it
/// GROWS: 5.3 % → 7.5 % at 45°, and 13.5 % at 30° three metres up. The same
/// holds for the arms of an inverted-V (FND-174). `--solver mpie` models it.
pub fn slanted_over_ground_warning(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    mpie_remedy: Option<&str>,
) -> Option<String> {
    let over = match ground {
        GroundModel::FreeSpace => return None,
        GroundModel::PerfectConductor => "perfect ground",
        GroundModel::SimpleFiniteGround { .. } => "finite ground",
    };
    // Since the transverse term reached the images (FND-171, FND-174) a slanted
    // wire is modelled — unless a straight run one segment long sends the layout
    // back to one term per path, which drops the term with the bend rows. Asked of
    // the problem the solve runs, as the bend caveat asks (FND-179).
    let contact = crate::ground_contact::pec_ground_contact(deck, segs, ground);
    let (solved, solved_ground): (&[Segment], GroundModel) = match &contact {
        Ok(Some(img)) => (&img.segs, GroundModel::FreeSpace),
        _ => (segs, ground.clone()),
    };
    crate::hallen_session::hallen_section_fallback(solved, &solved_ground)?;
    // No wire is exempt for touching the ground (FND-361). A grounded sloper's
    // image is a real wire joined to it at a bend, and the fallback this caveat is
    // gated on is the state that drops the bend rows and the corner term, so a
    // grounded sloper in the fallback loses what a clear one loses: (0,0,0) to (4,0,4) on `GN 1`
    // reads 66.306 + j167.968 with a one-segment run elsewhere in the deck against
    // nec2c's 49.831 + j114.98 (49.936 + j114.689 without it). The exemption read the
    // TAG, so one conductor was cautioned or not by how its cards were numbered.
    let (lo, hi) = SLANT_CAVEAT_DEG;
    let worst = segs
        .iter()
        .map(|sg| sg.direction[2].abs().clamp(0.0, 1.0).asin().to_degrees())
        .filter(|tilt| (lo..=hi).contains(tilt))
        .fold(None, |acc: Option<f64>, t| {
            // The tilt nearest 45°, where the image is closest to perpendicular.
            Some(acc.map_or(t, |a| {
                if (t - 45.0).abs() < (a - 45.0).abs() {
                    t
                } else {
                    a
                }
            }))
        })?;
    let remedy = if let Some(mpie_remedy) = mpie_remedy.filter(|_| mpie_compatible_deck(deck)) {
        format!(" — {mpie_remedy}, which models it")
    } else {
        String::new()
    };
    Some(format!(
        "geometry contains a wire slanted {worst:.0}° from horizontal over {over}, and a \
         straight run only one segment long; the Hallén solve then cannot couple a slanted \
         wire to its own ground image, so the feedpoint and currents drift away from nec2c \
         as the mesh is refined — measured for a wire clear of the ground 7.5 % at 45° and \
         13.5 % at 30° (FND-171), and for one grounded at its end 33 % in R and 46 % in X \
         at 45° (FND-361). Give every straight run at least two segments{remedy}"
    ))
}

/// The largest bend on any conductor path, in degrees: the angle between
/// consecutive segments' traversal directions. Information for the caveat, not
/// its gate: no angle predicts what the fallback costs (FND-251). A half circle of
/// 9° bends reads 48 % off nec2c and a zig-zag of the same 171° of turning 1.9 %;
/// the 10° gate this replaced kept the half circle silent. `None` for topologies
/// the path decomposition refuses (those have their own handling).
pub fn largest_bend_deg(segs: &[Segment]) -> Option<f64> {
    let paths = crate::geometry::build_conductor_paths(segs)?;
    let mut worst = 0.0f64;
    for p in &paths {
        for i in 1..p.segs.len() {
            let (a, b) = (segs[p.segs[i - 1]].direction, segs[p.segs[i]].direction);
            let dot = p.signs[i - 1] * p.signs[i] * (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]);
            worst = worst.max(dot.clamp(-1.0, 1.0).acos().to_degrees());
        }
    }
    Some(worst)
}

/// A bent conductor whose bend the Hallén solve cannot model (FND-162).
///
/// Hallén models a bend on every drive: each straight section carries its own
/// homogeneous term, closed at the node by current continuity and equal
/// potential, with the corner term that non-parallel sections contribute (stage
/// 1b). Against nec2c a driven 90° L is within 3 % at 41 segments per arm, and
/// the plane-wave receive currents on the same L within 4 %. The one case left is
/// a section only one segment long: its single row cannot fix two constants, so
/// the whole deck falls back to one term per path and every bend goes unmodelled
/// — measured about 26 % off in the currents on a U whose middle wire is one
/// segment, and 48 % off nec2c's feedpoint on a half circle of twenty one-segment
/// wires (9° bends, which a 10° gate on the largest bend kept silent until
/// FND-251; no angle predicts the cost, so none gates it). The decision is [`crate::hallen_session::hallen_leaves_a_bend_unmodelled`],
/// the same predicate the solver's layout uses, so the two cannot disagree.
pub fn bent_conductor_warning(
    deck: &NecDeck,
    segs: &[Segment],
    mpie_remedy: Option<&str>,
) -> Option<String> {
    // Judge the segments the solve runs on: a deck touching PEC ground is solved
    // as its doubled image problem (FND-082), where a one-segment run at the
    // ground becomes two and the bend IS modelled. Asked on the raw segments, a
    // 1-segment vertical base warned "about 26 % off" at 1.274 + j23.96 against
    // nec2c's 1.279 + j26.35 (FND-179). The same resolution as `hallen_route`.
    let contact =
        crate::ground_contact::pec_ground_contact(deck, segs, &crate::ground_model_from_deck(deck));
    let (solved, solved_ground): (&[Segment], GroundModel) = match &contact {
        Ok(Some(img)) => (&img.segs, GroundModel::FreeSpace),
        _ => (segs, crate::ground_model_from_deck(deck)),
    };
    if !crate::hallen_session::hallen_leaves_a_bend_unmodelled(solved, &solved_ground) {
        return None;
    }
    let bend = largest_bend_deg(solved)
        .map(|a| format!(" (bends up to {a:.0}°)"))
        .unwrap_or_default();
    let or_mpie = if let Some(mpie_remedy) = mpie_remedy.filter(|_| mpie_compatible_deck(deck)) {
        format!(", or {mpie_remedy}, which models the bend (PH9-CHK-007)")
    } else {
        String::new()
    };
    Some(format!(
        "geometry contains a bent conductor{bend} with a straight run only one segment \
         long; the Hallén solve then models none of its bends, so the currents and \
         feedpoint can be far off — measured up to 48 % on the feedpoint, and a small \
         resistance can change sign — give every straight run between bends at least two \
         segments{or_mpie}"
    ))
}

/// Gaps on both segments either side of a real bend (FND-278): a feed, a current
/// source, a network port or a lumped-load step on each.
///
/// Between the two kinks the current is one arc through the node, so no current
/// row at the node carries information, and Hallén's node row is A-continuity
/// instead ([`crate::hallen_session::NodeRow::Joined`]). At a vanishing bend that
/// is the straight solve exactly (a feed and a j1000 Ω load either side of a 2e-4
/// rad bend read 175.34 + j2031.3 Ω, the straight deck's figure, where FND-270's
/// row read 97.65 + j1052.2). At a real bend the tangential vector potential
/// jumps at the corner by an amount the row does not carry, and nothing checks
/// the answer: nec2c's series for a point load beside a delta gap drifts
/// logarithmically with the mesh (130.99, 165.38, 186.31, 199.18, 208.34 Ω at
/// 1, 3, 9, 27, 81×), so it has no converged reference here. The bend ratio
/// `Z(θ)/Z(0)` is mesh-robust, and against it the row's error grows with the bend
/// ([`crate::hallen_session::JOINED_GAPS_CAVEAT_RAD`]). The MPIE models the
/// corner and its bend ratio agrees with nec2c's (0.804 against 0.795–0.808 in R
/// at 1 rad).
///
/// `laplace` is the run's `--loads-config` loads: the gaps are the run's loads,
/// [`crate::loads::run_load_diagonal`], exactly the diagonal the solve is handed
/// (FND-288).
pub fn joined_gaps_at_a_bend_warning(
    deck: &NecDeck,
    segs: &[Segment],
    laplace: &[crate::loads::LaplaceLoad],
    freq_hz: f64,
    mpie_remedy: Option<&str>,
) -> Option<String> {
    let loads = crate::loads::run_load_diagonal(deck, segs, freq_hz, laplace).0;
    let bend = crate::hallen_session::joined_gaps_at_a_bend_deg(deck, segs, freq_hz, &loads)?;
    let remedy = if let Some(mpie_remedy) = mpie_remedy.filter(|_| mpie_compatible_deck(deck)) {
        format!(" — {mpie_remedy}, which models the corner")
    } else {
        String::new()
    };
    Some(format!(
        "a source, port or lumped load sits on each of the two segments either side of a \
         {bend:.1}° bend; the Hallén row joining the two sections there drops the jump of \
         the tangential vector potential at the corner, and no reference converges for a \
         point load beside a gap, so the feedpoint impedance is unverified (FND-278){remedy}"
    ))
}

/// The low-over-ground caveat for a swept range, annotated with what it applies to.
///
/// Separate from the full set because a frontend that already shows the
/// frequency-independent caveats elsewhere — the GUI's deck-caveat strip does —
/// wants only this one, and showing the same sentence twice on one screen is its
/// own defect.
///
/// The annotation is built here rather than by each caller. Two callers grew their
/// own version of it and had already diverged: one named the affected count and the
/// other did not, so the same sweep read as wholly affected in one frontend and
/// partly in the other. Both also matched the caveat by substring to find it, which
/// breaks the moment its wording changes.
pub fn swept_low_ground_caveat(
    segs: &[Segment],
    ground: &GroundModel,
    freqs_hz: &[f64],
    surface_wave_modelled: bool,
) -> Option<String> {
    let usable: Vec<f64> = freqs_hz.iter().copied().filter(|f| *f > 0.0).collect();
    let worst = usable.iter().copied().fold(f64::INFINITY, f64::min);
    if !worst.is_finite() {
        return None;
    }
    let base = low_finite_ground_warning(segs, ground, worst, surface_wave_modelled)?;
    if usable.len() <= 1 {
        return Some(base);
    }
    // The caveat quotes a height in wavelengths, which belongs to the worst case
    // alone. Without saying so, a reader takes "0.030 λ" as true of every point.
    let affected = usable
        .iter()
        .filter(|f| low_finite_ground_warning(segs, ground, **f, surface_wave_modelled).is_some())
        .count();
    Some(format!(
        "{base} (worst case, at {:.6} MHz; {affected} of {} swept frequencies are affected)",
        worst / 1e6,
        usable.len()
    ))
}

// ---------------------------------------------------------------------------
// Aggregate
// ---------------------------------------------------------------------------

/// The first hard geometry error, in the order the checks must run: the two that
/// need only the wire layout, then the one that needs the resolved ground model.
///
/// `Some(_)` means the deck is outside the supported class and the solve must not
/// run — the string is the message to show the user.
pub fn geometry_error(deck: &NecDeck, segs: &[Segment], ground: &GroundModel) -> Option<String> {
    segment_intersection_error(segs)
        .or_else(|| source_risk_geometry_error(deck, segs))
        // Before the finite-ground contact refusal: that one names GN 1 as a
        // remedy, which this one would then refuse in turn.
        .or_else(|| ground_contact_topology_error(deck, segs, ground))
        .or_else(|| buried_wire_geometry_error(segs, ground))
}

/// A wire end on the ground plane, over a ground, without `GE 1` (FND-242).
///
/// `GE I1` is what NEC-2 reads to join a wire end at z = 0 to its image (1) or
/// leave it open (0, -1; nec2c's `conect`). Left open, nec2c solves the base as an
/// open end, and its answer does not converge: a λ/4 vertical on `GN 1` (2.64 m,
/// r = 1 mm, 28.4 MHz, base-fed) reads 58.04 − j7610.7 Ω at 21 segments and
/// 56.32 − j15556 at 63. fnec solved every such deck joined, a different
/// antenna, with no word. A deck with no `GE` card counts as unjoined; nec2c
/// refuses it outright. "On the plane" is nec2c's band
/// ([`crate::geometry::on_ground_plane`]), on the deck segment's length.
pub fn ground_contact_topology_error(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
) -> Option<String> {
    if matches!(ground, GroundModel::FreeSpace) {
        return None;
    }
    let ge = deck.cards.iter().find_map(|c| match c {
        Card::Ge(ge) => Some(ge.ground_reflection_flag),
        _ => None,
    });
    if ge == Some(1) {
        return None;
    }
    // On the deck segment's length, as nec2c measures it: an unjoined end is a
    // free end, so it is split into thirds here (FND-227), and a third's own
    // length would narrow the band threefold — a base 0.1 mm up on a 0.126 m
    // segment slipped through and solved 29.24 - j5500 ohm.
    let on = |z: f64, s: &Segment| crate::geometry::on_ground_plane(z, s.whole_length());
    let s = segs.iter().find(|s| on(s.start[2], s) || on(s.end[2], s))?;
    let seg = match s.part {
        crate::geometry::SegmentPart::Flank { parent, .. } => parent,
        _ => s.tag_index,
    };
    let why = match ge {
        Some(v) => format!("GE I1={v} leaves wire ends at the ground unjoined"),
        None => "the deck has no GE card, so wire ends at the ground are left unjoined".to_string(),
    };
    Some(format!(
        "tag {} seg {} ends on the ground plane but {why}: NEC-2 then solves the base as \
         an open end and its answer does not converge (a quarter-wave vertical on GN 1 reads \
         58 - j7611 ohm at 21 segments, 56 - j15556 at 63); fnec does not model that end. \
         Set `GE 1` if the wire stands on the ground (nec2c 39.88 + j23.11 ohm, fnec 40.03 + \
         j23.47 at 21 segments), or raise it strictly above z = 0",
        s.tag, seg
    ))
}

/// A deck that nothing drives at all, if that is the case.
///
/// Without an `EX` card there is no forcing term, so the Hallén system is
/// homogeneous and its solution is the zero vector. All four frontends *solved*
/// it; they then split on what they did with the answer, and the split is the
/// reason this check is here rather than in any one of them:
///
/// - the CLI printed 51 `CURRENTS` rows of exactly `0.000000e0`, a
///   `RADIATION_PATTERN` of `-999.9900`, and a `diag` line reading
///   `abs_res=0 rel_res=0` — a flat response advertised as perfect convergence —
///   and exited 0;
/// - the GUI's currents and pattern views drew the same zeros with no caveat at
///   all;
/// - the worker and `fnec_py` refused, but only after the wasted solve and with
///   the wrong reason: "no driven feedpoint (EX voltage source) found in deck",
///   the same sentence a plane-wave receive deck gets, which has a feedpoint
///   problem and not a missing-card problem.
///
/// The GUI had nothing to check with: the only no-`EX` test in the tree was a
/// validator declared *inside* the CLI's own `main`.
///
/// This lives here, in the gate every frontend calls, for two reasons. It reaches
/// all four frontends rather than one; and it reaches all five `--solver` modes,
/// which a guard in the Hallén RHS builders would not — `pulse` and `continuity`
/// drive off `build_excitation`, so they would have gone on printing zeros while
/// the fix looked complete.
///
/// fnec deliberately diverges from nec2c here, though less starkly than a short
/// version of that sentence suggests. Given an undriven deck **with an execute
/// card** (`XQ`), nec2c exits 0 and prints a zero `CURRENTS AND LOCATION` table;
/// with an `RP` it prints zero currents and `-nan` gains rather than a floor
/// value; with neither it never executes and prints no currents at all. So the
/// zeros are an artefact of printing unconditionally rather than a workflow, and
/// fnec went further than the oracle in two ways nec2c does not — stamping a
/// convergence figure on the result, and feeding a JSON API from it.
///
/// (Measured against this host's `nec2c` 2026-09-07 on a 21-segment dipole with
/// `FR` and no `EX`: with `XQ`, exit 0 and every current row `0.0000E+00`; with
/// `RP`, exit 0 with `-nan` gains and `EFFICIENCY = -nan`; with neither, exit 0
/// and no `CURRENTS` or `RADIATION` section at all.)
pub fn undriven_deck_error(deck: &NecDeck) -> Option<String> {
    if deck.cards.iter().any(|c| matches!(c, Card::Ex(_))) {
        return None;
    }
    Some(
        "EX: this deck has no EX card, so nothing drives it and there is no solve \
         — an undriven structure carries zero current everywhere. Add a driven \
         source (`EX 0` or `EX 5`) to transmit, or an incident plane wave \
         (`EX 1`, `2` or `3`) to receive"
            .to_string(),
    )
}

/// A solve with no frequencies to run, if that is the case.
///
/// **Typed on the resolved list, not on the deck**, and that is the whole point.
/// A frequency does not have to come from an `FR` card: the CLI takes one from
/// `--sweep-config`, the GUI's sweep tab from its own range widgets, and the
/// worker from the wire. A deck-typed predicate would refuse all three — so this
/// cannot live in [`pre_solve_error`], which sees only the deck, and it is why
/// [`frequency_error`] (which validates the values of an `FR` card that exists)
/// does not cover the case where none does.
///
/// Sharing only the *sentence* would have left the predicate written out at every
/// call site, where the next one is one missing `is_empty()` away from the defect
/// this closes. Sharing the predicate means deleting this check fails every
/// frontend at once.
///
/// `remedy` is the caller's, because the honest advice differs: the CLI has a
/// second way to supply frequencies and the other frontends do not, so only the
/// CLI may mention `--sweep-config`.
///
/// The defect it closes (FND-070): `fnec deck.nec` on a deck with no `FR` exited
/// **0 with zero bytes on stdout and stderr** — a silent success — while the GUI
/// and `fnec_py`'s `solve_deck_str` refused the same deck, and `fnec_py`'s
/// `sweep_deck_str` returned `[]`.
///
/// Deliberately divergent from nec2c, which defaults an `FR`-less deck to
/// 299.8 MHz (λ = 1 m) and answers it: measured on a 10.5 m dipole it reports
/// 133.18 + j280.36 Ω, pricing the wire as 10.5 λ. That is a plausible number for
/// a deck the user did not write.
pub fn no_frequency_error(freqs_hz: &[f64], remedy: &str) -> Option<String> {
    if !freqs_hz.is_empty() {
        return None;
    }
    Some(format!(
        "FR: this deck has no frequency to solve at, so there is nothing to \
         compute — an antenna's impedance and pattern are properties at a \
         frequency, not of the geometry alone. {remedy}"
    ))
}

/// The refusal for a route that solves exactly one frequency (`fnec sweep
/// --resonance`) given a governing `FR` card that asks for more, or `None`.
///
/// The search tuned for the card's first point and printed a result with no
/// frequency in it, exit 0: a five-point card converged to the one-point card's
/// answer, and a descending card searched at its highest frequency (FND-417). A
/// multi-point card in a resonance template is ambiguous — "tune for each" is as
/// plausible a reading as "the first" — so the route refuses rather than guess,
/// as it refuses the options it does not take (FND-217, FND-218).
///
/// Counted from the governing card's own length, not the expanded list: that is
/// capped at [`crate::frequency::MAX_FR_POINTS`], and a 100 001-point card would
/// be named as 100 000. A card of equal points (`FR 0 3 0 0 14.2 0`) is refused
/// by its count too: the sentence is true of it, and the remedy is one edit.
pub fn single_frequency_error(deck: &NecDeck, route: &str) -> Option<String> {
    let fr = crate::frequency::governing_fr_sweep(deck)?;
    let n = fr.len();
    if n <= 1 {
        return None;
    }
    Some(format!(
        "FR: {route} tunes for one frequency, and the deck's FR card asks for {n}; \
         give it one point, as `FR 0 1 0 0 <MHz> 0`"
    ))
}

/// Every reason a deck must not be solved at all, geometry or otherwise.
///
/// This is the gate a frontend calls before solving; [`geometry_error`] is one
/// part of it and keeps its narrower name honest. The distinction matters because
/// the first non-geometry refusal — mixed excitation (FND-036) — would otherwise
/// have been bolted into a function called `geometry_error`, where the next reader
/// looking for "why was my deck refused" would never think to look.
///
/// Errors first and one at a time: a caller that sees `Some` must not solve, and
/// which reason it reports is deliberate — geometry before excitation, because a
/// deck whose wires cross has a problem no excitation change will fix.
pub fn pre_solve_error(deck: &NecDeck, segs: &[Segment], ground: &GroundModel) -> Option<String> {
    pre_solve_error_at(deck, segs, ground, RunFrequencies::Deck)
}

/// Where a run's frequencies come from, for [`pre_solve_error_at`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RunFrequencies<'a> {
    /// The deck's `FR` cards: the frequency and network checks read the deck.
    Deck,
    /// A list that replaces the deck's `FR` cards for this run — the CLI's
    /// `--sweep-config`, the GUI's sweep range, the worker's wire
    /// `frequency_hz`. `source` names it in the messages ("--sweep-config",
    /// "the sweep", "frequency_hz"), because each frontend's user typed the
    /// value somewhere different.
    Given { hz: &'a [f64], source: &'a str },
}

/// [`pre_solve_error`] for a run whose frequencies may not come from the deck's
/// `FR` cards. With [`RunFrequencies::Given`] the frequency and network checks
/// read the list that will be solved: checking the deck's `FR` refused a deck
/// for a negative frequency the run never solves, and priced its networks at
/// frequencies it never solves while missing the one it does (FND-210 for the
/// CLI; FND-290 for the GUI sweep and the worker, which called
/// [`pre_solve_error`] and so asked the deck).
pub fn pre_solve_error_at(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    frequencies: RunFrequencies<'_>,
) -> Option<String> {
    let frequency_check = || match frequencies {
        RunFrequencies::Deck => frequency_error(deck),
        RunFrequencies::Given { hz, source } => hz
            .iter()
            .find(|f| !crate::frequency::is_usable_frequency_mhz(**f / 1e6))
            .map(|f| {
                format!(
                    "{source}: {} MHz is not a usable frequency; frequencies must be \
                     finite and > 0",
                    f / 1e6
                )
            }),
    };
    // A network error names the frequency it failed at and where that came
    // from: a line λ/2 long is unbuildable at one frequency only, and the
    // user's deck does not contain it.
    let network_check = || match frequencies {
        RunFrequencies::Deck => network_card_error(deck, segs),
        RunFrequencies::Given { hz, source } => hz.iter().find_map(|&f| {
            crate::network::build_networks(deck, segs, f)
                .err()
                .map(|e| format!("{e} (at {} MHz, from {source})", f / 1e6))
        }),
    };
    // The ports are frequency-independent; any run frequency builds them, and
    // every one does once `network_check` has passed.
    let multiply_fed_port = || {
        let f = match frequencies {
            RunFrequencies::Deck => crate::frequency::frequencies_hz(deck).first().copied(),
            RunFrequencies::Given { hz, .. } => hz.first().copied(),
        }?;
        let (networks, _) = crate::network::build_networks(deck, segs, f).ok()?;
        network_on_multiply_fed_segment_error(deck, segs, &networks.ports())
    };
    geometry_error(deck, segs, ground)
        .or_else(|| undriven_deck_error(deck))
        .or_else(|| mixed_excitation_error(deck))
        .or_else(|| multiple_current_sources_error(deck))
        .or_else(|| grid_budget_error(deck))
        .or_else(frequency_check)
        .or_else(network_check)
        .or_else(multiply_fed_port)
        .or_else(|| load_card_error(deck, segs))
        .or_else(|| plane_wave_over_ground_error(deck, segs, ground))
}

/// Refuse an incident plane wave over ground where fnec cannot answer it
/// (FND-170): over finite ground, from below the ground plane, or on wires
/// touching it. Over perfect ground the receive forcing now carries the
/// ground-reflected wave and solves.
///
/// The rule itself is [`crate::hallen_session::plane_wave_ground_problem`], the
/// copy the receive seam enforces per solve and per sweep row; this is the
/// pre-solve message every frontend shows.
pub fn plane_wave_over_ground_error(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
) -> Option<String> {
    crate::hallen_session::plane_wave_ground_problem(deck, segs, ground)
}

/// Refuse a deck with an `LD` card fnec cannot apply (FND-161): an unsupported
/// type, a type-5 load with σ ≤ 0, or a card naming no segment. These were
/// skipped with a warning, which solved the antenna without the load.
pub fn load_card_error(deck: &NecDeck, segs: &[Segment]) -> Option<String> {
    deck.cards.iter().find_map(|c| match c {
        nec_model::card::Card::Ld(ld) => crate::loads::ld_card_problem(ld, segs),
        _ => None,
    })
}

/// Refuse a deck whose `TL` or `NT` card cannot be built at one of its
/// frequencies (FND-123).
///
/// These used to be warn-and-skip, and skipping solves a different antenna from
/// the one the deck describes while reporting the answer as this one's. nec2c
/// refuses the malformed cards too. Checked at every swept frequency, because a
/// line an exact number of half-wavelengths long has no admittance matrix at that
/// frequency only.
pub fn network_card_error(deck: &NecDeck, segs: &[Segment]) -> Option<String> {
    crate::frequency::frequencies_hz(deck)
        .into_iter()
        .find_map(|f| crate::network::build_networks(deck, segs, f).err())
}

/// An `EX` voltage, as a warning quotes it: `1 V`, `0.5 V`, `(1 + j0.5) V`.
fn volts_text(v: Complex64) -> String {
    if v.im == 0.0 {
        format!("{} V", v.re)
    } else {
        let sign = if v.im < 0.0 { '-' } else { '+' };
        format!("({} {sign} j{}) V", v.re, v.im.abs())
    }
}

/// An `EX` card's address as written: `EX 0 1 11`, or `EX 0 0 11` for a tag-0
/// spelling (FND-282).
fn ex_card_text(ex: &ExCard) -> String {
    format!("EX {} {} {}", ex.excitation_type, ex.tag, ex.segment)
}

/// FND-305: one warning per `EX 0` card NEC-2 overrides — an earlier type-0 card
/// on a segment a later type-0 card also names. nec2c assigns each type-0 card's
/// field to its segment (`matrix.c:748`), so only the last drives it; fnec
/// summed them, and solved the measured deck at 1.5 V where nec2c's is 0.5 V.
/// fnec now drives the segment as NEC-2 does, and this says so, because a deck
/// author who wrote two cards may have meant either.
///
/// Derived from [`crate::excitation::driven_segments`]' own `overridden` list —
/// the list the drive is built from — never from a second count of cards, so the
/// warning and the drive cannot disagree. The card is quoted as written, the
/// segment as resolved. A deck whose cards do not resolve earns none: the solve
/// refuses it by name.
pub fn overridden_source_warnings(deck: &NecDeck, segs: &[Segment]) -> Vec<String> {
    let Ok(driven) = crate::excitation::driven_segments(deck, segs) else {
        return Vec::new();
    };
    driven
        .overridden()
        .map(|(d, lost, won)| {
            let seg = &segs[d.idx];
            let type0 = d.overridden.len() + 1;
            let card_v = |ex: &ExCard| Complex64::new(ex.voltage_real, ex.voltage_imag);
            let sum: Complex64 = d
                .overridden
                .iter()
                .map(|(c, _)| card_v(c))
                .sum::<Complex64>()
                + card_v(won);
            format!(
                "EX: tag {} segment {} carries {type0} voltage-source cards of type 0 \
                 (`{}` {}, then `{}` {}). NEC-2 applies only the last, so the {} card \
                 drives nothing and has no FEEDPOINTS row; the segment is solved at {}. \
                 Delete the earlier card, or put the sum on one card if a {} type-0 drive \
                 was meant (FND-305)",
                seg.tag,
                seg.tag_index,
                ex_card_text(lost),
                volts_text(card_v(lost)),
                ex_card_text(won),
                volts_text(card_v(won)),
                volts_text(card_v(lost)),
                volts_text(d.volts),
                volts_text(sum),
            )
        })
        .collect()
}

/// FND-305, decision U3: refuse a `TL`/`NT` port on a segment more than one `EX`
/// card drives. nec2c has no consistent answer there: it prices the network from
/// the FIRST card on the port segment (`network.c:303-318`) and drives the
/// structure with the LAST (`matrix.c:748`), so its currents match neither
/// card's deck (measured: 9.33e-3 + j9.41e-3 A against 6.69e-3 + j4.57e-3 and
/// 1.34e-2 + j9.13e-3, with 2.3 mW of NETWORK LOSS on a lossless line). With no
/// reference to gate against, the deck is refused rather than solved.
///
/// `ports` are the network's port segments, as `network::Networks::ports` yields
/// them — the one answer to "which segment is a port". The drive is the owner's
/// ([`crate::excitation::driven_segments`]).
pub fn network_on_multiply_fed_segment_error(
    deck: &NecDeck,
    segs: &[Segment],
    ports: &[usize],
) -> Option<String> {
    let driven = crate::excitation::driven_segments(deck, segs).ok()?;
    driven.iter().find_map(|d| {
        let cards = d.cards.len() + d.overridden.len();
        (cards > 1 && ports.contains(&d.idx)).then(|| {
            format!(
                "TL/NT: a port on tag {} segment {}, which carries {cards} voltage-source \
                 cards. NEC-2 prices the network from the first card's voltage and drives \
                 the structure with the last, so nec2c's answer for this deck mixes two \
                 drives and fnec has no reference for it (FND-305). Put one EX card on the \
                 segment",
                segs[d.idx].tag, segs[d.idx].tag_index
            )
        })
    })
}

/// Every frontend-independent diagnostic for a solve, errors first.
///
/// A single `Error` (if any) is whatever [`pre_solve_error`] refused — geometry,
/// excitation or frequency — plus anything the *chosen* solver cannot represent;
/// a caller that sees one must not solve. (This said "the hard geometry rejection
/// from `geometry_error`" long after it stopped being only that, which matters
/// because `fnec_py` reaches every one of those refusals through here rather than
/// through `pre_solve_error` directly.) The rest are warnings the caller should
/// surface but may otherwise ignore.
///
/// Solver-specific caveats (experimental basis modes, execution-mode fallback, a
/// declined Sommerfeld request) are *not* here — they depend on options only the
/// CLI exposes, and it emits them itself.
///
/// [`negative_resistance_warning`] is not here either, for a different and stricter
/// reason: it needs a solved impedance, and this function is contracted to be
/// **solve-free**. The GUI calls it on every keystroke with no matrix in hand
/// (#369), so a check that required one would either break that path or report on
/// a result that does not exist yet. Callers run it after the solve instead.
pub fn diagnose(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    freq_hz: f64,
    ctx: SolverContext<'_>,
) -> Vec<ValidationDiagnostic> {
    diagnose_run(deck, segs, ground, RunFrequencies::Deck, freq_hz, ctx)
}

/// [`diagnose`] for a run whose frequencies may not come from the deck's `FR`
/// cards: the GUI's sweep, whose range the user types into the tab (FND-344).
///
/// The refusal and the caveats are asked of the SAME frequencies. [`diagnose`]
/// reads the deck's `FR`, so a sweep of a deck whose own `FR` is unusable was
/// accepted by `SweepJob::prepare` (which asks [`pre_solve_error_at`] with the
/// range) while the strip above the tab — which asked `diagnose` — was refused
/// whole, and the sweep's three numbers carried none of the deck's caveats. The
/// reverse held too: a `TL` an exact half-wave long at the deck's `FR` only
/// refused the strip for a sweep that runs.
///
/// With [`RunFrequencies::Given`] the refusal is [`pre_solve_error_at`] with the
/// list — the call `SweepJob::prepare` makes — and, on the MPIE, the solver's own
/// refusals at the lowest frequency, as `prepare` asks them (FND-276). The Hallén
/// caveats come from [`hallen_geometry_caveats_swept`]: the frequency-independent
/// ones as ever, and the joined-gap and low-ground ones at the lowest usable
/// swept frequency, the worst case for both. With [`RunFrequencies::Deck`] it IS
/// [`diagnose`], at the deck's governing `FR` (`0.0` for a deck with none, which
/// the producers guard).
///
/// So for Hallén "refused" and "has an `Error`" are the same question asked of the
/// same list; a refused run's caveats are never rendered (there are no numbers to
/// qualify). The reverse does not hold, and is not claimed: a clean deck has no
/// diagnostics and is not refused.
pub fn diagnose_at(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    frequencies: RunFrequencies<'_>,
    ctx: SolverContext<'_>,
) -> Vec<ValidationDiagnostic> {
    let deck_freq_hz = crate::frequency::frequencies_hz(deck)
        .first()
        .copied()
        .unwrap_or(0.0);
    diagnose_run(deck, segs, ground, frequencies, deck_freq_hz, ctx)
}

fn diagnose_run(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    frequencies: RunFrequencies<'_>,
    deck_freq_hz: f64,
    ctx: SolverContext<'_>,
) -> Vec<ValidationDiagnostic> {
    let mut out = Vec::new();
    if let Some(e) = pre_solve_error_at(deck, segs, ground, frequencies) {
        out.push(ValidationDiagnostic::error(e));
    }
    // What the *chosen* solver cannot represent is an error, not a caveat: the
    // MPIE has nowhere to stamp a load, so offering to solve anyway would answer
    // with the card silently ignored.
    if ctx.kind == SolverKind::Mpie {
        if let Some(u) = crate::mpie_session::mpie_unsupported(deck) {
            out.push(ValidationDiagnostic::error(u.to_string()));
        }
        // A sweep is refused by the MPIE's own plan too, at its lowest frequency
        // (an end-fed feed, a `TL`: FND-228, FND-276), which `mpie_unsupported`
        // does not know. Only when nothing has refused it yet.
        if let RunFrequencies::Given { hz, .. } = frequencies {
            if !has_error(&out) {
                if let Some(e) = crate::frequency::lowest_usable_hz(hz)
                    .and_then(|f| crate::mpie_session::mpie_refusal(deck, segs, ground, f))
                {
                    out.push(ValidationDiagnostic::error(e.to_string()));
                }
            }
        }
    }
    // Solver-independent too: an `EX` type nothing recognises is a fact about the
    // deck, and both solvers refuse it.
    for w in unrecognised_excitation_warnings(deck) {
        out.push(ValidationDiagnostic::warning(w));
    }
    for w in solver_neutral_warnings(deck, segs, frequencies) {
        out.push(ValidationDiagnostic::warning(w));
    }

    match ctx.kind {
        // The Hallén basis cannot model a loop closure, a Kirchhoff split at a
        // T/Y junction, or the surface wave near lossy ground.
        SolverKind::Hallen => {
            // Through the producer the CLI calls, not a list of its own: this arm
            // named the topology and junction caveats itself, so the bent-
            // conductor caveat added to the producer (FND-162) reached the CLI and
            // not the GUI or the bindings. No Laplace loads: no frontend that
            // diagnoses through here takes `--loads-config` (FND-288).
            // The lowest frequency is the worst for what the ground's caveats ask, the
            // highest for the mesh they name.
            let (ground_hz, highest_hz) = match frequencies {
                RunFrequencies::Deck => (deck_freq_hz, deck_freq_hz),
                RunFrequencies::Given { hz, .. } => (
                    crate::frequency::lowest_usable_hz(hz).unwrap_or(deck_freq_hz),
                    crate::frequency::highest_usable_hz(hz).unwrap_or(deck_freq_hz),
                ),
            };
            let solved =
                GroundSolved::plan(ctx.ground_solver, ctx.hallen_basis, segs, ground, ground_hz);
            // A decline's own caveat says more than the low-ground one, which goes with it.
            let low_ground_said = matches!(
                solved,
                GroundSolved::SurfaceWave(_) | GroundSolved::Declined(_)
            );
            let mpie = mpie_compatible_deck(deck).then_some(ctx.mpie_remedy);
            for w in solved.caveats(segs, highest_hz, mpie) {
                out.push(ValidationDiagnostic::warning(w));
            }
            let caveats = match frequencies {
                RunFrequencies::Deck => hallen_geometry_caveats(
                    deck,
                    segs,
                    &[],
                    ground,
                    deck_freq_hz,
                    low_ground_said,
                    ctx.remedies(),
                    ctx.hallen_basis,
                ),
                RunFrequencies::Given { hz, .. } => hallen_geometry_caveats_swept(
                    deck,
                    segs,
                    &[],
                    ground,
                    hz,
                    low_ground_said,
                    ctx.remedies(),
                    ctx.hallen_basis,
                ),
            };
            for w in caveats {
                out.push(ValidationDiagnostic::warning(w));
            }
        }
        // The MPIE solves all of them correctly, so repeating those caveats there
        // would be false — and the topology one would recommend the solver
        // already running. It models each segment's own radius (PH10-CHK-003).
        SolverKind::Mpie => {}
    }
    out
}

/// Whether `diags` contains a diagnostic that must stop the solve.
pub fn has_error(diags: &[ValidationDiagnostic]) -> bool {
    diags.iter().any(|d| d.level == DiagnosticLevel::Error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nec_parser::parse;

    /// Parse a deck and build its geometry — the exact pair every frontend holds.
    fn deck_and_segs(src: &str) -> (NecDeck, Vec<Segment>) {
        let parsed = parse(src).expect("deck parses");
        let segs = crate::build_geometry(&parsed.deck).expect("geometry builds");
        (parsed.deck, segs)
    }

    /// The diagnosis a frontend shows follows the ground its run asks for: the low-ground
    /// caveat over the reflection coefficient, none over a solve with the surface wave, and
    /// the decline in its place where the mesh cannot take it.
    #[test]
    fn the_ground_caveats_follow_the_ground_the_run_asks_for() {
        let say = |segments: u32, height: f64, asked: GroundSolver, hz: Option<&[f64]>| {
            let (deck, segs) = deck_and_segs(&format!(
                "GW 1 {segments} -2.5 0 {height} 2.5 0 {height} 0.001\nGE 0\n\
                 GN 2 0 0 0 13 0.005\nEX 0 1 1 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
            ));
            let ctx = SolverContext {
                ground_solver: asked,
                ..SolverContext::cli_hallen(crate::HallenBasis::Linear)
            };
            let ground = crate::ground_model_from_deck(&deck);
            let run = hz.map_or(RunFrequencies::Deck, |hz| RunFrequencies::Given {
                hz,
                source: "the sweep",
            });
            let all: Vec<String> = diagnose_at(&deck, &segs, &ground, run, ctx)
                .into_iter()
                .map(|d| d.message)
                .collect();
            let has = |t: &str| all.iter().any(|m| m.contains(t));
            (has("only approximate"), has("without its surface wave"))
        };
        let sweep = [29.0e6, 31.0e6];
        for hz in [None, Some(&sweep[..])] {
            assert_eq!(say(21, 0.5, GroundSolver::Rcm, hz), (true, false));
            assert_eq!(say(21, 0.5, GroundSolver::Sommerfeld, hz), (false, false));
            assert_eq!(say(5, 0.1, GroundSolver::Rcm, hz), (true, false));
            assert_eq!(say(5, 0.1, GroundSolver::Sommerfeld, hz), (false, true));
        }
    }

    const CLEAN_DIPOLE: &str =
        "GW 1 21 -5.278 0 0 5.278 0 0 0.001\nGE\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";

    #[test]
    fn a_clean_free_space_dipole_produces_no_diagnostics() {
        let (deck, segs) = deck_and_segs(CLEAN_DIPOLE);
        let diags = diagnose(
            &deck,
            &segs,
            &GroundModel::FreeSpace,
            14.2e6,
            SolverContext::cli_hallen(crate::HallenBasis::Pulse),
        );
        assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
        assert!(!has_error(&diags));
    }

    // --- the FR caveats: one list, gated on the run's frequencies (FND-390) ------

    const TWO_FR: &str = "GW 1 21 -5.278 0 0 5.278 0 0 0.001\nGE\nEX 0 1 11 0 1.0 0.0\n\
                          FR 0 1 0 0 28.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";

    fn superseded_lines(ws: &[String]) -> usize {
        ws.iter().filter(|w| w.contains("is superseded by")).count()
    }

    /// `solver_neutral_warnings` carries the deck's `FR` caveats for a run of the
    /// deck's own `FR`, the truncation sentence among them (no solve, so a
    /// 100 001-point card is cheap here), and none for a list that replaces them.
    #[test]
    fn the_neutral_list_carries_the_fr_caveats_for_a_run_of_the_decks_fr_only() {
        let given = [14.0e6];
        let replaced = RunFrequencies::Given {
            hz: &given,
            source: "--sweep-config",
        };
        let (deck, segs) = deck_and_segs(TWO_FR);
        let ws = solver_neutral_warnings(&deck, &segs, RunFrequencies::Deck);
        assert_eq!(superseded_lines(&ws), 1, "{ws:?}");
        let ws = solver_neutral_warnings(&deck, &segs, replaced);
        assert_eq!(superseded_lines(&ws), 0, "{ws:?}");

        let (deck, segs) = deck_and_segs(
            "GW 1 5 -5.278 0 0 5.278 0 0 0.001\nGE\nEX 0 1 3 0 1.0 0.0\n\
             FR 0 100001 0 0 28.0 0.00001\nEN\n",
        );
        let truncated = |ws: &[String]| ws.iter().filter(|w| w.contains("only the first")).count();
        let ws = solver_neutral_warnings(&deck, &segs, RunFrequencies::Deck);
        assert_eq!(truncated(&ws), 1, "{ws:?}");
        let ws = solver_neutral_warnings(&deck, &segs, replaced);
        assert_eq!(truncated(&ws), 0, "{ws:?}");

        // Control: one FR card, nothing.
        let (deck, segs) = deck_and_segs(CLEAN_DIPOLE);
        assert!(solver_neutral_warnings(&deck, &segs, RunFrequencies::Deck).is_empty());
    }

    /// The GUI's sweep (`diagnose_at` with the tab's range) replaces every `FR`
    /// card, so it must not say which card governs (FND-418, FND-210's rule for
    /// the GUI); `diagnose`, a run of the deck's `FR`, says it exactly once.
    #[test]
    fn a_gui_sweep_does_not_name_the_superseded_fr_card_and_diagnose_names_it_once() {
        let (deck, segs) = deck_and_segs(TWO_FR);
        let ctx = || SolverContext::cli_hallen(crate::HallenBasis::Pulse);
        let count = |ds: &[ValidationDiagnostic]| {
            ds.iter()
                .filter(|d| d.message.contains("is superseded by"))
                .count()
        };
        let solve = diagnose(&deck, &segs, &GroundModel::FreeSpace, 14.2e6, ctx());
        assert_eq!(count(&solve), 1, "{solve:?}");
        let hz = [10e6, 11e6];
        let sweep = diagnose_at(
            &deck,
            &segs,
            &GroundModel::FreeSpace,
            RunFrequencies::Given {
                hz: &hz,
                source: "the sweep",
            },
            ctx(),
        );
        assert!(!has_error(&sweep), "{sweep:?}");
        assert_eq!(count(&sweep), 0, "FND-418: {sweep:?}");
    }

    // --- diagnose_at: the run's frequencies, not the deck's (FND-344) -----------

    const END_FED_BAD_FR: &str =
        "GW 1 11 0 0 0 0 0 5 .001\nGE 0\nEX 0 1 1 0 1 0\nFR 0 1 0 0 -14.2 0\nEN\n";

    /// The deck's own `FR` refuses the Deck form and not the run that replaces it,
    /// and that run carries the deck's caveats.
    #[test]
    fn diagnose_at_asks_the_runs_frequencies_not_the_decks_fr() {
        let (deck, segs) = deck_and_segs(END_FED_BAD_FR);
        let ctx = || SolverContext::cli_hallen(crate::HallenBasis::Pulse);
        let deck_form = diagnose(&deck, &segs, &GroundModel::FreeSpace, 0.0, ctx());
        assert!(
            has_error(&deck_form),
            "the Deck form is refused: {deck_form:?}"
        );
        let hz = [10e6, 11e6, 12e6];
        let run = diagnose_at(
            &deck,
            &segs,
            &GroundModel::FreeSpace,
            RunFrequencies::Given {
                hz: &hz,
                source: "the sweep",
            },
            ctx(),
        );
        assert!(!has_error(&run), "{run:?}");
        assert!(
            run.iter().any(|d| d.message.contains("at a free wire end")),
            "{run:?}"
        );
        // And the Given form refuses what the list refuses: a frequency that is not
        // usable, by the same call the sweep's refusal makes.
        let bad = [10e6, -1.0];
        let refused = diagnose_at(
            &deck,
            &segs,
            &GroundModel::FreeSpace,
            RunFrequencies::Given {
                hz: &bad,
                source: "the sweep",
            },
            ctx(),
        );
        assert!(has_error(&refused), "{refused:?}");
    }

    /// The low-ground caveat is judged at the lowest swept frequency: a deck high
    /// at its own `FR` is low at the bottom of the sweep.
    #[test]
    fn diagnose_at_judges_the_frequency_dependent_caveats_at_the_lowest_swept_frequency() {
        let (deck, segs) = deck_and_segs(
            "GW 1 21 -5.282 0 0.634 5.282 0 0.634 0.001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 60.0 0\nEN\n",
        );
        let ground = crate::ground_model_from_deck(&deck);
        let low = |d: &[ValidationDiagnostic]| {
            d.iter().any(|d| d.message.contains("above finite ground"))
        };
        let at_deck = diagnose(
            &deck,
            &segs,
            &ground,
            60e6,
            SolverContext::cli_hallen(crate::HallenBasis::Pulse),
        );
        assert!(!low(&at_deck), "fixture is high at its FR: {at_deck:?}");
        let hz = [14.2e6, 40e6, 60e6];
        let run = |hz: &[f64]| {
            diagnose_at(
                &deck,
                &segs,
                &ground,
                RunFrequencies::Given {
                    hz,
                    source: "the sweep",
                },
                SolverContext::cli_hallen(crate::HallenBasis::Pulse),
            )
        };
        assert!(low(&run(&hz)), "{:?}", run(&hz));
        // The mirror: a range that stays high earns none.
        assert!(!low(&run(&[60e6, 80e6])));
    }

    #[test]
    fn wires_crossing_mid_span_are_a_hard_error() {
        // Two wires crossing at the origin, neither meeting the other at an endpoint.
        let (deck, segs) = deck_and_segs(
            "GW 1 11 -5 0 0 5 0 0 0.001\nGW 2 11 0 -5 0 0 5 0 0.001\nGE\nEX 0 1 6 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let err = segment_intersection_error(&segs).expect("crossing wires must be rejected");
        assert!(err.contains("intersecting-wire"), "{err}");
        let diags = diagnose(
            &deck,
            &segs,
            &GroundModel::FreeSpace,
            14.2e6,
            SolverContext::cli_hallen(crate::HallenBasis::Pulse),
        );
        assert!(has_error(&diags), "diagnose must surface it as an Error");
    }

    #[test]
    fn wires_crossing_mid_span_are_a_hard_error_on_one_tag_too() {
        // FND-343: the one-tag twin of the test above. The pair loop skipped equal
        // tags, so a second `GW 1` crossing the first was solved and silent.
        for (a, b) in [(1, 1), (0, 0), (1, 2)] {
            let (deck, segs) = deck_and_segs(&format!(
                "GW {a} 11 -5 0 0 5 0 0 0.001\nGW {b} 11 0 -5 0 0 5 0 0.001\nGE\nEX 0 {a} 6 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n"
            ));
            let err = segment_intersection_error(&segs)
                .unwrap_or_else(|| panic!("tags {a},{b}: crossing wires must be rejected"));
            assert!(err.contains("intersecting-wire"), "{err}");
            let diags = diagnose(
                &deck,
                &segs,
                &GroundModel::FreeSpace,
                14.2e6,
                SolverContext::cli_hallen(crate::HallenBasis::Pulse),
            );
            assert!(has_error(&diags), "tags {a},{b}: diagnose must surface it");
        }
    }

    #[test]
    fn an_endpoint_junction_on_one_tag_is_not_an_intersection() {
        // The one-tag twin of the negative control below: a bend, a split, a T
        // joined at a mid-wire end, and a straight run cut into two cards.
        for src in [
            "GW 1 11 -5 0 0 0 0 0 0.001\nGW 1 11 0 0 0 0 5 0 0.001\nGE\nEX 0 1 6 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
            "GW 1 11 -5 0 0 0 0 0 0.001\nGW 1 11 0 0 0 5 0 0 0.001\nGE\nEX 0 1 6 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
            "GW 1 12 -5 0 0 5 0 0 0.001\nGW 1 5 0 0 0 0 5 0 0.001\nGE\nEX 0 1 6 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        ] {
            let (_deck, segs) = deck_and_segs(src);
            // The T's stem ends on a segment boundary of the bar only when the bar's
            // segment count puts one at the origin: 12 segments over 10 m does.
            assert_eq!(segment_intersection_error(&segs), None, "{src}");
        }
    }

    #[test]
    fn a_long_straight_wire_has_no_intersection_with_itself() {
        // Collinear pairs inside one wire take the parallel branch, whose closest
        // point is an end, never an interior one: deleting the same-tag skip must
        // not make a straight wire cross itself.
        let (_deck, segs) = deck_and_segs(
            "GW 1 201 -5 0 0 5 0 0 0.001\nGE\nEX 0 1 101 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        assert_eq!(segment_intersection_error(&segs), None);
    }

    #[test]
    fn an_endpoint_junction_is_not_an_intersection() {
        // Negative control for the check above: sharing an endpoint is legal.
        let (_deck, segs) = deck_and_segs(
            "GW 1 11 -5 0 0 0 0 0 0.001\nGW 2 11 0 0 0 0 5 0 0.001\nGE\nEX 0 1 6 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        assert_eq!(segment_intersection_error(&segs), None);
    }

    #[test]
    fn a_source_on_a_degenerate_segment_is_a_hard_error() {
        // 201 segments over 5.278 m with a 2 cm radius: L/r = 1.31, under the 2.0 floor.
        let (deck, segs) = deck_and_segs(
            "GW 1 201 -2.639 0 0 2.639 0 0 0.02\nGE\nEX 0 1 101 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let err = source_risk_geometry_error(&deck, &segs).expect("tiny source segment");
        assert!(err.contains("source-risk"), "{err}");
        // The same wire without the EX card on it is fine — the check is about the source.
        let (bare, bare_segs) =
            deck_and_segs("GW 1 201 -2.639 0 0 2.639 0 0 0.02\nGE\nFR 0 1 0 0 14.2 0.0\nEN\n");
        assert_eq!(source_risk_geometry_error(&bare, &bare_segs), None);
    }

    #[test]
    fn a_plane_wave_does_not_trigger_a_source_risk_rejection() {
        // FND-035. A plane wave's tag/segment fields carry NTHETA and NPHI, not a
        // driven segment — so when they happened to collide with a short fat
        // segment's `(tag, index)`, a receive deck with **no driven source at all**
        // was hard-rejected on every frontend, told "EX on tiny segment" about a
        // source that is not there.
        //
        // Wire 1 is 3 segments over 0.02 m at radius 0.01 (L/r = 0.667, well under
        // the 2.0 floor) and the plane wave names tag 1 segment 2.
        let (deck, segs) = deck_and_segs(
            "GW 1 3 0 0 0 0 0 0.02 0.01\nGW 2 21 1 0 -5.282 1 0 5.282 0.001\nGE 0\nEX 1 1 2 0 0.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        assert_eq!(
            source_risk_geometry_error(&deck, &segs),
            None,
            "a receive deck has no source to be at risk"
        );
        // Positive control on the same geometry: put a real source there and the
        // rejection must come back, or this test proves only that the check is off.
        let (driven, driven_segs) = deck_and_segs(
            "GW 1 3 0 0 0 0 0 0.02 0.01\nGW 2 21 1 0 -5.282 1 0 5.282 0.001\nGE 0\nEX 0 1 2 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        assert!(
            source_risk_geometry_error(&driven, &driven_segs).is_some(),
            "a driven source on that same segment must still be refused"
        );
    }

    #[test]
    fn an_unrecognised_excitation_is_not_treated_as_a_junction_feedpoint() {
        // The plane-wave-only skip let an unknown `EX` type count as a feedpoint,
        // so a deck could be warned about a junction feed it does not have.
        //
        // A degree-3 T, because a degree-2 bend is merged into one conductor path
        // and deliberately no longer warns (PH9-CHK-002) — a bend fixture here
        // would pass for the wrong reason.
        let (deck, segs) = deck_and_segs(
            "GW 1 13 0 0 0 5.282 0 0 0.001\nGW 2 13 0 0 0 -5.282 0 0 0.001\nGW 3 13 0 0 0 0 0 5.282 0.001\nGE 0\nEX 9 1 1 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        assert!(
            feedpoint_at_junction_warnings(&deck, &segs).is_empty(),
            "an unrecognised EX type is not a feedpoint"
        );
        // Positive control: a real feed on a junction must still warn, or this
        // proves only that the check stopped firing. The stem is one segment long,
        // between the node and a bend, because a T the section graph takes models a
        // junction feed and rightly stays silent (FND-162); a one-segment stem with
        // a free end is refined into thirds (FND-227). `build_geometry` splits that
        // stem (FND-504), so no frontend reaches the check with it; the control
        // takes the deck's own segments to keep the check's logic under test.
        let driven_text = "GW 1 13 0 0 0 5.282 0 0 0.001\nGW 2 13 0 0 0 -5.282 0 0 0.001\nGW 3 1 0 0 0 0 0 0.5 0.001\nGW 4 5 0 0 0.5 0.5 0 0.5 0.001\nGE 0\nEX 0 1 1 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
        let driven = parse(driven_text).expect("deck parses").deck;
        let split = crate::build_geometry(&driven).expect("the stem is split");
        assert!(feedpoint_at_junction_warnings(&driven, &split).is_empty());
        let driven_segs = crate::build_deck_geometry(&driven).expect("its own segments build");
        assert!(crate::hallen_session::graph_route(&driven, &driven_segs).is_none());
        assert!(
            !feedpoint_at_junction_warnings(&driven, &driven_segs).is_empty(),
            "a real feed on the junction must still warn"
        );
    }

    #[test]
    fn a_wire_touching_an_active_ground_is_a_hard_error_but_only_over_active_ground() {
        let (_deck, segs) = deck_and_segs(
            "GW 1 21 0 0 0 0 0 10 0.001\nGE 1\nGN 1\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        // FND-082: over PEC a wire standing on the ground is solved by images.
        assert_eq!(
            buried_wire_geometry_error(&segs, &GroundModel::PerfectConductor),
            None,
            "a ground-mounted wire over PEC is supported now"
        );
        // ...but one lying IN the ground plane is not (its image coincides).
        let (_d, flat) = deck_and_segs(
            "GW 1 21 -5 0 0 5 0 0 0.001\nGE 1\nGN 1\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let pec = buried_wire_geometry_error(&flat, &GroundModel::PerfectConductor)
            .expect("a wire in the ground plane must be rejected");
        assert!(pec.contains("lies in the ground plane"), "{pec}");
        assert!(buried_wire_geometry_error(
            &segs,
            &GroundModel::SimpleFiniteGround {
                eps_r: 13.0,
                sigma: 0.005
            }
        )
        .is_some());
        // Free space has no interface to be buried in.
        assert_eq!(
            buried_wire_geometry_error(&segs, &GroundModel::FreeSpace),
            None
        );
    }

    // -----------------------------------------------------------------------
    // negative_resistance_warning
    // -----------------------------------------------------------------------

    const STRAIGHT: &str =
        "GW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    // An inverted-V fed away from the apex: two wires meeting at a bend, which is
    // a genuine junction. Solves to Re Z = -5.973 Ω on the Hallén path.
    const BENT: &str = "GW 1 21 -5.0 0 0.0 0.0 0 3.0 0.001\nGW 2 21 0.0 0 3.0 5.0 0 0.0 0.001\nGE 0\nEX 0 1 5 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";

    #[test]
    fn a_swept_low_ground_caveat_names_the_frequency_and_the_affected_count() {
        // Antenna 0.634 m up over GN 2: 0.030 lambda at 14.2 MHz, 0.127 lambda at
        // 60 MHz. A sweep across that straddles the 0.1 lambda threshold, so the
        // quoted height is true of some points and not others — and saying which
        // is the whole job of this annotation.
        let (_deck, segs) = deck_and_segs(
            "GW 1 21 -5.282 0 0.634 5.282 0 0.634 0.001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let gn2 = GroundModel::SimpleFiniteGround {
            eps_r: 13.0,
            sigma: 0.005,
        };
        let freqs = [14.2e6, 30.0e6, 60.0e6];
        let w = swept_low_ground_caveat(&segs, &gn2, &freqs, false).expect("caveat");
        assert!(w.contains("worst case, at 14.2"), "{w}");
        assert!(w.contains("2 of 3 swept frequencies"), "{w}");

        // A single-frequency "sweep" earns the bare caveat: there is no other point
        // for the reader to mistake it for.
        let single = swept_low_ground_caveat(&segs, &gn2, &[14.2e6], false).expect("caveat");
        assert!(!single.contains("worst case"), "{single}");

        // Descending order must not change the answer.
        let descending = [60.0e6, 30.0e6, 14.2e6];
        assert_eq!(
            swept_low_ground_caveat(&segs, &gn2, &descending, false),
            Some(w)
        );

        // Entirely above the threshold: silence.
        assert_eq!(
            swept_low_ground_caveat(&segs, &gn2, &[60.0e6, 80.0e6], false),
            None
        );
    }

    #[test]
    fn an_oversized_grid_card_is_refused_by_name() {
        // Measured before the gate, each aborting the process under `ulimit -v`:
        // `RP 0 65535 65535` asked the allocator for 68 717 379 600 bytes in ONE
        // call (`Vec::with_capacity(n_theta * n_phi)`), and `NE 0 500 500 500`
        // for 3.2 GB (FND-093, FND-094).
        for (src, want) in [
            (
                "GW 1 21 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\nRP 0 65535 65535 1000 0 0 1 1\nFR 0 1 0 0 14.2 0\nEN\n",
                "RP",
            ),
            (
                "GW 1 21 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\nNE 0 500 500 500 0 0 0 1 1 1\nFR 0 1 0 0 14.2 0\nEN\n",
                "NE",
            ),
        ] {
            let (deck, _segs) = deck_and_segs(src);
            let msg = grid_budget_error(&deck).unwrap_or_else(|| panic!("{want} must be refused"));
            assert!(msg.starts_with(want), "{msg}");
            assert!(msg.contains("the limit is"), "{msg}");
        }
    }

    /// The product must be computed in u64, and this is the case that proves it:
    /// `65536 * 65536` is 4 294 967 296, but in u32 — the type the cards arrive
    /// in — it is **0**, so a u32 check would wave the largest possible request
    /// through as the smallest.
    #[test]
    fn the_grid_product_does_not_wrap_at_u32() {
        let (deck, _segs) = deck_and_segs(
            "GW 1 21 0 0 -5 0 0 5 0.001\nGE 0\nEX 1 65536 65536 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n",
        );
        let msg = grid_budget_error(&deck).expect("2^32 incidence angles must be refused");
        assert!(
            msg.contains("4294967296"),
            "the product must not wrap: {msg}"
        );
    }

    /// A plane-wave sweep is capped two orders tighter than a grid, because each
    /// incidence angle costs a whole solve rather than a sum over segments.
    #[test]
    fn a_plane_wave_sweep_has_a_tighter_cap_than_a_grid() {
        // The relationship, stated where a future edit to either constant will
        // trip over it. `const _` rather than `assert!`, because a runtime
        // assertion on two constants is a compile-time truth wearing a test's
        // clothes and clippy is right to reject it.
        const _: () = assert!(MAX_INCIDENCE_ANGLES < MAX_GRID_POINTS / 10);
        let (deck, _segs) = deck_and_segs(
            "GW 1 21 0 0 -5 0 0 5 0.001\nGE 0\nEX 1 500 500 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n",
        );
        // 250 000 angles: comfortably inside MAX_GRID_POINTS, far outside the
        // incidence cap.
        let msg = grid_budget_error(&deck).expect("250k solves must be refused");
        assert!(msg.starts_with("EX"), "{msg}");
    }

    /// The controls. Every real deck in this repository must pass: the largest
    /// grid anywhere is 2 701 points and the largest sweep 63 angles, so a cap
    /// that refused them would be a limit on antennas rather than on allocations.
    #[test]
    fn ordinary_grids_are_not_refused() {
        for src in [
            // The largest RP in the corpus: a 5x5 degree full sphere.
            "GW 1 21 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\nRP 0 37 73 1000 0 0 5 5\nFR 0 1 0 0 14.2 0\nEN\n",
            // A near-field cube, and a plane-wave sweep.
            "GW 1 21 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\nNE 0 10 10 10 0 0 0 1 1 1\nFR 0 1 0 0 14.2 0\nEN\n",
            "GW 1 21 0 0 -5 0 0 5 0.001\nGE 0\nEX 1 7 9 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n",
            // And a deck with no grid card at all.
            "GW 1 21 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n",
        ] {
            let (deck, _segs) = deck_and_segs(src);
            assert_eq!(grid_budget_error(&deck), None, "{src}");
        }
    }

    /// FND-332: the cap is on what one frequency point builds, summed over cards.
    /// Each card here is inside the per-card cap; only the sum is not.
    #[test]
    fn the_grid_cards_of_one_deck_are_capped_in_total() {
        let head = "GW 1 21 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0\n";
        for (cards, refused, total) in [
            (
                "RP 0 1000 1000 1000 0 0 0.18 0.36\nRP 0 1000 1000 1000 0 0 0.18 0.36\n",
                true,
                "2000000",
            ),
            (
                "RP 0 600 1000 1000 0 0 0.3 0.36\nNE 0 100 100 50 0 0 0 1 1 1\n",
                true,
                "1100000",
            ),
            (
                "RP 0 700 700 1000 0 0 0.3 0.5\nRP 0 100 100 1000 0 0 1 3.6\n",
                false,
                "",
            ),
            ("RP 0 700 700 1000 0 0 0.3 0.5\n", false, ""),
        ] {
            let (deck, _segs) = deck_and_segs(&format!("{head}{cards}EN\n"));
            let got = grid_budget_error(&deck);
            if refused {
                let msg = got.unwrap_or_else(|| panic!("{cards} must be refused"));
                assert!(msg.contains(total) && msg.contains("the limit is"), "{msg}");
            } else {
                assert_eq!(got, None, "{cards}");
            }
        }
    }

    #[test]
    fn a_deck_with_two_current_sources_is_refused_by_name() {
        // FND-129. Measured before this refusal, exit 0 and no warning at all:
        // both feedpoint rows printed the SAME voltage, 42.004192 - j121.198169,
        // which is the FIRST source's port voltage, while the second row's
        // current came out -0.250051 - j0.311050 A instead of the 1 A asked for.
        // The non-unity current is the decisive part — it is current induced by
        // the other element, so the second source was never impressed at all.
        let (deck, _segs) = deck_and_segs(
            "GW 1 21 0 0 -5.0 0 0 5.0 0.001\nGW 2 21 3.0 0 -5.0 3.0 0 5.0 0.001\nGE 0\nEX 4 1 11 0 1.0 0.0\nEX 4 2 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let msg = multiple_current_sources_error(&deck).expect("a refusal");
        // Both named, for the same reason the mixed-drive message names both: a
        // reader who cannot tell which source was dropped cannot act on this.
        assert!(msg.contains("tag 1 segment 11"), "{msg}");
        assert!(msg.contains("tag 2 segment 11"), "{msg}");
        assert!(msg.contains("2 current sources"), "{msg}");
    }

    #[test]
    fn one_current_source_beside_voltage_sources_is_not_refused_here() {
        // Three controls, and each one is load-bearing.
        for deck_src in [
            // A single current source: the supported case, and the whole corpus.
            "GW 1 21 0 0 -5.0 0 0 5.0 0.001\nGE 0\nEX 4 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
            // No current source at all.
            "GW 1 21 0 0 -5.0 0 0 5.0 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
            // TWO voltage sources on different tags. fnec superposes these and the
            // path works, so counting drives rather than current sources would
            // refuse decks that solve correctly today. (A second delta gap on the
            // SAME tag is a real defect, but it is FND-120, and sweeping it in
            // here would hide it behind an unrelated refusal.)
            "GW 1 21 0 0 -5.0 0 0 5.0 0.001\nGW 2 21 3.0 0 -5.0 3.0 0 5.0 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\nEX 0 2 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        ] {
            let (deck, _segs) = deck_and_segs(deck_src);
            assert_eq!(multiple_current_sources_error(&deck), None, "{deck_src}");
        }
    }

    #[test]
    fn a_deck_driven_by_two_kinds_of_source_is_refused_by_name() {
        // FND-036. This reported 0.678 + j0.086 Ω for the voltage feedpoint where
        // the same deck without the current source gives 74.243 + j13.900 — a
        // hundredfold error, exit 0, no warning. The current-source solve replaces
        // the right-hand side, so the delta gap was priced over currents its own
        // drive never produced.
        let (deck, _segs) = deck_and_segs(
            "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 26 0 1.0 0.0\nEX 4 1 13 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let msg = mixed_excitation_error(&deck).expect("a refusal");
        // Both cards named: "remove one" is unactionable if the reader cannot tell
        // which two are fighting.
        assert!(msg.contains("type 0 on tag 1 segment 26"), "{msg}");
        assert!(msg.contains("type 4 on tag 1 segment 13"), "{msg}");
    }

    #[test]
    fn a_single_drive_kind_is_not_refused() {
        // Both controls matter: firing on an ordinary deck would refuse every
        // corpus case, and firing on neither would leave FND-036 open.
        for deck_src in [
            "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
            "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 4 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        ] {
            let (deck, _segs) = deck_and_segs(deck_src);
            assert_eq!(mixed_excitation_error(&deck), None, "{deck_src}");
        }
    }

    /// The scope boundary this test used to defend has been moved deliberately.
    ///
    /// It previously asserted that a plane wave beside a driven source was *not*
    /// refused here: a different mix, routed elsewhere, and refusing it would
    /// have broken a corpus fixture two frontends depended on. What changed is
    /// the evidence, not the appetite — nec2c answers that deck **identically**
    /// to the same deck with the plane wave deleted (79.348 + j46.223 either
    /// way), so NEC-2 runs the last `EX` type and discards the rest rather than
    /// superposing. There is no combined answer to lose, and the three frontends
    /// were meanwhile giving three different ones (FND-050).
    #[test]
    fn a_plane_wave_beside_a_driven_source_is_refused() {
        let (deck, _segs) = deck_and_segs(
            "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 1 1 3 0 0.0 0.0\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let e = mixed_excitation_error(&deck).expect("the mix is refused");
        // Must name the *driven* source, not the plane wave's NTHETA/NPHI — the
        // FND-031 fact this deck has always been used to pin.
        assert!(e.contains("tag 1 segment 26"), "{e}");
        assert!(e.contains("plane wave"), "{e}");
    }

    /// FND-170: through `pre_solve_error`, which every frontend calls, a plane
    /// wave over perfect and finite ground passes (its reflected wave is
    /// modelled), one from below the ground plane is refused; the same deck in
    /// free space, and a driven deck over ground, pass.
    #[test]
    fn a_plane_wave_over_ground_passes_unless_it_arrives_from_below() {
        let wire = "GW 1 42 -5 0 5 5 0 5 .001\n";
        let refusal = |ground: &str, ex: &str| {
            let (deck, segs) =
                deck_and_segs(&format!("{wire}GE 1\n{ground}{ex}FR 0 1 0 0 14.2 0\nEN\n"));
            let g = crate::geometry::ground_model_from_deck(&deck);
            pre_solve_error(&deck, &segs, &g)
        };
        let rx = "EX 1 1 1 0 45 0 0\n";
        assert_eq!(
            refusal("GN 2 0 0 0 13 0.005\n", rx),
            None,
            "finite ground solves"
        );
        assert_eq!(refusal("GN 1\n", rx), None, "perfect ground solves");
        let e = refusal("GN 2 0 0 0 13 0.005\n", "EX 1 1 1 0 135 0 0\n").expect("from below");
        assert!(e.contains("below") && e.contains("FND-170"), "{e}");
        assert_eq!(
            refusal("GN 1\n", "EX 0 1 21 0 1 0\n"),
            None,
            "a driven deck over ground"
        );
        let (deck, segs) = deck_and_segs(&format!("{wire}GE 0\n{rx}FR 0 1 0 0 14.2 0\nEN\n"));
        let g = crate::geometry::ground_model_from_deck(&deck);
        assert_eq!(
            pre_solve_error(&deck, &segs, &g),
            None,
            "a receive deck in free space"
        );
    }

    /// FND-171/174: a slanted wire over ground is modelled now (the transverse term
    /// reaches the images), so it warns only where the layout falls back — a
    /// straight run one segment long drops the term. Through `diagnose`, which the
    /// GUI and the bindings call.
    #[test]
    fn a_slanted_wire_over_ground_warns_only_where_the_term_is_dropped() {
        let ctx = SolverContext::cli_hallen(crate::HallenBasis::Pulse);
        let slant = |geo: &str, ground: &str, ex: &str| -> Option<String> {
            let (deck, segs) = deck_and_segs(&format!("{geo}{ground}{ex}FR 0 1 0 0 14.2 0\nEN\n"));
            let g = crate::geometry::ground_model_from_deck(&deck);
            diagnose(&deck, &segs, &g, 14.2e6, ctx)
                .into_iter()
                .map(|d| d.message)
                .find(|m| m.contains("slanted"))
        };
        let gn1 = "GE 1\nGN 1\n";
        let ex = "EX 0 1 21 0 1 0\n";
        let dipole45 = "GW 1 41 -3.7477 0 6.2523 3.7477 0 13.7477 .001\n";
        let vee = "GW 1 21 0 0 10 -3.7477 0 6.2523 .001\nGW 2 21 0 0 10 3.7477 0 6.2523 .001\n";
        // A one-segment run elsewhere in the deck sends the whole layout back, where it
        // is too short to be split (FND-504).
        let stub = crate::unsplit_runs::STUB_JOG;
        assert!(
            slant(dipole45, gn1, ex).is_none(),
            "a 45° dipole over PEC is modelled"
        );
        assert!(
            slant(vee, gn1, "EX 0 1 1 0 1 0\n").is_none(),
            "inverted-V arms over ground are modelled"
        );
        let w = slant(&format!("{dipole45}{stub}"), gn1, ex).expect("the fallback must warn");
        assert!(
            w.contains("45°") && w.contains("one segment long") && w.contains("mpie"),
            "{w}"
        );
        assert!(
            slant(
                &format!("{dipole45}{stub}"),
                "GE 1\nGN 2 0 0 0 13 0.005\n",
                ex
            )
            .is_some(),
            "finite ground"
        );
        assert!(
            slant(&format!("{dipole45}{stub}"), "GE 0\n", ex).is_none(),
            "free space"
        );
        // A current source cannot take the MPIE, so the warning must not offer it.
        let w4 =
            slant(&format!("{dipole45}{stub}"), gn1, "EX 4 1 21 0 1 0\n").expect("EX 4 warns too");
        assert!(!w4.contains("mpie"), "{w4}");
    }

    /// FND-361: no wire is exempt from the slant caveat for touching the ground.
    /// The exemption read the TAG of every segment that ends on z = 0, so a clear
    /// wire sharing a grounded wire's tag lost the caveat and the same grounded
    /// sloper was cautioned or not by how its cards were numbered.
    #[test]
    fn a_slanted_wire_is_cautioned_whatever_touches_the_ground() {
        let ctx = SolverContext::cli_hallen(crate::HallenBasis::Pulse);
        let slant = |geo: &str| -> Option<String> {
            let (deck, segs) = deck_and_segs(&format!(
                "{geo}GE 1\nGN 1\nEX 0 1 1 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n"
            ));
            let g = crate::geometry::ground_model_from_deck(&deck);
            diagnose(&deck, &segs, &g, 14.2e6, ctx)
                .into_iter()
                .map(|d| d.message)
                .find(|m| m.contains("slanted"))
        };
        let stub = crate::unsplit_runs::STUB_JOG;
        // A grounded vertical and a 45° wire clear of the ground: cautioned on
        // either tag (it was silent on the vertical's own).
        for b in [1, 2] {
            let w = slant(&format!(
                "GW 1 11 0 0 0 0 0 5 .001\nGW {b} 11 3 0 3 6 0 6 .001\n{stub}"
            ))
            .unwrap_or_else(|| panic!("a clear 45° wire on tag {b} must be cautioned"));
            assert!(w.contains("45°"), "{w}");
        }
        // A grounded sloper: cautioned as two cards on two tags, on one tag, and as
        // one card — the grounded exemption is gone, and the caveat does not offer
        // the MPIE, which refuses a wire on the ground plane.
        for geo in [
            "GW 1 6 0 0 0 2 0 2 .001\nGW 2 6 2 0 2 4 0 4 .001\n",
            "GW 1 6 0 0 0 2 0 2 .001\nGW 1 6 2 0 2 4 0 4 .001\n",
            "GW 1 12 0 0 0 4 0 4 .001\n",
        ] {
            let w = slant(&format!("{geo}{stub}")).unwrap_or_else(|| {
                panic!("a grounded sloper in the fallback must be cautioned: {geo}")
            });
            assert!(w.contains("45°") && w.contains("FND-361"), "{w}");
            assert!(!w.contains("mpie"), "the MPIE refuses it: {w}");
        }
        // Controls: no one-segment run, no fallback, no caveat; a grounded vertical
        // is outside the tilt band.
        assert!(slant("GW 1 12 0 0 0 4 0 4 .001\n").is_none());
        assert!(slant(&format!("GW 1 21 0 0 0 0 0 5.6568 .001\n{stub}")).is_none());
    }

    /// ...and a plane-wave-**only** deck is untouched. A receive deck is a
    /// legitimate thing to solve; only the mix is refused (FND-035 is this
    /// project's record of what a refusal without this control costs).
    #[test]
    fn a_plane_wave_only_deck_is_not_refused() {
        let (deck, _segs) = deck_and_segs(
            "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 1 1 3 0 0.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        assert_eq!(mixed_excitation_error(&deck), None);
    }

    /// An undriven deck is refused, and the refusal reaches every frontend
    /// because it lives in `pre_solve_error` rather than in one of them.
    #[test]
    fn a_deck_with_no_ex_card_is_refused() {
        let mut deck = NecDeck::new();
        deck.cards.push(Card::Gw(nec_model::card::GwCard {
            tag: 1,
            segments: 11,
            start: [0.0, 0.0, -5.0],
            end: [0.0, 0.0, 5.0],
            radius: 0.001,
        }));
        let msg = undriven_deck_error(&deck).expect("a deck nothing drives has no solve");
        assert!(msg.contains("no EX card"), "{msg}");
        // The remedy names both directions, because "add an EX card" leaves a
        // reader who wanted a receive deck no better off.
        assert!(
            msg.contains("EX 0"),
            "the transmit remedy must be named: {msg}"
        );
        assert!(
            msg.contains("EX 1"),
            "the receive remedy must be named: {msg}"
        );

        // Reached through the shared gate, not merely present as a function. A
        // check no frontend calls is the shape FND-036 had.
        let segs = crate::build_geometry(&deck).expect("geometry builds");
        assert_eq!(
            pre_solve_error(&deck, &segs, &GroundModel::FreeSpace).as_deref(),
            Some(msg.as_str()),
            "pre_solve_error must carry the undriven refusal"
        );
    }

    /// The control: one `EX` card is enough to clear it, whichever direction it
    /// drives. Without this the check above passes for a predicate that refuses
    /// everything.
    #[test]
    fn any_ex_card_clears_the_undriven_check() {
        for ex_type in [0u32, 1, 4, 5] {
            let mut deck = NecDeck::new();
            deck.cards.push(Card::Gw(nec_model::card::GwCard {
                tag: 1,
                segments: 11,
                start: [0.0, 0.0, -5.0],
                end: [0.0, 0.0, 5.0],
                radius: 0.001,
            }));
            deck.cards.push(Card::Ex(nec_model::card::ExCard {
                excitation_type: ex_type,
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
            assert_eq!(
                undriven_deck_error(&deck),
                None,
                "EX type {ex_type} drives the deck"
            );
        }
    }

    #[test]
    fn a_bent_conductor_is_warned_about_only_where_the_bend_is_unmodelled() {
        // FND-162: Hallén models a bend on every drive, driven and receive alike,
        // unless a straight run is one segment long and the deck falls back.
        // Through `diagnose`, which the GUI and the bindings call, so its arm
        // cannot drift from the CLI's producer.
        let ctx = SolverContext::cli_hallen(crate::HallenBasis::Pulse);
        let warns = |text: &str| -> Vec<String> {
            let (deck, segs) = deck_and_segs(text);
            let ground = crate::geometry::ground_model_from_deck(&deck);
            diagnose(&deck, &segs, &ground, 14.2e6, ctx)
                .into_iter()
                .map(|d| d.message)
                .collect()
        };
        let bent = |w: &[String]| w.iter().any(|m| m.contains("bent conductor"));
        let fr = "FR 0 1 0 0 14.2 0\nEN\n";
        let l = "GW 1 21 0 0 0 0 0 5 .001\nGW 2 21 0 0 5 5 0 5 .001\nGE 0\n";
        for ex in ["EX 1 1 1 0 60 30 0\n", "EX 0 1 11 0 1 0\n"] {
            let w = warns(&format!("{l}{ex}{fr}"));
            assert!(!bent(&w), "a modelled L must not warn ({ex:?}): {w:?}");
        }
        // A U whose middle run is one segment is split and modelled (FND-504). Where the
        // run is too short to split the layout falls back, on both drives.
        let u = "GW 1 21 0 0 0 0 0 5 .001\nGW 2 1 0 0 5 .3 0 5 .001\nGW 3 21 .3 0 5 .3 0 0 .001\nGE 0\n";
        let kept = format!(
            "GW 1 21 0 0 0 0 0 5 .001\n{}GE 0\n",
            crate::unsplit_runs::STUB_JOG
        );
        for ex in ["EX 1 1 1 0 45 0 0\n", "EX 0 1 11 0 1 0\n"] {
            let w = warns(&format!("{u}{ex}{fr}"));
            assert!(!bent(&w), "a split run must not warn ({ex:?}): {w:?}");
            let w = warns(&format!("{kept}{ex}{fr}"));
            assert!(
                w.iter()
                    .any(|m| m.contains("bends up to 90°") && m.contains("one segment long")),
                "the fallback must warn ({ex:?}): {w:?}"
            );
        }
        // On PEC ground a one-segment base is doubled by its image and the bend is
        // modelled: the caveat must judge the solved segments (FND-179). Asked of the
        // deck's own segments too, where the base is still one.
        let grounded = format!(
            "GW 1 1 0 0 0 0 0 0.5 .001\nGW 2 21 0 0 0.5 5 0 0.5 .001\nGE 1\nGN 1\nEX 0 1 1 0 1 0\n{fr}"
        );
        assert!(!bent(&warns(&grounded)), "an image-doubled base");
        let deck = parse(&grounded).expect("parses").deck;
        let own = crate::build_deck_geometry(&deck).expect("its own segments");
        assert_eq!(bent_conductor_warning(&deck, &own, None), None);
        let straight = warns(&format!(
            "GW 1 21 0 0 -5 0 0 5 .001\nGE 0\nEX 1 1 1 0 60 30 0\n{fr}"
        ));
        assert!(!bent(&straight), "{straight:?}");
    }

    /// FND-251: no angle gates the bent-conductor caveat. A half circle of twenty
    /// one-segment wires (9° bends, 171° in all) reads 108.8 + j334.3 Ω on Hallén
    /// against nec2c's 204.2 + j224.6, 48 % off, and a 10° gate on the largest
    /// bend kept it silent. No angle predicts the cost (a zig-zag of the same 171°
    /// reads 1.9 % off), so the caveat speaks wherever the fallback drops a bend.
    ///
    /// Each of those wires is split now (FND-504) and nothing is dropped; the caveat is
    /// asked of the deck's own segments, and through the solve's of a 9° bend beside a run
    /// too short to split.
    #[test]
    fn a_half_circle_of_gentle_one_segment_bends_is_warned_about() {
        let n = 20;
        let mut deck = String::from("CE\n");
        for k in 0..n {
            let (a0, a1) = (
                std::f64::consts::PI * k as f64 / n as f64,
                std::f64::consts::PI * (k + 1) as f64 / n as f64,
            );
            deck += &format!(
                "GW {} 1 {:.9} {:.9} 0 {:.9} {:.9} 0 .001\n",
                k + 1,
                0.5 * a0.cos(),
                0.5 * a0.sin(),
                0.5 * a1.cos(),
                0.5 * a1.sin()
            );
        }
        deck += "GE 0\nEX 0 5 1 0 1 0\nFR 0 1 0 0 100 0\nEN\n";
        let (deck, segs) = deck_and_segs(&deck);
        let remedy = Some("re-run with `--solver mpie`");
        assert_eq!(bent_conductor_warning(&deck, &segs, remedy), None);
        let own = crate::build_deck_geometry(&deck).expect("its own segments");
        let (s, c) = 9f64.to_radians().sin_cos();
        let (s2, c2) = 18f64.to_radians().sin_cos();
        let (x, z) = (2.5e-6 * s, 1.5e-3 + 2.5e-6 * c);
        let (deck2, kept) = deck_and_segs(&format!(
            "GW 1 3 0 0 0 0 0 .0015 1e-7\nGW 2 1 0 0 .0015 {x:.12} 0 {z:.12} 1e-7\n\
             GW 3 3 {x:.12} 0 {z:.12} {:.12} 0 {:.12} 1e-7\nGE 0\nEX 0 1 2 0 1 0\n\
             FR 0 1 0 0 14.2 0\nEN\n",
            x + 1.5e-3 * s2,
            z + 1.5e-3 * c2
        ));
        for (deck, segs) in [(&deck, &own), (&deck2, &kept)] {
            let w = bent_conductor_warning(deck, segs, remedy)
                .expect("a bend the fallback flattens must warn");
            assert!(
                w.contains("bends up to 9°") && w.contains("48 %") && w.contains("--solver mpie"),
                "{w}"
            );
        }
    }

    #[test]
    fn a_receive_deck_is_declined_as_one_with_the_callers_route() {
        // FND-108/FND-146. This returned `None` for a plane-wave deck, the only
        // class that reaches it, so every caller fell back to a sentence that
        // named no remedy.
        let (deck, _segs) = deck_and_segs(
            "GW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 1 1 1 0 90 0 0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let msg = unpriceable_feedpoint_error(&deck, "open the Currents tab");
        assert!(msg.contains("plane wave"), "{msg}");
        assert!(msg.contains("receiving antenna has no feedpoint"), "{msg}");
        assert!(msg.ends_with("open the Currents tab"), "{msg}");
        // NTHETA/NPHI are not a location; the message must not cite them as one.
        assert!(!msg.contains("segment"), "{msg}");
    }

    /// FND-330: the passivity decision, one port and several. Rows: nec2c 1.3.1's
    /// phased pair (powers +6.1230e-3 and −1.0912e-3 W, net +5.0318e-3) must be
    /// silent whatever port 2's resistance; the U plus a 1 µV source (net −5.35e-6
    /// W) must not be.
    #[test]
    fn passivity_is_decided_on_net_power_with_several_ports() {
        // One port: exactly the old rule, power ignored.
        assert!(passivity_violated(1, -0.1, 1.0));
        assert!(!passivity_violated(1, 0.0, -1.0));
        assert!(!passivity_violated(1, 73.0, -1.0));
        // Several ports: the sum decides, not the lowest port.
        assert!(!passivity_violated(2, -6.3977, 5.0318e-3));
        assert!(passivity_violated(2, -2.117, -5.35e-6));
        assert!(passivity_violated(2, 12.0, -1e-9));
        assert!(!passivity_violated(2, -3.0, 0.0));
        // NaN is not a violation (FND-030).
        assert!(!passivity_violated(1, f64::NAN, f64::NAN));
        assert!(!passivity_violated(2, f64::NAN, f64::NAN));
    }

    #[test]
    fn the_sweep_witness_is_negative_only_for_a_violating_point() {
        assert_eq!(passivity_witness_re(&[], 1.0), None);
        assert_eq!(passivity_witness_re(&[-5.0], 1.0), Some(-5.0));
        assert_eq!(passivity_witness_re(&[12.0], -1.0), Some(12.0));
        let absorbing = passivity_witness_re(&[23.181, -6.3977], 5.0318e-3).unwrap();
        assert!(!is_negative_resistance(absorbing), "{absorbing}");
        let wrong = passivity_witness_re(&[-2.117, 0.1455], -5.35e-6).unwrap();
        assert!(is_negative_resistance(wrong), "{wrong}");
        assert_eq!(wrong, -2.117);
    }

    #[test]
    fn a_several_port_violation_is_one_line_naming_net_power_and_the_negative_ports() {
        let (deck, segs) = deck_and_segs(CLEAN_DIPOLE);
        let ports = [
            FeedPort {
                tag: 1,
                seg: 5,
                z_re: -2.117,
            },
            FeedPort {
                tag: 4,
                seg: 11,
                z_re: 0.145,
            },
        ];
        let ctx = SolverContext::cli_hallen(crate::HallenBasis::Pulse);
        let w = feed_passivity_warning(&ports, 2, -5.35e-6, &deck, &segs, ctx).expect("violation");
        assert!(
            w.contains("the 2 feedpoints together deliver negative power"),
            "{w}"
        );
        assert!(w.contains("-5.3500e-6 W"), "{w}");
        assert!(
            w.contains("tag 1 segment 5 has negative resistance (Re Z = -2.117 Ω)"),
            "{w}"
        );
        assert!(!w.contains("tag 4"), "a positive port is not named: {w}");
        assert!(
            is_negative_resistance_message(&w),
            "sweep filters must hold it back"
        );
        // A passive array: silent, even though port 1 is negative.
        assert_eq!(
            feed_passivity_warning(&ports, 2, 5.0318e-3, &deck, &segs, ctx),
            None
        );
        // One port keeps the per-port sentence, byte for byte.
        let one = feed_passivity_warning(&ports[..1], 1, 1.0, &deck, &segs, ctx);
        assert_eq!(
            one,
            negative_resistance_warning(-2.117, 1, 5, &deck, &segs, ctx)
        );
        assert!(one.is_some());
    }

    #[test]
    fn a_non_negative_resistance_produces_no_warning() {
        let (deck, segs) = deck_and_segs(STRAIGHT);
        assert_eq!(
            negative_resistance_warning(
                74.24,
                1,
                11,
                &deck,
                &segs,
                SolverContext::cli_hallen(crate::HallenBasis::Pulse)
            ),
            None
        );
        // Exactly zero is not negative. A passive antenna can present a very small
        // resistance; only a sign change is the impossible-result signal.
        assert_eq!(
            negative_resistance_warning(
                0.0,
                1,
                11,
                &deck,
                &segs,
                SolverContext::cli_hallen(crate::HallenBasis::Pulse)
            ),
            None
        );
    }

    #[test]
    fn a_junctioned_geometry_is_told_the_junction_cause() {
        let (deck, segs) = deck_and_segs(BENT);
        let w = negative_resistance_warning(
            -5.973,
            1,
            5,
            &deck,
            &segs,
            SolverContext::cli_hallen(crate::HallenBasis::Pulse),
        )
        .expect("warning");
        assert!(w.contains("negative resistance"), "{w}");
        assert!(w.contains("Re Z = -5.973"), "{w}");
        assert!(w.contains("PH9-CHK-002"), "{w}");
        assert!(
            !w.contains("no wire junction"),
            "must not deny the junction this deck has: {w}"
        );
    }

    #[test]
    fn a_junctionless_geometry_is_not_blamed_on_a_junction_it_lacks() {
        let (deck, segs) = deck_and_segs(STRAIGHT);
        let w = negative_resistance_warning(
            -1.0,
            1,
            11,
            &deck,
            &segs,
            SolverContext::cli_hallen(crate::HallenBasis::Pulse),
        )
        .expect("warning");
        assert!(w.contains("no wire junction"), "{w}");
        // This deck the MPIE can take, so the cross-check is worth offering.
        assert!(w.contains("--solver mpie"), "{w}");
    }

    #[test]
    fn a_junctionless_deck_with_a_network_is_not_sent_to_a_solver_that_rejects_it() {
        // The mirror of `a_refused_topology_the_mpie_cannot_take_is_not_told_to_use_it`.
        // The MPIE rejects `TL`, so recommending it as a cross-check here would send
        // the reader to a solver that refuses the deck — the exact failure
        // `mpie_compatible_deck` exists to prevent. An `LD` it now takes.
        let loaded = "GW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nLD 0 1 11 11 50.0 0.0 0.0\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
        let (deck, segs) = deck_and_segs(loaded);
        let w = negative_resistance_warning(
            -1.0,
            1,
            11,
            &deck,
            &segs,
            SolverContext::cli_hallen(crate::HallenBasis::Pulse),
        )
        .expect("warning");
        assert!(
            w.contains("--solver mpie"),
            "an LD deck may take the MPIE: {w}"
        );
        let (deck, segs) = deck_and_segs(
            &loaded.replace("LD 0 1 11 11 50.0 0.0 0.0", "TL 1 5 1 17 50.0 0.0 0 0 0 0"),
        );
        let w = negative_resistance_warning(
            -1.0,
            1,
            11,
            &deck,
            &segs,
            SolverContext::cli_hallen(crate::HallenBasis::Pulse),
        )
        .expect("warning");
        assert!(w.contains("no wire junction"), "{w}");
        assert!(
            !w.contains("--solver mpie"),
            "must not recommend a solver that rejects this deck: {w}"
        );
        assert!(w.contains("cross-check is unavailable"), "{w}");
    }

    #[test]
    fn geometry_error_reports_the_ground_dependent_check_too() {
        // Ordering matters: this deck is clean until the ground model is known.
        let (deck, segs) = deck_and_segs(
            // In the ground plane: refused over PEC, fine in free space (FND-082).
            "GW 1 21 -5 0 0 5 0 0 0.001\nGE 1\nGN 1\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        assert_eq!(geometry_error(&deck, &segs, &GroundModel::FreeSpace), None);
        assert!(geometry_error(&deck, &segs, &GroundModel::PerfectConductor).is_some());
    }

    #[test]
    fn a_low_antenna_over_finite_ground_warns_unless_the_surface_wave_was_modelled() {
        // 0.05 λ up at 14.2 MHz — inside the < 0.1 λ band.
        let (_deck, segs) = deck_and_segs(
            "GW 1 21 -5.278 0 1.056 5.278 0 1.056 0.001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let gn2 = GroundModel::SimpleFiniteGround {
            eps_r: 13.0,
            sigma: 0.005,
        };
        assert!(low_finite_ground_warning(&segs, &gn2, 14.2e6, false).is_some());
        // A caller that modelled the surface wave must not be told it did not.
        assert_eq!(low_finite_ground_warning(&segs, &gn2, 14.2e6, true), None);
        // Free space has no finite ground to be low over.
        assert_eq!(
            low_finite_ground_warning(&segs, &GroundModel::FreeSpace, 14.2e6, false),
            None
        );
        // Raising the antenna above 0.1 λ clears it.
        let (_d, high) = deck_and_segs(
            "GW 1 21 -5.278 0 5.0 5.278 0 5.0 0.001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        assert_eq!(low_finite_ground_warning(&high, &gn2, 14.2e6, false), None);
    }

    /// The predicate a diagnostic uses before offering a junction-based
    /// explanation. A straight wire has no junction however it is written.
    #[test]
    fn has_wire_junction_distinguishes_a_bend_from_a_straight_wire() {
        let (_d, straight) = deck_and_segs(CLEAN_DIPOLE);
        assert!(
            !has_wire_junction(&straight),
            "a single straight wire has no junction"
        );

        // A straight conductor split across two GW cards is still straight — the
        // solver merges it, so a diagnostic must not call it a junction either.
        let (_d, split) = deck_and_segs(
            "GW 1 11 -5.278 0 0 0 0 0 0.001\nGW 2 11 0 0 0 5.278 0 0 0.001\nGE\nEX 0 1 6 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        assert!(
            !has_wire_junction(&split),
            "a collinear split is merged, so it is not a junction"
        );

        // A real bend is.
        let (_d, bent) = deck_and_segs(
            "GW 1 11 -5 0 0 0 0 0 0.001\nGW 2 11 0 0 0 0 0 5 0.001\nGE\nEX 0 1 6 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        assert!(has_wire_junction(&bent), "a bend is a junction");
    }

    #[test]
    fn a_degree_three_junction_the_graph_solve_takes_does_not_warn() {
        // FND-162 stages 2+3: a delta-gap T is solved with Kirchhoff and equal
        // potential at the node, so it is not "unreliable" any more.
        let (deck, segs) = deck_and_segs(
            "GW 1 11 -5 0 0 0 0 0 0.001\nGW 2 11 0 0 0 5 0 0 0.001\nGW 3 11 0 0 0 0 0 5 0.001\nGE\nEX 0 1 6 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        assert!(crate::hallen_session::graph_route(&deck, &segs).is_some());
        assert_eq!(
            unsupported_topology_warning(&deck, &segs, Some("re-run with `--solver mpie`")),
            None
        );
    }

    /// The Hallén geometry's refusal of `src` (FND-251), and its message.
    fn hallen_refusal(src: &str) -> (crate::GeometryError, String) {
        let deck = parse(src).expect("deck parses").deck;
        let e = crate::build_geometry(&deck).expect_err("the Hallén geometry must refuse it");
        let msg = e.to_string();
        (e, msg)
    }

    /// Two wires, and a T beside them whose stem is one segment long and runs into a bend,
    /// too short to be split (FND-504: every other such run is); `{drive}` is spliced in
    /// before the `FR` card.
    fn one_segment_stem_tee(drive: &str) -> String {
        format!(
            "GW 1 11 -5 0 0 0 0 0 0.001\nGW 2 11 -5 3 0 0 3 0 0.001\n{}GE\n{drive}FR 0 1 0 0 14.2 0.0\nEN\n",
            crate::unsplit_runs::STUB_TEE
        )
    }

    #[test]
    fn a_degree_three_junction_the_graph_refuses_is_refused_naming_the_mpie() {
        // The stem's single row cannot fix a section's two constants, so the graph
        // solve refuses the deck, and the per-wire fallback has no reliable answer
        // for a junction: the Hallén geometry refuses it (FND-251), and the MPIE,
        // which takes this deck, is the remedy a frontend names.
        let (e, msg) = hallen_refusal(&one_segment_stem_tee("EX 0 1 6 0 1.0 0.0\n"));
        assert_eq!(
            e,
            crate::GeometryError::OneSegmentRunTopology {
                junction: true,
                tag: 93,
                seg: 1,
                mpie: true
            }
        );
        assert!(e.is_hallen_only(), "the MPIE and the view take the deck");
        for want in [
            "three or more wires",
            "(tag 93 segment 1)",
            "at least two segments",
        ] {
            assert!(msg.contains(want), "{want:?}: {msg}");
        }
        // The text names no flag; each frontend joins its own remedy on (FND-271).
        assert!(!msg.contains("--solver"), "{msg}");
        assert!(e.mpie_solves_it());
        // Negative controls: a straight dipole, and a T the graph takes
        // (`a_degree_three_junction_the_graph_solve_takes_does_not_warn`), build.
        assert!(crate::build_geometry(&parse(CLEAN_DIPOLE).unwrap().deck).is_ok());
    }

    /// The refusal names the place and the edit: a folded dipole with one-segment
    /// end jumpers is a closed loop the graph refuses for its one-segment run
    /// (FND-162 stage 5: carrying the current unchanged across it stayed 10.5 % off
    /// nec2c at 81 segments), so the Hallén geometry refused it (FND-251) until the run
    /// was split (FND-504); a loop whose run is too short to split is refused still.
    #[test]
    fn a_one_segment_run_is_named_with_its_fix() {
        let folded = |jumper_segs: u32| {
            format!(
                "GW 1 21 -5.25 0 0 5.25 0 0 .001\nGW 2 {jumper_segs} 5.25 0 0 5.25 0 .1 .001\nGW 3 21 5.25 0 .1 -5.25 0 .1 .001\nGW 4 {jumper_segs} -5.25 0 .1 -5.25 0 0 .001\nGE\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n"
            )
        };
        let (deck, segs) = deck_and_segs(&folded(1));
        assert!(crate::hallen_session::graph_route(&deck, &segs).is_some());
        let feed = "EX 0 1 11 0 1.0 0.0";
        let stub = format!("{}GE\n{feed}", crate::unsplit_runs::STUB_LOOP);
        let (e, msg) = hallen_refusal(&folded(2).replace(&format!("GE\n{feed}"), &stub));
        assert_eq!(
            e,
            crate::GeometryError::OneSegmentRunTopology {
                junction: false,
                tag: 94,
                seg: 1,
                mpie: true
            }
        );
        for want in [
            "a closed loop",
            "(tag 94 segment 1)",
            "at least two segments",
        ] {
            assert!(msg.contains(want), "{want:?}: {msg}");
        }
        // The text names no flag; each frontend joins its own remedy on (FND-271).
        assert!(!msg.contains("--solver"), "{msg}");
        assert!(e.mpie_solves_it());
        // The fix it names is the fix: two-segment jumpers build, and the graph
        // takes the loop.
        let (deck, segs) = deck_and_segs(&folded(2));
        assert!(crate::hallen_session::graph_route(&deck, &segs).is_some());
    }

    #[test]
    fn a_refused_topology_the_mpie_cannot_take_is_not_told_to_use_it() {
        // The MPIE rejects TL lines, plane waves and current sources, so naming it
        // here would send the user to a solver that refuses the deck too. The
        // refusal itself stands on every drive: the graph refuses the geometry.
        for drive in [
            "TL 1 3 2 8 50.0 0.0 0 0 0 0\nEX 0 1 6 0 1.0 0.0\n",
            "EX 1 1 1 0 90 0 0\n",
            "EX 4 1 6 0 1.0 0.0\n",
        ] {
            let text = one_segment_stem_tee(drive);
            assert!(
                !mpie_compatible_deck(&parse(&text).unwrap().deck),
                "{drive:?}"
            );
            let (e, msg) = hallen_refusal(&text);
            assert_eq!(
                e,
                crate::GeometryError::OneSegmentRunTopology {
                    junction: true,
                    tag: 93,
                    seg: 1,
                    mpie: false
                },
                "{drive:?}"
            );
            assert!(msg.contains("at least two segments"), "{drive:?}: {msg}");
            let shown = e.with_mpie_remedy("re-run with `--solver mpie`");
            assert!(
                !shown.contains("--solver mpie") && !shown.contains("MPIE"),
                "must not recommend a solver that rejects the deck ({drive:?}): {shown}"
            );
        }
    }

    /// FND-287: FR is read by position, so the all-integer `FR 0 1 30 0` is
    /// I3 = 30 and F1 = 0. The "0 MHz" refusal says where the frequency goes;
    /// a plain zero frequency does not get the hint.
    #[test]
    fn a_zero_frequency_names_the_fifth_field_when_i3_is_set() {
        let deck = |fr: &str| {
            parse(&format!(
                "GW 1 21 0 0 -5.2782 0 0 5.2782 0.001\nGE 0\n{fr}\nEX 0 1 11 0 1.0 0.0\nEN\n"
            ))
            .expect("deck parses")
            .deck
        };
        let e = frequency_error(&deck("FR 0 1 30 0")).expect("0 MHz is refused");
        assert!(
            e.contains("the fifth field") && e.contains("did you mean FR 0 1 0 0 30 0?"),
            "{e}"
        );
        let e = frequency_error(&deck("FR 0 1 0 0 0 0")).expect("0 MHz is refused");
        assert!(!e.contains("fifth field"), "{e}");
    }

    /// A finite field can still become an infinite *frequency*: every frontend
    /// multiplies MHz by 1e6. Measured before this check, with every field finite
    /// so the parser passed it: `FR 0 1 0 0 1e303 0` gave `FREQ_MHZ inf`, `NaN`
    /// currents, and `Z = 1.000000 + j0.000000` — both defects this module exists
    /// to stop, from a deck it accepted.
    #[test]
    fn a_frequency_that_overflows_to_infinity_in_hertz_is_refused() {
        let deck = |fr: &str| {
            parse(&format!(
                "GW 1 21 0 0 -5.2782 0 0 5.2782 0.001\nGE 0\n{fr}\nEX 0 1 11 0 1.0 0.0\nEN\n"
            ))
            .expect("deck parses")
            .deck
        };
        assert!(frequency_error(&deck("FR 0 1 0 0 1e303 0")).is_some());
        // ...and when the *generated* list overflows rather than the start value.
        assert!(frequency_error(&deck("FR 0 3 0 0 1e308 1e308")).is_some());
        // Multiplicative: the start is a finite 1e300 MHz, and the fifth step
        // (1e300 x 1000^4 = 1e312) is not. `1e10 x 100^39` looked like an
        // overflow when I first wrote this and is merely 1e88 — the case has to
        // be computed, not eyeballed.
        assert!(frequency_error(&deck("FR 1 5 0 0 1e300 1000.0")).is_some());
        // Negative control: an ordinary large-but-sane frequency still passes.
        assert_eq!(frequency_error(&deck("FR 0 1 0 0 30000.0 0")), None);
    }

    /// The check must not build the list it validates. `steps` is a `u32`, and
    /// this function runs inside `pre_solve_error` — which the GUI calls on every
    /// Apply+Solve and the worker on every task — so collecting `steps` floats
    /// would let two integers stall or abort those processes from inside
    /// validation. A defect introduced by a check is still a defect.
    ///
    /// **The step count is deliberately modest, and that is the point of this
    /// comment.** Timing is the only signal that distinguishes bounded from
    /// unbounded here — the two agree on every verdict, which is why the bounded
    /// form is correct — so the test has to be *sabotaged* to prove it bites. A
    /// first version used 4e9 steps; sabotaging it asked for a 32 GB allocation
    /// and took the development machine down. 50 M keeps the sabotage at ~400 MB
    /// and still leaves three orders of magnitude between the two behaviours, so
    /// the threshold is nowhere near the noise even on a loaded machine.
    #[test]
    fn the_frequency_check_is_bounded_for_an_enormous_step_count() {
        let deck = parse(
            "GW 1 21 0 0 -5.2782 0 0 5.2782 0.001\nGE 0\nFR 0 50000000 0 0 14.0 0.0\n\
             EX 0 1 11 0 1.0 0.0\nEN\n",
        )
        .expect("deck parses")
        .deck;
        let t = std::time::Instant::now();
        let _ = frequency_error(&deck);
        let ms = t.elapsed().as_millis();
        assert!(
            ms < 300,
            "frequency_error took {ms} ms for a 50M-step FR card; it is expanding \
             the list instead of taking its extremes"
        );
    }

    /// Each degenerate class gets its own case, because they reach the same
    /// wrong answer by different routes and a single "bad frequency" test would
    /// pass while any one of them regressed.
    /// FND-039: a deck with an unrecognised `EX` type looked clean in the GUI's
    /// keystroke-time strip and then failed on Solve, with nothing in between.
    /// Measured before the fix: `deck_warnings` returned `[]` and the solve
    /// returned `EX: unknown excitation type (I1=9, ...)`.
    #[test]
    fn an_unrecognised_excitation_type_earns_a_caveat() {
        let deck = parse(
            "GW 1 21 0 0 -5.2782 0 0 5.2782 0.001\nGE 0\nFR 0 1 0 0 14.2 0\n\
             EX 9 1 11 0 1.0 0.0\nEN\n",
        )
        .expect("deck parses")
        .deck;
        let w = unrecognised_excitation_warnings(&deck);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("type 9") && w[0].contains("tag 1"), "{w:?}");
        // It must not imply the deck might work: the solve refuses it.
        assert!(w[0].contains("refuse"), "{w:?}");
    }

    /// It reaches `diagnose` as a **warning**, because the GUI's caveat strip
    /// renders warnings and swallows errors — an error here would leave the
    /// original defect exactly as it was.
    #[test]
    fn the_unrecognised_excitation_caveat_is_a_warning_not_an_error() {
        let (deck, segs) = deck_and_segs(
            "GW 1 21 0 0 -5.2782 0 0 5.2782 0.001\nGE 0\nFR 0 1 0 0 14.2 0\n\
             EX 9 1 11 0 1.0 0.0\nEN\n",
        );
        let diags = diagnose(
            &deck,
            &segs,
            &GroundModel::FreeSpace,
            14.2e6,
            SolverContext::cli_hallen(crate::HallenBasis::Pulse),
        );
        assert!(
            diags
                .iter()
                .any(|d| d.level == DiagnosticLevel::Warning && d.message.contains("type 9")),
            "{diags:?}"
        );
        assert!(
            !has_error(&diags),
            "an error would be swallowed by the strip"
        );
    }

    /// Negative control: every canonical type 0-5 is recognised, so an ordinary
    /// deck earns no such caveat. Swept from the type list rather than spot-checked,
    /// so a new canonical type cannot be silently reported as unrecognised.
    #[test]
    fn no_canonical_excitation_type_is_called_unrecognised() {
        for t in 0..=5 {
            let deck = parse(&format!(
                "GW 1 21 0 0 -5.2782 0 0 5.2782 0.001\nGE 0\nFR 0 1 0 0 14.2 0\n\
                 EX {t} 1 11 0 1.0 0.0\nEN\n"
            ))
            .expect("deck parses")
            .deck;
            assert!(
                unrecognised_excitation_warnings(&deck).is_empty(),
                "EX type {t} is canonical and must not be called unrecognised"
            );
        }
    }

    #[test]
    fn every_degenerate_frequency_class_is_refused() {
        let deck_with = |fr: &str| {
            parse(&format!(
                "GW 1 21 0 0 -5.2782 0 0 5.2782 0.001\nGE 0\n{fr}\nEX 0 1 11 0 1.0 0.0\nEN\n"
            ))
            .expect("deck parses")
            .deck
        };
        for (fr, why) in [
            ("FR 0 1 0 0 0.0 0", "zero"),
            ("FR 0 1 0 0 -14.2 0", "negative"),
            // Descending past zero: the start value is a perfectly good 10 MHz,
            // so a check on the card's first field alone would pass this. It
            // solves and reports FREQ_MHZ -2.000000 on main.
            ("FR 0 5 0 0 10.0 -3.0", "descending sweep through zero"),
            // Multiplicative (step_type is FR's *first* field) with a zero
            // ratio: every step after the first collapses to 0 MHz.
            ("FR 1 3 0 0 14.2 0.0", "multiplicative collapse to zero"),
        ] {
            assert!(
                frequency_error(&deck_with(fr)).is_some(),
                "{why} frequency must be refused: {fr}"
            );
        }
    }

    #[test]
    fn an_ordinary_deck_and_a_single_point_sweep_are_not_refused() {
        let deck_with = |fr: &str| {
            parse(&format!(
                "GW 1 21 0 0 -5.2782 0 0 5.2782 0.001\nGE 0\n{fr}\nEX 0 1 11 0 1.0 0.0\nEN\n"
            ))
            .expect("deck parses")
            .deck
        };
        // Every corpus deck is `FR 0 1 0 0 f 0.0` — a step of 0.0 with one step
        // must stay legal, or the whole corpus is refused.
        assert_eq!(frequency_error(&deck_with("FR 0 1 0 0 14.2 0.0")), None);
        assert_eq!(frequency_error(&deck_with("FR 0 5 0 0 14.0 0.1")), None);
        assert_eq!(frequency_error(&deck_with("FR 1 3 0 0 14.0 2.0")), None);
    }

    /// The MPIE is named for low ground only where `R-lowground` measures it: one
    /// feed on one unbranched open wire, straight or bent. One deck per condition.
    #[test]
    fn the_mpie_low_ground_remedy_is_named_only_where_it_is_measured() {
        let measured = |body: &str| {
            let src = format!("{body}GE 1\nGN 2 0 0 0 13 0.005\nFR 0 1 0 0 14.2 0\nEN\n");
            let deck = nec_parser::parse(&src).expect("parse").deck;
            let segs = crate::build_geometry(&deck).expect("geometry");
            mpie_low_ground_measured(&deck, &segs)
        };
        assert!(
            measured("GW 1 21 -5.28 0 0.6 5.28 0 0.6 .001\nEX 0 1 11 0 1 0\n"),
            "a dipole"
        );
        assert!(
            measured(
                "GW 1 11 0 0 1.6 -3.7 0 0.6 .001\nGW 2 11 0 0 1.6 3.7 0 0.6 .001\nEX 0 1 1 0 1 0\n"
            ),
            "an inverted-V: one bent wire"
        );
        assert!(
            !measured("GW 1 41 -10 0 0.6 10 0 0.6 .001\nEX 0 1 11 0 1 0\nEX 0 1 31 0 1 0\n"),
            "two feeds"
        );
        assert!(
            !measured("GW 1 10 -5 0 1 0 0 1 .001\nGW 2 10 0 0 1 5 0 1 .001\nGW 3 10 0 0 1 0 5 1 .001\nEX 0 1 5 0 1 0\n"),
            "a T junction"
        );
        assert!(
            !measured("GW 1 5 0 0 1 3 0 1 .001\nGW 2 5 3 0 1 3 3 1 .001\nGW 3 5 3 3 1 0 3 1 .001\nGW 4 5 0 3 1 0 0 1 .001\nEX 0 1 3 0 1 0\n"),
            "a closed loop"
        );
        assert!(
            !measured("GW 1 21 -5.28 0 0.6 5.28 0 0.6 .001\nGW 2 21 -5.28 9 0.6 5.28 9 0.6 .001\nEX 0 1 11 0 1 0\n"),
            "two separate wires"
        );
    }

    /// The CLI expands only the first `FR` card; `fnec_py` expands them all. The
    /// validator must cover the union, so a bad frequency in a later card cannot
    /// slip through on the frontend that reads it.
    #[test]
    fn a_degenerate_frequency_in_a_later_fr_card_is_still_refused() {
        let deck = parse(
            "GW 1 21 0 0 -5.2782 0 0 5.2782 0.001\nGE 0\nFR 0 1 0 0 14.2 0\n\
             FR 0 1 0 0 -7.1 0\nEX 0 1 11 0 1.0 0.0\nEN\n",
        )
        .expect("deck parses")
        .deck;
        assert!(
            frequency_error(&deck).is_some(),
            "a bad frequency in the second FR card must be refused"
        );
    }

    #[test]
    fn an_mpie_deck_with_a_network_is_an_error_from_diagnose_not_a_warning() {
        // The severity is the whole point and nothing else pins it: the shared
        // `solve_mpie_session` refuses this deck anyway and with the identical
        // text, so downgrading this arm to a Warning is invisible through any
        // solve. What it changes is *when* the user learns — an Error is the
        // pre-solve refusal, while a Warning would let the caveat strip render it
        // and the solve proceed to fail later (FND-054).
        let (deck, segs) = deck_and_segs(
            "GW 1 41 0 0 -5.2782 0 0 5.2782 0.001\nGE 0\nTL 1 15 1 27 50.0 0.0 0 0 0 0\n\
             EX 0 1 21 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n",
        );
        let ctx = SolverContext {
            kind: SolverKind::Mpie,
            mpie_remedy: "unused on the MPIE arm",
            sommerfeld_remedy: None,
            linear_remedy: None,
            loads: RunLoads::NONE,
            hallen_basis: crate::HallenBasis::Pulse,
            ground_solver: GroundSolver::Rcm,
        };
        let diags = diagnose(&deck, &segs, &GroundModel::FreeSpace, 14.2e6, ctx);
        assert!(
            has_error(&diags),
            "a TL deck on the MPIE must be an Error, not a caveat: {diags:?}"
        );
        // An LD deck is no longer one: the MPIE stamps loads.
        let (ld_deck, ld_segs) = deck_and_segs(
            "GW 1 41 0 0 -5.2782 0 0 5.2782 0.001\nGE 0\nLD 0 1 21 21 10.0 0.0 0.0\n\
             EX 0 1 21 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n",
        );
        let ld = diagnose(&ld_deck, &ld_segs, &GroundModel::FreeSpace, 14.2e6, ctx);
        assert!(!has_error(&ld), "an LD deck must solve on the MPIE: {ld:?}");
        // ...and on Hallén the TL deck is fine, so this is the solver's limit.
        let hallen = diagnose(
            &deck,
            &segs,
            &GroundModel::FreeSpace,
            14.2e6,
            SolverContext::cli_hallen(crate::HallenBasis::Pulse),
        );
        assert!(!has_error(&hallen), "the TL deck must solve on Hallén");
    }

    /// A radius change the Hallén solve leaves unmodelled is a caveat on Hallén,
    /// which every frontend shows through `diagnose`, and nothing on the MPIE,
    /// which models it (FND-252, PH10-CHK-003): a `GC` taper, and a step beside a
    /// run one segment long, which the section graph refuses. `build_geometry` splits
    /// both (FND-504), so that is the deck's own segments; a step the graph
    /// takes is no caveat. Separate wires of different radius are no step, and the
    /// cluster rule is the section graph's: ends 2 µm apart do not join.
    #[test]
    fn a_radius_change_hallen_cannot_model_is_a_hallen_caveat_only() {
        let feed = "GE 0\nEX 0 1 10 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let count = |text: &str, own: bool, kind| {
            let deck = parse(&format!("{text}{feed}")).expect("parses").deck;
            let segs = match own {
                true => crate::build_deck_geometry(&deck),
                false => crate::build_geometry(&deck),
            }
            .expect("geometry");
            let ctx = SolverContext {
                kind,
                ..SolverContext::cli_hallen(crate::HallenBasis::Pulse)
            };
            diagnose(&deck, &segs, &GroundModel::FreeSpace, 14.2e6, ctx)
                .into_iter()
                .filter(|d| d.message.contains("FND-252"))
                .count()
        };
        let taper = "GW 1 21 0 0 -2.5 0 0 2.5 0\nGC 0 0 1 0.0005 0.002\n";
        let one_segment_run = "GW 1 20 0 0 -2.5 0 0 0 0.002\nGW 3 1 0 0 0 0 0 0.1 0.001\n\
                               GW 2 20 0 0 0.1 0 0 2.5 0.0005\n";
        let joined = "GW 1 20 0 0 -2.5 0 0 0 0.002\nGW 2 21 0 0 0 0 0 2.5 0.0005\n";
        let apart = "GW 1 20 0 0 -2.5 0 0 0 0.002\nGW 2 21 0 0 2e-6 0 0 2.5 0.0005\n";
        let unsplit = format!("{joined}{}", crate::unsplit_runs::STUB_STEP);
        for (text, own) in [(taper, true), (one_segment_run, true), (&unsplit, false)] {
            assert_eq!(count(text, own, SolverKind::Hallen), 1, "{text}");
            assert_eq!(count(text, own, SolverKind::Mpie), 0, "{text}");
        }
        for text in [taper, one_segment_run, joined, apart] {
            assert_eq!(count(text, false, SolverKind::Hallen), 0, "{text}");
            let (deck, segs) = deck_and_segs(&format!("{text}{feed}"));
            assert_eq!(radius_step_warning(&deck, &segs, None), None, "{text}");
        }
    }

    /// FND-278: the FND-270 dipole, two halves of 10 segments, the upper tilted by
    /// `t` radians, with `cards` after `GE`.
    fn two_halves(t: f64, cards: &str) -> String {
        let (x, z) = (2.64 * t.sin(), 2.64 * t.cos());
        format!(
            "GW 1 10 0 0 -2.64 0 0 0 .001\nGW 2 10 0 0 0 {x:.12} 0 {z:.12} .001\nGE 0\n\
             {cards}FR 0 1 0 0 28.4 0\nEN\n"
        )
    }

    /// FND-278: gaps either side of a real bend are a Hallén caveat through
    /// `diagnose`, the producer the GUI and the bindings read, naming the MPIE;
    /// not on the MPIE, not at a vanishing bend, not with the gap on one side
    /// only, and a sweep carries it once. The remedy is dropped where the MPIE
    /// refuses the deck (a feed at a free end, FND-276).
    #[test]
    fn gaps_either_side_of_a_real_bend_are_a_hallen_caveat_naming_the_mpie() {
        let both = "LD 4 2 1 1 0 1000\nEX 0 1 10 0 1 0\n";
        let caveats = |text: &str, kind| -> Vec<String> {
            let (deck, segs) = deck_and_segs(text);
            let ctx = SolverContext {
                kind,
                ..SolverContext::cli_hallen(crate::HallenBasis::Pulse)
            };
            diagnose(&deck, &segs, &GroundModel::FreeSpace, 28.4e6, ctx)
                .into_iter()
                .filter(|d| d.message.contains("FND-278"))
                .map(|d| d.message)
                .collect()
        };
        let bent = caveats(&two_halves(1.0, both), SolverKind::Hallen);
        assert_eq!(bent.len(), 1, "{bent:?}");
        assert!(bent[0].contains("57.3° bend"), "{}", bent[0]);
        assert!(
            bent[0].ends_with("re-run with `--solver mpie`, which models the corner"),
            "{}",
            bent[0]
        );
        assert!(bent[0].contains("drops the jump"), "{}", bent[0]);
        assert_eq!(
            caveats(&two_halves(1.0, both), SolverKind::Mpie),
            Vec::<String>::new()
        );
        for (why, text) in [
            ("vanishing bend", two_halves(2e-4, both)),
            ("straight", two_halves(0.0, both)),
            (
                "load alone",
                two_halves(1.0, "LD 4 2 1 1 0 1000\nEX 0 1 5 0 1 0\n"),
            ),
            ("feed alone", two_halves(1.0, "EX 0 1 10 0 1 0\n")),
            (
                "uniform wire loss is no gap",
                two_halves(1.0, "LD 5 1 0 0 5.8e7\nLD 5 2 0 0 5.8e7\nEX 0 1 10 0 1 0\n"),
            ),
        ] {
            assert_eq!(
                caveats(&text, SolverKind::Hallen),
                Vec::<String>::new(),
                "{why}"
            );
        }
        // A port is a gap too: a shunt network on the load's far side, fed far.
        let port = caveats(
            &two_halves(
                1.0,
                "NT 1 10 1 10 0.002 0.004 0 0 0.002 0.004\nLD 4 2 1 1 0 1000\nEX 0 1 5 0 1 0\n",
            ),
            SolverKind::Hallen,
        );
        assert_eq!(port.len(), 1, "{port:?}");
        // The swept producer carries it once, from the lowest frequency.
        let (deck, segs) = deck_and_segs(&two_halves(1.0, both));
        let swept = hallen_geometry_caveats_swept(
            &deck,
            &segs,
            &[],
            &GroundModel::FreeSpace,
            &[30e6, 28.4e6, 29e6],
            false,
            SolverContext::cli_hallen(crate::HallenBasis::Pulse).remedies(),
            crate::HallenBasis::Pulse,
        );
        assert_eq!(
            swept.iter().filter(|w| w.contains("FND-278")).count(),
            1,
            "{swept:?}"
        );
        // Fed at the free end the MPIE refuses the deck (FND-228): no remedy.
        let end = caveats(
            &two_halves(
                1.0,
                "LD 4 2 1 1 0 1000\nLD 4 1 10 10 50 0\nEX 0 1 1 0 1 0\n",
            ),
            SolverKind::Hallen,
        );
        assert_eq!(end.len(), 1, "{end:?}");
        assert!(!end[0].contains("--solver mpie"), "{}", end[0]);
    }

    /// FND-274: the dipole with a parallel wire along its upper half (FND-250's
    /// deck), `d` metres off its axis, `n1` and `n2` segments.
    fn alongside(d: f64, n1: u32, n2: u32) -> String {
        format!(
            "GW 1 {n1} 0 0 -2.64 0 0 2.64 .001\nGW 2 {n2} {d} 0 0 {d} 0 3.5 .001\nGE 0\n\
             EX 0 1 {} 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n",
            n1 / 2 + 1
        )
    }

    /// The two lists a deck gets about close wires: every solver's, and the pulse
    /// matrix's, at one point and swept, which must say the same.
    fn close_lines(deck: &str, basis: crate::HallenBasis) -> (Vec<String>, Vec<String>) {
        let (deck, segs) = deck_and_segs(deck);
        let ground = crate::geometry::ground_model_from_deck(&deck);
        let remedies = SolverContext::cli_hallen(basis).remedies();
        let close = |v: Vec<String>| -> Vec<String> {
            v.into_iter()
                .filter(|w| w.contains("FND-274") || w.contains("FND-532"))
                .collect()
        };
        let one = close(hallen_geometry_caveats(
            &deck,
            &segs,
            &[],
            &ground,
            28.4e6,
            false,
            remedies,
            basis,
        ));
        let swept = close(hallen_geometry_caveats_swept(
            &deck,
            &segs,
            &[],
            &ground,
            &[28.4e6],
            false,
            remedies,
            basis,
        ));
        assert_eq!(one, swept);
        let neutral = solver_neutral_warnings(&deck, &segs, RunFrequencies::Deck);
        (close(neutral), one)
    }

    use crate::HallenBasis::{Linear, Pulse};

    /// The unjoined-touch line of a deck of these cards, fed on tag 1 segment 3.
    fn touch_line(cards: &str) -> Option<String> {
        let (deck, segs) = deck_and_segs(&format!(
            "CE\n{cards}GE 0\nEX 0 1 3 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n"
        ));
        let all = solver_neutral_warnings(&deck, &segs, RunFrequencies::Deck);
        let mut lines = all.into_iter().filter(|w| w.contains("FND-534"));
        let line = lines.next();
        assert_eq!(lines.next(), None, "said once");
        line
    }

    /// FND-534: wires nearer than their radii with no joint there, whatever their tags.
    #[test]
    fn wires_closer_than_their_radii_without_a_joint_are_named() {
        const BAR: &str = "GW 1 21 -2.5 0 0 2.5 0 0 .001\n";
        let node = -2.5 + 5.0 / 21.0 * 13.0;
        let cross =
            |g: f64, tag: u32| format!("{BAR}GW {tag} 11 0.1 -1.03 {g} 0.8 1.31 {g} .001\n");
        let stem =
            |x: f64, y: f64, z: f64| format!("{BAR}GW 2 11 {x} {y} {z} {x} {} {z} .001\n", y + 1.3);
        let gap = |g: f64| {
            format!(
                "GW 1 13 -2.5 0 0 {node} 0 0 .001\nGW 2 8 {} 0 0 2.5 0 0 .001\n",
                node + g
            )
        };
        let turned = |g: f64| {
            format!(
                "GW 2 8 {} 0 0 2.5 0 0 .001\nGW 1 13 -2.5 0 0 {node} 0 0 .001\n",
                node + g
            )
        };
        let mast = |x: f64| {
            format!(
                "GW 1 20 0 0 -5 0 0 5 .05\nGW 2 21 {x} 0 2.6 {} 0 2.6 .001\n",
                x + 5.3
            )
        };
        // One wire's cards, bent back on itself: joined, but two metres of wire away.
        let hairpin =
            "GW 1 20 0 0 0 2 0 0 .001\nGW 1 4 2 0 0 2 0 .4 .001\nGW 1 20 2 0 .4 0 0 .0015 .001\n";
        for (what, cards, want) in [
            ("crossing, half the radii", cross(0.001, 2), true),
            ("crossing, just under", cross(0.00198, 2), true),
            ("crossing, just over", cross(0.00202, 2), false),
            ("crossing on one tag", cross(0.001, 1), true),
            ("an end inside a segment", stem(0.05, 0.0, 0.0), true),
            ("an end on a node", stem(node, 0.0, 0.0), false),
            ("an end beside a node", stem(node, 0.0, 0.0003), true),
            ("an end short of the wire", stem(node, 0.0019, 0.0), true),
            ("an end clear of the wire", stem(node, 0.0021, 0.0), false),
            ("in line, 1 mm apart", gap(0.001), true),
            ("the same, cards turned", turned(0.001), true),
            ("in line, 3 mm apart", gap(0.003), false),
            ("on a mast's surface", mast(0.0505), true),
            ("clear of the mast", mast(0.052), false),
            ("a hairpin's legs", hairpin.into(), true),
        ] {
            assert_eq!(touch_line(&cards).is_some(), want, "{what}: {cards}");
        }
        let line = touch_line(&stem(node, 0.0, 0.0003)).unwrap();
        // The stem's end is a third of its first segment: named as the deck names it.
        assert!(
            line.contains("tag 1 segment 13 and tag 2 segment 1 "),
            "{line}"
        );
        assert!(line.contains("come within 3.000e-4 m"), "{line}");
        assert!(line.contains("at (0.5952, 0.0000, 0.0001) m"), "{line}");
        assert!(
            line.ends_with("; 1 other pair of segments is as close"),
            "{line}"
        );
    }

    /// FND-589: a coil with close turns has one line, the same on both solvers' meshes, and
    /// the distance in it is the next turn's however the sides of the turns lie to each
    /// other: 18.5 sides a turn (the next turn's are 10° off parallel), 20, 6.5, two turns,
    /// a cone, scaled, copied. Turns three diameters apart, an open helix and less than a
    /// turn have none.
    #[test]
    fn close_turns_of_a_coil_have_their_own_line() {
        let lines = |card: &str| {
            let text = format!("CE\n{card}\nGE 0\nEX 0 1 5 0 1 0\nFR 0 1 0 0 14 0\nEN\n");
            let deck = nec_parser::parse(&text).unwrap().deck;
            [
                crate::geometry::build_geometry(&deck).unwrap(),
                crate::geometry::build_deck_geometry(&deck).unwrap(),
            ]
            .map(|segs| {
                let mut all = solver_neutral_warnings(&deck, &segs, RunFrequencies::Deck);
                all.retain(|w| w.contains("FND-589") || w.contains("crowd"));
                all
            })
        };
        for (card, d) in [
            ("GH 1 185 .0012 .012 .01 .01 .01 .01 .0005", "1.2"),
            ("GH 1 200 .002 .02 .01 .01 .01 .01 .0005", "2.0"),
            ("GH 1 200 .002 -.02 .01 .01 .01 .01 .0005", "2.0"),
            ("GH 1 65 .002 .02 .01 .01 .01 .01 .0005", "2.0"),
            ("GH 1 37 .0016 .0032 .01 .01 .01 .01 .0005", "1.6"),
            ("GH 7 400 .002 .02 .01 .01 .025 .025 .0005", "2.5"),
            ("GH 1 200 .002 .02 .01 .01 .01 .01 .0005\nGS 0 0 2", "2.0"),
            (
                "GH 1 99 .0016 .016 .01 .01 .01 .01 .0005\nGM 1 1 0 0 0 1 0 0 0",
                "1.6",
            ),
            (
                "GH 1 99 .0025 .02 .01 .01 .01 .01 .0005\nGM 0 0 0 0 0 1 0 0 0\n\
                 GH 2 99 .0016 .016 .01 .01 .01 .01 .0005",
                "1.6",
            ),
        ] {
            let want = format!(" are {d} wire diameters apart");
            for all in lines(card) {
                assert_eq!(all.len(), 1, "{card}: {all:?}");
                assert!(all[0].contains(&want), "{card}: {all:?}");
            }
        }
        for card in [
            "GH 1 200 .0031 .031 .01 .01 .01 .01 .0005",
            "GH 1 48 .1 .4 .1 .1 .1 .1 .0005",
            "GH 1 20 .002 .0009 .01 .01 .01 .01 .0005",
            "GA 1 36 .5 0 360 .001",
        ] {
            assert_eq!(lines(card), [const { Vec::<String>::new() }; 2], "{card}");
        }
    }

    /// FND-587: a coil's own turns do not get the line on crowding, which speaks of opposite
    /// currents, on either solver's mesh; two wires of the same deck do, on both.
    #[test]
    fn a_coils_own_turns_do_not_crowd() {
        let crowded = |beside: &str| {
            let text = format!(
                "CE\nGH 1 200 .002 .04 .01 .01 .01 .01 .0005\n{beside}GE 0\nEX 0 1 90 0 1 0\n\
                 FR 0 1 0 0 14 0\nEN\n"
            );
            let deck = nec_parser::parse(&text).unwrap().deck;
            [
                crate::geometry::build_geometry(&deck).unwrap(),
                crate::geometry::build_deck_geometry(&deck).unwrap(),
            ]
            .map(|segs| {
                solver_neutral_warnings(&deck, &segs, RunFrequencies::Deck)
                    .iter()
                    .any(|w| w.contains("crowd"))
            })
        };
        assert_eq!(crowded(""), [false, false]);
        let pair = "GW 2 5 1 0 0 1 0 1 .001\nGW 3 5 1.004 0 0 1.004 0 1 .001\n";
        assert_eq!(crowded(pair), [true, true]);
    }

    /// FND-534: a coil's turns that touch are one wire's, an exact crossing is refused and
    /// carries no second line, and a pair inside the radii is not also called crowded.
    #[test]
    fn touching_is_said_of_one_wire_and_in_place_of_the_other_lines() {
        let coil = |pitch: f64| {
            let text = format!(
                "CE\nGH 1 26 {pitch} {} .05 .05 .05 .05 .001\nGE 0\nEX 0 1 3 0 1 0\n\
                 FR 0 1 0 0 28.4 0\nEN\n",
                4.0 * pitch
            );
            let deck = nec_parser::parse(&text).unwrap().deck;
            unjoined_touch_warning(&crate::geometry::build_deck_geometry(&deck).unwrap())
        };
        assert!(coil(0.0019).is_some());
        assert_eq!(coil(0.0025), None);

        // One segment over the middle one of eleven, from `y` = `a` to `b` at height `z`.
        let over = |a: f64, b: f64, z: f64| {
            format!("GW 1 11 -2.5 0 0 2.5 0 0 .001\nGW 2 1 -.2 {a} {z} .2 {b} {z} .001\n")
        };
        let lines = |cards: &str| {
            let text = format!("CE\n{cards}GE 0\nEX 0 1 3 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n");
            let deck = nec_parser::parse(&text).unwrap().deck;
            let segs = crate::geometry::build_deck_geometry(&deck).unwrap();
            let said = unjoined_touch_warning(&segs)
                .into_iter()
                .chain(current_crowding_warning(&segs, &GroundModel::FreeSpace))
                .collect::<Vec<_>>();
            (segment_intersection_error(&segs).is_some(), said)
        };
        assert_eq!(lines(&over(-0.3, 0.3, 0.0)), (true, Vec::new()));
        // Nearly parallel, apart by 1.5 mm at one end, then by 2.1 mm.
        for (z, word) in [(0.0015, "FND-534"), (0.0021, "crowd")] {
            let (refused, said) = lines(&over(0.0, 0.006, z));
            assert!(!refused);
            assert_eq!(said.len(), 1, "{said:?}");
            assert!(said[0].contains(word), "{said:?}");
        }
    }

    fn neutral_lines(cards: &str) -> Vec<String> {
        let (deck, segs) = deck_and_segs(&format!("CE\n{cards}FR 0 1 0 0 29.9 0\nEN\n"));
        solver_neutral_warnings(&deck, &segs, RunFrequencies::Deck)
    }

    fn low_line(cards: &str) -> Option<String> {
        let all = neutral_lines(cards);
        let mut lines = all.into_iter().filter(|w| w.contains("FND-539"));
        let line = lines.next();
        assert_eq!(lines.next(), None, "said once");
        line
    }

    /// FND-539: an end over a ground, nearer than its radius and not joined to it.
    #[test]
    fn a_wire_end_just_above_the_ground_is_named() {
        let up = |h: f64, tail: &str| {
            format!(
                "GW 1 21 0 0 {h} 0 0 {} .001\n{tail}\nEX 0 1 8 0 1 0\n",
                h + 2.5
            )
        };
        const PEC: &str = "GE 1\nGN 1";
        // The contact band is 0.119 mm: a thousandth of the deck's segment, not of the
        // third that a free end is solved in.
        for (h, want) in [
            (0.0, false),
            (1e-4, false),
            (1.3e-4, true),
            (5e-4, true),
            (0.001, false),
            (0.002, false),
        ] {
            assert_eq!(low_line(&up(h, PEC)).is_some(), want, "{h}");
        }
        let line = low_line(&up(5e-4, PEC)).unwrap();
        for part in [
            "tag 1 segment 1 ends 5.000e-4 m above the ground plane",
            "less than its radius (1.000e-3 m)",
            "(1.190e-4 m) is on the ground",
            "put that end at z = 0, which the Hallén solvers take",
            "raise it more than 1.000e-3 m",
        ] {
            assert!(line.contains(part), "{part}: {line}");
        }
        for ge in [0, -1] {
            let line = low_line(&up(5e-4, &format!("GE {ge}\nGN 1"))).unwrap();
            assert!(line.contains(&format!("set `GE 1` (it is {ge})")), "{line}");
        }
        for gn in ["GN 0 0 0 0 13 .005", "GN 2 0 0 0 13 .005"] {
            let line = low_line(&up(5e-4, &format!("GE 1\n{gn}"))).unwrap();
            assert!(
                line.contains("finite ground is refused here") && !line.contains("z = 0"),
                "{line}"
            );
        }
        assert_eq!(low_line(&up(5e-4, "GE 0")), None, "no ground");

        // Two wires joined half a millimetre up, and the same corner on the plane.
        let corner = |h: f64| {
            format!(
                "GW 1 21 0 0 {h} 0 0 2.5 .001\nGW 2 21 0 0 {h} 1.5 0 1.5 .001\n{PEC}\nEX 0 1 8 0 1 0\n"
            )
        };
        let line = low_line(&corner(5e-4)).unwrap();
        assert!(line.ends_with("; 1 other segment is as low"), "{line}");
        assert_eq!(low_line(&corner(0.0)), None);
        // Drawn downward: the low end is the wire's last.
        let down = format!("GW 1 21 0 0 2.5 0 0 5e-4 .001\n{PEC}\nEX 0 1 8 0 1 0\n");
        let line = low_line(&down).unwrap();
        assert!(line.starts_with("tag 1 segment 21 ends"), "{line}");
        // Joined to the ground, but only by way of the top: its far end hangs low.
        let hoop = format!(
            "GW 1 21 0 0 0 0 0 2 .001\nGW 2 21 0 0 2 1 0 2 .001\n\
             GW 3 21 1 0 2 1 0 5e-4 .001\n{PEC}\nEX 0 1 8 0 1 0\n"
        );
        let line = low_line(&hoop).unwrap();
        assert!(line.starts_with("tag 3 segment 21 ends"), "{line}");
        // The lowest in its own radii comes first, whatever the order of the cards.
        let two = format!(
            "GW 1 21 0 0 .0009 0 0 2.5 .001\nGW 2 21 1 0 .002 1 0 2.5 .01\n{PEC}\nEX 0 1 8 0 1 0\n"
        );
        let line = low_line(&two).unwrap();
        assert!(line.starts_with("tag 2 segment 1 ends"), "{line}");
    }

    /// FND-539: a conductor that leaves a contact and stays low for a while is joined to
    /// the ground, at every mesh and written in any number of cards.
    #[test]
    fn a_wire_that_rises_slowly_from_the_ground_is_not_named_as_low() {
        const TAIL: &str = "GE 1\nGN 1\nEX 0 1 8 0 1 0\n";
        for deg in [2.0_f64, 10.0] {
            let (s, c) = deg.to_radians().sin_cos();
            for n in [11, 41, 161] {
                let (x, z) = (2.5 * c, 2.5 * s);
                let up = format!("GW 1 {n} 0 0 0 {x} 0 {z} .0125\n{TAIL}");
                assert_eq!(low_line(&up), None, "{deg} {n}");
                let down = format!("GW 1 {n} {x} 0 {z} 0 0 0 .0125\n{TAIL}");
                assert_eq!(low_line(&down), None, "{deg} {n}, drawn downward");
                // The same wire half a millimetre up is on the ground nowhere.
                let off = format!("GW 1 {n} 0 0 .0005 {x} 0 {} .0125\n{TAIL}", z + 0.0005);
                let named = low_line(&off).is_some();
                assert_eq!(named, 0.0005 > 0.001 * 2.5 / f64::from(n), "{deg} {n}, off");
            }
            let cards: String = (0..40)
                .map(|k| {
                    let at = |k: i32| (0.0625 * f64::from(k) * c, 0.0625 * f64::from(k) * s);
                    let ((a, b), (d, e)) = (at(k), at(k + 1));
                    format!("GW 1 1 {a:.4} 0 {b:.4} {d:.4} 0 {e:.4} .0125\n")
                })
                .collect();
            assert_eq!(low_line(&format!("{cards}{TAIL}")), None, "{deg}, 40 cards");
        }
    }

    /// FND-539: a level wire inside its radius of the plane gets that line, and not those of
    /// two wires side by side; joined to the ground elsewhere it keeps theirs.
    #[test]
    fn a_level_wire_in_its_radius_of_the_ground_gets_one_line() {
        let level = "GW 1 21 -2.5 0 .0004 2.5 0 .0004 .001\nGE 0\nGN 1\nEX 0 1 11 0 1 0\n";
        let said = neutral_lines(level);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].contains("lies 4.000e-4 m above") && !said[0].contains("z = 0"),
            "{}",
            said[0]
        );
        assert!(
            said[0].ends_with("; 20 other segments are as low"),
            "{}",
            said[0]
        );
        let radial = "GW 1 1 0 0 0 0 0 .0005 .0002\nGW 2 21 0 0 .0005 2.5 0 .0005 .001\n\
                      GW 3 21 0 0 .0005 0 0 2.5 .001\nGE 1\nGN 1\nEX 0 3 8 0 1 0\n";
        let said = neutral_lines(radial);
        assert!(said.iter().any(|w| w.contains("FND-274")), "{said:?}");
        assert!(!said.iter().any(|w| w.contains("FND-539")), "{said:?}");
    }

    /// FND-540: a feed, port or lumped load whose segment is inside another wire is named.
    #[test]
    fn a_feed_or_load_inside_another_wire_is_named() {
        let line = |cards: &str| {
            let (deck, segs) = deck_and_segs(&format!("CE\n{cards}FR 0 1 0 0 28.4 0\nEN\n"));
            let all = solver_neutral_warnings(&deck, &segs, RunFrequencies::Deck);
            let mut lines = all.into_iter().filter(|w| w.contains("FND-540"));
            let line = lines.next();
            assert_eq!(lines.next(), None, "said once");
            line
        };
        let (s, c) = 3.0_f64.to_radians().sin_cos();
        let vee = format!(
            "GW 1 99 0 0 0 2.5 0 0 .0125\nGW 2 99 0 0 0 {} 0 {} .0125\nGE 0\n",
            2.5 * c,
            2.5 * s
        );
        let leg = format!("GW 1 99 0 0 0 {} 0 {} .0125\n", 2.5 * c, 2.5 * s);
        let off = "GW 1 20 0 0 0 0 0 10 .05\nGW 2 100 0 0 10 2.5 0 10 .001\nGE 0\n";
        let step = "GW 1 20 0 0 0 0 0 10 .05\nGW 2 100 0 0 10 0 0 12.5 .001\nGE 0\n";
        let elbow = "GW 1 100 0 0 0 0 0 2 .05\nGW 2 100 0 0 2 2 0 2 .05\nGE 0\n";
        let feed = |t: u32, k: u32| format!("EX 0 {t} {k} 0 1 0\n");
        let far = feed(1, 50);
        for (what, cards, want) in [
            ("the feed beside the joint", vee.clone() + &feed(1, 1), true),
            ("a feed outside", vee.clone() + &feed(1, 21), false),
            ("the last inside", vee.clone() + &feed(1, 9), true),
            ("the first outside", vee.clone() + &feed(1, 10), false),
            ("a load", format!("{vee}LD 4 2 1 1 50 0\n{far}"), true),
            (
                "a load outside",
                format!("{vee}LD 4 2 30 30 50 0\n{far}"),
                false,
            ),
            (
                "the wire's own loss",
                format!("{vee}LD 5 0 0 0 5.8E7\n{far}"),
                false,
            ),
            (
                "the loss of one segment",
                format!("{vee}LD 5 2 1 1 5.8E7\n{far}"),
                false,
            ),
            (
                "a load in three parts",
                format!("{vee}LD 4 2 1 3 16.67 0\n{far}"),
                true,
            ),
            (
                "the thick wire beside a thin leg",
                vee.replace(".0125\nGE", ".001\nGE") + &feed(1, 2),
                true,
            ),
            (
                "the same, clear of it",
                vee.replace(".0125\nGE", ".001\nGE") + &feed(1, 21),
                false,
            ),
            (
                "a wire beside its image",
                format!("{leg}GE 1\nGN 1\n{}", feed(1, 1)),
                true,
            ),
            (
                "the same over nothing",
                format!("{leg}GE 0\n{}", feed(1, 1)),
                false,
            ),
            (
                "a vertical on its image",
                format!("GW 1 50 0 0 0 0 0 2.5 .02\nGE 1\nGN 1\n{}", feed(1, 1)),
                false,
            ),
            (
                "a loss over a stretch",
                format!("{vee}LD 2 2 1 40 5 0 0\n{far}"),
                false,
            ),
            (
                "a network port",
                format!("{vee}{far}TL 1 50 2 1 50 1 0 0 0 0\n"),
                true,
            ),
            (
                "a thin wire square off a mast",
                off.to_owned() + &feed(2, 1),
                true,
            ),
            ("the same, clear of it", off.to_owned() + &feed(2, 3), false),
            // Its own wire, thicker or not, is no other wire; nor is one it goes on from.
            (
                "a radius step in line",
                step.to_owned() + &feed(2, 1),
                false,
            ),
            (
                "a fat wire in short pieces",
                elbow.to_owned() + &feed(1, 50),
                false,
            ),
            ("beside its elbow", elbow.to_owned() + &feed(1, 100), true),
        ] {
            assert_eq!(line(&cards).is_some(), want, "{what}");
        }
        let both = line(&format!("{vee}LD 4 2 1 1 50 0\n{}", feed(1, 2))).unwrap();
        assert!(
            both.contains("the feedpoint on tag 1 segment 2 is inside the metal of another wire"),
            "{both}"
        );
        assert!(both.contains("starts at tag 2 segment 1 ("), "{both}");
        assert!(both.ends_with("; 1 other segment with a feed, port or load lies so"));
    }

    /// FND-534: conductors joined close by are nearer than their radii as a matter of
    /// course and carry no such line.
    #[test]
    fn wires_joined_nearby_are_not_named_as_touching() {
        let mut quiet: Vec<(String, String)> = Vec::new();
        let r = 0.05;
        for l in [0.5, 1.0, 2.0] {
            let n = |len: f64| (len / (l * r)) as u32;
            let mast = format!("GW 1 {} 0 0 0 0 0 2 {r}\n", n(2.0));
            quiet.push((format!("a straight fat wire, {l}"), mast.clone()));
            quiet.push((
                format!("a fat right angle, {l}"),
                format!("{mast}GW 2 {} 0 0 2 2 0 2 {r}\n", n(2.0)),
            ));
            quiet.push((
                format!("a fat T, {l}"),
                format!("{mast}GW 2 {} -1 0 2 1 0 2 {r}\n", 2 * n(1.0)),
            ));
        }
        quiet.push((
            "a taper".into(),
            "GW 1 20 0 0 0 0 0 5 0\nGC 0 0 .8 .02 .002\n".into(),
        ));
        quiet.push((
            "a folded dipole".into(),
            "GW 1 41 -5 0 0 5 0 0 .001\nGW 2 1 5 0 0 5 0 .02 .001\n\
             GW 3 41 5 0 .02 -5 0 .02 .001\nGW 4 1 -5 0 .02 -5 0 0 .001\n"
                .into(),
        ));
        let radials: String = (0..120)
            .map(|k| {
                let (s, c) = (3.0 * f64::from(k)).to_radians().sin_cos();
                format!("GW {} 10 0 0 0 {} {} -.5 .001\n", k + 2, 5.0 * c, 5.0 * s)
            })
            .collect();
        quiet.push((
            "120 radials".into(),
            format!("GW 1 10 0 0 0 0 0 5 .001\n{radials}"),
        ));
        // However acute the joint and fine the mesh (FND-537), drawn exactly or a little open.
        let arm = |tag: u32, n: u32, deg: f64, gap: f64, r: f64| {
            let (s, c) = deg.to_radians().sin_cos();
            format!("GW {tag} {n} 0 {gap} 0 {} 0 {} {r}\n", 2.5 * c, 2.5 * s)
        };
        for gap in [0.0, 5e-6] {
            for (deg, r) in [(20.0, 0.0125), (3.0, 0.0125), (1.0, 0.001)] {
                let vee = arm(1, 297, 0.0, 0.0, r) + &arm(2, 297, deg, gap, r);
                quiet.push((format!("a V of {deg} deg, gap {gap}"), vee));
            }
            let fan: String = (0..6)
                .map(|k| {
                    arm(
                        k + 1,
                        300,
                        5.0 * f64::from(k),
                        gap * f64::from(k % 2),
                        0.002,
                    )
                })
                .collect();
            quiet.push((format!("a fan, gap {gap}"), fan));
        }
        quiet.push((
            "an acute triangle".into(),
            "GW 1 300 0 0 0 2.5 0 0 .002\nGW 2 26 2.5 0 0 2.49 0 .218 .002\n\
             GW 3 300 2.49 0 .218 0 0 0 .002\n"
                .into(),
        ));
        for (what, cards) in quiet {
            assert_eq!(touch_line(&cards), None, "{what}");
        }
        let arc = "CE\nGA 1 40 .5 0 180 .02\nGE 0\nEX 0 1 3 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n";
        let arc = nec_parser::parse(arc).unwrap().deck;
        let arc = crate::geometry::build_deck_geometry(&arc).unwrap();
        assert_eq!(unjoined_touch_warning(&arc), None, "a fat arc");
        // The limit is the conductor between the two points, four radius sums (8 cm here):
        // a triangle whose last side ends 12 mm beside its first corner, three sides round.
        let ring = |side: f64| {
            let h = side * 0.75_f64.sqrt();
            format!(
                "GW 1 9 -1 0 0 0 0 0 .01\nGW 2 1 0 0 0 {side} 0 0 .01\n\
                 GW 3 1 {side} 0 0 {} 0 {h} .01\nGW 4 1 {} 0 {h} 0 .012 0 .01\n",
                side / 2.0,
                side / 2.0
            )
        };
        assert_eq!(touch_line(&ring(0.0255)), None);
        assert!(touch_line(&ring(0.0275)).is_some());
    }

    /// FND-534: no deck of the corpus carries the line but the one drawn so, whose top
    /// loop the dipole's tip meets in the middle of a segment.
    #[test]
    fn one_deck_of_the_corpus_has_wires_that_touch_unjoined() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
        let mut named = Vec::new();
        let mut seen = 0;
        for e in std::fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path();
            if !path.extension().is_some_and(|x| x == "nec") {
                continue;
            }
            let Ok(parsed) = nec_parser::parse(&std::fs::read_to_string(&path).unwrap()) else {
                continue;
            };
            let Ok(segs) = crate::geometry::build_geometry(&parsed.deck) else {
                continue;
            };
            seen += 1;
            if unjoined_touch_warning(&segs).is_some() {
                named.push(path.file_name().unwrap().to_string_lossy().into_owned());
            }
        }
        assert!(seen > 30, "{seen}");
        assert_eq!(named, ["dipole-loaded.nec"]);
    }

    /// Two short segments at right angles are not parallel: 1 mm ones that cross in their
    /// middles are refused as long ones are.
    #[test]
    fn short_segments_that_cross_are_refused_as_long_ones() {
        for k in [1.0, 1e-3, 1e-4] {
            let (_, segs) = deck_and_segs(&format!(
                "CE\nGW 1 3 {} 0 0 {} 0 0 {}\nGW 2 3 0 {} 0 0 {} 0 {}\nGE 0\n\
                 EX 0 1 2 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n",
                -1.4 * k,
                1.6 * k,
                0.01 * k,
                -1.4 * k,
                1.6 * k,
                0.01 * k
            ));
            assert!(segment_intersection_error(&segs).is_some(), "{k}");
        }
    }

    #[test]
    fn close_parallel_wires_carry_the_clause_that_holds() {
        // Spacing in metres, 1 mm radii, half-metre segments: (crowding, pulse).
        for (d, crowding, pulse) in [
            (0.002, true, true),
            (0.0059, true, true),
            (0.0061, false, true),
            (0.015, false, true),
            (0.1, false, false),
        ] {
            let deck = alongside(d, 11, 6);
            let (all, own) = close_lines(&deck, Pulse);
            assert_eq!(
                (all.len(), own.len()),
                (crowding.into(), pulse.into()),
                "{d}"
            );
            for w in all.iter().chain(&own) {
                assert!(w.contains("tag 1 and tag 2 run parallel"), "{w}");
            }
            assert!(all.iter().all(|w| w.contains("crowd")), "{all:?}");
            assert!(own.iter().all(|w| w.contains("eight points")), "{own:?}");
            // The linear basis resolves them: only what no solver models is said.
            let (all, own) = close_lines(&deck, Linear);
            assert_eq!((all.len(), own.len()), (crowding.into(), 0), "{d}");
        }
        // Two wires written on one tag are two wires (FND-342).
        let one_tag = alongside(0.002, 11, 6).replace("GW 2", "GW 1");
        let (all, own) = close_lines(&one_tag, Pulse);
        assert_eq!((all.len(), own.len()), (1, 1), "{all:?} {own:?}");
        // The pulse clause is judged on the longer segment: finely cut, silent.
        assert_eq!(close_lines(&alongside(0.019, 301, 201), Pulse).1.len(), 0);
    }

    /// FND-516: a wire over `GN 1` says what the pair drawn with its image says.
    #[test]
    fn a_wire_low_over_perfect_ground_is_cautioned_as_its_free_space_twin() {
        let run = "EX 0 1 6 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n";
        let wire = |t: u32, z: f64| format!("GW {t} 11 -2.5 0 {z} 2.5 0 {z} .001\n");
        for (h, crowding, pulse) in [(0.002, 1, 1), (0.02, 0, 1), (0.5, 0, 0)] {
            let over = format!("{}GE 1\nGN 1\n{run}", wire(1, h));
            let twin = format!("{}{}GE 0\n{run}", wire(1, h), wire(2, -h));
            for deck in [&over, &twin] {
                let (all, own) = close_lines(deck, Pulse);
                assert_eq!((all.len(), own.len()), (crowding, pulse), "{h}: {deck}");
            }
            let (all, own) = close_lines(&over, Pulse);
            for w in all.iter().chain(&own) {
                assert!(w.contains("wire tag 1 and its image in the ground"), "{w}");
            }
        }
        // A vertical is in line with its image, not beside it.
        let quiet = [
            "GW 1 11 0 0 0 0 0 2.5 .001\nGE 1\nGN 1\n",
            "GW 1 11 0 0 0.001 0 0 2.5 .001\nGE 1\nGN 1\n",
        ];
        for cards in quiet {
            let (all, own) = close_lines(&format!("{cards}{run}"), Pulse);
            assert!(all.is_empty() && own.is_empty(), "{all:?} {own:?}");
        }
        // Real ground has caveats of its own: no image is judged.
        let lossy = format!("{}GE 1\nGN 2 0 0 0 13 0.005\n{run}", wire(1, 0.02));
        assert!(close_lines(&lossy, Pulse).1.is_empty());
    }

    /// FND-532: a wire that crosses beside another is said in the pulse basis, wherever
    /// along the segments they are nearest, and nowhere else.
    #[test]
    fn a_close_crossing_is_cautioned_in_the_pulse_basis() {
        // Wire 1 along x in half-metre segments; wire 2 `n2` of them, from `a` to `b`.
        let deck = |n2: u32, a: [f64; 3], b: [f64; 3], tag: u32| {
            format!(
                "GW 1 20 -5 0 0 5 0 0 .001\nGW {tag} {n2} {} {} {} {} {} {} .001\nGE 0\n\
                 EX 0 1 8 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n",
                a[0], a[1], a[2], b[0], b[1], b[2]
            )
        };
        let count = |d: &str, basis| {
            let (all, own) = close_lines(d, basis);
            assert!(all.is_empty(), "{all:?}");
            own.iter().filter(|w| w.contains("FND-532")).count()
        };
        let g = 0.003;
        let (s, c) = 5.0_f64.to_radians().sin_cos();
        for (what, d, want) in [
            ("inside both", deck(21, [0.2, -5.0, g], [0.2, 5.0, g], 2), 1),
            (
                "on a node of 2",
                deck(20, [0.2, -5.0, g], [0.2, 5.0, g], 2),
                1,
            ),
            (
                "on nodes of both",
                deck(20, [0.0, -5.0, g], [0.0, 5.0, g], 2),
                1,
            ),
            ("on one tag", deck(20, [0.0, -5.0, g], [0.0, 5.0, g], 1), 1),
            (
                "at 5 degrees",
                deck(
                    21,
                    [0.2 - 5.0 * c, -5.0 * s, g],
                    [0.2 + 5.0 * c, 5.0 * s, g],
                    2,
                ),
                1,
            ),
            (
                "just inside",
                deck(20, [0.2, -5.0, 0.024], [0.2, 5.0, 0.024], 2),
                1,
            ),
            (
                "just outside",
                deck(20, [0.2, -5.0, 0.026], [0.2, 5.0, 0.026], 2),
                0,
            ),
            // A wire that ends beside the other, and one that ends beside its end.
            (
                "a free end over it",
                deck(10, [0.2, 0.0, g], [0.2, 5.0, g], 2),
                0,
            ),
            ("a free end", deck(10, [0.2, g, 0.0], [0.2, 5.0, 0.0], 2), 0),
            (
                "tip to tip",
                deck(10, [5.0 + g, 0.0, 0.0], [5.0 + g, 5.0, 0.0], 2),
                0,
            ),
            // Joined at the end: a corner, not a crossing.
            ("a corner", deck(10, [5.0, 0.0, 0.0], [5.0, 5.0, 0.0], 2), 0),
        ] {
            assert_eq!(count(&d, Pulse), want, "{what}");
            assert_eq!(count(&d, Linear), 0, "{what}");
        }
    }

    /// The narrow-joint line of a deck in a basis, at one point and swept alike.
    fn narrow_line(cards: &str, basis: crate::HallenBasis) -> Option<String> {
        let (deck, segs) = deck_and_segs(&format!("CE\n{cards}FR 0 1 0 0 29.9 0\nEN\n"));
        let ground = crate::geometry::ground_model_from_deck(&deck);
        let remedies = SolverContext::cli_hallen(basis).remedies();
        let own = |v: Vec<String>| {
            let mut v = v.into_iter().filter(|w| w.contains("FND-541"));
            let line = v.next();
            assert_eq!(v.next(), None, "said once");
            line
        };
        let f = 29.9e6;
        let one = own(hallen_geometry_caveats(
            &deck,
            &segs,
            &[],
            &ground,
            f,
            false,
            remedies,
            basis,
        ));
        let swept = own(hallen_geometry_caveats_swept(
            &deck,
            &segs,
            &[],
            &ground,
            &[f],
            false,
            remedies,
            basis,
        ));
        assert_eq!(one, swept);
        one
    }

    /// FND-541: a V of 2.5 m legs at `angle`, the legs in `n1` and `n2` pieces, with `ex`.
    fn vee(angle: f64, n1: u32, n2: u32, ex: &str) -> String {
        let (s, c) = angle.to_radians().sin_cos();
        format!(
            "GW 1 {n1} 0 0 2.5 0 0 0 .001\nGW 2 {n2} 0 0 0 {:.9} 0 {:.9} .001\nGE 0\n{ex}\n",
            2.5 * s,
            2.5 * c
        )
    }

    /// FND-541: legs in equal pieces are named with a feed, port or load at the joint only,
    /// legs in unequal pieces wherever it is, up to an angle that grows with the ratio.
    #[test]
    fn a_narrow_joint_is_named_in_the_pulse_basis() {
        let fed = |k: u32| format!("EX 0 2 {k} 0 1 0");
        let load = "LD 0 1 33 33 50 0 0\nEX 0 2 17 0 1 0";
        let port = "NT 1 33 2 25 0 0 0 .02 0 0\nEX 0 2 25 0 1 0";
        for (what, deck, want) in [
            ("3 degrees, fed at it", vee(3.0, 33, 33, &fed(1)), true),
            ("fed on the second", vee(3.1, 33, 33, &fed(2)), false),
            ("under 3, on the fifth", vee(2.9, 33, 33, &fed(5)), true),
            ("under 3, on the sixth", vee(2.9, 33, 33, &fed(6)), false),
            ("just inside", vee(7.9, 33, 33, &fed(1)), true),
            ("just outside", vee(8.1, 33, 33, &fed(1)), false),
            ("a load at it", vee(5.0, 33, 33, load), true),
            ("a port at it", vee(5.0, 33, 33, port), true),
            ("unequal, fed far off", vee(5.0, 20, 100, &fed(60)), true),
            ("unequal, just inside", vee(17.7, 20, 100, &fed(3)), true),
            ("unequal, just outside", vee(18.1, 20, 100, &fed(3)), false),
        ] {
            assert_eq!(narrow_line(&deck, Pulse).is_some(), want, "{what}");
            assert_eq!(narrow_line(&deck, Linear), None, "{what}");
        }
        assert_eq!(
            narrow_line(&vee(3.0, 33, 33, &fed(1)), Pulse).unwrap(),
            "tag 1 segment 33 and tag 2 segment 1 meet at 3.0 degrees, with the feedpoint on \
             tag 2 segment 1 beside the joint: the pulse basis can be off by several percent \
             at such a joint, and by tens of percent or more where the angle is a few degrees \
             (FND-541); re-run with `--hallen-basis linear`"
        );
        assert!(narrow_line(&vee(5.0, 20, 100, &fed(60)), Pulse)
            .unwrap()
            .starts_with(
                "tag 1 segment 20 and tag 2 segment 1 meet at 5.0 degrees and differ 5.0 \
                 times in length: the pulse"
            ));
    }

    /// FND-541: a wire sloping up from perfect ground makes a joint of twice its slope with
    /// its image; a joint above the ground is not counted again in the image.
    #[test]
    fn a_narrow_joint_with_the_ground_image_is_named_once() {
        let slope = |deg: f64| {
            let (s, c) = deg.to_radians().sin_cos();
            format!(
                "GW 1 33 0 0 0 {:.9} 0 {:.9} .001\nGE 1\nGN 1\nEX 0 1 1 0 1 0\n",
                2.5 * c,
                2.5 * s
            )
        };
        let line = narrow_line(&slope(3.0), Pulse).unwrap();
        assert!(
            line.starts_with(
                "tag 1 segment 1 and the image of tag 1 segment 1 meet at 6.0 degrees, with \
                 the feedpoint on tag 1 segment 1 beside the joint: "
            ),
            "{line}"
        );
        assert_eq!(narrow_line(&slope(4.1), Pulse), None);
        let above = "GW 1 11 0 0 0 0 0 1 .001\nGW 2 11 0 0 1 2 0 1 .001\n\
                     GW 3 33 0 0 1 2 0 1.1 .001\nGE 1\nGN 1\nEX 0 1 1 0 1 0\n";
        let line = narrow_line(above, Pulse).unwrap();
        assert!(!line.contains("other joint"), "{line}");
        assert!(!line.contains("image"), "{line}");
    }

    #[test]
    fn wires_that_are_not_close_carry_no_caveat() {
        for deck in [
            // Two Yagi-like elements 2 m apart.
            "GW 1 21 0 0 -2.64 0 0 2.64 .001\nGW 2 21 2 0 -2.5 2 0 2.5 .001\nGE 0\n\
             EX 0 1 11 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n",
            // A wire across the dipole's end, 2 cm off it: 0.08 of a segment.
            "GW 1 21 0 0 -2.64 0 0 2.64 .001\nGW 2 5 -0.5 0.02 2 0.5 0.02 2 .001\nGE 0\n\
             EX 0 1 11 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n",
            // A collinear chain split over GW cards: one conductor, end to end.
            "GW 1 10 0 0 -2.64 0 0 0 .001\nGW 2 10 0 0 0 0 0 2.64 .001\nGE 0\n\
             EX 0 1 10 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n",
            CLEAN_DIPOLE,
        ] {
            let (all, own) = close_lines(deck, Pulse);
            assert!(all.is_empty() && own.is_empty(), "{deck}: {all:?} {own:?}");
        }
    }

    /// Solver-neutral: the MPIE's diagnosis carries it too.
    #[test]
    fn the_close_parallel_caveat_reaches_the_mpie() {
        let parsed = parse(&alongside(0.002, 11, 6)).expect("parses");
        let segs = crate::build_deck_geometry(&parsed.deck).expect("builds");
        let ctx = SolverContext {
            kind: SolverKind::Mpie,
            mpie_remedy: "unused on the MPIE arm",
            sommerfeld_remedy: None,
            linear_remedy: None,
            loads: RunLoads::NONE,
            hallen_basis: crate::HallenBasis::Pulse,
            ground_solver: GroundSolver::Rcm,
        };
        let diags = diagnose(&parsed.deck, &segs, &GroundModel::FreeSpace, 28.4e6, ctx);
        assert!(
            diags.iter().any(|d| d.message.contains("FND-274")),
            "{diags:?}"
        );
    }
}

#[cfg(test)]
mod grid_cards_tests {
    use super::*;

    fn deck(cards: &str) -> NecDeck {
        nec_parser::parse(&format!(
            "CE\nGW 1 11 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 14.2 0\n{cards}EN\n"
        ))
        .expect("parses")
        .deck
    }

    /// FND-359 / FND-360: one producer words what a feedpoints-only run did not
    /// compute, by kind, with the points and the frequencies.
    #[test]
    fn the_uncomputed_grids_are_worded_by_kind_with_points_and_frequencies() {
        let rp = deck("RP 0 37 73 1000 0 0 5 5\n");
        assert_eq!(
            unprinted_grid_cards(&rp)
                .unwrap()
                .describe_unprinted(3)
                .unwrap(),
            "the deck's RP card (2701 points × 3 frequencies)"
        );
        let both = deck("NE 0 10 10 10 0 0 0 1 1 1\nNH 0 2 3 4 0 0 0 1 1 1\n");
        assert_eq!(
            unprinted_grid_cards(&both)
                .unwrap()
                .describe_unprinted(1)
                .unwrap(),
            "the deck's NE card (1000 points × 1 frequency) and NH card (24 points × 1 frequency)"
        );
        let two = deck("RP 0 3 4 1000 0 0 5 5\nRP 0 2 2 1000 0 0 5 5\n");
        assert_eq!(
            unprinted_grid_cards(&two)
                .unwrap()
                .describe_unprinted(2)
                .unwrap(),
            "the deck's 2 RP cards (16 points × 2 frequencies)"
        );
        assert_eq!(unprinted_grid_cards(&deck("")), None);
        // The old summed count is the same arithmetic.
        assert_eq!(deck_grid_points(&both), (1024, 2));
    }
}

#[cfg(test)]
mod run_loads_tests {
    use super::*;

    fn dipole() -> (NecDeck, Vec<Segment>) {
        let deck = nec_parser::parse(
            "GW 1 21 0 0 -5.282 0 0 5.282 .001\nGE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n",
        )
        .expect("parses")
        .deck;
        let segs = crate::build_geometry(&deck).expect("geometry");
        (deck, segs)
    }

    /// A negative load is named as the cause, on every solver.
    #[test]
    fn a_negative_load_is_named_as_the_cause() {
        let (deck, segs) = dipole();
        let loads = RunLoads::of(&[Complex64::new(-200.0, 0.0)]);
        assert!(loads.negative);
        for kind in [SolverKind::Hallen, SolverKind::Mpie] {
            let ctx = SolverContext {
                kind,
                mpie_remedy: "re-run with `--solver mpie`",
                sommerfeld_remedy: None,
                linear_remedy: None,
                loads,
                hallen_basis: crate::HallenBasis::Pulse,
                ground_solver: GroundSolver::Rcm,
            };
            let cause = negative_resistance_cause(&deck, &segs, ctx);
            assert!(
                cause.contains("a load in this run has negative resistance"),
                "{cause}"
            );
        }
    }

    /// FND-288: `of_run` sees the run's Laplace loads, as `of` does on the CLI's
    /// diagonal — a negative-resistance `--loads-config` load on a deck with no
    /// `LD` card is negative. The control: without it, nothing is.
    #[test]
    fn of_run_sees_a_negative_laplace_load() {
        let (deck, segs) = dipole();
        let laplace = [crate::loads::LaplaceLoad {
            tag: 1,
            seg_first: 5,
            seg_last: 5,
            numerator: vec![-200.0],
            denominator: vec![1.0],
        }];
        assert!(RunLoads::of_run(&deck, &segs, &laplace, &[14.2e6]).negative);
        assert!(!RunLoads::of_run(&deck, &segs, &[], &[14.2e6]).negative);
    }
}

#[cfg(test)]
mod residual_caveat_tests {
    use super::*;

    /// The boundary pair from the D9 review, and NaN: a residual that is not a
    /// number does not show the equations hold.
    #[test]
    fn the_caveat_fires_above_the_threshold_and_not_below() {
        let above = residual_caveat(1.1e-5).expect("1.1e-5 is above 1e-5");
        assert!(
            above.contains("FND-302") && above.contains("1.1e-5"),
            "{above}"
        );
        assert_eq!(residual_caveat(9e-6), None);
        assert_eq!(residual_caveat(HALLEN_REL_RESIDUAL_CAVEAT), None);
        assert_eq!(residual_caveat(0.0), None);
        assert!(residual_caveat(f64::NAN).is_some());
    }

    /// C1: every arm of the one exclusion. `|_| false` and `|_| true` both fail.
    #[test]
    fn only_an_f64_hallen_residual_is_judged() {
        assert!(ResidualKind::HallenF64.judged_by_hallen_caveat());
        assert!(!ResidualKind::DeviceSolveF64.judged_by_hallen_caveat());
        assert!(!ResidualKind::SinusoidalProjection.judged_by_hallen_caveat());
        assert!(!ResidualKind::Pulse.judged_by_hallen_caveat());
    }

    /// FND-307: the decline fires above the bound and on NaN, not at or below it.
    #[test]
    fn a_device_residual_above_the_bound_declines() {
        let w = device_residual_decline("--exec gpu", 3.4e-4, DEVICE_REL_RESIDUAL_MAX)
            .expect("declines");
        assert!(w.contains("3.400e-4") && w.contains("FND-307"), "{w}");
        assert!(w.starts_with("--exec gpu: the device's currents miss the f64 problem"));
        assert!(device_residual_decline("--exec gpu", f64::NAN, DEVICE_REL_RESIDUAL_MAX).is_some());
        assert_eq!(
            device_residual_decline(
                "--exec gpu",
                DEVICE_REL_RESIDUAL_MAX,
                DEVICE_REL_RESIDUAL_MAX
            ),
            None
        );
        assert_eq!(
            device_residual_decline("--exec gpu", 3.11e-5, DEVICE_REL_RESIDUAL_MAX),
            None
        );
        assert!(device_residual_decline("--exec gpu", 2e-30, 1e-30).is_some());
    }

    /// FND-358: the sentence names the origin it is given, not a hard-coded flag.
    #[test]
    fn a_device_residual_decline_carries_the_label_it_is_given() {
        for label in ["--exec hybrid (GPU lane)", "exec auto"] {
            let w = device_residual_decline(label, 3.4e-4, DEVICE_REL_RESIDUAL_MAX).unwrap();
            assert!(
                w.starts_with(&format!("{label}: the device's currents miss")),
                "{w}"
            );
            assert!(!w.contains("--exec gpu"), "{w}");
        }
    }

    #[test]
    fn the_threshold_is_what_the_caveat_compares_against() {
        assert!(residual_caveat_at(2e-30, 1e-30).is_some());
        assert_eq!(residual_caveat_at(1e-4, 1.0), None);
        let w = residual_caveat_at(3e-3, 1e-3).expect("fires");
        assert!(w.contains("3.0e-3") && w.contains("1e-3"), "{w}");
        assert_eq!(parse_residual_caveat_threshold("1e-30"), Some(1e-30));
        for bad in ["0", "-1", "nan", "inf", "x", ""] {
            assert_eq!(parse_residual_caveat_threshold(bad), None, "{bad}");
        }
    }

    /// C4: the one NaN-is-worst reduction the CLI and the GUI share.
    #[test]
    fn the_worst_residual_keeps_the_largest_and_any_nan() {
        assert_eq!(worst_residual(None, None), None);
        assert_eq!(worst_residual(None, Some(1e-9)), Some(1e-9));
        assert_eq!(worst_residual(Some(1e-9), None), Some(1e-9));
        assert_eq!(worst_residual(Some(1e-9), Some(1e-6)), Some(1e-6));
        assert_eq!(worst_residual(Some(1e-6), Some(1e-9)), Some(1e-6));
        assert!(worst_residual(Some(1e-6), Some(f64::NAN)).unwrap().is_nan());
        assert!(worst_residual(Some(f64::NAN), Some(1.0)).unwrap().is_nan());
        assert!(worst_residual(Some(f64::NAN), None).unwrap().is_nan());
        assert!(worst_residual(None, Some(f64::NAN)).unwrap().is_nan());
    }
}

#[cfg(test)]
mod single_frequency_tests {
    use super::*;

    fn deck(fr: &str) -> NecDeck {
        nec_parser::parse(&format!(
            "CE\nGW 1 11 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 6 0 1 0\n{fr}\nEN\n"
        ))
        .expect("parses")
        .deck
    }

    /// FND-428: the note of a view that solves one point names that point and the
    /// governing card's own count, and is absent for one point or none; the
    /// truncation sentence is its own function, so a frontend can leave it out.
    #[test]
    fn the_first_frequency_note_names_the_point_and_the_card() {
        let n = |fr: &str| first_frequency_note(&deck(fr), "the views", "do X");
        assert_eq!(n("FR 0 1 0 0 14.2 0"), None);
        assert_eq!(n("FR 0 0 0 0 14.2 0"), None);
        assert_eq!(
            n("FR 0 5 0 0 14.2 1").as_deref(),
            Some("FR: the views solve one frequency, 14.2 MHz, the first of the FR card's 5 points; do X")
        );
        assert!(n("FR 0 5 0 0 18.2 -1").unwrap().contains("18.2 MHz"));
        assert_eq!(n("FR 0 5 0 0 14.2 1\nFR 0 1 0 0 14.2 0"), None);
        let many = n("FR 0 100001 0 0 14.2 0.00001").unwrap();
        assert!(many.contains("100001 points"), "{many}");
        assert!(fr_truncation_warning(&deck("FR 0 100001 0 0 14.2 0.00001"))
            .unwrap()
            .contains("only the first"));
        assert_eq!(fr_truncation_warning(&deck("FR 0 5 0 0 14.2 1")), None);
    }

    /// FND-417: counted from the governing card, not from the expanded list,
    /// which stops at `MAX_FR_POINTS`.
    #[test]
    fn the_single_frequency_refusal_counts_the_governing_card() {
        assert_eq!(
            single_frequency_error(&deck("FR 0 1 0 0 14.2 0"), "r"),
            None
        );
        assert_eq!(
            single_frequency_error(&deck("FR 0 0 0 0 14.2 0"), "r"),
            None
        );
        let two = single_frequency_error(&deck("FR 0 2 0 0 14.2 1"), "a route").unwrap();
        assert!(two.contains("a route tunes for one frequency"), "{two}");
        assert!(two.contains("asks for 2;"), "{two}");
        let many = single_frequency_error(&deck("FR 0 100001 0 0 14.2 0.00001"), "r").unwrap();
        assert!(many.contains("asks for 100001;"), "{many}");
        // The last card governs.
        assert_eq!(
            single_frequency_error(&deck("FR 0 5 0 0 14.2 1\nFR 0 1 0 0 14.2 0"), "r"),
            None
        );
        assert!(
            single_frequency_error(&deck("FR 0 1 0 0 14.2 0\nFR 0 5 0 0 14.2 1"), "r").is_some()
        );
        assert_eq!(single_frequency_error(&deck(""), "r"), None);
    }
}

#[cfg(test)]
mod env_override_tests {
    use super::override_value;
    use std::env::VarError;

    #[test]
    fn an_override_is_its_text_or_unset_and_one_that_is_not_unicode_is_refused() {
        assert_eq!(
            override_value("X", Ok("1e-3".into())),
            Ok(Some("1e-3".into()))
        );
        assert_eq!(override_value("X", Err(VarError::NotPresent)), Ok(None));
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let raw = std::ffi::OsString::from_vec(b"1e\xff-3".to_vec());
            let e = override_value("FNEC_X", Err(VarError::NotUnicode(raw))).expect_err("refused");
            assert_eq!(e, r#"invalid FNEC_X="1e\xFF-3" (not valid Unicode)"#);
        }
    }
}

#[cfg(test)]
mod coarse_mesh_tests {
    use super::{coarse_mesh_warning, diagnose, RunFrequencies, SolverContext, SolverKind};
    use crate::GroundModel;

    fn deck(text: &str) -> nec_model::deck::NecDeck {
        nec_parser::parse(text).expect("parses").deck
    }

    fn dipole(n: usize, fr: &str) -> String {
        format!("CE\nGW 1 {n} 0 0 -5.353437 0 0 5.353437 0.001\nGE 0\nEX 0 1 5 0 1 0\n{fr}EN\n")
    }

    /// FND-504 through `diagnose`, the list the GUI and the bindings read: present
    /// on a λ/2 dipole of 9 segments on both solvers, absent at 11.
    #[test]
    fn diagnose_carries_the_coarse_mesh_warning() {
        for (n, want) in [(9, 1), (11, 0)] {
            let d = deck(&dipole(n, "FR 0 1 0 0 14 0\n"));
            for kind in [SolverKind::Hallen, SolverKind::Mpie] {
                let segs = crate::geometry::geometry_for(&d, kind, crate::HallenBasis::Pulse, &[])
                    .expect("builds");
                let ctx = SolverContext {
                    kind,
                    ..SolverContext::cli_hallen(crate::HallenBasis::Pulse)
                };
                let diags = diagnose(&d, &segs, &GroundModel::FreeSpace, 14e6, ctx);
                let got = diags
                    .iter()
                    .filter(|x| x.message.starts_with("coarse mesh:"))
                    .count();
                assert_eq!(got, want, "N = {n}, {kind:?}: {diags:?}");
            }
        }
    }

    /// No usable frequency, or a geometry that does not build: no warning.
    #[test]
    fn no_frequency_or_no_geometry_is_no_warning() {
        let d = deck(&dipole(9, ""));
        assert_eq!(coarse_mesh_warning(&d, RunFrequencies::Deck), None);
        let none: [f64; 0] = [];
        let given = |hz| RunFrequencies::Given {
            hz,
            source: "the sweep",
        };
        assert_eq!(coarse_mesh_warning(&d, given(&none)), None);
        assert_eq!(coarse_mesh_warning(&d, given(&[-1.0, f64::NAN])), None);
        assert!(coarse_mesh_warning(&d, given(&[1e6, 14e6])).is_some());
        let zero = deck("CE\nGW 1 9 0 0 0 0 0 0 0.001\nGE 0\nFR 0 1 0 0 14 0\nEN\n");
        assert_eq!(coarse_mesh_warning(&zero, RunFrequencies::Deck), None);
    }

    /// The remedy count: at N = 9 on a λ/2 wire the product is 10 up to
    /// rounding, and a bare `ceil` would print 11.
    #[test]
    fn the_remedy_is_ten_segments_at_nine() {
        let w = coarse_mesh_warning(&deck(&dipole(9, "FR 0 1 0 0 14 0\n")), RunFrequencies::Deck)
            .expect("coarse");
        assert!(w.ends_with("use at least 10 segments on tag 1"), "{w}");
    }
}

#[cfg(test)]
mod short_tip_basis_tests {
    use super::{diagnose, hallen_geometry_caveats, hallen_geometry_caveats_swept, SolverContext};
    use crate::{GroundModel, Segment};
    use nec_model::deck::NecDeck;

    fn deck_and_segs(src: &str) -> (NecDeck, Vec<Segment>) {
        let parsed = nec_parser::parse(src).expect("deck parses");
        let segs = crate::build_geometry(&parsed.deck).expect("geometry builds");
        (parsed.deck, segs)
    }

    /// Without the line that the ports of the linear basis are not cut round (FND-588): these
    /// tests ask both bases about one mesh, the pulse basis's.
    fn of_one_mesh(caveats: Vec<String>) -> Vec<String> {
        let other = |w: &String| !w.contains("FND-588");
        caveats.into_iter().filter(other).collect()
    }

    /// FND-278's joined-gaps caveat describes a pulse row the linear basis does not have
    /// (PR 8 decision D6): not printed under `linear` by either producer or `diagnose`,
    /// and nothing else goes with it. No solve is made.
    #[test]
    fn the_joined_gaps_caveat_is_the_pulse_basis_only() {
        let (deck, segs) = deck_and_segs(
            "GW 1 14 0 0 -5.3534368 0 0 1.7844789 0.001\n\
             GW 2 7 0 0 1.7844789 2.0470701 0 4.7079981 0.001\nGE 0\n\
             LD 4 2 1 1 0 1000\nEX 0 1 14 0 1 0\nFR 0 1 0 0 14 0\nEN\n",
        );
        let remedies = SolverContext::cli_hallen(crate::HallenBasis::Pulse).remedies();
        let all = |basis| -> [Vec<String>; 3] {
            let free = GroundModel::FreeSpace;
            let ctx = SolverContext {
                hallen_basis: basis,
                ..SolverContext::cli_hallen(crate::HallenBasis::Pulse)
            };
            [
                hallen_geometry_caveats(&deck, &segs, &[], &free, 14e6, false, remedies, basis),
                hallen_geometry_caveats_swept(
                    &deck,
                    &segs,
                    &[],
                    &free,
                    &[13e6, 14e6],
                    false,
                    remedies,
                    basis,
                ),
                diagnose(&deck, &segs, &free, 14e6, ctx)
                    .into_iter()
                    .map(|d| d.message)
                    .collect(),
            ]
        };
        let pulse = all(crate::HallenBasis::Pulse);
        let linear = all(crate::HallenBasis::Linear).map(of_one_mesh);
        for (p, l) in pulse.iter().zip(&linear) {
            let joined = |w: &[String]| w.iter().filter(|w| w.contains("FND-278")).count();
            assert_eq!(joined(p), 1, "{p:?}");
            assert_eq!(joined(l), 0, "{l:?}");
            assert_eq!(p.len() - l.len(), 1, "only that one goes: {p:?} {l:?}");
        }
    }

    /// The pulse basis warns of every straight run it solves in three pieces (FND-504):
    /// once a deck, from both producers, naming the shortest by the deck's tag and segment.
    /// Not the linear basis, not on a deck whose only one-segment wires end free, which were
    /// always split, and not where nothing was. The remedy is left out where the linear
    /// basis refuses the deck.
    #[test]
    fn every_split_run_is_warned_of_in_pulse_only() {
        let split = |src: &str, basis| -> Vec<String> {
            let [at, swept] = both(src, basis).map(|all| {
                let ours = |w: &String| w.contains("is solved in three pieces");
                all.into_iter().filter(ours).collect::<Vec<_>>()
            });
            assert_eq!(at, swept);
            at
        };
        let deck = |gws: &str| format!("CE\n{gws}GE 0\nEX 0 1 3 0 1 0\nFR 0 1 0 0 14 0\nEN\n");
        let jog = |a: &str, b: &str| {
            deck(&format!(
                "GW 1 9 0 0 -5 0 0 0 0.001\nGW 4 1 0 0 0 {a} 0 0 0.001\nGW 2 3 {a} 0 0 {a} 0 1 0.001\n\
                 GW 7 1 {a} 0 1 {a} {b} 1 0.001\nGW 3 9 {a} {b} 1 {a} {b} 4 0.001\n"
            ))
        };
        let taper = "CE\nGW 1 5 0 0 0 0 0 5 0\nGC 0 0 1 0.001 0.003\nGE 0\nEX 0 1 3 0 1 0\n\
                     FR 0 1 0 0 14 0\nEN\n";
        for (src, names) in [
            (
                jog("0.4", "0.005"),
                "tag 7 segment 1, 5 mm long (the shortest of 2 such runs)",
            ),
            (
                jog("0.0021", "0.5"),
                "tag 4 segment 1, 2.1 mm long (the shortest of 2 such runs)",
            ),
            (
                taper.to_string(),
                "tag 1 segment 2, 1000 mm long (the shortest of 3 such runs)",
            ),
        ] {
            let said = split(&src, crate::HallenBasis::Pulse);
            assert_eq!(said.len(), 1, "{src}: {said:?}");
            assert!(said[0].contains(names), "{names}: {said:?}");
            assert!(said[0].contains("tens of ohms or more"), "{said:?}");
            assert!(
                said[0].ends_with("re-run with `--hallen-basis linear`"),
                "{said:?}"
            );
            assert!(split(&src, crate::HallenBasis::Linear).is_empty());
            let (deck, segs) = deck_and_segs(&src);
            let mpie = SolverContext {
                kind: crate::validate::SolverKind::Mpie,
                ..SolverContext::cli_hallen(crate::HallenBasis::Pulse)
            };
            let all = diagnose(&deck, &segs, &GroundModel::FreeSpace, 14e6, mpie);
            assert!(
                all.iter().all(|d| !d.message.contains("three pieces")),
                "{all:?}"
            );
        }
        for silent in [
            deck("GW 1 9 0 0 -5 0 0 0 0.001\n"),
            deck("GW 1 9 0 0 -5 0 0 0 0.001\nGW 2 9 0 0 0 4 0 3 0.001\n"),
            deck("GW 1 9 0 0 -5 0 0 0 0.001\nGW 2 1 0 0 0 0.3 0 0 0.001\n"),
            deck(&format!(
                "GW 1 9 0 0 -5 0 0 0 0.001\n{}",
                crate::unsplit_runs::STUB_JOG
            )),
        ] {
            let said = split(&silent, crate::HallenBasis::Pulse);
            assert!(said.is_empty(), "{silent}: {said:?}");
        }
        let refused =
            jog("0.4", "0.005").replace("GE 0", &format!("{}GE 0", crate::unsplit_runs::STUB_JOG));
        let said = split(&refused, crate::HallenBasis::Pulse);
        assert!(said.len() == 1 && !said[0].contains("linear"), "{said:?}");
    }

    /// `linear`'s labels without its loops: what pulse says.
    fn steps(linear: &[&'static str]) -> Vec<&'static str> {
        linear
            .iter()
            .copied()
            .filter(|k| !k.contains("loop"))
            .collect()
    }

    /// The caveats of `deck` in `basis`, for one frequency and for a sweep.
    fn both(src: &str, basis: crate::HallenBasis) -> [Vec<String>; 2] {
        let (deck, segs) = deck_and_segs(src);
        let ground = crate::ground_model_from_deck(&deck);
        let r = SolverContext::cli_hallen(crate::HallenBasis::Pulse).remedies();
        [
            hallen_geometry_caveats(&deck, &segs, &[], &ground, 14e6, false, r, basis),
            hallen_geometry_caveats_swept(
                &deck,
                &segs,
                &[],
                &ground,
                &[13e6, 14e6],
                false,
                r,
                basis,
            ),
        ]
    }

    /// The label of an antenna `basis` has no reference value for (PR 9h): the
    /// kinds named, once each, in both producers alike.
    fn unreferenced(src: &str, basis: crate::HallenBasis) -> Vec<&'static str> {
        let [at, swept] = both(src, basis).map(|all| {
            let labels: Vec<String> = all
                .into_iter()
                .filter(|w| w.contains("no trusted reference value exists"))
                .collect();
            labels
        });
        assert_eq!(at, swept);
        let kinds = [
            "this closed loop",
            "this loop closed through the ground",
            "this radius step",
            "these radius steps",
        ];
        let of = |w: &String| {
            let name = match basis {
                crate::HallenBasis::Pulse => "the pulse basis solves",
                crate::HallenBasis::Linear => "the linear basis solves",
            };
            assert!(w.starts_with(name), "{w}");
            let kind = kinds
                .iter()
                .find(|k| w.contains(&format!("solves {k}, but")));
            *kind.expect("a known label")
        };
        at.iter().map(of).collect()
    }

    /// Which nodes and loops carry the label, and that a deck the basis refuses does not:
    /// a loop; a step along one wire; a junction of unequal wires, which has no node of two
    /// ends of different radius; a loop with a step; the same over ground, on the ground and
    /// under a wave (PR 9i); nothing at a plain junction, at a step under the junction
    /// tolerance. In pulse the same steps and no loop. Nothing is solved.
    #[test]
    fn the_unreferenced_label_is_on_loops_and_on_unequal_radii_only() {
        let deck = |gws: &str| format!("CE\n{gws}GE 0\nEX 0 1 3 0 1 0\nFR 0 1 0 0 14 0\nEN\n");
        let y = |r: &str| {
            deck(&format!(
                "GW 1 6 0 0 -5 0 0 0 0.001\nGW 2 6 0 0 0 4 0 3 0.001\n\
                 GW 3 6 0 0 0 -4 0 2 {r}\n"
            ))
        };
        let wire = |r: &str| {
            deck(&format!(
                "GW 1 7 0 0 -5 0 0 0 0.001\nGW 2 7 0 0 0 0 0 5 {r}\n"
            ))
        };
        let ring = |r: &str| {
            deck(&format!(
                "GW 1 5 0 0 0 4 0 0 0.001\nGW 2 5 4 0 0 2 0 5 0.001\nGW 3 5 2 0 5 0 0 0 {r}\n"
            ))
        };
        let taper =
            deck("GW 1 7 0 0 -5 0 0 0 0.001\nGW 2 7 0 0 0 0 0 3 0.002\nGW 3 3 0 0 3 0 0 5 0.003\n");
        for (src, want) in [
            (y("0.001"), vec![]),
            (y("0.002"), vec!["this radius step"]),
            (wire("0.001"), vec![]),
            (wire("0.0010005"), vec![]),
            (wire("0.002"), vec!["this radius step"]),
            (ring("0.001"), vec!["this closed loop"]),
            (
                ring("0.002"),
                vec!["this closed loop", "these radius steps"],
            ),
            (taper, vec!["these radius steps"]),
        ] {
            let got = unreferenced(&src, crate::HallenBasis::Linear);
            assert_eq!(got, want, "{src}");
            assert_eq!(unreferenced(&src, crate::HallenBasis::Pulse), steps(&want));
            let over = |gn: &str| src.replace("GE 0", &format!("GM 0 0 0 0 0 0 0 9 0\nGE 0\n{gn}"));
            // 5 m up the lowest end of every deck but the ring's stands on the ground, and the
            // ring's first wire would lie in it: its corner is put there instead.
            let lift = if src.contains("GW 3 5") {
                "GM 0 0 0 -30 0 0 0 0 0"
            } else {
                "GM 0 0 0 0 0 0 0 5 0"
            };
            let on = src.replace("GE 0", &format!("{lift}\nGE 1\nGN 1"));
            let (_, segs) = deck_and_segs(on.strip_prefix("CE\n").expect("a CE card"));
            let doubled =
                crate::ground_contact::doubled_segments(&segs, &GroundModel::PerfectConductor);
            assert!(matches!(doubled, Ok(Some(_))), "on the ground: {on}");
            for elsewhere in [
                over("GN 1"),
                over("GN 2 0 0 0 13 0.005"),
                on.clone(),
                on.replace("EX 0 1 3 0 1 0", "EX 1 1 1 0 45 0 0"),
                on.replace("EX 0 1 3 0 1 0", "EX 4 1 3 0 1 0"),
                src.replace("EX 0 1 3 0 1 0", "EX 1 1 1 0 45 0 0"),
            ] {
                let got = unreferenced(&elsewhere, crate::HallenBasis::Linear);
                assert_eq!(got, want, "{elsewhere}");
                let got = unreferenced(&elsewhere, crate::HallenBasis::Pulse);
                assert_eq!(got, steps(&want), "{elsewhere}");
            }
        }
        // By name, not through `steps`: a loop of one radius is silent in pulse, and a loop
        // with a step says the step alone.
        let pulse = |src: &str| unreferenced(src, crate::HallenBasis::Pulse);
        assert_eq!(pulse(&ring("0.001")), Vec::<&str>::new());
        assert_eq!(pulse(&ring("0.002")), ["these radius steps"]);
        // What the image makes: a loop of a wire grounded at both ends, of two legs from one
        // place on the ground none, a step on the ground itself one, and one above it one.
        let grounded =
            |gws: &str| format!("CE\n{gws}GE 1\nGN 1\nEX 0 1 3 0 1 0\nFR 0 1 0 0 14 0\nEN\n");
        let arch = "GW 1 6 0 0 0 0 0 3 0.001\nGW 2 5 0 0 3 3 0 3 0.001\nGW 3 6 3 0 3 3 0 0 0.001\n";
        let legs = |r: &str| format!("GW 1 6 0 0 0 2 0 3 0.001\nGW 2 6 0 0 0 -2 1 3 {r}\n");
        for (gws, want) in [
            (
                arch.to_string(),
                vec!["this loop closed through the ground"],
            ),
            (legs("0.001"), vec![]),
            (legs("0.002"), vec!["this radius step"]),
            (
                "GW 1 6 0 0 0 0 0 3 0.001\nGW 2 6 0 0 3 0 0 6 0.002\n".to_string(),
                vec!["this radius step"],
            ),
        ] {
            let src = grounded(&gws);
            assert_eq!(
                unreferenced(&src, crate::HallenBasis::Linear),
                want,
                "{src}"
            );
            assert_eq!(unreferenced(&src, crate::HallenBasis::Pulse), steps(&want));
        }
    }

    /// Of every committed deck of the gate and of the development antennas, the label is on
    /// these alone, in pulse on those with a radius step, and no other caveat came or went
    /// with the graph route: the linear list is the pulse list but for the pulse rows' own
    /// caveats, the label, and the line on uncut ports, since one mesh is asked about. Nothing
    /// is solved,
    /// the reserved rows included.
    #[test]
    fn the_unreferenced_label_is_on_the_listed_decks_only() {
        let data =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/nec-cli/tests/data");
        let mut seen = std::collections::BTreeMap::new();
        let mut seen_in_pulse = std::collections::BTreeMap::new();
        let mut asked = 0;
        for dir in ["hallen-gate/decks", "hallen-dev/decks"] {
            for f in std::fs::read_dir(data.join(dir)).expect("decks") {
                let path = f.expect("an entry").path();
                let src = std::fs::read_to_string(&path).expect("a deck");
                asked += 1;
                let labels = unreferenced(&src, crate::HallenBasis::Linear);
                let in_pulse = unreferenced(&src, crate::HallenBasis::Pulse);
                let pulse = both(&src, crate::HallenBasis::Pulse);
                for (p, l) in pulse.iter().zip(&both(&src, crate::HallenBasis::Linear)) {
                    let rest = |w: &&String| {
                        ![
                            "FND-278",
                            "FND-505",
                            "FND-588",
                            "no trusted reference value exists",
                        ]
                        .iter()
                        .any(|id| w.contains(id))
                    };
                    let (p, l): (Vec<_>, Vec<_>) = (
                        p.iter().filter(rest).collect(),
                        l.iter().filter(rest).collect(),
                    );
                    assert_eq!(p, l, "{}", path.display());
                }
                let stem = path.file_stem().expect("a name").to_string_lossy();
                let family = stem.split('.').next().expect("a family").to_string();
                for (seen, labels) in [(&mut seen, labels), (&mut seen_in_pulse, in_pulse)] {
                    if !labels.is_empty() {
                        let was = seen.insert(family.clone(), labels.clone());
                        assert!(was.is_none_or(|w| w == labels), "{family}");
                    }
                }
            }
        }
        assert!(asked > 200, "{asked} decks");
        let want = [
            ("DQ", vec!["this closed loop"]),
            ("DQ-r", vec!["this closed loop"]),
            ("DS", vec!["this radius step"]),
            ("F17", vec!["these radius steps"]),
        ];
        assert_eq!(
            seen.into_iter().collect::<Vec<_>>(),
            want.map(|(f, l)| (f.to_string(), l)).to_vec()
        );
        let want = [
            ("DS", vec!["this radius step"]),
            ("F17", vec!["these radius steps"]),
        ];
        assert_eq!(
            seen_in_pulse.into_iter().collect::<Vec<_>>(),
            want.map(|(f, l)| (f.to_string(), l)).to_vec()
        );
    }

    /// A run's one near-singular line is its worst point's: the smallest ratio, a `NaN`
    /// kept once seen, a point without one passed over; each caveat on its own.
    #[test]
    fn the_worst_pivot_ratio_of_a_run_is_kept() {
        use super::{solved_system_caveats, worst_pivot_ratio, PivotRatio};
        let of = |r: Option<f64>| r.map(PivotRatio::Hallen);
        let worst = |all: &[Option<f64>]| match all
            .iter()
            .fold(None, |a, &r| worst_pivot_ratio(a, of(r)))
        {
            Some(PivotRatio::Hallen(r)) => Some(r),
            _ => None,
        };
        assert_eq!(
            worst(&[None, Some(1e-2), Some(1e-7), None, Some(1e-3)]),
            Some(1e-7)
        );
        assert_eq!(worst(&[None, None]), None);
        for all in [[Some(f64::NAN), Some(1e-2)], [Some(1e-2), Some(f64::NAN)]] {
            assert!(worst(&all).expect("a ratio").is_nan());
        }
        let said = |rel, pivot| solved_system_caveats(rel, 1e-6, of(pivot)).len();
        assert_eq!(said(Some(1e-9), Some(1e-2)), 0);
        assert_eq!((said(Some(1e-3), None), said(None, Some(1e-7))), (1, 1));
        assert_eq!(said(Some(f64::NAN), Some(f64::NAN)), 2);
    }

    /// The sinusoidal solver has its own limit (FND-518), and in a run that fell back at some
    /// points the worst is the ratio lowest of its own limit, not the smaller number.
    #[test]
    fn a_pivot_ratio_is_judged_by_its_own_solvers_limit() {
        use super::{worst_pivot_ratio, PivotRatio::*};
        assert_eq!(Sinusoidal(5e-7).caveat(), None);
        assert!(Hallen(5e-7)
            .caveat()
            .is_some_and(|s| s.contains("below 1e-6")));
        let said = Sinusoidal(5e-11).caveat().expect("below its limit");
        assert!(
            said.contains("below 1e-10") && said.contains("load"),
            "{said}"
        );
        assert!(Sinusoidal(f64::NAN).caveat().is_some());
        for (a, b, want) in [
            (Sinusoidal(5e-7), Hallen(9e-7), Hallen(9e-7)),
            (Sinusoidal(5e-11), Hallen(9e-7), Sinusoidal(5e-11)),
        ] {
            assert_eq!(worst_pivot_ratio(Some(a), Some(b)), Some(want));
            assert_eq!(worst_pivot_ratio(Some(b), Some(a)), Some(want));
        }
    }

    /// The short-tip caveat on a bent path (#796) is the pulse basis's too (D6): a tip
    /// piece of Δ/27 on R3b's lower arm.
    #[test]
    fn the_short_tip_caveat_on_a_path_is_the_pulse_basis_only() {
        let (deck, segs) = deck_and_segs(
            "GW 1 1 0 0 -5.3534368 0 0 -5.3345537 0.001\n\
             GW 2 13 0 0 -5.3345537 0 0 1.7844789 0.001\n\
             GW 3 7 0 0 1.7844789 2.0470701 0 4.7079981 0.001\nGE 0\n\
             EX 0 2 10 0 1 0\nFR 0 1 0 0 14 0\nEN\n",
        );
        let count = |basis| {
            hallen_geometry_caveats(
                &deck,
                &segs,
                &[],
                &GroundModel::FreeSpace,
                14e6,
                false,
                SolverContext::cli_hallen(crate::HallenBasis::Pulse).remedies(),
                basis,
            )
            .iter()
            .filter(|w| w.contains("FND-505"))
            .count()
        };
        assert_eq!(count(crate::HallenBasis::Pulse), 1);
        assert_eq!(count(crate::HallenBasis::Linear), 0);
    }

    /// The same two caveats on perfect ground, where the linear basis solves since PR 9b
    /// (PR 9 spec §15.16): an inverted L with a loaded segment beside its bend and a tip
    /// piece of Δ/27. Nothing else goes with them. No solve is made.
    #[test]
    fn the_pulse_row_caveats_on_perfect_ground_are_the_pulse_basis_only() {
        let (deck, segs) = deck_and_segs(
            "GW 1 6 0 0 0 0 0 3.2120621 0.001\n\
             GW 2 4 0 0 3.2120621 2.1413747 0 3.2120621 0.001\n\
             GW 3 1 2.1413747 0 3.2120621 2.1612022 0 3.2120621 0.001\nGE 1\nGN 1\n\
             LD 4 2 1 1 0 1000\nEX 0 1 6 0 1 0\nFR 0 1 0 0 14 0\nEN\n",
        );
        let all = |basis| {
            let remedies = SolverContext::cli_hallen(crate::HallenBasis::Pulse).remedies();
            let pec = GroundModel::PerfectConductor;
            hallen_geometry_caveats(&deck, &segs, &[], &pec, 14e6, false, remedies, basis)
        };
        let (pulse, linear) = (
            all(crate::HallenBasis::Pulse),
            of_one_mesh(all(crate::HallenBasis::Linear)),
        );
        for id in ["FND-278", "FND-505"] {
            let count = |w: &[String]| w.iter().filter(|w| w.contains(id)).count();
            assert_eq!((count(&pulse), count(&linear)), (1, 0), "{id}: {pulse:?}");
        }
        assert_eq!(pulse.len() - linear.len(), 2, "{pulse:?} {linear:?}");
    }

    /// FND-505's short-tip caveat describes the pulse basis's error at a short end
    /// piece; under `linear` it is not printed, by either producer, while the other
    /// caveats are (PR 6 decision D7). The deck is the gate's F1.T27.n11.
    #[test]
    fn the_short_tip_caveat_is_the_pulse_basis_only() {
        let (deck, segs) = deck_and_segs(
            "GW 1 1 0 0 -5.3534368 0 0 -5.3173867 0.001\n\
             GW 2 1 0 0 -5.3173867 0 0 -4.3800847 0.001\n\
             GW 3 9 0 0 -4.3800847 0 0 4.3800847 0.001\n\
             GW 4 1 0 0 4.3800847 0 0 5.3173867 0.001\n\
             GW 5 1 0 0 5.3173867 0 0 5.3534368 0.001\n\
             GE 0\nEX 0 3 5 0 1 0\nFR 0 1 0 0 14 0\nEN\n",
        );
        let remedies = SolverContext::cli_hallen(crate::HallenBasis::Pulse).remedies();
        let short = |w: &Vec<String>| w.iter().filter(|w| w.contains("FND-505")).count();
        let at = |basis| {
            hallen_geometry_caveats(
                &deck,
                &segs,
                &[],
                &GroundModel::FreeSpace,
                14e6,
                false,
                remedies,
                basis,
            )
        };
        let swept = |basis| {
            hallen_geometry_caveats_swept(
                &deck,
                &segs,
                &[],
                &GroundModel::FreeSpace,
                &[13e6, 14e6],
                false,
                remedies,
                basis,
            )
        };
        let (p, l) = (
            at(crate::HallenBasis::Pulse),
            of_one_mesh(at(crate::HallenBasis::Linear)),
        );
        assert_eq!(short(&p), 2, "both tips under pulse: {p:?}");
        assert_eq!(short(&l), 0, "{l:?}");
        assert_eq!(
            p.len() - l.len(),
            2,
            "only the short-tip caveats go: {p:?} {l:?}"
        );
        let (p, l) = (
            swept(crate::HallenBasis::Pulse),
            of_one_mesh(swept(crate::HallenBasis::Linear)),
        );
        assert!(short(&p) > 0, "{p:?}");
        assert_eq!(short(&l), 0, "{l:?}");
        // Through `diagnose`, the path the Python bindings take.
        let diag = |basis| {
            let ctx = SolverContext {
                hallen_basis: basis,
                ..SolverContext::cli_hallen(crate::HallenBasis::Pulse)
            };
            diagnose(&deck, &segs, &GroundModel::FreeSpace, 14e6, ctx)
                .into_iter()
                .filter(|d| d.message.contains("FND-505"))
                .count()
        };
        assert!(diag(crate::HallenBasis::Pulse) > 0);
        assert_eq!(diag(crate::HallenBasis::Linear), 0);
    }
}
