// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-534: wires drawn through each other, or onto the middle of a segment, are solved as
//! not connected, and every solver says so, once.

mod common;

use std::process::Command;

const RUN: &str = "GE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n";
const BAR: &str = "GW 1 21 -2.5 0 0 2.5 0 0 .001\n";

/// The feed impedance and the warnings and errors of a run.
fn run(name: &str, cards: &str, args: &[&str]) -> (Option<(f64, f64)>, Vec<String>) {
    let deck = common::TempDeck::new(name, &format!("CE\n{cards}{RUN}"));
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg(deck.path())
        .args(["--exec", "cpu", "--output-format", "json"])
        .args(args)
        .output()
        .expect("fnec runs");
    let z = out.status.success().then(|| {
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
        let r = v.get(0).unwrap_or(&v).clone();
        (r["z_re"].as_f64().unwrap(), r["z_im"].as_f64().unwrap())
    });
    let said = String::from_utf8_lossy(&out.stderr)
        .lines()
        .filter(|l| l.starts_with("warning") || l.starts_with("error"))
        .map(str::to_owned)
        .collect();
    (z, said)
}

#[test]
fn every_solver_says_once_that_touching_wires_are_not_connected() {
    let crossing = format!("{BAR}GW 2 11 0.1 -1.03 .001 0.8 1.31 .001 .001\n");
    let stem = format!("{BAR}GW 2 11 0.9 0 0 0.9 1.3 0 .001\n");
    let split = "GW 1 10 -2.5 0 0 -.119 0 0 .001\nGW 1 1 -.119 0 0 .119 0 0 .001\n\
                 GW 1 3 .119 0 0 .9 0 0 .001\nGW 1 7 .9 0 0 2.5 0 0 .001\n\
                 GW 2 11 .9 0 0 .9 1.3 0 .001\n";
    // `--solver sinusoidal` refuses decks with more than one straight wire.
    let solvers: [&[&str]; 3] = [&[], &["--hallen-basis", "pulse"], &["--solver", "mpie"]];
    for args in solvers {
        for (name, cards) in [("crossing", &crossing), ("stem", &stem)] {
            let (z, said) = run(&format!("fnd534_{name}.nec"), cards, args);
            assert!(z.is_some(), "{name} {args:?}: {said:?}");
            assert_eq!(said.len(), 1, "{name} {args:?}: {said:?}");
            assert!(said[0].contains("closer than their radii without a joint"));
            assert!(said[0].contains("solved as not connected there"));
        }
        // The way out it names: both wires end at that point.
        let (_, said) = run("fnd534_split.nec", split, args);
        assert!(!said.iter().any(|w| w.contains("FND-534")), "{said:?}");
    }
    // Joining them is not a detail: the stem moves the feed's reactance by tens of ohms.
    let (apart, _) = run("fnd534_apart.nec", &stem, &[]);
    let (joined, _) = run("fnd534_joined.nec", split, &[]);
    assert!((joined.unwrap().1 - apart.unwrap().1).abs() > 20.0);
    // An exact crossing keeps its refusal, and carries no second line.
    let exact = crossing.replace(" .001 0.8 1.31 .001 .001", " 0 0.8 1.31 0 .001");
    let (z, said) = run("fnd534_exact.nec", &exact, &[]);
    assert!(z.is_none() && said.len() == 1, "{said:?}");
    assert!(said[0].contains("intersecting-wire geometry"), "{said:?}");
}
