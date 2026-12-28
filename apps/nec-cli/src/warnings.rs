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

/// `NE`/`NH` points over a finite ground whose field has nothing of the ground in it
/// (FND-562), at the highest of the run's frequencies, where the far limit is nearest.
pub(super) fn warn_near_field_without_reflection(
    deck: &nec_model::deck::NecDeck,
    segs: &[nec_solver::Segment],
    freqs_hz: &[f64],
    ground: &GroundModel,
) {
    let (mut points, magnetic) = super::solve_session::near_field_points(deck);
    points.extend(magnetic);
    let highest = freqs_hz.iter().copied().fold(0.0, f64::max);
    if points.is_empty() || highest <= 0.0 {
        return;
    }
    let n = nec_solver::points_without_reflection(segs, &points, highest, ground);
    let where_they_are = [
        (
            n.below,
            "below the ground, where the field is another",
            String::new(),
        ),
        (
            n.at_foot,
            "at the foot of a wire on the ground",
            String::new(),
        ),
        (
            n.far,
            "beyond what the ground's integrals resolve",
            if freqs_hz.len() > 1 {
                format!(" at {} MHz, the highest frequency", highest / 1e6)
            } else {
                String::new()
            },
        ),
    ];
    for (count, place, when) in where_they_are {
        if count > 0 {
            eprintln!(
                "warning: {count} of {} NE/NH points are {place}{when}: the field printed there is \
                 the wires' own, without the ground (FND-562)",
                points.len()
            );
        }
    }
}

/// `NE`/`NH` points inside a wire, where the field printed is the surface's (FND-558).
pub(super) fn warn_near_field_inside_wires(
    deck: &nec_model::deck::NecDeck,
    segs: &[nec_solver::Segment],
) {
    let (mut points, magnetic) = super::solve_session::near_field_points(deck);
    points.extend(magnetic);
    let inside = nec_solver::points_inside_wires(segs, &points);
    if inside > 0 {
        eprintln!(
            "warning: {inside} of {} NE/NH points lie inside a wire (nearer its axis than its \
             radius); the field printed there is the one at the wire's surface",
            points.len()
        );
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

/// The run-level facts a sentence about the device needs, passed to every point
/// as one value: who asked for the device, and whether the run is a sweep — which
/// decides the crossover it is judged by (FND-402). Built once per run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RunDevice {
    pub(super) origin: DeviceOrigin,
    pub(super) sweep: bool,
}

/// The small-deck sentence of an explicit `--exec gpu`, or `None`.
///
/// It speaks only from a calibration the automatic pick would have used: one of
/// this host (`key`, the device the run is on; `None` is no device) and, for a
/// sweep, measured on this run's thread count — the rule is
/// [`crate::exec_profile::crossover`], the pick's own, so the sentence quotes the
/// crossover the pick would apply (a sweep's, not the single point's). Otherwise
/// it says nothing: there is no measurement to quote, as on an uncalibrated host.
///
/// Silent for `HybridLane`, whose lane is additive: a point it takes is one the
/// CPU pool would have queued, so "slower than the CPU" is not a defect of the
/// user's choice. Silent for `AutoPick` too: the pick may have judged by a fresh
/// calibration measured at its offer, while this reads the file as loaded before
/// it, so the sentence could contradict the choice fnec just announced.
pub(super) fn small_deck_warning(
    run: RunDevice,
    segments: usize,
    cal: &super::exec_calibration::Calibration,
    threads: usize,
    key: Option<&super::exec_calibration::HostKey>,
) -> Option<String> {
    if run.origin != DeviceOrigin::ExplicitGpu || key != Some(&cal.key) {
        return None;
    }
    let what = if run.sweep { "a sweep" } else { "one point" };
    match super::exec_profile::crossover(cal, run.sweep, threads) {
        super::exec_profile::Crossover::At { from: t, .. } if segments < t => Some(format!(
            "warning: --exec gpu on a deck that solves {segments} segments: on this host the \
             GPU-resident dense solve is slower than the CPU for {what} below {t} segments \
             (`fnec calibrate`). Without --exec, fnec picks the faster one"
        )),
        super::exec_profile::Crossover::Never { up_to } => Some(format!(
            "warning: --exec gpu: on this host the GPU-resident dense solve did not beat the \
             CPU for {what} at any size measured (up to {up_to} solved segments, `fnec \
             calibrate`)"
        )),
        super::exec_profile::Crossover::At { .. } | super::exec_profile::Crossover::Stale(_) => {
            None
        }
    }
}

/// Say so when an explicit `--exec gpu` sends a deck below the crossover to the
/// GPU-resident dense solve. Once per process, not once per sweep point. Called
/// where the device solve is taken, so the device is up and its key is free.
pub(super) fn warn_gpu_resident_solve_is_slower(run: RunDevice, segments: usize) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if run.origin != DeviceOrigin::ExplicitGpu {
        return;
    }
    let Ok(Some(cal)) = super::exec_calibration::loaded() else {
        return;
    };
    let key = super::exec_calibration::current_key();
    if let Some(msg) = small_deck_warning(
        run,
        segments,
        cal,
        rayon::current_num_threads(),
        key.as_ref(),
    ) {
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

    fn run(origin: DeviceOrigin, sweep: bool) -> RunDevice {
        RunDevice { origin, sweep }
    }

    /// FND-358: only a typed `--exec gpu` is told its deck is too small for the
    /// device. Hybrid's lane is additive and the pick judged by its own number.
    #[test]
    fn the_small_deck_warning_speaks_only_to_an_explicit_gpu_request() {
        let cal = calibration(Some(550));
        let key = Some(&cal.key);
        let explicit = run(DeviceOrigin::ExplicitGpu, false);
        let w = small_deck_warning(explicit, 55, &cal, 4, key).expect("speaks");
        assert_eq!(
            w,
            "warning: --exec gpu on a deck that solves 55 segments: on this host the \
             GPU-resident dense solve is slower than the CPU for one point below 550 segments \
             (`fnec calibrate`). Without --exec, fnec picks the faster one"
        );
        let hybrid = run(DeviceOrigin::HybridLane, false);
        assert_eq!(small_deck_warning(hybrid, 55, &cal, 4, key), None);
        let auto = run(DeviceOrigin::AutoPick, false);
        assert_eq!(small_deck_warning(auto, 55, &cal, 4, key), None);
        // Past the crossover nobody is told anything.
        assert_eq!(small_deck_warning(explicit, 600, &cal, 4, key), None);
        // "Never beat the CPU" is explicit-only for the same reasons.
        let never = calibration(None);
        let w = small_deck_warning(explicit, 5000, &never, 4, key).expect("speaks");
        assert!(w.contains("did not beat the CPU for one point"), "{w}");
        assert_eq!(small_deck_warning(hybrid, 5000, &never, 4, key), None);
    }

    /// FND-402: a sweep is judged by the sweep's crossover, as the pick judges it —
    /// in both directions, on a host whose two crossovers differ.
    #[test]
    fn a_sweep_is_warned_by_the_sweep_crossover() {
        let explicit_sweep = run(DeviceOrigin::ExplicitGpu, true);
        // One point from 500, a sweep from 1000 (this workstation's file).
        let mut cal = calibration(Some(500));
        cal.sweep_min_segs = Some(1000);
        let key = Some(&cal.key);
        let w = small_deck_warning(explicit_sweep, 700, &cal, 4, key).expect("700 < 1000");
        assert!(w.contains("for a sweep below 1000 segments"), "{w}");
        // The converse: a sweep crossover below the single point's.
        cal.one_point_min_segs = Some(1000);
        cal.sweep_min_segs = Some(500);
        assert_eq!(small_deck_warning(explicit_sweep, 700, &cal, 4, key), None);
        // And the single point keeps its own.
        let one = run(DeviceOrigin::ExplicitGpu, false);
        assert!(small_deck_warning(one, 700, &cal, 4, key).is_some());
    }

    /// The sentence speaks only from a calibration the pick would have used: not
    /// from one measured on another thread count (for a sweep), on another
    /// device, or with no device at all.
    #[test]
    fn a_calibration_the_pick_would_not_use_says_nothing() {
        let cal = calibration(Some(550));
        let explicit_sweep = run(DeviceOrigin::ExplicitGpu, true);
        // calibration() records sweep_threads = 4.
        assert!(small_deck_warning(explicit_sweep, 55, &cal, 4, Some(&cal.key)).is_some());
        assert_eq!(
            small_deck_warning(explicit_sweep, 55, &cal, 8, Some(&cal.key)),
            None
        );
        // A single point does not depend on the thread count.
        let one = run(DeviceOrigin::ExplicitGpu, false);
        assert!(small_deck_warning(one, 55, &cal, 8, Some(&cal.key)).is_some());
        let mut other = cal.key.clone();
        other.adapter = "Another GPU".to_string();
        assert_eq!(small_deck_warning(one, 55, &cal, 4, Some(&other)), None);
        assert_eq!(small_deck_warning(one, 55, &cal, 4, None), None);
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
