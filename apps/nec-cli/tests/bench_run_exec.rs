// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! A bench record carries the run's schedule, `run_exec`, beside the device
//! that solved the point, `exec` (FND-478).
//!
//! A `--exec hybrid` sweep splits its points between the `gpu` and `cpu` lanes
//! by a race, so `exec` alone could not tell a hybrid file from separate gpu
//! and cpu runs. `run_exec` is `hybrid` only when the GPU lane opened: a hybrid
//! run without one is the CPU pool and says `cpu`. Whether the lane opens
//! depends on the host's device, so the hybrid test reads the run's own
//! `info: --exec hybrid runs on the CPU only` line to know which value it must
//! see; the one-point case closes the lane on every host.

use std::process::Command;

mod common;

const THREE: &str = "[frequency]\npoints_mhz = [14.0, 14.1, 14.2]\n";
const ONE: &str = "[frequency]\npoints_mhz = [14.0]\n";
const LANE_CLOSED: &str = "info: --exec hybrid runs on the CPU only";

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

/// `run_exec` of every `bench_csv:` record, after checking the header names it
/// last. The deck path holds no comma, so a plain split reads each record.
fn csv_run_execs(stderr: &str) -> Vec<String> {
    let mut lines = stderr.lines().filter_map(|l| l.strip_prefix("bench_csv:"));
    let header: Vec<&str> = lines.next().expect("bench_csv header").split(',').collect();
    assert_eq!(header.len(), 16, "{header:?}");
    assert_eq!(header[15], "run_exec", "{header:?}");
    assert_eq!(header[9], "exec", "{header:?}");
    lines
        .map(|l| {
            let f: Vec<&str> = l.split(',').collect();
            assert_eq!(f.len(), 16, "{l}");
            f[15].to_string()
        })
        .collect()
}

#[test]
fn a_cpu_sweep_says_cpu_in_every_record() {
    let (code, stderr) = run(
        "run-exec-cpu",
        THREE,
        &["--exec", "cpu", "--bench", "--bench-format", "csv"],
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(csv_run_execs(&stderr), ["cpu", "cpu", "cpu"], "{stderr}");
}

#[test]
fn hybrid_on_one_point_has_no_lane_so_says_cpu() {
    let (code, stderr) = run(
        "run-exec-hybrid-one",
        ONE,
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
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stderr.contains(LANE_CLOSED), "{stderr}");
    assert_eq!(csv_run_execs(&stderr), ["cpu"], "{stderr}");
}

#[test]
fn a_hybrid_sweep_says_hybrid_exactly_when_its_lane_opened() {
    for (format, name) in [
        ("csv", "run-exec-hybrid-csv"),
        ("json", "run-exec-hybrid-json"),
    ] {
        let (code, stderr) = run(
            name,
            THREE,
            &[
                "--exec",
                "hybrid",
                "--hallen-basis",
                "pulse",
                "--bench",
                "--bench-format",
                format,
            ],
        );
        assert_eq!(code, Some(0), "{stderr}");
        let want = if stderr.contains(LANE_CLOSED) {
            "cpu"
        } else {
            "hybrid"
        };
        let got: Vec<String> = if format == "csv" {
            csv_run_execs(&stderr)
        } else {
            stderr
                .lines()
                .filter_map(|l| l.strip_prefix("bench_json:"))
                .map(|l| {
                    let v: serde_json::Value = serde_json::from_str(l).expect("bench_json");
                    v["run_exec"].as_str().expect("run_exec string").to_string()
                })
                .collect()
        };
        assert_eq!(got, [want, want, want], "{format}:\n{stderr}");
    }
}
