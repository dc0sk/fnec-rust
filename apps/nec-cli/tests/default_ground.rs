// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-338 — a finite `GN 0` / `GN 2` that names no medium (F1 = F2 = 0).
//!
//! nec2c 1.3.1 (2026-12-05) prints NAN in every column for it, so there is no
//! number to gate the default on; what it does give is the explicit card, which
//! this file anchors. Vertical dipole z = 2.5..7.5 m, 21 segments, 1 mm, 29.9 MHz:
//! `GN 0 0 0 0 13 0.005` is 76.421 + j41.272 in nec2c, 77.04 + j42.12 on nine times
//! the pieces, and 76.80369 + j41.524722 in fnec's linear Hallen basis (inside the 0.5 % / 7 % band the dipole gates use at this mesh).
//! The bare card must (a) say that it took average ground, (b) solve to exactly the
//! explicit card's digits, and (c) print the medium it solved with in the NEC-2D
//! report, which printed ε_r 0.000 and σ 0 over a 13 / 0.005 solve.
use std::process::{Command, Output};

mod common;

/// nec2c on nine times the pieces; it was 76.421 + j41.272, on the deck's own mesh,
/// until the linear basis became the default (FND-504).
const NEC2C_EXPLICIT: (f64, f64) = (77.04, 42.12);

fn deck(gn: &str) -> String {
    format!(
        "CE\nGW 1 21 0 0 2.5 0 0 7.5 0.001\nGE 0\n{gn}\nEX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\n\
         RP 0 3 1 1000 0 0 30 0\nEN\n"
    )
}

fn fnec(deck: &str, args: &[&str]) -> Output {
    let dir = common::TempDir::new("default_ground");
    let path = dir.join("deck.nec");
    std::fs::write(&path, deck).expect("write deck");
    Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--solver", "hallen"])
        .args(args)
        .arg(&path)
        .output()
        .expect("run fnec")
}

fn z(out: &Output) -> (f64, f64) {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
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
    (row[6], row[7])
}

const WARNING: &str = "names no medium (F1 = F2 = 0)";

#[test]
fn a_bare_finite_ground_warns_and_solves_as_average_ground() {
    let explicit = fnec(&deck("GN 0 0 0 0 13 0.005"), &[]);
    let zx = z(&explicit);
    assert!(
        (zx.0 - NEC2C_EXPLICIT.0).abs() <= 0.005 * NEC2C_EXPLICIT.0
            && (zx.1 - NEC2C_EXPLICIT.1).abs() <= 0.07 * NEC2C_EXPLICIT.1,
        "{zx:?} vs nec2c {NEC2C_EXPLICIT:?}"
    );
    assert!(!String::from_utf8_lossy(&explicit.stderr).contains(WARNING));
    for gn in ["GN 0", "GN 2", "GN 0 0 0 0 0 0", "GN 2 0 0 0 0 0"] {
        let bare = fnec(&deck(gn), &[]);
        assert_eq!(z(&bare), zx, "{gn}: the default moved a number");
        let stderr = String::from_utf8_lossy(&bare.stderr);
        assert_eq!(stderr.matches(WARNING).count(), 1, "{gn}:\n{stderr}");
        assert!(
            stderr.contains("relative permittivity 13, conductivity 0.005"),
            "{gn}:\n{stderr}"
        );
    }
}

#[test]
fn a_card_that_names_its_medium_or_has_none_to_name_is_silent() {
    for gn in [
        "GN 0 0 0 0 13 0.005",
        // σ = 0 is a real lossless ground, ε_r = 0 a real one too: neither is a default.
        "GN 0 0 0 0 13 0",
        "GN 0 0 0 0 0 0.005",
        "GN 1",
        "GN -1",
    ] {
        let out = fnec(&deck(gn), &[]);
        z(&out);
        assert!(
            !String::from_utf8_lossy(&out.stderr).contains(WARNING),
            "{gn}"
        );
    }
    let none = fnec(&deck("").replace("\n\n", "\n"), &[]);
    z(&none);
}

#[test]
fn the_nec2d_report_prints_the_medium_the_solve_used() {
    let lines = |gn: &str| -> Vec<String> {
        let out = fnec(&deck(gn), &["--output-format", "nec2d"]);
        assert!(
            out.status.success(),
            "{gn}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| {
                l.contains("RELATIVE DIELECTRIC CONST")
                    || l.contains("CONDUCTIVITY")
                    || l.contains("COMPLEX DIELECTRIC CONSTANT")
            })
            .map(str::to_string)
            .collect()
    };
    let explicit = lines("GN 0 0 0 0 13 0.005");
    assert_eq!(explicit.len(), 3, "{explicit:?}");
    assert!(explicit[0].contains("13.000"), "{explicit:?}");
    for gn in ["GN 0", "GN 0 0 0 0 0 0"] {
        assert_eq!(lines(gn), explicit, "{gn}");
    }
}
