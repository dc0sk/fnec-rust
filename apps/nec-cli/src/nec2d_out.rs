// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! `--output-format nec2d` (PAR-011): fnec's solve printed in NEC-2D's layout.
//!
//! [`nec_report::nec2d`] formats; this builds what it formats from the deck, its
//! own geometry and the points the solve returned. Nothing here solves: every
//! number is a deck value, a geometric fact about the deck's segments, or a field
//! of a `PointReport`. What NEC-2 computes from the geometry for its own
//! bookkeeping — segment connection data, junction lists, the symmetry flag — is
//! reproduced from NEC-2's `CONNECT` and `DATAGN` (`nec2dx.f`), so the tables read
//! as the kernel's would.
//!
//! What NEC-2's output would print and fnec cannot (yet) produce is refused before
//! the solve, by [`check_admissible`], so a partial block never reaches a reader
//! that takes it as the kernel's. A point the device solves still takes the CPU
//! pattern, which keeps the field components the report prints (FND-357,
//! `OutputFormat::pattern_fields`), so the late field-component check in `render`
//! is a tripwire, not a path.

use crate::solve_session::{sommerfeld_requested, surface_wave_in_solve, GroundSolver, SolverMode};
use nec_model::card::Card;
use nec_model::deck::{NecDeck, ProgramCard};
use nec_report::nec2d::{
    CurrentRow, EchoCard, Environment, FeedRow, LoadRow, PatternRequest, Point, Run, SegmentRow,
    Structure, StructureLine, WireRow,
};
use nec_report::PointReport;
use nec_solver::geometry::Segment;

/// The run's options that decide whether the NEC-2D layout can print it.
pub(crate) struct RunOptions {
    pub(crate) sweep_config: bool,
    pub(crate) loads_config: bool,
    pub(crate) hosts: bool,
    pub(crate) solver_mode: SolverMode,
    pub(crate) ground_solver: GroundSolver,
    pub(crate) hallen_basis: nec_solver::HallenBasis,
}

/// One solved frequency, as the report needs it.
pub(crate) struct SolvedPoint {
    pub(crate) report: PointReport,
    pub(crate) elapsed_s: f64,
    pub(crate) on_device: bool,
    /// The ground's surface wave was in the solve.
    pub(crate) surface_wave: bool,
}

/// What NEC-2's card machine would execute that fnec's one solve per deck does
/// not, or what its output would print that fnec does not compute: refused
/// before solving. Every refusal of a NEC-2D run is here, the options' and the
/// cards'.
pub(crate) fn check_admissible(deck: &NecDeck, options: &RunOptions) -> Result<(), String> {
    // The inputs the layout cannot echo: frequencies or loads from outside the
    // deck, and a remote solve. `--exec gpu` is not one: the device may solve the
    // point and the pattern runs on the CPU (FND-357).
    let outside = if options.sweep_config {
        Some("--sweep-config")
    } else if options.loads_config {
        Some("--loads-config")
    } else if options.hosts {
        Some("--hosts")
    } else {
        None
    };
    if let Some(flag) = outside {
        return Err(format!(
            "--output-format nec2d cannot be combined with {flag}: the NEC-2D output \
             echoes the deck's own cards and needs the CPU pattern (PAR-011)"
        ));
    }
    // Off the linear basis, whose solve has the surface wave in it (FND-526),
    // the surface-wave correction is a one-port ΔZ added to the feedpoint
    // impedance alone; the currents, the power and the pattern are the
    // reflection-coefficient solve's, and NEC-2's feed row derives Z from V and I.
    // No block printed from that run can be self-consistent, so it is refused on
    // the request — the same test the feedpoint rows apply the correction on, and
    // geometry-independent: a deck whose request would be declined loses nothing,
    // its result is the plain run (FND-286).
    let ground = nec_solver::ground_model_from_deck(deck);
    if sommerfeld_requested(options.solver_mode, options.ground_solver, &ground).is_some()
        && !surface_wave_in_solve(options.solver_mode, options.hallen_basis)
    {
        return Err(
            "--output-format nec2d cannot be combined with --ground-solver sommerfeld \
             over a finite ground in this basis: the correction adds the surface wave to the feedpoint \
             impedance alone, and the NEC-2D report's currents, power and pattern — and the \
             impedance NEC-2 derives from V and I — would describe the uncorrected solve \
             (FND-286). Use --output-format text or json for the corrected impedance, or \
             the default basis or --solver mpie, which put the surface wave \
             into the whole solve"
                .to_string(),
        );
    }
    let wave = options.solver_mode == SolverMode::Mpie
        || options.ground_solver == GroundSolver::Sommerfeld;
    let refuse = |what: String| {
        Err(format!(
            "--output-format nec2d: {what}, which the NEC-2D output cannot print yet (PAR-011)"
        ))
    };
    let last_gn = (deck.cards.iter()).rposition(|c| matches!(c, Card::Gn(_)));
    for (i, card) in deck.cards.iter().enumerate() {
        match card {
            Card::Ga(_) | Card::Gh(_) | Card::Gc(_) => {
                return refuse("a wire arc, helix or taper (GA, GH, GC)".to_string())
            }
            Card::Tl(_) | Card::Nt(_) => {
                return refuse(
                    "a transmission line or network (TL, NT), whose loss fnec does not separate"
                        .to_string(),
                )
            }
            Card::Pt(_) => return refuse("a current print control (PT)".to_string()),
            Card::Nh(_) => return refuse("a near magnetic field (NH)".to_string()),
            // NEC-2 heads and solves `GN 2` as Sommerfeld's ground, so only a solve
            // with the surface wave in it may print one. The last `GN` is the ground.
            Card::Gn(g) if g.ground_type == 2 && !wave && last_gn == Some(i) => {
                return Err(
                    "--output-format nec2d: the deck asks for a Sommerfeld ground (GN 2), which \
                     this run solves by its reflection coefficient. Leave out --ground-solver \
                     rcm, --hallen-basis pulse and --solver, or use GN 0"
                        .to_string(),
                )
            }
            Card::Ex(ex) if ex.excitation_type != 0 => {
                return refuse(format!(
                    "an excitation of type {} (only EX 0, a voltage source, so far)",
                    ex.excitation_type
                ))
            }
            Card::Ld(ld) if matches!(ld.load_type, 2 | 3) => {
                return refuse("a per-length RLC load (LD 2, LD 3)".to_string())
            }
            _ => {}
        }
    }
    // FND-309: NEC-2 prints its INPUT IMPEDANCE DATA table when EX I4's units
    // digit asks for it and the FR card sweeps two or more frequencies.
    let sweeps = deck
        .cards
        .iter()
        .any(|c| matches!(c, Card::Fr(fr) if fr.steps > 1));
    if sweeps && nec_solver::input_impedance_print(deck).is_some() {
        return refuse(
            "an input-impedance table over the sweep (EX I4 units digit 1, FR I2 > 1)".to_string(),
        );
    }
    // One execution, as fnec solves: one FR, then exactly one card that executes
    // (RP, NE or XQ), and nothing after it but EN.
    let cards = &deck.program_cards;
    let fr = cards.iter().filter(|c| c.mnemonic == "FR").count();
    if fr > 1 {
        return refuse("more than one FR card".to_string());
    }
    let exec: Vec<usize> = cards
        .iter()
        .enumerate()
        .filter(|(_, c)| matches!(c.mnemonic.as_str(), "RP" | "NE" | "XQ"))
        .map(|(k, _)| k)
        .collect();
    let [one] = exec.as_slice() else {
        return refuse(format!(
            "{} cards that execute (RP, NE, XQ), where fnec solves a deck once",
            exec.len()
        ));
    };
    if cards[one + 1..].iter().any(|c| c.mnemonic != "EN") {
        return refuse("a card after the one that executes, other than EN".to_string());
    }
    // A NEC-2D report is built whole, as one string, so unlike the text report it
    // cannot print a frequency and drop it: every frequency's tables are held
    // until the last is solved (measured 237 MB per frequency of a 1e6-point
    // grid, FND-332). The rows of the whole report are capped at the constant
    // that bounds one point's grid, so a report is at most about 120 MB.
    let (grid, _) = nec_solver::validate::deck_grid_points(deck);
    let freqs = deck
        .cards
        .iter()
        .find_map(|c| match c {
            Card::Fr(fr) => Some(u64::from(fr.steps.max(1))),
            _ => None,
        })
        .unwrap_or(1);
    let rows = grid.saturating_mul(freqs);
    if rows > nec_solver::validate::MAX_GRID_POINTS {
        return Err(format!(
            "--output-format nec2d: this deck asks for {grid} observation points at each of \
             {freqs} frequencies, {rows} rows in all, and the NEC-2D report is built whole \
             in memory, so it is limited to {} rows (FND-332). Reduce the grid or the \
             frequency count, split the deck into several runs, or use --output-format text, \
             which prints each frequency as it goes",
            nec_solver::validate::MAX_GRID_POINTS
        ));
    }
    if let Some(rp) = cards.iter().find(|c| c.mnemonic == "RP") {
        let (ints, _) = rp.fields;
        let xnda = ints[3];
        let (x, n, d, a) = (xnda / 1000 % 10, xnda / 100 % 10, xnda / 10 % 10, xnda % 10);
        if ints[0] != 0 {
            return refuse("a ground-wave pattern (RP I1 != 0)".to_string());
        }
        if x != 1 {
            return refuse("major/minor-axis gains (RP XNDA X = 0)".to_string());
        }
        if n != 0 {
            return refuse("a normalized gain table (RP XNDA N != 0)".to_string());
        }
        if d != 0 {
            return refuse("directive gain (RP XNDA D = 1)".to_string());
        }
        if a == 2 {
            return refuse("a pattern whose print is suppressed (RP XNDA A = 2)".to_string());
        }
    }
    Ok(())
}

/// The comment cards' text as NEC-2 reads it: columns 3 to 78 of each `CM`/`CE`
/// card before the geometry, tabs and all. A `#`- or space-led line is no card
/// (nec2c's `load_line`, FND-329), by the parser's own rule.
fn comments(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if nec_parser::is_comment_line(line)
            || line.trim().is_empty()
            || line.trim_start().starts_with('\'')
        {
            continue;
        }
        // The card's name by the parser's own rule: columns 1–2 (FND-500).
        let (mnemonic, rest) = nec_parser::split_card(line);
        let head = mnemonic.to_ascii_uppercase();
        if head != "CM" && head != "CE" {
            break;
        }
        out.push(rest.to_string());
        if head == "CE" {
            break;
        }
    }
    out
}

/// NEC-2's connection data for the deck's segments (`CONNECT`): for each end, the
/// first other segment — searched from the next one up, wrapping round — with an
/// end within 1e-3 of the segment's length (by the sum of coordinate differences);
/// signed `-j` for a join to `j`'s first end at this first end, `+j` for its
/// second, and the other way round at the second end; the segment's own number
/// where an end touches a ground plane; 0 when free.
fn connections(segs: &[Segment], ground: bool) -> Vec<(i64, i64)> {
    let n = segs.len();
    let sep =
        |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let s = &segs[i];
        let slen = s.length * nec_solver::geometry::NEC_SMIN;
        let search = |p: [f64; 3], first_end_sign: i64| -> i64 {
            for k in 1..n {
                let j = (i + k) % n;
                if sep(p, segs[j].start) <= slen {
                    return first_end_sign * (j as i64 + 1);
                }
                if sep(p, segs[j].end) <= slen {
                    return -first_end_sign * (j as i64 + 1);
                }
            }
            0
        };
        let touches = |p: [f64; 3]| ground && p[2].abs() <= slen;
        let icon1 = if touches(s.start) {
            i as i64 + 1
        } else {
            search(s.start, -1)
        };
        let icon2 = if touches(s.end) {
            i as i64 + 1
        } else {
            search(s.end, 1)
        };
        out.push((icon1, icon2));
    }
    out
}

/// NEC-2's junctions of three or more segment ends, as `CONNECT` walks them:
/// from each end of segment `J`, follow the connection data from segment to
/// segment — a join to the next one's first end keeps the end sign, a join to its
/// second end flips it — until the walk returns to `J`. A walk that meets a
/// lower-numbered segment was printed from there; one that ends at a free or
/// grounded end is no ring. `-j` names a first end, `+j` a second.
fn junctions(icon: &[(i64, i64)]) -> Vec<Vec<i64>> {
    let mut out = Vec::new();
    for j in 1..=icon.len() as i64 {
        for start_end in [-1_i64, 1] {
            let mut jco = vec![start_end * j];
            let mut jend = start_end;
            let own = icon[j as usize - 1];
            let mut ix = if start_end < 0 { own.0 } else { own.1 };
            let ring = loop {
                if ix == 0 || ix == j || ix > 10_000 {
                    break false;
                }
                if ix < 0 {
                    ix = -ix;
                } else {
                    jend = -jend;
                }
                if ix == j {
                    break true;
                }
                if ix < j || jco.len() >= 30 {
                    break false;
                }
                jco.push(ix * jend);
                let c = icon[ix as usize - 1];
                ix = if jend == 1 { c.1 } else { c.0 };
            };
            if ring && jco.len() >= 3 {
                out.push(jco);
            }
        }
    }
    out
}

/// The structure table, the segmentation and NEC-2's symmetry bookkeeping.
pub(crate) fn structure(text: &str, deck: &NecDeck) -> Result<(Structure, Vec<Segment>), String> {
    let segs = nec_solver::build_deck_geometry(deck).map_err(|e| e.to_string())?;
    let ge_flag = deck
        .cards
        .iter()
        .find_map(|c| match c {
            Card::Ge(g) => Some(g.ground_reflection_flag),
            _ => None,
        })
        .unwrap_or(0);
    let mut lines = Vec::new();
    // NP and IPSYM as DATAGN keeps them: a wire resets the cell to the whole
    // structure; a reflection makes the structure so far the cell.
    let (mut np, mut ipsym) = (0_u32, 0_i32);
    let count = |upto: usize| -> Result<u32, String> {
        // Before the first wire there are no segments (and no geometry to build).
        if !deck.cards[..upto].iter().any(|c| matches!(c, Card::Gw(_))) {
            return Ok(0);
        }
        let mut prefix = NecDeck::new();
        prefix.cards = deck.cards[..upto].to_vec();
        Ok(nec_solver::build_deck_geometry(&prefix)
            .map_err(|e| e.to_string())?
            .len() as u32)
    };
    for (k, card) in deck.cards.iter().enumerate() {
        match card {
            Card::Gw(w) => {
                let before = count(k)?;
                lines.push(StructureLine::Wire(WireRow {
                    tag: w.tag,
                    start: w.start,
                    end: w.end,
                    radius: w.radius,
                    segments: w.segments,
                    first: before + 1,
                    last: before + w.segments,
                }));
                np = before + w.segments;
                ipsym = 0;
            }
            Card::Gm(m) => lines.push(StructureLine::Moved {
                i1: i64::from(m.tag_increment),
                i2: i64::from(m.repeat_count),
                reals: [
                    m.rot_x_deg,
                    m.rot_y_deg,
                    m.rot_z_deg,
                    m.translate_x,
                    m.translate_y,
                    m.translate_z,
                    f64::from(m.start_tag),
                ],
            }),
            Card::Gx(x) => {
                np = count(k)?;
                ipsym = if x.z { 2 } else { 1 };
                lines.push(StructureLine::Reflected {
                    axes: [x.x, x.y, x.z],
                    tag_increment: i64::from(x.tag_increment),
                });
            }
            Card::Gr(r) => {
                np = count(k)?;
                ipsym = -1;
                lines.push(StructureLine::Rotated {
                    copies: i64::from(r.occurrences),
                    tag_increment: i64::from(r.tag_increment),
                });
            }
            Card::Gs(s) => lines.push(StructureLine::Scaled(s.scale)),
            _ => {}
        }
    }
    let n = segs.len() as u32;
    if np == n {
        ipsym = 0;
    }
    // A wire end touches the ground only where GE asks for it (I1 >= 1).
    let icon = connections(&segs, ge_flag >= 1);
    let segments = segs
        .iter()
        .zip(&icon)
        .map(|(s, &(icon1, icon2))| {
            let d = [
                s.end[0] - s.start[0],
                s.end[1] - s.start[1],
                s.end[2] - s.start[2],
            ];
            SegmentRow {
                centre: s.midpoint,
                length: s.length,
                alpha_deg: (d[2] / s.length).clamp(-1.0, 1.0).asin().to_degrees(),
                beta_deg: if d[0] == 0.0 && d[1] == 0.0 {
                    0.0
                } else {
                    d[1].atan2(d[0]).to_degrees()
                },
                radius: s.radius,
                icon1,
                icon2,
                tag: s.tag,
            }
        })
        .collect();
    Ok((
        Structure {
            comments: comments(text),
            lines,
            ge_flag,
            symmetric_cell: np,
            symmetry_flag: ipsym,
            junctions: junctions(&icon),
            segments,
        },
        segs,
    ))
}

fn echo_card(c: &ProgramCard) -> EchoCard {
    let (ints, floats) = c.fields;
    EchoCard {
        mnemonic: c.mnemonic.clone(),
        ints,
        floats,
    }
}

/// The echo before and after execution. The kernel reads the end of the file as
/// `EN`, and echoes an `EN` with the previous card's fields (pinned against it in
/// `tests/par011_card_echo.rs`).
fn echoes(deck: &NecDeck) -> (Vec<EchoCard>, Vec<EchoCard>, bool) {
    let cards = &deck.program_cards;
    let exec = cards
        .iter()
        .position(|c| matches!(c.mnemonic.as_str(), "RP" | "NE" | "XQ"))
        .expect("check_admissible requires one");
    let before: Vec<EchoCard> = cards[..=exec].iter().map(echo_card).collect();
    let last = before.last().expect("one card").clone();
    let en = EchoCard {
        mnemonic: "EN".to_string(),
        ..last
    };
    let from_end_of_file = cards.last().map_or(true, |c| c.mnemonic != "EN");
    (before, vec![en], from_end_of_file)
}

/// NEC-2's loading table rows from the deck's `LD` cards.
fn load_rows(deck: &NecDeck, segs: &[Segment]) -> Vec<LoadRow> {
    deck.cards
        .iter()
        .filter_map(|c| match c {
            Card::Ld(ld) => Some(ld),
            _ => None,
        })
        .map(|ld| {
            let (values, kind) = match ld.load_type {
                0 => ([ld.f1, ld.f2, ld.f3, 0.0, 0.0, 0.0], " SERIES "),
                1 => ([ld.f1, ld.f2, ld.f3, 0.0, 0.0, 0.0], "PARALLEL"),
                4 => ([0.0, 0.0, 0.0, ld.f1, ld.f2, 0.0], "FIXED IMPEDANCE "),
                _ => ([0.0, 0.0, 0.0, 0.0, 0.0, ld.f1], "  WIRE  "),
            };
            LoadRow {
                tag: i64::from(ld.tag),
                from: i64::from(ld.seg_first),
                thru: i64::from(ld.seg_last),
                segments: segs
                    .iter()
                    .filter(|s| {
                        nec_solver::deck_segment_in_range(s, ld.tag, ld.seg_first, ld.seg_last)
                    })
                    .map(|s| s.abs_index)
                    .collect(),
                values,
                kind,
            }
        })
        .collect()
}

/// The ground a point was solved over; `surface_wave` says that the solve had the whole
/// Sommerfeld field in it, which NEC-2 heads differently from the `GN 0` of the deck.
fn environment(deck: &NecDeck, freq_hz: f64, surface_wave: bool) -> Environment {
    let gn = deck.cards.iter().rev().find_map(|c| match c {
        Card::Gn(g) => Some(g),
        _ => None,
    });
    match gn {
        None => Environment::FreeSpace,
        Some(g) if g.ground_type == -1 => Environment::FreeSpace,
        Some(g) if g.ground_type == 1 => Environment::PerfectGround,
        Some(_) => {
            // The medium the solve uses, from the solver's one reading of the card:
            // this was a second reader with its own default (0, 0) against the
            // solver's (13, 0.005), so the report of a bare `GN 0` named a medium
            // the solve did not use (FND-371).
            let nec_solver::GroundModel::SimpleFiniteGround { eps_r, sigma } =
                nec_solver::ground_model_from_deck(deck)
            else {
                return Environment::FreeSpace;
            };
            // What the solve uses, from the solver's one copy of the rule: this was a
            // second copy that missed the negative-σ form (FND-194) and printed
            // −5 S/m and 13 + j6329 for `GN 0 0 0 0 13 -5`, where nec2c prints
            // 3.950E-03 and 13 − j5 (FND-303).
            Environment::FiniteGround {
                eps_r,
                sigma: nec_solver::sommerfeld::conductivity_s_per_m(freq_hz, sigma),
                complex: nec_solver::sommerfeld::complex_permittivity(freq_hz, eps_r, sigma),
                // What was solved: a mesh too coarse for the wave is solved without.
                sommerfeld: surface_wave,
            }
        }
    }
}

/// The index of the deck segment `(tag, segment)` names, NEC-2's number less one.
fn global(segs: &[Segment], tag: usize, seg: usize) -> Option<usize> {
    segs.iter()
        .position(|s| s.tag as usize == tag && s.tag_index as usize == seg)
}

/// The pattern request of the deck's `RP`, and its average gain when asked.
fn pattern_request(deck: &NecDeck, report: &PointReport) -> Option<PatternRequest> {
    let rp = deck.program_cards.iter().find(|c| c.mnemonic == "RP")?;
    let (ints, floats) = rp.fields;
    let a = ints[3] % 10;
    let average = (a != 0).then(|| {
        // The solid angle averaged over, in units of π, as 4nec2's kernel prints
        // it: the directions the request covers, each counted once — a θ range
        // through negative angles covers the same polar band twice.
        let (nth, nph) = (f64::from(ints[1]), f64::from(ints[2]));
        let (th0, dth, dph) = (floats[0], floats[2], floats[3]);
        let th1 = th0 + (nth - 1.0) * dth;
        let (lo, hi) = if th0 < 0.0 {
            (0.0, (-th0).max(th1))
        } else {
            (th0, th1)
        };
        let span_phi = ((nph - 1.0) * dph).min(360.0).to_radians();
        let band = lo.to_radians().cos() - hi.min(180.0).to_radians().cos();
        // fnec's average power gain is already linear.
        (
            report.avg_power_gain.unwrap_or(0.0),
            span_phi * band / std::f64::consts::PI,
        )
    });
    Some(PatternRequest {
        axes: ints[3] / 1000 % 10,
        directive: ints[3] / 10 % 10 != 0,
        average,
    })
}

/// The line a report carries when the device solved any of its points: its
/// currents are f32, and the last digits printed are not significant (FND-357).
pub(crate) const DEVICE_SOLVE_NOTE: &str =
    "SOLVED ON THE GPU IN SINGLE PRECISION: THE LAST DIGITS PRINTED ARE NOT SIGNIFICANT";

/// The whole report: one block per solved point (`elapsed` in seconds each, and
/// whether the device solved it).
pub(crate) fn render(
    text: &str,
    deck: &NecDeck,
    points: &[SolvedPoint],
    run_time_s: f64,
) -> Result<String, String> {
    // NEC-2 solves `GN 2` as Sommerfeld's ground: a mesh too coarse for the surface wave
    // was solved without it, and is refused as a run that asked for that is.
    let gn = (deck.cards.iter().rev()).find_map(|c| match c {
        Card::Gn(g) => Some(g.ground_type),
        _ => None,
    });
    if gn == Some(2) && points.iter().any(|p| !p.surface_wave) {
        return Err(
            "--output-format nec2d: the deck asks for a Sommerfeld ground (GN 2), and a wire \
             has segments more than 5 times as long as it is high above the ground, too long \
             for it. Give the wire more segments, or use --solver mpie or GN 0"
                .to_string(),
        );
    }
    let (structure, segs) = structure(text, deck)?;
    let (before, after, en_from_end_of_file) = echoes(deck);
    let loads = load_rows(deck, &segs);
    let mut blocks = Vec::new();
    for point in points {
        let report = &point.report;
        let lambda = nec_solver::constants::C0 / report.frequency_hz;
        let feeds = report
            .rows
            .iter()
            .map(|r| {
                let idx = global(&segs, r.tag, r.seg).ok_or("a feed on no deck segment")?;
                Ok(FeedRow {
                    tag: r.tag as u32,
                    segment: idx as u32 + 1,
                    voltage: r.v_source,
                    current: r.current,
                    power_w: nec_solver::accepted_power_w(r.v_source, r.current),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let currents = report
            .current_table
            .iter()
            .map(|r| {
                let idx = global(&segs, r.tag, r.seg).ok_or("a current on no deck segment")?;
                let s = &segs[idx];
                Ok(CurrentRow {
                    segment: idx as u32 + 1,
                    tag: s.tag,
                    centre_wl: s.midpoint.map(|v| v / lambda),
                    length_wl: s.length / lambda,
                    current: r.current,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        if report.pattern_table.iter().any(|r| r.e_field.is_none()) {
            return Err(
                "--output-format nec2d: the pattern was computed on the GPU, which keeps \
                        gains only; run with --exec cpu"
                    .to_string(),
            );
        }
        blocks.push(Point {
            report,
            loads: &loads,
            environment: environment(deck, report.frequency_hz, point.surface_wave),
            // fnec does not time the fill and the factorization apart: the point's
            // whole solve is printed as FILL.
            fill_s: point.elapsed_s,
            factor_s: 0.0,
            feeds,
            currents,
            pattern: pattern_request(deck, report),
            near_field: deck.cards.iter().any(|c| matches!(c, Card::Ne(_))),
        });
    }
    // Every point of a run solves in one basis, or in a solver that has none (the MPIE).
    let basis = points
        .iter()
        .find_map(|p| p.report.hallen_basis)
        .map(|b| format!(" ({} BASIS)", b.to_uppercase()))
        .unwrap_or_default();
    let mut notes = vec![format!(
        "SOLVED BY FNEC {} (NOT NEC-2): HALLEN/MPIE FORMULATION{basis}, NEC-2D OUTPUT LAYOUT",
        crate::VERSION
    )];
    if points.iter().any(|p| p.on_device) {
        notes.push(DEVICE_SOLVE_NOTE.to_string());
    }
    Ok(nec_report::nec2d::render(&Run {
        structure: &structure,
        before: &before,
        points: blocks,
        after: &after,
        en_from_end_of_file,
        notes: &notes,
        run_time_s,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nec_model::card::{GnCard, AVERAGE_GROUND_EPS_R, AVERAGE_GROUND_SIGMA};

    /// FND-338: the report's environment is the medium the solve uses, read from
    /// the solver's one reading of the card. A hand-built finite `GnCard` with no
    /// medium (the parser writes one onto every card it reads) used to print
    /// ε_r 0 and σ 0 over a 13 / 0.005 solve.
    #[test]
    fn a_finite_ground_card_with_no_medium_reports_average_ground() {
        for ground_type in [0, 2] {
            let mut deck = NecDeck::new();
            deck.cards.push(Card::Gn(GnCard {
                ground_type,
                eps_r: None,
                sigma: None,
                radials: 0,
                screen: None,
                medium2: None,
            }));
            let Environment::FiniteGround {
                eps_r,
                sigma,
                sommerfeld,
                ..
            } = environment(&deck, 29.9e6, ground_type == 2)
            else {
                panic!("GN {ground_type} is a finite ground");
            };
            assert_eq!(eps_r, AVERAGE_GROUND_EPS_R);
            assert_eq!(
                sigma,
                nec_solver::sommerfeld::conductivity_s_per_m(29.9e6, AVERAGE_GROUND_SIGMA)
            );
            assert_eq!(sommerfeld, ground_type == 2);
        }
    }
}
