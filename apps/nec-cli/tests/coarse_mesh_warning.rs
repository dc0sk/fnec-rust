// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-504 — a coarse mesh is less exact: a 1 λ wire in 5 segments reads its admittance
//! 2 % off in the default basis (17 % until FND-588), 4 % in the MPIE and 45 % in the pulse basis (against each
//! one's own 501-segment value). One warning line, once per run, when at the run's
//! highest usable frequency any segment of the deck's own mesh is longer than
//! λ/20 (a scope boundary, user, 2026-12-19). Every solver, every frontend.
//!
//! λ at 14 MHz is 21.413747 m, so a λ/2 dipole is ±5.353437 m (rounded up: a
//! wire of 10 such segments is 20 per wavelength plus 5e-8, which the rule's
//! tolerance keeps unwarned).

use std::io::Write;
use std::process::{Command, Output};

mod common;

const TAG: &str = "coarse mesh:";
const FR14: &str = "FR 0 1 0 0 14 0";

/// A λ/2 dipole at 14 MHz of `n` segments on tag 1, fed at segment `(n + 1) / 2`.
fn dipole(n: usize, half: f64, fr: &str) -> String {
    format!(
        "CM coarse-mesh dipole\nCE\nGW 1 {n} 0 0 -{half:.6} 0 0 {half:.6} 0.001\nGE 0\n\
         EX 0 1 {} 0 1 0\n{fr}\nEN\n",
        n.div_ceil(2)
    )
}

const HALF: f64 = 5.353437;

fn fnec_in(dir: &common::TempDir, args: &[&str], deck: &str) -> Output {
    let path = dir.join("deck.nec");
    std::fs::write(&path, deck).expect("write deck");
    Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .arg(&path)
        .output()
        .expect("run fnec")
}

/// Runs `fnec <args> --exec cpu <deck>`, requires success, returns stderr.
fn stderr_of(args: &[&str], deck: &str) -> String {
    let dir = common::TempDir::new("coarse-mesh");
    let mut all = args.to_vec();
    all.extend(["--exec", "cpu"]);
    let out = fnec_in(&dir, &all, deck);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "fnec failed:\n{stderr}");
    stderr
}

fn coarse(stderr: &str) -> Vec<&str> {
    stderr.lines().filter(|l| l.contains(TAG)).collect()
}

/// Test 1: a λ/2 dipole of 9 segments (18 per wavelength) is warned, with the
/// numbers; at 11 (22 per wavelength) it is not.
#[test]
fn a_dipole_of_nine_segments_is_warned_and_of_eleven_is_not() {
    let stderr = stderr_of(&[], &dipole(9, HALF, FR14));
    let lines = coarse(&stderr);
    assert_eq!(lines.len(), 1, "{stderr}");
    let l = lines[0];
    assert!(
        l.starts_with("warning: coarse mesh: tag 1 segment 1 is "),
        "{l}"
    );
    for want in [
        "0.056 λ long",
        "at 14.000 MHz",
        "9 of the deck's 9 segments are longer than λ/20",
        "(FND-504)",
        "use at least 10 segments on tag 1",
    ] {
        assert!(l.contains(want), "missing {want:?} in {l}");
    }
    assert!(
        l.ends_with("use at least 10 segments on tag 1"),
        "no frontend-specific remedy: {l}"
    );
    assert_eq!(
        coarse(&stderr_of(&[], &dipole(11, HALF, FR14))),
        Vec::<&str>::new()
    );
}

/// Test 2: exactly 20 per wavelength to six decimals is not coarse; the same wire
/// 0.1 % longer is.
#[test]
fn twenty_per_wavelength_to_six_decimals_is_not_warned_and_longer_is() {
    assert_eq!(
        coarse(&stderr_of(&[], &dipole(10, HALF, FR14))),
        Vec::<&str>::new()
    );
    let stderr = stderr_of(&[], &dipole(10, HALF * 1.001, FR14));
    let lines = coarse(&stderr);
    assert_eq!(lines.len(), 1, "{stderr}");
    assert!(lines[0].contains("10 of the deck's 10"), "{}", lines[0]);
}

/// Test 3: only the free-end segment is coarse — one 0.06 λ segment on its own
/// `GW`, collinear with a fine wire. The Hallén geometry cuts it in three, so the
/// rule must read the deck's mesh to see it.
#[test]
fn a_coarse_free_end_segment_alone_is_warned() {
    let joint = -HALF + 0.06 * 21.413747;
    let deck = format!(
        "CM one coarse end segment\nCE\nGW 1 1 0 0 -{HALF:.6} 0 0 {joint:.6} 0.001\n\
         GW 2 21 0 0 {joint:.6} 0 0 {HALF:.6} 0.001\nGE 0\nEX 0 2 10 0 1 0\n{FR14}\nEN\n"
    );
    for solver in ["hallen", "mpie"] {
        let stderr = stderr_of(&["--solver", solver], &deck);
        let lines = coarse(&stderr);
        assert_eq!(lines.len(), 1, "{solver}: {stderr}");
        for want in [
            "tag 1 segment 1 is 0.060 λ",
            "1 of the deck's 22 segments",
            "at least 2 segments on tag 1",
        ] {
            assert!(
                lines[0].contains(want),
                "{solver}: missing {want:?}: {}",
                lines[0]
            );
        }
    }
}

/// Test 4: judged at the run's highest frequency, which `--sweep-config` replaces.
#[test]
fn the_mesh_is_judged_at_the_runs_highest_frequency() {
    // 15 segments: λ/30 at 14 MHz, λ/15 at 28.
    let none = stderr_of(&[], &dipole(15, HALF, FR14));
    assert_eq!(coarse(&none), Vec::<&str>::new(), "{none}");

    let up = stderr_of(&[], &dipole(15, HALF, "FR 0 2 0 0 14 14"));
    let lines = coarse(&up);
    assert_eq!(lines.len(), 1, "{up}");
    assert!(lines[0].contains("at 28.000 MHz"), "{}", lines[0]);

    let dir = common::TempDir::new("coarse-mesh-sweep");
    let sweep = |mhz: &str| {
        let p = dir.join(format!("sweep-{mhz}.toml"));
        std::fs::write(&p, format!("[frequency]\npoints_mhz = [{mhz}]\n")).expect("write");
        p
    };
    let run = |fr: &str, points: &str| {
        let s = sweep(points);
        let args = [
            "--exec",
            "cpu",
            "--sweep-config",
            s.to_str().expect("utf-8"),
        ];
        let out = fnec_in(&dir, &args, &dipole(15, HALF, fr));
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "{stderr}");
        stderr
    };
    // The deck's FR 28 never runs: the sweep's 14 MHz does.
    let replaced = run("FR 0 1 0 0 28 0", "14.0");
    assert_eq!(coarse(&replaced), Vec::<&str>::new(), "{replaced}");
    // And the reverse: the sweep tops out at 28 MHz.
    let topped = run(FR14, "14.0, 21.0, 28.0");
    let lines = coarse(&topped);
    assert_eq!(lines.len(), 1, "{topped}");
    assert!(lines[0].contains("at 28.000 MHz"), "{}", lines[0]);
}

/// Test 5: once per run on both solvers, however many points.
#[test]
fn a_sweep_is_warned_once_on_each_solver() {
    for solver in ["hallen", "mpie"] {
        let stderr = stderr_of(&["--solver", solver], &dipole(9, HALF, "FR 0 3 0 0 13 0.5"));
        let lines = coarse(&stderr);
        assert_eq!(lines.len(), 1, "{solver}: {stderr}");
        assert!(lines[0].contains("at 14.000 MHz"), "{}", lines[0]);
    }
}

/// Test 6: `converge` judges each mesh it solves: the deck's coarse one, not
/// the three-times-finer one.
#[test]
fn converge_warns_on_the_coarse_mesh_only() {
    let dir = common::TempDir::new("coarse-mesh-converge");
    let out = fnec_in(
        &dir,
        &["converge", "--factors", "1,3"],
        &dipole(9, HALF, FR14),
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    let lines = coarse(&stderr);
    assert_eq!(lines.len(), 1, "{stderr}");
    assert!(
        lines[0].starts_with("mesh 1x: warning: coarse mesh"),
        "{}",
        lines[0]
    );
    assert!(
        !stderr
            .lines()
            .any(|l| l.starts_with("mesh 3x:") && l.contains(TAG)),
        "{stderr}"
    );
}

/// What the fake `ssh` does with `ssh -o … -o … -- <host> <binary> worker --stdio`:
/// drop the options, the `--` and the destination, then run the command locally.
const FAKE_SSH: &str = "#!/bin/sh\n\
    while [ \"$1\" = \"-o\" ]; do shift 2; done\n\
    if [ \"$1\" = \"--\" ]; then shift; fi\n\
    shift\n\
    exec \"$@\"\n";

/// Test 7: `--hosts` with a local stdio worker: the line once, from the
/// controller, before any host is contacted.
#[cfg(unix)]
#[test]
fn a_distributed_run_is_warned_once_by_the_controller() {
    let dir = common::TempDir::new("coarse-mesh-hosts");
    std::fs::write(dir.join("dipole.nec"), dipole(9, HALF, "FR 0 3 0 0 13 0.5"))
        .expect("write deck");
    std::fs::write(
        dir.join("hosts.toml"),
        format!(
            "[[worker]]\nhostname = \"local\"\nbinary_path = \"{}\"\n",
            env!("CARGO_BIN_EXE_fnec")
        ),
    )
    .expect("write hosts.toml");
    {
        let staged = dir.join("ssh.staging");
        let mut f = std::fs::File::create(&staged).expect("create fake ssh");
        f.write_all(FAKE_SSH.as_bytes()).expect("write fake ssh");
        f.sync_all().expect("sync fake ssh");
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o755))
            .expect("chmod fake ssh");
        drop(f);
        std::fs::rename(&staged, dir.join("ssh")).expect("stage fake ssh");
    }
    let path = format!(
        "{}:{}",
        dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--hosts")
        .arg(dir.join("hosts.toml"))
        .arg(dir.join("dipole.nec"))
        .env("PATH", path)
        .output()
        .expect("run fnec --hosts");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stderr}");
    assert_eq!(
        stdout.lines().filter(|l| l.starts_with("Z ")).count(),
        3,
        "the worker solved the sweep:\n{stdout}"
    );
    let lines = coarse(&stderr);
    assert_eq!(lines.len(), 1, "{stderr}");
    assert!(lines[0].starts_with("warning: coarse mesh"), "{}", lines[0]);
}

fn resonance(dir: &common::TempDir, toml: &str) -> String {
    let p = dir.join("search.nec.toml");
    std::fs::write(&p, toml).expect("write search");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["sweep", "--resonance"])
        .arg(&p)
        .output()
        .expect("run fnec sweep --resonance");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{stderr}");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("CONVERGED true"),
        "{stderr}"
    );
    stderr
}

const INFO: &str = "info: the mesh at the result is not coarse; the coarse-mesh warning \
                    above described the first trial";

/// Test 10: the search changes the geometry, so the verdict at the result is
/// printed when it differs from the first trial's.
#[test]
fn a_resonance_search_reports_the_mesh_at_its_result() {
    let dir = common::TempDir::new("coarse-mesh-resonance");
    // 9 segments: the first trial (half-length 4.5, 18 per 0.9 λ…) is under
    // λ/20 per segment, the resonant half-length (≈ 5.1 m) over it.
    let fine_then_coarse = "[search]\nvar = \"H\"\nlo = 4.5\nhi = 6.0\n\
        target_reactance_ohm = 0.0\ntolerance_ohm = 0.5\nmax_iter = 50\n\n[deck]\n\
        template = \"\"\"\nGW 1 9 0 0 -$H 0 0 $H 0.001\nGE 0\nEX 0 1 5 0 1 0\n\
        FR 0 1 0 0 14 0\nEN\n\"\"\"\n";
    let stderr = resonance(&dir, fine_then_coarse);
    let lines = coarse(&stderr);
    assert_eq!(lines.len(), 1, "only the result's verdict: {stderr}");
    assert!(lines[0].starts_with("warning: coarse mesh"), "{}", lines[0]);
    assert!(!stderr.contains(INFO), "{stderr}");

    // The reverse: a dipole of 10 segments from z = V to −V (its lower half
    // reflected by GX), V from −6 to −4.5. The first trial is 1.2 m per segment,
    // the resonant one about 1.03 m, under λ/20 = 1.0707 m.
    let coarse_then_fine = "[search]\nvar = \"V\"\nlo = -6.0\nhi = -4.5\n\
        target_reactance_ohm = 0.0\ntolerance_ohm = 0.5\nmax_iter = 50\n\n[deck]\n\
        template = \"\"\"\nGW 1 5 0 0 $V 0 0 0 0.001\nGX 1 001\nGE 0\nEX 0 1 5 0 1 0\n\
        FR 0 1 0 0 14 0\nEN\n\"\"\"\n";
    let stderr = resonance(&dir, coarse_then_fine);
    let lines = coarse(&stderr);
    assert_eq!(lines.len(), 1, "the first trial's warning only: {stderr}");
    assert!(stderr.contains(INFO), "{stderr}");
}

/// FND-505's T deck: `n` segments of λ/2n at 14 MHz, each end segment split into
/// a tip piece `1 / q` of it and the rest, one `GW` per piece, fed at the centre.
fn t_deck(n: usize, q: f64) -> String {
    let d0 = 21.413747 / 2.0 / n as f64;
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
        deck += &format!("GW {} 1 0 0 {a:.12} 0 0 {b:.12} 0.001\n", k + 1);
        if *a < 0.0 && 0.0 < *b {
            feed = k + 1;
        }
    }
    deck + &format!("GE 0\nEX 0 {feed} 1 0 1 0\n{FR14}\nEN\n")
}

/// Test 11: beside #796's short-tip caveat, which is unchanged.
#[test]
fn the_short_tip_caveat_and_the_coarse_mesh_warning_are_independent() {
    let tips = |s: &str| s.lines().filter(|l| l.contains("(FND-505)")).count();
    let fine = stderr_of(&["--hallen-basis", "pulse"], &t_deck(11, 27.0));
    assert_eq!(tips(&fine), 2, "{fine}");
    assert_eq!(coarse(&fine), Vec::<&str>::new(), "{fine}");
    let both = stderr_of(&["--hallen-basis", "pulse"], &t_deck(9, 27.0));
    assert_eq!(tips(&both), 2, "{both}");
    assert_eq!(coarse(&both).len(), 1, "{both}");
}

/// Test 12: no frequency, or a geometry that is refused: no line and no panic.
#[test]
fn no_frequency_or_a_refused_geometry_gives_no_line() {
    let dir = common::TempDir::new("coarse-mesh-none");
    let no_fr = "CM no FR\nCE\nGW 1 9 0 0 -5.353437 0 0 5.353437 0.001\nGE 0\nEX 0 1 5 0 1 0\nEN\n";
    let zero_len = "CM zero-length wire\nCE\nGW 1 9 0 0 0 0 0 0 0.001\nGE 0\nEX 0 1 5 0 1 0\n\
                    FR 0 1 0 0 14 0\nEN\n";
    for deck in [no_fr, zero_len] {
        let out = fnec_in(&dir, &["--exec", "cpu"], deck);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(coarse(&stderr), Vec::<&str>::new(), "{stderr}");
        assert!(!stderr.contains("panicked"), "{stderr}");
    }
}
