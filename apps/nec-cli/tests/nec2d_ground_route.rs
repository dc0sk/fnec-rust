// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// The NEC-2D report over a finite ground.
//
// FND-286: `--ground-solver sommerfeld` corrects the feedpoint impedance alone (a
// one-port ΔZ on the reflection-coefficient solve); NEC-2's feed row derives Z
// from V and I, and the currents, power and pattern are the uncorrected solve's.
// No NEC-2D block of that run can be self-consistent, so `--output-format nec2d`
// refuses the request — and only the request: the MPIE (which puts the surface
// wave into the whole solve), free space and the plain run still print. A text run
// that applied the correction says once that its V and I are not the corrected
// solve's (decision D1).
//
// FND-303: the report's ENVIRONMENT block echoes the ground the solve uses — a
// negative σ is NEC-2's ε'' form, which nec2c prints as 3.950E-03 S/m and
// 13 − j5 for `GN 0 0 0 0 13 -5` at 14.2 MHz.
//
// nec2c 1.3.1 references, run on the decks below (GN 0 swapped for GN 2 for the
// Sommerfeld truth):
//   GN 2 0 0 0 13 0.005, dipole 0.528 m up, 14.2 MHz: Z = 87.797 + j68.626
//   GN 0 0 0 0 13 -5:    CONDUCTIVITY 3.950E-03, COMPLEX DIELECTRIC CONSTANT 1.3000E+01-5.0000E+00j
//   GN 0 0 0 0 13 0.005: CONDUCTIVITY 5.000E-03, COMPLEX DIELECTRIC CONSTANT 1.3000E+01-6.3296E+00j

use std::process::{Command, Output};

mod common;

/// A λ/2 dipole 0.025 λ over a finite ground (`som_low`, FND-286's deck).
const SOM_LOW: &str = "CE\nGW 1 21 -5.278 0 0.528 5.278 0 0.528 0.001\nGE 0\n\
                       GN 2 0 0 0 13 0.005\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\n\
                       RP 0 3 1 1000 0 0 30 0\nEN\n";
/// The same dipole in free space.
const FREE: &str = "CE\nGW 1 21 -5.278 0 0.528 5.278 0 0.528 0.001\nGE 0\n\
                    EX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nRP 0 3 1 1000 0 0 30 0\nEN\n";
/// The same wire bent into an apex-fed inverted V: the correction declines it.
const BENT: &str = "CE\nGW 1 10 -3.732 0 1.056 0 0 4.788 0.001\n\
                    GW 2 10 0 0 4.788 3.732 0 1.056 0.001\nGE 0\nGN 0 0 0 0 13 0.005\n\
                    EX 0 1 10 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
/// `SOM_LOW` at three frequencies, for "once per run".
const SOM_SWEEP: &str = "CE\nGW 1 21 -5.278 0 0.528 5.278 0 0.528 0.001\nGE 0\n\
                         GN 0 0 0 0 13 0.005\nEX 0 1 11 0 1 0\nFR 0 3 0 0 14.0 0.1\nEN\n";

const NEC2C_GN2: (f64, f64) = (87.797, 68.626);
/// The same on 15 times the pieces, where nec2c has nearly settled (88.38 + j69.15 at 3 times).
const NEC2C_GN2_REFINED: (f64, f64) = (88.70, 69.47);
const INFO: &str = "info: --ground-solver sommerfeld: Z includes the surface-wave correction";

fn fnec(test: &str, deck: &str, args: &[&str]) -> Output {
    let deck = common::TempDeck::new(
        &format!("fnec-nec2d-ground-{test}-{}.nec", std::process::id()),
        deck,
    );
    Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu"])
        .args(args)
        .arg(deck.path())
        .output()
        .expect("runs fnec")
}

/// The numbers of a NEC-2D line; Fortran's `E` fields run together when the next
/// is negative, so a sign after a digit starts a new number.
fn fortran_numbers(line: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let mut tok = String::new();
    let mut prev = ' ';
    for c in line.chars() {
        let split = c.is_whitespace() || ((c == '-' || c == '+') && prev.is_ascii_digit());
        if split && !tok.is_empty() {
            out.push(tok.parse().unwrap_or(f64::NAN));
            tok.clear();
        }
        if !c.is_whitespace() {
            tok.push(c);
        }
        prev = c;
    }
    if !tok.is_empty() {
        out.push(tok.parse().unwrap_or(f64::NAN));
    }
    out
}

/// The NEC-2D feed row of segment `1 11`: V, I and Z as complex pairs.
fn nec2d_feed(stdout: &str) -> [(f64, f64); 3] {
    let row = stdout
        .lines()
        .skip_while(|l| !l.contains("ANTENNA INPUT PARAMETERS"))
        .map(fortran_numbers)
        .find(|n| n.len() >= 8 && n[0] == 1.0 && n[1] == 11.0)
        .unwrap_or_else(|| panic!("no feed row:\n{stdout}"));
    [(row[2], row[3]), (row[4], row[5]), (row[6], row[7])]
}

fn within(got: (f64, f64), want: (f64, f64), rel: f64) -> bool {
    let d = ((got.0 - want.0).powi(2) + (got.1 - want.1).powi(2)).sqrt();
    d <= rel * (want.0.powi(2) + want.1.powi(2)).sqrt()
}

fn text(out: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The correction after the solve, which is the pulse basis's (FND-526).
const PULSE: [&str; 4] = ["--ground-solver", "sommerfeld", "--hallen-basis", "pulse"];

/// The default basis has the surface wave in the solve, so its report prints and holds
/// together: Z = V/I, on nec2c's value at nine times the mesh, 88.646 + j69.406 (FND-526).
#[test]
fn nec2d_of_the_solve_with_the_surface_wave_holds_together() {
    let args = ["--ground-solver", "sommerfeld", "--output-format", "nec2d"];
    let (stdout, stderr) = text(&fnec("solved", SOM_LOW, &args));
    let [v, i, z] = nec2d_feed(&stdout);
    let den = i.0 * i.0 + i.1 * i.1;
    let vi = ((v.0 * i.0 + v.1 * i.1) / den, (v.1 * i.0 - v.0 * i.1) / den);
    assert!(within(z, vi, 1e-4), "Z {z:?} is not V/I {vi:?}: {stderr}");
    assert!(within(z, (88.646, 69.406), 3e-3), "{z:?}");
}

/// The report names the ground that was solved, NEC-2's two headings: over `GN 0` a solve
/// with the surface wave reads 88.6 Ω and the reflection coefficient's 30.9, a factor of
/// two in the power. One too long a segment, and the solve takes the simpler ground. As
/// 4nec2's kernel (`--deck-bytes`) the deck's digit says which, as it does to NEC-2.
#[test]
fn nec2d_heads_the_ground_that_was_solved() {
    let coarse = SOM_LOW
        .replace("GW 1 21", "GW 1 3")
        .replace("EX 0 1 11", "EX 0 1 1");
    let kernel = &["--deck-bytes"][..];
    // Over `GN 2` that solve is no answer, and is refused, as the kernel too.
    for args in [&[][..], kernel] {
        let args = [args, &["--output-format", "nec2d"]].concat();
        let (stdout, stderr) = text(&fnec("coarse", &coarse, &args));
        assert!(stdout.is_empty(), "{stdout}");
        assert!(
            stderr.contains("error: --output-format nec2d: the deck asks for a Sommerfeld ground"),
            "{stderr}"
        );
        assert!(stderr.contains("more segments"), "{stderr}");
    }
    let coarse = coarse.replace("GN 2", "GN 0");
    let digit_0 = SOM_LOW.replace("GN 2", "GN 0");
    assert!(digit_0.contains("GN 0") && SOM_LOW.contains("GN 2"));
    // Of two `GN` cards the last is the ground.
    let two =
        |deck: &str, first: &str| deck.replace("GN ", &format!("GN {first} 0 0 0 13 0.005\nGN "));
    let (ends_2, ends_0) = (two(SOM_LOW, "0"), two(&digit_0, "2"));
    for (deck, args, sommerfeld) in [
        (ends_2.as_str(), kernel, true),
        (&ends_0, kernel, false),
        (SOM_LOW, &[][..], true),
        (&digit_0, &[][..], true),
        (SOM_LOW, &["--solver", "mpie"][..], true),
        (&digit_0, &["--ground-solver", "rcm"][..], false),
        (&coarse, &[][..], false),
        (SOM_LOW, kernel, true),
        (&digit_0, kernel, false),
    ] {
        let args = [args, &["--output-format", "nec2d"]].concat();
        let (stdout, stderr) = text(&fnec("heading", deck, &args));
        let has = |s: &str| stdout.matches(s).count();
        let found = (
            has("FINITE GROUND.  SOMMERFELD SOLUTION"),
            has("FINITE GROUND.  REFLECTION COEFFICIENT APPROXIMATION"),
        );
        let want = (usize::from(sommerfeld), usize::from(!sommerfeld));
        assert_eq!(found, want, "{args:?}: {stderr}");
    }
}

/// NEC-2 solves `GN 2` as Sommerfeld's ground, so a run asked for the simpler one does not
/// print it; `GN 0` in the same words does.
#[test]
fn nec2d_refuses_a_sommerfeld_ground_solved_without_the_wave() {
    for args in [["--ground-solver", "rcm"], ["--hallen-basis", "pulse"]] {
        let args = [&args[..], &["--output-format", "nec2d"]].concat();
        let (stdout, stderr) = text(&fnec("gn2-rcm", SOM_LOW, &args));
        assert!(stdout.is_empty(), "{stdout}");
        assert!(stderr.contains("asks for a Sommerfeld ground"), "{stderr}");
        let (stdout, stderr) = text(&fnec("gn0-rcm", &SOM_LOW.replace("GN 2", "GN 0"), &args));
        assert!(stdout.contains("ANTENNA INPUT PARAMETERS"), "{stderr}");
    }
}

/// FND-286: the request is refused before anything is solved — no partial block.
#[test]
fn nec2d_refuses_the_sommerfeld_correction_over_a_finite_ground() {
    let out = fnec(
        "refused",
        SOM_LOW,
        &[&PULSE[..], &["--output-format", "nec2d"]].concat(),
    );
    let (stdout, stderr) = text(&out);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stdout.is_empty(), "a refused run printed:\n{stdout}");
    assert!(stderr.contains("FND-286"), "{stderr}");
    assert!(
        stderr.contains("--solver mpie"),
        "the remedy is named: {stderr}"
    );
}

/// Negative control: the MPIE puts the surface wave into the whole solve, so its
/// NEC-2D block is self-consistent (Z = V/I) and matches nec2c's Sommerfeld truth.
#[test]
fn nec2d_under_the_mpie_carries_the_surface_wave_and_is_not_refused() {
    let out = fnec(
        "mpie",
        SOM_LOW,
        &[
            "--solver",
            "mpie",
            "--ground-solver",
            "sommerfeld",
            "--output-format",
            "nec2d",
        ],
    );
    let (stdout, stderr) = text(&out);
    assert!(out.status.success(), "{stderr}");
    let [v, i, z] = nec2d_feed(&stdout);
    // Z = V / I, to the E12.5 print precision.
    let den = i.0 * i.0 + i.1 * i.1;
    let vi = ((v.0 * i.0 + v.1 * i.1) / den, (v.1 * i.0 - v.0 * i.1) / den);
    assert!(within(z, vi, 1e-4), "Z {z:?} is not V/I {vi:?}");
    // Measured 88.782 + j69.177, 0.3 % off (FND-527).
    assert!(
        within(z, NEC2C_GN2_REFINED, 0.005),
        "Z {z:?} vs nec2c GN 2 {NEC2C_GN2_REFINED:?}"
    );
}

/// Negative control: over free space there is nothing to correct, so the flag is
/// not a request and the report prints.
#[test]
fn nec2d_with_the_flag_over_free_space_is_not_refused() {
    let out = fnec(
        "free",
        FREE,
        &["--ground-solver", "sommerfeld", "--output-format", "nec2d"],
    );
    let (stdout, stderr) = text(&out);
    assert!(out.status.success(), "{stderr}");
    assert!(!stderr.contains("FND-286"), "{stderr}");
    let _ = nec2d_feed(&stdout);
}

/// Negative control: `--ground-solver rcm` prints the reflection-coefficient solve. A
/// self-pin (fnec's normal-incidence Γ is not nec2c GN 0's angle-dependent one,
/// the known GN 0 "Partial" row) — what it proves is that the run is not refused
/// and is the rcm solve, V/I = Z.
#[test]
fn nec2d_of_the_rcm_solve_prints_it() {
    let args = ["--ground-solver", "rcm", "--output-format", "nec2d"];
    let out = fnec("plain", &SOM_LOW.replace("GN 2", "GN 0"), &args);
    let (stdout, stderr) = text(&out);
    assert!(out.status.success(), "{stderr}");
    let [_, _, z] = nec2d_feed(&stdout);
    // 30.7018 + j34.1489 until the linear basis became the default (FND-504),
    // 30.8419 + j36.6731 until FND-529's current at a wire's tip, 30.8746 + j37.2075 until
    // FND-588's width of the gap.
    assert!(within(z, (30.9206, 37.2363), 1e-4), "Z {z:?}");
    assert!(
        stdout.contains("HALLEN/MPIE FORMULATION (LINEAR BASIS)"),
        "{stdout}"
    );
}

/// D1 of FND-286: a run whose Z carries the correction says, once, that V, I, the
/// currents and the pattern do not; a declined request and an rcm run do not say it.
#[test]
fn an_applied_correction_says_once_that_v_and_i_are_the_rcm_solves() {
    let (stdout, stderr) = text(&fnec("info-applied", SOM_LOW, &PULSE));
    assert_eq!(stderr.matches(INFO).count(), 1, "{stderr}");
    // The row it describes: Z corrected, within 2 % of nec2c GN 2, and I as solved. 1.5 %
    // until FND-529: refined, nec2c goes to 88.9 + j69.7 and this correction to 87.6 +
    // j70.6, 1.6 Ω apart, where over perfect ground the two are 0.1 Ω apart.
    let row: Vec<f64> = stdout
        .lines()
        .skip_while(|l| !l.starts_with("TAG SEG V_RE"))
        .nth(1)
        .expect("feed row")
        .split_whitespace()
        .map(|t| t.parse().unwrap())
        .collect();
    assert!(within((row[6], row[7]), NEC2C_GN2, 0.02), "{row:?}");

    let (_, sweep) = text(&fnec("info-sweep", SOM_SWEEP, &PULSE));
    assert_eq!(
        sweep.matches(INFO).count(),
        1,
        "once per run, not per point:\n{sweep}"
    );

    let (_, declined) = text(&fnec("info-declined", BENT, &PULSE));
    assert!(declined.contains("declined this deck"), "{declined}");
    assert!(!declined.contains(INFO), "{declined}");

    let (_, rcm) = text(&fnec("info-rcm", SOM_LOW, &[]));
    assert!(!rcm.contains(INFO), "{rcm}");
}

/// The ENVIRONMENT block's conductivity and complex dielectric constant.
fn environment(stdout: &str) -> (f64, (f64, f64)) {
    let after = |key: &str| {
        let l = stdout
            .lines()
            .find(|l| l.contains(key))
            .unwrap_or_else(|| panic!("no {key}:\n{stdout}"));
        fortran_numbers(&l[l.find('=').expect("=") + 1..])
    };
    let sigma = after("CONDUCTIVITY=");
    let eps = after("COMPLEX DIELECTRIC CONSTANT=");
    (sigma[0], (eps[0], eps[1]))
}

/// FND-303: a negative σ is echoed as the ground the solve uses, as nec2c prints
/// it; a positive σ (the control) is unchanged.
#[test]
fn nec2d_echoes_a_negative_sigma_ground_as_nec2c_does() {
    let neg = SOM_LOW.replace("GN 2 0 0 0 13 0.005", "GN 0 0 0 0 13 -5");
    let out = fnec("negsig", &neg, &["--output-format", "nec2d"]);
    let (stdout, stderr) = text(&out);
    assert!(out.status.success(), "{stderr}");
    let (sigma, eps) = environment(&stdout);
    assert!((sigma - 3.950e-3).abs() < 5e-7, "conductivity {sigma}");
    assert!(within(eps, (13.0, -5.0), 1e-5), "εc {eps:?}");

    let out = fnec("possig", SOM_LOW, &["--output-format", "nec2d"]);
    let (stdout, stderr) = text(&out);
    assert!(out.status.success(), "{stderr}");
    let (sigma, eps) = environment(&stdout);
    assert!((sigma - 5.0e-3).abs() < 5e-7, "conductivity {sigma}");
    // nec2c's 59.96 for 1/(2π·c·ε0) puts its ε'' at 6.3296; the exact value is
    // 6.3293 — 5e-5 apart, inside this bound.
    assert!(within(eps, (13.0, -6.3296), 1e-4), "εc {eps:?}");
}
