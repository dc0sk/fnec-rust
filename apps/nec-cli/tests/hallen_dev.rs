// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The development families of the bent-wire work (FND-504/505; PR 8 spec §10, A9): two
//! bent dipoles whose nec2c limits were committed before the linear basis met them
//! (`data/hallen-dev`, PR 8a). They are not gate rows and not blind.
//!
//! - **DR**, a half-wave wire bent 35° at two thirds of its length, fed at its centre
//!   (DR-a) and beside the bend (DR-b), at two meshes. A9a: linear is closer to the limit
//!   than pulse. A9b: the gate's C1 (no further than nec2c at the same mesh, plus 2u), C2
//!   (nor than pulse, plus 2u) and C3 (closer than pulse by 2u), `u` the limit's own.
//! - **DL**, a longer one at high impedance, is printed only: its limit's `2u` is larger
//!   than half of pulse's own distance, so no clause on it has power.
//!
//! Every distance is printed before anything is asserted.

use num_complex::Complex64 as C;
use std::path::Path;
use std::process::Command;

mod common;

use nec_solver::Segment;
#[path = "../../../crates/nec_solver/tests/support/f15_like.rs"]
mod f15_like;

fn pair(v: &serde_json::Value) -> C {
    C::new(v[0].as_f64().expect("re"), v[1].as_f64().expect("im"))
}

/// The feed impedance of `deck` in `basis`, through the binary.
fn z(deck: &Path, basis: &str) -> C {
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu", "--output-format", "json"])
        .args(["--hallen-basis", basis])
        .arg(deck)
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{}: {stderr}", deck.display());
    for (key, want) in [("route", "paths"), ("current_basis", basis)] {
        assert_eq!(common::diag_field(&stderr, key), Some(want), "{stderr}");
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    C::new(
        v[0]["z_re"].as_f64().expect("z_re"),
        v[0]["z_im"].as_f64().expect("z_im"),
    )
}

#[test]
fn the_linear_basis_on_the_bent_development_families() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hallen-dev");
    let json = |name: &str| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(dir.join(name)).expect("data")).expect("json")
    };
    let (refs, limits) = (json("refs.json"), json("limits.json"));
    let rows = refs["rows"].as_object().expect("rows");
    assert_eq!(rows.len(), 8, "DR and DL, two feeds at two meshes");
    // The spec's bounds on DR (§10 A9b), so a changed file cannot move the clause.
    let bounds = [
        ("DR-a.U.s1", 1.542, 3.115),
        ("DR-a.U.s3", 1.009, 1.215),
        ("DR-b.U.s1", 1.645, 3.156),
        ("DR-b.U.s3", 1.259, 1.518),
    ];
    let mut failures = Vec::new();
    let mut judged = 0;
    for (id, r) in rows {
        let deck = dir.join("decks").join(format!("{id}.nec"));
        let text = std::fs::read_to_string(&deck).expect("the deck");
        let parsed = nec_parser::parse(&text).expect("parses").deck;
        let segs: Vec<Segment> = nec_solver::build_geometry(&parsed).expect("geometry");
        f15_like::assert_not_family_like(&parsed, &segs, 14e6);
        let family = &limits["families"][r["limit_family"].as_str().expect("family")];
        let limit = pair(&family["limit"]);
        let u = family["u"].as_f64().expect("u");
        let d_nec = (pair(&r["nec2c"]["value"]) - limit).norm();
        let (linear, pulse) = (z(&deck, "linear"), z(&deck, "pulse"));
        let (d_fix, d_main) = ((linear - limit).norm(), (pulse - limit).norm());
        let (c1, c2, c3) = (d_nec + 2.0 * u, d_main + 2.0 * u, d_main - 2.0 * u);
        let low_power = 2.0 * u > d_main / 2.0;
        println!(
            "{id}: linear {:.4} + j{:.4}, d_fix {d_fix:.3}, d_pulse {d_main:.3}, \
             d_nec {d_nec:.3}, u {u:.3}; C1 {c1:.3}, C2 {c2:.3}, C3 {c3:.3} Ω{}",
            linear.re,
            linear.im,
            if low_power { ", LOW-POWER" } else { "" }
        );
        let Some((_, b1, b3)) = bounds.iter().find(|b| b.0 == id) else {
            assert!(low_power, "{id}: has power, and no clause");
            continue;
        };
        judged += 1;
        assert!(!low_power, "{id}: no power");
        assert!((c1 - b1).abs() < 2e-3 && (c3 - b3).abs() < 2e-3, "{id}");
        if d_fix >= d_main {
            failures.push(format!("{id}: A9a, {d_fix:.3} is not under {d_main:.3} Ω"));
        }
        for (name, bound) in [("C1", c1), ("C2", c2), ("C3", c3)] {
            if d_fix > bound {
                failures.push(format!("{id}: A9b {name}, {d_fix:.3} above {bound:.3} Ω"));
            }
        }
    }
    assert_eq!(judged, 4, "DR's four rows");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
