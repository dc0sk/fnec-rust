// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-337 — an integer field that saturated or truncated is refused, by name
//! and line, on every front-end that reads text.
//!
//! The fixture is a 5 m dipole, 21 segments, 1 mm radius, 29.9 MHz. nec2c 1.3.1
//! (measured 2026-12-05) solves it at 79.004 + j41.448; fnec's linear Hallen
//! basis gives 79.403546 + j41.673567, inside the 0.5 % / 7 % band the dipole gates use for
//! this mesh. nec2c on the refused decks: `GM 1.5 1 …` exit 255, `GM … -2` exit
//! 255, `GM 1 -1 …` exit 252, `GW 1 -21` exit 252. It solves `GW -1`, wraps
//! `GW 5000000000` to tag 705032704, and prints `NE 0 -1` as a table with no rows;
//! fnec's tags are unsigned, so it refuses those, a stated difference.
use std::process::Command;

mod common;

/// nec2c 1.3.1 on nine times the pieces (27x with `EK 0`: 79.768 + j42.452). It was
/// 79.004 + j41.448, nec2c on the deck's own mesh, until the linear basis became the
/// default (FND-504): that basis is nearer nec2c's limit at 21 pieces than nec2c is.
const NEC2C_Z: (f64, f64) = (79.647, 42.268);

/// The wire and one more geometry card (`GM`), both before `GE`.
fn gm(card: &str) -> String {
    deck(&format!("{WIRE}\n{}", card.trim_end()), "")
}

fn deck(geometry: &str, tail: &str) -> String {
    format!("CE\n{geometry}\nGE 0\n{tail}EX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n")
}

/// `fnec --solver hallen` on `deck`: Ok(feedpoint Z) or Err(stderr).
fn fnec(deck: &str) -> Result<(f64, f64), String> {
    let dir = common::TempDir::new("intfield");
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

const WIRE: &str = "GW 1 21 0 0 -2.5 0 0 2.5 0.001";

#[test]
fn the_controls_solve_as_the_plain_dipole_and_approach_nec2c() {
    let plain = fnec(&deck(WIRE, "")).expect("the plain dipole solves");
    assert!(
        (plain.0 - NEC2C_Z.0).abs() <= 0.005 * NEC2C_Z.0
            && (plain.1 - NEC2C_Z.1).abs() <= 0.07 * NEC2C_Z.1,
        "{plain:?} vs nec2c {NEC2C_Z:?}"
    );
    // 4nec2's whole reals, tag 0 on a wire nothing refers to, an in-place move of
    // nothing and a bare GM all read as they did before the fix.
    for (what, d) in [
        ("whole reals", deck("GW 1. 21. 0 0 -2.5 0 0 2.5 0.001", "")),
        ("GM 0 0", gm("GM 0 0\n")),
        ("bare GM", gm("GM\n")),
        ("GM 0.0 …", gm("GM 0.0 0. 0 0 0 0 0 0 0\n")),
    ] {
        let z = fnec(&d).unwrap_or_else(|e| panic!("{what}: refused: {e}"));
        assert!(
            (z.0 - plain.0).abs() < 1e-9 && (z.1 - plain.1).abs() < 1e-9,
            "{what}: {z:?} vs {plain:?}"
        );
    }
}

#[test]
fn a_fraction_or_a_negative_or_an_out_of_range_integer_is_refused_by_name_and_line() {
    for (what, d, needle) in [
        (
            "GM ITGI fraction",
            gm("GM 1.5 1 0 0 0 1 0 0 1\n"),
            "line 3: GM field 1 = '1.5'",
        ),
        (
            "GM ITS negative",
            gm("GM 1 1 0 0 0 1 0 0 -2\n"),
            "line 3: GM field 9 = '-2'",
        ),
        (
            "GM NRPT negative",
            gm("GM 1 -1 0 0 0 1 0 0 1\n"),
            "line 3: GM field 2 = '-1'",
        ),
        (
            "GW tag negative",
            deck("GW -1 21 0 0 -2.5 0 0 2.5 0.001", ""),
            "line 2: GW field 1 = '-1'",
        ),
        (
            "GW tag past u32",
            deck("GW 5000000000 21 0 0 -2.5 0 0 2.5 0.001", ""),
            "line 2: GW field 1 = '5000000000'",
        ),
        (
            "GW tag past i32",
            deck("GW 3000000000 21 0 0 -2.5 0 0 2.5 0.001", ""),
            "line 2: GW field 1 = '3000000000'",
        ),
        (
            "GW segments negative",
            deck("GW 1 -21 0 0 -2.5 0 0 2.5 0.001", ""),
            "line 2: GW field 2 = '-21'",
        ),
        (
            "NE I2 negative",
            deck(WIRE, "NE 0 -1 1 1 0 0 0 1 1 1\n"),
            "line 4: NE field 2 = '-1'",
        ),
        (
            "NE I1 negative",
            deck(WIRE, "NE -1 1 1 1 0 0 0 1 1 1\n"),
            "line 4: NE field 1 = '-1'",
        ),
    ] {
        let err = fnec(&d).expect_err(what);
        assert!(err.contains(needle), "{what}: wanted {needle:?} in:\n{err}");
    }
}
