// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Reading a deck file as text (FND-498).
//!
//! A deck is UTF-8 and nothing else; anything else is refused, never decoded
//! lossily (FND-435). The refusal names where the first bad byte is — the line
//! as the parser numbers it, the byte within that line, the byte itself and its
//! file offset — and how a code-page file can be converted, so the user is not
//! left with the I/O error's "stream did not contain valid UTF-8".
//!
//! The kernel's `--deck-bytes` read (FND-489) does not come here: it carries
//! every byte as it stands.

use std::fmt;
use std::path::Path;

/// The conversion example for a file in a single-byte code page.
const CODE_PAGE_HINT: &str = "If it was saved in a Windows code page, convert it, \
     e.g. iconv -f CP1252 -t UTF-8 old.nec > new.nec";

/// Why a deck's bytes are not UTF-8 text. Every message holds "UTF-8".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeckEncodingError {
    /// A byte that cannot start or continue a UTF-8 character.
    InvalidByte {
        /// 1-based line, as the parser numbers lines (`str::lines`).
        line: usize,
        /// 1-based byte within the line.
        column: usize,
        /// 0-based offset of the byte in the file.
        offset: usize,
        /// The byte.
        byte: u8,
    },
    /// The file ends inside a UTF-8 character.
    Truncated {
        /// 1-based line of the unfinished character.
        line: usize,
    },
    /// The file starts with a UTF-16 byte-order mark (FF FE or FE FF).
    Utf16,
}

impl fmt::Display for DeckEncodingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidByte {
                line,
                column,
                offset,
                byte,
            } => write!(
                f,
                "not UTF-8 text: line {line}, byte {column} (0x{byte:02X}, file offset \
                 {offset}); a deck must be UTF-8. {CODE_PAGE_HINT}"
            ),
            Self::Truncated { line } => write!(
                f,
                "not UTF-8 text: the file ends inside a UTF-8 character at line {line}; \
                 a deck must be UTF-8. {CODE_PAGE_HINT}"
            ),
            Self::Utf16 => write!(
                f,
                "not UTF-8 text: the file starts with a UTF-16 byte-order mark; a deck must \
                 be UTF-8. If it was saved as UTF-16, convert it, \
                 e.g. iconv -f UTF-16 -t UTF-8 old.nec > new.nec"
            ),
        }
    }
}

impl std::error::Error for DeckEncodingError {}

/// Why a deck file could not be read as text. `Display` is the cause only, so
/// a caller keeps its own `cannot read '{path}': {e}` and an I/O error's words
/// stay exactly the operating system's.
#[derive(Debug)]
pub enum DeckReadError {
    /// The file could not be read.
    Io(std::io::Error),
    /// The file was read and is not UTF-8.
    Encoding(DeckEncodingError),
}

impl fmt::Display for DeckReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => e.fmt(f),
            Self::Encoding(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for DeckReadError {}

/// A deck's bytes as UTF-8 text, or where and why they are not.
pub fn decode_deck(bytes: Vec<u8>) -> Result<String, DeckEncodingError> {
    String::from_utf8(bytes).map_err(|e| {
        let raw = e.as_bytes();
        if raw.starts_with(&[0xFF, 0xFE]) || raw.starts_with(&[0xFE, 0xFF]) {
            return DeckEncodingError::Utf16;
        }
        let utf8 = e.utf8_error();
        let offset = utf8.valid_up_to();
        let before = raw.get(..offset).unwrap_or(raw);
        let line = 1 + before.iter().filter(|&&b| b == b'\n').count();
        match utf8.error_len() {
            None => DeckEncodingError::Truncated { line },
            Some(_) => {
                let line_start = before
                    .iter()
                    .rposition(|&b| b == b'\n')
                    .map_or(0, |i| i + 1);
                DeckEncodingError::InvalidByte {
                    line,
                    column: offset - line_start + 1,
                    offset,
                    byte: raw.get(offset).copied().unwrap_or(0),
                }
            }
        }
    })
}

/// Read a deck file as UTF-8 text.
pub fn read_deck(path: &Path) -> Result<String, DeckReadError> {
    let bytes = std::fs::read(path).map_err(DeckReadError::Io)?;
    decode_deck(bytes).map_err(DeckReadError::Encoding)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bad(bytes: &[u8]) -> DeckEncodingError {
        decode_deck(bytes.to_vec()).expect_err("not UTF-8")
    }

    fn invalid(line: usize, column: usize, offset: usize, byte: u8) -> DeckEncodingError {
        DeckEncodingError::InvalidByte {
            line,
            column,
            offset,
            byte,
        }
    }

    #[test]
    fn a_bad_first_byte_is_line_1_byte_1() {
        assert_eq!(bad(b"\xfcCM x\nEN\n"), invalid(1, 1, 0, 0xFC));
    }

    #[test]
    fn the_first_byte_of_line_3() {
        assert_eq!(bad(b"CM a\nCM b\n\x80CM\nEN\n"), invalid(3, 1, 10, 0x80));
    }

    #[test]
    fn a_bad_byte_mid_line() {
        assert_eq!(bad(b"CM a\nCM b\nCM f\xfcr\nEN\n"), invalid(3, 5, 14, 0xFC));
    }

    #[test]
    fn after_crlf_lines() {
        assert_eq!(
            bad(b"CM a\r\nCM b\r\nCM f\xfcr\r\nEN\r\n"),
            invalid(3, 5, 16, 0xFC)
        );
    }

    #[test]
    fn on_a_last_line_with_no_newline() {
        assert_eq!(bad(b"CM a\nEN \xff"), invalid(2, 4, 8, 0xFF));
    }

    #[test]
    fn a_sequence_cut_by_the_end_of_the_file() {
        assert_eq!(
            bad(b"CM a\nCM b\nCM \xc3"),
            DeckEncodingError::Truncated { line: 3 }
        );
    }

    #[test]
    fn a_utf16_byte_order_mark() {
        assert_eq!(bad(b"\xff\xfeC\0M\0"), DeckEncodingError::Utf16);
        assert_eq!(bad(b"\xfe\xff\0C\0M"), DeckEncodingError::Utf16);
        assert!(bad(b"\xff\xfeC\0M\0")
            .to_string()
            .contains("iconv -f UTF-16"));
    }

    #[test]
    fn valid_utf8_is_unchanged() {
        let text = "CM 45° tilt\r\nCE\nEN\n";
        assert_eq!(decode_deck(text.as_bytes().to_vec()).as_deref(), Ok(text));
    }

    #[test]
    fn the_message_names_line_byte_offset_and_a_conversion() {
        let msg = bad(b"CM a\nCM b\nCM f\xfcr\nEN\n").to_string();
        assert_eq!(
            msg,
            "not UTF-8 text: line 3, byte 5 (0xFC, file offset 14); a deck must be UTF-8. \
             If it was saved in a Windows code page, convert it, \
             e.g. iconv -f CP1252 -t UTF-8 old.nec > new.nec"
        );
        assert!(msg.is_ascii());
    }

    #[test]
    fn a_truncated_sequence_is_not_reported_as_a_byte() {
        let msg = bad(b"CM \xe2\x82").to_string();
        assert!(
            msg.contains("the file ends inside a UTF-8 character at line 1"),
            "{msg}"
        );
        assert!(!msg.contains("byte"), "{msg}");
    }

    /// The reported line is the `str::lines()` line (the parser's numbering)
    /// that holds the first U+FFFD of the lossy text.
    #[test]
    fn the_line_is_the_parsers_line() {
        let decks: [&[u8]; 6] = [
            b"\xfc",
            b"CM a\nCM \xfc\n",
            b"CM a\r\n\r\nCM b\r\nGW \xe9\r\n",
            b"\n\n\n\nX\x80",
            b"CM a\rCM b\nCM \xfc\n",
            b"CM a\n\nEN\n\xc3(\n",
        ];
        for deck in decks {
            let DeckEncodingError::InvalidByte { line, column, .. } = bad(deck) else {
                panic!("{deck:?}: not an invalid byte");
            };
            let lossy = String::from_utf8_lossy(deck);
            let (idx, text) = lossy
                .lines()
                .enumerate()
                .find(|(_, l)| l.contains('\u{FFFD}'))
                .expect("a replacement character");
            assert_eq!(line, idx + 1, "{deck:?}");
            let lossy_col = text.find('\u{FFFD}').expect("in the line");
            // Every byte before the bad one on its line is valid UTF-8, so the
            // lossy prefix has the same byte length.
            assert_eq!(column, lossy_col + 1, "{deck:?}");
        }
    }

    #[test]
    fn an_io_error_keeps_the_operating_systems_words() {
        let path = Path::new("/nonexistent-fnd498/deck.nec");
        let want = std::fs::read(path).expect_err("missing").to_string();
        let got = read_deck(path).expect_err("missing");
        assert!(matches!(got, DeckReadError::Io(_)));
        assert_eq!(got.to_string(), want);
    }
}
