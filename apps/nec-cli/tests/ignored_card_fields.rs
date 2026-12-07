// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-345 — a card fnec ignores, and `EN`, are read like every other program
//! card: a field NEC could not read refuses the deck at the parse, so the text,
//! JSON and NEC-2D outputs refuse it with the same sentence, line and card
//! included. nec2c 1.3.1 (2026-12-05) stops with exit 255 ("NON-NUMERICAL
//! CHARACTER '.' IN INTEGER FIELD") on each fractional case below; on `EN 0.5` it
//! stops after it has printed the result. It solves `PQ x` and a trailing
//! comment, skipping a token that starts with a letter and reading the next
//! number in its place (not a 0; FND-376); typed cards are already stricter than
//! nec2c there, and fnec refuses these for the same reason.
use std::process::Command;

mod common;

const DIPOLE: &str = "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGE 0\nEX 0 1 11 0 1 0\n\
                      FR 0 1 0 0 29.9 0\n";

/// `fnec` on `deck` in `format`: (exit success, stderr).
fn run(deck: &str, format: &str) -> (bool, String) {
    let dir = common::TempDir::new("ignored_fields");
    let path = dir.join("deck.nec");
    std::fs::write(&path, deck).expect("write deck");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--solver", "hallen", "--output-format", format])
        .arg(&path)
        .output()
        .expect("run fnec");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The `error:` line of a refusal.
fn error_line(stderr: &str) -> String {
    stderr
        .lines()
        .find(|l| l.starts_with("error:"))
        .unwrap_or_else(|| panic!("no error line in:\n{stderr}"))
        .to_string()
}

#[test]
fn an_unreadable_field_on_an_ignored_card_is_refused_the_same_in_every_output() {
    for (card, field) in [
        ("KH 0.5", "KH field 1 = '0.5'"),
        ("PQ 0.5", "PQ field 1 = '0.5'"),
        ("WG 1.5", "WG field 1 = '1.5'"),
        ("CP 1.5 1 2 1", "CP field 1 = '1.5'"),
        ("CP 99999999999 1 2 1", "CP field 1 = '99999999999'"),
        ("PL 1.5", "PL field 1 = '1.5'"),
        ("EK 0.5", "EK field 1 = '0.5'"),
        ("GD 0.5", "GD field 1 = '0.5'"),
        ("XQ 0.5", "XQ field 1 = '0.5'"),
        ("XQ 'a comment", "XQ field 1 = ''a'"),
    ] {
        let deck = format!("{DIPOLE}{card}\nEN\n");
        let mut sentences = Vec::new();
        for format in ["text", "json", "nec2d"] {
            let (ok, stderr) = run(&deck, format);
            assert!(!ok, "{card} ({format}) solved:\n{stderr}");
            let e = error_line(&stderr);
            assert!(
                e.contains("line 6:") && e.contains(field),
                "{card} ({format}): {e}"
            );
            sentences.push(e);
        }
        assert!(
            sentences.windows(2).all(|w| w[0] == w[1]),
            "{card}: {sentences:?}"
        );
    }
    // EN is a parsed card that ends the deck; its field is read all the same.
    let (ok, stderr) = run(&format!("{DIPOLE}EN 0.5\n"), "text");
    assert!(!ok, "EN 0.5 solved:\n{stderr}");
    assert!(
        error_line(&stderr).contains("line 6: EN field 1 = '0.5'"),
        "{stderr}"
    );
}

#[test]
fn the_controls_still_solve_with_the_ignored_warning() {
    for card in ["KH 0 0 0 0 0.5", "PQ -1 0 0 0", "PL 3 1 0 4", "XQ", "EK"] {
        let (ok, stderr) = run(&format!("{DIPOLE}{card}\nEN\n"), "text");
        assert!(ok, "{card}:\n{stderr}");
        assert!(stderr.contains("ignored"), "{card}:\n{stderr}");
    }
}
