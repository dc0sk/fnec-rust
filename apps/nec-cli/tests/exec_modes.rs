use std::fs;
use std::path::PathBuf;
use std::process::Command;

mod common;

use common::{assert_diag_field, TempAlias, TempDir};

fn nec2mp_alias_names() -> [&'static str; 6] {
    [
        "nec2dxs500",
        "nec2dxs1K5",
        "nec2dxs3k0",
        "nec2dxs5k0",
        "nec2dxs8k0",
        "nec2dxs11k",
    ]
}

#[test]
fn hybrid_exec_mode_runs_frequency_sweep_with_ordered_reports() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/frequency-sweep-dipole.nec");

    let run = || {
        Command::new(env!("CARGO_BIN_EXE_fnec"))
            .arg("--solver")
            .arg("hallen")
            // The basis the device solves: the lane is this test's subject.
            .args(["--hallen-basis", "pulse"])
            .arg("--exec")
            .arg("hybrid")
            .arg(&deck_path)
            .output()
            .unwrap_or_else(|e| panic!("Failed to run fnec --exec hybrid: {e}"))
    };
    let output = run();

    assert!(
        output.status.success(),
        "fnec failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let report_blocks = stdout.matches("FNEC FEEDPOINT REPORT").count();
    let freq_headers = stdout
        .lines()
        .filter(|line| line.starts_with("FREQ_MHZ ") && line.split_whitespace().count() == 2)
        .count();
    assert_eq!(
        report_blocks, 5,
        "expected 5 report blocks, got {report_blocks}"
    );
    assert_eq!(
        freq_headers, 5,
        "expected 5 FREQ_MHZ headers, got {freq_headers}"
    );

    common::assert_hybrid_lane_reported(&stderr, 5, || {
        String::from_utf8_lossy(&run().stderr).into_owned()
    });
    common::assert_points_say_what_ran(&stderr);

    // Verify report ordering remains ascending by FR sweep points.
    let expected_order = [
        "FREQ_MHZ 10.000000",
        "FREQ_MHZ 12.000000",
        "FREQ_MHZ 14.000000",
        "FREQ_MHZ 16.000000",
        "FREQ_MHZ 18.000000",
    ];

    let mut cursor = 0usize;
    for marker in expected_order {
        let rel = stdout[cursor..]
            .find(marker)
            .unwrap_or_else(|| panic!("missing frequency marker '{marker}' in stdout:\n{stdout}"));
        cursor += rel + marker.len();
    }
}

// PH7-CHK-001: the GPU lane has no CPU-emulation "stub backend". A hybrid
// sweep runs a real GPU lane beside the CPU pool where there is a hardware GPU,
// and says it is CPU-only where there is none — it never reports CPU work as GPU
// work, and every point names what solved it.
#[test]
// VERIFIES: NFR-003 (GPU optional with reliable CPU fallback)
fn hybrid_exec_mode_runs_a_real_gpu_lane_or_says_it_is_cpu_only() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/frequency-sweep-dipole.nec");

    let run = || {
        Command::new(env!("CARGO_BIN_EXE_fnec"))
            .arg("--solver")
            .arg("hallen")
            // The basis the device solves: the lane is this test's subject.
            .args(["--hallen-basis", "pulse"])
            .arg("--exec")
            .arg("hybrid")
            .arg(&deck_path)
            .output()
            .unwrap_or_else(|e| panic!("Failed to run fnec --exec hybrid: {e}"))
    };
    let output = run();

    assert!(
        output.status.success(),
        "fnec failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    common::assert_hybrid_lane_reported(&stderr, 5, || {
        String::from_utf8_lossy(&run().stderr).into_owned()
    });
    assert!(
        !stderr.contains("accelerator stub backend") && !stderr.contains("CPU emulation"),
        "did not expect any 'stub backend' / 'CPU emulation' wording, got:\n{stderr}"
    );
    common::assert_points_say_what_ran(&stderr);

    // Contract remains unchanged: one ordered report block per FR point.
    assert_eq!(stdout.matches("FNEC FEEDPOINT REPORT").count(), 5);
    let freq_headers = stdout
        .lines()
        .filter(|line| line.starts_with("FREQ_MHZ ") && line.split_whitespace().count() == 2)
        .count();
    assert_eq!(freq_headers, 5);
}

// PH7-CHK-001: `--exec gpu` dispatches the real wgpu RP / Z-matrix-fill kernels
// (the dense solve still falls back to CPU). It must never emit the retired
// "accelerator stub backend ... CPU emulation" warning.
#[test]
fn gpu_exec_mode_emits_no_stub_emulation_warning() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");

    let run = || {
        Command::new(env!("CARGO_BIN_EXE_fnec"))
            .arg("--solver")
            .arg("hallen")
            // The basis the device solves.
            .args(["--hallen-basis", "pulse"])
            .arg("--exec")
            .arg("gpu")
            .arg(&deck_path)
            .output()
            .unwrap_or_else(|e| panic!("Failed to run fnec for gpu exec test: {e}"))
    };
    let output = run();

    assert!(
        output.status.success(),
        "fnec failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("accelerator stub backend") && !stderr.contains("CPU emulation"),
        "did not expect any 'stub backend' / 'CPU emulation' wording, got:\n{stderr}"
    );
    common::assert_gpu_exec_label(&stderr, || {
        String::from_utf8_lossy(&run().stderr).into_owned()
    });
}

#[test]
fn a_dropin_alias_with_a_deck_runs_as_plain_fnec() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("nec2dxs500");

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "Failed to run drop-in alias '{}' for filename steering test: {e}",
                alias.display()
            )
        });

    assert!(
        output.status.success(),
        "fnec drop-in alias failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    common::assert_points_say_what_ran(&stderr);
}

#[test]
fn a_dropin_alias_with_a_deck_keeps_an_explicit_exec() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("nec2dxs3k0");

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg("--exec")
        .arg("cpu")
        .arg(&deck_path)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "Failed to run drop-in alias '{}' for explicit exec override test: {e}",
                alias.display()
            )
        });

    assert!(
        output.status.success(),
        "fnec drop-in alias failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert_diag_field(&stderr, "exec", "cpu");
}

#[test]
fn a_4nec2_alias_with_a_deck_runs_as_plain_fnec() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("4nec2-kernel");

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "Failed to run drop-in alias '{}' for 4nec2 detection test: {e}",
                alias.display()
            )
        });

    assert!(
        output.status.success(),
        "fnec drop-in alias failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    common::assert_points_say_what_ran(&stderr);
}

#[test]
fn dropin_alias_keeps_report_on_stdout_and_warning_on_stderr() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("nec2dxs500");

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "Failed to run drop-in alias '{}' for stream contract test: {e}",
                alias.display()
            )
        });

    assert!(
        output.status.success(),
        "fnec drop-in alias failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stdout.starts_with("FNEC FEEDPOINT REPORT\nFORMAT_VERSION 1\n"),
        "expected stable report header on stdout, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
    );
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        !stderr.contains("FNEC FEEDPOINT REPORT"),
        "stderr must not contain report output, got:\n{stderr}"
    );
    common::assert_points_say_what_ran(&stderr);
}

#[test]
fn dropin_alias_missing_deck_keeps_exit_code_and_error_stream_contract() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let alias = TempAlias::new("nec2dxs500");
    let _bogus_dir = TempDir::new("missing");
    let bogus_path = _bogus_dir.join("fnec-dropin-missing.nec");

    let output = Command::new(&alias)
        .arg(&bogus_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "Failed to run drop-in alias '{}' for missing-deck contract test: {e}",
                alias.display()
            )
        });

    assert_eq!(
        output.status.code(),
        Some(1),
        "missing deck under drop-in alias must exit with code 1; stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stdout.is_empty(),
        "expected no stdout on missing-deck error, got:\n{stdout}"
    );
    assert!(
        stderr.contains("error:"),
        "expected error message on stderr for missing deck, got:\n{stderr}"
    );
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
}

#[test]
fn dropin_alias_run_does_not_create_files_in_working_directory() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("nec2dxs500");
    let sandbox = TempDir::new("dropin-cwd-sandbox");

    let before_entries: Vec<PathBuf> = fs::read_dir(&sandbox)
        .expect("failed to read sandbox before run")
        .map(|entry| {
            entry
                .expect("failed to read sandbox entry before run")
                .path()
        })
        .collect();
    assert!(
        before_entries.is_empty(),
        "expected empty sandbox before run, got: {before_entries:?}"
    );

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .current_dir(&sandbox)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "Failed to run drop-in alias '{}' for file-side-effect contract test: {e}",
                alias.display()
            )
        });

    assert!(
        output.status.success(),
        "drop-in alias run failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let after_entries: Vec<PathBuf> = fs::read_dir(&sandbox)
        .expect("failed to read sandbox after run")
        .map(|entry| {
            entry
                .expect("failed to read sandbox entry after run")
                .path()
        })
        .collect();

    assert!(
        after_entries.is_empty(),
        "drop-in alias run must not create files in working directory; got: {after_entries:?}"
    );
}

#[test]
fn dropin_alias_missing_deck_does_not_create_files_in_working_directory() {
    let alias = TempAlias::new("nec2dxs500");
    let sandbox = TempDir::new("dropin-cwd-missing-deck-sandbox");

    let _bogus_dir = TempDir::new("missing");
    let bogus_path = _bogus_dir.join("fnec-dropin-missing-cwd.nec");

    let before_entries: Vec<PathBuf> = fs::read_dir(&sandbox)
        .expect("failed to read sandbox before missing-deck run")
        .map(|entry| {
            entry
                .expect("failed to read sandbox entry before missing-deck run")
                .path()
        })
        .collect();
    assert!(
        before_entries.is_empty(),
        "expected empty sandbox before missing-deck run, got: {before_entries:?}"
    );

    let output = Command::new(&alias)
        .arg(&bogus_path)
        .current_dir(&sandbox)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "Failed to run drop-in alias '{}' for missing-deck side-effect contract test: {e}",
                alias.display()
            )
        });

    assert_eq!(
        output.status.code(),
        Some(1),
        "missing deck under drop-in alias must exit with code 1; stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let after_entries: Vec<PathBuf> = fs::read_dir(&sandbox)
        .expect("failed to read sandbox after missing-deck run")
        .map(|entry| {
            entry
                .expect("failed to read sandbox entry after missing-deck run")
                .path()
        })
        .collect();

    assert!(
        after_entries.is_empty(),
        "drop-in alias missing-deck run must not create files in working directory; got: {after_entries:?}"
    );
}

#[test]
fn fournec2_alias_run_does_not_create_files_in_working_directory() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("4nec2-kernel");
    let sandbox = TempDir::new("dropin-cwd-4nec2-sandbox");

    let before_entries: Vec<PathBuf> = fs::read_dir(&sandbox)
        .expect("failed to read 4nec2 sandbox before run")
        .map(|entry| {
            entry
                .expect("failed to read 4nec2 sandbox entry before run")
                .path()
        })
        .collect();
    assert!(
        before_entries.is_empty(),
        "expected empty 4nec2 sandbox before run, got: {before_entries:?}"
    );

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .current_dir(&sandbox)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "Failed to run 4nec2 alias '{}' for file-side-effect contract test: {e}",
                alias.display()
            )
        });

    assert!(
        output.status.success(),
        "4nec2 alias run failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let after_entries: Vec<PathBuf> = fs::read_dir(&sandbox)
        .expect("failed to read 4nec2 sandbox after run")
        .map(|entry| {
            entry
                .expect("failed to read 4nec2 sandbox entry after run")
                .path()
        })
        .collect();

    assert!(
        after_entries.is_empty(),
        "4nec2 alias run must not create files in working directory; got: {after_entries:?}"
    );
}

#[test]
fn dropin_alias_explicit_exec_cpu_run_does_not_create_files_in_working_directory() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("nec2dxs3k0");
    let sandbox = TempDir::new("dropin-cwd-explicit-cpu-sandbox");

    let before_entries: Vec<PathBuf> = fs::read_dir(&sandbox)
        .expect("failed to read explicit-exec sandbox before run")
        .map(|entry| {
            entry
                .expect("failed to read explicit-exec sandbox entry before run")
                .path()
        })
        .collect();
    assert!(
        before_entries.is_empty(),
        "expected empty explicit-exec sandbox before run, got: {before_entries:?}"
    );

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg("--exec")
        .arg("cpu")
        .arg(&deck_path)
        .current_dir(&sandbox)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "Failed to run drop-in alias '{}' with explicit exec for side-effect contract test: {e}",
                alias.display()
            )
        });

    assert!(
        output.status.success(),
        "drop-in alias explicit-exec run failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let after_entries: Vec<PathBuf> = fs::read_dir(&sandbox)
        .expect("failed to read explicit-exec sandbox after run")
        .map(|entry| {
            entry
                .expect("failed to read explicit-exec sandbox entry after run")
                .path()
        })
        .collect();

    assert!(
        after_entries.is_empty(),
        "drop-in alias explicit-exec run must not create files in working directory; got: {after_entries:?}"
    );
}

#[test]
fn dropin_alias_explicit_exec_cpu_missing_deck_does_not_create_files_in_working_directory() {
    let alias = TempAlias::new("nec2dxs3k0");
    let sandbox = TempDir::new("dropin-cwd-explicit-cpu-missing-sandbox");

    let _bogus_dir = TempDir::new("missing");
    let bogus_path = _bogus_dir.join("fnec-dropin-explicit-missing-cwd.nec");

    let before_entries: Vec<PathBuf> = fs::read_dir(&sandbox)
        .expect("failed to read explicit-exec missing-deck sandbox before run")
        .map(|entry| {
            entry
                .expect("failed to read explicit-exec missing-deck sandbox entry before run")
                .path()
        })
        .collect();
    assert!(
        before_entries.is_empty(),
        "expected empty explicit-exec missing-deck sandbox before run, got: {before_entries:?}"
    );

    let output = Command::new(&alias)
        .arg("--exec")
        .arg("cpu")
        .arg(&bogus_path)
        .current_dir(&sandbox)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "Failed to run drop-in alias '{}' with explicit exec for missing-deck side-effect contract test: {e}",
                alias.display()
            )
        });

    assert_eq!(
        output.status.code(),
        Some(1),
        "missing deck under explicit-exec drop-in alias must exit with code 1; stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let after_entries: Vec<PathBuf> = fs::read_dir(&sandbox)
        .expect("failed to read explicit-exec missing-deck sandbox after run")
        .map(|entry| {
            entry
                .expect("failed to read explicit-exec missing-deck sandbox entry after run")
                .path()
        })
        .collect();

    assert!(
        after_entries.is_empty(),
        "drop-in alias explicit-exec missing-deck run must not create files in working directory; got: {after_entries:?}"
    );
}

#[test]
fn fournec2_alias_keeps_report_on_stdout_and_warning_on_stderr() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("4nec2-kernel");

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "Failed to run 4nec2 alias '{}' for stream contract test: {e}",
                alias.display()
            )
        });

    assert!(
        output.status.success(),
        "4nec2 alias run failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stdout.starts_with("FNEC FEEDPOINT REPORT\nFORMAT_VERSION 1\n"),
        "expected stable report header on stdout, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
    );
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        !stderr.contains("FNEC FEEDPOINT REPORT"),
        "stderr must not contain report output, got:\n{stderr}"
    );
    common::assert_points_say_what_ran(&stderr);
}

#[test]
fn dropin_alias_explicit_exec_cpu_keeps_report_on_stdout_and_warning_on_stderr() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("nec2dxs3k0");

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg("--exec")
        .arg("cpu")
        .arg(&deck_path)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "Failed to run drop-in alias '{}' with explicit exec for stream contract test: {e}",
                alias.display()
            )
        });

    assert!(
        output.status.success(),
        "drop-in alias explicit-exec run failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stdout.starts_with("FNEC FEEDPOINT REPORT\nFORMAT_VERSION 1\n"),
        "expected stable report header on stdout, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
    );
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        !stderr.contains("FNEC FEEDPOINT REPORT"),
        "stderr must not contain report output, got:\n{stderr}"
    );
    assert_diag_field(&stderr, "exec", "cpu");
}

#[test]
fn dropin_alias_explicit_exec_cpu_missing_deck_keeps_exit_code_and_error_stream_contract() {
    let alias = TempAlias::new("nec2dxs3k0");
    let _bogus_dir = TempDir::new("missing");
    let bogus_path = _bogus_dir.join("fnec-dropin-explicit-missing-stream.nec");

    let output = Command::new(&alias)
        .arg("--exec")
        .arg("cpu")
        .arg(&bogus_path)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "Failed to run drop-in alias '{}' with explicit exec for missing-deck stream contract test: {e}",
                alias.display()
            )
        });

    assert_eq!(
        output.status.code(),
        Some(1),
        "missing deck under explicit-exec drop-in alias must exit with code 1; stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stdout.is_empty(),
        "expected no stdout on explicit-exec missing-deck error, got:\n{stdout}"
    );
    assert!(
        stderr.contains("error:"),
        "expected error message on stderr for missing deck, got:\n{stderr}"
    );
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        !stderr.contains("FNEC FEEDPOINT REPORT"),
        "stderr must not contain report output on explicit-exec missing-deck errors, got:\n{stderr}"
    );
}

#[test]
fn nec2mp_alias_matrix_with_a_deck_runs_as_plain_fnec() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");

    for alias_name in nec2mp_alias_names() {
        let alias = TempAlias::new(alias_name);

        let output = Command::new(&alias)
            .arg("--solver")
            .arg("hallen")
            .arg(&deck_path)
            .output()
            .unwrap_or_else(|e| {
                panic!("Failed to run alias '{alias_name}' for filename steering test: {e}")
            });

        assert!(
            output.status.success(),
            "fnec drop-in alias '{alias_name}' failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
            "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
        );
        common::assert_points_say_what_ran(&stderr);
    }
}

#[test]
fn nec2mp_alias_matrix_with_a_deck_keeps_an_explicit_exec() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");

    for alias_name in nec2mp_alias_names() {
        let alias = TempAlias::new(alias_name);

        let output = Command::new(&alias)
            .arg("--solver")
            .arg("hallen")
            .arg("--exec")
            .arg("cpu")
            .arg(&deck_path)
            .output()
            .unwrap_or_else(|e| {
                panic!("Failed to run alias '{alias_name}' for explicit exec override test: {e}")
            });

        assert!(
            output.status.success(),
            "fnec explicit-exec drop-in alias '{alias_name}' failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
            "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
        );
        assert_diag_field(&stderr, "exec", "cpu");
    }
}

#[test]
fn nec2mp_alias_matrix_keeps_report_on_stdout_and_warning_on_stderr() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");

    for alias_name in nec2mp_alias_names() {
        let alias = TempAlias::new(alias_name);

        let output = Command::new(&alias)
            .arg("--solver")
            .arg("hallen")
            .arg(&deck_path)
            .output()
            .unwrap_or_else(|e| {
                panic!("Failed to run alias '{alias_name}' for stream contract test: {e}")
            });

        assert!(
            output.status.success(),
            "fnec drop-in alias '{alias_name}' failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert!(
            stdout.starts_with("FNEC FEEDPOINT REPORT\nFORMAT_VERSION 1\n"),
            "expected stable report header on stdout for alias '{alias_name}', got:\n{stdout}"
        );
        assert!(
            !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
            "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
        );
        assert!(
            !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
            "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
        );
        assert!(
            !stderr.contains("FNEC FEEDPOINT REPORT"),
            "stderr must not contain report output for alias '{alias_name}', got:\n{stderr}"
        );
        common::assert_points_say_what_ran(&stderr);
    }
}

#[test]
fn nec2mp_alias_matrix_missing_deck_keeps_exit_code_and_error_stream_contract() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");

    for alias_name in nec2mp_alias_names() {
        let alias = TempAlias::new(alias_name);
        let _bogus_dir = TempDir::new("missing");
        let bogus_path = _bogus_dir.join(format!("fnec-{alias_name}-missing.nec"));

        let output = Command::new(&alias)
            .arg(&bogus_path)
            .current_dir(&workspace_root)
            .output()
            .unwrap_or_else(|e| {
                panic!("Failed to run alias '{alias_name}' for missing-deck contract test: {e}")
            });

        assert_eq!(
            output.status.code(),
            Some(1),
            "missing deck under alias '{alias_name}' must exit with code 1; stderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert!(
            stdout.is_empty(),
            "expected no stdout on missing-deck error for alias '{alias_name}', got:\n{stdout}"
        );
        assert!(
            stderr.contains("error:"),
            "expected error message on stderr for alias '{alias_name}', got:\n{stderr}"
        );
        assert!(
            !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
            "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
        );
    }
}

#[test]
fn nec2mp_alias_matrix_run_does_not_create_files_in_working_directory() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");

    for alias_name in nec2mp_alias_names() {
        let alias = TempAlias::new(alias_name);
        let sandbox = TempDir::new(&format!("dropin-cwd-{alias_name}-sandbox"));

        let before_entries: Vec<PathBuf> = fs::read_dir(&sandbox)
            .expect("failed to read sandbox before run")
            .map(|entry| {
                entry
                    .expect("failed to read sandbox entry before run")
                    .path()
            })
            .collect();
        assert!(
            before_entries.is_empty(),
            "expected empty sandbox before run for alias '{alias_name}', got: {before_entries:?}"
        );

        let output = Command::new(&alias)
            .arg("--solver")
            .arg("hallen")
            .arg(&deck_path)
            .current_dir(&sandbox)
            .output()
            .unwrap_or_else(|e| {
                panic!("Failed to run alias '{alias_name}' for file-side-effect contract test: {e}")
            });

        assert!(
            output.status.success(),
            "drop-in alias '{alias_name}' run failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let after_entries: Vec<PathBuf> = fs::read_dir(&sandbox)
            .expect("failed to read sandbox after run")
            .map(|entry| {
                entry
                    .expect("failed to read sandbox entry after run")
                    .path()
            })
            .collect();

        assert!(
            after_entries.is_empty(),
            "drop-in alias '{alias_name}' run must not create files in working directory; got: {after_entries:?}"
        );
    }
}

#[test]
fn nec2mp_alias_matrix_missing_deck_does_not_create_files_in_working_directory() {
    for alias_name in nec2mp_alias_names() {
        let alias = TempAlias::new(alias_name);
        let sandbox = TempDir::new(&format!("dropin-cwd-{alias_name}-missing-sandbox"));

        let _bogus_dir = TempDir::new("missing");
        let bogus_path = _bogus_dir.join(format!("fnec-{alias_name}-missing-cwd.nec"));

        let before_entries: Vec<PathBuf> = fs::read_dir(&sandbox)
            .expect("failed to read sandbox before missing-deck run")
            .map(|entry| {
                entry
                    .expect("failed to read sandbox entry before missing-deck run")
                    .path()
            })
            .collect();
        assert!(
            before_entries.is_empty(),
            "expected empty sandbox before missing-deck run for alias '{alias_name}', got: {before_entries:?}"
        );

        let output = Command::new(&alias)
            .arg(&bogus_path)
            .current_dir(&sandbox)
            .output()
            .unwrap_or_else(|e| {
                panic!("Failed to run alias '{alias_name}' for missing-deck side-effect contract test: {e}")
            });

        assert_eq!(
            output.status.code(),
            Some(1),
            "missing deck under alias '{alias_name}' must exit with code 1; stderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );

        let after_entries: Vec<PathBuf> = fs::read_dir(&sandbox)
            .expect("failed to read sandbox after missing-deck run")
            .map(|entry| {
                entry
                    .expect("failed to read sandbox entry after missing-deck run")
                    .path()
            })
            .collect();

        assert!(
            after_entries.is_empty(),
            "drop-in alias '{alias_name}' missing-deck run must not create files in working directory; got: {after_entries:?}"
        );
    }
}

#[test]
fn nec2mp_alias_matrix_explicit_exec_cpu_keeps_report_on_stdout_and_warning_on_stderr() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");

    for alias_name in nec2mp_alias_names() {
        let alias = TempAlias::new(alias_name);

        let output = Command::new(&alias)
            .arg("--solver")
            .arg("hallen")
            .arg("--exec")
            .arg("cpu")
            .arg(&deck_path)
            .output()
            .unwrap_or_else(|e| {
                panic!("Failed to run alias '{alias_name}' with explicit exec for stream contract test: {e}")
            });

        assert!(
            output.status.success(),
            "drop-in alias '{alias_name}' explicit-exec run failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert!(
            stdout.starts_with("FNEC FEEDPOINT REPORT\nFORMAT_VERSION 1\n"),
            "expected stable report header on stdout for alias '{alias_name}', got:\n{stdout}"
        );
        assert!(
            !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
            "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
        );
        assert!(
            !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
            "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
        );
        assert!(
            !stderr.contains("FNEC FEEDPOINT REPORT"),
            "stderr must not contain report output for alias '{alias_name}', got:\n{stderr}"
        );
        assert_diag_field(&stderr, "exec", "cpu");
    }
}

#[test]
fn nec2mp_alias_matrix_explicit_exec_cpu_missing_deck_keeps_exit_code_and_error_stream_contract() {
    for alias_name in nec2mp_alias_names() {
        let alias = TempAlias::new(alias_name);
        let _bogus_dir = TempDir::new("missing");
        let bogus_path = _bogus_dir.join(format!("fnec-{alias_name}-explicit-missing-stream.nec"));

        let output = Command::new(&alias)
            .arg("--exec")
            .arg("cpu")
            .arg(&bogus_path)
            .output()
            .unwrap_or_else(|e| {
                panic!("Failed to run alias '{alias_name}' with explicit exec for missing-deck stream contract test: {e}")
            });

        assert_eq!(
            output.status.code(),
            Some(1),
            "missing deck under explicit-exec alias '{alias_name}' must exit with code 1; stderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert!(
            stdout.is_empty(),
            "expected no stdout on explicit-exec missing-deck error for alias '{alias_name}', got:\n{stdout}"
        );
        assert!(
            stderr.contains("error:"),
            "expected error message on stderr for alias '{alias_name}', got:\n{stderr}"
        );
        assert!(
            !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
            "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
        );
        assert!(
            !stderr.contains("FNEC FEEDPOINT REPORT"),
            "stderr must not contain report output on explicit-exec missing-deck errors for alias '{alias_name}', got:\n{stderr}"
        );
    }
}

/// A CPU sweep solves its points in parallel, so the reports must still walk the
/// band in `FR` order, and the output must be the same, byte for byte, as a run
/// on one thread — any state leaking between points would show up as a
/// difference. Order has two guards: rayon's indexed `collect` keeps the input
/// order, and the caller sorts by index anyway; removing the sort alone does not
/// fail this test (measured), because the first guard still holds.
#[test]
fn cpu_sweep_is_ordered_and_identical_to_a_single_thread_run() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/frequency-sweep-dipole.nec");
    let run = |threads: Option<&str>| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
        cmd.args(["--solver", "hallen", "--exec", "cpu"])
            .arg(&deck_path);
        match threads {
            Some(t) => cmd.env("RAYON_NUM_THREADS", t),
            None => cmd.env_remove("RAYON_NUM_THREADS"),
        };
        let out = cmd.output().expect("run fnec");
        assert!(
            out.status.success(),
            "fnec failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };

    let parallel = run(Some("4"));
    let mut cursor = 0usize;
    for marker in [
        "FREQ_MHZ 10.000000",
        "FREQ_MHZ 12.000000",
        "FREQ_MHZ 14.000000",
        "FREQ_MHZ 16.000000",
        "FREQ_MHZ 18.000000",
    ] {
        let rel = parallel[cursor..]
            .find(marker)
            .unwrap_or_else(|| panic!("'{marker}' missing or out of order in:\n{parallel}"));
        cursor += rel + marker.len();
    }
    assert_eq!(parallel, run(Some("1")), "4 threads and 1 thread disagree");
}

/// FND-475: `fnec converge --exec hybrid` has no GPU lane. Every point says it
/// ran on the CPU (it said `hybrid`), the run says why once, unprefixed, and
/// the numbers are the `--exec cpu` run's, byte for byte.
#[test]
fn converge_under_hybrid_says_cpu_on_every_point_and_why_once() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/frequency-sweep-dipole.nec");
    let run = |exec: &str| {
        Command::new(env!("CARGO_BIN_EXE_fnec"))
            .args(["converge", "--exec", exec])
            .arg(&deck_path)
            .output()
            .unwrap_or_else(|e| panic!("Failed to run fnec converge --exec {exec}: {e}"))
    };
    let hybrid = run("hybrid");
    let cpu = run("cpu");
    let stderr = String::from_utf8_lossy(&hybrid.stderr);
    assert!(
        hybrid.status.success(),
        "converge --exec hybrid failed:\n{stderr}"
    );
    assert!(cpu.status.success(), "converge --exec cpu failed");

    // A probe's diag lines carry a `mesh Nx: ` prefix: match after it, and
    // count them, so zero lines cannot pass (3 meshes x 5 frequencies).
    let diag: Vec<&str> = stderr.lines().filter(|l| l.contains(": diag: ")).collect();
    assert_eq!(diag.len(), 15, "expected 15 probe diag lines:\n{stderr}");
    for line in &diag {
        assert!(
            line.contains(" exec=cpu "),
            "a CPU point not saying so: {line}"
        );
    }

    let why = "info: --exec hybrid runs on the CPU only: fnec converge solves one frequency";
    let said: Vec<&str> = stderr.lines().filter(|l| l.contains(why)).collect();
    assert_eq!(said.len(), 1, "the reason once for the run:\n{stderr}");
    assert!(
        said[0].starts_with(why),
        "the reason carries no mesh prefix: {}",
        said[0]
    );

    let cpu_err = String::from_utf8_lossy(&cpu.stderr);
    assert!(
        !cpu_err.contains("--exec hybrid"),
        "--exec cpu says nothing of hybrid:\n{cpu_err}"
    );
    assert_eq!(
        hybrid.stdout, cpu.stdout,
        "hybrid changes labels, not numbers"
    );
}

/// FND-475: a one-frequency deck under `--exec hybrid` opens no lane, and says
/// so as the other reasons do; it was silent.
#[test]
fn hybrid_on_one_frequency_says_it_runs_on_the_cpu() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-ex1-freesp-51seg.nec");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "hybrid"])
        .arg(&deck_path)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec --exec hybrid: {e}"));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "fnec --exec hybrid failed:\n{stderr}");
    let said = stderr
        .lines()
        .filter(|l| *l == "info: --exec hybrid runs on the CPU only: one frequency point (the lane needs a sweep)")
        .count();
    assert_eq!(said, 1, "the one-point reason, once:\n{stderr}");
    common::assert_points_say_what_ran(&stderr);
    assert!(
        stderr
            .lines()
            .any(|l| l.starts_with("diag:") && l.contains(" exec=cpu ")),
        "{stderr}"
    );
}

/// FND-504: the device solves the pulse basis only. `--exec gpu` and `--exec hybrid`
/// without a basis solve the default, `linear`, on the CPU: one line says why and how
/// to get a device solve, before the first point, however many points there are; the
/// answer is `--exec cpu`'s to the byte, and no point says a GPU solved it.
#[test]
fn a_device_mode_without_a_basis_solves_the_default_on_the_cpu_and_says_so_once() {
    const REMEDY: &str = "the device solves `--hallen-basis pulse` only";
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let run = |args: &[&str], deck: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
            .args(args)
            .arg(root.join(deck))
            .output()
            .expect("run fnec");
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "fnec {args:?}:\n{stderr}");
        (out.stdout, stderr)
    };
    let one = "corpus/dipole-freesp-51seg.nec";
    let sweep = "corpus/frequency-sweep-dipole.nec";
    for deck in [one, sweep] {
        let (cpu, _) = run(&["--exec", "cpu"], deck);
        let (gpu, err) = run(&["--exec", "gpu"], deck);
        assert_eq!(gpu, cpu, "{deck}: --exec gpu");
        let line =
            format!("info: --exec gpu: the default basis `linear` runs on the CPU; {REMEDY}");
        assert_eq!(err.lines().filter(|l| **l == line).count(), 1, "{err}");
        assert!(
            err.find(&line) < err.find("diag:"),
            "the line comes before the first point:\n{err}"
        );
        for l in err.lines().filter(|l| l.starts_with("diag:")) {
            assert!(l.contains(" exec=gpu(cpu-fallback) "), "{l}");
            assert!(l.contains(" solve_exec=cpu"), "{l}");
            assert!(l.contains(" current_basis=linear"), "{l}");
        }
        let (named, err) = run(&["--exec", "gpu", "--hallen-basis", "linear"], deck);
        assert_eq!(named, cpu);
        assert!(
            err.contains("--exec gpu: the basis `linear` runs on the CPU;"),
            "{err}"
        );
        // The pulse basis is the device's own: no such line.
        let (_, err) = run(&["--exec", "gpu", "--hallen-basis", "pulse"], deck);
        assert!(!err.contains(REMEDY), "{err}");
    }
    let (cpu, _) = run(&["--exec", "cpu"], sweep);
    let (hybrid, err) = run(&["--exec", "hybrid"], sweep);
    assert_eq!(hybrid, cpu, "--exec hybrid");
    let line = format!(
        "info: --exec hybrid runs on the CPU only: the default basis `linear` runs on the \
         CPU; {REMEDY}"
    );
    assert_eq!(err.lines().filter(|l| **l == line).count(), 1, "{err}");
    // `fnec converge` says it once for the study.
    let (_, err) = run(&["converge", "--exec", "gpu"], one);
    assert_eq!(err.matches(REMEDY).count(), 1, "{err}");
}
