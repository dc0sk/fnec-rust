// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-531: a wire that crosses close beside another between the ends of its own segments.
//!
//! The values are not a reference program's (nec2c does not settle on the first deck) but
//! fnec's own with the integral along each section taken twelve times finer, so they hold
//! the quadrature and claim nothing about the model.

mod common;

use std::process::Command;

const NEG: &str = "\
CE
GW 1 11 -5.1 0 0 5.1 0 0 0.001
GW 2 11 0.9028252278584539 -0.29405004019586933 0.003 1.9028252278584539 1.438000767373008 0.003 0.001
GE 0
EX 0 2 6 0 1 0
FR 0 1 0 0 14.2 0
EN
";

const SHALLOW: &str = "\
CE
GW 1 5 -10.0 0 0 10.0 0 0 0.0001
GW 2 21 -2.3992007563434945 -0.31266670027846416 4.248409661848605e-05 5.564182492760392 0.45187710349710614 4.248409661848605e-05 0.0001
GE 0
EX 0 2 11 0 1 0
FR 0 1 0 0 14.2 0
EN
";

const BENT: &str = "\
CE
GW 1 11 -10.0 0 0 10.0 0 0 0.001
GW 2 21 -3.491037631222805 -0.636379104094766 0.0006312674152260181 -2.783911962792842 0.07070878934386289 0.0006312674152260181 0.0001
GW 3 21 -2.783911962792842 0.07070878934386289 0.0006312674152260181 -3.7520612258524038 0.32108251887079886 0.0006312674152260181 0.0001
GE 0
EX 0 1 6 0 1 0
FR 0 1 0 0 3.5 0
EN
";

/// Z of the deck's one feed, in the default basis on the processor.
fn z(name: &str, deck: &str) -> (f64, f64) {
    let deck = common::TempDeck::new(name, deck);
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg(deck.path())
        .args(["--exec", "cpu", "--output-format", "json"])
        .output()
        .expect("fnec runs");
    assert!(out.status.success(), "{out:?}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    let r = v.get(0).unwrap_or(&v);
    (r["z_re"].as_f64().unwrap(), r["z_im"].as_f64().unwrap())
}

#[test]
fn a_wire_crossing_close_beside_another_is_integrated_where_it_is_nearest() {
    for (name, deck, want) in [
        // An impossible -42.33 - j2238.07 without the cut.
        ("negative_r", NEG, (25.103686312497565, -2240.5874033739474)),
        // 5 degrees, nearest away from the piece's middle: 7 % off without the cut and 14 %
        // with it at the middle.
        (
            "shallow",
            SHALLOW,
            (11.662141045249715, -460.25008921950916),
        ),
        // A V whose arm crosses at 45 degrees, 3.5 MHz: 2.2 % off, and no warning.
        ("bent", BENT, (11.278103038552537, -1073.111524968147)),
    ] {
        let got = z(&format!("fnd531_{name}.nec"), deck);
        let off = (got.0 - want.0).hypot(got.1 - want.1) / want.0.hypot(want.1);
        println!("{name}: {got:?}, {off:.1e}");
        assert!(off < 1e-8, "{name}: {got:?} for {want:?}, {off:e}");
    }
}
