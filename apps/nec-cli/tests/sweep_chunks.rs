//! FND-332, part 2: a sweep is solved and printed a batch at a time.
//!
//! * The report is the same bytes whatever the batch size and the thread count,
//!   and each block is under its own frequency (anchored on nec2c 1.3.1's gain
//!   at theta = 30 degrees: -4.75, -5.49, -6.88 dBi at 10, 15, 20 MHz).
//! * A sweep whose tables would not fit the address space unbatched finishes
//!   under `ulimit -v`, with the one-frequency control alongside.
//! * A reader that closes the pipe ends a multi-batch sweep, non-zero, and does
//!   not hang it.

mod common;

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const ANCHOR: &str = "tests/fixtures/fnd332/sweep-rp.nec";

fn fnec() -> Command {
    Command::new(env!("CARGO_BIN_EXE_fnec"))
}

fn anchor() -> String {
    format!("{}/{ANCHOR}", env!("CARGO_MANIFEST_DIR"))
}

struct Out {
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: String,
}

fn run(mut cmd: Command) -> Out {
    let out = cmd.output().expect("run fnec");
    Out {
        code: out.status.code(),
        stdout: out.stdout,
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

/// The theta = 30 gain of each frequency's `RADIATION_PATTERN`, in order.
fn gains_at_30(stdout: &[u8]) -> Vec<(f64, f64)> {
    let text = String::from_utf8_lossy(stdout);
    let mut out = Vec::new();
    let mut freq = f64::NAN;
    let mut lines = text.lines();
    while let Some(l) = lines.next() {
        if let Some(f) = l.strip_prefix("FREQ_MHZ ") {
            // The closing SWEEP_POINTS header has the same prefix and no number.
            if let Ok(f) = f.trim().parse() {
                freq = f;
            }
        }
        if l == "RADIATION_PATTERN" {
            // Past the section's own header lines to its first row.
            let row = lines
                .by_ref()
                .find(|l| l.starts_with(|c: char| c.is_ascii_digit()))
                .expect("first pattern row");
            let f: Vec<&str> = row.split_whitespace().collect();
            assert_eq!(f[0], "30.0000", "{row}");
            out.push((freq, f[2].parse().expect("gain")));
        }
    }
    out
}

#[test]
fn a_batched_sweep_prints_the_same_report_under_each_frequency() {
    let nec2c = [(10.0, -4.75), (15.0, -5.49), (20.0, -6.88)];
    let base = run({
        let mut c = fnec();
        c.args(["--exec", "cpu"]).arg(anchor());
        c
    });
    assert_eq!(base.code, Some(0), "{}", base.stderr);
    let gains = gains_at_30(&base.stdout);
    assert_eq!(gains.len(), 3, "{}", String::from_utf8_lossy(&base.stdout));
    for ((f, g), (nf, ng)) in gains.iter().zip(nec2c) {
        assert!((f - nf).abs() < 1e-9, "block under {f}, wanted {nf}");
        assert!((g - ng).abs() < 0.05, "{f} MHz: {g} against nec2c {ng}");
    }
    // One thread, many threads, and a budget so small that a batch is one point:
    // the same bytes. A block printed under another frequency, a lost blank
    // line between blocks, or a reordered point would differ.
    for (threads, budget) in [("1", None), ("8", None), ("2", Some("1")), ("8", Some("1"))] {
        let mut c = fnec();
        c.args(["--exec", "cpu"])
            .arg(anchor())
            .env("RAYON_NUM_THREADS", threads);
        if let Some(b) = budget {
            c.env("FNEC_SWEEP_MEMORY_BUDGET_MB", b);
        }
        let out = run(c);
        assert_eq!(out.code, Some(0), "{}", out.stderr);
        assert_eq!(
            out.stdout, base.stdout,
            "threads {threads}, budget {budget:?}: the report changed"
        );
    }
}

/// 24 frequencies of a 500 000-point grid: about 1.3 GB of tables if every
/// frequency's are held, 0.5 GB when they are printed and dropped a batch at a
/// time (measured, release of the debug binary: RSS 566 MB against an abort at
/// `ulimit -v` 1.4 GB).
fn big_sweep(n: usize, dir: &common::TempDir) -> std::path::PathBuf {
    let deck = dir.join("big.nec");
    std::fs::write(
        &deck,
        format!(
            "CE\nGW 1 51 0 0 -5 0 0 5 0.001\nGE\nEX 0 1 26 0 1 0\n\
             FR 0 {n} 0 0 14 0.1\nRP 0 500 1000 1000 0 0 0.36 0.36\nEN\n"
        ),
    )
    .expect("write deck");
    deck
}

/// `ulimit -v` counts address space, thread stacks and arenas included, so the
/// limit was measured at the thread count and budget this test pins.
#[cfg(target_os = "linux")]
fn limited(deck: &std::path::Path) -> Out {
    let mut c = Command::new("sh");
    c.args(["-c", "ulimit -v \"$1\"; shift; exec \"$@\""])
        .arg("sh")
        .arg("1000000")
        .arg(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu"])
        .arg(deck)
        .env("RAYON_NUM_THREADS", "2")
        .env("FNEC_SWEEP_MEMORY_BUDGET_MB", "700");
    run(c)
}

/// The sweep that aborted with `memory allocation of 40000000 bytes failed`, no
/// output and exit 134 now prints every frequency; the same deck at one
/// frequency, under the same limit, is the control that the limit itself is not
/// too small for a point.
#[cfg(target_os = "linux")]
#[test]
fn a_sweep_whose_tables_do_not_fit_unbatched_finishes_under_a_limit() {
    let dir = common::TempDir::new("chunkmem");
    let one = limited(&big_sweep(1, &dir));
    assert_eq!(
        one.code,
        Some(0),
        "the control point does not fit: {}",
        one.stderr
    );

    let many = limited(&big_sweep(24, &dir));
    assert_eq!(many.code, Some(0), "{}", many.stderr);
    let blocks = String::from_utf8_lossy(&many.stdout)
        .matches("FNEC FEEDPOINT REPORT")
        .count();
    assert_eq!(blocks, 24, "one report per frequency");
}

/// A reader that goes away ends a multi-batch sweep, non-zero, and does not hang
/// it: each batch is printed from the calling thread with no worker waiting on
/// it. The tripwire for any later design that gates workers on the printer.
#[test]
fn a_closed_pipe_ends_a_multi_batch_sweep() {
    let dir = common::TempDir::new("chunkpipe");
    let deck = dir.join("pipe.nec");
    std::fs::write(
        &deck,
        "CE\nGW 1 21 0 0 -5 0 0 5 0.001\nGE\nEX 0 1 11 0 1 0\n\
         FR 0 12 0 0 14 0.1\nRP 0 100 100 1000 0 0 1 3.6\nEN\n",
    )
    .expect("write deck");
    let mut child = fnec()
        .args(["--exec", "cpu"])
        .arg(&deck)
        // A budget this small makes every batch one point.
        .env("FNEC_SWEEP_MEMORY_BUDGET_MB", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn fnec");
    let mut stdout = child.stdout.take().expect("stdout");
    let mut first = [0u8; 64];
    stdout.read_exact(&mut first).expect("the first bytes");
    drop(stdout);
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().expect("wait") {
            break s;
        }
        if start.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            panic!("the sweep outlived its reader by 60 s");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(
        !status.success(),
        "a sweep whose reader left reported success"
    );
}
