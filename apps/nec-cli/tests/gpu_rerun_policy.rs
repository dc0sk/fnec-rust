// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-215 — every GPU test decides "skip or fail" and "re-run or fail" through
//! `nec_accel::gpu_test`, never by calling the adapter probe ([`PROBE`]) itself.
//!
//! The class had three instances fixed one at a time (#519, #536, #538) before
//! five more were found: each test that asked for the adapter itself either
//! failed outright on a single driver fault (FND-190) or skipped whenever the
//! driver hid the adapter, passing having run nothing (FND-163). This test bans
//! the call from every workspace member's `tests/` directory.
//!
//! What it cannot see: a test that `.expect()`s a GPU result without consulting
//! presence at all. That one fails on a driver fault and is not caught here.

use std::path::{Path, PathBuf};

/// The probe a test may not call. Spelled in two halves so this file does not
/// match itself.
const PROBE: &str = concat!("hardware_adapter", "_present");

/// The one file that may call it: adapter enumeration under concurrency is its
/// subject, not a precondition.
const EXEMPT: &str = "crates/nec_accel/tests/gpu_concurrent_init.rs";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The workspace members, read from the root manifest, so a new member is
/// scanned without editing this test.
fn members() -> Vec<String> {
    let manifest = std::fs::read_to_string(root().join("Cargo.toml")).expect("Cargo.toml");
    let start = manifest.find("members = [").expect("a members list");
    let end = start + manifest[start..].find(']').expect("closed members list");
    manifest[start..end]
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn no_test_asks_for_the_adapter_itself() {
    let members = members();
    assert!(members.len() >= 9, "the members list parsed to {members:?}");
    let mut files = Vec::new();
    for m in &members {
        rust_files(&root().join(m).join("tests"), &mut files);
    }
    // An empty or mis-rooted scan would pass vacuously.
    assert!(
        files.len() >= 100,
        "only {} test files found under {members:?}",
        files.len()
    );
    let exempt = root().join(EXEMPT);
    assert!(
        files.iter().any(|f| f == &exempt),
        "{EXEMPT} was not among the scanned files"
    );
    let offenders: Vec<String> = files
        .iter()
        .filter(|f| *f != &exempt)
        .filter(|f| {
            std::fs::read_to_string(f)
                .expect("read test file")
                .contains(PROBE)
        })
        .map(|f| f.strip_prefix(root()).unwrap_or(f).display().to_string())
        .collect();
    assert!(
        offenders.is_empty(),
        "these tests call {PROBE} themselves; use \
         nec_accel::gpu_test::{{gpu_expected, gpu_attempt}} (FND-215): {offenders:?}"
    );
}

/// Whether a line spells out the transient declines itself: an or-pattern naming
/// both `NoAdapter` and `DeviceFailed`.
fn spells_out_the_transient_set(line: &str) -> bool {
    let code = line.split("//").next().unwrap_or("");
    code.contains(concat!("No", "Adapter"))
        && code.contains(concat!("Device", "Failed"))
        && code.contains('|')
}

/// FND-424 — a GPU test decides whether a decline earns a re-run through
/// `GpuSolveDeclined::is_transient`, never through its own copy of the variant
/// list. The list was a match arm copied into five test files; FND-420 added a
/// transient fault (an unfinished solve) that happened to map onto a listed
/// variant, and one that did not would have had to be added to every copy.
#[test]
fn no_test_spells_out_which_declines_are_transient() {
    // The detector, on the arm that was copied and on lines it must pass.
    let arm = concat!(
        "Err(e @ (GpuSolveDeclined::No",
        "Adapter | GpuSolveDeclined::Device",
        "Failed)) => Err(e),"
    );
    assert!(spells_out_the_transient_set(arm));
    assert!(spells_out_the_transient_set(
        &arm.replace("GpuSolveDeclined::", "")
    ));
    assert!(!spells_out_the_transient_set(
        "Err(e) if e.is_transient() => Err(e),"
    ));
    assert!(!spells_out_the_transient_set(concat!(
        "Err(GpuSolveDeclined::No",
        "Adapter) => None,"
    )));

    let mut files = Vec::new();
    for m in &members() {
        rust_files(&root().join(m).join("tests"), &mut files);
    }
    assert!(files.len() >= 100, "only {} test files found", files.len());
    let offenders: Vec<String> = files
        .iter()
        .flat_map(|f| {
            let text = std::fs::read_to_string(f).expect("read test file");
            let shown = f.strip_prefix(root()).unwrap_or(f).display().to_string();
            text.lines()
                .enumerate()
                .filter(|(_, l)| spells_out_the_transient_set(l))
                .map(|(i, _)| format!("{shown}:{}", i + 1))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "these tests list the transient declines themselves; use \
         GpuSolveDeclined::is_transient (FND-424): {offenders:?}"
    );
}

/// The calls that change or read the process-wide GPU context. Spelled in two
/// halves so this file does not match itself.
const PROCESS_WIDE_GPU_STATE: [&str; 5] = [
    concat!("forget_shared", "_gpu_context"),
    concat!("pin_shared", "_gpu_failure_for_test"),
    concat!("lose_shared", "_gpu_device_for_test"),
    concat!("gpu_context", "_build_count"),
    concat!("shared_gpu", "_failures_for_test"),
];

/// How many `#[test]` functions a file holds, if it names any of
/// [`PROCESS_WIDE_GPU_STATE`]; `None` if it names none.
fn tests_beside_process_wide_gpu_state(text: &str) -> Option<usize> {
    if !PROCESS_WIDE_GPU_STATE.iter().any(|s| text.contains(s)) {
        return None;
    }
    Some(
        text.lines()
            .filter(|l| l.trim_start().starts_with(concat!("#[", "test]")))
            .count(),
    )
}

/// FND-485 — a test file that changes or reads the process-wide GPU context
/// holds one `#[test]`, so that it is the only test in its process. Two tests
/// in one binary run in parallel: one's context drop lands in the middle of the
/// other, which builds a second device (or counts the wrong failures) with
/// nothing to say why. Two unit tests did exactly that to
/// `the_shared_gpu_context_is_built_at_most_once`; the unit-test side is held by
/// a panic in the calls themselves (`wgpu_device::refuse_in_unit_tests`), this
/// is the `tests/` side.
#[test]
fn a_test_file_that_touches_the_gpu_context_holds_one_test() {
    // The detector, on a file it must flag and on files it must pass.
    let fn_line = concat!("#[", "test]\nfn a() {}\n");
    let one = format!("{fn_line}// {}();\n", PROCESS_WIDE_GPU_STATE[0]);
    assert_eq!(tests_beside_process_wide_gpu_state(&one), Some(1));
    assert_eq!(
        tests_beside_process_wide_gpu_state(&format!("{one}    {fn_line}")),
        Some(2)
    );
    assert_eq!(
        tests_beside_process_wide_gpu_state(&format!("{fn_line}{fn_line}")),
        None
    );

    let mut files = Vec::new();
    for m in &members() {
        rust_files(&root().join(m).join("tests"), &mut files);
    }
    assert!(files.len() >= 100, "only {} test files found", files.len());
    let mut touching = Vec::new();
    let mut offenders = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).expect("read test file");
        let shown = f.strip_prefix(root()).unwrap_or(f).display().to_string();
        if let Some(n) = tests_beside_process_wide_gpu_state(&text) {
            if n > 1 {
                offenders.push(format!("{shown}: {n} tests"));
            }
            touching.push(shown);
        }
    }
    // The four files of this kind today; a scan that missed them would pass
    // vacuously.
    for known in [
        "gpu_backoff.rs",
        "gpu_context_once.rs",
        "gpu_rerun_fresh_context.rs",
        "gpu_unfinished_solve.rs",
    ] {
        assert!(
            touching.iter().any(|t| t.ends_with(known)),
            "{known} was not found among the files touching the GPU context: {touching:?}"
        );
    }
    assert!(
        offenders.is_empty(),
        "these test files change or read the process-wide GPU context and hold more \
         than one #[test], which run in parallel in one process (FND-485); give each \
         such test a file of its own: {offenders:?}"
    );
}
