// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// FND-535: two wires that cross on a node of each, a gap of 0.2 mm apart, are joined
// there as nec2c joins them. Moving the node tilted the segment beside it, which stood as a
// straight section by itself, and `--hallen-basis pulse` panicked on it (exit 101), then
// refused it. Laid straight onto the joint (FND-536) the crossing is solved as drawn exactly.

use std::process::Command;

mod common;

const FEED: &str = "EX 0 1 3 0 1 0\n";

fn run(basis: &str, gap: f64, ground: &str, drive: &str) -> (Option<i32>, String, String) {
    // 5 m up, so that the ground variants stand clear of it.
    let (z1, z2) = (5.0, 5.0 + gap);
    let deck = common::TempDeck::new(
        "fnec-535.nec",
        &format!(
            "GW 1 20 -5 0 {z1} 5 0 {z1} 0.001\nGW 2 20 0 -5 {z2} 0 5 {z2} 0.001\nGE 0\n\
             {ground}{drive}FR 0 1 0 0 14.2 0\nEN\n"
        ),
    );
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu", "--output-format", "json"])
        .args(["--hallen-basis", basis])
        .arg(&deck)
        .output()
        .expect("run fnec");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn the_joined_gap_reads_as_the_exact_joint() {
    let read = |basis: &str, gap: f64, ground: &str, drive: &str| {
        let (code, out, err) = run(basis, gap, ground, drive);
        assert_eq!(code, Some(0), "{basis} {gap} {ground}{drive}: {err}");
        let v: serde_json::Value = serde_json::from_str(&out).expect("json");
        v.get(0).cloned().unwrap_or(v)
    };
    for basis in ["linear", "pulse"] {
        for ground in ["", "GN 1\n", "GN 2 0 0 0 13 0.005\n"] {
            let z = |gap: f64| {
                let v = read(basis, gap, ground, FEED);
                (v["z_re"].as_f64().unwrap(), v["z_im"].as_f64().unwrap())
            };
            let (joined, exact) = (z(2e-4), z(0.0));
            let off = (joined.0 - exact.0).hypot(joined.1 - exact.1) / exact.0.hypot(exact.1);
            // Over ground the second wire's height is another by the gap: 4e-5 of it.
            let tol = if ground.is_empty() { 1e-6 } else { 1e-4 };
            assert!(
                off < tol,
                "{basis} {ground}: {joined:?} against {exact:?}: {off:e}"
            );
            for drive in ["EX 4 1 3 0 1 0\n", "EX 1 1 1 0 45 0 0 0 0 0\n"] {
                read(basis, 2e-4, ground, drive);
            }
        }
    }
}
