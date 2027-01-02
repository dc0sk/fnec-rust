// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! GUI-CHK-013: an antenna without a file is solved from the editor, and results
//! never stay beside an antenna they do not belong to.

use nec_gui::app_state::{
    AppState, CurrentsPhase, DeckSource, Message, PatternPhase, SolvePhase, SweepPhase,
};
use nec_gui::model_doc::{ControlKind, WireField};
use nec_gui::radio_swr::swr_at_radio;
use nec_gui::solve::{read_source, solve_deck_str, sweep_deck_str};
use nec_gui::solve::{SolveResult, SolverKind, SweepPoint};

const PATH_P: &str = "/nonexistent/fnec-no-file-P.nec";

fn built() -> AppState {
    let mut state = AppState::default();
    state.apply(&Message::NewDeck);
    state
}

fn editor_text(state: &AppState) -> String {
    state.editor.doc.to_deck_string().expect("renders")
}

fn radius(state: &mut AppState, value: &str) {
    state.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Radius,
        value: value.into(),
    });
}

/// One result of every kind on screen, and a sweep's caveats.
fn finish_all(state: &mut AppState) {
    state.phase = SolvePhase::Done(SolveResult::default());
    state.sweep_phase = SweepPhase::Done(vec![SweepPoint::default()]);
    state.sweep_caveats = vec!["about it".into()];
    state.pattern_phase = PatternPhase::Done(vec![]);
    state.currents_phase = CurrentsPhase::Done(vec![]);
    state.deck_warnings = vec!["about it".into()];
}

fn nothing_shown(state: &AppState) -> bool {
    let gone = [
        state.phase == SolvePhase::Idle,
        state.sweep_phase == SweepPhase::Idle,
        state.sweep_caveats.is_empty(),
        state.pattern_phase == PatternPhase::Idle,
        state.currents_phase == CurrentsPhase::Idle,
        state.deck_warnings.is_empty(),
    ];
    assert!(
        gone.iter().all(|g| *g) || gone.iter().all(|g| !*g),
        "all or none: {gone:?}"
    );
    gone[0]
}

#[test]
fn the_buttons_solve_the_editors_antenna_when_there_is_no_file() {
    let mut state = AppState::default();
    assert!(!state.has_deck() && !state.can_sweep());
    assert_eq!(state.deck_source(), None);
    assert!(read_source(None).is_err());

    state.apply(&Message::NewDeck);
    assert!(state.can_solve() && state.can_sweep());
    assert!(state.can_run_pattern() && state.can_run_currents());
    assert_eq!(state.file_notice(), None);
    assert_eq!(read_source(state.deck_source()), Ok(editor_text(&state)));
    // The edited antenna, not the one that was built.
    radius(&mut state, "0.002");
    let text = read_source(state.deck_source()).expect("text");
    assert!(text.contains("0.002") && text == editor_text(&state));

    // A blank box is an empty one.
    state.apply(&Message::DeckPathChanged("  ".into()));
    assert!(matches!(state.deck_source(), Some(DeckSource::Editor(_))));
    // A named file wins, with its vars, and the note says so.
    state.apply(&Message::VarsPathChanged("v.toml".into()));
    let n = state.file_notice().expect("the vars file is ignored");
    assert!(n.contains("vars file is not used"), "{n}");
    state.apply(&Message::DeckPathChanged(PATH_P.into()));
    assert_eq!(
        state.deck_source(),
        Some(DeckSource::File {
            path: PATH_P.into(),
            vars: Some("v.toml".into())
        })
    );
    let n = state.file_notice().expect("another file");
    assert!(n.contains(PATH_P) && n.contains("new antenna"), "{n}");
}

/// A document of a file whose box was emptied is not solved behind its back.
#[test]
fn a_document_of_a_file_is_not_solved_without_its_name() {
    let mut state = built();
    save(&mut state, PATH_P);
    state.apply(&Message::DeckPathChanged(String::new()));
    assert_eq!(state.deck_source(), None);
    assert!(!state.can_sweep());
    assert!(state.file_notice().expect("a note").contains(PATH_P));
}

fn save(state: &mut AppState, path: &str) {
    state.apply(&Message::BrowseSaveDeck);
    let run = state.current_edit_save_run().expect("save armed");
    state.apply(&Message::DeckSaved(run, Ok(path.into())));
}

#[test]
fn an_edit_drops_the_results_of_the_antenna_before_it() {
    type Change = fn(&mut AppState);
    let changes: [(&str, Change); 5] = [
        ("a wire", |s| radius(s, "0.002")),
        ("half typed", |s| radius(s, "0.")),
        ("a card", |s| {
            s.apply(&Message::EditAddControl(ControlKind::Ld));
        }),
        ("undo", |s| s.apply(&Message::EditUndo)),
        ("redo", |s| {
            s.apply(&Message::EditUndo);
            finish_all(s);
            s.apply(&Message::EditRedo);
        }),
    ];
    for (name, change) in changes {
        let mut state = built();
        radius(&mut state, "0.003");
        finish_all(&mut state);
        assert!(!nothing_shown(&state), "setup");
        change(&mut state);
        assert!(nothing_shown(&state), "{name}");
    }
}

/// The same value typed again is the same antenna.
#[test]
fn an_edit_that_changes_nothing_keeps_the_results() {
    let mut state = built();
    radius(&mut state, "0.002");
    finish_all(&mut state);
    radius(&mut state, "0.0020");
    assert!(!nothing_shown(&state));
}

/// A sweep on its way lands nowhere once the antenna or the source has changed.
#[test]
fn a_running_sweep_is_dropped_with_its_antenna() {
    type Change = fn(&mut AppState);
    let changes: [(&str, Change); 3] = [
        ("edit", |s| radius(s, "0.002")),
        ("a path typed", |s| {
            s.apply(&Message::DeckPathChanged(PATH_P.into()));
        }),
        ("another antenna", |s| s.apply(&Message::NewDeck)),
    ];
    for (name, change) in changes {
        let mut state = built();
        state.apply(&Message::RunSweep);
        let run = state.current_sweep_run().expect("armed");
        let warn = state.current_deck_warnings_run().expect("armed");
        let point = Message::SweepPointComputed(run, SweepPoint::default());
        state.apply(&point);
        assert!(matches!(state.sweep_phase, SweepPhase::Streaming(..)));
        change(&mut state);
        for late in [
            point,
            Message::SweepStreamDone(run),
            Message::DeckWarnings(warn, vec!["late".into()]),
        ] {
            state.apply(&late);
            assert_eq!(state.sweep_phase, SweepPhase::Idle, "{name}: {late:?}");
            assert!(state.deck_warnings.is_empty(), "{name}: {late:?}");
        }
    }
}

#[test]
fn a_path_that_changes_which_antenna_is_solved_drops_the_results() {
    let mut state = built();
    finish_all(&mut state);
    state.apply(&Message::DeckPathChanged(PATH_P.into()));
    assert!(nothing_shown(&state), "from the editor to a file");
    finish_all(&mut state);
    state.apply(&Message::DeckPathChanged(String::new()));
    assert!(nothing_shown(&state), "and back");
}

/// Saved, the antenna is the same one, so its results stay. From then on the
/// buttons read the file: an edit leaves its results and the note says that the
/// edit is not in them.
#[test]
fn a_save_keeps_the_results_and_says_what_is_read_from_then_on() {
    let mut state = built();
    state.apply(&Message::RunSweep);
    let run = state.current_sweep_run().expect("armed");
    save(&mut state, PATH_P);
    let point = Message::SweepPointComputed(run, SweepPoint::default());
    state.apply(&point);
    assert!(matches!(state.sweep_phase, SweepPhase::Streaming(..)));
    let said = state.editor.save_status.clone();
    assert!(
        said.contains(PATH_P) && said.contains("save again"),
        "{said}"
    );
    assert!(matches!(state.deck_source(), Some(DeckSource::File { .. })));
    finish_all(&mut state);
    radius(&mut state, "0.002");
    assert!(!nothing_shown(&state), "the file's results");
    let n = state.file_notice().expect("unsaved");
    assert!(n.contains("as last saved"), "{n}");
    // The second save is an ordinary one.
    state.apply(&Message::SaveDeck);
    let run = state.current_edit_save_run().expect("armed");
    state.apply(&Message::DeckSaved(run, Ok(PATH_P.into())));
    assert!(!state.editor.save_status.contains("save again"));
    // And a new antenna is without a file again.
    state.apply(&Message::NewDeck);
    assert!(matches!(state.deck_source(), Some(DeckSource::Editor(_))));
    assert!(state.can_sweep());
}

/// The run starts and fails with the reason, on every button.
#[test]
fn an_antenna_that_does_not_render_fails_with_the_reason() {
    let mut state = built();
    radius(&mut state, "thick");
    let why = state.editor.error.clone().expect("the editor says it too");
    assert!(state.can_sweep());
    assert_eq!(read_source(state.deck_source()), Err(why));
}

/// Solve and Apply + Solve read the same text; and from Build to the dip there is
/// nothing to type and nothing to save.
#[test]
fn a_new_antenna_sweeps_to_its_dip() {
    let mut state = built();
    let text = read_source(state.deck_source()).expect("text");
    assert_eq!(text, editor_text(&state));
    solve_deck_str(&text, state.solver).expect("solves");
    state.apply(&Message::SweepStepChanged("0.05".into()));
    let (start, end, step) = state.sweep_params().expect("the band");
    let points = sweep_deck_str(&text, start, end, step, SolverKind::Hallen).expect("sweeps");
    assert_eq!(points.len(), 8);
    let best = points
        .iter()
        .map(|p| swr_at_radio(p.z_re, p.z_im, state.sweep_transformer))
        .fold(f64::INFINITY, f64::min);
    assert!(best < 2.0, "{best}");
}

/// Every run of the window asks `deck_source`: the paths are read by hand only
/// for loading a file into the editor.
#[test]
fn the_window_reads_the_deck_through_one_place() {
    let main = include_str!("../src/main.rs");
    for (what, times) in [
        ("self.state.deck_path.clone()", 1),
        ("self.state.vars_path.clone()", 1),
        ("let source = self.state.deck_source();", 8),
        ("load_model_doc_path(&path, vars.as_deref())", 1),
        ("if !self.state.has_deck() {", 3),
        ("self.state.deck_path.is_empty()", 1),
    ] {
        assert_eq!(main.matches(what).count(), times, "{what}");
    }
}

/// A file's vars reach the run.
#[test]
fn a_file_is_read_with_its_vars() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("no-file-vars-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch");
    let (deck, vars) = (dir.join("a.nec"), dir.join("v.toml"));
    std::fs::write(&deck, "CE\nGW 1 11 0 0 -$HALF 0 0 $HALF 0.001\nGE 0\nEN\n").expect("deck");
    std::fs::write(&vars, "HALF = \"5.125\"\n").expect("vars");
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged(deck.display().to_string()));
    let without = read_source(state.deck_source());
    state.apply(&Message::VarsPathChanged(vars.display().to_string()));
    let with = read_source(state.deck_source());
    std::fs::remove_dir_all(&dir).expect("remove scratch");
    assert!(without.expect("text").contains("$HALF"));
    let with = with.expect("text");
    assert!(with.contains("-5.125") && !with.contains('$'), "{with}");
}
