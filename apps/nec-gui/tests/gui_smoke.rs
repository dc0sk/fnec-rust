// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// Headless smoke tests for nec-gui (PH3-CHK-009 + PH3-CHK-010 + PH3-CHK-011).
//
// These tests exercise the AppState state machine and the solve pipeline
// without opening an iced window.  They are the CI gate for this feature.

#[path = "../../../crates/nec_solver/tests/support/unsplit_runs.rs"]
mod unsplit_runs;

use nec_gui::app_state::{
    ActiveTab, AppState, CurrentsPhase, Message, PatternPhase, RunId, SolvePhase, SweepPhase,
    SweepSortCol,
};
use nec_gui::solve::{
    current_distribution_deck_str, pattern_slice_deck_str, solve_deck_path, solve_deck_str,
    sweep_deck_str, CurrentPoint, PatternPoint, SolveResult, SweepPoint,
};
use std::path::PathBuf;

// ── State machine tests ──────────────────────────────────────────────────────

/// Newly created state is idle and has an empty deck path.
#[test]
fn initial_state_is_idle_with_empty_path() {
    let state = AppState::default();
    assert_eq!(state.deck_path, "");
    assert_eq!(state.phase, SolvePhase::Idle);
    assert!(!state.can_solve(), "should not be solvable with empty path");
}

/// Typing a path enables the Solve button.
#[test]
fn deck_path_changed_enables_solve() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("some/path.nec".into()));
    assert_eq!(state.deck_path, "some/path.nec");
    assert!(state.can_solve());
}

/// Solve message transitions state to Solving.
#[test]
fn solve_message_transitions_to_solving() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::Solve);
    assert!(matches!(state.phase, SolvePhase::Solving(_)));
    assert!(
        !state.can_solve(),
        "Solve button should be disabled while solving"
    );
}

/// SolveComplete(Ok) transitions state to Done.
#[test]
fn solve_complete_ok_transitions_to_done() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::Solve);
    let result = SolveResult {
        freq_mhz: 14.2,
        z_re: 73.1,
        z_im: -1.5,
        warnings: Vec::new(),
        feed_tag: 1,
        feed_seg: 26,
        ..Default::default()
    };
    deliver_solve(&mut state, Ok(result.clone()));
    assert_eq!(state.phase, SolvePhase::Done(result));
    assert!(
        state.can_solve(),
        "Solve button should re-enable after completion"
    );
}

/// SolveComplete(Err) transitions state to Failed.
#[test]
fn solve_complete_err_transitions_to_failed() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::Solve);
    deliver_solve(&mut state, Err("no FR card".into()));
    assert!(matches!(state.phase, SolvePhase::Failed(_)));
    assert!(
        state.can_solve(),
        "Solve button should re-enable after failure"
    );
}

/// Changing the path after a failure clears the error state.
#[test]
fn deck_path_change_clears_failed_state() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::Solve);
    deliver_solve(&mut state, Err("oops".into()));
    assert!(matches!(state.phase, SolvePhase::Failed(_)));
    state.apply(&Message::DeckPathChanged("bar.nec".into()));
    assert_eq!(state.phase, SolvePhase::Idle);
}

/// Status text contains "Ready" in idle state.
#[test]
fn status_text_idle() {
    let state = AppState::default();
    assert!(
        state.status_text().contains("Ready"),
        "unexpected: {}",
        state.status_text()
    );
}

/// Status text contains "Solving" while in Solving phase.
#[test]
fn status_text_solving() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("a.nec".into()));
    state.apply(&Message::Solve);
    assert!(
        state.status_text().contains("Solving"),
        "unexpected: {}",
        state.status_text()
    );
}

/// Status text in Done phase contains the frequency and impedance.
#[test]
fn status_text_done_contains_impedance() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("a.nec".into()));
    state.apply(&Message::Solve);
    deliver_solve(
        &mut state,
        Ok(SolveResult {
            freq_mhz: 14.2,
            z_re: 73.1,
            z_im: -1.5,
            warnings: Vec::new(),
            feed_tag: 1,
            feed_seg: 26,
            ..Default::default()
        }),
    );
    let s = state.status_text();
    assert!(s.contains("14.2") || s.contains("MHz"), "freq missing: {s}");
    assert!(s.contains("73"), "Z_re missing: {s}");
}

// ── Solve pipeline tests ─────────────────────────────────────────────────────

/// solve_deck_str produces a plausible impedance for a simple dipole.
#[test]
fn solve_deck_str_dipole_produces_impedance() {
    const DECK: &str = "\
GW 1 51 0 0 -5.232 0 0 5.232 0.001
GE
EX 0 1 26 0 1.0 0.0
FR 0 1 0 0 14.2 0.0
EN
";
    let result = solve_deck_str(DECK, nec_gui::solve::SolverKind::Hallen).expect("solve failed");
    assert!(
        (result.freq_mhz - 14.2).abs() < 0.001,
        "freq mismatch: {}",
        result.freq_mhz
    );
    // At near-resonance the resistance should be roughly 50-100 Ω.
    assert!(
        result.z_re > 40.0 && result.z_re < 120.0,
        "Z_re = {} Ω out of range",
        result.z_re
    );
    // An exact half-wave dipole is inductive, ~+42 Ω; resonance is a few percent
    // shorter. This bound used to be |X| < 20, which only held while every wire
    // was modelled one segment short (FND-156).
    assert!(
        result.z_im > 0.0 && result.z_im < 60.0,
        "Z_im = {} Ω outside the inductive half-wave range",
        result.z_im
    );
}

/// solve_deck_path succeeds on the corpus free-space dipole.
#[test]
fn solve_corpus_dipole_freesp() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");

    let result = solve_deck_path(&deck_path, None, nec_gui::solve::SolverKind::Hallen)
        .unwrap_or_else(|e| panic!("solve failed for corpus dipole: {e}"));

    // Reference impedance: Z ≈ 73 + j42 Ω (Hallen, 14.2 MHz).
    assert!(
        result.z_re > 50.0 && result.z_re < 120.0,
        "Z_re = {:.3} Ω out of expected range",
        result.z_re
    );
    // Frequency should come from the FR card.
    assert!(result.freq_mhz > 0.0, "frequency must be positive");
}

/// solve_deck_path returns Err for a non-existent file.
#[test]
fn solve_deck_path_nonexistent_file_returns_err() {
    let result = solve_deck_path(
        std::path::Path::new("/tmp/does-not-exist-fnec-gui-test.nec"),
        None,
        nec_gui::solve::SolverKind::Hallen,
    );
    assert!(result.is_err(), "expected Err for nonexistent file");
    let msg = result.unwrap_err();
    assert!(
        msg.contains("cannot read"),
        "unexpected error message: {msg}"
    );
}

/// solve_deck_str with a deck missing a FR card returns Err.
#[test]
fn solve_deck_str_no_fr_card_returns_err() {
    const DECK_NO_FR: &str = "\
GW 1 51 0 0 -5.0 0 0 5.0 0.001
GE
EX 0 1 26 0 1.0 0.0
EN
";
    let result = solve_deck_str(DECK_NO_FR, nec_gui::solve::SolverKind::Hallen);
    assert!(result.is_err(), "expected Err with missing FR card");
}

// ── Sweep state machine tests (PH3-CHK-010) ──────────────────────────────────

const DIPOLE_DECK: &str = "\
GW 1 51 0 0 -5.232 0 0 5.232 0.001
GE
EX 0 1 26 0 1.0 0.0
FR 0 1 0 0 14.2 0.0
EN
";

/// Sweep state starts Idle with default frequency fields.
#[test]
fn sweep_initial_state() {
    let state = AppState::default();
    assert_eq!(state.sweep_phase, SweepPhase::Idle);
    assert!(
        !state.sweep_start.is_empty(),
        "sweep_start should have a default"
    );
    assert!(
        !state.sweep_end.is_empty(),
        "sweep_end should have a default"
    );
    assert!(
        !state.sweep_step.is_empty(),
        "sweep_step should have a default"
    );
}

/// Editing sweep frequency fields updates the state.
#[test]
fn sweep_field_changes_update_state() {
    let mut state = AppState::default();
    state.apply(&Message::SweepStartChanged("10.0".into()));
    state.apply(&Message::SweepEndChanged("20.0".into()));
    state.apply(&Message::SweepStepChanged("1.0".into()));
    assert_eq!(state.sweep_start, "10.0");
    assert_eq!(state.sweep_end, "20.0");
    assert_eq!(state.sweep_step, "1.0");
}

/// RunSweep transitions sweep phase to Running.
#[test]
fn run_sweep_transitions_to_running() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::RunSweep);
    assert!(matches!(state.sweep_phase, SweepPhase::Running(_)));
    assert!(
        !state.can_sweep(),
        "Run Sweep button should be disabled while running"
    );
}

/// SweepComplete(Ok) transitions sweep phase to Done with correct point count.
#[test]
fn sweep_complete_ok_transitions_to_done() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::RunSweep);
    let pts = vec![
        SweepPoint {
            freq_mhz: 14.0,
            z_re: 70.0,
            z_im: -2.0,
            ..Default::default()
        },
        SweepPoint {
            freq_mhz: 15.0,
            z_re: 75.0,
            z_im: 5.0,
            ..Default::default()
        },
        SweepPoint {
            freq_mhz: 16.0,
            z_re: 80.0,
            z_im: 12.0,
            ..Default::default()
        },
    ];
    deliver_sweep(&mut state, Ok(pts.clone()));
    assert!(matches!(state.sweep_phase, SweepPhase::Done(_)));
    assert_eq!(state.sorted_sweep_rows().len(), 3);
}

/// SweepComplete(Err) transitions sweep phase to Failed.
#[test]
fn sweep_complete_err_transitions_to_failed() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::RunSweep);
    deliver_sweep(&mut state, Err("parse failed".into()));
    assert!(matches!(state.sweep_phase, SweepPhase::Failed(..)));
    assert!(
        state.can_sweep(),
        "Run Sweep button should re-enable after failure"
    );
}

/// Tab switching updates active_tab without affecting solve or sweep state.
#[test]
fn tab_switching_changes_active_tab() {
    let mut state = AppState::default();
    assert_eq!(state.active_tab, ActiveTab::Solve);
    state.apply(&Message::TabSelected(ActiveTab::Sweep));
    assert_eq!(state.active_tab, ActiveTab::Sweep);
    state.apply(&Message::TabSelected(ActiveTab::Solve));
    assert_eq!(state.active_tab, ActiveTab::Solve);
}

/// GUI-CHK-001: the 3-D viewport tab is selectable through the same headless
/// state machine (the shader widget itself renders only under a real display).
#[test]
fn viewport_tab_selectable() {
    let mut state = AppState::default();
    state.apply(&Message::TabSelected(ActiveTab::Viewport));
    assert_eq!(state.active_tab, ActiveTab::Viewport);
    // Switching away from the viewport works too (no state trapped in the tab).
    state.apply(&Message::TabSelected(ActiveTab::Solve));
    assert_eq!(state.active_tab, ActiveTab::Solve);
}

/// A GA arc deck draws the mesh that is solved: each of its ten segments, a straight run
/// by itself, in thirds (FND-587), and the fed one cut finer round its gap (FND-588).
#[test]
fn an_arc_deck_draws_the_solved_mesh() {
    let deck = "CE\nGA 1 10 0.5 0 180 .001\nGE 0\nEX 0 1 5 0 1 0\nFR 0 1 0 0 100 0\nEN\n";
    let geo = nec_gui::solve::load_geometry_str(deck).expect("an arc deck draws");
    assert_eq!(
        geo.wires.len(),
        38,
        "nine segments in thirds and the fed one in 11 pieces"
    );
}

/// A loop with a run one segment long and too short to split (FND-504), which the Hallén
/// geometry refuses (FND-251) and the MPIE solves, still draws its own segments: the
/// viewport takes every Hallén-only refusal, not just the arc's.
#[test]
fn a_loop_the_hallen_geometry_refuses_still_draws() {
    let deck = &format!(
        "CE\nGW 1 21 0 0 -5 0 0 5 .001\n{}GE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n",
        unsplit_runs::STUB_LOOP
    );
    assert!(nec_solver::build_geometry(&nec_parser::parse(deck).unwrap().deck).is_err());
    let geo = nec_gui::solve::load_geometry_str(deck).expect("a refused loop still draws");
    assert_eq!(geo.wires.len(), 31, "21 segments and the loop's ten");
}

/// A loop of four one-segment wires draws the mesh that is solved, each as its three
/// thirds (FND-504), the fed one finer round its gap (FND-588); it was refused, and drew
/// four.
#[test]
fn a_loop_of_one_segment_runs_draws_its_thirds() {
    let deck = "CE\nGW 1 1 0 0 0 1 0 0 .001\nGW 2 1 1 0 0 1 1 0 .001\n\
                GW 3 1 1 1 0 0 1 0 .001\nGW 4 1 0 1 0 0 0 0 .001\nGE 0\n\
                EX 0 1 1 0 1 0\nFR 0 1 0 0 100 0\nEN\n";
    let geo = nec_gui::solve::load_geometry_str(deck).expect("draws");
    assert_eq!(geo.wires.len(), 26, "three in thirds, the fed one in 17");
}

/// GUI-CHK-002: loading a deck's geometry builds a scene mesh, bumps the scene
/// revision, and frames the camera on the geometry — all headlessly.
#[test]
fn geometry_load_builds_scene_and_fits_camera() {
    // A center-fed λ/2 dipole along z, 0.5λ ≈ 10 m at ~14 MHz.
    let deck = "\
CM dipole\nCE\nGW 1 11 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let geo = nec_gui::solve::load_geometry_str(deck).expect("geometry builds");
    // The view draws the mesh that is solved: 11 deck segments, the two at the
    // free ends as their three thirds (FND-227), the fed one in 17 pieces round its gap
    // (FND-588).
    assert_eq!(geo.wires.len(), 31, "11 segments → 31 wire lines");
    assert!(!geo.has_ground, "free-space deck has no ground");
    assert!((geo.bbox_min[2] + 5.0).abs() < 1e-3 && (geo.bbox_max[2] - 5.0).abs() < 1e-3);

    let mut state = AppState::default();
    assert!(state.viewport.scene.is_none());
    let rev0 = state.viewport.scene_rev;
    state.apply(&Message::LoadGeometry);
    deliver_geometry(&mut state, Ok(geo));
    let vp = &state.viewport;
    assert!(vp.scene.is_some(), "scene mesh should be built");
    assert!(vp.scene_rev > rev0, "scene revision must bump");
    // Camera framed on the geometry: target at the dipole center, backed off.
    assert!(
        vp.camera.target.z.abs() < 1e-3,
        "camera target centered on wire"
    );
    assert!(vp.camera.distance > 5.0, "camera outside the geometry");
    // The solved count, as the CLI's `info:` line reports it (FND-227).
    assert!(
        vp.status.contains("31"),
        "status reports segment count: {}",
        vp.status
    );
}

/// GUI-CHK-002: a bad deck surfaces an error and leaves no scene.
#[test]
fn geometry_load_error_clears_scene() {
    let mut state = AppState::default();
    state.apply(&Message::LoadGeometry);
    deliver_geometry(&mut state, Err("no geometry".into()));
    assert!(state.viewport.scene.is_none());
    assert!(state.viewport.status.starts_with("Error:"));
}

/// GUI-CHK-003: viewport camera messages mutate the camera through `apply`, and
/// Reset View re-frames on the loaded geometry.
#[test]
fn viewport_camera_messages_move_and_reset() {
    use nec_gui::app_state::ViewportMsg;
    let deck = "CM\nCE\nGW 1 11 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let geo = nec_gui::solve::load_geometry_str(deck).unwrap();
    let mut state = AppState::default();
    state.apply(&Message::LoadGeometry);
    deliver_geometry(&mut state, Ok(geo));
    let fit = state.viewport.camera;

    // Orbit changes yaw/pitch.
    state.apply(&Message::Viewport(ViewportMsg::Orbit {
        d_yaw: 0.3,
        d_pitch: 0.1,
    }));
    assert!((state.viewport.camera.yaw - fit.yaw).abs() > 1e-6);
    // Zoom in shrinks distance.
    state.apply(&Message::Viewport(ViewportMsg::Zoom(1.0)));
    assert!(state.viewport.camera.distance < fit.distance);
    // Pan moves the look-at target.
    state.apply(&Message::Viewport(ViewportMsg::Pan { dx: 0.1, dy: 0.0 }));
    assert!(state.viewport.camera.target != fit.target);

    // Reset View restores the full loaded framing (orientation + fit).
    state.apply(&Message::Viewport(ViewportMsg::ResetView));
    assert_eq!(state.viewport.camera, fit);
}

/// GUI-CHK-004: solving currents attaches per-segment magnitudes, enables
/// coloring, exposes a legend range, and the toggle rebuilds the scene.
#[test]
fn currents_solve_colors_wires_and_toggles() {
    // Center-fed λ/2 dipole → current peaks at the feed (middle segment).
    let deck = "CM\nCE\nGW 1 11 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let gc = nec_gui::solve::load_currents_str(deck, nec_gui::solve::SolverKind::Hallen)
        .expect("currents solve");
    // One current per drawn line: the solved mesh, free ends in thirds (FND-227), the fed
    // segment in 17 pieces (FND-588).
    assert_eq!(gc.currents_ma.len(), 31);
    // The peak |I| is at (or adjacent to) the center-fed segment, not a tip: the
    // deck's segment 6 is drawn from line 7 to 23, after the first end's three thirds.
    let peak_i = gc
        .currents_ma
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
        .unwrap()
        .0;
    assert!(
        (6..=24).contains(&peak_i),
        "current should peak near center, got seg {peak_i}"
    );

    let mut state = AppState::default();
    let rev0 = state.viewport.scene_rev;
    state.apply(&Message::LoadCurrents);
    deliver_viewport_currents(&mut state, Ok(gc));
    assert!(state.viewport.show_currents, "currents coloring turns on");
    assert!(state.viewport.currents_ma.is_some());
    assert!(state.viewport.scene.is_some());
    assert!(state.viewport.scene_rev > rev0);
    let (lo, hi) = state.viewport.current_range_ma().expect("legend range");
    assert!(hi > lo && lo >= 0.0, "legend range {lo}–{hi}");

    // Toggling off rebuilds the scene (uniform color) and bumps the revision.
    let rev1 = state.viewport.scene_rev;
    state.apply(&Message::ToggleCurrents(false));
    assert!(!state.viewport.show_currents);
    assert!(state.viewport.scene_rev > rev1);
}

/// GUI-CHK-006: the pane-resize message is a pure layout concern (handled in the
/// iced binary), so `apply` leaves the core solver state untouched.
#[test]
fn pane_resize_is_a_layout_noop_on_core_state() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("deck.nec".into()));
    let before = state.deck_path.clone();
    state.apply(&Message::PaneResized(0.3));
    assert_eq!(
        state.deck_path, before,
        "pane resize must not touch core state"
    );
    assert!(state.can_solve());
}

/// GUI-CHK-005: solving the pattern builds a lobe overlay that toggles on/off.
#[test]
fn pattern_solve_builds_lobe_and_toggles() {
    let deck = "CM\nCE\nGW 1 11 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let ps = nec_gui::solve::pattern_grid_str(deck, nec_gui::solve::SolverKind::Hallen)
        .expect("pattern solve");
    assert_eq!(ps.grid.gains_dbi.len(), ps.grid.n_theta * ps.grid.n_phi);

    let mut state = AppState::default();
    state.apply(&Message::LoadPattern3d);
    deliver_viewport_pattern(&mut state, Ok(ps));
    assert!(state.viewport.show_pattern, "pattern overlay turns on");
    let lobe = state.viewport.lobe.as_ref().expect("lobe built");
    assert!(lobe.triangle_count() > 1000, "lobe has a triangle surface");
    assert!(
        state.viewport.scene.is_some(),
        "wires still present under the lobe"
    );
    let lrev = state.viewport.lobe_rev;

    // Toggling off drops the lobe and bumps its revision (renderer stops drawing).
    state.apply(&Message::TogglePattern(false));
    assert!(!state.viewport.show_pattern);
    assert!(state.viewport.lobe.is_none());
    assert!(state.viewport.lobe_rev > lrev);
}

/// sorted_sweep_rows returns rows sorted by |Z| descending when requested.
#[test]
fn sorted_sweep_rows_zmag_descending() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::RunSweep);
    let pts = vec![
        SweepPoint {
            freq_mhz: 14.0,
            z_re: 3.0,
            z_im: 4.0,
            ..Default::default()
        }, // |Z|=5
        SweepPoint {
            freq_mhz: 15.0,
            z_re: 6.0,
            z_im: 8.0,
            ..Default::default()
        }, // |Z|=10
        SweepPoint {
            freq_mhz: 16.0,
            z_re: 0.0,
            z_im: 1.0,
            ..Default::default()
        }, // |Z|=1
    ];
    deliver_sweep(&mut state, Ok(pts));
    // Sort by |Z| ascending first click, then toggle to descending.
    state.apply(&Message::SweepSortBy(SweepSortCol::ZMag));
    state.apply(&Message::SweepSortBy(SweepSortCol::ZMag));
    let rows = state.sorted_sweep_rows();
    assert!(
        rows[0].freq_mhz == 15.0,
        "expected highest |Z| first, got freq_mhz = {}",
        rows[0].freq_mhz
    );
}

/// sweep_params rejects start >= end.
#[test]
fn sweep_params_start_ge_end_is_error() {
    let mut state = AppState::default();
    state.apply(&Message::SweepStartChanged("20.0".into()));
    state.apply(&Message::SweepEndChanged("10.0".into()));
    state.apply(&Message::SweepStepChanged("1.0".into()));
    assert!(state.sweep_params().is_err());
}

/// sweep_params rejects non-positive step.
#[test]
fn sweep_params_zero_step_is_error() {
    let mut state = AppState::default();
    state.apply(&Message::SweepStartChanged("10.0".into()));
    state.apply(&Message::SweepEndChanged("20.0".into()));
    state.apply(&Message::SweepStepChanged("0.0".into()));
    assert!(state.sweep_params().is_err());
}

// ── Sweep pipeline tests (PH3-CHK-010) ───────────────────────────────────────

/// sweep_deck_str produces correct number of points for a 5-step sweep.
#[test]
fn sweep_deck_str_produces_five_points() {
    let pts = sweep_deck_str(
        DIPOLE_DECK,
        14.0,
        15.0,
        0.25,
        nec_gui::solve::SolverKind::Hallen,
    )
    .expect("sweep failed");
    // 14.0, 14.25, 14.5, 14.75, 15.0 → 5 points
    assert_eq!(pts.len(), 5, "expected 5 points, got {}", pts.len());
}

/// Frequencies in sweep output match the requested grid.
#[test]
fn sweep_deck_str_freqs_match_grid() {
    let pts = sweep_deck_str(
        DIPOLE_DECK,
        14.0,
        14.4,
        0.1,
        nec_gui::solve::SolverKind::Hallen,
    )
    .expect("sweep failed");
    let expected = [14.0_f64, 14.1, 14.2, 14.3, 14.4];
    assert_eq!(pts.len(), expected.len());
    for (pt, exp) in pts.iter().zip(expected.iter()) {
        assert!(
            (pt.freq_mhz - exp).abs() < 1e-6,
            "freq mismatch: {} vs {exp}",
            pt.freq_mhz
        );
    }
}

/// Impedance values from a sweep are physically plausible for a near-resonant dipole.
#[test]
fn sweep_deck_str_impedances_are_plausible() {
    let pts = sweep_deck_str(
        DIPOLE_DECK,
        13.0,
        16.0,
        1.0,
        nec_gui::solve::SolverKind::Hallen,
    )
    .expect("sweep failed");
    assert_eq!(pts.len(), 4);
    for pt in &pts {
        assert!(pt.z_re > 0.0, "Z_re must be positive, got {}", pt.z_re);
    }
}

/// sweep_deck_str rejects invalid parameters (step <= 0).
#[test]
fn sweep_deck_str_rejects_zero_step() {
    let result = sweep_deck_str(
        DIPOLE_DECK,
        14.0,
        15.0,
        0.0,
        nec_gui::solve::SolverKind::Hallen,
    );
    assert!(result.is_err(), "expected Err for zero step");
}

/// sweep_deck_str rejects start >= end.
#[test]
fn sweep_deck_str_rejects_start_ge_end() {
    let result = sweep_deck_str(
        DIPOLE_DECK,
        15.0,
        14.0,
        0.5,
        nec_gui::solve::SolverKind::Hallen,
    );
    assert!(result.is_err(), "expected Err for start >= end");
}

// ── Pattern state machine tests (PH3-CHK-011) ─────────────────────────────────

/// Pattern state starts Idle with a default phi field.
#[test]
fn pattern_initial_state_is_idle() {
    let state = AppState::default();
    assert_eq!(state.pattern_phase, PatternPhase::Idle);
    assert!(!state.pattern_phi_deg.is_empty());
}

/// RunPattern transitions pattern phase to Running.
#[test]
fn run_pattern_transitions_to_running() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::RunPattern);
    assert!(matches!(state.pattern_phase, PatternPhase::Running(_)));
    assert!(
        !state.can_run_pattern(),
        "button should be disabled while running"
    );
}

/// PatternComplete(Ok) transitions to Done.
#[test]
fn pattern_complete_ok_transitions_to_done() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::RunPattern);
    let pts = vec![
        PatternPoint {
            theta_deg: 0.0,
            phi_deg: 0.0,
            gain_total_dbi: -10.0,
            freq_mhz: 14.2,
        },
        PatternPoint {
            theta_deg: 90.0,
            phi_deg: 0.0,
            gain_total_dbi: 2.15,
            freq_mhz: 14.2,
        },
        PatternPoint {
            theta_deg: 180.0,
            phi_deg: 0.0,
            gain_total_dbi: -10.0,
            freq_mhz: 14.2,
        },
    ];
    deliver_pattern(&mut state, Ok(pts));
    assert!(matches!(state.pattern_phase, PatternPhase::Done(_)));
    assert!(
        state.can_run_pattern(),
        "button should re-enable after done"
    );
}

/// PatternComplete(Err) transitions to Failed.
#[test]
fn pattern_complete_err_transitions_to_failed() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::RunPattern);
    deliver_pattern(&mut state, Err("no FR card".into()));
    assert!(matches!(state.pattern_phase, PatternPhase::Failed(_)));
}

/// PatternPhiChanged updates the phi field.
#[test]
fn pattern_phi_changed_updates_field() {
    let mut state = AppState::default();
    state.apply(&Message::PatternPhiChanged("90.0".into()));
    assert_eq!(state.pattern_phi_deg, "90.0");
    let phi = state.pattern_phi().expect("valid float");
    assert!((phi - 90.0).abs() < 1e-9);
}

/// pattern_phi rejects a non-float string.
#[test]
fn pattern_phi_rejects_non_float() {
    let mut state = AppState::default();
    state.apply(&Message::PatternPhiChanged("bad".into()));
    assert!(state.pattern_phi().is_err());
}

// ── Currents state machine tests (PH3-CHK-011) ────────────────────────────────

/// Currents state starts Idle.
#[test]
fn currents_initial_state_is_idle() {
    let state = AppState::default();
    assert_eq!(state.currents_phase, CurrentsPhase::Idle);
}

/// RunCurrents transitions to Running.
#[test]
fn run_currents_transitions_to_running() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::RunCurrents);
    assert!(matches!(state.currents_phase, CurrentsPhase::Running(_)));
    assert!(!state.can_run_currents());
}

/// CurrentsComplete(Ok) transitions to Done.
#[test]
fn currents_complete_ok_transitions_to_done() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::RunCurrents);
    let pts = vec![
        CurrentPoint {
            seg_idx: 0,
            position_m: 0.0,
            current_mag_ma: 0.5,
            freq_mhz: 14.2,
        },
        CurrentPoint {
            seg_idx: 1,
            position_m: 0.1,
            current_mag_ma: 1.0,
            freq_mhz: 14.2,
        },
    ];
    deliver_currents(&mut state, Ok(pts));
    assert!(matches!(state.currents_phase, CurrentsPhase::Done(_)));
}

// ── Data-to-plot mapping tests (PH3-CHK-011) ──────────────────────────────────

/// pattern_display_rows returns one row per point with frac in [0, 1].
#[test]
fn pattern_display_rows_frac_in_range() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::RunPattern);
    let pts = vec![
        PatternPoint {
            theta_deg: 0.0,
            phi_deg: 0.0,
            gain_total_dbi: -10.0,
            freq_mhz: 14.2,
        },
        PatternPoint {
            theta_deg: 90.0,
            phi_deg: 0.0,
            gain_total_dbi: 2.15,
            freq_mhz: 14.2,
        },
        PatternPoint {
            theta_deg: 180.0,
            phi_deg: 0.0,
            gain_total_dbi: -5.0,
            freq_mhz: 14.2,
        },
    ];
    deliver_pattern(&mut state, Ok(pts));
    let rows = state.pattern_display_rows();
    assert_eq!(rows.len(), 3);
    for r in &rows {
        assert!(
            r.bar_width_frac >= 0.0 && r.bar_width_frac <= 1.0,
            "bar_width_frac out of range: {}",
            r.bar_width_frac
        );
    }
    // Peak gain row gets frac = 1.0
    let peak = rows
        .iter()
        .max_by(|a, b| a.gain_dbi.partial_cmp(&b.gain_dbi).unwrap())
        .unwrap();
    assert!(
        (peak.bar_width_frac - 1.0).abs() < 1e-9,
        "peak bar_width_frac should be 1.0, got {}",
        peak.bar_width_frac
    );
}

/// current_display_bars returns correct normalisation: peak segment gets frac = 1.
#[test]
fn current_display_bars_peak_is_one() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::RunCurrents);
    let pts = vec![
        CurrentPoint {
            seg_idx: 0,
            position_m: 0.0,
            current_mag_ma: 0.1,
            freq_mhz: 14.2,
        },
        CurrentPoint {
            seg_idx: 1,
            position_m: 0.05,
            current_mag_ma: 5.0,
            freq_mhz: 14.2,
        },
        CurrentPoint {
            seg_idx: 2,
            position_m: 0.1,
            current_mag_ma: 2.0,
            freq_mhz: 14.2,
        },
    ];
    deliver_currents(&mut state, Ok(pts));
    let bars = state.current_display_bars();
    assert_eq!(bars.len(), 3);
    let peak = bars
        .iter()
        .max_by(|a, b| a.current_mag_ma.partial_cmp(&b.current_mag_ma).unwrap())
        .unwrap();
    assert!(
        (peak.bar_width_frac - 1.0).abs() < 1e-9,
        "peak frac should be 1.0, got {}",
        peak.bar_width_frac
    );
    for b in &bars {
        assert!(
            b.bar_width_frac >= 0.0 && b.bar_width_frac <= 1.0,
            "bar_width_frac out of range: {}",
            b.bar_width_frac
        );
    }
}

/// pattern_display_rows returns empty Vec when pattern is not Done.
#[test]
fn pattern_display_rows_empty_when_not_done() {
    let state = AppState::default();
    assert!(state.pattern_display_rows().is_empty());
}

/// current_display_bars returns empty Vec when currents are not Done.
#[test]
fn current_display_bars_empty_when_not_done() {
    let state = AppState::default();
    assert!(state.current_display_bars().is_empty());
}

// ── Pattern pipeline tests (PH3-CHK-011) ──────────────────────────────────────

/// pattern_slice_deck_str produces 37 elevation points for a free-space dipole.
#[test]
fn pattern_slice_deck_str_produces_elevation_slice() {
    let pts = pattern_slice_deck_str(DIPOLE_DECK, 0.0, nec_gui::solve::SolverKind::Hallen)
        .expect("pattern failed");
    // 0, 5, 10, … 180 deg → 37 points
    assert_eq!(pts.len(), 37, "expected 37 theta points, got {}", pts.len());
}

/// Pattern theta values span 0..=180 in 5° steps.
#[test]
fn pattern_slice_theta_grid_is_correct() {
    let pts = pattern_slice_deck_str(DIPOLE_DECK, 0.0, nec_gui::solve::SolverKind::Hallen)
        .expect("pattern failed");
    for (i, pt) in pts.iter().enumerate() {
        let expected = i as f64 * 5.0;
        assert!(
            (pt.theta_deg - expected).abs() < 1e-9,
            "theta[{i}] = {} expected {expected}",
            pt.theta_deg
        );
    }
}

/// For a free-space dipole the equatorial gain (θ=90°) should exceed the
/// end-fire gain (θ=0°) — the dipole radiates broadside, not end-fire.
#[test]
fn pattern_slice_dipole_broadside_exceeds_endfire() {
    let pts = pattern_slice_deck_str(DIPOLE_DECK, 0.0, nec_gui::solve::SolverKind::Hallen)
        .expect("pattern failed");
    let endfire = pts
        .iter()
        .find(|p| p.theta_deg == 0.0)
        .unwrap()
        .gain_total_dbi;
    let broadside = pts
        .iter()
        .find(|p| p.theta_deg == 90.0)
        .unwrap()
        .gain_total_dbi;
    assert!(
        broadside > endfire,
        "broadside ({broadside:.2} dBi) should exceed end-fire ({endfire:.2} dBi)"
    );
}

/// pattern_slice_deck_str on the corpus free-space dipole renders correctly.
#[test]
fn pattern_slice_corpus_dipole_freesp() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let pts = pattern_slice_deck_str(
        &std::fs::read_to_string(&deck_path)
            .unwrap_or_else(|e| panic!("cannot read corpus file: {e}")),
        0.0,
        nec_gui::solve::SolverKind::Hallen,
    )
    .expect("pattern failed for corpus dipole");
    assert_eq!(pts.len(), 37);
    // Peak gain for a half-wave dipole should be close to 2.15 dBi.
    let max_gain = pts
        .iter()
        .map(|p| p.gain_total_dbi)
        .filter(|&g| g > -500.0)
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(
        max_gain > 1.5 && max_gain < 3.5,
        "peak gain {max_gain:.2} dBi outside expected 1.5–3.5 dBi range"
    );
}

// ── Current distribution pipeline tests (PH3-CHK-011) ────────────────────────

/// current_distribution_deck_str returns one entry per segment.
#[test]
fn current_distribution_segment_count() {
    let pts = current_distribution_deck_str(DIPOLE_DECK, nec_gui::solve::SolverKind::Hallen)
        .expect("currents failed");
    // DIPOLE_DECK has GW with 51 segments.
    assert_eq!(pts.len(), 51, "expected 51 segments, got {}", pts.len());
}

/// Peak current magnitude is at or near the feedpoint (segment ~26 for a 51-seg
/// half-wave dipole).
#[test]
fn current_distribution_peak_near_feedpoint() {
    let pts = current_distribution_deck_str(DIPOLE_DECK, nec_gui::solve::SolverKind::Hallen)
        .expect("currents failed");
    let peak_idx = pts
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.current_mag_ma.partial_cmp(&b.current_mag_ma).unwrap())
        .map(|(i, _)| i)
        .unwrap();
    // Feedpoint is segment 25 (0-based middle of 51), allow ±3.
    assert!(
        (22..=28).contains(&peak_idx),
        "peak current at segment {peak_idx}, expected near 25"
    );
}

/// current_distribution_deck_str on the corpus dipole produces valid data.
#[test]
fn current_distribution_corpus_dipole_freesp() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let pts = current_distribution_deck_str(
        &std::fs::read_to_string(&deck_path)
            .unwrap_or_else(|e| panic!("cannot read corpus file: {e}")),
        nec_gui::solve::SolverKind::Hallen,
    )
    .expect("currents failed for corpus dipole");
    assert!(!pts.is_empty(), "expected at least one segment");
    let any_nonzero = pts.iter().any(|p| p.current_mag_ma > 1e-6);
    assert!(any_nonzero, "all currents are effectively zero");
}

// ── Wire editor tests (GUI-CHK-007) ──────────────────────────────────────────

use nec_gui::model_doc::WireField;
use nec_gui::solve::load_model_doc_str;

const EDITOR_DECK: &str = "\
CM editor test
CE
GW 1 11 0 0 -2.5 0 0 2.5 0.001
GE 0
EX 0 1 6 0 1
FR 0 1 0 0 14.2 0
EN
";

/// A deck that is distinguishable from [`EDITOR_DECK`] once rendered, so a test
/// can tell "the stale load was dropped" from "the load happened to be identical".
const EDITOR_DECK_ALT: &str = "\
CM editor test alt
CE
GW 1 11 0 0 -4.0 0 0 4.0 0.002
GE 0
EX 0 1 6 0 1
FR 0 1 0 0 21.0 0
EN
";

/// The path `loaded_editor()` pretends the document came from.
const LOADED_FROM: &str = "/tmp/fnec-loaded-from.nec";

fn loaded_editor() -> AppState {
    let mut state = AppState::default();
    let doc = load_model_doc_str(EDITOR_DECK).expect("parse doc");
    // A path, because a load binds the document to whatever `deck_path` said
    // when it was armed (FND-103). Without one every `Save` in this suite would
    // exercise the has-no-file refusal instead of the save it means to test —
    // passing for the wrong reason.
    state.apply(&Message::DeckPathChanged(LOADED_FROM.into()));
    state.apply(&Message::EditDeckLoad);
    let run = state
        .current_edit_load_run()
        .expect("EditDeckLoad arms the load");
    state.apply(&Message::EditDeckLoaded(run, Ok(doc)));
    state
}

/// Loading a deck into the editor populates the wire table and builds a live
/// 3-D preview, without marking the document dirty.
#[test]
fn editor_load_populates_table_and_previews() {
    let state = loaded_editor();
    assert!(state.editor.loaded);
    assert_eq!(state.editor.doc.wire_count(), 1);
    assert!(!state.editor.doc.dirty, "a fresh load is not dirty");
    assert!(state.editor.error.is_none());
    assert!(
        state.viewport.scene.is_some(),
        "preview mesh should be built on load"
    );
}

/// Editing a coordinate rebuilds the preview (new scene revision) and flags the
/// document dirty.
#[test]
fn editor_edit_rebuilds_preview_and_marks_dirty() {
    let mut state = loaded_editor();
    let rev_before = state.viewport.scene_rev;
    state.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Z2,
        value: "3.0".into(),
    });
    assert!(state.editor.doc.dirty, "edit marks dirty");
    assert_ne!(
        state.viewport.scene_rev, rev_before,
        "editing should rebuild the preview mesh"
    );
    assert!(state.editor.error.is_none());
}

/// Add and delete operate on the table and keep the preview valid.
#[test]
fn editor_add_and_delete_wire() {
    let mut state = loaded_editor();
    state.apply(&Message::EditWireAdd);
    assert_eq!(state.editor.doc.wire_count(), 2);
    assert!(state.viewport.scene.is_some());
    state.apply(&Message::EditWireDelete(1));
    assert_eq!(state.editor.doc.wire_count(), 1);
}

/// An invalid edit records an error but leaves the last good preview on screen.
#[test]
fn editor_invalid_edit_sets_error_keeps_last_preview() {
    let mut state = loaded_editor();
    let good_scene = state.viewport.scene.clone();
    state.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Radius,
        value: "0".into(), // radius must be > 0
    });
    assert!(
        state.editor.error.is_some(),
        "invalid radius reports an error"
    );
    assert!(
        state.viewport.scene.is_some(),
        "the last valid preview is retained"
    );
    // Fixing the value clears the error and rebuilds.
    state.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Radius,
        value: "0.002".into(),
    });
    assert!(state.editor.error.is_none());
    assert!(state.viewport.scene.is_some());
    let _ = good_scene;
}

/// A successful save clears the dirty flag and reports the path.
///
/// The edit comes BEFORE the save is armed, which is the only order that
/// describes a real session: the user edits, then clicks Save. This test used to
/// edit *after* arming nothing at all and then deliver `DeckSaved(Ok)` — asking
/// the state machine to mark clean a document containing an edit the write never
/// saw, which is FND-133's second defect asserted as correct behaviour.
#[test]
fn editor_save_marks_clean() {
    let mut state = loaded_editor();
    state.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Z2,
        value: "3.0".into(),
    });
    assert!(state.editor.doc.dirty);
    state.apply(&Message::SaveDeck);
    let run = state
        .current_edit_save_run()
        .expect("SaveDeck arms the save");
    state.apply(&Message::DeckSaved(run, Ok("/tmp/out.nec".into())));
    assert!(!state.editor.doc.dirty, "save clears the dirty flag");
    assert!(state.editor.save_status.contains("/tmp/out.nec"));
}

/// Editing invalidates a previously shown currents overlay (the solve is stale).
#[test]
fn editor_edit_clears_stale_currents_overlay() {
    let mut state = loaded_editor();
    // Simulate a currents solve having painted the wires.
    state.viewport.show_currents = true;
    state.viewport.currents_ma = Some(vec![1.0, 2.0]);
    state.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Z1,
        value: "-3.0".into(),
    });
    assert!(
        !state.viewport.show_currents,
        "edit turns off stale coloring"
    );
    assert!(state.viewport.currents_ma.is_none());
}

/// Undo/redo via messages restores and re-applies a wire edit, and refreshes
/// the 3-D preview each time.
#[test]
fn editor_undo_redo_restores_state() {
    let mut state = loaded_editor();
    assert_eq!(state.editor.doc.wires[0].z2, "2.5");
    state.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Z2,
        value: "3.0".into(),
    });
    assert_eq!(state.editor.doc.wires[0].z2, "3.0");
    let rev_after_edit = state.viewport.scene_rev;

    state.apply(&Message::EditUndo);
    assert_eq!(state.editor.doc.wires[0].z2, "2.5", "undo restores");
    assert_ne!(
        state.viewport.scene_rev, rev_after_edit,
        "undo rebuilds the preview"
    );

    state.apply(&Message::EditRedo);
    assert_eq!(state.editor.doc.wires[0].z2, "3.0", "redo re-applies");
}

/// Undo reverses an Add, and undo/redo on an empty history is a harmless no-op.
#[test]
fn editor_undo_add_and_empty_noop() {
    let mut state = loaded_editor();
    // Empty history: undo does nothing, no panic.
    state.apply(&Message::EditUndo);
    assert_eq!(state.editor.doc.wire_count(), 1);

    state.apply(&Message::EditWireAdd);
    assert_eq!(state.editor.doc.wire_count(), 2);
    state.apply(&Message::EditUndo);
    assert_eq!(
        state.editor.doc.wire_count(),
        1,
        "undo removes the added wire"
    );
}

// ── Control-card editor + Apply-and-Solve (GUI-CHK-008) ──────────────────────

use nec_gui::model_doc::{ControlEdit, PostSlot};

/// Editing a control card (FR frequency) updates the document and the rendered
/// deck text.
#[test]
fn editor_control_edit_changes_frequency() {
    let mut state = loaded_editor();
    let fr_slot = state
        .editor
        .doc
        .post_slots()
        .iter()
        .position(|s| matches!(s, PostSlot::Fr(_)))
        .expect("EDITOR_DECK has an FR card");
    state.apply(&Message::EditControl {
        slot: fr_slot,
        edit: ControlEdit::FrFrequency("21.0".into()),
    });
    assert!(state.editor.doc.dirty);
    let text = state.editor.doc.to_deck_string().expect("valid deck");
    assert!(
        text.contains("21"),
        "rendered deck should carry the new frequency:\n{text}"
    );
}

/// A control edit to the wrong slot kind is a no-op (defensive against stale UI
/// messages).
#[test]
fn editor_control_edit_kind_mismatch_is_ignored() {
    let mut state = loaded_editor();
    let fr_slot = state
        .editor
        .doc
        .post_slots()
        .iter()
        .position(|s| matches!(s, PostSlot::Fr(_)))
        .unwrap();
    let before = state.editor.doc.to_deck_string().unwrap();
    // Send an LD edit to the FR slot — must not change anything.
    state.apply(&Message::EditControl {
        slot: fr_slot,
        edit: ControlEdit::LdF1("999".into()),
    });
    assert_eq!(state.editor.doc.to_deck_string().unwrap(), before);
}

/// Apply + Solve validates the edited deck and enters the Solving phase; a
/// completion transitions to Done.
#[test]
fn editor_apply_solve_enters_solving_then_done() {
    let mut state = loaded_editor();
    state.apply(&Message::EditApplySolve);
    assert!(
        matches!(state.phase, SolvePhase::Solving(_)),
        "a valid edited deck should start solving"
    );
    deliver_solve(
        &mut state,
        Ok(SolveResult {
            freq_mhz: 14.2,
            z_re: 73.0,
            z_im: 5.0,
            warnings: Vec::new(),
            feed_tag: 1,
            feed_seg: 26,
            ..Default::default()
        }),
    );
    assert!(matches!(state.phase, SolvePhase::Done(_)));
}

/// Apply + Solve on an invalid edit records the error and does not start solving.
#[test]
fn editor_apply_solve_rejects_invalid_deck() {
    let mut state = loaded_editor();
    state.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Radius,
        value: "0".into(), // invalid → deck won't render
    });
    state.apply(&Message::EditApplySolve);
    assert!(
        !matches!(state.phase, SolvePhase::Solving(_)),
        "an invalid deck must not start solving"
    );
    assert!(state.editor.error.is_some());
}

/// Adding a ground card to a free-space deck inserts a GN editor and keeps the
/// deck renderable; deleting it restores the original.
#[test]
fn editor_add_and_delete_ground_card() {
    use nec_gui::model_doc::ControlKind;
    let mut state = loaded_editor();
    let gn_before = state
        .editor
        .doc
        .post_slots()
        .iter()
        .filter(|s| matches!(s, PostSlot::Gn(_)))
        .count();
    assert_eq!(gn_before, 0, "EDITOR_DECK is free-space");

    state.apply(&Message::EditAddControl(ControlKind::Gn));
    let gn_slot = state
        .editor
        .doc
        .post_slots()
        .iter()
        .position(|s| matches!(s, PostSlot::Gn(_)))
        .expect("ground card was added");
    assert!(state.editor.doc.dirty);
    assert!(state.editor.doc.to_deck_string().is_ok(), "GN 1 is valid");

    state.apply(&Message::EditDeleteControl(gn_slot));
    assert!(
        !state
            .editor
            .doc
            .post_slots()
            .iter()
            .any(|s| matches!(s, PostSlot::Gn(_))),
        "ground card removed"
    );
}

/// Add-control is undoable in one step.
#[test]
fn editor_add_control_is_undoable() {
    use nec_gui::model_doc::ControlKind;
    let mut state = loaded_editor();
    state.apply(&Message::EditAddControl(ControlKind::Ld));
    assert!(state
        .editor
        .doc
        .post_slots()
        .iter()
        .any(|s| matches!(s, PostSlot::Ld(_))));
    state.apply(&Message::EditUndo);
    assert!(
        !state
            .editor
            .doc
            .post_slots()
            .iter()
            .any(|s| matches!(s, PostSlot::Ld(_))),
        "undo removes the added load"
    );
}

// ── Sweep chart cursor + metric (GUI-CHK-009) ────────────────────────────────

use nec_gui::plot::PlotMetric;

// ---------------------------------------------------------------------------
// Run-identity helpers (FND-115/FND-116)
// ---------------------------------------------------------------------------
//
// `RunId`'s inner value is private, so a test cannot fabricate a stamp: it must
// read back the id the state actually issued. That is the point — it makes "this
// test used a real run id" a compile-time property instead of a review one — but
// it means every completion has to be delivered through one of these.
//
// `*_as` variants take an id captured earlier, which is how a STALE completion is
// expressed: arm a run, capture its id, supersede it, then deliver under the old
// id and assert nothing moved.

fn deliver_solve(state: &mut AppState, r: Result<SolveResult, String>) {
    let id = state
        .current_solve_run()
        .expect("a solve must be in flight");
    state.apply(&Message::SolveComplete(id, r));
}

fn deliver_sweep(state: &mut AppState, r: Result<Vec<SweepPoint>, String>) {
    let id = state
        .current_sweep_run()
        .expect("a sweep must be in flight");
    state.apply(&Message::SweepComplete(id, r));
}

fn deliver_sweep_point(state: &mut AppState, pt: SweepPoint) {
    let id = state
        .current_sweep_run()
        .expect("a sweep must be in flight");
    state.apply(&Message::SweepPointComputed(id, pt));
}

fn deliver_sweep_done(state: &mut AppState) {
    let id = state
        .current_sweep_run()
        .expect("a sweep must be in flight");
    state.apply(&Message::SweepStreamDone(id));
}

fn deliver_sweep_caveats(state: &mut AppState, c: Vec<String>) {
    let id = state
        .current_sweep_run()
        .expect("a sweep must be in flight");
    state.apply(&Message::SweepCaveats(id, c));
}

fn deliver_pattern(state: &mut AppState, r: Result<Vec<PatternPoint>, String>) {
    let id = state
        .current_pattern_run()
        .expect("a pattern run must be in flight");
    state.apply(&Message::PatternComplete(id, r));
}

fn deliver_currents(state: &mut AppState, r: Result<Vec<CurrentPoint>, String>) {
    let id = state
        .current_currents_run()
        .expect("a currents run must be in flight");
    state.apply(&Message::CurrentsComplete(id, r));
}

fn deliver_geometry(state: &mut AppState, r: Result<nec_gui::mesh::SceneGeometry, String>) {
    let id = state
        .current_geometry_run()
        .expect("a geometry load must be in flight");
    state.apply(&Message::GeometryLoaded(id, r));
}

fn deliver_viewport_currents(
    state: &mut AppState,
    r: Result<nec_gui::mesh::GeometryCurrents, String>,
) {
    let id = state
        .current_viewport_currents_run()
        .expect("a viewport currents solve must be in flight");
    state.apply(&Message::CurrentsSolved(id, r));
}

fn deliver_viewport_pattern(state: &mut AppState, r: Result<nec_gui::mesh::PatternSolve, String>) {
    let id = state
        .current_viewport_pattern_run()
        .expect("a viewport pattern solve must be in flight");
    state.apply(&Message::Pattern3dComplete(id, r));
}

fn deliver_sweep_point_as(state: &mut AppState, id: RunId, pt: SweepPoint) {
    state.apply(&Message::SweepPointComputed(id, pt));
}

fn deliver_sweep_done_as(state: &mut AppState, id: RunId) {
    state.apply(&Message::SweepStreamDone(id));
}

fn deliver_sweep_caveats_as(state: &mut AppState, id: RunId, c: Vec<String>) {
    state.apply(&Message::SweepCaveats(id, c));
}

fn deliver_sweep_as(state: &mut AppState, id: RunId, r: Result<Vec<SweepPoint>, String>) {
    state.apply(&Message::SweepComplete(id, r));
}

fn deliver_solve_as(state: &mut AppState, id: RunId, r: Result<SolveResult, String>) {
    state.apply(&Message::SolveComplete(id, r));
}

fn deliver_geometry_as(
    state: &mut AppState,
    id: RunId,
    r: Result<nec_gui::mesh::SceneGeometry, String>,
) {
    state.apply(&Message::GeometryLoaded(id, r));
}

fn deliver_viewport_currents_as(
    state: &mut AppState,
    id: RunId,
    r: Result<nec_gui::mesh::GeometryCurrents, String>,
) {
    state.apply(&Message::CurrentsSolved(id, r));
}

fn deliver_viewport_pattern_as(
    state: &mut AppState,
    id: RunId,
    r: Result<nec_gui::mesh::PatternSolve, String>,
) {
    state.apply(&Message::Pattern3dComplete(id, r));
}

fn deliver_deck_warnings(state: &mut AppState, w: Vec<String>) {
    let id = state
        .current_deck_warnings_run()
        .expect("a caveat refresh must be in flight");
    state.apply(&Message::DeckWarnings(id, w));
}

fn done_sweep() -> AppState {
    let mut state = AppState::default();
    // Through `RunSweep` first, as the app always does: the button sets `Running`
    // before the task is spawned, and a completion is now only accepted while a
    // sweep is actually in flight (so a switched-away sweep cannot refill a
    // cleared chart). Skipping it here made the helper unfaithful, not the guard
    // wrong.
    state.apply(&Message::RunSweep);
    let pts = vec![
        SweepPoint {
            freq_mhz: 14.0,
            z_re: 60.0,
            z_im: -20.0,
            ..Default::default()
        },
        SweepPoint {
            freq_mhz: 15.0,
            z_re: 72.0,
            z_im: 0.0,
            ..Default::default()
        },
        SweepPoint {
            freq_mhz: 16.0,
            z_re: 90.0,
            z_im: 30.0,
            ..Default::default()
        },
    ];
    deliver_sweep(&mut state, Ok(pts));
    state
}

#[test]
fn sweep_metric_and_cursor_messages() {
    let mut state = AppState::default();
    assert_eq!(state.sweep_metric, PlotMetric::Swr);
    state.apply(&Message::SweepMetricSelected(PlotMetric::ZMag));
    assert_eq!(state.sweep_metric, PlotMetric::ZMag);
    // Cursor is clamped to [0, 1].
    state.apply(&Message::SweepCursorChanged(1.5));
    assert!((state.sweep_cursor - 1.0).abs() < 1e-6);
    state.apply(&Message::SweepCursorChanged(-0.2));
    assert!(state.sweep_cursor.abs() < 1e-6);
}

#[test]
fn sweep_cursor_selects_nearest_point() {
    let mut state = done_sweep();
    // Cursor at the far right → highest swept frequency.
    state.apply(&Message::SweepCursorChanged(1.0));
    let p = state
        .sweep_cursor_point()
        .expect("a point under the cursor");
    assert!((p.freq_mhz - 16.0).abs() < 1e-9);
    // Cursor at the left → lowest frequency.
    state.apply(&Message::SweepCursorChanged(0.0));
    assert!((state.sweep_cursor_point().unwrap().freq_mhz - 14.0).abs() < 1e-9);
    // Middle → the 15 MHz point.
    state.apply(&Message::SweepCursorChanged(0.5));
    assert!((state.sweep_cursor_point().unwrap().freq_mhz - 15.0).abs() < 1e-9);
}

#[test]
fn sweep_cursor_point_none_without_sweep() {
    let state = AppState::default();
    assert!(state.sweep_cursor_point().is_none());
    assert!(state.sweep_points().is_empty());
}

// ── Streaming sweep (GUI-CHK-009) ────────────────────────────────────────────

#[test]
fn streaming_sweep_accumulates_points_then_finalizes() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("d.nec".into()));
    state.apply(&Message::RunSweep); // → Running
    assert!(matches!(state.sweep_phase, SweepPhase::Running(_)));

    // Points arrive incrementally.
    deliver_sweep_point(
        &mut state,
        SweepPoint {
            freq_mhz: 14.0,
            z_re: 60.0,
            z_im: -10.0,
            ..Default::default()
        },
    );
    assert!(matches!(state.sweep_phase, SweepPhase::Streaming(_, ref p) if p.len() == 1));
    // The chart/table can already read the partial data, and Run is disabled.
    assert_eq!(state.sweep_points().len(), 1);
    assert!(!state.can_sweep());

    deliver_sweep_point(
        &mut state,
        SweepPoint {
            freq_mhz: 15.0,
            z_re: 72.0,
            z_im: 0.0,
            ..Default::default()
        },
    );
    assert!(state.sweep_status_text().contains('2'));

    deliver_sweep_done(&mut state);
    assert!(matches!(state.sweep_phase, SweepPhase::Done(ref p) if p.len() == 2));
    assert!(state.can_sweep(), "Run re-enables once the sweep is done");
}

#[test]
fn streaming_sweep_empty_stream_is_a_failure() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("d.nec".into()));
    state.apply(&Message::RunSweep);
    // Force a Streaming phase with no points, then finish.
    deliver_sweep_point(
        &mut state,
        SweepPoint {
            freq_mhz: 14.0,
            z_re: 1.0,
            z_im: 0.0,
            ..Default::default()
        },
    );
    if let SweepPhase::Streaming(_, pts) = &mut state.sweep_phase {
        pts.clear();
    }
    deliver_sweep_done(&mut state);
    assert!(matches!(state.sweep_phase, SweepPhase::Failed(..)));
}

// ── Sweep caveat lifetime (FND-014) ──────────────────────────────────────────

/// The caveat is rendered in every phase, so it must not outlive the sweep that
/// earned it. It did: `RunSweep` set the phase and left `sweep_caveat` alone, so
/// loading a clean deck after a junctioned one kept the old deck's
/// "N of M points report negative feedpoint resistance" line on screen beside
/// unrelated results — or beside an error, if the new run failed at `prepare`.
///
/// Nothing exercised this message *sequence* before: the unit tests covered the
/// caveat's content and the smoke tests covered the phase machine, and the gap
/// was between them.
#[test]
fn a_new_sweep_clears_the_previous_sweeps_caveat() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("bent.nec".into()));
    state.apply(&Message::RunSweep);
    deliver_sweep_point(
        &mut state,
        SweepPoint {
            freq_mhz: 14.0,
            z_re: -6.0,
            z_im: -1100.0,
            ..Default::default()
        },
    );
    deliver_sweep_caveats(
        &mut state,
        vec!["3 of 3 sweep points report negative feedpoint resistance".into()],
    );
    deliver_sweep_done(&mut state);
    assert!(!state.sweep_caveats.is_empty(), "fixture assumption");

    // A second run on a different deck must start clean, before any point arrives.
    state.apply(&Message::DeckPathChanged("clean.nec".into()));
    state.apply(&Message::RunSweep);
    assert!(
        state.sweep_caveats.is_empty(),
        "a caveat from the previous deck must not survive into a new sweep: {:?}",
        state.sweep_caveats
    );
}

/// A sweep that fails partway still owes a caveat for everything it computed.
/// That is why the caveat is its own message rather than a payload on
/// `SweepStreamDone`, which this path never sends.
///
/// This pins the reducer. The *send* on that path is inside the stream closure in
/// `FnecGui::update` and is not pinned by anything — deleting it fails no test
/// (FND-034).
#[test]
fn a_sweep_that_fails_partway_still_carries_the_caveat_for_what_it_showed() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("bent.nec".into()));
    state.apply(&Message::RunSweep);
    deliver_sweep_point(
        &mut state,
        SweepPoint {
            freq_mhz: 14.0,
            z_re: -6.0,
            z_im: -1100.0,
            ..Default::default()
        },
    );
    deliver_sweep_caveats(
        &mut state,
        vec!["1 of 1 sweep points report negative feedpoint resistance".into()],
    );
    deliver_sweep(&mut state, Err("worker died".into()));
    assert!(matches!(state.sweep_phase, SweepPhase::Failed(..)));
    assert!(
        !state.sweep_caveats.is_empty(),
        "the points already shown still earn their caveat"
    );
}

// ── Viewport view options (GUI-CHK-010) ──────────────────────────────────────

#[test]
fn viewport_axes_and_grid_toggles_rebuild_scene() {
    let mut state = AppState::default();
    // Load a grounded geometry so both axes and grid are present.
    let geo = nec_gui::solve::load_geometry_str("GW 1 5 0 0 1 0 0 3 0.001\nGE 1\nGN 1\nEN\n")
        .expect("geometry");
    state.apply(&Message::LoadGeometry);
    deliver_geometry(&mut state, Ok(geo));
    assert!(state.viewport.scene_opts.show_axes);
    assert!(state.viewport.scene_opts.show_grid);
    let full = state.viewport.scene.as_ref().unwrap().vertices.len();

    // Turning axes off rebuilds with fewer vertices.
    let rev = state.viewport.scene_rev;
    state.apply(&Message::ToggleAxes(false));
    assert!(!state.viewport.scene_opts.show_axes);
    assert_ne!(state.viewport.scene_rev, rev);
    let no_axes = state.viewport.scene.as_ref().unwrap().vertices.len();
    assert!(no_axes < full, "axes off → fewer vertices");

    // Turning the grid off too removes more.
    state.apply(&Message::ToggleGrid(false));
    let bare = state.viewport.scene.as_ref().unwrap().vertices.len();
    assert!(bare < no_axes, "grid off → fewer still");
}

/// The Browse messages are handled by the binary (native dialogs); in the pure
/// state machine they are no-ops and must not alter or panic the state.
#[test]
fn browse_messages_do_not_change_the_paths() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("keep.nec".into()));
    let before = state.deck_path.clone();
    state.apply(&Message::BrowseDeck);
    state.apply(&Message::BrowseVars);
    // Not a no-op since FND-133: `BrowseSaveDeck` arms a save run, because it
    // applies `DeckSaved` itself with no preceding `SaveDeck` and the guard would
    // otherwise swallow that completion. It still must not touch the paths, which
    // is what this test is actually about — hence the rename.
    state.apply(&Message::BrowseSaveDeck);
    assert_eq!(
        state.deck_path, before,
        "browse must not change the deck path"
    );
}

// ── GUI solver caveats (pre-release fix 1a) ──────────────────────────────────

/// A degree-3 junction with a one-segment arm too short to split (FND-504), which the
/// section graph refuses, is refused on the GUI's Hallén path (FND-251) — it used to
/// solve, 2 to 18 times off nec2c, under a caveat — naming the junction, the run and the
/// edit; and the MPIE, which the refusal names and the picker offers, solves it.
#[test]
fn solve_refuses_a_high_degree_junction_the_graph_refuses() {
    let tee = &format!(
        "CE\nGW 1 21 0 0 -5 0 0 5 .001\n{}GE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n",
        unsplit_runs::STUB_TEE
    );
    let e = solve_deck_str(tee, nec_gui::solve::SolverKind::Hallen)
        .expect_err("a T the section graph refuses must not solve on Hallén");
    for want in [
        "three or more wires meet",
        "(tag 93 segment 1)",
        "at least two segments",
        "MPIE",
    ] {
        assert!(e.contains(want), "the refusal must say {want:?}: {e}");
    }
    let r = solve_deck_str(tee, nec_gui::solve::SolverKind::Mpie).expect("the MPIE solves the T");
    assert!(r.z_re > 0.0, "{:?}", r.z_re);
}

/// A plain free-space dipole is fully supported — no solver caveats.
#[test]
fn solve_clean_dipole_has_no_warnings() {
    let r = solve_deck_str(DIPOLE_DECK, nec_gui::solve::SolverKind::Hallen).expect("dipole solves");
    assert!(
        r.warnings.is_empty(),
        "unexpected warnings: {:?}",
        r.warnings
    );
}

/// FND-294: the GUI's solve carries the free-end feed caveat the CLI prints — it
/// comes from the shared producer `diagnose` reaches. The interior feed beside it
/// solves without it.
#[test]
fn solve_a_free_end_feed_carries_its_caveat() {
    let deck = |seg: u32| {
        format!("GW 1 11 0 0 0 0 0 5 0.001\nGE 0\nEX 0 1 {seg} 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n")
    };
    let end =
        solve_deck_str(&deck(1), nec_gui::solve::SolverKind::Hallen).expect("end feed solves");
    assert!(
        end.warnings
            .iter()
            .any(|w| w.contains("at a free wire end")),
        "{:?}",
        end.warnings
    );
    let interior =
        solve_deck_str(&deck(2), nec_gui::solve::SolverKind::Hallen).expect("interior feed solves");
    assert!(interior.z_re > 0.0, "{:?}", interior.z_re);
    assert!(
        !interior
            .warnings
            .iter()
            .any(|w| w.contains("free wire end")),
        "{:?}",
        interior.warnings
    );
}

/// FND-311: the GUI carries the driven-port caveat too, from the same producer;
/// the same feedline with its port in from the end carries none.
#[test]
fn solve_a_port_driven_at_a_free_end_carries_its_caveat() {
    let deck = |port: u32| {
        format!(
            "GW 1 11 0 0 -5 0 0 5 0.001\nGW 3 5 100 0 -0.25 100 0 0.25 0.001\nGE 0\n\
             EX 0 3 3 0 1 0\nTL 1 {port} 3 3 50 3.0 0 0 0 0\nFR 0 1 0 0 14.2 0\nEN\n"
        )
    };
    let driven = |port| {
        solve_deck_str(&deck(port), nec_gui::solve::SolverKind::Hallen)
            .expect("solves")
            .warnings
            .iter()
            .any(|w| w.contains("carries the drive from feedpoint"))
    };
    assert!(driven(1), "the free-end port is not caveated");
    assert!(!driven(3), "the interior port is caveated");
}

/// A runaway sweep (mistyped tiny step over a wide range) is rejected before it
/// can queue millions of solves and freeze the GUI.
#[test]
fn sweep_point_count_is_capped() {
    use nec_gui::solve::{SweepJob, MAX_SWEEP_POINTS};
    // 1..1000 MHz at 0.0001 MHz ≈ 10^7 points — must be refused.
    let err = match SweepJob::prepare(
        DIPOLE_DECK,
        1.0,
        1000.0,
        0.0001,
        nec_gui::solve::SolverKind::Hallen,
    ) {
        Err(e) => e,
        Ok(_) => panic!("runaway sweep must be rejected"),
    };
    assert!(err.contains("max") && err.contains(&MAX_SWEEP_POINTS.to_string()));
    // A sane sweep still prepares fine.
    assert!(SweepJob::prepare(
        DIPOLE_DECK,
        14.0,
        14.4,
        0.1,
        nec_gui::solve::SolverKind::Hallen
    )
    .is_ok());
}

// ── Additional app_state arm coverage (pre-release) ──────────────────────────

#[test]
fn editor_deck_load_error_sets_error_and_clears_save_status() {
    let mut state = AppState::default();
    // Prime a save status, then a failed load must record the error and clear it.
    state.editor.save_status = "Saved to x".into();
    state.apply(&Message::EditDeckLoad);
    let run = state
        .current_edit_load_run()
        .expect("EditDeckLoad arms the load");
    state.apply(&Message::EditDeckLoaded(run, Err("bad deck".into())));
    assert_eq!(state.editor.error.as_deref(), Some("bad deck"));
    assert!(state.editor.save_status.is_empty());
    assert!(!state.editor.loaded);
}

#[test]
fn status_texts_cover_all_phases() {
    let mut state = AppState::default();
    // Currents.
    assert!(state.currents_status_text().contains("Run Currents"));
    state.apply(&Message::RunCurrents);
    assert!(state.currents_status_text().contains("Computing"));
    deliver_currents(&mut state, Err("boom".into()));
    assert!(state.currents_status_text().contains("boom"));
    // Pattern.
    assert!(
        state.pattern_status_text().contains("azimuth")
            || state.pattern_status_text().contains("φ")
    );
    state.apply(&Message::RunPattern);
    assert!(state.pattern_status_text().contains("Computing"));
    deliver_pattern(&mut state, Err("nope".into()));
    assert!(state.pattern_status_text().contains("nope"));
    // Sweep failure text.
    state.apply(&Message::RunSweep);
    deliver_sweep(&mut state, Err("range".into()));
    assert!(state.sweep_status_text().contains("range"));
}

#[test]
fn viewport_toggles_without_geometry_are_safe() {
    // Toggling currents/pattern/axes/grid before any geometry is loaded must not
    // panic and must leave the scene empty.
    let mut state = AppState::default();
    for m in [
        Message::ToggleCurrents(true),
        Message::TogglePattern(true),
        Message::ToggleAxes(false),
        Message::ToggleGrid(false),
    ] {
        state.apply(&m);
    }
    assert!(state.viewport.scene.is_none());
}

// ---------------------------------------------------------------------------
// Deck-level caveats reach the state that every tab renders from
// ---------------------------------------------------------------------------

/// FND-344: the strip a sweep refreshes is the sweep's, and its heading says so;
/// any other refresh puts it back to the deck's own `FR`. A sweep whose range the
/// tab refuses has no range to name.
#[test]
fn the_strip_after_a_sweep_names_the_swept_range_and_after_a_solve_does_not() {
    let mut state = AppState::default();
    state.sweep_start = "10".into();
    state.sweep_end = "12".into();
    state.sweep_step = "1".into();
    assert_eq!(state.deck_warnings_heading(), "─── Deck caveats ───");
    state.apply(&Message::RunSweep);
    assert_eq!(state.deck_warnings_range, Some((10.0, 12.0)));
    assert!(
        state
            .deck_warnings_heading()
            .contains("swept range 10–12 MHz"),
        "{}",
        state.deck_warnings_heading()
    );
    state.apply(&Message::Solve);
    assert_eq!(state.deck_warnings_range, None);
    assert_eq!(state.deck_warnings_heading(), "─── Deck caveats ───");
    // A range the tab refuses (end below start): the refresh is the deck's.
    state.sweep_end = "9".into();
    state.apply(&Message::RunSweep);
    assert_eq!(state.deck_warnings_range, None);
}

/// The caveats used to live only in `SolveResult`, so they appeared only on the
/// Solve panel — a user who ran nothing but sweeps or patterns saw none of them.
/// They now sit in `AppState`, above the tab content.
#[test]
fn deck_warnings_land_in_state_for_every_tab_to_render() {
    let mut state = AppState::default();
    assert!(state.deck_warnings.is_empty(), "starts clean");

    state.apply(&Message::Solve);
    deliver_deck_warnings(
        &mut state,
        vec![
            "geometry contains a closed loop …".to_string(),
            "antenna is 0.050 λ above finite ground …".to_string(),
        ],
    );
    assert_eq!(state.deck_warnings.len(), 2);

    // The strip is deck-level, so switching tabs must not clear it — that is the
    // whole point of moving it out of the Solve panel.
    for tab in [
        ActiveTab::Sweep,
        ActiveTab::Pattern,
        ActiveTab::Currents,
        ActiveTab::Solve,
    ] {
        let label = format!("{tab:?}");
        state.apply(&Message::TabSelected(tab));
        assert_eq!(
            state.deck_warnings.len(),
            2,
            "caveats must survive a switch to {label}"
        );
    }
}

/// Caveats describe one deck. Showing the previous deck's caveats against a new
/// one would be worse than showing none.
#[test]
fn changing_the_deck_path_clears_stale_caveats() {
    let mut state = AppState::default();
    // Arm the refresh the way the binary does: a caveat send belongs to a run.
    state.apply(&Message::Solve);
    deliver_deck_warnings(&mut state, vec!["stale caveat".to_string()]);
    assert_eq!(state.deck_warnings.len(), 1);
    state.apply(&Message::DeckPathChanged("other.nec".into()));
    assert!(
        state.deck_warnings.is_empty(),
        "caveats for the previous deck must not persist: {:?}",
        state.deck_warnings
    );
}

// ---------------------------------------------------------------------------
// The solver picker reproduces the CLI, on every path (FND-007)
// ---------------------------------------------------------------------------
//
// The CLI pins these three values in `apps/nec-cli/tests/mpie_solver_cli.rs`.
// A picker whose numbers merely look physical is not the requirement — the
// requirement is that the same deck gives the same answer whichever frontend
// the user reaches for. The Y-junction is the load-bearing case: it is the
// topology the MPIE exists for, and Hallén answers it with R≈8 garbage, so a
// picker wired to the wrong solver fails here loudly.

const MPIE_Y_JUNCTION: &str = "\
CM Y-junction, feed mid arm 1
CE
GW 1 20 0.0 0.0 0.0 5.0 0.0 0.0 0.001
GW 2 20 0.0 0.0 0.0 -2.5 4.330127 0.0 0.001
GW 3 20 0.0 0.0 0.0 -2.5 -4.330127 0.0 0.001
GE 0
FR 0 1 0 0 14.2 0
EX 0 1 10 0 1.0 0.0
EN
";

const MPIE_DIPOLE: &str = "\
CM half-wave dipole 14.2 MHz
CE
GW 1 41 0.0 0.0 -5.2782 0.0 0.0 5.2782 0.001
GE 0
FR 0 1 0 0 14.2 0
EX 0 1 21 0 1.0 0.0
EN
";

#[test]
fn the_gui_mpie_reproduces_the_cli_dipole() {
    let r = solve_deck_str(MPIE_DIPOLE, nec_gui::solve::SolverKind::Mpie).expect("MPIE solve");
    assert!(
        (r.z_re - 79.452755).abs() < 0.05 && (r.z_im - 45.294223).abs() < 0.05,
        "GUI MPIE dipole {} + j{} != CLI 79.452755 + j45.294223",
        r.z_re,
        r.z_im
    );
}

#[test]
fn the_gui_mpie_reproduces_the_cli_y_junction() {
    let r = solve_deck_str(MPIE_Y_JUNCTION, nec_gui::solve::SolverKind::Mpie).expect("MPIE solve");
    assert!(
        (r.z_re - 66.978320).abs() < 0.05 && (r.z_im - -62.550897).abs() < 0.05,
        "GUI MPIE Y-junction {} + j{} != CLI 66.978320 - j62.550897",
        r.z_re,
        r.z_im
    );
}

/// FND-527: the window's MPIE pattern reads the current as sines, as the CLI's does. A
/// full-wave wire in seven segments has 3.93 dBi broadside, 3.90 on a fine mesh, and 3.63 with
/// one element a segment.
#[test]
fn the_gui_mpie_pattern_reads_the_current_as_sines() {
    let half = 0.5 * 299.792458 / 14.0;
    let deck = format!(
        "CE\nGW 1 7 0 0 -{half} 0 0 {half} .001\nGE 0\nEX 0 1 4 0 1 0\nFR 0 1 0 0 14 0\nEN\n"
    );
    let slice =
        nec_gui::solve::pattern_slice_deck_str(&deck, 0.0, nec_gui::solve::SolverKind::Mpie)
            .expect("solves");
    let broadside = slice.iter().find(|p| p.theta_deg == 90.0).expect("a point");
    assert!(
        (broadside.gain_total_dbi - 3.90).abs() < 0.06,
        "{} dBi",
        broadside.gain_total_dbi
    );
}

/// The picker must reach the Sweep, Currents and Pattern paths too, not just
/// Solve. A picker that changed one tab would be FND-038 one solver over.
#[test]
fn the_picker_reaches_every_solve_path() {
    use nec_gui::solve::SolverKind;

    // Sweep: its own solve path, so it gets its own comparison against the
    // single solve rather than being assumed to follow it.
    let job = nec_gui::solve::SweepJob::prepare(MPIE_Y_JUNCTION, 14.2, 14.3, 0.1, SolverKind::Mpie)
        .expect("MPIE sweep prepares");
    let pt = job.solve_at(14.2).expect("MPIE sweep solves");
    assert!(
        (pt.z_re - 66.978320).abs() < 0.05,
        "MPIE sweep {} != CLI 66.978320",
        pt.z_re
    );

    // Currents and pattern: a Hallén solve of this deck is garbage, so if the
    // picker did not reach them these would differ from the MPIE currents.
    let mpie_currents =
        nec_gui::solve::current_distribution_deck_str(MPIE_Y_JUNCTION, SolverKind::Mpie)
            .expect("MPIE currents");
    let hallen_currents =
        nec_gui::solve::current_distribution_deck_str(MPIE_Y_JUNCTION, SolverKind::Hallen)
            .expect("Hallén currents");
    let peak = |v: &[nec_gui::solve::CurrentPoint]| {
        v.iter().map(|p| p.current_mag_ma).fold(0.0_f64, f64::max)
    };
    assert!(
        (peak(&mpie_currents) - peak(&hallen_currents)).abs() > 1e-6,
        "the currents view ignored the picker: both solvers gave the same peak"
    );

    assert!(
        nec_gui::solve::pattern_grid_str(MPIE_Y_JUNCTION, SolverKind::Mpie).is_ok(),
        "the pattern view must solve on the MPIE too"
    );
}

/// The MPIE has no solve for a transmission line, so the GUI refuses such a deck
/// rather than solving it with the `TL` silently ignored — and says so before any
/// solve. An `LD` it stamps (PH10-CHK-004).
#[test]
fn the_gui_refuses_an_mpie_deck_the_solver_cannot_represent() {
    const LOADED: &str = "\
CM loaded dipole
CE
GW 1 41 0.0 0.0 -5.2782 0.0 0.0 5.2782 0.001
GE 0
LD 0 1 21 21 10.0 0.0 0.0
FR 0 1 0 0 14.2 0
EX 0 1 21 0 1.0 0.0
EN
";
    assert!(
        solve_deck_str(LOADED, nec_gui::solve::SolverKind::Mpie).is_ok(),
        "a loaded deck must solve on the MPIE"
    );
    let networked = LOADED.replace("LD 0 1 21 21 10.0 0.0 0.0", "TL 1 15 1 27 50.0 0.0 0 0 0 0");
    let err = solve_deck_str(&networked, nec_gui::solve::SolverKind::Mpie)
        .expect_err("an MPIE solve of a TL deck must be refused");
    assert!(
        err.contains("TL"),
        "the refusal must name the offending card, got: {err}"
    );
    // ...and the same deck is fine on Hallén, so this is the solver's limit and
    // not a broken deck.
    assert!(
        solve_deck_str(&networked, nec_gui::solve::SolverKind::Hallen).is_ok(),
        "the TL deck must still solve on the Hallén path"
    );
}

/// A sweep must refuse such a deck *when it is prepared*, not on the first point.
///
/// The distinction is the user-visible one: `prepare` runs before the progress
/// bar appears, so refusing there says "this cannot work" immediately, while a
/// refusal at the first solve says "your sweep failed" after queueing every
/// point. `solve_mpie_session`'s own guard would catch it either way, which is
/// exactly why this needs its own test — the safety net hides the missing check.
#[test]
fn an_mpie_sweep_refuses_an_unstampable_deck_up_front() {
    const NETWORKED: &str = "\
CM dipole with a transmission line
CE
GW 1 41 0.0 0.0 -5.2782 0.0 0.0 5.2782 0.001
GE 0
TL 1 15 1 27 50.0 0.0 0 0 0 0
FR 0 1 0 0 14.2 0
EX 0 1 21 0 1.0 0.0
EN
";
    let err = match nec_gui::solve::SweepJob::prepare(
        NETWORKED,
        14.0,
        14.4,
        0.1,
        nec_gui::solve::SolverKind::Mpie,
    ) {
        Ok(_) => panic!("preparing an MPIE sweep of a TL deck must fail"),
        Err(e) => e,
    };
    assert!(
        err.contains("TL"),
        "the refusal must name the offending card, got: {err}"
    );
    assert!(
        nec_gui::solve::SweepJob::prepare(
            NETWORKED,
            14.0,
            14.4,
            0.1,
            nec_gui::solve::SolverKind::Hallen
        )
        .is_ok(),
        "the same sweep must still prepare on the Hallén path"
    );
}

// ---------------------------------------------------------------------------
// Switching solver discards what the other solver produced
// ---------------------------------------------------------------------------
//
// The changelog and `docs/gui-guide.md` both promise "changing it clears solved
// results". These pin that promise. Before them, three of the five solved views
// survived the switch, so a Hallén pattern could sit beside an MPIE impedance
// with nothing on screen saying so — the exact frontend-disagreement the picker
// exists to prevent.

fn solved_on_hallen() -> AppState {
    let mut st = AppState::default();
    st.apply(&Message::Solve);
    deliver_solve(
        &mut st,
        Ok(nec_gui::solve::SolveResult {
            freq_mhz: 14.2,
            z_re: 8.0,
            z_im: -960.0,
            warnings: vec![],
            feed_tag: 1,
            feed_seg: 10,
            ..Default::default()
        }),
    );
    st
}

#[test]
fn switching_solver_clears_every_solved_view() {
    let mut st = AppState::default();
    // Put each view into a Done state the way its own task would.
    st.apply(&Message::Solve);
    deliver_solve(
        &mut st,
        Ok(nec_gui::solve::SolveResult {
            freq_mhz: 14.2,
            z_re: 8.0,
            z_im: -960.0,
            warnings: vec![],
            feed_tag: 1,
            feed_seg: 10,
            ..Default::default()
        }),
    );
    st.apply(&Message::RunPattern);
    deliver_pattern(&mut st, Ok(vec![]));
    st.apply(&Message::RunCurrents);
    deliver_currents(&mut st, Ok(vec![]));
    st.deck_warnings = vec!["a Hallén-era caveat".into()];

    assert!(matches!(st.phase, SolvePhase::Done(_)), "setup: solve done");
    assert!(
        matches!(st.pattern_phase, PatternPhase::Done(_)),
        "setup: pattern done"
    );
    assert!(
        matches!(st.currents_phase, CurrentsPhase::Done(_)),
        "setup: currents done"
    );

    st.apply(&Message::SolverSelected(nec_gui::solve::SolverKind::Mpie));

    assert!(matches!(st.phase, SolvePhase::Idle), "impedance survived");
    assert!(
        matches!(st.pattern_phase, PatternPhase::Idle),
        "the pattern survived the switch — it would sit beside an MPIE impedance"
    );
    assert!(
        matches!(st.currents_phase, CurrentsPhase::Idle),
        "the currents survived the switch"
    );
    assert!(
        st.deck_warnings.is_empty(),
        "the caveat strip survived: it is solver-dependent, so the leftover one \
         would tell a user who just picked MPIE to pick MPIE"
    );
    assert!(
        st.viewport.currents_ma.is_none() && st.viewport.grid.is_none(),
        "the 3-D viewport kept the other solver's currents or pattern grid"
    );
}

/// A task launched before the switch is still running, and its result must not
/// resurrect the view that was just discarded.
#[test]
fn an_in_flight_result_does_not_survive_a_solver_switch() {
    let mut st = AppState::default();
    st.apply(&Message::Solve); // task launched on Hallén
    let stale = st.current_solve_run().expect("Solve armed the pipeline");
    st.apply(&Message::SolverSelected(nec_gui::solve::SolverKind::Mpie));
    // ...and now the Hallén task completes, under ITS id.
    deliver_solve_as(
        &mut st,
        stale,
        Ok(nec_gui::solve::SolveResult {
            freq_mhz: 14.2,
            z_re: 8.0,
            z_im: -960.0,
            warnings: vec![],
            feed_tag: 1,
            feed_seg: 10,
            ..Default::default()
        }),
    );
    assert!(
        matches!(st.phase, SolvePhase::Idle),
        "an in-flight Hallén solve repopulated the panel under an MPIE picker"
    );
}

/// The streaming sweep is the worst case: it delivers many messages over many
/// seconds, and its accumulator used to start a fresh `Streaming` phase from
/// *any* state — so a discarded chart refilled point by point.
#[test]
fn an_in_flight_sweep_does_not_refill_a_discarded_chart() {
    let mut st = AppState::default();
    st.apply(&Message::RunSweep);
    let stale = st.current_sweep_run().expect("RunSweep armed the sweep");
    deliver_sweep_point(
        &mut st,
        nec_gui::solve::SweepPoint {
            freq_mhz: 14.2,
            z_re: 8.0,
            z_im: -960.0,
            ..Default::default()
        },
    );
    assert!(
        !st.sweep_points().is_empty(),
        "setup: the sweep is streaming"
    );

    st.apply(&Message::SolverSelected(nec_gui::solve::SolverKind::Mpie));
    assert!(st.sweep_points().is_empty(), "the switch cleared the chart");

    // The old sweep is still running and keeps sending — under ITS id, which is
    // the only way to express a stale completion now that ids cannot be faked.
    deliver_sweep_point_as(
        &mut st,
        stale,
        nec_gui::solve::SweepPoint {
            freq_mhz: 14.3,
            z_re: 8.0,
            z_im: -960.0,
            ..Default::default()
        },
    );
    deliver_sweep_caveats_as(&mut st, stale, vec!["a Hallén-era sweep caveat".into()]);
    assert!(
        st.sweep_points().is_empty(),
        "the discarded chart refilled with the other solver's points"
    );
    assert!(
        st.sweep_caveats.is_empty(),
        "the discarded sweep's caveats came back"
    );
}

/// Picking a solver must trigger the session save, like the chart-metric picker
/// beside it. Tested through the named predicate rather than the round-trip
/// alone: the field, the restore path and the round-trip all existed while the
/// choice was still discarded on quit, because the trigger was an untestable
/// line in `update` (FND-034's shape).
#[test]
fn picking_a_solver_triggers_the_session_save() {
    use nec_gui::app_state::persists_to_session;
    assert!(
        persists_to_session(&Message::SolverSelected(nec_gui::solve::SolverKind::Mpie)),
        "the solver picker must persist, as the metric picker beside it does"
    );
    assert!(
        persists_to_session(&Message::SweepMetricSelected(PlotMetric::ZMag)),
        "control: the analogous picker persists"
    );
    assert!(
        !persists_to_session(&Message::Solve),
        "control: running a solve is not a settings change"
    );
}

/// ...and it must refresh the caveat strip, which is solver-dependent now.
#[test]
fn picking_a_solver_refreshes_the_deck_caveats() {
    use nec_gui::app_state::refreshes_deck_warnings;
    assert!(
        refreshes_deck_warnings(&Message::SolverSelected(nec_gui::solve::SolverKind::Mpie)),
        "a stale strip would tell a user who just picked MPIE to pick MPIE"
    );
    assert!(
        refreshes_deck_warnings(&Message::Solve),
        "control: a solve still refreshes them"
    );
    assert!(
        !refreshes_deck_warnings(&Message::TabSelected(ActiveTab::Sweep)),
        "control: switching tabs does not re-read the deck"
    );
}

/// Picking a solver must be persisted, like the chart-metric picker beside it —
/// otherwise the canonical flow (open, switch to MPIE, solve, quit) reopens on
/// Hallén having silently discarded the choice.
#[test]
fn the_selected_solver_round_trips_through_a_session() {
    let mut st = solved_on_hallen();
    st.apply(&Message::SolverSelected(nec_gui::solve::SolverKind::Mpie));
    let session = nec_gui::session::Session::from_state(&st);
    let toml = session.to_toml().expect("serialize");
    let parsed = nec_gui::session::Session::from_toml(&toml).expect("parse");
    let mut restored = AppState::default();
    parsed.apply_to(&mut restored);
    assert_eq!(restored.solver, nec_gui::solve::SolverKind::Mpie);
}

/// The GUI's sweep range never reaches the deck's `FR` card, so the shared
/// `frequency_error` cannot see it — a sweep from -5 to +5 ran and plotted the
/// source voltage back at every point at or below 0 MHz (FND-056).
#[test]
fn a_gui_sweep_range_must_start_above_zero() {
    let mut st = AppState::default();
    st.sweep_start = "-5.0".into();
    st.sweep_end = "5.0".into();
    st.sweep_step = "0.5".into();
    let err = st
        .sweep_params()
        .expect_err("a sweep from -5 MHz must be refused");
    assert!(
        err.contains("positive frequency"),
        "the refusal must name the cause: {err}"
    );

    // Zero is refused for the same reason: the current goes to zero there.
    st.sweep_start = "0.0".into();
    assert!(
        st.sweep_params().is_err(),
        "a sweep from 0 MHz must be refused"
    );

    // Negative control: an ordinary range still parses. `end` moves too — it is
    // still 5.0 from the case above, and leaving it there would trip the
    // start < end check instead, making this control pass for the wrong reason.
    st.sweep_start = "14.0".into();
    st.sweep_end = "14.4".into();
    assert!(
        st.sweep_params().is_ok(),
        "an ordinary sweep range must parse"
    );
}

/// `parse::<f64>()` accepts "NaN", and every comparison against `NaN` is false —
/// so the ordering tests alone waved it straight through.
#[test]
fn a_gui_sweep_range_rejects_non_finite_fields() {
    let mut st = AppState::default();
    st.sweep_start = "14.0".into();
    st.sweep_end = "14.4".into();
    for bad in ["NaN", "inf", "-inf"] {
        st.sweep_step = bad.into();
        let err = st
            .sweep_params()
            .expect_err("a non-finite step must be refused");
        assert!(
            err.contains("finite"),
            "the refusal must name finiteness for {bad}: {err}"
        );
    }
}

/// ...and the same guard on the job itself, which is a separate entry point.
#[test]
fn a_sweep_job_refuses_a_range_starting_at_or_below_zero() {
    let deck = "GW 1 21 0 0 -5.2782 0 0 5.2782 0.001\nGE 0\nFR 0 1 0 0 14.2 0\n\
                EX 0 1 11 0 1.0 0.0\nEN\n";
    for start in [-5.0, 0.0] {
        assert!(
            nec_gui::solve::SweepJob::prepare(
                deck,
                start,
                5.0,
                0.5,
                nec_gui::solve::SolverKind::Hallen
            )
            .is_err(),
            "a job swept from {start} MHz must be refused"
        );
    }
    assert!(
        nec_gui::solve::SweepJob::prepare(
            deck,
            14.0,
            14.4,
            0.1,
            nec_gui::solve::SolverKind::Hallen
        )
        .is_ok(),
        "control: an ordinary range still prepares"
    );
}

/// FND-039: the caveat strip is where this defect was visible, so it is tested
/// there and not only at the producer. A deck with an unrecognised `EX` type used
/// to render as clean while typing and fail the moment Solve was pressed —
/// measured: `deck_warnings` returned `[]`, then
/// `EX: unknown excitation type (I1=9, ...)`.
#[test]
fn an_unrecognised_excitation_warns_while_typing_rather_than_at_solve() {
    const EX9: &str = "CM unrecognised EX type\nCE\nGW 1 21 0 0 -5.2782 0 0 5.2782 0.001\n\
                       GE 0\nFR 0 1 0 0 14.2 0\nEX 9 1 11 0 1.0 0.0\nEN\n";
    let w = nec_gui::solve::deck_warnings(EX9, nec_gui::solve::SolverKind::Hallen);
    assert!(
        w.iter().any(|m| m.contains("type 9")),
        "the strip must name the unrecognised type while typing: {w:?}"
    );

    // ...and the solve still refuses it. The caveat warns, it does not license.
    assert!(
        solve_deck_str(EX9, nec_gui::solve::SolverKind::Hallen).is_err(),
        "an unrecognised EX type must still refuse at solve"
    );

    // Negative control: an ordinary deck earns no such caveat, so the check is
    // not simply warning about every deck.
    let clean = nec_gui::solve::deck_warnings(DIPOLE_DECK, nec_gui::solve::SolverKind::Hallen);
    assert!(
        !clean
            .iter()
            .any(|m| m.contains("not a recognised excitation")),
        "a plain dipole must not be told its excitation is unrecognised: {clean:?}"
    );
}

/// FND-053: `compute_radiation_pattern` returns **directivity**. Over lossy
/// ground the CLI converts it to gain (PH9-CHK-003) and the GUI did not, so one
/// deck's pattern read as gain on one frontend and directivity on the other with
/// nothing saying which.
///
/// Measured on `corpus/dipole-gn2-near-ground-51seg.nec`: the CLI reported a peak
/// `GAIN_DB` of 0.2997, and the GUI reported **6.3355** — overstating gain by
/// 6.04 dB, which is the ground loss it was not accounting for. Both read 0.4678
/// since FND-158 (0.3654 after FND-156; CLI with `RP 0 37 1 1000 0 0 5 0`, the
/// GUI's grid), and 0.2776 since the surface wave is in the default solve (FND-526).
#[test]
fn the_gui_pattern_reports_gain_over_lossy_ground_as_the_cli_does() {
    let deck = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../corpus/dipole-gn2-near-ground-51seg.nec"
    ))
    .expect("corpus deck");

    let slice =
        nec_gui::solve::pattern_slice_deck_str(&deck, 0.0, nec_gui::solve::SolverKind::Hallen)
            .expect("pattern slice");
    let peak = slice
        .iter()
        .map(|p| p.gain_total_dbi)
        .fold(f64::MIN, f64::max);
    assert!(
        (peak - 0.2776).abs() < 0.01,
        "GUI peak {peak:.4} dBi must match the CLI's 0.2776; \
         6.34 would mean the ground loss is unaccounted for"
    );
}

/// FND-129: the GUI reaches the shared refusal, on BOTH of its entry points.
///
/// It calls `pre_solve_error` from two places — the solve path and the pattern
/// path — so one of them can lose the wiring while the other keeps it, which is
/// the shape of half the findings in this ledger.
#[test]
fn a_deck_with_two_current_sources_is_refused_on_both_gui_paths() {
    let deck = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../corpus/dipole-two-current-sources-freesp.nec"
    ))
    .expect("corpus deck");

    let solve = nec_gui::solve::solve_deck_str(&deck, nec_gui::solve::SolverKind::Hallen);
    let pattern =
        nec_gui::solve::pattern_slice_deck_str(&deck, 0.0, nec_gui::solve::SolverKind::Hallen);

    for (label, err) in [
        ("solve", solve.err()),
        ("pattern", pattern.err().map(|e| e.to_string())),
    ] {
        let msg = err.unwrap_or_else(|| panic!("the {label} path must refuse this deck"));
        assert!(
            msg.contains("2 current sources"),
            "the {label} path must give the shared reason, got: {msg}"
        );
    }
}

/// FND-305 on the GUI: two `EX 0` cards on one segment drive it with the last.
/// The solve path carries the override warning, and the pattern path's gain is
/// the one-card (0.5 V) deck's — normalised by the power the applied drive
/// delivers, not by one term per card. Z is drive-independent, so it is checked
/// only for agreement with the one-card deck, not as the discriminator.
#[test]
fn two_ex_cards_on_one_segment_drive_it_with_the_last_on_both_gui_paths() {
    let deck = |cards: &str| {
        format!("CE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\n{cards}FR 0 1 0 0 14.2 0\nEN\n")
    };
    let two = deck("EX 0 1 11 0 1 0\nEX 0 1 11 0 0.5 0\n");
    let half = deck("EX 0 1 11 0 0.5 0\n");
    let kind = nec_gui::solve::SolverKind::Hallen;
    let s_two = nec_gui::solve::solve_deck_str(&two, kind).expect("solves");
    let s_half = nec_gui::solve::solve_deck_str(&half, kind).expect("solves");
    assert!(
        (s_two.z_re - s_half.z_re).abs() < 1e-9 && (s_two.z_im - s_half.z_im).abs() < 1e-9,
        "{} {} vs {} {}",
        s_two.z_re,
        s_two.z_im,
        s_half.z_re,
        s_half.z_im
    );
    assert!(
        s_two
            .warnings
            .iter()
            .any(|w| w.contains("NEC-2 applies only the last")),
        "{:?}",
        s_two.warnings
    );
    assert!(
        !s_half
            .warnings
            .iter()
            .any(|w| w.contains("NEC-2 applies only the last")),
        "{:?}",
        s_half.warnings
    );
    let peak = |text: &str| {
        nec_gui::solve::pattern_slice_deck_str(text, 0.0, kind)
            .expect("pattern")
            .iter()
            .map(|p| p.gain_total_dbi)
            .fold(f64::MIN, f64::max)
    };
    let (g_two, g_half) = (peak(&two), peak(&half));
    assert!((g_two - g_half).abs() < 1e-9, "gain {g_two} vs {g_half}");
}

/// FND-305 (U3): a TL port on a segment two `EX` cards drive is refused on both
/// GUI paths — nec2c's answer there mixes the two drives, so there is none to
/// gate against.
#[test]
fn a_network_port_on_a_doubly_fed_segment_is_refused_on_both_gui_paths() {
    let deck = "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGW 2 21 1 0 -2.5 1 0 2.5 0.001\nGE 0\n\
                EX 0 1 11 0 1 0\nEX 0 1 11 0 0.5 0\nTL 1 11 2 11 50 0 0 0 0 0\n\
                FR 0 1 0 0 29.9 0\nEN\n";
    let kind = nec_gui::solve::SolverKind::Hallen;
    let solve = nec_gui::solve::solve_deck_str(deck, kind);
    let pattern = nec_gui::solve::pattern_slice_deck_str(deck, 0.0, kind);
    for (label, err) in [
        ("solve", solve.err()),
        ("pattern", pattern.err().map(|e| e.to_string())),
    ] {
        let msg = err.unwrap_or_else(|| panic!("the {label} path must refuse this deck"));
        assert!(
            msg.contains("TL/NT: a port on tag 1 segment 11"),
            "the {label} path must give the shared reason, got: {msg}"
        );
    }
    // Control: one card with the same line solves on both paths.
    let one = deck.replace("EX 0 1 11 0 1 0\n", "");
    nec_gui::solve::solve_deck_str(&one, kind).expect("one card solves");
    nec_gui::solve::pattern_slice_deck_str(&one, 0.0, kind).expect("one card's pattern");
}

/// FND-114 — the same gate for a CURRENT source, which the voltage-drive test
/// above cannot reach.
///
/// The gain correction divides by the power delivered into the feedpoints, and
/// that power was read from the excitation vector — which `apply_ex` leaves all
/// zeros for an `EX 4` drive. So `P_in` was exactly 0, `gain_correction_db`
/// declined, `unwrap_or(0.0)` swallowed it, and this view reported directivity
/// as gain. Measured before the fix: **6.3372 dBi here against the CLI's
/// 0.5590**, a 5.78 dB overstatement, on a deck differing from
/// `dipole-gn2-near-ground-51seg.nec` by its EX card alone.
///
/// The pin is ABSOLUTE, against the CLI's own number, deliberately. A test that
/// merely compared the two drives to each other would pass if the correction
/// were skipped for BOTH — and it would also be asserting something false, since
/// the two drives legitimately differ by ~0.26 dB here (that gap is FND-118,
/// which is about the solver, not this seam).
#[test]
fn the_gui_pattern_corrects_a_current_source_drive_as_the_cli_does() {
    let deck = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../corpus/dipole-ex4-gn2-near-ground-51seg.nec"
    ))
    .expect("corpus deck");

    let slice =
        nec_gui::solve::pattern_slice_deck_str(&deck, 0.0, nec_gui::solve::SolverKind::Hallen)
            .expect("pattern slice");
    let peak = slice
        .iter()
        .map(|p| p.gain_total_dbi)
        .fold(f64::MIN, f64::max);
    // Re-pinned 2026-08-30 (FND-118). This was 0.5590, the CLI's EX-4 gain when
    // the current drive had its own solver and disagreed with the voltage drive
    // by 6.5% over ground. A current source is now the voltage solve rescaled, so
    // the CLI answers 0.2997 here — the voltage-drive value — and the GUI must
    // still match it. What this test gates is unchanged: CLI-GUI parity on a
    // current-source deck over lossy ground, which is FND-114. FND-156 moved both
    // frontends to 0.3654 together, FND-158 to 0.4678 and the surface wave to 0.2776.
    assert!(
        (peak - 0.2776).abs() < 0.01,
        "GUI peak {peak:.4} dBi must match the CLI's 0.2776 for this current-source \
         deck; 6.34 would mean the ground loss is unaccounted for, which is exactly \
         what a current source used to do"
    );
}

/// The free-space control: an unloaded free-space pattern is still the textbook
/// ~2.15 dBi, so a correction with the wrong sign or magnitude fails here. The
/// correction applies over every ground since FND-200 (radiation efficiency of a
/// lossless deck is ~1, so it is ~0 dB here); the loaded test below is the one
/// that proves it is applied at all.
#[test]
fn a_free_space_pattern_is_not_shifted_by_the_ground_correction() {
    let deck = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../corpus/dipole-freesp-51seg.nec"
    ))
    .expect("corpus deck");
    let slice =
        nec_gui::solve::pattern_slice_deck_str(&deck, 0.0, nec_gui::solve::SolverKind::Hallen)
            .expect("pattern slice");
    let peak = slice
        .iter()
        .map(|p| p.gain_total_dbi)
        .fold(f64::MIN, f64::max);
    // A half-wave dipole in free space is ~2.15 dBi.
    assert!(
        (peak - 2.15).abs() < 0.3,
        "free-space peak {peak:.4} dBi is not the textbook ~2.15"
    );
}

/// FND-200 — a lossy load costs gain in free space too, in this view as in the
/// CLI. The correction was applied over a lossy finite ground only, so a λ/2
/// dipole with 100 Ω at its feed showed its directivity, 2.17 dBi, where nec2c
/// gives −1.20 (efficiency 45.89 %). Pinned absolutely against the CLI's
/// −1.1617 for the same deck (`apps/nec-cli/tests/gain_load_loss.rs`).
#[test]
fn the_gui_pattern_charges_a_lossy_load_in_free_space() {
    let deck = "CE\nGW 1 21 0 0 -0.25 0 0 0.25 .001\nGE 0\nLD 4 1 11 11 100 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 299.79 0\nEN\n";
    let slice =
        nec_gui::solve::pattern_slice_deck_str(deck, 0.0, nec_gui::solve::SolverKind::Hallen)
            .expect("pattern slice");
    let peak = slice
        .iter()
        .map(|p| p.gain_total_dbi)
        .fold(f64::MIN, f64::max);
    assert!(
        (peak - -1.1617).abs() < 0.005,
        "GUI peak {peak:.4} dBi must match the CLI's -1.1617 for this loaded dipole \
         (-1.2157 in the pulse basis, the default until FND-504); \
         2.17 would mean the load loss is unaccounted for"
    );
}

/// FND-033: a sweep that failed partway discarded every point it had already
/// computed. `SweepPhase::Failed` carried only the error, so 399 real answers
/// vanished at the moment the 400th failed — and #395's negative-resistance
/// caveat, which describes exactly those points, was left standing beside an
/// error with nothing to point at.
#[test]
fn a_failed_sweep_keeps_the_points_it_computed() {
    let mut st = AppState::default();
    st.apply(&Message::RunSweep);
    for f in [14.0_f64, 14.1, 14.2] {
        deliver_sweep_point(
            &mut st,
            nec_gui::solve::SweepPoint {
                freq_mhz: f,
                z_re: 70.0,
                z_im: 0.0,
                ..Default::default()
            },
        );
    }
    assert_eq!(st.sweep_points().len(), 3, "setup: three points streamed");

    deliver_sweep(&mut st, Err("solver blew up at 14.3".into()));

    assert!(matches!(st.sweep_phase, SweepPhase::Failed(..)));
    assert_eq!(
        st.sweep_points().len(),
        3,
        "the points computed before the failure must survive it"
    );
    // ...and the status says both what happened and how far it got.
    let status = st.sweep_status_text();
    assert!(status.contains("3 point"), "{status}");
    assert!(status.contains("blew up"), "{status}");
}

/// The negative control: a sweep that fails having computed nothing must not
/// claim partial results. Without this, "keep the points" could be satisfied by
/// inventing some.
#[test]
fn a_sweep_that_fails_immediately_reports_no_points() {
    let mut st = AppState::default();
    st.apply(&Message::RunSweep);
    deliver_sweep(&mut st, Err("could not prepare".into()));
    assert!(st.sweep_points().is_empty());
    let status = st.sweep_status_text();
    assert!(!status.contains("point("), "{status}");
}

// ---------------------------------------------------------------------------
// FND-115 / FND-116 — a completion belongs to ONE run
// ---------------------------------------------------------------------------
//
// Phase alone could not tell which. `SolvePhase::Solving` says *a* solve is in
// flight, so a superseded task's result was accepted as the current one's; the
// three viewport arms had no guard at all and silently undid a deliberate
// discard. Each test below supersedes a run and proves the STALE one is dropped
// while the CURRENT one lands — with different numbers per run, so acceptance is
// proven by content and not merely by phase kind.

/// The window that needs no solver switch at all.
///
/// Apply+Solve is ungated, so two clicks put two SAME-SOLVER tasks in flight.
/// A fix that discriminated on solver identity would pass every other test here
/// and still lose a result on this one.
#[test]
fn a_superseded_same_solver_solve_does_not_win() {
    let mut st = AppState::default();
    st.apply(&Message::DeckPathChanged("d.nec".into()));
    st.apply(&Message::Solve);
    let first = st.current_solve_run().expect("first solve armed");
    st.apply(&Message::Solve);
    let second = st.current_solve_run().expect("second solve armed");
    assert_ne!(first, second, "each launch must mint a distinct run");

    let result = |z_re: f64| nec_gui::solve::SolveResult {
        freq_mhz: 14.2,
        z_re,
        z_im: 0.0,
        warnings: vec![],
        feed_tag: 1,
        feed_seg: 26,
        ..Default::default()
    };
    // The superseded task finishes last, which is the case that used to win.
    deliver_solve_as(&mut st, second, Ok(result(74.0)));
    deliver_solve_as(&mut st, first, Ok(result(8.0)));
    match &st.phase {
        SolvePhase::Done(r) => assert!(
            (r.z_re - 74.0).abs() < 1e-9,
            "the current run's answer must stand, got {}",
            r.z_re
        ),
        other => panic!("expected Done from the current run, got {other:?}"),
    }
}

/// The sweep leg, which carries many messages and so had many ways to mix.
///
/// Every assertion here failed before the fix: the stale point seeded the new
/// run's accumulator, both streams appended into one vector, the stale caveat
/// landed in the new run's strip, and the stale `SweepStreamDone` finalized the
/// mixture as `Done`.
#[test]
fn a_superseded_sweep_stream_cannot_mix_into_the_current_one() {
    let pt = |freq_mhz: f64| nec_gui::solve::SweepPoint {
        freq_mhz,
        z_re: 50.0,
        z_im: 0.0,
        ..Default::default()
    };
    let mut st = AppState::default();
    st.apply(&Message::RunSweep);
    let a = st.current_sweep_run().expect("run A armed");
    deliver_sweep_point_as(&mut st, a, pt(14.0));

    st.apply(&Message::SolverSelected(nec_gui::solve::SolverKind::Mpie));
    st.apply(&Message::RunSweep);
    let b = st.current_sweep_run().expect("run B armed");
    assert_ne!(a, b);

    // A keeps sending. None of it may reach B.
    deliver_sweep_point_as(&mut st, a, pt(14.1));
    assert!(
        st.sweep_points().is_empty(),
        "a stale point must not seed the current run's accumulator: {:?}",
        st.sweep_points()
    );

    deliver_sweep_point_as(&mut st, b, pt(21.0));
    deliver_sweep_point_as(&mut st, a, pt(14.2));
    let freqs: Vec<f64> = st.sweep_points().iter().map(|p| p.freq_mhz).collect();
    assert_eq!(freqs, vec![21.0], "only run B's points may accumulate");

    deliver_sweep_caveats_as(&mut st, a, vec!["stale caveat".into()]);
    assert!(
        st.sweep_caveats.is_empty(),
        "a stale caveat must not land in the current run's strip: {:?}",
        st.sweep_caveats
    );

    deliver_sweep_done_as(&mut st, a);
    assert!(
        matches!(st.sweep_phase, SweepPhase::Streaming(..)),
        "a stale stream must not finalize the current run: {:?}",
        st.sweep_phase
    );

    deliver_sweep_done_as(&mut st, b);
    match &st.sweep_phase {
        SweepPhase::Done(pts) => assert_eq!(pts.len(), 1),
        other => panic!("run B must finalize its own stream, got {other:?}"),
    }
}

/// A stale sweep FAILURE must not move the current run to `Failed` either — the
/// error legs were guarded by the same kind-only predicate as the success ones.
#[test]
fn a_superseded_sweep_failure_does_not_fail_the_current_run() {
    let mut st = AppState::default();
    st.apply(&Message::RunSweep);
    let a = st.current_sweep_run().expect("run A armed");
    st.apply(&Message::SolverSelected(nec_gui::solve::SolverKind::Mpie));
    st.apply(&Message::RunSweep);

    deliver_sweep_as(&mut st, a, Err("stale failure".into()));
    assert!(
        matches!(st.sweep_phase, SweepPhase::Running(_)),
        "the current run must still be running, got {:?}",
        st.sweep_phase
    );
}

/// FND-116: a stale viewport currents solve silently undid the discard that a
/// solver switch had just performed, and switched the overlay back on.
#[test]
fn a_stale_viewport_currents_solve_cannot_undo_the_discard() {
    let deck = "CM\nCE\nGW 1 11 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let gc = nec_gui::solve::load_currents_str(deck, nec_gui::solve::SolverKind::Hallen)
        .expect("currents solve");

    let mut st = AppState::default();
    st.apply(&Message::LoadCurrents);
    let stale = st
        .current_viewport_currents_run()
        .expect("the viewport currents solve is armed");
    st.apply(&Message::SolverSelected(nec_gui::solve::SolverKind::Mpie));

    deliver_viewport_currents_as(&mut st, stale, Ok(gc));
    assert!(
        st.viewport.currents_ma.is_none(),
        "a discarded overlay must stay discarded"
    );
    assert!(
        !st.viewport.show_currents,
        "a stale completion must not switch the overlay back on"
    );
}

/// The deliberate ASYMMETRY, and the reason a blanket "orphan everything on
/// discard" would be wrong: geometry comes from the deck, not from a solve —
/// `load_geometry_path` does not even take a solver — so a load in flight across
/// a solver switch still delivers a valid result and must land.
#[test]
fn a_geometry_load_survives_a_solver_switch() {
    let deck = "CM\nCE\nGW 1 11 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let geo = nec_gui::solve::load_geometry_str(deck).expect("geometry");

    let mut st = AppState::default();
    st.apply(&Message::LoadGeometry);
    let run = st.current_geometry_run().expect("geometry load armed");
    st.apply(&Message::SolverSelected(nec_gui::solve::SolverKind::Mpie));

    deliver_geometry_as(&mut st, run, Ok(geo));
    assert!(
        st.viewport.scene.is_some(),
        "a solver switch must not orphan a geometry load: it is deck-derived"
    );
}

/// A superseded geometry load must still be dropped — including its FAILURE,
/// which blanked a good scene unconditionally.
#[test]
fn a_superseded_geometry_load_cannot_blank_a_good_scene() {
    let deck = "CM\nCE\nGW 1 11 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let geo = nec_gui::solve::load_geometry_str(deck).expect("geometry");

    let mut st = AppState::default();
    st.apply(&Message::LoadGeometry);
    let first = st.current_geometry_run().expect("first load armed");
    st.apply(&Message::LoadGeometry);
    let second = st.current_geometry_run().expect("second load armed");
    assert_ne!(first, second);

    deliver_geometry_as(&mut st, second, Ok(geo));
    assert!(st.viewport.scene.is_some(), "the current load lands");

    deliver_geometry_as(&mut st, first, Err("stale failure".into()));
    assert!(
        st.viewport.scene.is_some(),
        "a stale failure must not blank the scene the current load built"
    );
}

/// The SECOND discard site. Editing a wire clears the solved overlays exactly as
/// a solver switch does, and a completion in flight across the edit undid it just
/// the same.
#[test]
fn a_stale_currents_solve_cannot_survive_an_editor_edit() {
    let deck = "CM\nCE\nGW 1 11 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let gc = nec_gui::solve::load_currents_str(deck, nec_gui::solve::SolverKind::Hallen)
        .expect("currents solve");

    // Same fixture the existing editor-discard test uses.
    let mut st = loaded_editor();
    st.apply(&Message::LoadCurrents);
    let stale = st
        .current_viewport_currents_run()
        .expect("viewport currents armed");

    st.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Z1,
        value: "-3.0".into(),
    });

    deliver_viewport_currents_as(&mut st, stale, Ok(gc));
    assert!(
        st.viewport.currents_ma.is_none(),
        "an edit discards the overlay, and a stale solve must not restore it"
    );
}

/// FND-141: an edit that does not render retires the viewport's pending
/// completions too. They were cleared only when the edited deck rendered AND
/// its geometry loaded, so a half-typed coordinate left a currents solve armed
/// and its result was accepted over the edited document.
#[test]
fn an_invalid_edit_also_retires_a_viewport_solve_in_flight() {
    let deck = "CM\nCE\nGW 1 11 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let gc = nec_gui::solve::load_currents_str(deck, nec_gui::solve::SolverKind::Hallen)
        .expect("currents solve");

    let mut st = loaded_editor();
    st.apply(&Message::LoadCurrents);
    let stale = st
        .current_viewport_currents_run()
        .expect("viewport currents armed");

    st.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Z2,
        value: "not-a-number".into(),
    });
    assert!(
        st.editor.error.is_some(),
        "the edit must be the invalid kind for this test to mean anything"
    );

    deliver_viewport_currents_as(&mut st, stale, Ok(gc));
    assert!(
        st.viewport.currents_ma.is_none(),
        "a completion from before the edit must not land on the edited document"
    );
}

/// The pattern leg of FND-116, which had exactly the same missing guard as the
/// currents leg and the most visible symptom: the lobe is drawn *over* the
/// geometry, so a stale one reappearing is the hardest to miss and was the
/// easiest to mistake for a live result.
#[test]
fn a_stale_viewport_pattern_solve_cannot_undo_the_discard() {
    let deck = "CM\nCE\nGW 1 11 0 0 -5 0 0 5 0.001\nGE 0\nEX 0 1 6 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
    let ps = nec_gui::solve::pattern_grid_str(deck, nec_gui::solve::SolverKind::Hallen)
        .expect("pattern solve");

    let mut st = AppState::default();
    st.apply(&Message::LoadPattern3d);
    let stale = st
        .current_viewport_pattern_run()
        .expect("the viewport pattern solve is armed");
    st.apply(&Message::SolverSelected(nec_gui::solve::SolverKind::Mpie));

    deliver_viewport_pattern_as(&mut st, stale, Ok(ps));
    assert!(
        st.viewport.grid.is_none(),
        "a discarded pattern grid must stay discarded"
    );
    assert!(
        !st.viewport.show_pattern,
        "a stale completion must not switch the lobe overlay back on"
    );
    assert!(
        st.viewport.lobe.is_none(),
        "and it must not rebuild the lobe that the discard tore down"
    );
}

// ── FND-133: the editor pipelines reject completions an edit has retired ──────

/// A deck load in flight must not clobber edits made while it was loading.
///
/// This is the defect FND-133 names, and it is a SINGLE-run race: the user
/// clicks Load once, then edits. Run identity alone does not reject that
/// completion — nothing superseded the load, so it arrives carrying the
/// still-current id. What makes it stale is the edit, which is why the edit is
/// what retires the id.
#[test]
fn an_edit_retires_a_deck_load_still_in_flight() {
    let mut state = loaded_editor();
    // A second load is spawned (the user re-clicks Load, or switches deck).
    state.apply(&Message::EditDeckLoad);
    let run = state
        .current_edit_load_run()
        .expect("EditDeckLoad arms the load");

    // ...and while it is in flight, the user edits.
    state.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Z2,
        value: "7.5".into(),
    });
    assert!(state.editor.doc.dirty, "the edit landed");
    let edited = state.editor.doc.clone();

    // The load completes. It must be dropped whole.
    let fresh = load_model_doc_str(EDITOR_DECK).expect("parse doc");
    state.apply(&Message::EditDeckLoaded(run, Ok(fresh)));

    assert!(
        state.editor.doc.dirty,
        "a stale load marked the edited document clean by replacing it"
    );
    assert_eq!(
        state.editor.doc.to_deck_string(),
        edited.to_deck_string(),
        "a stale load overwrote the edited document — and reset the undo history with it"
    );
}

/// A deck write in flight must not mark a document clean that it never saw.
///
/// `DeckSaved(Ok)` calls `mark_saved()`. If the user edits during a slow write,
/// the bytes on disk do not contain that edit, so clearing the dirty flag tells
/// the user their work is saved when it is not — the one lie in this pipeline
/// that loses data silently.
#[test]
fn an_edit_retires_a_deck_write_still_in_flight() {
    let mut state = loaded_editor();
    state.apply(&Message::SaveDeck);
    let run = state
        .current_edit_save_run()
        .expect("SaveDeck arms the save");

    state.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Z2,
        value: "9.5".into(),
    });
    assert!(state.editor.doc.dirty, "the edit landed");

    state.apply(&Message::DeckSaved(run, Ok("/tmp/out.nec".into())));

    assert!(
        state.editor.doc.dirty,
        "the document was marked clean, but the write that finished did not contain the edit"
    );
}

/// Changing the deck path retires a load spawned for the old one.
///
/// Not symmetry with the solve pipelines, which deliberately do not do this: a
/// stale solve result is display-only and the next solve corrects it. A stale
/// editor document is an *input* to `SaveDeck`, which writes it to whatever
/// `deck_path` says now — so deck A's contents would overwrite file B.
#[test]
fn a_deck_path_change_retires_a_load_spawned_for_the_old_path() {
    let mut state = loaded_editor();
    let before = state.editor.doc.to_deck_string();

    state.apply(&Message::EditDeckLoad);
    let run = state
        .current_edit_load_run()
        .expect("EditDeckLoad arms the load");
    state.apply(&Message::DeckPathChanged("other.nec".into()));

    let other = load_model_doc_str(EDITOR_DECK_ALT).expect("parse alt doc");
    state.apply(&Message::EditDeckLoaded(run, Ok(other)));

    assert_eq!(
        state.editor.doc.to_deck_string(),
        before,
        "deck A's contents were delivered as the editor document for path B"
    );
}

/// Vars are an input to the load too, so a vars change retires it as well.
#[test]
fn a_vars_path_change_retires_a_load_spawned_for_the_old_vars() {
    let mut state = loaded_editor();
    let before = state.editor.doc.to_deck_string();

    state.apply(&Message::EditDeckLoad);
    let run = state
        .current_edit_load_run()
        .expect("EditDeckLoad arms the load");
    state.apply(&Message::VarsPathChanged("other.toml".into()));

    let other = load_model_doc_str(EDITOR_DECK_ALT).expect("parse alt doc");
    state.apply(&Message::EditDeckLoaded(run, Ok(other)));

    assert_eq!(state.editor.doc.to_deck_string(), before);
}

/// "Save as…" applies `DeckSaved` itself, with no preceding `SaveDeck`.
///
/// The guard drops any completion whose run the state does not own, so without
/// an id minted in the `BrowseSaveDeck` arm this whole path would silently stop
/// working — no status line, document never marked saved. Nothing else in this
/// suite drives that arm, which is exactly why the trap is worth a test.
#[test]
fn save_as_still_marks_the_document_saved() {
    let mut state = loaded_editor();
    state.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Z2,
        value: "4.5".into(),
    });
    assert!(state.editor.doc.dirty);

    // What main.rs does: apply BrowseSaveDeck, write the file, then report.
    state.apply(&Message::BrowseSaveDeck);
    let run = state
        .current_edit_save_run()
        .expect("BrowseSaveDeck must arm a save run, or Save-as loses its completion");
    state.apply(&Message::DeckSaved(run, Ok("/tmp/saved-as.nec".into())));

    assert!(
        !state.editor.doc.dirty,
        "Save as… must mark the document saved"
    );
    assert!(state.editor.save_status.contains("/tmp/saved-as.nec"));
}

/// An edit that does not even render still retires a pending completion.
///
/// `refresh_editor_preview` clears the editor ids above its `match`, not inside
/// its Ok/Ok arm — and since FND-141 the viewport legs are cleared there too. Typing passes
/// through invalid intermediate states constantly — a half-typed coordinate
/// fails `to_deck_string` — and an edit that cannot render is still an edit a
/// load would clobber and a save did not contain.
#[test]
fn an_invalid_edit_also_retires_a_load_in_flight() {
    let mut state = loaded_editor();
    state.apply(&Message::EditDeckLoad);
    let run = state
        .current_edit_load_run()
        .expect("EditDeckLoad arms the load");

    state.apply(&Message::EditWireField {
        row: 0,
        field: WireField::Z2,
        value: "not-a-number".into(),
    });
    assert!(
        state.editor.error.is_some(),
        "the edit must be the invalid kind for this test to mean anything"
    );

    let fresh = load_model_doc_str(EDITOR_DECK).expect("parse doc");
    state.apply(&Message::EditDeckLoaded(run, Ok(fresh)));

    assert!(
        state.editor.error.is_some(),
        "a stale load landed and cleared the error raised by an edit it did not contain"
    );
}

/// An undriven deck must not render as an all-zero current overlay.
///
/// The GUI had **no** no-`EX` check at all: the only one in the tree was a
/// validator declared inside the CLI's own `main`, so this frontend solved the
/// homogeneous system, got the zero vector, and drew it — coloured, with no
/// error and no caveat. Measured before the fix, on this deck:
/// `load_currents_str(NO_EX, Hallen) -> Ok, max_ma = 0e0`.
///
/// Only the currents view was measured that way. The pattern view is asserted
/// here because it shares `solve_for_currents`, not because a floor-value
/// reading was recorded for *this* deck — the `-999.99 dBi` figure in the
/// findings ledger belongs to FND-112's plane-wave deck, and transposing it to
/// this one would be inventing a measurement.
///
/// Three entry points, two seams: `load_currents_str` and `pattern_grid_str`
/// both go through `solve_for_currents`, `solve_deck_str` validates separately.
/// The GUI has further public entry points (`*_path` wrappers, `SweepJob`) that
/// this does not cover; a guard wired into only the one a test happened to call
/// is the FND-038 shape, which is why more than one is checked here rather than
/// a claim that all of them are.
#[test]
fn an_undriven_deck_is_refused_by_the_gui_currents_pattern_and_solve_paths() {
    const NO_EX: &str =
        "CM nothing drives this\nCE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nFR 0 1 0 0 14.2 0\nEN\n";
    use nec_gui::solve::SolverKind;

    let currents = nec_gui::solve::load_currents_str(NO_EX, SolverKind::Hallen);
    let pattern = nec_gui::solve::pattern_grid_str(NO_EX, SolverKind::Hallen);
    let impedance = nec_gui::solve::solve_deck_str(NO_EX, SolverKind::Hallen);

    for (name, err) in [
        ("currents", currents.err()),
        ("pattern", pattern.err()),
        ("impedance", impedance.err()),
    ] {
        let msg = err.unwrap_or_else(|| {
            panic!("{name}: a deck nothing drives must be refused, not rendered as zeros")
        });
        assert!(
            msg.contains("no EX card"),
            "{name}: the refusal must name the missing drive, got: {msg}"
        );
    }
}

/// The control for the test above, and the reason it cannot be satisfied by a
/// predicate that refuses everything: the same geometry with a drive still
/// solves, and a **receive** deck still solves too.
///
/// The second half matters more than it looks. "Refuse a deck with no driven
/// port" and "refuse a deck with no `EX` card" are easy to conflate, and the
/// first would silently un-ship the plane-wave receive capability these tabs
/// gained — currents and a pattern for an `EX 1` deck, which is what a receive
/// model is for.
#[test]
fn a_driven_deck_and_a_receive_deck_both_still_solve() {
    use nec_gui::solve::SolverKind;
    const DRIVEN: &str =
        "CM driven\nCE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
    const RECEIVE: &str =
        "CM receive\nCE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 1 1 11 0 90.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";

    let driven = nec_gui::solve::load_currents_str(DRIVEN, SolverKind::Hallen)
        .expect("a driven deck still solves");
    assert!(
        driven.currents_ma.iter().any(|c| *c > 1e-6),
        "driven deck produced no current"
    );

    let receive = nec_gui::solve::load_currents_str(RECEIVE, SolverKind::Hallen)
        .expect("a receive deck still solves for induced currents");
    assert!(
        receive.currents_ma.iter().any(|c| *c > 1e-6),
        "receive deck produced no induced current — the plane-wave capability regressed"
    );
}

/// A deck with no `FR` card is refused by both GUI solve seams, with the shared
/// sentence.
///
/// The GUI already refused it — that is not what changed. What changed is that
/// all four frontends now say the same thing: the CLI used to exit 0 in silence
/// on this deck, `fnec_py`'s `sweep_deck_str` returned `[]`, and the three that
/// did refuse used three different wordings (FND-070).
///
/// Both seams, because `solve_deck_str` and `solve_for_currents` read the
/// frequency independently — a fix wired into one is the FND-038 shape.
#[test]
fn a_deck_with_no_frequency_is_refused_by_both_gui_seams() {
    const NO_FR: &str =
        "CM no FR card\nCE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\nEN\n";
    use nec_gui::solve::SolverKind;

    for (name, err) in [
        (
            "impedance",
            nec_gui::solve::solve_deck_str(NO_FR, SolverKind::Hallen).err(),
        ),
        (
            "currents",
            nec_gui::solve::load_currents_str(NO_FR, SolverKind::Hallen).err(),
        ),
    ] {
        let msg = err.unwrap_or_else(|| panic!("{name}: a deck with no frequency must be refused"));
        assert!(
            msg.contains("no frequency to solve at"),
            "{name}: must use the shared sentence, got: {msg}"
        );
        // The GUI has no `--sweep-config`, so it must not advertise one.
        assert!(
            !msg.contains("--sweep-config"),
            "{name}: the GUI must not offer a remedy it does not have: {msg}"
        );
    }
}

/// FND-153: a deck loaded through a vars file is a template, and the document
/// holds one instantiation of it. Save would write `14.2` over `$FREQ`, so it is
/// refused — including through a save run a cancelled Save-as left armed —
/// while Save as… still writes, and rebinds the document to the plain file.
#[test]
fn a_template_loaded_with_vars_is_not_saved_over() {
    let mut state = AppState::default();
    let doc = load_model_doc_str(EDITOR_DECK).expect("parse doc");
    state.apply(&Message::DeckPathChanged(LOADED_FROM.into()));
    state.apply(&Message::VarsPathChanged("/tmp/fnec-vars.toml".into()));
    state.apply(&Message::EditDeckLoad);
    let run = state.current_edit_load_run().expect("load armed");
    state.apply(&Message::EditDeckLoaded(run, Ok(doc)));
    assert!(state.editor.from_template);

    // A cancelled Save-as leaves a run armed; the target must still be withheld.
    state.apply(&Message::BrowseSaveDeck);
    state.apply(&Message::SaveDeck);
    assert_eq!(
        state.save_target(),
        None,
        "the template must not be a Save target"
    );
    assert!(
        state.editor.save_status.contains("vars file"),
        "{}",
        state.editor.save_status
    );

    // Save as… writes an instantiated copy; the document belongs to it now.
    state.apply(&Message::BrowseSaveDeck);
    let run = state.current_edit_save_run().expect("save-as armed");
    state.apply(&Message::DeckSaved(
        run,
        Ok("/tmp/fnec-instance.nec".into()),
    ));
    assert!(!state.editor.from_template);
    assert_eq!(state.save_target(), Some("/tmp/fnec-instance.nec"));
}

/// The control: without a vars file, Save targets the loaded file as before.
#[test]
fn a_deck_loaded_without_vars_is_saved_in_place() {
    let state = loaded_editor();
    assert!(!state.editor.from_template);
    assert_eq!(state.save_target(), Some(LOADED_FROM));
}

/// `Save` writes to the file the document was loaded from, not to whatever the
/// deck-path box currently says.
///
/// The defect (FND-103): the path box is global chrome, editable on the Editor
/// tab itself, and `spawn_save` cloned it live. Load deck A, retype the box to B
/// without loading it, click Save — and A's text truncated B. Ordinary click
/// sequence, default config, an unrelated file destroyed.
///
/// The assertion is on `save_target()` rather than on a written file because the
/// write happens in the binary's `Task`. Extracting that decision into the
/// reducer is half the fix: the defect lived in the one place the suite could
/// not look, under a comment claiming it wrote "back over the loaded path".
#[test]
fn save_targets_the_loaded_file_not_the_retyped_path() {
    let mut state = loaded_editor();
    assert_eq!(
        state.save_target(),
        Some(LOADED_FROM),
        "a load must bind the document to the file it came from"
    );

    state.apply(&Message::DeckPathChanged(
        "/tmp/fnec-unrelated-B.nec".into(),
    ));
    assert_eq!(
        state.deck_path, "/tmp/fnec-unrelated-B.nec",
        "the chrome follows the user's typing"
    );
    assert_eq!(
        state.save_target(),
        Some(LOADED_FROM),
        "but the document still belongs to the file it was loaded from — this is \
         the truncation FND-103 caused"
    );
}

/// "Save as…" rebinds the document, so the next plain `Save` goes to the new
/// file.
///
/// Not in the FND-103 row; found by measuring it. `BrowseSaveDeck` wrote the
/// file and marked the document clean but bound nothing, so after saving as C a
/// later `Save` went back to the previous file — which no editor does.
#[test]
fn save_as_rebinds_the_document_to_the_new_file() {
    let mut state = loaded_editor();
    state.apply(&Message::BrowseSaveDeck);
    let run = state
        .current_edit_save_run()
        .expect("Save as… arms a save run");
    state.apply(&Message::DeckSaved(
        run,
        Ok("/tmp/fnec-saved-as-C.nec".into()),
    ));

    assert_eq!(
        state.save_target(),
        Some("/tmp/fnec-saved-as-C.nec"),
        "after Save as… the document belongs to the new file"
    );
    assert!(
        !state.editor.doc.dirty,
        "and is clean, as it already was before this change"
    );
}

/// A load retires a save still in flight, so a completed save cannot rebind a
/// document it was not written from.
///
/// The risk is real: run identity rejects a *superseded* run, and a save spawned
/// for file A is not superseded by a **load**. Save A is armed, the user loads
/// deck B, the load lands and binds the document to B, and then the older
/// `DeckSaved(Ok(A))` arrives — if it were accepted it would rebind B's document
/// to A, putting B's text one click of Save away from overwriting A. FND-103
/// again, one load later.
///
/// **It is already prevented, and not by this change.** The design review
/// predicted this hole; sabotage showed it does not exist. An accepted load ends
/// by calling `refresh_editor_preview()`, which clears both run ids
/// unconditionally (FND-133/#445) — so an explicit clear added to the load arm
/// changed nothing and was removed. What this test adds is coverage of the
/// **load** path for that mechanism, where
/// `an_edit_retires_a_deck_write_still_in_flight` covers the edit path: removing
/// the clear from `refresh_editor_preview` fails both.
#[test]
fn a_completed_load_retires_a_save_still_in_flight() {
    let mut state = loaded_editor();
    state.apply(&Message::SaveDeck);
    let stale_save = state
        .current_edit_save_run()
        .expect("SaveDeck arms the save");

    // The user points at another deck and loads it before the write finishes.
    state.apply(&Message::DeckPathChanged("/tmp/fnec-deck-B.nec".into()));
    state.apply(&Message::EditDeckLoad);
    let load = state
        .current_edit_load_run()
        .expect("EditDeckLoad arms the load");
    let doc_b = load_model_doc_str(EDITOR_DECK_ALT).expect("parse alt doc");
    state.apply(&Message::EditDeckLoaded(load, Ok(doc_b)));
    assert_eq!(
        state.save_target(),
        Some("/tmp/fnec-deck-B.nec"),
        "the load binds the document to its own file"
    );

    // The write for the PREVIOUS document now completes.
    state.apply(&Message::DeckSaved(stale_save, Ok(LOADED_FROM.into())));
    assert_eq!(
        state.save_target(),
        Some("/tmp/fnec-deck-B.nec"),
        "a save that completed for the previous document must not rebind this one"
    );
}

/// A document with no file refuses to plain-`Save` rather than guessing.
///
/// Unreachable in the shipped UI today — Save exists only once a deck is loaded,
/// and only an accepted load sets that — so this is a guard for the future "New
/// deck" button. It matters because the tempting fallback, "use `deck_path`", is
/// the defect: `to_deck_string()` succeeds on an empty document, so the fallback
/// would truncate whatever path was typed to an empty deck.
#[test]
fn a_document_with_no_file_refuses_to_save() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged(
        "/tmp/fnec-typed-but-never-loaded.nec".into(),
    ));
    assert_eq!(
        state.save_target(),
        None,
        "nothing was ever loaded or saved"
    );

    state.apply(&Message::SaveDeck);
    assert!(
        state.current_edit_save_run().is_none(),
        "no save may be armed for a document with no file"
    );
    assert!(
        state.editor.save_status.contains("Save as"),
        "and the user is told what to do instead: {}",
        state.editor.save_status
    );
}

/// A sweep that fails partway shows its kept points in the table, not just in
/// the chart.
///
/// `sweep_points()` matches `Streaming | Done | Failed`; `sorted_sweep_rows()`
/// matched only `Streaming | Done`. Two phase matches over one phase enum, one
/// of them missing an arm — so on a mid-sweep failure the chart, the cursor
/// readout and the status line all showed the points that had been computed
/// while the table below them showed headers and nothing (FND-099).
///
/// The points are deliberately preserved into `Failed(e, kept)` — that was
/// FND-033's fix — so the table was discarding data the state had kept on
/// purpose.
#[test]
fn a_failed_sweep_still_lists_the_points_it_computed() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("/tmp/fnec-sweep.nec".into()));
    state.apply(&Message::RunSweep);

    for (freq_mhz, z_re, z_im) in [(14.0, 70.0, -2.0), (14.5, 72.0, 1.0)] {
        deliver_sweep_point(
            &mut state,
            SweepPoint {
                freq_mhz,
                z_re,
                z_im,
                ..Default::default()
            },
        );
    }
    deliver_sweep(&mut state, Err("solver gave up at 15.0 MHz".into()));

    assert!(
        matches!(state.sweep_phase, SweepPhase::Failed(_, _)),
        "fixture must reach the Failed phase: {:?}",
        state.sweep_phase
    );
    assert_eq!(
        state.sweep_points().len(),
        2,
        "the phase keeps the points it computed"
    );
    assert_eq!(
        state.sorted_sweep_rows().len(),
        2,
        "and the table must show them — a chart with points above an empty table \
         is the defect"
    );
    // The two views cannot disagree about which points exist.
    assert_eq!(
        state.sorted_sweep_rows().len(),
        state.sweep_points().len(),
        "the table and the chart must draw from the same set"
    );
}

/// FND-180: a deck with two faults names the same one on every frontend. The GUI
/// built the excitation before its refusals, so crossing wires with a feed on a
/// segment that does not exist reported the missing segment, where the CLI and
/// the worker report the geometry.
#[test]
fn a_deck_with_two_faults_names_the_geometry_first() {
    const DECK: &str = "CE\nGW 1 11 -5 0 0 5 0 0 0.001\nGW 2 11 0 -5 0 0 5 0 0.001\nGE\n\
                        EX 0 1 999 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    let solve = solve_deck_str(DECK, nec_gui::solve::SolverKind::Hallen)
        .expect_err("the deck must be refused");
    assert!(solve.contains("intersecting"), "Solve tab: {solve}");
    let currents = nec_gui::solve::load_currents_str(DECK, nec_gui::solve::SolverKind::Hallen)
        .expect_err("the deck must be refused");
    assert!(
        currents.contains("intersecting"),
        "Currents tab: {currents}"
    );
}

/// FND-282 at the GUI's solve entry: tag 0 names an absolute segment number, as
/// NEC-2 reads it. `EX 0 0 32` on two 21-segment dipoles is wire 2's 11th (nec2c
/// 22.282 + j60.142 for both) and the result says so; `LD 4 0 11 11` loads one
/// segment, the tagged card's, on Hallén and the MPIE alike.
#[test]
fn solve_deck_str_reads_tag_zero_as_an_absolute_segment() {
    let two = |cards: &str| {
        format!(
            "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\nGW 2 21 1 0 -2.5 1 0 2.5 0.001\nGE 0\n{cards}FR 0 1 0 0 29.9 0\nEN\n"
        )
    };
    for kind in [
        nec_gui::solve::SolverKind::Hallen,
        nec_gui::solve::SolverKind::Mpie,
    ] {
        let abs = solve_deck_str(&two("EX 0 0 32 0 1 0\n"), kind).expect("EX 0 0 32 solves");
        let tagged = solve_deck_str(&two("EX 0 2 11 0 1 0\n"), kind).expect("EX 0 2 11 solves");
        assert_eq!((abs.feed_tag, abs.feed_seg), (2, 11), "{kind:?}");
        assert!(
            (abs.z_re - tagged.z_re).abs() < 1e-9 && (abs.z_im - tagged.z_im).abs() < 1e-9,
            "{kind:?}: EX 0 0 32 {} + j{} vs EX 0 2 11 {} + j{}",
            abs.z_re,
            abs.z_im,
            tagged.z_re,
            tagged.z_im
        );
        let ld = |tag: u32| {
            solve_deck_str(
                &two(&format!("EX 0 1 11 0 1 0\nLD 4 {tag} 11 11 0 1000\n")),
                kind,
            )
            .expect("loaded deck solves")
        };
        let (a, b) = (ld(0), ld(1));
        assert!(
            (a.z_re - b.z_re).abs() < 1e-9 && (a.z_im - b.z_im).abs() < 1e-9,
            "{kind:?}: LD 4 0 11 11 {} + j{} vs LD 4 1 11 11 {} + j{}",
            a.z_re,
            a.z_im,
            b.z_re,
            b.z_im
        );
    }
}

// ── FND-290 / FND-297 c: the sweep validates the frequencies it runs ─────────

/// The corpus reference dipole (`corpus/dipole-freesp-51seg.nec`) with the `FR`
/// card given by the caller.
fn reference_dipole(fr: &str) -> String {
    format!("CE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 26 0 1.0 0.0\n{fr}EN\n")
}

/// FND-290: `SweepJob::prepare` asked `pre_solve_error`, which reads the deck's
/// `FR` — a card the sweep replaces. A deck whose `FR` is −5 MHz was refused
/// ("FR: -5 MHz is not a usable frequency") although the sweep never runs it;
/// `fnec --sweep-config` solves the same deck (FND-210).
///
/// Gated against nec2c 1.3.1 absolutely, on the same dipole with
/// `FR 0 2 0 0 14.2 0.1` and `XQ`: 79.348 + j46.223 at 14.2 MHz and
/// 81.150 + j57.026 at 14.3 MHz, within the tolerance the corpus states for this
/// deck against nec2c (`ExternalR_absolute_ohm` 2.0, `ExternalX_absolute_ohm`
/// 8.0 in `corpus/reference-results.json`). And the swept points equal those of
/// the same deck whose own `FR` is usable — a route-consistency check, not a
/// second oracle: the replaced card must not change what is solved.
#[test]
fn a_gui_sweep_does_not_refuse_a_deck_for_the_fr_it_replaces() {
    use nec_gui::solve::{SolverKind, SweepJob};
    let job = SweepJob::prepare(
        &reference_dipole("FR 0 1 0 0 -5 0\n"),
        14.2,
        14.3,
        0.1,
        SolverKind::Hallen,
    )
    .unwrap_or_else(|e| panic!("the deck's FR is replaced by the sweep, yet: {e}"));
    assert_eq!(job.freqs_mhz().len(), 2, "{:?}", job.freqs_mhz());
    let control = SweepJob::prepare(
        &reference_dipole("FR 0 1 0 0 14.2 0\n"),
        14.2,
        14.3,
        0.1,
        SolverKind::Hallen,
    )
    .expect("control deck prepares");
    let nec2c = [(79.348, 46.223), (81.150, 57.026)];
    for (i, &f) in job.freqs_mhz().iter().enumerate() {
        let p = job.solve_at(f).expect("the swept point solves");
        let c = control.solve_at(f).expect("the control point solves");
        assert!(
            (p.z_re - c.z_re).abs() <= 1e-9 * c.z_re.abs()
                && (p.z_im - c.z_im).abs() <= 1e-9 * c.z_im.abs(),
            "{f} MHz: {} + j{} vs the usable-FR deck's {} + j{}",
            p.z_re,
            p.z_im,
            c.z_re,
            c.z_im
        );
        let (r, x) = nec2c[i];
        assert!(
            (p.z_re - r).abs() < 2.0 && (p.z_im - x).abs() < 8.0,
            "{f} MHz: {} + j{} vs nec2c {r} + j{x}",
            p.z_re,
            p.z_im
        );
    }
}

/// FND-290's other half: a line exactly λ/2 long at 30 MHz has no admittance
/// matrix there. With the deck's `FR` at 29.9 MHz, `prepare` asked only 29.9,
/// accepted the sweep 29.9 … 30.0, solved 29.9 and failed mid-sweep at 30.0.
/// The CLI refuses the same list up front, and now the GUI does too — naming the
/// frequency and that it came from the sweep, not the deck.
#[test]
fn a_gui_sweep_refuses_up_front_a_line_unbuildable_at_a_swept_frequency() {
    use nec_gui::solve::{SolverKind, SweepJob};
    const TL_HALF_WAVE_AT_30: &str = "CE\nGW 1 21 0 0 -2.5 0 0 2.5 0.001\n\
        GW 2 21 1 0 -2.5 1 0 2.5 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\n\
        TL 1 11 2 11 50 4.996540966666667 0 0 0 0\nFR 0 1 0 0 29.9 0\nEN\n";
    let err = match SweepJob::prepare(TL_HALF_WAVE_AT_30, 29.9, 30.0, 0.1, SolverKind::Hallen) {
        Err(e) => e,
        Ok(job) => panic!(
            "a sweep reaching 30 MHz must be refused before it starts; prepared {:?}",
            job.freqs_mhz()
        ),
    };
    assert!(
        err.contains("TL 1 11 2 11") && err.contains("half a wavelength"),
        "{err}"
    );
    assert!(
        err.contains("at 30 MHz, from the sweep"),
        "the refusal must say which frequency and where it came from: {err}"
    );
    // Negative control: the sweep that stops short of 30 MHz is fine — the
    // refusal is about the swept frequency, not the deck. One point (D5).
    let ok = SweepJob::prepare(TL_HALF_WAVE_AT_30, 29.9, 29.9, 0.1, SolverKind::Hallen)
        .unwrap_or_else(|e| panic!("29.9 MHz alone must prepare: {e}"));
    assert_eq!(ok.freqs_mhz(), &[29.9]);
    ok.solve_at(29.9).expect("29.9 MHz solves");
}

/// D5: a sweep whose start equals its end is one point, as `--sweep-config`
/// always allowed; the GUI refused it ("must be less than end") in both the tab
/// and the job. A start above the end is still refused in both.
#[test]
fn a_one_point_gui_sweep_is_allowed_in_the_tab_and_the_job() {
    use nec_gui::solve::{SolverKind, SweepJob};
    let mut st = AppState::default();
    st.sweep_start = "14.2".into();
    st.sweep_end = "14.2".into();
    st.sweep_step = "0.1".into();
    assert_eq!(st.sweep_params(), Ok((14.2, 14.2, 0.1)));
    let job = SweepJob::prepare(
        &reference_dipole("FR 0 1 0 0 14.2 0\n"),
        14.2,
        14.2,
        0.1,
        SolverKind::Hallen,
    )
    .expect("a one-point sweep prepares");
    assert_eq!(job.freqs_mhz(), &[14.2]);
    // Negative controls: start above end, in both.
    st.sweep_start = "14.3".into();
    let err = st.sweep_params().expect_err("start above end is refused");
    assert!(
        err.contains("start (14.3)") && err.contains("end (14.2)"),
        "{err}"
    );
    assert!(SweepJob::prepare(
        &reference_dipole("FR 0 1 0 0 14.2 0\n"),
        14.3,
        14.2,
        0.1,
        SolverKind::Hallen
    )
    .is_err());
}

/// FND-316: a step below the range's resolution is refused by name in both the
/// tab and the job, which share one message.
#[test]
fn a_gui_sweep_step_below_the_resolution_is_refused_in_the_tab_and_the_job() {
    use nec_gui::solve::{SolverKind, SweepJob};
    let mut st = AppState::default();
    st.sweep_start = "1000".into();
    st.sweep_end = "1000.000000000001".into();
    st.sweep_step = "1e-13".into();
    let err = st.sweep_params().expect_err("refused in the tab");
    assert!(err.contains("below the resolution"), "{err}");
    let err = SweepJob::prepare(
        &reference_dipole("FR 0 1 0 0 14.2 0\n"),
        1000.0,
        1000.000000000001,
        1e-13,
        SolverKind::Hallen,
    )
    .err()
    .expect("refused in the job");
    assert!(
        err.contains("step_mhz (0.0000000000001)") && err.contains("below the resolution"),
        "{err}"
    );
}

/// FND-297 c: the sweep expands its range through the shared expander, so the
/// GUI and `--sweep-config` give one range the same points — `start + i·step`,
/// the `FR` card's derivation — including where floating point is hostile:
/// `1000 … 1000.001 by 1e-7` is 10 001 points (the old accumulating loop's
/// endpoint depended on rounding drift), and `29.9 … 30.0 by 0.1` is two.
#[test]
fn the_gui_sweep_expands_a_range_as_the_shared_expander_does() {
    use nec_gui::solve::{SolverKind, SweepJob};
    let deck = reference_dipole("FR 0 1 0 0 14.2 0\n");
    for (start, end, step, n) in [
        (29.9, 30.0, 0.1, 2),
        (0.1, 0.3, 0.1, 3),
        (1000.0, 1000.001, 1e-7, 10_001),
    ] {
        let job = SweepJob::prepare(&deck, start, end, step, SolverKind::Hallen)
            .unwrap_or_else(|e| panic!("{start} … {end} by {step}: {e}"));
        let want: Vec<f64> = (0..n).map(|i| start + step * i as f64).collect();
        assert_eq!(
            job.freqs_mhz(),
            want.as_slice(),
            "{start} … {end} by {step}"
        );
        assert_eq!(
            job.freqs_mhz(),
            nec_solver::linear_range_mhz(start, end, step)
                .expect("expands")
                .as_slice()
        );
    }
}

/// FND-290's sibling in the same job: the negative-resistance caveat priced the
/// deck's loads at the deck's `FR` frequencies. A deck with no `FR` — which a
/// sweep supplies frequencies for — therefore had no loads at all, and a
/// feedpoint made negative by its own −200 Ω load was not attributed to it.
#[test]
fn a_swept_negative_load_is_named_even_when_the_deck_has_no_fr() {
    use nec_gui::solve::{SolverKind, SweepJob};
    let deck = "CE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 26 0 1.0 0.0\n\
                LD 4 1 26 26 -200 0\nEN\n";
    let job = SweepJob::prepare(deck, 14.2, 14.2, 0.1, SolverKind::Hallen)
        .unwrap_or_else(|e| panic!("an FR-less deck sweeps: {e}"));
    let p = job.solve_at(14.2).expect("solves");
    assert!(p.z_re < 0.0, "the load must make R negative: {}", p.z_re);
    let caveat = job
        .negative_resistance_caveat(&[p])
        .expect("a negative swept R is caveated");
    assert!(
        caveat.contains("a load in this run has negative resistance"),
        "{caveat}"
    );
}

/// FND-428: every view that reads the deck's own `FR` solves its first point. On
/// a several-point card the strip says which, of how many, and where the rest
/// are; the pattern, currents and 3-D status lines name the frequency; a sweep's
/// strip (its own range) and a one-point card say nothing; and a card past the
/// expansion cap names its full count without the CLI's truncation sentence.
#[test]
fn a_several_point_fr_card_is_named_on_every_single_frequency_view() {
    use nec_gui::solve::{
        deck_warnings, deck_warnings_at, load_currents_str, pattern_grid_str, SolverKind,
    };
    let deck = |fr: &str| DIPOLE_DECK.replace("FR 0 1 0 0 14.2 0.0", fr);
    let five = deck("FR 0 5 0 0 14.2 1.0");
    let note = |ws: &[String]| -> Vec<String> {
        ws.iter()
            .filter(|w| w.contains("the first of the FR card's"))
            .cloned()
            .collect()
    };

    // The strip (every tab), once, with the frequency, the count and the remedy.
    let strip = note(&deck_warnings(&five, SolverKind::Hallen));
    assert_eq!(strip.len(), 1, "{strip:?}");
    let n = &strip[0];
    assert!(n.contains("the Solve, Currents and Pattern views"), "{n}");
    assert!(n.contains("14.2 MHz") && n.contains("5 points"), "{n}");
    assert!(n.contains("Sweep tab") && n.contains("`fnec`"), "{n}");
    assert!(!n.contains("solves every point"), "{n}");

    // The Solve tab's own warnings carry it once (through `validate_deck`).
    let r = solve_deck_str(&five, SolverKind::Hallen).expect("solves");
    assert_eq!(note(&r.warnings).len(), 1, "{:?}", r.warnings);
    assert!((r.freq_mhz - 14.2).abs() < 1e-9);

    // A sweep's strip describes its own range: no note.
    let hz = [14.0e6, 14.5e6];
    let swept = deck_warnings_at(
        &five,
        SolverKind::Hallen,
        nec_solver::validate::RunFrequencies::Given {
            hz: &hz,
            source: "the sweep",
        },
    );
    assert!(note(&swept).is_empty(), "{swept:?}");

    // Controls: one point; an earlier several-point card superseded by a
    // one-point card (the governing card is counted, not the first).
    for one in [
        deck("FR 0 1 0 0 14.2 0"),
        deck("FR 0 5 0 0 14.2 1.0\nFR 0 1 0 0 14.2 0"),
    ] {
        let ws = deck_warnings(&one, SolverKind::Hallen);
        assert!(note(&ws).is_empty(), "{ws:?}");
    }

    // Past the expansion cap: the card's own count, no truncation sentence.
    let huge = deck("FR 0 100001 0 0 14.2 0.0001");
    let ws = deck_warnings(&huge, SolverKind::Hallen);
    let n = note(&ws);
    assert_eq!(n.len(), 1, "{ws:?}");
    assert!(n[0].contains("100001 points"), "{n:?}");
    assert!(!ws.iter().any(|w| w.contains("only the first")), "{ws:?}");

    // The status lines name the frequency solved.
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("foo.nec".into()));
    state.apply(&Message::RunPattern);
    let pts = pattern_slice_deck_str(&five, 0.0, SolverKind::Hallen).expect("pattern");
    deliver_pattern(&mut state, Ok(pts));
    let s = state.pattern_status_text();
    assert!(s.contains("14.200 MHz"), "{s}");
    state.apply(&Message::RunCurrents);
    let pts = current_distribution_deck_str(&five, SolverKind::Hallen).expect("currents");
    deliver_currents(&mut state, Ok(pts));
    let s = state.currents_status_text();
    assert!(s.contains("14.200 MHz"), "{s}");
    state.apply(&Message::LoadCurrents);
    let id = state.viewport.pending_currents.expect("in flight");
    let gc = load_currents_str(&five, SolverKind::Hallen).expect("3-D currents");
    state.apply(&Message::CurrentsSolved(id, Ok(gc)));
    assert!(
        state.viewport.status.contains("14.200 MHz"),
        "{}",
        state.viewport.status
    );
    state.apply(&Message::LoadPattern3d);
    let id = state.viewport.pending_pattern.expect("in flight");
    let ps = pattern_grid_str(&five, SolverKind::Hallen).expect("3-D pattern");
    state.apply(&Message::Pattern3dComplete(id, Ok(ps)));
    assert!(
        state.viewport.status.contains("14.200 MHz"),
        "{}",
        state.viewport.status
    );

    // Every view that solves the deck's first point refreshes the strip.
    for m in [
        Message::Solve,
        Message::RunPattern,
        Message::RunCurrents,
        Message::LoadCurrents,
        Message::LoadPattern3d,
    ] {
        assert!(nec_gui::app_state::refreshes_deck_warnings(&m), "{m:?}");
    }
}
