// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Worker pool — manages a set of local and/or SSH workers.
//!
//! [`WorkerPool`] provides a unified dispatch interface across N workers
//! (local subprocesses or SSH-backed remote processes).  Tasks are assigned
//! round-robin to the next available worker.

use crate::controller::LocalWorkerHandle;
use crate::hosts::HostEntry;
use crate::protocol::{ErrorCode, TaskMessage, TaskResult, WorkerSolverConfig};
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
    fn dispatch(&mut self, task: &TaskMessage) -> Result<TaskResult, crate::DispatchError> {
        let result = match self {
            WorkerHandle::Local(h) => h.dispatch(task),
            WorkerHandle::Ssh(h) => h.dispatch(task),
        }?;
        match another_version(&task.solver_config, &result) {
            Some(why) => Err(crate::DispatchError::AnotherVersion(why)),
            None => Ok(result),
        }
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

/// What in `result` shows a worker of another version, which would answer every task with
/// the configuration `asked` so, and what to do about it. `None` for an answer, and for the
/// refusal of a deck.
///
/// A result on a mesh other than this build's — an fnec from before the free-end refinement
/// (FND-227), whose result carries no `mesh` — is no answer: a pool of mixed versions would
/// otherwise blend two discretisations of one deck into one sweep. The same for the Hallén
/// basis (FND-504) and for the ground (FND-526).
fn another_version(asked: &WorkerSolverConfig, result: &TaskResult) -> Option<String> {
    let install = "install the same fnec on it";
    let (mesh, hallen_basis, ground_solved) = match result {
        TaskResult::Ok {
            mesh,
            hallen_basis,
            ground_solved,
            ..
        } => (mesh, hallen_basis, ground_solved),
        TaskResult::Error {
            error_code: ErrorCode::UnsupportedConfig,
            error_message,
            ..
        } => {
            let keep = refused_request(asked, error_message)?;
            return Some(format!("{error_message}; {install}{keep}"));
        }
        TaskResult::Error { .. } => return None,
    };
    if mesh != crate::protocol::MESH {
        return Some(format!(
            "it solved on a different mesh ({}) than this fnec ({}); {install}",
            if mesh.is_empty() {
                "unrefined free ends"
            } else {
                mesh.as_str()
            },
            crate::protocol::MESH
        ));
    }
    // An old worker's reply has no field and reads `"pulse"`, which is what it solves.
    if let Some(want) = HallenBasis::from_worker_basis(&asked.basis) {
        if HallenBasis::from_flag(hallen_basis) != Some(want) {
            return Some(format!(
                "it answered in the {hallen_basis} Hallén basis and {} was asked for; {install}",
                match want {
                    HallenBasis::Pulse => "pulse",
                    HallenBasis::Linear => "linear",
                }
            ));
        }
    }
    // The surface wave asked for and not solved, or the reverse. A worker built before the
    // field sends none: it knows only the reflection coefficient.
    let ground = asked.ground_model.as_str();
    let answers = match ground_solved.as_str() {
        "none" => true,
        "" | "rcm" => ground != "sommerfeld",
        other => ground == "sommerfeld" && other.starts_with("sommerfeld-"),
    };
    (!answers).then(|| {
        format!("it solved the ground as '{ground_solved}' and '{ground}' was asked for; {install}")
    })
}

/// Whether `message` is a worker's refusal of the request `asked` itself, whatever the deck,
/// and the option that keeps such a worker in use, if there is one.
///
/// By the sentences: a worker of v0.26.0 knows no linear basis and one of v0.27.1 no surface
/// wave, and a code of their own is what neither can send. A refusal of the deck, or of a
/// combination this version knows, begins otherwise.
pub(crate) fn refused_request(asked: &WorkerSolverConfig, message: &str) -> Option<&'static str> {
    let message = message
        .strip_prefix("unsupported config: ")
        .unwrap_or(message);
    let WorkerSolverConfig {
        basis,
        ground_model,
        ..
    } = asked;
    if message.starts_with(&format!("basis '{basis}' not supported in worker")) {
        return Some(match HallenBasis::from_worker_basis(basis) {
            Some(HallenBasis::Linear) => ", or use --hallen-basis pulse to keep using it",
            _ => "",
        });
    }
    let ground = format!("solver_config.ground_model = '{ground_model}' is not honoured");
    message
        .starts_with(&ground)
        .then_some(if ground_model == "sommerfeld" {
            ", or use --ground-solver rcm to keep using it"
        } else {
            ""
        })
}

fn warn_of_another_version(label: &str, why: &str) {
    eprintln!("warning: worker '{label}' is another version of fnec, removing from pool: {why}");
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
/// Dispatch picks the next worker in sequence.
///
/// One solver configuration a pool: a worker of another version is removed at the first task
/// it answers as such (FND-566), for the tasks of every later configuration too.
pub struct WorkerPool {
    workers: Vec<WorkerHandle>,
    next_worker: usize,
    /// Label and reason of the workers removed as another version.
    other_versions: Vec<(String, String)>,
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
            other_versions: Vec::new(),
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
            other_versions: Vec::new(),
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

    /// The workers removed as another version, each with what showed it and what to do.
    pub fn other_versions(&self) -> &[(String, String)] {
        &self.other_versions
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
            return Err(self.none_left("worker pool is empty — no workers available"));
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
                // Another version answers every task so. The task goes on to the next.
                Err(crate::DispatchError::AnotherVersion(e)) => {
                    warn_of_another_version(&label, &e);
                    self.other_versions.push((label, e));
                    self.workers.remove(idx).shutdown();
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

        Err(self.none_left("all workers in pool failed"))
    }

    /// Why no worker is left: the versions among them, whose warnings say what to do, or
    /// `otherwise`.
    fn none_left(&self, otherwise: &str) -> String {
        if self.other_versions.is_empty() {
            return otherwise.to_string();
        }
        let mut labels: Vec<&str> = self.other_versions.iter().map(|o| o.0.as_str()).collect();
        labels.sort_unstable();
        format!(
            "no worker left (of another version of fnec, see the warnings: {})",
            labels.join(", ")
        )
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
                .map(|_| Err(self.none_left("worker pool is empty — no workers available")))
                .collect();
        }

        let cursor = AtomicUsize::new(0);
        let slots: Mutex<Vec<Option<DispatchOutcome>>> = Mutex::new((0..n).map(|_| None).collect());
        // Tasks whose worker died mid-flight; retried on a survivor below.
        // `(task index, strikes already against it)`.
        let orphaned: Mutex<Vec<(usize, u32)>> = Mutex::new(Vec::new());
        let survivors: Mutex<Vec<WorkerHandle>> = Mutex::new(Vec::new());
        let others: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

        let workers = std::mem::take(&mut self.workers);
        std::thread::scope(|scope| {
            for mut worker in workers {
                let (cursor, slots, orphaned) = (&cursor, &slots, &orphaned);
                let (survivors, others) = (&survivors, &others);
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
                            // Another version: it would refuse the next task as fast
                            // and drain the queue (FND-566). No strike.
                            Err(crate::DispatchError::AnotherVersion(e)) => {
                                warn_of_another_version(&label, &e);
                                others.lock().expect("others lock").push((label, e));
                                orphaned.lock().expect("orphaned lock").push((i, 0));
                                worker.shutdown();
                                return;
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
        self.other_versions
            .extend(others.into_inner().expect("others lock"));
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
            other_versions: Vec::new(),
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

    /// FND-566: the sentences by which a shipped worker refuses a request, verbatim, and
    /// this build's own; none of them by a deck's refusal or in another's words.
    #[test]
    fn a_refused_request_is_told_from_a_refused_deck() {
        let asked = |basis: &str, ground: &str| WorkerSolverConfig {
            basis: basis.to_string(),
            ground_model: ground.to_string(),
            exec: "cpu".to_string(),
        };
        let default = asked("hallen-linear", "sommerfeld");
        let basis = "basis 'hallen-linear' not supported in worker; only 'hallen' is implemented";
        let ground = "solver_config.ground_model = 'sommerfeld' is not honoured: the worker \
                      takes the ground model from the deck's GN card, not from the task";
        for (message, flag) in [
            (basis, "--hallen-basis pulse"),
            (ground, "--ground-solver rcm"),
        ] {
            for m in [
                message.to_string(),
                format!("unsupported config: {message}"),
            ] {
                let keep = refused_request(&default, &m).expect(message);
                assert!(keep.contains(flag), "{keep}");
            }
            // Not what was asked for, or the sentence inside another.
            assert_eq!(refused_request(&asked("hallen", "none"), message), None);
            let within = format!("CM card says: {message}");
            assert_eq!(refused_request(&default, &within), None);
        }
        let refusal = |config: &WorkerSolverConfig, deck: &str| {
            let task = TaskMessage {
                task_id: "t".into(),
                deck_hash: "x".into(),
                deck_b64: crate::encode_deck(deck),
                solver_config: config.clone(),
                frequency_hz: 14.0e6,
            };
            let line = serde_json::to_string(&task).expect("a task");
            match crate::worker::process_task(&line) {
                TaskResult::Error { error_message, .. } => error_message,
                other => panic!("{other:?}"),
            }
        };
        let deck = "CE\nGW 1 21 0 0 5 0 0 15 0.001\nGE 0\nGN 2 0 0 0 13 0.005\n\
                    EX 0 1 11 0 1 0\nEN\n";
        for unknown in [asked("later", "none"), asked("hallen", "later")] {
            assert_eq!(
                refused_request(&unknown, &refusal(&unknown, deck)),
                Some("")
            );
        }
        let pulse = asked("hallen", "sommerfeld");
        assert_eq!(refused_request(&pulse, &refusal(&pulse, deck)), None);
        let receives = deck.replace("EX 0 1 11 0 1 0", "EX 1 1 1 0 0 0 0");
        assert_eq!(
            refused_request(&default, &refusal(&default, &receives)),
            None
        );
    }

    #[test]
    fn empty_pool_len() {
        let pool = WorkerPool {
            workers: vec![],
            next_worker: 0,
            other_versions: Vec::new(),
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
