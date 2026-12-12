// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The device far-field pattern, checked against the f64 CPU pattern before it is
//! printed (FND-346).
//!
//! The device's pattern kernel is f32. The solve it follows has had a residual
//! bound since FND-307; the pattern had none, so a faulty or imprecise device
//! answer was printed as the antenna's. Here a few directions are recomputed in f64
//! on the CPU and compared, and a miss sends the whole pattern to the CPU.
//!
//! What this does not see: an error that sits only in directions the sample does
//! not name, or one smaller than the bound. The sample is the peak row plus up to
//! seven rows evenly spread over the grid; the bound is 0.01 dB (see
//! [`DEVICE_PATTERN_MAX_DB_DEFAULT`]), about ten times the f32 noise measured on
//! 1201-segment decks, and below the 0.5 dB parity gate G4.

use super::warnings::DeviceOrigin;
use nec_accel::wgpu_device::{RpDeclined, RpGpuResult};
use nec_report::PatternRow;
use nec_solver::FarFieldPoint;

/// The largest disagreement, in dB of power, between the device's pattern and the
/// f64 pattern on the sampled rows that the check lets through.
///
/// Measured 2026-12-05 on this project's RX 9070 XT (RADV), over every row of a
/// 37 x 73 sphere, by this check's own metric (the worst row's power difference
/// as dB, see [`pattern_spot_miss`]): 0.00002 dB for a 51-segment half-wave
/// dipole, 0.000025 dB for the same at 1201 segments, 0.00058 dB for a 49-wavelength
/// wire of 1201 segments, 0.000025 dB for the finding's end-fire pair 1e6 m from
/// the origin (recentred). 0.01 dB is 17 times the worst of them. It is a bound on
/// a *power difference relative to the larger of the row's own power and 1e-3 of
/// the peak's*: a device null of -134 dBi against the CPU's -999.99 is not a miss,
/// a lobe 30 dB below the peak is judged to 0.01 dB.
pub(super) const DEVICE_PATTERN_MAX_DB_DEFAULT: f64 = 0.01;

/// Overrides [`DEVICE_PATTERN_MAX_DB_DEFAULT`] (a positive number of dB), as
/// `FNEC_DEVICE_REL_RESIDUAL_MAX` does for the solve.
pub(super) const DEVICE_PATTERN_MAX_DB_ENV: &str = "FNEC_DEVICE_PATTERN_MAX_DB";

/// The phrase of the spot-check's decline, which `tests/common/mod.rs` keys on.
pub(super) const SPOT_CHECK_DECLINE: &str = "the device pattern misses the f64 pattern";

/// A row's power is judged against at least this fraction of the sample's peak
/// power (30 dB below it); a lobe above that is judged to the full bound.
const FLOOR_BELOW_PEAK: f64 = 1e-3;

/// The bound in dB: the environment's, or the default.
pub(super) fn device_pattern_max_db() -> Result<f64, String> {
    match nec_solver::validate::env_override(DEVICE_PATTERN_MAX_DB_ENV)? {
        Some(raw) => match raw.trim().parse::<f64>() {
            Ok(v) if v.is_finite() && v > 0.0 => Ok(v),
            _ => Err(format!(
                "invalid {DEVICE_PATTERN_MAX_DB_ENV}='{raw}' (expected: positive number of dB)"
            )),
        },
        None => Ok(DEVICE_PATTERN_MAX_DB_DEFAULT),
    }
}

/// The rows the check recomputes: the device grid's peak row, then rows evenly
/// spread over the grid, at most eight in all, in grid order.
pub(super) fn spot_indices(device_total_dbi: &[f64]) -> Vec<usize> {
    let n = device_total_dbi.len();
    if n <= 8 {
        return (0..n).collect();
    }
    let peak = device_total_dbi
        .iter()
        .enumerate()
        .fold((0, f64::NEG_INFINITY), |best, (i, &g)| {
            if g > best.1 {
                (i, g)
            } else {
                best
            }
        })
        .0;
    let mut idx: Vec<usize> = (0..7).map(|j| j * (n - 1) / 6).collect();
    idx.push(peak);
    idx.sort_unstable();
    idx.dedup();
    idx
}

/// One sampled row where the device and the f64 pattern disagree by more than the
/// bound.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SpotMiss {
    /// Index into the pattern grid.
    pub(super) row: usize,
    pub(super) device_dbi: f64,
    pub(super) cpu_dbi: f64,
    /// The disagreement as dB of power: `10·log10(1 + |Δp| / max(p_cpu, 1e-3·peak))`.
    pub(super) equivalent_db: f64,
}

/// A gain in dBi as linear power; the CPU's `-999.99` null sentinel is zero.
fn linear(dbi: f64) -> f64 {
    if dbi <= -900.0 {
        0.0
    } else {
        10f64.powf(dbi / 10.0)
    }
}

/// The worst sampled row beyond `bound_db`, or `None`.
///
/// `sample` is `(row index, device total gain dBi, f64 total gain dBi)`. Compared in
/// linear power relative to the larger of the f64 row's power and a thousandth of
/// the sample's peak: a null reads as a null on both sides (a device null is about
/// -134 dBi where the CPU prints -999.99), and a lobe 30 dB or less below the peak
/// is judged to the bound itself. A device value that is not a number is a miss.
pub(super) fn pattern_spot_miss(sample: &[(usize, f64, f64)], bound_db: f64) -> Option<SpotMiss> {
    let peak = sample
        .iter()
        .map(|&(_, _, c)| linear(c))
        .fold(0.0_f64, f64::max);
    let limit = 10f64.powf(bound_db / 10.0) - 1.0;
    let mut worst: Option<SpotMiss> = None;
    let mut worst_err = 0.0_f64;
    for &(row, dev, cpu) in sample {
        let (pd, pc) = (linear(dev), linear(cpu));
        let err = if dev.is_nan() {
            f64::INFINITY
        } else {
            (pd - pc).abs() / pc.max(FLOOR_BELOW_PEAK * peak).max(f64::MIN_POSITIVE)
        };
        if err > limit && err > worst_err {
            worst_err = err;
            worst = Some(SpotMiss {
                row,
                device_dbi: dev,
                cpu_dbi: cpu,
                equivalent_db: 10.0 * (1.0 + err).log10(),
            });
        }
    }
    worst
}

/// The device's pattern rows as report rows (the device keeps gains only).
fn device_rows(rows: &[RpGpuResult]) -> Vec<PatternRow> {
    rows.iter()
        .map(|r| PatternRow {
            theta_deg: r.theta_deg,
            phi_deg: r.phi_deg,
            gain_total_dbi: r.gain_total_dbi,
            gain_theta_dbi: r.gain_theta_dbi,
            gain_phi_dbi: r.gain_phi_dbi,
            axial_ratio: r.axial_ratio,
            e_field: None,
            ellipse: None,
        })
        .collect()
}

/// The sentence for a device pattern that was not computed.
pub(super) fn declined_sentence(origin: DeviceOrigin, why: &RpDeclined) -> String {
    format!(
        "warning: {}: the device pattern was not computed ({why}); falling back to CPU RP",
        origin.label()
    )
}

/// The sentence for a device pattern the f64 spot check rejected.
pub(super) fn spot_miss_sentence(origin: DeviceOrigin, miss: &SpotMiss, bound_db: f64) -> String {
    format!(
        "warning: {}: {SPOT_CHECK_DECLINE} (row {}: device {:.4} dBi, f64 {:.4} dBi, {:.4} dB > \
         {bound_db} dB, FND-346); falling back to CPU RP — if it recurs on healthy decks, the \
         bound needs re-measuring",
        origin.label(),
        miss.row,
        miss.device_dbi,
        miss.cpu_dbi,
        miss.equivalent_db
    )
}

/// The pattern for `points`: the device's if it computed one and the f64 spot
/// check accepts it, the CPU's otherwise (said on stderr). The second value is
/// whether the device's rows were kept.
///
/// `device` asks the device for the whole grid; `cpu` computes the f64 rows of the
/// points it is given. Both are closures so a test can inject a perturbed device
/// answer and run without an adapter.
pub(super) fn device_pattern_or_cpu(
    origin: DeviceOrigin,
    points: &[FarFieldPoint],
    bound_db: f64,
    device: impl FnOnce() -> Result<Vec<RpGpuResult>, RpDeclined>,
    cpu: impl Fn(&[FarFieldPoint]) -> Vec<PatternRow>,
) -> (Vec<PatternRow>, bool) {
    let rows = match device() {
        Ok(rows) if rows.len() == points.len() => rows,
        Ok(rows) => {
            let why = RpDeclined::Readback(format!(
                "{} rows for {} directions",
                rows.len(),
                points.len()
            ));
            eprintln!("{}", declined_sentence(origin, &why));
            return (cpu(points), false);
        }
        Err(why) => {
            eprintln!("{}", declined_sentence(origin, &why));
            return (cpu(points), false);
        }
    };
    let totals: Vec<f64> = rows.iter().map(|r| r.gain_total_dbi).collect();
    let idx = spot_indices(&totals);
    let sample_points: Vec<FarFieldPoint> = idx.iter().map(|&i| points[i]).collect();
    let f64_rows = cpu(&sample_points);
    let sample: Vec<(usize, f64, f64)> = idx
        .iter()
        .zip(&f64_rows)
        .map(|(&i, c)| (i, rows[i].gain_total_dbi, c.gain_total_dbi))
        .collect();
    match pattern_spot_miss(&sample, bound_db) {
        Some(miss) => {
            eprintln!("{}", spot_miss_sentence(origin, &miss, bound_db));
            (cpu(points), false)
        }
        None => (device_rows(&rows), true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu_row(theta: f64, phi: f64, total: f64) -> RpGpuResult {
        RpGpuResult {
            u_theta: 0.0,
            u_phi: 0.0,
            gain_total_dbi: total,
            gain_theta_dbi: total,
            gain_phi_dbi: -999.99,
            axial_ratio: 0.0,
            theta_deg: theta,
            phi_deg: phi,
        }
    }

    fn cpu_row(p: &FarFieldPoint, total: f64) -> PatternRow {
        PatternRow {
            theta_deg: p.theta_deg,
            phi_deg: p.phi_deg,
            gain_total_dbi: total,
            gain_theta_dbi: total,
            gain_phi_dbi: -999.99,
            axial_ratio: 0.0,
            e_field: None,
            ellipse: None,
        }
    }

    /// A 24-point φ cut with a smooth lobe, peak 5 dBi at row 12.
    fn grid() -> (Vec<FarFieldPoint>, Vec<f64>) {
        let pts: Vec<FarFieldPoint> = (0..24)
            .map(|i| FarFieldPoint {
                theta_deg: 90.0,
                phi_deg: 15.0 * i as f64,
            })
            .collect();
        let g: Vec<f64> = (0..24)
            .map(|i| 5.0 - 0.3 * (i as f64 - 12.0).abs())
            .collect();
        (pts, g)
    }

    /// FND-346: the comparison declines a device answer 0.05 dB off, accepts one
    /// within the bound, reads a device null as a null, and declines a NaN.
    #[test]
    fn the_spot_check_declines_a_perturbed_device_answer() {
        let sample = [(0, 1.0, 1.0), (1, 5.05, 5.0)];
        let miss = pattern_spot_miss(&sample, 0.01).expect("0.05 dB is beyond 0.01 dB");
        assert_eq!(miss.row, 1);
        assert!((miss.equivalent_db - 0.0502).abs() < 0.002, "{miss:?}");
        assert_eq!(pattern_spot_miss(&[(0, 5.004, 5.0)], 0.01), None);
        // A device null at -134 dBi where the CPU prints the -999.99 sentinel.
        assert_eq!(
            pattern_spot_miss(&[(0, 5.0, 5.0), (1, -134.0, -999.99)], 0.01),
            None
        );
        // A row 40 dB below the peak is judged against a thousandth of the peak's
        // power: f32 noise there (about 2e-7 of the peak) passes, a dB off does not.
        assert_eq!(
            pattern_spot_miss(&[(0, 0.0, 0.0), (1, -39.9999, -40.0)], 0.01),
            None
        );
        assert!(pattern_spot_miss(&[(0, 0.0, 0.0), (1, -41.0, -40.0)], 0.01).is_some());
        assert!(pattern_spot_miss(&[(0, f64::NAN, 5.0)], 0.01).is_some());
        // The same 0.05 dB passes at a looser bound.
        assert_eq!(pattern_spot_miss(&sample, 0.1), None);
    }

    #[test]
    fn the_sample_has_the_peak_and_a_spread() {
        let (_, g) = grid();
        let idx = spot_indices(&g);
        assert!(
            idx.contains(&12) && idx.contains(&0) && idx.contains(&23),
            "{idx:?}"
        );
        assert!(
            idx.len() <= 8 && idx.windows(2).all(|w| w[0] < w[1]),
            "{idx:?}"
        );
        assert_eq!(spot_indices(&[1.0, 2.0, 3.0]), vec![0, 1, 2]);
        assert!(spot_indices(&[]).is_empty());
    }

    /// FND-346: the wiring. A perturbed device answer is not printed, the f64 rows
    /// are, and the sentence names the origin; an honest answer is kept. Deleting
    /// the call to the check turns the first half red.
    #[test]
    fn a_perturbed_device_pattern_is_replaced_by_the_cpu_rows() {
        let (pts, g) = grid();
        let cpu = |p: &[FarFieldPoint]| -> Vec<PatternRow> {
            p.iter()
                .map(|q| cpu_row(q, 5.0 - 0.3 * (q.phi_deg / 15.0 - 12.0).abs()))
                .collect()
        };
        let honest = || {
            Ok(pts
                .iter()
                .zip(&g)
                .map(|(p, &t)| gpu_row(p.theta_deg, p.phi_deg, t))
                .collect::<Vec<_>>())
        };
        let (rows, on_device) =
            device_pattern_or_cpu(DeviceOrigin::ExplicitGpu, &pts, 0.01, honest, cpu);
        assert!(on_device);
        assert!(rows.iter().all(|r| r.e_field.is_none()), "device rows kept");

        // Every row 0.05 dB high, as a subtly wrong device would give.
        let off = || {
            Ok(pts
                .iter()
                .zip(&g)
                .map(|(p, &t)| gpu_row(p.theta_deg, p.phi_deg, t + 0.05))
                .collect::<Vec<_>>())
        };
        let (rows, on_device) =
            device_pattern_or_cpu(DeviceOrigin::ExplicitGpu, &pts, 0.01, off, cpu);
        assert!(!on_device);
        assert_eq!(rows.len(), pts.len());
        assert!(
            (rows[12].gain_total_dbi - 5.0).abs() < 1e-12,
            "the f64 row, not 5.05"
        );
    }

    /// FND-346: a device that cannot give a pattern falls back with its own cause.
    #[test]
    fn each_decline_prints_its_own_cause() {
        let o = DeviceOrigin::HybridLane;
        let no = declined_sentence(o, &RpDeclined::NoAdapter("no Vulkan".into()));
        assert!(no.contains("--exec hybrid (GPU lane): the device pattern was not computed (no wgpu adapter available (no Vulkan))"), "{no}");
        let dev = declined_sentence(o, &RpDeclined::DeviceFailed("out of memory".into()));
        assert!(
            dev.contains("the device request failed (out of memory)"),
            "{dev}"
        );
        assert!(!dev.contains("no wgpu adapter"), "{dev}");
        let rb = declined_sentence(
            DeviceOrigin::AutoPick,
            &RpDeclined::Readback("device lost".into()),
        );
        assert!(rb.starts_with("warning: exec auto: "), "{rb}");
        assert!(
            rb.contains("the readback failed (device lost)") && !rb.contains("no wgpu adapter"),
            "{rb}"
        );
        for s in [&no, &dev, &rb] {
            assert!(s.ends_with("falling back to CPU RP"), "{s}");
        }
    }

    #[test]
    fn the_spot_check_sentence_carries_the_phrase_the_tests_key_on() {
        assert!(spot_miss_sentence(
            DeviceOrigin::ExplicitGpu,
            &SpotMiss {
                row: 3,
                device_dbi: 1.0,
                cpu_dbi: 1.1,
                equivalent_db: 0.1
            },
            0.01
        )
        .contains(SPOT_CHECK_DECLINE));
    }
}
