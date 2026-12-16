// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The device pattern the FND-422 tests run.

use nec_accel::kernel_reference::GpuSegment;

/// A 51-segment half-wave dipole with a cosine current, and a 37 × 73 grid:
/// 2701 directions, not a multiple of 64, so the last job is partial.
pub fn dipole_pattern() -> (
    Vec<GpuSegment>,
    Vec<num_complex::Complex64>,
    Vec<(f64, f64)>,
) {
    let n = 51;
    let half = 5.282;
    let dl = 2.0 * half / n as f64;
    let segs: Vec<GpuSegment> = (0..n)
        .map(|i| GpuSegment {
            midpoint: [0.0, 0.0, -half + (i as f64 + 0.5) * dl],
            direction: [0.0, 0.0, 1.0],
            length: dl,
        })
        .collect();
    let currents = segs
        .iter()
        .map(|s| {
            let a = (std::f64::consts::PI * s.midpoint[2] / (2.0 * half)).cos();
            num_complex::Complex64::new(a * 1e-2, -a * 3e-3)
        })
        .collect();
    let points = (0..37)
        .flat_map(|t| (0..73).map(move |p| (t as f64 * 5.0, p as f64 * 5.0)))
        .collect();
    (segs, currents, points)
}
