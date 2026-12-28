// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Controller-side handle for a locally-spawned worker subprocess.
//!
//! [`LocalWorkerHandle`] is the reference implementation for the SSH-backed
//! controller: the only difference in production is that `Command::new(binary)`
//! is replaced by an SSH invocation.  All message framing, dispatch, and result
//! collection logic is identical.

use std::process::{Command, Stdio};

use crate::protocol::{TaskMessage, TaskResult};

/// A handle to a worker process spawned as a local subprocess.
///
/// Used directly in integration tests and as the building block for the
/// SSH-backed worker deployment in PH6-CHK-006.
#[derive(Debug)]
pub struct LocalWorkerHandle {
    pipe: crate::pipe::WorkerPipe,
    /// How long this worker gets to answer one task.
    ///
    /// A field rather than a constant so a test can set it to milliseconds and
    /// assert an OUTCOME — evicted, batch returned, other workers' results
    /// present — instead of waiting on the real deadline or asserting a
    /// duration. An env var would have been a second way to configure it and a
    /// way for a test to leak into a neighbour.
    deadline: std::time::Duration,
}

/// Why a dispatch failed, and therefore whether the worker survives it.
///
/// Before this distinction every failure was one `String`, and the pool treated
/// every `Err` as a dead worker — so a perfectly reproducible, deck-driven
/// failure on one frequency permanently destroyed the pool for every remaining
/// frequency (FND-117). One negative-resistance point in a sweep took out every
/// host.
#[derive(Debug, Clone)]
pub enum DispatchError {
    /// The worker was already unusable when the task was handed to it: connect
    /// or write failed, so nothing was delivered.
    ///
    /// Distinct from [`DispatchError::Worker`] by WHEN, and the distinction sets
    /// the retry rule. The task is not implicated in this death — it never
    /// arrived — so it may walk the whole pool looking for a live worker, which
    /// is what lets a healthy task get past three dead hosts (FND-102).
    Unreachable(String),
    /// The worker accepted the task and then died or went silent.
    ///
    /// The task IS implicated: it may be what killed the worker. Resending it to
    /// every survivor is how one poison task drains a pool, so this is the fault
    /// the retry budget counts.
    Worker(String),
    /// The worker is fine; this particular task produced something the
    /// controller cannot use. Fail the task and keep the worker.
    ///
    /// A result that fails to deserialise belongs here, not in `Worker`: the
    /// protocol is line-framed and the parse happens after a COMPLETE line has
    /// been read, so the stream is still in sync and the next task will be
    /// answered normally. In sync is a claim about FRAMING; PAIRING is a second
    /// one, made by reading to the line that names the task (FND-326) — only a
    /// line naming this task, or `"unknown"`, can be its unusable answer.
    Task(String),
    /// The worker is another version and answers every task of this configuration so: on
    /// another mesh, in another basis, over another ground, or by refusing the request
    /// itself (FND-566).
    ///
    /// The task is not implicated, as after [`DispatchError::Unreachable`]. Kept in the pool,
    /// such a worker refuses at once and so takes most of a sweep from the others.
    AnotherVersion(String),
}

impl std::fmt::Display for DispatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable(m) | Self::Worker(m) | Self::Task(m) | Self::AnotherVersion(m) => {
                write!(f, "{m}")
            }
        }
    }
}

impl std::error::Error for DispatchError {}

impl From<DispatchError> for String {
    fn from(e: DispatchError) -> Self {
        e.to_string()
    }
}

/// An untyped error from a transport helper is a worker fault.
///
/// Every `String` error reaching a dispatch is produced by the connect,
/// reconnect or write path — the worker's health, not the task's. The one
/// failure that is NOT a worker fault, an unreadable result line, is constructed
/// explicitly as `Task` at its own site rather than falling through here.
impl From<String> for DispatchError {
    fn from(m: String) -> Self {
        // Unreachable, not Worker: every String error reaching a dispatch comes
        // from connect or reconnect, which is by definition before the task was
        // delivered. The previous version of this comment claimed the same thing
        // while the SSH path had a counter-example one file away (FND-136); the
        // shared `WorkerPipe` is what makes it true now rather than asserted.
        DispatchError::Unreachable(m)
    }
}

impl LocalWorkerHandle {
    /// Spawn a worker subprocess.  `binary` is the path to the `fnec` binary.
    ///
    /// The worker is started with `fnec worker --stdio`, which runs the
    /// [`crate::worker::run_worker_stdio`] event loop on its stdin/stdout.
    pub fn spawn(binary: &str) -> Result<Self, std::io::Error> {
        let child = Command::new(binary)
            .arg("worker")
            .arg("--stdio")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Shown labelled and bounded, not inherited (FND-448).
            .stderr(Stdio::piped())
            .spawn()?;
        Ok(Self {
            pipe: crate::pipe::WorkerPipe::new(child, crate::pipe::StderrSink::to_stderr("local")),
            deadline: crate::pipe::DEFAULT_SOLVE_DEADLINE,
        })
    }

    /// Kill this worker's subprocess but keep the handle. See
    /// [`crate::WorkerPool::kill_for_test`].
    pub fn kill_for_test(&mut self) {
        self.pipe.kill();
    }

    /// Override the answer deadline. For tests, and for a future per-host
    /// setting; the default is [`crate::pipe::DEFAULT_SOLVE_DEADLINE`].
    pub fn set_deadline(&mut self, deadline: std::time::Duration) {
        self.deadline = deadline;
    }

    /// Send a task to the worker and block until its answer is received.
    ///
    /// The answer is the line that names the task by `task_id` (or the
    /// protocol's `"unknown"`); anything else the worker writes first is skipped
    /// with a warning — see [`crate::pipe::WorkerPipe::answer_to`] (FND-326).
    /// This doc said so for releases while the code took the next line.
    pub fn dispatch(&mut self, task: &TaskMessage) -> Result<TaskResult, DispatchError> {
        // Our own request failed to serialise: nothing has been sent, so the
        // worker is untouched and this is the task's problem.
        let json = serde_json::to_string(task).map_err(|e| DispatchError::Task(e.to_string()))?;
        let start = std::time::Instant::now();
        self.pipe.send(&json, self.deadline)?;
        self.pipe.answer_to(task, start, self.deadline)
    }

    /// The label the pool and its warnings name this worker by.
    pub fn label(&self) -> String {
        "local".to_string()
    }

    /// Send the shutdown command and give the subprocess a bounded grace period.
    pub fn shutdown(mut self) -> std::io::Result<std::process::ExitStatus> {
        // `Drop` still runs and still kills; killing an already-exited child is
        // a no-op error we ignore, so the graceful path stays graceful.
        self.pipe.shutdown()
    }
}

impl Drop for LocalWorkerHandle {
    fn drop(&mut self) {
        // Killing the child closes its stdout, which is what ends the reader
        // thread — so an evicted worker takes its thread with it.
        self.pipe.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_nonexistent_binary_returns_error() {
        let result = LocalWorkerHandle::spawn("/nonexistent/fnec-binary");
        assert!(result.is_err(), "expected Err, got Ok");
    }

    #[test]
    fn spawn_empty_binary_path_returns_error() {
        let result = LocalWorkerHandle::spawn("");
        assert!(result.is_err(), "expected Err, got Ok");
    }

    #[test]
    fn shutdown_message_is_valid_json() {
        let msg = r#"{"cmd":"shutdown"}"#;
        let val: serde_json::Value = serde_json::from_str(msg).unwrap();
        assert_eq!(val.get("cmd").and_then(|v| v.as_str()), Some("shutdown"));
    }
}
