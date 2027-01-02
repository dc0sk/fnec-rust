// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Application state machine — no iced dependency, fully testable in headless
//! environments.
//!
//! The iced binary wraps [`AppState`] and calls [`AppState::apply`] from its
//! `update` function.  Integration tests call it directly without a display.

use crate::solve::{CurrentPoint, PatternPoint, SolveResult, SweepPoint};
use crate::starter::Choice;

/// Active view tab.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum ActiveTab {
    /// Single-frequency solve (existing deck view).
    #[default]
    Solve,
    /// Frequency-range sweep.
    Sweep,
    /// 2-D elevation-plane radiation pattern.
    Pattern,
    /// Segment current-distribution bar chart.
    Currents,
    /// Visual wire (GW) editor with live 3-D preview (GUI-CHK-007).
    Editor,
    /// GPU 3-D viewport (GUI redesign — `docs/gui-redesign-plan.md`).
    Viewport,
}

/// Identifies one launched background run.
///
/// Every completion message carries the id of the run that produced it, and the
/// reducer accepts it only if that id is still the one the pipeline is waiting
/// for. Phase alone could not do this: `SolvePhase::Solving(_)` says *a* run is in
/// flight, not *which*, so a superseded task's result was accepted as the
/// current one's (FND-115/FND-116).
///
/// **The inner value is private on purpose.** Ids are minted only by
/// [`AppState::mint_run`], so neither the binary nor a test can fabricate a
/// stamp — a test that hardcoded an id would not compile, and must instead read
/// the real one back through an accessor. That makes "the test used the id the
/// state actually issued" a compiler-checked property rather than a review one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RunId(u64);

/// Current phase of the single-frequency solver pipeline.
#[derive(Debug, Default, Clone, PartialEq)]
pub enum SolvePhase {
    /// No solve has been attempted yet (or deck path was just changed).
    #[default]
    Idle,
    /// A solve is running asynchronously, and this is which one.
    ///
    /// The id lives *in* the phase rather than beside it: one fact, one place.
    /// A separate `solve_run` field would store "a run is in flight" twice and
    /// let the two drift — and it would need `discard_solver_derived_state` to
    /// remember to bump it. Resetting the phase to `Idle` destroys the id, so a
    /// discard orphans in-flight work structurally, with nothing to forget.
    Solving(RunId),
    /// Solve finished successfully; result is available.
    Done(SolveResult),
    /// Solve finished with an error.
    Failed(String),
}

/// Current phase of the sweep pipeline.
#[derive(Debug, Default, Clone, PartialEq)]
pub enum SweepPhase {
    #[default]
    Idle,
    Running(RunId),
    /// Points arriving incrementally from the streaming sweep (GUI-CHK-009).
    ///
    /// The id is carried through streaming, not just through `Running`: a
    /// superseded run's next point used to seed a fresh `Streaming` for the
    /// *current* run, after which both streams appended into one vector and the
    /// stale run's `SweepStreamDone` finalized the mixture (FND-115).
    Streaming(RunId, Vec<SweepPoint>),
    Done(Vec<SweepPoint>),
    /// The error, **and the points computed before it**.
    ///
    /// A sweep that fails at point 400 of 500 has 399 real answers; discarding
    /// them at the moment of failure threw away the data and left the
    /// negative-resistance caveat standing next to an error with nothing to
    /// describe (FND-033). The points are as true as they were a moment earlier.
    Failed(String, Vec<SweepPoint>),
}

/// Current phase of the pattern computation pipeline.
#[derive(Debug, Default, Clone, PartialEq)]
pub enum PatternPhase {
    #[default]
    Idle,
    Running(RunId),
    Done(Vec<PatternPoint>),
    Failed(String),
}

/// Current phase of the current-distribution pipeline.
#[derive(Debug, Default, Clone, PartialEq)]
pub enum CurrentsPhase {
    #[default]
    Idle,
    Running(RunId),
    Done(Vec<CurrentPoint>),
    Failed(String),
}

/// Top-level application state.
#[derive(Debug)]
pub struct AppState {
    /// Path to the NEC deck file as entered by the user.
    pub deck_path: String,
    /// Optional path to a `.toml` or `.json` variable-substitution file.
    /// When non-empty, `$VAR` tokens in the deck are substituted before parsing.
    pub vars_path: String,
    /// Current active tab.
    pub active_tab: ActiveTab,
    /// Single-frequency solver phase.
    pub phase: SolvePhase,
    /// Deck-level caveats, shown on every tab rather than only the Solve panel:
    /// they describe the deck, not the action that was run.
    pub deck_warnings: Vec<String>,
    /// Why the last Browse… pick was refused (a path that is not valid Unicode,
    /// FND-434), shown under the path rows until the next path change or Browse.
    pub path_notice: Option<String>,
    /// The swept range (MHz) the strip was last refreshed FOR, when the action that
    /// refreshed it was a sweep (FND-344): the strip then describes the sweep and
    /// says so. `None` after any other refresh — the strip is the deck's, at its
    /// own `FR`.
    pub deck_warnings_range: Option<(f64, f64)>,
    /// Which solver every solve path uses (FND-007).
    ///
    /// One field, not one per tab: the Solve, Sweep, Currents and Pattern views
    /// all read it, because a picker that changed only the tab in front of you
    /// would be the FND-038 defect with a different subject.
    pub solver: crate::solve::SolverKind,
    // ── Sweep tab state ────────────────────────────────────────────────────
    /// Sweep start frequency (MHz), as text so the input field can hold it.
    pub sweep_start: String,
    /// Sweep end frequency (MHz).
    pub sweep_end: String,
    /// Sweep step size (MHz).
    pub sweep_step: String,
    /// Sort column for the result table.
    pub sweep_sort_col: SweepSortCol,
    /// Whether to sort ascending.
    pub sweep_sort_asc: bool,
    /// Sweep pipeline phase.
    pub sweep_phase: SweepPhase,
    /// The transformer between the antenna and the 50 Ω side. It changes how solved
    /// impedances are shown, never what is solved (GUI-CHK-011).
    pub sweep_transformer: crate::radio_swr::Transformer,
    /// Chart metric (SWR vs |Z|) for the sweep plot.
    pub sweep_metric: crate::plot::PlotMetric,
    /// Frequency cursor as a fraction `0..=1` of the swept range (GUI-CHK-009).
    pub sweep_cursor: f32,
    /// Everything the sweep earns as a caveat, accumulated: the deck's geometry
    /// and ground caveats when the run starts (FND-042), then the
    /// negative-resistance aggregate when it ends (FND-014).
    ///
    /// One entry per distinct caveat, never one per swept point: every cause here
    /// is a property of the geometry, which does not change across frequencies, so
    /// per-point strings would repeat a single diagnosis up to `MAX_SWEEP_POINTS`
    /// times while restating values the point already carries.
    pub sweep_caveats: Vec<String>,
    // ── Pattern tab state ──────────────────────────────────────────────────
    /// Azimuth angle (φ, degrees) for the elevation-plane pattern slice.
    pub pattern_phi_deg: String,
    /// Pattern computation phase.
    pub pattern_phase: PatternPhase,
    // ── Currents tab state ─────────────────────────────────────────────────
    /// Current-distribution phase.
    pub currents_phase: CurrentsPhase,
    // ── 3-D viewport state (GUI redesign) ──────────────────────────────────
    /// GPU viewport: camera + built line mesh + status (`docs/gui-redesign-plan.md`).
    pub viewport: ViewportState,
    /// Monotonic source of [`RunId`]s. Private: minting goes through
    /// [`AppState::mint_run`] so there is one place ids come from.
    next_run: u64,
    /// The deck-caveat refresh this state is waiting for, if any.
    ///
    /// The caveat strip had no phase at all and applied every result it was
    /// handed, so two refreshes in flight resolved by arrival order and a stale
    /// one could repopulate a strip that a deck change had just cleared.
    deck_warnings_run: Option<RunId>,
    /// The editor load this state is willing to hear from. Cleared by an edit,
    /// and by a change of deck or vars path — see `refresh_editor_preview`.
    editor_load_run: Option<RunId>,
    /// The deck write this state is willing to hear from. Cleared by an edit,
    /// because `DeckSaved(Ok)` marks the document clean and the write never saw
    /// that edit.
    editor_save_run: Option<RunId>,
    // ── Wire-editor state (GUI-CHK-007) ────────────────────────────────────
    /// Editable deck document + editor UI status.
    pub editor: EditorState,
    /// The choices **New antenna** builds from.
    pub starter: Choice,
    // ── Trimming (GUI-CHK-014) ─────────────────────────────────────────────
    /// Where the lowest SWR is wanted, in MHz as typed.
    pub trim_wanted: String,
    /// Where the user's own antenna has it, as typed.
    pub trim_measured: String,
    /// The built antenna that the sweep on screen is of, if it is of one.
    sweep_of: Option<Choice>,
}

/// What replaces the editor's document once the user agrees to lose its unsaved
/// changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscardFor {
    /// **New antenna**: the antenna of the form's choices.
    New,
    /// **Load deck into editor**: the deck file.
    Load,
}

/// What Solve, Sweep, Pattern, Currents and the 3-D buttons solve.
#[derive(Debug, Clone, PartialEq)]
pub enum DeckSource {
    /// The deck file in the path box, with its vars file if one is named.
    File { path: String, vars: Option<String> },
    /// The antenna in the editor, which has no file yet: its text, or why it does
    /// not render.
    Editor(Result<String, String>),
}

/// State of the visual wire editor (GUI-CHK-007). Holds the editable document
/// plus the last preview error and save status. The 3-D preview itself lives in
/// [`ViewportState`]: every valid edit rebuilds `viewport.scene` from the doc.
#[derive(Debug, Clone, Default)]
pub struct EditorState {
    /// The editable deck (wire table + preserved control cards).
    pub doc: crate::model_doc::ModelDoc,
    /// The text at the last edit or load, `None` if it did not render: what a run
    /// of an antenna without a file has solved.
    solved_text: Option<String>,
    /// The antennas built into this document, each with its text: the one whose
    /// text the editor holds is the antenna on the table, also after an undo.
    builds: Vec<(Choice, String)>,
    /// Undo/redo history for the wire table.
    pub history: crate::model_doc::EditHistory,
    /// Whether a deck has been loaded into the editor yet.
    pub loaded: bool,
    /// Last validation/preview error (row/reason), shown under the table.
    pub error: Option<String>,
    /// Result of the most recent Save, shown to the user.
    pub save_status: String,
    /// **The file this document belongs to** — the path a plain `Save` writes to.
    ///
    /// Deliberately *not* `deck_path`. That field is global chrome, editable on
    /// the Editor tab itself, and `Save` used to clone it live: load deck A,
    /// retype the path to B without loading it, click Save, and A's text
    /// truncated B (FND-103). The document's file is a different fact from the
    /// path the chrome is pointing at, and conflating them cost an unrelated
    /// file.
    ///
    /// `None` means the document has no file yet, as after **New antenna**:
    /// `Save` then refuses rather than guessing, so it cannot truncate the file
    /// the chrome happens to name.
    pub file_path: Option<String>,
    /// The document was loaded through a `--vars` file, so `file_path` holds a
    /// TEMPLATE and the document one instantiation of it (`14.2` where the file
    /// says `$FREQ`). A plain Save would write the values over the tokens,
    /// silently, so it is refused; Save as… writes an instantiated copy
    /// elsewhere, and the document then belongs to that copy (FND-153).
    pub from_template: bool,
    /// The document as last loaded, saved or started, rendered. An undo brings
    /// back a snapshot with the flag it had then, so after an undo or a redo the
    /// document is compared with this instead.
    pub saved_text: Option<String>,
    /// The question on screen, if any: may the unsaved changes be discarded, and
    /// what for? Only [`Message::DiscardConfirmed`] acts on it. An edit, an
    /// accepted load and a save withdraw it.
    pub pending_discard: Option<DiscardFor>,
}

/// State of the GPU 3-D viewport. The camera and mesh are pure data (rendered by
/// the binary's `viewport/` wgpu module); `scene_rev` bumps whenever the mesh
/// changes so the renderer knows to re-upload the vertex buffer.
#[derive(Debug, Clone, Default)]
pub struct ViewportState {
    pub camera: crate::camera::Camera,
    pub scene: Option<std::sync::Arc<crate::mesh::MeshData>>,
    pub scene_rev: u64,
    pub status: String,
    /// Bounding sphere `(center, radius)` of the loaded geometry, for Reset View.
    pub fit_bounds: Option<([f32; 3], f32)>,
    /// Raw geometry, retained so the mesh can be rebuilt on a currents toggle.
    pub geometry: Option<crate::mesh::SceneGeometry>,
    /// Per-segment current magnitudes (mA), aligned to `geometry.wires`.
    pub currents_ma: Option<Vec<f32>>,
    /// Whether to paint the wires by current magnitude (GUI-CHK-004).
    pub show_currents: bool,
    /// Full-sphere far-field gain grid, retained to rebuild the lobe on toggle.
    pub grid: Option<crate::mesh::PatternGrid>,
    /// Built radiation-pattern lobe (triangles), when shown (GUI-CHK-005).
    pub lobe: Option<std::sync::Arc<crate::mesh::LobeMesh>>,
    /// Revision counter for the lobe mesh (re-upload trigger).
    pub lobe_rev: u64,
    /// Whether to overlay the 3-D radiation-pattern lobe.
    pub show_pattern: bool,
    /// Reference-geometry display toggles (axes / ground grid) — GUI-CHK-010.
    pub scene_opts: crate::mesh::SceneOptions,
    /// The geometry load this viewport is waiting for, if any (FND-116).
    ///
    /// Three separate pendings rather than one, because the three legs are not
    /// interchangeable. Geometry comes from the deck and not from a solve, so a
    /// load in flight across a solver switch still delivers a valid result and
    /// must land — `discard_solver_derived_state` deliberately keeps geometry.
    /// One shared stamp would also make "Solve currents" and "Solve pattern"
    /// cancel each other, which they do not: they write disjoint fields and a
    /// user may legitimately want both.
    pub pending_geometry: Option<RunId>,
    /// The currents solve this viewport is waiting for, if any.
    pub pending_currents: Option<RunId>,
    /// The pattern solve this viewport is waiting for, if any.
    pub pending_pattern: Option<RunId>,
}

impl ViewportState {
    /// Rebuild the wire mesh from `geometry`, coloring by current magnitude when
    /// `show_currents` is on and currents are available; bumps the scene revision.
    fn rebuild_scene(&mut self) {
        let Some(geo) = &self.geometry else {
            return;
        };
        let mags = if self.show_currents {
            self.currents_ma.as_deref()
        } else {
            None
        };
        self.scene = Some(std::sync::Arc::new(crate::mesh::build_scene_opts(
            geo,
            mags,
            self.scene_opts,
        )));
        self.scene_rev = self.scene_rev.wrapping_add(1);
    }

    /// Rebuild the pattern-lobe mesh from `grid`, scaled ~1.2× the geometry
    /// bounding radius and centered on it; bumps the lobe revision.
    fn rebuild_lobe(&mut self) {
        self.lobe = match (self.show_pattern, &self.grid, self.fit_bounds) {
            (true, Some(g), Some((center, radius))) => Some(std::sync::Arc::new(
                crate::mesh::build_lobe(g, center, radius * 1.2),
            )),
            _ => None,
        };
        self.lobe_rev = self.lobe_rev.wrapping_add(1);
    }

    /// Min/max current magnitude (mA) for the legend, when currents are loaded.
    pub fn current_range_ma(&self) -> Option<(f32, f32)> {
        let m = self.currents_ma.as_ref()?;
        if m.is_empty() {
            return None;
        }
        let lo = m.iter().copied().fold(f32::INFINITY, f32::min);
        let hi = m.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        Some((lo, hi))
    }
}

/// A camera-interaction message for the 3-D viewport (GUI-CHK-003). Deltas are
/// already in camera units — the widget's `Program::update` converts raw pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ViewportMsg {
    /// Orbit by yaw/pitch deltas in radians.
    Orbit { d_yaw: f32, d_pitch: f32 },
    /// Zoom by scroll steps (positive = closer).
    Zoom(f32),
    /// Pan the target by screen-fraction deltas (`dx` right, `dy` up).
    Pan { dx: f32, dy: f32 },
    /// Re-frame the camera on the loaded geometry.
    ResetView,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            deck_path: String::new(),
            vars_path: String::new(),
            active_tab: ActiveTab::default(),
            next_run: 0,
            deck_warnings_run: None,
            editor_load_run: None,
            editor_save_run: None,
            phase: SolvePhase::default(),
            deck_warnings: Vec::new(),
            path_notice: None,
            deck_warnings_range: None,
            solver: crate::solve::SolverKind::Hallen,
            sweep_start: "14.0".into(),
            sweep_end: "18.0".into(),
            sweep_step: "0.5".into(),
            sweep_sort_col: SweepSortCol::FreqMhz,
            sweep_sort_asc: true,
            sweep_phase: SweepPhase::default(),
            sweep_transformer: crate::radio_swr::Transformer::default(),
            sweep_metric: crate::plot::PlotMetric::Swr,
            sweep_cursor: 0.5,
            sweep_caveats: Vec::new(),
            pattern_phi_deg: "0.0".into(),
            pattern_phase: PatternPhase::default(),
            currents_phase: CurrentsPhase::default(),
            viewport: ViewportState::default(),
            editor: EditorState::default(),
            starter: Choice::default(),
            trim_wanted: String::new(),
            trim_measured: String::new(),
            sweep_of: None,
        }
    }
}

/// Which column the sweep table is sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SweepSortCol {
    #[default]
    FreqMhz,
    ZRe,
    ZIm,
    ZMag,
}

/// Messages sent to the application update loop.
#[derive(Debug, Clone)]
pub enum Message {
    // ── Global ────────────────────────────────────────────────────────────
    /// User typed a new deck path.
    DeckPathChanged(String),
    /// User typed a new vars file path.
    VarsPathChanged(String),
    /// User switched tabs.
    TabSelected(ActiveTab),
    /// User picked a solver (FND-007). Invalidates every solved view, because
    /// the numbers on screen came from the other solver.
    SolverSelected(crate::solve::SolverKind),
    // ── Single-frequency tab ──────────────────────────────────────────────
    /// User clicked the Solve button.
    Solve,
    /// Background single-frequency solve task completed.
    SolveComplete(RunId, Result<SolveResult, String>),
    /// Deck-level caveats recomputed for the current deck; rendered on every tab.
    DeckWarnings(RunId, Vec<String>),
    // ── Sweep tab ────────────────────────────────────────────────────────
    /// User edited the sweep start frequency.
    SweepStartChanged(String),
    /// User edited the sweep end frequency.
    SweepEndChanged(String),
    /// User edited the sweep step size.
    SweepStepChanged(String),
    /// User clicked a band: its range goes into the three fields, nothing runs.
    SweepBandSelected(crate::bands::Band),
    /// User clicked Wider: twice the span, same centre, same number of points.
    SweepWider,
    /// User picked the transformer between the antenna and the 50 Ω side.
    SweepTransformerSelected(crate::radio_swr::Transformer),
    /// User clicked the Run Sweep button.
    RunSweep,
    /// Background sweep task completed (batch path / error).
    SweepComplete(RunId, Result<Vec<SweepPoint>, String>),
    /// One sweep point arrived from the streaming sweep.
    SweepPointComputed(RunId, SweepPoint),
    /// The streaming sweep finished (finalize the accumulated points).
    SweepStreamDone(RunId),
    /// Caveats from the sweep task, **appended** to whatever it has already sent.
    ///
    /// Sent twice per run: the deck's geometry and ground caveats as soon as the
    /// job is prepared (FND-042), so a user watching a long streaming sweep is not
    /// told at the end that the antenna was too low all along; then the
    /// negative-resistance aggregate when the run finishes or fails (FND-014).
    ///
    /// Its own message rather than a payload on `SweepStreamDone`, because a sweep
    /// that fails partway never sends that: it emits `SweepComplete(Err)` and
    /// returns, so the caveat for everything it *did* compute would be skipped.
    ///
    /// The `Failed` phase keeps its points and renders them since FND-033, so the
    /// caveats stand beside the results they describe rather than beside an error
    /// alone. They are true of what was computed, and
    /// reporting a run's non-physical results only when the run happens to finish
    /// cleanly is the worse failure.
    SweepCaveats(RunId, Vec<String>),
    /// User clicked a column header to sort.
    SweepSortBy(SweepSortCol),
    /// User moved the sweep-chart frequency cursor (fraction `0..=1`).
    SweepCursorChanged(f32),
    /// User picked the sweep-chart metric (SWR vs |Z|).
    SweepMetricSelected(crate::plot::PlotMetric),
    // ── Pattern tab ───────────────────────────────────────────────────────
    /// User edited the pattern azimuth angle.
    PatternPhiChanged(String),
    /// User clicked Run Pattern.
    RunPattern,
    /// Background pattern computation completed.
    PatternComplete(RunId, Result<Vec<PatternPoint>, String>),
    // ── Currents tab ──────────────────────────────────────────────────────
    /// User clicked Run Currents.
    RunCurrents,
    /// Background current-distribution computation completed.
    CurrentsComplete(RunId, Result<Vec<CurrentPoint>, String>),
    // ── 3-D viewport ──────────────────────────────────────────────────────
    /// User clicked "Load geometry" in the 3-D view.
    LoadGeometry,
    /// Background geometry build completed (parse + `build_geometry`, no solve).
    GeometryLoaded(RunId, Result<crate::mesh::SceneGeometry, String>),
    /// Camera interaction from the 3-D viewport widget (GUI-CHK-003).
    Viewport(ViewportMsg),
    /// User clicked "Solve currents" in the 3-D view.
    LoadCurrents,
    /// Background geometry+currents solve completed (GUI-CHK-004).
    CurrentsSolved(RunId, Result<crate::mesh::GeometryCurrents, String>),
    /// User toggled current-magnitude coloring.
    ToggleCurrents(bool),
    /// User clicked "Solve pattern" in the 3-D view.
    LoadPattern3d,
    /// Background geometry + full-sphere pattern solve completed (GUI-CHK-005).
    Pattern3dComplete(RunId, Result<crate::mesh::PatternSolve, String>),
    /// User toggled the 3-D radiation-pattern lobe overlay.
    TogglePattern(bool),
    /// User toggled the xyz axis triad (GUI-CHK-010).
    ToggleAxes(bool),
    /// User toggled the z=0 ground grid (GUI-CHK-010).
    ToggleGrid(bool),
    /// User dragged the workbench pane divider (new split ratio in [0,1]). The
    /// `pane_grid::State` itself lives in the binary; this carries only the ratio.
    PaneResized(f32),
    // ── Wire editor (GUI-CHK-007) ─────────────────────────────────────────
    /// User clicked "Load deck into editor".
    EditDeckLoad,
    /// Background parse of the deck into an editable document completed.
    EditDeckLoaded(RunId, Result<crate::model_doc::ModelDoc, String>),
    /// User edited one field of one wire row.
    EditWireField {
        row: usize,
        field: crate::model_doc::WireField,
        value: String,
    },
    /// User clicked "Add wire".
    EditWireAdd,
    /// User clicked the delete button on a wire row.
    EditWireDelete(usize),
    /// User clicked "New antenna" or "Build": start from the form's choices.
    NewDeck,
    /// The form of a new antenna: type, band, height as typed, and soil.
    StarterKindSelected(crate::starter::Kind),
    StarterBandSelected(crate::bands::Band),
    StarterHeightChanged(String),
    StarterSoilSelected(crate::starter::Soil),
    /// The frequency the lowest SWR is wanted at, as typed.
    TrimWantedChanged(String),
    /// The frequency the user's own antenna has it at, as typed.
    TrimMeasuredChanged(String),
    /// User clicked Apply: cut the model as the trim line says.
    TrimApply,
    /// User agreed to discard the editor's unsaved changes.
    DiscardConfirmed,
    /// User keeps the document in the editor.
    DiscardCancelled,
    /// User clicked "Save deck" (the binary performs the file write).
    SaveDeck,
    /// Background deck write completed (`Ok(path)` or an error message).
    DeckSaved(RunId, Result<String, String>),
    /// Undo the last wire-table change (button or Ctrl+Z).
    EditUndo,
    /// Redo the last undone wire-table change (button or Ctrl+Shift+Z / Ctrl+Y).
    EditRedo,
    /// User edited one field of a control card (EX/GN/LD/FR) at post-slot `slot`.
    EditControl {
        slot: usize,
        edit: crate::model_doc::ControlEdit,
    },
    /// User clicked "Apply + Solve": solve the edited in-memory deck.
    EditApplySolve,
    /// Open a native file picker for the deck path (handled in the binary).
    BrowseDeck,
    /// Open a native file picker for the vars path (handled in the binary).
    BrowseVars,
    /// A Browse… pick was refused: its path is not valid Unicode, and the GUI
    /// keeps paths as text (FND-434). The path fields are left as they were.
    PathRefused(String),
    /// Open a native save dialog for the edited deck (handled in the binary).
    BrowseSaveDeck,
    /// User clicked "Add ground / load / source" to insert a control card.
    EditAddControl(crate::model_doc::ControlKind),
    /// User clicked the delete button on a control card at post-slot `slot`.
    EditDeleteControl(usize),
}

/// Whether this message changes a setting worth writing to the session file.
///
/// A free function rather than a `matches!` inside `FnecGui::update`, because
/// nothing can call `update` from a test — the solver picker was added to the
/// session struct, restored on load and round-trip tested, and still never
/// persisted, because the one line that triggers the save had no coverage. That
/// is FND-034's shape, and the fix this repo already settled on is to give the
/// decision a name a test can reach.
pub fn persists_to_session(message: &Message) -> bool {
    matches!(
        message,
        Message::DeckPathChanged(_)
            | Message::VarsPathChanged(_)
            // A new antenna clears both paths, and its first save sets the deck path.
            | Message::NewDeck
            | Message::StarterKindSelected(_)
            | Message::StarterBandSelected(_)
            | Message::StarterHeightChanged(_)
            | Message::StarterSoilSelected(_)
            | Message::DiscardConfirmed
            | Message::DeckSaved(..)
            | Message::SweepStartChanged(_)
            | Message::SweepEndChanged(_)
            | Message::SweepStepChanged(_)
            | Message::SweepBandSelected(_)
            | Message::SweepWider
            | Message::SweepTransformerSelected(_)
            | Message::SweepMetricSelected(_)
            | Message::SolverSelected(_)
            | Message::ToggleAxes(_)
            | Message::ToggleGrid(_)
            | Message::Viewport(ViewportMsg::ResetView)
    )
}

/// ` | plotting feed tag T segment S (1 of N feedpoints)` for a sweep whose points
/// carry several feeds, else nothing (FND-336).
fn shown_feed_suffix(points: &[SweepPoint]) -> String {
    crate::solve::shown_feed_note(points).map_or_else(String::new, |n| format!(" | {n}"))
}

/// Whether this message should recompute the deck-caveat strip.
///
/// The caveats are solver-dependent, so a solver change earns a refresh just as
/// a solve action does — otherwise the strip keeps showing the other solver's
/// advice, which for the topology caveat means telling a user who has just
/// picked MPIE to pick MPIE.
pub fn refreshes_deck_warnings(message: &Message) -> bool {
    matches!(
        message,
        Message::Solve
            | Message::RunSweep
            | Message::RunPattern
            | Message::RunCurrents
            // The 3-D views solve the deck's first frequency too, so their run
            // refreshes the strip that says so (FND-428).
            | Message::LoadCurrents
            | Message::LoadPattern3d
            | Message::EditApplySolve
            | Message::SolverSelected(_)
    )
}

impl AppState {
    /// Issue the next [`RunId`]. The only place ids come from.
    fn mint_run(&mut self) -> RunId {
        self.next_run += 1;
        RunId(self.next_run)
    }

    /// Which run this message claims to be reporting, if it reports one.
    ///
    /// Paired with [`AppState::accepted_run_for`] below, this is the whole guard.
    /// The alternative — an `if` inside each completion arm — is eleven copies of
    /// one decision, and three of them were simply missing, which is how
    /// FND-115 and FND-116 came to be two findings instead of one. With the guard
    /// at a single seam, adding a pipeline is one arm in each function, and
    /// deleting the guard fails every stale-rejection test at once rather than
    /// one of them.
    fn claimed_run(msg: &Message) -> Option<RunId> {
        match msg {
            Message::SolveComplete(id, _)
            | Message::DeckWarnings(id, _)
            | Message::SweepComplete(id, _)
            | Message::SweepPointComputed(id, _)
            | Message::SweepStreamDone(id)
            | Message::SweepCaveats(id, _)
            | Message::PatternComplete(id, _)
            | Message::CurrentsComplete(id, _)
            | Message::GeometryLoaded(id, _)
            | Message::CurrentsSolved(id, _)
            | Message::Pattern3dComplete(id, _)
            | Message::EditDeckLoaded(id, _)
            | Message::DeckSaved(id, _) => Some(*id),
            _ => None,
        }
    }

    /// Which run that message's pipeline is currently willing to hear from.
    ///
    /// `None` means "nothing is in flight for this pipeline", which rejects every
    /// completion — that is the discard case, and it is why
    /// `discard_solver_derived_state` needs no counter bump: resetting a phase to
    /// `Idle` destroys the id it carried, and no future mint can equal it.
    fn accepted_run_for(&self, msg: &Message) -> Option<RunId> {
        match msg {
            Message::SolveComplete(..) => match self.phase {
                SolvePhase::Solving(id) => Some(id),
                _ => None,
            },
            Message::DeckWarnings(..) => self.deck_warnings_run,
            Message::SweepComplete(..)
            | Message::SweepPointComputed(..)
            | Message::SweepStreamDone(..)
            | Message::SweepCaveats(..) => match self.sweep_phase {
                SweepPhase::Running(id) | SweepPhase::Streaming(id, _) => Some(id),
                _ => None,
            },
            Message::PatternComplete(..) => match self.pattern_phase {
                PatternPhase::Running(id) => Some(id),
                _ => None,
            },
            Message::CurrentsComplete(..) => match self.currents_phase {
                CurrentsPhase::Running(id) => Some(id),
                _ => None,
            },
            Message::EditDeckLoaded(..) => self.editor_load_run,
            Message::DeckSaved(..) => self.editor_save_run,
            Message::GeometryLoaded(..) => self.viewport.pending_geometry,
            Message::CurrentsSolved(..) => self.viewport.pending_currents,
            Message::Pattern3dComplete(..) => self.viewport.pending_pattern,
            _ => None,
        }
    }

    /// The run id a freshly launched solve will report under, for the binary to
    /// stamp its task with. Read *after* `apply`, which does the minting.
    pub fn current_solve_run(&self) -> Option<RunId> {
        match self.phase {
            SolvePhase::Solving(id) => Some(id),
            _ => None,
        }
    }

    /// As [`AppState::current_solve_run`], for the sweep pipeline.
    pub fn current_sweep_run(&self) -> Option<RunId> {
        match self.sweep_phase {
            SweepPhase::Running(id) | SweepPhase::Streaming(id, _) => Some(id),
            _ => None,
        }
    }

    /// As [`AppState::current_solve_run`], for the pattern tab.
    pub fn current_pattern_run(&self) -> Option<RunId> {
        match self.pattern_phase {
            PatternPhase::Running(id) => Some(id),
            _ => None,
        }
    }

    /// As [`AppState::current_solve_run`], for the currents tab.
    pub fn current_currents_run(&self) -> Option<RunId> {
        match self.currents_phase {
            CurrentsPhase::Running(id) => Some(id),
            _ => None,
        }
    }

    /// As [`AppState::current_solve_run`], for the deck-caveat refresh.
    pub fn current_deck_warnings_run(&self) -> Option<RunId> {
        self.deck_warnings_run
    }

    /// As [`AppState::current_solve_run`], for the editor's deck load.
    pub fn current_edit_load_run(&self) -> Option<RunId> {
        self.editor_load_run
    }

    /// As [`AppState::current_solve_run`], for the editor's deck write.
    pub fn current_edit_save_run(&self) -> Option<RunId> {
        self.editor_save_run
    }

    /// The file a plain `Save` writes to, or `None` if this document has none.
    ///
    /// Exists so the decision is reachable by a test. It used to be one inline
    /// `self.state.deck_path.clone()` in the binary's `spawn_save`, which no test
    /// could see — which is why FND-103 shipped: the defect lived in the one
    /// place the suite could not look, under a comment that said it did the right
    /// thing ("write it back over the loaded path").
    pub fn save_target(&self) -> Option<&str> {
        // Not only the reducer's refusal: a Save-as dialog that was cancelled
        // leaves a save run armed, and the binary writes whenever a run and a
        // target both exist. So the target itself is withheld (FND-153).
        if self.editor.from_template {
            return None;
        }
        self.editor.file_path.as_deref()
    }

    /// As [`AppState::current_solve_run`], for the viewport's geometry leg.
    pub fn current_geometry_run(&self) -> Option<RunId> {
        self.viewport.pending_geometry
    }

    /// As [`AppState::current_solve_run`], for the viewport's currents leg.
    pub fn current_viewport_currents_run(&self) -> Option<RunId> {
        self.viewport.pending_currents
    }

    /// As [`AppState::current_solve_run`], for the viewport's pattern leg.
    pub fn current_viewport_pattern_run(&self) -> Option<RunId> {
        self.viewport.pending_pattern
    }

    /// Apply a message to the state machine.
    ///
    /// This is a pure function of the state — no I/O, no iced dependency.
    pub fn apply(&mut self, msg: &Message) {
        // One guard, before the match. A completion from a run this state no
        // longer owns is dropped whole — Ok and Err alike, since a stale
        // *failure* blanked a good scene just as readily as a stale success
        // overwrote one (FND-115/FND-116).
        if let Some(claimed) = Self::claimed_run(msg) {
            if self.accepted_run_for(msg) != Some(claimed) {
                return;
            }
        }
        // The binary spawns a caveat refresh for exactly these messages, so the
        // id is minted here rather than there: `refreshes_deck_warnings` stays
        // the single statement of *when* a refresh happens.
        if refreshes_deck_warnings(msg) {
            let id = self.mint_run();
            self.deck_warnings_run = Some(id);
            // Which frequencies the refresh is asked of: a sweep's range, or the
            // deck's own `FR` (FND-344). Decided here with the id, so the heading
            // and the strip it heads cannot come from different actions.
            self.deck_warnings_range = if matches!(msg, Message::RunSweep) {
                self.sweep_params().ok().map(|(start, end, _)| (start, end))
            } else {
                None
            };
        }
        match msg {
            Message::DeckPathChanged(p) => {
                let solved_editor = self.solves_editor();
                self.deck_path = p.clone();
                // From the editor's antenna to a file or back: what is shown or on
                // its way is the other one's.
                if self.solves_editor() != solved_editor {
                    self.discard_results_of_another_deck();
                }
                self.path_notice = None;
                // A load in flight for the old path would land as the editor
                // document for the new one — and `SaveDeck` writes that document
                // to whatever `deck_path` says now, so deck A's contents would
                // overwrite file B. The solve pipelines do not do this on a path
                // change, and are right not to: a stale solve result is display
                // only. A stale editor document is an input to a file write.
                //
                // A pending SAVE is left alone deliberately: it targets the path
                // captured when it was spawned, so its completion is truthful.
                self.editor_load_run = None;
                // Stale caveats describing the previous deck would be worse than none.
                self.deck_warnings.clear();
                // The question named the file that would be loaded.
                if self.editor.pending_discard == Some(DiscardFor::Load) {
                    self.editor.pending_discard = None;
                }
                if matches!(self.phase, SolvePhase::Failed(_)) {
                    self.phase = SolvePhase::Idle;
                }
            }
            Message::VarsPathChanged(p) => {
                self.vars_path = p.clone();
                self.path_notice = None;
                // The editor load substitutes vars, so it is keyed on this path
                // too (see the binary's `spawn_edit_load`).
                self.editor_load_run = None;
            }
            Message::TabSelected(tab) => {
                self.active_tab = tab.clone();
            }
            Message::SolverSelected(solver) => {
                if self.solver != *solver {
                    self.solver = *solver;
                    self.discard_solver_derived_state();
                }
            }
            Message::Solve => {
                let id = self.mint_run();
                self.phase = SolvePhase::Solving(id);
            }
            Message::DeckWarnings(_, w) => {
                self.deck_warnings = w.clone();
                self.deck_warnings_run = None;
            }
            // The `awaiting_*` checks that used to live in these arms are gone:
            // the seam above already rejected anything from a superseded run, and
            // a second kind-only test here would be a copy that can rot.
            Message::SolveComplete(_, Ok(r)) => {
                self.phase = SolvePhase::Done(r.clone());
            }
            Message::SolveComplete(_, Err(e)) => {
                self.phase = SolvePhase::Failed(e.clone());
            }
            Message::SweepStartChanged(s) => self.sweep_start = s.clone(),
            Message::SweepEndChanged(s) => self.sweep_end = s.clone(),
            Message::SweepStepChanged(s) => self.sweep_step = s.clone(),
            Message::SweepBandSelected(b) => self.set_sweep_range(b.start, b.end, b.step),
            Message::SweepWider => {
                if let Some((start, end, step)) = self.wider_sweep() {
                    self.set_sweep_range(start, end, step);
                }
            }
            Message::SweepTransformerSelected(t) => self.sweep_transformer = *t,
            Message::RunSweep => {
                self.sweep_of = self.built_antenna_to_solve().cloned();
                let id = self.mint_run();
                self.sweep_phase = SweepPhase::Running(id);
                // Without this, a caveat from the *previous* deck outlives its
                // sweep: `sweep_view` renders it in every phase, so switching to a
                // clean deck — or starting a run that then fails — leaves the old
                // deck's "N of M points report negative resistance" line on screen
                // next to unrelated results.
                self.sweep_caveats.clear();
            }
            Message::SweepComplete(_, Ok(pts)) => {
                self.sweep_phase = SweepPhase::Done(pts.clone());
            }
            Message::SweepComplete(_, Err(e)) => {
                // Keep whatever streamed in. `sweep_points()` renders these,
                // so a partial sweep stays on screen with its error above it.
                let kept = self.sweep_points().to_vec();
                self.sweep_phase = SweepPhase::Failed(e.clone(), kept);
            }
            Message::SweepPointComputed(id, pt) => {
                // The id carries through the transition, so a superseded run can
                // no longer seed the accumulator of the current one — which is
                // how two streams used to merge into a single vector that the
                // stale run then finalized (FND-115).
                match &mut self.sweep_phase {
                    SweepPhase::Streaming(_, pts) => pts.push(pt.clone()),
                    SweepPhase::Running(_) => {
                        self.sweep_phase = SweepPhase::Streaming(*id, vec![pt.clone()]);
                    }
                    _ => {}
                }
            }
            Message::SweepCaveats(_, caveats) => {
                self.sweep_caveats.extend(caveats.iter().cloned());
            }
            Message::SweepStreamDone(_) => {
                // Finalize whatever streamed in (empty stream → a failure note).
                if let SweepPhase::Streaming(_, pts) = &self.sweep_phase {
                    self.sweep_phase = if pts.is_empty() {
                        SweepPhase::Failed("sweep produced no points".into(), Vec::new())
                    } else {
                        SweepPhase::Done(pts.clone())
                    };
                }
            }
            Message::SweepSortBy(col) => {
                if self.sweep_sort_col == *col {
                    self.sweep_sort_asc = !self.sweep_sort_asc;
                } else {
                    self.sweep_sort_col = *col;
                    self.sweep_sort_asc = true;
                }
            }
            Message::SweepCursorChanged(frac) => {
                self.sweep_cursor = frac.clamp(0.0, 1.0);
            }
            Message::SweepMetricSelected(m) => {
                self.sweep_metric = *m;
            }
            Message::PatternPhiChanged(s) => self.pattern_phi_deg = s.clone(),
            Message::RunPattern => {
                let id = self.mint_run();
                self.pattern_phase = PatternPhase::Running(id);
            }
            Message::PatternComplete(_, Ok(pts)) => {
                self.pattern_phase = PatternPhase::Done(pts.clone());
            }
            Message::PatternComplete(_, Err(e)) => {
                self.pattern_phase = PatternPhase::Failed(e.clone());
            }
            Message::RunCurrents => {
                let id = self.mint_run();
                self.currents_phase = CurrentsPhase::Running(id);
            }
            Message::CurrentsComplete(_, Ok(pts)) => {
                self.currents_phase = CurrentsPhase::Done(pts.clone());
            }
            Message::CurrentsComplete(_, Err(e)) => {
                self.currents_phase = CurrentsPhase::Failed(e.clone());
            }
            Message::LoadGeometry => {
                let id = self.mint_run();
                self.viewport.pending_geometry = Some(id);
                self.viewport.status = "Loading geometry…".into();
            }
            Message::GeometryLoaded(_, Ok(geo)) => {
                self.viewport.pending_geometry = None;
                let (center, radius) = geo.bounds();
                self.viewport.camera.fit(center, radius);
                self.viewport.fit_bounds = Some((center, radius));
                self.viewport.status = format!("{} wire segments", geo.wires.len());
                self.viewport.geometry = Some(geo.clone());
                self.viewport.currents_ma = None;
                self.viewport.rebuild_scene();
            }
            Message::GeometryLoaded(_, Err(e)) => {
                // Guarded like the Ok arm: a STALE failure blanking a good scene
                // is the same defect wearing the other sign (FND-116).
                self.viewport.pending_geometry = None;
                self.viewport.scene = None;
                self.viewport.status = format!("Error: {e}");
            }
            Message::LoadCurrents => {
                let id = self.mint_run();
                self.viewport.pending_currents = Some(id);
                self.viewport.status = "Solving currents…".into();
            }
            Message::CurrentsSolved(_, Ok(gc)) => {
                self.viewport.pending_currents = None;
                let (center, radius) = gc.geometry.bounds();
                self.viewport.camera.fit(center, radius);
                self.viewport.fit_bounds = Some((center, radius));
                self.viewport.geometry = Some(gc.geometry.clone());
                self.viewport.currents_ma = Some(gc.currents_ma.clone());
                self.viewport.show_currents = true;
                self.viewport.status = match self.viewport.current_range_ma() {
                    Some((lo, hi)) => format!(
                        "{:.3} MHz | |I| {lo:.2}–{hi:.2} mA over {} segments",
                        gc.freq_mhz,
                        gc.currents_ma.len()
                    ),
                    None => format!("{:.3} MHz | {} segments", gc.freq_mhz, gc.currents_ma.len()),
                };
                self.viewport.rebuild_scene();
            }
            Message::CurrentsSolved(_, Err(e)) => {
                self.viewport.pending_currents = None;
                self.viewport.status = format!("Error: {e}");
            }
            Message::ToggleCurrents(on) => {
                self.viewport.show_currents = *on;
                self.viewport.rebuild_scene();
            }
            Message::LoadPattern3d => {
                let id = self.mint_run();
                self.viewport.pending_pattern = Some(id);
                self.viewport.status = "Computing radiation pattern…".into();
            }
            Message::Pattern3dComplete(_, Ok(ps)) => {
                self.viewport.pending_pattern = None;
                let (center, radius) = ps.geometry.bounds();
                self.viewport.camera.fit(center, radius);
                self.viewport.fit_bounds = Some((center, radius));
                self.viewport.geometry = Some(ps.geometry.clone());
                self.viewport.grid = Some(ps.grid.clone());
                self.viewport.show_pattern = true;
                self.viewport.rebuild_scene();
                self.viewport.rebuild_lobe();
                self.viewport.status =
                    format!("{:.3} MHz | Radiation pattern lobe shown", ps.freq_mhz);
            }
            Message::Pattern3dComplete(_, Err(e)) => {
                self.viewport.pending_pattern = None;
                self.viewport.status = format!("Error: {e}");
            }
            Message::TogglePattern(on) => {
                self.viewport.show_pattern = *on;
                self.viewport.rebuild_lobe();
            }
            Message::ToggleAxes(on) => {
                self.viewport.scene_opts.show_axes = *on;
                self.viewport.rebuild_scene();
            }
            Message::ToggleGrid(on) => {
                self.viewport.scene_opts.show_grid = *on;
                self.viewport.rebuild_scene();
            }
            // Pane layout lives in the iced binary (see main.rs); no core state.
            Message::PaneResized(_) => {}
            Message::EditDeckLoad => {
                if self.editor.doc.dirty {
                    self.ask_to_discard(DiscardFor::Load);
                } else {
                    self.arm_editor_load();
                }
            }
            Message::StarterKindSelected(k) => self.starter.kind = *k,
            Message::StarterBandSelected(b) => self.starter.band = *b,
            Message::StarterHeightChanged(h) => self.starter.height = h.clone(),
            Message::StarterSoilSelected(s) => self.starter.soil = *s,
            Message::TrimWantedChanged(f) => self.trim_wanted = f.clone(),
            Message::TrimMeasuredChanged(f) => self.trim_measured = f.clone(),
            Message::TrimApply => self.apply_trim(),
            Message::NewDeck => {
                if self.starter.build().is_err() {
                    // Nothing to build, so nothing to ask: the form says why.
                    self.active_tab = ActiveTab::Editor;
                } else if self.editor.doc.dirty {
                    self.ask_to_discard(DiscardFor::New);
                } else {
                    self.start_new_deck();
                }
            }
            // Acts on the question alone: without one there is nothing the user
            // can have agreed to.
            Message::DiscardConfirmed => match self.editor.pending_discard.take() {
                Some(DiscardFor::New) => self.start_new_deck(),
                Some(DiscardFor::Load) => self.arm_editor_load(),
                None => {}
            },
            Message::DiscardCancelled => self.editor.pending_discard = None,
            Message::EditDeckLoaded(_, Ok(doc)) => {
                self.editor_load_run = None;
                // A save still in flight is retired here too — but NOT by this
                // arm. `refresh_editor_preview()`, called at the end of it,
                // already clears both run ids unconditionally (FND-133/#445), so
                // the sequence "Save A, load B, save completes" cannot rebind
                // this document to A. The design review of this change predicted
                // that hole and it does not exist; an explicit clear added here
                // was removed after a sabotage showed it changed nothing. Pinned
                // by `a_completed_load_retires_a_save_still_in_flight`.
                //
                // The path this document now belongs to. Not carried in the
                // message: an ACCEPTED load implies `deck_path` is unchanged
                // since the load was armed, because `DeckPathChanged` retires the
                // load run — pinned by
                // `a_deck_path_change_retires_a_load_spawned_for_the_old_path`.
                // Empty is normalised to `None` so a state that never had a path
                // does not acquire an empty one.
                self.editor.file_path = Some(self.deck_path.clone()).filter(|p| !p.is_empty());
                // The load substituted the vars file iff one was set, and a vars
                // change retires a load in flight, so this is the value it used.
                self.editor.from_template = !self.vars_path.is_empty();
                self.editor.doc = doc.clone();
                self.editor.saved_text = doc.to_deck_string().ok();
                self.editor.builds.clear();
                self.editor.history.reset();
                self.editor.loaded = true;
                self.editor.error = None;
                self.editor.save_status.clear();
                self.refresh_editor_preview();
                // Frame the camera on the freshly loaded geometry (once).
                if let Some((c, r)) = self.viewport.fit_bounds {
                    self.viewport.camera.fit(c, r);
                }
            }
            Message::EditDeckLoaded(_, Err(e)) => {
                self.editor_load_run = None;
                self.editor.error = Some(e.clone());
                self.editor.save_status.clear();
            }
            Message::EditWireField { row, field, value } => {
                self.editor
                    .history
                    .before_field_edit(&self.editor.doc, &format!("wire:{row}:{field:?}"));
                self.editor.doc.edit(*row, *field, value.clone());
                self.refresh_editor_preview();
            }
            Message::EditWireAdd => {
                self.editor.history.before_structural(&self.editor.doc);
                self.editor.doc.add_wire();
                self.refresh_editor_preview();
            }
            Message::EditWireDelete(row) => {
                self.editor.history.before_structural(&self.editor.doc);
                self.editor.doc.delete_wire(*row);
                self.refresh_editor_preview();
            }
            Message::EditUndo => {
                if self.editor.history.undo(&mut self.editor.doc) {
                    self.recompute_dirty();
                    self.refresh_editor_preview();
                }
            }
            Message::EditRedo => {
                if self.editor.history.redo(&mut self.editor.doc) {
                    self.recompute_dirty();
                    self.refresh_editor_preview();
                }
            }
            Message::EditControl { slot, edit } => {
                self.editor.history.before_field_edit(
                    &self.editor.doc,
                    &format!("ctrl:{slot}:{}", edit.field_key()),
                );
                self.editor.doc.edit_control(*slot, edit);
                // Control edits leave the geometry unchanged but invalidate any
                // prior solve; refresh clears stale overlays and re-validates.
                self.refresh_editor_preview();
            }
            // Native file dialogs are opened in the binary's update(); the
            // resulting path change arrives as DeckPathChanged/VarsPathChanged/
            // DeckSaved (or PathRefused), so these two only clear a refusal.
            Message::BrowseDeck | Message::BrowseVars => self.path_notice = None,
            Message::PathRefused(why) => self.path_notice = Some(why.clone()),
            // "Save as…" is the exception, and the trap in this fix: it writes the
            // file inline and applies `DeckSaved` itself, with no preceding
            // `SaveDeck`. Without an id minted here the guard would swallow that
            // completion and Save-as would silently lose its status line and never
            // mark the document saved — a regression invisible to any test that
            // only drives `SaveDeck`.
            //
            // The id can outlive a cancelled dialog (no `DeckSaved` follows), which
            // is harmless: it is retired by the next edit or the next save.
            Message::BrowseSaveDeck => {
                let id = self.mint_run();
                self.editor_save_run = Some(id);
            }
            // The SECOND solve-arming site. Its button is ungated, so two clicks
            // put two same-solver tasks in flight — which is why the guard keys
            // on run identity and not on the solver: a solver-keyed fix would
            // pass every solver-switch test and still lose a result here.
            Message::EditApplySolve => match self.editor.doc.to_deck_string() {
                Ok(_) => {
                    self.editor.error = None;
                    let id = self.mint_run();
                    self.phase = SolvePhase::Solving(id);
                }
                Err(e) => {
                    self.editor.error = Some(e);
                }
            },
            Message::EditAddControl(kind) => {
                self.editor.history.before_structural(&self.editor.doc);
                self.editor.doc.add_control(*kind);
                self.refresh_editor_preview();
            }
            Message::EditDeleteControl(slot) => {
                self.editor.history.before_structural(&self.editor.doc);
                self.editor.doc.delete_control(*slot);
                self.refresh_editor_preview();
            }
            Message::SaveDeck => {
                // Decided here rather than in the binary, so it is reachable by a
                // test: `spawn_save` follows the armed id and no longer chooses a
                // path of its own. Falling back to `deck_path` would BE the
                // defect — `to_deck_string()` succeeds on an empty document, so
                // the fallback would truncate whatever path was typed to an empty
                // deck.
                if self.editor.file_path.is_none() {
                    self.editor.save_status = "This document has no file yet — use Save as…".into();
                    return;
                }
                if self.editor.from_template {
                    self.editor.save_status = "Not saved: this deck was loaded with a vars file, \
                        and saving would replace its $VARIABLES with their values. Use \
                        Save as… to write this instantiation to another file."
                        .into();
                    return;
                }
                self.editor.save_status = "Saving…".into();
                let id = self.mint_run();
                self.editor_save_run = Some(id);
            }
            Message::DeckSaved(_, Ok(path)) => {
                self.editor_save_run = None;
                // Both save routes end here — the async task from `SaveDeck` and
                // the inline write from "Save as…" — so binding the document to
                // the file it was just written to fixes the second half of
                // FND-103 for free: Save-as to C used to leave the document bound
                // to whatever it was before, so the NEXT plain Save went back to
                // the old file rather than to C.
                //
                // The first save of a new antenna also fills an empty deck-path
                // box, so that Solve and Sweep read the file without its path
                // being typed. A path the user typed stays: `file_notice` says
                // that the two differ.
                let first_save = self.solves_editor();
                if first_save {
                    self.deck_path = path.clone();
                    self.path_notice = None;
                }
                self.editor.pending_discard = None;
                self.editor.file_path = Some(path.clone());
                // Whatever was written is an instantiated deck, so the document
                // now belongs to a plain file that Save may overwrite.
                self.editor.from_template = false;
                self.editor.doc.mark_saved();
                // An edit since would have retired this completion, so the
                // document is what was written.
                self.editor.saved_text = self.editor.doc.to_deck_string().ok();
                self.editor.save_status = format!("Saved to {path}");
                if first_save {
                    self.editor.save_status.push_str(
                        ". Solve, Sweep, Pattern and Currents read this file from now on: \
                         save again after a change.",
                    );
                }
            }
            Message::DeckSaved(_, Err(e)) => {
                self.editor_save_run = None;
                self.editor.save_status = format!("Save failed: {e}");
            }
            Message::Viewport(vp) => {
                let cam = &mut self.viewport.camera;
                match vp {
                    ViewportMsg::Orbit { d_yaw, d_pitch } => cam.orbit(*d_yaw, *d_pitch),
                    ViewportMsg::Zoom(steps) => cam.zoom(*steps),
                    ViewportMsg::Pan { dx, dy } => cam.pan(*dx, *dy),
                    ViewportMsg::ResetView => {
                        if let Some((c, r)) = self.viewport.fit_bounds {
                            // Restore the default orientation *and* re-frame.
                            let mut fresh = crate::camera::Camera::default();
                            fresh.fit(c, r);
                            *cam = fresh;
                        }
                    }
                }
            }
        }
    }

    /// Whether the document differs from the one last loaded, saved or started; one
    /// that does not render counts as changed.
    fn recompute_dirty(&mut self) {
        let now = self.editor.doc.to_deck_string().ok();
        self.editor.doc.dirty = now.is_none() || now != self.editor.saved_text;
    }

    /// Ask before the document's unsaved changes are lost. A load still in flight
    /// is retired: it was agreed to before this question.
    fn ask_to_discard(&mut self, what: DiscardFor) {
        self.editor_load_run = None;
        self.editor.save_status.clear();
        self.editor.pending_discard = Some(what);
    }

    /// Arm the editor's deck load; the binary spawns it for the id minted here.
    fn arm_editor_load(&mut self) {
        self.editor.save_status = "Loading deck into editor…".into();
        let id = self.mint_run();
        self.editor_load_run = Some(id);
    }

    /// Replace the document with the antenna of the form's choices, bound to no file.
    ///
    /// Both paths are cleared, which disables every button that reads the file:
    /// until the first save there is no file to read, and the old one's numbers
    /// would stand beside the new antenna. For the same reason everything solved
    /// or in flight goes. The sweep range becomes the band's and the transformer
    /// the type's, so that the next sweep shows this antenna; the solver stays.
    fn start_new_deck(&mut self) {
        // The form shows a refusal itself, from the same choices.
        let Ok(built) = self.starter.build() else {
            self.active_tab = ActiveTab::Editor;
            return;
        };
        let doc = match crate::solve::load_model_doc_str(&built.deck) {
            Ok(doc) => doc,
            Err(e) => {
                self.editor.error = Some(e);
                return;
            }
        };
        let band = self.starter.band;
        self.set_sweep_range(band.start, band.end, band.step);
        self.sweep_transformer = self.starter.kind.transformer();
        self.deck_path.clear();
        self.vars_path.clear();
        self.path_notice = None;
        self.discard_results_of_another_deck();
        self.trim_wanted = format!("{}", band.centre());
        self.trim_measured.clear();
        let text = doc.to_deck_string().ok();
        self.editor = EditorState {
            builds: text
                .iter()
                .map(|t| (self.starter.clone(), t.clone()))
                .collect(),
            saved_text: text,
            doc,
            loaded: true,
            ..EditorState::default()
        };
        self.active_tab = ActiveTab::Editor;
        self.refresh_editor_preview();
        if let Some((c, r)) = self.viewport.fit_bounds {
            self.viewport.camera.fit(c, r);
        }
    }

    /// The built antenna the editor holds, unless it was edited since.
    pub fn built_antenna(&self) -> Option<&Choice> {
        // First, because a document of a file renders on every draw otherwise.
        if self.editor.builds.is_empty() {
            return None;
        }
        let text = self.editor.doc.to_deck_string().ok()?;
        let (choice, _) = self.editor.builds.iter().find(|(_, t)| *t == text)?;
        Some(choice)
    }

    /// The same, if it is also what the buttons solve: without a file, or as its
    /// file was last saved.
    fn built_antenna_to_solve(&self) -> Option<&Choice> {
        let as_saved = self.editor.file_path.as_ref() == Some(&self.deck_path)
            && !self.editor.doc.dirty
            && self.vars_path.trim().is_empty();
        (self.solves_editor() || as_saved)
            .then(|| self.built_antenna())
            .flatten()
    }

    /// Where the finished sweep has the lowest SWR of the antenna in the editor.
    /// Worked out on each call, so that it goes with the results, the transformer
    /// and the antenna.
    pub fn model_dip(&self) -> Option<f64> {
        let SweepPhase::Done(points) = &self.sweep_phase else {
            return None;
        };
        if self.sweep_of.is_none() || self.sweep_of.as_ref() != self.built_antenna() {
            return None;
        }
        crate::trim::lowest(points, self.sweep_transformer)
    }

    /// The trimmed antenna and what its wires need, or why there is none; `None`
    /// without a sweep to start from.
    fn model_trim(&self) -> Option<Result<Option<(Choice, f64)>, String>> {
        let (choice, dip) = (self.built_antenna()?, self.model_dip()?);
        Some(self.trim_from(dip).and_then(|f| {
            let Some(f) = f else { return Ok(None) };
            let mut next = choice.clone();
            next.trim *= f;
            if (next.trim - 1.0).abs() > crate::trim::MAX_CHANGE {
                return Err(
                    "That is more than a tenth away from the length for this band: build the \
                     antenna for the other band."
                        .into(),
                );
            }
            next.build()?;
            Ok(Some((next, f)))
        }))
    }

    /// New length over old from `is` (MHz) to the wanted frequency.
    fn trim_from(&self, is: f64) -> Result<Option<f64>, String> {
        let wanted = crate::trim::parse_mhz(&self.trim_wanted)
            .ok_or("Type the wanted frequency in MHz, for example 14.1.")?;
        crate::trim::factor(is, wanted)
    }

    /// The line about the antenna in the editor, and whether Apply can do it.
    pub fn model_trim_text(&self) -> (String, bool) {
        let Some(dip) = self.model_dip() else {
            return (
                "Run Sweep finds where this antenna has it; if the lowest point is at an end \
                 of the sweep, click Wider first."
                    .into(),
                false,
            );
        };
        let start = format!("In this model it is at {dip:.3} MHz");
        match self.model_trim() {
            Some(Ok(Some((next, f)))) => {
                let old = self.built_antenna().expect("model_trim has one");
                (
                    format!(
                        "{start}. {}: {:.2} m instead of {:.2} m.",
                        crate::trim::work(old, f),
                        next.main_length(),
                        old.main_length(),
                    ),
                    true,
                )
            }
            Some(Ok(None)) => (format!("{start}, as wanted."), false),
            Some(Err(e)) => (format!("{start}. {e}"), false),
            None => (start, false),
        }
    }

    /// The line about the user's own antenna; empty until a frequency is typed.
    pub fn measured_trim_text(&self) -> String {
        if self.trim_measured.trim().is_empty() {
            return String::new();
        }
        let (Some(is), Some(choice)) = (
            crate::trim::parse_mhz(&self.trim_measured),
            self.built_antenna(),
        ) else {
            return "Type the measured frequency in MHz, for example 13.95.".into();
        };
        match self.trim_from(is) {
            Ok(Some(f)) => {
                let percent = (f - 1.0).abs() * 100.0;
                let work = crate::trim::work(choice, f);
                let careful = if f < 1.0 {
                    " Cut a little less, then measure again."
                } else {
                    " Then measure again."
                };
                format!("{work} ({percent:.1} % of its length).{careful}")
            }
            Ok(None) => "It is there already.".into(),
            Err(e) => e,
        }
    }

    /// Cut the model as its line says: an edit like any other, so it can be undone
    /// and an antenna with a file keeps it.
    fn apply_trim(&mut self) {
        let Some(Ok(Some((next, _)))) = self.model_trim() else {
            return;
        };
        let Ok(doc) = next
            .build()
            .and_then(|b| crate::solve::load_model_doc_str(&b.deck))
        else {
            return;
        };
        let Ok(text) = doc.to_deck_string() else {
            return;
        };
        self.editor.history.before_structural(&self.editor.doc);
        self.editor.doc = doc;
        self.editor.builds.push((next, text));
        self.recompute_dirty();
        self.refresh_editor_preview();
    }

    /// Whether the buttons that solve a deck solve the editor's antenna: it has no
    /// file of its own, and no other file is named.
    fn solves_editor(&self) -> bool {
        self.deck_path.trim().is_empty() && self.editor.loaded && self.editor.file_path.is_none()
    }

    /// Whether there is a deck to solve.
    pub fn has_deck(&self) -> bool {
        !self.deck_path.trim().is_empty() || self.solves_editor()
    }

    /// The deck the next run solves. The one place that decides it: every run and
    /// the caveats beside it ask here.
    pub fn deck_source(&self) -> Option<DeckSource> {
        if self.solves_editor() {
            return Some(DeckSource::Editor(self.editor.doc.to_deck_string()));
        }
        self.has_deck().then(|| DeckSource::File {
            path: self.deck_path.clone(),
            vars: Some(self.vars_path.clone()).filter(|v| !v.is_empty()),
        })
    }

    /// Drop what was solved, and what is being solved, for a deck that the buttons
    /// no longer solve.
    fn discard_results_of_another_deck(&mut self) {
        self.discard_solver_derived_state();
        // The discard empties the strip but leaves a refresh in flight armed.
        self.deck_warnings_run = None;
        self.deck_warnings_range = None;
    }

    /// Says so when the buttons that solve the deck FILE would not solve what the
    /// editor shows: it has no file, belongs to another one, or has unsaved
    /// changes. `None` when they agree or the editor is empty.
    pub fn file_notice(&self) -> Option<String> {
        const READERS: &str = "Solve, Sweep, Pattern, Currents and the 3-D buttons";
        if !self.editor.loaded {
            return None;
        }
        if self.deck_path.trim().is_empty() {
            // Only a first save fills the box, so "save" would not help here.
            if let Some(own) = &self.editor.file_path {
                return Some(format!(
                    "{READERS} read the deck file, and its box is empty; the editor holds {own}."
                ));
            }
            // The antenna has no file, so the buttons solve the editor's.
            return (!self.vars_path.trim().is_empty()).then(|| {
                "The vars file is not used: the antenna in the editor has no file, and its \
                 numbers stand as they are."
                    .to_string()
            });
        }
        let file = &self.deck_path;
        match &self.editor.file_path {
            None => Some(format!(
                "{READERS} read {file}; the editor holds a new antenna without a file."
            )),
            Some(own) if own != file => {
                Some(format!("{READERS} read {file}; the editor holds {own}."))
            }
            Some(_) if self.editor.doc.dirty => Some(format!(
                "{READERS} read {file} as last saved, without the editor's unsaved changes."
            )),
            Some(_) => None,
        }
    }

    /// Rebuild the 3-D preview from the current editor document.
    ///
    /// On any valid edit the document is rendered to deck text and its geometry
    /// rebuilt into `viewport.scene` (no solve) for instant feedback. A validation
    /// or build failure is stored in `editor.error` and the last good preview is
    /// left on screen. The camera is **not** refitted here — edits keep the view
    /// steady; only [`Message::EditDeckLoaded`] frames the geometry.
    fn refresh_editor_preview(&mut self) {
        // FIRST, and unconditionally. Run identity alone does not fix FND-133:
        // both defects in that row are SINGLE-run races — the user loads once, or
        // saves once, then edits while the task is in flight — so the completion
        // arrives carrying the still-current id and the guard accepts it. What
        // makes it stale is the edit, not a newer run, so the edit is what must
        // retire the id.
        //
        // Above the match, not inside its Ok/Ok arm where the viewport legs sit,
        // because typing passes through invalid intermediate states routinely: a
        // half-typed coordinate fails `to_deck_string`, and an edit that cannot
        // render is still an edit that a load would clobber and that a save did
        // not contain.
        //
        // The three viewport legs belong here for the same reason, and used to
        // sit inside the Ok/Ok arm below: an edit that failed validation left
        // them armed, so a currents, pattern or geometry completion still in
        // flight was accepted over the edited document (FND-141). After an edit
        // the editor's document owns the viewport, rendered or not — a file load
        // in flight would clobber the preview with the deck on disk.
        self.editor_load_run = None;
        self.editor_save_run = None;
        // The question was asked about the document before this change.
        self.editor.pending_discard = None;
        // "Loading geometry…" would stand for good once its run is retired.
        if self.viewport.pending_currents.is_some()
            || self.viewport.pending_pattern.is_some()
            || self.viewport.pending_geometry.is_some()
        {
            self.viewport.status.clear();
        }
        self.viewport.pending_currents = None;
        self.viewport.pending_pattern = None;
        self.viewport.pending_geometry = None;
        let text = self.editor.doc.to_deck_string();
        // Without a file the runs solve this text, so results of another one go. An
        // edit that changes nothing in it, such as a second zero, keeps them.
        if self.solves_editor() && self.editor.solved_text.as_ref() != text.as_ref().ok() {
            self.discard_results_of_another_deck();
        }
        self.editor.solved_text = text.as_ref().ok().cloned();
        match text {
            Ok(text) => match crate::solve::load_geometry_str(&text) {
                Ok(geo) => {
                    self.editor.error = None;
                    let (center, radius) = geo.bounds();
                    self.viewport.fit_bounds = Some((center, radius));
                    // The line described the solve or the deck shown before.
                    self.viewport.status = format!("{} wire segments", geo.wires.len());
                    self.viewport.geometry = Some(geo);
                    // Editing the geometry invalidates any solved overlays.
                    self.viewport.currents_ma = None;
                    self.viewport.show_currents = false;
                    self.viewport.grid = None;
                    self.viewport.show_pattern = false;
                    self.viewport.rebuild_scene();
                    self.viewport.rebuild_lobe();
                }
                Err(e) => self.editor.error = Some(e),
            },
            Err(msg) => {
                self.editor.error = Some(msg);
            }
        }
    }

    /// Returns `true` when the single-frequency Solve button should be enabled.
    pub fn can_solve(&self) -> bool {
        self.has_deck() && !matches!(self.phase, SolvePhase::Solving(_))
    }

    /// Returns `true` when the Run Sweep button should be enabled.
    pub fn can_sweep(&self) -> bool {
        self.has_deck()
            && !matches!(
                self.sweep_phase,
                SweepPhase::Running(_) | SweepPhase::Streaming(..)
            )
    }

    /// Returns `true` when the Run Pattern button should be enabled.
    pub fn can_run_pattern(&self) -> bool {
        self.has_deck() && !matches!(self.pattern_phase, PatternPhase::Running(_))
    }

    /// Parse the pattern phi angle; returns `Err` if it is not a valid float.
    pub fn pattern_phi(&self) -> Result<f64, String> {
        self.pattern_phi_deg
            .parse::<f64>()
            .map_err(|_| format!("invalid azimuth angle: '{}'", self.pattern_phi_deg))
    }

    /// Returns `true` when the Run Currents button should be enabled.
    pub fn can_run_currents(&self) -> bool {
        self.has_deck() && !matches!(self.currents_phase, CurrentsPhase::Running(_))
    }

    /// Parse sweep parameters; returns `Err` with a diagnostic if any field is
    /// not a number or the three do not make a range the sweep can run.
    pub fn sweep_params(&self) -> Result<(f64, f64, f64), String> {
        let start = self
            .sweep_start
            .parse::<f64>()
            .map_err(|_| format!("invalid start frequency: '{}'", self.sweep_start))?;
        let end = self
            .sweep_end
            .parse::<f64>()
            .map_err(|_| format!("invalid end frequency: '{}'", self.sweep_end))?;
        let step = self
            .sweep_step
            .parse::<f64>()
            .map_err(|_| format!("invalid step size: '{}'", self.sweep_step))?;
        // `parse::<f64>()` accepts "NaN", "inf" and "-inf"; the shared expander's
        // rule refuses them, and a start at or below zero (FND-056), and a range
        // the job would refuse — the same rule `SweepJob::prepare` applies, so
        // the tab cannot accept what the job then rejects. `start == end` is one
        // point, as `--sweep-config` allows (D5).
        nec_solver::linear_range_len(start, end, step)
            .map_err(|e| crate::solve::range_error_text(e, "start", "end", "step"))?;
        Ok((start, end, step))
    }

    fn set_sweep_range(&mut self, start: f64, end: f64, step: f64) {
        self.sweep_start = start.to_string();
        self.sweep_end = end.to_string();
        self.sweep_step = step.to_string();
    }

    /// The range the Wider button puts in the fields; `None`, and the button is
    /// off, while they hold no range or a single point.
    pub fn wider_sweep(&self) -> Option<(f64, f64, f64)> {
        let (start, end, step) = self.sweep_params().ok()?;
        crate::bands::widen(start, end, step)
    }

    /// The heading of the deck-caveat strip: plain, or naming the swept range the
    /// strip was asked of (FND-344).
    pub fn deck_warnings_heading(&self) -> String {
        match self.deck_warnings_range {
            Some((start, end)) => {
                format!("─── Deck caveats, for the swept range {start}–{end} MHz ───")
            }
            None => "─── Deck caveats ───".to_string(),
        }
    }

    /// Returns sorted rows for the sweep result table (streaming or done).
    pub fn sorted_sweep_rows(&self) -> Vec<SweepPoint> {
        // Derived from `sweep_points()` rather than matching the phase again.
        // This used to be its own `let-else` over `Streaming | Done`, which is
        // `sweep_points()`'s match minus the `Failed` arm — so a sweep that died
        // partway drew its kept points on the chart, the cursor readout and the
        // status line, above a table showing headers and nothing (FND-099). The
        // points are preserved into `Failed(e, kept)` deliberately (FND-033), so
        // the table was discarding data the state had kept on purpose.
        //
        // One phase match, not two: a future phase is now visible to both views
        // or to neither, and cannot be added to one and forgotten in the other.
        let mut v = self.sweep_points().to_vec();
        let asc = self.sweep_sort_asc;
        match self.sweep_sort_col {
            SweepSortCol::FreqMhz => v.sort_by(|a, b| cmp_f64(a.freq_mhz, b.freq_mhz, asc)),
            SweepSortCol::ZRe => v.sort_by(|a, b| cmp_f64(a.z_re, b.z_re, asc)),
            SweepSortCol::ZIm => v.sort_by(|a, b| cmp_f64(a.z_im, b.z_im, asc)),
            SweepSortCol::ZMag => v.sort_by(|a, b| {
                let ma = (a.z_re * a.z_re + a.z_im * a.z_im).sqrt();
                let mb = (b.z_re * b.z_re + b.z_im * b.z_im).sqrt();
                cmp_f64(ma, mb, asc)
            }),
        }
        v
    }

    /// Drop everything that was computed by a solver.
    ///
    /// One function rather than a list at the call site: the Solve, Sweep,
    /// Pattern and Currents panels and the 3-D viewport each hold their own
    /// solved state, and clearing four of the five is how a Hallén pattern ends
    /// up beside an MPIE impedance with nothing saying so. The deck caveats go
    /// too — they are solver-dependent now, and the topology one would otherwise
    /// keep telling a user on MPIE to switch to MPIE.
    ///
    /// Geometry is deliberately kept: it comes from the deck, not from a solve,
    /// and blanking the viewport on a picker change would be a worse experience
    /// for no correctness gain.
    fn discard_solver_derived_state(&mut self) {
        self.phase = SolvePhase::Idle;
        // The swept points live inside the phase, so resetting it drops them.
        self.sweep_phase = SweepPhase::Idle;
        self.sweep_caveats.clear();
        self.pattern_phase = PatternPhase::default();
        self.currents_phase = CurrentsPhase::default();
        self.deck_warnings.clear();
        self.viewport.currents_ma = None;
        self.viewport.grid = None;
        self.viewport.show_currents = false;
        self.viewport.show_pattern = false;
        // Orphan the two SOLVER-derived viewport legs, so a task launched before
        // the switch cannot land afterwards and undo this discard. Geometry is
        // deliberately NOT orphaned: it comes from the deck, `load_geometry_str`
        // does not even take a solver, and a load in flight across a switch still
        // delivers a valid result that should land (FND-116).
        self.viewport.pending_currents = None;
        self.viewport.pending_pattern = None;
        // The line described one of them, unless a geometry load is still running.
        if self.viewport.pending_geometry.is_none() {
            self.viewport.status = match &self.viewport.geometry {
                Some(geo) => format!("{} wire segments", geo.wires.len()),
                None => String::new(),
            };
        }
        self.viewport.rebuild_scene();
        // `rebuild_scene` does not touch the lobe, so the 3-D radiation overlay
        // would otherwise hang in the viewport after its grid was discarded —
        // the most visible version of this defect, since it is drawn over the
        // geometry rather than tucked in a panel.
        self.viewport.rebuild_lobe();
    }

    /// The swept points in their computed (frequency) order — available both
    /// while streaming and once done.
    pub fn sweep_points(&self) -> &[SweepPoint] {
        match &self.sweep_phase {
            SweepPhase::Streaming(_, pts) | SweepPhase::Done(pts) | SweepPhase::Failed(_, pts) => {
                pts
            }
            _ => &[],
        }
    }

    /// The sweep point under the frequency cursor (nearest swept frequency to the
    /// cursor fraction), for the chart readout. `None` if no sweep is loaded.
    pub fn sweep_cursor_point(&self) -> Option<SweepPoint> {
        let pts = self.sweep_points();
        if pts.is_empty() {
            return None;
        }
        let freqs: Vec<f64> = pts.iter().map(|p| p.freq_mhz).collect();
        let (fmin, fmax) = crate::plot::finite_bounds(&freqs)?;
        let target = crate::plot::map_range(f64::from(self.sweep_cursor), 0.0, 1.0, fmin, fmax);
        let idx = crate::plot::nearest_index(&freqs, target)?;
        Some(pts[idx].clone())
    }

    /// The cursor's readout under the sweep chart; empty without a sweep.
    pub fn sweep_cursor_text(&self) -> String {
        self.sweep_cursor_point().map_or_else(String::new, |p| {
            crate::radio_swr::cursor_text(&p, self.sweep_transformer)
        })
    }

    /// What the finished sweep says about the 50 Ω side. Nothing while points still
    /// arrive: a range that ends where the sweep has got to would read as its edge.
    pub fn sweep_summary(&self) -> Vec<String> {
        let (points, stopped) = match &self.sweep_phase {
            SweepPhase::Done(pts) => (pts, false),
            SweepPhase::Failed(_, pts) => (pts, true),
            _ => return Vec::new(),
        };
        crate::radio_swr::summary(points, self.sweep_transformer, stopped)
    }

    /// Human-readable status line for the single-frequency tab.
    pub fn status_text(&self) -> String {
        match &self.phase {
            SolvePhase::Idle => String::from("Ready"),
            SolvePhase::Solving(_) => String::from("Solving…"),
            SolvePhase::Done(r) => format!(
                "Done — {:.3} MHz | Z = {:.2} + j{:.2} Ω",
                r.freq_mhz, r.z_re, r.z_im
            ),
            SolvePhase::Failed(e) => format!("Error: {e}"),
        }
    }

    /// Human-readable status line for the sweep tab.
    pub fn sweep_status_text(&self) -> String {
        match &self.sweep_phase {
            SweepPhase::Idle => String::from("Enter a frequency range and click Run Sweep."),
            SweepPhase::Running(_) => String::from("Sweeping…"),
            SweepPhase::Streaming(_, pts) => {
                format!("Sweeping… {} points{}", pts.len(), shown_feed_suffix(pts))
            }
            SweepPhase::Done(pts) => {
                format!("Done — {} points{}", pts.len(), shown_feed_suffix(pts))
            }
            SweepPhase::Failed(e, pts) if !pts.is_empty() => {
                format!(
                    "Error after {} point(s){}: {e}",
                    pts.len(),
                    shown_feed_suffix(pts)
                )
            }
            SweepPhase::Failed(e, _) => format!("Error: {e}"),
        }
    }

    /// Human-readable status line for the pattern tab.
    pub fn pattern_status_text(&self) -> String {
        match &self.pattern_phase {
            PatternPhase::Idle => String::from("Enter an azimuth angle φ and click Run Pattern."),
            PatternPhase::Running(_) => String::from("Computing pattern…"),
            PatternPhase::Done(pts) => match pts.first() {
                Some(p) => format!("Done — {:.3} MHz | {} points", p.freq_mhz, pts.len()),
                None => String::from("Done — 0 points"),
            },
            PatternPhase::Failed(e) => format!("Error: {e}"),
        }
    }

    /// Human-readable status line for the currents tab.
    pub fn currents_status_text(&self) -> String {
        match &self.currents_phase {
            CurrentsPhase::Idle => String::from("Click Run Currents to compute the distribution."),
            CurrentsPhase::Running(_) => String::from("Computing currents…"),
            CurrentsPhase::Done(pts) => match pts.first() {
                Some(p) => format!("Done — {:.3} MHz | {} segments", p.freq_mhz, pts.len()),
                None => String::from("Done — 0 segments"),
            },
            CurrentsPhase::Failed(e) => format!("Error: {e}"),
        }
    }

    /// Map pattern points to display rows with a normalised bar-width fraction
    /// (0 = minimum, 1 = maximum gain point).
    ///
    /// Gain values are normalised linearly relative to the maximum.  Points
    /// below the minimum are clamped to 0.  Suitable for rendering a polar bar.
    pub fn pattern_display_rows(&self) -> Vec<PatternDisplayRow> {
        let PatternPhase::Done(pts) = &self.pattern_phase else {
            return Vec::new();
        };
        // Clamp extremely negative sentinel values (-999.99 dB) before normalising.
        let valid: Vec<f64> = pts
            .iter()
            .map(|p| p.gain_total_dbi)
            .filter(|&g| g > -500.0)
            .collect();
        if valid.is_empty() {
            return Vec::new();
        }
        let max_g = valid.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let min_g = valid.iter().copied().fold(f64::INFINITY, f64::min);
        let range = (max_g - min_g).max(1e-12);

        pts.iter()
            .map(|p| {
                let g = p.gain_total_dbi.max(min_g);
                PatternDisplayRow {
                    theta_deg: p.theta_deg,
                    phi_deg: p.phi_deg,
                    gain_dbi: p.gain_total_dbi,
                    bar_width_frac: ((g - min_g) / range).clamp(0.0, 1.0),
                }
            })
            .collect()
    }

    /// Map current distribution to display bars with normalised bar-width
    /// fraction (0 = zero current, 1 = peak current segment).
    pub fn current_display_bars(&self) -> Vec<CurrentDisplayBar> {
        let CurrentsPhase::Done(pts) = &self.currents_phase else {
            return Vec::new();
        };
        let max_mag = pts.iter().map(|p| p.current_mag_ma).fold(0.0_f64, f64::max);
        let norm = max_mag.max(1e-30);
        pts.iter()
            .map(|p| CurrentDisplayBar {
                seg_idx: p.seg_idx,
                current_mag_ma: p.current_mag_ma,
                bar_width_frac: (p.current_mag_ma / norm).clamp(0.0, 1.0),
            })
            .collect()
    }
}

/// One row in the pattern display table, with a normalised bar-width fraction.
#[derive(Debug, Clone, PartialEq)]
pub struct PatternDisplayRow {
    pub theta_deg: f64,
    pub phi_deg: f64,
    pub gain_dbi: f64,
    /// Fraction 0..=1 for bar rendering (1 = peak gain point).
    pub bar_width_frac: f64,
}

/// One bar in the current-distribution chart, with a normalised bar-width fraction.
#[derive(Debug, Clone, PartialEq)]
pub struct CurrentDisplayBar {
    pub seg_idx: usize,
    pub current_mag_ma: f64,
    /// Fraction 0..=1 for bar rendering (1 = peak current segment).
    pub bar_width_frac: f64,
}

fn cmp_f64(a: f64, b: f64, asc: bool) -> std::cmp::Ordering {
    let ord = a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal);
    if asc {
        ord
    } else {
        ord.reverse()
    }
}
