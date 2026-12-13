// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-413: the Hallén corner term of a bent or junctioned deck is formed across
//! the rayon pool at 128 segments and above, and on one thread below. On each of
//! the two routes that form it, the report on one thread and on
//! [`common::POOL_THREADS`] must be the same, to the byte, and the route the one
//! named. Both decks are above the threshold, so both runs take the pooled arm: what varies is the pool's size,
//! which must not enter the bits. The serial arm against the pooled one is the
//! unit tests' (`par_min` 0 and `usize::MAX`).
//!
//! That the report is also the one the serial loop gave before the change is
//! not asserted here: no committed digest can say it on every host. The report
//! depends on the host's libm, and the CPU it dispatches on, in its last printed
//! digit: `0411436`'s own report
//! on [`JUNCTION`] differs between glibc 2.44 and 2.36 in three currents
//! (`1.678374e-7` against `1.678375e-7`), while on each host the pre- and
//! post-FND-413 binaries agree (measured 2026-12-13); a digest taken on one host
//! failed on CI. The bit-level unit tests in `nec_solver`
//! (`section_graph::corner_parallel_tests`, `hallen_session::corner_parallel_tests`)
//! compare every word against the old loops on whatever host runs them. They
//! alone see a reordering of the path route's entries that keeps each cell's
//! sources in order: the matrix is unchanged, and the residual it moves did not
//! move in its printed digits (measured on [`BEND`], FND-413 sabotage).

mod common;

use std::process::Command;

/// An inverted V on a vertical feeder: a three-wire junction, PEC ground,
/// 143 segments. `route=graph`.
const JUNCTION: &str = "CM FND-413 junction: inverted V on a vertical feeder, PEC\nCE\n\
                        GW 1 61 0 0 10 -7 0 3 0.001\nGW 2 61 0 0 10 7 0 3 0.001\n\
                        GW 3 21 0 0 0.5 0 0 10 0.001\nGE 1\nGN 1\nEX 0 3 1 0 1.0 0.0\n\
                        FR 0 1 0 0 7.1 0\nEN\n";

/// An inverted V bent at its apex over a finite ground, 142 segments.
/// `route=paths`.
const BEND: &str = "CM FND-413 bend: inverted V, finite ground\nCE\n\
                    GW 1 71 0 0 10 -7 0 3 0.001\nGW 2 71 0 0 10 7 0 3 0.001\nGE 1\n\
                    GN 2 0 0 0 13 0.005\nEX 0 1 1 0 1.0 0.0\nFR 0 1 0 0 7.1 0\nEN\n";

/// stdout without `FNEC_BUILD`, and the route the diag line names.
fn report(deck: &common::TempDeck, threads: &str) -> (String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
    cmd.args(["--solver", "hallen"]).arg(deck.path());
    cmd.env("RAYON_NUM_THREADS", threads);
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

fn check(name: &str, text: &str, route: &str, current_rows: usize) {
    let deck = common::TempDeck::new(name, text);
    let (one, one_route) = report(&deck, "1");
    let (pool, pool_route) = report(&deck, common::POOL_THREADS);
    assert_eq!(one_route, route, "{name}: one thread");
    assert_eq!(
        pool_route,
        route,
        "{name}: {} threads",
        common::POOL_THREADS
    );
    common::assert_report_solved(&one, current_rows);
    assert_eq!(
        one,
        pool,
        "{name}: the report on {} threads differs from the one on one thread",
        common::POOL_THREADS
    );
}

#[test]
fn the_junction_report_is_the_same_on_one_thread_and_on_four() {
    check("hallen-corner-junction.nec", JUNCTION, "route=graph", 143);
}

#[test]
fn the_bend_report_is_the_same_on_one_thread_and_on_four() {
    check("hallen-corner-bend.nec", BEND, "route=paths", 142);
}
