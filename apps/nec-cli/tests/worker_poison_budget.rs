// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-102 — one task that kills workers must not kill the pool.
//!
//! A worker that dies holding a task looks to the controller like a dropped
//! connection, so the task was resent to the next worker, and the next, until
//! the pool was empty and every remaining task failed with "all workers in pool
//! failed". The design doc has specified "retries the task once on a different
//! node" all along; it was prose.
//!
//! The distinction that makes the budget safe is *when* the worker died. One
//! that was never reachable did not receive the task, so the task is not
//! implicated and may keep looking for a live worker — that is what lets a
//! healthy task get past dead hosts. Only a worker that died **holding** the
//! task counts against it.
//!
//! Own test binary, per the ETXTBSY analysis in `worker_task_fault.rs`.

use nec_worker::WorkerPool;
use std::io::Write;

mod common;

/// A worker that answers normally, except that a task whose id contains
/// `poison` makes it exit without a word — a deterministic crash holding that
/// task, which is exactly the shape that drained the pool. Its answers name the
/// task and its frequency, which the controller pairs them by (FND-326).
fn poison_stub() -> (common::TempDir, std::path::PathBuf) {
    let dir = common::TempDir::new("poison");
    let staged = dir.join("stub.staging");
    let path = dir.join("poison-worker.sh");
    {
        let mut f = std::fs::File::create(&staged).expect("create stub");
        f.write_all(
            b"#!/bin/sh\n\
              while IFS= read -r line; do\n\
                case \"$line\" in\n\
                  *shutdown*) exit 0 ;;\n\
                  *poison*)   exit 1 ;;\n\
                esac\n\
                id=$(printf '%s' \"$line\" | sed 's/.*\"task_id\":\"\\([^\"]*\\)\".*/\\1/')\n\
                printf '{\"status\":\"ok\",\"task_id\":\"%s\",\"frequency_hz\":14200000.0,\"impedance\":{\"re_ohm\":50.0,\"im_ohm\":0.0},\"vswr_50\":1.0,\"feedpoint_current_mag\":1.0,\"feedpoint_current_phase_deg\":0.0,\"mesh\":\"end-run-and-step-cuts-laid-tapers\"}\\n' \"$id\"\n\
              done\n",
        )
        .expect("write stub");
        f.sync_all().expect("sync stub");
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o755))
            .expect("chmod stub");
    }
    std::fs::rename(&staged, &path).expect("stage stub into place");
    (dir, path)
}

/// Spawn a pool, retrying while the stub reads as "Text file busy".
///
/// `ETXTBSY` is a *transient* consequence of a fork elsewhere in this process:
/// `cargo test` runs a binary's tests as threads, and a sibling that forks while
/// our stub's descriptor is open for writing hands the child a writable
/// reference to it, which Linux refuses to exec until that child reaches its own
/// exec. It clears within milliseconds and cannot be closed by ordering our own
/// writes, because the offending descriptor belongs to somebody else's fork.
///
/// The alternative is one exec'ing test per test binary, which is what
/// `worker_task_fault.rs` does. That works but does not scale: this file has two
/// tests that must both exec, and splitting every such pair is a lot of binaries
/// to protect against a race that a bounded retry answers directly.
fn spawn_pool_retrying(count: usize, binary: &str) -> WorkerPool {
    for _ in 0..200 {
        match WorkerPool::new_local(count, binary) {
            Ok(pool) => return pool,
            Err(e) if e.contains("Text file busy") => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(e) => panic!("spawn stubs: {e}"),
        }
    }
    panic!("stub stayed 'Text file busy' for 2s, which is no longer a fork race");
}

fn task(id: &str) -> nec_worker::TaskMessage {
    nec_worker::TaskMessage {
        task_id: id.to_string(),
        deck_hash: "h".to_string(),
        deck_b64: "Q0UKRU4K".to_string(),
        solver_config: nec_worker::WorkerSolverConfig {
            basis: "hallen".to_string(),
            ground_model: "none".to_string(),
            exec: "cpu".to_string(),
        },
        frequency_hz: 14.2e6,
    }
}

#[cfg(unix)]
#[test]
fn a_poison_task_is_blamed_before_it_empties_the_pool() {
    let (stub_dir, stub) = poison_stub();
    let mut pool = spawn_pool_retrying(4, stub.to_str().expect("path"));
    assert_eq!(pool.len(), 4, "setup");

    let out = pool.dispatch(&task("poison-1"));
    let remaining = pool.len();
    pool.shutdown_all();
    drop(stub_dir);

    let err = out.expect_err("a task that kills every worker it touches must fail");
    assert!(
        err.contains("killed") && err.contains("refusing"),
        "the failure must blame the TASK, not report an empty pool: {err}"
    );
    // The point of the budget: workers are left for the rest of the run. Before
    // it, this was 0 and every later task failed with "all workers in pool
    // failed".
    assert_eq!(
        remaining,
        4 - WorkerPool::MAX_DIED_HOLDING as usize,
        "only the budgeted number of workers may die for one task"
    );
}

/// The control, and the reason the budget keys on *died holding* rather than on
/// any failure: a healthy task must still be able to walk past dead workers.
///
/// Without the `Unreachable` distinction this test fails — a pool whose first
/// workers are unreachable would spend the task's strikes on them and blame a
/// task that nothing has even run yet.
#[cfg(unix)]
#[test]
fn a_healthy_task_still_gets_past_workers_that_were_never_reachable() {
    let (stub_dir, stub) = poison_stub();
    let mut pool = spawn_pool_retrying(3, stub.to_str().expect("path"));
    // Kill two workers outright, so they are gone before the task arrives: the
    // write fails, which is `Unreachable`, not `died holding`.
    pool.kill_for_test(2);

    let out = pool.dispatch(&task("healthy-1"));
    pool.shutdown_all();
    drop(stub_dir);

    assert!(
        out.is_ok(),
        "a healthy task must reach the one live worker, not be blamed for the \
         dead ones: {out:?}"
    );
}

/// FND-244: a worker that stops READING is the never-delivered case too. The
/// first two workers the task reaches stop reading after one byte, and the task
/// line is padded past the pipe buffer, so its write cannot complete on them: the
/// write times out, which is `Unreachable` — the task was never delivered, so it is
/// not blamed and walks on to the third worker, which answers. Classified as a
/// worker that died holding the task, it would spend both strikes on the two and
/// fail with "has now killed 2 workers".
///
/// The roles are taken when the task ARRIVES, not at spawn (FND-275). Taken at
/// spawn, by a `mkdir` race, they failed 11 runs in 20: the pool tries workers in
/// spawn order but the processes start in any order, so the answering worker was
/// often second; and uutils' `mkdir` (this host's) lets two racers both succeed,
/// so 2 of 3 took one marker and none answered. The pool writes to one worker at
/// a time, so the first byte reaches them in dispatch order, and the shell's own
/// `set -C` exclusive create hands out the two wedge tickets.
#[cfg(unix)]
#[test]
fn a_task_whose_write_stalls_is_not_blamed_for_it() {
    let (stub_dir, stub) = poison_stub();
    let wedging = stub.with_file_name("wedging-worker.sh");
    // The third answers with awk, which reads a 2 MiB line at once where the
    // shell's `read` takes it a byte at a time; `-W interactive` because mawk
    // otherwise waits to fill its input buffer before acting on a line (gawk
    // ignores the flag).
    let answer = stub.with_file_name("answer.awk");
    std::fs::write(
        &answer,
        r#"/shutdown/ { exit }
{ match($0, /"task_id":"[^"]*"/); id = substr($0, RSTART + 11, RLENGTH - 12)
  print "{\"status\":\"ok\",\"task_id\":\"" id "\",\"frequency_hz\":14200000.0,\"impedance\":{\"re_ohm\":50.0,\"im_ohm\":0.0},\"vswr_50\":1.0,\"feedpoint_current_mag\":1.0,\"feedpoint_current_phase_deg\":0.0,\"mesh\":\"end-run-and-step-cuts-laid-tapers\"}"; fflush() }
"#,
    )
    .expect("write awk responder");
    {
        let mut f = std::fs::File::create(&wedging).expect("create wedging stub");
        writeln!(
            f,
            "#!/bin/sh\n\
             dd bs=1 count=1 of=/dev/null 2>/dev/null\n\
             (set -C; : > \"$0.t1\") 2>/dev/null && exec sleep 300\n\
             (set -C; : > \"$0.t2\") 2>/dev/null && exec sleep 300\n\
             exec awk -W interactive -f \"{}\"",
            answer.display()
        )
        .expect("write wedging stub");
        f.sync_all().expect("sync");
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o755))
            .expect("chmod");
    }
    let mut pool = spawn_pool_retrying(3, wedging.to_str().expect("path"));
    // Long enough that the live worker takes 2 MiB on a loaded host (0.5 s
    // failed under the pre-push suite's parallel load); each worker that stopped
    // reading costs one deadline.
    pool.set_deadline(std::time::Duration::from_secs(5));
    // Past the 64 KiB default pipe buffer and the 1 MiB most a child can raise
    // it to, under the worker's own 4 MiB line limit.
    let mut big = task("healthy-long");
    big.deck_b64 = "Q".repeat(2 * 1024 * 1024);
    let out = pool.dispatch(&big);
    let remaining = pool.len();
    pool.shutdown_all();
    drop(stub_dir);

    assert!(
        out.is_ok(),
        "a task never delivered must not be blamed for the workers that stopped reading: {out:?}"
    );
    assert_eq!(remaining, 1, "the two that stopped reading are evicted");
}
