// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! SSH-backed worker handle — PH6-CHK-006.
//!
//! [`SshWorkerHandle`] mirrors [`LocalWorkerHandle`] but connects via SSH
//! to a remote host and runs `fnec worker --stdio` there.  All message
//! framing, dispatch, and result collection logic is identical to the local
//! path — the only difference is that `Command::new(binary)` becomes
//! `ssh <user>@<host> <binary> worker --stdio`.

use std::process::{Command, Stdio};

use crate::hosts::HostEntry;
use crate::protocol::{quoted_bytes, TaskMessage, TaskResult};
use crate::Capability;

/// Handle to a worker process running on a remote host via SSH.
///
/// The remote worker is started with `ssh <user>@<host> <binary> worker --stdio`
/// and communicates over newline-delimited JSON on stdin/stdout.
#[derive(Debug)]
pub struct SshWorkerHandle {
    pipe: crate::pipe::WorkerPipe,
    /// How long this host gets to answer one task; see the local handle.
    deadline: std::time::Duration,
    hostname: String,
    ssh_user: Option<String>,
    binary_path: Option<String>,
    /// Where this worker's stderr is shown, with the line budget every
    /// connection of this handle shares (FND-448).
    stderr: crate::pipe::StderrSink,
}

/// Spawn `ssh … -- <user_part> <binary> worker --stdio`, the one spawn of a
/// remote worker for `connect` and `reconnect` alike, its stderr shown through
/// `stderr` rather than inherited (FND-448).
fn spawn_worker(
    user_part: &str,
    binary_path: Option<&str>,
    stderr: &crate::pipe::StderrSink,
) -> std::io::Result<crate::pipe::WorkerPipe> {
    let child = ssh_command(user_part)
        .arg(binary_path.unwrap_or("fnec"))
        .arg("worker")
        .arg("--stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    Ok(crate::pipe::WorkerPipe::new(child, stderr.clone()))
}

/// Thread count assumed when the remote `nproc` probe gives no usable answer.
///
/// `Capability` feeds no scheduler (FND-104), so this is only what a caller of
/// [`connect_all`] is told; the fallback says why it was taken (FND-445).
const DEFAULT_REMOTE_CPU_THREADS: usize = 4;

/// The probe could not start ssh at all.
fn spawn_failure(what: &str, e: &std::io::Error) -> String {
    format!("the {what} probe could not start ssh ({e})")
}

/// The probe's ssh exited non-zero, or `None` when it exited 0.
///
/// Read before stdout: both remote commands end in `|| echo …`, so a non-zero
/// status is ssh's own failure (255: no connection), whatever stdout holds.
/// The last non-blank stderr line is quoted, because host-key warnings and
/// banners come first and the cause ("Permission denied") comes last.
fn exit_failure(what: &str, out: &std::process::Output) -> Option<String> {
    if out.status.success() {
        return None;
    }
    let last = out
        .stderr
        .split(|&b| b == b'\n')
        .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
        .rfind(|l| !l.iter().all(u8::is_ascii_whitespace));
    Some(match last {
        Some(l) => format!(
            "the {what} probe's ssh exited with {} (\"{}\")",
            out.status,
            quoted_bytes(l)
        ),
        None => format!("the {what} probe's ssh exited with {}", out.status),
    })
}

/// Thread count from the remote `nproc` probe, and why it fell back when it did.
///
/// It used to fold every failure into [`DEFAULT_REMOTE_CPU_THREADS`] silently,
/// so an ssh that never connected read as a 4-thread host (FND-445). A remote
/// `nproc` that fails answers 1 through `|| echo 1`: a real answer, not a
/// fallback.
///
/// Split out from the SSH call so it can be tested without a remote host.
fn cpu_threads_from(out: &std::io::Result<std::process::Output>) -> (usize, Option<String>) {
    let why = match out {
        Err(e) => spawn_failure("nproc", e),
        Ok(o) => match exit_failure("nproc", o) {
            Some(why) => why,
            None => match std::str::from_utf8(&o.stdout)
                .ok()
                .and_then(|s| s.trim().parse::<usize>().ok())
                .filter(|n| *n > 0)
            {
                Some(n) => return (n, None),
                None => format!(
                    "the nproc probe answered \"{}\", not a thread count",
                    quoted_bytes(&o.stdout)
                ),
            },
        },
    };
    (
        DEFAULT_REMOTE_CPU_THREADS,
        Some(format!(
            "{why}; assuming {DEFAULT_REMOTE_CPU_THREADS} threads"
        )),
    )
}

/// Whether the remote GPU probe reported an adapter, and why it fell back to
/// "no GPU" when it did (FND-445).
///
/// The remote command prints `has_gpu` or `no_gpu`, searched for as bytes, so a
/// banner before it, in any encoding, does not hide it. A failed probe never
/// promotes a node to GPU-capable, but it now says it failed.
fn gpu_available_from(out: &std::io::Result<std::process::Output>) -> (bool, Option<String>) {
    let has = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).any(|w| w == needle);
    let why = match out {
        Err(e) => spawn_failure("GPU", e),
        Ok(o) => match exit_failure("GPU", o) {
            Some(why) => why,
            None if has(&o.stdout, b"has_gpu") => return (true, None),
            None if has(&o.stdout, b"no_gpu") => return (false, None),
            None => format!(
                "the GPU probe answered \"{}\", neither has_gpu nor no_gpu",
                quoted_bytes(&o.stdout)
            ),
        },
    };
    (false, Some(format!("{why}; assuming no GPU")))
}

/// The stderr lines a probe's fallbacks print: one per note, naming the host.
/// Built here, not inline in [`SshWorkerHandle::probe_capability`], so the
/// text is tested; the write itself is not (FND-445).
fn probe_warnings(host: &str, notes: &[String]) -> Vec<String> {
    notes
        .iter()
        .map(|n| format!("warning: worker '{host}': {n}"))
        .collect()
}

/// The options every controller-to-worker SSH connection uses.
///
/// Host keys are verified (FND-154). The list used to carry
/// `StrictHostKeyChecking=no` and `UserKnownHostsFile=/dev/null`, so the
/// controller accepted whatever machine answered at a worker's hostname and
/// never stored or compared a key: anyone on the network path could pose as a
/// worker, receive its decks and return any impedance as a solved result.
///
/// `accept-new` keeps a first connection working without a prompt — the key is
/// recorded in the user's own `known_hosts` — and refuses a host whose key has
/// CHANGED since, which is the attack. `BatchMode` stays: a worker connection
/// must never stop to ask a question nobody is there to answer.
///
/// One list, used by every `ssh` this module spawns, because it was four copies
/// of the same eight lines, which is how one of them would have been missed.
const SSH_OPTIONS: [&str; 3] = [
    "BatchMode=yes",
    "StrictHostKeyChecking=accept-new",
    "ConnectTimeout=5",
];

/// An `ssh` command to `destination` with [`SSH_OPTIONS`] applied.
///
/// `--` ends ssh's options before the destination (FND-449). Without it, a
/// destination or a command word beginning with `-` was read as an option —
/// OpenSSH (10.6p1, probed with `ssh -G`) keeps parsing options after the
/// destination — so a `hostname`, `ssh_user` or `binary_path` such as
/// `-oProxyCommand=…` ran a local command. After `--`, ssh refuses such a host
/// or user name itself, and a `binary_path` is a word of the remote command.
/// `hosts.toml` refuses all three at load besides, with a clearer message.
fn ssh_command(destination: &str) -> Command {
    let mut cmd = Command::new("ssh");
    for option in SSH_OPTIONS {
        cmd.arg("-o").arg(option);
    }
    cmd.arg("--").arg(destination);
    cmd
}

impl SshWorkerHandle {
    /// Connect to a remote worker via SSH.
    ///
    /// Spawns `ssh <user>@<host> <binary> worker --stdio` as a subprocess.
    ///
    /// # Errors
    ///
    /// Returns `std::io::Error` if the SSH process cannot be spawned.
    /// Connection errors (bad hostname, auth failure, unreachable host)
    /// appear when the first task is dispatched (the child process is
    /// spawned here but the SSH connection is established lazily).
    pub fn connect(entry: &HostEntry) -> Result<Self, std::io::Error> {
        let user_part = match &entry.ssh_user {
            Some(u) => format!("{u}@{}", entry.hostname),
            None => entry.hostname.clone(),
        };
        let stderr = crate::pipe::StderrSink::to_stderr(&format!("ssh:{}", entry.hostname));
        let pipe = spawn_worker(&user_part, entry.binary_path.as_deref(), &stderr)?;

        Ok(Self {
            pipe,
            stderr,
            deadline: crate::pipe::DEFAULT_SOLVE_DEADLINE,
            hostname: entry.hostname.clone(),
            ssh_user: entry.ssh_user.clone(),
            binary_path: entry.binary_path.clone(),
        })
    }

    /// Build the `user@host` part used for SSH commands.
    fn user_part(&self) -> String {
        match &self.ssh_user {
            Some(u) => format!("{u}@{}", self.hostname),
            None => self.hostname.clone(),
        }
    }

    /// Send a task to the remote worker and block until the result is received.
    ///
    /// The same JSON-line protocol as [`LocalWorkerHandle::dispatch`].
    /// Connection errors (SSH auth failure, host unreachable) surface here
    /// as an `Err(String)` — the ssh child process writes errors to stderr
    /// (shown labelled, FND-448) and closes stdout.
    ///
    /// If the connection drops mid-task, a single reconnection is attempted
    /// automatically before returning an error.
    pub fn dispatch(&mut self, task: &TaskMessage) -> Result<TaskResult, crate::DispatchError> {
        // A serialisation failure is a TASK fault, as it is on the local path.
        // This used to be a bare `to_string`, which reached `From<String> for
        // DispatchError` and came out a WORKER fault — so an unserialisable task
        // evicted a healthy remote host, and falsified that impl's own doc
        // comment (FND-136). Both paths now say it once, in `WorkerPipe`.
        let json =
            serde_json::to_string(task).map_err(|e| crate::DispatchError::Task(e.to_string()))?;

        // One deadline per attempt: a reconnect starts a fresh one.
        let mut start = std::time::Instant::now();
        match self.pipe.send(&json, self.deadline) {
            Ok(()) => {}
            // A broken connection is mended by a reconnect; a host that stopped
            // reading already spent a deadline, and a resend would spend another
            // (FND-244) — it returns, Unreachable, without one.
            Err(e) if e.reconnects() => {
                eprintln!(
                    "info: ssh worker '{}' write failed, reconnecting...",
                    self.hostname
                );
                self.reconnect()?;
                start = std::time::Instant::now();
                self.pipe.send(&json, self.deadline)?;
            }
            Err(e) => return Err(e.into()),
        }

        match self.pipe.answer_to(task, start, self.deadline) {
            Ok(result) => Ok(result),
            Err(e) => {
                // Reconnect only for a DROPPED connection. A timeout means the
                // host accepted the task and went quiet, and resending it is how
                // one wedging task takes down a second process on the same host
                // before the pool has even moved on (FND-102).
                let dropped = matches!(&e, crate::DispatchError::Worker(m)
                    if m.contains("closed stdout"));
                if !dropped {
                    return Err(e);
                }
                eprintln!(
                    "info: ssh worker '{}' read failed (eof), reconnecting...",
                    self.hostname
                );
                self.reconnect()?;
                let start = std::time::Instant::now();
                self.pipe.send(&json, self.deadline)?;
                // The fresh connection runs the same login shell, so it pairs
                // the same way (FND-326).
                self.pipe
                    .answer_to(task, start, self.deadline)
                    .map_err(|e| self.who_closed_it(e))
            }
        }
    }

    /// The label the pool and its warnings name this worker by.
    pub fn label(&self) -> String {
        format!("ssh:{}", self.hostname)
    }

    /// Tell an unreachable host from a worker that died holding the task.
    ///
    /// Both close stdout, and the pool treats them differently: a death spends one
    /// of the task's two strikes, an unreachable host does not. `ssh` exits 255
    /// when IT fails — the name does not resolve, the connection or the
    /// authentication fails — and then no worker ever received the task. Three
    /// unresolvable hosts used to fail a healthy task after the second, with the
    /// third never tried (FND-176). Any other status is the remote command's own,
    /// so it stays a death, and a task that kills workers still runs out of
    /// strikes.
    fn who_closed_it(&mut self, e: crate::DispatchError) -> crate::DispatchError {
        const SSH_OWN_FAILURE: i32 = 255;
        match e {
            crate::DispatchError::Worker(m) if m.contains("closed stdout") => {
                match self
                    .pipe
                    .exit_status_within(std::time::Duration::from_secs(2))
                {
                    Some(status) if status.code() == Some(SSH_OWN_FAILURE) => {
                        crate::DispatchError::Unreachable(format!(
                            "ssh could not reach '{}' (exit 255)",
                            self.hostname
                        ))
                    }
                    _ => crate::DispatchError::Worker(m),
                }
            }
            other => other,
        }
    }

    /// Re-establish the SSH subprocess connection to the remote worker.
    ///
    /// Kills the existing child process and spawns a new SSH connection
    /// using the same parameters as [`connect`].
    pub fn reconnect(&mut self) -> Result<(), String> {
        self.pipe.kill();

        self.pipe = spawn_worker(&self.user_part(), self.binary_path.as_deref(), &self.stderr)
            .map_err(|e| format!("reconnect failed for '{}': {e}", self.hostname))?;

        Ok(())
    }

    /// Probe the remote worker's capabilities.
    ///
    /// First sends a lightweight solve task to verify the worker is
    /// responsive, then runs a quick SSH command to detect CPU thread count
    /// and GPU availability on the remote host.
    ///
    /// Returns what was detected, and nothing else. This used to claim that
    /// "override values in `hosts.toml` take precedence over detected values";
    /// they cannot, because this handle never stores them — `connect` copies
    /// only the hostname, user and binary path (FND-104). Note too that the
    /// CLI's `--hosts` path does not call this: it builds its pool with
    /// `WorkerPool::new_ssh_skip_failures` and never probes.
    pub fn probe_capability(&mut self) -> Result<Capability, String> {
        // `connect_all` probes hosts SERIALLY, before any pool exists, so one
        // wedged host would block every probe after it. (Nothing in the CLI calls
        // `connect_all`; see its doc comment.) The
        // probe solves a one-segment deck, so it earns a far shorter deadline
        // than a real task (FND-101).
        let solve_deadline = self.deadline;
        self.deadline = crate::pipe::PROBE_DEADLINE;
        let restore = |h: &mut Self| h.deadline = solve_deadline;
        let probe_deck = "CM probe\nGW 0 1 0 0 -0.5 0 0 0.5 0.001\nGE 0\nEX 0 0 1 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        use base64::engine::general_purpose::STANDARD;
        use base64::Engine;
        let task = TaskMessage {
            task_id: "probe-cap".to_string(),
            deck_hash: "probe".to_string(),
            deck_b64: STANDARD.encode(probe_deck.as_bytes()),
            solver_config: crate::protocol::WorkerSolverConfig {
                basis: "hallen".to_string(),
                ground_model: "none".to_string(),
                exec: "cpu".to_string(),
            },
            frequency_hz: 14.2e6,
        };

        let dispatched = self.dispatch(&task);
        restore(self);
        match dispatched? {
            TaskResult::Ok { .. } => {
                let (cap, notes) = self.detect_capability();
                for line in probe_warnings(&self.hostname, &notes) {
                    eprintln!("{line}");
                }
                Ok(cap)
            }
            TaskResult::Error { error_message, .. } => Err(format!(
                "capability probe failed on '{}': {error_message}",
                self.hostname
            )),
        }
    }

    /// Detect CPU thread count and GPU availability on the remote host
    /// via a separate SSH command, with a note for each value that fell back.
    fn detect_capability(&self) -> (Capability, Vec<String>) {
        let user_part = match &self.ssh_user {
            Some(u) => format!("{u}@{}", self.hostname),
            None => self.hostname.clone(),
        };

        let (cpu_threads, cpu_note) = cpu_threads_from(
            &ssh_command(&user_part)
                .arg("nproc 2>/dev/null || echo 1")
                .output(),
        );

        let (gpu_available, gpu_note) = gpu_available_from(
            &ssh_command(&user_part)
                .arg("lspci 2>/dev/null | grep -qiE '(vga|3d|display|nvidia|amd)' && echo has_gpu || echo no_gpu")
                .output(),
        );

        let cap = Capability {
            cpu_threads,
            gpu_available,
            wgpu_backend: if gpu_available {
                Some("Vulkan".to_string())
            } else {
                None
            },
        };
        (cap, cpu_note.into_iter().chain(gpu_note).collect())
    }

    /// Send the shutdown command and wait for the remote worker to exit.
    pub fn shutdown(mut self) -> std::io::Result<std::process::ExitStatus> {
        self.pipe.shutdown()
    }

    /// Override the answer deadline; see the local handle.
    pub fn set_deadline(&mut self, deadline: std::time::Duration) {
        self.deadline = deadline;
    }

    /// The hostname this worker is connected to.
    pub fn hostname(&self) -> &str {
        &self.hostname
    }
}

impl Drop for SshWorkerHandle {
    fn drop(&mut self) {
        self.pipe.kill();
    }
}

/// Connect to all workers listed in a [`crate::HostsConfig`] and return
/// their handles along with probed capabilities.
///
/// **Not used by the CLI.** `fnec --hosts` builds its pool with
/// `WorkerPool::new_ssh_skip_failures`, which connects without probing, and
/// schedules by letting each worker pull the next task. This helper and the
/// [`crate::CapabilityCache`] it fills are kept as `pub` API of `nec_worker`
/// (PH6-CHK-006 shipped them), but nothing downstream consumes the capabilities
/// they gather — which is how documented scheduling controls built on top of
/// them came to be read by nothing (FND-104).
///
/// Workers that fail to connect or probe are skipped with a warning printed
/// to stderr.
pub fn connect_all(config: &crate::HostsConfig) -> (Vec<SshWorkerHandle>, crate::CapabilityCache) {
    let mut handles = Vec::new();
    let mut cache = crate::CapabilityCache::new();

    for entry in &config.worker {
        match SshWorkerHandle::connect(entry) {
            Ok(mut handle) => {
                let hostname = entry.hostname.clone();
                match handle.probe_capability() {
                    Ok(cap) => {
                        eprintln!(
                            "info: connected to worker '{}' (cpu={}, gpu={})",
                            hostname, cap.cpu_threads, cap.gpu_available
                        );
                        cache.insert(&hostname, cap);
                        handles.push(handle);
                    }
                    Err(e) => {
                        eprintln!("warning: worker '{hostname}' probe failed: {e}");
                    }
                }
            }
            Err(e) => {
                eprintln!(
                    "warning: failed to connect to worker '{}': {e}",
                    entry.hostname
                );
            }
        }
    }

    (handles, cache)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FND-154: host keys are verified, and nothing turns verification off.
    #[test]
    fn worker_connections_verify_host_keys() {
        let cmd = ssh_command("worker.example");
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(
            args.iter().any(|a| a == "StrictHostKeyChecking=accept-new"),
            "{args:?}"
        );
        assert!(
            !args
                .iter()
                .any(|a| a == "StrictHostKeyChecking=no" || a.starts_with("UserKnownHostsFile")),
            "{args:?}"
        );
        assert_eq!(args.last().map(String::as_str), Some("worker.example"));
        // FND-449: `--` immediately before the destination, and no option after it.
        let end = args.len() - 2;
        assert_eq!(args[end], "--", "{args:?}");
        assert!(
            args[..end].iter().all(|a| a != "--") && args[end + 1..].iter().all(|a| a != "-o"),
            "{args:?}"
        );
    }

    /// Every `ssh` this module spawns goes through `ssh_command`. The options
    /// were four hand-copied lists; a fifth call site built by hand would skip
    /// the verification the test above pins.
    #[test]
    fn every_ssh_process_is_built_by_ssh_command() {
        let src = include_str!("ssh_worker.rs");
        let spawns = src.matches(concat!("Command::new(", "\"ssh\")")).count();
        assert_eq!(spawns, 1, "an ssh Command is built outside ssh_command");
    }

    #[test]
    fn connect_all_empty_config_returns_empty() {
        let cfg = crate::HostsConfig::from_str("").unwrap();
        let (handles, cache) = connect_all(&cfg);
        assert!(handles.is_empty());
        assert!(cache.is_empty());
    }

    #[test]
    fn connect_all_skips_unreachable_host_gracefully() {
        // connect_all should not panic when given an unresolvable host;
        // it prints a warning to stderr and continues.
        let toml = r#"
[[worker]]
hostname = "invalid-host-that-will-never-resolve.example"
"#;
        let cfg = crate::HostsConfig::from_str(toml).unwrap();
        // Note: dispatch includes a reconnect attempt, so total time
        // may be up to 2 × ConnectTimeout (5s) per entry (~10s).
        let (handles, cache) = connect_all(&cfg);
        assert!(handles.is_empty());
        assert!(cache.is_empty());
    }

    // ── Capability-probe reading (review-260719 FIND-016, FND-445) ──────────
    //
    // `probe_capability` itself needs a reachable host, so it stays untested. What
    // can actually be wrong is the reading of what comes back, and that is
    // separable from the SSH call: the value, and the reason a fallback was
    // taken. Synthetic `Output`s need a raw wait status, so these are unix-only.

    #[cfg(unix)]
    fn probe_out(code: i32, stdout: &[u8], stderr: &[u8]) -> std::io::Result<std::process::Output> {
        use std::os::unix::process::ExitStatusExt;
        Ok(std::process::Output {
            status: std::process::ExitStatus::from_raw(code << 8),
            stdout: stdout.to_vec(),
            stderr: stderr.to_vec(),
        })
    }

    #[cfg(unix)]
    #[test]
    fn cpu_thread_count_is_read_from_nproc_output_with_no_note() {
        for (stdout, n) in [(&b"16\n"[..], 16), (b"  8  ", 8), (b"1\n", 1)] {
            assert_eq!(cpu_threads_from(&probe_out(0, stdout, b"")), (n, None));
        }
    }

    /// FND-445: every fallback says why it was taken. Each of these fell back to
    /// the default with nothing said, so an ssh that never connected read as a
    /// 4-thread host.
    #[cfg(unix)]
    #[test]
    fn an_unusable_nproc_answer_falls_back_and_says_why() {
        let cases: [(std::io::Result<std::process::Output>, &str); 6] = [
            (
                Err(std::io::Error::from(std::io::ErrorKind::NotFound)),
                "the nproc probe could not start ssh (",
            ),
            (
                probe_out(255, b"", b"Warning: banner\nuser@h: Permission denied (publickey).\n\n"),
                "the nproc probe's ssh exited with exit status: 255 (\"user@h: Permission denied (publickey).\")",
            ),
            // Status first: stdout from a failed ssh is not an answer.
            (probe_out(255, b"8\n", b""), "the nproc probe's ssh exited with exit status: 255; "),
            (
                probe_out(0, b"Welcome!\n8\n", b""),
                "the nproc probe answered \"Welcome!\\x0a8\\x0a\", not a thread count",
            ),
            (probe_out(0, b"\xe9\n", b""), "answered \"\\xe9\\x0a\""),
            (probe_out(0, b"0\n", b""), "answered \"0\\x0a\""),
        ];
        for (out, why) in cases {
            let (n, note) = cpu_threads_from(&out);
            assert_eq!(n, DEFAULT_REMOTE_CPU_THREADS);
            let note = note.expect("a fallback must say why");
            assert!(note.contains(why), "{note:?} does not say {why:?}");
            assert!(note.ends_with("; assuming 4 threads"), "{note}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn gpu_availability_is_read_from_the_probe_marker_with_no_note() {
        assert_eq!(
            gpu_available_from(&probe_out(0, b"has_gpu\n", b"")),
            (true, None)
        );
        assert_eq!(
            gpu_available_from(&probe_out(0, b"no_gpu\n", b"")),
            (false, None)
        );
        // A banner in Latin-1 before the marker does not hide it.
        assert_eq!(
            gpu_available_from(&probe_out(0, b"Gr\xfc\xdfe\nhas_gpu\n", b"")),
            (true, None)
        );
    }

    /// FND-445: a failed GPU probe never promotes a node, and now says it failed.
    #[cfg(unix)]
    #[test]
    fn an_unusable_gpu_answer_reads_as_no_gpu_and_says_why() {
        let cases: [(std::io::Result<std::process::Output>, &str); 4] = [
            (
                Err(std::io::Error::from(std::io::ErrorKind::NotFound)),
                "the GPU probe could not start ssh (",
            ),
            // Status first: a marker from a failed ssh is not an answer.
            (
                probe_out(255, b"has_gpu\n", b""),
                "the GPU probe's ssh exited with exit status: 255; ",
            ),
            (
                probe_out(0, b"", b""),
                "the GPU probe answered \"\", neither has_gpu nor no_gpu",
            ),
            (probe_out(0, b"HAS_GPU", b""), "answered \"HAS_GPU\""),
        ];
        for (out, why) in cases {
            let (gpu, note) = gpu_available_from(&out);
            assert!(!gpu);
            let note = note.expect("a fallback must say why");
            assert!(note.contains(why), "{note:?} does not say {why:?}");
            assert!(note.ends_with("; assuming no GPU"), "{note}");
        }
    }

    /// The lines `probe_capability` prints: one per note, naming the host.
    #[test]
    fn probe_warnings_name_the_host_once_per_note() {
        let notes = [
            "a; assuming 4 threads".to_string(),
            "b; assuming no GPU".to_string(),
        ];
        assert_eq!(
            probe_warnings("pi4", &notes),
            [
                "warning: worker 'pi4': a; assuming 4 threads",
                "warning: worker 'pi4': b; assuming no GPU",
            ]
        );
        assert!(probe_warnings("pi4", &[]).is_empty());
    }
}
