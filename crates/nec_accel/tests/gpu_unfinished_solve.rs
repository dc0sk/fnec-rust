// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-420: a device Hallén solve that did not finish is a device fault, never
//! an answer and never "did not converge".
//!
//! When amdgpu reset the GPU under the solve, the readback still mapped: it held
//! zeroed norms, the residual read NaN, and fnec reported an f32 solve that "did
//! not converge" — a deterministic decline, which a test does not re-run. Each
//! job now ends by counting itself done and the readback starts as poison, so a
//! job that never ran shows in the count. A driver reset cannot be asked for on
//! cue, so a job is left out instead: the first (the fill), one in the middle,
//! and the last (which copies the answer back).
//!
//! Its own test binary: each case drops the shared GPU context, which would make
//! a solve in a neighbouring test miss.

use nec_accel::gpu_test::{gpu_attempt, gpu_expected};
use nec_accel::wgpu_device::forget_shared_gpu_context;
use nec_accel::{
    solve_hallen_gpu_resident_with_knobs_for_test, unfinished_solve_count, GpuSolveDeclined,
    ResidentSolveKnobs, SkipJob, ZSegmentInput,
};

#[test]
fn a_solve_missing_a_job_is_a_device_fault_and_the_next_solve_recovers() {
    let deck = nec_parser::parse(
        "CE\nGW 1 51 0 0 -5.282 0 0 5.282 .001\nGE\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n",
    )
    .expect("deck")
    .deck;
    let segs = nec_solver::build_geometry(&deck).expect("geometry");
    let rhs = nec_solver::build_hallen_rhs(&deck, &segs, 14.2e6).expect("rhs");
    let z: Vec<ZSegmentInput> = segs
        .iter()
        .map(|s| ZSegmentInput {
            midpoint: s.midpoint,
            direction: s.direction,
            length: s.length,
            radius: s.radius,
        })
        .collect();
    let ends = vec![(0, segs.len() - 1)];
    let lengths: Vec<f64> = segs.iter().map(|s| s.length).collect();
    let run = |skip_job| {
        pollster::block_on(solve_hallen_gpu_resident_with_knobs_for_test(
            ResidentSolveKnobs {
                skip_job,
                // Several jobs, so the middle one is inside the LU.
                job_budget: 20_000_000,
            },
            &z,
            &rhs.rhs,
            &rhs.cos_vec,
            &rhs.sin_vec,
            &ends,
            &nec_solver::sin_eligible(&ends, &[]),
            &nec_solver::hallen_constraint_rows(&ends, &[], &lengths),
            14.2e6,
        ))
    };
    if !gpu_expected() {
        eprintln!("FND-420: no hardware GPU adapter — skipped");
        return;
    }
    // A whole solve first, under the re-run policy: the device is there and the
    // plan has a middle.
    let whole = gpu_attempt("FND-420 whole solve", || match run(None) {
        Err(e @ (GpuSolveDeclined::NoAdapter | GpuSolveDeclined::DeviceFailed)) => Err(e),
        other => Ok(other),
    })
    .expect("a GPU is expected")
    .expect("the whole solve");
    assert!(whole.jobs >= 5, "{} jobs", whole.jobs);
    assert_eq!(whole.ticks as usize, whole.jobs);

    for skip in [SkipJob::First, SkipJob::Middle, SkipJob::Last] {
        // A failed context is cached and backed off (FND-234): without a fresh
        // one this case would be handed the last one's failure and run nothing.
        forget_shared_gpu_context();
        let before = unfinished_solve_count();
        let got = run(Some(skip));
        assert_eq!(
            got.as_ref().map(|r| r.jobs).map_err(Clone::clone),
            Err(GpuSolveDeclined::DeviceFailed),
            "{skip:?}: a solve missing a job must be a device fault"
        );
        assert_eq!(
            unfinished_solve_count(),
            before + 1,
            "{skip:?}: declined, but not as an unfinished solve"
        );
        // The context it ran on is dropped — a GPU the driver reset is not
        // trusted — so the next solve, inside the rebuild's backoff (FND-234),
        // is handed that failure rather than the old device.
        assert_eq!(
            run(None).map(|r| r.jobs),
            Err(GpuSolveDeclined::DeviceFailed),
            "{skip:?}: the shared context survived an unfinished solve"
        );
    }

    // The context it dropped is rebuilt, and the device solves again.
    forget_shared_gpu_context();
    let after = gpu_attempt("FND-420 solve after the faults", || match run(None) {
        Err(e @ (GpuSolveDeclined::NoAdapter | GpuSolveDeclined::DeviceFailed)) => Err(e),
        other => Ok(other),
    })
    .expect("a GPU is expected")
    .expect("the solve after the faults");
    let bits = |s: &[num_complex::Complex64]| -> Vec<(u64, u64)> {
        s.iter().map(|c| (c.re.to_bits(), c.im.to_bits())).collect()
    };
    assert_eq!(bits(&after.solution), bits(&whole.solution));
}
