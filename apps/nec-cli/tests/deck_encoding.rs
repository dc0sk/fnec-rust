// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-498: a deck that is not UTF-8 is refused naming the line and byte of
//! its first bad byte and how to convert it, with the same words from every
//! command that reads a deck: `fnec`, `fnec converge`, and `fnec match` (which
//! solves through the main command). A missing file keeps the operating
//! system's words.

// VERIFIES: FR-003

use std::path::Path;
use std::process::{Command, Output};

mod common;

use common::TempDir;

/// A CP-1252 `ü` (0xFC) on line 3, byte 5, file offset 16 of a CRLF deck.
const DECK: &[u8] = b"CM a\r\nCM b\r\nCM f\xfcr den Dipol\r\nCE\r\n\
GW 1 21 0 0 -5.282 0 0 5.282 0.001\r\nGE 0\r\nEX 0 1 11 0 1 0\r\nFR 0 1 0 0 14.2 0\r\nEN\r\n";

const TAIL: &str = "not UTF-8 text: line 3, byte 5 (0xFC, file offset 16); a deck must be \
UTF-8. If it was saved in a Windows code page, convert it, \
e.g. iconv -f CP1252 -t UTF-8 old.nec > new.nec";

fn fnec(args: &[&str], deck: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .arg(deck)
        .output()
        .expect("runs fnec")
}

/// Exit 1, nothing on stdout, and stderr's last line is `want`.
fn assert_refused(what: &str, out: &Output, want: &str) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{what}: {stderr}");
    assert!(out.stdout.is_empty(), "{what}: stdout {:?}", out.stdout);
    assert_eq!(
        stderr.trim_end().lines().last(),
        Some(want),
        "{what}: {stderr}"
    );
}

#[test]
fn every_deck_command_names_the_line_and_byte() {
    let dir = TempDir::new("deck-encoding-cp1252");
    let deck = dir.join("x.nec");
    std::fs::write(&deck, DECK).unwrap();
    let want = format!("error: cannot read '{}': {TAIL}", deck.display());
    for (what, args) in [
        ("fnec", &[][..]),
        ("fnec converge", &["converge"][..]),
        ("fnec match", &["match"][..]),
    ] {
        assert_refused(what, &fnec(args, &deck), &want);
    }
}

#[test]
fn a_missing_deck_keeps_the_operating_systems_words() {
    let dir = TempDir::new("deck-encoding-missing");
    let deck = dir.join("none.nec");
    let os = std::fs::read(&deck).expect_err("missing").to_string();
    let want = format!("error: cannot read '{}': {os}", deck.display());
    for (what, args) in [
        ("fnec", &[][..]),
        ("fnec converge", &["converge"][..]),
        ("fnec match", &["match"][..]),
    ] {
        assert_refused(what, &fnec(args, &deck), &want);
    }
}
