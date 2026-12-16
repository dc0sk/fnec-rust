use super::exec_profile::ExecutionMode;
use super::solve_session::{residual_field, residual_json, BenchRecord};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BenchFormat {
    Human,
    Csv,
    Json,
}

/// A bench record's `status` (FND-467): `ok` for a solved point, `fail` for one
/// that did not solve, the word `pi-remote-benchmark.sh` writes for a failed run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BenchStatus {
    Ok,
    Fail,
}

impl BenchStatus {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            BenchStatus::Ok => "ok",
            BenchStatus::Fail => "fail",
        }
    }
}

/// A bench record's `run_exec` (FND-478): the schedule the run used, beside
/// `exec`, the device that solved the point. `hybrid` only when the GPU lane
/// opened: a hybrid run without one is the CPU pool point for point, so it is
/// `cpu`, and a host that loses its device shows as a key on one side only. `auto`
/// is already resolved here (it never picks hybrid), and a `--hosts` run has no
/// lane on the controller, so its records are never `hybrid` either.
pub(super) fn run_exec_label(mode: ExecutionMode, gpu_lane: bool) -> &'static str {
    match mode {
        ExecutionMode::Gpu => "gpu",
        ExecutionMode::Hybrid if gpu_lane => "hybrid",
        ExecutionMode::Cpu | ExecutionMode::Hybrid => "cpu",
    }
}

pub(super) fn epoch_millis_now() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

pub(super) fn emit_bench_csv_header() {
    eprintln!(
        "bench_csv:timestamp_unix_ms,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,exec,freq_mhz,abs_res,rel_res,diag_spread,sin_rel_res,run_exec"
    );
}

/// One bench record in the run's format; nothing for `human` (FND-467: the ok
/// and the fail record of a sweep point go out through this one call).
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_bench_record(
    format: BenchFormat,
    target: &str,
    deck: &str,
    solver: &str,
    run: usize,
    status: BenchStatus,
    elapsed_ms: u128,
    bench: &BenchRecord,
    run_exec: &str,
) {
    match format {
        BenchFormat::Human => {}
        BenchFormat::Csv => {
            emit_bench_record_csv(
                target, deck, solver, run, status, elapsed_ms, bench, run_exec,
            );
        }
        BenchFormat::Json => {
            emit_bench_record_json(
                target, deck, solver, run, status, elapsed_ms, bench, run_exec,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_bench_record_csv(
    target: &str,
    deck: &str,
    solver: &str,
    run: usize,
    status: BenchStatus,
    elapsed_ms: u128,
    bench: &BenchRecord,
    run_exec: &str,
) {
    match bench_record_csv(
        epoch_millis_now(),
        target,
        deck,
        solver,
        run,
        status,
        elapsed_ms,
        bench,
        run_exec,
    ) {
        Ok(row) => eprintln!("bench_csv:{row}"),
        Err(fields) => warn_csv_line_break(&fields),
    }
}

/// A field as RFC 4180 quotes one: wrapped in `"` with each `"` doubled when it
/// holds a comma, a quote, CR or LF; otherwise as it stands (FND-432).
pub(super) fn csv_field(s: &str) -> std::borrow::Cow<'_, str> {
    if s.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\"")).into()
    } else {
        s.into()
    }
}

/// The `bench_csv:` record's row, every string through [`csv_field`]; `deck` is
/// the user's path, `target` `$HOSTNAME` and `exec` on a `--hosts` record the
/// worker's word (FND-432). `Err` names the fields holding a line break: quoting
/// would keep the CSV valid, but the record is one prefixed stderr line, and a
/// break would split it, the tail without its prefix or forging another record.
#[allow(clippy::too_many_arguments)]
fn bench_record_csv(
    timestamp_unix_ms: u128,
    target: &str,
    deck: &str,
    solver: &str,
    run: usize,
    status: BenchStatus,
    elapsed_ms: u128,
    bench: &BenchRecord,
    run_exec: &str,
) -> Result<String, Vec<(&'static str, String)>> {
    let strings = [
        ("target", target),
        ("deck", deck),
        ("solver", solver),
        ("diag_mode", bench.mode.as_str()),
        ("pulse_rhs", bench.pulse_rhs.as_str()),
        ("exec", bench.exec.as_str()),
    ];
    let broken: Vec<(&'static str, String)> = strings
        .iter()
        .filter(|(_, v)| v.contains(['\r', '\n']))
        .map(|(k, v)| (*k, (*v).to_string()))
        .collect();
    if !broken.is_empty() {
        return Err(broken);
    }
    Ok(format!(
        "{},{},{},{},{},{},{},{},{},{},{:.6},{},{},{},{},{}",
        timestamp_unix_ms,
        csv_field(target),
        csv_field(deck),
        csv_field(solver),
        run,
        status.as_str(),
        elapsed_ms,
        csv_field(&bench.mode),
        csv_field(&bench.pulse_rhs),
        csv_field(&bench.exec),
        bench.freq_mhz,
        residual_field(bench.abs_res),
        residual_field(bench.rel_res),
        residual_field(bench.diag_spread),
        residual_field(bench.sin_rel_res),
        csv_field(run_exec)
    ))
}

/// Say once per field and run that its records are not written in CSV. The
/// value is printed with `Debug`, so a break in it cannot start a line here.
fn warn_csv_line_break(fields: &[(&'static str, String)]) {
    use std::sync::atomic::{AtomicU8, Ordering};
    static WARNED: AtomicU8 = AtomicU8::new(0);
    for (name, value) in fields {
        let bit = match *name {
            "target" => 1,
            "deck" => 2,
            "exec" => 4,
            _ => 8,
        };
        if WARNED.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
            eprintln!("{}", csv_line_break_warning(name, value));
        }
    }
}

fn csv_line_break_warning(name: &str, value: &str) -> String {
    format!(
        "warning: the bench record's {name} {value:?} holds a line break, so its bench_csv \
         records are not written (a CSV record is one line); --bench-format json carries it"
    )
}

#[allow(clippy::too_many_arguments)]
fn emit_bench_record_json(
    target: &str,
    deck: &str,
    solver: &str,
    run: usize,
    status: BenchStatus,
    elapsed_ms: u128,
    bench: &BenchRecord,
    run_exec: &str,
) {
    let record = bench_record_json(
        epoch_millis_now(),
        target,
        deck,
        solver,
        run,
        status,
        elapsed_ms,
        bench,
        run_exec,
    );
    eprintln!("bench_json:{record}");
}

/// The `bench_json:` record's object. Every string through
/// [`json_str`](super::json_write::json_str): `deck` is the user's path and
/// `target` is `$HOSTNAME`, and a tab or line feed in either wrote a record no
/// strict parser reads, a line feed splitting it into two lines (FND-431).
#[allow(clippy::too_many_arguments)]
fn bench_record_json(
    timestamp_unix_ms: u128,
    target: &str,
    deck: &str,
    solver: &str,
    run: usize,
    status: BenchStatus,
    elapsed_ms: u128,
    bench: &BenchRecord,
    run_exec: &str,
) -> String {
    use super::json_write::json_str;
    format!(
        "{{\"timestamp_unix_ms\":{},\"target\":{},\"deck\":{},\"solver\":{},\"run\":{},\"status\":{},\"elapsed_ms\":{},\"diag_mode\":{},\"pulse_rhs\":{},\"exec\":{},\"freq_mhz\":{},\"abs_res\":{},\"rel_res\":{},\"diag_spread\":{},\"sin_rel_res\":{},\"run_exec\":{}}}",
        timestamp_unix_ms,
        json_str(target),
        json_str(deck),
        json_str(solver),
        run,
        json_str(status.as_str()),
        elapsed_ms,
        json_str(&bench.mode),
        json_str(&bench.pulse_rhs),
        json_str(&bench.exec),
        freq_json(bench.freq_mhz),
        residual_json(bench.abs_res),
        residual_json(bench.rel_res),
        residual_json(bench.diag_spread),
        residual_json(bench.sin_rel_res),
        json_str(run_exec)
    )
}

/// A bench record's `freq_mhz`: six decimals as before, `null` when not finite
/// (`NaN` is not JSON, FND-429).
fn freq_json(mhz: f64) -> String {
    if mhz.is_finite() {
        format!("{mhz:.6}")
    } else {
        "null".to_string()
    }
}

#[cfg(test)]
mod csv_tests {
    use super::{bench_record_csv, csv_field, csv_line_break_warning, BenchRecord, BenchStatus};

    fn bench(exec: &str) -> BenchRecord {
        BenchRecord {
            mode: "full".to_string(),
            pulse_rhs: "n/a".to_string(),
            exec: exec.to_string(),
            freq_mhz: 14.2,
            abs_res: Some(1.5e-3),
            rel_res: None,
            diag_spread: None,
            sin_rel_res: None,
        }
    }

    /// The bytes Python's `csv.writer` writes for each (FND-432's design review).
    #[test]
    fn a_field_is_quoted_as_rfc_4180_quotes_it() {
        for (input, written) in [
            ("a,b.nec", "\"a,b.nec\""),
            ("a\"b.nec", "\"a\"\"b.nec\""),
            ("\"", "\"\"\"\""),
            ("a\"\"b,", "\"a\"\"\"\"b,\""),
            ("", ""),
            (" a ", " a "),
            ("plain.nec", "plain.nec"),
        ] {
            assert_eq!(csv_field(input), written, "{input:?}");
        }
    }

    /// Each user- or worker-controlled field is quoted on its own; the row keeps
    /// the header's 16 fields.
    #[test]
    fn target_deck_and_exec_are_each_quoted() {
        let plain = bench_record_csv(
            7,
            "h",
            "d.nec",
            "hallen",
            1,
            BenchStatus::Ok,
            3,
            &bench("cpu"),
            "cpu",
        )
        .unwrap();
        assert_eq!(
            plain,
            "7,h,d.nec,hallen,1,ok,3,full,n/a,cpu,14.200000,1.500000e-3,n/a,n/a,n/a,cpu"
        );
        let row = bench_record_csv(
            7,
            "h,x",
            "d.nec",
            "hallen",
            1,
            BenchStatus::Ok,
            3,
            &bench("cpu"),
            "cpu",
        )
        .unwrap();
        assert!(row.starts_with("7,\"h,x\",d.nec,"), "{row}");
        let row = bench_record_csv(
            7,
            "h",
            "a,\"b\".nec",
            "hallen",
            1,
            BenchStatus::Ok,
            3,
            &bench("cpu"),
            "cpu",
        )
        .unwrap();
        assert!(row.starts_with("7,h,\"a,\"\"b\"\".nec\",hallen,"), "{row}");
        let row = bench_record_csv(
            7,
            "h",
            "d.nec",
            "hallen",
            1,
            BenchStatus::Ok,
            3,
            &bench("ssh-c,pu"),
            "cpu",
        )
        .unwrap();
        assert!(row.contains(",n/a,\"ssh-c,pu\",14.200000,"), "{row}");
    }

    /// A line break, LF or a lone CR, in any field refuses the record and names
    /// the field.
    #[test]
    fn a_line_break_refuses_the_record() {
        for (target, deck, exec, field) in [
            ("h", "a\nbench_json:{}.nec", "cpu", "deck"),
            ("h", "a\rb.nec", "cpu", "deck"),
            ("h\n", "d.nec", "cpu", "target"),
            ("h", "d.nec", "ssh-\rx", "exec"),
        ] {
            let err = bench_record_csv(
                7,
                target,
                deck,
                "hallen",
                1,
                BenchStatus::Ok,
                3,
                &bench(exec),
                "cpu",
            )
            .unwrap_err();
            assert_eq!(err.len(), 1, "{err:?}");
            assert_eq!(err[0].0, field);
        }
    }

    /// A point that did not solve (FND-467): status `fail`, its frequency in MHz
    /// (Hz in, as the solve closure has it), the lane and `pulse_rhs` it was
    /// given, no mode, no residuals. Non-zero, which no failing point of the
    /// integration tests renders.
    #[test]
    fn a_failed_point_s_record_says_fail_and_its_frequency_in_mhz() {
        let f =
            super::super::solve_session::PointFailure::new("x".to_string(), "gpu", "Nec2", 14.2e6);
        let row = bench_record_csv(
            7,
            "h",
            "d.nec",
            "hallen",
            2,
            BenchStatus::Fail,
            5,
            &f.bench,
            "gpu",
        )
        .unwrap();
        assert_eq!(
            row,
            "7,h,d.nec,hallen,2,fail,5,,Nec2,gpu,14.200000,n/a,n/a,n/a,n/a,gpu"
        );
        let v: serde_json::Value = serde_json::from_str(&super::bench_record_json(
            7,
            "h",
            "d.nec",
            "hallen",
            2,
            BenchStatus::Fail,
            5,
            &f.bench,
            "gpu",
        ))
        .unwrap();
        assert_eq!(
            (v["status"].as_str(), v["diag_mode"].as_str()),
            (Some("fail"), Some(""))
        );
        assert_eq!(v["freq_mhz"].as_f64(), Some(14.2));
        for k in ["abs_res", "rel_res", "diag_spread", "sin_rel_res"] {
            assert!(v[k].is_null(), "{k}: {v}");
        }
    }

    /// FND-478: the run's schedule goes last, beside the point's device, in CSV
    /// and JSON alike; the device column is untouched.
    #[test]
    fn a_record_carries_the_run_s_schedule_beside_the_device() {
        let row = bench_record_csv(
            7,
            "h",
            "d.nec",
            "hallen",
            1,
            BenchStatus::Ok,
            3,
            &bench("gpu"),
            "hybrid",
        )
        .unwrap();
        assert_eq!(
            row,
            "7,h,d.nec,hallen,1,ok,3,full,n/a,gpu,14.200000,1.500000e-3,n/a,n/a,n/a,hybrid"
        );
        let v: serde_json::Value = serde_json::from_str(&super::bench_record_json(
            7,
            "h",
            "d.nec",
            "hallen",
            1,
            BenchStatus::Ok,
            3,
            &bench("cpu"),
            "hybrid",
        ))
        .unwrap();
        assert_eq!(
            (v["exec"].as_str(), v["run_exec"].as_str()),
            (Some("cpu"), Some("hybrid"))
        );
    }

    /// FND-478: `hybrid` only with an open lane; without one it is the CPU pool.
    #[test]
    fn run_exec_is_hybrid_only_with_an_open_lane() {
        use super::{run_exec_label, ExecutionMode};
        assert_eq!(run_exec_label(ExecutionMode::Hybrid, true), "hybrid");
        assert_eq!(run_exec_label(ExecutionMode::Hybrid, false), "cpu");
        assert_eq!(run_exec_label(ExecutionMode::Cpu, false), "cpu");
        assert_eq!(run_exec_label(ExecutionMode::Cpu, true), "cpu");
        assert_eq!(run_exec_label(ExecutionMode::Gpu, false), "gpu");
    }

    #[test]
    fn the_warning_quotes_the_value() {
        let w = csv_line_break_warning("deck", "a\nbench_csv:1,2.nec");
        assert!(!w.contains('\n'), "{w:?}");
        assert!(w.contains("deck \"a\\nbench_csv:1,2.nec\""), "{w}");
        assert!(w.contains("--bench-format json"), "{w}");
    }
}

#[cfg(test)]
mod json_number_tests {
    use super::{bench_record_json, freq_json, residual_json, BenchRecord, BenchStatus};

    #[test]
    fn a_bench_record_escapes_every_string_it_writes() {
        // The deck path and `$HOSTNAME` are the user's; `exec` on a `--hosts`
        // record is `ssh-` and the worker's own word, unchecked (FND-431).
        let bench = BenchRecord {
            mode: "full".to_string(),
            pulse_rhs: "n/a".to_string(),
            exec: "ssh-c\u{1}pu".to_string(),
            freq_mhz: 14.2,
            abs_res: Some(1.5e-3),
            rel_res: None,
            diag_spread: None,
            sin_rel_res: None,
        };
        let deck = "dir/a\tb\"c\\d\ne.nec";
        let line = bench_record_json(
            7,
            "h\nost",
            deck,
            "hallen",
            1,
            BenchStatus::Ok,
            3,
            &bench,
            "cpu",
        );
        assert!(!line.contains('\n') && !line.contains('\t'), "{line:?}");
        let v: serde_json::Value = serde_json::from_str(&line).expect("strict JSON");
        assert_eq!(v["deck"], deck);
        assert_eq!(v["target"], "h\nost");
        assert_eq!(v["exec"], "ssh-c\u{1}pu");
        assert_eq!(v["freq_mhz"], 14.2);
        assert!(v["rel_res"].is_null());
    }

    #[test]
    fn a_bench_record_writes_a_non_finite_number_as_null() {
        assert_eq!(freq_json(14.2), "14.200000");
        assert_eq!(residual_json(Some(1.5e-3)), "1.500000e-3");
        assert_eq!(residual_json(None), "null");
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(freq_json(v), "null", "{v}");
            assert_eq!(residual_json(Some(v)), "null", "{v}");
        }
    }
}
