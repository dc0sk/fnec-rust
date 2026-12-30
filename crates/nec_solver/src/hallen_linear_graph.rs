// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The linear Hallén basis on a graph of straight sections (FND-504/505): junctions, closed
//! loops and radius steps, in free space (PR 9h), over ground, on perfect ground and under a
//! plane wave (PR 9i).
//!
//! [`crate::section_graph`] gives the sections and the nodes their ends meet at. Each
//! section has its own `(C, D)`, its own transverse term, and its own source term: along a
//! graph there is no arc length from a source beyond the section it is on. The path
//! route's source term runs on through a bend instead; the two differ by a homogeneous
//! solution per section and give the same currents.
//!
//! # Nodes
//!
//! - **A tip**, one end: Hallén's equation there, the current pinned to zero.
//! - **A spanned node**, two ends of one radius: the path route's hat over it and its two
//!   conditions. A closed loop with corners has no other kind.
//! - **A closed node**, three ends or more, or two of different radius: each end has a
//!   current of its own there, the unknown `J`, carried by a half hat. Hallén's equation is
//!   written at the node along every end, with that end's radius; then the currents into
//!   the node add up to zero, and the scalar potential is the same at every end.
//!
//! - **A foot**, on perfect ground: the image makes the scalar potential zero there, one
//!   row for each end, and the currents into the node add up with their images' whatever
//!   they are. The current of a single end is level between the last midpoint and the
//!   ground, as the image's piece carries the same; of several, each has its own `J` and
//!   its own Hallén's equation.
//!
//! So a node of `d` ends has `d` rows, or `2d` with `d` more unknowns: the system is
//! square, and it is solved by elimination ([`crate::factored::FactoredSquare`]).
//!
//! # A plane wave
//!
//! The source term is the incident field's, integrated along the one section the site is
//! on. A row of the scalar potential takes its slope, which is the same integral a quarter
//! wave further on, as a gap's is ([`super::wave_slope_at`]).
//!
//! # Ground
//!
//! The images are sources of every row, as on the path route: they have no nodes, no
//! currents of their own and no rows. An end current's half hat has an image like a piece's
//! hat. So it is for a structure standing on perfect ground, whose foot is a node (FND-551);
//! the pulse basis solves it as itself and its mirror in free space.
//!
//! # The unknowns
//!
//! The `n` midpoint currents, the `e` end currents `J`, then every section's `C` and every
//! section's `D`. The matrix every frontend holds is the `n × n` part, tagged linear, as
//! the path route's; the rest is kept here. `J` leaves the solver nowhere: a residual row
//! counts it into its homogeneous value ([`LinearSystem::response`]).

use super::{
    ends_of, gap_at, gap_slope_at, gaps_at, row_at, section_corner, site_at, wave_at,
    wave_slope_at, CornerSource, Excitation, HatColumn, LinearResponse, LinearSystem, Site,
};
use crate::constants::C0;
use crate::geometry::{ConductorPath, GroundModel, Segment};
use crate::hallen_session::ResidualRow;
use crate::hat_elem::Observer;
use crate::linear::SolveError;
use crate::matrix::ZMatrix;
use crate::planewave::IncidentField;
use crate::section_graph::{Section, SectionGraph};
use num_complex::Complex64;
use std::borrow::Cow;

const ZERO: Complex64 = Complex64::new(0.0, 0.0);

/// What the linear basis does at a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NodeKind {
    Tip,
    Spanned,
    Closed,
    /// On perfect ground, whatever the number of its ends.
    Foot,
}

/// The kind of each node of `graph` over `ground`.
fn node_kinds(segs: &[Segment], graph: &SectionGraph, ground: &GroundModel) -> Vec<NodeKind> {
    let contact = matches!(ground, GroundModel::PerfectConductor);
    let height = |node: usize| {
        let e = graph.nodes[node].ends[0];
        let (p, sign) = graph.end_piece(e);
        let at = if e.1 == (sign > 0.0) {
            segs[p].end
        } else {
            segs[p].start
        };
        at[2]
    };
    let kind = |node: usize| match graph.nodes[node].ends.len() {
        _ if contact && height(node) <= crate::ground_contact::GROUND_CONTACT_EPS_M => {
            NodeKind::Foot
        }
        1 => NodeKind::Tip,
        2 if !graph.radii_differ(node, segs) => NodeKind::Spanned,
        _ => NodeKind::Closed,
    };
    (0..graph.nodes.len()).map(kind).collect()
}

/// A share of a source in a row's right-hand side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Take {
    /// The source term at the site.
    Value,
    /// Its derivative along the section, over `k`.
    Slope,
}

/// A row beyond the midpoints':
/// `row · (I, J) − Σ (cos·C_x + sin·D_x) = Σ factor · take(site)`.
#[derive(Clone, Debug, Default)]
struct GraphRow {
    row: Vec<Complex64>,
    terms: Vec<(usize, f64, f64)>,
    sources: Vec<(Site, Take, f64)>,
}

impl GraphRow {
    /// `self + factor · other`.
    fn plus(mut self, factor: f64, other: &Self) -> Self {
        self.row.resize(other.row.len(), ZERO);
        for (a, b) in self.row.iter_mut().zip(&other.row) {
            *a += b * factor;
        }
        self.terms.extend(
            other
                .terms
                .iter()
                .map(|t| (t.0, t.1 * factor, t.2 * factor)),
        );
        self.sources
            .extend(other.sources.iter().map(|s| (s.0, s.1, s.2 * factor)));
        self
    }
}

/// The current at a section's end, along the section, as a sum over the columns.
type EndCurrent = Vec<(usize, f64)>;

/// +1 where a section's own sense runs into the node.
fn inflow(at_end: bool) -> f64 {
    if at_end {
        1.0
    } else {
        -1.0
    }
}

/// The current at the start and the end of each section, and the number of columns: the
/// `n` pieces' and one `J` for each end at a closed node, in the order of the nodes and of
/// the ends at each; so has a foot of several ends.
fn end_currents(
    segs: &[Segment],
    graph: &SectionGraph,
    kinds: &[NodeKind],
) -> (Vec<[EndCurrent; 2]>, usize) {
    let mut count = segs.len();
    let mut ends: Vec<[EndCurrent; 2]> = vec![Default::default(); graph.sections.len()];
    for (node, kind) in graph.nodes.iter().zip(kinds) {
        match kind {
            NodeKind::Tip => {}
            // Level from the last midpoint to the ground: the image's piece has the same.
            NodeKind::Foot if node.ends.len() == 1 => {
                let (x, at_end) = node.ends[0];
                ends[x][usize::from(at_end)] = vec![graph.end_piece((x, at_end))];
            }
            NodeKind::Spanned => {
                // The current through the node, from the first end to the second: the path
                // route's `v(a, b)` of the two pieces at it.
                let [a, b] = [node.ends[0], node.ends[1]];
                let [(p, sp), (q, sq)] = [a, b].map(|e| graph.end_piece(e));
                let (hp, hq) = (segs[p].length, segs[q].length);
                let through = [
                    (p, inflow(a.1) * sp * hq / (hp + hq)),
                    (q, -inflow(b.1) * sq * hp / (hp + hq)),
                ];
                for ((x, at_end), along) in [(a, inflow(a.1)), (b, -inflow(b.1))] {
                    ends[x][usize::from(at_end)] =
                        through.iter().map(|&(c, v)| (c, v * along)).collect();
                }
            }
            NodeKind::Closed | NodeKind::Foot => {
                for &(x, at_end) in &node.ends {
                    ends[x][usize::from(at_end)] = vec![(count, 1.0)];
                    count += 1;
                }
            }
        }
    }
    (ends, count)
}

/// The columns of the current unknowns: linear between a section's midpoints as the path
/// route's hats, and to `ends` at its two ends.
fn graph_columns(
    segs: &[Segment],
    sections: &[Section],
    ends: &[[EndCurrent; 2]],
    count: usize,
) -> Vec<HatColumn> {
    let mut cols = vec![HatColumn::new(); count];
    for (sec, [start, end]) in sections.iter().zip(ends) {
        // The current along the section between its pieces `i` and `i + 1`.
        let between = |i: usize| -> EndCurrent {
            let (p, q) = (sec.segs[i], sec.segs[i + 1]);
            let (hp, hq) = (segs[p].length, segs[q].length);
            vec![
                (p, sec.signs[i] * hq / (hp + hq)),
                (q, sec.signs[i + 1] * hp / (hp + hq)),
            ]
        };
        let last = sec.segs.len() - 1;
        for (i, (&m, &sign)) in sec.segs.iter().zip(&sec.signs).enumerate() {
            let before = if i == 0 {
                start.clone()
            } else {
                between(i - 1)
            };
            let after = if i == last { end.clone() } else { between(i) };
            let values = if sign > 0.0 {
                [before, vec![(m, sign)], after]
            } else {
                [after, vec![(m, sign)], before]
            };
            for (at, value) in values.into_iter().enumerate() {
                for (c, v) in value {
                    let col = &mut cols[c];
                    let known = col.iter().position(|e| e.0 == m);
                    let e = known.unwrap_or_else(|| {
                        col.push((m, [0.0; 3]));
                        col.len() - 1
                    });
                    // In the piece's own sense.
                    col[e].1[at] += v * sign;
                }
            }
        }
    }
    cols
}

/// Whether a section's transverse term is referenced at its end node: only where its start
/// is a tip and its end is not. So no tip is a reference where the section has another
/// node, as on the path route.
fn reference_at_end(kinds: &[NodeKind], sec: &Section) -> bool {
    kinds[sec.start_node] == NodeKind::Tip && kinds[sec.end_node] != NodeKind::Tip
}

/// The graph route at one frequency.
pub(crate) struct GraphLinear<'a> {
    /// Borrowed for one solve, owned by a receive plan ([`super::LinearRoute::into_owned`]).
    segs: Cow<'a, [Segment]>,
    /// The pieces and, over a ground, their images: what every row sums over.
    sources: Vec<CornerSource>,
    k: f64,
    /// Each section as a path of its own, arc length from its start node.
    paths: Vec<ConductorPath>,
    section_of: Vec<usize>,
    /// The pieces' columns, then the end currents'.
    cols: Vec<HatColumn>,
    midpoints: Vec<Site>,
    /// The transverse term of the midpoint rows over the pieces' columns.
    corner: Vec<(usize, usize, Complex64)>,
    /// The midpoint rows over the end currents' columns, transverse term included.
    over_ends: Vec<Vec<Complex64>>,
    /// The rows of the nodes, loads included.
    rows: Vec<GraphRow>,
}

impl<'a> GraphLinear<'a> {
    /// The route on `graph`, the section graph of `segs`, over `ground`, which
    /// they may touch where it is perfect, with the per-segment series impedances `loads`.
    ///
    /// A load is a gap of `−Z_p·I_p` at piece `p`'s midpoint, as on the path route. The
    /// midpoint rows take it from the matrix stamp, given the sections as its paths; every
    /// row of a node takes it here, the potential rows its slope.
    pub(crate) fn new(
        segs: &'a [Segment],
        graph: &SectionGraph,
        ground: &GroundModel,
        freq_hz: f64,
        loads: &[Complex64],
    ) -> Self {
        let kinds = node_kinds(segs, graph, ground);
        Self::with_kinds(segs, graph, &kinds, ground, freq_hz, loads)
    }

    /// [`Self::new`] with the kind of each node given: a test closes a node that needs no
    /// closing.
    fn with_kinds(
        segs: &'a [Segment],
        graph: &SectionGraph,
        kinds: &[NodeKind],
        ground: &GroundModel,
        freq_hz: f64,
        loads: &[Complex64],
    ) -> Self {
        let n = segs.len();
        let paths: Vec<ConductorPath> = graph
            .sections
            .iter()
            .map(|s| ConductorPath {
                segs: s.segs.clone(),
                signs: s.signs.clone(),
                s_mid: s.s_mid.clone(),
                free_ends: (s.segs[0], s.segs[s.segs.len() - 1]),
            })
            .collect();
        let mut section_of = vec![0; n];
        for (x, path) in paths.iter().enumerate() {
            for &m in &path.segs {
                section_of[m] = x;
            }
        }
        // Every piece is in a section; the first site only fills the list.
        let mut midpoints = vec![site_at(segs, &paths[0], 0, &section_of, 0, 0.0); n];
        for (x, path) in paths.iter().enumerate() {
            for (i, &m) in path.segs.iter().enumerate() {
                midpoints[m] = Site {
                    obs: Observer::midpoint_of(&segs[m]),
                    sign: path.signs[i],
                    ..site_at(segs, path, x, &section_of, i, 0.0)
                };
            }
        }
        let (ends, count) = end_currents(segs, graph, kinds);
        let mut cols = graph_columns(segs, &graph.sections, &ends, count);
        let tips = graph.nodes.iter().zip(kinds);
        let tips = tips
            .filter(|(_, kind)| **kind == NodeKind::Tip)
            .map(|(node, _)| {
                let (p, sign) = graph.end_piece(node.ends[0]);
                (p, node.ends[0].1 == (sign > 0.0))
            });
        let drawn = crate::tip_current::draw(segs, tips, &mut cols);
        let mut route = Self {
            segs: Cow::Borrowed(segs),
            sources: crate::hallen_session::sources_with_tips(segs, &drawn, ground, freq_hz),
            k: 2.0 * std::f64::consts::PI * freq_hz / C0,
            cols,
            paths,
            section_of,
            midpoints,
            corner: Vec::new(),
            over_ends: Vec::new(),
            rows: Vec::new(),
        };
        route.over_ends = route.midpoint_rows(n..count);
        let far = route.add_transverse(graph, kinds);
        route.rows = route.node_rows(graph, kinds, &ends, &far);
        for row in &mut route.rows {
            for (p, &z_load) in loads.iter().enumerate() {
                if z_load != ZERO {
                    let share: Complex64 = row
                        .sources
                        .iter()
                        .map(|(at, take, f)| {
                            source(&route.midpoints, at, *take, p, z_load, route.k) * *f
                        })
                        .sum();
                    row.row[p] += share;
                }
            }
        }
        route
    }

    /// The midpoints' sites, and the wave number.
    pub(super) fn sites(&self) -> (&Vec<Site>, f64) {
        (&self.midpoints, self.k)
    }

    /// The node rows' share of [`super::LinearRoute::couple`].
    pub(super) fn couple(&mut self, reaction: &crate::surface_wave::GroundReaction) {
        let (midpoints, k) = (&self.midpoints, self.k);
        let one = Complex64::new(1.0, 0.0);
        for r in &mut self.rows {
            for (at, take, f) in &r.sources {
                let gap = |m| source(midpoints, at, *take, m, one, k) * *f;
                reaction.add_to(&mut r.row, gap);
            }
        }
    }

    /// [`super::LinearRoute::into_owned`].
    pub(super) fn into_owned(self) -> GraphLinear<'static> {
        GraphLinear {
            segs: Cow::Owned(self.segs.into_owned()),
            sources: self.sources,
            k: self.k,
            paths: self.paths,
            section_of: self.section_of,
            cols: self.cols,
            midpoints: self.midpoints,
            corner: self.corner,
            over_ends: self.over_ends,
            rows: self.rows,
        }
    }

    /// The number of current unknowns.
    fn currents(&self) -> usize {
        self.cols.len()
    }

    /// The site at a section's start or end, seen along the section.
    fn end_site(&self, (x, at_end): (usize, bool)) -> Site {
        let path = &self.paths[x];
        let (i, side) = if at_end {
            (path.segs.len() - 1, 1.0)
        } else {
            (0, -1.0)
        };
        site_at(&self.segs, path, x, &self.section_of, i, side)
    }

    /// The midpoint rows over the columns `of`.
    fn midpoint_rows(&self, of: std::ops::Range<usize>) -> Vec<Vec<Complex64>> {
        use rayon::prelude::*;
        let cols = &self.cols[of];
        let row = |at: &Site| row_at(&at.obs, &self.sources, cols, self.k);
        if super::spreads(self.segs.len()) {
            self.midpoints.par_iter().map(row).collect()
        } else {
            self.midpoints.iter().map(row).collect()
        }
    }

    /// Adds every section's transverse term to its midpoint rows. Returned: per section,
    /// what its other end takes of it with the cosine and with the sine, and whether that
    /// is the section's end node; the reference takes nothing.
    fn add_transverse(&mut self, graph: &SectionGraph, kinds: &[NodeKind]) -> Vec<FarTerm> {
        let n = self.segs.len();
        let mut far = Vec::new();
        let term = |x: usize| {
            let (path, at_end) = (&self.paths[x], reference_at_end(kinds, &graph.sections[x]));
            let pieces = 0..path.segs.len();
            let ends = ends_of(
                &self.segs,
                path,
                x,
                &self.section_of,
                pieces.clone(),
                at_end,
            );
            let targets = ends.targets(path, &pieces, &self.midpoints);
            section_corner(
                &self.sources,
                &self.cols,
                &ends.frame,
                &path.segs,
                self.k,
                &targets,
            )
        };
        let terms = super::each_section(self.paths.len(), n, term);
        for (x, term) in terms.into_iter().enumerate() {
            let (path, at_end) = (&self.paths[x], reference_at_end(kinds, &graph.sections[x]));
            far.push(term.map(|(mut rows, sin)| {
                let cos = rows.pop().expect("the section's other end");
                for (&m, row) in path.segs.iter().zip(&rows) {
                    let sign = self.midpoints[m].sign;
                    let (pieces, ends) = row.split_at(n);
                    self.corner.extend(
                        (0..n)
                            .filter(|&j| pieces[j] != ZERO)
                            .map(|j| (m, j, pieces[j] * sign)),
                    );
                    for (e, c) in self.over_ends[m].iter_mut().zip(ends) {
                        *e += c * sign;
                    }
                }
                (!at_end, cos, sin)
            }));
        }
        far
    }

    /// The rows of every node, without loads.
    fn node_rows(
        &self,
        graph: &SectionGraph,
        kinds: &[NodeKind],
        ends: &[[EndCurrent; 2]],
        far: &[FarTerm],
    ) -> Vec<GraphRow> {
        // Section `e.0`'s transverse term at its end `e`: with the cosine, with the sine.
        let term = |e: (usize, bool)| {
            far[e.0]
                .as_ref()
                .filter(|(at_end, ..)| *at_end == e.1)
                .map(|(_, cos, sin)| (cos, sin))
        };
        // Hallén's equation at a section end, for a wire of `radius` there.
        let hallen = |e: (usize, bool), radius: f64| -> GraphRow {
            let at = self.end_site(e);
            let mut row = row_at(
                &Observer { radius, ..at.obs },
                &self.sources,
                &self.cols,
                self.k,
            );
            if let Some((cos, _)) = term(e) {
                row.iter_mut().zip(cos).for_each(|(a, c)| *a += c);
            }
            let (sin, cos) = (self.k * at.s).sin_cos();
            GraphRow {
                row,
                terms: vec![(e.0, cos, sin)],
                sources: vec![(at, Take::Value, 1.0)],
            }
        };
        // The scalar potential there, along the section.
        let potential = |e: (usize, bool)| -> GraphRow {
            let at = self.end_site(e);
            let (sin, cos) = (self.k * at.s).sin_cos();
            GraphRow {
                row: term(e).map_or_else(|| vec![ZERO; self.currents()], |(_, sin)| sin.clone()),
                terms: vec![(e.0, sin, -cos)],
                sources: vec![(at, Take::Slope, -1.0)],
            }
        };
        let radius = |e| self.end_site(e).obs.radius;
        let rows_of = |(node, kind): (&crate::section_graph::Node, &NodeKind)| -> Vec<GraphRow> {
            let mut rows = Vec::new();
            match kind {
                NodeKind::Tip => rows.push(hallen(node.ends[0], radius(node.ends[0]))),
                NodeKind::Spanned => {
                    // The vector potential along the way through the node, from both sides,
                    // for one radius: the path route's row.
                    let [a, b] = [node.ends[0], node.ends[1]];
                    let mean = (radius(a) + radius(b)) / 2.0;
                    rows.push(
                        GraphRow::default()
                            .plus(inflow(a.1), &hallen(a, mean))
                            .plus(inflow(b.1), &hallen(b, mean)),
                    );
                }
                NodeKind::Closed => {
                    rows.extend(node.ends.iter().map(|&e| hallen(e, radius(e))));
                    let mut law = GraphRow {
                        row: vec![ZERO; self.currents()],
                        ..GraphRow::default()
                    };
                    for &(x, at_end) in &node.ends {
                        for &(c, v) in &ends[x][usize::from(at_end)] {
                            law.row[c] += inflow(at_end) * v;
                        }
                    }
                    rows.push(law);
                }
                NodeKind::Foot => {
                    if node.ends.len() > 1 {
                        rows.extend(node.ends.iter().map(|&e| hallen(e, radius(e))));
                    }
                    rows.extend(node.ends.iter().map(|&e| potential(e)));
                    return rows;
                }
            }
            if let Some((&a, others)) = node.ends.split_first() {
                let first = potential(a);
                rows.extend(
                    others
                        .iter()
                        .map(|&b| first.clone().plus(-1.0, &potential(b))),
                );
            }
            rows
        };
        use rayon::prelude::*;
        let nodes: Vec<_> = graph.nodes.iter().zip(kinds).collect();
        if super::spreads(self.segs.len()) {
            nodes.into_par_iter().flat_map_iter(rows_of).collect()
        } else {
            nodes.into_iter().flat_map(rows_of).collect()
        }
    }

    /// The `n × n` matrix, unloaded ([`super::LinearRoute::matrix`]).
    pub(crate) fn matrix(&self) -> ZMatrix {
        let rows = self.midpoint_rows(0..self.segs.len());
        ZMatrix::linear_from_flat(&self.segs, rows.into_iter().flatten().collect())
    }

    /// The sections, each in its own frame: what the loads are stamped on.
    pub(crate) fn paths(&self) -> &[ConductorPath] {
        &self.paths
    }

    /// The transverse term of the midpoint rows, what the residual adds to the matrix.
    pub(crate) fn corner(&self) -> &[(usize, usize, Complex64)] {
        &self.corner
    }

    /// `(cos(k·s), sin(k·s))` of piece `m`'s row, in the piece's own sense.
    fn constants(&self, m: usize) -> (f64, f64) {
        let at = &self.midpoints[m];
        let (sin, cos) = (self.k * at.s).sin_cos();
        (at.sign * cos, at.sign * sin)
    }

    /// What the incident `field` gives a row at `at`. A slope is taken at a section's end
    /// only.
    fn wave(&self, at: &Site, take: Take, field: &IncidentField) -> Complex64 {
        let (segs, paths, midpoints) = (&*self.segs, &*self.paths, &*self.midpoints);
        match take {
            Take::Value => wave_at(segs, paths, midpoints, at, field),
            Take::Slope => wave_slope_at(segs, paths, midpoints, at, field, self.k),
        }
    }
}

impl LinearSystem for GraphLinear<'_> {
    /// The end currents before the constants are no homogeneous solution (FND-227).
    fn first_constant(&self) -> usize {
        self.currents()
    }

    /// The whole system over `(I, J, C, D)`. Its rows are the midpoints' and then
    /// [`Self::rows`].
    fn system(&self, z: &ZMatrix) -> Result<Vec<Vec<Complex64>>, SolveError> {
        if z.basis() != crate::HallenBasis::Linear {
            return Err(SolveError::BasisMismatch {
                matrix: z.basis(),
                solver: crate::HallenBasis::Linear,
            });
        }
        let (n, currents, sections) = (self.segs.len(), self.currents(), self.paths.len());
        if z.n != n {
            return Err(SolveError::DimensionMismatch { z_n: z.n, v_len: n });
        }
        let width = currents + 2 * sections;
        let mut m = vec![vec![ZERO; width]; n + self.rows.len()];
        let constants = |row: &mut [Complex64], (x, cos, sin): (usize, f64, f64)| {
            row[currents + x] -= cos;
            row[currents + sections + x] -= sin;
        };
        for (i, row) in m[..n].iter_mut().enumerate() {
            for (j, e) in row[..n].iter_mut().enumerate() {
                *e = z.get(i, j);
            }
            row[n..currents].copy_from_slice(&self.over_ends[i]);
            let (cos, sin) = self.constants(i);
            constants(row, (self.section_of[i], cos, sin));
        }
        for &(i, j, value) in &self.corner {
            m[i][j] += value;
        }
        for (row, r) in m[n..].iter_mut().zip(&self.rows) {
            row[..currents].copy_from_slice(&r.row);
            for &t in &r.terms {
                constants(row, t);
            }
        }
        Ok(m)
    }

    /// The midpoints' source terms, then each node row's: the sum over the sites it samples.
    fn right_side(&self, drive: Excitation) -> Vec<Complex64> {
        let at_midpoints = self.midpoints[..self.segs.len()]
            .iter()
            .map(|at| match drive {
                Excitation::Gaps(gaps) => gaps_at(&self.midpoints, at, gaps, self.k),
                Excitation::Wave(field) => self.wave(at, Take::Value, field),
            });
        let at_nodes = self.rows.iter().map(|r| {
            let of = |(at, take, f): &(Site, Take, f64)| -> Vec<Complex64> {
                match drive {
                    Excitation::Gaps(gaps) => gaps
                        .iter()
                        .map(|&(g, v)| source(&self.midpoints, at, *take, g, v, self.k) * *f)
                        .collect(),
                    Excitation::Wave(field) => vec![self.wave(at, *take, field) * *f],
                }
            };
            r.sources.iter().flat_map(of).sum()
        });
        at_midpoints.chain(at_nodes).collect()
    }

    /// The residual's `homogeneous` of every row takes, besides the section's constants,
    /// minus the row's share of the end currents: `entries · I − homogeneous − rhs` is the
    /// residual of the system solved, and no frontend has to know of `J`.
    fn response(&self, x: &[Complex64], y: &[Complex64], pivot_ratio: f64) -> LinearResponse {
        let (n, currents, sections) = (self.segs.len(), self.currents(), self.paths.len());
        let (j, c) = (&x[n..currents], &x[currents..]);
        let share =
            |row: &[Complex64]| -> Complex64 { row.iter().zip(j).map(|(a, b)| a * b).sum() };
        let homogeneous = (0..n)
            .map(|i| {
                let (cos, sin) = self.constants(i);
                let g = self.section_of[i];
                c[g] * cos + c[sections + g] * sin - share(&self.over_ends[i])
            })
            .collect();
        let extra_rows = self
            .rows
            .iter()
            .zip(&y[n..])
            .map(|(r, &rhs)| {
                let constants: Complex64 = r
                    .terms
                    .iter()
                    .map(|&(g, cos, sin)| c[g] * cos + c[sections + g] * sin)
                    .sum();
                ResidualRow {
                    entries: r.row[..n].to_vec(),
                    homogeneous: constants - share(&r.row[n..]),
                    rhs,
                }
            })
            .collect();
        LinearResponse {
            currents: x[..n].to_vec(),
            homogeneous,
            rhs: y[..n].to_vec(),
            extra_rows,
            pivot_ratio,
        }
    }
}

/// A section's transverse term at the end that is not its reference: whether that is its
/// end node, and the rows with the cosine and the sine. `None` where it has no such term.
type FarTerm = Option<(bool, Vec<Complex64>, Vec<Complex64>)>;

/// What a gap of `volts` at piece `g` gives a row at `at`.
fn source(
    midpoints: &[Site],
    at: &Site,
    take: Take,
    g: usize,
    volts: Complex64,
    k: f64,
) -> Complex64 {
    match take {
        Take::Value => gap_at(midpoints, at, g, volts, k),
        Take::Slope => gap_slope_at(midpoints, at, g, volts, k),
    }
}

#[cfg(test)]
#[path = "hallen_linear_graph_tests.rs"]
mod tests;
