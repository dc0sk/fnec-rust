// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-413: the Hallén corner term of a bent or junctioned deck is formed across
//! the rayon pool at 128 segments and above, and on one thread below. Both must
//! give the report the serial loop gave before the change, to the byte, on each
//! of the two routes that form it.
//!
//! The digests were taken from the release binary of `0411436` (before FND-413)
//! on these decks: FNV-1a 64 of stdout with the `FNEC_BUILD` line removed, as in
//! `dense_cpu_threads.rs`. The bit-level unit tests in `nec_solver`
//! (`section_graph::corner_parallel_tests`, `hallen_session::corner_parallel_tests`)
//! compare every word against the old loops. They alone see a reordering of the
//! path route's entries that keeps each cell's sources in order: the matrix is
//! unchanged, and the residual it moves did not move in its printed digits
//! (measured on [`BEND`], FND-413 sabotage).

mod common;

use std::process::Command;

/// An inverted V on a vertical feeder: a three-wire junction, PEC ground,
/// 143 segments. `route=graph`.
const JUNCTION: &str = "CM FND-413 junction: inverted V on a vertical feeder, PEC\nCE\n\
                        GW 1 61 0 0 10 -7 0 3 0.001\nGW 2 61 0 0 10 7 0 3 0.001\n\
                        GW 3 21 0 0 0.5 0 0 10 0.001\nGE 1\nGN 1\nEX 0 3 1 0 1.0 0.0\n\
                        FR 0 1 0 0 7.1 0\nEN\n";
const JUNCTION_FNV1A64: u64 = 0x4928_f75a_fe88_8860;

/// An inverted V bent at its apex over a finite ground, 142 segments.
/// `route=paths`.
const BEND: &str = "CM FND-413 bend: inverted V, finite ground\nCE\n\
                    GW 1 71 0 0 10 -7 0 3 0.001\nGW 2 71 0 0 10 7 0 3 0.001\nGE 1\n\
                    GN 2 0 0 0 13 0.005\nEX 0 1 1 0 1.0 0.0\nFR 0 1 0 0 7.1 0\nEN\n";
const BEND_FNV1A64: u64 = 0x28b7_b567_2ffc_e310;

fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// stdout without `FNEC_BUILD`, and the route the diag line names.
fn report(deck: &common::TempDeck, threads: Option<&str>) -> (String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
    cmd.args(["--solver", "hallen"]).arg(deck.path());
    match threads {
        Some(t) => cmd.env("RAYON_NUM_THREADS", t),
        None => cmd.env_remove("RAYON_NUM_THREADS"),
    };
    let out = cmd.output().expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{stderr}");
    let route = stderr
        .split_whitespace()
        .find(|w| w.starts_with("route="))
        .unwrap_or("no route")
        .to_string();
    let stdout = String::from_utf8(out.stdout)
        .expect("utf-8")
        .split_inclusive('\n')
        .filter(|l| !l.starts_with("FNEC_BUILD"))
        .collect();
    (stdout, route)
}

fn check(name: &str, text: &str, route: &str, digest: u64) {
    let deck = common::TempDeck::new(name, text);
    for threads in [Some("1"), None] {
        let (out, got_route) = report(&deck, threads);
        assert_eq!(got_route, route, "{name}: threads {threads:?}");
        assert_eq!(
            fnv1a64(out.as_bytes()),
            digest,
            "{name}, threads {threads:?}: the report is not the pre-FND-413 one"
        );
    }
}

#[test]
fn the_junction_report_is_the_serial_loops_on_one_thread_and_on_all() {
    check(
        "hallen-corner-junction.nec",
        JUNCTION,
        "route=graph",
        JUNCTION_FNV1A64,
    );
}

#[test]
fn the_bend_report_is_the_serial_loops_on_one_thread_and_on_all() {
    check("hallen-corner-bend.nec", BEND, "route=paths", BEND_FNV1A64);
}
