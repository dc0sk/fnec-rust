// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-363 — the `route=` field of the `diag:` line names the solve that ran.
//!
//! `diag:` printed `route=paths` for every deck the section graph solved (a loop,
//! a T, a radius step) as for one the conductor-path basis solved, so no output of
//! the CLI said which of the two it was, and the parity sweep compared a field that
//! could not tell them apart. The label is now `graph` for the section graph.
//! `paths` stays true on the route itself (the device and the sinusoidal fallback
//! decline both), so only the label moves.
//!
//! Measured at f6f5514, the decks of `FND-363`'s design (14.2 MHz, 1 mm wire unless
//! the deck says otherwise), before → after:
//!
//! | deck | solve that runs | before | after |
//! |---|---|---|---|
//! | straight dipole | plain | plain | plain |
//! | L bend | path basis | paths | paths |
//! | 3 mm → 6 mm radius step | section graph | paths | graph |
//! | T | section graph | paths | graph |
//! | one-tag square loop | section graph | paths | graph |

use std::process::Command;

mod common;

const STRAIGHT: &str =
    "CE\nGW 1 11 -2.5 0 0 2.5 0 0 .001\nGE 0\nEX 0 1 3 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
const L_BEND: &str = "CE\nGW 1 5 -2.5 0 0 2.5 0 0 .001\nGW 2 5 2.5 0 0 2.5 0 3 .001\nGE 0\n\
                      EX 0 1 3 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
const STEP: &str = "CE\nGW 1 5 -2.5 0 0 0 0 0 .003\nGW 2 5 0 0 0 2.5 0 0 .006\nGE 0\n\
                    EX 0 1 3 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
const TEE: &str = "CE\nGW 1 6 -2.5 0 0 0 0 0 .001\nGW 2 6 0 0 0 2.5 0 0 .001\n\
                   GW 3 5 0 0 0 0 0 3 .001\nGE 0\nEX 0 1 3 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
const LOOP: &str = "CE\nGW 1 5 0 0 0 5 0 0 .001\nGW 1 5 5 0 0 5 0 5 .001\n\
                    GW 1 5 5 0 5 0 0 5 .001\nGW 1 5 0 0 5 0 0 0 .001\nGE 0\n\
                    EX 0 1 3 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
/// A folded monopole on `GN 1`: its doubled image problem is a section graph, so
/// the contact route and the graph route are both true.
const FOLDED_MONOPOLE: &str = "CE\nGW 1 21 0 0 0 0 0 5 .001\nGW 2 5 0 0 5 1 0 5 .001\n\
                               GW 3 21 1 0 5 1 0 0 .001\nGE 1\nGN 1\nEX 0 1 1 0 1 0\n\
                               FR 0 1 0 0 7.1 0\nEN\n";
/// An inverted-V: a bend on the path basis, no graph.
const INVERTED_V: &str = "CE\nGW 1 11 0 0 10 -3.5 0 6.5 .001\nGW 2 11 0 0 10 3.5 0 6.5 .001\n\
                          GE 0\nEX 0 1 1 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
/// A straight uniform conductor split across two cards: a plain solve.
const SPLIT: &str = "CE\nGW 1 10 0 0 -2.5 0 0 0 0.003\nGW 2 11 0 0 0 0 0 2.5 0.003\nGE 0\n\
                     EX 0 2 1 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";

/// stderr of a successful run.
fn run(deck: &str, args: &[&str]) -> Result<String, String> {
    let dir = common::TempDir::new("route-label");
    let path = dir.join("deck.nec");
    std::fs::write(&path, deck).expect("write deck");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .arg(&path)
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if out.status.success() {
        Ok(stderr)
    } else {
        Err(stderr)
    }
}

fn route(deck: &str, args: &[&str]) -> String {
    let stderr = run(deck, args).unwrap_or_else(|e| panic!("{args:?} refused:\n{deck}\n{e}"));
    common::diag_field(&stderr, "route")
        .unwrap_or_else(|| panic!("no route= on the diag line:\n{stderr}"))
        .to_string()
}

/// The five decks of the design, and what each solve is called.
#[test]
fn the_route_label_names_the_solve_that_ran() {
    for (name, deck, want) in [
        ("straight dipole", STRAIGHT, "plain"),
        ("straight uniform split across two cards", SPLIT, "plain"),
        ("L bend", L_BEND, "paths"),
        ("inverted-V", INVERTED_V, "paths"),
        ("radius step", STEP, "graph"),
        ("T", TEE, "graph"),
        ("one-tag square loop", LOOP, "graph"),
    ] {
        assert_eq!(route(deck, &["--solver", "hallen"]), want, "{name}");
    }
    // The doubled image problem of a deck on PEC ground is the graph; the contact
    // flag says the ground was the reason.
    let stderr = run(FOLDED_MONOPOLE, &["--solver", "hallen"]).expect("solves");
    assert_eq!(
        common::diag_field(&stderr, "route"),
        Some("graph"),
        "{stderr}"
    );
    assert_eq!(
        common::diag_field(&stderr, "contact"),
        Some("yes"),
        "{stderr}"
    );
}

/// Controls: the labels that are not the Hallén route's own keep their value.
#[test]
fn the_other_solvers_keep_their_labels() {
    assert_eq!(route(LOOP, &["--solver", "mpie"]), "mpie");
    assert_eq!(route(STEP, &["--solver", "mpie"]), "mpie");
    // The sinusoidal solve runs on the plain basis only and refuses every other
    // route (FND-203), so `plain` is the one label it can print on a solve that
    // runs; a graph deck is refused, never labelled.
    assert_eq!(route(STRAIGHT, &["--solver", "sinusoidal"]), "plain");
    for (name, deck) in [("T", TEE), ("loop", LOOP), ("step", STEP), ("L", L_BEND)] {
        let e = run(deck, &["--solver", "sinusoidal"])
            .expect_err(&format!("sinusoidal must refuse the {name}"));
        assert!(e.contains("FND-203"), "{name}: {e}");
    }
}

/// `converge` prints the label per mesh, text and JSON: a loop is `graph` at every
/// mesh, an L bend `paths`, a straight dipole `plain`.
#[test]
fn converge_names_the_route_each_mesh_took() {
    let ask = |deck: &str| -> (Vec<String>, Vec<String>) {
        let dir = common::TempDir::new("route-label-converge");
        let path = dir.join("deck.nec");
        std::fs::write(&path, deck).expect("write deck");
        let text = Command::new(env!("CARGO_BIN_EXE_fnec"))
            .args(["converge", "--factors", "1,3,9"])
            .arg(&path)
            .output()
            .expect("run fnec");
        assert!(
            text.status.success(),
            "{}",
            String::from_utf8_lossy(&text.stderr)
        );
        let stdout = String::from_utf8_lossy(&text.stdout).into_owned();
        let in_text: Vec<String> = stdout
            .lines()
            .filter(|l| l.starts_with("MESH "))
            .map(|l| {
                let f: Vec<&str> = l.split_whitespace().collect();
                assert_eq!(f[8], "ROUTE", "{l}");
                f[9].to_string()
            })
            .collect();
        let json = Command::new(env!("CARGO_BIN_EXE_fnec"))
            .args(["converge", "--factors", "1,3,9", "--output-format", "json"])
            .arg(&path)
            .output()
            .expect("run fnec");
        let v: serde_json::Value =
            serde_json::from_slice(&json.stdout).expect("converge --output-format json is JSON");
        let mut in_json = Vec::new();
        collect_routes(&v, &mut in_json);
        (in_text, in_json)
    };
    for (name, deck, want) in [
        ("loop", LOOP, "graph"),
        ("L bend", L_BEND, "paths"),
        ("straight", STRAIGHT, "plain"),
    ] {
        let (text, json) = ask(deck);
        assert_eq!(text, vec![want; 3], "{name}: text");
        assert_eq!(json, vec![want; 3], "{name}: json");
    }
}

/// Every string under a `route` key, in document order.
fn collect_routes(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::Object(m) => {
            for (k, x) in m {
                if k == "route" {
                    if let Some(s) = x.as_str() {
                        out.push(s.to_string());
                        continue;
                    }
                }
                collect_routes(x, out);
            }
        }
        serde_json::Value::Array(a) => a.iter().for_each(|x| collect_routes(x, out)),
        _ => {}
    }
}
