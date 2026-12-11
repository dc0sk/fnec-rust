//! The writers of a float and of a string into the CLI's hand-written JSON
//! (FND-429, FND-431).
//!
//! Floats:
//! The main command wrote `{z_re}` (`Display`), which prints `NaN` and `inf` —
//! not JSON — while `fnec converge` mapped a non-finite value to `null` and
//! `fnec match` (serde) did the same: three conventions in one binary. A
//! non-finite feedpoint impedance is now refused where it is priced
//! (`nec_solver::feedpoint_impedance`), so this `null` is the backstop for every
//! other float, never the answer for an impedance.

/// A JSON string literal for `s`, quotes included, escaped as RFC 8259 asks:
/// `"`, `\` and every control character U+0000–U+001F (FND-431). The bench
/// line escaped only `\` and `"` and `converge` added `\n`, so a deck path or a
/// `$HOSTNAME` holding a tab wrote a record no strict parser reads, and a line
/// feed split it in two, the tail a line the file name wrote. serde_json's
/// escaper, through `Value`'s `Display`, which has no `Result` to discard; a
/// string has no policy to carry, unlike [`json_f64`].
pub(crate) fn json_str(s: &str) -> String {
    serde_json::Value::String(s.to_owned()).to_string()
}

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
    use super::{json_f64, json_str};

    #[test]
    fn a_string_is_a_json_string_with_every_control_character_escaped() {
        // The bytes are pinned: a round trip through serde_json alone would be
        // the writer's own library checking itself.
        let pins: [(&str, &str); 11] = [
            ("a\tb", r#""a\tb""#),
            ("a\nb", r#""a\nb""#),
            ("a\rb", r#""a\rb""#),
            ("\u{1}", r#""\u0001""#),
            ("\u{1f}", r#""\u001f""#),
            ("\u{8}\u{c}", r#""\b\f""#),
            (r#"a"b\c"#, r#""a\"b\\c""#),
            ("\u{7f}", "\"\u{7f}\""),
            ("Ω €", "\"Ω €\""),
            ("dir/a.nec", r#""dir/a.nec""#),
            ("", r#""""#),
        ];
        for (s, want) in pins {
            assert_eq!(json_str(s), want, "{s:?}");
            let back: String = serde_json::from_str(&json_str(s)).expect("a JSON string");
            assert_eq!(back, s);
        }
    }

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
