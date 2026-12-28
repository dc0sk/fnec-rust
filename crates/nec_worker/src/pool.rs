// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Worker pool — manages a set of local and/or SSH workers.
//!
//! [`WorkerPool`] provides a unified dispatch interface across N workers
//! (local subprocesses or SSH-backed remote processes).  Tasks are assigned
//! round-robin to the next available worker.

use crate::controller::LocalWorkerHandle;
use crate::hosts::HostEntry;
use crate::protocol::{TaskMessage, TaskResult};
use crate::ssh_worker::SshWorkerHandle;
use nec_solver::HallenBasis;

/// A handle to a single worker, either local or remote.
#[derive(Debug)]
pub enum WorkerHandle {
    /// A locally spawned `fnec worker --stdio` subprocess.
    Local(LocalWorkerHandle),
    /// A remote worker connected via SSH.
    Ssh(SshWorkerHandle),
}

impl WorkerHandle {
    /// Dispatch a task to this worker and block for the result.
    ///
    /// A result on a mesh other than this build's — an fnec from before the
    /// free-end refinement (FND-227), whose result carries no `mesh` — is that
    /// task's failure, not an answer: a pool of mixed versions would otherwise
    /// blend two discretisations of one deck into one sweep. The worker stays.
    fn dispatch(&mut self, task: &TaskMessage) -> Result<TaskResult, crate::DispatchError> {
        let result = match self {
            WorkerHandle::Local(h) => h.dispatch(task),
            WorkerHandle::Ssh(h) => h.dispatch(task),
        }?;
        if let TaskResult::Ok { mesh, .. } = &result {
            if mesh != crate::protocol::MESH {
                return Err(crate::DispatchError::Task(format!(
                    "it solved on a different mesh ({}) than this fnec ({}) — it is a \
                     different version; install the same fnec on it",
                    if mesh.is_empty() {
                        "unrefined free ends"
                    } else {
                        mesh.as_str()
                    },
                    crate::protocol::MESH
                )));
            }
        }
        // The same for the Hallén basis (FND-504): a worker that ignored the
        // task's basis string — or answered in another — fails the task. An old
        // worker's reply has no field and reads `"pulse"`, which is what it
        // solves; it refuses `"hallen-linear"` itself.
        if let TaskResult::Ok { hallen_basis, .. } = &result {
            if let Some(want) = HallenBasis::from_worker_basis(&task.solver_config.basis) {
                if HallenBasis::from_flag(hallen_basis) != Some(want) {
                    return Err(crate::DispatchError::Task(format!(
                        "worker {} answered in the {hallen_basis} Hallén basis and {} was \
                         asked for (FND-504)",
                        self.label(),
                        match want {
                            HallenBasis::Pulse => "pulse",
                            HallenBasis::Linear => "linear",
                        }
                    )));
                }
            }
        }
        // And for the ground (FND-526): the surface wave asked for and not solved, or the
        // reverse. A worker built before the field sends none; it knows only the
        // reflection coefficient, and refuses to be asked for anything else.
        if let TaskResult::Ok { ground_solved, .. } = &result {
            let asked = task.solver_config.ground_model.as_str();
            let answers = match ground_solved.as_str() {
                "none" => true,
                "" | "rcm" => asked != "sommerfeld",
                other => asked == "sommerfeld" && other.starts_with("sommerfeld-"),
            };
            if !answers {
                return Err(crate::DispatchError::Task(format!(
                    "worker {} solved the ground as '{ground_solved}' and '{asked}' was asked \
                     for (FND-526)",
                    self.label()
                )));
            }
        }
        Ok(result)
    }

    /// Gracefully shut down this worker.
    fn shutdown(self) {
        match self {
            WorkerHandle::Local(h) => {
                h.shutdown().ok();
            }
            WorkerHandle::Ssh(h) => {
                h.shutdown().ok();
            }
        }
    }

    /// Return a human-readable label for this worker.
    fn label(&self) -> String {
        match self {
            WorkerHandle::Local(h) => h.label(),
            WorkerHandle::Ssh(h) => h.label(),
        }
    }
}

/// One dispatch outcome: the worker's result plus the label of the worker that
/// served it, or the reason it could not be served.
pub type DispatchOutcome = Result<(TaskResult, String), String>;

/// A round-robin pool of worker handles.
///
/// Workers are created via [`WorkerPool::new_local`] (N local subprocesses)
/// or [`WorkerPool::new_ssh_skip_failures`] (the reachable SSH workers from a
/// config file). A fail-fast `new_ssh` existed with no caller anywhere, its
/// error path untested; it was removed (FND-073).
/// Dispatch picks the next worker in sequence; if a worker fails the error
/// is returned immediately (no automatic retry).
pub struct WorkerPool {
    workers: Vec<WorkerHandle>,
    next_worker: usize,
}

impl WorkerPool {
    /// Create a pool of N local workers.
    ///
    /// Each worker runs `fnec worker --stdio` as a subprocess of `binary`.
    /// Returns an error if any worker fails to spawn.
    pub fn new_local(count: usize, binary: &str) -> Result<Self, String> {
        let mut workers = Vec::with_capacity(count);
        for i in 0..count {
            let handle = LocalWorkerHandle::spawn(binary)
                .map_err(|e| format!("failed to spawn local worker {i}/{count}: {e}"))?;
            workers.push(WorkerHandle::Local(handle));
        }
        Ok(Self {
            workers,
            next_worker: 0,
        })
    }

    /// Create a pool of SSH workers, skipping entries that fail to connect.
    ///
    /// Failures are printed to stderr.  Returns an empty pool if all entries fail.
    pub fn new_ssh_skip_failures(entries: &[HostEntry]) -> Self {
        let workers: Vec<WorkerHandle> = entries
            .iter()
            .filter_map(|entry| match SshWorkerHandle::connect(entry) {
                Ok(h) => Some(WorkerHandle::Ssh(h)),
                Err(e) => {
                    eprintln!(
                        "warning: failed to connect to worker '{}': {e}",
                        entry.hostname
                    );
                    None
                }
            })
            .collect();
        Self {
            workers,
            next_worker: 0,
        }
    }

    /// Set the answer deadline on every worker in the pool.
    ///
    /// Injected rather than read from an environment variable: a test needs
    /// milliseconds where production wants minutes, and an env var would be a
    /// second way to configure it and a way for one test to leak into another.
    pub fn set_deadline(&mut self, deadline: std::time::Duration) {
        for w in &mut self.workers {
            match w {
                WorkerHandle::Local(h) => h.set_deadline(deadline),
                WorkerHandle::Ssh(h) => h.set_deadline(deadline),
            }
        }
    }

    /// Kill the first `n` workers' subprocesses without removing their handles.
    ///
    /// For tests only, and it exists to make ONE distinction testable: a worker
    /// killed this way is gone before a task reaches it, so the write fails and
    /// the fault is `Unreachable` rather than "died holding". That is the
    /// difference the retry budget turns on, and without a way to produce it
    /// deliberately the control test could not be written.
    pub fn kill_for_test(&mut self, n: usize) {
        for w in self.workers.iter_mut().take(n) {
            match w {
                WorkerHandle::Local(h) => h.kill_for_test(),
                WorkerHandle::Ssh(_) => {}
            }
        }
    }

    /// Returns the number of workers in the pool.
    pub fn len(&self) -> usize {
        self.workers.len()
    }

    /// Returns true if the pool has no workers.
    pub fn is_empty(&self) -> bool {
        self.workers.is_empty()
    }

    /// Dispatch a task to the next worker in round-robin order.
    ///
    /// Returns the worker's label on success, or an error description on failure.
    /// If a worker fails, subsequent calls skip it (the pool removes failed workers).
    pub fn dispatch(&mut self, task: &TaskMessage) -> DispatchOutcome {
        self.dispatch_with_strikes(task, 0)
    }

    /// How many workers may die HOLDING one task before the task is blamed.
    ///
    /// Not zero, because a genuinely transient disconnect should not lose work;
    /// not unlimited, because a task that kills workers deterministically would
    /// walk the whole pool and end it. The design doc has specified "retries the
    /// task once on a different node" all along — this makes that true rather
    /// than prose (FND-102).
    ///
    /// Only `Worker` faults count. An `Unreachable` worker never received the
    /// task, so the task is not implicated and may keep looking for a live one —
    /// which is what lets a healthy task get past three dead hosts.
    pub const MAX_DIED_HOLDING: u32 = 2;

    fn dispatch_with_strikes(&mut self, task: &TaskMessage, mut strikes: u32) -> DispatchOutcome {
        if self.workers.is_empty() {
            return Err("worker pool is empty — no workers available".to_string());
        }

        // Try from next_worker until we find one that works or exhaust the pool.
        let initial_len = self.workers.len();
        let mut idx = self.next_worker % initial_len;

        for _ in 0..initial_len {
            if self.workers.is_empty() {
                break;
            }
            idx %= self.workers.len();
            let label = self.workers[idx].label();
            match self.workers[idx].dispatch(task) {
                Ok(result) => {
                    self.next_worker = (idx + 1) % self.workers.len();
                    return Ok((result, label));
                }
                // A task fault says nothing about the worker's health, so the
                // worker stays and the failure is returned for THIS task only.
                // Treating the two alike meant one negative-resistance frequency
                // -- whose infinite VSWR the controller could not parse -- evicted
                // every host in the pool, one dispatch at a time, and every
                // remaining frequency then failed with "all workers in pool
                // failed" (FND-117).
                Err(crate::DispatchError::Task(e)) => {
                    self.next_worker = (idx + 1) % self.workers.len();
                    return Err(format!("worker '{label}' returned an unusable result: {e}"));
                }
                // Never received the task, so the task is not implicated: evict
                // and keep looking, without spending a strike.
                Err(crate::DispatchError::Unreachable(e)) => {
                    eprintln!("warning: worker '{label}' unreachable, removing from pool: {e}");
                    self.workers.remove(idx);
                }
                // Died holding it. The task may be why, so it gets a strike, and
                // when it runs out the POOL is kept and the task is blamed.
                Err(crate::DispatchError::Worker(e)) => {
                    eprintln!("warning: worker '{label}' failed, removing from pool: {e}");
                    self.workers.remove(idx);
                    strikes += 1;
                    if strikes >= Self::MAX_DIED_HOLDING {
                        self.next_worker = 0;
                        return Err(format!(
                            "task '{}' has now killed {strikes} workers; refusing to \
                             hand it to any more. The last said: {e}",
                            task.task_id
                        ));
                    }
                }
            }
        }

        Err("all workers in pool failed".to_string())
    }

    /// Dispatch a batch of tasks across all workers **concurrently**, returning
    /// one result per task in the order given.
    ///
    /// [`dispatch`](Self::dispatch) blocks until one worker answers, so driving a
    /// sweep through it leaves every other worker idle: M frequency points across
    /// N workers cost `M × latency` instead of `M/N × latency`. Each worker here
    /// gets a thread and pulls the next task itself, so a fast node takes more work
    /// than a slow one without any scheduling policy.
    ///
    /// Failure handling matches `dispatch`: a worker that errors is removed from
    /// the pool, and the task it was holding is retried on a survivor rather than
    /// lost. Only when every worker is gone does a task come back as an error.
    ///
    /// Results are indexed by task, so output order does not depend on which
    /// worker finished first. Which worker *served* a given task does — the label
    /// in the returned tuple is a diagnostic, not a stable contract.
    pub fn dispatch_batch(&mut self, tasks: &[TaskMessage]) -> Vec<DispatchOutcome> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Mutex;

        let n = tasks.len();
        if n == 0 {
            return Vec::new();
        }
        if self.workers.is_empty() {
            return (0..n)
                .map(|_| Err("worker pool is empty — no workers available".to_string()))
                .collect();
        }

        let cursor = AtomicUsize::new(0);
        let slots: Mutex<Vec<Option<DispatchOutcome>>> = Mutex::new((0..n).map(|_| None).collect());
        // Tasks whose worker died mid-flight; retried on a survivor below.
        // `(task index, strikes already against it)`.
        let orphaned: Mutex<Vec<(usize, u32)>> = Mutex::new(Vec::new());
        let survivors: Mutex<Vec<WorkerHandle>> = Mutex::new(Vec::new());

        let workers = std::mem::take(&mut self.workers);
        std::thread::scope(|scope| {
            for mut worker in workers {
                let (cursor, slots, orphaned, survivors) = (&cursor, &slots, &orphaned, &survivors);
                scope.spawn(move || {
                    loop {
                        let i = cursor.fetch_add(1, Ordering::Relaxed);
                        if i >= n {
                            survivors.lock().expect("survivors lock").push(worker);
                            return;
                        }
                        let label = worker.label();
                        match worker.dispatch(&tasks[i]) {
                            Ok(result) => {
                                slots.lock().expect("slots lock")[i] = Some(Ok((result, label)));
                            }
                            // Same taxonomy as `dispatch`, and it must be here
                            // too: the batch path is the one a sweep actually
                            // uses, so a single unusable result would otherwise
                            // take out a worker per bad frequency (FND-117).
                            // Not retried, either — a task fault is
                            // deterministic, so a retry just fails again.
                            Err(crate::DispatchError::Task(e)) => {
                                slots.lock().expect("slots lock")[i] = Some(Err(format!(
                                    "worker '{label}' returned an unusable result: {e}"
                                )));
                            }
                            // Never received it: this worker is gone but the
                            // task is not implicated, so it goes back in the
                            // queue with no strike against it.
                            Err(crate::DispatchError::Unreachable(e)) => {
                                eprintln!(
                                    "warning: worker '{label}' unreachable, removing from pool: {e}"
                                );
                                orphaned.lock().expect("orphaned lock").push((i, 0));
                                return;
                            }
                            // Died holding it: the task carries a strike into
                            // the retry below, so a task that kills a worker
                            // here gets ONE more chance, not one per survivor.
                            Err(crate::DispatchError::Worker(e)) => {
                                eprintln!(
                                    "warning: worker '{label}' failed, removing from pool: {e}"
                                );
                                orphaned.lock().expect("orphaned lock").push((i, 1));
                                return;
                            }
                        }
                    }
                });
            }
        });

        self.workers = survivors.into_inner().expect("survivors lock");
        self.next_worker = 0;
        let mut slots = slots.into_inner().expect("slots lock");

        // Retry whatever the dead workers were holding, plus anything they never
        // reached, on the survivors. Sequential: by this point the pool is smaller
        // and this is the exceptional path.
        let orphaned: Vec<(usize, u32)> = orphaned.into_inner().expect("orphaned lock");
        // Carry each task's strikes into the retry. Without this the budget
        // resets here, so a task that killed a worker in the batch phase would
        // get a full fresh allowance in the sequential one -- which is the whole
        // drain, just spread over two loops (FND-102).
        let mut strikes: std::collections::HashMap<usize, u32> = std::collections::HashMap::new();
        for (i, s) in &orphaned {
            let e = strikes.entry(*i).or_insert(0);
            *e = (*e).max(*s);
        }
        let mut retry: Vec<usize> = (0..n)
            .filter(|i| slots[*i].is_none() || strikes.contains_key(i))
            .collect();
        retry.sort_unstable();
        retry.dedup();
        for i in retry {
            let already = strikes.get(&i).copied().unwrap_or(0);
            slots[i] = Some(self.dispatch_with_strikes(&tasks[i], already));
        }

        slots
            .into_iter()
            .map(|s| s.unwrap_or_else(|| Err("task was never dispatched".to_string())))
            .collect()
    }

    /// Shut down all workers gracefully.
    pub fn shutdown_all(mut self) {
        for w in self.workers.drain(..) {
            w.shutdown();
        }
    }
}

impl Drop for WorkerPool {
    fn drop(&mut self) {
        for w in self.workers.drain(..) {
            w.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_pool_dispatch_fails() {
        let mut pool = WorkerPool {
            workers: vec![],
            next_worker: 0,
        };
        let task = TaskMessage {
            task_id: "t".into(),
            deck_hash: "x".into(),
            deck_b64: String::new(),
            solver_config: crate::protocol::WorkerSolverConfig {
                basis: "hallen".into(),
                ground_model: "none".into(),
                exec: "cpu".into(),
            },
            frequency_hz: 14.0e6,
        };
        assert!(pool.dispatch(&task).is_err());
    }

    #[test]
    fn empty_pool_len() {
        let pool = WorkerPool {
            workers: vec![],
            next_worker: 0,
        };
        assert!(pool.is_empty());
        assert_eq!(pool.len(), 0);
    }

    #[test]
    fn new_local_nonexistent_binary_returns_error() {
        let result = WorkerPool::new_local(1, "/nonexistent/fnec-binary");
        assert!(result.is_err(), "expected Err, got Ok");
    }

    #[test]
    fn new_local_zero_workers_returns_empty() {
        let pool = WorkerPool::new_local(0, "fnec").unwrap();
        assert!(pool.is_empty());
        assert_eq!(pool.len(), 0);
    }

    #[test]
    fn new_local_multiple_with_nonexistent_binary_returns_error() {
        let result = WorkerPool::new_local(3, "/nonexistent/fnec-binary");
        assert!(result.is_err(), "expected Err, got Ok");
    }
}
