// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// FND-586: the line beside the solver picker said the default solver was "not valid
// for T/Y junctions or closed loops" and the MPIE took "no loads", long after both did.
// Each claim of `solver_hint` is solved here, so a hint and its solver cannot part.

use nec_gui::solve::{solve_deck_str, solver_hint, SolverKind};

const HALLEN_HINT: &str = "Hallén's integral equation — the default; solves junctions, loops, \
    loads, networks and real ground";
const MPIE_HINT: &str = "mixed-potential EFIE — an independent second opinion; no TL or NT \
    cards, no wire touching the ground";

const T: &str = "GW 1 11 -5 0 10 0 0 10 0.001\nGW 2 11 0 0 10 5 0 10 0.001\n\
    GW 3 11 0 0 10 0 4 10 0.001\n";
const LOOP: &str = "GW 1 11 0 0 10 5.3 0 10 0.001\nGW 2 11 5.3 0 10 5.3 5.3 10 0.001\n\
    GW 3 11 5.3 5.3 10 0 5.3 10 0.001\nGW 4 11 0 5.3 10 0 0 10 0.001\n";
const STANDING: &str = "GW 1 11 0 0 0 0 0 5 0.001\n";
const FREE: &str = "GE 0\n";
const PERFECT: &str = "GE 1\nGN 1\n";
const REAL: &str = "GE 0\nGN 2 0 0 0 13 0.005\n";
const LOAD: &str = "LD 0 2 3 3 50 0 0\n";
const TL: &str = "TL 1 3 2 5 50 2 0 0 0 0\n";
const NT: &str = "NT 1 3 2 5 0.01 0 -0.01 0 0.01 0\n";

fn deck(wires: &str, ground: &str, cards: &str) -> String {
    format!("CM hint\nCE\n{wires}{ground}{cards}EX 0 1 6 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n")
}

fn solve(solver: SolverKind, deck: &str) -> (f64, f64) {
    let r = solve_deck_str(deck, solver).unwrap_or_else(|e| panic!("{solver}: {e}\n{deck}"));
    (r.z_re, r.z_im)
}

#[test]
fn the_solver_hints_say_what_the_solvers_do() {
    assert_eq!(solver_hint(SolverKind::Hallen), HALLEN_HINT);
    assert_eq!(solver_hint(SolverKind::Mpie), MPIE_HINT);
    assert!(
        include_str!("../src/main.rs").contains("solver_hint(self.state.solver)"),
        "the window shows the hint"
    );

    // Junctions, loops, loads and real ground: both solve, and agree within 2 Ω.
    for (name, wires, ground, cards) in [
        ("junction", T, FREE, ""),
        ("loop", LOOP, FREE, ""),
        ("loaded junction", T, FREE, LOAD),
        ("junction over real ground", T, REAL, ""),
    ] {
        let d = deck(wires, ground, cards);
        let (h, m) = (solve(SolverKind::Hallen, &d), solve(SolverKind::Mpie, &d));
        let off = (h.0 - m.0).hypot(h.1 - m.1);
        assert!(
            off < 2.0,
            "{name}: Hallén {h:?}, MPIE {m:?}, {off:.2} Ω apart"
        );
    }

    // What the MPIE's hint excludes: it refuses, and the default solver solves.
    for (name, refusal, d) in [
        ("TL", "TL", deck(T, FREE, TL)),
        ("NT", "NT", deck(T, FREE, NT)),
        ("ground contact", "ground", deck(STANDING, PERFECT, "")),
    ] {
        solve(SolverKind::Hallen, &d);
        let e = solve_deck_str(&d, SolverKind::Mpie).expect_err(name);
        assert!(e.contains(refusal), "{name}: {e}");
    }
}
