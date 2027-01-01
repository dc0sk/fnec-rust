use super::exec_profile::ExecutionMode;
use super::warnings::{DeviceOrigin, RunDevice};
use nec_model::card::Card;
use nec_solver::surface_wave::ReflectedField;
use nec_solver::validate::PivotRatio;

use nec_solver::constants::C0;
pub(super) const CONTINUITY_REL_RESIDUAL_MAX: f64 = 1e-3;
pub(super) const SINUSOIDAL_REL_RESIDUAL_MAX_DEFAULT: f64 = 1e-2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SolverMode {
    Hallen,
    Pulse,
    Continuity,
    Sinusoidal,
    /// Mixed-potential EFIE — the opt-in second solver
    /// (PH9-CHK-007). Reaches degree-3 junctions, closed loops, and near-ground
    /// currents (Sommerfeld) that the Hallén basis cannot represent.
    Mpie,
}

impl SolverMode {
    /// The geometry this mode solves (FND-227): refined at free ends for the Hallén
    /// family, and round each source, port and lumped load (`laplace`'s, the
    /// `--loads-config` loads, included) in its linear basis (FND-588); the deck's own for
    /// the MPIE and the experimental bases, which do not take the refinement. `basis` is
    /// read for `Hallen` only. Exhaustive, so a new mode has to choose.
    pub(super) fn geometry(
        self,
        deck: &nec_model::deck::NecDeck,
        basis: HallenBasis,
        laplace: &[nec_solver::LaplaceLoad],
    ) -> Result<Vec<Segment>, nec_solver::GeometryError> {
        match self {
            SolverMode::Hallen => {
                let kind = nec_solver::validate::SolverKind::Hallen;
                nec_solver::geometry_for(deck, kind, basis, laplace)
            }
            SolverMode::Sinusoidal => nec_solver::build_geometry(deck),
            SolverMode::Pulse | SolverMode::Continuity | SolverMode::Mpie => {
                nec_solver::build_deck_geometry(deck)
            }
        }
    }

    /// Every mode, in the order the CLI lists them. The one enumeration of the
    /// `--solver` axis: parsing and both error messages derive from it, and a
    /// test ties the usage line to it (FND-148). A new variant cannot be left
    /// out — see `every_solver_mode_is_listed_once`.
    pub(super) const ALL: [SolverMode; 5] = [
        SolverMode::Hallen,
        SolverMode::Pulse,
        SolverMode::Continuity,
        SolverMode::Sinusoidal,
        SolverMode::Mpie,
    ];

    /// The `--solver` values joined for a message: `hallen|pulse|…`.
    pub(super) fn flag_alternation() -> String {
        Self::ALL.map(Self::as_flag).join("|")
    }

    /// The mode a `--solver` value selects.
    pub(super) fn from_flag(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.as_flag() == value)
    }

    /// The `--solver` value that selects this mode.
    ///
    /// So a message about the flag can name what the user actually typed rather
    /// than a `Debug` spelling that differs from it.
    pub(super) fn as_flag(self) -> &'static str {
        match self {
            SolverMode::Hallen => "hallen",
            SolverMode::Pulse => "pulse",
            SolverMode::Continuity => "continuity",
            SolverMode::Sinusoidal => "sinusoidal",
            SolverMode::Mpie => "mpie",
        }
    }
}

impl SolverMode {
    /// The mode's name in reports and benchmark records — its flag value, so
    /// the two spellings cannot drift (they were two identical matches).
    pub(super) fn as_str(self) -> &'static str {
        self.as_flag()
    }
}

pub(super) use nec_solver::surface_wave::GroundSolver;

/// The pulse right-hand side. Its one spelling is [`Self::as_contract_str`]:
/// the report's `PULSE_RHS` line, the bench CSV and JSON rows, and the stderr
/// diag line (which `pi-remote-benchmark.sh` reads for remote rows) all print
/// it, and `Debug` writes it too, so a `{:?}` cannot spell it another way
/// (FND-458). Renaming it changes a contract: benchmark baselines taken before
/// would show `pulse_rhs` drift.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PulseRhsMode {
    Raw,
    Nec2,
}

impl PulseRhsMode {
    pub(super) fn as_contract_str(self) -> &'static str {
        match self {
            PulseRhsMode::Raw => "Raw",
            PulseRhsMode::Nec2 => "Nec2",
        }
    }
}

impl std::fmt::Debug for PulseRhsMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_contract_str())
    }
}

#[derive(Debug, Clone)]
pub(super) struct BenchRecord {
    pub(super) mode: String,
    pub(super) pulse_rhs: String,
    pub(super) exec: String,
    pub(super) freq_mhz: f64,
    /// `None` where the route computes no residual: printed `n/a` on the diag
    /// line and the bench CSV, `null` in bench JSON — never a perfect-looking 0
    /// (FND-306, D8).
    pub(super) abs_res: Option<f64>,
    pub(super) rel_res: Option<f64>,
    /// `None` only for a `--hosts` record: the worker does not send it.
    pub(super) diag_spread: Option<f64>,
    /// The sinusoidal basis's own (pre-fallback) residual; `None` when that basis
    /// did not run (D8: the old 0 read as a perfect sinusoidal solve).
    pub(super) sin_rel_res: Option<f64>,
}

/// A sweep point that did not solve: the message printed as `error: ...`, and
/// the bench record a `--bench` run writes for it with status `fail` (FND-467),
/// so a failed point is a row a benchmark compare can count, not a row that is
/// missing. The record holds what is known without a solve: the lane the point
/// was given (`cpu` or `gpu`, as an ok row's `exec`; a GPU-lane point that died
/// after a fallback still reads `gpu`), the run's `pulse_rhs`, and the frequency
/// the caller asked for. No mode (empty) and no residuals.
#[derive(Debug, Clone)]
pub(super) struct PointFailure {
    pub(super) message: String,
    /// Boxed: a `Result` carrying it inline is 168 bytes wider on every point.
    pub(super) bench: Box<BenchRecord>,
}

impl PointFailure {
    pub(super) fn new(message: String, exec: &str, pulse_rhs: &str, freq_hz: f64) -> Self {
        Self {
            message,
            bench: Box::new(BenchRecord {
                mode: String::new(),
                pulse_rhs: pulse_rhs.to_string(),
                exec: exec.to_string(),
                freq_mhz: freq_hz / 1e6,
                abs_res: None,
                rel_res: None,
                diag_spread: None,
                sin_rel_res: None,
            }),
        }
    }
}

impl std::fmt::Display for PointFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// A residual for the diag line and the bench CSV: `{:.6e}`, or `n/a` when the
/// route computed none (FND-306).
pub(super) fn residual_field(v: Option<f64>) -> String {
    v.map_or_else(|| "n/a".to_string(), |x| format!("{x:.6e}"))
}

/// The same for bench JSON: a number, or `null`.
pub(super) fn residual_json(v: Option<f64>) -> String {
    // A non-finite residual is `null` too: `NaN` is not JSON (FND-429).
    match v {
        Some(x) if x.is_finite() => format!("{x:.6e}"),
        _ => "null".to_string(),
    }
}
use nec_report::{
    render_text_report, CurrentRow, FeedpointRow, LoadRow, PatternRow, PointReport, SourceRow,
};
// The plane-wave builders and path solvers are deliberately absent: the CLI no
// longer assembles a plane-wave system itself, it asks
// `nec_solver::solve_hallen_planewave_routed`. Re-adding any of them here is how
// a sixth copy of the routing decision would start, so it should be visible in a
// diff (FND-128).
use nec_solver::{
    assemble_pocklington_matrix, assemble_z_matrix_with_ground, build_hallen_rhs,
    scale_excitation_for_pulse_rhs, solve, solve_hallen, solve_hallen_sinusoidal_basis,
    solve_with_continuity_basis_per_wire, ConfirmedBasis, CurrentShape, FarFieldPoint, GroundModel,
    HallenBasis, PatternInput, Segment, ZMatrix,
};
use num_complex::Complex64;

/// How a command-line user reaches the MPIE, for diagnostics that recommend it.
///
/// One constant rather than a literal at each call site: a GUI names its picker
/// instead, and the whole point of the caller-supplied remedy is that neither
/// frontend quotes the other's interface.
pub(crate) const CLI_MPIE_REMEDY: &str = "re-run with `--solver mpie`";

/// How a command-line user reaches the linear Hallén basis (FND-504).
pub(crate) const CLI_LINEAR_REMEDY: &str = "re-run with `--hallen-basis linear`";

/// The same for a run of `mode`: the other solvers refuse `--hallen-basis linear`, so
/// they are sent to Hallén, whose default it is.
pub(crate) fn cli_linear_remedy(mode: SolverMode) -> &'static str {
    match mode {
        SolverMode::Hallen => CLI_LINEAR_REMEDY,
        _ => "re-run with `--solver hallen`",
    }
}

/// Who prints a point's geometry caveats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GeometryCaveats {
    /// This point prints them — a single solve, and each point of an `FR` sweep,
    /// whose low-ground caveat differs with the frequency.
    PerPoint,
    /// The caller prints them once, in its own terms: `sweep --resonance`, whose
    /// probes are not points the user asked for, and whose remedies differ
    /// (FND-218). Printing them per probe repeated the caveat once per probe
    /// (12 times in an 11-iteration search), with a remedy the search refuses.
    ShownByCaller,
}

/// How a command-line user asks for the Sommerfeld surface wave — offered by the
/// low-ground caveat on the main command only, where the flag exists (FND-217).
pub(crate) const CLI_SOMMERFELD_REMEDY: &str = "re-run with `--ground-solver sommerfeld`";

/// **Dormant (FND-130).** The pulse solver's EX 4 current-source path. No input
/// reaches it: an `EX 4` deck with any solver but Hallén is refused before the
/// solve (`--solver hallen` only, corpus-pinned by
/// `dipole-ex4-pulse-current-freesp-51seg`), so this finds no current source to
/// act on. Retained rather than deleted because the pulse bases are kept, behind
/// `--experimental-solver`, for experiment (maintainer, 2026-09-26, FND-080);
/// lifting that refusal is the one change that would wake it, and it would then
/// need the validation it never had — its only reference value was
/// -345.6 - j988.0 Ω against Hallén's 74 Ω.
pub(super) struct PulseCurrentSourceConstraint {
    pub(super) seg_index: usize,
    pub(super) source_current: Complex64,
    pub(super) original_row: Vec<Complex64>,
}

/// A CPU far-field result as a pattern-table row, its fields kept.
fn pattern_row(r: &nec_solver::farfield::FarFieldResult) -> PatternRow {
    PatternRow {
        theta_deg: r.theta_deg,
        phi_deg: r.phi_deg,
        gain_total_dbi: r.gain_total_dbi,
        gain_theta_dbi: r.gain_theta_dbi,
        gain_phi_dbi: r.gain_phi_dbi,
        axial_ratio: r.axial_ratio,
        e_field: Some((r.e_theta, r.e_phi)),
        ellipse: Some(ellipse(r.e_theta, r.e_phi)),
    }
}

/// NEC-2's polarization ellipse of a far-field point, in the report's terms.
fn ellipse(e_theta: num_complex::Complex64, e_phi: num_complex::Complex64) -> nec_report::Ellipse {
    use nec_solver::farfield::PolarizationSense as S;
    let e = nec_solver::polarization_ellipse(e_theta, e_phi);
    nec_report::Ellipse {
        axial_ratio: e.axial_ratio,
        tilt_deg: e.tilt_deg,
        sense: match e.sense {
            S::None => nec_report::Sense::None,
            S::Linear => nec_report::Sense::Linear,
            S::Right => nec_report::Sense::Right,
            S::Left => nec_report::Sense::Left,
        },
    }
}

/// What a frequency point prints: the local solve's tables, or the text a remote
/// worker's result was formatted to (the worker sends a feedpoint, not tables).
pub(super) enum PointOutput {
    Tables(Box<PointReport>),
    Text(String),
}

impl PointOutput {
    /// The point's text report.
    pub(super) fn text(&self) -> String {
        match self {
            PointOutput::Tables(point) => render_text_report(&nec_report::ReportInput {
                build: Some(crate::VERSION),
                ..point.as_input()
            }),
            PointOutput::Text(text) => text.clone(),
        }
    }
}

pub(super) struct FrequencySolveResult {
    pub(super) report: PointOutput,
    pub(super) diag_line: String,
    pub(super) bench: BenchRecord,
    pub(super) sweep_summary: Option<SweepPointSummary>,
    /// This point's negative-resistance sentences, returned rather than printed
    /// so a sweep can report them once (FND-069).
    pub(super) negative_r: Vec<String>,
    /// The resistance the sweep aggregate tests at this point: the lowest
    /// feedpoint's when the point violates passivity, never negative otherwise
    /// (FND-330); `None` when nothing is priced (a receive deck).
    pub(super) min_feed_re: Option<f64>,
    /// Whether the device solved this point (a GPU sweep reports the count).
    pub(super) ran_on_gpu: bool,
    /// What became of a `--ground-solver sommerfeld` request at this point: the
    /// run says once that V and I are not the corrected solve's (FND-286), and
    /// once that a correction below its measured band is caveated (FND-325).
    pub(super) sommerfeld_outcome: SommerfeldOutcome,
    /// Whether `--ground-solver sommerfeld`, asked for on this rcm point, would
    /// apply ([`correction_would_apply`]); `false` off rcm. A caller that shows
    /// the caveats itself names the correction only where it is true (FND-481).
    pub(super) sommerfeld_would_apply: bool,
    /// What this point's resolved loads were, for the sweep's aggregate caveat
    /// (FND-209): the deck alone cannot say.
    pub(super) run_loads: nec_solver::validate::RunLoads,
    /// The relative residual of this point's f64 Hallén solve, for
    /// `validate::residual_caveat_at` (FND-302); `None` for routes that compute
    /// none and for every residual whose `ResidualKind` is not judged: a device
    /// (f32) solve (judged by the device at 1e-4), the sinusoidal projection
    /// (judged by `--sin-fallback-rel-max`) and the pulse and continuity bases
    /// (printed, not judged).
    pub(super) hallen_rel_res: Option<f64>,
    /// The pivot ratio of this point's Hallén or sinusoidal solve, for
    /// `validate::PivotRatio::caveat`; `None` for the other solvers and a device solve.
    pub(super) hallen_pivot_ratio: Option<PivotRatio>,
    /// The Hallén basis this point answered in, confirmed against the one asked
    /// for (FND-504); `None` for a solver with no Hallén basis.
    pub(super) hallen_basis: Option<ConfirmedBasis>,
}

/// The `exec` a point actually ran: `gpu` only when the device solved it.
///
/// Never the request: a point given `Hybrid` unsplit (a converge probe, which
/// has no lane) ran on the CPU, since the device is asked for only under
/// `Gpu` (FND-475). No wildcard, so a new mode must say what it ran.
pub(super) fn exec_label(mode: ExecutionMode, ran_on_gpu: bool) -> &'static str {
    match (mode, ran_on_gpu) {
        (ExecutionMode::Gpu, true) => "gpu",
        (ExecutionMode::Gpu, false) => "gpu(cpu-fallback)",
        (ExecutionMode::Cpu | ExecutionMode::Hybrid, _) => "cpu",
    }
}

pub(super) struct SweepPointSummary {
    pub(super) freq_mhz: f64,
    pub(super) tag: usize,
    pub(super) seg: usize,
    pub(super) z_re: f64,
    pub(super) z_im: f64,
    /// The unvalidated-solver caveat, when the point came from one (FND-080);
    /// the JSON record carries it so it travels with the numbers.
    pub(super) caveat: Option<&'static str>,
    /// Every feedpoint of the point, in the text report's FEEDPOINTS order; the
    /// fields above are its first element. The JSON record carries the whole list
    /// (FND-291): it used to carry the first alone, so a two-source deck lost its
    /// second row with no marker.
    pub(super) feedpoints: Vec<SweepFeedpoint>,
    /// What became of a `--ground-solver sommerfeld` request at this point,
    /// [`SommerfeldOutcome::gsolver_label`] of the outcome the `diag:` line reads;
    /// `None` where none was requested. The JSON record carries it, so a
    /// consumer that never reads stderr can tell a corrected `Z` from a
    /// declined one (FND-488).
    pub(super) gsolver: Option<&'static str>,
    /// The Hallén basis the point answered in (FND-504); the JSON record carries
    /// it as `hallen_basis`, absent where `None` (a solver with no Hallén basis).
    pub(super) hallen_basis: Option<ConfirmedBasis>,
}

/// One feedpoint of a [`SweepPointSummary`].
pub(super) struct SweepFeedpoint {
    pub(super) tag: usize,
    pub(super) seg: usize,
    /// The segment's absolute number — nec2c's SOURCE SEGMENT No, which
    /// `INPUT_IMPEDANCE` prints beside the tag and segment (FND-309).
    pub(super) abs_seg: usize,
    pub(super) z_re: f64,
    pub(super) z_im: f64,
}

pub(super) fn l2_norm(v: &[Complex64]) -> f64 {
    v.iter()
        .map(num_complex::Complex::norm_sqr)
        .sum::<f64>()
        .sqrt()
}

pub(super) fn matrix_diagonal_spread(z: &ZMatrix) -> f64 {
    if z.n == 0 {
        return 0.0;
    }

    let mut max_diag = 0.0f64;
    let mut min_diag = f64::INFINITY;
    for i in 0..z.n {
        let d = z.get(i, i).norm();
        max_diag = max_diag.max(d);
        min_diag = min_diag.min(d);
    }

    if !max_diag.is_finite() || !min_diag.is_finite() {
        return f64::NAN;
    }
    if max_diag == 0.0 {
        return 0.0;
    }

    max_diag / min_diag.max(1e-30)
}

pub(super) fn residual_zi_minus_v(
    z: &ZMatrix,
    i_vec: &[Complex64],
    v_vec: &[Complex64],
) -> (f64, f64) {
    let n = z.n;
    let mut r = vec![Complex64::new(0.0, 0.0); n];
    for row in 0..n {
        let mut zi = Complex64::new(0.0, 0.0);
        for (col, i_col) in i_vec.iter().enumerate().take(n) {
            zi += z.get(row, col) * *i_col;
        }
        r[row] = zi - v_vec[row];
    }

    let res = l2_norm(&r);
    let denom = l2_norm(v_vec);
    let rel = if denom > 0.0 { res / denom } else { res };
    (res, rel)
}

/// True if the deck carries an incident-plane-wave EX card (NEC2 types 1/2/3).
pub(super) fn deck_has_plane_wave(deck: &nec_model::deck::NecDeck) -> bool {
    deck.cards.iter().any(|c| match c {
        Card::Ex(ex) => ex.kind().is_plane_wave(),
        _ => false,
    })
}

/// Incident-plane-wave receive-pattern sweep (PH9-CHK-001).
///
/// The plane-wave EX card's `tag` = NTHETA, `segment` = NPHI, `voltage_real`/
/// `voltage_imag` = θ0/φ0, and `theta_inc`/`phi_inc` = Δθ/Δφ define a grid of
/// incidence directions. For each direction the receiving antenna is solved and
/// the peak induced current recorded; the peak current tracks the transmit gain
/// pattern by reciprocity, so the normalized response (dB, 0 at the sweep peak) is
/// the receive pattern. Returns an empty vector for a single incidence
/// (NTHETA·NPHI ≤ 1).
#[allow(clippy::too_many_arguments)] // one solve's inputs, as its caller holds them
fn plane_wave_receive_sweep(
    deck: &nec_model::deck::NecDeck,
    segs: &[Segment],
    z_mat: &ZMatrix,
    freq_hz: f64,
    ground: &GroundModel,
    loads: &[Complex64],
    hallen_basis: HallenBasis,
    reflected: ReflectedField,
) -> Result<Vec<nec_report::ReceivePatternRow>, String> {
    let ex = deck
        .cards
        .iter()
        .find_map(|c| match c {
            Card::Ex(e) if e.kind().is_plane_wave() => Some(e.clone()),
            _ => None,
        })
        .ok_or("no plane-wave EX card for receive sweep")?;
    let n_theta = ex.tag.max(1);
    let n_phi = ex.segment.max(1);
    if n_theta * n_phi <= 1 {
        return Ok(Vec::new());
    }

    // The paths, section layout and corner term do not depend on the direction;
    // built per direction they made a 2701-point pattern 44× slower (FND-162).
    // Over the matrix's own ground: the corner terms take its images and the
    // incident field its reflected wave (FND-170).
    // The loads in full — deck LD and --loads-config — so the plan builds its own
    // loaded matrix and never reads `z_mat`'s stamps (FND-197).
    let lumped = nec_solver::lumped_part(deck, segs, freq_hz, loads);
    let plan = nec_solver::plan_hallen_planewave(
        segs,
        freq_hz,
        ground,
        loads,
        &lumped,
        hallen_basis,
        reflected,
    )
    .map_err(|e| e.to_string())?;
    // The output-layer check of this table (FND-504): the plan answers in the basis
    // asked for, or the sweep prints nothing.
    HallenBasis::confirm(hallen_basis, plan.basis()).map_err(|e| e.to_string())?;
    let mut raw: Vec<(f64, f64, f64)> = Vec::new(); // (θ, φ, peak|I|)
    for it in 0..n_theta {
        for ip in 0..n_phi {
            let theta = ex.voltage_real + it as f64 * ex.theta_inc;
            let phi = ex.voltage_imag + ip as f64 * ex.phi_inc;
            // Single-incidence deck at this arrival direction.
            let mut d = deck.clone();
            for c in &mut d.cards {
                if let Card::Ex(e) = c {
                    if e.kind().is_plane_wave() {
                        e.tag = 1;
                        e.segment = 1;
                        e.voltage_real = theta;
                        e.voltage_imag = phi;
                        e.theta_inc = 0.0;
                        e.phi_inc = 0.0;
                    }
                }
            }
            // The one copy of the plane-wave routing decision, shared with
            // `solve_hallen_routed`'s own arm. It borrows the matrix, so calling
            // it once per direction cannot re-stamp the load columns (FND-128).
            let currents =
                nec_solver::solve_hallen_planewave_planned(&d, segs, z_mat, freq_hz, &plan)
                    .map_err(|e| e.to_string())?;
            // Before the reduction, not after. `f64::max` returns the OTHER
            // operand when one side is NaN, so `fold(0.0, f64::max)` turns a
            // fully diverged solve into exactly 0.0 — printed as a -999.99 dB
            // null indistinguishable from a real one (FND-127). Refusing here
            // means the laundering has nothing to launder.
            nec_solver::check_currents_finite(&currents).map_err(|e| e.to_string())?;
            let peak = currents.iter().map(|c| c.norm()).fold(0.0f64, f64::max);
            raw.push((theta, phi, peak));
        }
    }
    let max_peak = raw.iter().map(|r| r.2).fold(0.0f64, f64::max);
    Ok(raw
        .into_iter()
        .map(|(theta, phi, peak)| nec_report::ReceivePatternRow {
            theta_deg: theta,
            phi_deg: phi,
            response_db: if peak > 0.0 && max_peak > 0.0 {
                20.0 * (peak / max_peak).log10()
            } else {
                -999.99
            },
        })
        .collect())
}

/// True if the deck carries a current-source EX card (NEC2 type 4).
pub(super) fn deck_has_current_source(deck: &nec_model::deck::NecDeck) -> bool {
    deck.cards.iter().any(|c| match c {
        Card::Ex(ex) => ex.kind() == nec_model::card::ExcitationKind::CurrentSource,
        _ => false,
    })
}

/// Dormant — see [`PulseCurrentSourceConstraint`].
pub(super) fn collect_pulse_current_source_constraints(
    deck: &nec_model::deck::NecDeck,
    segs: &[Segment],
) -> Result<Vec<PulseCurrentSourceConstraint>, String> {
    let mut out = Vec::new();

    for card in &deck.cards {
        let Card::Ex(ex) = card else { continue };
        // NEC2 numbering: the current source is type 4. (This staged path is
        // reached only once the current-source runtime semantics land; today
        // build_excitation rejects non-0 types before the solve.)
        if ex.kind() != nec_model::card::ExcitationKind::CurrentSource {
            continue;
        }

        let seg_index = nec_solver::find_deck_segment(segs, ex.tag, ex.segment)
            .ok_or_else(|| nec_solver::missing_reference("EX", ex.tag, ex.segment, segs))?;

        out.push(PulseCurrentSourceConstraint {
            seg_index,
            source_current: Complex64::new(ex.voltage_real, ex.voltage_imag),
            original_row: Vec::new(),
        });
    }

    Ok(out)
}

/// Dormant — see [`PulseCurrentSourceConstraint`].
pub(super) fn apply_pulse_current_source_constraints(
    z_mat: &mut ZMatrix,
    rhs: &mut [Complex64],
    constraints: &mut [PulseCurrentSourceConstraint],
) {
    for constraint in constraints {
        constraint.original_row = (0..z_mat.n)
            .map(|col| z_mat.get(constraint.seg_index, col))
            .collect();

        let mut replacement_row = vec![Complex64::new(0.0, 0.0); z_mat.n];
        replacement_row[constraint.seg_index] = Complex64::new(1.0, 0.0);
        z_mat.replace_row(constraint.seg_index, &replacement_row);
        rhs[constraint.seg_index] = constraint.source_current;
    }
}

/// Dormant — see [`PulseCurrentSourceConstraint`].
pub(super) fn pulse_current_source_voltage(
    constraint: &PulseCurrentSourceConstraint,
    i_vec: &[Complex64],
    seg_length: f64,
    freq_hz: f64,
) -> Complex64 {
    let impressed_field: Complex64 = constraint
        .original_row
        .iter()
        .zip(i_vec.iter())
        .map(|(z, i)| *z * *i)
        .sum();
    -(impressed_field * seg_length * (C0 / freq_hz))
}

/// Expand an `NE`/`NH` observation grid into Cartesian points (PH9-CHK-004).
///
/// `coord_type = 0` is a rectangular `NX×NY×NZ` grid over `(x0,y0,z0)` with steps
/// `(dx,dy,dz)`. `coord_type = 1` is a **spherical** grid (NEC-2 `I1 = 1`; the
/// parser refuses any other value, FND-373, which nec2c read as spherical): the
/// fields are reinterpreted as `NX→R (r0=x0, Δr=dx)`, `NY→φ (φ0=y0°, Δφ=dy°)`,
/// `NZ→θ (θ0=z0°, Δθ=dz°)` with `θ` measured from `+z`, and each point maps to
/// `(r sinθ cosφ, r sinθ sinφ, r cosθ)`. The nesting (θ outer, φ middle, R inner)
/// matches nec2c's point order. The field is then evaluated at the Cartesian
/// point, so it is consistent with the rectangular path.
///
/// A count of 0 gives no points, as nec2c prints no rows for it (FND-373); the
/// parser refuses such a card, so this is the layer under it agreeing with nec2c,
/// not a second rule. (It used to read 0 as 1, `RP`'s rule, which is nec2c's for
/// `RP` only.)
#[allow(clippy::too_many_arguments)]
fn near_field_grid_points(
    coord_type: u32,
    nx: u32,
    ny: u32,
    nz: u32,
    x0: f64,
    y0: f64,
    z0: f64,
    dx: f64,
    dy: f64,
    dz: f64,
) -> Vec<nec_solver::NearFieldPoint> {
    let mut points = Vec::new();
    if coord_type == 0 {
        for ix in 0..nx {
            for iy in 0..ny {
                for iz in 0..nz {
                    points.push(nec_solver::NearFieldPoint {
                        x: x0 + ix as f64 * dx,
                        y: y0 + iy as f64 * dy,
                        z: z0 + iz as f64 * dz,
                    });
                }
            }
        }
    } else {
        // Spherical: R = nx, φ = ny, θ = nz; nec2c orders θ outer, φ mid, R inner.
        for it in 0..nz {
            let theta = (z0 + it as f64 * dz).to_radians();
            for ip in 0..ny {
                let phi = (y0 + ip as f64 * dy).to_radians();
                for ir in 0..nx {
                    let r = x0 + ir as f64 * dx;
                    points.push(nec_solver::NearFieldPoint {
                        x: r * theta.sin() * phi.cos(),
                        y: r * theta.sin() * phi.sin(),
                        z: r * theta.cos(),
                    });
                }
            }
        }
    }
    points
}

/// The observation points of the deck's `NE` cards and of its `NH` cards, each card an
/// `NX×NY×NZ` grid ([`near_field_grid_points`]).
pub(super) fn near_field_points(
    deck: &nec_model::deck::NecDeck,
) -> (
    Vec<nec_solver::NearFieldPoint>,
    Vec<nec_solver::NearFieldPoint>,
) {
    let (mut electric, mut magnetic) = (Vec::new(), Vec::new());
    for card in &deck.cards {
        match card {
            Card::Ne(c) => electric.extend(near_field_grid_points(
                c.coord_type,
                c.nx,
                c.ny,
                c.nz,
                c.x0,
                c.y0,
                c.z0,
                c.dx,
                c.dy,
                c.dz,
            )),
            Card::Nh(c) => magnetic.extend(near_field_grid_points(
                c.coord_type,
                c.nx,
                c.ny,
                c.nz,
                c.x0,
                c.y0,
                c.z0,
                c.dx,
                c.dy,
                c.dz,
            )),
            _ => {}
        }
    }
    (electric, magnetic)
}

/// PH9-CHK-004: the near electric field at every `NE` card's points, the sum of the solved
/// segment currents' fields (`nec_solver::near_e_field`).
fn build_near_field_rows(
    deck: &nec_model::deck::NecDeck,
    segs: &[Segment],
    i_vec: &[Complex64],
    freq_hz: f64,
    ground: &GroundModel,
) -> Vec<nec_report::NearFieldRow> {
    let points = near_field_points(deck).0;
    if points.is_empty() {
        return Vec::new();
    }
    nec_solver::near_e_field(segs, i_vec, freq_hz, &points, ground)
        .into_iter()
        .map(|f| nec_report::NearFieldRow {
            x: f.x,
            y: f.y,
            z: f.z,
            ex: f.e[0],
            ey: f.e[1],
            ez: f.e[2],
        })
        .collect()
}

/// PH9-CHK-004: the near magnetic field at every `NH` card's points (the magnetic companion
/// to [`build_near_field_rows`]).
fn build_near_h_field_rows(
    deck: &nec_model::deck::NecDeck,
    segs: &[Segment],
    i_vec: &[Complex64],
    freq_hz: f64,
    ground: &GroundModel,
) -> Vec<nec_report::NearHFieldRow> {
    let points = near_field_points(deck).1;
    if points.is_empty() {
        return Vec::new();
    }
    nec_solver::near_h_field(segs, i_vec, freq_hz, &points, ground)
        .into_iter()
        .map(|f| nec_report::NearHFieldRow {
            x: f.x,
            y: f.y,
            z: f.z,
            hx: f.h[0],
            hy: f.h[1],
            hz: f.h[2],
        })
        .collect()
}

/// The `PT` card's current-print control, as NEC-2 reads it (PH9-CHK-004, FND-299):
/// `I1 ≤ −1` suppresses the CURRENTS table; `I1 ≥ 0` with `I3 = 0` prints every
/// segment (nec2c sets its flag to "print all" there, whatever I1 and I2 say);
/// `I1 ≥ 0` with a range prints the segments `(I2, I3..I4)` selects — a tag's
/// segments, or absolute segment numbers when `I2` is 0 — through the one range
/// resolver (`deck_segment_in_range`, FND-282). `I1 = 1..3` select nec2c's
/// receive-pattern print formats; fnec prints the same rows in its own table and
/// the parser warns. The last `PT` card wins, as in nec2c.
///
/// The selection is made on the geometry's segments, before the rows are built:
/// a row carries only `(tag, tag_index)`, which cannot answer an absolute range.
#[derive(Debug, Clone, Copy, PartialEq)]
enum PtSelection {
    All,
    Nothing,
    Range { tag: u32, first: u32, last: u32 },
}

impl PtSelection {
    fn of(deck: &nec_model::deck::NecDeck) -> Self {
        let Some(pt) = deck.cards.iter().rev().find_map(|c| match c {
            Card::Pt(p) => Some(p),
            _ => None,
        }) else {
            return PtSelection::All;
        };
        if pt.mode <= -1 {
            return PtSelection::Nothing;
        }
        if pt.seg_first == 0 {
            return PtSelection::All;
        }
        PtSelection::Range {
            tag: pt.tag,
            first: pt.seg_first,
            last: pt.seg_last,
        }
    }

    fn prints(self, seg: &Segment) -> bool {
        match self {
            PtSelection::All => true,
            PtSelection::Nothing => false,
            PtSelection::Range { tag, first, last } => {
                nec_solver::deck_segment_in_range(seg, tag, first, last)
            }
        }
    }
}

/// PH9-CHK-005: a passive structure cannot accept negative net power, so a
/// negative `Re(Z)` on a one-source deck — or negative net input power on a
/// several-source one (FND-330) — means the reported result is unreliable.
///
/// The Hallén-basis diagnosis moved to [`nec_solver::validate::negative_resistance_warning`]
/// in FND-014 — it was private here and reachable from one call site, so the GUI,
/// the Python bindings and the worker reported a physically impossible impedance
/// with no caveat at all.
///
/// The MPIE arm deliberately stayed behind. Its message is a claim about *this
/// binary's* solver arsenal — that the MPIE has no documented negative-`R` case,
/// so one is a defect rather than a modelling limitation — not a property of the
/// deck, and `SolverMode` is CLI-private precisely because the other frontends are
/// Hallén-only. If the GUI ever gains an MPIE picker, the compiler will require
/// that decision to be made explicitly rather than a `false` silently travelling.
///
/// The negative-resistance caveat for a whole run (FND-069).
///
/// A single frequency keeps the per-point sentence, which names the segment and
/// its `Re Z`. A sweep gets ONE line: the per-point sentence embeds `Re Z`, so
/// every point's text differs and a 50-point sweep over a junctioned deck printed
/// 50 lines — the GUI and `fnec_py` aggregated through the shared producer, and
/// this frontend did not. The local and the distributed sweep both come here.
///
/// `per_point` holds each point's own sentences and `min_feed_re` its lowest
/// feedpoint resistance, both in frequency order.
pub(super) fn run_negative_resistance_warnings(
    per_point: Vec<Vec<String>>,
    min_feed_re: &[Option<f64>],
    deck: &nec_model::deck::NecDeck,
    segs: &[Segment],
    solver_mode: SolverMode,
    hallen_basis: HallenBasis,
    run_loads: nec_solver::validate::RunLoads,
) -> Vec<String> {
    if per_point.len() <= 1 {
        return per_point.into_iter().flatten().collect();
    }
    let z_res: Vec<f64> = min_feed_re.iter().filter_map(|z| *z).collect();
    match solver_ctx(solver_mode, hallen_basis) {
        Some(ctx) => nec_solver::validate::swept_negative_resistance_caveat(
            &z_res,
            deck,
            segs,
            ctx.with_loads(run_loads),
        )
        .into_iter()
        .collect(),
        None => {
            let n = z_res
                .iter()
                .filter(|z| nec_solver::validate::is_negative_resistance(**z))
                .count();
            if n == 0 {
                return Vec::new();
            }
            vec![format!(
                "{n} of {} sweep points report negative feedpoint resistance, which is \
                 physically impossible — the output of an unvalidated solver (FND-080)",
                z_res.len()
            )]
        }
    }
}

/// The Hallén basis `solver_mode` solves in, given the one the command line named:
/// the flag or the default for the Hallén solver, and the pulse basis for every
/// other one, which solves in it whatever the default is. The caveats that are the
/// pulse basis's own follow this, not the default (FND-504). The MPIE has no Hallén
/// basis and reads none; it gets the same value so that nothing here follows the
/// default by accident.
pub(crate) fn mode_basis(solver_mode: SolverMode, named: Option<HallenBasis>) -> HallenBasis {
    match solver_mode {
        SolverMode::Hallen => named.unwrap_or(nec_solver::DEFAULT_HALLEN_BASIS),
        SolverMode::Sinusoidal | SolverMode::Pulse | SolverMode::Continuity | SolverMode::Mpie => {
            nec_solver::PULSE_ROUTE_BASIS
        }
    }
}

/// Whether `--ground-solver sommerfeld` puts the surface wave into this run's solve
/// (FND-526) instead of correcting the solved impedance: the linear Hallén basis.
pub(crate) fn surface_wave_in_solve(mode: SolverMode, basis: HallenBasis) -> bool {
    matches!(mode, SolverMode::Hallen) && basis == HallenBasis::Linear
}

/// The shared validator's context for a mode; `None` for the pulse bases, whose
/// negative resistance is the expected output of an unvalidated solver and gets
/// its own wording (FND-080).
fn solver_ctx(
    solver_mode: SolverMode,
    hallen_basis: HallenBasis,
) -> Option<nec_solver::validate::SolverContext<'static>> {
    match solver_mode {
        // FND-081: sinusoidal is Hallén's matrix in a projected basis and as
        // accurate, so it takes Hallén's wording.
        SolverMode::Hallen | SolverMode::Sinusoidal => Some(
            nec_solver::validate::SolverContext::cli_hallen(hallen_basis),
        ),
        SolverMode::Mpie => Some(nec_solver::validate::SolverContext {
            kind: nec_solver::validate::SolverKind::Mpie,
            mpie_remedy: CLI_MPIE_REMEDY,
            sommerfeld_remedy: None,
            linear_remedy: None,
            loads: nec_solver::validate::RunLoads::NONE,
            hallen_basis,
            // Not read: the MPIE has the surface wave in every solve.
            ground_solver: GroundSolver::Rcm,
        }),
        SolverMode::Pulse | SolverMode::Continuity => None,
    }
}

/// Split from the emission so the mode routing is testable without a deck that
/// actually produces a negative resistance.
pub(super) fn negative_resistance_warnings(
    rows: &[FeedpointRow],
    deck: &nec_model::deck::NecDeck,
    segs: &[Segment],
    solver_mode: SolverMode,
    hallen_basis: HallenBasis,
    run_loads: nec_solver::validate::RunLoads,
) -> Vec<String> {
    // `negative_resistance_cause` takes the solver context and picks the cause
    // itself, so the GUI's MPIE runs get the same "report it as a solver defect"
    // wording. FND-081: every mode reports a violation, which is
    // physically impossible whatever produced it; the pulse bases get their own
    // wording, since for them it is the expected output of an unvalidated solver.
    let ports: Vec<nec_solver::validate::FeedPort> = rows
        .iter()
        .map(|r| nec_solver::validate::FeedPort {
            tag: r.tag,
            seg: r.seg,
            z_re: r.z_in.re,
        })
        .collect();
    let net_w = rows_net_power_w(rows);
    let ctx = match solver_ctx(solver_mode, hallen_basis) {
        Some(ctx) => ctx.with_loads(run_loads),
        None => {
            // The shared predicate (FND-330), the pulse bases' own wording.
            let lowest = ports.iter().map(|p| p.z_re).reduce(f64::min);
            if !lowest
                .is_some_and(|z| nec_solver::validate::passivity_violated(rows.len(), z, net_w))
            {
                return Vec::new();
            }
            if rows.len() > 1 {
                return vec![format!(
                    "the {} feedpoints together deliver negative power (Σ ½Re(V·I*) = {net_w:.4e} W), \
                     which is physically impossible — the output of an unvalidated solver (FND-080)",
                    rows.len()
                )];
            }
            return rows
                .iter()
                .map(|r| {
                    format!(
                        "tag {} seg {}: negative feedpoint resistance ({:.3} ohm), which is \
                         physically impossible — the output of an unvalidated solver (FND-080)",
                        r.tag, r.seg, r.z_in.re
                    )
                })
                .collect();
        }
    };
    nec_solver::validate::feed_passivity_warning(&ports, rows.len(), net_w, deck, segs, ctx)
        .into_iter()
        .collect()
}

/// `Σ ½Re(V·I*)` over a point's FEEDPOINTS rows: the net power the driven ports
/// accept, which is what passivity constrains (FND-330). Each row's `v_source` is
/// already priced through the shared drive seam.
pub(super) fn rows_net_power_w(rows: &[FeedpointRow]) -> f64 {
    rows.iter()
        .map(|r| nec_solver::accepted_power_w(r.v_source, r.current))
        .sum()
}

/// How a point's real ground was solved, or `None` without one: the `gsolver` of the `diag:`
/// line and of a JSON record, and the report's `GROUND_SOLVER`.
///
/// The MPIE fills the exact Sommerfeld kernels into its own matrix over a finite ground,
/// whatever `--ground-solver` says (FND-220).
pub(crate) fn ground_label(
    mode: SolverMode,
    ground: &GroundModel,
    outcome: SommerfeldOutcome,
) -> Option<&'static str> {
    if !matches!(ground, GroundModel::SimpleFiniteGround { .. }) {
        return None;
    }
    if mode == SolverMode::Mpie {
        return Some("mpie-exact");
    }
    Some(outcome.gsolver_label().unwrap_or("rcm"))
}

/// Whether the Sommerfeld surface-wave correction (PH9-CHK-006) actually
/// reached the reported feedpoint impedance. The distinction matters for honest
/// diagnostics: `--ground-solver sommerfeld` is silently declined for geometry the
/// correction does not cover, and a user who asked for the surface wave and did
/// not get it must be told.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum SommerfeldOutcome {
    /// Not selected, or not applicable to this solver / ground model.
    NotRequested,
    /// Selected and applied — the reported `Z` includes the surface wave.
    Applied,
    /// Selected, and in the solve itself (the linear Hallén basis, FND-526): every
    /// current, voltage and power of the point is the ground's own.
    Solved(nec_solver::surface_wave::SurfaceWaveLimits),
    /// Selected and applied, but below the height the correction is measured
    /// accurate at ([`nec_solver::sommerfeld::MEASURED_BAND_WAVELENGTHS`]): the
    /// reported `Z` includes it, with a caveat (FND-325).
    AppliedBelowMeasuredBand {
        /// The structure's lowest point, in wavelengths.
        height_wavelengths: f64,
    },
    /// Selected and applied, but too large for the current the feed carries for a
    /// first-order correction to be trusted
    /// ([`nec_solver::sommerfeld::correction_is_uncertain`]): the reported `Z`
    /// includes it, with a warning (FND-415).
    AppliedUncertain {
        /// The point's frequency, for the run's one warning.
        freq_hz: f64,
        /// The correction's size against the reflection-coefficient impedance.
        change: f64,
        /// `|I_feed| / max |I|` over the wire.
        feed_ratio: f64,
        /// The structure's lowest point in wavelengths, where that is also below
        /// the measured band ([`Self::AppliedBelowMeasuredBand`]).
        below_band: Option<f64>,
        /// Whether the MPIE takes this deck, so the remedy may name it.
        mpie_takes_deck: bool,
    },
    /// Selected over finite ground but declined by the geometry (bent or mixed
    /// wire directions); the reported `Z` is the unchanged scalar-Γ (`rcm`) value.
    Declined,
    /// Selected over a straight wire, but declined because a segment is longer
    /// than its height and the correction's reaction sum is unresolved there
    /// (FND-325); the reported `Z` is the unchanged scalar-Γ (`rcm`) value.
    DeclinedResolution {
        tag: u32,
        segment: u32,
        length: f64,
        height: f64,
        /// Whether `--solver mpie` takes the deck, so the sentence may name it.
        mpie_takes_deck: bool,
    },
    /// Selected over finite ground on a plane-wave receive deck: the correction
    /// is a feedpoint-impedance delta, and a receive solve has no feedpoint, so
    /// its currents are the reflection-coefficient result (FND-170).
    DeclinedReceive,
    /// Selected and priced, but the correction turned the passive
    /// reflection-coefficient impedance non-passive (FND-481,
    /// [`nec_solver::sommerfeld::price_correction`]); the reported `Z` is the
    /// unchanged scalar-Γ (`rcm`) value.
    DeclinedNonPhysical {
        /// The point's frequency, for a run's aggregate of its declines.
        freq_hz: f64,
        /// The reflection-coefficient impedance the row reports.
        z_rcm: Complex64,
        /// What the corrected impedance would have been.
        z_corrected: Complex64,
        /// `|I_feed| / max |I|` over the wire.
        feed_ratio: f64,
        /// Whether the MPIE takes this deck, so the remedy may name it.
        mpie_takes_deck: bool,
    },
}

impl SommerfeldOutcome {
    /// Whether the reported impedance includes the correction.
    pub(crate) fn applied(self) -> bool {
        matches!(
            self,
            Self::Applied
                | Self::Solved(_)
                | Self::AppliedBelowMeasuredBand { .. }
                | Self::AppliedUncertain { .. }
        )
    }

    /// The [`gsolver_label`](Self::gsolver_label) of a correction applied inside
    /// its measured band.
    pub(crate) const APPLIED_LABEL: &'static str = "sommerfeld-applied";

    /// The [`gsolver_label`](Self::gsolver_label) of a correction applied below
    /// the height it is measured accurate to
    /// ([`nec_solver::sommerfeld::MEASURED_BAND_WAVELENGTHS`]): the reported `Z`
    /// includes it, and its resistance reads low (FND-325, FND-497).
    pub(crate) const APPLIED_BELOW_BAND_LABEL: &'static str = "sommerfeld-applied-below-band";

    /// The [`gsolver_label`](Self::gsolver_label) of a correction applied where a
    /// first-order one is not to be trusted (FND-415).
    pub(crate) const APPLIED_UNCERTAIN_LABEL: &'static str = "sommerfeld-applied-uncertain";

    /// Whether two labels price the same ground model: any two applied ones do,
    /// whatever qualifies them; otherwise only equal ones (FND-481, FND-415).
    pub(crate) fn same_ground_model(a: Option<&str>, b: Option<&str>) -> bool {
        a == b || (a.is_some_and(Self::label_is_applied) && b.is_some_and(Self::label_is_applied))
    }

    /// Whether the low-ground caveat has nothing to add: the surface wave is in the result, or
    /// the decline's own sentence says that it is not, and what to do.
    pub(crate) fn low_ground_is_said(self) -> bool {
        self.applied() || matches!(self, Self::DeclinedResolution { .. })
    }

    /// Whether the surface wave was part of the solve (FND-526), and with it of the
    /// currents, the power and the pattern.
    pub(crate) fn in_the_solve(self) -> bool {
        matches!(self, Self::Solved(_))
    }

    /// The `diag:` line's `gsolver` value for a requested correction, or `None`
    /// where none was requested: the one spelling the `diag:` line, `fnec
    /// converge`'s comparison across meshes (FND-481) and the `--output-format
    /// json` record's `gsolver` (FND-488) read. A correction applied below its
    /// measured band is told apart from one applied inside it (FND-497).
    pub(crate) fn gsolver_label(self) -> Option<&'static str> {
        match self {
            Self::NotRequested => None,
            Self::Applied | Self::Solved(_) => Some(Self::APPLIED_LABEL),
            Self::AppliedBelowMeasuredBand { .. } => Some(Self::APPLIED_BELOW_BAND_LABEL),
            Self::AppliedUncertain { .. } => Some(Self::APPLIED_UNCERTAIN_LABEL),
            Self::Declined => Some("sommerfeld-declined"),
            Self::DeclinedResolution { .. } => Some("sommerfeld-declined-resolution"),
            Self::DeclinedReceive => Some("sommerfeld-declined-receive"),
            Self::DeclinedNonPhysical { .. } => Some("sommerfeld-declined-nonphysical"),
        }
    }

    /// Whether a [`gsolver_label`](Self::gsolver_label) value names a requested
    /// correction that was declined — the reported `Z` is the reflection-coefficient
    /// one. The value set is open: every decline, present and future, is spelled
    /// with this prefix, so a reader of the JSON record's `gsolver` (`fnec match`,
    /// FND-488) needs no list of them.
    pub(crate) fn label_is_decline(label: &str) -> bool {
        label.starts_with("sommerfeld-declined")
    }

    /// Whether a [`gsolver_label`](Self::gsolver_label) value names a correction
    /// that was applied — the reported `Z` includes it; a suffix after
    /// `sommerfeld-applied` qualifies it (FND-497). Open like
    /// [`label_is_decline`](Self::label_is_decline). It is the rule
    /// `docs/json-output-schema.md` gives a JSON reader, held against every
    /// variant by the unit test.
    pub(crate) fn label_is_applied(label: &str) -> bool {
        label.starts_with(Self::APPLIED_LABEL)
    }

    /// The outcome the verdict implies before any feed is priced: a request the
    /// verdict declines is a decline of its kind; one it admits becomes
    /// `Applied…` only once a correction comes back.
    fn of_verdict(
        verdict: nec_solver::sommerfeld::CorrectionVerdict,
        mpie_takes_deck: bool,
    ) -> Self {
        use nec_solver::sommerfeld::CorrectionVerdict as V;
        match verdict {
            V::Unresolved {
                tag,
                segment,
                length,
                height,
            } => Self::DeclinedResolution {
                tag,
                segment,
                length,
                height,
                mpie_takes_deck,
            },
            _ => Self::Declined,
        }
    }

    /// The outcome of a request in the linear basis, which has the surface wave in the
    /// solve (FND-526): `Solved`, or why the deck is solved without it. The ground beyond
    /// the arithmetic is the solve's own error.
    pub(crate) fn in_solve(
        mpie_takes_deck: bool,
        segs: &[Segment],
        ground: &GroundModel,
        freq_hz: f64,
    ) -> Self {
        use nec_solver::surface_wave::{GroundSolved, SurfaceWaveRefusal};
        let (asked, basis) = (GroundSolver::Sommerfeld, HallenBasis::Linear);
        match GroundSolved::plan(asked, basis, segs, ground, freq_hz) {
            GroundSolved::Declined(SurfaceWaveRefusal::Unresolved {
                tag,
                segment,
                length,
                height,
            }) => Self::DeclinedResolution {
                tag,
                segment,
                length,
                height,
                mpie_takes_deck,
            },
            GroundSolved::SurfaceWave(limits) => Self::Solved(limits),
            // Not reached: the caller asks over a real ground, and nothing else declines.
            GroundSolved::Declined(_) | GroundSolved::Rcm | GroundSolved::NoRealGround => {
                Self::NotRequested
            }
        }
    }
}

/// What a run whose impedance carries the surface-wave correction is told about
/// the rest of its report (FND-286, decision D1), and — when the correction ran
/// below its measured band at any point — the caveat on it (FND-325). `lowest` is
/// the lowest height in wavelengths among the caveated points.
pub(crate) fn surface_wave_applied_info(lowest: Option<f64>) -> String {
    let base = "info: --ground-solver sommerfeld: Z includes the surface-wave correction; V, I, \
                the currents and the pattern are the reflection-coefficient solve's \
                (PH9-CHK-006, FND-286)";
    match lowest {
        Some(h) => format!(
            "{base}; {}",
            nec_solver::sommerfeld::below_measured_band_caveat(h)
        ),
        None => base.to_string(),
    }
}

/// The run's surface-wave info line over its points' outcomes, or `None` where no
/// point applied the correction: said once per run, not per point.
pub(crate) fn surface_wave_info_for_run(
    outcomes: impl IntoIterator<Item = SommerfeldOutcome>,
) -> Option<String> {
    let mut any = false;
    let mut lowest: Option<f64> = None;
    for o in outcomes {
        any |= o.applied() && !matches!(o, SommerfeldOutcome::Solved(_));
        if let SommerfeldOutcome::AppliedBelowMeasuredBand { height_wavelengths }
        | SommerfeldOutcome::AppliedUncertain {
            below_band: Some(height_wavelengths),
            ..
        } = o
        {
            lowest = Some(lowest.map_or(height_wavelengths, |l| l.min(height_wavelengths)));
        }
    }
    // A run solved with the surface wave has it in every number, and the report names it.
    any.then(|| surface_wave_applied_info(lowest))
}

/// The caveats of a run solved with the surface wave where nothing confirms it, each said
/// once: the thickest wire's and the best conducting ground's.
pub(crate) fn surface_wave_limits_for_run(
    outcomes: impl IntoIterator<Item = SommerfeldOutcome>,
) -> Vec<String> {
    let mut worst = nec_solver::surface_wave::SurfaceWaveLimits::default();
    for o in outcomes {
        if let SommerfeldOutcome::Solved(limits) = o {
            if limits.thick.is_some() {
                worst.thick = limits.thick; // the same at every frequency
            }
            if limits.conductive > worst.conductive {
                worst.conductive = limits.conductive;
            }
        }
    }
    worst.caveats()
}

/// A sweep's non-physical declines (FND-481), said once for the run: the first
/// declined point's sentence, then every declined frequency. Each of those rows
/// is the reflection-coefficient impedance, and the per-point sentence does not
/// print in a sweep. `None` where no point declined so.
pub(crate) fn nonphysical_declines_for_run(
    outcomes: impl IntoIterator<Item = SommerfeldOutcome>,
) -> Option<String> {
    let mut first: Option<String> = None;
    let mut freqs: Vec<String> = Vec::new();
    for o in outcomes {
        if let SommerfeldOutcome::DeclinedNonPhysical { freq_hz, .. } = o {
            first.get_or_insert_with(|| sommerfeld_decline_warning(o).unwrap_or_default());
            freqs.push(format!("{:.6}", freq_hz / 1e6));
        }
    }
    first.map(|w| {
        format!(
            "{w} (declined at {} of the sweep's frequencies: {} MHz; those rows are the rcm \
             result)",
            freqs.len(),
            freqs.join(", ")
        )
    })
}

/// The warning on corrections applied where a first-order one is not to be
/// trusted (FND-415), said once for the run: the worst point's figures, and how
/// many points it holds for. `None` where there is none.
pub(crate) fn uncertain_corrections_for_run(
    outcomes: impl IntoIterator<Item = SommerfeldOutcome>,
    said_by: DeclineSaidBy,
) -> Option<String> {
    let mut points = 0usize;
    let mut worst: Option<(f64, String)> = None;
    for o in outcomes {
        let SommerfeldOutcome::AppliedUncertain {
            freq_hz,
            change,
            feed_ratio,
            mpie_takes_deck,
            ..
        } = o
        else {
            continue;
        };
        points += 1;
        let strain = change / (feed_ratio * feed_ratio);
        if !worst.as_ref().is_some_and(|(w, _)| *w >= strain) {
            worst = Some((
                strain,
                format!(
                    "--ground-solver sommerfeld at {:.6} MHz: the correction is {:.0} % of the \
                     impedance it corrects, and the feed carries {feed_ratio:.2}× the peak \
                     current; a first-order correction that large at such a feed may be close or \
                     many times off (FND-415). {}",
                    freq_hz / 1e6,
                    100.0 * change,
                    nonphysical_remedy(mpie_takes_deck, said_by)
                ),
            ));
        }
    }
    worst.map(|(_, w)| match points {
        1 => w,
        n => format!("{w} (the worst of {n} solved points this holds for)"),
    })
}

/// PH9-CHK-006: `--ground-solver sommerfeld` covers straight wires only, and used
/// to decline everything else in silence — leaving the user believing they had the
/// surface wave when they had the reflection-coefficient result. Say so.
fn warn_if_sommerfeld_declined(outcome: SommerfeldOutcome, segs: &[Segment], freq_hz: f64) {
    let mesh = Some((segs, freq_hz));
    if let Some(w) = sommerfeld_decline_warning_in(outcome, DeclineSaidBy::Run, mesh) {
        eprintln!("warning: {w}");
    }
}

/// The sentence a declined `--ground-solver sommerfeld` request earns, or `None`
/// where it was not declined. One copy: the main command prints it per point and
/// `fnec converge` once per run (FND-325).
pub(crate) fn sommerfeld_decline_warning(outcome: SommerfeldOutcome) -> Option<String> {
    sommerfeld_decline_warning_in(outcome, DeclineSaidBy::Run, None)
}

/// Who says a decline: its remedy differs, as `fnec converge` cannot tell its
/// own user to run `fnec converge` (FND-481).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeclineSaidBy {
    /// The main command, `fnec match`'s child and every other single run.
    Run,
    /// `fnec converge`, already a mesh study.
    Converge,
    /// `--hosts`, which has no `--solver mpie`.
    Hosts,
    /// `fnec sweep --resonance`, which has none either.
    Resonance,
}

/// [`sommerfeld_decline_warning`] in the words of `said_by`. With the mesh and the highest
/// frequency it is judged at, a decline for the mesh names the segments that would do.
pub(crate) fn sommerfeld_decline_warning_in(
    outcome: SommerfeldOutcome,
    said_by: DeclineSaidBy,
    mesh: Option<(&[Segment], f64)>,
) -> Option<String> {
    match outcome {
        SommerfeldOutcome::DeclinedReceive => Some(
            "--ground-solver sommerfeld does not cover a plane-wave receive solve; the induced currents use the \
             reflection-coefficient ground model (rcm) — the matrix's normal-incidence \
             image and the wave's own Fresnel reflection (FND-170)"
                .to_string(),
        ),
        SommerfeldOutcome::Declined => Some(
            "--ground-solver sommerfeld covers a single straight wire (collinear \
             segments, horizontal, vertical or tilted) with one feed and no TL/NT network, \
             and declined this deck (bent, mixed or parallel wires, several feeds, or a \
             network — FND-206, FND-208); the reported feedpoint impedance is the unchanged \
             reflection-coefficient (rcm) result. For the surface \
             wave on this deck use the default --hallen-basis linear (FND-526) or --solver \
             mpie, which have it in the solve"
                .to_string(),
        ),
        SommerfeldOutcome::DeclinedResolution {
            tag,
            segment,
            length,
            height,
            mpie_takes_deck,
        } => Some(nec_solver::surface_wave::declined_caveat(
            &nec_solver::surface_wave::SurfaceWaveRefusal::Unresolved {
                tag,
                segment,
                length,
                height,
            },
            mesh,
            mpie_takes_deck.then_some(match said_by {
                DeclineSaidBy::Hosts => "run it without `--hosts`, as `fnec --solver mpie`",
                DeclineSaidBy::Resonance => {
                    "solve the deck at the value found with `fnec --solver mpie`"
                }
                DeclineSaidBy::Run | DeclineSaidBy::Converge => CLI_MPIE_REMEDY,
            }),
        )),
        SommerfeldOutcome::DeclinedNonPhysical {
            freq_hz,
            z_rcm,
            z_corrected,
            feed_ratio,
            mpie_takes_deck,
        } => Some(format!(
            "--ground-solver sommerfeld declined at {:.6} MHz: the corrected feedpoint \
             impedance {} has a non-positive resistance, which a passive antenna cannot \
             have: the feed carries {feed_ratio:.2}× the peak current, where this \
             first-order correction fails; the impedance reported instead, the \
             reflection-coefficient (rcm) {}, is no better trusted there (FND-481). {}",
            freq_hz / 1e6,
            fmt_ohms(z_corrected),
            fmt_ohms(z_rcm),
            nonphysical_remedy(mpie_takes_deck, said_by)
        )),
        SommerfeldOutcome::NotRequested
        | SommerfeldOutcome::Applied
        | SommerfeldOutcome::Solved(_)
        | SommerfeldOutcome::AppliedBelowMeasuredBand { .. }
        | SommerfeldOutcome::AppliedUncertain { .. } => None,
    }
}

/// An impedance as the decline sentences print it: `R ± jX Ω`, both signs the
/// ASCII `-` the feedpoint tables and the negative-resistance warning print, so a
/// negative R and a negative X read alike (FND-481).
pub(crate) fn fmt_ohms(z: Complex64) -> String {
    format!(
        "{:.3} {} j{:.3} Ω",
        z.re,
        if z.im < 0.0 { '-' } else { '+' },
        z.im.abs()
    )
}

/// What a non-physical decline tells the user to do: the MPIE only where it takes
/// the deck — it refuses a feed at a free wire end and a current source, the
/// decks this decline also meets (FND-481, as FND-276 for the low-ground advice)
/// — and a mesh study always, since such a feed needs a fine mesh on any solver.
pub(crate) fn nonphysical_remedy(mpie_takes_deck: bool, said_by: DeclineSaidBy) -> &'static str {
    match (mpie_takes_deck, said_by) {
        // Neither `--hosts` nor the search corrects a finished solve, so neither is told this.
        (true, DeclineSaidBy::Run | DeclineSaidBy::Hosts | DeclineSaidBy::Resonance) => {
            "Re-run with `--solver mpie`, and check its mesh with `fnec converge --solver mpie`: \
             at such a feed it needs a fine one"
        }
        (false, DeclineSaidBy::Run | DeclineSaidBy::Hosts | DeclineSaidBy::Resonance) => {
            "The MPIE does not take this deck (a feed at a free wire end, or a current \
             source); check how far the impedance moves with the mesh with `fnec converge`"
        }
        (true, DeclineSaidBy::Converge) => {
            "Re-run the study with `--solver mpie`, with factors fine enough that its own \
             rows settle: at such a feed it needs a fine mesh"
        }
        (false, DeclineSaidBy::Converge) => {
            "The MPIE does not take this deck (a feed at a free wire end, or a current \
             source); re-run the study with larger `--factors` to see how far the \
             impedance moves with a finer mesh"
        }
    }
}

/// Whether this run asks for the surface-wave correction (PH9-CHK-006), and over
/// which ground: `--ground-solver sommerfeld`, a finite ground, and not the MPIE —
/// which assembles the reflected kernels into its own Z-matrix, so the delta would
/// count the surface wave twice. The one copy: the feedpoint rows apply the
/// correction on it and the NEC-2D report refuses on it (FND-286), so the two
/// cannot disagree about what was requested.
pub(super) fn sommerfeld_requested(
    solver_mode: SolverMode,
    ground_solver: GroundSolver,
    ground: &GroundModel,
) -> Option<(f64, f64)> {
    match (solver_mode, ground_solver, ground) {
        (SolverMode::Mpie, _, _) => None,
        (_, GroundSolver::Sommerfeld, GroundModel::SimpleFiniteGround { eps_r, sigma }) => {
            Some((*eps_r, *sigma))
        }
        _ => None,
    }
}

/// Whether `--ground-solver sommerfeld`, asked for on this rcm point, would add
/// a correction to be trusted: the verdict recommends it, and [`price_correction`]
/// on the same currents and rcm impedance applies it rather than declining
/// (FND-481), within what a first-order correction is good for (FND-415).
/// The low-ground advice names the correction only then, so it cannot send a
/// user to a correction that then declines — the same function, on the same
/// inputs, gives the same answer. Asked only where the low-ground caveat speaks,
/// so a run without it pays nothing.
///
/// [`price_correction`]: nec_solver::sommerfeld::price_correction
#[allow(clippy::too_many_arguments)] // cohesive feedpoint inputs; splitting would obscure
fn correction_would_apply(
    deck: &nec_model::deck::NecDeck,
    segs: &[Segment],
    i_vec: &[Complex64],
    rows: &[FeedpointRow],
    freq_hz: f64,
    ground: &GroundModel,
    negative_loads: bool,
    basis: HallenBasis,
) -> bool {
    if basis == HallenBasis::Linear {
        return nec_solver::validate::low_finite_ground_warning(segs, ground, freq_hz, false)
            .is_some()
            && nec_solver::surface_wave::surface_wave_recommendable(segs, ground, freq_hz);
    }
    let GroundModel::SimpleFiniteGround { eps_r, sigma } = *ground else {
        return false;
    };
    let [row] = rows else {
        return false;
    };
    if nec_solver::validate::low_finite_ground_warning(segs, ground, freq_hz, false).is_none()
        || !nec_solver::sommerfeld::correction_verdict(deck, segs, freq_hz).recommendable()
    {
        return false;
    }
    let Ok(driven) = nec_solver::driven_segments(deck, segs) else {
        return false;
    };
    let [feed] = driven.segments.as_slice() else {
        return false;
    };
    let midpoints: Vec<[f64; 3]> = segs.iter().map(|s| s.midpoint).collect();
    let directions: Vec<[f64; 3]> = segs.iter().map(|s| s.direction).collect();
    let lengths: Vec<f64> = segs.iter().map(|s| s.length).collect();
    let priced = nec_solver::sommerfeld::price_correction(
        &midpoints,
        &directions,
        &lengths,
        i_vec,
        feed.idx,
        freq_hz,
        eps_r,
        sigma,
        row.z_in,
        negative_loads,
    );
    match priced {
        Ok(Some(nec_solver::sommerfeld::PricedCorrection::Apply { dz, feed_ratio })) => {
            !nec_solver::sommerfeld::correction_is_uncertain(
                dz,
                row.z_in,
                feed_ratio,
                nec_solver::sommerfeld::FeedPlace::of(segs, feed.idx, freq_hz),
            )
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)] // cohesive feedpoint inputs; splitting would obscure
pub(super) fn build_feedpoint_rows(
    deck: &nec_model::deck::NecDeck,
    segs: &[Segment],
    v_vec: &[Complex64],
    i_vec: &[Complex64],
    pulse_current_sources: &[PulseCurrentSourceConstraint],
    solver_mode: SolverMode,
    current_source_port: Option<Complex64>,
    freq_hz: f64,
    ground: &GroundModel,
    ground_solver: GroundSolver,
    negative_loads: bool,
    in_solve: Option<SommerfeldOutcome>,
) -> Result<(Vec<FeedpointRow>, SommerfeldOutcome), String> {
    let mut rows = Vec::new();

    // PH9-CHK-006: precompute the Sommerfeld surface-wave ΔZ correction inputs once
    // (applied per feedpoint below) when the user selects the sommerfeld ground
    // solver over finite ground. This delta upgrades the *Hallén + scalar-Γ* result
    // to the Sommerfeld impedance; the MPIE path already assembles the exact
    // reflected (Sommerfeld) kernels into its Z-matrix, so applying the delta there
    // would double-count the surface wave — skip it for `--solver mpie`.
    // Nor in the linear basis, whose solve has the surface wave or was refused it
    // (FND-526): `in_solve` says which.
    let sommerfeld_ground =
        sommerfeld_requested(solver_mode, ground_solver, ground).filter(|_| in_solve.is_none());
    // The correction is a one-port quantity: ⟨J, ΔG J⟩ / I_feed² over the whole
    // structure's currents. With several feeds that charges every port with the
    // whole structure's reaction — a symmetric pair got 2(ΔZ11 ± ΔZ12), 76.29 −
    // j65.29 against nec2c's 75.01 − j30.15 (FND-206) — and with a TL/NT network
    // the feed current carries the network branch, which is not antenna current
    // (FND-208). Both decline, and say so, rather than correct wrongly. The test is
    // the one the low-ground caveat names the remedy on, so the two cannot drift
    // (FND-217); the geometry half is also what `ground_z_correction` checks.
    // FND-325: and every segment no longer than its height, below which the
    // reaction sum is unresolved; below 0.01 λ it applies with a caveat.
    let verdict =
        sommerfeld_ground.map(|_| nec_solver::sommerfeld::correction_verdict(deck, segs, freq_hz));
    let sommerfeld_applicable =
        verdict.is_some_and(nec_solver::sommerfeld::CorrectionVerdict::applies);
    // Upgraded to `Applied…` only if a correction actually comes back.
    let mut sommerfeld_outcome = verdict
        .map_or(in_solve.unwrap_or(SommerfeldOutcome::NotRequested), |v| {
            SommerfeldOutcome::of_verdict(v, nec_solver::validate::mpie_compatible_deck(deck))
        });
    let midpoints: Vec<[f64; 3]> = segs.iter().map(|s| s.midpoint).collect();
    let directions: Vec<[f64; 3]> = segs.iter().map(|s| s.direction).collect();
    let lengths: Vec<f64> = segs.iter().map(|s| s.length).collect();

    // One row per driven segment, through the owner of "what drives a segment"
    // (FND-305): two `EX` cards on one segment are one feed point, driven as NEC-2
    // drives it, and the overridden card has no row — its nec2c row is a voltage
    // over a current that card never drove. Plane waves are excluded — their
    // tag/segment fields carry NTHETA/NPHI, not a driven segment — while current
    // sources ARE feedpoints here: the CLI prices one from the solved port voltage,
    // corpus-pinned under PH8-CHK-001 (`dipole-ex4-freesp-51seg`).
    // One walk and one pricing for every frontend (`nec_solver::price_feedpoints`):
    // the drive through the shared voltage seam (the GUI lost 5.78 dB on every
    // current-source deck over lossy ground when a second copy of it skipped the
    // port voltage, FND-114), and a zero current has no impedance — printing the
    // source voltage instead reported a different quantity in the units of the one
    // asked for (FND-050/058). The error names the RESOLVED segment (FND-282).
    //
    // The fallback is the dormant pulse path, kept rather than deleted: it is
    // reached only for a current source with no solved port voltage, and EX 4 with
    // any non-Hallén solver is refused at function entry, corpus-pinned (FND-130).
    let priced =
        nec_solver::price_feedpoints(deck, segs, v_vec, i_vec, current_source_port, |d| {
            let len = segs[d.idx].length;
            Some(if matches!(solver_mode, SolverMode::Pulse) {
                pulse_current_sources
                    .iter()
                    .find(|constraint| constraint.seg_index == d.idx)
                    .map(|constraint| pulse_current_source_voltage(constraint, i_vec, len, freq_hz))
                    .unwrap_or(v_vec[d.idx] * len)
            } else {
                v_vec[d.idx] * len
            })
        })?;
    for feed in priced.iter() {
        let idx = feed.idx;
        let (v_source, current, mut z_in) = (feed.v, feed.current, feed.z);

        // PH9-CHK-006: add the Sommerfeld surface-wave correction to the near-ground
        // feedpoint impedance for any straight wire — horizontal, vertical, or tilted
        // (bent / mixed geometry is declined and keeps the scalar-Γ result).
        if let Some((eps_r, sigma)) = sommerfeld_ground.filter(|_| sommerfeld_applicable) {
            // FND-416: a non-finite correction is refused, never folded into the
            // decline below (which keeps the reflection-coefficient Z) and never
            // printed: it printed `NaN NaN`, exit 0, as a corrected impedance.
            // FND-481: priced with the post-solve guard, which declines a
            // correction that makes the passive rcm impedance non-passive.
            let correction = nec_solver::sommerfeld::price_correction(
                &midpoints,
                &directions,
                &lengths,
                i_vec,
                idx,
                freq_hz,
                eps_r,
                sigma,
                z_in,
                negative_loads,
            )
            .map_err(|e| {
                let rcm = if z_in.is_finite() {
                    ", or re-run with `--ground-solver rcm` (the \
                     reflection-coefficient impedance is finite here)"
                } else {
                    ""
                };
                format!(
                    "--ground-solver sommerfeld: tag {} segment {}: {e}{rcm}",
                    feed.tag, feed.seg
                )
            })?;
            match correction {
                Some(nec_solver::sommerfeld::PricedCorrection::Apply { dz, feed_ratio }) => {
                    let below_band = match verdict {
                        Some(
                            nec_solver::sommerfeld::CorrectionVerdict::AppliesBelowMeasuredBand {
                                height_wavelengths,
                            },
                        ) => Some(height_wavelengths),
                        _ => None,
                    };
                    sommerfeld_outcome = if nec_solver::sommerfeld::correction_is_uncertain(
                        dz,
                        z_in,
                        feed_ratio,
                        nec_solver::sommerfeld::FeedPlace::of(segs, idx, freq_hz),
                    ) {
                        SommerfeldOutcome::AppliedUncertain {
                            freq_hz,
                            change: dz.norm() / z_in.norm(),
                            feed_ratio,
                            below_band,
                            mpie_takes_deck: nec_solver::validate::mpie_compatible_deck(deck),
                        }
                    } else if let Some(height_wavelengths) = below_band {
                        SommerfeldOutcome::AppliedBelowMeasuredBand { height_wavelengths }
                    } else {
                        SommerfeldOutcome::Applied
                    };
                    z_in += dz;
                }
                Some(nec_solver::sommerfeld::PricedCorrection::DeclineNonPhysical {
                    z_corrected,
                    feed_ratio,
                }) => {
                    sommerfeld_outcome = SommerfeldOutcome::DeclinedNonPhysical {
                        freq_hz,
                        z_rcm: z_in,
                        z_corrected,
                        feed_ratio,
                        mpie_takes_deck: nec_solver::validate::mpie_compatible_deck(deck),
                    };
                }
                None => {}
            }
        }

        // FND-429: the priced `Z` is finite (`feedpoint_impedance`); the sum with
        // the correction is asked the same question, so nothing added after the
        // pricing can print a non-finite impedance.
        let z_in =
            nec_solver::finite_impedance(z_in, feed.tag, feed.seg).map_err(|e| e.to_string())?;
        rows.push(FeedpointRow {
            tag: feed.tag,
            seg: feed.seg,
            v_source,
            current,
            z_in,
        });
    }

    // A deck with no feedpoint never asked the correction anything. A plane-wave
    // receive deck over finite ground did get a ground — without the surface wave
    // the user asked for — so it is a decline of its own kind and says so.
    if rows.is_empty() && sommerfeld_outcome == SommerfeldOutcome::Declined {
        sommerfeld_outcome = if deck_has_plane_wave(deck) {
            SommerfeldOutcome::DeclinedReceive
        } else {
            SommerfeldOutcome::NotRequested
        };
    }

    Ok((rows, sommerfeld_outcome))
}

/// Each feedpoint row's absolute segment number, in [`build_feedpoint_rows`]'s
/// order: [`nec_solver::driven_segments`], the same walk the rows take, so the
/// two zip one to one.
pub(super) fn feedpoint_abs_segments(
    deck: &nec_model::deck::NecDeck,
    segs: &[Segment],
) -> Vec<usize> {
    nec_solver::driven_segments(deck, segs)
        .map(|d| d.iter().map(|s| segs[s.idx].abs_index as usize).collect())
        .unwrap_or_default()
}

pub(super) fn build_source_rows(deck: &nec_model::deck::NecDeck) -> Vec<SourceRow> {
    deck.cards
        .iter()
        .filter_map(|card| {
            let Card::Ex(ex) = card else { return None };
            Some(SourceRow {
                excitation_type: ex.excitation_type,
                tag: ex.tag,
                seg: ex.segment,
                i4: ex.i4,
                voltage_real: ex.voltage_real,
                voltage_imag: ex.voltage_imag,
            })
        })
        .collect()
}

pub(super) fn build_load_rows(deck: &nec_model::deck::NecDeck) -> Vec<LoadRow> {
    deck.cards
        .iter()
        .filter_map(|card| {
            let Card::Ld(ld) = card else { return None };
            Some(LoadRow {
                load_type: ld.load_type,
                tag: ld.tag,
                seg_first: ld.seg_first,
                seg_last: ld.seg_last,
                f1: ld.f1,
                f2: ld.f2,
                f3: ld.f3,
            })
        })
        .collect()
}

/// The frequencies this deck will be solved at.
///
/// Delegates: the expansion lives in `nec_solver::frequency`, which the GUI, the
/// bindings and the validator also use. This function read only the **first**
/// `FR` card and treated an unrecognised `step_type` as "the start frequency
/// alone"; `nec2c` takes the **last** card and treats it as linear, so both were
/// wrong and differently wrong from `fnec_py` (FND-057).
pub(super) fn frequencies_from_fr(deck: &nec_model::deck::NecDeck) -> Vec<f64> {
    nec_solver::frequencies_hz(deck)
}

/// What a probe solves with, and the words its refusals and caveats use: each
/// frontend reaches the MPIE in its own way (FND-218, FND-271), and the
/// no-frequency refusal names a remedy the route can take (FND-070).
pub(crate) struct ProbeConfig<'a> {
    pub(crate) solver_mode: SolverMode,
    /// The basis `solver_mode` solves in ([`mode_basis`]), which its caveats
    /// follow too; [`nec_solver::DEFAULT_HALLEN_BASIS`] for a route that runs the
    /// Hallén solver only and takes no flag (FND-504).
    pub(crate) hallen_basis: HallenBasis,
    pub(crate) ground_solver: GroundSolver,
    pub(crate) execution_mode: ExecutionMode,
    /// Joined on a refusal of the geometry the MPIE would solve.
    pub(crate) refusal_mpie_remedy: &'a str,
    /// The geometry caveats' remedies, when the probe prints them.
    pub(crate) remedies: nec_solver::validate::Remedies<'a>,
    /// Appended to the refusal of a deck with no frequency.
    pub(crate) no_frequency_remedy: &'a str,
    /// Put before every stderr line the probe prints: empty for a route with one
    /// deck, `mesh 3x: ` for `fnec converge`, whose caveats are each mesh's own.
    pub(crate) stderr_prefix: &'a str,
}

/// Which of the deck's `FR` frequencies a probe solves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProbeFrequencies {
    /// Every frequency, in `FR` order (`fnec converge`).
    All,
    /// A resonance search's probe: one frequency and one feedpoint. The search
    /// tunes one port's reactance at one frequency, so a deck whose `FR` card asks
    /// for more points (FND-417), or that drives more than one segment (FND-427),
    /// is refused rather than answered for the first of them.
    Single,
}

/// One solved frequency of a probe: its feedpoint rows, every source in the
/// report's order, and its `diag:` line (whose `route=` names the basis solved).
pub(crate) struct ProbePoint {
    pub(crate) freq_hz: f64,
    pub(crate) feedpoints: Vec<nec_report::FeedpointRow>,
    pub(crate) diag_line: String,
    /// What became of a `--ground-solver sommerfeld` request here; the caller
    /// prints its decline, once (FND-325).
    pub(crate) sommerfeld_outcome: SommerfeldOutcome,
    /// [`ground_label`] of the point.
    pub(crate) ground: Option<&'static str>,
    /// See [`FrequencySolveResult::sommerfeld_would_apply`].
    pub(crate) sommerfeld_would_apply: bool,
    /// The Hallén basis the point answered in, confirmed (FND-504); `None` for a
    /// solver with no Hallén basis. `fnec converge` prints it, never the flag.
    pub(crate) hallen_basis: Option<ConfirmedBasis>,
}

/// Solve a parsed deck for its feedpoints, as a helper route does: the geometry,
/// every refusal the main command makes (`pre_solve_error`, FND-173), the
/// excitation, the geometry caveats when `print_caveats` (once per deck, in the
/// caller's words — not once per probe, FND-218), then one
/// [`solve_frequency_point`] per frequency, each point's negative-resistance
/// sentences printed as its own. `sweep --resonance` and `fnec converge` run on
/// this; a route with its own copy of the sequence is how FND-173 happened.
pub(crate) fn probe_feedpoints(
    deck: &nec_model::deck::NecDeck,
    cfg: &ProbeConfig<'_>,
    which: ProbeFrequencies,
    print_caveats: bool,
) -> Result<Vec<ProbePoint>, String> {
    let segs = cfg
        .solver_mode
        .geometry(deck, cfg.hallen_basis, &[])
        .map_err(|e| e.with_mpie_remedy(cfg.refusal_mpie_remedy))?;
    let ground = nec_solver::ground_model_from_deck(deck);
    if let Some(err) = nec_solver::validate::pre_solve_error(deck, &segs, &ground) {
        return Err(err);
    }
    let v_vec = nec_solver::build_excitation(deck, &segs).map_err(|e| e.to_string())?;
    let wire_endpoints = nec_solver::wire_endpoints_from_segs(&segs);
    let per_wire_basis_feasible = wire_endpoints.iter().all(|&(first, last)| last > first);

    let freqs = frequencies_from_fr(deck);
    if freqs.is_empty() {
        return Err(
            nec_solver::validate::no_frequency_error(&freqs, cfg.no_frequency_remedy)
                .unwrap_or_else(|| "probe: no frequency".to_string()),
        );
    }
    // After `pre_solve_error`, so an unusable frequency keeps its own sentence,
    // and before any caveat, so a refused run prints none.
    if which == ProbeFrequencies::Single {
        if let Some(err) = nec_solver::validate::single_frequency_error(deck, "a resonance search")
        {
            return Err(err);
        }
        // FND-427: the search tunes one port. The count is the report's own (one
        // per driven segment, FND-305), the one `--hosts` refuses with (FND-304).
        // A mix of drive kinds, or two current sources, was refused above by its
        // own sentence in `pre_solve_error`.
        if let Some(n) = nec_solver::more_than_one_feedpoint(deck, &segs) {
            return Err(format!(
                "EX: a resonance search tunes one feedpoint's reactance, and this deck has \
                 {n} feedpoints; the search would tune the first, with the others still \
                 driving the antenna. Drive one segment in the template"
            ));
        }
    }

    // `fnec converge`'s low-ground caveat, printed after the mesh is solved, with
    // the correction named only where it applies at every solved frequency: the
    // geometric verdict alone sent an end-fed λ/2 to a correction that declined
    // on the coarse mesh (FND-481). `Some(remedies)` holds the caveat back.
    // With the surface wave in the solve, or declined for the mesh, the caller says so.
    let low_ground_said = surface_wave_in_solve(cfg.solver_mode, cfg.hallen_basis)
        && sommerfeld_requested(cfg.solver_mode, cfg.ground_solver, &ground).is_some();
    let low_ground_after_solve = (print_caveats
        && !low_ground_said
        && which == ProbeFrequencies::All
        && !matches!(cfg.solver_mode, SolverMode::Mpie)
        && nec_solver::validate::low_ground_caveat_swept(
            deck,
            &segs,
            &ground,
            &freqs,
            false,
            cfg.remedies,
            cfg.hallen_basis,
        )
        .is_some())
    .then_some(cfg.remedies);
    // The Hallén caveats describe the Hallén geometry; the MPIE solves what they
    // warn of, as `solve_frequency_point` itself skips them there.
    if print_caveats && !matches!(cfg.solver_mode, SolverMode::Mpie) {
        let shown = match which {
            // A probe solves without Laplace loads (below), so its caveats see none.
            ProbeFrequencies::Single => nec_solver::validate::hallen_geometry_caveats(
                deck,
                &segs,
                &[],
                &ground,
                freqs[0],
                low_ground_said,
                cfg.remedies,
                cfg.hallen_basis,
            ),
            // The low-ground caveat is the list's last, and waits for the solve:
            // whether it may name the correction is priced on the solved
            // currents (FND-481), and the probe has none yet.
            ProbeFrequencies::All => {
                let mut all = nec_solver::validate::hallen_geometry_caveats_swept(
                    deck,
                    &segs,
                    &[],
                    &ground,
                    &freqs,
                    low_ground_said,
                    cfg.remedies,
                    cfg.hallen_basis,
                );
                if low_ground_after_solve.is_some() {
                    all.pop();
                }
                all
            }
        };
        for w in shown {
            eprintln!("{}warning: {w}", cfg.stderr_prefix);
        }
    }
    // What holds whatever the solver is printed on every solver (FND-341): the
    // list sat inside the Hallén-only arm above, so `converge --solver mpie` dropped
    // the close-parallel and overridden-source warnings the main command prints
    // unconditionally (`main.rs`, beside `solver_neutral_warnings`). The list holds
    // the deck's `FR` caveats too (a probe solves the deck's own `FR`): the probe
    // never printed them while they were a second list (FND-390).
    if print_caveats {
        for w in nec_solver::validate::solver_neutral_warnings(
            deck,
            &segs,
            nec_solver::validate::RunFrequencies::Deck,
        ) {
            eprintln!("{}warning: {w}", cfg.stderr_prefix);
        }
    }

    // `FNEC_HALLEN_REL_RESIDUAL_CAVEAT` or the default; refused here, before any
    // solve, as the main command refuses it.
    let threshold = nec_solver::validate::residual_caveat_threshold()?;
    let mut worst_rel: Option<f64> = None;
    let mut worst_pivot: Option<PivotRatio> = None;
    let mut points = Vec::with_capacity(freqs.len());
    let freqs_all = freqs.clone();
    for freq_hz in freqs {
        let solved = solve_frequency_point(
            deck,
            &segs,
            &wire_endpoints,
            per_wire_basis_feasible,
            &v_vec,
            &ground,
            &[],
            cfg.solver_mode,
            PulseRhsMode::Nec2,
            cfg.execution_mode,
            SINUSOIDAL_REL_RESIDUAL_MAX_DEFAULT,
            freq_hz,
            cfg.ground_solver,
            &[], // Laplace loads apply to the main command's solve path only.
            GeometryCaveats::ShownByCaller,
            // A probe prints an impedance, so it builds no table (FND-359).
            PointTables::FeedpointsOnly,
            PatternFields::GainsOnly,
            // A probe has no automatic pick and no lane: the device is asked for
            // only by a typed `--exec gpu`. Its frequencies solve one at a time,
            // each its own point, so its crossover is the single point's.
            RunDevice {
                origin: DeviceOrigin::ExplicitGpu,
                sweep: false,
            },
            cfg.hallen_basis,
        )?;
        // A probe is not a sweep point: each one still says so itself, as
        // before the sweep caveat was aggregated (FND-069).
        for w in &solved.negative_r {
            eprintln!("{}warning: {w}", cfg.stderr_prefix);
        }
        worst_rel = nec_solver::validate::worst_residual(worst_rel, solved.hallen_rel_res);
        worst_pivot =
            nec_solver::validate::worst_pivot_ratio(worst_pivot, solved.hallen_pivot_ratio);
        let feedpoints = match solved.report {
            PointOutput::Tables(point) => point.rows.clone(),
            PointOutput::Text(_) => {
                return Err("probe: a local solve carries no tables".to_string());
            }
        };
        points.push(ProbePoint {
            freq_hz,
            feedpoints,
            diag_line: solved.diag_line,
            sommerfeld_outcome: solved.sommerfeld_outcome,
            ground: ground_label(cfg.solver_mode, &ground, solved.sommerfeld_outcome),
            sommerfeld_would_apply: solved.sommerfeld_would_apply,
            hallen_basis: solved.hallen_basis,
        });
    }
    if let Some(remedies) = low_ground_after_solve {
        let applies = points.iter().all(|p| p.sommerfeld_would_apply);
        if let Some(w) = nec_solver::validate::low_ground_caveat_swept(
            deck,
            &segs,
            &ground,
            &freqs_all,
            false,
            nec_solver::validate::Remedies {
                sommerfeld: remedies.sommerfeld.filter(|_| applies),
                ..remedies
            },
            cfg.hallen_basis,
        ) {
            eprintln!("{}warning: {w}", cfg.stderr_prefix);
        }
    }
    // Once per probe, at its worst point, as the main command does per run (FND-302).
    for w in nec_solver::validate::solved_system_caveats(worst_rel, threshold, worst_pivot) {
        eprintln!("{}warning: {w}", cfg.stderr_prefix);
    }
    Ok(points)
}

/// What the GPU-resident solve needs at one frequency point, built once the
/// point is known to be one the device takes.
struct GpuResidentPlan {
    hallen_rhs: nec_solver::HallenRhs,
    merged_endpoints: Vec<(usize, usize)>,
    junctions: Vec<(usize, usize, f64)>,
}

/// Whether the GPU-resident Hallén fill+solve (PH7-CHK-003) takes this point,
/// decided once and before the matrix is filled, so the fill and the solve
/// cannot disagree about it (FND-293): `--exec gpu`, the Hallén basis,
/// [`nec_solver::gpu_resident_decline`] (class, stamps, Laplace loads), at least
/// `nec_accel::MIN_GPU_RESIDENT_SEGS` segments, and an excitation outside the
/// homogeneous span (FND-227). Every condition but the adapter: a device that is
/// missing or fails declines at run time, and says so on stderr.
#[allow(clippy::too_many_arguments)]
fn gpu_resident_plan(
    deck: &nec_model::deck::NecDeck,
    segs: &[Segment],
    ground: &GroundModel,
    laplace_loads: &[nec_solver::LaplaceLoad],
    solver_mode: SolverMode,
    execution_mode: ExecutionMode,
    freq_hz: f64,
    hallen_basis: HallenBasis,
) -> Result<Option<GpuResidentPlan>, String> {
    if execution_mode != ExecutionMode::Gpu
        || !matches!(solver_mode, SolverMode::Hallen)
        || segs.len() < nec_accel::MIN_GPU_RESIDENT_SEGS
        || nec_solver::gpu_resident_decline(
            deck,
            segs,
            ground,
            &[freq_hz],
            laplace_loads,
            hallen_basis,
        )
        .is_some()
    {
        return Ok(None);
    }
    let hallen_rhs = build_hallen_rhs(deck, segs, freq_hz).map_err(|e| e.to_string())?;
    let (merged_endpoints, junctions) = nec_solver::merged_grouping(segs);
    // An excitation the homogeneous constants absorb whole (FND-227): the CPU
    // solve refuses it and says why.
    if nec_solver::merged_excitation_in_homogeneous_span(
        &hallen_rhs.rhs,
        &hallen_rhs.cos_vec,
        &hallen_rhs.sin_vec,
        &merged_endpoints,
        &junctions,
    ) {
        return Ok(None);
    }
    Ok(Some(GpuResidentPlan {
        hallen_rhs,
        merged_endpoints,
        junctions,
    }))
}

/// Run the GPU-resident Hallén fill+solve on a point [`gpu_resident_plan`]
/// accepted. Returns `None` (the caller uses the routed CPU solve) when no wgpu
/// adapter is available or the device declines; each decline has said why.
fn maybe_gpu_resident_hallen(
    segs: &[Segment],
    plan: &GpuResidentPlan,
    freq_hz: f64,
    run: RunDevice,
) -> Option<nec_solver::HallenSolution> {
    let GpuResidentPlan {
        hallen_rhs,
        merged_endpoints: wire_endpoints,
        junctions,
    } = plan;
    let z_inputs: Vec<nec_accel::ZSegmentInput> = segs
        .iter()
        .map(|s| nec_accel::ZSegmentInput {
            midpoint: s.midpoint,
            direction: s.direction,
            length: s.length,
            radius: s.radius,
        })
        .collect();

    // Said here, where the path is actually taken, and only below the crossover.
    crate::warnings::warn_gpu_resident_solve_is_slower(run, segs.len());

    let x = pollster::block_on(nec_accel::solve_hallen_gpu_resident(
        &z_inputs,
        &hallen_rhs.rhs,
        &hallen_rhs.cos_vec,
        &hallen_rhs.sin_vec,
        wire_endpoints,
        &nec_solver::sin_eligible(wire_endpoints, junctions),
        &nec_solver::hallen_constraint_rows(
            wire_endpoints,
            junctions,
            &segs.iter().map(|s| s.length).collect::<Vec<_>>(),
        ),
        freq_hz,
    ))
    // Every decline has already said why on stderr; the caller falls back.
    .ok()?;

    let n = segs.len();
    if x.len() < n {
        return None;
    }
    let currents = x[..n].to_vec();
    let c_hom_per_wire = x[n..].to_vec();
    let c_hom = c_hom_per_wire
        .first()
        .copied()
        .unwrap_or(Complex64::new(0.0, 0.0));
    Some(nec_solver::HallenSolution {
        currents,
        c_hom_per_wire,
        c_hom,
        pivot_ratio: None,
    })
}

/// One point's radiation pattern, where it ran, and its gain correction.
struct PointPattern {
    rows: Vec<PatternRow>,
    /// Whether the device's pattern was printed (FND-205's decision record).
    on_device: bool,
    /// The dB to add to every gain of a card that asks for power gain; `None`
    /// when there is no pattern or no input power to price it by.
    delta_db: Option<f64>,
    /// What the average power gain takes beside it ([`PatternInput::average_gain_shift_db`]).
    average_shift_db: f64,
}

/// The pattern rows of one point and its gain correction, from ONE power integral
/// (FND-412).
///
/// The pattern's normalisation and the correction's efficiency are the same sphere
/// integral. Each point used to compute it twice on the CPU route (in
/// `compute_radiation_pattern` and in `gain_correction_db`), and on the device
/// route once for the kernel's normalisation, again in the f64 spot check's CPU
/// rows (which run even when the device's pattern is printed), and again for the
/// correction. Here it is computed once, before the route splits, and every
/// consumer is handed it. `device(k, total)` runs the device's kernel with the far
/// field's wavenumber and that integral; it is called only when `gpu_pattern`.
#[allow(clippy::too_many_arguments)]
fn point_pattern(
    input: &PatternInput,
    freq_hz: f64,
    ground: &GroundModel,
    pattern_points: &[FarFieldPoint],
    gpu_pattern: bool,
    device_origin: DeviceOrigin,
    input_power: f64,
    device: impl FnOnce(
        f64,
        f64,
    ) -> Result<
        Vec<nec_accel::wgpu_device::RpGpuResult>,
        nec_accel::wgpu_device::RpDeclined,
    >,
) -> Result<PointPattern, String> {
    if pattern_points.is_empty() {
        return Ok(PointPattern {
            rows: Vec::new(),
            on_device: false,
            delta_db: None,
            average_shift_db: 0.0,
        });
    }
    let (segs, i_vec) = (&input.segs[..], &input.currents[..]);
    let total = nec_solver::integrate_power(segs, i_vec, freq_hz, ground);
    let delta_db = input.gain_correction_db(total, freq_hz, input_power);
    let average_shift_db = input.average_gain_shift_db(total, freq_hz, input_power);
    let on_cpu = |pts: &[FarFieldPoint]| -> Vec<PatternRow> {
        nec_solver::compute_radiation_pattern_with_total(segs, i_vec, freq_hz, pts, ground, total)
            .iter()
            .map(pattern_row)
            .collect()
    };
    if !gpu_pattern {
        return Ok(PointPattern {
            rows: on_cpu(pattern_points),
            on_device: false,
            delta_db,
            average_shift_db,
        });
    }
    let k = nec_solver::farfield_wavenumber(freq_hz);
    // The device's pattern is f32; a few of its directions are recomputed in
    // f64 and compared before it is printed, and its absence says which way it
    // failed (FND-346). Those f64 rows, and a fallback's, reuse the integral.
    let bound_db = crate::device_pattern::device_pattern_max_db()?;
    let (rows, on_device) = crate::device_pattern::device_pattern_or_cpu(
        device_origin,
        pattern_points,
        bound_db,
        || device(k, total),
        on_cpu,
    );
    Ok(PointPattern {
        rows,
        on_device,
        delta_db,
        average_shift_db,
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn solve_frequency_point(
    deck: &nec_model::deck::NecDeck,
    segs: &[Segment],
    wire_endpoints: &[(usize, usize)],
    per_wire_basis_feasible: bool,
    v_vec: &[Complex64],
    ground: &GroundModel,
    pattern_points: &[FarFieldPoint],
    solver_mode: SolverMode,
    pulse_rhs_mode: PulseRhsMode,
    execution_mode: ExecutionMode,
    sin_fallback_rel_max: f64,
    freq_hz: f64,
    ground_solver: GroundSolver,
    laplace_loads: &[nec_solver::LaplaceLoad],
    geometry_caveats: GeometryCaveats,
    tables: PointTables,
    pattern_fields: PatternFields,
    device: RunDevice,
    hallen_basis: HallenBasis,
) -> Result<FrequencySolveResult, String> {
    let device_origin = device.origin;
    // A feedpoints-only point builds no pattern, whatever the caller holds.
    let pattern_points: &[FarFieldPoint] = match tables {
        PointTables::All => pattern_points,
        PointTables::FeedpointsOnly => &[],
    };
    // Incident plane waves and current sources are solved on the Hallén path
    // only (crate::planewave / solve_hallen_current_source).
    if deck_has_plane_wave(deck) && !matches!(solver_mode, SolverMode::Hallen) {
        return Err("EX: incident plane-wave excitation requires --solver hallen".to_string());
    }
    if deck_has_current_source(deck) && !matches!(solver_mode, SolverMode::Hallen) {
        return Err("EX: current-source excitation requires --solver hallen".to_string());
    }
    if matches!(solver_mode, SolverMode::Mpie) {
        // Everything the deck can carry that the MPIE cannot solve is refused by
        // `solve_mpie_session` itself, so no caller can bypass it; loads, deck and
        // `--loads-config` alike, it stamps (FND-222 lifted).
        if let Some(u) = nec_solver::mpie_unsupported(deck) {
            return Err(format!("{}: not supported with --solver mpie", u.subject()));
        }
    }

    let mut v_vec_pulse = scale_pulse_rhs(v_vec, pulse_rhs_mode, freq_hz);

    // The sinusoidal basis holds a conductor as one index range, so it solves the
    // segments in chain order and restores the currents to deck order: a collinear
    // chain was solved or refused by the order of its GW cards (FND-233). The whole
    // arm runs on `sin_segs` — assembly, load columns, route and source — because
    // each of them reads the chain off the array; permuting a finished matrix would
    // leave the load columns shaped over the unmerged wires.
    let sin_order = if matches!(solver_mode, SolverMode::Sinusoidal) {
        nec_solver::SegmentOrder::chains(segs)
    } else {
        nec_solver::SegmentOrder::default()
    };
    let sin_segs = sin_order.segments(segs);

    // Whether the device solves this point, decided before the fill: the device
    // fills the matrix (in f32) only for a point it then solves itself (FND-293).
    let resident_plan = gpu_resident_plan(
        deck,
        segs,
        ground,
        laplace_loads,
        solver_mode,
        execution_mode,
        freq_hz,
        hallen_basis,
    )?;
    // In the linear basis `--ground-solver sommerfeld` puts the surface wave into the
    // solve (FND-526); elsewhere it corrects the solved impedance.
    let in_solve = (surface_wave_in_solve(solver_mode, hallen_basis)
        && sommerfeld_requested(solver_mode, ground_solver, ground).is_some())
    .then(|| {
        SommerfeldOutcome::in_solve(
            nec_solver::validate::mpie_compatible_deck(deck),
            segs,
            ground,
            freq_hz,
        )
    });
    let mut z_mat = match solver_mode {
        // In f64 on the CPU, a resident point too. The device fills its own f32
        // matrix for its solve; this one is the problem its currents are checked
        // against (FND-307). It used to be the device's f32 fill at 128 segments
        // or more, so the residual checked the device against itself — blind to a
        // fill defect: a planted 1e-4 diagonal error read 8e-9 — and a point the
        // device declined at run time (no convergence, a lost device) was solved
        // on the CPU from that f32 matrix (FND-293's residue). The fill costs
        // 26–48 % of a resident solve that is 25–90× faster than the CPU's.
        SolverMode::Hallen => assemble_z_matrix_with_ground(segs, freq_hz, ground),
        SolverMode::Pulse | SolverMode::Continuity => assemble_pocklington_matrix(segs, freq_hz),
        SolverMode::Sinusoidal => {
            // Sinusoidal mode uses the Hallén thin-wire Z-matrix (same as Hallen),
            // not the Pocklington EFIE matrix. The accurate basis only matters for
            // the solve step, not the matrix assembly.
            assemble_z_matrix_with_ground(&sin_segs, freq_hz, ground)
        }
        // The MPIE assembles and solves its own system in the
        // i_vec step below; this Hallén Z-matrix is unused by it. Assembling it
        // keeps the downstream stamps and diagnostics well-formed (MPIE decks with
        // TL/NT are rejected before this point; loads it stamps itself).
        SolverMode::Mpie => assemble_z_matrix_with_ground(segs, freq_hz, ground),
    };

    // LD loads, TL lines and NT networks, built once through the shared seam so
    // every frontend applies the same set (FND-015). Laplace loads are composed
    // into the same diagonal: they are a CLI-only input (`--loads-config`), so they
    // are not part of the deck's own stamps.
    let mut stamps = nec_solver::build_deck_stamps(deck, segs, freq_hz);
    // For the decision record: whether the DECK's own cards load the structure,
    // read from the stamps before any Laplace load is composed in.
    let deck_loaded = stamps.diagonal.iter().any(|z| z.norm() > 0.0);
    // The run's diagonal through the one function that answers "which loads"
    // (FND-288), so the caveats and the MPIE see what this solve stamps.
    let (diagonal, laplace_warnings) =
        nec_solver::run_load_diagonal(deck, segs, freq_hz, laplace_loads);
    stamps.diagonal = diagonal;
    for warning in &stamps.warnings {
        eprintln!("warning: {warning}");
    }
    // A Laplace load that cannot be evaluated is refused, like an LD card fnec
    // cannot apply (FND-161): skipping it would solve without the load.
    if let Some(problem) = laplace_warnings.first() {
        return Err(format!("--loads-config: {problem}"));
    }
    // What the negative-resistance caveat may say about loads is a property of
    // this diagonal, not of the deck's cards (FND-209).
    let run_loads = nec_solver::validate::RunLoads::of(&stamps.diagonal);
    // Loads enter in the form the basis that runs derives for them (FND-122,
    // FND-124). Hallen: as matrix columns, stamped by the session once the route is
    // known. Sinusoidal: the same columns, since it solves the Hallen matrix in a
    // projected basis. Pulse and continuity: a diagonal of Z_p/Δl, scaled exactly
    // as the source vector is, because a load IS a source of −Z_p·I_p.
    match solver_mode {
        SolverMode::Hallen | SolverMode::Mpie => {}
        SolverMode::Sinusoidal => {
            nec_solver::stamp_hallen_load_columns(
                &mut z_mat,
                &sin_segs,
                freq_hz,
                &sin_order.apply(&stamps.diagonal),
                None,
            );
        }
        SolverMode::Pulse | SolverMode::Continuity => {
            let diagonal = nec_solver::pocklington_load_diagonal(segs, &stamps.diagonal);
            z_mat.add_to_diagonal(&scale_pulse_rhs(&diagonal, pulse_rhs_mode, freq_hz));
        }
    }
    // TL/NT networks are solved by superposition inside the Hallén session
    // (FND-123); the other bases have no such solve yet, and the old series-Z
    // stamp they used to get was inert. Refused rather than answered.
    // A wire touching PEC ground is solved by explicit images inside the Hallén
    // session (FND-082); the other bases would put a free-end row at the base and
    // answer billions of ohms. MPIE refuses ground contact itself.
    if matches!(
        solver_mode,
        SolverMode::Sinusoidal | SolverMode::Pulse | SolverMode::Continuity
    ) && matches!(ground, GroundModel::PerfectConductor)
        && nec_solver::ground_contact::touches_ground(segs)
    {
        return Err(
            "wires touching the ground are supported on --solver hallen only (FND-082)".to_string(),
        );
    }
    // The sinusoidal basis is the plain merged-conductor solve: it has no
    // conductor-path basis for a bend or split (FND-121) and no section graph for
    // a junction or loop (FND-162). It answered those decks anyway, silently — a
    // split-V 10.27 - j731.22 against Hallén's 270.43 + j443.20 and nec2c's
    // 268.56 + j452.26, a T 4.19 - j1010.07 against nec2c's 107.54 - j366.35 —
    // and its residual check could not see it (FND-203). The routing decision is
    // the Hallén session's own, so the two cannot disagree about what a deck is.
    if matches!(solver_mode, SolverMode::Sinusoidal) {
        let route = nec_solver::hallen_route(deck, &sin_segs);
        if route.paths || route.unsupported_topology {
            return Err(
                "--solver sinusoidal solves straight wires and collinear chains only; this \
                 deck has a bend, split, junction or loop, which needs the conductor-path or \
                 section-graph basis of --solver hallen (FND-203)"
                    .to_string(),
            );
        }
    }
    if stamps.has_networks && !matches!(solver_mode, SolverMode::Hallen | SolverMode::Mpie) {
        return Err(format!(
            "TL/NT networks are supported on --solver hallen only (FND-123); \
             --solver {} has no network solve",
            match solver_mode {
                SolverMode::Pulse => "pulse",
                SolverMode::Continuity => "continuity",
                _ => "sinusoidal",
            }
        ));
    }
    let mut pulse_current_sources = if matches!(solver_mode, SolverMode::Pulse) {
        collect_pulse_current_source_constraints(deck, segs)?
    } else {
        Vec::new()
    };
    if matches!(solver_mode, SolverMode::Pulse) {
        apply_pulse_current_source_constraints(
            &mut z_mat,
            &mut v_vec_pulse,
            &mut pulse_current_sources,
        );
    }
    let mut diag_spread = matrix_diagonal_spread(&z_mat);
    // `None` unless the sinusoidal basis ran: its pre-fallback residual. A 0 for
    // every other route read as a perfect sinusoidal solve that never happened, the
    // FND-306 class, so it prints `n/a` too (D8).
    let mut sin_rel_res: Option<f64> = None;
    // Set by the current-source path: the solved port voltage V (feedpoint Z=V/i0).
    let mut current_source_port: Option<Complex64> = None;
    let mut hallen_pivot_ratio: Option<PivotRatio> = None;

    // The current each source delivers where it differs from its wire current: a
    // driven segment that is also a TL/NT port feeds the network in parallel.
    let mut network_branch: Vec<(usize, Complex64)> = Vec::new();
    // Whether the device produced this point's currents. `--exec gpu` alone does
    // not say: the label read `gpu(cpu-fallback)` on every point, including the
    // ones the device solved.
    let mut ran_on_gpu = false;
    // The Hallén basis the arm that ran solved in (FND-504): the tag of the
    // matrix it solved, the device's one basis, or `None` off the Hallén family.
    let mut solved_basis: Option<HallenBasis> = None;
    let (i_vec, diag_res, diag_label) = match solver_mode {
        SolverMode::Hallen => {
            // One decision, shared with the GUI, the bindings and the worker
            // (FND-121). It used to be four arms here and nowhere else, so those
            // three answered a bent or split geometry on the plain basis while
            // this frontend used conductor paths: 264.88 + j410.86 here against
            // 9.15 - j767.60 from the worker on the same deck, both silent.
            //
            // The GPU-resident fill+solve implements exactly one class — the
            // plain delta-gap route in free space — so it asks the shared
            // predicate rather than assuming, and declines anything else —
            // decided once, in `resident_plan`, before the fill.
            let gpu_sol = resident_plan.as_ref().and_then(|plan| {
                Some((
                    maybe_gpu_resident_hallen(segs, plan, freq_hz, device)?,
                    plan,
                ))
            });

            // The device's answer, kept only if its residual against the f64
            // problem is inside the bound; otherwise the routed CPU solve below
            // answers the point, as for any other device decline (FND-307).
            let mut device: Option<(Vec<Complex64>, (f64, f64))> = None;
            if let Some((sol, plan)) = gpu_sol {
                let GpuResidentPlan {
                    hallen_rhs,
                    merged_endpoints,
                    junctions: junction_tuples,
                } = plan;
                // This arm exists because it bypasses `solve_hallen_routed`, so
                // the guard there does not reach it (FND-126).
                nec_solver::check_currents_finite(&sol.currents).map_err(|e| e.to_string())?;
                let h = nec_solver::hallen_homogeneous(
                    &hallen_rhs.cos_vec,
                    &hallen_rhs.sin_vec,
                    &sol.c_hom_per_wire,
                    merged_endpoints,
                    junction_tuples,
                );
                // Against `z_mat`, the CPU's f64 fill: the device's currents
                // checked against the problem, not against the device's own f32
                // matrix (FND-307).
                // The device solved its own fill in its one basis; the f64 check
                // is over `z_mat`, which must carry the same (FND-504).
                let res = nec_solver::ResidualInputs::plain(
                    h,
                    hallen_rhs.rhs.clone(),
                    nec_solver::PULSE_ROUTE_BASIS,
                )
                .residual(&z_mat, &sol.currents)
                .map_err(|e| e.to_string())?;
                let max = nec_solver::validate::device_residual_max()?;
                match nec_solver::validate::device_residual_decline(
                    device_origin.label(),
                    res.1,
                    max,
                ) {
                    Some(w) => eprintln!("warning: {w}"),
                    None => device = Some((sol.currents, res)),
                }
            }

            if let Some((currents, res)) = device {
                ran_on_gpu = true;
                solved_basis = Some(nec_solver::PULSE_ROUTE_BASIS);
                (
                    currents,
                    Some((res, nec_solver::validate::ResidualKind::DeviceSolveF64)),
                    "hallen",
                )
            } else {
                let loads = &stamps.diagonal;
                let (routed, _) = nec_solver::solve_hallen_over_ground(
                    deck,
                    segs,
                    &mut z_mat,
                    freq_hz,
                    loads,
                    hallen_basis,
                    ground_solver,
                )
                .map_err(|e| match e {
                    nec_solver::HallenSessionError::SurfaceWave(e) => format!(
                        "the surface wave over this ground: {e}, or re-run with \
                         `--ground-solver rcm`"
                    ),
                    e => e.to_string(),
                })?;
                solved_basis = Some(routed.basis);
                // Under `linear` the session replaced the pulse fill by the matrix it
                // solved (FND-504): the diag line describes that one.
                if z_mat.basis() != nec_solver::HallenBasis::Pulse {
                    diag_spread = matrix_diagonal_spread(&z_mat);
                }
                current_source_port = routed.port_voltage;
                hallen_pivot_ratio = routed.pivot_ratio.map(PivotRatio::Hallen);
                network_branch.clone_from(&routed.network_branch);
                // Computed by the session against the system it solved, corner term
                // included (FND-302); `None` where the route computes none, which
                // the diag line prints as `n/a`, not as a perfect 0 (FND-306).
                (
                    routed.currents,
                    routed
                        .residual
                        .map(|r| (r, nec_solver::validate::ResidualKind::HallenF64)),
                    routed.route.mode_label(),
                )
            }
        }
        SolverMode::Pulse => {
            let i = solve(&z_mat, &v_vec_pulse).map_err(|e| e.to_string())?;
            let res = residual_zi_minus_v(&z_mat, &i, &v_vec_pulse);
            (
                i,
                Some((res, nec_solver::validate::ResidualKind::Pulse)),
                "pulse",
            )
        }
        SolverMode::Continuity => {
            if !per_wire_basis_feasible {
                eprintln!(
                    "warning: continuity solver requires >=2 segments per wire; falling back to pulse"
                );
                let i = solve(&z_mat, &v_vec_pulse).map_err(|e| e.to_string())?;
                let res = residual_zi_minus_v(&z_mat, &i, &v_vec_pulse);
                (
                    i,
                    Some((res, nec_solver::validate::ResidualKind::Pulse)),
                    "continuity->pulse",
                )
            } else {
                let i = solve_with_continuity_basis_per_wire(&z_mat, &v_vec_pulse, wire_endpoints)
                    .map_err(|e| e.to_string())?;
                let (a, r) = residual_zi_minus_v(&z_mat, &i, &v_vec_pulse);
                if r <= CONTINUITY_REL_RESIDUAL_MAX {
                    (
                        i,
                        Some(((a, r), nec_solver::validate::ResidualKind::Pulse)),
                        "continuity",
                    )
                } else {
                    eprintln!(
                        "warning: continuity residual {:.3e} > {:.3e}; falling back to pulse",
                        r, CONTINUITY_REL_RESIDUAL_MAX
                    );
                    let i2 = solve(&z_mat, &v_vec_pulse).map_err(|e| e.to_string())?;
                    let res2 = residual_zi_minus_v(&z_mat, &i2, &v_vec_pulse);
                    (
                        i2,
                        Some((res2, nec_solver::validate::ResidualKind::Pulse)),
                        "continuity->pulse(residual)",
                    )
                }
            }
        }
        SolverMode::Sinusoidal => {
            let (i, res, label) = {
                // NEC2-style sinusoidal Galerkin basis on the Hallén integral equation.
                // Uses the Hallén thin-wire Z-matrix (assembled above) with piecewise-
                // sinusoidal expansion functions and pulse testing (projection).
                // Each source signed for the flipped frame (FND-249); the deck's own
                // `V` still drives the feedpoint readout, against restored currents.
                let sources: Vec<(usize, Complex64)> =
                    nec_solver::delta_gap_sources(deck, &sin_segs)
                        .map_err(|e| e.to_string())?
                        .into_iter()
                        .map(|(i, v)| (i, sin_order.flips_source(i, v)))
                        .collect();
                let hallen_rhs =
                    nec_solver::build_hallen_rhs_from_sources(&sin_segs, freq_hz, &sources);
                // The Hallén arm's grouping, not the raw wires: it decides which
                // conductors take the sin homogeneous term, and a collinear split
                // must be one conductor on every `--solver` (FND-158).
                let (sin_endpoints, junction_tuples) = nec_solver::merged_grouping(&sin_segs);
                let wire_endpoints = &sin_endpoints[..];
                // The basis needs two segments on every conductor it solves, and
                // the conductors are this merged grouping, not the deck's wires: a
                // one-segment wire inside a collinear chain is part of a longer
                // conductor. Judged per wire, that deck fell back to the
                // experimental pulse basis and answered -75.957 + j1.406 where
                // nec2c reads 78.806 + j40.991 (FND-273). Refinement, FND-203's
                // routing refusal and the ground checks leave no deck with a
                // one-segment conductor here; if one ever arrives it is a bug,
                // not the user's deck.
                if wire_endpoints.iter().any(|&(first, last)| last <= first) {
                    return Err("internal: a one-segment conductor reached the sinusoidal \
                                basis (FND-273)"
                        .to_string());
                }
                let sol = solve_hallen_sinusoidal_basis(
                    &z_mat,
                    &hallen_rhs.rhs,
                    &hallen_rhs.cos_vec,
                    &hallen_rhs.sin_vec,
                    wire_endpoints,
                    &junction_tuples,
                )
                .map_err(|e| e.to_string())?;
                let h = nec_solver::hallen_homogeneous(
                    &hallen_rhs.cos_vec,
                    &hallen_rhs.sin_vec,
                    &sol.c_hom_per_wire,
                    wire_endpoints,
                    &junction_tuples,
                );
                let (a, r) =
                    nec_solver::ResidualInputs::plain(h, hallen_rhs.rhs.clone(), z_mat.basis())
                        .residual(&z_mat, &sol.currents)
                        .map_err(|e| e.to_string())?;
                // The sinusoidal solver projects the Hallén matrix it was handed,
                // and so does its fallback below.
                solved_basis = Some(z_mat.basis());
                sin_rel_res = Some(r);
                if r <= sin_fallback_rel_max {
                    hallen_pivot_ratio = sol.pivot_ratio.map(PivotRatio::Sinusoidal);
                    (
                        sol.currents,
                        Some((
                            (a, r),
                            nec_solver::validate::ResidualKind::SinusoidalProjection,
                        )),
                        "sinusoidal",
                    )
                } else {
                    eprintln!(
                        "warning: sinusoidal residual {:.3e} > {:.3e}; falling back to hallen",
                        r, sin_fallback_rel_max
                    );
                    let hallen_sol = solve_hallen(
                        &z_mat,
                        &hallen_rhs.rhs,
                        &hallen_rhs.cos_vec,
                        &hallen_rhs.sin_vec,
                        wire_endpoints,
                        &junction_tuples,
                    )
                    .map_err(|e| e.to_string())?;
                    hallen_pivot_ratio = hallen_sol.pivot_ratio.map(PivotRatio::Hallen);
                    let h2 = nec_solver::hallen_homogeneous(
                        &hallen_rhs.cos_vec,
                        &hallen_rhs.sin_vec,
                        &hallen_sol.c_hom_per_wire,
                        wire_endpoints,
                        &junction_tuples,
                    );
                    let res2 = nec_solver::ResidualInputs::plain(
                        h2,
                        hallen_rhs.rhs.clone(),
                        z_mat.basis(),
                    )
                    .residual(&z_mat, &hallen_sol.currents)
                    .map_err(|e| e.to_string())?;
                    (
                        hallen_sol.currents,
                        Some((res2, nec_solver::validate::ResidualKind::HallenF64)),
                        "sinusoidal->hallen(residual)",
                    )
                }
            };
            (sin_order.restore_currents(&i), res, label)
        }
        SolverMode::Mpie => {
            // One mapping for every variant: the special-cased `NoVoltageSource`
            // arm existed only to preserve a byte-identical string, and it named
            // "EX type 0" where the shared message now correctly says type 0 or 5.
            let currents =
                nec_solver::solve_mpie_session(deck, segs, ground, freq_hz, laplace_loads)
                    .map_err(|e| format!("--solver mpie: {e}"))?;
            // The MPIE computes no residual: "n/a", not a perfect 0 (FND-306).
            (currents, None, "mpie")
        }
    };

    // The output-layer check (FND-504), before anything of this point is built or
    // printed: the basis solved must be the one asked for. The sinusoidal solver is
    // pinned to the pulse basis for good (`--hallen-basis` is a usage error with
    // it); the other solvers have no Hallén basis.
    let requested_basis = match solver_mode {
        SolverMode::Hallen => Some(hallen_basis),
        SolverMode::Sinusoidal => Some(nec_solver::PULSE_ROUTE_BASIS),
        SolverMode::Pulse | SolverMode::Continuity | SolverMode::Mpie => None,
    };
    let confirmed_basis = match (requested_basis, solved_basis) {
        (Some(requested), Some(solved)) => {
            Some(HallenBasis::confirm(requested, solved).map_err(|e| e.to_string())?)
        }
        (None, None) => None,
        (requested, solved) => {
            return Err(format!(
            "internal: the {} solver asked for Hallén basis {requested:?} and solved {solved:?} \
                 (FND-504)",
            solver_mode.as_flag()
        ))
        }
    };

    let mut feed_i_vec = i_vec.clone();
    for (seg, branch) in &network_branch {
        feed_i_vec[*seg] += branch;
    }
    let (rows, sommerfeld_outcome) = build_feedpoint_rows(
        deck,
        segs,
        v_vec,
        &feed_i_vec,
        &pulse_current_sources,
        solver_mode,
        current_source_port,
        freq_hz,
        ground,
        ground_solver,
        run_loads.negative,
        in_solve,
    )?;

    // PH9-CHK-005: guard the junction-fed feedpoint limitation. When the driven
    // segment sits at a wire junction the feed current splits across the joined
    // wires, so the single-segment V/I is not the true feedpoint impedance and can
    // be unphysical (e.g. negative resistance). Warn rather than report it as
    // trustworthy; accurate junction-fed impedance is PH9-CHK-002.
    // These warn about limitations of the Hallén + scalar-Γ paths — unsupported
    // topologies, junction-fed V/I inaccuracy, and the reflection-coefficient
    // near-ground impedance. The MPIE solves all three correctly (junctions/loops,
    // and the Sommerfeld surface wave in the Z-matrix), so skip them there.
    // Whether the correction, priced on this point's currents, would apply: the
    // low-ground advice names it only then, here and in a caller that shows the
    // caveats itself (FND-481).
    let sommerfeld_would_apply = !matches!(solver_mode, SolverMode::Mpie)
        && ground_solver == GroundSolver::Rcm
        && correction_would_apply(
            deck,
            segs,
            &feed_i_vec,
            &rows,
            freq_hz,
            ground,
            run_loads.negative,
            hallen_basis,
        );
    if !matches!(solver_mode, SolverMode::Mpie) {
        // Through the shared producer (FND-020), so a caveat added there reaches
        // the distributed path too instead of only this one. A request that
        // actually applied DID model the surface wave, which changes what the
        // low-ground caveat may claim.
        let shown = match geometry_caveats {
            // The run's loads, `--loads-config` included: the caveat about a load
            // beside a bend must see the load the solve stamps (FND-288).
            GeometryCaveats::PerPoint => nec_solver::validate::hallen_geometry_caveats(
                deck,
                segs,
                laplace_loads,
                ground,
                freq_hz,
                sommerfeld_outcome.low_ground_is_said(),
                nec_solver::validate::Remedies {
                    mpie: Some(CLI_MPIE_REMEDY),
                    mpie_low_ground: Some(CLI_MPIE_REMEDY),
                    // Only to a run that has not asked: one that asked and was declined
                    // already has the decline's own warning, and telling it to re-run
                    // with the flag it passed would be advice it has taken (FND-217).
                    // And only where the correction, priced on this point's currents,
                    // would apply: it sent end-fed and `EX 4` decks, which the MPIE
                    // refuses, to a correction that printed negative R (FND-481).
                    sommerfeld: sommerfeld_would_apply.then_some(CLI_SOMMERFELD_REMEDY),
                    linear: Some(cli_linear_remedy(solver_mode)),
                },
                hallen_basis,
            ),
            GeometryCaveats::ShownByCaller => Vec::new(),
        };
        for w in shown {
            eprintln!("warning: {w}");
        }
    }
    // Stays here: only this frontend can make the request that gets declined. A
    // caller that shows the caveats shows this too, once (`fnec converge`, FND-325).
    // A sweep says its non-physical declines once, naming their frequencies
    // (`nonphysical_declines_for_run`), not once per point (FND-481).
    if !matches!(solver_mode, SolverMode::Mpie)
        && geometry_caveats == GeometryCaveats::PerPoint
        && !(device.sweep
            && matches!(
                sommerfeld_outcome,
                SommerfeldOutcome::DeclinedNonPhysical { .. }
            ))
    {
        warn_if_sommerfeld_declined(sommerfeld_outcome, segs, freq_hz);
    }
    let negative_r =
        negative_resistance_warnings(&rows, deck, segs, solver_mode, hallen_basis, run_loads);
    // The resistance the sweep counter tests: the lowest port's when the point
    // violates passivity, never negative otherwise (FND-330).
    let min_feed_re = nec_solver::validate::passivity_witness_re(
        &rows.iter().map(|r| r.z_in.re).collect::<Vec<_>>(),
        rows_net_power_w(&rows),
    );

    // One row per deck segment: a refined end's flanks are not the deck's, and its
    // centre's current is the current at the deck segment's midpoint (FND-227).
    // PH9-CHK-004 / FND-299: the PT card selects the printed segments.
    let printed = PtSelection::of(deck);
    let current_table: Vec<CurrentRow> = segs
        .iter()
        .enumerate()
        .filter(|(_, seg)| seg.is_deck_segment() && printed.prints(seg))
        .map(|(idx, seg)| CurrentRow {
            tag: seg.tag as usize,
            seg: seg.tag_index as usize,
            current: i_vec[idx],
        })
        .collect();

    let source_table = build_source_rows(deck);
    let load_table = build_load_rows(deck);

    // The device's far-field kernel sums the real segments in free space: it has
    // no image and no reflected field. It ran on every `--exec gpu` deck, so over
    // GN 1 or GN 2 the pattern was the free-space one — a vertical dipole over
    // PEC −8.62 / −2.56 / +0.67 dBi at θ 20/40/60 against the CPU's −3.13 /
    // −0.26 / −15.04 (nec2c −3.13 / −0.27 / −15.04) — while the solve had
    // correctly declined the ground
    // deck to the CPU (FND-205). The deck class keys the solve; it keys the
    // pattern too.
    // A report that prints the field components (NEC-2D) takes the CPU pattern
    // too: the device kernel keeps gains only. The device may still have solved
    // the currents the CPU pattern reads (FND-357).
    let free_space = matches!(ground, GroundModel::FreeSpace);
    let gpu_pattern = execution_mode == ExecutionMode::Gpu
        && free_space
        && pattern_fields == PatternFields::GainsOnly;
    if execution_mode == ExecutionMode::Gpu && !gpu_pattern && !pattern_points.is_empty() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            if free_space {
                eprintln!(
                    "info: {}: the radiation pattern runs on the CPU (the NEC-2D report \
                     prints the field components, which the device's far-field kernel \
                     does not keep)",
                    device_origin.label()
                );
            } else {
                eprintln!(
                    "info: --exec gpu: the radiation pattern over ground runs on the CPU \
                     (the device's far-field kernel is free-space only)"
                );
            }
        });
    }
    // NEC-2's input power, for the gain correction below and the power budget.
    // The shared producer, not a second inline sum. It computed a different
    // number for a current source than this loop did, and since only the GUI
    // called it, the divergence was invisible from here (FND-114). Identical
    // arithmetic over an identical feedpoint set: `build_feedpoint_rows` has
    // already run and aborts the session on any feedpoint it cannot price, so
    // no feedpoint can reach this that the rows skipped.
    let p_in: f64 =
        nec_solver::feedpoint_input_power(deck, segs, v_vec, &feed_i_vec, current_source_port);
    // The pattern and its gain correction from one power integral (FND-412). The
    // device route hands the kernel the far field's own `k` and the integral.
    let pattern_input = if pattern_points.is_empty() {
        PatternInput::default()
    } else {
        let shape = match (solver_mode, confirmed_basis) {
            (SolverMode::Mpie, _) => CurrentShape::Sine,
            (_, Some(basis)) => CurrentShape::of_basis(basis.basis()),
            (_, None) => CurrentShape::Step,
        };
        PatternInput::of(segs, &i_vec, freq_hz, ground, shape, &stamps)
    };
    let PointPattern {
        rows: mut pattern_table,
        on_device: rp_on_device,
        delta_db: gain_delta_db,
        average_shift_db,
    } = point_pattern(
        &pattern_input,
        freq_hz,
        ground,
        pattern_points,
        gpu_pattern,
        device_origin,
        p_in,
        |k, total_radiated| {
            // Attempt wgpu RP kernel dispatch (gate G4). The GPU computes
            // radiation intensity components, not normalised gain: the CPU's
            // integral normalises them. Free space only (above).
            let gpu_segments: Vec<_> = pattern_input
                .segs
                .iter()
                .map(|seg| nec_accel::kernel_reference::GpuSegment {
                    midpoint: seg.midpoint,
                    direction: seg.direction,
                    length: seg.length,
                })
                .collect();
            let points_tuples: Vec<(f64, f64)> = pattern_points
                .iter()
                .map(|p| (p.theta_deg, p.phi_deg))
                .collect();
            pollster::block_on(nec_accel::wgpu_device::run_rp_farfield_batch_wgpu(
                &gpu_segments,
                &pattern_input.currents,
                k,
                total_radiated,
                &points_tuples,
            ))
        },
    )?;

    // NEC-2's power budget (PAR-011): the loads' dissipation from the wire
    // currents and the diagonal the solve stamped; a network's loss is not
    // separated here, so a deck with one has none.
    let power_budget = (!rows.is_empty()).then(|| nec_report::PowerBudget {
        input_w: p_in,
        structure_loss_w: nec_solver::structure_loss_w(&i_vec, &stamps.diagonal),
        network_loss_w: (!stamps.has_networks).then_some(0.0),
    });
    // PH9-CHK-003: the pattern gain is the directivity reduced by the radiation
    // efficiency η = P_radiated / P_input. compute_radiation_pattern returns
    // directivity; convert to gain here so the reported dBi matches nec2c's gain.
    // Over every ground: this was gated on a lossy finite ground, so a lossy load
    // in free space or over PEC printed its directivity as gain (FND-200).
    if !pattern_table.is_empty() {
        // Through the shared producer, so the GUI's pattern view applies the same
        // correction rather than reporting directivity as gain (FND-053).
        // An RP card whose XNDA D digit asks for directive gain keeps its rows'
        // directivity, as nec2c prints "DIRECTIVE GAINS" for it (FND-298). The
        // table holds every card's grid in deck order, as the average does below.
        if let Some(delta_db) = gain_delta_db {
            let mut offset = 0;
            for rp in deck.cards.iter().filter_map(|c| match c {
                Card::Rp(rp) => Some(rp),
                _ => None,
            }) {
                let end = (offset + (rp.n_theta * rp.n_phi) as usize).min(pattern_table.len());
                if !rp.directive_gain {
                    for row in &mut pattern_table[offset..end] {
                        for g in [
                            &mut row.gain_total_dbi,
                            &mut row.gain_theta_dbi,
                            &mut row.gain_phi_dbi,
                        ] {
                            if *g > -900.0 {
                                *g += delta_db;
                            }
                        }
                    }
                }
                offset = end;
            }
        }
    }

    // PH9-CHK-001: incident-plane-wave receive-pattern sweep (NTHETA·NPHI > 1).
    let receive_pattern_table = if deck_has_plane_wave(deck) {
        plane_wave_receive_sweep(
            deck,
            segs,
            &z_mat,
            freq_hz,
            ground,
            &stamps.diagonal,
            hallen_basis,
            // The table is of the currents above: over the same ground.
            if matches!(in_solve, Some(SommerfeldOutcome::Solved(_))) {
                ReflectedField::SurfaceWave
            } else {
                ReflectedField::ScalarImage
            },
        )?
    } else {
        Vec::new()
    };

    // PH9-CHK-004: near electric field on the NE-card grid(s), magnetic on NH.
    // (A feedpoints-only point builds neither: FND-359.)
    let (near_field_table, near_h_field_table) = match tables {
        PointTables::All => (
            build_near_field_rows(deck, segs, &i_vec, freq_hz, ground),
            build_near_h_field_rows(deck, segs, &i_vec, freq_hz, ground),
        ),
        PointTables::FeedpointsOnly => (Vec::new(), Vec::new()),
    };

    // PH9-CHK-004: average power gain (RP XNDA A-digit), by NEC-2's rule
    // (FND-262): each RP card's grid is averaged on its own rows (the table holds
    // every card's grid in deck order), and the last card asking for it is the
    // one reported.
    let avg_power_gain = {
        let mut offset = 0;
        let mut avg = None;
        for rp in deck.cards.iter().filter_map(|c| match c {
            Card::Rp(rp) => Some(rp),
            _ => None,
        }) {
            let n = (rp.n_theta * rp.n_phi) as usize;
            if rp.avg_power_gain && offset + n <= pattern_table.len() {
                let gains: Vec<f64> = pattern_table[offset..offset + n]
                    .iter()
                    .map(|r| r.gain_total_dbi)
                    .collect();
                avg = nec_solver::average_power_gain(
                    &gains,
                    rp.n_theta as usize,
                    rp.n_phi as usize,
                    rp.theta0,
                    rp.d_theta,
                    rp.d_phi,
                );
                if !rp.directive_gain {
                    avg = avg.map(|a| a * 10f64.powf(average_shift_db / 10.0));
                }
            }
            offset += n;
        }
        avg
    };

    let pattern_rows = pattern_table.len();
    let near_field_points = near_field_table.len() + near_h_field_table.len();
    let sweep_summary = rows.first().map(|row| SweepPointSummary {
        freq_mhz: freq_hz / 1e6,
        tag: row.tag,
        seg: row.seg,
        z_re: row.z_in.re,
        z_im: row.z_in.im,
        caveat: matches!(solver_mode, SolverMode::Pulse | SolverMode::Continuity)
            .then_some(crate::cli_args::UNVALIDATED_SOLVER_CAVEAT),
        feedpoints: rows
            .iter()
            .zip(feedpoint_abs_segments(deck, segs))
            .map(|(r, abs_seg)| SweepFeedpoint {
                tag: r.tag,
                seg: r.seg,
                abs_seg,
                z_re: r.z_in.re,
                z_im: r.z_in.im,
            })
            .collect(),
        gsolver: ground_label(solver_mode, ground, sommerfeld_outcome),
        hallen_basis: confirmed_basis,
    });
    let report = PointOutput::Tables(Box::new(PointReport {
        ground_solver: ground_label(solver_mode, ground, sommerfeld_outcome),
        solver_mode: diag_label.to_string(),
        pulse_rhs: pulse_rhs_mode.as_contract_str().to_string(),
        caveat: matches!(solver_mode, SolverMode::Pulse | SolverMode::Continuity)
            .then(|| crate::cli_args::UNVALIDATED_SOLVER_CAVEAT.to_string()),
        frequency_hz: freq_hz,
        rows,
        source_table,
        load_table,
        current_table,
        pattern_table,
        receive_pattern_table,
        near_field_table,
        near_h_field_table,
        normalize_pattern: deck
            .cards
            .iter()
            .any(|c| matches!(c, Card::Rp(rp) if rp.normalize)),
        avg_power_gain,
        power_budget,
        hallen_basis: confirmed_basis.map(ConfirmedBasis::label),
    }));
    let diag_line = format!(
        "diag: mode={diag_label} pulse_rhs={} exec={} freq_mhz={:.6} abs_res={} rel_res={} diag_spread={:.6e} sin_rel_res={} sin_fallback_rel_max={:.6e} {}",
        pulse_rhs_mode.as_contract_str(),
        exec_label(execution_mode, ran_on_gpu),
        freq_hz / 1e6,
        residual_field(diag_res.map(|((a, _), _)| a)),
        residual_field(diag_res.map(|((_, r), _)| r)),
        diag_spread,
        residual_field(sin_rel_res),
        sin_fallback_rel_max,
        decision_record(&DecisionInputs {
            deck,
            segs,
            solver_mode,
            ground,
            sommerfeld_outcome,
            deck_loaded,
            config_loaded: !laplace_loads.is_empty(),
            solved_on_device: ran_on_gpu,
            pattern_rows,
            pattern_on_device: rp_on_device,
            near_field_points,
            tables,
            current_basis: confirmed_basis,
        }),
    );

    let bench = BenchRecord {
        mode: diag_label.to_string(),
        pulse_rhs: pulse_rhs_mode.as_contract_str().to_string(),
        exec: exec_label(execution_mode, ran_on_gpu).to_string(),
        freq_mhz: freq_hz / 1e6,
        abs_res: diag_res.map(|((a, _), _)| a),
        rel_res: diag_res.map(|((_, r), _)| r),
        diag_spread: Some(diag_spread),
        sin_rel_res,
    };

    // Judged or not is the residual's kind, set where it was computed: a device
    // (f32) solve, the sinusoidal projection and the pulse bases are not judged
    // by the FND-302 caveat (`ResidualKind::judged_by_hallen_caveat`).
    let hallen_rel_res = diag_res
        .filter(|(_, kind)| kind.judged_by_hallen_caveat())
        .map(|((_, r), _)| r);
    Ok(FrequencySolveResult {
        hallen_rel_res,
        hallen_pivot_ratio,
        report,
        diag_line,
        bench,
        sweep_summary,
        negative_r,
        run_loads,
        min_feed_re,
        ran_on_gpu,
        sommerfeld_outcome,
        sommerfeld_would_apply,
        hallen_basis: confirmed_basis,
    })
}

/// What one run decided, for the parity sweep (`docs/dev/parity-sweep-design.md`).
///
/// The sweep compares two runs that must agree, and classifies a cell by what each
/// run DID — which route, which drive, which ground model and correction, where the
/// loads came from, and which executor produced each stage — never by the prose of
/// a warning: every `--exec gpu` run prints an `info:` line, so "a warning appeared"
/// says nothing. Read from the values the run used, not re-derived from its cards.
pub(super) struct DecisionInputs<'a> {
    pub(super) deck: &'a nec_model::deck::NecDeck,
    pub(super) segs: &'a [Segment],
    pub(super) solver_mode: SolverMode,
    pub(super) ground: &'a GroundModel,
    pub(super) sommerfeld_outcome: SommerfeldOutcome,
    pub(super) deck_loaded: bool,
    pub(super) config_loaded: bool,
    pub(super) solved_on_device: bool,
    pub(super) pattern_rows: usize,
    pub(super) pattern_on_device: bool,
    pub(super) near_field_points: usize,
    /// Which tables the point built; a table the deck asked for and the point
    /// skipped reads `skipped`, not `none` (FND-359).
    pub(super) tables: PointTables,
    /// The Hallén basis the point answered in, confirmed (FND-504): the last key,
    /// `current_basis=pulse|linear`, or `n/a` for a solver with none.
    pub(super) current_basis: Option<ConfirmedBasis>,
}

/// `key=value` fields appended to the `diag:` line; see [`DecisionInputs`].
pub(super) fn decision_record(d: &DecisionInputs<'_>) -> String {
    let route = match d.solver_mode {
        SolverMode::Hallen => nec_solver::hallen_route(d.deck, d.segs).basis_label(),
        // The order the sinusoidal arm solves in (FND-233).
        SolverMode::Sinusoidal => {
            let order = nec_solver::SegmentOrder::chains(d.segs);
            nec_solver::hallen_route(d.deck, &order.segments(d.segs)).basis_label()
        }
        SolverMode::Mpie => "mpie",
        SolverMode::Pulse | SolverMode::Continuity => "pulse",
    };
    let drive = if deck_has_plane_wave(d.deck) {
        "planewave"
    } else if nec_solver::feedpoints(d.deck)
        .any(|(_, role)| role == nec_model::card::FeedpointRole::CurrentSource)
    {
        "current"
    } else {
        "voltage"
    };
    let ground = match d.ground {
        GroundModel::FreeSpace => "free",
        GroundModel::PerfectConductor => "pec",
        GroundModel::SimpleFiniteGround { .. } => "finite",
    };
    let gsolver = ground_label(d.solver_mode, d.ground, d.sommerfeld_outcome).unwrap_or("n/a");
    let loads = match (d.deck_loaded, d.config_loaded) {
        (false, false) => "none",
        (true, false) => "deck",
        (false, true) => "config",
        (true, true) => "deck+config",
    };
    // Always `cpu` since FND-307: every matrix a solve or a residual reads is the
    // CPU's f64 fill (the device's own f32 fill stays on the device). The key
    // stays, as the parity sweep and the FND-293 record read it.
    let fill = "cpu";
    let solve = if d.solved_on_device { "gpu" } else { "cpu" };
    let grids = nec_solver::validate::grid_cards(d.deck);
    let skipped = d.tables == PointTables::FeedpointsOnly;
    let rp = match (d.pattern_rows, d.pattern_on_device) {
        (0, _) if skipped && grids.rp.0 > 0 => "skipped",
        (0, _) => "none",
        (_, true) => "gpu",
        (_, false) => "cpu",
    };
    let nf = if d.near_field_points == 0 {
        if skipped && grids.ne.0 + grids.nh.0 > 0 {
            "skipped"
        } else {
            "none"
        }
    } else {
        "cpu"
    };
    // A deck touching PEC solves as its image problem (FND-082) — a route of its
    // own for every output that must add the image (FND-201).
    let contact = matches!(d.ground, GroundModel::PerfectConductor)
        && nec_solver::ground_contact::touches_ground(d.segs);
    // The basis the solve answered in, not the flag (FND-504); `route=` names the
    // homogeneous basis (plain, paths, graph), a different axis.
    let current_basis = d.current_basis.map_or("n/a", ConfirmedBasis::label);
    format!(
        "route={route} contact={} drive={drive} ground={ground} gsolver={gsolver} \
         loads={loads} fill_exec={fill} solve_exec={solve} rp_exec={rp} nf_exec={nf} \
         current_basis={current_basis}",
        if contact { "yes" } else { "no" }
    )
}

/// What the sweep executor needs to know about one point's result: whether the
/// device solved it. Generic so the executor's tests need no real solve.
pub(super) trait LaneResult {
    fn ran_on_gpu(&self) -> bool;
}

impl LaneResult for Result<FrequencySolveResult, PointFailure> {
    fn ran_on_gpu(&self) -> bool {
        self.as_ref().is_ok_and(|p| p.ran_on_gpu)
    }
}

/// Peak memory of one sweep point's solve, as a multiple of one complex N×N
/// matrix (16·N² bytes), N = segments (FND-187). Measured 2026-10-03, one point,
/// `--exec cpu`, N = 1001, max RSS less the process's ~9 MB: hallen 4.02, hallen
/// over GN 2 4.06, hallen with the Sommerfeld correction 4.02, sinusoidal 6.54
/// (it keeps a Hallén system for its residual fallback), continuity 3.89, pulse
/// 3.03, mpie 3.03, mpie over GN 2 3.07. The worst case, rounded up.
///
/// Re-measured 2026-12-06 after FND-404 threaded the fill, normal matrix and LU
/// and gave the normal matrix a column-major copy (N = 1001 written, 1005 solved,
/// max RSS of 3 runs less 9 MB, default threads / one thread): hallen 4.09 /
/// 4.05 (4.09 before), hallen over GN 2 4.10 / 4.08, Sommerfeld 4.07 / 4.05,
/// sinusoidal 6.55 / 6.54 (6.60 before), continuity 3.85, pulse 2.99, mpie 3.05,
/// mpie over GN 2 5.77 (5.77 before). The copy does not raise the peak, which is
/// reached elsewhere, and the threads hold no extra matrix, so 7 stands.
const POINT_MATRICES: u64 = 7;
/// What the process holds besides its points (measured ~9 MB).
const PROCESS_FIXED_BYTES: u64 = 10_000_000;

/// What a finished point's tables hold, per observation point, while it waits
/// for the chunk to be emitted (FND-332). Measured on `d7be18b`: 112 B per `RP`
/// point held (a 1000 x 1000 grid, 32 points, one thread) and 70 B per `NE`/`NH`
/// point, rounded up like [`POINT_MATRICES`].
const HELD_BYTES_PER_FAR_POINT: u64 = 120;
const HELD_BYTES_PER_NEAR_POINT: u64 = 80;
/// What a point in flight holds beyond its held tables, per observation point:
/// the parallel runs peaked at 180 B per `RP` point against 112 B held.
const TRANSIENT_BYTES_PER_POINT: u64 = 80;
/// What emitting one point costs at once, per `RP` point: the rendered report
/// `String` (about 50 B per point) and the shared `pattern_points` vector. One
/// point at a time, so it is part of the fixed term, not multiplied by anything.
const EMIT_BYTES_PER_POINT: u64 = 64;
/// How many bytes of finished tables a sweep may keep waiting when no budget is
/// known (`sweep_memory_budget`'s `bytes` is `None` off Linux, or where the host's
/// memory cannot be read): a chunk is always finite.
const DEFAULT_HELD_BUDGET: u64 = 1_000_000_000;

/// What a point's pattern rows must carry (FND-357).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PatternFields {
    /// Gains: the device's far-field kernel may compute the pattern.
    GainsOnly,
    /// The field components too (the NEC-2D report prints E_θ and E_φ): the
    /// pattern runs on the CPU, whatever solved the currents.
    Components,
}

/// Which of the deck's grid tables a point builds (FND-359).
///
/// A JSON run prints the feedpoint impedances and nothing of a pattern or a near
/// field, and a probe (`match`, `converge`, `sweep --resonance`) prints an
/// impedance, so building the tables for them was memory and time spent on rows
/// nobody reads: a 4-frequency, 1e6-point `RP` sweep held 744 MB for 1 130 bytes of
/// output, and a probe of a deck with a `NE 100 100 100` card rebuilt a million
/// near-field rows at every bisection step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PointTables {
    /// The deck's `RP`, `NE` and `NH` tables, as the text and NEC-2D reports print them.
    All,
    /// The feedpoints only: no pattern, no near field.
    FeedpointsOnly,
}

/// The observation points one frequency point builds under `tables`: the budget
/// reads this, so it counts what is built and nothing else. Derived from the same
/// value that decides what `solve_frequency_point` builds, so the two cannot
/// disagree.
pub(super) fn grid_points_for(deck: &nec_model::deck::NecDeck, tables: PointTables) -> GridPoints {
    match tables {
        PointTables::FeedpointsOnly => GridPoints::default(),
        PointTables::All => {
            let g = nec_solver::validate::grid_cards(deck);
            GridPoints {
                far: g.rp.1,
                near: g.ne.1.saturating_add(g.nh.1),
            }
        }
    }
}

/// The observation points one frequency point builds: the deck's `RP` points
/// (the far-field table) and its `NE`/`NH` points (the near-field tables).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct GridPoints {
    pub far: u64,
    pub near: u64,
}

impl GridPoints {
    fn total(self) -> u64 {
        self.far.saturating_add(self.near)
    }
}

/// How many sweep points may be in flight at once, and how many may be solved
/// before the batch is printed and dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SweepBudget {
    /// Points in flight at once.
    pub threads: usize,
    /// What one point in flight needs: its matrices and its table transient.
    pub per_point: u64,
    /// Points solved per batch before it is emitted and dropped (FND-332). At
    /// least `threads`, and finite even with no budget.
    pub chunk: usize,
    /// What one finished point's tables hold (0 for a deck with no grid card).
    pub held_per_point: u64,
}

/// The points in flight for `n_segs` segments within `budget` bytes, at most
/// `pool_threads` and never fewer than one, and the batch of finished points
/// that fits beside them. No budget, no cap on the points in flight and a
/// default cap on the held tables.
pub(super) fn sweep_parallelism(
    n_segs: usize,
    grid: GridPoints,
    budget: Option<u64>,
    pool_threads: usize,
) -> SweepBudget {
    let n = n_segs as u64;
    let matrices = POINT_MATRICES
        .saturating_mul(16)
        .saturating_mul(n.saturating_mul(n));
    let per_point = matrices.saturating_add(TRANSIENT_BYTES_PER_POINT.saturating_mul(grid.total()));
    let fixed = PROCESS_FIXED_BYTES.saturating_add(EMIT_BYTES_PER_POINT.saturating_mul(grid.far));
    let pool = pool_threads.max(1);
    let threads = match budget {
        None => pool,
        Some(b) => {
            let fit = b.saturating_sub(fixed) / per_point.max(1);
            usize::try_from(fit).unwrap_or(usize::MAX).clamp(1, pool)
        }
    };
    let held_per_point = HELD_BYTES_PER_FAR_POINT
        .saturating_mul(grid.far)
        .saturating_add(HELD_BYTES_PER_NEAR_POINT.saturating_mul(grid.near));
    let chunk = if let Some(held) = std::num::NonZeroU64::new(held_per_point) {
        let b = budget.unwrap_or(DEFAULT_HELD_BUDGET);
        let left = b
            .saturating_sub(fixed)
            .saturating_sub(per_point.saturating_mul(threads as u64));
        usize::try_from(left / held.get())
            .unwrap_or(usize::MAX)
            .max(threads)
    } else {
        usize::MAX
    };
    SweepBudget {
        threads,
        per_point,
        chunk,
        held_per_point,
    }
}

/// Where a sweep's memory budget came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BudgetSource {
    /// `FNEC_SWEEP_MEMORY_BUDGET_MB`.
    Override,
    /// Half of what the host and the process's cgroup leave available.
    Host,
    /// Neither: no override, and the host's memory is not known (off Linux).
    Unknown,
}

/// The memory a sweep may use, where it came from, and the warning to print.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MemoryBudget {
    /// The budget in bytes; `None` is no cap on the points in flight.
    pub bytes: Option<u64>,
    pub source: BudgetSource,
    /// A malformed override, and what the sweep is budgeted on instead.
    pub warning: Option<String>,
}

/// The memory a sweep may use: `FNEC_SWEEP_MEMORY_BUDGET_MB` when set, else half
/// of what the host and the process's own cgroup leave available (Linux; no cap
/// elsewhere). A malformed override is warned about and budgeted as if it were
/// unset (FND-437).
pub(super) fn sweep_memory_budget() -> MemoryBudget {
    budget_from(
        nec_solver::validate::env_override("FNEC_SWEEP_MEMORY_BUDGET_MB"),
        available_memory().map(|b| b / 2),
    )
}

/// The pure half of [`sweep_memory_budget`]: the override as read, and the
/// host's budget. Whole megabytes, surrounding blanks and a leading `+` allowed;
/// more digits than a `u64` holds saturate, as any large value lifts the budget.
/// A value that is empty, not a whole number, or not Unicode (FND-436) is
/// malformed: warned, and the sweep is budgeted as if it were unset — on the
/// host's budget, which it used to drop for no budget at all (FND-437).
fn budget_from(over: Result<Option<String>, String>, host: Option<u64>) -> MemoryBudget {
    let malformed = match over {
        Ok(None) => None,
        Ok(Some(v)) => match parse_megabytes(&v) {
            Some(mb) => {
                return MemoryBudget {
                    bytes: Some(mb.saturating_mul(1_000_000)),
                    source: BudgetSource::Override,
                    warning: None,
                }
            }
            None => Some(format!(
                "FNEC_SWEEP_MEMORY_BUDGET_MB={v:?} is not a whole number of megabytes"
            )),
        },
        Err(e) => Some(e),
    };
    let (source, unset) = match host {
        Some(b) => (
            BudgetSource::Host,
            format!("half the available memory ({} MB)", b / 1_000_000),
        ),
        None => (
            BudgetSource::Unknown,
            "no cap on the points in flight (the host's memory is not known)".to_string(),
        ),
    };
    MemoryBudget {
        bytes: host,
        source,
        warning: malformed
            .map(|m| format!("{m}; the sweep is budgeted as if it were unset: {unset}")),
    }
}

/// Whole megabytes: digits after optional blanks and `+`, saturating past `u64`.
fn parse_megabytes(v: &str) -> Option<u64> {
    let t = v.trim();
    let digits = t.strip_prefix('+').unwrap_or(t);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(digits.parse::<u64>().unwrap_or(u64::MAX))
}

/// `MemAvailable`, lowered to the process's cgroup v2 headroom when it has a
/// limit — a container's can be far below the host's free memory.
fn available_memory() -> Option<u64> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kb: u64 = meminfo
        .lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    let mut avail = kb.saturating_mul(1024);
    let cgroup = std::fs::read_to_string("/proc/self/cgroup").ok();
    if let Some(path) = cgroup
        .as_deref()
        .and_then(|c| c.lines().find_map(|l| l.strip_prefix("0::")))
    {
        let dir = format!("/sys/fs/cgroup{}", path.trim());
        let read = |f: &str| std::fs::read_to_string(format!("{dir}/{f}")).ok();
        // `max` (no limit) does not parse, and leaves `avail` alone.
        if let (Some(max), Some(cur)) = (read("memory.max"), read("memory.current")) {
            if let (Ok(max), Ok(cur)) = (max.trim().parse::<u64>(), cur.trim().parse::<u64>()) {
                avail = avail.min(max.saturating_sub(cur));
            }
        }
    }
    Some(avail)
}

/// Execute a frequency sweep, at most `max_parallel` points in flight on the CPU.
///
/// - `cpu`: the points in parallel on the rayon pool, at most `max_parallel` at a
///   time — the memory budget of [`sweep_parallelism`] (FND-187).
/// - `gpu`: the points in turn on the one device.
/// - `hybrid` with `gpu_lane`: both at once. One dedicated thread solves points on
///   the device while every rayon worker solves points on the CPU, all pulling
///   the next index from one counter, so the split follows their real speeds.
///   A device point that comes back from the CPU means device trouble — the
///   caller only opens the lane for decks the device takes, with no stamps — so
///   the lane says so once and stops, rather than rebuilding a lost device for
///   every remaining point. Without `gpu_lane`, `hybrid` is `cpu`.
///
/// The GPU lane is a `std::thread`, never a rayon worker: its solve parks in
/// `pollster::block_on`, and a parked worker would shrink the pool.
///
/// `lane_open` is the lane's state, owned by the caller so that it outlives one
/// call: a sweep solved in batches ([`sweep_in_chunks`]) must not rebuild a lost
/// device, and say so, once per batch (FND-332).
///
/// Returns results indexed by frequency position, unsorted. The caller is
/// responsible for sorting by index and emitting per-result warnings.
#[allow(clippy::type_complexity)]
pub(super) fn execute_frequency_sweep<R, F>(
    freqs_hz: &[f64],
    execution_mode: ExecutionMode,
    gpu_lane: bool,
    max_parallel: usize,
    lane_open: &std::sync::atomic::AtomicBool,
    solve_one: F,
) -> Vec<(usize, R, u128)>
where
    R: LaneResult + Send,
    F: Fn(f64, ExecutionMode) -> R + Sync,
{
    use rayon::prelude::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let timed = |idx: usize, mode: ExecutionMode| {
        let t0 = std::time::Instant::now();
        let result = solve_one(freqs_hz[idx], mode);
        (idx, result, t0.elapsed().as_millis())
    };
    // CPU workers each take the next point from one counter, so at most this
    // many points are in flight on the CPU.
    let threads = rayon::current_num_threads();
    let cpu_workers = threads.min(max_parallel).max(1);
    // Fewer points than threads leave some idle, for the inside of each point (FND-557).
    let full = cpu_workers.min(freqs_hz.len()) >= threads;
    let on_cpu = |idx: usize| nec_solver::on_a_full_pool(full, || timed(idx, ExecutionMode::Cpu));

    match execution_mode {
        // One device: a GPU sweep takes its points in turn.
        ExecutionMode::Gpu => (0..freqs_hz.len())
            .map(|i| timed(i, ExecutionMode::Gpu))
            .collect(),
        ExecutionMode::Hybrid if gpu_lane && freqs_hz.len() > 1 => {
            // The GPU lane holds a point too; keep one CPU worker regardless, or a
            // lane that retires on a fallback would leave the rest unsolved.
            let cpu_workers = cpu_workers.min(max_parallel.saturating_sub(1)).max(1);
            let next = AtomicUsize::new(0);
            let solved = std::sync::Mutex::new(Vec::with_capacity(freqs_hz.len()));
            let take = || {
                let i = next.fetch_add(1, Ordering::Relaxed);
                (i < freqs_hz.len()).then_some(i)
            };
            let keep = |point| {
                solved
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(point);
            };
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    while lane_open.load(Ordering::Relaxed) {
                        let Some(i) = take() else { break };
                        let point = timed(i, ExecutionMode::Gpu);
                        if !point.1.ran_on_gpu() {
                            lane_open.store(false, Ordering::Relaxed);
                            eprintln!(
                                "warning: --exec hybrid: a point the GPU lane took came back \
                                 from the CPU, so the lane stopped; the rest of the sweep runs \
                                 on the CPU"
                            );
                        }
                        keep(point);
                    }
                });
                (0..cpu_workers).into_par_iter().for_each(|_| {
                    while let Some(i) = take() {
                        keep(on_cpu(i));
                    }
                });
            });
            solved
                .into_inner()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        }
        // Every point is independent, and the caller re-sorts by index.
        _ => {
            let next = AtomicUsize::new(0);
            let solved = std::sync::Mutex::new(Vec::with_capacity(freqs_hz.len()));
            (0..cpu_workers).into_par_iter().for_each(|_| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= freqs_hz.len() {
                    break;
                }
                let point = on_cpu(i);
                solved
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(point);
            });
            solved
                .into_inner()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        }
    }
}

/// Solve a sweep in batches of `chunk` points and hand each batch, sorted and
/// indexed by position in the WHOLE sweep, to `sink` by value (FND-332).
///
/// This is how a sweep's memory stops growing with its frequency count: the sink
/// prints the batch and drops it before the next is solved, so at most `chunk`
/// points' tables are alive. A batch is today's schedule — every point in
/// parallel, then the caller works through them — repeated, so no thread ever
/// waits on another point: a panic, a closed pipe or a nested `par_iter` cannot
/// deadlock it, which an ordered window inside the pool could (the review of
/// FND-332's design measured that hang).
///
/// The indices are global because the blank line between text reports, the bench
/// run number and the names of failed frequencies all read them.
pub(super) fn sweep_in_chunks<R, F, S>(
    freqs_hz: &[f64],
    execution_mode: ExecutionMode,
    gpu_lane: bool,
    max_parallel: usize,
    chunk: usize,
    solve_one: F,
    mut sink: S,
) where
    R: LaneResult + Send,
    F: Fn(f64, ExecutionMode) -> R + Sync,
    S: FnMut(Vec<(usize, R, u128)>),
{
    let lane_open = std::sync::atomic::AtomicBool::new(true);
    let chunk = chunk.max(1);
    for (k, part) in freqs_hz.chunks(chunk).enumerate() {
        let start = k * chunk;
        let mut solved = execute_frequency_sweep(
            part,
            execution_mode,
            gpu_lane,
            max_parallel,
            &lane_open,
            &solve_one,
        );
        solved.sort_by_key(|(idx, _, _)| *idx);
        for point in &mut solved {
            point.0 += start;
        }
        sink(solved);
    }
}

/// The pulse solvers' right-hand-side scaling, as one function so the source
/// vector and the load diagonal cannot be scaled differently: a lumped load is a
/// source of `−Z_p·I_p` and must carry the source's units (FND-124).
fn scale_pulse_rhs(v: &[Complex64], mode: PulseRhsMode, freq_hz: f64) -> Vec<Complex64> {
    match mode {
        PulseRhsMode::Raw => v.to_vec(),
        PulseRhsMode::Nec2 => scale_excitation_for_pulse_rhs(v, freq_hz),
    }
}

#[cfg(test)]
mod sweep_tests {
    use super::{execute_frequency_sweep, sweep_in_chunks, ExecutionMode, LaneResult};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;

    /// A point's stand-in result: its frequency, and the lane that solved it.
    #[derive(Debug, Clone, Copy)]
    struct Point {
        freq: f64,
        mode: ExecutionMode,
        on_gpu: bool,
    }

    impl LaneResult for Point {
        fn ran_on_gpu(&self) -> bool {
            self.on_gpu
        }
    }

    const FREQS: [f64; 8] = [10e6, 11e6, 12e6, 13e6, 14e6, 15e6, 16e6, 17e6];

    fn in_pool<T: Send>(f: impl FnOnce() -> T + Send) -> T {
        rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .expect("pool")
            .install(f)
    }

    /// Run a sweep whose first two arrivals rendezvous: the first waits up to
    /// 2 s for a second. Returns whether they met, and the points.
    fn sweep(
        mode: ExecutionMode,
        gpu_lane: bool,
        freqs: &[f64],
        device_ok: bool,
    ) -> (bool, Vec<(usize, Point)>) {
        sweep_within(mode, gpu_lane, freqs, device_ok, usize::MAX)
    }

    /// [`sweep`] with at most `max_parallel` points in flight on the CPU.
    fn sweep_within(
        mode: ExecutionMode,
        gpu_lane: bool,
        freqs: &[f64],
        device_ok: bool,
        max_parallel: usize,
    ) -> (bool, Vec<(usize, Point)>) {
        let arrived = Mutex::new(0usize);
        let cv = Condvar::new();
        let met = Mutex::new(false);
        let solved = in_pool(|| {
            execute_frequency_sweep(
                freqs,
                mode,
                gpu_lane,
                max_parallel,
                &AtomicBool::new(true),
                |freq, mode| {
                    let mut n = arrived.lock().unwrap();
                    *n += 1;
                    if *n == 1 {
                        let (n, timeout) = cv
                            .wait_timeout_while(n, Duration::from_secs(2), |n| *n < 2)
                            .unwrap();
                        if !timeout.timed_out() && *n >= 2 {
                            *met.lock().unwrap() = true;
                        }
                    } else {
                        cv.notify_all();
                        drop(n);
                    }
                    // A CPU point is slower than a device point, as on real decks
                    // past the crossover; instant CPU points would let the pool
                    // drain the sweep before the GPU thread had started.
                    if mode == ExecutionMode::Cpu {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Point {
                        freq,
                        mode,
                        on_gpu: mode == ExecutionMode::Gpu && device_ok,
                    }
                },
            )
        });
        let met = *met.lock().unwrap();
        (met, solved.into_iter().map(|(i, p, _)| (i, p)).collect())
    }

    fn assert_each_point_once(freqs: &[f64], mut points: Vec<(usize, Point)>) -> Vec<Point> {
        points.sort_by_key(|p| p.0);
        assert_eq!(points.len(), freqs.len());
        points
            .into_iter()
            .enumerate()
            .map(|(i, (idx, p))| {
                assert_eq!(idx, i, "indices must be a permutation of 0..n");
                assert_eq!(p.freq, freqs[idx], "point {idx} solved the wrong frequency");
                p
            })
            .collect()
    }

    #[test]
    fn a_cpu_sweep_solves_its_points_concurrently_on_the_cpu() {
        let (met, points) = sweep(ExecutionMode::Cpu, false, &FREQS, true);
        assert!(
            met,
            "no two points were in flight at once: the sweep is sequential"
        );
        let points = assert_each_point_once(&FREQS, points);
        assert!(points.iter().all(|p| p.mode == ExecutionMode::Cpu));
    }

    /// FND-187: the memory budget bounds the points in flight. One slot: the
    /// first point waits its full 2 s and nobody arrives; two slots: they meet.
    #[test]
    fn a_cpu_sweep_with_one_slot_takes_its_points_in_turn() {
        let (met, points) = sweep_within(ExecutionMode::Cpu, false, &FREQS[..3], true, 1);
        assert!(!met, "one slot, yet two points were in flight at once");
        assert_each_point_once(&FREQS[..3], points);
        let (met, points) = sweep_within(ExecutionMode::Cpu, false, &FREQS, true, 2);
        assert!(met, "two slots, yet the points ran one at a time");
        assert_each_point_once(&FREQS, points);
    }

    /// FND-557: a point is told that the pool is full only where the points in flight are as
    /// many as its four threads, so few points, or a small budget, leave the rest to each.
    #[test]
    fn a_sweep_tells_its_points_whether_they_fill_the_pool() {
        for (points, max_parallel, want) in [
            (1, usize::MAX, false),
            (3, usize::MAX, false),
            (4, usize::MAX, true),
            (8, usize::MAX, true),
            (8, 3, false),
        ] {
            let solved = in_pool(|| {
                execute_frequency_sweep(
                    &FREQS[..points],
                    ExecutionMode::Cpu,
                    false,
                    max_parallel,
                    &AtomicBool::new(true),
                    |freq, mode| {
                        assert_eq!(nec_solver::pool_is_full(), want, "{points}, {max_parallel}");
                        Point {
                            freq,
                            mode,
                            on_gpu: false,
                        }
                    },
                )
            });
            assert_eq!(solved.len(), points);
            assert!(!nec_solver::pool_is_full());
        }
    }

    /// FND-404: a point's own kernels (fill, normal matrix, LU rows) run on the
    /// same pool as the sweep. A worker waiting on a kernel may pick up another
    /// loop task, but each loop task holds one point at a time, so the points in
    /// flight — and the memory the budget priced — stay within `max_parallel`.
    /// The stand-in kernel forks across the pool and waits, as a real one does.
    #[test]
    fn a_sweep_holds_no_more_points_in_flight_than_its_budget() {
        use rayon::prelude::*;
        let freqs: Vec<f64> = (0..24).map(|i| 1e6 * f64::from(i + 1)).collect();
        for max_parallel in [1, 2, 3] {
            let now = AtomicUsize::new(0);
            let peak = AtomicUsize::new(0);
            let solved = in_pool(|| {
                execute_frequency_sweep(
                    &freqs,
                    ExecutionMode::Cpu,
                    false,
                    max_parallel,
                    &AtomicBool::new(true),
                    |freq, mode| {
                        let k = now.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(k, Ordering::SeqCst);
                        (0..16)
                            .into_par_iter()
                            .for_each(|_| std::thread::sleep(Duration::from_millis(2)));
                        now.fetch_sub(1, Ordering::SeqCst);
                        Point {
                            freq,
                            mode,
                            on_gpu: false,
                        }
                    },
                )
            });
            assert_each_point_once(&freqs, solved.into_iter().map(|(i, p, _)| (i, p)).collect());
            let peak = peak.load(Ordering::SeqCst);
            assert!(
                peak <= max_parallel,
                "{peak} points in flight at once with a budget of {max_parallel}"
            );
        }
    }

    /// A hybrid sweep with one slot keeps a CPU worker: a GPU lane that retires on
    /// its first fallback must not leave the remaining points unsolved.
    #[test]
    fn a_hybrid_sweep_with_one_slot_still_solves_every_point() {
        let (_, points) = sweep_within(ExecutionMode::Hybrid, true, &FREQS, false, 1);
        assert_each_point_once(&FREQS, points);
    }

    #[test]
    fn a_gpu_sweep_takes_its_points_in_turn() {
        // One device. The first point waits the full 2 s and nobody arrives.
        let (met, points) = sweep(ExecutionMode::Gpu, false, &FREQS[..2], true);
        assert!(!met, "a GPU sweep must not overlap its points");
        let points = assert_each_point_once(&FREQS[..2], points);
        assert!(points.iter().all(|p| p.mode == ExecutionMode::Gpu));
    }

    /// Both lanes take points, at once, and every point is solved exactly once.
    #[test]
    fn a_hybrid_sweep_runs_both_lanes_at_once() {
        let (met, points) = sweep(ExecutionMode::Hybrid, true, &FREQS, true);
        assert!(met, "no two points were in flight at once");
        let points = assert_each_point_once(&FREQS, points);
        let on_gpu = points
            .iter()
            .filter(|p| p.mode == ExecutionMode::Gpu)
            .count();
        assert!(on_gpu >= 1, "the GPU lane took no point");
        assert!(on_gpu < FREQS.len(), "the CPU pool took no point");
    }

    /// Without a GPU lane (an ineligible deck, no device), hybrid is the CPU.
    #[test]
    fn a_hybrid_sweep_without_a_gpu_lane_is_the_cpu() {
        let (_, points) = sweep(ExecutionMode::Hybrid, false, &FREQS, true);
        let points = assert_each_point_once(&FREQS, points);
        assert!(points.iter().all(|p| p.mode == ExecutionMode::Cpu));
    }

    /// A device point that came back from the CPU retires the lane: no point
    /// after it is sent to the device.
    #[test]
    fn a_failing_gpu_lane_stops_after_its_first_fallback() {
        let freqs: Vec<f64> = (0..64).map(|i| 1e6 * f64::from(i + 1)).collect();
        let (_, points) = sweep(ExecutionMode::Hybrid, true, &freqs, false);
        let points = assert_each_point_once(&freqs, points);
        let to_gpu = points
            .iter()
            .filter(|p| p.mode == ExecutionMode::Gpu)
            .count();
        assert_eq!(
            to_gpu, 1,
            "the lane kept pulling after a fallback: {to_gpu} points"
        );
    }

    /// A stand-in whose lifetime is counted: `live` is how many exist now.
    struct Counted {
        freq: f64,
        mode: ExecutionMode,
        live: Arc<AtomicUsize>,
    }

    impl Drop for Counted {
        fn drop(&mut self) {
            self.live.fetch_sub(1, Ordering::SeqCst);
        }
    }

    impl LaneResult for Counted {
        fn ran_on_gpu(&self) -> bool {
            self.mode == ExecutionMode::Gpu
        }
    }

    /// Run `sweep_in_chunks` over `freqs`; returns the indices the sink saw, in
    /// order, the peak number of live results, and how many points the device
    /// lane took.
    fn chunked(
        mode: ExecutionMode,
        gpu_lane: bool,
        freqs: &[f64],
        chunk: usize,
    ) -> (Vec<usize>, usize, usize) {
        let live = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let to_gpu = Arc::new(AtomicUsize::new(0));
        let seen = Mutex::new(Vec::new());
        in_pool(|| {
            sweep_in_chunks(
                freqs,
                mode,
                gpu_lane,
                usize::MAX,
                chunk,
                |freq, m| {
                    if m == ExecutionMode::Gpu {
                        to_gpu.fetch_add(1, Ordering::SeqCst);
                    }
                    let now = live.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(now, Ordering::SeqCst);
                    if m == ExecutionMode::Cpu {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    // The device is lost: a device point comes back from the CPU.
                    Counted {
                        freq,
                        mode: if m == ExecutionMode::Gpu {
                            ExecutionMode::Cpu
                        } else {
                            m
                        },
                        live: Arc::clone(&live),
                    }
                },
                |batch| {
                    for (idx, point, _) in &batch {
                        assert_eq!(point.freq, freqs[*idx], "point {idx} is not its own");
                        seen.lock().unwrap().push(*idx);
                    }
                    // The batch is dropped here, before the next is solved.
                },
            );
        });
        assert_eq!(
            live.load(Ordering::SeqCst),
            0,
            "a result outlived the sweep"
        );
        (
            seen.into_inner().unwrap(),
            peak.load(Ordering::SeqCst),
            to_gpu.load(Ordering::SeqCst),
        )
    }

    /// FND-332. The indices stay those of the whole sweep (the blank line
    /// between reports, the bench run number and the failed-frequency names read
    /// them), and no more than one batch of results is ever alive.
    #[test]
    fn a_chunked_sweep_keeps_global_indices_and_holds_one_chunk() {
        let freqs: Vec<f64> = (0..23).map(|i| 1e6 * f64::from(i + 1)).collect();
        let (seen, peak, _) = chunked(ExecutionMode::Cpu, false, &freqs, 5);
        assert_eq!(seen, (0..23).collect::<Vec<_>>());
        assert!(peak <= 5, "{peak} results alive at once, chunk is 5");
        assert!(peak >= 2, "the chunk ran one point at a time: {peak}");
        // The control: one chunk is today's behaviour, every point alive at once.
        let (_, peak_all, _) = chunked(ExecutionMode::Cpu, false, &freqs, usize::MAX);
        assert!(peak_all > 5, "an unchunked sweep held only {peak_all}");
    }

    /// FND-332: the device lane's state lives across chunks, so a lost device
    /// is found and warned about once, not once per chunk.
    #[test]
    fn a_failing_lane_takes_exactly_one_point_over_a_chunked_sweep() {
        let freqs: Vec<f64> = (0..64).map(|i| 1e6 * f64::from(i + 1)).collect();
        let (seen, _, to_gpu) = chunked(ExecutionMode::Hybrid, true, &freqs, 8);
        assert_eq!(seen, (0..64).collect::<Vec<_>>());
        assert_eq!(to_gpu, 1, "the lane was reopened by a later chunk");
    }
}

#[cfg(test)]
mod near_grid_tests {
    use super::near_field_grid_points;

    /// FND-373: a zero count in any dimension is no points, as nec2c prints no
    /// rows for it, on both grids; one point per dimension is one point.
    #[test]
    fn a_zero_count_in_any_dimension_gives_no_points() {
        for coord_type in [0, 1] {
            for (nx, ny, nz) in [(0, 1, 1), (1, 0, 1), (1, 1, 0), (2, 0, 1), (0, 2, 2)] {
                let p =
                    near_field_grid_points(coord_type, nx, ny, nz, 1.0, 0.5, 0.25, 0.1, 0.0, 0.0);
                assert!(
                    p.is_empty(),
                    "I1 {coord_type}, {nx}x{ny}x{nz}: {} points",
                    p.len()
                );
            }
            let one = near_field_grid_points(coord_type, 1, 1, 1, 1.0, 0.5, 0.25, 0.1, 0.0, 0.0);
            assert_eq!(one.len(), 1, "I1 {coord_type}");
            let eight =
                near_field_grid_points(coord_type, 2, 2, 2, 3.0, 10.0, 40.0, 1.0, 20.0, 15.0);
            assert_eq!(eight.len(), 8, "I1 {coord_type}");
        }
    }
}

#[cfg(test)]
mod budget_tests {
    use super::{sweep_parallelism, GridPoints, POINT_MATRICES, PROCESS_FIXED_BYTES};

    const NO_GRID: GridPoints = GridPoints { far: 0, near: 0 };

    fn per_point(n: u64) -> u64 {
        POINT_MATRICES * 16 * n * n
    }

    #[test]
    fn the_budget_fits_whole_points_after_the_fixed_overhead() {
        let pp = per_point(1001);
        let b = |bytes| sweep_parallelism(1001, NO_GRID, Some(bytes), 24).threads;
        assert_eq!(b(PROCESS_FIXED_BYTES + 3 * pp), 3);
        assert_eq!(
            b(PROCESS_FIXED_BYTES + 3 * pp - 1),
            2,
            "a partial point does not fit"
        );
        assert_eq!(sweep_parallelism(1001, NO_GRID, Some(1), 24).per_point, pp);
    }

    #[test]
    fn never_fewer_than_one_nor_more_than_the_pool() {
        assert_eq!(sweep_parallelism(3001, NO_GRID, Some(1), 24).threads, 1);
        assert_eq!(
            sweep_parallelism(11, NO_GRID, Some(u64::MAX), 24).threads,
            24
        );
        assert_eq!(sweep_parallelism(11, NO_GRID, Some(u64::MAX), 0).threads, 1);
    }

    #[test]
    fn no_budget_is_no_cap() {
        assert_eq!(sweep_parallelism(3001, NO_GRID, None, 24).threads, 24);
    }

    /// FND-332: a deck with a grid has held tables, and the batch is what fits
    /// beside the points in flight; never fewer than the points in flight, and
    /// finite with no budget.
    #[test]
    fn the_batch_is_what_the_held_tables_leave_room_for() {
        let grid = GridPoints {
            far: 1_000_000,
            near: 0,
        };
        let no_budget = sweep_parallelism(51, grid, None, 8);
        assert_eq!(no_budget.threads, 8);
        assert!(no_budget.held_per_point >= 100_000_000);
        assert!(
            (8..=10).contains(&no_budget.chunk),
            "no budget must still bound the batch: {}",
            no_budget.chunk
        );
        // A generous budget holds more, a starved one never drops under the
        // points in flight.
        let big = sweep_parallelism(51, grid, Some(100_000_000_000), 8);
        assert!(big.chunk > no_budget.chunk);
        let starved = sweep_parallelism(51, grid, Some(1), 8);
        assert_eq!((starved.threads, starved.chunk), (1, 1));
        // The table term also lowers the points in flight.
        assert!(sweep_parallelism(51, grid, Some(500_000_000), 8).threads < 8);
    }

    #[test]
    fn a_deck_with_no_grid_is_one_batch() {
        assert_eq!(sweep_parallelism(51, NO_GRID, None, 8).chunk, usize::MAX);
        assert_eq!(sweep_parallelism(51, NO_GRID, None, 8).held_per_point, 0);
    }
}

/// The two corners of feed pricing the shared `price_feedpoints` seam must
/// decide (gui-caveats, PR 1), pinned BEFORE the loops moved so the change to
/// each is a visible edit of one assertion, not a silent drift.
#[cfg(test)]
mod feed_pricing_pins {
    use super::*;
    use num_complex::Complex64;

    fn deck_segs(text: &str) -> (nec_model::deck::NecDeck, Vec<Segment>) {
        let deck = nec_parser::parse(text).expect("parses").deck;
        let segs = nec_solver::build_geometry(&deck).expect("geometry");
        (deck, segs)
    }

    /// A zero current at a tag-0 card's segment: the error names the segment the
    /// card resolved to (tag 2, segment 11), as the row label and `fnec_py` do
    /// (FND-282). The CLI used to name the card's own `tag 0, segment 32`
    /// (measured on the pre-change binary), an absolute segment number under the
    /// label of a tag.
    #[test]
    fn a_zero_current_error_names_the_resolved_segment_of_a_tag_0_feed() {
        let (deck, segs) = deck_segs(
            "GW 1 21 0 0 -5 0 0 5 0.001\nGW 2 21 2 0 -5 2 0 5 0.001\nGE\n\
             EX 0 0 32 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let n = segs.len();
        let v = vec![Complex64::new(0.0, 0.0); n];
        let i = vec![Complex64::new(0.0, 0.0); n];
        let e = build_feedpoint_rows(
            &deck,
            &segs,
            &v,
            &i,
            &[],
            SolverMode::Hallen,
            None,
            14.2e6,
            &GroundModel::FreeSpace,
            GroundSolver::Rcm,
            false,
            None,
        )
        .expect_err("a zero current has no impedance");
        assert!(e.contains("tag 2, segment 11"), "{e}");
    }

    /// A current source with no solved port voltage, on the retained pulse path
    /// (unreachable from the CLI today: FND-130): priced from the constraint's
    /// impressed field, not refused.
    #[test]
    fn a_pulse_current_source_without_a_port_voltage_is_priced_from_its_constraint() {
        let (deck, segs) = deck_segs(
            "GW 1 11 0 0 -2.5 0 0 2.5 0.001\nGE\nEX 4 1 6 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let n = segs.len();
        let v = vec![Complex64::new(0.0, 0.0); n];
        let i: Vec<Complex64> = (0..n)
            .map(|k| Complex64::new(0.01 + 0.001 * k as f64, 0.0))
            .collect();
        // The mesh splits a free end in thirds (FND-227), so the card's segment 6
        // is not index 5.
        let idx = nec_solver::find_deck_segment(&segs, 1, 6).expect("segment 6");
        let constraint = PulseCurrentSourceConstraint {
            seg_index: idx,
            source_current: Complex64::new(1.0, 0.0),
            original_row: (0..n)
                .map(|c| Complex64::new(1.0 + c as f64, 0.5))
                .collect(),
        };
        let expect = pulse_current_source_voltage(&constraint, &i, segs[idx].length, 14.2e6);
        let (rows, _) = build_feedpoint_rows(
            &deck,
            &segs,
            &v,
            &i,
            &[constraint],
            SolverMode::Pulse,
            None,
            14.2e6,
            &GroundModel::FreeSpace,
            GroundSolver::Rcm,
            false,
            None,
        )
        .expect("priced from the constraint");
        assert_eq!(rows.len(), 1);
        assert!(
            (rows[0].v_source - expect).norm() < 1e-12 * expect.norm(),
            "{} vs {expect}",
            rows[0].v_source
        );
    }
}

#[cfg(test)]
mod budget_from_tests {
    use super::{budget_from, BudgetSource, MemoryBudget};

    const HOST: Option<u64> = Some(8_000_000_000);
    const TAIL_HOST: &str =
        "; the sweep is budgeted as if it were unset: half the available memory (8000 MB)";
    const TAIL_UNKNOWN: &str =
        "; the sweep is budgeted as if it were unset: no cap on the points in \
                                flight (the host's memory is not known)";

    fn set(v: &str, host: Option<u64>) -> MemoryBudget {
        budget_from(Ok(Some(v.to_string())), host)
    }

    /// Unset is the host's budget, or none where it is not known, said nothing.
    #[test]
    fn unset_is_the_hosts_budget() {
        let b = budget_from(Ok(None), HOST);
        assert_eq!(
            (b.bytes, b.source, b.warning),
            (HOST, BudgetSource::Host, None)
        );
        let b = budget_from(Ok(None), None);
        assert_eq!(
            (b.bytes, b.source, b.warning),
            (None, BudgetSource::Unknown, None)
        );
    }

    /// Whole megabytes, with blanks and a leading `+`; past `u64` saturates (a
    /// large value lifts the budget); `0` stays zero (warned at the sweep: one
    /// point at a time).
    #[test]
    fn a_whole_number_of_megabytes_is_the_budget() {
        for (v, bytes) in [
            ("12", 12_000_000),
            (" 12 ", 12_000_000),
            ("+12", 12_000_000),
            ("0", 0),
            ("99999999999999999999999", u64::MAX),
        ] {
            let b = set(v, HOST);
            assert_eq!(
                (b.bytes, b.source, b.warning),
                (Some(bytes), BudgetSource::Override, None),
                "{v:?}"
            );
        }
    }

    /// FND-437: a malformed override — text or not Unicode — is budgeted as if
    /// unset, on the host's budget where it is known, and the warning says which.
    #[test]
    fn a_malformed_override_is_budgeted_as_if_unset() {
        let not_unicode = || {
            Err("invalid FNEC_SWEEP_MEMORY_BUDGET_MB=\"1\\xFF\" (not valid Unicode)".to_string())
        };
        for (host, source, tail) in [
            (HOST, BudgetSource::Host, TAIL_HOST),
            (None, BudgetSource::Unknown, TAIL_UNKNOWN),
        ] {
            for v in ["lots", "", "-1", "1.5", "12 MB"] {
                let b = set(v, host);
                assert_eq!((b.bytes, b.source), (host, source), "{v:?}");
                assert_eq!(
                    b.warning.as_deref(),
                    Some(
                        format!(
                            "FNEC_SWEEP_MEMORY_BUDGET_MB={v:?} is not a whole number of megabytes{tail}"
                        )
                        .as_str()
                    ),
                    "{v:?}"
                );
            }
            let b = budget_from(not_unicode(), host);
            assert_eq!((b.bytes, b.source), (host, source));
            assert_eq!(
                b.warning.as_deref(),
                Some(
                    format!(
                        "invalid FNEC_SWEEP_MEMORY_BUDGET_MB=\"1\\xFF\" (not valid Unicode){tail}"
                    )
                    .as_str()
                )
            );
        }
    }
}

#[cfg(test)]
mod exec_label_tests {
    use super::{exec_label, ExecutionMode};

    /// FND-475: the label is what ran, never the request. `Hybrid` given to a
    /// point unsplit (a converge probe) ran on the CPU; it said `hybrid`.
    #[test]
    fn a_point_says_the_device_that_ran_it() {
        assert_eq!(exec_label(ExecutionMode::Gpu, true), "gpu");
        assert_eq!(exec_label(ExecutionMode::Gpu, false), "gpu(cpu-fallback)");
        for ran_on_gpu in [false, true] {
            assert_eq!(exec_label(ExecutionMode::Cpu, ran_on_gpu), "cpu");
            assert_eq!(exec_label(ExecutionMode::Hybrid, ran_on_gpu), "cpu");
        }
    }
}

#[cfg(test)]
mod sommerfeld_outcome_tests {
    use super::SommerfeldOutcome;
    use num_complex::Complex64;

    /// FND-488: the decline predicate a JSON reader uses holds of exactly the
    /// outcomes whose label is present and whose `Z` is not the corrected one.
    /// Every variant is listed; a new one fails to compile the `match` below
    /// until it is added here.
    #[test]
    fn a_label_reads_as_a_decline_exactly_when_the_correction_was_declined() {
        let all = [
            SommerfeldOutcome::NotRequested,
            SommerfeldOutcome::Applied,
            SommerfeldOutcome::AppliedBelowMeasuredBand {
                height_wavelengths: 0.005,
            },
            SommerfeldOutcome::AppliedUncertain {
                freq_hz: 29.9e6,
                change: 0.4,
                feed_ratio: 0.3,
                below_band: None,
                mpie_takes_deck: true,
            },
            SommerfeldOutcome::Declined,
            SommerfeldOutcome::DeclinedResolution {
                tag: 1,
                segment: 11,
                length: 0.238,
                height: 0.02,
                mpie_takes_deck: true,
            },
            SommerfeldOutcome::Solved(Default::default()),
            SommerfeldOutcome::DeclinedReceive,
            SommerfeldOutcome::DeclinedNonPhysical {
                freq_hz: 29.9e6,
                z_rcm: Complex64::new(2931.8, -3592.6),
                z_corrected: Complex64::new(-2296.5, 2224.2),
                feed_ratio: 0.16,
                mpie_takes_deck: true,
            },
        ];
        for o in all {
            // Exhaustive: a new variant must say here whether it is a decline.
            let declined = match o {
                SommerfeldOutcome::NotRequested
                | SommerfeldOutcome::Applied
                | SommerfeldOutcome::Solved(_)
                | SommerfeldOutcome::AppliedBelowMeasuredBand { .. }
                | SommerfeldOutcome::AppliedUncertain { .. } => false,
                SommerfeldOutcome::Declined
                | SommerfeldOutcome::DeclinedResolution { .. }
                | SommerfeldOutcome::DeclinedReceive
                | SommerfeldOutcome::DeclinedNonPhysical { .. } => true,
            };
            assert_eq!(
                declined,
                o.gsolver_label().is_some() && !o.applied(),
                "{o:?}"
            );
            assert_eq!(
                o.gsolver_label()
                    .is_some_and(SommerfeldOutcome::label_is_decline),
                declined,
                "{o:?}: {:?}",
                o.gsolver_label()
            );
            // FND-497: and the applied predicate holds of exactly the outcomes
            // whose `Z` includes the correction.
            assert_eq!(
                o.gsolver_label()
                    .is_some_and(SommerfeldOutcome::label_is_applied),
                o.applied(),
                "{o:?}: {:?}",
                o.gsolver_label()
            );
        }
        // FND-497: the two applied outcomes read two different values, the
        // below-band one the named constant.
        assert_eq!(
            SommerfeldOutcome::Applied.gsolver_label(),
            Some("sommerfeld-applied")
        );
        assert_eq!(
            SommerfeldOutcome::AppliedBelowMeasuredBand {
                height_wavelengths: 0.005
            }
            .gsolver_label(),
            Some("sommerfeld-applied-below-band")
        );
        // The diag line's wider values are neither declines nor applications.
        for other in ["rcm", "mpie-exact", "n/a"] {
            assert!(!SommerfeldOutcome::label_is_decline(other), "{other}");
            assert!(!SommerfeldOutcome::label_is_applied(other), "{other}");
        }
    }
}

#[cfg(test)]
mod point_pattern_tests {
    //! FND-412: one power integral per frequency point, on every route.
    use super::{point_pattern, DeviceOrigin};
    use nec_accel::wgpu_device::{RpDeclined, RpGpuResult};
    use nec_solver::{CurrentShape, FarFieldPoint, GroundModel, PatternInput, Segment};
    use num_complex::Complex64;

    fn segs_and_currents() -> (Vec<Segment>, Vec<Complex64>) {
        let segs: Vec<Segment> = (0..5u32)
            .map(|m| {
                let z = m as f64 * 1.0 - 2.0;
                Segment {
                    tag: 1,
                    tag_index: m + 1,
                    wire: 1,
                    abs_index: m,
                    global_index: m as usize,
                    start: [0.0, 0.0, z - 0.5],
                    end: [0.0, 0.0, z + 0.5],
                    midpoint: [0.0, 0.0, z],
                    direction: [0.0, 0.0, 1.0],
                    length: 1.0,
                    radius: 1e-3,
                    part: nec_solver::geometry::SegmentPart::Whole,
                    cut_from: 0.0,
                    tapered: false,
                }
            })
            .collect();
        let i_vec = (0..5)
            .map(|m| Complex64::new(1.0 - 0.15 * m as f64, 0.1 * m as f64))
            .collect();
        (segs, i_vec)
    }

    /// Another solver's pattern input: a segment an element.
    fn as_solved(segs: &[Segment], i_vec: &[Complex64]) -> PatternInput {
        let (free, none) = (GroundModel::FreeSpace, nec_solver::DeckStamps::default());
        PatternInput::of(segs, i_vec, FREQ, &free, CurrentShape::Step, &none)
    }

    /// FND-511: the device sums the elements the integral and the CPU's check rows are of,
    /// two a segment in the linear basis.
    #[test]
    fn the_device_route_takes_the_linear_basiss_halves() {
        let (segs, i_vec) = segs_and_currents();
        let (free, none) = (GroundModel::FreeSpace, nec_solver::DeckStamps::default());
        let linear = CurrentShape::Sine;
        let input = PatternInput::of(&segs, &i_vec, FREQ, &free, linear, &none);
        assert_eq!(input.segs.len(), 2 * segs.len());
        let pts = points();
        let run = |elements: Vec<RpGpuResult>| {
            point_pattern(
                &input,
                FREQ,
                &free,
                &pts,
                true,
                DeviceOrigin::ExplicitGpu,
                1e-3,
                |_, _| Ok(elements),
            )
            .expect("pattern")
            .on_device
        };
        assert!(run(device_rows(&input.segs, &input.currents, &pts)));
        assert!(
            !run(device_rows(&segs, &i_vec, &pts)),
            "the pattern of whole segments is not this one's"
        );
    }

    fn points() -> Vec<FarFieldPoint> {
        (0..=18)
            .flat_map(|it| {
                (0..4).map(move |ip| FarFieldPoint {
                    theta_deg: it as f64 * 10.0,
                    phi_deg: ip as f64 * 90.0,
                })
            })
            .collect()
    }

    const FREQ: f64 = 10.0e6;

    /// The device's rows as the f64 pattern would give them, so the spot check
    /// lets them through. Computed before counting.
    fn device_rows(
        segs: &[Segment],
        i_vec: &[Complex64],
        pts: &[FarFieldPoint],
    ) -> Vec<RpGpuResult> {
        nec_solver::compute_radiation_pattern(segs, i_vec, FREQ, pts, &GroundModel::FreeSpace)
            .iter()
            .map(|r| RpGpuResult {
                u_theta: 0.0,
                u_phi: 0.0,
                gain_total_dbi: r.gain_total_dbi,
                gain_theta_dbi: r.gain_theta_dbi,
                gain_phi_dbi: r.gain_phi_dbi,
                axial_ratio: r.axial_ratio,
                theta_deg: r.theta_deg,
                phi_deg: r.phi_deg,
            })
            .collect()
    }

    fn integrals(f: impl FnOnce()) -> u64 {
        let before = nec_solver::power_integrals_on_this_thread();
        f();
        nec_solver::power_integrals_on_this_thread() - before
    }

    #[test]
    fn the_cpu_route_integrates_once_for_the_pattern_and_its_correction() {
        let (segs, i_vec) = segs_and_currents();
        let pts = points();
        let ground = GroundModel::SimpleFiniteGround {
            eps_r: 13.0,
            sigma: 0.005,
        };
        let n = integrals(|| {
            let got = point_pattern(
                &as_solved(&segs, &i_vec),
                FREQ,
                &ground,
                &pts,
                false,
                DeviceOrigin::ExplicitGpu,
                1e-3,
                |_, _| panic!("the CPU route does not run the device"),
            )
            .expect("pattern");
            assert_eq!(got.rows.len(), pts.len());
            assert!(!got.on_device);
            assert!(
                got.delta_db.is_some(),
                "a positive input power prices a correction"
            );
        });
        assert_eq!(n, 1, "power integrals for one CPU point");
    }

    #[test]
    fn the_device_route_integrates_once_when_its_pattern_is_printed() {
        let (segs, i_vec) = segs_and_currents();
        let pts = points();
        let rows = device_rows(&segs, &i_vec, &pts);
        let want_total = nec_solver::integrate_power(&segs, &i_vec, FREQ, &GroundModel::FreeSpace);
        let n = integrals(|| {
            let got = point_pattern(
                &as_solved(&segs, &i_vec),
                FREQ,
                &GroundModel::FreeSpace,
                &pts,
                true,
                DeviceOrigin::ExplicitGpu,
                1e-3,
                |k, total| {
                    // The kernel gets the far field's own k and the integral.
                    assert_eq!(k.to_bits(), nec_solver::farfield_wavenumber(FREQ).to_bits());
                    assert_eq!(total.to_bits(), want_total.to_bits());
                    Ok(rows)
                },
            )
            .expect("pattern");
            assert!(
                got.on_device,
                "the spot check must let the device rows through"
            );
            assert!(got.delta_db.is_some());
        });
        assert_eq!(
            n, 1,
            "power integrals for one device point, spot check included"
        );
    }

    #[test]
    fn the_device_route_integrates_once_when_it_falls_back() {
        let (segs, i_vec) = segs_and_currents();
        let pts = points();
        let n = integrals(|| {
            let got = point_pattern(
                &as_solved(&segs, &i_vec),
                FREQ,
                &GroundModel::FreeSpace,
                &pts,
                true,
                DeviceOrigin::ExplicitGpu,
                1e-3,
                |_, _| Err(RpDeclined::NoAdapter("test".to_string())),
            )
            .expect("pattern");
            assert!(!got.on_device);
            assert_eq!(got.rows.len(), pts.len());
            assert!(got.delta_db.is_some());
        });
        assert_eq!(n, 1, "power integrals for one point the device declined");
    }
}
