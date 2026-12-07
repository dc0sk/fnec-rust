// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-376 — a field that is not a number is refused on every card, by card,
//! field and line, and that is a documented difference from nec2c, not a defect.
//!
//! nec2c 1.3.1 (measured 2026-12-06, its own `DATA CARD` echo) does not read
//! such a field as 0: a token that **starts** with a character that is not a
//! digit or a sign is skipped, and the field takes the next number on the line,
//! so every later field moves one place left. `EX 0 1 11 x 2 3` becomes
//! `EX 0 1 11 2 3.0`, an impedance print normalised to 3 Ω; `LD 4 x 1 11 11 50 0`
//! becomes `LD 4 1 11 11 50.0` and applies the load. A token that starts
//! numeric and then carries a stray character (`11x`, `1d-3`) stops it (exit
//! 255). fnec refuses each, so one stray token never becomes a different card.
//!
//! These pin a decision: they passed before this change too (the geometry rows
//! since FND-370). What would turn them red is nec2c's skip.
use std::process::Command;

mod common;

const GW: &str = "GW 1 21 0 0 -2.5 0 0 2.5 0.001";
const EX: &str = "EX 0 1 11 0 1 0";
const FR: &str = "FR 0 1 0 0 29.9 0";

/// The baseline dipole with `gw`, `ge`, `ex`, `fr` and `en` in their lines (2 to
/// 5, then `extra` as line 6 when given, then `en`).
fn deck(gw: &str, ge: &str, ex: &str, fr: &str, extra: &str, en: &str) -> String {
    let extra = if extra.is_empty() {
        String::new()
    } else {
        format!("{extra}\n")
    };
    format!("CE\n{gw}\n{ge}\n{ex}\n{fr}\n{extra}{en}\n")
}

/// `fnec --solver hallen` on `deck`: Err(stderr) when refused.
fn fnec(deck: &str) -> Result<(), String> {
    let dir = common::TempDir::new("nondigit");
    let path = dir.join("deck.nec");
    std::fs::write(&path, deck).expect("write deck");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--solver", "hallen"])
        .arg(&path)
        .output()
        .expect("run fnec");
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

#[test]
fn a_field_that_is_not_a_number_is_refused_where_nec2c_shifts_the_card() {
    let plain = deck(GW, "GE 0", EX, FR, "", "EN");
    fnec(&plain).unwrap_or_else(|e| panic!("the plain dipole is refused: {e}"));
    // (deck, the refusal's prefix, nec2c 1.3.1's reading of the card)
    for (d, needle, nec2c) in [
        (
            deck(GW, "GE 0", EX, FR, "PQ x", "EN"),
            "line 6: PQ field 1",
            "PQ 0 0 0 0",
        ),
        (
            deck(GW, "GE 0", EX, FR, "", "EN x"),
            "line 6: EN field 1",
            "EN, exit 0",
        ),
        (
            deck(GW, "GE 0", EX, FR, "KH 0 0 0 0 abc", "EN"),
            "line 6: KH field 5",
            "KH F1 = 0 (and a different answer: 0.318 - j2.29e9)",
        ),
        (
            deck(GW, "GE 0", "EX 0 1 11 x 1 0", FR, "", "EN"),
            "line 4: EX field 4",
            "EX 0 1 11 1 0.0: I4 = 1, F1 = 0",
        ),
        (
            deck(GW, "GE 0", "EX 0 1 11 x 2 3", FR, "", "EN"),
            "line 4: EX field 4",
            "EX 0 1 11 2 3.0: I4 = 2, F1 = 3",
        ),
        (
            deck(GW, "GE 0", "EX 0 1 x 11 0 1 0", FR, "", "EN"),
            "line 4: EX field 3",
            "EX 0 1 11 0 1.0, the baseline",
        ),
        (
            deck(GW, "GE 0", EX, "FR 0 x 1 0 0 29.9 0", "", "EN"),
            "line 5: FR field 2",
            "FR 0 1 0 0 29.9, the baseline",
        ),
        (
            deck(GW, "GE 0", EX, "FR 0 1 0 0 x 29.9 0", "", "EN"),
            "line 5: FR field 5",
            "F1 = 29.9, the baseline",
        ),
        (
            deck(GW, "GE 0", EX, "FR 0 1 0 0 x29.9 0", "", "EN"),
            "line 5: FR field 5",
            "F1 = 29.9: the leading letter skipped inside the token",
        ),
        (
            deck(GW, "GE 0", EX, "FR 0 1 0 0 29.9 0 MHz", "", "EN"),
            "line 5: FR field 7",
            "the baseline",
        ),
        (
            deck(GW, "GE 0", EX, FR, "LD 4 x 1 11 11 50 0", "EN"),
            "line 6: LD field 2",
            "LD 4 1 11 11 50.0, the load applied: 129.00 + j41.448",
        ),
        (
            deck(GW, "GE 0", EX, FR, "XQ 'text", "EN"),
            "line 6: XQ field 1",
            "exit 0",
        ),
        (
            deck("GW x 1 21 0 0 -2.5 0 0 2.5 0.001", "GE 0", EX, FR, "", "EN"),
            "line 2: GW field 1",
            "the baseline",
        ),
        (
            deck("GW 1 21 x 0 0 -2.5 0 0 2.5 0.001", "GE 0", EX, FR, "", "EN"),
            "line 2: GW field 3",
            "the baseline",
        ),
        (
            deck(&format!("{GW}\nGS x 0 1"), "GE 0", EX, FR, "", "EN"),
            "line 3: GS field 1",
            "I1 = 0, I2 = 1, F1 = 0: SEGMENT DATA ERROR, exit 255",
        ),
        (
            deck(GW, "GE x", EX, FR, "", "EN"),
            "line 3: GE field 1",
            "the baseline",
        ),
    ] {
        let err = match fnec(&d) {
            Err(e) => e,
            Ok(()) => panic!("solved; nec2c reads it as {nec2c}:\n{d}"),
        };
        let line = err
            .lines()
            .find(|l| l.starts_with("error:"))
            .unwrap_or_else(|| panic!("no error line:\n{err}"));
        assert!(line.contains(needle), "{needle} (nec2c: {nec2c}): {line}");
    }
}
