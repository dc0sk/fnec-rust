// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// FND-446: `fnec worker --stdio` took a read error on its task stream for the
// end of it, exited 0 and said nothing. It now says so on stderr and exits 1.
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
