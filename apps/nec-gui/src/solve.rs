// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Single-frequency Hallen solve — thin wrapper around `nec_solver` for use
//! by the GUI.  Returns every feedpoint's impedance, in deck order, the first of
//! which is the one the chart and the headline fields show (FND-336).

use nec_solver::surface_wave::GroundSolver;
use nec_solver::validate::PivotRatio;
use std::collections::HashMap;
use std::path::Path;

use nec_model::deck::NecDeck;
use nec_parser::parse;
use nec_solver::validate;
use nec_solver::{
    assemble_z_matrix_with_ground, build_excitation, ground_model_from_deck, CurrentShape,
    FarFieldPoint, GroundModel, HallenBasis, PatternInput, Segment,
};
use num_complex::Complex64;

// ---------------------------------------------------------------------------
// Variable-substitution helper
// ---------------------------------------------------------------------------

/// Load a flat string-to-string variable map from a `.toml` or `.json` file.
///
/// Accepts TOML (default) or JSON (detected by `.json` extension) flat
/// key-value maps.  Integer and float values are accepted and converted to
/// strings.  Returns `Err` with a human-readable message on any failure.
fn load_vars(path: &Path) -> Result<HashMap<String, String>, String> {
    let src = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read vars file '{}': {e}", path.display()))?;

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ext == "json" {
        // Minimal flat-JSON-object parser (avoids serde_json in deps).
        let s = src.trim();
        if !s.starts_with('{') || !s.ends_with('}') {
            return Err(format!(
                "'{}': JSON vars file must be a top-level object",
                path.display()
            ));
        }
        let inner = s[1..s.len() - 1].trim();
        let mut map = HashMap::new();
        if inner.is_empty() {
            return Ok(map);
        }
        // Naive split on top-level commas (no nested objects supported).
        for raw_pair in inner.split(',') {
            let pair = raw_pair.trim();
            if pair.is_empty() {
                continue;
            }
            let colon = pair
                .find(':')
                .ok_or_else(|| format!("'{}': malformed JSON pair: {pair}", path.display()))?;
            let raw_key = pair[..colon].trim().trim_matches('"');
            let raw_val = pair[colon + 1..].trim().trim_matches('"');
            map.insert(raw_key.to_string(), raw_val.to_string());
        }
        Ok(map)
    } else {
        let table: toml::Table = toml::from_str(&src)
            .map_err(|e| format!("'{}': TOML parse error: {e}", path.display()))?;
        let mut map = HashMap::new();
        for (k, v) in table {
            match v {
                toml::Value::String(s) => {
                    map.insert(k, s);
                }
                toml::Value::Integer(i) => {
                    map.insert(k, i.to_string());
                }
                toml::Value::Float(f) => {
                    map.insert(k, format!("{f}"));
                }
                other => {
                    return Err(format!(
                        "'{}': variable '{k}' has unsupported type {} — use strings or numbers",
                        path.display(),
                        other.type_str()
                    ));
                }
            }
        }
        Ok(map)
    }
}

/// Apply variable substitution to `input` if `vars_path` is provided.
/// Returns the (possibly substituted) string or an error.
fn apply_vars(input: &str, vars_path: Option<&str>) -> Result<String, String> {
    if let Some(vp) = vars_path {
        let vars = load_vars(Path::new(vp))?;
        nec_parser::template::substitute(input, &vars).map_err(|e| e.to_string())
    } else {
        Ok(input.to_owned())
    }
}

/// Read a deck file as UTF-8 text: every deck read in the GUI comes here, so a
/// deck that is not UTF-8 is refused with the CLI's words, naming its line and
/// byte (FND-498).
fn read_input(path: &Path) -> Result<String, String> {
    nec_parser::read_deck(path).map_err(|e| format!("cannot read '{}': {e}", path.display()))
}

/// How a GUI user reaches the MPIE: a picker, not a command-line flag.
///
/// The shared diagnostics take this from the caller precisely so neither frontend
/// quotes the other's interface — telling someone with a solver dropdown in front
/// of them to "re-run with `--solver mpie`" describes a program they are not using.
pub const GUI_MPIE_REMEDY: &str = "switch the solver to MPIE";

/// The solver the GUI will run. Re-exported so the rest of the app names one type.
pub use nec_solver::validate::SolverKind;

/// The views [`validate::first_frequency_note`] names in the GUI: every one that
/// solves the deck's own `FR` (the 3-D currents and pattern included).
const GUI_SINGLE_FREQUENCY_VIEWS: &str = "the Solve, Currents and Pattern views";
/// Where the rest of a several-point card is solved. The Sweep tab does not read
/// the card: its range is typed, and replaces it (FND-428).
const GUI_SINGLE_FREQUENCY_REMEDY: &str =
    "to solve the others, enter their range on the Sweep tab, or run `fnec` on the deck";

/// The diagnostic context for a GUI solve on `solver`.
fn gui_ctx(solver: SolverKind) -> nec_solver::validate::SolverContext<'static> {
    nec_solver::validate::SolverContext {
        kind: solver,
        mpie_remedy: GUI_MPIE_REMEDY,
        // The GUI has no Sommerfeld option, so its caveats name none (FND-217).
        sommerfeld_remedy: None,
        // The window already solves in the linear basis.
        linear_remedy: None,
        // The GUI's loads are the deck's own; the negative-resistance sites
        // describe them with `with_loads` (FND-209).
        loads: nec_solver::validate::RunLoads::NONE,
        // The basis every GUI solve asks for, so the caveats describe that solve.
        hallen_basis: GUI_HALLEN_BASIS,
        ground_solver: gui_ground_solver(),
    }
}

/// One feedpoint's impedance, named by the segment it is measured at.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FeedRow {
    /// Wire tag of the driven segment.
    pub tag: usize,
    /// Segment index within that tag.
    pub seg: usize,
    pub z_re: f64,
    pub z_im: f64,
}

/// Result of a successful single-frequency solve.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SolveResult {
    /// Frequency in MHz.
    pub freq_mhz: f64,
    /// The SHOWN feed's resistance (Ω): the first feedpoint's. With several
    /// sources [`SolveResult::feeds`] lists them all, in deck order (FND-336).
    pub z_re: f64,
    /// The shown feed's reactance (Ω).
    pub z_im: f64,
    /// Caveats for this deck on the solver that produced it (unreliable
    /// topology, deferred ground, unsupported loads). They are solver-dependent:
    /// on Hallén a junction or loop earns a caveat naming the MPIE, and on the
    /// MPIE that caveat is absent because it models those correctly.
    pub warnings: Vec<String>,
    /// Wire tag the impedance was measured at.
    pub feed_tag: usize,
    /// Segment index within that tag.
    ///
    /// Reported so the panel can say *where* the impedance came from, and so a
    /// test can check that the GUI resolved the right `EX` card rather than
    /// asking the seam directly and proving nothing about the GUI (FND-031).
    pub feed_seg: usize,
    /// Every feedpoint, in deck order (one entry per driven segment, FND-305):
    /// the first is the one `z_re`/`z_im`/`feed_tag`/`feed_seg` describe. A deck
    /// with several sources used to show the first and say nothing of the rest
    /// (FND-336).
    pub feeds: Vec<FeedRow>,
    /// `Σ ½Re(V·I*)` over the feeds: the net power the driven ports accept, which
    /// is what passivity constrains (FND-330).
    pub net_power_w: f64,
    /// The Hallén basis the solve answered in, confirmed against the one asked
    /// for — `pulse` or `linear` (FND-504); `None` on the MPIE, which has none.
    pub hallen_basis: Option<&'static str>,
    /// How a real ground was solved: `rcm`, `sommerfeld-applied`, or
    /// `sommerfeld-declined-resolution`. `None` without one, and on the MPIE, which has the
    /// surface wave in every solve.
    pub ground_solver: Option<&'static str>,
}

/// One row in the sweep result table.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SweepPoint {
    pub freq_mhz: f64,
    /// The SHOWN feed's impedance (the first feedpoint's): what the chart, the
    /// table and the cursor plot. [`SweepPoint::feeds`] carries every feed.
    pub z_re: f64,
    pub z_im: f64,
    /// Every feedpoint at this frequency, in deck order; the first is the one
    /// plotted. A sweep point used to carry one feed's `Re Z` only, so a second
    /// source of any size silenced the negative-resistance tripwire (FND-336).
    pub feeds: Vec<FeedRow>,
    /// `Σ ½Re(V·I*)` at this point, what the aggregate decides on (FND-330).
    pub net_power_w: f64,
}

/// The feeds of a priced deck as the GUI carries them.
fn feed_rows(priced: &[nec_solver::PricedFeed]) -> Vec<FeedRow> {
    priced
        .iter()
        .map(|f| FeedRow {
            tag: f.tag,
            seg: f.seg,
            z_re: f.z.re,
            z_im: f.z.im,
        })
        .collect()
}

/// What the picker says about a solver, beside its name. `solver_hints.rs` solves
/// what each line claims.
pub fn solver_hint(solver: SolverKind) -> &'static str {
    match solver {
        SolverKind::Hallen => {
            "Hallén's integral equation — the default; solves junctions, loops, loads, \
             networks and real ground"
        }
        SolverKind::Mpie => {
            "mixed-potential EFIE — an independent second opinion; no TL or NT cards, no wire \
             touching the ground"
        }
    }
}

/// The result panel's lines. One feed reads as it always did; several name each
/// feed by its tag and segment and give the net input power, so a number is never
/// shown without saying which port it belongs to (FND-336).
pub fn impedance_lines(r: &SolveResult) -> Vec<String> {
    let mut lines = impedance_value_lines(r);
    // The Hallén basis the solve answered in, last (FND-504).
    if let Some(basis) = r.hallen_basis {
        lines.push(format!("Basis      : {basis}"));
    }
    if let Some(ground) = r.ground_solver {
        lines.push(format!("Ground     : {ground}"));
    }
    lines
}

/// [`impedance_lines`] without the basis line.
fn impedance_value_lines(r: &SolveResult) -> Vec<String> {
    let mut lines = vec![format!("Frequency  : {:.3} MHz", r.freq_mhz)];
    if r.feeds.len() > 1 {
        lines.push(format!(
            "{} feedpoints, net input power {:.4e} W:",
            r.feeds.len(),
            r.net_power_w
        ));
        for (i, f) in r.feeds.iter().enumerate() {
            lines.push(format!(
                "Feed {} (tag {} segment {}): Z = {:.3} {} j{:.3} Ω, |Z| = {:.3} Ω",
                i + 1,
                f.tag,
                f.seg,
                f.z_re,
                if f.z_im.is_sign_negative() { "-" } else { "+" },
                f.z_im.abs(),
                f.z_re.hypot(f.z_im),
            ));
        }
        return lines;
    }
    lines.push(format!("Z_re       : {:.3} Ω", r.z_re));
    lines.push(format!("Z_im       : {:+.3} Ω", r.z_im));
    lines.push(format!("|Z|        : {:.3} Ω", r.z_re.hypot(r.z_im)));
    lines
}

/// What the Sweep tab plots when its points carry several feeds, or `None` for one
/// (FND-336): the chart, the table and the cursor follow the first feed, and the
/// tab says so rather than leaving the reader to assume it is the only one.
pub fn shown_feed_note(points: &[SweepPoint]) -> Option<String> {
    let p = points.iter().find(|p| p.feeds.len() > 1)?;
    let f = p.feeds[0];
    Some(format!(
        "plotting feed tag {} segment {} (1 of {} feedpoints)",
        f.tag,
        f.seg,
        p.feeds.len()
    ))
}

/// Run a Hallen solve on the NEC deck at `path` and return the feedpoint
/// impedance at the first frequency found in the `FR` card.
///
/// If `vars_path` is `Some(path)`, the file is loaded as a variable map and
/// `$VAR` tokens in the deck are substituted before parsing.
///
/// Returns `Err` with a human-readable message if the file cannot be read,
/// parsed, or solved.
pub fn solve_deck_path(
    path: &Path,
    vars_path: Option<&str>,
    solver: SolverKind,
) -> Result<SolveResult, String> {
    let input = read_input(path)?;
    let input = apply_vars(&input, vars_path)?;
    solve_deck_str(&input, solver)
}

/// Parse a deck (with optional `$VAR` substitution) and build **only** its
/// geometry — no solve — for the 3-D viewport (GUI-CHK-002). Cheap enough to run
/// on every valid edit for instant visual feedback.
pub fn load_geometry_path(
    path: &Path,
    vars_path: Option<&str>,
) -> Result<crate::mesh::SceneGeometry, String> {
    let input = read_input(path)?;
    let input = apply_vars(&input, vars_path)?;
    load_geometry_str(&input)
}

/// Build the viewport geometry from a raw NEC deck string.
pub fn load_geometry_str(deck_text: &str) -> Result<crate::mesh::SceneGeometry, String> {
    let parsed = parse(deck_text).map_err(|e| e.to_string())?;
    let deck = &parsed.deck;
    // The view draws the mesh that is solved: Hallén's (free ends in thirds,
    // FND-227, a feed's or a load's segment in shorter pieces, FND-588) — except for a deck only Hallén refuses (a loop or junction with a
    // one-segment run too short to split), which only the MPIE solves, so its own
    // segments are the solved mesh and what the view shows.
    let solved = nec_solver::geometry_for(deck, SolverKind::Hallen, GUI_HALLEN_BASIS, &[]);
    let segs = match solved {
        Err(e) if e.is_hallen_only() => nec_solver::build_deck_geometry(deck),
        other => other,
    }
    .map_err(|e| e.to_string())?;
    if segs.is_empty() {
        return Err("deck has no wire geometry (no GW cards?)".to_string());
    }
    let has_ground = !matches!(ground_model_from_deck(deck), GroundModel::FreeSpace);
    let f3 = |p: [f64; 3]| [p[0] as f32, p[1] as f32, p[2] as f32];
    let wires = segs.iter().map(|s| (f3(s.start), f3(s.end))).collect();
    Ok(crate::mesh::SceneGeometry::from_segments(wires, has_ground))
}

/// Parse a deck file (with optional `$VAR` substitution) into an editable
/// [`ModelDoc`] for the visual wire editor (GUI-CHK-007). No solve.
pub fn load_model_doc_path(
    path: &Path,
    vars_path: Option<&str>,
) -> Result<crate::model_doc::ModelDoc, String> {
    let input = read_input(path)?;
    let input = apply_vars(&input, vars_path)?;
    load_model_doc_str(&input)
}

/// Build an editable [`ModelDoc`] from a raw NEC deck string.
pub fn load_model_doc_str(deck_text: &str) -> Result<crate::model_doc::ModelDoc, String> {
    let parsed = parse(deck_text).map_err(|e| e.to_string())?;
    Ok(crate::model_doc::ModelDoc::from_deck(&parsed.deck))
}

/// Solve a deck and return its geometry **with** per-segment current magnitudes
/// (mA), aligned to the wire order, for current-colored 3-D display (GUI-CHK-004).
pub fn load_currents_path(
    path: &Path,
    vars_path: Option<&str>,
    solver: SolverKind,
) -> Result<crate::mesh::GeometryCurrents, String> {
    let input = read_input(path)?;
    let input = apply_vars(&input, vars_path)?;
    load_currents_str(&input, solver)
}

/// Build geometry + current magnitudes from a raw NEC deck string.
pub fn load_currents_str(
    deck_text: &str,
    solver: SolverKind,
) -> Result<crate::mesh::GeometryCurrents, String> {
    let SolvedDeck {
        segs,
        currents,
        source_currents: _source_currents,
        freq_hz,
        ground,
        v_vec: _v_vec,
        port_voltage: _port_voltage,
        ..
    } = solve_for_currents(deck_text, solver)?;
    let has_ground = !matches!(ground, GroundModel::FreeSpace);
    let f3 = |p: [f64; 3]| [p[0] as f32, p[1] as f32, p[2] as f32];
    let wires = segs.iter().map(|s| (f3(s.start), f3(s.end))).collect();
    let currents_ma = currents
        .iter()
        .map(|i| (i.norm() * 1000.0) as f32)
        .collect();
    Ok(crate::mesh::GeometryCurrents {
        geometry: crate::mesh::SceneGeometry::from_segments(wires, has_ground),
        currents_ma,
        freq_mhz: freq_hz / 1e6,
    })
}

/// Solve a deck and return its geometry plus a full-sphere far-field gain grid
/// for the 3-D radiation-pattern lobe (GUI-CHK-005).
pub fn pattern_grid_path(
    path: &Path,
    vars_path: Option<&str>,
    solver: SolverKind,
) -> Result<crate::mesh::PatternSolve, String> {
    let input = read_input(path)?;
    let input = apply_vars(&input, vars_path)?;
    pattern_grid_str(&input, solver)
}

/// Build geometry + full-sphere pattern grid from a raw NEC deck string.
pub fn pattern_grid_str(
    deck_text: &str,
    solver: SolverKind,
) -> Result<crate::mesh::PatternSolve, String> {
    use crate::mesh::{LOBE_N_PHI, LOBE_N_THETA};
    let SolvedDeck {
        segs,
        currents,
        source_currents,
        freq_hz,
        ground,
        v_vec,
        port_voltage,
        shape,
        stamps,
    } = solve_for_currents(deck_text, solver)?;

    let (nt, np) = (LOBE_N_THETA, LOBE_N_PHI);
    let mut points = Vec::with_capacity(nt * np);
    for it in 0..nt {
        let theta = it as f64 * 180.0 / (nt - 1) as f64;
        for ip in 0..np {
            let phi = ip as f64 * 360.0 / (np - 1) as f64;
            points.push(FarFieldPoint {
                theta_deg: theta,
                phi_deg: phi,
            });
        }
    }
    // Directivity becomes gain over lossy ground, as the CLI has done since
    // PH9-CHK-003. Without this the same deck's lobe read as gain in one frontend
    // and directivity in the other, with nothing saying which (FND-053). The
    // pattern and the correction share one power integral, as the CLI's do
    // (FND-412).
    let p_in = gui_input_power(deck_text, &segs, &source_currents, &v_vec, port_voltage);
    let pattern = PatternInput::of(&segs, &currents, freq_hz, &ground, shape, &stamps);
    let (results, delta_db) = nec_solver::radiation_pattern_and_gain_correction(
        &pattern, freq_hz, &points, &ground, p_in,
    );
    // `unwrap_or(0.0)` means the correction was unavailable (no input power),
    // not that it is zero (FND-114).
    let delta_db = delta_db.unwrap_or(0.0);
    let gains_dbi = results
        .iter()
        .map(|r| (r.gain_total_dbi + delta_db) as f32)
        .collect();

    let has_ground = !matches!(ground, GroundModel::FreeSpace);
    let f3 = |p: [f64; 3]| [p[0] as f32, p[1] as f32, p[2] as f32];
    let wires = segs.iter().map(|s| (f3(s.start), f3(s.end))).collect();
    Ok(crate::mesh::PatternSolve {
        geometry: crate::mesh::SceneGeometry::from_segments(wires, has_ground),
        grid: crate::mesh::PatternGrid {
            n_theta: nt,
            n_phi: np,
            gains_dbi,
        },
        freq_mhz: freq_hz / 1e6,
    })
}

/// Run a Hallen solve on `deck_text` (a raw NEC deck string).
/// Reject a deck the solver cannot honestly take, and collect the caveats for one
/// it can.
///
/// The GUI used to do neither: it went straight from `build_geometry` to
/// `solve_hallen`, so a deck the CLI refuses outright — wires crossing mid-span, a
/// source on a degenerate segment, a wire reaching into an active ground — solved
/// silently here and returned a wrong number (review-260719 FIND-006/007). Both
/// halves now come from `nec_solver::validate`, so the GUI and the CLI cannot drift
/// apart on what is accepted or on what a diagnostic says.
///
/// `Err` is a hard rejection; `Ok` carries the warnings to render.
fn validate_deck(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    freq_hz: f64,
    parse_warnings: &[nec_parser::ParseError],
    solver: SolverKind,
) -> Result<Vec<String>, String> {
    validate_deck_at(
        deck,
        segs,
        ground,
        validate::RunFrequencies::Deck,
        freq_hz,
        parse_warnings,
        solver,
    )
}

/// [`validate_deck`] for a run whose frequencies may not be the deck's `FR`
/// (FND-344): the diagnostics are [`validate::diagnose_at`]'s, so the refusal and
/// the caveats are asked of the frequencies the run solves, and the load and
/// network notes are read at one of them — the lowest usable, as the joined-gap
/// and low-ground caveats are, since the deck's `FR` is not a frequency this run
/// has. `deck_freq_hz` is the deck's governing `FR` (`0.0` for none), used only
/// for [`validate::RunFrequencies::Deck`].
fn validate_deck_at(
    deck: &NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    frequencies: validate::RunFrequencies<'_>,
    deck_freq_hz: f64,
    parse_warnings: &[nec_parser::ParseError],
    solver: SolverKind,
) -> Result<Vec<String>, String> {
    let mut warnings: Vec<String> = parse_warnings.iter().map(ToString::to_string).collect();
    let (diags, stamps_hz) = match frequencies {
        validate::RunFrequencies::Deck => (
            validate::diagnose(deck, segs, ground, deck_freq_hz, gui_ctx(solver)),
            deck_freq_hz,
        ),
        validate::RunFrequencies::Given { hz, .. } => (
            validate::diagnose_at(deck, segs, ground, frequencies, gui_ctx(solver)),
            nec_solver::lowest_usable_hz(hz).unwrap_or(0.0),
        ),
    };
    // Every view that reads the deck's own `FR` solves its first point (FND-428):
    // say which, and leave out the CLI's truncation sentence, which is false here.
    let deck_run = matches!(frequencies, validate::RunFrequencies::Deck);
    let truncation = deck_run
        .then(|| validate::fr_truncation_warning(deck))
        .flatten();
    for d in diags {
        match d.level {
            nec_model::DiagnosticLevel::Error => return Err(d.message),
            nec_model::DiagnosticLevel::Warning if Some(&d.message) == truncation.as_ref() => {}
            nec_model::DiagnosticLevel::Warning => warnings.push(d.message),
        }
    }
    if deck_run {
        warnings.extend(validate::first_frequency_note(
            deck,
            GUI_SINGLE_FREQUENCY_VIEWS,
            GUI_SINGLE_FREQUENCY_REMEDY,
        ));
    }
    // Warnings only — no matrix here. The same seam the solve paths use, so the
    // caveats shown and the stamps applied cannot describe different card sets;
    // this used to rebuild loads and TL by hand and miss NT entirely.
    warnings.extend(nec_solver::build_deck_stamps(deck, segs, stamps_hz).warnings);
    Ok(warnings)
}

/// Deck-level diagnostics, independent of which tab the user is on.
///
/// The caveats `validate_deck` produces are about the *deck* — its geometry, its
/// ground model, its topology — not about whether you asked for an impedance, a
/// sweep or a pattern. Only the impedance panel rendered them, so a user who ran
/// only sweeps or only patterns saw none of it (review-260719, GUI follow-up).
///
/// Best-effort by design: a deck that cannot be parsed or built returns an empty
/// list, because the action the user actually ran reports that failure itself and
/// repeating it in a caveats strip would be noise.
pub fn deck_warnings(deck_text: &str, solver: SolverKind) -> Vec<String> {
    deck_warnings_at(deck_text, solver, validate::RunFrequencies::Deck)
}

/// [`deck_warnings`] for the run the user is about to start: with
/// [`validate::RunFrequencies::Given`] the strip is the deck's caveats at those
/// frequencies and is empty exactly when the run's own refusal would refuse them
/// (FND-344) — it used to ask the deck's `FR` for a sweep that never reads it.
pub fn deck_warnings_at(
    deck_text: &str,
    solver: SolverKind,
    frequencies: validate::RunFrequencies<'_>,
) -> Vec<String> {
    let Ok(parsed) = parse(deck_text) else {
        return Vec::new();
    };
    let deck = &parsed.deck;
    let Ok(segs) = nec_solver::geometry_for(deck, solver, GUI_HALLEN_BASIS, &[]) else {
        return Vec::new();
    };
    let ground = ground_model_from_deck(deck);
    // The *governing* FR card — the last one — through the shared expansion, not
    // the first card read inline. Three sites in this file read the first card,
    // which is a divergent copy of a decision `nec_solver::frequency` now owns
    // (FND-057). The `0.0` placeholder for an FR-less deck is unchanged; the
    // caveat producers guard against it explicitly.
    let freq_hz = nec_solver::frequencies_hz(deck)
        .first()
        .copied()
        .unwrap_or(0.0);
    // A hard rejection is surfaced by the action itself; keep only the caveats.
    validate_deck_at(
        deck,
        &segs,
        &ground,
        frequencies,
        freq_hz,
        &parsed.warnings,
        solver,
    )
    .unwrap_or_default()
}

pub fn solve_deck_str(deck_text: &str, solver: SolverKind) -> Result<SolveResult, String> {
    solve_deck_str_at(
        deck_text,
        solver,
        nec_solver::validate::residual_caveat_threshold()?,
    )
}

/// [`solve_deck_str`] with the FND-302 caveat's threshold given — the seam its
/// tests use to make the caveat fire through the real solve.
pub(crate) fn solve_deck_str_at(
    deck_text: &str,
    solver: SolverKind,
    caveat_threshold: f64,
) -> Result<SolveResult, String> {
    let parsed = parse(deck_text).map_err(|e| e.to_string())?;
    let deck = &parsed.deck;

    // --- geometry & excitation -------------------------------------------
    let segs = nec_solver::geometry_for(deck, solver, GUI_HALLEN_BASIS, &[])
        .map_err(|e| e.with_mpie_remedy(GUI_MPIE_REMEDY))?;
    let ground = ground_model_from_deck(deck);

    // --- frequency -------------------------------------------------------
    // The governing FR card, via the shared expansion (FND-057).
    let freq_hz = nec_solver::frequencies_hz(deck)
        .first()
        .copied()
        .ok_or_else(|| {
            // One sentence for all four frontends (FND-070). No `--sweep-config`
            // remedy here: this path takes its frequency from the deck only.
            nec_solver::validate::no_frequency_error(
                &nec_solver::frequencies_hz(deck),
                "Add an `FR` card to the deck.",
            )
            .unwrap_or_else(|| "deck has no FR card".to_string())
        })?;

    // --- validation (before any solve) -----------------------------------
    let warnings = validate_deck(deck, &segs, &ground, freq_hz, &parsed.warnings, solver)?;
    // After the refusals, as the CLI and the worker do: a deck with two faults
    // names the same one on every frontend (FND-180).
    let v_vec = build_excitation(deck, &segs).map_err(|e| e.to_string())?;

    // --- impedance matrix ------------------------------------------------
    // Only the Hallén path consumes it. The MPIE builds its own system from the
    // geometry and ignores `z_mat` entirely, so assembling it there was an O(N²)
    // fill computed and thrown away on every solve.
    let mut z_mat = hallen_z_matrix(&segs, freq_hz, &ground, solver);

    // --- Hallen solve ----------------------------------------------------
    let SolvedCurrents {
        source_currents,
        port_voltage,
        quality,
        hallen_basis,
        ground_solver,
        ..
    } = solve_currents(deck, &segs, &mut z_mat, freq_hz, &ground, solver)?;

    // --- feedpoint impedance --------------------------------------------
    let priced = price_deck_feeds(deck, &segs, &v_vec, &source_currents, port_voltage)?;
    let (z, tag, seg) = (priced[0].z, priced[0].tag, priced[0].seg);
    let feeds = feed_rows(&priced);
    let net_power_w = nec_solver::net_input_power_w(&priced);

    // FND-014: physically impossible results were reported here without a caveat.
    // `warnings` is already rendered by `impedance_view`, so this needs no new
    // display path — only the check that was missing.
    let mut warnings = warnings;
    // FND-330: decided on net input power when several feedpoints drive the deck —
    // the first feed's own `Re Z` may be negative on a passive phased array. Every
    // port is handed over (FND-336), so the line names each one whose own
    // resistance is negative, as the CLI's does for the same deck.
    let ports: Vec<nec_solver::validate::FeedPort> = priced
        .iter()
        .map(|f| nec_solver::validate::FeedPort {
            tag: f.tag,
            seg: f.seg,
            z_re: f.z.re,
        })
        .collect();
    if let Some(w) = nec_solver::validate::feed_passivity_warning(
        &ports,
        ports.len(),
        net_power_w,
        deck,
        &segs,
        gui_ctx(solver).with_loads(nec_solver::validate::RunLoads::of_run(
            deck,
            &segs,
            &[],
            &[freq_hz],
        )),
    ) {
        warnings.push(w);
    }
    warnings.extend(quality.caveats(caveat_threshold));

    Ok(SolveResult {
        freq_mhz: freq_hz / 1_000_000.0,
        z_re: z.re,
        z_im: z.im,
        warnings,
        feed_tag: tag,
        feed_seg: seg,
        feeds,
        net_power_w,
        hallen_basis: hallen_basis.map(nec_solver::ConfirmedBasis::label),
        ground_solver,
    })
}

/// The Hallén basis every GUI solve asks for (FND-504): the default. The GUI has no
/// control for it (PR 6 decision D6); `fnec --hallen-basis pulse` solves in the other.
const GUI_HALLEN_BASIS: HallenBasis = nec_solver::DEFAULT_HALLEN_BASIS;

/// The ground every GUI solve asks for: the default of its basis. No control for it, as for
/// the basis; the result panel names the one solved.
fn gui_ground_solver() -> GroundSolver {
    GroundSolver::or_default(None, GUI_HALLEN_BASIS)
}

/// The currents for a deck at one frequency, on whichever solver and drive it carries.
///
/// One step, three callers. The single solve, the sweep and the currents/pattern
/// view each had their own copy of "build the RHS and call `solve_hallen`", and
/// adding a current-source branch to one of them would have made an `EX 4` deck
/// solvable on one tab and refused on three — the FND-038 shape. The solver
/// picker branches here for the same reason: a picker that changed only the Solve
/// tab would be that defect again, one solver over.
///
/// A current-source deck cannot be handled by branching at the *pricing* step:
/// its excitation vector is all zeros, so `V/I` has nothing to work with. It needs
/// a different solve, which is why the branch is here (FND-045).
///
/// Returns the port voltage for a current-source deck, and `None` for a delta gap.
/// A deck carrying both is refused before this by `validate::pre_solve_error`
/// (FND-036), so the two cases really are exclusive.
/// The stamped Hallén impedance matrix, or an empty one on the MPIE path.
///
/// The MPIE assembles its own system from the geometry and never reads this, so
/// filling it there is pure waste — an O(N²) matrix built and discarded, and on
/// a sweep once per frequency point. Returning an empty matrix rather than an
/// `Option` keeps the one call signature for `solve_currents`, whose MPIE branch
/// returns before touching it.
fn hallen_z_matrix(
    segs: &[Segment],
    freq_hz: f64,
    ground: &GroundModel,
    solver: SolverKind,
) -> nec_solver::ZMatrix {
    if solver == SolverKind::Mpie {
        return nec_solver::ZMatrix::new(0);
    }
    assemble_z_matrix_with_ground(segs, freq_hz, ground)
}

#[allow(clippy::too_many_arguments)]
fn solve_currents(
    deck: &nec_model::deck::NecDeck,
    segs: &[nec_solver::Segment],
    z_mat: &mut nec_solver::ZMatrix,
    freq_hz: f64,
    ground: &GroundModel,
    solver: SolverKind,
) -> Result<SolvedCurrents, String> {
    // The MPIE builds its own system from the geometry, so it takes neither the
    // assembled `z_mat` nor the Hallén endpoint/junction bookkeeping. Its
    // refusals travel inside `solve_mpie_session` (#414), so this branch cannot
    // hand it a deck it would answer wrongly.
    if solver == SolverKind::Mpie {
        let currents = nec_solver::solve_mpie_session(deck, segs, ground, freq_hz, &[])
            .map_err(|e| e.to_string())?;
        return Ok(SolvedCurrents {
            source_currents: currents.clone(),
            currents,
            port_voltage: None,
            quality: SolveQuality::default(),
            hallen_basis: None,
            ground_solver: None,
        });
    }

    // One call for every Hallén route (#FND-121). This used to be a
    // current-source branch followed by a plain `solve_hallen`, with no arm for
    // the conductor-path basis the CLI had — so the GUI answered a bent or split
    // geometry on the wrong basis and showed the result with no caveat, because
    // the shared caveat producer suppresses the junction warning for exactly
    // that class.
    // Loads are applied by the session as matrix columns in the basis that runs
    // (FND-122), so they arrive here as data and are stamped into the matrix that
    // is solved. Deltas, not assignments: this runs once per matrix.
    let loads = nec_solver::build_deck_stamps(deck, segs, freq_hz).diagonal;
    let (routed, solved_ground) = nec_solver::solve_hallen_over_ground(
        deck,
        segs,
        z_mat,
        freq_hz,
        &loads,
        GUI_HALLEN_BASIS,
        gui_ground_solver(),
    )
    .map_err(|e| e.to_string())?;
    // The output-layer check (FND-504): nothing is shown from a solve that
    // answered in another basis than the one asked for.
    let confirmed =
        HallenBasis::confirm(GUI_HALLEN_BASIS, routed.basis).map_err(|e| e.to_string())?;
    Ok(SolvedCurrents {
        source_currents: routed.source_currents(),
        currents: routed.currents,
        port_voltage: routed.port_voltage,
        quality: SolveQuality {
            residual_rel: routed.residual.map(|(_, rel)| rel),
            pivot_ratio: routed.pivot_ratio.map(PivotRatio::Hallen),
        },
        hallen_basis: Some(confirmed),
        ground_solver: solved_ground.label(),
    })
}

/// How well a Hallén system was solved, each figure `None` where its route has none.
#[derive(Debug, Clone, Copy, Default)]
pub struct SolveQuality {
    /// The relative residual (FND-302/306).
    pub residual_rel: Option<f64>,
    /// [`nec_solver::HallenRouted::pivot_ratio`].
    pub pivot_ratio: Option<PivotRatio>,
}

impl SolveQuality {
    /// The worse of a run's figures so far and the next point's, each for itself.
    pub fn worst(self, next: Self) -> Self {
        use nec_solver::validate::{worst_pivot_ratio, worst_residual};
        Self {
            residual_rel: worst_residual(self.residual_rel, next.residual_rel),
            pivot_ratio: worst_pivot_ratio(self.pivot_ratio, next.pivot_ratio),
        }
    }

    /// The caveats every frontend renders for these figures.
    fn caveats(self, threshold: f64) -> Vec<String> {
        nec_solver::validate::solved_system_caveats(self.residual_rel, threshold, self.pivot_ratio)
    }
}

/// What a solve hands back to this frontend.
struct SolvedCurrents {
    /// Wire currents: what radiates, and what the current view shows.
    currents: Vec<Complex64>,
    /// The currents the sources deliver — the wire current plus any TL/NT branch
    /// in parallel at a driven port (FND-123). Feedpoint impedance and input
    /// power come from these, never from `currents`.
    source_currents: Vec<Complex64>,
    port_voltage: Option<Complex64>,
    quality: SolveQuality,
    /// The Hallén basis the solve answered in, confirmed (FND-504); `None` on the
    /// MPIE.
    hallen_basis: Option<nec_solver::ConfirmedBasis>,
    /// [`nec_solver::surface_wave::GroundSolved::label`]; `None` on the MPIE too.
    ground_solver: Option<&'static str>,
}

/// Price every driven segment, in deck order, through the shared seam the CLI, the
/// bindings and the worker price through (FND-297 d, FND-336): a current-driven
/// deck from its solved port voltage over the held current (its excitation vector
/// is all zeros, so there is no V to divide, FND-045), a delta gap from the applied
/// field over the source current. Each feed is named by the resolved segment's own
/// `(tag, index)` (FND-282), and a plane wave ahead of the source is not a
/// feedpoint (FND-031). A feed with no current refuses the solve by name, as the
/// CLI's does.
fn price_deck_feeds(
    deck: &nec_model::deck::NecDeck,
    segs: &[nec_solver::Segment],
    v_vec: &[Complex64],
    i_vec: &[Complex64],
    // `Some` when the deck is current-driven (FND-045).
    port_voltage: Option<Complex64>,
) -> Result<Vec<nec_solver::PricedFeed>, String> {
    let priced = nec_solver::price_feedpoints(deck, segs, v_vec, i_vec, port_voltage, |_| None)?;
    if priced.is_empty() {
        // Reached only when the deck has no driven feedpoint at all — a plane-wave
        // receive deck. The Currents tab solves one, so the refusal points there
        // rather than at another program (FND-108). Not the Pattern tab: that draws
        // the induced current's re-radiation, which is not a receive pattern.
        return Err(nec_solver::validate::unpriceable_feedpoint_error(
            deck,
            "the Currents tab solves a receive deck for its induced currents",
        ));
    }
    Ok(priced)
}

/// Run a sweep on the selected solver for a deck given as a string.
pub fn sweep_deck_str(
    deck_text: &str,
    start_mhz: f64,
    end_mhz: f64,
    step_mhz: f64,
    solver: SolverKind,
) -> Result<Vec<SweepPoint>, String> {
    let job = SweepJob::prepare(deck_text, start_mhz, end_mhz, step_mhz, solver)?;
    job.freqs_mhz().iter().map(|&f| job.solve_at(f)).collect()
}

/// Upper bound on the number of frequency points a single sweep may request,
/// so a mistyped step (e.g. `0.0001` over a 1000 MHz span) can't queue millions
/// of matrix solves and freeze the GUI.
///
/// The `FR` card's cap, which [`nec_solver::linear_range_mhz`] enforces: this
/// was a second constant with the same value (FND-297 c).
pub const MAX_SWEEP_POINTS: usize = nec_solver::MAX_FR_POINTS;

/// The GUI's sentence for a sweep range [`nec_solver::linear_range_mhz`] refused,
/// naming the fields as the caller's user knows them (`start_mhz` for the job's
/// API, `start` for the sweep tab's text boxes).
pub(crate) fn range_error_text(
    e: nec_solver::RangeError,
    start_name: &str,
    end_name: &str,
    step_name: &str,
) -> String {
    use nec_solver::RangeError;
    match e {
        // Finiteness is named first: every comparison against `NaN` is false, so
        // an ordering test alone once let one through (FND-056).
        RangeError::StartNotUsable(v) if !v.is_finite() => {
            format!("{start_name} must be a finite number, got {v}")
        }
        // The range never reaches the deck's `FR` card, so `frequency_error`
        // cannot say this for it (FND-056).
        RangeError::StartNotUsable(v) if v <= 0.0 => format!(
            "{start_name} must be a positive frequency, got {v} MHz: at or below \
             zero the current is driven to zero and the reported impedance \
             becomes the source voltage"
        ),
        RangeError::StartNotUsable(v) => {
            format!("{start_name} ({v} MHz) is too large to convert to hertz")
        }
        RangeError::StepNotPositive(v) if !v.is_finite() => {
            format!("{step_name} must be a finite number, got {v}")
        }
        RangeError::StepNotPositive(v) => format!("{step_name} must be > 0, got {v}"),
        RangeError::EndNotFinite(v) => format!("{end_name} must be a finite number, got {v}"),
        RangeError::EndBeforeStart { start, end } => {
            format!("{start_name} ({start}) must not be above {end_name} ({end})")
        }
        // Below it the points are not distinct and the count is not the one
        // typed (FND-316).
        RangeError::StepBelowResolution {
            step,
            resolution,
            max,
        } => format!(
            "{step_name} ({step}) is below the resolution of a frequency near {max} MHz \
             ({resolution:e} MHz): the points would not be distinct. Widen the step"
        ),
        // Guards a runaway sweep (a slipped decimal in the step) that would queue
        // millions of full matrix solves and freeze or OOM the GUI.
        RangeError::TooManyPoints { requested } => format!(
            "sweep would compute {requested:.0} points (max {MAX_SWEEP_POINTS}); \
             widen the step or narrow the range"
        ),
    }
}

/// A prepared frequency sweep: geometry, excitation, ground and junctions built
/// once, so each frequency can be solved independently via [`SweepJob::solve_at`].
///
/// This is the streaming-friendly core behind [`sweep_deck_str`] — the GUI drives
/// it point-by-point so the sweep chart fills in live (GUI-CHK-009).
pub struct SweepJob {
    deck: NecDeck,
    segs: Vec<Segment>,
    v_vec: Vec<Complex64>,
    ground: GroundModel,
    freqs_mhz: Vec<f64>,
    solver: SolverKind,
    /// The FND-302 caveat's threshold for [`SweepJob::run_caveats`].
    caveat_threshold: f64,
    /// The deck-caveat strip for THIS run: the deck's caveats at the frequencies
    /// the sweep solves (FND-344). See [`SweepJob::deck_warnings`].
    deck_warnings: Vec<String>,
}

impl SweepJob {
    /// Parse the deck and build the frequency-independent pieces once.
    pub fn prepare(
        deck_text: &str,
        start_mhz: f64,
        end_mhz: f64,
        step_mhz: f64,
        solver: SolverKind,
    ) -> Result<Self, String> {
        // The range first, through the one linear expander every frontend uses
        // (FND-297 c), so the GUI, `--sweep-config` and an `FR` card expand one
        // range to the same points — and so the validation below can check the
        // frequencies this sweep will run, not the deck's `FR` (FND-290). The
        // refusals keep their field names; the rule is the expander's. A range
        // with `start == end` is one point, as the CLI allows (D5).
        let freqs_mhz = nec_solver::linear_range_mhz(start_mhz, end_mhz, step_mhz)
            .map_err(|e| range_error_text(e, "start_mhz", "end_mhz", "step_mhz"))?;
        let parsed = parse(deck_text).map_err(|e| e.to_string())?;
        let deck = parsed.deck;
        let segs = nec_solver::geometry_for(&deck, solver, GUI_HALLEN_BASIS, &[])
            .map_err(|e| e.with_mpie_remedy(GUI_MPIE_REMEDY))?;
        let ground = ground_model_from_deck(&deck);
        // Reject geometry the solver cannot honestly take, before queueing a whole
        // sweep of solves on it — and before the excitation, in the CLI's order.
        //
        // At the sweep's frequencies: the deck's `FR` never runs here, so asking
        // it refused a deck for a negative `FR` the sweep replaces, and passed a
        // line that is λ/2 long at a swept frequency, which then failed mid-sweep
        // (FND-290).
        let hz: Vec<f64> = freqs_mhz.iter().map(|f| f * 1e6).collect();
        if let Some(e) = validate::pre_solve_error_at(
            &deck,
            &segs,
            &ground,
            validate::RunFrequencies::Given {
                hz: &hz,
                source: "the sweep",
            },
        ) {
            return Err(e);
        }
        let v_vec = build_excitation(&deck, &segs).map_err(|e| e.to_string())?;
        // ...and what the *chosen solver* cannot take. Without this an MPIE sweep
        // would queue every point and fail on the first one: a TL deck, and — while
        // this asked only the deck — an end-fed one (FND-276). The solve's own
        // refusals, at the sweep's lowest frequency.
        if solver == SolverKind::Mpie {
            if let Some(e) = nec_solver::mpie_refusal(&deck, &segs, &ground, start_mhz * 1e6) {
                return Err(e.to_string());
            }
        }
        // The strip is asked of the frequencies the run just passed its refusals
        // at: the deck's `FR` is not one of them. `unwrap_or_default` is for a
        // refusal this point cannot reach — the run was accepted above — and a
        // refused run has no numbers to qualify.
        let deck_warnings = validate_deck_at(
            &deck,
            &segs,
            &ground,
            validate::RunFrequencies::Given {
                hz: &hz,
                source: "the sweep",
            },
            0.0,
            &parsed.warnings,
            solver,
        )
        .unwrap_or_default();
        Ok(Self {
            deck,
            segs,
            v_vec,
            ground,
            freqs_mhz,
            solver,
            caveat_threshold: nec_solver::validate::residual_caveat_threshold()?,
            deck_warnings,
        })
    }

    /// The deck-caveat strip for this run, in the order the strip shows them.
    ///
    /// The strip and the refusal ask one question of one frequency list. The strip
    /// used to ask [`deck_warnings`], which reads the deck's `FR`, while
    /// [`SweepJob::prepare`] asks the sweep's range: a deck whose own `FR` is
    /// unusable (`FR … -14.2`) was swept, and its three numbers carried none of
    /// the deck's caveats (FND-344). The low-ground caveat, which this job used to
    /// add itself, is in this list now — one producer, one place on screen.
    pub fn deck_warnings(&self) -> &[String] {
        &self.deck_warnings
    }

    /// This job with the FND-302 caveat judged at `threshold` instead of the
    /// environment's or the default — the seam the sweep tests use to make the
    /// caveat fire through the real stream.
    #[cfg(test)]
    pub(crate) fn with_caveat_threshold(mut self, threshold: f64) -> Self {
        self.caveat_threshold = threshold;
        self
    }

    /// The frequencies (MHz) this job will solve, in ascending order.
    pub fn freqs_mhz(&self) -> &[f64] {
        &self.freqs_mhz
    }

    /// Solve the feedpoint impedance at one frequency (MHz).
    pub fn solve_at(&self, freq_mhz: f64) -> Result<SweepPoint, String> {
        self.solve_at_with_quality(freq_mhz).map(|(p, _)| p)
    }

    /// The run's caveats once its points are in: the negative-resistance
    /// aggregate and, at the run's `worst` point, those of its systems.
    pub fn run_caveats(&self, points: &[SweepPoint], worst: SolveQuality) -> Vec<String> {
        self.negative_resistance_caveat(points)
            .into_iter()
            .chain(worst.caveats(self.caveat_threshold))
            .collect()
    }

    /// [`Self::solve_at`] with how well the point's Hallén system was solved.
    pub fn solve_at_with_quality(
        &self,
        freq_mhz: f64,
    ) -> Result<(SweepPoint, SolveQuality), String> {
        let freq_hz = freq_mhz * 1_000_000.0;

        // Per point, so the discarded fill cost the whole sweep, not one solve.
        let mut z_mat = hallen_z_matrix(&self.segs, freq_hz, &self.ground, self.solver);

        let SolvedCurrents {
            source_currents,
            port_voltage,
            quality,
            ..
        } = solve_currents(
            &self.deck,
            &self.segs,
            &mut z_mat,
            freq_hz,
            &self.ground,
            self.solver,
        )?;

        let priced = price_deck_feeds(
            &self.deck,
            &self.segs,
            &self.v_vec,
            &source_currents,
            port_voltage,
        )?;
        Ok((
            SweepPoint {
                freq_mhz,
                z_re: priced[0].z.re,
                z_im: priced[0].z.im,
                feeds: feed_rows(&priced),
                net_power_w: nec_solver::net_input_power_w(&priced),
            },
            quality,
        ))
    }

    /// The one caveat a swept negative resistance deserves, or `None`.
    ///
    /// Deliberately **not** a `warnings` field on [`SweepPoint`]. The cause is a
    /// property of the geometry, which is fixed for the whole sweep — so a
    /// per-point string would repeat one diagnosis up to `MAX_SWEEP_POINTS` times,
    /// restating a `z_re` and a `freq_mhz` the point already carries. A junctioned
    /// deck sweeps negative nearly everywhere, so this is the normal case, not the
    /// pathological one. One aggregate line instead, counting the points.
    pub fn negative_resistance_caveat(&self, points: &[SweepPoint]) -> Option<String> {
        // Through the shared producer: `fnec_py` needs the same sentence, and a
        // second copy is how the GUI's fix stayed local (FND-032).
        //
        // FND-330/336: each point is judged on its feeds, as the CLI's and the
        // bindings' sweeps judge theirs. One source: its own `Re Z`. Several: the
        // net input power decides, and the witness is the lowest port's resistance
        // only when the ports together deliver negative power — a phased array's
        // absorbing port is negative on a correct result and earns nothing, while a
        // second source of any size no longer silences a wrong solve.
        let z_res: Vec<f64> = points
            .iter()
            .map(|p| {
                let z: Vec<f64> = p.feeds.iter().map(|f| f.z_re).collect();
                nec_solver::validate::passivity_witness_re(&z, p.net_power_w)
                    .unwrap_or(f64::INFINITY)
            })
            .collect();
        nec_solver::validate::swept_negative_resistance_caveat(
            &z_res,
            &self.deck,
            &self.segs,
            // The loads at the frequencies this sweep solved, not at the deck's
            // `FR` — which a sweep replaces and may not even have (FND-290).
            gui_ctx(self.solver).with_loads(nec_solver::validate::RunLoads::of_run(
                &self.deck,
                &self.segs,
                &[],
                &self
                    .freqs_mhz
                    .iter()
                    .map(|f| f * 1_000_000.0)
                    .collect::<Vec<_>>(),
            )),
        )
    }
}

/// Read a deck file and apply `$VAR` substitution, returning the deck text.
/// Used by the GUI to prepare a streaming sweep off the UI thread.
pub fn read_deck_text(path: &Path, vars_path: Option<&str>) -> Result<String, String> {
    let input = read_input(path)?;
    apply_vars(&input, vars_path)
}

// ---------------------------------------------------------------------------
// Pattern slice (PH3-CHK-011)
// ---------------------------------------------------------------------------

/// One point in a 2D radiation-pattern slice (fixed φ, varying θ).
#[derive(Debug, Clone, PartialEq)]
pub struct PatternPoint {
    /// Zenith angle θ in degrees.
    pub theta_deg: f64,
    /// Fixed azimuth φ in degrees (same for all points in the slice).
    pub phi_deg: f64,
    /// Total directivity in dBi.
    pub gain_total_dbi: f64,
    /// The frequency solved, MHz — every point of a slice carries the same one,
    /// which the Pattern tab's status line names (FND-428).
    pub freq_mhz: f64,
}

/// The input power a GUI pattern's gain correction is priced by (FND-053).
///
/// Re-parses the deck for its feedpoints rather than threading them through four
/// call sites: the parse is already done once per pattern request and costs
/// nothing beside the solve, and the alternative was a fifth parameter on a
/// function that already carries five.
fn gui_input_power(
    deck_text: &str,
    segs: &[nec_solver::Segment],
    source_currents: &[Complex64],
    v_vec: &[Complex64],
    port_voltage: Option<Complex64>,
) -> f64 {
    // A deck that does not parse has no input power: 0 W, so the correction is
    // unavailable (`None`) and the caller's `unwrap_or(0.0)` applies none —
    // anything that can make it unavailable on a lossy deck is a silent wrong
    // answer, which is exactly how FND-114 hid.
    let Ok(parsed) = parse(deck_text) else {
        return 0.0;
    };
    nec_solver::feedpoint_input_power(&parsed.deck, segs, v_vec, source_currents, port_voltage)
}

/// Compute an elevation-plane radiation-pattern slice from a raw deck string.
pub fn pattern_slice_deck_str(
    deck_text: &str,
    phi_deg: f64,
    solver: SolverKind,
) -> Result<Vec<PatternPoint>, String> {
    let SolvedDeck {
        segs,
        currents,
        source_currents,
        freq_hz,
        ground,
        v_vec,
        port_voltage,
        shape,
        stamps,
    } = solve_for_currents(deck_text, solver)?;

    // Build 37-point theta grid: 0, 5, 10, … 180 deg.
    let points: Vec<FarFieldPoint> = (0..=36)
        .map(|i| FarFieldPoint {
            theta_deg: i as f64 * 5.0,
            phi_deg,
        })
        .collect();

    // Same correction as the full-sphere grid: the elevation slice is the same
    // quantity, and correcting one view and not the other would put two different
    // numbers for one deck on two tabs (FND-053). One power integral (FND-412).
    let p_in = gui_input_power(deck_text, &segs, &source_currents, &v_vec, port_voltage);
    let pattern = PatternInput::of(&segs, &currents, freq_hz, &ground, shape, &stamps);
    let (results, delta_db) = nec_solver::radiation_pattern_and_gain_correction(
        &pattern, freq_hz, &points, &ground, p_in,
    );
    let delta_db = delta_db.unwrap_or(0.0);

    Ok(results
        .into_iter()
        .map(|r| PatternPoint {
            theta_deg: r.theta_deg,
            phi_deg: r.phi_deg,
            gain_total_dbi: r.gain_total_dbi + delta_db,
            freq_mhz: freq_hz / 1e6,
        })
        .collect())
}

// ---------------------------------------------------------------------------
// Current distribution (PH3-CHK-011)
// ---------------------------------------------------------------------------

/// Per-segment current magnitude for the current-distribution bar chart.
#[derive(Debug, Clone, PartialEq)]
pub struct CurrentPoint {
    /// Global segment index.
    pub seg_idx: usize,
    /// Segment midpoint distance from wire origin along the cumulative arc (m).
    pub position_m: f64,
    /// Current magnitude |I| in milliamperes.
    pub current_mag_ma: f64,
    /// The frequency solved, MHz, the same on every point; the Currents tab's
    /// status line names it (FND-428).
    pub freq_mhz: f64,
}

/// Compute the per-segment current distribution from a raw deck string.
pub fn current_distribution_deck_str(
    deck_text: &str,
    solver: SolverKind,
) -> Result<Vec<CurrentPoint>, String> {
    let SolvedDeck {
        segs,
        currents,
        source_currents: _source_currents,
        freq_hz,
        ground: _ground,
        v_vec: _v_vec,
        port_voltage: _port_voltage,
        ..
    } = solve_for_currents(deck_text, solver)?;

    let mut pos: f64 = 0.0;
    let mut prev_mid: Option<[f64; 3]> = None;
    // One point per deck segment: a refined end's flanks are not the deck's, and
    // its centre's current is the current at the deck segment's midpoint (FND-227).
    let points = segs
        .iter()
        .zip(currents.iter())
        .filter(|(seg, _)| seg.is_deck_segment())
        .enumerate()
        .map(|(idx, (seg, &i))| {
            if let Some(p) = prev_mid {
                let dx = seg.midpoint[0] - p[0];
                let dy = seg.midpoint[1] - p[1];
                let dz = seg.midpoint[2] - p[2];
                pos += (dx * dx + dy * dy + dz * dz).sqrt();
            }
            prev_mid = Some(seg.midpoint);
            CurrentPoint {
                seg_idx: idx,
                position_m: pos,
                current_mag_ma: i.norm() * 1_000.0,
                freq_mhz: freq_hz / 1e6,
            }
        })
        .collect();

    Ok(points)
}

// ---------------------------------------------------------------------------
// Internal: shared Hallen solve returning (segs, currents, freq_hz, ground)
// ---------------------------------------------------------------------------

/// Everything a pattern or currents view needs from one solve.
///
/// A named struct rather than a five-tuple: it grew a fifth member when the gain
/// correction needed the excitation vector (FND-053), at which point the tuple
/// stopped being readable and clippy said so.
struct SolvedDeck {
    segs: Vec<nec_solver::Segment>,
    currents: Vec<Complex64>,
    /// See [`SolvedCurrents::source_currents`]: the input power uses these.
    source_currents: Vec<Complex64>,
    freq_hz: f64,
    ground: nec_solver::GroundModel,
    /// Needed for the feedpoint input power the gain correction divides by.
    v_vec: Vec<Complex64>,
    /// The solved port voltage, for a current-source drive.
    ///
    /// `v_vec` alone is not enough: it is all zeros on an `EX 4` deck, so the
    /// input power came out exactly 0 and the ground-loss correction silently
    /// did not happen — this view reported directivity as gain while the Solve
    /// tab, which already threaded this value, was right (FND-114).
    port_voltage: Option<Complex64>,
    /// What the currents stand for and the deck's loads: what the pattern is read from the
    /// currents by, and its gain priced by ([`PatternInput`], FND-511).
    shape: CurrentShape,
    stamps: nec_solver::DeckStamps,
}

fn solve_for_currents(deck_text: &str, solver: SolverKind) -> Result<SolvedDeck, String> {
    let parsed = parse(deck_text).map_err(|e| e.to_string())?;
    let deck = &parsed.deck;

    let segs = nec_solver::geometry_for(deck, solver, GUI_HALLEN_BASIS, &[])
        .map_err(|e| e.with_mpie_remedy(GUI_MPIE_REMEDY))?;
    let ground = ground_model_from_deck(deck);
    // The currents/pattern views share this path; they must refuse the same decks
    // the impedance view does rather than draw a plausible-looking wrong pattern.
    if let Some(e) = validate::pre_solve_error(deck, &segs, &ground) {
        return Err(e);
    }
    let v_vec = build_excitation(deck, &segs).map_err(|e| e.to_string())?;
    // No current-source refusal here any more: this path prices one now, through
    // the same `solve_currents` step the Solve tab uses (FND-045). The guard that
    // stood here existed because these views would otherwise have rendered zero
    // currents and a meaningless pattern — that hazard is gone with the capability.

    // The governing FR card, via the shared expansion (FND-057).
    let freq_hz = nec_solver::frequencies_hz(deck)
        .first()
        .copied()
        .ok_or_else(|| {
            // One sentence for all four frontends (FND-070). No `--sweep-config`
            // remedy here: this path takes its frequency from the deck only.
            nec_solver::validate::no_frequency_error(
                &nec_solver::frequencies_hz(deck),
                "Add an `FR` card to the deck.",
            )
            .unwrap_or_else(|| "deck has no FR card".to_string())
        })?;

    let mut z_mat = hallen_z_matrix(&segs, freq_hz, &ground, solver);

    // Currents and pattern get the current-source branch too. Solving an `EX 4`
    // deck on the Solve tab while these three refused it would be the FND-038
    // shape all over again.
    let SolvedCurrents {
        currents,
        source_currents,
        port_voltage,
        hallen_basis,
        ..
    } = solve_currents(deck, &segs, &mut z_mat, freq_hz, &ground, solver)?;
    let stamps = nec_solver::build_deck_stamps(deck, &segs, freq_hz);

    Ok(SolvedDeck {
        segs,
        currents,
        source_currents,
        freq_hz,
        ground,
        v_vec,
        port_voltage,
        // The window's only other solver is the MPIE.
        shape: hallen_basis.map_or(CurrentShape::Sine, |b| CurrentShape::of_basis(b.basis())),
        stamps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Over a real ground the Solve tab names how the ground was solved, after the basis; the
    /// MPIE and a deck without a real ground have no such line.
    #[test]
    fn the_impedance_lines_name_the_ground_solved() {
        let deck = |gn: &str| {
            format!("CE\nGW 1 21 -5.282 0 2 5.282 0 2 0.001\nGE 0\n{gn}EX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n")
        };
        let ground = |gn: &str, solver| {
            let r = solve_deck_str(&deck(gn), solver).expect("solves");
            impedance_lines(&r)
                .into_iter()
                .find(|l| l.starts_with("Ground"))
        };
        let real = "GN 2 0 0 0 13 0.005\n";
        assert_eq!(
            ground(real, SolverKind::Hallen).as_deref(),
            Some("Ground     : sommerfeld-applied")
        );
        assert_eq!(ground(real, SolverKind::Mpie), None);
        assert_eq!(ground("GN 1\n", SolverKind::Hallen), None);
        assert_eq!(ground("", SolverKind::Hallen), None);
    }

    /// FND-504: the Solve tab prints the Hallén basis the solve answered in,
    /// last; an MPIE solve has none and prints no `Basis` line.
    #[test]
    fn the_impedance_lines_name_the_hallen_basis() {
        let deck = "CE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 11 0 1 0\n\
                    FR 0 1 0 0 14.2 0\nEN\n";
        let hallen = solve_deck_str(deck, SolverKind::Hallen).expect("Hallén solves");
        assert_eq!(hallen.hallen_basis, Some("linear"));
        let lines = impedance_lines(&hallen);
        assert_eq!(
            lines.last().map(String::as_str),
            Some("Basis      : linear")
        );
        let mpie = solve_deck_str(deck, SolverKind::Mpie).expect("the MPIE solves");
        assert_eq!(mpie.hallen_basis, None);
        assert!(
            !impedance_lines(&mpie)
                .iter()
                .any(|l| l.starts_with("Basis")),
            "{:?}",
            impedance_lines(&mpie)
        );
    }

    use crate::unsplit_runs::{STUB_JOG, STUB_TEE};

    // Wires cut far too coarsely, wrong on purpose (its header says so): the linear basis
    // answers a negative feedpoint resistance, −13.7 − j2781 Ω at 14.2 MHz and below
    // zero across 13.8–14.6 (on a fine mesh it and nec2c read +57 and +55), which is
    // physically impossible for a passive antenna. Before FND-014 the GUI reported such a
    // number with no caveat at all. It was a coarse L that the pulse basis reads negative
    // until the linear one became the default (FND-504).
    const NEGATIVE_R: &str =
        include_str!("../../nec-cli/tests/fixtures/fnd504/coarse-wire-negative-r-linear.nec");
    const CLEAN_DIPOLE: &str = "CM plain dipole\nCE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";

    /// FND-302 positive control through the GUI's single solve: the caveat is
    /// pushed into the result's warnings when the residual crosses the
    /// threshold, and absent at the default. Deleting the `warnings.push` turns
    /// this red.
    #[test]
    fn the_single_solve_carries_the_residual_caveat_when_the_threshold_is_crossed() {
        let fired = solve_deck_str_at(CLEAN_DIPOLE, SolverKind::Hallen, 1e-30).expect("solves");
        assert_eq!(
            fired
                .warnings
                .iter()
                .filter(|w| w.contains("FND-302"))
                .count(),
            1,
            "{:?}",
            fired.warnings
        );
        let quiet = solve_deck_str(CLEAN_DIPOLE, SolverKind::Hallen).expect("solves");
        assert!(
            quiet.warnings.iter().all(|w| !w.contains("FND-302")),
            "{:?}",
            quiet.warnings
        );
    }

    /// The ratio of the pivots (FND-518) reaches the GUI from its solve, and a run's worst one
    /// is announced once. No deck is known whose own ratio is, so the run is given one.
    #[test]
    fn the_worst_pivot_ratio_of_a_run_is_announced() {
        let job = SweepJob::prepare(CLEAN_DIPOLE, 14.0, 14.2, 0.1, SolverKind::Hallen);
        let job = job.expect("prepares");
        let (_, sound) = job.solve_at_with_quality(14.0).expect("solves");
        assert!(
            matches!(sound.pivot_ratio, Some(PivotRatio::Hallen(r)) if r > 1e-3),
            "{sound:?}"
        );
        assert!(job.run_caveats(&[], sound).is_empty());
        let bad = SolveQuality {
            pivot_ratio: Some(PivotRatio::Hallen(1e-9)),
            ..sound
        };
        for run in [sound.worst(bad), bad.worst(sound)] {
            let said = job.run_caveats(&[], run);
            assert_eq!(said.len(), 1, "{said:?}");
            assert!(said[0].contains("nearly singular"), "{said:?}");
        }
    }

    /// FND-271: a Hallén-only refusal tells the GUI user the GUI's way to the
    /// MPIE, once, and not the CLI's flag.
    #[test]
    fn a_hallen_only_refusal_names_the_solver_picker() {
        let deck = &format!(
            "CE\nGW 1 10 0 0 1 0 0 2 .001\n{}GE 0\nEX 0 1 2 0 1 0\nFR 0 1 0 0 30 0\nEN\n",
            crate::unsplit_runs::STUB_LOOP
        );
        let err = solve_deck_str(deck, SolverKind::Hallen).expect_err("refused");
        assert_eq!(err.matches(GUI_MPIE_REMEDY).count(), 1, "{err}");
        assert!(!err.contains("--solver"), "{err}");
        assert!(solve_deck_str(deck, SolverKind::Mpie).is_ok());
    }

    /// FND-330: nec2c 1.3.1's phased pair (29.9 MHz, drives 1∠0 and 1∠−135°) has
    /// feed 2 at −6.3977 + j53.763 Ω and net input +5.0318e-3 W. The absorbing
    /// port's `EX` goes FIRST so it is the feed the GUI shows (FND-336): the
    /// caveat is decided on the net power, and a correct array earns none.
    const PHASED_PAIR_ABSORBING_FIRST: &str = "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGW 2 21 1.25 0 -2.5 1.25 0 2.5 0.001\nGE 0\nEX 0 2 11 0 -0.7071 -0.7071\nEX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n";

    #[test]
    fn a_phased_arrays_absorbing_first_feed_carries_no_caveat() {
        let r = solve_deck_str(PHASED_PAIR_ABSORBING_FIRST, SolverKind::Hallen).expect("solve");
        assert!(
            (r.z_re - -6.3977).abs() < 2.0 && (r.z_im - 53.763).abs() < 8.0,
            "the first feed is nec2c's absorbing port: {} + j{}",
            r.z_re,
            r.z_im
        );
        assert!(
            r.warnings.iter().all(|w| !w.contains("negative")),
            "a passive array earned a negative-resistance caveat: {:?}",
            r.warnings
        );
        // And its sweep: every point carries both feeds, the net power is
        // positive, and the witness is the net power's, not the first feed's sign
        // (FND-336).
        let job = SweepJob::prepare(
            PHASED_PAIR_ABSORBING_FIRST,
            29.5,
            30.3,
            0.2,
            SolverKind::Hallen,
        )
        .expect("job");
        let pts: Vec<_> = job
            .freqs_mhz()
            .iter()
            .map(|f| job.solve_at(*f).unwrap())
            .collect();
        assert!(
            pts.iter().any(|p| p.z_re < 0.0),
            "fixture: a negative first feed"
        );
        assert_eq!(job.negative_resistance_caveat(&pts), None);
    }

    // --- FND-336: every feed, named; the sweep decides on net power ------------

    /// Two 10 m dipoles 2.5 m apart at 14.2 MHz, driven in quadrature, 21 segments.
    /// nec2c 1.3.1: feed 1 (tag 1 segment 11) 30.707 − j24.471 Ω, +9.9586e-3 W;
    /// feed 2 (tag 2 segment 11) −24.104 − j56.066 Ω, −3.2360e-3 W; INPUT POWER =
    /// RADIATED = 6.7226e-3 W. fnec's CLI (Hallén): 31.530048 − j26.134489 and
    /// −25.628318 − j59.769311, inside the inherited band (R 2 Ω, X 8 Ω).
    const PP: &str = "CE\nGW 1 21 0 0 -5 0 0 5 0.001\nGW 2 21 2.5 0 -5 2.5 0 5 0.001\nGE 0\nEX 0 1 11 0 1 0\nEX 0 2 11 0 0 1\nFR 0 1 0 0 14.2 0\nXQ\nEN\n";
    /// [`PP`] with the two `EX` cards the other way round.
    const PP_SWAPPED: &str = "CE\nGW 1 21 0 0 -5 0 0 5 0.001\nGW 2 21 2.5 0 -5 2.5 0 5 0.001\nGE 0\nEX 0 2 11 0 0 1\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nXQ\nEN\n";
    /// The coarse wire that solves to a wrong negative R ([`NEGATIVE_R`]) plus a 1 µV
    /// dipole 500 m away: feed 1 −13.65 − j2781.24 Ω, a negative net power.
    const LOOPHOLE: &str = include_str!("../../nec-cli/tests/fixtures/fnd330/loophole-linear.nec");

    fn near(z: (f64, f64), want: (f64, f64), tol: (f64, f64)) -> bool {
        (z.0 - want.0).abs() <= tol.0 && (z.1 - want.1).abs() <= tol.1
    }

    #[test]
    fn a_two_source_solve_returns_both_feeds_in_deck_order() {
        let r = solve_deck_str(PP, SolverKind::Hallen).expect("solve");
        assert_eq!(r.feeds.len(), 2, "{:?}", r.feeds);
        let tags: Vec<_> = r.feeds.iter().map(|f| (f.tag, f.seg)).collect();
        assert_eq!(tags, [(1, 11), (2, 11)]);
        // nec2c on nine times the pieces, in the inherited band (its values on the deck's
        // own mesh, 30.707 - j24.471 and -24.104 - j56.066, until the linear basis became
        // the default, FND-504).
        assert!(near(
            (r.feeds[0].z_re, r.feeds[0].z_im),
            (30.173, -23.710),
            (2.0, 8.0)
        ));
        assert!(near(
            (r.feeds[1].z_re, r.feeds[1].z_im),
            (-23.144, -54.157),
            (2.0, 8.0)
        ));
        // And the CLI's own digits for the same deck, which the GUI must reproduce.
        assert!(near(
            (r.feeds[0].z_re, r.feeds[0].z_im),
            (30.042733, -23.544666),
            (5e-3, 5e-3)
        ));
        assert!(near(
            (r.feeds[1].z_re, r.feeds[1].z_im),
            (-22.940862, -53.752317),
            (5e-3, 5e-3)
        ));
        // The shown feed is the first, named, and the net power closes against
        // nec2c's 6.909e-3 W (from the same two impedances) to within the same inherited error.
        assert_eq!((r.feed_tag, r.feed_seg), (1, 11));
        assert_eq!((r.z_re, r.z_im), (r.feeds[0].z_re, r.feeds[0].z_im));
        assert!(
            (r.net_power_w - 6.909e-3).abs() < 0.1 * 6.909e-3,
            "{}",
            r.net_power_w
        );
        // A correct array: the absorbing port is not a defect.
        assert!(
            r.warnings.iter().all(|w| !w.contains("negative")),
            "{:?}",
            r.warnings
        );
    }

    #[test]
    fn the_swapped_deck_returns_the_same_two_feeds_swapped() {
        let r = solve_deck_str(PP_SWAPPED, SolverKind::Hallen).expect("solve");
        let tags: Vec<_> = r.feeds.iter().map(|f| (f.tag, f.seg)).collect();
        assert_eq!(tags, [(2, 11), (1, 11)]);
        // The shown feed is the negative-resistance one, and the result says
        // which port it is.
        assert_eq!((r.feed_tag, r.feed_seg), (2, 11));
        assert!(r.z_re < 0.0);
        assert!(near(
            (r.feeds[0].z_re, r.feeds[0].z_im),
            (-22.940862, -53.752317),
            (5e-3, 5e-3)
        ));
        assert!(
            r.warnings.iter().all(|w| !w.contains("negative")),
            "{:?}",
            r.warnings
        );
        let lines = impedance_lines(&r);
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Feed 1 (tag 2 segment 11)")),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Feed 2 (tag 1 segment 11)")),
            "{lines:?}"
        );
    }

    #[test]
    fn a_single_source_result_reads_as_it_always_did() {
        let r = solve_deck_str(CLEAN_DIPOLE, SolverKind::Hallen).expect("solve");
        assert_eq!(r.feeds.len(), 1);
        let lines = impedance_lines(&r);
        // The four value lines, then the Hallén basis (FND-504).
        assert_eq!(lines.len(), 5, "{lines:?}");
        assert!(lines[1].starts_with("Z_re       : "), "{lines:?}");
        assert_eq!(lines[4], "Basis      : linear", "{lines:?}");
        assert!(lines.iter().all(|l| !l.contains("feedpoints")), "{lines:?}");
        // Two cards on one segment are one feed (FND-305), not two.
        let two_cards = CLEAN_DIPOLE.replace(
            "EX 0 1 11 0 1.0 0.0\n",
            "EX 0 1 11 0 1.0 0.0\nEX 0 1 11 0 0.5 0.0\n",
        );
        let r = solve_deck_str(&two_cards, SolverKind::Hallen).expect("solve");
        assert_eq!(r.feeds.len(), 1, "{:?}", r.feeds);
    }

    /// Every sweep point carries every feed and the shown one is named.
    #[test]
    fn each_sweep_point_carries_every_feed_and_names_the_shown_one() {
        let job = SweepJob::prepare(PP, 14.0, 14.4, 0.2, SolverKind::Hallen).expect("prepare");
        let pts: Vec<SweepPoint> = job
            .freqs_mhz()
            .iter()
            .map(|&f| job.solve_at(f).expect("solve"))
            .collect();
        for p in &pts {
            assert_eq!(p.feeds.len(), 2);
            assert_eq!((p.z_re, p.z_im), (p.feeds[0].z_re, p.feeds[0].z_im));
            assert!(p.net_power_w > 0.0, "{}", p.net_power_w);
        }
        // At 14.2 MHz the point is the single solve's, to the digit.
        let single = solve_deck_str(PP, SolverKind::Hallen).expect("solve");
        assert_eq!(pts[1].feeds, single.feeds);
        let note = shown_feed_note(&pts).expect("a note");
        assert!(
            note.contains("tag 1 segment 11") && note.contains("1 of 2 feedpoints"),
            "{note}"
        );
        // The mirror: one source says nothing.
        let one =
            SweepJob::prepare(CLEAN_DIPOLE, 14.0, 14.2, 0.2, SolverKind::Hallen).expect("prepare");
        let pts1: Vec<_> = one
            .freqs_mhz()
            .iter()
            .map(|&f| one.solve_at(f).expect("solve"))
            .collect();
        assert_eq!(shown_feed_note(&pts1), None);
    }

    /// FND-504: this window solves in the linear basis, so the pulse basis's warning on a
    /// straight run it solves in three pieces is in neither the Solve result nor the strip
    /// above the tabs; the answer is the linear basis's (the MPIE
    /// reads 52.05 - j44.86, the pulse basis 53.08 - j46.57). A `gui_ctx` that says pulse brings it back.
    #[test]
    fn a_split_run_carries_no_warning_of_the_pulse_basis() {
        let vee = "CE\nGW 2 21 -4.34 0 7.5 -0.01 0 10 .001\nGW 1 1 -0.01 0 10 0.01 0 10 .001\n\
                   GW 3 21 0.01 0 10 4.34 0 7.5 .001\nGE 0\nEX 0 1 1 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
        let r = solve_deck_str(vee, SolverKind::Hallen).expect("solves");
        assert!(
            near((r.z_re, r.z_im), (52.151, -43.784), (0.01, 0.01)),
            "{r:?}"
        );
        for list in [r.warnings, deck_warnings(vee, SolverKind::Hallen)] {
            assert!(
                list.iter()
                    .all(|w| !w.contains("three pieces") && !w.contains("pulse basis")),
                "{list:?}"
            );
        }
        let mpie = solve_deck_str(vee, SolverKind::Mpie)
            .expect("solves")
            .warnings;
        assert!(mpie.iter().all(|w| !w.contains("three pieces")), "{mpie:?}");
        // The Currents view plots the deck's 43 segments, not the run's thirds.
        let points = current_distribution_deck_str(vee, SolverKind::Hallen).expect("solves");
        assert_eq!(points.len(), 43);
    }

    /// FND-330's loophole, closed: a second source of any size no longer silences
    /// the tripwire. The wire solves to a wrong negative R and the pair delivers negative net power; the sweep earns the aggregate, as
    /// the single solve and the CLI's `--sweep-config` do.
    #[test]
    fn a_several_source_sweep_that_delivers_negative_power_earns_the_aggregate() {
        let r = solve_deck_str(LOOPHOLE, SolverKind::Hallen).expect("solve");
        assert!(r.net_power_w < 0.0, "{}", r.net_power_w);
        assert!(
            r.warnings.iter().any(|w| w.contains("negative power")),
            "the single solve names it: {:?}",
            r.warnings
        );
        // Every port is handed to the warning, so it names the negative one even
        // though two are listed (the CLI's wording for the same deck).
        assert!(
            r.warnings.iter().any(|w| w.contains("tag 1 segment 1")),
            "{:?}",
            r.warnings
        );
        let job =
            SweepJob::prepare(LOOPHOLE, 14.0, 14.4, 0.2, SolverKind::Hallen).expect("prepare");
        let pts: Vec<SweepPoint> = job
            .freqs_mhz()
            .iter()
            .map(|&f| job.solve_at(f).expect("solve"))
            .collect();
        assert_eq!(pts.len(), 3);
        assert!(pts.iter().all(|p| p.net_power_w < 0.0), "fixture");
        let caveat = job
            .negative_resistance_caveat(&pts)
            .expect("the aggregate must fire");
        assert!(caveat.contains("3 of 3"), "{caveat}");
        assert!(!job.run_caveats(&pts, SolveQuality::default()).is_empty());
    }

    /// Pricing every feed refuses a deck whose second source carries no current,
    /// as the CLI does; the GUI used to show feed 1 and say nothing (FND-336).
    #[test]
    fn a_second_source_with_no_current_is_refused_by_name_as_the_cli_does() {
        // A deck cannot make one feed's current vanish (the other feed couples
        // into it), so the refusal is pinned where the GUI prices: zero currents.
        let deck = parse(PP).expect("parse").deck;
        let segs = nec_solver::geometry_for(&deck, SolverKind::Hallen, GUI_HALLEN_BASIS, &[])
            .expect("geometry");
        let zero = vec![Complex64::new(0.0, 0.0); segs.len()];
        let e = price_deck_feeds(&deck, &segs, &zero, &zero, None).expect_err("refused");
        assert!(
            e.contains("no current flows at the feedpoint (tag 1, segment 11)"),
            "{e}"
        );
        // Second source dead, first alive: refused by the second's name.
        let i1 = nec_solver::find_deck_segment(&segs, 1, 11).expect("feed 1");
        let mut i = zero.clone();
        i[i1] = Complex64::new(0.01, 0.0);
        let mut v = zero.clone();
        v[i1] = Complex64::new(1.0, 0.0) / segs[i1].length;
        let e = price_deck_feeds(&deck, &segs, &v, &i, None).expect_err("refused");
        assert!(e.contains("tag 2, segment 11"), "{e}");
    }

    #[test]
    fn a_negative_resistance_solve_carries_a_caveat() {
        let r = solve_deck_str(NEGATIVE_R, SolverKind::Hallen).expect("solve");
        assert!(
            r.z_re < 0.0,
            "fixture must produce Re Z < 0, got {}",
            r.z_re
        );
        assert!(
            r.warnings.iter().any(|w| w.contains("negative resistance")),
            "physically impossible result reported without a caveat: {:?}",
            r.warnings
        );
    }

    /// FND-031, still pinned through the GUI's own entry point — but the deck is
    /// now **refused** rather than solved (FND-050), so the assertion moved from
    /// the solved feedpoint to the refusal's text.
    ///
    /// It is the same fact either way: the message must name tag 1 segment 26,
    /// the *voltage source*, and not the plane wave's NTHETA/NPHI, which the old
    /// unfiltered loop read as a feedpoint. An earlier version of this test called
    /// `first_delta_gap_feedpoint` directly, which tested the seam and not the
    /// adoption — reverting the GUI to its old loop passed it, because no call
    /// edge to the GUI existed at all. That trap is why this still goes through
    /// `solve_deck_str`.
    /// FND-108: the Solve tab refuses a receive deck — it has no input impedance —
    /// and points at the tabs in this same window that do solve it.
    #[test]
    fn a_receive_deck_is_sent_to_the_currents_tab_which_solves_it() {
        let deck_src = include_str!("../../../corpus/dipole-ex1-freesp-51seg.nec");
        let e = solve_deck_str(deck_src, SolverKind::Hallen).expect_err("no feedpoint");
        assert!(e.contains("receiving antenna has no feedpoint"), "{e}");
        assert!(e.contains("Currents tab"), "{e}");
        // The route it names must be real.
        let pts = current_distribution_deck_str(deck_src, SolverKind::Hallen)
            .expect("the Currents tab solves a receive deck");
        assert_eq!(pts.len(), 51);
    }

    #[test]
    fn a_plane_wave_is_not_read_as_the_feedpoint() {
        let deck_src = include_str!("../../../corpus/dipole-planewave-then-source-51seg.nec");
        let e = solve_deck_str(deck_src, SolverKind::Hallen)
            .expect_err("a plane wave beside a driven source is refused");
        assert!(
            e.contains("tag 1 segment 26"),
            "must name the voltage source, not the plane wave's NTHETA/NPHI: {e}"
        );
        assert!(e.contains("plane wave"), "{e}");
    }

    // The corpus reference for `dipole-ex4-freesp-51seg`, pinned under PH8-CHK-001:
    // the current-source feedpoint Z = V_port/i0 equals the voltage-source dipole
    // impedance, which is the internal consistency that path is validated against.
    /// The corpus-pinned feedpoint impedance of `case`, from the file the CLI's
    /// corpus gate reads: a re-pin moves this check with it (its copies here had
    /// drifted from the corpus before FND-227 moved both).
    fn corpus_z(case: &str) -> (f64, f64) {
        let refs: serde_json::Value =
            serde_json::from_str(include_str!("../../../corpus/reference-results.json"))
                .expect("reference-results.json parses");
        let z = &refs["cases"][case]["feedpoint_impedance"];
        (
            z["real_ohm"].as_f64().expect("real_ohm"),
            z["imag_ohm"].as_f64().expect("imag_ohm"),
        )
    }

    const EX4_DECK: &str = "CM current-source feed\nCE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 4 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";

    #[test]
    fn a_current_source_deck_solves_and_agrees_with_the_cli() {
        // FND-045. This used to error with "use the fnec CLI for this deck" — the
        // machinery was in `nec_solver` all along, just unwired. The assertion is
        // the corpus value the CLI produces, so the two frontends cannot drift.
        let r = solve_deck_str(EX4_DECK, SolverKind::Hallen)
            .expect("the GUI can price a current source now");
        let (re, im) = corpus_z("dipole-ex4-freesp-51seg");
        assert!(
            (r.z_re - re).abs() < 0.05 && (r.z_im - im).abs() < 0.05,
            "GUI disagrees with the CLI's corpus value {re} + j{im}: {} + j{}",
            r.z_re,
            r.z_im
        );
        // And it names the current source, not some other EX.
        assert_eq!((r.feed_tag, r.feed_seg), (1, 26));
    }

    #[test]
    fn a_current_source_sweep_agrees_with_the_single_solve() {
        // The sweep is a separate solve path; solving on one tab and refusing on
        // another is the FND-038 shape.
        let job =
            SweepJob::prepare(EX4_DECK, 14.2, 14.4, 0.1, SolverKind::Hallen).expect("prepare");
        let pt = job.solve_at(14.2).expect("sweep must price it too");
        let single = solve_deck_str(EX4_DECK, SolverKind::Hallen).expect("single solve");
        assert!(
            (pt.z_re - single.z_re).abs() < 1e-6,
            "sweep {} vs single {}",
            pt.z_re,
            single.z_re
        );
    }

    #[test]
    fn the_currents_and_pattern_views_solve_a_current_source_deck_too() {
        // They used to refuse it by name. Leaving them refusing while the Solve
        // tab priced it would be the same one-tab-over defect this arc keeps
        // finding — so all three paths go through `solve_currents`.
        let currents = load_currents_str(EX4_DECK, SolverKind::Hallen).expect("currents view");
        assert!(
            currents.currents_ma.iter().any(|c| *c > 1e-9),
            "a driven deck must carry current"
        );
        pattern_grid_str(EX4_DECK, SolverKind::Hallen).expect("pattern view");
    }

    #[test]
    fn a_clean_solve_carries_no_negative_resistance_caveat() {
        let r = solve_deck_str(CLEAN_DIPOLE, SolverKind::Hallen).expect("solve");
        assert!(r.z_re > 0.0);
        assert!(
            !r.warnings.iter().any(|w| w.contains("negative resistance")),
            "clean dipole must not be warned about: {:?}",
            r.warnings
        );
    }

    #[test]
    fn the_sweep_caveat_is_one_line_for_the_whole_sweep() {
        let job =
            SweepJob::prepare(NEGATIVE_R, 13.8, 14.6, 0.2, SolverKind::Hallen).expect("prepare");
        let pts: Vec<SweepPoint> = job
            .freqs_mhz()
            .iter()
            .map(|&f| job.solve_at(f).expect("solve"))
            .collect();
        assert!(pts.len() >= 4);
        assert!(pts.iter().all(|p| p.z_re < 0.0), "fixture assumption");
        let caveat = job.negative_resistance_caveat(&pts).expect("caveat");
        // One string, naming how many points, not one string per point.
        assert!(
            caveat.contains(&format!("{} of {}", pts.len(), pts.len())),
            "{caveat}"
        );
        assert!(caveat.contains("PH9-CHK-002"), "{caveat}");
    }

    // Antenna 0.634 m up over sea water, with the deck's `FR` at 100 MHz — where
    // 0.634 m is 0.21 lambda, above the 0.15 lambda below which such a ground is
    // caveated (FND-555). Sweeping down to 14.2 MHz takes it to 0.030 lambda.
    const LOW_ONLY_WHEN_SWEPT: &str = "CM low over ground only at the bottom of the sweep\nCE\nGW 1 21 -5.282 0 0.634 5.282 0 0.634 0.001\nGE 1\nGN 2 0 0 0 80 4\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 100.0 0\nEN\n";

    #[test]
    fn a_sweep_earns_the_caveats_its_range_deserves_not_the_fr_cards() {
        // FND-042. `deck_warnings` reads the deck's `FR` card — right for a single
        // solve, wrong for a sweep, whose range the user types into the UI. This
        // deck is above the threshold at its `FR` frequency and far below it at the
        // bottom of the swept range, so the two answers genuinely differ.
        let at_fr = deck_warnings(LOW_ONLY_WHEN_SWEPT, SolverKind::Hallen);
        assert!(
            !at_fr.iter().any(|w| w.contains("the ground conducts well")),
            "fixture must be clean at its FR frequency or this proves nothing: {at_fr:?}"
        );

        let job = SweepJob::prepare(LOW_ONLY_WHEN_SWEPT, 14.2, 60.0, 5.0, SolverKind::Hallen)
            .expect("prepare");
        let caveats = job.deck_warnings();
        assert!(
            caveats
                .iter()
                .any(|w| w.contains("the ground conducts well (σ/ωε0 = 5063)")),
            "the worst of the swept range, at 14.2 MHz: {caveats:?}"
        );
        assert!(
            !caveats.iter().any(|w| w.contains("--")),
            "no CLI flag in the GUI: {caveats:?}"
        );
    }

    #[test]
    fn the_sweep_panel_does_not_repeat_what_the_deck_strip_already_shows() {
        // The geometry caveats that do not vary with frequency — here the bent
        // conductor's — the strip above the tab already shows. Emitting them again
        // in the sweep panel printed the same sentence twice on one screen.
        // A dipole too low over GN 2 for its segments and, beside it, wires with a run one segment long and too
        // short to be split (FND-504), so a frequency-independent caveat (the bent
        // conductor's: Hallén models none of their bends) sits beside the ground's.
        // A bend with no such run is modelled and earns no caveat (FND-162), so it would
        // leave the strip without one and prove nothing.
        let low_bent = &format!(
            "CE\nGW 1 13 -5.2 0 0.1 5.2 0 0.1 0.001\n{STUB_JOG}GE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 7 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n"
        );
        let range = [13.8e6, 14.0e6, 14.2e6, 14.4e6, 14.6e6];
        let strip = deck_warnings_at(
            low_bent,
            SolverKind::Hallen,
            validate::RunFrequencies::Given {
                hz: &range,
                source: "the sweep",
            },
        );
        // The run's strip is the job's, byte for byte: the strip and the panel are
        // one list now (FND-344), so no line can be said twice, in either place.
        let job =
            SweepJob::prepare(low_bent, 13.8, 14.6, 0.2, SolverKind::Hallen).expect("prepare");
        assert_eq!(job.deck_warnings(), strip.as_slice());
        assert!(
            strip.iter().any(|w| w.contains("bent conductor")),
            "strip must carry the frequency-independent caveats: {strip:?}"
        );
        assert!(
            strip.iter().any(|w| w.contains("without its surface wave")),
            "and the ground's: {strip:?}"
        );
        let mut seen = std::collections::HashSet::new();
        for w in &strip {
            assert!(seen.insert(w), "a caveat said twice on one screen: {w}");
        }
    }

    // --- FND-344: the strip and the refusal ask one list of frequencies --------

    /// An end-fed 5 m wire (FND-294's free-end feed) whose own `FR` is unusable.
    /// The sweep replaces the card, so `SweepJob::prepare` accepts it; the strip
    /// above the tab asked the card and was empty (FND-344).
    fn end_fed(fr: &str) -> String {
        format!("CM end-fed\nCE\nGW 1 11 0 0 0 0 0 5 .001\nGE 0\nEX 0 1 1 0 1 0\n{fr}EN\n")
    }

    fn given(hz: &[f64]) -> validate::RunFrequencies<'_> {
        validate::RunFrequencies::Given {
            hz,
            source: "the sweep",
        }
    }

    const END_FED_RANGE_HZ: [f64; 3] = [10e6, 11e6, 12e6];

    /// FND-344, the finding: a deck whose own `FR` is `-14.2` is swept over
    /// 10-12 MHz and solves three points; the CLI prints the free-end feed caveat
    /// at each, and the strip was empty. nec2c is no oracle for this deck (it does
    /// not terminate on a negative `FR`); the reference is the same deck with a
    /// usable `FR`, whose strip carries the line.
    #[test]
    fn a_sweep_of_a_deck_whose_own_fr_is_unusable_shows_the_deck_caveats() {
        let bad = end_fed("FR 0 1 0 0 -14.2 0\n");
        let good = end_fed("FR 0 1 0 0 14.2 0\n");
        let at_deck = deck_warnings(&bad, SolverKind::Hallen);
        assert!(
            at_deck.is_empty(),
            "the Deck form is refused whole, as every action on the deck is: {at_deck:?}"
        );
        let swept = deck_warnings_at(&bad, SolverKind::Hallen, given(&END_FED_RANGE_HZ));
        assert!(
            swept.iter().any(|w| w.contains("at a free wire end")),
            "{swept:?}"
        );
        // The strip for the run is the strip of the same deck with a usable FR.
        assert_eq!(swept, deck_warnings(&good, SolverKind::Hallen));
        // And it is the job's own: the sweep that solves three points says it.
        let job = SweepJob::prepare(&bad, 10.0, 12.0, 1.0, SolverKind::Hallen).expect("prepares");
        assert_eq!(job.freqs_mhz().len(), 3);
        assert_eq!(job.deck_warnings(), swept.as_slice());
        job.solve_at(10.0).expect("solves");
    }

    /// The strip for a run is empty when the run is refused (Hallén), both ways
    /// round: a bad `FR` the range replaces (not refused, caveats shown), a good
    /// `FR` and a range that reaches a frequency the deck cannot be solved at
    /// (refused, none), and wires that cross (refused, none). Every fixture earns a
    /// line when it is NOT refused, so an empty strip is the refusal's doing.
    #[test]
    fn the_strip_for_a_run_is_empty_when_the_run_is_refused() {
        const TL_HALF_WAVE_AT_30: &str = "XQ\nCE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\n\
            GW 2 21 1 0 -2.5 1 0 2.5 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\n\
            TL 1 11 2 11 50 4.996540966666667 0 0 0 0\nFR 0 1 0 0 29.9 0\nEN\n";
        const CROSSING: &str = "XQ\nCE\nGW 1 11 -5 0 0 5 0 0 0.001\nGW 2 11 0 -5 0 0 5 0 0.001\n\
            GE 0\nEX 0 1 6 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let bad_fr = end_fed("FR 0 1 0 0 -14.2 0\n");
        // (deck, range in MHz, refused?)
        let rows: [(&str, (f64, f64, f64), bool); 5] = [
            (&bad_fr, (10.0, 12.0, 1.0), false),
            (TL_HALF_WAVE_AT_30, (29.9, 29.9, 0.1), false),
            (TL_HALF_WAVE_AT_30, (29.9, 30.0, 0.1), true),
            (CROSSING, (14.0, 14.4, 0.2), true),
            (&end_fed("FR 0 1 0 0 14.2 0\n"), (10.0, 12.0, 1.0), false),
        ];
        for (deck, (start, end, step), refused) in rows {
            let hz: Vec<f64> = nec_solver::linear_range_mhz(start, end, step)
                .expect("range")
                .iter()
                .map(|f| f * 1e6)
                .collect();
            let prepared = SweepJob::prepare(deck, start, end, step, SolverKind::Hallen);
            assert_eq!(prepared.is_err(), refused, "{deck:?} {start}-{end}");
            let strip = deck_warnings_at(deck, SolverKind::Hallen, given(&hz));
            if refused {
                assert!(strip.is_empty(), "a refused run has no strip: {strip:?}");
            } else {
                assert!(
                    !strip.is_empty(),
                    "fixture must earn a line unrefused, or emptiness proves nothing: {deck:?}"
                );
                assert_eq!(
                    prepared.expect("prepared").deck_warnings(),
                    strip.as_slice()
                );
            }
        }
    }

    /// The mirror of FND-344: a line exactly half a wave long at the deck's `FR`
    /// only is refused by the Deck form and runs on a range that avoids it.
    #[test]
    fn a_strip_for_a_sweep_is_not_refused_for_a_frequency_the_sweep_never_runs() {
        const TL_HALF_WAVE_AT_30: &str = "XQ\nCE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\n\
            GW 2 21 1 0 -2.5 1 0 2.5 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\n\
            TL 1 11 2 11 50 4.996540966666667 0 0 0 0\nFR 0 1 0 0 30.0 0\nEN\n";
        assert!(deck_warnings(TL_HALF_WAVE_AT_30, SolverKind::Hallen).is_empty());
        let swept = deck_warnings_at(TL_HALF_WAVE_AT_30, SolverKind::Hallen, given(&[29.9e6]));
        assert!(!swept.is_empty(), "{swept:?}");
    }

    /// A swept strip is a function of the sweep, not of the deck's `FR` card
    /// (FND-344): the same deck with two different `FR` cards, over one range,
    /// has one strip. The load and network notes (`build_deck_stamps`) are read at
    /// the lowest usable swept frequency — a note about the run has to name a
    /// frequency the run has. No card's note varies with frequency today, so this
    /// pins the dependence on the `FR` card and not the choice of swept point; the
    /// choice is documented at `validate_deck_at`.
    #[test]
    fn the_swept_strip_does_not_move_with_the_decks_fr_card() {
        let freq_of_deck = |fr: &str, hz: &[f64]| {
            let deck = format!(
                "CE\nGW 1 21 0 0 -5 0 0 5 0.001\nGE 0\nLD 5 1 1 21 3.0e7 0 0\nEX 0 1 11 0 1 0\n{fr}EN\n"
            );
            deck_warnings_at(&deck, SolverKind::Hallen, given(hz))
        };
        // Same deck, two ranges: the notes track the range, not the `FR` card.
        let a = freq_of_deck("FR 0 1 0 0 14.2 0\n", &[7e6]);
        let b = freq_of_deck("FR 0 1 0 0 28.4 0\n", &[7e6]);
        assert_eq!(a, b, "the deck's FR must not move a swept strip");
    }

    #[test]
    fn a_sweep_that_stays_high_earns_no_low_ground_caveat() {
        // Positive control's mirror: the same deck swept only where it is high
        // must stay quiet, or the test above would pass for a check that always
        // fires.
        let job = SweepJob::prepare(LOW_ONLY_WHEN_SWEPT, 60.0, 80.0, 5.0, SolverKind::Hallen)
            .expect("prepare");
        let caveats = job.deck_warnings();
        assert!(
            !caveats.iter().any(|w| w.contains("above finite ground")),
            "0.127 lambda and up is not low: {caveats:?}"
        );
    }

    #[test]
    fn the_sweep_caveat_counts_only_the_negative_points() {
        // An all-negative fixture cannot tell a real count from `points.len()`:
        // both read "N of N". This mixes signs so the numerator has to be earned.
        let job =
            SweepJob::prepare(NEGATIVE_R, 13.8, 14.6, 0.2, SolverKind::Hallen).expect("prepare");
        let mut pts: Vec<SweepPoint> = job
            .freqs_mhz()
            .iter()
            .map(|&f| job.solve_at(f).expect("solve"))
            .collect();
        assert!(pts.len() >= 4, "need room to flip some");
        let total = pts.len();
        // Flip all but two to a physically sound resistance.
        for p in pts.iter_mut().skip(2) {
            p.z_re = 50.0;
            p.feeds[0].z_re = 50.0;
        }
        let caveat = job.negative_resistance_caveat(&pts).expect("caveat");
        assert!(
            caveat.contains(&format!("2 of {total}")),
            "must count the negative points, not the whole sweep: {caveat}"
        );
    }

    #[test]
    fn a_clean_sweep_earns_no_caveat() {
        let job =
            SweepJob::prepare(CLEAN_DIPOLE, 14.0, 14.4, 0.1, SolverKind::Hallen).expect("prepare");
        let pts: Vec<SweepPoint> = job
            .freqs_mhz()
            .iter()
            .map(|&f| job.solve_at(f).expect("solve"))
            .collect();
        assert_eq!(job.negative_resistance_caveat(&pts), None);
    }

    fn tmp(name: &str, body: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("fnec_gui_vars_{name}"));
        std::fs::write(&p, body).unwrap();
        p
    }

    #[test]
    fn load_vars_toml_strings_ints_floats() {
        let p = tmp("ok.toml", "A = \"1.5\"\nN = 51\nR = 0.001\n");
        let m = load_vars(&p).expect("toml vars");
        assert_eq!(m.get("A").map(String::as_str), Some("1.5"));
        assert_eq!(m.get("N").map(String::as_str), Some("51"));
        assert_eq!(m.get("R").map(String::as_str), Some("0.001"));
    }

    #[test]
    fn load_vars_toml_rejects_unsupported_type() {
        let p = tmp("bad.toml", "A = [1, 2, 3]\n");
        let err = load_vars(&p).unwrap_err();
        assert!(err.contains("unsupported type"), "unexpected: {err}");
    }

    #[test]
    fn load_vars_json_flat_object() {
        let p = tmp("ok.json", "{\"A\": \"1.5\", \"N\": \"51\"}");
        let m = load_vars(&p).expect("json vars");
        assert_eq!(m.get("A").map(String::as_str), Some("1.5"));
        assert_eq!(m.get("N").map(String::as_str), Some("51"));
    }

    #[test]
    fn load_vars_json_requires_object() {
        let p = tmp("bad.json", "[1, 2, 3]");
        assert!(load_vars(&p).unwrap_err().contains("top-level object"));
    }

    #[test]
    fn load_vars_missing_file_errors() {
        let err = load_vars(std::path::Path::new("/no/such/vars.toml")).unwrap_err();
        assert!(err.contains("cannot read"));
    }

    #[test]
    fn apply_vars_none_is_passthrough_and_some_substitutes() {
        assert_eq!(apply_vars("GW 1 $N", None).unwrap(), "GW 1 $N");
        let p = tmp("sub.toml", "N = 51\n");
        let out = apply_vars("GW 1 $N 0 0 0", Some(p.to_str().unwrap())).unwrap();
        assert!(out.contains("51"), "substituted: {out}");
    }

    // --- pre-solve validation parity with the CLI (review-260719 FIND-006/007) ---

    /// Two wires crossing at mid-span, neither meeting the other at an endpoint.
    /// The CLI has always refused this; the GUI used to solve it and show a number.
    const CROSSING_WIRES: &str = "GW 1 11 -5 0 0 5 0 0 0.001\nGW 2 11 0 -5 0 0 5 0 0.001\nGE\nEX 0 1 6 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    /// A wire lying in an active (PEC) ground plane — still refused. (This was a
    /// vertical wire standing on the plane until FND-082 made that solvable.)
    const BURIED_OVER_PEC: &str =
        "GW 1 21 -5 0 0 5 0 0 0.001\nGE 1\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    /// A λ/4 monopole standing on PEC ground: solved by images (FND-082).
    const MONOPOLE_ON_PEC: &str =
        "GW 1 26 0 0 0 0 0 5.282 0.001\nGE 1\nGN 1\nEX 0 1 1 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    /// A clean lambda/2 dipole — the negative control for all of the above.
    const GOOD_DIPOLE: &str =
        "GW 1 21 -5.278 0 0 5.278 0 0 0.001\nGE\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";

    #[test]
    fn gui_refuses_the_geometry_the_cli_refuses() {
        let err = solve_deck_str(CROSSING_WIRES, SolverKind::Hallen)
            .expect_err("crossing wires must be refused");
        assert!(err.contains("intersecting-wire"), "unexpected: {err}");
        let err = solve_deck_str(BURIED_OVER_PEC, SolverKind::Hallen)
            .expect_err("a wire in the ground plane must be refused");
        assert!(err.contains("ground plane"), "unexpected: {err}");
        // ...and the GUI solves a ground-mounted monopole as the CLI does.
        let mono = solve_deck_str(MONOPOLE_ON_PEC, SolverKind::Hallen).expect("monopole solves");
        let (re, _) = corpus_z("monopole-pec-26seg");
        assert!(
            (mono.z_re - re).abs() < 0.05,
            "monopole {mono:?} against {re}"
        );
        // Negative control: a clean deck still solves, with nothing to report.
        let ok = solve_deck_str(GOOD_DIPOLE, SolverKind::Hallen)
            .expect("a clean dipole must still solve");
        assert!(ok.z_re > 50.0 && ok.z_re < 100.0, "unexpected Z: {ok:?}");
        assert!(
            ok.warnings.is_empty(),
            "unexpected warnings: {:?}",
            ok.warnings
        );
    }

    /// The sweep and the currents/pattern views are separate entry points, and each
    /// used to skip validation independently. A deck refused by the impedance view
    /// must be refused by all of them, or the GUI draws a plausible-looking wrong
    /// pattern for geometry it should not have solved.
    #[test]
    fn every_gui_solve_path_applies_the_same_rejection() {
        let sweep = match SweepJob::prepare(CROSSING_WIRES, 14.0, 14.4, 0.1, SolverKind::Hallen) {
            Err(e) => e,
            Ok(_) => panic!("the sweep path must refuse it too"),
        };
        assert!(sweep.contains("intersecting-wire"), "unexpected: {sweep}");
        let currents = match solve_for_currents(CROSSING_WIRES, SolverKind::Hallen) {
            Err(e) => e,
            Ok(_) => panic!("the currents path must refuse it too"),
        };
        assert!(
            currents.contains("intersecting-wire"),
            "unexpected: {currents}"
        );
        // Negative control: the clean deck is accepted on both.
        assert!(SweepJob::prepare(GOOD_DIPOLE, 14.0, 14.4, 0.1, SolverKind::Hallen).is_ok());
        assert!(solve_for_currents(GOOD_DIPOLE, SolverKind::Hallen).is_ok());
    }

    /// An MPIE sweep of a deck the MPIE refuses by its geometry is refused when it
    /// is planned, not on its first point: the plan asked the deck only, and an
    /// end-fed dipole queued every point (FND-276). The centre-fed deck plans.
    #[test]
    fn an_mpie_sweep_the_mpie_refuses_is_refused_when_planned() {
        let end_fed = GOOD_DIPOLE.replace("EX 0 1 11", "EX 0 1 1");
        let e = match SweepJob::prepare(&end_fed, 14.0, 14.4, 0.1, SolverKind::Mpie) {
            Err(e) => e,
            Ok(_) => panic!("the plan must refuse the end feed"),
        };
        assert!(e.contains("a segment at a free wire end"), "{e}");
        assert!(SweepJob::prepare(GOOD_DIPOLE, 14.0, 14.4, 0.1, SolverKind::Mpie).is_ok());
    }

    /// The GUI omitted the CLI's low-finite-ground warning, so a user got an
    /// unreliable near-ground number with nothing said about it. It is unreliable now
    /// where the mesh is too coarse for the surface wave (FND-526).
    #[test]
    fn gui_surfaces_the_warnings_the_cli_surfaces() {
        // Segments of ten times the height over GN 2, solved by the reflection coefficient.
        let low = solve_deck_str(
            "GW 1 21 -5.278 0 0.05 5.278 0 0.05 0.001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
            SolverKind::Hallen,
        )
        .expect("a low dipole over finite ground still solves");
        assert!(
            low.warnings
                .iter()
                .any(|w| w.contains("without its surface wave")),
            "missing the low-ground warning: {:?}",
            low.warnings
        );
        assert!(
            low.warnings.iter().any(|w| w.contains(GUI_MPIE_REMEDY)),
            "a low single wire is offered the MPIE, in the GUI's terms: {:?}",
            low.warnings
        );
        // The GUI has no `--ground-solver`, so its caveat must not quote it (FND-217).
        assert!(
            !low.warnings.iter().any(|w| w.contains("--ground-solver")),
            "the GUI must not quote a CLI flag it has no equivalent for: {:?}",
            low.warnings
        );
        // A bent conductor Hallén leaves unmodelled must be flagged, and must point
        // at the MPIE in *this* frontend's terms — a GUI user has a picker, not a
        // flag. The linear basis has no rows for it (FND-504): the solve refuses it and
        // names the program that takes the pulse basis, and the strip carries the caveat. (A T with a one-segment stem served here, for its topology caveat,
        // until FND-251 made Hallén refuse it;
        // `a_junction_the_hallen_graph_refuses_is_refused_on_every_gui_path` pins
        // the refusal.)
        let bent = CLEAN_DIPOLE.replace("GE 0\n", &format!("{STUB_JOG}GE 0\n"));
        let refused = solve_deck_str(&bent, SolverKind::Hallen).expect_err("refused");
        assert!(
            refused.contains("solve it in the pulse basis: `fnec --hallen-basis pulse`"),
            "{refused}"
        );
        let bent = deck_warnings(&bent, SolverKind::Hallen);
        assert!(
            bent.iter()
                .any(|w| w.contains("bent conductor") && w.contains(GUI_MPIE_REMEDY)),
            "missing the bent-conductor warning in GUI terms: {bent:?}"
        );
        assert!(
            !bent.iter().any(|w| w.contains("--solver")),
            "the GUI must not quote a CLI flag at a user who has a picker: {bent:?}"
        );
    }

    // --- deck-level caveats, shown on every tab (GUI follow-up to #369) -------

    #[test]
    fn deck_warnings_reports_the_same_caveats_the_solve_panel_shows() {
        // Segments of ten times the height over GN 2 — solvable, but only approximately.
        let low = "GW 1 21 -5.278 0 0.05 5.278 0 0.05 0.001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
        let from_panel = solve_deck_str(low, SolverKind::Hallen)
            .expect("solves")
            .warnings;
        let from_deck = deck_warnings(low, SolverKind::Hallen);
        assert!(
            !from_deck.is_empty(),
            "a low antenna over finite ground must produce caveats"
        );
        assert_eq!(
            from_deck, from_panel,
            "the strip and the Solve panel must not disagree about the same deck"
        );
    }

    #[test]
    fn a_clean_deck_has_no_caveats_so_the_strip_stays_hidden() {
        let clean = "GW 1 21 -5.278 0 0 5.278 0 0 0.001\nGE\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
        assert!(deck_warnings(clean, SolverKind::Hallen).is_empty());
    }

    /// A deck that cannot be parsed or built reports nothing here: the action the
    /// user ran surfaces that failure itself, and repeating it would be noise.
    /// This must not panic — it runs on every solve.
    #[test]
    fn an_unusable_deck_yields_no_caveats_rather_than_panicking() {
        assert!(deck_warnings("NOT A DECK\n", SolverKind::Hallen).is_empty());
        assert!(deck_warnings("", SolverKind::Hallen).is_empty());
        // Parses, but the geometry cannot be built (no GW cards).
        assert!(deck_warnings("GE\nEN\n", SolverKind::Hallen).is_empty());
    }

    /// A Sweep- or Pattern-only user once never saw the caveat that said a T's
    /// numbers were unreliable; the deck strip carried it to every tab. Hallén now
    /// refuses a junction the section graph cannot take (FND-251), so there are no
    /// numbers to qualify: every GUI path that solves must refuse it, and the strip
    /// stays empty, since the refused action reports the failure itself.
    #[test]
    fn a_junction_the_hallen_graph_refuses_is_refused_on_every_gui_path() {
        // A T beside a dipole whose one-segment run is too short to split (FND-504).
        let tee = &CLEAN_DIPOLE.replace("GE 0\n", &format!("{STUB_TEE}GE 0\n"));
        let refused = |what: &str, e: String| {
            for want in [
                "three or more wires meet",
                "(tag 93 segment 1)",
                "at least two segments",
                "MPIE",
            ] {
                assert!(
                    e.contains(want),
                    "{what}: the refusal must say {want:?}: {e}"
                );
            }
        };
        refused(
            "solve",
            solve_deck_str(tee, SolverKind::Hallen).expect_err("the Solve tab must refuse it"),
        );
        match SweepJob::prepare(tee, 13.8, 14.6, 0.2, SolverKind::Hallen) {
            Err(e) => refused("sweep", e),
            Ok(_) => panic!("the sweep path must refuse it too"),
        }
        match solve_for_currents(tee, SolverKind::Hallen) {
            Err(e) => refused("currents", e),
            Ok(_) => panic!("the currents path must refuse it too"),
        }
        assert!(deck_warnings(tee, SolverKind::Hallen).is_empty());

        // The remedy it names is one the GUI takes: the MPIE solves the deck, and
        // carries no Hallén caveat, which would name the running solver.
        let mpie = solve_deck_str(tee, SolverKind::Mpie).expect("the MPIE solves the T");
        assert!(mpie.z_re > 0.0, "{mpie:?}");
        let w_mpie = deck_warnings(tee, SolverKind::Mpie);
        assert!(
            !w_mpie
                .iter()
                .any(|m| m.contains("junction") || m.contains(GUI_MPIE_REMEDY)),
            "the MPIE solves T/Y junctions; it must not carry a Hallén caveat: {w_mpie:?}"
        );
    }

    /// FND-412: each GUI pattern view integrates the radiated power once — the
    /// pattern's normalisation and the gain correction share it. Both views went
    /// through `compute_radiation_pattern` and then `gain_correction_db`, two
    /// integrals; calling `gain_correction_db` beside the helper again makes this 2.
    #[test]
    fn each_pattern_view_integrates_the_radiated_power_once() {
        let before = nec_solver::power_integrals_on_this_thread();
        pattern_grid_str(CLEAN_DIPOLE, SolverKind::Hallen).expect("pattern view");
        let grid = nec_solver::power_integrals_on_this_thread() - before;
        assert_eq!(grid, 1, "the 3-D lobe view's power integrals");
        let before = nec_solver::power_integrals_on_this_thread();
        pattern_slice_deck_str(CLEAN_DIPOLE, 0.0, SolverKind::Hallen).expect("slice view");
        let slice = nec_solver::power_integrals_on_this_thread() - before;
        assert_eq!(slice, 1, "the elevation slice's power integrals");
    }

    /// FND-498: a CP-1252 deck is refused with the CLI's words, naming line
    /// and byte, by the streaming sweep's read and by the single solve alike.
    #[test]
    fn a_code_page_deck_is_refused_naming_line_and_byte() {
        let p = std::env::temp_dir().join(format!("fnec_gui_fnd498_{}.nec", std::process::id()));
        let mut deck = b"CM a\nCM f\xfcr\n".to_vec();
        deck.extend_from_slice(CLEAN_DIPOLE.as_bytes());
        std::fs::write(&p, deck).unwrap();
        let want = format!(
            "cannot read '{}': not UTF-8 text: line 2, byte 5 (0xFC, file offset 9); a deck \
             must be UTF-8. If it was saved in a Windows code page, convert it, \
             e.g. iconv -f CP1252 -t UTF-8 old.nec > new.nec",
            p.display()
        );
        let text = read_deck_text(&p, None).expect_err("refused");
        let solve = solve_deck_path(&p, None, SolverKind::Hallen).expect_err("refused");
        let _ = std::fs::remove_file(&p);
        assert_eq!(text, want);
        assert_eq!(solve, want);
    }

    /// FND-498: every deck read in this file goes through `read_input`; the one
    /// `read_to_string` left is the vars file's.
    #[test]
    fn deck_reads_go_through_read_input() {
        let src = include_str!("solve.rs");
        let needle = concat!("read_to", "_string(");
        assert_eq!(
            src.matches(needle).count(),
            1,
            "solve.rs reads with {needle}"
        );
        let vars = concat!(
            "std::fs::read_to",
            "_string(path)\n        .map_err(|e| format!(\"cannot read vars file"
        );
        assert!(src.contains(vars), "the one is the vars file's");
    }

    /// FND-504 in the GUI's strip: a λ/2 dipole of 9 segments is warned on both
    /// solvers, and a sweep whose range tops out coarse names the range's top.
    #[test]
    fn the_strip_carries_the_coarse_mesh_warning() {
        let coarse = |ws: &[String]| -> Vec<String> {
            ws.iter()
                .filter(|w| w.starts_with("coarse mesh:"))
                .cloned()
                .collect()
        };
        let nine = "CE\nGW 1 9 0 0 -5.353437 0 0 5.353437 0.001\nGE 0\nEX 0 1 5 0 1 0\n\
                    FR 0 1 0 0 14 0\nEN\n";
        for solver in [SolverKind::Hallen, SolverKind::Mpie] {
            let got = coarse(&deck_warnings(nine, solver));
            assert_eq!(got.len(), 1, "{solver:?}: {got:?}");
            assert!(got[0].contains("at 14.000 MHz"), "{}", got[0]);
        }
        // 15 segments: λ/30 at 14 MHz, λ/15 at 28.
        let fifteen = "CE\nGW 1 15 0 0 -5.353437 0 0 5.353437 0.001\nGE 0\nEX 0 1 8 0 1 0\n\
                       FR 0 1 0 0 14 0\nEN\n";
        assert_eq!(
            coarse(&deck_warnings(fifteen, SolverKind::Hallen)),
            Vec::<String>::new()
        );
        let range = [14e6, 21e6, 28e6];
        let swept = coarse(&deck_warnings_at(
            fifteen,
            SolverKind::Hallen,
            validate::RunFrequencies::Given {
                hz: &range,
                source: "the sweep",
            },
        ));
        assert_eq!(swept.len(), 1, "{swept:?}");
        assert!(swept[0].contains("at 28.000 MHz"), "{}", swept[0]);
    }
}
