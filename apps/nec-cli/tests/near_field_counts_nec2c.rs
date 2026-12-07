// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-373 — an `NE`/`NH` count of 0, or a coordinate type NEC-2 does not define,
//! is refused by card, field and line.
//!
//! nec2c 1.3.1 (measured 2026-12-06, the 5 m dipole below, 29.9 MHz) prints the
//! near-field table's header and no rows for a count of 0 in any of I2–I4, on
//! either grid; fnec read 0 as 1 (`RP`'s rule, nec2c's for `RP` only) and printed
//! one point, or NX·NZ points with NY = 0. nec2c reads any non-zero I1 as
//! spherical (`NE 2`, `NE 7` print the `NE 1` table byte for byte); NEC-2 defines
//! 0 and 1, so another value is refused, as FND-241 refused `GE`'s and `GN`'s.
//! The one-point and eight-point decks print nec2c's rows at nec2c's locations.
use std::process::Command;

mod common;

fn deck(card: &str) -> String {
    format!(
        "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\n{card}\nEN\n"
    )
}

/// `fnec --solver hallen` on `deck`: Ok(the near-field rows' locations) or
/// Err(stderr).
fn fnec(deck: &str) -> Result<Vec<[f64; 3]>, String> {
    let dir = common::TempDir::new("nf-counts");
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
    let mut lines = stdout
        .lines()
        .skip_while(|l| !matches!(*l, "NEAR_FIELD" | "NEAR_H_FIELD"));
    // No section is no rows (a grid of no points prints none).
    if lines.next().is_none() {
        return Ok(Vec::new());
    }
    let n: usize = lines
        .next()
        .and_then(|l| l.strip_prefix("N_POINTS "))
        .and_then(|n| n.trim().parse().ok())
        .expect("N_POINTS");
    let rows: Vec<[f64; 3]> = lines
        .skip(1)
        .take_while(|l| !l.trim().is_empty())
        .map(|l| {
            let v: Vec<f64> = l
                .split_whitespace()
                .map(|t| t.parse().expect("number"))
                .collect();
            [v[0], v[1], v[2]]
        })
        .collect();
    assert_eq!(rows.len(), n, "N_POINTS against the rows");
    Ok(rows)
}

#[test]
fn a_zero_count_or_an_undefined_coordinate_type_is_refused_by_field_and_line() {
    // nec2c: header and 0 rows for every zero count; NE 2 / NE 7 = NE 1.
    for (card, needle) in [
        ("NE 0 0 1 1 1 0.5 0.25 0 0 0", "line 6: NE field 2 = '0'"),
        ("NE 0 1 0 1 1 0.5 0.25 0 0 0", "line 6: NE field 3 = '0'"),
        ("NE 0 1 1 0 1 0.5 0.25 0 0 0", "line 6: NE field 4 = '0'"),
        ("NE 0 0 0 0 1 0.5 0.25 0 0 0", "line 6: NE field 2 = '0'"),
        ("NE 0 2 0 1 1 0.5 0.25 0.1 0 0", "line 6: NE field 3 = '0'"),
        ("NE 1 0 2 2 3 10 40 1 20 15", "line 6: NE field 2 = '0'"),
        ("NH 0 0 1 1 1 0.5 0.25 0 0 0", "line 6: NH field 2 = '0'"),
        ("NE 2 2 2 2 3 10 40 1 20 15", "line 6: NE field 1 = '2'"),
        ("NE 7 2 2 2 3 10 40 1 20 15", "line 6: NE field 1 = '7'"),
        ("NH 2 2 2 2 3 10 40 1 20 15", "line 6: NH field 1 = '2'"),
    ] {
        let err = match fnec(&deck(card)) {
            Err(e) => e,
            Ok(rows) => panic!("{card}: printed {} rows, expected a refusal", rows.len()),
        };
        let line = err
            .lines()
            .find(|l| l.starts_with("error:"))
            .unwrap_or_else(|| panic!("{card}: no error line:\n{err}"));
        assert!(line.contains(needle), "{card}: {line}");
    }
}

#[test]
fn one_point_and_eight_points_print_nec2cs_rows_at_its_locations() {
    let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 5e-5);
    let one = fnec(&deck("NE 0 1 1 1 1 0.5 0.25 0 0 0")).expect("one point");
    assert_eq!(one.len(), 1);
    assert!(near(one[0], [1.0, 0.5, 0.25]), "{one:?}");
    // nec2c 1.3.1's eight locations for the spherical grid, in its order.
    let nec2c = [
        [1.8991, 0.3349, 2.2981],
        [2.5321, 0.4465, 3.0642],
        [1.6700, 0.9642, 2.2981],
        [2.2267, 1.2856, 3.0642],
        [2.4201, 0.4267, 1.7207],
        [3.2268, 0.5690, 2.2943],
        [2.1282, 1.2287, 1.7207],
        [2.8376, 1.6383, 2.2943],
    ];
    for card in ["NE 1 2 2 2 3 10 40 1 20 15", "NH 1 2 2 2 3 10 40 1 20 15"] {
        let rows = fnec(&deck(card)).unwrap_or_else(|e| panic!("{card}: {e}"));
        assert_eq!(rows.len(), 8, "{card}");
        for (got, want) in rows.iter().zip(nec2c) {
            assert!(near(*got, want), "{card}: {got:?} vs nec2c {want:?}");
        }
    }
}
