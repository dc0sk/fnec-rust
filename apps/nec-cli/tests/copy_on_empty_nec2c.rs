// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-340 — a `GM` or `GR` card before any wire repeats nothing, whatever its
//! count, and the wire after it solves as the plain dipole.
//!
//! nec2c 1.3.1 (2026-12-05) solves each deck below in a millisecond to 79.004 plus
//! j41.448 (5 m dipole, 21 segments, 1 mm, 29.9 MHz); fnec Hallen gives 78.857968 plus
//! j38.828591, inside the 0.5 % / 7 % band the dipole gates use at this mesh.
//! `GR 5 2147483647` was refused after 6 s with a tag overflow about a structure
//! that had no tags, which is what makes this deterministic without a clock.
use std::process::Command;

mod common;

const NEC2C_Z: (f64, f64) = (79.004, 41.448);

fn z(deck: &str) -> Result<(f64, f64), String> {
    let dir = common::TempDir::new("copy_on_empty");
    let path = dir.join("deck.nec");
    std::fs::write(&path, deck).expect("write deck");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--solver", "hallen"])
        .arg(&path)
        .output()
        .expect("run fnec");
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let row: Vec<f64> = stdout
        .lines()
        .skip_while(|l| *l != "FEEDPOINTS")
        .nth(2)
        .expect("feedpoint row")
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    Ok((row[6], row[7]))
}

fn deck(before: &str) -> String {
    format!(
        "CE\n{before}GW 1 21 0 0 -2.5 0 0 2.5 0.001\nGE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
    )
}

#[test]
fn a_repeat_or_move_before_the_wire_solves_the_wire() {
    let plain = z(&deck("")).expect("the plain dipole solves");
    assert!(
        (plain.0 - NEC2C_Z.0).abs() <= 0.005 * NEC2C_Z.0
            && (plain.1 - NEC2C_Z.1).abs() <= 0.07 * NEC2C_Z.1,
        "{plain:?} vs nec2c {NEC2C_Z:?}"
    );
    for before in [
        "GR 5 2147483647\n",
        "GR 0 2147483647\n",
        "GM 0 2147483647 0 0 0 0 0 1 0\n",
    ] {
        let got = z(&deck(before)).unwrap_or_else(|e| panic!("{before:?} was refused:\n{e}"));
        assert!(
            (got.0 - plain.0).abs() < 1e-9 && (got.1 - plain.1).abs() < 1e-9,
            "{before:?}: {got:?} vs {plain:?}"
        );
    }
}

#[test]
fn the_same_count_after_the_wire_still_fails_the_budget() {
    let d = "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGM 0 2147483647 0 0 0 0 0 1 0\nGE 0\n\
             EX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n";
    let err = z(d).expect_err("the budget refuses it");
    assert!(err.contains("GM"), "{err}");
}
