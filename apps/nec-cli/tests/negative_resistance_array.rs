// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-330: a phased array's absorbing port is not a negative-resistance defect.
//!
//! "A passive antenna cannot have `Re Z < 0`" is a statement about the NET power
//! a passive N-port accepts, `Σ ½Re(V·I*) ≥ 0`. One port's active impedance,
//! `V_k/I_k`, carries the mutual coupling to the others and may be negative: that
//! port absorbs power another delivers. fnec warned on the row all the same,
//! calling a correct answer "physically impossible"; nec2c 1.3.1 prints the row
//! and its power budget closes.
//!
//! Anchors, measured with nec2c 1.3.1 on `fixtures/fnd330/phased-pair.nec` (two
//! 5 m dipoles, 21 segments, 1.25 m apart, 29.9 MHz, drives 1∠0 and 1∠−135°):
//!
//! | | feed 1 | feed 2 |
//! |-|--------|--------|
//! | Z (Ω) | 23.181 + j36.818 | **−6.3977 + j53.763** |
//! | power (W) | +6.1230e-3 | **−1.0912e-3** |
//!
//! INPUT POWER 5.0318e-3 W = RADIATED. At 29.5 MHz (the swept deck's first
//! point) feed 2 is −0.4185 + j30.848 and every one of the five points has
//! `Re Z₂ < 0`. The negative control, `fixtures/fnd330/loophole.nec`, is the
//! corpus U that solves wrong plus a 1 µV dipole 500 m away: nec2c gives
//! feed 1 = +2.354 − j461.67 Ω and INPUT POWER +5.52e-6 W, fnec's Hallén −2.117 Ω
//! and −5.35e-6 W — a second source must not silence the tripwire.
//!
//! The bands are inherited from `two_sources_one_segment_nec2c.rs` (R within
//! 2 Ω, X within 8 Ω), not tuned.

mod common;

use std::process::{Command, Output};

const PAIR: &str = include_str!("fixtures/fnd330/phased-pair.nec");
const LOOPHOLE: &str = include_str!("fixtures/fnd330/loophole.nec");

fn run(name: &str, deck: &str, args: &[&str]) -> Output {
    let f = common::TempDeck::new(&format!("fnd330_{name}_{}.nec", std::process::id()), deck);
    Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu"])
        .args(args)
        .arg(&*f)
        .output()
        .expect("run fnec")
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// The FEEDPOINTS rows of the first frequency point:
/// `(tag, v_re, v_im, i_re, i_im, z_re, z_im)`.
fn feed_rows(o: &Output) -> Vec<[f64; 7]> {
    assert!(o.status.success(), "fnec failed:\n{}", stderr(o));
    let out = String::from_utf8_lossy(&o.stdout);
    out.lines()
        .skip_while(|l| *l != "FEEDPOINTS")
        .skip(2)
        .take_while(|l| !l.is_empty())
        .map(|l| {
            let c: Vec<f64> = l.split_whitespace().map(|c| c.parse().unwrap()).collect();
            [c[0], c[2], c[3], c[4], c[5], c[6], c[7]]
        })
        .collect()
}

fn net_power(rows: &[[f64; 7]]) -> f64 {
    rows.iter().map(|r| 0.5 * (r[1] * r[3] + r[2] * r[4])).sum()
}

fn quiet(err: &str) {
    assert!(
        !err.contains("negative resistance")
            && !err.contains("negative feedpoint resistance")
            && !err.contains("negative power"),
        "a passive phased array earned the negative-resistance caveat:\n{err}"
    );
}

fn near_nec2c(row: &[f64; 7], r: f64, x: f64) {
    assert!(
        (row[5] - r).abs() < 2.0 && (row[6] - x).abs() < 8.0,
        "feed 2 {} + j{} is not nec2c's {r} + j{x}",
        row[5],
        row[6]
    );
}

/// Both bases: the absorbing port's row is negative, as nec2c prints it, and no
/// caveat is raised. Fails on the unfixed per-row rule (stderr "has negative
/// resistance"); the Z assertion proves the value is right, not merely the line
/// gone.
#[test]
fn a_phased_pairs_absorbing_port_earns_no_caveat() {
    for solver in ["hallen", "mpie"] {
        let o = run("pair", PAIR, &["--solver", solver]);
        let err = stderr(&o);
        quiet(&err);
        let rows = feed_rows(&o);
        assert_eq!(rows.len(), 2, "{solver}");
        assert!(
            rows[1][5] < 0.0,
            "{solver}: feed 2 must be the absorbing port"
        );
        near_nec2c(&rows[1], -6.3977, 53.763);
        assert!(
            (rows[0][5] - 23.181).abs() < 2.0 && (rows[0][6] - 36.818).abs() < 8.0,
            "{solver}: feed 1 {} + j{}",
            rows[0][5],
            rows[0][6]
        );
        assert!(net_power(&rows) > 0.0, "{solver}: the array accepts power");
    }
}

/// Order independence: the absorbing port's `EX` first, so no site decides on "the
/// first row".
#[test]
fn the_order_of_the_sources_does_not_matter() {
    let swapped = PAIR.replace(
        "EX 0 1 11 0 1 0\nEX 0 2 11 0 -0.7071 -0.7071",
        "EX 0 2 11 0 -0.7071 -0.7071\nEX 0 1 11 0 1 0",
    );
    assert_ne!(swapped, PAIR, "the swap must change the deck");
    let o = run("swapped", &swapped, &[]);
    quiet(&stderr(&o));
    let rows = feed_rows(&o);
    let absorbing = rows.iter().find(|r| r[0] == 2.0).expect("tag 2 row");
    assert!(absorbing[5] < 0.0, "{absorbing:?}");
    near_nec2c(absorbing, -6.3977, 53.763);
}

/// The same deck over five points, 29.5–30.3 MHz: nec2c has `Re Z₂ < 0` at all
/// five; the aggregate "N of 5 sweep points report negative feedpoint
/// resistance" must not appear.
#[test]
fn a_swept_phased_pair_reports_no_aggregate() {
    let swept = PAIR.replace("FR 0 1 0 0 29.9 0", "FR 0 5 0 0 29.5 0.2");
    for solver in ["hallen", "mpie"] {
        let o = run("sweep", &swept, &["--solver", solver]);
        assert!(o.status.success(), "{}", stderr(&o));
        quiet(&stderr(&o));
    }
}

/// The control that separates net power from "suppress on two sources": a 1 µV
/// source 500 m away leaves the coarse L's wrong solve intact (net power −8.54e-5 W;
/// nec2c reads feed 1 at +297.4 Ω), and the caveat must still fire — once, as one line.
#[test]
fn a_second_source_does_not_silence_a_wrong_solve() {
    let o = run("loophole", LOOPHOLE, &["--hallen-basis", "pulse"]);
    let err = stderr(&o);
    let rows = feed_rows(&o);
    assert!(
        rows[0][5] < 0.0,
        "fixture: feed 1 must be negative: {rows:?}"
    );
    assert!(
        net_power(&rows) < 0.0,
        "fixture: net power must be negative"
    );
    let lines: Vec<&str> = err
        .lines()
        .filter(|l| l.contains("together deliver negative power"))
        .collect();
    assert_eq!(lines.len(), 1, "one line for the point:\n{err}");
    assert!(
        lines[0].contains("tag 1 segment 2 has negative resistance"),
        "{}",
        lines[0]
    );
    assert!(
        lines[0].contains("junction"),
        "keeps the cause: {}",
        lines[0]
    );
    // Swept, it is one aggregate line, still.
    let swept = LOOPHOLE.replace("FR 0 1 0 0 14.2 0", "FR 0 3 0 0 14.2 0.1");
    let o = run("loophole_sweep", &swept, &["--hallen-basis", "pulse"]);
    let err = stderr(&o);
    assert_eq!(
        err.lines()
            .filter(|l| l.contains("sweep points report negative feedpoint resistance"))
            .count(),
        1,
        "{err}"
    );
}
