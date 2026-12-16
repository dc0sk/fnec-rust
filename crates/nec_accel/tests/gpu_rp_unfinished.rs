// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-422: a device pattern missing a job is declined, never printed.
//!
//! One job cancelled under the pattern used to cancel the copy behind it as
//! well, and the zeros read back missed the f64 spot check. Cut into jobs, a
//! lost middle job leaves a hole while the jobs after it and the copy run, and
//! the spot check samples at most eight rows. The output starts as NaN in every
//! word, so a direction no job wrote shows. A driver fault cannot be asked for
//! on cue, so a job is left out instead: the first, one in the middle, the last.
//!
//! Its own test binary: each case drops the shared GPU context, which would make
//! a pattern in a neighbouring test miss.

use nec_accel::gpu_test::{gpu_attempt, gpu_expected};
use nec_accel::wgpu_device::{
    forget_shared_gpu_context, run_rp_farfield_batch_wgpu_with_knobs_for_test, RpBatchKnobs,
    RpDeclined,
};
use nec_accel::SkipJob;

mod rp_common;

#[test]
fn a_pattern_missing_a_job_is_declined_and_the_next_pattern_recovers() {
    let (segs, currents, points) = rp_common::dipole_pattern();
    let k = 2.0 * std::f64::consts::PI * 14.2e6 / 299_792_458.0;
    let run = |skip_job| {
        pollster::block_on(run_rp_farfield_batch_wgpu_with_knobs_for_test(
            RpBatchKnobs {
                skip_job,
                // 43 jobs, so the middle one has jobs on both sides.
                job_budget: 64 * 51,
            },
            &segs,
            &currents,
            k,
            1.0,
            &points,
        ))
    };
    if !gpu_expected() {
        eprintln!("FND-422: no hardware GPU adapter — skipped");
        return;
    }
    let whole = gpu_attempt("FND-422 whole pattern", || match run(None) {
        Err(e) if e.is_transient() => Err(e),
        other => Ok(other),
    })
    .expect("a GPU is expected")
    .expect("the whole pattern");
    assert_eq!(whole.jobs, 43);

    for skip in [SkipJob::First, SkipJob::Middle, SkipJob::Last] {
        // A failed context is cached and backed off (FND-234): without a fresh
        // one this case would be handed the last one's failure and run nothing.
        forget_shared_gpu_context();
        match run(Some(skip)) {
            Err(RpDeclined::Readback(why)) => {
                assert!(why.contains("FND-422"), "{skip:?}: {why}");
                // 64 directions, or 13 for the partial last job.
                let missing = if skip == SkipJob::Last { 13 } else { 64 };
                assert!(
                    why.starts_with(&format!("{missing} of 2701 directions")),
                    "{skip:?}: {why}"
                );
            }
            other => panic!("{skip:?}: a pattern missing a job must be declined: {other:?}"),
        }
        // The context it ran on is dropped, as after an unfinished Hallén solve.
        assert!(
            matches!(run(None), Err(RpDeclined::DeviceFailed(_))),
            "{skip:?}: the shared context survived a pattern missing a job"
        );
    }

    forget_shared_gpu_context();
    let after = gpu_attempt("FND-422 pattern after the faults", || match run(None) {
        Err(e) if e.is_transient() => Err(e),
        other => Ok(other),
    })
    .expect("a GPU is expected")
    .expect("the pattern after the faults");
    assert_eq!(after.raw_bits, whole.raw_bits);
}
