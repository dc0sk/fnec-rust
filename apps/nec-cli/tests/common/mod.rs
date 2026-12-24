#![allow(dead_code)]

/// A report line that carries a clock and so differs between two runs of one
/// deck: ` RUN TIME =` in every report, and under `--output-format nec2d` the
/// matrix timing's `FILL= … SEC.,  FACTOR= … SEC.`. Every test that compares two
/// reports drops these and nothing else (FND-508: four copies had three
/// predicates, and the narrowest kept the `FILL=` line and flaked in CI).
pub fn is_timing_line(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("RUN TIME") || t.starts_with("FILL=")
}

pub fn diag_field<'a>(stderr: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key}=");
    for line in stderr.lines() {
        if !line.starts_with("diag: ") {
            continue;
        }
        for field in line.split_whitespace() {
            if let Some(value) = field.strip_prefix(&prefix) {
                return Some(value);
            }
        }
    }
    None
}

pub fn diag_mode(stderr: &str) -> Option<&str> {
    diag_field(stderr, "mode")
}

pub fn assert_diag_mode(stderr: &str, expected_diag_mode: &str) {
    let actual = diag_mode(stderr);
    assert_eq!(
        actual,
        Some(expected_diag_mode),
        "expected diag mode '{expected_diag_mode}', got {:?} in stderr:\n{stderr}",
        actual
    );
}

pub fn assert_diag_field(stderr: &str, key: &str, expected_value: &str) {
    let actual = diag_field(stderr, key);
    assert_eq!(
        actual,
        Some(expected_value),
        "expected diag field '{key}={expected_value}', got {:?} in stderr:\n{stderr}",
        actual
    );
}

/// A residual field the route did not compute: `n/a`, never a perfect-looking 0
/// (FND-306, D8).
pub fn assert_diag_field_not_computed(stderr: &str, key: &str) {
    assert_diag_field(stderr, key, "n/a");
}

/// A residual field as a number, or `None` for `n/a` (FND-306). Panics on
/// anything else, so a third spelling cannot slip through as "not computed".
pub fn diag_residual(stderr: &str, key: &str) -> Option<f64> {
    let raw = diag_field(stderr, key)
        .unwrap_or_else(|| panic!("missing diag field '{key}' in stderr:\n{stderr}"));
    if raw == "n/a" {
        return None;
    }
    Some(
        raw.parse::<f64>()
            .unwrap_or_else(|e| panic!("diag field '{key}={raw}' is neither n/a nor f64: {e}")),
    )
}

/// The field is a finite, non-negative number — `n/a` fails this, by design:
/// call it only where the route computes the field.
pub fn assert_diag_field_is_finite_nonnegative(stderr: &str, key: &str) {
    let raw = diag_field(stderr, key)
        .unwrap_or_else(|| panic!("missing diag field '{key}' in stderr:\n{stderr}"));
    let value = raw
        .parse::<f64>()
        .unwrap_or_else(|e| panic!("failed to parse diag field '{key}={raw}' as f64: {e}"));
    assert!(
        value.is_finite(),
        "expected diag field '{key}' to be finite, got {value} from stderr:\n{stderr}"
    );
    assert!(
        value >= 0.0,
        "expected diag field '{key}' to be non-negative, got {value} from stderr:\n{stderr}"
    );
}

/// FND-488: the `gsolver` of every `--output-format json` record on `stdout`
/// equals the `diag:` line's `gsolver` of the same point on `stderr`, the run's
/// one statement of it; a diag value that names no requested correction (`rcm`,
/// `mpie-exact`, `n/a`) is an absent key. Returns the records' list (`None` for
/// an absent key), so a caller states its expected values once, not twice.
pub fn assert_json_gsolver_matches_diag(stdout: &str, stderr: &str) -> Vec<Option<String>> {
    let records: Vec<serde_json::Value> = serde_json::from_str(stdout)
        .unwrap_or_else(|e| panic!("stdout is not a JSON array ({e}):\n{stdout}"));
    let from_json: Vec<Option<String>> = records
        .iter()
        .map(|r| {
            r.get("gsolver").map(|g| {
                g.as_str()
                    .unwrap_or_else(|| panic!("`gsolver` is not a string: {r}"))
                    .to_string()
            })
        })
        .collect();
    let from_diag: Vec<Option<String>> = stderr
        .lines()
        .filter(|l| l.starts_with("diag: "))
        .map(|l| {
            let g = l
                .split_whitespace()
                .find_map(|f| f.strip_prefix("gsolver="))
                .unwrap_or_else(|| panic!("a diag line without gsolver: {l}"));
            match g {
                "rcm" | "mpie-exact" | "n/a" => None,
                other => Some(other.to_string()),
            }
        })
        .collect();
    assert_eq!(
        from_json, from_diag,
        "the records' gsolver against the diag lines'\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    from_json
}

/// A deck written to the system temp directory that deletes itself when the test
/// ends — **including when the test panics**, which a trailing
/// `fs::remove_file(&path)` does not.
///
/// Most CLI test files already clean up after themselves; six did not, and one
/// session's repeated `cargo test --workspace` runs left 437 stray decks in
/// `/tmp`. That is not only untidy: enough of them broke the sandbox this agent
/// runs its shell in.
///
/// Derefs to `Path`, so a call site that had a `PathBuf` needs no change beyond
/// binding the guard to a variable that outlives its use.
///
/// The guard owns uniqueness: the path is `fnec-t{pid}-{n}-{file_name}`, the pid
/// across processes and a counter within one, and it never replaces an existing
/// file. Tests in one binary run in parallel, and callers that keyed the name on
/// the clock collided: two `SystemTime::now()` reads returned the same
/// nanosecond, one test's load file replaced the other's, and a refusal test
/// solved a valid load (FND-319; the same mechanism as FND-001's aliases).
pub struct TempDeck {
    path: std::path::PathBuf,
}

/// Distinguishes two guards this process creates, whatever names they pass.
static TEMP_DECK_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl TempDeck {
    /// Write `body` to a fresh file in the temp directory whose name ends in
    /// `file_name`, a bare name (its extension is kept).
    pub fn new(file_name: &str, body: &str) -> Self {
        assert!(
            std::path::Path::new(file_name).components().count() == 1,
            "TempDeck file_name must be a bare name, got {file_name:?}"
        );
        let n = TEMP_DECK_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("fnec-t{}-{n}-{file_name}", std::process::id()));
        Self::try_at(path.clone(), body).unwrap_or_else(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                panic!(
                    "scratch file already exists: {} — a killed test run left it (same pid \
                     recycled); delete it",
                    path.display()
                )
            }
            panic!("failed to write temp deck {}: {e}", path.display())
        })
    }

    /// The primitive: write `body` to `path`, refusing a path that exists.
    /// Callers use [`TempDeck::new`].
    pub fn try_at(path: std::path::PathBuf, body: &str) -> std::io::Result<Self> {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        let guard = Self { path };
        f.write_all(body.as_bytes())?;
        Ok(guard)
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl std::ops::Deref for TempDeck {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.path
    }
}

impl AsRef<std::path::Path> for TempDeck {
    fn as_ref(&self) -> &std::path::Path {
        &self.path
    }
}

// `Command::arg` wants `AsRef<OsStr>`, not `AsRef<Path>`, so call sites that
// passed a `PathBuf` keep working without change.
impl AsRef<std::ffi::OsStr> for TempDeck {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.path.as_os_str()
    }
}

impl Drop for TempDeck {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// A scratch directory in the system temp directory that removes itself and
/// everything in it when the test ends, including when the test panics — the
/// directory sibling of [`TempDeck`], for tests that write several files, hand
/// the CLI a sandbox, or need a path the CLI itself creates (FND-320).
///
/// The same uniqueness rule as `TempDeck`, sharing its counter: the path is
/// `fnec-t{pid}-{n}-{dir_name}`, and it never adopts an existing directory.
pub struct TempDir {
    path: std::path::PathBuf,
}

impl TempDir {
    /// Create a fresh, empty directory in the temp directory whose name ends
    /// in `dir_name`, a bare name.
    pub fn new(dir_name: &str) -> Self {
        assert!(
            std::path::Path::new(dir_name).components().count() == 1,
            "TempDir dir_name must be a bare name, got {dir_name:?}"
        );
        let n = TEMP_DECK_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("fnec-t{}-{n}-{dir_name}", std::process::id()));
        Self::try_at(path.clone()).unwrap_or_else(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                panic!(
                    "scratch directory already exists: {} — a killed test run left it (same pid \
                     recycled); delete it",
                    path.display()
                )
            }
            panic!("failed to create temp dir {}: {e}", path.display())
        })
    }

    /// The primitive: create the directory `path`, refusing one that exists.
    /// Callers use [`TempDir::new`].
    pub fn try_at(path: std::path::PathBuf) -> std::io::Result<Self> {
        std::fs::create_dir(&path)?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl std::ops::Deref for TempDir {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.path
    }
}

impl AsRef<std::path::Path> for TempDir {
    fn as_ref(&self) -> &std::path::Path {
        &self.path
    }
}

impl AsRef<std::ffi::OsStr> for TempDir {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.path.as_os_str()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Make `path` an alias of the binary `source`, **creating** it: an existing
/// path, a symlink included, is refused with `AlreadyExists` and nothing is
/// written through it (FND-410).
///
/// A fallback that opens its destination can open the binary under test: with
/// `path` a symlink to `source`, `fs::copy(source, path)` truncates `source`
/// while it is open for writing, every `execve` of it fails `ETXTBSY`, and it is
/// left at 0 bytes — which cargo does not rebuild. On unix the alias is a symlink
/// and nothing else (it cannot fail but by a path that exists); elsewhere a hard
/// link, then [`copy_new`].
pub fn alias_at(source: &std::path::Path, path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(source, path)
    }
    #[cfg(not(unix))]
    {
        match std::fs::hard_link(source, path) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
            Ok(()) => Ok(()),
            Err(_) => copy_new(source, path),
        }
    }
}

/// Copy `source` to a `path` that does not exist yet — bytes and permissions —
/// and refuse one that does (`AlreadyExists`). `fs::copy` opens its destination
/// with truncation, so it is never the right primitive for an alias.
pub fn copy_new(source: &std::path::Path, path: &std::path::Path) -> std::io::Result<()> {
    let mut from = std::fs::File::open(source)?;
    let mut to = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    std::io::copy(&mut from, &mut to)?;
    to.set_permissions(from.metadata()?.permissions())
}

/// An alias of the `fnec` binary under a kernel's name — `nec2dxs500`,
/// `4nec2-kernel` — in a directory of its own, removed with the guard, including
/// when the test panics. The one owner of every alias a CLI test runs (FND-410).
///
/// The directory is fresh and the alias bare-named inside it, the shape 4nec2
/// runs its kernel in, so two aliases of one name are two paths by construction
/// and no path can pre-exist. Derefs to the alias's path.
pub struct TempAlias {
    // Dropped after `path` is used; removes the directory and the alias in it.
    _dir: TempDir,
    path: std::path::PathBuf,
}

impl TempAlias {
    pub fn new(alias_name: &str) -> Self {
        assert!(
            std::path::Path::new(alias_name).components().count() == 1,
            "TempAlias alias_name must be a bare name, got {alias_name:?}"
        );
        let dir = TempDir::new("alias");
        let path = dir.join(alias_name);
        let source = std::path::PathBuf::from(env!("CARGO_BIN_EXE_fnec"));
        alias_at(&source, &path).unwrap_or_else(|e| {
            panic!(
                "failed to create drop-in alias '{}' of '{}': {e}",
                path.display(),
                source.display()
            )
        });
        Self { _dir: dir, path }
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl std::ops::Deref for TempAlias {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.path
    }
}

impl AsRef<std::path::Path> for TempAlias {
    fn as_ref(&self) -> &std::path::Path {
        &self.path
    }
}

impl AsRef<std::ffi::OsStr> for TempAlias {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.path.as_os_str()
    }
}

/// Assert the `exec` label of an `--exec gpu` run of a deck the device solves:
/// `gpu` where a hardware adapter is present, `gpu(cpu-fallback)` where none is.
/// What an `--exec gpu` run's stderr says the device did: the one reading of
/// fnec's GPU fallback messages that every CLI GPU test shares (FND-215).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuRun {
    /// No fallback message: the device did the work.
    OnDevice,
    /// A transient miss — no adapter seen, the device not created or lost, a
    /// readback that failed, a solve the device did not finish (FND-420). Worth
    /// one re-run where a GPU is expected. The stderr reading of what
    /// `GpuSolveDeclined::is_transient` decides in-process.
    Missed(String),
    /// A deterministic decline — a system past the device's storage binding, or an
    /// f32 solve that failed its residual check. It fails the same way every time.
    Declined(String),
}

/// A run whose device work missed, kept so a test without a GPU can still read
/// its fallback output; prints as its reason only.
pub struct GpuMiss {
    pub why: String,
    pub stdout: String,
    pub stderr: String,
}

impl std::fmt::Debug for GpuMiss {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

/// The phrase of `nec_solver::validate::device_residual_decline`'s warning.
pub const DEVICE_RESIDUAL_DECLINE: &str = "the device's currents miss the f64 problem";

/// The phrase of the device pattern's f64 spot-check decline (FND-346). A decline
/// of this kind is deterministic, and a gate that sees it fails by name.
pub const DEVICE_PATTERN_DECLINE: &str = "the device pattern misses the f64 pattern";

/// How every fallback warning of the device Hallén solve begins. Anchored at the
/// line start: a bare `solve_hallen_gpu_resident:` anywhere in the line also
/// matched a log line naming the function, and under `RUST_LOG=info` three device
/// tests failed as misses on solves that ran (FND-426).
pub const RESIDENT_SOLVE_WARNING: &str = "warning: solve_hallen_gpu_resident:";

pub fn classify_gpu_stderr(stderr: &str) -> GpuRun {
    let fallbacks: Vec<&str> = stderr
        .lines()
        .filter(|l| {
            l.trim_start().starts_with(RESIDENT_SOLVE_WARNING)
                || l.contains(DEVICE_RESIDUAL_DECLINE)
                || l.contains("falling back to CPU RP")
        })
        .collect();
    // A device answer outside the f64 residual bound declines the same way every
    // run (FND-307): deterministic, not worth a re-run.
    let deterministic = |l: &&str| {
        l.contains("storage binding holds")
            || l.contains("did not converge")
            || l.contains(DEVICE_RESIDUAL_DECLINE)
            || l.contains(DEVICE_PATTERN_DECLINE)
    };
    if let Some(l) = fallbacks.iter().find(|l| !deterministic(l)) {
        return GpuRun::Missed(l.to_string());
    }
    match fallbacks.first() {
        Some(l) => GpuRun::Declined(l.to_string()),
        None => GpuRun::OnDevice,
    }
}

/// The run's `exec=` label: `gpu` where a GPU is expected, `gpu(cpu-fallback)`
/// where none is. The label used to read `gpu(cpu-fallback)` on every point,
/// including the ones the device solved — so tests that asserted it were false
/// on a GPU host.
///
/// `first` is the run's stderr; `rerun` runs it again and returns its stderr. A
/// fallback where a GPU is expected — the driver losing the device or hiding the
/// adapter (FND-190) — earns exactly one re-run under the shared policy
/// (FND-215); a second fails. It used to be accepted on its reason with no
/// re-run, so a GPU-host run passed with the device solving nothing.
pub fn assert_gpu_exec_label(first: &str, mut rerun: impl FnMut() -> String) {
    let mut given = Some(first.to_string());
    let attempt = nec_accel::gpu_test::gpu_attempt("the --exec gpu label", || {
        let s = given.take().unwrap_or_else(&mut rerun);
        if diag_field(&s, "exec") == Some("gpu") {
            Ok(s)
        } else {
            Err(s)
        }
    });
    if let Err(s) = attempt {
        assert_diag_field(&s, "exec", "gpu(cpu-fallback)");
    }
}

/// Every `exec=` field of a hybrid run names what solved its point — `cpu`, or
/// `gpu` / `gpu(cpu-fallback)` from the GPU lane — never the requested `hybrid`.
pub fn assert_points_say_what_ran(stderr: &str) {
    let labels: Vec<&str> = stderr
        .lines()
        .filter(|l| l.starts_with("diag:"))
        .filter_map(|l| l.split_whitespace().find_map(|f| f.strip_prefix("exec=")))
        .collect();
    assert!(!labels.is_empty(), "no diag lines in:\n{stderr}");
    for l in labels {
        assert!(
            matches!(l, "cpu" | "gpu" | "gpu(cpu-fallback)"),
            "exec={l}: a point must say what ran\n{stderr}"
        );
    }
}

/// A multi-point `--exec hybrid` run on a deck the GPU solves: where a GPU is
/// expected the lane runs and reports how many points it solved; where none is,
/// the run says it is CPU-only, and why.
///
/// FND-190: this host's driver has momentarily hidden the GPU from adapter
/// enumeration — the run said "no hardware GPU" while a probe found one. A run
/// without its lane where a GPU is expected earns one re-run under the shared
/// policy (`rerun` returns its stderr; FND-215): a transient passes on it, while
/// a hybrid that cannot find a present GPU fails both.
pub fn assert_hybrid_lane_reported(stderr: &str, points: usize, mut rerun: impl FnMut() -> String) {
    const CPU_ONLY: &str = "--exec hybrid runs on the CPU only: no hardware GPU";
    let lane = format!("of {points} sweep points solved on the GPU");
    let mut given = Some(stderr.to_string());
    let attempt = nec_accel::gpu_test::gpu_attempt("the --exec hybrid lane", || {
        let s = given.take().unwrap_or_else(&mut rerun);
        if s.contains(&lane) {
            Ok(s)
        } else {
            Err(s)
        }
    });
    if let Err(s) = attempt {
        assert!(
            s.contains(CPU_ONLY),
            "no GPU, and the hybrid run did not say it is CPU-only:\n{s}"
        );
    }
}

/// The pool size a "threaded" run is pinned to in the thread-invariance tests
/// (FND-460). Not the host's default: on a one-core host or container an unset
/// `RAYON_NUM_THREADS` is one thread, and one thread against "all" compares a
/// run with itself.
pub const POOL_THREADS: &str = "4";

/// Asserts that a feedpoint report solved something: `current_rows` rows under
/// `CURRENTS`, and a feedpoint current that is finite and not zero. A
/// header-only or NaN report would otherwise compare equal on both runs of a
/// thread-invariance test.
pub fn assert_report_solved(report: &str, current_rows: usize) {
    let section = |name: &str| -> Vec<&str> {
        report
            .lines()
            .skip_while(|l| l.trim() != name)
            .skip(2)
            .take_while(|l| !l.trim().is_empty())
            .collect()
    };
    let currents = section("CURRENTS");
    assert_eq!(
        currents.len(),
        current_rows,
        "rows under CURRENTS:\n{report}"
    );
    let feed = section("FEEDPOINTS");
    let row = feed
        .first()
        .unwrap_or_else(|| panic!("no feedpoint row:\n{report}"));
    let field = |i: usize| -> f64 {
        row.split_whitespace()
            .nth(i)
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| panic!("feedpoint field {i} in {row:?}"))
    };
    let (re, im) = (field(4), field(5));
    assert!(
        re.is_finite() && im.is_finite() && (re != 0.0 || im != 0.0),
        "feedpoint current {re} {im}: {row:?}"
    );
}

/// The current of (tag, seg) from the text report's CURRENTS table.
pub fn text_current(stdout: &str, tag: u64, seg: u64) -> Option<num_complex::Complex64> {
    let mut in_table = false;
    for line in stdout.lines() {
        if line == "CURRENTS" {
            in_table = true;
            continue;
        }
        if in_table {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.is_empty() {
                break;
            }
            if f.len() == 6 && f[0].parse() == Ok(tag) && f[1].parse() == Ok(seg) {
                return Some(num_complex::Complex64::new(
                    f[2].parse().ok()?,
                    f[3].parse().ok()?,
                ));
            }
        }
    }
    None
}

// The decks the solve cannot split, one copy for every crate's tests.
#[path = "../../../../crates/nec_solver/tests/support/unsplit_runs.rs"]
mod unsplit_runs;
#[allow(unused_imports)]
pub use unsplit_runs::{STUB_JOG, STUB_LOOP, STUB_STEP, STUB_TEE};
