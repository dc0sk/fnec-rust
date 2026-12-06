// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! `fnec nec2d-kernel`: 4nec2's external-kernel contract (PAR-011), as observed
//! with a real 4nec2 under Wine (`docs/par011-dropin-evidence-memo.md`).
//!
//! 4nec2 writes the deck to `..\out\NAME.inp`, writes two lines naming it and
//! the output file to `nec2d.tmp`, and runs its kernel with no arguments, its
//! working directory the `exe` folder and its stdin that file. It ignores the
//! kernel's exit status and reads the output file: success is the file's last line,
//! ` RUN TIME = …`; anything else is a failure, whose text 4nec2 shows the user.
//!
//! So this reads the two paths, solves the input with `--output-format nec2d`
//! through this same binary, and writes the result to the output file, CRLF as
//! the kernel writes it, with fnec's warnings inside it where 4nec2 shows them. A
//! deck fnec refuses, or cannot read, becomes the failure the kernel would have
//! written: its reason and no `RUN TIME`. The exit status is 0 whenever the output
//! file was written, as the kernel's is; it is 1 only when there is no output path
//! to write to.

use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

/// The usage line for a person who runs the kernel at a terminal.
const KERNEL_USAGE: &str =
    "fnec nec2d-kernel reads two lines on stdin — the input deck's path, then \
     the output file's — as 4nec2 feeds its kernel (`nec2dxs*.exe < nec2d.tmp`), and writes the \
     NEC-2D report to the output file";

/// A path as 4nec2 writes it: relative to the working directory, with Windows
/// separators. Only the line end is stripped (a CR, then spaces); the path is
/// otherwise taken as it stands, since 4nec2 writes 8.3 names with no quoting.
fn kernel_path(line: &str) -> PathBuf {
    let trimmed = line.trim_end_matches(['\r', '\n']).trim_end();
    if cfg!(windows) {
        PathBuf::from(trimmed)
    } else {
        PathBuf::from(trimmed.replace('\\', "/"))
    }
}

/// The report 4nec2 receives: CRLF line ends, and fnec's warnings — which the
/// kernel has no other channel for — as text lines before `RUN TIME`, where 4nec2
/// tolerates free text (the insertion ablation) and shows it on F8.
fn with_warnings(report: &str, stderr: &str) -> String {
    let notes: Vec<String> = stderr
        .lines()
        .filter_map(|l| l.strip_prefix("warning: "))
        .map(|w| format!(" FNEC WARNING: {w}"))
        .collect();
    let mut out = String::new();
    for line in report.lines() {
        if line.starts_with(" RUN TIME") {
            for n in &notes {
                out.push_str(n);
                out.push_str("\r\n");
            }
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    out
}

/// The failure the kernel would have written: the reason, and no `RUN TIME`.
fn failure(reason: &str) -> String {
    nec_report::nec2d::render_failure(None, &[], reason).replace('\n', "\r\n")
}

pub(crate) fn run() -> ExitCode {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        eprintln!("{KERNEL_USAGE}");
        return ExitCode::from(2);
    }
    // The kernel's prompts, which 4nec2 does not read.
    let mut stdout = std::io::stdout();
    let mut lines = stdin.lock().lines();
    let _ = write!(stdout, " ENTER NAME OF INPUT FILE > ");
    let input = lines.next().and_then(Result::ok).map(|l| kernel_path(&l));
    let _ = write!(stdout, "ENTER NAME OF OUTPUT FILE > ");
    let output = lines.next().and_then(Result::ok).map(|l| kernel_path(&l));
    let _ = writeln!(stdout);
    let Some(output) = output else {
        eprintln!("error: nec2d-kernel: stdin did not name an input and an output file");
        return ExitCode::FAILURE;
    };
    // Whenever an output path was read, something is written there: left alone,
    // the previous run's file would be read as this one's result.
    let report = match input {
        Some(input) if !input.as_os_str().is_empty() => solve(&input),
        _ => failure("FNEC: STDIN NAMED NO INPUT FILE"),
    };
    match std::fs::write(&output, report) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!(
                "error: nec2d-kernel: cannot write '{}': {e}",
                output.display()
            );
            ExitCode::FAILURE
        }
    }
}

/// The arguments the kernel runs fnec with on a deck: always `--exec cpu`
/// (FND-348). FND-357 made a device solve of a NEC-2D run possible; the kernel
/// keeps the CPU by decision (the Windows build has never opened a device outside
/// Wine, and the digits would follow the graphics driver). Changing the arguments
/// must change the two doc sentences beside it (`kernel_args_and_the_docs_agree`).
const KERNEL_ARGS: [&str; 4] = ["--exec", "cpu", "--output-format", "nec2d"];

/// The output file's content for `input`: the report, or the kernel's failure.
fn solve(input: &std::path::Path) -> String {
    if !input.is_file() {
        return failure(&format!(
            "FNEC: CANNOT READ THE INPUT FILE {}",
            input.display()
        ));
    }
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => return failure(&format!("FNEC: CANNOT FIND ITS OWN EXECUTABLE: {e}")),
    };
    // The same binary, as the CLI: a drop-in name with a deck argument is plain
    // fnec. Always the CPU path: a calibrated default is not implemented; FND-357
    // (a device solve with a CPU pattern) is in place, and the drop-in profile
    // would also have to join the automatic pick; `docs/par011-dropin-contract.md`
    // (P3) and `docs/4nec2-drop-in.md` say so, and `KERNEL_ARGS`'s test holds them
    // to it.
    // The child reads nothing: it must not inherit the half-read nec2d.tmp.
    let child = Command::new(exe)
        .args(KERNEL_ARGS)
        .arg(input)
        .stdin(Stdio::null())
        .output();
    let child = match child {
        Ok(c) => c,
        Err(e) => return failure(&format!("FNEC: CANNOT RUN THE SOLVE: {e}")),
    };
    let stderr = String::from_utf8_lossy(&child.stderr);
    if child.status.success() {
        return with_warnings(&String::from_utf8_lossy(&child.stdout), &stderr);
    }
    let reasons: Vec<&str> = stderr
        .lines()
        .filter_map(|l| l.strip_prefix("error: "))
        .collect();
    let reason = if reasons.is_empty() {
        "the solve failed".to_string()
    } else {
        reasons.join("; ")
    };
    failure(&format!("FNEC: {reason}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kernel_path_is_the_line_without_its_end() {
        let p = kernel_path("..\\out\\dip_swee.inp\r\n");
        if cfg!(windows) {
            assert_eq!(p, PathBuf::from("..\\out\\dip_swee.inp"));
        } else {
            assert_eq!(p, PathBuf::from("../out/dip_swee.inp"));
        }
    }

    #[test]
    fn warnings_go_before_run_time_and_lines_end_in_crlf() {
        let out = with_warnings(
            "A\n\n RUN TIME =     0.010\n",
            "diag: x\nwarning: one\nwarning: two\n",
        );
        assert_eq!(
            out,
            "A\r\n\r\n FNEC WARNING: one\r\n FNEC WARNING: two\r\n RUN TIME =     0.010\r\n"
        );
    }

    /// FND-348: the contract's P3 and the drop-in guide say the kernel is always
    /// `--exec cpu` and name FND-357, the device solve a default would build on. The row claimed a calibrated
    /// default the code never had; here the constant and both docs are read, so
    /// editing the arguments alone (a device default) or either doc alone turns this
    /// red, and the failure names the lines to change.
    #[test]
    fn kernel_args_and_the_docs_agree() {
        const CONTRACT: &str = include_str!("../../../docs/par011-dropin-contract.md");
        const GUIDE: &str = include_str!("../../../docs/4nec2-drop-in.md");
        let exec = format!("`{} {}`", KERNEL_ARGS[0], KERNEL_ARGS[1]);
        for (name, text, line) in [
            (
                "docs/par011-dropin-contract.md",
                CONTRACT,
                "P3 (`**P3: Windows build**`)",
            ),
            ("docs/4nec2-drop-in.md", GUIDE, "the `CPU only` bullet"),
        ] {
            assert!(
                text.contains(&exec),
                "KERNEL_ARGS runs fnec with {exec} but {name} ({line}) does not say so; \
                 change the constant and both docs together"
            );
            assert!(
                text.contains("FND-357"),
                "{name} ({line}) must name FND-357, the device solve a default would build on"
            );
        }
        assert!(
            !CONTRACT.contains("unless the host has been calibrated"),
            "the contract claims a calibrated default the kernel does not have (FND-348)"
        );
    }

    #[test]
    fn a_failure_has_its_reason_and_no_run_time() {
        let out = failure("FNEC: NO");
        assert!(out.contains("FNEC: NO"), "{out}");
        assert!(!out.contains("RUN TIME"), "{out}");
    }
}
