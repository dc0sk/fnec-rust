// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-319 — `common::TempDeck` owns the uniqueness of its paths; FND-320 —
//! so does its directory sibling, `common::TempDir`.
//!
//! Tests in one binary run in parallel. `loads_config_validation`'s scratch
//! names were keyed on `SystemTime::now()` nanoseconds; two reads returned the
//! same value, one test's load file replaced the other's, and a test that must
//! see a refusal solved a valid load instead (CI, PR #650). The guard now adds
//! the pid and a per-process counter itself and never replaces a file, so a
//! caller's name need not be unique. Its own file, not `common/mod.rs`: a test
//! there would run in every binary that includes the module.
//!
//! FND-410 — `common::TempAlias` owns every alias of the binary under test, and no
//! path it creates can pre-exist, so none can be written through.

use std::fs;

mod common;

use common::{alias_at, copy_new, TempAlias, TempDeck, TempDir};

#[test]
fn two_guards_with_one_name_are_two_files() {
    let a = TempDeck::new("same.nec", "a");
    let b = TempDeck::new("same.nec", "b");
    assert_ne!(a.path(), b.path());
    assert!(
        a.path().to_string_lossy().ends_with("same.nec"),
        "{}",
        a.path().display()
    );
    // The assertion that sees an overwrite: each guard reads its own body.
    assert_eq!(fs::read_to_string(&a).expect("read a"), "a");
    assert_eq!(fs::read_to_string(&b).expect("read b"), "b");
    let b_path = b.path().to_path_buf();
    drop(b);
    assert!(!b_path.exists(), "{}", b_path.display());
    assert_eq!(fs::read_to_string(&a).expect("a survives b's drop"), "a");
}

#[test]
fn a_guard_refuses_to_replace_an_existing_file() {
    let p = std::env::temp_dir().join(format!("fnec-t{}-stale-contract.nec", std::process::id()));
    fs::write(&p, "stale").expect("plant the stale file");
    let err = TempDeck::try_at(p.clone(), "new")
        .err()
        .expect("an existing file is refused");
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists, "{err}");
    let kept = fs::read_to_string(&p).expect("read the stale file");
    fs::remove_file(&p).expect("remove the stale file");
    assert_eq!(kept, "stale");
}

#[test]
fn two_dir_guards_with_one_name_are_two_dirs() {
    let a = TempDir::new("same-dir");
    let b = TempDir::new("same-dir");
    assert_ne!(a.path(), b.path());
    assert!(
        a.path().to_string_lossy().ends_with("same-dir"),
        "{}",
        a.path().display()
    );
    assert!(a.is_dir(), "{}", a.display());
    assert!(b.is_dir(), "{}", b.display());
    // Each directory holds its own file: the assertion that sees a shared dir.
    fs::write(a.join("f"), "a").expect("write into a");
    fs::write(b.join("f"), "b").expect("write into b");
    assert_eq!(fs::read_to_string(a.join("f")).expect("read a/f"), "a");
    let b_path = b.path().to_path_buf();
    drop(b);
    assert!(!b_path.exists(), "{}", b_path.display());
    assert!(a.is_dir(), "a survives b's drop: {}", a.display());
    assert_eq!(fs::read_to_string(a.join("f")).expect("a/f survives"), "a");
}

#[test]
fn a_dir_guard_refuses_to_adopt_an_existing_dir() {
    let p = std::env::temp_dir().join(format!("fnec-t{}-stale-contract-dir", std::process::id()));
    fs::create_dir(&p).expect("plant the stale dir");
    fs::write(p.join("kept"), "stale").expect("plant its content");
    let err = TempDir::try_at(p.clone())
        .err()
        .expect("an existing directory is refused");
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists, "{err}");
    let kept = fs::read_to_string(p.join("kept")).expect("read the stale content");
    fs::remove_file(p.join("kept")).expect("remove the stale content");
    fs::remove_dir(&p).expect("remove the stale dir");
    assert_eq!(kept, "stale");
}

/// Two aliases of one name, live at once, are two paths and both run. The
/// matrix tests loop over one shared name list in parallel; an alias path keyed
/// on the name (and a clock) collided, and the loser's `fs::copy` fallback
/// truncated the binary under test (FND-410, CI run 46921680362).
#[test]
fn two_aliases_of_one_name_are_two_paths_and_both_run() {
    let paths = std::sync::Mutex::new(std::collections::HashSet::new());
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                for _ in 0..50 {
                    let a = TempAlias::new("nec2dxs500");
                    let b = TempAlias::new("nec2dxs500");
                    assert_ne!(a.path(), b.path());
                    for alias in [&a, &b] {
                        let out = std::process::Command::new(alias.path())
                            .arg("--version")
                            .output()
                            .expect("an alias runs");
                        assert!(out.status.success(), "{}", alias.path().display());
                        assert!(
                            paths
                                .lock()
                                .expect("lock")
                                .insert(alias.path().to_path_buf()),
                            "duplicate alias path {}",
                            alias.path().display()
                        );
                    }
                }
            });
        }
    });
}

/// The alias keeps the kernel's own name, the shape 4nec2 runs it in.
#[test]
fn an_alias_is_named_as_the_kernel_is() {
    let a = TempAlias::new("4nec2-kernel");
    assert_eq!(a.path().file_name().unwrap(), "4nec2-kernel");
}

/// An alias never replaces an existing path, and nothing is written through a
/// symlink that is there. `S` is a scratch file, not the binary under test, so
/// the sabotage run (a bare `fs::copy`) cannot destroy the binary it runs.
#[test]
fn an_alias_never_replaces_an_existing_path() {
    let dir = TempDir::new("alias-refusal");
    let s = TempDeck::new("source.bin", "known bytes");
    let p = dir.join("planted");
    #[cfg(unix)]
    std::os::unix::fs::symlink(s.path(), &p).expect("plant the symlink");
    #[cfg(not(unix))]
    fs::write(&p, "planted").expect("plant a file");
    let planted_bytes = fs::read(&p).expect("read the planted path");

    #[cfg(unix)]
    {
        let err = alias_at(s.path(), &p).expect_err("an existing path is refused");
        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists, "{err}");
    }
    let err = copy_new(s.path(), &p).expect_err("an existing path is refused");
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists, "{err}");
    assert_eq!(
        fs::read_to_string(&s).expect("read the source"),
        "known bytes",
        "the source was written through the planted path"
    );
    assert_eq!(fs::read(&p).expect("read the planted path"), planted_bytes);
}

/// The copy primitive (the non-unix fallback, never reached on Linux CI) keeps
/// the bytes and the permissions: an alias that is not executable is no alias.
#[test]
fn a_new_copy_keeps_the_bytes_and_the_mode() {
    let dir = TempDir::new("alias-copy");
    let s = TempDeck::new("source.bin", "payload");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&s, fs::Permissions::from_mode(0o755)).expect("chmod the source");
    }
    let to = dir.join("copy");
    copy_new(s.path(), &to).expect("copy to a new path");
    assert_eq!(fs::read_to_string(&to).expect("read the copy"), "payload");
    assert_eq!(
        fs::metadata(&to).expect("stat copy").permissions(),
        fs::metadata(&s).expect("stat source").permissions()
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&to).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
}
