// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! fnec-gui — iced desktop frontend for the fnec antenna-modelling engine.
//!
//! Run with:
//! ```text
//! cargo run -p nec-gui
//! ```

mod sweep_plot;
mod viewport;

use iced::keyboard::{Key, Modifiers};
use iced::widget::pane_grid::{Axis, Split};
use iced::widget::{
    button, canvas, checkbox, column, container, pane_grid, pick_list, progress_bar, row,
    scrollable, shader, slider, text, text_input,
};
use iced::{Border, Element, Length, Subscription, Task, Theme};
use nec_gui::app_state::{
    ActiveTab, AppState, CurrentsPhase, DiscardFor, Message, PatternPhase, SolvePhase, SweepPhase,
    SweepSortCol, ViewportMsg,
};
use nec_gui::bands::BANDS;
use nec_gui::model_doc::{ControlEdit, ControlKind, PostSlot, WireField, WireRow};
use nec_gui::plot::PlotMetric;
use nec_gui::radio_swr::Transformer;
use nec_gui::session::Session;
use nec_gui::solve::{
    current_distribution_deck_str, deck_warnings, load_currents_path, load_geometry_path,
    load_model_doc_path, pattern_grid_path, pattern_slice_deck_str, read_deck_text, solve_deck_str,
    SolveResult, SweepPoint,
};
use nec_gui::starter::{Kind, Soil};
use std::path::PathBuf;

/// Read the deck ONCE and give the same text to the task that uses it and to the
/// caveat refresh armed alongside it (FND-072).
///
/// They were two independent reads of the file, so the caveat strip could
/// describe a different deck from the one just solved — saved in between, or a
/// vars file changed. `warn` is the refresh's run, when one was armed.
fn read_deck_once(
    path: PathBuf,
    vars: Option<String>,
    solver: nec_gui::solve::SolverKind,
    warn: Option<nec_gui::app_state::RunId>,
    use_text: impl FnOnce(Result<String, String>) -> Task<Message> + Send + 'static,
) -> Task<Message> {
    let mut use_text = Some(use_text);
    Task::perform(async move { read_deck_text(&path, vars.as_deref()) }, |t| t).then(
        move |text: Result<String, String>| {
            let mut tasks = Vec::with_capacity(2);
            if let Some(f) = use_text.take() {
                tasks.push(f(text.clone()));
            }
            if let Some(run) = warn {
                tasks.push(Task::perform(
                    async move { text.map(|t| deck_warnings(&t, solver)).unwrap_or_default() },
                    move |w| Message::DeckWarnings(run, w),
                ));
            }
            Task::batch(tasks)
        },
    )
}

/// The caveat refresh for deck text already in hand (FND-072): a sweep read
/// the file itself, and Apply+Solve solves the editor's document, not the file.
fn deck_warnings_for_text(
    text: String,
    solver: nec_gui::solve::SolverKind,
    run: nec_gui::app_state::RunId,
) -> Task<Message> {
    Task::perform(async move { deck_warnings(&text, solver) }, move |w| {
        Message::DeckWarnings(run, w)
    })
}

fn main() -> iced::Result {
    iced::application("fnec-gui — Antenna Modeler", FnecGui::update, FnecGui::view)
        .subscription(FnecGui::subscription)
        .theme(|_| Theme::Dark)
        .window_size((1280.0, 800.0))
        .run()
}

/// Map a Ctrl/Cmd-modified key press to an editor undo/redo message.
///
/// `Ctrl+Z` undoes, `Ctrl+Shift+Z` / `Ctrl+Y` redoes. Only wired while the Edit
/// tab is active (see [`FnecGui::subscription`]), so it never shadows typing in
/// the other tabs.
fn editor_hotkey(key: Key, mods: Modifiers) -> Option<Message> {
    if !mods.command() {
        return None;
    }
    match key.as_ref() {
        Key::Character(c) if c.eq_ignore_ascii_case("z") => Some(if mods.shift() {
            Message::EditRedo
        } else {
            Message::EditUndo
        }),
        Key::Character(c) if c.eq_ignore_ascii_case("y") => Some(Message::EditRedo),
        _ => None,
    }
}

/// Which workbench pane a `pane_grid` cell holds.
#[derive(Debug, Clone, Copy)]
enum Pane {
    /// Controls + result tables (deck path, tabs, feedpoint/sweep/pattern/currents).
    Main,
    /// The always-visible GPU 3-D viewport.
    Viewport,
}

/// Root application struct wrapping the headless [`AppState`] plus the (iced-only)
/// pane layout. The single divider's `Split` id is kept so a resize needs only
/// the new ratio (which is all the core `Message::PaneResized` carries).
#[derive(Debug)]
struct FnecGui {
    state: AppState,
    panes: pane_grid::State<Pane>,
    main_split: Split,
}

impl Default for FnecGui {
    fn default() -> Self {
        let (mut panes, main) = pane_grid::State::new(Pane::Main);
        let (_, split) = panes
            .split(Axis::Vertical, main, Pane::Viewport)
            .expect("initial pane split");
        // Give the controls pane a bit less than half by default.
        panes.resize(split, 0.42);
        // Restore the last session (deck/vars paths, sweep range, camera, view
        // options) if one was saved; otherwise start fresh.
        let mut state = AppState::default();
        if let Some(session) = Session::load() {
            session.apply_to(&mut state);
        }
        Self {
            state,
            panes,
            main_split: split,
        }
    }
}

impl FnecGui {
    /// Listen for undo/redo hotkeys, but only while the wire editor is open.
    fn subscription(&self) -> Subscription<Message> {
        if self.state.active_tab == ActiveTab::Editor {
            iced::keyboard::on_key_press(editor_hotkey)
        } else {
            Subscription::none()
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        // Read once, up front: every task spawned below must use the solver that
        // was selected when the user acted, not one a later message changed.
        let solver = self.state.solver;
        let spawn_solve = matches!(message, Message::Solve);
        let spawn_sweep = matches!(message, Message::RunSweep);
        let spawn_pattern = matches!(message, Message::RunPattern);
        let spawn_currents = matches!(message, Message::RunCurrents);
        let spawn_geometry = matches!(message, Message::LoadGeometry);
        let spawn_currents_3d = matches!(message, Message::LoadCurrents);
        let spawn_pattern_3d = matches!(message, Message::LoadPattern3d);
        let spawn_save = matches!(message, Message::SaveDeck);
        let spawn_apply_solve = matches!(message, Message::EditApplySolve);
        // Any action that reads the deck refreshes its caveats, so they are current
        // on whichever tab the user is looking at — not only the Solve panel.
        let refresh_warnings = nec_gui::app_state::refreshes_deck_warnings(&message);
        let persist = nec_gui::app_state::persists_to_session(&message);
        // Pane resize is an iced-layout concern handled here (not in AppState).
        if let Message::PaneResized(ratio) = message {
            self.panes.resize(self.main_split, ratio);
        }
        let load_before = self.state.current_edit_load_run();
        self.state.apply(&message);
        // The reducer decides whether a load starts (it asks first when the
        // editor has unsaved changes), so the spawn follows a freshly armed run.
        let spawn_edit_load = matches!(message, Message::EditDeckLoad | Message::DiscardConfirmed)
            && self.state.current_edit_load_run().is_some()
            && self.state.current_edit_load_run() != load_before;

        if persist {
            // Fails soft: a missing config dir just skips persistence.
            //
            // Synchronous on purpose, unlike the dialogs (FND-071): a few hundred
            // bytes, and two saves spawned as tasks could complete out of order
            // and leave the OLDER session on disk. Ordering is worth more here
            // than the microseconds.
            let _ = Session::from_state(&self.state).save();
        }

        // Every task below that reads the deck also feeds the caveat refresh from
        // the same text, and sets this so the fallback read at the end is skipped.
        let warn_run = if refresh_warnings {
            self.state.current_deck_warnings_run()
        } else {
            None
        };
        let mut warnings_spawned = false;

        let primary = if spawn_solve {
            let path = PathBuf::from(self.state.deck_path.clone());
            let vars: Option<String> = if self.state.vars_path.is_empty() {
                None
            } else {
                Some(self.state.vars_path.clone())
            };
            // The id is read back from the state AFTER `apply` minted it, so the
            // binary stamps tasks with the run the reducer actually issued and
            // cannot invent one — `RunId`'s field is private.
            let run = self
                .state
                .current_solve_run()
                .expect("solve was just armed");
            warnings_spawned = true;
            read_deck_once(path, vars, solver, warn_run, move |text| {
                Task::perform(
                    async move { text.and_then(|t| solve_deck_str(&t, solver)) },
                    move |r| Message::SolveComplete(run, r),
                )
            })
        } else if spawn_sweep {
            // Parse parameters (validated in apply; if invalid, sweep_phase becomes
            // SweepPhase::Running but we guard here to surface the error correctly).
            match self.state.sweep_params() {
                Ok((start, end, step)) => {
                    let path = PathBuf::from(self.state.deck_path.clone());
                    let vars: Option<String> = if self.state.vars_path.is_empty() {
                        None
                    } else {
                        Some(self.state.vars_path.clone())
                    };
                    // Read + substitute now (fast, surfaces file errors early), then
                    // stream the per-frequency solves so the chart fills in live.
                    let run = self
                        .state
                        .current_sweep_run()
                        .expect("sweep was just armed");
                    match read_deck_text(&path, vars.as_deref()) {
                        Ok(deck_text) => {
                            // The strip for a sweep is the JOB's, asked of the swept
                            // frequencies and sent by the stream (FND-344), not a
                            // second read of the deck's `FR` spawned beside it.
                            warnings_spawned = warn_run.is_some();
                            Task::run(
                                iced::stream::channel(64, move |mut output| async move {
                                    // The body lives in `sweep_stream` so its messages
                                    // can be asserted: inline here, deleting any of its
                                    // sends left the whole suite green (FND-034).
                                    nec_gui::sweep_stream::run_sweep_stream(
                                        warn_run,
                                        run,
                                        deck_text,
                                        start,
                                        end,
                                        step,
                                        solver,
                                        &mut output,
                                    )
                                    .await;
                                }),
                                |m| m,
                            )
                        }
                        Err(e) => {
                            self.state.apply(&Message::SweepComplete(run, Err(e)));
                            Task::none()
                        }
                    }
                }
                Err(e) => {
                    // Surface parameter error as a completed sweep failure. The id
                    // is still the one just armed, so the failure lands on the run
                    // it belongs to.
                    let run = self
                        .state
                        .current_sweep_run()
                        .expect("sweep was just armed");
                    self.state.apply(&Message::SweepComplete(run, Err(e)));
                    Task::none()
                }
            }
        } else if spawn_pattern {
            match self.state.pattern_phi() {
                Ok(phi_deg) => {
                    let path = PathBuf::from(self.state.deck_path.clone());
                    let vars: Option<String> = if self.state.vars_path.is_empty() {
                        None
                    } else {
                        Some(self.state.vars_path.clone())
                    };
                    let run = self
                        .state
                        .current_pattern_run()
                        .expect("pattern was just armed");
                    warnings_spawned = true;
                    read_deck_once(path, vars, solver, warn_run, move |text| {
                        Task::perform(
                            async move {
                                text.and_then(|t| pattern_slice_deck_str(&t, phi_deg, solver))
                            },
                            move |r| Message::PatternComplete(run, r),
                        )
                    })
                }
                Err(e) => {
                    let run = self
                        .state
                        .current_pattern_run()
                        .expect("pattern was just armed");
                    self.state.apply(&Message::PatternComplete(run, Err(e)));
                    Task::none()
                }
            }
        } else if spawn_currents {
            let path = PathBuf::from(self.state.deck_path.clone());
            let vars: Option<String> = if self.state.vars_path.is_empty() {
                None
            } else {
                Some(self.state.vars_path.clone())
            };
            let run = self
                .state
                .current_currents_run()
                .expect("currents was just armed");
            warnings_spawned = true;
            read_deck_once(path, vars, solver, warn_run, move |text| {
                Task::perform(
                    async move { text.and_then(|t| current_distribution_deck_str(&t, solver)) },
                    move |r| Message::CurrentsComplete(run, r),
                )
            })
        } else if spawn_geometry {
            let path = PathBuf::from(self.state.deck_path.clone());
            let vars: Option<String> = if self.state.vars_path.is_empty() {
                None
            } else {
                Some(self.state.vars_path.clone())
            };
            let run = self
                .state
                .current_geometry_run()
                .expect("geometry load was just armed");
            Task::perform(
                async move { load_geometry_path(&path, vars.as_deref()) },
                move |r| Message::GeometryLoaded(run, r),
            )
        } else if spawn_currents_3d {
            let path = PathBuf::from(self.state.deck_path.clone());
            let vars: Option<String> = if self.state.vars_path.is_empty() {
                None
            } else {
                Some(self.state.vars_path.clone())
            };
            let run = self
                .state
                .current_viewport_currents_run()
                .expect("viewport currents was just armed");
            Task::perform(
                async move { load_currents_path(&path, vars.as_deref(), solver) },
                move |r| Message::CurrentsSolved(run, r),
            )
        } else if spawn_pattern_3d {
            let path = PathBuf::from(self.state.deck_path.clone());
            let vars: Option<String> = if self.state.vars_path.is_empty() {
                None
            } else {
                Some(self.state.vars_path.clone())
            };
            let run = self
                .state
                .current_viewport_pattern_run()
                .expect("viewport pattern was just armed");
            Task::perform(
                async move { pattern_grid_path(&path, vars.as_deref(), solver) },
                move |r| Message::Pattern3dComplete(run, r),
            )
        } else if spawn_edit_load {
            let path = PathBuf::from(self.state.deck_path.clone());
            let vars: Option<String> = if self.state.vars_path.is_empty() {
                None
            } else {
                Some(self.state.vars_path.clone())
            };
            let run = self
                .state
                .current_edit_load_run()
                .expect("the editor load was just armed");
            Task::perform(
                async move { load_model_doc_path(&path, vars.as_deref()) },
                move |r| Message::EditDeckLoaded(run, r),
            )
        } else if spawn_save {
            // Render the edited deck and write it back over the file this
            // document belongs to — which is NOT `deck_path`. That field is
            // chrome the user can retype without loading, and cloning it live
            // meant "load A, retype B, Save" truncated B with A's text (FND-103).
            //
            // Both values come from the reducer now: it decides whether a save
            // happens at all (a document with no file refuses and arms nothing)
            // and which file it targets. This branch follows, and can no longer
            // pick a path of its own.
            let (Some(run), Some(path)) = (
                self.state.current_edit_save_run(),
                self.state.save_target().map(str::to_owned),
            ) else {
                return Task::none();
            };
            match self.state.editor.doc.to_deck_string() {
                Ok(text) => Task::perform(
                    async move {
                        // Temp-then-rename: an interrupted save must not
                        // leave half a deck (FND-152).
                        nec_gui::deck_write::save_deck_file(std::path::Path::new(&path), &text)
                            .map(|()| path)
                    },
                    move |r| Message::DeckSaved(run, r),
                ),
                Err(msg) => {
                    self.state.apply(&Message::DeckSaved(run, Err(msg)));
                    Task::none()
                }
            }
        } else if spawn_apply_solve {
            // Solve the edited in-memory deck (apply() already validated it and set
            // the Solving phase; on an invalid deck it recorded the error instead).
            match self.state.editor.doc.to_deck_string() {
                Ok(text) => {
                    let run = self
                        .state
                        .current_solve_run()
                        .expect("Apply+Solve was just armed");
                    // The caveats describe the document being solved, not the
                    // file on disk it may since have diverged from (FND-072).
                    let warn = match warn_run {
                        Some(w) => {
                            warnings_spawned = true;
                            deck_warnings_for_text(text.clone(), solver, w)
                        }
                        None => Task::none(),
                    };
                    let solve =
                        Task::perform(async move { solve_deck_str(&text, solver) }, move |r| {
                            Message::SolveComplete(run, r)
                        });
                    Task::batch([solve, warn])
                }
                Err(_) => Task::none(),
            }
        } else if matches!(message, Message::BrowseDeck) {
            // Async dialogs, run as tasks: the blocking `rfd::FileDialog` held the
            // event loop for as long as the dialog was open (FND-071). The chosen
            // path comes back as the ordinary message, whose persistence is the
            // reducer's `persists_to_session` rule rather than a save here.
            Task::perform(
                rfd::AsyncFileDialog::new()
                    .add_filter("NEC deck", &["nec", "txt"])
                    .pick_file(),
                // Not lossy text: that names another file (FND-434).
                |h| h.map(|h| nec_gui::dialog_path::picked_deck_message(h.path())),
            )
            .then(|m| match m {
                Some(m) => Task::done(m),
                None => Task::none(),
            })
        } else if matches!(message, Message::BrowseVars) {
            Task::perform(
                rfd::AsyncFileDialog::new()
                    .add_filter("Vars file", &["toml", "json"])
                    .pick_file(),
                |h| h.map(|h| nec_gui::dialog_path::picked_vars_message(h.path())),
            )
            .then(|m| match m {
                Some(m) => Task::done(m),
                None => Task::none(),
            })
        } else if matches!(message, Message::BrowseSaveDeck) {
            // The run was armed by `apply` above, and the document rendered now:
            // the write is of the document as it was when Save as… was chosen,
            // and an edit made while the dialog is open retires the run, so its
            // completion is dropped rather than marking newer edits saved.
            let run = self
                .state
                .current_edit_save_run()
                .expect("Save as… armed a save run in apply()");
            let rendered = self.state.editor.doc.to_deck_string();
            Task::perform(
                async move {
                    let handle = rfd::AsyncFileDialog::new()
                        .add_filter("NEC deck", &["nec", "txt"])
                        .set_file_name("antenna.nec")
                        .save_file()
                        .await?;
                    // Refused before anything is written when the path is not
                    // valid Unicode: its lossy text names another file (FND-434).
                    Some(nec_gui::dialog_path::save_to_picked(
                        handle.path(),
                        rendered,
                    ))
                },
                |r| r,
            )
            .then(move |saved| match saved {
                Some(saved) => Task::done(Message::DeckSaved(run, saved)),
                // Cancelled: nothing written, nothing to report.
                None => Task::none(),
            })
        } else {
            Task::none()
        };

        if refresh_warnings && !warnings_spawned {
            // Nothing above read the deck (a solver switch): read it for the
            // caveats alone.
            let path = PathBuf::from(self.state.deck_path.clone());
            let vars: Option<String> = if self.state.vars_path.is_empty() {
                None
            } else {
                Some(self.state.vars_path.clone())
            };
            let run = self
                .state
                .current_deck_warnings_run()
                .expect("a caveat refresh was just armed");
            let warn = Task::perform(
                async move {
                    read_deck_text(&path, vars.as_deref())
                        .map(|t| deck_warnings(&t, solver))
                        .unwrap_or_default()
                },
                move |w| Message::DeckWarnings(run, w),
            );
            Task::batch([primary, warn])
        } else {
            primary
        }
    }

    fn view(&self) -> Element<'_, Message> {
        // GUI-CHK-006: xnec2c-style single window — a resizable split with the
        // controls/results on the left and the always-visible 3-D viewport right.
        let grid = pane_grid::PaneGrid::new(&self.panes, |_id, kind, _maximized| {
            let body: Element<Message> = match kind {
                Pane::Main => self.main_pane(),
                Pane::Viewport => self.viewport_view(),
            };
            // A bordered, filled container makes the inter-pane gap read as a
            // visible divider (the pane_grid split itself only highlights on hover).
            pane_grid::Content::new(container(body).padding(6).style(pane_container_style))
        })
        .on_resize(8, |e| Message::PaneResized(e.ratio))
        .spacing(6)
        .width(Length::Fill)
        .height(Length::Fill);

        container(grid).padding(6).into()
    }

    /// The left workbench pane: deck inputs, tab bar, and the active result table.
    fn main_pane(&self) -> Element<'_, Message> {
        let tab = |label: &str, on: ActiveTab| {
            let caption = if self.state.active_tab == on {
                format!("[ {label} ]")
            } else {
                format!("  {label}  ")
            };
            button(text(caption)).on_press(Message::TabSelected(on))
        };
        let tab_bar = row![
            tab("Solve", ActiveTab::Solve),
            tab("Sweep", ActiveTab::Sweep),
            tab("Pattern", ActiveTab::Pattern),
            tab("Currents", ActiveTab::Currents),
            tab("Edit", ActiveTab::Editor),
        ]
        .spacing(4)
        // Rows of buttons wrap: a row wider than the pane squeezes its last
        // button to a sliver, and in a default window that was this Edit tab.
        .wrap();

        // The solver picker sits with the deck inputs, above the tab bar's
        // content: it applies to every tab, so putting it inside one of them
        // would suggest it only governs that view.
        let solver_row = row![
            text("Solver:").width(Length::Fixed(80.0)),
            pick_list(
                &nec_gui::solve::SolverKind::ALL[..],
                Some(self.state.solver),
                Message::SolverSelected,
            ),
            text(nec_gui::solve::solver_hint(self.state.solver)).width(Length::Fill),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);

        let path_row = row![
            text("Deck file:").width(Length::Fixed(80.0)),
            text_input("Path to .nec file…", &self.state.deck_path)
                .on_input(Message::DeckPathChanged)
                .width(Length::Fill),
            button(text("Browse…")).on_press(Message::BrowseDeck),
            button(text("New antenna")).on_press(Message::NewDeck),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);

        let vars_row = row![
            text("Vars file:").width(Length::Fixed(80.0)),
            text_input(
                "Optional: path to .toml or .json vars file (for $VAR decks)…",
                &self.state.vars_path,
            )
            .on_input(Message::VarsPathChanged)
            .width(Length::Fill),
            button(text("Browse…")).on_press(Message::BrowseVars),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);

        let tab_content: Element<Message> = match self.state.active_tab {
            ActiveTab::Solve => self.solve_view(),
            ActiveTab::Sweep => self.sweep_view(),
            ActiveTab::Pattern => self.pattern_view(),
            ActiveTab::Currents => self.currents_view(),
            ActiveTab::Editor => self.editor_view(),
            // The viewport is its own pane now; this tab is unreachable via UI.
            ActiveTab::Viewport => self.solve_view(),
        };

        // Deck-level caveats sit above the tab content rather than inside one
        // panel: they describe the deck, so they are just as true on the Sweep,
        // Pattern and Currents tabs, which used to show nothing at all.
        //
        // The marker is the plain word, not a "⚠": iced's default font has no glyph
        // for U+26A0 and renders it as a tofu box — confirmed on screen, not
        // assumed. Box-drawing (─) and Ω do render, so the rule is to stay inside
        // what the shipped font actually covers rather than trusting symbol support.
        let mut caveats = column![].spacing(2);
        if !self.state.deck_warnings.is_empty() {
            caveats = caveats.push(text(self.state.deck_warnings_heading()));
            for w in &self.state.deck_warnings {
                caveats = caveats.push(text(format!("warning: {w}")).width(Length::Fill));
            }
        }

        // A refused Browse… pick, under the rows it is about (FND-434).
        let path_notice = column![].push_maybe(
            self.state
                .path_notice
                .as_ref()
                .map(|n| text(format!("refused: {n}")).width(Length::Fill)),
        );

        // The question, on every tab as the New antenna button is.
        let discard_question = self.state.editor.pending_discard.map(|what| {
            let (question, yes) = match what {
                DiscardFor::New => (
                    "The antenna in the editor has unsaved changes. Discard them?".to_string(),
                    "Discard and start new",
                ),
                DiscardFor::Load => (
                    format!(
                        "The antenna in the editor has unsaved changes. Discard them and load {}?",
                        self.state.deck_path
                    ),
                    "Discard and load",
                ),
            };
            column![
                text(question).width(Length::Fill),
                row![
                    button(text(yes)).on_press(Message::DiscardConfirmed),
                    button(text("Keep editing")).on_press(Message::DiscardCancelled),
                ]
                .spacing(8),
            ]
            .spacing(4)
        });
        // Which antenna the file-reading buttons solve, when it is not the editor's.
        let file_notice = self
            .state
            .file_notice()
            .map(|n| text(format!("note: {n}")).width(Length::Fill));
        // One block, so that what is absent takes no room.
        let notices = path_notice
            .push_maybe(discard_question)
            .push_maybe(file_notice)
            .spacing(8);

        scrollable(
            column![
                tab_bar,
                path_row,
                vars_row,
                notices,
                solver_row,
                caveats,
                tab_content
            ]
            .spacing(12)
            .padding(12),
        )
        .into()
    }

    // ── Single-frequency solve view ──────────────────────────────────────
    /// GUI-CHK-001: the GPU 3-D viewport. Phase 0 renders a shader-widget spike
    /// (a triangle) to prove the iced-0.13 custom-wgpu integration; later phases
    /// replace it with the wire geometry, currents, and pattern lobe.
    fn viewport_view(&self) -> Element<'_, Message> {
        let load_btn = if self.state.deck_path.is_empty() {
            button("Load geometry")
        } else {
            button("Load geometry").on_press(Message::LoadGeometry)
        };
        let status = text(if self.state.viewport.status.is_empty() {
            "Load a deck's geometry to view it in 3-D (wires, axes, ground grid).".to_string()
        } else {
            self.state.viewport.status.clone()
        });
        let reset_btn = if self.state.viewport.fit_bounds.is_some() {
            button("Reset view").on_press(Message::Viewport(ViewportMsg::ResetView))
        } else {
            button("Reset view")
        };
        let currents_btn = if self.state.deck_path.is_empty() {
            button("Solve currents")
        } else {
            button("Solve currents").on_press(Message::LoadCurrents)
        };
        let currents_toggle = checkbox("Color by |I|", self.state.viewport.show_currents)
            .on_toggle(Message::ToggleCurrents);
        let pattern_btn = if self.state.deck_path.is_empty() {
            button("Solve pattern")
        } else {
            button("Solve pattern").on_press(Message::LoadPattern3d)
        };
        let pattern_toggle = checkbox("Show pattern", self.state.viewport.show_pattern)
            .on_toggle(Message::TogglePattern);
        let axes_toggle = checkbox("Axes", self.state.viewport.scene_opts.show_axes)
            .on_toggle(Message::ToggleAxes);
        let grid_toggle = checkbox("Grid", self.state.viewport.scene_opts.show_grid)
            .on_toggle(Message::ToggleGrid);
        // Two shorter control rows instead of one long one — a single row of every
        // button + the status text is wider than the pane and forces the whole
        // window to overflow (iced rows do not wrap).
        let geo_controls = row![load_btn, currents_btn, currents_toggle]
            .spacing(10)
            .align_y(iced::Alignment::Center);
        let view_controls = row![
            pattern_btn,
            pattern_toggle,
            axes_toggle,
            grid_toggle,
            reset_btn
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        // Long free-form text must be Fill-width so it wraps to the pane instead of
        // widening it (text defaults to Shrink = single unbroken line).
        let status = status.width(Length::Fill);
        let hint: Element<Message> = match self.state.viewport.current_range_ma() {
            Some((lo, hi)) if self.state.viewport.show_currents => text(format!(
                "|I| legend: cold {lo:.2} mA → hot {hi:.2} mA   · drag orbit · wheel zoom · middle-drag pan"
            ))
            .width(Length::Fill)
            .into(),
            _ => text("· drag = orbit · wheel = zoom · middle/right-drag = pan")
                .width(Length::Fill)
                .into(),
        };
        let scene = shader(viewport::Scene::new(&self.state.viewport))
            .width(Length::Fill)
            .height(Length::Fill);
        column![
            geo_controls,
            view_controls,
            status,
            hint,
            container(scene).width(Length::Fill).height(Length::Fill)
        ]
        .spacing(8)
        .into()
    }

    fn solve_view(&self) -> Element<'_, Message> {
        let solve_btn = if self.state.can_solve() {
            button("Solve").on_press(Message::Solve)
        } else {
            button("Solve")
        };
        let status = text(self.state.status_text());
        let result_section: Element<Message> = match &self.state.phase {
            SolvePhase::Done(r) => impedance_view(r),
            _ => text("").into(),
        };
        column![solve_btn, status, result_section].spacing(8).into()
    }

    // ── Sweep view ───────────────────────────────────────────────────────
    fn sweep_view(&self) -> Element<'_, Message> {
        let field = |label, hint, value, on: fn(String) -> Message| {
            row![text(label), text_input(hint, value).on_input(on).width(80)]
                .spacing(4)
                .align_y(iced::Alignment::Center)
        };
        // Both fill the fields and start nothing: a sweep cannot be stopped, and on
        // a large deck it takes minutes.
        let bands = row(BANDS.map(|b| {
            button(text(b.label).size(13))
                .on_press(Message::SweepBandSelected(b))
                .padding([3, 6])
                .into()
        }))
        .push(
            button(text("Wider").size(13))
                .on_press_maybe(self.state.wider_sweep().map(|_| Message::SweepWider))
                .padding([3, 6]),
        )
        .spacing(4)
        .wrap();

        let freq_inputs = row![
            field(
                "Start (MHz):",
                "e.g. 14.0",
                &self.state.sweep_start,
                Message::SweepStartChanged,
            ),
            field(
                "End (MHz):",
                "e.g. 18.0",
                &self.state.sweep_end,
                Message::SweepEndChanged,
            ),
            field(
                "Step (MHz):",
                "e.g. 0.5",
                &self.state.sweep_step,
                Message::SweepStepChanged,
            ),
        ]
        .spacing(12)
        .wrap();

        let run_btn = if self.state.can_sweep() {
            button("Run Sweep").on_press(Message::RunSweep)
        } else {
            button("Run Sweep")
        };

        let status = text(self.state.sweep_status_text());

        let result_section: Element<Message> = match &self.state.sweep_phase {
            SweepPhase::Streaming(..) | SweepPhase::Done(_) => self.sweep_chart_and_table(),
            // A sweep that failed at point 400 of 500 still has 399 real answers,
            // and the caveats above describe *them*. Hiding the chart left those
            // caveats standing next to an error with nothing to point at
            // (FND-033). The status line says how many the run got through.
            SweepPhase::Failed(_, pts) if !pts.is_empty() => self.sweep_chart_and_table(),
            _ => text("").into(),
        };

        // One line per distinct caveat, never one per swept point (FND-014/042).
        let caveat: Element<Message> = column(
            self.state
                .sweep_caveats
                .iter()
                .map(|w| text(format!("warning: {w}")).size(12).into()),
        )
        .spacing(2)
        .into();

        let summary = column(
            self.state
                .sweep_summary()
                .into_iter()
                .map(|line| text(line).size(13).into()),
        )
        .spacing(2);

        column![
            bands,
            freq_inputs,
            run_btn,
            status,
            caveat,
            summary,
            result_section
        ]
        .spacing(8)
        .into()
    }

    /// The sweep chart (SWR/|Z| canvas + metric picker + frequency cursor) above
    /// the sortable result table (GUI-CHK-009).
    fn sweep_chart_and_table(&self) -> Element<'_, Message> {
        let metric_row = row![
            text("Chart:"),
            pick_list(
                &PlotMetric::ALL[..],
                Some(self.state.sweep_metric),
                Message::SweepMetricSelected,
            ),
            text("Transformer:"),
            pick_list(
                &Transformer::ALL[..],
                Some(self.state.sweep_transformer),
                Message::SweepTransformerSelected,
            ),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center)
        .wrap();

        let chart = canvas(sweep_plot::SweepPlot {
            points: self.state.sweep_points().to_vec(),
            metric: self.state.sweep_metric,
            transformer: self.state.sweep_transformer,
            cursor_frac: self.state.sweep_cursor,
        })
        .width(Length::Fill)
        .height(Length::Fixed(220.0));

        let cursor_readout = text(self.state.sweep_cursor_text()).width(Length::Fill);

        let cursor_slider = slider(
            0.0..=1.0,
            self.state.sweep_cursor,
            Message::SweepCursorChanged,
        )
        .step(0.001_f32);

        column![
            metric_row,
            chart,
            cursor_readout,
            cursor_slider,
            sweep_result_table(self),
        ]
        .spacing(8)
        .into()
    }
}

// ── Styling ───────────────────────────────────────────────────────────────────

/// Pane background + border. The 1-px border on each pane, combined with the
/// pane_grid spacing, gives a divider that is always visible (the split handle
/// itself only highlights while the cursor rests on it).
fn pane_container_style(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    container::Style {
        background: Some(palette.background.weak.color.into()),
        border: Border {
            color: palette.background.strong.color,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..container::Style::default()
    }
}

// ── Wire-editor row widgets (GUI-CHK-007) ─────────────────────────────────────

/// Column width for the integer fields (tag, segments).
const W_INT: Length = Length::Fixed(52.0);
/// Column width for the coordinate/radius fields.
const W_COORD: Length = Length::Fixed(74.0);
/// Column width for the delete button.
const W_DEL: Length = Length::Fixed(52.0);

/// One field text box in a wire row. Borrows the field string, so the returned
/// element's lifetime is tied to the [`WireRow`] (the row can't be `'static`).
fn wire_cell(row: usize, field: WireField, value: &str, width: Length) -> Element<'_, Message> {
    text_input("", value)
        .on_input(move |v| Message::EditWireField {
            row,
            field,
            value: v,
        })
        .width(width)
        .into()
}

/// One editable wire row: nine text boxes + a delete button.
fn wire_edit_row(row: usize, w: &WireRow) -> Element<'_, Message> {
    iced::widget::row![
        wire_cell(row, WireField::Tag, &w.tag, W_INT),
        wire_cell(row, WireField::Segments, &w.segments, W_INT),
        wire_cell(row, WireField::X1, &w.x1, W_COORD),
        wire_cell(row, WireField::Y1, &w.y1, W_COORD),
        wire_cell(row, WireField::Z1, &w.z1, W_COORD),
        wire_cell(row, WireField::X2, &w.x2, W_COORD),
        wire_cell(row, WireField::Y2, &w.y2, W_COORD),
        wire_cell(row, WireField::Z2, &w.z2, W_COORD),
        wire_cell(row, WireField::Radius, &w.radius, W_COORD),
        button(text("Del"))
            .on_press(Message::EditWireDelete(row))
            .width(W_DEL),
    ]
    .spacing(4)
    .into()
}

// ── Control-card editors (GUI-CHK-008) ────────────────────────────────────────

/// Width for the mnemonic label at the start of a control row.
const W_MNEMONIC: Length = Length::Fixed(34.0);

/// A control-card text field; `make` is the [`ControlEdit`] tuple-variant
/// constructor for this field (e.g. `ControlEdit::ExVr`).
fn ctrl_cell(
    slot: usize,
    value: &str,
    width: Length,
    make: fn(String) -> ControlEdit,
) -> Element<'_, Message> {
    text_input("", value)
        .on_input(move |v| Message::EditControl {
            slot,
            edit: make(v),
        })
        .width(width)
        .into()
}

/// A labelled control-card text field (`label: [box]`).
fn ctrl_field<'a>(
    slot: usize,
    label: &'static str,
    value: &'a str,
    width: Length,
    make: fn(String) -> ControlEdit,
) -> Element<'a, Message> {
    row![text(label), ctrl_cell(slot, value, width, make)]
        .spacing(3)
        .align_y(iced::Alignment::Center)
        .into()
}

/// A ground-type pick-list choice (`GN I1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct GroundChoice(i32);
impl std::fmt::Display for GroundChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self.0 {
            -1 => "-1 none",
            0 => "0 reflection",
            1 => "1 perfect",
            2 => "2 finite",
            _ => "?",
        };
        f.write_str(s)
    }
}
const GROUND_CHOICES: [GroundChoice; 4] = [
    GroundChoice(-1),
    GroundChoice(0),
    GroundChoice(1),
    GroundChoice(2),
];

/// An `LD` load-type pick-list choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LoadChoice(i32);
impl std::fmt::Display for LoadChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self.0 {
            0 => "0 series RLC",
            1 => "1 parallel RLC",
            2 => "2 series (per-m)",
            3 => "3 parallel (per-m)",
            4 => "4 impedance Z",
            5 => "5 wire conductivity",
            _ => "?",
        };
        f.write_str(s)
    }
}
const LOAD_CHOICES: [LoadChoice; 6] = [
    LoadChoice(0),
    LoadChoice(1),
    LoadChoice(2),
    LoadChoice(3),
    LoadChoice(4),
    LoadChoice(5),
];

/// An `FR` step-type pick-list choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StepChoice(u32);
impl std::fmt::Display for StepChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0 == 0 {
            "0 linear"
        } else {
            "1 multiplicative"
        })
    }
}
const STEP_CHOICES: [StepChoice; 2] = [StepChoice(0), StepChoice(1)];

/// Build an inline editor for one post slot, or `None` for a preserved card that
/// has no editor (comments, GE, RP, EN, …).
fn control_editor_row(slot: usize, s: &PostSlot) -> Option<Element<'_, Message>> {
    let r: Element<Message> = match s {
        PostSlot::Ex(ex) => row![
            text("EX").width(W_MNEMONIC),
            ctrl_field(slot, "type", &ex.kind, W_INT, ControlEdit::ExKind),
            ctrl_field(slot, "tag", &ex.tag, W_INT, ControlEdit::ExTag),
            ctrl_field(slot, "seg", &ex.segment, W_INT, ControlEdit::ExSegment),
            ctrl_field(slot, "Vr", &ex.vr, W_COORD, ControlEdit::ExVr),
            ctrl_field(slot, "Vi", &ex.vi, W_COORD, ControlEdit::ExVi),
            control_del_button(slot),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center)
        .into(),
        PostSlot::Gn(gn) => row![
            text("GN").width(W_MNEMONIC),
            pick_list(
                GROUND_CHOICES,
                Some(GroundChoice(gn.ground_type)),
                move |c| {
                    Message::EditControl {
                        slot,
                        edit: ControlEdit::GnType(c.0),
                    }
                }
            ),
            ctrl_field(slot, "εr", &gn.eps_r, W_COORD, ControlEdit::GnEps),
            ctrl_field(slot, "σ", &gn.sigma, W_COORD, ControlEdit::GnSigma),
            control_del_button(slot),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center)
        .into(),
        PostSlot::Ld(ld) => row![
            text("LD").width(W_MNEMONIC),
            pick_list(LOAD_CHOICES, Some(LoadChoice(ld.load_type)), move |c| {
                Message::EditControl {
                    slot,
                    edit: ControlEdit::LdType(c.0),
                }
            }),
            ctrl_field(slot, "tag", &ld.tag, W_INT, ControlEdit::LdTag),
            ctrl_field(slot, "segₐ", &ld.seg_first, W_INT, ControlEdit::LdSegFirst),
            ctrl_field(slot, "segᵦ", &ld.seg_last, W_INT, ControlEdit::LdSegLast),
            ctrl_field(slot, "F1", &ld.f1, W_COORD, ControlEdit::LdF1),
            ctrl_field(slot, "F2", &ld.f2, W_COORD, ControlEdit::LdF2),
            ctrl_field(slot, "F3", &ld.f3, W_COORD, ControlEdit::LdF3),
            control_del_button(slot),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center)
        .into(),
        PostSlot::Fr(fr) => row![
            text("FR").width(W_MNEMONIC),
            pick_list(STEP_CHOICES, Some(StepChoice(fr.step_type)), move |c| {
                Message::EditControl {
                    slot,
                    edit: ControlEdit::FrStepType(c.0),
                }
            }),
            ctrl_field(slot, "steps", &fr.steps, W_INT, ControlEdit::FrSteps),
            ctrl_field(
                slot,
                "MHz",
                &fr.frequency_mhz,
                W_COORD,
                ControlEdit::FrFrequency
            ),
            ctrl_field(slot, "Δ", &fr.step_mhz, W_COORD, ControlEdit::FrStep),
            control_del_button(slot),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center)
        .into(),
        PostSlot::Other(_) => return None,
    };
    Some(r)
}

/// The per-row delete button shared by all control-card editors.
fn control_del_button(slot: usize) -> Element<'static, Message> {
    button(text("Del"))
        .on_press(Message::EditDeleteControl(slot))
        .width(W_DEL)
        .into()
}

// ── Stand-alone helper widgets ────────────────────────────────────────────────

/// Small impedance result widget for the single-frequency tab.
fn impedance_view(r: &SolveResult) -> Element<'_, Message> {
    let mut col = column![text("─── Result ───")].spacing(4);
    // One line per fact, from the pure producer the tests read: a deck with
    // several sources names each feed by its tag and segment (FND-336).
    for line in nec_gui::solve::impedance_lines(r) {
        col = col.push(text(line));
    }
    // Surface solver caveats (unreliable topology, deferred ground, unsupported
    // loads) so the GUI never presents a wrong number as trustworthy. Plain word,
    // not "⚠": the default font has no U+26A0 glyph and drew a tofu box here.
    for w in &r.warnings {
        col = col.push(text(format!("warning: {w}")).width(Length::Fill));
    }
    col.into()
}

/// Sortable sweep result table.  Borrows the full `FnecGui` to access sort state.
fn sweep_result_table(app: &FnecGui) -> Element<'_, Message> {
    let rows = app.state.sorted_sweep_rows();

    // ── Column headers with sort buttons ─────────────────────────────────
    let sort_indicator = |col: SweepSortCol| -> &'static str {
        if app.state.sweep_sort_col == col {
            if app.state.sweep_sort_asc {
                " ▲"
            } else {
                " ▼"
            }
        } else {
            ""
        }
    };

    let hdr_freq = button(text(format!(
        "Freq (MHz){}",
        sort_indicator(SweepSortCol::FreqMhz)
    )))
    .on_press(Message::SweepSortBy(SweepSortCol::FreqMhz))
    .width(Length::Fixed(110.0));
    let hdr_zre = button(text(format!(
        "Z_re (Ω){}",
        sort_indicator(SweepSortCol::ZRe)
    )))
    .on_press(Message::SweepSortBy(SweepSortCol::ZRe))
    .width(Length::Fixed(110.0));
    let hdr_zim = button(text(format!(
        "Z_im (Ω){}",
        sort_indicator(SweepSortCol::ZIm)
    )))
    .on_press(Message::SweepSortBy(SweepSortCol::ZIm))
    .width(Length::Fixed(110.0));
    let hdr_zmag = button(text(format!(
        "|Z| (Ω){}",
        sort_indicator(SweepSortCol::ZMag)
    )))
    .on_press(Message::SweepSortBy(SweepSortCol::ZMag))
    .width(Length::Fixed(110.0));

    let header_row = row![hdr_freq, hdr_zre, hdr_zim, hdr_zmag].spacing(4);

    // ── Data rows ─────────────────────────────────────────────────────────
    let mut data_col = column![header_row].spacing(2);
    for pt in rows.into_iter() {
        data_col = data_col.push(sweep_row(pt));
    }

    scrollable(data_col).height(Length::Fixed(280.0)).into()
}

fn sweep_row(pt: SweepPoint) -> Element<'static, Message> {
    let zmag = (pt.z_re * pt.z_re + pt.z_im * pt.z_im).sqrt();
    row![
        text(format!("{:.3}", pt.freq_mhz)).width(Length::Fixed(110.0)),
        text(format!("{:.3}", pt.z_re)).width(Length::Fixed(110.0)),
        text(format!("{:+.3}", pt.z_im)).width(Length::Fixed(110.0)),
        text(format!("{:.3}", zmag)).width(Length::Fixed(110.0)),
    ]
    .spacing(4)
    .into()
}

// ── FnecGui methods for the new tabs (PH3-CHK-011) ───────────────────────────

impl FnecGui {
    // ── Pattern view ─────────────────────────────────────────────────────
    fn pattern_view(&self) -> Element<'_, Message> {
        let phi_row = row![
            text("Azimuth φ (°):").width(Length::Fixed(110.0)),
            text_input("e.g. 0", &self.state.pattern_phi_deg)
                .on_input(Message::PatternPhiChanged)
                .width(Length::Fixed(80.0)),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);

        let run_btn = if self.state.can_run_pattern() {
            button("Run Pattern").on_press(Message::RunPattern)
        } else {
            button("Run Pattern")
        };

        let status = text(self.state.pattern_status_text());

        let result_section: Element<Message> = match &self.state.pattern_phase {
            PatternPhase::Done(_) => pattern_table(self),
            _ => text("").into(),
        };

        column![phi_row, run_btn, status, result_section]
            .spacing(8)
            .into()
    }

    // ── Wire editor (GUI-CHK-007) ─────────────────────────────────────────
    /// The new-antenna form: its choices, and what Build gives or why it cannot.
    fn starter_form(&self) -> Element<'_, Message> {
        let choice = &self.state.starter;
        let built = choice.build();
        let build_btn = button("Build").on_press_maybe(built.is_ok().then_some(Message::NewDeck));
        let result = match built {
            Ok(b) => text(format!("Build gives: {}", b.summary)),
            Err(e) => text(format!("refused: {e}")),
        };
        column![
            row![
                pick_list(
                    &Kind::ALL[..],
                    Some(choice.kind),
                    Message::StarterKindSelected
                ),
                pick_list(&BANDS[..], Some(choice.band), Message::StarterBandSelected),
                pick_list(
                    &Soil::ALL[..],
                    Some(choice.soil),
                    Message::StarterSoilSelected
                ),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center)
            .wrap(),
            row![
                text(format!("Height {} (m):", choice.kind.height_of())),
                text_input("10", &choice.height)
                    .on_input(Message::StarterHeightChanged)
                    .width(Length::Fixed(70.0)),
                build_btn,
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
            result.size(13).width(Length::Fill),
        ]
        .spacing(6)
        .into()
    }

    fn editor_view(&self) -> Element<'_, Message> {
        let load_btn = if self.state.deck_path.is_empty() {
            button("Load deck into editor")
        } else {
            button("Load deck into editor").on_press(Message::EditDeckLoad)
        };

        if !self.state.editor.loaded {
            return column![
                self.starter_form(),
                load_btn,
                text(
                    "Build a new antenna, or load a deck to edit its GW wires. \
                     Every valid edit previews live in the 3-D view."
                )
                .width(Length::Fill),
            ]
            .spacing(8)
            .into();
        }

        let header = row![
            text("Tag").width(W_INT),
            text("Segs").width(W_INT),
            text("x1").width(W_COORD),
            text("y1").width(W_COORD),
            text("z1").width(W_COORD),
            text("x2").width(W_COORD),
            text("y2").width(W_COORD),
            text("z2").width(W_COORD),
            text("radius").width(W_COORD),
            text("").width(W_DEL),
        ]
        .spacing(4);

        let mut table = column![header].spacing(3);
        for (i, w) in self.state.editor.doc.wires.iter().enumerate() {
            table = table.push(wire_edit_row(i, w));
        }
        let table = scrollable(table)
            // With a spacing the bar has its own room; without, it covers the last row.
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::default().spacing(4),
            ))
            .width(Length::Fill);

        let add_btn = button("+ Add wire").on_press(Message::EditWireAdd);
        let save_btn = button("Save deck").on_press(Message::SaveDeck);
        let save_as_btn = button("Save as…").on_press(Message::BrowseSaveDeck);
        let undo_btn = if self.state.editor.history.can_undo() {
            button("Undo").on_press(Message::EditUndo)
        } else {
            button("Undo")
        };
        let redo_btn = if self.state.editor.history.can_redo() {
            button("Redo").on_press(Message::EditRedo)
        } else {
            button("Redo")
        };

        let apply_btn = button("Apply + Solve").on_press(Message::EditApplySolve);

        let dirty = if self.state.editor.doc.dirty {
            "  •unsaved"
        } else {
            ""
        };
        let status: Element<Message> = match &self.state.editor.error {
            // Same missing-glyph reason as the caveats strip: no U+26A0 in the font.
            Some(e) => text(format!("error: {e}")).width(Length::Fill).into(),
            None => text(format!(
                "Preview OK — {} wire(s){dirty}",
                self.state.editor.doc.wire_count()
            ))
            .width(Length::Fill)
            .into(),
        };
        let save_status = text(self.state.editor.save_status.clone()).width(Length::Fill);

        // Which file `Save` will write to, stated rather than implied.
        //
        // Not decoration. `Save` targets the document's own file, which can
        // differ from the deck path in the chrome above — retype that box, or
        // use "Save as…", and the two diverge. Before FND-103 they could not
        // diverge because Save simply used the chrome, which is exactly how it
        // came to truncate an unrelated file. Fixing the target without showing
        // it would leave the user unable to tell where Save goes except by
        // clicking it.
        let editing_line = text(
            match (self.state.save_target(), &self.state.editor.file_path) {
                (Some(p), _) => format!("Editing: {p}"),
                // Loaded through a vars file: Save would overwrite the template's
                // tokens, so it is refused and the line says why (FND-153).
                (None, Some(p)) if self.state.editor.from_template => {
                    format!("Editing: {p} (template with vars — Save as… only)")
                }
                (None, _) => "Editing: (no file yet — use Save as…)".to_string(),
            },
        )
        .width(Length::Fill);

        // ── Sources & environment (EX/GN/LD/FR editors) ──────────────────────
        let add_bar = row![
            text("Sources & environment"),
            button(text("+ Ground")).on_press(Message::EditAddControl(ControlKind::Gn)),
            button(text("+ Load")).on_press(Message::EditAddControl(ControlKind::Ld)),
            button(text("+ Source")).on_press(Message::EditAddControl(ControlKind::Ex)),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center)
        .wrap();
        let mut controls = column![].spacing(4);
        let mut any_control = false;
        for (i, slot) in self.state.editor.doc.post_slots().iter().enumerate() {
            if let Some(editor) = control_editor_row(i, slot) {
                controls = controls.push(editor);
                any_control = true;
            }
        }
        if !any_control {
            controls = controls
                .push(text("(no EX / GN / LD / FR cards in this deck)").width(Length::Fill));
        }
        let controls = scrollable(controls)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::default().spacing(4),
            ))
            .width(Length::Fill);

        let solve_line = text(self.state.status_text()).width(Length::Fill);

        column![
            self.starter_form(),
            row![
                load_btn,
                add_btn,
                undo_btn,
                redo_btn,
                save_btn,
                save_as_btn,
                apply_btn
            ]
            .spacing(8)
            .wrap(),
            table,
            status,
            // Outside the scrolled part, where it could not wrap.
            add_bar,
            controls,
            solve_line,
            editing_line,
            save_status,
        ]
        .spacing(8)
        .into()
    }

    // ── Currents view ─────────────────────────────────────────────────────
    fn currents_view(&self) -> Element<'_, Message> {
        let run_btn = if self.state.can_run_currents() {
            button("Run Currents").on_press(Message::RunCurrents)
        } else {
            button("Run Currents")
        };

        let status = text(self.state.currents_status_text());

        let result_section: Element<Message> = match &self.state.currents_phase {
            CurrentsPhase::Done(_) => currents_bars(self),
            _ => text("").into(),
        };

        column![run_btn, status, result_section].spacing(8).into()
    }
}

/// Pattern slice result table: θ column + gain dBi column + text bar.
fn pattern_table(app: &FnecGui) -> Element<'_, Message> {
    let rows = app.state.pattern_display_rows();

    let header = row![
        text("θ (°)").width(Length::Fixed(70.0)),
        text("Gain (dBi)").width(Length::Fixed(90.0)),
        text("Pattern").width(Length::Fill),
    ]
    .spacing(4);

    let mut col = column![header].spacing(2);
    for r in rows.into_iter() {
        col = col.push(pattern_row(r));
    }

    scrollable(col).height(Length::Fixed(300.0)).into()
}

fn pattern_row(r: nec_gui::app_state::PatternDisplayRow) -> Element<'static, Message> {
    row![
        text(format!("{:5.1}", r.theta_deg)).width(Length::Fixed(70.0)),
        text(format!("{:+7.2}", r.gain_dbi)).width(Length::Fixed(90.0)),
        magnitude_bar(r.bar_width_frac as f32),
    ]
    .spacing(4)
    .align_y(iced::Alignment::Center)
    .into()
}

/// A proportional bar drawn as a real widget (iced `progress_bar`), replacing the
/// old Unicode block-character bars that rendered as tofu in the default font.
fn magnitude_bar(frac: f32) -> Element<'static, Message> {
    container(
        progress_bar(0.0..=1.0, frac.clamp(0.0, 1.0))
            .width(Length::Fill)
            .height(Length::Fixed(14.0)),
    )
    .width(Length::Fill)
    .into()
}

/// Current-distribution bar chart.
fn currents_bars(app: &FnecGui) -> Element<'_, Message> {
    let bars = app.state.current_display_bars();

    let header = row![
        text("Seg").width(Length::Fixed(50.0)),
        text("|I| (mA)").width(Length::Fixed(90.0)),
        text("Magnitude").width(Length::Fill),
    ]
    .spacing(4);

    let mut col = column![header].spacing(2);
    for b in bars.into_iter() {
        col = col.push(current_bar_row(b));
    }

    scrollable(col).height(Length::Fixed(300.0)).into()
}

fn current_bar_row(b: nec_gui::app_state::CurrentDisplayBar) -> Element<'static, Message> {
    row![
        text(format!("{:4}", b.seg_idx)).width(Length::Fixed(50.0)),
        text(format!("{:8.4}", b.current_mag_ma)).width(Length::Fixed(90.0)),
        magnitude_bar(b.bar_width_frac as f32),
    ]
    .spacing(4)
    .align_y(iced::Alignment::Center)
    .into()
}
