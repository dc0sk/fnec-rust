// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Wire protocol types shared between controller and worker.
//!
//! All messages are newline-delimited JSON (one object per line, no embedded newlines).
//! Maximum message size: 4 MiB ([`MAX_LINE_BYTES`]), enforced on both ends by
//! [`read_bounded_line`].

#[cfg(test)]
mod tests {
    use super::*;

    /// FND-117: an infinite VSWR is a legitimate answer whenever Re(Z) <= 0, and
    /// `serde_json` writes a non-finite f64 as `null`. A plain `f64` field could
    /// not read that back, so the whole result line failed to deserialise — and
    /// the pool read that as a dead worker.
    ///
    /// This asserts the ROUND TRIP, not just the write. Asserting only that the
    /// JSON contains `null` would have passed before the fix too.
    #[test]
    fn an_infinite_vswr_survives_the_round_trip() {
        let result = TaskResult::Ok {
            task_id: "t-inf".into(),
            frequency_hz: 14.2e6,
            impedance: Impedance {
                re_ohm: -5.973,
                im_ohm: 42.0,
            },
            vswr_50: f64::INFINITY,
            feedpoint_current_mag: 1.0,
            feedpoint_current_phase_deg: 0.0,
            exec_used: "cpu".into(),
            mesh: MESH.into(),
            hallen_basis: "pulse".into(),
            ground_solved: "none".into(),
            warnings: Vec::new(),
        };
        let json = serde_json::to_string(&result).expect("serialise");
        assert!(
            json.contains(r#""vswr_50":null"#),
            "the wire format must be unchanged: {json}"
        );
        let back: TaskResult = serde_json::from_str(&json).expect("an old wire form must parse");
        let TaskResult::Ok { vswr_50, .. } = back else {
            panic!("expected Ok");
        };
        assert!(
            vswr_50.is_infinite() && vswr_50 > 0.0,
            "null must read back as +inf, got {vswr_50}"
        );
    }

    /// A finite VSWR must still cross as a number — otherwise the fix above
    /// could be "serialise everything as null", which round-trips perfectly and
    /// tells the reader nothing.
    #[test]
    fn a_finite_vswr_still_crosses_as_a_number() {
        let result = TaskResult::Ok {
            task_id: "t-fin".into(),
            frequency_hz: 14.2e6,
            impedance: Impedance {
                re_ohm: 74.24,
                im_ohm: 13.9,
            },
            vswr_50: 1.5,
            feedpoint_current_mag: 1.0,
            feedpoint_current_phase_deg: 0.0,
            exec_used: "cpu".into(),
            mesh: MESH.into(),
            hallen_basis: "pulse".into(),
            ground_solved: "none".into(),
            warnings: Vec::new(),
        };
        let json = serde_json::to_string(&result).expect("serialise");
        assert!(json.contains(r#""vswr_50":1.5"#), "{json}");
        let back: TaskResult = serde_json::from_str(&json).expect("parse");
        let TaskResult::Ok { vswr_50, .. } = back else {
            panic!("expected Ok");
        };
        assert!((vswr_50 - 1.5).abs() < 1e-12, "{vswr_50}");
    }

    #[test]
    fn task_result_ok_roundtrip() {
        let result = TaskResult::Ok {
            task_id: "t-42".into(),
            frequency_hz: 14.2e6,
            impedance: Impedance {
                re_ohm: 74.24,
                im_ohm: 13.90,
            },
            vswr_50: 1.5,
            feedpoint_current_mag: 0.5,
            feedpoint_current_phase_deg: 10.0,
            exec_used: "cpu".into(),
            mesh: MESH.into(),
            hallen_basis: "pulse".into(),
            ground_solved: "none".into(),
            warnings: vec!["NT card has 8 fields; expected 10".into()],
        };
        let json = serde_json::to_string(&result).unwrap();
        let back: TaskResult = serde_json::from_str(&json).unwrap();
        assert_eq!(back.task_id(), "t-42");
        assert!(back.is_ok());
        let TaskResult::Ok { warnings, .. } = back else {
            panic!("expected Ok")
        };
        assert_eq!(warnings, vec!["NT card has 8 fields; expected 10"]);
    }

    /// A worker is a separately installed binary, so a mixed-version pool is the
    /// normal case rather than the exception. The `warnings` field has to be
    /// compatible in **both** directions, and each direction is a different risk.
    ///
    /// New controller ← old worker: the field is simply absent from the wire.
    #[test]
    fn a_result_without_warnings_still_deserialises() {
        let legacy = r#"{"status":"ok","task_id":"t-1","frequency_hz":14200000.0,
            "impedance":{"re_ohm":74.24,"im_ohm":13.9},"vswr_50":1.5,
            "feedpoint_current_mag":0.5,"feedpoint_current_phase_deg":10.0}"#;
        let back: TaskResult = serde_json::from_str(legacy).expect("legacy line must parse");
        let TaskResult::Ok {
            warnings,
            exec_used,
            hallen_basis,
            ..
        } = back
        else {
            panic!("expected Ok")
        };
        assert!(warnings.is_empty(), "an old worker reports no warnings");
        assert_eq!(exec_used, "cpu", "and still defaults its exec path");
        assert_eq!(
            hallen_basis, "pulse",
            "and the pulse basis, the only one an old worker solves (FND-504)"
        );
    }

    /// FND-504: this build asks for the default basis, `hallen-linear`, a string an older
    /// worker refuses rather than answers in pulse; a task that names no basis comes
    /// from a controller that knew only pulse, and keeps meaning it.
    #[test]
    fn the_default_task_is_linear_and_an_absent_basis_is_pulse() {
        assert_eq!(WorkerSolverConfig::default().basis, "hallen-linear");
        let old: WorkerSolverConfig = serde_json::from_str("{}").expect("every field defaults");
        assert_eq!(old.basis, "hallen");
    }

    /// Old controller ← new worker: an unknown field must be ignored rather than
    /// rejected. There is no `deny_unknown_fields` on this enum, and this test is
    /// what stops someone adding one — it protects the *next* field as much as
    /// this one.
    #[test]
    fn a_result_carrying_an_unknown_field_still_deserialises() {
        let future = r#"{"status":"ok","task_id":"t-2","frequency_hz":14200000.0,
            "impedance":{"re_ohm":74.24,"im_ohm":13.9},"vswr_50":1.5,
            "feedpoint_current_mag":0.5,"feedpoint_current_phase_deg":10.0,
            "warnings":["skipped a card"],"some_field_from_the_future":42}"#;
        let back: TaskResult =
            serde_json::from_str(future).expect("an unknown field must not be fatal");
        let TaskResult::Ok { warnings, .. } = back else {
            panic!("expected Ok")
        };
        assert_eq!(warnings, vec!["skipped a card"]);
    }

    #[test]
    fn task_result_error_roundtrip() {
        let result = TaskResult::Error {
            task_id: "t-err".into(),
            frequency_hz: 14.2e6,
            error_code: ErrorCode::SingularMatrix,
            error_message: "matrix is singular".into(),
            warnings: vec!["line 5: PQ ignored".into()],
        };
        let json = serde_json::to_string(&result).unwrap();
        let back: TaskResult = serde_json::from_str(&json).unwrap();
        assert_eq!(back.task_id(), "t-err");
        assert!(!back.is_ok());
        // Asserted on the way back, not just on the way out: without this a
        // `skip_serializing` on the field would leave every test green.
        let TaskResult::Error { warnings, .. } = back else {
            panic!("expected the error variant");
        };
        assert_eq!(warnings, vec!["line 5: PQ ignored".to_string()]);
    }

    /// The `Error` variant's half of the back-compat contract. The `Ok` variant
    /// has had this since FND-026; the variant this field was *added* to had
    /// nothing, which is the half that matters for a mixed-version pool.
    #[test]
    fn a_legacy_error_line_without_warnings_still_deserialises() {
        let legacy = r#"{"status":"error","task_id":"t1","frequency_hz":14.2e6,
            "error_code":"singular_matrix","error_message":"boom"}"#;
        let back: TaskResult = serde_json::from_str(legacy).expect("an older worker's line");
        let TaskResult::Error { warnings, .. } = back else {
            panic!("expected the error variant");
        };
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// ...and the other direction: a newer worker's extra field must not break an
    /// older controller. Unknown fields are ignored; an unknown `error_code`
    /// **value** is not, which is why this field was added instead of a new code.
    #[test]
    fn an_error_line_with_an_unknown_field_still_deserialises() {
        let newer = r#"{"status":"error","task_id":"t1","frequency_hz":14.2e6,
            "error_code":"singular_matrix","error_message":"boom",
            "warnings":["a caveat"],"some_future_field":42}"#;
        let back: TaskResult = serde_json::from_str(newer).expect("a newer worker's line");
        let TaskResult::Error { warnings, .. } = back else {
            panic!("expected the error variant");
        };
        assert_eq!(warnings, vec!["a caveat".to_string()]);

        let unknown_code = r#"{"status":"error","task_id":"t1","frequency_hz":14.2e6,
            "error_code":"brand_new_code","error_message":"boom"}"#;
        assert!(
            serde_json::from_str::<TaskResult>(unknown_code).is_err(),
            "an unknown error_code must fail the line — the reason a field was \
             added rather than a new code"
        );
    }

    #[test]
    fn task_result_error_code_variants_roundtrip() {
        let codes = vec![
            ErrorCode::SingularMatrix,
            ErrorCode::ParseError,
            ErrorCode::UnsupportedConfig,
            ErrorCode::ResourceExhausted,
            ErrorCode::Internal,
        ];
        for code in codes {
            let json = serde_json::to_string(&code).unwrap();
            let back: ErrorCode = serde_json::from_str(&json).unwrap();
            assert_eq!(code, back);
        }
    }

    #[test]
    fn task_message_roundtrip() {
        let msg = TaskMessage {
            task_id: "t99".into(),
            deck_hash: "abc123".into(),
            deck_b64: "R0VORVJJQyB...".into(),
            solver_config: WorkerSolverConfig {
                basis: "hallen".into(),
                ground_model: "perfect".into(),
                exec: "cpu".into(),
            },
            frequency_hz: 7.15e6,
        };
        let json = serde_json::to_string(&msg).unwrap();
        let back: TaskMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(back.task_id, "t99");
        assert_eq!(back.solver_config.basis, "hallen");
        assert!((back.frequency_hz - 7.15e6).abs() < 1e-9);
    }

    #[test]
    fn worker_solver_config_defaults() {
        let cfg = WorkerSolverConfig::default();
        assert_eq!(cfg.basis, "hallen-linear");
        assert_eq!(cfg.ground_model, "none");
    }

    #[test]
    fn worker_solver_config_roundtrip() {
        let cfg = WorkerSolverConfig {
            basis: "sinusoidal".into(),
            ground_model: "sommerfeld".into(),
            exec: "cpu".into(),
        };
        let json = serde_json::to_string(&cfg).unwrap();
        let back: WorkerSolverConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(cfg, back);
    }

    /// FND-444: every member of the listed set, each end of each range, the
    /// Cc controls and the separators match; ordinary text does not.
    #[test]
    fn the_predicate_takes_every_listed_character_and_nothing_ordinary() {
        let listed = [
            '\u{2028}', '\u{2029}', '\u{061C}', '\u{200E}', '\u{200F}', '\u{FEFF}',
        ]
        .into_iter()
        .chain('\u{202A}'..='\u{202E}')
        .chain('\u{2066}'..='\u{2069}')
        .chain([
            '\n', '\r', '\t', '\u{1b}', '\u{7f}', '\u{85}', '\u{9b}', '\0',
        ]);
        for c in listed {
            assert!(breaks_a_line_or_display(c), "U+{:04X}", u32::from(c));
        }
        for c in "Grüße \\ \"x\" Ω é 中 \u{2027} \u{2030} \u{2065} \u{206A}".chars() {
            assert!(!breaks_a_line_or_display(c), "U+{:04X}", u32::from(c));
        }
    }

    #[test]
    fn one_line_escapes_what_breaks_a_line_and_keeps_the_rest() {
        assert_eq!(
            one_line("a\nb\r\tc\u{1b}[31m\u{85}\u{2028}\u{2029}\u{202E}"),
            "a\\nb\\r\\tc\\u{001b}[31m\\u{0085}\\u{2028}\\u{2029}\\u{202e}"
        );
        assert_eq!(one_line("Grüße, a\\nb"), "Grüße, a\\nb");
    }
}

use serde::{Deserialize, Serialize};
use std::io::{BufRead, Read};

/// The protocol's maximum message size, in bytes — enforced on BOTH ends.
///
/// This module has documented "Maximum message size: 4 MiB" since the crate's
/// first commit, and for a long time nothing checked it: each end read with
/// `lines()`, which grows a `String` until the line ends, so a peer that never
/// sends a newline takes the reading process down. The worker's read was bounded
/// first (FND-096), with the constant in `worker.rs`; the controller's read
/// stayed unbounded (FND-331). One owner here, and one read
/// ([`read_bounded_line`]) both ends call, so the two cannot diverge again.
pub const MAX_LINE_BYTES: u64 = 4 * 1024 * 1024;

/// What one [`read_bounded_line`] call read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundedRead {
    /// End of stream: nothing was read.
    Eof,
    /// One line, in the caller's buffer (with its newline, unless the stream
    /// ended without one).
    Line,
    /// The line exceeded [`MAX_LINE_BYTES`]. It was not kept, and its tail has
    /// been drained up to and including its newline, so the next read starts at
    /// the next message: the stream is in sync.
    TooLong,
}

/// Read one line of at most [`MAX_LINE_BYTES`] bytes (newline included) into
/// `buf`, which is cleared first.
///
/// Bounded on the READ itself — `take` caps what `read_until` may append, so an
/// over-long line is never allocated (FND-096). An over-long line's remainder is
/// drained to its newline, or its tail would be read as the next message. A read
/// error while draining still reports `TooLong`: the line was refused either
/// way, and the caller's next read surfaces the error.
pub fn read_bounded_line<R: BufRead + ?Sized>(
    reader: &mut R,
    buf: &mut Vec<u8>,
) -> std::io::Result<BoundedRead> {
    buf.clear();
    let n = Read::take(&mut *reader, MAX_LINE_BYTES + 1).read_until(b'\n', buf)?;
    if n == 0 {
        return Ok(BoundedRead::Eof);
    }
    if n as u64 <= MAX_LINE_BYTES {
        return Ok(BoundedRead::Line);
    }
    buf.clear();
    let mut sink = Vec::new();
    loop {
        sink.clear();
        match Read::take(&mut *reader, MAX_LINE_BYTES).read_until(b'\n', &mut sink) {
            Ok(0) => break,
            Ok(k) => {
                if sink.last() == Some(&b'\n') || (k as u64) < MAX_LINE_BYTES {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    Ok(BoundedRead::TooLong)
}

/// Solver configuration included with each task message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkerSolverConfig {
    /// Solver basis: `"hallen"` (the pulse Hallén basis) | `"hallen-linear"` (the
    /// linear Hallén basis, FND-504). The worker refuses any other string, and a
    /// worker built before FND-504 refuses `"hallen-linear"` too.
    #[serde(default = "default_basis")]
    pub basis: String,
    /// How a real ground is solved. The ground itself is the deck's `GN` card's, never this
    /// field's (FND-019).
    ///
    /// `"none"`, or no field: by its reflection coefficient, which is what every worker
    /// ever built does with it, and always will; `"rcm"` says the same by name.
    /// `"sommerfeld"`: with the surface wave in the solve (FND-526), in the basis
    /// `"hallen-linear"` only. Any other value is refused, and a worker up to v0.27.1
    /// refuses all but `"none"`: so a controller that wants the reflection coefficient
    /// sends `"none"`, and an old worker goes on working.
    #[serde(default = "default_ground")]
    pub ground_model: String,
    /// Execution preference: `"cpu"` | `"gpu"` (PH7-CHK-004). When `"gpu"` and the
    /// node has a usable wgpu adapter and the deck is in the GPU-resident
    /// supported class, the worker solves on the GPU; otherwise it falls back to
    /// the CPU solve. Defaults to `"cpu"` for wire back-compat.
    #[serde(default = "default_exec")]
    pub exec: String,
}

/// An absent `basis` in a task: the pulse basis, which is all `"hallen"` ever meant.
fn default_basis() -> String {
    "hallen".to_string()
}
fn default_ground() -> String {
    "none".to_string()
}
fn default_exec() -> String {
    "cpu".to_string()
}
/// An absent `hallen_basis` reply field: a worker built before FND-504, which
/// solves the pulse basis only.
fn pulse_label() -> String {
    "pulse".to_string()
}

/// What this build asks for when nothing is named: the default Hallén basis. Not
/// [`default_basis`], which reads a task that names none, from a controller that knew
/// only the pulse basis.
impl Default for WorkerSolverConfig {
    fn default() -> Self {
        Self {
            basis: nec_solver::DEFAULT_HALLEN_BASIS.worker_basis().to_string(),
            ground_model: default_ground(),
            exec: default_exec(),
        }
    }
}

/// A task dispatched by the controller to the worker.
#[derive(Debug, Serialize, Deserialize)]
pub struct TaskMessage {
    /// Opaque task identifier assigned by the controller, echoed on its result.
    ///
    /// Not a UUID, whatever older prose said: the CLI sends `{deck_hash}-{fidx}`
    /// (`na-0`, `na-1`, …), unique within one run, and the capability probe a
    /// constant. That is enough, because each pipe has one task in flight and
    /// the controller pairs an answer with the task by this id (FND-326).
    pub task_id: String,
    /// SHA-256 hex digest of the deck bytes (informational; worker does not verify).
    pub deck_hash: String,
    /// Full NEC deck bytes, base64-encoded (STANDARD alphabet, no line wrapping).
    pub deck_b64: String,
    /// Solver configuration.
    pub solver_config: WorkerSolverConfig,
    /// Frequency in Hz for this task.
    pub frequency_hz: f64,
}

/// Serde for a field whose infinity must survive the round trip.
///
/// `serde_json` already writes a non-finite `f64` as `null`; what it cannot do
/// is read one back into an `f64`. This keeps the write side exactly as it was
/// and teaches the read side that `null` — and an absent field, for a worker old
/// enough to predate the field — means infinity.
mod infinite_as_null {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
        if v.is_finite() {
            s.serialize_f64(*v)
        } else {
            s.serialize_none()
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        Ok(Option::<f64>::deserialize(d)?.unwrap_or(f64::INFINITY))
    }
}

/// Feedpoint impedance from a successful solve.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Impedance {
    pub re_ohm: f64,
    pub im_ohm: f64,
}

/// The `task_id` a worker answers with when it could not read the task's **id**:
/// a task line that is not JSON, or has no string `task_id` (FND-060), or one
/// past [`MAX_LINE_BYTES`] (FND-096), or one that is not UTF-8 text (FND-441),
/// or a result it could not serialise. A line
/// whose id is readable is answered with that id even when the rest of it cannot
/// be decoded (FND-355). One task is in flight per worker, so the controller
/// takes an `"unknown"` answer as the waiting task's (FND-326).
pub const UNKNOWN_TASK_ID: &str = "unknown";

/// Bytes that are not UTF-8 text, shown as ASCII for a message: printable ASCII
/// as it stands, anything else `\xNN` — so a reader sees which byte it was, not
/// the U+FFFD a lossy decode would put there (FND-439, FND-441).
pub fn shown_bytes(raw: &[u8]) -> String {
    raw.iter()
        .map(|&b| {
            if (0x20..0x7f).contains(&b) {
                char::from(b).to_string()
            } else {
                format!("\\x{b:02x}")
            }
        })
        .collect()
}

/// How much of a line a message quotes. One owner for the controller's stray
/// warning and the SSH probe's fallback warnings (FND-439, FND-445).
pub const QUOTE_BYTES: usize = 120;

/// Bytes as a message quotes them: the first [`QUOTE_BYTES`] through
/// [`shown_bytes`], and `…` when there were more.
pub fn quoted_bytes(raw: &[u8]) -> String {
    let cut = &raw[..raw.len().min(QUOTE_BYTES)];
    let more = if raw.len() > QUOTE_BYTES { "…" } else { "" };
    format!("{}{more}", shown_bytes(cut))
}

/// Whether `c` breaks a line or reorders the text a reader sees (FND-444).
///
/// Unicode's Cc controls (`\n`, `\r`, `\t`, ESC, DEL, and the C1 block with
/// U+0085 NEXT LINE and U+009B CSI), the line and paragraph separators U+2028
/// and U+2029 (line breaks to Python's `splitlines` and to JavaScript), and the
/// Bidi_Control set with U+FEFF, which reorder or hide what a terminal shows.
/// One predicate for both entry seams of outside text, worker answers and
/// `hosts.toml`, so the two cannot diverge.
pub fn breaks_a_line_or_display(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{2028}'
                | '\u{2029}'
                | '\u{061C}'
                | '\u{200E}'
                | '\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}'
        )
}

/// `s` as one line: each character [`breaks_a_line_or_display`] matches is
/// written as an escape (`\n`, `\r`, `\t`, else `\u{XXXX}`), everything else
/// as it is (FND-444).
///
/// Not `Debug` quoting, which the controller's stray lines get (`pipe.rs`
/// `quote`): worker warnings are ordinarily plain fnec text, and `Debug` would
/// put quotes around each and escape every quote and backslash in it. A backslash
/// is kept as it is, so a literal `\n` in a warning reads the same as an
/// escaped line break; what matters is that neither starts a line.
pub fn one_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if breaks_a_line_or_display(c) => {
                out.push_str(&format!("\\u{{{:04x}}}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out
}

/// The `task_id` of a line, read by itself: `Some` only when the line is a JSON
/// object whose `task_id` is a string, whatever else is wrong with it (a `null`
/// frequency, a missing field). The one reader of that rule, shared by the
/// worker's three answers and the controller's matcher (FND-355) — two copies of
/// a lenient reader would diverge.
///
/// A line that names `task_id` twice is not readable: the struct decode refuses
/// a duplicate field, where a `serde_json::Value` would keep the last and let a
/// corrupted line name another task. The answer is `"unknown"`, which the
/// controller takes as the task in flight's.
pub fn readable_task_id(line: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct IdOnly {
        task_id: serde_json::Value,
    }
    // A derived struct also decodes from a JSON array (`["t1"]`), so an object is
    // required first.
    if !line.trim_start().starts_with('{') {
        return None;
    }
    let id: IdOnly = serde_json::from_str(line).ok()?;
    id.task_id.as_str().map(str::to_owned)
}

/// Machine-readable error codes (see design doc §3.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    SingularMatrix,
    ParseError,
    UnsupportedConfig,
    ResourceExhausted,
    Internal,
}

/// The mesh this build solves on, as a worker reports it in [`TaskResult::Ok`]:
/// free wire ends (FND-227) and straight runs one segment long cut in three, at the thirds
/// unless a cut would fall on another wire (FND-546), a run ending where the radius steps by
/// more than 1 % or by a micrometre (FND-517), or at all on a straight wire whose radii
/// spread that far (FND-549), and a wire laid straight onto a joint whose gap
/// was closed (FND-536). Change it whenever the mesh a deck builds changes, so a mixed-version pool refuses rather than blends.
pub const MESH: &str = "end-run-and-step-cuts-laid-tapers";

/// Whether a result at `answered` Hz is the answer of the task at `asked` Hz.
///
/// The worker copies the f64 it was sent. One built before FND-565 may have read it a bit or
/// two off, which is the same frequency to any solve. A NaN answers nothing.
pub fn same_frequency(answered: f64, asked: f64) -> bool {
    (answered - asked).abs() <= 1e-14 * asked.abs()
}

/// A result emitted by the worker for a completed (or failed) task.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum TaskResult {
    Ok {
        task_id: String,
        frequency_hz: f64,
        impedance: Impedance,
        /// VSWR against 50 Ω, which is legitimately infinite whenever
        /// `Re(Z) <= 0` — and `serde_json` writes a non-finite `f64` as `null`,
        /// which a plain `f64` field cannot read back (FND-117).
        ///
        /// The wire format is unchanged: `null` is what already crossed. Only
        /// the READER is made able to accept it, so an old controller talking to
        /// a new worker and a new controller talking to an old worker both keep
        /// working.
        ///
        /// `null` means infinite and nothing else. `vswr()` maps its one
        /// NaN-producing case (both sums overflowing for an astronomical |Z|) to
        /// infinity, and a non-finite impedance is refused as a task error
        /// before a line is ever built, so no other quantity can arrive here as
        /// `null`.
        #[serde(with = "infinite_as_null")]
        vswr_50: f64,
        feedpoint_current_mag: f64,
        feedpoint_current_phase_deg: f64,
        /// Execution path the worker actually used: `"cpu"` | `"gpu"`
        /// (PH7-CHK-004). Defaults to `"cpu"` for wire back-compat.
        #[serde(default = "default_exec")]
        exec_used: String,
        /// The mesh the worker solved on: [`MESH`] for a worker that refines free
        /// wire ends (FND-227), absent — `""` — from one built before. The
        /// controller refuses a result on a mesh other than its own: a pool of
        /// mixed versions would otherwise blend two meshes into one sweep, and
        /// the points would disagree by the refinement's effect with no word.
        #[serde(default)]
        mesh: String,
        /// The Hallén basis the worker solved in, confirmed against the task's
        /// `solver_config.basis`: `"pulse"` | `"linear"` (FND-504). Absent from a
        /// worker built before — which solves `"hallen"` in the pulse basis and
        /// refuses every other string — so it defaults to `"pulse"`. The
        /// controller fails a task whose reply names another basis than it asked
        /// for (`pool::WorkerHandle::dispatch`), as it does a mesh mismatch.
        #[serde(default = "pulse_label")]
        hallen_basis: String,
        /// How the ground was solved: `"none"` (no real ground), `"rcm"`,
        /// `"sommerfeld-applied"` or `"sommerfeld-declined-resolution"`. Absent, `""`, from
        /// a worker built before, which solves the reflection coefficient only. The pool
        /// fails a task whose reply names another ground than it asked for, but takes
        /// `"none"` for any: whether the deck has a real ground, the caller knows.
        #[serde(default)]
        ground_solved: String,
        /// Caveats only the worker can know — a malformed `LD`, `TL` or `NT` card
        /// it skipped while filling the matrix (FND-026).
        ///
        /// These have to travel on the wire, unlike the result-shape checks the
        /// controller does for itself: the controller never parses the deck's
        /// stamps, so if the worker drops them nobody ever learns the card was
        /// ignored. Before this field the worker built them and threw them away,
        /// making a distributed run the one frontend that silently skipped a bad
        /// card.
        ///
        /// `#[serde(default)]` for wire compatibility in both directions: a new
        /// controller reading an old worker gets an empty list, and an old
        /// controller reading a new worker ignores the field. Same treatment
        /// `exec_used` already has, and there is no `deny_unknown_fields` here.
        #[serde(default)]
        warnings: Vec<String>,
    },
    Error {
        task_id: String,
        frequency_hz: f64,
        error_code: ErrorCode,
        error_message: String,
        /// Caveats the deck earned before the solve failed — an unrecognised card,
        /// a skipped `LD`/`TL`/`NT`. A deck can be both flawed *and* refused, and
        /// without this the flaw is lost: the reader is told why the solve stopped
        /// and never that a line was ignored on the way there (FND-059).
        ///
        /// `#[serde(default)]` for the same reason the `Ok` variant's is: an older
        /// worker sends no field and this reads empty, a newer worker's field is
        /// ignored by an older controller. Additive both ways, unlike a new
        /// `ErrorCode` variant, which would fail the whole line.
        #[serde(default)]
        warnings: Vec<String>,
    },
}

impl TaskResult {
    pub fn task_id(&self) -> &str {
        match self {
            TaskResult::Ok { task_id, .. } => task_id,
            TaskResult::Error { task_id, .. } => task_id,
        }
    }

    pub fn is_ok(&self) -> bool {
        matches!(self, TaskResult::Ok { .. })
    }
}
