// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The linear ("hat") Hallén basis on conductor paths (FND-504/505, PR 6 to PR 9d of the
//! Hallén basis redesign; candidate P4c of design v2.1 §6.2).
//!
//! The pieces of one open chain in walk order, each with its sign (+1 walked start to
//! end) and the arc length of its midpoint. Column `j` is the piecewise-linear current
//! that is 1 at piece `j`'s midpoint, 0 at every other midpoint and **0 at both free
//! tips** (pinned), linear in arc length between them. The unknown `I_j` stays the
//! current at midpoint `j` in piece `j`'s own sense, so every consumer of the currents
//! keeps its meaning and the matrix stays in deck order.
//!
//! Hallén's equation is matched at the `n` midpoints and at the two tips: the tip rows
//! are full rows, the same sums as a midpoint row with the observer at the tip, and
//! they take the place of the pulse basis's free-end rows. The system
//! ([`crate::linear::hallen_linear_system`]) is square and factored once for every excitation
//! of it ([`LinearRoute::factor`]).
//!
//! # A bent path
//!
//! Hallén's equation holds on each straight section with its own constants `(C, D)` and
//! the transverse term of the sources not parallel to it (`crate::corner`), here in its
//! hat form. A hat spans a bend as it spans any other piece boundary, so the current is
//! continuous there by construction. The two rows a bend needs are conditions on the
//! potentials at the node, between the section `a` before it and `b` after it:
//!
//! 1. the scalar potential is the same from both sides (the pulse basis's row);
//! 2. the vector potential is one vector seen along two tangents:
//!    `A·t̂_a − A·t̂_b` from the currents is the same difference of the two sections'
//!    Hallén forms.
//!
//! With `t̂_a = t̂_b` the pair gives `C_a = C_b` and `D_a = D_b`, and what is left is the
//! straight wire's system: a vanishing bend is the straight wire, where the pulse
//! basis's continuity row steps by up to 0.55 Ω (PR 8 spec §2.3, §7). A feed, load or
//! port beside a bend needs no rule of its own (FND-270, FND-278 are the pulse row's).
//!
//! # Several conductors
//!
//! Separate conductors are one system (PR 9c): each brings its own hats, homogeneous
//! origin, sections, two tip rows and bend rows, and nothing of the equation above
//! changes. They meet in two places: the vector potential of a row is every conductor's
//! ([`row_at`]), and so is the transverse term, which a straight conductor therefore has
//! when another is not parallel to it. A source or a load is a term of its own
//! conductor's equation only (`gap_at`): along another there is no arc length from it.
//!
//! # Over ground
//!
//! A conductor above the ground, not touching it, meets the image of every piece, its own
//! included (PR 9d). [`crate::hallen_session::corner_sources`] is the one list of what a
//! row sums over: the pieces, then their images, each the geometric mirror of its piece
//! with the hat's weights in the same order and `−Γ` times its current, which is `Γ` times
//! the image current `(−Jx, −Jy, Jz)`. `Γ` is 1 over perfect ground and the pulse fill's
//! coefficient over a finite one, so every entry is affine in it. The images enter in
//! [`row_at`] and [`section_corner`] and nowhere else: the constants, the source terms,
//! the loads and the hats are the real wire's. A section's own pieces have no share in its
//! transverse term; their images have.
//!
//! # A plane wave
//!
//! A receiving antenna's source term is the incident field's, integrated along the whole
//! conductor in closed form ([`crate::planewave::IncidentField::path_entry`], PR 9e), at
//! the midpoints and at the tips. It is a superposition of gaps, so it is continuous at a
//! bend with its slope and the bend rows have no share of it. The pulse basis takes the
//! same field as a gap at each midpoint. Over a ground the field has a second wave, the
//! reflected one, whose cosine with the wire is another; on perfect ground touched by the
//! wire it falls on the image half too, though that half is solved in free space.
//!
//! # On perfect ground
//!
//! A structure standing on perfect ground is solved on the graph, its images as sources and
//! its foot a node where the scalar potential is zero ([`GraphLinear`], FND-551).
//!
//! # A junction, a closed loop, a radius step
//!
//! None of the three is a path. A deck with one of them is solved on the graph of its
//! straight sections ([`GraphLinear`], PR 9h; over ground, on it and under a wave since
//! PR 9i), by the same row functions; every other deck keeps the path route, bit for bit
//! ([`LinearRoute`]).
//!
//! # One of each
//!
//! Every row is one [`Site`], a point on a conductor with the tangent it is seen along:
//! its entries are [`row_at`]'s, its transverse term [`section_corner`]'s, its `cos`,
//! `sin` and source term [`PathLinear::sample`]'s, so no kind of row can be integrated
//! or sampled two ways. A
//! load, an `EX 4` source and a network port are each a gap at a piece's midpoint, a
//! node of this basis (PR 7), and enter through
//! [`crate::excitation::path_gap_entry`], the function the pulse basis's path vectors
//! are built by.

use num_complex::Complex64;

use crate::constants::C0;
use crate::corner::SectionFrame;
use crate::excitation::HallenRhs;
use crate::factored::FactoredSquare;
use crate::geometry::{ConductorPath, GroundModel, Segment};
use crate::hallen_session::{CornerSource, HallenSessionError, ResidualRow};
use crate::hat_elem::{hat_elem, Observer};
use crate::linear::{HomogeneousSpan, SolveError, HOMOGENEOUS_SPAN_REL};
use crate::matrix::ZMatrix;
use crate::planewave::IncidentField;
use crate::section_graph::{GraphRefusal, SectionGraph};
use std::borrow::Cow;

/// One basis column: the pieces it covers, each with its weight at the piece's
/// start, midpoint and end (linear between, kinked at the midpoint), in the piece's
/// own sense.
pub(crate) type HatColumn = Vec<(usize, [f64; 3])>;

/// The pinned hat columns of the conductor paths `paths`, by deck index. A hat never
/// leaves its own conductor.
///
/// In walk order, with `v(a, b) = h_a / (h_a + h_b)`, column `j` carries
/// `[0, 0, v(j−1, j)]` on piece `j − 1`, `[v(j−1, j), 1, v(j+1, j)]` on piece `j` (0 at
/// a tip side) and `[v(j+1, j), 0, 0]` on piece `j + 1`, whether or not the wire bends
/// between them. In a piece's own sense those weights are multiplied by the product of
/// the two signs, and the start and end swapped on a piece walked in reverse: the only
/// place a sign enters the fill. The order of the entries — previous neighbour, next
/// neighbour, own piece — is the order the sums are taken in.
pub(crate) fn hat_columns(segs: &[Segment], paths: &[ConductorPath]) -> Vec<HatColumn> {
    let mut cols = vec![HatColumn::new(); segs.len()];
    for path in paths {
        path_hats(segs, path, &mut cols);
    }
    cols
}

/// [`hat_columns`] of one path, into `cols`.
fn path_hats(segs: &[Segment], path: &ConductorPath, cols: &mut [HatColumn]) {
    let n = path.segs.len();
    let h: Vec<f64> = path.segs.iter().map(|&m| segs[m].length).collect();
    for j in 0..n {
        // `w` in walk sense, on the piece at position `p`.
        let entry = |p: usize, w: [f64; 3]| {
            let sign = path.signs[p] * path.signs[j];
            let w = if path.signs[p] < 0.0 {
                [w[2], w[1], w[0]]
            } else {
                w
            };
            (path.segs[p], w.map(|x| x * sign))
        };
        let mut own = [0.0, 1.0, 0.0];
        let col = &mut cols[path.segs[j]];
        if j > 0 {
            let v = h[j - 1] / (h[j - 1] + h[j]);
            own[0] = v;
            col.push(entry(j - 1, [0.0, 0.0, v]));
        }
        if j + 1 < n {
            let v = h[j + 1] / (h[j] + h[j + 1]);
            own[2] = v;
            col.push(entry(j + 1, [v, 0.0, 0.0]));
        }
        col.push(entry(j, own));
    }
}

/// One row of the linear system at an observer: entry `j` is column `j`'s
/// vector potential there, its images' included.
///
/// `sources` is [`crate::hallen_session::corner_sources`]' list, taken copy by copy
/// ([`pieces_in`]).
pub(crate) fn row_at(
    obs: &Observer,
    sources: &[CornerSource],
    cols: &[HatColumn],
    k: f64,
) -> Vec<Complex64> {
    let on = |c: &HatColumn, copy: &[CornerSource]| -> Complex64 {
        c.iter()
            .map(|&(p, w)| hat_elem(obs, &copy[p].seg, k, w) * copy[p].weight)
            .sum()
    };
    let pieces = pieces_in(sources);
    cols.iter()
        .map(|c| sources.chunks(pieces).map(|copy| on(c, copy)).sum())
        .collect()
}

/// How many pieces a copy has, those drawn on the tips too, read from the list of what a
/// row sums over: the pieces in deck order and, over a ground, their images in the same
/// order, so each run of this many is one copy of the wires at one weight. Not the number
/// of columns, which a graph with end currents has more of ([`GraphLinear`]).
fn pieces_in(sources: &[CornerSource]) -> usize {
    sources.last().map_or(1, |s| s.col + 1)
}

/// A point on the path at which Hallén's equation is written.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Site {
    /// The point, the direction the vector potential is taken along, and the radius.
    obs: Observer,
    /// The straight section whose `(C, D)` the row takes.
    section: usize,
    /// The conductor it is on, an index into [`PathLinear::paths`]: arc lengths of two
    /// conductors have nothing to do with each other. On a graph it is the section
    /// ([`GraphLinear::paths`]): arc length runs along no more than that.
    conductor: usize,
    /// Arc length, from its path's homogeneous origin.
    s: f64,
    /// `obs.dir` against the walk: −1 at the midpoint of a piece walked in reverse,
    /// whose row is written in its own sense; +1 at a tip.
    sign: f64,
    /// The length of the piece it is on.
    length: f64,
}

/// A row of the linear system that is not a row of its matrix:
/// `row · I − Σ (cos·C_g + sin·D_g) = rhs` over `terms`, each `(section g, cos, sin)`.
#[derive(Debug, Clone)]
pub(crate) struct ExtraRow {
    pub(crate) row: Vec<Complex64>,
    pub(crate) terms: Vec<(usize, f64, f64)>,
    pub(crate) rhs: Complex64,
}

/// The conductor paths of `segs`, each an open chain, or the slug of what the linear
/// route does not solve: `unsupported-topology` where they do not decompose into open
/// chains (or there is none), and `one-segment-section` where a conductor has a straight
/// section of a single piece, one collocation point for two constants (PR 8 decision D7:
/// unexamined, so refused). A conductor of one piece is such a section.
///
/// Nor a change of radius: a section has one `(C, D)`, which takes a stepped wire for a
/// uniform one and leaves most of the step's reactance out. A step between two wires is a
/// node of the section graph, so one arrives here only where that graph does not take the
/// wires, because a straight run between nodes has one segment (`one-segment-section`), or
/// where no wire ends at the step, inside a `GC` taper (`tapered-wire`). Every path route is
/// built from this list, driven or receiving, over a ground or in free
/// space.
pub(crate) fn linear_paths(segs: &[Segment]) -> Result<Vec<ConductorPath>, &'static str> {
    let paths = crate::geometry::build_conductor_paths(segs).unwrap_or_default();
    if paths.is_empty() {
        Err("unsupported-topology")
    } else if has_single_piece_section(segs) {
        Err("one-segment-section")
    } else if paths.iter().any(|p| radius_changes(segs, &p.segs)) {
        Err(match crate::section_graph::section_graph(segs) {
            Err(GraphRefusal::OneSegmentRun { .. }) => "one-segment-section",
            _ => TAPERED_WIRE,
        })
    } else {
        Ok(paths)
    }
}

/// Whether two neighbours of the pieces `run`, in walk order, differ in radius
/// ([`crate::geometry::one_radius`]). A smaller step is none, as on the section graph.
pub(crate) fn radius_changes(segs: &[Segment], run: &[usize]) -> bool {
    run.windows(2)
        .any(|w| !crate::geometry::one_radius(&segs[w[0]], &segs[w[1]]))
}

/// Whether a section of `graph` changes radius along itself: a `GC` taper on a deck that is
/// on the graph for a junction, a loop or a step elsewhere. Its section has one `(C, D)`
/// too, and [`linear_paths`] is not asked there.
pub(crate) fn has_tapered_section(segs: &[Segment], graph: &SectionGraph) -> bool {
    graph.sections.iter().any(|s| radius_changes(segs, &s.segs))
}

/// Whether a conductor path of `segs` has a straight section of a single piece. Asked of
/// a grounded deck, which is solved on the graph, where [`linear_paths`] is not asked.
pub(crate) fn has_single_piece_section(segs: &[Segment]) -> bool {
    !single_piece_sections(segs).is_empty()
}

/// The pieces of `segs` that are a straight section of a conductor path by themselves,
/// as segment indices; none where the wires do not decompose into paths.
pub(crate) fn single_piece_sections(segs: &[Segment]) -> Vec<usize> {
    crate::geometry::build_conductor_paths(segs)
        .unwrap_or_default()
        .iter()
        .flat_map(|p| {
            crate::hallen_session::section_starts(segs, p, crate::HallenBasis::Linear)
                .windows(2)
                .filter(|w| w[1] - w[0] < 2)
                .map(|w| p.segs[w[0]])
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The site at position `i`'s midpoint (`side` 0), entry (−1) or exit (+1) on conductor
/// `c`, seen along the walk.
fn site_at(
    segs: &[Segment],
    path: &ConductorPath,
    c: usize,
    section_of: &[usize],
    i: usize,
    side: f64,
) -> Site {
    let sg = &segs[path.segs[i]];
    let sign = path.signs[i];
    let point = if side == 0.0 {
        sg.midpoint
    } else if side * sign > 0.0 {
        sg.end
    } else {
        sg.start
    };
    Site {
        obs: Observer {
            point,
            dir: sg.direction.map(|d| d * sign),
            radius: sg.radius,
        },
        section: section_of[path.segs[i]],
        conductor: c,
        s: path.s_mid[i] + side * sg.length / 2.0,
        sign: 1.0,
        length: sg.length,
    }
}

/// A section between its two ends: the frame its transverse term is measured in, and
/// the end that is not its reference.
struct SectionEnds {
    frame: SectionFrame,
    other: Site,
}

impl SectionEnds {
    /// What [`section_corner`] asks of a site of this section.
    fn target(&self, at: &Site) -> (f64, f64) {
        (self.frame.dir * (at.s - self.frame.s_ref), at.obs.radius)
    }

    /// The section's midpoints, then its other end.
    fn targets(
        &self,
        path: &ConductorPath,
        pieces: &std::ops::Range<usize>,
        midpoints: &[Site],
    ) -> Vec<(f64, f64)> {
        path.segs[pieces.clone()]
            .iter()
            .map(|&m| &midpoints[m])
            .chain([&self.other])
            .map(|at| self.target(at))
            .collect()
    }
}

/// Section `x` of conductor `c`: referenced at its start node, the first at its end node.
/// So where the conductor bends no tip is a reference; a conductor of one section, which
/// has no bend, is referenced at its last tip, whose row then has no transverse term. The
/// frame's direction is [`crate::hallen_session::section_tangent`]'s.
fn section_ends(
    segs: &[Segment],
    path: &ConductorPath,
    c: usize,
    section_of: &[usize],
    starts: &[usize],
    x: usize,
) -> SectionEnds {
    ends_of(segs, path, c, section_of, starts[x]..starts[x + 1], x == 0)
}

/// The two ends of the section over `pieces` of `path`, referenced at its end node where
/// `at_end`, else at its start node.
fn ends_of(
    segs: &[Segment],
    path: &ConductorPath,
    c: usize,
    section_of: &[usize],
    pieces: std::ops::Range<usize>,
    at_end: bool,
) -> SectionEnds {
    let (first, last) = (pieces.start, pieces.end - 1);
    let site = |i: usize, side: f64| site_at(segs, path, c, section_of, i, side);
    let (reference, other) = if at_end {
        (site(last, 1.0), site(first, -1.0))
    } else {
        (site(first, -1.0), site(last, 1.0))
    };
    let tan = crate::hallen_session::section_tangent(
        site(first, 0.0).obs.dir,
        site(first, -1.0).obs.point,
        site(last, 1.0).obs.point,
        crate::hallen_session::smallest_radius(segs, &path.segs[first..=last]),
    );
    let origin = (reference.s, reference.obs.point, tan);
    SectionEnds {
        frame: crate::hallen_session::path_frame(segs, path, pieces, origin),
        other,
    }
}

thread_local! {
    /// Whether the solve on this thread is one of enough to fill the pool ([`on_a_full_pool`]).
    static POOL_IS_FULL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `solve`, one of a sweep's points, and tells it whether the points alone keep every
/// thread of the pool busy (`full`): a small deck then stays on its own thread. A pure
/// scheduling choice, on which no result depends.
pub fn on_a_full_pool<T>(full: bool, solve: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            POOL_IS_FULL.set(self.0);
        }
    }
    let _restore = Restore(POOL_IS_FULL.replace(full));
    solve()
}

/// Whether this thread is inside a solve of [`on_a_full_pool`] told so.
pub fn pool_is_full() -> bool {
    POOL_IS_FULL.get()
}

/// Whether the rows and corner terms of a deck of `pieces` run across the rayon pool. A pure
/// scheduling choice: both arms give the same bits.
///
/// They do on every deck, however small, unless a sweep's points fill the pool: a V of 2 + 2
/// segments takes 7 ms for its corner term on one thread, and no size was measured where one
/// thread is the better choice (FND-557). On a full pool spreading gains a few percent at
/// best and made 2001 points of a V 28 % slower, so a deck below 128 pieces stays there.
fn spreads(pieces: usize) -> bool {
    const MIN_PIECES_ON_A_FULL_POOL: usize = 128;
    pieces >= MIN_PIECES_ON_A_FULL_POOL || !pool_is_full()
}

/// `term` of each of `sections` sections of a deck of `pieces`, in order. Across the pool as
/// well as within a section ([`section_corner`]): a short section waits for the few sources
/// beside it, and a finely curved wire has hundreds of sections (FND-575).
fn each_section<T: Send>(
    sections: usize,
    pieces: usize,
    term: impl Fn(usize) -> T + Send + Sync,
) -> Vec<T> {
    use rayon::prelude::*;
    if spreads(pieces) {
        (0..sections).into_par_iter().map(term).collect()
    } else {
        (0..sections).map(term).collect()
    }
}

/// The transverse term of one straight section, in its hat form, at `targets`: per
/// target `(t, radius)` — `t` from the section's reference node, the observer's radius
/// — the row `∫ F(s″) cos k(s − s″) ds″` over the columns, from the reference to the
/// target along the walk; and beside them the last target's row with the kernel
/// `sin k(s − s″)`, what the scalar potential takes at a node (`crate::corner`).
///
/// The sources are [`row_at`]'s. `own` are the section's own pieces, which are straight by
/// its definition and so no sources of its term, though their images are
/// ([`CornerSource::acts_on`], FND-515). Beside it the end terms of the pieces at every
/// bend and branch, the section's own and parallel ones too ([`CornerSource::run_ends`],
/// FND-547). `None` where there are neither: a straight path in free space, or level or
/// upright over a ground, has no such term. One pass per source serves every target of one radius
/// ([`crate::corner::running_hat_cs`]); which other targets are in the list does not
/// enter a value's bits. The passes run across the rayon pool where [`spreads`] says so.
fn section_corner(
    sources: &[CornerSource],
    cols: &[HatColumn],
    frame: &SectionFrame,
    own: &[usize],
    k: f64,
    targets: &[(f64, f64)],
) -> Option<(Vec<Vec<Complex64>>, Vec<Complex64>)> {
    use rayon::prelude::*;
    let zero = Complex64::new(0.0, 0.0);
    let ts: Vec<f64> = targets.iter().map(|t| t.0).collect();
    let mut radii: Vec<f64> = Vec::new();
    for &(_, a) in targets {
        if !radii.contains(&a) {
            radii.push(a);
        }
    }
    // Per source: the cos-kernel values of its three unit weights at each target, and the
    // last target's with the sin kernel, times the weight its current carries.
    type Units = (Vec<[Complex64; 3]>, [Complex64; 3]);
    let pass = |src: &CornerSource| -> Option<Units> {
        let share = src.share(sources, frame.tan, own);
        if !share.acts && share.ends == [false; 2] {
            return None;
        }
        let mut cos = vec![[zero; 3]; targets.len()];
        let mut sin = [zero; 3];
        for &a in &radii {
            let pairs = crate::corner::running_hat_cs(frame, &src.seg, k, a, &ts, share);
            for (i, (&(t, radius), pair)) in targets.iter().zip(pairs).enumerate() {
                if radius == a {
                    cos[i] =
                        pair.map(|p| crate::corner::cos_kernel(frame.dir, t, p, k) * src.weight);
                    sin = pair.map(|p| crate::corner::sin_kernel(t, p, k) * src.weight);
                }
            }
        }
        Some((cos, sin))
    };
    let (n, pieces) = (cols.len(), pieces_in(sources));
    let units: Vec<Option<Units>> = if spreads(pieces) {
        sources.par_iter().map(pass).collect()
    } else {
        sources.iter().map(pass).collect()
    };
    if units.iter().all(Option::is_none) {
        return None;
    }
    let mut cos = vec![vec![zero; n]; targets.len()];
    let mut sin = vec![zero; n];
    for (j, col) in cols.iter().enumerate() {
        for (copy, &(p, w)) in units
            .chunks(pieces)
            .flat_map(|c| col.iter().map(move |e| (c, e)))
        {
            if let Some((c, s)) = &copy[p] {
                for (row, unit) in cos.iter_mut().zip(c) {
                    row[j] += crate::corner::weighted(unit, w);
                }
                sin[j] += crate::corner::weighted(s, w);
            }
        }
    }
    Some((cos, sin))
}

/// What a solve of the linear route responds to: the one seam at which the midpoint rows
/// and the tip rows take their source term ([`PathLinear::sample`]).
#[derive(Clone, Copy)]
pub(crate) enum Excitation<'e> {
    /// Delta gaps, `(segment, volts)`.
    Gaps(&'e [(usize, Complex64)]),
    /// An incident plane wave, with what a ground reflects of it (PR 9e).
    Wave(&'e IncidentField),
}

impl<'e, T: AsRef<[(usize, Complex64)]> + ?Sized> From<&'e T> for Excitation<'e> {
    fn from(gaps: &'e T) -> Self {
        Self::Gaps(gaps.as_ref())
    }
}

/// The path route at one frequency: every solve of it — the deck's own response, each
/// network port's unit-gap response, an `EX 4` deck's unit solve, each direction of a
/// receiving antenna's — goes through [`LinearSystem::answer`] with its own [`Excitation`]
/// (FND-504, PR 7, PR 9e).
///
/// The rows beyond the matrix's are built once, with the loads in them; only their
/// source terms belong to one excitation ([`LinearSystem::right_side`]).
pub(crate) struct PathLinear<'a> {
    /// Borrowed for one solve, owned by a receive plan ([`LinearRoute::into_owned`]).
    segs: Cow<'a, [Segment]>,
    /// The pieces and, over a ground, their images: what every row sums over
    /// ([`crate::hallen_session::corner_sources`]).
    sources: Vec<CornerSource>,
    k: f64,
    /// The conductor paths, the arc lengths of each measured from the mean of its own
    /// first and last midpoints': its homogeneous origin.
    paths: Vec<ConductorPath>,
    cols: Vec<HatColumn>,
    /// The section of each piece, by deck index: the sections of every conductor are
    /// numbered in one sequence, a conductor's after those of the ones before it.
    section_of: Vec<usize>,
    /// The midpoint of each piece, by deck index.
    midpoints: Vec<Site>,
    /// The transverse term of the midpoint rows, `(row, column, value)` in deck order.
    corner: Vec<(usize, usize, Complex64)>,
    /// The free tips, two per conductor in walk order, and their rows' entries, loads and
    /// transverse term included.
    tips: Vec<(Site, Vec<Complex64>)>,
    /// The two rows at each bend, by conductor in walk order. No source, load or port enters them:
    /// its term is one function along the path, continuous at the node with its slope.
    nodes: Vec<ExtraRow>,
}

impl<'a> PathLinear<'a> {
    /// The route for the conductors of `segs` over `ground` with the per-segment series
    /// impedances `loads` (ohms; the diagonal every frontend builds, `LD` and `--loads-config`
    /// alike), or [`linear_paths`]'s slug.
    ///
    /// The matrix it is solved with is [`Self::matrix`]'s, its midpoint rows stamped by
    /// the call every Hallén matrix takes ([`crate::stamps::stamp_hallen_load_columns`])
    /// on [`Self::paths`]. The tip rows are not rows of that matrix, so their share is
    /// added here: a load is a gap of `−Z_p·I_p` at piece `p`'s midpoint, where the
    /// current is the unknown `I_p` itself, and it enters every row at that piece's
    /// column.
    pub(crate) fn new(
        segs: &'a [Segment],
        ground: &GroundModel,
        freq_hz: f64,
        loads: &[Complex64],
    ) -> Result<Self, &'static str> {
        let k = 2.0 * std::f64::consts::PI * freq_hz / C0;
        let mut paths = linear_paths(segs)?;
        for path in &mut paths {
            let origin = (path.s_mid[0] + path.s_mid[path.segs.len() - 1]) / 2.0;
            path.s_mid.iter_mut().for_each(|s| *s -= origin);
        }
        let mut cols = hat_columns(segs, &paths);
        let tips = paths.iter().flat_map(|p| {
            let last = p.segs.len() - 1;
            [
                (p.segs[0], p.signs[0] < 0.0),
                (p.segs[last], p.signs[last] > 0.0),
            ]
        });
        let drawn = crate::tip_current::draw(segs, tips, &mut cols);
        let starts: Vec<Vec<usize>> = paths
            .iter()
            .map(|p| crate::hallen_session::section_starts(segs, p, crate::HallenBasis::Linear))
            .collect();
        let mut section_of = vec![0; segs.len()];
        let sections = paths.iter().zip(&starts).flat_map(|(path, starts)| {
            starts
                .windows(2)
                .map(|w| &path.segs[w[0]..w[1]])
                .collect::<Vec<_>>()
        });
        for (x, pieces) in sections.enumerate() {
            for &m in pieces {
                section_of[m] = x;
            }
        }
        // Every piece is on a path; the first site only fills the list.
        let mut midpoints = vec![site_at(segs, &paths[0], 0, &section_of, 0, 0.0); segs.len()];
        for (c, path) in paths.iter().enumerate() {
            for (i, &m) in path.segs.iter().enumerate() {
                midpoints[m] = Site {
                    obs: Observer::midpoint_of(&segs[m]),
                    sign: path.signs[i],
                    ..site_at(segs, path, c, &section_of, i, 0.0)
                };
            }
        }
        let mut route = Self {
            segs: Cow::Borrowed(segs),
            sources: crate::hallen_session::sources_with_tips(segs, &drawn, ground, freq_hz),
            k,
            paths: Vec::new(),
            cols,
            section_of,
            midpoints,
            corner: Vec::new(),
            tips: Vec::new(),
            nodes: Vec::new(),
        };
        for (c, (path, starts)) in paths.iter().zip(&starts).enumerate() {
            route.add_conductor(path, c, starts, loads);
        }
        route.paths = paths;
        Ok(route)
    }

    /// The columns, and the pieces their entries number.
    #[cfg(test)]
    pub(crate) fn columns(&self) -> (&[HatColumn], &[CornerSource]) {
        (&self.cols, &self.sources)
    }

    /// [`LinearRoute::into_owned`].
    fn into_owned(self) -> PathLinear<'static> {
        PathLinear {
            segs: Cow::Owned(self.segs.into_owned()),
            sources: self.sources,
            k: self.k,
            paths: self.paths,
            cols: self.cols,
            section_of: self.section_of,
            midpoints: self.midpoints,
            corner: self.corner,
            tips: self.tips,
            nodes: self.nodes,
        }
    }

    /// The rows of conductor `c` beyond its midpoints', and the transverse term of all of
    /// them. `starts` are its [`crate::hallen_session::section_starts`].
    fn add_conductor(
        &mut self,
        path: &ConductorPath,
        c: usize,
        starts: &[usize],
        loads: &[Complex64],
    ) {
        let (segs, k, n) = (&*self.segs, self.k, path.segs.len());
        let (cols, section_of, midpoints) = (&self.cols, &self.section_of, &self.midpoints);
        let sources = &self.sources;
        let site = |i: usize, side: f64| site_at(segs, path, c, section_of, i, side);
        let mut tips = [site(0, -1.0), site(n - 1, 1.0)].map(|t| {
            let mut row = row_at(&t.obs, sources, cols, k);
            for (p, &z_load) in loads.iter().enumerate() {
                if z_load != Complex64::new(0.0, 0.0) {
                    row[p] += gap_at(midpoints, &t, p, z_load, k);
                }
            }
            (t, row)
        });

        // Each section's transverse term, referenced at its start node, the first
        // section's at its end node: at the midpoints and at the section's other end,
        // which is a tip or the next bend. A node referenced from both sides has no
        // entry in `far`.
        let zero = Complex64::new(0.0, 0.0);
        let mut far: Vec<Option<(Vec<Complex64>, Vec<Complex64>)>> = Vec::new();
        let last = starts.len() - 2;
        let term = |x: usize| {
            let w = starts[x]..starts[x + 1];
            let ends = section_ends(segs, path, c, section_of, starts, x);
            let targets = ends.targets(path, &w, midpoints);
            section_corner(sources, cols, &ends.frame, &path.segs[w], k, &targets)
        };
        for (x, term) in each_section(starts.len() - 1, segs.len(), term)
            .into_iter()
            .enumerate()
        {
            let own = &path.segs[starts[x]..starts[x + 1]];
            let Some((mut rows, sin)) = term else {
                far.push(None);
                continue;
            };
            let end = rows.pop().expect("the section's other end");
            for (&m, row) in own.iter().zip(&rows) {
                let sign = midpoints[m].sign;
                self.corner.extend(
                    (0..segs.len())
                        .filter(|&j| row[j] != zero)
                        .map(|j| (m, j, row[j] * sign)),
                );
            }
            // The first section's other end is the first tip, also where it is the only
            // section: the last tip is then its reference, and takes nothing.
            let tip = match x {
                0 => Some(0),
                _ if x == last => Some(1),
                _ => None,
            };
            if let Some(tip) = tip {
                for (e, c) in tips[tip].1.iter_mut().zip(&end) {
                    *e += c;
                }
            }
            far.push((x > 0 && x < last).then_some((end, sin)));
        }

        // The conductor's first section among all.
        let base = section_of[path.segs[0]];
        for (a, &start) in starts[1..=last].iter().enumerate() {
            let (before, after) = (site(start - 1, 1.0), site(start, -1.0));
            // One node, one radius: with one tangent the jump row below then vanishes, and
            // a vanishing bend is the straight wire. The mean of two sides within the
            // junction tolerance is the choice that does not depend on the walk's
            // direction. No test holds it: one side's radius instead moves Z by 6e-7 Ω at
            // a 0.9 µm step, under the bound two spellings are held to.
            let radius = (before.obs.radius + after.obs.radius) / 2.0;
            let seen = |dir: [f64; 3]| {
                let obs = Observer {
                    point: before.obs.point,
                    dir,
                    radius,
                };
                row_at(&obs, sources, cols, k)
            };
            let mut jump: Vec<Complex64> = seen(before.obs.dir)
                .iter()
                .zip(seen(after.obs.dir))
                .map(|(p, q)| p - q)
                .collect();
            let mut potential = vec![zero; segs.len()];
            // Section `a`'s term where it is not referenced here.
            if let Some((cos, sin)) = &far[a] {
                for (e, c) in jump.iter_mut().zip(cos) {
                    *e += c;
                }
                potential.clone_from(sin);
            }
            let (sin, cos) = (k * before.s).sin_cos();
            self.nodes.push(ExtraRow {
                row: potential,
                terms: vec![(base + a, sin, -cos), (base + a + 1, -sin, cos)],
                rhs: zero,
            });
            self.nodes.push(ExtraRow {
                row: jump,
                terms: vec![(base + a, cos, sin), (base + a + 1, -cos, -sin)],
                rhs: zero,
            });
        }
        self.tips.extend(tips);
    }

    /// The transverse term of the midpoint rows: what the solve and the residual add to
    /// the matrix ([`crate::hallen_session::ResidualInputs::corner`]).
    pub(crate) fn corner(&self) -> &[(usize, usize, Complex64)] {
        &self.corner
    }

    /// The paths the route solves on, each in its own frame: what the loads are stamped
    /// on, so all of them, or a load would reach a conductor it is not on.
    pub(crate) fn paths(&self) -> &[ConductorPath] {
        &self.paths
    }

    /// The matrix of the route, unloaded: row `i` at piece `i`'s midpoint, column `j`
    /// hat `j`. Tagged [`crate::HallenBasis::Linear`].
    ///
    /// The only builder of a linear matrix; parallel over rows where [`spreads`] says so.
    pub(crate) fn matrix(&self) -> ZMatrix {
        use rayon::prelude::*;
        let row = |i: usize| row_at(&self.midpoints[i].obs, &self.sources, &self.cols, self.k);
        let rows: Vec<Vec<Complex64>> = if spreads(self.segs.len()) {
            (0..self.segs.len()).into_par_iter().map(row).collect()
        } else {
            (0..self.segs.len()).map(row).collect()
        };
        ZMatrix::linear_from_flat(&self.segs, rows.into_iter().flatten().collect())
    }

    /// `(cos(k·s), sin(k·s), P(s))` of Hallén's equation at a site, each times the
    /// site's sign: `P` is the source term of `drive`, one function of arc length along
    /// the whole conductor the site is on.
    pub(crate) fn sample<'e>(
        &self,
        at: &Site,
        drive: impl Into<Excitation<'e>>,
    ) -> (f64, f64, Complex64) {
        let rhs = match drive.into() {
            Excitation::Gaps(gaps) => gaps_at(&self.midpoints, at, gaps, self.k),
            Excitation::Wave(field) => wave_at(&self.segs, &self.paths, &self.midpoints, at, field),
        };
        let (sin, cos) = (self.k * at.s).sin_cos();
        (at.sign * cos, at.sign * sin, rhs)
    }

    /// [`LinearRoute::widen_loads`].
    #[cfg(test)]
    pub(crate) fn widen_loads(&self, z: &mut ZMatrix, lumped: &[Complex64]) {
        widen_loads(&self.midpoints, self.k, z, lumped);
    }

    /// The midpoint rows' vectors for `drive`.
    pub(crate) fn midpoint_vectors<'e>(&self, drive: impl Into<Excitation<'e>>) -> HallenRhs {
        let drive = drive.into();
        let mut out = HallenRhs {
            rhs: Vec::new(),
            cos_vec: Vec::new(),
            sin_vec: Vec::new(),
        };
        for m in &self.midpoints {
            let (c, s, r) = self.sample(m, drive);
            out.cos_vec.push(c);
            out.sin_vec.push(s);
            out.rhs.push(r);
        }
        out
    }

    /// The rows beyond the matrix's for `drive`: the two tip rows of each conductor, then
    /// the two rows of each bend, in walk order.
    pub(crate) fn extra_rows<'e>(&self, drive: impl Into<Excitation<'e>>) -> Vec<ExtraRow> {
        let drive = drive.into();
        self.tips
            .iter()
            .map(|(t, row)| {
                let (cos, sin, rhs) = self.sample(t, drive);
                ExtraRow {
                    row: row.clone(),
                    terms: vec![(t.section, cos, sin)],
                    rhs,
                }
            })
            .chain(self.nodes.iter().cloned())
            .collect()
    }
}

impl LinearSystem for PathLinear<'_> {
    fn first_constant(&self) -> usize {
        self.segs.len()
    }

    fn system(&self, z: &ZMatrix) -> Result<Vec<Vec<Complex64>>, SolveError> {
        // The entries belong to no drive, so none is named.
        let none = Excitation::Gaps(&[]);
        crate::linear::hallen_linear_system(
            z,
            &self.midpoint_vectors(none),
            &self.section_of,
            &self.corner,
            &self.extra_rows(none),
        )
    }

    /// A bend's rows take no source.
    fn right_side(&self, drive: Excitation) -> Vec<Complex64> {
        let tips = self.tips.iter().map(|(t, _)| t);
        self.midpoints
            .iter()
            .chain(tips)
            .map(|at| self.sample(at, drive).2)
            .chain(self.nodes.iter().map(|r| r.rhs))
            .collect()
    }

    fn response(&self, x: &[Complex64], y: &[Complex64], pivot_ratio: f64) -> LinearResponse {
        let n = self.segs.len();
        let none = Excitation::Gaps(&[]);
        let v = self.midpoint_vectors(none);
        let c = &x[n..];
        let sections = c.len() / 2;
        LinearResponse {
            homogeneous: crate::linear::hallen_homogeneous_paths(
                &v.cos_vec,
                &v.sin_vec,
                c,
                &self.section_of,
            ),
            rhs: y[..n].to_vec(),
            extra_rows: self
                .extra_rows(none)
                .into_iter()
                .zip(&y[n..])
                .map(|(t, &rhs)| ResidualRow {
                    homogeneous: t
                        .terms
                        .iter()
                        .map(|&(g, cos, sin)| c[g] * cos + c[sections + g] * sin)
                        .sum(),
                    entries: t.row,
                    rhs,
                })
                .collect(),
            currents: x[..n].to_vec(),
            pivot_ratio,
        }
    }
}

/// The square system of a linear route, and what is read off its solution: the two routes
/// differ in these four, and are factored and answered by one code.
///
/// The unknowns are the currents, the segments' first, and then the constants of the
/// homogeneous solutions.
pub(crate) trait LinearSystem {
    /// The column of the first constant.
    fn first_constant(&self) -> usize;

    /// The system by rows, the midpoints' first; `z` is the route's matrix with the same
    /// loads stamped. A matrix of another basis or size is refused.
    fn system(&self, z: &ZMatrix) -> Result<Vec<Vec<Complex64>>, SolveError>;

    /// The right-hand side for `drive`, row for row.
    fn right_side(&self, drive: Excitation) -> Vec<Complex64>;

    /// What a solve returns, from the solution `x` for the right side `y`.
    fn response(&self, x: &[Complex64], y: &[Complex64], pivot_ratio: f64) -> LinearResponse;

    /// The system over `z`, factored.
    fn factors(&self, z: &ZMatrix) -> Result<Factors, HallenSessionError> {
        let m = self.system(z).map_err(HallenSessionError::Solve)?;
        let constants = ConstantColumns::of(&m, self.first_constant());
        let lu = FactoredSquare::new(m).map_err(HallenSessionError::Solve)?;
        Ok(Factors { lu, constants })
    }

    /// The response to `drive` of the system `factors` are of.
    ///
    /// An empty list of gaps is an error, not a zero answer: a current-driven deck has no
    /// delta gap, so a caller that read the deck's gaps there would solve nothing. A wave
    /// with no field along any conductor (cross-polarised, or end-on) is an answer: no
    /// current. A drive the constants absorb whole is refused (FND-227), each drive by
    /// itself.
    fn answer(
        &self,
        factors: &Factors,
        drive: Excitation,
    ) -> Result<LinearResponse, HallenSessionError> {
        if matches!(drive, Excitation::Gaps([])) {
            return Err(HallenSessionError::Excitation(
                "the linear Hallén route was asked for the response to no source".into(),
            ));
        }
        self.answer_to(factors, &self.right_side(drive))
    }

    /// The response to the right side `y`.
    fn answer_to(
        &self,
        factors: &Factors,
        y: &[Complex64],
    ) -> Result<LinearResponse, HallenSessionError> {
        let x = factors.lu.solve(y).map_err(HallenSessionError::Solve)?;
        let pivot_ratio = factors.lu.pivot_ratio();
        if factors.constants.absorb(y, &x, pivot_ratio) {
            return Err(HallenSessionError::Solve(
                SolveError::ExcitationInHomogeneousSpan,
            ));
        }
        Ok(self.response(&x, y, pivot_ratio))
    }

    /// One factorisation for one drive: the tests' short way.
    #[cfg(test)]
    fn solve<'e>(
        &self,
        z: &ZMatrix,
        drive: impl Into<Excitation<'e>>,
    ) -> Result<LinearResponse, HallenSessionError>
    where
        Self: Sized,
    {
        self.answer(&self.factors(z)?, drive.into())
    }
}

/// A linear route's system, factored, with its constants' columns.
pub(crate) struct Factors {
    lu: FactoredSquare,
    constants: ConstantColumns,
}

/// The columns of a system's homogeneous constants, by rows: a row has a few of them, those
/// of the sections it samples.
struct ConstantColumns {
    first: usize,
    width: usize,
    rows: Vec<Vec<(usize, Complex64)>>,
}

/// Under this ratio of the smallest pivot to the largest the solution alone does not decide.
/// What its constants leave of a drive is more than the drive's distance from their columns,
/// and near the null solution by enough to answer what is none. A square loop of 1 mm sides in
/// a 10 Hz wave (ratio 1.2e-10): 6e-7 against 1.3e-10. A star of 12 wires at 0.1 Hz and less,
/// ratios to 2e-7: up to 3.4 times. The ratio falls with the frequency; a 1 m loop of 500
/// pieces is under this one from some 400 Hz down.
const TRUSTED_PIVOTS: f64 = 1e-6;

impl ConstantColumns {
    fn of(m: &[Vec<Complex64>], first: usize) -> Self {
        let entries = |row: &Vec<Complex64>| {
            (first..row.len())
                .filter(|&c| row[c] != Complex64::new(0.0, 0.0))
                .map(|c| (c, row[c]))
                .collect()
        };
        Self {
            first,
            width: m.first().map_or(0, Vec::len),
            rows: m.iter().map(entries).collect(),
        }
    }

    /// Whether the constants take up the whole right side `y`, `x` being the solution for it:
    /// the system has full rank, so the currents are then zero but for rounding, and what is
    /// left of them reads as 10¹⁰ Ω or more (FND-227, [`HomogeneousSpan::absorbs`]).
    ///
    /// The solution has the answer: `y` less its constants' share. What that leaves is never
    /// less than `y`'s distance from the columns' span, which asks for an orthonormal basis of
    /// them, four of six seconds on a taper of 501 pieces (FND-549). It is asked for only
    /// under [`TRUSTED_PIVOTS`]; above, a drive that close to none would be answered.
    fn absorb(&self, y: &[Complex64], x: &[Complex64], pivot_ratio: f64) -> bool {
        let total: f64 = y.iter().map(Complex64::norm_sqr).sum();
        // No drive at all, a wave across every wire: no current, and an answer.
        if total == 0.0 {
            return false;
        }
        let left: f64 = (self.rows.iter().zip(y))
            .map(|(row, y)| {
                let share: Complex64 = row.iter().map(|&(c, v)| v * x[c]).sum();
                (y - share).norm_sqr()
            })
            .sum();
        if (left / total).sqrt() < HOMOGENEOUS_SPAN_REL {
            return true;
        }
        pivot_ratio < TRUSTED_PIVOTS && HomogeneousSpan::new(self.columns()).absorbs(y)
    }

    fn columns(&self) -> Vec<Vec<Complex64>> {
        let mut columns =
            vec![vec![Complex64::new(0.0, 0.0); self.rows.len()]; self.width - self.first];
        for (r, row) in self.rows.iter().enumerate() {
            for &(c, v) in row {
                columns[c - self.first][r] = v;
            }
        }
        columns
    }
}

/// The source term of a gap of `volts` across piece `f`'s midpoint, in its own sense,
/// at the site `at`: exactly zero on any other conductor than the gap's, where the source
/// term `sin k|s − s_f|` has no meaning. A load `Z_p` there is a gap of `Z_p` volts per
/// ampere. The loads of the midpoint rows are the matrix stamp's
/// ([`PathLinear::paths`]), which keeps the same rule on its own.
///
/// Zero at its own midpoint, as at a point. A gap of a set width is [`own_gap`] there, and a
/// load spread along its piece [`own_spread`]. The ground's reaction is spread too, but
/// that term gains it nothing (FND-592).
fn gap_at(midpoints: &[Site], at: &Site, f: usize, volts: Complex64, k: f64) -> Complex64 {
    let src = &midpoints[f];
    if at.conductor != src.conductor {
        return Complex64::new(0.0, 0.0);
    }
    crate::excitation::path_gap_entry(k, (at.s - src.s).abs(), volts, at.sign * src.sign)
}

/// [`gap_at`] at the gap's own midpoint `at`, for a source, a lumped load or a network port:
/// not zero, as at a point, but what gives the gap its width ([`crate::port_gap`], FND-588).
fn own_gap(at: &Site, volts: Complex64, k: f64) -> Complex64 {
    let radius = at.obs.radius;
    let from = radius * crate::port_gap::self_distance_radii(at.length / radius);
    crate::excitation::path_gap_entry(k, from, volts, at.sign * at.sign)
}

/// `sin(x)/x`.
fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        1.0
    } else {
        x.sin() / x
    }
}

/// The loads of `segs` as they act everywhere but on their own piece: what is not `lumped` is
/// spread evenly along its piece (`LD` 2, 3 and 5), and the source term of a voltage spread
/// over a length `l` is the point's times `sinc(k·l/2)` from the piece's ends on (FND-590).
/// What a route and its matrix's columns are built with.
pub(crate) fn acting_loads(
    segs: &[Segment],
    freq_hz: f64,
    loads: &[Complex64],
    lumped: &[Complex64],
) -> Vec<Complex64> {
    let k = 2.0 * std::f64::consts::PI * freq_hz / C0;
    let parts = loads.iter().zip(lumped).zip(segs);
    parts
        .map(|((&all, &point), s)| {
            let spread = all - point;
            if spread == Complex64::new(0.0, 0.0) {
                all
            } else {
                point + spread * sinc(0.5 * k * s.length)
            }
        })
        .collect()
}

/// [`gap_at`] of `volts` spread evenly along the piece at `at`, at its own midpoint: the mean of
/// `sin k|s|` over the piece, `(2/kl)·(1 − cos(kl/2)) = sin(kl/4)·sinc(kl/4)` (FND-590).
fn own_spread(at: &Site, volts: Complex64, k: f64) -> Complex64 {
    let quarter = 0.25 * at.length;
    let volts = volts * sinc(k * quarter);
    crate::excitation::path_gap_entry(k, quarter, volts, at.sign * at.sign)
}

/// [`LinearRoute::spread_loads`], of a route's midpoints.
fn spread_loads(
    midpoints: &[Site],
    k: f64,
    z: &mut ZMatrix,
    loads: &[Complex64],
    lumped: &[Complex64],
) {
    for (p, (at, (&all, &point))) in midpoints.iter().zip(loads.iter().zip(lumped)).enumerate() {
        let spread = all - point;
        if spread != Complex64::new(0.0, 0.0) {
            z.add_to_entry(p, p, own_spread(at, spread, k));
        }
    }
}

/// [`LinearRoute::widen_loads`], of a route's midpoints.
fn widen_loads(midpoints: &[Site], k: f64, z: &mut ZMatrix, lumped: &[Complex64]) {
    for (p, (at, &load)) in midpoints.iter().zip(lumped).enumerate() {
        if load != Complex64::new(0.0, 0.0) {
            z.add_to_entry(p, p, own_gap(at, load, k));
        }
    }
}

/// [`gap_at`] of every source or port `(segment, volts)`, each with its width ([`own_gap`]).
fn gaps_at(midpoints: &[Site], at: &Site, gaps: &[(usize, Complex64)], k: f64) -> Complex64 {
    let mut sum = Complex64::new(0.0, 0.0);
    for &(f, v) in gaps {
        let own = at.conductor == midpoints[f].conductor && at.s == midpoints[f].s;
        sum += if own {
            own_gap(at, v, k)
        } else {
            gap_at(midpoints, at, f, v, k)
        };
    }
    sum
}

/// The derivative of [`gap_at`]'s source term along the site's conductor, over `k`: the same
/// function a quarter wave further from the gap, times the side of it the site is on. What
/// a row of the scalar potential takes.
fn gap_slope_at(midpoints: &[Site], at: &Site, f: usize, volts: Complex64, k: f64) -> Complex64 {
    let away = side_of(at, &midpoints[f]);
    gap_at(midpoints, &quarter_wave_on(at, away, k), f, volts, k) * away
}

/// The source term of the incident `field` at the site `at`: its integral over the whole
/// conductor of `paths` the site is on, and over no other. As a gap's, it is one function
/// of arc length: on the path route it runs on through a bend, continuous with its slope,
/// so no bend row has a share of it (PR 9 spec §15.3); on the graph a conductor is one
/// section, and its nodes' rows take it.
fn wave_at(
    segs: &[Segment],
    paths: &[ConductorPath],
    midpoints: &[Site],
    at: &Site,
    field: &IncidentField,
) -> Complex64 {
    let path = &paths[at.conductor];
    let sum: Complex64 = path
        .segs
        .iter()
        .zip(&path.signs)
        .map(|(&m, &sign)| {
            let (seg, mid) = (&segs[m], &midpoints[m]);
            let walk = seg.direction.map(|d| d * sign);
            field.path_entry(seg.midpoint, walk, seg.length, at.s - mid.s)
        })
        .sum();
    at.sign * sum
}

/// The derivative of [`wave_at`]'s source term along the site's conductor, over `k`, at an
/// end of that conductor: every piece is on one side of it, so it is [`gap_slope_at`]'s
/// rule of all of them at once.
fn wave_slope_at(
    segs: &[Segment],
    paths: &[ConductorPath],
    midpoints: &[Site],
    at: &Site,
    field: &IncidentField,
    k: f64,
) -> Complex64 {
    let away = side_of(at, &midpoints[paths[at.conductor].segs[0]]);
    wave_at(segs, paths, midpoints, &quarter_wave_on(at, away, k), field) * away
}

/// The side of `from` the site `at` is on, along their conductor.
fn side_of(at: &Site, from: &Site) -> f64 {
    if at.s > from.s {
        1.0
    } else {
        -1.0
    }
}

/// `at` moved a quarter wave along its conductor to the side `away`.
fn quarter_wave_on(at: &Site, away: f64, k: f64) -> Site {
    Site {
        s: at.s + away * std::f64::consts::FRAC_PI_2 / k,
        ..*at
    }
}

/// What one solve of the linear route returns: the currents, and what the residual
/// needs of the system they solve.
pub(crate) struct LinearResponse {
    pub(crate) currents: Vec<Complex64>,
    /// `cos(k·s)·C + sin(k·s)·D` of each midpoint's section.
    pub(crate) homogeneous: Vec<Complex64>,
    /// The source term at each midpoint.
    pub(crate) rhs: Vec<Complex64>,
    /// The rows beyond the matrix's, as solved ([`PathLinear::extra_rows`]).
    pub(crate) extra_rows: Vec<ResidualRow>,
    /// How nearly singular the system is ([`FactoredSquare::pivot_ratio`]).
    pub(crate) pivot_ratio: f64,
}

/// The linear route of a deck, driven or receiving: one of two over one set of row
/// functions (FND-504/505, PR 9h).
///
/// Which one is [`crate::hallen_session::linear_graph`]'s answer: a junction, a closed loop,
/// a radius step or a wire on perfect ground sends the whole deck to the graph.
pub(crate) enum LinearRoute<'a> {
    Path(PathLinear<'a>),
    Graph(GraphLinear<'a>),
}

impl<'a> LinearRoute<'a> {
    /// The route for `segs` over `ground` with the series impedances `loads`, or the slug
    /// of what it does not solve. A riser of one segment on perfect ground is asked for
    /// before ([`crate::hallen_session::linear_unimplemented`]).
    pub(crate) fn new(
        segs: &'a [Segment],
        ground: &GroundModel,
        freq_hz: f64,
        loads: &[Complex64],
    ) -> Result<Self, &'static str> {
        match crate::hallen_session::linear_graph(segs, ground) {
            // On the ground its foot would be a free tip: a wire there without a graph has a
            // run of one segment, which the session refuses before.
            None if matches!(ground, GroundModel::PerfectConductor)
                && crate::ground_contact::touches_ground(segs) =>
            {
                Err("one-segment-section")
            }
            None => PathLinear::new(segs, ground, freq_hz, loads).map(Self::Path),
            Some(graph) if has_tapered_section(segs, &graph) => Err(TAPERED_WIRE),
            Some(graph) => Ok(Self::Graph(GraphLinear::new(
                segs, &graph, ground, freq_hz, loads,
            ))),
        }
    }

    /// The route with its own copy of the segments, to outlive the caller's: what a
    /// receive plan keeps for every direction of a sweep.
    pub(crate) fn into_owned(self) -> LinearRoute<'static> {
        match self {
            Self::Path(p) => LinearRoute::Path(p.into_owned()),
            Self::Graph(g) => LinearRoute::Graph(g.into_owned()),
        }
    }

    /// Puts the voltages of `reaction` across the pieces, in the midpoint rows, which are
    /// `z`'s ([`Self::matrix`]), and in the route's own. Before [`Self::factor`], as the loads.
    pub(crate) fn couple(
        &mut self,
        z: &mut ZMatrix,
        reaction: &crate::surface_wave::GroundReaction,
    ) {
        use rayon::prelude::*;
        let one = Complex64::new(1.0, 0.0);
        let (midpoints, k) = match self {
            Self::Path(p) => (&p.midpoints, p.k),
            Self::Graph(g) => g.sites(),
        };
        let n = midpoints.len();
        let rows: Vec<Vec<Complex64>> = midpoints
            .par_iter()
            .map(|at| {
                let mut row = vec![Complex64::new(0.0, 0.0); n];
                reaction.add_to(&mut row, |m| gap_at(midpoints, at, m, one, k));
                row
            })
            .collect();
        for (i, row) in rows.iter().enumerate() {
            for (j, &v) in row.iter().enumerate() {
                z.add_to_entry(i, j, v);
            }
        }
        match self {
            Self::Path(p) => {
                let midpoints = &p.midpoints;
                for (tip, row) in &mut p.tips {
                    reaction.add_to(row, |m| gap_at(midpoints, tip, m, one, k));
                }
            }
            Self::Graph(g) => g.couple(reaction),
        }
    }

    /// The matrix of the route, unloaded: `n × n`, row and column `i` at piece `i`'s
    /// midpoint, tagged [`crate::HallenBasis::Linear`]. A graph's system has more columns,
    /// which it keeps ([`GraphLinear`]).
    pub(crate) fn matrix(&self) -> ZMatrix {
        match self {
            Self::Path(p) => p.matrix(),
            Self::Graph(g) => g.matrix(),
        }
    }

    /// What the loads are stamped on ([`crate::stamps::stamp_hallen_load_columns`]): the
    /// conductors, or a graph's sections, each in its own frame.
    pub(crate) fn paths(&self) -> &[ConductorPath] {
        match self {
            Self::Path(p) => p.paths(),
            Self::Graph(g) => g.paths(),
        }
    }

    /// Gives each load of `lumped` (ohms, by piece; [`crate::loads::lumped_part`]) the width of a
    /// gap in `z`, which has the loads' columns: the one entry they leave at zero, a load's on
    /// the current at itself ([`own_gap`]). Before [`Self::factor`].
    pub(crate) fn widen_loads(&self, z: &mut ZMatrix, lumped: &[Complex64]) {
        let (midpoints, k) = match self {
            Self::Path(p) => (&p.midpoints, p.k),
            Self::Graph(g) => g.sites(),
        };
        widen_loads(midpoints, k, z, lumped);
    }

    /// Gives each load spread along its piece, what `loads` has beyond `lumped` (ohms, by piece),
    /// its own term in `z`, the entry its column leaves at zero ([`own_spread`]). The column is
    /// of [`acting_loads`]. Before [`Self::factor`].
    pub(crate) fn spread_loads(&self, z: &mut ZMatrix, loads: &[Complex64], lumped: &[Complex64]) {
        let (midpoints, k) = match self {
            Self::Path(p) => (&p.midpoints, p.k),
            Self::Graph(g) => g.sites(),
        };
        spread_loads(midpoints, k, z, loads, lumped);
    }

    /// The currents under the gaps `fed` and, along every piece, the voltages `spread`.
    #[cfg(test)]
    pub(crate) fn solve_under(
        &self,
        z: &ZMatrix,
        fed: &[(usize, Complex64)],
        spread: &[Complex64],
    ) -> Vec<Complex64> {
        let (system, midpoints, k): (&dyn LinearSystem, _, _) = match self {
            Self::Path(p) => (p, &p.midpoints, p.k),
            Self::Graph(g) => (g, g.sites().0, g.sites().1),
        };
        let all: Vec<(usize, Complex64)> = spread.iter().copied().enumerate().collect();
        let mut y = system.right_side(Excitation::Gaps(&all));
        for ((y, at), &v) in y.iter_mut().zip(midpoints).zip(spread) {
            *y -= own_gap(at, v, k);
        }
        for (y, f) in y.iter_mut().zip(system.right_side(Excitation::Gaps(fed))) {
            *y += f;
        }
        let lu = FactoredSquare::new(system.system(z).expect("a system")).expect("factors");
        let mut x = lu.solve(&y).expect("solves");
        x.truncate(spread.len());
        x
    }

    /// The route with its system factored over `z`, which is [`Self::matrix`] with the same
    /// loads stamped: stamped before, for no load reaches the factors after.
    pub(crate) fn factor(self, z: &ZMatrix) -> Result<FactoredRoute<'a>, HallenSessionError> {
        let factors = match &self {
            Self::Path(p) => p.factors(z)?,
            Self::Graph(g) => g.factors(z)?,
        };
        Ok(FactoredRoute {
            route: self,
            factors,
        })
    }
}

/// A linear route and the factors of its one system, which answer every drive of it: the
/// deck's own, each network port's unit gap, each direction of a receive sweep. It holds the
/// factors, `16·S²` bytes for `S` unknowns ([`FactoredSquare`]).
pub(crate) struct FactoredRoute<'a> {
    route: LinearRoute<'a>,
    factors: Factors,
}

impl FactoredRoute<'_> {
    /// The response to delta gaps `(segment, volts)` or to a plane wave
    /// ([`LinearSystem::answer`]).
    pub(crate) fn solve<'e>(
        &self,
        drive: impl Into<Excitation<'e>>,
    ) -> Result<LinearResponse, HallenSessionError> {
        match &self.route {
            LinearRoute::Path(p) => p.answer(&self.factors, drive.into()),
            LinearRoute::Graph(g) => g.answer(&self.factors, drive.into()),
        }
    }

    /// The transverse term of the midpoint rows ([`PathLinear::corner`]).
    pub(crate) fn corner(&self) -> &[(usize, usize, Complex64)] {
        match &self.route {
            LinearRoute::Path(p) => p.corner(),
            LinearRoute::Graph(g) => g.corner(),
        }
    }
}

/// The slug of a wire whose radius changes along itself (a `GC` taper), on either route.
pub(crate) const TAPERED_WIRE: &str = "tapered-wire";

#[path = "hallen_linear_graph.rs"]
mod graph;
pub(crate) use graph::GraphLinear;

#[cfg(test)]
#[path = "hallen_linear_array_tests.rs"]
mod array_tests;

#[cfg(test)]
#[path = "hallen_linear_contact_tests.rs"]
mod contact_tests;

#[cfg(test)]
#[path = "hallen_linear_direct_tests.rs"]
mod direct_tests;

#[cfg(test)]
#[path = "hallen_linear_ground_tests.rs"]
mod ground_tests;

#[cfg(test)]
#[path = "hallen_linear_path_tests.rs"]
mod path_tests;

#[cfg(test)]
#[path = "hallen_linear_tip_tests.rs"]
mod tip_tests;

#[cfg(test)]
#[path = "hallen_linear_wave_tests.rs"]
mod wave_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// The route on `segs`, which must be one path.
    fn route<'a>(segs: &'a [Segment], loads: &[Complex64]) -> PathLinear<'a> {
        PathLinear::new(segs, &GroundModel::FreeSpace, FREQ, loads).expect("one conductor path")
    }

    fn columns(segs: &[Segment]) -> Vec<HatColumn> {
        hat_columns(segs, &linear_paths(segs).expect("one conductor path"))
    }

    const FREQ: f64 = 14.0e6;
    const RADIUS: f64 = 1e-3;

    /// One straight conductor along z from `z0`, pieces of the given lengths.
    fn chain(z0: f64, lengths: &[f64]) -> Vec<Segment> {
        let mut segs = Vec::new();
        let mut z = z0;
        for (i, &l) in lengths.iter().enumerate() {
            segs.push(Segment {
                tag: 1,
                tag_index: u32::try_from(i + 1).expect("a short chain"),
                wire: 1,
                abs_index: u32::try_from(i + 1).expect("a short chain"),
                global_index: i,
                start: [0.0, 0.0, z],
                end: [0.0, 0.0, z + l],
                midpoint: [0.0, 0.0, z + l / 2.0],
                direction: [0.0, 0.0, 1.0],
                length: l,
                radius: RADIUS,
                part: crate::geometry::SegmentPart::Whole,
                cut_from: 0.0,
                tapered: false,
            });
            z += l;
        }
        segs
    }

    /// A non-uniform chain with a T27 end at each side (PR 5 §6): a uniform chain
    /// cannot see `v(a, b)` written as `v(b, a)`, both being 1/2.
    fn t27_chain() -> Vec<Segment> {
        let d = 0.97;
        let mut l = vec![d / 81.0, d / 81.0, d / 81.0, d * 26.0 / 27.0];
        l.extend([d; 5]);
        l.extend([d * 26.0 / 27.0, d / 81.0, d / 81.0, d / 81.0]);
        chain(-3.0, &l)
    }

    /// `φ_j(z)` from the columns: the weight of column `j` at axial position `z`.
    fn phi(segs: &[Segment], col: &HatColumn, z: f64) -> f64 {
        for &(p, w) in col {
            let s = &segs[p];
            let (a, m, b) = (s.start[2], s.midpoint[2], s.end[2]);
            if z >= a && z <= b {
                return if z <= m {
                    w[0] + (w[1] - w[0]) * (z - a) / (m - a)
                } else {
                    w[1] + (w[2] - w[1]) * (z - m) / (b - m)
                };
            }
        }
        0.0
    }

    fn samples(segs: &[Segment]) -> Vec<f64> {
        let lo = segs[0].midpoint[2];
        let hi = segs[segs.len() - 1].midpoint[2];
        let mut zs: Vec<f64> = (0..=400)
            .map(|i| lo + (hi - lo) * f64::from(i) / 400.0)
            .collect();
        zs.extend(segs.iter().map(|s| s.start[2]));
        zs.extend(segs.iter().map(|s| s.midpoint[2]));
        zs.retain(|z| *z >= lo && *z <= hi);
        zs
    }

    #[test]
    fn hats_are_a_partition_of_unity_between_the_end_midpoints_and_zero_at_the_tips() {
        let segs = t27_chain();
        let cols = columns(&segs);
        for z in samples(&segs) {
            let sum: f64 = cols.iter().map(|c| phi(&segs, c, z)).sum();
            assert!((sum - 1.0).abs() < 1e-12, "Σφ({z}) = {sum}");
        }
        for tip in [segs[0].start[2], segs[segs.len() - 1].end[2]] {
            let sum: f64 = cols.iter().map(|c| phi(&segs, c, tip)).sum();
            assert!(sum.abs() < 1e-15, "Σφ at the tip {tip} = {sum}");
        }
    }

    #[test]
    fn hat_j_is_one_at_its_own_midpoint_and_zero_at_every_other() {
        let segs = t27_chain();
        let cols = columns(&segs);
        for (j, c) in cols.iter().enumerate() {
            for (i, s) in segs.iter().enumerate() {
                let want = if i == j { 1.0 } else { 0.0 };
                let got = phi(&segs, c, s.midpoint[2]);
                assert!((got - want).abs() < 1e-12, "φ_{j}(m_{i}) = {got}");
            }
        }
    }

    #[test]
    fn hats_reproduce_a_linear_function_between_the_end_midpoints() {
        let segs = t27_chain();
        let cols = columns(&segs);
        for z in samples(&segs) {
            let sum: f64 = cols
                .iter()
                .zip(&segs)
                .map(|(c, s)| s.midpoint[2] * phi(&segs, c, z))
                .sum();
            assert!((sum - z).abs() < 1e-12, "Σ m_j φ_j({z}) = {sum}");
        }
    }

    #[test]
    fn each_hat_is_continuous_across_every_piece_boundary() {
        let segs = t27_chain();
        for (j, c) in columns(&segs).iter().enumerate() {
            let weight = |p: usize, side: usize| {
                c.iter()
                    .find(|(q, _)| *q == p)
                    .map_or(0.0, |(_, w)| w[side])
            };
            for p in 0..segs.len() - 1 {
                assert_eq!(
                    weight(p, 2),
                    weight(p + 1, 0),
                    "column {j}: piece {p}'s end against piece {}'s start",
                    p + 1
                );
            }
        }
    }

    #[test]
    fn the_end_hats_are_pinned_to_zero_at_their_tips() {
        let segs = t27_chain();
        let cols = columns(&segs);
        let n = segs.len();
        let at = |c: &HatColumn, p: usize, side: usize| {
            c.iter().find(|(q, _)| *q == p).map(|(_, w)| w[side])
        };
        assert_eq!(at(&cols[0], 0, 0), Some(0.0));
        assert_eq!(at(&cols[n - 1], n - 1, 2), Some(0.0));
    }

    /// Every kind of row is [`row_at`] and [`PathLinear::sample`] at a site. Called at a
    /// midpoint they must return that midpoint's matrix row and vectors bit for bit, or
    /// the kinds of row are not one equation sampled twice.
    #[test]
    fn a_row_at_a_midpoint_is_the_assembled_row_and_vectors_bit_for_bit() {
        let segs = t27_chain();
        let p = route(&segs, &[]);
        let z = p.matrix();
        let sources = vec![
            (6, Complex64::new(1.0, 0.0)),
            (2, Complex64::new(0.3, -0.2)),
        ];
        let v = p.midpoint_vectors(&sources);
        for (i, s) in segs.iter().enumerate() {
            // A tip's site, moved to the midpoint.
            let at = Site {
                obs: Observer {
                    point: s.midpoint,
                    ..p.tips[0].0.obs
                },
                s: p.paths[0].s_mid[i],
                length: s.length,
                ..p.tips[0].0
            };
            let row = row_at(&at.obs, &p.sources, &p.cols, p.k);
            for (j, x) in row.iter().enumerate() {
                assert_eq!(x.to_bits_pair(), z.get(i, j).to_bits_pair(), "({i}, {j})");
            }
            let (c, sn, r) = p.sample(&at, &sources);
            assert_eq!(c.to_bits(), v.cos_vec[i].to_bits(), "cos {i}");
            assert_eq!(sn.to_bits(), v.sin_vec[i].to_bits(), "sin {i}");
            assert_eq!(r.to_bits_pair(), v.rhs[i].to_bits_pair(), "rhs {i}");
        }
    }

    /// I6 (PR 7 spec §8.1): the load entry a tip row takes, sampled at a midpoint, is
    /// that midpoint's entry of the stamped column, `==`; and a tip row differs from
    /// its unloaded self by that entry at the tip and nowhere else.
    #[test]
    fn a_load_entry_at_a_midpoint_is_the_stamped_columns_and_the_tips_take_it() {
        let segs = t27_chain();
        let zero = Complex64::new(0.0, 0.0);
        let mut loads = vec![zero; segs.len()];
        loads[1] = Complex64::new(50.0, 0.0);
        loads[7] = Complex64::new(2.0, 176.0);
        let bare = route(&segs, &[]);
        let loaded = route(&segs, &loads);
        let entry = |at: &Site, p: usize| gap_at(&bare.midpoints, at, p, loads[p], bare.k);
        let columns =
            crate::excitation::hallen_load_columns(&segs, FREQ, &loads, Some(bare.paths()));
        assert_eq!(columns.iter().map(|(p, _)| *p).collect::<Vec<_>>(), [1, 7]);
        for (p, column) in &columns {
            for (m, at) in bare.midpoints.iter().enumerate() {
                assert_eq!(entry(at, *p), column[m], "row {m}, load {p}");
            }
        }
        for t in 0..2 {
            let at = &bare.tips[t].0;
            for (j, load) in loads.iter().enumerate() {
                let want = if *load == zero {
                    bare.tips[t].1[j]
                } else {
                    assert!(entry(at, j).norm() > 0.0);
                    bare.tips[t].1[j] + entry(at, j)
                };
                assert_eq!(loaded.tips[t].1[j], want, "tip {t}, column {j}");
            }
        }
    }

    /// FND-557: a small deck is spread over the pool unless a sweep's points fill it, and either
    /// way its system has the same bits: a bent path, and a T on a foot, whose image it sees.
    #[test]
    fn a_small_deck_spreads_unless_the_pool_is_full_and_to_the_same_bits() {
        let t =
            "CE\nGW 1 5 0 0 0 0 0 3 .001\nGW 2 3 0 0 3 2 0 3.5 .002\nGW 3 3 0 0 3 -1 1 3 .001\n\
                 GE 1\nGN 1\nEN\n";
        let t = crate::build_geometry(&nec_parser::parse(t).expect("parses").deck).expect("t");
        let bend = t27_chain();
        for (segs, ground, graph) in [
            (&bend, GroundModel::FreeSpace, false),
            (&t, GroundModel::PerfectConductor, true),
        ] {
            let bits = || {
                let route = LinearRoute::new(segs, &ground, FREQ, &[]).expect("a route");
                let z = route.matrix();
                assert_eq!(z.basis(), crate::HallenBasis::Linear);
                let m = match &route {
                    LinearRoute::Path(p) => p.system(&z),
                    LinearRoute::Graph(g) => g.system(&z),
                };
                assert_eq!(matches!(route, LinearRoute::Graph(_)), graph);
                let m = m.expect("a system");
                let m: Vec<_> = m.iter().flatten().map(Bits::to_bits_pair).collect();
                (spreads(segs.len()), m)
            };
            let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build();
            let (alone, full) = pool.expect("a pool").install(|| {
                let full = on_a_full_pool(true, || {
                    assert!(spreads(128));
                    on_a_full_pool(false, || assert!(spreads(1)));
                    bits()
                });
                (bits(), full)
            });
            assert_eq!((alone.0, full.0), (true, false));
            assert!(alone.1.len() > segs.len() * segs.len());
            assert!(alone.1 == full.1, "graph: {graph}");
        }
    }

    /// The tip observer sits at the physical end, on the end piece's axis.
    #[test]
    fn the_tip_rows_sample_at_the_physical_ends() {
        let segs = t27_chain();
        let p = route(&segs, &[]);
        let tips = p.extra_rows(&[(6, Complex64::new(1.0, 0.0))]);
        assert_eq!(tips.len(), 2);
        let n = segs.len();
        for (t, (point, piece)) in [(segs[0].start, 0), (segs[n - 1].end, n - 1)]
            .iter()
            .enumerate()
        {
            let obs = Observer {
                point: *point,
                dir: segs[*piece].direction,
                radius: segs[*piece].radius,
            };
            let want = row_at(&obs, &p.sources, &p.cols, p.k);
            assert_eq!(tips[t].row, want, "tip {t}");
        }
        // A centred feed on a symmetric chain: the two tips see the same source
        // term and cos, and opposite sin.
        assert!((tips[0].rhs - tips[1].rhs).norm() < 1e-15);
        let [(_, c0, s0), (_, c1, s1)] = [tips[0].terms[0], tips[1].terms[0]];
        assert!((c0 - c1).abs() < 1e-15);
        assert!((s0 + s1).abs() < 1e-15);
    }

    /// A10 (v2.1 §5.3; PR 6 spec §4.8): the far field reads the currents as pulses
    /// (`farfield.rs`: `Σ Iₙ·Lₙ·e^{jk r̂·mₙ}`). On F1.U.n11's linear currents, the
    /// broadside directivity that integration gives against the one from the
    /// currents integrated along the hats themselves; above 0.01 dB is a finding.
    /// The pattern is normalised by its own integral, so an error common to every
    /// angle cancels: this sees the pattern's shape only.
    #[test]
    fn the_pulse_read_far_field_of_linear_currents_is_within_0p01_db() {
        let deck = nec_parser::parse(
            "GW 1 11 0 0 -5.3534368 0 0 5.3534368 0.001\nGE 0\nEX 0 1 6 0 1 0\n\
             FR 0 1 0 0 14 0\nEN\n",
        )
        .expect("parses")
        .deck;
        let segs = crate::build_geometry(&deck).expect("geometry");
        crate::f15_like::assert_not_family_like(&deck, &segs, &crate::GroundModel::FreeSpace, FREQ);
        let zero = vec![Complex64::new(0.0, 0.0); segs.len()];
        let mut z = crate::assemble_z_matrix(&segs, FREQ);
        let r = crate::solve_hallen_routed(
            &deck,
            &segs,
            &mut z,
            FREQ,
            &zero,
            crate::HallenBasis::Linear,
        )
        .expect("solves");
        let i = &r.currents;
        let k = 2.0 * std::f64::consts::PI * FREQ / crate::constants::C0;
        let cols = columns(&segs);
        let current_at = |zz: f64| -> Complex64 {
            cols.iter()
                .zip(i)
                .map(|(c, ij)| ij * phi(&segs, c, zz))
                .sum()
        };
        // |F(θ)|² for a z-directed wire, both ways.
        let pulse = |th: f64| -> f64 {
            let f: Complex64 = segs
                .iter()
                .zip(i)
                .map(|(s, ij)| {
                    ij * s.length * Complex64::from_polar(1.0, k * s.midpoint[2] * th.cos())
                })
                .sum();
            (f * th.sin()).norm_sqr()
        };
        let hats = |th: f64| -> f64 {
            let mut f = Complex64::new(0.0, 0.0);
            for s in &segs {
                let q = 400;
                let h = s.length / f64::from(q);
                for m in 0..q {
                    let zz = s.start[2] + (f64::from(m) + 0.5) * h;
                    f += current_at(zz) * h * Complex64::from_polar(1.0, k * zz * th.cos());
                }
            }
            (f * th.sin()).norm_sqr()
        };
        let directivity_db = |p: &dyn Fn(f64) -> f64| {
            let n = 720;
            let dth = std::f64::consts::PI / f64::from(n);
            let total: f64 = (0..n)
                .map(|m| {
                    let th = (f64::from(m) + 0.5) * dth;
                    p(th) * th.sin() * dth
                })
                .sum();
            10.0 * (2.0 * p(std::f64::consts::FRAC_PI_2) / total).log10()
        };
        let (dp, dh) = (directivity_db(&pulse), directivity_db(&hats));
        println!(
            "F1.U.n11 linear currents, broadside: pulse-read {dp:.4} dBi, hat-read {dh:.4} dBi"
        );
        assert!(
            (dp - dh).abs() < 0.01,
            "{dp} against {dh}: a finding (v2.1 §5.3)"
        );
        assert!(
            (dp - 2.16).abs() < 0.05,
            "a half-wave dipole's directivity: {dp}"
        );
    }

    /// The linear solve refuses an excitation its two homogeneous columns absorb
    /// whole (the span check, FND-227), tip rows included, and solves one they
    /// do not.
    #[test]
    fn the_linear_solve_refuses_an_excitation_in_the_homogeneous_span() {
        let segs = chain(-3.0, &[0.6; 10]);
        let p = route(&segs, &[]);
        let factors = p.factors(&p.matrix()).expect("factors");
        // Every term, midpoints and tips, set to a combination of the two.
        let hom = |c: f64, s: f64| Complex64::new(c + 2.0 * s, 0.0);
        let v = p.midpoint_vectors(&[]);
        let tips = p.extra_rows(&[]);
        let absorbed: Vec<Complex64> = v
            .cos_vec
            .iter()
            .zip(&v.sin_vec)
            .map(|(&c, &s)| hom(c, s))
            .chain(tips.iter().map(|t| hom(t.terms[0].1, t.terms[0].2)))
            .collect();
        // A gap at the centre is not in the span: it solves.
        let gap = [(segs.len() / 2, Complex64::new(1.0, 0.0))];
        assert!(p.answer(&factors, Excitation::from(&gap)).is_ok());
        // Each drive is asked by itself: the first one's answer clears no other.
        let err = p.answer_to(&factors, &absorbed);
        assert!(
            matches!(
                err,
                Err(HallenSessionError::Solve(
                    SolveError::ExcitationInHomogeneousSpan
                ))
            ),
            "{:?}",
            err.map(|s| s.currents)
        );
    }

    /// The constants of the solution decide where its pivots are sound, and only there: the
    /// projection on their columns, slow on a wire of many sections, is asked for only where
    /// they are not (FND-549). No drive at all is an answer, not a refusal.
    #[test]
    fn the_span_check_reads_the_solution_and_doubts_it_only_on_poor_pivots() {
        let c = |re: f64| Complex64::new(re, 0.0);
        // One current, two constants, three rows.
        let m = vec![
            vec![c(1.0), c(1.0), c(0.0)],
            vec![c(0.0), c(1.0), c(1.0)],
            vec![c(0.5), c(0.0), c(2.0)],
        ];
        let constants = ConstantColumns::of(&m, 1);
        let y = [c(3.0), c(5.0), c(4.0)];
        let (right, wrong) = ([c(0.0), c(3.0), c(2.0)], [c(0.1), c(2.9), c(2.0)]);
        assert!(constants.absorb(&y, &right, 1.0));
        assert!(
            !constants.absorb(&y, &wrong, 1.0),
            "the solution is believed"
        );
        assert!(
            constants.absorb(&y, &wrong, 1e-10),
            "and not on such pivots"
        );
        let drive = [c(3.0), c(5.0), c(4.1)];
        assert!(!constants.absorb(&drive, &right, 1e-10));
        assert!(!constants.absorb(&[c(0.0); 3], &[c(0.0); 3], 1e-10));
    }

    trait Bits {
        fn to_bits_pair(&self) -> (u64, u64);
    }
    impl Bits for Complex64 {
        fn to_bits_pair(&self) -> (u64, u64) {
            (self.re.to_bits(), self.im.to_bits())
        }
    }
}
