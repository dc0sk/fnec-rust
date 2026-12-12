// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// FND-446: `fnec worker --stdio` took a read error on its task stream for the
// end of it, exited 0 and said nothing. It now says so on stderr and exits 1.
// FND-447: the same for a write error on its answers, which it discarded.
//
// The stdin here is a directory: `open(2)` on one succeeds and `read(2)` fails
// with EISDIR, which is a real read error on the real stdin path, with no
// fault injection.

#![cfg(target_os = "linux")]

use std::process::{Command, Stdio};

#[test]
fn a_worker_whose_stdin_cannot_be_read_says_so_and_exits_1() {
    let dir = std::fs::File::open(env!("CARGO_MANIFEST_DIR")).expect("open a directory");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["worker", "--stdio"])
        .stdin(Stdio::from(dir))
        .output()
        .expect("run fnec worker");
    let stderr = String::from_utf8_lossy(&out.stderr);
    // Exactly 1, never 255: the SSH handle reads a 255 from the remote side as
    // ssh not reaching the host, which spends no strike
    // (`ssh_worker::who_closed_it`), and a worker that died is not that.
    assert_eq!(out.status.code(), Some(1), "stderr: {stderr}");
    assert!(
        stderr.contains("error: fnec worker: reading the task stream failed (")
            && stderr.contains("the worker stops here"),
        "stderr: {stderr}"
    );
    // Nothing on the protocol stream: an "unknown" error line would be taken as
    // the answer of the task in flight (FND-326).
    assert!(
        out.stdout.is_empty(),
        "stdout: {}",
        String::from_utf8_lossy(&out.stdout)
    );
}

/// FND-447: a worker whose answers cannot be written says so and exits 1. It
/// discarded every write error, so it read and solved task after task with the
/// answers going nowhere. stdout is `/dev/full`: every write fails with ENOSPC,
/// which a Rust stdout reports (a read-only fd's EBADF it swallows, so that is
/// no test). The flush half is held by the unit test in `worker.rs` only: on a
/// real stdout the error surfaces in the write and the flush returns `Ok`.
#[test]
fn a_worker_whose_answers_cannot_be_written_says_so_and_exits_1() {
    use std::io::Write;
    let full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .expect("open /dev/full");
    let mut child = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["worker", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::from(full))
        .stderr(Stdio::piped())
        .spawn()
        .expect("run fnec worker");
    // One line the worker answers (with an error line: it names no deck), then
    // the end of input. The write may fail with EPIPE once the worker has
    // stopped; the exit status is what is asserted.
    let mut stdin = child.stdin.take().expect("stdin");
    let _ = stdin.write_all(b"{\"task_id\":\"t1\"}\n{\"task_id\":\"t2\"}\n");
    drop(stdin);
    let out = child.wait_with_output().expect("wait for fnec worker");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "stderr: {stderr}");
    assert!(
        stderr.contains("error: fnec worker: writing an answer failed (")
            && stderr.contains("the worker stops here"),
        "stderr: {stderr}"
    );
}
