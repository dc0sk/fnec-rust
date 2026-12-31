// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-562 — near fields over real ground have the field the ground reflects in them.
//!
//! `NE`/`NH` over `GN 0`/`2` were the wires' own field alone: 21 to 606 % off within a
//! wavelength. nec2c is the reference for E where every segment's image is within 0.95
//! wavelengths of the point; beyond, its low field jumps by up to a hundred times, and its H
//! over `GN 2` is a reflection-coefficient one at any distance (the limit for each ground:
//! `docs/corpus-validation-strategy.md`, FND-585). There Maxwell's own
//! `curl E = −jωμ0·H` and the perfect ground's exact image are.

use num_complex::Complex64;
use std::process::Command;

mod common;

const FREQ: f64 = 29.9e6;
const SOIL: &str = "GN 2 0 0 0 13 .005";
const WIRES: [&str; 3] = [
    "-2.5 0 .5 2.5 0 .5",
    "0 0 .5 0 0 5.5",
    "-2.3 .3 .5 2.3 1 2.5",
];

type Field = [Complex64; 3];

fn deck(wire: &str, ground: &str, cards: &str) -> String {
    format!(
        "CE\nGW 1 41 {wire} .001\nGE\n{ground}\nEX 0 1 21 0 1 0\nFR 0 1 0 0 29.9 0\n{cards}EN\n"
    )
}

fn single(points: &[[f64; 3]]) -> String {
    let card = |c: &str, p: &[f64; 3]| format!("{c} 0 1 1 1 {} {} {} 0 0 0\n", p[0], p[1], p[2]);
    let of = |c| points.iter().map(|p| card(c, p)).collect::<String>();
    of("NE") + &of("NH")
}

/// E and H, and what the run said.
fn run(deck: &str, args: &[&str]) -> (Vec<Field>, Vec<Field>, String) {
    let file = common::TempDeck::new("fnec-nf-real-ground", deck);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu"])
        .args(args)
        .arg(&file)
        .output()
        .expect("run fnec");
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{err}");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let table = |name: &str| -> Vec<Field> {
        text.lines()
            .skip_while(|l| *l != name)
            .skip(1)
            .take_while(|l| !l.is_empty())
            .filter_map(|l| {
                let v: Vec<f64> = l
                    .split_whitespace()
                    .filter_map(|t| t.parse().ok())
                    .collect();
                (v.len() == 9).then(|| [3, 5, 7].map(|i| Complex64::new(v[i], v[i + 1])))
            })
            .collect()
    };
    (table("NEAR_FIELD"), table("NEAR_H_FIELD"), err)
}

const SOMMERFELD: [&str; 2] = ["--ground-solver", "sommerfeld"];

/// The size of the vector difference over the size of `want`.
fn off(got: &Field, want: &Field) -> f64 {
    let size = |v: [Complex64; 3]| v.iter().map(Complex64::norm_sqr).sum::<f64>().sqrt();
    size([0, 1, 2].map(|i| got[i] - want[i])) / size(*want)
}

/// Three antennas half a metre up, from the ground's surface to 5 m away: nec2c 1.3.1,
/// `GN 2`, nine times the mesh. Measured 0.21 % at most; the wires' own field alone is
/// 30 % off at the least.
#[test]
fn the_near_electric_field_over_soil_is_nec2c_s() {
    let c = Complex64::new;
    let points = [[1., 1.5, 0.], [1., 1.5, 0.5], [0.7, 5., 0.5], [3., 4., 2.]];
    #[rustfmt::skip]
    let cases: [(&str, &str, [Field; 4]); 3] = [
        ("level", "-2.5 0 .5 2.5 0 .5", [[c(-2.3614e-02, 1.2667e-01), c(-1.5181e-02, -2.0449e-02), c(1.0051e-01, 2.4074e-02)], [c(-7.9999e-02, 9.6840e-02), c(-5.1693e-02, -7.4239e-02), c(7.1282e-02, 8.9924e-03)], [c(1.5909e-02, 7.7972e-03), c(-3.1975e-03, 1.0104e-04), c(-3.3430e-03, -1.8883e-03)], [c(1.1923e-02, 3.0502e-02), c(-2.0427e-02, -5.3818e-03), c(-1.9400e-02, -9.4495e-03)]]),
        ("upright", "0 0 .5 0 0 5.5", [[c(-7.5738e-03, 2.9118e-02), c(-1.1361e-02, 4.3678e-02), c(-2.0250e-01, 1.1607e-01)], [c(1.2066e-02, 5.7607e-02), c(1.8099e-02, 8.6411e-02), c(-2.0140e-01, 1.0981e-01)], [c(4.6594e-03, 2.0066e-03), c(3.3281e-02, 1.4333e-02), c(1.1994e-01, 3.8832e-02)], [c(9.7347e-03, 1.4438e-02), c(1.2980e-02, 1.9251e-02), c(1.0874e-01, 6.2324e-02)]]),
        ("tilted", "-2.3 .3 .5 2.3 1 2.5", [[c(-4.7105e-02, 1.0074e-01), c(-1.7836e-02, 2.4876e-02), c(5.4903e-02, 1.5101e-01)], [c(-1.0390e-01, 7.6629e-02), c(-4.8596e-02, -5.5883e-03), c(5.2197e-02, 1.6122e-01)], [c(1.7395e-02, 2.5577e-02), c(3.1681e-03, 1.0757e-02), c(6.4493e-02, 1.6032e-02)], [c(-2.6435e-02, 5.9068e-02), c(-5.5414e-02, -2.2353e-03), c(4.5248e-02, 1.0596e-02)]]),
    ];
    for (name, wire, want) in cases {
        let (e, h, err) = run(&deck(wire, SOIL, &single(&points)), &SOMMERFELD);
        assert_eq!((e.len(), h.len()), (4, 4));
        assert!(!err.contains("without the ground"), "{err}");
        for ((e, want), p) in e.iter().zip(&want).zip(points) {
            let off = off(e, want);
            eprintln!("{name} at {p:?}: {:.2} %", 100.0 * off);
            assert!(off < 0.005, "{name} at {p:?}: {e:?} against {want:?}");
        }
    }
}

/// The magnetic field is the curl of the electric one, by fourth-order differences 0.2 m
/// apart, at 5, 100 and 500 m, where the ground leaves a few per cent of
/// the direct wave. Measured 0.17 % at most. The electric field alone has a reference; this
/// ties the other to it, and each to itself at distances where nec2c has none.
#[test]
fn the_near_magnetic_field_over_real_ground_is_the_curl_of_the_electric() {
    const STEP: f64 = 0.2;
    let omega_mu = 2.0 * std::f64::consts::PI * FREQ * 1.256_637_062_12e-6;
    for ground in [SOIL, "GN 2 0 0 0 80 4"] {
        for wire in WIRES {
            for p in [
                [3., 4., 2.],
                [60., 80., 2.],
                [300., 400., 2.],
                [300., 400., 60.],
            ] {
                let mut points = vec![p];
                for axis in 0..3 {
                    for m in [-2.0, -1.0, 1.0, 2.0] {
                        let mut q = p;
                        q[axis] += m * STEP;
                        points.push(q);
                    }
                }
                let (e, h, _) = run(&deck(wire, ground, &single(&points)), &SOMMERFELD);
                let d = |axis: usize, of: usize| {
                    let at = |m: usize| e[1 + 4 * axis + m][of];
                    (at(0) - at(1) * 8.0 + at(2) * 8.0 - at(3)) / (12.0 * STEP)
                };
                let curl = [d(1, 2) - d(2, 1), d(2, 0) - d(0, 2), d(0, 1) - d(1, 0)];
                let want = curl.map(|v| v / Complex64::new(0.0, -omega_mu));
                let off = off(&h[0], &want);
                eprintln!("{wire} over {ground} at {p:?}: {:.3} %", 100.0 * off);
                assert!(
                    off < 0.002,
                    "{wire} over {ground} at {p:?}: {:.2} %",
                    100.0 * off
                );
            }
        }
    }
}

/// Over a ground of 1e12 S/m both fields are the perfect ground's, whose images are exact:
/// beside a wire 0.1 m up too, on the ground under it, and with the default ground solver,
/// whose near field has the reflection in it as well.
#[test]
fn a_near_perfect_ground_has_the_perfect_grounds_near_field() {
    let points = [
        [0.5, 0.02, 0.03],
        [1., 0.05, 0.],
        [0.9, 0.3, 0.2],
        [3., 4., 2.],
    ];
    for wire in ["-2.5 0 .1 2.5 0 .1", "-2.3 .3 .1 2.3 1 2.5"] {
        for args in [&SOMMERFELD[..], &[]] {
            let of = |ground| run(&deck(wire, ground, &single(&points)), args);
            let field = |ground| (of(ground).0, of(ground).1);
            assert_eq!(field("GN 0 0 0 0 13 1e12"), field("GN 2 0 0 0 13 1e12"));
            let (e, h, _) = of("GN 2 0 0 0 13 1e12");
            let (e1, h1, _) = of("GN 1");
            for (got, want) in e.iter().chain(&h).zip(e1.iter().chain(&h1)) {
                let off = off(got, want);
                assert!(off < 1e-4, "{wire} {args:?}: off by {off:.1e}");
            }
        }
    }
}

/// A grid takes the ground's integrals from a table; one point takes them themselves, or for
/// a level wire a table of its own. The same field at the points both have, the grid's
/// corners among them.
#[test]
fn a_grid_and_its_points_have_the_same_near_field() {
    let grid = "NE 0 21 21 2 -10 -10 0 1 1 3\nNH 0 21 21 2 -10 -10 0 1 1 3\n";
    for wire in WIRES {
        let (e, h, _) = run(&deck(wire, SOIL, grid), &SOMMERFELD);
        assert_eq!((e.len(), h.len()), (882, 882));
        for (ix, iy, iz) in [
            (0, 0, 0),
            (20, 20, 1),
            (0, 20, 1),
            (11, 12, 0),
            (13, 10, 1),
            (20, 3, 0),
        ] {
            let p = [ix as f64 - 10.0, iy as f64 - 10.0, 3.0 * iz as f64];
            let (e1, h1, _) = run(&deck(wire, SOIL, &single(&[p])), &SOMMERFELD);
            let at = 42 * ix + 2 * iy + iz;
            let (de, dh) = (off(&e[at], &e1[0]), off(&h[at], &h1[0]));
            eprintln!("{wire} at {p:?}: E {de:.1e} H {dh:.1e}");
            assert!(
                de < 5e-4 && dh < 5e-4,
                "{wire} at {p:?}: E {de:.1e} H {dh:.1e}"
            );
        }
    }
}

/// Below the ground, and too far out for the ground's integrals, the field printed is the
/// wires' own alone, as in free space with the same currents, and a warning counts the points.
#[test]
fn points_without_the_grounds_field_are_counted() {
    let points = [[3., 4., 2.], [3., 4., -1.], [3., 4., -2.], [3e5, 0., 2.]];
    let (e, _, err) = run(&deck(WIRES[0], SOIL, &single(&points)), &[]);
    assert!(
        err.contains("4 of 8 NE/NH points are below the ground")
            && err.contains("2 of 8 NE/NH points are beyond what the ground's integrals resolve:"),
        "{err}"
    );
    // In a sweep the far count is the highest frequency's, and says so: 8 km is not far at
    // 3.5 MHz.
    let sweep = deck(WIRES[0], SOIL, "NE 0 1 1 1 8000 0 2 0 0 0\n")
        .replace("FR 0 1 0 0 29.9 0", "FR 0 2 0 0 3.5 26.4");
    let (_, _, err) = run(&sweep, &[]);
    assert!(
        err.contains("resolve at 29.9 MHz, the highest frequency"),
        "{err}"
    );
    // An end within the wire's radius of the ground.
    let foot = [[0., 0., 0.], [0., 0., 1e-4], [1., 0., 1.]];
    let (_, _, err) = run(&deck("0 0 .0005 0 0 5", SOIL, &single(&foot)), &[]);
    assert!(err.contains("4 of 6 NE/NH points are at the foot"), "{err}");
    // Straight above and below a level wire's middle its own field is the same.
    let (up, _, _) = run(&deck(WIRES[0], SOIL, &single(&[[0., 0., -1.]])), &[]);
    let (free, _, _) = run(&deck(WIRES[0], "GN -1", &single(&[[0., 0., -1.]])), &[]);
    let ratio = up[0][0] / free[0][0];
    let (_, _, fine) = run(&deck(WIRES[0], SOIL, &single(&points[..1])), &[]);
    assert!(!fine.contains("NE/NH points"), "{fine}");
    // The currents differ by the ground, the field of each by that factor only: a reflection
    // added below would not leave E along the wire alone.
    assert!(
        up[0][1].norm() + up[0][2].norm() < 1e-9 * up[0][0].norm(),
        "{up:?}"
    );
    assert!((0.3..3.0).contains(&ratio.norm()), "{ratio}");
    assert_eq!(e.len(), 4);
}
