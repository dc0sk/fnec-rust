// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-526, end to end: a real ground through `--hosts`, whose workers solve
//! with the surface wave as the local run does, or fail the task. A fake `ssh` stands in for
//! the connection (see `distributed_fake_ssh.rs`); one test, as the scripts are written
//! before anything is spawned.

#![cfg(unix)]

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

mod common;

const FAKE_SSH: &str = "#!/bin/sh\n\
    while [ \"$1\" = \"-o\" ]; do shift 2; done\n\
    if [ \"$1\" = \"--\" ]; then shift; fi\n\
    shift\n\
    exec \"$@\"\n";

/// A worker of v0.27.1, by its refusal of any ground model but `"none"`, verbatim.
const OLD_WORKER: &str = r#"#!/bin/sh
while read -r line; do
  id=${line#*'"task_id":"'}; id=${id%%'"'*}
  case "$line" in
    *shutdown*) exit 0;;
    *'"ground_model":"none"'*) echo '{"status":"ok","task_id":"'"$id"'","frequency_hz":29900000.0,"impedance":{"re_ohm":60.0,"im_ohm":-7.0},"vswr_50":1.3,"feedpoint_current_mag":0.01,"feedpoint_current_phase_deg":1.0,"mesh":"MESH","hallen_basis":"linear"}';;
    *) echo '{"status":"error","task_id":"'"$id"'","frequency_hz":29900000.0,"error_code":"unsupported_config","error_message":"solver_config.ground_model = '"'"'sommerfeld'"'"' is not honoured: the worker takes the ground model from the deck'"'"'s GN card, not from the task. Send '"'"'none'"'"' and put the ground in the deck"}';;
  esac
done
"#;

fn script(dir: &Path, name: &str, text: &str) {
    let staged = dir.join("staging");
    let mut f = std::fs::File::create(&staged).expect("create");
    f.write_all(text.as_bytes()).expect("write");
    f.sync_all().expect("sync");
    f.set_permissions(std::fs::Permissions::from_mode(0o755))
        .expect("chmod");
    drop(f);
    std::fs::rename(&staged, dir.join(name)).expect("stage");
}

/// A level 5 m wire `up` metres over `gn`, `n` segments, fed in the middle.
fn deck(n: u32, up: f64, gn: &str) -> String {
    format!(
        "CE\nGW 1 {n} -2.5 0 {up} 2.5 0 {up} 0.001\nGE 0\n{gn}EX 0 1 {} 0 1 0\n\
         FR 0 1 0 0 29.9 0\nEN\n",
        n.div_ceil(2)
    )
}

#[test]
fn hosts_solve_with_the_surface_wave_as_the_local_run_does() {
    let dir = common::TempDir::new("hosts-ground");
    script(&dir, "ssh", FAKE_SSH);
    script(
        &dir,
        "old-fnec",
        &OLD_WORKER.replace("MESH", nec_worker::MESH),
    );
    // A worker of another version, which sees no ground, and declines what this one solves.
    let other = OLD_WORKER
        .replace("MESH", nec_worker::MESH)
        .replace(r#""linear"}"#, r#""linear","ground_solved":"none"}"#)
        .replace("    *) echo", "    *never*) echo");
    let declines = OLD_WORKER
        .replace("MESH", nec_worker::MESH)
        .replace(r#""ground_model":"none""#, r#""ground_model":"sommerfeld""#)
        .replace(
            r#""linear"}"#,
            r#""linear","ground_solved":"sommerfeld-declined-resolution"}"#,
        );
    script(&dir, "other-fnec", &other);
    script(&dir, "declining-fnec", &declines);
    for (name, binary) in [
        ("other.toml", dir.join("other-fnec").display().to_string()),
        (
            "declining.toml",
            dir.join("declining-fnec").display().to_string(),
        ),
        ("hosts.toml", env!("CARGO_BIN_EXE_fnec").to_string()),
        ("old.toml", dir.join("old-fnec").display().to_string()),
    ] {
        std::fs::write(
            dir.join(name),
            format!("[[worker]]\nhostname = \"w\"\nbinary_path = \"{binary}\"\n"),
        )
        .expect("write hosts");
    }
    let path = format!(
        "{}:{}",
        dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    // `(status, stdout, stderr)` of the deck, through the hosts file or here.
    let run = |deck: &str, hosts: Option<&str>, more: &[&str]| {
        let file = dir.join("a.nec");
        std::fs::write(&file, deck).expect("write deck");
        let mut c = Command::new(env!("CARGO_BIN_EXE_fnec"));
        c.env("PATH", &path);
        if let Some(h) = hosts {
            c.arg("--hosts").arg(dir.join(h));
        } else {
            c.args(["--exec", "cpu"]);
        }
        let out = c.args(more).arg(&file).output().expect("run fnec");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let json = |deck: &str, hosts: Option<&str>, more: &[&str]| {
        let mut args = more.to_vec();
        args.extend(["--output-format", "json"]);
        let (status, out, err) = run(deck, hosts, &args);
        assert_eq!(status, Some(0), "{err}");
        let v: serde_json::Value = serde_json::from_str(&out).expect("JSON");
        let r = &v[0];
        (
            r["z_re"].as_f64().expect("R"),
            r["z_im"].as_f64().expect("X"),
            r["gsolver"].as_str().map(str::to_owned),
            err,
        )
    };
    let wave = ["--ground-solver", "sommerfeld"];
    let rcm = ["--ground-solver", "rcm"];
    let soil = "GN 2 0 0 0 13 0.005\n";
    let low = deck(21, 0.5, soil);

    // The local run's number, label, info line and diagnostics.
    let here = json(&low, None, &[]);
    let there = json(&low, Some("hosts.toml"), &[]);
    // To the last digits: a number may lose its last bit on the wire.
    let same = |a: f64, b: f64| (a - b).abs() < 1e-9;
    assert!(
        same(there.0, here.0) && same(there.1, here.1),
        "{there:?} {here:?}"
    );
    assert_eq!(there.2, here.2);
    assert_eq!(there.2.as_deref(), Some("sommerfeld-applied"));
    for err in [&here.3, &there.3] {
        assert!(!err.contains("above finite ground"), "{err}");
        assert_eq!(
            common::diag_field(err, "gsolver"),
            Some("sommerfeld-applied")
        );
    }
    // Asked for by name, the same; and the reflection coefficient, whose caveat names it.
    let named = json(&low, Some("hosts.toml"), &wave);
    assert_eq!(
        (named.0, named.1, named.2),
        (there.0, there.1, there.2.clone())
    );
    let plain = json(&low, Some("hosts.toml"), &rcm);
    assert!((plain.0 - there.0).abs() > 5.0, "{plain:?} {there:?}");
    assert_eq!(plain.2.as_deref(), Some("rcm"));
    assert_eq!(common::diag_field(&plain.3, "gsolver"), Some("rcm"));
    assert!(plain.3.contains("re-run with `--ground-solver sommerfeld`"));

    // A mesh too coarse for it: the reflection coefficient, said once, with the way out
    // that a run with hosts has.
    let sweep = deck(5, 0.1, soil).replace("FR 0 1 0 0 29.9 0", "FR 0 3 0 0 28 1");
    let coarse = json(&sweep, Some("hosts.toml"), &[]);
    assert_eq!(coarse.3.matches("gsolver=").count(), 3, "{}", coarse.3);
    assert_eq!(coarse.2.as_deref(), Some("sommerfeld-declined-resolution"));
    let said = "solved by the ground's reflection coefficient alone";
    assert_eq!(coarse.3.matches(said).count(), 1, "{}", coarse.3);
    assert!(coarse.3.contains("run it without `--hosts`"));
    assert!(!coarse.3.contains("re-run with `--solver mpie`"));
    assert!(!coarse.3.contains("re-run with `--ground-solver"));
    // The local run's number; and as no worker is asked for the wave there, one from before
    // solves it too, and the record still says that it was declined (FND-569).
    let local = json(&sweep, None, &[]);
    assert!(same(coarse.0, local.0) && same(coarse.1, local.1));
    assert_eq!(coarse.2, local.2);
    let point = deck(5, 0.1, soil);
    let old = json(&point, Some("old.toml"), &[]);
    assert_eq!((old.0, old.1), (60.0, -7.0));
    assert_eq!(old.2.as_deref(), Some("sommerfeld-declined-resolution"));
    assert_eq!(old.3.matches(said).count(), 1, "{}", old.3);
    assert!(!old.3.contains("removing from pool"), "{}", old.3);
    // One that sees no ground there is still refused.
    let (status, _, err) = run(&point, Some("other.toml"), &[]);
    assert_eq!(status, Some(1));
    assert!(err.contains("where this fnec has 'rcm'"), "{err}");

    // What nothing confirms is said as locally: a wire six radii up.
    let thick = low
        .replace("0.5 0.001", "0.5 0.08")
        .replace("GW 1 21", "GW 1 11");
    let thick = json(
        &thick.replace("EX 0 1 11", "EX 0 1 6"),
        Some("hosts.toml"),
        &[],
    );
    assert!(
        thick.3.contains("wire radii above the ground"),
        "{}",
        thick.3
    );

    // No real ground: nothing to ask for.
    let free = json(&deck(21, 0.5, ""), Some("hosts.toml"), &wave);
    assert_eq!(free.2, None);
    assert_eq!(common::diag_field(&free.3, "gsolver"), Some("n/a"));

    // The pulse basis has no surface wave on a worker.
    let mut pulse = wave.to_vec();
    pulse.extend(["--hallen-basis", "pulse"]);
    let (status, _, err) = run(&low, Some("hosts.toml"), &pulse);
    assert_eq!(status, Some(1));
    assert!(err.contains("not supported with --hosts in the pulse basis"));

    // A worker from before is asked for the surface wave without any flag: the point fails
    // and says what to do. With that flag, or without a real ground, it goes on working.
    assert_eq!(run(&low, Some("old.toml"), &rcm).0, Some(0));
    assert_eq!(run(&deck(21, 0.5, ""), Some("old.toml"), &[]).0, Some(0));
    let (status, out, err) = run(&low, Some("old.toml"), &[]);
    assert_ne!(status, Some(0));
    assert!(!out.contains("60"), "{out}");
    assert!(
        err.contains("--ground-solver rcm to keep using it"),
        "{err}"
    );

    // Beside one that solves it, the old one is removed and no point is lost; alone, it is
    // warned of once, and each point says that none is left.
    let one = |h: &str| std::fs::read_to_string(dir.join(h)).expect("hosts");
    let both = one("old.toml").replace("\"w\"", "\"o\"") + &one("hosts.toml");
    std::fs::write(dir.join("both.toml"), both).expect("write hosts");
    let sweep = deck(151, 0.5, soil).replace("FR 0 1 0 0 29.9 0", "FR 0 12 0 0 28 0.1");
    let removed = "warning: worker 'ssh:o' is another version of fnec, removing from pool: ";
    let (status, out, err) = run(&sweep, Some("both.toml"), &[]);
    assert_eq!(status, Some(0), "{err}");
    assert_eq!(out.lines().filter(|l| l.starts_with("Z ")).count(), 12);
    assert_eq!(err.matches(removed).count(), 1, "{err}");
    let (status, _, err) = run(&sweep, Some("old.toml"), &[]);
    assert_eq!(status, Some(1));
    let removed = removed.replace("ssh:o", "ssh:w");
    assert_eq!(err.matches(&removed).count(), 1, "{err}");
    let none = "error: no worker left (of another version of fnec, see the warnings: ssh:w)";
    assert_eq!(err.matches(none).count(), 12, "{err}");

    // One that sees the deck otherwise than this build does: the record would be untrue.
    for (hosts, more, here) in [
        ("declining.toml", &[][..], "'sommerfeld-applied'"),
        ("other.toml", &rcm[..], "'rcm'"),
    ] {
        let (status, out, err) = run(&low, Some(hosts), more);
        assert_ne!(status, Some(0));
        assert!(!out.contains("60"), "{out}");
        assert!(
            err.contains(&format!("where this fnec has {here}")),
            "{err}"
        );
    }
}
