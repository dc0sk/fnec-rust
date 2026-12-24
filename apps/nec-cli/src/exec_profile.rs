use std::path::Path;

use nec_solver::HallenBasis;

const FOURNEC2_DROPIN_KERNEL_STEMS: &[&str] = &[
    "nec2dxs500",
    "nec2dxs1k5",
    "nec2dxs3k0",
    "nec2dxs5k0",
    "nec2dxs8k0",
    "nec2dxs11k",
];

fn contains_ascii_token(haystack: &str, token: &str) -> bool {
    haystack.match_indices(token).any(|(start, _)| {
        let end = start + token.len();
        let left = haystack[..start].chars().next_back();
        let right = haystack[end..].chars().next();
        let left_ok = left.map_or(true, |c| !c.is_ascii_alphanumeric());
        let right_ok = right.map_or(true, |c| !c.is_ascii_alphanumeric());
        left_ok && right_ok
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ExecutionMode {
    Cpu,
    Hybrid,
    Gpu,
}

impl ExecutionMode {
    pub(crate) fn as_cli_str(self) -> &'static str {
        match self {
            ExecutionMode::Cpu => "cpu",
            ExecutionMode::Hybrid => "hybrid",
            ExecutionMode::Gpu => "gpu",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CompatibilityProfile {
    Native,
    FourNec2DropIn,
}

// The CPU/GPU crossover is this host's, measured by `fnec calibrate`
// (`exec_calibration`). It used to be two constants measured on one machine and
// shipped to every user (550 on an RTX 2080 Ti beside a 24-thread CPU, 500 on a
// GTX 1080 Ti — FND-219 records the measurements); a single host's crossover is
// not a property of fnec.

/// What `--exec` resolves to when it is not given, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AutoExecChoice {
    pub(super) mode: ExecutionMode,
    pub(super) reason: String,
}

/// Pick the CPU or the GPU for a run without `--exec`.
///
/// `deck_class` is whether the deck is one the device solves (the shared class,
/// and no stamps of any kind). `calibration` is this host's measured crossover
/// (`fnec calibrate`): `Ok(None)` when there is none, `Err` when the file cannot be
/// read. Without one the pick is the CPU and says how to get one. `device` is asked
/// only once the deck qualifies on everything else, so a small or ineligible deck
/// never touches the GPU; it returns the device's dense capacity and the host key
/// the calibration must match, or `None` without a hardware adapter.
///
/// Only ever `Cpu` or `Gpu`. It used to pick `Hybrid` for every multi-point run,
/// which since the parallel CPU sweep is the CPU path plus a warning about a lane
/// nobody asked for.
#[allow(clippy::too_many_arguments)] // the pick's inputs; a struct would only rename them
pub(super) fn auto_select_execution_mode(
    segments: usize,
    unknowns: usize,
    freq_points: usize,
    threads: usize,
    deck_class: Result<(), &str>,
    calibration: Result<Option<&super::exec_calibration::Calibration>, &str>,
    declined: bool,
    device: impl FnOnce() -> Option<(usize, super::exec_calibration::HostKey)>,
) -> AutoExecChoice {
    let cpu = |reason: String| AutoExecChoice {
        mode: ExecutionMode::Cpu,
        reason,
    };
    if let Err(why) = deck_class {
        return cpu(format!("not a deck the GPU solves: {why}"));
    }
    let cal = match calibration {
        Err(why) => return cpu(format!("the host's calibration could not be read: {why}")),
        // Said without probing for a GPU — every run would pay for it — so it
        // must hold on a host that has none.
        Ok(None) if declined => {
            return cpu(
                "calibration was declined on this host earlier; `fnec calibrate` measures it \
                 any time"
                    .to_string(),
            )
        }
        Ok(None) => {
            return cpu(
                "no calibration for this host — if it has a GPU, `fnec calibrate` lets it be \
                 picked"
                    .to_string(),
            )
        }
        Ok(Some(c)) => c,
    };
    let sweep = freq_points > 1;
    let what = if sweep { "a sweep" } else { "one point" };
    let (threshold, thin) = match crossover(cal, sweep, threads) {
        Crossover::Stale(why) => return cpu(why),
        Crossover::Never { up_to } => {
            return cpu(format!(
                "the GPU did not beat the CPU for {what} on this host up to {up_to} solved \
                 segments (`fnec calibrate`)"
            ))
        }
        Crossover::At { from, closing_wins } => (from, thin_evidence(closing_wins)),
    };
    // The threshold as the reason quotes it: with what it rests on, when that is
    // fewer winning sizes than `fnec calibrate` stops at (FND-411).
    let quoted = thin.map_or(threshold.to_string(), |t| format!("{threshold}; {t}"));
    if segments < threshold {
        return cpu(format!(
            "this deck solves {segments} segments, below this host's GPU crossover for \
             {what} ({quoted})"
        ));
    }
    match device() {
        None => cpu("no hardware GPU".to_string()),
        Some((_, key)) if key != cal.key => cpu(format!(
            "this host's calibration was measured on {} (driver {}) beside {}, not on this \
             {} (driver {}) beside {} — run `fnec calibrate` again",
            cal.key.adapter, cal.key.driver, cal.key.cpu, key.adapter, key.driver, key.cpu
        )),
        Some((capacity, _)) if unknowns > capacity => cpu(format!(
            "{unknowns} unknowns, more than the GPU holds ({capacity})"
        )),
        Some(_) => AutoExecChoice {
            mode: ExecutionMode::Gpu,
            reason: format!(
                "this deck solves {segments} segments, at or above this host's GPU crossover \
                 for {what} ({quoted}); the device solve is f32, residual-checked, and within 2 Ω of \
                 the CPU — pass --exec cpu for the CPU's digits"
            ),
        },
    }
}

/// Why a Hallén solve in `basis` never runs on the device, as a sentence; `None` for
/// the basis the device solves. `named` is whether `--hallen-basis` was given.
pub(super) fn basis_off_the_device(basis: HallenBasis, named: bool) -> Option<String> {
    (basis != nec_solver::PULSE_ROUTE_BASIS).then(|| {
        format!(
            "the {}basis `linear` runs on the CPU",
            if named { "" } else { "default " }
        )
    })
}

/// How to get a device solve, said after [`basis_off_the_device`].
pub(super) const DEVICE_BASIS_REMEDY: &str = "the device solves `--hallen-basis pulse` only";

/// What the `exec auto` line says of a run in a basis the device does not solve:
/// `why` ([`basis_off_the_device`]), and, where the pick for the same deck in the
/// device's basis (`in_pulse`) would have been the device, how to get that.
pub(super) fn auto_off_the_device(why: &str, in_pulse: Option<AutoExecChoice>) -> AutoExecChoice {
    let on_device = in_pulse.is_some_and(|c| c.mode == ExecutionMode::Gpu);
    AutoExecChoice {
        mode: ExecutionMode::Cpu,
        reason: if on_device {
            format!("{why}; `--hallen-basis pulse` solves this deck on the GPU")
        } else {
            why.to_string()
        },
    }
}

/// Which of a calibration's crossovers applies to a run (FND-402): the sweep's for
/// more than one frequency, measured on `sweep_threads` CPU threads and so said of
/// no other count; the single point's otherwise. Counts are the segments the deck
/// solves (`SolverMode::geometry`), as `fnec calibrate` records them (FND-401).
///
/// The one owner of the rule: the automatic pick and the explicit `--exec gpu`
/// warning both read it, so the sentence cannot quote a crossover the pick would
/// not apply. The host-key check is not here: the pick asks the device last, so
/// that a small deck never touches it, and the warning runs with the device up.
/// `fnec calibrate`'s summary reads it too (FND-411).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Crossover {
    /// The device is faster from `from` solved segments. `closing_wins` is how
    /// many sizes it won from there to the end of what was measured, all of them by
    /// the threshold's rule; `None` for a file with no samples of the kind.
    At {
        from: usize,
        closing_wins: Option<usize>,
    },
    /// The device beat the CPU nowhere up to this many solved segments.
    Never { up_to: usize },
    /// The calibration says nothing about this run; why, as a sentence.
    Stale(String),
}

pub(super) fn crossover(
    cal: &super::exec_calibration::Calibration,
    sweep: bool,
    threads: usize,
) -> Crossover {
    if sweep && cal.sweep_threads != threads {
        return Crossover::Stale(format!(
            "this host's sweep calibration was measured with {} CPU threads, this run has \
             {threads} — run `fnec calibrate` again",
            cal.sweep_threads
        ));
    }
    use super::exec_calibration::{ONE_POINT, SWEEP};
    let (threshold, kind) = if sweep {
        (cal.sweep_min_segs, SWEEP)
    } else {
        (cal.one_point_min_segs, ONE_POINT)
    };
    match threshold {
        None => Crossover::Never {
            up_to: measured_up_to(cal, kind),
        },
        Some(from) => {
            let wins = cal
                .samples
                .iter()
                .filter(|s| s.kind == kind && s.segments >= from)
                .count();
            Crossover::At {
                from,
                closing_wins: (wins > 0).then_some(wins),
            }
        }
    }
}

/// What a threshold rests on, when that is less than `fnec calibrate` asks for:
/// a run stops after [`WINS_TO_STOP`] winning sizes in a row, or earlier when a
/// CPU run passes its budget, and then the threshold may rest on one size at the
/// edge of what was measured (FND-411: this workstation's sweep, 1000, won there
/// only). `None` when it rests on the full count, or when nothing says.
///
/// [`WINS_TO_STOP`]: super::exec_calibration::WINS_TO_STOP
pub(super) fn thin_evidence(closing_wins: Option<usize>) -> Option<String> {
    match closing_wins? {
        w if w >= super::exec_calibration::WINS_TO_STOP => None,
        1 => Some("the GPU won at only the largest size measured".to_string()),
        w => Some(format!(
            "the GPU won at only the {w} largest sizes measured"
        )),
    }
}

/// The largest size `kind` was measured at: its own last sample, since each kind
/// stops on its own rule. The stored `measured_up_to` is the smaller of the two
/// kinds', so a "never, up to N" read from it named the other kind's size where
/// that was smaller (FND-411); it is the answer only for a file with no samples of
/// `kind`, where it is still true, as a lower bound.
fn measured_up_to(cal: &super::exec_calibration::Calibration, kind: &str) -> usize {
    cal.samples
        .iter()
        .rev()
        .find(|s| s.kind == kind)
        .map_or(cal.measured_up_to, |s| s.segments)
}

/// The profile the program's name asks for. Takes the raw name: a stem that is
/// not valid Unicode is `Native` (FND-433).
pub(super) fn detect_compatibility_profile(
    argv0: impl AsRef<std::ffi::OsStr>,
) -> CompatibilityProfile {
    let stem = Path::new(argv0.as_ref())
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    let is_known_dropin_kernel_name = FOURNEC2_DROPIN_KERNEL_STEMS
        .iter()
        .any(|name| contains_ascii_token(&stem, name));
    if is_known_dropin_kernel_name || stem.contains("4nec2") {
        CompatibilityProfile::FourNec2DropIn
    } else {
        CompatibilityProfile::Native
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec_calibration::{Calibration, Sample, ONE_POINT, SWEEP};

    /// `kind`'s samples at `sizes`; the GPU wins from `wins_from` on (never if `None`).
    fn samples(kind: &str, sizes: &[usize], wins_from: Option<usize>) -> Vec<Sample> {
        sizes
            .iter()
            .map(|&n| {
                let win = wins_from.is_some_and(|w| n >= w);
                let (cpu, gpu) = if win { (500.0, 100.0) } else { (100.0, 500.0) };
                Sample {
                    kind: kind.to_string(),
                    segments: n,
                    cpu_ms: [cpu - 5.0, cpu, cpu + 5.0],
                    gpu_ms: [gpu - 5.0, gpu, gpu + 5.0],
                }
            })
            .collect()
    }

    /// A calibration with no samples, both thresholds as given.
    fn bare(one_point: Option<usize>, sweep: Option<usize>, measured_up_to: usize) -> Calibration {
        let mut c: Calibration = toml::from_str(
            "schema = 1\nepoch = 1\nsweep_threads = 4\nmeasured_up_to = 0\n\n[key]\n\
             adapter = \"A GPU\"\nbackend = \"Vulkan\"\ndevice_type = \"DiscreteGpu\"\n\
             driver = \"0\"\ncpu = \"A CPU\"\n",
        )
        .expect("the calibration parses");
        c.one_point_min_segs = one_point;
        c.sweep_min_segs = sweep;
        c.measured_up_to = measured_up_to;
        c
    }

    /// FND-411: a kind that never won says so up to its OWN largest size, not the
    /// smaller of the two kinds' (`measured_up_to`), in both directions.
    #[test]
    fn never_names_the_kinds_own_largest_size() {
        // One point wins from 500 and stops at 700 (three wins); the sweep loses
        // everywhere up to 1000, where the CPU budget stops it.
        let mut cal = bare(Some(500), None, 700);
        cal.samples = samples(ONE_POINT, &[100, 300, 500, 600, 700], Some(500));
        cal.samples
            .extend(samples(SWEEP, &[100, 400, 800, 1000], None));
        assert_eq!(crossover(&cal, true, 4), Crossover::Never { up_to: 1000 });
        assert_eq!(
            crossover(&cal, false, 4),
            Crossover::At {
                from: 500,
                closing_wins: Some(3)
            }
        );

        // The converse: one point never wins up to 1500; the sweep stops at 1000.
        let mut cal = bare(None, Some(800), 1000);
        cal.samples = samples(ONE_POINT, &[100, 700, 1500], None);
        cal.samples
            .extend(samples(SWEEP, &[100, 800, 1000], Some(800)));
        assert_eq!(crossover(&cal, false, 4), Crossover::Never { up_to: 1500 });
    }

    /// FND-411 part B: the pick's reason carries what the threshold rests on when
    /// that is one winning size (this workstation's sweep), on both sides of it,
    /// and nothing for a threshold that rests on three (its single point).
    #[test]
    fn the_pick_says_when_its_threshold_rests_on_one_winning_size() {
        let cal = crate::exec_calibration::tests::workstation();
        let pick = |segments: usize, points: usize| {
            auto_select_execution_mode(
                segments,
                segments,
                points,
                32,
                Ok(()),
                Ok(Some(&cal)),
                false,
                || Some((100_000, cal.key.clone())),
            )
        };
        let thin = "the GPU won at only the largest size measured";
        let below = pick(900, 2);
        assert_eq!(below.mode, ExecutionMode::Cpu);
        assert!(
            below
                .reason
                .contains(&format!("crossover for a sweep (1000; {thin})")),
            "{}",
            below.reason
        );
        let above = pick(1200, 2);
        assert_eq!(above.mode, ExecutionMode::Gpu);
        assert!(
            above
                .reason
                .contains(&format!("crossover for a sweep (1000; {thin})")),
            "{}",
            above.reason
        );
        // The single point rests on three wins: no qualifier, either side.
        for segments in [400, 600] {
            let one = pick(segments, 1);
            assert!(one.reason.contains("for one point (500)"), "{}", one.reason);
            assert!(!one.reason.contains("won at only"), "{}", one.reason);
        }
        // A file with no samples says nothing it does not know.
        let mut bare = cal.clone();
        bare.samples.clear();
        assert_eq!(
            crossover(&bare, true, 32),
            Crossover::At {
                from: 1000,
                closing_wins: None
            }
        );
    }

    /// A file with no samples of a kind (none written, or hand-made) falls back to
    /// the stored `measured_up_to`, which is true of both kinds as a lower bound.
    #[test]
    fn a_file_without_samples_falls_back_to_measured_up_to() {
        let cal = bare(None, None, 700);
        assert_eq!(crossover(&cal, false, 4), Crossover::Never { up_to: 700 });
        assert_eq!(crossover(&cal, true, 4), Crossover::Never { up_to: 700 });
        // Samples of the other kind only: this kind still falls back.
        let mut cal = bare(None, None, 700);
        cal.samples = samples(ONE_POINT, &[100, 1200], None);
        assert_eq!(crossover(&cal, true, 4), Crossover::Never { up_to: 700 });
        assert_eq!(crossover(&cal, false, 4), Crossover::Never { up_to: 1200 });
    }
}
