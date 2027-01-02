// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! GUI-CHK-014: how much to cut to move the lowest SWR.

use nec_gui::app_state::{AppState, Message, SweepPhase};
use nec_gui::bands::Band;
use nec_gui::model_doc::WireField;
use nec_gui::radio_swr::Transformer;
use nec_gui::solve::{load_model_doc_str, read_source, sweep_deck_str, SolverKind, SweepPoint};
use nec_gui::starter::{Choice, Kind};
use nec_gui::trim::{factor, lowest, parse_mhz, work};

fn build(kind: Kind, band: &str, height: &str) -> AppState {
    let mut state = AppState::default();
    state.apply(&Message::StarterKindSelected(kind));
    state.apply(&Message::StarterBandSelected(Band::from_label(band)));
    state.apply(&Message::StarterHeightChanged(height.into()));
    state.apply(&Message::NewDeck);
    assert!(state.editor.loaded, "{kind} {band} {height}");
    state
}

/// A finished sweep with these points, as the window delivers it.
fn sweep_with(state: &mut AppState, points: &[SweepPoint]) {
    state.apply(&Message::RunSweep);
    let run = state.current_sweep_run().expect("armed");
    for p in points {
        state.apply(&Message::SweepPointComputed(run, p.clone()));
    }
    state.apply(&Message::SweepStreamDone(run));
    assert!(matches!(state.sweep_phase, SweepPhase::Done(_)));
}

/// SWR 1 at `dip` and worse away from it, 20 kHz a step.
fn points(dip: f64) -> Vec<SweepPoint> {
    (-5..=5)
        .map(|i| {
            let (freq_mhz, z_re) = (dip + 0.02 * f64::from(i), 50.0);
            SweepPoint {
                freq_mhz,
                z_re,
                z_im: 5.0 * f64::from(i),
                ..SweepPoint::default()
            }
        })
        .collect()
}

fn really_sweep(state: &mut AppState, start: f64, end: f64, step: f64) -> f64 {
    let text = read_source(state.deck_source()).expect("text");
    let pts = sweep_deck_str(&text, start, end, step, SolverKind::Hallen).expect("sweeps");
    sweep_with(state, &pts);
    state.model_dip().expect("a dip inside the sweep")
}

type Ends = Vec<([f64; 3], [f64; 3])>;

fn wires(state: &AppState) -> Ends {
    let card = |w: &nec_gui::model_doc::WireRow| {
        let c = w.to_card().expect("a wire");
        (c.start, c.end)
    };
    state.editor.doc.wires.iter().map(card).collect()
}

fn length(w: &([f64; 3], [f64; 3])) -> f64 {
    (0..3)
        .map(|k| (w.0[k] - w.1[k]).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// The rule against the solver: apply it, sweep again, and the lowest SWR is where
/// it was wanted but for a tenth of the move and a step. The last rows stand near
/// the lowest height their type takes, where the rule is at its worst.
#[test]
fn a_trim_brings_the_lowest_swr_to_the_wanted_frequency() {
    for (kind, band, height, part) in [
        (Kind::Dipole, "40 m", "10", 0.97),
        (Kind::InvertedV, "20 m", "10", 1.03),
        (Kind::Vertical, "10 m", "8", 1.03),
        (Kind::EndFed, "20 m", "10", 0.97),
        (Kind::DeltaLoop, "20 m", "12", 1.03),
        (Kind::InvertedV, "80 m", "12", 0.97),
        (Kind::InvertedV, "80 m", "12", 1.03),
        (Kind::Dipole, "160 m", "3", 1.03),
    ] {
        let mut state = build(kind, band, height);
        let f = Band::from_label(band).centre();
        let step = f * 0.001;
        let old = really_sweep(&mut state, 0.965 * f, 1.035 * f, step);
        let wanted = old * part;
        state.apply(&Message::TrimWantedChanged(wanted.to_string()));
        assert!(state.model_trim_text().1, "{}", state.model_trim_text().0);
        state.apply(&Message::TrimApply);
        let new = really_sweep(&mut state, 0.985 * wanted, 1.015 * wanted, step);
        let left = (new - wanted).abs();
        assert!(
            left < 0.1 * (wanted - old).abs() + 1.01 * step,
            "{kind} {band} {part}: {old} to {new}, wanted {wanted}"
        );
    }
}

/// What changes and what stays, for a dip 2 % too low: everything is cut by 2 %
/// but the height, the counterpoise and the feed.
#[test]
fn a_trim_cuts_the_wires_that_count_and_leaves_the_rest() {
    for kind in Kind::ALL {
        let mut state = build(kind, "20 m", "15");
        let before = wires(&state);
        let pts = points_through(&state, 13.8);
        sweep_with(&mut state, &pts);
        state.apply(&Message::TrimWantedChanged("14.0816327".into()));
        let (line, can) = state.model_trim_text();
        assert!(can, "{kind}: {line}");
        state.apply(&Message::TrimApply);
        let after = wires(&state);
        let kept: &[usize] = if kind == Kind::EndFed { &[0, 2] } else { &[] };
        for (i, (b, a)) in before.iter().zip(&after).enumerate() {
            let ratio = length(a) / length(b);
            let want = if kept.contains(&i) { 1.0 } else { 0.98 };
            // The end-fed wire is measured from the feed point, half a feed wire in.
            let near = if kind == Kind::EndFed { 3e-4 } else { 3e-5 };
            assert!((ratio - want).abs() < near, "{kind} wire {i}: {ratio}");
        }
        let top = |w: &Ends| w.iter().map(|e| e.0[2].max(e.1[2])).fold(0.0, f64::max);
        if kind == Kind::Vertical {
            assert_eq!(after[0].0, before[0].0, "the feed stays where it was");
        } else {
            assert_eq!(top(&after), top(&before), "{kind}: the height stays");
        }
        // The sentence: the change in centimetres at the right places.
        let (parts, place) = match kind {
            Kind::Dipole => (2.0, "off each end of the wire"),
            Kind::InvertedV => (1.0, "off the end of each leg"),
            Kind::Vertical => (1.0, "off the upright and each radial"),
            Kind::EndFed => (1.0, "off the far end of the long wire"),
            Kind::DeltaLoop => (3.0, "off each side of the loop"),
        };
        let whole = |w: &Ends| match kind {
            Kind::DeltaLoop => w.iter().map(length).sum(),
            Kind::EndFed => w[1].1[0],
            _ => length(&w[0]),
        };
        let (old, new): (f64, f64) = (whole(&before), whole(&after));
        let cm = (old - new) / parts * 100.0;
        for part in [
            format!("Cut {cm:.1} cm {place}"),
            format!("{new:.2} m instead of {old:.2} m"),
            "at 13.800 MHz".into(),
        ] {
            assert!(line.contains(&part), "{part}: {line}");
        }
    }
}

/// [`points`] on the antenna's side of its transformer.
fn points_through(state: &AppState, dip: f64) -> Vec<SweepPoint> {
    let n = f64::from(state.sweep_transformer.ratio());
    let mut pts = points(dip);
    for p in &mut pts {
        p.z_re *= n;
        p.z_im *= n;
    }
    pts
}

#[test]
fn a_lower_frequency_needs_more_wire() {
    let mut state = build(Kind::Dipole, "20 m", "10");
    assert_eq!(state.trim_wanted, "14.175", "the middle of the band");
    sweep_with(&mut state, &points(14.33));
    let (line, can) = state.model_trim_text();
    assert!(can && line.contains("Add ") && line.contains(" to each end"));
    let old = length(&wires(&state)[0]);
    state.apply(&Message::TrimApply);
    assert!((length(&wires(&state)[0]) / old - 14.33 / 14.175).abs() < 3e-5);
}

/// Apply belongs to one sweep: what it has used up it cannot use again.
#[test]
fn apply_works_once_for_a_sweep_and_can_be_undone() {
    let mut state = build(Kind::Dipole, "20 m", "10");
    state.apply(&Message::SweepStartChanged("13.5".into()));
    state.apply(&Message::SweepTransformerSelected(Transformer::To4));
    state.apply(&Message::SweepTransformerSelected(Transformer::None));
    let built = state.editor.doc.to_deck_string();
    sweep_with(&mut state, &points(14.33));
    let radius = |s: &AppState| s.viewport.fit_bounds.expect("drawn").1;
    let drawn = radius(&state);
    state.apply(&Message::TrimApply);
    assert!(radius(&state) > drawn, "the picture shows the longer wire");
    assert!(state.sweep_points().is_empty(), "the old curve is gone");
    let once = state.editor.doc.to_deck_string();
    assert_ne!(once, built);
    assert_eq!(
        state.model_dip(),
        None,
        "the old sweep is not this antenna's"
    );
    assert!(!state.model_trim_text().1);
    state.apply(&Message::TrimApply);
    assert_eq!(state.editor.doc.to_deck_string(), once);
    assert_eq!(state.sweep_start, "13.5", "the range stays");
    assert_eq!(state.trim_wanted, "14.175", "and the wanted frequency");
    assert!(state.editor.doc.dirty && state.editor.history.can_undo());
    // A second round starts from the first one's length.
    let first = state.built_antenna().expect("trimmed").trim;
    sweep_with(&mut state, &points(14.2));
    state.apply(&Message::TrimApply);
    let second = state.built_antenna().expect("trimmed").trim;
    assert!((second - first * 14.2 / 14.175).abs() < 1e-12);
    // Undo finds the antenna of before, redo the trimmed one.
    state.apply(&Message::EditUndo);
    state.apply(&Message::EditUndo);
    assert_eq!(state.editor.doc.to_deck_string(), built);
    assert!(!state.editor.doc.dirty, "as built");
    assert_eq!(state.built_antenna().map(|c| c.trim), Some(1.0));
    state.apply(&Message::EditRedo);
    assert_eq!(state.built_antenna().map(|c| c.trim), Some(first));
}

/// An antenna with a file keeps the file, and its old results are not taken for
/// the trimmed one's.
#[test]
fn a_saved_antenna_is_trimmed_in_place() {
    const PATH: &str = "/nonexistent/fnec-trim.nec";
    let mut state = build(Kind::Dipole, "20 m", "10");
    state.apply(&Message::BrowseSaveDeck);
    let run = state.current_edit_save_run().expect("armed");
    state.apply(&Message::DeckSaved(run, Ok(PATH.into())));
    sweep_with(&mut state, &points(14.33));
    assert!(state.model_trim_text().1, "the file is this antenna");
    state.apply(&Message::TrimApply);
    assert_eq!(state.save_target(), Some(PATH));
    assert!(state.editor.doc.dirty);
    assert!(
        matches!(state.sweep_phase, SweepPhase::Done(_)),
        "the file's"
    );
    assert!(!state.model_trim_text().1, "but not this antenna's");
    // Swept again without a save, the file is still the old antenna.
    sweep_with(&mut state, &points(14.33));
    assert!(!state.model_trim_text().1);
    // With a vars file the runs may solve something else than the editor shows.
    let mut state = build(Kind::Dipole, "20 m", "10");
    state.apply(&Message::BrowseSaveDeck);
    let run = state.current_edit_save_run().expect("armed");
    state.apply(&Message::DeckSaved(run, Ok(PATH.into())));
    state.apply(&Message::VarsPathChanged("/nonexistent/vars.toml".into()));
    sweep_with(&mut state, &points(14.33));
    assert!(!state.model_trim_text().1);
    // Another file is not this antenna either, saved or not.
    let mut state = build(Kind::Dipole, "20 m", "10");
    state.apply(&Message::DeckPathChanged("/nonexistent/other.nec".into()));
    sweep_with(&mut state, &points(14.33));
    assert!(!state.model_trim_text().1);
}

/// What the model's line must not outlive.
#[test]
fn the_models_line_goes_with_its_sweep() {
    type Change = fn(&mut AppState);
    let changes: [(&str, Change); 5] = [
        ("an edit", |s| {
            s.apply(&Message::EditWireField {
                row: 0,
                field: WireField::Radius,
                value: "0.002".into(),
            });
        }),
        ("another solver", |s| {
            s.apply(&Message::SolverSelected(SolverKind::Mpie));
        }),
        ("another antenna", |s| s.apply(&Message::NewDeck)),
        ("a running sweep", |s| s.apply(&Message::RunSweep)),
        ("a transformer that moves the lowest point out", |s| {
            s.apply(&Message::SweepTransformerSelected(Transformer::To49));
        }),
    ];
    for (name, change) in changes {
        let mut state = build(Kind::Dipole, "20 m", "10");
        // Highest resistance at the end, so that 49:1 likes the end best.
        let mut pts = points(14.33);
        pts[10].z_re = 300.0;
        sweep_with(&mut state, &pts);
        assert_eq!(state.model_dip(), Some(pts[5].freq_mhz), "{name}");
        change(&mut state);
        assert!(!state.model_trim_text().1, "{name}");
    }
    // A sweep that failed on its way is no result.
    let mut state = build(Kind::Dipole, "20 m", "10");
    state.apply(&Message::RunSweep);
    let run = state.current_sweep_run().expect("armed");
    for p in points(14.33) {
        state.apply(&Message::SweepPointComputed(run, p));
    }
    assert_eq!(state.model_dip(), None, "still running");
    state.apply(&Message::SweepComplete(run, Err("stopped".into())));
    assert_eq!(state.model_dip(), None);
}

/// The form is another antenna until Build.
#[test]
fn a_choice_without_build_leaves_the_trim_alone() {
    let mut state = build(Kind::Dipole, "20 m", "10");
    sweep_with(&mut state, &points(14.33));
    let line = state.model_trim_text();
    state.apply(&Message::StarterBandSelected(Band::from_label("40 m")));
    state.apply(&Message::StarterKindSelected(Kind::EndFed));
    assert_eq!(state.model_trim_text(), line);
    assert!(line.1);
}

/// The user's own antenna: its own field, its own words, and no Apply.
#[test]
fn a_measured_frequency_is_answered_for_the_real_antenna() {
    let mut state = build(Kind::Dipole, "20 m", "10");
    assert_eq!(state.measured_trim_text(), "");
    state.apply(&Message::TrimMeasuredChanged("13,95".into()));
    // No sweep is needed, and the model offers nothing.
    let line = state.measured_trim_text();
    let cm = length(&wires(&state)[0]) * (1.0 - 13.95 / 14.175) / 2.0 * 100.0;
    assert!(
        line.contains(&format!("Cut {cm:.1} cm off each end")),
        "{line}"
    );
    assert!(line.contains("(1.6 % of its length)") && line.contains("a little less"));
    assert!(!line.contains("instead of"), "its real length is not known");
    assert!(!state.model_trim_text().1);
    // A sweep does not touch it, nor it the model's line.
    sweep_with(&mut state, &points(14.33));
    assert_eq!(state.measured_trim_text(), line);
    assert!(state.model_trim_text().0.contains("14.330"));
    state.apply(&Message::TrimMeasuredChanged("14.3".into()));
    let line = state.measured_trim_text();
    assert!(
        line.contains("Add ") && !line.contains("a little less"),
        "{line}"
    );
    state.apply(&Message::TrimMeasuredChanged("14.175".into()));
    assert!(state.measured_trim_text().contains("already"));
    state.apply(&Message::TrimMeasuredChanged("x".into()));
    assert!(state.measured_trim_text().contains("in MHz"));
    // A new antenna is not the one that was measured.
    state.apply(&Message::NewDeck);
    assert_eq!(state.measured_trim_text(), "");
}

#[test]
fn a_trim_that_is_too_far_or_too_low_is_refused_in_words() {
    assert!(factor(14.0, 12.72).is_err() && factor(14.0, 12.74).is_ok());
    assert!(factor(14.0, 15.57).is_err() && factor(14.0, 15.54).is_ok());
    assert_eq!(factor(14.0, 14.005), Ok(None));
    assert!(matches!(factor(14.0, 14.01), Ok(Some(f)) if f < 1.0));
    assert_eq!(parse_mhz(" 14,1 "), Some(14.1));
    for bad in ["", "x", "0", "-3", "inf", "NaN"] {
        assert_eq!(parse_mhz(bad), None, "{bad}");
    }

    let mut state = build(Kind::Dipole, "20 m", "10");
    sweep_with(&mut state, &points(14.33));
    for (typed, says) in [("7.1", "too far"), ("", "in MHz"), ("14.33", "as wanted")] {
        state.apply(&Message::TrimWantedChanged(typed.into()));
        let (line, can) = state.model_trim_text();
        assert!(!can && line.contains(says), "{typed}: {line}");
        let held = state.editor.doc.to_deck_string();
        state.apply(&Message::TrimApply);
        assert_eq!(state.editor.doc.to_deck_string(), held);
    }
    // Two steps of 7 % are more than a tenth together.
    for (can, _) in [(true, 1), (false, 2)] {
        sweep_with(&mut state, &points(14.33));
        state.apply(&Message::TrimWantedChanged("13.4".into()));
        let (line, offered) = state.model_trim_text();
        assert_eq!(offered, can, "{line}");
        assert!(can || line.contains("more than a tenth"), "{line}");
        state.apply(&Message::TrimApply);
    }
    // Longer legs under the same top: the ends come too low.
    let mut state = build(Kind::InvertedV, "20 m", "4.08");
    sweep_with(&mut state, &points(14.33));
    let (line, can) = state.model_trim_text();
    assert!(
        !can && line.contains("needs a height of at least"),
        "{line}"
    );
}

#[test]
fn the_lowest_point_counts_only_inside_the_sweep() {
    let pts = points(14.1);
    assert_eq!(lowest(&pts, Transformer::None), Some(pts[5].freq_mhz));
    assert_eq!(lowest(&pts[5..], Transformer::None), None);
    assert_eq!(lowest(&pts[..6], Transformer::None), None);
    assert_eq!(lowest(&[], Transformer::None), None);
    let mut state = build(Kind::Dipole, "20 m", "10");
    sweep_with(&mut state, &pts[5..]);
    assert!(state.model_trim_text().0.contains("Wider"));
}

/// Only the form's own antennas have the line: nothing is known about others.
#[test]
fn a_loaded_deck_gets_no_advice() {
    let mut state = build(Kind::Dipole, "20 m", "10");
    // The same text, but from a file: only what was built here is known.
    let deck = state
        .built_antenna()
        .expect("built")
        .build()
        .expect("builds")
        .deck;
    state.apply(&Message::DeckPathChanged("/nonexistent/a.nec".into()));
    state.apply(&Message::EditDeckLoad);
    let run = state.current_edit_load_run().expect("armed");
    let doc = load_model_doc_str(&deck).expect("parses");
    state.apply(&Message::EditDeckLoaded(run, Ok(doc)));
    assert_eq!(state.built_antenna(), None);
    sweep_with(&mut state, &points(14.33));
    assert!(!state.model_trim_text().1);
}

#[test]
fn the_sweep_tab_shows_both_lines() {
    let main = include_str!("../src/main.rs");
    for part in [
        // Under the chart, and where the chart will be.
        "            self.trim_rows(),\n            sweep_result_table(self)",
        "_ => self.trim_rows(),",
        "if self.state.built_antenna().is_none() {",
        "on_press_maybe(can_apply.then_some(Message::TrimApply))",
        "field(&self.state.trim_wanted, Message::TrimWantedChanged)",
        "Message::TrimMeasuredChanged",
        "text(model).size(13)",
        "let measured = self.state.measured_trim_text();",
        "text(measured).size(13)",
        "without the trim of the antenna below",
    ] {
        assert!(main.contains(part), "{part}");
    }
    assert!(work(&Choice::default(), 1.01).starts_with("Add 5.1 cm"));
}
