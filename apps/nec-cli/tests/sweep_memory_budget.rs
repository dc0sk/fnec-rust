// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-187: a parallel CPU sweep's points in flight are bounded by memory.
//!
//! Each point holds its own matrices — about `POINT_MATRICES` (7) × 16·N² bytes,
//! measured per solver — so on a small host the default one-point-per-core pool
//! could need many times the memory there is. The concurrency itself is gated in
//! the executor's unit tests (one slot never overlaps two points); this gates the
//! CLI's side: the budget reaches the sweep, it says what it did, and every point
//! still comes out, in order.

use std::process::Command;

mod common;

/// A 51-segment dipole swept over four frequencies: about 0.29 MB per point.
const SWEEP: &str = "CE\nGW 1 51 0 0 -5.282 0 0 5.282 .001\nGE 0\nEX 0 1 26 0 1 0\n\
                     FR 0 4 0 0 14.0 0.1\nEN\n";

fn run(budget_mb: &str) -> (String, String) {
    let path = common::TempDeck::new(&format!("sweep-budget-{budget_mb}.nec"), SWEEP);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu"])
        .arg(&path)
        .env("RAYON_NUM_THREADS", "8")
        .env("FNEC_SWEEP_MEMORY_BUDGET_MB", budget_mb)
        .output()
        .expect("run fnec");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn frequencies(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|l| l.strip_prefix("FREQ_MHZ "))
        // Each point's block opens with its frequency; a summary table's header
        // also starts with FREQ_MHZ, and is not a point.
        .filter(|v| v.trim().parse::<f64>().is_ok())
        .map(str::to_owned)
        .collect()
}

/// 11 MB less the process's fixed 10 MB fits two 0.34 MB points: two at a time,
/// not the eight the pool would take. (Three 0.29 MB points until FND-227: the
/// two free ends refined into thirds make the 51-segment deck 55 solved segments.)
#[test]
fn a_small_budget_caps_the_points_in_flight_and_says_so() {
    let (stdout, stderr) = run("11");
    assert!(
        stderr.contains("the sweep solves 2 of its points at a time, not 8"),
        "{stderr}"
    );
    // The budget is the override's, not "half the available memory" (FND-437).
    assert!(
        stderr.contains("the memory budget is 11 MB (set by FNEC_SWEEP_MEMORY_BUDGET_MB; FND-187)"),
        "{stderr}"
    );
    assert_eq!(
        frequencies(&stdout),
        ["14.000000", "14.100000", "14.200000", "14.300000"],
        "every point, in frequency order"
    );
}

/// A budget the points fit in changes nothing and says nothing.
#[test]
fn an_ample_budget_is_silent() {
    let (stdout, stderr) = run("100000");
    assert!(!stderr.contains("points at a time"), "{stderr}");
    assert_eq!(frequencies(&stdout).len(), 4);
}

/// A malformed override is reported, not silently ignored, and says what the
/// sweep is budgeted on instead: what an unset variable gets (FND-437).
#[test]
fn a_malformed_budget_is_reported() {
    let (_, stderr) = run("lots");
    assert!(
        stderr.contains(&format!(
            "warning: FNEC_SWEEP_MEMORY_BUDGET_MB=\"lots\" is not a whole number of megabytes; \
             the sweep is budgeted as if it were unset: {}",
            if cfg!(target_os = "linux") {
                "half the available memory ("
            } else {
                "no cap on the points in flight"
            }
        )),
        "{stderr}"
    );
}

/// The `N` of the first "`prefix`N MB" in `text`.
#[cfg(target_os = "linux")]
fn megabytes_after(text: &str, prefix: &str) -> u64 {
    let at = text
        .find(prefix)
        .unwrap_or_else(|| panic!("no {prefix:?} in:\n{text}"));
    let rest = &text[at + prefix.len()..];
    let end = rest
        .find(" MB")
        .unwrap_or_else(|| panic!("no MB after {prefix:?}"));
    rest[..end]
        .parse()
        .unwrap_or_else(|_| panic!("not a number after {prefix:?}: {rest}"))
}

/// FND-437, end to end: a malformed override budgets the sweep on half the
/// available memory, the budget an unset variable gets. Until FND-437 it ran
/// with no budget. The host's budget only shows when it binds, so the pool is
/// set past what it fits: `RAYON_NUM_THREADS` from `MemAvailable` / 2 over a
/// lower bound of one 1001-segment point's matrices (7 × 16·N² bytes), plus a
/// margin. The warning and the `info:` line must name the same budget, and the
/// `info:` line must call it the host's.
#[cfg(target_os = "linux")]
#[test]
fn a_malformed_budget_falls_back_to_the_hosts_budget() {
    let meminfo = std::fs::read_to_string("/proc/meminfo").expect("/proc/meminfo is readable");
    let avail_kb: u64 = meminfo
        .lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))
        .expect("MemAvailable in /proc/meminfo")
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .expect("MemAvailable is a number");
    let per_point_floor = 7 * 16 * 1001u64 * 1001;
    let pool = avail_kb * 1024 / 2 / per_point_floor + 16;
    let path = common::TempDeck::new(
        "sweep-budget-host-fallback.nec",
        "CE\nGW 1 1001 0 0 -50 0 0 50 .001\nGE 0\nEX 0 1 501 0 1 0\nFR 0 2 0 0 14.0 0.1\nEN\n",
    );
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu"])
        .arg(&path)
        .env("RAYON_NUM_THREADS", pool.to_string())
        .env("FNEC_SWEEP_MEMORY_BUDGET_MB", "lots")
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    let warned = megabytes_after(
        &stderr,
        "the sweep is budgeted as if it were unset: half the available memory (",
    );
    let used = megabytes_after(&stderr, "and the memory budget is ");
    assert_eq!(warned, used, "{stderr}");
    assert!(
        stderr.contains(&format!(
            "the memory budget is {used} MB (half the available memory;"
        )),
        "the info line must name the host's budget:\n{stderr}"
    );
}
