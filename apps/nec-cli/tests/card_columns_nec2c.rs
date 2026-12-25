// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-500: a card's mnemonic is columns 1–2, as NEC-2 reads it. nec2c 1.3.1 and
//! 4nec2's V5.9.3 kernel (`nec2dxs1K5.exe` under Wine, CP 1252), measured
//! 2026-12-17 on the 5 m, 11-segment, 1 mm dipole at 30 MHz below (without the
//! `XQ`, added here because the NEC-2D output needs it): the deck with `GW1 …`,
//! `GE0`, `EX0 …`, `FR0 …` gives output identical to the spaced deck, and
//! `CMno blank here` is a comment whose COMMENTS line reads `no blank here`. fnec
//! read the first blank- or comma-delimited token as the mnemonic and refused
//! both decks as unknown cards (`GW1`, `CMno`).

mod common;

use std::process::{Command, Output};

const SPACED: &str = "CM x\nCE\nGW 1 11 0 0 -2.5 0 0 2.5 0.001\nGE 0\n\
                      EX 0 1 6 0 1 0\nFR 0 1 0 0 30 0\nXQ\nEN\n";
const GLUED: &str = "CM x\nCE\nGW1 11 0 0 -2.5 0 0 2.5 0.001\nGE0\n\
                     EX0 1 6 0 1 0\nFR0 1 0 0 30 0\nXQ\nEN\n";

/// fnec's kernel arguments (`kernel.rs`'s `KERNEL_ARGS`), or `--exec cpu` alone.
fn run(name: &str, text: &str, kernel: bool) -> Output {
    let deck = common::TempDeck::new(&format!("fnd500_{name}.nec"), text);
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
    cmd.args(["--exec", "cpu"]);
    if kernel {
        cmd.args(["--output-format", "nec2d", "--deck-bytes"]);
    }
    let out = cmd.arg(&*deck).output().expect("run fnec");
    assert!(
        out.status.success(),
        "{name}: fnec failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

/// The report with its timing lines dropped, which no two runs need share
/// (`common::is_timing_line`, FND-508).
fn report(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !common::is_timing_line(l))
        .map(|l| format!("{l}\n"))
        .collect()
}

/// The all-glued deck solves to the spaced deck's report, byte for byte, in the
/// default report and as 4nec2's kernel.
#[test]
fn a_glued_deck_reports_as_the_spaced_one_as_nec2c() {
    for kernel in [false, true] {
        let spaced = run("spaced", SPACED, kernel);
        let glued = run("glued", GLUED, kernel);
        let (s, g) = (report(&spaced), report(&glued));
        assert!(
            s.contains("ANTENNA INPUT PARAMETERS") || s.contains("FEEDPOINTS"),
            "kernel {kernel}: an empty report:\n{s}"
        );
        assert_eq!(s, g, "kernel {kernel}");
        assert_eq!(
            String::from_utf8_lossy(&spaced.stderr),
            String::from_utf8_lossy(&glued.stderr),
            "kernel {kernel}"
        );
    }
}

/// As 4nec2's kernel, `CMno blank here` is a COMMENTS line reading `no blank
/// here`, as both references print it.
#[test]
fn a_comment_with_no_blank_is_in_the_comments_block_as_nec2c() {
    let text = SPACED.replacen("CM x", "CMno blank here", 1);
    let out = run("cm_glued", &text, true);
    let report = String::from_utf8_lossy(&out.stdout);
    let block: Vec<&str> = report
        .lines()
        .skip_while(|l| !l.contains("- - - - COMMENTS - - - -"))
        .skip(1)
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take_while(|l| !l.contains("STRUCTURE SPECIFICATION"))
        .collect();
    assert_eq!(block, ["no blank here"], "{report}");
}

/// FND-508: the shared timing filter drops the two clock lines of a NEC-2D report
/// and nothing else — the `MATRIX TIMING` header and a line that merely mentions
/// seconds stay, so two reports that differ there still differ.
#[test]
fn the_timing_filter_drops_the_two_clock_lines_and_nothing_else() {
    let run = |fill: &str, run: &str, header: &str| -> Vec<String> {
        format!(
            "{header}\n\n                        FILL=    {fill} SEC.,  FACTOR=    0.000 SEC.\n \
             RUN TIME =     {run}\n 2 SEC. DELAY\n"
        )
        .lines()
        .filter(|l| !common::is_timing_line(l))
        .map(str::to_string)
        .collect()
    };
    let header = "                               - - - MATRIX TIMING - - -";
    assert_eq!(run("0.002", "0.010", header), run("0.004", "0.020", header));
    assert_ne!(
        run("0.002", "0.010", header),
        run("0.002", "0.010", " - - - OTHER - - -")
    );
    assert_eq!(
        run("0.002", "0.010", header).len(),
        3,
        "{:?}",
        run("0.002", "0.010", header)
    );
}
