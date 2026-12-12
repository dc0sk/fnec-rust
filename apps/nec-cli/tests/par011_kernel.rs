// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! PAR-011 P2b: fnec as 4nec2's kernel, the way 4nec2 runs its kernel.
//!
//! Observed with a real 4nec2 under Wine (`docs/par011-dropin-evidence-memo.md`):
//! 4nec2 writes `..\out\NAME.inp`, runs `Nec2dXS1k5.exe < nec2d.tmp` from its
//! `exe` folder with no arguments — `nec2d.tmp` holding the two paths, CRLF,
//! backslashes — ignores the exit status, and reads `..\out\NAME.out`: success is
//! its ` RUN TIME` line, and anything else is a failure whose text it shows. Each
//! test builds that tree and runs fnec in it, by its subcommand and under the
//! kernel's own name.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

mod common;

use common::TempDir;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/par011")
}

/// A 4nec2-like tree for one test: `exe/` (the kernel's working directory) and
/// `out/` holding the fixture's `.inp`.
fn tree(test: &str, fixture: &str) -> TempDir {
    let root = TempDir::new(&format!("par011-kernel-{test}"));
    std::fs::create_dir(root.join("exe")).unwrap();
    std::fs::create_dir(root.join("out")).unwrap();
    // Read and write, not `fs::copy`: a copy opens its destination with truncation.
    let inp = std::fs::read(fixtures().join(format!("{fixture}.inp"))).unwrap();
    std::fs::write(root.join(format!("out/{fixture}.inp")), inp).unwrap();
    root
}

/// Run `program args` in `exe/` with `stdin`, as 4nec2's batch file does.
fn run(program: &Path, args: &[&str], cwd: &Path, stdin: &str) -> std::process::Output {
    run_bytes(program, args, cwd, stdin.as_bytes())
}

/// [`run`] with stdin as bytes, for a line that is not UTF-8.
fn run_bytes(program: &Path, args: &[&str], cwd: &Path, stdin: &[u8]) -> std::process::Output {
    use std::io::Write;
    let mut child = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawns");
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    child.wait_with_output().expect("waits")
}

/// What `nec2d.tmp` holds for `NAME`.
fn tmp(name: &str) -> String {
    format!("..\\out\\{name}.inp\r\n..\\out\\{name}.out\r\n")
}

/// A report's lines without the run-dependent timing.
fn stable(text: &str) -> Vec<String> {
    text.replace('\r', "")
        .lines()
        .filter(|l| !l.starts_with(" RUN TIME") && !l.contains("FILL="))
        .map(str::to_string)
        .collect()
}

#[test]
fn the_kernel_writes_the_nec2d_report_to_the_output_file() {
    let root = tree("subcommand", "dip_free");
    let out = run(
        Path::new(env!("CARGO_BIN_EXE_fnec")),
        &["nec2d-kernel"],
        &root.join("exe"),
        &tmp("dip_free"),
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report = std::fs::read_to_string(root.join("out/dip_free.out")).expect("the .out");
    assert!(report.contains("\r\n"), "the kernel writes CRLF");
    assert!(report
        .trim_end()
        .lines()
        .last()
        .unwrap()
        .starts_with(" RUN TIME ="));
    // The same report the CLI prints for the same deck.
    let cli = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu", "--output-format", "nec2d"])
        .arg(root.join("out/dip_free.inp"))
        .output()
        .unwrap();
    assert_eq!(
        stable(&report),
        stable(&String::from_utf8_lossy(&cli.stdout))
    );
}

/// Under the kernel's own name, with no arguments, fnec is the kernel.
#[test]
fn under_the_kernels_name_fnec_is_the_kernel() {
    let root = tree("alias", "dip_ld");
    let kernel = root.join("exe/Nec2dXS1k5");
    // An alias, not a copy of a whole debug binary per run.
    common::alias_at(Path::new(env!("CARGO_BIN_EXE_fnec")), &kernel).unwrap();
    let out = run(&kernel, &[], &root.join("exe"), &tmp("dip_ld"));
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report = std::fs::read_to_string(root.join("out/dip_ld.out")).expect("the .out");
    assert!(report.contains("STRUCTURE IMPEDANCE LOADING"), "{report}");
    assert!(report
        .trim_end()
        .lines()
        .last()
        .unwrap()
        .starts_with(" RUN TIME ="));
}

/// A deck the NEC-2D output cannot print: the kernel's failure — the reason, no
/// RUN TIME line — written where 4nec2 reads it, and exit status 0 as the kernel's.
#[test]
fn a_refused_deck_is_the_kernels_failure_in_the_output_file() {
    let root = tree("refused", "nt_net");
    let out = run(
        Path::new(env!("CARGO_BIN_EXE_fnec")),
        &["nec2d-kernel"],
        &root.join("exe"),
        &tmp("nt_net"),
    );
    assert!(out.status.success(), "the kernel exits 0 on a deck error");
    let report = std::fs::read_to_string(root.join("out/nt_net.out")).expect("the .out");
    assert!(
        report.contains("FNEC: ") && report.contains("NT"),
        "{report}"
    );
    assert!(!report.contains("RUN TIME"), "{report}");
}

/// An input that is not there: the failure is written, not a crash.
#[test]
fn a_missing_input_is_the_kernels_failure_in_the_output_file() {
    let root = tree("missing", "dip_free");
    let out = run(
        Path::new(env!("CARGO_BIN_EXE_fnec")),
        &["nec2d-kernel"],
        &root.join("exe"),
        &tmp("nothere"),
    );
    assert!(out.status.success());
    let report = std::fs::read_to_string(root.join("out/nothere.out")).expect("the .out");
    assert!(report.contains("CANNOT READ THE INPUT FILE"), "{report}");
    assert!(!report.contains("RUN TIME"), "{report}");
}

/// With no output path there is nowhere to write a failure: that alone exits 1.
#[test]
fn no_output_path_exits_non_zero() {
    let root = tree("nopath", "dip_free");
    let out = run(
        Path::new(env!("CARGO_BIN_EXE_fnec")),
        &["nec2d-kernel"],
        &root.join("exe"),
        "..\\out\\dip_free.inp\r\n",
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("did not name an input and an output"));
}

/// Stdin names an output but no input: a failure is still written there, so an
/// earlier run's `.out` is never read as this one's result.
#[test]
fn an_output_path_always_gets_a_fresh_file() {
    let root = tree("stale", "dip_free");
    let stale = root.join("out/dip_free.out");
    std::fs::write(&stale, " RUN TIME =     0.000\r\n").unwrap();
    let out = run(
        Path::new(env!("CARGO_BIN_EXE_fnec")),
        &["nec2d-kernel"],
        &root.join("exe"),
        "\r\n..\\out\\dip_free.out\r\n",
    );
    assert!(out.status.success());
    let report = std::fs::read_to_string(&stale).unwrap();
    assert!(report.contains("STDIN NAMED NO INPUT FILE"), "{report}");
    assert!(
        !report.contains("RUN TIME"),
        "the stale result survived: {report}"
    );
}

/// The files in `out/`, sorted.
fn out_files(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root.join("out"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// FND-435: an input name that is not UTF-8 (4nec2 on Windows writes the ANSI
/// code page) is named in the output file, not reported as no name, and an
/// earlier run's `.out` is still replaced.
#[test]
fn an_input_name_that_is_not_text_is_named_in_the_output_file() {
    let root = tree("inp-not-text", "dip_free");
    let stale = root.join("out/dip_free.out");
    std::fs::write(&stale, " RUN TIME =     0.000\r\n").unwrap();
    let out = run_bytes(
        Path::new(env!("CARGO_BIN_EXE_fnec")),
        &["nec2d-kernel"],
        &root.join("exe"),
        b"..\\out\\dip_fr\xc4.inp\r\n..\\out\\dip_free.out\r\n",
    );
    assert!(out.status.success(), "{out:?}");
    let report = std::fs::read_to_string(&stale).unwrap();
    assert!(
        report.contains(
            "FNEC: THE INPUT FILE NAME ON STDIN IS NOT UTF-8 TEXT: ..\\out\\dip_fr\\xc4.inp; \
             USE AN ASCII FILE NAME"
        ),
        "{report}"
    );
    assert!(!report.contains("NAMED NO INPUT"), "{report}");
    assert!(
        !report.contains("RUN TIME"),
        "the stale result survived: {report}"
    );
}

/// An output name that is not UTF-8 is named on stderr and nothing is written:
/// no name can be trusted to be the one 4nec2 reads.
#[test]
fn an_output_name_that_is_not_text_is_named_and_nothing_is_written() {
    let root = tree("out-not-text", "dip_free");
    let out = run_bytes(
        Path::new(env!("CARGO_BIN_EXE_fnec")),
        &["nec2d-kernel"],
        &root.join("exe"),
        b"..\\out\\dip_free.inp\r\n..\\out\\dip_fr\xc4.out\r\n",
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains(
            "the output file name on stdin is not UTF-8 text: ..\\out\\dip_fr\\xc4.out; \
             use an ASCII file name; nothing was written"
        ),
        "{err}"
    );
    assert!(!err.contains("did not name"), "{err}");
    assert_eq!(out_files(&root), ["dip_free.inp"]);
}

/// Both lines carry the deck's name, so a name fnec refuses usually spoils both:
/// both are named, and nothing is written.
#[test]
fn both_names_not_text_are_both_named() {
    let root = tree("both-not-text", "dip_free");
    let out = run_bytes(
        Path::new(env!("CARGO_BIN_EXE_fnec")),
        &["nec2d-kernel"],
        &root.join("exe"),
        b"..\\out\\\xc4.inp\r\n..\\out\\\xc4.out\r\n",
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("the input file name on stdin is not UTF-8 text: ..\\out\\\\xc4.inp"),
        "{err}"
    );
    assert!(
        err.contains("the output file name on stdin is not UTF-8 text: ..\\out\\\\xc4.out"),
        "{err}"
    );
    assert_eq!(out_files(&root), ["dip_free.inp"]);
}

/// A stdin that cannot be read (here a directory) is that, not "no name".
#[cfg(unix)]
#[test]
fn a_stdin_that_cannot_be_read_is_named() {
    let root = tree("stdin-dir", "dip_free");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("nec2d-kernel")
        .current_dir(root.join("exe"))
        .stdin(Stdio::from(std::fs::File::open(root.join("out")).unwrap()))
        .output()
        .expect("runs");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("the input file name on stdin could not be read"),
        "{err}"
    );
    assert!(
        err.contains("the output file name on stdin could not be read"),
        "{err}"
    );
    assert!(!err.contains("did not name"), "{err}");
    assert_eq!(out_files(&root), ["dip_free.inp"]);
}
