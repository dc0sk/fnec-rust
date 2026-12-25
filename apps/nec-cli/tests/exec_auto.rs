// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Without `--exec`, the deck picks the CPU or the GPU from this host's calibration
//! (`fnec calibrate`): a supported deck goes to the GPU at or above the calibrated
//! crossover, when the calibration was measured on this host's device. Without a
//! calibration the pick is the CPU and says how to get one. Everything here runs
//! on any host — each run is given its own calibration file through
//! `FNEC_EXEC_CALIBRATION`, never the user's — and on one without a GPU the pick
//! must stay on the CPU and the answer must be the CPU's to the byte. The
//! measuring path of `fnec calibrate` itself needs a GPU and minutes; it is run by
//! hand on a GPU host (CI has no adapter).

mod common;

use std::process::Command;

fn dipole(n: usize, points: usize) -> String {
    format!(
        "CE\nGW 1 {n} 0 0 -5.282 0 0 5.282 .001\nGE 0\nEX 0 1 {} 0 1 0\nFR 0 {points} 0 0 14.2 0.1\nEN\n",
        n / 2 + 1
    )
}

/// Run fnec on `deck` with `args` and the calibration at `calibration` (a path that
/// need not exist); (stdout, stderr). Four sweep threads, so a sweep calibration
/// can name them.
fn run_with(
    name: &str,
    deck: &str,
    args: &[&str],
    calibration: &std::path::Path,
) -> (String, String) {
    let path = common::TempDeck::new(&format!("exec-auto-{name}.nec"), deck);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .env("FNEC_EXEC_CALIBRATION", calibration)
        .env("RAYON_NUM_THREADS", "4")
        // The device solves the pulse basis only, so this file, which is about picking
        // it, names that basis.
        .args(["--hallen-basis", "pulse"])
        .args(args)
        .arg(&path)
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "fnec {args:?} failed:\n{stderr}");
    (String::from_utf8_lossy(&out.stdout).into_owned(), stderr)
}

/// An uncalibrated run: its calibration path names a file that does not exist.
fn run(name: &str, deck: &str, args: &[&str]) -> (String, String) {
    let dir = common::TempDir::new("exec-auto-no-calibration");
    run_with(name, deck, args, &dir.join("no-calibration.toml"))
}

/// This host's key as `fnec calibrate --print-key` reports it, or `None` without a
/// GPU device.
fn host_key() -> Option<String> {
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["calibrate", "--print-key"])
        .output()
        .expect("run fnec calibrate");
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A calibration file for this host (or a foreign one): 550 segments for one point
/// and for a sweep of 4 threads.
fn calibration(name: &str, key: Option<&str>) -> common::TempDeck {
    let key = key.map(str::to_string).unwrap_or_else(|| {
        "adapter = \"Another GPU\"\nbackend = \"Vulkan\"\ndevice_type = \"DiscreteGpu\"\ndriver = \"0\"\ncpu = \"Another CPU\"\n".to_string()
    });
    let text = format!(
        "schema = 1\nepoch = 3\none_point_min_segs = 550\nsweep_min_segs = 550\nsweep_threads = 4\nmeasured_up_to = 2000\n\n[key]\n{key}"
    );
    common::TempDeck::new(&format!("exec-auto-{name}.toml"), &text)
}

fn selected(stderr: &str) -> &str {
    let line = stderr
        .lines()
        .find(|l| l.starts_with("info: exec auto: selected_exec="))
        .unwrap_or_else(|| panic!("no exec auto line:\n{stderr}"));
    line["info: exec auto: selected_exec=".len()..]
        .split_whitespace()
        .next()
        .unwrap()
}

fn feed_z(stdout: &str) -> (f64, f64) {
    let row = stdout
        .lines()
        .skip_while(|l| *l != "FEEDPOINTS")
        .nth(2)
        .expect("feedpoint row");
    let f: Vec<f64> = row
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    (f[6], f[7])
}

/// Without a calibration for this host the pick is the CPU, however large the
/// deck, and it says how to get one — the answer the CPU's to the byte.
#[test]
fn an_uncalibrated_host_stays_on_the_cpu_and_says_how_to_calibrate() {
    let deck = dipole(901, 1);
    let (auto_out, auto_err) = run("uncal", &deck, &[]);
    assert_eq!(selected(&auto_err), "cpu", "{auto_err}");
    assert!(
        auto_err.contains("`fnec calibrate` lets it be picked"),
        "{auto_err}"
    );
    assert!(
        !auto_err.contains("Calibrate now?"),
        "a piped run must never prompt: {auto_err}"
    );
    let (cpu_out, _) = run("uncal-cpu", &deck, &["--exec", "cpu"]);
    assert_eq!(auto_out, cpu_out);
}

/// A run whose stdin and stderr are not a terminal — a script, a pipeline, a test —
/// never offers to calibrate: no prompt, no wait on stdin, and no decline written
/// on its behalf (an unanswered prompt read as EOF would record one). Checked on
/// the marker, which a prompt on any host would leave.
#[test]
fn a_piped_run_never_offers_and_never_records_a_decline() {
    let dir = common::TempDir::new("exec-auto-piped");
    let cal = dir.join("piped.toml");
    let marker = cal.with_extension("declined");
    let (_, err) = run_with("piped", &dipole(901, 1), &[], &cal);
    assert!(!err.contains("Calibrate now?"), "{err}");
    assert!(
        !marker.exists(),
        "a piped run wrote a decline marker: {}",
        marker.display()
    );
}

/// A calibration file that cannot be read is said, with its path — never silently
/// treated as absent.
#[test]
fn an_unreadable_calibration_is_named() {
    let bad = common::TempDeck::new("exec-auto-bad.toml", "this is not toml = = =");
    let (_, err) = run_with("bad", &dipole(901, 1), &[], &bad);
    assert_eq!(selected(&err), "cpu", "{err}");
    assert!(
        err.contains("could not be read") && err.contains("bad"),
        "{err}"
    );
}

#[test]
fn below_the_calibrated_crossover_the_pick_is_the_cpu_to_the_byte() {
    let cal = calibration("below", host_key().as_deref());
    // 549 solved segments: the pick counts what is solved, and the two free ends
    // add two segments each (FND-227).
    let deck = dipole(545, 1);
    let (auto_out, auto_err) = run_with("549", &deck, &[], &cal);
    assert_eq!(selected(&auto_err), "cpu", "{auto_err}");
    assert!(
        auto_err.contains("below this host's GPU crossover for one point (550)"),
        "{auto_err}"
    );
    let (cpu_out, _) = run_with("549cpu", &deck, &["--exec", "cpu"], &cal);
    assert_eq!(auto_out, cpu_out);
}

#[test]
fn at_the_calibrated_crossover_the_pick_is_the_gpu_where_there_is_one() {
    let key = host_key();
    let cal = calibration("at", key.as_deref());
    let deck = dipole(551, 1);
    let (auto_out, auto_err) = run_with("551", &deck, &[], &cal);
    let (cpu_out, _) = run_with("551cpu", &deck, &["--exec", "cpu"], &cal);
    if key.is_none() {
        assert_eq!(selected(&auto_err), "cpu", "{auto_err}");
        assert!(auto_err.contains("no hardware GPU"), "{auto_err}");
        assert_eq!(auto_out, cpu_out, "no GPU: the CPU's answer to the byte");
        return;
    }
    assert_eq!(selected(&auto_err), "gpu", "{auto_err}");
    // A re-run's answer is the one compared, so a fallback cannot make the
    // comparison below the CPU against itself.
    let rerun_out = std::cell::RefCell::new(None);
    common::assert_gpu_exec_label(&auto_err, || {
        let (o, e) = run_with("551again", &deck, &[], &cal);
        *rerun_out.borrow_mut() = Some(o);
        e
    });
    let auto_out = rerun_out.into_inner().unwrap_or(auto_out);
    let (g, c) = (feed_z(&auto_out), feed_z(&cpu_out));
    assert!(
        (g.0 - c.0).abs() < 2.0 && (g.1 - c.1).abs() < 2.0,
        "GPU {g:?} against CPU {c:?}"
    );
}

/// A calibration measured on another device or CPU does not apply here.
#[test]
fn a_calibration_from_another_host_does_not_apply() {
    let cal = calibration("foreign", None);
    let (_, err) = run_with("foreign", &dipole(901, 1), &[], &cal);
    assert_eq!(selected(&err), "cpu", "{err}");
    if host_key().is_some() {
        assert!(
            err.contains("Another GPU") && err.contains("run `fnec calibrate` again"),
            "{err}"
        );
    } else {
        assert!(err.contains("no hardware GPU"), "{err}");
    }
}

/// A deck the device does not solve stays on the CPU however large: a 90° L is a
/// bent conductor, which takes the path basis.
#[test]
fn a_large_deck_the_gpu_does_not_solve_stays_on_the_cpu() {
    let deck = "CE\nGW 1 400 0 0 0 5 0 0 .001\nGW 2 400 5 0 0 5 0 5 .001\nGE 0\nEX 0 1 200 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let (_, err) = run("bent", deck, &[]);
    assert_eq!(selected(&err), "cpu", "{err}");
    assert!(err.contains("not a deck the GPU solves"), "{err}");
}

/// A sweep has its own calibrated crossover.
#[test]
fn a_sweep_below_its_crossover_stays_on_the_cpu() {
    let cal = calibration("sweep520", host_key().as_deref());
    let (_, err) = run_with("sweep520", &dipole(520, 2), &[], &cal);
    assert_eq!(selected(&err), "cpu", "{err}");
    assert!(err.contains("crossover for a sweep (550)"), "{err}");
}

/// FND-411: a sweep that never beat the CPU is said to have lost up to the
/// sweep's own largest size (1000), not the smaller of the two kinds' that the file
/// stores as `measured_up_to` (700, where the single point stopped). The `Never`
/// arm returns before any device is asked, so this holds on a host with no GPU.
#[test]
fn a_sweep_that_never_won_names_its_own_largest_size() {
    let sample = |kind: &str, n: usize, cpu: f64, gpu: f64| {
        format!(
            "[[samples]]\nkind = \"{kind}\"\nsegments = {n}\ncpu_ms = [{}, {cpu}, {}]\n\
             gpu_ms = [{}, {gpu}, {}]\n\n",
            cpu - 1.0,
            cpu + 1.0,
            gpu - 1.0,
            gpu + 1.0
        )
    };
    let mut text = "schema = 1\nepoch = 3\none_point_min_segs = 500\nsweep_threads = 4\n\
                    measured_up_to = 700\n\n[key]\nadapter = \"Another GPU\"\n\
                    backend = \"Vulkan\"\ndevice_type = \"DiscreteGpu\"\ndriver = \"0\"\n\
                    cpu = \"Another CPU\"\n\n"
        .to_string();
    for n in [100, 300, 500, 600, 700] {
        let gpu = if n >= 500 { 100.0 } else { 900.0 };
        text.push_str(&sample("one point", n, 300.0, gpu));
    }
    for n in [100, 400, 800, 1000] {
        text.push_str(&sample("sweep", n, 300.0, 900.0));
    }
    let cal = common::TempDeck::new("exec-auto-sweep-never.toml", &text);
    let (_, err) = run_with("sweep-never", &dipole(101, 2), &[], &cal);
    assert_eq!(selected(&err), "cpu", "{err}");
    assert!(
        err.contains("did not beat the CPU for a sweep on this host up to 1000 solved segments"),
        "{err}"
    );
}

/// Past the sweep crossover, every point goes to the device, and the run says
/// how many did.
#[test]
fn a_sweep_past_its_crossover_runs_on_the_gpu_and_counts_its_points() {
    let key = host_key();
    let cal = calibration("sweep551", key.as_deref());
    let (_, err) = run_with("sweep551", &dipole(551, 2), &[], &cal);
    if key.is_none() {
        assert_eq!(selected(&err), "cpu", "{err}");
        return;
    }
    assert_eq!(selected(&err), "gpu", "{err}");
    let summary = err
        .lines()
        .find(|l| l.contains("sweep points solved on the GPU"))
        .unwrap_or_else(|| panic!("no device count:\n{err}"));
    // Two of two, unless the driver lost the device under a point (FND-190).
    assert!(
        summary.contains("2 of 2") || err.contains("device is lost"),
        "{summary}"
    );
}

/// The slower-than-the-CPU warning for an explicit `--exec gpu` on a small deck
/// quotes this host's calibration, once per run (it printed once per sweep point);
/// an uncalibrated host has no measurement to quote and says nothing. On a host
/// with no GPU the file is another host's, which the pick would not use, so the
/// sentence says nothing either (FND-402): until then it quoted that crossover as
/// "on this host" on a run that fell back to the CPU.
#[test]
fn the_small_deck_gpu_warning_quotes_the_calibration_once_per_run() {
    let key = host_key();
    let cal = calibration("small", key.as_deref());
    let (_, err) = run_with("small-sweep", &dipole(51, 5), &["--exec", "gpu"], &cal);
    let n = err
        .lines()
        .filter(|l| l.contains("slower than the CPU for a sweep below 550 segments"))
        .count();
    let want = usize::from(key.is_some());
    assert_eq!(n, want, "expected {want} warning(s), got {n}:\n{err}");
    assert!(
        !err.contains("slower than the CPU for one point"),
        "a sweep is judged by the sweep's crossover:\n{err}"
    );
    let (_, uncal) = run("small-uncal", &dipole(51, 5), &["--exec", "gpu"]);
    assert!(!uncal.contains("slower than the CPU"), "{uncal}");
}

/// FND-358: `--exec hybrid` never typed `--exec gpu`, so no line it prints names
/// it. A hybrid lane point is solved on the device, and the small-deck sentence
/// keyed on that mode; it printed on 5 of 5 12-point runs (a 2-point sweep is a
/// race the CPU workers usually win, so 12). The lane must have taken a point in
/// this very run, or the absence proves nothing.
#[test]
fn a_hybrid_sweep_never_names_an_exec_gpu_it_was_not_given() {
    let key = host_key();
    let cal = calibration("hybrid-small", key.as_deref());
    let (_, err) = run_with("hybrid-small", &dipole(51, 12), &["--exec", "hybrid"], &cal);
    if key.is_some() {
        let summary = err
            .lines()
            .find(|l| l.contains("of 12 sweep points solved on the GPU"))
            .unwrap_or_else(|| panic!("the lane took no point, the run proves nothing:\n{err}"));
        let k: usize = summary
            .split("of 12 sweep points")
            .next()
            .and_then(|head| head.split_whitespace().last())
            .and_then(|t| t.parse().ok())
            .unwrap_or_else(|| panic!("no device count in {summary}"));
        assert!(k >= 1, "{summary}");
    }
    for line in err.lines() {
        assert!(!line.contains("--exec gpu"), "{line}\n{err}");
    }
}

/// A deck with a load card stays on the CPU: the device re-solves from raw
/// segments and would not see the stamp. Checked before any GPU is asked about,
/// so the reason is the same on every host.
#[test]
fn a_loaded_deck_stays_on_the_cpu() {
    let deck = "CE\nGW 1 601 0 0 -5.282 0 0 5.282 .001\nGE 0\nLD 4 1 301 301 50 0\nEX 0 1 301 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let (_, err) = run("loaded", deck, &[]);
    assert_eq!(selected(&err), "cpu", "{err}");
    assert!(err.contains("stamps loads or networks"), "{err}");
}

/// A load card that stamps nothing does not keep a deck off the GPU (FND-297 a):
/// the pick asks the solve's own predicate, by value, at every run frequency. It
/// asked which card types were present, so `LD 4 1 301 301 0 0` stayed on the CPU
/// while `--exec gpu` solved the same deck on the device. Its LD-free twin gets
/// the same pick; without a GPU both stay on the CPU for the host's reason, never
/// the deck's.
#[test]
fn a_load_that_stamps_zero_does_not_keep_a_deck_on_the_cpu() {
    let key = host_key();
    let cal = calibration("zero-ld", key.as_deref());
    let zero = "CE\nGW 1 601 0 0 -5.282 0 0 5.282 .001\nGE 0\nLD 4 1 301 301 0 0\nEX 0 1 301 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let (_, zero_err) = run_with("zero-ld", zero, &[], &cal);
    let (_, twin_err) = run_with("zero-ld-twin", &dipole(601, 1), &[], &cal);
    for err in [&zero_err, &twin_err] {
        assert!(
            !err.contains("not a deck the GPU solves") && !err.contains("stamps loads"),
            "{err}"
        );
        let expected = if key.is_some() { "gpu" } else { "cpu" };
        assert_eq!(selected(err), expected, "{err}");
    }
}

/// `fnec calibrate --print-key` names this host's device, or says there is none.
#[test]
fn calibrate_prints_this_hosts_key_or_says_there_is_no_device() {
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["calibrate", "--print-key"])
        .output()
        .expect("run fnec calibrate");
    let (stdout, stderr) = (
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    if out.status.success() {
        assert!(
            stdout.contains("adapter = ") && stdout.contains("cpu = "),
            "{stdout}"
        );
    } else {
        assert_eq!(out.status.code(), Some(3), "{stderr}");
        assert!(stderr.contains("no GPU device"), "{stderr}");
    }
}

// --- FND-357: a NEC-2D run may solve on the device; its pattern is the CPU's ---

/// A free-space dipole with an `RP` card — NEC-2D refuses a run that executes
/// nothing, and the device pattern is the free-space one.
fn dipole_with_pattern(n: usize, points: usize) -> String {
    dipole(n, points).replace("EN\n", "RP 0 3 1 1000 0 0 45 0\nEN\n")
}

/// Run fnec on `deck` with `args` and the calibration at `calibration`, whatever
/// the exit status: (success, stdout, stderr). In the pulse basis by name, the one
/// the device solves (FND-504).
fn run_status(
    name: &str,
    deck: &str,
    args: &[&str],
    calibration: &std::path::Path,
) -> (bool, Vec<u8>, String) {
    let path = common::TempDeck::new(&format!("exec-auto-{name}.nec"), deck);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .env("FNEC_EXEC_CALIBRATION", calibration)
        .env("RAYON_NUM_THREADS", "4")
        .args(["--hallen-basis", "pulse"])
        .args(args)
        .arg(&path)
        .output()
        .expect("run fnec");
    (
        out.status.success(),
        out.stdout,
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The report minus the lines that carry a clock.
fn without_timing(stdout: &[u8]) -> String {
    String::from_utf8_lossy(stdout)
        .lines()
        .filter(|l| !common::is_timing_line(l))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The device's note in a NEC-2D report (`nec2d_out::DEVICE_SOLVE_NOTE`).
const DEVICE_NOTE: &str =
    "SOLVED ON THE GPU IN SINGLE PRECISION: THE LAST DIGITS PRINTED ARE NOT SIGNIFICANT";

/// A NEC-2D run takes the automatic pick like any other (FND-357): at the
/// calibrated crossover a host with a GPU solves it on the device and patterns it
/// on the CPU, and the report says it is single precision. Without a GPU the pick
/// and the report are the CPU's. Until FND-357 the pick pinned NEC-2D to the CPU
/// (FND-334), because the device pattern keeps no field components.
#[test]
fn nec2d_without_exec_follows_the_calibration() {
    let key = host_key();
    let cal = calibration("nec2d-at-crossover", key.as_deref());
    let deck = dipole_with_pattern(551, 1);
    let auto = |name: &str| run_status(name, &deck, &["--output-format", "nec2d"], &cal);
    let (ok, stdout, err) = auto("nec2d-auto");
    assert!(ok, "{err}");
    assert!(!stdout.is_empty(), "{err}");
    let (ok, cpu, cpu_err) = run_status(
        "nec2d-cpu",
        &deck,
        &["--exec", "cpu", "--output-format", "nec2d"],
        &cal,
    );
    assert!(ok, "{cpu_err}");
    if key.is_none() {
        assert_eq!(selected(&err), "cpu", "{err}");
        assert!(err.contains("no hardware GPU"), "{err}");
        assert_eq!(without_timing(&stdout), without_timing(&cpu));
        return;
    }
    assert_eq!(selected(&err), "gpu", "{err}");
    let rerun = std::cell::RefCell::new(None);
    common::assert_gpu_exec_label(&err, || {
        let (_, o, e) = auto("nec2d-auto-again");
        *rerun.borrow_mut() = Some((o, e.clone()));
        e
    });
    let (stdout, err) = rerun.into_inner().unwrap_or((stdout, err));
    common::assert_diag_field(&err, "rp_exec", "cpu");
    if common::diag_field(&err, "solve_exec") == Some("gpu") {
        assert!(
            String::from_utf8_lossy(&stdout).contains(DEVICE_NOTE),
            "{err}"
        );
    }
}

/// Hybrid's GPU lane opens for a NEC-2D sweep (FND-357): no "CPU only" line
/// naming NEC-2D, and on a host with a GPU the lane takes points; the report
/// prints either way.
#[test]
fn nec2d_under_hybrid_opens_the_gpu_lane() {
    let dir = common::TempDir::new("exec-auto-nec2d-hybrid");
    let deck = dipole_with_pattern(51, 2);
    let (ok, stdout, err) = run_status(
        "nec2d-hybrid",
        &deck,
        &["--exec", "hybrid", "--output-format", "nec2d"],
        &dir.join("no-calibration.toml"),
    );
    assert!(ok, "{err}");
    assert!(!stdout.is_empty(), "{err}");
    let cpu_only = err
        .lines()
        .find(|l| l.starts_with("info: --exec hybrid runs on the CPU only:"));
    if let Some(line) = cpu_only {
        assert!(
            !line.contains("nec2d") && line.contains("no hardware GPU"),
            "the lane stayed shut for another reason than the host: {err}"
        );
        assert!(host_key().is_none(), "a GPU host kept the lane shut: {err}");
    } else {
        assert!(err.contains("sweep points solved on the GPU"), "{err}");
    }
}

/// An explicit `--exec gpu` NEC-2D run solves on the device and patterns on the
/// CPU (FND-357); it was refused before anything was solved. Skipped only where
/// no adapter is present, as every device test is.
#[test]
fn nec2d_with_an_explicit_exec_gpu_solves_on_the_device_and_patterns_on_the_cpu() {
    let dir = common::TempDir::new("exec-auto-nec2d-gpu");
    let cal = dir.join("no-calibration.toml");
    let deck = dipole_with_pattern(551, 1);
    let attempt = nec_accel::gpu_test::gpu_attempt("NEC-2D under --exec gpu", || {
        let (ok, stdout, err) = run_status(
            "nec2d-gpu",
            &deck,
            &["--exec", "gpu", "--output-format", "nec2d"],
            &cal,
        );
        assert!(ok && !stdout.is_empty(), "{err}");
        assert!(!err.contains("cannot be combined"), "{err}");
        common::assert_diag_field(&err, "rp_exec", "cpu");
        if common::diag_field(&err, "solve_exec") == Some("gpu") {
            Ok((stdout, err))
        } else {
            Err(err)
        }
    });
    let Ok((stdout, err)) = attempt else {
        eprintln!("note: no wgpu adapter — the CPU fallback was exercised");
        return;
    };
    assert!(
        err.contains("--exec gpu: the radiation pattern runs on the CPU (the NEC-2D report"),
        "{err}"
    );
    assert!(
        String::from_utf8_lossy(&stdout).contains(DEVICE_NOTE),
        "{err}"
    );
}

/// A report the device solved says it is single precision, once, before
/// `RUN TIME`; a CPU report does not (FND-357).
#[test]
fn a_device_report_says_it_is_single_precision() {
    let dir = common::TempDir::new("exec-auto-nec2d-note");
    let cal = dir.join("no-calibration.toml");
    let deck = dipole_with_pattern(101, 1);
    let (ok, cpu, err) = run_status(
        "nec2d-note-cpu",
        &deck,
        &["--exec", "cpu", "--output-format", "nec2d"],
        &cal,
    );
    assert!(ok, "{err}");
    assert!(!String::from_utf8_lossy(&cpu).contains(DEVICE_NOTE));
    let attempt = nec_accel::gpu_test::gpu_attempt("the NEC-2D device note", || {
        let (ok, stdout, err) = run_status(
            "nec2d-note-gpu",
            &deck,
            &["--exec", "gpu", "--output-format", "nec2d"],
            &cal,
        );
        assert!(ok, "{err}");
        let text = String::from_utf8_lossy(&stdout).into_owned();
        if common::diag_field(&err, "solve_exec") == Some("gpu") {
            Ok(text)
        } else {
            assert!(
                !text.contains(DEVICE_NOTE),
                "a CPU fallback printed the note"
            );
            Err(err)
        }
    });
    if let Ok(text) = attempt {
        assert_eq!(text.matches(DEVICE_NOTE).count(), 1, "{text}");
        let note = text.find(DEVICE_NOTE).unwrap();
        assert!(
            text[note..].contains("RUN TIME"),
            "the note must precede RUN TIME"
        );
    }
}

/// Below the crossover the run is the CPU's, and so is its report.
#[test]
fn nec2d_below_the_crossover_is_unaffected() {
    let key = host_key();
    let cal = calibration("nec2d-below", key.as_deref());
    let deck = dipole_with_pattern(301, 1);
    let (ok, stdout, err) = run_status("nec2d-below", &deck, &["--output-format", "nec2d"], &cal);
    assert!(ok, "{err}");
    assert_eq!(selected(&err), "cpu", "{err}");
    let (_, cpu, _) = run_status(
        "nec2d-below-cpu",
        &deck,
        &["--exec", "cpu", "--output-format", "nec2d"],
        &cal,
    );
    assert_eq!(without_timing(&stdout), without_timing(&cpu));
}
