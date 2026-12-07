// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-370 — every geometry card's nine fields are read, as nec2c reads them:
//! I1 and I2 whole numbers, F1–F7 numbers, the tenth on unread. Before the fix a
//! position the card's arm does not use was never read, so `GS 0.5 0 1`,
//! `GE 0 0 1x` or `GX 0 0 1x` solved where nec2c 1.3.1 stops (exit 255, "'.' IN
//! INTEGER FIELD" / "'x' IN FLOAT FIELD", measured 2026-12-06).
//!
//! The table is keyed on `nec_model::card::GEOMETRY_CARDS` and takes each card's
//! deck from `FIELD_DISPOSITION`, so a card added to the set is probed here too.

use nec_model::card::{deck_with, perturbed_line, FIELD_DISPOSITION, GEOMETRY_CARDS};
use nec_parser::{parse, ParseError};

/// The (line, card, field) an error names, for the two field errors.
fn names(e: &ParseError) -> Option<(usize, &str, usize)> {
    match e {
        ParseError::BadField {
            line, card, field, ..
        }
        | ParseError::UnsupportedValue {
            line, card, field, ..
        } => Some((*line, card, *field)),
        _ => None,
    }
}

#[test]
fn a_fraction_in_i1_i2_or_text_in_f1_to_f7_is_refused_on_every_geometry_card() {
    let mut probed = 0;
    let mut failures = Vec::new();
    for card in GEOMETRY_CARDS {
        let row = FIELD_DISPOSITION
            .iter()
            .find(|r| r.card == card)
            .unwrap_or_else(|| panic!("{card} has no FIELD_DISPOSITION row"));
        assert!(
            parse(&deck_with(row, row.line)).is_ok(),
            "{card}: the baseline deck must parse"
        );
        for pos in 1..=9 {
            let value = if pos <= 2 { "0.5" } else { "1x" };
            let line = perturbed_line(row.line, pos, value);
            let deck = deck_with(row, &line);
            let lineno = deck.lines().position(|l| l == line).expect("the card") + 1;
            probed += 1;
            match parse(&deck) {
                Err(e) if names(&e) == Some((lineno, card, pos)) => {}
                Err(e) => failures.push(format!("{line}: refused, but not by field {pos}: {e}")),
                Ok(_) => failures.push(format!("{line}: parsed; nec2c stops on it")),
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(probed, 81, "nine cards, nine positions");
}

#[test]
fn the_tenth_field_of_a_geometry_card_stays_unread_as_nec2c_leaves_it() {
    for card in GEOMETRY_CARDS {
        let row = FIELD_DISPOSITION.iter().find(|r| r.card == card).unwrap();
        let line = perturbed_line(row.line, 10, "1x");
        if let Err(e) = parse(&deck_with(row, &line)) {
            panic!("{line}: {e}");
        }
    }
}

#[test]
fn trailing_text_on_a_geometry_card_is_refused_as_on_a_program_card() {
    for (deck, field) in [
        (
            "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGE 0 end of geometry\nEX 0 1 11 0 1 0\n\
             FR 0 1 0 0 29.9 0\nEN\n",
            ("GE", 2),
        ),
        (
            "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGS 0 0 1 scale\nGE 0\nEX 0 1 11 0 1 0\n\
             FR 0 1 0 0 29.9 0\nEN\n",
            ("GS", 4),
        ),
    ] {
        let Err(e) = parse(deck) else {
            panic!("trailing text must be refused:\n{deck}");
        };
        assert_eq!(names(&e), Some((3, field.0, field.1)), "{e}");
        assert!(e.to_string().contains("trailing text"), "{e}");
    }
}

#[test]
fn a_non_zero_ge_i2_is_ignored_with_a_warning_and_zero_is_silent() {
    let deck = |ge: &str| {
        format!(
            "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\n{ge}\nEX 0 1 11 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
        )
    };
    let plain = parse(&deck("GE 0")).expect("GE 0");
    for ge in ["GE 0 1", "GE 0 5", "GE 0 -1"] {
        let r = parse(&deck(ge)).unwrap_or_else(|e| panic!("{ge}: {e}"));
        assert_eq!(r.deck.cards, plain.deck.cards, "{ge}");
        assert!(
            r.warnings.iter().any(|w| matches!(
                w,
                ParseError::IgnoredField { line: 3, card, field: 2, why }
                    if card == "GE" && why.contains("crashes")
            )),
            "{ge}: {:?}",
            r.warnings
        );
    }
    let r = parse(&deck("GE 0 0")).expect("GE 0 0");
    assert_eq!(r.warnings, plain.warnings);
}
