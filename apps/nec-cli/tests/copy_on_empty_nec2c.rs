// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-340 — a `GM` or `GR` card before any wire repeats nothing, whatever its
//! count, and the wire after it solves as the plain dipole.
//!
//! nec2c 1.3.1 (2026-12-05) solves each deck below in a millisecond to 79.004 plus
//! j41.448 (5 m dipole, 21 segments, 1 mm, 29.9 MHz), and nine times the pieces to
//! 79.647 + j42.268; fnec's linear Hallen basis gives 79.403546 + j41.673567, inside
//! the 0.5 % / 7 % band the dipole gates use at this mesh.
//! `GR 5 2147483647` was refused after 6 s with a tag overflow about a structure
//! that had no tags, which is what makes this deterministic without a clock.
use std::process::Command;

mod common;

/// nec2c 1.3.1 on nine times the pieces (27x with `EK 0`: 79.768 + j42.452). It was
/// 79.004 + j41.448, nec2c on the deck's own mesh, until the linear basis became the
/// default (FND-504): that basis is nearer nec2c's limit at 21 pieces than nec2c is.
const NEC2C_Z: (f64, f64) = (79.647, 42.268);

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
    assert!(
        stdout.lines().any(|l| l == "HALLEN_BASIS linear"),
        "the default basis is linear:\n{stdout}"
    );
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

/// FND-374, rejected as a defect: a `GM` whose ITS names a tag, above every wire,
/// is refused, and the message says no wire is defined before the card. nec2c
/// 1.3.1 (measured 2026-12-06) ignores the card and solves the wire after it
/// unmoved, 79.004 + j41.448 at exit 0 for each deck below — even when the wire
/// carries the named tag (the last deck), which is the "confident answer about a
/// different antenna" `crates/nec_solver/tests/gm_nec2c.rs` exists to prevent. A
/// documented difference; `ITS = 0` names nothing and stays a no-op (FND-340).
#[test]
fn a_move_naming_a_tag_above_every_wire_is_refused_and_says_so() {
    for before in [
        "GM 0 3 0 0 0 0 0 1 5\n",
        "GM 0 0 0 0 0 0 0 1 5\n",
        "GM 2 3 0 0 0 0 0 1 5\n",
        "GM 0 0 0 0 0 0 0 1 1\n",
    ] {
        let err = match z(&deck(before)) {
            Ok(got) => panic!("{before:?} solved to {got:?} (nec2c: {NEC2C_Z:?}, unmoved)"),
            Err(e) => e,
        };
        assert!(
            err.contains("GM card: no wire is defined before this card"),
            "{before:?}: {err}"
        );
    }
    // A move naming a missing tag after the wire keeps nec2c's own refusal.
    let d = "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGM 0 0 0 0 0 0 0 1 7\nGE 0\n\
             EX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n";
    let err = z(d).expect_err("tag 7 names no wire");
    assert!(err.contains("GM card: no segment has tag 7"), "{err}");
}
