use std::path::PathBuf;
use std::process::Command;

mod common;

use common::{TempAlias, TempDeck, TempDir};

fn write_temp_deck(prefix: &str, body: &str) -> TempDeck {
    TempDeck::new(&format!("fnec-{prefix}.nec"), body)
}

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
fn report_headers_are_machine_parseable_on_stdout() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck =
        "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    let deck_path = write_temp_deck("scriptable-headers", deck);

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec for scriptability test: {e}"));

    assert!(
        output.status.success(),
        "fnec failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().collect();

    assert!(
        lines.len() >= 8,
        "expected report to include stable header rows, got:\n{stdout}"
    );
    assert_eq!(lines[0], "FNEC FEEDPOINT REPORT");
    assert_eq!(lines[1], "FORMAT_VERSION 1");
    assert_eq!(lines[3], "SOLVER_MODE hallen");
    assert_eq!(lines[4], "PULSE_RHS Nec2");
    assert_eq!(lines[6], "FEEDPOINTS");
    assert_eq!(lines[7], "TAG SEG V_RE V_IM I_RE I_IM Z_RE Z_IM");

    let feed_idx = stdout.find("FEEDPOINTS\n").expect("missing FEEDPOINTS");
    let sources_idx = stdout.find("SOURCES\n").expect("missing SOURCES");
    let currents_idx = stdout.find("CURRENTS\n").expect("missing CURRENTS");
    assert!(
        feed_idx < sources_idx && sources_idx < currents_idx,
        "stdout section ordering must remain FEEDPOINTS -> SOURCES -> CURRENTS for machine parsers"
    );
}

#[test]
// VERIFIES: NFR-005 (script-friendly stdout/stderr separation)
fn warnings_stay_on_stderr_not_stdout() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck = "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nPQ 0\nGE\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    let deck_path = write_temp_deck("scriptable-warn-stream", deck);

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec for stream test: {e}"));

    assert!(
        output.status.success(),
        "fnec failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stderr.contains("warning: line 2: PQ ignored"),
        "expected parser warning in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("warning:"),
        "stdout must remain report-only for machine parsing, got:\n{stdout}"
    );
    assert!(
        stdout.contains("FNEC FEEDPOINT REPORT"),
        "stdout report missing expected header, got:\n{stdout}"
    );
}

#[test]
fn benchmark_json_stays_on_stderr_not_stdout() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck =
        "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    let deck_path = write_temp_deck("scriptable-bench-stream", deck);

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--solver")
        .arg("hallen")
        .arg("--bench-format")
        .arg("json")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec for bench stream test: {e}"));

    assert!(
        output.status.success(),
        "fnec failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stderr.contains("bench_json:{"),
        "expected benchmark json record in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("bench_json:{"),
        "stdout must stay report-only for parsers, got:\n{stdout}"
    );
    assert!(
        stdout.starts_with("FNEC FEEDPOINT REPORT\nFORMAT_VERSION 1\n"),
        "stdout should begin with stable report header, got:\n{stdout}"
    );
}

#[test]
fn bench_csv_stays_on_stderr_not_stdout() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck =
        "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    let deck_path = write_temp_deck("scriptable-bench-csv", deck);

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--solver")
        .arg("hallen")
        .arg("--bench-format")
        .arg("csv")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec for bench csv stream test: {e}"));

    assert!(
        output.status.success(),
        "fnec failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stderr.contains("bench_csv:"),
        "expected bench csv records in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("bench_csv:"),
        "stdout must stay report-only for parsers, got:\n{stdout}"
    );
    assert!(
        stdout.starts_with("FNEC FEEDPOINT REPORT\nFORMAT_VERSION 1\n"),
        "stdout should begin with stable report header, got:\n{stdout}"
    );
}

#[test]
fn load_table_stays_on_stdout_while_warnings_stay_on_stderr() {
    // Phase-2: GE is parsed; LD is now parsed and applied.
    // The LOADS section appears in the report.
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck = "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE\nLD 2 1 26 26 5.0 1e-6 0.0\nPQ 0\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    let deck_path = write_temp_deck("scriptable-load-table-stream", deck);

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--solver")
        .arg("hallen")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec for load-table stream test: {e}"));

    assert!(
        output.status.success(),
        "fnec failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    // Phase-2: LOADS section IS present since LD is parsed and applied.
    assert!(
        stdout.contains("LOADS\n"),
        "Phase-2: LOADS section expected in report when LD is parsed, got:\n{stdout}"
    );
    assert!(
        !stderr.contains("unknown card 'GE'"),
        "GE should be parsed and should not warn as unknown, got:\n{stderr}"
    );
    assert!(
        !stderr.contains("unknown card 'LD'"),
        "Phase-2: LD should be parsed, not produce unknown-card warning; got:\n{stderr}"
    );
    assert!(
        stderr.contains("warning: line 4: PQ ignored"),
        "expected parser warning in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("warning:"),
        "stdout must remain report-only, got:\n{stdout}"
    );
}

#[test]
fn nonexistent_deck_exits_with_code_1_and_error_on_stderr() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let _bogus_dir = TempDir::new("missing");
    let bogus_path = _bogus_dir.join("fnec-definitely-does-not-exist.nec");

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--solver")
        .arg("hallen")
        .arg(&bogus_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec for missing-file test: {e}"));

    assert_eq!(
        output.status.code(),
        Some(1),
        "expected exit code 1 for missing deck file"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stderr.contains("cannot read"),
        "expected file-read error in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("FNEC FEEDPOINT REPORT"),
        "stdout must be empty on file-read error, got:\n{stdout}"
    );
}

#[test]
fn no_arg_invocation_exits_with_code_2_and_usage_on_stderr() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");

    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run fnec for no-arg test: {e}"));

    assert_eq!(
        output.status.code(),
        Some(2),
        "expected exit code 2 for no-arg invocation"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stderr.contains("Usage: fnec"),
        "expected usage text in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("FNEC FEEDPOINT REPORT"),
        "stdout must have no report output on no-arg invocation, got:\n{stdout}"
    );
}

#[test]
fn dropin_alias_bench_json_stays_on_stderr_not_stdout() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("nec2dxs500");

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg("--bench-format")
        .arg("json")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run drop-in alias for bench json stream test: {e}"));

    assert!(
        output.status.success(),
        "drop-in alias failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stderr.contains("bench_json:{"),
        "expected benchmark json record in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("bench_json:{"),
        "stdout must stay report-only for parsers, got:\n{stdout}"
    );
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
    );
}

#[test]
fn fournec2_alias_bench_json_stays_on_stderr_not_stdout() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("4nec2-kernel");

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg("--bench-format")
        .arg("json")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run 4nec2 alias for bench json stream test: {e}"));

    assert!(
        output.status.success(),
        "4nec2 alias failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stderr.contains("bench_json:{"),
        "expected benchmark json record in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("bench_json:{"),
        "stdout must stay report-only for parsers, got:\n{stdout}"
    );
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
    );
}

#[test]
fn dropin_alias_explicit_exec_cpu_bench_json_stays_on_stderr_not_stdout() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("nec2dxs3k0");

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg("--exec")
        .arg("cpu")
        .arg("--bench-format")
        .arg("json")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| {
            panic!("Failed to run explicit-exec drop-in alias for bench json stream test: {e}")
        });

    assert!(
        output.status.success(),
        "explicit-exec drop-in alias failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stderr.contains("bench_json:{"),
        "expected benchmark json record in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("bench_json:{"),
        "stdout must stay report-only for parsers, got:\n{stdout}"
    );
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
    );
}

#[test]
fn dropin_alias_bench_csv_stays_on_stderr_not_stdout() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("nec2dxs500");

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg("--bench-format")
        .arg("csv")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run drop-in alias for bench csv stream test: {e}"));

    assert!(
        output.status.success(),
        "drop-in alias failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stderr.contains("bench_csv:"),
        "expected benchmark csv record in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("bench_csv:"),
        "stdout must stay report-only for parsers, got:\n{stdout}"
    );
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
    );
}

#[test]
fn fournec2_alias_missing_deck_keeps_exit_code_and_error_on_stderr() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let alias = TempAlias::new("4nec2-kernel");
    let _bogus_dir = TempDir::new("missing");
    let bogus_path = _bogus_dir.join("fnec-4nec2-missing-stream.nec");

    let output = Command::new(&alias)
        .arg(&bogus_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run 4nec2 alias for missing-deck stream test: {e}"));

    assert_eq!(
        output.status.code(),
        Some(1),
        "expected exit code 1 for missing deck under 4nec2 alias"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        stderr.contains("cannot read"),
        "expected file-read error in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("FNEC FEEDPOINT REPORT"),
        "stdout must have no report output on missing-deck error, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("cannot read"),
        "missing-deck read error must not appear on stdout, got:\n{stdout}"
    );
}

#[test]
fn fournec2_alias_bench_csv_stays_on_stderr_not_stdout() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("4nec2-kernel");

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg("--bench-format")
        .arg("csv")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run 4nec2 alias for bench csv stream test: {e}"));

    assert!(
        output.status.success(),
        "4nec2 alias failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stderr.contains("bench_csv:"),
        "expected benchmark csv record in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("bench_csv:"),
        "stdout must stay report-only for parsers, got:\n{stdout}"
    );
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
    );
}

#[test]
fn dropin_alias_explicit_exec_cpu_bench_csv_stays_on_stderr_not_stdout() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("nec2dxs3k0");

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg("--exec")
        .arg("cpu")
        .arg("--bench-format")
        .arg("csv")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| {
            panic!("Failed to run explicit-exec drop-in alias for bench csv stream test: {e}")
        });

    assert!(
        output.status.success(),
        "explicit-exec drop-in alias failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stderr.contains("bench_csv:"),
        "expected benchmark csv record in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("bench_csv:"),
        "stdout must stay report-only for parsers, got:\n{stdout}"
    );
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
    );
}

#[test]
fn dropin_alias_missing_deck_keeps_exit_code_and_error_on_stderr() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let alias = TempAlias::new("nec2dxs500");
    let _bogus_dir = TempDir::new("missing");
    let bogus_path = _bogus_dir.join("fnec-nec2dxs-missing-stream.nec");

    let output = Command::new(&alias)
        .arg(&bogus_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| {
            panic!("Failed to run drop-in alias for missing-deck stream test: {e}")
        });

    assert_eq!(
        output.status.code(),
        Some(1),
        "expected exit code 1 for missing deck under drop-in alias"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        stderr.contains("cannot read"),
        "expected file-read error in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("FNEC FEEDPOINT REPORT"),
        "stdout must have no report output on missing-deck error, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("cannot read"),
        "missing-deck read error must not appear on stdout, got:\n{stdout}"
    );
}

#[test]
fn dropin_alias_explicit_exec_cpu_missing_deck_keeps_exit_code_and_error_on_stderr() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let alias = TempAlias::new("nec2dxs3k0");
    let _bogus_dir = TempDir::new("missing");
    let bogus_path = _bogus_dir.join("fnec-explicit-nec2dxs-missing-stream.nec");

    let output = Command::new(&alias)
        .arg("--exec")
        .arg("cpu")
        .arg(&bogus_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| {
            panic!("Failed to run explicit-exec drop-in alias for missing-deck stream test: {e}")
        });

    assert_eq!(
        output.status.code(),
        Some(1),
        "expected exit code 1 for missing deck under explicit-exec drop-in alias"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        stderr.contains("cannot read"),
        "expected file-read error in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("FNEC FEEDPOINT REPORT"),
        "stdout must have no report output on explicit-exec missing-deck error, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("cannot read"),
        "missing-deck read error must not appear on stdout, got:\n{stdout}"
    );
}
#[test]
fn fournec2_alias_explicit_exec_cpu_bench_json_stays_on_stderr_not_stdout() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("4nec2-kernel");

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg("--exec")
        .arg("cpu")
        .arg("--bench-format")
        .arg("json")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| {
            panic!("Failed to run 4nec2 explicit-exec alias for bench json stream test: {e}")
        });

    assert!(
        output.status.success(),
        "4nec2 explicit-exec alias failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stderr.contains("bench_json:{"),
        "expected benchmark json record in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("bench_json:{"),
        "stdout must stay report-only for parsers, got:\n{stdout}"
    );
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
    );
}

#[test]
fn fournec2_alias_explicit_exec_cpu_bench_csv_stays_on_stderr_not_stdout() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");
    let alias = TempAlias::new("4nec2-kernel");

    let output = Command::new(&alias)
        .arg("--solver")
        .arg("hallen")
        .arg("--exec")
        .arg("cpu")
        .arg("--bench-format")
        .arg("csv")
        .arg(&deck_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| {
            panic!("Failed to run 4nec2 explicit-exec alias for bench csv stream test: {e}")
        });

    assert!(
        output.status.success(),
        "4nec2 explicit-exec alias failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stderr.contains("bench_csv:"),
        "expected benchmark csv record in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("bench_csv:"),
        "stdout must stay report-only for parsers, got:\n{stdout}"
    );
    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
    );
}

#[test]
fn fournec2_alias_explicit_exec_cpu_missing_deck_keeps_exit_code_and_error_on_stderr() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let alias = TempAlias::new("4nec2-kernel");
    let _bogus_dir = TempDir::new("missing");
    let bogus_path = _bogus_dir.join("fnec-explicit-4nec2-missing-stream.nec");

    let output = Command::new(&alias)
        .arg("--exec")
        .arg("cpu")
        .arg(&bogus_path)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| {
            panic!("Failed to run 4nec2 explicit-exec alias for missing-deck stream test: {e}")
        });

    assert_eq!(
        output.status.code(),
        Some(1),
        "expected exit code 1 for missing deck under 4nec2 explicit-exec alias"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
    );
    assert!(
        stderr.contains("cannot read"),
        "expected file-read error in stderr, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("FNEC FEEDPOINT REPORT"),
        "stdout must have no report output on explicit-exec missing-deck error, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
        "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("cannot read"),
        "missing-deck read error must not appear on stdout, got:\n{stdout}"
    );
}

#[test]
fn dropin_alias_no_arg_invocation_is_the_kernel_and_needs_two_files_on_stdin() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let alias = TempAlias::new("nec2dxs500");

    let output = Command::new(&alias)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run drop-in alias for no-arg test: {e}"));

    assert_eq!(
        output.status.code(),
        Some(1),
        "expected exit code 1 (the kernel, with no files named on stdin) for drop-in alias no-arg invocation"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stderr.contains("nec2d-kernel: stdin did not name an input and an output file"),
        "under a kernel name with no arguments fnec is 4nec2's kernel (PAR-011), so it asks stdin for the two files, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("FNEC FEEDPOINT REPORT"),
        "stdout must have no report output on alias no-arg invocation, got:\n{stdout}"
    );
}

#[test]
fn fournec2_alias_no_arg_invocation_is_the_kernel_and_needs_two_files_on_stdin() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let alias = TempAlias::new("4nec2-kernel");

    let output = Command::new(&alias)
        .current_dir(&workspace_root)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run 4nec2 alias for no-arg test: {e}"));

    assert_eq!(
        output.status.code(),
        Some(1),
        "expected exit code 1 (the kernel, with no files named on stdin) for 4nec2 alias no-arg invocation"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stderr.contains("nec2d-kernel: stdin did not name an input and an output file"),
        "under a kernel name with no arguments fnec is 4nec2's kernel (PAR-011), so it asks stdin for the two files, got:\n{stderr}"
    );
    assert!(
        !stdout.contains("FNEC FEEDPOINT REPORT"),
        "stdout must have no report output on 4nec2 alias no-arg invocation, got:\n{stdout}"
    );
}

#[test]
fn nec2mp_alias_matrix_bench_json_stays_on_stderr_not_stdout() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");

    for alias_name in nec2mp_alias_names() {
        let alias = TempAlias::new(alias_name);

        let output = Command::new(&alias)
            .arg("--solver")
            .arg("hallen")
            .arg("--bench-format")
            .arg("json")
            .arg(&deck_path)
            .current_dir(&workspace_root)
            .output()
            .unwrap_or_else(|e| {
                panic!("Failed to run nec2mp alias '{alias_name}' for bench json stream test: {e}")
            });

        assert!(
            output.status.success(),
            "nec2mp alias '{alias_name}' failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert!(
            stderr.contains("bench_json:{"),
            "expected benchmark json record in stderr for alias '{alias_name}', got:\n{stderr}"
        );
        assert!(
            !stdout.contains("bench_json:{"),
            "stdout must stay report-only for alias '{alias_name}', got:\n{stdout}"
        );
        assert!(
            !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
            "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
        );
        assert!(
            !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
            "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
        );
    }
}

#[test]
fn nec2mp_alias_matrix_bench_csv_stays_on_stderr_not_stdout() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let deck_path = workspace_root.join("corpus/dipole-freesp-51seg.nec");

    for alias_name in nec2mp_alias_names() {
        let alias = TempAlias::new(alias_name);

        let output = Command::new(&alias)
            .arg("--solver")
            .arg("hallen")
            .arg("--bench-format")
            .arg("csv")
            .arg(&deck_path)
            .current_dir(&workspace_root)
            .output()
            .unwrap_or_else(|e| {
                panic!("Failed to run nec2mp alias '{alias_name}' for bench csv stream test: {e}")
            });

        assert!(
            output.status.success(),
            "nec2mp alias '{alias_name}' failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert!(
            stderr.contains("bench_csv:"),
            "expected benchmark csv record in stderr for alias '{alias_name}', got:\n{stderr}"
        );
        assert!(
            !stdout.contains("bench_csv:"),
            "stdout must stay report-only for alias '{alias_name}', got:\n{stdout}"
        );
        assert!(
            !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
            "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
        );
        assert!(
            !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
            "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
        );
    }
}

#[test]
fn nec2mp_alias_matrix_missing_deck_keeps_exit_code_and_error_on_stderr() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");

    for alias_name in nec2mp_alias_names() {
        let alias = TempAlias::new(alias_name);
        let _bogus_dir = TempDir::new("missing");
        let bogus_path = _bogus_dir.join(format!("fnec-{alias_name}-missing-stream.nec"));

        let output = Command::new(&alias)
            .arg(&bogus_path)
            .current_dir(&workspace_root)
            .output()
            .unwrap_or_else(|e| {
                panic!(
                    "Failed to run nec2mp alias '{alias_name}' for missing-deck stream test: {e}"
                )
            });

        assert_eq!(
            output.status.code(),
            Some(1),
            "expected exit code 1 for missing deck under alias '{alias_name}'"
        );

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert!(
            !stderr.contains("drop-in compatibility profile") && !stderr.contains("preserving explicit --exec"),
            "the retired filename steering (PAR-011) must not print its notice on stderr, got:\n{stderr}"
        );
        assert!(
            stderr.contains("cannot read"),
            "expected file-read error in stderr for alias '{alias_name}', got:\n{stderr}"
        );
        assert!(
            !stdout.contains("FNEC FEEDPOINT REPORT"),
            "stdout must have no report output on missing-deck error for alias '{alias_name}', got:\n{stdout}"
        );
        assert!(
            !stdout.contains("drop-in compatibility profile") && !stdout.contains("preserving explicit --exec"),
            "the retired filename steering (PAR-011) must not print its notice on stdout, got:\n{stdout}"
        );
        assert!(
            !stdout.contains("cannot read"),
            "missing-deck read error must not appear on stdout for alias '{alias_name}', got:\n{stdout}"
        );
    }
}

#[test]
fn nec2mp_alias_matrix_no_arg_invocation_is_the_kernel_and_needs_two_files_on_stdin() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");

    for alias_name in nec2mp_alias_names() {
        let alias = TempAlias::new(alias_name);

        let output = Command::new(&alias)
            .current_dir(&workspace_root)
            .output()
            .unwrap_or_else(|e| {
                panic!("Failed to run nec2mp alias '{alias_name}' for no-arg test: {e}")
            });

        assert_eq!(
            output.status.code(),
            Some(1),
            "expected exit code 1 (the kernel, with no files named on stdin) for no-arg invocation under alias '{alias_name}'"
        );

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert!(
            stderr.contains("nec2d-kernel: stdin did not name an input and an output file"),
            "under a kernel name with no arguments fnec is 4nec2's kernel (PAR-011), so it asks stdin for the two files for alias '{alias_name}', got:\n{stderr}"
        );
        assert!(
            !stdout.contains("FNEC FEEDPOINT REPORT"),
            "stdout must have no report output on no-arg invocation for alias '{alias_name}', got:\n{stdout}"
        );
    }
}

/// A deck path is the user's, and the `bench_json:` record writes it: a tab in
/// the name wrote a raw control character no strict parser reads, and a line
/// feed split the record into two lines, the second one the file name wrote,
/// forging a `bench_json:` line of its own (FND-431). Unix only: Windows file
/// names cannot hold either character.
#[cfg(unix)]
#[test]
fn a_bench_json_record_escapes_a_deck_path_holding_control_characters() {
    let body =
        "GW 1 11 0 0 -5.282 0 0 5.282 0.001\nGE\nEX 0 1 6 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    for name in ["a\tb.nec", "a\nbench_json:{\"forged\":1}.nec"] {
        let deck = TempDeck::new(name, body);
        let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
            .args(["--solver", "hallen", "--bench-format", "json"])
            .arg(deck.path())
            .output()
            .unwrap_or_else(|e| panic!("failed to run fnec: {e}"));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{name:?}: fnec failed:\n{stderr}");
        let lines: Vec<&str> = stderr
            .lines()
            .filter(|l| l.contains("bench_json:"))
            .collect();
        assert_eq!(lines.len(), 1, "{name:?}: one record, one line:\n{stderr}");
        let record = lines[0]
            .strip_prefix("bench_json:")
            .unwrap_or_else(|| panic!("{name:?}: the line starts with its prefix:\n{stderr}"));
        let v: serde_json::Value = serde_json::from_str(record)
            .unwrap_or_else(|e| panic!("{name:?}: not strict JSON ({e}): {record}"));
        let written = v["deck"].as_str().expect("deck is a string");
        assert_eq!(
            written,
            deck.path().to_str().expect("a UTF-8 path"),
            "{name:?}"
        );
        assert!(written.ends_with(name), "{name:?}: {written:?}");
    }
}

/// One CSV record's fields, quoted as RFC 4180 quotes them (no line breaks: the
/// record is one line).
fn csv_fields(row: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let (mut quoted, mut chars) = (false, row.chars().peekable());
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                chars.next();
                fields.last_mut().unwrap().push('"');
            }
            (true, '"') => quoted = false,
            (false, '"') => quoted = true,
            (false, ',') => fields.push(String::new()),
            (_, c) => fields.last_mut().unwrap().push(c),
        }
    }
    assert!(!quoted, "an unterminated quote: {row}");
    fields
}

/// A deck path is the user's and `target` is `$HOSTNAME`: a comma in either
/// gave the `bench_csv:` row 16 fields against the header's 15, and a quote was
/// written raw (FND-432). Now each is quoted and reads back whole. Unix only:
/// the file name holds a quote.
#[cfg(unix)]
#[test]
fn a_bench_csv_record_quotes_a_deck_path_and_target_holding_a_comma() {
    let body =
        "GW 1 11 0 0 -5.282 0 0 5.282 0.001\nGE\nEX 0 1 6 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    let deck = TempDeck::new("a,\"b\".nec", body);
    let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--solver", "hallen", "--bench-format", "csv"])
        .arg(deck.path())
        .env("HOSTNAME", "h,x")
        .output()
        .unwrap_or_else(|e| panic!("failed to run fnec: {e}"));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "fnec failed:\n{stderr}");
    let rows: Vec<&str> = stderr
        .lines()
        .filter_map(|l| l.strip_prefix("bench_csv:"))
        .collect();
    assert_eq!(rows.len(), 2, "a header and one record:\n{stderr}");
    let header = csv_fields(rows[0]);
    let record = csv_fields(rows[1]);
    assert_eq!(record.len(), header.len(), "{}", rows[1]);
    assert_eq!(record[1], "h,x");
    assert_eq!(record[2], deck.path().to_str().expect("a UTF-8 path"));
}

/// A line break, LF or a lone CR, cannot be carried in a one-line record: the
/// record is not written, a warning says so with the value quoted, and nothing
/// the path holds starts a line of its own (FND-432).
#[cfg(unix)]
#[test]
fn a_bench_csv_record_is_not_written_for_a_deck_path_holding_a_line_break() {
    let body =
        "GW 1 11 0 0 -5.282 0 0 5.282 0.001\nGE\nEX 0 1 6 0 1.0 0.0\nFR 0 1 0 0 14.2 0.0\nEN\n";
    for name in ["a\nbench_json:{}.nec", "a\nbench_csv:1,2.nec", "a\rb.nec"] {
        let deck = TempDeck::new(name, body);
        let output = Command::new(env!("CARGO_BIN_EXE_fnec"))
            .args(["--solver", "hallen", "--bench-format", "csv"])
            .arg(deck.path())
            .output()
            .unwrap_or_else(|e| panic!("failed to run fnec: {e}"));
        let raw = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{name:?}: fnec failed:\n{raw}");
        // Split on CR too: a reader with universal newlines would.
        let lines: Vec<&str> = raw.split(['\n', '\r']).collect();
        let csv: Vec<&&str> = lines
            .iter()
            .filter(|l| l.starts_with("bench_csv:"))
            .collect();
        assert_eq!(csv.len(), 1, "{name:?}: the header alone:\n{raw}");
        assert!(
            csv[0].starts_with("bench_csv:timestamp_unix_ms,"),
            "{name:?}: {raw}"
        );
        assert!(
            !lines.iter().any(|l| l.starts_with("bench_json:")),
            "{name:?}: {raw}"
        );
        assert!(
            raw.contains("holds a line break, so its bench_csv records are not written"),
            "{name:?}: {raw}"
        );
    }
}
