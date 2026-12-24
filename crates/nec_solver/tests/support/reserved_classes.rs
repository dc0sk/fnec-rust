// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The Hallén gate's reserved row classes (FND-504/505; PR 9 spec §8.2, §16): the
//! antennas no process may solve in the linear basis before the one run of their
//! registration in `apps/nec-cli/tests/data/hallen-gate/holdout.toml`.
//!
//! One table for two readers. `hallen_gate.rs` never starts `fnec --hallen-basis
//! linear` on a row of one of these classes without a result or `HALLEN_GATE_ONE_RUN`,
//! so its linear pass cannot see that such a row still refuses. That is checked here in
//! process, by classification alone: `hallen_session.rs`'s unit test asks the session's
//! refusal seam for the slug of every committed deck of these classes. Until PR 9d the two
//! `--ground-solver sommerfeld` rows were refused earlier, by the argument parser; the
//! one-run rule holds them since.
//!
//! A class whose route solves stays here with `None` for its slug: implementing the route
//! does not lift the one-run rule.

/// Row class, and the slug its rows refuse with in the linear basis, or `None` once
/// their route solves (`ground-contact`, PR 9b; `array`, 9c; the grounds, 9d;
/// `plane-wave`, 9e; `junction` and `radius-step`, 9h: every one of them now).
pub const RESERVED_CLASSES: &[(&str, Option<&str>)] = &[
    ("plane-wave", None),
    ("ground-contact", None),
    ("ground-image", None),
    ("ground-finite", None),
    ("junction", None),
    ("radius-step", None),
    ("array", None),
];

/// `None` for a class that is not reserved; else what its rows are refused with, if they
/// are.
pub fn reserved_refusal(class: &str) -> Option<Option<&'static str>> {
    RESERVED_CLASSES
        .iter()
        .find(|(c, _)| *c == class)
        .map(|(_, slug)| *slug)
}
