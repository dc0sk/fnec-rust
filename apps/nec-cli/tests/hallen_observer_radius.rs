// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-362 — a Hallén kernel evaluated for an observer on segment `i` takes
//! segment `i`'s radius.
//!
//! The Hallén element (`matrix.rs::elem`) and the corner term (`corner::f_n`)
//! read the SOURCE segment's radius. Row `i` is the vector potential on segment
//! `i`'s surface; with the source's radius a thin section summed its own segments
//! at the thin radius and a thick neighbour's at the thick one, the potential on
//! no single line. The mismatch lives within a few radii of the step, so it was
//! invisible until the segments were that short: across a 2:1 step the series
//! diverged once segments were under about 10 radii of the thicker wire, silently
//! (exit 0, no caveat), while the MPIE settled. nec2c is no reference on a step
//! (its own X drifts with the mesh there, FND-252), so the MPIE stands in, and
//! every test here is a series or a mesh fine enough for the drift to show.
//!
//! Every deck is run `--exec cpu`; the device copy of the element is held to the
//! CPU one by `nec_accel`'s `gpu_zmatrix_parity.rs`.
use std::process::Command;

mod common;

/// `fnec` with `args` on `deck`: (stdout, stderr); the run must succeed.
fn run(deck: &str, args: &[&str]) -> (String, String) {
    let dir = common::TempDir::new("obs-radius");
    let path = dir.join("deck.nec");
    std::fs::write(&path, deck).expect("write deck");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .arg(&path)
        .output()
        .expect("run fnec");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{deck}\n{args:?} failed: {stderr}");
    (stdout, stderr)
}

/// The flags that name each formulation.
const PULSE: [&str; 2] = ["--hallen-basis", "pulse"];
const LINEAR: [&str; 2] = ["--hallen-basis", "linear"];
const MPIE: [&str; 2] = ["--solver", "mpie"];

/// The feedpoint impedance of `deck` in `formulation`.
fn z(deck: &str, formulation: [&str; 2]) -> (f64, f64) {
    let (stdout, _) = run(deck, &[&formulation[..], &["--exec", "cpu"]].concat());
    let row: Vec<f64> = stdout
        .lines()
        .skip_while(|l| *l != "FEEDPOINTS")
        .nth(2)
        .expect("feedpoint row")
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    (row[6], row[7])
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// A 5 m element at 29.9 MHz on the y axis: a 2.5 m centre of radius `r_in` in
/// `nc` segments, fed at its middle, between two 1.25 m arms of radius `r_out` in
/// `no` segments each (segment lengths matched across the steps as nearly as
/// whole counts allow).
fn stepped(no: u32, nc: u32, r_out: f64, r_in: f64) -> String {
    format!(
        "CE\nGW 1 {no} 0 -2.5 0 0 -1.25 0 {r_out}\nGW 2 {nc} 0 -1.25 0 0 1.25 0 {r_in}\n\
         GW 3 {no} 0 1.25 0 0 2.5 0 {r_out}\nGE 0\nEX 0 2 {} 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n",
        nc.div_ceil(2)
    )
}

/// [`stepped`]'s 3 / 6 / 3 mm element, everything but the fed segment and its two
/// neighbours cut finer by `m`; those stay a 21st of the centre together.
fn stepped_with_the_gap_kept(m: u32) -> String {
    let (n, g) = (10 * m, 2.5 / 42.0);
    format!(
        "CE\nGW 1 {n} 0 -2.5 0 0 -1.25 0 .003\nGW 2 {n} 0 -1.25 0 0 -{g} 0 .006\n\
         GW 3 3 0 -{g} 0 0 {g} 0 .006\nGW 4 {n} 0 {g} 0 0 1.25 0 .006\n\
         GW 5 {n} 0 1.25 0 0 2.5 0 .003\nGE 0\nEX 0 3 2 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
    )
}

/// `fnec converge`'s text field `key`.
fn field<'a>(stdout: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key} ");
    stdout
        .lines()
        .find_map(|l| l.strip_prefix(prefix.as_str()))
        .map(str::trim)
}

/// The 3 / 6 / 3 mm element at 10 / 21 / 10 segments, refined 1, 3, 9 times.
/// Before: Hallén 74.430 - j2.840, 74.930 - j0.396, 76.135 + j8.598, `CLASS
/// diverging`, no extrapolation, exit 0. With the observer's radius 74.415 -
/// j2.992, 74.786 - j1.743, 75.005 - j1.148, settling on 75.321 - j0.607; the MPIE
/// settles on 75.309 - j0.570. Two formulations, 0.04 ohm apart. (The linear basis is judged
/// by its conductance since FND-524: 13.325 mS against the MPIE's 13.335.)
#[test]
fn a_stepped_element_settles_under_refinement_on_hallen() {
    let deck = stepped(10, 21, 0.003, 0.006);
    let study = |formulation: [&str; 2]| {
        let mut args = vec!["converge", "--factors", "1,3,9", "--exec", "cpu"];
        args.extend(formulation);
        run(&deck, &args).0
    };
    let meshes = |stdout: &str| -> Vec<(f64, f64)> {
        let z: Vec<(f64, f64)> = stdout
            .lines()
            .filter(|l| l.starts_with("MESH "))
            .map(|l| {
                let f: Vec<&str> = l.split_whitespace().collect();
                assert_eq!((f[4], f[6]), ("Z_RE", "Z_IM"), "{l}");
                (f[5].parse().expect("number"), f[7].parse().expect("number"))
            })
            .collect();
        assert_eq!(z.len(), 3, "{stdout}");
        z
    };
    let finest = |stdout: &str| meshes(stdout)[2];
    // The geometric limit of the three meshes, from the printed impedances: the study
    // itself prints none for the MPIE, whose R steps contract by 0.72 only (FND-523).
    let extrapolated = |stdout: &str| -> (f64, f64) {
        let z = meshes(stdout);
        let limit = |a: f64, b: f64, c: f64| {
            let q = (c - b) / (b - a);
            assert!(q > 0.0 && q < 1.0, "no limit in {a}, {b}, {c}");
            c + (c - b) * q / (1.0 - q)
        };
        (limit(z[0].0, z[1].0, z[2].0), limit(z[0].1, z[1].1, z[2].1))
    };
    let mpie = study(MPIE);
    let m = extrapolated(&mpie);
    for basis in [PULSE, LINEAR] {
        let hallen = study(basis);
        assert_eq!(field(&hallen, "SETTLED"), Some("true"), "{hallen}");
        if basis == PULSE {
            assert_eq!(field(&hallen, "CLASS"), Some("settling"), "{hallen}");
            let h = extrapolated(&hallen);
            assert!(
                dist(h, m) < 0.2,
                "{basis:?} extrapolates to {h:?}, the MPIE to {m:?}"
            );
            continue;
        }
        // The linear basis has another kernel than the MPIE (FND-524), so not its limit: on
        // a plain 6 mm wire the two are as far apart, and there an exact tube's conductance,
        // 9.260 mS, has linear 0.13 % off at this mesh and the MPIE 0.17 %, still falling.
        // The reactance depends on the gap. So: the conductance on the finest mesh.
        let g = |out: &str| {
            let z = finest(out);
            1e3 * z.0 / (z.0 * z.0 + z.1 * z.1)
        };
        let (l, m) = (g(&hallen), g(&mpie));
        assert!((l / m - 1.0).abs() < 1.5e-3, "{l} mS, the MPIE {m} mS");
    }
    // The study refines the fed segment too, and the reactance follows its length, slower
    // and slower: no class to hold (FND-529). With the fed segment's length kept the meshes
    // agree, where they were 0.58 Ω apart with straight tips.
    let kept = [1, 3, 9].map(|m| z(&stepped_with_the_gap_kept(m), LINEAR));
    for a in kept {
        assert!(dist(a, kept[2]) < 0.05, "{kept:?}");
    }
}

/// The 3 / 6 / 3 mm element at 21, 81 and 201 centre segments: the pulse basis's distance
/// from the MPIE shrinks at every step and is under 0.5 % of the magnitude of Z at
/// 201 (2.1 radii of the thick wire per segment). Before: 76.300 + j9.837 at 201
/// against the MPIE's 74.991 - j0.929, 14 %, and growing with the mesh.
///
/// The reverse, 6 / 3 / 6 mm (thick ends), is held to its own control instead: the
/// same three cards at a uniform 6 mm, on the plain route, are not monotone against
/// the MPIE either (0.48, 0.53, 0.65 % at 81, 121, 201: the two formulations'
/// ordinary mesh difference on the thick wire), and the stepped element reads 0.54,
/// 0.58, 0.63 % (1.08 % at 21, the control 1.42 %). So it must stay under 1 % at 81
/// and 201 and within 0.2 percentage
/// points of the uniform control at 201, where it read 9 % before (90.078 + j84.508
/// against 90.613 + j96.709). The design's "under 0.5 % at 201" for this direction
/// was not what its own figures say (0.63 %).
#[test]
fn a_radius_step_tracks_the_mpie_down_to_two_radii() {
    let meshes = [(10, 21), (40, 81), (100, 201)];
    let gap = |r_out: f64, r_in: f64, no: u32, nc: u32| {
        let deck = stepped(no, nc, r_out, r_in);
        let (h, m) = (z(&deck, PULSE), z(&deck, MPIE));
        (dist(h, m) / m.0.hypot(m.1), h, m)
    };
    let mut prev = f64::INFINITY;
    for (no, nc) in meshes {
        let (d, h, m) = gap(0.003, 0.006, no, nc);
        assert!(
            d < prev,
            "3 / 6 / 3 mm at {nc}: {:.2} % from the MPIE, {:.2} % before \
             (Hallén {h:?}, MPIE {m:?})",
            100.0 * d,
            100.0 * prev
        );
        prev = d;
    }
    assert!(
        prev < 0.005,
        "3 / 6 / 3 mm at 201: {:.2} % from the MPIE",
        100.0 * prev
    );
    for &(no, nc) in &meshes[1..] {
        let (d, h, m) = gap(0.006, 0.003, no, nc);
        assert!(
            d < 0.01,
            "6 / 3 / 6 mm at {nc}: {:.2} % from the MPIE (Hallén {h:?}, MPIE {m:?})",
            100.0 * d
        );
    }
    let (stepped_gap, ..) = gap(0.006, 0.003, 100, 201);
    let (control_gap, ..) = gap(0.006, 0.006, 100, 201);
    assert!(
        (stepped_gap - control_gap).abs() < 0.002,
        "6 / 3 / 6 mm at 201: {:.2} % from the MPIE, the uniform 6 mm control {:.2} %",
        100.0 * stepped_gap,
        100.0 * control_gap
    );
}

/// The same D/a at another radius: 0.5 / 1 / 0.5 mm, six times thinner, at 603
/// centre segments (4.1 radii of the thicker wire per segment). Before: Hallén
/// 74.376 + j1.397 against the MPIE's 74.134 - j2.024, 3.4 ohm; with the
/// observer's radius 74.131 - j2.076.
#[test]
fn a_thin_radius_step_at_the_same_segment_to_radius_ratio() {
    let deck = stepped(302, 603, 0.0005, 0.001);
    let m = z(&deck, MPIE);
    for basis in [PULSE, LINEAR] {
        let h = z(&deck, basis);
        assert!(dist(h, m) < 0.2, "{basis:?}: {h:?} vs the MPIE {m:?}");
    }
}

/// An L of two 2.5 m arms of radii `r1` and `r2`, 181 segments each, fed at the
/// middle of the first, at 29.9 MHz.
fn bent(r1: f64, r2: f64) -> String {
    format!(
        "CE\nGW 1 181 0 0 0 2.5 0 0 {r1}\nGW 2 181 2.5 0 0 2.5 0 2.5 {r2}\nGE 0\n\
         EX 0 1 91 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
    )
}

/// The corner term's copy of the rule: an L of two 2.5 m arms at 29.9 MHz, 181
/// segments each, one 3 mm and one 6 mm (2.3 radii of the thicker wire per
/// segment), fed at the middle of the first arm. The arms are perpendicular, so
/// the Hallén element between them is zero and only the corner term reads a
/// radius. Before, R: 85.302 against the MPIE's 83.685 (3 / 6 mm), 81.947
/// against 82.978 (6 / 3 mm); with the observer's radius 83.926 and 83.235.
#[test]
fn a_bend_between_unequal_radii_tracks_the_mpie_in_r() {
    for (r1, r2) in [(0.003, 0.006), (0.006, 0.003)] {
        let deck = bent(r1, r2);
        let (h, m) = (z(&deck, PULSE), z(&deck, MPIE));
        assert!(
            (h.0 - m.0).abs() < 0.5,
            "{r1} / {r2} m: Hallén {h:?} vs the MPIE {m:?}"
        );
    }
}

/// The same steps in the linear basis, against the MPIE.
///
/// The limits of the two pulse tests above (1 % and 0.5 ohm) are not the linear
/// basis's: linear and the MPIE differ by about 1.3 % on a UNIFORM 6 mm wire at 2 to
/// 10 radii a segment, more on thicker wire, so on the 6 mm sections those limits
/// would judge the wire and not the step (FND-524). The step is held to a uniform
/// control instead, and the control to nec2c, which has no step to be wrong on: the
/// control alone would pass if both drifted together.
///
/// Measured: 6 / 3 / 6 mm 1.53 / 1.29 % at 81 / 201 against the uniform wire's 1.46 /
/// 1.32 %; 3 / 6 / 3 mm 0.76, 0.55, 0.34 %.
#[test]
fn a_radius_step_in_the_linear_basis_is_as_near_the_mpie_as_a_uniform_wire() {
    let gap = |r_out: f64, r_in: f64, no: u32, nc: u32| {
        let deck = stepped(no, nc, r_out, r_in);
        let m = z(&deck, MPIE);
        dist(z(&deck, LINEAR), m) / m.0.hypot(m.1)
    };
    for (no, nc) in [(40, 81), (100, 201)] {
        let (step, control) = (gap(0.006, 0.003, no, nc), gap(0.006, 0.006, no, nc));
        assert!(
            (step - control).abs() < 0.002,
            "6 / 3 / 6 mm at {nc}: {:.2} % from the MPIE, the uniform 6 mm control {:.2} %",
            100.0 * step,
            100.0 * control
        );
    }
    let mut prev = f64::INFINITY;
    for (no, nc) in [(10, 21), (40, 81), (100, 201)] {
        let d = gap(0.003, 0.006, no, nc);
        assert!(
            d < prev,
            "3 / 6 / 3 mm at {nc}: {:.2} % from the MPIE, {:.2} % before",
            100.0 * d,
            100.0 * prev
        );
        prev = d;
    }
    assert!(prev < 0.005, "3 / 6 / 3 mm at 201: {:.2} %", 100.0 * prev);
}

/// A step against a reference that is no antenna program (FND-572): a dipole far shorter
/// than a wave has the reactance of its capacitance, and that is electrostatics. A 2 m
/// dipole at 3 MHz, the inner half of each arm 1 mm, the outer half thicker, over the same
/// dipole in 1 mm: surface charge on tubes, end caps and the step's ring-shaped face, free
/// to jump at the step, 120 bands an arm half, 10 mm gap, gives the first number of each
/// row. nec2c gives the second (13 mm pieces), and moves with the mesh.
#[test]
fn a_radius_step_has_the_capacitance_of_electrostatics() {
    let x = |a1: f64, a2: f64, m| {
        let deck = format!(
            "CE\nGW 1 81 0 0 -.5 0 0 .5 {a1}\nGW 2 40 0 0 -1 0 0 -.5 {a2}\n\
             GW 3 40 0 0 .5 0 0 1 {a2}\nGE 0\nEX 0 1 41 0 1 0\nFR 0 1 0 0 3 0\nEN\n"
        );
        z(&deck, m).1
    };
    for m in [LINEAR, MPIE] {
        let uniform = x(0.001, 0.001, m);
        for (outer, statics, nec2c) in [
            (0.002, 0.942, 0.991),
            (0.003, 0.903, 0.987),
            (0.005, 0.850, 0.982),
        ] {
            let got = x(0.001, outer, m) / uniform;
            assert!(
                (got / statics - 1.0).abs() < 0.005,
                "{m:?}, outer halves {outer} m: {got:.4} of the uniform dipole's reactance, \
                 electrostatics {statics}, nec2c {nec2c}"
            );
        }
    }
}

/// The uniform control above against nec2c 1.3.1 with its extended kernel (`EK 0`): a
/// 5 m, 6 mm dipole at 43 and 163 segments, within 1 % (measured 0.70 and 0.52 %).
///
/// 403 segments (2.1 radii each) is left out, because nec2c is no reference there: its
/// two kernels differ by 0.6 ohm, 84.018 + j45.125 extended and 84.288 + j45.669 thin,
/// where the linear basis gives 84.818 + j45.720 (1.05 % and 0.56 %).
#[test]
fn a_uniform_thick_wire_in_the_linear_basis_is_near_nec2c() {
    for (n, r, x) in [(43, 83.017, 44.857), (163, 83.753, 45.330)] {
        let deck = format!(
            "CE\nGW 1 {n} 0 0 -2.5 0 0 2.5 0.006\nGE 0\nEX 0 1 {} 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n",
            (n + 1) / 2
        );
        let h = z(&deck, LINEAR);
        let d = dist(h, (r, x)) / f64::hypot(r, x);
        assert!(
            d < 0.01,
            "{n} segments: {h:?}, {:.2} % from nec2c",
            100.0 * d
        );
    }
}

/// The L in the linear basis: its distance from the MPIE in R is the mean of the two
/// uniform L's, one of each arm's radius, within 0.2 % of the magnitude of Z (0.17 ohm).
///
/// The first control tried, the L with both arms 6 mm alone, FAILED at that same
/// margin, chosen before the run: 3 / 6 and 6 / 3 mm are 0.247 and 0.196 ohm from it,
/// on the MPIE's side. The mean was then fixed as the control and confirmed on arms not
/// solved before, 2 / 5 and 5 / 2 mm: 0.024 and 0.009 ohm (0.041 and 0.010 for 3 / 6
/// and 6 / 3).
#[test]
fn a_bend_between_unequal_radii_in_the_linear_basis_is_between_its_uniform_controls() {
    let from_mpie = |r1: f64, r2: f64| {
        let deck = bent(r1, r2);
        let m = z(&deck, MPIE);
        (z(&deck, LINEAR).0 - m.0, m.0.hypot(m.1))
    };
    for (a, b) in [(0.003, 0.006), (0.002, 0.005)] {
        let control = (from_mpie(a, a).0 + from_mpie(b, b).0) / 2.0;
        for (r1, r2) in [(a, b), (b, a)] {
            let (dr, magnitude) = from_mpie(r1, r2);
            assert!(
                (dr - control).abs() < 0.002 * magnitude,
                "{r1} / {r2} m: R {dr:.3} ohm from the MPIE, the uniform L's {control:.3}"
            );
        }
    }
}
