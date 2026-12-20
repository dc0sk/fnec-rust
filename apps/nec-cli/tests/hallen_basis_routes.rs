// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The Hallén route table, pulse half (FND-504/505; design v2.1 §5.4; PR 3 spec §8).
//!
//! One physical wire — the F1 dipole at 21 segments, 14 MHz, 1 mm — spelled once
//! per route the CLI can take (plain, paths, graph, PEC contact, ground image,
//! current drive, plane wave, NT, loads by card and by config, `--hosts`,
//! `converge`, `match`). Each case must exit 0, show the `diag:` fields that prove
//! its route was forced (a deck that falls back to the plain route fails here
//! instead of passing on it), and land within `routes.toml`'s spread bounds of its
//! reference. The spreads are printed: they are how far the routes are apart on the
//! pulse basis today, the baseline the linear basis must not make worse (PR 4 on).

use num_complex::Complex64 as C;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

mod common;

const H: f64 = 5.3534368;
const N: usize = 21;

fn gw(tag: usize, n: usize, a: [f64; 3], b: [f64; 3], r: &str) -> String {
    format!(
        "GW {tag} {n} {:.7} {:.7} {:.7} {:.7} {:.7} {:.7} {r}",
        a[0], a[1], a[2], b[0], b[1], b[2]
    )
}

fn z(p: f64) -> [f64; 3] {
    [0.0, 0.0, p]
}

fn deck(gws: &[String], ge: &str, extra: &str, ex: &str) -> String {
    format!(
        "CM FND-504 route case\nCE\n{}\n{ge}\n{extra}{ex}\nFR 0 1 0 0 14 0\nEN\n",
        gws.join("\n")
    )
}

fn r1() -> String {
    deck(
        &[gw(1, N, z(-H), z(H), "0.001")],
        "GE 0",
        "",
        "EX 0 1 11 0 1 0",
    )
}

fn one_segment_gws() -> Vec<String> {
    let d0 = 2.0 * H / N as f64;
    (0..N)
        .map(|k| {
            gw(
                k + 1,
                1,
                z(-H + k as f64 * d0),
                z(-H + (k + 1) as f64 * d0),
                "0.001",
            )
        })
        .collect()
}

/// R3's three wires; `forward` writes the lower arm tip → centre, `upper_r` is the
/// upper arm's radius token.
fn three_wires(forward: bool, upper_r: &str) -> String {
    let c = H / N as f64;
    let lower = if forward {
        gw(1, 10, z(-H), z(-c), "0.001")
    } else {
        gw(1, 10, z(-c), z(-H), "0.001")
    };
    deck(
        &[
            lower,
            gw(2, 1, z(-c), z(c), "0.001"),
            gw(3, 10, z(c), z(H), upper_r),
        ],
        "GE 0",
        "",
        "EX 0 2 1 0 1 0",
    )
}

/// The deck(s) of a case: (spelling, twin).
fn spellings(id: &str) -> (String, Option<String>) {
    let plane = "EX 1 1 1 0 90 0 0";
    match id {
        "R1" | "R14" | "R17" | "R18" => (r1(), None),
        "R2" => (
            deck(&one_segment_gws(), "GE 0", "", "EX 0 11 1 0 1 0"),
            None,
        ),
        "R3" => (three_wires(false, "0.001"), None),
        "R3c" => (three_wires(true, "0.001"), None),
        "R4" => (three_wires(true, "0.001002"), None),
        "R4c" => (three_wires(true, "0.0010005"), None),
        "R5" => (
            deck(
                &[gw(1, 11, z(0.0), z(H), "0.001")],
                "GE 1\nGN 1",
                "",
                "EX 0 1 1 0 1 0",
            ),
            Some(deck(
                &[gw(1, 22, z(-H), z(H), "0.001")],
                "GE 0",
                "",
                "EX 0 1 11 0 1 0\nEX 0 1 12 0 1 0",
            )),
        ),
        "R6" => (
            deck(
                &[gw(1, N, [-H, 0.0, H], [H, 0.0, H], "0.001")],
                "GE 0\nGN 1",
                "",
                "EX 0 1 11 0 1 0",
            ),
            Some(deck(
                &[
                    gw(1, N, [-H, 0.0, H], [H, 0.0, H], "0.001"),
                    gw(2, N, [-H, 0.0, -H], [H, 0.0, -H], "0.001"),
                ],
                "GE 0",
                "",
                "EX 0 1 11 0 1 0\nEX 0 2 11 0 -1 0",
            )),
        ),
        "R7" => (
            deck(
                &[gw(1, N, z(-H), z(H), "0.001")],
                "GE 0",
                "",
                "EX 4 1 11 0 1 0",
            ),
            None,
        ),
        "R8" => (
            deck(&[gw(1, N, z(-H), z(H), "0.001")], "GE 0", "", plane),
            Some(deck(&one_segment_gws(), "GE 0", "", plane)),
        ),
        "R9" => (
            deck(
                &[gw(1, N, z(-H), z(H), "0.001")],
                "GE 0",
                "NT 1 11 1 11 0.002 0 0 0 0 0\n",
                "EX 0 1 11 0 1 0",
            ),
            None,
        ),
        "R10" => (
            deck(
                &[gw(1, N, z(-H), z(H), "0.001")],
                "GE 0",
                "LD 0 1 6 6 50 0 0\n",
                "EX 0 1 11 0 1 0",
            ),
            Some(r1()),
        ),
        other => panic!("routes.toml names {other}, which this test does not build"),
    }
}

struct Out {
    stdout: String,
    stderr: String,
}

fn fnec(dir: &Path, args: &[&str], deck_name: &str, body: &str, path_env: Option<&str>) -> Out {
    let p = dir.join(deck_name);
    std::fs::write(&p, body).expect("write deck");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
    cmd.args(args).arg(&p);
    if let Some(path) = path_env {
        cmd.env("PATH", path);
    }
    let out = cmd.output().expect("run fnec");
    let o = Out {
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    };
    assert!(
        out.status.success(),
        "{deck_name} {args:?}: exit {:?}\n{}",
        out.status.code(),
        o.stderr
    );
    o
}

/// Every feedpoint's Z from `--output-format json`.
fn feeds(o: &Out) -> Vec<C> {
    let v: serde_json::Value =
        serde_json::from_str(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", o.stdout));
    v[0]["feedpoints"]
        .as_array()
        .expect("feedpoints")
        .iter()
        .map(|f| {
            C::new(
                f["z_re"].as_f64().expect("z_re"),
                f["z_im"].as_f64().expect("z_im"),
            )
        })
        .collect()
}

/// The current of the 11th segment counted along the wire (tag 1 seg 11, or tag 11 seg 1).
fn centre_current(o: &Out) -> C {
    let mut table = false;
    for l in o.stdout.lines() {
        if l == "CURRENTS" {
            table = true;
            continue;
        }
        let f: Vec<&str> = l.split_whitespace().collect();
        if table && f.len() == 6 && ((f[0] == "1" && f[1] == "11") || (f[0] == "11" && f[1] == "1"))
        {
            return C::new(f[2].parse().expect("re"), f[3].parse().expect("im"));
        }
    }
    panic!("no centre current in\n{}", o.stdout)
}

fn check_diag(id: &str, which: &str, stderr: &str, want: Option<&toml::Value>) {
    let Some(t) = want.and_then(|w| w.as_table()) else {
        return;
    };
    for (k, v) in t {
        let v = v.as_str().expect("diag values are strings");
        assert_eq!(
            common::diag_field(stderr, k),
            Some(v),
            "{id} ({which}) did not reach its route: {k}={v} expected in\n{stderr}"
        );
    }
}

const FAKE_SSH: &str = "#!/bin/sh\n\
    while [ \"$1\" = \"-o\" ]; do shift 2; done\n\
    if [ \"$1\" = \"--\" ]; then shift; fi\n\
    shift\n\
    exec \"$@\"\n";

/// A directory holding a fake `ssh` and a `hosts.toml` naming a local worker.
#[cfg(unix)]
fn hosts_dir(dir: &Path) -> (PathBuf, String) {
    use std::os::unix::fs::PermissionsExt;
    let staged = dir.join("ssh.staging");
    let mut f = std::fs::File::create(&staged).expect("create fake ssh");
    f.write_all(FAKE_SSH.as_bytes()).expect("write fake ssh");
    f.sync_all().expect("sync fake ssh");
    f.set_permissions(std::fs::Permissions::from_mode(0o755))
        .expect("chmod");
    drop(f);
    std::fs::rename(&staged, dir.join("ssh")).expect("stage fake ssh");
    let hosts = dir.join("hosts.toml");
    std::fs::write(
        &hosts,
        format!(
            "[[worker]]\nhostname = \"local\"\nbinary_path = \"{}\"\n",
            env!("CARGO_BIN_EXE_fnec")
        ),
    )
    .expect("write hosts.toml");
    let path = format!(
        "{}:{}",
        dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    (hosts, path)
}

#[cfg(unix)]
#[test]
fn every_pulse_route_agrees_within_the_table() {
    let table: toml::Value = toml::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hallen-gate/routes.toml"),
        )
        .expect("routes.toml"),
    )
    .expect("routes.toml is TOML");
    let routes = table["route"].as_array().expect("[[route]]");
    let dir = common::TempDir::new("hallen-routes");
    let json = ["--exec", "cpu", "--output-format", "json"];
    let r1_out = fnec(&dir, &json, "R1.nec", &r1(), None);
    let z1 = feeds(&r1_out)[0];
    let mut spreads: BTreeMap<String, f64> = BTreeMap::new();
    let mut failures = Vec::new();
    for r in routes {
        let id = r["id"].as_str().expect("id");
        let (spelling, twin) = spellings(id);
        let pulse = &r["pulse"];
        assert_eq!(
            pulse["outcome"].as_str(),
            Some("agree"),
            "{id}: pulse outcome"
        );
        let reference = r.get("ref").and_then(|v| v.as_str());
        let spread = match id {
            "R1" => {
                check_diag(id, "spelling", &r1_out.stderr, r.get("diag"));
                println!("R1   Z = {} + j{}", z1.re, z1.im);
                continue;
            }
            "R8" => {
                let a = fnec(&dir, &["--exec", "cpu"], "R8.nec", &spelling, None);
                let b = fnec(
                    &dir,
                    &["--exec", "cpu"],
                    "R8t.nec",
                    twin.as_deref().expect("twin"),
                    None,
                );
                check_diag(id, "spelling", &a.stderr, r.get("diag"));
                check_diag(id, "twin", &b.stderr, r.get("diag"));
                let (ia, ib) = (centre_current(&a), centre_current(&b));
                (ia - ib).norm() / ib.norm()
            }
            "R14" => {
                let (hosts, path) = hosts_dir(&dir);
                let hosts = hosts.to_str().expect("utf-8").to_string();
                let o = fnec(
                    &dir,
                    &["--hosts", &hosts, "--output-format", "json"],
                    "R14.nec",
                    &spelling,
                    Some(&path),
                );
                check_diag(id, "spelling", &o.stderr, r.get("diag"));
                (feeds(&o)[0] - z1).norm()
            }
            "R17" => {
                let o = fnec(
                    &dir,
                    &["converge", "--factors", "1,3", "--output-format", "json"],
                    "R17.nec",
                    &spelling,
                    None,
                );
                let v: serde_json::Value = serde_json::from_str(&o.stdout).expect("json");
                let m = &v["rows"][0]["meshes"][0];
                assert_eq!(m["route"].as_str(), Some("plain"), "R17: {m}");
                assert_eq!(m["factor"].as_u64(), Some(1), "R17: {m}");
                (C::new(
                    m["z_re"].as_f64().expect("z_re"),
                    m["z_im"].as_f64().expect("z_im"),
                ) - z1)
                    .norm()
            }
            "R18" => {
                let o = fnec(
                    &dir,
                    &["match", "--output-format", "json"],
                    "R18.nec",
                    &spelling,
                    None,
                );
                let v: serde_json::Value = serde_json::from_str(&o.stdout).expect("json");
                let zl = &v["blocks"][0]["z_load"];
                (C::new(
                    zl["re"].as_f64().expect("re"),
                    zl["im"].as_f64().expect("im"),
                ) - z1)
                    .norm()
            }
            _ => {
                let a = fnec(&dir, &json, &format!("{id}.nec"), &spelling, None);
                check_diag(id, "spelling", &a.stderr, r.get("diag"));
                let za = feeds(&a);
                match reference {
                    Some("R1") => (za[0] - z1).norm(),
                    Some("shunt") => (za[0] - 1.0 / (1.0 / z1 + 0.002)).norm(),
                    Some("twin") => {
                        let t = twin.expect("a twin spelling");
                        let b = if id == "R10" {
                            let cfg = dir.join("loads.toml");
                            std::fs::write(
                                &cfg,
                                "[[laplace_load]]\ntag = 1\nseg_first = 6\nnumerator = [50.0]\n\
                                 denominator = [1.0]\n",
                            )
                            .expect("write loads.toml");
                            let cfg = cfg.to_str().expect("utf-8").to_string();
                            let mut args = json.to_vec();
                            args.extend(["--loads-config", &cfg]);
                            fnec(&dir, &args, "R10t.nec", &t, None)
                        } else {
                            fnec(&dir, &json, &format!("{id}t.nec"), &t, None)
                        };
                        check_diag(id, "twin", &b.stderr, r.get("twin_diag"));
                        let zb = feeds(&b);
                        // Every feed of the twin must equal the case (R5: both of them).
                        zb.iter().map(|z| (za[0] - z).norm()).fold(0.0, f64::max)
                    }
                    other => panic!("{id}: unknown ref {other:?}"),
                }
            }
        };
        let (max, min, unit) = if let Some(m) = pulse.get("max_rel") {
            (m.as_float().expect("max_rel"), 0.0, "rel")
        } else {
            (
                pulse["max_ohm"].as_float().expect("max_ohm"),
                pulse
                    .get("min_ohm")
                    .and_then(toml::Value::as_float)
                    .unwrap_or(0.0),
                "Ω",
            )
        };
        println!("{id:<4} spread {spread:.3e} {unit} (min {min}, max {max})");
        spreads.insert(id.to_string(), spread);
        if !(spread >= min && spread <= max) {
            failures.push(format!(
                "{id}: spread {spread:.3e} {unit} outside [{min}, {max}]"
            ));
        }
    }
    let want: Vec<&str> = vec![
        "R1", "R10", "R14", "R17", "R18", "R2", "R3", "R3c", "R4", "R4c", "R5", "R6", "R7", "R8",
        "R9",
    ];
    let mut got: Vec<&str> = routes
        .iter()
        .map(|r| r["id"].as_str().expect("id"))
        .collect();
    got.sort();
    assert_eq!(got, want, "routes.toml's cases");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
