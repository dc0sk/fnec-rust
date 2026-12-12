// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-436: an environment override set to bytes that are not valid Unicode is
//! refused or warned about as a malformed value is, not read as unset.
//! `std::env::var` reports such a value as an `Err`, and every reader took any
//! `Err` for "unset": the run went ahead on the default with nothing said, while
//! `='x'` was refused. One test per reader a CPU run reaches; the device readers
//! are in `device_residual_f64.rs` and `gpu_rp_exec.rs`, the worker's in
//! `worker_residual_caveat.rs`. Unix only: the bytes are a Unix environment's.
#![cfg(unix)]

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::process::{Command, Output};

mod common;

const NOT_UNICODE: &[u8] = b"1e\xff-3";

fn corpus(name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus")
        .join(name)
}

fn run(args: &[&OsStr], var: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .env_remove("FNEC_HALLEN_REL_RESIDUAL_CAVEAT")
        .env_remove("FNEC_SIN_FALLBACK_REL_MAX")
        .env_remove("FNEC_SWEEP_MEMORY_BUDGET_MB")
        .env(var, OsStr::from_bytes(NOT_UNICODE))
        .output()
        .expect("run fnec")
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn refusal(var: &str) -> String {
    format!(r#"invalid {var}="1e\xFF-3" (not valid Unicode)"#)
}

#[test]
fn the_residual_caveat_threshold_is_refused_on_a_solve() {
    let var = "FNEC_HALLEN_REL_RESIDUAL_CAVEAT";
    let deck = corpus("dipole-freesp-51seg.nec");
    let out = run(&["--exec".as_ref(), "cpu".as_ref(), deck.as_os_str()], var);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(stderr(&out).contains(&refusal(var)), "{}", stderr(&out));
}

/// `converge` reads the threshold in its probe and refuses a malformed one with
/// exit 1, so it refuses this one the same way.
#[test]
fn the_residual_caveat_threshold_is_refused_by_converge() {
    let var = "FNEC_HALLEN_REL_RESIDUAL_CAVEAT";
    let deck = corpus("dipole-freesp-51seg.nec");
    let out = run(&["converge".as_ref(), deck.as_os_str()], var);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(stderr(&out).contains(&refusal(var)), "{}", stderr(&out));
}

#[test]
fn the_sinusoidal_fallback_bound_is_refused() {
    let var = "FNEC_SIN_FALLBACK_REL_MAX";
    let deck = corpus("dipole-freesp-51seg.nec");
    let out = run(
        &["--solver".as_ref(), "sinusoidal".as_ref(), deck.as_os_str()],
        var,
    );
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(stderr(&out).contains(&refusal(var)), "{}", stderr(&out));
}

/// Warned, as `lots` is, and the sweep is then budgeted as if the variable were
/// unset (FND-437) — which it used to be with nothing said.
#[test]
fn the_sweep_memory_budget_is_warned_about() {
    let var = "FNEC_SWEEP_MEMORY_BUDGET_MB";
    let deck = common::TempDeck::new(
        "env-not-unicode-sweep.nec",
        "CE\nGW 1 51 0 0 -5.282 0 0 5.282 .001\nGE 0\nEX 0 1 26 0 1 0\nFR 0 4 0 0 14.0 0.1\nEN\n",
    );
    let out = run(&["--exec".as_ref(), "cpu".as_ref(), deck.as_os_str()], var);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains(&format!(
            "warning: {}; the sweep is budgeted as if it were unset: {}",
            refusal(var),
            if cfg!(target_os = "linux") {
                "half the available memory ("
            } else {
                "no cap on the points in flight"
            }
        )),
        "{}",
        stderr(&out)
    );
}
