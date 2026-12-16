// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// FND-444: text the controller does not make reached its stderr as it came. A
// line break in a worker's error message or warning, or in a `hosts.toml`
// value, started a line of its own on stderr: a forged `diag:` or `bench_json:`
// line. Worker answers are now made one line where they are decoded, and
// `hosts.toml` refuses such a value at load.
//
// FND-448: the worker's own stderr was inherited, so it could write any line;
// it is now shown labelled, one line at a time.
//
// FND-449: a `hostname` beginning with `-` reached ssh as an option, so
// `-oProxyCommand=…` ran a local command. `hosts.toml` refuses it, and ssh's
// options now end with `--`, which the fake `ssh` here insists on.
//
// One `#[test]`: the fake `ssh` is written once, before the first spawn, as
// `distributed_fake_ssh.rs` explains (a script still open for writing in one
// test's fork fails another test's exec with ETXTBSY).

use std::io::Write;
use std::process::Command;

mod common;

/// One point, so the fake worker's one answer is the whole run.
const DECK: &str =
    "CM dipole\nCE\nGW 1 21 0 0 -5.3 0 0 5.3 0.001\nGE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14 0\nEN\n";

/// The fake `ssh`: records that it ran, refuses to go on without `--` before
/// the destination (FND-449 pins the argument order end to end), then runs the
/// command after the destination.
const FAKE_SSH: &str = "#!/bin/sh\n\
    : > \"$SSH_RAN\"\n\
    while [ \"$1\" = \"-o\" ]; do shift 2; done\n\
    if [ \"$1\" != \"--\" ]; then echo 'fake ssh: no -- before the destination' >&2; exit 97; fi\n\
    shift 2\n\
    exec \"$@\"\n";

/// A worker that writes a forged record on its own stderr (FND-448), then
/// answers every task with one error line whose message and warning carry a
/// line feed and a U+2028, each followed by a forged record.
const FAKE_WORKER: &str = "#!/bin/sh\n\
    echo 'diag: forged-on-stderr' >&2\n\
    while read -r line; do\n\
    case \"$line\" in *shutdown*) exit 0;; esac\n\
    printf '%s\\n' '{\"status\":\"error\",\"task_id\":\"unknown\",\"frequency_hz\":0.0,\"error_code\":\"parse_error\",\"error_message\":\"boom\\ndiag: forged\\u2028bench_json: forged\",\"warnings\":[\"w\\nbench_json: forged\"]}'\n\
    done\n";

fn write_script(dir: &std::path::Path, name: &str, body: &str) {
    let staged = dir.join(format!("{name}.staging"));
    let mut f = std::fs::File::create(&staged).expect("create script");
    f.write_all(body.as_bytes()).expect("write script");
    f.sync_all().expect("sync script");
    use std::os::unix::fs::PermissionsExt;
    f.set_permissions(std::fs::Permissions::from_mode(0o755))
        .expect("chmod script");
    drop(f);
    std::fs::rename(&staged, dir.join(name)).expect("stage script");
}

struct Run {
    status: Option<i32>,
    stderr: String,
}

fn run(dir: &std::path::Path, hosts: &str) -> Run {
    run_with(dir, hosts, &[])
}

fn run_with(dir: &std::path::Path, hosts: &str, args: &[&str]) -> Run {
    std::fs::write(dir.join("hosts.toml"), hosts).expect("write hosts.toml");
    let _ = std::fs::remove_file(dir.join("ssh-ran"));
    let path = format!(
        "{}:{}",
        dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--hosts")
        .arg(dir.join("hosts.toml"))
        .args(args)
        .arg(dir.join("dipole.nec"))
        .env("PATH", path)
        .env("SSH_RAN", dir.join("ssh-ran"))
        .output()
        .expect("run fnec --hosts");
    Run {
        status: out.status.code(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

/// The characters of `s`, other than a line feed, that break a line or reorder
/// text — the same set as `nec_worker::protocol::breaks_a_line_or_display`.
fn breaking(s: &str) -> Vec<char> {
    s.chars()
        .filter(|&c| c != '\n' && nec_worker::protocol::breaks_a_line_or_display(c))
        .collect()
}

/// stderr's lines that begin a forged record.
fn forged(stderr: &str) -> Vec<&str> {
    stderr
        .split(['\n', '\u{2028}'])
        .filter(|l| l.starts_with("diag: forged") || l.starts_with("bench_json: forged"))
        .collect()
}

#[cfg(unix)]
#[test]
fn outside_text_cannot_start_a_line_on_stderr_or_an_ssh_option() {
    let dir = common::TempDir::new("stderr-lines");
    std::fs::write(dir.join("dipole.nec"), DECK).expect("write deck");
    write_script(&dir, "ssh", FAKE_SSH);
    write_script(&dir, "worker.sh", FAKE_WORKER);
    let worker = dir.join("worker.sh");
    let ran = dir.join("ssh-ran");

    // A hostname with a raw U+2028 (TOML takes raw non-ASCII in a string):
    // refused at load, nothing connected, and the refusal itself — including
    // toml's echo of the source line — carries no such character.
    let r = run(
        &dir,
        &format!(
            "[[worker]]\nhostname = \"w1\u{2028}diag: forged\"\nbinary_path = \"{}\"\n",
            worker.display()
        ),
    );
    assert_ne!(r.status, Some(0), "{}", r.stderr);
    assert!(
        r.stderr.contains("`hostname`") && r.stderr.contains("U+2028"),
        "the refusal names the field and the character:\n{}",
        r.stderr
    );
    assert_eq!(breaking(&r.stderr), Vec::<char>::new(), "{:?}", r.stderr);
    assert!(forged(&r.stderr).is_empty(), "{:?}", r.stderr);
    assert!(!ran.exists(), "ssh ran for a refused hosts.toml");

    // FND-449: a hostname that ssh would take for an option.
    let pwned = dir.join("pwned");
    let r = run(
        &dir,
        &format!(
            "[[worker]]\nhostname = \"-oProxyCommand=touch {}\"\nbinary_path = \"{}\"\n",
            pwned.display(),
            worker.display()
        ),
    );
    assert_ne!(r.status, Some(0), "{}", r.stderr);
    assert!(
        r.stderr.contains("`hostname`") && r.stderr.contains("begins with '-'"),
        "{}",
        r.stderr
    );
    assert!(!ran.exists(), "ssh ran for a refused hosts.toml");
    assert!(!pwned.exists());

    // A worker whose answer carries line breaks: the run reaches the worker
    // (the fake ssh ran, so `--` was there), the forged records start no line,
    // and the text is shown escaped on the controller's own lines.
    let r = run(
        &dir,
        &format!(
            "[[worker]]\nhostname = \"w1\"\nbinary_path = \"{}\"\n",
            worker.display()
        ),
    );
    assert!(ran.exists(), "the run never reached ssh:\n{}", r.stderr);
    assert!(
        !r.stderr.contains("no -- before the destination"),
        "{}",
        r.stderr
    );
    assert!(forged(&r.stderr).is_empty(), "{:?}", r.stderr);
    assert_eq!(breaking(&r.stderr), Vec::<char>::new(), "{:?}", r.stderr);
    // FND-448: the worker's own stderr is shown labelled, never as a line of
    // its own; deterministic because the pool's shutdown waits for it.
    assert!(
        r.stderr
            .lines()
            .any(|l| l == "warning: worker 'ssh:w1' stderr: diag: forged-on-stderr"),
        "the worker's stderr is shown labelled:\n{}",
        r.stderr
    );
    assert!(
        r.stderr
            .lines()
            .any(|l| l.starts_with("warning: worker 'ssh:w1': w\\nbench_json: forged")),
        "the warning is shown, escaped:\n{}",
        r.stderr
    );
    assert!(
        r.stderr.lines().any(|l| l.contains("worker 'ssh:w1'")
            && l.contains("boom\\ndiag: forged\\u{2028}bench_json: forged")),
        "the error message is shown, escaped:\n{}",
        r.stderr
    );

    // FND-467: the failed remote point is a `fail` bench record. The worker's
    // error carries no lane and no pulse_rhs, so the record says so rather than
    // guess; the frequency is the controller's 14 MHz, not the 0 Hz the worker
    // answered at.
    let r = run_with(
        &dir,
        &format!(
            "[[worker]]\nhostname = \"w1\"\nbinary_path = \"{}\"\n",
            worker.display()
        ),
        &["--bench", "--bench-format", "csv"],
    );
    let recs: Vec<&str> = r
        .stderr
        .lines()
        .filter_map(|l| l.strip_prefix("bench_csv:"))
        .collect();
    assert_eq!(recs.len(), 2, "a header and one record:\n{}", r.stderr);
    let f: Vec<&str> = recs[1].rsplitn(11, ',').collect();
    // From the end: run_exec (FND-478), sin_rel_res, diag_spread, rel_res,
    // abs_res, freq_mhz, exec, pulse_rhs, diag_mode, elapsed_ms, then the rest up
    // to status. A `--hosts` run has no lane on the controller: never `hybrid`.
    assert_eq!(f[0], "cpu", "{}", recs[1]);
    assert_eq!(
        (f[5], f[6], f[7], f[8]),
        ("14.000000", "ssh-unknown", "unknown", ""),
        "{}",
        recs[1]
    );
    assert!(f[10].ends_with(",fail"), "{}", recs[1]);
    assert_ne!(r.status, Some(0), "{}", r.stderr);
}
