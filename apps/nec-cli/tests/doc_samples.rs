// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The sample outputs the guides print are what the program prints (FND-576).
//!
//! They had been left behind by changes of the default solver, and some were far off. Each block below is run and compared line by line: words
//! exactly, numbers within 1e-5 of their size.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn run(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .current_dir(root())
        .stdin(Stdio::null())
        .output()
        .expect("fnec runs");
    assert!(
        out.status.success(),
        "fnec {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("stdout is UTF-8")
}

fn doc(name: &str) -> String {
    std::fs::read_to_string(root().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The lines from the one line that reads `first` to the end of its code block.
fn block<'a>(name: &str, text: &'a str, first: &str) -> Vec<&'a str> {
    assert_eq!(
        text.lines().filter(|l| *l == first).count(),
        1,
        "{name}: one sample that starts with {first}"
    );
    text.lines()
        .skip_while(|l| *l != first)
        .take_while(|l| !l.starts_with("```"))
        .collect()
}

/// A printed zero may be any small rounding residue; other numbers agree to 1e-5 of their
/// size, those of ordinary size (not a component in farads) also to their last printed digit.
fn same_number(sample: f64, real: f64) -> bool {
    let size = sample.abs();
    let last_digit = if size == 0.0 {
        1e-5
    } else if size > 1e-3 {
        2e-6
    } else {
        0.0
    };
    (sample - real).abs() <= 1e-5 * size + last_digit
}

fn same_line(a: &str, b: &str) -> bool {
    let (a, b): (Vec<_>, Vec<_>) = (a.split(' ').collect(), b.split(' ').collect());
    let same = |x: &str, y: &str| match (x.parse(), y.parse()) {
        (Ok(p), Ok(q)) => same_number(p, q),
        _ => x == y,
    };
    a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| same(x, y))
}

/// `whole`: the sample is the entire output, not only its beginning.
fn check(name: &str, first: &str, args: &[&str], whole: bool) {
    let text = doc(name);
    let sample = block(name, &text, first);
    let out = run(args);
    let real: Vec<&str> = out.lines().collect();
    assert!(
        sample.len() > 5,
        "{name}: the sample has only {} lines",
        sample.len()
    );
    if whole {
        assert_eq!(
            sample.len(),
            real.len(),
            "{name}: lines of fnec {args:?}\n{out}"
        );
    }
    for (i, s) in sample.iter().enumerate() {
        let r = real.get(i).copied().unwrap_or("<no line>");
        assert!(
            same_line(s, r),
            "{name}: the sample of fnec {args:?} reads\n  {s}\nand the program prints\n  {r}"
        );
    }
}

const DIPOLE: &str = "corpus/dipole-freesp-51seg.nec";
const RESONANCE: &str = "examples/resonance-search.nec.toml";

#[test]
fn readme_report() {
    check(
        "README.md",
        "FNEC FEEDPOINT REPORT",
        &["--exec", "cpu", DIPOLE],
        false,
    );
}

#[test]
fn guides_convergence_study() {
    for g in ["docs/cli-guide.md", "docs/automation-guide.md"] {
        check(
            g,
            "CONVERGENCE_STUDY",
            &["converge", "--exec", "cpu", DIPOLE],
            true,
        );
    }
}

#[test]
fn guides_resonance_search() {
    for g in ["docs/cli-guide.md", "docs/automation-guide.md"] {
        check(
            g,
            "RESONANCE_SEARCH_RESULT",
            &["sweep", "--resonance", RESONANCE],
            true,
        );
    }
}

#[test]
fn guides_matching_networks() {
    let deck = ["match", "corpus/monopole-pec-26seg.nec", "--exec", "cpu"];
    check("docs/automation-guide.md", "MATCH_RESULT", &deck, true);
    let typed = ["match", "--z", "73+j42", "--freq", "14.2"];
    check("docs/cli-guide.md", "MATCH_RESULT", &typed, true);
}

/// The impedances the README and the guides quote in their text, to two decimals.
#[test]
fn quoted_impedances() {
    for (name, deck) in [
        ("README.md", DIPOLE),
        ("README.md", "corpus/dipole-ground-51seg.nec"),
        ("README.md", "corpus/monopole-pec-26seg.nec"),
        ("README.md", "corpus/dipole-loaded.nec"),
        ("README.md", "corpus/dipole-nt-tl-equiv-freesp-51seg.nec"),
        ("README.md", "corpus/tl-two-dipoles-linked.nec"),
        ("docs/nec4-support.md", DIPOLE),
        ("docs/cli-guide.md", DIPOLE),
    ] {
        let out = run(&["--exec", "cpu", "--output-format", "json", deck]);
        let v: serde_json::Value = serde_json::from_str(&out).expect("JSON");
        let z = |k: &str| v[0][k].as_f64().expect("an impedance");
        let (r, x) = (z("z_re"), z("z_im"));
        let sign = if x < 0.0 { '−' } else { '+' };
        let want = format!("{r:.2} {sign} j{:.2}", x.abs());
        assert!(
            doc(name).contains(&want),
            "{name} does not quote {want} for {deck}"
        );
    }
}
