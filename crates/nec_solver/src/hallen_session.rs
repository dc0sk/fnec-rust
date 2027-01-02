// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Which Hallén solve a deck gets — decided once, for every frontend.
//!
//! The Hallén family has four members and each has a conductor-path twin:
//! plane-wave receive, current-source drive, and delta-gap drive, the last
//! solved either on merged straight conductors or on continuous conductor paths
//! (PH9-CHK-002). Choosing between them used to be a `match` inside the CLI, so
//! `fnec` answered a bent or split geometry on paths while the GUI, `fnec_py`
//! and the worker answered the same deck on the plain basis — a split inverted-V
//! fed mid-wire came back 264.88 + j410.86 from the CLI and 9.15 − j767.60 from
//! the worker, `status: ok`, `warnings: []`, against nec2c's 268.56 + j452.26
//! (FND-121).
//!
//! The decision now lives here. Frontends ask [`hallen_route`] what a deck needs
//! and call [`solve_hallen_routed`] to get it; nobody re-derives it.
//!
//! One consequence worth stating, because it was invisible while the decision
//! was a `match`: the CLI's current-source arm sat *above* its paths arm, so a
//! current-source deck on bent geometry never reached the paths solve in any
//! frontend at all — `solve_hallen_current_source_paths` had no production
//! caller despite existing. Routing on the excitation and the topology
//! independently, as below, is what makes that reachable.

use crate::surface_wave::{
    couple_surface_wave, surface_wave_ground, GroundSolved, GroundSolver, ReflectedField,
    SurfaceWaveRefusal,
};
use num_complex::Complex64;

use crate::current_source::CurrentSourceError;
use crate::excitation::{
    build_current_source_shape_paths, build_hallen_rhs, build_hallen_rhs_paths,
};
use crate::geometry::{
    build_conductor_paths, detect_wire_junctions, merge_collinear_wire_endpoints, ConductorPath,
    Segment,
};
use crate::hallen_basis::HallenBasis;
use crate::hallen_linear::{FactoredRoute, LinearRoute};
use crate::linear::{solve_hallen, solve_hallen_paths, ConstraintRow, SolveError};
use crate::matrix::ZMatrix;
use crate::planewave::{build_planewave_hallen, build_planewave_hallen_paths};
use nec_model::card::{Card, ExcitationKind};
use nec_model::deck::NecDeck;

/// Tolerance for deciding that two wire ends meet, in metres: float noise, not
/// a physical band.
///
/// Which ends meet is decided once, when the geometry is built:
/// [`crate::geometry::NEC_SMIN`]'s relative band, as nec2c joins them, moves every
/// joined group onto one point (FND-246). After that a junction is exact, and this
/// only absorbs rounding. It was a bare `1e-6` at twelve call sites with no
/// provenance anywhere (FND-084), and it was the junction rule itself until
/// FND-246, so ends 50 µm apart stayed apart where nec2c joins them.
/// `detect_wire_junctions` reads it itself and takes no tolerance, so no call site
/// can pass another (FND-079).
pub const JUNCTION_TOL_M: f64 = 1e-6;

/// How a deck's excitation is driven.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HallenDrive {
    /// `EX 1`/`2`/`3` — receive, no driven feedpoint.
    PlaneWave,
    /// `EX 4` — a forced current rather than a forced voltage.
    CurrentSource,
    /// `EX 0`/`5` — the ordinary delta gap.
    DeltaGap,
}

/// The solve a deck needs: its drive, and whether the geometry requires the
/// conductor-path basis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HallenRoute {
    pub drive: HallenDrive,
    /// True when the geometry contains a bend, a start-to-start or end-to-end
    /// split, or an apex feed that the collinear merge cannot express, so the
    /// homogeneous basis must follow signed arc length along a path.
    pub paths: bool,
    /// True when the conductor-path decomposition refuses the geometry: a
    /// degree-3+ T/Y junction or a closed loop. Such a deck falls to the plain
    /// basis with pairwise junction rows, which are not KCL at a degree-3 node
    /// (FND-162); the CPU path warns about it, and the device must not take it.
    pub unsupported_topology: bool,
    /// True when the solve is the section graph (a junction, a loop, a radius step,
    /// or the doubled image problem of such a deck over PEC ground), which is a
    /// path-basis solve in every other respect: `paths` stays true, so the device
    /// and the sinusoidal fallback decline it as before (FND-363). Kept apart so the
    /// label `diag:` prints can tell the two solves it used to call both `paths`.
    pub graph: bool,
}

impl HallenRoute {
    /// Whether the GPU-resident solve implements this route: the plain
    /// delta-gap solve on the merged-straight-conductor basis and nothing else.
    ///
    /// One answer for the CLI and the worker, which each wrote the drive and
    /// path conditions out themselves and so diverged once already (FND-147).
    /// The topology condition is new (FND-166): a T/Y deck routes to the plain
    /// basis, so `!paths` let it through, and the shader then solved it with
    /// the pairwise junction rows. Ground, stamps and size are the callers'
    /// conditions, since only they hold those facts.
    pub fn gpu_resident_supported(&self) -> bool {
        self.drive == HallenDrive::DeltaGap && !self.paths && !self.unsupported_topology
    }
    /// The basis label the `diag:` record's `route=` names (FND-363): `unsupported`
    /// for a topology the solve refuses, `graph` for a section-graph solve,
    /// `paths` for the conductor-path basis, `plain` for the merged straight
    /// basis. The one copy, so the CLI holds no label of its own.
    pub fn basis_label(&self) -> &'static str {
        if self.unsupported_topology {
            "unsupported"
        } else if self.graph {
            "graph"
        } else if self.paths {
            "paths"
        } else {
            "plain"
        }
    }
    /// The `SOLVER_MODE` label this route reports.
    pub fn mode_label(&self) -> &'static str {
        match self.drive {
            HallenDrive::PlaneWave => "hallen-planewave",
            HallenDrive::CurrentSource => "hallen-current-source",
            HallenDrive::DeltaGap => "hallen",
        }
    }
}

/// The frequency-free class the GPU-resident solve takes (PH7-CHK-003), or why a
/// deck is outside it: the plain delta-gap route on the merged-straight basis
/// (no bend, split, junction or loop; no other drive — FND-147, FND-166), in free
/// space. The one copy of that question for the CLI's solve, the worker's solve
/// and the CLI's automatic pick, which had three (FND-147's lineage).
///
/// What it does not ask, because the answer depends on more than the deck: the
/// device's own size floor and capacity, and whether the matrix carries stamps at
/// a given frequency (asked of the values, FND-023).
pub fn gpu_resident_class(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &crate::geometry::GroundModel,
) -> Result<(), &'static str> {
    if !hallen_route(deck, segs).gpu_resident_supported() {
        return Err(
            "the deck needs a Hallén route the device does not implement \
                    (a bend, split, junction, loop, or a drive other than a voltage gap)",
        );
    }
    if !matches!(ground, crate::geometry::GroundModel::FreeSpace) {
        return Err("the device solves free space only");
    }
    Ok(())
}

/// Why the GPU-resident solve does not take this deck at every one of
/// `freqs_hz`, or `None` when it does: [`gpu_resident_class`], plus nothing
/// stamped into the matrix at any of them — the deck's own `LD`/`TL`/`NT` asked
/// by value through [`crate::build_deck_stamps`]`(…).is_identity()` (FND-023),
/// and no Laplace load. The class is asked once; the stamps at each frequency.
/// The device re-fills and solves from raw segment inputs, so a stamp would be
/// lost there.
///
/// The one copy of "does the device solve this deck" for the CLI's automatic
/// pick (at every run frequency), the CLI's matrix fill and resident attempt,
/// and the worker. The pick used to ask which card types were present, so an
/// `LD` that stamps zero kept a deck on the CPU that the solve would have taken
/// on the device (FND-297 a).
///
/// What it does not ask, because only the solve holds the facts: the device's
/// segment floor and adapter, and whether the excitation lies in the homogeneous
/// span (FND-227), which needs the frequency's right-hand side.
///
/// `basis` is the Hallén basis the run asks for: the device solves
/// [`crate::PULSE_ROUTE_BASIS`] only, and any other is declined first, so the
/// CPU answers in the basis asked for — or the session refuses it (FND-504).
pub fn gpu_resident_decline(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &crate::geometry::GroundModel,
    freqs_hz: &[f64],
    laplace: &[crate::loads::LaplaceLoad],
    basis: HallenBasis,
) -> Option<&'static str> {
    if basis != crate::PULSE_ROUTE_BASIS {
        return Some("the device solves the pulse basis only");
    }
    if let Err(why) = gpu_resident_class(deck, segs, ground) {
        return Some(why);
    }
    if freqs_hz
        .iter()
        .any(|&f| !crate::stamps::build_deck_stamps(deck, segs, f).is_identity())
    {
        return Some(
            "the deck stamps loads or networks into the matrix, which the device does not see",
        );
    }
    if !laplace.is_empty() {
        return Some("the run's Laplace loads stamp the matrix, which the device does not see");
    }
    None
}

/// True if the deck carries an incident-plane-wave `EX` card (NEC-2 types 1/2/3).
pub fn deck_has_plane_wave(deck: &NecDeck) -> bool {
    deck.cards
        .iter()
        .any(|c| matches!(c, Card::Ex(ex) if ex.kind().is_plane_wave()))
}

/// True if the deck carries a current-source `EX` card (NEC-2 type 4).
pub fn deck_has_current_source(deck: &NecDeck) -> bool {
    deck.cards
        .iter()
        .any(|c| matches!(c, Card::Ex(ex) if ex.kind() == ExcitationKind::CurrentSource))
}

/// The first current-source card's tag, segment and forced current.
fn first_current_source(deck: &NecDeck) -> Option<(u32, u32, Complex64)> {
    deck.cards.iter().find_map(|c| match c {
        Card::Ex(ex) if ex.kind() == ExcitationKind::CurrentSource => Some((
            ex.tag,
            ex.segment,
            Complex64::new(ex.voltage_real, ex.voltage_imag),
        )),
        _ => None,
    })
}

/// The section graph this deck is solved on, when it takes one (FND-162 stages 2
/// and 3): a junction of degree ≥ 3 or a closed loop, which the path
/// decomposition refuses, driven by voltage sources only, with no networks,
/// clear of the ground's contact route. Lumped loads (`LD`, and Laplace loads)
/// are columns of the graph system (FND-162 stage 5). Everything else keeps its route.
/// The one predicate for the route flags and the solve, so they cannot disagree.
pub(crate) fn graph_route(
    deck: &NecDeck,
    segs: &[Segment],
) -> Option<crate::section_graph::SectionGraph> {
    if deck_has_current_source(deck) || graph_feeds(deck, segs).is_empty() {
        return None;
    }
    graph_geometry(deck, segs)
}

/// The section graph of a deck whose geometry and cards the graph solve takes,
/// whatever drives it: no plane wave, clear of PEC ground contact (TL/NT networks
/// are superposed over its unit-gap solves),
/// and a junction or loop the builder accepts. [`graph_route`] adds the drive
/// (voltage feeds); a current-source deck asks this directly and solves the unit
/// gap at its source (FND-162 stage 5).
pub(crate) fn graph_geometry(
    deck: &NecDeck,
    segs: &[Segment],
) -> Option<crate::section_graph::SectionGraph> {
    if deck_has_plane_wave(deck) {
        return None;
    }
    let ground = crate::ground_model_from_deck(deck);
    if matches!(
        crate::ground_contact::pec_ground_contact(deck, segs, &ground),
        Ok(Some(_)) | Err(_)
    ) {
        return None;
    }
    graph_of(segs, &ground, HallenBasis::Pulse)
}

/// The section graph a solve on `segs` over `ground` takes, whatever drives it, or
/// `None`: a junction or loop the conductor paths cannot carry, or a radius step
/// they model wrongly — one `(C, D)` across the step makes the current jump (FND-252:
/// a tenth of the step's reactance or less). The one copy, read by every drive's
/// choice ([`graph_geometry`], [`planewave_graph`]).
pub(crate) fn graph_of(
    segs: &[Segment],
    ground: &crate::GroundModel,
    basis: HallenBasis,
) -> Option<crate::section_graph::SectionGraph> {
    let graph = crate::section_graph::section_graph_in(segs, basis).ok()?;
    let needed = match classify_paths(segs, ground) {
        PathRoute::Unsupported => graph.has_junction_or_loop(),
        PathRoute::NonTrivial(_) | PathRoute::Reducible => graph.has_radius_step(segs),
    };
    needed.then_some(graph)
}

/// The graph the linear basis solves `segs` on: [`graph_of`]'s, and that of any structure
/// touching perfect ground, which it does not double (FND-551).
pub(crate) fn linear_graph(
    segs: &[Segment],
    ground: &crate::GroundModel,
) -> Option<crate::section_graph::SectionGraph> {
    if matches!(ground, crate::GroundModel::PerfectConductor)
        && crate::ground_contact::touches_ground(segs)
    {
        crate::section_graph::section_graph_in(segs, HallenBasis::Linear).ok()
    } else {
        graph_of(segs, ground, HallenBasis::Linear)
    }
}

/// The currents of `graph`'s system driven by a 1 V gap at segment `src`, with
/// the deck's lumped loads as columns: what a current source scales to its
/// impressed current (`current_source::scale_to_impressed_current`).
pub(crate) fn solve_graph_unit_gap(
    deck: &NecDeck,
    segs: &[Segment],
    z_mat: &ZMatrix,
    freq_hz: f64,
    graph: &crate::section_graph::SectionGraph,
    src: usize,
    loads: &[Complex64],
) -> Result<(Vec<Complex64>, Option<f64>), crate::linear::SolveError> {
    let ground = crate::ground_model_from_deck(deck);
    let k = 2.0 * std::f64::consts::PI * freq_hz / crate::constants::C0;
    let sources = corner_sources(segs, &ground, freq_hz);
    // `z_mat` must be UNSTAMPED: the loads enter here, as columns of the graph
    // system, and nowhere else (FND-198).
    let gaps = NodeGaps::new(segs, vec![src], loads);
    let mut system =
        crate::section_graph::GraphSystem::build(z_mat, segs, graph, &sources, k, &gaps)?;
    for (p, z_l) in loads.iter().enumerate() {
        if *z_l != Complex64::new(0.0, 0.0) {
            system.add_load(p, *z_l);
        }
    }
    system.solve(&[crate::section_graph::GraphFeed {
        seg: src,
        volts: Complex64::new(1.0, 0.0),
    }])
}

/// Whether the solve that runs for this deck is a section-graph solve: the deck's
/// own graph, or — touching PEC ground — its doubled image problem's, which is
/// what `solve_hallen_routed` solves in the pulse basis (FND-162 stage 5); the linear one
/// solves every deck standing on the ground on its graph ([`linear_graph`]) and the labels
/// stay those of the deck's topology (FND-551). The one answer for the
/// route flags and the topology caveat, so neither calls a correct image-graph
/// answer unsupported.
pub(crate) fn takes_graph(deck: &NecDeck, segs: &[Segment]) -> bool {
    match crate::ground_contact::pec_ground_contact(
        deck,
        segs,
        &crate::ground_model_from_deck(deck),
    ) {
        // The image problem's receive solve takes the graph of the doubled
        // segments in free space (`plan_hallen_planewave`). Asked through
        // `graph_route`, which wants a voltage feed, it answered "no graph", so
        // a correct image-graph receive solve was captioned unsupported (FND-272).
        Ok(Some(img)) if deck_has_plane_wave(deck) => {
            planewave_graph(&img.segs, &crate::GroundModel::FreeSpace).is_some()
        }
        // The image deck carries a current source as a gap pair, so the gap
        // route is its route too.
        Ok(Some(img)) => graph_route(&img.deck, &img.segs).is_some(),
        // A plane wave is a gap on every segment of the graph system, loads
        // included as its columns (FND-197).
        _ if deck_has_plane_wave(deck) => {
            planewave_graph(segs, &crate::ground_model_from_deck(deck)).is_some()
        }
        // A current source is solved as its unit gap on the graph.
        _ if deck_has_current_source(deck) => graph_geometry(deck, segs).is_some(),
        _ => graph_route(deck, segs).is_some(),
    }
}

/// The voltage feeds of a deck as global segment indices: one per driven
/// segment, with the drive [`crate::excitation::driven_segments`] gives it
/// (FND-305). Empty for a deck whose cards do not resolve, which the solve's
/// other routes refuse by name.
fn graph_feeds(deck: &NecDeck, segs: &[Segment]) -> Vec<crate::section_graph::GraphFeed> {
    crate::excitation::driven_segments(deck, segs)
        .map(|d| d.sources())
        .unwrap_or_default()
        .into_iter()
        .map(|(seg, volts)| crate::section_graph::GraphFeed { seg, volts })
        .collect()
}

/// Every driven segment of `deck` — delta gap or current source, one per segment
/// (FND-305) — as global indices, for the gaps a node row must not extrapolate
/// across. Empty for a deck whose cards do not resolve.
pub(crate) fn feed_segments(deck: &NecDeck, segs: &[Segment]) -> Vec<usize> {
    crate::excitation::driven_segments(deck, segs)
        .map(|d| d.iter().map(|s| s.idx).collect())
        .unwrap_or_default()
}

/// Decide which Hallén solve this deck needs. The one copy of that decision.
pub fn hallen_route(deck: &NecDeck, segs: &[Segment]) -> HallenRoute {
    let drive = if deck_has_plane_wave(deck) {
        HallenDrive::PlaneWave
    } else if deck_has_current_source(deck) {
        HallenDrive::CurrentSource
    } else {
        HallenDrive::DeltaGap
    };
    // A deck touching PEC ground is solved as its doubled image problem (FND-082),
    // and the route must describe what runs: the base joins its image, so the
    // doubled structure is what decides the path basis.
    let image =
        crate::ground_contact::pec_ground_contact(deck, segs, &crate::ground_model_from_deck(deck));
    let class = match &image {
        // The image problem is solved in free space: its images are real wires.
        Ok(Some(img)) => classify_paths(&img.segs, &crate::GroundModel::FreeSpace),
        _ => classify_paths(segs, &crate::ground_model_from_deck(deck)),
    };
    // A junction, a loop or a radius step takes the section graph: a path-basis
    // solve (the device must decline it), and a junction or loop is no longer
    // unsupported. For a deck on PEC ground it is the image problem that takes it.
    let graph = takes_graph(deck, segs);
    HallenRoute {
        drive,
        paths: matches!(class, PathRoute::NonTrivial(_)) || graph,
        unsupported_topology: matches!(class, PathRoute::Unsupported) && !graph,
        graph,
    }
}

/// The slug of the route on which the linear Hallén basis is not implemented
/// yet, or `None` (FND-504, FND-505). The one refusal seam for every frontend:
/// [`solve_hallen_routed`] and [`solve_hallen_planewave_routed`] ask it before
/// any solve, when [`HallenBasis::Linear`] is asked for.
///
/// The first row that matches wins, in this order; a later PR that implements a
/// route deletes its row, and the route test's row flips in the same PR:
///
/// | # | Slug | Condition |
/// |---|---|---|
/// | 0 | `unsupported-topology` | a topology neither basis solves (degree-3+ junction, closed loop, off the section graph) |
/// | 1 | `one-segment-section` | a straight section of a single piece, between tips, bends, the ground, junctions or radius steps; not one that a closed gap tilted beside a junction, which the graph solves (FND-535) |
/// | 2 | `tapered-wire` | a wire changes radius along itself (a `GC` taper) |
/// | — | `None`: solve | wires in free space, over perfect or finite ground or standing on perfect ground, straight or bent, their cards in any order and sense, separate or meeting in junctions, closed loops and radius steps, with delta gaps, a current source or an incident plane wave, any loads and any networks between their segments |
///
/// Wires touching perfect ground (PR 9b) are solved as the free-space structure of
/// themselves and their images ([`solve_ground_contact`]), so that structure answers
/// which route is taken and row 2: a wire grounded at both ends is a loop with its image,
/// a junction on the ground is one node of twice the ends, two grounded wires are two
/// conductors, and a free wire beside a grounded one is two more, itself and its image.
/// Row 1 is the deck's own question and is asked first: a grounded riser of a single piece
/// is, doubled, a section of two that symmetry makes one, so it is judged on the sections
/// as the deck has them (PR 9 spec §15.9). Two walks ask it: the conductors' own
/// ([`crate::hallen_linear::has_single_piece_section`]), which does not know a wire that ends
/// at a junction or at a radius step, and the section graph's of the same segments, which
/// refuses such a run wherever it is.
///
/// Over a ground no wire touches, finite or perfect, the images are sources of every row
/// ([`corner_sources`]) and change nothing of what the wires are, so the rows are
/// the wires' own (PR 9d). What no basis models there, contact with a finite ground or a
/// wire below it, is refused before a solve ([`crate::validate::geometry_error`]).
///
/// Off the graph rows 1 and 2 are [`crate::hallen_linear::linear_paths`]'s, which the route
/// is built from; a taper on a section of the graph is asked for beside it
/// ([`crate::hallen_linear::has_tapered_section`]).
/// `conductor-paths` was a row until PR 8, `pec-contact` until PR 9b,
/// `several-conductors` until PR 9c, `ground-image` until PR 9d, `plane-wave` until PR 9e,
/// `section-graph` until PR 9h solved the graph in free space
/// ([`crate::hallen_linear::GraphLinear`]), and what was left of it, `section-graph-ground`
/// and `section-graph-wave`, until PR 9i.
///
/// Loads, a current source and networks have no row (PR 7): each is a gap at a
/// segment midpoint, which the route solves, a `TL` between two wires included. An
/// `EX 4` with a network is refused after this seam by
/// the pulse basis's own sentence, in both bases.
///
/// Row 0 was `None` before the linear route existed, "so the pulse basis's own
/// handling speaks"; inside the session that handling is a pulse solve, so a
/// linear request would have been answered in the pulse basis. It is refused by
/// name instead (FND-504, PR 6).
pub(crate) fn linear_unimplemented(deck: &NecDeck, segs: &[Segment]) -> Option<&'static str> {
    let route = hallen_route(deck, segs);
    let ground = crate::ground_model_from_deck(deck);
    if route.unsupported_topology {
        Some("unsupported-topology")
    } else {
        linear_geometry_unimplemented(segs, &ground)
    }
}

/// Rows 1 and 2 of [`linear_unimplemented`]'s table, whatever drives the wires: also what
/// [`plan_hallen_planewave`], which is given no deck, asks.
fn linear_geometry_unimplemented(
    segs: &[Segment],
    ground: &crate::GroundModel,
) -> Option<&'static str> {
    // What the route is built on ([`LinearRoute::new`]) and over.
    let on_route = |segs: &[Segment], ground: &crate::GroundModel| match linear_graph(segs, ground)
    {
        Some(graph) => crate::hallen_linear::has_tapered_section(segs, &graph)
            .then_some(crate::hallen_linear::TAPERED_WIRE),
        None => crate::hallen_linear::linear_paths(segs).err(),
    };
    match crate::ground_contact::doubled_segments(segs, ground) {
        Ok(Some(_)) => {
            let one_segment = matches!(
                crate::section_graph::section_graph(segs),
                Err(crate::section_graph::GraphRefusal::OneSegmentRun { .. })
            );
            if one_segment || crate::hallen_linear::has_single_piece_section(segs) {
                Some("one-segment-section")
            } else {
                on_route(segs, ground)
            }
        }
        _ => on_route(segs, ground),
    }
}

/// What the conductor-path decomposition says about a geometry.
///
/// Three outcomes, kept apart on purpose. [`nontrivial_paths`] collapses the
/// last two into `None`, which is right for the arms that only need to know
/// whether to use the path basis — and wrong for anyone who must also refuse an
/// out-of-scope topology, because "every path is trivial" and "there is no valid
/// decomposition" are opposite answers to that question. `current_source.rs`
/// distinguished them with a nested `if`/`else if` on `build_conductor_paths`;
/// this type is that distinction with a name, so the next caller cannot flatten
/// it by accident.
#[derive(Debug)]
pub(crate) enum PathRoute {
    /// At least one path is non-trivial (bent, or a reversed split): the path
    /// basis is required.
    NonTrivial(Vec<ConductorPath>),
    /// The decomposition succeeded and every path is trivial — a single straight
    /// wire, a collinear chain, a parallel array. The plain basis handles these
    /// exactly, and routing them through the path solver would change a settled
    /// answer for no reason.
    Reducible,
    /// `build_conductor_paths` refused: degree-3+ T/Y, or a closed loop.
    Unsupported,
}

/// Classify a geometry for routing. The one copy of that decision.
pub(crate) fn classify_paths(segs: &[Segment], ground: &crate::GroundModel) -> PathRoute {
    match build_conductor_paths(segs) {
        Some(ps)
            if ps.iter().any(|p| !p.is_trivial(segs))
                || needs_transverse_term(segs, &ps, ground) =>
        {
            PathRoute::NonTrivial(ps)
        }
        Some(_) => PathRoute::Reducible,
        None => PathRoute::Unsupported,
    }
}

/// Whether straight conductors need the transverse-divergence term, which only
/// the path basis carries (FND-162 stage 4, FND-171, FND-174): two conductors
/// that are not parallel, or — over a ground whose images the matrix carries — a
/// conductor not parallel to its own image (neither horizontal nor vertical).
/// Hallén's tangential kernel couples such pairs through `cos α` alone and loses
/// their scalar-potential coupling: perpendicular wires did not couple at all,
/// and a 45° dipole over ground solved to its free-space value.
fn needs_transverse_term(
    segs: &[Segment],
    paths: &[ConductorPath],
    ground: &crate::GroundModel,
) -> bool {
    let dirs: Vec<[f64; 3]> = paths
        .iter()
        .filter_map(|p| p.segs.first().map(|&m| segs[m].direction))
        .collect();
    let parallel =
        |a: [f64; 3], b: [f64; 3]| (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).abs() > 1.0 - 1e-9;
    let crossing = dirs
        .iter()
        .enumerate()
        .any(|(i, &a)| dirs[i + 1..].iter().any(|&b| !parallel(a, b)));
    let images = matches!(
        ground,
        crate::GroundModel::PerfectConductor | crate::GroundModel::SimpleFiniteGround { .. }
    );
    crossing || (images && dirs.iter().any(|&d| !parallel(d, [d[0], d[1], -d[2]])))
}

/// The conductor paths, but only when at least one is non-trivial.
///
/// A `None` here means "the plain basis will do", and deliberately does not say
/// why — see [`PathRoute`] for the caller that must know.
fn nontrivial_paths(segs: &[Segment], ground: &crate::GroundModel) -> Option<Vec<ConductorPath>> {
    match classify_paths(segs, ground) {
        PathRoute::NonTrivial(ps) => Some(ps),
        PathRoute::Reducible | PathRoute::Unsupported => None,
    }
}

/// The free-end boundary rows of every conductor path, two per path, in path order
/// and then start-before-end — the order the path solvers impose them in.
///
/// Each row extrapolates the PATH current to the physical end of the chain
/// ([`crate::linear::free_end_row`]), so it needs three things only this function
/// has together: the inner neighbour along the traversal (`segs[1]` and
/// `segs[len−2]`, which are adjacent even where a wire is walked in reverse — the
/// walk pushes that wire's segments reversed), the relative sign of end and
/// neighbour, and both segment lengths, since the neighbour may lie on a different
/// `GW` card from the end.
///
/// Public so the tests that drive the path solvers directly build their rows here
/// rather than by hand. A hand-built list was the one thing standing between those
/// tests and the old `I = 0` rows.
pub fn path_end_rows(segs: &[Segment], paths: &[ConductorPath]) -> Vec<ConstraintRow> {
    let mut rows = Vec::with_capacity(paths.len() * 2);
    for p in paths {
        let k = p.segs.len();
        debug_assert_eq!(p.free_ends, (p.segs[0], p.segs[k - 1]));
        for (e, nb) in [(0, 1), (k - 1, k.wrapping_sub(2))] {
            let end = p.segs[e];
            let inner = (k > 1).then(|| (p.segs[nb], p.signs[e] * p.signs[nb]));
            let h_inner = inner.map_or(segs[end].length, |(nb, _)| segs[nb].length);
            rows.push(crate::linear::free_end_row(
                end,
                inner,
                segs[end].length,
                h_inner,
            ));
        }
    }
    rows
}

/// The per-segment path index and the free-end rows every path arm needs.
///
/// Three copies of this loop existed — here, in the CLI's receive sweep, and in
/// `current_source.rs` — guarding a convention (which end of a path is free, in
/// what order) that only agrees while nobody edits it.
pub(crate) fn group_paths(
    segs: &[Segment],
    paths: &[ConductorPath],
) -> (Vec<usize>, Vec<ConstraintRow>) {
    let mut path_of = vec![0usize; segs.len()];
    for (pi, p) in paths.iter().enumerate() {
        for &m in &p.segs {
            path_of[m] = pi;
        }
    }
    (path_of, path_end_rows(segs, paths))
}

/// The segments whose current kinks at their midpoint, which a node row must not
/// extrapolate across (FND-270): every feed, current source and network port,
/// and a segment where the lumped load per metre steps. A uniform load (`LD 5`
/// wire loss on every segment) bends the current smoothly and kinks nothing;
/// counting it would turn the rule off on every lossy deck. The one rule, read
/// by the conductor-path rows ([`section_layout`]) and the section graph's.
#[derive(Debug, Clone, Default)]
pub(crate) struct NodeGaps {
    feeds: Vec<usize>,
    /// Load per metre of each segment; empty on an unloaded deck.
    load_per_m: Vec<Complex64>,
}

/// Which side of a degree-2 node carries the gap: the first segment list given
/// to [`NodeGaps::row`], or the second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GapSide {
    A,
    B,
}

/// The continuity row a degree-2 node takes ([`NodeGaps::row`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeRow {
    /// No gap beside the node (or one the quadratic cannot reach): the current
    /// extrapolated linearly to the node from each side is the same.
    Linear,
    /// A gap on one side only: that segment's current is the other side's
    /// quadratic extrapolation to its midpoint (FND-270).
    Extrapolate(GapSide),
    /// A gap on both node-adjacent segments (FND-278): the current between the two
    /// kinks is one arc through the node, so no current row carries information
    /// — the linear row and FND-270's extrapolation each read half the answer.
    /// The tangential vector potential is continuous instead: `A_a(s₀) = A_b(s₀)`
    /// in the two sections' homogeneous and particular terms, which at a vanishing
    /// bend is the straight solve exactly (one `(C, D)` through the node, the
    /// equal-potential row giving the other half). At a real bend it drops the
    /// jump of `A·t̂` at the corner, which the caveat says
    /// ([`joined_gaps_at_a_bend_deg`]).
    Joined,
}

impl NodeGaps {
    /// `feeds` as global segment indices; `loads` the per-segment diagonal
    /// (empty, or all zeros, on an unloaded deck).
    pub(crate) fn new(segs: &[Segment], feeds: Vec<usize>, loads: &[Complex64]) -> Self {
        let loaded = loads.len() == segs.len() && loads.iter().any(|l| l.norm() > 0.0);
        let load_per_m = if loaded {
            loads.iter().zip(segs).map(|(l, s)| l / s.length).collect()
        } else {
            Vec::new()
        };
        NodeGaps { feeds, load_per_m }
    }

    fn load_step(&self, j: usize, nbrs: &[usize]) -> bool {
        let Some(&z) = self.load_per_m.get(j) else {
            return false;
        };
        z.norm() > 0.0
            && nbrs.iter().any(|&n| {
                let zn = self.load_per_m[n];
                (z - zn).norm() > 1e-6 * z.norm().max(zn.norm())
            })
    }

    /// Whether `side[i]` is a gap, its neighbours being the segments beside it
    /// along the path, across the node for the nearest.
    fn gap_at(&self, side: &[usize], other: &[usize], i: usize) -> bool {
        let mut nbrs = vec![if i == 0 { other[0] } else { side[i - 1] }];
        nbrs.extend(side.get(i + 1));
        self.feeds.contains(&side[i]) || self.load_step(side[i], &nbrs)
    }

    /// The continuity row of a degree-2 node. `a` and `b` are each side's segments
    /// outward from the node, nearest first, up to three. Gaps on both
    /// node-adjacent segments, of any kinds — a feed, a current source, a network
    /// port, a load step — take the [`NodeRow::Joined`] row (FND-278). One gap
    /// takes its side's extrapolation when the other side can be extrapolated
    /// from; otherwise, and with no gap, the linear row: fewer than three segments
    /// beyond, or a gap on the middle point beyond, whose kink would sit inside
    /// the quadratic's span (a gap on the farthest point bounds the span and does
    /// not enter it). "The feed's side wins over a load's" was the rule for two
    /// gaps before: it extrapolated across the load's kink and read the FND-270
    /// dipole's resistance 44 % low.
    pub(crate) fn row(&self, a: &[usize], b: &[usize]) -> NodeRow {
        let (ga, gb) = (self.gap_at(a, b, 0), self.gap_at(b, a, 0));
        let side = match (ga, gb) {
            (true, true) => return NodeRow::Joined,
            (true, false) => GapSide::A,
            (false, true) => GapSide::B,
            (false, false) => return NodeRow::Linear,
        };
        let (near, far) = match side {
            GapSide::A => (a, b),
            GapSide::B => (b, a),
        };
        if far.len() >= 3 && !self.gap_at(far, near, 1) {
            NodeRow::Extrapolate(side)
        } else {
            NodeRow::Linear
        }
    }
}

/// The bend, in radians, from which a node with gaps on both sides earns a caveat
/// ([`joined_gaps_at_a_bend_deg`]): the row there drops the jump of `A·t̂` at the
/// corner, an error that grows as the square of the bend. Measured on the FND-278
/// dipole (a feed and a j1000 Ω load either side of the node, 10 segments a half),
/// the Hallén bend ratio `Z(θ)/Z(0)` against the MPIE's, which models the corner,
/// in R: 0.01 % apart at 0.01 rad, 0.04 % at 0.02, 0.23 % at 0.05, 0.91 % at 0.1,
/// 3.5 % at 0.2, 17 % at 0.5 and 41 % at 1 rad (nec2c's ratio sits within 1.4 % of
/// the MPIE's at every mesh). Below 0.1 rad (5.7°) the row's error is under the
/// mesh error the straight deck itself carries (1.3 % of converged nec2c on the
/// unloaded dipole, FND-270); from there it is not.
pub const JOINED_GAPS_CAVEAT_RAD: f64 = 0.1;

/// The largest bend, in degrees, at a node whose continuity row is
/// [`NodeRow::Joined`] on this deck — gaps on both node-adjacent segments — or
/// `None` when no node takes that row or every such node is straight to the
/// radian tolerance of [`JOINED_GAPS_CAVEAT_RAD`]. The one predicate the FND-278
/// caveat keys on, built from the same gap list the solve builds (feeds, the
/// current source, network ports, and `loads`) and the same nodes (the section
/// graph's degree-2 nodes where the graph solves the deck, the conductor paths'
/// bends otherwise). A deck on PEC ground is judged on its image problem, as the
/// solve is (FND-082), with the image's loads as the solve doubles them
/// ([`image_loads`]).
///
/// `loads` is the per-segment series-load diagonal on `segs` that the solve is
/// handed — [`crate::loads::run_load_diagonal`], `--loads-config` loads included.
/// Rebuilt here from the deck's `LD` cards it missed those, and a Laplace load
/// beside a bend solved with the joined row and no caveat (FND-288).
pub fn joined_gaps_at_a_bend_deg(
    deck: &NecDeck,
    segs: &[Segment],
    freq_hz: f64,
    loads: &[Complex64],
) -> Option<f64> {
    debug_assert_eq!(loads.len(), segs.len(), "one load per segment");
    let ground = crate::ground_model_from_deck(deck);
    if let Ok(Some(img)) = crate::ground_contact::pec_ground_contact(deck, segs, &ground) {
        return joined_gaps_at_a_bend_deg(&img.deck, &img.segs, freq_hz, &image_loads(loads));
    }
    let ports = crate::network::build_networks(deck, segs, freq_hz)
        .map(|(nets, _)| nets.ports())
        .unwrap_or_default();
    let feeds: Vec<usize> = feed_segments(deck, segs).into_iter().chain(ports).collect();
    let gaps = NodeGaps::new(segs, feeds, loads);
    let angle = |ta: [f64; 3], tb: [f64; 3]| {
        (ta[0] * tb[0] + ta[1] * tb[1] + ta[2] * tb[2])
            .clamp(-1.0, 1.0)
            .acos()
    };
    let mut worst: Option<f64> = None;
    let mut note = |bend: f64| {
        if bend >= JOINED_GAPS_CAVEAT_RAD {
            worst = Some(worst.map_or(bend, |w: f64| w.max(bend)));
        }
    };
    if let Some(graph) = graph_geometry(deck, segs) {
        for node in &graph.nodes {
            if let Some((ta, tb)) = crate::section_graph::joined_node(&graph, node, &gaps) {
                // Both tangents in the through direction, as the path's are.
                note(angle(ta, tb));
            }
        }
    } else if let Some(paths) = nontrivial_paths(segs, &ground) {
        for p in &paths {
            let starts = section_starts(segs, p, HallenBasis::Pulse);
            if !sections_fit(&starts) {
                continue;
            }
            let tangent = |i: usize| {
                let d = segs[p.segs[i]].direction;
                [d[0] * p.signs[i], d[1] * p.signs[i], d[2] * p.signs[i]]
            };
            for sec in 0..starts.len().saturating_sub(2) {
                let a: Vec<usize> = (starts[sec]..starts[sec + 1])
                    .rev()
                    .take(3)
                    .map(|i| p.segs[i])
                    .collect();
                let b: Vec<usize> = (starts[sec + 1]..starts[sec + 2])
                    .take(3)
                    .map(|i| p.segs[i])
                    .collect();
                if gaps.row(&a, &b) == NodeRow::Joined {
                    note(angle(
                        tangent(starts[sec + 1] - 1),
                        tangent(starts[sec + 1]),
                    ));
                }
            }
        }
    }
    worst.map(f64::to_degrees)
}

/// The weights of the quadratic through `xs` evaluated at `x0`: the Lagrange
/// basis, so `Σ w_j f(xs[j])` is the extrapolation a gap's node row asks for.
pub(crate) fn quadratic_weights(x0: f64, xs: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|j| {
        (0..3)
            .filter(|&l| l != j)
            .map(|l| (x0 - xs[l]) / (xs[j] - xs[l]))
            .product()
    })
}

/// [`group_paths`] with each path split into straight sections, a bend row pair
/// at every node between them and the corner term (FND-162) — for every drive.
/// The plane-wave forcing was once kept on [`group_paths`] because the incident
/// field's tangential part jumps at a bend; but the forcing is its convolution
/// with `sin(k|s − s′|)`, a superposition of delta-gap right-hand sides, smooth
/// at the node — so the bend rows hold for it as for a feed. Measured: a 90° L's
/// receive currents went from 122 % off nec2c to 3.6 % at 41 segments per arm.
///
/// `gaps` are the segments where the current's slope jumps, which the node rows
/// must not extrapolate across (FND-270, [`NodeGaps`]).
pub(crate) fn group_sections(
    segs: &[Segment],
    paths: &[ConductorPath],
    freq_hz: f64,
    ground: &crate::GroundModel,
    gaps: &NodeGaps,
) -> PathGrouping {
    let k = 2.0 * std::f64::consts::PI * freq_hz / crate::constants::C0;
    let sources = corner_sources(segs, ground, freq_hz);
    match section_layout(
        segs,
        paths,
        k,
        &sources,
        gaps,
        crate::section_graph::CORNER_PARALLEL_MIN_ROWS,
    ) {
        Some((group_of, bends)) => (group_of, path_end_rows(segs, paths), bends),
        None => {
            let (path_of, free_ends) = group_paths(segs, paths);
            (path_of, free_ends, crate::linear::BendLayout::default())
        }
    }
}

/// Whether the tangent `b` has turned against `a` by more than the solver calls
/// straight: 4.47e-5 rad, the tolerance of [`crate::corner::parallel`].
pub(crate) fn turned(a: [f64; 3], b: [f64; 3]) -> bool {
    turned_beyond(a, b, crate::corner::ONE_DIRECTION)
}

/// Two directions whose cosine is within this of 1 are one to the linear basis, 4.47e-6 rad:
/// where it cuts a section ([`straight_runs`]) and which sources its transverse term leaves
/// out ([`CornerSource::acts_on`]). An uncut turn costs 11 to 430 Ω per radian. One value
/// for both: at a cut the end terms of the pieces beside it enter ([`CornerSource::run_ends`]),
/// and without the transverse term they belong to, thick wire in short pieces moves by
/// 5.5 Ω per radian. Not finer, for the solve time of straight wires with rounded
/// coordinates (FND-575).
pub(crate) const SLIGHT_TURN: f64 = 1e-11;

fn turned_beyond(a: [f64; 3], b: [f64; 3], within: f64) -> bool {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] < 1.0 - within
}

/// Where each straight section of a chain of `n` pieces starts, closed by `n`;
/// `tangent(i)` is piece `i`'s direction along the walk. The one rule, read by the
/// path route in both bases ([`section_starts`]) and by the section graph
/// (FND-515).
///
/// A section starts at a bend, where the tangent has [`turned`] against the piece
/// before, and where it has turned against the section's own first tangent: a wire of
/// many pieces that turns by less than the tolerance at each join is not straight
/// once the turns add up. Read against the piece before alone, such a curve was one
/// section however far it turned, and up to 42 Ω wrong on a λ/2 dipole.
///
/// A cut of the second kind is not made where it would leave a section of one piece,
/// whose one row cannot fix two constants: that piece joins the section before it.
/// Only the last section before a bend or the end can be that short, since the piece
/// after a section's first is either within the tolerance of it or a bend. A single
/// piece between two bends stays a section.
///
/// The linear basis also cuts at a slight turn, under [`turned`]'s tolerance and over
/// [`SLIGHT_TURN`], where that leaves two pieces or more on
/// either side (FND-514). Without that condition the rounded coordinates of a straight
/// wire written as one card a piece would leave sections of one piece all along it, and
/// up to 0.1 % of `|Z|` with them. The pulse basis does not: its bend rows step at every
/// cut (FND-512), and it keeps its old numbers.
pub(crate) fn straight_runs(
    n: usize,
    tangent: impl Fn(usize) -> [f64; 3],
    basis: HallenBasis,
) -> Vec<usize> {
    let slight =
        |a: [f64; 3], b: [f64; 3]| basis == HallenBasis::Linear && turned_beyond(a, b, SLIGHT_TURN);
    let mut starts = vec![0usize];
    // The start of the open section, and whether a bend made it.
    let (mut open, mut at_bend) = (0, true);
    for i in 1..n {
        let t = tangent(i);
        let bend = turned(tangent(i - 1), t);
        if !bend
            && i - open >= 2
            && i + 1 < n
            && !turned(t, tangent(i + 1))
            && (slight(tangent(i - 1), t) || slight(tangent(open), t))
        {
            starts.push(i);
            // Two pieces or more on either side: nothing to undo.
            (open, at_bend) = (i, true);
            continue;
        }
        if !bend && !turned(tangent(open), t) {
            continue;
        }
        if bend && !at_bend && i - open == 1 {
            starts.pop();
        }
        starts.push(i);
        (open, at_bend) = (i, bend);
    }
    if !at_bend && n - open == 1 {
        starts.pop();
    }
    starts.push(n);
    starts
}

/// [`straight_runs`] of the conductor path `p`, as indices into `p.segs`.
pub(crate) fn section_starts(
    segs: &[Segment],
    p: &ConductorPath,
    basis: HallenBasis,
) -> Vec<usize> {
    let tangent = |i: usize| {
        let d = segs[p.segs[i]].direction;
        [d[0] * p.signs[i], d[1] * p.signs[i], d[2] * p.signs[i]]
    };
    straight_runs(p.segs.len(), tangent, basis)
}

/// How far a section's end node may lie off the line of its first tangent before the
/// section's frame is turned to meet it, as a share of the section's smallest radius
/// ([`section_tangent`]). The line's error grows as the square of that share: measured
/// on a U in the linear basis, 7.4 Ω × (offset / radius)², under 1e-9 of `|Z|` here. By
/// that measurement it could be 1.6e-4; it is not smaller, so that a straight wire whose
/// cards are rounded to 1e-7 m keeps its result to the bit.
const FRAME_OFFSET_TOL_RADII: f64 = 1e-4;

/// The direction of a section's frame: the line its transverse term is integrated
/// along, from its `start` node to its `end` node (FND-515).
///
/// That line has to meet both nodes, because the sources of the next section are
/// singular there. The `first` piece's tangent misses the far one by up to 4.47e-5 of
/// the section's length where there is an unseen turn in it: 0.13 mm of 3 m, 7.5 Ω on a U
/// of 0.1 mm wire. It is kept, to the bit, where the end node lies on its line to
/// [`FRAME_OFFSET_TOL_RADII`] of `radius`, the smallest of the section's pieces.
pub(crate) fn section_tangent(
    first: [f64; 3],
    start: [f64; 3],
    end: [f64; 3],
    radius: f64,
) -> [f64; 3] {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let chord = [0, 1, 2].map(|i| end[i] - start[i]);
    let along = dot(chord, first);
    // The offset as a vector: the difference of two squares would lose 1e-7 m of 10 m.
    let off = [0, 1, 2].map(|i| chord[i] - along * first[i]);
    if dot(off, off).sqrt() <= FRAME_OFFSET_TOL_RADII * radius {
        return first;
    }
    let len = dot(chord, chord).sqrt();
    chord.map(|x| x / len)
}

/// Whether every section has the two segments its `(C, D)` needs. One that does
/// not sends the whole deck back to one `(C, D)` per path ([`section_layout`]).
pub(crate) fn sections_fit(starts: &[usize]) -> bool {
    starts.windows(2).all(|w| w[1] - w[0] >= 2)
}

/// Whether the Hallén path solve leaves a bend unmodelled on this geometry: some
/// section is a single segment, so [`section_layout`] falls back to one `(C, D)`
/// per path, and some path does bend. The one predicate the bent-conductor caveat
/// keys on, so the warning and the solver cannot disagree about which decks the
/// bend rows and corner term reach (FND-162).
pub fn hallen_leaves_a_bend_unmodelled(segs: &[Segment], ground: &crate::GroundModel) -> bool {
    hallen_section_fallback(segs, ground).is_some_and(|starts| starts.iter().any(|s| s.len() > 2))
}

/// When the path solve falls back to one `(C, D)` per path on this geometry —
/// some straight run is a single segment — the section starts of every path, so
/// a caller can ask what the fallback loses: a bend (the bend rows) or a
/// non-parallel neighbour or image (the transverse term). `None` when the layout
/// holds or the deck does not take the path basis. The one predicate both
/// caveats key on (FND-162, FND-171).
pub fn hallen_section_fallback(
    segs: &[Segment],
    ground: &crate::GroundModel,
) -> Option<Vec<Vec<usize>>> {
    let paths = nontrivial_paths(segs, ground)?;
    let starts: Vec<Vec<usize>> = paths
        .iter()
        .map(|p| section_starts(segs, p, HallenBasis::Pulse))
        .collect();
    starts.iter().any(|s| !sections_fit(s)).then_some(starts)
}

/// A source of the transverse-divergence (corner) term: a segment, the column its
/// current lives in, and the weight that current carries.
#[derive(Debug, Clone)]
pub(crate) struct CornerSource {
    pub(crate) seg: Segment,
    pub(crate) col: usize,
    /// The piece of the wires it is, or is drawn on ([`crate::tip_current`]).
    pub(crate) piece: usize,
    pub(crate) weight: Complex64,
    /// A ground image: never one of the observing section's own pieces.
    pub(crate) image: bool,
    /// What its start and end meet.
    pub(crate) ends: [RunEnd; 2],
    /// Parallel to a section to this, it has no share in its transverse term
    /// ([`crate::corner::parallel`]).
    one_direction: f64,
}

/// What a source's end meets, for the end terms of the transverse term
/// ([`crate::corner::run_end_terms`], FND-547).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunEnd {
    /// Nothing, or one piece on the same line: no current, or no other kernel.
    Quiet,
    /// One piece at an angle, this one of the sources.
    Bend(usize),
    /// Two or more pieces.
    Branch,
}

/// Every source's [`CornerSource::ends`]. A bend is told from none far below the angle at
/// which the solve cuts a section (FND-514); inside a section it has no terms either way. An
/// image over finite ground carries `−Γ`, so that its end and its wire's would not add up to
/// a node at a foot; every foot on finite ground is refused before this. What is drawn on a
/// tip piece has no current at its outer ends, and is no wire to end at.
fn mark_run_ends(sources: &mut [CornerSource]) {
    let wires: Vec<usize> = (0..sources.len())
        .filter(|&i| sources[i].col == sources[i].piece)
        .collect();
    let joints = crate::geometry::Joints::of(wires.iter().map(|&i| &sources[i].seg));
    for (w, &i) in wires.iter().enumerate() {
        sources[i].ends = joints.ends[w].map(|q| {
            let mut others = joints.at[q].iter().map(|&o| wires[o]).filter(|&o| o != i);
            match (others.next(), others.next()) {
                (None, _) => RunEnd::Quiet,
                (Some(_), Some(_)) => RunEnd::Branch,
                (Some(o), None) => {
                    let (a, b) = (sources[i].seg.direction, sources[o].seg.direction);
                    // The sine: the cosine cannot tell a microradian from none.
                    let across = [
                        a[1] * b[2] - a[2] * b[1],
                        a[2] * b[0] - a[0] * b[2],
                        a[0] * b[1] - a[1] * b[0],
                    ];
                    if across.iter().all(|x| x.abs() < 1e-9) {
                        RunEnd::Quiet
                    } else {
                        RunEnd::Bend(o)
                    }
                }
            }
        });
    }
}

impl CornerSource {
    /// Whether this source has a share in the transverse term of the section with the
    /// frame direction `tan` and the pieces `own`: not where it is parallel to it, and
    /// not where it is one of the section's own pieces, which are straight by the
    /// section's definition however the frame lies between them (FND-515).
    pub(crate) fn acts_on(&self, tan: [f64; 3], own: &[usize]) -> bool {
        !crate::corner::parallel(tan, &self.seg, self.one_direction) && !self.is_own(own)
    }

    /// What this source gives to the section with the direction `tan` and the pieces `own`.
    pub(crate) fn share(
        &self,
        sources: &[CornerSource],
        tan: [f64; 3],
        own: &[usize],
    ) -> crate::corner::Share {
        crate::corner::Share {
            acts: self.acts_on(tan, own),
            ends: self.run_ends(sources, own),
            own: self.is_own(own),
        }
    }

    fn is_own(&self, own: &[usize]) -> bool {
        !self.image && own.contains(&self.piece)
    }

    /// The ends whose terms `[w K]` the section of the pieces `own` takes from this source,
    /// one of `sources`: every bend and branch but a bend inside the section, which is
    /// straight by its definition.
    fn run_ends(&self, sources: &[CornerSource], own: &[usize]) -> [bool; 2] {
        self.ends.map(|end| match end {
            RunEnd::Quiet => false,
            RunEnd::Bend(o) => !(self.is_own(own) && sources[o].is_own(own)),
            RunEnd::Branch => true,
        })
    }
}

/// Every source the corner term sums over on `ground`: each real segment, and —
/// over a ground whose images the matrix carries — each segment's image.
///
/// The image is the GEOMETRIC mirror (endpoints and direction reflected in
/// z = 0) carrying `−Γ` times the real current, the convention `ground_contact`
/// uses. The matrix's `image_segment` points its direction the other way from its
/// own start → end, which is right for `∫G cos α` but gives the pulse-edge charge
/// term in `corner::f_n` the wrong sign (FND-162 stage 4 design review). `Γ` is
/// the matrix's own coefficient, so the two halves of `∇·A` stay consistent.
pub(crate) fn corner_sources(
    segs: &[Segment],
    ground: &crate::GroundModel,
    freq_hz: f64,
) -> Vec<CornerSource> {
    sources_within(segs, &[], ground, freq_hz, crate::corner::ONE_DIRECTION)
}

/// [`corner_sources`] of the linear basis: of the wires and, after them in each copy, of
/// what is `drawn` on their tip pieces ([`crate::tip_current`]).
pub(crate) fn sources_with_tips(
    segs: &[Segment],
    drawn: &[crate::tip_current::Drawn],
    ground: &crate::GroundModel,
    freq_hz: f64,
) -> Vec<CornerSource> {
    sources_within(segs, drawn, ground, freq_hz, SLIGHT_TURN)
}

fn sources_within(
    segs: &[Segment],
    drawn: &[crate::tip_current::Drawn],
    ground: &crate::GroundModel,
    freq_hz: f64,
    one_direction: f64,
) -> Vec<CornerSource> {
    let one = Complex64::new(1.0, 0.0);
    let pieces = || {
        let wires = segs.iter().enumerate().map(|(j, sg)| (sg, j));
        wires
            .chain(drawn.iter().map(|d| (&d.seg, d.piece)))
            .enumerate()
    };
    let mut out: Vec<CornerSource> = pieces()
        .map(|(j, (sg, piece))| CornerSource {
            seg: sg.clone(),
            col: j,
            piece,
            weight: one,
            image: false,
            ends: [RunEnd::Quiet; 2],
            one_direction,
        })
        .collect();
    let gamma = match ground {
        crate::GroundModel::FreeSpace => {
            mark_run_ends(&mut out);
            return out;
        }
        crate::GroundModel::PerfectConductor => one,
        crate::GroundModel::SimpleFiniteGround { eps_r, sigma } => {
            crate::matrix::fresnel_reflection_scalar(freq_hz, *eps_r, *sigma)
        }
    };
    let flip = |p: [f64; 3]| [p[0], p[1], -p[2]];
    for (j, (sg, piece)) in pieces() {
        let mut m = sg.clone();
        m.start = flip(sg.start);
        m.end = flip(sg.end);
        m.midpoint = flip(sg.midpoint);
        m.direction = flip(sg.direction);
        out.push(CornerSource {
            seg: m,
            col: j,
            piece,
            weight: -gamma,
            image: true,
            ends: [RunEnd::Quiet; 2],
            one_direction,
        });
    }
    mark_run_ends(&mut out);
    out
}

/// The frame of the path section over `rows`, referenced at `(s_ref, pt, tan)`
/// (FND-456): the side the rows lie on, and the far node, the section end
/// farther from the reference.
pub(crate) fn path_frame(
    segs: &[Segment],
    p: &ConductorPath,
    rows: std::ops::Range<usize>,
    (s_ref, pt, tan): (f64, [f64; 3], [f64; 3]),
) -> crate::corner::SectionFrame {
    let (first, last) = (rows.start, rows.end - 1);
    let lo = p.s_mid[first] - segs[p.segs[first]].length / 2.0;
    let hi = p.s_mid[last] + segs[p.segs[last]].length / 2.0;
    let dir = if p.s_mid[first] >= s_ref { 1.0 } else { -1.0 };
    let sec_len: f64 = rows.clone().map(|i| segs[p.segs[i]].length).sum();
    crate::corner::SectionFrame {
        s_ref,
        pt,
        tan,
        dir,
        t_far: (dir * (lo - s_ref)).max(dir * (hi - s_ref)),
        near: 0.1 * sec_len,
    }
}

/// The smallest radius of the pieces `own` of a section.
pub(crate) fn smallest_radius(segs: &[Segment], own: &[usize]) -> f64 {
    own.iter()
        .map(|&m| segs[m].radius)
        .fold(f64::INFINITY, f64::min)
}

/// The reference of section `sec` of `p`: arc length, point and frame direction
/// ([`section_tangent`]). Its corner term is referenced at one node (FND-162 stage
/// 1b): the first section at its end node, every other at its start node.
fn section_ref(
    segs: &[Segment],
    p: &ConductorPath,
    starts: &[usize],
    sec: usize,
) -> (f64, [f64; 3], [f64; 3]) {
    // Where a listed segment starts and ends in traversal order.
    let ends = |i: usize| {
        let sg = &segs[p.segs[i]];
        if p.signs[i] > 0.0 {
            (sg.start, sg.end)
        } else {
            (sg.end, sg.start)
        }
    };
    let (first, last) = (starts[sec], starts[sec + 1] - 1);
    let (start, end) = (ends(first).0, ends(last).1);
    let d = segs[p.segs[first]].direction;
    let first_tangent = [
        d[0] * p.signs[first],
        d[1] * p.signs[first],
        d[2] * p.signs[first],
    ];
    let tan = section_tangent(
        first_tangent,
        start,
        end,
        smallest_radius(segs, &p.segs[first..=last]),
    );
    if sec == 0 {
        (p.s_mid[last] + segs[p.segs[last]].length / 2.0, end, tan)
    } else {
        (
            p.s_mid[first] - segs[p.segs[first]].length / 2.0,
            start,
            tan,
        )
    }
}

/// The corner-term entries `(row, column, value)` of one straight section of a
/// conductor path, `rows` its listed segments and `(s_ref, pt, tan)` its
/// reference (FND-162 stage 4), from every source that acts on it
/// ([`CornerSource::acts_on`]).
///
/// Entry `e` is source `e / rows.len()` (of the acting ones, in `sources`
/// order), row `e % rows.len()`: the source-outer, row-inner order of the loop
/// this replaced (FND-413), which is the order the entries are applied in
/// (`linear.rs`) and summed in by `ResidualInputs::residual`. A section whose
/// segments share one radius takes the running form, one pass per source for
/// every row ([`crate::corner::running_cs`], FND-456); any other keeps the
/// per-row form, since the kernel reads each observer's radius (FND-362).
/// With at least `par_min` segments the sources (running form) or entries
/// (per-row form) are formed across the rayon pool and collected in index
/// order; which thread forms one does not enter its bits.
fn section_corner(
    segs: &[Segment],
    p: &ConductorPath,
    rows: std::ops::Range<usize>,
    (s_ref, pt, tan): (f64, [f64; 3], [f64; 3]),
    sources: &[CornerSource],
    k: f64,
    par_min: usize,
) -> Vec<(usize, usize, Complex64)> {
    use rayon::prelude::*;
    let at = |s: f64| {
        [
            pt[0] + (s - s_ref) * tan[0],
            pt[1] + (s - s_ref) * tan[1],
            pt[2] + (s - s_ref) * tan[2],
        ]
    };
    let sec_len: f64 = rows.clone().map(|i| segs[p.segs[i]].length).sum();
    let par = segs.len() >= par_min;
    let r0 = segs[p.segs[rows.start]].radius;
    let own = &p.segs[rows.clone()];
    // Exactly one radius: a step within the junction tolerance is still a step.
    if rows.clone().all(|i| segs[p.segs[i]].radius == r0) {
        let frame = path_frame(segs, p, rows.clone(), (s_ref, pt, tan));
        let targets: Vec<f64> = rows
            .clone()
            .map(|i| frame.dir * (p.s_mid[i] - s_ref))
            .collect();
        let live: Vec<&CornerSource> = sources.iter().filter(|src| src.acts_on(tan, own)).collect();
        let pass = |src: &&CornerSource| -> Vec<(usize, usize, Complex64)> {
            let cs = crate::corner::running_cs(&frame, &src.seg, k, r0, &targets);
            rows.clone()
                .zip(targets.iter().zip(cs))
                .map(|(i, (&t, pair))| {
                    let v = crate::corner::cos_kernel(frame.dir, t, pair, k);
                    (p.segs[i], src.col, v * src.weight * p.signs[i])
                })
                .collect()
        };
        let per_source: Vec<Vec<(usize, usize, Complex64)>> = if par {
            live.par_iter().map(pass).collect()
        } else {
            live.iter().map(pass).collect()
        };
        return per_source.into_iter().flatten().collect();
    }
    // The acting sources and their breakpoints, in `sources` order.
    let live: Vec<(&CornerSource, Vec<f64>)> = sources
        .iter()
        .filter(|src| src.acts_on(tan, own))
        .map(|src| {
            let breaks: Vec<f64> =
                crate::corner::source_breaks(s_ref, pt, tan, &src.seg, 0.1 * sec_len)
                    .into_iter()
                    .flatten()
                    .collect();
            (src, breaks)
        })
        .collect();
    let n_rows = rows.len();
    let entry = |e: usize| {
        let (src, breaks) = &live[e / n_rows];
        let i = rows.start + e % n_rows;
        let s_m = p.s_mid[i];
        // The kernel reads the observing segment's radius (FND-362); the grading
        // stays on the source's, whose end it resolves.
        let obs_radius = segs[p.segs[i]].radius;
        let v = crate::corner::graded_breaks(s_ref, s_m, src.seg.radius, breaks, |s| {
            crate::corner::f_n(at(s), tan, &src.seg, k, obs_radius) * (k * (s_m - s)).cos()
        });
        (p.segs[i], src.col, v * src.weight * p.signs[i])
    };
    let total = live.len() * n_rows;
    if par {
        let mut formed = Vec::new();
        (0..total)
            .into_par_iter()
            .map(entry)
            .collect_into_vec(&mut formed);
        formed
    } else {
        (0..total).map(entry).collect()
    }
}

/// The per-segment homogeneous group, the free-end rows and the bend rows of a
/// conductor-path solve.
pub(crate) type PathGrouping = (Vec<usize>, Vec<ConstraintRow>, crate::linear::BendLayout);

/// Split each conductor path into straight sections — each with its own
/// homogeneous `(C, D)` — and build the two rows at every bend (FND-162, stage 1
/// of the reviewed design: bends only, without the corner term).
///
/// `None` when any section would be a single segment: its one collocation row
/// cannot fix two constants, and the design review marked such sections as
/// needing their own treatment, so the whole deck keeps one `(C, D)` per path.
///
/// With at least `par_min` segments the corner term is formed across the rayon
/// pool, in the same order and to the same bits (FND-413).
fn section_layout(
    segs: &[Segment],
    paths: &[ConductorPath],
    k: f64,
    sources: &[CornerSource],
    gaps: &NodeGaps,
    par_min: usize,
) -> Option<(Vec<usize>, crate::linear::BendLayout)> {
    let mut group_of = vec![0usize; segs.len()];
    let mut bends = Vec::new();
    let mut corner = Vec::new();
    let mut next_group = 0usize;
    for p in paths {
        let starts = section_starts(segs, p, HallenBasis::Pulse);
        if !sections_fit(&starts) {
            return None;
        }
        let first_group = next_group;
        for (sec, w) in starts.windows(2).enumerate() {
            for i in w[0]..w[1] {
                group_of[p.segs[i]] = first_group + sec;
            }
        }
        next_group += starts.len() - 1;
        let refs: Vec<(f64, [f64; 3], [f64; 3])> = (0..starts.len() - 1)
            .map(|sec| section_ref(segs, p, &starts, sec))
            .collect();
        // Every section, a straight single-section path included: the transverse
        // divergence of a non-parallel source does not need a shared node, only
        // a reference on this section, and the section's own (C, D) absorbs the
        // reference's constant (FND-162 stage 4, FND-171, FND-174).
        for (sec, &(s_ref, pt, tan)) in refs.iter().enumerate() {
            corner.extend(section_corner(
                segs,
                p,
                starts[sec]..starts[sec + 1],
                (s_ref, pt, tan),
                sources,
                k,
                par_min,
            ));
        }
        // A node between section `sec` and `sec + 1`: the far end of the last
        // segment of `sec`, at path arc length s_mid + h/2.
        for sec in 0..starts.len().saturating_sub(2) {
            let (ea, ia) = (starts[sec + 1] - 1, starts[sec + 1] - 2);
            let (eb, ib) = (starts[sec + 1], starts[sec + 1] + 1);
            let h = |i: usize| segs[p.segs[i]].length;
            let t_a = h(ea) / (h(ea) + h(ia));
            let t_b = h(eb) / (h(eb) + h(ib));
            // Path-frame current is sign·I; extrapolate each side to the node.
            let mut continuity = vec![
                (p.segs[ea], (1.0 + t_a) * p.signs[ea]),
                (p.segs[ia], -t_a * p.signs[ia]),
                (p.segs[eb], -(1.0 + t_b) * p.signs[eb]),
                (p.segs[ib], t_b * p.signs[ib]),
            ];
            // A gap on a node-adjacent segment kinks the current at its midpoint,
            // between that side's two extrapolation points, so the row above
            // extrapolates across the kink: a 1 % step between a straight join
            // and a 2e-4 rad bend, the feed beside the node (FND-270). Instead
            // ask the gap segment's current to equal the other section's
            // quadratic extrapolation to its midpoint, in path arc length, from
            // three points on the smooth side; the current is C¹ across the node,
            // as the potential row already assumes. Linear over 1.5 h carries the
            // curvature error (~2 %) and is worse than the row above. With too
            // few clean segments beyond, keep the row. With a gap on both sides
            // no current row holds (FND-278): the row is A-continuity instead,
            // `C_a cos ks₀ + D_a sin ks₀ + Q_a(s₀) = C_b cos ks₀ + D_b sin ks₀ +
            // Q_b(s₀)` — the particular terms of feeds, ports and loads are one
            // function along the path and cancel, as in the potential row.
            let a: Vec<usize> = (starts[sec]..starts[sec + 1]).rev().take(3).collect();
            let b: Vec<usize> = (starts[sec + 1]..starts[sec + 2]).take(3).collect();
            let global = |v: &[usize]| v.iter().map(|&i| p.segs[i]).collect::<Vec<_>>();
            let mut joined = false;
            match gaps.row(&global(&a), &global(&b)) {
                NodeRow::Linear => {}
                NodeRow::Joined => {
                    joined = true;
                    continuity = Vec::new();
                }
                NodeRow::Extrapolate(side) => {
                    let (f, pts) = match side {
                        GapSide::A => (a[0], &b),
                        GapSide::B => (b[0], &a),
                    };
                    let w = quadratic_weights(p.s_mid[f], [0, 1, 2].map(|j| p.s_mid[pts[j]]));
                    continuity = vec![(p.segs[f], p.signs[f])];
                    for (j, &pj) in pts.iter().enumerate() {
                        continuity.push((p.segs[pj], -w[j] * p.signs[pj]));
                    }
                }
            }
            let s0 = p.s_mid[ea] + h(ea) / 2.0;
            // Section `sec` referenced at its START node (not this one) carries
            // its corner integral into this potential row; the first section is
            // referenced here, so contributes nothing (FND-162 stage 1b).
            let mut phi_currents = Vec::new();
            // The joined row's share of the same integral, with the cos kernel:
            // `Q(s₀) = −∫ f_n cos k(s₀ − s″)` is section `sec`'s corner part of
            // `A_s` at this node, zero where it is referenced (corner.rs).
            let mut a_currents = Vec::new();
            if sec > 0 {
                let (s_ref, _, tan) = refs[sec];
                // Section `sec`'s running pair at this node, its far one
                // (FND-456): one pass per source. The observer is the section's
                // last segment, at this node (FND-362), whose radius the
                // pass's kernel takes; one target, so the section's other
                // radii do not enter. Only the first section is referenced at
                // its end, so `frame.dir` is +1 here.
                let mut frame = path_frame(segs, p, starts[sec]..starts[sec + 1], refs[sec]);
                let t_node = frame.dir * (s0 - s_ref);
                frame.t_far = frame.t_far.max(t_node);
                let obs_radius = segs[p.segs[ea]].radius;
                let own = &p.segs[starts[sec]..starts[sec + 1]];
                for src in sources {
                    if !src.acts_on(tan, own) {
                        continue;
                    }
                    let pair =
                        crate::corner::running_cs(&frame, &src.seg, k, obs_radius, &[t_node])[0];
                    let v = crate::corner::sin_kernel(t_node, pair, k);
                    phi_currents.push((src.col, v * src.weight));
                    if joined {
                        let q = crate::corner::cos_kernel(frame.dir, t_node, pair, k);
                        a_currents.push((src.col, -q * src.weight));
                    }
                }
            }
            bends.push(crate::linear::BendRow {
                joined,
                continuity,
                a_currents,
                phi_currents,
                group_a: first_group + sec,
                group_b: first_group + sec + 1,
                cos0: (k * s0).cos(),
                sin0: (k * s0).sin(),
            });
        }
    }
    Some((
        group_of,
        crate::linear::BendLayout {
            rows: bends,
            corner,
        },
    ))
}

/// Solve an incident plane wave on a matrix that is **already stamped**.
///
/// Split out of [`solve_hallen_routed`] because the receive-pattern sweep solves
/// the same geometry once per incidence direction and cannot use that entry
/// point: it takes `&mut ZMatrix` and adds the load columns as one-shot deltas,
/// so a per-direction call would stamp them N times. This one borrows the matrix
/// and never touches it, which is exactly what a sweep needs.
///
/// Before this existed the sweep carried its own copy of the arm below —
/// predicate, grouping, builder choice and solver dispatch — which is how
/// FND-121 was built the first time: not by anyone writing a different rule, but
/// by two copies of the same rule drifting apart later (FND-128).
///
/// The returned currents are checked finite here, so a caller needs no guard of
/// its own — see the body for why that is the seam's job and not the caller's.
///
/// `basis` is the Hallén basis asked for; one this release does not implement on
/// the deck's route is refused before any solve (FND-504).
pub fn solve_hallen_planewave_routed(
    deck: &NecDeck,
    segs: &[Segment],
    z_mat: &ZMatrix,
    freq_hz: f64,
    loads: &[Complex64],
    basis: HallenBasis,
) -> Result<Vec<Complex64>, HallenSessionError> {
    let reflected = ReflectedField::ScalarImage;
    planewave_routed(deck, segs, z_mat, freq_hz, loads, basis, reflected).map(|r| r.currents)
}

/// One answer of a receive plan.
struct Received {
    currents: Vec<Complex64>,
    /// [`HallenRouted::pivot_ratio`] of the system solved, in the pulse basis the doubled
    /// one's for wires on the ground: it is the matrix's, so every direction's is the same.
    pivot_ratio: Option<f64>,
}

/// [`solve_hallen_planewave_routed`] as the session's [`HallenRouted`], `route` being the
/// deck's.
fn planewave_routed(
    deck: &NecDeck,
    segs: &[Segment],
    z_mat: &ZMatrix,
    freq_hz: f64,
    loads: &[Complex64],
    basis: HallenBasis,
    reflected: ReflectedField,
) -> Result<HallenRouted, HallenSessionError> {
    let plan = plan_hallen_planewave(
        segs,
        freq_hz,
        &crate::ground_model_from_deck(deck),
        loads,
        &crate::loads::lumped_part(deck, segs, freq_hz, loads),
        basis,
        reflected,
    )?;
    let received = receive_on_plan(deck, segs, z_mat, freq_hz, &plan)?;
    Ok(HallenRouted {
        currents: received.currents,
        port_voltage: None,
        route: hallen_route(deck, segs),
        residual_inputs: None,
        residual: None,
        pivot_ratio: received.pivot_ratio,
        network_branch: Vec::new(),
        basis: plan.basis(),
    })
}

/// The direction-independent part of a plane-wave solve: the conductor paths and
/// their section layout, bend rows and corner term. Built once per geometry and
/// frequency by [`plan_hallen_planewave`] and reused by
/// [`solve_hallen_planewave_planned`] for every incidence direction.
///
/// The corner term costs about n² · 1500 Green's-function evaluations, and it does
/// not depend on the wave. Rebuilt per direction, a 37 × 73 receive pattern on a
/// 41-per-arm L took 264 s instead of 6 s (FND-162).
#[derive(Clone)]
pub struct PlaneWavePlan {
    paths: Option<Vec<ConductorPath>>,
    grouped: Option<PathGrouping>,
    /// A junction or loop takes the section graph (FND-162 stage 5). Its system
    /// is built on the first solve — it needs the matrix — and reused for every
    /// incidence direction after, the same saving as the path layout's.
    graph: Option<crate::section_graph::SectionGraph>,
    system: std::sync::OnceLock<Result<crate::section_graph::GraphSystem, String>>,
    /// The ground the matrix was built over: the paths' corner terms take its
    /// images (FND-170).
    matrix_ground: crate::GroundModel,
    /// The ground the incident wave reflects off. The same as `matrix_ground`,
    /// except on the doubled structure of wires touching PEC ground, whose matrix
    /// is FREE SPACE (the images are explicit wires) while the wave still reflects
    /// off PEC — keep the two apart; unified, the image half would see the direct
    /// wave alone, which is FND-170's defect over again.
    incident_ground: crate::GroundModel,
    /// Wires touching PEC ground, in the pulse basis: the solve runs on the doubled
    /// structure.
    image: Option<Box<ImagePlan>>,
    /// The per-segment series loads (deck `LD` and CLI Laplace loads), or empty
    /// for none. The graph takes them as columns of its own system; the other
    /// routes from `loaded_z` (FND-197).
    loads: Vec<Complex64>,
    /// A loaded deck off the graph: the plan's own matrix with the loads stamped
    /// for the route it takes, so the caller's matrix — stamped or not — is never
    /// read for a loaded receive.
    loaded_z: Option<std::sync::Arc<ZMatrix>>,
    /// A load list whose length is neither 0 nor the segment count.
    load_error: Option<String>,
    /// The Hallén basis the plan's solve answers in: the basis of the matrices it
    /// fills itself, and, in the pulse basis, the one the caller's matrix must carry
    /// (FND-504).
    basis: HallenBasis,
    /// The linear basis's route with its own matrix, loads stamped, on the deck's own
    /// segments. Set exactly where `basis` is `Linear`, which has no `image`; the pulse fields above are then empty and no
    /// caller's matrix is read (PR 9e).
    linear: Option<std::sync::Arc<FactoredRoute<'static>>>,
}

impl PlaneWavePlan {
    /// The Hallén basis this plan solves in (FND-504). A frontend confirms it
    /// against the basis it asked for before printing.
    pub fn basis(&self) -> HallenBasis {
        self.basis
    }
}

/// The doubled, free-space receive problem of wires touching PEC ground, which the pulse
/// basis solves (the linear one does not double them, FND-551): the
/// original segments followed by their mirror images, the free-space matrix of
/// all of them (built once per frequency, not per incidence direction), and the
/// plan for it — matrix ground free space, incident ground PEC.
#[derive(Clone)]
struct ImagePlan {
    segs: Vec<Segment>,
    n_orig: usize,
    z: std::sync::Arc<ZMatrix>,
    inner: PlaneWavePlan,
}

impl std::fmt::Debug for PlaneWavePlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlaneWavePlan")
            .field("paths", &self.paths.as_ref().map(Vec::len))
            .field("graph", &self.graph.is_some())
            .field("matrix_ground", &self.matrix_ground)
            .field("incident_ground", &self.incident_ground)
            .field("image", &self.image)
            .field(
                "loads",
                &self.loads.iter().filter(|l| l.norm() > 0.0).count(),
            )
            .field("loaded_z", &self.loaded_z.is_some())
            .field("basis", &self.basis)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for ImagePlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImagePlan")
            .field("segs", &self.segs.len())
            .field("n_orig", &self.n_orig)
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

/// Why a plane wave over `ground` cannot be solved, or `None` (FND-170). The one
/// copy, at the seam every receive solve and sweep row passes, and behind
/// `pre_solve_error`'s message:
///
/// - **A wave from below the ground plane** (θ > 90°): nec2c computes it, but the
///   result is unphysical — over finite ground |rrv| reaches 2.1 at 135° — and
///   nec2c's own pattern skips θ > 90.01° over ground. θ = 90° (grazing) solves.
/// - **A ground contact fnec cannot represent** (a wire below or in the ground
///   plane, or a doubled structure no route takes) — the same refusals, by name,
///   as a driven deck's. Wires touching PEC ground otherwise solve, on the
///   doubled structure.
pub(crate) fn plane_wave_ground_problem(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &crate::GroundModel,
) -> Option<String> {
    if !deck_has_plane_wave(deck) {
        return None;
    }
    let which = match ground {
        crate::GroundModel::FreeSpace => return None,
        crate::GroundModel::SimpleFiniteGround { .. } => "ground",
        crate::GroundModel::PerfectConductor => "perfect ground",
    };
    if let Some(theta) = plane_wave_thetas(deck).find(|t| t.to_radians().cos() < -1e-9) {
        return Some(format!(
            "an incident plane wave from θ = {theta}° arrives from below the {which} plane; \
             over ground the arrival angle must be 0°–90° (FND-170)"
        ));
    }
    crate::ground_contact::doubled_segments(segs, ground).err()
}

/// Every arrival θ a deck's plane-wave card asks for: the first, and, for a
/// receive sweep, each row `θ₀ + i·Δθ`.
fn plane_wave_thetas(deck: &NecDeck) -> impl Iterator<Item = f64> + '_ {
    deck.cards.iter().flat_map(|c| match c {
        Card::Ex(ex) if ex.kind().is_plane_wave() => {
            let (t0, dt, n) = (ex.voltage_real, ex.theta_inc, ex.tag.max(1));
            (0..n).map(|i| t0 + f64::from(i) * dt).collect::<Vec<_>>()
        }
        _ => Vec::new(),
    })
}

/// The section graph a plane-wave solve takes on `segs` over `ground`, or `None`
/// ([`graph_of`]), cut as the pulse basis cuts it. Read by the plan and by the routed
/// path's choice not to stamp loads (FND-197).
pub(crate) fn planewave_graph(
    segs: &[Segment],
    ground: &crate::GroundModel,
) -> Option<crate::section_graph::SectionGraph> {
    graph_of(segs, ground, HallenBasis::Pulse)
}

/// Build the [`PlaneWavePlan`] for `segs` at `freq_hz` over `ground` — the ground
/// the matrix was assembled with.
///
/// `basis` is the Hallén basis asked for. A geometry [`HallenBasis::Linear`] does not
/// solve is refused here by its slug, from the same rows a driven deck's is
/// ([`linear_geometry_unimplemented`]; FND-504). A linear plan holds its own matrix, so
/// the one a caller hands [`solve_hallen_planewave_planned`], a pulse fill, is not read.
///
/// `lumped` is the part of `loads` that is at a point of the wire
/// ([`crate::loads::lumped_part`]), which the linear basis gives the width of a gap (FND-588);
/// empty where there is none.
///
/// `reflected` is what the antenna's coupling to itself takes of the ground; the wave
/// arrives with its exact Fresnel reflection either way (FND-526).
pub fn plan_hallen_planewave(
    segs: &[Segment],
    freq_hz: f64,
    ground: &crate::GroundModel,
    loads: &[Complex64],
    lumped: &[Complex64],
    basis: HallenBasis,
    reflected: ReflectedField,
) -> Result<PlaneWavePlan, HallenSessionError> {
    if reflected == ReflectedField::SurfaceWave && basis == HallenBasis::Pulse {
        return Err(HallenSessionError::SurfaceWave(
            SurfaceWaveRefusal::PulseBasis,
        ));
    }
    if basis == HallenBasis::Linear {
        if let Some(route) = linear_geometry_unimplemented(segs, ground) {
            return Err(HallenSessionError::BasisUnimplemented { route });
        }
    }
    plan_checked(segs, freq_hz, ground, loads, lumped, basis, reflected)
}

/// [`plan_hallen_planewave`] once the basis is known to be implemented.
#[allow(clippy::too_many_arguments)] // one solve's inputs
fn plan_checked(
    segs: &[Segment],
    freq_hz: f64,
    ground: &crate::GroundModel,
    loads: &[Complex64],
    lumped: &[Complex64],
    basis: HallenBasis,
    reflected: ReflectedField,
) -> Result<PlaneWavePlan, HallenSessionError> {
    if !loads.is_empty() && loads.len() != segs.len() {
        let mut plan = plan_on(segs, freq_hz, ground, ground, &[], &[], basis, reflected)?;
        plan.load_error = Some(format!(
            "{} loads given for {} segments: the load list must have one entry per segment",
            loads.len(),
            segs.len()
        ));
        return Ok(plan);
    }
    // Wires touching PEC ground solve on the doubled structure in free space.
    // A contact that cannot be doubled is refused by the guard before any solve.
    // Not in the linear basis, which solves them as they stand (FND-551).
    let doubled = match basis {
        HallenBasis::Pulse => crate::ground_contact::doubled_segments(segs, ground),
        HallenBasis::Linear => Ok(None),
    };
    if let Ok(Some((doubled, n_orig))) = doubled {
        let free = crate::GroundModel::FreeSpace;
        // The doubled problem is solved on its own matrix.
        let z = std::sync::Arc::new(crate::assemble_z_matrix_with_ground(
            &doubled, freq_hz, &free,
        ));
        // The image of a series load is the same load (FND-082).
        let image_loads: Vec<Complex64> = if loads.is_empty() {
            Vec::new()
        } else {
            loads.iter().chain(loads).copied().collect()
        };
        let inner = plan_on(
            &doubled,
            freq_hz,
            &free,
            &crate::GroundModel::PerfectConductor,
            &image_loads,
            // The pulse basis, which has no width to give a gap.
            &[],
            basis,
            ReflectedField::ScalarImage,
        )?;
        let inner_basis = inner.basis;
        return Ok(PlaneWavePlan {
            paths: None,
            grouped: None,
            graph: None,
            system: std::sync::OnceLock::new(),
            matrix_ground: ground.clone(),
            incident_ground: ground.clone(),
            image: Some(Box::new(ImagePlan {
                segs: doubled,
                n_orig,
                z,
                inner,
            })),
            loads: loads.to_vec(),
            loaded_z: None,
            load_error: None,
            basis: inner_basis,
            linear: None,
        });
    }
    plan_on(
        segs, freq_hz, ground, ground, loads, lumped, basis, reflected,
    )
}

/// The plan for `segs` as they stand, its matrix over `matrix_ground` and the
/// incident wave reflecting off `incident_ground`.
#[allow(clippy::too_many_arguments)] // one solve's inputs
fn plan_on(
    segs: &[Segment],
    freq_hz: f64,
    matrix_ground: &crate::GroundModel,
    incident_ground: &crate::GroundModel,
    loads: &[Complex64],
    lumped: &[Complex64],
    basis: HallenBasis,
    reflected: ReflectedField,
) -> Result<PlaneWavePlan, HallenSessionError> {
    let ground = matrix_ground;
    if basis == HallenBasis::Linear {
        let acting = crate::hallen_linear::acting_loads(segs, freq_hz, loads, lumped);
        let mut route = LinearRoute::new(segs, ground, freq_hz, &acting)
            .map_err(|route| HallenSessionError::BasisUnimplemented { route })?;
        let mut z = route.matrix();
        if reflected == ReflectedField::SurfaceWave {
            couple_surface_wave(&mut route, &mut z, segs, ground, freq_hz)
                .map_err(HallenSessionError::SurfaceWave)?;
        }
        let paths = Some(route.paths());
        crate::stamps::stamp_hallen_load_columns(&mut z, segs, freq_hz, &acting, paths);
        route.widen_loads(&mut z, lumped);
        route.spread_loads(&mut z, loads, lumped);
        return Ok(PlaneWavePlan {
            paths: None,
            grouped: None,
            graph: None,
            system: std::sync::OnceLock::new(),
            matrix_ground: matrix_ground.clone(),
            incident_ground: incident_ground.clone(),
            image: None,
            loads: loads.to_vec(),
            loaded_z: None,
            load_error: None,
            basis: z.basis(),
            linear: Some(std::sync::Arc::new(route.into_owned().factor(&z)?)),
        });
    }
    let graph = planewave_graph(segs, ground);
    let paths = nontrivial_paths(segs, ground);
    let grouped = paths
        .as_ref()
        // No feed: the forcing is the incident field along the whole path. A
        // load step still kinks the current (FND-270).
        .map(|ps| {
            group_sections(
                segs,
                ps,
                freq_hz,
                ground,
                &NodeGaps::new(segs, vec![], loads),
            )
        });
    // Off the graph, a loaded receive solves its own matrix with the loads
    // stamped in the form the route that runs derives (FND-122).
    let loaded_z = (graph.is_none() && loads.iter().any(|l| l.norm() > 0.0)).then(|| {
        let mut z = crate::assemble_z_matrix_with_ground(segs, freq_hz, ground);
        crate::stamps::stamp_hallen_load_columns(&mut z, segs, freq_hz, loads, paths.as_deref());
        std::sync::Arc::new(z)
    });
    Ok(PlaneWavePlan {
        paths,
        grouped,
        graph,
        system: std::sync::OnceLock::new(),
        matrix_ground: matrix_ground.clone(),
        incident_ground: incident_ground.clone(),
        image: None,
        loads: loads.to_vec(),
        loaded_z,
        load_error: None,
        // Every matrix this plan fills (the loaded one, the graph's) comes from the
        // pulse assemblers; the caller's is checked against this when it is solved.
        basis: HallenBasis::Pulse,
        linear: None,
    })
}

/// [`solve_hallen_planewave_routed`] with the direction-independent work already
/// done: `plan` must come from [`plan_hallen_planewave`] on the same `segs` and
/// `freq_hz`.
pub fn solve_hallen_planewave_planned(
    deck: &NecDeck,
    segs: &[Segment],
    z_mat: &ZMatrix,
    freq_hz: f64,
    plan: &PlaneWavePlan,
) -> Result<Vec<Complex64>, HallenSessionError> {
    receive_on_plan(deck, segs, z_mat, freq_hz, plan).map(|r| r.currents)
}

/// [`solve_hallen_planewave_planned`] with what the session reports of the system.
fn receive_on_plan(
    deck: &NecDeck,
    segs: &[Segment],
    z_mat: &ZMatrix,
    freq_hz: f64,
    plan: &PlaneWavePlan,
) -> Result<Received, HallenSessionError> {
    // On the deck's own segments, before any switch to the doubled structure:
    // the images lie below the ground plane, which the guard refuses.
    if let Some(why) = plane_wave_ground_problem(deck, segs, &plan.incident_ground) {
        return Err(HallenSessionError::PlaneWave(why));
    }
    if let Some(why) = &plan.load_error {
        return Err(HallenSessionError::PlaneWave(why.clone()));
    }
    // A plan made without the loads would solve a loaded deck unloaded, silently.
    if plan.loads.is_empty() && deck.cards.iter().any(|c| matches!(c, Card::Ld(_))) {
        return Err(HallenSessionError::PlaneWave(
            "this deck has LD loads, but the receive solve was given none: pass the \
             per-segment load diagonal (FND-197)"
                .to_string(),
        ));
    }
    // The caller's matrix is solved only off the image problem, and unloaded; it
    // must carry the plan's basis (FND-504). A linear plan solves its own.
    let reads_callers = plan.image.is_none() && plan.loaded_z.is_none() && plan.linear.is_none();
    if reads_callers && z_mat.basis() != plan.basis {
        return Err(HallenSessionError::Solve(SolveError::BasisMismatch {
            matrix: z_mat.basis(),
            solver: plan.basis,
        }));
    }
    if let Some(img) = &plan.image {
        // `deck` carries this call's wave; the doubled segments and matrix are the
        // plan's. `z_mat` (the deck's own matrix) is not used.
        let mut received = solve_planewave_on_plan(deck, &img.segs, &img.z, freq_hz, &img.inner)?;
        received.currents.truncate(img.n_orig);
        return Ok(received);
    }
    solve_planewave_on_plan(deck, segs, z_mat, freq_hz, plan)
}

/// The receive solve itself, unguarded: the caller has checked the deck.
fn solve_planewave_on_plan(
    deck: &NecDeck,
    segs: &[Segment],
    z_mat: &ZMatrix,
    freq_hz: f64,
    plan: &PlaneWavePlan,
) -> Result<Received, HallenSessionError> {
    let PlaneWavePlan {
        paths,
        grouped,
        graph,
        system,
        matrix_ground,
        incident_ground,
        image: _,
        loads,
        loaded_z,
        load_error: _,
        basis: _,
        linear,
    } = plan;
    if let Some(l) = linear {
        let wave = crate::planewave::IncidentPlaneWave::of_deck(deck)
            .map_err(|e| HallenSessionError::PlaneWave(e.to_string()))?;
        let field = crate::planewave::IncidentField::new(&wave, incident_ground, freq_hz);
        let drive = crate::hallen_linear::Excitation::Wave(&field);
        let r = l.solve(drive)?;
        crate::check_currents_finite(&r.currents).map_err(HallenSessionError::NonFiniteCurrents)?;
        return Ok(Received {
            currents: r.currents,
            pivot_ratio: Some(r.pivot_ratio),
        });
    }
    let z_mat: &ZMatrix = loaded_z.as_deref().unwrap_or(z_mat);

    // A junction or loop: the wave is a gap on every segment of the graph system.
    if let Some(graph) = graph {
        // The graph system is built from the plan's OWN unstamped matrix, with the
        // loads as its columns: a caller's matrix may carry the plain basis's load
        // stamps, and a system built from it applied them in the wrong form,
        // silently — 25 % off nec2c on a loaded T (FND-197).
        // The build forms rayon work (the matrix, and the corner term since
        // FND-413). Safe while one plan is reached from one task at a time: a
        // parallel loop over a SHARED plan would let a task stolen inside this
        // init re-enter the same lock and wait on itself.
        let built = system.get_or_init(|| {
            let k = 2.0 * std::f64::consts::PI * freq_hz / crate::constants::C0;
            let z = crate::assemble_z_matrix_with_ground(segs, freq_hz, matrix_ground);
            let mut system = crate::section_graph::GraphSystem::build(
                &z,
                segs,
                graph,
                &corner_sources(segs, matrix_ground, freq_hz),
                k,
                &NodeGaps::new(segs, vec![], loads),
            )
            .map_err(|e| e.to_string())?;
            for (p, z_l) in loads.iter().enumerate() {
                if *z_l != Complex64::new(0.0, 0.0) {
                    system.add_load(p, *z_l);
                }
            }
            Ok(system)
        });
        let system = built
            .as_ref()
            .map_err(|e| HallenSessionError::PlaneWave(e.clone()))?;
        let gaps = crate::planewave::planewave_gaps(deck, segs, freq_hz, incident_ground)
            .map_err(|e| HallenSessionError::PlaneWave(e.to_string()))?;
        let (currents, pivot_ratio) = system.solve(&gaps).map_err(HallenSessionError::Solve)?;
        crate::check_currents_finite(&currents).map_err(HallenSessionError::NonFiniteCurrents)?;
        return Ok(Received {
            currents,
            pivot_ratio,
        });
    }

    let pw = match paths {
        Some(ps) => build_planewave_hallen_paths(deck, segs, freq_hz, ps, incident_ground),
        None => build_planewave_hallen(deck, segs, freq_hz, incident_ground),
    }
    .map_err(|e| HallenSessionError::PlaneWave(e.to_string()))?;

    match grouped {
        Some((group_of, free_ends, bends)) => crate::linear::solve_hallen_paths(
            z_mat,
            &pw.rhs,
            &pw.cos_vec,
            &pw.sin_vec,
            group_of,
            free_ends,
            bends,
        ),
        None => crate::linear::planewave_solution(
            z_mat,
            &pw.rhs,
            &pw.cos_vec,
            &pw.sin_vec,
            &merge_collinear_wire_endpoints(segs),
        ),
    }
    .map_err(HallenSessionError::Solve)
    .and_then(|solved| {
        // The guard belongs to the seam, not to each caller. Both of today's
        // callers happen to check — `solve_hallen_routed` at its single exit,
        // the CLI sweep before its peak reduction — and that is exactly the
        // shape FND-126 was: a per-caller guard is one missing check away from a
        // silent NaN, and this function is `pub`, so the next caller is not in
        // this repo. The outer re-check is harmless.
        crate::check_currents_finite(&solved.currents)
            .map_err(HallenSessionError::NonFiniteCurrents)?;
        Ok(Received {
            currents: solved.currents,
            pivot_ratio: solved.pivot_ratio,
        })
    })
}

/// Everything the caller needs to compute a residual for a delta-gap solve.
///
/// Present for [`HallenDrive::DeltaGap`], and for a current source in the linear
/// basis (its unit-gap solve, scaled); the plane-wave and the pulse basis's
/// current-source solves do not hand out a homogeneous constant to subtract.
#[derive(Debug, Clone)]
pub struct ResidualInputs {
    /// The solved homogeneous term per row, `cos·C + sin·D`
    /// ([`crate::linear::hallen_homogeneous`]): the residual is `Z·I − h − rhs`.
    pub homogeneous: Vec<Complex64>,
    pub rhs: Vec<Complex64>,
    /// The corner term the conductor-path solve adds to the tangential rows, as
    /// additive matrix entries `(row, col, value)` ([`crate::linear::BendLayout`]).
    /// Empty on every route without bends.
    ///
    /// Without it the residual described a system the route does not solve: on a
    /// bent path `Z·I − h − rhs` is the corner correction itself, so the 3× U read
    /// `rel_res = 0.68` and the corpus split-V 0.96 (FND-302).
    pub corner: Vec<(usize, usize, Complex64)>,
    /// The Hallén basis of the matrix the route solved ([`ZMatrix::basis`]): the
    /// residual is refused over a matrix of any other (FND-504).
    pub basis: HallenBasis,
    /// Rows the route solved beyond the matrix's `n`: the linear basis's two tip
    /// rows and two rows at each bend, or on the section graph every node's (FND-504).
    /// Empty on every pulse route, so their figures do not move.
    pub extra_rows: Vec<ResidualRow>,
}

/// One row of a solved Hallén system that is not a row of its matrix: its
/// entries against the currents, its solved homogeneous value and its
/// right-hand side. The residual is `entries·I − homogeneous − rhs`.
#[derive(Debug, Clone)]
pub struct ResidualRow {
    pub entries: Vec<Complex64>,
    pub homogeneous: Complex64,
    pub rhs: Complex64,
}

impl ResidualInputs {
    /// Inputs for a route with no corner term (the GPU-resident solve and the
    /// sinusoidal basis use this). `basis` is the basis
    /// of the matrix that was solved.
    pub fn plain(homogeneous: Vec<Complex64>, rhs: Vec<Complex64>, basis: HallenBasis) -> Self {
        Self {
            homogeneous,
            rhs,
            corner: Vec::new(),
            basis,
            extra_rows: Vec::new(),
        }
    }

    /// `(‖r‖, ‖r‖ / ‖rhs‖)` for `r = (Z + corner)·I − h − rhs` over the N Hallén
    /// rows and [`Self::extra_rows`]: the residual of the system the route
    /// actually solved, the norms over the same rows. `z` must be the
    /// matrix that was solved (loads stamped). One function for every caller, so the
    /// residual and the solve cannot describe different systems again (FND-302).
    ///
    /// [`SolveError::BasisMismatch`] when `z` carries another Hallén basis than the
    /// one the route solved in ([`Self::basis`]): a residual over a matrix that was
    /// not solved is an error, never a figure (FND-504).
    pub fn residual(&self, z: &ZMatrix, currents: &[Complex64]) -> Result<(f64, f64), SolveError> {
        if z.basis() != self.basis {
            return Err(SolveError::BasisMismatch {
                matrix: z.basis(),
                solver: self.basis,
            });
        }
        let n = z.n;
        let mut r = vec![Complex64::new(0.0, 0.0); n];
        for (row, r_row) in r.iter_mut().enumerate() {
            let mut zi = Complex64::new(0.0, 0.0);
            for (col, i_col) in currents.iter().enumerate().take(n) {
                zi += z.get(row, col) * *i_col;
            }
            *r_row = zi - self.homogeneous[row] - self.rhs[row];
        }
        for &(row, col, v) in &self.corner {
            r[row] += v * currents[col];
        }
        let mut rhs = self.rhs.clone();
        for extra in &self.extra_rows {
            let zi: Complex64 = extra.entries.iter().zip(currents).map(|(a, b)| a * b).sum();
            r.push(zi - extra.homogeneous - extra.rhs);
            rhs.push(extra.rhs);
        }
        let norm = |v: &[Complex64]| {
            v.iter()
                .map(num_complex::Complex::norm_sqr)
                .sum::<f64>()
                .sqrt()
        };
        let res = norm(&r);
        let denom = norm(&rhs);
        let rel = if denom > 0.0 { res / denom } else { res };
        Ok((res, rel))
    }
}

/// The result of a routed Hallén solve.
#[derive(Debug, Clone)]
pub struct HallenRouted {
    pub currents: Vec<Complex64>,
    /// The solved port voltage, for a current-source deck whose feedpoint is
    /// priced from it. `None` for every other drive.
    pub port_voltage: Option<Complex64>,
    pub route: HallenRoute,
    pub residual_inputs: Option<ResidualInputs>,
    /// `(abs, rel)` residual of the solved system ([`ResidualInputs::residual`]),
    /// computed once at [`solve_hallen_routed`]'s exit so every frontend can render
    /// [`crate::validate::residual_caveat`]. `None` where the route computes no
    /// residual (section graph, PEC-contact image, plane wave, a current source in
    /// the pulse basis) —
    /// "not computed", never 0 (FND-306). Costs one O(N²) product per solve.
    pub residual: Option<(f64, f64)>,
    /// The smallest pivot of the elimination over its largest, for
    /// [`crate::validate::pivot_ratio_caveat`], which every frontend prints beside the
    /// residual's caveat. The linear basis has one on every route, driven or receiving
    /// (PR 10a), and so has the pulse basis (FND-518), there the doubled structure's for
    /// wires on the ground: every system the session builds is square. `None` where one was not
    /// ([`crate::HallenSolution::pivot_ratio`]).
    pub pivot_ratio: Option<f64>,
    /// `(segment, current)` into a `TL`/`NT` network at each driven segment that
    /// is also a network port. Empty without networks.
    ///
    /// At such a port the source is in parallel with the network, so the SOURCE
    /// current is the segment current plus this branch. Use
    /// [`HallenRouted::source_current`] for a feedpoint's impedance and power;
    /// `currents` stays the wire current, which is what radiates and what the
    /// current table prints (as nec2c does).
    pub network_branch: Vec<(usize, Complex64)>,
    /// The Hallén basis the solve answered in: the tag of the matrix the arm
    /// solved ([`ZMatrix::basis`]), never the requested basis copied through. A
    /// frontend confirms it against the basis it asked for before printing
    /// ([`HallenBasis::confirm`], FND-504).
    pub basis: HallenBasis,
}

impl HallenRouted {
    /// The current the source at segment `idx` delivers: the wire current plus
    /// any network branch in parallel with it (FND-123).
    pub fn source_current(&self, idx: usize) -> Complex64 {
        self.currents[idx]
            + self
                .network_branch
                .iter()
                .filter(|(s, _)| *s == idx)
                .map(|(_, i)| *i)
                .sum::<Complex64>()
    }

    /// [`Self::currents`] with every driven segment's network branch added — the
    /// vector a frontend hands to its feedpoint impedance and input-power code.
    pub fn source_currents(&self) -> Vec<Complex64> {
        let mut out = self.currents.clone();
        for (s, i) in &self.network_branch {
            out[*s] += i;
        }
        out
    }
}

/// Errors a routed solve can raise, in the caller's terms.
#[derive(Debug)]
pub enum HallenSessionError {
    Excitation(String),
    PlaneWave(String),
    CurrentSource(CurrentSourceError),
    Solve(SolveError),
    /// The solve returned, but not with numbers (FND-126).
    NonFiniteCurrents(crate::NonFiniteCurrents),
    /// A `TL`/`NT` network could not be built or solved, or is combined with a
    /// drive the network solve does not support yet (FND-123).
    Network(String),
    /// The basis asked for is not implemented on this deck's route yet; `route`
    /// is the route's slug (FND-504, FND-505).
    BasisUnimplemented {
        route: &'static str,
    },
    /// The deck cannot be solved with the surface wave of its ground (FND-526).
    SurfaceWave(SurfaceWaveRefusal),
}

impl std::fmt::Display for HallenSessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Excitation(m) | Self::PlaneWave(m) | Self::Network(m) => write!(f, "{m}"),
            Self::CurrentSource(e) => write!(f, "{e}"),
            Self::Solve(e) => write!(f, "{e}"),
            Self::NonFiniteCurrents(e) => write!(f, "{e}"),
            Self::SurfaceWave(e) => write!(f, "not solved with the ground's surface wave: {e}"),
            Self::BasisUnimplemented { route } => write!(
                f,
                "the linear Hallén basis is not implemented for this deck's route ({route}) \
                 yet (FND-504, FND-505); solve it in the pulse basis: \
                 `fnec --hallen-basis pulse`, or in Python `hallen_basis=\"pulse\"`"
            ),
        }
    }
}

impl std::error::Error for HallenSessionError {}

/// Solve a deck with whichever member of the Hallén family it needs.
///
/// This is the entry point every frontend uses. It performs the CPU solve; a
/// caller with a device fast path for one specific route (the CLI's
/// GPU-resident delta-gap fill+solve) should ask [`hallen_route`] first and take
/// its own path only for the route it actually supports, rather than repeating
/// the routing decision.
///
/// `basis` is the Hallén basis asked for, a required argument (FND-504): a route
/// this release does not implement in it is refused before any solve
/// ([`HallenSessionError::BasisUnimplemented`]), and [`HallenRouted::basis`] says
/// which basis the solve answered in.
pub fn solve_hallen_routed(
    deck: &NecDeck,
    segs: &[Segment],
    z_mat: &mut ZMatrix,
    freq_hz: f64,
    loads: &[Complex64],
    basis: HallenBasis,
) -> Result<HallenRouted, HallenSessionError> {
    if basis == HallenBasis::Linear {
        if let Some(route) = linear_unimplemented(deck, segs) {
            return Err(HallenSessionError::BasisUnimplemented { route });
        }
    }
    let mut routed = match image_problem(deck, segs)? {
        // The linear basis has the images as sources and the feet as nodes (FND-551).
        Some(img) if basis == HallenBasis::Pulse => {
            solve_ground_contact(deck, segs, &img, z_mat, freq_hz, loads)?
        }
        _ => solve_hallen_routed_inner(
            deck,
            segs,
            z_mat,
            freq_hz,
            loads,
            basis,
            ReflectedField::ScalarImage,
        )?,
    };
    finish(&mut routed, z_mat)?;
    Ok(routed)
}

/// [`solve_hallen_routed`] in the linear basis with the whole field a real ground reflects,
/// its surface wave included, in the system that is solved (FND-526,
/// [`crate::surface_wave`]): every current, voltage and impedance is that antenna's.
///
/// `z_mat` is the matrix of the default ground model, as for [`solve_hallen_routed`], and
/// leaves as the one that was solved.
pub fn solve_hallen_with_surface_wave(
    deck: &NecDeck,
    segs: &[Segment],
    z_mat: &mut ZMatrix,
    freq_hz: f64,
    loads: &[Complex64],
) -> Result<HallenRouted, HallenSessionError> {
    let refused = HallenSessionError::SurfaceWave;
    if let Some(route) = linear_unimplemented(deck, segs) {
        return Err(HallenSessionError::BasisUnimplemented { route });
    }
    surface_wave_ground(segs, &crate::ground_model_from_deck(deck)).map_err(refused)?;
    let basis = HallenBasis::Linear;
    let mut routed = solve_hallen_routed_inner(
        deck,
        segs,
        z_mat,
        freq_hz,
        loads,
        basis,
        ReflectedField::SurfaceWave,
    )?;
    finish(&mut routed, z_mat)?;
    Ok(routed)
}

/// [`solve_hallen_routed`] over the ground `asked` comes to ([`GroundSolved::plan`]): with the
/// surface wave where it was asked for and the segments take it. The one choice between the
/// two solves, for every frontend.
#[allow(clippy::too_many_arguments)] // one solve's inputs and the ground asked for
pub fn solve_hallen_over_ground(
    deck: &NecDeck,
    segs: &[Segment],
    z_mat: &mut ZMatrix,
    freq_hz: f64,
    loads: &[Complex64],
    basis: HallenBasis,
    asked: GroundSolver,
) -> Result<(HallenRouted, GroundSolved), HallenSessionError> {
    let ground = crate::ground_model_from_deck(deck);
    let solved = GroundSolved::plan(asked, basis, segs, &ground, freq_hz);
    let routed = match solved {
        GroundSolved::SurfaceWave(_) => {
            solve_hallen_with_surface_wave(deck, segs, z_mat, freq_hz, loads)?
        }
        _ => solve_hallen_routed(deck, segs, z_mat, freq_hz, loads, basis)?,
    };
    Ok((routed, solved))
}

/// What every routed solve leaves through: the check of its currents, and its residual
/// against `z_mat` as solved.
fn finish(routed: &mut HallenRouted, z_mat: &ZMatrix) -> Result<(), HallenSessionError> {
    // One exit, guarded once. The inner function returns from three arms, and a
    // check per arm is three chances to add a fourth arm without one (FND-126).
    crate::check_currents_finite(&routed.currents)
        .map_err(HallenSessionError::NonFiniteCurrents)?;
    // The residual at the same single exit, against `z_mat` as solved (the paths
    // basis stamps its load columns into it in place), so the CLI, GUI, worker
    // and bindings all see the one figure `validate::residual_caveat` judges
    // (FND-302).
    routed.residual = routed
        .residual_inputs
        .as_ref()
        .map(|ri| ri.residual(z_mat, &routed.currents))
        .transpose()
        .map_err(HallenSessionError::Solve)?;
    Ok(())
}

/// The refusal of a `TL`/`NT` network under a drive other than a voltage source (FND-123).
fn networks_need_a_gap(drive: HallenDrive) -> HallenSessionError {
    HallenSessionError::Network(format!(
        "TL/NT networks are supported with voltage (delta-gap) sources only; \
         this deck is driven by a {}",
        match drive {
            HallenDrive::PlaneWave => "plane wave",
            _ => "current source",
        }
    ))
}

/// The image problem when the deck has wires touching PEC ground (FND-082).
fn image_problem(
    deck: &NecDeck,
    segs: &[Segment],
) -> Result<Option<crate::ground_contact::ImageProblem>, HallenSessionError> {
    crate::ground_contact::pec_ground_contact(deck, segs, &crate::ground_model_from_deck(deck))
        .map_err(HallenSessionError::Excitation)
}

/// The image problem's load diagonal from the deck's: the image of a series load
/// is the same load, and the images follow the originals (`pec_ground_contact`).
/// One function for the solve and the FND-278 caveat, so the caveat judges the
/// image with the loads the solve stamps — `--loads-config` loads included, which
/// the image deck's cards cannot carry (FND-288).
pub(crate) fn image_loads(loads: &[Complex64]) -> Vec<Complex64> {
    let mut image = loads.to_vec();
    image.extend_from_slice(loads);
    image
}

/// A PEC-ground deck with ground contact, solved in the pulse basis as its doubled
/// free-space image problem (FND-082). The caller's PEC-kernel matrix is not used: the image is in
/// the geometry now, so the matrix is the free-space one of the doubled segments.
/// Returns the original segments' currents only; everything downstream (patterns
/// with the PEC ground model, the current table, the feedpoint) works on those.
fn solve_ground_contact(
    deck: &NecDeck,
    segs: &[Segment],
    img: &crate::ground_contact::ImageProblem,
    z_mat: &ZMatrix,
    freq_hz: f64,
    loads: &[Complex64],
) -> Result<HallenRouted, HallenSessionError> {
    let basis = HallenBasis::Pulse;
    let route = hallen_route(deck, segs);
    // A plane wave goes through the one receive seam, on the deck's own segments:
    // its plan doubles them itself. Solved here through `img.deck` instead, the
    // wave would take the image deck's ground — free space, its GN card stripped
    // — and the image half would see the direct wave alone (FND-170).
    // Not with a network, which that seam knows nothing of: it is refused as off the
    // ground, not left out in silence (FND-553).
    let has_networks = deck.cards.iter().any(|c| {
        matches!(
            c,
            nec_model::card::Card::Tl(_) | nec_model::card::Card::Nt(_)
        )
    });
    match route.drive {
        HallenDrive::DeltaGap => {}
        // The image deck carries it as a gap pair (`pec_ground_contact`); scaled
        // below. With networks it is refused, as everywhere (FND-123).
        HallenDrive::CurrentSource if !has_networks => {}
        HallenDrive::PlaneWave if !has_networks => {
            let reflected = ReflectedField::ScalarImage;
            return planewave_routed(deck, segs, z_mat, freq_hz, loads, basis, reflected);
        }
        HallenDrive::CurrentSource | HallenDrive::PlaneWave => {
            return Err(networks_need_a_gap(route.drive));
        }
    }
    let image_loads = image_loads(loads);
    let mut z = crate::assemble_z_matrix_with_ground(
        &img.segs,
        freq_hz,
        &crate::geometry::GroundModel::FreeSpace,
    );
    // The doubled problem's own matrix: the routed result carries its tag.
    let mut routed = solve_hallen_routed_inner(
        &img.deck,
        &img.segs,
        &mut z,
        freq_hz,
        &image_loads,
        basis,
        ReflectedField::ScalarImage,
    )?;
    if route.drive == HallenDrive::CurrentSource {
        // The doubled problem was driven by the unit gap pair; scale it so the
        // source segment carries the impressed current. Originals come first, so
        // the source's index is the deck's own.
        let cs = deck
            .cards
            .iter()
            .find_map(|c| match c {
                Card::Ex(ex) if ex.kind() == ExcitationKind::CurrentSource => Some(ex),
                _ => None,
            })
            .ok_or(HallenSessionError::CurrentSource(
                CurrentSourceError::NoCurrentSource,
            ))?;
        let src = crate::find_deck_segment(segs, cs.tag, cs.segment).ok_or(
            HallenSessionError::CurrentSource(CurrentSourceError::NoCurrentSource),
        )?;
        let i0 = Complex64::new(cs.voltage_real, cs.voltage_imag);
        let (currents, port_voltage) = crate::current_source::scale_to_impressed_current(
            routed.currents,
            src,
            i0,
            cs.tag,
            cs.segment,
        )
        .map_err(HallenSessionError::CurrentSource)?;
        routed.currents = currents;
        routed.port_voltage = Some(port_voltage);
    }
    routed.currents.truncate(img.n_orig);
    // The image ports are driven too; only the deck's own ports are reported.
    routed.network_branch.retain(|&(seg, _)| seg < img.n_orig);
    // The residual inputs describe the doubled system; keeping them beside
    // truncated currents would compare vectors of different problems.
    routed.residual_inputs = None;
    routed.route = route;
    Ok(routed)
}

fn solve_hallen_routed_inner(
    deck: &NecDeck,
    segs: &[Segment],
    z_mat: &mut ZMatrix,
    freq_hz: f64,
    loads: &[Complex64],
    basis: HallenBasis,
    // Of the linear basis only; `None` leaves the ground to the matrix.
    reflected: ReflectedField,
) -> Result<HallenRouted, HallenSessionError> {
    let route = hallen_route(deck, segs);
    let ground = crate::ground_model_from_deck(deck);
    // The graph solve takes the lumped loads as columns of its own system — the
    // gap each load's current drives — and returns before the path basis stamps
    // them into `z_mat` (FND-162 stage 5). `loads` is the per-segment diagonal:
    // all zeros, not empty, on an unloaded deck.
    //
    // The pulse basis's graph. The linear basis has its own ([`LinearRoute`]), below.
    if let Some(graph) = graph_route(deck, segs).filter(|_| basis == HallenBasis::Pulse) {
        let k = 2.0 * std::f64::consts::PI * freq_hz / crate::constants::C0;
        let sources = corner_sources(segs, &ground, freq_hz);
        // TL/NT networks by superposition (FND-123): the response to a unit gap
        // at each undriven port, from the same system — exact, because the
        // least-squares solution is linear in the forcing for a fixed matrix. So
        // the ports are gaps of the system's node rows, as the feeds are (FND-270).
        let (networks, _) = crate::network::build_networks(deck, segs, freq_hz)
            .map_err(HallenSessionError::Network)?;
        let feeds = graph_feeds(deck, segs);
        let gaps = NodeGaps::new(
            segs,
            feeds
                .iter()
                .map(|f| f.seg)
                .chain(networks.ports())
                .collect(),
            loads,
        );
        let mut system =
            crate::section_graph::GraphSystem::build(z_mat, segs, &graph, &sources, k, &gaps)
                .map_err(HallenSessionError::Solve)?;
        for (p, z_l) in loads.iter().enumerate() {
            if *z_l != Complex64::new(0.0, 0.0) {
                system.add_load(p, *z_l);
            }
        }
        let (currents, pivot_ratio) = system.solve(&feeds).map_err(HallenSessionError::Solve)?;
        if networks.is_empty() {
            return Ok(HallenRouted {
                currents,
                port_voltage: None,
                route,
                residual_inputs: None,
                residual: None,
                pivot_ratio,
                network_branch: Vec::new(),
                basis: z_mat.basis(),
            });
        }
        let driven: Vec<(usize, Complex64)> = graph_feeds(deck, segs)
            .iter()
            .map(|f| (f.seg, f.volts))
            .collect();
        let net = crate::network::solve_with_networks(&networks, &driven, &currents, |q| {
            system
                .solve(&[crate::section_graph::GraphFeed {
                    seg: q,
                    volts: Complex64::new(1.0, 0.0),
                }])
                .map(|(currents, _)| currents)
                .map_err(HallenSessionError::Solve)
        })
        .map_err(|e| match e {
            crate::network::NetworkSolveError::Solve(e) => e,
            crate::network::NetworkSolveError::Singular => HallenSessionError::Network(
                "the TL/NT networks leave a port voltage undetermined (singular port system)"
                    .to_string(),
            ),
        })?;
        return Ok(HallenRouted {
            currents: net.currents,
            port_voltage: None,
            route,
            residual_inputs: None,
            residual: None,
            pivot_ratio,
            network_branch: net.driven_branch,
            basis: z_mat.basis(),
        });
    }
    let paths = if route.paths {
        nontrivial_paths(segs, &ground)
    } else {
        None
    };

    // Lumped series loads enter as matrix *columns*, not diagonal terms, and the
    // coordinate they use must match the basis that will run — which is why this
    // happens here, after the route is known, rather than in `DeckStamps::apply`
    // where the basis is not yet decided (FND-122).
    //
    // These are deltas: call once per matrix, exactly as the old `apply` was.
    //
    // Not for a current source on the section graph: the graph takes the loads as
    // columns of its own system, so stamped here too they applied twice — 153.7 −
    // j1530 Ω under EX 4 against the voltage source's 85.5 − j1536 on a loaded T
    // (FND-198).
    let cs_graph = (route.drive == HallenDrive::CurrentSource && basis == HallenBasis::Pulse)
        .then(|| graph_geometry(deck, segs))
        .flatten();
    if let Some(graph) = &cs_graph {
        // Ahead of the networks check below, so it is made here too (FND-123).
        let (networks, _) = crate::network::build_networks(deck, segs, freq_hz)
            .map_err(HallenSessionError::Network)?;
        if !networks.is_empty() {
            return Err(HallenSessionError::Network(
                "TL/NT networks are supported with voltage (delta-gap) sources only; this deck \
                 is driven by a current source"
                    .to_string(),
            ));
        }
        let (tag, seg, i0) = first_current_source(deck)
            .ok_or_else(|| HallenSessionError::Excitation("no current source in deck".into()))?;
        let src = crate::find_deck_segment(segs, tag, seg).ok_or(
            HallenSessionError::CurrentSource(CurrentSourceError::NoCurrentSource),
        )?;
        let (unit, pivot_ratio) =
            solve_graph_unit_gap(deck, segs, z_mat, freq_hz, graph, src, loads)
                .map_err(HallenSessionError::Solve)?;
        let (currents, port_voltage) =
            crate::current_source::scale_to_impressed_current(unit, src, i0, tag, seg)
                .map_err(HallenSessionError::CurrentSource)?;
        return Ok(HallenRouted {
            currents,
            port_voltage: Some(port_voltage),
            route,
            residual_inputs: None,
            residual: None,
            pivot_ratio,
            network_branch: Vec::new(),
            basis: z_mat.basis(),
        });
    }
    // The linear route (FND-504). Its matrix replaces the caller's in place BEFORE
    // the loads are stamped, so the one stamp below lands in the matrix that is
    // solved, and the residual at the single exit and any frontend that reads the
    // matrix after the solve see that matrix, tagged `Linear`. Its tip rows, which are
    // not rows of the matrix, take their share of the loads in `LinearRoute::new`.
    //
    // `linear_unimplemented` let only what `LinearRoute` solves through; its constructor
    // names the route it does not solve rather than trust that.
    //
    // A plane wave's route is its plan's, matrix and loads included
    // ([`planewave_routed`]): nothing here is solved for it.
    let received = route.drive == HallenDrive::PlaneWave;
    let lumped = (basis == HallenBasis::Linear && !received)
        .then(|| crate::loads::lumped_part(deck, segs, freq_hz, loads));
    let acting = lumped
        .as_ref()
        .map(|lumped| crate::hallen_linear::acting_loads(segs, freq_hz, loads, lumped));
    let linear = if let Some(acting) = &acting {
        let mut linear = LinearRoute::new(segs, &ground, freq_hz, acting)
            .map_err(|route| HallenSessionError::BasisUnimplemented { route })?;
        *z_mat = linear.matrix();
        if reflected == ReflectedField::SurfaceWave {
            couple_surface_wave(&mut linear, z_mat, segs, &ground, freq_hz)
                .map_err(HallenSessionError::SurfaceWave)?;
        }
        Some(linear)
    } else {
        None
    };
    // The coordinate of the basis that runs: the linear route's own paths, else the
    // pulse route's.
    let stamp_paths = match &linear {
        Some(l) => Some(l.paths()),
        None => paths.as_deref(),
    };
    let stamped = acting.as_deref().unwrap_or(loads);
    crate::stamps::stamp_hallen_load_columns(z_mat, segs, freq_hz, stamped, stamp_paths);
    if let (Some(l), Some(lumped)) = (&linear, &lumped) {
        l.widen_loads(z_mat, lumped);
        l.spread_loads(z_mat, loads, lumped);
    }

    let (networks, _) =
        crate::network::build_networks(deck, segs, freq_hz).map_err(HallenSessionError::Network)?;
    // The pulse basis's path grouping, built once and shared by every arm below, the networks'
    // unit-gap port solves included: so every feed, port and load step is a gap
    // its node rows must not extrapolate across (FND-270).
    let feeds: Vec<usize> = feed_segments(deck, segs)
        .into_iter()
        .chain(networks.ports())
        .collect();
    let gaps = NodeGaps::new(segs, feeds, loads);
    // The linear basis has its own rows at a bend and its own transverse term.
    let grouped = paths
        .as_ref()
        .filter(|_| basis == HallenBasis::Pulse)
        .map(|ps| group_sections(segs, ps, freq_hz, &ground, &gaps));
    if !networks.is_empty() && route.drive != HallenDrive::DeltaGap {
        // Refused rather than approximated (FND-123). A plane wave is not a port
        // drive: its responses come from the receive solve, a separate
        // least-squares system from the unit-gap solves, and superposing across
        // two systems is not exact. A current source would need its rescaling
        // redone through the network.
        return Err(networks_need_a_gap(route.drive));
    }

    // Once, for every drive below, and after the loads are stamped: the factors are the
    // loaded matrix's.
    let linear = linear.map(|l| l.factor(z_mat)).transpose()?;
    match route.drive {
        HallenDrive::PlaneWave => {
            // The arm itself lives in `solve_hallen_planewave_routed`, because
            // the receive sweep needs it without the load stamping above.
            planewave_routed(deck, segs, z_mat, freq_hz, loads, basis, reflected)
        }
        HallenDrive::CurrentSource => {
            solve_current_source(deck, segs, z_mat, freq_hz, route, &grouped, &linear)
        }
        HallenDrive::DeltaGap => solve_delta_gap(
            deck, segs, z_mat, freq_hz, route, &paths, &grouped, &networks, &linear,
        ),
    }
}

/// What a solve of the delta-gap arm responds to.
#[derive(Clone, Copy)]
enum Drive {
    /// The deck's own voltage sources.
    Deck,
    /// 1 V across the gap of one segment and nothing else: a network port's response.
    UnitGap(usize),
}

/// One response of a delta-gap solve: the currents, and the right-hand side,
/// homogeneous term and extra rows of the system they solve ([`ResidualInputs`]).
struct Response {
    currents: Vec<Complex64>,
    homogeneous: Vec<Complex64>,
    rhs: Vec<Complex64>,
    extra_rows: Vec<ResidualRow>,
    pivot_ratio: Option<f64>,
}

impl From<crate::hallen_linear::LinearResponse> for Response {
    fn from(r: crate::hallen_linear::LinearResponse) -> Self {
        Self {
            currents: r.currents,
            homogeneous: r.homogeneous,
            rhs: r.rhs,
            extra_rows: r.extra_rows,
            pivot_ratio: Some(r.pivot_ratio),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn solve_delta_gap(
    deck: &NecDeck,
    segs: &[Segment],
    z_mat: &ZMatrix,
    freq_hz: f64,
    route: HallenRoute,
    paths: &Option<Vec<ConductorPath>>,
    grouped: &Option<PathGrouping>,
    networks: &crate::network::Networks,
    linear: &Option<FactoredRoute>,
) -> Result<HallenRouted, HallenSessionError> {
    let build_rhs = |d: &NecDeck| {
        match paths {
            Some(ps) => build_hallen_rhs_paths(d, segs, freq_hz, ps),
            None => build_hallen_rhs(d, segs, freq_hz),
        }
        .map_err(|e| HallenSessionError::Excitation(e.to_string()))
    };

    // The one solve every response goes through: same matrix (loads already
    // stamped, once), same constraints. The network superposition below is exact
    // only because every response comes from here.
    let endpoints_and_junctions = if grouped.is_some() {
        None
    } else {
        Some(merged_grouping(segs))
    };
    let solve = |r: &crate::excitation::HallenRhs| {
        match (grouped, &endpoints_and_junctions) {
            (Some((path_of, free_ends, bends)), _) => solve_hallen_paths(
                z_mat, &r.rhs, &r.cos_vec, &r.sin_vec, path_of, free_ends, bends,
            ),
            (None, Some((endpoints, junctions))) => {
                solve_hallen(z_mat, &r.rhs, &r.cos_vec, &r.sin_vec, endpoints, junctions)
            }
            (None, None) => unreachable!("one of the two groupings is always built"),
        }
        .map_err(HallenSessionError::Solve)
    };

    // The homogeneous term per row, through the evaluator that shares the solvers'
    // column map (FND-158).
    let homogeneous_of = |r: &crate::excitation::HallenRhs, c: &[Complex64]| match (
        grouped,
        &endpoints_and_junctions,
    ) {
        (Some((path_of, _, _)), _) => {
            crate::linear::hallen_homogeneous_paths(&r.cos_vec, &r.sin_vec, c, path_of)
        }
        (None, Some((endpoints, junctions))) => {
            crate::linear::hallen_homogeneous(&r.cos_vec, &r.sin_vec, c, endpoints, junctions)
        }
        (None, None) => unreachable!("one of the two groupings is always built"),
    };
    // The response to one drive, in the basis that runs, with what the residual needs
    // of the system it solved.
    let respond = |drive: Drive| -> Result<Response, HallenSessionError> {
        if let Some(linear) = linear {
            let sources = match drive {
                Drive::Deck => crate::excitation::delta_gap_sources(deck, segs)
                    .map_err(|e| HallenSessionError::Excitation(e.to_string()))?,
                Drive::UnitGap(q) => vec![(q, Complex64::new(1.0, 0.0))],
            };
            return Ok(linear.solve(&sources)?.into());
        }
        let r = match drive {
            Drive::Deck => build_rhs(deck)?,
            Drive::UnitGap(q) => build_rhs(&unit_gap_deck(deck, &segs[q]))?,
        };
        let s = solve(&r)?;
        Ok(Response {
            homogeneous: homogeneous_of(&r, &s.c_hom_per_wire),
            currents: s.currents,
            rhs: r.rhs,
            extra_rows: Vec::new(),
            pivot_ratio: s.pivot_ratio,
        })
    };
    let base = respond(Drive::Deck)?;
    let mut residual = ResidualInputs {
        homogeneous: base.homogeneous,
        rhs: base.rhs,
        // The solve added these to its matrix (`solve_hallen_paths`); the residual
        // must too, or it measures the corner term instead of the solve (FND-302).
        corner: match (linear, grouped) {
            (Some(l), _) => l.corner().to_vec(),
            (None, Some((_, _, bends))) => bends.corner.clone(),
            (None, None) => Vec::new(),
        },
        basis: z_mat.basis(),
        extra_rows: base.extra_rows,
    };
    if networks.is_empty() {
        return Ok(HallenRouted {
            currents: base.currents,
            port_voltage: None,
            route,
            residual_inputs: Some(residual),
            residual: None,
            // The system's, whatever drives it.
            pivot_ratio: base.pivot_ratio,
            network_branch: Vec::new(),
            basis: z_mat.basis(),
        });
    }

    // Networks (FND-123): the structure's response to a unit gap at each
    // undriven port, from a deck identical but for its sources, so the gap is
    // built by the same code (and the same path signs) as a real feed.
    // One entry per driven segment, from the owner (FND-305), so the network's
    // first-match lookup of a port's drive (`network::solve_with_networks`) sees
    // the drive the structure was solved with. A port on a segment more than one
    // card drives is refused before a solve (`validate::network_on_multiply_fed_segment_error`).
    let driven: Vec<(usize, Complex64)> = crate::excitation::driven_segments(deck, segs)
        .map_err(|e| HallenSessionError::Excitation(e.to_string()))?
        .sources();
    let mut units: Vec<Response> = Vec::new();
    let net = crate::network::solve_with_networks(networks, &driven, &base.currents, |q| {
        let unit = respond(Drive::UnitGap(q))?;
        let currents = unit.currents.clone();
        units.push(unit);
        Ok::<_, HallenSessionError>(currents)
    })
    .map_err(|e| match e {
        crate::network::NetworkSolveError::Solve(e) => e,
        crate::network::NetworkSolveError::Singular => HallenSessionError::Network(
            "the TL/NT networks leave a port voltage undetermined (singular port system)"
                .to_string(),
        ),
    })?;

    // Superpose the right-hand side and the homogeneous term with the same
    // weights, so the continuity diagnostic describes the system actually solved —
    // the linear basis's tip rows included (FND-504).
    for (unit, (_, v)) in units.iter().zip(&net.undriven) {
        for (a, b) in residual.rhs.iter_mut().zip(&unit.rhs) {
            *a += v * b;
        }
        for (a, b) in residual.homogeneous.iter_mut().zip(&unit.homogeneous) {
            *a += v * b;
        }
        for (a, b) in residual.extra_rows.iter_mut().zip(&unit.extra_rows) {
            a.rhs += v * b.rhs;
            a.homogeneous += v * b.homogeneous;
        }
    }
    Ok(HallenRouted {
        currents: net.currents,
        port_voltage: None,
        route,
        residual_inputs: Some(residual),
        residual: None,
        // The system's, whatever drives it.
        pivot_ratio: base.pivot_ratio,
        network_branch: net.driven_branch,
        basis: z_mat.basis(),
    })
}

/// `(merged conductor endpoints, junction rows between different conductors)`.
pub type MergedGrouping = (Vec<(usize, usize)>, Vec<(usize, usize, f64)>);

/// The merged-conductor grouping every plain Hallén solve uses: collinear `GW`
/// runs merged into one conductor each, and a junction row only where two
/// DIFFERENT merged conductors meet.
///
/// One function because the grouping decides the physics — which conductors take
/// the sin homogeneous term (FND-158) — so a caller that built its own from raw
/// wire endpoints would give a collinear split cos-only on one `--solver` and
/// cos+sin on another. It was built inline three times.
pub fn merged_grouping(segs: &[Segment]) -> MergedGrouping {
    let endpoints = merge_collinear_wire_endpoints(segs);
    let mut comp_of = vec![0usize; segs.len()];
    for (ci, &(first, last)) in endpoints.iter().enumerate() {
        for slot in comp_of.iter_mut().take(last + 1).skip(first) {
            *slot = ci;
        }
    }
    let junctions = detect_wire_junctions(segs, &endpoints)
        .iter()
        .filter(|j| comp_of[j.seg_a] != comp_of[j.seg_b])
        .map(|j| (j.seg_a, j.seg_b, j.sign))
        .collect();
    (endpoints, junctions)
}

/// `deck` with its sources replaced by a single 1 V delta gap at `seg`.
fn unit_gap_deck(deck: &NecDeck, seg: &Segment) -> NecDeck {
    let mut unit = deck.clone();
    unit.cards
        .retain(|c| !matches!(c, nec_model::card::Card::Ex(_)));
    unit.cards
        .push(nec_model::card::Card::Ex(nec_model::card::ExCard {
            excitation_type: 0,
            tag: seg.tag,
            segment: seg.tag_index,
            i4: 0,
            voltage_real: 1.0,
            voltage_imag: 0.0,
            polarization_deg: 0.0,
            polarization_ratio: 0.0,
            theta_inc: 0.0,
            phi_inc: 0.0,
        }));
    unit
}

/// A current source in the linear basis (FND-504, PR 7): the response to 1 V across
/// the source segment's gap, scaled to the impressed current (FND-118).
///
/// The source is the gap it is given, never the deck's delta gaps: an `EX 4` deck has
/// none. The residual is the unit solve's, scaled by the port voltage with everything
/// else; the pulse arms report none.
fn solve_current_source_linear(
    deck: &NecDeck,
    segs: &[Segment],
    z_mat: &ZMatrix,
    route: HallenRoute,
    linear: &FactoredRoute,
) -> Result<HallenRouted, HallenSessionError> {
    let (tag, seg, i0) = first_current_source(deck)
        .ok_or_else(|| HallenSessionError::Excitation("no current source in deck".into()))?;
    let src = crate::find_deck_segment(segs, tag, seg).ok_or(HallenSessionError::CurrentSource(
        CurrentSourceError::NoCurrentSource,
    ))?;
    let unit = linear.solve(&[(src, Complex64::new(1.0, 0.0))])?;
    let (currents, v) =
        crate::current_source::scale_to_impressed_current(unit.currents, src, i0, tag, seg)
            .map_err(HallenSessionError::CurrentSource)?;
    let scaled = |x: Vec<Complex64>| x.into_iter().map(|c| c * v).collect();
    let residual = ResidualInputs {
        homogeneous: scaled(unit.homogeneous),
        rhs: scaled(unit.rhs),
        corner: linear.corner().to_vec(),
        basis: z_mat.basis(),
        extra_rows: unit
            .extra_rows
            .into_iter()
            .map(|t| ResidualRow {
                entries: t.entries,
                homogeneous: t.homogeneous * v,
                rhs: t.rhs * v,
            })
            .collect(),
    };
    Ok(HallenRouted {
        currents,
        port_voltage: Some(v),
        route,
        residual_inputs: Some(residual),
        residual: None,
        pivot_ratio: Some(unit.pivot_ratio),
        network_branch: Vec::new(),
        basis: z_mat.basis(),
    })
}

fn solve_current_source(
    deck: &NecDeck,
    segs: &[Segment],
    z_mat: &ZMatrix,
    freq_hz: f64,
    route: HallenRoute,
    grouped: &Option<PathGrouping>,
    linear: &Option<FactoredRoute>,
) -> Result<HallenRouted, HallenSessionError> {
    if let Some(linear) = linear {
        return solve_current_source_linear(deck, segs, z_mat, route, linear);
    }
    // The plain case keeps the existing pricing helper, which finds the source
    // card, builds the shape and prices the port in one step.
    let Some((path_of, free_ends, bends)) = grouped else {
        let fp = crate::current_source::solve_current_source_hallen(deck, segs, z_mat, freq_hz)
            .map_err(HallenSessionError::CurrentSource)?;
        return Ok(HallenRouted {
            currents: fp.currents,
            port_voltage: Some(fp.port_voltage),
            route,
            residual_inputs: None,
            residual: None,
            pivot_ratio: fp.pivot_ratio,
            network_branch: Vec::new(),
            basis: z_mat.basis(),
        });
    };

    let (tag, seg, i0) = first_current_source(deck)
        .ok_or_else(|| HallenSessionError::Excitation("no current source in deck".into()))?;
    let paths = nontrivial_paths(segs, &crate::ground_model_from_deck(deck))
        .expect("grouped implies non-trivial paths");
    let (shape, cos_vec, sin_vec, src_seg) =
        build_current_source_shape_paths(deck, segs, freq_hz, tag, seg, &paths)
            .map_err(|e| HallenSessionError::Excitation(e.to_string()))?;
    // The same scaling as the plain branch, through the same helper. This branch
    // is a SECOND copy of the current-source decision -- `solve_current_source`
    // intercepts the path case here rather than letting `current_source.rs`
    // handle it -- so fixing only that file would have left junctioned decks on
    // the old solver. Measured before this line changed: a start-to-start split
    // answered 247.935 + j384.841 under EX 4 against 264.882 + j410.856 under
    // EX 0, a 6.4% split in FREE SPACE. The defect is not confined to ground; it
    // appears wherever the augmented system is inconsistent, and a bent conductor
    // does that too (FND-118).
    let sol = solve_hallen_paths(z_mat, &shape, &cos_vec, &sin_vec, path_of, free_ends, bends)
        .map_err(HallenSessionError::Solve)?;
    let (currents, port_voltage) =
        crate::current_source::scale_to_impressed_current(sol.currents, src_seg, i0, tag, seg)
            .map_err(HallenSessionError::CurrentSource)?;
    Ok(HallenRouted {
        currents,
        port_voltage: Some(port_voltage),
        route,
        residual_inputs: None,
        residual: None,
        pivot_ratio: sol.pivot_ratio,
        network_branch: Vec::new(),
        basis: z_mat.basis(),
    })
}

#[cfg(test)]
#[path = "hallen_curved_tests.rs"]
pub(crate) mod curved_tests;

#[cfg(test)]
mod routing_tests {
    use super::*;
    use crate::geometry::{build_geometry, ground_model_from_deck, merge_collinear_wire_endpoints};
    use crate::matrix::assemble_z_matrix_with_ground;

    /// A start-to-start split fed mid-wire: two `GW` cards meeting at their own
    /// start points, which the collinear merge cannot express as one straight
    /// conductor. This is the geometry class FND-121 was measured on.
    const SPLIT_V: &str = "CE\nGW 1 21 0 0 3 -5 0 0 .001\nGW 2 21 0 0 3 5 0 0 .001\nGE\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
    const STRAIGHT: &str =
        "CE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";

    fn setup(deck_str: &str) -> (nec_model::deck::NecDeck, Vec<Segment>, ZMatrix) {
        let deck = nec_parser::parse(deck_str).expect("deck parses").deck;
        let segs = build_geometry(&deck).expect("geometry builds");
        let ground = ground_model_from_deck(&deck);
        let z = assemble_z_matrix_with_ground(&segs, 14.2e6, &ground);
        (deck, segs, z)
    }

    fn feed_current(
        deck: &nec_model::deck::NecDeck,
        segs: &[Segment],
        i: &[Complex64],
    ) -> Complex64 {
        let ex = crate::first_delta_gap_feedpoint(deck).expect("deck has a delta gap");
        let idx = crate::find_deck_segment(segs, ex.tag, ex.segment).expect("feed segment exists");
        i[idx]
    }

    /// The routing decision itself: a split geometry needs the path basis, a
    /// straight one does not. Everything else in this module rests on it.
    #[test]
    fn a_split_geometry_routes_to_paths_and_a_straight_one_does_not() {
        let (d, s, _) = setup(SPLIT_V);
        let r = hallen_route(&d, &s);
        assert_eq!(r.drive, HallenDrive::DeltaGap);
        assert!(
            r.paths,
            "a start-to-start split needs the conductor-path basis"
        );

        let (d, s, _) = setup(STRAIGHT);
        assert!(
            !hallen_route(&d, &s).paths,
            "a single straight wire must keep the plain basis — routing it \
             through the path solver would change a settled answer for no reason"
        );
    }

    /// The heart of FND-121. The plain basis and the path basis give materially
    /// different answers on this deck, so *which one runs* is not a detail: the
    /// CLI ran the path solve and the GUI, bindings and worker ran the plain one,
    /// and the deck came back 264.88 + j410.86 from one and 9.15 - j767.60 from
    /// the others, both with `status: ok` and no caveat.
    ///
    /// Pinning the gap rather than only the right answer is deliberate. A test
    /// that asserted the correct value alone would still pass if some future
    /// change made the two bases agree for the wrong reason.
    #[test]
    fn the_two_bases_disagree_so_the_route_decides_the_answer() {
        let (deck, segs, z) = setup(SPLIT_V);

        let mut z = z;
        let routed = solve_hallen_routed(&deck, &segs, &mut z, 14.2e6, &[], HallenBasis::Pulse)
            .expect("routed solve");
        assert!(routed.route.paths, "this deck must take the path route");
        let z_paths = Complex64::new(1.0, 0.0) / feed_current(&deck, &segs, &routed.currents);

        // The basis the three non-CLI frontends used to take.
        let rhs = build_hallen_rhs(&deck, &segs, 14.2e6).expect("plain rhs");
        let endpoints = merge_collinear_wire_endpoints(&segs);
        let plain = solve_hallen(&z, &rhs.rhs, &rhs.cos_vec, &rhs.sin_vec, &endpoints, &[])
            .expect("plain solve");
        let z_plain = Complex64::new(1.0, 0.0) / feed_current(&deck, &segs, &plain.currents);

        // nec2c answers this deck 268.56 + j452.26. Until FND-156 the path basis
        // gave 264.88 + j410.86, which looked like tracking the oracle and was not:
        // the free-end rows sat half a segment inside each tip, and that 1/N
        // shortening happened to cancel a real offset at 21 segments per arm. Both
        // end conditions converge to the same limit (old 295.26 + j495.96, new
        // 304.40 + j522.25 at 81 per arm, heading for ~306 + j526), while nec2c
        // converges to ~279 + j459. The remaining ~10% is a Hallén-vs-nec2c
        // offset on this off-centre, near-antiresonant feed, present on a straight
        // wire too, not a discretisation error. Pin the value, not the oracle.
        // FND-158 moved it again, to 344.58 + j530.33: the sin homogeneous term
        // the path basis lacked. What remained was the bend itself: Hallén's rows
        // hold the tangential potential only, and at a corner the transverse
        // divergence from the other arm was missing. FND-162 stage 1b adds it
        // (per-section homogeneous terms, bend rows, the corner term), and the
        // path basis now answers 270.43 + j443.20, 1.8 % from nec2c — so it is
        // gated against the oracle again, not pinned. The oracle is nec2c's
        // converged value, 280.30 + j459.75 at 27× with `EK 0`, the corpus
        // split-V's reference (FND-255); nec2c's 268.56 + j452.26 on this mesh
        // moves 88 % of the gate under nec2c's own refinement (FND-257).
        let nec2c = Complex64::new(280.30, 459.75);
        assert!(
            (z_paths - nec2c).norm() / nec2c.norm() < 0.03,
            "path basis {z_paths} vs nec2c {nec2c}"
        );
        assert!(
            (z_plain.re - z_paths.re).abs() > 100.0,
            "the two bases must still disagree for this test to be meaningful; \
             plain gave {z_plain}, paths gave {z_paths}"
        );
    }
}

#[cfg(test)]
mod gpu_route_tests {
    use crate::geometry::build_geometry;

    fn route(text: &str) -> super::HallenRoute {
        let deck = nec_parser::parse(text).expect("parses").deck;
        let segs = build_geometry(&deck).expect("geometry");
        super::hallen_route(&deck, &segs)
    }

    /// FND-166: a T junction routes to the plain basis (`paths` is false), so a
    /// gate that asked only `!paths` sent it to the device, which solved it with
    /// the pairwise junction rows. The topology now vetoes it by name. This is the
    /// discriminating gate: sabotaging the veto fails it on any host.
    ///
    /// One arm is a single segment, because a T the section graph takes (FND-162)
    /// is a path-basis solve the device declines on `paths` alone; the
    /// one-segment run keeps this on the plain basis, where only the veto stands.
    /// The run turns into a bend at its far end: a one-segment arm with a free end
    /// is refined into thirds (FND-227) and the graph takes it.
    ///
    /// `build_geometry` splits that arm (FND-504; FND-251 refused the T), so no frontend
    /// routes it: the veto is the device's own defence, and the route is asked of the
    /// deck's own segments, which is what a caller holding them would ask.
    #[test]
    fn a_t_junction_is_not_offered_to_the_device() {
        let tee_text = "CE\nGW 1 20 0 0 0 0 0 5 0.001\nGW 2 10 0 0 5 2.5 0 5 0.001\n\
             GW 3 1 0 0 5 -0.5 0 5 0.001\nGW 4 5 -0.5 0 5 -0.5 0 6 0.001\nGE 0\n\
             EX 0 1 10 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
        let tee_deck = nec_parser::parse(tee_text).expect("parses").deck;
        let split = build_geometry(&tee_deck).expect("the arm is split");
        assert!(super::hallen_route(&tee_deck, &split).graph);
        let tee_segs = crate::geometry::build_deck_geometry(&tee_deck).expect("geometry");
        let tee = super::hallen_route(&tee_deck, &tee_segs);
        assert!(!tee.paths, "the T falls to the plain basis — the hole");
        assert!(tee.unsupported_topology);
        assert!(!tee.gpu_resident_supported());

        // Unloaded, the same T is a graph solve: paths, not unsupported, and
        // still not the device's.
        let graph_tee = route(
            "CE\nGW 1 20 0 0 0 0 0 5 0.001\nGW 2 10 0 0 5 2.5 0 5 0.001\n\
             GW 3 10 0 0 5 -2.5 0 5 0.001\nGE 0\nEX 0 1 10 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n",
        );
        assert!(graph_tee.paths && !graph_tee.unsupported_topology);
        assert!(!graph_tee.gpu_resident_supported());

        // The control: a straight dipole is exactly what the device implements.
        let dipole = route(
            "CE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n",
        );
        assert!(dipole.gpu_resident_supported());
    }
}

#[cfg(test)]
mod load_stamp_tests {
    use super::*;
    use crate::geometry::{build_geometry, ground_model_from_deck};
    use crate::matrix::assemble_z_matrix_with_ground;

    const F: f64 = 14.2e6;
    const BASE: &str = "CE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE\nEX 0 1 26 0 1.0 0.0\n";

    /// Feedpoint Z for a deck body, with the load cards caller-supplied.
    fn z_in(load_cards: &str) -> Complex64 {
        let src = format!("{BASE}{load_cards}FR 0 1 0 0 14.2 0\nEN\n");
        let deck = nec_parser::parse(&src).expect("parses").deck;
        let segs = build_geometry(&deck).expect("geometry");
        let ground = ground_model_from_deck(&deck);
        let mut z = assemble_z_matrix_with_ground(&segs, F, &ground);
        let stamps = crate::stamps::build_deck_stamps(&deck, &segs, F);
        let routed = solve_hallen_routed(
            &deck,
            &segs,
            &mut z,
            F,
            &stamps.diagonal,
            HallenBasis::Pulse,
        )
        .expect("routed solve");
        let ex = crate::first_delta_gap_feedpoint(&deck).expect("feedpoint");
        let idx = crate::find_deck_segment(&segs, ex.tag, ex.segment).expect("feed segment");
        Complex64::new(ex.voltage_real, ex.voltage_imag) / routed.currents[idx]
    }

    /// The port identity: a series impedance at the feed shifts the feedpoint
    /// impedance by exactly itself, in any correct method of moments. It is the
    /// one load check that needs no oracle.
    ///
    /// Exact to rounding since FND-518, which solves the square system as one: 1.4e-12 Ω
    /// at 1000 Ω, at most. The Tikhonov term of the normal equations before it cost 2.3e-5 Ω
    /// there, so this holds the term out too.
    ///
    /// Before the fix this shift was +699.86 + j134.76 for a 100 Ω load: ohms
    /// added to a dimensionless matrix, over-applied by a clean linear factor of
    /// 7.0 (FND-122).
    #[test]
    fn a_load_at_the_feed_shifts_z_by_exactly_itself() {
        let unloaded = z_in("");
        for r in [1.0_f64, 10.0, 100.0, 1000.0] {
            let loaded = z_in(&format!("LD 4 1 26 26 {r} 0.0 0.0\n"));
            let shift = loaded - unloaded;
            let tol = 1e-9 * r.max(1.0);
            assert!(
                (shift.re - r).abs() < tol && shift.im.abs() < tol,
                "{r} Ω at the feed should shift Z by {r}+j0, got {shift} (tol {tol})"
            );
        }
    }

    /// A reactive load must move the reactance by itself and leave the resistance
    /// alone — the identity's other half, which a magnitude-only check would miss.
    #[test]
    fn a_reactive_load_at_the_feed_moves_only_the_reactance() {
        let unloaded = z_in("");
        // LD 4 takes R and X directly.
        let shift = z_in("LD 4 1 26 26 0.0 250.0 0.0\n") - unloaded;
        assert!(
            shift.re.abs() < 0.05 && (shift.im - 250.0).abs() < 0.25,
            "a +j250 load should shift Z by j250, got {shift}"
        );
    }

    /// The physics the port identity cannot see. If the load column were built
    /// from the same scale error as the source term, the identity above would
    /// still pass — it only proves stamp-scale equals source-scale. These two
    /// cases are checked against an oracle instead.
    ///
    /// Reference values are `/usr/bin/nec2c` on the identical decks; fnec's
    /// Hallén differs from nec2c by a systematic few percent, so the tolerance is
    /// 10%. Before the fix, off-feed series *resistors* made the feedpoint
    /// resistance go **down** by 2.29 Ω, and LD 5 conductor loss was ~20× low.
    #[test]
    fn off_feed_and_distributed_loads_track_the_oracle() {
        let unloaded = z_in("");

        let off_feed = z_in("LD 4 1 13 13 50.0 0.0 0.0\nLD 4 1 39 39 50.0 0.0 0.0\n") - unloaded;
        assert!(
            off_feed.re > 0.0,
            "series resistors must raise the feedpoint resistance, got {off_feed}"
        );
        assert!(
            (off_feed.re - 52.9).abs() / 52.9 < 0.10 && (off_feed.im + 9.0).abs() < 1.5,
            "two 50 Ω at segs 13/39: nec2c gives +52.9 - j9.0, got {off_feed}"
        );

        // LD 5 is a distributed wire conductivity. Its per-segment stamp is the
        // midpoint-rule discretisation of the same integral, so it takes the same
        // column treatment rather than a special case.
        let copper = z_in("LD 5 1 0 0 5.8e7 0.0 0.0\n") - unloaded;
        assert!(
            (copper.re - 0.939).abs() / 0.939 < 0.10,
            "copper loss: nec2c gives +0.939 Ω, got {copper}"
        );
    }
}

#[cfg(test)]
mod end_row_tests {
    use super::*;
    use crate::geometry::build_conductor_paths;

    /// FND-156, the case the path rows exist for: the path ENDS on a one-segment
    /// wire walked in reverse, and its inner neighbour is on another wire walked
    /// forward, with a different segment length. Every sign and length the row
    /// needs comes from a different place here, so a mix-up in any of them shows.
    ///
    /// Wire 1 is one 0.3 m segment from the junction down to a free tip; wire 2
    /// is ten 0.5 m segments up from the same junction (start-to-start).
    #[test]
    fn a_reversed_one_segment_end_wire_extrapolates_the_path_current() {
        let deck = nec_parser::parse(
            "CE\nGW 1 1 0 0 0 0 0 -0.3 .001\nGW 2 10 0 0 0 0 0 5 .001\nGE\n\
             EX 0 2 5 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n",
        )
        .expect("deck parses")
        .deck;
        // The deck's own segments: refinement (FND-227) would split the
        // one-segment end wire into thirds and take away the shape this pins —
        // `path_end_rows` must still be right on any segment list it is given.
        let segs = crate::geometry::build_deck_geometry(&deck).expect("geometry builds");
        let paths = build_conductor_paths(&segs).expect("a degree-2 path");
        assert_eq!(paths.len(), 1);
        let p = &paths[0];
        let rows = path_end_rows(&segs, &paths);
        assert_eq!(rows.len(), 2);

        // The end on wire 1 (segment 0) and its neighbour on wire 2.
        let (pos, row) = rows
            .iter()
            .map(|r| (p.segs.iter().position(|&m| m == r.0).unwrap(), *r))
            .find(|(_, r)| r.0 == 0)
            .expect("a row at the one-segment wire's tip");
        let nb = row.1.expect("an inner neighbour to extrapolate through");
        assert_eq!(segs[nb].tag, 2, "the neighbour is across the junction");
        assert_ne!(
            p.signs[pos],
            p.signs[p.segs.iter().position(|&m| m == nb).unwrap()],
            "this geometry must reverse one wire relative to the other"
        );

        // A PATH current zero at the tip and linear in arc length, turned into
        // the per-segment currents the solver's unknowns are (I_seg = sign·I_path).
        let mut i_seg = vec![0.0; segs.len()];
        let mut s = 0.0;
        let order: Vec<usize> = if pos == 0 {
            (0..p.segs.len()).collect()
        } else {
            (0..p.segs.len()).rev().collect()
        };
        for k in order {
            let m = p.segs[k];
            i_seg[m] = p.signs[k] * (s + segs[m].length / 2.0);
            s += segs[m].length;
        }
        let (a, b, va, vb) = row;
        let residual = va * i_seg[a] + vb * i_seg[b.unwrap()];
        assert!(
            residual.abs() < 1e-12,
            "row {row:?} leaves {residual} on a path current that is zero at the tip"
        );
    }
}

#[cfg(test)]
mod radius_step_route_tests {
    use super::*;

    fn deck_and_segs(text: &str) -> (NecDeck, Vec<Segment>) {
        let deck = nec_parser::parse(text).expect("parses").deck;
        let segs = crate::build_geometry(&deck).expect("geometry");
        (deck, segs)
    }

    /// A dipole thinned to `thin` within 1.26 m of its feed, driven by `ex`, over
    /// `ground` (a `GN` card or nothing).
    fn stepped(thin: f64, ex: &str, ground: &str) -> String {
        format!(
            "GW 1 72 0 0 -5.2 0 0 -1.26 0.005\nGW 2 45 0 0 -1.26 0 0 1.26 {thin}\n\
             GW 3 72 0 0 1.26 0 0 5.2 0.005\nGE 0\n{ground}{ex}\nFR 0 1 0 0 14.2 0\nEN\n"
        )
    }

    /// FND-252: every drive takes a radius step on the section graph, through the
    /// one predicate — the voltage source, the current source, a plane wave — and
    /// so does a stepped monopole on perfect ground, through its image problem.
    /// Below the builder's own tolerance (1 µm) the radii are one and the wire
    /// keeps the plain route. A `GC` taper is a step at every piece since each piece is a
    /// wire of its own to the solve (FND-504).
    #[test]
    fn a_radius_step_takes_the_section_graph_on_every_drive() {
        let free = crate::GroundModel::FreeSpace;
        for ex in ["EX 0 2 23 0 1 0", "EX 4 2 23 0 1 0"] {
            let (deck, segs) = deck_and_segs(&stepped(0.004, ex, ""));
            assert!(graph_geometry(&deck, &segs).is_some(), "{ex}");
            assert!(takes_graph(&deck, &segs), "{ex}");
        }
        let (deck, segs) = deck_and_segs(&stepped(0.004, "EX 1 1 1 0 90 0 0 0 0 0", ""));
        assert!(planewave_graph(&segs, &free).is_some());
        assert!(takes_graph(&deck, &segs));

        let monopole = "GW 1 22 0 0 0 0 0 1.26 0.004\nGW 2 72 0 0 1.26 0 0 5.2 0.005\nGE 1\n\
                        GN 1\nEX 0 1 1 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
        let (deck, segs) = deck_and_segs(monopole);
        assert!(
            takes_graph(&deck, &segs),
            "the stepped monopole's image problem"
        );

        let (deck, segs) = deck_and_segs(&stepped(0.005 - 0.5e-6, "EX 0 2 23 0 1 0", ""));
        assert!(!takes_graph(&deck, &segs));
        assert!(
            !hallen_route(&deck, &segs).paths,
            "a 0.5 µm difference is one radius"
        );

        let (deck, segs) = deck_and_segs(
            "GW 1 21 0 0 -2.5 0 0 2.5 0\nGC 0 0 1 0.0005 0.002\nGE 0\nEX 0 1 11 0 1 0\n\
             FR 0 1 0 0 29.9 0\nEN\n",
        );
        assert!(
            takes_graph(&deck, &segs),
            "a taper has a node at every step"
        );
        let own = crate::build_deck_geometry(&deck).expect("its own segments");
        assert!(!takes_graph(&deck, &own), "one wire has no node to take");
    }

    /// FND-335: the step is on the graph whatever the cards are tagged. Three `GW`
    /// cards on ONE tag were one wire, so the step sat inside it and the plain
    /// route took the deck; a 0.5 µm difference is still one radius.
    #[test]
    fn a_radius_step_on_one_tag_takes_the_section_graph() {
        for tag in [0u32, 1] {
            let text = format!(
                "GW {tag} 72 0 0 -5.2 0 0 -1.26 0.005\nGW {tag} 45 0 0 -1.26 0 0 1.26 0.004\n\
                 GW {tag} 72 0 0 1.26 0 0 5.2 0.005\nGE 0\nEX 0 {tag} {} 0 1 0\n\
                 FR 0 1 0 0 14.2 0\nEN\n",
                72 + 23
            );
            let (deck, segs) = deck_and_segs(&text);
            assert!(takes_graph(&deck, &segs), "tag {tag}");
            assert_eq!(crate::wire_endpoints_from_segs(&segs).len(), 3, "tag {tag}");
        }
        let text = "GW 1 72 0 0 -5.2 0 0 -1.26 0.005\nGW 1 45 0 0 -1.26 0 0 1.26 0.0049995\n\
                    GW 1 72 0 0 1.26 0 0 5.2 0.005\nGE 0\nEX 0 1 95 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
        let (deck, segs) = deck_and_segs(text);
        assert!(
            !takes_graph(&deck, &segs),
            "a 0.5 µm difference is one radius"
        );
    }
}

/// FND-305 beneath the frontends' refusal (U3): every frontend refuses a TL/NT
/// port on a segment two `EX` cards drive, so the network solve's `driven` list
/// can only be reached here. With the owner, the port is priced from the drive
/// the structure is solved with — the last card's — so the currents equal the
/// one-card deck's. fnec-consistency, no reference: nec2c's own answer mixes the
/// two cards (FND-305), which is why the frontends refuse.
#[cfg(test)]
mod multiply_fed_port_tests {
    use super::*;
    use crate::geometry::{build_geometry, ground_model_from_deck};
    use crate::matrix::assemble_z_matrix_with_ground;

    fn currents(cards: &str) -> Vec<Complex64> {
        let src = format!(
            "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGW 2 21 1 0 -2.5 1 0 2.5 0.001\nGE 0\n\
             {cards}TL 1 11 2 11 50 0 0 0 0 0\nFR 0 1 0 0 29.9 0\nEN\n"
        );
        let deck = nec_parser::parse(&src).expect("parses").deck;
        let segs = build_geometry(&deck).expect("geometry");
        let mut z = assemble_z_matrix_with_ground(&segs, 29.9e6, &ground_model_from_deck(&deck));
        let loads = vec![Complex64::new(0.0, 0.0); segs.len()];
        solve_hallen_routed(&deck, &segs, &mut z, 29.9e6, &loads, HallenBasis::Pulse)
            .expect("routed solve")
            .currents
    }

    #[test]
    fn a_port_on_a_doubly_fed_segment_is_priced_from_the_drive_applied() {
        let two = currents("EX 0 1 11 0 1 0\nEX 0 1 11 0 0.5 0\n");
        let half = currents("EX 0 1 11 0 0.5 0\n");
        let one = currents("EX 0 1 11 0 1 0\n");
        assert!(
            two.iter().zip(&one).any(|(a, b)| (a - b).norm() > 1e-6),
            "the control: the two drives differ"
        );
        for (a, b) in two.iter().zip(&half) {
            assert!((a - b).norm() <= 1e-12 * b.norm().max(1e-9), "{a} vs {b}");
        }
    }
}

#[cfg(test)]
mod corner_parallel_tests {
    use super::*;
    use crate::geometry::{build_geometry, ground_model_from_deck};

    const F_HZ: f64 = 7.1e6;

    /// Bent paths (no junction) over PEC, over a finite ground, and in free
    /// space with an acute bend and mixed radii, whose neighbour's endpoints
    /// project inside the section and leave cuts for `graded_breaks`.
    const DECKS: [&str; 4] = [
        "CE\nGW 1 21 0 0 10 -7 0 3 .001\nGW 2 21 0 0 10 7 0 3 .001\nGE 1\nGN 1\nEX 0 1 1 0 1 0\nFR 0 1 0 0 7.1 0\nEN\n",
        "CE\nGW 1 17 0 0 6 -5 0 2 .001\nGW 2 23 0 0 6 6 0 1 .0015\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 1 0 1 0\nFR 0 1 0 0 7.1 0\nEN\n",
        "CE\nGW 1 15 0 0 0 5 0 0 .001\nGW 2 15 5 0 0 0.5 0 1 .002\nGW 3 9 0.5 0 1 0.5 3 1 .001\nGE\nEX 0 1 8 0 1 0\nFR 0 1 0 0 7.1 0\nEN\n",
        // A run whose last two pieces turn 4.4e-5 rad each before the bend: the last one
        // joins the run and is not parallel to its frame, but is no source of it (FND-515).
        "CE\nGW 1 10 0 0 0 0 0 5 .001\nGW 2 1 0 0 5 .000022 0 5.5 .001\nGW 3 1 .000022 0 5.5 .000066 0 6 .001\nGW 4 9 .000066 0 6 3 0 6 .001\nGE\nEX 0 1 5 0 1 0\nFR 0 1 0 0 7.1 0\nEN\n",
    ];

    /// Bent paths whose first straight run joins two radii: by 0.5 mm, and by
    /// 5e-7 m (inside `JUNCTION_TOL_M`). Each such section must take the
    /// per-row form (FND-456).
    const STEPPED: [&str; 2] = [
        "CE\nGW 1 11 0 0 0 0 0 4 .001\nGW 2 11 0 0 4 0 0 8 .0015\nGW 3 9 0 0 8 3 0 8 .001\nGE\nEX 0 1 3 0 1 0\nFR 0 1 0 0 7.1 0\nEN\n",
        "CE\nGW 1 11 0 0 0 0 0 4 .001\nGW 2 11 0 0 4 0 0 8 .0010000005\nGW 3 9 0 0 8 3 0 8 .001\nGE\nEX 0 1 3 0 1 0\nFR 0 1 0 0 7.1 0\nEN\n",
    ];

    /// The loop `section_corner` replaced (FND-413): the running form per
    /// source on a one-radius section (FND-456), the per-row form verbatim on
    /// any other, source-outer and row-inner. Also whether it took the
    /// running form.
    fn reference(
        segs: &[Segment],
        p: &ConductorPath,
        rows: std::ops::Range<usize>,
        (s_ref, pt, tan): (f64, [f64; 3], [f64; 3]),
        sources: &[CornerSource],
        k: f64,
    ) -> (Vec<(usize, usize, Complex64)>, bool) {
        let mut corner = Vec::new();
        // A piece of the section itself, known by where it lies: an image lies elsewhere.
        let in_section = |s: &Segment| {
            rows.clone()
                .any(|i| (segs[p.segs[i]].start, segs[p.segs[i]].end) == (s.start, s.end))
        };
        let r0 = segs[p.segs[rows.start]].radius;
        if rows.clone().all(|i| segs[p.segs[i]].radius == r0) {
            let frame = path_frame(segs, p, rows.clone(), (s_ref, pt, tan));
            for src in sources {
                if crate::corner::parallel(tan, &src.seg, crate::corner::ONE_DIRECTION)
                    || in_section(&src.seg)
                {
                    continue;
                }
                let targets: Vec<f64> = rows
                    .clone()
                    .map(|i| frame.dir * (p.s_mid[i] - s_ref))
                    .collect();
                let cs = crate::corner::running_cs(&frame, &src.seg, k, r0, &targets);
                for (i, (&t, pair)) in rows.clone().zip(targets.iter().zip(cs)) {
                    let v = crate::corner::cos_kernel(frame.dir, t, pair, k);
                    corner.push((p.segs[i], src.col, v * src.weight * p.signs[i]));
                }
            }
            return (corner, true);
        }
        let at = |s: f64| {
            [
                pt[0] + (s - s_ref) * tan[0],
                pt[1] + (s - s_ref) * tan[1],
                pt[2] + (s - s_ref) * tan[2],
            ]
        };
        let sec_len: f64 = rows.clone().map(|i| segs[p.segs[i]].length).sum();
        for src in sources {
            if crate::corner::parallel(tan, &src.seg, crate::corner::ONE_DIRECTION)
                || in_section(&src.seg)
            {
                continue;
            }
            let breaks: Vec<f64> =
                crate::corner::source_breaks(s_ref, pt, tan, &src.seg, 0.1 * sec_len)
                    .into_iter()
                    .flatten()
                    .collect();
            for i in rows.clone() {
                let s_m = p.s_mid[i];
                let obs_radius = segs[p.segs[i]].radius;
                let v = crate::corner::graded_breaks(s_ref, s_m, src.seg.radius, &breaks, |s| {
                    crate::corner::f_n(at(s), tan, &src.seg, k, obs_radius) * (k * (s_m - s)).cos()
                });
                corner.push((p.segs[i], src.col, v * src.weight * p.signs[i]));
            }
        }
        (corner, false)
    }

    fn bits(v: &[(usize, usize, Complex64)]) -> Vec<(usize, usize, u64, u64)> {
        v.iter()
            .map(|&(r, c, z)| (r, c, z.re.to_bits(), z.im.to_bits()))
            .collect()
    }

    /// FND-413, FND-456: the path route's corner entries, formed serially and
    /// across the pool, are the loop's entries in the old order, bit for bit:
    /// the running form on one-radius sections, the per-row form on sections
    /// with a radius step (0.5 mm, and 5e-7 m inside the junction tolerance).
    #[test]
    fn section_corner_is_the_serial_loop_on_one_thread_and_on_all() {
        let k = 2.0 * std::f64::consts::PI * F_HZ / crate::constants::C0;
        let (mut sections, mut entries, mut cut, mut shared) = (0, 0, 0, 0);
        let (mut running, mut per_row) = (0, 0);
        for deck_str in DECKS.iter().chain(&STEPPED) {
            let deck = nec_parser::parse(deck_str).expect("deck parses").deck;
            let segs = build_geometry(&deck).expect("geometry");
            let ground = ground_model_from_deck(&deck);
            let sources = corner_sources(&segs, &ground, F_HZ);
            let paths = nontrivial_paths(&segs, &ground).expect("a bent path");
            for p in &paths {
                let starts = section_starts(&segs, p, HallenBasis::Pulse);
                for w in starts.windows(2) {
                    let first = w[0];
                    let d = segs[p.segs[first]].direction;
                    let tan = [
                        d[0] * p.signs[first],
                        d[1] * p.signs[first],
                        d[2] * p.signs[first],
                    ];
                    let s_ref = p.s_mid[first] - segs[p.segs[first]].length / 2.0;
                    let pt = if p.signs[first] > 0.0 {
                        segs[p.segs[first]].start
                    } else {
                        segs[p.segs[first]].end
                    };
                    let r = (s_ref, pt, tan);
                    let (want, ran) = reference(&segs, p, w[0]..w[1], r, &sources, k);
                    if ran {
                        running += 1;
                    } else {
                        per_row += 1;
                    }
                    for par_min in [usize::MAX, 0] {
                        let got = section_corner(&segs, p, w[0]..w[1], r, &sources, k, par_min);
                        assert_eq!(bits(&got), bits(&want), "par_min {par_min}");
                    }
                    sections += 1;
                    entries += want.len();
                    // A cut `graded_breaks` keeps (inside the interval, more
                    // than a radius from its ends), so dropped breaks would show.
                    let sec_len: f64 = (w[0]..w[1]).map(|i| segs[p.segs[i]].length).sum();
                    for src in sources.iter().filter(|s| {
                        !crate::corner::parallel(tan, &s.seg, crate::corner::ONE_DIRECTION)
                    }) {
                        for b in
                            crate::corner::source_breaks(s_ref, pt, tan, &src.seg, 0.1 * sec_len)
                                .into_iter()
                                .flatten()
                        {
                            cut += (w[0]..w[1])
                                .filter(|&i| {
                                    let (lo, hi) = (s_ref.min(p.s_mid[i]), s_ref.max(p.s_mid[i]));
                                    let a = src.seg.radius;
                                    b > lo + a && b < hi - a
                                })
                                .count();
                        }
                    }
                    // A cell reached twice: a segment and its image.
                    let mut seen = std::collections::HashSet::new();
                    shared += want.iter().filter(|e| !seen.insert((e.0, e.1))).count();
                }
            }
        }
        assert!(sections >= 6, "{sections} sections");
        assert!(entries > 1000, "{entries} entries");
        assert!(cut > 0, "no integral had a cut");
        assert!(shared > 0, "no cell had two contributions");
        assert!(running >= 6, "{running} sections took the running form");
        assert!(per_row >= 2, "{per_row} sections took the per-row form");
    }
}

/// FND-504/505: the linear basis is refused at the session, by route, before any
/// solve; and the residual refuses a matrix of another basis than the one solved.
#[cfg(test)]
mod basis_tests {
    use super::*;
    use crate::geometry::{build_deck_geometry, build_geometry, ground_model_from_deck};
    use crate::matrix::assemble_z_matrix_with_ground;

    const F: f64 = 14e6;
    /// The route table's dipole (`hallen_basis_routes.rs`): 21 segments, 1 mm.
    const R1: &str = "CE\nGW 1 21 0 0 -5.3534368 0 0 5.3534368 0.001\nGE 0\n\
                      EX 0 1 11 0 1 0\nFR 0 1 0 0 14 0\nEN\n";

    /// The route table's R3b: R1's wire with its upper third turned 35° (PR 8 spec §6).
    const R3B: &str = "CE\nGW 1 14 0 0 -5.3534368 0 0 1.7844789 0.001\n\
                       GW 2 7 0 0 1.7844789 2.0470701 0 4.7079981 0.001\nGE 0\n\
                       EX 0 1 11 0 1 0\nFR 0 1 0 0 14 0\nEN\n";

    /// R3b with one segment between its two arms, turned half the way: refused, never
    /// solved.
    const ONE_SEGMENT_SECTION: &str = "CE\nGW 1 14 0 0 -5.3534368 0 0 1.7844789 0.001\n\
         GW 2 1 0 0 1.7844789 0.1533 0 2.2707 0.001\n\
         GW 3 7 0.1533 0 2.2707 2.2 0 5.1942 0.001\nGE 0\n\
         EX 0 1 11 0 1 0\nFR 0 1 0 0 14 0\nEN\n";

    /// The development antenna DC-L (PR 9 spec §7): an inverted L on perfect ground.
    const DC_L: &str = "CE\nGW 1 6 0 0 0 0 0 3.2120621 0.001\n\
         GW 2 4 0 0 3.2120621 2.1413747 0 3.2120621 0.001\nGE 1\nGN 1\n\
         EX 0 1 1 0 1 0\nFR 0 1 0 0 14 0\nEN\n";

    /// A riser of one segment under a long top wire (PR 9 spec §15.9).
    const ONE_SEGMENT_RISER: &str = "CE\nGW 1 1 0 0 0 0 0 0.5 0.001\n\
         GW 2 10 0 0 0.5 4.8 0 0.5 0.001\nGE 1\nGN 1\n\
         EX 0 1 1 0 1 0\nFR 0 1 0 0 14 0\nEN\n";

    fn r1_with(ex: Option<&str>, extra: &str) -> String {
        let ex = ex.unwrap_or("EX 0 1 11 0 1 0");
        format!(
            "CE\nGW 1 21 0 0 -5.3534368 0 0 5.3534368 0.001\nGE 0\n{extra}{ex}\n\
             FR 0 1 0 0 14 0\nEN\n"
        )
    }

    /// R3/R4's three wires: lower arm tip → centre when `forward`.
    fn three_wires(forward: bool, upper_r: &str) -> String {
        let lower = if forward {
            "GW 1 10 0 0 -5.3534368 0 0 -0.2549256 0.001"
        } else {
            "GW 1 10 0 0 -0.2549256 0 0 -5.3534368 0.001"
        };
        format!(
            "CE\n{lower}\nGW 2 1 0 0 -0.2549256 0 0 0.2549256 0.001\n\
             GW 3 10 0 0 0.2549256 0 0 5.3534368 {upper_r}\nGE 0\nEX 0 2 1 0 1 0\n\
             FR 0 1 0 0 14 0\nEN\n"
        )
    }

    fn slug(text: &str) -> Option<&'static str> {
        let deck = nec_parser::parse(text).expect("parses").deck;
        let segs = build_geometry(&deck).expect("geometry");
        linear_unimplemented(&deck, &segs)
    }

    /// The deck's own segments, one wire a card: what `build_geometry` splits a run one
    /// segment long out of (FND-504), and what a caller may still hold.
    fn own_segments(text: &str) -> (nec_model::deck::NecDeck, Vec<Segment>) {
        let deck = nec_parser::parse(text).expect("parses").deck;
        let segs = crate::geometry::build_deck_geometry(&deck).expect("geometry");
        (deck, segs)
    }

    fn own_slug(text: &str) -> Option<&'static str> {
        let (deck, segs) = own_segments(text);
        linear_unimplemented(&deck, &segs)
    }

    #[test]
    fn each_route_is_refused_by_its_own_slug() {
        let monopole = "CE\nGW 1 11 0 0 0 0 0 5.3534368 0.001\nGE 1\nGN 1\n\
                        EX 0 1 1 0 1 0\nFR 0 1 0 0 14 0\nEN\n";
        // The development antenna DG-a, 0.10 λ over perfect ground, and the same with a
        // skew wire of 0.35 λ beside it: this table's decks solve once their slug goes,
        // so none over ground is one of the gate's (PR 9 spec §18.R R2).
        let horizontal = "CE\nGW 1 21 -5.3534368 0 2.1413747 5.3534368 0 2.1413747 0.001\n\
                          GE 0\nGN 1\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14 0\nEN\n";
        let two_over_ground =
            horizontal.replace("GE 0", "GW 2 15 -2.1 2.5 2.4 3.7 4.9 5.9 0.001\nGE 0");
        for text in [horizontal, &two_over_ground] {
            let deck = nec_parser::parse(text).expect("parses").deck;
            let segs = build_geometry(&deck).expect("geometry");
            let ground = ground_model_from_deck(&deck);
            assert_eq!(ground, crate::GroundModel::PerfectConductor);
            crate::f15_like::assert_not_family_like(&deck, &segs, &ground, F);
        }
        // Two parallel wires, the plain route.
        let array = "CE\nGW 1 21 0 0 -5.3534368 0 0 5.3534368 0.001\n\
                     GW 2 21 3.2120621 0 -5.6211086 3.2120621 0 5.6211086 0.001\nGE 0\n\
                     EX 0 1 11 0 1 0\nFR 0 1 0 0 14 0\nEN\n";
        let array_with = |ex: &str, extra: &str| {
            array
                .replace("EX 0 1 11 0 1 0", ex)
                .replace("GE 0\n", &format!("GE 0\n{extra}"))
        };
        // DW-a, not the gate's F11, which is this wire under a wave from broadside
        // (PR 9 spec §19.R R3).
        let received = r1_with(Some("EX 1 1 1 0 45 0 0"), "");
        let deck = nec_parser::parse(&received).expect("parses").deck;
        let segs = build_geometry(&deck).expect("geometry");
        crate::f15_like::assert_not_family_like(&deck, &segs, &ground_model_from_deck(&deck), F);
        let wave = "EX 1 1 1 0 45 0 0";
        let junction = DC_L.replace("GE 1", "GW 3 4 0 0 3.2120621 -1.5 0 3.2120621 0.001\nGE 1");
        let junction_beside_a_wire = r1_with(None, "").replace(
            "GE 0",
            "GW 2 5 0 0 5.3534368 1.5 0 5.3534368 0.001\n\
             GW 3 5 0 0 5.3534368 -1.5 0 5.3534368 0.001\nGW 4 7 3 0 0 3 0 4 0.001\nGE 0",
        );
        let loop_beside_a_wire = r1_with(None, "").replace(
            "GE 0",
            "GW 2 5 3 0 0 5 0 0 0.001\nGW 3 5 5 0 0 4 0 2 0.001\n\
             GW 4 5 4 0 2 3 0 0 0.001\nGE 0",
        );
        let over_ground = |text: &str, gn: &str| {
            text.replace("GE 0", &format!("GM 0 0 0 0 0 1.1 0 7.7 0\nGE 0\n{gn}"))
        };
        let stepped = three_wires(true, "0.001002");
        // Risers of one segment that only the image makes a section of two, under a
        // junction and under a radius step: `has_single_piece_section` walks past both.
        let junction_riser = "CE\nGW 1 1 0 0 0 0 0 1 0.001\nGW 2 6 0 0 1 3 0 2.7 0.001\n\
                              GW 3 6 0 0 1 -2 1.5 2.4 0.001\nGE 1\nGN 1\nEX 0 2 2 0 1 0\n\
                              FR 0 1 0 0 14 0\nEN\n";
        let step_riser = "CE\nGW 1 1 0 0 0 0 0 0.5 0.002\nGW 2 9 0 0 0.5 0 0 5 0.001\n\
                          GE 1\nGN 1\nEX 0 2 2 0 1 0\nFR 0 1 0 0 14 0\nEN\n";
        for text in [junction_riser, step_riser] {
            let (_, segs) = own_segments(text);
            assert!(!crate::hallen_linear::has_single_piece_section(&segs));
        }
        let grounded_loop = DC_L.replace(
            "GE 1",
            "GW 3 6 2.1413747 0 3.2120621 2.1413747 0 0 0.001\nGE 1",
        );
        let step_and_one = step_beside_one_segment("0.001", "0.003");
        let taper = taper_of_two("0.001", "0.003");
        let on_ground = |text: &str| text.replace("GE 0", "GE 1\nGN 1");
        let cases: [(&str, String); 18] = [
            // A radius step the graph does not take, beside a run of one segment, and a
            // `GC` taper: in free space, over a ground, on one and under a wave.
            ("one-segment-section", step_and_one.clone()),
            ("one-segment-section", over_ground(&step_and_one, "GN 1")),
            ("one-segment-section", on_ground(&step_and_one)),
            (
                "one-segment-section",
                step_and_one.replace("EX 0 1 6 0 1 0", wave),
            ),
            ("tapered-wire", taper.clone()),
            ("tapered-wire", over_ground(&taper, "GN 1")),
            ("tapered-wire", on_ground(&taper)),
            ("tapered-wire", taper.replace("EX 0 1 1 0 1 0", wave)),
            // On perfect ground (PR 9b) a riser of one piece is the deck's own question, under
            // a junction, under a radius step and alone, whatever drives it.
            ("one-segment-section", junction_riser.to_string()),
            ("one-segment-section", step_riser.to_string()),
            (
                "one-segment-section",
                junction_riser.replace("EX 0 2 2 0 1 0", wave),
            ),
            (
                "one-segment-section",
                step_riser.replace("EX 0 2 2 0 1 0", wave),
            ),
            ("one-segment-section", ONE_SEGMENT_RISER.to_string()),
            // The one-piece riser under a current source: the drive changes nothing.
            (
                "one-segment-section",
                ONE_SEGMENT_RISER.replace("EX 0 1 1 0 1 0", "EX 4 1 1 0 1 0"),
            ),
            // Nor does a plane wave (PR 9e).
            (
                "one-segment-section",
                ONE_SEGMENT_RISER.replace("EX 0 1 1 0 1 0", wave),
            ),
            // One conductor's single-piece section is the deck's (PR 9c).
            (
                "one-segment-section",
                ONE_SEGMENT_SECTION.replace("GE 0", "GW 4 7 3 0 0 3 0 4 0.001\nGE 0"),
            ),
            ("one-segment-section", ONE_SEGMENT_SECTION.to_string()),
            (
                "one-segment-section",
                ONE_SEGMENT_SECTION.replace("GE 0", "GM 0 0 0 0 0 1.1 0 7.7 0\nGE 0\nGN 1"),
            ),
        ];
        // `unsupported-topology` (row 0) is `an_unsupported_topology_is_refused_by_name`:
        // its deck needs `build_deck_geometry`.
        // The slugs are the refusals of segments built by hand: `build_geometry` splits
        // every run one segment long, a taper's pieces included, and refuses none (FND-504).
        for (want, text) in &cases {
            assert_eq!(own_slug(text), Some(*want), "{text}");
            assert_eq!(slug(text), None, "{text}");
        }
        // Except a run too short to split.
        let unsplit = r1_with(None, "").replace(
            "GE 0\n",
            &format!("{}GE 0\n", crate::unsplit_runs::STUB_JOG),
        );
        assert_eq!(slug(&unsplit), Some("one-segment-section"));
        // Since PR 9i on the section graph over ground, on it (a junction, and a loop with its
        // image) and under a wave; each is on the graph in the pulse basis too.
        for text in [
            junction.clone(),
            junction.replace("EX 0 1 1 0 1 0", wave),
            grounded_loop,
            over_ground(&stepped, "GN 1"),
            over_ground(&junction_beside_a_wire, "GN 2 0 0 0 13 0.005"),
            over_ground(&loop_beside_a_wire, "GN 1"),
            stepped.replace("EX 0 2 1 0 1 0", wave),
            junction_beside_a_wire.replace("EX 0 1 11 0 1 0", wave),
            loop_beside_a_wire.replace("EX 0 1 11 0 1 0", wave),
        ] {
            assert_eq!(slug(&text), None, "{text}");
            let deck = nec_parser::parse(&text).expect("parses").deck;
            let segs = build_geometry(&deck).expect("geometry");
            assert!(hallen_route(&deck, &segs).graph, "{text}");
        }
        // What solves: conductors that are open chains, also when written as three
        // collinear cards, since PR 8 in any sense and bent, since PR 7 with a load, a
        // current source or a network on them, and since PR 9c several of them.
        for text in [
            R1.to_string(),
            three_wires(true, "0.001"),
            three_wires(false, "0.001"),
            R3B.to_string(),
            r1_with(Some("EX 4 1 11 0 1 0"), ""),
            r1_with(None, "NT 1 11 1 11 0.002 0 0 0 0 0\n"),
            r1_with(None, "TL 1 4 1 18 50 2 0 0 0 0\n"),
            r1_with(None, "LD 0 1 6 6 50 0 0\n"),
            // Since PR 9b on perfect ground. The first is F12-like, which only
            // classifies: nothing in this test solves.
            monopole.to_string(),
            DC_L.to_string(),
            DC_L.replace("EX 0 1 1 0 1 0", "EX 4 1 1 0 1 0"),
            DC_L.replace("EX 0", "TL 1 3 2 2 50 1.5 0 0 0 0\nEX 0"),
            // Since PR 9c. The array is one of P9A's own (DA-y), which only classifies;
            // crossed wires (the conductor-path route, `needs_transverse_term`); a TL
            // between two wires, its common use; a current source; two grounded wires.
            array.to_string(),
            array.replace(
                "3.2120621 0 -5.6211086 3.2120621 0 5.6211086",
                "2 -5.3534368 0 2 5.3534368 0",
            ),
            array_with("EX 0 1 11 0 1 0", "TL 1 11 2 11 50 2 0 0 0 0\n"),
            array_with("EX 4 1 11 0 1 0", ""),
            DC_L.replace("GE 1", "GW 3 6 0 2 0 0 2 3.2120621 0.001\nGE 1"),
            // Since PR 9d over ground: one wire, under a current source, over a finite
            // ground, and two wires.
            horizontal.to_string(),
            horizontal.replace("EX 0 1 11 0 1 0", "EX 4 1 11 0 1 0"),
            horizontal.replace("GN 1", "GN 2 0 0 0 13 0.005"),
            two_over_ground.clone(),
            // Since PR 9e under a plane wave: in free space, on the ground and over it.
            received,
            DC_L.replace("EX 0 1 1 0 1 0", wave),
            horizontal.replace("EX 0 1 11 0 1 0", wave),
            // Since PR 9h on the section graph in free space: a junction and a loop with a
            // separate wire beside them, a radius step, each under a current source too,
            // and a network and a load on them.
            // A step merged under the junction tolerance is no step, beside a run of one
            // segment and along a taper too.
            step_beside_one_segment("0.001", "0.0010005"),
            taper_of_two("0.001", "0.0010005"),
            stepped.clone(),
            stepped.replace("EX 0 2 1 0 1 0", "EX 4 2 1 0 1 0"),
            junction_beside_a_wire.clone(),
            junction_beside_a_wire.replace("EX 0 1 11 0 1 0", "EX 4 1 11 0 1 0"),
            junction_beside_a_wire.replace("EX 0", "TL 2 3 4 4 50 2 0 0 0 0\nEX 0"),
            loop_beside_a_wire.clone(),
            loop_beside_a_wire.replace("EX 0", "LD 0 2 3 3 50 0 0\nEX 0"),
        ] {
            assert_eq!(slug(&text), None, "{text}");
        }
    }

    /// Twelve segments of radius `a`, one of `b`, a bend and nine of `b`: a step beside a
    /// straight run of one segment, which the section graph refuses.
    fn step_beside_one_segment(a: &str, b: &str) -> String {
        format!(
            "CE\nGW 1 12 0 0 0 0 0 3 {a}\nGW 2 1 0 0 3 0 0 3.25 {b}\n\
             GW 3 9 0 0 3.25 2.25 0 3.75 {b}\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 14 0\nEN\n"
        )
    }

    /// One wire of two pieces of radius `a` and `b`, a `GC` taper.
    fn taper_of_two(a: &str, b: &str) -> String {
        format!(
            "CE\nGW 1 2 0 0 0 0 0 5 0\nGC 0 0 1 {a} {b}\nGE 0\nEX 0 1 1 0 1 0\n\
             FR 0 1 0 0 14 0\nEN\n"
        )
    }

    /// The deck of `text` as it is, over perfect and over finite ground, standing on perfect
    /// ground, and each under a plane wave.
    fn everywhere(text: &str) -> Vec<String> {
        let over =
            |gn: &str| text.replace("GE 0", &format!("GM 0 0 0 0 0 1.1 0 7.7 0\nGE 0\n{gn}"));
        let grounds = [
            text.to_string(),
            over("GN 1"),
            over("GN 2 0 0 0 13 0.005"),
            text.replace("GE 0", "GE 1\nGN 1"),
        ];
        let ex = text.lines().find(|l| l.starts_with("EX")).expect("an EX");
        let lit = grounds.clone().map(|t| t.replace(ex, "EX 1 1 1 0 45 0 0"));
        grounds.into_iter().chain(lit).collect()
    }

    /// A change of radius the section graph does not carry is refused on every path route,
    /// free, over a ground, on one and under a wave, by the seam, by the solve and by the
    /// receive plan: beside a straight run of one segment, and along one wire, a `GC` taper.
    /// The path route would take the stepped wire for a uniform one. Asked of the deck's own
    /// segments: `build_geometry` splits both and the graph carries them (FND-504). A step under the
    /// junction tolerance is none and solves as before. Nothing is solved here.
    #[test]
    fn a_change_of_radius_the_graph_does_not_carry_is_refused() {
        let tapers_and_steps = [
            (
                "one-segment-section",
                step_beside_one_segment("0.001", "0.003"),
            ),
            ("tapered-wire", taper_of_two("0.001", "0.003")),
        ];
        for (want, text) in &tapers_and_steps {
            for text in everywhere(text) {
                assert_eq!(slug(&text), None, "{text}");
                assert_eq!(own_slug(&text), Some(*want), "{text}");
                let (deck, segs) = own_segments(&text);
                let ground = ground_model_from_deck(&deck);
                // Neither older rule sees it, and the pulse basis takes no graph for it.
                assert!(!crate::hallen_linear::has_single_piece_section(&segs));
                assert!(!hallen_route(&deck, &segs).graph, "{text}");
                let refused = |e: HallenSessionError| {
                    assert!(
                        matches!(e, HallenSessionError::BasisUnimplemented { route } if route == *want),
                        "{text}: {e:?}"
                    );
                };
                let linear = HallenBasis::Linear;
                let plan = plan_hallen_planewave(
                    &segs,
                    F,
                    &ground,
                    &[],
                    &[],
                    linear,
                    ReflectedField::ScalarImage,
                );
                refused(plan.expect_err("no plan"));
                let mut z = assemble_z_matrix_with_ground(&segs, F, &ground);
                let solved = solve_hallen_routed(&deck, &segs, &mut z, F, &[], linear);
                refused(solved.map(|_| ()).expect_err("no solve"));
                // The route's own constructor, past the seam.
                if crate::ground_contact::doubled_segments(&segs, &ground)
                    .is_ok_and(|d| d.is_none())
                {
                    let route = LinearRoute::new(&segs, &ground, F, &[]);
                    assert_eq!(route.err(), Some(*want), "{text}");
                }
            }
        }
        for text in [
            step_beside_one_segment("0.001", "0.0010005"),
            taper_of_two("0.001", "0.0010005"),
        ]
        .iter()
        .flat_map(|t| everywhere(t))
        {
            assert_eq!(slug(&text), None, "{text}");
        }
        // A taper on a deck that is on the graph for something else, a radius step of two
        // cards: its section is no more uniform there.
        let stepped = "CE\nGW 1 6 0 0 1 0 0 4 0.001\nGW 2 6 0 0 4 0 0 7 0.002\nGE 0\n\
                       EX 0 1 3 0 1 0\nFR 0 1 0 0 14 0\nEN\n";
        let both = stepped.replace("GE 0", "GW 4 2 3 0 0 3 0 5 0\nGC 0 0 1 0.001 0.003\nGE 0");
        assert_eq!(slug(stepped), None);
        // Free, over a ground, standing on one with the tapered wire, and under a wave: the
        // doubled structure's graph is asked too (PR 9i).
        for text in everywhere(&both) {
            assert_eq!(slug(&text), None, "{text}");
            assert_eq!(own_slug(&text), Some("tapered-wire"), "{text}");
            let (deck, segs) = own_segments(&text);
            assert!(hallen_route(&deck, &segs).graph, "{text}");
            let ground = ground_model_from_deck(&deck);
            let plan = plan_hallen_planewave(
                &segs,
                F,
                &ground,
                &[],
                &[],
                HallenBasis::Linear,
                ReflectedField::ScalarImage,
            );
            assert!(
                matches!(plan, Err(HallenSessionError::BasisUnimplemented { route }) if route == "tapered-wire"),
                "{text}"
            );
        }
        let (deck, segs) = own_segments(&both);
        assert!(hallen_route(&deck, &segs).graph);
        let route = LinearRoute::new(&segs, &crate::GroundModel::FreeSpace, F, &[]);
        assert_eq!(route.err(), Some("tapered-wire"));
    }

    /// Every committed deck of the Hallén gate's reserved classes is refused by the slug
    /// its class names, or, where its route solves, by none (PR 9 spec §8.2). The gate never starts these rows under the
    /// linear basis before their one run, so this is where their refusal is checked, and
    /// it only classifies: `linear_unimplemented` reads the geometry and solves nothing.
    /// A route PR sets its classes' slug to `None` in `RESERVED_CLASSES`.
    #[test]
    fn every_reserved_gate_row_is_refused_by_its_class() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/nec-cli/tests/data/hallen-gate");
        let rows: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(dir.join("rows.json")).expect("rows.json"),
        )
        .expect("json");
        let mut seen = std::collections::BTreeMap::new();
        for r in rows["rows"].as_array().expect("rows") {
            let class = r["class"].as_str().expect("class");
            let Some(want) = crate::reserved_classes::reserved_refusal(class) else {
                continue;
            };
            let deck = r["deck"].as_str().expect("deck");
            let text = std::fs::read_to_string(dir.join(deck)).expect("the deck");
            assert_eq!(slug(&text), want, "{}: class {class}", r["id"]);
            *seen.entry(class.to_string()).or_insert(0) += 1;
        }
        let total: i32 = seen.values().sum();
        assert!(total >= 20, "{seen:?}");
        for class in [
            "plane-wave",
            "ground-contact",
            "ground-image",
            "ground-finite",
            "junction",
            "radius-step",
        ] {
            assert!(seen.contains_key(class), "{class}: {seen:?}");
        }
    }

    /// A topology the conductor paths and the graph both refuse.
    const TEE: &str = "CE\nGW 1 20 0 0 0 0 0 5 0.001\nGW 2 10 0 0 5 2.5 0 5 0.001\n\
         GW 3 1 0 0 5 -0.5 0 5 0.001\nGW 4 5 -0.5 0 5 -0.5 0 6 0.001\nGE 0\n\
         EX 0 1 10 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";

    /// Row 0: a topology the conductor paths and the graph both refuse is refused
    /// by name. It was `None` "so the pulse basis's own handling speaks", and in
    /// the session that handling is a pulse solve: a linear request answered in
    /// the pulse basis, caught only by a frontend's `confirm` (PR 6 §1.2).
    #[test]
    fn an_unsupported_topology_is_refused_by_name() {
        let deck = nec_parser::parse(TEE).expect("parses").deck;
        let segs = build_deck_geometry(&deck).expect("geometry");
        assert!(hallen_route(&deck, &segs).unsupported_topology);
        let zero = vec![Complex64::new(0.0, 0.0); segs.len()];
        assert_eq!(
            linear_unimplemented(&deck, &segs),
            Some("unsupported-topology")
        );
        let mut z = assemble_z_matrix_with_ground(&segs, 14.2e6, &ground_model_from_deck(&deck));
        let e = solve_hallen_routed(&deck, &segs, &mut z, 14.2e6, &zero, HallenBasis::Linear)
            .expect_err("refused");
        assert!(
            matches!(
                e,
                HallenSessionError::BasisUnimplemented {
                    route: "unsupported-topology"
                }
            ),
            "{e:?}"
        );
    }

    /// `(routed, matrix as solved)` of `text` in `basis`, from a pulse fill as
    /// every frontend hands the session.
    fn routed(text: &str, basis: HallenBasis) -> (HallenRouted, ZMatrix, Vec<Segment>, NecDeck) {
        let deck = nec_parser::parse(text).expect("parses").deck;
        let segs = build_geometry(&deck).expect("geometry");
        let ground = ground_model_from_deck(&deck);
        if basis == HallenBasis::Linear {
            crate::f15_like::assert_not_family_like(&deck, &segs, &ground, F);
        }
        let zero = vec![Complex64::new(0.0, 0.0); segs.len()];
        let mut z = assemble_z_matrix_with_ground(&segs, F, &ground);
        let r = solve_hallen_routed(&deck, &segs, &mut z, F, &zero, basis).expect("solves");
        (r, z, segs, deck)
    }

    /// The solve index of deck segment `tag`/`seg`.
    fn at(segs: &[Segment], tag: u32, seg: u32) -> usize {
        crate::find_deck_segment(segs, tag, seg).expect("a deck segment")
    }

    /// The 1 V feed impedance at deck segment `tag`/`seg`.
    fn z_at(r: &HallenRouted, segs: &[Segment], tag: u32, seg: u32) -> Complex64 {
        Complex64::new(1.0, 0.0) / r.currents[at(segs, tag, seg)]
    }

    /// R1 in the linear basis (PR 6): the session replaces the caller's pulse
    /// matrix by the linear one in place, reports the basis from that matrix's
    /// tag, and answers the number kept for it (79.176919 + j44.958659 before FND-529's
    /// current at the tips, 79.273490 + j45.530750 before FND-588's width of the gap), 3.24 Ω from the pulse basis's.
    #[test]
    fn the_routed_solve_answers_r1_in_both_bases() {
        let (lin, z_lin, segs, _) = routed(R1, HallenBasis::Linear);
        let z_feed = |r: &HallenRouted| z_at(r, &segs, 1, 11);
        assert_eq!(lin.basis, HallenBasis::Linear);
        assert_eq!(
            z_lin.basis(),
            HallenBasis::Linear,
            "the caller's matrix is the solved one"
        );
        let m_prime = Complex64::new(79.334_628, 45.497_183);
        assert!((z_feed(&lin) - m_prime).norm() < 1e-5, "{}", z_feed(&lin));
        let (pulse, z_pulse, _, _) = routed(R1, HallenBasis::Pulse);
        assert_eq!(pulse.basis, HallenBasis::Pulse);
        assert_eq!(z_pulse.basis(), HallenBasis::Pulse);
        let gap = (z_feed(&lin) - z_feed(&pulse)).norm();
        assert!((3.0..3.5).contains(&gap), "|Z_linear − Z_pulse| = {gap}");
    }

    /// §4.5: the session's residual is the residual of all `n + 2` rows the
    /// linear solve matched, recomputed here from a fresh fill, fresh tip rows,
    /// the returned currents and the solved constants; and a 1 % error in the
    /// feed current reads above 1e-3.
    #[test]
    fn the_linear_residual_covers_the_tip_rows() {
        let (r, z, segs, deck) = routed(R1, HallenBasis::Linear);
        let ri = r
            .residual_inputs
            .as_ref()
            .expect("a delta-gap solve has inputs");
        assert_eq!(ri.extra_rows.len(), 2, "both tip rows");
        let (abs, rel) = r.residual.expect("computed");
        // Recomputed independently of `ResidualInputs::residual`.
        let route =
            crate::hallen_linear::PathLinear::new(&segs, &ground_model_from_deck(&deck), F, &[])
                .expect("one path");
        let fresh = route.matrix();
        let sources = crate::excitation::delta_gap_sources(&deck, &segs).expect("gaps");
        let rhs = route.midpoint_vectors(&sources);
        let tips = route.extra_rows(&sources);
        let n = segs.len();
        let mut res = Vec::new();
        let mut b = Vec::new();
        for i in 0..n {
            let zi: Complex64 = (0..n).map(|j| fresh.get(i, j) * r.currents[j]).sum();
            res.push(zi - ri.homogeneous[i] - rhs.rhs[i]);
            b.push(rhs.rhs[i]);
        }
        for (t, x) in tips.iter().zip(&ri.extra_rows) {
            let zi: Complex64 = t.row.iter().zip(&r.currents).map(|(a, c)| a * c).sum();
            res.push(zi - x.homogeneous - t.rhs);
            b.push(t.rhs);
        }
        let norm = |v: &[Complex64]| {
            v.iter()
                .map(num_complex::Complex::norm_sqr)
                .sum::<f64>()
                .sqrt()
        };
        assert!(
            (abs - norm(&res)).abs() < 1e-12,
            "{abs} against {}",
            norm(&res)
        );
        assert!((rel - norm(&res) / norm(&b)).abs() < 1e-12);
        assert!(rel < 1e-6, "rel {rel}");
        let mut bent = r.currents.clone();
        bent[at(&segs, 1, 11)] *= 1.01;
        let (_, rel_bent) = ri.residual(&z, &bent).expect("same basis");
        assert!(rel_bent > 1e-3, "1 % at the feed reads {rel_bent}");
    }

    /// §4.7: the same conductor written from the other end answers the same
    /// impedance. The only check of the tip rows' left/right conventions that
    /// does not come from the model. F1.O9.n11, the gate's deck.
    #[test]
    fn a_conductor_written_from_the_other_end_answers_the_same() {
        let fwd = "CE\nGW 1 1 0 0 -5.3534368 0 0 -5.2452866 0.001\n\
                   GW 2 1 0 0 -5.2452866 0 0 -4.3800847 0.001\n\
                   GW 3 10 0 0 -4.3800847 0 0 5.3534368 0.001\nGE 0\n\
                   EX 0 3 5 0 1 0\nFR 0 1 0 0 14 0\nEN\n";
        let rev = "CE\nGW 3 10 0 0 5.3534368 0 0 -4.3800847 0.001\n\
                   GW 2 1 0 0 -4.3800847 0 0 -5.2452866 0.001\n\
                   GW 1 1 0 0 -5.2452866 0 0 -5.3534368 0.001\nGE 0\n\
                   EX 0 3 6 0 1 0\nFR 0 1 0 0 14 0\nEN\n";
        let feed = |text: &str, tag: u32, seg: u32| {
            let (r, _, segs, _) = routed(text, HallenBasis::Linear);
            z_at(&r, &segs, tag, seg)
        };
        let a = feed(fwd, 3, 5);
        let b = feed(rev, 3, 6);
        assert!((a - b).norm() < 1e-9, "{a} against {b}");
    }

    /// PR 6 §7 (user decision D5, 2026-12-21): how much of a parallel pair's
    /// impedance is the pulse fill's 8-point rule between the two wires. The pulse
    /// matrix is filled as shipped and again with every entry between different
    /// wires taken from PR 5's converged element at flat weights; both are solved
    /// on the same rows. Outside FND-274's warning (spacing above one segment)
    /// the two must agree to 1e-3 Ω, or the error is a finding of its own: one
    /// no warning names. Inside it (5 cm) the move is reported and bracketed,
    /// and recorded under FND-274.
    #[test]
    fn the_cross_wire_rule_matters_only_inside_the_close_parallel_warning() {
        let f = 21.2e6;
        let k = 2.0 * std::f64::consts::PI * f / crate::constants::C0;
        let pair = |d: f64| {
            format!(
                "CE\nGW 1 21 0 0 -5.3534368 0 0 5.3534368 0.001\n\
                 GW 2 15 {d} 0 -3.5352885 {d} 0 3.5352885 0.001\nGE 0\n\
                 EX 0 1 11 0 1 0\nFR 0 1 0 0 21.2 0\nEN\n"
            )
        };
        let moved = |text: &str| {
            let deck = nec_parser::parse(text).expect("parses").deck;
            let segs = build_geometry(&deck).expect("geometry");
            let shipped = assemble_z_matrix_with_ground(&segs, f, &crate::GroundModel::FreeSpace);
            let mut converged =
                assemble_z_matrix_with_ground(&segs, f, &crate::GroundModel::FreeSpace);
            for (i, obs) in segs.iter().enumerate() {
                for (j, src) in segs.iter().enumerate() {
                    if obs.wire != src.wire {
                        let o = crate::hat_elem::Observer::midpoint_of(obs);
                        converged.set_test(i, j, crate::hat_elem::hat_elem(&o, src, k, [1.0; 3]));
                    }
                }
            }
            let rhs = build_hallen_rhs(&deck, &segs, f).expect("rhs");
            let (ends, junctions) = merged_grouping(&segs);
            let feed = at(&segs, 1, 11);
            let z = |m: &ZMatrix| {
                let sol = solve_hallen(m, &rhs.rhs, &rhs.cos_vec, &rhs.sin_vec, &ends, &junctions)
                    .expect("solves");
                Complex64::new(1.0, 0.0) / sol.currents[feed]
            };
            (z(&shipped) - z(&converged)).norm()
        };
        let outside = moved(&pair(0.535));
        assert!(
            outside <= 1e-3,
            "outside the warning the fill moves Z by {outside} Ω"
        );
        let inside = moved(&pair(0.05));
        assert!(
            (1.5..3.0).contains(&inside),
            "inside the warning: {inside} Ω"
        );
        eprintln!("D5: |ΔZ| {outside:e} Ω at 0.535 m, {inside:.4} Ω at 5 cm");
    }

    /// The plan has no deck, and refuses the linear basis by the slug the deck's own route
    /// gives: a one-piece section, a one-piece riser before it is doubled, and a topology
    /// nothing solves. What it takes it answers in the basis asked for, and a
    /// linear plan does not read the caller's matrix, which is a pulse fill. The deck is
    /// DW-a, not the gate's F11, which is the same wire under a broadside wave.
    #[test]
    fn the_receive_plan_refuses_and_answers_as_the_deck_route_does() {
        let wave = "EX 1 1 1 0 45 0 0";
        let build = |text: &str| {
            let deck = nec_parser::parse(text).expect("parses").deck;
            let segs = build_deck_geometry(&deck).expect("geometry");
            let ground = ground_model_from_deck(&deck);
            crate::f15_like::assert_not_family_like(&deck, &segs, &ground, F);
            (deck, segs, ground)
        };
        for (want, text) in [
            ("one-segment-section", ONE_SEGMENT_SECTION.to_string()),
            ("one-segment-section", ONE_SEGMENT_RISER.to_string()),
            ("unsupported-topology", TEE.to_string()),
        ] {
            let ex = text
                .lines()
                .find(|l| l.starts_with("EX"))
                .expect("a source");
            let (deck, segs, ground) = build(&text.replace(ex, wave));
            assert_eq!(linear_unimplemented(&deck, &segs), Some(want));
            let e = plan_hallen_planewave(
                &segs,
                F,
                &ground,
                &[],
                &[],
                HallenBasis::Linear,
                ReflectedField::ScalarImage,
            )
            .expect_err("refused");
            assert!(
                matches!(e, HallenSessionError::BasisUnimplemented { route } if route == want),
                "{want}: {e:?}"
            );
            plan_hallen_planewave(
                &segs,
                F,
                &ground,
                &[],
                &[],
                HallenBasis::Pulse,
                ReflectedField::ScalarImage,
            )
            .expect("pulse plans");
        }
        let (deck, segs, ground) = build(&r1_with(Some(wave), ""));
        let z = assemble_z_matrix_with_ground(&segs, F, &ground);
        let solved = |basis: HallenBasis, z: &ZMatrix| {
            let plan = plan_hallen_planewave(
                &segs,
                F,
                &ground,
                &[],
                &[],
                basis,
                ReflectedField::ScalarImage,
            )
            .expect("plans");
            assert_eq!(plan.basis(), basis);
            solve_hallen_planewave_planned(&deck, &segs, z, F, &plan)
        };
        let linear = solved(HallenBasis::Linear, &z).expect("solves");
        let one_shot = solve_hallen_planewave_routed(&deck, &segs, &z, F, &[], HallenBasis::Linear);
        assert_eq!(one_shot.expect("solves"), linear);
        let nothing = ZMatrix::new(segs.len());
        assert_eq!(
            solved(HallenBasis::Linear, &nothing).expect("solves"),
            linear
        );
        assert_ne!(solved(HallenBasis::Pulse, &z).expect("solves"), linear);
        // A pulse plan still reads the caller's matrix, and only one of its basis.
        let tagged = ZMatrix::new(segs.len()).retagged(HallenBasis::Linear);
        let e = solved(HallenBasis::Pulse, &tagged).expect_err("another basis");
        assert!(
            matches!(
                e,
                HallenSessionError::Solve(SolveError::BasisMismatch { .. })
            ),
            "{e:?}"
        );
    }

    /// FND-551: only the pulse basis doubles a grounded structure to receive on.
    /// FND-553: and a network under a wave is refused there in both, as off the ground,
    /// not left out.
    #[test]
    fn a_grounded_deck_receives_undoubled_in_linear_and_never_with_a_network() {
        let text = |cards: &str| {
            format!(
                "CE\nGW 1 11 0 0 0 0 0 5 .001\nGW 2 9 2 0 0 2 0 4 .001\nGE 1\nGN 1\n\
                 {cards}EX 1 1 1 0 50 30 20\nFR 0 1 0 0 14 0\nEN\n"
            )
        };
        let build = |text: &str| {
            let deck = nec_parser::parse(text).expect("parses").deck;
            let segs = crate::geometry::build_geometry(&deck).expect("geometry");
            let ground = crate::ground_model_from_deck(&deck);
            (deck, segs, ground)
        };
        for basis in [HallenBasis::Pulse, HallenBasis::Linear] {
            let (_, segs, ground) = build(&text(""));
            let plan = plan_hallen_planewave(
                &segs,
                F,
                &ground,
                &[],
                &[],
                basis,
                ReflectedField::ScalarImage,
            )
            .expect("plans");
            assert_eq!(plan.image.is_some(), basis == HallenBasis::Pulse);
            for network in ["TL 1 1 2 1 50 3\n", "NT 1 1 2 1 0 .02 0 0 0 .02\n"] {
                let solve = |cards: &str| {
                    let (deck, segs, ground) = build(&text(cards));
                    let mut z = assemble_z_matrix_with_ground(&segs, F, &ground);
                    let loads = crate::stamps::build_deck_stamps(&deck, &segs, F).diagonal;
                    solve_hallen_routed(&deck, &segs, &mut z, F, &loads, basis)
                };
                solve("").expect("solves without");
                let e = solve(network).expect_err("a network under a wave");
                assert!(
                    matches!(&e, HallenSessionError::Network(m) if m.contains("plane wave")),
                    "{e:?}"
                );
            }
        }
    }

    /// §7.3: a residual over a matrix of another basis than the one the route
    /// solved is an error, not a figure.
    #[test]
    fn the_residual_refuses_a_matrix_of_another_basis() {
        let n = 3;
        let mut z = ZMatrix::new(n);
        for i in 0..n {
            z.set_test(i, i, Complex64::new(1.0, 0.0));
        }
        let ones = vec![Complex64::new(1.0, 0.0); n];
        let zero = vec![Complex64::new(0.0, 0.0); n];
        let pulse = ResidualInputs::plain(zero.clone(), ones.clone(), HallenBasis::Pulse);
        assert_eq!(pulse.residual(&z, &ones), Ok((0.0, 0.0)));
        let z = z.retagged(HallenBasis::Linear);
        assert_eq!(
            pulse.residual(&z, &ones),
            Err(SolveError::BasisMismatch {
                matrix: HallenBasis::Linear,
                solver: HallenBasis::Pulse,
            })
        );
        let linear = ResidualInputs::plain(zero, ones.clone(), HallenBasis::Linear);
        assert_eq!(linear.residual(&z, &ones), Ok((0.0, 0.0)));
    }
}

/// Loads, `EX 4` and networks in the linear basis (FND-504/505, PR 7; spec §8.1,
/// §8.2): each is a gap at a node of the basis, so its port identity holds to the
/// solver's accuracy. Every deck here is the 21-segment dipole R1, the T27 chain or,
/// since PR 8, the bent identity deck of its spec's §8.4 (A6); none is a deck of the Hallén gate's registered families F9a, F9b and F10.
#[cfg(test)]
pub(crate) mod linear_port_tests {
    use super::*;
    use crate::geometry::{build_geometry, ground_model_from_deck};
    use crate::hallen_linear::{LinearSystem, PathLinear};
    use crate::matrix::assemble_z_matrix_with_ground;

    const F: f64 = 14e6;
    const ONE: Complex64 = Complex64::new(1.0, 0.0);

    /// A wire to put cards on: its `GW` cards and its feed (tag, segment).
    struct Wire {
        name: &'static str,
        gws: String,
        feed: (u32, u32),
        /// The undriven segments a network port is put on: interior, and the centre
        /// third of a refined free end.
        ports: Vec<(u32, u32)>,
        /// An off-centre segment for a load.
        off: (u32, u32),
    }

    /// The route table's dipole, 21 segments.
    fn r1() -> Wire {
        Wire {
            name: "R1",
            gws: "GW 1 21 0 0 -5.3534368 0 0 5.3534368 0.001\n".into(),
            feed: (1, 11),
            ports: vec![(1, 6), (1, 1)],
            off: (1, 6),
        }
    }

    /// `hallen_linear`'s T27 chain as a deck: a Δ/27 tip card at each end, which the
    /// free-end refinement cuts in three (PR 5 §6), so the end is non-uniform.
    fn t27() -> Wire {
        let d = 0.97_f64;
        let mut at = -3.0;
        let mut gws = String::new();
        for (i, (n, len)) in [
            (1, d / 27.0),
            (1, d * 26.0 / 27.0),
            (5, 5.0 * d),
            (1, d * 26.0 / 27.0),
            (1, d / 27.0),
        ]
        .into_iter()
        .enumerate()
        {
            let to = at + len;
            gws += &format!("GW {} {n} 0 0 {at:.12} 0 0 {to:.12} 0.001\n", i + 1);
            at = to;
        }
        Wire {
            name: "T27",
            gws,
            feed: (3, 3),
            ports: vec![(3, 2), (2, 1), (1, 1)],
            off: (3, 4),
        }
    }

    /// The bent deck of the identities (PR 8 spec §8.4, run 5): 0.21, 0.33 and 0.17 λ,
    /// bends of 50° and, out of plane, 125°, 2 mm, the middle card written backwards.
    pub(crate) fn identity_gws() -> String {
        identity_cards(true, [1, 2, 3])
    }

    /// Its three cards in `order`, the middle one backwards or not.
    fn identity_cards(middle_reversed: bool, order: [usize; 3]) -> String {
        let lambda = crate::constants::C0 / F;
        let at = |p: [f64; 3], l: f64, t: [f64; 3]| [0, 1, 2].map(|i| p[i] + l * lambda * t[i]);
        let (s, c) = 50.0_f64.to_radians().sin_cos();
        let t2 = [s, 0.0, c];
        let (s, c) = 125.0_f64.to_radians().sin_cos();
        let t3 = [c * t2[0], s, c * t2[2]];
        let p0 = [0.0; 3];
        let p1 = at(p0, 0.21, [0.0, 0.0, 1.0]);
        let p2 = at(p1, 0.33, t2);
        let p3 = at(p2, 0.17, t3);
        let gw = |tag: usize, n: u32, a: [f64; 3], b: [f64; 3]| {
            format!(
                "GW {tag} {n} {:.12} {:.12} {:.12} {:.12} {:.12} {:.12} 0.002\n",
                a[0], a[1], a[2], b[0], b[1], b[2]
            )
        };
        let (a, b) = if middle_reversed { (p2, p1) } else { (p1, p2) };
        let cards = [gw(1, 9, p0, p1), gw(2, 14, a, b), gw(3, 7, p2, p3)];
        order.map(|t| cards[t - 1].clone()).concat()
    }

    /// The identity deck, feed, load and ports on its middle section, one port beside
    /// each bend.
    fn identity() -> Wire {
        Wire {
            name: "bent",
            gws: identity_gws(),
            feed: (2, 6),
            ports: vec![(2, 3), (2, 14), (2, 1)],
            off: (2, 11),
        }
    }

    /// The route table's R3b (PR 8 spec §6), for its residual.
    fn r3b() -> Wire {
        Wire {
            name: "R3b",
            gws: "GW 1 14 0 0 -5.3534368 0 0 1.7844789 0.001\n\
                  GW 2 7 0 0 1.7844789 2.0470701 0 4.7079981 0.001\n"
                .into(),
            feed: (1, 11),
            ports: vec![(1, 14)],
            off: (1, 14),
        }
    }

    impl Wire {
        fn deck(&self, cards: &str, ex: &str) -> String {
            format!("CE\n{}GE 0\n{cards}{ex}\nFR 0 1 0 0 14 0\nEN\n", self.gws)
        }

        /// The voltage-driven deck with `cards`.
        fn v(&self, cards: &str) -> Solved {
            let (t, s) = self.feed;
            solve(
                &self.deck(cards, &format!("EX 0 {t} {s} 0 1 0")),
                HallenBasis::Linear,
            )
        }
    }

    /// A solved deck, for the array tests of `hallen_linear` too.
    pub(crate) struct Solved {
        pub(crate) r: HallenRouted,
        z: ZMatrix,
        pub(crate) segs: Vec<Segment>,
        deck: NecDeck,
        loads: Vec<Complex64>,
    }

    impl Solved {
        pub(crate) fn at(&self, (tag, seg): (u32, u32)) -> usize {
            crate::find_deck_segment(&self.segs, tag, seg).expect("a deck segment")
        }
        /// The impedance the 1 V source at `feed` sees, network branch included.
        pub(crate) fn z_in(&self, feed: (u32, u32)) -> Complex64 {
            ONE / self.r.source_current(self.at(feed))
        }
    }

    /// The routed solve as every frontend makes it: a pulse fill and the deck's loads.
    fn try_solve(text: &str, basis: HallenBasis) -> Result<Solved, HallenSessionError> {
        let deck = nec_parser::parse(text).expect("parses").deck;
        let segs = build_geometry(&deck).expect("geometry");
        let ground = ground_model_from_deck(&deck);
        if basis == HallenBasis::Linear {
            crate::f15_like::assert_not_family_like(&deck, &segs, &ground, F);
        }
        let mut z = assemble_z_matrix_with_ground(&segs, F, &ground);
        let loads = crate::stamps::build_deck_stamps(&deck, &segs, F).diagonal;
        let r = solve_hallen_routed(&deck, &segs, &mut z, F, &loads, basis)?;
        Ok(Solved {
            r,
            z,
            segs,
            deck,
            loads,
        })
    }

    pub(crate) fn solve(text: &str, basis: HallenBasis) -> Solved {
        let s = try_solve(text, basis).unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert_eq!(s.r.basis, basis);
        s
    }

    /// The T27 deck refines to `hallen_linear`'s chain: thirds of Δ/27, then 26Δ/27.
    #[test]
    fn the_t27_deck_is_the_non_uniform_chain() {
        let s = t27().v("");
        let d = 0.97;
        let mut want = vec![d / 81.0, d / 81.0, d / 81.0, d * 26.0 / 27.0];
        want.extend([d; 5]);
        want.extend([d * 26.0 / 27.0, d / 81.0, d / 81.0, d / 81.0]);
        assert_eq!(s.segs.len(), want.len());
        for (seg, w) in s.segs.iter().zip(want) {
            assert!((seg.length - w).abs() < 1e-9, "{} against {w}", seg.length);
        }
    }

    /// I1: a series load at the feed shifts Z by itself. The linear system is square,
    /// so this holds to the solver's accuracy, where the pulse basis's least squares
    /// is asserted at 0.05 Ω (`a_load_at_the_feed_shifts_z_by_exactly_itself`).
    #[test]
    fn i1_a_load_at_the_feed_shifts_z_by_itself() {
        for w in [r1(), t27(), identity()] {
            let (t, s) = w.feed;
            let z0 = w.v("").z_in(w.feed);
            for zl in [
                Complex64::new(1.0, 0.0),
                Complex64::new(10.0, 0.0),
                Complex64::new(100.0, 0.0),
                Complex64::new(1000.0, 0.0),
                Complex64::new(0.0, 250.0),
            ] {
                let card = format!("LD 4 {t} {s} {s} {} {}\n", zl.re, zl.im);
                let shift = w.v(&card).z_in(w.feed) - z0;
                let err = (shift - zl).norm();
                let tol = 1e-6 * zl.norm().max(1.0);
                println!("I1 {} Z_L {zl}: {err:.3e} Ω (tol {tol:.0e})", w.name);
                assert!(err <= tol, "{} {zl}: shift {shift}, {err:e} Ω off", w.name);
            }
        }
    }

    /// I2: a shunt `y` across an undriven gap is a series load of `1/y` there. The
    /// left side goes through the unit-gap solves and the superposition, the right
    /// through the column stamp.
    #[test]
    fn i2_a_shunt_on_an_undriven_segment_is_its_series_load() {
        for w in [r1(), t27(), identity()] {
            for (t, s) in w.ports.clone() {
                let nt = w.v(&format!("NT {t} {s} {t} {s} 0.02 0 0 0 0 0\n"));
                let ld = w.v(&format!("LD 4 {t} {s} {s} 50 0\n"));
                let err = (nt.z_in(w.feed) - ld.z_in(w.feed)).norm();
                println!("I2 {} q ({t}, {s}): {err:.3e} Ω (tol 1e-6)", w.name);
                assert!(err <= 1e-6, "{} ({t}, {s}): {err:e} Ω apart", w.name);
                // The load does something there: the identity is not 0 = 0.
                let moved = (ld.z_in(w.feed) - w.v("").z_in(w.feed)).norm();
                assert!(moved > 1e-3, "{} ({t}, {s}) moves Z by {moved:e}", w.name);
            }
        }
    }

    /// I3: a current source reads the voltage source's Z, whatever the impressed
    /// current, unloaded and with a load elsewhere.
    #[test]
    fn i3_a_current_source_reads_the_voltage_sources_z() {
        for w in [r1(), t27(), identity()] {
            let (t, s) = w.feed;
            let (lt, ls) = w.off;
            for cards in [String::new(), format!("LD 4 {lt} {ls} {ls} 50 20\n")] {
                let zv = w.v(&cards).z_in(w.feed);
                for i0 in [ONE, Complex64::new(0.3, -0.7)] {
                    let ex = format!("EX 4 {t} {s} 0 {} {}", i0.re, i0.im);
                    let c = solve(&w.deck(&cards, &ex), HallenBasis::Linear);
                    let i_feed = c.r.currents[c.at(w.feed)];
                    assert!((i_feed - i0).norm() < 1e-14, "the impressed current");
                    let zc = c.r.port_voltage.expect("a port voltage") / i_feed;
                    let err = (zc - zv).norm();
                    println!("I3 {} {cards:?} i0 {i0}: {err:.3e} Ω (tol 1e-9)", w.name);
                    assert!(err <= 1e-9, "{}: {zc} against {zv}", w.name);
                }
            }
        }
    }

    /// I4: a shunt `y` on the feed is in parallel with the antenna.
    #[test]
    fn i4_a_shunt_on_the_feed_is_in_parallel() {
        for w in [r1(), t27(), identity()] {
            let (t, s) = w.feed;
            let za = w.v("").z_in(w.feed);
            let y = Complex64::new(0.002, 0.001);
            let zs = w
                .v(&format!("NT {t} {s} {t} {s} {} {} 0 0 0 0\n", y.re, y.im))
                .z_in(w.feed);
            let err = (zs - ONE / (ONE / za + y)).norm();
            println!("I4 {}: {err:.3e} Ω (tol 1e-9)", w.name);
            assert!(err <= 1e-9, "{}: {err:e} Ω", w.name);
            assert!((zs - za).norm() > 1.0, "the shunt does something");
        }
    }

    /// I5: a loaded conductor written from the other end answers the same, the load
    /// off centre (PR 6's mirror deck F1.O9.n11, loaded on its long wire).
    #[test]
    fn i5_a_loaded_conductor_written_from_the_other_end_answers_the_same() {
        let fwd = "CE\nGW 1 1 0 0 -5.3534368 0 0 -5.2452866 0.001\n\
                   GW 2 1 0 0 -5.2452866 0 0 -4.3800847 0.001\n\
                   GW 3 10 0 0 -4.3800847 0 0 5.3534368 0.001\nGE 0\n\
                   LD 4 3 8 8 50 20\nEX 0 3 5 0 1 0\nFR 0 1 0 0 14 0\nEN\n";
        let rev = "CE\nGW 3 10 0 0 5.3534368 0 0 -4.3800847 0.001\n\
                   GW 2 1 0 0 -4.3800847 0 0 -5.2452866 0.001\n\
                   GW 1 1 0 0 -5.2452866 0 0 -5.3534368 0.001\nGE 0\n\
                   LD 4 3 3 3 50 20\nEX 0 3 6 0 1 0\nFR 0 1 0 0 14 0\nEN\n";
        let a = solve(fwd, HallenBasis::Linear).z_in((3, 5));
        let b = solve(rev, HallenBasis::Linear).z_in((3, 6));
        let err = (a - b).norm();
        println!("I5: {err:.3e} Ω (tol 1e-9)");
        assert!(err <= 1e-9, "{a} against {b}");
        let bare = solve(&fwd.replace("LD 4 3 8 8 50 20\n", ""), HallenBasis::Linear);
        assert!((bare.z_in((3, 5)) - a).norm() > 1.0, "the load is there");
    }

    /// The impedance at `feed` of the system the route assembles, solved by Gaussian
    /// elimination with partial pivoting, unscaled and unblocked, instead of the product's.
    fn z_by_lu(s: &Solved, feed: (u32, u32)) -> Complex64 {
        let route = PathLinear::new(&s.segs, &ground_model_from_deck(&s.deck), F, &s.loads)
            .expect("one path");
        let mut z = route.matrix();
        let paths = route.paths();
        crate::stamps::stamp_hallen_load_columns(&mut z, &s.segs, F, &s.loads, Some(paths));
        route.widen_loads(&mut z, &s.loads);
        for &(row, col, x) in route.corner() {
            z.add_to_entry(row, col, x);
        }
        let sources = [(s.at(feed), ONE)];
        let v = route.midpoint_vectors(&sources);
        let extra = route.extra_rows(&sources);
        let starts = section_starts(&s.segs, &route.paths()[0], HallenBasis::Linear);
        let (n, sections) = (s.segs.len(), starts.len() - 1);
        let cols = n + 2 * sections;
        assert_eq!(n + extra.len(), cols, "the system is square");
        let mut m = vec![vec![Complex64::new(0.0, 0.0); cols]; cols];
        let mut y = v.rhs.clone();
        for (g, w) in starts.windows(2).enumerate() {
            for &i in &route.paths()[0].segs[w[0]..w[1]] {
                for (j, e) in m[i].iter_mut().enumerate().take(n) {
                    *e = z.get(i, j);
                }
                m[i][n + g] = Complex64::new(-v.cos_vec[i], 0.0);
                m[i][n + sections + g] = Complex64::new(-v.sin_vec[i], 0.0);
            }
        }
        for (row, x) in m[n..].iter_mut().zip(&extra) {
            row[..n].copy_from_slice(&x.row);
            for &(g, cos, sin) in &x.terms {
                row[n + g] -= cos;
                row[n + sections + g] -= sin;
            }
            y.push(x.rhs);
        }
        for c in 0..cols {
            let pivot = (c..cols)
                .max_by(|&i, &j| m[i][c].norm().total_cmp(&m[j][c].norm()))
                .expect("a row");
            m.swap(c, pivot);
            y.swap(c, pivot);
            for i in c + 1..cols {
                let f = m[i][c] / m[c][c];
                let (above, below) = m.split_at_mut(i);
                for (e, u) in below[0][c..].iter_mut().zip(&above[c][c..]) {
                    *e -= f * u;
                }
                let t = y[c];
                y[i] -= f * t;
            }
        }
        for c in (0..cols).rev() {
            let known: Complex64 = (c + 1..cols).map(|j| m[c][j] * y[j]).sum();
            y[c] = (y[c] - known) / m[c][c];
        }
        ONE / y[s.at(feed)]
    }

    /// I5 on the bent deck (PR 8 spec §18): its middle card, which carries the feed and
    /// the load, written either way, and the three cards in other orders.
    ///
    /// - I5a: the assembled system answers alike by a pivoted LU, 1e-11 of `|Z|`: the
    ///   formulation does not depend on the spelling.
    /// - I5b: so does the product, 1e-11 of `|Z|` (1e-9 while it solved normal equations,
    ///   FND-509).
    /// - I5c: the two are one system, 1e-11 of `|Z|`.
    ///
    /// The mirror image takes I5b's bound.
    #[test]
    fn i5_a_bent_path_answers_the_same_in_any_spelling() {
        let mut fed = Vec::new();
        for load in [true, false] {
            let mut lu = Vec::new();
            let mut product = Vec::new();
            for (reversed, order) in [
                (true, [1, 2, 3]),
                (true, [3, 1, 2]),
                (false, [1, 2, 3]),
                (false, [2, 3, 1]),
                (true, [2, 1, 3]),
                (true, [3, 2, 1]),
            ] {
                let there = |s: u32| if reversed { s } else { 15 - s };
                let w = Wire {
                    gws: identity_cards(reversed, order),
                    feed: (2, there(identity().feed.1)),
                    ..identity()
                };
                let q = there(identity().off.1);
                let card = format!("LD 4 2 {q} {q} 50 20\n");
                let s = w.v(if load { &card } else { "" });
                product.push(s.z_in(w.feed));
                lu.push(z_by_lu(&s, w.feed));
            }
            let size = product[0].norm();
            let spread = |z: &[Complex64]| {
                z.iter()
                    .flat_map(|a| z.iter().map(move |b| (a - b).norm()))
                    .fold(0.0, f64::max)
                    / size
            };
            let (a, b) = (spread(&lu), spread(&product));
            let c = lu
                .iter()
                .zip(&product)
                .map(|(a, b)| (a - b).norm() / size)
                .fold(0.0, f64::max);
            println!(
                "I5 bent, load {load}, |Z| {size:.1}: I5a {a:.2e} (tol 1e-11), \
                 I5b {b:.2e} (tol 1e-11), I5c {c:.2e} (tol 1e-11) of |Z|"
            );
            assert!(a <= 1e-11, "I5a, load {load}: {a:e}");
            assert!(b <= 1e-11, "I5b, load {load}: {b:e}");
            assert!(c <= 1e-11, "I5c, load {load}: {c:e}");
            fed.push(product[0]);
        }
        assert!((fed[0] - fed[1]).norm() > 1.0, "the load is there");

        // The mirror image in the plane y = 0: the second bend turns the other way.
        let mirrored: String = identity_gws()
            .lines()
            .map(|l| {
                let mut f: Vec<String> = l.split_whitespace().map(String::from).collect();
                for y in [4, 7] {
                    f[y] = format!("{:.12}", -f[y].parse::<f64>().expect("a coordinate"));
                }
                f.join(" ") + "\n"
            })
            .collect();
        assert_ne!(mirrored, identity_gws());
        let w = Wire {
            gws: mirrored,
            ..identity()
        };
        let apart = (w.v("").z_in(w.feed) - fed[1]).norm() / fed[1].norm();
        println!("I5 bent, mirror image: {apart:.2e} of |Z| (tol 1e-9)");
        assert!(apart <= 1e-9, "the mirror image: {apart:e} of |Z|");
    }

    /// PR 8 spec §18: a node row takes one radius, the mean of the two beside it, so it
    /// does not depend on the end the path is walked from. R3b with 1.0000 and 1.0009 mm
    /// either side of the bend, a step inside the route's tolerance, against the same
    /// wire written from the other end, at clause N4's bound.
    #[test]
    fn a_node_between_two_radii_answers_the_same_from_either_end() {
        let fwd = Wire {
            gws: "GW 1 14 0 0 -5.3534368 0 0 1.7844789 0.0010000\n\
                  GW 2 7 0 0 1.7844789 2.0470701 0 4.7079981 0.0010009\n"
                .into(),
            ..r3b()
        };
        let rev = Wire {
            gws: "GW 1 7 2.0470701 0 4.7079981 0 0 1.7844789 0.0010009\n\
                  GW 2 14 0 0 1.7844789 0 0 -5.3534368 0.0010000\n"
                .into(),
            feed: (2, 4),
            ..r3b()
        };
        let (a, b) = (fwd.v("").z_in(fwd.feed), rev.v("").z_in(rev.feed));
        let (apart, tol) = ((a - b).norm(), 1e-6 + 1e-9 * a.norm());
        println!("two radii at the node, from either end: {apart:.2e} Ω (tol {tol:.1e})");
        assert!(apart <= tol, "{a} against {b}");
        let one = r3b().v("").z_in((1, 11));
        assert!((a - one).norm() > 1e-6, "the second radius does something");
    }

    /// I7: what the linear basis refuses about an `EX 4` deck, by which sentence. A
    /// network with a current source is refused in both bases by the same sentence,
    /// not by a route slug.
    #[test]
    fn i7_a_current_source_with_a_network_is_refused_in_both_bases_alike() {
        let w = r1();
        let text = w.deck("TL 1 4 1 18 50 2 0 0 0 0\n", "EX 4 1 11 0 1 0");
        for basis in [HallenBasis::Pulse, HallenBasis::Linear] {
            let e = try_solve(&text, basis).err().expect("refused");
            assert!(matches!(e, HallenSessionError::Network(_)), "{e:?}");
            assert_eq!(
                e.to_string(),
                "TL/NT networks are supported with voltage (delta-gap) sources only; this \
                 deck is driven by a current source",
                "{basis:?}"
            );
        }
        // A route the basis does not solve is refused by its slug under a current source
        // too: a single segment between two bends, too short to be split.
        let one = Wire {
            gws: format!("{}{}", r1().gws, crate::unsplit_runs::STUB_JOG),
            ..r1()
        };
        let e = try_solve(&one.deck("", "EX 4 1 11 0 1 0"), HallenBasis::Linear)
            .err()
            .expect("refused");
        assert!(
            matches!(
                e,
                HallenSessionError::BasisUnimplemented {
                    route: "one-segment-section"
                }
            ),
            "{e:?}"
        );
    }

    /// I8: the public current-source entry stays a pulse solve and refuses a linear
    /// matrix by type.
    #[test]
    fn i8_the_public_current_source_entry_refuses_a_linear_matrix() {
        let w = r1();
        let s = solve(&w.deck("", "EX 4 1 11 0 1 0"), HallenBasis::Linear);
        let e = crate::current_source::solve_current_source_hallen(&s.deck, &s.segs, &s.z, F)
            .expect_err("refused");
        assert!(
            matches!(
                e,
                CurrentSourceError::Solve(SolveError::BasisMismatch {
                    matrix: HallenBasis::Linear,
                    solver: HallenBasis::Pulse,
                })
            ),
            "{e:?}"
        );
    }

    /// No source is an error, not a zero answer: what an `EX 4` arm that read the
    /// deck's delta gaps would hand the solve.
    #[test]
    fn the_linear_solve_refuses_an_empty_source_list() {
        let s = r1().v("");
        let e = PathLinear::new(&s.segs, &ground_model_from_deck(&s.deck), F, &[])
            .expect("one path")
            .solve(&s.z, &[])
            .err()
            .expect("refused");
        assert!(matches!(e, HallenSessionError::Excitation(_)), "{e:?}");
    }

    /// `(‖r‖, ‖r‖/‖b‖)` of every row for the gaps `sources`, from a fresh fill, the loads
    /// stamped on it, a fresh transverse term, fresh tip and node rows and the returned
    /// currents. The solved constants are not returned, so each section's `C` and `D`
    /// are fitted to its midpoints' homogeneous terms, and the tip and node rows are
    /// judged with them, not with the homogeneous values the session kept for them.
    fn recomputed(s: &Solved, sources: &[(usize, Complex64)]) -> (f64, f64) {
        let n = s.segs.len();
        let route = PathLinear::new(&s.segs, &ground_model_from_deck(&s.deck), F, &s.loads)
            .expect("one path");
        let mut z = route.matrix();
        let paths = route.paths();
        let path = &paths[0];
        crate::stamps::stamp_hallen_load_columns(&mut z, &s.segs, F, &s.loads, Some(paths));
        route.widen_loads(&mut z, &s.loads);
        for &(row, col, x) in route.corner() {
            z.add_to_entry(row, col, x);
        }
        let extra = route.extra_rows(sources);
        let b = route.midpoint_vectors(sources);
        let ri = s.r.residual_inputs.as_ref().expect("inputs");
        let starts = section_starts(&s.segs, path, HallenBasis::Linear);
        let sections = starts.len() - 1;
        assert_eq!(
            ri.extra_rows.len(),
            2 * sections,
            "both tip rows and two per bend"
        );
        let mut section = vec![0; n];
        let mut constants = Vec::new();
        for (x, w) in starts.windows(2).enumerate() {
            let rows = &path.segs[w[0]..w[1]];
            let dot = |a: &[f64], b: &[f64]| rows.iter().map(|&m| a[m] * b[m]).sum::<f64>();
            let with_h =
                |a: &[f64]| -> Complex64 { rows.iter().map(|&m| ri.homogeneous[m] * a[m]).sum() };
            let (cc, ss, cs) = (
                dot(&b.cos_vec, &b.cos_vec),
                dot(&b.sin_vec, &b.sin_vec),
                dot(&b.cos_vec, &b.sin_vec),
            );
            let (hc, hs) = (with_h(&b.cos_vec), with_h(&b.sin_vec));
            let det = cc * ss - cs * cs;
            constants.push(((hc * ss - hs * cs) / det, (hs * cc - hc * cs) / det));
            for &m in rows {
                section[m] = x;
            }
        }
        let i = &s.r.currents;
        let mut r = Vec::new();
        let mut rhs = b.rhs.clone();
        for m in 0..n {
            let zi: Complex64 = (0..n).map(|j| z.get(m, j) * i[j]).sum();
            let (c, d) = constants[section[m]];
            r.push(zi - c * b.cos_vec[m] - d * b.sin_vec[m] - b.rhs[m]);
        }
        for t in &extra {
            let zi: Complex64 = t.row.iter().zip(i).map(|(a, x)| a * x).sum();
            let h: Complex64 = t
                .terms
                .iter()
                .map(|&(g, cos, sin)| constants[g].0 * cos + constants[g].1 * sin)
                .sum();
            r.push(zi - h - t.rhs);
            rhs.push(t.rhs);
        }
        let norm = |v: &[Complex64]| v.iter().map(Complex64::norm_sqr).sum::<f64>().sqrt();
        (norm(&r), norm(&r) / norm(&rhs))
    }

    pub(crate) fn assert_residual(what: &str, s: &Solved, sources: &[(usize, Complex64)]) {
        let (abs, rel) = s.r.residual.expect("a linear solve computes its residual");
        let (a, b) = recomputed(s, sources);
        println!(
            "B2 {what}: abs {abs:.3e} (recomputed {:.1e} apart), rel {rel:.3e} ({:.1e} apart)",
            (abs - a).abs(),
            (rel - b).abs()
        );
        assert!((abs - a).abs() < 1e-12, "{what}: abs {abs:e} against {a:e}");
        assert!((rel - b).abs() < 1e-12, "{what}: rel {rel:e} against {b:e}");
        assert!(rel < 1e-6, "{what}: rel {rel:e}");
    }

    /// §8.2 test 1: the residual of a loaded deck is that of the stamped matrix and
    /// the stamped tip rows.
    #[test]
    fn the_loaded_residual_covers_the_stamped_tip_rows() {
        for w in [r1(), t27(), r3b(), identity()] {
            let (t, s) = w.off;
            let l = w.v(&format!("LD 4 {t} {s} {s} 50 20\n"));
            let feed = l.at(w.feed);
            assert_residual(&format!("{} loaded", w.name), &l, &[(feed, ONE)]);
        }
    }

    /// PR 8 spec §10 A5: the unloaded residual on both bent decks.
    #[test]
    fn the_residual_covers_the_node_rows_and_the_transverse_term() {
        for w in [r3b(), identity()] {
            let l = w.v("");
            let feed = l.at(w.feed);
            assert_residual(w.name, &l, &[(feed, ONE)]);
            assert!(!l
                .r
                .residual_inputs
                .as_ref()
                .expect("inputs")
                .corner
                .is_empty());
        }
    }

    /// §8.2 test 2: with an undriven port the right-hand side is the deck's gap plus
    /// the port's, at the voltage the network leaves there, tip rows included.
    #[test]
    fn the_networked_residual_superposes_the_tip_rows() {
        for w in [r1(), t27(), r3b(), identity()] {
            let (t, s) = w.off;
            let y = 0.02;
            let l = w.v(&format!("NT {t} {s} {t} {s} {y} 0 0 0 0 0\n"));
            let (feed, q) = (l.at(w.feed), l.at(w.off));
            // KCL at the port: V = −I/y.
            let v = -l.r.currents[q] / y;
            assert_residual(&format!("{} networked", w.name), &l, &[(feed, ONE), (q, v)]);
        }
    }

    /// §8.2 test 4 (user decision D8 of 2026-12-22): an `EX 4` solve in the linear
    /// basis has a residual, the unit solve's at the port voltage; the pulse arm
    /// still has none.
    #[test]
    fn a_linear_current_source_has_a_residual_and_a_pulse_one_has_none() {
        for w in [r1(), t27(), r3b(), identity()] {
            let (t, s) = w.feed;
            let (lt, ls) = w.off;
            let text = w.deck(
                &format!("LD 4 {lt} {ls} {ls} 50 20\n"),
                &format!("EX 4 {t} {s} 0 0.3 -0.7"),
            );
            let l = solve(&text, HallenBasis::Linear);
            let v = l.r.port_voltage.expect("a port voltage");
            assert_residual(&format!("{} EX 4", w.name), &l, &[(l.at(w.feed), v)]);
            let p = solve(&text, HallenBasis::Pulse);
            assert!(p.r.residual.is_none() && p.r.residual_inputs.is_none());
        }
    }

    /// PR 7 spec §8.3, user decision D2: `LD 5` as the product has it, `z′` times the
    /// current at each piece's midpoint, all along the piece (A), against the per-metre load integrated over the hats (B),
    /// `∫ z′·φ_j(s′)·sin(k·|s − s′|) ds′` on the midpoint rows and the tip rows.
    ///
    /// The control is (B)'s own rule for that even current: it is (A)'s closed form summed
    /// up, so the two paths must agree. As a load at each piece's node, which it was until
    /// FND-590, (A) was 0.085 to 0.0053 Ω from (B), and is 0.055 to 0.0030. (B) is converged in its own points: 200 per piece answer as 400 do.
    /// Neither a limit nor a reference is read.
    ///
    /// `z′` is the piece's load over its length: `build_loads` gives an `LD 5` piece,
    /// a refined end's outer thirds included, `wire_internal_impedance` of its own
    /// length, which is linear in it.
    ///
    /// 15 and 31 segments are the spec's meshes, and the gate's F9b.U.n15 and F9b.U.n31
    /// card for card. They were added after registration P7's one run (`holdout.toml`,
    /// 2026-12-22), which had to be those rows' first linear solve; the other seven
    /// were checked before it (user decision, amending D9).
    #[test]
    fn a_per_piece_ld5_is_near_the_load_integrated_over_the_hats() {
        let k = 2.0 * std::f64::consts::PI * F / crate::constants::C0;
        let scale = 2.0 * std::f64::consts::PI / crate::constants::ETA0;
        let mut found = Vec::new();
        for n in [11_u32, 13, 15, 17, 21, 29, 31, 33, 41] {
            let feed = (1, n.div_ceil(2));
            let text = format!(
                "CE\nGW 1 {n} 0 0 -5.3534368 0 0 5.3534368 0.001\nGE 0\nLD 5 1 0 0 1.0e6\n\
                 EX 0 1 {} 0 1 0\nFR 0 1 0 0 14 0\nEN\n",
                feed.1
            );
            let a = solve(&text, HallenBasis::Linear);
            let (segs, sources) = (&a.segs, [(a.at(feed), ONE)]);
            let route =
                PathLinear::new(segs, &crate::GroundModel::FreeSpace, F, &[]).expect("one path");
            let (cols, drawn) = route.columns();
            // `even`: the current of a piece's midpoint all along it, as (A) has it.
            let b_with = |points: u32, even: bool| -> Complex64 {
                // Entry j of the load's share of a row at `z`.
                let share = |z: f64, j: usize| -> Complex64 {
                    let mut sum = Complex64::new(0.0, 0.0);
                    // What is drawn on a tip piece is zero at that piece's midpoint.
                    let on = cols[j].iter().filter(|e| !even || e.0 < segs.len());
                    for &(p, w) in on {
                        let (piece, wire) = (&drawn[p].seg, drawn[p].piece);
                        let per_metre = a.loads[wire] / segs[wire].length;
                        let ds = piece.length / f64::from(points);
                        for q in 0..points {
                            // 0 at the piece's start, 1 at its midpoint, 2 at its end.
                            let u = (2.0 * f64::from(q) + 1.0) / f64::from(points);
                            let phi = if even {
                                w[1]
                            } else if u <= 1.0 {
                                w[0] + (w[1] - w[0]) * u
                            } else {
                                w[1] + (w[2] - w[1]) * (u - 1.0)
                            };
                            let at = piece.start[2] + 0.5 * u * piece.length;
                            sum += per_metre * (phi * ds * (k * (z - at).abs()).sin());
                        }
                    }
                    Complex64::new(0.0, -scale) * sum
                };
                let mut z = route.matrix();
                let mut tips = route.extra_rows(&sources);
                for j in 0..segs.len() {
                    for (m, s) in segs.iter().enumerate() {
                        z.add_to_entry(m, j, share(s.midpoint[2], j));
                    }
                    tips[0].row[j] += share(segs[0].start[2], j);
                    tips[1].row[j] += share(segs[segs.len() - 1].end[2], j);
                }
                let r = route.midpoint_vectors(&sources);
                let one = vec![0; segs.len()];
                let m = crate::linear::hallen_linear_system(&z, &r, &one, &[], &tips);
                let y: Vec<_> = r
                    .rhs
                    .into_iter()
                    .chain(tips.iter().map(|t| t.rhs))
                    .collect();
                let lu = crate::factored::FactoredSquare::new(m.expect("a system"));
                ONE / lu.expect("factors").solve(&y).expect("solves")[sources[0].0]
            };
            let za = a.z_in(feed);
            // (A) is the integral of an even current in closed form (FND-590).
            let control = (b_with(400, true) - za).norm();
            assert!(control < 1e-6, "{n}: an even current is (A): {control:e} Ω");
            let b400 = b_with(400, false);
            if n == 21 {
                let coarser = (b_with(200, false) - b400).norm();
                println!("B3 {n} segments: (B) at 200 against 400 points {coarser:.1e} Ω");
                assert!(coarser < 1e-6, "(B) is not converged: {coarser:e} Ω");
            }
            let gap = (b400 - za).norm();
            println!("B3 {n} segments: |Z_A − Z_B| = {gap:.4} Ω (even current: {control:.1e})");
            found.push(gap);
        }
        // The spec's threshold, u(F9b)/2 = 0.098, held for a load at the nodes too.
        assert!(found.iter().all(|g| *g < 0.06), "{found:?}");
        assert!(
            found.windows(2).all(|w| w[1] < w[0]),
            "falls with the mesh: {found:?}"
        );
    }

    /// The power budget of R1's wire at `n` segments: input, structure loss, and what
    /// the far field carries, `(k²·η₀/32π²)·∮|F|²dΩ` unclamped (`radiation_efficiency`
    /// clamps its ratio to the input at 1). `load` is ohms in series a quarter of the
    /// way along the wire, (1, 6) at 21 segments.
    fn power_budget(n: u32, load: f64, basis: HallenBasis) -> (f64, f64, f64) {
        use crate::constants::{C0, ETA0};
        use std::f64::consts::PI;
        let (feed, q) = ((1, n.div_ceil(2)), n.div_ceil(4));
        let s = solve(
            &format!(
                "CE\nGW 1 {n} 0 0 -5.3534368 0 0 5.3534368 0.001\nGE 0\nLD 4 1 {q} {q} {load} 0\n\
                 EX 0 1 {} 0 1 0\nFR 0 1 0 0 14 0\nEN\n",
                feed.1
            ),
            basis,
        );
        let input = 0.5 * s.r.source_current(s.at(feed)).re;
        let loss = crate::farfield::structure_loss_w(&s.r.currents, &s.loads);
        let (free, none) = (crate::GroundModel::FreeSpace, crate::DeckStamps::default());
        let p = crate::PatternInput::of(
            &s.segs,
            &s.r.currents,
            F,
            &free,
            crate::CurrentShape::of_basis(basis),
            &none,
        );
        let k = 2.0 * PI * F / C0;
        let radiated = k * k * ETA0 / (32.0 * PI * PI)
            * crate::farfield::integrate_power(&p.segs, &p.currents, F, &free);
        (input, loss, radiated)
    }

    /// PR 7 spec §8.4: the linear mismatch `(input − loss − radiated)/input` is within twice
    /// the pulse one plus 1e-3, on R1 with 50 Ω on (1, 6). With one element a segment in the
    /// far field it was not (2.776e-3 against 2.634e-3, FND-511). What is left is the solve's
    /// and falls with the square of the segment.
    #[test]
    fn the_linear_power_budget_is_within_the_specs_bound() {
        let mismatch = |n: u32, basis: HallenBasis| {
            let (input, loss, radiated) = power_budget(n, 50.0, basis);
            assert!(loss > 0.1 * input, "the load dissipates: {loss} of {input}");
            ((input - loss - radiated) / input).abs()
        };
        let pulse = mismatch(21, HallenBasis::Pulse);
        let linear = mismatch(21, HallenBasis::Linear);
        let finer = mismatch(41, HallenBasis::Linear);
        println!("§8.4 |mismatch|: pulse {pulse:.3e}, linear {linear:.3e}, at 41 {finer:.3e}");
        let spec_bound = 2.0 * pulse + 1e-3;
        assert!(
            linear < spec_bound,
            "linear {linear:e} is over the spec's bound {spec_bound:e}"
        );
        assert!(
            finer < linear / 3.0,
            "{finer:e} at 41 segments against {linear:e} at 21: not converging"
        );
    }

    /// FND-511: the load is not its source. The input less the structure loss stands
    /// to the radiated power as the whole input does with no load on the wire. A test
    /// of its own: a mis-priced loss moves the bound above too, and would stop there.
    #[test]
    fn fnd_511_the_load_is_not_why_the_power_budget_misses() {
        for basis in [HallenBasis::Pulse, HallenBasis::Linear] {
            let (input, loss, radiated) = power_budget(21, 50.0, basis);
            let (input0, loss0, radiated0) = power_budget(21, 0.0, basis);
            assert_eq!(loss0, 0.0);
            let rel = ((input - loss) / radiated) / (input0 / radiated0) - 1.0;
            println!("§8.4 {basis:?}: loaded against unloaded budget ratio {rel:.3e}");
            assert!(
                rel.abs() < 1e-4,
                "{basis:?}: the loaded budget is {rel:e} from the unloaded one"
            );
        }
    }
}
