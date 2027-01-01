// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-537: wires joined at an acute angle are solved on a fine mesh as on a coarse one,
//! without being called overlapping or unconnected; FND-540: a feed inside the other wire
//! is named; FND-541: the pulse basis says that it is off beside such a joint.

mod common;

use std::process::Command;

fn run(name: &str, geometry: &str, feed: u32, args: &[&str]) -> (Option<(f64, f64)>, String) {
    let text = format!("CE\n{geometry}GE 0\nEX 0 1 {feed} 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n");
    let deck = common::TempDeck::new(name, &text);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg(deck.path())
        .args(["--exec", "cpu", "--output-format", "json"])
        .args(args)
        .output()
        .expect("fnec runs");
    let z = out.status.success().then(|| {
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
        let r = v.get(0).unwrap_or(&v).clone();
        (r["z_re"].as_f64().unwrap(), r["z_im"].as_f64().unwrap())
    });
    (z, String::from_utf8_lossy(&out.stderr).into_owned())
}

fn vee(deg: f64, n: u32) -> String {
    let (s, c) = f64::to_radians(deg).sin_cos();
    format!(
        "GW 1 {n} 0 0 3 2.5 0 3 .0125\nGW 2 {n} 0 0 3 {} 0 {} .0125\n",
        2.5 * c,
        3.0 + 2.5 * s
    )
}

const SOLVERS: [&[&str]; 3] = [&[], &["--hallen-basis", "pulse"], &["--solver", "mpie"]];

/// 10°, fed halfway along a leg: 99 pieces were refused as an overlap, 33 solved. The
/// two meshes are within 0.1, 3.1 and 2.6 % of each other (`linear`, `pulse`, MPIE), and
/// nec2c reads 1.55 − j133.92 Ω on the fine one (1.60 − j136.8 on the other), within 3.5 %
/// of `linear`, whose gap does not get narrower with the mesh (FND-588), and 2 of the others.
#[test]
fn a_joined_acute_vee_is_solved_on_a_fine_mesh_without_a_word() {
    for args in SOLVERS {
        let (coarse, _) = run("fnd537_coarse.nec", &vee(10.0, 33), 17, args);
        let (fine, said) = run("fnd537_fine.nec", &vee(10.0, 99), 50, args);
        let ((_, x1), (_, x3)) = (coarse.unwrap(), fine.expect("solved"));
        assert!(((x3 - x1) / x1).abs() < 0.04, "{args:?}: {x1} {x3}");
        assert!((x3 / -133.92 - 1.0).abs() < 0.04, "{args:?}: {x3}");
        for no in ["overlap", "FND-534", "FND-540"] {
            assert!(!said.contains(no), "{args:?}: {said}");
        }
    }
}

#[test]
fn a_feed_inside_the_other_wire_is_named_on_every_solver() {
    for args in SOLVERS {
        let (z, said) = run("fnd540_in.nec", &vee(3.0, 99), 1, args);
        assert!(z.is_some(), "{args:?}: {said}");
        assert_eq!(said.matches("FND-540").count(), 1, "{args:?}: {said}");
    }
}

/// FND-541: 1 mm wire at 5°, the legs in 100 and 20 pieces, fed on the third from the joint.
/// The default basis is within 2 % of the MPIE and says nothing; pulse is several times off,
/// and says so.
#[test]
fn the_pulse_basis_says_that_it_is_off_at_a_narrow_joint() {
    let (s, c) = 5f64.to_radians().sin_cos();
    let deck = format!(
        "GW 1 100 0 0 0 2.5 0 0 .001\nGW 2 20 0 0 0 {} 0 {} .001\n",
        2.5 * c,
        2.5 * s
    );
    let [linear, pulse, mpie] = SOLVERS.map(|args| run("fnd541.nec", &deck, 3, args));
    let off = |z: &(f64, f64), from: &(f64, f64)| (z.0 - from.0).hypot(z.1 - from.1) / from.1.abs();
    let (zl, zp, zm) = (linear.0.unwrap(), pulse.0.unwrap(), mpie.0.unwrap());
    assert!(off(&zl, &zm) < 0.02, "{zl:?} {zm:?}");
    assert!(off(&zp, &zl) > 1.0, "{zp:?} {zl:?}");
    assert_eq!(pulse.1.matches("(FND-541)").count(), 1, "{}", pulse.1);
    assert!(pulse.1.contains("re-run with `--hallen-basis linear`"));
    for said in [linear.1, mpie.1] {
        assert!(!said.contains("FND-541"), "{said}");
    }
}
