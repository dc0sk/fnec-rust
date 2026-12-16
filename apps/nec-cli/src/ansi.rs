// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Decoding bytes in a Windows code page (FND-438): the two file names 4nec2
//! writes to its kernel's stdin are in the process's active code page (ANSI),
//! which is how the kernel fnec replaces opens them (`fopen` → `CreateFileA`).
//!
//! The only unsafe code in nec-cli. Two functions of kernel32, which every
//! Windows build already imports, are declared by hand rather than through the
//! `windows-sys` crate: that crate (and `windows-link`) would join fnec.exe's
//! dependency graph — they are in `Cargo.lock` only through the GUI — for two
//! signatures that have not changed since Windows NT, and `windows-link` binds
//! through `raw-dylib`, one more thing the mingw build would have to prove.

#![allow(unsafe_code)]

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;

/// The process's active code page, as `MultiByteToWideChar` reads it. If
/// fnec.exe ever gains a manifest with `activeCodePage` UTF-8, this stops
/// meaning the code page 4nec2 (a VB6 ANSI program) writes in.
pub(crate) const CP_ACP: u32 = 0;
/// Fail on a byte sequence the code page does not define, rather than map it
/// to U+FFFD (or a best fit), which could open another file. Every code page
/// that can be a process's active one accepts this flag.
const MB_ERR_INVALID_CHARS: u32 = 0x0000_0008;

#[link(name = "kernel32")]
extern "system" {
    fn MultiByteToWideChar(
        code_page: u32,
        flags: u32,
        multi_byte: *const u8,
        multi_byte_len: i32,
        wide: *mut u16,
        wide_len: i32,
    ) -> i32;
    fn GetACP() -> u32;
}

/// The active code page's number, for a message.
pub(crate) fn active_code_page() -> u32 {
    // SAFETY: GetACP takes no arguments, touches no caller memory and cannot fail.
    unsafe { GetACP() }
}

/// `bytes` decoded in code page `cp` (`CP_ACP` in production), as an OsString
/// built from the UTF-16 units, never through a lossy `String`. An undefined
/// sequence is an error (`MB_ERR_INVALID_CHARS`).
pub(crate) fn decode_cp(cp: u32, bytes: &[u8]) -> std::io::Result<OsString> {
    if bytes.is_empty() {
        // MultiByteToWideChar fails on a zero length; the empty name is empty.
        return Ok(OsString::new());
    }
    let len = i32::try_from(bytes.len()).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "name too long to decode")
    })?;
    // One UTF-16 unit per byte at most: every code page maps one or more bytes
    // to one character, and a character outside the BMP (two units) takes at
    // least two bytes in any code page that has one (UTF-8, GB18030).
    let mut wide = vec![0u16; bytes.len()];
    // SAFETY: `bytes` is a live slice of `len` bytes, `len` fits i32 (checked);
    // `wide` is a live, exclusively borrowed buffer of `len` u16 units and the
    // call is told exactly that capacity, so it writes at most `len` units.
    // Nothing is retained after the call returns.
    let n = unsafe {
        MultiByteToWideChar(
            cp,
            MB_ERR_INVALID_CHARS,
            bytes.as_ptr(),
            len,
            wide.as_mut_ptr(),
            len,
        )
    };
    if n <= 0 {
        return Err(std::io::Error::last_os_error());
    }
    // 0 < n <= len: the call never reports more units than it was given room for.
    wide.truncate(n as usize);
    Ok(OsString::from_wide(&wide))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(os: OsString) -> String {
        os.into_string().expect("decoded text is Unicode")
    }

    #[test]
    fn cp1252_decodes_the_byte_4nec2_writes() {
        assert_eq!(s(decode_cp(1252, b"ANT\xe4").unwrap()), "ANTä");
    }

    #[test]
    fn cp1252_reads_utf8_looking_bytes_as_two_characters() {
        // Valid UTF-8 for 'ä', and 'Ã¤' in 1252: the code page decides.
        assert_eq!(s(decode_cp(1252, b"\xc3\xa4").unwrap()), "Ã¤");
    }

    #[test]
    fn an_undefined_sequence_is_an_error_not_a_replacement() {
        assert!(decode_cp(65001, b"\xff").is_err());
    }

    #[test]
    fn a_double_byte_code_page_keeps_a_backslash_trail_byte() {
        // 0x83 0x5C is one character in CP 932; 0x5C there is not a separator.
        assert_eq!(s(decode_cp(932, b"\x83\x5c").unwrap()), "ソ");
    }

    #[test]
    fn the_empty_name_is_empty() {
        assert_eq!(s(decode_cp(1252, b"").unwrap()), "");
    }
}
