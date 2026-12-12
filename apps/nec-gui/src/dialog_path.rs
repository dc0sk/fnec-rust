// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! What the GUI does with the path a native file dialog answers (FND-434).
//!
//! The GUI keeps every path as text: the path bar is a text input, the session
//! file is TOML strings, and the editor's document is bound to a `String`. A
//! dialog is the one source of a path that is not valid Unicode, and the binary
//! turned it into text with `to_string_lossy()`, which names another file: Browse
//! then failed "cannot read" on a name the user never chose, and **Save as…
//! wrote the deck to a different file** from the one confirmed in the dialog.
//! Such a path is now refused where the dialog answers, as the CLI refuses one
//! on its command line (FND-433). The binary's dialog closures only call these
//! functions; `main_rs_turns_no_path_into_lossy_text` holds it to that.
//!
//! Reachable through the XDG portal, which hands back the path's bytes. Without
//! a portal rfd falls back to zenity, whose answer it reads as UTF-8: a pick that
//! is not one comes back as a cancel, so nothing is written and nothing is said.

use std::path::Path;

use crate::app_state::Message;

/// The picked path as text, or the refusal naming it. The path is quoted with
/// `Debug`, which shows a byte that is not Unicode escaped (`\xE9`), so the user
/// sees which file or folder to rename.
pub fn dialog_path_text(path: &Path) -> Result<String, String> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        format!(
            "the chosen path {path:?} is not valid Unicode; the GUI keeps paths as \
             text, so rename the file or folder whose name shows an escaped byte"
        )
    })
}

/// The message for a deck picked with Browse….
pub fn picked_deck_message(path: &Path) -> Message {
    match dialog_path_text(path) {
        Ok(p) => Message::DeckPathChanged(p),
        Err(e) => Message::PathRefused(format!("Deck file: {e}")),
    }
}

/// The message for a vars file picked with Browse….
pub fn picked_vars_message(path: &Path) -> Message {
    match dialog_path_text(path) {
        Ok(p) => Message::VarsPathChanged(p),
        Err(e) => Message::PathRefused(format!("Vars file: {e}")),
    }
}

/// Save as…: write `rendered` to the picked path and answer the path written,
/// or refuse a path that is not valid Unicode before anything is written — the
/// answer becomes the document's file, which a later plain Save writes to.
pub fn save_to_picked(path: &Path, rendered: Result<String, String>) -> Result<String, String> {
    let text_path = dialog_path_text(path)?;
    let text = rendered?;
    crate::deck_write::save_deck_file(Path::new(&text_path), &text).map(|()| text_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The binary's dialogs go through this module and nothing else: a call site
    /// reverted to `to_string_lossy()` or `display()` passes every test of the
    /// functions above, so the binary's source is held to it here.
    #[test]
    fn main_rs_turns_no_path_into_lossy_text() {
        let main = include_str!("main.rs");
        for banned in ["to_string_lossy", ".display()"] {
            let lines: Vec<(usize, &str)> = main
                .lines()
                .enumerate()
                .filter(|(_, l)| l.contains(banned))
                .map(|(i, l)| (i + 1, l.trim()))
                .collect();
            assert!(
                lines.is_empty(),
                "main.rs turns a path into text with `{banned}`; use \
                 nec_gui::dialog_path (FND-434): {lines:?}"
            );
        }
        // The dialogs do call it (a test that finds no banned call in a file
        // that no longer has dialogs proves nothing).
        for wired in [
            "picked_deck_message",
            "picked_vars_message",
            "save_to_picked",
        ] {
            assert!(main.contains(wired), "main.rs no longer calls {wired}");
        }
    }

    /// The refusal is shown, leaves the paths as they were, is not saved to the
    /// session, and is cleared by the next path change or Browse….
    #[test]
    fn a_refused_pick_is_a_notice_that_the_next_path_change_clears() {
        use crate::app_state::{persists_to_session, AppState};
        let mut s = AppState::default();
        s.apply(&Message::DeckPathChanged("/decks/a.nec".into()));
        let refused = Message::PathRefused("Deck file: the chosen path …".into());
        assert!(!persists_to_session(&refused));
        s.apply(&refused);
        assert_eq!(
            s.path_notice.as_deref(),
            Some("Deck file: the chosen path …")
        );
        assert_eq!(s.deck_path, "/decks/a.nec");
        s.apply(&Message::VarsPathChanged("/decks/v.toml".into()));
        assert_eq!(s.path_notice, None);
        s.apply(&refused);
        s.apply(&Message::BrowseDeck);
        assert_eq!(s.path_notice, None);
    }

    #[test]
    fn a_unicode_pick_is_its_text() {
        let p = Path::new("/home/u/Antennen/Dipol Ω.nec");
        assert_eq!(
            dialog_path_text(p).as_deref(),
            Ok("/home/u/Antennen/Dipol Ω.nec")
        );
        match picked_deck_message(p) {
            Message::DeckPathChanged(s) => assert_eq!(s, "/home/u/Antennen/Dipol Ω.nec"),
            m => panic!("a Unicode deck pick gave {m:?}"),
        }
        match picked_vars_message(p) {
            Message::VarsPathChanged(s) => assert_eq!(s, "/home/u/Antennen/Dipol Ω.nec"),
            m => panic!("a Unicode vars pick gave {m:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_pick_that_is_not_unicode_is_refused_naming_its_byte() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let p = Path::new(OsStr::from_bytes(b"/home/u/lat\xe9n/a.nec"));
        let e = dialog_path_text(p).expect_err("refused");
        assert!(e.contains(r"lat\xE9n"), "{e}");
        assert!(e.contains("not valid Unicode"), "{e}");
        match picked_deck_message(p) {
            Message::PathRefused(m) => assert!(m.starts_with("Deck file: the chosen path"), "{m}"),
            m => panic!("a deck pick that is not Unicode gave {m:?}"),
        }
        match picked_vars_message(p) {
            Message::PathRefused(m) => assert!(m.starts_with("Vars file: the chosen path"), "{m}"),
            m => panic!("a vars pick that is not Unicode gave {m:?}"),
        }
    }

    /// The byte is in the file's own name, in a directory that exists: the lossy
    /// path `a\u{FFFD}.nec` was writable there, so the old code wrote it and
    /// answered `Ok`. (A bad byte in a directory name fails either way, the lossy
    /// directory not existing.) The refusal comes first: nothing is written.
    #[cfg(unix)]
    #[test]
    fn save_as_to_a_name_that_is_not_unicode_writes_nothing() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        // A few bytes, removed below; `CARGO_TARGET_TMPDIR` exists only for
        // integration tests (as `deck_write`'s own scratch).
        let dir = std::env::temp_dir().join(format!("fnec-save-as-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch");
        let bad = dir.join(OsStr::from_bytes(b"a\xe9.nec"));
        let e = save_to_picked(&bad, Ok("GW 1 1 0 0 0 0 0 1 0.001\nGE\nEN\n".into()))
            .expect_err("refused");
        assert!(
            e.starts_with("the chosen path"),
            "the refusal, not a failed save: {e}"
        );
        let left: Vec<_> = std::fs::read_dir(&dir).expect("read scratch").collect();
        assert!(left.is_empty(), "nothing written, found {left:?}");

        // The control: a Unicode name in the same directory is written.
        let good = dir.join("a\u{e9}.nec");
        let written = save_to_picked(&good, Ok("GE\nEN\n".into())).expect("written");
        assert_eq!(written, good.to_str().expect("unicode"));
        assert_eq!(
            std::fs::read_to_string(&good).expect("read back"),
            "GE\nEN\n"
        );
        std::fs::remove_dir_all(&dir).expect("remove scratch");
    }
}
