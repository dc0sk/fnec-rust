// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

#[cfg(windows)]
mod ansi;
mod bench;
mod cli_args;
mod converge_cmd;
mod deck_bytes;
mod device_pattern;
mod exec_calibration;
mod exec_profile;
mod json_write;
mod kernel;
mod laplace_config;
mod match_cmd;
mod nec2d_out;
mod project_cmd;
mod resonance_search;
mod solve_session;
mod sweep_config;
mod vars_config;
mod warnings;

use bench::{emit_bench_csv_header, emit_bench_record, run_exec_label, BenchFormat, BenchStatus};
use cli_args::{parse_args, OutputFormat, ParsedArgs, USAGE};
use exec_profile::{
    auto_off_the_device, auto_select_execution_mode, basis_off_the_device,
    detect_compatibility_profile, CompatibilityProfile, ExecutionMode, DEVICE_BASIS_REMEDY,
};
use nec_model::card::Card;
use nec_model::{run_validators, DeckValidator, DiagnosticLevel, ValidationDiagnostic};
use nec_parser::parse;
use nec_solver::{
    build_excitation, ground_model_from_deck, rp_card_points, wire_endpoints_from_segs,
    FarFieldPoint,
};
use nec_worker::{
    encode_deck, HostsConfig, TaskMessage, TaskResult, WorkerPool, WorkerSolverConfig,
};
use solve_session::{
    frequencies_from_fr, solve_frequency_point, sommerfeld_requested, BenchRecord,
    FrequencySolveResult, GroundSolver, PointOutput, SolverMode, SweepFeedpoint, SweepPointSummary,
    SINUSOIDAL_REL_RESIDUAL_MAX_DEFAULT,
};
use std::process::ExitCode;
use std::time::Instant;
use warnings::{
    warn_near_field_inside_wires, warn_near_field_without_reflection, warn_pulse_mode_experimental,
};

/// The version and the commit this binary was built from (`build.rs`): `0.23.0
/// (16a7d56c1d2e)`, `-dirty` when fnec's inputs differed from it, `(unknown)`
/// outside a git checkout. What `--version` prints and the report header names.
pub(crate) const VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("FNEC_BUILD_COMMIT"),
    ")"
);

/// One feedpoint's JSON fields — `tag` through `z_arg_deg`, no braces — the one
/// writer for both a record's top level and each element of its `feedpoints`.
///
/// Every float through [`json_write::json_f64`] (FND-429), and `|Z|` by `hypot`:
/// `sqrt(re² + im²)` is infinite for a finite `|Z|` above about 1.3e154.
fn feedpoint_json_fields(tag: usize, seg: usize, z_re: f64, z_im: f64) -> String {
    use json_write::json_f64;
    let z_abs = z_re.hypot(z_im);
    let z_arg_deg = z_im.atan2(z_re).to_degrees();
    format!(
        "\"tag\":{tag},\"seg\":{seg},\"z_re\":{},\"z_im\":{},\"z_abs\":{},\"z_arg_deg\":{}",
        json_f64(z_re),
        json_f64(z_im),
        json_f64(z_abs),
        json_f64(z_arg_deg)
    )
}

/// A record's `input_impedance` object (`,"input_impedance":{…}`) for point `i` of
/// the table, every float through [`json_write::json_f64`] (FND-429).
fn input_impedance_json(t: &nec_report::InputImpedanceTable, i: usize) -> String {
    use json_write::{json_f64, json_str};
    let (src, zn) = (t.source(), t.normalized(i));
    format!(
        ",\"input_impedance\":{{\"feedpoint_index\":{},\"source_tag\":{},\
         \"source_seg\":{},\"source_abs_seg\":{},\"normalization_ohms\":{},\
         \"normalized_to\":{},\"zn_re\":{},\"zn_im\":{},\"zn_abs\":{}}}",
        t.feed_index,
        src.tag,
        src.seg,
        src.abs_seg,
        json_f64(t.factor),
        json_str(t.normalized_to),
        json_f64(zn.re),
        json_f64(zn.im),
        json_f64(zn.norm())
    )
}

/// Print every point a sweep computed, and report the ones that failed.
///
/// Returns the indices of the points that failed, so the caller can exit non-zero
/// after the output rather than instead of it, and name them.
///
/// **The policy changed here (FND-101/FND-102 follow-up).** This loop used to
/// `return ExitCode::FAILURE` on the first `Err`, so a sweep that lost one point
/// threw away every point after it — and when a distributed run drained its
/// worker pool, the first result was already an error and the invocation printed
/// *nothing at all*, having solved most of the sweep. A point that computed is as
/// true as it was a moment earlier; the GUI has kept its points on a failed sweep
/// since FND-033, and this brings the CLI to the same answer.
///
/// Failures go to stderr as they are met, results to stdout, and the exit code
/// still says the run was not clean — so a script that checks the status is
/// unaffected, while a human gets the 499 points that worked.
#[allow(clippy::too_many_arguments)]
fn emit_sweep_points(
    solved: &mut [(
        usize,
        Result<FrequencySolveResult, solve_session::PointFailure>,
        u128,
    )],
    output_format: OutputFormat,
    sweep_rows: &mut Vec<SweepPointSummary>,
    nec2d_points: &mut Vec<nec2d_out::SolvedPoint>,
    enable_benchmarking: bool,
    bench_format: BenchFormat,
    bench_target: &str,
    bench_deck: &str,
    bench_solver: &str,
    // Whether the MPIE solved the run: it has the surface wave in every solve.
    mpie: bool,
    // The run's schedule, `run_exec` (FND-478): one value for every record.
    run_exec: &str,
) -> Vec<usize> {
    let mut failed = Vec::new();
    for (fidx, result, elapsed_ms) in solved.iter_mut() {
        let (fidx, elapsed_ms) = (*fidx, *elapsed_ms);
        let solved_point = match result {
            Ok(v) => v,
            Err(e) => {
                // Report and carry on. Returning here is what discarded the rest
                // of the sweep.
                eprintln!("error: {e}");
                failed.push(fidx);
                // A failed point is a `fail` record, not a missing one, so a
                // benchmark compare can count it (FND-467).
                if enable_benchmarking {
                    emit_bench_record(
                        bench_format,
                        bench_target,
                        bench_deck,
                        bench_solver,
                        fidx + 1,
                        BenchStatus::Fail,
                        elapsed_ms,
                        &e.bench,
                        run_exec,
                    );
                }
                continue;
            }
        };

        if output_format == OutputFormat::Text {
            if fidx > 0 {
                println!();
            }
            print!("{}", solved_point.report.text());
        }
        if output_format == OutputFormat::Nec2d {
            // Moved, not cloned: the report is held by `nec2d_points` from here
            // on, and a clone beside the original doubled it (FND-332).
            match std::mem::replace(&mut solved_point.report, PointOutput::Text(String::new())) {
                PointOutput::Tables(point) => {
                    nec2d_points.push(nec2d_out::SolvedPoint {
                        report: *point,
                        elapsed_s: elapsed_ms as f64 / 1000.0,
                        on_device: solved_point.ran_on_gpu,
                        surface_wave: mpie || solved_point.sommerfeld_outcome.in_the_solve(),
                    });
                }
                PointOutput::Text(_) => {
                    eprintln!("error: --output-format nec2d: a remote point carries no tables");
                    failed.push(fidx);
                }
            }
        }
        // A record per solved point, rendered after the sweep from these rows
        // (`json_document`), so a record and the input-impedance table it carries
        // come from one list (FND-314).
        if let Some(summary) = solved_point.sweep_summary.take() {
            sweep_rows.push(summary);
        }
        eprintln!("{}", solved_point.diag_line);

        if enable_benchmarking {
            // `run` is the point's 1-based index in the whole sweep, not a
            // repeat. The status is read from `failed`, the list the exit code
            // is read from, so a point the nec2d branch above refused is a
            // `fail` record, never an `ok` one beside a failing exit (FND-467).
            let status = if failed.last() == Some(&fidx) {
                BenchStatus::Fail
            } else {
                BenchStatus::Ok
            };
            emit_bench_record(
                bench_format,
                bench_target,
                bench_deck,
                bench_solver,
                fidx + 1,
                status,
                elapsed_ms,
                &solved_point.bench,
                run_exec,
            );
        }
        // What the run-level lines read stays; the tables go now, so a sweep
        // holds one batch of them and not every frequency's (FND-332).
        solved_point.report = PointOutput::Text(String::new());
    }
    failed
}

/// The sweep's closing text sections — `SWEEP_POINTS` and, when the deck's EX
/// I4 asks for it, `INPUT_IMPEDANCE` (FND-309) — through the one renderer both
/// routes share, with the warnings it raises sent to stderr.
fn print_sweep_sections(
    deck: &nec_model::deck::NecDeck,
    segs: &[nec_solver::Segment],
    sweep_rows: &[SweepPointSummary],
    failed: &[usize],
    freqs_hz: &[f64],
) {
    let sections = nec_report::render_sweep_sections(
        &sweep_points(sweep_rows),
        input_impedance_request(deck, segs),
        &failed_mhz(failed, freqs_hz),
    );
    for w in &sections.warnings {
        eprintln!("warning: {w}");
    }
    print!("{}", sections.text);
}

/// The sweep's rows in the renderer's terms.
fn sweep_points(sweep_rows: &[SweepPointSummary]) -> Vec<nec_report::SweepPoint> {
    sweep_rows
        .iter()
        .map(|r| nec_report::SweepPoint {
            freq_mhz: r.freq_mhz,
            feeds: r
                .feedpoints
                .iter()
                .map(|f| nec_report::SweepFeed {
                    tag: f.tag,
                    seg: f.seg,
                    abs_seg: f.abs_seg,
                    z: num_complex::Complex64::new(f.z_re, f.z_im),
                })
                .collect(),
        })
        .collect()
}

/// The frequencies (MHz) of the points that failed.
fn failed_mhz(failed: &[usize], freqs_hz: &[f64]) -> Vec<f64> {
    failed
        .iter()
        .filter_map(|&i| freqs_hz.get(i))
        .map(|f| f / 1e6)
        .collect()
}

/// The `--output-format json` document — one record per solved point — and the
/// warnings it raises. Each record carries `input_impedance` when the deck's EX
/// I4 asks for the table and the text report would print it (FND-314): the same
/// [`nec_report::input_impedance_table`] decision, so text and JSON cannot pick a
/// different source or factor. Both routes print through this.
fn json_document(
    deck: &nec_model::deck::NecDeck,
    segs: &[nec_solver::Segment],
    sweep_rows: &[SweepPointSummary],
    failed: &[usize],
    freqs_hz: &[f64],
) -> (String, Vec<String>) {
    let points = sweep_points(sweep_rows);
    let (table, warnings) = match nec_report::input_impedance_table(
        &points,
        input_impedance_request(deck, segs),
        &failed_mhz(failed, freqs_hz),
    ) {
        nec_report::InputImpedanceOutcome::NoTable => (None, Vec::new()),
        nec_report::InputImpedanceOutcome::Omitted(w) => (None, vec![w]),
        nec_report::InputImpedanceOutcome::Table(t) => (Some(t), Vec::new()),
    };
    let records = sweep_rows
        .iter()
        .enumerate()
        .map(|(i, summary)| {
            // The unvalidated-solver caveat travels in the record itself, so a
            // consumer that never reads stderr still sees it (FND-080). Absent for
            // every validated solver: their records are unchanged.
            let caveat = summary
                .caveat
                .as_ref()
                .map(|c| format!(",\"caveat\":{}", json_write::json_str(c)))
                .unwrap_or_default();
            // How a real ground was solved at this point, the `diag:` line's value
            // (FND-488). Absent without one, like `caveat`.
            let gsolver = summary
                .gsolver
                .map(|g| format!(",\"gsolver\":{}", json_write::json_str(g)))
                .unwrap_or_default();
            // The Hallén basis the point answered in, confirmed (FND-504): after
            // `gsolver`, before `feedpoints`; absent for a solver with none.
            let hallen_basis = summary
                .hallen_basis
                .map(|b| format!(",\"hallen_basis\":{}", json_write::json_str(b.label())))
                .unwrap_or_default();
            // Every feedpoint, always present, in the text report's order
            // (FND-291). The top-level fields stay the first feedpoint's, so a
            // consumer that reads `records[i]["z_re"]` is unchanged, and the array
            // keeps one record per frequency. Both are written by
            // `feedpoint_json_fields`, so the first element and the top level
            // cannot disagree on a digit.
            let feedpoints = summary
                .feedpoints
                .iter()
                .map(|f| format!("{{{}}}", feedpoint_json_fields(f.tag, f.seg, f.z_re, f.z_im)))
                .collect::<Vec<_>>()
                .join(",");
            // Last, so the record's existing prefix is byte-stable. The table's
            // rows are `points`', which are these rows in order.
            let input_impedance = table
                .as_ref()
                .map(|t| input_impedance_json(t, i))
                .unwrap_or_default();
            format!(
                "{{\"freq_mhz\":{freq_mhz},{fields}{caveat}{gsolver}{hallen_basis},\"feedpoints\":[{feedpoints}]{input_impedance}}}",
                freq_mhz = json_write::json_f64(summary.freq_mhz),
                fields = feedpoint_json_fields(summary.tag, summary.seg, summary.z_re, summary.z_im),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    (format!("[{records}]"), warnings)
}

/// Print [`json_document`], its warnings to stderr.
fn print_json_document(
    deck: &nec_model::deck::NecDeck,
    segs: &[nec_solver::Segment],
    sweep_rows: &[SweepPointSummary],
    failed: &[usize],
    freqs_hz: &[f64],
) {
    let (doc, warnings) = json_document(deck, segs, sweep_rows, failed, freqs_hz);
    for w in &warnings {
        eprintln!("warning: {w}");
    }
    println!("{doc}");
}

/// The deck's input-impedance print (`nec_solver::input_impedance_print`) in the
/// renderer's terms: the source keyed by the absolute segment it resolves to, the
/// key of its FEEDPOINTS row (FND-305).
fn input_impedance_request(
    deck: &nec_model::deck::NecDeck,
    segs: &[nec_solver::Segment],
) -> Option<nec_report::InputImpedanceRequest> {
    let p = nec_solver::input_impedance_print(deck)?;
    Some(nec_report::InputImpedanceRequest {
        abs_seg: p.source_abs_seg(segs)?,
        norm: match p.norm {
            nec_solver::ImpedanceNorm::Fixed(f) => nec_report::InputImpedanceNorm::Fixed(f),
            nec_solver::ImpedanceNorm::Max => nec_report::InputImpedanceNorm::Max,
        },
    })
}

/// The arguments as text, or the refusal for the first that is not valid Unicode
/// (FND-433). `std::env::args()` panicked on one, exit 101, before anything ran.
/// The program's own name (slot 0) is never refused: it is kept lossy, and only
/// indexes the vector — the profile is read from the raw name. Every later
/// argument is a path or a value, and a lossy one names a file that does not
/// exist, so it is refused as a usage error, quoted with `Debug` so a control
/// character in it cannot break the line (FND-431's class).
fn utf8_args(raw: Vec<std::ffi::OsString>) -> Result<Vec<String>, String> {
    raw.into_iter()
        .enumerate()
        .map(|(i, a)| {
            if i == 0 {
                return Ok(a.to_string_lossy().into_owned());
            }
            a.into_string().map_err(|a| {
                format!(
                    "argument {i} is not valid Unicode: {:?}; fnec reads its arguments \
                     as UTF-8 text; if this is a file name, rename the file",
                    a.to_string_lossy()
                )
            })
        })
        .collect()
}

/// The subcommands that `main` dispatches, each with the usage its `--help` prints.
/// `USAGE` lists the same ones; `the_help_table_and_usage_name_the_same_subcommands`
/// holds the two together.
const SUBCOMMANDS: [(&str, &str); 8] = [
    ("sweep", SWEEP_USAGE),
    ("converge", converge_cmd::CONVERGE_USAGE),
    ("project", project_cmd::PROJECT_USAGE),
    ("taper", TAPER_USAGE),
    ("match", match_cmd::MATCH_USAGE),
    ("worker", WORKER_USAGE),
    ("calibrate", exec_calibration::CALIBRATE_USAGE),
    ("nec2d-kernel", kernel::KERNEL_USAGE),
];

const SWEEP_USAGE: &str = "Usage: fnec sweep --resonance <file.nec.toml>\n\
     The .nec.toml file must contain [search] and [deck] tables.";

const TAPER_USAGE: &str = "Usage: fnec taper --sections \"<dia1>,<len1> <dia2>,<len2> ...\"\n\
     Sections run from the element centre outward (diameter,length pairs,\n\
     one consistent unit). Prints the Leeson equivalent uniform element.";

const WORKER_USAGE: &str = "Usage: fnec worker --stdio\n\
     Solves the points a controller sends on stdin and answers on stdout. `fnec --hosts`\n\
     starts it over SSH; it is not run by hand.";

/// The usage to print when `--help` or `-h` stands anywhere among the arguments: the
/// subcommand's own, or the whole program's. No option takes a value spelled so; a file
/// of that name is reached as `./-h`.
fn help_asked(args: &[String]) -> Option<&'static str> {
    let rest = args.get(1..)?;
    if !rest.iter().any(|a| a == "--help" || a == "-h") {
        return None;
    }
    let sub = SUBCOMMANDS.iter().find(|(name, _)| *name == rest[0]);
    Some(sub.map_or(USAGE, |(_, usage)| usage))
}

fn main() -> ExitCode {
    let raw: Vec<std::ffi::OsString> = std::env::args_os().collect();
    // From the raw name, so a name that is not valid Unicode is `Native` rather
    // than whatever its lossy form happens to match (FND-433).
    let profile = detect_compatibility_profile(
        raw.first()
            .map(std::ffi::OsString::as_os_str)
            .unwrap_or("fnec".as_ref()),
    );
    // Before anything else, the kernel route included: a usage error, exit 2,
    // with no usage dump to bury the one line that says which argument.
    let args = match utf8_args(raw) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    let exec_flag_explicitly_set = args.iter().any(|arg| arg == "--exec");

    // Help asked for anywhere is the answer, before anything is read or started: a
    // worker or a kernel would wait on stdin (FND-577).
    if let Some(usage) = help_asked(&args) {
        println!("fnec {}", VERSION);
        println!("{usage}");
        return ExitCode::SUCCESS;
    }

    // PAR-011: 4nec2 runs its kernel with no arguments and the two file names on
    // stdin. Under one of the kernel's names that is the kernel contract; with a
    // deck argument the same name is plain fnec.
    if args.get(1).map(String::as_str) == Some("nec2d-kernel")
        || (args.len() == 1 && profile == CompatibilityProfile::FourNec2DropIn)
    {
        return kernel::run();
    }

    if args.len() < 2 {
        eprintln!("fnec {}", VERSION);
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }

    // An asked-for version, like help, is an answer, not an error: stdout, exit 0. Both
    // used to be "unknown option", exit 2, with the usage on stderr — whose first
    // line, `fnec <version>`, a release smoke test read as a version report (FND-169).
    if matches!(args[1].as_str(), "--version" | "-V") {
        println!("fnec {}", VERSION);
        return ExitCode::SUCCESS;
    }

    // --- sweep subcommand ---------------------------------------------------
    if args.get(1).map(String::as_str) == Some("sweep") {
        return run_sweep_subcommand(&args);
    }
    // ------------------------------------------------------------------------

    // --- converge subcommand (GAP-012: the convergence-study helper) --------
    if args.get(1).map(String::as_str) == Some("converge") {
        return converge_cmd::run(&args);
    }
    // ------------------------------------------------------------------------

    // --- project subcommand -------------------------------------------------
    // GAP-015's "explicit CLI entry points", which were never written (FND-006),
    // and the reason `nec_project` was a dependency nothing imported (FND-016).
    if args.get(1).map(String::as_str) == Some("project") {
        return project_cmd::run(&args);
    }
    // ------------------------------------------------------------------------

    // --- calibrate subcommand -----------------------------------------------
    // This host's CPU/GPU crossover, for the automatic --exec pick.
    if args.get(1).map(String::as_str) == Some("calibrate") {
        return exec_calibration::run(&args);
    }
    // ------------------------------------------------------------------------

    // --- worker subcommand --------------------------------------------------
    if args.get(1).map(String::as_str) == Some("worker") {
        return run_worker_subcommand();
    }
    // ------------------------------------------------------------------------

    // --- taper subcommand (Leeson step-tapered-radius correction) -----------
    if args.get(1).map(String::as_str) == Some("taper") {
        return run_taper_subcommand(&args);
    }
    // ------------------------------------------------------------------------

    // --- match subcommand (L-network matching, GAP-012 / BL-IMPR-017) --------
    if args.get(1).map(String::as_str) == Some("match") {
        return match_cmd::run(&args);
    }
    // ------------------------------------------------------------------------

    let ParsedArgs {
        solver_mode,
        hallen_basis,
        ground_solver,
        pulse_rhs_mode,
        mut execution_mode,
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
    } = match parse_args(&args) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("fnec {}", VERSION);
            eprintln!("{USAGE}");
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    // The basis this mode solves in, resolved once (FND-504): every solve below is
    // handed this value, each confirms what it answered in against it, and the
    // caveats describe it.
    let basis_named = hallen_basis.is_some();
    let hallen_basis = solve_session::mode_basis(solver_mode, hallen_basis);
    // The device solves one basis, so in the other every mode runs on the CPU, and
    // each says so once in its own words.
    let off_the_device = basis_off_the_device(hallen_basis, basis_named);

    // Optional fnec-specific Laplace-domain loads (--loads-config <file.toml>).
    let laplace_loads = match loads_config_path {
        Some(ref p) => match laplace_config::load_laplace_loads(p) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::from(2);
            }
        },
        None => Vec::new(),
    };

    // Enable GPU benchmarking if --bench flag is set
    if enable_benchmarking {
        std::env::set_var("FNEC_GPU_BENCH", "1");
    }

    let sin_fallback_rel_max = if let Some(v) = sin_fallback_rel_max_cli {
        v
    } else if let Some(raw) = match nec_solver::validate::env_override("FNEC_SIN_FALLBACK_REL_MAX")
    {
        Ok(raw) => raw,
        Err(e) => {
            // Not valid Unicode: refused as a malformed value is (FND-436).
            eprintln!("fnec {}", VERSION);
            eprintln!("{USAGE}");
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    } {
        match raw.parse::<f64>() {
            Ok(v) if v.is_finite() && v > 0.0 => v,
            _ => {
                eprintln!("fnec {}", VERSION);
                eprintln!("{USAGE}");
                eprintln!(
                    "error: invalid FNEC_SIN_FALLBACK_REL_MAX='{raw}' (expected: positive number)"
                );
                return ExitCode::from(2);
            }
        }
    } else {
        SINUSOIDAL_REL_RESIDUAL_MAX_DEFAULT
    };
    // The FND-302 caveat's threshold: the flag, else the environment, else 1e-5,
    // with the same precedence and refusal as `--sin-fallback-rel-max`.
    let hallen_residual_caveat = match hallen_residual_caveat_cli
        .map_or_else(nec_solver::validate::residual_caveat_threshold, Ok)
    {
        Ok(v) => v,
        Err(e) => {
            eprintln!("fnec {}", VERSION);
            eprintln!("{USAGE}");
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };

    // FND-489: as 4nec2's kernel (`--deck-bytes`), the deck's bytes as they
    // stand, each byte above 0x7F one private-use character that the NEC-2D
    // print maps back; everywhere else UTF-8, and anything else refused.
    let read = if deck_bytes {
        std::fs::read(&path)
            .map(|b| deck_bytes::deck_file_text(&b))
            .map_err(|e| e.to_string())
    } else {
        // FND-498: a deck that is not UTF-8 is refused naming its line and byte.
        nec_parser::read_deck(&path).map_err(|e| e.to_string())
    };
    let input = match read {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read '{}': {e}", path.display());
            return ExitCode::FAILURE;
        }
    };

    let input = if let Some(ref vp) = vars_path {
        let vars = match vars_config::load_vars(vp) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        };
        match nec_parser::template::substitute(&input, &vars) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        input
    };

    let result = match parse(&input) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };

    for warning in &result.warnings {
        eprintln!("warning: {warning}");
    }

    let deck = &result.deck;
    // How a real ground is solved, resolved once too. As 4nec2's kernel the deck's own digit
    // says it, as it does to NEC-2: GN 0 is the reflection coefficient, GN 2 Sommerfeld's.
    let ground_solver = GroundSolver::or_default(
        ground_solver.or_else(|| {
            let gn = deck.cards.iter().rev().find_map(|c| match c {
                nec_model::card::Card::Gn(g) => Some(g.ground_type),
                _ => None,
            });
            (deck_bytes && gn == Some(0)).then_some(GroundSolver::Rcm)
        }),
        hallen_basis,
    );

    let run_start = std::time::Instant::now();
    // PAR-011: the NEC-2D layout prints only what fnec computes, and one solve per
    // deck; what it cannot print is refused here, before anything is solved, so no
    // partial block is ever written — the deck's cards and the run's options alike,
    // in one place (`nec2d_out::check_admissible`).
    if output_format == OutputFormat::Nec2d {
        let options = nec2d_out::RunOptions {
            sweep_config: sweep_config_path.is_some(),
            loads_config: loads_config_path.is_some(),
            hosts: hosts_path.is_some(),
            solver_mode,
            ground_solver,
            hallen_basis,
        };
        if let Err(e) = nec2d_out::check_admissible(deck, &options) {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    }

    warn_pulse_mode_experimental(solver_mode);
    // NT cards are now stamped in the solve path (PH8-CHK-004); malformed/
    // unsupported NT cards warn from there. PT cards are applied to the current
    // output in solve_session (PH9-CHK-004). No blanket deferred warnings.

    // --- EP-4: run deck validators before geometry build ------------------
    struct NoExCardValidator;
    impl DeckValidator for NoExCardValidator {
        fn validate(&self, deck: &nec_model::deck::NecDeck) -> Vec<ValidationDiagnostic> {
            // The sentence is `nec_solver`'s, not this file's. It used to be a
            // local `ValidationDiagnostic::warning("deck has no EX card — no
            // feedpoint impedance will be computed")`, and it was the ONLY
            // no-`EX` check in the tree — so the GUI, `fnec_py` and the worker
            // had none, and the GUI drew an all-zero current overlay with no
            // caveat whatsoever.
            //
            // Now an ERROR, and the same predicate the other three frontends
            // reach through `pre_solve_error`. This validator still earns its
            // place, though for less than an earlier version of this comment
            // claimed: running before the geometry build skips the FR and
            // sweep-config parsing, the exec probe, `build_geometry`, and
            // `geometry_error`'s pairwise crossing scan. It does NOT save an
            // O(N²) matrix fill — `pre_solve_error` below already refuses ahead
            // of any assembly. It also keeps EP-4's `DeckValidator` integration
            // demonstrated (PH4-CHK-005).
            //
            // The cost of keeping it is real, and is recorded where it bites:
            // the CLI now reaches this refusal by two independent routes, so the
            // CLI's own tests cannot discriminate a regression in the shared one.
            // See the note on the sweep test in `tests/deck_validator.rs`.
            nec_solver::validate::undriven_deck_error(deck)
                .map(|m| vec![ValidationDiagnostic::error(m)])
                .unwrap_or_default()
        }
    }
    // ----------------------------------------------------------------------

    // Every configuration file the run names is read and checked here, before
    // any refusal about the deck, as `--sweep-config` is just below: a bad
    // `--hosts` path used to go unreported whenever an earlier deck refusal
    // (a missing frequency) ended the run first (FND-150). Reading the file
    // contacts nothing; the pool is built only once the run gets that far.
    let hosts_cfg = match hosts_path.as_deref().map(HostsConfig::from_file) {
        None => None,
        Some(Ok(cfg)) => Some(cfg),
        Some(Err(e)) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };

    let freqs_hz = if let Some(ref sc_path) = sweep_config_path {
        match sweep_config::SweepConfig::from_file(sc_path) {
            Ok(sc) => sc.frequencies_hz,
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        frequencies_from_fr(deck)
    };
    // After every configuration file is read (FND-150): a bad `--hosts` or
    // `--sweep-config` path is reported even on an undriven deck, as the comment
    // at the `--hosts` read promises (FND-181). Still ahead of the first deck
    // refusal, the exec probe and the geometry build.
    let validators: Vec<&dyn DeckValidator> = vec![&NoExCardValidator];
    let validator_diags = run_validators(deck, &validators);
    let mut has_validator_error = false;
    for diag in &validator_diags {
        match diag.level {
            DiagnosticLevel::Error => {
                eprintln!("error: [validator] {}", diag.message);
                has_validator_error = true;
            }
            DiagnosticLevel::Warning => {
                eprintln!("warning: [validator] {}", diag.message);
            }
        }
    }
    if has_validator_error {
        return ExitCode::FAILURE;
    }
    // This used to be `return ExitCode::SUCCESS` — a deck with no `FR` and no
    // `--sweep-config` exited 0 having written zero bytes to stdout AND stderr,
    // while the GUI and `fnec_py` refused the same deck (FND-070). A silent
    // success is the worst of the three answers: it is indistinguishable from a
    // run that worked.
    //
    // The check is over the RESOLVED list, so `--sweep-config` on a deck with no
    // `FR` still solves — frequencies do not have to come from the deck, which is
    // exactly why this cannot live in `pre_solve_error`.
    //
    // Reached only when both sources are absent: a `--sweep-config` that parsed
    // but yielded nothing is already refused by `SweepConfig::from_file`, and a
    // file that failed to parse exits above.
    if let Some(err) = nec_solver::validate::no_frequency_error(
        &freqs_hz,
        "Add an `FR` card to the deck, or pass `--sweep-config <file.toml>` to \
         supply the frequencies yourself.",
    ) {
        eprintln!("error: {err}");
        return ExitCode::FAILURE;
    }

    // --- geometry + pre-solve validation, shared by BOTH solve paths --------
    //
    // This block sits ABOVE the `--hosts` branch deliberately. It used to sit
    // below it, so a distributed run skipped validation entirely and dispatched a
    // deck the local run refuses to every worker (FND-013). Putting the check
    // here rather than duplicating it inside `run_distributed_solve` also keeps
    // it ahead of `WorkerPool` construction, which spawns an SSH process per host
    // the moment it is built — validating after that would connect to every host
    // before noticing the deck was never solvable.
    //
    // `build_excitation` deliberately stays below the branch: hoisting it would
    // move EX-reference errors from the worker to the controller, a separate
    // behaviour change.
    //
    // The hoist does reorder the LOCAL path, and that is deliberate rather than
    // incidental. `buried_wire_geometry_error` and the deferred-ground warning now
    // run BEFORE `build_excitation` instead of after, so a deck with both a buried
    // wire and a bad `EX` reference reports the buried wire (it used to report the
    // `EX`), and a deferred `GN` type now warns even when the run then fails on the
    // `EX`. Same exit code either way. This is the order `validate::diagnose`
    // already uses, which the GUI and the Python bindings adopted in #369/#370, so
    // the three frontends now agree on it.
    let segs = match solver_mode.geometry(deck, hallen_basis, &laplace_loads) {
        Ok(s) => s,
        Err(e) => {
            // The remedy as this run reaches the MPIE: `--hosts` refuses the
            // flag, so a distributed run is told to run locally (FND-271).
            let remedy = if hosts_path.is_some() {
                HOSTS_MPIE_REMEDY
            } else {
                crate::solve_session::CLI_MPIE_REMEDY
            };
            eprintln!("error: {}", e.with_mpie_remedy(remedy));
            return ExitCode::FAILURE;
        }
    };
    let ground = ground_model_from_deck(deck);
    // The frequencies that will run: a --sweep-config list replaces the deck's FR
    // cards, so the deck's FR must not refuse the run (FND-210).
    let run_freqs = if sweep_config_path.is_some() {
        nec_solver::validate::RunFrequencies::Given {
            hz: &freqs_hz,
            source: "--sweep-config",
        }
    } else {
        nec_solver::validate::RunFrequencies::Deck
    };
    if let Some(err) = nec_solver::validate::pre_solve_error_at(deck, &segs, &ground, run_freqs) {
        eprintln!("error: {err}");
        return ExitCode::FAILURE;
    }
    // The loads file's twin of `pre_solve_error`'s LD check, which cannot see it.
    if let Some(err) = nec_solver::laplace_load_error(&laplace_loads, &segs) {
        eprintln!("error: {err}");
        return ExitCode::FAILURE;
    }
    warn_near_field_without_reflection(deck, &segs, &freqs_hz, &ground);
    warn_near_field_inside_wires(deck, &segs);
    // Above the `--hosts` branch, so a distributed run carries them too; the GUI
    // and the bindings get the same list through `validate::diagnose`. It carries
    // the superseded-`FR` caveats (FND-057) for a run of the deck's own `FR`, and
    // not under --sweep-config, which replaces every FR card (FND-210): `run_freqs`
    // says which (FND-390).
    for w in nec_solver::validate::solver_neutral_warnings(deck, &segs, run_freqs) {
        eprintln!("warning: {w}");
    }

    if execution_mode == ExecutionMode::Gpu {
        if let Some(why) = &off_the_device {
            eprintln!("info: --exec gpu: {why}; {DEVICE_BASIS_REMEDY}");
        }
    }
    // ------------------------------------------------------------------
    // Distributed solve via --hosts
    // ------------------------------------------------------------------
    if let (Some(ref hosts_path), Some(hosts_cfg)) = (hosts_path, hosts_cfg) {
        // Two flags change the answer locally and are dropped on the floor by the
        // distributed path: `run_distributed_solve` takes neither, and the worker
        // protocol carries no field for either. Left alone, both return a
        // plausible number for a deck the user did not describe — FND-023's
        // silent-wrong-answer signature one layer up (FND-025, FND-027). Reject
        // rather than solve the wrong problem.
        //
        // This sits ahead of `WorkerPool` construction for the FND-013 reason: the
        // pool spawns an SSH process per host the moment it is built, so a check
        // placed inside `run_distributed_solve` would dial every host before
        // noticing the run was never going to honour the flag.
        if !laplace_loads.is_empty() {
            eprintln!(
                "error: Laplace loads (--loads-config) are not supported with --hosts; \
                 the worker protocol carries no field for them. Run without --hosts."
            );
            return ExitCode::FAILURE;
        }
        // The worker solves the Hallén bases only (`hallen`, `hallen-linear`), so every task
        // of a non-Hallén run fails `UnsupportedConfig` — but only after the pool
        // has dialled every host at a 5 s SSH timeout each, and only once per
        // frequency point. The user waits N x 5 s to be told something knowable
        // before the first connection (FND-018).
        if !matches!(solver_mode, SolverMode::Hallen) {
            eprintln!(
                "error: --solver {} is not supported with --hosts; the worker \
                 implements the Hallén basis only, so every task would be refused. \
                 Run without --hosts, or use --solver hallen.",
                solver_mode.as_flag()
            );
            return ExitCode::FAILURE;
        }
        if ground_solver == GroundSolver::Sommerfeld
            && !solve_session::surface_wave_in_solve(solver_mode, hallen_basis)
        {
            // In the pulse basis the surface wave is a correction of the finished
            // impedance, which only the local run makes.
            eprintln!(
                "error: --ground-solver sommerfeld is not supported with --hosts in the \
                 pulse basis: the worker has the surface wave in the solve of the default \
                 basis only. Leave out --hallen-basis pulse, or run without --hosts."
            );
            return ExitCode::FAILURE;
        }
        // The worker returns a feedpoint impedance and nothing else, so it refuses
        // a receive deck — but only after the pool has dialled every host (N x 5 s)
        // and once per frequency. Knowable from the deck before any connection,
        // the same as the solver checks above (FND-018, FND-178).
        if nec_solver::deck_has_plane_wave(deck) {
            eprintln!(
                "error: an incident plane wave is not supported with --hosts; the \
                 distributed worker returns feedpoint impedances only and a receiving \
                 antenna has none. Run without --hosts to get its induced currents."
            );
            return ExitCode::FAILURE;
        }
        // The worker returns ONE feedpoint impedance per frequency — its wire
        // protocol has room for no more — so a deck with several was answered for
        // the first and the rest dropped with no word, in text and in JSON, while
        // the local run prints every row (FND-304). Refused until the protocol
        // carries the others; the count is the local report's: one per driven
        // segment (`driven_segments`), so two cards on one segment are one (FND-305).
        if let Some(n) = nec_solver::more_than_one_feedpoint(deck, &segs) {
            eprintln!(
                "error: this deck has {n} feedpoints, and --hosts reports one: the \
                 distributed worker returns a single feedpoint impedance per frequency, \
                 so the other {} would be dropped. Run without --hosts to get every \
                 feedpoint.",
                n - 1
            );
            return ExitCode::FAILURE;
        }
        // Every pre-solve caveat the local run emits. This used to be the topology
        // one alone, so a distributed run of a low-over-ground or junction-fed deck
        // returned numbers with none of the qualifications the same deck earns
        // locally (FND-020).
        for w in distributed_pre_solve_caveats(
            deck,
            &segs,
            &ground,
            &freqs_hz,
            solver_mode,
            hallen_basis,
            ground_solver,
        ) {
            eprintln!("warning: {w}");
        }
        // The worker returns one feedpoint impedance and no currents, so the
        // controller has nothing to compute a pattern or a near field from: the
        // deck's `RP`/`NE`/`NH` cards were dropped without a word (FND-360). Said
        // once, before any host is dialled, in the words every feedpoints-only run
        // uses (`GridCards::describe_unprinted`, shared with the JSON run's `info:`
        // line, FND-359). A warning, not a refusal: the impedances returned are
        // complete and correct, where FND-304's dropped feedpoints were an answer of
        // the same kind lost.
        if let Some(what) = nec_solver::validate::unprinted_grid_cards(deck)
            .and_then(|g| g.describe_unprinted(freqs_hz.len()))
        {
            eprintln!(
                "warning: --hosts returns feedpoint impedances only; not computed: {what}. \
                 Run without --hosts for them"
            );
        }
        return run_distributed_solve(
            &input,
            deck,
            &segs,
            &freqs_hz,
            hosts_path,
            hosts_cfg,
            output_format,
            enable_benchmarking,
            bench_format,
            solver_mode,
            hallen_basis,
            ground_solver,
            execution_mode,
            exec_flag_explicitly_set,
            &path,
        );
    }

    // The deck class the device takes, and whether the system fits it: one
    // answer for the automatic pick and for hybrid's GPU lane, so they cannot
    // disagree. Local runs only, so it sits below the `--hosts` branch: a worker
    // is told `gpu` only when the user said so (FND-040), never by a pick made
    // from the controller's hardware.
    //
    // The solve's own predicate, asked at every run frequency: the device takes a
    // point only when nothing is stamped at that point, so a pick made on which
    // card types are present kept a deck whose `LD` stamps zero on the CPU while
    // `--exec gpu` solved it on the device (FND-297 a).
    let device_class = |basis| {
        if !matches!(solver_mode, SolverMode::Hallen) {
            return Err("the device solves the Hallén basis only");
        }
        nec_solver::gpu_resident_decline(deck, &segs, &ground, &freqs_hz, &laplace_loads, basis)
            .map_or(Ok(()), Err)
    };
    let gpu_deck_class = device_class(hallen_basis);
    // Two homogeneous unknowns per straight wire with two free ends: the system
    // the device holds is S = N + 2W.
    let unknowns = segs.len() + 2 * nec_solver::merged_grouping(&segs).0.len();
    let device_capacity = || {
        // Hardware first: on a host with only a software adapter the capacity
        // query would build a device on it.
        if pollster::block_on(nec_accel::hardware_adapter_present()) {
            nec_accel::shared_device_dense_capacity()
        } else {
            None
        }
    };
    // A NEC-2D run takes the pick and hybrid's lane like any other: its pattern
    // runs on the CPU whatever solved the point, because the report prints the
    // field components the device kernel does not keep (FND-357, `pattern_fields`
    // in `solve_frequency_point`). Until then it was kept off the device here
    // (FND-334).
    if !exec_flag_explicitly_set && profile == CompatibilityProfile::Native {
        let pick = |class: Result<(), &str>, calibration: Result<Option<&_>, &str>| {
            auto_select_execution_mode(
                segs.len(),
                unknowns,
                freqs_hz.len(),
                rayon::current_num_threads(),
                class,
                calibration,
                exec_calibration::declined().is_some(),
                || {
                    let capacity = device_capacity()?;
                    Some((capacity, exec_calibration::current_key()?))
                },
            )
        };
        let choice = match &off_the_device {
            // The user named a basis the device does not solve: the CPU, and why.
            Some(why) if basis_named => auto_off_the_device(why, None),
            // The default is one: where this host's calibration would have picked the
            // device for this deck in the pulse basis, the line says how to get that.
            // A missing, stale or unreadable calibration changes nothing here, so
            // nothing is said of it and none is offered.
            Some(why) => {
                let in_pulse = match exec_calibration::loaded() {
                    Ok(Some(c)) => Some(pick(
                        device_class(nec_solver::PULSE_ROUTE_BASIS),
                        Ok(Some(c)),
                    )),
                    _ => None,
                };
                auto_off_the_device(why, in_pulse)
            }
            None => {
                // On an interactive run of a deck the calibration could matter for,
                // offer to measure this host if it has no calibration, or one from
                // another GPU, driver or CPU. A fresh one is read from the offer, not
                // from `loaded()`, which cached the file as it was before (its other
                // reader, the --exec gpu warning, never reaches this path).
                let fresh = gpu_deck_class
                    .is_ok()
                    .then(|| exec_calibration::maybe_offer(segs.len(), exec_calibration::loaded()))
                    .flatten();
                let calibration = match (&fresh, exec_calibration::loaded()) {
                    (Some(c), _) => Ok(Some(c)),
                    (None, Ok(c)) => Ok(c.as_ref()),
                    (None, Err(e)) => Err(e.as_str()),
                };
                pick(gpu_deck_class, calibration)
            }
        };
        eprintln!(
            "info: exec auto: selected_exec={} ({})",
            choice.mode.as_cli_str(),
            choice.reason
        );
        execution_mode = choice.mode;
    }
    // Hybrid's GPU lane opens on the same terms; without it hybrid is the CPU
    // pool, and says why: one frequency point too, which was silent (FND-475).
    let gpu_lane = execution_mode == ExecutionMode::Hybrid && {
        let why = match gpu_deck_class {
            _ if freqs_hz.len() <= 1 => {
                Some("one frequency point (the lane needs a sweep)".to_string())
            }
            _ if off_the_device.is_some() => Some(format!(
                "{}; {DEVICE_BASIS_REMEDY}",
                off_the_device.as_deref().unwrap_or_default()
            )),
            Err(why) => Some(format!("not a deck the GPU solves: {why}")),
            Ok(()) => match device_capacity() {
                None => Some("no hardware GPU".to_string()),
                Some(cap) if unknowns > cap => Some(format!(
                    "{unknowns} unknowns, more than the GPU holds ({cap})"
                )),
                Some(_) => None,
            },
        };
        if let Some(why) = &why {
            eprintln!("info: --exec hybrid runs on the CPU only: {why}");
        }
        why.is_none()
    };
    // ------------------------------------------------------------------

    // The experimental continuity basis needs >= 2 segments on every deck wire;
    // the sinusoidal arm judges its own merged conductors instead (FND-273).
    let wire_endpoints = wire_endpoints_from_segs(&segs);
    let per_wire_basis_feasible = wire_endpoints.iter().all(|&(first, last)| last > first);

    let v_vec = match build_excitation(deck, &segs) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };

    // What this format prints decides what a point builds (FND-359): JSON carries
    // feedpoint impedances only, and says once what the deck asked for and it did
    // not compute. Worded by the cards and the work, not by a flag, since
    // `fnec match` shows this run's stderr to a user who typed none.
    let tables = output_format.point_tables();
    let pattern_fields = output_format.pattern_fields();
    if tables == solve_session::PointTables::FeedpointsOnly {
        if let Some(grids) = nec_solver::validate::unprinted_grid_cards(deck) {
            if let Some(what) = grids.describe_unprinted(freqs_hz.len()) {
                eprintln!(
                    "info: this run prints feedpoint impedances only; not computed: {what}. \
                     The text report carries them"
                );
            }
        }
    }
    let pattern_points: Vec<FarFieldPoint> = if tables == solve_session::PointTables::All {
        deck.cards
            .iter()
            .filter_map(|c| {
                if let Card::Rp(rp) = c {
                    Some(rp_card_points(
                        rp.n_theta, rp.n_phi, rp.theta0, rp.phi0, rp.d_theta, rp.d_phi,
                    ))
                } else {
                    None
                }
            })
            .flatten()
            .collect()
    } else {
        Vec::new()
    };

    // Who asked for the device, for every sentence about it a point prints
    // (FND-358): two run-level values, so a function of nothing the point knows.
    let sweeping = freqs_hz.len() > 1;
    let device = warnings::RunDevice {
        origin: warnings::device_origin(execution_mode, exec_flag_explicitly_set),
        // The crossover a sweep is judged by is the sweep's (FND-402).
        sweep: sweeping,
    };
    // `--exec gpu` in a basis the device does not solve is a CPU run, so its points
    // take the whole pool, and each still says `gpu(cpu-fallback)`. Not where a
    // device pattern follows the solve: the device is one, and its caller parks, so
    // those points stay in turn.
    let device_pattern = !pattern_points.is_empty()
        && pattern_fields == solve_session::PatternFields::GainsOnly
        && matches!(ground, nec_solver::GroundModel::FreeSpace);
    let on_the_pool =
        execution_mode == ExecutionMode::Gpu && off_the_device.is_some() && !device_pattern;
    let schedule = if on_the_pool {
        ExecutionMode::Cpu
    } else {
        execution_mode
    };
    let solve_one = |freq_hz: f64, point_mode: ExecutionMode| {
        let point_mode = if on_the_pool {
            ExecutionMode::Gpu
        } else {
            point_mode
        };
        solve_frequency_point(
            deck,
            &segs,
            &wire_endpoints,
            per_wire_basis_feasible,
            &v_vec,
            &ground,
            &pattern_points,
            solver_mode,
            pulse_rhs_mode,
            point_mode,
            sin_fallback_rel_max,
            freq_hz,
            ground_solver,
            &laplace_loads,
            solve_session::GeometryCaveats::PerPoint,
            tables,
            pattern_fields,
            device,
            hallen_basis,
        )
        .map_err(|message| {
            solve_session::PointFailure::new(
                message,
                point_mode.as_cli_str(),
                pulse_rhs_mode.as_contract_str(),
                freq_hz,
            )
        })
    };

    // FND-187: every CPU point holds its own matrices, so the points in flight are
    // bounded by memory, not only by cores. One point, or the device alone, needs
    // no points-in-flight budget. FND-332: a sweep also keeps its finished points'
    // tables only a batch at a time, so the budget is read for the device too.
    let grid = solve_session::grid_points_for(deck, tables);
    let mut max_parallel = usize::MAX;
    let mut chunk = usize::MAX;
    if sweeping {
        let memory = solve_session::sweep_memory_budget();
        if let Some(w) = &memory.warning {
            eprintln!("warning: {w}");
        }
        let budget = memory.bytes;
        let pool = if schedule == ExecutionMode::Gpu {
            1
        } else {
            rayon::current_num_threads()
        };
        let b = solve_session::sweep_parallelism(segs.len(), grid, budget, pool);
        chunk = b.chunk;
        if schedule != ExecutionMode::Gpu {
            if let Some(budget) = budget {
                let mb = |bytes: u64| bytes / 1_000_000;
                if b.per_point > budget {
                    eprintln!(
                        "warning: one sweep point needs about {} MB and the sweep's memory budget \
                         is {} MB; the points are solved one at a time, and may still not fit \
                         (FNEC_SWEEP_MEMORY_BUDGET_MB sets the budget; FND-187)",
                        mb(b.per_point),
                        mb(budget)
                    );
                } else if b.threads < pool {
                    // Named by its source: an explicit override is not "half the
                    // available memory" (FND-437).
                    let from = match memory.source {
                        solve_session::BudgetSource::Override => {
                            "set by FNEC_SWEEP_MEMORY_BUDGET_MB; FND-187"
                        }
                        _ => "half the available memory; FNEC_SWEEP_MEMORY_BUDGET_MB sets it; FND-187",
                    };
                    eprintln!(
                        "info: the sweep solves {} of its points at a time, not {pool}: each holds \
                         about {} MB and the memory budget is {} MB ({from})",
                        b.threads,
                        mb(b.per_point),
                        mb(budget)
                    );
                }
            }
            max_parallel = b.threads;
        }
    }

    let bench_target = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "unknown".to_string());
    let bench_deck = path.display().to_string();
    let bench_solver = solver_mode.as_str().to_string();
    let mut sweep_rows: Vec<SweepPointSummary> = Vec::new();
    let mut nec2d_points: Vec<nec2d_out::SolvedPoint> = Vec::new();
    let mut failed: Vec<usize> = Vec::new();
    // What the run-level lines read, kept after each batch's tables are dropped.
    let mut kept: Vec<(
        usize,
        Result<FrequencySolveResult, solve_session::PointFailure>,
        u128,
    )> = Vec::new();

    // The run-level lines, said once per run: how many points the device solved
    // (each can decline on its own — a stamp at that frequency, a rejected f32
    // answer, a lost device), D1 of FND-286 (the corrected impedance is a one-port
    // ΔZ on the solve's V/I, so the row's I is not V/Z and the currents and
    // pattern are the rcm solve's, with the FND-325 caveat where it ran below its
    // measured band) and the two caveats that need every point.
    let run_level_lines = |solved: &[(
        usize,
        Result<FrequencySolveResult, solve_session::PointFailure>,
        u128,
    )]| {
        if (execution_mode == ExecutionMode::Gpu || gpu_lane) && solved.len() > 1 {
            let on_device = solved
                .iter()
                .filter(|(_, r, _)| r.as_ref().is_ok_and(|p| p.ran_on_gpu))
                .count();
            eprintln!(
                "info: {on_device} of {} sweep points solved on the GPU",
                solved.len()
            );
        }
        if let Some(info) = solve_session::surface_wave_info_for_run(
            solved
                .iter()
                .filter_map(|(_, r, _)| r.as_ref().ok().map(|p| p.sommerfeld_outcome)),
        ) {
            eprintln!("{info}");
        }
        for w in solve_session::surface_wave_limits_for_run(
            solved
                .iter()
                .filter_map(|(_, r, _)| r.as_ref().ok().map(|p| p.sommerfeld_outcome)),
        ) {
            eprintln!("warning: {w}");
        }
        if let Some(w) = solve_session::uncertain_corrections_for_run(
            solved
                .iter()
                .filter_map(|(_, r, _)| r.as_ref().ok().map(|p| p.sommerfeld_outcome)),
            solve_session::DeclineSaidBy::Run,
        ) {
            eprintln!("warning: {w}");
        }
        // FND-481: per point a sweep's non-physical decline is held back, and
        // said here once with the frequencies it hit.
        if let Some(w) = sweeping
            .then(|| {
                solve_session::nonphysical_declines_for_run(
                    solved
                        .iter()
                        .filter_map(|(_, r, _)| r.as_ref().ok().map(|p| p.sommerfeld_outcome)),
                )
            })
            .flatten()
        {
            eprintln!("warning: {w}");
        }
        warn_residual_for_run(solved, hallen_residual_caveat);
        warn_negative_resistance_for_run(solved, deck, &segs, solver_mode, hallen_basis);
    };

    // A sweep's header goes out before its first batch; a single point's after
    // its lines, as it always did.
    if sweeping && enable_benchmarking && bench_format == BenchFormat::Csv {
        emit_bench_csv_header();
    }

    // FND-332: the sweep is solved and printed a batch at a time, so what it
    // holds is one batch of tables, not every frequency's. A single point has
    // nothing to stream and keeps today's order exactly.
    solve_session::sweep_in_chunks(
        &freqs_hz,
        execution_mode,
        gpu_lane,
        max_parallel,
        chunk,
        solve_one,
        |mut batch| {
            if !sweeping {
                run_level_lines(&batch);
                if enable_benchmarking && bench_format == BenchFormat::Csv {
                    emit_bench_csv_header();
                }
            }
            // ONE copy of this loop, not two (the distributed sweep shares it): it
            // was 57 lines duplicated byte for byte, which is how a policy
            // decision comes to be made twice and, eventually, differently.
            failed.extend(emit_sweep_points(
                &mut batch,
                output_format,
                &mut sweep_rows,
                &mut nec2d_points,
                enable_benchmarking,
                bench_format,
                &bench_target,
                &bench_deck,
                &bench_solver,
                matches!(solver_mode, SolverMode::Mpie),
                run_exec_label(execution_mode, gpu_lane),
            ));
            kept.extend(batch);
        },
    );
    if sweeping {
        run_level_lines(&kept);
    }

    let any_failed = !failed.is_empty();

    if output_format == OutputFormat::Text {
        print_sweep_sections(deck, &segs, &sweep_rows, &failed, &freqs_hz);
    }

    if output_format == OutputFormat::Json {
        print_json_document(deck, &segs, &sweep_rows, &failed, &freqs_hz);
    }
    if output_format == OutputFormat::Nec2d {
        // A point that failed has no block, and NEC-2D has no partial run: the
        // whole report is refused rather than printed short.
        if any_failed {
            return ExitCode::FAILURE;
        }
        match nec2d_out::render(
            &input,
            deck,
            &nec2d_points,
            run_start.elapsed().as_secs_f64(),
        ) {
            // FND-489: under `--deck-bytes` the deck's bytes go back out as
            // they came in, so a comment reaches 4nec2 in its own code page.
            // A failed write is the run's failure: the kernel then writes its
            // failure to the `.out`, not a report cut short.
            Ok(text) if deck_bytes => {
                use std::io::Write;
                let mut stdout = std::io::stdout().lock();
                if let Err(e) = stdout
                    .write_all(&deck_bytes::text_to_bytes(&text))
                    .and_then(|()| stdout.flush())
                {
                    eprintln!("error: cannot write the NEC-2D report: {e}");
                    return ExitCode::FAILURE;
                }
            }
            Ok(text) => print!("{text}"),
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        }
    }

    // The exit code still says the run was not clean, so a script checking the
    // status is unaffected; what changed is that a human now gets the points
    // that worked instead of nothing.
    if any_failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// How a `--hosts` user reaches the MPIE: not by adding `--solver mpie`, which
/// `--hosts` refuses, but by running without it (FND-221).
const HOSTS_MPIE_REMEDY: &str = "run it without `--hosts`, as `fnec --solver mpie`";

/// Every pre-solve caveat a distributed run owes its user.
///
/// Produced by `validate::hallen_geometry_caveats`, the same function the local
/// path calls, so a caveat added there arrives here by construction rather than
/// by whoever remembers both call sites. That is the point: this gap existed
/// because the two paths listed the calls separately (FND-020).
///
/// Controller-side rather than on the wire, for the FND-014 reason: these are
/// pure functions of the deck, its geometry, the ground model and the frequency,
/// all of which the controller holds before it dispatches anything, and a caveat
/// computed worker-side goes silent against an older worker. Only what the
/// worker's own matrix fill actually did has to travel (FND-026).
///
/// Gated on the solver like its sibling `distributed_negative_resistance_warnings`,
/// and for the same reason: `--hosts --solver mpie` is reachable today (FND-018),
/// and the topology caveat says "re-run with `--solver mpie`" — advice that reads
/// as nonsense to someone already running it. The local path gates these three the
/// same way, so gating is also what "parity with the local path" means.
///
/// The ground is the run's own request ([`distributed_ground`]): the workers solve it so or
/// fail the task, so what the caveats say of it holds.
fn distributed_pre_solve_caveats(
    deck: &nec_model::deck::NecDeck,
    segs: &[nec_solver::Segment],
    ground: &nec_solver::GroundModel,
    freqs_hz: &[f64],
    solver_mode: SolverMode,
    basis: nec_solver::HallenBasis,
    ground_solver: GroundSolver,
) -> Vec<String> {
    if !matches!(solver_mode, SolverMode::Hallen) {
        return Vec::new();
    }
    // The same at every frequency: the segments decide it.
    let outcome = distributed_ground(
        solver_mode,
        ground_solver,
        nec_solver::validate::mpie_compatible_deck(deck),
        segs,
        ground,
        freqs_hz.first().copied().unwrap_or(0.0),
    );
    let highest_hz = freqs_hz.iter().copied().fold(0.0, f64::max);
    let declined = solve_session::sommerfeld_decline_warning_in(
        outcome,
        solve_session::DeclineSaidBy::Hosts,
        Some((segs, highest_hz)),
    );
    // The worst-case frequency choice and its annotation live in the producer, so
    // this path and the GUI sweep cannot describe the same range differently —
    // which they did, until one of them grew an affected-count the other lacked.
    let caveats = nec_solver::validate::hallen_geometry_caveats_swept(
        deck,
        segs,
        // The controller refuses `--loads-config`, so the run's loads are the deck's.
        &[],
        ground,
        freqs_hz,
        outcome.low_ground_is_said(),
        // `--hosts` refuses every solver but Hallén, so the MPIE is reached without it
        // (FND-221); and the surface wave in the default basis only. A run that asked for it
        // never reads this: applied, it earns no such caveat, and a deck that declines it is
        // not offered it (FND-217).
        nec_solver::validate::Remedies {
            sommerfeld: solve_session::surface_wave_in_solve(solver_mode, basis)
                .then_some(solve_session::CLI_SOMMERFELD_REMEDY),
            ..nec_solver::validate::Remedies::without_sommerfeld(
                HOSTS_MPIE_REMEDY,
                solve_session::CLI_LINEAR_REMEDY,
            )
        },
        basis,
    );
    caveats.into_iter().chain(declined).collect()
}

/// What `--ground-solver` comes to on a worker, which solves on this build's mesh or fails
/// the task: with the surface wave, declined, or not asked for. In the default basis; the
/// pulse basis is refused with it.
fn distributed_ground(
    solver_mode: SolverMode,
    ground_solver: GroundSolver,
    mpie_takes_deck: bool,
    segs: &[nec_solver::Segment],
    ground: &nec_solver::GroundModel,
    freq_hz: f64,
) -> solve_session::SommerfeldOutcome {
    if sommerfeld_requested(solver_mode, ground_solver, ground).is_none() {
        return solve_session::SommerfeldOutcome::NotRequested;
    }
    solve_session::SommerfeldOutcome::in_solve(mpie_takes_deck, segs, ground, freq_hz)
}

/// Whether a worker ran this point somewhere other than the user asked for.
///
/// The worker has always told us which path it took; the controller dropped it on
/// the floor (FND-040), so someone who passed `--exec gpu` and got a CPU solve had
/// no way to find out.
///
/// **It reports the fact and not a cause, deliberately.** The first version added
/// "that host has no usable adapter", which the controller cannot know and which
/// is often false: the worker also declines the device for a deck under
/// `nec_accel::MIN_GPU_RESIDENT_SEGS` segments, for anything but free-space or deferred ground, and for any live
/// `LD`/`TL`/`NT` stamp. PH7-CHK-004's own acceptance evidence is exactly that
/// case — a loaded deck falling back on a GPU-capable node. Asserting an adapter
/// fault there would print a wrong diagnosis, per point, on every worker of a
/// perfectly healthy GPU cluster, where the local CLI stays silent: a new
/// frontend disagreement of precisely the kind this finding was raised against.
///
/// Only on an explicit `--exec gpu`. Without the flag the startup probe inspects
/// the *controller's* adapter and can select `Gpu` by itself — irrelevant to a
/// remote host, and "the gpu you asked for" would then name a request nobody made.
///
/// Split out because the alternative is a line inside the result loop that no test
/// can reach: FND-034 was exactly that, three unreachable sends in a GUI closure,
/// and applying the lesson cost less than relearning it.
///
/// `exec_used` defaults to `"cpu"` for a worker too old to send it — accurate
/// rather than merely safe, since GPU execution and the field shipped together in
/// PH7-CHK-004, so a worker that omits it has no GPU path to report.
fn exec_fallback_warning(
    requested: ExecutionMode,
    exec_requested_explicitly: bool,
    exec_used: &str,
    label: &str,
) -> Option<String> {
    if !exec_requested_explicitly || !matches!(requested, ExecutionMode::Gpu) || exec_used == "gpu"
    {
        return None;
    }
    Some(format!(
        "worker '{label}' ran this point on {exec_used}, not the gpu you asked for"
    ))
}

/// What `exec` the controller asks each worker for (PH7-CHK-004).
///
/// A named function rather than a conditional inside `run_distributed_solve`,
/// because nothing can call that: FND-011 recorded that `--exec gpu` never
/// reached remote nodes, and by the time anyone looked it *did* — but the
/// derivation had no test, so neither the claim nor its refutation could be
/// checked. Each worker still falls back to CPU on its own if it has no adapter
/// or the deck is out of class, and reports which it used.
///
/// Only `Gpu` asks for a GPU: `Hybrid` splits work on the *controller*, which
/// says nothing about what a remote node should do with its own task.
fn worker_exec_preference(mode: ExecutionMode) -> String {
    if mode == ExecutionMode::Gpu {
        "gpu".to_string()
    } else {
        "cpu".to_string()
    }
}

/// The worker-warning lines to print, given what has already been printed.
///
/// A free function, and deduplicating, for two reasons that are the same reason.
/// A caveat that does not vary with frequency should be read once, not once per
/// point: the local CLI prints parse warnings exactly once, so echoing a worker's
/// per frequency turned one line into M+1 for a sweep. And the *deciding* lived
/// inline in the result loop, which nothing can call — the arrangement that let
/// the `Ok` arm's warnings go unread for a release (FND-026, FND-034).
///
/// Keyed on the rendered line, so the same text from two different workers is
/// still shown separately; a mixed-version pool is exactly when that matters.
fn worker_warning_lines(
    label: &str,
    warnings: &[String],
    seen: &mut std::collections::HashSet<String>,
) -> Vec<String> {
    warnings
        .iter()
        .map(|w| format!("warning: worker '{label}': {w}"))
        .filter(|line| seen.insert(line.clone()))
        .collect()
}

/// A worker's solved result for a frequency other than the one this point
/// asked for is that point's failure, never its number.
///
/// A tripwire, not the fix: the pool pairs every answer with the task that names
/// it (FND-326), so this cannot fire on a pool that works. It is here because
/// the consumer used to zip outcomes with frequencies by position and drop the
/// result's `frequency_hz` with `..` — the one field that would have shown a
/// sweep printing every impedance against the next frequency. The pool's own
/// comparison, [`nec_worker::same_frequency`] (FND-565). An
/// `Error` is not checked; it carries 0.0 when the task was unreadable.
fn refuse_misattributed_result(
    sent_hz: f64,
    outcome: nec_worker::DispatchOutcome,
) -> nec_worker::DispatchOutcome {
    match outcome {
        Ok((TaskResult::Ok { frequency_hz, .. }, label))
            if !nec_worker::same_frequency(frequency_hz, sent_hz) =>
        {
            Err(format!(
                "worker '{label}' answered at {frequency_hz} Hz for the point at {sent_hz} Hz; \
                 the number is refused"
            ))
        }
        other => other,
    }
}

/// A `--hosts` point that did not solve, with its bench record (FND-467). A
/// worker's error carries no lane and no `pulse_rhs`, and a transport failure
/// carries nothing, so the record says `ssh-unknown` and `unknown` rather than
/// guess; an ok remote row reads `ssh-` and the worker's lane, and `unknown`. The
/// frequency is the controller's: a worker that could not read its task
/// answers at 0 Hz.
fn remote_failure(message: String, freq_hz: f64) -> solve_session::PointFailure {
    solve_session::PointFailure::new(message, "ssh-unknown", "unknown", freq_hz)
}

/// Print the run's FND-302 caveat once, at its worst judged residual, and beside it
/// the near-singular one at its smallest pivot ratio (PR 9h): each is a property of the
/// solve, and a sweep should not repeat it per point. Local runs only — a `--hosts` point
/// carries neither figure, and the worker sends its own caveats among its warnings.
fn warn_residual_for_run<T>(
    solved: &[(
        usize,
        Result<FrequencySolveResult, solve_session::PointFailure>,
        T,
    )],
    threshold: f64,
) {
    let worst = solved.iter().filter_map(|(_, r, _)| r.as_ref().ok()).fold(
        (None, None),
        |(rel, pivot), r| {
            (
                nec_solver::validate::worst_residual(rel, r.hallen_rel_res),
                nec_solver::validate::worst_pivot_ratio(pivot, r.hallen_pivot_ratio),
            )
        },
    );
    for w in nec_solver::validate::solved_system_caveats(worst.0, threshold, worst.1) {
        eprintln!("warning: {w}");
    }
}

/// Print the run's negative-resistance caveat once — per point for a single
/// frequency, one aggregate line for a sweep (FND-069). One function for the
/// local and the distributed sweep, called just before their shared
/// `emit_sweep_points`.
fn warn_negative_resistance_for_run<T>(
    solved: &[(
        usize,
        Result<FrequencySolveResult, solve_session::PointFailure>,
        T,
    )],
    deck: &nec_model::deck::NecDeck,
    segs: &[nec_solver::Segment],
    solver_mode: SolverMode,
    hallen_basis: nec_solver::HallenBasis,
) {
    let ok: Vec<&FrequencySolveResult> = solved
        .iter()
        .filter_map(|(_, r, _)| r.as_ref().ok())
        .collect();
    let per_point = ok.iter().map(|r| r.negative_r.clone()).collect();
    let min_feed_re: Vec<Option<f64>> = ok.iter().map(|r| r.min_feed_re).collect();
    // Any point's loads speak for the run: one negative load changes what the
    // aggregate may say (FND-209).
    let run_loads = nec_solver::validate::RunLoads {
        negative: ok.iter().any(|r| r.run_loads.negative),
    };
    for w in solve_session::run_negative_resistance_warnings(
        per_point,
        &min_feed_re,
        deck,
        segs,
        solver_mode,
        hallen_basis,
        run_loads,
    ) {
        eprintln!("warning: {w}");
    }
}

/// The negative-resistance caveat for one distributed result, if it earns one.
///
/// Split out so it can be unit-tested without a worker: the distributed path is
/// the one frontend whose end-to-end gate needs SSH, and a check nothing can
/// exercise is how FND-014 survived in the first place.
///
/// The feedpoint tag/segment come from `nec_solver::first_delta_gap_feedpoint` —
/// the same call the worker uses to decide which segment it reported — because the
/// wire protocol does not carry them back. The controller already fabricates
/// `tag: 0, seg: 0` for `SweepPointSummary`, and a caveat naming segment 0 would
/// point at nothing.
///
/// Sharing the call is the point. This used to hand-roll the filter and a comment
/// asked the two files to be kept in step; they diverged twice inside one review
/// (FND-031).
///
/// Only `Hallen` reaches here in practice — the worker rejects any other basis —
/// but that invariant lives in another crate, so this matches on the mode rather
/// than assuming it. If a worker ever gains the MPIE, this must not go on
/// recommending `--solver mpie` to someone already running it.
fn distributed_negative_resistance_warnings(
    z_re: f64,
    deck: &nec_model::deck::NecDeck,
    segs: &[nec_solver::Segment],
    solver_mode: SolverMode,
    hallen_basis: nec_solver::HallenBasis,
    freqs_hz: &[f64],
) -> Vec<String> {
    if !matches!(solver_mode, SolverMode::Hallen)
        || !nec_solver::validate::is_negative_resistance(z_re)
    {
        return Vec::new();
    }
    // The same call the worker makes to decide which segment it reported, so the
    // caveat cannot name a different one. This was a hand-maintained mirror of the
    // worker's filter until the FND-031 seam landed; now it is the same function.
    let (tag, seg) = distributed_feedpoint(deck, segs).unwrap_or((0, 0));
    nec_solver::validate::negative_resistance_warning(
        z_re,
        tag,
        seg,
        deck,
        segs,
        nec_solver::validate::SolverContext::cli_hallen(hallen_basis).with_loads(
            nec_solver::validate::RunLoads::of_run(deck, segs, &[], freqs_hz),
        ),
    )
    .into_iter()
    .collect()
}

/// The feedpoint the distributed worker's one impedance belongs to, as the local
/// report names it: the resolved segment's own `(tag, segment)`.
///
/// The controller's records said `tag 0 seg 0` for every distributed point
/// (FND-304), which names no segment at all. A deck reaching the worker has one
/// feedpoint — `--hosts` refuses more (`more_than_one_feedpoint`), and a mixed or
/// plane-wave deck earlier — so it is [`nec_solver::feedpoints`]'s first, the
/// one the worker prices. Resolved through `find_deck_segment` as the local rows
/// are, so a tag-0 card's absolute segment number reports its wire (FND-282).
/// `None` for a deck with no feedpoint, which the worker refuses.
fn distributed_feedpoint(
    deck: &nec_model::deck::NecDeck,
    segs: &[nec_solver::Segment],
) -> Option<(usize, usize)> {
    let (ex, _) = nec_solver::feedpoints(deck).next()?;
    let i = nec_solver::find_deck_segment(segs, ex.tag, ex.segment)?;
    Some((segs[i].tag as usize, segs[i].tag_index as usize))
}

/// A distributed point's summary — the record `--output-format json` writes:
/// the worker's one impedance at [`distributed_feedpoint`]'s segment, top level
/// and the one-element `feedpoints` alike (FND-291, FND-304).
fn distributed_sweep_summary(
    freq_mhz: f64,
    z_re: f64,
    z_im: f64,
    deck: &nec_model::deck::NecDeck,
    segs: &[nec_solver::Segment],
    hallen_basis: nec_solver::ConfirmedBasis,
    gsolver: Option<&'static str>,
) -> SweepPointSummary {
    let (tag, seg) = distributed_feedpoint(deck, segs).unwrap_or((0, 0));
    let abs_seg = solve_session::feedpoint_abs_segments(deck, segs)
        .first()
        .copied()
        .unwrap_or(0);
    SweepPointSummary {
        freq_mhz,
        tag,
        seg,
        z_re,
        z_im,
        // The worker refuses the pulse bases, so its points never carry the
        // unvalidated-solver caveat.
        caveat: None,
        // The one feedpoint the worker priced; a deck with more is refused
        // before any host is dialled (FND-304).
        feedpoints: vec![SweepFeedpoint {
            tag,
            seg,
            abs_seg,
            z_re,
            z_im,
        }],
        gsolver,
        // The worker's reply, confirmed against the task's basis (FND-504).
        hallen_basis: Some(hallen_basis),
    }
}

/// Distributed solve via `--hosts`.
///
/// Loads the hosts config, creates a worker pool, base64-encodes the deck, and
/// dispatches one task per frequency point.  Results are collected and emitted
/// in the same output format as the local solve path.
#[allow(clippy::too_many_arguments)]
fn run_distributed_solve(
    input: &str,
    deck: &nec_model::deck::NecDeck,
    segs: &[nec_solver::Segment],
    freqs_hz: &[f64],
    hosts_path: &std::path::Path,
    cfg: HostsConfig,
    output_format: OutputFormat,
    enable_benchmarking: bool,
    bench_format: BenchFormat,
    solver_mode: SolverMode,
    hallen_basis: nec_solver::HallenBasis,
    ground_solver: GroundSolver,
    execution_mode: ExecutionMode,
    // Whether `--exec` was actually passed. Without it the startup probe can
    // select Gpu from the *controller's* adapter, which says nothing about a
    // remote host — so a fallback there is not a broken promise.
    exec_requested_explicitly: bool,
    path: &std::path::Path,
) -> ExitCode {
    // Before any connection, so a user who set a field that does nothing hears
    // about it even when the run then fails to reach a worker (FND-104).
    for line in cfg.ignored_field_warnings() {
        eprintln!("{line}");
    }
    if cfg.worker.is_empty() {
        eprintln!(
            "error: --hosts file '{}' contains no [[worker]] entries",
            hosts_path.display()
        );
        return ExitCode::FAILURE;
    }

    let mut pool = WorkerPool::new_ssh_skip_failures(&cfg.worker);
    if pool.is_empty() {
        eprintln!(
            "error: no workers could be reached from '{}'",
            hosts_path.display()
        );
        return ExitCode::FAILURE;
    }

    let ground = nec_solver::ground_model_from_deck(deck);
    let deck_b64 = encode_deck(input);
    let deck_hash = "na".to_string(); // informational; worker does not verify
                                      // The Hallén basis travels in the basis string, which a worker older than
                                      // FND-504 refuses for anything but `"hallen"`: a new field would be ignored
                                      // by it, and it would answer pulse in silence. The worker, not this
                                      // controller, decides which routes a basis is implemented on, so the hosts
                                      // are dialled before a `linear` refusal (FND-504).
    let basis = match solver_mode {
        SolverMode::Hallen => hallen_basis.worker_basis().to_string(),
        _ => solver_mode.as_str().to_string(),
    };
    let exec = worker_exec_preference(execution_mode);
    let solver_config = WorkerSolverConfig {
        basis,
        exec,
        // Asked for only where this build solves with it: on a mesh it declines the answer is
        // the reflection coefficient's, `"none"`, which a worker older than FND-526 gives too
        // (FND-569). The segments alone decide, so one frequency speaks for the run.
        ground_model: if distributed_ground(
            solver_mode,
            ground_solver,
            nec_solver::validate::mpie_compatible_deck(deck),
            segs,
            &ground,
            freqs_hz.first().copied().unwrap_or(0.0),
        )
        .in_the_solve()
        {
            "sommerfeld".to_string()
        } else {
            "none".to_string()
        },
    };

    let n = freqs_hz.len();
    let mut solved: Vec<(
        usize,
        Result<FrequencySolveResult, solve_session::PointFailure>,
        u128,
    )> = Vec::with_capacity(n);

    // Dispatch the whole sweep at once so every worker is busy: one task at a
    // time would leave N-1 workers idle and cost M x latency instead of
    // M/N x latency (review-260719 FIND-009).
    let tasks: Vec<TaskMessage> = freqs_hz
        .iter()
        .enumerate()
        .map(|(fidx, &freq_hz)| TaskMessage {
            task_id: format!("{deck_hash}-{fidx}"),
            deck_hash: deck_hash.clone(),
            deck_b64: deck_b64.clone(),
            solver_config: solver_config.clone(),
            frequency_hz: freq_hz,
        })
        .collect();

    let batch_start = Instant::now();
    let outcomes = pool.dispatch_batch(&tasks);
    // The batch overlaps, so a per-task wall time is not separable from it; charge
    // each point the mean rather than inventing a number per point.
    let elapsed_ms = (batch_start.elapsed().as_millis() / (tasks.len().max(1) as u128)).max(1);

    // A caveat that does not vary with frequency should be read once, not once
    // per point. Before FND-041 the worker sent only stamp warnings, which the
    // local CLI also re-prints per frequency, so repeating them was defensible
    // symmetry. Parse warnings broke that: the local CLI prints those exactly
    // once, so an M-point sweep of a deck with one unknown card printed M+1
    // lines where a local run printed 1 — noise this PR would have introduced.
    // Keyed on the rendered line, so the same text from *different* workers is
    // still shown separately; a mixed-version pool is exactly when that matters.
    let mut seen_worker_warnings: std::collections::HashSet<String> =
        std::collections::HashSet::new();
    for ((fidx, &freq_hz), outcome) in freqs_hz.iter().enumerate().zip(outcomes) {
        let result = match refuse_misattributed_result(freq_hz, outcome) {
            Ok((
                TaskResult::Ok {
                    impedance,
                    vswr_50,
                    feedpoint_current_mag,
                    feedpoint_current_phase_deg,
                    warnings,
                    exec_used,
                    hallen_basis: reply_basis,
                    ground_solved,
                    ..
                },
                label,
            )) => 'point: {
                // The output-layer check (FND-504): the pool already refused a
                // reply naming another basis than the task's; this is the value
                // every line below prints, and only a confirmed one has a label.
                let confirmed = match nec_solver::HallenBasis::from_flag(&reply_basis)
                    .ok_or_else(|| {
                        format!(
                            "worker '{label}' answered in an unknown Hallén basis \
                             '{reply_basis}' (FND-504)"
                        )
                    })
                    .and_then(|solved| {
                        nec_solver::HallenBasis::confirm(hallen_basis, solved)
                            .map_err(|e| e.to_string())
                    }) {
                    Ok(c) => c,
                    Err(m) => break 'point Err(remote_failure(m, freq_hz)),
                };
                // The pool has refused a ground other than the one asked for; that the
                // worker sees the ground this build sees is judged here, as every caveat and
                // the record speak of this build's. On a mesh this build declines the worker
                // was not asked for the wave (FND-569). A worker older than the field says
                // nothing, and is never asked for the wave.
                let outcome = distributed_ground(
                    solver_mode,
                    ground_solver,
                    nec_solver::validate::mpie_compatible_deck(deck),
                    segs,
                    &ground,
                    freq_hz,
                );
                let solved_ground = solve_session::ground_label(solver_mode, &ground, outcome);
                let asked = if outcome.in_the_solve() {
                    outcome
                } else {
                    solve_session::SommerfeldOutcome::NotRequested
                };
                let here =
                    solve_session::ground_label(solver_mode, &ground, asked).unwrap_or("none");
                let silent = ground_solved.is_empty() && !outcome.in_the_solve();
                if ground_solved != here && !silent {
                    break 'point Err(remote_failure(
                        format!(
                            "worker '{label}' solved the ground as '{ground_solved}', where \
                             this fnec has '{here}': it is a different version; install the \
                             same fnec on it"
                        ),
                        freq_hz,
                    ));
                }
                // Caveats the worker raised while filling the matrix — a skipped
                // `LD`, `TL` or `NT` card. The controller never parses the deck's
                // stamps, so these exist nowhere else (FND-026). An older worker
                // sends none, and this prints none.
                //
                for line in worker_warning_lines(&label, &warnings, &mut seen_worker_warnings) {
                    eprintln!("{line}");
                }
                let freq_mhz = freq_hz / 1e6;
                let report = format!(
                    "FEEDPOINTS\nFREQ {freq_mhz}\nZ {re} {im}\nVSWR 50 {vswr}\nFEEDPOINT CURRENT {mag} {phase}\nHALLEN_BASIS {basis}\n",
                    basis = confirmed.label(),
                    freq_mhz = freq_mhz,
                    re = impedance.re_ohm,
                    im = impedance.im_ohm,
                    vswr = vswr_50,
                    mag = feedpoint_current_mag,
                    phase = feedpoint_current_phase_deg,
                );
                let diag_line = format!(
                    "diag: mode=distributed freq_mhz={freq_mhz:.6} z_abs={:.6e} vswr={:.6} worker={label} gsolver={} current_basis={}",
                    (impedance.re_ohm * impedance.re_ohm + impedance.im_ohm * impedance.im_ohm).sqrt(),
                    vswr_50,
                    solved_ground.unwrap_or("n/a"),
                    confirmed.label(),
                );
                // The worker already told us which path it took; the controller
                // used to drop it on the floor (FND-040). A user who passed
                // `--exec gpu` and got a CPU solve — because that worker has no
                // adapter — had no way to find out, while the local CLI says so
                // plainly. `exec_used` defaults to "cpu" for an old worker, so
                // this cannot invent a fallback that did not happen: the worst
                // case is an upgraded-worker run reported as CPU.
                if let Some(w) = exec_fallback_warning(
                    execution_mode,
                    // In a basis no device solves the run said so once already.
                    exec_requested_explicitly && basis_off_the_device(hallen_basis, true).is_none(),
                    &exec_used,
                    &label,
                ) {
                    eprintln!("warning: {w}");
                }
                let bench = BenchRecord {
                    mode: "distributed".to_string(),
                    pulse_rhs: "unknown".to_string(),
                    // Was hardcoded "ssh", which named the transport and hid the
                    // execution path — so every distributed benchmark record read
                    // the same whether the work ran on a GPU or a CPU.
                    exec: format!("ssh-{exec_used}"),
                    freq_mhz,
                    // The worker sends no residual and no diagonal spread:
                    // `null`, not a perfect 0 (FND-306, D8).
                    abs_res: None,
                    rel_res: None,
                    diag_spread: None,
                    sin_rel_res: None,
                };
                // FND-014, controller-side on purpose. Putting this in the worker
                // would reproduce the gap under version skew: a worker is a
                // separately installed binary, so an older one would send no
                // warning and the controller would stay silent — exactly the
                // silence this fixes. Here it covers every worker ever built, and
                // the controller already has the impedance and the deck. Printed
                // for the whole run, with the local path's (FND-069).
                let negative_r = distributed_negative_resistance_warnings(
                    impedance.re_ohm,
                    deck,
                    segs,
                    solver_mode,
                    hallen_basis,
                    &[freq_mhz * 1e6],
                );
                let sweep_summary = Some(distributed_sweep_summary(
                    freq_mhz,
                    impedance.re_ohm,
                    impedance.im_ohm,
                    deck,
                    segs,
                    confirmed,
                    solved_ground,
                ));
                Ok(FrequencySolveResult {
                    hallen_basis: Some(confirmed),
                    // The worker judges its own residual and sends the caveat
                    // among its warnings, which the controller prints.
                    hallen_rel_res: None,
                    hallen_pivot_ratio: None,
                    report: PointOutput::Text(report),
                    diag_line,
                    bench,
                    sweep_summary,
                    negative_r,
                    min_feed_re: Some(impedance.re_ohm),
                    ran_on_gpu: exec_used == "gpu",
                    sommerfeld_outcome: outcome,
                    sommerfeld_would_apply: false,
                    // The controller refuses --loads-config, so the worker's
                    // loads are the deck's own.
                    run_loads: nec_solver::validate::RunLoads::of_run(
                        deck,
                        segs,
                        &[],
                        &[freq_mhz * 1e6],
                    ),
                })
            }
            Ok((
                TaskResult::Error {
                    frequency_hz,
                    error_code,
                    error_message,
                    warnings,
                    ..
                },
                label,
            )) => {
                // A refused deck can also be a flawed one, and the flaw is worth
                // reading even though the solve stopped — often it is the reason
                // (FND-059). Destructuring these with `..` is how the `Ok` arm's
                // warnings went unread for a whole release (FND-026).
                for line in worker_warning_lines(&label, &warnings, &mut seen_worker_warnings) {
                    eprintln!("{line}");
                }
                Err(remote_failure(
                    format!(
                        "worker '{label}' failed at {frequency_hz} Hz: {error_code:?} — \
                         {error_message}"
                    ),
                    freq_hz,
                ))
            }
            Err(e) => Err(remote_failure(e, freq_hz)),
        };
        solved.push((fidx, result, elapsed_ms));
    }

    // Drop pool explicitly to shut down workers before output
    pool.shutdown_all();

    // Once for the run, as the local run says them.
    let outcomes = || {
        solved
            .iter()
            .filter_map(|(_, r, _)| r.as_ref().ok().map(|p| p.sommerfeld_outcome))
    };
    if let Some(info) = solve_session::surface_wave_info_for_run(outcomes()) {
        eprintln!("{info}");
    }
    for w in solve_session::surface_wave_limits_for_run(outcomes()) {
        eprintln!("warning: {w}");
    }

    // --- output (mirrors local solve path) ---
    solved.sort_by_key(|(idx, _, _)| *idx);

    if enable_benchmarking && bench_format == BenchFormat::Csv {
        emit_bench_csv_header();
    }

    let bench_target = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "unknown".to_string());
    let bench_deck = path.display().to_string();
    let bench_solver = solver_mode.as_str().to_string();
    let mut sweep_rows: Vec<SweepPointSummary> = Vec::new();
    let mut nec2d_points: Vec<nec2d_out::SolvedPoint> = Vec::new();

    // ONE copy of this loop, not two. It was 57 lines duplicated byte for byte
    // between the local and distributed sweep paths (verified: identical md5),
    // which is how a policy decision comes to be made twice and, eventually,
    // differently.
    warn_negative_resistance_for_run(&solved, deck, segs, solver_mode, hallen_basis);
    let failed = emit_sweep_points(
        &mut solved,
        output_format,
        &mut sweep_rows,
        &mut nec2d_points,
        enable_benchmarking,
        bench_format,
        &bench_target,
        &bench_deck,
        &bench_solver,
        // No lane on the controller: a `--hosts` record is never `hybrid`, so
        // its `ssh-` keys are never merged with a local hybrid run's (FND-478).
        // `--output-format nec2d`, the reader of this, refuses `--hosts`.
        false,
        run_exec_label(execution_mode, false),
    );

    let any_failed = !failed.is_empty();

    if output_format == OutputFormat::Text {
        print_sweep_sections(deck, segs, &sweep_rows, &failed, freqs_hz);
    }

    if output_format == OutputFormat::Json {
        print_json_document(deck, segs, &sweep_rows, &failed, freqs_hz);
    }

    // The exit code still says the run was not clean, so a script checking the
    // status is unaffected; what changed is that a human now gets the points
    // that worked instead of nothing.
    if any_failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Entry point for `fnec worker --stdio`.
///
/// Runs the distributed worker stdio event loop: reads newline-delimited JSON
/// task messages from stdin and writes result messages to stdout.  Exits 0 when
/// stdin closes or a shutdown command is received, and 1 when reading stdin
/// (FND-446) or writing an answer to stdout (FND-447) fails, saying which on
/// stderr.
///
/// The failure code is 1, never 255: the SSH handle reads a 255 from the remote
/// side as ssh not reaching the host, which spends no strike
/// (`ssh_worker::who_closed_it`), and a worker that died is not that.
fn run_worker_subcommand() -> ExitCode {
    let stdin = std::io::stdin().lock();
    let stdout = std::io::stdout();
    match nec_worker::run_worker_stdio(stdin, stdout) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: fnec worker: {e}; the worker stops here");
            ExitCode::from(1)
        }
    }
}

/// Entry point for `fnec taper --sections "<dia>,<len> …"` — the Leeson
/// step-tapered-radius correction. Prints the equivalent uniform element.
fn run_taper_subcommand(args: &[String]) -> ExitCode {
    let mut sections_arg: Option<String> = None;
    let mut i = 2usize;
    while i < args.len() {
        match args[i].as_str() {
            "--sections" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("fnec {}\n{TAPER_USAGE}", VERSION);
                    eprintln!("error: missing value after --sections");
                    return ExitCode::from(2);
                }
                sections_arg = Some(args[i].clone());
            }
            other => {
                eprintln!("fnec {}\n{TAPER_USAGE}", VERSION);
                eprintln!("error: unknown taper option: {other}");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let Some(spec) = sections_arg else {
        eprintln!("fnec {}\n{TAPER_USAGE}", VERSION);
        eprintln!("error: --sections is required");
        return ExitCode::from(2);
    };

    let mut sections = Vec::new();
    for tok in spec.split_whitespace() {
        let parts: Vec<&str> = tok.split(',').collect();
        if parts.len() != 2 {
            eprintln!("error: bad section '{tok}' (expected diameter,length)");
            return ExitCode::from(2);
        }
        let (Ok(d), Ok(l)) = (parts[0].parse::<f64>(), parts[1].parse::<f64>()) else {
            eprintln!("error: non-numeric section '{tok}'");
            return ExitCode::from(2);
        };
        sections.push(nec_solver::TaperSection {
            radius: d / 2.0,
            length: l,
        });
    }

    match nec_solver::leeson_equivalent_element(&sections) {
        Ok(e) => {
            let phys: f64 = sections.iter().map(|s| s.length).sum();
            println!("TAPER_EQUIVALENT_ELEMENT");
            println!("SECTIONS {}", sections.len());
            println!("PHYS_HALF_LENGTH {phys:.6}");
            println!("EQUIV_HALF_LENGTH {:.6}", e.half_length);
            println!("EQUIV_FULL_LENGTH {:.6}", 2.0 * e.half_length);
            println!("EQUIV_RADIUS {:.6}", e.radius);
            println!("EQUIV_DIAMETER {:.6}", 2.0 * e.radius);
            println!("KA {:.3}", e.k_a);
            println!("Z0 {:.3}", e.z0);
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::from(1)
        }
    }
}

/// Entry point for `fnec sweep --resonance <file.nec.toml>`.
fn run_sweep_subcommand(args: &[String]) -> ExitCode {
    /// How a resonance-search user reaches the MPIE: not by a flag of this
    /// subcommand, which takes none (FND-218).
    const RESONANCE_MPIE_REMEDY: &str = "this search runs the Hallén solver only — \
        check the value it finds by solving the deck at that value with `fnec --solver mpie`";
    /// The same as the first, for a deck the search's Hallén geometry refuses: there is no value
    /// to check, so the MPIE is the user's own search (FND-271).
    const RESONANCE_REFUSAL_MPIE_REMEDY: &str = "this search runs the Hallén solver \
        only, so solve the deck at the values you want with `fnec --solver mpie`";

    // Parse the sweep subcommand args (args[0] = binary, args[1] = "sweep").
    let mut resonance_path: Option<std::path::PathBuf> = None;
    let mut i = 2usize;
    while i < args.len() {
        match args[i].as_str() {
            "--resonance" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("fnec {}", VERSION);
                    eprintln!("{SWEEP_USAGE}");
                    eprintln!("error: missing value after --resonance");
                    return ExitCode::from(2);
                }
                resonance_path = Some(std::path::PathBuf::from(&args[i]));
            }
            flag if flag.starts_with('-') => {
                eprintln!("fnec {}", VERSION);
                eprintln!("{SWEEP_USAGE}");
                eprintln!("error: unknown sweep option: {flag}");
                return ExitCode::from(2);
            }
            other => {
                eprintln!("fnec {}", VERSION);
                eprintln!("{SWEEP_USAGE}");
                eprintln!("error: unexpected argument: {other}");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let path = match resonance_path {
        Some(p) => p,
        None => {
            eprintln!("fnec {}", VERSION);
            eprintln!("{SWEEP_USAGE}");
            eprintln!("error: --resonance <file> is required");
            return ExitCode::from(2);
        }
    };

    let rf = match resonance_search::ResonanceFile::from_file(&path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };

    let template = rf.deck.template.clone();
    let cfg = rf.search;

    // Build a probe closure: substitutes the search variable into the template,
    // parses the deck, runs a single-frequency solve, and returns (z_re, z_im).
    // The caveats describe the geometry, so they are printed once, on the first
    // probe, not once per bisection step.
    let caveats_shown = std::cell::Cell::new(false);
    // The first trial's coarse-mesh verdict (FND-504): the search changes a
    // geometry variable, so the mesh at the result may be coarse where the first
    // trial's was not, or the reverse. Read from the same function as the result's.
    let first_coarse: std::cell::RefCell<Option<String>> = std::cell::RefCell::new(None);
    let deck_at = |val: f64| -> Result<nec_parser::ParseResult, String> {
        let mut vars = std::collections::HashMap::new();
        vars.insert(cfg.var.clone(), format!("{val:.9}"));
        let deck_str =
            nec_parser::template::substitute(&template, &vars).map_err(|e| e.to_string())?;
        parse(&deck_str).map_err(|e| e.to_string())
    };
    let solved_in = std::cell::Cell::new(None);
    // Each trial's value and what became of the ground there.
    let grounds = std::cell::RefCell::new(Vec::new());
    let probe = |val: f64| -> Result<(f64, f64), String> {
        let result = deck_at(val)?;
        let deck = &result.deck;

        // The shared helper-route solve: every refusal the other frontends make,
        // in the order the main CLI makes them (FND-173), Hallén only, with this
        // subcommand's remedies.
        let probe_cfg = solve_session::ProbeConfig {
            solver_mode: SolverMode::Hallen,
            // `sweep --resonance` takes no solver options: the default basis, which
            // its result names (FND-504).
            hallen_basis: nec_solver::DEFAULT_HALLEN_BASIS,
            // And the default ground solver of that basis.
            ground_solver: GroundSolver::or_default(None, nec_solver::DEFAULT_HALLEN_BASIS),
            execution_mode: ExecutionMode::Cpu,
            refusal_mpie_remedy: RESONANCE_REFUSAL_MPIE_REMEDY,
            // `sweep --resonance` takes no option but `--resonance`: not
            // `--ground-solver` (FND-217), and not `--solver` either, so "re-run
            // with `--solver mpie`" sent the user to a refusal (FND-218). The
            // search runs Hallén only; the MPIE is reached on the main command.
            // Not for the low-ground caveat: the search runs Hallén, so the
            // value it finds is what the ground error moves.
            remedies: nec_solver::validate::Remedies {
                mpie: Some(RESONANCE_MPIE_REMEDY),
                mpie_low_ground: None,
                sommerfeld: None,
                // The search already runs the linear basis.
                linear: None,
            },
            // Same sentence as every other frontend (FND-070). The remedy is
            // narrower here: a resonance search substitutes into a template
            // deck, so `--sweep-config` is not the answer.
            no_frequency_remedy: "Add an `FR` card to the template deck.",
            stderr_prefix: "",
        };
        let first = !caveats_shown.replace(true);
        if first {
            *first_coarse.borrow_mut() = nec_solver::validate::coarse_mesh_warning(
                deck,
                nec_solver::validate::RunFrequencies::Deck,
            );
        }
        let points = solve_session::probe_feedpoints(
            deck,
            &probe_cfg,
            solve_session::ProbeFrequencies::Single,
            first,
        )?;
        solved_in.set(points.first().and_then(|p| p.hallen_basis));
        if let Some(p) = points.first() {
            grounds
                .borrow_mut()
                .push((val, p.ground, p.sommerfeld_outcome));
        }
        // Exactly one point and one row: the probe refuses a deck with more
        // (FND-417, FND-427), so a second here is a broken refusal, not a pick.
        let row = match points.as_slice() {
            [p] => match p.feedpoints.as_slice() {
                [row] => row,
                rows => {
                    return Err(format!(
                        "resonance search: the solve reported {} feedpoints, not one",
                        rows.len()
                    ))
                }
            },
            pts => {
                return Err(format!(
                    "resonance search: the solve reported {} frequencies, not one",
                    pts.len()
                ))
            }
        };
        Ok((row.z_in.re, row.z_in.im))
    };

    match resonance_search::bisect(
        cfg.lo,
        cfg.hi,
        cfg.target_reactance_ohm,
        cfg.tolerance_ohm,
        cfg.max_iter,
        probe,
    ) {
        Ok(result) => {
            // FND-504: the caveats above described the first trial's mesh.
            if let Ok(at) = deck_at(result.converged_value) {
                let now = nec_solver::validate::coarse_mesh_warning(
                    &at.deck,
                    nec_solver::validate::RunFrequencies::Deck,
                );
                match (first_coarse.borrow().as_deref(), now) {
                    (first, Some(w)) if first != Some(w.as_str()) => {
                        eprintln!("warning: {w}");
                    }
                    (Some(_), None) => eprintln!(
                        "info: the mesh at the result is not coarse; the coarse-mesh \
                         warning above described the first trial"
                    ),
                    _ => {}
                }
            }
            let grounds = grounds.borrow();
            let at = grounds.iter().rev().find(|g| g.0 == result.converged_value);
            let ground = at.and_then(|g| g.1);
            if let Some(&(_, _, outcome)) = at {
                for w in solve_session::surface_wave_limits_for_run([outcome])
                    .into_iter()
                    .chain(solve_session::sommerfeld_decline_warning_in(
                        outcome,
                        solve_session::DeclineSaidBy::Resonance,
                        None,
                    ))
                {
                    eprintln!("warning: {w}");
                }
            }
            // The reactance jumps where the ground model changes, and a search can end there.
            let other = grounds.iter().find(|g| g.1 != ground);
            if let Some(other) = other.filter(|_| !result.converged) {
                eprintln!(
                    "warning: the search went over two ground models: {} = {} was solved as \
                     '{}', the result as '{}'; use a mesh that resolves the ground in the \
                     whole range",
                    cfg.var,
                    other.0,
                    other.1.unwrap_or("none"),
                    ground.unwrap_or("none"),
                );
            }
            resonance_search::print_result(&cfg.var, &result, solved_in.get(), ground);
            if result.converged {
                ExitCode::SUCCESS
            } else {
                eprintln!(
                    "warning: resonance search did not converge in {} iterations \
                     (|z_im - target| = {:.3e} Ω): max_iter is too small, the tolerance too \
                     fine, or the reactance jumps there",
                    result.iterations,
                    (result.final_z_im - cfg.target_reactance_ohm).abs()
                );
                ExitCode::SUCCESS // still emit result; caller decides
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
#[path = "../../../crates/nec_solver/tests/support/unsplit_runs.rs"]
mod unsplit_runs;

#[cfg(test)]
mod tests {
    /// A subcommand in `USAGE` has a `--help` of its own, and the other way round (FND-577).
    #[test]
    fn the_help_table_and_usage_name_the_same_subcommands() {
        let mut listed: Vec<&str> = super::USAGE
            .lines()
            .skip(1)
            .map(|l| l.split_whitespace().nth(1).expect("a subcommand"))
            .collect();
        let mut table: Vec<&str> = super::SUBCOMMANDS.iter().map(|(name, _)| *name).collect();
        listed.sort_unstable();
        table.sort_unstable();
        assert_eq!(listed, table);
        for (name, usage) in super::SUBCOMMANDS {
            let first = format!("Usage: fnec {name}");
            assert!(usage.starts_with(&first), "{name}: {usage}");
        }
    }

    use super::solve_session::{
        negative_resistance_warnings, run_negative_resistance_warnings, GroundSolver, SolverMode,
    };
    use super::{
        auto_off_the_device, auto_select_execution_mode, basis_off_the_device,
        detect_compatibility_profile, distributed_feedpoint,
        distributed_negative_resistance_warnings, distributed_pre_solve_caveats,
        distributed_sweep_summary, exec_fallback_warning, json_document,
        refuse_misattributed_result, utf8_args, worker_exec_preference, worker_warning_lines,
        CompatibilityProfile, ExecutionMode, DEVICE_BASIS_REMEDY,
    };
    use nec_report::FeedpointRow;
    use nec_solver::validate::RunLoads;
    use num_complex::Complex64;

    /// FND-429: the record's floats are JSON a strict parser reads — a non-finite
    /// one `null`, never `NaN` — and `|Z|` of a finite impedance is finite even
    /// where `re² + im²` overflows.
    #[test]
    fn the_json_record_writers_write_json_numbers() {
        let parse = |fields: String| -> serde_json::Value {
            serde_json::from_str(&format!("{{{fields}}}")).expect("strict JSON")
        };
        let v = parse(super::feedpoint_json_fields(1, 26, f64::NAN, 1.0));
        assert!(v["z_re"].is_null() && v["z_abs"].is_null() && v["z_arg_deg"].is_null());
        assert_eq!(v["z_im"], 1.0);
        let v = parse(super::feedpoint_json_fields(1, 26, 1e200, 1e200));
        let z_abs = v["z_abs"].as_f64().expect("a finite |Z| is a number");
        assert!(
            (z_abs / (1e200 * 2f64.sqrt()) - 1.0).abs() < 1e-12,
            "{z_abs}"
        );
        let v = parse(super::feedpoint_json_fields(1, 26, 50.0, 0.0));
        assert_eq!(v["z_re"], 50.0);
        let table = nec_report::InputImpedanceTable {
            feed_index: 0,
            factor: 50.0,
            normalized_to: "50 ohm",
            chosen: vec![nec_report::SweepFeed {
                tag: 1,
                seg: 26,
                abs_seg: 26,
                z: Complex64::new(f64::NAN, 25.0),
            }],
        };
        let obj = super::input_impedance_json(&table, 0);
        let obj = obj.strip_prefix(",\"input_impedance\":").expect("the key");
        let v: serde_json::Value = serde_json::from_str(obj).expect("strict JSON");
        assert!(v["zn_re"].is_null() && v["zn_abs"].is_null(), "{v}");
        assert_eq!(v["zn_im"], 0.5);
        assert_eq!(v["normalization_ohms"], 50.0);
    }

    /// A confirmed pulse basis, for the records these tests build.
    fn pulse() -> nec_solver::ConfirmedBasis {
        nec_solver::HallenBasis::confirm(
            nec_solver::HallenBasis::Pulse,
            nec_solver::HallenBasis::Pulse,
        )
        .expect("equal bases confirm")
    }

    /// FND-504: a record carries `hallen_basis` after `gsolver` and before
    /// `feedpoints` when the point has a Hallén basis, and no key when it has
    /// none; nothing else in the record moves.
    #[test]
    fn a_record_carries_its_hallen_basis_before_the_feedpoints() {
        let (deck, segs) = deck_and_segs(
            "GW 1 21 0 0 -2.5 0 0 2.5 0.001\nGE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 1\nEN\n",
        );
        let mut row = distributed_sweep_summary(29.9, 3.0, 4.0, &deck, &segs, pulse(), None);
        let fields = "\"tag\":1,\"seg\":11,\"z_re\":3.0,\"z_im\":4.0,\"z_abs\":5.0,\
                      \"z_arg_deg\":53.13010235415598";
        row.gsolver = Some("sommerfeld");
        let (doc, _) = json_document(&deck, &segs, std::slice::from_ref(&row), &[], &[29.9e6]);
        assert_eq!(
            doc,
            format!(
                "[{{\"freq_mhz\":29.9,{fields},\"gsolver\":\"sommerfeld\",\"hallen_basis\":\"pulse\",\
                 \"feedpoints\":[{{{fields}}}]}}]"
            )
        );
        row.gsolver = None;
        row.hallen_basis = None;
        let (doc, _) = json_document(&deck, &segs, std::slice::from_ref(&row), &[], &[29.9e6]);
        assert_eq!(
            doc,
            format!("[{{\"freq_mhz\":29.9,{fields},\"feedpoints\":[{{{fields}}}]}}]")
        );
    }

    // The distributed path is the one frontend whose end-to-end gate needs SSH.
    // Testing the mapping directly is what makes FND-014's fix verifiable here at
    // all — an unexercisable check is how the gap survived.
    fn deck_and_segs(src: &str) -> (nec_model::deck::NecDeck, Vec<nec_solver::Segment>) {
        let deck = nec_parser::parse(src).expect("parse").deck;
        let segs = nec_solver::build_geometry(&deck).expect("geometry");
        (deck, segs)
    }

    /// FND-359: a probe (`sweep --resonance`, `converge`, `match`) prints an
    /// impedance and builds no pattern or near-field table: the `diag:` line says
    /// `skipped` for the cards the deck has and `none` for the one it has not. A
    /// `NE 100 100 100` card cost `sweep --resonance` 17.5 s and 121 MB against
    /// 0.00 s without it, identical stdout, a million rows rebuilt at every
    /// bisection step.
    #[test]
    fn a_probe_builds_no_grid_table() {
        let deck = nec_parser::parse(
            "CE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\n\
             RP 0 7 7 1000 0 0 5 5\nNE 0 4 4 4 0 0 0 1 1 1\nEN\n",
        )
        .expect("parse")
        .deck;
        let cfg = super::solve_session::ProbeConfig {
            solver_mode: SolverMode::Hallen,
            hallen_basis: nec_solver::HallenBasis::Pulse,
            ground_solver: GroundSolver::Rcm,
            execution_mode: ExecutionMode::Cpu,
            refusal_mpie_remedy: "",
            remedies: nec_solver::validate::Remedies {
                mpie: None,
                mpie_low_ground: None,
                sommerfeld: None,
                linear: None,
            },
            no_frequency_remedy: "",
            stderr_prefix: "",
        };
        let points = super::solve_session::probe_feedpoints(
            &deck,
            &cfg,
            super::solve_session::ProbeFrequencies::Single,
            false,
        )
        .expect("probe solves");
        let diag = &points[0].diag_line;
        assert!(diag.contains("rp_exec=skipped nf_exec=skipped"), "{diag}");
    }

    /// FND-359: `FeedpointsOnly` is the point's own rule, not only its callers'
    /// habit: handed a pattern grid, it still builds no pattern; `All` builds it.
    #[test]
    fn a_feedpoints_only_point_builds_no_pattern_it_is_handed() {
        use super::solve_session::{solve_frequency_point, GeometryCaveats, PointTables};
        let (deck, segs) = deck_and_segs(
            "CE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\n\
             RP 0 3 3 1000 0 0 45 45\nEN\n",
        );
        let v_vec = nec_solver::build_excitation(&deck, &segs).expect("excitation");
        let ends = nec_solver::wire_endpoints_from_segs(&segs);
        let grid: Vec<nec_solver::FarFieldPoint> = (0..9)
            .map(|i| nec_solver::FarFieldPoint {
                theta_deg: 30.0 + 10.0 * i as f64,
                phi_deg: 0.0,
            })
            .collect();
        let diag = |tables| {
            solve_frequency_point(
                &deck,
                &segs,
                &ends,
                true,
                &v_vec,
                &nec_solver::GroundModel::FreeSpace,
                &grid,
                SolverMode::Hallen,
                super::solve_session::PulseRhsMode::Nec2,
                ExecutionMode::Cpu,
                1e-2,
                14.2e6,
                GroundSolver::Rcm,
                &[],
                GeometryCaveats::PerPoint,
                tables,
                super::solve_session::PatternFields::GainsOnly,
                crate::warnings::RunDevice {
                    origin: crate::warnings::DeviceOrigin::ExplicitGpu,
                    sweep: false,
                },
                nec_solver::HallenBasis::Pulse,
            )
            .expect("solves")
            .diag_line
        };
        assert!(diag(PointTables::All).contains("rp_exec=cpu"));
        assert!(diag(PointTables::FeedpointsOnly).contains("rp_exec=skipped"));
    }

    /// FND-359: the sweep's memory budget counts what a point builds. A JSON run
    /// builds nothing, so its grid is empty; the text run's is the cards'.
    #[test]
    fn the_budget_counts_the_tables_the_format_builds() {
        use super::solve_session::{grid_points_for, GridPoints, PointTables};
        let deck = nec_parser::parse(
            "CE\nGW 1 21 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\n\
             RP 0 37 73 1000 0 0 5 5\nNE 0 10 10 10 0 0 0 1 1 1\nNH 0 2 2 2 0 0 0 1 1 1\nEN\n",
        )
        .expect("parse")
        .deck;
        assert_eq!(
            grid_points_for(&deck, PointTables::All),
            GridPoints {
                far: 2701,
                near: 1008
            }
        );
        assert_eq!(
            grid_points_for(&deck, PointTables::FeedpointsOnly),
            GridPoints::default()
        );
        // The wiring: which format asks for which.
        use super::cli_args::OutputFormat;
        assert_eq!(
            OutputFormat::Json.point_tables(),
            PointTables::FeedpointsOnly
        );
        assert_eq!(OutputFormat::Text.point_tables(), PointTables::All);
        assert_eq!(OutputFormat::Nec2d.point_tables(), PointTables::All);
        // FND-357: only the NEC-2D report prints the pattern's field components,
        // so only it keeps the device's far-field kernel off its pattern.
        use super::solve_session::PatternFields;
        assert_eq!(
            OutputFormat::Nec2d.pattern_fields(),
            PatternFields::Components
        );
        assert_eq!(
            OutputFormat::Text.pattern_fields(),
            PatternFields::GainsOnly
        );
        assert_eq!(
            OutputFormat::Json.pattern_fields(),
            PatternFields::GainsOnly
        );
    }

    const BENT: &str = "GW 1 21 -5.0 0 0.0 0.0 0 3.0 0.001\nGW 2 21 0.0 0 3.0 5.0 0 0.0 0.001\nGE 0\nEX 0 1 5 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";

    /// FND-304: the distributed record names the segment its one impedance is at,
    /// as the local report's row does — it said tag 0 seg 0 for every point. A
    /// tag-0 card names an absolute segment number (FND-282), so `EX 0 0 32` on
    /// two 21-segment wires is wire 2's 11th; a current source is a feedpoint
    /// too; a plane wave has none.
    #[test]
    fn the_distributed_record_names_the_feedpoint_segment() {
        let two = |cards: &str| {
            deck_and_segs(&format!(
                "GW 1 21 0 0 -2.5 0 0 2.5 0.001\nGW 2 21 1 0 -2.5 1 0 2.5 0.001\nGE 0\n{cards}FR 0 1 0 0 29.9 0\nEN\n"
            ))
        };
        let (deck, segs) = two("EX 0 0 32 0 1 0\n");
        assert_eq!(distributed_feedpoint(&deck, &segs), Some((2, 11)));
        let (deck, segs) = two("EX 0 1 7 0 1 0\n");
        assert_eq!(distributed_feedpoint(&deck, &segs), Some((1, 7)));
        let (deck, segs) = two("EX 4 2 5 0 1 0\n");
        assert_eq!(distributed_feedpoint(&deck, &segs), Some((2, 5)));
        let (deck, segs) = two("EX 1 1 1 0 0 0 0\n");
        assert_eq!(distributed_feedpoint(&deck, &segs), None);

        // The record the JSON writer gets: that segment, at the top level and in
        // the one-element `feedpoints`, with the worker's impedance.
        let (deck, segs) = two("EX 0 0 32 0 1 0\n");
        let s = distributed_sweep_summary(29.9, 70.5, -3.25, &deck, &segs, pulse(), None);
        assert_eq!((s.tag, s.seg, s.z_re, s.z_im), (2, 11, 70.5, -3.25));
        assert_eq!(s.feedpoints.len(), 1);
        let f = &s.feedpoints[0];
        assert_eq!((f.tag, f.seg, f.z_re, f.z_im), (2, 11, 70.5, -3.25));
        // And its absolute number, which INPUT_IMPEDANCE prints (FND-309).
        assert_eq!(f.abs_seg, 32);
    }

    /// FND-314 on the distributed route: its rows come from
    /// `distributed_sweep_summary`, whose `(0, 0)` and `abs_seg` 0 fallbacks are
    /// the route's own risk, and the JSON document carries the table from them as
    /// the local route's does — one renderer serves both call sites. A tag-0
    /// source on the second wire: tag 2, segment 11, absolute 32.
    #[test]
    fn a_distributed_json_document_carries_the_table() {
        let text = "GW 1 21 0 0 -2.5 0 0 2.5 0.001\nGW 2 21 1 0 -2.5 1 0 2.5 0.001\nGE 0\n\
                    EX 0 0 32 1 1 0 50\nFR 0 2 0 0 29.9 1\nEN\n";
        let deck = nec_parser::parse(text).expect("parses").deck;
        let segs = nec_solver::build_geometry(&deck).expect("geometry");
        let rows = [
            distributed_sweep_summary(29.9, 70.5, -3.25, &deck, &segs, pulse(), None),
            distributed_sweep_summary(30.9, 80.0, 20.0, &deck, &segs, pulse(), None),
        ];
        let (doc, warnings) = json_document(&deck, &segs, &rows, &[], &[29.9e6, 30.9e6]);
        assert!(warnings.is_empty(), "{warnings:?}");
        let recs: Vec<serde_json::Value> = serde_json::from_str(&doc).expect("JSON");
        assert_eq!(recs.len(), 2);
        for rec in &recs {
            let t = &rec["input_impedance"];
            assert_eq!(
                (
                    t["feedpoint_index"].as_u64(),
                    t["source_tag"].as_u64(),
                    t["source_seg"].as_u64(),
                    t["source_abs_seg"].as_u64(),
                    t["normalized_to"].as_str(),
                ),
                (Some(0), Some(2), Some(11), Some(32), Some("F3")),
                "{rec}"
            );
        }
        // Exactly the record's Z over F3, read back by `str::parse`: serde_json's
        // default float parser is not correctly rounded.
        let exact = |key: &str| -> Vec<f64> {
            let pat = format!("\"{key}\":");
            doc.match_indices(&pat)
                .map(|(i, _)| {
                    let tail = &doc[i + pat.len()..];
                    tail[..tail.find([',', '}']).expect("a number ends")]
                        .parse()
                        .expect("a number")
                })
                .collect()
        };
        assert_eq!(exact("zn_re"), vec![70.5 / 50.0, 80.0 / 50.0]);
        assert_eq!(exact("zn_im"), vec![-3.25 / 50.0, 20.0 / 50.0]);
        // One failed point: no table on either record, and the warning.
        let (doc, warnings) = json_document(&deck, &segs, &rows[..1], &[1], &[29.9e6, 30.9e6]);
        assert!(!doc.contains("input_impedance"), "{doc}");
        assert!(
            warnings.len() == 1 && warnings[0].contains("30.900000"),
            "{warnings:?}"
        );
    }

    /// FND-488: a record without a requested correction is byte-identical to the
    /// record before the field existed; with one, `gsolver` sits after the
    /// top-level fields and before `feedpoints`, written by `json_str`.
    #[test]
    fn a_record_carries_gsolver_only_when_a_correction_was_requested() {
        let (deck, segs) = deck_and_segs(
            "GW 1 21 0 0 -2.5 0 0 2.5 0.001\nGE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 1\nEN\n",
        );
        let mut row = distributed_sweep_summary(29.9, 3.0, 4.0, &deck, &segs, pulse(), None);
        assert_eq!(row.gsolver, None);
        // This test pins `gsolver`'s neighbours; the basis has its own below.
        row.hallen_basis = None;
        let fields = "\"tag\":1,\"seg\":11,\"z_re\":3.0,\"z_im\":4.0,\"z_abs\":5.0,\
                      \"z_arg_deg\":53.13010235415598";
        let (doc, _) = json_document(&deck, &segs, std::slice::from_ref(&row), &[], &[29.9e6]);
        assert_eq!(
            doc,
            format!("[{{\"freq_mhz\":29.9,{fields},\"feedpoints\":[{{{fields}}}]}}]")
        );
        row.gsolver = Some("sommerfeld-declined-nonphysical");
        let (doc, _) = json_document(&deck, &segs, std::slice::from_ref(&row), &[], &[29.9e6]);
        assert_eq!(
            doc,
            format!(
                "[{{\"freq_mhz\":29.9,{fields},\"gsolver\":\"sommerfeld-declined-nonphysical\",\
                 \"feedpoints\":[{{{fields}}}]}}]"
            )
        );
        // Through `json_str`: a value needing an escape is escaped.
        row.gsolver = Some("a\"b");
        let (doc, _) = json_document(&deck, &segs, std::slice::from_ref(&row), &[], &[29.9e6]);
        assert!(doc.contains(r#","gsolver":"a\"b","#), "{doc}");
    }

    fn row(z_re: f64) -> FeedpointRow {
        FeedpointRow {
            tag: 1,
            seg: 5,
            v_source: Complex64::new(1.0, 0.0),
            current: Complex64::new(1.0, 0.0),
            z_in: Complex64::new(z_re, -1122.0),
        }
    }

    /// Every mode but Hallén solves in pulse whatever the default is, and whatever
    /// basis is handed in: its caveats describe that (FND-504).
    #[test]
    fn only_the_hallen_mode_follows_the_default_basis() {
        use nec_solver::HallenBasis::{Linear, Pulse};
        for mode in [
            SolverMode::Sinusoidal,
            SolverMode::Pulse,
            SolverMode::Continuity,
            SolverMode::Mpie,
        ] {
            for named in [None, Some(Linear), Some(Pulse)] {
                let b = super::solve_session::mode_basis(mode, named);
                assert_eq!(b, Pulse, "{mode:?} {named:?}");
            }
        }
        let hallen = |named| super::solve_session::mode_basis(SolverMode::Hallen, named);
        assert_eq!(hallen(None), nec_solver::DEFAULT_HALLEN_BASIS);
        assert_eq!((hallen(Some(Linear)), hallen(Some(Pulse))), (Linear, Pulse));
    }

    /// FND-069: a sweep reports negative resistance once, counting the points;
    /// a single frequency keeps the per-point sentence that names the segment.
    #[test]
    fn a_sweep_reports_negative_resistance_once() {
        let (deck, segs) = deck_and_segs(BENT);
        let z = [-5.9, 12.0, -3.1];
        let per_point: Vec<Vec<String>> = z
            .iter()
            .map(|&r| {
                negative_resistance_warnings(
                    &[row(r)],
                    &deck,
                    &segs,
                    SolverMode::Hallen,
                    nec_solver::HallenBasis::Pulse,
                    RunLoads::NONE,
                )
            })
            .collect();
        let mins: Vec<Option<f64>> = z.iter().map(|&r| Some(r)).collect();
        let w = run_negative_resistance_warnings(
            per_point,
            &mins,
            &deck,
            &segs,
            SolverMode::Hallen,
            nec_solver::HallenBasis::Pulse,
            RunLoads::NONE,
        );
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].starts_with("2 of 3 sweep points"), "{w:?}");

        let one = vec![negative_resistance_warnings(
            &[row(-5.9)],
            &deck,
            &segs,
            SolverMode::Hallen,
            nec_solver::HallenBasis::Pulse,
            RunLoads::NONE,
        )];
        let w = run_negative_resistance_warnings(
            one,
            &[Some(-5.9)],
            &deck,
            &segs,
            SolverMode::Hallen,
            nec_solver::HallenBasis::Pulse,
            RunLoads::NONE,
        );
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("tag 1 segment 5"), "{w:?}");

        // The pulse bases keep their own wording in the aggregate too.
        let per_point: Vec<Vec<String>> = z
            .iter()
            .map(|&r| {
                negative_resistance_warnings(
                    &[row(r)],
                    &deck,
                    &segs,
                    SolverMode::Pulse,
                    nec_solver::HallenBasis::Pulse,
                    RunLoads::NONE,
                )
            })
            .collect();
        let w = run_negative_resistance_warnings(
            per_point,
            &mins,
            &deck,
            &segs,
            SolverMode::Pulse,
            nec_solver::HallenBasis::Pulse,
            RunLoads::NONE,
        );
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("unvalidated solver"), "{w:?}");

        // Nothing negative, nothing said.
        let clean: Vec<Vec<String>> = vec![Vec::new(), Vec::new()];
        let w = run_negative_resistance_warnings(
            clean,
            &[Some(70.0), Some(71.0)],
            &deck,
            &segs,
            SolverMode::Hallen,
            nec_solver::HallenBasis::Pulse,
            RunLoads::NONE,
        );
        assert!(w.is_empty(), "{w:?}");
    }

    /// FND-148: `SolverMode::ALL` holds every variant exactly once. The match
    /// is exhaustive, so a new variant is a compile error here until it has a
    /// position — and then this fails until `ALL` lists it in that position.
    #[test]
    fn every_solver_mode_is_listed_once() {
        fn position(m: SolverMode) -> usize {
            match m {
                SolverMode::Hallen => 0,
                SolverMode::Pulse => 1,
                SolverMode::Continuity => 2,
                SolverMode::Sinusoidal => 3,
                SolverMode::Mpie => 4,
            }
        }
        for (i, m) in SolverMode::ALL.iter().enumerate() {
            assert_eq!(position(*m), i, "{m:?} is out of place in ALL");
        }
    }

    /// The usage line is a literal; it must list exactly the modes `--solver`
    /// accepts, in the same order as the error messages (FND-148: it did not).
    #[test]
    fn the_usage_line_lists_every_solver_mode() {
        let want = format!("--solver <{}>", SolverMode::flag_alternation());
        assert!(super::cli_args::USAGE.contains(&want), "USAGE lacks {want}");
        for m in SolverMode::ALL {
            assert_eq!(SolverMode::from_flag(m.as_flag()), Some(m));
        }
        assert_eq!(SolverMode::from_flag("nec4"), None);
    }

    #[test]
    fn the_mpie_arm_blames_the_solver_rather_than_the_geometry() {
        // The MPIE models junctions correctly, so a junction is never the reason —
        // and this deck HAS one, which is what makes the assertion meaningful.
        // Nothing covered this arm before: deleting it failed no test, and the
        // shared-predicate sabotage cannot reach it.
        let (deck, segs) = deck_and_segs(BENT);
        let w = negative_resistance_warnings(
            &[row(-5.973)],
            &deck,
            &segs,
            SolverMode::Mpie,
            nec_solver::HallenBasis::Pulse,
            RunLoads::NONE,
        );
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("report it as a solver defect"), "{}", w[0]);
        assert!(
            !w[0].contains("PH9-CHK-002"),
            "must not offer the junction cause on the solver that handles junctions: {}",
            w[0]
        );
        // Same sentence as the Hallén arm, composed rather than hand-copied.
        assert!(
            w[0].contains("has negative resistance (Re Z = -5.973 Ω)"),
            "{}",
            w[0]
        );
    }

    /// FND-081: these modes were silent, sinusoidal included. A negative
    /// resistance is physically impossible whatever produced it.
    #[test]
    fn every_basis_reports_a_negative_resistance() {
        let (deck, segs) = deck_and_segs(BENT);
        let sin = negative_resistance_warnings(
            &[row(-5.973)],
            &deck,
            &segs,
            SolverMode::Sinusoidal,
            nec_solver::HallenBasis::Pulse,
            RunLoads::NONE,
        );
        assert_eq!(sin.len(), 1, "{sin:?}");
        assert!(sin[0].contains("-5.973"), "{}", sin[0]);
        for mode in [SolverMode::Pulse, SolverMode::Continuity] {
            let w = negative_resistance_warnings(
                &[row(-5.973)],
                &deck,
                &segs,
                mode,
                nec_solver::HallenBasis::Pulse,
                RunLoads::NONE,
            );
            assert_eq!(w.len(), 1, "{mode:?}: {w:?}");
            assert!(w[0].contains("unvalidated solver"), "{mode:?}: {}", w[0]);
        }
        // Negative control: a physical resistance earns nothing.
        for mode in [SolverMode::Sinusoidal, SolverMode::Pulse] {
            assert!(negative_resistance_warnings(
                &[row(73.0)],
                &deck,
                &segs,
                mode,
                nec_solver::HallenBasis::Pulse,
                RunLoads::NONE
            )
            .is_empty());
        }
    }

    /// One port of a several-port point, with the drive its power is priced from.
    fn port(z_re: f64, v: f64, i_re: f64) -> FeedpointRow {
        FeedpointRow {
            tag: 1,
            seg: 5,
            v_source: Complex64::new(v, 0.0),
            current: Complex64::new(i_re, 0.0),
            z_in: Complex64::new(z_re, 0.0),
        }
    }

    /// FND-330, every basis: net input power decides with several ports. nec2c's
    /// phased pair delivers +6.1230e-3 W and absorbs 1.0912e-3 W; the second port's
    /// −6.4 Ω is no defect. A net-negative point is ONE line, not one per port.
    #[test]
    fn several_ports_are_judged_on_their_net_power() {
        let (deck, segs) = deck_and_segs(BENT);
        // ½·v·i: port 1 +6.123e-3 W, port 2 −1.0912e-3 W.
        let passive = [port(23.2, 1.0, 12.246e-3), port(-6.4, 1.0, -2.1824e-3)];
        // Net negative: port 1 +1e-6 W, port 2 −6e-6 W.
        let wrong = [port(-2.1, 1.0, 2e-6), port(0.1, 1.0, -12e-6)];
        for mode in [
            SolverMode::Hallen,
            SolverMode::Mpie,
            SolverMode::Sinusoidal,
            SolverMode::Pulse,
            SolverMode::Continuity,
        ] {
            let w = negative_resistance_warnings(
                &passive,
                &deck,
                &segs,
                mode,
                nec_solver::HallenBasis::Pulse,
                RunLoads::NONE,
            );
            assert!(w.is_empty(), "{mode:?}: a passive array earned {w:?}");
            let w = negative_resistance_warnings(
                &wrong,
                &deck,
                &segs,
                mode,
                nec_solver::HallenBasis::Pulse,
                RunLoads::NONE,
            );
            assert_eq!(w.len(), 1, "{mode:?}: {w:?}");
            assert!(
                w[0].contains("together deliver negative power"),
                "{mode:?}: {}",
                w[0]
            );
        }
        // The sweep counter sees the same verdict.
        let witness = |rows: &[FeedpointRow]| {
            nec_solver::validate::passivity_witness_re(
                &rows.iter().map(|r| r.z_in.re).collect::<Vec<_>>(),
                super::solve_session::rows_net_power_w(rows),
            )
        };
        assert!(witness(&passive).is_some_and(|z| z >= 0.0));
        assert!(witness(&wrong).is_some_and(|z| z < 0.0));
    }

    /// `--hosts` refuses `--ground-solver sommerfeld`, so its low-ground caveat must
    /// not name it (FND-217). Differential, on a deck the remedy applies to: the
    /// producer offered the remedy DOES name it here, so the fixture earns it, and
    /// the distributed path does not.
    #[test]
    fn the_distributed_caveats_name_the_sommerfeld_remedy_in_the_default_basis_only() {
        let (deck, segs) = deck_and_segs(
            "GW 1 21 -5.28 0 0.6 5.28 0 0.6 .001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n",
        );
        let ground = nec_solver::ground_model_from_deck(&deck);
        let offered = nec_solver::validate::hallen_geometry_caveats(
            &deck,
            &segs,
            &[],
            &ground,
            14.2e6,
            false,
            nec_solver::validate::Remedies {
                mpie: Some(crate::solve_session::CLI_MPIE_REMEDY),
                mpie_low_ground: Some(crate::solve_session::CLI_MPIE_REMEDY),
                sommerfeld: Some(crate::solve_session::CLI_SOMMERFELD_REMEDY),
                linear: Some(crate::solve_session::CLI_LINEAR_REMEDY),
            },
            nec_solver::HallenBasis::Pulse,
        );
        assert!(
            offered
                .iter()
                .any(|w| w.contains("--ground-solver sommerfeld")),
            "the fixture must earn the remedy: {offered:?}"
        );
        let distributed = |basis, asked| {
            distributed_pre_solve_caveats(
                &deck,
                &segs,
                &ground,
                &[14.2e6],
                SolverMode::Hallen,
                basis,
                asked,
            )
        };
        let low = |w: &[String]| w.iter().any(|w| w.contains("above finite ground"));
        let named = |w: &[String]| w.iter().any(|w| w.contains("--ground-solver sommerfeld"));
        // `--hosts` refuses the flag in the pulse basis, so its caveat must not name it.
        let pulse = distributed(nec_solver::HallenBasis::Pulse, GroundSolver::Rcm);
        assert!(low(&pulse) && !named(&pulse), "{pulse:?}");
        // In the default basis it takes it, and a run that took it has no such caveat.
        let linear = distributed(nec_solver::HallenBasis::Linear, GroundSolver::Rcm);
        assert!(low(&linear) && named(&linear), "{linear:?}");
        let asked = distributed(nec_solver::HallenBasis::Linear, GroundSolver::Sommerfeld);
        assert!(!low(&asked) && !named(&asked), "{asked:?}");
    }

    /// Low over a finite ground, with two arms slanted 45° meeting a one-segment top run:
    /// it earns the low-ground, bent-conductor and slanted-over-ground caveats — three
    /// separate pre-solve caveats, which is what makes it useful: a deck earning one
    /// cannot tell a complete set from a lucky one. (A T with a one-segment stem
    /// served here until FND-251 made Hallén refuse it.)
    ///
    /// The top run is solved in three pieces since FND-504, which models the bends, so the
    /// other two are earned by a small stub whose run is too short to split.
    fn low_bent() -> String {
        format!(
            "GW 1 13 -1.5 0 0.634 0 0 2.134 0.001\nGW 2 1 0 0 2.134 0.3 0 2.134 0.001\nGW 3 13 0.3 0 2.134 1.8 0 0.634 0.001\n{}GE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 5 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
            crate::unsplit_runs::STUB_JOG
        )
    }

    #[test]
    fn the_distributed_caveats_come_from_the_shared_producer() {
        // Asserts the distributed path's set IS the shared producer's, rather than
        // re-listing the three calls in the test body. That earlier oracle was
        // circular in the way that mattered: a fourth caveat added to
        // `hallen_geometry_caveats` would have left both sides unchanged and the
        // test green while parity broke. Comparing against the producer makes the
        // fourth caveat arrive on both sides by construction.
        let (deck, segs) = deck_and_segs(&low_bent());
        let ground = nec_solver::ground_model_from_deck(&deck);

        let produced = nec_solver::validate::hallen_geometry_caveats(
            &deck,
            &segs,
            &[],
            &ground,
            14.2e6,
            false,
            nec_solver::validate::Remedies::without_sommerfeld(
                super::HOSTS_MPIE_REMEDY,
                crate::solve_session::CLI_LINEAR_REMEDY,
            ),
            nec_solver::HallenBasis::Pulse,
        );
        assert!(
            produced.len() >= 3,
            "fixture must earn several caveats or this proves little: {produced:?}"
        );

        let distributed = distributed_pre_solve_caveats(
            &deck,
            &segs,
            &ground,
            &[14.2e6],
            SolverMode::Hallen,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm,
        );
        assert_eq!(
            distributed, produced,
            "a single-frequency distributed run must emit exactly the shared set"
        );
    }

    #[test]
    fn a_non_hallen_distributed_run_gets_no_hallen_caveats() {
        // The local path skips all three under MPIE, which models junctions, loops
        // and the surface wave correctly. `--hosts --solver mpie` is reachable
        // (FND-018), and the topology caveat says "re-run with `--solver mpie`" —
        // nonsense to someone already running it. Parity with the local path means
        // gating the same way, not emitting unconditionally.
        let (deck, segs) = deck_and_segs(&low_bent());
        let ground = nec_solver::ground_model_from_deck(&deck);
        assert!(
            !distributed_pre_solve_caveats(
                &deck,
                &segs,
                &ground,
                &[14.2e6],
                SolverMode::Hallen,
                nec_solver::HallenBasis::Pulse,
                GroundSolver::Rcm
            )
            .is_empty(),
            "fixture must earn caveats on the Hallén path"
        );
        assert!(
            distributed_pre_solve_caveats(
                &deck,
                &segs,
                &ground,
                &[14.2e6],
                SolverMode::Mpie,
                nec_solver::HallenBasis::Pulse,
                GroundSolver::Rcm
            )
            .is_empty(),
            "the MPIE solves all three correctly; the caveats do not apply"
        );
    }

    /// FND-305 under `--hosts`: two `EX` cards on one segment are one feedpoint,
    /// so the multi-feed refusal (FND-304) does not fire. The override warning is
    /// solver-neutral, printed once above the `--hosts` branch, so the controller's
    /// Hallén caveats must not repeat it.
    #[test]
    fn a_doubly_fed_single_feed_is_one_distributed_feedpoint_with_its_warning() {
        let (deck, segs) = deck_and_segs(
            "GW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 11 0 1 0\nEX 0 1 11 0 0.5 0\n\
             FR 0 1 0 0 14.2 0\nEN\n",
        );
        let ground = nec_solver::ground_model_from_deck(&deck);
        assert_eq!(nec_solver::more_than_one_feedpoint(&deck, &segs), None);
        let caveats = distributed_pre_solve_caveats(
            &deck,
            &segs,
            &ground,
            &[14.2e6],
            SolverMode::Hallen,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm,
        );
        let count = |ws: &[String]| {
            ws.iter()
                .filter(|w| w.contains("NEC-2 applies only the last"))
                .count()
        };
        assert_eq!(count(&caveats), 0, "{caveats:?}");
        let neutral = nec_solver::validate::solver_neutral_warnings(
            &deck,
            &segs,
            nec_solver::validate::RunFrequencies::Deck,
        );
        assert_eq!(count(&neutral), 1, "{neutral:?}");
        // Control: two segments are two feedpoints and refused.
        let (deck, segs) = deck_and_segs(
            "GW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 11 0 1 0\nEX 0 1 5 0 0.5 0\n\
             FR 0 1 0 0 14.2 0\nEN\n",
        );
        assert_eq!(nec_solver::more_than_one_feedpoint(&deck, &segs), Some(2));
    }

    /// FND-504 (PR 9h, 9i): under `--hosts` the controller says that a loop or a radius step
    /// has no reference in the linear basis, and a radius step none in pulse, in free space, over the ground and on it: the
    /// worker's reply carries only what its own solve earned.
    #[test]
    fn the_controller_labels_what_has_no_reference() {
        let ring = "GW 1 6 0 0 3 2.5 0 3 0.001\nGW 2 6 2.5 0 3 2.5 0 5.5 0.001\n\
                    GW 3 6 2.5 0 5.5 0 0 5.5 0.001\nGW 4 6 0 0 5.5 0 0 3 0.001\nGE 0\n\
                    EX 0 1 3 0 1 0\nFR 0 1 0 0 14 0\nEN\n";
        let arch = "GW 1 6 0 0 0 0 0 2.5 0.001\nGW 2 6 0 0 2.5 3 0 2.5 0.001\n\
                    GW 3 6 3 0 2.5 3 0 0 0.001\nGE 1\nGN 1\nEX 0 2 3 0 1 0\n\
                    FR 0 1 0 0 14 0\nEN\n";
        let step = "GW 1 6 0 0 3 0 0 6 0.001\nGW 2 6 0 0 6 0 0 9 0.002\nGE 0\nGN 1\n\
                    EX 0 1 3 0 1 0\nFR 0 1 0 0 14 0\nEN\n";
        let over = ring.replace("GE 0\n", "GE 0\nGN 0 0 0 0 13 0.005\n");
        for (text, what, in_pulse) in [
            (ring, "this closed loop", 0),
            (&over, "this closed loop", 0),
            (arch, "this loop closed through the ground", 0),
            (step, "this radius step", 1),
        ] {
            let (deck, segs) = deck_and_segs(text);
            let ground = nec_solver::ground_model_from_deck(&deck);
            for (basis, want) in [
                (nec_solver::HallenBasis::Linear, 1),
                (nec_solver::HallenBasis::Pulse, in_pulse),
            ] {
                let said = distributed_pre_solve_caveats(
                    &deck,
                    &segs,
                    &ground,
                    &[14e6],
                    SolverMode::Hallen,
                    basis,
                    GroundSolver::Rcm,
                );
                let n = said.iter().filter(|w| w.contains(what)).count();
                assert_eq!(n, want, "{what}: {said:?}");
            }
        }
    }

    /// FND-504: `--hosts` carries the pulse basis's warning on a straight run it solves in
    /// three pieces, computed by the controller from the deck; the linear basis has none.
    #[test]
    fn the_distributed_caveats_name_a_split_run_in_pulse() {
        let (deck, segs) = deck_and_segs(
            "GW 2 21 -4.34 0 7.5 -0.01 0 10 .001\nGW 1 1 -0.01 0 10 0.01 0 10 .001\n\
             GW 3 21 0.01 0 10 4.34 0 7.5 .001\nGE 0\nEX 0 1 1 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n",
        );
        let ground = nec_solver::ground_model_from_deck(&deck);
        for (basis, want) in [
            (nec_solver::HallenBasis::Pulse, 1),
            (nec_solver::HallenBasis::Linear, 0),
        ] {
            let said = distributed_pre_solve_caveats(
                &deck,
                &segs,
                &ground,
                &[14.2e6],
                SolverMode::Hallen,
                basis,
                GroundSolver::Rcm,
            );
            let ours: Vec<_> = said.iter().filter(|w| w.contains("three pieces")).collect();
            assert_eq!(ours.len(), want, "{said:?}");
            assert!(ours.iter().all(|w| w.contains("tag 1 segment 1")
                && w.ends_with("re-run with `--hallen-basis linear`")));
        }
    }

    /// FND-294: `--hosts` carries the free-end feed caveat, which the controller
    /// computes from the deck before any worker is asked; an interior feed does
    /// not earn it.
    #[test]
    fn the_distributed_caveats_name_a_feed_at_a_free_wire_end() {
        let deck = |seg: u32| {
            format!("GW 1 11 0 0 0 0 0 5 0.001\nGE 0\nEX 0 1 {seg} 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n")
        };
        let caveats = |seg: u32| {
            let (deck, segs) = deck_and_segs(&deck(seg));
            let ground = nec_solver::ground_model_from_deck(&deck);
            distributed_pre_solve_caveats(
                &deck,
                &segs,
                &ground,
                &[29.9e6],
                SolverMode::Hallen,
                nec_solver::HallenBasis::Pulse,
                GroundSolver::Rcm,
            )
        };
        let end = caveats(1);
        assert!(
            end.iter()
                .any(|w| w.contains("tag 1 segment 1 is on a segment at a free wire end")),
            "{end:?}"
        );
        let interior = caveats(2);
        assert!(
            !interior.iter().any(|w| w.contains("free wire end")),
            "{interior:?}"
        );
    }

    /// FND-011: `--exec gpu` must reach the workers, or GPU-capable remote nodes
    /// never use their GPU. It does — PH7-CHK-004 wired it — but the derivation
    /// sat inside `run_distributed_solve`, which no test can call, so the finding
    /// stood open long after the code it described had changed.
    #[test]
    fn a_gpu_run_asks_its_workers_for_the_gpu() {
        assert_eq!(worker_exec_preference(ExecutionMode::Gpu), "gpu");
    }

    /// ...and nothing else does. `Hybrid` splits work on the *controller*, which
    /// says nothing about what a remote node should do with its own task, so
    /// asking every worker for a GPU would be a claim the flag never made.
    #[test]
    fn only_a_gpu_run_asks_its_workers_for_the_gpu() {
        for mode in [ExecutionMode::Cpu, ExecutionMode::Hybrid] {
            assert_eq!(worker_exec_preference(mode), "cpu", "{mode:?}");
        }
    }

    /// FND-041's second-order defect: the local CLI prints a parse warning once,
    /// so echoing the worker's copy per frequency turned 1 line into M+1 for an
    /// M-point sweep.
    #[test]
    fn a_repeated_worker_caveat_is_printed_once_per_sweep() {
        let mut seen = std::collections::HashSet::new();
        let w = vec!["line 5: unknown card 'ZZ'".to_string()];
        let first = worker_warning_lines("ssh:hostA", &w, &mut seen);
        assert_eq!(first.len(), 1, "the first point must print it");
        assert!(first[0].contains("ssh:hostA") && first[0].contains("ZZ"));
        assert!(
            worker_warning_lines("ssh:hostA", &w, &mut seen).is_empty(),
            "the second frequency point must not repeat it"
        );
    }

    /// ...but the same text from a *different* worker is its own fact. A
    /// mixed-version pool is exactly when that distinction matters, so deduping
    /// on the message alone would hide which host disagreed.
    #[test]
    fn the_same_caveat_from_another_worker_is_still_shown() {
        let mut seen = std::collections::HashSet::new();
        let w = vec!["line 5: unknown card 'ZZ'".to_string()];
        assert_eq!(worker_warning_lines("ssh:hostA", &w, &mut seen).len(), 1);
        let other = worker_warning_lines("ssh:hostB", &w, &mut seen);
        assert_eq!(other.len(), 1, "hostB's copy is a separate fact");
        assert!(other[0].contains("ssh:hostB"));
    }

    #[test]
    fn a_worker_with_no_caveats_prints_nothing() {
        let mut seen = std::collections::HashSet::new();
        assert!(worker_warning_lines("ssh:hostA", &[], &mut seen).is_empty());
    }

    fn solved_at(frequency_hz: f64) -> nec_worker::DispatchOutcome {
        Ok((
            nec_worker::TaskResult::Ok {
                task_id: "na-0".to_string(),
                frequency_hz,
                impedance: nec_worker::Impedance {
                    re_ohm: 60.7,
                    im_ohm: -80.9,
                },
                vswr_50: 3.9,
                feedpoint_current_mag: 0.01,
                feedpoint_current_phase_deg: 50.0,
                exec_used: "cpu".to_string(),
                mesh: nec_worker::MESH.to_string(),
                hallen_basis: "pulse".to_string(),
                ground_solved: "none".to_string(),
                warnings: Vec::new(),
            },
            "ssh:hostA".to_string(),
        ))
    }

    /// FND-326's tripwire (O4): a solved result for another frequency fails the
    /// point, naming both frequencies, and is never printed as its number.
    #[test]
    fn a_result_for_another_frequency_fails_the_point() {
        let err = refuse_misattributed_result(13.5e6, solved_at(13.0e6))
            .expect_err("a 13 MHz answer must not be the 13.5 MHz point's number");
        assert!(
            err.contains("13000000") && err.contains("13500000") && err.contains("ssh:hostA"),
            "{err}"
        );
    }

    /// The control: the matching frequency passes through untouched, and an
    /// `Error` (which carries 0.0 for an unreadable task) is not judged.
    #[test]
    fn a_result_for_its_own_frequency_passes() {
        assert!(refuse_misattributed_result(13.0e6, solved_at(13.0e6)).is_ok());
        // An older worker's answer, a bit off its own point (FND-565).
        let (sent, read) = (3_764_000.000_000_000_5, 3_764_000.000_000_001);
        assert!(refuse_misattributed_result(sent, solved_at(read)).is_ok());
        let error = Ok((
            nec_worker::TaskResult::Error {
                task_id: "unknown".to_string(),
                frequency_hz: 0.0,
                error_code: nec_worker::ErrorCode::ParseError,
                error_message: "x".to_string(),
                warnings: Vec::new(),
            },
            "local".to_string(),
        ));
        assert!(matches!(
            refuse_misattributed_result(13.0e6, error),
            Ok((nec_worker::TaskResult::Error { .. }, _))
        ));
    }

    #[test]
    fn a_worker_that_fell_back_to_cpu_says_so() {
        // FND-040. `--exec gpu` against a host that did not use one produced a CPU
        // solve and total silence, while the local CLI warns.
        let w = exec_fallback_warning(ExecutionMode::Gpu, true, "cpu", "node-2").expect("warning");
        assert!(w.contains("node-2"), "{w}");
        assert!(w.contains("not the gpu you asked for"), "{w}");

        // It must not assert WHY. The worker also declines the device for a small
        // deck, for non-free-space ground, and for any live LD/TL/NT stamp — so
        // "that host has no usable adapter", which the first version said, is
        // false on a healthy GPU cluster running a loaded deck, and the local CLI
        // is silent in exactly that case.
        assert!(
            !w.contains("adapter"),
            "the controller cannot know the cause: {w}"
        );

        // Got what was asked for: nothing to say.
        assert_eq!(
            exec_fallback_warning(ExecutionMode::Gpu, true, "gpu", "node-2"),
            None
        );

        // Never asked for gpu: a cpu run is not a fallback. Without this the
        // warning fires on every ordinary distributed run.
        assert_eq!(
            exec_fallback_warning(ExecutionMode::Cpu, true, "cpu", "node-2"),
            None
        );
        assert_eq!(
            exec_fallback_warning(ExecutionMode::Hybrid, true, "cpu", "node-2"),
            None
        );

        // And `--exec` never passed: the startup probe can select Gpu from the
        // CONTROLLER's adapter, which says nothing about a remote host. Warning
        // there would name a request the user never made.
        assert_eq!(
            exec_fallback_warning(ExecutionMode::Gpu, false, "cpu", "node-2"),
            None
        );
    }

    /// The device solves the pulse basis only (FND-504), and a run in the other says so
    /// in one sentence, which names what the user did or did not type.
    #[test]
    fn a_run_off_the_device_says_its_basis_and_whether_it_was_named() {
        use nec_solver::HallenBasis::{Linear, Pulse};
        assert_eq!(basis_off_the_device(Pulse, true), None);
        assert_eq!(basis_off_the_device(Pulse, false), None);
        assert_eq!(
            basis_off_the_device(Linear, false).as_deref(),
            Some("the default basis `linear` runs on the CPU")
        );
        assert_eq!(
            basis_off_the_device(Linear, true).as_deref(),
            Some("the basis `linear` runs on the CPU")
        );
        assert_eq!(
            DEVICE_BASIS_REMEDY,
            "the device solves `--hallen-basis pulse` only"
        );
    }

    /// Without `--exec` and without a basis the pick is the CPU; the line names
    /// `--hallen-basis pulse` only where the pick for the same deck in that basis is the
    /// device (FND-504).
    #[test]
    fn the_default_basis_stays_on_the_cpu_and_names_pulse_where_the_device_would_win() {
        let why = "the default basis `linear` runs on the CPU";
        let c = cal(Some(550), Some(600));
        let pick = |n: usize, adapter: &str| {
            auto_select_execution_mode(n, n + 2, 1, 8, Ok(()), Ok(Some(&c)), false, || {
                Some((16_384, key(adapter)))
            })
        };
        let host = c.key.adapter.clone();
        let wins = auto_off_the_device(why, Some(pick(550, &host)));
        assert_eq!(wins.mode, ExecutionMode::Cpu);
        assert_eq!(
            wins.reason,
            format!("{why}; `--hallen-basis pulse` solves this deck on the GPU")
        );
        // Below the crossover, calibrated on another GPU, or not calibrated: no word
        // of any of it.
        for in_pulse in [Some(pick(549, &host)), Some(pick(550, "Another GPU")), None] {
            let quiet = auto_off_the_device(why, in_pulse);
            assert_eq!(
                (quiet.mode, quiet.reason.as_str()),
                (ExecutionMode::Cpu, why)
            );
        }
    }

    #[test]
    fn a_clean_deck_earns_no_distributed_caveats() {
        let (deck, segs) = deck_and_segs(
            "GW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let ground = nec_solver::ground_model_from_deck(&deck);
        assert!(distributed_pre_solve_caveats(
            &deck,
            &segs,
            &ground,
            &[14.2e6],
            SolverMode::Hallen,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm
        )
        .is_empty());
    }

    #[test]
    fn a_partly_low_sweep_says_how_many_points_it_affects() {
        // Raising the frequency shrinks lambda, so a fixed height stops being
        // "low". A sweep straddling the 0.1 lambda threshold must not imply the
        // caveat applies to every point.
        let (deck, segs) = deck_and_segs(&low_bent());
        let ground = nec_solver::ground_model_from_deck(&deck);
        let freqs = [14.2e6, 30.0e6, 60.0e6];
        let tripping = freqs
            .iter()
            .filter(|f| {
                nec_solver::validate::low_finite_ground_warning(&segs, &ground, **f, false)
                    .is_some()
            })
            .count();
        assert!(
            tripping > 0 && tripping < freqs.len(),
            "fixture must straddle the threshold, got {tripping}/{}",
            freqs.len()
        );
        let out = distributed_pre_solve_caveats(
            &deck,
            &segs,
            &ground,
            &freqs,
            SolverMode::Hallen,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm,
        );
        assert!(
            out.iter()
                .any(|w| w.contains(&format!("{tripping} of {} swept frequencies", freqs.len()))),
            "must say how many points are affected: {out:?}"
        );
    }

    #[test]
    fn the_low_ground_check_uses_the_worst_case_frequency_not_the_first() {
        // The caveat trips below 0.1 lambda, so the LOWEST frequency is the worst
        // case. A sweep whose lowest point is not its first would be missed
        // entirely by anything that just looked at `freqs_hz[0]` — and an
        // ascending fixture cannot tell the two apart, which my first attempt at
        // this test did not.
        let (deck, segs) = deck_and_segs(&low_bent());
        let ground = nec_solver::ground_model_from_deck(&deck);

        let descending = [60.0e6, 30.0e6, 14.2e6];
        assert_eq!(
            nec_solver::validate::low_finite_ground_warning(&segs, &ground, 60.0e6, false),
            None,
            "fixture must NOT trip at its first frequency"
        );
        assert!(
            nec_solver::validate::low_finite_ground_warning(&segs, &ground, 14.2e6, false)
                .is_some(),
            "fixture must trip at its lowest frequency"
        );

        let out = distributed_pre_solve_caveats(
            &deck,
            &segs,
            &ground,
            &descending,
            SolverMode::Hallen,
            nec_solver::HallenBasis::Pulse,
            GroundSolver::Rcm,
        );
        assert!(
            out.iter().any(|w| w.contains("above finite ground")),
            "the low-ground caveat must survive a descending sweep: {out:?}"
        );
    }

    #[test]
    fn a_negative_distributed_result_earns_a_caveat_naming_the_real_feedpoint() {
        let (deck, segs) = deck_and_segs(BENT);
        let w = distributed_negative_resistance_warnings(
            -5.973,
            &deck,
            &segs,
            SolverMode::Hallen,
            nec_solver::HallenBasis::Pulse,
            &[14.2e6],
        );
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("negative resistance"), "{}", w[0]);
        assert!(w[0].contains("PH9-CHK-002"), "{}", w[0]);
        // The wire protocol does not return tag/seg, and the controller fabricates
        // 0/0 for the sweep summary. A caveat pointing at segment 0 would name
        // nothing, so it resolves the real feedpoint from the deck's EX card.
        assert!(
            w[0].contains("tag 1 segment 5"),
            "must name the real feedpoint, not the fabricated 0/0: {}",
            w[0]
        );
    }

    #[test]
    fn a_positive_distributed_result_earns_nothing() {
        let (deck, segs) = deck_and_segs(BENT);
        assert!(distributed_negative_resistance_warnings(
            74.24,
            &deck,
            &segs,
            SolverMode::Hallen,
            nec_solver::HallenBasis::Pulse,
            &[14.2e6]
        )
        .is_empty());
    }

    #[test]
    fn the_caveat_names_the_same_feedpoint_the_worker_reported() {
        // This deck has an `EX 5` before its `EX 0`. Before FND-031 the answer
        // depended on which file you asked: the worker skipped type 5 entirely
        // (and rejected a type-5-only deck outright), while the CLI's local path
        // took it. Both now call `first_delta_gap_feedpoint`, so the caveat names
        // the segment the reported impedance actually came from — the first
        // delta-gap source in deck order, here the `EX 5` on tag 2 segment 3.
        let (deck, segs) = deck_and_segs(
            "GW 1 21 -5.0 0 0.0 0.0 0 3.0 0.001\nGW 2 21 0.0 0 3.0 5.0 0 0.0 0.001\nGE 0\nEX 5 2 3 0 1.0 0.0\nEX 0 1 5 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let w = distributed_negative_resistance_warnings(
            -5.973,
            &deck,
            &segs,
            SolverMode::Hallen,
            nec_solver::HallenBasis::Pulse,
            &[14.2e6],
        );
        assert_eq!(w.len(), 1, "{w:?}");
        let expected = nec_solver::first_delta_gap_feedpoint(&deck).expect("a delta-gap feedpoint");
        assert!(
            w[0].contains(&format!(
                "tag {} segment {}",
                expected.tag, expected.segment
            )),
            "must name the shared seam's answer: {}",
            w[0]
        );
        assert!(w[0].contains("tag 2 segment 3"), "{}", w[0]);
    }

    #[test]
    fn a_plane_wave_ex_is_not_mistaken_for_the_feedpoint() {
        // A plane-wave EX carries NTHETA/NPHI in the fields a voltage source uses
        // for tag and segment. Taking the first EX of any type would name a "tag"
        // and "segment" that are grid dimensions — the CLI's local path skips them
        // for exactly this reason.
        let (deck, segs) = deck_and_segs(
            "GW 1 21 -5.0 0 0.0 0.0 0 3.0 0.001\nGW 2 21 0.0 0 3.0 5.0 0 0.0 0.001\nGE 0\nEX 1 7 9 0 0.0 0.0\nEX 0 1 5 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n",
        );
        let w = distributed_negative_resistance_warnings(
            -5.973,
            &deck,
            &segs,
            SolverMode::Hallen,
            nec_solver::HallenBasis::Pulse,
            &[14.2e6],
        );
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(
            w[0].contains("tag 1 segment 5"),
            "must name the voltage source, not the plane wave's NTHETA/NPHI: {}",
            w[0]
        );
    }

    #[test]
    fn a_non_hallen_distributed_run_gets_no_hallen_diagnosis() {
        // Only Hallén reaches the worker today, but that invariant lives in another
        // crate. If a worker ever gains the MPIE, this must not go on telling
        // someone already running it to cross-check with `--solver mpie`.
        let (deck, segs) = deck_and_segs(BENT);
        assert!(distributed_negative_resistance_warnings(
            -5.973,
            &deck,
            &segs,
            SolverMode::Mpie,
            nec_solver::HallenBasis::Pulse,
            &[14.2e6]
        )
        .is_empty());
    }

    #[test]
    fn detects_fournec2_dropin_profile_by_kernel_name() {
        assert_eq!(
            detect_compatibility_profile("/tmp/nec2dxs500"),
            CompatibilityProfile::FourNec2DropIn
        );
        assert_eq!(
            detect_compatibility_profile("C:/4nec2/EXE/nec2dxs1K5.exe"),
            CompatibilityProfile::FourNec2DropIn
        );
        assert_eq!(
            detect_compatibility_profile("C:/4nec2/EXE/NEC2DXS3K0.EXE"),
            CompatibilityProfile::FourNec2DropIn
        );
        assert_eq!(
            detect_compatibility_profile("/opt/4nec2/nec2dxs5k0"),
            CompatibilityProfile::FourNec2DropIn
        );
        assert_eq!(
            detect_compatibility_profile("/opt/4nec2/nec2dxs8k0"),
            CompatibilityProfile::FourNec2DropIn
        );
        assert_eq!(
            detect_compatibility_profile("/opt/4nec2/nec2dxs11k"),
            CompatibilityProfile::FourNec2DropIn
        );
        assert_eq!(
            detect_compatibility_profile("C:/tools/4nec2-kernel"),
            CompatibilityProfile::FourNec2DropIn
        );
    }

    #[test]
    fn keeps_native_profile_for_unknown_nec2dxs_like_names() {
        assert_eq!(
            detect_compatibility_profile("/tmp/nec2dxs750"),
            CompatibilityProfile::Native
        );
        assert_eq!(
            detect_compatibility_profile("/tmp/custom-nec2dxs-wrapper"),
            CompatibilityProfile::Native
        );
    }

    #[test]
    fn detects_dropin_profile_when_known_kernel_name_is_embedded_as_token() {
        assert_eq!(
            detect_compatibility_profile("/tmp/fnec-dropin-alias-nec2dxs500-123"),
            CompatibilityProfile::FourNec2DropIn
        );
    }

    #[test]
    fn keeps_native_profile_for_default_binary_name() {
        assert_eq!(
            detect_compatibility_profile("/usr/bin/fnec"),
            CompatibilityProfile::Native
        );
    }

    fn key(adapter: &str) -> crate::exec_calibration::HostKey {
        crate::exec_calibration::HostKey {
            adapter: adapter.into(),
            backend: "Vulkan".into(),
            device_type: "DiscreteGpu".into(),
            driver: "1.0".into(),
            cpu: "Some CPU".into(),
        }
    }

    /// A calibration as `fnec calibrate` would write it: 550 for one point, 600 for
    /// a sweep on 8 threads.
    fn cal(one: Option<usize>, sweep: Option<usize>) -> crate::exec_calibration::Calibration {
        crate::exec_calibration::Calibration {
            schema: crate::exec_calibration::SCHEMA,
            epoch: crate::exec_calibration::CALIBRATION_EPOCH,
            key: key("Calibrated GPU"),
            one_point_min_segs: one,
            sweep_min_segs: sweep,
            sweep_threads: 8,
            measured_up_to: 2000,
            samples: vec![],
        }
    }

    /// The pick's boundaries are the host's calibration, with the device injected.
    /// Never `Hybrid`.
    #[test]
    fn auto_pick_crosses_over_at_the_calibrated_sizes() {
        let c = cal(Some(550), Some(600));
        let pick = |n: usize, points: usize| {
            auto_select_execution_mode(n, n + 2, points, 8, Ok(()), Ok(Some(&c)), false, || {
                Some((16_384, key("Calibrated GPU")))
            })
            .mode
        };
        assert_eq!(pick(549, 1), ExecutionMode::Cpu);
        assert_eq!(pick(550, 1), ExecutionMode::Gpu);
        assert_eq!(pick(599, 24), ExecutionMode::Cpu);
        assert_eq!(pick(600, 24), ExecutionMode::Gpu);
        // Beyond what was measured, a GPU that won keeps winning: the CPU grows as N³.
        assert_eq!(pick(5000, 1), ExecutionMode::Gpu);
    }

    /// Without a calibration that applies to this run, the pick is the CPU, and says
    /// why — never a guess presented as a measurement.
    #[test]
    fn auto_pick_stays_on_the_cpu_without_a_calibration_for_this_host() {
        let no_device = || -> Option<(usize, crate::exec_calibration::HostKey)> {
            panic!("an uncalibrated pick must not touch the GPU")
        };
        let none = auto_select_execution_mode(2000, 2002, 1, 8, Ok(()), Ok(None), false, no_device);
        assert_eq!(none.mode, ExecutionMode::Cpu);
        assert!(
            none.reason.contains("`fnec calibrate` lets it be picked"),
            "{}",
            none.reason
        );

        let unreadable =
            auto_select_execution_mode(2000, 2002, 1, 8, Ok(()), Err("bad toml"), false, no_device);
        assert_eq!(unreadable.mode, ExecutionMode::Cpu);
        assert!(
            unreadable.reason.contains("bad toml"),
            "{}",
            unreadable.reason
        );

        let c = cal(Some(550), Some(600));
        let elsewhere =
            auto_select_execution_mode(2000, 2002, 1, 8, Ok(()), Ok(Some(&c)), false, || {
                Some((16_384, key("Another GPU")))
            });
        assert_eq!(elsewhere.mode, ExecutionMode::Cpu);
        assert!(
            elsewhere.reason.contains("Another GPU"),
            "{}",
            elsewhere.reason
        );

        // A sweep calibrated on 8 threads says nothing about a run on 4.
        let threads =
            auto_select_execution_mode(2000, 2002, 24, 4, Ok(()), Ok(Some(&c)), false, no_device);
        assert_eq!(threads.mode, ExecutionMode::Cpu);
        // The whole sentence, so a literal broken over a line without its `\`
        // continuation (FND-400: "this run has              4") fails here.
        assert_eq!(
            threads.reason,
            "this host's sweep calibration was measured with 8 CPU threads, this run has 4 \
             — run `fnec calibrate` again"
        );

        // A host that declined the offer is told so, not asked to run calibrate as if new.
        let declined =
            auto_select_execution_mode(2000, 2002, 1, 8, Ok(()), Ok(None), true, no_device);
        assert_eq!(declined.mode, ExecutionMode::Cpu);
        assert!(declined.reason.contains("declined"), "{}", declined.reason);

        // An integrated GPU that never won.
        let never_cal = cal(None, None);
        let never = auto_select_execution_mode(
            5000,
            5002,
            1,
            8,
            Ok(()),
            Ok(Some(&never_cal)),
            false,
            no_device,
        );
        assert_eq!(never.mode, ExecutionMode::Cpu);
        assert!(
            never.reason.contains("did not beat the CPU"),
            "{}",
            never.reason
        );
    }

    #[test]
    fn auto_pick_stays_on_the_cpu_without_a_gpu_or_a_deck_it_solves() {
        let c = cal(Some(550), Some(600));
        let none =
            auto_select_execution_mode(2000, 2002, 1, 8, Ok(()), Ok(Some(&c)), false, || None);
        assert_eq!(none.mode, ExecutionMode::Cpu);
        assert!(none.reason.contains("no hardware GPU"), "{}", none.reason);

        let full =
            auto_select_execution_mode(2000, 2002, 1, 8, Ok(()), Ok(Some(&c)), false, || {
                Some((1000, key("Calibrated GPU")))
            });
        assert_eq!(full.mode, ExecutionMode::Cpu);
        assert!(
            full.reason.contains("more than the GPU holds"),
            "{}",
            full.reason
        );

        let class = auto_select_execution_mode(
            2000,
            2002,
            1,
            8,
            Err("a bend"),
            Ok(Some(&c)),
            false,
            || panic!("an ineligible deck must not touch the GPU"),
        );
        assert_eq!(class.mode, ExecutionMode::Cpu);
        assert!(class.reason.contains("a bend"), "{}", class.reason);

        // Below the crossover the device is not even asked about.
        let small = auto_select_execution_mode(51, 53, 1, 8, Ok(()), Ok(Some(&c)), false, || {
            panic!("a small deck must not touch the GPU")
        });
        assert_eq!(small.mode, ExecutionMode::Cpu);
    }

    #[test]
    fn a_non_unicode_argument_is_refused_naming_it_and_the_program_name_is_kept() {
        assert_eq!(utf8_args(Vec::new()), Ok(Vec::new()));
        let ok = utf8_args(vec!["fnec".into(), "deck.nec".into()]);
        assert_eq!(ok, Ok(vec!["fnec".to_string(), "deck.nec".to_string()]));
        #[cfg(unix)]
        {
            use std::ffi::OsString;
            use std::os::unix::ffi::OsStringExt;
            let bad = |b: &[u8]| OsString::from_vec(b.to_vec());
            let e = utf8_args(vec![
                "fnec".into(),
                "--solver".into(),
                bad(b"x\tbad\xff.nec"),
            ])
            .expect_err("refused");
            assert!(e.starts_with("argument 2 is not valid Unicode"), "{e}");
            // Debug-quoted: the tab is escaped; the bad byte is shown as U+FFFD.
            assert!(e.contains("\"x\\tbad\u{fffd}.nec\""), "{e}");
            assert!(!e.contains('\t'), "{e}");
            let named =
                utf8_args(vec![bad(b"/opt/\xffnec"), "deck.nec".into()]).expect("argv[0] kept");
            assert_eq!(
                named,
                vec!["/opt/\u{fffd}nec".to_string(), "deck.nec".to_string()]
            );
        }
    }

    /// The profile is read from the raw program name: a kernel name with a byte
    /// that is not Unicode is not a kernel name. Its lossy form,
    /// `nec2dxs500\u{fffd}`, would match: U+FFFD is a token boundary (FND-433).
    #[cfg(unix)]
    #[test]
    fn a_program_name_that_is_not_unicode_is_the_native_profile() {
        use std::os::unix::ffi::OsStrExt;
        let raw = std::ffi::OsStr::from_bytes(b"/opt/4nec2/nec2dxs500\xff");
        assert_eq!(
            detect_compatibility_profile(raw),
            CompatibilityProfile::Native
        );
        assert_eq!(
            detect_compatibility_profile(raw.to_string_lossy().as_ref()),
            CompatibilityProfile::FourNec2DropIn,
            "the lossy name matches, which is why the raw one is read"
        );
    }
}
