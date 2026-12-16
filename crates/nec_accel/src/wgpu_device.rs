// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// wgpu device enumeration and no-op compute pipeline (milestone gate G2).
//
// This module provides two public async functions:
//   - `enumerate_compute_adapters` — list every wgpu adapter the runtime can see
//   - `run_noop_compute_pipeline`   — compile + dispatch a trivial WGSL shader to
//     confirm the compute stack is functional; safe to call with no real GPU present
//     (returns `NoAdapterAvailable` rather than panicking when no adapter is found)

/// Summary of a single enumerated wgpu adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterInfo {
    pub name: String,
    pub backend: String,
    pub device_type: String,
    /// The driver's version string (wgpu's `driver_info`, e.g. "595.91.07"): a
    /// driver change moves the CPU/GPU crossover, so a calibration keys on it.
    pub driver: String,
}

impl AdapterInfo {
    fn of(info: &wgpu::AdapterInfo) -> Self {
        Self {
            name: info.name.clone(),
            backend: format!("{:?}", info.backend),
            device_type: format!("{:?}", info.device_type),
            driver: info.driver_info.clone(),
        }
    }
}

/// How long a readback waits for the GPU before giving up on it (FND-196). The
/// device Hallén solve waits this long for each of its GPU jobs, not for the
/// whole solve (FND-420), and a job is tens of milliseconds, so this
/// only ever ends a wait that would not have ended: on a driver fault that is not
/// reported as a lost device — an Xid 13 on the compute class, say — the work's
/// fence never signals, and an unbounded wait held `fnec` for good.
const GPU_WAIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

/// Wait for submitted GPU work and the buffer map to complete, for at most
/// [`GPU_WAIT_TIMEOUT`]. `Err` names why not: the device was lost, the wait timed
/// out, or the map failed — callers then degrade to the CPU path, so a mid-run GPU
/// fault does not abort the process (G9, review-260821), and a fault that never
/// resolves does not hang it (FND-196). wgpu 30 reports a lost device by
/// panicking inside `Device::poll`, not by an `Err`; [`guarded_poll`] catches it
/// (FND-321).
fn await_map<E: std::fmt::Display>(
    device: &wgpu::Device,
    rx: &std::sync::mpsc::Receiver<Result<(), E>>,
) -> Result<(), String> {
    let poll = |t| device.poll(wait_for(t)).map(|_| ());
    wait_readback(poll, rx, GPU_WAIT_TIMEOUT).map_err(|fault| {
        // A lost, hung or unmappable device cannot be trusted. Drop the shared
        // context so the next solve builds a fresh one instead of being pinned
        // to the CPU fallback for the rest of the process. `device` may belong
        // to one of the uncached callers, in which case this discards a healthy
        // context — that costs one rebuild and is cheaper than the alternative.
        if fault.device_suspect {
            invalidate_gpu_context(&fault.why);
        }
        fault.why
    })
}

/// The device wait for everything submitted, bounded by `t`. The bound is what
/// FND-196 is about: `timeout: None` waited for good on a fence that never signals.
fn wait_for(t: std::time::Duration) -> wgpu::PollType {
    wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(t),
    }
}

/// Why a readback did not complete, and whether the device is to blame.
#[derive(Debug)]
struct ReadbackFault {
    why: String,
    device_suspect: bool,
}

/// The device's wait for the submitted work, given the time it may take, with
/// each way it can fail turned into a [`ReadbackFault`].
///
/// wgpu 30's `Device::poll` returns `Err` only for a `Timeout` or a
/// `WrongSubmissionIndex` (`to_poll_error`). Every device error — lost, out of
/// memory, "unexpected", which wgpu treats as lost — arrives as a **panic** from
/// `poll` (`handle_error_fatal`), after wgpu has already marked the device lost,
/// so a caught panic here is a dead device by construction (FND-321). The payload
/// goes into the reason word for word, on one line, so a wgpu panic that is not a
/// loss still says what it was.
fn guarded_poll(
    poll: impl FnOnce(std::time::Duration) -> Result<(), wgpu::PollError>,
    timeout: std::time::Duration,
) -> Result<(), ReadbackFault> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| poll(timeout))) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(wgpu::PollError::Timeout)) => Err(ReadbackFault {
            why: format!(
                "the GPU did not finish within {} s — a device fault the driver did \
                 not report as a lost device (FND-196)",
                timeout.as_secs_f64()
            ),
            device_suspect: true,
        }),
        // Only `WrongSubmissionIndex`: a wait on a submission of another device,
        // or one not yet submitted. Neither happens here (the Hallén solve waits on
        // indices its own queue returned); still blamed on the device: one
        // rebuild is cheap.
        Ok(Err(other)) => Err(ReadbackFault {
            why: format!(
                "wgpu rejected the wait ({other}) — a bug in the poll call, not a device fault"
            ),
            device_suspect: true,
        }),
        Err(payload) => {
            // The same extraction as `nec_worker`'s `process_task_caught`, which
            // this crate cannot depend on.
            let what = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic with a non-string payload".to_string());
            Err(ReadbackFault {
                // wgpu's text spans lines; one warning line keeps its words.
                why: format!(
                    "the device was lost (wgpu: {})",
                    what.split_whitespace().collect::<Vec<_>>().join(" ")
                ),
                device_suspect: true,
            })
        }
    }
}

/// The bounded wait itself, touching no process-wide state: `poll` (the device's
/// wait for the submitted work, given the time it may take, through
/// [`guarded_poll`]), then the map callback, together within `timeout`. The poll
/// is a parameter so each outcome — a timeout, a lost device's panic — can be
/// tested without racing a real GPU.
fn wait_readback<E: std::fmt::Display>(
    poll: impl FnOnce(std::time::Duration) -> Result<(), wgpu::PollError>,
    rx: &std::sync::mpsc::Receiver<Result<(), E>>,
    timeout: std::time::Duration,
) -> Result<(), ReadbackFault> {
    let start = std::time::Instant::now();
    guarded_poll(poll, timeout)?;
    // The poll returned, so the map callback has run or is about to; bounded all
    // the same, since a callback that never arrives would block here instead.
    let left = timeout
        .saturating_sub(start.elapsed())
        .max(std::time::Duration::from_secs(1));
    match rx.recv_timeout(left) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(ReadbackFault {
            why: format!("the buffer map failed ({e})"),
            device_suspect: false,
        }),
        Err(_) => Err(ReadbackFault {
            why: "the buffer map never completed (FND-196)".to_string(),
            device_suspect: true,
        }),
    }
}

/// Relative-residual ceiling for the GPU-resident f32 solve, above which the
/// answer is discarded and the caller falls back to the f64 CPU solve.
///
/// **Re-measured on the rebuilt solve (FND-185, direct LU of the column-scaled M),
/// NVIDIA GTX 1080 Ti, 20 runs each, identical every run:** 2.0e-7 (21 segments),
/// 2.3e-7 (42), 6.3e-7 (51), 1.2e-6 (301) — at least 80x inside the ceiling, and
/// the 301-segment deck that failed before now solves. The table below is the
/// original derivation, on the single-workgroup normal-equations shader, whose
/// marginal cases the ceiling was placed between; it is kept because it is why
/// the value is 1e-4.
///
/// Derived from measurement, not picked. `||y - Mx|| / ||y||` against the f64 CPU
/// solve on a λ/2 dipole, three frequency points each:
///
/// | segments | rel residual   | impedance error |
/// |---------:|---------------:|----------------:|
/// |       51 | 2e-6 .. 1e-5   | none            |
/// |      101 | 3e-6 .. 7e-5   | ≤ 0.5 %         |
/// |      151 | 4e-6 .. 3e-5   | ≤ 0.1 %         |
/// |      151 | 8.9e-4         | **7 %**         |
/// |      201 | 5e-6 .. 4e-5   | ≤ 0.4 %         |
/// |      301 | 7e-5           | 0.7 %           |
/// |      301 | 2.8e-3         | **34 %**        |
/// |      301 | 4.3e-1         | **negative R**  |
///
/// Every good solve sits at or below 7e-5; the smallest bad one is 8.9e-4, an
/// order of magnitude clear. `1e-4` splits them, and corresponds to well under the
/// 2 Ω the GPU path is contracted to. Erring high only costs a CPU fallback, so a
/// different GPU landing slightly noisier fails safe.
const GPU_SOLVE_MAX_REL_RESIDUAL: f64 = 1.0e-4;

/// One `Instance` + `Adapter` + `Device` + `Queue`, shared by every solve-path
/// kernel for the life of the process.
///
/// Each kernel entry point used to build its own from scratch, so a frequency
/// sweep paid full adapter enumeration and device creation **twice per frequency
/// point** — 20 device initialisations for a 10-point sweep, which on an
/// integrated GPU cost more than the solve itself (`--exec gpu` ran ~3x slower
/// than `--exec cpu` on a 301-segment 10-point sweep purely from this).
struct GpuContext {
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// The adapter the shared device was built on — the one that solves, which on
    /// a host with an integrated and a discrete GPU is not simply the first listed.
    adapter: AdapterInfo,
}

/// What an acquisition attempt produced. The two failure variants are kept
/// separate so each caller can keep emitting its own distinct diagnostic.
/// The failures carry the driver's own words, which used to be discarded — so
/// an intermittent `request_device` failure (FND-186) could not be read.
enum GpuAcquire {
    Ready(std::sync::Arc<GpuContext>),
    NoAdapter(String),
    DeviceFailed(String),
}

/// Cache state. A failure is remembered too, but not for good (FND-234): this
/// host's driver hides the adapter or loses the device for a moment (FND-190), and
/// a failure pinned for the process sent every later point of a sweep, and every
/// task of a worker, to the CPU. It is returned without asking the driver until
/// [`backoff`] has passed, then the next caller tries again.
enum GpuCache {
    Untried,
    Ready {
        ctx: std::sync::Arc<GpuContext>,
        /// Consecutive failures before this build; carried so a device that dies
        /// at every dispatch backs off instead of rebuilding at every point.
        failures: u32,
        built: std::time::Instant,
    },
    Failed {
        kind: GpuFailure,
        why: String,
        failures: u32,
        at: std::time::Instant,
    },
}

/// What failed, so a cached failure reports as the original did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GpuFailure {
    /// `request_adapter` found none — a host with no GPU, or one hidden for a
    /// moment (FND-190). Backed off like the others: a GPU-less host re-probes a
    /// few times in its first minute and once a minute after, each cheap.
    NoAdapter,
    /// `request_device` failed.
    DeviceFailed,
    /// The device failed under a dispatch (lost, hung or unmappable).
    Lost,
}

/// How long a cached failure is returned before the next caller retries:
/// 1, 2, 4 … s after the 1st, 2nd, 3rd … consecutive failure, at most 60 s.
fn backoff(failures: u32) -> std::time::Duration {
    let secs = 1u64 << failures.saturating_sub(1).min(6);
    std::time::Duration::from_secs(secs.min(60))
}

/// Whether a failure cached `failures` times, last at `at`, is retried at `now`.
fn retry_due(failures: u32, at: std::time::Instant, now: std::time::Instant) -> bool {
    now.saturating_duration_since(at) >= backoff(failures)
}

/// The consecutive-failure count after a device built at `built`, `failures`
/// failures after the last success, fails under a dispatch at `now`. A device that
/// served for longer than the longest backoff starts the count again.
fn failures_after_loss(failures: u32, built: std::time::Instant, now: std::time::Instant) -> u32 {
    if now.saturating_duration_since(built) > backoff(u32::MAX) {
        1
    } else {
        failures + 1
    }
}

static GPU_CACHE: std::sync::Mutex<GpuCache> = std::sync::Mutex::new(GpuCache::Untried);

/// Every wgpu instance, adapter enumeration, adapter request and device request in
/// this process happens under this lock (FND-186).
///
/// Four threads each creating an `Instance` and enumerating adapters segfaulted
/// the process in 5 of 5 runs on an NVIDIA GTX 1080 Ti (driver 580.178.04,
/// Vulkan, wgpu 29); the same calls one after another, 0 of 5. Test binaries run
/// their GPU tests on parallel threads, which is how `nec_accel`'s unit tests
/// failed intermittently with the name lost — a segfault takes the whole binary.
/// The crash is in the driver's first initialisation: the same four threads did
/// not crash once another test had created a device (0 of 10). Creation is rare
/// and cheap next to the work, so serialising all of it costs nothing.
static WGPU_INIT: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Every wgpu instance in this crate, built from the environment, so the
/// standard wgpu switches work on every route: `WGPU_BACKEND` (`vulkan`, `gl`,
/// …), `WGPU_VALIDATION=1` (the Vulkan validation layer, when installed) and
/// `WGPU_DEBUG` (and the other `WGPU_*` switches wgpu-types reads). Unset, they
/// leave wgpu's defaults. `new_without_display_handle()`
/// reads none of them — `WGPU_BACKEND=gl` silently ran Vulkan (FND-190).
///
/// Also installs [`EnvLogger`] when `RUST_LOG` is set, so wgpu's own messages —
/// validation errors among them — reach stderr; nothing in the workspace
/// installed a logger, so they were dropped.
///
/// The Vulkan validation layer is on only when `WGPU_VALIDATION` asks for it.
/// wgpu's own default turns it on in every debug build, so once the layer was
/// installed on the development host every GPU test loaded it — and the loader
/// crashed inside it when one test named a buffer through `VK_EXT_debug_utils`
/// while another test's `vkEnumeratePhysicalDevices` was `dlclose`-ing a
/// library: a segfault in `libvulkan` that killed the whole test binary, 2 of
/// 30 suite loops on 2026-10-05 (backtrace from the core; FND-214). With the
/// layer off, 0 of 300 runs. Release builds never enabled it.
fn new_instance() -> wgpu::Instance {
    install_env_logger();
    wgpu::Instance::new(instance_descriptor(
        std::env::var_os("WGPU_VALIDATION").is_some(),
    ))
}

/// The descriptor [`new_instance`] builds: wgpu's, from the environment, with
/// the validation layer withdrawn unless `WGPU_VALIDATION` was set. Split out
/// so the decision is testable without touching the process environment.
fn instance_descriptor(validation_requested: bool) -> wgpu::InstanceDescriptor {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    if !validation_requested {
        descriptor
            .flags
            .remove(wgpu::InstanceFlags::VALIDATION | wgpu::InstanceFlags::GPU_BASED_VALIDATION);
    }
    descriptor
}

/// A minimal stderr logger for wgpu's diagnostics, filtered by `RUST_LOG`:
/// comma-separated items, each a level (`warn`) or `target=level`
/// (`wgpu_hal=debug`); the longest matching target prefix wins.
struct EnvLogger {
    default: log::LevelFilter,
    targets: Vec<(String, log::LevelFilter)>,
}

impl EnvLogger {
    fn parse(spec: &str) -> (Self, Vec<String>) {
        let mut logger = EnvLogger {
            default: log::LevelFilter::Off,
            targets: Vec::new(),
        };
        let mut rejected = Vec::new();
        for item in spec.split(',').map(str::trim).filter(|i| !i.is_empty()) {
            let (target, level) = match item.split_once('=') {
                Some((t, l)) => (Some(t.trim()), l.trim()),
                None => (None, item),
            };
            match (target, level.parse::<log::LevelFilter>()) {
                (Some(t), Ok(l)) => logger.targets.push((t.to_owned(), l)),
                (None, Ok(l)) => logger.default = l,
                (_, Err(_)) => rejected.push(item.to_owned()),
            }
        }
        (logger, rejected)
    }

    fn level_for(&self, target: &str) -> log::LevelFilter {
        self.targets
            .iter()
            .filter(|(t, _)| {
                target == t
                    || target
                        .strip_prefix(t.as_str())
                        .is_some_and(|rest| rest.starts_with("::"))
            })
            .max_by_key(|(t, _)| t.len())
            .map_or(self.default, |&(_, l)| l)
    }

    fn max_level(&self) -> log::LevelFilter {
        self.targets
            .iter()
            .map(|&(_, l)| l)
            .fold(self.default, std::cmp::max)
    }
}

impl log::Log for EnvLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= self.level_for(metadata.target())
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            // Not `eprintln!`, which panics when stderr is closed — a worker
            // whose parent has gone would abort inside wgpu's own logging.
            use std::io::Write as _;
            let _ = writeln!(
                std::io::stderr().lock(),
                "[{} {}] {}",
                record.level(),
                record.target(),
                record.args()
            );
        }
    }

    fn flush(&self) {}
}

fn install_env_logger() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let Ok(spec) = std::env::var("RUST_LOG") else {
            return;
        };
        let (logger, rejected) = EnvLogger::parse(&spec);
        for item in rejected {
            eprintln!("warning: RUST_LOG item '{item}' is not a level or target=level; ignored");
        }
        let max = logger.max_level();
        // Fails only if the host program installed a logger first; then it is used.
        if log::set_logger(Box::leak(Box::new(logger))).is_ok() {
            log::set_max_level(max);
        }
    });
}

fn wgpu_init_guard() -> std::sync::MutexGuard<'static, ()> {
    WGPU_INIT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// How many times a device has actually been created. The whole point of the
/// cache is that this stays at 1 no matter how many kernels run, so it is exposed
/// rather than inferred — a cache with no way to observe a miss cannot be tested.
static GPU_BUILDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Number of wgpu devices this process has created for the shared context.
///
/// Stays at `0` on a host with no adapter and at `1` once any kernel has run,
/// rising only if a device was lost and rebuilt.
pub fn gpu_context_build_count() -> usize {
    GPU_BUILDS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Drop the cached context: a kernel saw the device fail mid-run. Without this a
/// transient device loss (a driver reset, say) would pin every later solve to the
/// CPU fallback for the rest of the process, which is worse than what the
/// build-every-time code did. It is recorded as a failure, so the rebuild backs off
/// (FND-234): a device that dies at every dispatch — each of which can wait out
/// [`GPU_WAIT_TIMEOUT`] — is not rebuilt at every point.
fn invalidate_gpu_context(why: &str) {
    if let Ok(mut c) = GPU_CACHE.lock() {
        let now = std::time::Instant::now();
        let failures = match &*c {
            GpuCache::Ready {
                failures, built, ..
            } => failures_after_loss(*failures, *built, now),
            GpuCache::Failed { failures, .. } => failures + 1,
            GpuCache::Untried => 1,
        };
        *c = GpuCache::Failed {
            kind: GpuFailure::Lost,
            why: why.to_string(),
            failures,
            at: now,
        };
    }
}

/// Refuses, in this crate's own unit-test binary, a call that changes the
/// process-wide GPU context (FND-485). libtest runs those tests in parallel in one
/// process, so a drop or a pinned failure lands in the middle of whatever sibling
/// is on the device: two `gpu_test` unit tests dropped the context under
/// `the_shared_gpu_context_is_built_at_most_once`, which then built a second
/// device and failed with nothing to say why. Such a test belongs in a
/// `tests/*.rs` file of its own, with one `#[test]`, where it is its own process.
fn refuse_in_unit_tests(what: &str) {
    if cfg!(test) {
        panic!(
            "{what} changes the process-wide GPU context; a unit test may not call it, \
             because its siblings share the context in parallel (FND-485). Put the test \
             in a tests/*.rs file with one #[test]"
        );
    }
}

/// Drop the shared compute context, so the next caller builds a fresh one.
///
/// For [`crate::gpu_test`]'s re-run (FND-215): a failed adapter or device request
/// is cached until its backoff passes (at least 1 s, FND-234), so without this a
/// re-run straight after a driver fault is handed the first attempt's failure and
/// retries nothing. Panics in this crate's unit tests (FND-485).
#[doc(hidden)]
pub fn forget_shared_gpu_context() {
    refuse_in_unit_tests("forget_shared_gpu_context");
    if let Ok(mut c) = GPU_CACHE.lock() {
        *c = GpuCache::Untried;
    }
}

/// Pin a failed device request in the shared context, as a driver fault at
/// `request_device` does (FND-190): the `failures`-th in a row, `ago` before now.
/// For the tests of the re-run (FND-215) and the backoff (FND-234); nothing else
/// may call it. Panics in this crate's unit tests (FND-485).
#[doc(hidden)]
pub fn pin_shared_gpu_failure_for_test(why: &str, failures: u32, ago: std::time::Duration) {
    refuse_in_unit_tests("pin_shared_gpu_failure_for_test");
    if let Ok(mut c) = GPU_CACHE.lock() {
        *c = GpuCache::Failed {
            kind: GpuFailure::DeviceFailed,
            why: why.to_string(),
            failures,
            at: std::time::Instant::now() - ago,
        };
    }
}

/// Record a device lost under a dispatch, as [`await_map`] does on a fault. For
/// the backoff test (FND-234); nothing else may call it. Panics in this crate's
/// unit tests (FND-485).
#[doc(hidden)]
pub fn lose_shared_gpu_device_for_test(why: &str) {
    refuse_in_unit_tests("lose_shared_gpu_device_for_test");
    invalidate_gpu_context(why);
}

/// The shared context's consecutive-failure count: `None` when it is untried or
/// ready. For the backoff test (FND-234).
#[doc(hidden)]
pub fn shared_gpu_failures_for_test() -> Option<u32> {
    match &*GPU_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
    {
        GpuCache::Failed { failures, .. } => Some(*failures),
        _ => None,
    }
}

/// The shared compute context, building it on first use.
///
/// Not used by [`microbench_zmatrix_dispatch`], which **times** device
/// acquisition as one of its reported metrics — handing it a cached device would
/// corrupt the measurement it exists to produce. Nor by the two
/// `force_fallback_adapter: true` probes, which deliberately select the software
/// adapter rather than the best one.
async fn shared_gpu_context() -> GpuAcquire {
    // Decided and built under one guard, so the first callers of a sweep's
    // parallel points build ONE device instead of racing to build several
    // (FND-186). The wgpu futures resolve synchronously on native backends, and
    // `pollster` is a park loop, not an executor, so blocking here inside a
    // caller's own `block_on` cannot deadlock; nothing below re-enters this lock.
    let mut cache = GPU_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = std::time::Instant::now();
    let prior = match &*cache {
        GpuCache::Ready { ctx, .. } => return GpuAcquire::Ready(ctx.clone()),
        GpuCache::Failed {
            kind,
            why,
            failures,
            at,
        } => {
            if !retry_due(*failures, *at, now) {
                return match kind {
                    GpuFailure::NoAdapter => GpuAcquire::NoAdapter(why.clone()),
                    GpuFailure::DeviceFailed | GpuFailure::Lost => {
                        GpuAcquire::DeviceFailed(why.clone())
                    }
                };
            }
            *failures
        }
        GpuCache::Untried => 0,
    };
    let failed = |kind, why: &String| GpuCache::Failed {
        kind,
        why: why.clone(),
        failures: prior + 1,
        at: now,
    };

    // Always taken after GPU_CACHE, never before it, so the two cannot deadlock.
    let _init = wgpu_init_guard();
    let instance = new_instance();
    let adapter = match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        // Limit bucketing hides a browser's adapter from untrusted content; this
        // is a native solver, so it takes the adapter's real limits.
        apply_limit_buckets: false,
    })) {
        Ok(a) => a,
        Err(e) => {
            let why = e.to_string();
            *cache = failed(GpuFailure::NoAdapter, &why);
            return GpuAcquire::NoAdapter(why);
        }
    };
    let info = adapter.get_info();
    log::info!(
        target: "nec_accel",
        "GPU adapter: {} ({:?}, {:?}, driver {} {})",
        info.name,
        info.backend,
        info.device_type,
        info.driver,
        info.driver_info
    );
    // The downlevel defaults cap a storage binding at 128 MiB, which is what
    // bounds the dense solve's matrix; take what the adapter offers for the two
    // limits the size checks read (2 GiB / 4 GiB on a GTX 1080 Ti).
    let offered = adapter.limits();
    let required_limits = wgpu::Limits {
        max_storage_buffer_binding_size: offered.max_storage_buffer_binding_size,
        max_buffer_size: offered.max_buffer_size,
        ..wgpu::Limits::downlevel_defaults()
    };
    let (device, queue) =
        match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("fnec-shared"),
            required_limits,
            ..Default::default()
        })) {
            Ok(dq) => dq,
            Err(e) => {
                let why = e.to_string();
                *cache = failed(GpuFailure::DeviceFailed, &why);
                return GpuAcquire::DeviceFailed(why);
            }
        };

    GPU_BUILDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let ctx = std::sync::Arc::new(GpuContext {
        device,
        queue,
        adapter: AdapterInfo::of(&info),
    });
    if prior > 0 {
        eprintln!(
            "info: GPU device rebuilt after {prior} failure(s); the device solves again (FND-234)"
        );
    }
    *cache = GpuCache::Ready {
        ctx: ctx.clone(),
        failures: prior,
        built: now,
    };
    GpuAcquire::Ready(ctx)
}

/// Returns every compute-capable adapter visible to wgpu on this system.
///
/// The list may be empty on headless CI hosts without a software rasterizer;
/// that is not an error.
pub async fn enumerate_compute_adapters() -> Vec<AdapterInfo> {
    let _init = wgpu_init_guard();
    let instance = new_instance();

    pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()))
        .into_iter()
        .map(|adapter| AdapterInfo::of(&adapter.get_info()))
        .collect()
}

/// Result of `run_noop_compute_pipeline`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoOpPipelineResult {
    /// The no-op compute pipeline was compiled, dispatched, and submitted successfully.
    Success,
    /// No adapter could be acquired — expected on bare CI hosts without a
    /// software rasterizer.  Not an error; callers should skip, not fail.
    NoAdapterAvailable,
    /// An adapter was found but the device request failed: a broken driver or
    /// stack, which a caller must not read as "no adapter" (FND-296, FND-163's
    /// shape).
    DeviceFailed(String),
}

/// Minimal WGSL compute shader — one thread group, no I/O, no-op body.
const NOOP_WGSL: &str = r#"
@compute @workgroup_size(1)
fn cs_main() {}
"#;

/// Compile and dispatch a trivial WGSL compute shader to verify the wgpu compute
/// stack is operational end-to-end (gate G2 of the Phase 5 milestone sequence).
///
/// Behaviour on hosts without a real GPU:
/// - `force_fallback_adapter: true` causes wgpu to select a software rasterizer
///   (e.g. Mesa llvmpipe / Lavapipe on Linux) if available.
/// - If even that fails, `NoAdapterAvailable` is returned — the pipeline test is
///   not mandatory in bare-metal CI; gate G2 only requires the *code path* to
///   exist without panics.
pub async fn run_noop_compute_pipeline() -> NoOpPipelineResult {
    let init = wgpu_init_guard();
    let instance = new_instance();

    let adapter = match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::None,
        compatible_surface: None,
        force_fallback_adapter: true,
        // Limit bucketing hides a browser's adapter from untrusted content; this
        // is a native solver, so it takes the adapter's real limits.
        apply_limit_buckets: false,
    })) {
        Ok(a) => a,
        Err(_) => return NoOpPipelineResult::NoAdapterAvailable,
    };

    let (device, queue) =
        match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("fnec-noop"),
            required_limits: wgpu::Limits::downlevel_defaults(),
            ..Default::default()
        })) {
            Ok(dq) => dq,
            Err(e) => return NoOpPipelineResult::DeviceFailed(format!("request_device: {e}")),
        };
    drop(init);

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fnec-noop-shader"),
        source: wgpu::ShaderSource::Wgsl(NOOP_WGSL.into()),
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("fnec-noop-layout"),
        bind_group_layouts: &[],
        immediate_size: 0,
    });

    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("fnec-noop-pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader,
        entry_point: Some("cs_main"),
        compilation_options: Default::default(),
        cache: None,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("fnec-noop-encoder"),
    });
    {
        let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("fnec-noop-pass"),
            timestamp_writes: None,
        });
        cpass.set_pipeline(&pipeline);
        // Zero-workgroup dispatch — verifies the pipeline is usable without doing work.
        cpass.dispatch_workgroups(0, 0, 0);
    }
    queue.submit(std::iter::once(encoder.finish()));

    NoOpPipelineResult::Success
}

// ---------------------------------------------------------------------------
// RP far-field wgpu kernel — milestone gate G3
// ---------------------------------------------------------------------------

/// Result of a single RP far-field GPU computation.
///
/// Radiation intensity components are returned as f64 (upcast from f32 shader output).
/// Gain values are derived by the host using the `total_radiated` normalisation.
#[derive(Debug, Clone, Copy)]
pub struct RpGpuResult {
    pub u_theta: f64,
    pub u_phi: f64,
    pub gain_total_dbi: f64,
    pub gain_theta_dbi: f64,
    pub gain_phi_dbi: f64,
    pub axial_ratio: f64,
    pub theta_deg: f64,
    pub phi_deg: f64,
}

/// Why [`run_rp_farfield_batch_wgpu`] returned no pattern. It was `None` for all
/// of these, and the CLI told the user "no wgpu adapter available" for a device
/// lost under the readback (FND-346). A caller falls back to the CPU on any of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RpDeclined {
    /// No wgpu adapter, with the driver's reason.
    NoAdapter(String),
    /// An adapter exists but the device request failed, with the driver's reason.
    DeviceFailed(String),
    /// The dispatch ran and its readback did not complete: a device lost, a wait
    /// that timed out, a map that failed, or a mapped range that was not there —
    /// or the readback held a direction no job wrote (FND-422).
    Readback(String),
    /// The pattern's buffers exceed what the device offers, or its counts a
    /// `u32` (FND-422). The CLI's deck gate keeps every deck far below; this
    /// is the function's own refusal for a direct caller.
    TooLarge(String),
}

impl std::fmt::Display for RpDeclined {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RpDeclined::NoAdapter(why) => write!(f, "no wgpu adapter available ({why})"),
            RpDeclined::DeviceFailed(why) => write!(f, "the device request failed ({why})"),
            RpDeclined::Readback(why) => write!(f, "the readback failed ({why})"),
            RpDeclined::TooLarge(why) => {
                write!(f, "the pattern exceeds the device's limits ({why})")
            }
        }
    }
}

impl RpDeclined {
    /// Whether the decline is a fault of the moment that one re-run may clear —
    /// no adapter, a failed device, a readback that did not complete (a job that
    /// did not run is one) — rather than one of the input: a pattern past the
    /// device's limits declines the same way every time. The GPU tests decide
    /// their re-run through this, as through [`GpuSolveDeclined::is_transient`]
    /// (FND-424). Exhaustive, so a new variant is classified here before it
    /// compiles.
    pub fn is_transient(&self) -> bool {
        match self {
            Self::NoAdapter(_) | Self::DeviceFailed(_) | Self::Readback(_) => true,
            Self::TooLarge(_) => false,
        }
    }
}

/// Result of `run_rp_farfield_wgpu`.
#[derive(Debug, Clone)]
pub enum RpPipelineResult {
    Success(RpGpuResult),
    /// No adapter could be acquired: a legitimate skip.
    NoAdapterAvailable,
    /// An adapter was found but the device request or the readback failed —
    /// a failure, never a skip (FND-296).
    DeviceFailed(String),
}

/// Segment layout expected by the WGSL shader (AoS, f32, 8 floats).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuSegmentF32 {
    mid_x: f32,
    mid_y: f32,
    mid_z: f32,
    dir_x: f32,
    dir_y: f32,
    dir_z: f32,
    length: f32,
    _pad: f32,
}

/// Uniform block for the RP shader (4 × 4 bytes = 16 bytes, aligns to 16).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct RpUniforms {
    k: f32,
    theta_deg: f32,
    phi_deg: f32,
    n_segs: u32,
}

/// Uniform block for the batch RP shader (16 bytes): one job's window of the
/// directions, `point_offset..point_end` (FND-422).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct RpBatchUniforms {
    k: f32,
    n_segs: u32,
    point_end: u32,
    point_offset: u32,
}

/// The compiled WGSL RP far-field shader source.
const RP_WGSL: &str = include_str!("shaders/rp_farfield.wgsl");

/// The compiled WGSL RP far-field batch shader source (all N points, single dispatch).
const RP_BATCH_WGSL: &str = include_str!("shaders/rp_farfield_batch.wgsl");

/// Dispatch the RP far-field WGSL shader for one (θ, φ) observation direction.
///
/// # Arguments
/// * `segments`  — GPU-ready segment list from `nec_accel::kernel_reference::GpuSegment`
/// * `currents`  — solved current vector (complex128 on CPU, downcast to f32 pairs for GPU)
/// * `k`         — wavenumber 2πf/c
/// * `theta_deg` — zenith angle in degrees
/// * `phi_deg`   — azimuth angle in degrees
///
/// Returns `RpPipelineResult::NoAdapterAvailable` when no wgpu adapter can be
/// obtained (headless CI without software rasterizer), and `DeviceFailed` when
/// one is found but its device or the readback fails.
pub async fn run_rp_farfield_wgpu(
    segments: &[crate::kernel_reference::GpuSegment],
    currents: &[num_complex::Complex64],
    k: f64,
    theta_deg: f64,
    phi_deg: f64,
) -> RpPipelineResult {
    // ---- device setup -------------------------------------------------------
    let init = wgpu_init_guard();
    let instance = new_instance();

    let adapter = match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::None,
        compatible_surface: None,
        force_fallback_adapter: true,
        // Limit bucketing hides a browser's adapter from untrusted content; this
        // is a native solver, so it takes the adapter's real limits.
        apply_limit_buckets: false,
    })) {
        Ok(a) => a,
        Err(_) => return RpPipelineResult::NoAdapterAvailable,
    };

    let (device, queue) =
        match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("fnec-rp"),
            required_limits: wgpu::Limits::downlevel_defaults(),
            ..Default::default()
        })) {
            Ok(dq) => dq,
            Err(e) => return RpPipelineResult::DeviceFailed(format!("request_device: {e}")),
        };
    drop(init);

    let n = segments.len() as u32;

    // ---- pack segment data (f64 → f32) --------------------------------------
    let seg_data: Vec<GpuSegmentF32> = pack_pattern_segments(segments);

    // ---- pack current data (Complex64 → f32 pairs) --------------------------
    let cur_data: Vec<f32> = currents
        .iter()
        .flat_map(|c| [c.re as f32, c.im as f32])
        .collect();

    // ---- create GPU buffers -------------------------------------------------
    use wgpu::util::DeviceExt;

    let seg_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("rp-segs"),
        contents: bytemuck::cast_slice(&seg_data),
        usage: wgpu::BufferUsages::STORAGE,
    });

    let cur_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("rp-currents"),
        contents: bytemuck::cast_slice(&cur_data),
        usage: wgpu::BufferUsages::STORAGE,
    });

    let uniforms = RpUniforms {
        k: k as f32,
        theta_deg: theta_deg as f32,
        phi_deg: phi_deg as f32,
        n_segs: n,
    };
    let uni_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("rp-uniforms"),
        contents: bytemuck::bytes_of(&uniforms),
        usage: wgpu::BufferUsages::UNIFORM,
    });

    // Output: [u_theta_f32, u_phi_f32]
    let out_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("rp-output"),
        size: 8,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });

    let readback_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("rp-readback"),
        size: 8,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    // ---- bind group layout --------------------------------------------------
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("rp-bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("rp-bg"),
        layout: &bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: seg_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: cur_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: uni_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: out_buf.as_entire_binding(),
            },
        ],
    });

    // ---- pipeline -----------------------------------------------------------
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("rp-shader"),
        source: wgpu::ShaderSource::Wgsl(RP_WGSL.into()),
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("rp-layout"),
        bind_group_layouts: &[Some(&bgl)],
        immediate_size: 0,
    });

    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("rp-pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader,
        entry_point: Some("cs_rp_farfield"),
        compilation_options: Default::default(),
        cache: None,
    });

    // ---- dispatch + readback ------------------------------------------------
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("rp-encoder"),
    });
    {
        let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("rp-pass"),
            timestamp_writes: None,
        });
        cpass.set_pipeline(&pipeline);
        cpass.set_bind_group(0, &bind_group, &[]);
        cpass.dispatch_workgroups(1, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&out_buf, 0, &readback_buf, 0, 8);
    queue.submit(std::iter::once(encoder.finish()));

    // Map readback buffer and read results.
    let slice = readback_buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    if let Err(e) = await_map(&device, &rx) {
        return RpPipelineResult::DeviceFailed(format!("readback map: {e}"));
    }
    let Ok(raw) = slice.get_mapped_range() else {
        return RpPipelineResult::DeviceFailed("readback: mapped range unavailable".into());
    };
    let vals: &[f32] = bytemuck::cast_slice(&raw[..8]);
    let u_theta = vals[0] as f64;
    let u_phi = vals[1] as f64;
    drop(raw);
    readback_buf.unmap();

    let result = RpGpuResult {
        u_theta,
        u_phi,
        gain_total_dbi: -999.99,
        gain_theta_dbi: -999.99,
        gain_phi_dbi: -999.99,
        axial_ratio: 0.0,
        theta_deg,
        phi_deg,
    };

    RpPipelineResult::Success(result)
}

/// The jobs of a device pattern: windows `offset..end` of the directions, each
/// at most `budget` segment-direction updates (FND-422), in order, covering
/// `0..n_points` exactly. A job is a whole number of 64-wide workgroups, at
/// least one, so a deck past `budget / 64` segments runs 64 directions a job.
fn rp_point_jobs(n_points: u32, n_segs: u32, budget: u64) -> Vec<(u32, u32)> {
    let per = (budget / u64::from(n_segs.max(1))) / 64 * 64;
    let per = u32::try_from(per.max(64)).unwrap_or(u32::MAX / 64 * 64);
    let mut jobs = Vec::with_capacity(n_points.div_ceil(per) as usize);
    let mut offset = 0;
    while offset < n_points {
        let end = offset.saturating_add(per).min(n_points);
        jobs.push((offset, end));
        offset = end;
    }
    jobs
}

/// Why a pattern of `n_points` directions over `n_segs` segments does not fit
/// the device, or `None` when it does (FND-422): each buffer within both the
/// storage-binding and the buffer size limit, and the counts within a `u32`.
/// The CLI's deck gate (`MAX_GRID_POINTS`, `MAX_SEGMENTS`) keeps every deck far
/// below; this is the function's own refusal, which before was a `usize as u32`
/// that wrapped and a buffer wgpu's default error handler would meet.
fn rp_size_refusal(limits: &wgpu::Limits, n_points: usize, n_segs: usize) -> Option<String> {
    if u32::try_from(n_points).is_err() || u32::try_from(n_segs).is_err() {
        return Some(format!(
            "{n_points} directions over {n_segs} segments: a count past u32"
        ));
    }
    let cap = limits
        .max_storage_buffer_binding_size
        .min(limits.max_buffer_size);
    let buffers = [
        ("output", n_points as u64 * 16),
        ("directions", n_points as u64 * 8),
        ("segments", n_segs as u64 * 32),
        ("currents", n_segs as u64 * 8),
    ];
    buffers
        .iter()
        .find(|(_, bytes)| *bytes > cap)
        .map(|(name, bytes)| {
            format!("the {name} buffer needs {bytes} bytes, the device binds at most {cap}")
        })
}

/// Test settings of the device pattern (FND-422). Not for production.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct RpBatchKnobs {
    /// The work budget of one GPU job, in segment-direction updates.
    pub job_budget: u64,
    /// A job not to submit, as a fault no driver can be asked for on cue.
    pub skip_job: Option<SkipJob>,
}

impl RpBatchKnobs {
    /// What production runs with: the device Hallén solve's budget.
    pub const PRODUCTION: Self = Self {
        job_budget: SUBMIT_WORK_BUDGET,
        skip_job: None,
    };
}

/// A device pattern and how it ran.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct RpBatchRun {
    pub rows: Vec<RpGpuResult>,
    /// The f32 words read back, as bits: four per direction.
    pub raw_bits: Vec<u32>,
    /// The jobs planned.
    pub jobs: usize,
    /// The jobs submitted.
    pub submitted: usize,
}

/// Dispatch the RP far-field WGSL shader for a **batch** of (θ, φ) observation
/// directions.
///
/// The directions are cut into GPU jobs of bounded work (FND-422): one dispatch
/// of every direction over every segment was one job with no bound, and amdgpu
/// resets the GPU under a job past its 2 s lockup timeout. Each job is one
/// dispatch and one submit, waited for before the next, so [`GPU_WAIT_TIMEOUT`]
/// is on each job. Each thread does what it did, so the pattern is the same bits
/// however it is cut. One readback at the end.
///
/// Returns `Err` when the device cannot give the pattern, saying which way it
/// failed ([`RpDeclined`]); the caller falls back to the CPU path.
pub async fn run_rp_farfield_batch_wgpu(
    segments: &[crate::kernel_reference::GpuSegment],
    currents: &[num_complex::Complex64],
    k: f64,
    total_radiated: f64,
    points: &[(f64, f64)],
) -> Result<Vec<RpGpuResult>, RpDeclined> {
    rp_batch(
        RpBatchKnobs::PRODUCTION,
        segments,
        currents,
        k,
        total_radiated,
        points,
    )
    .await
    .map(|run| run.rows)
}

/// [`run_rp_farfield_batch_wgpu`] with test settings and its run reported.
#[doc(hidden)]
pub async fn run_rp_farfield_batch_wgpu_with_knobs_for_test(
    knobs: RpBatchKnobs,
    segments: &[crate::kernel_reference::GpuSegment],
    currents: &[num_complex::Complex64],
    k: f64,
    total_radiated: f64,
    points: &[(f64, f64)],
) -> Result<RpBatchRun, RpDeclined> {
    rp_batch(knobs, segments, currents, k, total_radiated, points).await
}

async fn rp_batch(
    knobs: RpBatchKnobs,
    segments: &[crate::kernel_reference::GpuSegment],
    currents: &[num_complex::Complex64],
    k: f64,
    total_radiated: f64,
    points: &[(f64, f64)],
) -> Result<RpBatchRun, RpDeclined> {
    if points.is_empty() {
        return Ok(RpBatchRun {
            rows: Vec::new(),
            raw_bits: Vec::new(),
            jobs: 0,
            submitted: 0,
        });
    }

    // ---- device setup (shared, built once per process) ----------------------
    let ctx = match shared_gpu_context().await {
        GpuAcquire::Ready(c) => c,
        GpuAcquire::NoAdapter(why) => return Err(RpDeclined::NoAdapter(why)),
        GpuAcquire::DeviceFailed(why) => return Err(RpDeclined::DeviceFailed(why)),
    };
    let (device, queue) = (&ctx.device, &ctx.queue);

    if let Some(why) = rp_size_refusal(&device.limits(), points.len(), segments.len()) {
        return Err(RpDeclined::TooLarge(why));
    }
    // In range: rp_size_refusal checked both counts against u32.
    let n_segs = segments.len() as u32;
    let n_points = points.len() as u32;

    // ---- pack input data (f64 → f32) ----------------------------------------
    let seg_data: Vec<GpuSegmentF32> = pack_pattern_segments(segments);

    let cur_data: Vec<f32> = currents
        .iter()
        .flat_map(|c| [c.re as f32, c.im as f32])
        .collect();

    // obs_pts: flat [theta0, phi0, theta1, phi1, ...] in degrees
    let obs_data: Vec<f32> = points
        .iter()
        .flat_map(|&(theta, phi)| [theta as f32, phi as f32])
        .collect();

    // ---- create GPU buffers -------------------------------------------------
    use wgpu::util::DeviceExt;

    let seg_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("rp-batch-segs"),
        contents: bytemuck::cast_slice(&seg_data),
        usage: wgpu::BufferUsages::STORAGE,
    });

    let cur_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("rp-batch-currents"),
        contents: bytemuck::cast_slice(&cur_data),
        usage: wgpu::BufferUsages::STORAGE,
    });

    // One uniform, rewritten before each job's submit with that job's window. A
    // `write_buffer` lands before the next submit's command buffers, and each job
    // is its own submit, waited for before the next is written: never two jobs in
    // one encoder, which would both read the last write.
    let uniforms = |offset: u32, end: u32| RpBatchUniforms {
        k: k as f32,
        n_segs,
        point_end: end,
        point_offset: offset,
    };
    let uni_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("rp-batch-uniforms"),
        contents: bytemuck::bytes_of(&uniforms(0, 0)),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });

    let obs_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("rp-batch-obs"),
        contents: bytemuck::cast_slice(&obs_data),
        usage: wgpu::BufferUsages::STORAGE,
    });

    // Four f32 per direction: Fθ and Fφ, complex (FND-216).
    // The output starts as all-ones bytes, an f32 NaN in every word, so a
    // direction no job wrote reads back NaN (FND-422). A job the queue cancelled
    // used to cancel the one copy behind it too; cut into jobs, a lost middle job
    // leaves a hole while the jobs after it and the copy run, and the spot check
    // samples at most eight rows.
    let out_size = n_points as u64 * 16;
    let out_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("rp-batch-output"),
        contents: &vec![0xFF_u8; out_size as usize],
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    });

    let readback_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("rp-batch-readback"),
        size: out_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    // ---- bind group layout (5 bindings) -------------------------------------
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("rp-batch-bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("rp-batch-bg"),
        layout: &bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: seg_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: cur_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: uni_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: obs_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: out_buf.as_entire_binding(),
            },
        ],
    });

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("rp-batch-shader"),
        source: wgpu::ShaderSource::Wgsl(RP_BATCH_WGSL.into()),
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("rp-batch-layout"),
        bind_group_layouts: &[Some(&bgl)],
        immediate_size: 0,
    });

    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("rp-batch-pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader,
        entry_point: Some("cs_rp_farfield_batch"),
        compilation_options: Default::default(),
        cache: None,
    });

    // ---- the pattern, as GPU jobs of bounded work (FND-422) ------------------
    // Every dispatch the shaders index linearly goes through the one grid rule.
    let jobs = rp_point_jobs(n_points, n_segs, knobs.job_budget);
    let skip = knobs.skip_job.map(|at| match at {
        SkipJob::First => 0,
        SkipJob::Middle => jobs.len() / 2,
        SkipJob::Last => jobs.len() - 1,
    });
    let max_per_dim = device.limits().max_compute_workgroups_per_dimension;
    let mut submitted = 0;
    let started = std::time::Instant::now();
    let mut slowest = std::time::Duration::ZERO;
    for (j, &(offset, end)) in jobs.iter().enumerate() {
        if skip == Some(j) {
            continue;
        }
        queue.write_buffer(&uni_buf, 0, bytemuck::bytes_of(&uniforms(offset, end)));
        let (gx, gy) = linear_dispatch_grid(end - offset, max_per_dim);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rp-batch-encoder"),
        });
        {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rp-batch-pass"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&pipeline);
            cpass.set_bind_group(0, &bind_group, &[]);
            cpass.dispatch_workgroups(gx, gy, 1);
        }
        let job_started = std::time::Instant::now();
        let index = queue.submit(std::iter::once(encoder.finish()));
        submitted += 1;
        // Each job is waited for: about 8 ms at the budget on an RX 9070 XT, at
        // most about 100 of them, so a queue of several gains nothing worth a
        // second copy of the Hallén solve's in-flight loop.
        let waited = guarded_poll(
            |t| {
                device
                    .poll(wgpu::PollType::Wait {
                        submission_index: Some(index),
                        timeout: Some(t),
                    })
                    .map(|_| ())
            },
            GPU_WAIT_TIMEOUT,
        );
        if let Err(fault) = waited {
            if fault.device_suspect {
                invalidate_gpu_context(&fault.why);
            }
            return Err(RpDeclined::Readback(fault.why));
        }
        slowest = slowest.max(job_started.elapsed());
    }
    log::info!(
        "device pattern: {n_points} directions over {n_segs} segments, {} GPU jobs, \
         the longest {:.1} ms, {:.3} s in all",
        jobs.len(),
        slowest.as_secs_f64() * 1e3,
        started.elapsed().as_secs_f64()
    );
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("rp-batch-copy"),
    });
    encoder.copy_buffer_to_buffer(&out_buf, 0, &readback_buf, 0, out_size);
    queue.submit(std::iter::once(encoder.finish()));

    let slice = readback_buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    if let Err(why) = await_map(device, &rx) {
        return Err(RpDeclined::Readback(why));
    }
    let Ok(raw) = slice.get_mapped_range() else {
        return Err(RpDeclined::Readback("mapped range unavailable".into()));
    };
    let vals: &[f32] = bytemuck::cast_slice(&raw);
    // A NaN word is a direction no job wrote — or one a job wrote as NaN, from
    // non-finite currents; either way not a pattern (FND-422).
    let unwritten = vals
        .chunks(4)
        .filter(|w| w.iter().any(|v| v.is_nan()))
        .count();
    if unwritten > 0 {
        let why = format!(
            "{unwritten} of {n_points} directions read back NaN: a GPU job did not run to \
             its end, or wrote NaN (FND-422)"
        );
        drop(raw);
        readback_buf.unmap();
        // A job that did not run on a device that reported no fault: the device
        // is not trusted, as an unfinished Hallén solve (FND-420). NaN currents
        // are no device fault, and keep the context.
        if currents
            .iter()
            .all(|c| c.re.is_finite() && c.im.is_finite())
        {
            invalidate_gpu_context(&why);
        }
        return Err(RpDeclined::Readback(why));
    }
    let raw_bits: Vec<u32> = vals.iter().map(|v| v.to_bits()).collect();

    let norm = if total_radiated > 0.0 {
        4.0 * std::f64::consts::PI / total_radiated
    } else {
        0.0
    };

    const DB_FACTOR: f64 = 10.0;
    const MIN_NORM: f64 = 1e-20;

    let results: Vec<RpGpuResult> = points
        .iter()
        .enumerate()
        .map(|(i, &(theta_deg, phi_deg))| {
            let (ft_re, ft_im) = (vals[i * 4] as f64, vals[i * 4 + 1] as f64);
            let (fp_re, fp_im) = (vals[i * 4 + 2] as f64, vals[i * 4 + 3] as f64);
            let u_theta = ft_re * ft_re + ft_im * ft_im;
            let u_phi = fp_re * fp_re + fp_im * fp_im;
            let u_total = u_theta + u_phi;
            let gain_total_dbi = if u_total * norm > MIN_NORM {
                DB_FACTOR * (u_total * norm).log10()
            } else {
                -999.99
            };
            let gain_theta_dbi = if u_theta * norm > MIN_NORM {
                DB_FACTOR * (u_theta * norm).log10()
            } else {
                -999.99
            };
            let gain_phi_dbi = if u_phi * norm > MIN_NORM {
                DB_FACTOR * (u_phi * norm).log10()
            } else {
                -999.99
            };
            // The polarisation ellipse's axial ratio, signed by the sense of
            // rotation — the CPU's `polarization_axial_ratio` (Stokes S3) term for
            // term. This was √Uθ/√Uφ, an amplitude ratio: a tilted dipole, linearly
            // polarised everywhere, printed 2.2161 where the CPU prints 0 (FND-216).
            let s0 = u_theta + u_phi;
            let axial_ratio = if s0 <= 1e-30 {
                0.0
            } else {
                // 2·Im(Fθ·conj(Fφ))
                let s3 = 2.0 * (ft_im * fp_re - ft_re * fp_im);
                (0.5 * (s3 / s0).clamp(-1.0, 1.0).asin()).tan()
            };
            RpGpuResult {
                u_theta,
                u_phi,
                gain_total_dbi,
                gain_theta_dbi,
                gain_phi_dbi,
                axial_ratio,
                theta_deg,
                phi_deg,
            }
        })
        .collect();

    drop(raw);
    readback_buf.unmap();

    Ok(RpBatchRun {
        rows: results,
        raw_bits,
        jobs: jobs.len(),
        submitted,
    })
}

// ---------------------------------------------------------------------------
// Z-matrix fill (gate G6)
// ---------------------------------------------------------------------------

/// GPU segment layout for the Z-matrix shader (10 × f32, includes radius).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuSegmentZ {
    mid_x: f32,
    mid_y: f32,
    mid_z: f32,
    dir_x: f32,
    dir_y: f32,
    dir_z: f32,
    length: f32,
    radius: f32,
    _pad0: f32,
    _pad1: f32,
}

/// The centre of the bounding box of `points`, in f64 (the origin of none).
fn bbox_centre(points: impl Iterator<Item = [f64; 3]>) -> [f64; 3] {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in points {
        for a in 0..3 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    if lo[0] > hi[0] {
        return [0.0; 3];
    }
    [
        0.5 * (lo[0] + hi[0]),
        0.5 * (lo[1] + hi[1]),
        0.5 * (lo[2] + hi[2]),
    ]
}

/// `p - centre`, subtracted in f64 and only then cast: an f32 holds 24 bits, so a
/// structure 1e5 m from the origin lost the metre to the cast (a step of 0.0078 m
/// at 1e5, 0.0625 m at 1e6) before any phase was formed (FND-346).
fn about(p: [f64; 3], centre: [f64; 3]) -> [f32; 3] {
    [
        (p[0] - centre[0]) as f32,
        (p[1] - centre[1]) as f32,
        (p[2] - centre[2]) as f32,
    ]
}

/// The pattern kernel's segments, recentred on their bounding box.
///
/// A far field is translation-invariant up to one phase factor common to F_theta
/// and F_phi, so a gain, the relative phase of the two components and the axial
/// ratio are unchanged; the f32 error now scales with the structure's extent, not
/// with where it sits. The same applies to [`pack_z_segments`]: the Z matrix reads
/// only the differences of positions.
fn pack_pattern_segments(segments: &[crate::kernel_reference::GpuSegment]) -> Vec<GpuSegmentF32> {
    let c = bbox_centre(segments.iter().map(|s| s.midpoint));
    segments
        .iter()
        .map(|s| {
            let m = about(s.midpoint, c);
            GpuSegmentF32 {
                mid_x: m[0],
                mid_y: m[1],
                mid_z: m[2],
                dir_x: s.direction[0] as f32,
                dir_y: s.direction[1] as f32,
                dir_z: s.direction[2] as f32,
                length: s.length as f32,
                _pad: 0.0,
            }
        })
        .collect()
}

/// The Z-fill kernel's segments, recentred on their bounding box (free space: the
/// matrix is a function of position differences).
fn pack_z_segments(segments: &[ZSegmentInput]) -> Vec<GpuSegmentZ> {
    let c = bbox_centre(segments.iter().map(|s| s.midpoint));
    segments
        .iter()
        .map(|s| {
            let m = about(s.midpoint, c);
            GpuSegmentZ {
                mid_x: m[0],
                mid_y: m[1],
                mid_z: m[2],
                dir_x: s.direction[0] as f32,
                dir_y: s.direction[1] as f32,
                dir_z: s.direction[2] as f32,
                length: s.length as f32,
                radius: s.radius as f32,
                _pad0: 0.0,
                _pad1: 0.0,
            }
        })
        .collect()
}

/// Uniform block for the Z-matrix fill shader (k, n, pad, pad — 16 bytes).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ZUniforms {
    k: f32,
    n: u32,
    _p0: u32,
    _p1: u32,
}

/// The compiled WGSL Z-matrix fill shader source.
const ZMATRIX_WGSL: &str = include_str!("shaders/zmatrix_fill.wgsl");

/// The WGSL GPU-resident Hallén solve (direct LU of the column-scaled M, one
/// dispatch per phase — FND-185).
const HALLEN_SOLVE_WGSL: &str = include_str!("shaders/hallen_lu_solve.wgsl");

/// The completion counter each GPU job of the Hallén solve ends with (FND-420).
const SUBMIT_TICK_WGSL: &str = include_str!("shaders/submit_tick.wgsl");

/// Input segment data for [`fill_zmatrix_wgpu`].
///
/// Mirrors the fields of `nec_solver::geometry::Segment` needed for the
/// Z-matrix kernel.  Callers convert using `From<&Segment>` or manually.
#[derive(Debug, Clone, Copy)]
pub struct ZSegmentInput {
    pub midpoint: [f64; 3],
    pub direction: [f64; 3],
    pub length: f64,
    pub radius: f64,
}

/// A single Z-matrix element (real + imaginary parts).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZElem {
    pub re: f32,
    pub im: f32,
}

/// Fill the N×N Hallén A-matrix on the GPU using a single compute dispatch.
///
/// Each thread computes one element Z[i,j].  Returns `Err` with the reason when
/// the device cannot do it — no adapter, a failed device, or a matrix larger than
/// its storage binding — and the caller falls back to the CPU path and says why.
/// It used to return `None` for every one of those, and the CLI reported each as
/// "no wgpu adapter".
///
/// The returned `Vec<ZElem>` has length `n*n`, stored row-major so that
/// `result[i * n + j]` gives Z[i,j].
pub async fn fill_zmatrix_wgpu(
    segments: &[ZSegmentInput],
    freq_hz: f64,
) -> Result<Vec<ZElem>, String> {
    use wgpu::util::DeviceExt;

    if segments.is_empty() {
        return Ok(Vec::new());
    }

    let n = segments.len();
    let k = (2.0 * std::f64::consts::PI * freq_hz / nec_model::constants::C0) as f32;

    // ---- adapter + device (shared, built once per process) -----------------
    let ctx = match shared_gpu_context().await {
        GpuAcquire::Ready(c) => c,
        GpuAcquire::NoAdapter(why) => return Err(format!("no wgpu adapter available ({why})")),
        GpuAcquire::DeviceFailed(why) => return Err(format!("device request failed ({why})")),
    };
    let (device, queue) = (&ctx.device, &ctx.queue);
    let capacity = dense_matrix_capacity(&device.limits());
    if n > capacity {
        return Err(format!(
            "{n} segments is more than the {capacity} a {} MiB storage binding holds",
            device.limits().max_storage_buffer_binding_size >> 20
        ));
    }

    // ---- pack segment data (f64 → f32) ------------------------------------
    let seg_data: Vec<GpuSegmentZ> = pack_z_segments(segments);

    // ---- buffers -----------------------------------------------------------
    let seg_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("zmatrix-segs"),
        contents: bytemuck::cast_slice(&seg_data),
        usage: wgpu::BufferUsages::STORAGE,
    });

    let uniforms = ZUniforms {
        k,
        n: n as u32,
        _p0: 0,
        _p1: 0,
    };
    let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("zmatrix-uniforms"),
        contents: bytemuck::bytes_of(&uniforms),
        usage: wgpu::BufferUsages::UNIFORM,
    });

    // Output: 2 f32 per element (re, im), N*N elements.
    let output_size = (2 * n * n * std::mem::size_of::<f32>()) as u64;
    let output_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("zmatrix-output"),
        size: output_size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("zmatrix-readback"),
        size: output_size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    // ---- shader + pipeline -------------------------------------------------
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fnec-zmatrix-shader"),
        source: wgpu::ShaderSource::Wgsl(ZMATRIX_WGSL.into()),
    });

    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("zmatrix-bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("zmatrix-layout"),
        bind_group_layouts: &[Some(&bgl)],
        immediate_size: 0,
    });

    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("zmatrix-pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader,
        entry_point: Some("cs_zmatrix_fill"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("zmatrix-bg"),
        layout: &bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: seg_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: uniform_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: output_buf.as_entire_binding(),
            },
        ],
    });

    // ---- dispatch ----------------------------------------------------------
    let (gx, gy) = linear_dispatch_grid(
        (n * n) as u32,
        device.limits().max_compute_workgroups_per_dimension,
    );

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("zmatrix-encoder"),
    });
    {
        let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("zmatrix-pass"),
            timestamp_writes: None,
        });
        cpass.set_pipeline(&pipeline);
        cpass.set_bind_group(0, &bind_group, &[]);
        cpass.dispatch_workgroups(gx, gy, 1);
    }
    encoder.copy_buffer_to_buffer(&output_buf, 0, &readback_buf, 0, output_size);

    queue.submit(std::iter::once(encoder.finish()));

    // ---- readback ----------------------------------------------------------
    let slice = readback_buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    if let Err(why) = await_map(device, &rx) {
        return Err(format!("the device failed during the readback: {why}"));
    }
    let raw = slice
        .get_mapped_range()
        .map_err(|why| format!("the device failed during the readback: {why}"))?;
    let floats: &[f32] = bytemuck::cast_slice(&raw);

    let results: Vec<ZElem> = floats
        .chunks_exact(2)
        .map(|c| ZElem { re: c[0], im: c[1] })
        .collect();

    drop(raw);
    readback_buf.unmap();

    Ok(results)
}

// ---------------------------------------------------------------------------
// In-process GPU microbenchmark (PH7-CHK-002)
// ---------------------------------------------------------------------------

/// Result of [`microbench_zmatrix_dispatch`].
///
/// Separates the one-time wgpu **device-initialization** cost from the per-kernel
/// **dispatch** cost. The across-process G5 gate
/// (`apps/nec-cli/tests/gpu_benchmark_gate.rs`) cannot make this split because
/// each of its samples is a fresh process that re-pays device-init; this
/// in-process measurement pays it once and times many reused dispatches.
#[derive(Debug, Clone, Copy)]
pub struct GpuMicrobench {
    /// Problem size (segments) the microbenchmark filled.
    pub n_segments: usize,
    /// Number of timed dispatches.
    pub n_dispatches: usize,
    /// One-time wgpu device acquisition (instance + adapter + device), µs.
    pub device_init_us: u64,
    /// Best (minimum) per-dispatch submit→complete time, µs (device-init excluded).
    pub dispatch_min_us: u64,
    /// Median per-dispatch submit→complete time, µs.
    pub dispatch_median_us: u64,
}

/// In-process GPU microbenchmark of the Z-matrix-fill kernel (PH7-CHK-002).
///
/// Acquires the wgpu device **once** (timed as `device_init_us`), builds the
/// pipeline and buffers once, then runs warm-up plus `reps` timed dispatches that
/// reuse all resources — so `dispatch_min_us` / `dispatch_median_us` measure pure
/// kernel dispatch + execution with no device-init contamination. Uses the
/// minimum over `reps` as the headline figure to reject positive-only wall-clock
/// noise (the source of the across-process gate's flakiness).
///
/// Returns `None` when no wgpu adapter is available, or the device fails a wait.
pub async fn microbench_zmatrix_dispatch(
    segments: &[ZSegmentInput],
    freq_hz: f64,
    reps: usize,
) -> Option<GpuMicrobench> {
    use std::time::Instant;
    use wgpu::util::DeviceExt;

    if segments.is_empty() || reps == 0 {
        return None;
    }
    let n = segments.len();
    let k = (2.0 * std::f64::consts::PI * freq_hz / nec_model::constants::C0) as f32;

    // ---- timed device acquisition -----------------------------------------
    let t_dev = Instant::now();
    let init = wgpu_init_guard();
    let instance = new_instance();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        // Limit bucketing hides a browser's adapter from untrusted content; this
        // is a native solver, so it takes the adapter's real limits.
        apply_limit_buckets: false,
    }))
    .ok()?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("fnec-microbench"),
        required_limits: wgpu::Limits::downlevel_defaults(),
        ..Default::default()
    }))
    .ok()?;
    drop(init);
    let device_init_us = t_dev.elapsed().as_micros() as u64;

    // ---- build pipeline + buffers once ------------------------------------
    let seg_data: Vec<GpuSegmentZ> = pack_z_segments(segments);
    let seg_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("microbench-segs"),
        contents: bytemuck::cast_slice(&seg_data),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("microbench-uniforms"),
        contents: bytemuck::bytes_of(&ZUniforms {
            k,
            n: n as u32,
            _p0: 0,
            _p1: 0,
        }),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let output_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("microbench-output"),
        size: (2 * n * n * std::mem::size_of::<f32>()) as u64,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("microbench-shader"),
        source: wgpu::ShaderSource::Wgsl(ZMATRIX_WGSL.into()),
    });
    let entry = |binding: u32, read_only: bool, uniform: bool| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: if uniform {
                wgpu::BufferBindingType::Uniform
            } else {
                wgpu::BufferBindingType::Storage { read_only }
            },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("microbench-bgl"),
        entries: &[
            entry(0, true, false),
            entry(1, false, true),
            entry(2, false, false),
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("microbench-layout"),
        bind_group_layouts: &[Some(&bgl)],
        immediate_size: 0,
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("microbench-pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader,
        entry_point: Some("cs_zmatrix_fill"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("microbench-bg"),
        layout: &bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: seg_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: uniform_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: output_buf.as_entire_binding(),
            },
        ],
    });
    let (gx, gy) = linear_dispatch_grid(
        (n * n) as u32,
        device.limits().max_compute_workgroups_per_dimension,
    );

    let one_dispatch = || {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("microbench-encoder"),
        });
        {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("microbench-pass"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&pipeline);
            cpass.set_bind_group(0, &bind_group, &[]);
            cpass.dispatch_workgroups(gx, gy, 1);
        }
        queue.submit(std::iter::once(encoder.finish()));
        // Bounded and guarded like a production readback (FND-196, FND-321),
        // though nothing in production runs this benchmark.
        guarded_poll(|t| device.poll(wait_for(t)).map(|_| ()), GPU_WAIT_TIMEOUT)
            .map_err(|fault| eprintln!("warning: microbench_zmatrix_dispatch: {}", fault.why))
    };

    // ---- warm-up (shader compile / lazy init), then timed reps ------------
    for _ in 0..2 {
        one_dispatch().ok()?;
    }
    let mut times: Vec<u64> = Vec::with_capacity(reps);
    for _ in 0..reps {
        let t = Instant::now();
        one_dispatch().ok()?;
        times.push(t.elapsed().as_micros() as u64);
    }
    times.sort_unstable();

    Some(GpuMicrobench {
        n_segments: n,
        n_dispatches: reps,
        device_init_us,
        dispatch_min_us: times[0],
        dispatch_median_us: times[times.len() / 2],
    })
}

// ---------------------------------------------------------------------------
// GPU-resident Hallén solve (gate PH7-CHK-003)
// ---------------------------------------------------------------------------

/// Uniform block for the Hallén solve shader: n, s, nc (16 bytes).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SolveParams {
    n: u32,
    s: u32,
    nc: u32,
    _pad: u32,
}

/// Per-dispatch parameters of the solve (column, mode), one per dynamic offset.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SolveStep {
    col: u32,
    mode: u32,
    _p0: u32,
    _p1: u32,
}

/// Refinement steps after the direct LU solve. The design review's f32 replica
/// measured a contraction of about ε·cond(M) ≈ 1e-4 per step, so one step is
/// margin rather than necessity; two keep a noisier device inside the gate.
const REFINE_STEPS: u32 = 2;

/// The smallest deck the CLI and the worker send to [`solve_hallen_gpu_resident`].
///
/// One value for both callers (FND-078: it was two independent `16`s). It is a
/// floor, not a crossover. The single-workgroup solve measured 0.04x-0.48x the CPU
/// at every size (PH7-CHK-003); the rebuilt one crosses over near 500 segments for
/// one point on a GTX 1080 Ti (FND-185). Where the CLI's automatic pick sends a
/// deck is the host's own crossover, measured by `fnec calibrate` (FND-225). Below
/// this floor the dispatch is pure overhead; between it and the crossover the path
/// is taken only for an explicit `--exec gpu`.
/// The value itself has no recorded measurement behind it.
pub const MIN_GPU_RESIDENT_SEGS: usize = 16;

/// Why [`solve_hallen_gpu_resident`] returned no solution.
///
/// It was `None` for all of these, and every GPU gate read `None` as "no adapter,
/// skip" — so a shader that had stopped converging passed as a skip on a machine
/// that HAS a GPU (FND-163: zeroing the sin column in the shader failed nothing).
/// A caller that falls back to the CPU treats them alike; a test must not.
#[derive(Debug, Clone, PartialEq)]
pub enum GpuSolveDeclined {
    /// No wgpu adapter. The only reason a gate may skip on.
    NoAdapter,
    /// An adapter exists but the device request, the device, or the readback
    /// failed.
    DeviceFailed,
    /// The input is outside what the device solve takes (a size or shape the
    /// shader does not handle); the CPU solve is the right answer, not a fault.
    OutOfClass(&'static str),
    /// The f32 solve ran and its residual check rejected the answer.
    NotConverged { rel_residual: f64 },
}

impl GpuSolveDeclined {
    /// Whether the decline is a fault of the moment rather than of the input: no
    /// adapter seen, or the device failed — not created, lost, or a solve it did
    /// not finish (FND-420). One re-run may meet a working device (FND-190,
    /// FND-215); an input out of class or an answer that failed its residual
    /// check declines the same way every time, so re-running it only fails twice.
    ///
    /// The one reading of this for every GPU test. It was a match arm copied into
    /// each test file, so a new kind of fault — the unfinished solve was one —
    /// would have to be added to each copy, and a copy left behind would fail a
    /// test outright on a driver fault. Exhaustive, so a new variant is classified
    /// here before it compiles.
    pub fn is_transient(&self) -> bool {
        match self {
            Self::NoAdapter | Self::DeviceFailed => true,
            Self::OutOfClass(_) | Self::NotConverged { .. } => false,
        }
    }
}

/// The dispatch grid for `total` invocations of a 64-wide kernel whose shader
/// derives its linear index as `gid.x + gid.y * num_workgroups.x * 64`.
///
/// One dimension holds at most `max_per_dim` workgroups (65535 on common
/// hardware), and a 1-D dispatch of an N×N fill passed it at N = 2048: wgpu
/// panicked, `dispatch group size [65536,1,1] must be ≤ 65535`, and the process
/// exited 101. The grid is (x, y) with x ≤ `max_per_dim` and x·y·64 ≥ `total`;
/// the shaders' `idx < total` guards drop the overhang.
pub fn linear_dispatch_grid(total: u32, max_per_dim: u32) -> (u32, u32) {
    let groups = total.div_ceil(64);
    if groups <= max_per_dim {
        return (groups, 1);
    }
    let y = groups.div_ceil(max_per_dim);
    (groups.div_ceil(y), y)
}

/// The largest system the device holds as one dense f32-complex matrix: the
/// biggest `S` with `8·S²` bytes within both the storage-binding and the buffer
/// size limit. It replaces a fixed `MAX_S = 1024`, whose reason (fixed-size
/// workgroup arrays) the rebuilt solve shader no longer has; its only arrays are
/// 64-wide. 4096 at the downlevel defaults' 128 MiB binding, 16384 at 2 GiB.
pub fn dense_matrix_capacity(limits: &wgpu::Limits) -> usize {
    let bytes = limits
        .max_storage_buffer_binding_size
        .min(limits.max_buffer_size);
    let mut s = ((bytes / 8) as f64).sqrt() as u64;
    while 8 * (s + 1) * (s + 1) <= bytes {
        s += 1;
    }
    while s > 0 && 8 * s * s > bytes {
        s -= 1;
    }
    s as usize
}

/// [`dense_matrix_capacity`] of the shared device — the ceiling the dense solve
/// checks — or `None` where there is no device.
pub fn shared_device_dense_capacity() -> Option<usize> {
    match pollster::block_on(shared_gpu_context()) {
        GpuAcquire::Ready(ctx) => Some(dense_matrix_capacity(&ctx.device.limits())),
        GpuAcquire::NoAdapter(_) | GpuAcquire::DeviceFailed(_) => None,
    }
}

/// The adapter the shared device solves on, or `None` where there is no device.
/// The one a CPU/GPU calibration must name: `hardware_adapter_present` accepts
/// any non-CPU adapter and enumeration lists them all, but the device is built
/// on the high-performance one.
pub fn shared_adapter_info() -> Option<AdapterInfo> {
    match pollster::block_on(shared_gpu_context()) {
        GpuAcquire::Ready(ctx) => Some(ctx.adapter.clone()),
        GpuAcquire::NoAdapter(_) | GpuAcquire::DeviceFailed(_) => None,
    }
}

/// The adapter the shared device is (or would be) built on, without building it:
/// the same high-performance request [`shared_adapter_info`] makes, stopping before
/// the device. For noticing that the GPU or its driver changed since a calibration,
/// on a run that may never use the device — a device build costs ~0.35 s. `None`
/// without an adapter.
pub fn preferred_adapter_info() -> Option<AdapterInfo> {
    if let GpuCache::Ready { ctx, .. } = &*GPU_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
    {
        return Some(ctx.adapter.clone());
    }
    let _init = wgpu_init_guard();
    let instance = new_instance();
    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        // Limit bucketing hides a browser's adapter from untrusted content; this
        // is a native solver, so it takes the adapter's real limits.
        apply_limit_buckets: false,
    }))
    .ok()
    .map(|a| AdapterInfo::of(&a.get_info()))
}

/// Print a GPU decline once per process for each distinct reason. A GPU sweep
/// asks at every point, and the reason — a deck too large for the device — does
/// not change between them.
fn warn_once(message: String) {
    static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let mut seen = SEEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !seen.contains(&message) {
        eprintln!("{message}");
        seen.push(message);
    }
}

/// Whether a hardware (non-CPU) wgpu adapter is present — for tests that must
/// know whether a missing GPU result is a skip or a failure (FND-163).
pub async fn hardware_adapter_present() -> bool {
    enumerate_compute_adapters()
        .await
        .iter()
        .any(|a| a.device_type != "Cpu")
}

/// GPU-resident Hallén dense solve (PH7-CHK-003).
///
/// Fills the N×N Hallén Z-matrix on the GPU and then solves the square augmented
/// system **on the device** by LU of its column-scaled form, returning only the
/// length-`S` solution vector (`S = N + W`): `x[..N]` are the segment currents
/// and `x[N..]` the per-wire homogeneous constants. The full matrix never
/// leaves the GPU.
///
/// `rhs` and `cos_vec` are the Hallén RHS / projection vectors (length `N`),
/// `wire_endpoints` the per-wire `(first, last)` segment indices, and
/// `constraint_rows` the augmented rows `(col_a, col_b, val_a, val_b)` — pass
/// `nec_solver::hallen_constraint_rows(wire_endpoints, junctions)`, so the
/// free-end extrapolation (FND-156) and the junction rows are built in one
/// place and cannot drift from the CPU solve this reproduces.
///
/// Returns [`GpuSolveDeclined`] when there is no solution — no adapter, a device
/// fault, an input the shader does not take, or an f32 answer that failed its
/// residual check. A caller falls back to the f64 CPU solve on any of them; a
/// gate may skip only on `NoAdapter`. All GPU arithmetic is f32; the result is
/// intended to be validated to the 2 Ω GPU-path tolerance, not the f64 corpus gate.
#[allow(clippy::too_many_arguments)] // the CPU solve's inputs, one for one
pub async fn solve_hallen_gpu_resident(
    segments: &[ZSegmentInput],
    rhs: &[num_complex::Complex64],
    cos_vec: &[f64],
    sin_vec: &[f64],
    wire_endpoints: &[(usize, usize)],
    sin_eligible: &[bool],
    constraint_rows: &[(usize, Option<usize>, f64, f64)],
    freq_hz: f64,
) -> Result<Vec<num_complex::Complex64>, GpuSolveDeclined> {
    solve_resident(
        ResidentSolveKnobs::PRODUCTION,
        segments,
        None,
        rhs,
        cos_vec,
        sin_vec,
        wire_endpoints,
        sin_eligible,
        constraint_rows,
        freq_hz,
    )
    .await
    .map(|run| run.solution)
}

/// [`solve_hallen_gpu_resident`] on a Z matrix the caller gives (row-major,
/// `n × n`, `n = rhs.len()`) instead of the one the fill kernel computes: the same
/// augmented system, column scaling, LU, refinement and residual gate, on a matrix
/// a test can choose. For the pivot search, which no antenna's matrix exercises —
/// a Hallén matrix's largest entry in a column is on its diagonal, so a search
/// that looked at the diagonal alone gave the same bits (FND-254). Not for
/// production: the GPU path exists to keep Z on the device.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub async fn solve_hallen_gpu_resident_with_z_for_test(
    z: &[num_complex::Complex64],
    rhs: &[num_complex::Complex64],
    cos_vec: &[f64],
    sin_vec: &[f64],
    wire_endpoints: &[(usize, usize)],
    sin_eligible: &[bool],
    constraint_rows: &[(usize, Option<usize>, f64, f64)],
) -> Result<Vec<num_complex::Complex64>, GpuSolveDeclined> {
    let n = rhs.len();
    if z.len() != n * n {
        return Err(GpuSolveDeclined::OutOfClass("z is not n × n"));
    }
    // The fill kernel never runs, so the segments only carry the count.
    let segments = vec![
        ZSegmentInput {
            midpoint: [0.0; 3],
            direction: [0.0, 0.0, 1.0],
            length: 1.0,
            radius: 1e-3,
        };
        n
    ];
    solve_resident(
        ResidentSolveKnobs::PRODUCTION,
        &segments,
        Some(z),
        rhs,
        cos_vec,
        sin_vec,
        wire_endpoints,
        sin_eligible,
        constraint_rows,
        1.0e6,
    )
    .await
    .map(|run| run.solution)
}

/// The most work one GPU job of the device Hallén solve may hold, in element
/// updates (FND-420). amdgpu resets the GPU under a job that runs longer than its
/// `lockup_timeout`, 2 s by default, and the solve was one job: a 4201-segment
/// dipole reset an RX 9070 XT. At this budget a job takes 10–25 ms there (305 jobs
/// at 4201 segments, the slowest 21 ms, measured 2026-12-09), so a GPU 80× slower
/// still finishes each one in time. A single dispatch larger than the budget is a
/// job of its own; the largest is the LU's first elimination, S² updates (about
/// 33 ms at S = 16384 on that GPU).
const SUBMIT_WORK_BUDGET: u64 = 100_000_000;

/// The fixed cost of one dispatch, in the same element updates: up to about 14 µs
/// on the RX 9070 XT, about 1e5 updates' worth. The triangular solves are
/// thousands of dispatches of a few thousand updates each, which this keeps from
/// piling into one job.
const DISPATCH_WORK: u64 = 100_000;

/// How many jobs may wait on the queue unfinished: before the solve submits a job
/// it waits for the one this many before it. The wait is what puts
/// [`GPU_WAIT_TIMEOUT`] on each job rather than on the whole solve, which at S =
/// 16384 can take longer than that while healthy.
const SUBMITS_IN_FLIGHT: usize = 8;

/// A kernel of the device Hallén solve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SolveKernel {
    Fill,
    ColScale,
    Build,
    PivotSearch,
    PivotSwap,
    Eliminate,
    Rhs,
    Permute,
    Forward,
    Backward,
    DivideDiag,
    UpdateX,
    Residual,
    Norms,
    NormsSum,
    CopyOut,
}

/// How many workgroups a dispatch takes: enough for `n` invocations, or one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Groups {
    For(usize),
    One,
}

/// One dispatch of the device Hallén solve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Dispatch {
    kernel: SolveKernel,
    /// Index of its `SolveStep` uniform: 0 (column 0, set), 1 (column 0, add), or
    /// a column `c` at `c + 2`. Unused by the fill.
    step: usize,
    groups: Groups,
    /// Element updates, for [`chunk_schedule`].
    work: u64,
    /// Whether a job starts here: the fill and the scale-and-build are jobs of
    /// their own, whatever the budget.
    opens_job: bool,
}

/// Every dispatch of the device Hallén solve, in order: the fill (when Z is not
/// the caller's), column scaling and build, the LU with partial pivoting, the
/// solve, `refine_steps` refinements, and the final residual, norms and copy-out.
/// The encoder replays this list, so what the tests check is what runs.
fn solve_schedule(
    n: usize,
    s: usize,
    rows: usize,
    fill: bool,
    refine_steps: usize,
) -> Vec<Dispatch> {
    let (n64, s64, rows64) = (n as u64, s as u64, rows as u64);
    let mut out = Vec::with_capacity(3 * s + (refine_steps + 1) * 2 * s + 16);
    let mut push = |kernel, step, groups, work, opens_job| {
        out.push(Dispatch {
            kernel,
            step,
            groups,
            work,
            opens_job,
        });
    };
    use SolveKernel as K;
    if fill {
        push(K::Fill, 0, Groups::For(n * n), n64 * n64, true);
    }
    push(K::ColScale, 0, Groups::For(s), s64 * s64, true);
    push(K::Build, 0, Groups::For(s * s), s64 * s64, false);
    for c in 0..s {
        let left = (s - c) as u64;
        push(K::PivotSearch, c + 2, Groups::One, left, c == 0);
        push(K::PivotSwap, c + 2, Groups::For(s), s64, false);
        if c + 1 < s {
            push(
                K::Eliminate,
                c + 2,
                Groups::For(s - c - 1),
                (left - 1) * left,
                false,
            );
        }
    }
    let triangular_solve = |push: &mut dyn FnMut(SolveKernel, usize, Groups, u64, bool)| {
        push(K::Permute, 0, Groups::One, s64, false);
        for c in 0..s.saturating_sub(1) {
            push(
                K::Forward,
                c + 2,
                Groups::For(s - c - 1),
                (s - c - 1) as u64,
                false,
            );
        }
        for c in (1..s).rev() {
            push(K::Backward, c + 2, Groups::For(c), c as u64, false);
        }
        push(K::DivideDiag, 0, Groups::For(s), s64, false);
    };
    push(K::Rhs, 0, Groups::For(rows), rows64, false);
    triangular_solve(&mut push);
    push(K::UpdateX, 0, Groups::For(s), s64, false);
    for _ in 0..refine_steps {
        push(K::Residual, 0, Groups::For(rows), rows64 * s64, false);
        triangular_solve(&mut push);
        push(K::UpdateX, 1, Groups::For(s), s64, false);
    }
    push(K::Residual, 0, Groups::For(rows), rows64 * s64, false);
    push(K::Norms, 0, Groups::One, rows64, false);
    push(K::NormsSum, 0, Groups::One, 64, false);
    push(K::CopyOut, 0, Groups::For(s), s64, false);
    out
}

/// The schedule cut into GPU jobs: consecutive ranges covering it in order, each
/// holding at most `budget` element updates (a dispatch's work plus
/// [`DISPATCH_WORK`]) unless it is one dispatch, and each dispatch marked
/// `opens_job` starting one.
fn chunk_schedule(schedule: &[Dispatch], budget: u64) -> Vec<std::ops::Range<usize>> {
    let mut jobs = Vec::new();
    let (mut start, mut held) = (0, 0u64);
    for (i, d) in schedule.iter().enumerate() {
        let cost = d.work.saturating_add(DISPATCH_WORK);
        if i > start && (d.opens_job || held.saturating_add(cost) > budget) {
            jobs.push(start..i);
            (start, held) = (i, 0);
        }
        held = held.saturating_add(cost);
    }
    if start < schedule.len() {
        jobs.push(start..schedule.len());
    }
    jobs
}

/// What the readback of a device solve says.
#[derive(Debug, Clone, Copy, PartialEq)]
enum SolveReadback {
    /// Every job ran to its end and the residual passed.
    Solved,
    /// Fewer jobs counted themselves done than were planned (`u32::MAX`: the
    /// count was never copied back, the buffer still holds its poison). The
    /// numbers beside it are no answer at all.
    Unfinished { ticks: u32 },
    /// Every job ran; the f32 answer failed its residual check.
    NotConverged { rel_residual: f64 },
}

/// Read a device solve's readback: first whether it finished, from the
/// completion count, then its residual. A solve whose jobs did not all run left
/// whatever the buffer held — zeroed norms read as a NaN residual and were
/// reported as "did not converge" (FND-420), and memory a previous solve used
/// could hold norms that pass — so the count decides before the norms are read.
fn classify_readback(ticks: u32, planned: usize, res_sq: f32, rhs_sq: f32) -> SolveReadback {
    if ticks as usize != planned {
        return SolveReadback::Unfinished { ticks };
    }
    // Every solve here has a feed, and the host declines an all-zero f32
    // right-hand side, so a zero ‖y‖² is a residual that cannot be judged.
    let rel = if rhs_sq > 0.0 && rhs_sq.is_finite() {
        (res_sq as f64 / rhs_sq as f64).sqrt()
    } else {
        f64::NAN
    };
    if !rel.is_finite() || rel > GPU_SOLVE_MAX_REL_RESIDUAL {
        SolveReadback::NotConverged { rel_residual: rel }
    } else {
        SolveReadback::Solved
    }
}

/// The words every unfinished-solve warning carries (FND-420): the device did
/// not run every job of the solve. A test's reading of fnec's stderr counts a
/// line with them as a transient miss, worth one re-run — unlike "did not
/// converge", which is deterministic.
pub const UNFINISHED_SOLVE: &str = "the device did not finish the solve";

/// How many device Hallén solves this process found unfinished (FND-420).
static UNFINISHED_SOLVES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many device Hallén solves this process declined as unfinished — a job
/// that never ran to its end. For a test to tell that decline from the others,
/// which all reach the caller as the same fallback.
#[doc(hidden)]
pub fn unfinished_solve_count() -> usize {
    UNFINISHED_SOLVES.load(std::sync::atomic::Ordering::Relaxed)
}

/// Test settings of the device Hallén solve (FND-420). Not for production.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct ResidentSolveKnobs {
    /// The work budget of one GPU job, in element updates. `0` puts every
    /// dispatch in a job of its own.
    pub job_budget: u64,
    /// A job not to submit, as a fault no driver can be asked for on cue.
    pub skip_job: Option<SkipJob>,
}

impl ResidentSolveKnobs {
    /// What production runs with.
    pub const PRODUCTION: Self = Self {
        job_budget: SUBMIT_WORK_BUDGET,
        skip_job: None,
    };
}

/// Which job [`ResidentSolveKnobs::skip_job`] leaves out.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipJob {
    First,
    Middle,
    Last,
}

/// A device Hallén solve and how it ran.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct ResidentSolveRun {
    pub solution: Vec<num_complex::Complex64>,
    /// The jobs planned.
    pub jobs: usize,
    /// The jobs submitted.
    pub submitted: usize,
    /// The jobs the device counted done.
    pub ticks: u32,
}

/// [`solve_hallen_gpu_resident`] with test settings and its run reported.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub async fn solve_hallen_gpu_resident_with_knobs_for_test(
    knobs: ResidentSolveKnobs,
    segments: &[ZSegmentInput],
    rhs: &[num_complex::Complex64],
    cos_vec: &[f64],
    sin_vec: &[f64],
    wire_endpoints: &[(usize, usize)],
    sin_eligible: &[bool],
    constraint_rows: &[(usize, Option<usize>, f64, f64)],
    freq_hz: f64,
) -> Result<ResidentSolveRun, GpuSolveDeclined> {
    solve_resident(
        knobs,
        segments,
        None,
        rhs,
        cos_vec,
        sin_vec,
        wire_endpoints,
        sin_eligible,
        constraint_rows,
        freq_hz,
    )
    .await
}

/// The resident solve, on the fill kernel's Z (`host_z` `None`) or on a given one.
#[allow(clippy::too_many_arguments)]
async fn solve_resident(
    knobs: ResidentSolveKnobs,
    segments: &[ZSegmentInput],
    host_z: Option<&[num_complex::Complex64]>,
    rhs: &[num_complex::Complex64],
    cos_vec: &[f64],
    sin_vec: &[f64],
    wire_endpoints: &[(usize, usize)],
    sin_eligible: &[bool],
    constraint_rows: &[(usize, Option<usize>, f64, f64)],
    freq_hz: f64,
) -> Result<ResidentSolveRun, GpuSolveDeclined> {
    use wgpu::util::DeviceExt;

    let n = segments.len();
    if n == 0 {
        return Ok(ResidentSolveRun {
            solution: Vec::new(),
            jobs: 0,
            submitted: 0,
            ticks: 0,
        });
    }
    if rhs.len() != n || cos_vec.len() != n || sin_vec.len() != n {
        return Err(GpuSolveDeclined::OutOfClass(
            "vector lengths differ from the segment count",
        ));
    }

    // ---- host-side augmented-system metadata (mirrors solve_hallen) --------
    // The constraint rows come from the caller, built over these same
    // endpoints; with no wires there is nothing consistent to build them from,
    // so leave that case to the CPU solve.
    if wire_endpoints.is_empty() {
        return Err(GpuSolveDeclined::OutOfClass("no wires"));
    }
    let endpoints = wire_endpoints;

    // Constraint rows encoded as [col_a, col_b_or_-1, val_a, val_b].
    let constraints: Vec<[f32; 4]> = constraint_rows
        .iter()
        .map(|&(a, b, va, vb)| [a as f32, b.map_or(-1.0, |b| b as f32), va as f32, vb as f32])
        .collect();

    let w = endpoints.len();
    if sin_eligible.len() != w {
        return Err(GpuSolveDeclined::OutOfClass(
            "sin_eligible has the wrong length",
        ));
    }
    // The sin homogeneous column (FND-158) for the wires `sin_eligible` marks —
    // `nec_solver::sin_eligible`, the rule the CPU solve uses.
    let mut sin_col = vec![-1.0f32; w];
    let mut next = n + w;
    for (wi, &e) in sin_eligible.iter().enumerate() {
        if e {
            sin_col[wi] = next as f32;
            next += 1;
        }
    }
    let s = next;
    let nc = constraints.len();
    // The shader factors M itself, which needs it square. Straight wires with two
    // free ends each give R = N + 2W = S; anything else goes to the CPU.
    if n + nc != s {
        return Err(GpuSolveDeclined::OutOfClass(
            "the augmented system is not square",
        ));
    }

    let mut row_wire = vec![0u32; n];
    for (wi, &(first, last)) in endpoints.iter().enumerate() {
        for rw in row_wire.iter_mut().take(last + 1).skip(first) {
            *rw = wi as u32;
        }
    }

    // meta buffer: per-seg [cos, sin, rhs_re, rhs_im, cos_col, sin_col (-1 = none)]
    // then constraint rows.
    let mut meta: Vec<f32> = Vec::with_capacity(6 * n + 4 * nc);
    for r in 0..n {
        meta.push(cos_vec[r] as f32);
        meta.push(sin_vec[r] as f32);
        meta.push(rhs[r].re as f32);
        meta.push(rhs[r].im as f32);
        meta.push((n as u32 + row_wire[r]) as f32);
        meta.push(sin_col[row_wire[r] as usize]);
    }
    for c in &constraints {
        meta.extend_from_slice(c);
    }

    let k = (2.0 * std::f64::consts::PI * freq_hz / nec_model::constants::C0) as f32;

    // ---- adapter + device (shared, built once per process) -----------------
    let ctx = match shared_gpu_context().await {
        GpuAcquire::Ready(c) => c,
        GpuAcquire::NoAdapter(why) => {
            eprintln!(
                "warning: solve_hallen_gpu_resident: no wgpu adapter available ({why}) — falling back to CPU"
            );
            return Err(GpuSolveDeclined::NoAdapter);
        }
        GpuAcquire::DeviceFailed(why) => {
            eprintln!(
                "warning: solve_hallen_gpu_resident: device request failed ({why}) — falling back to CPU"
            );
            return Err(GpuSolveDeclined::DeviceFailed);
        }
    };
    let (device, queue) = (&ctx.device, &ctx.queue);
    let grid = |total: u32| {
        linear_dispatch_grid(total, device.limits().max_compute_workgroups_per_dimension)
    };

    // The one size ceiling: the dense matrix must fit one storage binding. It was
    // a fixed MAX_S = 1024, declined without a word — the diag label read
    // `gpu(cpu-fallback)` either way — while the solve shader's only arrays are
    // 64 wide. The serial triangular solve is the remaining cost at large S
    // (a 2049-segment dipole solves in about 1.3 s on a GTX 1080 Ti), not a limit.
    let capacity = dense_matrix_capacity(&device.limits());
    if s > capacity {
        warn_once(format!(
            "warning: solve_hallen_gpu_resident: a {s}-unknown system is more than the \
             {capacity} a {} MiB storage binding holds — falling back to CPU",
            device.limits().max_storage_buffer_binding_size >> 20
        ));
        return Err(GpuSolveDeclined::OutOfClass(
            "system larger than the device's storage binding",
        ));
    }
    // A right-hand side that is zero in f32 has no residual to judge an answer by
    // (‖y‖² = 0), and is no antenna this solve takes: the CPU solves it.
    if rhs.iter().all(|v| v.re as f32 == 0.0 && v.im as f32 == 0.0) {
        return Err(GpuSolveDeclined::OutOfClass(
            "the right-hand side is zero in f32",
        ));
    }

    // ---- segment data for the fill kernel ---------------------------------
    let seg_data: Vec<GpuSegmentZ> = pack_z_segments(segments);
    let seg_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("hallen-segs"),
        contents: bytemuck::cast_slice(&seg_data),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let zfill_uniforms = ZUniforms {
        k,
        n: n as u32,
        _p0: 0,
        _p1: 0,
    };
    let zfill_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("hallen-zfill-uniforms"),
        contents: bytemuck::bytes_of(&zfill_uniforms),
        usage: wgpu::BufferUsages::UNIFORM,
    });

    // ---- device-resident Z buffer (never copied back) ----------------------
    let z_buf = match host_z {
        None => device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hallen-z"),
            size: (2 * n * n * std::mem::size_of::<f32>()) as u64,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        }),
        Some(z) => {
            let flat: Vec<f32> = z.iter().flat_map(|v| [v.re as f32, v.im as f32]).collect();
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("hallen-z"),
                contents: bytemuck::cast_slice(&flat),
                usage: wgpu::BufferUsages::STORAGE,
            })
        }
    };

    // ---- solve buffers -----------------------------------------------------
    let solve_params = SolveParams {
        n: n as u32,
        s: s as u32,
        nc: nc as u32,
        _pad: 0,
    };
    let params_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("hallen-params"),
        contents: bytemuck::bytes_of(&solve_params),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let meta_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("hallen-meta"),
        contents: bytemuck::cast_slice(&meta),
        usage: wgpu::BufferUsages::STORAGE,
    });
    // lu: one S×S complex matrix (the column-scaled M, factored in place).
    let mat_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hallen-lu"),
        size: (2 * s * s * std::mem::size_of::<f32>()) as u64,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    // vec_: 7 complex vectors of stride R + 1 (x, b, w, t, out, d, piv); index R
    // of slot t carries the residual norms, where no invocation reads. Then one
    // complex partial per reduction lane (the shader's `PARTIALS`, WG = 64 of
    // them whatever the stride), which replaced workgroup memory (FND-193).
    const REDUCTION_LANES: usize = 64;
    let rows = n + nc;
    let stride = rows + 1;
    let vec_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hallen-vec"),
        size: (2 * (7 * stride + REDUCTION_LANES) * std::mem::size_of::<f32>()) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    // Read back slots 3 and 4 in one copy: SLOT_T[R] carries the residual scalars
    // the accuracy gate needs (.x = ||y - Mx||^2, .y = ||y||^2), and SLOT_OUT is the
    // full S-element solution (currents = x[..n], per-wire homogeneous constants =
    // x[n..]).
    let out_slot_byte_offset = (2 * 3 * stride * std::mem::size_of::<f32>()) as u64;
    let readback_size = (2 * 2 * stride * std::mem::size_of::<f32>()) as u64;

    // Per-dispatch steps behind dynamic uniform offsets: index 0 is (0, set),
    // 1 is (0, add), then one entry per column.
    let align = device.limits().min_uniform_buffer_offset_alignment as usize;
    let step_size = std::mem::size_of::<SolveStep>();
    let slot = step_size.div_ceil(align) * align;
    let mut steps = vec![0u8; slot * (s + 2)];
    let put = |buf: &mut [u8], i: usize, st: SolveStep| {
        buf[i * slot..i * slot + step_size].copy_from_slice(bytemuck::bytes_of(&st));
    };
    put(
        &mut steps,
        0,
        SolveStep {
            col: 0,
            mode: 0,
            _p0: 0,
            _p1: 0,
        },
    );
    put(
        &mut steps,
        1,
        SolveStep {
            col: 0,
            mode: 1,
            _p0: 0,
            _p1: 0,
        },
    );
    for c in 0..s {
        put(
            &mut steps,
            c + 2,
            SolveStep {
                col: c as u32,
                mode: 0,
                _p0: 0,
                _p1: 0,
            },
        );
    }
    let step_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("hallen-steps"),
        contents: &steps,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let step_at = |i: usize| (i * slot) as u32;
    // The solution and norms, then the completion count (FND-420). Created full
    // of all-ones bytes — NaN as f32, u32::MAX as the count — so a copy that never
    // ran reads as one, never as zeroed norms or a previous solve's numbers.
    let ticks_offset = readback_size;
    let readback_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hallen-readback"),
        size: readback_size + 4,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: true,
    });
    match readback_buf.slice(..).get_mapped_range_mut() {
        Ok(mut view) => view.copy_from_slice(&vec![0xFF; (readback_size + 4) as usize]),
        Err(why) => {
            eprintln!("warning: solve_hallen_gpu_resident: {why} — falling back to CPU");
            return Err(GpuSolveDeclined::DeviceFailed);
        }
    }
    readback_buf.unmap();
    let ticks_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("hallen-ticks"),
        contents: bytemuck::bytes_of(&0u32),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    });

    // ---- bind-group-layout entry helpers ----------------------------------
    let storage_entry = |binding: u32, read_only: bool| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let uniform_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };

    // ---- fill pipeline (reuses zmatrix_fill.wgsl) --------------------------
    let fill_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("hallen-zfill-shader"),
        source: wgpu::ShaderSource::Wgsl(ZMATRIX_WGSL.into()),
    });
    let fill_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("hallen-zfill-bgl"),
        entries: &[
            storage_entry(0, true),
            uniform_entry(1),
            storage_entry(2, false),
        ],
    });
    let fill_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("hallen-zfill-layout"),
        bind_group_layouts: &[Some(&fill_bgl)],
        immediate_size: 0,
    });
    let fill_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("hallen-zfill-pipeline"),
        layout: Some(&fill_layout),
        module: &fill_shader,
        entry_point: Some("cs_zmatrix_fill"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
    let fill_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("hallen-zfill-bg"),
        layout: &fill_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: seg_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: zfill_uniform_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: z_buf.as_entire_binding(),
            },
        ],
    });

    // ---- solve pipelines: one per phase (FND-185) ---------------------------
    // Every hand-off between invocations is a dispatch boundary; see the header
    // of hallen_lu_solve.wgsl for why a storage barrier inside one dispatch was
    // not enough on an NVIDIA device.
    let solve_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("hallen-solve-shader"),
        source: wgpu::ShaderSource::Wgsl(HALLEN_SOLVE_WGSL.into()),
    });
    let step_entry = wgpu::BindGroupLayoutEntry {
        binding: 5,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: true,
            min_binding_size: std::num::NonZeroU64::new(step_size as u64),
        },
        count: None,
    };
    let solve_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("hallen-solve-bgl"),
        entries: &[
            storage_entry(0, true),
            uniform_entry(1),
            storage_entry(2, true),
            storage_entry(3, false),
            storage_entry(4, false),
            step_entry,
        ],
    });
    let solve_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("hallen-solve-layout"),
        bind_group_layouts: &[Some(&solve_bgl)],
        immediate_size: 0,
    });
    let pipe = |entry: &'static str| {
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: Some(&solve_layout),
            module: &solve_shader,
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        })
    };
    let p_col_scale = pipe("cs_col_scale");
    let p_build = pipe("cs_build");
    let p_pivot_search = pipe("cs_pivot_search");
    let p_pivot_swap = pipe("cs_pivot_swap");
    let p_eliminate = pipe("cs_eliminate");
    let p_rhs = pipe("cs_rhs");
    let p_permute = pipe("cs_permute");
    let p_forward = pipe("cs_forward");
    let p_backward = pipe("cs_backward");
    let p_divide_diag = pipe("cs_divide_diag");
    let p_update_x = pipe("cs_update_x");
    let p_residual = pipe("cs_residual");
    let p_norms = pipe("cs_norms");
    let p_norms_sum = pipe("cs_norms_sum");
    let p_copy_out = pipe("cs_copy_out");
    let solve_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("hallen-solve-bg"),
        layout: &solve_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: z_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: params_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: meta_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: mat_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: vec_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &step_buf,
                    offset: 0,
                    size: std::num::NonZeroU64::new(step_size as u64),
                }),
            },
        ],
    });

    // ---- the completion counter (FND-420) ----------------------------------
    let tick_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("hallen-tick-shader"),
        source: wgpu::ShaderSource::Wgsl(SUBMIT_TICK_WGSL.into()),
    });
    let tick_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("hallen-tick-bgl"),
        entries: &[storage_entry(0, false)],
    });
    let tick_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("hallen-tick-layout"),
        bind_group_layouts: &[Some(&tick_bgl)],
        immediate_size: 0,
    });
    let p_tick = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("cs_tick"),
        layout: Some(&tick_layout),
        module: &tick_shader,
        entry_point: Some("cs_tick"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
    let tick_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("hallen-tick-bg"),
        layout: &tick_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: ticks_buf.as_entire_binding(),
        }],
    });

    // ---- the solve, as GPU jobs of bounded work (FND-420) -------------------
    // It was one command buffer, one job: past about 4000 segments that job ran
    // longer than amdgpu's 2 s lockup timeout and the driver reset the GPU. The
    // queue runs the jobs in order and every buffer stays on the device between
    // them, so the answer is the same bits however the work is cut.
    let schedule = solve_schedule(n, s, rows, host_z.is_none(), REFINE_STEPS as usize);
    let jobs = chunk_schedule(&schedule, knobs.job_budget);
    let skip = knobs.skip_job.map(|at| match at {
        SkipJob::First => 0,
        SkipJob::Middle => jobs.len() / 2,
        SkipJob::Last => jobs.len() - 1,
    });
    let mut in_flight: std::collections::VecDeque<wgpu::SubmissionIndex> =
        std::collections::VecDeque::with_capacity(SUBMITS_IN_FLIGHT);
    let mut submitted = 0;
    let started = std::time::Instant::now();
    let (mut last_done, mut slowest) = (started, std::time::Duration::ZERO);
    for (j, job) in jobs.iter().enumerate() {
        let oldest = if in_flight.len() == SUBMITS_IN_FLIGHT {
            in_flight.pop_front()
        } else {
            None
        };
        if let Some(oldest) = oldest {
            let waited = guarded_poll(
                |t| {
                    device
                        .poll(wgpu::PollType::Wait {
                            submission_index: Some(oldest),
                            timeout: Some(t),
                        })
                        .map(|_| ())
                },
                GPU_WAIT_TIMEOUT,
            );
            if let Err(fault) = waited {
                if fault.device_suspect {
                    invalidate_gpu_context(&fault.why);
                }
                eprintln!(
                    "warning: solve_hallen_gpu_resident: {} — falling back to CPU",
                    fault.why
                );
                return Err(GpuSolveDeclined::DeviceFailed);
            }
            let now = std::time::Instant::now();
            slowest = slowest.max(now - last_done);
            last_done = now;
        }
        if skip == Some(j) {
            continue;
        }
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("hallen-encoder"),
        });
        {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("hallen-solve-pass"),
                timestamp_writes: None,
            });
            for d in &schedule[job.clone()] {
                use SolveKernel as K;
                let pipeline = match d.kernel {
                    K::Fill => &fill_pipeline,
                    K::ColScale => &p_col_scale,
                    K::Build => &p_build,
                    K::PivotSearch => &p_pivot_search,
                    K::PivotSwap => &p_pivot_swap,
                    K::Eliminate => &p_eliminate,
                    K::Rhs => &p_rhs,
                    K::Permute => &p_permute,
                    K::Forward => &p_forward,
                    K::Backward => &p_backward,
                    K::DivideDiag => &p_divide_diag,
                    K::UpdateX => &p_update_x,
                    K::Residual => &p_residual,
                    K::Norms => &p_norms,
                    K::NormsSum => &p_norms_sum,
                    K::CopyOut => &p_copy_out,
                };
                cpass.set_pipeline(pipeline);
                if d.kernel == K::Fill {
                    cpass.set_bind_group(0, &fill_bg, &[]);
                } else {
                    cpass.set_bind_group(0, &solve_bg, &[step_at(d.step)]);
                }
                let (gx, gy) = match d.groups {
                    Groups::For(count) => grid(count as u32),
                    Groups::One => (1, 1),
                };
                cpass.dispatch_workgroups(gx, gy, 1);
            }
            cpass.set_pipeline(&p_tick);
            cpass.set_bind_group(0, &tick_bg, &[]);
            cpass.dispatch_workgroups(1, 1, 1);
        }
        if j + 1 == jobs.len() {
            encoder.copy_buffer_to_buffer(
                &vec_buf,
                out_slot_byte_offset,
                &readback_buf,
                0,
                readback_size,
            );
            encoder.copy_buffer_to_buffer(&ticks_buf, 0, &readback_buf, ticks_offset, 4);
        }
        in_flight.push_back(queue.submit(std::iter::once(encoder.finish())));
        submitted += 1;
    }
    // Not prefixed `solve_hallen_gpu_resident:` as its warnings are: a reader of
    // stderr tells the two apart by that prefix (the tests' reading once matched
    // it anywhere in a line, FND-426).
    log::info!(
        "device Hallén solve: S = {s}, {} GPU jobs, the longest wait between two \
         finishing {:.1} ms, {:.3} s to the last submit",
        jobs.len(),
        slowest.as_secs_f64() * 1e3,
        started.elapsed().as_secs_f64()
    );

    // ---- readback (solution vector only) -----------------------------------
    let slice = readback_buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    if let Err(why) = await_map(device, &rx) {
        eprintln!("warning: solve_hallen_gpu_resident: {why} — falling back to CPU");
        return Err(GpuSolveDeclined::DeviceFailed);
    }
    let raw = match slice.get_mapped_range() {
        Ok(raw) => raw,
        Err(why) => {
            eprintln!("warning: solve_hallen_gpu_resident: {why} — falling back to CPU");
            return Err(GpuSolveDeclined::DeviceFailed);
        }
    };
    let floats: &[f32] = bytemuck::cast_slice(&raw[..readback_size as usize]);
    let ticks = u32::from_ne_bytes(
        raw[ticks_offset as usize..ticks_offset as usize + 4]
            .try_into()
            .unwrap_or([0xFF; 4]),
    );
    // Slot 3 first (its entry R holds the norms), then slot 4.
    let res_sq = floats[2 * rows];
    let rhs_sq = floats[2 * rows + 1];
    let out = &floats[2 * stride..];
    let solution: Vec<num_complex::Complex64> = (0..s)
        .map(|i| num_complex::Complex64::new(out[2 * i] as f64, out[2 * i + 1] as f64))
        .collect();
    drop(raw);
    readback_buf.unmap();

    // ---- did it finish, and is it an answer ---------------------------------
    // An f32 solve that went wrong (a device fault, or a regression of FND-185) is
    // otherwise indistinguishable from a good one once it reaches the report. See
    // GPU_SOLVE_MAX_REL_RESIDUAL for the measured split between the two. Reject
    // the bad ones so the caller takes the f64 CPU path instead of reporting a
    // wrong number.
    match classify_readback(ticks, jobs.len(), res_sq, rhs_sq) {
        SolveReadback::Solved => Ok(ResidentSolveRun {
            solution,
            jobs: jobs.len(),
            submitted,
            ticks,
        }),
        SolveReadback::Unfinished { ticks } => {
            // A job that never ran to its end: the driver reset the GPU under it
            // (amdgpu's lockup timeout), or the work was lost. Not an answer that
            // failed, a solve that did not happen — transient, so the device is
            // rebuilt, and a test re-runs it once.
            let why = if ticks == u32::MAX {
                format!(
                    "{UNFINISHED_SOLVE} (none of its {} GPU jobs reported back; the \
                     driver may have reset the GPU)",
                    jobs.len()
                )
            } else {
                format!(
                    "{UNFINISHED_SOLVE} ({ticks} of its {} GPU jobs ran to their end; \
                     the driver may have reset the GPU)",
                    jobs.len()
                )
            };
            UNFINISHED_SOLVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            invalidate_gpu_context(&why);
            eprintln!("warning: solve_hallen_gpu_resident: {why} — falling back to CPU");
            Err(GpuSolveDeclined::DeviceFailed)
        }
        SolveReadback::NotConverged { rel_residual } => {
            eprintln!(
                "warning: solve_hallen_gpu_resident: f32 solve did not converge \
                 (relative residual {rel_residual:.3e} > {GPU_SOLVE_MAX_REL_RESIDUAL:.0e}; \
                 ‖y − Mx‖² = {res_sq:.3e}, ‖y‖² = {rhs_sq:.3e}) — \
                 falling back to the f64 CPU solve"
            );
            Err(GpuSolveDeclined::NotConverged { rel_residual })
        }
    }
}

#[cfg(test)]
mod env_logger_tests {
    use super::EnvLogger;
    use log::LevelFilter;

    #[test]
    fn the_longest_matching_target_wins_and_a_prefix_must_end_at_a_path_boundary() {
        let (l, rejected) =
            EnvLogger::parse("warn, wgpu_core=debug,wgpu_hal=trace,wgpu_hal::vulkan=error");
        assert!(rejected.is_empty(), "{rejected:?}");
        assert_eq!(l.level_for("nec_accel"), LevelFilter::Warn);
        assert_eq!(l.level_for("wgpu_core"), LevelFilter::Debug);
        assert_eq!(l.level_for("wgpu_core::device"), LevelFilter::Debug);
        assert_eq!(l.level_for("wgpu_hal::gles"), LevelFilter::Trace);
        assert_eq!(
            l.level_for("wgpu_hal::vulkan::instance"),
            LevelFilter::Error
        );
        // `wgpu_core_x` is not inside `wgpu_core`.
        assert_eq!(l.level_for("wgpu_core_x"), LevelFilter::Warn);
        assert_eq!(l.max_level(), LevelFilter::Trace);
    }

    #[test]
    fn an_unparseable_item_is_reported_not_dropped() {
        let (l, rejected) = EnvLogger::parse("wgpu_hal=loud,info");
        assert_eq!(rejected, vec!["wgpu_hal=loud".to_owned()]);
        assert_eq!(l.level_for("wgpu_hal"), LevelFilter::Info);
    }

    #[test]
    fn with_no_level_given_nothing_is_logged() {
        let (l, _) = EnvLogger::parse("wgpu_hal=debug");
        assert_eq!(l.level_for("nec_accel"), LevelFilter::Off);
    }
}

#[cfg(test)]
mod backoff_tests {
    use super::{backoff, failures_after_loss, retry_due};
    use std::time::{Duration, Instant};

    #[test]
    fn the_backoff_doubles_from_one_second_to_a_sixty_second_cap() {
        let secs: Vec<u64> = (1..=9).map(|n| backoff(n).as_secs()).collect();
        assert_eq!(secs, [1, 2, 4, 8, 16, 32, 60, 60, 60]);
        assert_eq!(backoff(u32::MAX), Duration::from_secs(60));
        // A zero count (never produced) does not underflow.
        assert_eq!(backoff(0), Duration::from_secs(1));
    }

    #[test]
    fn a_cached_failure_is_retried_only_once_its_backoff_has_passed() {
        let at = Instant::now();
        assert!(!retry_due(1, at, at));
        assert!(!retry_due(1, at, at + Duration::from_millis(999)));
        assert!(retry_due(1, at, at + Duration::from_secs(1)));
        assert!(!retry_due(3, at, at + Duration::from_secs(3)));
        assert!(retry_due(3, at, at + Duration::from_secs(4)));
        assert!(!retry_due(20, at, at + Duration::from_secs(59)));
        assert!(retry_due(20, at, at + Duration::from_secs(60)));
        // A clock that reads earlier than the failure never retries early.
        assert!(!retry_due(1, at + Duration::from_secs(5), at));
    }

    #[test]
    fn a_device_lost_soon_after_its_build_counts_on_one_that_served_starts_again() {
        let built = Instant::now();
        assert_eq!(
            failures_after_loss(0, built, built + Duration::from_secs(1)),
            1
        );
        assert_eq!(
            failures_after_loss(4, built, built + Duration::from_secs(30)),
            5
        );
        assert_eq!(
            failures_after_loss(4, built, built + Duration::from_secs(61)),
            1
        );
    }
}

#[cfg(test)]
mod wait_timeout_tests {
    use super::{wait_readback, ReadbackFault, GPU_WAIT_TIMEOUT};
    use std::sync::mpsc;
    use std::time::Duration;

    /// Run `wait_readback` on a thread and give it `deadline` to return, so a
    /// regression to an unbounded wait fails the test instead of hanging it.
    fn within(
        deadline: Duration,
        f: impl FnOnce() -> Result<(), ReadbackFault> + Send + 'static,
    ) -> Result<(), ReadbackFault> {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        rx.recv_timeout(deadline)
            .expect("the readback wait must return, not block")
    }

    /// FND-196: a poll that times out ends the wait with the reason, and marks the
    /// device suspect — the path a driver fault that never signals the fence
    /// takes after `GPU_WAIT_TIMEOUT`.
    #[test]
    fn a_timed_out_poll_ends_the_wait_with_the_reason() {
        let fault = within(Duration::from_secs(10), || {
            let (_tx, rx) = mpsc::channel::<Result<(), String>>();
            wait_readback(|_| Err(wgpu::PollError::Timeout), &rx, GPU_WAIT_TIMEOUT)
        })
        .expect_err("a timed-out poll is a fault");
        assert!(
            fault.device_suspect
                && fault.why.contains("did not finish within 120 s")
                && fault.why.contains("FND-196"),
            "{fault:?}"
        );
    }

    /// The device wait carries its bound — `timeout: None` was FND-196.
    /// FND-214: the Vulkan validation layer is loaded only on request. wgpu's
    /// debug-build default turned it on in every test, and the loader crashed
    /// inside it under concurrent instances (2 of 30 suite loops).
    #[test]
    fn the_validation_layer_is_opt_in() {
        let off = super::instance_descriptor(false).flags;
        assert!(
            !off.contains(wgpu::InstanceFlags::VALIDATION)
                && !off.contains(wgpu::InstanceFlags::GPU_BASED_VALIDATION),
            "validation must be off unless requested: {off:?}"
        );
        // Requested, it is whatever wgpu's environment reading gives — which, in
        // a debug build, includes the layer.
        if cfg!(debug_assertions) {
            assert!(super::instance_descriptor(true)
                .flags
                .contains(wgpu::InstanceFlags::VALIDATION));
        }
    }

    #[test]
    fn the_device_wait_is_bounded() {
        let t = Duration::from_secs(7);
        assert!(
            matches!(super::wait_for(t), wgpu::PollType::Wait { timeout: Some(x), .. } if x == t),
            "{:?}",
            super::wait_for(t)
        );
    }

    /// The poll gets the timeout it must honour: the production one.
    #[test]
    fn the_poll_is_given_the_production_timeout() {
        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        tx.send(Ok(())).unwrap();
        let mut seen = None;
        wait_readback(
            |t| {
                seen = Some(t);
                Ok(())
            },
            &rx,
            GPU_WAIT_TIMEOUT,
        )
        .unwrap();
        assert_eq!(seen, Some(GPU_WAIT_TIMEOUT));
    }

    /// A poll that returns but a map callback that never arrives is bounded too.
    #[test]
    fn a_map_callback_that_never_arrives_is_bounded() {
        let fault = within(Duration::from_secs(10), || {
            let (tx, rx) = mpsc::channel::<Result<(), String>>();
            let r = wait_readback(|_| Ok(()), &rx, Duration::from_millis(10));
            drop(tx);
            r
        })
        .expect_err("a callback that never arrives is a fault");
        assert!(
            fault.device_suspect && fault.why.contains("never completed"),
            "{fault:?}"
        );
    }

    /// FND-321: wgpu 30 reports a lost device by panicking inside `Device::poll`
    /// (`Error in Device::poll: …`), never by an `Err`. The wait catches it and
    /// reports a lost, suspect device with wgpu's words, rather than unwinding
    /// through the solve and aborting `fnec`.
    #[test]
    fn a_poll_that_panics_is_a_lost_device() {
        let (_tx, rx) = mpsc::channel::<Result<(), String>>();
        let fault = wait_readback(
            |_| {
                panic!(
                    "{}",
                    String::from("Error in Device::poll: Validation Error\n\nCaused by:\n  Parent device is lost\n")
                )
            },
            &rx,
            GPU_WAIT_TIMEOUT,
        )
        .expect_err("a panicking poll is a fault");
        assert!(
            fault.device_suspect
                && fault
                    .why
                    .starts_with("the device was lost (wgpu: Error in Device::poll")
                && fault
                    .why
                    .contains("Validation Error Caused by: Parent device is lost)")
                && !fault.why.contains('\n'),
            "{fault:?}"
        );
    }

    /// The same for a `&'static str` payload, the other form a panic carries.
    #[test]
    fn a_poll_that_panics_with_a_str_is_a_lost_device() {
        let (_tx, rx) = mpsc::channel::<Result<(), String>>();
        let fault = wait_readback(|_| panic!("Parent device is lost"), &rx, GPU_WAIT_TIMEOUT)
            .expect_err("a panicking poll is a fault");
        assert!(
            fault.device_suspect
                && fault.why == "the device was lost (wgpu: Parent device is lost)",
            "{fault:?}"
        );
    }

    /// A map that fails is reported, but is not the device's fault.
    #[test]
    fn a_failed_map_is_not_blamed_on_the_device() {
        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        tx.send(Err("out of range".into())).unwrap();
        let fault = wait_readback(|_| Ok(()), &rx, GPU_WAIT_TIMEOUT).unwrap_err();
        assert!(
            !fault.device_suspect && fault.why.contains("out of range"),
            "{fault:?}"
        );
    }
}

/// FND-346: the segment packers recentre before the f32 cast. Adapter-free.
#[cfg(test)]
mod pack_tests {
    use super::{pack_pattern_segments, pack_z_segments, ZSegmentInput};
    use crate::kernel_reference::GpuSegment;

    /// The end-fire pair of the finding: two 21-segment wires 5.28 m apart,
    /// translated by `x` metres along X.
    fn pair(x: f64) -> (Vec<GpuSegment>, Vec<ZSegmentInput>) {
        let mut g = Vec::new();
        let mut z = Vec::new();
        for wire in 0..2 {
            for i in 0..21 {
                let mid = [
                    x + 5.28 * wire as f64,
                    0.0,
                    -5.2 + (i as f64 + 0.5) * 10.4 / 21.0,
                ];
                g.push(GpuSegment {
                    midpoint: mid,
                    direction: [0.0, 0.0, 1.0],
                    length: 10.4 / 21.0,
                });
                z.push(ZSegmentInput {
                    midpoint: mid,
                    direction: [0.0, 0.0, 1.0],
                    length: 10.4 / 21.0,
                    radius: 1e-3,
                });
            }
        }
        (g, z)
    }

    /// The packed midpoints of a deck 1e6 m from the origin equal those of the
    /// same deck at the origin to 1e-6 m. Unrecentred, an f32 holds 0.0625 m at
    /// 1e6, so they differed by up to 3 cm. The bound is tight enough that a
    /// recentring done after the cast, which only moves the quantised values, is
    /// red too.
    #[test]
    fn packed_midpoints_do_not_depend_on_where_the_deck_sits() {
        let (g0, z0) = pair(0.0);
        for x in [1e3, 1e5, 1e6] {
            let (g, z) = pair(x);
            let (p0, p) = (pack_pattern_segments(&g0), pack_pattern_segments(&g));
            let (q0, q) = (pack_z_segments(&z0), pack_z_segments(&z));
            for i in 0..g.len() {
                for (a, b, what) in [
                    (p0[i].mid_x, p[i].mid_x, "pattern x"),
                    (p0[i].mid_z, p[i].mid_z, "pattern z"),
                    (q0[i].mid_x, q[i].mid_x, "z-fill x"),
                    (q0[i].mid_z, q[i].mid_z, "z-fill z"),
                ] {
                    assert!(
                        (a as f64 - b as f64).abs() < 1e-6,
                        "{what} of segment {i} at X = {x}: {a} against {b}"
                    );
                }
            }
        }
    }

    /// Recentring is a translation of the whole deck: the pair's packed midpoints
    /// are symmetric about the bounding-box centre.
    #[test]
    fn the_packed_deck_is_centred_on_its_bounding_box() {
        let (g, _) = pair(1e6);
        let p = pack_pattern_segments(&g);
        let (lo, hi) = p.iter().fold((f32::MAX, f32::MIN), |(lo, hi), s| {
            (lo.min(s.mid_x), hi.max(s.mid_x))
        });
        assert!((lo + hi).abs() < 1e-6, "{lo} {hi}");
        assert!(pack_pattern_segments(&[]).is_empty());
    }
}

#[cfg(test)]
mod job_tests {
    //! FND-420: the device Hallén solve as GPU jobs of bounded work.
    use super::{
        chunk_schedule, classify_readback, solve_schedule, Dispatch, SolveKernel as K,
        SolveReadback, DISPATCH_WORK, SUBMIT_WORK_BUDGET,
    };

    fn cost(d: &Dispatch) -> u64 {
        d.work + DISPATCH_WORK
    }

    #[test]
    fn the_schedule_is_the_solve_in_order() {
        // S = 3: two segments and one constraint row, the fill on the device.
        let got: Vec<(K, usize)> = solve_schedule(2, 3, 3, true, 2)
            .iter()
            .map(|d| (d.kernel, d.step))
            .collect();
        let tri = [
            (K::Permute, 0),
            (K::Forward, 2),
            (K::Forward, 3),
            (K::Backward, 4),
            (K::Backward, 3),
            (K::DivideDiag, 0),
        ];
        let mut want = vec![
            (K::Fill, 0),
            (K::ColScale, 0),
            (K::Build, 0),
            (K::PivotSearch, 2),
            (K::PivotSwap, 2),
            (K::Eliminate, 2),
            (K::PivotSearch, 3),
            (K::PivotSwap, 3),
            (K::Eliminate, 3),
            (K::PivotSearch, 4),
            (K::PivotSwap, 4),
            (K::Rhs, 0),
        ];
        want.extend(tri);
        want.push((K::UpdateX, 0));
        for _ in 0..2 {
            want.push((K::Residual, 0));
            want.extend(tri);
            want.push((K::UpdateX, 1));
        }
        want.extend([
            (K::Residual, 0),
            (K::Norms, 0),
            (K::NormsSum, 0),
            (K::CopyOut, 0),
        ]);
        assert_eq!(got, want);
        // On a caller's Z there is no fill, and nothing else changes.
        let no_fill: Vec<(K, usize)> = solve_schedule(2, 3, 3, false, 2)
            .iter()
            .map(|d| (d.kernel, d.step))
            .collect();
        assert_eq!(no_fill, want[1..]);
    }

    /// Every job plan of these sizes and budgets covers the schedule once, in
    /// order; holds no more than the budget unless it is one dispatch; and starts
    /// a job at the fill and at the scale-and-build, whose jobs hold nothing else.
    #[test]
    fn jobs_cover_the_schedule_in_order_within_the_budget() {
        for &(s, budget) in &[
            (3, 0),
            (3, u64::MAX),
            (57, 0),
            (57, SUBMIT_WORK_BUDGET),
            (2049, SUBMIT_WORK_BUDGET),
            (4201, SUBMIT_WORK_BUDGET),
            (16384, SUBMIT_WORK_BUDGET),
            (4201, 1_000_000),
        ] {
            let n = s - 2;
            let schedule = solve_schedule(n, s, s, true, 2);
            let jobs = chunk_schedule(&schedule, budget);
            let mut next = 0;
            for job in &jobs {
                assert_eq!(
                    job.start, next,
                    "S = {s}, budget {budget}: a gap or an overlap"
                );
                assert!(job.end > job.start, "S = {s}: an empty job");
                next = job.end;
                let held: u64 = schedule[job.clone()].iter().map(cost).sum();
                assert!(
                    held <= budget || job.len() == 1,
                    "S = {s}, budget {budget}: a job of {} dispatches holds {held}",
                    job.len()
                );
                for (i, d) in schedule[job.clone()].iter().enumerate() {
                    assert!(
                        !d.opens_job || i == 0,
                        "S = {s}: {:?} is inside a job instead of starting one",
                        d.kernel
                    );
                }
            }
            assert_eq!(next, schedule.len(), "S = {s}: the plan stops short");
            assert_eq!(
                schedule[jobs[0].clone()]
                    .iter()
                    .map(|d| d.kernel)
                    .collect::<Vec<_>>(),
                [K::Fill]
            );
            let scale_build: Vec<K> = schedule[jobs[1].clone()].iter().map(|d| d.kernel).collect();
            assert!(
                scale_build == [K::ColScale, K::Build] || scale_build == [K::ColScale],
                "S = {s}: the scale-and-build job holds {scale_build:?}"
            );
        }
    }

    #[test]
    fn an_unlimited_budget_leaves_three_jobs_and_none_one_per_dispatch() {
        let schedule = solve_schedule(55, 57, 57, true, 2);
        assert_eq!(chunk_schedule(&schedule, u64::MAX).len(), 3);
        assert_eq!(chunk_schedule(&schedule, 0).len(), schedule.len());
    }

    /// The budget is what bounds a job: at S = 4201 the LU alone is about 2.5e10
    /// updates, which the single command buffer ran as one job; the plan cuts it
    /// into hundreds.
    #[test]
    fn a_4201_unknown_solve_is_hundreds_of_jobs() {
        let schedule = solve_schedule(4199, 4201, 4201, true, 2);
        let jobs = chunk_schedule(&schedule, SUBMIT_WORK_BUDGET);
        assert!((200..1000).contains(&jobs.len()), "{} jobs", jobs.len());
    }

    #[test]
    fn a_short_or_missing_count_is_an_unfinished_solve_whatever_the_norms_say() {
        // Norms that would pass: the count alone decides.
        assert_eq!(
            classify_readback(4, 5, 1e-14, 1.0),
            SolveReadback::Unfinished { ticks: 4 }
        );
        assert_eq!(
            classify_readback(u32::MAX, 5, 1e-14, 1.0),
            SolveReadback::Unfinished { ticks: u32::MAX }
        );
        // The poisoned buffer: NaN norms, all-ones count.
        assert_eq!(
            classify_readback(u32::MAX, 5, f32::NAN, f32::NAN),
            SolveReadback::Unfinished { ticks: u32::MAX }
        );
        assert_eq!(
            classify_readback(0, 5, 0.0, 0.0),
            SolveReadback::Unfinished { ticks: 0 }
        );
    }

    #[test]
    fn a_finished_solve_is_judged_by_its_residual() {
        assert_eq!(classify_readback(5, 5, 1e-14, 1.0), SolveReadback::Solved);
        // rel = 1e-3 > 1e-4.
        assert!(matches!(
            classify_readback(5, 5, 1e-6, 1.0),
            SolveReadback::NotConverged { rel_residual } if (rel_residual - 1e-3).abs() < 1e-9
        ));
        for (res, rhs) in [
            (f32::NAN, 1.0),
            (1.0, f32::INFINITY),
            (0.0, 0.0),
            (1.0, f32::NAN),
        ] {
            assert!(
                matches!(
                    classify_readback(5, 5, res, rhs),
                    SolveReadback::NotConverged { rel_residual } if rel_residual.is_nan()
                ),
                "({res}, {rhs})"
            );
        }
    }
}

#[cfg(test)]
mod decline_tests {
    use super::GpuSolveDeclined as D;

    #[test]
    fn only_a_missing_adapter_or_a_failed_device_is_transient() {
        assert!(D::NoAdapter.is_transient());
        assert!(D::DeviceFailed.is_transient());
        assert!(!D::OutOfClass("too large").is_transient());
        assert!(!D::NotConverged { rel_residual: 1e-3 }.is_transient());
        assert!(!D::NotConverged {
            rel_residual: f64::NAN
        }
        .is_transient());
    }
}

/// FND-422: the device pattern's jobs and its size refusal, without a device.
#[cfg(test)]
mod rp_job_tests {
    use super::{rp_point_jobs, rp_size_refusal, SUBMIT_WORK_BUDGET};

    /// The jobs cover `0..n` in order, no gap and no overlap, each a whole
    /// number of workgroups but the last, within the budget unless one
    /// workgroup alone exceeds it.
    fn check(n: u32, s: u32, budget: u64) -> Vec<(u32, u32)> {
        let jobs = rp_point_jobs(n, s, budget);
        let mut at = 0;
        for (j, &(offset, end)) in jobs.iter().enumerate() {
            assert_eq!(
                offset, at,
                "n={n} s={s}: job {j} does not start where the last ended"
            );
            assert!(end > offset, "n={n} s={s}: job {j} is empty");
            if j + 1 < jobs.len() {
                assert_eq!(
                    (end - offset) % 64,
                    0,
                    "n={n} s={s}: job {j} is not whole workgroups"
                );
            }
            let work = u64::from(end - offset) * u64::from(s.max(1));
            assert!(
                work <= budget.max(64 * u64::from(s.max(1))),
                "n={n} s={s}: job {j} holds {work} updates, over the budget {budget}"
            );
            at = end;
        }
        assert_eq!(at, n, "n={n} s={s}: the jobs end at {at}");
        jobs
    }

    #[test]
    fn the_jobs_cover_every_direction_within_the_budget() {
        // Every RP card of the corpus is one job at the production budget.
        assert_eq!(check(65_341, 301, SUBMIT_WORK_BUDGET).len(), 1);
        // The CLI's largest: 1e6 directions over 10 000 segments, 1e10 updates,
        // in jobs of 9984 directions (10 000 rounded down to whole workgroups).
        assert_eq!(check(1_000_000, 10_000, SUBMIT_WORK_BUDGET).len(), 101);
        // 64 directions a job; a partial last job (2701 = 42·64 + 13).
        assert_eq!(check(2_701, 51, 64 * 51).len(), 43);
        // A deck past budget/64 segments still runs one workgroup a job.
        assert_eq!(check(130, 3_000_000, SUBMIT_WORK_BUDGET).len(), 3);
        // Fewer directions than a workgroup; and none.
        assert_eq!(check(5, 10, SUBMIT_WORK_BUDGET), vec![(0, 5)]);
        assert!(rp_point_jobs(0, 10, SUBMIT_WORK_BUDGET).is_empty());
    }

    #[test]
    fn only_a_pattern_past_the_limits_is_not_transient() {
        use super::RpDeclined as D;
        assert!(D::NoAdapter(String::new()).is_transient());
        assert!(D::DeviceFailed(String::new()).is_transient());
        assert!(D::Readback(String::new()).is_transient());
        assert!(!D::TooLarge(String::new()).is_transient());
    }

    #[test]
    fn a_pattern_past_the_device_limits_is_refused_by_name() {
        let limits = wgpu::Limits::downlevel_defaults(); // 128 MiB bindings
        assert_eq!(rp_size_refusal(&limits, 1_000_000, 10_000), None);
        let why = rp_size_refusal(&limits, 9_000_000, 10).expect("refused");
        assert!(why.contains("output buffer"), "{why}");
        let why = rp_size_refusal(&limits, 10, 5_000_000).expect("refused");
        assert!(why.contains("segments buffer"), "{why}");
        #[cfg(target_pointer_width = "64")]
        {
            let why = rp_size_refusal(&limits, 1 << 33, 10).expect("refused");
            assert!(why.contains("past u32"), "{why}");
        }
    }
}
