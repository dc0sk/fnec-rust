// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The content guard of the Hallén gate's registrations (FND-504/505): P8's bent
//! antennas (PR 8 spec §8.4) and the reserved families of PR 9 (PR 9 spec §7, §15.10):
//! F11 to F14, F16, F17 and the array family P9A.
//!
//! The Hallén gate's sixteen bent rows are under a prediction made before any linear
//! solve of them (`apps/nec-cli/tests/data/hallen-gate/holdout.toml`). Until that one
//! run is recorded no test may solve, in the linear basis, a deck that is one of those
//! antennas under another spelling. A list of file names cannot say that, so this
//! compares content: every test that builds a deck for a linear solve calls
//! [`assert_not_family_like`] on it first. The families of PR 9 differ in their ground,
//! their excitation and their feed, not only in their wires, so the check takes the
//! deck beside its segments, and the ground the solve is given: a test that hands a
//! solver function a perfect ground of its own over a deck without a `GN` card solves
//! F13's wire over that ground, whatever the cards say (PR 9 spec §18.R R1). A test that
//! hands the solver a wave of its own says where it comes from:
//! [`assert_not_family_like_under`] (§19.R R3).
//! [`assert_not_f15_like`] is the wires-only half.
//!
//! **What counts as like** (PR 9 spec §7): the same topology, every length, height over
//! ground and conductor spacing within 25 % of the family's, and every angle between
//! arms, to the ground or of incidence within 20°. Mesh, `GW` spelling and order,
//! reversal, radius, feed position, loads, a move along the ground, mirroring and a
//! rescaling with frequency do not exempt a deck. A conductor whose bends are all within
//! 20° counts as straight. Where the rule leaves a choice the guard takes the wider one:
//! the one-wire families are looked for on every conductor of a deck, whatever stands
//! beside it, and a pair is an array whichever wire is fed.
//!
//! One file, one table: a test target includes it by path and imports `Segment` beside
//! it, with `GroundModel` and `ground_model_from_deck`,
//!
//! ```ignore
//! use nec_solver::{ground_model_from_deck, GroundModel, Segment};
//! #[path = "support/f15_like.rs"]
//! mod f15_like;
//! ```
//!
//! It does not cover the binary run by hand.

use super::{ground_model_from_deck, GroundModel, Segment};
use nec_model::card::Card;
use nec_model::deck::NecDeck;

/// Speed of light in m/s, to turn lengths into wavelengths.
const C0: f64 = 299_792_458.0;

/// How far a bend, a slope or an incidence may be from the family's and still count as
/// the same, degrees.
const BEND_TOL_DEG: f64 = 20.0;

/// How far a length, a height or a spacing may be from the family's, as a share of the
/// family's.
const LENGTH_TOL: f64 = 0.25;

/// Two segment ends this close are one node, metres.
const NODE_TOL_M: f64 = 1e-6;

/// The registered families: straight sections in λ, and the bends between them in
/// degrees. Every one reads the same from either end, so a chain is compared once.
/// F15U and F15Z differ only in the side of the second bend, which is not compared.
pub const FAMILIES: [(&str, &[f64], &[f64]); 4] = [
    ("F15V", &[0.25, 0.25], &[60.0]),
    ("F15L", &[1.0, 1.0], &[90.0]),
    ("F15U", &[1.0, 1.0, 1.0], &[90.0, 90.0]),
    ("F15Z", &[1.0, 1.0, 1.0], &[90.0, 90.0]),
];

/// The half-wave wire of F11, F13, F14 and of F12's image problem, in λ.
const HALF_WAVE: f64 = 0.5;
/// F12's monopole, in λ.
const MONOPOLE: f64 = 0.25;
/// F13's and F14's height over the ground, in λ.
const HEIGHT: f64 = 0.25;
/// F16: its three straight arms, in λ, the first two in line and the third square to them.
const TEE: [f64; 3] = [0.25, 0.25, 0.125];
/// F17: its three runs of one radius, 1.25, 2.5 and 1.25 m at 29.9 MHz, in λ.
const STEPPED: [f64; 3] = [0.12467, 0.24934, 0.12467];

/// The array family P9A: two straight wires in free space, their lengths and their
/// spacing in λ and the angle between them in degrees.
pub const PAIRS: [(&str, [f64; 2], f64, f64); 3] = [
    ("DA-y", [0.5, 0.525], 0.15, 0.0),
    ("DA-n", [0.5, 0.525], 0.15, 45.0),
    ("DA-d", [0.5, 0.5], 0.25, 0.0),
];

/// One open chain: its straight sections in λ and the bends between them in degrees.
#[derive(Debug, Clone, PartialEq)]
pub struct Chain {
    pub sections: Vec<f64>,
    pub bends_deg: Vec<f64>,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

/// How the segments of a deck meet: the ends at each node, and the node of each end
/// (`2i` the start of segment i, `2i + 1` its end).
struct Nodes {
    ends: Vec<[f64; 3]>,
    at: Vec<Vec<usize>>,
    node: Vec<usize>,
}

fn nodes(segs: &[Segment]) -> Nodes {
    let ends: Vec<[f64; 3]> = segs.iter().flat_map(|s| [s.start, s.end]).collect();
    let mut points: Vec<[f64; 3]> = Vec::new();
    let mut at: Vec<Vec<usize>> = Vec::new();
    let mut node = Vec::with_capacity(ends.len());
    for (e, p) in ends.iter().enumerate() {
        let k = match points.iter().position(|q| dist(*p, *q) < NODE_TOL_M) {
            Some(k) => k,
            None => {
                points.push(*p);
                at.push(Vec::new());
                points.len() - 1
            }
        };
        at[k].push(e);
        node.push(k);
    }
    Nodes { ends, at, node }
}

/// The segments met from end `first` on, each by the end it is entered at, as far as a
/// free end or a node where more than two ends meet; and the last node.
fn walk_from(n: &Nodes, first: usize) -> (Vec<usize>, usize) {
    let mut entered = vec![first];
    loop {
        let leave = entered[entered.len() - 1] ^ 1;
        let k = n.node[leave];
        match n.at[k].as_slice() {
            [a, b] => {
                let next = if *a == leave { *b } else { *a };
                if next == first {
                    return (entered, k);
                }
                entered.push(next);
            }
            _ => return (entered, k),
        }
    }
}

/// The open conductor paths of a deck, whatever its `GW` cards, their order and their
/// senses: per path, the end each segment is entered at. A connected piece with a
/// junction of three or more ends, or a loop, is no conductor path and gives none.
fn walks(n: &Nodes) -> Vec<Vec<usize>> {
    let mut seen = vec![false; n.ends.len() / 2];
    let mut out = Vec::new();
    for first in (0..n.ends.len()).filter(|&e| n.at[n.node[e]].len() == 1) {
        if seen[first / 2] {
            continue;
        }
        let (walk, last) = walk_from(n, first);
        for e in &walk {
            seen[e / 2] = true;
        }
        if n.at[last].len() == 1 {
            out.push(walk);
        }
    }
    out
}

/// The sections of a walk. A section ends where the tangent turns by more than
/// 4.47e-5 rad against the piece before it (dot below 1 − 1e-9): `turned`'s tolerance in
/// `hallen_session.rs`. The solver also cuts a fine curve against each section's first
/// tangent (`straight_runs`, FND-515); this asks what antenna a deck is, and a curve of
/// unseen turns is the straight one, so it stays with the bends themselves.
fn chain_of(n: &Nodes, walk: &[usize], lambda: f64) -> Chain {
    let mut chain = Chain {
        sections: vec![0.0],
        bends_deg: Vec::new(),
    };
    let mut last: Option<[f64; 3]> = None;
    for &enter in walk {
        let (a, b) = (n.ends[enter], n.ends[enter ^ 1]);
        let len = dist(a, b);
        let t = [0, 1, 2].map(|i| (b[i] - a[i]) / len);
        if let Some(u) = last {
            let c = dot(u, t);
            if c < 1.0 - 1e-9 {
                chain.bends_deg.push(c.clamp(-1.0, 1.0).acos().to_degrees());
                chain.sections.push(0.0);
            }
        }
        *chain.sections.last_mut().expect("a section") += len / lambda;
        last = Some(t);
    }
    chain
}

/// The open chains of a deck, each compared once: every bent family reads the same from
/// either end.
pub fn chains(segs: &[Segment], freq_hz: f64) -> Vec<Chain> {
    let n = nodes(segs);
    walks(&n)
        .iter()
        .map(|w| chain_of(&n, w, C0 / freq_hz))
        .collect()
}

/// The registered family a chain is like, if any.
pub fn family_of(c: &Chain) -> Option<&'static str> {
    FAMILIES
        .iter()
        .find(|(_, sections, bends)| {
            c.sections.len() == sections.len()
                && c.bends_deg
                    .iter()
                    .zip(*bends)
                    .all(|(b, f)| (b - f).abs() <= BEND_TOL_DEG)
                && c.sections
                    .iter()
                    .zip(*sections)
                    .all(|(l, f)| (l - f).abs() <= LENGTH_TOL * f)
        })
        .map(|(name, _, _)| *name)
}

/// Panics if any conductor path of the deck is one of the registered bent antennas:
/// the same number of straight sections, every bend within 20° and every section's
/// length in wavelengths within 25 %. Mesh, `GW` spelling and order, reversal, radius,
/// feed, loads, position, orientation, mirroring and a rescaling with frequency do not
/// exempt a deck.
pub fn assert_not_f15_like(segs: &[Segment], freq_hz: f64) {
    for c in chains(segs, freq_hz) {
        if let Some(name) = family_of(&c) {
            panic!(
                "this deck is {name}-like (sections {:.4?} λ, bends {:.2?}°): registration P8 \
                 forbids a linear solve of it outside the one run (PR 8 spec §8.4)",
                c.sections, c.bends_deg
            );
        }
    }
}

/// One straight conductor: every bend of its path within [`BEND_TOL_DEG`]. Lengths in λ.
struct Straight {
    length: f64,
    from: [f64; 3],
    to: [f64; 3],
    /// The unit vector `from` → `to`.
    dir: [f64; 3],
    /// Each source gap on it: its segment and its phasor along `dir`.
    gaps: Vec<(usize, [f64; 2])>,
    /// Its runs of one radius, in walk order, in λ.
    runs: Vec<f64>,
}

impl Straight {
    fn mid(&self) -> [f64; 3] {
        [0, 1, 2].map(|i| 0.5 * (self.from[i] + self.to[i]))
    }
}

/// Whether `x` is within [`LENGTH_TOL`] of the family's `of`.
fn near(x: f64, of: f64) -> bool {
    (x - of).abs() <= LENGTH_TOL * of
}

/// Whether two lengths are a family's, in either order.
fn near_pair(a: f64, b: f64, of: [f64; 2]) -> bool {
    (near(a, of[0]) && near(b, of[1])) || (near(a, of[1]) && near(b, of[0]))
}

/// The angle between two lines, 0° to 90°, from the cosine between their directions.
fn line_angle(cos: f64) -> f64 {
    cos.abs().min(1.0).acos().to_degrees()
}

/// The closest approach of two straight pieces, endpoints included.
fn approach(a: (&[f64; 3], &[f64; 3]), b: (&[f64; 3], &[f64; 3])) -> f64 {
    let sub = |p: &[f64; 3], q: &[f64; 3]| [0, 1, 2].map(|i| p[i] - q[i]);
    let (u, v, w) = (sub(a.1, a.0), sub(b.1, b.0), sub(a.0, b.0));
    let on = |p: &[f64; 3], from: &[f64; 3], d: [f64; 3]| {
        (dot(sub(p, from), d) / dot(d, d)).clamp(0.0, 1.0)
    };
    let at = |from: &[f64; 3], d: [f64; 3], t: f64| [0, 1, 2].map(|i| from[i] + t * d[i]);
    let mut best = f64::INFINITY;
    // Every end against the other piece, then the interior point if there is one.
    for p in [a.0, a.1] {
        best = best.min(dist(*p, at(b.0, v, on(p, b.0, v))));
    }
    for p in [b.0, b.1] {
        best = best.min(dist(*p, at(a.0, u, on(p, a.0, u))));
    }
    let (uu, uv, vv) = (dot(u, u), dot(u, v), dot(v, v));
    let det = uu * vv - uv * uv;
    if det > 1e-9 * uu * vv {
        let s = (uv * dot(v, w) - vv * dot(u, w)) / det;
        let t = (uu * dot(v, w) - uv * dot(u, w)) / det;
        if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t) {
            best = best.min(dist(at(a.0, u, s), at(b.0, v, t)));
        }
    }
    best
}

/// What stands under the wires.
#[derive(PartialEq)]
enum Under {
    Nothing,
    Perfect,
    Finite,
}

/// The unit vector a wave from (θ, φ) degrees arrives from.
fn arrival([theta, phi]: [f64; 2]) -> [f64; 3] {
    let (t, p) = (theta.to_radians(), phi.to_radians());
    [t.sin() * p.cos(), t.sin() * p.sin(), t.cos()]
}

/// Whether a wave meets nothing under the wires: no ground, or a finite one within
/// [`LENGTH_TOL`] of free space (ε 1, σ 0), which reflects next to nothing. Only F11's
/// rule asks this: the other families are told apart by the ground as it is written.
fn like_free_space(ground: &GroundModel, freq_hz: f64) -> bool {
    match ground {
        GroundModel::FreeSpace => true,
        GroundModel::PerfectConductor => false,
        GroundModel::SimpleFiniteGround { eps_r, sigma } => {
            // σ / (ω ε₀), the imaginary part of the complex permittivity.
            let lossy = sigma / (2.0 * std::f64::consts::PI * freq_hz * 8.854_187_8e-12);
            (eps_r - 1.0).abs() <= LENGTH_TOL && lossy.abs() <= LENGTH_TOL
        }
    }
}

/// The reserved family of PR 9 a deck is like over `ground`, and why, if any. The deck
/// gives the sources; its `GN` card is not read. `waves` are the arrival directions,
/// (θ, φ) in degrees, of any plane wave the solve is given beside the deck's own `EX`.
pub fn reserved_family_of(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    freq_hz: f64,
    waves: &[[f64; 2]],
) -> Option<String> {
    let lambda = C0 / freq_hz;
    let n = nodes(segs);
    let under = match ground {
        GroundModel::FreeSpace => Under::Nothing,
        GroundModel::PerfectConductor => Under::Perfect,
        GroundModel::SimpleFiniteGround { .. } => Under::Finite,
    };
    // Each source card on its segment, along the segment; each incident direction.
    let mut sources: Vec<(usize, [f64; 2])> = Vec::new();
    let mut waves: Vec<[f64; 3]> = waves.iter().copied().map(arrival).collect();
    for card in &deck.cards {
        let Card::Ex(ex) = card else { continue };
        if (1..=3).contains(&ex.excitation_type) {
            // Every direction of an incidence sweep.
            for i in 0..ex.tag.max(1) {
                for j in 0..ex.segment.max(1) {
                    waves.push(arrival([
                        ex.voltage_real + f64::from(i) * ex.theta_inc,
                        ex.voltage_imag + f64::from(j) * ex.phi_inc,
                    ]));
                }
            }
            continue;
        }
        let at = segs
            .iter()
            .position(|s| s.tag == ex.tag && s.tag_index == ex.segment);
        if let Some(k) = at {
            sources.push((k, [ex.voltage_real, ex.voltage_imag]));
        }
    }

    let paths = walks(&n);
    let straight: Vec<Straight> = paths
        .iter()
        .filter_map(|walk| {
            let chain = chain_of(&n, walk, lambda);
            if chain.bends_deg.iter().any(|b| *b > BEND_TOL_DEG) {
                return None;
            }
            let (from, to) = (n.ends[walk[0]], n.ends[walk[walk.len() - 1] ^ 1]);
            let span = dist(from, to);
            let gaps = walk
                .iter()
                .flat_map(|e| {
                    let along = if e % 2 == 0 { 1.0 } else { -1.0 };
                    sources
                        .iter()
                        .filter(move |(k, _)| *k == e / 2)
                        .map(move |(k, v)| (*k, v.map(|x| along * x)))
                })
                .collect();
            let mut runs: Vec<f64> = Vec::new();
            let mut radius = None;
            for e in walk {
                let s = &segs[e / 2];
                if radius.map_or(true, |r: f64| (r - s.radius).abs() > 1e-9 * r) {
                    runs.push(0.0);
                    radius = Some(s.radius);
                }
                *runs.last_mut().expect("a run") += dist(s.start, s.end) / lambda;
            }
            Some(Straight {
                length: chain.sections.iter().sum(),
                from,
                to,
                dir: [0, 1, 2].map(|i| (to[i] - from[i]) / span),
                gaps,
                runs,
            })
        })
        .collect();

    for s in &straight {
        let slope = 90.0 - line_angle(s.dir[2]);
        let half_wave = near(s.length, HALF_WAVE);
        if like_free_space(ground, freq_hz) && half_wave {
            for w in &waves {
                let off = 90.0 - line_angle(dot(*w, s.dir));
                if off <= BEND_TOL_DEG {
                    return Some(format!(
                        "F11: a {:.4} λ wire in free space, a plane wave {off:.2}° off broadside",
                        s.length
                    ));
                }
            }
        }
        if under == Under::Nothing && half_wave {
            // F12's image problem: a monopole's gap and its image's, in phase.
            for (i, (k, v)) in s.gaps.iter().enumerate() {
                for (m, w) in &s.gaps[i + 1..] {
                    if k != m && v[0] * w[0] + v[1] * w[1] > 0.0 {
                        return Some(format!(
                            "F12: its image problem, a {:.4} λ wire with two gaps in phase",
                            s.length
                        ));
                    }
                }
            }
        }
        let grounded = under != Under::Nothing && s.from[2].abs().min(s.to[2].abs()) < NODE_TOL_M;
        if grounded && near(s.length, MONOPOLE) && 90.0 - slope <= BEND_TOL_DEG {
            return Some(format!(
                "F12: a {:.4} λ monopole on the ground, {:.2}° off vertical",
                s.length,
                90.0 - slope
            ));
        }
        let height = s.mid()[2].abs() / lambda;
        if under != Under::Nothing && half_wave && near(height, HEIGHT) && slope <= BEND_TOL_DEG {
            let name = if under == Under::Perfect {
                "F13"
            } else {
                "F14"
            };
            return Some(format!(
                "{name}: a {:.4} λ wire {height:.4} λ over the ground, {slope:.2}° off level",
                s.length
            ));
        }
        if s.runs.len() == 3 && s.runs.iter().zip(STEPPED).all(|(r, f)| near(*r, f)) {
            return Some(format!(
                "F17: a straight wire of three radius runs, {:.4?} λ",
                s.runs
            ));
        }
    }

    // The pairs: two straight wires alone in free space.
    let all_ends: usize = paths.iter().map(Vec::len).sum();
    if let ([a, b], true, Under::Nothing) = (straight.as_slice(), all_ends == segs.len(), &under) {
        let sep = [0, 1, 2].map(|i| b.mid()[i] - a.mid()[i]);
        let apart = dot(sep, sep).sqrt();
        let angle = line_angle(dot(a.dir, b.dir));
        let unit = sep.map(|x| x / apart);
        let square = |d: [f64; 3]| 90.0 - line_angle(dot(d, unit)) <= BEND_TOL_DEG;
        // What is left of a wire's direction in the mirror plane between them.
        let in_plane = |d: [f64; 3]| {
            let c = dot(d, unit);
            let q = [0, 1, 2].map(|i| d[i] - c * unit[i]);
            let len = dot(q, q).sqrt();
            q.map(|x| x / len)
        };
        let feed = |s: &Straight| {
            s.gaps
                .iter()
                .fold([0.0, 0.0], |t, (_, v)| [t[0] + v[0], t[1] + v[1]])
        };
        if near_pair(a.length, b.length, [HALF_WAVE; 2])
            && near(0.5 * apart / lambda, HEIGHT)
            && square(a.dir)
            && square(b.dir)
        {
            let c = dot(in_plane(a.dir), in_plane(b.dir));
            let (v, w) = (feed(a), feed(b));
            if line_angle(c) <= BEND_TOL_DEG && c.signum() * (v[0] * w[0] + v[1] * w[1]) < 0.0 {
                return Some(format!(
                    "F13: its image problem, two half-wave wires {:.4} λ from the plane between \
                     them, fed in opposition",
                    0.5 * apart / lambda
                ));
            }
        }
        // Fed in opposition, two like wires are the image problem of one wire over a
        // perfect ground (DG-a's, cleared; F13's above), not DA-d.
        let opposed = {
            let (v, w) = (feed(a), feed(b));
            let c = dot(a.dir, b.dir).signum();
            let sum = [v[0] + c * w[0], v[1] + c * w[1]];
            let norm = |x: [f64; 2]| x[0].hypot(x[1]);
            norm(v) > 0.0 && norm(sum) <= LENGTH_TOL * norm(v)
        };
        let spacing = approach((&a.from, &a.to), (&b.from, &b.to)) / lambda;
        for (name, lengths, d, turn) in PAIRS {
            if near_pair(a.length, b.length, lengths)
                && near(spacing, d)
                && (angle - turn).abs() <= BEND_TOL_DEG
                && !(name == "DA-d" && opposed)
            {
                return Some(format!(
                    "{name}: two wires of {:.4} and {:.4} λ, {spacing:.4} λ apart, {angle:.2}° \
                     between them",
                    a.length, b.length
                ));
            }
        }
    }

    // F16: three straight arms from one node to three free ends.
    for at in n.at.iter().filter(|at| at.len() == 3) {
        let arms: Option<Vec<(f64, [f64; 3])>> = at
            .iter()
            .map(|e| {
                let (walk, last) = walk_from(&n, *e);
                let c = chain_of(&n, &walk, lambda);
                let (p, q) = (n.ends[*e], n.ends[walk[walk.len() - 1] ^ 1]);
                let span = dist(p, q);
                (n.at[last].len() == 1 && c.bends_deg.iter().all(|b| *b <= BEND_TOL_DEG)).then(
                    || {
                        let dir = [0, 1, 2].map(|i| (q[i] - p[i]) / span);
                        (c.sections.iter().sum(), dir)
                    },
                )
            })
            .collect();
        let Some(arms) = arms else { continue };
        for stub in 0..3 {
            let (a, b, c) = (&arms[(stub + 1) % 3], &arms[(stub + 2) % 3], &arms[stub]);
            let turn = |p: [f64; 3], q: [f64; 3]| dot(p, q).clamp(-1.0, 1.0).acos().to_degrees();
            if near(a.0, TEE[0])
                && near(b.0, TEE[1])
                && near(c.0, TEE[2])
                && 180.0 - turn(a.1, b.1) <= BEND_TOL_DEG
                && (turn(a.1, c.1) - 90.0).abs() <= BEND_TOL_DEG
                && (turn(b.1, c.1) - 90.0).abs() <= BEND_TOL_DEG
            {
                return Some(format!(
                    "F16: a T of arms {:.4} and {:.4} λ and a stub of {:.4} λ",
                    a.0, b.0, c.0
                ));
            }
        }
    }
    None
}

/// Panics if the deck is one of the registered or reserved antennas in another spelling
/// ([`assert_not_f15_like`] and [`reserved_family_of`]). Every test calls it on a deck
/// before it solves that deck in the linear basis, with the ground the solve is given.
/// The deck's own `GN` card is asked too where it says something else: the session reads
/// its ground from the card, whatever the caller filled its matrix with.
pub fn assert_not_family_like(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    freq_hz: f64,
) {
    assert_not_family_like_under(deck, segs, ground, freq_hz, &[]);
}

/// [`assert_not_family_like`] for a solve that is given a plane wave the deck does not
/// carry: `waves` are the arrival directions, (θ, φ) in degrees, of every one of them.
/// The deck's own `EX` cards, sweep rows included, are asked as well.
pub fn assert_not_family_like_under(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    freq_hz: f64,
    waves: &[[f64; 2]],
) {
    assert_not_f15_like(segs, freq_hz);
    for ground in [ground, &ground_model_from_deck(deck)] {
        if let Some(what) = reserved_family_of(deck, segs, ground, freq_hz, waves) {
            panic!(
                "this deck is family-like, {what}: a reserved antenna of the Hallén gate is not \
                 solved in the linear basis outside its registration's one run (PR 9 spec §7)"
            );
        }
    }
}
