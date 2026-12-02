// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-327: nec2c's `iflow` — a group of `LD`, `EX` or `TL`/`NT` cards that a
//! card of another family interrupts is discarded when the family's next card
//! arrives. fnec kept every card.
//!
//! nec2c 1.3.1 `main.c` frees the earlier arrays when an LD (`iflow != 3`, line
//! 416), an EX (`iflow != 5`, 521) or a TL/NT (`iflow != 6`, 618) card arrives
//! after any card but its own family's, PT's or PQ's. The 10 m dipole of 21
//! segments at 14 MHz (radius 1 mm; a second one 1 m away for the pairs), every
//! figure measured with nec2c 1.3.1 on these exact decks:
//!
//! | deck (after `GE 0` / `FR`)                    | nec2c                         | unfixed fnec |
//! |-----------------------------------------------|-------------------------------|--------------|
//! | `LD 5 / EX / LD 17`                           | 83.549 − j58.430 (LD 17 only) | 101.57       |
//! | `LD 5 / GD / LD 17` (+ `EX`)                  | 83.549 − j58.430              | 101.57       |
//! | `EX 1 / LD / EX 2` (pair)                     | tag 2 alone: 41.089 − j99.902 | both rows    |
//! | `EX 1 / FR / EX 2` (pair)                     | tag 2 alone: 41.025 − j99.892 | both rows    |
//! | `TL 50 / EX / TL 300` (pair)                  | 64.423 + j37.746 (TL 300)     | 41.5 − j33.3 |
//! | `LD 5 / PT / LD 17` (+ `EX`), control         | 102.72 − j61.140 (both)       | the same     |
//! | `LD 50 / LD 50` adjacent, same segment, control | 164.35 − j55.751 (summed)   | the same     |
//! | `LD 50 / EX / LD 50` same segment             | 114.35 − j55.751 (one load)   | 163.69       |
//!
//! The bands are inherited from `two_sources_one_segment_nec2c.rs` (Z within
//! 2 / 8 Ω, power within 3 %), not tuned; each case also asserts what the unfixed
//! reading would give, far outside the band.

mod common;

use std::process::{Command, Output};

const ONE: &str = "GW 1 21 0 0 -5 0 0 5 0.001\nGE 0\n";
const PAIR: &str = "GW 1 21 0 0 -5 0 0 5 0.001\nGW 2 21 1 0 -5 1 0 5 0.001\nGE 0\n";
const RP: &str = "RP 0 1 1 1000 90 0 0 0\n";
const EX1: &str = "EX 0 1 11 0 1 0\n";
const EX2: &str = "EX 0 2 11 0 1 0\n";
const LD5: &str = "LD 0 1 5 5 50 0 0\n";
const LD17: &str = "LD 0 1 17 17 50 0 0\n";
const LD11: &str = "LD 0 1 11 11 50 0 0\n";
const TL50: &str = "TL 1 11 2 11 50 0 0 0 0 0\n";
const TL300: &str = "TL 1 11 2 11 300 0 0 0 0 0\n";

fn run(name: &str, geom: &str, cards: &str, args: &[&str]) -> Output {
    let deck = common::TempDeck::new(
        &format!("fnd327_{name}_{}.nec", std::process::id()),
        &format!("CM {name}\nCE\n{geom}FR 0 1 0 0 14 0\n{cards}{RP}EN\n"),
    );
    Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu"])
        .args(args)
        .arg(&*deck)
        .output()
        .expect("run fnec")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn ok(name: &str, o: &Output) -> String {
    assert!(o.status.success(), "{name}: fnec failed:\n{}", stderr(o));
    stdout(o)
}

/// A text section's numeric rows, up to the blank line.
fn section(report: &str, name: &str) -> Vec<Vec<f64>> {
    let start = report
        .find(&format!("\n{name}\n"))
        .unwrap_or_else(|| panic!("no {name} section in:\n{report}"));
    report[start + name.len() + 2..]
        .lines()
        .take_while(|l| !l.is_empty())
        .filter(|l| l.split_whitespace().all(|c| c.parse::<f64>().is_ok()))
        .map(|l| l.split_whitespace().map(|c| c.parse().unwrap()).collect())
        .collect()
}

/// The FEEDPOINTS rows: `[tag, seg, V re, V im, I re, I im, Z re, Z im]`.
fn feedpoints(name: &str, o: &Output) -> Vec<Vec<f64>> {
    section(&ok(name, o), "FEEDPOINTS")
}

fn near(r: &[f64], z: (f64, f64), what: &str) {
    assert!(
        (r[6] - z.0).abs() < 2.0 && (r[7] - z.1).abs() < 8.0,
        "{what}: Z {} {:+} against nec2c {z:?}",
        r[6],
        r[7]
    );
}

fn warned(o: &Output, words: &[&str]) {
    let err = stderr(o);
    for w in words {
        assert!(err.contains(w), "stderr lacks {w:?}:\n{err}");
    }
}

fn silent(o: &Output) {
    let err = stderr(o);
    assert!(!err.contains("restarts the"), "unexpected restart:\n{err}");
}

/// A load group split by a source: nec2c keeps LD 17 alone (R 83.5), fnec kept
/// both loads (R 101.6, exit 0, nothing said but a count).
#[test]
fn a_load_split_by_an_ex_is_the_later_load_alone() {
    let out = run("ld_ex_ld", ONE, &format!("{LD5}{EX1}{LD17}"), &[]);
    let rows = feedpoints("ld_ex_ld", &out);
    assert_eq!(rows.len(), 1);
    near(&rows[0], (83.549, -58.430), "LD 5 / EX / LD 17");
    assert!(rows[0][6] < 95.0, "R {} is the unfixed 101.57", rows[0][6]);
    warned(&out, &["line 8:", "restarts the LD group", "line 6"]);
}

/// The same with a card that fnec ignores (GD): nec2c still resets the group,
/// and fnec said only "GD ignored".
#[test]
fn a_load_split_by_an_ignored_card_is_the_later_load_alone() {
    let out = run(
        "ld_gd_ld",
        ONE,
        &format!("{LD5}GD 0 0 0 0 0 0\n{LD17}{EX1}"),
        &[],
    );
    let rows = feedpoints("ld_gd_ld", &out);
    near(&rows[0], (83.549, -58.430), "LD 5 / GD / LD 17");
    assert!(rows[0][6] < 95.0, "R {}", rows[0][6]);
    warned(&out, &["restarts the LD group", "GD"]);
}

/// Two dipoles, `EX 1 / LD / EX 2`: nec2c drives tag 2 alone. One FEEDPOINTS row,
/// one INPUT PARAMETERS row, the INPUT POWER of one source, and the echo still
/// lists every card.
#[test]
fn a_source_split_by_a_load_is_the_later_source_alone() {
    let cards = format!("{EX1}LD 0 2 1 1 10 0 0\n{EX2}");
    let out = run("ex_ld_ex", PAIR, &cards, &[]);
    let rows = feedpoints("ex_ld_ex", &out);
    assert_eq!(rows.len(), 1, "tag 2 alone");
    assert_eq!(rows[0][0], 2.0);
    near(&rows[0], (41.089, -99.902), "EX 1 / LD / EX 2");
    warned(&out, &["line 9:", "restarts the EX group", "line 7"]);

    let out = run("ex_ld_ex_2d", PAIR, &cards, &["--output-format", "nec2d"]);
    let nec2d = ok("ex_ld_ex_2d", &out);
    let p: f64 = nec2d
        .lines()
        .find(|l| l.contains("INPUT POWER   ="))
        .and_then(|l| l.split('=').nth(1))
        .map(|v| v.trim().trim_end_matches("WATTS").trim().parse().unwrap())
        .unwrap_or_else(|| panic!("no INPUT POWER line:\n{nec2d}"));
    assert!(
        ((p - 1.7607e-3) / 1.7607e-3).abs() < 0.03,
        "INPUT POWER {p} against nec2c 1.7607e-3 (unfixed 6.7e-3)"
    );
    for card in [
        "EX   0     1    11",
        "LD   0     2     1",
        "EX   0     2    11",
    ] {
        assert!(nec2d.contains(card), "the echo lacks {card:?}:\n{nec2d}");
    }
}

/// `EX 1 / FR / EX 2`: FR resets `iflow` too.
#[test]
fn a_source_split_by_fr_is_the_later_source_alone() {
    let out = run(
        "ex_fr_ex",
        PAIR,
        &format!("{EX1}FR 0 1 0 0 14 0\n{EX2}"),
        &[],
    );
    let rows = feedpoints("ex_fr_ex", &out);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][0], 2.0);
    near(&rows[0], (41.025, -99.892), "EX 1 / FR / EX 2");
}

/// `TL 50 / EX / TL 300`: nec2c has the 300 Ω line alone; fnec had both in
/// parallel (R 41.5, X −33).
#[test]
fn a_line_split_by_an_ex_is_the_later_line_alone() {
    let out = run("tl_ex_tl", PAIR, &format!("{TL50}{EX1}{TL300}"), &[]);
    let rows = feedpoints("tl_ex_tl", &out);
    assert_eq!(rows.len(), 1);
    near(&rows[0], (64.423, 37.746), "TL 50 / EX / TL 300");
    assert!(rows[0][6] > 55.0, "R {} is the unfixed 41.5", rows[0][6]);
    warned(&out, &["restarts the TL/NT group"]);
}

/// The same segment loaded twice around a source: nec2c has one 50 Ω load.
#[test]
fn the_same_segment_loaded_around_a_source_is_loaded_once() {
    let out = run("same_seg", ONE, &format!("{LD11}{EX1}{LD11}"), &[]);
    let rows = feedpoints("same_seg", &out);
    near(&rows[0], (114.35, -55.751), "LD 50 / EX / LD 50");
    assert!(rows[0][6] < 140.0, "R {} is the unfixed 163.7", rows[0][6]);
}

/// Negative controls: what nec2c keeps, fnec keeps, silently.
#[test]
fn adjacent_and_neutral_cards_keep_the_group() {
    // PT between two loads: nec2c's iflow is untouched (both kept).
    let out = run(
        "ld_pt_ld",
        ONE,
        &format!("{LD5}PT 0 1 1 21\n{LD17}{EX1}"),
        &[],
    );
    near(
        &feedpoints("ld_pt_ld", &out)[0],
        (102.72, -61.140),
        "LD / PT / LD",
    );
    silent(&out);

    // Loads together, then the source.
    let out = run("ld_ld_ex", ONE, &format!("{LD5}{LD17}{EX1}"), &[]);
    near(
        &feedpoints("ld_ld_ex", &out)[0],
        (102.72, -61.140),
        "LD / LD / EX",
    );
    silent(&out);

    // The same segment twice, adjacent: the loads add.
    let out = run("ld_ld_same", ONE, &format!("{LD11}{LD11}{EX1}"), &[]);
    near(
        &feedpoints("ld_ld_same", &out)[0],
        (164.35, -55.751),
        "LD 50 / LD 50",
    );
    silent(&out);
}

/// FND-329 and FND-327 together: an indented `EX` is a comment, so the loads are
/// adjacent and both stay (nec2c 102.72 − j61.140, not 83.5).
#[test]
fn an_indented_card_does_not_split_a_group() {
    let out = run("indented", ONE, &format!("{LD5} {EX1}{LD17}{EX1}"), &[]);
    near(
        &feedpoints("indented", &out)[0],
        (102.72, -61.140),
        "LD / indented EX / LD / EX",
    );
    assert!(!stderr(&out).contains("restarts the"), "{}", stderr(&out));
}

/// FND-328 and FND-327 together: nec2c frees the group, then stores the later
/// card at 1 V; the dropped one is gone whatever its voltage.
#[test]
fn a_zero_volt_source_split_by_fr_is_the_later_source_at_one_volt() {
    let out = run(
        "zero_volts",
        PAIR,
        "EX 0 1 11 0 0 0\nFR 0 1 0 0 14 0\nEX 0 2 11 0 0 0\n",
        &[],
    );
    let rows = feedpoints("zero_volts", &out);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0][0], rows[0][2]), (2.0, 1.0));
    near(
        &rows[0],
        (41.025, -99.892),
        "zero-volt EX / FR / zero-volt EX",
    );
}
