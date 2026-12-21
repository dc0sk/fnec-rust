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
//!
//! The basis flag's half (PR 4 spec §8). Every case runs three times:
//!
//! 1. no flag — the assertions above, plus `current_basis=pulse` on the `diag:` line
//!    and the basis in the record (`"hallen_basis":"pulse"`, or `HALLEN_BASIS pulse`
//!    in a text report);
//! 2. `--hallen-basis pulse` — exit 0, the same two, every number **bit-equal** to
//!    run 1 and the same stderr class list;
//! 3. `--hallen-basis linear` — a non-zero exit, empty stdout, the `info:` line, and
//!    the session's refusal naming exactly the route slug `routes.toml` gives (a
//!    usage row: exit 2 and its usage text).
//!
//! How a frontend that ignores the flag shows: if it drops the flag before the
//! session, run 3 exits 0 with a number (red on the exit status); if it passes the
//! flag to the output check but not to the session, run 3 fails with the
//! `BasisMismatch` text, which is not the slug sentence (red on the text). **Run 2
//! cannot see a dropped flag**: the default and an explicit `pulse` are the same
//! value until the default flips (PR 11), so run 3 is the only detector in this PR.
//! The PR that flips the default must make run 2 a detector by adding
//! `current_basis=pulse` under an explicit `pulse` to its own acceptance.
//!
//! R12 and R13 ask for the device; where none is present the CLI's own fallback
//! answers, and the pulse run asserts only exit 0 and `current_basis=pulse`.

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
        "R1" | "R11" | "R12" | "R13" | "R14" | "R17" | "R18" | "R21" => (r1(), None),
        "R22" => (
            deck(
                &[gw(1, N, [-H, 0.0, H], [H, 0.0, H], "0.001")],
                "GE 0\nGN 2 0 0 0 13 0.005",
                "",
                "EX 0 1 11 0 1 0",
            ),
            None,
        ),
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
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Run `fnec <args> <deck>` and return its exit status and output.
fn fnec_status(
    dir: &Path,
    args: &[&str],
    deck_name: &str,
    body: &str,
    path_env: Option<&str>,
) -> Out {
    let p = dir.join(deck_name);
    std::fs::write(&p, body).expect("write deck");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
    cmd.args(args).arg(&p);
    if let Some(path) = path_env {
        cmd.env("PATH", path);
    }
    let out = cmd.output().expect("run fnec");
    Out {
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

/// [`fnec_status`], which must exit 0.
fn fnec(dir: &Path, args: &[&str], deck_name: &str, body: &str, path_env: Option<&str>) -> Out {
    let o = fnec_status(dir, args, deck_name, body, path_env);
    assert!(
        o.code == Some(0),
        "{deck_name} {args:?}: exit {:?}\n{}",
        o.code,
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

/// The `info:` line a valid `--hallen-basis linear` run prints before the solve.
const LINEAR_INFO: &str = "info: --hallen-basis linear is experimental (FND-504, FND-505)";

/// The nine route slugs of the session's refusal (PR 4 spec §4.1).
const SLUGS: [&str; 9] = [
    "plane-wave",
    "current-source",
    "pec-contact",
    "ground-image",
    "section-graph",
    "conductor-paths",
    "networks",
    "loads",
    "plain",
];

/// One `fnec` run of a case: its spelling or its twin, with the arguments that go
/// before the deck (the basis flag is appended to them).
struct Inv {
    twin: bool,
    args: Vec<String>,
    name: String,
    body: String,
    path: Option<String>,
}

impl Inv {
    fn run(&self, dir: &Path, flag: Option<&str>) -> Out {
        let mut args: Vec<&str> = self.args.iter().map(String::as_str).collect();
        if let Some(v) = flag {
            args.extend(["--hallen-basis", v]);
        }
        fnec_status(dir, &args, &self.name, &self.body, self.path.as_deref())
    }

    fn role(&self) -> &'static str {
        if self.twin {
            "twin"
        } else {
            "spelling"
        }
    }
}

/// The runs of a case, spelling first.
fn invocations(id: &str, r: &toml::Value, dir: &Path, hosts: &(String, String)) -> Vec<Inv> {
    let (spelling, twin) = spellings(id);
    let strings = |a: &[&str]| a.iter().map(ToString::to_string).collect::<Vec<_>>();
    let json: Vec<String> = match r.get("args").and_then(toml::Value::as_array) {
        Some(a) => {
            let mut v: Vec<String> = a
                .iter()
                .map(|s| s.as_str().expect("args are strings").to_string())
                .collect();
            v.extend(strings(&["--output-format", "json"]));
            v
        }
        None => strings(&["--exec", "cpu", "--output-format", "json"]),
    };
    let one = |args: Vec<String>, path: Option<String>| Inv {
        twin: false,
        args,
        name: format!("{id}.nec"),
        body: spelling.clone(),
        path,
    };
    let mut v = vec![match id {
        "R8" => one(strings(&["--exec", "cpu"]), None),
        "R14" => one(
            strings(&["--hosts", &hosts.0, "--output-format", "json"]),
            Some(hosts.1.clone()),
        ),
        "R17" => one(
            strings(&["converge", "--factors", "1,3", "--output-format", "json"]),
            None,
        ),
        "R18" => one(strings(&["match", "--output-format", "json"]), None),
        _ => one(json.clone(), None),
    }];
    if let Some(t) = twin {
        let args = match id {
            "R8" => strings(&["--exec", "cpu"]),
            "R10" => {
                let cfg = dir.join("loads.toml");
                std::fs::write(
                    &cfg,
                    "[[laplace_load]]\ntag = 1\nseg_first = 6\nnumerator = [50.0]\n\
                     denominator = [1.0]\n",
                )
                .expect("write loads.toml");
                let mut a = json.clone();
                a.extend(strings(&["--loads-config", cfg.to_str().expect("utf-8")]));
                a
            }
            _ => json.clone(),
        };
        v.push(Inv {
            twin: true,
            args,
            name: format!("{id}t.nec"),
            body: t,
            path: None,
        });
    }
    v
}

/// The numbers a run prints, compared by bits between run 1 and run 2.
fn numbers(id: &str, o: &Out) -> Vec<f64> {
    match id {
        "R8" => {
            let c = centre_current(o);
            vec![c.re, c.im]
        }
        "R17" => {
            let v: serde_json::Value = serde_json::from_str(&o.stdout).expect("json");
            v["rows"][0]["meshes"]
                .as_array()
                .expect("meshes")
                .iter()
                .flat_map(|m| {
                    [
                        m["z_re"].as_f64().expect("z_re"),
                        m["z_im"].as_f64().expect("z_im"),
                    ]
                })
                .collect()
        }
        "R18" => {
            let v: serde_json::Value = serde_json::from_str(&o.stdout).expect("json");
            let zl = &v["blocks"][0]["z_load"];
            vec![
                zl["re"].as_f64().expect("re"),
                zl["im"].as_f64().expect("im"),
            ]
        }
        _ => feeds(o).iter().flat_map(|z| [z.re, z.im]).collect(),
    }
}

/// The Z a run's first number pair is.
fn first_z(id: &str, o: &Out) -> C {
    let n = numbers(id, o);
    C::new(n[0], n[1])
}

/// A run answered in the pulse basis and says so: `current_basis=pulse` on its
/// `diag:` line, and the basis in its record — the JSON key, the text report's
/// `HALLEN_BASIS` section, or `converge`'s mesh key. `match` prints no basis of its
/// own (it checks its child's, PR 4 spec §5.5); its child's `diag:` line is on its
/// stderr. `converge` prints no `diag:` line.
fn assert_pulse_basis(id: &str, which: &str, o: &Out) {
    if id != "R17" {
        assert_eq!(
            common::diag_field(&o.stderr, "current_basis"),
            Some("pulse"),
            "{id} ({which}): current_basis=pulse expected in\n{}",
            o.stderr
        );
    }
    match id {
        "R8" => assert!(
            o.stdout.lines().any(|l| l == "HALLEN_BASIS pulse"),
            "{id} ({which}): no HALLEN_BASIS pulse line in\n{}",
            o.stdout
        ),
        "R17" => {
            let v: serde_json::Value = serde_json::from_str(&o.stdout).expect("json");
            for m in v["rows"][0]["meshes"].as_array().expect("meshes") {
                assert_eq!(m["hallen_basis"].as_str(), Some("pulse"), "{id}: {m}");
            }
        }
        "R18" => {}
        _ => {
            let v: serde_json::Value = serde_json::from_str(&o.stdout).expect("json");
            for rec in v.as_array().expect("records") {
                assert_eq!(
                    rec["hallen_basis"].as_str(),
                    Some("pulse"),
                    "{id} ({which}): {rec}"
                );
            }
        }
    }
}

/// One stderr line reduced to a class: every `diag:` line is one class (its fields
/// carry timings), any other line is its text less digits.
fn stderr_classes(stderr: &str) -> Vec<String> {
    let mut v: Vec<String> = stderr
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            if l.starts_with("diag:") {
                "diag".to_string()
            } else {
                l.chars().filter(|c| !c.is_ascii_digit()).collect()
            }
        })
        .collect();
    v.sort();
    v
}

/// A refused run printed no result: stdout is empty, or — a JSON run, which
/// writes its document of the points that solved even when one fails — the empty
/// array.
fn no_record(stdout: &str) -> bool {
    let t = stdout.trim();
    t.is_empty() || t == "[]"
}

/// A flag outcome (`usage` or, under `--hallen-basis pulse`, `solves`), checked;
/// `Err` names what was wrong.
fn check_flag_outcome(id: &str, which: &str, want: &toml::Value, o: &Out) -> Result<(), String> {
    let outcome = want["outcome"].as_str().expect("outcome");
    let fail = |what: &str| {
        Err(format!(
            "{id} ({which}): {what}; exit {:?}\nstdout:\n{}\nstderr:\n{}",
            o.code, o.stdout, o.stderr
        ))
    };
    match outcome {
        "usage" => {
            let text = want["text"].as_str().expect("a usage outcome has text");
            if o.code != Some(2) {
                return fail("a usage error must exit 2");
            }
            if !o.stderr.contains(text) {
                return fail(&format!("the usage text '{text}' is missing"));
            }
            if !o.stdout.trim().is_empty() {
                return fail("stdout must be empty");
            }
        }
        "solves" => {
            if o.code != Some(0) {
                return fail("must solve");
            }
            if common::diag_field(&o.stderr, "current_basis") != Some("pulse") {
                return fail("current_basis=pulse expected");
            }
        }
        "refuse" => {
            let key = if which == "twin" {
                "twin_route"
            } else {
                "route"
            };
            let slug = want[key].as_str().expect("a refuse outcome has a route");
            let sentence = format!(
                "the linear Hallén basis is not implemented for this deck's route ({slug}) yet \
                 (FND-504, FND-505); solve it in the pulse basis"
            );
            if o.code == Some(0) || o.code.is_none() {
                return fail("must be refused with a non-zero exit");
            }
            if !o.stderr.contains(&sentence) {
                return fail(&format!("the refusal naming ({slug}) is missing"));
            }
            if !o.stderr.contains(LINEAR_INFO) {
                return fail("the info: line is missing");
            }
            if !no_record(&o.stdout) {
                return fail("stdout must carry no record");
            }
        }
        other => panic!("{id}: unknown outcome {other}"),
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn every_route_agrees_within_the_table_and_answers_the_basis_flag() {
    let table: toml::Value = toml::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hallen-gate/routes.toml"),
        )
        .expect("routes.toml"),
    )
    .expect("routes.toml is TOML");
    let routes = table["route"].as_array().expect("[[route]]");

    // Completeness first: every case has a `linear` outcome, and a refusal names one
    // of the nine slugs — for its twin too, where it has one. A row without one fails
    // here by name.
    for r in routes {
        let id = r["id"].as_str().expect("id");
        let Some(lin) = r.get("linear") else {
            panic!("{id}: no `linear` key");
        };
        match lin["outcome"].as_str() {
            Some("refuse") => {
                let slug = lin.get("route").and_then(toml::Value::as_str);
                assert!(
                    slug.is_some_and(|s| SLUGS.contains(&s)),
                    "{id}: linear route {slug:?} is not one of {SLUGS:?}"
                );
                if spellings(id).1.is_some() {
                    let t = lin.get("twin_route").and_then(toml::Value::as_str);
                    assert!(
                        t.is_some_and(|s| SLUGS.contains(&s)),
                        "{id}: has a twin spelling and its twin_route {t:?} is not one of {SLUGS:?}"
                    );
                }
            }
            Some("usage") => assert!(lin.get("text").is_some(), "{id}: usage without text"),
            other => panic!("{id}: linear outcome {other:?}"),
        }
    }

    let dir = common::TempDir::new("hallen-routes");
    let hosts = {
        let (h, p) = hosts_dir(&dir);
        (h.to_str().expect("utf-8").to_string(), p)
    };
    let json = ["--exec", "cpu", "--output-format", "json"];
    let r1_out = fnec(&dir, &json, "R1.nec", &r1(), None);
    let z1 = feeds(&r1_out)[0];
    let mut spreads: BTreeMap<String, f64> = BTreeMap::new();
    let mut failures = Vec::new();
    for r in routes {
        let id = r["id"].as_str().expect("id");
        let invs = invocations(id, r, &dir, &hosts);
        let linear = &r["linear"];

        // Run 3: `--hallen-basis linear` on every spelling.
        for inv in &invs {
            let o = inv.run(&dir, Some("linear"));
            if let Err(e) = check_flag_outcome(id, inv.role(), linear, &o) {
                failures.push(format!("linear: {e}"));
            }
        }

        // A flag-only case: `--hallen-basis pulse` has its own outcome; no spread.
        if let Some(pf) = r.get("pulse_flag") {
            for inv in &invs {
                let o = inv.run(&dir, Some("pulse"));
                if let Err(e) = check_flag_outcome(id, inv.role(), pf, &o) {
                    failures.push(format!("pulse: {e}"));
                }
            }
            continue;
        }

        let pulse = &r["pulse"];
        assert_eq!(
            pulse["outcome"].as_str(),
            Some("agree"),
            "{id}: pulse outcome"
        );

        // Run 1: no flag.
        let run1: Vec<Out> = invs
            .iter()
            .map(|inv| {
                let o = inv.run(&dir, None);
                assert_eq!(
                    o.code,
                    Some(0),
                    "{id} ({}) {:?}: exit {:?}\n{}",
                    inv.role(),
                    inv.args,
                    o.code,
                    o.stderr
                );
                o
            })
            .collect();
        for (inv, o) in invs.iter().zip(&run1) {
            // R8's twin is the same route; every other twin has its own diag table.
            let key = if inv.twin && id != "R8" {
                "twin_diag"
            } else {
                "diag"
            };
            check_diag(id, inv.role(), &o.stderr, r.get(key));
            assert_pulse_basis(id, inv.role(), o);
        }

        // Run 2: `--hallen-basis pulse` is run 1, bit for bit.
        for (inv, o1) in invs.iter().zip(&run1) {
            let o2 = inv.run(&dir, Some("pulse"));
            assert_eq!(
                o2.code,
                Some(0),
                "{id} ({}) --hallen-basis pulse: exit {:?}\n{}",
                inv.role(),
                o2.code,
                o2.stderr
            );
            assert_pulse_basis(id, inv.role(), &o2);
            let (a, b) = (numbers(id, o1), numbers(id, &o2));
            let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
            if bits(&a) != bits(&b) {
                failures.push(format!(
                    "{id} ({}): --hallen-basis pulse printed {b:?}, no flag {a:?}",
                    inv.role()
                ));
            }
            assert_eq!(
                stderr_classes(&o1.stderr),
                stderr_classes(&o2.stderr),
                "{id} ({}): the stderr class lists differ",
                inv.role()
            );
        }

        let spread = match id {
            "R1" => {
                println!("R1   Z = {} + j{}", z1.re, z1.im);
                continue;
            }
            "R8" => {
                let (ia, ib) = (centre_current(&run1[0]), centre_current(&run1[1]));
                (ia - ib).norm() / ib.norm()
            }
            "R14" | "R18" => (first_z(id, &run1[0]) - z1).norm(),
            "R17" => {
                let v: serde_json::Value = serde_json::from_str(&run1[0].stdout).expect("json");
                let m = &v["rows"][0]["meshes"][0];
                assert_eq!(m["route"].as_str(), Some("plain"), "R17: {m}");
                assert_eq!(m["factor"].as_u64(), Some(1), "R17: {m}");
                // The text form: every MESH line ends in the basis.
                // The JSON run's arguments less `--output-format json`.
                let args: Vec<&str> = invs[0]
                    .args
                    .iter()
                    .map(String::as_str)
                    .filter(|a| *a != "--output-format" && *a != "json")
                    .collect();
                let text = fnec(&dir, &args, "R17.nec", &invs[0].body, None);
                let mesh: Vec<&str> = text
                    .stdout
                    .lines()
                    .filter(|l| l.starts_with("MESH "))
                    .collect();
                assert!(
                    !mesh.is_empty() && mesh.iter().all(|l| l.ends_with(" BASIS pulse")),
                    "R17: MESH lines must end in ' BASIS pulse':\n{}",
                    text.stdout
                );
                (first_z(id, &run1[0]) - z1).norm()
            }
            _ => {
                let za = feeds(&run1[0]);
                match r.get("ref").and_then(|v| v.as_str()) {
                    Some("R1") => (za[0] - z1).norm(),
                    Some("shunt") => (za[0] - 1.0 / (1.0 / z1 + 0.002)).norm(),
                    Some("twin") => {
                        let zb = feeds(&run1[1]);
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
        "R1", "R10", "R11", "R12", "R13", "R14", "R17", "R18", "R2", "R21", "R22", "R3", "R3c",
        "R4", "R4c", "R5", "R6", "R7", "R8", "R9",
    ];
    let mut got: Vec<&str> = routes
        .iter()
        .map(|r| r["id"].as_str().expect("id"))
        .collect();
    got.sort();
    assert_eq!(got, want, "routes.toml's cases");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
