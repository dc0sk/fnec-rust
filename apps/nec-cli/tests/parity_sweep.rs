// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The parity sweep — the standing check for "a decision keyed on one axis while the run
//! has another" (eight of thirteen findings of the FND-197/198 audit;
//! `docs/dev/parity-sweep-design.md`).
//!
//! Every cell runs the CLI twice where the two runs MUST agree, and compares their whole
//! outcome: exit status, refusal, the run's decision record (the `diag:` line's
//! `route= … nf_exec=` fields), and every printed number. A cell ends `Holds` (both ran
//! and agree), `Refused` (both refused, for the same reason class), or it fails. The
//! outcome of every cell is pinned in `parity_manifest.txt`, together with the cell
//! count per relation, so a new refusal or a shrinking product is a reviewed diff — and
//! the decision values reached in `Holds` cells are pinned too, so coverage is read from
//! what the runs did, not from a list typed here.
//!
//! Bless after a reviewed change: `PARITY_BLESS=1 cargo test -p nec-cli --test parity_sweep`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use nec_solver::{ground_model_from_deck, GroundModel, Segment};

mod common;
#[path = "../../../crates/nec_solver/tests/support/f15_like.rs"]
#[allow(dead_code)]
mod f15_like;

const FREQ_MHZ: f64 = 14.2;

/// Every `key=value` decision reached by a run in a `Holds` cell: coverage read from what
/// the runs did, pinned in the manifest, so a route, drive or load source the sweep stops
/// reaching — or a new one it starts reaching — is a reviewed diff.
static REACHED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Stages a device actually ran, across the sweep (`solve_exec=gpu`, `rp_exec=gpu`).
static DEVICE_STAGES: Mutex<usize> = Mutex::new(0);

fn record_reached(o: &Outcome) {
    let mut r = REACHED.lock().unwrap();
    for (k, v) in &o.decisions {
        r.insert(format!("{k}={v}"));
    }
    let on_device = ["solve_exec", "rp_exec"]
        .iter()
        .filter(|k| o.decisions.get(**k).map(String::as_str) == Some("gpu"))
        .count();
    *DEVICE_STAGES.lock().unwrap() += on_device;
}
/// A passing cell's pinned outcome: `Holds` and the run's decision record. A pair's
/// two runs are compared with each other, so a field both compute wrongly passes
/// that comparison — the MPIE's `gsolver=rcm` did, on every pair (FND-220). Pinned
/// per cell in the blessed manifest, each field has an expectation from outside the
/// product. `solve_exec` and `rp_exec` stay out: they follow the host's GPU, and
/// the manifest must hold on a host without one (`S-exec` pins them its own way).
fn holds(o: &Outcome) -> String {
    let record: Vec<String> = DECISION_KEYS
        .iter()
        .filter(|k| !["solve_exec", "rp_exec"].contains(*k))
        .map(|k| {
            format!(
                "{k}={}",
                o.decisions.get(*k).map(String::as_str).unwrap_or("?")
            )
        })
        .collect();
    format!("Holds[{}]", record.join(" "))
}

const RUN_TIMEOUT: Duration = Duration::from_secs(120);

// ---------------------------------------------------------------------------------
// Running fnec
// ---------------------------------------------------------------------------------

/// One run's outcome, parsed.
#[derive(Debug, Clone)]
struct Outcome {
    ok: bool,
    /// The first `error:` line with digits removed: the reason class of a refusal.
    refusal: Option<String>,
    /// `key=value` from the `diag:` line's decision fields (first frequency point).
    decisions: BTreeMap<String, String>,
    /// Every numeric data section of the report, by name.
    sections: BTreeMap<String, Vec<Vec<f64>>>,
    stderr: String,
    stdout_text: String,
}

const DECISION_KEYS: [&str; 10] = [
    "route",
    "contact",
    "drive",
    "ground",
    "gsolver",
    "loads",
    "solve_exec",
    "rp_exec",
    "nf_exec",
    "current_basis",
];

/// Run fnec with `args` on `deck`, plus an optional `--loads-config` / `--sweep-config`
/// file body. A run that outlives [`RUN_TIMEOUT`] has its state captured, then is killed,
/// and fails the cell by name — never a stalled gate.
fn run(cell: &str, deck: &str, args: &[&str], files: &[(&str, &str)]) -> Outcome {
    // A caveat names the linear basis (FND-504), and the remedy cells run what it names.
    if args.contains(&"linear") {
        let d = nec_parser::parse(deck).expect("parses").deck;
        let segs: Vec<Segment> = nec_solver::build_geometry(&d).expect("geometry");
        let ground: GroundModel = ground_model_from_deck(&d);
        f15_like::assert_not_family_like(&d, &segs, &ground, FREQ_MHZ * 1e6);
    }
    let dir = common::TempDir::new(&format!("parity-{}", cell.replace(['/', ' '], "_")));
    let deck_path = dir.join("d.nec");
    std::fs::write(&deck_path, deck).expect("write deck");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
    cmd.args(args);
    for (flag, body) in files {
        let p = dir.join(format!("{}.toml", flag.trim_start_matches('-')));
        std::fs::write(&p, body).expect("write config");
        cmd.arg(flag).arg(&p);
    }
    cmd.arg(&deck_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn fnec");
    let mut out = child.stdout.take().expect("stdout");
    let mut err = child.stderr.take().expect("stderr");
    let out_t = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let err_t = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });
    let start = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait().expect("wait") {
            break st;
        }
        if start.elapsed() > RUN_TIMEOUT {
            let pid = child.id();
            let state = ["status", "wchan", "stack"]
                .iter()
                .map(|f| {
                    format!(
                        "{f}: {}",
                        std::fs::read_to_string(format!("/proc/{pid}/{f}"))
                            .unwrap_or_else(|e| e.to_string())
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            let _ = child.kill();
            panic!("{cell}: fnec ran past {RUN_TIMEOUT:?}; state before the kill:\n{state}");
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let stdout = out_t.join().expect("stdout reader");
    let stderr = err_t.join().expect("stderr reader");
    drop(dir);
    parse(status.success(), &stdout, &stderr)
}

fn parse(ok: bool, stdout: &str, stderr: &str) -> Outcome {
    let refusal = stderr.lines().find(|l| l.starts_with("error:")).map(|l| {
        l.chars()
            .filter(|c| !c.is_ascii_digit())
            .collect::<String>()
    });
    let mut decisions = BTreeMap::new();
    if let Some(diag) = stderr.lines().find(|l| l.starts_with("diag: mode=")) {
        for tok in diag.split_whitespace() {
            if let Some((k, v)) = tok.split_once('=') {
                if DECISION_KEYS.contains(&k) {
                    decisions.insert(k.to_string(), v.to_string());
                }
            }
        }
    }
    // Report sections: an upper-case name line, then rows; keep the numeric rows.
    let mut sections: BTreeMap<String, Vec<Vec<f64>>> = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in stdout.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.chars().all(|c| c.is_ascii_uppercase() || c == '_') {
            current = Some(t.to_string());
            continue;
        }
        let nums: Vec<f64> = t
            .split_whitespace()
            .filter_map(|x| x.parse().ok())
            .collect();
        let all_numeric = nums.len() == t.split_whitespace().count();
        if let (Some(name), true, false) = (&current, all_numeric, nums.is_empty()) {
            sections.entry(name.clone()).or_default().push(nums);
        } else if let Some(rest) = t.strip_prefix("AVERAGE_POWER_GAIN ") {
            if let Ok(v) = rest.trim().parse::<f64>() {
                sections.insert("AVERAGE_POWER_GAIN".into(), vec![vec![v]]);
            }
        }
    }
    // Rows with a non-numeric token (`N_POINTS <n>`, column headers) are skipped; a
    // different row count still shows as a different number of numeric rows.
    Outcome {
        ok,
        refusal,
        decisions,
        sections,
        stderr: stderr.to_string(),
        stdout_text: stdout.to_string(),
    }
}

// ---------------------------------------------------------------------------------
// Comparing outcomes
// ---------------------------------------------------------------------------------

/// Whether two numbers agree: relative `tol` against the section's largest magnitude
/// (so a near-zero entry is not held to a relative bound it cannot meet), with angles
/// equal modulo 360 and the `-999.99` gain sentinel equal only to itself.
fn close(a: f64, b: f64, scale: f64, tol: f64) -> bool {
    if a == b {
        return true;
    }
    if (a - b).abs() > 300.0 && ((a - b).abs() - 360.0).abs() < 1e-3 {
        return true;
    }
    (a - b).abs() <= tol * scale.max(1e-12)
}

/// Compare two outcomes' numbers; `Err` names the first disagreement.
fn same_numbers(a: &Outcome, b: &Outcome, tol: f64) -> Result<(), String> {
    same_numbers_except(a, b, tol, &[])
}

fn same_numbers_except(a: &Outcome, b: &Outcome, tol: f64, skip: &[&str]) -> Result<(), String> {
    let names_a: BTreeSet<_> = a
        .sections
        .keys()
        .filter(|k| !skip.contains(&k.as_str()))
        .collect();
    let names_b: BTreeSet<_> = b
        .sections
        .keys()
        .filter(|k| !skip.contains(&k.as_str()))
        .collect();
    if names_a != names_b {
        return Err(format!("sections differ: {names_a:?} vs {names_b:?}"));
    }
    for (name, rows_a) in a
        .sections
        .iter()
        .filter(|(k, _)| !skip.contains(&k.as_str()))
    {
        let rows_b = &b.sections[name];
        if name == "RADIATION_PATTERN" {
            same_pattern(rows_a, rows_b, tol).map_err(|e| format!("{name}: {e}"))?;
            continue;
        }
        if rows_a.len() != rows_b.len() {
            return Err(format!("{name}: {} rows vs {}", rows_a.len(), rows_b.len()));
        }
        let scale = rows_a
            .iter()
            .chain(rows_b)
            .flatten()
            .filter(|v| v.abs() < 900.0)
            .fold(0.0_f64, |m, v| m.max(v.abs()));
        for (i, (ra, rb)) in rows_a.iter().zip(rows_b).enumerate() {
            if ra.len() != rb.len() {
                return Err(format!(
                    "{name} row {i}: width {} vs {}",
                    ra.len(),
                    rb.len()
                ));
            }
            for (j, (x, y)) in ra.iter().zip(rb).enumerate() {
                if !close(*x, *y, scale, tol) {
                    return Err(format!("{name} row {i} col {j}: {x} vs {y} (tol {tol})"));
                }
            }
        }
    }
    Ok(())
}

/// Pattern rows `THETA PHI GAIN GAIN_V GAIN_H AXIAL_RATIO`, compared as **power relative
/// to the pattern's peak**: a polarisation component at -160 dB against the -999.99
/// sentinel is the same nothing (f32 on the device, f64 on the CPU, in a null), while a
/// main-lobe error of a few dB — FND-205's 5-15 dB — is a large fraction of the peak and
/// fails. The axial ratio is compared only where both components are within 60 dB of the
/// peak; in a null it is the ratio of two roundings.
fn same_pattern(a: &[Vec<f64>], b: &[Vec<f64>], tol: f64) -> Result<(), String> {
    if a.len() != b.len() {
        return Err(format!("{} rows vs {}", a.len(), b.len()));
    }
    let lin = |db: f64| {
        if db < -900.0 {
            0.0
        } else {
            10f64.powf(db / 10.0)
        }
    };
    let peak = a.iter().chain(b).map(|r| lin(r[2])).fold(0.0_f64, f64::max);
    for (i, (ra, rb)) in a.iter().zip(b).enumerate() {
        if ra[0] != rb[0] || ra[1] != rb[1] {
            return Err(format!(
                "row {i}: direction {:?} vs {:?}",
                &ra[..2],
                &rb[..2]
            ));
        }
        for c in 2..5 {
            let (pa, pb) = (lin(ra[c]), lin(rb[c]));
            if (pa - pb).abs() > tol.max(1e-9) * peak {
                return Err(format!(
                    "row {i} col {c}: {} dB vs {} dB (peak-relative tol {tol})",
                    ra[c], rb[c]
                ));
            }
        }
        let floor = peak * 1e-6; // 60 dB below the peak
        if lin(ra[3]) > floor
            && lin(ra[4]) > floor
            && (ra[5] - rb[5]).abs() > tol.max(1e-9) * ra[5].abs().max(1.0)
        {
            return Err(format!("row {i}: axial ratio {} vs {}", ra[5], rb[5]));
        }
    }
    Ok(())
}

/// The decision record minus the keys a relation legitimately changes.
fn decisions_without(o: &Outcome, keys: &[&str]) -> BTreeMap<String, String> {
    o.decisions
        .iter()
        .filter(|(k, _)| !keys.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// The outcome of a cell that compares two runs which must agree.
fn pair_outcome(
    a: &Outcome,
    b: &Outcome,
    may_differ: &[&str],
    tol: f64,
    refusal_class: impl Fn(&str) -> String,
) -> Result<String, String> {
    pair_outcome_except(a, b, may_differ, tol, &[], refusal_class)
}

fn pair_outcome_except(
    a: &Outcome,
    b: &Outcome,
    may_differ: &[&str],
    tol: f64,
    skip_sections: &[&str],
    refusal_class: impl Fn(&str) -> String,
) -> Result<String, String> {
    match (a.ok, b.ok) {
        (true, true) => {
            let (da, db) = (
                decisions_without(a, may_differ),
                decisions_without(b, may_differ),
            );
            if da != db {
                return Err(format!("decisions differ: {da:?} vs {db:?}"));
            }
            same_numbers_except(a, b, tol, skip_sections)?;
            record_reached(a);
            record_reached(b);
            Ok(holds(a))
        }
        (false, false) => {
            let (ra, rb) = (
                refusal_class(a.refusal.as_deref().unwrap_or("")),
                refusal_class(b.refusal.as_deref().unwrap_or("")),
            );
            if ra.is_empty() || rb.is_empty() {
                return Err(format!(
                    "a refusal without an error line:\n{}\n{}",
                    a.stderr, b.stderr
                ));
            }
            if ra != rb {
                return Err(format!("refused for different reasons: {ra:?} vs {rb:?}"));
            }
            Ok(format!("Refused({ra})"))
        }
        _ => Err(format!(
            "one run refused, the other solved:\n--- a (ok={}):\n{}\n--- b (ok={}):\n{}",
            a.ok, a.stderr, b.ok, b.stderr
        )),
    }
}

/// The refusal text itself is the class, by default.
fn verbatim(r: &str) -> String {
    r.trim().to_string()
}

// ---------------------------------------------------------------------------------
// Decks
// ---------------------------------------------------------------------------------

/// A geometry: GW cards (with `{Z}` for the height offset) and its feed `(tag, seg)`.
#[derive(Clone, Copy)]
struct Geometry {
    name: &'static str,
    wires: &'static str,
    feed: (u32, u32),
    /// A second feed, for the multi-source array.
    feed2: Option<(u32, u32)>,
    /// A segment to carry an off-feed load.
    load: (u32, u32),
    /// Touches z = 0 by construction: only meaningful over PEC, never raised.
    contact: bool,
}

const GEOMETRIES: [Geometry; 9] = [
    Geometry {
        name: "dipole",
        wires: "GW 1 21 0 0 {-5.28} 0 0 {5.28} .001\n",
        feed: (1, 11),
        feed2: None,
        load: (1, 5),
        contact: false,
    },
    Geometry {
        // Tilted and off-centre fed: no symmetry for a sign error to hide behind.
        name: "tilted-offcentre",
        wires: "GW 1 21 -3 1 {-4} 4 -1 {5} .001\n",
        feed: (1, 7),
        feed2: None,
        load: (1, 15),
        contact: false,
    },
    Geometry {
        name: "collinear-split",
        wires: "GW 1 10 0 0 {-5.28} 0 0 {0} .001\nGW 2 11 0 0 {0} 0 0 {5.28} .001\n",
        feed: (1, 10),
        feed2: None,
        load: (2, 6),
        contact: false,
    },
    Geometry {
        name: "inverted-v",
        wires: "GW 1 21 -4 0 {-2} 0 0 {2} .001\nGW 2 21 0 0 {2} 4 0 {-2} .001\n",
        feed: (1, 21),
        feed2: None,
        load: (2, 10),
        contact: false,
    },
    Geometry {
        name: "tee",
        wires: "GW 1 21 0 0 {-4} 0 0 {0} .001\nGW 2 21 -3 0 {0} 0 0 {0} .001\nGW 3 21 0 0 {0} 3 0 {0} .001\n",
        feed: (1, 4),
        feed2: None,
        load: (2, 5),
        contact: false,
    },
    Geometry {
        // 21 per side. Near anti-resonance (X ~ -4.5 kΩ) every code still moves with the
        // mesh: Hallén ↔ MPIE 34 / 17 / 9 / 5 % at 11 / 21 / 41 / 81 a side, and each
        // code's extrapolated limit agrees with the others' within ~3 % — discretisation,
        // pinned at two meshes by `R-converge`.
        name: "square-loop",
        wires: "GW 1 21 0 0 {0} 3 0 {0} .001\nGW 2 21 3 0 {0} 3 0 {3} .001\nGW 3 21 3 0 {3} 0 0 {3} .001\nGW 4 21 0 0 {3} 0 0 {0} .001\n",
        feed: (1, 11),
        feed2: None,
        load: (3, 11),
        contact: false,
    },
    Geometry {
        name: "two-element-array",
        wires: "GW 1 21 0 0 {-5.28} 0 0 {5.28} .001\nGW 2 21 3 1 {-5.28} 3 1 {5.28} .001\n",
        feed: (1, 11),
        feed2: Some((2, 11)),
        load: (2, 4),
        contact: false,
    },
    Geometry {
        name: "monopole",
        wires: "GW 1 20 0 0 0 0 0 5.28 .001\n",
        feed: (1, 1),
        feed2: None,
        load: (1, 10),
        contact: true,
    },
    Geometry {
        // Its horizontal arm needs the image's reversed horizontal current.
        name: "inverted-l",
        wires: "GW 1 10 0 0 0 0 0 3 .001\nGW 2 10 0 0 3 4 1 3 .001\n",
        feed: (1, 1),
        feed2: None,
        load: (2, 5),
        contact: true,
    },
];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Ground {
    Free,
    Pec,
    Finite,
}

const GROUNDS: [Ground; 3] = [Ground::Free, Ground::Pec, Ground::Finite];

impl Ground {
    fn name(self) -> &'static str {
        match self {
            Ground::Free => "free",
            Ground::Pec => "pec",
            Ground::Finite => "gn2",
        }
    }
    fn cards(self) -> &'static str {
        match self {
            Ground::Free => "GE 0\n",
            Ground::Pec => "GE 1\nGN 1\n",
            Ground::Finite => "GE 1\nGN 2 0 0 0 13 0.005\n",
        }
    }
}

/// Which geometries exist over which ground: raised decks over every ground, contact
/// decks over PEC only.
fn placements() -> Vec<(Geometry, Ground)> {
    let mut v = Vec::new();
    for g in GEOMETRIES {
        for gr in GROUNDS {
            if g.contact && gr != Ground::Pec {
                continue;
            }
            v.push((g, gr));
        }
    }
    v
}

/// The GW cards with every `{z}` shifted for the ground: free space as written, a
/// raised deck 8 m up (contact decks are written at z = 0 and never shifted).
fn wires(g: &Geometry, gr: Ground) -> String {
    let dz = if gr == Ground::Free || g.contact {
        0.0
    } else {
        8.0
    };
    let mut out = String::new();
    let mut rest = g.wires;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let j = rest[i..].find('}').expect("closing brace") + i;
        let z: f64 = rest[i + 1..j].parse().expect("z");
        out.push_str(&format!("{}", z + dz));
        rest = &rest[j + 1..];
    }
    out.push_str(rest);
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Drive {
    Voltage,
    PlaneWave,
}

/// A deck: geometry, ground, optional load card, drive, and the outputs every cell reads
/// (a small pattern with the average-power-gain digit, and near E and H fields).
fn deck(g: &Geometry, gr: Ground, ld: &str, drive: Drive) -> String {
    let ex = match drive {
        Drive::Voltage => {
            let mut e = format!("EX 0 {} {} 0 1 0\n", g.feed.0, g.feed.1);
            if let Some((t, s)) = g.feed2 {
                e.push_str(&format!("EX 0 {t} {s} 0 1 0\n"));
            }
            e
        }
        Drive::PlaneWave => "EX 1 1 1 0 60 30 0\n".to_string(),
    };
    let z0 = if gr == Ground::Free || g.contact {
        0.0
    } else {
        8.0
    };
    format!(
        "CE\n{}{}{ld}{ex}FR 0 1 0 0 {FREQ_MHZ} 0\nRP 0 3 2 1001 15 0 45 90\nNE 0 1 1 2 7 2 {} 0 0 3\nNH 0 1 1 2 7 2 {} 0 0 3\nEN\n",
        wires(g, gr),
        gr.cards(),
        z0 + 1.0,
        z0 + 1.0
    )
}

/// The same series R + L load, as an `LD 0` card and as a `--loads-config` entry.
fn load_spellings(tag: u32, seg: u32) -> (String, String) {
    (
        format!("LD 0 {tag} {seg} {seg} 75 1.5e-6 0\n"),
        format!(
            "[[laplace_load]]\ntag = {tag}\nseg_first = {seg}\nnumerator = [75.0, 1.5e-6]\ndenominator = [1.0]\n"
        ),
    )
}

const SOLVERS: [&str; 3] = ["hallen", "sinusoidal", "mpie"];

// ---------------------------------------------------------------------------------
// The sweep
// ---------------------------------------------------------------------------------

/// One cell: its id (relation/geometry/ground/…), and the closure that produces its
/// outcome — `Ok(label)` or `Err(why it failed)`.
/// A deck chosen to draw caveats: its name, the basis its run names, its text, any config files it runs with, and
/// the remedies its caveats must name — from the fixture, never from the output, or a
/// caveat that drops its remedy reads as nothing to check.
type CaveatDeck = (
    &'static str,
    &'static [&'static str],
    String,
    Vec<(&'static str, String)>,
    &'static [&'static str],
);

type Cell = (
    String,
    Box<dyn Fn() -> Result<String, String> + Send + Sync>,
);

fn cells() -> Vec<Cell> {
    let mut v: Vec<Cell> = Vec::new();

    // S-load: the same load as an LD card and from --loads-config. Every solver, every
    // placement, voltage and plane-wave drive. FND-197, FND-209.
    for (g, gr) in placements() {
        for solver in SOLVERS {
            for drive in [Drive::Voltage, Drive::PlaneWave] {
                let id = format!("S-load/{}/{}/{solver}/{drive:?}", g.name, gr.name());
                let (card, toml) = load_spellings(g.load.0, g.load.1);
                let with_card = deck(&g, gr, &card, drive);
                let bare = deck(&g, gr, "", drive);
                let cid = id.clone();
                v.push((
                    id,
                    Box::new(move || {
                        let args = ["--solver", solver, "--exec", "cpu"];
                        let a = run(&format!("{cid}/card"), &with_card, &args, &[]);
                        let b = run(
                            &format!("{cid}/config"),
                            &bare,
                            &args,
                            &[("--loads-config", &toml)],
                        );
                        // Both spellings refused: the class is "loads are refused here",
                        // whatever each message says about its own spelling. `LOADS`
                        // echoes LD cards by contract (cli-guide), so only the card run
                        // has it.
                        pair_outcome_except(&a, &b, &["loads"], 1e-9, &["LOADS"], |r| {
                            if r.contains("LD") || r.contains("oad") {
                                "loads refused".into()
                            } else {
                                verbatim(r)
                            }
                        })
                    }),
                ));
            }
        }
    }

    // S-exec: the device route against the CPU, every placement, on Hallén (the only
    // solver with a device path) — and auto, which may pick either. FND-205, FND-199's
    // local twin. Exact when every stage ran on the CPU; f32 when one ran on the device.
    for (g, gr) in placements() {
        for exec in ["gpu", "hybrid", "auto"] {
            let id = format!("S-exec/{}/{}/{exec}", g.name, gr.name());
            let text = deck(&g, gr, "", Drive::Voltage);
            let cid = id.clone();
            v.push((
                id,
                Box::new(move || {
                    let cpu = run(
                        &format!("{cid}/cpu"),
                        &text,
                        &["--exec", "cpu", "--hallen-basis", "pulse"],
                        &[],
                    );
                    // The device solves the pulse basis only.
                    let mut args = vec!["--hallen-basis", "pulse"];
                    if exec != "auto" {
                        args.extend(["--exec", exec]);
                    }
                    let dev = run(&format!("{cid}/dev"), &text, &args, &[]);
                    let on_device = dev.decisions.get("solve_exec").map(String::as_str)
                        == Some("gpu")
                        || dev.decisions.get("rp_exec").map(String::as_str) == Some("gpu");
                    let tol = if on_device { 2e-3 } else { 1e-12 };
                    pair_outcome(&cpu, &dev, &["solve_exec", "rp_exec"], tol, verbatim)
                }),
            ));
        }
    }

    // S-drive: a current source of the voltage drive's own feed current must price as the
    // voltage source — Z equal, currents equal. Single-feed voltage placements; with and
    // without a load (FND-198 was a loaded T).
    for (g, gr) in placements() {
        if g.feed2.is_some() {
            continue;
        }
        for loaded in [false, true] {
            let id = format!(
                "S-drive/{}/{}/{}",
                g.name,
                gr.name(),
                if loaded { "loaded" } else { "bare" }
            );
            let ld = if loaded {
                load_spellings(g.load.0, g.load.1).0
            } else {
                String::new()
            };
            let volt = deck(&g, gr, &ld, Drive::Voltage);
            let cid = id.clone();
            v.push((
                id,
                Box::new(move || {
                    let a = run(&format!("{cid}/ex0"), &volt, &["--exec", "cpu"], &[]);
                    if !a.ok {
                        return Ok(format!(
                            "Refused({})",
                            verbatim(a.refusal.as_deref().unwrap_or(""))
                        ));
                    }
                    let feed = a
                        .sections
                        .get("FEEDPOINTS")
                        .and_then(|r| r.first())
                        .cloned();
                    let Some(f) = feed else {
                        return Err("no feedpoint row".into());
                    };
                    // TAG SEG V_RE V_IM I_RE I_IM Z_RE Z_IM. The feed current is printed
                    // with six fixed decimals — four significant digits at 1 mA — so i0 is
                    // taken as 1/Z from the impedance (eight), not from I.
                    let (zr, zi) = (f[6], f[7]);
                    let d = zr * zr + zi * zi;
                    let (ire, iim) = (zr / d, -zi / d);
                    let cur = volt.replacen(
                        &format!("EX 0 {} {} 0 1 0", g.feed.0, g.feed.1),
                        &format!("EX 4 {} {} 0 {ire:e} {iim:e}", g.feed.0, g.feed.1),
                        1,
                    );
                    let b = run(&format!("{cid}/ex4"), &cur, &["--exec", "cpu"], &[]);
                    if !b.ok {
                        return Err(format!("EX 0 solved, EX 4 refused: {:?}", b.refusal));
                    }
                    let (za, zb) = (feed_z(&a), feed_z(&b));
                    if (za.0 - zb.0).hypot(za.1 - zb.1) > 1e-6 * za.0.hypot(za.1) {
                        return Err(format!("EX 0 Z {za:?} vs EX 4 Z {zb:?}"));
                    }
                    record_reached(&a);
                    record_reached(&b);
                    let (ca, cb) = (&a.sections["CURRENTS"], &b.sections["CURRENTS"]);
                    for (ra, rb) in ca.iter().zip(cb) {
                        // TAG SEG I_RE I_IM — the complex current, not the printed phase.
                        let (x, y) = ((ra[2], ra[3]), (rb[2], rb[3]));
                        if (x.0 - y.0).hypot(x.1 - y.1) > 1e-6 * (ire.hypot(iim)) {
                            return Err(format!("current {ra:?} vs {rb:?}"));
                        }
                    }
                    Ok(holds(&a))
                }),
            ));
        }
    }

    // S-fr: the deck's own FR against the same frequency from --sweep-config, which
    // replaces it — and the sweep's frequency in place of a different deck FR. Every
    // solver, every placement, unloaded. FND-210.
    for (g, gr) in placements() {
        for solver in SOLVERS {
            let id = format!("S-fr/{}/{}/{solver}", g.name, gr.name());
            let text = deck(&g, gr, "", Drive::Voltage);
            // The same deck asking for another frequency: the sweep file must replace it.
            let other = text.replacen(&format!("FR 0 1 0 0 {FREQ_MHZ} 0"), "FR 0 1 0 0 7.1 0", 1);
            let sweep = format!("[frequency]\npoints_mhz = [{FREQ_MHZ}]\n");
            let cid = id.clone();
            v.push((
                id,
                Box::new(move || {
                    let args = ["--solver", solver, "--exec", "cpu"];
                    let a = run(&format!("{cid}/fr"), &text, &args, &[]);
                    let b = run(
                        &format!("{cid}/sweep"),
                        &other,
                        &args,
                        &[("--sweep-config", &sweep)],
                    );
                    pair_outcome(&a, &b, &[], 1e-9, verbatim)
                }),
            ));
        }
    }

    // ---- Stage 2 -------------------------------------------------------------

    // S-worker: the distributed path's own solve (`fnec worker --stdio`, what a
    // `--hosts` controller sends) against the local CLI, bare and with an LD load, on
    // the CPU and on the device. FND-199 was the worker's device fallback alone. Where
    // the worker's protocol cannot carry what the local run solves, the refusal is
    // pinned as `WorkerRefused(...)` — a reviewed limit, never a silent skip. The CPU
    // cells run both bases: `hallen-linear` is a controller's default task, against a
    // local run that names no basis.
    const PULSE: &[&str] = &["--hallen-basis", "pulse"];
    const RCM: &[&str] = &["--ground-solver", "rcm"];
    for (g, gr) in placements() {
        for (exec, task_basis, named, col) in [
            ("cpu", "hallen", PULSE, "cpu"),
            ("cpu", "hallen-linear", &[], "cpu-default"),
            ("gpu", "hallen", PULSE, "gpu"),
        ] {
            for loaded in [false, true] {
                let id = format!(
                    "S-worker/{}/{}/{col}/{}",
                    g.name,
                    gr.name(),
                    if loaded { "loaded" } else { "bare" }
                );
                let ld = if loaded {
                    load_spellings(g.load.0, g.load.1).0
                } else {
                    String::new()
                };
                let text = deck(&g, gr, &ld, Drive::Voltage);
                let cid = id.clone();
                v.push((
                    id,
                    Box::new(move || {
                        let args = [&["--exec", exec], named].concat();
                        let local = run(&format!("{cid}/local"), &text, &args, &[]);
                        let remote = worker(&text, exec, task_basis);
                        match (local.ok, remote) {
                            (true, Ok((re, im, used))) => {
                                let z = feed_z(&local);
                                let dev = used == "gpu"
                                    || local.decisions.get("solve_exec").map(String::as_str)
                                        == Some("gpu");
                                // The CLI prints six decimals; the worker sends full precision.
                                let tol = if dev { 2e-3 } else { 1e-7 };
                                if (z.0 - re).hypot(z.1 - im) > tol * z.0.hypot(z.1) {
                                    return Err(format!(
                                        "local Z {z:?} vs worker {re} + j{im} (exec_used {used})"
                                    ));
                                }
                                record_reached(&local);
                                Ok(holds(&local))
                            }
                            (true, Err(why)) => Ok(format!(
                                "WorkerRefused({})",
                                why.chars()
                                    .filter(|c| !c.is_ascii_digit())
                                    .take(90)
                                    .collect::<String>()
                            )),
                            (false, Err(_)) => Ok(format!(
                                "Refused({})",
                                verbatim(local.refusal.as_deref().unwrap_or(""))
                            )),
                            (false, Ok(z)) => Err(format!(
                                "the local CLI refused what the worker solved ({z:?}): {:?}",
                                local.refusal
                            )),
                        }
                    }),
                ));
            }
        }
    }

    // S-load-invalid: a load the geometry cannot take, spelled both ways, is refused
    // both ways, for the same reason. FND-204 (no segment), FND-207's twin (a range
    // written backwards).
    for g in GEOMETRIES.iter().filter(|g| !g.contact) {
        for (what, card, toml) in [
            (
                "no-segment",
                "LD 0 9 3 3 75 1.5e-6 0\n".to_string(),
                "[[laplace_load]]\ntag = 9\nseg_first = 3\nnumerator = [75.0, 1.5e-6]\ndenominator = [1.0]\n".to_string(),
            ),
            (
                "reversed-range",
                format!("LD 0 {} 8 3 75 1.5e-6 0\n", g.load.0),
                format!("[[laplace_load]]\ntag = {}\nseg_first = 8\nseg_last = 3\nnumerator = [75.0, 1.5e-6]\ndenominator = [1.0]\n", g.load.0),
            ),
        ] {
            let id = format!("S-load-invalid/{}/{what}", g.name);
            let with_card = deck(g, Ground::Free, &card, Drive::Voltage);
            let bare = deck(g, Ground::Free, "", Drive::Voltage);
            let cid = id.clone();
            v.push((
                id,
                Box::new(move || {
                    let args = ["--exec", "cpu"];
                    let a = run(&format!("{cid}/card"), &with_card, &args, &[]);
                    let b = run(&format!("{cid}/config"), &bare, &args, &[("--loads-config", &toml)]);
                    // Both checks share one range rule since FND-282 and name a
                    // backwards range as nec2c's DATA FAULT; the prefixes (the card,
                    // the loads-file entry) differ — one refusal class.
                    pair_outcome_except(&a, &b, &["loads"], 1e-9, &["LOADS"], |r| {
                        if r.contains("no segment") || r.contains("is after segment") {
                            "the load cannot be applied".into()
                        } else {
                            verbatim(r)
                        }
                    })
                }),
            ));
        }
    }

    // R-network: a pure shunt admittance at the feed (an NT to a distant, otherwise
    // unconnected stub, with only Y11) leaves the antenna's currents alone, so the
    // input impedance is exactly the antenna's in parallel with it. FND-208's shape.
    for (g, gr) in placements() {
        if g.feed2.is_some() || g.contact {
            continue;
        }
        let id = format!("R-network/{}/{}", g.name, gr.name());
        let z0 = if gr == Ground::Free { 0.0 } else { 8.0 };
        let stub = format!("GW 9 3 40 40 {} 41 40 {} .001\n", z0, z0);
        let bare = deck(&g, gr, "", Drive::Voltage).replacen("GE ", &format!("{stub}GE "), 1);
        let with_nt = bare.replacen(
            "EX ",
            &format!("NT {} {} 9 2 0 -0.01 0 0 0 0\nEX ", g.feed.0, g.feed.1),
            1,
        );
        let cid = id.clone();
        v.push((
            id,
            Box::new(move || {
                let a = run(&format!("{cid}/bare"), &bare, &["--exec", "cpu"], &[]);
                let b = run(&format!("{cid}/nt"), &with_nt, &["--exec", "cpu"], &[]);
                match (a.ok, b.ok) {
                    (true, true) => {
                        let (za, zb) = (feed_z(&a), feed_z(&b));
                        // Z_in = 1 / (1/Z_ant + Y), Y = -j0.01 S
                        let d = za.0 * za.0 + za.1 * za.1;
                        let (yr, yi) = (za.0 / d, -za.1 / d - 0.01);
                        let dy = yr * yr + yi * yi;
                        let want = (yr / dy, -yi / dy);
                        if (want.0 - zb.0).hypot(want.1 - zb.1) > 1e-6 * want.0.hypot(want.1) {
                            return Err(format!("Z with the shunt {zb:?}, Z_ant ∥ shunt {want:?}"));
                        }
                        record_reached(&b);
                        Ok(holds(&b))
                    }
                    (true, false) => Ok(format!(
                        "Refused({})",
                        verbatim(b.refusal.as_deref().unwrap_or(""))
                    )),
                    _ => Err(format!("the bare deck failed:\n{}", a.stderr)),
                }
            }),
        ));
    }

    // R-remedy: a remedy a caveat names (`--solver mpie`, `--ground-solver
    // sommerfeld`, …) must be one the run can take — rerunning with it is not refused.
    // FND-209: the negative-resistance caveat sent a --loads-config run to an MPIE that
    // refuses it. Decks chosen to draw caveats: a hook (a wire turned through a
    // one-segment run, which the solve splits and the pulse basis can get far wrong), a
    // small stub whose such run is too short to split, so Hallén leaves its bends
    // unmodelled (the hook itself until FND-504), a low dipole over finite
    // ground, a loaded loop, the same with a load from a file. The hook's one-segment
    // run sits between two bends: a free-end one-segment arm is refined into thirds
    // (FND-227). It was a T with a one-segment arm, for the topology caveat, until
    // FND-251 made Hallén refuse that; `junction_feedpoint.rs` runs the refusal's remedy.
    let caveat_decks: Vec<CaveatDeck> = vec![
        (
            "hook-one-segment-run",
            PULSE,
            "CE\nGW 1 21 0 0 0 0 0 5 .001\nGW 2 1 0 0 5 0.5 0 5 .001\nGW 3 5 0.5 0 5 0.5 0 5.5 .001\nGE 0\nEX 0 1 5 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n".into(),
            vec![],
            &["--hallen-basis linear"],
        ),
        (
            "unsplit-one-segment-run",
            PULSE,
            format!("CE\nGW 1 21 0 0 0 0 0 5 .001\n{}GE 0\nEX 0 1 5 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n", common::STUB_JOG),
            vec![],
            &["--solver mpie"],
        ),
        (
            "low-dipole-gn2",
            RCM,
            "CE\nGW 1 21 -5.28 0 0.6 5.28 0 0.6 .001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n".into(),
            vec![],
            // Both put the surface wave into the solve (FND-526).
            &["--ground-solver sommerfeld", "--solver mpie"],
        ),
        // The same dipole, too low for its segments: solved without the surface wave, and the
        // way out is more of them, or the solver that takes this mesh.
        (
            "coarse-low-dipole-gn2-default",
            &[],
            "CE\nGW 1 21 -5.28 0 0.05 5.28 0 0.05 .001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n".into(),
            vec![],
            &["--solver mpie"],
        ),
        // Two decks the correction after the solve declines (FND-217) and the solve with
        // the surface wave takes (FND-526): a bent wire and a straight wire fed twice.
        (
            "low-inverted-v-gn2",
            RCM,
            "CE\nGW 1 11 0 0 1.6 -3.7 0 0.6 .001\nGW 2 11 0 0 1.6 3.7 0 0.6 .001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 1 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n".into(),
            vec![],
            &["--ground-solver sommerfeld", "--solver mpie"],
        ),
        (
            "low-two-fed-gn2",
            RCM,
            "CE\nGW 1 41 -10 0 0.6 10 0 0.6 .001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 11 0 1 0\nEX 0 1 31 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n".into(),
            vec![],
            // The MPIE is not measured with several feeds.
            &["--ground-solver sommerfeld"],
        ),
        (
            "negative-load-config",
            &[],
            "CE\nGW 1 21 0 0 -5.28 0 0 5.28 .001\nGE 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n".into(),
            vec![("--loads-config", "[[laplace_load]]\ntag = 1\nseg_first = 11\nnumerator = [-200.0]\ndenominator = [1.0]\n".into())],
            // The negative-resistance caveat says to check the loads: no flag cures it.
            &[],
        ),
        // The stub with a load from a file: the bent-conductor caveat names the MPIE,
        // which takes --loads-config as it takes LD (it refused it until PH10-CHK-004,
        // and the topology caveat was withheld then: FND-222). It was the T above with
        // the load, until FND-251.
        (
            "unsplit-loads-config",
            PULSE,
            format!("CE\nGW 1 21 0 0 0 0 0 5 .001\n{}GE 0\nEX 0 1 5 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n", common::STUB_JOG),
            vec![("--loads-config", "[[laplace_load]]\ntag = 1\nseg_first = 15\nnumerator = [50.0]\ndenominator = [1.0]\n".into())],
            &["--solver mpie"],
        ),
        (
            "negative-load-card",
            &[],
            "CE\nGW 1 21 0 0 -5.28 0 0 5.28 .001\nGE 0\nLD 4 1 11 11 -200 0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n".into(),
            vec![],
            &[],
        ),
        // The two one-segment runs in the default basis: the hook is solved with nothing to
        // say, and the stub is refused by a sentence whose remedy must work.
        (
            "hook-one-segment-run-default",
            &[],
            "CE\nGW 1 21 0 0 0 0 0 5 .001\nGW 2 1 0 0 5 0.5 0 5 .001\nGW 3 5 0.5 0 5 0.5 0 5.5 .001\nGE 0\nEX 0 1 5 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n".into(),
            vec![],
            &[],
        ),
        (
            "unsplit-one-segment-run-default",
            &[],
            format!("CE\nGW 1 21 0 0 0 0 0 5 .001\n{}GE 0\nEX 0 1 5 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n", common::STUB_JOG),
            vec![],
            &["--hallen-basis pulse"],
        ),
    ];
    let path_decks = caveat_decks.clone();
    for (name, basis, text, files, expected) in caveat_decks {
        let id = format!("R-remedy/{name}");
        let cid = id.clone();
        v.push((
            id,
            Box::new(move || {
                let f: Vec<(&str, &str)> = files.iter().map(|(a, b)| (*a, b.as_str())).collect();
                let base = [&["--exec", "cpu"], basis].concat();
                let first = run(&format!("{cid}/first"), &text, &base, &f);
                let named = remedies(&first.stderr);
                if !first.ok && named.is_empty() {
                    return Err(format!("the caveat deck itself failed:\n{}", first.stderr));
                }
                let said: Vec<String> = named.iter().map(|r| r.join(" ")).collect();
                if said != expected {
                    return Err(format!(
                        "the caveats named {said:?}; this deck's caveats must name {expected:?}"
                    ));
                }
                for r in &named {
                    // No caveat names an executor; if one does, it takes the CPU's place.
                    let kept: &[&str] = if r[0] == "--exec" { basis } else { &base };
                    let args = with_remedy(kept, r);
                    let again = run(&format!("{cid}/{}", r.join("-")), &text, &args, &f);
                    if !again.ok {
                        return Err(format!(
                            "a caveat named `{}`, and that run was refused: {:?}",
                            r.join(" "),
                            again.refusal
                        ));
                    }
                    // A declined correction is not a cure. This catches the solve and
                    // the caveat disagreeing about where it applies; a predicate that
                    // over-claims is caught above, by the fixture's expected list.
                    let gsolver = again.decisions.get("gsolver").map(String::as_str);
                    if r[0] == "--ground-solver" && gsolver != Some("sommerfeld-applied") {
                        return Err(format!(
                            "a caveat named `{}`, and the rerun reported gsolver={gsolver:?}",
                            r.join(" ")
                        ));
                    }
                }
                Ok(format!(
                    "{}[{}]",
                    if first.ok { "Holds" } else { "RefusedNaming" },
                    named
                        .iter()
                        .map(|r| r.join(" "))
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            }),
        ));
    }

    // R-remedy on every path that prints caveats (FND-209, 217, 218, 221 — one class,
    // four instances, each on a different path). A remedy is run as its own words say:
    // "re-run with `--flag v`" is this path with the flag added, which must not be
    // refused; "`fnec --flag v`" is the main command, which must not be refused either.
    // `--hosts` refuses and warns before it dials, so an unreachable host suffices: a
    // run whose only error is the empty pool passed every check of its flags. What
    // each path names is pinned per cell in the manifest.
    const UNREACHABLE: &str = "[[worker]]\nhostname = \"203.0.113.1\"\n";
    let sweep_cfg = format!("[frequency]\npoints_mhz = [{FREQ_MHZ}]\n");
    for (name, basis, text, files, _) in path_decks {
        for path in ["sweep-config", "hosts"] {
            let id = format!("R-remedy/{path}/{name}");
            let (cid, text, sweep_cfg) = (id.clone(), text.clone(), sweep_cfg.clone());
            let files = files.clone();
            v.push((
                id,
                Box::new(move || {
                    let mut f: Vec<(&str, &str)> =
                        files.iter().map(|(a, b)| (*a, b.as_str())).collect();
                    let mut base: Vec<&str> = if path == "hosts" {
                        f.push(("--hosts", UNREACHABLE));
                        vec![]
                    } else {
                        f.push(("--sweep-config", &sweep_cfg));
                        vec!["--exec", "cpu"]
                    };
                    base.extend(basis);
                    let first = run(&format!("{cid}/first"), &text, &base, &f);
                    if let Err(why) = reached(&first, path) {
                        return Ok(format!("Refused({})", verbatim(&why)));
                    }
                    let named = scoped_remedies(&first.stderr);
                    for (main_command, r) in &named {
                        let again = if *main_command {
                            let mut args: Vec<&str> = r.iter().map(String::as_str).collect();
                            args.extend(["--exec", "cpu"]);
                            let main_files: Vec<(&str, &str)> =
                                files.iter().map(|(a, b)| (*a, b.as_str())).collect();
                            let o = run(
                                &format!("{cid}/main-{}", r.join("-")),
                                &text,
                                &args,
                                &main_files,
                            );
                            if o.ok {
                                Ok(())
                            } else {
                                Err(o.refusal.unwrap_or_default())
                            }
                        } else {
                            let args = with_remedy(&base, r);
                            let o = run(&format!("{cid}/{}", r.join("-")), &text, &args, &f);
                            reached(&o, path)
                        };
                        if let Err(why) = again {
                            return Err(format!(
                                "on {path}, a caveat named `{}`{}, and that run was refused: {why}",
                                r.join(" "),
                                if *main_command {
                                    " (as `fnec ...`)"
                                } else {
                                    ""
                                }
                            ));
                        }
                    }
                    Ok(format!("Holds[{}]", describe_remedies(&named)))
                }),
            ));
        }
    }
    // `sweep --resonance` takes a template; the decks that earn a remedy there. The
    // hook's one-segment run sits between two bends: a free-end one-segment arm is
    // refined into thirds (FND-227). (A T with a one-segment arm until FND-251.)
    for (name, template) in [
        (
            "hook-one-segment-run",
            "GW 1 51 0 0 -$HALF_LEN 0 0 $HALF_LEN 0.001\nGW 2 1 0 0 $HALF_LEN -0.5 0 $HALF_LEN 0.001\nGW 3 5 -0.5 0 $HALF_LEN -0.5 0.5 $HALF_LEN 0.001\nGE\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n".to_string(),
        ),
        (
            "unsplit-one-segment-run",
            format!("GW 1 51 0 0 -$HALF_LEN 0 0 $HALF_LEN 0.001\n{}GE\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n", common::STUB_JOG),
        ),
        (
            "low-dipole-gn2",
            "GW 1 21 -$HALF_LEN 0 0.6 $HALF_LEN 0 0.6 .001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n".to_string(),
        ),
        (
            "coarse-low-dipole-gn2",
            "GW 1 21 -$HALF_LEN 0 0.05 $HALF_LEN 0 0.05 .001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n".to_string(),
        ),
    ] {
        let id = format!("R-remedy/resonance/{name}");
        let cid = id.clone();
        let toml = format!(
            "[search]\nvar = \"HALF_LEN\"\nlo = 4.5\nhi = 6.0\ntarget_reactance_ohm = 0.0\ntolerance_ohm = 0.5\nmax_iter = 50\n\n[deck]\ntemplate = \"\"\"\n{template}\"\"\"\n"
        );
        v.push((
            id,
            Box::new(move || {
                let first = run(&format!("{cid}/first"), &toml, &["sweep", "--resonance"], &[]);
                let named = scoped_remedies(&first.stderr);
                // The deck the search found, for a remedy that names the main command.
                let value = first
                    .stdout_text
                    .lines()
                    .find_map(|l| l.strip_prefix("CONVERGED_VALUE "))
                    .unwrap_or("5.0")
                    .trim()
                    .to_string();
                let found = format!("CE\n{}", template.replace("$HALF_LEN", &value));
                for (main_command, r) in &named {
                    let o = if *main_command {
                        let mut args: Vec<&str> = r.iter().map(String::as_str).collect();
                        args.extend(["--exec", "cpu"]);
                        run(&format!("{cid}/main-{}", r.join("-")), &found, &args, &[])
                    } else {
                        let mut args = vec!["sweep", "--resonance"];
                        args.extend(r.iter().map(String::as_str));
                        run(&format!("{cid}/{}", r.join("-")), &toml, &args, &[])
                    };
                    if !o.ok {
                        return Err(format!(
                            "sweep --resonance named `{}`{}, and that run was refused: {:?}",
                            r.join(" "),
                            if *main_command { " (as `fnec ...`)" } else { "" },
                            o.refusal
                        ));
                    }
                }
                Ok(format!(
                    "{}[{}]",
                    if first.ok { "Holds" } else { "RefusedNaming" },
                    describe_remedies(&named)
                ))
            }),
        ));
    }

    // S-point: one point of a frequency sweep against that frequency solved alone —
    // every output and the decision record. Every solver and placement, voltage drive.
    for (g, gr) in placements() {
        for solver in SOLVERS {
            // The MPIE over ground costs 7-10 s a run in a debug build, and three
            // frequencies here; S-fr already compares its ground solves. Free space only.
            if solver == "mpie" && gr != Ground::Free {
                continue;
            }
            let id = format!("S-point/{}/{}/{solver}", g.name, gr.name());
            let single = deck(&g, gr, "", Drive::Voltage);
            let swept = single.replacen(
                &format!("FR 0 1 0 0 {FREQ_MHZ} 0"),
                &format!("FR 0 3 0 0 {} 0.2", FREQ_MHZ - 0.2),
                1,
            );
            let cid = id.clone();
            v.push((
                id,
                Box::new(move || {
                    let args = ["--solver", solver, "--exec", "cpu"];
                    let a = run_raw(&format!("{cid}/single"), &single, &args, &[]);
                    let b = run_raw(&format!("{cid}/sweep"), &swept, &args, &[]);
                    let (pa, pb) = (point(&a, FREQ_MHZ), point(&b, FREQ_MHZ));
                    pair_outcome(&pa, &pb, &[], 1e-9, verbatim)
                }),
            ));
        }
    }

    // ---- Stage 3 -------------------------------------------------------------

    // R-reference and R-solver: what no spelling pair can see, because both spellings
    // are wrong identically (FND-202, the MPIE driving one of two sources; FND-203,
    // sinusoidal answering a bent deck on the wrong basis). Each cell pins its measured
    // difference — to nec2c (R-reference, Hallén) or to Hallén (R-solver, the MPIE and
    // sinusoidal) — rounded to 1 %, so any change in a solver's answer is a reviewed
    // manifest diff; and fails outright past REF_CAP (FND-202 was 70 %, FND-203 two- to
    // threefold). R-reference reads nec2c at PLACEMENT_REF_MESH times the deck's mesh. It
    // read the deck's own mesh until the default became the linear basis (FND-504): near
    // anti-resonance nec2c itself is still 10 % (the loop) and 5 % (the T) from that value
    // on the deck's mesh, so a same-mesh gap measured nec2c's error, not fnec's.
    const REF_CAP: f64 = 0.25;
    let goldens = nec2c_goldens();
    for (g, gr) in placements() {
        let key = format!("{}/{}", g.name, gr.name());
        let Some(&golden) = goldens.get(&format!("{key}@{PLACEMENT_REF_MESH}x")) else {
            let id = format!("R-reference/{key}");
            v.push((
                id,
                Box::new(move || Err(format!("no nec2c golden for {key}: capture it"))),
            ));
            continue;
        };
        let text = deck(&g, gr, "", Drive::Voltage);
        let id = format!("R-reference/{key}");
        let (cid, t) = (id.clone(), text.clone());
        v.push((
            id,
            Box::new(move || {
                let a = run(&format!("{cid}/hallen"), &t, &["--exec", "cpu"], &[]);
                if !a.ok {
                    return Err(format!(
                        "Hallén refused a deck nec2c solves: {:?}",
                        a.refusal
                    ));
                }
                let z = feed_z(&a);
                let rel = (z.0 - golden.0).hypot(z.1 - golden.1) / golden.0.hypot(golden.1);
                if rel > REF_CAP {
                    return Err(format!(
                        "Hallén {z:?} vs nec2c {golden:?}: {:.1} %",
                        100.0 * rel
                    ));
                }
                record_reached(&a);
                Ok(format!("Holds(dZ {:.0} %)", 100.0 * rel))
            }),
        ));
        for solver in ["mpie", "sinusoidal"] {
            // The MPIE over finite ground costs ~10 s a run here; S-fr compares those.
            if solver == "mpie" && gr == Ground::Finite {
                continue;
            }
            let id = format!("R-solver/{key}/{solver}");
            let (cid, t) = (id.clone(), text.clone());
            v.push((
                id,
                Box::new(move || {
                    let h = run(&format!("{cid}/hallen"), &t, &["--exec", "cpu"], &[]);
                    let o = run(
                        &format!("{cid}/{solver}"),
                        &t,
                        &["--solver", solver, "--exec", "cpu"],
                        &[],
                    );
                    if !o.ok {
                        return Ok(format!(
                            "Refused({})",
                            verbatim(o.refusal.as_deref().unwrap_or(""))
                        ));
                    }
                    if !h.ok {
                        return Err(format!(
                            "{solver} solved what Hallén refused: {:?}",
                            h.refusal
                        ));
                    }
                    // Every feed: FND-202 was the second port.
                    let (fh, fo) = (&h.sections["FEEDPOINTS"], &o.sections["FEEDPOINTS"]);
                    if fh.len() != fo.len() {
                        return Err(format!("{} feeds vs {}", fh.len(), fo.len()));
                    }
                    let mut worst = 0.0_f64;
                    for (rh, ro) in fh.iter().zip(fo) {
                        let rel = (rh[6] - ro[6]).hypot(rh[7] - ro[7]) / rh[6].hypot(rh[7]);
                        worst = worst.max(rel);
                    }
                    if worst > REF_CAP {
                        return Err(format!(
                            "{solver} vs Hallén: {:.1} % at a feed",
                            100.0 * worst
                        ));
                    }
                    record_reached(&o);
                    Ok(format!("Holds(dZ {:.0} %)", 100.0 * worst))
                }),
            ));
        }
    }

    // R-converge: a solver-vs-solver gap is discretisation only if it shrinks with the
    // mesh. The loop's MPIE ↔ Hallén gap, at 21 and at 41 a side; both pinned.
    {
        let lp = |n: u32| {
            format!(
                "CE\nGW 1 {n} 0 0 0 3 0 0 .001\nGW 2 {n} 3 0 0 3 0 3 .001\nGW 3 {n} 3 0 3 0 0 3 .001\nGW 4 {n} 0 0 3 0 0 0 .001\nGE 0\nEX 0 1 {} 0 1 0\nFR 0 1 0 0 {FREQ_MHZ} 0\nEN\n",
                n.div_ceil(2)
            )
        };
        let id = "R-converge/square-loop/free/mpie".to_string();
        let cid = id.clone();
        v.push((
            id,
            Box::new(move || {
                let mut gaps = Vec::new();
                for n in [21, 41] {
                    let t = lp(n);
                    let h = run(&format!("{cid}/{n}/hallen"), &t, &["--exec", "cpu"], &[]);
                    let m = run(
                        &format!("{cid}/{n}/mpie"),
                        &t,
                        &["--solver", "mpie", "--exec", "cpu"],
                        &[],
                    );
                    if !h.ok || !m.ok {
                        return Err(format!("{n} a side: {:?} / {:?}", h.refusal, m.refusal));
                    }
                    let (zh, zm) = (feed_z(&h), feed_z(&m));
                    gaps.push((zh.0 - zm.0).hypot(zh.1 - zm.1) / zh.0.hypot(zh.1));
                }
                if gaps[1] >= gaps[0] {
                    return Err(format!(
                        "the gap does not shrink with the mesh: {:.1} % at 21, {:.1} % at 41",
                        100.0 * gaps[0],
                        100.0 * gaps[1]
                    ));
                }
                Ok(format!(
                    "Shrinks(dZ {:.0} % -> {:.0} %)",
                    100.0 * gaps[0],
                    100.0 * gaps[1]
                ))
            }),
        ));
    }

    // R-lowground: the near-ground regime against nec2c GN 2, at two meshes. The MPIE
    // fills the exact Sommerfeld kernels; Hallén with `--ground-solver sommerfeld`
    // has the surface wave in the solve (FND-526). Each gap must shrink with the mesh — one
    // mesh pins nothing about convergence — unless the second is under 0.25 %, what nec2c has
    // left to go (the linear basis is settled to 0.03 % at 21 segments since FND-588), and stay under its
    // cap; both are pinned to 1 %. Measured 2026-10-06: MPIE 0.7-1.3 % at 21, 0.3-0.6 % at
    // 41. The inverted-V gates against converged nec2c
    // (`CONVERGED_LOW_REFS`): Hallén 0.06 and 0.08 %, MPIE 3.7 -> 2.0 % (FND-270). This is why the DCIM port (BL-IMPR-015) was not
    // built: it was 7 % from the exact kernel the MPIE already uses.
    for (stem, cap) in [
        ("mpie", 0.03),
        ("hallen-sommerfeld", 0.01),
        ("pulse-sommerfeld", 0.12),
    ] {
        let lows = low_ground_decks();
        let names: Vec<String> = lows
            .iter()
            .filter(|(_, _, n)| *n == 21)
            .map(|(id, _, _)| id.trim_end_matches("/21").to_string())
            .collect();
        for name in names {
            let pair: Vec<(String, String)> = lows
                .iter()
                .filter(|(id, _, _)| id.starts_with(&format!("{name}/")))
                .map(|(id, t, _)| (id.clone(), t.clone()))
                .collect();
            let refs: Vec<Option<(f64, f64)>> = pair
                .iter()
                .map(|(id, _)| goldens.get(&low_golden_key(id)).copied())
                .collect();
            let id = format!("R-lowground/{}/{stem}", name.trim_start_matches("low/"));
            let cid = id.clone();
            v.push((
                id,
                Box::new(move || {
                    let args: &[&str] = if stem == "mpie" {
                        &["--solver", "mpie", "--exec", "cpu"]
                    } else if stem == "pulse-sommerfeld" {
                        &[
                            "--ground-solver",
                            "sommerfeld",
                            "--hallen-basis",
                            "pulse",
                            "--exec",
                            "cpu",
                        ]
                    } else {
                        &["--ground-solver", "sommerfeld", "--exec", "cpu"]
                    };
                    let mut gaps = Vec::new();
                    let mut gsolver = String::new();
                    for ((pid, text), golden) in pair.iter().zip(&refs) {
                        let Some(golden) = golden else {
                            return Err(format!(
                                "no nec2c golden {} for {pid}: capture it",
                                low_golden_key(pid)
                            ));
                        };
                        let o = run(&format!("{cid}/{pid}"), text, args, &[]);
                        if !o.ok {
                            return Err(format!("{pid} refused: {:?}", o.refusal));
                        }
                        gsolver = o.decisions.get("gsolver").cloned().unwrap_or_default();
                        let z = feed_z(&o);
                        gaps.push(
                            (z.0 - golden.0).hypot(z.1 - golden.1) / golden.0.hypot(golden.1),
                        );
                    }
                    let [coarse, fine] = gaps[..] else {
                        return Err(format!("expected two meshes, got {}", gaps.len()));
                    };
                    if fine >= coarse && fine > 0.0025 {
                        return Err(format!(
                            "the gap to nec2c does not shrink with the mesh: {:.2} % -> {:.2} %",
                            100.0 * coarse,
                            100.0 * fine
                        ));
                    }
                    if fine > cap {
                        return Err(format!(
                            "{:.2} % from nec2c at the finer mesh, cap {:.0} %",
                            100.0 * fine,
                            100.0 * cap
                        ));
                    }
                    Ok(format!(
                        "Shrinks(dZ {:.0} % -> {:.0} %, gsolver={gsolver})",
                        100.0 * coarse,
                        100.0 * fine
                    ))
                }),
            ));
        }
    }

    // R-image: a deck touching PEC against its explicit free-space double — the wires
    // mirrored in z = 0 with the horizontal current reversed, i.e. the same wires written
    // downward from the plane, fed antiphase where the image of a horizontal source would
    // be. Z halves, currents of the upper half equal, near fields above the plane equal.
    // FND-201.
    for g in GEOMETRIES.iter().filter(|g| g.contact) {
        let id = format!("R-image/{}", g.name);
        let g = *g;
        v.push((
            id.clone(),
            Box::new(move || {
                let pec = deck(&g, Ground::Pec, "", Drive::Voltage);
                let a = run(&format!("{id}/pec"), &pec, &["--exec", "cpu"], &[]);
                // The double: original wires, plus mirrored copies with tags +10; the base
                // segment and its image form one fed gap, driven across both halves.
                let mut double = String::from("CE\n");
                double.push_str(g.wires);
                for line in g.wires.lines() {
                    let f: Vec<&str> = line.split_whitespace().collect();
                    let n = |i: usize| -> f64 { f[i].parse().unwrap() };
                    double.push_str(&format!(
                        "GW {} {} {} {} {} {} {} {} {}\n",
                        n(1) as u32 + 10,
                        f[2],
                        n(3),
                        n(4),
                        -n(5),
                        n(6),
                        n(7),
                        -n(8),
                        f[9]
                    ));
                }
                double.push_str(&format!(
                    "GE 0\nEX 0 {} {} 0 1 0\nEX 0 {} {} 0 -1 0\nFR 0 1 0 0 {FREQ_MHZ} 0\nNE 0 1 1 2 7 2 1 0 0 3\nNH 0 1 1 2 7 2 1 0 0 3\nEN\n",
                    g.feed.0,
                    g.feed.1,
                    g.feed.0 + 10,
                    g.feed.1
                ));
                let b = run(&format!("{id}/double"), &double, &["--exec", "cpu"], &[]);
                if !(a.ok && b.ok) {
                    return Err(format!("pec ok={} double ok={}:\n{}\n{}", a.ok, b.ok, a.stderr, b.stderr));
                }
                // The image wire is written from the plane DOWN, so its current reads with
                // the opposite sign along its own direction; its EX is -1 for that reason.
                for name in ["NEAR_FIELD", "NEAR_H_FIELD"] {
                    let x = Outcome {
                        sections: [(name.to_string(), a.sections[name].clone())].into(),
                        ..a.clone()
                    };
                    let y = Outcome {
                        sections: [(name.to_string(), b.sections[name].clone())].into(),
                        ..b.clone()
                    };
                    same_numbers(&x, &y, 1e-6).map_err(|e| format!("{name}: {e}"))?;
                }
                let (zp, zd) = (feed_z(&a), feed_z(&b));
                // The double's two gaps in series carry the full 2 V across 2 Z_pec.
                if (zp.0 - zd.0).hypot(zp.1 - zd.1) > 1e-6 * zp.0.hypot(zp.1) {
                    return Err(format!("Z over PEC {zp:?} vs the double's per-gap Z {zd:?}"));
                }
                Ok(holds(&a))
            }),
        ));
    }

    // R-loss: a resistive load at the feed costs exactly its share of the input power:
    // gain_loaded - gain_unloaded = 10·log10(1 - R_L / Re Z_in,loaded), from printed
    // values only. Every raised placement, free space and PEC (FND-200) and finite ground,
    // on Hallén and on the MPIE, which stamps loads since PH10-CHK-004.
    for (g, gr) in placements() {
        if g.feed2.is_some() || g.contact {
            continue;
        }
        for solver in ["hallen", "mpie"] {
            // Hallén's cells keep the ids they had before the MPIE took loads.
            let id = if solver == "hallen" {
                format!("R-loss/{}/{}", g.name, gr.name())
            } else {
                format!("R-loss/{}/{}/{solver}", g.name, gr.name())
            };
            v.push((
                id.clone(),
                Box::new(move || {
                    let r_l = 50.0;
                    let ld = format!("LD 4 {} {} {} {r_l} 0\n", g.feed.0, g.feed.1, g.feed.1);
                    let args = ["--solver", solver, "--exec", "cpu"];
                    let a = run(
                        &format!("{id}/bare"),
                        &deck(&g, gr, "", Drive::Voltage),
                        &args,
                        &[],
                    );
                    let b = run(
                        &format!("{id}/loaded"),
                        &deck(&g, gr, &ld, Drive::Voltage),
                        &args,
                        &[],
                    );
                    if !(a.ok && b.ok) {
                        return Err(format!("bare ok={} loaded ok={}", a.ok, b.ok));
                    }
                    let z = feed_z(&b);
                    let want = 10.0 * (1.0 - r_l / z.0).log10();
                    let (pa, pb) = (
                        &a.sections["RADIATION_PATTERN"],
                        &b.sections["RADIATION_PATTERN"],
                    );
                    for (ra, rb) in pa.iter().zip(pb) {
                        // THETA PHI GAIN_DB …
                        if ra.len() < 3 || ra[2] < -900.0 || rb[2] < -900.0 {
                            continue;
                        }
                        let got = rb[2] - ra[2];
                        if (got - want).abs() > 0.05 {
                            return Err(format!(
                            "θ {} φ {}: gain moved {got:.4} dB, the load's share is {want:.4} dB",
                            ra[0], ra[1]
                        ));
                        }
                    }
                    Ok(holds(&a))
                }),
            ));
        }
    }

    v
}

/// One frequency's block of a report: from its `FREQ_MHZ` line to the next block, with
/// the `diag:` line for that frequency — so a sweep point compares with a single run.
fn point(o: &RawRun, freq_mhz: f64) -> Outcome {
    let tag = format!("FREQ_MHZ {freq_mhz:.6}");
    let mut block = String::new();
    let mut on = false;
    for line in o.stdout.lines() {
        if line.starts_with("FREQ_MHZ ") {
            on = line.trim() == tag;
        } else if line == "SWEEP_POINTS" {
            on = false;
        }
        if on {
            block.push_str(line);
            block.push('\n');
        }
    }
    let diag_tag = format!("freq_mhz={freq_mhz:.6}");
    let stderr: String = o
        .stderr
        .lines()
        .filter(|l| !l.starts_with("diag:") || l.contains(&diag_tag))
        .map(|l| format!("{l}\n"))
        .collect();
    parse(o.ok, &block, &stderr)
}

/// A run's raw output, for relations that cut it up themselves.
struct RawRun {
    ok: bool,
    stdout: String,
    stderr: String,
}

fn run_raw(cell: &str, deck: &str, args: &[&str], files: &[(&str, &str)]) -> RawRun {
    let o = run(cell, deck, args, files);
    RawRun {
        ok: o.ok,
        stdout: o.stdout_text.clone(),
        stderr: o.stderr.clone(),
    }
}

/// One task through `fnec worker --stdio`, the distributed path's own solve, as the
/// controller would send it. `Ok((re, im, exec_used))` or `Err(the worker's message)`.
fn worker(deck: &str, exec: &str, basis: &str) -> Result<(f64, f64, String), String> {
    use base64::Engine;
    use std::io::Write;
    // The default ground of the basis, over a real one.
    let real = deck
        .lines()
        .any(|l| l.starts_with("GN 0") || l.starts_with("GN 2"));
    let ground = if real && basis == "hallen-linear" {
        "sommerfeld"
    } else {
        "none"
    };
    let task = serde_json::json!({
        "task_id": "parity",
        "deck_hash": "-",
        "deck_b64": base64::engine::general_purpose::STANDARD.encode(deck),
        "solver_config": {"basis": basis, "ground_model": ground, "exec": exec},
        "frequency_hz": FREQ_MHZ * 1e6,
    });
    let mut child = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["worker", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn worker");
    {
        let mut stdin = child.stdin.take().expect("stdin");
        writeln!(stdin, "{task}").expect("send task");
        writeln!(stdin, r#"{{"cmd":"shutdown"}}"#).expect("send shutdown");
    }
    let out = child.wait_with_output().expect("worker output");
    let line = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_str(line.lines().next().unwrap_or(""))
        .map_err(|e| format!("unreadable worker line {line:?}: {e}"))?;
    if v["status"] == "ok" {
        Ok((
            v["impedance"]["re_ohm"].as_f64().unwrap_or(f64::NAN),
            v["impedance"]["im_ohm"].as_f64().unwrap_or(f64::NAN),
            v["exec_used"].as_str().unwrap_or("?").to_string(),
        ))
    } else {
        Err(v["error_message"].as_str().unwrap_or("?").to_string())
    }
}

/// Whether a line may name a remedy: a caveat, or a refusal (the linear basis's names the
/// pulse basis).
fn names_remedies(line: &str) -> bool {
    line.starts_with("warning:") || line.starts_with("error:")
}

/// The run's own arguments with a remedy put in: a method the remedy names (`--solver`,
/// `--hallen-basis`) takes the place of the basis the run named.
fn with_remedy<'a>(base: &[&'a str], remedy: &'a [String]) -> Vec<&'a str> {
    let mut out = base.to_vec();
    if remedy[0] == "--solver" || remedy[0] == "--hallen-basis" {
        if let Some(i) = out.iter().position(|a| *a == "--hallen-basis") {
            out.drain(i..i + 2);
        }
    }
    out.extend(remedy.iter().map(String::as_str));
    out
}

/// The `--solver`/`--ground-solver`/`--exec` remedies a run's warnings, or its refusal, name.
fn remedies(stderr: &str) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    for line in stderr.lines().filter(|l| names_remedies(l)) {
        let toks: Vec<&str> = line
            .split(|c: char| c.is_whitespace() || c == '`')
            .filter(|t| !t.is_empty())
            .collect();
        for w in toks.windows(2) {
            if ["--solver", "--ground-solver", "--exec", "--hallen-basis"].contains(&w[0]) {
                let val = w[1].trim_end_matches([',', '.', ';', ')']);
                let r = vec![w[0].to_string(), val.to_string()];
                if !out.contains(&r) {
                    out.push(r);
                }
            }
        }
    }
    out
}

/// Every remedy the warnings or the refusal name, and whether it names the main command (`fnec --flag v`)
/// rather than this path ("re-run with `--flag v`").
fn scoped_remedies(stderr: &str) -> Vec<(bool, Vec<String>)> {
    let mut out: Vec<(bool, Vec<String>)> = Vec::new();
    for line in stderr.lines().filter(|l| names_remedies(l)) {
        let toks: Vec<&str> = line
            .split(|c: char| c.is_whitespace() || c == '`')
            .filter(|t| !t.is_empty())
            .collect();
        for i in 0..toks.len().saturating_sub(1) {
            if ["--solver", "--ground-solver", "--exec", "--hallen-basis"].contains(&toks[i]) {
                let val = toks[i + 1].trim_end_matches([',', '.', ';', ')']);
                let main_command = i > 0 && toks[i - 1] == "fnec";
                let r = (main_command, vec![toks[i].to_string(), val.to_string()]);
                if !out.contains(&r) {
                    out.push(r);
                }
            }
        }
    }
    out
}

fn describe_remedies(named: &[(bool, Vec<String>)]) -> String {
    named
        .iter()
        .map(|(m, r)| format!("{}{}", if *m { "fnec " } else { "" }, r.join(" ")))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Whether a run on `path` got past every check of its own flags: for `--hosts`, its
/// only error is the empty pool an unreachable host leaves; otherwise it succeeded.
fn reached(o: &Outcome, path: &str) -> Result<(), String> {
    if path == "hosts" {
        let errors: Vec<&str> = o
            .stderr
            .lines()
            .filter(|l| l.starts_with("error:"))
            .collect();
        if errors.iter().all(|l| l.contains("worker pool is empty")) && !errors.is_empty() {
            return Ok(());
        }
        return Err(errors
            .first()
            .map(ToString::to_string)
            .unwrap_or_else(|| "no error at all".into()));
    }
    if o.ok {
        Ok(())
    } else {
        Err(o.refusal.clone().unwrap_or_default())
    }
}

fn feed_z(o: &Outcome) -> (f64, f64) {
    let f = &o.sections["FEEDPOINTS"][0];
    (f[6], f[7])
}

fn manifest_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/parity_manifest.txt")
}

#[test]
fn parity_sweep() {
    let all = cells();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().min(6))
        .unwrap_or(2);
    let results: Mutex<BTreeMap<String, Result<String, String>>> = Mutex::new(BTreeMap::new());
    let next = Mutex::new(0usize);
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                let i = {
                    let mut n = next.lock().unwrap();
                    let i = *n;
                    *n += 1;
                    i
                };
                let Some((id, f)) = all.get(i) else { break };
                let r =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|p| {
                        Err(p
                            .downcast_ref::<String>()
                            .cloned()
                            .unwrap_or_else(|| "panicked".into()))
                    });
                results.lock().unwrap().insert(id.clone(), r);
            });
        }
    });
    let results = results.into_inner().unwrap();

    let failures: Vec<_> = results
        .iter()
        .filter_map(|(id, r)| r.as_ref().err().map(|e| (id, e)))
        .collect();

    // The manifest: every cell's outcome, and the cell count per relation.
    let mut manifest = String::from(
        "# parity_sweep — every cell's outcome. A diff here is a behaviour change: review it,\n\
         # then bless with PARITY_BLESS=1. Generated; do not edit by hand.\n",
    );
    let mut per_relation: BTreeMap<String, usize> = BTreeMap::new();
    for (id, r) in &results {
        *per_relation
            .entry(id.split('/').next().unwrap().to_string())
            .or_default() += 1;
        if let Ok(label) = r {
            manifest.push_str(&format!("{id} {label}\n"));
        }
    }
    for (rel, n) in &per_relation {
        manifest.push_str(&format!("count {rel} {n}\n"));
    }
    // Which executor ran a stage depends on the host; everything else reached is pinned.
    for kv in REACHED.lock().unwrap().iter() {
        if !kv.starts_with("solve_exec=") && !kv.starts_with("rp_exec=") {
            manifest.push_str(&format!("reached {kv}\n"));
        }
    }
    let device_stages = *DEVICE_STAGES.lock().unwrap();
    // One device stage of hundreds suffices, so one driver fault cannot fail it.
    if nec_accel::gpu_test::gpu_expected() {
        assert!(
            device_stages > 0,
            "a hardware GPU is present, but no stage of any Holds cell ran on it: S-exec \
             compared the CPU with the CPU"
        );
        eprintln!("parity_sweep: {device_stages} stages ran on the device");
    } else {
        eprintln!("parity_sweep: no hardware GPU — S-exec compared the CPU with its fallback");
    }

    assert!(
        failures.is_empty(),
        "{} of {} parity cells failed:\n{}",
        failures.len(),
        results.len(),
        failures
            .iter()
            .map(|(id, e)| format!("--- {id}\n{e}"))
            .collect::<Vec<_>>()
            .join("\n")
    );

    let path = manifest_path();
    if std::env::var_os("PARITY_BLESS").is_some() {
        std::fs::write(&path, &manifest).expect("write manifest");
        eprintln!("blessed {} cells into {}", results.len(), path.display());
        return;
    }
    let pinned = std::fs::read_to_string(&path).unwrap_or_default();
    // The exec relation's labels depend on the host's GPU; the manifest pins the rest.
    let strip = |m: &str| -> String {
        m.lines()
            .filter(|l| !l.starts_with("S-exec/"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    if strip(&pinned) != strip(&manifest) {
        let old: BTreeSet<&str> = pinned.lines().collect();
        let new: BTreeSet<&str> = manifest.lines().collect();
        panic!(
            "the parity manifest changed — review, then bless with PARITY_BLESS=1:\n\
             removed:\n{}\nadded:\n{}",
            old.difference(&new)
                .filter(|l| !l.starts_with("S-exec/"))
                .copied()
                .collect::<Vec<_>>()
                .join("\n"),
            new.difference(&old)
                .filter(|l| !l.starts_with("S-exec/"))
                .copied()
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
}

// ---------------------------------------------------------------------------------
// Stage 3: references
// ---------------------------------------------------------------------------------

/// The `low/*` decks whose R-lowground cells gate against nec2c's CONVERGED value, and
/// the multiple of the deck's mesh it is taken at (rows `id@Sx` in `parity_nec2c.txt`).
///
/// Every low deck is read against nec2c on a refined mesh: on the same mesh nec2c is itself
/// about 1 % from its converged value, several times the error of a solve with the surface
/// wave in it (FND-526). At 9× the 21-segment series has 0.4 % left to go. The 41 decks
/// stop there: at 27× the inverted-V's segments are 6.8 radii, under the thin-wire limit (FND-267).
const CONVERGED_LOW_REFS: &[(&str, u32)] = &[
    ("low/dipole-0.025/21", 27),
    ("low/dipole-0.05/21", 27),
    ("low/dipole-0.1/21", 27),
    ("low/vertical/21", 27),
    ("low/inverted-v/21", 27),
    ("low/dipole-0.025/41", 9),
    ("low/dipole-0.05/41", 9),
    ("low/dipole-0.1/41", 9),
    ("low/vertical/41", 9),
    ("low/inverted-v/41", 9),
];

/// The multiple of a placement's mesh its R-reference golden is taken at (rows
/// `id@9x` in `parity_nec2c.txt`).
const PLACEMENT_REF_MESH: u32 = 9;

/// The golden a `low/*` cell reads for deck `id`: its converged row where it has one.
fn low_golden_key(id: &str) -> String {
    match CONVERGED_LOW_REFS.iter().find(|(c, _)| *c == id) {
        Some((_, s)) => format!("{id}@{s}x"),
        None => id.to_string(),
    }
}

/// The near-ground regime the default ground model misses (below ~0.1 λ, where the
/// surface wave matters): a horizontal λ/2 dipole at 0.025, 0.05 and 0.1 λ over GN 2,
/// and a low inverted-V, each at two meshes. `(id, deck, mesh)`, the id ending in the
/// mesh so a cell can pair them.
fn low_ground_decks() -> Vec<(String, String, u32)> {
    let mut v = Vec::new();
    for n in [21u32, 41] {
        let feed = n.div_ceil(2);
        for (name, h) in [("0.025", 0.528), ("0.05", 1.056), ("0.1", 2.112)] {
            v.push((
                format!("low/dipole-{name}/{n}"),
                format!(
                    "CE\nGW 1 {n} -5.28 0 {h} 5.28 0 {h} .001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 {feed} 0 1 0\nFR 0 1 0 0 {FREQ_MHZ} 0\nEN\n"
                ),
                n,
            ));
        }
        // Vertical, bottom at 0.03 λ: the MPIE's straight non-horizontal path.
        v.push((
            format!("low/vertical/{n}"),
            format!(
                "CE\nGW 1 {n} 0 0 0.63 0 0 11.19 .001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 {feed} 0 1 0\nFR 0 1 0 0 {FREQ_MHZ} 0\nEN\n"
            ),
            n,
        ));
        let arm = n.div_ceil(2);
        v.push((
            format!("low/inverted-v/{n}"),
            format!(
                "CE\nGW 1 {arm} 0 0 1.6 -3.7 0 0.6 .001\nGW 2 {arm} 0 0 1.6 3.7 0 0.6 .001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 1 0 1 0\nFR 0 1 0 0 {FREQ_MHZ} 0\nEN\n"
            ),
            n,
        ));
    }
    v
}

fn nec2c_golden_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/parity_nec2c.txt")
}

/// nec2c's feedpoint impedance for every voltage-driven, unloaded placement — the
/// external reference for what no identity between two fnec runs can see (FND-202 and
/// FND-203 were wrong identically in both spellings). Captured with this exact deck
/// text by `capture_nec2c_goldens`; CI has no nec2c and only reads the file.
fn nec2c_goldens() -> BTreeMap<String, (f64, f64)> {
    let text = std::fs::read_to_string(nec2c_golden_path()).unwrap_or_default();
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            Some((f[0].to_string(), (f[1].parse().ok()?, f[2].parse().ok()?)))
        })
        .collect()
}

/// Capture the nec2c references. Run on a host with nec2c, after a deliberate change:
/// `cargo test -p nec-cli --test parity_sweep capture_nec2c_goldens -- --ignored`.
#[test]
#[ignore = "needs nec2c; run deliberately to refresh tests/parity_nec2c.txt"]
fn capture_nec2c_goldens() {
    let version = Command::new("dpkg-query")
        .args(["-W", "-f=${Version}", "nec2c"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_else(|_| "unknown".into());
    let mut out = format!(
        "# nec2c feedpoint impedance (first feed) for the parity sweep's placements.\n\
         # Captured by `capture_nec2c_goldens` with nec2c {version}, from the same deck text\n\
         # the sweep runs (voltage drive, unloaded, FR {FREQ_MHZ} MHz). id R X\n\
         # An id@Sx row is nec2c at S times that deck's mesh (scripts/nec2c-converged-series.py,\n\
         # thin kernel): the refined series of a cell that gates against it (R-reference,\n\
         # PLACEMENT_REF_MESH; R-lowground, CONVERGED_LOW_REFS).\n"
    );
    let dir = common::TempDir::new("n2c");
    let mut decks: Vec<(String, String)> = placements()
        .into_iter()
        .map(|(g, gr)| {
            (
                format!("{}/{}", g.name, gr.name()),
                deck(&g, gr, "", Drive::Voltage),
            )
        })
        .collect();
    decks.extend(
        low_ground_decks()
            .into_iter()
            .map(|(id, text, _)| (id, text)),
    );
    for (id, text) in decks {
        let (inp, outp) = (dir.join("d.nec"), dir.join("d.out"));
        std::fs::write(&inp, text.replace("EN\n", "XQ\nEN\n")).unwrap();
        let st = Command::new("nec2c")
            .arg(format!("-i{}", inp.display()))
            .arg(format!("-o{}", outp.display()))
            .output()
            .expect("run nec2c");
        assert!(st.status.success(), "{id}: nec2c failed: {:?}", st);
        let report = std::fs::read_to_string(&outp).unwrap();
        let mut lines = report
            .lines()
            .skip_while(|l| !l.contains("ANTENNA INPUT PARAMETERS"));
        let row = lines
            .find(|l| {
                let f: Vec<&str> = l.split_whitespace().collect();
                f.len() >= 10 && f[0].parse::<u32>().is_ok() && f[1].parse::<u32>().is_ok()
            })
            .unwrap_or_else(|| panic!("{id}: no input-parameter row"));
        let f: Vec<&str> = row.split_whitespace().collect();
        out.push_str(&format!("{id} {} {}\n", f[6], f[7]));
    }
    // The refined series of the cells that gate against one: its 1× point must be the
    // same-mesh row just captured.
    let mut refined: Vec<(String, String, u32)> = placements()
        .into_iter()
        .map(|(g, gr)| {
            (
                format!("{}/{}", g.name, gr.name()),
                deck(&g, gr, "", Drive::Voltage),
                PLACEMENT_REF_MESH,
            )
        })
        .collect();
    let lows = low_ground_decks();
    for &(id, s) in CONVERGED_LOW_REFS {
        let text = &lows.iter().find(|(d, _, _)| d == id).expect("a low deck").1;
        refined.push((id.to_string(), text.clone(), s));
    }
    for (id, text, s) in refined {
        let inp = dir.join("c.nec");
        std::fs::write(&inp, text).unwrap();
        let run = Command::new("python3")
            .arg(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../scripts/nec2c-converged-series.py"),
            )
            .arg(&inp)
            .args(["--to", &s.to_string()])
            .output()
            .expect("python3 runs");
        assert!(
            run.status.success(),
            "{id}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        let series: serde_json::Value = serde_json::from_slice(&run.stdout).expect("JSON");
        let at = |m: u32| -> (f64, f64) {
            let z = &series[format!("{m}x")][0];
            (z[0].as_f64().expect("R"), z[1].as_f64().expect("X"))
        };
        let same = out
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{id} ")))
            .expect("same-mesh row");
        let one = at(1);
        let row: Vec<f64> = same
            .split_whitespace()
            .map(|v| v.parse().unwrap())
            .collect();
        assert!(
            (one.0 - row[0]).abs() < 1e-3 * row[0].abs()
                && (one.1 - row[1]).abs() < 1e-3 * row[1].abs(),
            "{id}: the series' 1x {one:?} is not the same-mesh capture {row:?}"
        );
        let mut m = 3;
        while m <= s {
            let z = at(m);
            out.push_str(&format!("{id}@{m}x {:.4E} {:.4E}\n", z.0, z.1));
            m *= 3;
        }
    }
    drop(dir);
    std::fs::write(nec2c_golden_path(), out).unwrap();
}

/// A converged `low/*` reference has its whole series stored, and the series has
/// settled: its steps contract, and the drift left past the last point (the
/// geometric tail of the last two steps) is under 0.4 % of |Z| — inside the margin
/// the MPIE's inverted-V cell keeps to its cap (2.0 % against 3 %). CI has no
/// nec2c, so this reads the stored rows (FND-232's practice, FND-255's test).
#[test]
fn converged_low_references_have_settled() {
    let goldens = nec2c_goldens();
    for &(id, s) in CONVERGED_LOW_REFS {
        let mut series = vec![*goldens.get(id).unwrap_or_else(|| panic!("{id}: no 1x row"))];
        let mut m = 3;
        while m <= s {
            let key = format!("{id}@{m}x");
            series.push(*goldens.get(&key).unwrap_or_else(|| panic!("no row {key}")));
            m *= 3;
        }
        assert_eq!(
            low_golden_key(id),
            format!("{id}@{s}x"),
            "the cell reads the finest row"
        );
        let steps: Vec<f64> = series
            .windows(2)
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
            .collect();
        assert!(
            steps.windows(2).all(|w| w[1] < w[0]),
            "{id}: steps {steps:?} do not contract"
        );
        let (prev, last) = (steps[steps.len() - 2], steps[steps.len() - 1]);
        let z = series[series.len() - 1];
        let tail = last * last / (prev - last) / z.0.hypot(z.1);
        assert!(
            tail < 0.004,
            "{id}: {:.3} % drift left past {s}x",
            100.0 * tail
        );
    }
}
