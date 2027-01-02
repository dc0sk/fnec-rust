// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! `nec_gui` library — state machine and solve logic shared between
//! the iced binary and the headless test suite.

pub mod app_state;
pub mod bands;
pub mod camera;
pub mod deck_write;
pub mod dialog_path;
pub mod mesh;
pub mod model_doc;
pub mod plot;
pub mod radio_swr;
pub mod session;
pub mod solve;
pub mod starter;
pub mod sweep_stream;
pub mod trim;

#[cfg(test)]
#[path = "../../../crates/nec_solver/tests/support/unsplit_runs.rs"]
mod unsplit_runs;
