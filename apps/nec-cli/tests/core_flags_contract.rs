use std::path::PathBuf;
use std::process::Command;

mod common;

use common::{TempDeck, TempDir};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture_deck(name: &str) -> PathBuf {
    workspace_root().join("corpus").join(name)
}

fn run_fnec(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .current_dir(workspace_root())
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec: {e}"))
}

#[test]
fn missing_solver_value_reports_contract_error_and_usage() {
    let output = run_fnec(&["--solver"]);
    assert_eq!(output.status.code(), Some(2));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Usage: fnec [--solver <hallen|pulse|continuity|sinusoidal|mpie>]"),
        "missing usage contract in stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("missing value after --solver"),
        "missing parse error detail in stderr:\n{stderr}"
    );
}

#[test]
fn invalid_solver_value_reports_contract_error_and_usage() {
    let output = run_fnec(&[
        "--solver",
        "bogus",
        fixture_deck("dipole-freesp-51seg.nec").to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(2));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("invalid --solver value 'bogus'"),
        "missing invalid solver detail in stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("expected: hallen|pulse|continuity|sinusoidal"),
        "missing expected solver values in stderr:\n{stderr}"
    );
}

#[test]
fn missing_pulse_rhs_value_reports_contract_error_and_usage() {
    let output = run_fnec(&["--pulse-rhs"]);
    assert_eq!(output.status.code(), Some(2));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("missing value after --pulse-rhs"),
        "missing pulse-rhs parse error in stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("expected: raw|nec2"),
        "missing expected pulse-rhs values in stderr:\n{stderr}"
    );
}

#[test]
fn invalid_pulse_rhs_value_reports_contract_error_and_usage() {
    let output = run_fnec(&[
        "--pulse-rhs",
        "bogus",
        fixture_deck("dipole-freesp-51seg.nec").to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(2));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("invalid --pulse-rhs value 'bogus'"),
        "missing invalid pulse-rhs detail in stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("expected: raw|nec2"),
        "missing expected pulse-rhs values in stderr:\n{stderr}"
    );
}

#[test]
fn invalid_exec_value_reports_contract_error_and_usage() {
    let output = run_fnec(&[
        "--exec",
        "bogus",
        fixture_deck("dipole-freesp-51seg.nec").to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(2));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("invalid --exec value 'bogus'"),
        "missing invalid-value detail in stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("expected: cpu|hybrid|gpu"),
        "missing expected-value hint in stderr:\n{stderr}"
    );
}

#[test]
fn missing_sin_fallback_rel_max_value_reports_contract_error_and_usage() {
    let output = run_fnec(&["--sin-fallback-rel-max"]);
    assert_eq!(output.status.code(), Some(2));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("missing value after --sin-fallback-rel-max"),
        "missing sin-fallback parse error in stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("expected: positive number"),
        "missing expected positive-number hint in stderr:\n{stderr}"
    );
}

#[test]
fn invalid_sin_fallback_rel_max_value_reports_contract_error_and_usage() {
    let output = run_fnec(&[
        "--sin-fallback-rel-max",
        "bogus",
        fixture_deck("dipole-freesp-51seg.nec").to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(2));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("invalid --sin-fallback-rel-max value 'bogus'"),
        "missing invalid sin-fallback detail in stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("expected: positive number"),
        "missing expected positive-number hint in stderr:\n{stderr}"
    );
}

#[test]
fn missing_bench_format_value_reports_contract_error_and_usage() {
    let output = run_fnec(&["--bench-format"]);
    assert_eq!(output.status.code(), Some(2));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("missing value after --bench-format"),
        "missing bench-format parse error in stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("expected: human|csv|json"),
        "missing expected bench-format values in stderr:\n{stderr}"
    );
}

#[test]
fn invalid_bench_format_value_reports_contract_error_and_usage() {
    let output = run_fnec(&[
        "--bench-format",
        "bogus",
        fixture_deck("dipole-freesp-51seg.nec").to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(2));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("invalid --bench-format value 'bogus'"),
        "missing invalid bench-format detail in stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("expected: human|csv|json"),
        "missing expected bench-format values in stderr:\n{stderr}"
    );
}

#[test]
fn unknown_option_reports_contract_error() {
    let output = run_fnec(&["--definitely-not-a-flag"]);
    assert_eq!(output.status.code(), Some(2));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("unknown option: --definitely-not-a-flag"),
        "missing unknown-option error in stderr:\n{stderr}"
    );
}

#[test]
fn unexpected_extra_argument_reports_contract_error() {
    let deck = fixture_deck("dipole-freesp-51seg.nec");
    let output = run_fnec(&[
        "--solver",
        "hallen",
        deck.to_str().unwrap(),
        deck.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(2));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("unexpected extra argument:"),
        "missing extra-argument parse error in stderr:\n{stderr}"
    );
}

#[test]
fn missing_deck_path_reports_contract_error() {
    let output = run_fnec(&["--solver", "hallen", "--pulse-rhs", "nec2"]);
    assert_eq!(output.status.code(), Some(2));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("missing deck path"),
        "missing deck-path parse error in stderr:\n{stderr}"
    );
}

#[test]
fn missing_hosts_value_reports_contract_error() {
    let output = run_fnec(&["--hosts"]);
    assert_eq!(output.status.code(), Some(2));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("missing value after --hosts"),
        "missing --hosts parse error in stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("expected: path to hosts.toml file"),
        "missing expected-path hint in stderr:\n{stderr}"
    );
}

#[test]
fn hosts_nonexistent_file_reports_error() {
    let deck = fixture_deck("dipole-freesp-51seg.nec");
    let missing = TempDir::new("no-hosts");
    let output = run_fnec(&[
        "--hosts",
        missing
            .join("definitely-does-not-exist.toml")
            .to_str()
            .unwrap(),
        deck.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(1));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error:"),
        "expected error in stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("IO error reading hosts config"),
        "expected IO error message in stderr:\n{stderr}"
    );
}

/// FND-150: the hosts file is checked before the deck is refused, so a bad
/// `--hosts` path is reported even for a deck that also has no frequency —
/// it used to be skipped by the frequency refusal and never mentioned.
#[test]
fn a_bad_hosts_path_is_reported_even_when_the_deck_is_refused() {
    let deck = TempDeck::new(
        "no-fr.nec",
        "CE\nGW 1 21 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 11 0 1 0\nEN\n",
    );
    let missing = TempDir::new("no-hosts");
    let output = run_fnec(&[
        "--hosts",
        missing
            .join("definitely-does-not-exist.toml")
            .to_str()
            .unwrap(),
        deck.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("IO error reading hosts config"),
        "the bad --hosts path must be reported:\n{stderr}"
    );
}

/// FND-181: ...and for a deck with no `EX` at all. The undriven-deck check ran
/// before the hosts file was read, so a bad path went unreported, contradicting
/// the comment at that read.
#[test]
fn a_bad_hosts_path_is_reported_even_for_an_undriven_deck() {
    let deck = TempDeck::new(
        "no-ex.nec",
        "CE\nGW 1 21 0 0 -5 0 0 5 0.001\nGE 0\nFR 0 1 0 0 14.2 0\nEN\n",
    );
    let missing = TempDir::new("no-hosts");
    let output = run_fnec(&[
        "--hosts",
        missing
            .join("definitely-does-not-exist.toml")
            .to_str()
            .unwrap(),
        deck.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("IO error reading hosts config"),
        "the bad --hosts path must be reported:\n{stderr}"
    );
}

#[test]
fn all_core_flags_combination_runs_successfully() {
    let deck = fixture_deck("dipole-freesp-51seg.nec");
    let output = run_fnec(&[
        "--solver",
        "hallen",
        "--pulse-rhs",
        "raw",
        "--exec",
        "cpu",
        "--bench-format",
        "json",
        deck.to_str().unwrap(),
    ]);

    assert!(
        output.status.success(),
        "fnec failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("FNEC FEEDPOINT REPORT"),
        "expected report header in stdout, got:\n{stdout}"
    );
}

/// The commit `--version` must name: twelve hex digits of the checkout's HEAD,
/// read by git here, independently of `build.rs`. `None` outside a checkout (a
/// source tarball), where `unknown` is the right answer. Not `FNEC_BUILD_COMMIT`:
/// cargo exports a build script's `rustc-env` values to the test process too, so
/// reading it would compare the build with itself (a sabotaged build.rs answering
/// `unknown` passed that way).
fn expected_commit() -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(workspace_root())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim()[..12].to_string())
}

/// `fnec 0.23.0 (16a7d56c1d2e)`, `(…-dirty)` or `(unknown)`: the version and the
/// commit it was built from. Returns the parenthesised commit.
fn assert_version_line(line: &str, what: &str) -> String {
    let prefix = format!("fnec {} (", env!("CARGO_PKG_VERSION"));
    let commit = line
        .strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix(')'))
        .unwrap_or_else(|| panic!("{what}: not `{prefix}<commit>)`: {line:?}"));
    match expected_commit() {
        // Inside a checkout build.rs had no excuse: `unknown` is a failure, and the
        // hash must be HEAD's. The dirty flag is not compared — a file edited after
        // the build would flake. This binary is the per-package test artefact, not
        // the uplifted `target/…/fnec`, so it cannot see FND-264's stale uplift.
        Some(want) => {
            let hash = commit.strip_suffix("-dirty").unwrap_or(commit);
            assert_eq!(hash, want, "{what}: commit");
        }
        None => assert_eq!(commit, "unknown", "{what}: outside a checkout"),
    }
    commit.to_string()
}

/// FND-169: `--version` used to print the usage text, whose first line reads
/// `fnec <version>`, and exit 2 with "unknown option". A release smoke test took
/// that first line as a version report. The version goes to stdout, alone, with
/// exit 0 — and a script can tell it from an error. It names the commit the binary
/// was built from, so a quoted figure can be traced to its build (FND-264).
#[test]
fn version_flag_prints_the_version_alone_and_exits_zero() {
    for flag in ["--version", "-V"] {
        let output = run_fnec(&[flag]);
        assert_eq!(output.status.code(), Some(0), "{flag}: exit status");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let line = stdout
            .strip_suffix('\n')
            .filter(|l| !l.contains('\n'))
            .unwrap_or_else(|| panic!("{flag}: one line expected: {stdout:?}"));
        assert_version_line(line, flag);
        assert!(
            output.stderr.is_empty(),
            "{flag}: stderr {:?}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// The text report names the same build in its last line, after a blank line, so
/// no line a positional parser reads moves: the report is what a figure is quoted
/// from.
#[test]
fn the_report_header_names_the_build() {
    let output = run_fnec(&[fixture_deck("dipole-freesp-51seg.nec").to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let build = stdout
        .strip_suffix('\n')
        .and_then(|s| s.rsplit_once("\n\n"))
        .and_then(|(_, last)| last.strip_prefix("FNEC_BUILD "))
        .filter(|b| !b.contains('\n'))
        .unwrap_or_else(|| panic!("the last section is not one FNEC_BUILD line:\n{stdout}"));
    let version = String::from_utf8_lossy(&run_fnec(&["--version"]).stdout).into_owned();
    assert_eq!(
        format!("fnec {build}\n"),
        version,
        "report line against --version"
    );
    assert_version_line(&format!("fnec {build}"), "report header");
}

/// Asked-for help is not an error: usage on stdout, exit 0. (It was "unknown
/// option", exit 2, with the usage on stderr — the same defect as FND-169.)
#[test]
fn help_flag_prints_usage_to_stdout_and_exits_zero() {
    for flag in ["--help", "-h"] {
        let output = run_fnec(&[flag]);
        assert_eq!(output.status.code(), Some(0), "{flag}: exit status");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.starts_with(&format!("fnec {} (", env!("CARGO_PKG_VERSION"))),
            "{flag}: stdout must open with the version:\n{stdout}"
        );
        assert!(
            stdout.contains("Usage: fnec [--solver <hallen|pulse|continuity|sinusoidal|mpie>]"),
            "{flag}: usage missing from stdout:\n{stdout}"
        );
        assert!(
            output.stderr.is_empty(),
            "{flag}: stderr {:?}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// `--help` after a subcommand, or after other arguments, is the same answer: that
/// command's usage on stdout, exit 0 (FND-577). It was "unknown option", exit 2, and
/// `worker --help` started the worker. Stdin is held open here, so a command that reads
/// it instead of answering is killed and fails.
#[test]
fn help_after_a_subcommand_prints_its_usage_and_starts_nothing() {
    for (args, usage) in [
        (&["sweep"][..], "Usage: fnec sweep --resonance"),
        (
            &["sweep", "--resonance", "none.toml"],
            "Usage: fnec sweep --resonance",
        ),
        (&["converge"], "Usage: fnec converge"),
        (&["project"], "Usage: fnec project convert"),
        (&["project", "convert"], "Usage: fnec project convert"),
        (&["taper"], "Usage: fnec taper --sections"),
        (&["taper", "--sections"], "Usage: fnec taper --sections"),
        (&["match"], "Usage: fnec match --z"),
        (&["worker"], "Usage: fnec worker --stdio"),
        (&["worker", "--stdio"], "Usage: fnec worker --stdio"),
        (&["calibrate"], "Usage: fnec calibrate"),
        (&["nec2d-kernel"], "Usage: fnec nec2d-kernel"),
        (&["no-such-deck.nec"], "Usage: fnec [--solver"),
    ] {
        for flag in ["--help", "-h"] {
            let mut child = Command::new(env!("CARGO_BIN_EXE_fnec"))
                .args(args)
                .arg(flag)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .expect("fnec starts");
            let held = child.stdin.take();
            let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while child.try_wait().expect("wait").is_none() {
                if std::time::Instant::now() > end {
                    child.kill().expect("kill");
                    panic!("{args:?} {flag}: still running, it waits on stdin");
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            drop(held);
            let out = child.wait_with_output().expect("output");
            let text = String::from_utf8_lossy(&out.stdout);
            assert_eq!(out.status.code(), Some(0), "{args:?} {flag}: {out:?}");
            assert!(
                text.starts_with(&format!("fnec {} (", env!("CARGO_PKG_VERSION"))),
                "{args:?} {flag}: {text}"
            );
            let second = text.lines().nth(1).unwrap_or("");
            assert!(second.starts_with(usage), "{args:?} {flag}: {text}");
            assert!(out.stderr.is_empty(), "{args:?} {flag}: {out:?}");
        }
    }
    // Control: any other unknown option is still an error.
    for args in [
        &["sweep", "--helps"][..],
        &["converge", "--helps"],
        &["match", "--helps"],
    ] {
        assert_eq!(run_fnec(args).status.code(), Some(2), "{args:?}");
    }
}

/// An argument that is not valid Unicode is a usage error naming it, not a Rust
/// panic: `std::env::args()` exited 101 before anything ran (FND-433). The
/// program's own name is never refused, and a kernel name does not skip the
/// check. Unix only: the bytes are a Unix path's.
#[cfg(unix)]
#[test]
fn a_non_unicode_argument_is_a_usage_error_and_a_non_unicode_program_name_runs() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::process::CommandExt;
    let bad = OsStr::from_bytes(b"bad\xff.nec");
    for arg0 in [None, Some("nec2dxs500")] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
        if let Some(name) = arg0 {
            cmd.arg0(name);
        }
        let out = cmd.arg(bad).output().expect("run fnec");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{arg0:?}: {stderr}");
        assert!(
            stderr.contains("argument 1 is not valid Unicode: \"bad\u{fffd}.nec\""),
            "{arg0:?}: {stderr}"
        );
        assert!(!stderr.contains("panicked"), "{arg0:?}: {stderr}");
    }
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg0(OsStr::from_bytes(b"fnec\xff"))
        .arg("--version")
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(
        String::from_utf8_lossy(&out.stdout).starts_with("fnec "),
        "{stderr}"
    );
}

/// FND-504: `--hallen-basis`'s three usage errors, exit 2 with the usage line.
#[test]
fn the_hallen_basis_flag_has_three_usage_errors() {
    let dipole = fixture_deck("dipole-freesp-51seg.nec");
    let dipole = dipole.to_str().unwrap();
    let cases: [(&[&str], &str); 3] = [
        (
            &["--hallen-basis"],
            "missing value after --hallen-basis (expected: pulse|linear)",
        ),
        (
            &["--hallen-basis", "sinusoidal", dipole],
            "invalid --hallen-basis value 'sinusoidal' (expected: pulse|linear)",
        ),
        (
            &["--solver", "mpie", "--hallen-basis", "pulse", dipole],
            "--hallen-basis applies to --solver hallen only (got --solver mpie)",
        ),
    ];
    for (args, text) in cases {
        let output = run_fnec(args);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{args:?}:\n{stderr}");
        assert!(
            stderr.contains(text),
            "{args:?}: '{text}' missing in\n{stderr}"
        );
        assert!(
            stderr.contains("[--hallen-basis <pulse|linear>]"),
            "{args:?}: the usage line is missing in\n{stderr}"
        );
        assert!(output.stdout.is_empty(), "{args:?}: stdout must be empty");
    }
}

/// FND-504: the text report's `HALLEN_BASIS` section is the one before
/// `FNEC_BUILD`, which stays the last; the `diag:` line's last key is
/// `current_basis`, `n/a` for a solver with no Hallén basis.
#[test]
fn the_hallen_basis_is_printed_before_the_build_line_and_on_the_diag_line() {
    let deck = fixture_deck("dipole-freesp-51seg.nec");
    let output = run_fnec(&[deck.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let sections: Vec<&str> = stdout.trim_end().split("\n\n").collect();
    let n = sections.len();
    assert!(n >= 2, "{stdout}");
    assert!(
        sections[n - 1].starts_with("FNEC_BUILD ") && !sections[n - 1].contains('\n'),
        "FNEC_BUILD is not the last section:\n{stdout}"
    );
    assert_eq!(
        sections[n - 2],
        "HALLEN_BASIS linear",
        "the section before FNEC_BUILD:\n{stdout}"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    let diag = stderr
        .lines()
        .find(|l| l.starts_with("diag:"))
        .unwrap_or_else(|| panic!("no diag line in\n{stderr}"));
    assert!(diag.ends_with(" current_basis=linear"), "{diag}");

    let mpie = run_fnec(&["--solver", "mpie", deck.to_str().unwrap()]);
    assert_eq!(mpie.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&mpie.stderr);
    assert_eq!(
        common::diag_field(&stderr, "current_basis"),
        Some("n/a"),
        "{stderr}"
    );
    let stdout = String::from_utf8_lossy(&mpie.stdout);
    assert!(
        !stdout.contains("HALLEN_BASIS"),
        "an MPIE report has no basis:\n{stdout}"
    );
}
