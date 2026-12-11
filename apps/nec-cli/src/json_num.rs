//! The one writer of a float into the CLI's hand-written JSON (FND-429).
//!
//! The main command wrote `{z_re}` (`Display`), which prints `NaN` and `inf` —
//! not JSON — while `fnec converge` mapped a non-finite value to `null` and
//! `fnec match` (serde) did the same: three conventions in one binary. A
//! non-finite feedpoint impedance is now refused where it is priced
//! (`nec_solver::feedpoint_impedance`), so this `null` is the backstop for every
//! other float, never the answer for an impedance.

/// A JSON number for `v`, or `null` when `v` is not finite (JSON has no NaN or
/// infinity). `Debug`, so a float stays a float (`14.0`, not `14`) and an extreme
/// is written in exponent form (`1e300`, not 301 digits).
pub(crate) fn json_f64(v: f64) -> String {
    if v.is_finite() {
        format!("{v:?}")
    } else {
        "null".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::json_f64;

    #[test]
    fn a_finite_float_is_a_json_number_and_a_non_finite_one_is_null() {
        assert_eq!(json_f64(1.0), "1.0");
        assert_eq!(json_f64(14.2), "14.2");
        assert_eq!(json_f64(1e300), "1e300");
        assert_eq!(json_f64(-0.0), "-0.0");
        assert_eq!(json_f64(1.6e-5), "1.6e-5");
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(json_f64(v), "null", "{v}");
        }
        // Each finite form parses as a JSON number with a strict parser.
        for v in [1.0, 14.2, 1e300, -0.0, 1.6e-5, -123.456] {
            let back: f64 = serde_json::from_str(&json_f64(v)).expect("a JSON number");
            assert_eq!(back.to_bits(), v.to_bits(), "{v}");
        }
    }
}
