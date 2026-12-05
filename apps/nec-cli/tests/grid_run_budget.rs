//! FND-332: the grid cap is about what a run holds, not only about one card.
//!
//! * The cards of one deck are summed at the shared gate: each of the decks
//!   below is inside the per-card cap and was accepted before the sum.
//! * A NEC-2D report is built whole, so its rows (grid points x frequencies) are
//!   capped before the solve.
//!
//! Both are refusals before any solve: exit 1, nothing on stdout, no `diag:`.

mod common;

use std::process::Command;

fn run(deck_text: &str, args: &[&str]) -> (Option<i32>, String, String) {
    let dir = common::TempDir::new("gridbudget");
    let deck = dir.join("d.nec");
    std::fs::write(&deck, deck_text).expect("write deck");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .arg(&deck)
        .output()
        .expect("run fnec");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

const HEAD: &str = "CE\nGW 1 21 0 0 -5 0 0 5 0.001\nGE\nEX 0 1 11 0 1.0 0.0\n";

#[test]
fn two_maximal_grid_cards_are_refused_in_total() {
    let deck = format!(
        "{HEAD}FR 0 1 0 0 14.2 0\nRP 0 1000 1000 1000 0 0 0.18 0.36\nRP 0 1000 1000 1000 0 0 0.18 0.36\nEN\n"
    );
    let (code, stdout, stderr) = run(&deck, &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stdout.is_empty(), "a refused deck printed output");
    assert!(
        stderr.contains("2000000") && stderr.contains("the limit is"),
        "the refusal must name the total and the limit:\n{stderr}"
    );
    assert!(!stderr.contains("diag:"), "{stderr}");
}

#[test]
fn a_nec2d_report_over_the_row_cap_is_refused_before_solving() {
    // 100 x 100 points at 101 frequencies: 1 010 000 rows, each card inside
    // every per-card cap.
    let deck = format!("{HEAD}FR 0 101 0 0 14 0.1\nRP 0 100 100 1000 0 0 1 3.6\nEN\n");
    let (code, stdout, stderr) = run(&deck, &["--output-format", "nec2d"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stdout.is_empty(),
        "a refused NEC-2D run printed a partial report"
    );
    assert!(
        stderr.contains("1010000") && stderr.contains("--output-format nec2d"),
        "{stderr}"
    );
    assert!(!stderr.contains("diag:"), "{stderr}");
}

/// The control, in the same binary: the same grid at 99 frequencies is 990 000
/// rows and is not refused for its size, and the same 101-frequency deck is not
/// refused for the NEC-2D row cap in text format.
#[test]
fn the_row_cap_is_nec2d_only_and_exact() {
    let under = format!("{HEAD}FR 0 99 0 0 14 0.1\nRP 0 100 100 1000 0 0 1 3.6\nEN\n");
    let (code, stdout, stderr) = run(&under, &["--exec", "cpu", "--output-format", "nec2d"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(!stdout.is_empty());

    let over_text = format!("{HEAD}FR 0 101 0 0 14 0.1\nRP 0 100 100 1000 0 0 1 3.6\nEN\n");
    let (code, _, stderr) = run(&over_text, &["--exec", "cpu"]);
    assert_eq!(
        code,
        Some(0),
        "text output must not meet the NEC-2D cap:\n{stderr}"
    );
}
