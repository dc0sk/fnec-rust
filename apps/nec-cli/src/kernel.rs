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

// Bytes as ASCII for a message 4nec2 shows: printable ASCII as it stands
// (backslashes included, as in every kernel path), anything else `\xNN` — the
// worker protocol's one copy (FND-439).
use nec_worker::protocol::shown_bytes;
use std::ffi::OsString;
use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

/// The usage line for a person who runs the kernel at a terminal.
pub(crate) const KERNEL_USAGE: &str =
    "Usage: fnec nec2d-kernel < files.tmp\nfnec nec2d-kernel reads two lines on stdin — the input deck's path, then \
     the output file's — as 4nec2 feeds its kernel (`nec2dxs*.exe < nec2d.tmp`), and writes the \
     NEC-2D report to the output file";

/// A line's bytes without its end: one `\n`, one `\r`, then trailing spaces
/// and tabs, as bytes and before any decoding (FND-438). None of these is a
/// trail byte in a double-byte code page, so this never splits a character;
/// a `\\` (0x5C, a trail byte in CP 932/936/950) and a no-break space (0xA0
/// in CP 1252) are left alone. The name is otherwise taken as it stands,
/// since 4nec2 writes 8.3 names with no quoting.
fn trim_line_end(raw: &mut Vec<u8>) {
    if raw.last() == Some(&b'\n') {
        raw.pop();
    }
    if raw.last() == Some(&b'\r') {
        raw.pop();
    }
    while matches!(raw.last(), Some(b' ' | b'\t')) {
        raw.pop();
    }
}

/// A decoded name as a path: relative to the working directory, with Windows
/// separators, so off Windows `\\` becomes `/` — on the decoded text, never
/// on the bytes.
fn kernel_path(name: OsString) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(name)
    } else {
        PathBuf::from(name.to_string_lossy().replace('\\', "/"))
    }
}

/// How a line's bytes become a name. On Windows, the active code page (ANSI),
/// always, as the kernel fnec replaces opens the name (`CreateFileA`) and as
/// 4nec2 writes it (FND-438): not UTF-8 first, since some code-page text is
/// also valid UTF-8 (CP 1252's `Ã¤` is UTF-8's `ä`) and would open another file.
/// Elsewhere UTF-8. `None`: the bytes are not text in that encoding.
type Decoder = fn(&[u8]) -> Option<OsString>;

#[cfg(windows)]
fn platform_decode(raw: &[u8]) -> Option<OsString> {
    crate::ansi::decode_cp(crate::ansi::CP_ACP, raw).ok()
}

#[cfg(not(windows))]
fn platform_decode(raw: &[u8]) -> Option<OsString> {
    std::str::from_utf8(raw).ok().map(OsString::from)
}

/// What the text a name must be is called in a message.
fn text_kind() -> String {
    #[cfg(windows)]
    {
        format!(
            "text in the active code page (CP {})",
            crate::ansi::active_code_page()
        )
    }
    #[cfg(not(windows))]
    {
        "UTF-8 text".to_string()
    }
}

/// One read line as a [`KernelLine`]: its end trimmed, then refused if it holds
/// a NUL (the old kernel's C string would end there; a path cannot hold one),
/// then decoded.
fn line_to_path(mut raw: Vec<u8>, decode: Decoder) -> KernelLine {
    trim_line_end(&mut raw);
    if raw.contains(&0) {
        return KernelLine::HasNul(raw);
    }
    match decode(&raw) {
        Some(name) => KernelLine::Path {
            path: kernel_path(name),
            raw,
        },
        None => KernelLine::NotText(raw),
    }
}

/// The longest file-name line the kernel reads; 4nec2 writes `..\\out\\` and an
/// 8-character name, so a longer line is not a name it wrote.
const MAX_KERNEL_LINE: usize = 4096;

/// One of the two lines 4nec2 writes to the kernel's stdin (FND-435). Each way a
/// line can fail to be a name is its own case, so neither the input's failure
/// report nor the output's error says "no name" for a name that was there.
#[derive(Debug)]
enum KernelLine {
    /// End of input: no line.
    Missing,
    /// A line, as a path, and its bytes as read (line end stripped), which a
    /// message shows rather than the decoded name: 4nec2 reads the output file
    /// in its code page, so only ASCII may go into it (FND-438).
    Path { path: PathBuf, raw: Vec<u8> },
    /// A line that is not text in the decoder's encoding ([`platform_decode`]),
    /// as read (line end stripped, at most [`MAX_KERNEL_LINE`] bytes).
    NotText(Vec<u8>),
    /// A line holding a NUL byte, as read (line end stripped).
    HasNul(Vec<u8>),
    /// A line longer than [`MAX_KERNEL_LINE`]; the rest of it was skipped.
    TooLong,
    /// Reading stdin failed.
    Unreadable(std::io::Error),
}

impl KernelLine {
    /// What is wrong with the line, as the end of a sentence naming it; `None`
    /// for a path or no line.
    fn defect(&self) -> Option<String> {
        match self {
            KernelLine::Missing | KernelLine::Path { .. } => None,
            KernelLine::NotText(raw) => Some(format!(
                "is not {}: {}; use an ASCII file name",
                text_kind(),
                shown_bytes(raw)
            )),
            KernelLine::HasNul(raw) => Some(format!("holds a NUL byte: {}", shown_bytes(raw))),
            KernelLine::TooLong => Some(format!("is longer than {MAX_KERNEL_LINE} bytes")),
            KernelLine::Unreadable(e) => Some(format!("could not be read: {e}")),
        }
    }
}

/// Read one line, bounded, and say what it is. The next read starts at the next
/// line whatever this one held, as `lines()` did.
fn read_kernel_line(r: &mut impl BufRead) -> KernelLine {
    let mut buf = Vec::new();
    let limit = MAX_KERNEL_LINE as u64 + 1;
    match std::io::Read::take(&mut *r, limit).read_until(b'\n', &mut buf) {
        Ok(0) => return KernelLine::Missing,
        Ok(_) => {}
        Err(e) => return KernelLine::Unreadable(e),
    }
    if buf.last() != Some(&b'\n') && buf.len() > MAX_KERNEL_LINE {
        // The rest of the line, discarded (`skip_until` is past the MSRV).
        loop {
            let chunk = match r.fill_buf() {
                Ok(chunk) => chunk,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return KernelLine::Unreadable(e),
            };
            if chunk.is_empty() {
                return KernelLine::TooLong;
            }
            match chunk.iter().position(|&b| b == b'\n') {
                Some(i) => {
                    r.consume(i + 1);
                    return KernelLine::TooLong;
                }
                None => {
                    let n = chunk.len();
                    r.consume(n);
                }
            }
        }
    }
    line_to_path(buf, platform_decode)
}

/// The report 4nec2 receives: CRLF line ends, and fnec's warnings — which the
/// kernel has no other channel for — as text lines before `RUN TIME`, where 4nec2
/// tolerates free text (the insertion ablation) and shows it on F8.
///
/// The report is bytes, never decoded (FND-489): it holds the deck's comments
/// in 4nec2's code page, which a UTF-8 reading would turn into U+FFFD. Lines
/// split as `str::lines` splits them: on `\n`, one `\r` trimmed, no empty
/// line after a final `\n`.
fn with_warnings(report: &[u8], stderr: &str) -> Vec<u8> {
    let notes: Vec<String> = stderr
        .lines()
        .filter_map(|l| l.strip_prefix("warning: "))
        .map(|w| format!(" FNEC WARNING: {}", shown_text(w)))
        .collect();
    let mut lines: Vec<&[u8]> = report.split(|&b| b == b'\n').collect();
    if lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    let mut out = Vec::with_capacity(report.len() + lines.len());
    for line in lines {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.starts_with(b" RUN TIME") {
            for n in &notes {
                out.extend_from_slice(n.as_bytes());
                out.extend_from_slice(b"\r\n");
            }
        }
        out.extend_from_slice(line);
        out.extend_from_slice(b"\r\n");
    }
    out
}

/// A line of the child's stderr as ASCII for the output file. A message may
/// quote the deck's name, decoded to Unicode, or the deck's own text, whose
/// bytes above 0x7F the child prints as private-use characters
/// (`deck_bytes`): those become the deck's bytes again, and then `\xNN`, so
/// a quoted `f\xfcr` reads as the deck held it (FND-438, FND-489).
fn shown_text(line: &str) -> String {
    shown_bytes(&crate::deck_bytes::text_to_bytes(line))
}

/// The failure the kernel would have written: the reason, and no `RUN TIME`.
fn failure(reason: &str) -> Vec<u8> {
    nec_report::nec2d::render_failure(None, &[], reason)
        .replace('\n', "\r\n")
        .into_bytes()
}

pub(crate) fn run() -> ExitCode {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        eprintln!("{KERNEL_USAGE}");
        return ExitCode::from(2);
    }
    // The kernel's prompts, which 4nec2 does not read.
    let mut stdout = std::io::stdout();
    let mut stdin = stdin.lock();
    let _ = write!(stdout, " ENTER NAME OF INPUT FILE > ");
    let input = read_kernel_line(&mut stdin);
    let _ = write!(stdout, "ENTER NAME OF OUTPUT FILE > ");
    let output = read_kernel_line(&mut stdin);
    let _ = writeln!(stdout);
    let output = match output {
        KernelLine::Path { path, .. } => path,
        KernelLine::Missing => {
            eprintln!("error: nec2d-kernel: stdin did not name an input and an output file");
            return ExitCode::FAILURE;
        }
        bad => {
            // Nothing is written: no name can be trusted to be the one 4nec2 reads.
            // 4nec2 shows no stderr, and both lines carry the deck's name, so a name
            // fnec refuses usually spoils both; every defective line is named here.
            if let Some(why) = input.defect() {
                eprintln!("error: nec2d-kernel: the input file name on stdin {why}");
            }
            if let Some(why) = bad.defect() {
                eprintln!(
                    "error: nec2d-kernel: the output file name on stdin {why}; nothing was written"
                );
            }
            return ExitCode::FAILURE;
        }
    };
    // Whenever an output path was read, something is written there: left alone,
    // the previous run's file would be read as this one's result.
    let report = match input {
        KernelLine::Path { path, raw } if !path.as_os_str().is_empty() => solve(&path, &raw),
        KernelLine::Path { .. } | KernelLine::Missing => failure("FNEC: STDIN NAMED NO INPUT FILE"),
        KernelLine::NotText(raw) => failure(&format!(
            "FNEC: THE INPUT FILE NAME ON STDIN IS NOT {}: {}; USE AN ASCII FILE NAME",
            text_kind().to_uppercase(),
            shown_bytes(&raw)
        )),
        KernelLine::HasNul(raw) => failure(&format!(
            "FNEC: THE INPUT FILE NAME ON STDIN HOLDS A NUL BYTE: {}",
            shown_bytes(&raw)
        )),
        KernelLine::TooLong => failure(&format!(
            "FNEC: THE INPUT FILE NAME ON STDIN IS LONGER THAN {MAX_KERNEL_LINE} BYTES"
        )),
        KernelLine::Unreadable(e) => failure(&format!(
            "FNEC: THE INPUT FILE NAME ON STDIN COULD NOT BE READ: {e}"
        )),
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
/// Wine, and the digits would follow the graphics driver). `--deck-bytes`
/// (FND-489): the deck is read as bytes and its comments go back to 4nec2 in its
/// code page. Changing the arguments must change the doc sentences beside it
/// (`kernel_args_and_the_docs_agree`).
const KERNEL_ARGS: [&str; 5] = ["--exec", "cpu", "--output-format", "nec2d", "--deck-bytes"];

/// The output file's content for `input`: the report, or the kernel's failure.
/// `raw` is the name's bytes as 4nec2 wrote them, which a failure shows.
fn solve(input: &std::path::Path, raw: &[u8]) -> Vec<u8> {
    if !input.is_file() {
        return failure(&format!(
            "FNEC: CANNOT READ THE INPUT FILE {}",
            shown_bytes(raw)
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
        return with_warnings(&child.stdout, &stderr);
    }
    solve_failure(&stderr)
}

/// The failure for a solve that failed: its `error:` lines, through
/// [`shown_text`], since one may quote the deck's decoded name or its text and
/// 4nec2 reads the file in its code page (FND-438, FND-489).
fn solve_failure(stderr: &str) -> Vec<u8> {
    let reasons: Vec<String> = stderr
        .lines()
        .filter_map(|l| l.strip_prefix("error: "))
        .map(shown_text)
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
        let p = match line_to_path(b"..\\out\\dip_swee.inp\r\n".to_vec(), utf8) {
            KernelLine::Path { path, .. } => path,
            l => panic!("{l:?}"),
        };
        if cfg!(windows) {
            assert_eq!(p, PathBuf::from("..\\out\\dip_swee.inp"));
        } else {
            assert_eq!(p, PathBuf::from("../out/dip_swee.inp"));
        }
    }

    fn utf8(raw: &[u8]) -> Option<OsString> {
        std::str::from_utf8(raw).ok().map(OsString::from)
    }

    /// A stand-in for CP 1252, enough for the tests: ASCII, 0xE4 `ä`, 0xA0 the
    /// no-break space; anything else undecodable.
    fn cp1252ish(raw: &[u8]) -> Option<OsString> {
        raw.iter()
            .map(|&b| match b {
                0x00..=0x7f => Some(char::from(b)),
                0xe4 => Some('ä'),
                0xa0 => Some('\u{a0}'),
                _ => None,
            })
            .collect::<Option<String>>()
            .map(OsString::from)
    }

    fn path_of(line: KernelLine) -> (PathBuf, Vec<u8>) {
        match line {
            KernelLine::Path { path, raw } => (path, raw),
            l => panic!("{l:?}"),
        }
    }

    /// FND-438: a name in the code page is decoded by the decoder the kernel is
    /// given, and the bytes kept for messages are the line's, unchanged.
    #[test]
    fn a_code_page_name_decodes_and_keeps_its_bytes() {
        let (path, raw) = path_of(line_to_path(
            b"..\\out\\ant\xe4.inp\r\n".to_vec(),
            cp1252ish,
        ));
        assert_eq!(raw, b"..\\out\\ant\xe4.inp");
        if cfg!(windows) {
            assert_eq!(path, PathBuf::from("..\\out\\antä.inp"));
        } else {
            assert_eq!(path, PathBuf::from("../out/antä.inp"));
        }
        // The same bytes are not UTF-8: with that decoder they are not text.
        assert!(matches!(
            line_to_path(b"..\\out\\ant\xe4.inp\r\n".to_vec(), utf8),
            KernelLine::NotText(raw) if raw == b"..\\out\\ant\xe4.inp"
        ));
    }

    /// The line end is trimmed on bytes, before decoding: one LF, one CR, then
    /// spaces and tabs; a no-break space (0xA0) and a 0x5C are not line ends.
    #[test]
    fn the_line_end_is_trimmed_as_bytes_and_only_it() {
        let (_, raw) = path_of(line_to_path(b"a.inp \t\r\n".to_vec(), cp1252ish));
        assert_eq!(raw, b"a.inp");
        let (path, raw) = path_of(line_to_path(b"a.inp\xa0\r\n".to_vec(), cp1252ish));
        assert_eq!(raw, b"a.inp\xa0");
        assert!(path.to_string_lossy().ends_with('\u{a0}'), "{path:?}");
        let (_, raw) = path_of(line_to_path(b"a\\\n".to_vec(), utf8));
        assert_eq!(raw, b"a\\");
    }

    /// A NUL inside a name is refused: the old kernel's C string would end
    /// there, and a path cannot hold one.
    #[test]
    fn a_name_holding_a_nul_is_refused() {
        let line = line_to_path(b"a\0b.inp\r\n".to_vec(), utf8);
        assert!(
            matches!(&line, KernelLine::HasNul(raw) if raw == b"a\0b.inp"),
            "{line:?}"
        );
        assert_eq!(line.defect().unwrap(), "holds a NUL byte: a\\x00b.inp");
    }

    /// FND-438: on Windows the production decoder is the active code page,
    /// even for bytes that are also valid UTF-8 (C3 A4 is UTF-8's `ä` and
    /// CP 1252's `Ã¤`). Run under Wine (code page 1252) by hand: no CI lane
    /// runs Windows tests.
    #[cfg(windows)]
    #[test]
    fn windows_decodes_in_the_active_code_page_not_utf8_first() {
        let acp = crate::ansi::active_code_page();
        let expect = crate::ansi::decode_cp(acp, b"\xc3\xa4").ok();
        assert_eq!(platform_decode(b"\xc3\xa4"), expect);
        if acp == 1252 {
            assert_eq!(platform_decode(b"\xc3\xa4"), Some(OsString::from("Ã¤")));
            assert_eq!(platform_decode(b"ANT\xe4"), Some(OsString::from("ANTä")));
        }
    }

    /// FND-438: text fnec writes into the output file is ASCII. A failure names
    /// the input by its bytes as 4nec2 wrote them, and a warning that quotes a
    /// decoded name is escaped, since 4nec2 reads the file in its code page.
    #[test]
    fn report_text_fnec_writes_is_ascii() {
        let out = text(solve(
            std::path::Path::new("no/such/antä.inp"),
            b"..\\out\\ant\xe4.inp",
        ));
        assert!(
            out.contains("FNEC: CANNOT READ THE INPUT FILE ..\\out\\ant\\xe4.inp"),
            "{out}"
        );
        assert!(out.is_ascii(), "{out}");
        let out = text(with_warnings(
            b" RUN TIME =     0.010\n",
            "warning: deck 'antä.nec' has no GE\n",
        ));
        assert_eq!(
            out,
            " FNEC WARNING: deck 'ant\\xc3\\xa4.nec' has no GE\r\n RUN TIME =     0.010\r\n"
        );
        let out = text(solve_failure("diag: x\nerror: cannot read 'antä.inp'\n"));
        assert!(
            out.contains("FNEC: cannot read 'ant\\xc3\\xa4.inp'"),
            "{out}"
        );
        assert!(out.is_ascii(), "{out}");
    }

    /// The output file's text, which these tests expect to be UTF-8.
    fn text(bytes: Vec<u8>) -> String {
        String::from_utf8(bytes).expect("UTF-8")
    }

    #[test]
    fn warnings_go_before_run_time_and_lines_end_in_crlf() {
        let out = with_warnings(
            b"A\n\n RUN TIME =     0.010\n",
            "diag: x\nwarning: one\nwarning: two\n",
        );
        assert_eq!(
            out,
            b"A\r\n\r\n FNEC WARNING: one\r\n FNEC WARNING: two\r\n RUN TIME =     0.010\r\n"
        );
        // A line already ending in CRLF keeps one CR; with no final line end the
        // last line still gets one; an empty report stays empty.
        assert_eq!(
            with_warnings(b"A\r\n RUN TIME", "warning: w\n"),
            b"A\r\n FNEC WARNING: w\r\n RUN TIME\r\n"
        );
        assert_eq!(with_warnings(b"", "warning: w\n"), b"");
    }

    /// FND-489: the report is bytes. A comment's code-page byte reaches the
    /// output file as the deck held it, never as U+FFFD's EF BF BD.
    #[test]
    fn a_report_keeps_its_code_page_bytes() {
        let out = with_warnings(
            b"                         f\xfcr \x83\x5c\n RUN TIME =     0.010\n",
            "",
        );
        assert_eq!(
            out,
            b"                         f\xfcr \x83\x5c\r\n RUN TIME =     0.010\r\n"
        );
    }

    /// FND-489: a message that quotes the deck's text, whose bytes the child
    /// prints as private-use characters, shows those bytes, `\xfc`, not the
    /// characters' UTF-8.
    #[test]
    fn a_message_quoting_the_deck_shows_its_bytes() {
        let quoted = crate::deck_bytes::bytes_to_text(b"f\xfcr");
        let out = text(with_warnings(
            b" RUN TIME\n",
            &format!("warning: unknown card '{quoted}'\n"),
        ));
        assert_eq!(
            out,
            " FNEC WARNING: unknown card 'f\\xfcr'\r\n RUN TIME\r\n"
        );
        let out = text(solve_failure(&format!("error: bad field '{quoted}'\n")));
        assert!(out.contains("FNEC: bad field 'f\\xfcr'"), "{out}");
        assert!(out.is_ascii(), "{out}");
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
        // Every argument, in order (FND-489): `--deck-bytes` or any later one
        // cannot be added or dropped without both docs.
        let all = format!("`{}`", KERNEL_ARGS.join(" "));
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
                text.contains(&all),
                "KERNEL_ARGS is {all} but {name} does not name it whole; \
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

    fn lines_of(bytes: &[u8]) -> Vec<KernelLine> {
        let mut r = std::io::Cursor::new(bytes);
        let mut out = Vec::new();
        loop {
            match read_kernel_line(&mut r) {
                KernelLine::Missing => return out,
                l => out.push(l),
            }
        }
    }

    /// FND-435: a line that is not UTF-8 is that, not "no line", and the line after
    /// it is still the next name. Off Windows only: on Windows the line is read
    /// in the code page, where 0xC4 is `Ä` (the test below).
    #[cfg(not(windows))]
    #[test]
    fn a_line_that_is_not_text_is_named_and_the_next_is_read() {
        let lines = lines_of(b"..\\out\\ANT\xc4.inp\r\n..\\out\\ok.out\r\n");
        assert_eq!(lines.len(), 2, "{lines:?}");
        match &lines[0] {
            KernelLine::NotText(raw) => assert_eq!(shown_bytes(raw), "..\\out\\ANT\\xc4.inp"),
            l => panic!("{l:?}"),
        }
        assert_eq!(
            lines[0].defect().unwrap(),
            "is not UTF-8 text: ..\\out\\ANT\\xc4.inp; use an ASCII file name"
        );
        assert!(
            matches!(&lines[1], KernelLine::Path { path: p, .. } if p.ends_with("ok.out")),
            "{lines:?}"
        );
    }

    /// FND-438: on Windows the same line is a name in the code page, read
    /// through the production path, and the next line is still the next name.
    #[cfg(windows)]
    #[test]
    fn windows_reads_a_code_page_name_and_the_next() {
        let lines = lines_of(b"..\\out\\ANT\xc4.inp\r\n..\\out\\ok.out\r\n");
        assert_eq!(lines.len(), 2, "{lines:?}");
        if crate::ansi::active_code_page() == 1252 {
            assert!(
                matches!(&lines[0], KernelLine::Path { path, raw }
                    if path.ends_with("ANTÄ.inp") && raw == b"..\\out\\ANT\xc4.inp"),
                "{lines:?}"
            );
        }
        assert!(
            matches!(&lines[1], KernelLine::Path { path: p, .. } if p.ends_with("ok.out")),
            "{lines:?}"
        );
    }

    #[test]
    fn a_line_with_no_end_is_read_whole() {
        let lines = lines_of(b"..\\out\\a.inp");
        assert!(
            matches!(&lines[..], [KernelLine::Path { path: p, .. }] if p.ends_with("a.inp")),
            "{lines:?}"
        );
    }

    /// A line longer than the bound is refused and skipped; the next line is read.
    #[test]
    fn an_overlong_line_is_refused_and_skipped() {
        let mut bytes = vec![b'a'; MAX_KERNEL_LINE + 10];
        bytes.extend_from_slice(b"\r\nnext.out\r\n");
        let lines = lines_of(&bytes);
        assert!(
            matches!(&lines[..], [KernelLine::TooLong, KernelLine::Path { path: p, .. }] if p.ends_with("next.out")),
            "{lines:?}"
        );
        let mut exact = vec![b'a'; MAX_KERNEL_LINE - 1];
        exact.push(b'\n');
        assert!(matches!(&lines_of(&exact)[..], [KernelLine::Path { .. }]));
    }

    /// A read that fails is that, not "no line"; the next read is still tried.
    #[test]
    fn a_read_error_is_named() {
        struct Fails(bool);
        impl std::io::Read for Fails {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Ok(0)
            }
        }
        impl BufRead for Fails {
            fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
                if std::mem::replace(&mut self.0, false) {
                    Err(std::io::Error::other("boom"))
                } else {
                    Ok(b"ok.out\n")
                }
            }
            fn consume(&mut self, _: usize) {}
        }
        let mut r = Fails(true);
        let first = read_kernel_line(&mut r);
        assert_eq!(first.defect().unwrap(), "could not be read: boom");
        assert!(
            matches!(read_kernel_line(&mut r), KernelLine::Path { path: p, .. } if p.ends_with("ok.out"))
        );
    }

    #[test]
    fn a_failure_has_its_reason_and_no_run_time() {
        let out = text(failure("FNEC: NO"));
        assert!(out.contains("FNEC: NO"), "{out}");
        assert!(!out.contains("RUN TIME"), "{out}");
    }
}
