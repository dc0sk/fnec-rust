// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-527 — the MPIE on coarse meshes: sine currents, a source and a lumped load at the
//! middle of their segment, and cuts at the wire's ends. FND-574 — those cuts on thick wire.

mod common;

use std::process::Command;

const MPIE: [&str; 2] = ["--solver", "mpie"];

fn fnec(cards: &str, args: &[&str]) -> Result<String, String> {
    let deck = common::TempDeck::new("fnd527.nec", &format!("CE\n{cards}EN\n"));
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu"])
        .args(args)
        .arg(deck.path())
        .output()
        .expect("fnec runs");
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

fn z(cards: &str, args: &[&str]) -> (f64, f64) {
    let out = fnec(cards, args).expect("solves");
    let row = out.lines().skip_while(|l| *l != "FEEDPOINTS").nth(2);
    let row: Vec<f64> = row
        .expect("a feedpoint row")
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    (row[6], row[7])
}

/// `|Y_a − Y_b| / |Y_b|` of two impedances.
fn off(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1) / a.0.hypot(a.1)
}

const LAMBDA: f64 = 299.792458 / 14.0;

/// A wire of `length` wavelengths and `radius` metres in `n` segments, fed in the middle.
fn wire(length: f64, radius: f64, n: u32, cards: &str) -> String {
    let half = 0.5 * length * LAMBDA;
    format!(
        "GW 1 {n} 0 0 -{half} 0 0 {half} {radius}\nGE 0\n{cards}EX 0 1 {} 0 1 0\nFR 0 1 0 0 14 0\n",
        n / 2 + 1
    )
}

/// Against the linear Hallén basis, another formulation, on a fine mesh: 1.1, 0.7 and 3.6 %,
/// where straight-line currents were 24, 55 and 208 % off.
#[test]
fn a_coarse_wire_is_near_its_fine_mesh() {
    for (length, n, fine, within) in [
        (0.5, 5, 405, 0.02),
        (1.4, 9, 729, 0.02),
        (1.0, 7, 501, 0.045),
    ] {
        let coarse = z(&wire(length, 0.001, n, ""), &MPIE);
        let fine = z(&wire(length, 0.001, fine, ""), &[]);
        let e = off(coarse, fine);
        assert!(e < within, "{length} λ in {n}: {coarse:?} vs {fine:?}, {e}");
    }
}

/// A 500 Ω coil on the third of nine segments: 2.2 % off, 56 % before.
#[test]
fn a_reactance_on_a_coarse_wire_is_within_three_percent() {
    let coarse = z(&wire(0.5, 0.001, 9, "LD 4 1 3 3 0 500\n"), &MPIE);
    let fine = z(&wire(0.5, 0.001, 729, "LD 4 1 203 203 0 500\n"), &[]);
    assert!(off(coarse, fine) < 0.03, "{coarse:?} vs {fine:?}");
}

/// A fed segment is halved however short it is. A full-wave wire of 10 cm thickness in 101
/// and 111 segments (4.2 and 3.9 radii): 7 Ω apart, 33 Ω where the halving stopped at four
/// radii.
#[test]
fn a_short_fed_segment_is_halved_too() {
    let [a, b] = [101, 111].map(|n| z(&wire(1.0, 0.05, n, ""), &MPIE));
    assert!((a.0 - b.0).hypot(a.1 - b.1) < 15.0, "{a:?} and {b:?}");
}

/// The ground's part of the field takes the sines too: a vertical and one radial 5 cm over
/// soil in three segments each, against the linear basis on nine times the pieces. 2.7 % off,
/// 8.2 % with straight lines in that part alone.
#[test]
fn a_coarse_wire_close_to_soil_is_within_four_percent() {
    let l = |m: u32| {
        let (n, feed) = (3 * m, 2 * m - (m - 1) / 2);
        format!(
            "GW 1 {n} 0 0 .05 0 0 5.35 .001\nGW 2 {n} 0 0 .05 5.3 0 .05 .001\nGE 0\n\
             GN 2 0 0 0 13 .005\nEX 0 1 {feed} 0 1 0\nFR 0 1 0 0 14.2 0\n"
        )
    };
    let (coarse, fine) = (z(&l(1), &MPIE), z(&l(9), &[]));
    assert!(off(coarse, fine) < 0.04, "{coarse:?} vs {fine:?}");
}

/// The mean gain over the sphere of a wire along z: its efficiency.
fn mean_gain(cards: &str, args: &[&str]) -> f64 {
    let out = fnec(&format!("{cards}RP 0 181 1 1000 0 0 1 0\n"), args).expect("solves");
    let rows = out
        .lines()
        .skip_while(|l| !l.starts_with("THETA PHI GAIN_DB"));
    rows.skip(1)
        .take(181)
        .map(|l| {
            let f: Vec<f64> = l.split_whitespace().map(|t| t.parse().unwrap()).collect();
            let step = 0.5 * 1f64.to_radians();
            10f64.powf(f[2] / 10.0) * f[0].to_radians().sin() * step
        })
        .sum()
}

/// A trap's loss is taken with the current the load acts on. 21 segments of 48 mm, 1.8 mm
/// wire at 142 MHz, the load on segment 10 beside the feed: an independent model of the same
/// solve dissipates all but 0.0276 and 0.5739 of the input. With the current of the
/// segment's middle point the loss came out above the input, and the efficiency as 1.
#[test]
fn a_high_impedance_load_is_priced_by_its_own_current() {
    for (load, want) in [("2000 2000", 0.0276), ("100000 0", 0.5739)] {
        let cards = format!(
            "GW 1 21 0 0 -.504 0 0 .504 .0018\nGE 0\nLD 4 1 10 10 {load}\nEX 0 1 11 0 1 0\n\
             FR 0 1 0 0 142 0\n"
        );
        let got = mean_gain(&cards, &MPIE);
        assert!((got / want - 1.0).abs() < 0.02, "{load}: {got} vs {want}");
    }
}

/// The top gain of a full-wave wire in seven segments: 3.93 dBi, 3.90 on a fine mesh. With
/// one element a segment it was 3.63.
#[test]
fn the_pattern_reads_the_current_as_sines() {
    let cards = wire(1.0, 0.001, 7, "");
    let out = fnec(&format!("{cards}RP 0 1 1 1000 90 0 0 0\n"), &MPIE).expect("solves");
    let row = out
        .lines()
        .find(|l| l.starts_with("90.0000 "))
        .expect("row");
    let gain: f64 = row.split_whitespace().nth(2).unwrap().parse().unwrap();
    assert!((gain - 3.90).abs() < 0.06, "{gain} dBi");
}

/// One sine cannot describe a segment near half a wavelength: refused, by tag and number.
#[test]
fn a_segment_near_half_a_wavelength_is_refused_by_name() {
    let deck =
        |mhz: f64| format!("GW 7 5 0 0 0 0 0 20 .001\nGE 0\nEX 0 7 3 0 1 0\nFR 0 1 0 0 {mhz} 0\n");
    let said = fnec(&deck(40.0), &MPIE).unwrap_err();
    assert!(
        said.contains("tag 7 segment 2 is 0.53 wavelengths long") && said.contains("10 segments"),
        "{said}"
    );
    assert!(fnec(&deck(30.0), &MPIE).is_ok());
}

/// The conductance of `cards` in the MPIE over the linear Hallén basis's on `fine`, less 1,
/// in percent. The susceptance is left out: the two feeds differ in it by a constant (FND-482).
fn conductance_off(cards: &str, fine: &str) -> f64 {
    let g = |(r, x): (f64, f64)| r / (r * r + x * x);
    100.0 * (g(z(cards, &MPIE)) / g(z(fine, &[])) - 1.0)
}

/// `length` wavelengths of wire of `radius` in segments of about `radii` radii.
fn cut_to(length: f64, radius: f64, radii: f64) -> String {
    let n = (length * LAMBDA / radius / radii).round() as u32 | 1;
    wire(length, radius, n, "")
}

/// A free end's cut stays two radii from it (FND-574). Dipoles of 1.2e-3 and 4.7e-3
/// wavelengths thickness at either side of the lengths where a cut used to be left out, 18
/// and 6 radii, and below: within 0.2 and 0.3 % in conductance, where it was 1 and 3 % off.
/// Shorter and longer than half a wave, because a wrong distance is off to opposite sides
/// there.
#[test]
fn a_thick_wires_end_leaves_no_step_in_the_mesh() {
    let thin = 0.006 * 29.9 / 14.0;
    for (length, radius, within) in [(0.45, thin, 0.2), (0.55, thin, 0.2), (0.35, 0.05, 0.3)] {
        let fine = cut_to(length, radius, 3.0);
        for radii in [19.0, 17.0, 12.0, 6.5, 5.5, 4.0] {
            let e = conductance_off(&cut_to(length, radius, radii), &fine);
            assert!(e.abs() < within, "{length} λ, {radii} radii: {e:.3} %");
        }
    }
}

/// The distance is in radii of the wire that ends: a dipole with one half of 6 mm wire, the
/// other of 2 cm tube, fed on a 30 cm card of its own.
#[test]
fn a_thick_wires_end_is_cut_by_its_own_radius() {
    let deck = |radii: f64| {
        let n = |len: f64, a: f64| (len / a / radii).round() as u32 | 1;
        let (n1, n2) = (n(2.2, 0.006), n(2.5, 0.02));
        let feed = (0.3 / 0.006 / 12.0_f64).round() as u32 | 1;
        format!(
            "GW 1 {n1} 0 0 -2.5 0 0 -.3 .006\nGW 2 {feed} 0 0 -.3 0 0 0 .006\n\
             GW 3 {n2} 0 0 0 0 0 2.5 .02\nGE 0\nEX 0 2 {} 0 1 0\nFR 0 1 0 0 29.9 0\n",
            feed / 2 + 1
        )
    };
    for radii in [12.0, 5.0] {
        let e = conductance_off(&deck(radii), &deck(3.0));
        assert!(e.abs() < 0.25, "{radii} radii: {e:.3} %");
    }
}

/// A load on the last segment puts a node in its middle, where the end's cut comes to lie at
/// four radii: one node then, and no sliver beside it.
#[test]
fn a_load_on_a_thick_wires_last_segment_meets_the_ends_cut() {
    let deck = |last: f64, n: u32| {
        let (half, tip) = (2.5, 2.5 - last * 0.006);
        format!(
            "GW 1 {n} 0 0 -{half} 0 0 {tip} .006\nGW 2 1 0 0 {tip} 0 0 {half} .006\nGE 0\n\
             LD 4 2 1 1 200 0\nEX 0 1 {} 0 1 0\nFR 0 1 0 0 29.9 0\n",
            n / 2 + 1
        )
    };
    for last in [4.2, 4.05, 4.0, 3.95, 3.8] {
        let e = conductance_off(&deck(last, 101), &deck(last, 301));
        assert!(e.abs() < 0.25, "{last} radii: {e:.3} %");
    }
}

/// The image has the cut too: a 5 m wire upright, its foot 1.5 radii over perfect ground.
#[test]
fn a_thick_wires_end_close_to_perfect_ground_is_cut_in_the_image_too() {
    let deck = |n: u32| {
        format!(
            "GW 1 {n} 0 0 .009 0 0 5.009 .006\nGE 0\nGN 1\nEX 0 1 {} 0 1 0\n\
             FR 0 1 0 0 29.9 0\n",
            n / 2 + 1
        )
    };
    for n in [69, 209] {
        let e = conductance_off(&deck(n), &deck(277));
        assert!(e.abs() < 0.35, "{n} segments: {e:.3} %");
    }
}
