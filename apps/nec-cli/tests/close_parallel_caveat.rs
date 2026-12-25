// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// FND-274, FND-516, FND-532: what a run says about wires that are close. Opposite
// currents crowd in wires a few radii apart, which no solver here models, so every
// solver says it; the pulse matrix's sum over a segment misses a close wire or image,
// parallel or crossing, so the solvers that use it say that, and the default does not.

use std::process::Command;

mod common;

const RUN: &str = "EX 0 1 6 0 1 0\nFR 0 1 0 0 28.4 0\nEN\n";
const TOUCHING: &str = "GW 1 11 0 0 -2.64 0 0 2.64 .001\nGW 2 6 .002 0 0 .002 0 3.5 .001\nGE 0\n";
const LOW: &str = "GW 1 11 -2.5 0 .002 2.5 0 .002 .001\nGE 1\nGN 1\n";
const CROSSED: &str = "GW 1 11 -2.5 0 0 2.5 0 0 .001\nGW 2 10 0 -2.5 .003 0 2.5 .003 .001\nGE 0\n";

/// The warnings about close wires on stderr.
fn close_warnings(args: &[&str], cards: &str, name: &str) -> Vec<String> {
    let deck = common::TempDeck::new(name, &format!("{cards}{RUN}"));
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu"])
        .args(args)
        .arg(&deck)
        .output()
        .expect("run fnec");
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{err}");
    err.lines()
        .filter(|l| l.contains("FND-274") || l.contains("FND-532"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn each_solver_says_what_it_does_not_resolve_between_close_wires() {
    const LINEAR: &str = "re-run with `--hallen-basis linear`";
    const HALLEN: &str = "re-run with `--solver hallen`";
    let far = TOUCHING.replace(".002 0 0 .002", "2 0 0 2");
    // (deck, args, crowding lines, pulse lines, the way out the pulse lines name)
    type Row<'a> = (&'a str, &'a str, &'a [&'a str], usize, usize, &'a str);
    let rows: [Row; 12] = [
        ("touch", TOUCHING, &[], 1, 0, ""),
        ("touch", TOUCHING, &["--solver", "mpie"], 1, 0, ""),
        (
            "touch",
            TOUCHING,
            &["--hallen-basis", "pulse"],
            1,
            1,
            LINEAR,
        ),
        ("touch", TOUCHING, &["--solver", "sinusoidal"], 1, 1, HALLEN),
        ("low", LOW, &[], 1, 0, ""),
        ("low", LOW, &["--solver", "mpie"], 1, 0, ""),
        ("low", LOW, &["--hallen-basis", "pulse"], 1, 1, LINEAR),
        ("low", LOW, &["--solver", "sinusoidal"], 1, 1, HALLEN),
        ("crossed", CROSSED, &[], 0, 0, ""),
        ("crossed", CROSSED, &["--solver", "mpie"], 0, 0, ""),
        (
            "crossed",
            CROSSED,
            &["--hallen-basis", "pulse"],
            0,
            1,
            LINEAR,
        ),
        // The control: the same wire 2 m away.
        ("far", &far, &["--hallen-basis", "pulse"], 0, 0, ""),
    ];
    for (i, (name, cards, args, crowding, pulse, remedy)) in rows.into_iter().enumerate() {
        let said = close_warnings(args, cards, &format!("fnec-close-{i}.nec"));
        let (own, all): (Vec<_>, Vec<_>) = said.iter().partition(|l| l.contains("eight points"));
        assert_eq!(
            (all.len(), own.len()),
            (crowding, pulse),
            "{name} {args:?}: {said:?}"
        );
        assert!(all.iter().all(|l| l.contains("crowd")), "{said:?}");
        assert!(
            own.iter().all(|l| l.ends_with(remedy)),
            "{args:?}: {said:?}"
        );
    }
}
