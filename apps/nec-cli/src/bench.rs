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

fn json_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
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
    eprintln!(
        "bench_json:{{\"timestamp_unix_ms\":{},\"target\":\"{}\",\"deck\":\"{}\",\"solver\":\"{}\",\"run\":{},\"status\":\"ok\",\"elapsed_ms\":{},\"diag_mode\":\"{}\",\"pulse_rhs\":\"{}\",\"exec\":\"{}\",\"freq_mhz\":{},\"abs_res\":{},\"rel_res\":{},\"diag_spread\":{},\"sin_rel_res\":{}}}",
        epoch_millis_now(),
        json_escape(target),
        json_escape(deck),
        json_escape(solver),
        run,
        elapsed_ms,
        json_escape(&bench.mode),
        json_escape(&bench.pulse_rhs),
        json_escape(&bench.exec),
        freq_json(bench.freq_mhz),
        residual_json(bench.abs_res),
        residual_json(bench.rel_res),
        residual_json(bench.diag_spread),
        residual_json(bench.sin_rel_res)
    );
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
    use super::{freq_json, residual_json};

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
