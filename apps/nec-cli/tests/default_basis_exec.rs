// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-504: where a Hallén run solves when nothing names a basis. The default basis is
//! `linear`, which the device does not solve, so the run is a CPU run and says so; what
//! this host's calibration says matters only to a run in the pulse basis
//! (`exec_auto.rs`), so a missing or broken file is not mentioned.
//!
//! No run here can reach a device: none names `--exec`, and none has a calibration that
//! could be asked about one. `--exec gpu` and `--exec hybrid` are in `exec_modes.rs`.

use std::process::Command;

mod common;

/// `fnec` with `args` on a 21-segment dipole at `points` frequencies: (stdout, stderr).
fn run(args: &[&str], points: u32, calibration: &std::path::Path) -> (String, String) {
    let deck = common::TempDeck::new(
        "default-basis-exec.nec",
        &format!(
            "CE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 11 0 1 0\n\
             FR 0 {points} 0 0 14.2 0.1\nEN\n"
        ),
    );
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .env("FNEC_EXEC_CALIBRATION", calibration)
        .args(args)
        .arg(&deck)
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "fnec {args:?} failed:\n{stderr}");
    (String::from_utf8_lossy(&out.stdout).into_owned(), stderr)
}

fn auto_lines(stderr: &str) -> Vec<&str> {
    stderr.lines().filter(|l| l.contains("exec auto")).collect()
}

#[test]
fn a_plain_run_solves_linear_on_the_cpu_and_never_mentions_the_calibration() {
    let dir = common::TempDir::new("default-basis-exec");
    let missing = dir.join("none.toml");
    let broken = dir.join("broken.toml");
    std::fs::write(&broken, "schema = nonsense").expect("write");
    for calibration in [&missing, &broken] {
        for points in [1, 3] {
            let (out, err) = run(&[], points, calibration);
            assert_eq!(
                auto_lines(&err),
                ["info: exec auto: selected_exec=cpu (the default basis `linear` runs on the CPU)"],
                "{err}"
            );
            assert!(!err.contains("calibrat"), "{err}");
            common::assert_diag_field(&err, "current_basis", "linear");
            common::assert_diag_field(&err, "exec", "cpu");
            let (cpu, _) = run(&["--exec", "cpu"], points, calibration);
            assert_eq!(out, cpu);
        }
    }
}

/// The basis by name is the same run; the line does not call it the default.
#[test]
fn a_named_linear_run_says_so_and_a_pulse_run_is_picked_as_before() {
    let dir = common::TempDir::new("default-basis-exec-named");
    let missing = dir.join("none.toml");
    let (plain, _) = run(&[], 1, &missing);
    let (named, err) = run(&["--hallen-basis", "linear"], 1, &missing);
    assert_eq!(plain, named);
    assert_eq!(
        auto_lines(&err),
        ["info: exec auto: selected_exec=cpu (the basis `linear` runs on the CPU)"]
    );
    assert!(!err.contains("experimental"), "{err}");
    // The pulse basis has the calibration's own line, and another answer.
    let (pulse, err) = run(&["--hallen-basis", "pulse"], 1, &missing);
    assert!(
        auto_lines(&err)[0].contains("`fnec calibrate` lets it be picked"),
        "{err}"
    );
    assert_ne!(plain, pulse);
}
