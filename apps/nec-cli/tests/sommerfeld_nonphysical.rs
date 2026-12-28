// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// FND-481: the Sommerfeld correction is a reaction over the rcm currents divided
// by I_feed², and on a feed carrying a small fraction of the wire's peak current
// it printed a negative resistance as `sommerfeld-applied`: a 1 λ wire fed at its
// centre 0.012 λ over `GN 2` 13 / 0.005 read −1633 Ω at 2349 segments (fnec's
// MPIE +989 Ω), −2297 Ω at the 261 segments below. The correction now declines
// where it turns the passive rcm impedance non-passive; the low-ground advice
// names it only where it would apply; a sweep says its declines once; `fnec
// converge` calls a row whose meshes priced different models not comparable.
//
// All decks: 29.9 MHz (λ = 10.027 m), horizontal, radius 1 mm, `GN 2` 13 / 0.005.

use std::process::{Command, Output};

mod common;

const MPIE_REMEDY: &str = "--solver mpie";
const SOMMERFELD_REMEDY: &str = "--ground-solver sommerfeld`";
const CONVERGE_REMEDY: &str = "fnec converge";
const NONPHYSICAL: &str = "gsolver=sommerfeld-declined-nonphysical";
/// The label of a correction applied but not to be trusted (FND-415).
const UNCERTAIN: &str = "sommerfeld-applied-uncertain";

/// A horizontal wire of `len` metres `h` metres up, `n` segments, driven on
/// `feed` by an `EX {ex}` card, over soil at `fr` (an `FR` card's fields after
/// the step type).
fn wire(len: f64, h: f64, n: u32, ex: u32, feed: u32, fr: &str, ld: &str) -> String {
    let a = len / 2.0;
    format!(
        "CE\nGW 1 {n} -{a} 0 {h} {a} 0 {h} 0.001\nGE 0\n{ld}GN 2 0 0 0 13 0.005\n\
         EX {ex} 1 {feed} 0 1 0\nFR 0 {fr}\nEN\n"
    )
}

/// The finding's deck: 1 λ fed at its centre (segment 131 of 261), 0.012 λ up.
fn one_lambda_centre(ex: u32) -> String {
    wire(10.027, 0.12, 261, ex, 131, "1 0 0 29.9 0", "")
}

/// λ/2 fed on its end segment, 0.03 λ up, on `n` segments: r = 0.14 at 63.
fn half_lambda_end_fed(n: u32) -> String {
    wire(5.0135, 0.3, n, 0, 1, "1 0 0 29.9 0", "")
}

/// `args`, in the pulse basis unless they name a basis or a solver: the correction after
/// the solve is that basis's. The default basis has the surface wave in the solve
/// (FND-526, `surface_wave_cli.rs`).
fn in_pulse<'a>(args: &[&'a str]) -> Vec<&'a str> {
    let named = args.contains(&"--hallen-basis") || args.contains(&"--solver");
    let basis: &[&str] = if named {
        &[]
    } else {
        &["--hallen-basis", "pulse"]
    };
    [args, basis].concat()
}

fn fnec(name: &str, args: &[&str], deck: &str) -> Output {
    let path = common::TempDeck::new(name, deck);
    Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(in_pulse(args))
        .arg(path.path())
        .output()
        .expect("run fnec")
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// FND-415's warning lines.
fn uncertain_lines(err: &str) -> Vec<&str> {
    err.lines()
        .filter(|l| l.starts_with("warning: ") && l.contains("(FND-415)"))
        .collect()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// Every FEEDPOINTS row, verbatim (TAG SEG V_RE V_IM I_RE I_IM Z_RE Z_IM).
fn feed_rows(o: &Output) -> Vec<String> {
    stdout(o)
        .lines()
        .filter(|l| {
            let p: Vec<&str> = l.split_whitespace().collect();
            p.len() == 8
                && p[0].parse::<u32>().is_ok()
                && p[1].parse::<u32>().is_ok()
                && p[2].parse::<f64>().is_ok()
        })
        .map(str::to_string)
        .collect()
}

/// The low-ground caveat line of a run's stderr.
fn low_ground_line(err: &str) -> String {
    err.lines()
        .find(|l| l.contains("above finite ground"))
        .unwrap_or_else(|| panic!("no low-ground caveat:\n{err}"))
        .to_string()
}

/// Every warning line saying a non-physical decline.
fn nonphysical_lines(err: &str) -> Vec<&str> {
    err.lines()
        .filter(|l| l.contains("has a non-positive resistance"))
        .collect()
}

/// The guard: declined, the rcm row reported unchanged, exit 0; the warning names
/// the feed's current ratio, the MPIE (which takes this deck) and a mesh study,
/// and does not call the rcm Z trustworthy or name an antiresonance.
#[test]
fn a_correction_that_makes_the_resistance_negative_is_declined() {
    let deck = one_lambda_centre(0);
    let somm = fnec("np-guard.nec", &["--ground-solver", "sommerfeld"], &deck);
    let plain = fnec("np-guard.nec", &[], &deck);
    let err = stderr(&somm);
    assert!(somm.status.success(), "{err}");
    common::assert_diag_field(&err, "gsolver", "sommerfeld-declined-nonphysical");
    assert_eq!(feed_rows(&somm), feed_rows(&plain), "declined, yet Z moved");
    let w = nonphysical_lines(&err);
    assert_eq!(w.len(), 1, "one warning for one point:\n{err}");
    let w = w[0];
    assert!(
        w.contains("the feed carries 0.16× the peak current")
            && w.contains(MPIE_REMEDY)
            && w.contains(CONVERGE_REMEDY)
            && w.contains("no better trusted")
            && !w.contains("antiresonance"),
        "{w}"
    );
    // What the correction would have printed (−2296.5 + j2224.2 Ω) is in the warning, negative.
    assert!(w.contains("impedance -2296."), "{w}");
    // One minus sign for R and X, the ASCII one the tables print: the rcm value
    // here is 2931.8 − j3592.6.
    assert!(
        w.contains(" - j3592.") && !w.contains('\u{2212}'),
        "a negative X must read like a negative R: {w}"
    );
}

/// A current source (`EX 4`), which the MPIE refuses: the decline does not name
/// it, and the rcm run's advice names neither the MPIE nor the correction that
/// would decline (Fable N1).
#[test]
fn a_current_source_is_neither_sent_to_the_mpie_nor_to_the_correction() {
    let deck = one_lambda_centre(4);
    let somm = fnec("np-ex4.nec", &["--ground-solver", "sommerfeld"], &deck);
    let err = stderr(&somm);
    assert!(somm.status.success(), "{err}");
    assert!(err.contains(NONPHYSICAL), "{err}");
    let w = nonphysical_lines(&err);
    assert_eq!(w.len(), 1, "{err}");
    assert!(
        !w[0].contains(MPIE_REMEDY) && w[0].contains(CONVERGE_REMEDY),
        "{}",
        w[0]
    );
    let advice = low_ground_line(&stderr(&fnec("np-ex4.nec", &[], &deck)));
    assert!(
        !advice.contains(SOMMERFELD_REMEDY) && !advice.contains(MPIE_REMEDY),
        "{advice}"
    );
}

/// An end-fed λ/2 at 0.03 λ (Fable N1, N3): on 63 segments the correction reads
/// −242 − j7305 and declines, and the rcm run is not sent there; on 189 it reads
/// +147 − j15911, applies, and the advice names it — the same pricing on the same
/// currents decides both.
#[test]
fn the_advice_names_the_correction_only_where_it_applies() {
    let coarse = half_lambda_end_fed(63);
    let somm = stderr(&fnec(
        "np-ef63.nec",
        &["--ground-solver", "sommerfeld"],
        &coarse,
    ));
    assert!(somm.contains(NONPHYSICAL), "{somm}");
    let w = nonphysical_lines(&somm);
    assert!(
        w.len() == 1 && !w[0].contains(MPIE_REMEDY),
        "the MPIE refuses a free-end feed: {somm}"
    );
    let advice = low_ground_line(&stderr(&fnec("np-ef63.nec", &[], &coarse)));
    assert!(!advice.contains(SOMMERFELD_REMEDY), "{advice}");

    let fine = half_lambda_end_fed(189);
    let somm = stderr(&fnec(
        "np-ef189.nec",
        &["--ground-solver", "sommerfeld"],
        &fine,
    ));
    // Applied there, but not to be trusted (FND-415), so not advised either.
    common::assert_diag_field(&somm, "gsolver", UNCERTAIN);
    let advice = low_ground_line(&stderr(&fnec("np-ef189.nec", &[], &fine)));
    assert!(!advice.contains(SOMMERFELD_REMEDY), "{advice}");
}

/// The centre-fed λ/2 keeps both remedies, and a 1 λ wire fed at a quarter
/// (r ≈ 1) at 0.03 λ is applied, with FND-415's warning: the guard that declines
/// is not keyed on length.
#[test]
fn a_feed_at_a_current_maximum_keeps_the_correction_and_its_advice() {
    let half = wire(5.0135, 0.3, 21, 0, 11, "1 0 0 29.9 0", "");
    let advice = low_ground_line(&stderr(&fnec("np-half.nec", &[], &half)));
    assert!(
        advice.contains(MPIE_REMEDY) && advice.contains(SOMMERFELD_REMEDY),
        "{advice}"
    );
    let quarter = wire(10.027, 0.3, 37, 0, 10, "1 0 0 29.9 0", "");
    let err = stderr(&fnec(
        "np-quarter.nec",
        &["--ground-solver", "sommerfeld"],
        &quarter,
    ));
    common::assert_diag_field(&err, "gsolver", UNCERTAIN);
    assert!(nonphysical_lines(&err).is_empty(), "{err}");
}

/// A run with a negative-resistance load may have a negative feedpoint: the guard
/// stands aside, and the correction applies as before.
#[test]
fn a_run_with_a_negative_load_is_not_guarded() {
    let deck = wire(
        10.027,
        0.12,
        261,
        0,
        131,
        "1 0 0 29.9 0",
        "LD 0 1 1 1 -1 0 0\n",
    );
    let err = stderr(&fnec(
        "np-negload.nec",
        &["--ground-solver", "sommerfeld"],
        &deck,
    ));
    common::assert_diag_field(&err, "gsolver", UNCERTAIN);
    assert!(nonphysical_lines(&err).is_empty(), "{err}");
}

/// A sweep through the antiresonance (26–31 MHz on the finding's wire) declines
/// row by row, 29 and 30 MHz here, and says so once for the run, naming them; the
/// per-point sentence does not print.
#[test]
fn a_sweep_names_its_declined_frequencies_once() {
    let deck = wire(10.027, 0.12, 261, 0, 131, "6 0 0 26 1", "");
    let o = fnec("np-sweep.nec", &["--ground-solver", "sommerfeld"], &deck);
    let err = stderr(&o);
    assert!(o.status.success(), "{err}");
    let gsolvers: Vec<&str> = err
        .lines()
        .filter(|l| l.starts_with("diag: "))
        .filter_map(|l| {
            l.split_whitespace()
                .find_map(|f| f.strip_prefix("gsolver="))
        })
        .collect();
    assert_eq!(
        gsolvers,
        [
            UNCERTAIN,
            UNCERTAIN,
            UNCERTAIN,
            "sommerfeld-declined-nonphysical",
            "sommerfeld-declined-nonphysical",
            UNCERTAIN
        ],
        "{err}"
    );
    let w = nonphysical_lines(&err);
    assert_eq!(w.len(), 1, "one run-level warning:\n{err}");
    assert!(
        w[0].contains("declined at 2 of the sweep's frequencies: 29.000000, 30.000000 MHz"),
        "{}",
        w[0]
    );
    // And the applied four, one warning for the run (FND-415).
    let w = uncertain_lines(&err);
    assert_eq!(w.len(), 1, "{err}");
    assert!(w[0].contains("the worst of 4 solved points"), "{}", w[0]);
}

/// FND-415: a correction applied where a first-order one is not to be trusted
/// says so: 0.6 λ fed a fifth along reads 2751 − j9425 Ω for nec2c's 1350 − j1030.
/// The λ/2 fed at its centre, a correction of the same size, is silent, and only
/// it is advised; so is a wire of the first one's length and feed high up.
#[test]
fn a_correction_too_large_for_its_feed_warns_and_is_not_advised() {
    let warned = wire(6.016, 0.2, 73, 0, 15, "1 0 0 29.9 0", "");
    let half = wire(5.0135, 0.2, 61, 0, 31, "1 0 0 29.9 0", "");
    let high = wire(6.016, 3.0, 73, 0, 37, "1 0 0 29.9 0", "");
    for (name, deck, uncertain) in [
        ("off", &warned, true),
        ("half", &half, false),
        ("high", &high, false),
    ] {
        let file = format!("np-unc-{name}.nec");
        let err = stderr(&fnec(&file, &["--ground-solver", "sommerfeld"], deck));
        let label = if uncertain {
            UNCERTAIN
        } else {
            "sommerfeld-applied"
        };
        common::assert_diag_field(&err, "gsolver", label);
        let w = uncertain_lines(&err);
        assert_eq!(w.len(), usize::from(uncertain), "{name}: {err}");
        assert!(w.iter().all(|w| w.contains(MPIE_REMEDY)), "{name}: {err}");
        let m = fnec(&file, &["match", "--ground-solver", "sommerfeld"], deck);
        assert_eq!(
            stdout(&m)
                .matches("NOTE the Sommerfeld correction is large")
                .count(),
            usize::from(uncertain),
            "{name}: {}",
            stdout(&m)
        );
    }
    // A sweep says it once, and names its worst point, here the middle one.
    let sweep = wire(6.016, 0.2, 73, 0, 15, "3 0 0 26 4", "");
    let err = stderr(&fnec(
        "np-unc-sweep.nec",
        &["--ground-solver", "sommerfeld"],
        &sweep,
    ));
    let w = uncertain_lines(&err);
    assert!(
        w.len() == 1
            && w[0].contains("at 30.000000 MHz")
            && w[0].contains("the worst of 3 solved points"),
        "{err}"
    );
    for (deck, advised) in [(&warned, false), (&half, true)] {
        let advice = low_ground_line(&stderr(&fnec("np-unc-adv.nec", &[], deck)));
        assert!(advice.contains(MPIE_REMEDY), "{advice}");
        assert_eq!(advice.contains(SOMMERFELD_REMEDY), advised, "{advice}");
    }
}

/// `fnec converge` on the end-fed λ/2: declined at 63 segments, applied at 189.
/// The row's two meshes priced different models, so it is not comparable: no
/// verdict, `ALL_SETTLED false`, JSON `"settled": "not-comparable"`, exit 0.
#[test]
fn converge_calls_a_row_with_mixed_ground_models_not_comparable() {
    let deck = half_lambda_end_fed(21);
    let args = [
        "converge",
        "--factors",
        "3,9",
        "--ground-solver",
        "sommerfeld",
    ];
    let o = fnec("np-conv.nec", &args, &deck);
    let err = stderr(&o);
    assert!(o.status.success(), "{err}");
    let out = stdout(&o);
    let meshes: Vec<&str> = out.lines().filter(|l| l.starts_with("MESH ")).collect();
    assert!(
        meshes.len() == 2
            && meshes[0].contains("SEGMENTS 63")
            && meshes[0].ends_with("GSOLVER sommerfeld-declined-nonphysical BASIS pulse")
            && meshes[1].contains("SEGMENTS 189")
            && meshes[1].ends_with("GSOLVER sommerfeld-applied-uncertain BASIS pulse"),
        "{out}"
    );
    assert!(
        out.contains("SETTLED not-comparable\n") && out.contains("ALL_SETTLED false"),
        "{out}"
    );
    assert!(err.contains("is not comparable across the meshes"), "{err}");
    let w = nonphysical_lines(&err);
    assert_eq!(w.len(), 1, "{err}");
    // Inside a study the remedy is a finer study, not `fnec converge` itself.
    assert!(
        !w[0].contains(CONVERGE_REMEDY) && w[0].contains("larger `--factors`"),
        "{}",
        w[0]
    );

    let json = fnec(
        "np-conv.nec",
        &[&args[..], &["--output-format", "json"]].concat(),
        &deck,
    );
    let v: serde_json::Value = serde_json::from_slice(&json.stdout).expect("json");
    assert_eq!(v["rows"][0]["settled"], "not-comparable");
    assert_eq!(v["rows"][0]["meshes"][1]["gsolver"], UNCERTAIN);
    assert_eq!(v["all_settled"], false);
}

/// FND-415: two meshes that both applied the correction priced one model, though
/// only the coarser is warned about: an end-fed λ/2 wire 1.2 m up.
#[test]
fn converge_compares_two_meshes_that_both_applied_the_correction() {
    let deck = wire(5.0135, 1.2, 21, 0, 1, "1 0 0 29.9 0", "");
    let args = [
        "converge",
        "--factors",
        "1,3",
        "--ground-solver",
        "sommerfeld",
    ];
    let o = fnec("np-conv-applied.nec", &args, &deck);
    let (out, err) = (stdout(&o), stderr(&o));
    assert!(o.status.success(), "{err}");
    let meshes: Vec<&str> = out.lines().filter(|l| l.starts_with("MESH ")).collect();
    assert!(
        meshes.len() == 2
            && meshes[0].contains("GSOLVER sommerfeld-applied-uncertain ")
            && meshes[1].contains("GSOLVER sommerfeld-applied "),
        "{out}"
    );
    assert!(out.contains("SETTLED undecided\n"), "{out}");
    let warned = err.lines().filter(|l| l.contains("(FND-415)")).count();
    assert_eq!(warned, 1, "{err}");
}

/// The FND-325 resolution decline mixed with an applied mesh is not comparable
/// either (a behaviour change: it was judged as a mesh series). A 5 m wire
/// 0.15 m up: 21 segments (0.238 m) decline, 63 (0.079 m) apply.
#[test]
fn converge_calls_a_resolution_decline_beside_an_applied_mesh_not_comparable() {
    let deck = wire(5.0, 0.15, 21, 0, 11, "1 0 0 29.9 0", "");
    let o = fnec(
        "np-conv-res.nec",
        &[
            "converge",
            "--factors",
            "1,3,9",
            "--ground-solver",
            "sommerfeld",
        ],
        &deck,
    );
    let out = stdout(&o);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(
        out.contains("GSOLVER sommerfeld-declined-resolution")
            && out.contains("GSOLVER sommerfeld-applied")
            && out.contains("SETTLED not-comparable\n")
            && !out.contains("TAIL_R"),
        "{out}"
    );
}

/// The 26–31 MHz sweep of [`a_sweep_names_its_declined_frequencies_once`].
fn antiresonance_sweep() -> String {
    wire(10.027, 0.12, 261, 0, 131, "6 0 0 26 1", "")
}

/// FND-488: each JSON record names what became of the correction at its point,
/// the `diag:` line's value for the same point — the two declined frequencies
/// among applied ones, so neither the first nor the last point's outcome can
/// stand for the sweep — and a declined record's impedance is the plain run's.
#[test]
fn json_names_each_points_ground_solver() {
    let deck = antiresonance_sweep();
    let json = ["--output-format", "json"];
    let somm = fnec(
        "np-json.nec",
        &["--ground-solver", "sommerfeld", json[0], json[1]],
        &deck,
    );
    let err = stderr(&somm);
    assert!(somm.status.success(), "{err}");
    let applied = Some(UNCERTAIN.to_string());
    let declined = Some("sommerfeld-declined-nonphysical".to_string());
    assert_eq!(
        common::assert_json_gsolver_matches_diag(&stdout(&somm), &err),
        [
            applied.clone(),
            applied.clone(),
            applied.clone(),
            declined.clone(),
            declined,
            applied
        ]
    );
    let plain = fnec("np-json.nec", &json, &deck);
    assert!(plain.status.success(), "{}", stderr(&plain));
    let recs = |o: &Output| -> Vec<serde_json::Value> {
        serde_json::from_slice(&o.stdout).expect("a JSON array")
    };
    let (somm, plain) = (recs(&somm), recs(&plain));
    let z = |r: &serde_json::Value| (r["freq_mhz"].clone(), r["z_re"].clone(), r["z_im"].clone());
    for i in [3, 4] {
        assert_eq!(z(&somm[i]), z(&plain[i]), "declined, yet Z moved");
    }
    // And an applied record's did move: the control for the comparison above.
    assert_ne!(z(&somm[0]), z(&plain[0]));
}

/// The `fnec match` note a declined block carries (FND-488).
const MATCH_DECLINE_NOTE: &str =
    "the Sommerfeld correction was declined here (sommerfeld-declined-nonphysical)";

/// `fnec match` prices the rcm impedance with exit 0 and the child's warning on
/// stderr (FND-325 G3), and a declined block says so in its notes (FND-488).
#[test]
fn match_prices_the_rcm_impedance_of_a_declined_point() {
    let deck = one_lambda_centre(0);
    let z_load = |o: &Output| {
        stdout(o)
            .lines()
            .find(|l| l.starts_with("Z_LOAD "))
            .map(str::to_string)
            .unwrap_or_else(|| panic!("no Z_LOAD:\n{}", stdout(o)))
    };
    let somm = fnec(
        "np-match.nec",
        &["match", "--ground-solver", "sommerfeld"],
        &deck,
    );
    let plain = fnec("np-match.nec", &["match"], &deck);
    assert!(somm.status.success(), "{}", stderr(&somm));
    assert_eq!(z_load(&somm), z_load(&plain));
    assert_eq!(
        nonphysical_lines(&stderr(&somm)).len(),
        1,
        "{}",
        stderr(&somm)
    );
    // The text report's NOTE, once; none on the plain run.
    let notes = |o: &Output| -> Vec<String> {
        stdout(o)
            .lines()
            .filter(|l| l.starts_with("NOTE "))
            .map(str::to_string)
            .collect()
    };
    let somm_notes = notes(&somm);
    assert!(
        somm_notes.len() == 1 && somm_notes[0].contains(MATCH_DECLINE_NOTE),
        "{somm_notes:?}"
    );
    assert!(notes(&plain).is_empty(), "{:?}", notes(&plain));

    // The sweep through the antiresonance: the note sits on exactly the 29 and
    // 30 MHz blocks, in the JSON document and, once each, in the text report.
    let sweep = antiresonance_sweep();
    let block_notes = |args: &[&str]| -> Vec<(f64, Vec<String>)> {
        let o = fnec(
            "np-match-sweep.nec",
            &[&["match"][..], args, &["--output-format", "json"]].concat(),
            &sweep,
        );
        assert!(o.status.success(), "{}", stderr(&o));
        let v: serde_json::Value = serde_json::from_slice(&o.stdout).expect("json");
        v["blocks"]
            .as_array()
            .expect("blocks")
            .iter()
            .map(|b| {
                let notes = b["notes"]
                    .as_array()
                    .expect("notes")
                    .iter()
                    .map(|n| n.as_str().expect("a string").to_string())
                    .collect();
                (b["freq_mhz"].as_f64().expect("freq"), notes)
            })
            .collect()
    };
    let somm = block_notes(&["--ground-solver", "sommerfeld"]);
    assert_eq!(somm.len(), 6, "{somm:?}");
    let noted: Vec<f64> = somm
        .iter()
        .filter(|(_, n)| n.iter().any(|n| n.contains(MATCH_DECLINE_NOTE)))
        .map(|(f, _)| *f)
        .collect();
    assert_eq!(noted, [29.0, 30.0], "{somm:?}");
    // Each applied block says that its correction is not to be trusted (FND-415).
    let noted: Vec<f64> = somm
        .iter()
        .filter(|(_, n)| n.iter().any(|n| n.contains(UNCERTAIN)))
        .map(|(f, _)| *f)
        .collect();
    assert_eq!(noted, [26.0, 27.0, 28.0, 31.0], "{somm:?}");
    for (f, n) in &somm {
        assert!(n.len() <= 1, "{f} MHz: {n:?}");
    }
    let plain = block_notes(&[]);
    assert!(plain.iter().all(|(_, n)| n.is_empty()), "{plain:?}");

    let text = fnec(
        "np-match-sweep.nec",
        &["match", "--ground-solver", "sommerfeld"],
        &sweep,
    );
    assert!(text.status.success(), "{}", stderr(&text));
    let out = stdout(&text);
    let mut freq = None;
    let mut noted = Vec::new();
    for l in out.lines() {
        if let Some(f) = l.strip_prefix("FREQ_MHZ ") {
            freq = Some(f.to_string());
        } else if l.starts_with("NOTE ") && l.contains(MATCH_DECLINE_NOTE) {
            noted.push(freq.clone().expect("a NOTE inside a block"));
        }
    }
    assert_eq!(noted, ["29.000000", "30.000000"], "{out}");
}

/// The applied control: a λ/2 wire fed at its centre, where the correction
/// applies, gets no note (FND-488).
#[test]
fn match_notes_no_decline_where_the_correction_applies() {
    let half = wire(5.0135, 0.3, 21, 0, 11, "1 0 0 29.9 0", "");
    let o = fnec(
        "np-match-half.nec",
        &[
            "match",
            "--ground-solver",
            "sommerfeld",
            "--output-format",
            "json",
        ],
        &half,
    );
    let err = stderr(&o);
    assert!(o.status.success(), "{err}");
    common::assert_diag_field(&err, "gsolver", "sommerfeld-applied");
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).expect("json");
    assert_eq!(v["blocks"][0]["notes"], serde_json::json!([]), "{v}");
}

/// `fnec converge`'s low-ground advice is each mesh's own: a λ/2 wire 0.15 m up
/// is not sent to the correction on 21 segments, longer than that, and is on 63
/// (FND-325). It is priced on the mesh's solved currents (FND-481): the end-fed
/// λ/2 is sent on neither mesh, declined on one and not to be trusted on the
/// other (FND-415).
#[test]
fn converge_names_the_correction_only_on_a_mesh_where_it_applies() {
    let low = wire(5.0, 0.15, 21, 0, 11, "1 0 0 29.9 0", "");
    for (deck, factors, advised) in [
        (low, [1, 3], [false, true]),
        (half_lambda_end_fed(21), [3, 9], [false, false]),
    ] {
        let list = format!("{},{}", factors[0], factors[1]);
        let o = fnec("np-conv-adv.nec", &["converge", "--factors", &list], &deck);
        let err = stderr(&o);
        assert!(o.status.success(), "{err}");
        for (factor, advised) in factors.into_iter().zip(advised) {
            let prefix = format!("mesh {factor}x: ");
            let advice = err
                .lines()
                .find(|l| l.starts_with(&prefix) && l.contains("above finite ground"))
                .unwrap_or_else(|| panic!("no `{prefix}` low-ground caveat:\n{err}"));
            assert_eq!(advice.contains(SOMMERFELD_REMEDY), advised, "{advice}");
        }
    }
}
