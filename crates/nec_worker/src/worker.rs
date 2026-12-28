use base64::Engine;
use std::io::{BufRead, Write};

use crate::protocol::{
    read_bounded_line, readable_task_id, shown_bytes, BoundedRead, UNKNOWN_TASK_ID,
};
use crate::protocol::{ErrorCode, Impedance, TaskMessage, TaskResult};
use crate::solve::SolveError;
use nec_solver::surface_wave::GroundSolver;

/// The protocol's maximum message size, re-exported from its one owner,
/// [`crate::protocol::MAX_LINE_BYTES`] — it lived here until the controller's
/// read needed it too (FND-331).
pub use crate::protocol::MAX_LINE_BYTES;

/// Why [`run_worker_stdio`] stopped before EOF or a shutdown command.
#[derive(Debug)]
#[non_exhaustive]
pub enum WorkerStreamError {
    /// Reading the task stream failed (FND-446).
    Read(std::io::Error),
    /// Writing an answer, or flushing it, failed (FND-447).
    Write(std::io::Error),
}

impl std::fmt::Display for WorkerStreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read(e) => write!(f, "reading the task stream failed ({e})"),
            Self::Write(e) => write!(f, "writing an answer failed ({e})"),
        }
    }
}

// The inner error is in `Display`, so it is not also offered as `source()`:
// a caller walking the chain would print it twice.
impl std::error::Error for WorkerStreamError {}

/// Write one answer line and flush it. Every line the worker writes goes
/// through here, once, at the end of the loop body (FND-447).
///
/// The caller stops at the first error, whatever its kind: `write_all` does not
/// say how much of the line went out before it failed, so the stream's framing
/// is unknown afterwards, and a retry or the next answer would splice onto a
/// half line. A half line followed by the worker's exit is what the controller
/// already refuses as unreadable. (`Interrupted` is retried inside `write_all`.)
fn send<W: Write>(writer: &mut W, line: &str) -> std::io::Result<()> {
    writeln!(writer, "{line}").and_then(|()| writer.flush())
}

/// Run the worker stdio event loop.
///
/// Reads newline-delimited JSON task messages from `reader` and writes
/// newline-delimited JSON result messages to `writer`.  Returns `Ok` at EOF or
/// when a `{"cmd":"shutdown"}` message is received.
///
/// # Errors
///
/// [`WorkerStreamError::Read`]: a read error on `reader`, returned as it is and
/// with nothing more written. It used to end the loop as EOF does, so a worker
/// whose task stream failed exited 0 with nothing said (FND-446). No
/// `"unknown"` error line is written for it: the controller would take that as
/// the answer of the task in flight (FND-326) and file the worker's death as
/// that task's fault.
///
/// [`WorkerStreamError::Write`]: writing or flushing an answer failed. Every
/// such error was discarded, so a worker whose answers went nowhere read and
/// solved task after task (FND-447). Nothing more is read after it.
pub fn run_worker_stdio<R: BufRead, W: Write>(
    reader: R,
    mut writer: W,
) -> Result<(), WorkerStreamError> {
    let mut reader = reader;
    let mut buf: Vec<u8> = Vec::new();
    loop {
        // Bounded, not `reader.lines()`. That grew a String until the line ended
        // or the machine did, while `protocol.rs` documented a 4 MiB maximum that
        // nothing enforced — a limit that exists only in prose is not a limit
        // (FND-096). The read is the protocol's one bounded read, shared with the
        // controller's side (FND-331): it caps the read itself, so the
        // allocation never happens, and drains an over-long line's tail.
        let answer = match read_bounded_line(&mut reader, &mut buf) {
            Ok(BoundedRead::Eof) => return Ok(()),
            Err(e) => return Err(WorkerStreamError::Read(e)),
            // Through `json!`, like every other line this worker writes
            // (FND-431's gate allows no hand-quoted value).
            Ok(BoundedRead::TooLong) => serde_json::json!({
                "status": "error",
                "task_id": UNKNOWN_TASK_ID,
                "frequency_hz": 0.0,
                "error_code": "resource_exhausted",
                "error_message": format!(
                    "task line exceeds the {MAX_LINE_BYTES}-byte protocol maximum"
                ),
                "warnings": [],
            })
            .to_string(),
            // Refused, not decoded lossily (FND-441): a byte that is not UTF-8
            // inside the task id became U+FFFD, the echoed id matched no task,
            // and the controller skipped the answer as a stray, waited out its
            // deadline and evicted a healthy worker. The id is not read from
            // such a line at all: `"unknown"` answers the one task in flight.
            Ok(BoundedRead::Line) => match String::from_utf8(std::mem::take(&mut buf)) {
                Err(e) => {
                    let at = e.utf8_error().valid_up_to();
                    let bytes = e.into_bytes();
                    serde_json::json!({
                        "status": "error",
                        "task_id": UNKNOWN_TASK_ID,
                        "frequency_hz": 0.0,
                        "error_code": "parse_error",
                        "error_message": format!(
                            "transport: the task line is not UTF-8 text (byte {} at offset {at}), \
                             so no deck was read",
                            shown_bytes(&bytes[at..at + 1])
                        ),
                        "warnings": [],
                    })
                    .to_string()
                }
                Ok(line) => {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if is_shutdown(trimmed) {
                        return Ok(());
                    }
                    let result = process_task_caught(trimmed);
                    match serde_json::to_string(&result) {
                        Ok(s) => s,
                        // Through `json!`, so the error's text is escaped (FND-431).
                        Err(e) => serde_json::json!({
                            "status": "error",
                            "task_id": UNKNOWN_TASK_ID,
                            "frequency_hz": 0.0,
                            "error_code": "internal",
                            "error_message": format!("serialization error: {e}"),
                        })
                        .to_string(),
                    }
                }
            },
        };
        send(&mut writer, &answer).map_err(WorkerStreamError::Write)?;
    }
}

fn is_shutdown(line: &str) -> bool {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(line) {
        return val.get("cmd") == Some(&serde_json::Value::String("shutdown".to_string()));
    }
    false
}

/// [`process_task`], with an unwinding panic turned into a result line.
///
/// A panic used to unwind out of `main` with nothing written, so the controller
/// saw EOF — which is a dropped connection, which triggers reconnect-and-resend,
/// which walks the task across the pool. Emitting a COMPLETE line instead keeps
/// the whole chain on the already-tested `TaskResult::Error` lane: no EOF, no
/// reconnect, no resend, no eviction (FND-102). The design doc has defined
/// `internal` as "catch-all for unexpected panics" the entire time.
///
/// Safe to resume after: `process_task` takes a `&str` and returns a value,
/// holding no state across calls, and no `[profile]` section anywhere sets
/// `panic = "abort"`, so unwinding is live.
///
/// **What it does not cover, stated because a half-covered guarantee is worse
/// than a named gap:** only unwinding panics on this thread. An OOM kill, a
/// stack overflow or an explicit abort still ends the process with no line — and
/// the GPU lane can panic on a wgpu-internal thread or simply hang the device,
/// which is FND-101's bucket, not this one. The deadline and the retry budget
/// are what cover those; this covers the case the protocol already promised to.
fn process_task_caught(line: &str) -> TaskResult {
    let task_id = readable_task_id(line).unwrap_or_else(|| UNKNOWN_TASK_ID.to_string());
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| process_task(line))) {
        Ok(result) => result,
        Err(payload) => {
            let what = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic with a non-string payload".to_string());
            TaskResult::Error {
                task_id,
                frequency_hz: 0.0,
                error_code: ErrorCode::Internal,
                error_message: format!("worker panicked: {what}"),
                warnings: Vec::new(),
            }
        }
    }
}

pub(crate) fn process_task(line: &str) -> TaskResult {
    // Test-only, and the only way to exercise the loop's panic path: nothing a
    // deck can contain panics the solver today, which is the point of the eight
    // hostile decks the audit drove through it.
    #[cfg(test)]
    if line.contains("PANIC_FOR_TEST") {
        panic!("deliberate test panic");
    }
    let task: TaskMessage = match serde_json::from_str(line) {
        Ok(t) => t,
        Err(e) => {
            return TaskResult::Error {
                // The id when the line names one (FND-355), else the sentinel.
                task_id: readable_task_id(line).unwrap_or_else(|| UNKNOWN_TASK_ID.to_string()),
                frequency_hz: 0.0,
                error_code: ErrorCode::ParseError,
                error_message: format!(
                    "transport: the task line could not be decoded, so no deck was read: {e}"
                ),
                // Nothing has been parsed yet, so there are no deck caveats to
                // report — these three failures happen before there is a deck.
                //
                // The code stays `ParseError` because `ErrorCode` is an
                // externally-tagged serde enum with no `#[serde(other)]`: a new
                // variant fails an older controller's whole result line, which
                // the pool then reads as a dead worker and evicts. So the
                // *message* carries the distinction instead, opening with
                // "transport:" and saying no deck was read — the protocol doc
                // records this as a known imprecision (FND-060).
                warnings: Vec::new(),
            };
        }
    };

    let task_id = task.task_id.clone();
    let freq_hz = task.frequency_hz;
    let basis = task.solver_config.basis.clone();
    let exec = task.solver_config.exec.clone();

    // How the ground is solved; which ground it is, the deck's own `GN` card says. A value
    // this worker cannot honour is refused and not ignored (FND-013, FND-019).
    let ground_solver = match task.solver_config.ground_model.as_str() {
        "none" => GroundSolver::Rcm,
        named => match GroundSolver::from_flag(named) {
            Some(g) => g,
            None => {
                return TaskResult::Error {
                    task_id,
                    frequency_hz: freq_hz,
                    error_code: ErrorCode::UnsupportedConfig,
                    error_message: format!(
                        "solver_config.ground_model = '{named}' is not honoured: the worker \
                         takes the ground from the deck's GN card, and this field says how it \
                         is solved: 'none' or 'rcm', the reflection coefficient, or \
                         'sommerfeld', with the surface wave"
                    ),
                    warnings: Vec::new(),
                };
            }
        },
    };

    let deck_bytes = match decode_b64(&task.deck_b64) {
        Ok(b) => b,
        Err(e) => {
            return TaskResult::Error {
                task_id,
                frequency_hz: freq_hz,
                error_code: ErrorCode::ParseError,
                error_message: format!(
                    "transport: the task's base64 deck payload could not be decoded, so no deck was read: {e}"
                ),
                warnings: Vec::new(),
            };
        }
    };

    let deck_str = match std::str::from_utf8(&deck_bytes) {
        Ok(s) => s,
        Err(e) => {
            return TaskResult::Error {
                task_id,
                frequency_hz: freq_hz,
                error_code: ErrorCode::ParseError,
                error_message: format!(
                    "transport: the decoded payload is not valid UTF-8, so no deck was read: {e}"
                ),
                warnings: Vec::new(),
            };
        }
    };

    let deck_str = deck_str.to_string();

    // Reporting form: a deck can be both flawed and refused, and the plain
    // `Result` loses the flaw when it reports the refusal (FND-059).
    let (outcome, warnings) = crate::solve::solve_deck_reporting_warnings(
        &deck_str,
        freq_hz,
        &basis,
        &exec,
        ground_solver,
    );
    match outcome {
        Ok(fp) => {
            // Since FND-429 the shared pricing refuses a non-finite impedance
            // before this point (as `SingularMatrix`, solve.rs); this stays as the
            // wire contract's own guard. A non-finite impedance serialises as JSON
            // `null` in a plain `f64` field, and the resulting line cannot be deserialised at all — so
            // the controller sees a broken worker rather than a bad task. Report
            // it as what it is (FND-117). `Impedance` is two plain `f64`s, so
            // this must be caught before the line is built, not after.
            if !fp.impedance_re.is_finite() || !fp.impedance_im.is_finite() {
                return TaskResult::Error {
                    task_id,
                    frequency_hz: freq_hz,
                    error_code: ErrorCode::SingularMatrix,
                    error_message: format!(
                        "the solve produced a non-finite feedpoint impedance \
                         ({} + j{}), so it did not converge",
                        fp.impedance_re, fp.impedance_im
                    ),
                    warnings,
                };
            }
            let vswr = vswr(fp.impedance_re, fp.impedance_im, 50.0);
            TaskResult::Ok {
                task_id,
                frequency_hz: freq_hz,
                impedance: Impedance {
                    re_ohm: fp.impedance_re,
                    im_ohm: fp.impedance_im,
                },
                vswr_50: vswr,
                feedpoint_current_mag: fp.current_mag,
                feedpoint_current_phase_deg: fp.current_phase_deg,
                exec_used: fp.exec_used,
                mesh: crate::protocol::MESH.to_string(),
                hallen_basis: fp.hallen_basis.to_string(),
                ground_solved: fp.ground_solved.to_string(),
                warnings: fp.warnings,
            }
        }
        Err(e) => {
            // Exhaustive on purpose. This was a catch-all onto `ParseError`, so a
            // deck that parsed cleanly — and that the local CLI solves — crossed
            // the wire as `parse_error`, sending the reader hunting for a syntax
            // mistake that is not there. A plane-wave (`EX 1`) receive deck is the
            // live case: it is refused as `UnsupportedConfig`, a statement about what
            // this worker supports, not about the deck's syntax (FND-049).
            //
            // Listing every variant means a new `SolveError` forces a decision
            // here at compile time instead of silently inheriting the wrong code —
            // the mistake the catch-all made once already.
            //
            // Mapped onto existing `ErrorCode`s rather than adding one: the enum is
            // serialised on the wire, so a new variant breaks an older controller's
            // deserialisation outright, unlike the additive `warnings` field.
            let error_code = match &e {
                SolveError::ParseError(_) => ErrorCode::ParseError,
                SolveError::SingularMatrix(_) => ErrorCode::SingularMatrix,
                SolveError::GeometryError(_) | SolveError::UnsupportedConfig(_) => {
                    ErrorCode::UnsupportedConfig
                }
                // The first producer of this code. It has been in the enum — and
                // so deserialisable by every released controller — since the
                // crate's first commit, which is why a too-big deck can be given
                // its own code without the wire break a new variant would mean.
                SolveError::ResourceExhausted(_) => ErrorCode::ResourceExhausted,
            };
            TaskResult::Error {
                task_id,
                frequency_hz: freq_hz,
                error_code,
                error_message: e.to_string(),
                warnings,
            }
        }
    }
}

fn decode_b64(s: &str) -> Result<Vec<u8>, base64::DecodeError> {
    base64::engine::general_purpose::STANDARD.decode(s)
}

fn vswr(z_re: f64, z_im: f64, z0: f64) -> f64 {
    let num_sq = (z_re - z0).powi(2) + z_im.powi(2);
    let den_sq = (z_re + z0).powi(2) + z_im.powi(2);
    if den_sq < 1e-100 {
        return f64::INFINITY;
    }
    let gamma = num_sq.sqrt() / den_sq.sqrt();
    // `gamma` is NaN when both sums overflowed to infinity, which happens for a
    // finite but astronomical |Z| (roughly 1e154 and up). That IS an open
    // circuit, so the honest answer is infinite SWR — and saying so here is what
    // makes the wire invariant "null means infinite" true by construction rather
    // than by luck (FND-117).
    if gamma.is_nan() || gamma >= 1.0 {
        return f64::INFINITY;
    }
    (1.0 + gamma) / (1.0 - gamma)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    #[test]
    fn vswr_matched_load_is_1() {
        let v = vswr(50.0, 0.0, 50.0);
        assert!((v - 1.0).abs() < 1e-9);
    }

    #[test]
    fn vswr_open_circuit_is_infinite() {
        let v = vswr(1e100, 0.0, 50.0);
        assert!(v.is_infinite());
    }

    #[test]
    fn vswr_short_circuit_is_infinite() {
        let v = vswr(0.0, 0.0, 50.0);
        assert!(v.is_infinite());
    }

    #[test]
    fn vswr_known_mismatch() {
        let v = vswr(100.0, 0.0, 50.0);
        assert!((v - 2.0).abs() < 1e-9);
    }

    #[test]
    fn vswr_reactive_load() {
        let v = vswr(50.0, 50.0, 50.0);
        assert!(v > 1.0);
        assert!(v.is_finite());
    }

    #[test]
    fn vswr_negative_resistance_is_infinite() {
        let v = vswr(-10.0, 0.0, 50.0);
        assert!(v.is_infinite());
    }

    #[test]
    fn decode_b64_roundtrip() {
        let data = b"hello world";
        let encoded = base64::engine::general_purpose::STANDARD.encode(data);
        let decoded = decode_b64(&encoded).unwrap();
        assert_eq!(decoded, data);
    }

    #[test]
    fn decode_b64_invalid_input() {
        assert!(decode_b64("!!!not-base64!!!").is_err());
    }

    #[test]
    fn decode_b64_empty_string() {
        let decoded = decode_b64("").unwrap();
        assert!(decoded.is_empty());
    }

    #[test]
    fn is_shutdown_detects_cmd_shutdown() {
        assert!(is_shutdown(r#"{"cmd":"shutdown"}"#));
        assert!(is_shutdown(r#"  {"cmd":"shutdown"}  "#));
    }

    #[test]
    fn is_shutdown_rejects_other_json() {
        assert!(!is_shutdown(r#"{"task_id":"t1"}"#));
        assert!(!is_shutdown(r#"not json"#));
        assert!(!is_shutdown(""));
    }

    #[test]
    fn process_task_malformed_json_returns_error() {
        let result = process_task("not json at all");
        assert!(!result.is_ok());
        assert_eq!(result.task_id(), "unknown");
    }

    #[test]
    fn process_task_missing_fields_returns_error() {
        let result = process_task(r#"{"task_id":"t1"}"#);
        assert!(!result.is_ok());
        // FND-355: the line names its task, so the answer does too.
        assert_eq!(result.task_id(), "t1");
    }

    /// FND-355: a line that cannot be decoded as a task but names one is answered
    /// with that id; the cases that name none keep the sentinel, and a duplicated
    /// `task_id` names none (a `Value` would keep the last and let a corrupted line
    /// name another task).
    #[test]
    fn an_undecodable_line_is_answered_by_the_id_it_names_when_readable() {
        let named = [
            r#"{"task_id":"t1","frequency_hz":null}"#,
            r#"{"task_id":"t1","deck_hash":"x","deck_b64":"","solver_config":{},"frequency_hz":"fast"}"#,
            r#"{"task_id":"t1","frequency_hz":1.0,"deck_b64":7}"#,
        ];
        for line in named {
            let r = process_task(line);
            assert!(!r.is_ok(), "{line}");
            assert_eq!(r.task_id(), "t1", "{line}");
            assert_eq!(process_task_caught(line).task_id(), "t1", "{line}");
        }
        let unnamed = [
            "not json",
            r#"{"task_id":7,"frequency_hz":null}"#,
            r#"{"task_id":null}"#,
            r#"{"task_id":{"a":1}}"#,
            r#"{"frequency_hz":1.0}"#,
            r#"["t1"]"#,
            r#"{"task_id":"a","task_id":"b"}"#,
        ];
        for line in unnamed {
            let r = process_task(line);
            assert!(!r.is_ok(), "{line}");
            assert_eq!(r.task_id(), "unknown", "{line}");
            assert_eq!(process_task_caught(line).task_id(), "unknown", "{line}");
        }
    }

    /// The panic path names the task when its line decodes (unchanged), and now
    /// also when only its id is readable.
    #[test]
    fn a_panic_names_the_task_whose_id_is_readable() {
        let r = process_task_caught(r#"{"task_id":"p1","PANIC_FOR_TEST":true}"#);
        assert_eq!(r.task_id(), "p1");
    }

    /// Build a task line for `deck`, so a test can drive the wire boundary rather
    /// than the solver underneath it — which is where the mislabel was visible.
    fn task_line(deck: &str) -> String {
        let b64 = base64::engine::general_purpose::STANDARD.encode(deck);
        format!(
            r#"{{"task_id":"t1","deck_hash":"abc","deck_b64":"{b64}",
                "solver_config":{{"basis":"hallen","ground_model":"none"}},
                "frequency_hz":14.2e6}}"#
        )
    }

    /// FND-102: a panic becomes a result line, not an EOF.
    ///
    /// Unwinding out of `main` left the controller looking at a dropped
    /// connection, which is what triggers reconnect-and-resend and walks the
    /// task across the pool. A complete `internal` line keeps it on the
    /// `TaskResult::Error` lane, where nothing is retried and nothing is evicted.
    ///
    /// The second assertion is the load-bearing one: the worker must still be
    /// there afterwards. A catch that answered once and then wedged or exited
    /// would satisfy the first assertion and none of the point.
    #[test]
    fn a_panic_becomes_an_internal_result_and_the_worker_carries_on() {
        let deck = "CE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE\nEX 0 1 11 0 1.0 0.0\n\
                    FR 0 1 0 0 14.2 0\nEN\n";
        let b64 = base64::engine::general_purpose::STANDARD.encode(deck);
        let mut input = String::new();
        input.push_str(
            r#"{"task_id":"PANIC_FOR_TEST","deck_hash":"h","deck_b64":"","solver_config":{"basis":"hallen","ground_model":"none"},"frequency_hz":14.2e6}"#,
        );
        input.push('\n');
        input.push_str(&format!(
            r#"{{"task_id":"after","deck_hash":"h","deck_b64":"{b64}","solver_config":{{"basis":"hallen","ground_model":"none"}},"frequency_hz":14.2e6}}"#
        ));
        input.push('\n');
        input.push_str("{\"cmd\":\"shutdown\"}\n");

        let mut out: Vec<u8> = Vec::new();
        // The panic is caught on this thread, so libtest's capture keeps its message
        // off the terminal. No hook swap: the panic hook is process-wide, and
        // replacing it silenced any sibling test that panicked meanwhile (FND-495).
        run_worker_stdio(std::io::BufReader::new(input.as_bytes()), &mut out).unwrap();

        let text = String::from_utf8_lossy(&out);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "one line per task, panic included:\n{text}");
        assert!(
            lines[0].contains(r#""error_code":"internal""#) && lines[0].contains("worker panicked"),
            "a panic must cross the wire as the code the design doc reserves for \
             it: {}",
            lines[0]
        );
        assert!(
            lines[1].contains(r#""status":"ok""#),
            "the worker must answer the next task after a panic: {}",
            lines[1]
        );
    }

    /// FND-096: a line longer than the protocol's documented maximum is refused
    /// rather than grown.
    ///
    /// `protocol.rs` has said "Maximum message size: 4 MiB" since the crate's
    /// first commit while the read loop used `reader.lines()`, which grows a
    /// String until the line ends. A peer that never sends a newline took the
    /// process down. The bound is on the READ, so the allocation never happens —
    /// this test would otherwise have to build the very string it is guarding
    /// against, which is the trap the FND-125 cap tests fell into.
    #[test]
    fn an_over_long_line_is_refused_and_the_worker_keeps_going() {
        let deck = "CE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE\nEX 0 1 11 0 1.0 0.0\n\
                    FR 0 1 0 0 14.2 0\nEN\n";
        let mut input = String::new();
        // One over-long line, then a perfectly good task after it.
        input.push_str(&"x".repeat(MAX_LINE_BYTES as usize + 10));
        input.push('\n');
        // On ONE line: `task_line` wraps for readability, which is invisible to
        // the tests that hand it straight to `process_task` and fatal to a
        // line-based reader.
        let b64 = base64::engine::general_purpose::STANDARD.encode(deck);
        input.push_str(&format!(
            r#"{{"task_id":"t1","deck_hash":"abc","deck_b64":"{b64}","solver_config":{{"basis":"hallen","ground_model":"none"}},"frequency_hz":14.2e6}}"#
        ));
        input.push('\n');
        input.push_str("{\"cmd\":\"shutdown\"}\n");

        let mut out: Vec<u8> = Vec::new();
        run_worker_stdio(std::io::BufReader::new(input.as_bytes()), &mut out).unwrap();
        let text = String::from_utf8_lossy(&out);
        let lines: Vec<&str> = text.lines().collect();

        assert_eq!(
            lines.len(),
            2,
            "one refusal for the long line, one result for the good task:\n{text}"
        );
        assert!(
            lines[0].contains("resource_exhausted") && lines[0].contains("protocol maximum"),
            "the over-long line must be refused by name: {}",
            lines[0]
        );
        // The decisive half: the tail of the over-long line must NOT have been
        // read as a second message, and the worker must still answer the next
        // real task.
        assert!(
            lines[1].contains(r#""status":"ok""#),
            "the worker must keep going and answer the next task: {}",
            lines[1]
        );
    }

    /// FND-441: a task line that is not UTF-8 text is refused by name and
    /// answered as `"unknown"`, and the worker keeps going. Two complete task
    /// lines, each with one byte 0xFF: in `deck_hash` (a lossy read solved it,
    /// `"status":"ok"`) and inside `task_id` (a lossy read echoed an id with
    /// U+FFFD, which the controller skips as a stray and evicts the worker over).
    #[test]
    fn a_task_line_that_is_not_text_is_refused_and_the_worker_keeps_going() {
        let deck = "CE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE\nEX 0 1 11 0 1.0 0.0\n\
                    FR 0 1 0 0 14.2 0\nEN\n";
        let b64 = base64::engine::general_purpose::STANDARD.encode(deck);
        let line = |id: &str, hash: &str| {
            format!(
                r#"{{"task_id":"{id}","deck_hash":"{hash}","deck_b64":"{b64}","solver_config":{{"basis":"hallen","ground_model":"none"}},"frequency_hz":14.2e6}}"#
            )
            .into_bytes()
        };
        let mut input: Vec<u8> = Vec::new();
        for l in [
            line("t1", "ab\u{1}c"),
            line("t\u{1}2", "abc"),
            line("t3", "abc"),
        ] {
            // The marker byte 0x01 becomes the byte that is not UTF-8.
            input.extend(l.into_iter().map(|b| if b == 1 { 0xFF } else { b }));
            input.push(b'\n');
        }
        input.extend_from_slice(b"{\"cmd\":\"shutdown\"}\n");

        let mut out: Vec<u8> = Vec::new();
        run_worker_stdio(std::io::BufReader::new(&input[..]), &mut out).unwrap();
        let text = String::from_utf8(out).expect("the worker writes UTF-8");
        let lines: Vec<serde_json::Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).expect("each answer is JSON"))
            .collect();
        assert_eq!(lines.len(), 3, "one answer per task line:\n{text}");
        for (n, answer) in lines[..2].iter().enumerate() {
            assert_eq!(answer["status"], "error", "line {n}: {answer}");
            assert_eq!(answer["task_id"], UNKNOWN_TASK_ID, "line {n}: {answer}");
            assert_eq!(answer["error_code"], "parse_error", "line {n}: {answer}");
            let msg = answer["error_message"].as_str().unwrap_or_default();
            assert!(
                msg.contains("not UTF-8 text (byte \\xff at offset"),
                "line {n} must name the byte: {msg}"
            );
        }
        // The control: the clean line after them is solved.
        assert_eq!(lines[2]["status"], "ok", "{}", lines[2]);
        assert_eq!(lines[2]["task_id"], "t3", "{}", lines[2]);
    }

    /// FND-129: the worker reaches the shared refusal too.
    ///
    /// Four frontends, four routes to one `pre_solve_error`. Each needs its own
    /// test that the route exists, because a unit test on the refusal itself
    /// stays green for all of them when the wiring is dropped — verified by
    /// sabotage, not assumed.
    #[test]
    fn a_deck_with_two_current_sources_is_refused() {
        let deck = "CE\nGW 1 21 0 0 -5.0 0 0 5.0 0.001\nGW 2 21 3.0 0 -5.0 3.0 0 5.0 0.001\nGE\n\
                    EX 4 1 11 0 1.0 0.0\nEX 4 2 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let result = process_task(&task_line(deck));
        let TaskResult::Error {
            error_code,
            error_message,
            ..
        } = &result
        else {
            panic!("expected a refusal for two current sources: {result:?}");
        };
        assert_eq!(*error_code, ErrorCode::UnsupportedConfig);
        assert!(
            error_message.contains("2 current sources"),
            "the refusal must say what it found: {error_message}"
        );
    }

    /// FND-305 (U3): the worker reaches the TL/NT-port refusal too, through
    /// `pre_solve_error_at`; a unit test on the refusal stays green without it.
    #[test]
    fn a_network_port_on_a_doubly_fed_segment_is_refused() {
        let deck = "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGW 2 21 1 0 -2.5 1 0 2.5 0.001\nGE 0\n\
                    EX 0 1 11 0 1 0\nEX 0 1 11 0 0.5 0\nTL 1 11 2 11 50 0 0 0 0 0\n\
                    FR 0 1 0 0 29.9 0\nEN\n";
        let result = process_task(&task_line(deck));
        let TaskResult::Error {
            error_code,
            error_message,
            ..
        } = &result
        else {
            panic!("expected a refusal for a port on a doubly-fed segment: {result:?}");
        };
        assert_eq!(*error_code, ErrorCode::UnsupportedConfig);
        assert!(
            error_message.contains("TL/NT: a port on tag 1 segment 11"),
            "{error_message}"
        );
        // Control: one card with the same line solves.
        let one = deck.replace("EX 0 1 11 0 1 0\n", "");
        let result = process_task(&task_line(&one));
        assert!(matches!(result, TaskResult::Ok { .. }), "{result:?}");
    }

    /// FND-125: an over-large deck is well-formed and its geometry is supported —
    /// it is simply too big. That is a different remedy from "this config is not
    /// supported", so it gets `ResourceExhausted`, which had been on the wire
    /// with no producer since this crate's first commit.
    ///
    /// The wire boundary is the thing under test, not the geometry check: the
    /// `SolveError` variant is one `match` away from silently inheriting
    /// `UnsupportedConfig`, which is exactly how FND-049 happened.
    #[test]
    fn an_oversized_deck_crosses_the_wire_as_resource_exhausted() {
        // 100 000 segments: past MAX_SEGMENTS by 10x, and ~13 MB rather than a
        // memory bomb should the geometry guard ever be removed.
        let deck = "CE\nGW 1 100000 0 0 -5.282 0 0 5.282 0.001\nGE\n\
                    EX 0 1 1 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let result = process_task(&task_line(deck));
        let TaskResult::Error {
            error_code,
            error_message,
            ..
        } = &result
        else {
            panic!("expected a refusal for an oversized deck: {result:?}");
        };
        assert_eq!(*error_code, ErrorCode::ResourceExhausted);
        // The message too: `ResourceExhausted` must not become the new catch-all
        // that `ParseError` once was.
        assert!(
            error_message.contains("segments"),
            "message should name what ran out: {error_message}"
        );
    }

    /// FND-049: the catch-all stamped `ParseError` on every error it had not
    /// named, so a deck that **parsed cleanly** crossed the wire as `parse_error`.
    ///
    /// A plane-wave receive deck is the live case: it has no driven feedpoint, so
    /// the worker refuses it as `UnsupportedConfig` — a statement about what this worker
    /// supports, not about the deck's syntax. The local CLI solves the same deck.
    #[test]
    fn a_cleanly_parsed_deck_is_not_reported_as_a_parse_error() {
        // `EX 1` is an incident plane wave: no driven source for the worker to
        // price, but nothing wrong with the text.
        let deck = "CM plane-wave receive deck\nCE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\n\
                    EX 1 1 1 0 0.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let result = process_task(&task_line(deck));
        let TaskResult::Error {
            error_code,
            error_message,
            ..
        } = &result
        else {
            panic!("expected an error for a deck with no driven feedpoint: {result:?}");
        };
        assert_ne!(
            *error_code,
            ErrorCode::ParseError,
            "a deck that parsed cleanly must not cross the wire as parse_error; \
             message was: {error_message}"
        );
        assert_eq!(*error_code, ErrorCode::UnsupportedConfig);
    }

    /// FND-059: a deck can be **both flawed and refused**, and the plain `Result`
    /// shape reported the refusal while losing the flaw. Here the deck carries an
    /// unrecognised card *and* has no driven feedpoint: the reader was told the
    /// solve stopped and never that a line was ignored on the way there — which is
    /// often the reason it stopped.
    #[test]
    fn a_refused_deck_still_reports_the_caveats_it_earned() {
        let deck = "CM flawed and refused\nCE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\n\
                    PQ 0\nEX 1 1 1 0 0.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let result = process_task(&task_line(deck));
        let TaskResult::Error {
            error_code,
            error_message,
            warnings,
            ..
        } = &result
        else {
            panic!("expected a refusal for a deck with no driven feedpoint: {result:?}");
        };
        assert_eq!(*error_code, ErrorCode::UnsupportedConfig);
        // The message, not just the code: `UnsupportedConfig` is also what an
        // earlier RHS failure yields, so asserting the code alone would let a
        // reclassification silently certify the wrong exit as the tested one.
        assert!(
            error_message.contains("receiving antenna has no feedpoint"),
            "expected the receive-deck exit, got: {error_message}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("PQ ignored")),
            "the ignored card must survive the refusal: {warnings:?}"
        );
    }

    /// The residual half of FND-059: a flaw found *later* than the parse must also
    /// survive a refusal. A skipped `LD` is a stamp-level caveat, and stamps used
    /// to be computed after the RHS build — so a deck with a bad `LD` **and** an
    /// `EX` naming a missing segment reported the refusal with the flaw missing.
    /// Found by review after the first fix, by walking every error exit and asking
    /// which caveats existed yet at each one.
    #[test]
    fn a_flaw_found_after_parsing_also_survives_a_refusal() {
        // The note is the segment-0 reading of the NT; it used to be a skipped
        // LD 9, which is refused before the solve now (FND-161).
        let deck = "CM card note, and a source on a segment that is not there\nCE\n\
                    GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nNT 1 0 1 0 0.001 0 0 0 0 0\n\
                    EX 0 1 999 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let result = process_task(&task_line(deck));
        let TaskResult::Error {
            error_message,
            warnings,
            ..
        } = &result
        else {
            panic!("expected a refusal for an EX naming a missing segment: {result:?}");
        };
        assert!(
            error_message.contains("999"),
            "the refusal must name the missing segment: {error_message}"
        );
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("interpreting segment 0")),
            "the card note must survive the refusal: {warnings:?}"
        );
    }

    /// FND-059 at the receive-deck refusal: a flaw found at the stamps survives
    /// it. The refusal runs after the stamps; ahead of them, the note is lost.
    #[test]
    fn a_receive_deck_refusal_keeps_the_stamp_caveats() {
        let deck = "CM card note, and a plane wave\nCE\n\
                    GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nNT 1 0 1 0 0.001 0 0 0 0 0\n\
                    EX 1 1 1 0 30 0 0\nFR 0 1 0 0 14.2 0\nEN\n";
        let result = process_task(&task_line(deck));
        let TaskResult::Error {
            error_message,
            warnings,
            ..
        } = &result
        else {
            panic!("expected a receive-deck refusal: {result:?}");
        };
        assert!(
            error_message.contains("receiving antenna has no feedpoint"),
            "{error_message}"
        );
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("interpreting segment 0")),
            "the card note must survive the refusal: {warnings:?}"
        );
    }

    /// An EX type outside 0-5 is refused for what it is. `feedpoints` skips such
    /// a card, so a receive-deck check placed ahead of the RHS build called this
    /// deck a receive deck and sent the reader to frontends that refuse it too.
    #[test]
    fn an_unknown_ex_type_is_not_called_a_receive_deck() {
        let deck = "CE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\n\
                    EX 9 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let result = process_task(&task_line(deck));
        let TaskResult::Error { error_message, .. } = &result else {
            panic!("expected a refusal: {result:?}");
        };
        assert!(error_message.contains("EX type 9"), "{error_message}");
        assert!(!error_message.contains("receiving"), "{error_message}");
    }

    /// ...and a deck refused before anything was parsed reports none, rather than
    /// inventing caveats for a deck that never existed.
    #[test]
    fn a_task_refused_before_parsing_reports_no_caveats() {
        let result = process_task(
            r#"{"task_id":"t1","deck_hash":"a","deck_b64":"!!!bad!!!",
            "solver_config":{"basis":"hallen","ground_model":"none"},"frequency_hz":14e6}"#,
        );
        let TaskResult::Error { warnings, .. } = &result else {
            panic!("expected an error: {result:?}");
        };
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// FND-019: a `ground_model` this worker does not know is refused, not discarded, and the
    /// refusal says where the ground comes from.
    #[test]
    fn a_ground_model_the_worker_cannot_honour_is_refused_not_ignored() {
        let deck = "CM d\nCE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\n\
                    EX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let b64 = base64::engine::general_purpose::STANDARD.encode(deck);
        let line = format!(
            r#"{{"task_id":"t1","deck_hash":"a","deck_b64":"{b64}",
                "solver_config":{{"basis":"hallen","ground_model":"perfect"}},
                "frequency_hz":14.2e6}}"#
        );
        let TaskResult::Error {
            error_code,
            error_message,
            ..
        } = process_task(&line)
        else {
            panic!("a ground model the worker cannot honour must be refused");
        };
        assert_eq!(error_code, ErrorCode::UnsupportedConfig);
        assert!(error_message.contains("'perfect'"), "{error_message}");
        assert!(error_message.contains("GN card"), "{error_message}");
    }

    /// The negative control: `"none"` is what every controller sends, and it must
    /// keep working — refusing it would break every distributed run.
    #[test]
    fn the_default_ground_model_is_accepted() {
        let deck = "CM d\nCE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\n\
                    EX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        assert!(
            process_task(&task_line(deck)).is_ok(),
            "the ordinary distributed path must be unaffected"
        );
    }

    /// FND-526: the task's `ground_model` decides how the deck's real ground is solved, and
    /// the reply names it: `"none"`, `"rcm"` and no field at all are one solve.
    #[test]
    fn a_task_says_how_the_ground_is_solved_and_the_reply_which_it_was() {
        let run = |up: f64, n: u32, basis: &str, field: &str, gn: &str| {
            let deck = format!(
                "CE\nGW 1 {n} -2.5 0 {up} 2.5 0 {up} 0.001\nGE 0\n{gn}EX 0 1 {} 0 1 0\n\
                 FR 0 1 0 0 29.9 0\nEN\n",
                n.div_ceil(2)
            );
            let b64 = base64::engine::general_purpose::STANDARD.encode(deck);
            process_task(&format!(
                r#"{{"task_id":"t1","deck_hash":"a","deck_b64":"{b64}",
                    "solver_config":{{"basis":"{basis}"{field}}},"frequency_hz":29.9e6}}"#
            ))
        };
        let solved = |up: f64, n: u32, basis: &str, field: &str, gn: &str| match run(
            up, n, basis, field, gn,
        ) {
            TaskResult::Ok {
                impedance,
                ground_solved,
                ..
            } => (impedance.re_ohm, ground_solved),
            other => panic!("{other:?}"),
        };
        let (soil, linear) = ("GN 2 0 0 0 13 0.005\n", "hallen-linear");
        let wave = r#","ground_model":"sommerfeld""#;
        let absent = solved(0.5, 21, linear, "", soil);
        assert_eq!(absent.1, "rcm");
        for same in ["none", "rcm"] {
            let field = format!(r#","ground_model":"{same}""#);
            assert_eq!(solved(0.5, 21, linear, &field, soil), absent);
        }
        let with = solved(0.5, 21, linear, wave, soil);
        assert_eq!(with.1, "sommerfeld-applied");
        assert!((with.0 - absent.0).abs() > 5.0, "{with:?} {absent:?}");
        assert_eq!(
            solved(0.1, 5, linear, wave, soil).1,
            "sommerfeld-declined-resolution"
        );
        assert_eq!(solved(0.5, 21, linear, wave, "").1, "none");
        let TaskResult::Error {
            error_code,
            error_message,
            ..
        } = run(0.5, 21, "hallen", wave, soil)
        else {
            panic!("the pulse basis has no surface wave to give");
        };
        assert_eq!(error_code, ErrorCode::UnsupportedConfig);
        assert!(error_message.contains("needs basis 'hallen-linear'"));
    }

    /// FND-060: a transport fault and a deck fault shared `ErrorCode::ParseError`
    /// *and* a message shape, so a truncated SSH payload read to the user as a
    /// typo in their antenna file. The code cannot change — a new `ErrorCode`
    /// fails an older controller's whole result line — so the message carries it.
    #[test]
    fn a_transport_fault_does_not_read_as_a_deck_fault() {
        for (line, what) in [
            ("not json at all", "a corrupt task line"),
            (
                r#"{"task_id":"t1","deck_hash":"a","deck_b64":"!!!bad!!!",
                   "solver_config":{"basis":"hallen","ground_model":"none"},"frequency_hz":14e6}"#,
                "an undecodable payload",
            ),
        ] {
            let TaskResult::Error { error_message, .. } = process_task(line) else {
                panic!("{what} must be an error");
            };
            assert!(
                error_message.starts_with("transport:"),
                "{what} must name itself a transport fault: {error_message}"
            );
            assert!(
                error_message.contains("no deck was read"),
                "{what} must say no deck was read: {error_message}"
            );
        }
    }

    /// ...and a genuine deck fault must NOT claim to be a transport one, or the
    /// distinction is decoration.
    #[test]
    fn a_deck_fault_is_not_dressed_as_a_transport_fault() {
        let deck = "CM bad field\nCE\nGW 1 51 zz 0 -5.282 0 0 5.282 0.001\nGE 0\n\
                    EX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let TaskResult::Error { error_message, .. } = process_task(&task_line(deck)) else {
            panic!("expected a parse error");
        };
        assert!(!error_message.starts_with("transport:"), "{error_message}");
    }

    /// The negative control: a genuine syntax error still earns `ParseError`, so
    /// the fix narrowed the code rather than abandoning it.
    #[test]
    fn a_genuinely_unparseable_deck_is_still_a_parse_error() {
        let deck = "CM bad field\nCE\nGW 1 51 zz 0 -5.282 0 0 5.282 0.001\nGE 0\n\
                    EX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let result = process_task(&task_line(deck));
        let TaskResult::Error { error_code, .. } = &result else {
            panic!("expected a parse error: {result:?}");
        };
        assert_eq!(*error_code, ErrorCode::ParseError);
    }

    #[test]
    fn process_task_invalid_base64_returns_error() {
        let input = r#"{
            "task_id":"t1",
            "deck_hash":"abc",
            "deck_b64":"!!!invalid!!!",
            "solver_config":{"basis":"hallen","ground_model":"none"},
            "frequency_hz":14e6
        }"#;
        let result = process_task(input);
        assert!(!result.is_ok());
        if let TaskResult::Error { error_code, .. } = &result {
            assert_eq!(*error_code, ErrorCode::ParseError);
        }
    }

    #[test]
    fn worker_stdio_loop_handles_empty_input() {
        let input = b"";
        let mut output = Vec::new();
        run_worker_stdio(&input[..], &mut output).unwrap();
        assert!(output.is_empty());
    }

    #[test]
    fn worker_stdio_loop_handles_shutdown() {
        let input = b"{\"cmd\":\"shutdown\"}\n";
        let mut output = Vec::new();
        run_worker_stdio(&input[..], &mut output).unwrap();
        assert!(output.is_empty());
    }

    #[test]
    fn worker_stdio_loop_skips_empty_lines() {
        let input = b"\n\n{\"cmd\":\"shutdown\"}\n";
        let mut output = Vec::new();
        run_worker_stdio(&input[..], &mut output).unwrap();
        assert!(output.is_empty());
    }

    /// Serves `data`, then fails every read after it. The failure is
    /// `ErrorKind::Other`, not `Interrupted`: `read_until` retries an
    /// interrupted read for ever.
    struct FailsAfter {
        data: std::io::Cursor<Vec<u8>>,
    }

    impl std::io::Read for FailsAfter {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            match self.data.read(out)? {
                0 => Err(std::io::Error::other("the task stream broke")),
                n => Ok(n),
            }
        }
    }

    fn failing_after(data: &[u8]) -> std::io::BufReader<FailsAfter> {
        std::io::BufReader::new(FailsAfter {
            data: std::io::Cursor::new(data.to_vec()),
        })
    }

    /// FND-446: a read error on the task stream is returned, not taken for EOF.
    /// It ended the loop as EOF does, so the worker exited 0 with nothing said.
    /// The answer to a line read before the error is already written: the error
    /// does not eat earlier work, and nothing is written after it.
    #[test]
    fn a_read_error_is_returned_not_taken_for_eof() {
        let mut out = Vec::new();
        let r = run_worker_stdio(failing_after(b"{\"task_id\":\"before\"}\n"), &mut out);
        match r {
            // Passed through as it came: the inner error is the reader's own.
            Err(WorkerStreamError::Read(inner)) => {
                assert_eq!(inner.to_string(), "the task stream broke");
            }
            other => panic!("a read error must not read as the end of the stream: {other:?}"),
        }
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 1, "{text}");
        assert!(lines[0].contains("\"task_id\":\"before\""), "{text}");
    }

    /// A line cut off by the error is not processed as if it were whole.
    #[test]
    fn a_line_cut_off_by_a_read_error_is_not_processed() {
        let mut out = Vec::new();
        let r = run_worker_stdio(failing_after(b"{\"task_id\":\"cut"), &mut out);
        assert!(matches!(r, Err(WorkerStreamError::Read(_))), "{r:?}");
        assert!(out.is_empty(), "{}", String::from_utf8_lossy(&out));
    }

    /// A writer that fails its writes or its flush, never both: a test of one
    /// half must not pass on the other half's error.
    struct BrokenOut {
        flush_only: bool,
    }

    impl Write for BrokenOut {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            if self.flush_only {
                Ok(b.len())
            } else {
                Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe))
            }
        }
        fn flush(&mut self) -> std::io::Result<()> {
            if self.flush_only {
                Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe))
            } else {
                Ok(())
            }
        }
    }

    /// FND-447: a failed write of any of the three kinds of answer is returned,
    /// and nothing more is read. Each was discarded, so a worker whose answers
    /// went nowhere read and solved task after task. The reader is the slice
    /// itself, not a `BufReader`, so what is left of it is what was not read.
    #[test]
    fn a_failed_write_stops_the_worker_before_the_next_line() {
        let mut too_long = vec![b'x'; MAX_LINE_BYTES as usize + 10];
        too_long.push(b'\n');
        let next = b"{\"task_id\":\"next\"}\n";
        for (kind, first) in [
            ("answer", b"{\"task_id\":\"t1\"}\n".to_vec()),
            ("not UTF-8", b"{\"task_id\":\"\xff\"}\n".to_vec()),
            ("too long", too_long),
        ] {
            let input: Vec<u8> = [&first[..], &next[..]].concat();
            let mut rest: &[u8] = &input;
            let r = run_worker_stdio(&mut rest, BrokenOut { flush_only: false });
            assert!(
                matches!(r, Err(WorkerStreamError::Write(_))),
                "{kind}: {r:?}"
            );
            assert_eq!(
                rest,
                &next[..],
                "{kind}: the worker read on past a failed write"
            );
        }
    }

    /// A write that goes through and a flush that fails is a failed answer too.
    /// Only this test holds the flush half: on a real stdout the error surfaces
    /// in the write and the flush returns `Ok`, so the e2e test cannot.
    #[test]
    fn a_failed_flush_stops_the_worker() {
        let r = run_worker_stdio(
            &b"{\"task_id\":\"t1\"}\n"[..],
            BrokenOut { flush_only: true },
        );
        assert!(matches!(r, Err(WorkerStreamError::Write(_))), "{r:?}");
    }

    /// The text `fnec worker` prints: the read case is #745's, unchanged.
    #[test]
    fn worker_stream_errors_name_the_stream() {
        let e = || std::io::Error::other("x");
        assert_eq!(
            WorkerStreamError::Read(e()).to_string(),
            "reading the task stream failed (x)"
        );
        assert_eq!(
            WorkerStreamError::Write(e()).to_string(),
            "writing an answer failed (x)"
        );
    }
}
