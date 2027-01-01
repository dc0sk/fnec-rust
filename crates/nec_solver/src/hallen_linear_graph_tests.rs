// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The linear basis on a graph of sections (PR 9h, FND-504/505): the exact tests of PR 9f's
//! trial, now of the product's [`GraphLinear`], and those the review of the product design
//! added. The antennas' distances to nec2c's limits are `apps/nec-cli/tests/hallen_dev.rs`'s.
//!
//! - **G1** a bent chain through the graph is the path route's system;
//! - **G2** a homogeneous solution added to a section's source term moves no current;
//! - **G3** the spelling of the cards moves nothing;
//! - **G4** the current law at every node, read from the pieces;
//! - **G5** the mirror symmetry of a cross;
//! - **G6** the elements at the nodes against quadrature;
//! - **G7** a loaded solve is the two-port of two unloaded ones;
//! - **zero drive** a gap beyond either end of a section drives nothing, which sees the sign
//!   of the slope that G2 to G7 do not;
//! - **A11** the radius step against first-order theory.
//!
//! Every deck passes the content guard in [`Deck::segments`], the only way to segments. The
//! T-shaped deck DJ-t is assembled only: a T is P9J's.

use super::super::{Excitation, PathLinear, SectionFrame};
use super::*;
use crate::factored::FactoredSquare;
use crate::hallen_session::linear_port_tests::{solve, Solved};
use crate::linear::HomogeneousSpan;
use crate::planewave::IncidentField;
use crate::section_graph::{section_graph, Node};
use crate::HallenBasis;

const F: f64 = 14e6;
const ONE: Complex64 = Complex64::new(1.0, 0.0);

/// The path route's floors in G2 to G6 (G5's is set for the cross itself, 2.7e-14 since
/// FND-547, whose end terms at its centre add up from four pieces; the path's was 1.6e-15), of the largest
/// current (G2, G4, G5), of `|Z|` (G3) and of a row's largest entry (G6: elements, then the
/// transverse term). The graph's bound is ten times
/// its floor. Measured in PR 9f's trial and committed there before any junction was solved;
/// G6's are FND-524's, whose mean round the wire is chosen for 1e-10 ([`crate::ring`]).
const FLOOR_G2: f64 = 2.481e-14;
const FLOOR_G3: f64 = 4.028e-13;
const FLOOR_G4: f64 = 1.208e-16;
const FLOOR_G5: f64 = 1.0e-14;
const FLOOR_G6: [f64; 2] = [1.0e-12, 1.2e-11];

fn k0() -> f64 {
    2.0 * std::f64::consts::PI * F / C0
}

// ---------------------------------------------------------------- decks

/// One `GW` card.
#[derive(Clone, Debug)]
struct Card {
    tag: u32,
    n: u32,
    a: [f64; 3],
    b: [f64; 3],
    radius: f64,
}

/// Cards at 14 MHz with unit gaps at `(tag, segment)`, in free space unless `ground` says
/// otherwise.
#[derive(Clone, Debug)]
struct Deck {
    name: &'static str,
    cards: Vec<Card>,
    gaps: Vec<(u32, u32)>,
    /// The `GE` and `GN` cards.
    ground: &'static str,
}

const FREE: &str = "GE 0\n";
const PERFECT: &str = "GE 0\nGN 1\n";
const FINITE: &str = "GE 0\nGN 2 0 0 0 13 0.005\n";
/// Perfect ground, with wires standing on it.
const CONTACT: &str = "GE 1\nGN 1\n";

impl Deck {
    fn new(name: &'static str, cards: &[(u32, [f64; 3], [f64; 3])], gaps: &[(u32, u32)]) -> Self {
        let card = |(i, &(n, a, b)): (usize, &(u32, [f64; 3], [f64; 3]))| Card {
            tag: u32::try_from(i + 1).expect("few cards"),
            n,
            a,
            b,
            radius: 1e-3,
        };
        Self {
            name,
            cards: cards.iter().enumerate().map(card).collect(),
            gaps: gaps.to_vec(),
            ground: FREE,
        }
    }

    fn on(mut self, ground: &'static str) -> Self {
        self.ground = ground;
        self
    }

    fn fed(mut self, gaps: &[(u32, u32)]) -> Self {
        self.gaps = gaps.to_vec();
        self
    }

    /// Every segment in `m` (odd), each gap in the middle one of its own.
    fn refined(&self, m: u32) -> Self {
        let mut d = self.clone();
        d.cards.iter_mut().for_each(|c| c.n *= m);
        d.gaps
            .iter_mut()
            .for_each(|g| g.1 = (g.1 - 1) * m + m.div_ceil(2));
        d
    }

    /// Card `i` written from its other end, its gaps staying where they are.
    fn reversed(&self, i: usize) -> Self {
        let mut d = self.clone();
        let c = &mut d.cards[i];
        std::mem::swap(&mut c.a, &mut c.b);
        let (tag, n) = (c.tag, c.n);
        d.gaps
            .iter_mut()
            .filter(|g| g.0 == tag)
            .for_each(|g| g.1 = n + 1 - g.1);
        d
    }

    /// The cards rotated by one, and the cards in reverse order.
    fn reordered(&self) -> [Self; 2] {
        let (mut r, mut b) = (self.clone(), self.clone());
        r.cards.rotate_left(1);
        b.cards.reverse();
        [r, b]
    }

    /// The deck's text, its excitation the unit gaps or `ex` in their place, after `extra`.
    fn text(&self, extra: &str, ex: Option<&str>) -> String {
        let mut text = String::from("CE\n");
        for c in &self.cards {
            let [p, q] = [c.a, c.b].map(|x| format!("{} {} {}", x[0], x[1], x[2]));
            text += &format!("GW {} {} {p} {q} {}\n", c.tag, c.n, c.radius);
        }
        text += &format!("{}{extra}", self.ground);
        let gap = |(tag, seg): &(u32, u32)| format!("EX 0 {tag} {seg} 0 1 0\n");
        text += &ex.map_or_else(|| self.gaps.iter().map(gap).collect(), String::from);
        text + "FR 0 1 0 0 14 0\nEN\n"
    }

    /// The ground the deck's cards give.
    fn model(&self) -> GroundModel {
        ground_of(&guarded(&self.text("", None)).0)
    }

    /// The segments of the deck, past the content guard.
    fn segments(&self) -> Vec<Segment> {
        guarded(&self.text("", None)).1
    }

    fn feeds(&self, segs: &[Segment]) -> Vec<usize> {
        self.gaps
            .iter()
            .map(|&(t, s)| crate::find_deck_segment(segs, t, s).expect("a deck segment"))
            .collect()
    }
}

fn ground_of(deck: &nec_model::deck::NecDeck) -> GroundModel {
    crate::ground_model_from_deck(deck)
}

/// The deck of `text` and its segments, past the content guard.
fn guarded(text: &str) -> (nec_model::deck::NecDeck, Vec<Segment>) {
    let deck = nec_parser::parse(text).expect("parses").deck;
    let segs = crate::build_geometry(&deck).expect("geometry");
    crate::f15_like::assert_not_family_like(&deck, &segs, &ground_of(&deck), F);
    (deck, segs)
}

const Q: f64 = 5.353_436_8;

fn dr_a() -> Deck {
    Deck::new(
        "DR-a",
        &[
            (14, [0.0, 0.0, -Q], [0.0, 0.0, 1.784_478_9]),
            (7, [0.0, 0.0, 1.784_478_9], [2.047_070_1, 0.0, 4.707_998_1]),
        ],
        &[(1, 11)],
    )
}

/// The identities' bent deck: two bends, out of plane, its middle card backwards
/// (`hallen_session::linear_port_tests::identity_gws`).
fn bent3() -> Deck {
    let segs = |t: &str| -> Vec<f64> {
        t.split_whitespace()
            .map(|x| x.parse().expect("a number"))
            .collect()
    };
    let gws = crate::hallen_session::linear_port_tests::identity_gws();
    let cards = gws.lines().map(|l| {
        let v = segs(l.strip_prefix("GW").expect("a GW card"));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Card {
            tag: v[0] as u32,
            n: v[1] as u32,
            a: [v[2], v[3], v[4]],
            b: [v[5], v[6], v[7]],
            radius: v[8],
        }
    });
    Deck {
        name: "bent3",
        cards: cards.collect(),
        gaps: vec![(1, 6)],
        ground: FREE,
    }
}

fn straight() -> Deck {
    Deck::new("wire", &[(21, [0.0, 0.0, -Q], [0.0, 0.0, Q])], &[(1, 11)])
}

/// Three arms of 0.25 λ at 120°.
fn dj_a() -> Deck {
    let (x, z) = (4.636_212_3, 2.676_718_4);
    let o = [0.0; 3];
    Deck::new(
        "DJ-a",
        &[
            (6, [0.0, 0.0, -Q], o),
            (6, o, [x, 0.0, z]),
            (6, o, [-x, 0.0, z]),
        ],
        &[(1, 6)],
    )
}

fn dj_b() -> Deck {
    let mut d = dj_a().fed(&[(1, 4)]);
    d.name = "DJ-b";
    d
}

/// A planar cross of arms `l` metres and `n` segments.
fn cross(name: &'static str, l: f64, n: u32, gaps: &[(u32, u32)]) -> Deck {
    let o = [0.0; 3];
    Deck::new(
        name,
        &[
            (n, [0.0, 0.0, -l], o),
            (n, o, [0.0, l, 0.0]),
            (n, o, [0.0, 0.0, l]),
            (n, o, [0.0, -l, 0.0]),
        ],
        gaps,
    )
}

fn dj_x() -> Deck {
    cross("DJ-x", Q, 6, &[(1, 4)])
}

/// G5's cross, arms of 0.17 λ, and the straight wire of its two driven arms.
fn g5_cross() -> Deck {
    cross("G5 cross", 0.17 * C0 / F, 4, &[(1, 3), (3, 2)])
}

fn g5_wire() -> Deck {
    let mut d = g5_cross();
    d.name = "G5 wire";
    d.cards.retain(|c| c.tag % 2 == 1);
    d
}

/// Collinear arms of 0.35 and 0.15 λ and a square stub of 0.20 λ: assembled, not solved.
fn dj_t() -> Deck {
    let l = C0 / F;
    let o = [0.0; 3];
    Deck::new(
        "DJ-t",
        &[
            (8, [0.0, 0.0, -0.35 * l], o),
            (4, o, [0.0, 0.0, 0.15 * l]),
            (5, o, [0.20 * l, 0.0, 0.0]),
        ],
        &[(1, 5)],
    )
}

/// A half-wave wire of 1 mm for its first third and 2 mm after it, fed at the centre.
fn ds() -> Deck {
    let c = -Q + 2.0 * Q / 3.0;
    let mut d = Deck::new(
        "DS",
        &[
            (7, [0.0, 0.0, -Q], [0.0, 0.0, c]),
            (14, [0.0, 0.0, c], [0.0, 0.0, Q]),
        ],
        &[(2, 4)],
    );
    d.cards[1].radius = 2e-3;
    d
}

fn dq_r() -> Deck {
    let (w, h) = (4.282_749_4, 6.852_399_0);
    let p = [[0.0; 3], [w, 0.0, 0.0], [w, 0.0, h], [0.0, 0.0, h]];
    Deck::new(
        "DQ-r",
        &[
            (5, p[0], p[1]),
            (8, p[1], p[2]),
            (5, p[2], p[3]),
            (8, p[3], p[0]),
        ],
        &[(1, 3)],
    )
}

fn dq() -> Deck {
    let p = [[0.0; 3], [Q, 0.0, 0.0], [Q, 0.0, Q], [0.0, 0.0, Q]];
    Deck::new(
        "DQ",
        &[
            (7, p[0], p[1]),
            (7, p[1], p[2]),
            (7, p[2], p[3]),
            (7, p[3], p[0]),
        ],
        &[(1, 4)],
    )
}

fn dj_p() -> Deck {
    let o = [0.0; 3];
    let (r, z, x, y) = (5.046_371_6, 1.787_013_9, 2.523_185_8, 4.370_286_0);
    Deck::new(
        "DJ-p",
        &[
            (6, [0.0, 0.0, -Q], o),
            (6, o, [r, 0.0, z]),
            (6, o, [-x, y, z]),
            (6, o, [-x, -y, z]),
        ],
        &[(1, 6)],
    )
}

fn dj_q() -> Deck {
    let mut d = dj_p().fed(&[(1, 4)]);
    d.name = "DJ-q";
    d
}

fn dj_n() -> Deck {
    let o = [0.0; 3];
    Deck::new(
        "DJ-n",
        &[
            (6, [0.855_245_4, 0.0, -4.850_337_5], o),
            (6, o, [4.120_814_0, 1.499_853_6, 3.070_605_2]),
            (6, o, [-4.923_999_0, 1.792_189_1, 2.443_456_9]),
        ],
        &[(1, 4)],
    )
}

/// Two Y nodes joined by a bar of `b` metres in `n` segments.
fn double_y(b: f64, n: u32) -> Deck {
    let l = C0 / F;
    let (lo, up) = (0.25 * l, 0.20 * l);
    let (s, c) = 60f64.to_radians().sin_cos();
    let (o, t) = ([0.0; 3], [0.0, 0.0, b]);
    Deck::new(
        "double Y",
        &[
            (6, [lo * s, 0.0, -lo * c], o),
            (6, [-lo * s, 0.0, -lo * c], o),
            (n, o, t),
            (5, t, [up * s, 0.0, b + up * c]),
            (5, t, [-up * s, 0.0, b + up * c]),
        ],
        &[(1, 4)],
    )
}

/// PR 8's development antenna of high impedance, bent once.
fn dl_a() -> Deck {
    Deck::new(
        "DL-a",
        &[
            (21, [0.0, 0.0, -8.993_773_7], [0.0; 3]),
            (14, [0.0; 3], [3.439_077_8, 0.0, 4.911_512_1]),
        ],
        &[(1, 11)],
    )
}

/// Cuts the straight run `x` before its piece `i`: an artificial node. Its index.
fn cut(graph: &mut SectionGraph, segs: &[Segment], x: usize, i: usize) -> usize {
    let new = graph.sections.len();
    let node = graph.nodes.len();
    let s = &mut graph.sections[x];
    let at = s.s_mid[i] - segs[s.segs[i]].length / 2.0;
    let first = &segs[s.segs[i]];
    let point = if s.signs[i] > 0.0 {
        first.start
    } else {
        first.end
    };
    let second = Section {
        segs: s.segs.split_off(i),
        signs: s.signs.split_off(i),
        s_mid: s.s_mid.split_off(i).iter().map(|m| m - at).collect(),
        length: s.length - at,
        tangent: s.tangent,
        start_node: node,
        end_node: s.end_node,
    };
    (s.length, s.end_node) = (at, node);
    for e in &mut graph.nodes[second.end_node].ends {
        if *e == (x, true) {
            *e = (new, true);
        }
    }
    graph.nodes.push(Node {
        point,
        ends: vec![(x, true), (new, false)],
    });
    graph.sections.push(second);
    node
}

/// A repeatable source of numbers in [−1, 1).
struct Lcg(u64);

impl Lcg {
    #[allow(clippy::cast_precision_loss)]
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 12) as f64 / (1u64 << 51) as f64 - 1.0
    }

    fn pair(&mut self) -> Complex64 {
        Complex64::new(self.next(), self.next())
    }
}

/// A homogeneous solution per section, as large as a unit gap's source term.
fn gauge(sections: usize, seed: u64) -> Vec<[Complex64; 2]> {
    let scale =
        crate::excitation::path_gap_entry(1.0, std::f64::consts::FRAC_PI_2, ONE, 1.0).norm();
    let mut r = Lcg(seed);
    (0..sections)
        .map(|_| [r.pair() * scale, r.pair() * scale])
        .collect()
}

// ---------------------------------------------------------------- two systems, one solver

/// A deck's graph route.
struct Graph {
    segs: &'static [Segment],
    route: GraphLinear<'static>,
    graph: SectionGraph,
    kinds: Vec<NodeKind>,
}

/// The segments for as long as the test program runs: a route borrows them.
fn kept(segs: Vec<Segment>) -> &'static [Segment] {
    Box::leak(segs.into_boxed_slice())
}

impl Graph {
    fn new(d: &Deck) -> Self {
        Self::loaded(d, &[])
    }

    /// With series loads `(segment, ohm)`.
    fn loaded(d: &Deck, loads: &[(usize, Complex64)]) -> Self {
        let segs = kept(d.segments());
        let graph = section_graph(segs).expect("sections of two pieces");
        let kinds = node_kinds(segs, &graph, &d.model());
        let mut diagonal = vec![ZERO; segs.len()];
        loads.iter().for_each(|&(p, z)| diagonal[p] = z);
        Self {
            segs,
            route: GraphLinear::new(segs, &graph, &d.model(), F, &diagonal),
            graph,
            kinds,
        }
    }

    /// With a node made before piece `i` of section 0 — or, where `i` is `None`, the one
    /// node of two ends — closed although it needs no closing.
    fn forced(d: &Deck, i: Option<usize>) -> Self {
        let segs = kept(d.segments());
        let mut graph = section_graph(segs).expect("sections of two pieces");
        let node = match i {
            Some(i) => cut(&mut graph, segs, 0, i),
            None => graph
                .nodes
                .iter()
                .position(|n| n.ends.len() == 2)
                .expect("a bend"),
        };
        let mut kinds = node_kinds(segs, &graph, &d.model());
        kinds[node] = NodeKind::Closed;
        Self {
            segs,
            route: GraphLinear::with_kinds(segs, &graph, &kinds, &d.model(), F, &[]),
            graph,
            kinds,
        }
    }

    fn system(&self) -> System {
        System {
            segs: self.segs,
            cols: self.route.cols.clone(),
            m: self.route.system(&self.route.matrix()).expect("a system"),
        }
    }

    /// The right side for `gaps`, a homogeneous solution `(c, d)` added to the source term
    /// of each section.
    fn right_side<'e>(
        &self,
        drive: impl Into<Excitation<'e>>,
        gauge: &[[Complex64; 2]],
    ) -> Vec<Complex64> {
        let r = &self.route;
        let added = |at: &Site, take: Take| {
            let s = match take {
                Take::Value => at.s,
                Take::Slope => at.s + std::f64::consts::FRAC_PI_2 / r.k,
            };
            let (sin, cos) = (r.k * s).sin_cos();
            gauge
                .get(at.section)
                .map_or(ZERO, |[c, d]| at.sign * (c * cos + d * sin))
        };
        let mids = r.midpoints.iter().map(|at| added(at, Take::Value));
        let nodes = r.rows.iter().map(|row| {
            row.sources
                .iter()
                .map(|(at, take, f)| added(at, *take) * *f)
                .sum::<Complex64>()
        });
        let y = r.right_side(drive.into());
        y.iter()
            .zip(mids.chain(nodes))
            .map(|(a, b)| a + b)
            .collect()
    }
}

/// What the tests ask of a system, the path route's or the graph's.
struct System {
    segs: &'static [Segment],
    cols: Vec<HatColumn>,
    m: Vec<Vec<Complex64>>,
}

impl System {
    /// The solution by the product's elimination.
    fn solve(&self, y: &[Complex64]) -> Vec<Complex64> {
        let factors = FactoredSquare::new(self.m.clone()).expect("factors");
        factors.solve(y).expect("solves")
    }

    /// The current at `u` ∈ [−1, 1] along piece `p`, in its own sense, by interpolation.
    fn current(&self, x: &[Complex64], p: usize, u: f64) -> Complex64 {
        self.cols
            .iter()
            .zip(x)
            .filter_map(|(c, i)| c.iter().find(|e| e.0 == p).map(|e| (e.1, i)))
            .map(|(w, i)| {
                let end = if u < 0.0 { w[0] } else { w[2] };
                i * (w[1] + (end - w[1]) * u.abs())
            })
            .sum()
    }
}

fn path_route(d: &Deck) -> PathLinear<'static> {
    PathLinear::new(kept(d.segments()), &d.model(), F, &[]).expect("open chains")
}

/// The path route's system, square, to be solved as the graph's is.
fn path_system(p: &PathLinear, loads: &[Complex64]) -> System {
    let mut z = p.matrix();
    crate::stamps::stamp_hallen_load_columns(&mut z, &p.segs, F, loads, Some(p.paths()));
    let n = p.segs.len();
    let sections = p.section_of.iter().max().expect("a piece") + 1;
    let v = p.midpoint_vectors(&[(0, ONE)]);
    let mut m = vec![vec![ZERO; n + 2 * sections]; n];
    for (i, row) in m.iter_mut().enumerate() {
        (0..n).for_each(|j| row[j] = z.get(i, j));
        row[n + p.section_of[i]] = Complex64::new(-v.cos_vec[i], 0.0);
        row[n + sections + p.section_of[i]] = Complex64::new(-v.sin_vec[i], 0.0);
    }
    for &(i, j, q) in p.corner() {
        m[i][j] += q;
    }
    for x in p.extra_rows(&[(0, ONE)]) {
        let mut row = x.row.clone();
        row.resize(n + 2 * sections, ZERO);
        for (g, cos, sin) in x.terms {
            row[n + g] -= cos;
            row[n + sections + g] -= sin;
        }
        m.push(row);
    }
    System {
        segs: kept(p.segs.to_vec()),
        cols: p.cols.clone(),
        m,
    }
}

fn unit(feeds: &[usize]) -> Vec<(usize, Complex64)> {
    feeds.iter().map(|&f| (f, ONE)).collect()
}

/// The solution of a deck on the graph, its system, and Z at the first gap.
fn solved(d: &Deck) -> (System, Vec<Complex64>, Complex64) {
    let g = Graph::new(d);
    solve_graph(&g, &unit(&d.feeds(g.segs)))
}

fn solve_graph(g: &Graph, gaps: &[(usize, Complex64)]) -> (System, Vec<Complex64>, Complex64) {
    let sys = g.system();
    let x = sys.solve(&g.route.right_side(gaps.into()));
    let z = ONE / x[gaps[0].0];
    (sys, x, z)
}

fn impedance(d: &Deck) -> Complex64 {
    solved(d).2
}

/// Z on the path route, by the same elimination.
fn path_impedance(d: &Deck) -> Complex64 {
    let p = path_route(d);
    let gaps = unit(&d.feeds(&p.segs));
    let mut y = p.midpoint_vectors(&gaps).rhs;
    y.extend(p.extra_rows(&gaps).iter().map(|x| x.rhs));
    ONE / path_system(&p, &[]).solve(&y)[gaps[0].0]
}

fn largest(x: &[Complex64]) -> f64 {
    x.iter().fold(0.0, |t: f64, v| t.max(v.norm()))
}

/// The largest difference of two current lists, of the largest of the second.
fn apart(a: &[Complex64], b: &[Complex64]) -> f64 {
    let d: Vec<Complex64> = a.iter().zip(b).map(|(p, q)| p - q).collect();
    largest(&d) / largest(b)
}

/// Holds a value to its bound and keeps what does not fit.
fn hold(red: &mut Vec<String>, what: &str, value: f64, bound: f64) {
    let fits = value <= bound;
    println!(
        "{what}: {value:.3e} (bound {bound:.3e}){}",
        if fits { "" } else { "  RED" }
    );
    if !fits {
        red.push(format!("{what}: {value:.3e} above {bound:.3e}"));
    }
}

fn none(red: &[String]) {
    assert!(red.is_empty(), "{}", red.join("\n"));
}

/// The decks of the exact tests: nodes that are closed, then two loops.
fn exact_decks() -> [Deck; 6] {
    [dj_a(), dj_b(), dj_x(), ds(), dq_r(), dq()]
}

/// `of` on every exact deck at `meshes`, held to ten times `floor`.
fn check(id: &str, meshes: &[u32], floor: f64, of: impl Fn(&Deck) -> f64) {
    let mut red = Vec::new();
    for d in exact_decks() {
        for &m in meshes {
            let what = format!("{id} {} s{m}", d.name);
            hold(&mut red, &what, of(&d.refined(m)), 10.0 * floor);
        }
    }
    none(&red);
}

// ---------------------------------------------------------------- the exact tests

/// The four bent chains, with one and two bends, of the path route.
fn chains() -> [Deck; 4] {
    [dr_a(), dr_a().fed(&[(1, 14)]), dr_a().refined(3), bent3()]
}

/// G1, both systems solved by one elimination.
#[test]
fn g1_a_bent_chain_on_the_graph_is_the_path_route() {
    for d in chains() {
        let off = (impedance(&d) - path_impedance(&d)).norm();
        println!("G1 {} {:?}: {off:.2e} Ω", d.name, d.gaps);
        assert!(off < 1e-9, "{} {:?}: {off:e} Ω", d.name, d.gaps);
    }
}

/// R11: the path route as shipped against the graph route, 1.9e-10 Ω at most.
#[test]
fn the_shipped_path_solve_and_the_graph_route_agree() {
    for d in [dr_a(), dr_a().refined(3), dl_a(), dl_a().refined(3)] {
        let p = path_route(&d);
        let f = d.feeds(&p.segs)[0];
        let i = p.solve(&p.matrix(), &unit(&[f])).expect("solves").currents;
        let off = (ONE / i[f] - impedance(&d)).norm();
        println!("{} x{}: {off:.2e} Ω", d.name, d.cards[0].n);
        assert!(off < 1e-9, "{}: {off:e} Ω", d.name);
    }
}

/// The junctions', loops' and radius steps' Z, kept at full precision. They were the trial's
/// of PR 9f until FND-524's kernel, FND-529's current at the tips and FND-588's width of the
/// feed's gap moved them.
#[test]
fn the_product_gives_the_impedances_kept() {
    let want = [
        (dj_a(), 1, 46.705_327_665_210_51, 24.684_137_118_115_81),
        (dj_a(), 3, 46.905_747_314_161_72, 24.741_463_900_787_29),
        (dj_b(), 1, 71.746_989_843_955_43, 36.809_759_735_939_366),
        (dj_b(), 3, 72.121_292_197_795_98, 36.903_773_092_564_6),
        (dj_p(), 1, 37.309_577_763_769_5, 18.159_594_231_670_088),
        (dj_p(), 3, 37.468_493_369_514_86, 18.198_896_287_971_284),
        (dj_q(), 1, 56.730_373_591_271_68, 27.341_692_968_179_37),
        (dj_q(), 3, 57.020_221_968_432_18, 27.410_565_310_140_26),
        (dj_n(), 1, 70.207_015_074_885_69, -48.076_302_158_089_14),
        (dj_n(), 3, 70.496_646_556_980_5, -48.130_691_915_425_324),
        (dj_x(), 1, 47.309_857_736_347_25, -44.394_451_758_069_31),
        (dj_x(), 3, 47.489_647_018_769_69, -44.584_646_308_364_01),
        (ds(), 1, 78.250_295_513_649_96, 26.924_153_817_846_264),
        (ds(), 3, 78.401_142_468_111_46, 26.973_895_082_815_243),
        (dq_r(), 1, 67.463_065_108_839_84, -35.925_777_624_613_84),
        (dq_r(), 3, 67.671_220_502_730_76, -36.377_131_758_394_164),
        (dq(), 1, 108.734_667_495_714_59, -145.449_652_007_089_04),
        (dq(), 3, 108.979_864_031_195_67, -145.952_420_483_206_65),
    ];
    for (d, m, re, im) in want {
        let d = d.refined(m);
        // Through the route's own solve, matrix and all.
        let g = Graph::new(&d);
        let f = d.feeds(g.segs)[0];
        let r = g
            .route
            .solve(&g.route.matrix(), &unit(&[f]))
            .expect("solves");
        let got = ONE / r.currents[f];
        let off = (got - Complex64::new(re, im)).norm();
        println!("{} s{m}: {got:?}, {off:.1e} Ω off", d.name);
        assert!(off < 1e-9, "{} s{m}: {off:e} Ω", d.name);
    }
}

/// G2: how far a homogeneous solution added to the source term of every section moves the
/// currents, of the largest.
fn g2(d: &Deck) -> f64 {
    let g = Graph::new(d);
    let gaps = unit(&d.feeds(g.segs));
    let (sys, n) = (g.system(), g.route.cols.len());
    let still = sys.solve(&g.right_side(&gaps, &[]));
    (1..5)
        .map(|seed| {
            let y = g.right_side(&gaps, &gauge(g.graph.sections.len(), seed));
            apart(&sys.solve(&y)[..n], &still[..n])
        })
        .fold(0.0, f64::max)
}

#[test]
fn g2_a_homogeneous_solution_moves_no_current() {
    check("G2", &[1, 3, 9], FLOOR_G2, g2);
}

/// G3: how far reversing any card and re-ordering them moves Z, of its size.
#[test]
fn g3_reversed_and_reordered_cards_move_nothing() {
    check("G3", &[1, 3], FLOOR_G3, |d| {
        let z = impedance(d);
        let mut other: Vec<Deck> = (0..d.cards.len()).map(|i| d.reversed(i)).collect();
        other.extend(d.reordered());
        other
            .iter()
            .map(|o| (impedance(o) - z).norm() / z.norm())
            .fold(0.0, f64::max)
    });
}

/// G4: the current left over at any node between pieces, of the largest current. Read
/// from the pieces, not from the rows.
#[test]
fn g4_the_currents_into_a_node_add_up_to_zero() {
    check("G4", &[1, 3, 9], FLOOR_G4, |d| {
        let (sys, x, _) = solved(d);
        let graph = section_graph(sys.segs).expect("sections");
        let left = graph
            .nodes
            .iter()
            .filter(|n| n.ends.len() > 1)
            .map(|n| {
                let into = |&(s, at_end): &(usize, bool)| {
                    let (p, sign) = graph.end_piece((s, at_end));
                    // Along the piece where it ends at the node.
                    let u = sign * inflow(at_end);
                    sys.current(&x, p, u) * u
                };
                n.ends.iter().map(into).sum::<Complex64>().norm()
            })
            .fold(0.0, f64::max);
        left / largest(&x[..sys.cols.len()])
    });
}

/// G5: a cross fed alike on two opposite arms has no current on the other two, and on the
/// fed ones the currents of the straight wire they make, cut and closed at its middle.
#[test]
fn g5_the_mirror_symmetry_of_a_cross() {
    let mut red = Vec::new();
    for m in [1, 3] {
        let (cross, wire) = (g5_cross().refined(m), g5_wire().refined(m));
        let g = Graph::new(&cross);
        let x = solve_graph(&g, &unit(&cross.feeds(g.segs))).1;
        let half = wire.segments().len() / 2;
        let w = Graph::forced(&wire, Some(half));
        let y = solve_graph(&w, &unit(&wire.feeds(w.segs))).1;
        let size = largest(&x[..g.segs.len()]);
        let on = |g: &Graph, x: &[Complex64], tag: u32| -> Vec<Complex64> {
            let at = g.segs.iter().zip(x).filter(|(s, _)| s.tag == tag);
            at.map(|(_, i)| *i).collect()
        };
        let side = [2, 4].map(|t| largest(&on(&g, &x, t)) / size);
        let driven = [1, 3].map(|t| {
            let (a, b) = (on(&g, &x, t), on(&w, &y, t));
            assert_eq!((a.len(), b.len()), (half, half));
            let d: Vec<Complex64> = a.iter().zip(&b).map(|(a, b)| a - b).collect();
            largest(&d) / size
        });
        for (what, v) in [("side", side), ("driven", driven)] {
            let what = format!("G5 {what} arms s{m}");
            hold(&mut red, &what, v[0].max(v[1]), 10.0 * FLOOR_G5);
        }
    }
    none(&red);
}

/// The integral of `f` over [0, `to`], by panels growing from both ends, cut at `more` too.
fn from_both_ends(to: f64, width: f64, more: &[f64], mut f: impl FnMut(f64, f64)) {
    let mut cuts = vec![0.0, to, to / 2.0];
    let mut more: Vec<f64> = more
        .iter()
        .copied()
        .filter(|t| (0.0..to).contains(t))
        .collect();
    more.sort_by(f64::total_cmp);
    more.dedup_by(|b, a| *b - *a < 1e-9 * width);
    cuts.extend(more);
    let mut t = width * 1e-8;
    while t < to / 2.0 {
        cuts.extend([t, to - t]);
        // Far inside the radius only a logarithm is left, and wide panels resolve it.
        t = if t < 1e-3 * width {
            4.0 * t
        } else {
            (t * 1.8).min(t + 0.05)
        };
    }
    cuts.sort_by(f64::total_cmp);
    panels(&cuts, &mut f);
}

fn panels(cuts: &[f64], f: &mut impl FnMut(f64, f64)) {
    for c in cuts.windows(2) {
        let (mid, half) = ((c[0] + c[1]) / 2.0, (c[1] - c[0]) / 2.0);
        if half > 0.0 {
            for (u, w) in crate::matrix::GL_N8.iter().zip(&crate::matrix::GL_W8) {
                f(mid + half * u, half * w);
            }
        }
    }
}

/// `∫ w(l) g(r − r′, u, K) dl` over a piece for its three unit weights, `u` along the piece
/// from the foot of the perpendicular and `K` the kernel beside its line, by panels growing
/// from there. Shares nothing with the product.
fn over_piece(
    r: [f64; 3],
    src: &Segment,
    radius: f64,
    g: impl Fn([f64; 3], f64, &crate::ring::reference::Beside) -> Complex64,
) -> [Complex64; 3] {
    let h = src.length / 2.0;
    let rel = [0, 1, 2].map(|i| r[i] - src.midpoint[i]);
    let foot: f64 = (0..3).map(|i| rel[i] * src.direction[i]).sum();
    let off: f64 = (0..3)
        .map(|i| (rel[i] - foot * src.direction[i]).powi(2))
        .sum::<f64>();
    let width = off.sqrt().max(1e-12 * radius);
    let kernel = crate::ring::reference::Beside::new(radius, off.sqrt());
    let mut cuts = vec![-h, 0.0, h];
    if foot.abs() < h {
        cuts.push(foot);
    }
    let mut t = width / 4.0;
    while t < 2.0 * h + foot.abs() {
        cuts.extend([foot - t, foot + t].into_iter().filter(|c| c.abs() < h));
        t *= if t < 1e-3 * radius { 4.0 } else { 2.0 };
    }
    cuts.sort_by(f64::total_cmp);
    let mut out = [ZERO; 3];
    panels(&cuts, &mut |l, w| {
        let d = [0, 1, 2].map(|i| rel[i] - l * src.direction[i]);
        let v = g(d, foot - l, &kernel) * w;
        let end = l.abs() / h;
        out[1] += v * (1.0 - end);
        out[if l < 0.0 { 0 } else { 2 }] += v * end;
    });
    out
}

/// G6 for one section: Hallén's elements with the observer at its nodes, and its
/// transverse term at `targets` with the last one's sine, all against quadrature. The
/// worst error, of the largest entry of its row; `[elements, transverse term]`.
fn g6_section(
    sources: &[crate::hallen_session::CornerSource],
    cols: &[HatColumn],
    frame: &SectionFrame,
    own: &[usize],
    nodes: &[Observer],
    targets: &[(f64, f64)],
) -> [f64; 2] {
    let k = k0();
    let segs = &super::super::path_tests::all_pieces(sources);
    let mut worst = [0.0_f64; 2];
    let mut judge = |slot: usize, got: &[Complex64], want: &[Complex64]| {
        let size = largest(want);
        if size > 0.0 || largest(got) > 0.0 {
            let off = got.iter().zip(want).map(|(a, b)| (a - b).norm());
            worst[slot] = worst[slot].max(off.fold(0.0, f64::max) / size);
        }
    };
    let gather = |units: &[[Complex64; 3]]| -> Vec<Complex64> {
        cols.iter()
            .map(|c| {
                c.iter()
                    .map(|(p, w)| (0..3).map(|i| units[*p][i] * w[i]).sum::<Complex64>())
                    .sum()
            })
            .collect()
    };
    let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
    for obs in nodes {
        let units: Vec<[Complex64; 3]> = segs
            .iter()
            .map(|s| {
                let c = dot(obs.dir, s.direction);
                over_piece(obs.point, s, obs.radius, |_, u, kernel| kernel.green(u, k))
                    .map(|v| v * c)
            })
            .collect();
        judge(0, &row_at(obs, sources, cols, k), &gather(&units));
    }
    let Some((rows, sine)) = section_corner(sources, cols, frame, own, k, targets) else {
        return worst;
    };
    for (i, (&(reach, radius), row)) in targets.iter().zip(&rows).enumerate() {
        let mut units = [vec![[ZERO; 3]; segs.len()], vec![[ZERO; 3]; segs.len()]];
        let along = frame.tan.map(|x| frame.dir * x);
        let rings = |s: &Segment| crate::ring::reference::ring_cuts(frame.pt, along, s, radius);
        let more: Vec<f64> = segs.iter().flat_map(rings).collect();
        from_both_ends(reach, radius, &more, |t, w| {
            let at = [0, 1, 2].map(|i| frame.pt[i] + frame.dir * t * frame.tan[i]);
            let (sin, cos) = (k * (reach - t)).sin_cos();
            for (p, s) in segs.iter().enumerate() {
                let c = dot(frame.tan, s.direction);
                // At every end of every piece: they cancel where a wire runs straight on.
                let mut f = crate::ring::reference::end_terms(at, s, radius, k);
                if !own.contains(&sources[p].piece) && c.abs() < 1.0 - 1e-9 {
                    let across = [0, 1, 2].map(|i| s.direction[i] - c * frame.tan[i]);
                    let more = over_piece(at, s, radius, |d, _, kernel| {
                        kernel.slope(d, s.direction, across, k)
                    });
                    (0..3).for_each(|j| f[j] += more[j]);
                }
                for j in 0..3 {
                    units[0][p][j] += f[j] * (w * cos * frame.dir);
                    units[1][p][j] += f[j] * (w * sin);
                }
            }
        });
        judge(1, row, &gather(&units[0]));
        if i + 1 == targets.len() {
            judge(1, &sine, &gather(&units[1]));
        }
    }
    worst
}

/// G6 on every section: at most its two outermost midpoints on each side and its far end
/// are the targets.
#[test]
fn g6_the_elements_at_the_nodes_are_the_integrals() {
    let mut red = Vec::new();
    for d in exact_decks() {
        for m in [1, 3] {
            let g = Graph::new(&d.refined(m));
            let r = &g.route;
            let mut worst = [0.0_f64; 2];
            for (x, (sec, path)) in g.graph.sections.iter().zip(&r.paths).enumerate() {
                let pieces = 0..path.segs.len();
                let at_end = reference_at_end(&g.kinds, sec);
                let ends = ends_of(g.segs, path, x, &r.section_of, pieces.clone(), at_end);
                let mut targets = ends.targets(path, &pieces, &r.midpoints);
                let far = targets.pop().expect("the far end");
                targets.sort_by(|a, b| a.0.total_cmp(&b.0));
                let last = targets.len() - 1;
                let mut few = vec![targets[0], targets[last]];
                if last > 1 {
                    few.extend([targets[1], targets[last - 1]]);
                }
                few.push(far);
                let nodes = [false, true].map(|e| r.end_site((x, e)).obs);
                let got = g6_section(&r.sources, &r.cols, &ends.frame, &path.segs, &nodes, &few);
                (0..2).for_each(|i| worst[i] = worst[i].max(got[i]));
            }
            for (i, what) in ["elements", "transverse"].iter().enumerate() {
                let what = format!("G6 {} s{m} {what}", d.name);
                hold(&mut red, &what, worst[i], 10.0 * FLOOR_G6[i]);
            }
        }
    }
    none(&red);
}

// ---------------------------------------------------------------- loads and the slope

/// G7: the solve with a load is the two-port of the solves with the feed's gap and with a
/// gap in the load's place, neither of which knows a load. The matrix is stamped by the call the session makes.
#[test]
fn g7_a_loaded_solve_is_the_two_port_of_two_unloaded_ones() {
    let zl = Complex64::new(50.0, 20.0);
    let mut red = Vec::new();
    for (d, at) in [
        (dj_a(), (2, 1)),
        (dj_a(), (1, 6)),
        (dj_x(), (3, 4)),
        (ds(), (1, 7)),
        (ds(), (2, 1)),
        (dq_r(), (3, 1)),
        (dq(), (1, 7)),
        (lifted(&dj_a()).on(PERFECT), (2, 1)),
        (lifted(&dj_a()).on(FINITE), (1, 6)),
        (lifted(&ds_short()).on(PERFECT), (1, 5)),
        (lifted(&dq_r()).on(FINITE), (3, 1)),
    ] {
        for m in [1, 3] {
            let d = d.refined(m);
            let bare = Graph::new(&d);
            let segs = bare.segs;
            let f = d.feeds(segs)[0];
            let p = crate::find_deck_segment(segs, at.0, (at.1 - 1) * m + m / 2 + 1);
            let p = p.expect("a deck segment");
            let z = bare.route.matrix();
            let of = |g: usize| bare.route.solve(&z, &unit(&[g])).expect("solves").currents;
            let (a, b) = (of(f), of(p));
            let ip = a[p] / (ONE + zl * b[p]);
            let want: Vec<Complex64> = a.iter().zip(&b).map(|(x, y)| x - zl * ip * y).collect();
            let loaded = Graph::loaded(&d, &[(p, zl)]).route;
            let mut loads = vec![ZERO; segs.len()];
            loads[p] = zl;
            let mut z = loaded.matrix();
            crate::stamps::stamp_hallen_load_columns(&mut z, segs, F, &loads, Some(loaded.paths()));
            super::super::widen_loads(&loaded.midpoints, loaded.k, &mut z, &loads);
            let got = loaded.solve(&z, &unit(&[f])).expect("solves").currents;
            assert!(
                apart(&a, &want) > 1e-3,
                "{}: the load does something",
                d.name
            );
            let what = labelled(&format!("G7 s{m} load on {at:?}"), &d);
            hold(&mut red, &what, apart(&got, &want), 4e-14);
        }
    }
    none(&red);
}

/// R4: a gap 0.1 m beyond either end of a section is a homogeneous solution there: it must
/// drive nothing. With the slope's sign wrong it drives 0.02 to 1.3 of the feed's current.
/// Below the span check, which would refuse such a drive.
#[test]
fn a_gap_beyond_either_end_of_a_section_drives_nothing() {
    let mut red = Vec::new();
    let over = [dj_n(), ds_short(), dq_r(), double_y(0.5, 2)]
        .into_iter()
        .flat_map(|d| [PERFECT, FINITE].map(|g| lifted(&d).on(g)));
    for d in [dj_n(), ds(), dq_r(), double_y(0.5, 2)]
        .into_iter()
        .chain(over)
    {
        let mut g = Graph::new(&d);
        let (sys, n) = (g.system(), g.segs.len());
        let y = g.route.right_side((&unit(&d.feeds(g.segs))).into());
        let fed = largest(&sys.solve(&y)[..n]);
        for (x, path) in g.route.paths.clone().iter().enumerate() {
            let inside = g.route.midpoints[path.segs[0]];
            let length = g.route.end_site((x, true)).s;
            for (name, s) in [("before the start", -0.1), ("past the end", length + 0.1)] {
                // A gap that is on no piece, at the index after the last.
                g.route.midpoints.push(Site { s, ..inside });
                let y = g.route.right_side((&[(n, ONE)]).into());
                g.route.midpoints.pop();
                assert!(largest(&y) > 0.0, "the gap has a source term");
                let got = largest(&sys.solve(&y)[..n]) / fed;
                let what = labelled(&format!("zero drive section {x} {name}"), &d);
                hold(&mut red, &what, got, 1e-14);
            }
        }
    }
    none(&red);
}

// ---------------------------------------------------------------- nodes that change little

/// An artificial node: closing a node that needs no closing moves Z by the node's own
/// coarse-mesh error, under 0.10 Ω at 21 pieces, and at least threefold less at each
/// threefold refinement.
#[test]
fn an_artificial_node_vanishes_with_the_mesh() {
    for (d, bent) in [
        (straight(), false),
        (straight().fed(&[(1, 8)]), false),
        (straight().fed(&[(1, 7)]), false),
        (dr_a(), true),
        (dr_a().fed(&[(1, 14)]), true),
    ] {
        let dz = [1, 3, 9].map(|m| {
            let d = d.refined(m);
            // The wire's first segment is three pieces.
            let at = 7 * usize::try_from(m).expect("small") + 2;
            let g = Graph::forced(&d, (!bent).then_some(at));
            if !bent {
                let node = g.graph.nodes.last().expect("the cut").point[2];
                assert!((node + Q / 3.0).abs() < 1e-9, "a third of the way: {node}");
            }
            (solve_graph(&g, &unit(&d.feeds(g.segs))).2 - path_impedance(&d)).norm()
        });
        println!("artificial node {} {:?}: {dz:?} Ω", d.name, d.gaps);
        assert!(dz[0] <= 0.10, "{} {:?}: {dz:?}", d.name, d.gaps);
        assert!(dz[0] >= 3.0 * dz[1] && dz[1] >= 3.0 * dz[2], "{dz:?}");
    }
}

/// The half-wave wire as 14 + 7 segments, the upper third thicker by `ratio`.
fn stepped(ratio: f64) -> Deck {
    let mut d = dr_a();
    d.name = "stepped wire";
    d.cards[1].b = [0.0, 0.0, Q];
    d.cards[1].radius = 1e-3 * ratio;
    d
}

/// First-order theory's change of reactance per unit of `ln(a₂/a₁)` where part of a
/// half-wave wire is thicker: 59.96 Ω times the integral of `cos 2u`, `u` from the tip in
/// radians, over the part.
fn first_order(integral: f64) -> f64 {
    crate::constants::ETA0 / (2.0 * std::f64::consts::PI) * integral
}

/// A11a and A11b: the slope of the reactance over `ln(ratio)`, against first order (15 %,
/// about twice the excess the first run measured, 7.5 to 8 %, which is the plain wire's own
/// higher order) and between two meshes (1 %).
#[test]
fn a11_a_radius_step_moves_the_reactance_as_first_order_theory_says() {
    let want = first_order((2.0 * std::f64::consts::PI / 3.0).sin() / 2.0);
    assert!((want - 25.96).abs() < 0.01, "{want}");
    for ratio in [1.002, 1.05] {
        let slope = [1, 3].map(|m| {
            let d = stepped(ratio).refined(m);
            // The same node without a step.
            let at = 14 * usize::try_from(m).expect("small") + 2;
            let g = Graph::forced(&stepped(1.0).refined(m), Some(at));
            let plain = solve_graph(&g, &unit(&d.feeds(g.segs))).2;
            (impedance(&d) - plain).im / f64::ln(ratio)
        });
        println!(
            "A11a ratio {ratio}: s1 {:.3}, s3 {:.3} Ω, first order {want:.3}",
            slope[0], slope[1]
        );
        for s in slope {
            assert!(
                (s / want - 1.0).abs() < 0.15,
                "ratio {ratio}: {s} against {want}"
            );
        }
        assert!((slope[1] / slope[0] - 1.0).abs() < 0.01, "A11b: {slope:?}");
    }
}

/// A11c: DS, twice as thick from its first third on, against the plain wire of its thinner
/// radius.
#[test]
fn a11_the_two_to_one_step_moves_the_reactance_as_first_order_theory_says() {
    let third = (2.0 * std::f64::consts::PI / 3.0).sin() / 2.0;
    let want = -first_order(third) * f64::ln(2.0);
    assert!((want + 18.0).abs() < 0.01, "{want}");
    for m in [1, 3] {
        let d = ds().refined(m);
        let mut plain = d.clone();
        plain.cards[1].radius = 1e-3;
        let got = (impedance(&d) - path_impedance(&plain)).im;
        println!("A11c s{m}: {got:.3} Ω, first order {want:.3}");
        assert!(
            (got / want - 1.0).abs() < 0.15,
            "s{m}: {got} against {want}"
        );
    }
}

/// A11e: thickening the first third and then the other two thirds is thickening the wire:
/// the two slopes add up to the plain wire's own. It is blind to two errors that cancel,
/// which A11a is not.
#[test]
fn a11_the_slopes_of_two_runs_add_up_to_the_plain_wires() {
    let (ratio, a) = (1.002, 1e-3);
    for (m, bound) in [(1, 2e-3), (3, 2e-4)] {
        let two = |a1: f64, a2: f64| {
            let mut d = ds().refined(m);
            d.cards[0].radius = a1;
            d.cards[1].radius = a2;
            impedance(&d)
        };
        let one = |a: f64| {
            let mut d = straight().refined(m);
            d.cards[0].radius = a;
            path_impedance(&d)
        };
        let l = 2.0 * f64::ln(ratio);
        let first = (two(a * ratio, a) - two(a / ratio, a)) / l;
        let rest = (two(a, a * ratio) - two(a, a / ratio)) / l;
        let whole = (one(a * ratio) - one(a / ratio)) / l;
        let off = (first + rest - whole).norm();
        println!("A11e s{m}: {first:.4} + {rest:.4} against {whole:.4}: {off:.2e} Ω");
        assert!(off < bound, "s{m}: {off:e} Ω");
    }
}

/// Loops have no reference value: they converge.
#[test]
fn the_closed_loops_converge() {
    for (d, limit) in [
        (dq_r(), [67.675_305, -36.535_189]),
        (dq(), [108.904_527, -145.819_770]),
    ] {
        let z = [1, 3, 9].map(|m| impedance(&d.refined(m)));
        let limit = Complex64::new(limit[0], limit[1]);
        let step = (z[2] - z[1]).norm();
        println!(
            "{}: s3 to s9 {step:.3} Ω; from nec2c's untrusted estimate {:.3?} Ω",
            d.name,
            z.map(|z| (z - limit).norm())
        );
        assert!(step < 0.2, "{}: {step} Ω", d.name);
    }
}

// ---------------------------------------------------------------- the solve

/// The span check counts the constants' columns and not the end currents' before them: a
/// right side that only an end current makes is a drive.
#[test]
fn the_span_check_starts_after_the_end_currents() {
    let g = Graph::new(&dj_a());
    let (m, n) = (g.system().m, g.segs.len());
    let currents = g.route.cols.len();
    assert_eq!(currents, n + 3);
    let asked = |y: &[Complex64], from| HomogeneousSpan::of_augmented(&m, from).absorbs(y);
    let column = |c: usize| -> Vec<Complex64> { m.iter().map(|r| r[c]).collect() };
    assert!(asked(&column(currents), currents), "a constant is no drive");
    assert!(
        asked(&column(n), n),
        "the check from `n` would call this none too"
    );
    // Through the route: its own drive replaced by the end current's column.
    let factors = g.route.factors(&g.route.matrix()).expect("factors");
    assert!(
        g.route.answer_to(&factors, &column(n)).is_ok(),
        "an end current is a drive"
    );
    assert!(g.route.answer_to(&factors, &column(currents)).is_err());
}

/// R1: the system is not singular, nor announced as such, on healthy antennas; nor on pieces
/// far shorter than the wire is thick, which were until the kernel's mean round the wire
/// (FND-524). A loop far smaller than a wavelength is.
#[test]
fn a_nearly_singular_system_is_announced() {
    let ratio = |d: &Deck| {
        let g = Graph::new(d);
        let feeds = unit(&d.feeds(g.segs));
        let r = g.route.solve(&g.route.matrix(), &feeds).expect("solves");
        r.pivot_ratio
    };
    for d in exact_decks()
        .iter()
        .chain(&[dj_n(), dj_p(), double_y(0.5, 2)])
    {
        for m in [1, 3] {
            let r = ratio(&d.refined(m));
            println!("{} s{m}: pivot ratio {r:.2e}", d.name);
            assert!(r > 5e-3, "{} s{m}: {r:e}", d.name);
            assert_eq!(crate::validate::pivot_ratio_caveat(r), None);
        }
    }
    // A 4 mm bar on a wire of 1 mm radius, in pieces of 0.22, 0.13 and 0.12 mm. With the
    // reduced kernel a homogeneous solution moved its currents by 5.5e-10, 8.6e-6 and 1.5e-4.
    for m in [9, 15, 17] {
        let d = double_y(0.004, 2).refined(m);
        let (r, by) = (ratio(&d), g2(&d));
        println!("4 mm bar s{m}: pivot ratio {r:.2e}, a homogeneous solution moves {by:.1e}");
        assert_eq!(crate::validate::pivot_ratio_caveat(r), None, "s{m}: {r:e}");
        assert!(by < 1e-12, "s{m}: {by:e}");
    }
    // The closed loop at 10 Hz.
    let segs = kept(dq().segments());
    let graph = section_graph(segs).expect("sections");
    let route = GraphLinear::new(segs, &graph, &GroundModel::FreeSpace, 10.0, &[]);
    let r = route.solve(&route.matrix(), &unit(&[0])).expect("solves");
    println!("a loop at 10 Hz: pivot ratio {:.2e}", r.pivot_ratio);
    let said = crate::validate::pivot_ratio_caveat(r.pivot_ratio);
    assert!(said.is_some_and(|s| s.contains("nearly singular")));
}

/// A T is assembled, square, and solved nowhere: that antenna is P9J's.
#[test]
fn the_t_shaped_deck_is_assembled_only() {
    let segs = kept(dj_t().segments());
    let graph = section_graph(segs).expect("sections");
    let route = GraphLinear::new(segs, &graph, &GroundModel::FreeSpace, F, &[]);
    let m = route.system(&route.matrix()).expect("a system");
    assert_eq!(route.cols.len(), segs.len() + 3);
    assert!(m.iter().all(|r| r.len() == m.len()), "a square system");
}

// ---------------------------------------------------------------- through the session

/// The deck solved as every frontend solves it, `extra` cards and an `EX` given.
fn routed(d: &Deck, extra: &str, ex: Option<&str>) -> Solved {
    let s = solve(&d.text(extra, ex), HallenBasis::Linear);
    let graph = section_graph(&s.segs).expect("sections");
    let chain = ["DR-a", "DC-L"].contains(&d.name);
    assert_eq!(s.r.route.graph, !chain, "{}", d.name);
    assert!(s.r.pivot_ratio.is_some(), "{}", d.name);
    assert!(!graph.sections.is_empty());
    s
}

/// Ten times what the two port identities leave on the path route's bent wire, 1.9e-16
/// for the current source and 1.5e-16 for the line: the bound on either route.
const PORT_BOUND: f64 = 2e-15;

/// The same for a line on a wire on the ground, whose four ports are two and their images:
/// 1.10e-15 on DC-L, on the path route (PR 10a; 2.70e-12 through its normal equations before).
const CONTACT_LINE_BOUND: f64 = 1.1e-14;

/// Bent wires on the path route, whose figures are the floors, and antennas on the graph,
/// each in free space, over perfect and finite ground and on the ground.
fn ported() -> Vec<Deck> {
    let over = |d: Deck| [d.clone(), lifted(&d).on(PERFECT), lifted(&d).on(FINITE)];
    let mut all = over(dr_a()).to_vec();
    all.extend(over(dj_b()));
    all.extend([dc_l(), dc_j()]);
    all
}

/// What a port test prints and holds.
fn labelled(what: &str, d: &Deck) -> String {
    format!("{what} {} {:?}", d.name, d.ground)
}

/// The residual every solve reports, one on the ground too (FND-551).
fn small_residual(d: &Deck, r: &crate::HallenRouted) {
    assert!(r.residual.is_some_and(|(_, rel)| rel < 1e-6), "{}", d.name);
}

/// The port voltage per ampere of an `EX 4` source is the impedance of the voltage source
/// in its place.
#[test]
fn a_current_source_sees_the_voltage_sources_impedance() {
    let mut red = Vec::new();
    for d in ported() {
        let (t, s) = d.gaps[0];
        let z = routed(&d, "", None).z_in((t, s));
        let i0 = Complex64::new(0.3, -0.7);
        let r = routed(
            &d,
            "",
            Some(&format!("EX 4 {t} {s} 0 {} {}\n", i0.re, i0.im)),
        )
        .r;
        let off = (r.port_voltage.expect("a port voltage") / i0 - z).norm() / z.norm();
        hold(&mut red, &labelled("EX 4", &d), off, PORT_BOUND);
        small_residual(&d, &r);
    }
    none(&red);
}

/// A `TL` between two arms, from the feed and between two ports with no source, is the bare
/// antenna's admittances at those segments with the line's across them.
#[test]
fn a_line_between_two_arms_is_the_bare_ports_with_the_lines_admittance() {
    let (z0, length) = (75.0, 2.0);
    let theta = k0() * length;
    let line = [
        Complex64::new(0.0, -1.0 / theta.tan() / z0),
        Complex64::new(0.0, 1.0 / theta.sin() / z0),
    ];
    let mut red = Vec::new();
    for d in ported() {
        let f = d.gaps[0];
        for (a, b) in [(f, (2, 3)), ((1, 2), (2, 3))] {
            let ports = [f, a, b];
            // The admittance of the bare antenna: current at `q` for 1 V at `p`.
            let bare = ports.map(|p| {
                let s = routed(&d, "", Some(&format!("EX 0 {} {} 0 1 0\n", p.0, p.1)));
                ports.map(|q| s.r.currents[s.at(q)])
            });
            let y = |q: usize, p: usize| bare[p][q];
            let want = if a == f {
                let v = -(y(2, 0) + line[1]) / (y(2, 2) + line[0]);
                y(0, 0) + line[0] + (y(0, 2) + line[1]) * v
            } else {
                // Two undriven ports: (Y + L) v = −Y·source.
                let m = [
                    [y(1, 1) + line[0], y(1, 2) + line[1]],
                    [y(2, 1) + line[1], y(2, 2) + line[0]],
                ];
                let r = [-y(1, 0), -y(2, 0)];
                let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
                let v = [
                    (r[0] * m[1][1] - r[1] * m[0][1]) / det,
                    (r[1] * m[0][0] - r[0] * m[1][0]) / det,
                ];
                y(0, 0) + y(0, 1) * v[0] + y(0, 2) * v[1]
            };
            let tl = format!("TL {} {} {} {} {z0} {length} 0 0 0 0\n", a.0, a.1, b.0, b.1);
            let got = routed(&d, &tl, None);
            let i = got.r.source_current(got.at(f));
            assert!(
                (i - y(0, 0)).norm() > 1e-3 * i.norm(),
                "the line does something"
            );
            let what = labelled(&format!("TL {a:?} to {b:?}"), &d);
            let bound = if d.ground == CONTACT {
                CONTACT_LINE_BOUND
            } else {
                PORT_BOUND
            };
            hold(&mut red, &what, (i - want).norm() / want.norm(), bound);
            small_residual(&d, &got.r);
        }
    }
    none(&red);
}

/// The residual is that of the system solved, the end currents' share in it: loaded, with
/// a line, and under a current source, on a junction and on a radius step.
#[test]
fn the_residual_counts_the_end_currents() {
    for d in [
        dj_a(),
        ds(),
        lifted(&dj_a()).on(PERFECT),
        lifted(&ds_short()).on(FINITE),
    ] {
        for (extra, ex) in [
            ("", None),
            ("LD 4 2 1 1 50 20\n", None),
            ("TL 1 3 2 4 75 2 0 0 0 0\n", None),
            ("", Some("EX 4 1 4 0 0.3 -0.7\n")),
        ] {
            let (_, rel) = routed(&d, extra, ex).r.residual.expect("a residual");
            println!("{} {extra:?} {ex:?}: rel_res {rel:.2e}", d.name);
            assert!(rel < 1e-12, "{} {extra:?} {ex:?}: {rel:e}", d.name);
        }
    }
}

// ---------------------------------------------------------------- on the ground

/// DC-L: a riser of 0.15 λ on the ground and 0.10 λ along.
fn dc_l() -> Deck {
    let h = 3.212_062_1;
    Deck::new(
        "DC-L",
        &[
            (6, [0.0; 3], [0.0, 0.0, h]),
            (4, [0.0, 0.0, h], [2.141_374_7, 0.0, h]),
        ],
        &[(1, 1)],
    )
    .on(CONTACT)
}

/// DC-L's riser with two arms at its top, a junction with a wire on the ground: the route
/// table's R5j.
fn dc_j() -> Deck {
    let h = 3.212_062_1;
    Deck::new(
        "DC-j",
        &[
            (6, [0.0; 3], [0.0, 0.0, h]),
            (6, [0.0, 0.0, h], [1.5, 0.0, h]),
            (6, [0.0, 0.0, h], [-1.5, 0.0, h]),
        ],
        &[(1, 1)],
    )
    .on(CONTACT)
}

/// Two wires of 0.17 λ sloping up from one place on the ground: with their images one node
/// of four ends.
fn dc_v() -> Deck {
    let c = 0.17 * C0 / F / 2f64.sqrt();
    let o = [0.0; 3];
    Deck::new(
        "DC-v",
        &[(5, o, [c, 0.0, c]), (5, o, [0.0, -c, c])],
        &[(1, 2)],
    )
    .on(CONTACT)
}

/// An arch grounded at both ends: a loop with its image.
fn dc_o() -> Deck {
    let (h, w) = (3.1, 2.7);
    Deck::new(
        "DC-o",
        &[
            (6, [0.0; 3], [0.0, 0.0, h]),
            (5, [0.0, 0.0, h], [w, 0.0, h]),
            (6, [w, 0.0, h], [w, 0.0, 0.0]),
        ],
        &[(1, 2)],
    )
    .on(CONTACT)
}

/// A wire of 0.20 λ on the ground, twice as thick from its half on.
fn dc_s() -> Deck {
    let l = 0.20 * C0 / F;
    let mut d = Deck::new(
        "DC-s",
        &[
            (5, [0.0; 3], [0.0, 0.0, l / 2.0]),
            (5, [0.0, 0.0, l / 2.0], [0.0, 0.3 * l, 0.9 * l]),
        ],
        &[(1, 2)],
    )
    .on(CONTACT);
    d.cards[1].radius = 2e-3;
    d
}

/// The graph decks that stand on the ground.
fn standing() -> [Deck; 4] {
    [dc_j(), dc_v(), dc_o(), dc_s()]
}

/// A wire of 0.30 λ, twice as thick from its first third on: DS is not taken over ground,
/// its explicit twin being two half-wave wires in line, which the content guard refuses.
fn ds_short() -> Deck {
    let l = 0.30 * C0 / F;
    let mut d = Deck::new(
        "short DS",
        &[
            (5, [0.0; 3], [0.0, 0.0, l / 3.0]),
            (10, [0.0, 0.0, l / 3.0], [0.0, 0.0, l]),
        ],
        &[(2, 3)],
    );
    d.cards[1].radius = 2e-3;
    d
}

/// `d` raised until its lowest point is 1.5 m up.
fn lifted(d: &Deck) -> Deck {
    let mut d = d.clone();
    let heights = d.cards.iter().flat_map(|c| [c.a[2], c.b[2]]);
    let up = 1.5 - heights.fold(f64::INFINITY, f64::min);
    for c in &mut d.cards {
        c.a[2] += up;
        c.b[2] += up;
    }
    d
}

/// `d` with the mirror image of every card, written from the same end, its tag 10 more:
/// the deck in free space that a perfect ground makes of `d`, its images' gaps not among
/// the gaps.
fn with_mirror(d: &Deck) -> Deck {
    let mut twin = d.clone().on(FREE);
    twin.cards.extend(d.cards.iter().map(|c| {
        let mut c = c.clone();
        c.tag += 10;
        c.a[2] = -c.a[2];
        c.b[2] = -c.b[2];
        c
    }));
    twin
}

/// `d` as it is, with each card turned, and with its cards in two other orders.
fn spellings(d: &Deck) -> Vec<Deck> {
    let mut all = vec![d.clone()];
    all.extend((0..d.cards.len()).map(|i| d.reversed(i)));
    all.extend(d.reordered());
    all
}

/// For each of `segs`, the piece of `other` at its place and the sense of that one along
/// it.
fn same_places(segs: &[Segment], other: &[Segment]) -> Vec<(usize, f64)> {
    assert_eq!(segs.len(), other.len());
    let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9);
    segs.iter()
        .map(|s| {
            let at = other.iter().position(|o| near(s.midpoint, o.midpoint));
            let at = at.expect("the same pieces");
            let along: f64 = (0..3)
                .map(|i| s.direction[i] * other[at].direction[i])
                .sum();
            (at, along.signum())
        })
        .collect()
}

/// The wave of the tests, off every wire's axis and every plane of symmetry.
fn wave(ground: &GroundModel) -> IncidentField {
    let w = crate::planewave::IncidentPlaneWave {
        theta_deg: 55.0,
        phi_deg: 25.0,
        eta_deg: 30.0,
        axial_ratio: 0.0,
        sense: 1.0,
        e0: 1.0,
    };
    IncidentField::new(&w, ground, F)
}

/// What the contact identity leaves on the PATH route, measured before any graph stood on
/// the ground: nothing at all where the doubled deck is written in the solver's own order,
/// and 2.54e-13 of the largest current where a card of it is turned or the cards are in
/// another order (2.53e-13 gap-fed, 2.52e-13 under a wave). Ten times that is the bound.
const CONTACT_BOUND: f64 = 1e-11;

/// DC-L, a conductor of the path route standing on perfect ground, is its doubled deck
/// written by hand, in any spelling: gap-fed, with a load, and under a wave, both solved by
/// elimination.
#[test]
fn the_contact_identity_on_the_path_route() {
    let zl = Complex64::new(50.0, 20.0);
    let mut red = Vec::new();
    for m in [1, 3] {
        let d = dc_l().refined(m);
        let own = d.segments();
        let n = own.len();
        let doubled = crate::ground_contact::doubled_segments(&own, &GroundModel::PerfectConductor);
        let doubled = kept(doubled.expect("representable").expect("on the ground").0);
        let f = d.feeds(&own)[0];
        let field = wave(&GroundModel::PerfectConductor);
        // The currents for the gap pair, the pair with a load on both halves, and the wave,
        // the pieces of `segs` being `at` those of the doubled structure.
        let three = |segs: &'static [Segment], at: &[(usize, f64)]| -> [Vec<Complex64>; 3] {
            let pair = [(at[f].0, ONE * at[f].1), (at[f + n].0, -ONE * at[f + n].1)];
            let mut loads = vec![ZERO; segs.len()];
            loads[at[2].0] = zl;
            loads[at[2 + n].0] = zl;
            let solve = |loads: &[Complex64], drive: Excitation| {
                let p = PathLinear::new(segs, &GroundModel::FreeSpace, F, loads).expect("a chain");
                let mut y = p.midpoint_vectors(drive).rhs;
                y.extend(p.extra_rows(drive).iter().map(|x| x.rhs));
                let x = path_system(&p, loads).solve(&y);
                at.iter().map(|&(i, sign)| x[i] * sign).collect()
            };
            [
                solve(&[], Excitation::Gaps(&pair)),
                solve(&loads, Excitation::Gaps(&pair)),
                solve(&[], Excitation::Wave(&field)),
            ]
        };
        let as_is: Vec<(usize, f64)> = (0..2 * n).map(|i| (i, 1.0)).collect();
        let want = three(doubled, &as_is);
        for (i, t) in spellings(&with_mirror(&d)).iter().enumerate() {
            let segs = kept(t.segments());
            let got = three(segs, &same_places(doubled, segs));
            for (x, drive) in ["gap", "loaded", "wave"].iter().enumerate() {
                let off = apart(&got[x][..n], &want[x][..n]);
                let what = format!("contact DC-L s{m} spelling {i} {drive}");
                hold(
                    &mut red,
                    &what,
                    off,
                    if i == 0 { 0.0 } else { CONTACT_BOUND },
                );
            }
        }
    }
    none(&red);
}

/// The graph of the doubled structure `d` stands on, in free space, and the number of the
/// deck's own pieces, which come first.
fn doubled(d: &Deck) -> (Graph, usize) {
    let own = d.segments();
    let both = crate::ground_contact::doubled_segments(&own, &d.model());
    let segs = kept(both.expect("representable").expect("on the ground").0);
    let graph = section_graph(segs).expect("sections of two pieces");
    let kinds = node_kinds(segs, &graph, &GroundModel::FreeSpace);
    let route = GraphLinear::new(segs, &graph, &GroundModel::FreeSpace, F, &[]);
    let g = Graph {
        segs,
        route,
        graph,
        kinds,
    };
    (g, own.len())
}

/// The currents on `g` for `drive`, by elimination.
fn answer<'e>(g: &Graph, drive: impl Into<Excitation<'e>>) -> Vec<Complex64> {
    let y = g.route.right_side(drive.into());
    let mut x = g.system().solve(&y);
    x.truncate(g.segs.len());
    x
}

/// The contact identity on the graph: a structure on perfect ground, doubled as the solver
/// doubles it, is its doubled deck written by hand, bit for bit in the solver's own order
/// and within [`CONTACT_BOUND`] in any other, gap-fed and under a wave.
#[test]
fn a_graph_on_the_ground_is_its_hand_doubled_deck() {
    let mut red = Vec::new();
    for d in standing() {
        for m in [1, 3] {
            let d = d.refined(m);
            let (g, n) = doubled(&d);
            let f = d.feeds(&g.segs[..n])[0];
            let field = wave(&GroundModel::PerfectConductor);
            let want = [
                answer(&g, &[(f, ONE), (f + n, -ONE)]),
                answer(&g, Excitation::Wave(&field)),
            ];
            // The node on the ground, if the deck has one there, has every wire twice.
            if d.name == "DC-v" {
                assert!(g.graph.nodes.iter().any(|x| x.ends.len() == 4));
            }
            assert_eq!(g.graph.has_loop(), d.name == "DC-o");
            for (i, t) in spellings(&with_mirror(&d)).iter().enumerate() {
                let h = Graph::new(t);
                let at = same_places(g.segs, h.segs);
                let pair = [(at[f].0, ONE * at[f].1), (at[f + n].0, -ONE * at[f + n].1)];
                let got = [answer(&h, &pair), answer(&h, Excitation::Wave(&field))];
                for (x, drive) in ["gap", "wave"].iter().enumerate() {
                    let here: Vec<Complex64> =
                        at[..n].iter().map(|&(j, sign)| got[x][j] * sign).collect();
                    let off = apart(&here, &want[x][..n]);
                    let what = format!("contact {} s{m} spelling {i} {drive}", d.name);
                    hold(
                        &mut red,
                        &what,
                        off,
                        if i == 0 { 0.0 } else { CONTACT_BOUND },
                    );
                }
            }
        }
    }
    none(&red);
}

/// Real ground.
const FINITE_GROUND: GroundModel = GroundModel::SimpleFiniteGround {
    eps_r: 13.0,
    sigma: 0.005,
};

/// What a structure on the ground and its doubled deck may differ by, of the largest
/// current: the transverse terms of an upright run from another end, 2e-11 on DC-L.
const FOOT_BOUND: f64 = 1e-10;

/// FND-551: the structure on perfect ground, its images sources and its feet nodes, has the
/// currents of the doubled structure in free space, which knows of no ground: gap-fed on the
/// piece at the foot and elsewhere, and under a wave.
#[test]
fn a_foot_is_the_joint_of_the_wire_and_its_image() {
    let up = |n: u32, h: f64, a: f64| format!("GW 1 {n} 0 0 0 0 0 {h} {a}\n");
    // 20 wires, each turned by 4e-5 rad: bends the solve does not see, but their sum.
    let curve: String = (0..20)
        .map(|i| {
            let at = |j: i32| {
                (0..j).fold((0.0, 0.0), |(x, z), q| {
                    let (s, c) = (4e-5 * f64::from(q)).sin_cos();
                    (x + 0.25 * s, z + 0.25 * c)
                })
            };
            let ((x, z), (u, w)) = (at(i), at(i + 1));
            format!("GW 1 2 {x} 0 {z} {u} 0 {w} .001\n")
        })
        .collect();
    let shapes = [
        ("half wave", up(41, 10.7, 1e-3), FOOT_BOUND),
        (
            "drawn down",
            "GW 1 21 0 0 4.9 0 0 0 .001\n".into(),
            FOOT_BOUND,
        ),
        (
            "half-wave slope",
            "GW 1 41 0 0 0 6 0 8.86 .001\n".into(),
            FOOT_BOUND,
        ),
        (
            "two slopes of one radius",
            "GW 1 21 0 0 0 2 0 4 .001\nGW 2 15 0 0 0 -2 1 3 .001\n".into(),
            FOOT_BOUND,
        ),
        (
            "three radii",
            up(21, 4.9, 3e-3) + "GW 2 15 0 0 0 -2 1 3 .001\nGW 3 15 0 0 0 2 1 3 .002\n",
            FOOT_BOUND,
        ),
        (
            "T on a half-wave mast",
            up(41, 10.7, 1e-3)
                + "GW 2 15 0 0 10.7 4 0 10.7 .001\nGW 3 11 0 0 10.7 -3 0 10.7 .001\n",
            FOOT_BOUND,
        ),
        (
            "arch",
            "GW 1 21 0 0 0 2 0 4 .001\nGW 2 21 2 0 4 4 0 0 .002\n".into(),
            FOOT_BOUND,
        ),
        (
            "mast beside a level wire",
            up(21, 4.9, 1e-3) + "GW 2 21 1 -3 4 1 4.2 4 .001\n",
            FOOT_BOUND,
        ),
        // The doubled one is cut into straight runs from the image's end, this from the
        // wire's: other sections, 1.4e-9 to 7e-6 between two spellings of one drawing.
        // Leaving the ground 1e-5 rad off upright: the wire and its image turn there by an
        // angle no solve sees, and only the doubled one drops it: ten times the 1.4e-8 it leaves.
        (
            "unseen lean",
            "GW 1 21 0 0 0 4.9e-5 0 4.9 .001\n".into(),
            1.4e-7,
        ),
        ("unseen turns", curve, 4e-6),
        // Within the contact's tolerance, the image 2e-9 m off.
        (
            "foot at 1 nm",
            "GW 1 21 0 0 1e-9 0 0 4.9 .001\n".into(),
            FOOT_BOUND,
        ),
    ];
    let mut red = Vec::new();
    for (name, wires, bound) in shapes {
        let deck = nec_parser::parse(&format!(
            "CE\n{wires}GE 1\nGN 1\nEX 0 1 1 0 1 0\nFR 0 1 0 0 14 0\nEN\n"
        ))
        .expect("parses")
        .deck;
        let own = kept(crate::build_geometry(&deck).expect("geometry"));
        let n = own.len();
        let of = |segs: &'static [Segment], ground: GroundModel| {
            let graph = section_graph(segs).expect("sections of two pieces");
            Graph {
                segs,
                route: GraphLinear::new(segs, &graph, &ground, F, &[]),
                kinds: node_kinds(segs, &graph, &ground),
                graph,
            }
        };
        let g = of(own, GroundModel::PerfectConductor);
        assert!(g.kinds.contains(&NodeKind::Foot), "{name}");
        let finite = node_kinds(own, &g.graph, &FINITE_GROUND);
        assert!(
            !finite.contains(&NodeKind::Foot),
            "{name}: only perfect ground"
        );
        let both = crate::ground_contact::doubled_segments(own, &GroundModel::PerfectConductor);
        let two = kept(both.expect("representable").expect("on the ground").0);
        let twin = of(two, GroundModel::FreeSpace);
        assert!(!twin.kinds.contains(&NodeKind::Foot), "{name}");
        // Half the unknowns, but for the constant an upright has more.
        let (half, whole) = (g.system().m.len(), twin.system().m.len());
        assert!(
            (whole / 2..=whole / 2 + 1).contains(&half),
            "{name}: {half} of {whole}"
        );
        let field = wave(&GroundModel::PerfectConductor);
        let mut drives = vec![(
            "wave",
            answer(&g, Excitation::Wave(&field)),
            answer(&twin, Excitation::Wave(&field)),
        )];
        for f in [0, n / 3] {
            drives.push((
                "gap",
                answer(&g, &[(f, ONE)]),
                answer(&twin, &[(f, ONE), (f + n, -ONE)]),
            ));
        }
        for (drive, got, want) in drives {
            hold(
                &mut red,
                &format!("foot {name} {drive}"),
                apart(&got, &want[..n]),
                bound,
            );
        }
    }
    none(&red);
}

/// The same identity through the session: a grounded deck and its hand-doubled deck in the
/// solver's order are one answer, bare, loaded and with a line; and under a
/// wave the grounded deck is the sum of the wave and its reflection on the twin.
#[test]
fn a_grounded_deck_is_its_hand_doubled_deck_through_the_session() {
    let mut red = Vec::new();
    for d in standing() {
        let twin = with_mirror(&d);
        let (t, s) = d.gaps[0];
        let pair = format!("EX 0 {t} {s} 0 1 0\nEX 0 {} {s} 0 -1 0\n", t + 10);
        let (load, line) = ("LD 4 2 3 3 50 20\n", "TL 1 4 2 4 75 2 0 0 0 0\n");
        let both = |c: &str| {
            c.to_string()
                + &c.replace("LD 4 2", "LD 4 12")
                    .replace("TL 1 4 2 4", "TL 11 4 12 4")
        };
        let bare = routed(&d, "", None).r;
        assert!(
            bare.pivot_ratio.is_some_and(|r| r > 1e-4),
            "{:?}",
            bare.pivot_ratio
        );
        for cards in ["", load, line] {
            let g = routed(&d, cards, None).r;
            let cards_twice = if cards.is_empty() {
                String::new()
            } else {
                both(cards)
            };
            let h = routed(&twin, &cards_twice, Some(&pair)).r;
            let n = g.currents.len();
            let what = format!("twin {} {cards:?}", d.name);
            hold(
                &mut red,
                &what,
                apart(&g.currents, &h.currents[..n]),
                FOOT_BOUND,
            );
            assert_eq!(2 * n, h.currents.len());
            let moved = apart(&g.currents, &bare.currents);
            assert_eq!(moved > 1e-3, !cards.is_empty(), "{} {cards:?}", d.name);
        }
        for cards in ["", load] {
            let ex = |theta: f64, eta: f64| format!("EX 1 1 1 0 {theta} 25 {eta}\n");
            let g = routed(&d, cards, Some(&ex(55.0, 30.0))).r;
            assert!(g.pivot_ratio.is_some());
            let cards_twice = if cards.is_empty() {
                String::new()
            } else {
                both(cards)
            };
            let [a, b] = [ex(55.0, 30.0), ex(125.0, -30.0)]
                .map(|w| routed(&twin, &cards_twice, Some(&w)).r.currents);
            let sum: Vec<Complex64> = a.iter().zip(&b).map(|(a, b)| a + b).collect();
            let n = g.currents.len();
            assert!(apart(&a[..n], &g.currents) > 0.05, "the reflection counts");
            let what = format!("two waves {} {cards:?}", d.name);
            hold(&mut red, &what, apart(&sum[..n], &g.currents), FOOT_BOUND);
        }
    }
    none(&red);
}

// ---------------------------------------------------------------- over ground

/// The antennas over ground and under a wave: closed nodes, a loop and a chain.
fn over_ground() -> [Deck; 5] {
    [dj_a(), dj_x(), dq_r(), dr_a(), ds_short()]
}

/// Perfect ground is the wires and their mirrors in free space, fed +1 V and −1 V and under
/// the wave with its reflection: the design's floors, 1.04e-14 and 7.1e-15.
#[test]
fn a_graph_over_perfect_ground_is_the_wires_and_their_mirrors() {
    let mut red = Vec::new();
    for d in over_ground() {
        for m in [1, 3] {
            let d = lifted(&d).on(PERFECT).refined(m);
            let (g, t) = (Graph::new(&d), Graph::new(&with_mirror(&d)));
            let n = g.segs.len();
            assert_eq!(t.segs.len(), 2 * n);
            let f = d.feeds(g.segs)[0];
            let field = wave(&GroundModel::PerfectConductor);
            let fed = apart(
                &answer(&g, &[(f, ONE)]),
                &answer(&t, &[(f, ONE), (f + n, -ONE)])[..n],
            );
            let lit = apart(
                &answer(&g, Excitation::Wave(&field)),
                &answer(&t, Excitation::Wave(&field))[..n],
            );
            hold(
                &mut red,
                &format!("mirror {} s{m} gap", d.name),
                fed,
                1.1e-13,
            );
            hold(
                &mut red,
                &format!("mirror {} s{m} wave", d.name),
                lit,
                7.1e-14,
            );
        }
    }
    none(&red);
}

/// `Γ` of the finite ground here at [`F`], computed outside the product (Python's `cmath`,
/// as in the path route's ground tests).
const GAMMA: Complex64 = Complex64::new(0.589_084_133_604_173_7, -0.075_554_038_583_340_69);

/// R12: every entry of the system over a finite ground is affine in `Γ`, anchored at free
/// space (0) and perfect ground (1), with the coefficient computed apart from the product.
/// That the coefficient is in every row, not that the model of the ground is right.
#[test]
fn every_entry_of_the_graphs_system_is_affine_in_the_reflection_coefficient() {
    let mut red = Vec::new();
    for d in over_ground() {
        for m in [1, 3] {
            let d = lifted(&d).refined(m);
            let of = |ground| Graph::new(&d.clone().on(ground)).system().m;
            let (free, perfect, finite) = (of(FREE), of(PERFECT), of(FINITE));
            let (mut off, mut size, mut image) = (0.0_f64, 0.0_f64, 0.0_f64);
            for ((a, b), c) in free.iter().zip(&perfect).zip(&finite) {
                for ((a, b), c) in a.iter().zip(b).zip(c) {
                    off = off.max((c - (a + GAMMA * (b - a))).norm());
                    size = size.max(c.norm());
                    image = image.max((b - a).norm());
                }
            }
            assert!(image > 1e-3 * size, "{}: no image", d.name);
            hold(
                &mut red,
                &format!("affine {} s{m}", d.name),
                off / size,
                2e-15,
            );
        }
    }
    none(&red);
}

// ---------------------------------------------------------------- a plane wave

/// The wave's value and slope at every site of every node row against quadrature of the
/// field over the site's section, in free space and over both grounds: the design's floors,
/// 2.6e-15 and 1.5e-15 of the largest.
#[test]
fn the_waves_value_and_slope_are_the_fields_integrals() {
    let mut red = Vec::new();
    for d in [dj_a(), dj_x(), ds(), dq_r()] {
        let low = lifted(&d);
        for (d, field) in [
            (&d, wave(&GroundModel::FreeSpace)),
            (&low, wave(&GroundModel::PerfectConductor)),
            (&low, wave(&low.clone().on(FINITE).model())),
        ] {
            let g = Graph::new(d);
            let (r, k) = (&g.route, k0());
            let (mut off, mut size) = ([0.0_f64; 2], [0.0_f64; 2]);
            for (at, take, _) in r.rows.iter().flat_map(|row| &row.sources) {
                let start = r.end_site((at.section, false)).obs;
                let length = g.graph.sections[at.section].length;
                let cuts: Vec<f64> = (0..=40).map(|i| length * f64::from(i) / 40.0).collect();
                let mut want = ZERO;
                panels(&cuts, &mut |s, w| {
                    let p = std::array::from_fn(|c| start.point[c] + start.dir[c] * s);
                    let x = at.s - s;
                    let kernel = match take {
                        Take::Value => (k * x.abs()).sin(),
                        Take::Slope => (k * x).cos() * x.signum(),
                    };
                    want += field.tangential(p, start.dir) * (w * kernel);
                });
                want *= Complex64::new(0.0, -2.0 * std::f64::consts::PI / crate::constants::ETA0)
                    * at.sign;
                let i = usize::from(*take == Take::Slope);
                size[i] = size[i].max(want.norm());
                off[i] = off[i].max((r.wave(at, *take, &field) - want).norm());
            }
            let size = size[0].max(size[1]);
            hold(
                &mut red,
                &format!("wave value {}", d.name),
                off[0] / size,
                2.6e-14,
            );
            hold(
                &mut red,
                &format!("wave slope {}", d.name),
                off[1] / size,
                1.5e-14,
            );
        }
    }
    none(&red);
}

/// G1 under a wave: a bent chain on the graph has the path route's currents, in free space
/// and (R13) over perfect and finite ground, both by elimination: to the
/// transverse term's quadrature, 3e-12.
#[test]
fn a_bent_chain_under_a_wave_is_the_path_route() {
    let mut red = Vec::new();
    for d in [straight(), dr_a(), bent3(), dl_a()] {
        for ground in [FREE, PERFECT, FINITE] {
            for m in [1, 3] {
                let d = lifted(&d).on(ground).refined(m);
                let field = wave(&d.model());
                let p = path_route(&d);
                let mut y = p.midpoint_vectors(Excitation::Wave(&field)).rhs;
                y.extend(p.extra_rows(Excitation::Wave(&field)).iter().map(|x| x.rhs));
                let x = path_system(&p, &[]).solve(&y);
                let got = answer(&Graph::new(&d), Excitation::Wave(&field));
                let what = format!("path = graph {} {ground:?} s{m}", d.name);
                hold(&mut red, &what, apart(&got, &x[..got.len()]), 1e-11);
            }
        }
    }
    none(&red);
}

/// G3 under a wave: no spelling of the cards moves a current: to the transverse
/// term's quadrature, 5e-12.
#[test]
fn a_wave_reads_the_same_in_any_spelling() {
    let mut red = Vec::new();
    for d in [dj_a(), dj_x(), ds(), dq_r()] {
        let field = wave(&GroundModel::FreeSpace);
        let mut all = spellings(&d).into_iter();
        let one = Graph::new(&all.next().expect("as it is"));
        let want = answer(&one, Excitation::Wave(&field));
        let worst = all
            .map(|o| {
                let g = Graph::new(&o);
                let x = answer(&g, Excitation::Wave(&field));
                let at = same_places(one.segs, g.segs);
                let x: Vec<Complex64> = at.iter().map(|&(i, sign)| x[i] * sign).collect();
                apart(&x, &want)
            })
            .fold(0.0, f64::max);
        hold(&mut red, &format!("wave spelling {}", d.name), worst, 1e-11);
    }
    none(&red);
}

/// A wave with no field along any wire is an answer, no current, and not a refused drive:
/// DJ-a's plane is `y = 0`, the wave comes along it with its field across it. No source at
/// all stays an error.
#[test]
fn a_wave_across_a_planar_junction_drives_nothing() {
    let of = |eta: f64| {
        let r = routed(&dj_a(), "", Some(&format!("EX 1 1 1 0 55 0 {eta}\n"))).r;
        largest(&r.currents)
    };
    let (along, across) = (of(0.0), of(90.0));
    println!("across the plane: {across:.1e} A of {along:.2e}");
    assert!(along > 1e-2 && across <= 1e-12 * along, "{across:e}");
    let g = Graph::new(&dj_a());
    let none: &[(usize, Complex64)] = &[];
    assert!(g.route.solve(&g.route.matrix(), none).is_err());
}

/// One plan serves every direction of a sweep, bit for bit the plan made for the direction
/// alone and the routed solve, loaded: free, over perfect and finite ground and on the
/// ground. The matrix handed in is a pulse fill, which a linear plan does not read.
#[test]
fn a_receive_plan_on_the_graph_answers_every_direction_as_its_own_solve() {
    let load = "LD 4 1 2 2 50 20\n";
    for d in [
        dj_a(),
        ds(),
        lifted(&dq_r()).on(PERFECT),
        lifted(&dj_a()).on(FINITE),
        dc_j(),
        dc_o(),
    ] {
        let (deck, segs) = guarded(&d.text(load, None));
        let ground = ground_of(&deck);
        let loads = crate::stamps::build_deck_stamps(&deck, &segs, F).diagonal;
        let linear = HallenBasis::Linear;
        let new = || {
            crate::plan_hallen_planewave(
                &segs,
                F,
                &ground,
                &loads,
                &loads,
                linear,
                crate::surface_wave::ReflectedField::ScalarImage,
            )
            .expect("plans")
        };
        let (shared, z) = (
            new(),
            crate::assemble_z_matrix_with_ground(&segs, F, &ground),
        );
        let mut before: Option<Vec<Complex64>> = None;
        for (theta, phi) in [(25, 10), (45, 50), (65, 10)] {
            let ex = format!("EX 1 1 1 0 {theta} {phi} 30\n");
            let (lit, _) = guarded(&d.text(load, Some(&ex)));
            let by = |plan| {
                crate::solve_hallen_planewave_planned(&lit, &segs, &z, F, plan).expect("solves")
            };
            let one = by(&shared);
            assert_eq!(one, by(&new()), "{} θ {theta}", d.name);
            assert_eq!(one, routed(&d, load, Some(&ex)).r.currents, "{}", d.name);
            assert!(before.is_none_or(|b| apart(&one, &b) > 1e-3));
            before = Some(one);
        }
    }
}

/// Printed, not judged: the received current at a segment against the integral of the
/// transmit current of 1 V there times the wave's field, at 1, 3 and 9 times the mesh. The
/// two agree in the limit only.
#[test]
fn a_received_current_on_the_graph_nears_the_transmit_currents_reaction() {
    for (d, at) in [
        (dj_a(), (2, 3)),
        (dj_n(), (2, 3)),
        (dq_r(), (2, 4)),
        (ds(), (1, 4)),
        (lifted(&dj_a()).on(PERFECT), (2, 3)),
        (lifted(&dj_a()).on(FINITE), (2, 3)),
    ] {
        let defect = [1, 3, 9].map(|m| {
            let d = d.clone().fed(&[at]).refined(m);
            let g = Graph::new(&d);
            let f = d.feeds(g.segs)[0];
            let (sys, field) = (g.system(), wave(&d.model()));
            let rx = sys.solve(&g.route.right_side(Excitation::Wave(&field)))[f];
            let tx = sys.solve(&g.route.right_side((&[(f, ONE)]).into()));
            let mut reaction = ZERO;
            for (p, s) in g.segs.iter().enumerate() {
                let h = s.length / 2.0;
                panels(&[-1.0, 0.0, 1.0], &mut |u, w| {
                    let r = std::array::from_fn(|c| s.midpoint[c] + s.direction[c] * u * h);
                    let e = field.tangential(r, s.direction);
                    reaction += sys.current(&tx, p, u) * e * (w * h);
                });
            }
            (rx - reaction).norm() / rx.norm()
        });
        let shown = defect.map(|x| format!("{x:.2e}"));
        println!("reciprocity {} {:?}: {shown:?}", d.name, d.ground);
        assert!(defect.iter().all(|x| x.is_finite()));
    }
}
