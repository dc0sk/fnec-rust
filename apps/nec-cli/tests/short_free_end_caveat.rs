// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-505 — Hallén's pulse basis is off where a free wire end is a short piece
//! beside a much longer segment: on λ/2 dipoles G is 2.4–20 % low, on shorter ones
//! it is high (FND-552), where nec2c and the MPIE stay within a few percent. Until the basis is
//! redesigned, such a deck carries a caveat. The rule is empirical (λ/2 dipoles,
//! 14 MHz, 0.1–10 mm): walking in from the tip along the straight conductor, some
//! segment is r = h/d ≥ 7 times longer than its distance d from the tip, and
//! ln(r/3)·(d + h)/λ ≥ 0.01 at the highest frequency solved. The Hallén pulse basis
//! only, which every deck here names; the solvers that always solve in it carry the
//! caveat whatever the default basis is.
//!
//! The decks are FND-505's "T" decks (`conf505-out/gen.py`): a λ/2 dipole at
//! 14 MHz, one `GW` per segment, each end segment cut into a tip piece Δ0/q and
//! the rest, so r = q − 1 at the tip.

use std::process::Command;

mod common;

/// λ at 14 MHz, m.
const LAM14: f64 = 21.413747;

const TAG: &str = "(FND-505)";

/// FND-505's T deck: `n` segments of `d0` (a λ/2 dipole at 14 MHz unless `d0` is
/// given), each end segment split into a tip piece `d0 / q` and the rest, one
/// `GW` per piece, fed at the centre.
fn t_deck(radius: f64, n: usize, q: f64, d0: Option<f64>, fr: &str) -> String {
    let d0 = d0.unwrap_or(LAM14 / 2.0 / n as f64);
    let h = n as f64 * d0 / 2.0;
    let tip = d0 / q;
    let mut pieces = Vec::new();
    for i in 0..n {
        let (z1, z2) = (-h + i as f64 * d0, -h + (i + 1) as f64 * d0);
        if i == 0 {
            pieces.extend([(z1, z1 + tip), (z1 + tip, z2)]);
        } else if i == n - 1 {
            pieces.extend([(z1, z2 - tip), (z2 - tip, z2)]);
        } else {
            pieces.push((z1, z2));
        }
    }
    let mut deck = String::from("CM FND-505 T deck\nCE\n");
    let mut feed = 0;
    for (k, (a, b)) in pieces.iter().enumerate() {
        deck += &format!("GW {} 1 0 0 {a:.12} 0 0 {b:.12} {radius}\n", k + 1);
        if *a < 0.0 && 0.0 < *b {
            feed = k + 1;
        }
    }
    deck + &format!("GE 0\nEX 0 {feed} 1 0 1 0\n{fr}\nEN\n")
}

const FR14: &str = "FR 0 1 0 0 14 0";

fn fnec(args: &[&str], deck: &str) -> (bool, String) {
    let dir = common::TempDir::new("short-free-end");
    let path = dir.join("deck.nec");
    std::fs::write(&path, deck).expect("write deck");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .args(["--exec", "cpu"])
        .arg(&path)
        .output()
        .expect("run fnec");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn caveats(stderr: &str) -> Vec<&str> {
    stderr.lines().filter(|l| l.contains(TAG)).collect()
}

const PULSE: &[&str] = &["--hallen-basis", "pulse"];

/// Solves, in the pulse basis unless `args` says otherwise, and returns the FND-505
/// lines of its stderr.
fn solve(args: &[&str], deck: &str) -> Vec<String> {
    let args = if args.is_empty() { PULSE } else { args };
    let (ok, stderr) = fnec(args, deck);
    assert!(ok, "fnec failed:\n{stderr}");
    caveats(&stderr).into_iter().map(str::to_owned).collect()
}

/// 1 mm, 11 segments, tip Δ0/9: r = 8 at both ends, floor 0.042. One caveat
/// per free end, naming the long segment beside each tip piece and the ratio.
#[test]
fn a_tip_piece_eight_times_shorter_is_caveated_once_per_free_end() {
    let lines = solve(&[], &t_deck(0.001, 11, 9.0, None, FR14));
    assert_eq!(lines.len(), 2, "{lines:#?}");
    assert!(
        lines[0].starts_with(
            "warning: at the free wire end at tag 1 segment 1, the piece from the tip to \
             tag 2 segment 1 is 8.0 times shorter than that segment;"
        ),
        "{}",
        lines[0]
    );
    assert!(
        lines[1].contains("free wire end at tag 13 segment 1, the piece from the tip to tag 12 segment 1 is 8.0 times"),
        "{}",
        lines[1]
    );
    for l in &lines {
        assert!(
            l.ends_with(
                "on such a mesh the pulse basis can be off by several percent, and by tens of \
                 percent where the end piece is a hundred times shorter or more (FND-505) — give \
                 the two comparable lengths, or re-run with `--hallen-basis linear`, or re-run \
                 with `--solver mpie`"
            ),
            "{l}"
        );
    }
}

/// FND-552: the caveat said the conductance "reads low". On a 0.45 λ dipole of 5 mm wire
/// with end pieces 30 times shorter it reads a quarter high, and the remedy the caveat now
/// names, the linear basis, is right: both against the same wire in 201 even pieces, where
/// nec2c 1.3.1 reads 6.602 mS.
#[test]
fn a_short_tip_can_read_high_and_the_linear_basis_named_is_right() {
    let g = |basis: &str, deck: &str| {
        let dir = common::TempDir::new("short-free-end-high");
        let path = dir.join("deck.nec");
        std::fs::write(&path, deck).expect("write deck");
        let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
            .args(["--exec", "cpu", "--hallen-basis", basis])
            .arg(&path)
            .output()
            .expect("run fnec");
        assert!(out.status.success(), "{out:?}");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let row = text
            .lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>())
            .find(|f| f.len() >= 8 && f[2].starts_with("1.0") && f[3].starts_with("0.0"))
            .unwrap_or_else(|| panic!("no feedpoint row in:\n{text}"));
        let (r, x): (f64, f64) = (row[6].parse().unwrap(), row[7].parse().unwrap());
        1e3 * r / (r * r + x * x)
    };
    let deck = t_deck(0.005, 19, 30.0, Some(0.45 * LAM14 / 19.0), FR14);
    let want = 6.602;
    let (pulse, linear) = (g("pulse", &deck), g("linear", &deck));
    assert!(pulse > 1.15 * want, "pulse G = {pulse} mS, nec2c {want}");
    assert!(
        (linear / want - 1.0).abs() < 0.03,
        "linear G = {linear} mS, nec2c {want}"
    );
    assert_eq!(solve(&[], &deck).len(), 2);
}

/// The remedy is one the command takes: `--hallen-basis linear` goes with `--solver
/// hallen` alone, so the sinusoidal solver is sent there.
#[test]
fn the_linear_remedy_is_one_the_command_takes() {
    let deck = t_deck(0.001, 11, 9.0, None, FR14);
    let lines = solve(&["--solver", "sinusoidal"], &deck);
    assert_eq!(lines.len(), 2, "{lines:#?}");
    for l in &lines {
        assert!(l.contains(", or re-run with `--solver hallen`"), "{l}");
        assert!(!l.contains("--hallen-basis"), "{l}");
    }
}

/// 0.1 mm, 31 segments, r = 7 exactly (the threshold is inclusive): floor 0.0136.
/// Δ0 = 11/32 m so every coordinate is exact in binary and r is 7, not 6.99999 —
/// a deck written to 6 decimals lands either side of it.
#[test]
fn a_ratio_of_exactly_seven_is_caveated() {
    let lines = solve(&[], &t_deck(0.0001, 31, 8.0, Some(0.34375), FR14));
    assert_eq!(lines.len(), 2, "{lines:#?}");
    assert!(lines[0].contains("is 7.0 times shorter"), "{}", lines[0]);
}

/// 1 mm, 101 segments, r = 8: the floor term is 0.0047, so the end piece is too
/// short electrically to matter and the caveat stays off.
#[test]
fn a_fine_mesh_under_the_floor_is_not_caveated() {
    assert_eq!(
        solve(&[], &t_deck(0.001, 101, 9.0, None, FR14)),
        Vec::<String>::new()
    );
}

/// Tip Δ0/3: r = 2, under the ratio threshold (and the floor, whose log is
/// negative below r = 3).
#[test]
fn a_ratio_of_two_is_not_caveated() {
    assert_eq!(
        solve(&[], &t_deck(0.001, 11, 3.0, None, FR14)),
        Vec::<String>::new()
    );
}

/// Tip Δ0/6: r = 5 clears the floor (0.023) but not the ratio threshold, so the
/// ratio clause alone keeps it off.
#[test]
fn a_ratio_of_five_is_not_caveated() {
    assert_eq!(
        solve(&[], &t_deck(0.001, 11, 6.0, None, FR14)),
        Vec::<String>::new()
    );
}

/// A uniform dipole: every r on the walk is 1/k.
#[test]
fn a_uniform_dipole_is_not_caveated() {
    let deck = "CE\nGW 1 11 0 0 -5.353437 0 0 5.353437 0.001\nGE 0\nEX 0 1 6 0 1 0\n\
                FR 0 1 0 0 14 0\nEN\n";
    assert_eq!(solve(&[], deck), Vec::<String>::new());
}

/// FND-505's E deck: each end segment meshed as one `GW` of 27 equal segments.
/// The short end pieces grade into one another (r ≤ 1 along the walk), so the
/// caveat stays off, though the end segments are Δ0/27.
#[test]
fn an_end_segment_meshed_in_equal_parts_is_not_caveated() {
    let (h, n) = (LAM14 / 4.0, 11);
    let d0 = 2.0 * h / n as f64;
    let deck = format!(
        "CE\nGW 1 27 0 0 {:.9} 0 0 {:.9} 0.001\nGW 2 {} 0 0 {:.9} 0 0 {:.9} 0.001\n\
         GW 3 27 0 0 {:.9} 0 0 {:.9} 0.001\nGE 0\nEX 0 2 {} 0 1 0\nFR 0 1 0 0 14 0\nEN\n",
        -h,
        -h + d0,
        n - 2,
        -h + d0,
        h - d0,
        h - d0,
        h,
        (n - 1) / 2,
    );
    assert_eq!(solve(&[], &deck), Vec::<String>::new());
}

/// The MPIE does not share the defect: the r = 8 deck is silent on it.
#[test]
fn the_mpie_is_not_caveated() {
    let deck = t_deck(0.001, 11, 9.0, None, FR14);
    assert_eq!(solve(&["--solver", "mpie"], &deck).len(), 0);
    // Control: the same deck on Hallén is.
    assert_eq!(solve(&[], &deck).len(), 2);
}

/// The sinusoidal solver and the experimental ones solve in the pulse basis whatever
/// the default is, so they carry its caveat with no basis named; the linear basis, which
/// does not share the defect, does not.
#[test]
fn every_solver_in_the_pulse_basis_is_caveated_and_the_linear_basis_is_not() {
    let deck = t_deck(0.001, 11, 9.0, None, FR14);
    for args in [
        &["--solver", "sinusoidal"][..],
        &["--experimental-solver", "--solver", "pulse"],
        &["--experimental-solver", "--solver", "continuity"],
        &[
            "converge",
            "--factors",
            "1,3",
            "--ends",
            "centre",
            "--solver",
            "sinusoidal",
        ],
    ] {
        assert_eq!(solve(args, &deck).len(), 2, "{args:?}");
    }
    assert_eq!(solve(&["--hallen-basis", "linear"], &deck).len(), 0);
}

/// 51 segments, r = 8: the floor is 0.0096 at 14 MHz and 0.0103 at 15. A sweep
/// whose highest point is 15 MHz is caveated; one that stops at 14 is not.
#[test]
fn a_sweep_is_judged_at_its_highest_frequency() {
    let up = solve(&[], &t_deck(0.001, 51, 9.0, None, "FR 0 3 0 0 13 1"));
    assert!(!up.is_empty(), "13–15 MHz: no caveat");
    assert_eq!(
        solve(&[], &t_deck(0.001, 51, 9.0, None, "FR 0 3 0 0 12 1")),
        Vec::<String>::new()
    );
}

/// The same through `fnec converge`, which judges a whole sweep once per mesh
/// (`hallen_geometry_caveats_swept`): the 1× mesh is caveated at 13–15 MHz and
/// not at 12–14; the 3× mesh, whose tip piece is cut in three, never is.
#[test]
fn converge_judges_a_sweep_at_its_highest_frequency() {
    let run = |fr: &str| {
        let (ok, stderr) = fnec(
            &["converge", "--factors", "1,3", "--hallen-basis", "pulse"],
            &t_deck(0.001, 51, 9.0, None, fr),
        );
        assert!(ok, "converge failed:\n{stderr}");
        caveats(&stderr)
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let up = run("FR 0 3 0 0 13 1");
    assert_eq!(up.len(), 2, "{up:#?}");
    assert!(
        up.iter().all(|l| l.starts_with("mesh 1x: warning:")),
        "{up:#?}"
    );
    assert_eq!(run("FR 0 3 0 0 12 1"), Vec::<String>::new());
}

/// The walk stops at a bend: two tip pieces of Δ0/18 along z, then the wire turns
/// along x into a Δ0 segment. Past the bend that segment would be r = 9 (floor
/// 0.03), but it is not on the straight conductor the tip ends.
#[test]
fn the_walk_stops_at_a_bend() {
    let t = 0.5 / 18.0;
    let deck = format!(
        "CE\nGW 1 1 0 0 0 0 0 {t:.12} 0.001\nGW 2 1 0 0 {t:.12} 0 0 {:.12} 0.001\n\
         GW 3 1 0 0 {:.12} 0.5 0 {:.12} 0.001\nGW 4 9 0.5 0 {:.12} 5 0 {:.12} 0.001\n\
         GE 0\nEX 0 4 5 0 1 0\nFR 0 1 0 0 14 0\nEN\n",
        2.0 * t,
        2.0 * t,
        2.0 * t,
        2.0 * t,
        2.0 * t,
    );
    let (ok, stderr) = fnec(PULSE, &deck);
    assert!(ok, "{stderr}");
    assert_eq!(caveats(&stderr), Vec::<&str>::new(), "{stderr}");
    // Control: the same wire straight is caveated, by the segment past the joint.
    let straight = deck
        .replace(
            &format!("GW 3 1 0 0 {:.12} 0.5 0 {:.12}", 2.0 * t, 2.0 * t),
            &format!("GW 3 1 0 0 {:.12} 0 0 {:.12}", 2.0 * t, 2.0 * t + 0.5),
        )
        .replace(
            &format!("GW 4 9 0.5 0 {:.12} 5 0 {:.12}", 2.0 * t, 2.0 * t),
            &format!("GW 4 9 0 0 {:.12} 0 0 {:.12}", 2.0 * t + 0.5, 2.0 * t + 5.0),
        );
    assert_ne!(straight, deck, "the control's replacements missed");
    let lines = solve(&[], &straight);
    assert_eq!(lines.len(), 1, "{lines:#?}");
    assert!(
        lines[0].contains("to tag 3 segment 1 is 9.0 times"),
        "{}",
        lines[0]
    );
}

/// The walk stops at a junction: the same two tip pieces and the Δ0 segment
/// straight beyond them, but a stub ends at the joint, so the segment past it is
/// not on the conductor the tip ends.
#[test]
fn the_walk_stops_at_a_junction() {
    let t = 0.5 / 18.0;
    let z = 2.0 * t;
    let deck = format!(
        "CE\nGW 1 1 0 0 0 0 0 {t:.12} 0.001\nGW 2 1 0 0 {t:.12} 0 0 {z:.12} 0.001\n\
         GW 3 1 0 0 {z:.12} 0 0 {:.12} 0.001\nGW 4 9 0 0 {:.12} 0 0 {:.12} 0.001\n\
         GW 5 5 0 0 {z:.12} 2.5 0 {z:.12} 0.001\nGE 0\nEX 0 4 5 0 1 0\nFR 0 1 0 0 14 0\nEN\n",
        z + 0.5,
        z + 0.5,
        z + 5.0,
    );
    let (ok, stderr) = fnec(PULSE, &deck);
    assert!(ok, "{stderr}");
    assert_eq!(caveats(&stderr), Vec::<&str>::new(), "{stderr}");
}
