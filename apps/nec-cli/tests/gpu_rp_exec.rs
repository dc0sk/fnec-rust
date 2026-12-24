// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Integration test for `--exec gpu` RP far-field path (PH5-CHK-004 / gate G4).
//!
//! Runs the dipole free-space RP corpus deck twice:
//!   1. `--exec cpu`  — reference
//!   2. `--exec gpu`  — wgpu kernel (or CPU fallback when no adapter available)
//!
//! When a wgpu adapter is present the two gain columns must agree within 0.5 dBi
//! for every row.  When no adapter is available (headless CI) the test verifies
//! that the fallback warning is emitted and the output is still well-formed.

use std::process::Command;

mod common;

/// Parse all GAIN_DB values from fnec stdout.
/// The report prints the pattern section with header:
///   THETA PHI GAIN_DB GAIN_V_DB GAIN_H_DB AXIAL_RATIO
fn parse_gain_total_column(stdout: &str) -> Vec<f64> {
    let mut in_pattern = false;
    let mut values: Vec<f64> = Vec::new();

    for line in stdout.lines() {
        if line.trim_start().starts_with("THETA") && line.contains("GAIN_DB") {
            in_pattern = true;
            continue;
        }
        if in_pattern {
            let parts: Vec<&str> = line.split_whitespace().collect();
            // Data rows: THETA PHI GAIN_DB GAIN_V_DB GAIN_H_DB AXIAL_RATIO
            if parts.len() >= 3 {
                if let (Ok(_theta), Ok(_phi), Ok(gain)) = (
                    parts[0].parse::<f64>(),
                    parts[1].parse::<f64>(),
                    parts[2].parse::<f64>(),
                ) {
                    values.push(gain);
                    continue;
                }
            }
            // Any non-data line (empty or next section header) ends the table.
            if !parts.is_empty() && !values.is_empty() && parts[0].parse::<f64>().is_err() {
                in_pattern = false;
            }
        }
    }
    values
}

/// Run fnec with `args` on the given deck and return (stdout, stderr).
/// Panics if the process fails to spawn or returns non-zero exit.
fn run_fnec(args: &[&str]) -> (String, String) {
    let deck = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../corpus/dipole-freesp-rp-51seg.nec"
    );

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
    // The device solves the pulse basis only: this file names it, so a point here is
    // solved there where there is one.
    cmd.args(["--hallen-basis", "pulse"]);
    for arg in args {
        cmd.arg(arg);
    }
    cmd.arg(deck);

    let out = cmd.output().expect("failed to spawn fnec");

    assert!(
        out.status.success(),
        "fnec exited with {}\nstdout:\n{}\nstderr:\n{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );

    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Gate G4: `--exec gpu` produces well-formed RP output that either matches
/// the CPU reference within 0.5 dBi (real GPU) or emits the fallback warning
/// and still produces output (no adapter).
#[test]
fn exec_gpu_rp_output_matches_cpu_or_falls_back_gracefully() {
    let (cpu_stdout, _cpu_stderr) = run_fnec(&["--exec", "cpu"]);
    // One re-run where a GPU is expected and the device missed (FND-215).
    let attempt = nec_accel::gpu_test::gpu_attempt("G4 RP", || {
        let (stdout, stderr) = run_fnec(&["--exec", "gpu"]);
        // A spot-check decline is deterministic, never a driver miss: fail by name.
        assert!(
            !stderr.contains(common::DEVICE_PATTERN_DECLINE),
            "the device pattern missed the f64 pattern on the corpus dipole:\n{stderr}"
        );
        match common::classify_gpu_stderr(&stderr) {
            common::GpuRun::Missed(why) => Err(common::GpuMiss {
                why,
                stdout,
                stderr,
            }),
            _ => Ok((stdout, stderr)),
        }
    });
    let no_adapter = attempt.is_err();
    let (gpu_stdout, gpu_stderr) = match attempt {
        Ok(run) => run,
        Err(miss) => (miss.stdout, miss.stderr),
    };

    let cpu_gains = parse_gain_total_column(&cpu_stdout);
    let gpu_gains = parse_gain_total_column(&gpu_stdout);

    // Both runs must produce at least one pattern point.
    assert!(
        !cpu_gains.is_empty(),
        "CPU run produced no pattern rows — check deck has RP card"
    );
    assert!(
        !gpu_gains.is_empty(),
        "GPU run produced no pattern rows\nstdout:\n{gpu_stdout}\nstderr:\n{gpu_stderr}"
    );
    assert_eq!(
        cpu_gains.len(),
        gpu_gains.len(),
        "CPU and GPU runs produced different numbers of pattern rows"
    );

    if no_adapter {
        // Fallback to CPU — output must still be present (already asserted above).
        // Just verify the warning was correctly emitted.
        eprintln!("note: no wgpu adapter — fallback path exercised");
    } else {
        // Real GPU path — gains must agree within 0.5 dBi (gate G4 tolerance).
        for (i, (cpu_g, gpu_g)) in cpu_gains.iter().zip(gpu_gains.iter()).enumerate() {
            // Skip rows where CPU is at the -999.99 null sentinel.  At exact-null
            // directions (θ=0°, θ=180°), the GPU f32 shader yields ~-134 dBi rather
            // than -999.99 — both represent zero radiation but differ in the log domain.
            if *cpu_g < -900.0 {
                continue;
            }
            let diff = (cpu_g - gpu_g).abs();
            assert!(
                diff <= 0.5,
                "RP parity failure at row {i}: CPU={cpu_g:.4} dBi  GPU={gpu_g:.4} dBi  |Δ|={diff:.4} dB (limit 0.5)"
            );
        }
    }
}

/// Diagnostic line must show `exec=gpu(cpu-fallback)` when `--exec gpu` is used.
#[test]
fn exec_gpu_diag_line_shows_gpu_exec_mode() {
    let (_stdout, stderr) = run_fnec(&["--exec", "gpu"]);
    common::assert_gpu_exec_label(&stderr, || run_fnec(&["--exec", "gpu"]).1);
}

/// FND-205: over ground the pattern must not take the device's far-field kernel,
/// which is free-space only. It did, on every `--exec gpu` deck, so a vertical
/// dipole over PEC printed −8.62 / −2.56 / +0.67 dBi at θ 20/40/60 where the CPU
/// gives −3.13 / −0.26 / −15.04 (nec2c −3.13 / −0.27 / −15.04), exit 0. Over
/// PEC and over a finite
/// ground `--exec gpu` must now print the CPU's pattern to the digit, and say
/// once that the pattern ran there. (Without an adapter the device arm fell back
/// to the CPU anyway, so in CI the info line is what this pins; on a GPU host the
/// equality pins it too.)
#[test]
fn exec_gpu_pattern_over_ground_is_the_cpu_pattern() {
    for ground in ["GN 1", "GN 2 0 0 0 13 .005"] {
        let deck = common::TempDeck::new(
            &format!(
                "fnec-gpurp-ground-{}-{}",
                ground.len(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ),
            &format!(
                "CE\nGW 1 21 0 0 5 0 0 15 0.001\nGE 1\n{ground}\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nRP 0 4 1 1000 0 0 20 0\nEN\n"
            ),
        );
        let run = |exec: &str| {
            let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
                .args(["--exec", exec, "--hallen-basis", "pulse"])
                .arg(&deck)
                .output()
                .expect("run fnec");
            assert!(
                out.status.success(),
                "{ground} --exec {exec}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            (
                String::from_utf8_lossy(&out.stdout).into_owned(),
                String::from_utf8_lossy(&out.stderr).into_owned(),
            )
        };
        let (cpu, _) = run("cpu");
        let (gpu, gpu_err) = run("gpu");
        let (c, g) = (parse_gain_total_column(&cpu), parse_gain_total_column(&gpu));
        assert!(!c.is_empty(), "{ground}: no pattern rows");
        assert_eq!(
            c, g,
            "{ground}: --exec gpu pattern {g:?} differs from the CPU's {c:?}"
        );
        assert!(
            gpu_err.contains("the radiation pattern over ground runs on the CPU"),
            "{ground}: --exec gpu did not say the pattern ran on the CPU:\n{gpu_err}"
        );
    }
}

/// FND-216: the device pattern's axial ratio is the polarisation ellipse's, as the
/// CPU's is. The kernel returned only |Fθ|² and |Fφ|², so the host printed √Uθ/√Uφ —
/// an amplitude ratio: a tilted dipole, linearly polarised everywhere, read 2.2161
/// under `--exec gpu` where the CPU reads 0. Pinned on a tilted dipole (linear, AR 0)
/// and a turnstile fed in quadrature, its two dipoles 5 cm apart so they do not
/// cross (circular overhead, |AR| near 1), so a kernel that
/// returned 0 everywhere fails too. Without an adapter the device arm falls back and
/// the rows are the CPU's.
#[test]
fn exec_gpu_axial_ratio_is_the_cpus() {
    let decks = [
        (
            "tilted dipole",
            "CE\nGW 1 21 -3 1 -4 4 -1 5 .001\nGE 0\nEX 0 1 7 0 1 0\nFR 0 1 0 0 14.2 0\nRP 0 3 2 1001 15 0 45 90\nEN\n",
        ),
        (
            "turnstile",
            "CE\nGW 1 21 -5.28 0 0 5.28 0 0 .001\nGW 2 21 0 -5.28 0.05 0 5.28 0.05 .001\nGE 0\nEX 0 1 11 0 1 0\nEX 0 2 11 0 0 1\nFR 0 1 0 0 14.2 0\nRP 0 3 2 1001 0 0 30 45\nEN\n",
        ),
    ];
    let mut saw_circular = false;
    for (label, text) in decks {
        let deck = common::TempDeck::new(
            &format!(
                "fnec-gpurp-ar-{}-{}",
                label.len(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ),
            text,
        );
        let rows = |exec: &str| -> Vec<Vec<f64>> {
            let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
                .args(["--exec", exec, "--hallen-basis", "pulse"])
                .arg(&deck)
                .output()
                .expect("run fnec");
            assert!(out.status.success(), "{label} --exec {exec}");
            let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
            let mut on = false;
            let mut v = Vec::new();
            for l in stdout.lines() {
                if l == "RADIATION_PATTERN" {
                    on = true;
                    continue;
                }
                let nums: Vec<f64> = l
                    .split_whitespace()
                    .filter_map(|x| x.parse().ok())
                    .collect();
                if on && nums.len() == 6 {
                    v.push(nums);
                } else if on && l.is_empty() {
                    break;
                }
            }
            v
        };
        let (cpu, gpu) = (rows("cpu"), rows("gpu"));
        assert_eq!(cpu.len(), gpu.len(), "{label}: row counts");
        assert!(!cpu.is_empty(), "{label}: no pattern rows");
        for (c, g) in cpu.iter().zip(&gpu) {
            assert!(
                (c[5] - g[5]).abs() < 1e-3,
                "{label} θ {} φ {}: axial ratio CPU {} vs GPU {}",
                c[0],
                c[1],
                c[5],
                g[5]
            );
            if c[5].abs() > 0.9 {
                saw_circular = true;
            }
        }
    }
    assert!(
        saw_circular,
        "the turnstile must show a near-circular direction"
    );
}

// --- FND-346: the device pattern far from the origin, and its f64 spot check ---

/// The finding's end-fire pair (21 segments each, 5.28 m apart, 90 degrees phased,
/// 14.2 MHz, a 24-point phi cut) translated by `x` metres along X.
fn end_fire_pair(x: f64) -> String {
    format!(
        "CE end-fire pair offset X\nGW 1 21 {x:.1} 0 -5.2 {x:.1} 0 5.2 0.001\nGW 2 21 {:.2} 0 -5.2 {:.2} 0 5.2 0.001\nGE 0\nEX 0 1 11 0 1 0\nEX 0 2 11 0 0 -1\nFR 0 1 0 0 14.2 0\nRP 0 1 24 1000 90 0 0 15\nEN\n",
        x + 5.28,
        x + 5.28
    )
}

/// `fnec --exec <exec>` on `deck` with `env`, whatever its status: (stdout, stderr).
fn run_deck(name: &str, deck: &str, exec: &str, env: &[(&str, &str)]) -> (String, String) {
    let path = common::TempDeck::new(name, deck);
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
    cmd.args(["--exec", exec, "--hallen-basis", "pulse"])
        .envs(env.iter().copied())
        .arg(&path);
    let out = cmd.output().expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{name} --exec {exec}: {stderr}");
    (String::from_utf8_lossy(&out.stdout).into_owned(), stderr)
}

/// FND-346: a deck 1e5 and 1e6 m from the origin has the CPU's pattern under
/// `--exec gpu`. The f32 phase `k * (mid . r)` held the midpoints to 0.0078 m at
/// 1e5 and 0.0625 m at 1e6; the device's rows were 0.0074 dB (phi 210) and 0.0869
/// dB (phi 195) off the CPU's, with the CPU rows and nec2c 1.3.1's identical at
/// every X (a far-field gain is translation-invariant: CPU against nec2c 0.133 dB
/// at phi 255 at X = 0 and at 1e6). The device must also have computed the pattern
/// (`rp_exec=gpu`, no fallback line), or a spot-check decline back to the CPU
/// would pass this on CPU rows; and at 1e5 the device solve must have been kept
/// (`solve_exec=gpu`), which the same cast declined on its residual before.
/// GPU hosts only; without an adapter the run is skipped.
#[test]
fn a_deck_far_from_the_origin_has_the_cpu_pattern_on_the_device() {
    let cpu_ref = run_deck("fnd346-cpu-0", &end_fire_pair(0.0), "cpu", &[]).0;
    let want = parse_gain_total_column(&cpu_ref);
    assert_eq!(want.len(), 24, "{cpu_ref}");
    for x in [0.0, 1e3, 1e5, 1e6] {
        let deck = end_fire_pair(x);
        let cpu = parse_gain_total_column(&run_deck("fnd346-cpu", &deck, "cpu", &[]).0);
        let attempt = nec_accel::gpu_test::gpu_attempt("FND-346 pair", || {
            let run = run_deck("fnd346-gpu", &deck, "gpu", &[]);
            match common::classify_gpu_stderr(&run.1) {
                common::GpuRun::Missed(why) => Err(why),
                _ => Ok(run),
            }
        });
        let Ok((stdout, stderr)) = attempt else {
            eprintln!("SKIP: no wgpu adapter on this host - the device pattern was not computed");
            return;
        };
        assert!(
            !stderr.contains("falling back to CPU RP"),
            "X = {x}: the device pattern fell back:\n{stderr}"
        );
        common::assert_diag_field(&stderr, "rp_exec", "gpu");
        if x == 1e5 {
            common::assert_diag_field(&stderr, "solve_exec", "gpu");
        }
        let dev = parse_gain_total_column(&stdout);
        assert_eq!(dev.len(), cpu.len());
        for (i, (c, d)) in cpu.iter().zip(&dev).enumerate() {
            assert!(
                (c - d).abs() <= 0.001,
                "X = {x}, row {i}: CPU {c:.4} dBi, device {d:.4} dBi, |diff| {:.4} dB (limit 0.001)",
                (c - d).abs()
            );
        }
        // The CPU pattern does not move with X: the comparison is not against a
        // reference that moved with the deck.
        for (w, c) in want.iter().zip(&cpu) {
            assert!((w - c).abs() <= 0.0002, "CPU pattern moved at X = {x}");
        }
    }
}

/// FND-346: the spot check is wired. A bound no f32 pattern can meet
/// (`FNEC_DEVICE_PATTERN_MAX_DB=1e-9`) makes a healthy device pattern decline: the
/// run says so in the spot-check's words and prints the CPU's rows to the digit,
/// with `rp_exec=cpu`. Deleting the call turns this red on a GPU host; the
/// adapter-free half of the proof is the unit test of `device_pattern_or_cpu`.
///
/// The solve is declined too, by a residual bound no f32 solve meets, so both runs have the
/// CPU's currents. The device's differ by about 1e-6, which showed in the fourth decimal once
/// the CPU's moved by as little (FND-518).
#[test]
fn an_unmeetable_pattern_bound_sends_the_pattern_to_the_cpu() {
    let deck = end_fire_pair(0.0);
    let (cpu_out, _) = run_deck("fnd346-bound-cpu", &deck, "cpu", &[]);
    let attempt = nec_accel::gpu_test::gpu_attempt("FND-346 bound", || {
        let run = run_deck(
            "fnd346-bound-gpu",
            &deck,
            "gpu",
            &[
                ("FNEC_DEVICE_PATTERN_MAX_DB", "1e-9"),
                ("FNEC_DEVICE_REL_RESIDUAL_MAX", "1e-12"),
            ],
        );
        match common::classify_gpu_stderr(&run.1) {
            common::GpuRun::Missed(why) => Err(why),
            _ => Ok(run),
        }
    });
    let Ok((stdout, stderr)) = attempt else {
        eprintln!("SKIP: no wgpu adapter on this host - the spot check never ran");
        return;
    };
    assert!(stderr.contains(common::DEVICE_PATTERN_DECLINE), "{stderr}");
    assert!(stderr.contains("falling back to CPU RP"), "{stderr}");
    common::assert_diag_field(&stderr, "rp_exec", "cpu");
    common::assert_diag_field(&stderr, "solve_exec", "cpu");
    assert_eq!(
        parse_gain_total_column(&stdout),
        parse_gain_total_column(&cpu_out),
        "the declined pattern is the CPU's"
    );
}

/// FND-436: a pattern bound that is not valid Unicode is refused as a malformed
/// one is, not read as unset. The bound is read before the device is asked, on
/// every `--exec gpu` free-space pattern, so this runs with or without an adapter.
#[cfg(unix)]
#[test]
fn a_pattern_bound_that_is_not_unicode_is_refused() {
    use std::os::unix::ffi::OsStrExt;
    let deck = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../corpus/dipole-freesp-rp-51seg.nec"
    );
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "gpu", "--hallen-basis", "pulse", deck])
        .env(
            "FNEC_DEVICE_PATTERN_MAX_DB",
            std::ffi::OsStr::from_bytes(b"1e\xff-9"),
        )
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(
        stderr.contains(r#"invalid FNEC_DEVICE_PATTERN_MAX_DB="1e\xFF-9" (not valid Unicode)"#),
        "{stderr}"
    );
}
