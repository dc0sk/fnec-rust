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

/// A dipole after the comment cards, as 4nec2 writes a deck it runs.
const DIPOLE: &[u8] = b"GW 1 21 0 0 -5.282 0 0 5.282 0.001\r\nGE 0\r\nEX 0 1 11 0 1 0\r\n\
FR 0 1 0 0 14.2 0\r\nXQ\r\nEN\r\n";

/// Run the kernel on `deck` (bytes, as 4nec2 wrote them) as `out/deck.inp`,
/// and return the `.out`'s bytes.
fn kernel_on(test: &str, deck: &[u8]) -> Vec<u8> {
    let root = TempDir::new(&format!("par011-kernel-{test}"));
    std::fs::create_dir(root.join("exe")).unwrap();
    std::fs::create_dir(root.join("out")).unwrap();
    std::fs::write(root.join("out/deck.inp"), deck).unwrap();
    let out = run(
        Path::new(env!("CARGO_BIN_EXE_fnec")),
        &["nec2d-kernel"],
        &root.join("exe"),
        &tmp("deck"),
    );
    assert!(out.status.success(), "{out:?}");
    std::fs::read(root.join("out/deck.out")).expect("the .out")
}

/// The deck `CM<comment>` / `CE` / a dipole through the kernel: the report must
/// end in `RUN TIME`, and hold the comment's banner line whole, FORMAT 129's 25
/// blanks and 76 columns blank-padded, byte for byte (`expect` is the 76
/// columns before padding).
fn assert_comment_line(test: &str, comment: &[u8], expect: &[u8]) {
    let mut deck = b"CM".to_vec();
    deck.extend_from_slice(comment);
    deck.extend_from_slice(b"\r\nCE\r\n");
    deck.extend_from_slice(DIPOLE);
    let report = kernel_on(test, &deck);
    let shown = String::from_utf8_lossy(&report);
    assert!(
        shown
            .trim_end()
            .lines()
            .last()
            .unwrap_or("")
            .starts_with(" RUN TIME ="),
        "{shown}"
    );
    assert!(expect.len() <= 76);
    let mut line = b"\r\n".to_vec();
    line.extend_from_slice(&[b' '; 25]);
    line.extend_from_slice(expect);
    line.resize(2 + 25 + 76, b' ');
    line.extend_from_slice(b"\r\n");
    assert!(
        report.windows(line.len()).any(|w| w == &line[..]),
        "no banner line {:?} in\n{shown}",
        String::from_utf8_lossy(&line)
    );
}

/// FND-489 (i): a CP-1252 comment reaches the `.out` as the deck held it, not
/// refused as UTF-8 and not as U+FFFD.
#[test]
fn a_code_page_comment_reaches_the_output_unchanged() {
    assert_comment_line("cp1252", b" f\xfcr", b" f\xfcr");
}

/// FND-489 (ii): a CP-932 pair whose trail byte is 0x5C (`\`) is carried as two
/// bytes.
#[test]
fn a_double_byte_comment_reaches_the_output_unchanged() {
    assert_comment_line("cp932", b" f\x83\x5c", b" f\x83\x5c");
}

/// FND-489 (iii): a comment of 80 bytes above 0x7F is cut at 76 bytes, as
/// NEC-2 reads the card (A2,19A4). The 76 columns start after `CM`, with the
/// blank fnec's parser needs there.
#[test]
fn a_long_code_page_comment_is_cut_at_76_bytes() {
    let mut comment = b" ".to_vec();
    comment.extend_from_slice(&[0xfc; 80]);
    let mut expect = b" ".to_vec();
    expect.extend_from_slice(&[0xfc; 75]);
    assert_comment_line("cut", &comment, &expect);
}

/// FND-489 (iii-b): 40 UTF-8 `ü` (80 valid UTF-8 bytes) are cut at 76 bytes
/// too, not 76 characters: 37 of them and the first byte of the 38th. The deck
/// is bytes in the kernel, never UTF-8 first.
#[test]
fn a_utf8_comment_is_cut_at_76_bytes_not_76_characters() {
    let comment = format!(" {}", "ü".repeat(40));
    let mut expect = format!(" {}", "ü".repeat(37)).into_bytes();
    expect.push(0xc3);
    assert_comment_line("cut-utf8", comment.as_bytes(), &expect);
}

/// FND-489: a CP-932 lead byte at byte 76 and its trail at byte 77: the lead
/// stays and the trail goes, as NEC-2's byte cut has it.
#[test]
fn a_double_byte_character_across_the_cut_keeps_its_lead_byte() {
    let mut comment = b" ".to_vec();
    comment.extend_from_slice(&[b'a'; 74]);
    let mut expect = comment.clone();
    comment.extend_from_slice(b"\x83\x5czz");
    expect.push(0x83);
    assert_eq!(expect.len(), 76);
    assert_comment_line("cut-split", &comment, &expect);
}

/// FND-489 (iv): a field error quoting the deck's code-page bytes is the
/// kernel's failure, naming them as `\xNN`: the output file stays ASCII.
#[test]
fn a_field_error_quoting_code_page_bytes_is_ascii() {
    let mut deck = b"CM x\r\nCE\r\nGW 1 f\xfcr 0 0 -5.282 0 0 5.282 0.001\r\n".to_vec();
    deck.extend_from_slice(b"GE 0\r\nEX 0 1 11 0 1 0\r\nFR 0 1 0 0 14.2 0\r\nXQ\r\nEN\r\n");
    let report = kernel_on("field-error", &deck);
    assert!(report.is_ascii(), "{}", String::from_utf8_lossy(&report));
    let report = String::from_utf8(report).unwrap();
    assert!(report.contains("cannot parse 'f\\xfcr'"), "{report}");
    assert!(!report.contains("RUN TIME"), "{report}");
}

/// FND-489: outside the kernel a deck is still read as UTF-8, and one that is
/// not is refused.
#[test]
fn the_plain_cli_still_refuses_a_deck_that_is_not_utf8() {
    let root = TempDir::new("par011-kernel-plain-utf8");
    let deck = root.join("d.nec");
    let mut text = b"CM f\xfcr\r\nCE\r\n".to_vec();
    text.extend_from_slice(DIPOLE);
    std::fs::write(&deck, text).unwrap();
    for args in [&["--exec", "cpu"][..], &["--output-format", "nec2d"][..]] {
        let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
            .args(args)
            .arg(&deck)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?} {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("UTF-8"),
            "{args:?} {out:?}"
        );
    }
}

/// FND-489: `--deck-bytes` is the kernel's own argument: only the NEC-2D
/// report maps the bytes back, so it is refused without `--output-format
/// nec2d`, and with `--vars`, whose values are UTF-8; both usage errors.
#[test]
fn deck_bytes_is_refused_without_nec2d_and_with_vars() {
    let root = TempDir::new("par011-kernel-deck-bytes-flag");
    let deck = root.join("d.nec");
    let mut text = b"CM x\r\nCE\r\n".to_vec();
    text.extend_from_slice(DIPOLE);
    std::fs::write(&deck, text).unwrap();
    let vars = root.join("v.toml");
    std::fs::write(&vars, "x = 1\n").unwrap();
    for (args, why) in [
        (
            vec!["--deck-bytes", "--exec", "cpu"],
            "needs --output-format nec2d",
        ),
        (
            vec!["--deck-bytes", "--output-format", "json"],
            "needs --output-format nec2d",
        ),
        (
            vec![
                "--deck-bytes",
                "--output-format",
                "nec2d",
                "--vars",
                vars.to_str().unwrap(),
            ],
            "refused with --vars",
        ),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
            .args(&args)
            .arg(&deck)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?} {out:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(why), "{args:?} {err}");
    }
    // The flag is not in the usage line: it is no user's option.
    let help = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&help.stdout).contains("--deck-bytes"));
}
