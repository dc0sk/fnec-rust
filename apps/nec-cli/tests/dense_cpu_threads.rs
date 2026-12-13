// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-404 and FND-414: the dense CPU kernels (the fill, the normal matrix, the
//! LU's row updates, the sine-basis projection) run across the rayon pool above
//! a size threshold. Each threshold is on the problem's size, never on the
//! pool's: both decks here are above all of them, so a run on one thread and a
//! run on [`common::POOL_THREADS`] take the same, pooled arm. What this test
//! proves is that the pool's size does not enter the report, to the byte.
//!
//! That the pooled arm gives the serial arm's bits, and the code before the
//! change, is proven in `nec_solver` by the unit tests that run both, or the old
//! loops, on whatever host runs them: `parallel_fill_is_bit_identical_to_serial`,
//! `normal_matrix_is_bit_identical_to_the_reference`,
//! `parallel_lu_is_bit_identical_to_serial` and
//! `sine_galerkin_projection_is_bit_identical_to_the_reference`. A report could
//! not have seen all of it anyway: a sign-of-zero flip in the normal matrix's
//! mirror changes one word and no printed digit.
//!
//! This file used to compare each report with a committed digest of the report
//! the code gave before the change. That digest is a fact about one libm and the
//! CPU it dispatches on, not about the code (FND-460: a report's last printed
//! digit differs between glibc 2.44 and 2.36 on one machine), so it held on CI
//! only by chance.

mod common;

use std::process::Command;

/// A 10.4 m dipole of 1201 segments (1205 solved), 14.2 MHz, no pattern. Reaches
/// the fill, the normal matrix and the LU.
const DECK: &str = "CM 10.4 m dipole, 1201 segments\nCE\nGW 1 1201 0 0 -5.2 0 0 5.2 0.001\n\
                    GE 0\nEX 0 1 601 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nXQ 0\nEN\n";

/// Two parallel wires of 201 and 151 segments, `--solver sinusoidal`: 350 basis
/// functions, and the zero blocks between the wires in `T`. Reaches the fill,
/// the projection, the normal matrix and the LU.
const TWO_WIRE_DECK: &str = "CM two parallel dipoles, 201 + 151 segments\nCE\n\
                             GW 1 201 0 0 -5.2 0 0 5.2 0.001\nGW 2 151 2 0 -3.9 2 0 3.9 0.001\n\
                             GE 0\nEX 0 1 101 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nXQ 0\nEN\n";

/// stdout of `fnec --exec cpu <extra> <deck>` on `threads` threads, the
/// `FNEC_BUILD` line removed.
fn report(deck: &common::TempDeck, extra: &[&str], threads: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu"])
        .args(extra)
        .arg(deck.path())
        .env("RAYON_NUM_THREADS", threads)
        .output()
        .expect("run fnec");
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

fn check(name: &str, text: &str, extra: &[&str], current_rows: usize) {
    let deck = common::TempDeck::new(name, text);
    let one = report(&deck, extra, "1");
    let pool = report(&deck, extra, common::POOL_THREADS);
    common::assert_report_solved(&one, current_rows);
    assert_eq!(
        one,
        pool,
        "{name}: the report on {} threads differs from the one on one thread",
        common::POOL_THREADS
    );
}

#[test]
fn the_1201_segment_report_is_the_same_on_one_thread_and_on_four() {
    check("dense-cpu-threads-1201.nec", DECK, &[], 1201);
}

#[test]
fn the_sinusoidal_report_is_the_same_on_one_thread_and_on_four() {
    check(
        "dense-cpu-threads-sinusoidal.nec",
        TWO_WIRE_DECK,
        &["--solver", "sinusoidal"],
        352,
    );
}
