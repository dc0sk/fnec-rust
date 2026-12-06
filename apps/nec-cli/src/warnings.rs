// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

use nec_solver::GroundModel;

use super::solve_session::SolverMode;

pub(super) fn warn_pulse_mode_experimental(solver_mode: SolverMode) {
    if !matches!(solver_mode, SolverMode::Pulse | SolverMode::Continuity) {
        return;
    }
    eprintln!(
        "warning: pulse/continuity solver modes are EXPERIMENTAL and known-inaccurate for \
thin-wire antennas. The pulse-basis Pocklington EFIE diverges from the physical solution \
as segment count increases. Use --solver hallen or --solver sinusoidal for accurate results."
    );
}

pub(super) fn warn_near_field_over_finite_ground(
    deck: &nec_model::deck::NecDeck,
    ground: &GroundModel,
) {
    if let Some(w) = nec_solver::validate::near_field_over_finite_ground_warning(deck, ground) {
        eprintln!("warning: {w}");
    }
}

// NT card support is implemented (PH8-CHK-004): NT cards are stamped in the solve
// path via `nec_solver::build_deck_stamps`, which warns on malformed/unsupported
// cards. The former blanket "deferred support" warning was removed.

// PT cards are applied to the current output in solve_session (PH9-CHK-004);
// no deferred-support warning is emitted.

/// Which request put a point on the device, so a sentence about the device names
/// the flag the user typed, not `--exec gpu` whatever they typed (FND-358).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DeviceOrigin {
    /// The user passed `--exec gpu` (and a probe, which has no automatic pick).
    ExplicitGpu,
    /// `--exec hybrid`: the GPU lane takes points the CPU pool would queue.
    HybridLane,
    /// No `--exec`: fnec's calibrated pick chose the device.
    AutoPick,
}

impl DeviceOrigin {
    /// How a sentence names the request.
    pub(super) fn label(self) -> &'static str {
        match self {
            DeviceOrigin::ExplicitGpu => "--exec gpu",
            DeviceOrigin::HybridLane => "--exec hybrid (GPU lane)",
            DeviceOrigin::AutoPick => "exec auto",
        }
    }
}

/// The origin of a point that runs on the device, from two run-level values: the
/// mode fnec settled on (after the automatic pick) and whether `--exec` was
/// typed. Hybrid is never picked automatically, so it is always the user's.
pub(super) fn device_origin(requested: super::ExecutionMode, explicit: bool) -> DeviceOrigin {
    match (requested, explicit) {
        (super::ExecutionMode::Hybrid, _) => DeviceOrigin::HybridLane,
        (_, true) => DeviceOrigin::ExplicitGpu,
        (_, false) => DeviceOrigin::AutoPick,
    }
}

/// The small-deck sentence of an explicit `--exec gpu`, or `None`.
///
/// Where the crossover is is the host's (`fnec calibrate`), so this speaks only
/// from a calibration: on an uncalibrated host it says nothing — there is no
/// measurement to quote. Silent for `HybridLane`, whose lane is additive: a point
/// it takes is one the CPU pool would have queued, so "slower than the CPU" is not
/// a defect of the user's choice. Silent for `AutoPick` too: the pick judged a
/// sweep against `sweep_min_segs`, this sentence against `one_point_min_segs`, so
/// a deck the pick chose can sit below the latter and the sentence would
/// contradict the choice fnec just announced.
pub(super) fn small_deck_warning(
    origin: DeviceOrigin,
    segments: usize,
    cal: &super::exec_calibration::Calibration,
) -> Option<String> {
    if origin != DeviceOrigin::ExplicitGpu {
        return None;
    }
    match cal.one_point_min_segs {
        Some(t) if segments < t => Some(format!(
            "warning: --exec gpu on a {segments}-segment deck: on this host the GPU-resident \
             dense solve is slower than the CPU below {t} segments (`fnec calibrate`). \
             Without --exec, fnec picks the faster one"
        )),
        None => Some(format!(
            "warning: --exec gpu: on this host the GPU-resident dense solve did not beat the \
             CPU at any size measured (up to {} segments, `fnec calibrate`)",
            cal.measured_up_to
        )),
        Some(_) => None,
    }
}

/// Say so when an explicit `--exec gpu` sends a deck below the crossover to the
/// GPU-resident dense solve. Once per process, not once per sweep point.
pub(super) fn warn_gpu_resident_solve_is_slower(origin: DeviceOrigin, segments: usize) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let Ok(Some(cal)) = super::exec_calibration::loaded() else {
        return;
    };
    if let Some(msg) = small_deck_warning(origin, segments, cal) {
        ONCE.call_once(|| eprintln!("{msg}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec_calibration::Calibration;
    use crate::ExecutionMode;

    /// A calibration whose single-point crossover is 550 segments.
    fn calibration(one_point: Option<usize>) -> Calibration {
        let mut c: Calibration = toml::from_str(
            "schema = 1\nepoch = 1\none_point_min_segs = 550\nsweep_min_segs = 550\n\
             sweep_threads = 4\nmeasured_up_to = 2000\n\n[key]\nadapter = \"A GPU\"\n\
             backend = \"Vulkan\"\ndevice_type = \"DiscreteGpu\"\ndriver = \"0\"\n\
             cpu = \"A CPU\"\n",
        )
        .expect("the calibration parses");
        c.one_point_min_segs = one_point;
        c
    }

    /// FND-358: only a typed `--exec gpu` is told its deck is too small for the
    /// device. Hybrid's lane is additive and the pick judged by its own number.
    #[test]
    fn the_small_deck_warning_speaks_only_to_an_explicit_gpu_request() {
        let cal = calibration(Some(550));
        let w = small_deck_warning(DeviceOrigin::ExplicitGpu, 55, &cal).expect("speaks");
        assert!(w.contains("--exec gpu on a 55-segment deck"), "{w}");
        assert!(w.contains("below 550 segments"), "{w}");
        assert_eq!(small_deck_warning(DeviceOrigin::HybridLane, 55, &cal), None);
        assert_eq!(small_deck_warning(DeviceOrigin::AutoPick, 55, &cal), None);
        // Past the crossover nobody is told anything.
        assert_eq!(
            small_deck_warning(DeviceOrigin::ExplicitGpu, 600, &cal),
            None
        );
        // "Never beat the CPU" is explicit-only for the same reasons.
        let never = calibration(None);
        assert!(small_deck_warning(DeviceOrigin::ExplicitGpu, 5000, &never).is_some());
        assert_eq!(
            small_deck_warning(DeviceOrigin::HybridLane, 5000, &never),
            None
        );
    }

    /// FND-358: the wiring `solve_one` uses. A pure function of the two run-level
    /// values, so a lane that passed `ExplicitGpu` would turn this red in CI.
    #[test]
    fn the_origin_is_what_the_user_asked_for() {
        assert_eq!(
            device_origin(ExecutionMode::Hybrid, true),
            DeviceOrigin::HybridLane
        );
        assert_eq!(
            device_origin(ExecutionMode::Gpu, true),
            DeviceOrigin::ExplicitGpu
        );
        assert_eq!(
            device_origin(ExecutionMode::Gpu, false),
            DeviceOrigin::AutoPick
        );
        assert_eq!(DeviceOrigin::ExplicitGpu.label(), "--exec gpu");
        assert_eq!(DeviceOrigin::HybridLane.label(), "--exec hybrid (GPU lane)");
        assert_eq!(DeviceOrigin::AutoPick.label(), "exec auto");
    }
}
