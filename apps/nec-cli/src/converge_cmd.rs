// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! `fnec converge`: the convergence-study helper (GAP-012, BL-IMPR-017).
//!
//! Solves a deck at increasing segmentation — the deck itself, then meshed 3× and
//! 9× finer by [`nec_solver::refine`] — and reports every feedpoint's impedance per
//! mesh with whether it has settled, by the rule the corpus holds nec2c's own
//! series to ([`nec_solver::convergence`]): the geometric tail of the last two
//! steps must be within the tolerance on R and on X. A series that does not contract
//! has no such tail and is held to what it can be expected to move over the
//! refinements the wire still allows (FND-523). Two meshes give a step, not a
//! verdict; a series that does not settle is a result, reported and exited 0,
//! because NEC-2's own series does that at a junction or beside a delta gap
//! (FND-256, FND-278).
//!
//! ```text
//! fnec converge [--factors 1,3,9] [--ends keep|centre] [--tol-pct 1] [--tol-ohm 0.5]
//!               [--solver hallen|sinusoidal|mpie] [--hallen-basis pulse|linear]
//!               [--ground-solver rcm|sommerfeld]
//!               [--exec cpu|hybrid|gpu] [--vars <file>] [--output-format text|json] <deck.nec>
//! ```

use std::path::PathBuf;
use std::process::ExitCode;

use nec_solver::convergence::{
    classify, drift_over_meshes_left, meshes_left, remaining_drift, step_ratio, Trend,
};
use nec_solver::refine::{refine_deck, EndRule, MappedRef};

use crate::cli_args::{OutputFormat, UNVALIDATED_SOLVER_CAVEAT};
use crate::exec_profile::{basis_off_the_device, ExecutionMode, DEVICE_BASIS_REMEDY};
use crate::solve_session::{
    self, GroundSolver, ProbeConfig, ProbeFrequencies, SolverMode, CLI_MPIE_REMEDY,
    CLI_SOMMERFELD_REMEDY,
};
use crate::VERSION;

pub const CONVERGE_USAGE: &str = "Usage: fnec converge [--factors 1,3,9] [--ends keep|centre] [--tol-pct 1] [--tol-ohm 0.5] [--solver <hallen|sinusoidal|mpie>] [--hallen-basis <pulse|linear>] [--ground-solver <rcm|sommerfeld>] [--exec <cpu|hybrid|gpu>] [--vars <vars.toml|vars.json>] [--output-format <text|json>] <deck.nec>\n\
    Solves the deck at each factor's mesh (odd factors in geometric progression) and reports\n\
    every feedpoint impedance per mesh and whether its series has settled.";

/// nec2c's thin-wire kernel limit without `EK`, segment length over radius; fnec's
/// own is [`nec_solver::validate::MIN_LENGTH_TO_RADIUS_RATIO`]. A mesh below it is
/// a note for a user who will compare with nec2c, not a refusal.
const NEC2C_THIN_KERNEL_RATIO: f64 = 8.0;

struct Args {
    factors: Vec<u32>,
    ends: EndRule,
    tol_pct: f64,
    tol_ohm: f64,
    solver_mode: SolverMode,
    /// `--hallen-basis`, or `None` when absent (FND-504); resolved in
    /// [`probe_config`].
    hallen_basis: Option<nec_solver::HallenBasis>,
    ground_solver: Option<GroundSolver>,
    execution_mode: ExecutionMode,
    vars_path: Option<PathBuf>,
    output_format: OutputFormat,
    path: PathBuf,
}

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("fnec {}\n{CONVERGE_USAGE}", VERSION);
    eprintln!("error: {msg}");
    ExitCode::from(2)
}

/// The factor list: odd integers, strictly increasing, in geometric progression
/// (the settle rule prices a geometric tail, which 1,3,5 has none of), at least
/// two.
fn parse_factors(raw: &str) -> Result<Vec<u32>, String> {
    let mut factors = Vec::new();
    for tok in raw.split(',') {
        let f: u32 = tok.trim().parse().map_err(|_| {
            format!("invalid --factors value '{raw}' (expected: odd integers, e.g. 1,3,9)")
        })?;
        if f == 0 || f % 2 == 0 {
            return Err(format!(
                "invalid --factors value '{raw}': {f} is not odd — an odd factor keeps a segment \
                 centre at a segment centre"
            ));
        }
        factors.push(f);
    }
    if factors.len() < 2 {
        return Err(format!(
            "invalid --factors value '{raw}': a study needs two meshes or more (three for a verdict)"
        ));
    }
    for w in factors.windows(2) {
        if w[1] <= w[0] {
            return Err(format!(
                "invalid --factors value '{raw}': factors must increase"
            ));
        }
    }
    let ratio = factors[1] / factors[0];
    if factors[1] % factors[0] != 0 || ratio < 3 {
        return Err(format!(
            "invalid --factors value '{raw}': each factor must be the one before times an odd \
             integer of 3 or more (the settle rule prices a geometric tail; 1,3,5 has none)"
        ));
    }
    for w in factors.windows(2) {
        if w[1] != w[0] * ratio {
            return Err(format!(
                "invalid --factors value '{raw}': factors must be in geometric progression \
                 (the settle rule prices a geometric tail; 1,3,5 has none)"
            ));
        }
    }
    Ok(factors)
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut factors = vec![1, 3, 9];
    let mut ends = EndRule::Keep;
    let mut tol_pct = 1.0;
    let mut tol_ohm = 0.5;
    let mut solver_mode = SolverMode::Hallen;
    let mut hallen_basis = None;
    let mut ground_solver = None;
    let mut execution_mode = ExecutionMode::Cpu;
    let mut vars_path = None;
    let mut output_format = OutputFormat::Text;
    let mut path = None;
    let mut experimental = false;
    let mut i = 2usize;
    let value = |i: &mut usize, flag: &str, expected: &str| -> Result<String, String> {
        *i += 1;
        args.get(*i)
            .cloned()
            .ok_or_else(|| format!("missing value after {flag} (expected: {expected})"))
    };
    let positive = |flag: &str, raw: &str| -> Result<f64, String> {
        match raw.parse::<f64>() {
            Ok(v) if v.is_finite() && v >= 0.0 => Ok(v),
            _ => Err(format!(
                "invalid {flag} value '{raw}' (expected: a non-negative number)"
            )),
        }
    };
    while i < args.len() {
        match args[i].as_str() {
            "--factors" => {
                factors = parse_factors(&value(&mut i, "--factors", "odd integers, e.g. 1,3,9")?)?;
            }
            "--ends" => {
                let v = value(&mut i, "--ends", "keep|centre")?;
                ends = match v.as_str() {
                    "keep" => EndRule::Keep,
                    "centre" | "center" => EndRule::Centre,
                    other => {
                        return Err(format!(
                            "invalid --ends value '{other}' (expected: keep|centre)"
                        ))
                    }
                };
            }
            "--tol-pct" => {
                tol_pct = positive("--tol-pct", &value(&mut i, "--tol-pct", "percent")?)?;
            }
            "--tol-ohm" => tol_ohm = positive("--tol-ohm", &value(&mut i, "--tol-ohm", "ohms")?)?,
            "--solver" => {
                let v = value(&mut i, "--solver", &SolverMode::flag_alternation())?;
                solver_mode = SolverMode::from_flag(&v).ok_or_else(|| {
                    format!(
                        "invalid --solver value '{v}' (expected: {})",
                        SolverMode::flag_alternation()
                    )
                })?;
            }
            // The main command's texts, through its own functions (FND-504).
            "--hallen-basis" => {
                i += 1;
                hallen_basis = Some(crate::cli_args::parse_hallen_basis(args.get(i))?);
            }
            "--ground-solver" => {
                let v = value(&mut i, "--ground-solver", "rcm|sommerfeld")?;
                ground_solver = Some(GroundSolver::from_flag(&v).ok_or_else(|| {
                    format!("invalid --ground-solver value '{v}' (expected: rcm|sommerfeld)")
                })?);
            }
            "--exec" => {
                let v = value(&mut i, "--exec", "cpu|hybrid|gpu")?;
                execution_mode = match v.as_str() {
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
            "--vars" => {
                vars_path = Some(PathBuf::from(value(
                    &mut i,
                    "--vars",
                    "path to .toml or .json file",
                )?));
            }
            "--output-format" => {
                let v = value(&mut i, "--output-format", "text|json")?;
                output_format = match v.as_str() {
                    "text" => OutputFormat::Text,
                    "json" => OutputFormat::Json,
                    other => {
                        return Err(format!(
                            "invalid --output-format value '{other}' (expected: text|json)"
                        ))
                    }
                };
            }
            "--experimental-solver" => experimental = true,
            flag if flag.starts_with('-') => {
                return Err(format!("unknown converge option: {flag}"))
            }
            p => {
                if path.is_some() {
                    return Err(format!("unexpected extra argument: {p}"));
                }
                path = Some(PathBuf::from(p));
            }
        }
        i += 1;
    }
    // FND-080: the pulse bases run only on explicit request, as on the main command.
    if matches!(solver_mode, SolverMode::Pulse | SolverMode::Continuity) && !experimental {
        return Err(format!(
            "--solver {} is not a validated solver and runs only with --experimental-solver. \
             {UNVALIDATED_SOLVER_CAVEAT}",
            solver_mode.as_flag()
        ));
    }
    crate::cli_args::hallen_basis_refusal(hallen_basis, solver_mode)?;
    Ok(Args {
        factors,
        ends,
        tol_pct,
        tol_ohm,
        solver_mode,
        hallen_basis,
        ground_solver,
        execution_mode,
        vars_path,
        output_format,
        path: path.ok_or_else(|| "missing deck path".to_string())?,
    })
}

/// One feedpoint of one solved frequency: `(tag, seg, z_re, z_im)`.
type FeedRow = (usize, usize, f64, f64);

/// One solved frequency of a mesh: `(freq_hz, route, gsolver, basis, rows)`,
/// `gsolver` the `diag:` line's value for a requested surface-wave correction,
/// `None` where none was requested; `basis` the Hallén basis the point answered
/// in, confirmed (FND-504), `None` for a solver with none.
type MeshPoint = (
    f64,
    String,
    Option<&'static str>,
    Option<&'static str>,
    Vec<FeedRow>,
);

/// One mesh of the study: its factor, segment count, the refined deck's
/// references, and each frequency's feedpoint rows with the route that solved it.
struct Mesh {
    factor: u32,
    segments: usize,
    refs: Vec<MappedRef>,
    points: Vec<MeshPoint>,
}

/// One feedpoint's series across the meshes, and its verdict.
struct Row {
    freq_mhz: f64,
    tag: usize,
    seg: usize,
    /// `(factor, segments, z_re, z_im, route, gsolver, basis)` per mesh.
    meshes: Vec<MeshCell>,
    steps_r: Vec<f64>,
    steps_x: Vec<f64>,
    /// `None` below three meshes.
    tail: Option<(f64, f64)>,
    /// How each axis's tail was priced; `None` with `tail`.
    tail_kind: Option<(TailKind, TailKind)>,
    /// The refinements by the study's factor the structure still allows after its
    /// finest mesh; `None` with `tail`, or for a structure with no radius.
    meshes_left: Option<u32>,
    trend: Option<Trend>,
    extrapolated: Option<(f64, f64)>,
    /// `Some(true|false)`, or `None` for "undecided" (two meshes).
    settled: Option<bool>,
    /// The meshes did not all price the same model: a surface-wave correction
    /// applied on some and declined on others (FND-481). Such a series is no
    /// convergence evidence, and gets no verdict.
    not_comparable: bool,
}

/// What a tail is the distance to (FND-523).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TailKind {
    /// The limit of a contracting series.
    Limit,
    /// The finest mesh the wire allows: the series does not contract, and is
    /// expected to go on moving by its last step at each refinement left.
    MeshesLeft,
}

impl TailKind {
    fn label(self) -> &'static str {
        match self {
            TailKind::Limit => "limit",
            TailKind::MeshesLeft => "meshes-left",
        }
    }
}

/// One mesh of a row: `(factor, segments, z_re, z_im, route, gsolver, basis)`.
type MeshCell = (
    u32,
    usize,
    f64,
    f64,
    String,
    Option<&'static str>,
    Option<&'static str>,
);

impl Row {
    /// The verdict's word: `true`, `false`, `undecided` or `not-comparable`.
    fn settled_word(&self) -> &'static str {
        if self.not_comparable {
            return "not-comparable";
        }
        match self.settled {
            Some(true) => "true",
            Some(false) => "false",
            None => "undecided",
        }
    }
}

/// The `route=` field of a `diag:` line.
fn route_of(diag_line: &str) -> String {
    diag_line
        .split_whitespace()
        .find_map(|f| f.strip_prefix("route="))
        .unwrap_or("?")
        .to_string()
}

/// The verdict of one series: tail, trend, extrapolation and whether it settled
/// within `tol = max(tol_ohm, tol_pct % × |Z_last|)` on each axis. `thinnest` is the
/// finest mesh's shortest segment in radii, which says how much finer it could be.
fn judge(row: &mut Row, tol_pct: f64, tol_ohm: f64, thinnest: Option<f64>) {
    let r: Vec<f64> = row.meshes.iter().map(|m| m.2).collect();
    let x: Vec<f64> = row.meshes.iter().map(|m| m.3).collect();
    row.steps_r = r.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
    row.steps_x = x.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
    // FND-481: a series that changes model between meshes measures the change,
    // not the mesh — no tail, trend or verdict.
    row.not_comparable = row
        .meshes
        .windows(2)
        .any(|w| !solve_session::SommerfeldOutcome::same_ground_model(w[0].5, w[1].5));
    let n = r.len();
    if row.not_comparable || n < 3 {
        return;
    }
    // The study's factors are geometric (`parse_args`), so any two neighbours give it.
    let factor = f64::from(row.meshes[n - 1].0) / f64::from(row.meshes[n - 2].0);
    row.meshes_left = thinnest.map(|t| meshes_left(t, factor));
    let (z_re, z_im) = (r[n - 1], x[n - 1]);
    let tol = tol_ohm.max(tol_pct / 100.0 * z_re.hypot(z_im));

    let axis = |v: &[f64]| -> (f64, TailKind, Trend) {
        let trend = match classify(v) {
            // FND-523: growing steps that are still inside the tolerance are not a
            // divergence the user should hear of.
            Trend::Diverging if (v[n - 1] - v[n - 2]).abs() <= tol => Trend::NotContracting,
            t => t,
        };
        if trend == Trend::Settling {
            // Full-precision values: no printed-unit widening.
            (remaining_drift(v, factor, 0.0), TailKind::Limit, trend)
        } else {
            let tail = row
                .meshes_left
                .map_or(f64::INFINITY, |k| drift_over_meshes_left(v, k));
            (tail, TailKind::MeshesLeft, trend)
        }
    };
    let ((tail_r, kind_r, trend_r), (tail_x, kind_x, trend_x)) = (axis(&r), axis(&x));
    row.tail = Some((tail_r, tail_x));
    row.tail_kind = Some((kind_r, kind_x));
    // One class for the point: the worse of the two axes' trends.
    let rank = |t: Trend| match t {
        Trend::Settling => 0,
        Trend::NotContracting => 1,
        Trend::LogDrift => 2,
        Trend::Diverging => 3,
    };
    row.trend = Some(if rank(trend_x) > rank(trend_r) {
        trend_x
    } else {
        trend_r
    });
    row.settled = Some(tail_r <= tol && tail_x <= tol);
    // Extrapolated only where a limit is priced, on both axes: a drift has none. Nor
    // from a step that nearly vanished, under 1/factor² of the one before: that is an
    // error changing sign, and the next steps go either way (FND-523).
    let priced = |v: &[f64], kind: TailKind| {
        let q = step_ratio(v);
        kind == TailKind::Limit && (q == 0.0 || q >= 1.0 / (factor * factor))
    };
    if row.settled == Some(true) && priced(&r, kind_r) && priced(&x, kind_x) {
        let sign = |v: &[f64]| (v[n - 1] - v[n - 2]).signum();
        row.extrapolated = Some((z_re + sign(&r) * tail_r, z_im + sign(&x) * tail_x));
    }
}

/// `ALL_SETTLED`: false when any row has not settled or is not comparable across
/// its meshes, else undecided when any row has two meshes, else true — true only
/// when every row is.
fn all_settled_word(rows: &[Row]) -> &'static str {
    if rows
        .iter()
        .any(|r| r.settled == Some(false) || r.not_comparable)
    {
        "false"
    } else if rows.iter().any(|r| r.settled.is_none()) {
        "undecided"
    } else {
        "true"
    }
}

/// The study on stdout. Every row carries the study's references (each with
/// where every mesh put it) and its notes, so a row read alone is complete.
fn print_study(args: &Args, meshes: &[Mesh], rows: &[Row], notes: &[String]) {
    // Every reference, in the first mesh's order, with where each mesh put it.
    let refs: Vec<(MappedRef, Vec<(u32, u32)>)> = meshes
        .first()
        .map(|first| {
            first
                .refs
                .iter()
                .enumerate()
                .map(|(k, r)| {
                    let at: Vec<(u32, u32)> = meshes
                        .iter()
                        .filter_map(|m| m.refs.get(k).map(|mr| (m.factor, mr.mapped)))
                        .collect();
                    (r.clone(), at)
                })
                .collect()
        })
        .unwrap_or_default();
    let factors: Vec<String> = args.factors.iter().map(u32::to_string).collect();
    match args.output_format {
        OutputFormat::Text | OutputFormat::Nec2d => {
            println!("CONVERGENCE_STUDY");
            println!("SOLVER {}", args.solver_mode.as_flag());
            println!("FACTORS {}", factors.join(","));
            println!("ENDS {}", args.ends.label());
            println!("TOL_OHM {:.6} TOL_PCT {:.6}", args.tol_ohm, args.tol_pct);
            for (i, row) in rows.iter().enumerate() {
                println!(
                    "ROW {} FREQ_MHZ {:.6} TAG {} SEG {}",
                    i + 1,
                    row.freq_mhz,
                    row.tag,
                    row.seg
                );
                for (r, at) in &refs {
                    let at: Vec<String> = at.iter().map(|(f, m)| format!("{f}x {m}")).collect();
                    println!(
                        "REF {} {} {} -> {}",
                        r.card,
                        r.tag,
                        r.segment,
                        at.join(", ")
                    );
                }
                for n in notes {
                    println!("NOTE {n}");
                }
                for (factor, segments, z_re, z_im, route, gsolver, basis) in &row.meshes {
                    // The model each mesh priced, where a correction was asked
                    // for: a mix makes the row not comparable (FND-481).
                    let gsolver = gsolver.map(|g| format!(" GSOLVER {g}")).unwrap_or_default();
                    // The Hallén basis the mesh answered in, last (FND-504).
                    let basis = basis.map(|b| format!(" BASIS {b}")).unwrap_or_default();
                    println!(
                        "MESH {factor} SEGMENTS {segments} Z_RE {z_re:.6} Z_IM {z_im:.6} ROUTE {route}{gsolver}{basis}"
                    );
                }
                let list = |v: &[f64]| {
                    v.iter()
                        .map(|s| format!("{s:.6}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                println!("STEPS_R {}", list(&row.steps_r));
                println!("STEPS_X {}", list(&row.steps_x));
                if let Some((tr, tx)) = row.tail {
                    println!("TAIL_R {tr:.6} TAIL_X {tx:.6}");
                }
                if let Some((kr, kx)) = row.tail_kind {
                    let left = row
                        .meshes_left
                        .map_or_else(|| "n/a".to_string(), |k| k.to_string());
                    println!(
                        "TAIL_KIND_R {} TAIL_KIND_X {} MESHES_LEFT {left}",
                        kr.label(),
                        kx.label()
                    );
                }
                if let Some(t) = row.trend {
                    println!("CLASS {}", t.label());
                }
                if let Some((re, im)) = row.extrapolated {
                    println!("Z_EXTRAPOLATED {re:.6} {im:.6}");
                }
                println!("SETTLED {}", row.settled_word());
            }
            println!("ALL_SETTLED {}", all_settled_word(rows));
        }
        OutputFormat::Json => {
            // The CLI's one JSON float writer (FND-429): `Debug` when finite,
            // `null` when not — the convention this command already had.
            let num = super::json_write::json_f64;
            let json_str = super::json_write::json_str;
            let refs_json: Vec<String> = refs
                .iter()
                .map(|(r, at)| {
                    let mapped: Vec<String> = at.iter().map(|(_, m)| m.to_string()).collect();
                    format!(
                        "{{\"card\":{},\"tag\":{},\"seg\":{},\"touches_end\":{},\"mapped\":[{}]}}",
                        json_str(r.card),
                        r.tag,
                        r.segment,
                        r.touches_end,
                        mapped.join(",")
                    )
                })
                .collect();
            let notes_json: Vec<String> = notes.iter().map(|n| json_str(n)).collect();
            let rows_json: Vec<String> = rows
                .iter()
                .map(|row| {
                    let meshes: Vec<String> = row
                        .meshes
                        .iter()
                        .map(|(factor, segments, z_re, z_im, route, gsolver, basis)| {
                            format!(
                                "{{\"factor\":{factor},\"segments\":{segments},\"z_re\":{},\"z_im\":{},\"route\":{},\"gsolver\":{},\"hallen_basis\":{}}}",
                                num(*z_re),
                                num(*z_im),
                                json_str(route),
                                gsolver.map(json_str).unwrap_or_else(|| "null".to_string()),
                                basis.map(json_str).unwrap_or_else(|| "null".to_string())
                            )
                        })
                        .collect();
                    let list = |v: &[f64]| v.iter().map(|s| num(*s)).collect::<Vec<_>>().join(",");
                    let tail = row
                        .tail
                        .map(|(r, x)| format!("{{\"r\":{},\"x\":{}}}", num(r), num(x)))
                        .unwrap_or_else(|| "null".to_string());
                    let tail_kind = row
                        .tail_kind
                        .map(|(r, x)| {
                            format!(
                                "{{\"r\":{},\"x\":{}}}",
                                json_str(r.label()),
                                json_str(x.label())
                            )
                        })
                        .unwrap_or_else(|| "null".to_string());
                    let left = row
                        .meshes_left
                        .map(|k| k.to_string())
                        .unwrap_or_else(|| "null".to_string());
                    let class = row
                        .trend
                        .map(|t| json_str(t.label()))
                        .unwrap_or_else(|| "null".to_string());
                    let extrapolated = row
                        .extrapolated
                        .map(|(re, im)| format!("{{\"z_re\":{},\"z_im\":{}}}", num(re), num(im)))
                        .unwrap_or_else(|| "null".to_string());
                    let settled = match row.settled_word() {
                        word @ ("true" | "false") => word.to_string(),
                        word => json_str(word),
                    };
                    format!(
                        "{{\"freq_mhz\":{},\"tag\":{},\"seg\":{},\"refs\":[{}],\"meshes\":[{}],\"steps\":{{\"r\":[{}],\"x\":[{}]}},\"tail\":{tail},\"tail_kind\":{tail_kind},\"meshes_left\":{left},\"class\":{class},\"extrapolated\":{extrapolated},\"settled\":{settled},\"notes\":[{}]}}",
                        num(row.freq_mhz),
                        row.tag,
                        row.seg,
                        refs_json.join(","),
                        meshes.join(","),
                        list(&row.steps_r),
                        list(&row.steps_x),
                        notes_json.join(","),
                    )
                })
                .collect();
            let all = match all_settled_word(rows) {
                "undecided" => "\"undecided\"",
                word => word,
            };
            println!(
                "{{\"schema\":\"fnec-converge/1\",\"solver\":{},\"factors\":[{}],\"ends\":{},\"tol\":{{\"ohm\":{},\"pct\":{}}},\"rows\":[{}],\"all_settled\":{all}}}",
                json_str(args.solver_mode.as_flag()),
                factors.join(","),
                json_str(args.ends.label()),
                num(args.tol_ohm),
                num(args.tol_pct),
                rows_json.join(","),
            );
        }
    }
}

/// Entry point for `fnec converge`.
pub(crate) fn run(args: &[String]) -> ExitCode {
    let args = match parse_args(args) {
        Ok(a) => a,
        Err(e) => return usage_error(&e),
    };
    if args.execution_mode == ExecutionMode::Gpu {
        let basis = solve_session::mode_basis(args.solver_mode, args.hallen_basis);
        if let Some(why) = basis_off_the_device(basis, args.hallen_basis.is_some()) {
            eprintln!("info: --exec gpu: {why}; {DEVICE_BASIS_REMEDY}");
        }
    }

    // FND-498: the main command's read, so a deck that is not UTF-8 is refused
    // with the same words.
    let input = match nec_parser::read_deck(&args.path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read '{}': {e}", args.path.display());
            return ExitCode::FAILURE;
        }
    };
    let input = match &args.vars_path {
        Some(vp) => {
            let vars = match crate::vars_config::load_vars(vp) {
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
        }
        None => input,
    };
    let parsed = match nec_parser::parse(&input) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    for w in &parsed.warnings {
        eprintln!("warning: {w}");
    }
    let deck = &parsed.deck;

    // Every mesh is refined and checked before any is solved: a factor that takes
    // a wire under the thin-wire kernel's validity, or the structure over the
    // segment budget, is refused up front naming the largest usable factor; a
    // refined deck the main command would refuse is refused with its sentence and
    // the factor. No half-finished study is printed for either.
    let mut refined = Vec::with_capacity(args.factors.len());
    let mut notes: Vec<String> = Vec::new();
    let mut size_refusal: Option<String> = None;
    // The shortest segment in radii at each factor kept, for the refinements left.
    let mut thinnest_at: Vec<(u32, f64)> = Vec::new();
    let mesh_basis = solve_session::mode_basis(args.solver_mode, args.hallen_basis);
    for &factor in &args.factors {
        let r = match refine_deck(deck, factor, args.ends) {
            Ok(r) => r,
            Err(e) => return refuse(&in_converge_words(&e)),
        };
        // Before the mesh's own refusals, which would name a consequence (FND-545).
        if let Some(change) = nec_solver::joint_change(deck, &r.deck, factor) {
            let why = format!("converge: at {factor}x {}", change.what);
            if change.lets_go && !refined.is_empty() {
                size_refusal = Some(why);
                break;
            }
            return refuse(&why);
        }
        // The segment budget (MAX_SEGMENTS) is the geometry builder's refusal.
        let segs = match args.solver_mode.geometry(&r.deck, mesh_basis, &[]) {
            Ok(s) => s,
            Err(e) => {
                let e = e.with_mpie_remedy(CLI_MPIE_REMEDY);
                size_refusal = Some(format!("converge: at {factor}x: {e}"));
                break;
            }
        };
        // The deck's own segments, not the solver's (Hallén splits a free end's
        // segment in thirds, FND-227): their count and their length in radii.
        let deck_segs = match nec_solver::build_deck_geometry(&r.deck) {
            Ok(s) => s,
            Err(e) => {
                size_refusal = Some(format!("converge: at {factor}x: {e}"));
                break;
            }
        };
        let deck_segments = deck_segs.len();
        // The shortest segment in radii, over every segment of the structure.
        let thinnest = deck_segs
            .iter()
            .filter(|s| s.radius > 0.0)
            .map(|s| (s.length / s.radius, s.tag))
            .fold(None, |acc: Option<(f64, u32)>, v| match acc {
                Some(a) if a.0 <= v.0 => Some(a),
                _ => Some(v),
            });
        if let Some((ratio, tag)) = thinnest {
            let limit = nec_solver::validate::MIN_LENGTH_TO_RADIUS_RATIO;
            if ratio < limit {
                size_refusal = Some(format!(
                    "converge: at {factor}x tag {tag}'s segments are {ratio:.2} radii long, \
                     under the thin-wire kernel's {limit}"
                ));
                break;
            }
            if ratio < NEC2C_THIN_KERNEL_RATIO {
                let n = format!(
                    "at {factor}x the shortest segment is {ratio:.1} radii (tag {tag}), below \
                     nec2c's thin-kernel limit of {NEC2C_THIN_KERNEL_RATIO:.0} (its `EK` extended \
                     kernel takes {limit:.0}); fnec's kernel is valid to {limit:.0}"
                );
                if !notes.contains(&n) {
                    notes.push(n);
                }
            }
        }
        // FND-173: every refusal the main command makes, on every mesh.
        let ground = nec_solver::ground_model_from_deck(&r.deck);
        if let Some(e) = nec_solver::validate::pre_solve_error(&r.deck, &segs, &ground) {
            return refuse(&format!("converge: at {factor}x: {e}"));
        }
        for n in &r.notes {
            if !notes.contains(n) {
                notes.push(n.clone());
            }
        }
        if let Some((ratio, _)) = thinnest {
            thinnest_at.push((factor, ratio));
        }
        refined.push((factor, deck_segments, r));
    }
    if let Some(why) = size_refusal {
        let usable: Vec<u32> = refined.iter().map(|(f, _, _)| *f).collect();
        let remedy = match usable.as_slice() {
            [] => {
                "no factor in the list is usable — use a thinner wire or fewer segments".to_string()
            }
            [one] => format!("only {one}x is usable, and a study needs two meshes or more"),
            list => format!(
                "the largest usable factor is {} (`--factors {}`)",
                list.last().unwrap(),
                list.iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        };
        return refuse(&format!("{why}; {remedy}"));
    }

    let mut meshes: Vec<Mesh> = Vec::with_capacity(refined.len());
    let mut failed = false;
    // Every point's `--ground-solver sommerfeld` outcome with its mesh: a decline
    // is said once per run, naming the meshes it hit, not once per mesh and
    // frequency (FND-325) — the rows of a declined mesh are the rcm result.
    let mut outcomes: Vec<(u32, f64, solve_session::SommerfeldOutcome)> = Vec::new();
    // Said once for the run, unprefixed, as the main command says it when its
    // lane cannot open (FND-475).
    if args.execution_mode == ExecutionMode::Hybrid {
        eprintln!(
            "info: --exec hybrid runs on the CPU only: fnec converge solves one frequency \
             at a time and has no GPU lane (--exec gpu asks for the device)"
        );
    }
    for (factor, segments, r) in refined {
        // Each mesh's stderr carries its own prefix: the caveats are the mesh's
        // own (a one-segment run at 1x is three at 3x), printed for every mesh.
        let prefix = format!("mesh {factor}x: ");
        eprintln!("{prefix}info: {segments} segments");
        let cfg = probe_config(&args, &prefix);
        match solve_session::probe_feedpoints(&r.deck, &cfg, ProbeFrequencies::All, true) {
            Ok(points) => meshes.push(Mesh {
                factor,
                segments,
                refs: r.refs,
                points: points
                    .into_iter()
                    .map(|p| {
                        let rows = p
                            .feedpoints
                            .iter()
                            .map(|f| (f.tag, f.seg, f.z_in.re, f.z_in.im))
                            .collect();
                        eprintln!("{prefix}{}", p.diag_line);
                        outcomes.push((factor, p.freq_hz, p.sommerfeld_outcome));
                        (
                            p.freq_hz,
                            route_of(&p.diag_line),
                            p.ground,
                            // The basis the probe confirmed, never the flag (FND-504).
                            p.hallen_basis.map(nec_solver::ConfirmedBasis::label),
                            rows,
                        )
                    })
                    .collect(),
            }),
            Err(e) => {
                // What solved is still printed; the exit says the study is not
                // the one asked for.
                eprintln!("error: converge: at {factor}x: {e}");
                failed = true;
                break;
            }
        }
    }

    warn_sommerfeld_once(&outcomes);

    // One row per (frequency, source) of the first mesh, its series across the
    // meshes; the row's tag and segment are the deck's own.
    let mut rows: Vec<Row> = Vec::new();
    if let Some(first) = meshes.first() {
        for (fi, (freq_hz, _, _, _, feeds)) in first.points.iter().enumerate() {
            for (ri, (tag, seg, _, _)) in feeds.iter().enumerate() {
                let mut per_mesh = Vec::with_capacity(meshes.len());
                for m in &meshes {
                    let Some((_, route, gsolver, basis, rows_m)) = m.points.get(fi) else {
                        break;
                    };
                    let Some((_, _, z_re, z_im)) = rows_m.get(ri) else {
                        break;
                    };
                    per_mesh.push((
                        m.factor,
                        m.segments,
                        *z_re,
                        *z_im,
                        route.clone(),
                        *gsolver,
                        *basis,
                    ));
                }
                let mut row = Row {
                    freq_mhz: freq_hz / 1e6,
                    tag: *tag,
                    seg: *seg,
                    meshes: per_mesh,
                    steps_r: Vec::new(),
                    steps_x: Vec::new(),
                    tail: None,
                    tail_kind: None,
                    meshes_left: None,
                    trend: None,
                    extrapolated: None,
                    settled: None,
                    not_comparable: false,
                };
                // Of the finest mesh this row has: a mesh that failed ends the study.
                let finest = row.meshes.last().map(|m| m.0);
                let thinnest = thinnest_at
                    .iter()
                    .find(|(f, _)| Some(*f) == finest)
                    .map(|(_, ratio)| *ratio);
                judge(&mut row, args.tol_pct, args.tol_ohm, thinnest);
                rows.push(row);
            }
        }
    }
    if !meshes.is_empty() {
        print_study(&args, &meshes, &rows, &notes);
    }
    if failed {
        return ExitCode::FAILURE;
    }
    if rows.is_empty() {
        return refuse("converge: the solve priced no feedpoint");
    }
    for (i, row) in rows.iter().enumerate() {
        if row.not_comparable {
            let cells: Vec<String> = row
                .meshes
                .iter()
                .map(|m| format!("{}x {}", m.0, m.5.unwrap_or("n/a")))
                .collect();
            eprintln!(
                "warning: converge: row {} ({:.6} MHz, tag {} seg {}) is not comparable across \
                 the meshes: they priced different ground models ({}), so its steps measure \
                 the change of model, not of mesh, and it has no verdict (FND-481)",
                i + 1,
                row.freq_mhz,
                row.tag,
                row.seg,
                cells.join(", ")
            );
            continue;
        }
        match row.settled {
            Some(false) => eprintln!(
                "warning: converge: row {} ({:.6} MHz, tag {} seg {}) has not settled within \
                 the tolerance{}",
                i + 1,
                row.freq_mhz,
                row.tag,
                row.seg,
                row.trend
                    .map(|t| format!(" ({})", t.label()))
                    .unwrap_or_default()
            ),
            None => eprintln!(
                "warning: converge: row {} has two meshes, a step and no verdict — three meshes \
                 or more decide",
                i + 1
            ),
            Some(true) => {}
        }
    }
    ExitCode::SUCCESS
}

/// A study's `--ground-solver sommerfeld` outcomes: each KIND of decline (its
/// `gsolver` value) said once, with the first such point's sentence and every
/// (frequency, mesh) it hit — a study can decline one way at one frequency and
/// another way at the next (FND-481) — and the surface-wave info line (with its
/// FND-325 caveat) when any mesh applied the correction.
fn warn_sommerfeld_once(outcomes: &[(u32, f64, solve_session::SommerfeldOutcome)]) {
    // (kind, first sentence, [(freq_hz, [factor])]) in first-seen order.
    type Hits = Vec<(f64, Vec<u32>)>;
    let mut kinds: Vec<(&'static str, String, Hits)> = Vec::new();
    for (factor, freq_hz, o) in outcomes {
        let Some(w) = solve_session::sommerfeld_decline_warning_in(
            *o,
            solve_session::DeclineSaidBy::Converge,
            // One sentence for all its meshes, so no mesh's own counts.
            None,
        ) else {
            continue;
        };
        let kind = o.gsolver_label().unwrap_or("?");
        let at = match kinds.iter().position(|k| k.0 == kind) {
            Some(i) => i,
            None => {
                kinds.push((kind, w, Vec::new()));
                kinds.len() - 1
            }
        };
        let hits = &mut kinds[at].2;
        match hits.iter_mut().find(|(f, _)| f == freq_hz) {
            Some((_, factors)) => {
                if !factors.contains(factor) {
                    factors.push(*factor);
                }
            }
            None => hits.push((*freq_hz, vec![*factor])),
        }
    }
    let one_frequency = {
        let first = outcomes.first().map(|o| o.1);
        outcomes.iter().all(|o| Some(o.1) == first)
    };
    for (_, w, hits) in kinds {
        let meshes = |factors: &[u32]| {
            factors
                .iter()
                .map(|f| format!("{f}x"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let at = if one_frequency {
            format!("mesh {}", meshes(&hits[0].1))
        } else {
            hits.iter()
                .map(|(f, factors)| format!("{:.6} MHz mesh {}", f / 1e6, meshes(factors)))
                .collect::<Vec<_>>()
                .join("; ")
        };
        eprintln!("warning: converge: {w} (declined at {at}; those rows are the rcm result)");
    }
    if let Some(info) =
        solve_session::surface_wave_info_for_run(outcomes.iter().map(|(_, _, o)| *o))
    {
        eprintln!("{info}");
    }
    for w in solve_session::surface_wave_limits_for_run(outcomes.iter().map(|(_, _, o)| *o)) {
        eprintln!("warning: converge: {w}");
    }
    if let Some(w) = solve_session::uncertain_corrections_for_run(
        outcomes.iter().map(|(_, _, o)| *o),
        solve_session::DeclineSaidBy::Converge,
    ) {
        eprintln!("warning: converge: {w}");
    }
}

/// The main command's solve, its remedies, and this mesh's stderr prefix.
fn probe_config<'a>(args: &Args, prefix: &'a str) -> ProbeConfig<'a> {
    let hallen_basis = solve_session::mode_basis(args.solver_mode, args.hallen_basis);
    let ground_solver = GroundSolver::or_default(args.ground_solver, hallen_basis);
    ProbeConfig {
        solver_mode: args.solver_mode,
        hallen_basis,
        ground_solver,
        execution_mode: args.execution_mode,
        refusal_mpie_remedy: CLI_MPIE_REMEDY,
        remedies: nec_solver::validate::Remedies {
            mpie: Some(CLI_MPIE_REMEDY),
            mpie_low_ground: Some(CLI_MPIE_REMEDY),
            sommerfeld: (ground_solver == GroundSolver::Rcm).then_some(CLI_SOMMERFELD_REMEDY),
            linear: Some(solve_session::cli_linear_remedy(args.solver_mode)),
        },
        no_frequency_remedy: "Add an `FR` card to the deck.",
        stderr_prefix: prefix,
    }
}

/// A refusal: on stderr, exit 1.
fn refuse(msg: &str) -> ExitCode {
    eprintln!("error: {msg}");
    ExitCode::FAILURE
}

/// A refinement refusal in this command's words: `refine: …` → `converge: …`.
fn in_converge_words(e: &str) -> String {
    match e.strip_prefix("refine: ") {
        Some(rest) => format!("converge: {rest}"),
        None => format!("converge: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row judged at the default tolerance (0.5 Ω, 1 %), its finest mesh's shortest
    /// segment `radii` long.
    fn judged(factors: &[u32], r: &[f64], x: &[f64], radii: Option<f64>) -> Row {
        let mut row = Row {
            freq_mhz: 14.2,
            tag: 1,
            seg: 1,
            meshes: factors
                .iter()
                .zip(r.iter().zip(x))
                .map(|(&f, (&r, &x))| (f, 11, r, x, "plain".to_string(), None, None))
                .collect(),
            steps_r: Vec::new(),
            steps_x: Vec::new(),
            tail: None,
            tail_kind: None,
            meshes_left: None,
            trend: None,
            extrapolated: None,
            settled: None,
            not_comparable: false,
        };
        judge(&mut row, 1.0, 0.5, radii);
        row
    }

    const SETTLING: [f64; 3] = [0.0, 0.1, 0.15];

    /// FND-523: one drift, two verdicts: a thin wire can be refined further than a
    /// thick one, so the same steps leave more to move.
    #[test]
    fn a_drift_is_priced_by_the_meshes_the_wire_still_allows() {
        let r = [40.0, 40.18, 40.38];
        let thick = judged(&[1, 3, 9], &r, &SETTLING, Some(10.0));
        assert_eq!(thick.meshes_left, Some(2));
        assert!(
            (thick.tail.unwrap().0 - 0.4).abs() < 1e-9,
            "{:?}",
            thick.tail
        );
        assert_eq!(thick.settled, Some(true));
        let thin = judged(&[1, 3, 9], &r, &SETTLING, Some(100.0));
        assert_eq!(thin.meshes_left, Some(4));
        assert!((thin.tail.unwrap().0 - 0.8).abs() < 1e-9, "{:?}", thin.tail);
        assert_eq!(thin.settled, Some(false));
        // With no radius nothing says where refinement ends.
        let none = judged(&[1, 3, 9], &r, &SETTLING, None);
        assert_eq!((none.meshes_left, none.settled), (None, Some(false)));
        assert!(none.tail.unwrap().0.is_infinite());
        // One drifting axis: the row says so, and no limit is extrapolated.
        assert_eq!(thick.trend, Some(Trend::NotContracting));
        assert_eq!(
            thick.tail_kind,
            Some((TailKind::MeshesLeft, TailKind::Limit))
        );
        assert_eq!(thick.extrapolated, None);
    }

    /// Steps that grow are called diverging only once they are over the tolerance.
    #[test]
    fn growing_steps_are_diverging_only_past_the_tolerance() {
        let small = judged(&[1, 3, 9], &[40.0, 40.02, 40.09], &SETTLING, Some(50.0));
        assert_eq!(small.trend, Some(Trend::NotContracting));
        assert_eq!(small.settled, Some(true));
        let large = judged(&[1, 3, 9], &[40.0, 40.2, 40.8], &SETTLING, Some(50.0));
        assert_eq!(large.trend, Some(Trend::Diverging));
        assert_eq!(large.settled, Some(false));
    }

    /// The refinement factor is the study's own, and four meshes tell a steady drift.
    #[test]
    fn the_factor_and_the_mesh_count_are_read_from_the_study() {
        let r = [40.0, 40.1, 40.2];
        let by_five = judged(&[1, 5, 25], &r, &SETTLING, Some(40.0));
        assert_eq!(by_five.meshes_left, Some(2));
        let by_three = judged(&[1, 3, 9], &r, &SETTLING, Some(40.0));
        assert_eq!(by_three.meshes_left, Some(3));
        let four = judged(
            &[1, 3, 9, 27],
            &[40.0, 40.1, 40.2, 40.3],
            &[0.0, 0.1, 0.15, 0.175],
            Some(13.0),
        );
        assert_eq!(four.trend, Some(Trend::LogDrift));
        assert_eq!((four.settled, four.extrapolated), (Some(true), None));
    }

    /// The extrapolation is the finest mesh plus the tail printed beside it, and is
    /// left out where the last step nearly vanished.
    #[test]
    fn a_limit_is_extrapolated_only_from_a_contraction() {
        let fast = judged(&[1, 3, 9], &[40.0, 41.0, 41.2], &SETTLING, Some(50.0));
        let (tail, _) = fast.tail.unwrap();
        assert!((tail - 0.1).abs() < 1e-9, "floored at a third: {tail}");
        assert!((fast.extrapolated.unwrap().0 - 41.3).abs() < 1e-9);
        let turned = judged(&[1, 3, 9], &[40.0, 41.0, 41.05], &SETTLING, Some(50.0));
        assert_eq!((turned.settled, turned.extrapolated), (Some(true), None));
        let still = judged(&[1, 3, 9], &[40.0, 41.0, 41.0], &SETTLING, Some(50.0));
        assert!((still.extrapolated.unwrap().0 - 41.0).abs() < 1e-12);
    }
}
