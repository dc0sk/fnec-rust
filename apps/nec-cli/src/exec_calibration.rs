// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! This host's CPU/GPU crossover, measured by `fnec calibrate`.
//!
//! The automatic execution pick used to ship two constants measured on one
//! machine (an RTX 2080 Ti beside a 24-thread CPU) to every user. The crossover is
//! the device's start-up and per-point cost against the CPU's N³ solve, so it
//! belongs to the card, its driver and the CPU beside it — it moved 500 → 600 →
//! 550 in one week on two cards (FND-219). A single host's number is not a
//! property of fnec. So each host measures its own, and a host that has not
//! stays on the CPU: a wrong threshold costs time, never correctness, but an
//! unmeasured one is a guess presented as a measurement.
//!
//! The measurement is of what the decision predicts: whole runs of this binary,
//! `--exec cpu` against `--exec gpu`, on generated λ/2 dipoles — device start-up,
//! adapter enumeration, pipeline compiles and readback included.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;

use serde::{Deserialize, Serialize};

/// The file's own format.
pub(crate) const SCHEMA: u32 = 1;

/// Bumped by hand when a solver change moves the crossover, so stale calibrations
/// stop applying. Not the fnec version: that would drop every user back to the CPU
/// at each release until they re-ran `fnec calibrate`.
///
/// 2: the dense CPU route runs on every thread and forms its normal matrix about
/// 6x faster (FND-404): 2.86 s → 0.235 s for a 1201-segment point on a 32-thread
/// host, where the device takes 0.41 to 0.51 s. A crossover measured against the
/// old CPU route (500 segments on that host) would send such a deck to the slower
/// backend.
///
/// 3: a square Hallén system is factored directly, its normal matrix no longer formed
/// (FND-518). A dipole on the CPU route, one run each on 32 threads: 0.169 s → 0.098 s at
/// 1001 segments, 0.848 s → 0.393 s at 2001.
pub(crate) const CALIBRATION_EPOCH: u32 = 3;

/// What a calibration was measured on. A different adapter, driver or CPU moves
/// the crossover, so a calibration applies only where all of these match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HostKey {
    /// The adapter the shared device solves on (not merely the first listed).
    pub(crate) adapter: String,
    pub(crate) backend: String,
    pub(crate) device_type: String,
    pub(crate) driver: String,
    /// The CPU model: the CPU solve's speed is the CPU's, so the same card beside
    /// a different CPU has a different crossover.
    pub(crate) cpu: String,
}

/// [`Sample::kind`] of a single-frequency run.
pub(crate) const ONE_POINT: &str = "one point";

/// [`Sample::kind`] of a sweep of one full wave of CPU points.
pub(crate) const SWEEP: &str = "sweep";

/// One measured size: medians and quartiles of alternating whole-process runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Sample {
    /// [`ONE_POINT`] or [`SWEEP`].
    pub(crate) kind: String,
    /// The segments the dipole solves ([`solved_segments`]), the unit the pick
    /// compares a deck by (FND-401). A file written before then holds the `GW`
    /// count, 4 fewer; the grid's step is 100, so both stay usable.
    pub(crate) segments: usize,
    pub(crate) cpu_ms: [f64; 3],
    pub(crate) gpu_ms: [f64; 3],
}

/// A host's calibration, as `fnec calibrate` writes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Calibration {
    pub(crate) schema: u32,
    pub(crate) epoch: u32,
    pub(crate) key: HostKey,
    /// The smallest deck the GPU wins on for one frequency point; absent if it won
    /// nowhere up to `measured_up_to`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) one_point_min_segs: Option<usize>,
    /// The same for a sweep of one full wave of CPU points (`sweep_threads`) — the
    /// GPU's worst case: more points than threads only adds CPU waves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sweep_min_segs: Option<usize>,
    /// The CPU threads the sweep was measured with; a run with another count is
    /// uncalibrated for sweeps.
    pub(crate) sweep_threads: usize,
    /// The smaller of the two kinds' largest sizes measured. Where the GPU never
    /// won, nothing is known beyond a kind's own largest size, which its samples
    /// hold: `exec_profile::crossover` reads that, and this only for a file with no
    /// samples of the kind (FND-411). Still written, because a `schema = 1` reader
    /// older than that requires it.
    pub(crate) measured_up_to: usize,
    #[serde(default)]
    pub(crate) samples: Vec<Sample>,
}

/// Where the calibration lives: `FNEC_EXEC_CALIBRATION`, else
/// `$XDG_CACHE_HOME/fnec/exec-calibration.toml`, else `~/.cache/fnec/…`. A cache:
/// it is derived, and deleting it only means measuring again.
pub(crate) fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("FNEC_EXEC_CALIBRATION") {
        return Some(PathBuf::from(p));
    }
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join("fnec").join("exec-calibration.toml"))
}

/// The calibration on disk: `Ok(None)` when there is none, `Err` when there is one
/// that cannot be read — said, never silently treated as absent.
pub(crate) fn load() -> Result<Option<Calibration>, String> {
    let Some(p) = path() else {
        return Ok(None);
    };
    let text = match std::fs::read_to_string(&p) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", p.display())),
    };
    parse(&text, &p).map(Some)
}

/// A calibration file's text, refused when another schema or epoch wrote it.
fn parse(text: &str, p: &Path) -> Result<Calibration, String> {
    let cal: Calibration = toml::from_str(text).map_err(|e| format!("{}: {e}", p.display()))?;
    if cal.schema != SCHEMA || cal.epoch != CALIBRATION_EPOCH {
        return Err(format!(
            "{} was written by another fnec (schema {} epoch {}, this one {SCHEMA} / \
             {CALIBRATION_EPOCH}) — run `fnec calibrate` again",
            p.display(),
            cal.schema,
            cal.epoch
        ));
    }
    Ok(cal)
}

/// [`load`], once per process.
pub(crate) fn loaded() -> &'static Result<Option<Calibration>, String> {
    static CAL: std::sync::OnceLock<Result<Option<Calibration>, String>> =
        std::sync::OnceLock::new();
    CAL.get_or_init(load)
}

/// The CPU's model name (`/proc/cpuinfo` on Linux), else the architecture and
/// thread count.
fn cpu_model() -> String {
    if let Ok(info) = std::fs::read_to_string("/proc/cpuinfo") {
        if let Some(name) = info.lines().find_map(|l| {
            l.strip_prefix("model name")
                .map(|r| r.trim_start_matches([' ', '\t', ':']))
        }) {
            return name.trim().to_string();
        }
    }
    let threads = std::thread::available_parallelism().map_or(0, std::num::NonZeroUsize::get);
    format!("{} ({threads} threads)", std::env::consts::ARCH)
}

/// This host's key: the adapter the shared device is built on, and the CPU.
/// `None` without a device. Builds the shared device.
pub(crate) fn current_key() -> Option<HostKey> {
    let a = nec_accel::shared_adapter_info()?;
    Some(HostKey {
        adapter: a.name,
        backend: a.backend,
        device_type: a.device_type,
        driver: a.driver,
        cpu: cpu_model(),
    })
}

// ---------------------------------------------------------------------------------
// fnec calibrate
// ---------------------------------------------------------------------------------

pub(crate) const CALIBRATE_USAGE: &str = "Usage: fnec calibrate [--print-key]\n\
    Measures this host's CPU/GPU crossover (whole runs of fnec, --exec cpu against\n\
    --exec gpu, on generated dipoles) and writes it where the automatic --exec pick\n\
    reads it. Takes a minute or two, longer on a slow GPU.";

/// Sizes measured, smallest first. The step is the threshold's error bar; at 100
/// segments near the crossovers measured so far it costs at most ~0.1 s a run.
const GRID: [usize; 12] = [
    100, 200, 300, 400, 500, 600, 700, 800, 1000, 1200, 1500, 2000,
];

/// Alternating runs per size.
const RUNS: usize = 5;

/// Stop once the GPU has won this many sizes in a row.
pub(crate) const WINS_TO_STOP: usize = 3;

/// Stop once a CPU run's median exceeds this.
const CPU_BUDGET_MS: f64 = 4000.0;

pub(crate) fn run(args: &[String]) -> ExitCode {
    let rest: Vec<&str> = args.iter().skip(2).map(String::as_str).collect();
    let print_key = match rest.as_slice() {
        [] => false,
        ["--print-key"] => true,
        _ => {
            eprintln!("{CALIBRATE_USAGE}");
            return ExitCode::from(2);
        }
    };
    let Some(key) = current_key() else {
        eprintln!("fnec calibrate: no GPU device on this host — nothing to calibrate; runs stay on the CPU");
        return if print_key {
            ExitCode::from(3)
        } else {
            ExitCode::SUCCESS
        };
    };
    if print_key {
        match toml::to_string(&key) {
            Ok(t) => {
                print!("{t}");
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("fnec calibrate: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    let Some(target) = path() else {
        eprintln!("fnec calibrate: no cache directory (set XDG_CACHE_HOME or HOME, or FNEC_EXEC_CALIBRATION)");
        return ExitCode::FAILURE;
    };
    let cal = match measure_and_write(key, &target) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("fnec calibrate: {e}");
            return ExitCode::FAILURE;
        }
    };
    for line in summary(&cal) {
        println!("{line}");
    }
    println!("written to {}", target.display());
    ExitCode::SUCCESS
}

/// What a calibration found, one line each: [`crate::exec_profile::crossover`]'s
/// answer for each kind, the rule the pick applies, not a copy of it (FND-411).
fn summary(cal: &Calibration) -> [String; 2] {
    use crate::exec_profile::{crossover, thin_evidence, Crossover};
    let say = |sweep: bool| match crossover(cal, sweep, cal.sweep_threads) {
        Crossover::At { from, closing_wins } => match thin_evidence(closing_wins) {
            Some(thin) => format!("from {from} solved segments ({thin})"),
            None => format!("from {from} solved segments"),
        },
        Crossover::Never { up_to } => format!("never, up to {up_to} solved segments"),
        // Not reached: asked with the calibration's own thread count.
        Crossover::Stale(why) => why,
    };
    [
        format!("one frequency point: the GPU {}", say(false)),
        format!(
            "a sweep ({} points): the GPU {}",
            cal.sweep_threads,
            say(true)
        ),
    ]
}

/// Measure this host and write the calibration to `target`, reporting progress on
/// stderr only — the offer runs inside a solve whose stdout may be a deck's output
/// file. Holds `<target>.lock`: two calibrations at once would time each other's
/// CPU load. A successful one removes any decline marker, which could otherwise
/// outlive a calibration deleted later.
pub(crate) fn measure_and_write(key: HostKey, target: &Path) -> Result<Calibration, String> {
    let _lock = CalibrationLock::take(target)?;
    let exe = std::env::current_exe().map_err(|e| format!("cannot find this binary: {e}"))?;
    let scratch = std::env::temp_dir().join(format!("fnec-calibrate-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).map_err(|e| format!("{}: {e}", scratch.display()))?;
    let threads = rayon::current_num_threads();
    eprintln!(
        "fnec calibrate: {} ({}, driver {}) beside {} — {threads} threads",
        key.adapter, key.backend, key.driver, key.cpu
    );
    let result = (|| -> Result<Calibration, String> {
        let one = measure(&exe, &scratch, ONE_POINT, 1)?;
        let sweep = measure(&exe, &scratch, SWEEP, threads)?;
        Ok(from_samples(key, threads, one, sweep))
    })();
    let _ = std::fs::remove_dir_all(&scratch);
    let cal = result?;
    write_atomically(target, &cal).map_err(|e| format!("{}: {e}", target.display()))?;
    let _ = std::fs::remove_file(declined_path(target));
    Ok(cal)
}

/// The calibration two kinds' samples make: each kind's threshold
/// ([`threshold`]) and the smaller of their largest sizes. Every stored summary is
/// derived here from the samples stored beside it, so the two cannot drift apart.
fn from_samples(
    key: HostKey,
    threads: usize,
    one_point: Vec<Sample>,
    sweep: Vec<Sample>,
) -> Calibration {
    let up_to = |v: &[Sample]| v.last().map_or(0, |s| s.segments);
    let (one_point_min_segs, one_up_to) = (threshold(&one_point), up_to(&one_point));
    let (sweep_min_segs, sweep_up_to) = (threshold(&sweep), up_to(&sweep));
    let mut samples = one_point;
    samples.extend(sweep);
    Calibration {
        schema: SCHEMA,
        epoch: CALIBRATION_EPOCH,
        key,
        one_point_min_segs,
        sweep_min_segs,
        sweep_threads: threads,
        measured_up_to: one_up_to.min(sweep_up_to),
        samples,
    }
}

/// `<target>.lock`, created exclusively; removed on drop. A lock older than
/// [`STALE_LOCK`] is a crashed run's and is taken over. (`File::try_lock` would do
/// this, but is newer than the crate's minimum Rust.)
struct CalibrationLock(PathBuf);

const STALE_LOCK: std::time::Duration = std::time::Duration::from_secs(15 * 60);

impl CalibrationLock {
    fn take(target: &Path) -> Result<Self, String> {
        let p = target.with_extension("lock");
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        for _ in 0..2 {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&p)
            {
                Ok(_) => return Ok(Self(p)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let stale = std::fs::metadata(&p)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .is_some_and(|age| age > STALE_LOCK);
                    if !stale {
                        return Err(format!(
                            "another fnec is calibrating this host ({} exists)",
                            p.display()
                        ));
                    }
                    let _ = std::fs::remove_file(&p);
                }
                Err(e) => return Err(format!("{}: {e}", p.display())),
            }
        }
        Err(format!("cannot take {}", p.display()))
    }
}

impl Drop for CalibrationLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

// ---------------------------------------------------------------------------------
// The offer: a run with no calibration — or one measured on another GPU, driver or
// CPU — asks, once per host, whether to calibrate now.
// ---------------------------------------------------------------------------------

/// Where a declined offer is remembered: beside the calibration, as the host key it
/// was declined for, so a new GPU, driver or CPU is asked again.
fn declined_path(target: &Path) -> PathBuf {
    target.with_extension("declined")
}

/// The host key an offer was declined for, if any.
pub(crate) fn declined() -> Option<HostKey> {
    let text = std::fs::read_to_string(declined_path(&path()?)).ok()?;
    toml::from_str(&text).ok()
}

/// This host's key without building the device: the adapter the shared device
/// would be built on, its driver, and the CPU. `None` without an adapter.
fn current_key_cheap() -> Option<HostKey> {
    let a = nec_accel::preferred_adapter_info()?;
    Some(HostKey {
        adapter: a.name,
        backend: a.backend,
        device_type: a.device_type,
        driver: a.driver,
        cpu: cpu_model(),
    })
}

/// What to ask, if anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Offer {
    /// No calibration on this host.
    Calibrate,
    /// A calibration measured on another GPU, driver or CPU.
    Recalibrate(HostKey),
}

/// Whether to offer, from the calibration on disk, this host's key and a decline.
/// Not for an unreadable calibration (its reason already names the file), not where
/// the calibration is this host's, and not where this host's key was declined.
pub(crate) fn offer(
    current: &Result<Option<Calibration>, String>,
    key: &HostKey,
    declined: Option<&HostKey>,
) -> Option<Offer> {
    if declined == Some(key) {
        return None;
    }
    match current {
        Err(_) => None,
        Ok(None) => Some(Offer::Calibrate),
        Ok(Some(c)) if c.key == *key => None,
        Ok(Some(c)) => Some(Offer::Recalibrate(c.key.clone())),
    }
}

/// Offer to calibrate, on an interactive run of a deck the calibration could
/// matter for. Returns the new calibration if the user said yes and it was
/// measured; otherwise `None`, and the run goes on with what it had. A "no" is
/// remembered for this host's key; an answer that was not read (end of input, a
/// read error, bytes that are not UTF-8) is not a "no" and records nothing, and
/// neither does a calibration that could not run (another one holds the lock).
pub(crate) fn maybe_offer(
    segments: usize,
    current: &Result<Option<Calibration>, String>,
) -> Option<Calibration> {
    use std::io::{IsTerminal, Write};
    // Below the smallest size calibrated no host measured so far picks the GPU, so
    // the answer could not change this run — and a "no" is final for the host.
    if segments < solved_segments(GRID[0]).unwrap_or(GRID[0])
        || !std::io::stdin().is_terminal()
        || !std::io::stderr().is_terminal()
    {
        return None;
    }
    // Nowhere to remember a "no" would mean asking on every run.
    let target = path()?;
    let key = current_key_cheap()?;
    let ask = offer(current, &key, declined().as_ref())?;
    let question = match &ask {
        Offer::Calibrate => format!(
            "fnec: no CPU/GPU calibration for this host ({}, driver {}, {}).",
            key.adapter, key.driver, key.cpu
        ),
        Offer::Recalibrate(old) => format!(
            "fnec: the GPU, driver or CPU changed since this host was calibrated ({}, driver {}, {} → {}, driver {}, {}).",
            old.adapter, old.driver, old.cpu, key.adapter, key.driver, key.cpu
        ),
    };
    eprint!(
        "{question}
      Calibrate now? It takes a minute or two, longer on a slow GPU, and lets runs without --exec use the GPU where it is faster. [y/N] "
    );
    let _ = std::io::stderr().flush();
    let answer = read_answer(&mut std::io::stdin().lock());
    let remember = || {
        toml::to_string(&key)
            .map_err(|e| e.to_string())
            .and_then(|t| std::fs::write(declined_path(&target), t).map_err(|e| e.to_string()))
    };
    if !settle(&answer, remember) {
        return None;
    }
    match measure_and_write(key, &target) {
        Ok(cal) => {
            for line in summary(&cal) {
                eprintln!("fnec calibrate: {line}");
            }
            eprintln!("fnec calibrate: written to {}", target.display());
            Some(cal)
        }
        Err(e) => {
            eprintln!("fnec calibrate: {e}; this run stays on the CPU");
            None
        }
    }
}

/// The answer to the calibration offer, as read from the terminal.
#[derive(Debug, PartialEq)]
pub(crate) enum Answer {
    Yes,
    /// Anything else typed, an empty line included: `[y/N]` shows "no" as the default.
    No,
    /// Nothing was read, and why: end of input (Ctrl-D), a read error, or an answer
    /// that is not UTF-8 text. Not a "no" (FND-440): a decline is remembered for the
    /// host for good, which only an answer typed and read may do.
    Unread(String),
}

/// Read one answer to the offer.
pub(crate) fn read_answer(r: &mut impl std::io::BufRead) -> Answer {
    let mut answer = String::new();
    match r.read_line(&mut answer) {
        // The cursor is still on the prompt's line: start a new one.
        Ok(0) => Answer::Unread("\nfnec: no answer was read".to_string()),
        Ok(_) if matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") => Answer::Yes,
        Ok(_) => Answer::No,
        Err(e) => Answer::Unread(format!("fnec: the answer could not be read ({e})")),
    }
}

/// Act on an answer: `true` to calibrate. A "no" is remembered through `remember`
/// and said so; an answer not read is said so and remembers nothing (FND-440).
fn settle(answer: &Answer, remember: impl FnOnce() -> Result<(), String>) -> bool {
    match answer {
        Answer::Yes => true,
        Answer::No => {
            match remember() {
                Ok(()) => eprintln!(
                    "fnec: not asking again on this host; `fnec calibrate` measures it any time"
                ),
                Err(e) => eprintln!("fnec: could not remember the answer: {e}"),
            }
            false
        }
        Answer::Unread(why) => {
            eprintln!(
                "{why}; not calibrating, and asking again next run; \
                 `fnec calibrate` measures it any time"
            );
            false
        }
    }
}

/// Measure one kind over [`GRID`], smallest size first, until the GPU has won
/// [`WINS_TO_STOP`] sizes in a row or a CPU run exceeds [`CPU_BUDGET_MS`]: the
/// samples, never empty. [`from_samples`] derives the rest.
fn measure(exe: &Path, scratch: &Path, kind: &str, points: usize) -> Result<Vec<Sample>, String> {
    let mut samples = Vec::new();
    let mut wins_in_row = 0;
    for &n in &GRID {
        let solved = solved_segments(n)?;
        let deck = scratch.join(format!("dipole-{n}-{points}.nec"));
        std::fs::write(&deck, dipole(n, points)).map_err(|e| format!("{}: {e}", deck.display()))?;
        let (mut cpu, mut gpu) = (Vec::new(), Vec::new());
        let mut declined = 0;
        for _ in 0..RUNS {
            cpu.push(time_run(exe, &deck, "cpu")?.0);
            let (ms, on_device) = time_run(exe, &deck, "gpu")?;
            if on_device {
                gpu.push(ms);
            } else {
                declined += 1;
            }
        }
        if gpu.is_empty() {
            return Err(format!(
                "the device declined every {kind} run at {solved} solved segments — not a host \
                 to calibrate"
            ));
        }
        let (c, g) = (quartiles(&mut cpu), quartiles(&mut gpu));
        eprintln!(
            "  {kind:9} {solved:5} solved segs: CPU {:7.0} ms   GPU {:7.0} ms{}",
            c[1],
            g[1],
            if declined > 0 {
                format!("   ({declined} GPU runs fell back, dropped)")
            } else {
                String::new()
            }
        );
        samples.push(Sample {
            kind: kind.to_string(),
            segments: solved,
            cpu_ms: c,
            gpu_ms: g,
        });
        wins_in_row = if gpu_wins(samples.last().expect("just pushed")) {
            wins_in_row + 1
        } else {
            0
        };
        if wins_in_row >= WINS_TO_STOP || c[1] > CPU_BUDGET_MS {
            break;
        }
    }
    Ok(samples)
}

/// The first size from which the GPU wins at every size measured after it.
pub(crate) fn threshold(samples: &[Sample]) -> Option<usize> {
    let wins: Vec<bool> = samples.iter().map(gpu_wins).collect();
    (0..samples.len())
        .find(|&i| wins[i..].iter().all(|&w| w))
        .map(|i| samples[i].segments)
}

/// The GPU wins a size when its slowest quartile beats the CPU's fastest — one
/// rule for the threshold and the early stop.
fn gpu_wins(s: &Sample) -> bool {
    s.gpu_ms[2] < s.cpu_ms[0]
}

/// Lower quartile, median, upper quartile.
fn quartiles(v: &mut [f64]) -> [f64; 3] {
    v.sort_by(f64::total_cmp);
    let q = |f: f64| v[((v.len() - 1) as f64 * f).round() as usize];
    [q(0.25), q(0.5), q(0.75)]
}

/// The arguments of a timing run. The basis by name: the device solves the pulse basis
/// only, so that is what both are timed on, whatever the default basis is.
fn timing_args(exec: &str) -> [&str; 4] {
    ["--exec", exec, "--hallen-basis", "pulse"]
}

/// One whole run of this binary: its wall time, and whether the device solved it
/// (the run's own decision record, not the flag it was given).
fn time_run(exe: &Path, deck: &Path, exec: &str) -> Result<(f64, bool), String> {
    let start = Instant::now();
    let out = Command::new(exe)
        .args(timing_args(exec))
        .arg(deck)
        .output()
        .map_err(|e| format!("running {}: {e}", exe.display()))?;
    let ms = start.elapsed().as_secs_f64() * 1e3;
    if !out.status.success() {
        return Err(format!(
            "--exec {exec} on {} failed:\n{}",
            deck.display(),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let on_device = String::from_utf8_lossy(&out.stderr).contains("solve_exec=gpu");
    Ok((ms, on_device))
}

/// The segments [`dipole`]`(n, …)` solves on the Hallén solver, which every run
/// of the calibration uses: the deck's `n` plus the refined free ends
/// (`SolverMode::geometry`, FND-227). Asked of the mesher, not written as `n + 4`.
pub(crate) fn solved_segments(n: usize) -> Result<usize, String> {
    let parsed = nec_parser::parse(&dipole(n, 1)).map_err(|e| e.to_string())?;
    crate::solve_session::SolverMode::Hallen
        .geometry(&parsed.deck, nec_solver::HallenBasis::Pulse, &[])
        .map(|segs| segs.len())
        .map_err(|e| e.to_string())
}

/// A λ/2 dipole at 14.2 MHz with `n` segments, fed at the centre, swept over
/// `points` frequencies.
fn dipole(n: usize, points: usize) -> String {
    format!(
        "CE\nGW 1 {n} 0 0 -5.28 0 0 5.28 .0005\nGE 0\nEX 0 1 {} 0 1 0\nFR 0 {points} 0 0 14.2 0.01\nEN\n",
        n / 2 + 1
    )
}

/// Write `cal` to `target` through a temporary file and a rename, so a reader never
/// sees half a calibration.
fn write_atomically(target: &Path, cal: &Calibration) -> Result<(), String> {
    let dir = target.parent().ok_or("no parent directory")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let text = toml::to_string(cal).map_err(|e| e.to_string())?;
    let tmp = target.with_extension(format!("toml.tmp-{}", std::process::id()));
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, target).map_err(|e| e.to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// FND-504: the timing runs name the pulse basis, the only one the device solves;
    /// the default basis would time the CPU against itself.
    #[test]
    fn the_timing_runs_name_the_pulse_basis() {
        for exec in ["cpu", "gpu"] {
            assert_eq!(
                timing_args(exec),
                ["--exec", exec, "--hallen-basis", "pulse"]
            );
        }
    }

    /// FND-440: what the offer's answer reads as. End of input, a read error and
    /// bytes that are not UTF-8 are no answer; an answer without a line end is one.
    #[test]
    fn an_answer_is_read_and_an_unread_one_is_not_a_no() {
        let read = |b: &[u8]| read_answer(&mut std::io::BufReader::new(b));
        assert_eq!(read(b"y\n"), Answer::Yes);
        assert_eq!(read(b"YES\r\n"), Answer::Yes);
        assert_eq!(read(b"y"), Answer::Yes);
        assert_eq!(read(b"\n"), Answer::No);
        assert_eq!(read(b"n\n"), Answer::No);
        assert_eq!(read(b"n"), Answer::No);
        assert!(
            matches!(read(b""), Answer::Unread(w) if w.starts_with('\n') && w.contains("no answer")),
            "end of input is no answer"
        );
        assert!(
            matches!(read(b"\xff\n"), Answer::Unread(w) if w.contains("could not be read")),
            "an answer that is not UTF-8 is no answer"
        );
    }

    /// FND-440, the finding itself: only a "no" is remembered. Before the fix an
    /// answer not read went down the decline path and was persisted for the host.
    #[test]
    fn only_a_no_is_remembered() {
        let remembered = |a: Answer| {
            let mut called = 0;
            let calibrate = settle(&a, || {
                called += 1;
                Ok(())
            });
            (calibrate, called)
        };
        assert_eq!(remembered(Answer::Yes), (true, 0));
        assert_eq!(remembered(Answer::No), (false, 1));
        assert_eq!(remembered(Answer::Unread("x".into())), (false, 0));
    }

    fn s(n: usize, cpu: f64, gpu: f64) -> Sample {
        Sample {
            kind: "one point".into(),
            segments: n,
            cpu_ms: [cpu - 5.0, cpu, cpu + 5.0],
            gpu_ms: [gpu - 5.0, gpu, gpu + 5.0],
        }
    }

    /// The threshold is the first size from which the GPU wins at every later
    /// size, with the quartiles clear — a noisy win below it does not count.
    #[test]
    fn the_threshold_is_where_the_gpu_wins_from_then_on() {
        let t = |v: &[Sample]| threshold(v);
        assert_eq!(
            t(&[
                s(100, 50.0, 400.0),
                s(500, 330.0, 400.0),
                s(600, 570.0, 415.0),
                s(700, 800.0, 420.0)
            ]),
            Some(600)
        );
        // A win at 300 that does not hold at 400 is noise.
        assert_eq!(
            t(&[
                s(300, 420.0, 400.0),
                s(400, 410.0, 405.0),
                s(500, 600.0, 410.0)
            ]),
            Some(500)
        );
        // Quartiles that overlap are not a win.
        assert_eq!(t(&[s(500, 410.0, 404.0), s(600, 600.0, 410.0)]), Some(600));
        // Never: an integrated GPU.
        assert_eq!(t(&[s(500, 330.0, 900.0), s(2000, 4100.0, 5000.0)]), None);
    }

    fn key(gpu: &str, driver: &str) -> HostKey {
        HostKey {
            adapter: gpu.into(),
            backend: "Vulkan".into(),
            device_type: "DiscreteGpu".into(),
            driver: driver.into(),
            cpu: "Some CPU".into(),
        }
    }

    fn calibrated(k: HostKey) -> Calibration {
        Calibration {
            schema: SCHEMA,
            epoch: CALIBRATION_EPOCH,
            key: k,
            one_point_min_segs: Some(600),
            sweep_min_segs: Some(600),
            sweep_threads: 8,
            measured_up_to: 800,
            samples: vec![],
        }
    }

    /// The offer: on a host with no calibration, or one measured on another GPU,
    /// driver or CPU — unless this host's key was declined. A change of GPU, driver
    /// or CPU after a decline is asked again.
    #[test]
    fn the_offer_follows_the_host_key() {
        let here = key("RTX", "595");
        assert_eq!(offer(&Ok(None), &here, None), Some(Offer::Calibrate));
        assert_eq!(
            offer(&Ok(Some(calibrated(here.clone()))), &here, None),
            None
        );
        let old = key("RTX", "580");
        assert_eq!(
            offer(&Ok(Some(calibrated(old.clone()))), &here, None),
            Some(Offer::Recalibrate(old.clone()))
        );
        // Declined for this key: not asked again.
        assert_eq!(offer(&Ok(None), &here, Some(&here)), None);
        assert_eq!(
            offer(&Ok(Some(calibrated(old.clone()))), &here, Some(&here)),
            None
        );
        // Declined for the old driver: the new one is asked.
        assert_eq!(offer(&Ok(None), &here, Some(&old)), Some(Offer::Calibrate));
        // An unreadable calibration is named by the pick, not offered over.
        assert_eq!(offer(&Err("bad".into()), &here, None), None);
    }

    /// FND-404: a calibration measured before the CPU route was threaded is
    /// refused and the user told to measure again, rather than sending a deck to
    /// the device where the CPU is now faster. The current epoch is read.
    #[test]
    fn a_calibration_from_epoch_1_is_refused() {
        let text = |epoch: u32| {
            format!(
                "schema = {SCHEMA}\nepoch = {epoch}\none_point_min_segs = 500\n\
                 sweep_threads = 32\nmeasured_up_to = 2000\n\n[key]\n\
                 adapter = \"GPU\"\nbackend = \"Vulkan\"\ndevice_type = \"DiscreteGpu\"\n\
                 driver = \"1\"\ncpu = \"CPU\"\n"
            )
        };
        let p = Path::new("exec-calibration.toml");
        let err = parse(&text(1), p).expect_err("an epoch-1 calibration must be refused");
        assert!(
            err.contains("epoch 1") && err.contains("run `fnec calibrate` again"),
            "{err}"
        );
        let cal = parse(&text(CALIBRATION_EPOCH), p).expect("the current epoch is read");
        assert_eq!(cal.one_point_min_segs, Some(500));
    }

    /// The file round-trips, and an absent threshold stays absent (it means
    /// "never", not zero).
    #[test]
    fn a_calibration_round_trips_through_its_file() {
        let cal = Calibration {
            schema: SCHEMA,
            epoch: CALIBRATION_EPOCH,
            key: HostKey {
                adapter: "Some GPU".into(),
                backend: "Vulkan".into(),
                device_type: "DiscreteGpu".into(),
                driver: "1.2.3".into(),
                cpu: "Some CPU".into(),
            },
            one_point_min_segs: Some(550),
            sweep_min_segs: None,
            sweep_threads: 8,
            measured_up_to: 2000,
            samples: vec![s(550, 445.0, 408.0)],
        };
        let text = toml::to_string(&cal).unwrap();
        assert!(!text.contains("sweep_min_segs"), "{text}");
        let back: Calibration = toml::from_str(&text).unwrap();
        assert_eq!(back, cal);
    }

    /// This workstation's file as `fnec calibrate` would have written it had the
    /// sweep lost at 1000: one point wins from 500 (three wins, stops at 700), the
    /// sweep never, stopped at 1000 by the CPU budget.
    fn sweep_never() -> Calibration {
        let k = key("RX", "26");
        let one = |n: usize| Sample {
            kind: ONE_POINT.into(),
            ..s(n, 300.0, if n >= 500 { 100.0 } else { 900.0 })
        };
        let sweep = |n: usize| Sample {
            kind: SWEEP.into(),
            ..s(n, 300.0, 900.0)
        };
        from_samples(
            k,
            32,
            [100, 200, 300, 400, 500, 600, 700].map(one).to_vec(),
            [100, 200, 300, 400, 500, 600, 700, 800, 1000]
                .map(sweep)
                .to_vec(),
        )
    }

    /// FND-411: `fnec calibrate`'s summary names each kind's own largest size, as
    /// the pick does, through the pick's own rule.
    #[test]
    fn the_summary_says_never_up_to_the_kinds_own_size() {
        let cal = sweep_never();
        assert_eq!(cal.measured_up_to, 700);
        assert_eq!(
            summary(&cal),
            [
                "one frequency point: the GPU from 500 solved segments".to_string(),
                "a sweep (32 points): the GPU never, up to 1000 solved segments".to_string(),
            ]
        );
    }

    /// The writer's invariant: the stored thresholds and `measured_up_to` are what
    /// the stored samples say, so the summaries cannot drift from them.
    #[test]
    fn the_stored_summaries_are_derived_from_the_stored_samples() {
        let cal = sweep_never();
        let of = |kind: &str| -> Vec<Sample> {
            cal.samples
                .iter()
                .filter(|x| x.kind == kind)
                .cloned()
                .collect()
        };
        let (one, sweep) = (of(ONE_POINT), of(SWEEP));
        assert_eq!((one.len(), sweep.len()), (7, 9));
        assert_eq!(cal.one_point_min_segs, threshold(&one));
        assert_eq!(cal.one_point_min_segs, Some(500));
        assert_eq!(cal.sweep_min_segs, threshold(&sweep));
        assert_eq!(cal.sweep_min_segs, None);
        let last = |v: &[Sample]| v.last().map(|x| x.segments).unwrap();
        assert_eq!(cal.measured_up_to, last(&one).min(last(&sweep)));
        assert_eq!(cal.sweep_threads, 32);
    }

    /// This workstation's calibration as written 2026-12-02 (its quartiles, to the
    /// millisecond): one point wins at 500, 600 and 700 and stops on three wins;
    /// the sweep wins at 1000 only, where the CPU budget stopped it (FND-411).
    pub(crate) fn workstation() -> Calibration {
        let x = |kind: &str, n: usize, cpu_ms: [f64; 3], gpu_ms: [f64; 3]| Sample {
            kind: kind.into(),
            segments: n,
            cpu_ms,
            gpu_ms,
        };
        let one = vec![
            x(
                ONE_POINT,
                100,
                [4.690, 4.843, 4.850],
                [49.396, 49.448, 49.902],
            ),
            x(
                ONE_POINT,
                200,
                [13.622, 13.643, 13.678],
                [52.875, 53.650, 53.766],
            ),
            x(
                ONE_POINT,
                300,
                [40.674, 40.810, 41.014],
                [78.398, 78.778, 79.696],
            ),
            x(
                ONE_POINT,
                400,
                [95.678, 95.834, 95.916],
                [106.012, 106.265, 106.268],
            ),
            x(
                ONE_POINT,
                500,
                [176.994, 177.625, 177.705],
                [140.053, 140.586, 141.312],
            ),
            x(
                ONE_POINT,
                600,
                [293.498, 296.953, 299.505],
                [183.355, 184.324, 185.825],
            ),
            x(
                ONE_POINT,
                700,
                [453.898, 455.111, 457.107],
                [238.356, 238.373, 238.779],
            ),
        ];
        let sweep = vec![
            x(
                SWEEP,
                100,
                [11.739, 12.157, 12.343],
                [335.021, 335.459, 365.350],
            ),
            x(
                SWEEP,
                200,
                [45.461, 45.728, 46.650],
                [703.476, 704.847, 707.023],
            ),
            x(
                SWEEP,
                300,
                [116.644, 118.512, 118.734],
                [1210.778, 1211.822, 1218.563],
            ),
            x(
                SWEEP,
                400,
                [273.566, 282.820, 286.720],
                [2042.142, 2085.451, 2087.190],
            ),
            x(
                SWEEP,
                500,
                [577.105, 583.418, 592.697],
                [2904.896, 2982.052, 3140.095],
            ),
            x(
                SWEEP,
                600,
                [1140.416, 1142.225, 1143.548],
                [3972.436, 3972.584, 3982.862],
            ),
            x(
                SWEEP,
                700,
                [2092.432, 2151.940, 2162.189],
                [4924.617, 4993.523, 5187.184],
            ),
            x(
                SWEEP,
                800,
                [3563.165, 3703.021, 3810.403],
                [5799.153, 5919.928, 6069.622],
            ),
            x(
                SWEEP,
                1000,
                [8701.687, 8708.617, 12405.081],
                [7292.451, 7618.858, 7658.061],
            ),
        ];
        from_samples(key("RX 9070 XT", "Mesa 26.2.8"), 32, one, sweep)
    }

    /// FND-411 part B: a threshold resting on fewer winning sizes than a run stops
    /// at says so in the summary; one resting on the full count does not.
    #[test]
    fn the_summary_says_when_a_threshold_rests_on_one_winning_size() {
        let cal = workstation();
        assert_eq!(
            (
                cal.one_point_min_segs,
                cal.sweep_min_segs,
                cal.measured_up_to
            ),
            (Some(500), Some(1000), 700),
            "the file as stored"
        );
        assert_eq!(
            summary(&cal),
            [
                "one frequency point: the GPU from 500 solved segments".to_string(),
                "a sweep (32 points): the GPU from 1000 solved segments (the GPU won at only \
                 the largest size measured)"
                    .to_string(),
            ]
        );
        // Two closing wins are said as two: the sweep's 800 made a win as well.
        let mut two = cal.clone();
        for x in two.samples.iter_mut() {
            if x.kind == SWEEP && x.segments == 800 {
                x.cpu_ms = [9000.0, 9100.0, 9200.0];
            }
        }
        let sweep: Vec<Sample> = two
            .samples
            .iter()
            .filter(|x| x.kind == SWEEP)
            .cloned()
            .collect();
        two.sweep_min_segs = threshold(&sweep);
        assert_eq!(two.sweep_min_segs, Some(800));
        assert!(
            summary(&two)[1].ends_with(
                "from 800 solved segments (the GPU won at only the 2 largest sizes measured)"
            ),
            "{:?}",
            summary(&two)
        );
    }

    /// FND-401: a calibration records the segments its dipole solves, the count
    /// the pick compares a deck by — not the `GW` card's.
    #[test]
    fn a_calibration_size_is_the_solved_count() {
        for n in [100, 550, 2000] {
            let deck = nec_parser::parse(&dipole(n, 1)).expect("parses").deck;
            let mesh = crate::solve_session::SolverMode::Hallen
                .geometry(&deck, nec_solver::HallenBasis::Pulse, &[])
                .expect("meshes")
                .len();
            assert_eq!(solved_segments(n), Ok(mesh));
            assert_ne!(mesh, n, "the free ends are refined");
        }
    }
}
