use super::solve_session::{residual_field, residual_json, BenchRecord};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BenchFormat {
    Human,
    Csv,
    Json,
}

pub(super) fn epoch_millis_now() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

pub(super) fn emit_bench_csv_header() {
    eprintln!(
        "bench_csv:timestamp_unix_ms,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,exec,freq_mhz,abs_res,rel_res,diag_spread,sin_rel_res"
    );
}

pub(super) fn emit_bench_record_csv(
    target: &str,
    deck: &str,
    solver: &str,
    run: usize,
    elapsed_ms: u128,
    bench: &BenchRecord,
) {
    eprintln!(
        "bench_csv:{},{},{},{},{},ok,{},{},{},{},{:.6},{},{},{},{}",
        epoch_millis_now(),
        target,
        deck,
        solver,
        run,
        elapsed_ms,
        bench.mode,
        bench.pulse_rhs,
        bench.exec,
        bench.freq_mhz,
        residual_field(bench.abs_res),
        residual_field(bench.rel_res),
        residual_field(bench.diag_spread),
        residual_field(bench.sin_rel_res)
    );
}

pub(super) fn emit_bench_record_json(
    target: &str,
    deck: &str,
    solver: &str,
    run: usize,
    elapsed_ms: u128,
    bench: &BenchRecord,
) {
    let record = bench_record_json(
        epoch_millis_now(),
        target,
        deck,
        solver,
        run,
        elapsed_ms,
        bench,
    );
    eprintln!("bench_json:{record}");
}

/// The `bench_json:` record's object. Every string through
/// [`json_str`](super::json_write::json_str): `deck` is the user's path and
/// `target` is `$HOSTNAME`, and a tab or line feed in either wrote a record no
/// strict parser reads, a line feed splitting it into two lines (FND-431).
fn bench_record_json(
    timestamp_unix_ms: u128,
    target: &str,
    deck: &str,
    solver: &str,
    run: usize,
    elapsed_ms: u128,
    bench: &BenchRecord,
) -> String {
    use super::json_write::json_str;
    format!(
        "{{\"timestamp_unix_ms\":{},\"target\":{},\"deck\":{},\"solver\":{},\"run\":{},\"status\":\"ok\",\"elapsed_ms\":{},\"diag_mode\":{},\"pulse_rhs\":{},\"exec\":{},\"freq_mhz\":{},\"abs_res\":{},\"rel_res\":{},\"diag_spread\":{},\"sin_rel_res\":{}}}",
        timestamp_unix_ms,
        json_str(target),
        json_str(deck),
        json_str(solver),
        run,
        elapsed_ms,
        json_str(&bench.mode),
        json_str(&bench.pulse_rhs),
        json_str(&bench.exec),
        freq_json(bench.freq_mhz),
        residual_json(bench.abs_res),
        residual_json(bench.rel_res),
        residual_json(bench.diag_spread),
        residual_json(bench.sin_rel_res)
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
mod json_number_tests {
    use super::{bench_record_json, freq_json, residual_json, BenchRecord};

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
        let line = bench_record_json(7, "h\nost", deck, "hallen", 1, 3, &bench);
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
