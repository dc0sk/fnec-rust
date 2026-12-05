// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-361 — the slant caveat does not exempt a wire for touching the ground.
//!
//! `slanted_over_ground_warning` skipped every segment of a TAG that has a segment
//! on the ground, so it read the tag: a tilted wire sharing a grounded wire's tag
//! lost its caveat, and a grounded sloper written as two cards on two tags got one
//! that the same sloper on one tag did not. The exemption's reason was also false
//! where the caveat can fire: the caveat is reachable only in the fallback, which
//! drops the bend rows and the corner term that would couple a grounded wire to its
//! image. Measured (14.2 MHz, 1 mm, `GN 1`, the sloper (0,0,0) → (4,0,4) fed at its
//! middle segment, nec2c 1.3.1 with an `XQ` card), with and without a U stub 20 m
//! away whose middle segment is one segment long, which sends the layout back to
//! one term per path:
//!
//! | segments | no stub (layout holds) | with the stub (fallback) | nec2c |
//! |---|---|---|---|
//! | 11 | 49.587 + j112.259 | 65.531 + j165.303 | 49.043 + j113.89 |
//! | 33 | 49.829 + j113.946 | 66.061 + j167.144 | 49.585 + j114.59 |
//! | 99 | 49.936 + j114.689 | 66.306 + j167.968 | 49.831 + j114.98 |
//!
//! The control, a grounded VERTICAL monopole of the same length with the same stub,
//! moves 0.01 % (49.988 + j78.589 against 49.995 + j78.621; nec2c 49.982 +
//! j78.816): the fallback costs a grounded sloper 33 % in R and 46 % in X and a
//! vertical wire nothing, which is why the exemption was wrong and the caveat's
//! 15°–75° band is right.

use std::process::Command;

mod common;

const MPIE: &[&str] = &["--solver", "mpie"];
const HALLEN: &[&str] = &["--solver", "hallen"];

/// A U whose middle is one segment long, 20 m from the antenna: the one-segment run
/// that sends the whole layout back to one term per path.
const STUB: &str = "GW 9 3 20 0 5 20 0 5.5 .001\nGW 10 1 20 0 5.5 20.5 0 5.5 .001\n\
                    GW 11 3 20.5 0 5.5 20.5 0 5 .001\n";

#[derive(Debug)]
struct Run {
    z: (f64, f64),
    stderr: String,
}

fn fnec(deck: &str, args: &[&str]) -> Result<Run, String> {
    let dir = common::TempDir::new("slant-grounded");
    let path = dir.join("deck.nec");
    std::fs::write(&path, deck).expect("write deck");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .arg(&path)
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.status.success() {
        return Err(stderr);
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let row: Vec<f64> = stdout
        .lines()
        .skip_while(|l| *l != "FEEDPOINTS")
        .nth(2)
        .expect("feedpoint row")
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    Ok(Run {
        z: (row[6], row[7]),
        stderr,
    })
}

fn solve(deck: &str, args: &[&str]) -> Run {
    fnec(deck, args).unwrap_or_else(|e| panic!("{deck}\nwas refused: {e}"))
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// The slant caveat's line, if the run printed one.
fn slant_line(stderr: &str) -> Option<&str> {
    stderr
        .lines()
        .find(|l| l.starts_with("warning:") && l.contains("slanted"))
}

/// The deck's warnings with the numbers that name a tag or segment made equal.
fn warnings(stderr: &str) -> Vec<String> {
    stderr
        .lines()
        .filter(|l| l.starts_with("warning:"))
        .map(ToString::to_string)
        .collect()
}

// ---------------------------------------------------------------------------
// The decks.
// ---------------------------------------------------------------------------

/// A grounded vertical (tag 1) and a 45° wire clear of the ground on `b`; the
/// stub is the fallback trigger. `ex` is the feed `tag segment` on the vertical.
fn vertical_and_clear(a: u32, b: u32) -> String {
    format!(
        "CE\nGW {a} 11 0 0 0 0 0 5 0.001\nGW {b} 11 3 0 3 6 0 6 0.001\n{STUB}\
         GE 1\nGN 1\nEX 0 {a} 1 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n"
    )
}

/// A grounded 45° sloper as two cards (6 + 6 segments) on tags `a`, `b`.
fn sloper_two_cards(a: u32, b: u32) -> String {
    format!(
        "CE\nGW {a} 6 0 0 0 2 0 2 0.001\nGW {b} 6 2 0 2 4 0 4 0.001\n{STUB}\
         GE 1\nGN 1\nEX 0 {a} 1 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n"
    )
}

fn sloper_one_card() -> String {
    format!(
        "CE\nGW 1 12 0 0 0 4 0 4 0.001\n{STUB}GE 1\nGN 1\nEX 0 1 1 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n"
    )
}

/// The sloper (0,0,0) → (4,0,4) in `n` segments, fed at its middle segment, with
/// or without the stub.
fn sloper(n: u32, stub: bool) -> String {
    format!(
        "CE\nGW 1 {n} 0 0 0 4 0 4 0.001\n{}GE 1\nGN 1\nEX 0 1 {} 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n",
        if stub { STUB } else { "" },
        n / 2 + 1
    )
}

// ---------------------------------------------------------------------------
// Red without the fix.
// ---------------------------------------------------------------------------

/// A tilted wire clear of the ground is cautioned whichever tag it carries. Before:
/// tag 2 printed the caveat, tag 1 (the grounded vertical's own) did not — the same
/// geometry, the same answer, two different sets of warnings.
#[test]
fn a_clear_slanted_wire_is_cautioned_whatever_its_tag() {
    let reference = solve(&vertical_and_clear(1, 2), HALLEN);
    assert!(
        slant_line(&reference.stderr).is_some(),
        "the control deck must earn the caveat: {}",
        reference.stderr
    );
    for (name, deck) in [
        ("tags 1,1", vertical_and_clear(1, 1)),
        ("tags 0,0", vertical_and_clear(0, 0)),
    ] {
        let r = solve(&deck, HALLEN);
        assert!(
            dist(r.z, reference.z) < 1e-6,
            "{name}: {:?} vs {:?}",
            r.z,
            reference.z
        );
        assert_eq!(warnings(&r.stderr), warnings(&reference.stderr), "{name}");
    }
}

/// A grounded sloper is cautioned whatever its cards' tags, and on one card. Before:
/// tags 1,1 and one card printed no slant line, tags 1,2 printed one — for the same
/// conductor and the same answer (29.382 + j73.944, nec2c 27.126 + j61.335).
#[test]
fn a_grounded_sloper_is_cautioned_whatever_its_tags_and_cards() {
    let reference = solve(&sloper_two_cards(1, 2), HALLEN);
    assert!(
        slant_line(&reference.stderr).is_some(),
        "{}",
        reference.stderr
    );
    for (name, deck) in [
        ("tags 1,1", sloper_two_cards(1, 1)),
        ("tags 0,0", sloper_two_cards(0, 0)),
        ("one card", sloper_one_card()),
    ] {
        let r = solve(&deck, HALLEN);
        assert!(
            dist(r.z, reference.z) < 1e-6,
            "{name}: {:?} vs {:?}",
            r.z,
            reference.z
        );
        assert_eq!(warnings(&r.stderr), warnings(&reference.stderr), "{name}");
        assert!(
            slant_line(&r.stderr).is_some(),
            "{name}: no slant caveat\n{}",
            r.stderr
        );
    }
}

/// The fallback costs a grounded sloper what the caveat says, so it is the caveat's
/// own case and not an exception to it: 66.306 + j167.968 against nec2c's
/// 49.831 + j114.98 (nec2c 1.3.1, 99 segments, fed at segment 50; the stub does not
/// move nec2c's value). The test asserts the caveat AND that the value is more than
/// 20 % off, so the day the fallback is repaired it demands the caveat's removal
/// instead of letting an inert warning stand.
#[test]
fn a_grounded_sloper_in_the_fallback_is_cautioned_and_is_wrong() {
    let nec2c = (49.831, 114.98);
    let r = solve(&sloper(99, true), HALLEN);
    let line = slant_line(&r.stderr).unwrap_or_else(|| {
        panic!(
            "a grounded sloper in the fallback must be cautioned:\n{}",
            r.stderr
        )
    });
    assert!(line.contains("45°") && line.contains("FND-361"), "{line}");
    assert!(
        (r.z.0 - nec2c.0) / nec2c.0 > 0.20 && (r.z.1 - nec2c.1) / nec2c.1 > 0.20,
        "{:?} is within 20 % of nec2c {nec2c:?}: the fallback was repaired, so the caveat \
         for a grounded sloper (FND-361) must go with it",
        r.z
    );
}

/// Control: the same sloper without the stub keeps its layout, is within 1 % of
/// nec2c (49.936 + j114.689 against 49.831 + j114.98), and is silent about the tilt.
#[test]
fn a_grounded_sloper_that_keeps_its_layout_is_silent_and_right() {
    let nec2c = (49.831, 114.98);
    let r = solve(&sloper(99, false), HALLEN);
    assert!(slant_line(&r.stderr).is_none(), "{}", r.stderr);
    assert!(
        (r.z.0 - nec2c.0).abs() < 0.01 * nec2c.0 && (r.z.1 - nec2c.1).abs() < 0.01 * nec2c.1,
        "{:?} vs nec2c {nec2c:?}",
        r.z
    );
}

/// Control: a grounded VERTICAL monopole with the same stub is outside the tilt band
/// and is not cautioned, and the fallback moves it 0.01 % — the contrast that makes
/// the sloper's 33 % the caveat's subject.
#[test]
fn a_grounded_vertical_with_the_stub_is_not_cautioned() {
    let with = format!(
        "CE\nGW 1 21 0 0 0 0 0 5.6568 0.001\n{STUB}GE 1\nGN 1\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n"
    );
    let without =
        "CE\nGW 1 21 0 0 0 0 0 5.6568 0.001\nGE 1\nGN 1\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let a = solve(&with, HALLEN);
    let b = solve(without, HALLEN);
    assert!(slant_line(&a.stderr).is_none(), "{}", a.stderr);
    assert!(
        dist(a.z, b.z) < 2e-3 * b.z.0.hypot(b.z.1),
        "{:?} vs {:?}",
        a.z,
        b.z
    );
}

/// The grounded sloper's caveat does not offer `--solver mpie`: the MPIE refuses a
/// wire that touches the ground plane, and a remedy that is refused is no remedy
/// (FND-276). Its own refusal is the evidence.
#[test]
fn a_grounded_slopers_caveat_does_not_offer_the_mpie_it_would_be_refused() {
    let deck = sloper_two_cards(1, 2);
    let r = solve(&deck, HALLEN);
    let line = slant_line(&r.stderr).expect("cautioned");
    assert!(!line.contains("mpie"), "{line}");
    let e = fnec(&deck, MPIE).expect_err("the MPIE refuses a wire on the ground plane");
    assert!(
        e.contains("above the ground plane") || e.contains("ground"),
        "{e}"
    );
}
