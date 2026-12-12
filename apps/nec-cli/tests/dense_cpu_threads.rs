// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-404: the dense CPU kernels (fill, normal matrix, LU rows) run across the
//! rayon pool above a size threshold, and on one thread below it; FND-414 adds
//! the sine-basis projection. Both arms must give the report the serial route
//! gave before the change, to the byte.
//!
//! The digest was taken from the release binary of `6d4e801` (before FND-404) on
//! this deck. It is FNV-1a 64 of stdout with the `FNEC_BUILD` line removed: a
//! committed digest, not a hash for security, so no dependency is added for it.
//! A report-level digest cannot see a sign-of-zero flip in the normal matrix's
//! mirror (measured: one word differs, no printed digit); the bit-level unit
//! tests in `nec_solver` guard that.

mod common;

use std::process::Command;

/// A 10.4 m dipole of 1201 segments (1205 solved), 14.2 MHz, no pattern.
const DECK: &str = "CM 10.4 m dipole, 1201 segments\nCE\nGW 1 1201 0 0 -5.2 0 0 5.2 0.001\n\
                    GE 0\nEX 0 1 601 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nXQ 0\nEN\n";

/// stdout of `6d4e801 --exec cpu` on [`DECK`], `FNEC_BUILD` line removed.
const REPORT_FNV1A64: u64 = 0x4164_3511_1960_ce93;

fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn report(deck: &common::TempDeck, threads: Option<&str>) -> String {
    report_with(deck, &[], threads)
}

fn report_with(deck: &common::TempDeck, extra: &[&str], threads: Option<&str>) -> String {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
    cmd.args(["--exec", "cpu"]).args(extra).arg(deck.path());
    match threads {
        Some(t) => cmd.env("RAYON_NUM_THREADS", t),
        None => cmd.env_remove("RAYON_NUM_THREADS"),
    };
    let out = cmd.output().expect("run fnec");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .expect("utf-8")
        .split_inclusive('\n')
        .filter(|l| !l.starts_with("FNEC_BUILD"))
        .collect()
}

#[test]
fn the_1201_segment_report_is_the_serial_routes_on_one_thread_and_on_all() {
    let deck = common::TempDeck::new("dense-cpu-threads-1201.nec", DECK);
    let one = report(&deck, Some("1"));
    let all = report(&deck, None);
    assert_eq!(
        fnv1a64(one.as_bytes()),
        REPORT_FNV1A64,
        "one thread: the report is not the pre-FND-404 one"
    );
    assert_eq!(
        one, all,
        "the threaded report differs from the one-thread report"
    );
}

/// FND-414: the sine-basis Galerkin projection (`--solver sinusoidal`) forms its
/// rows across the pool above 128 basis functions. Two parallel wires of 201
/// and 151 segments (350 basis functions, and the zero blocks between wires in
/// `T`) must give, on one thread and on all, the report of `28f2885` (before
/// FND-414), whose own one-thread and all-thread reports were the same bytes.
const TWO_WIRE_DECK: &str = "CM two parallel dipoles, 201 + 151 segments\nCE\n\
                             GW 1 201 0 0 -5.2 0 0 5.2 0.001\nGW 2 151 2 0 -3.9 2 0 3.9 0.001\n\
                             GE 0\nEX 0 1 101 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nXQ 0\nEN\n";

/// stdout of `28f2885 --exec cpu --solver sinusoidal` on [`TWO_WIRE_DECK`],
/// `FNEC_BUILD` line removed.
const SINUSOIDAL_REPORT_FNV1A64: u64 = 0x8cb4_1dfb_925d_6197;

#[test]
fn the_sinusoidal_report_is_the_serial_routes_on_one_thread_and_on_all() {
    let deck = common::TempDeck::new("dense-cpu-threads-sinusoidal.nec", TWO_WIRE_DECK);
    let one = report_with(&deck, &["--solver", "sinusoidal"], Some("1"));
    let all = report_with(&deck, &["--solver", "sinusoidal"], None);
    assert_eq!(
        fnv1a64(one.as_bytes()),
        SINUSOIDAL_REPORT_FNV1A64,
        "one thread: the report is not the pre-FND-414 one"
    );
    assert_eq!(
        one, all,
        "the threaded report differs from the one-thread report"
    );
}
