// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! A deck's bytes as text and back, losslessly, for the 4nec2 kernel role
//! (FND-489). 4nec2 writes the `.inp` in its code page and reads the `.out` in
//! the same code page; the kernel only has to hand a comment's bytes back as it
//! found them. So the deck is not decoded: an ASCII byte stays itself, and a
//! byte `b >= 0x80` becomes the private-use character `U+EF00 + b`
//! (`U+EF80..=U+EFFF`), which [`text_to_bytes`] turns back into `b`.
//!
//! Every mapped character is neither whitespace nor a separator to the parser,
//! so the parser sees the deck's ASCII as it does today. Latin-1 would not do:
//! fnec's own text holds characters in `U+0080..=U+00FF` (`°`), which would map
//! back to single bytes, and U+0085 and U+00A0 are White_Space, so `trim()` would
//! eat the bytes 0x85 and 0xA0. The map is unambiguous because no workspace
//! source holds a character in `U+EF80..=U+EFFF` (the test below).

/// The first character of the map: byte `b` is `MAP_BASE + b`.
const MAP_BASE: u32 = 0xEF00;

/// The deck's bytes as text: ASCII as it stands, a byte `b >= 0x80` as
/// `U+EF00 + b`. Total and lossless ([`text_to_bytes`] is its inverse).
pub(crate) fn bytes_to_text(raw: &[u8]) -> String {
    raw.iter()
        .map(|&b| {
            if b.is_ascii() {
                char::from(b)
            } else {
                // `MAP_BASE + b` is in `U+EF80..=U+EFFF`, never a surrogate.
                char::from_u32(MAP_BASE + u32::from(b)).unwrap_or(char::REPLACEMENT_CHARACTER)
            }
        })
        .collect()
}

/// A deck file's bytes as the kernel reads them: [`bytes_to_text`], except that a
/// leading UTF-8 byte-order mark (EF BB BF) becomes the one character U+FEFF, so
/// the parser names the mark in its refusal as it does for a UTF-8 read (FND-502)
/// instead of quoting three private-use characters glued to the first card's
/// name. Still lossless: [`text_to_bytes`] writes U+FEFF back as EF BB BF.
pub(crate) fn deck_file_text(raw: &[u8]) -> String {
    match raw.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(rest) => format!("\u{FEFF}{}", bytes_to_text(rest)),
        None => bytes_to_text(raw),
    }
}

/// Text back to bytes: a character in `U+EF80..=U+EFFF` as its byte, any
/// other character as its UTF-8.
pub(crate) fn text_to_bytes(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        match u32::from(c).checked_sub(MAP_BASE) {
            Some(b @ 0x80..=0xFF) => out.push(b as u8),
            _ => {
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FND-502: a byte-order mark reaches the parser as U+FEFF, which names it,
    /// and the text still maps back to the file's bytes.
    #[test]
    fn a_byte_order_mark_is_one_character_and_round_trips() {
        let raw = b"\xEF\xBB\xBFCM f\xFCr\nEN\n";
        let text = deck_file_text(raw);
        assert!(text.starts_with("\u{FEFF}CM "), "{text:?}");
        assert_eq!(text_to_bytes(&text), raw.to_vec());
        let err = nec_parser::parse(&text).err().expect("refused").to_string();
        assert!(
            err.contains("a UTF-8 byte-order mark (the bytes EF BB BF"),
            "{err}"
        );
        assert_eq!(deck_file_text(b"CM x\n"), bytes_to_text(b"CM x\n"));
    }

    #[test]
    fn every_byte_round_trips() {
        for b in 0u8..=255 {
            let text = bytes_to_text(&[b]);
            assert_eq!(text.chars().count(), 1, "byte {b:#04x}");
            assert_eq!(text_to_bytes(&text), [b], "byte {b:#04x}");
        }
        let all: Vec<u8> = (0u8..=255).collect();
        assert_eq!(text_to_bytes(&bytes_to_text(&all)), all);
        let deck = b"CM f\xfcr \x81\x83\x5c\r\n";
        assert_eq!(text_to_bytes(&bytes_to_text(deck)), deck);
    }

    #[test]
    fn ascii_stays_as_it_is() {
        let ascii = b"CM dipole\r\nGW 1 21 0 0 -5 0 0 5 0.001\r\n";
        assert_eq!(bytes_to_text(ascii).as_bytes(), ascii);
        // A byte above 0x7F is one character in the map's range.
        assert_eq!(
            bytes_to_text(b"\xfc").chars().collect::<Vec<_>>(),
            [char::from_u32(MAP_BASE + 0xFC).unwrap()]
        );
    }

    /// fnec's own text keeps its UTF-8: a `°` or `…` in a message is not taken
    /// for a deck byte, as it would be under Latin-1.
    #[test]
    fn other_characters_keep_their_utf8() {
        assert_eq!(text_to_bytes("°…"), "°…".as_bytes());
        assert_eq!(
            text_to_bytes("\u{ef7f}\u{f000}"),
            "\u{ef7f}\u{f000}".as_bytes()
        );
    }

    /// Latin-1 is rejected for a second reason: U+0085 and U+00A0 are
    /// White_Space, so `trim()` would eat the bytes 0x85 and 0xA0 at a field's
    /// end. Their mapped characters are not whitespace.
    #[test]
    fn mapped_bytes_are_not_whitespace_as_latin1_would_be() {
        for b in [0x85u8, 0xa0] {
            assert!(char::from(b).is_whitespace(), "{b:#04x} under Latin-1");
            let text = bytes_to_text(&[b'x', b]);
            assert_eq!(text.trim(), text, "{b:#04x} mapped");
            assert!(!text.chars().any(|c| c != 'x' && c.is_whitespace()));
        }
    }

    /// The map is unambiguous only while no source text puts a character in
    /// `U+EF80..=U+EFFF` into what fnec prints: neither as a literal nor as a
    /// `\u{…}` escape, in any workspace crate.
    #[test]
    fn no_workspace_source_holds_a_mapped_character() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let manifest = std::fs::read_to_string(root.join("Cargo.toml")).expect("Cargo.toml");
        let members: Vec<&str> = manifest
            .split("members")
            .nth(1)
            .and_then(|s| s.split(']').next())
            .expect("[workspace] members")
            .split('"')
            .skip(1)
            .step_by(2)
            .collect();
        assert!(members.contains(&"apps/nec-cli"), "{members:?}");
        let mut files = Vec::new();
        for m in &members {
            rust_files(&root.join(m), &mut files);
        }
        assert!(
            files.iter().any(|f| f.ends_with("deck_bytes.rs")),
            "the walk found {} files and not this one",
            files.len()
        );
        let mut found = Vec::new();
        for f in &files {
            let text = std::fs::read_to_string(f).expect("source is UTF-8");
            for (n, line) in text.lines().enumerate() {
                if line.chars().any(in_map) || escapes(line).any(in_map) {
                    found.push(format!("{}:{}", f.display(), n + 1));
                }
            }
        }
        assert!(
            found.is_empty(),
            "a character in U+EF80..=U+EFFF would be read back as a deck byte: {found:?}"
        );
    }

    fn in_map(c: char) -> bool {
        (MAP_BASE + 0x80..=MAP_BASE + 0xFF).contains(&u32::from(c))
    }

    /// The characters a line's `\u{…}` escapes name.
    fn escapes(line: &str) -> impl Iterator<Item = char> + '_ {
        line.split("\\u{").skip(1).filter_map(|rest| {
            let hex: String = rest
                .chars()
                .take_while(|c| *c != '}')
                .filter(|c| *c != '_')
                .collect();
            u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
        })
    }

    #[test]
    fn the_escape_scan_sees_an_escape() {
        let planted = format!("let s = \"\\u{{{}}}\";", "EFfc");
        assert_eq!(
            escapes(&planted).collect::<Vec<_>>(),
            [char::from_u32(MAP_BASE + 0xFC).unwrap()]
        );
        assert!(escapes(&planted).any(in_map));
        assert!(!escapes("\"\\u{ef7f}\"").any(in_map));
    }

    fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "target") {
                    rust_files(&p, out);
                }
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
}
