// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! A `--bench` run writes a `fail` record for a frequency point that did not
//! solve (FND-467).
//!
//! It wrote none: the point printed `error: ...` and the loop moved on before
//! the bench emission, so a benchmark compare counting non-`ok` rows (FND-463)
//! never saw a local failure, and a point that failed in every run on both
//! sides of a compare was invisible to it.
//!
//! The failing point is the one `sweep_partial_output.rs` uses: 1e-200 MHz
//! solves to no current at the feedpoint. It renders as `0.000000` MHz, so the
//! conversion of a failed point's frequency is pinned by a unit test in
//! `bench.rs` with a non-zero frequency; here the row's position (`run`) and
//! its neighbours' frequencies pin which point it is.

use std::process::Command;

mod common;

const MIXED: &str = "[frequency]\npoints_mhz = [14.0, 1e-200, 14.2]\n";
const ONE_FAILING: &str = "[frequency]\npoints_mhz = [1e-200]\n";

/// Runs fnec on the 51-segment dipole with `cfg` as its sweep and `args` before
/// the deck; returns the exit code and stderr.
fn run(name: &str, cfg: &str, args: &[&str]) -> (Option<i32>, String) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root");
    let dir = common::TempDir::new(name);
    let path = dir.join("sweep.toml");
    std::fs::write(&path, cfg).expect("write config");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--sweep-config")
        .arg(&path)
        .args(args)
        .arg(root.join("corpus").join("dipole-freesp-51seg.nec"))
        .output()
        .expect("run fnec");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The `bench_csv:` lines, prefix removed; the first is the header. The deck
/// path holds no comma, so a plain split reads each record.
fn csv_records(stderr: &str) -> Vec<Vec<String>> {
    stderr
        .lines()
        .filter_map(|l| l.strip_prefix("bench_csv:"))
        .map(|l| l.split(',').map(str::to_string).collect())
        .collect()
}

/// A record as a map from the header's names.
fn by_name(header: &[String], rec: &[String]) -> std::collections::HashMap<String, String> {
    assert_eq!(
        rec.len(),
        header.len(),
        "a record of {} fields: {rec:?}",
        rec.len()
    );
    header.iter().cloned().zip(rec.iter().cloned()).collect()
}

#[test]
fn a_sweep_writes_a_fail_record_for_its_failed_point_between_the_ok_ones() {
    let (code, stderr) = run(
        "bench-fail-csv",
        MIXED,
        &["--bench", "--bench-format", "csv"],
    );
    assert_eq!(
        code,
        Some(1),
        "a sweep with a failed point exits 1:\n{stderr}"
    );
    let recs = csv_records(&stderr);
    assert_eq!(
        recs.len(),
        4,
        "a header and one record per point:\n{stderr}"
    );
    let header = &recs[0];
    assert_eq!(header.len(), 16, "{header:?}");
    let rows: Vec<_> = recs[1..].iter().map(|r| by_name(header, r)).collect();
    let col = |i: usize, k: &str| rows[i][k].clone();

    assert_eq!(
        [col(0, "status"), col(1, "status"), col(2, "status")],
        ["ok", "fail", "ok"],
        "{stderr}"
    );
    assert_eq!(
        [col(0, "run"), col(1, "run"), col(2, "run")],
        ["1", "2", "3"]
    );
    assert_eq!(
        [col(0, "freq_mhz"), col(1, "freq_mhz"), col(2, "freq_mhz")],
        ["14.000000", "0.000000", "14.200000"]
    );
    // What is known without a solve: the lane, the run's pulse_rhs. No mode and
    // no residuals.
    assert_eq!(col(1, "diag_mode"), "", "{stderr}");
    assert_eq!(col(1, "pulse_rhs"), col(0, "pulse_rhs"));
    assert_eq!(col(1, "exec"), "cpu");
    for k in ["abs_res", "rel_res", "diag_spread", "sin_rel_res"] {
        assert_eq!(col(1, k), "n/a", "{k}: {stderr}");
    }
    assert_eq!(col(1, "deck"), col(0, "deck"));
    assert_eq!(col(1, "solver"), "hallen");
    assert!(col(1, "elapsed_ms").parse::<u128>().is_ok(), "{stderr}");
}

#[test]
fn a_sweep_writes_a_fail_record_in_json_too() {
    let (code, stderr) = run(
        "bench-fail-json",
        MIXED,
        &["--bench", "--bench-format", "json"],
    );
    assert_eq!(code, Some(1), "{stderr}");
    let recs: Vec<serde_json::Value> = stderr
        .lines()
        .filter_map(|l| l.strip_prefix("bench_json:"))
        .map(|l| serde_json::from_str(l).expect("a bench_json record parses"))
        .collect();
    assert_eq!(recs.len(), 3, "{stderr}");
    let status: Vec<&str> = recs.iter().map(|r| r["status"].as_str().unwrap()).collect();
    assert_eq!(status, ["ok", "fail", "ok"]);
    let f = &recs[1];
    assert_eq!(f["run"], 2);
    assert_eq!(f["diag_mode"], "", "a string, empty: {f}");
    assert_eq!(f["exec"], "cpu");
    assert_eq!(f["pulse_rhs"], recs[0]["pulse_rhs"]);
    for k in ["abs_res", "rel_res", "diag_spread", "sin_rel_res"] {
        assert!(f[k].is_null(), "{k} is null, not a number: {f}");
    }
    assert_eq!(f["freq_mhz"].as_f64(), Some(0.0));
    assert_eq!(recs[2]["freq_mhz"].as_f64(), Some(14.2));
}

#[test]
fn a_single_failed_point_writes_its_header_and_one_fail_record() {
    // One point is not a sweep: its header goes out by another path.
    let (code, stderr) = run(
        "bench-fail-one",
        ONE_FAILING,
        &["--bench", "--bench-format", "csv"],
    );
    assert_eq!(code, Some(1), "{stderr}");
    let recs = csv_records(&stderr);
    assert_eq!(recs.len(), 2, "a header and one record:\n{stderr}");
    assert_eq!(recs[0][0], "timestamp_unix_ms", "{stderr}");
    let row = by_name(&recs[0], &recs[1]);
    assert_eq!((row["status"].as_str(), row["run"].as_str()), ("fail", "1"));
}

#[test]
fn a_failed_point_s_exec_is_the_lane_it_was_given_not_the_run_s_mode() {
    // Under --exec hybrid every point is solved on the cpu or the gpu lane, and
    // an ok record says which; a fail record saying `hybrid` would sit on a key
    // no ok record has.
    let (_, stderr) = run(
        "bench-fail-hybrid",
        MIXED,
        &[
            "--exec",
            "hybrid",
            "--hallen-basis",
            "pulse",
            "--bench",
            "--bench-format",
            "csv",
        ],
    );
    let recs = csv_records(&stderr);
    assert_eq!(recs.len(), 4, "{stderr}");
    let fail = by_name(&recs[0], &recs[2]);
    assert_eq!(fail["status"], "fail", "{stderr}");
    assert!(
        fail["exec"] == "cpu" || fail["exec"] == "gpu",
        "exec {:?}, not a lane:\n{stderr}",
        fail["exec"]
    );
}

#[test]
fn bench_human_writes_no_records_for_a_failed_point() {
    // Control: the records are the csv and json formats' only.
    let (code, stderr) = run("bench-fail-human", MIXED, &["--bench"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        !stderr.contains("bench_csv:") && !stderr.contains("bench_json:"),
        "{stderr}"
    );
}
