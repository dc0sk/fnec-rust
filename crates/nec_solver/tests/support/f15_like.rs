// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The content guard of registration P8 (FND-504/505; PR 8 spec §8.4).
//!
//! The Hallén gate's sixteen bent rows are under a prediction made before any linear
//! solve of them (`apps/nec-cli/tests/data/hallen-gate/holdout.toml`). Until that one
//! run is recorded no test may solve, in the linear basis, a deck that is one of those
//! antennas under another spelling. A list of file names cannot say that, so this
//! compares content: every test that builds a bent deck for a linear solve calls
//! [`assert_not_f15_like`] on it first.
//!
//! One file, one table: a test target includes it by path and imports `Segment` beside
//! it,
//!
//! ```ignore
//! use nec_solver::Segment;
//! #[path = "support/f15_like.rs"]
//! mod f15_like;
//! ```
//!
//! It does not cover the binary run by hand.

use super::Segment;

/// Speed of light in m/s, to turn lengths into wavelengths.
const C0: f64 = 299_792_458.0;

/// How far a bend may be from the family's and still count as the same, degrees.
const BEND_TOL_DEG: f64 = 20.0;

/// How far a section's length may be from the family's, as a share of the family's.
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

/// One open chain: its straight sections in λ and the bends between them in degrees.
#[derive(Debug, Clone, PartialEq)]
pub struct Chain {
    pub sections: Vec<f64>,
    pub bends_deg: Vec<f64>,
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

/// The open chains of a deck, whatever its `GW` cards, their order and their senses.
/// A connected piece with a junction of three or more ends, or a loop, is no conductor
/// path and gives none. A section ends where the tangent turns by more than
/// `section_starts`' tolerance in `hallen_session.rs` (dot below 1 − 1e-9).
pub fn chains(segs: &[Segment], freq_hz: f64) -> Vec<Chain> {
    // The node of each segment end: `node[2i]` the start of segment i, `node[2i + 1]`
    // its end.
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

    let mut seen = vec![false; segs.len()];
    let mut out = Vec::new();
    for first in (0..ends.len()).filter(|&e| at[node[e]].len() == 1) {
        if seen[first / 2] {
            continue;
        }
        // Walk from this free end to the other: (length, tangent) per segment.
        let mut walk: Vec<(f64, [f64; 3])> = Vec::new();
        let mut enter = first;
        let open = loop {
            let leave = enter ^ 1;
            seen[enter / 2] = true;
            let len = dist(ends[enter], ends[leave]);
            let t = [0, 1, 2].map(|i| (ends[leave][i] - ends[enter][i]) / len);
            walk.push((len, t));
            match at[node[leave]].as_slice() {
                [_] => break true,
                [a, b] => enter = if *a == leave { *b } else { *a },
                _ => break false,
            }
        };
        if !open {
            continue;
        }
        let lambda = C0 / freq_hz;
        let mut chain = Chain {
            sections: vec![0.0],
            bends_deg: Vec::new(),
        };
        let mut last: Option<[f64; 3]> = None;
        for (len, t) in walk {
            if let Some(u) = last {
                let dot = u[0] * t[0] + u[1] * t[1] + u[2] * t[2];
                if dot < 1.0 - 1e-9 {
                    chain
                        .bends_deg
                        .push(dot.clamp(-1.0, 1.0).acos().to_degrees());
                    chain.sections.push(0.0);
                }
            }
            *chain.sections.last_mut().expect("a section") += len / lambda;
            last = Some(t);
        }
        out.push(chain);
    }
    out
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
