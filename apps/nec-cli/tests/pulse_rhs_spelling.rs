// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-458: `pulse_rhs` is spelled `Raw` or `Nec2` on every surface a script
//! reads: the stderr diag line (`pi-remote-benchmark.sh` takes remote rows from
//! it), the `--bench --bench-format csv` and `json` rows (local rows), and the
//! report's `PULSE_RHS` line. The compare gate (FND-453) reads rows from two
//! builds, so equality within one build is not enough: each surface is held to
//! the literal, and a rename is a contract change that turns this red.
//!
//! The no-flag case is the one the gate compares, since the remote script
//! passes no `--pulse-rhs`. This supersedes the diag half of
//! `topology_fallback.rs`'s `pulse_rhs_flag_is_reflected_in_diag_field`.

mod common;

use std::process::{Command, Output};

fn deck() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/dipole-freesp-51seg.nec")
}

fn fnec(args: &[&str]) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .arg(deck())
        .output()
        .expect("fnec runs");
    assert!(
        out.status.success(),
        "fnec {args:?} failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

/// The `pulse_rhs` cell of the CSV data row, its column found in the header
/// and read from the end: `deck` may hold a quoted comma (FND-432).
fn csv_cell(stderr: &str) -> String {
    let mut lines = stderr.lines().filter_map(|l| l.strip_prefix("bench_csv:"));
    let hdr: Vec<&str> = lines.next().expect("bench_csv header").split(',').collect();
    let at = hdr
        .iter()
        .position(|h| *h == "pulse_rhs")
        .expect("pulse_rhs column");
    let row: Vec<&str> = lines
        .next()
        .expect("bench_csv data row")
        .split(',')
        .collect();
    row[row.len() - (hdr.len() - at)].to_string()
}

/// The `pulse_rhs` value of the JSON row.
fn json_value(stderr: &str) -> String {
    let line = stderr
        .lines()
        .find_map(|l| l.strip_prefix("bench_json:"))
        .expect("bench_json row");
    let v: serde_json::Value = serde_json::from_str(line).expect("bench_json parses");
    v["pulse_rhs"]
        .as_str()
        .expect("pulse_rhs string")
        .to_string()
}

/// The report's `PULSE_RHS` value.
fn report_value(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("PULSE_RHS "))
        .expect("PULSE_RHS line")
        .to_string()
}

fn check(flag: &[&str], want: &str) {
    let with = |fmt: &str| {
        let mut a: Vec<&str> = flag.to_vec();
        a.extend(["--bench", "--bench-format", fmt]);
        fnec(&a)
    };
    let csv = with("csv");
    let csv_err = String::from_utf8_lossy(&csv.stderr);
    assert_eq!(
        common::diag_field(&csv_err, "pulse_rhs"),
        Some(want),
        "diag line, {flag:?}"
    );
    assert_eq!(csv_cell(&csv_err), want, "bench CSV, {flag:?}");
    assert_eq!(report_value(&csv), want, "report, {flag:?}");
    let json = with("json");
    assert_eq!(
        json_value(&String::from_utf8_lossy(&json.stderr)),
        want,
        "bench JSON, {flag:?}"
    );
}

#[test]
fn raw_is_spelled_raw_on_every_surface() {
    check(&["--pulse-rhs", "raw"], "Raw");
}

#[test]
fn nec2_is_spelled_nec2_on_every_surface() {
    check(&["--pulse-rhs", "nec2"], "Nec2");
}

#[test]
fn the_default_is_spelled_nec2_on_every_surface() {
    check(&[], "Nec2");
}
