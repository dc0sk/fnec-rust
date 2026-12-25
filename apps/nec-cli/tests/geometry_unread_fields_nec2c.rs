// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-370 — a geometry card's fields its arm does not use are read and checked,
//! as nec2c reads them: I1/I2 whole numbers, F1–F7 numbers, the tenth on unread.
//!
//! The fixture is a 5 m dipole, 21 segments, 1 mm radius, 29.9 MHz: nec2c 1.3.1
//! (measured 2026-12-06, decks in the design's evidence) solves it at
//! 79.004 + j41.448, fnec's linear Hallén basis at 79.403546 + j41.673567. On each refused deck
//! below nec2c stops with exit 255 ("'.' IN INTEGER FIELD" or "'x' IN FLOAT
//! FIELD"); fnec solved every one of them to the baseline before the fix (the
//! `GA` deck was refused, but by the Hallén arc refusal, its field never read).
//! The controls solve in both tools to the baseline, and so does a tenth field,
//! which nec2c does not read.
use std::process::Command;

mod common;

/// nec2c 1.3.1 on nine times the pieces (27x with `EK 0`: 79.768 + j42.452). It was
/// 79.004 + j41.448, nec2c on the deck's own mesh, until the linear basis became the
/// default (FND-504): that basis is nearer nec2c's limit at 21 pieces than nec2c is.
const NEC2C_Z: (f64, f64) = (79.647, 42.268);
const WIRE: &str = "GW 1 21 0 0 -2.5 0 0 2.5 0.001";
const TAPER_WIRE: &str = "GW 1 21 0 0 -2.5 0 0 2.5 0";

/// The geometry lines (from line 2), then GE (unless the geometry has one), the
/// feed and the frequency.
fn deck(geometry: &[&str]) -> String {
    let ge = if geometry.iter().any(|l| l.starts_with("GE")) {
        ""
    } else {
        "GE 0\n"
    };
    format!(
        "CE\n{}\n{ge}EX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n",
        geometry.join("\n")
    )
}

/// `fnec --solver hallen` on `deck`: Ok(feedpoint Z) or Err(stderr).
fn fnec(deck: &str) -> Result<(f64, f64), String> {
    let dir = common::TempDir::new("geomfield");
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

#[test]
fn a_geometry_field_nec2c_stops_on_is_refused_by_card_field_and_line() {
    for (geometry, needle) in [
        (vec![WIRE, "GS 0.5 0 1"], "line 3: GS field 1 = '0.5'"),
        (vec![WIRE, "GS 0 1.5 1"], "line 3: GS field 2 = '1.5'"),
        (vec![WIRE, "GS 0 0 1 0.5x"], "line 3: GS field 4 = '0.5x'"),
        (
            vec![TAPER_WIRE, "GC 0.5 0 1 .001 .001"],
            "line 3: GC field 1 = '0.5'",
        ),
        (
            vec![TAPER_WIRE, "GC 0 0.5 1 .001 .001"],
            "line 3: GC field 2 = '0.5'",
        ),
        (
            vec![TAPER_WIRE, "GC 0 0 1 .001 .001 1x"],
            "line 3: GC field 6 = '1x'",
        ),
        (vec![WIRE, "GE 0 0.5"], "line 3: GE field 2 = '0.5'"),
        (vec![WIRE, "GE 0 0 1x"], "line 3: GE field 3 = '1x'"),
        (vec![WIRE, "GR 0 1 0 0.5x"], "line 3: GR field 4 = '0.5x'"),
        (vec![WIRE, "GX 0 0 1x"], "line 3: GX field 3 = '1x'"),
        // Field 7 named, so the Hallén arc refusal cannot pass this case.
        (
            vec![WIRE, "GA 2 5 1 0 90 0.001 1x"],
            "line 3: GA field 7 = '1x'",
        ),
    ] {
        let d = deck(&geometry);
        let err = fnec(&d).map_or_else(|e| e, |z| panic!("{d}\nsolved to {z:?}"));
        let line = err
            .lines()
            .find(|l| l.starts_with("error:"))
            .unwrap_or_else(|| panic!("no error line:\n{err}"));
        assert!(line.contains(needle), "{needle}: {line}");
    }
}

#[test]
fn the_controls_and_a_tenth_field_solve_to_the_baseline() {
    let plain = fnec(&deck(&[WIRE])).expect("the plain dipole solves");
    assert!(
        (plain.0 - NEC2C_Z.0).abs() <= 0.005 * NEC2C_Z.0
            && (plain.1 - NEC2C_Z.1).abs() <= 0.07 * NEC2C_Z.1,
        "{plain:?} vs nec2c {NEC2C_Z:?}"
    );
    for geometry in [
        vec![WIRE, "GS 5 7 1"],
        vec![WIRE, "GS 0 0 1 7"],
        vec![TAPER_WIRE, "GC 3 4 1 .001 .001"],
        vec![TAPER_WIRE, "GC 0 0 1 .001 .001 7"],
        vec![WIRE, "GR 0 1 0 7"],
        vec![WIRE, "GX 0 0 5"],
        vec![WIRE, "GE 0 0 7"],
        // The tenth field on: nec2c does not read it, and neither does fnec.
        vec!["GW 1 21 0 0 -2.5 0 0 2.5 0.001 1x"],
        vec![WIRE, "GM 0 0 0 0 0 0 0 0 0 1x"],
        vec![WIRE, "GS 0 0 1 0 0 0 0 0 0 abc"],
    ] {
        let d = deck(&geometry);
        let z = fnec(&d).unwrap_or_else(|e| panic!("{d}\nwas refused: {e}"));
        assert!(
            (z.0 - plain.0).abs() <= 1e-6 * plain.0 && (z.1 - plain.1).abs() <= 1e-6 * plain.0,
            "{geometry:?}: {z:?} vs {plain:?}"
        );
    }
}
