// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-422: the device pattern runs as GPU jobs of bounded work, and how the
//! directions are cut changes no bit of it.
//!
//! The pattern was one dispatch of every direction over every segment: one GPU
//! job with no bound, which amdgpu resets past its 2 s lockup timeout. It is cut
//! into jobs of the device Hallén solve's budget now, each its own submit with
//! its own window of directions. Each direction's thread does what it did, so a
//! job of 64 directions and one job of all of them must give the same bits — and
//! the same plan twice must too, or the comparison would prove nothing.

use nec_accel::gpu_test::gpu_attempt;
use nec_accel::wgpu_device::{
    run_rp_farfield_batch_wgpu_with_knobs_for_test, RpBatchKnobs, RpBatchRun, RpDeclined,
};

mod rp_common;
use rp_common::dipole_pattern;

/// One device pattern with `job_budget`, under the shared re-run policy: `None`
/// only where no GPU is expected.
fn pattern(job_budget: u64) -> Option<RpBatchRun> {
    let (segs, currents, points) = dipole_pattern();
    let k = 2.0 * std::f64::consts::PI * 14.2e6 / 299_792_458.0;
    let knobs = RpBatchKnobs {
        job_budget,
        ..RpBatchKnobs::PRODUCTION
    };
    let what = format!("FND-422 pattern at job budget {job_budget}");
    let attempt = gpu_attempt(&what, || {
        match pollster::block_on(run_rp_farfield_batch_wgpu_with_knobs_for_test(
            knobs, &segs, &currents, k, 1.0, &points,
        )) {
            Err(e) if e.is_transient() => Err(e),
            Err(other) => panic!("{what}: the device pattern declined: {other:?}"),
            Ok(run) => Ok(run),
        }
    });
    match attempt {
        Ok(run) => Some(run),
        Err(RpDeclined::NoAdapter(_)) => None,
        Err(e) => panic!("{what}: no GPU is expected, yet the pattern declined with {e:?}"),
    }
}

#[test]
fn how_the_directions_are_cut_changes_no_bit_of_the_pattern() {
    let Some(whole) = pattern(RpBatchKnobs::PRODUCTION.job_budget) else {
        eprintln!("FND-422: no hardware GPU adapter — skipped");
        return;
    };
    assert_eq!(
        whole.jobs, 1,
        "the production budget holds this grid in one job"
    );
    let again = pattern(RpBatchKnobs::PRODUCTION.job_budget).expect("a GPU");
    assert_eq!(
        again.raw_bits, whole.raw_bits,
        "the same plan twice differs: the bit comparison below would prove nothing"
    );
    // 64 directions a job: 43 jobs, the last of 13.
    let cut = pattern(64 * 51).expect("a GPU");
    assert_eq!(cut.jobs, 43);
    assert_eq!(cut.submitted, cut.jobs);
    assert_eq!(cut.raw_bits.len(), 4 * 2701);
    assert_eq!(
        cut.raw_bits, whole.raw_bits,
        "cutting the directions moved a bit"
    );
}
