// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-360: `--hosts` returns feedpoint impedances only, so a deck's `RP`, `NE` and
//! `NH` cards are not computed, and the run says so once, before any host is
//! dialled. It said nothing: a 3-frequency, 21-segment dipole with `RP 0 37 73 …`
//! gave exit 0, 24 stdout lines and no `RADIATION_PATTERN` section while the same
//! deck run locally printed three.
//!
//! One test function, three runs, and **its own test binary**, for the `ETXTBSY`
//! reason `distributed_fake_ssh.rs` gives: the fake `ssh` is written once, before
//! anything is spawned. The recipe is that file's.

use std::io::Write;
use std::process::Command;

mod common;

/// A 3-frequency, 21-segment dipole with `extra` cards before `EN`.
fn deck(extra: &str) -> String {
    format!(
        "CE\nGW 1 21 0 0 -5.3 0 0 5.3 0.001\nGE 0\nEX 0 1 11 0 1 0\nFR 0 3 0 0 13 0.5\n{extra}EN\n"
    )
}

const FAKE_SSH: &str = "#!/bin/sh\n\
    while [ \"$1\" = \"-o\" ]; do shift 2; done\n\
    if [ \"$1\" = \"--\" ]; then shift; fi\n\
    shift\n\
    exec \"$@\"\n";

struct Run {
    status: Option<i32>,
    stdout: String,
    stderr: String,
}

fn run(dir: &std::path::Path, deck_name: &str, args: &[&str]) -> Run {
    let path = format!(
        "{}:{}",
        dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--hosts")
        .arg(dir.join("hosts.toml"))
        .args(args)
        .arg(dir.join(deck_name))
        .env("PATH", path)
        .output()
        .expect("run fnec --hosts");
    Run {
        status: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

fn z_lines(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter(|l| l.starts_with("Z "))
        .map(str::to_owned)
        .collect()
}

/// How many stderr lines say the run is feedpoints-only.
fn notices(stderr: &str) -> Vec<&str> {
    stderr
        .lines()
        .filter(|l| l.contains("returns feedpoint impedances only"))
        .collect()
}

#[cfg(unix)]
#[test]
fn hosts_says_which_grid_cards_it_does_not_compute() {
    let dir = common::TempDir::new("fake-ssh-grid");
    for (name, extra) in [
        ("rp.nec", "RP 0 37 73 1000 0 0 5 5\n"),
        (
            "nenh.nec",
            "NE 0 10 10 10 0 0 0 1 1 1\nNH 0 5 5 5 0 0 0 1 1 1\n",
        ),
        ("plain.nec", ""),
    ] {
        std::fs::write(dir.join(name), deck(extra)).expect("write deck");
    }
    std::fs::write(
        dir.join("hosts.toml"),
        format!(
            "[[worker]]\nhostname = \"grid\"\nbinary_path = \"{}\"\n",
            env!("CARGO_BIN_EXE_fnec")
        ),
    )
    .expect("write hosts.toml");
    {
        let staged = dir.join("ssh.staging");
        let mut f = std::fs::File::create(&staged).expect("create fake ssh");
        f.write_all(FAKE_SSH.as_bytes()).expect("write fake ssh");
        f.sync_all().expect("sync fake ssh");
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o755))
            .expect("chmod fake ssh");
        drop(f);
        std::fs::rename(&staged, dir.join("ssh")).expect("stage fake ssh");
    }

    // The control: a deck with no grid card says nothing, and prints its three
    // impedances.
    let plain = run(&dir, "plain.nec", &[]);
    assert_eq!(plain.status, Some(0), "{}", plain.stderr);
    assert!(notices(&plain.stderr).is_empty(), "{}", plain.stderr);
    let want = z_lines(&plain.stdout);
    assert_eq!(want.len(), 3, "{}", plain.stdout);

    // An `RP` deck: the same impedances, the card named once with its point and
    // frequency counts (2701 = 37 x 73), not once per point.
    let rp = run(&dir, "rp.nec", &[]);
    assert_eq!(rp.status, Some(0), "{}", rp.stderr);
    assert_eq!(z_lines(&rp.stdout), want, "the impedances are unchanged");
    assert!(!rp.stdout.contains("RADIATION_PATTERN"), "{}", rp.stdout);
    let n = notices(&rp.stderr);
    assert_eq!(n.len(), 1, "once, not per point:\n{}", rp.stderr);
    assert!(
        n[0].starts_with("warning: --hosts returns feedpoint impedances only")
            && n[0].contains("RP card (2701 points × 3 frequencies)")
            && n[0].contains("Run without --hosts"),
        "{}",
        n[0]
    );

    // `NE` and `NH`: both named.
    let nf = run(&dir, "nenh.nec", &[]);
    assert_eq!(nf.status, Some(0), "{}", nf.stderr);
    assert_eq!(z_lines(&nf.stdout), want);
    let n = notices(&nf.stderr);
    assert_eq!(n.len(), 1, "{}", nf.stderr);
    assert!(
        n[0].contains("NE card (1000 points × 3 frequencies)")
            && n[0].contains("NH card (125 points × 3 frequencies)"),
        "{}",
        n[0]
    );

    // The hosts branch serves JSON too: the same single line, and not also the
    // local JSON run's `info:` (which never runs here).
    let js = run(&dir, "rp.nec", &["--output-format", "json"]);
    assert_eq!(js.status, Some(0), "{}", js.stderr);
    assert_eq!(notices(&js.stderr).len(), 1, "{}", js.stderr);
    assert!(
        !js.stderr
            .contains("info: this run prints feedpoint impedances only"),
        "{}",
        js.stderr
    );
}
