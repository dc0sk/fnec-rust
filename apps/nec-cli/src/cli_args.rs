use std::path::PathBuf;

use super::bench::BenchFormat;
use super::exec_profile::ExecutionMode;
use super::solve_session::{GroundSolver, PulseRhsMode, SolverMode};
use nec_solver::HallenBasis;

pub const USAGE: &str = "Usage: fnec [--solver <hallen|pulse|continuity|sinusoidal|mpie>] [--hallen-basis <pulse|linear>] [--ground-solver <rcm|sommerfeld>] [--pulse-rhs <raw|nec2>] [--exec <cpu|hybrid|gpu>] [--sin-fallback-rel-max <value>] [--hallen-residual-caveat <value>] [--experimental-solver] [--bench] [--bench-format <human|csv|json>] [--output-format <text|json|nec2d>] [--sweep-config <file.toml>] [--vars <vars.toml|vars.json>] [--loads-config <file.toml>] [--hosts <hosts.toml>] <deck.nec>\n       fnec sweep --resonance <file.nec.toml>\n       fnec converge [--factors 1,3,9] [--ends keep|centre] [--tol-pct 1] [--tol-ohm 0.5] [--solver <hallen|sinusoidal|mpie>] [--hallen-basis <pulse|linear>] [--ground-solver <rcm|sommerfeld>] [--exec <cpu|hybrid|gpu>] [--vars <vars.toml|vars.json>] [--output-format <text|json>] <deck.nec>\n       fnec project convert <in.toml|in.md> [out.md|out.toml]\n       fnec taper --sections \"<dia1>,<len1> <dia2>,<len2> ...\"\n       fnec match (--z <R>[+-]j<X> --freq <MHz> | <deck.nec> [solve options]) [--target <R>[+-]j<X>] [--output-format <text|json>]\n       fnec worker --stdio\n       fnec calibrate [--print-key]\n       fnec nec2d-kernel < files.tmp  (4nec2's kernel: two paths on stdin)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Text,
    Json,
    /// NEC-2D's report layout, as 4nec2 reads its kernel's output (PAR-011).
    Nec2d,
}

impl OutputFormat {
    /// The grid tables a run in this format prints, so the solve builds those and
    /// no others (FND-359): JSON carries feedpoint impedances only.
    pub(crate) fn point_tables(self) -> super::solve_session::PointTables {
        match self {
            OutputFormat::Json => super::solve_session::PointTables::FeedpointsOnly,
            OutputFormat::Text | OutputFormat::Nec2d => super::solve_session::PointTables::All,
        }
    }

    /// Whether this format prints the pattern's field components, which the
    /// device's far-field kernel does not keep (FND-357): a NEC-2D report prints
    /// E_θ and E_φ, so its pattern runs on the CPU while its solve may run on the
    /// device. Decided here, beside [`Self::point_tables`], and read by the point.
    pub(crate) fn pattern_fields(self) -> super::solve_session::PatternFields {
        match self {
            OutputFormat::Nec2d => super::solve_session::PatternFields::Components,
            OutputFormat::Text | OutputFormat::Json => {
                super::solve_session::PatternFields::GainsOnly
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ParsedArgs {
    pub solver_mode: SolverMode,
    /// `--hallen-basis`: the Hallén current expansion asked for (FND-504), or
    /// `None` when the flag is absent; `main` resolves it once to
    /// [`nec_solver::DEFAULT_HALLEN_BASIS`].
    pub hallen_basis: Option<HallenBasis>,
    pub ground_solver: GroundSolver,
    pub pulse_rhs_mode: PulseRhsMode,
    pub execution_mode: ExecutionMode,
    pub enable_benchmarking: bool,
    pub bench_format: BenchFormat,
    pub output_format: OutputFormat,
    pub sweep_config_path: Option<PathBuf>,
    pub vars_path: Option<PathBuf>,
    pub loads_config_path: Option<PathBuf>,
    pub sin_fallback_rel_max_cli: Option<f64>,
    /// `--hallen-residual-caveat`: the FND-302 caveat's threshold, over
    /// `FNEC_HALLEN_REL_RESIDUAL_CAVEAT` and the 1e-5 default.
    pub hallen_residual_caveat_cli: Option<f64>,
    pub hosts_path: Option<PathBuf>,
    /// `--deck-bytes`: the 4nec2 kernel's own argument (FND-489), not in USAGE.
    /// The deck is read as bytes, not UTF-8 (`deck_bytes`), and the NEC-2D
    /// report maps them back, so a comment reaches the `.out` as the deck held it.
    pub deck_bytes: bool,
    pub path: PathBuf,
}

/// Why `--solver pulse|continuity` needs `--experimental-solver` (FND-080).
pub const UNVALIDATED_SOLVER_CAVEAT: &str = "UNVALIDATED SOLVER: the pulse and continuity bases have never produced a correct dipole impedance (16+j47 ohm with --pulse-rhs raw, -346-j988 ohm with the default nec2 scaling, against nec2c's 79+j46); treat these numbers as experimental output, not a result. Use --solver hallen, sinusoidal or mpie for results (FND-080)";

/// The value after `--hallen-basis`, or the usage error for a missing or unknown
/// one. Shared with `converge`'s own parser, so the two texts cannot drift.
pub(crate) fn parse_hallen_basis(value: Option<&String>) -> Result<HallenBasis, String> {
    let alt = HallenBasis::FLAG_ALTERNATION;
    let value =
        value.ok_or_else(|| format!("missing value after --hallen-basis (expected: {alt})"))?;
    HallenBasis::from_flag(value)
        .ok_or_else(|| format!("invalid --hallen-basis value '{value}' (expected: {alt})"))
}

/// The usage refusals of `--hallen-basis` (FND-504), after every other one:
/// the flag belongs to the Hallén solver alone (the sinusoidal solver is pinned
/// to the pulse basis for good, the MPIE and experimental solvers have no Hallén
/// basis), and the linear basis is not implemented with the Sommerfeld
/// correction. Shared with `converge`'s parser.
pub(crate) fn hallen_basis_refusal(
    hallen_basis: Option<HallenBasis>,
    solver_mode: SolverMode,
    ground_solver: GroundSolver,
) -> Result<(), String> {
    if hallen_basis.is_some() && solver_mode != SolverMode::Hallen {
        return Err(format!(
            "--hallen-basis applies to --solver hallen only (got --solver {})",
            solver_mode.as_flag()
        ));
    }
    if hallen_basis == Some(HallenBasis::Linear) && ground_solver == GroundSolver::Sommerfeld {
        return Err(
            "--hallen-basis linear is not implemented with --ground-solver sommerfeld (FND-504)"
                .to_string(),
        );
    }
    Ok(())
}

/// The one line `--hallen-basis linear` prints before a solve (FND-504).
pub(crate) const LINEAR_BASIS_INFO: &str =
    "info: --hallen-basis linear is experimental (FND-504, FND-505)";

pub fn parse_args(args: &[String]) -> Result<ParsedArgs, String> {
    let mut solver_mode = SolverMode::Hallen;
    let mut hallen_basis: Option<HallenBasis> = None;
    let mut ground_solver = GroundSolver::Rcm;
    let mut pulse_rhs_mode = PulseRhsMode::Nec2;
    let mut execution_mode = ExecutionMode::Cpu;
    let mut enable_benchmarking = false;
    let mut bench_format = BenchFormat::Human;
    let mut output_format = OutputFormat::Text;
    let mut sweep_config_path: Option<PathBuf> = None;
    let mut vars_path: Option<PathBuf> = None;
    let mut loads_config_path: Option<PathBuf> = None;
    let mut sin_fallback_rel_max_cli: Option<f64> = None;
    let mut hallen_residual_caveat_cli: Option<f64> = None;
    let mut hosts_path: Option<PathBuf> = None;
    let mut deck_path: Option<PathBuf> = None;
    let mut experimental_solver = false;
    let mut deck_bytes = false;

    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--solver" => {
                i += 1;
                if i >= args.len() {
                    return Err(format!(
                        "missing value after --solver (expected: {})",
                        SolverMode::flag_alternation()
                    ));
                }
                solver_mode = SolverMode::from_flag(&args[i]).ok_or_else(|| {
                    format!(
                        "invalid --solver value '{}' (expected: {})",
                        args[i],
                        SolverMode::flag_alternation()
                    )
                })?;
            }
            "--hallen-basis" => {
                i += 1;
                hallen_basis = Some(parse_hallen_basis(args.get(i))?);
            }
            "--ground-solver" => {
                i += 1;
                if i >= args.len() {
                    return Err(
                        "missing value after --ground-solver (expected: rcm|sommerfeld)"
                            .to_string(),
                    );
                }
                ground_solver = match args[i].as_str() {
                    "rcm" => GroundSolver::Rcm,
                    "sommerfeld" => GroundSolver::Sommerfeld,
                    other => {
                        return Err(format!(
                            "invalid --ground-solver value '{other}' (expected: rcm|sommerfeld)"
                        ))
                    }
                };
            }
            "--pulse-rhs" => {
                i += 1;
                if i >= args.len() {
                    return Err("missing value after --pulse-rhs (expected: raw|nec2)".to_string());
                }
                pulse_rhs_mode = match args[i].as_str() {
                    "raw" => PulseRhsMode::Raw,
                    "nec2" => PulseRhsMode::Nec2,
                    other => {
                        return Err(format!(
                            "invalid --pulse-rhs value '{other}' (expected: raw|nec2)"
                        ))
                    }
                };
            }
            "--exec" => {
                i += 1;
                if i >= args.len() {
                    return Err("missing value after --exec (expected: cpu|hybrid|gpu)".to_string());
                }
                execution_mode = match args[i].as_str() {
                    "cpu" => ExecutionMode::Cpu,
                    "hybrid" => ExecutionMode::Hybrid,
                    "gpu" => ExecutionMode::Gpu,
                    other => {
                        return Err(format!(
                            "invalid --exec value '{other}' (expected: cpu|hybrid|gpu)"
                        ))
                    }
                };
            }
            "--allow-noncollinear-hallen" => {
                // flag removed in phase-1 simplification — silently ignore for backward compat
            }
            "--ex3-i4-mode" => {
                // flag removed in phase-1 simplification — silently ignore for backward compat
                i += 1; // skip the value argument
            }
            "--bench" => {
                enable_benchmarking = true;
            }
            "--experimental-solver" => {
                experimental_solver = true;
            }
            "--deck-bytes" => {
                deck_bytes = true;
            }
            "--bench-format" => {
                i += 1;
                if i >= args.len() {
                    return Err(
                        "missing value after --bench-format (expected: human|csv|json)".to_string(),
                    );
                }
                bench_format = match args[i].as_str() {
                    "human" => BenchFormat::Human,
                    "csv" => BenchFormat::Csv,
                    "json" => BenchFormat::Json,
                    other => {
                        return Err(format!(
                            "invalid --bench-format value '{other}' (expected: human|csv|json)"
                        ))
                    }
                };
                if bench_format != BenchFormat::Human {
                    enable_benchmarking = true;
                }
            }
            "--output-format" => {
                i += 1;
                if i >= args.len() {
                    return Err(
                        "missing value after --output-format (expected: text|json|nec2d)"
                            .to_string(),
                    );
                }
                output_format = match args[i].as_str() {
                    "text" => OutputFormat::Text,
                    "json" => OutputFormat::Json,
                    "nec2d" => OutputFormat::Nec2d,
                    other => {
                        return Err(format!(
                            "invalid --output-format value '{other}' (expected: text|json|nec2d)"
                        ))
                    }
                };
            }
            "--sweep-config" => {
                i += 1;
                if i >= args.len() {
                    return Err(
                        "missing value after --sweep-config (expected: path to .toml file)"
                            .to_string(),
                    );
                }
                sweep_config_path = Some(PathBuf::from(&args[i]));
            }
            "--vars" => {
                i += 1;
                if i >= args.len() {
                    return Err(
                        "missing value after --vars (expected: path to .toml or .json file)"
                            .to_string(),
                    );
                }
                vars_path = Some(PathBuf::from(&args[i]));
            }
            "--loads-config" => {
                i += 1;
                if i >= args.len() {
                    return Err(
                        "missing value after --loads-config (expected: path to .toml file)"
                            .to_string(),
                    );
                }
                loads_config_path = Some(PathBuf::from(&args[i]));
            }
            "--hosts" => {
                i += 1;
                if i >= args.len() {
                    return Err(
                        "missing value after --hosts (expected: path to hosts.toml file)"
                            .to_string(),
                    );
                }
                hosts_path = Some(PathBuf::from(&args[i]));
            }
            "--sin-fallback-rel-max" => {
                i += 1;
                if i >= args.len() {
                    return Err(
                        "missing value after --sin-fallback-rel-max (expected: positive number)"
                            .to_string(),
                    );
                }
                let raw = &args[i];
                let parsed = raw.parse::<f64>().map_err(|_| {
                    format!(
                        "invalid --sin-fallback-rel-max value '{raw}' (expected: positive number)"
                    )
                })?;
                if !parsed.is_finite() || parsed <= 0.0 {
                    return Err(format!(
                        "invalid --sin-fallback-rel-max value '{raw}' (expected: positive number)"
                    ));
                }
                sin_fallback_rel_max_cli = Some(parsed);
            }
            "--hallen-residual-caveat" => {
                i += 1;
                if i >= args.len() {
                    return Err(
                        "missing value after --hallen-residual-caveat (expected: positive number)"
                            .to_string(),
                    );
                }
                let raw = &args[i];
                hallen_residual_caveat_cli = Some(
                    nec_solver::validate::parse_residual_caveat_threshold(raw).ok_or_else(
                        || {
                            format!(
                            "invalid --hallen-residual-caveat value '{raw}' (expected: positive \
                             number)"
                        )
                        },
                    )?,
                );
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown option: {flag}"));
            }
            path => {
                if deck_path.is_some() {
                    return Err(format!("unexpected extra argument: {path}"));
                }
                deck_path = Some(PathBuf::from(path));
            }
        }
        i += 1;
    }

    let path = deck_path.ok_or_else(|| "missing deck path".to_string())?;
    // FND-489: only the NEC-2D writer maps the deck's bytes back; any other
    // report would print them as private-use characters. And a `--vars` value
    // is UTF-8 text that would land among the deck's code-page bytes.
    if deck_bytes && output_format != OutputFormat::Nec2d {
        return Err(
            "--deck-bytes is the 4nec2 kernel's own argument and needs --output-format nec2d"
                .to_string(),
        );
    }
    if deck_bytes && vars_path.is_some() {
        return Err(
            "--deck-bytes is the 4nec2 kernel's own argument and is refused with --vars: \
             a substituted value is UTF-8 text, the deck's bytes are not"
                .to_string(),
        );
    }
    // FND-080: the pulse bases run only on explicit request. They are kept for
    // experiment, and nothing about their output may read as a validated result.
    if matches!(solver_mode, SolverMode::Pulse | SolverMode::Continuity) && !experimental_solver {
        return Err(format!(
            "--solver {} is not a validated solver and runs only with --experimental-solver. \
             {UNVALIDATED_SOLVER_CAVEAT}",
            if solver_mode == SolverMode::Pulse {
                "pulse"
            } else {
                "continuity"
            }
        ));
    }
    hallen_basis_refusal(hallen_basis, solver_mode, ground_solver)?;
    Ok(ParsedArgs {
        solver_mode,
        hallen_basis,
        ground_solver,
        pulse_rhs_mode,
        execution_mode,
        enable_benchmarking,
        bench_format,
        output_format,
        sweep_config_path,
        vars_path,
        loads_config_path,
        sin_fallback_rel_max_cli,
        hallen_residual_caveat_cli,
        hosts_path,
        deck_bytes,
        path,
    })
}
