// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-420: the device Hallén solve runs as GPU jobs of bounded work, and how
//! the work is cut changes no bit of the answer.
//!
//! The solve was one command buffer; past about 4000 segments that one job ran
//! longer than amdgpu's 2 s lockup timeout and the driver reset the GPU. It is
//! cut into jobs now, each ending with a completion count the host checks. The
//! queue runs them in order on buffers that stay on the device, so one dispatch
//! per job and the fewest jobs the plan allows must give the same bits — and the
//! device must count every job it was given.

use nec_accel::gpu_test::gpu_attempt;
use nec_accel::{
    solve_hallen_gpu_resident_with_knobs_for_test, GpuSolveDeclined, ResidentSolveKnobs,
    ResidentSolveRun, ZSegmentInput,
};

/// A 51-segment half-wave dipole at 14.2 MHz, as the solve takes it.
struct Dipole {
    z: Vec<ZSegmentInput>,
    rhs: nec_solver::HallenRhs,
    ends: Vec<(usize, usize)>,
    lengths: Vec<f64>,
}

fn dipole() -> Dipole {
    let deck = nec_parser::parse(
        "CE\nGW 1 51 0 0 -5.282 0 0 5.282 .001\nGE\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n",
    )
    .expect("deck")
    .deck;
    let segs = nec_solver::build_geometry(&deck).expect("geometry");
    let rhs = nec_solver::build_hallen_rhs(&deck, &segs, 14.2e6).expect("rhs");
    Dipole {
        z: segs
            .iter()
            .map(|s| ZSegmentInput {
                midpoint: s.midpoint,
                direction: s.direction,
                length: s.length,
                radius: s.radius,
            })
            .collect(),
        ends: vec![(0, segs.len() - 1)],
        lengths: segs.iter().map(|s| s.length).collect(),
        rhs,
    }
}

/// One device solve with `job_budget`, under the shared re-run policy: `None`
/// only where no GPU is expected.
fn solve(d: &Dipole, job_budget: u64) -> Option<ResidentSolveRun> {
    let knobs = ResidentSolveKnobs {
        job_budget,
        ..ResidentSolveKnobs::PRODUCTION
    };
    let what = format!("FND-420 solve at job budget {job_budget}");
    let attempt = gpu_attempt(&what, || {
        match pollster::block_on(solve_hallen_gpu_resident_with_knobs_for_test(
            knobs,
            &d.z,
            &d.rhs.rhs,
            &d.rhs.cos_vec,
            &d.rhs.sin_vec,
            &d.ends,
            &nec_solver::sin_eligible(&d.ends, &[]),
            &nec_solver::hallen_constraint_rows(&d.ends, &[], &d.lengths),
            14.2e6,
        )) {
            Err(e @ (GpuSolveDeclined::NoAdapter | GpuSolveDeclined::DeviceFailed)) => Err(e),
            Err(other) => panic!("{what}: the device solve declined: {other:?}"),
            Ok(run) => Ok(run),
        }
    });
    match attempt {
        Ok(run) => Some(run),
        Err(GpuSolveDeclined::NoAdapter) => None,
        Err(e) => panic!("{what}: no GPU is expected, yet the solve declined with {e:?}"),
    }
}

fn bits(run: &ResidentSolveRun) -> Vec<(u64, u64)> {
    run.solution
        .iter()
        .map(|c| (c.re.to_bits(), c.im.to_bits()))
        .collect()
}

#[test]
fn one_dispatch_per_job_gives_the_same_bits_as_the_fewest_jobs() {
    let d = dipole();
    let Some(fewest) = solve(&d, u64::MAX) else {
        eprintln!("FND-420: no hardware GPU adapter — skipped");
        return;
    };
    let again = solve(&d, u64::MAX).expect("a GPU was there a moment ago");
    let each = solve(&d, 0).expect("a GPU was there a moment ago");

    // The control: the same plan twice gives the same bits, so a difference
    // below is the cut, not run-to-run noise.
    assert_eq!(bits(&fewest), bits(&again), "the same plan twice differs");
    // The fill, the scale-and-build and the rest are three jobs whatever the
    // budget; at budget 0 every dispatch is one.
    assert_eq!(fewest.jobs, 3);
    // S = 57: three LU dispatches a column, three triangular solves of 2S.
    assert!(each.jobs > 500, "{} jobs at budget 0", each.jobs);
    for run in [&fewest, &each] {
        assert_eq!(run.submitted, run.jobs);
        assert_eq!(
            run.ticks as usize, run.jobs,
            "the device counted {} of {} jobs",
            run.ticks, run.jobs
        );
    }
    assert_eq!(
        bits(&fewest),
        bits(&each),
        "cutting the solve into {} jobs changed the answer",
        each.jobs
    );
}

/// A right-hand side that is zero in f32 leaves ‖y‖² = 0 and no residual to
/// judge by; it is declined as out of class before any buffer is built, not
/// solved and then reported as not converged.
#[test]
fn a_right_hand_side_zero_in_f32_is_out_of_class() {
    use nec_accel::gpu_test::gpu_expected;
    if !gpu_expected() {
        eprintln!("FND-420: no hardware GPU adapter — skipped");
        return;
    }
    let d = dipole();
    // 1e-50 is not zero in f64 and is in f32.
    let tiny = vec![num_complex::Complex64::new(1e-50, 0.0); d.rhs.rhs.len()];
    let got = gpu_attempt(
        "FND-420 zero f32 right-hand side",
        || match pollster::block_on(solve_hallen_gpu_resident_with_knobs_for_test(
            ResidentSolveKnobs::PRODUCTION,
            &d.z,
            &tiny,
            &d.rhs.cos_vec,
            &d.rhs.sin_vec,
            &d.ends,
            &nec_solver::sin_eligible(&d.ends, &[]),
            &nec_solver::hallen_constraint_rows(&d.ends, &[], &d.lengths),
            14.2e6,
        )) {
            Err(e @ (GpuSolveDeclined::NoAdapter | GpuSolveDeclined::DeviceFailed)) => Err(e),
            other => Ok(other),
        },
    )
    .expect("a GPU is expected");
    assert_eq!(
        got.map(|r| r.jobs),
        Err(GpuSolveDeclined::OutOfClass(
            "the right-hand side is zero in f32"
        ))
    );
}
