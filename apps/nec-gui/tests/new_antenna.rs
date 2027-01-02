// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// "New antenna": starting a design without a deck file, and the question asked
// before the editor's unsaved changes are lost.

use nec_gui::app_state::{
    persists_to_session, ActiveTab, AppState, CurrentsPhase, DiscardFor, Message, PatternPhase,
    SolvePhase, SweepPhase, STARTER_DECK,
};
use nec_gui::mesh::{GeometryCurrents, PatternGrid, PatternSolve, SceneGeometry};
use nec_gui::model_doc::{ControlKind, WireField};
use nec_gui::solve::{
    load_geometry_str, load_model_doc_str, solve_deck_str, sweep_deck_str, SolveResult, SolverKind,
    SweepPoint,
};

const DECK_A: &str = "\
CM deck A
CE
GW 1 11 0 0 -4.0 0 0 4.0 0.002
GE 0
EX 0 1 6 0 1
FR 0 1 0 0 21.0 0
EN
";
/// 51 segments and 4 more: the view draws the solved mesh, which divides the end
/// segment of each free wire end in three.
const STARTER_STATUS: &str = "67 wire segments";
const PATH_A: &str = "/tmp/fnec-new-antenna-A.nec";
const PATH_B: &str = "/tmp/fnec-new-antenna-B.nec";
const PATH_C: &str = "/tmp/fnec-new-antenna-C.nec";

fn load_a(state: &mut AppState) {
    state.apply(&Message::DeckPathChanged(PATH_A.into()));
    state.apply(&Message::EditDeckLoad);
    let run = state.current_edit_load_run().expect("load armed");
    state.apply(&Message::EditDeckLoaded(
        run,
        Ok(load_model_doc_str(DECK_A).expect("deck A")),
    ));
}

fn with_a() -> AppState {
    let mut state = AppState::default();
    load_a(&mut state);
    state
}

fn edit(state: &mut AppState) {
    state.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Radius,
        value: "0.005".into(),
    });
    assert!(state.editor.doc.dirty, "setup: the edit is unsaved");
}

fn save_as(state: &mut AppState, path: &str) {
    state.apply(&Message::BrowseSaveDeck);
    let run = state.current_edit_save_run().expect("save armed");
    state.apply(&Message::DeckSaved(run, Ok(path.into())));
}

fn text_of(state: &AppState) -> String {
    state.editor.doc.to_deck_string().expect("valid document")
}

fn starter_text() -> String {
    load_model_doc_str(STARTER_DECK)
        .expect("starter")
        .to_deck_string()
        .expect("starter renders")
}

fn geometry() -> SceneGeometry {
    load_geometry_str(DECK_A).expect("deck A's geometry")
}

/// The starter is the corpus dipole, 10 m up: same wire length, radius, segments,
/// feed and frequency, and the value the corpus holds for it.
#[test]
fn the_starter_is_the_corpus_dipole_raised_above_the_ground() {
    let corpus = include_str!("../../../corpus/dipole-freesp-51seg.nec");
    let starter = load_model_doc_str(STARTER_DECK).expect("starter");
    let deck = load_model_doc_str(corpus).expect("corpus deck");
    assert_eq!((starter.wire_count(), deck.wire_count()), (1, 1));
    let (s, c) = (
        starter.wires[0].to_card().expect("starter wire"),
        deck.wires[0].to_card().expect("corpus wire"),
    );
    assert_eq!((s.tag, s.segments, s.radius), (c.tag, c.segments, c.radius));
    for k in 0..3 {
        let lift = if k == 2 { 10.0 } else { 0.0 };
        assert!((s.start[k] - c.start[k] - lift).abs() < 1e-9, "start {k}");
        assert!((s.end[k] - c.end[k] - lift).abs() < 1e-9, "end {k}");
    }

    let refs: serde_json::Value =
        serde_json::from_str(include_str!("../../../corpus/reference-results.json"))
            .expect("reference-results.json parses");
    let z = &refs["cases"]["dipole-freesp-51seg"]["feedpoint_impedance"];
    let (re, im) = (
        z["real_ohm"].as_f64().expect("real_ohm"),
        z["imag_ohm"].as_f64().expect("imag_ohm"),
    );
    let r = solve_deck_str(&starter_text(), SolverKind::Hallen).expect("the starter solves");
    assert!(
        (r.z_re - re).abs() < 0.01 && (r.z_im - im).abs() < 0.01,
        "corpus {re} + j{im}, starter {} + j{}",
        r.z_re,
        r.z_im
    );
}

/// "+ Ground" on the untouched starter gives a deck that solves; the corpus
/// dipole's lower half would lie below the ground.
#[test]
fn the_starter_takes_a_ground() {
    let mut state = AppState::default();
    state.apply(&Message::NewDeck);
    state.apply(&Message::EditAddControl(ControlKind::Gn));
    let text = text_of(&state);
    assert!(text.contains("GN"), "{text}");
    solve_deck_str(&text, SolverKind::Hallen).expect("the starter over ground solves");
}

#[test]
fn new_from_an_empty_window_opens_the_starter_without_a_file() {
    let mut state = AppState::default();
    state.apply(&Message::NewDeck);
    assert!(state.editor.loaded);
    assert_eq!(state.active_tab, ActiveTab::Editor);
    assert_eq!(text_of(&state), starter_text());
    assert!(!state.editor.doc.dirty, "nothing of the user's is in it");
    assert_eq!(state.save_target(), None);
    assert!(state.viewport.scene.is_some(), "the preview is drawn");
    assert_eq!(state.viewport.status, STARTER_STATUS);

    state.apply(&Message::SaveDeck);
    assert!(
        state.current_edit_save_run().is_none(),
        "no file to save to"
    );
    assert!(state.editor.save_status.contains("Save as"));
}

/// Nothing of the old antenna stays: paths, results, caveats, undo history, the
/// 3-D status line, or a template's ban on saving.
#[test]
fn new_leaves_nothing_of_the_old_antenna() {
    let mut state = AppState::default();
    state.apply(&Message::VarsPathChanged("/tmp/fnec-vars.toml".into()));
    load_a(&mut state);
    assert!(state.editor.from_template, "setup: loaded with vars");
    edit(&mut state);
    save_as(&mut state, PATH_B);
    assert!(state.editor.history.can_undo(), "setup: an undo step");
    state.phase = SolvePhase::Done(SolveResult::default());
    state.sweep_phase = SweepPhase::Done(vec![SweepPoint::default()]);
    state.sweep_caveats = vec!["old".into()];
    state.pattern_phase = PatternPhase::Done(vec![]);
    state.currents_phase = CurrentsPhase::Done(vec![]);
    state.deck_warnings = vec!["old".into()];
    state.deck_warnings_range = Some((1.0, 2.0));
    state.path_notice = Some("old".into());
    state.viewport.status = "14.200 MHz | old".into();
    state.sweep_start = "7.0".into();

    state.apply(&Message::NewDeck);
    assert_eq!(text_of(&state), starter_text());
    assert_eq!(
        (state.deck_path.as_str(), state.vars_path.as_str()),
        ("", "")
    );
    assert!(!state.can_solve() && !state.can_sweep());
    assert!(!state.can_run_pattern() && !state.can_run_currents());
    assert_eq!(state.phase, SolvePhase::Idle);
    assert_eq!(state.sweep_phase, SweepPhase::Idle);
    assert!(state.sweep_caveats.is_empty());
    assert_eq!(state.pattern_phase, PatternPhase::Idle);
    assert_eq!(state.currents_phase, CurrentsPhase::Idle);
    assert!(state.deck_warnings.is_empty());
    assert_eq!(state.deck_warnings_range, None);
    assert_eq!(state.path_notice, None);
    assert!(!state.editor.history.can_undo());
    assert!(!state.editor.from_template);
    assert_eq!(state.viewport.status, STARTER_STATUS);
    assert_eq!(state.sweep_start, "7.0", "the sweep range is the user's");
}

/// Every pipeline's completion, success and failure, launched for the old antenna
/// and delivered after New, changes nothing. Each is first shown to be accepted
/// without New, so a message that would be dropped anyway cannot pass here.
#[test]
fn a_result_launched_before_new_changes_nothing_after_it() {
    let pattern = || PatternSolve {
        geometry: geometry(),
        grid: PatternGrid {
            n_theta: 2,
            n_phi: 2,
            gains_dbi: vec![0.0; 4],
        },
        freq_mhz: 21.0,
    };
    let currents = || GeometryCurrents {
        geometry: geometry(),
        currents_ma: vec![1.0; 11],
        freq_mhz: 21.0,
    };
    type Late = Box<dyn Fn(&AppState) -> Message>;
    let cases: Vec<(&str, Message, Late)> = vec![
        (
            "solve",
            Message::Solve,
            Box::new(|s| {
                Message::SolveComplete(s.current_solve_run().unwrap(), Ok(SolveResult::default()))
            }),
        ),
        (
            "solve failed",
            Message::Solve,
            Box::new(|s| {
                Message::SolveComplete(s.current_solve_run().unwrap(), Err("late".into()))
            }),
        ),
        (
            "apply + solve",
            Message::EditApplySolve,
            Box::new(|s| {
                Message::SolveComplete(s.current_solve_run().unwrap(), Ok(SolveResult::default()))
            }),
        ),
        (
            "caveats",
            Message::Solve,
            Box::new(|s| {
                Message::DeckWarnings(s.current_deck_warnings_run().unwrap(), vec!["late".into()])
            }),
        ),
        (
            "sweep",
            Message::RunSweep,
            Box::new(|s| {
                Message::SweepComplete(
                    s.current_sweep_run().unwrap(),
                    Ok(vec![SweepPoint::default()]),
                )
            }),
        ),
        (
            "sweep failed",
            Message::RunSweep,
            Box::new(|s| {
                Message::SweepComplete(s.current_sweep_run().unwrap(), Err("late".into()))
            }),
        ),
        (
            "sweep point",
            Message::RunSweep,
            Box::new(|s| {
                Message::SweepPointComputed(s.current_sweep_run().unwrap(), SweepPoint::default())
            }),
        ),
        (
            "sweep caveats",
            Message::RunSweep,
            Box::new(|s| {
                Message::SweepCaveats(s.current_sweep_run().unwrap(), vec!["late".into()])
            }),
        ),
        (
            "pattern",
            Message::RunPattern,
            Box::new(|s| Message::PatternComplete(s.current_pattern_run().unwrap(), Ok(vec![]))),
        ),
        (
            "pattern failed",
            Message::RunPattern,
            Box::new(|s| {
                Message::PatternComplete(s.current_pattern_run().unwrap(), Err("late".into()))
            }),
        ),
        (
            "currents",
            Message::RunCurrents,
            Box::new(|s| Message::CurrentsComplete(s.current_currents_run().unwrap(), Ok(vec![]))),
        ),
        (
            "currents failed",
            Message::RunCurrents,
            Box::new(|s| {
                Message::CurrentsComplete(s.current_currents_run().unwrap(), Err("late".into()))
            }),
        ),
        (
            "3-D geometry",
            Message::LoadGeometry,
            Box::new(|s| {
                Message::GeometryLoaded(s.current_geometry_run().unwrap(), Ok(geometry()))
            }),
        ),
        (
            "3-D geometry failed",
            Message::LoadGeometry,
            Box::new(|s| {
                Message::GeometryLoaded(s.current_geometry_run().unwrap(), Err("late".into()))
            }),
        ),
        (
            "3-D currents",
            Message::LoadCurrents,
            Box::new(move |s| {
                Message::CurrentsSolved(s.current_viewport_currents_run().unwrap(), Ok(currents()))
            }),
        ),
        (
            "3-D currents failed",
            Message::LoadCurrents,
            Box::new(|s| {
                Message::CurrentsSolved(
                    s.current_viewport_currents_run().unwrap(),
                    Err("late".into()),
                )
            }),
        ),
        (
            "3-D pattern",
            Message::LoadPattern3d,
            Box::new(move |s| {
                Message::Pattern3dComplete(s.current_viewport_pattern_run().unwrap(), Ok(pattern()))
            }),
        ),
        (
            "3-D pattern failed",
            Message::LoadPattern3d,
            Box::new(|s| {
                Message::Pattern3dComplete(
                    s.current_viewport_pattern_run().unwrap(),
                    Err("late".into()),
                )
            }),
        ),
        (
            "load",
            Message::EditDeckLoad,
            Box::new(|s| {
                Message::EditDeckLoaded(
                    s.current_edit_load_run().unwrap(),
                    Ok(load_model_doc_str(DECK_A).unwrap()),
                )
            }),
        ),
        (
            "load failed",
            Message::EditDeckLoad,
            Box::new(|s| {
                Message::EditDeckLoaded(s.current_edit_load_run().unwrap(), Err("late".into()))
            }),
        ),
        (
            "save",
            Message::SaveDeck,
            Box::new(|s| Message::DeckSaved(s.current_edit_save_run().unwrap(), Ok(PATH_A.into()))),
        ),
        (
            "save as failed",
            Message::BrowseSaveDeck,
            Box::new(|s| {
                Message::DeckSaved(s.current_edit_save_run().unwrap(), Err("late".into()))
            }),
        ),
    ];
    for (name, launch, late) in cases {
        let mut control = with_a();
        control.apply(&launch);
        let msg = late(&control);
        let before = format!("{control:?}");
        control.apply(&msg);
        assert_ne!(
            before,
            format!("{control:?}"),
            "{name}: accepted without New"
        );

        let mut state = with_a();
        state.apply(&launch);
        let msg = late(&state);
        state.apply(&Message::NewDeck);
        let fresh = format!("{state:?}");
        state.apply(&msg);
        assert!(fresh == format!("{state:?}"), "{name}: arrived after New");
    }

    // The stream's end is accepted only once a point has arrived.
    let mut state = with_a();
    state.apply(&Message::RunSweep);
    let run = state.current_sweep_run().unwrap();
    state.apply(&Message::SweepPointComputed(run, SweepPoint::default()));
    let mut control = with_a();
    control.apply(&Message::RunSweep);
    let own = control.current_sweep_run().unwrap();
    control.apply(&Message::SweepPointComputed(own, SweepPoint::default()));
    control.apply(&Message::SweepStreamDone(own));
    assert!(
        matches!(control.sweep_phase, SweepPhase::Done(_)),
        "accepted without New"
    );
    state.apply(&Message::NewDeck);
    let fresh = format!("{state:?}");
    state.apply(&Message::SweepStreamDone(run));
    assert!(
        fresh == format!("{state:?}"),
        "sweep end: arrived after New"
    );
}

/// Unsaved changes are lost only by the answer to the question, however often the
/// button is pressed, for New and for a load alike.
#[test]
fn unsaved_changes_go_only_after_the_question() {
    for (press, what) in [
        (Message::NewDeck, DiscardFor::New),
        (Message::EditDeckLoad, DiscardFor::Load),
    ] {
        let mut state = with_a();
        edit(&mut state);
        let mine = text_of(&state);
        for _ in 0..2 {
            state.apply(&press);
            assert_eq!(state.editor.pending_discard, Some(what));
            assert_eq!(text_of(&state), mine, "{what:?}: asked, nothing lost");
            assert_eq!(state.deck_path, PATH_A);
            assert!(state.current_edit_load_run().is_none(), "no load started");
        }
        state.apply(&Message::DiscardCancelled);
        assert_eq!(state.editor.pending_discard, None);
        assert_eq!(text_of(&state), mine, "{what:?}: kept");

        // An answer without a question does nothing.
        let before = format!("{state:?}");
        state.apply(&Message::DiscardConfirmed);
        assert_eq!(before, format!("{state:?}"));

        state.apply(&press);
        state.apply(&Message::DiscardConfirmed);
        assert_eq!(state.editor.pending_discard, None);
        match what {
            DiscardFor::New => assert_eq!(text_of(&state), starter_text()),
            DiscardFor::Load => {
                assert_eq!(text_of(&state), mine, "replaced when the load lands");
                assert!(state.current_edit_load_run().is_some(), "the load is armed");
            }
        }
    }
}

/// The question stands for the document it was asked about.
#[test]
fn an_edit_a_save_or_another_file_withdraws_the_question() {
    let asked = |press: &Message| {
        let mut state = with_a();
        edit(&mut state);
        state.apply(press);
        assert!(state.editor.pending_discard.is_some(), "setup");
        state
    };
    let mut state = asked(&Message::NewDeck);
    state.apply(&Message::EditWireAdd);
    assert_eq!(state.editor.pending_discard, None, "an edit");

    let mut state = asked(&Message::NewDeck);
    save_as(&mut state, PATH_B);
    assert_eq!(state.editor.pending_discard, None, "a save");

    let mut state = asked(&Message::EditDeckLoad);
    state.apply(&Message::DeckPathChanged(PATH_B.into()));
    assert_eq!(state.editor.pending_discard, None, "another file to load");
}

/// A load running when the question is asked is retired: its document would
/// replace the edits before the answer.
#[test]
fn a_load_in_flight_cannot_answer_the_question() {
    let mut state = with_a();
    edit(&mut state);
    state.apply(&Message::EditDeckLoad);
    state.apply(&Message::DiscardConfirmed);
    let run = state.current_edit_load_run().expect("load armed");
    let mine = text_of(&state);
    state.apply(&Message::NewDeck);
    state.apply(&Message::EditDeckLoaded(
        run,
        Ok(load_model_doc_str(DECK_A).expect("deck A")),
    ));
    assert_eq!(text_of(&state), mine);
    assert_eq!(state.editor.pending_discard, Some(DiscardFor::New));
}

/// New, Save as, Sweep: the first save names the deck file. A failed save, a path
/// the user typed, and a later save leave the box alone.
#[test]
fn only_the_first_save_fills_an_empty_deck_path() {
    let mut state = AppState::default();
    state.apply(&Message::NewDeck);
    state.apply(&Message::BrowseSaveDeck);
    let run = state.current_edit_save_run().expect("save armed");
    state.apply(&Message::DeckSaved(run, Err("disk full".into())));
    assert_eq!(state.deck_path, "", "a failed save names nothing");

    save_as(&mut state, PATH_C);
    assert_eq!(state.deck_path, PATH_C);
    assert!(state.can_sweep() && state.can_solve());
    assert_eq!(state.save_target(), Some(PATH_C));
    save_as(&mut state, PATH_B);
    assert_eq!(state.deck_path, PATH_C, "a later save leaves it");

    let mut state = AppState::default();
    state.apply(&Message::NewDeck);
    state.apply(&Message::DeckPathChanged(PATH_B.into()));
    save_as(&mut state, PATH_C);
    assert_eq!(state.deck_path, PATH_B, "a typed path stays");

    let mut state = with_a();
    state.apply(&Message::DeckPathChanged(String::new()));
    state.apply(&Message::SaveDeck);
    let run = state.current_edit_save_run().expect("save armed");
    state.apply(&Message::DeckSaved(run, Ok(PATH_A.into())));
    assert_eq!(state.deck_path, "", "an emptied box stays empty");
}

/// The note appears exactly when the file-reading buttons would solve something
/// other than what the editor shows.
#[test]
fn the_note_says_when_the_file_is_not_the_editors_antenna() {
    let mut state = AppState::default();
    assert_eq!(state.file_notice(), None, "empty editor");
    state.apply(&Message::DeckPathChanged(PATH_A.into()));
    assert_eq!(state.file_notice(), None, "nothing in the editor");

    let mut state = with_a();
    assert_eq!(state.file_notice(), None, "the same file, unchanged");
    edit(&mut state);
    let n = state.file_notice().expect("unsaved changes");
    assert!(n.contains(PATH_A) && n.contains("unsaved"), "{n}");
    save_as(&mut state, PATH_B);
    let n = state.file_notice().expect("two files");
    assert!(n.contains(PATH_A) && n.contains(PATH_B), "{n}");

    let mut state = AppState::default();
    state.apply(&Message::NewDeck);
    let n = state.file_notice().expect("no file");
    assert!(n.contains("Save as"), "{n}");
    let mut emptied = with_a();
    emptied.apply(&Message::DeckPathChanged(String::new()));
    let n = emptied.file_notice().expect("no file named");
    assert!(n.contains(PATH_A) && !n.contains("save"), "{n}");
    // A Browse… answer that arrives after New.
    state.apply(&Message::DeckPathChanged(PATH_B.into()));
    let n = state.file_notice().expect("another file");
    assert!(n.contains(PATH_B) && n.contains("new antenna"), "{n}");
}

/// Undo past a save: the editor no longer shows what the file holds, so the note
/// and the question count it as unsaved. Redo back to the saved state does not,
/// nor does an undo back to a document as loaded or started.
#[test]
fn undo_past_a_save_is_an_unsaved_change() {
    let mut state = with_a();
    edit(&mut state);
    state.apply(&Message::EditUndo);
    assert!(!state.editor.doc.dirty, "as loaded again");
    assert_eq!(state.file_notice(), None);
    state.apply(&Message::EditRedo);
    assert!(state.editor.doc.dirty);

    state.apply(&Message::SaveDeck);
    let run = state.current_edit_save_run().expect("save armed");
    state.apply(&Message::DeckSaved(run, Ok(PATH_A.into())));
    assert!(!state.editor.doc.dirty, "setup: saved");
    state.apply(&Message::EditUndo);
    let mine = text_of(&state);
    assert!(
        state.editor.doc.dirty,
        "the file holds the edit, the editor does not"
    );
    assert!(state.file_notice().expect("differs").contains("unsaved"));
    state.apply(&Message::NewDeck);
    assert_eq!(state.editor.pending_discard, Some(DiscardFor::New));
    assert_eq!(text_of(&state), mine);
    state.apply(&Message::EditRedo);
    assert!(!state.editor.doc.dirty, "as saved again");

    // Undo, save that, redo: now the redone edit is what the file lacks.
    state.apply(&Message::EditUndo);
    state.apply(&Message::SaveDeck);
    let run = state.current_edit_save_run().expect("save armed");
    state.apply(&Message::DeckSaved(run, Ok(PATH_A.into())));
    state.apply(&Message::EditRedo);
    assert!(state.editor.doc.dirty, "a redo past a save");

    let mut state = AppState::default();
    state.apply(&Message::NewDeck);
    state.apply(&Message::EditWireAdd);
    state.apply(&Message::EditUndo);
    assert!(!state.editor.doc.dirty, "the untouched starter again");
}

/// Another solver clears the solved views, and the line that described them.
#[test]
fn a_solver_change_does_not_leave_the_old_3d_status_line() {
    let mut state = with_a();
    state.apply(&Message::LoadCurrents);
    state.apply(&Message::SolverSelected(SolverKind::Mpie));
    assert_eq!(state.viewport.status, "27 wire segments");

    let mut state = with_a();
    state.apply(&Message::LoadGeometry);
    state.apply(&Message::SolverSelected(SolverKind::Mpie));
    assert_eq!(state.viewport.status, "Loading geometry…", "still running");
}

/// An edit replaces the solved view, and the 3-D status line with it, also when
/// the edit is not valid yet.
#[test]
fn an_edit_does_not_leave_the_old_3d_status_line() {
    let mut state = with_a();
    state.viewport.status = "21.000 MHz | old".into();
    edit(&mut state);
    assert_eq!(state.viewport.status, "25 wire segments");

    let mut state = with_a();
    state.apply(&Message::LoadCurrents);
    assert_eq!(state.viewport.status, "Solving currents…");
    state.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Radius,
        value: "x".into(),
    });
    assert_eq!(state.viewport.status, "", "its solve was retired");
}

/// The messages that can move a path are written to the session file.
#[test]
fn the_paths_new_and_save_change_are_remembered() {
    let mut state = with_a();
    state.apply(&Message::SaveDeck);
    let run = state.current_edit_save_run().expect("save armed");
    for m in [
        Message::NewDeck,
        Message::DiscardConfirmed,
        Message::DeckSaved(run, Ok(PATH_A.into())),
    ] {
        assert!(persists_to_session(&m), "{m:?}");
    }
}

/// The whole way from an empty window to a five-point sweep, reading the file back
/// as the Sweep tab does.
#[test]
fn an_empty_window_reaches_a_five_point_sweep() {
    let mut state = AppState::default();
    state.apply(&Message::NewDeck);
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("new-antenna-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch");
    let file = dir.join("antenna.nec");
    let written = nec_gui::dialog_path::save_to_picked(&file, state.editor.doc.to_deck_string());
    state.apply(&Message::BrowseSaveDeck);
    let run = state.current_edit_save_run().expect("save armed");
    state.apply(&Message::DeckSaved(run, written));
    state.apply(&Message::SweepStepChanged("1.0".into()));
    assert!(state.can_sweep());
    let (start, end, step) = state.sweep_params().expect("range");
    let text = std::fs::read_to_string(&state.deck_path).expect("the saved file");
    std::fs::remove_dir_all(&dir).expect("remove scratch");
    let points = sweep_deck_str(&text, start, end, step, SolverKind::Hallen).expect("sweeps");
    let f: Vec<f64> = points.iter().map(|p| p.freq_mhz).collect();
    assert_eq!(f, [14.0, 15.0, 16.0, 17.0, 18.0]);
}

/// The window has the buttons and shows the question and the note: no reducer
/// test sees a button that is not there.
#[test]
fn the_window_wires_the_button_the_question_and_the_note() {
    let main = include_str!("../src/main.rs");
    for wired in [
        "button(text(\"New antenna\")).on_press(Message::NewDeck)",
        ".on_press(Message::DiscardConfirmed)",
        ".on_press(Message::DiscardCancelled)",
        ".file_notice()",
        ".push_maybe(discard_question)",
        ".push_maybe(file_notice)",
        "                notices,\n",
        "Message::EditDeckLoad | Message::DiscardConfirmed",
    ] {
        assert!(main.contains(wired), "main.rs lacks {wired:?}");
    }
    // FND-583: the tab bar, the editor's two button rows and, on the Sweep tab, the band
    // buttons, the inputs and the chart's pick lists wrap; a row wider than its pane
    // squeezes its last button to a sliver.
    assert_eq!(main.matches(".wrap()").count(), 6, "rows that wrap");
}
