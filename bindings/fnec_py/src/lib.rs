// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Python bindings for fnec.
//!
//! Exposes three functions:
//! - `solve_deck_str(deck: str) -> dict`   — solve the first frequency point.
//! - `sweep_deck_str(deck: str) -> list[dict]` — solve all frequency points.
//! - `solve_currents_deck_str(deck: str) -> dict` — the segment currents at the
//!   first frequency point; the one entry point that answers a plane-wave
//!   receive deck, which has no feedpoint impedance (FND-108).
//!
//! The two impedance functions return dicts with keys:
//!   `freq_mhz`, `tag`, `seg`, `z_re`, `z_im`, `z_abs`, `z_arg_deg` (the first
//!   feedpoint), and `feedpoints`: one dict of those keys but `freq_mhz` per
//!   feedpoint, in deck order (FND-308).
//!
//! Errors are raised as `RuntimeError` with a descriptive message. Geometry the
//! solver cannot honestly take — wires crossing mid-span, a source on a degenerate
//! segment, a wire reaching into an active ground — is rejected the same way the
//! CLI rejects it, rather than silently producing a number. Non-fatal caveats
//! (parser warnings, an unreliable topology, a very low antenna over finite
//! ground) are emitted as Python `UserWarning`s, so they are visible by default and
//! can be filtered or escalated with the standard `warnings` module.

use nec_parser::parse;
use nec_solver::surface_wave::GroundSolver;
use nec_solver::validate;
use nec_solver::{assemble_z_matrix_with_ground, build_excitation, ground_model_from_deck};
use num_complex::Complex64;
use pyo3::prelude::*;
use pyo3::types::PyDict;

/// Extract all frequencies (Hz) from the FR cards in a deck.
/// The frequencies this deck will be solved at.
///
/// Delegates to `nec_solver::frequency`, the one expansion. This read **every**
/// `FR` card; `nec2c` runs only the last one before execution (FND-057).
fn frequencies_from_deck(deck: &nec_model::deck::NecDeck) -> Vec<f64> {
    nec_solver::frequencies_hz(deck)
}

/// How a Python caller reaches the MPIE: the bindings' own solver argument.
const PY_MPIE_REMEDY: &str = "pass solver=\"mpie\"";

/// The solver context these bindings run under.
///
/// Hallén-only for now — `fnec_py` exposes no solver choice, so a diagnostic that
/// recommends the MPIE must tell a Python caller to reach for the CLI. Adopting
/// `solve_mpie_session` here is tracked separately; what matters is that the
/// choice is stated once rather than defaulted three times.
fn py_solver_context(
    kind: nec_solver::validate::SolverKind,
    basis: nec_solver::HallenBasis,
    ground_solver: GroundSolver,
) -> nec_solver::validate::SolverContext<'static> {
    nec_solver::validate::SolverContext {
        kind,
        // The bindings have a solver argument now, so the remedy names it rather
        // than pointing a Python caller at a different program (FND-055).
        mpie_remedy: PY_MPIE_REMEDY,
        // Named only where it would apply, so never to a call that asked for it (FND-217);
        // and refused in the pulse basis.
        sommerfeld_remedy: (basis == nec_solver::HallenBasis::Linear)
            .then_some("pass ground_solver=\"sommerfeld\""),
        linear_remedy: Some("pass hallen_basis=\"linear\""),
        // The bindings' loads are the deck's own; the negative-resistance sites
        // describe them with `with_loads` (FND-209).
        loads: nec_solver::validate::RunLoads::NONE,
        // The basis the solve is asked for; the MPIE reads none.
        hallen_basis: basis,
        ground_solver,
    }
}

/// Who says what is to be said of the deck itself ([`validate::diagnose`]).
#[derive(Clone, Copy, PartialEq)]
enum DeckCaveats {
    /// The solve.
    Here,
    /// The sweep it is a point of, once ([`sweep_caveats`]).
    SaidByTheSweep,
}

/// A deck solved for its currents at one frequency.
struct SolvedStructure {
    segs: Vec<nec_solver::Segment>,
    /// The applied-field excitation vector, which prices a delta gap.
    v_vec: Vec<Complex64>,
    /// The wire currents — what radiates, and what the CLI's current table prints.
    wire: Vec<Complex64>,
    /// The currents the sources deliver: the wire current plus any TL/NT branch
    /// in parallel with a feed (FND-123). Equal to `wire` without networks.
    source: Vec<Complex64>,
    /// The solved port voltage of a current-source deck.
    port_voltage: Option<Complex64>,
    warnings: Vec<String>,
    /// The Hallén basis the solve answered in, confirmed against the one asked
    /// for (FND-504); `None` for the MPIE, which has none.
    hallen_basis: Option<nec_solver::ConfirmedBasis>,
    /// How a real ground was solved ([`nec_solver::surface_wave::GroundSolved::label`]).
    ground_solver: Option<&'static str>,
}

/// Validate and solve a deck at one frequency, for every drive the shared routed
/// solve takes — delta gap, current source, and plane-wave receive.
///
/// `Err` means the deck was rejected — either it could not be solved at all, or
/// `nec_solver::validate` found geometry outside the supported class, which the
/// CLI has always refused and these bindings used to solve silently
/// (review-260719 FIND-004). The impedance and the currents entry points both
/// start here, so they cannot disagree about which decks are solvable.
///
/// `basis` is the Hallén basis asked for ([`hallen_basis_from_args`]); the MPIE
/// does not read it.
fn solve_structure(
    deck: &nec_model::deck::NecDeck,
    freq_hz: f64,
    solver: nec_solver::validate::SolverKind,
    basis: nec_solver::HallenBasis,
    ground_solver: GroundSolver,
    deck_caveats: DeckCaveats,
) -> Result<SolvedStructure, String> {
    let segs = nec_solver::geometry_for(deck, solver, basis, &[])
        .map_err(|e| e.with_mpie_remedy(PY_MPIE_REMEDY))?;
    if segs.is_empty() {
        return Err("deck has no geometry (no GW cards)".to_string());
    }
    let ground = ground_model_from_deck(deck);

    // Same checks, in the same order, as the CLI and the GUI: the refusals before
    // the excitation is built, so a deck with two faults names the same one on
    // every frontend (FND-180).
    let mut warnings = Vec::new();
    let ctx = py_solver_context(solver, basis, ground_solver);
    for d in validate::diagnose(deck, &segs, &ground, freq_hz, ctx) {
        match d.level {
            nec_model::DiagnosticLevel::Error => return Err(d.message),
            nec_model::DiagnosticLevel::Warning if deck_caveats == DeckCaveats::Here => {
                warnings.push(d.message)
            }
            nec_model::DiagnosticLevel::Warning => {}
        }
    }
    let v_vec = build_excitation(deck, &segs).map_err(|e| e.to_string())?;

    // The MPIE builds its own system from the geometry and reads neither the
    // assembled matrix nor the Hallén bookkeeping, so assembling them here would
    // be an O(N^2) fill computed and discarded (FND-055). Its refusals travel
    // inside `solve_mpie_session`, so this branch cannot hand it a deck it would
    // answer wrongly.
    let mpie = solver == nec_solver::validate::SolverKind::Mpie;

    let mut z_mat = if mpie {
        nec_solver::ZMatrix::new(0)
    } else {
        assemble_z_matrix_with_ground(&segs, freq_hz, &ground)
    };
    // The shared seam's notes: LD loads, TL lines and NT networks (FND-015). The
    // loads and networks themselves are applied inside the routed solve.
    if !mpie {
        let stamps = nec_solver::build_deck_stamps(deck, &segs, freq_hz);
        warnings.extend(stamps.warnings.iter().cloned());
    }

    // A current-driven deck needs a different solve, not a different pricing step:
    // its excitation vector is all zeros, so `V/I` has nothing to divide. The
    // machinery was always in `nec_solver`; the bindings just never called it, and
    // said "use the fnec CLI" instead (FND-045).
    //
    // Which member of the Hallén family a deck needs — plane-wave, current-source,
    // or delta-gap on the merged-conductor or the conductor-path basis — is now
    // one decision shared by every frontend (FND-121). This branch used to end in
    // a plain `solve_hallen` with no paths arm, so a bent or split geometry was
    // answered on the wrong basis, silently, exactly as in the worker and the GUI.
    let (wire, source, port_voltage, hallen_basis, solved_ground) = if mpie {
        // Its refusals travel inside `solve_mpie_session` (#414), so this branch
        // cannot hand it a deck it would answer with a card silently ignored.
        let currents = nec_solver::solve_mpie_session(deck, &segs, &ground, freq_hz, &[])
            .map_err(|e| e.to_string())?;
        (currents.clone(), currents, None, None, None)
    } else {
        let loads = nec_solver::build_deck_stamps(deck, &segs, freq_hz).diagonal;
        let (routed, solved_ground) = nec_solver::solve_hallen_over_ground(
            deck,
            &segs,
            &mut z_mat,
            freq_hz,
            &loads,
            basis,
            ground_solver,
        )
        .map_err(|e| e.to_string())?;
        // The output-layer check (FND-504): nothing is returned from a solve that
        // answered in another basis than the one asked for.
        let confirmed =
            nec_solver::HallenBasis::confirm(basis, routed.basis).map_err(|e| e.to_string())?;
        // The one residual predicate the CLI and the worker render (FND-302).
        let threshold = nec_solver::validate::residual_caveat_threshold()?;
        warnings.extend(nec_solver::validate::solved_system_caveats(
            routed.residual.map(|(_, rel)| rel),
            threshold,
            routed
                .pivot_ratio
                .map(nec_solver::validate::PivotRatio::Hallen),
        ));
        // The source currents: a feed that is also a TL/NT port delivers the
        // network branch too, and the impedance is priced from that (FND-123).
        let source = routed.source_currents();
        (
            routed.currents,
            source,
            routed.port_voltage,
            Some(confirmed),
            solved_ground.label(),
        )
    };
    Ok(SolvedStructure {
        segs,
        v_vec,
        wire,
        source,
        port_voltage,
        warnings,
        hallen_basis,
        ground_solver: solved_ground,
    })
}

/// One priced feedpoint: the resolved segment's own `(tag, index)` and its
/// impedance.
#[derive(Debug, Clone, Copy)]
struct FeedRow {
    tag: u32,
    seg: u32,
    z: Complex64,
}

/// One frequency point's impedance record: every feedpoint, in deck order — the
/// CLI's FEEDPOINTS rows. Never empty: a deck with none is refused.
#[derive(Debug)]
struct ImpedanceRecord {
    freq_mhz: f64,
    feeds: Vec<FeedRow>,
    /// `Σ ½Re(V·I*)` over the feeds, what the passivity check reads (FND-330).
    net_power_w: f64,
    /// The Hallén basis the solve answered in (FND-504); the dict's
    /// `hallen_basis`, absent for the MPIE.
    hallen_basis: Option<nec_solver::ConfirmedBasis>,
    /// How a real ground was solved ([`nec_solver::surface_wave::GroundSolved::label`]).
    ground_solver: Option<&'static str>,
}

impl ImpedanceRecord {
    /// The first feedpoint: what the dict's top-level keys describe.
    fn first(&self) -> FeedRow {
        self.feeds[0]
    }

    /// The resistance the swept caveat tests, as the CLI's `min_feed_re`: the
    /// lowest feedpoint's when the point violates passivity, never negative
    /// otherwise (FND-330).
    fn min_z_re(&self) -> f64 {
        let z: Vec<f64> = self.feeds.iter().map(|f| f.z.re).collect();
        nec_solver::validate::passivity_witness_re(&z, self.net_power_w).unwrap_or(f64::INFINITY)
    }

    /// The Python dict: the first feedpoint's keys at the top level, as before,
    /// and `feedpoints`, one dict of the same keys per feedpoint (FND-308). The
    /// top level and `feedpoints[0]` are written by one function, so they cannot
    /// differ.
    fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let fill = |d: &Bound<'py, PyDict>, f: FeedRow| -> PyResult<()> {
            // Floats, as the top-level keys have always been.
            d.set_item("tag", f64::from(f.tag))?;
            d.set_item("seg", f64::from(f.seg))?;
            d.set_item("z_re", f.z.re)?;
            d.set_item("z_im", f.z.im)?;
            d.set_item("z_abs", f.z.norm())?;
            d.set_item("z_arg_deg", f.z.im.atan2(f.z.re).to_degrees())?;
            Ok(())
        };
        let d = PyDict::new(py);
        d.set_item("freq_mhz", self.freq_mhz)?;
        fill(&d, self.first())?;
        let list = pyo3::types::PyList::empty(py);
        for &f in &self.feeds {
            let e = PyDict::new(py);
            fill(&e, f)?;
            list.append(e)?;
        }
        d.set_item("feedpoints", list)?;
        if let Some(b) = self.hallen_basis {
            d.set_item("hallen_basis", b.label())?;
        }
        if let Some(g) = self.ground_solver {
            d.set_item("ground_solver", g)?;
        }
        Ok(d)
    }
}

/// Solve a NEC deck string at one frequency, for its feedpoint impedances.
///
/// Returns the impedance record and the non-fatal caveats the caller should raise
/// as Python warnings. `Err` means the deck was rejected (see [`solve_structure`])
/// or has no feedpoint to price.
///
/// Every feedpoint is priced, as the CLI's FEEDPOINTS rows are (FND-308): this
/// returned the first alone — the current source, else the first delta gap — so a
/// two-source deck lost its second row with no marker. The shared validation
/// refuses two current sources and a current source beside a delta gap, so the
/// rows are one current source or any number of delta gaps, and the first row is
/// the one this used to return.
fn solve_at_freq(
    deck: &nec_model::deck::NecDeck,
    freq_hz: f64,
    solver: nec_solver::validate::SolverKind,
    basis: nec_solver::HallenBasis,
    ground_solver: GroundSolver,
    deck_caveats: DeckCaveats,
) -> Result<(ImpedanceRecord, Vec<String>), String> {
    let SolvedStructure {
        segs,
        v_vec,
        source: currents,
        port_voltage,
        mut warnings,
        hallen_basis,
        ground_solver: solved_ground,
        ..
    } = solve_structure(deck, freq_hz, solver, basis, ground_solver, deck_caveats)?;
    let loads = || {
        py_solver_context(solver, basis, ground_solver).with_loads(
            nec_solver::validate::RunLoads::of_run(deck, &segs, &[], &[freq_hz]),
        )
    };

    // One row per driven segment, as the CLI's FEEDPOINTS (FND-305): two `EX`
    // cards on one segment are one feed, driven as NEC-2 drives it. Plane waves
    // are not feedpoints (FND-031). A card naming an absent segment is refused
    // here by name; unreachable today, as the solve above refuses it first.
    // The shared pricing the CLI, the GUI and the worker go through
    // (`nec_solver::price_feedpoints`): a current source is priced from its solved
    // port voltage over the current the solve holds at its segment (FND-045); a
    // delta gap from the applied field over the source current (FND-123). The
    // error names the resolved segment's own `(tag, index)` (FND-282). A card
    // naming an absent segment is refused by name; unreachable today, as the
    // solve above refuses it first.
    let priced =
        nec_solver::price_feedpoints(deck, &segs, &v_vec, &currents, port_voltage, |_| None)?;
    let net_power_w = nec_solver::net_input_power_w(&priced);
    let feeds: Vec<FeedRow> = priced
        .iter()
        .map(|f| FeedRow {
            tag: f.tag as u32,
            seg: f.seg as u32,
            z: f.z,
        })
        .collect();
    // FND-014 / FND-330: a passive structure accepts non-negative net power. One
    // feedpoint: its own `Re Z`; several: the sum, since one port of a phased array
    // may absorb what another delivers. The CLI decides through the same function.
    let ports: Vec<_> = feeds
        .iter()
        .map(|f| nec_solver::validate::FeedPort {
            tag: f.tag as usize,
            seg: f.seg as usize,
            z_re: f.z.re,
        })
        .collect();
    if let Some(w) = nec_solver::validate::feed_passivity_warning(
        &ports,
        ports.len(),
        net_power_w,
        deck,
        &segs,
        loads(),
    ) {
        warnings.push(w);
    }
    if feeds.is_empty() {
        // A plane-wave receive deck: solvable, but with no feedpoint to price. The
        // refusal names the entry point that answers it (FND-108).
        return Err(nec_solver::validate::unpriceable_feedpoint_error(
            deck,
            "call fnec_py.solve_currents_deck_str for its induced currents",
        ));
    }
    Ok((
        ImpedanceRecord {
            freq_mhz: freq_hz / 1e6,
            feeds,
            net_power_w,
            hallen_basis,
            ground_solver: solved_ground,
        },
        warnings,
    ))
}

/// Raise each message as a Python `UserWarning`, so a caveat is visible by default
/// and can be filtered or turned into an error with the standard `warnings` module.
///
/// Duplicates are dropped: a sweep would otherwise repeat the same geometry caveat
/// once per frequency point.
fn emit_warnings(py: Python<'_>, messages: &[String], seen: &mut Vec<String>) -> PyResult<()> {
    let category = py.get_type::<pyo3::exceptions::PyUserWarning>();
    for m in messages {
        if seen.iter().any(|s| s == m) {
            continue;
        }
        seen.push(m.clone());
        let text = std::ffi::CString::new(m.as_str()).map_err(|_| {
            pyo3::exceptions::PyRuntimeError::new_err("warning contains a NUL byte")
        })?;
        PyErr::warn(py, &category, &text, 1)?;
    }
    Ok(())
}

/// Map the Python `solver=` argument onto the shared solver kind.
///
/// `fnec_py` was the last frontend without a solver choice: the CLI has
/// `--solver mpie` and the GUI a picker, so a Python caller with a T/Y junction
/// or a closed loop was told to reach for a different program (FND-055). The
/// machinery is one library call — the same `solve_mpie_session` both others use.
///
/// Defaulted rather than required, so every existing caller keeps its behaviour.
fn solver_from_name(name: &str) -> PyResult<nec_solver::validate::SolverKind> {
    match name {
        "hallen" => Ok(nec_solver::validate::SolverKind::Hallen),
        "mpie" => Ok(nec_solver::validate::SolverKind::Mpie),
        other => Err(pyo3::exceptions::PyValueError::new_err(format!(
            "unknown solver '{other}': expected 'hallen' or 'mpie'"
        ))),
    }
}

/// The caveats on `deck` over all of a sweep's frequencies. No refusal: each point's solve
/// makes its own.
fn sweep_caveats(
    deck: &nec_model::deck::NecDeck,
    freqs_hz: &[f64],
    ctx: nec_solver::validate::SolverContext<'_>,
) -> Vec<String> {
    let Ok(segs) = nec_solver::geometry_for(deck, ctx.kind, ctx.hallen_basis, &[]) else {
        return Vec::new();
    };
    let run = validate::RunFrequencies::Given {
        hz: freqs_hz,
        source: "the sweep",
    };
    validate::diagnose_at(deck, &segs, &ground_model_from_deck(deck), run, ctx)
        .into_iter()
        .filter(|d| d.level == nec_model::DiagnosticLevel::Warning)
        .map(|d| d.message)
        .collect()
}

/// The Hallén basis a call asks for (FND-504): the `hallen_basis=` keyword,
/// `pulse` or `linear`, or [`nec_solver::DEFAULT_HALLEN_BASIS`] when it is not
/// given. It applies to `solver="hallen"` alone: the MPIE has no Hallén basis.
fn hallen_basis_from_args(
    solver: nec_solver::validate::SolverKind,
    hallen_basis: Option<&str>,
) -> PyResult<nec_solver::HallenBasis> {
    let Some(s) = hallen_basis else {
        return Ok(nec_solver::DEFAULT_HALLEN_BASIS);
    };
    let basis = nec_solver::HallenBasis::from_flag(s).ok_or_else(|| {
        pyo3::exceptions::PyValueError::new_err(format!(
            "unknown hallen_basis '{s}' (expected: {})",
            nec_solver::HallenBasis::FLAG_ALTERNATION
        ))
    })?;
    if solver != nec_solver::validate::SolverKind::Hallen {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "hallen_basis applies to solver='hallen' only",
        ));
    }
    Ok(basis)
}

/// The ground a call asks for: the `ground_solver=` keyword, `rcm` or `sommerfeld`, or its
/// basis's default ([`GroundSolver::or_default`]) when it is not given. Refused where it
/// would be ignored: the MPIE has the surface wave in every solve, and the pulse basis has
/// it in none.
fn ground_solver_from_args(
    solver: nec_solver::validate::SolverKind,
    basis: nec_solver::HallenBasis,
    ground_solver: Option<&str>,
) -> PyResult<GroundSolver> {
    let refuse = |m: String| Err(pyo3::exceptions::PyValueError::new_err(m));
    let Some(s) = ground_solver else {
        return Ok(GroundSolver::or_default(None, basis));
    };
    let Some(asked) = GroundSolver::from_flag(s) else {
        return refuse(format!(
            "unknown ground_solver '{s}' (expected: {})",
            GroundSolver::FLAG_ALTERNATION
        ));
    };
    if solver != nec_solver::validate::SolverKind::Hallen {
        return refuse("ground_solver applies to solver='hallen' only".to_string());
    }
    if asked == GroundSolver::Sommerfeld && basis == nec_solver::HallenBasis::Pulse {
        return refuse("ground_solver='sommerfeld' needs hallen_basis='linear'".to_string());
    }
    Ok(asked)
}

/// The frequency a single-point entry point solves at: the deck's first.
fn first_frequency_hz(deck: &nec_model::deck::NecDeck) -> PyResult<f64> {
    let freqs = frequencies_from_deck(deck);
    freqs.first().copied().ok_or_else(|| {
        // The shared sentence (FND-070). No `--sweep-config` remedy: these
        // bindings take their frequencies from the deck only.
        pyo3::exceptions::PyRuntimeError::new_err(
            nec_solver::validate::no_frequency_error(&freqs, "Add an `FR` card to the deck.")
                .unwrap_or_else(|| "deck has no FR card".to_string()),
        )
    })
}

/// Solve a NEC deck string at the first frequency defined by its FR card.
///
/// Returns a dict with keys: ``freq_mhz``, ``tag``, ``seg``,
/// ``z_re``, ``z_im``, ``z_abs``, ``z_arg_deg`` (the first feedpoint), and
/// ``feedpoints``: a list with one dict of the same keys, less ``freq_mhz``, per
/// feedpoint, in deck order.
///
/// Raises ``RuntimeError`` on parse or solver errors.
#[pyfunction]
#[pyo3(signature = (deck, solver = "hallen", hallen_basis = None, ground_solver = None))]
fn solve_deck_str(
    py: Python<'_>,
    deck: &str,
    solver: &str,
    hallen_basis: Option<&str>,
    ground_solver: Option<&str>,
) -> PyResult<PyObject> {
    let solver = solver_from_name(solver)?;
    let basis = hallen_basis_from_args(solver, hallen_basis)?;
    let ground_solver = ground_solver_from_args(solver, basis, ground_solver)?;
    let result = parse(deck)
        .map_err(|e| pyo3::exceptions::PyRuntimeError::new_err(format!("parse error: {e}")))?;
    let freq_hz = first_frequency_hz(&result.deck)?;
    let (rec, mut warnings) = solve_at_freq(
        &result.deck,
        freq_hz,
        solver,
        basis,
        ground_solver,
        DeckCaveats::Here,
    )
    .map_err(pyo3::exceptions::PyRuntimeError::new_err)?;
    let mut seen = Vec::new();
    let parse_warnings: Vec<String> = result.warnings.iter().map(ToString::to_string).collect();
    emit_warnings(py, &parse_warnings, &mut seen)?;
    warnings.sort();
    emit_warnings(py, &warnings, &mut seen)?;

    Ok(rec.to_dict(py)?.into_any().unbind())
}

/// Solve a NEC deck string at all frequency points defined by its FR card(s).
///
/// Returns a list of dicts, one per frequency point, each with keys:
/// ``freq_mhz``, ``tag``, ``seg``, ``z_re``, ``z_im``, ``z_abs``, ``z_arg_deg``
/// (the first feedpoint) and ``feedpoints`` (every feedpoint), as
/// ``solve_deck_str`` returns.
///
/// Raises ``RuntimeError`` on parse or solver errors.
#[pyfunction]
#[pyo3(signature = (deck, solver = "hallen", hallen_basis = None, ground_solver = None))]
fn sweep_deck_str(
    py: Python<'_>,
    deck: &str,
    solver: &str,
    hallen_basis: Option<&str>,
    ground_solver: Option<&str>,
) -> PyResult<PyObject> {
    let solver = solver_from_name(solver)?;
    let basis = hallen_basis_from_args(solver, hallen_basis)?;
    let ground_solver = ground_solver_from_args(solver, basis, ground_solver)?;
    let result = parse(deck)
        .map_err(|e| pyo3::exceptions::PyRuntimeError::new_err(format!("parse error: {e}")))?;
    let freqs = frequencies_from_deck(&result.deck);
    // This returned an empty list, at success, for a deck with no `FR` — while
    // `solve_deck_str` two functions up refused the same deck. So this module
    // disagreed with itself, and the sweep half returned the null-standing-for-an
    // -error shape that `docs/json-output-schema.md` now tells consumers not to
    // read that way (FND-070). Both raise now, with one sentence.
    if let Some(err) =
        nec_solver::validate::no_frequency_error(&freqs, "Add an `FR` card to the deck.")
    {
        return Err(pyo3::exceptions::PyRuntimeError::new_err(err));
    }

    let mut seen = Vec::new();
    let parse_warnings: Vec<String> = result.warnings.iter().map(ToString::to_string).collect();
    emit_warnings(py, &parse_warnings, &mut seen)?;

    let mut records = Vec::with_capacity(freqs.len());
    let mut z_res: Vec<f64> = Vec::with_capacity(freqs.len());
    // What is said of the deck is said once, of the whole sweep, as the GUI does: the
    // sentences quote a frequency, so one a point were as many warnings.
    let mut deck_caveats = Some(sweep_caveats(
        &result.deck,
        &freqs,
        py_solver_context(solver, basis, ground_solver),
    ));
    for freq_hz in freqs {
        let said = DeckCaveats::SaidByTheSweep;
        let (rec, mut warnings) =
            solve_at_freq(&result.deck, freq_hz, solver, basis, ground_solver, said)
                .map_err(pyo3::exceptions::PyRuntimeError::new_err)?;
        warnings.extend(deck_caveats.take().unwrap_or_default());
        // The lowest feedpoint resistance of the point, as the CLI's swept caveat
        // reads it (`min_feed_re`).
        z_res.push(rec.min_z_re());
        // The per-point negative-resistance sentence embeds `Re Z = {z_re:.3}`,
        // so every point's text differs and `seen` cannot dedup it: a 500-point
        // junctioned sweep raised 500 distinct `UserWarning`s (FND-032). Held
        // back here and reported once below, which is what the GUI does — through
        // the same producer, so the two cannot drift.
        warnings.retain(|w| !nec_solver::validate::is_negative_resistance_message(w));
        warnings.sort();
        emit_warnings(py, &warnings, &mut seen)?;
        records.push(rec.to_dict(py)?.into_any().unbind());
    }

    // One line for the whole sweep. The cause is a property of the geometry,
    // fixed across the run, so repeating it per point restated a `z_re` the
    // record already carries.
    let segs = nec_solver::geometry_for(&result.deck, solver, basis, &[]).map_err(|e| {
        pyo3::exceptions::PyRuntimeError::new_err(e.with_mpie_remedy(PY_MPIE_REMEDY))
    })?;
    if let Some(w) = nec_solver::validate::swept_negative_resistance_caveat(
        &z_res,
        &result.deck,
        &segs,
        py_solver_context(solver, basis, ground_solver).with_loads(
            nec_solver::validate::RunLoads::of_run(
                &result.deck,
                &segs,
                &[],
                &nec_solver::frequencies_hz(&result.deck),
            ),
        ),
    ) {
        emit_warnings(py, &[w], &mut seen)?;
    }
    Ok(pyo3::types::PyList::new(py, records)?.into())
}

/// Solve a NEC deck string for its segment currents at the first frequency
/// defined by its FR card.
///
/// Returns a dict with ``freq_mhz`` and ``currents``: a list with one dict per
/// segment, in geometry order, with keys ``tag``, ``seg``, ``re``, ``im``,
/// ``mag`` and ``phase_deg`` (amperes, degrees) — the CLI's ``CURRENTS`` table.
///
/// This is the entry point for a plane-wave (``EX 1``/``2``/``3``) receive deck,
/// which the impedance functions refuse because a receiving antenna has no
/// feedpoint (FND-108). It answers driven decks too, with the same solve.
///
/// The currents are the wire currents. At a feed that is also a ``TL``/``NT``
/// port the source additionally delivers the network branch, which is not a
/// wire current and is not listed — as in the CLI and nec2c.
///
/// Raises ``RuntimeError`` on parse or solver errors.
#[pyfunction]
#[pyo3(signature = (deck, solver = "hallen", hallen_basis = None, ground_solver = None))]
fn solve_currents_deck_str(
    py: Python<'_>,
    deck: &str,
    solver: &str,
    hallen_basis: Option<&str>,
    ground_solver: Option<&str>,
) -> PyResult<PyObject> {
    let solver = solver_from_name(solver)?;
    let basis = hallen_basis_from_args(solver, hallen_basis)?;
    let ground_solver = ground_solver_from_args(solver, basis, ground_solver)?;
    let result = parse(deck)
        .map_err(|e| pyo3::exceptions::PyRuntimeError::new_err(format!("parse error: {e}")))?;
    let freq_hz = first_frequency_hz(&result.deck)?;
    let mut solved = solve_structure(
        &result.deck,
        freq_hz,
        solver,
        basis,
        ground_solver,
        DeckCaveats::Here,
    )
    .map_err(pyo3::exceptions::PyRuntimeError::new_err)?;
    let mut seen = Vec::new();
    let parse_warnings: Vec<String> = result.warnings.iter().map(ToString::to_string).collect();
    emit_warnings(py, &parse_warnings, &mut seen)?;
    solved.warnings.sort();
    emit_warnings(py, &solved.warnings, &mut seen)?;

    let rows = pyo3::types::PyList::empty(py);
    // One row per deck segment: a refined end's flanks are not the deck's (FND-227).
    for (seg, i) in solved
        .segs
        .iter()
        .zip(&solved.wire)
        .filter(|(seg, _)| seg.is_deck_segment())
    {
        let row = PyDict::new(py);
        row.set_item("tag", seg.tag)?;
        row.set_item("seg", seg.tag_index)?;
        row.set_item("re", i.re)?;
        row.set_item("im", i.im)?;
        row.set_item("mag", i.norm())?;
        row.set_item("phase_deg", i.im.atan2(i.re).to_degrees())?;
        rows.append(row)?;
    }
    let d = PyDict::new(py);
    d.set_item("freq_mhz", freq_hz / 1e6)?;
    d.set_item("currents", rows)?;
    if let Some(b) = solved.hallen_basis {
        d.set_item("hallen_basis", b.label())?;
    }
    if let Some(g) = solved.ground_solver {
        d.set_item("ground_solver", g)?;
    }
    Ok(d.into())
}

/// fnec Python bindings — NEC deck solver.
#[pymodule]
fn fnec_py(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(solve_deck_str, m)?)?;
    m.add_function(wrap_pyfunction!(sweep_deck_str, m)?)?;
    m.add_function(wrap_pyfunction!(solve_currents_deck_str, m)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The undriven-deck refusal, at the bindings' own entry point.
    ///
    /// Same reasoning as the test below: `solve_at_freq` reaches the shared gate
    /// through `validate::diagnose`, not by calling `pre_solve_error` directly,
    /// so the wiring is a second thing that can be missing here.
    ///
    /// Note what this test does NOT get you: `bindings/fnec_py` is excluded from
    /// the cargo workspace (`Cargo.toml`), and CI's bindings job runs fmt,
    /// clippy, maturin and pytest — never `cargo test`. So this and its two
    /// neighbours are CI-dormant; they run only in the local `check-all.sh` gate.
    /// The pytest twin is what actually guards this in CI.
    #[test]
    fn an_undriven_deck_is_refused() {
        let deck_src = "CE\nGW 1 21 0 0 -5.0 0 0 5.0 0.001\nGE\nFR 0 1 0 0 14.2 0.0\nEN\n";
        let parsed = parse(deck_src).expect("deck parses");
        let err = solve_at_freq(
            &parsed.deck,
            14.2e6,
            nec_solver::validate::SolverKind::Hallen,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm,
            DeckCaveats::Here,
        )
        .expect_err("a deck nothing drives must be refused");
        assert!(err.contains("no EX card"), "{err}");
    }

    /// FND-129, at the bindings' own entry point.
    ///
    /// Every Python call funnels through [`solve_at_freq`], and it reaches the
    /// shared refusals through `validate::diagnose` rather than calling
    /// `pre_solve_error` itself — a second route to the same gate, and therefore
    /// a second place the wiring can be missing. The CLI, the GUI and the worker
    /// each have their own test that the refusal reaches them; this is that test
    /// for the bindings, and it needs no Python interpreter to run.
    #[test]
    fn a_deck_with_two_current_sources_is_refused() {
        let deck_src = "CE\nGW 1 21 0 0 -5.0 0 0 5.0 0.001\nGW 2 21 3.0 0 -5.0 3.0 0 5.0 0.001\nGE\nEX 4 1 11 0 1.0 0.0\nEX 4 2 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
        let parsed = parse(deck_src).expect("deck parses");
        let err = solve_at_freq(
            &parsed.deck,
            14.2e6,
            nec_solver::validate::SolverKind::Hallen,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm,
            DeckCaveats::Here,
        )
        .expect_err("two current sources must be refused");
        assert!(err.contains("2 current sources"), "{err}");
        assert!(err.contains("tag 2 segment 11"), "{err}");
    }

    /// FND-305 (U3), at the bindings' own entry point: a TL port on a segment two
    /// `EX` cards drive is refused through `validate::diagnose`.
    #[test]
    fn a_network_port_on_a_doubly_fed_segment_is_refused() {
        let deck_src = "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGW 2 21 1 0 -2.5 1 0 2.5 0.001\nGE 0\nEX 0 1 11 0 1 0\nEX 0 1 11 0 0.5 0\nTL 1 11 2 11 50 0 0 0 0 0\nFR 0 1 0 0 29.9 0\nEN\n";
        let parsed = parse(deck_src).expect("deck parses");
        let kind = nec_solver::validate::SolverKind::Hallen;
        let err = solve_at_freq(
            &parsed.deck,
            29.9e6,
            kind,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm,
            DeckCaveats::Here,
        )
        .expect_err("must be refused");
        assert!(err.contains("TL/NT: a port on tag 1 segment 11"), "{err}");
        let one = parse(&deck_src.replace("EX 0 1 11 0 1 0\n", "")).expect("parses");
        solve_at_freq(
            &one.deck,
            29.9e6,
            kind,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm,
            DeckCaveats::Here,
        )
        .expect("one card solves");
    }

    /// FND-305 on the bindings: two `EX 0` cards on one segment are one feed
    /// row, driven by the last card, and the record carries the override warning.
    #[test]
    fn two_ex_cards_on_one_segment_are_one_row_with_a_warning() {
        let deck = |cards: &str| {
            format!("CE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\n{cards}FR 0 1 0 0 14.2 0\nEN\n")
        };
        let kind = nec_solver::validate::SolverKind::Hallen;
        let two = parse(&deck("EX 0 1 11 0 1 0\nEX 0 1 11 0 0.5 0\n")).expect("parses");
        let half = parse(&deck("EX 0 1 11 0 0.5 0\n")).expect("parses");
        let (r_two, w_two) = solve_at_freq(
            &two.deck,
            14.2e6,
            kind,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm,
            DeckCaveats::Here,
        )
        .expect("solves");
        let (r_half, w_half) = solve_at_freq(
            &half.deck,
            14.2e6,
            kind,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm,
            DeckCaveats::Here,
        )
        .expect("solves");
        assert_eq!(r_two.feeds.len(), 1, "one row per driven segment");
        assert!((r_two.feeds[0].z - r_half.feeds[0].z).norm() < 1e-9);
        assert!(
            w_two
                .iter()
                .any(|w| w.contains("NEC-2 applies only the last")),
            "{w_two:?}"
        );
        assert!(!w_half
            .iter()
            .any(|w| w.contains("NEC-2 applies only the last")));
    }

    /// FND-108: a plane-wave receive deck solves for currents through the shared
    /// structure solve, and the impedance path refuses it naming that route.
    #[test]
    fn a_receive_deck_solves_for_currents_and_is_refused_for_impedance() {
        let deck_src =
            "CE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE\nEX 1 1 1 0 30 0 0\nFR 0 1 0 0 14.2 0\nEN\n";
        let parsed = parse(deck_src).expect("deck parses");
        let kind = nec_solver::validate::SolverKind::Hallen;
        let solved = solve_structure(
            &parsed.deck,
            14.2e6,
            kind,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm,
            DeckCaveats::Here,
        )
        .expect("a receive deck solves");
        // nec2c's centre current for this deck, -2.6778e-2 + j1.6886e-2 A.
        let centre = solved.wire[25];
        let want = Complex64::new(-2.6778e-2, 1.6886e-2);
        assert!((centre - want).norm() < 0.06 * want.norm(), "{centre}");
        let err = solve_at_freq(
            &parsed.deck,
            14.2e6,
            kind,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm,
            DeckCaveats::Here,
        )
        .expect_err("no feedpoint");
        assert!(err.contains("solve_currents_deck_str"), "{err}");
    }

    /// The control. Without it, a guard that refused every deck would pass above.
    #[test]
    fn one_current_source_still_solves_through_the_bindings() {
        let deck_src = "CE\nGW 1 21 0 0 -5.0 0 0 5.0 0.001\nGE\nEX 4 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
        let parsed = parse(deck_src).expect("deck parses");
        let (rec, _warnings) = solve_at_freq(
            &parsed.deck,
            14.2e6,
            nec_solver::validate::SolverKind::Hallen,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm,
            DeckCaveats::Here,
        )
        .expect("a single current source is the supported case");
        // A current source at the centre of a 21-segment half-wave element:
        // finite, non-zero, and priced from the solved port voltage.
        let z_re = rec.first().z.re;
        assert!(
            z_re.is_finite() && z_re > 0.0,
            "expected a real positive resistance, got {rec:?}"
        );
    }
    /// FND-282 at the bindings' entry point: tag 0 names an absolute segment
    /// number. `EX 0 0 32` on two 21-segment dipoles is wire 2's 11th and the
    /// record says so; `LD 4 0 11 11` loads the one segment `LD 4 1 11 11` does.
    #[test]
    fn tag_zero_names_an_absolute_segment() {
        let two = |cards: &str| {
            format!(
                "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGW 2 21 1 0 -2.5 1 0 2.5 0.001\nGE 0\n{cards}FR 0 1 0 0 29.9 0\nEN\n"
            )
        };
        for kind in [
            nec_solver::validate::SolverKind::Hallen,
            nec_solver::validate::SolverKind::Mpie,
        ] {
            let solve = |src: &str| {
                let parsed = parse(src).expect("deck parses");
                solve_at_freq(
                    &parsed.deck,
                    29.9e6,
                    kind,
                    nec_solver::HallenBasis::Pulse,
                    GroundSolver::Rcm,
                    DeckCaveats::Here,
                )
                .expect("solves")
                .0
            };
            let abs = solve(&two("EX 0 0 32 0 1 0\n"));
            let tagged = solve(&two("EX 0 2 11 0 1 0\n"));
            let (abs, tagged) = (abs.first(), tagged.first());
            assert_eq!((abs.tag, abs.seg), (2, 11), "{kind:?}");
            assert!((abs.z - tagged.z).norm() < 1e-9, "{kind:?}");
            let a = solve(&two("EX 0 1 11 0 1 0\nLD 4 0 11 11 0 1000\n")).first();
            let b = solve(&two("EX 0 1 11 0 1 0\nLD 4 1 11 11 0 1000\n")).first();
            assert!((a.z - b.z).norm() < 1e-9, "{kind:?}");
        }
    }

    /// FND-308: every feedpoint, not the first alone. Two dipoles driven 1 V and
    /// j1 V, so the rows differ; nec2c 1.3.1 gives 81.320 + j210.13 and
    /// 61.129 + j37.061, and this 21-segment mesh puts fnec 2.6 % and 2.7 % from
    /// them (both codes converge on the pair as the mesh refines — see the CLI's
    /// `json_carries_every_feedpoint_of_a_two_source_deck`). The first row is the
    /// one the dict's top level reports.
    #[test]
    fn every_feedpoint_of_a_two_source_deck_is_returned() {
        let deck_src = "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGW 2 21 2.5 0 -2.5 2.5 0 2.5 0.001\nGE 0\nEX 0 1 11 0 1 0\nEX 0 2 11 0 0 1\nFR 0 1 0 0 29.9 0\nEN\n";
        let parsed = parse(deck_src).expect("deck parses");
        let (rec, _) = solve_at_freq(
            &parsed.deck,
            29.9e6,
            nec_solver::validate::SolverKind::Hallen,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm,
            DeckCaveats::Here,
        )
        .expect("solves");
        assert_eq!(rec.feeds.len(), 2, "{rec:?}");
        for (f, (tag, want)) in rec.feeds.iter().zip([
            (1, Complex64::new(81.320, 210.13)),
            (2, Complex64::new(61.129, 37.061)),
        ]) {
            assert_eq!((f.tag, f.seg), (tag, 11), "{rec:?}");
            let rel = (f.z - want).norm() / want.norm();
            assert!(rel < 0.035, "tag {tag}: {} vs nec2c {want} ({rel:.4})", f.z);
        }
        // The control: one source, one row.
        let one = parse(&deck_src.replace("EX 0 2 11 0 0 1\n", "")).expect("parses");
        let (rec, _) = solve_at_freq(
            &one.deck,
            29.9e6,
            nec_solver::validate::SolverKind::Hallen,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm,
            DeckCaveats::Here,
        )
        .expect("solves");
        assert_eq!(rec.feeds.len(), 1, "{rec:?}");
    }
}
