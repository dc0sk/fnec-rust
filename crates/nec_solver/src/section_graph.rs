// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Hallén on a graph of sections: junctions of degree ≥ 3 and closed loops
//! (FND-162 stages 2 and 3).
//!
//! A conductor path (the degree-2 solve of stages 1b and 4) is a chain; a T, a Y
//! or a loop is not. Here the unit is the **section** — a straight run of
//! segments of equal radius — and sections meet at **nodes**: a real one (a free end,
//! a junction, a bend, a radius step), or a cut in a wire whose unseen turns add up
//! (`hallen_session::straight_runs`, FND-515). Every section
//! carries its own homogeneous pair `(C, D)`; every node of degree `d` carries
//! `d` rows:
//!
//! - `d = 1` (a free end): the section current, extrapolated to the end, is zero;
//! - `d ≥ 2`: one Kirchhoff row (the extrapolated currents flowing into the node
//!   sum to zero) and `d − 1` equal-potential rows (`Φ = ∇·A / k` is the same in
//!   every section at the node — a scalar, so no frame signs).
//!
//! Unknowns `N + 2S`, rows `N + Σ d = N + 2S` for any graph, loops included.
//!
//! The delta-gap forcing is written on the fed section only: on a loop "the rest
//! of the path" has no meaning. Its derivative enters the potential rows at that
//! section's two nodes as a constant. Across the design review's prototype (a
//! Rust program against this crate) the formulation reproduced the degree-2
//! bend solve to the printed digit and converged on nec2c for a Y, a T and a 1λ
//! square loop.

use num_complex::Complex64;

use crate::geometry::{wire_endpoints_from_segs, Segment};
use crate::hallen_session::{
    quadratic_weights, section_tangent, smallest_radius, straight_runs, turned, CornerSource,
    GapSide, NodeGaps, NodeRow, JUNCTION_TOL_M,
};
use crate::linear::SolveError;
use crate::matrix::ZMatrix;
use crate::HallenBasis;

use crate::constants::ETA0;

/// A straight run of segments: as long as [`crate::hallen_session::straight_runs`] and
/// the real nodes allow.
#[derive(Debug, Clone)]
pub struct Section {
    /// Segment indices in order along the section (start node to end node).
    pub segs: Vec<usize>,
    /// `+1` where the segment points along the section, `−1` where against it.
    pub signs: Vec<f64>,
    /// Arc length of each segment's midpoint from the start node.
    pub s_mid: Vec<f64>,
    /// Section length.
    pub length: f64,
    /// Direction of the section's frame: its first piece's tangent, or the line from
    /// its start node to its end node ([`crate::hallen_session::section_tangent`]).
    pub tangent: [f64; 3],
    /// Node at `s = 0` and at `s = length`.
    pub start_node: usize,
    pub end_node: usize,
}

/// A point where section ends meet (or a free end).
#[derive(Debug, Clone)]
pub struct Node {
    pub point: [f64; 3],
    /// `(section, at_end)`: `at_end` is true where the section's END lies here.
    pub ends: Vec<(usize, bool)>,
}

#[derive(Debug, Clone)]
pub struct SectionGraph {
    pub sections: Vec<Section>,
    pub nodes: Vec<Node>,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    let d = sub(a, b);
    dot(d, d) < JUNCTION_TOL_M * JUNCTION_TOL_M
}

impl SectionGraph {
    /// Whether this geometry needs the graph at all: a node of degree ≥ 3, or a
    /// cycle. Anything else is a set of chains, which the path solve handles.
    pub fn has_junction_or_loop(&self) -> bool {
        self.nodes.iter().any(|n| n.ends.len() >= 3) || self.has_loop()
    }

    /// Whether the sections close a loop, junctions on it or not.
    pub fn has_loop(&self) -> bool {
        // A cycle: sections − (nodes − components) > 0. With every node of
        // degree ≤ 2 a component is a chain or a ring; a ring has no free end.
        let mut parent: Vec<usize> = (0..self.nodes.len()).collect();
        fn find(p: &mut [usize], x: usize) -> usize {
            let mut r = x;
            while p[r] != r {
                r = p[r];
            }
            p[x] = r;
            r
        }
        for s in &self.sections {
            let (a, b) = (
                find(&mut parent, s.start_node),
                find(&mut parent, s.end_node),
            );
            if a == b {
                return true;
            }
            parent[a] = b;
        }
        false
    }

    /// The piece at a section's end `(section, at_end)`, and its sign along the section.
    pub(crate) fn end_piece(&self, (sec, at_end): (usize, bool)) -> (usize, f64) {
        let s = &self.sections[sec];
        let i = if at_end { s.segs.len() - 1 } else { 0 };
        (s.segs[i], s.signs[i])
    }

    /// Whether pieces of different radius ([`crate::geometry::one_radius`], among more than
    /// two [`crate::geometry::same_radius`]) meet at `node`.
    pub(crate) fn radii_differ(&self, node: usize, segs: &[Segment]) -> bool {
        // A step on a straight wire: by the rule that made it a node.
        if let [a, b] = self.nodes[node].ends[..] {
            let [a, b] = [a, b].map(|e| &segs[self.end_piece(e).0]);
            return !crate::geometry::one_radius(a, b);
        }
        let radii = self.nodes[node]
            .ends
            .iter()
            .map(|&e| segs[self.end_piece(e).0].radius);
        let (lo, hi) = radii.fold((f64::INFINITY, 0.0_f64), |(lo, hi), a| {
            (lo.min(a), hi.max(a))
        });
        !crate::geometry::same_radius(lo, hi)
    }

    /// Whether two sections meet where the wire's radius changes: a node of
    /// degree 2 whose two end segments differ in radius by the builder's own
    /// tolerance — the test that made it a node ([`section_graph`]'s `continues`).
    ///
    /// The path solve needs the graph there (FND-252): it splits a path only where
    /// the tangent turns, so a straight stepped wire is one section with one
    /// `(C, D)`, and the potential it forces smooth across the step makes the
    /// current jump instead. The graph's node rows keep the current continuous and
    /// the scalar potential equal.
    pub fn has_radius_step(&self, segs: &[Segment]) -> bool {
        (0..self.nodes.len()).any(|n| self.nodes[n].ends.len() == 2 && self.radii_differ(n, segs))
    }

    /// The nodes where wires of different radius meet, junctions included: the linear basis
    /// has no reference value for any of them ([`crate::validate`]).
    pub(crate) fn unequal_radii<'a>(
        &'a self,
        segs: &'a [Segment],
    ) -> impl Iterator<Item = [f64; 3]> + 'a {
        (0..self.nodes.len())
            .filter(|&n| self.radii_differ(n, segs))
            .map(|n| self.nodes[n].point)
    }
}

/// Why the section-graph builder refused a geometry, naming the place, so a
/// caveat can say what to change rather than only that the deck is unreliable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphRefusal {
    /// No wires at all.
    Empty,
    /// A straight run one segment long, at this tag and segment: its single row
    /// cannot fix a section's two constants. Carrying its current unchanged to
    /// both ends was measured and rejected: a folded dipole with one-segment end
    /// jumpers stayed 18.6 → 13.4 → 10.5 % off nec2c at 21/41/81 segments on the
    /// long wires, where two-segment jumpers give 12.1 → 4.0 → 0.9 %.
    OneSegmentRun { tag: u32, seg: u32 },
}

impl std::fmt::Display for GraphRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GraphRefusal::Empty => write!(f, "the deck has no wires"),
            GraphRefusal::OneSegmentRun { tag, seg } => write!(
                f,
                "the straight run at tag {tag} segment {seg} is one segment long; give it \
                 at least two segments"
            ),
        }
    }
}

/// Build the section graph of `segs`, or `None` when the geometry falls outside
/// what it models ([`section_graph`] names why).
pub fn build_section_graph(segs: &[Segment]) -> Option<SectionGraph> {
    section_graph(segs).ok()
}

/// Build the section graph of `segs`, or the reason it falls outside what the
/// builder models: a straight run one segment long (its single row cannot fix
/// two constants).
///
/// Its sections are cut as the pulse basis cuts them; the linear basis has more where a
/// wire turns slightly ([`section_graph_in`]). Nodes, loops and refusals are the same.
pub fn section_graph(segs: &[Segment]) -> Result<SectionGraph, GraphRefusal> {
    section_graph_in(segs, HallenBasis::Pulse)
}

/// [`section_graph`] with the sections `basis` is solved on ([`straight_runs`]).
pub(crate) fn section_graph_in(
    segs: &[Segment],
    basis: HallenBasis,
) -> Result<SectionGraph, GraphRefusal> {
    walk(segs, basis, None)
}

/// Every straight run one segment long that [`section_graph`] would refuse, as segment
/// indices: the builder's own walk, which goes on past them.
pub(crate) fn one_segment_runs(segs: &[Segment]) -> Vec<usize> {
    let mut found = Vec::new();
    // Its graph lacks those runs, and is dropped.
    let _ = walk(segs, HallenBasis::Pulse, Some(&mut found));
    found
}

/// [`section_graph`]; with `found`, a run one segment long is listed and not refused.
fn walk(
    segs: &[Segment],
    basis: HallenBasis,
    mut found: Option<&mut Vec<usize>>,
) -> Result<SectionGraph, GraphRefusal> {
    // One generated wire per entry (`Segment::wire`), straight by construction: a
    // `GA` or `GH` gives one a segment in the Hallén mesh (FND-587). The tag is not read: a
    // loop written on one tag is four wires, not one run with three bends in it
    // (FND-335).
    let wires = wire_endpoints_from_segs(segs);
    if wires.is_empty() {
        return Err(GraphRefusal::Empty);
    }
    // Cluster wire ends into physical points.
    let mut points: Vec<[f64; 3]> = Vec::new();
    let mut at_point: Vec<Vec<(usize, bool)>> = Vec::new(); // (wire, is_wire_end)
    let point_of = |p: [f64; 3], points: &mut Vec<[f64; 3]>, at: &mut Vec<Vec<(usize, bool)>>| {
        if let Some(i) = points.iter().position(|&q| near(p, q)) {
            i
        } else {
            points.push(p);
            at.push(Vec::new());
            points.len() - 1
        }
    };
    let mut wire_pts = Vec::with_capacity(wires.len());
    for (w, &(first, last)) in wires.iter().enumerate() {
        let a = point_of(segs[first].start, &mut points, &mut at_point);
        let b = point_of(segs[last].end, &mut points, &mut at_point);
        at_point[a].push((w, false));
        at_point[b].push((w, true));
        wire_pts.push((a, b));
    }
    // A wire end on another wire's interior joint cannot reach here:
    // `wire_endpoints_from_segs` splits the wire there (FND-192).

    // A point with exactly two wire ends that continue straight (same direction
    // through it, same radius) is not a node: the two wires are one chain, which is cut
    // into sections below where its turns add up (FND-515).
    let continues = |pi: usize| -> Option<(usize, bool, usize, bool)> {
        let ends = &at_point[pi];
        if ends.len() != 2 {
            return None;
        }
        let (w1, e1) = ends[0];
        let (w2, e2) = ends[1];
        let seg_at = |w: usize, is_end: bool| {
            let (f, l) = wires[w];
            if is_end {
                l
            } else {
                f
            }
        };
        let (s1, s2) = (&segs[seg_at(w1, e1)], &segs[seg_at(w2, e2)]);
        // Outward directions from the point along each wire.
        let out = |s: &Segment, is_end: bool| {
            let d = s.direction;
            if is_end {
                [-d[0], -d[1], -d[2]]
            } else {
                d
            }
        };
        let (o1, o2) = (out(s1, e1), out(s2, e2));
        let into = [-o1[0], -o1[1], -o1[2]];
        let straight = !turned(into, o2) && crate::geometry::one_radius(s1, s2);
        straight.then_some((w1, e1, w2, e2))
    };
    let is_node: Vec<bool> = (0..points.len())
        .map(|pi| continues(pi).is_none())
        .collect();

    // Walk chains of wires between nodes and cut them into sections.
    let mut used = vec![false; wires.len()];
    let mut node_id = vec![usize::MAX; points.len()];
    let mut nodes: Vec<Node> = Vec::new();
    let node_of = |pi: usize, nodes: &mut Vec<Node>, node_id: &mut Vec<usize>| {
        if node_id[pi] == usize::MAX {
            node_id[pi] = nodes.len();
            nodes.push(Node {
                point: points[pi],
                ends: Vec::new(),
            });
        }
        node_id[pi]
    };
    let mut sections = Vec::new();
    for w0 in 0..wires.len() {
        if used[w0] {
            continue;
        }
        // Back up from w0 through non-node points to the chain's first wire.
        let (mut w, mut forward) = (w0, true); // forward: walk the wire start→end
        let mut guard = 0;
        loop {
            let p = if forward {
                wire_pts[w].0
            } else {
                wire_pts[w].1
            };
            if is_node[p] || guard > wires.len() {
                break;
            }
            let (w1, e1, w2, e2) = continues(p).expect("a non-node point continues");
            let (nw, ne) = if w1 == w { (w2, e2) } else { (w1, e1) };
            if nw == w0 {
                break; // a straight ring: never a real antenna, stop anywhere
            }
            w = nw;
            forward = ne; // arriving at nw's END means walking it end→start backwards … forward = is_end
            guard += 1;
        }
        // Now walk forward from (w, forward) collecting segments.
        let start_pt = if forward {
            wire_pts[w].0
        } else {
            wire_pts[w].1
        };
        let mut sec_segs = Vec::new();
        let mut sec_signs = Vec::new();
        let (mut cw, mut cf) = (w, forward);
        let end_pt;
        loop {
            used[cw] = true;
            let (f, l) = wires[cw];
            if cf {
                for m in f..=l {
                    sec_segs.push(m);
                    sec_signs.push(1.0);
                }
            } else {
                for m in (f..=l).rev() {
                    sec_segs.push(m);
                    sec_signs.push(-1.0);
                }
            }
            let p = if cf { wire_pts[cw].1 } else { wire_pts[cw].0 };
            if is_node[p] {
                end_pt = p;
                break;
            }
            let (w1, e1, w2, e2) = continues(p).expect("a non-node point continues");
            let (nw, ne) = if w1 == cw { (w2, e2) } else { (w1, e1) };
            if used[nw] {
                end_pt = p;
                break;
            }
            cw = nw;
            cf = !ne; // entering nw at its end means walking it backwards
        }
        if sec_segs.len() < 2 {
            if let Some(found) = found.as_deref_mut() {
                found.push(sec_segs[0]);
                continue;
            }
            let one = &segs[sec_segs[0]];
            return Err(GraphRefusal::OneSegmentRun {
                tag: one.tag,
                seg: one.tag_index,
            });
        }
        // The chain's straight sections: more than one where its unseen turns add up.
        let tangent = |i: usize| segs[sec_segs[i]].direction.map(|x| x * sec_signs[i]);
        let starts = straight_runs(sec_segs.len(), tangent, basis);
        let mut sn = node_of(start_pt, &mut nodes, &mut node_id);
        for w in starts.windows(2) {
            let own = &sec_segs[w[0]..w[1]];
            let mut s_mid = Vec::with_capacity(own.len());
            let mut acc = 0.0;
            for &m in own {
                s_mid.push(acc + segs[m].length / 2.0);
                acc += segs[m].length;
            }
            let en = if w[1] == sec_segs.len() {
                node_of(end_pt, &mut nodes, &mut node_id)
            } else {
                // A cut between two pieces, no wire end's own node.
                let last = w[1] - 1;
                let sg = &segs[sec_segs[last]];
                nodes.push(Node {
                    point: if sec_signs[last] > 0.0 {
                        sg.end
                    } else {
                        sg.start
                    },
                    ends: Vec::new(),
                });
                nodes.len() - 1
            };
            let id = sections.len();
            nodes[sn].ends.push((id, false));
            nodes[en].ends.push((id, true));
            sections.push(Section {
                segs: own.to_vec(),
                signs: sec_signs[w[0]..w[1]].to_vec(),
                s_mid,
                length: acc,
                tangent: section_tangent(
                    tangent(w[0]),
                    nodes[sn].point,
                    nodes[en].point,
                    smallest_radius(segs, own),
                ),
                start_node: sn,
                end_node: en,
            });
            sn = en;
        }
    }
    Ok(SectionGraph { sections, nodes })
}

/// Section index and position within it, per global segment.
fn locate(graph: &SectionGraph, n: usize) -> Vec<(usize, usize)> {
    let mut at = vec![(usize::MAX, 0); n];
    for (j, s) in graph.sections.iter().enumerate() {
        for (i, &m) in s.segs.iter().enumerate() {
            at[m] = (j, i);
        }
    }
    at
}

/// The section current extrapolated to its node at `s = 0` (`at_end = false`) or
/// `s = length`, as `(segment, coefficient)` terms — the free-end rule of FND-156
/// (linear through the two outermost segments), in the section's frame.
fn extrapolated(sec: &Section, segs: &[Segment], at_end: bool) -> [(usize, f64); 2] {
    let k = sec.segs.len();
    let (e, i) = if at_end { (k - 1, k - 2) } else { (0, 1) };
    let (he, hi) = (segs[sec.segs[e]].length, segs[sec.segs[i]].length);
    let t = he / (he + hi);
    [
        (sec.segs[e], (1.0 + t) * sec.signs[e]),
        (sec.segs[i], -t * sec.signs[i]),
    ]
}

/// A degree-2 node's two ends, each with its section's segments outward from the
/// node (nearest first, up to three) as positions in the section and the inflow
/// sign of its frame; `None` at a junction or a free end.
type Side = (NodeEnd, (Vec<usize>, f64));

fn degree2_sides(graph: &SectionGraph, node: &Node) -> Option<(Side, Side)> {
    let &[a, b] = &node.ends[..] else {
        return None;
    };
    let outward = |(j, at_end): NodeEnd| -> (Vec<usize>, f64) {
        let k = graph.sections[j].segs.len();
        if at_end {
            ((0..k).rev().take(3).collect(), 1.0)
        } else {
            ((0..k).take(3).collect(), -1.0)
        }
    };
    Some(((a, outward(a)), (b, outward(b))))
}

/// The continuity row a degree-2 node takes ([`NodeGaps::row`]), with its sides;
/// `None` at a junction or a free end.
fn degree2_row(
    graph: &SectionGraph,
    node: &Node,
    gaps: &NodeGaps,
) -> Option<(NodeRow, Side, Side)> {
    let (a, b) = degree2_sides(graph, node)?;
    let global = |(j, _): NodeEnd, v: &[usize]| -> Vec<usize> {
        v.iter().map(|&i| graph.sections[j].segs[i]).collect()
    };
    let row = gaps.row(&global(a.0, &a.1 .0), &global(b.0, &b.1 .0));
    Some((row, a, b))
}

/// The two sections' tangents in the through direction — into the node, then out
/// of it — where `node` takes the joined row ([`NodeRow::Joined`], FND-278); `None`
/// elsewhere. What the caveat measures the bend from.
pub(crate) fn joined_node(
    graph: &SectionGraph,
    node: &Node,
    gaps: &NodeGaps,
) -> Option<([f64; 3], [f64; 3])> {
    let (row, (a, (_, in_a)), (b, (_, in_b))) = degree2_row(graph, node, gaps)?;
    if row != NodeRow::Joined {
        return None;
    }
    let scaled = |j: usize, f: f64| {
        let t = graph.sections[j].tangent;
        [t[0] * f, t[1] * f, t[2] * f]
    };
    Some((scaled(a.0, in_a), scaled(b.0, -in_b)))
}

/// The continuity row of a degree-2 node with a gap beside it (FND-270): the gap
/// kinks the current at its segment's midpoint, between the two points
/// [`extrapolated`] takes on that side, so the Kirchhoff row would extrapolate
/// across the kink. Instead the gap segment's current equals the other
/// section's quadratic extrapolation to its midpoint, in distance from the node
/// — the rule the conductor-path rows apply ([`NodeGaps`]).
fn gap_row(graph: &SectionGraph, side: GapSide, a: Side, b: Side, cols: usize) -> Vec<Complex64> {
    let ((gap_end, (gap_pos, gap_in)), (far_end, (far_pos, far_in))) = match side {
        GapSide::A => (a, b),
        GapSide::B => (b, a),
    };
    // Distance from the node to a segment's midpoint.
    let dist = |(j, at_end): NodeEnd, i: usize| {
        let sec = &graph.sections[j];
        if at_end {
            sec.length - sec.s_mid[i]
        } else {
            sec.s_mid[i]
        }
    };
    // The current along the path from the gap's side into the far one is
    // `inflow·sign·I` on the gap's side and `−inflow·sign·I` beyond the node, with
    // the gap's midpoint at −d.
    let w = quadratic_weights(
        -dist(gap_end, gap_pos[0]),
        [0, 1, 2].map(|l| dist(far_end, far_pos[l])),
    );
    let mut row = vec![Complex64::new(0.0, 0.0); cols];
    let (gs, fs) = (&graph.sections[gap_end.0], &graph.sections[far_end.0]);
    row[gs.segs[gap_pos[0]]] += Complex64::new(gap_in * gs.signs[gap_pos[0]], 0.0);
    for (l, &i) in far_pos.iter().enumerate() {
        row[fs.segs[i]] += Complex64::new(w[l] * far_in * fs.signs[i], 0.0);
    }
    row
}

/// What a node row's right-hand side carries ([`GraphSystem::rhs`]).
#[derive(Debug, Clone, Copy)]
enum Forcing {
    /// A free-end, Kirchhoff or gap row: nothing.
    None,
    /// An equal-potential row: the difference of the two ends' `P′(σ)/k`.
    Phi(NodeEnd, NodeEnd),
    /// A joined row (FND-278): minus the inflow-weighted sum of the two ends'
    /// particular solutions `P(σ)`.
    A(NodeEnd, NodeEnd),
}

/// The delta-gap feed, in section coordinates.
#[derive(Debug, Clone, Copy)]
pub struct GraphFeed {
    pub seg: usize,
    pub volts: Complex64,
}

/// The section-graph Hallén system of one matrix, without its forcing.
///
/// Everything a set of gap sources does not change is built once: the
/// collocation rows with their (C, D) columns and the corner term, and the node
/// rows. The forcing is linear in the gaps — each a particular solution on its
/// own section plus that section's constant in the equal-potential rows — so one
/// system serves any number of forcings (the unit-gap solves of a network, the
/// gaps of a plane wave), and a lumped load is a column: the gap its own current
/// drives through it.
/// A node end: a section, and whether it is that section's end (not its start).
type NodeEnd = (usize, bool);

#[derive(Debug, Clone)]
pub(crate) struct GraphSystem {
    graph: SectionGraph,
    /// Section and position along it of every segment.
    at: Vec<(usize, usize)>,
    m: Vec<Vec<Complex64>>,
    /// For each row past the collocation rows, what its right-hand side carries.
    forcing: Vec<Forcing>,
    n: usize,
    k: f64,
}

/// Below this many collocation rows the Hallén corner term is formed on one
/// thread ([`add_corner_terms`], [`crate::hallen_session`]'s path route). A pure
/// scheduling choice: both arms give the same bits. The value is the one
/// `linear.rs` measured for the normal matrix (FND-404); FND-413 measured it here.
pub(crate) const CORNER_PARALLEL_MIN_ROWS: usize = 128;

/// How many sources' running tables [`add_corner_terms`] holds at once: the
/// table is sources × rows, so all of them at once would be twice the matrix over
/// ground (Fable, FND-456 design review). Batching changes no bits: the batches
/// are applied in `sources` order.
const CORNER_TABLE_ENTRIES: usize = 1 << 22;

/// The frame of section `j` referenced at `(s_ref, pt)` (FND-456): the rows lie
/// on the far side of the reference, whichever node it is.
fn section_frame(sec: &Section, (s_ref, pt): (f64, [f64; 3])) -> crate::corner::SectionFrame {
    let dir = if s_ref > 0.0 { -1.0 } else { 1.0 };
    crate::corner::SectionFrame {
        s_ref,
        pt,
        tan: sec.tangent,
        dir,
        t_far: sec.length,
        near: 0.1 * sec.length,
    }
}

/// Every section's running pair at its far node, from every source that acts on it
/// ([`CornerSource::acts_on`]; FND-456): the node rows read the integral to the node that
/// is not the section's reference `refs[j]`, with the sin kernel for Φ and the cos kernel
/// for `A_s`. One pass per (section, source), across the pool; the node's observer is the
/// section's end segment there (FND-362), whose radius the pass's kernel takes. The
/// running form serves one target whatever the section's radii, since only that one
/// observer reads it.
fn far_pairs(
    graph: &SectionGraph,
    segs: &[Segment],
    sources: &[CornerSource],
    k: f64,
    refs: &[(f64, [f64; 3])],
) -> Vec<Vec<Option<(Complex64, Complex64)>>> {
    use rayon::prelude::*;
    (0..graph.sections.len())
        .into_par_iter()
        .map(|j| {
            let sec = &graph.sections[j];
            let frame = section_frame(sec, refs[j]);
            let end_seg = if refs[j].0 > 0.0 {
                sec.segs[0]
            } else {
                sec.segs[sec.segs.len() - 1]
            };
            let obs_radius = segs[end_seg].radius;
            sources
                .iter()
                .map(|src| {
                    src.acts_on(sec.tangent, &sec.segs).then(|| {
                        crate::corner::running_cs(&frame, &src.seg, k, obs_radius, &[frame.t_far])
                            [0]
                    })
                })
                .collect()
        })
        .collect()
}

/// The corner term of every section from every source that acts on it, added into
/// the collocation rows `m[..at.len()]` (FND-162 stage 4; `refs[j]` is section
/// `j`'s reference `(s, point)`).
///
/// A section whose segments share one radius takes the running form
/// ([`crate::corner::running_cs`], FND-456): one pass per (section, source)
/// serves every row, since the kernel reads the observer's radius (FND-362)
/// and every observer's is the same. A section with any other radius (a step,
/// or two radii within the junction tolerance) keeps the per-row form
/// ([`crate::corner::graded_breaks`] to each row). Sources are taken in batches
/// of at most [`CORNER_TABLE_ENTRIES`] table entries, and within a batch the
/// passes run across the rayon pool; each row is then formed whole by one
/// task, its sources in `sources` order, so every cell receives its additions
/// in the same order whatever the thread count or batch size (FND-413): a
/// row's cells are touched by its own section only, and two sources share a
/// column only as a segment and its image, added in `sources` order either
/// way. With `n < par_min` rows everything runs on the calling thread; `batch`
/// overrides the batch size (tests).
/// Requires every segment in exactly one section (checked by the caller).
#[allow(clippy::too_many_arguments)]
fn add_corner_terms(
    m: &mut [Vec<Complex64>],
    at: &[(usize, usize)],
    graph: &SectionGraph,
    segs: &[Segment],
    sources: &[CornerSource],
    k: f64,
    refs: &[(f64, [f64; 3])],
    par_min: usize,
    batch: Option<usize>,
) {
    use rayon::prelude::*;
    let n = at.len();
    let par = n >= par_min;
    // A section takes the running form only when every observer's radius is
    // the same, exactly: a step too small to be a node is still a step.
    let uniform: Vec<bool> = graph
        .sections
        .iter()
        .map(|sec| {
            let r0 = segs[sec.segs[0]].radius;
            sec.segs.iter().all(|&g| segs[g].radius == r0)
        })
        .collect();
    // Per section, per source: the source's breakpoints along the section, or
    // `None` for a source with no corner term there. The per-row form's.
    let breaks: Vec<Vec<Option<Vec<f64>>>> = graph
        .sections
        .iter()
        .enumerate()
        .map(|(j, sec)| {
            let (s0, p0) = refs[j];
            sources
                .iter()
                .map(|src| {
                    src.acts_on(sec.tangent, &sec.segs).then(|| {
                        crate::corner::source_breaks(
                            s0,
                            p0,
                            sec.tangent,
                            &src.seg,
                            0.1 * sec.length,
                        )
                        .into_iter()
                        .flatten()
                        .collect()
                    })
                })
                .collect()
        })
        .collect();
    let batch = batch
        .unwrap_or((CORNER_TABLE_ENTRIES / n.max(1)).max(1))
        .max(1);
    for b0 in (0..sources.len()).step_by(batch) {
        let b1 = (b0 + batch).min(sources.len());
        // The running table of this batch: `table[j][q]` holds section `j`'s
        // integrals from source `b0 + q` at each of its rows.
        let pass = |(j, q): (usize, usize)| -> Option<Vec<Complex64>> {
            let si = b0 + q;
            breaks[j][si].as_ref()?;
            if !uniform[j] {
                return None;
            }
            let sec = &graph.sections[j];
            let frame = section_frame(sec, refs[j]);
            let targets: Vec<f64> = sec
                .s_mid
                .iter()
                .map(|&sm| frame.dir * (sm - frame.s_ref))
                .collect();
            let obs_radius = segs[sec.segs[0]].radius;
            let cs = crate::corner::running_cs(&frame, &sources[si].seg, k, obs_radius, &targets);
            Some(
                targets
                    .iter()
                    .zip(cs)
                    .map(|(&t, p)| crate::corner::cos_kernel(frame.dir, t, p, k))
                    .collect(),
            )
        };
        let pairs: Vec<(usize, usize)> = (0..graph.sections.len())
            .flat_map(|j| (0..b1 - b0).map(move |q| (j, q)))
            .collect();
        let flat: Vec<Option<Vec<Complex64>>> = if par {
            pairs.par_iter().map(|&jq| pass(jq)).collect()
        } else {
            pairs.iter().map(|&jq| pass(jq)).collect()
        };
        let width = b1 - b0;
        let form_row = |r: usize, row: &mut Vec<Complex64>| {
            let (j, i) = at[r];
            let sec = &graph.sections[j];
            if uniform[j] {
                for q in 0..width {
                    if let Some(vals) = &flat[j * width + q] {
                        let src = &sources[b0 + q];
                        row[src.col] += vals[i] * src.weight * sec.signs[i];
                    }
                }
                return;
            }
            let ((s0, p0), tan) = (refs[j], sec.tangent);
            let at_s = |s: f64| {
                [
                    p0[0] + (s - s0) * tan[0],
                    p0[1] + (s - s0) * tan[1],
                    p0[2] + (s - s0) * tan[2],
                ]
            };
            let sm = sec.s_mid[i];
            // The kernel reads the observing segment's radius (FND-362); the grading
            // stays on the source's, whose end it resolves.
            let obs_radius = segs[r].radius;
            for (src, brk) in sources[b0..b1].iter().zip(&breaks[j][b0..b1]) {
                let Some(brk) = brk else { continue };
                let v = crate::corner::graded_breaks(s0, sm, src.seg.radius, brk, |s| {
                    crate::corner::f_n(at_s(s), tan, &src.seg, k, obs_radius) * (k * (sm - s)).cos()
                });
                row[src.col] += v * src.weight * sec.signs[i];
            }
        };
        if par {
            m[..n]
                .par_iter_mut()
                .enumerate()
                .for_each(|(r, row)| form_row(r, row));
        } else {
            for (r, row) in m[..n].iter_mut().enumerate() {
                form_row(r, row);
            }
        }
    }
}

impl GraphSystem {
    /// Build the system: `z` with ground images, `sources` the corner sources.
    pub(crate) fn build(
        z: &ZMatrix,
        segs: &[Segment],
        graph: &SectionGraph,
        sources: &[CornerSource],
        k: f64,
        gaps: &NodeGaps,
    ) -> Result<Self, SolveError> {
        crate::linear::require_pulse_matrix(z)?;
        // `extrapolated` reads two segments at each end of a section (FND-535).
        if let Some(sec) = graph.sections.iter().find(|s| s.segs.len() < 2) {
            let one = &segs[sec.segs[0]];
            return Err(SolveError::OnePieceSection {
                tag: one.tag,
                seg: one.tag_index,
            });
        }
        let n = z.n;
        let ns = graph.sections.len();
        let cols = n + 2 * ns;
        let c_col = |j: usize| n + j;
        let d_col = |j: usize| n + ns + j;
        let at = locate(graph, n);
        // Every segment in exactly one section: `at` covers them all, and the sections
        // list no more than `n` between them. The corner term forms each row from
        // its one section (`add_corner_terms`), so a segment listed twice would
        // lose a section's share, where the loop it replaced added both (FND-413).
        let listed: usize = graph.sections.iter().map(|s| s.segs.len()).sum();
        if listed != n || at.iter().any(|&(j, _)| j == usize::MAX) {
            return Err(SolveError::HallenDimensionMismatch {
                z_n: n,
                rhs_len: 0,
                cos_len: 0,
            });
        }

        // The corner reference of each section: its start node unless that is a free
        // end (then its end node) — the rule that reproduces the path solve.
        let ref_at_end: Vec<bool> = graph
            .sections
            .iter()
            .map(|s| graph.nodes[s.start_node].ends.len() < 2)
            .collect();
        let ref_s = |j: usize| {
            if ref_at_end[j] {
                graph.sections[j].length
            } else {
                0.0
            }
        };
        let ref_pt = |j: usize| {
            let s = &graph.sections[j];
            graph.nodes[if ref_at_end[j] {
                s.end_node
            } else {
                s.start_node
            }]
            .point
        };

        let mut m = vec![vec![Complex64::new(0.0, 0.0); cols]; n];
        for r in 0..n {
            for (c, cell) in m[r].iter_mut().enumerate().take(n) {
                *cell = z.get(r, c);
            }
            let (j, i) = at[r];
            let sec = &graph.sections[j];
            let (sg, s) = (sec.signs[i], sec.s_mid[i]);
            m[r][c_col(j)] = Complex64::new(-sg * (k * s).cos(), 0.0);
            m[r][d_col(j)] = Complex64::new(-sg * (k * s).sin(), 0.0);
        }
        // The corner term on every section, from every source that acts on it.
        let refs: Vec<(f64, [f64; 3])> = (0..ns).map(|j| (ref_s(j), ref_pt(j))).collect();
        add_corner_terms(
            &mut m,
            &at,
            graph,
            segs,
            sources,
            k,
            &refs,
            CORNER_PARALLEL_MIN_ROWS,
            None,
        );

        // Node rows.
        let mut extra: Vec<Vec<Complex64>> = Vec::new();
        let mut forcing = Vec::new();
        let far = far_pairs(graph, segs, sources, k, &refs);
        // The corner integral of section `j` at its node end `at_end`, with
        // `kernel(σ − s)`: the sin kernel for Φ, the cos kernel for `A_s`
        // (corner.rs). Zero at the node the section is referenced at. A
        // section is referenced at its end only when its start is a free end,
        // which has no Φ or `A_s` row, so `frame.dir` is +1 wherever this adds.
        let corner_at = |j: usize, at_end: bool, sin: bool, row: &mut Vec<Complex64>| {
            if at_end == ref_at_end[j] {
                return;
            }
            let sec = &graph.sections[j];
            let frame = section_frame(sec, (ref_s(j), ref_pt(j)));
            for (src, pair) in sources.iter().zip(&far[j]) {
                let Some(pair) = *pair else { continue };
                let v = if sin {
                    crate::corner::sin_kernel(frame.t_far, pair, k)
                } else {
                    crate::corner::cos_kernel(frame.dir, frame.t_far, pair, k)
                };
                row[src.col] += v * src.weight;
            }
        };
        // Φ_j at the node, as row coefficients in section j's frame.
        let phi = |j: usize, at_end: bool| -> Vec<Complex64> {
            let sec = &graph.sections[j];
            let sigma = if at_end { sec.length } else { 0.0 };
            let mut row = vec![Complex64::new(0.0, 0.0); cols];
            row[c_col(j)] = Complex64::new(-(k * sigma).sin(), 0.0);
            row[d_col(j)] = Complex64::new((k * sigma).cos(), 0.0);
            corner_at(j, at_end, true, &mut row);
            row
        };
        // `A_s` of section j at the node, less its particular term (the forcing,
        // `rhs`), in section j's frame: `C cos kσ + D sin kσ + Q(σ)`, where the
        // collocation rows put `Q(s) = −Σ ∫ f_n cos k(s − s″) · I` (corner.rs).
        let a_s = |j: usize, at_end: bool| -> Vec<Complex64> {
            let sec = &graph.sections[j];
            let sigma = if at_end { sec.length } else { 0.0 };
            let mut row = vec![Complex64::new(0.0, 0.0); cols];
            row[c_col(j)] = Complex64::new((k * sigma).cos(), 0.0);
            row[d_col(j)] = Complex64::new((k * sigma).sin(), 0.0);
            let mut q = vec![Complex64::new(0.0, 0.0); cols];
            corner_at(j, at_end, false, &mut q);
            for (r, v) in row.iter_mut().zip(&q) {
                *r -= v;
            }
            row
        };
        for node in &graph.nodes {
            if node.ends.len() == 1 {
                let (j, at_end) = node.ends[0];
                let mut row = vec![Complex64::new(0.0, 0.0); cols];
                for (seg, c) in extrapolated(&graph.sections[j], segs, at_end) {
                    row[seg] += Complex64::new(c, 0.0);
                }
                extra.push(row);
                forcing.push(Forcing::None);
                continue;
            }
            // Kirchhoff: current flowing into the node sums to zero — or, at a
            // degree-2 node beside a gap, the gap's current from the other side
            // (FND-270) — or, with gaps on both sides, A-continuity (FND-278):
            // the frames meet head-on where both ends are section ends (or both
            // starts), so each side enters with its inflow sign,
            // `in_a·A_a(σ_a) + in_b·A_b(σ_b) = 0`.
            let first = match degree2_row(graph, node, gaps) {
                Some((NodeRow::Extrapolate(side), a, b)) => gap_row(graph, side, a, b, cols),
                Some((NodeRow::Joined, (a, (_, in_a)), (b, (_, in_b)))) => {
                    let (ra, rb) = (a_s(a.0, a.1), a_s(b.0, b.1));
                    forcing.push(Forcing::A(a, b));
                    extra.push(
                        ra.iter()
                            .zip(&rb)
                            .map(|(x, y)| in_a * x + in_b * y)
                            .collect(),
                    );
                    let row0 = phi(a.0, a.1);
                    let rj = phi(b.0, b.1);
                    extra.push(row0.iter().zip(&rj).map(|(x, y)| x - y).collect());
                    forcing.push(Forcing::Phi(a, b));
                    continue;
                }
                _ => {
                    let mut kcl = vec![Complex64::new(0.0, 0.0); cols];
                    for &(j, at_end) in &node.ends {
                        let inflow = if at_end { 1.0 } else { -1.0 };
                        for (seg, c) in extrapolated(&graph.sections[j], segs, at_end) {
                            kcl[seg] += Complex64::new(inflow * c, 0.0);
                        }
                    }
                    kcl
                }
            };
            extra.push(first);
            forcing.push(Forcing::None);
            // Equal potential against the first section at the node.
            let row0 = phi(node.ends[0].0, node.ends[0].1);
            for &(j, at_end) in &node.ends[1..] {
                let rj = phi(j, at_end);
                extra.push(row0.iter().zip(&rj).map(|(a, b)| a - b).collect());
                forcing.push(Forcing::Phi(node.ends[0], (j, at_end)));
            }
        }
        m.extend(extra);
        Ok(GraphSystem {
            graph: graph.clone(),
            at,
            m,
            forcing,
            n,
            k,
        })
    }

    /// The right-hand side of a set of gap sources: each one's particular
    /// solution on its own section, and that section's term in the
    /// equal-potential rows (P′(σ)/k at the node end).
    pub(crate) fn rhs(&self, gaps: &[GraphFeed]) -> Vec<Complex64> {
        let (n, k) = (self.n, self.k);
        let scale = 2.0 * std::f64::consts::PI / ETA0;
        let mut y = vec![Complex64::new(0.0, 0.0); self.m.len()];
        for f in gaps {
            let (jf, fi) = self.at[f.seg];
            let sec = &self.graph.sections[jf];
            let (sf, sgf) = (sec.s_mid[fi], sec.signs[fi]);
            for (i, &r) in sec.segs.iter().enumerate() {
                let p = Complex64::new(0.0, -scale)
                    * f.volts
                    * sgf
                    * (k * (sec.s_mid[i] - sf).abs()).sin();
                y[r] += p * sec.signs[i];
            }
        }
        // Φ_j's constant at a node end: the fed sections' P′(σ)/k.
        let constant = |j: usize, at_end: bool| {
            let sec = &self.graph.sections[j];
            let sigma = if at_end { sec.length } else { 0.0 };
            let mut c = Complex64::new(0.0, 0.0);
            for f in gaps {
                let (jf, fi) = self.at[f.seg];
                if jf != j {
                    continue;
                }
                let (sf, sgf) = (sec.s_mid[fi], sec.signs[fi]);
                let sgn = if sigma > sf { 1.0 } else { -1.0 };
                c += Complex64::new(0.0, -scale) * f.volts * sgf * (k * (sigma - sf)).cos() * sgn;
            }
            c
        };
        // The particular solution itself at a node end, `P_j(σ)`: what the joined
        // row's `A_s` carries besides its (C, D) and corner terms (FND-278).
        let particular = |j: usize, at_end: bool| {
            let sec = &self.graph.sections[j];
            let sigma = if at_end { sec.length } else { 0.0 };
            let mut p = Complex64::new(0.0, 0.0);
            for f in gaps {
                let (jf, fi) = self.at[f.seg];
                if jf != j {
                    continue;
                }
                let (sf, sgf) = (sec.s_mid[fi], sec.signs[fi]);
                p += Complex64::new(0.0, -scale) * f.volts * sgf * (k * (sigma - sf).abs()).sin();
            }
            p
        };
        let inflow = |at_end: bool| if at_end { 1.0 } else { -1.0 };
        for (row, f) in self.forcing.iter().enumerate() {
            match *f {
                Forcing::None => {}
                Forcing::Phi((j0, e0), (jr, er)) => {
                    y[n + row] = constant(jr, er) - constant(j0, e0);
                }
                Forcing::A((ja, ea), (jb, eb)) => {
                    y[n + row] =
                        -(inflow(ea) * particular(ja, ea) + inflow(eb) * particular(jb, eb));
                }
            }
        }
        y
    }

    /// Stamp a lumped series load `z_l` (ohms) on segment `p`. A load is a gap
    /// its own current drives, `V = −z_l·I_p`; the forcing is linear in the gap
    /// voltage, so moving it to the left adds `z_l` times a unit gap's
    /// right-hand side to column `p` — the collocation rows of `p`'s section and
    /// that section's terms in the equal-potential rows alike.
    pub(crate) fn add_load(&mut self, p: usize, z_l: Complex64) {
        let unit = self.rhs(&[GraphFeed {
            seg: p,
            volts: Complex64::new(1.0, 0.0),
        }]);
        for (row, u) in self.m.iter_mut().zip(&unit) {
            row[p] += z_l * u;
        }
    }

    /// Solve for a set of gap sources; returns the segment currents and the ratio of the
    /// elimination's pivots ([`crate::linear::solve_augmented`]).
    pub(crate) fn solve(
        &self,
        gaps: &[GraphFeed],
    ) -> Result<(Vec<Complex64>, Option<f64>), SolveError> {
        let y = self.rhs(gaps);
        if crate::linear::augmented_excitation_in_homogeneous_span(&self.m, &y, self.n) {
            return Err(SolveError::ExcitationInHomogeneousSpan);
        }
        let (mut x, pivot_ratio) = crate::linear::solve_augmented(self.m.clone(), &y)?;
        x.truncate(self.n);
        Ok((x, pivot_ratio))
    }
}

#[cfg(test)]
mod corner_parallel_tests {
    use super::*;
    use crate::geometry::{build_geometry, ground_model_from_deck};
    use crate::hallen_session::corner_sources;

    const F_HZ: f64 = 7.1e6;

    /// Junctions over PEC, over a finite ground, and in free space with acute
    /// angles and mixed radii (cuts that survive `graded_breaks`' filter).
    const DECKS: [&str; 4] = [
        "CE\nGW 1 21 0 0 10 -7 0 3 .001\nGW 2 21 0 0 10 7 0 3 .001\nGW 3 9 0 0 0.5 0 0 10 .001\nGE 1\nGN 1\nEX 0 3 1 0 1 0\nFR 0 1 0 0 7.1 0\nEN\n",
        "CE\nGW 1 17 0 0 6 -5 0 2 .001\nGW 2 23 0 0 6 6 0 1 .0015\nGW 3 7 0 0 1 0 0 6 .001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 3 1 0 1 0\nFR 0 1 0 0 7.1 0\nEN\n",
        "CE\nGW 1 15 0 0 0 5 0 0 .001\nGW 2 15 5 0 0 0.5 0 1 .002\nGW 3 11 5 0 0 5 3 0 .001\nGE\nEX 0 3 2 0 1 0\nFR 0 1 0 0 7.1 0\nEN\n",
        // An arm whose last two pieces turn 4.4e-5 rad each before the junction: the last
        // joins the arm and is not parallel to its frame, but is no source of it (FND-515).
        "CE\nGW 1 10 0 0 0 0 0 5 .001\nGW 2 1 0 0 5 .000022 0 5.5 .001\nGW 3 1 .000022 0 5.5 .000066 0 6 .001\nGW 4 9 .000066 0 6 3 0 6 .001\nGW 5 7 .000066 0 6 0 3 6 .001\nGE\nEX 0 1 5 0 1 0\nFR 0 1 0 0 7.1 0\nEN\n",
    ];

    /// A junction whose straight run joins two radii 5e-7 m apart, inside
    /// [`crate::geometry::same_radius`]: one section with two radii, which must take the
    /// per-row form (FND-456; a larger step is a node, so two sections).
    const STEPPED: [&str; 1] = [
        "CE\nGW 1 11 0 0 0 0 0 4 .001\nGW 2 11 0 0 4 0 0 8 .0010000005\nGW 3 9 0 0 8 3 0 8 .001\nGW 4 9 0 0 8 -3 0 8 .001\nGE\nEX 0 3 1 0 1 0\nFR 0 1 0 0 7.1 0\nEN\n",
    ];

    /// The section → source → row loop `add_corner_terms` replaced (FND-413),
    /// with the running form on every one-radius section (FND-456) and the
    /// per-row form, verbatim, on any other. Returns how many per-row integrals
    /// had a cut and how many sections took each form.
    fn reference(
        m: &mut [Vec<Complex64>],
        graph: &SectionGraph,
        segs: &[Segment],
        sources: &[CornerSource],
        k: f64,
        refs: &[(f64, [f64; 3])],
    ) -> (usize, usize, usize) {
        let (mut cut, mut running, mut per_row) = (0, 0, 0);
        for (j, sec) in graph.sections.iter().enumerate() {
            let ((s0, p0), tan) = (refs[j], sec.tangent);
            // A piece of the section itself, known by where it lies: an image lies elsewhere.
            let in_section = |s: &Segment| {
                sec.segs
                    .iter()
                    .any(|&g| (segs[g].start, segs[g].end) == (s.start, s.end))
            };
            // A cut the per-row form keeps (inside a row's interval, more than a
            // radius from its ends), on any section: a break the running form
            // dropped would show there too.
            for src in sources {
                if crate::corner::parallel(tan, &src.seg, crate::corner::ONE_DIRECTION)
                    || in_section(&src.seg)
                {
                    continue;
                }
                for b in crate::corner::source_breaks(s0, p0, tan, &src.seg, 0.1 * sec.length)
                    .into_iter()
                    .flatten()
                {
                    let a = src.seg.radius;
                    cut += sec
                        .s_mid
                        .iter()
                        .filter(|&&sm| b > s0.min(sm) + a && b < s0.max(sm) - a)
                        .count();
                }
            }
            let r0 = segs[sec.segs[0]].radius;
            if sec.segs.iter().all(|&g| segs[g].radius == r0) {
                running += 1;
                let frame = section_frame(sec, refs[j]);
                let targets: Vec<f64> = sec.s_mid.iter().map(|&sm| frame.dir * (sm - s0)).collect();
                for src in sources {
                    if crate::corner::parallel(tan, &src.seg, crate::corner::ONE_DIRECTION)
                        || in_section(&src.seg)
                    {
                        continue;
                    }
                    let cs = crate::corner::running_cs(&frame, &src.seg, k, r0, &targets);
                    for (i, (&t, pair)) in targets.iter().zip(cs).enumerate() {
                        let v = crate::corner::cos_kernel(frame.dir, t, pair, k);
                        m[sec.segs[i]][src.col] += v * src.weight * sec.signs[i];
                    }
                }
                continue;
            }
            per_row += 1;
            let at_s = |s: f64| {
                [
                    p0[0] + (s - s0) * tan[0],
                    p0[1] + (s - s0) * tan[1],
                    p0[2] + (s - s0) * tan[2],
                ]
            };
            for src in sources {
                if crate::corner::parallel(tan, &src.seg, crate::corner::ONE_DIRECTION)
                    || in_section(&src.seg)
                {
                    continue;
                }
                let breaks: Vec<f64> =
                    crate::corner::source_breaks(s0, p0, tan, &src.seg, 0.1 * sec.length)
                        .into_iter()
                        .flatten()
                        .collect();
                for (i, &r) in sec.segs.iter().enumerate() {
                    let sm = sec.s_mid[i];
                    let obs_radius = segs[r].radius;
                    let v = crate::corner::graded_breaks(s0, sm, src.seg.radius, &breaks, |s| {
                        crate::corner::f_n(at_s(s), tan, &src.seg, k, obs_radius)
                            * (k * (sm - s)).cos()
                    });
                    m[r][src.col] += v * src.weight * sec.signs[i];
                }
            }
        }
        (cut, running, per_row)
    }

    /// A start matrix with signed zeros and distinct values, so a lost, doubled
    /// or reordered addition shows in the bits.
    fn start(n: usize, cols: usize) -> Vec<Vec<Complex64>> {
        (0..n)
            .map(|r| {
                (0..cols)
                    .map(|c| match (r + 2 * c) % 4 {
                        0 => Complex64::new(0.0, -0.0),
                        1 => Complex64::new(-0.0, 0.0),
                        _ => Complex64::new(1.0 / (1 + r + c) as f64, -((r * c) as f64).sqrt()),
                    })
                    .collect()
            })
            .collect()
    }

    fn bits(m: &[Vec<Complex64>]) -> Vec<(u64, u64)> {
        m.iter()
            .flatten()
            .map(|z| (z.re.to_bits(), z.im.to_bits()))
            .collect()
    }

    fn refs(graph: &SectionGraph) -> Vec<(f64, [f64; 3])> {
        graph
            .sections
            .iter()
            .map(|s| {
                if graph.nodes[s.start_node].ends.len() < 2 {
                    (s.length, graph.nodes[s.end_node].point)
                } else {
                    (0.0, graph.nodes[s.start_node].point)
                }
            })
            .collect()
    }

    /// FND-413, FND-456: the graph route's corner term, serially and across
    /// the pool, in one batch of sources and in batches of one and two, is the
    /// section → source → row loop's, bit for bit: the running table on every
    /// one-radius section, the per-row form on the others (two radii 5e-7
    /// apart, inside the junction tolerance, are one section).
    #[test]
    fn add_corner_terms_is_the_serial_loop_on_one_thread_and_on_all() {
        let k = 2.0 * std::f64::consts::PI * F_HZ / crate::constants::C0;
        let (mut cut, mut shared, mut junctions, mut running, mut per_row) = (0, 0, 0, 0, 0);
        for deck_str in DECKS.iter().chain(&STEPPED) {
            let deck = nec_parser::parse(deck_str).expect("deck parses").deck;
            let segs = build_geometry(&deck).expect("geometry");
            let ground = ground_model_from_deck(&deck);
            let sources = corner_sources(&segs, &ground, F_HZ);
            let graph = build_section_graph(&segs).expect("a section graph");
            junctions += graph.nodes.iter().filter(|nd| nd.ends.len() > 2).count();
            let n = segs.len();
            let cols = n + 2 * graph.sections.len();
            let refs = refs(&graph);
            let mut want = start(n, cols);
            let (c, r, p) = reference(&mut want, &graph, &segs, &sources, k, &refs);
            (cut, running, per_row) = (cut + c, running + r, per_row + p);
            let mut cols_per_row = vec![0usize; n];
            for src in &sources {
                cols_per_row[src.col] += 1;
            }
            shared += cols_per_row.iter().filter(|&&c| c > 1).count();
            let at = locate(&graph, n);
            for par_min in [usize::MAX, 0] {
                for batch in [None, Some(1), Some(2)] {
                    let mut got = start(n, cols);
                    add_corner_terms(
                        &mut got, &at, &graph, &segs, &sources, k, &refs, par_min, batch,
                    );
                    assert!(
                        bits(&got) == bits(&want),
                        "par_min {par_min}, batch {batch:?}"
                    );
                }
            }
        }
        assert!(junctions >= 3, "{junctions} junctions");
        assert!(cut > 0, "no per-row integral had a cut");
        assert!(shared > 0, "no column had two sources");
        assert!(running > 6, "{running} sections took the running form");
        assert!(per_row >= 1, "{per_row} sections took the per-row form");
    }

    /// T1 of FND-515 on the graph, on `hallen_curved_tests`' random curves meeting at a
    /// junction: every chain between two real nodes is cut by the rule, both nodes of every
    /// section lie on its frame's line, and no piece of a section acts on it, at its rows
    /// or at its far node. Its ground image does.
    #[test]
    fn t1_a_curved_arms_sections_meet_their_nodes_and_leave_themselves_out() {
        use crate::hallen_session::curved_tests as curve;
        let k = 2.0 * std::f64::consts::PI * curve::F_HZ / crate::constants::C0;
        let mut seen = curve::Seen::default();
        let (mut turned_frames, mut own_off_frame, mut acting) = (0, 0, 0);
        for seed in 0..5 {
            let segs = curve::random_star(seed);
            let graph = build_section_graph(&segs).expect("a graph");
            assert!(graph.nodes.iter().any(|nd| nd.ends.len() == 3));
            assert_eq!(
                graph.sections.iter().map(|s| s.segs.len()).sum::<usize>(),
                segs.len()
            );
            // Each arm from its free end to the junction, or the other way.
            let into = |j: usize| -> Option<usize> {
                let nd = &graph.nodes[graph.sections[j].start_node];
                let other = nd.ends.iter().find(|e| e.0 != j)?;
                (nd.ends.len() == 2 && other.1).then_some(other.0)
            };
            let mut next = vec![None; graph.sections.len()];
            for j in 0..graph.sections.len() {
                if let Some(i) = into(j) {
                    next[i] = Some(j);
                }
            }
            for j0 in (0..graph.sections.len()).filter(|&j| into(j).is_none()) {
                let (mut t, mut starts, mut at) = (Vec::new(), vec![0], Some(j0));
                while let Some(j) = at {
                    let sec = &graph.sections[j];
                    let dirs = sec.segs.iter().zip(&sec.signs);
                    t.extend(dirs.map(|(&m, s)| segs[m].direction.map(|x| x * s)));
                    starts.push(t.len());
                    at = next[j];
                }
                curve::check_cuts(&t, &starts, HallenBasis::Pulse, &mut seen);
            }
            for sec in &graph.sections {
                let ends = [sec.start_node, sec.end_node].map(|n| graph.nodes[n].point);
                for q in ends {
                    let off = curve::off_line(q, ends[0], sec.tangent);
                    assert!(off <= 1e-4 * 0.001, "seed {seed}: {off:e} m off");
                }
                let first = segs[sec.segs[0]].direction.map(|x| x * sec.signs[0]);
                turned_frames += usize::from(sec.tangent != first);
                own_off_frame += sec
                    .segs
                    .iter()
                    .filter(|&&m| {
                        !crate::corner::parallel(
                            sec.tangent,
                            &segs[m],
                            crate::corner::ONE_DIRECTION,
                        )
                    })
                    .count();
            }
            let (n, refs) = (segs.len(), refs(&graph));
            let at = locate(&graph, n);
            let grounds = [
                crate::GroundModel::FreeSpace,
                crate::GroundModel::PerfectConductor,
            ];
            // The image only once: it doubles the work and shares the code.
            for ground in &grounds[..if seed == 0 { 2 } else { 1 }] {
                let image = *ground != crate::GroundModel::FreeSpace;
                let sources = corner_sources(&segs, ground, curve::F_HZ);
                let mut m = vec![vec![Complex64::new(0.0, 0.0); n]; n];
                add_corner_terms(&mut m, &at, &graph, &segs, &sources, k, &refs, 0, None);
                let mut own = 0;
                for (r, row) in m.iter().enumerate() {
                    for (c, v) in row.iter().enumerate().filter(|e| e.1.norm() > 0.0) {
                        own += usize::from(at[r].0 == at[c].0);
                        acting += 1;
                        assert!(
                            image || at[r].0 != at[c].0,
                            "seed {seed}: piece {c} on row {r}, {v}"
                        );
                    }
                }
                assert_eq!(own > 0, image, "own pieces act through their images only");
                for (j, pairs) in far_pairs(&graph, &segs, &sources, k, &refs)
                    .iter()
                    .enumerate()
                {
                    for (src, pair) in sources.iter().zip(pairs) {
                        if at[src.col].0 == j && !src.image {
                            assert!(
                                pair.is_none(),
                                "seed {seed}: piece {} at a far node",
                                src.col
                            );
                        }
                    }
                }
            }
        }
        println!("{seen:?}, frames turned {turned_frames}, own pieces off their frame {own_off_frame}, {acting} entries");
        assert!(seen.bends > 20 && seen.anchored > 20 && seen.joined >= 15);
        assert!(turned_frames > 20 && own_off_frame >= 15 && acting > 10_000);
    }

    /// FND-413: a segment listed in two sections is refused, not half-formed.
    #[test]
    fn a_segment_in_two_sections_is_refused() {
        let deck = nec_parser::parse(DECKS[2]).expect("deck parses").deck;
        let segs = build_geometry(&deck).expect("geometry");
        let ground = ground_model_from_deck(&deck);
        let sources = corner_sources(&segs, &ground, F_HZ);
        let z = crate::matrix::assemble_z_matrix_with_ground(&segs, F_HZ, &ground);
        let k = 2.0 * std::f64::consts::PI * F_HZ / crate::constants::C0;
        let gaps = NodeGaps::new(&segs, vec![0], &[]);
        let graph = build_section_graph(&segs).expect("a section graph");
        assert!(GraphSystem::build(&z, &segs, &graph, &sources, k, &gaps).is_ok());
        let mut twice = graph.clone();
        let (seg, sign, s_mid) = (
            twice.sections[0].segs[0],
            twice.sections[0].signs[0],
            twice.sections[0].s_mid[0],
        );
        twice.sections[1].segs.push(seg);
        twice.sections[1].signs.push(sign);
        twice.sections[1].s_mid.push(s_mid);
        assert!(GraphSystem::build(&z, &segs, &twice, &sources, k, &gaps).is_err());
    }

    /// FND-535: a segment tilted beside a joint is a section by itself, which the graph
    /// system refuses by name. The deck builder made it where it closed a gap, until it laid
    /// the wire straight (FND-536); made by hand here, `tilt` off one side of the crossing.
    #[test]
    fn a_section_of_one_segment_is_refused_and_named() {
        let build = |tilt: f64| {
            let deck = nec_parser::parse(
                "GW 1 20 -5 0 0 5 0 0 0.001\nGW 2 20 0 -5 0 0 5 0 0.001\nGE 0\n\
                 EX 0 1 3 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n",
            )
            .expect("deck parses")
            .deck;
            let mut segs = build_geometry(&deck).expect("geometry");
            for s in segs.iter_mut().filter(|s| s.tag == 2) {
                for p in [&mut s.start, &mut s.end] {
                    p[2] = if p[1].abs() < 1e-9 { 0.0 } else { tilt };
                }
                s.rederive_from_ends();
            }
            let ground = ground_model_from_deck(&deck);
            let sources = corner_sources(&segs, &ground, F_HZ);
            let z = crate::matrix::assemble_z_matrix_with_ground(&segs, F_HZ, &ground);
            let k = 2.0 * std::f64::consts::PI * F_HZ / crate::constants::C0;
            let gaps = NodeGaps::new(&segs, vec![8], &[]);
            let graph = build_section_graph(&segs).expect("a section graph");
            GraphSystem::build(&z, &segs, &graph, &sources, k, &gaps).err()
        };
        assert_eq!(build(0.0), None);
        assert_eq!(
            build(2e-4),
            Some(SolveError::OnePieceSection { tag: 2, seg: 10 })
        );
    }

    /// FND-504: a matrix tagged for the linear basis is refused by the graph
    /// system, which is built for the pulse basis.
    #[test]
    fn a_linear_basis_matrix_is_refused_by_the_graph_system() {
        let deck = nec_parser::parse(DECKS[2]).expect("deck parses").deck;
        let segs = build_geometry(&deck).expect("geometry");
        let ground = ground_model_from_deck(&deck);
        let sources = corner_sources(&segs, &ground, F_HZ);
        let z = crate::matrix::assemble_z_matrix_with_ground(&segs, F_HZ, &ground)
            .retagged(crate::HallenBasis::Linear);
        let k = 2.0 * std::f64::consts::PI * F_HZ / crate::constants::C0;
        let gaps = NodeGaps::new(&segs, vec![0], &[]);
        let graph = build_section_graph(&segs).expect("a section graph");
        assert_eq!(
            GraphSystem::build(&z, &segs, &graph, &sources, k, &gaps).err(),
            Some(SolveError::BasisMismatch {
                matrix: crate::HallenBasis::Linear,
                solver: crate::HallenBasis::Pulse,
            })
        );
    }
}
