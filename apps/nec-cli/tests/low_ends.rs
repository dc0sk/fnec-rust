// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-539: a wire end just above the ground is solved as not connected, every solver says
//! so once, and each way out it names works.

mod common;

use std::process::Command;

fn run(name: &str, base: f64, tail: &str, args: &[&str]) -> (Option<(f64, f64)>, String) {
    let text = format!(
        "CE\nGW 1 21 0 0 {base} 0 0 {} .001\n{tail}\nEX 0 1 8 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n",
        base + 2.5
    );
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

#[test]
fn every_solver_names_an_end_just_above_the_ground_and_the_ways_out_work() {
    let solvers: [&[&str]; 3] = [&[], &["--hallen-basis", "pulse"], &["--solver", "mpie"]];
    for args in solvers {
        for tail in ["GE 1\nGN 1", "GE 0\nGN 1", "GE 1\nGN 0 0 0 0 13 .005"] {
            let (z, said) = run("fnd539_low.nec", 5e-4, tail, args);
            let (r, x) = z.expect("solved");
            assert!(r < 60.0 && x < -600.0, "{args:?} {tail}: {r} {x}");
            assert_eq!(
                said.matches("FND-539").count(),
                1,
                "{args:?} {tail}: {said}"
            );
            // Raised by more than the radius: nearly the same antenna, and no line.
            let (raised, said) = run("fnd539_up.nec", 1.6e-3, tail, args);
            // With the surface wave the end's height counts for more: 6.4 to 8.1 Ω of 718 over
            // three meshes. nec2c's values there still move with the mesh, toward about 5.
            let near = if args.is_empty() && tail.contains("GN 0") {
                10.0
            } else {
                5.0
            };
            assert!((raised.unwrap().1 - x).abs() < near, "{args:?} {tail}");
            assert!(!said.contains("FND-539"), "{args:?} {tail}: {said}");
        }
    }
    // On the plane with `GE 1`: another antenna, solved by Hallén and refused by the MPIE.
    for args in &solvers[..2] {
        let (z, said) = run("fnd539_on.nec", 0.0, "GE 1\nGN 1", args);
        let (r, x) = z.expect("solved");
        assert!((r - 52.7).abs() < 1.0 && (x - 29.6).abs() < 3.0, "{r} {x}");
        assert!(!said.contains("FND-539"), "{said}");
    }
    for (args, tail) in [
        (solvers[2], "GE 1\nGN 1"),
        (solvers[0], "GE 0\nGN 1"),
        (solvers[0], "GE 1\nGN 0 0 0 0 13 .005"),
    ] {
        assert!(
            run("fnd539_no.nec", 0.0, tail, args).0.is_none(),
            "{args:?}"
        );
    }
}
