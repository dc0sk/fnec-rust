// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-558: `NE`/`NH` within a segment's length of a wire.
//!
//! A segment was one Hertzian element at its midpoint, whose end charges do not cancel
//! against its neighbours': 5 cm from a dipole of 24 cm segments fnec read 839 V/m where
//! nec2c reads 7.03, silently, and right only from about two segment lengths on.

use std::process::Command;

mod common;

type Field = [(f64, f64); 3];

/// The rows of the deck's `NEAR_FIELD` and `NEAR_H_FIELD` sections, and stderr.
fn run(name: &str, body: &str) -> (Vec<Field>, Vec<Field>, String) {
    let deck = common::TempDeck::new(&format!("fnec-nfwire-{name}-{}", std::process::id()), body);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu"])
        .arg(&deck)
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{stderr}");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let section = |head: &str| -> Vec<Field> {
        stdout
            .lines()
            .skip_while(|l| *l != head)
            .skip(3)
            .map_while(|l| {
                let v: Vec<f64> = l.split_whitespace().map_while(|t| t.parse().ok()).collect();
                (v.len() == 9).then(|| [(v[3], v[4]), (v[5], v[6]), (v[7], v[8])])
            })
            .collect()
    };
    (section("NEAR_FIELD"), section("NEAR_H_FIELD"), stderr)
}

fn size(f: &Field) -> f64 {
    f.iter().map(|c| c.0 * c.0 + c.1 * c.1).sum::<f64>().sqrt()
}

fn apart(a: &Field, b: &Field) -> f64 {
    let d = [0, 1, 2].map(|i| (a[i].0 - b[i].0, a[i].1 - b[i].1));
    size(&d) / size(b)
}

fn dipole(pieces: usize, cards: &str) -> String {
    format!(
        "CE\nGW 1 {pieces} 0 0 -2.5 0 0 2.5 .001\nGE 0\nEX 0 1 {} 0 1 0\nFR 0 1 0 0 29.9 0\n{cards}EN\n",
        pieces / 2 + 1
    )
}

/// nec2c 1.3.1 on nine times the pieces (189), |E| in V/m; its own 21-piece mesh reads
/// 7.034, 7.889 and 8.712 at 5 cm.
#[test]
fn a_dipole_s_field_is_nec2c_s_from_5_cm_out() {
    const NEC2C: [(f64, [f64; 3]); 4] = [
        (0.05, [6.966, 7.815, 8.631]),
        (0.1, [3.485, 3.908, 4.315]),
        (0.25, [1.403, 1.567, 1.724]),
        (1.0, [0.392, 0.415, 0.438]),
    ];
    let cards: String = NEC2C
        .iter()
        .map(|(x, _)| format!("NE 0 1 1 3 {x} 0 0.952381 0 0 0.119048\n"))
        .collect();
    let (e, _, stderr) = run("dipole", &dipole(21, &cards));
    assert_eq!(e.len(), 12);
    assert!(!stderr.contains("inside a wire"), "{stderr}");
    for (n, want) in NEC2C.iter().flat_map(|(_, w)| w).enumerate() {
        let got = size(&e[n]);
        assert!(
            (got / want - 1.0).abs() < 0.02,
            "point {n}: {got} for {want}"
        );
    }
}

/// `curl E = −jωμ0·H`, which no error of the currents enters: central differences 2 cm from
/// the wire, at a midpoint, at a node and between.
#[test]
fn the_near_electric_and_magnetic_fields_are_one_field() {
    const D: f64 = 2e-4;
    let omega_mu = 2.0 * std::f64::consts::PI * 29.9e6 * 4e-7 * std::f64::consts::PI;
    let at = [
        [0.02, 0.0, 0.952381],
        [0.02, 0.0, 1.071429],
        [0.012, 0.016, -1.61],
    ];
    let mut cards = String::new();
    for p in at {
        for a in 0..3 {
            for s in [-D, D] {
                let mut q = p;
                q[a] += s;
                cards += &format!("NE 0 1 1 1 {:.7} {:.7} {:.7} 0 0 0\n", q[0], q[1], q[2]);
            }
        }
        cards += &format!("NH 0 1 1 1 {} {} {} 0 0 0\n", p[0], p[1], p[2]);
    }
    let (e, h, _) = run("curl", &dipole(21, &cards));
    for (n, h) in h.iter().enumerate() {
        let d = |a: usize, c: usize| {
            let (lo, hi) = (e[6 * n + 2 * a][c], e[6 * n + 2 * a + 1][c]);
            ((hi.0 - lo.0) / (2.0 * D), (hi.1 - lo.1) / (2.0 * D))
        };
        let curl = [(1, 2), (2, 0), (0, 1)].map(|(a, b)| {
            let (p, q) = (d(a, b), d(b, a));
            (p.0 - q.0, p.1 - q.1)
        });
        // −j·(x + jy) = y − jx.
        let want = h.map(|(re, im)| (omega_mu * im, -omega_mu * re));
        let off = apart(&curl, &want);
        assert!(off < 0.02, "at {:?}: {curl:?} for {want:?}, {off}", at[n]);
    }
}

/// A quarter-wave on perfect ground against the dipole of it and its image, beside the foot:
/// the image's currents meet the wire's there.
#[test]
fn beside_a_foot_on_perfect_ground_the_image_carries_on_the_current() {
    const GRID: &str = "NE 0 1 1 3 .03 0 .05 0 0 .4\nNH 0 1 1 3 .03 0 .05 0 0 .4\n";
    let mono = run(
        "mono",
        &format!("CE\nGW 1 11 0 0 0 0 0 2.4 .001\nGE 1\nGN 1\nEX 0 1 3 0 1 0\nFR 0 1 0 0 29.9 0\n{GRID}EN\n"),
    );
    let double = run(
        "double",
        &format!("CE\nGW 1 22 0 0 -2.4 0 0 2.4 .001\nGE 0\nEX 0 1 14 0 1 0\nEX 0 1 9 0 1 0\nFR 0 1 0 0 29.9 0\n{GRID}EN\n"),
    );
    for (a, b) in [(&mono.0, &double.0), (&mono.1, &double.1)] {
        assert_eq!((a.len(), b.len()), (3, 3));
        for (a, b) in a.iter().zip(b) {
            assert!(apart(a, b) < 1e-5, "{a:?} for {b:?}");
        }
    }
}

/// A card written backwards is the same wire; and a finer mesh moves little.
#[test]
fn the_field_does_not_know_how_a_wire_is_written_nor_much_how_finely() {
    let deck = |middle: &str, m: usize| {
        format!(
            "CE\nGW 1 {} 0 0 -2.5 0 0 -1 .001\nGW 2 {} {middle} .001\nGW 3 {} 0 0 1 0 0 2.5 .001\nGE 0\n\
             EX 0 1 {} 0 1 0\nFR 0 1 0 0 29.9 0\nNE 0 1 1 5 .05 0 -.9 0 0 .43\nNH 0 1 1 5 .05 0 -.9 0 0 .43\nEN\n",
            7 * m, 9 * m, 7 * m, 3 * m + m.div_ceil(2)
        )
    };
    let on = run("on", &deck("0 0 -1 0 0 1", 1));
    let back = run("back", &deck("0 0 1 0 0 -1", 1));
    let fine = run("fine", &deck("0 0 -1 0 0 1", 9));
    for (a, b, bound) in [
        (&on.0, &back.0, 1e-5),
        (&on.1, &back.1, 1e-5),
        (&on.0, &fine.0, 0.05),
        (&on.1, &fine.1, 0.03),
    ] {
        assert_eq!(a.len(), 5);
        for (a, b) in a.iter().zip(b) {
            assert!(apart(a, b) < bound, "{a:?} for {b:?}: {}", apart(a, b));
        }
    }
}

/// In a wire the surface's field is printed, and the user is told how many points that is.
#[test]
fn a_point_inside_a_wire_gets_the_surface_s_field_and_a_warning() {
    let (e, _, stderr) = run(
        "inside",
        &dipole(
            21,
            "NE 0 1 1 1 .0005 0 .9 0 0 0\nNE 0 1 1 1 .001 0 .9 0 0 0\n",
        ),
    );
    assert!(apart(&e[0], &e[1]) < 1e-5, "{e:?}");
    assert!(
        stderr.contains("warning: 1 of 2 NE/NH points lie inside a wire"),
        "{stderr}"
    );
}

/// Beside a step from a 6 mm to a 1 mm wire, against the same wires in nine times the pieces:
/// 5 to 7 % with NEC-2's share of the charge at the joint, 13 to 16 % with equal shares. No
/// nec2c value here: the two programs' currents differ at a step in radius.
#[test]
fn at_a_step_in_radius_the_thick_wire_holds_more_of_the_charge() {
    let deck = |m: usize| {
        let points: String = [0.9, 0.97, 1.0, 1.03, 1.1]
            .iter()
            .map(|z| format!("NE 0 1 1 1 0 .05 {z} 0 0 0\n"))
            .collect();
        format!(
            "CE\nGW 1 {} 0 0 -2.5 0 0 -1 .001\nGW 2 {} 0 0 -1 0 0 1 .006\nGW 3 {} 0 0 1 0 0 2.5 .001\nGE 0\n\
             EX 0 2 {} 0 1 0\nFR 0 1 0 0 29.9 0\n{points}EN\n",
            5 * m, 9 * m, 5 * m, 4 * m + m.div_ceil(2)
        )
    };
    let (coarse, fine) = (run("step", &deck(1)).0, run("step-fine", &deck(9)).0);
    assert_eq!((coarse.len(), fine.len()), (5, 5));
    for (a, b) in coarse.iter().zip(&fine) {
        assert!(apart(a, b) < 0.09, "{a:?} for {b:?}: {}", apart(a, b));
    }
}

/// Segments of half a wavelength, 149.896229 MHz: the rule at the nodes divides by the cosine
/// of half a segment, and the field read 1e14 V/m. nec2c reads 0.89, 0.88 and 0.88, itself no
/// more than an order of magnitude on such a mesh.
#[test]
fn segments_of_half_a_wavelength_print_no_pole_and_are_warned_of() {
    let deck = |mhz: f64| {
        format!(
            "CE\nGW 1 5 0 0 -2.5 0 0 2.5 .001\nGE 0\nEX 0 1 3 0 1 0\nFR 0 1 0 0 {mhz} 0\n\
             NE 0 1 1 3 .3 0 -1.6 0 0 1\nEN\n"
        )
    };
    const WARNED: &str =
        "NE/NH fields mean nothing at the frequencies where a segment is longer than λ/3";
    for wavelengths in [0.5, 1.0, 2.0] {
        let (e, _, stderr) = run("half-wave", &deck(299.792458 * wavelengths));
        assert_eq!(e.len(), 3);
        for f in &e {
            assert!(size(f) < 5.0, "{wavelengths}: {}", size(f));
        }
        assert!(stderr.contains(WARNED), "{stderr}");
    }
    let (_, _, stderr) = run("third-wave", &deck(299.792458 * 0.32));
    assert!(
        stderr.contains("coarse mesh") && !stderr.contains(WARNED),
        "{stderr}"
    );
}
