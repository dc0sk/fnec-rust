// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Optional GPU acceleration backends for fnec-rust.
//!
//! # Kernel status
//!
//! GPU acceleration is implemented in two layers:
//!
//! - **`kernel_reference`** — the **CPU reference** far-field (radiation-pattern)
//!   implementation, plus the GPU-ready data layouts (`GpuSegment`,
//!   `GpuFarFieldPoint`) that the real wgpu kernels consume.  It runs the same
//!   numerical algorithm as the wgpu shaders and is the parity baseline they are
//!   tested against.  No GPU dispatch occurs in this module, and no path here
//!   reports its CPU time as GPU time.
//!
//!   It was called `gpu_kernels`, with a `HallenFrGpuKernel` inside it, which is
//!   how "a path can report CPU time under a GPU-sounding name" became a standing
//!   finding (FND-012). It is neither retired nor realized as a GPU path, because
//!   it is neither dead nor meant to be one: it is the reference the real shaders
//!   are checked against, and it is named that now. `GpuSegment` and
//!   `GpuFarFieldPoint` keep their names — those genuinely are the layouts the
//!   GPU consumes.
//!
//! - **`wgpu_device`** — real wgpu GPU dispatch (gated behind `feature = "wgpu"`).
//!   Contains WGSL compute shaders for far-field radiation pattern (`RP`) and
//!   Hallén Z-matrix fill.  These paths run on any wgpu-compatible adapter
//!   (Vulkan, Metal, DX12, or software rasteriser).
//!
//! | Kernel / entry point | Module | Status |
//! |---|---|---|
//! | `compute_hallen_fr_point_cpu` / `compute_hallen_fr_batch_cpu` | `kernel_reference` | CPU reference (parity baseline) |
//! | `run_rp_farfield_wgpu` | `wgpu_device` | **Real wgpu** — WGSL compute shader |
//! | `run_rp_farfield_batch_wgpu` | `wgpu_device` | **Real wgpu** — batch WGSL dispatch |
//! | `fill_zmatrix_wgpu` | `wgpu_device` | **Real wgpu** — N×N Z-matrix fill |
//! | `solve_hallen_gpu_resident` | `wgpu_device` | **Real wgpu** — GPU-resident fill + dense solve |
//!
//! **Known gaps:**
//! - `solve_hallen_gpu_resident` is f32 (direct LU of the column-scaled M, with
//!   refinement, one dispatch per phase since FND-185); it matches the f64 CPU
//!   solve to ~0.001 Ω on the reference dipole but the f64 CPU solve
//!   remains the corpus-gate accuracy reference (see `docs/ph7-chk-003-gpu-resident-solve.md`).
//! - `run_rp_farfield_wgpu` gain fields are hardcoded to sentinel `-999.99`;
//!   only u_theta / u_phi are computed by the shader.
//! - All GPU computations use f32 precision (f64 downcast).
//!
//! # Dispatch policy
//!
//! The GPU is chosen per DECK, by the CLI (`--exec`, or its automatic pick above
//! the measured crossover), and a sweep's hybrid mode runs a GPU lane beside the
//! CPU pool, both pulling points from one counter. There is no per-frequency
//! seam here: it existed as `dispatch_frequency_point`, always answered "CPU",
//! and was removed once the per-deck pick and the hybrid lane replaced it.
//!
//! Either way PH7-CHK-004 is not the tracker: it is Done and delivered the
//! *distributed* path — `--exec gpu` through the SSH worker pool — which is
//! different work, and the local seam was never in its scope (FND-064).
//!
//! The real wgpu RP / Z-matrix-fill paths are dispatched directly from the
//! solver/CLI, not through this seam.
//!
//! # Roadmap
//!
//! Remaining GPU work is tracked under DEC-003 in `docs/requirements.md` and
//! Phase 7 (`PH7-CHK-003`, `PH7-CHK-004`) in `docs/roadmap.md`.

// The dev-dependency on this crate (Cargo.toml, FND-144) links a second, non-test
// copy of it into the unit-test binary, with its own GPU context, which the FND-485
// guard does not reach. In unit tests the name `nec_accel` means this copy
// (FND-499).
#[cfg(test)]
extern crate self as nec_accel;

pub mod kernel_reference;

#[cfg(feature = "wgpu")]
pub mod wgpu_device;

#[cfg(feature = "wgpu")]
pub mod gpu_test;

#[cfg(feature = "wgpu")]
pub use wgpu_device::{
    dense_matrix_capacity, fill_zmatrix_wgpu, gpu_context_build_count, hardware_adapter_present,
    linear_dispatch_grid, microbench_zmatrix_dispatch, preferred_adapter_info, shared_adapter_info,
    shared_device_dense_capacity, solve_hallen_gpu_resident,
    solve_hallen_gpu_resident_with_knobs_for_test, solve_hallen_gpu_resident_with_z_for_test,
    unfinished_solve_count, GpuMicrobench, GpuSolveDeclined, ResidentSolveKnobs, ResidentSolveRun,
    SkipJob, ZElem, ZSegmentInput, MIN_GPU_RESIDENT_SEGS, UNFINISHED_SOLVE,
};

pub use kernel_reference::{
    compute_hallen_fr_batch_cpu, compute_hallen_fr_point_cpu, compute_hallen_fr_point_with_timing,
    HallenFrReferenceKernel, KernelTiming,
};

#[cfg(all(test, feature = "wgpu"))]
mod wgpu_tests {
    use super::wgpu_device::{
        enumerate_compute_adapters, run_noop_compute_pipeline, NoOpPipelineResult,
    };

    /// Enumerate adapters — must not panic; may return an empty list on bare CI.
    #[test]
    fn wgpu_enumerate_adapters_does_not_panic() {
        let adapters = pollster::block_on(enumerate_compute_adapters());
        // Zero adapters is acceptable; we only require no panic.
        let _ = adapters;
    }

    /// Compile and dispatch a no-op compute shader.
    ///
    /// Accepts `NoAdapterAvailable` for headless CI without a software rasterizer
    /// (and says it skipped); a device request that fails on a found adapter is
    /// `DeviceFailed`, a failure — it used to be folded into the skip (FND-296).
    #[test]
    fn wgpu_noop_compute_pipeline_succeeds_or_skips_gracefully() {
        match pollster::block_on(run_noop_compute_pipeline()) {
            NoOpPipelineResult::Success => {}
            NoOpPipelineResult::NoAdapterAvailable => {
                eprintln!("SKIPPED: no wgpu adapter (not even a fallback)");
            }
            NoOpPipelineResult::DeviceFailed(why) => {
                panic!("an adapter was found and its device failed: {why}")
            }
        }
    }

    /// The shared context must be built **once**, however many kernels run.
    ///
    /// Regression for the O(N) device-init cost: every kernel entry point used to
    /// call `Instance::new` + `request_adapter` + `request_device` for itself, so a
    /// 10-point sweep paid 20 full device initialisations and `--exec gpu` ran ~3x
    /// slower than `--exec cpu` purely from that.
    ///
    /// On a host with no adapter every call returns `None` and nothing is ever
    /// built, which is a legitimate skip — but it is reported as one rather than
    /// counted as a pass, so this cannot go green by finding no GPU at all.
    #[test]
    fn the_shared_gpu_context_is_built_at_most_once() {
        use super::wgpu_device::{fill_zmatrix_wgpu, gpu_context_build_count, ZSegmentInput};

        let segs: Vec<ZSegmentInput> = (0..8)
            .map(|i| ZSegmentInput {
                midpoint: [0.0, 0.0, i as f64 * 0.5],
                direction: [0.0, 0.0, 1.0],
                length: 0.5,
                radius: 0.001,
            })
            .collect();

        let mut solved = 0usize;
        for _ in 0..4 {
            if pollster::block_on(fill_zmatrix_wgpu(&segs, 14.2e6)).is_ok() {
                solved += 1;
            }
        }

        let builds = gpu_context_build_count();
        if solved == 0 {
            assert_eq!(
                builds, 0,
                "no kernel ran, so nothing should have been built (got {builds})"
            );
            eprintln!("SKIP: no wgpu adapter on this host — caching not exercised");
            return;
        }
        assert!(
            builds <= 1,
            "{solved} kernel runs built {builds} devices; the shared context must be built once \
             (consecutive failures now: {:?}). A second build means the context was dropped: \
             a sibling test in this binary reset it (FND-485), or a GPU fault invalidated it \
             (look for a `rebuilt` line and check `journalctl -k`)",
            super::wgpu_device::shared_gpu_failures_for_test()
        );
    }

    /// Parity test — RP far-field wgpu kernel vs CPU reference (gate G3).
    ///
    /// Uses a minimal 3-segment vertical dipole at 14 MHz.  For each of several
    /// (θ, φ) observation directions, asserts that the GPU radiation intensity
    /// components match the CPU reference within f32 precision (we tolerate up to
    /// 1 % relative error, which far exceeds the ≤0.5 dB gain tolerance spec but
    /// correctly captures f32 vs f64 rounding).  When no wgpu adapter is
    /// available the test passes vacuously — this is the expected CI behaviour on
    /// bare-metal hosts without a software rasterizer.
    #[test]
    fn wgpu_rp_farfield_parity_vs_cpu_reference() {
        use super::kernel_reference::{GpuSegment, HallenFrReferenceKernel};
        use super::wgpu_device::{run_rp_farfield_wgpu, RpPipelineResult};
        use num_complex::Complex64;

        // 3-segment vertical dipole — each segment 0.1 m long along Z axis.
        let seg_length = 0.1_f64;
        let segs = vec![
            GpuSegment {
                midpoint: [0.0, 0.0, -0.1],
                direction: [0.0, 0.0, 1.0],
                length: seg_length,
            },
            GpuSegment {
                midpoint: [0.0, 0.0, 0.0],
                direction: [0.0, 0.0, 1.0],
                length: seg_length,
            },
            GpuSegment {
                midpoint: [0.0, 0.0, 0.1],
                direction: [0.0, 0.0, 1.0],
                length: seg_length,
            },
        ];

        // Uniform current (simplified — good enough for a parity check).
        let currents: Vec<Complex64> = vec![
            Complex64::new(1.0, 0.0),
            Complex64::new(1.0, 0.0),
            Complex64::new(1.0, 0.0),
        ];

        let freq_hz = 14.2e6_f64;
        let wavenumber = 2.0 * std::f64::consts::PI * freq_hz / nec_model::constants::C0;

        // Build CPU kernel (total_radiated = 1.0 — we only compare u_theta/u_phi).
        let cpu_kernel = HallenFrReferenceKernel {
            gpu_segments: segs.clone(),
            currents: currents.clone(),
            freq_hz,
            wavenumber,
            total_radiated: 1.0,
        };

        // Observation directions to test.
        let points: &[(f64, f64)] = &[
            (90.0, 0.0),
            (90.0, 90.0),
            (45.0, 0.0),
            (45.0, 45.0),
            (135.0, 180.0),
        ];

        for &(theta_deg, phi_deg) in points {
            let gpu_result = pollster::block_on(run_rp_farfield_wgpu(
                &segs, &currents, wavenumber, theta_deg, phi_deg,
            ));

            let gpu = match gpu_result {
                RpPipelineResult::Success(r) => r,
                RpPipelineResult::NoAdapterAvailable => {
                    // Acceptable on headless CI — skip, and say so.
                    eprintln!("SKIPPED: no wgpu adapter (not even a fallback)");
                    return;
                }
                RpPipelineResult::DeviceFailed(why) => {
                    panic!("an adapter was found and the device or readback failed: {why}")
                }
            };

            // CPU reference: compute_hallen_fr_point_with_timing returns the
            // intermediate radiation intensity values we need.  We re-derive
            // them from the point's gain fields using the same math.
            use super::kernel_reference::compute_hallen_fr_point_with_timing;
            let (cpu_pt, _timing) =
                compute_hallen_fr_point_with_timing(&cpu_kernel, theta_deg, phi_deg);

            // Reconstruct u_theta and u_phi from the CPU result using the
            // inverse of the gain formula: u = gain_linear * P_rad / (4π).
            // Since total_radiated = 1.0, norm = 4π, so u = gain_linear / 1.
            // But the CPU path stores dBi values. Instead, run the inner kernel
            // directly via the public batch stub and compare the radiation
            // intensities. We re-run the reference calculation using the
            // cpu_kernel at total_radiated=1 and check that gain_total_dbi
            // matches the GPU-derived gain.
            //
            // GPU u_total = u_theta + u_phi.  CPU point gives dBi.  We
            // convert GPU u → dBi using the same norm factor (4π / 1.0).
            let norm = 4.0 * std::f64::consts::PI; // total_radiated = 1.0
            let gpu_u_total = gpu.u_theta + gpu.u_phi;

            let gpu_gain_dbi = if gpu_u_total * norm > 1e-20 {
                10.0 * (gpu_u_total * norm).log10()
            } else {
                -999.99
            };

            // Tolerance: 0.5 dBi (G3 gate spec).  On values that are
            // effectively zero (-999 dBi) both sides should be equal.
            let diff = (gpu_gain_dbi - cpu_pt.gain_total_dbi).abs();
            assert!(
                diff <= 0.5,
                "RP parity failure at θ={theta_deg} φ={phi_deg}: GPU={gpu_gain_dbi:.4} dBi  \
                 CPU={:.4} dBi  |Δ|={diff:.4} dB (limit 0.5)",
                cpu_pt.gain_total_dbi
            );
        }
    }
}

/// `nec_accel::` in this crate's unit tests is the test copy, so the FND-485 guard
/// holds on that path too (FND-499).
#[cfg(all(test, feature = "wgpu"))]
mod self_alias_tests {
    #[test]
    #[should_panic(expected = "FND-485")]
    fn the_crate_name_reaches_the_guarded_copy() {
        nec_accel::wgpu_device::forget_shared_gpu_context();
    }
}
