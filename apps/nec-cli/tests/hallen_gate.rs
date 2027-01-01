// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The Hallén gate (FND-504/505; design v2.1 §1, §3, §4; PR 3 spec; PR 6 spec §3).
//!
//! Every pre-registered row (`data/hallen-gate/rows.json`, 222 rows on 220 committed
//! decks) is solved by the binary under test, serially, and judged against nec2c's
//! extrapolated limit Z∞ of its family (`limits.json`, from `scripts/nec2c-limit.py`)
//! with the family's uncertainty u:
//!
//! | Clause | Rule |
//! |---|---|
//! | C1 | d_fix ≤ d_nec + 2u, or (fix subject only) a valid `waives_c1` listing and d_fix ≤ its ceiling |
//! | C2 | d_fix ≤ d_main + 2u, or (fix subject only) a `waives_c2` listing and d_fix ≤ its ceiling |
//! | C3 | claimed rows only: d_main − d_fix > 2u |
//! | C4′ | no definite sign flip of G's error onto the side opposite nec2c's definite error |
//!
//! with d_x = |Z_x − Z∞|, d_nec from nec2c on the same deck (`refs.json`, from
//! `scripts/hallen-gate-refs.py`) and d_main the pulse basis at a named commit
//! (`baseline.json`). On the pulse basis C2 and C4′ are identities, C3 is not
//! evaluated, and the set of red (row, clause) pairs must EQUAL `expected-red.toml`:
//! a row that turns green without a change to that file fails, and so does a new
//! red one. The pulse values must equal the baseline to 1e-6 Ω + 1e-9·|Z|.
//!
//! Rows of class `holdout` (family H1, `holdout.toml`; user decision 4 of
//! 2026-12-20) are judged exactly like F1/F2's straight rows, claimed rows under C3
//! included, and carry the flag HO in the report. Their prediction was committed
//! before any candidate solve; an exception on a holdout row approved before the
//! prediction's date is refused.
//!
//! Scope is never computed here: it is read from fnec's own coarse-mesh warning
//! (FND-504), pinned by two controls (`F1.U.n9` warned, `F1.U.n11` not).
//!
//! Re-capture after a reviewed change, under the host lock, from a clean build:
//! `HALLEN_GATE_BLESS=baseline HALLEN_GATE_BASELINE_COMMIT=<main sha> cargo test -p
//! nec-cli --test hallen_gate`, then `HALLEN_GATE_BLESS=expected-red` and
//! `HALLEN_GATE_BLESS=claimed`. `HALLEN_GATE_BLESS=baseline-add` instead of `baseline` adds
//! the rows `baseline.json` lacks and leaves the others byte-identical. A bless run writes its file and then fails, so it
//! can never read as a green gate. `HALLEN_GATE_REPORT=<path>` also writes both
//! reports there; `HALLEN_GATE_VALUES=<path>` writes both passes' Z at full precision.
//!
//! **The linear pass** (PR 6; FND-504/505) judges the default. Every row is solved a second
//! time naming no basis, and must say `linear` (until PR 11 made that the default the pass
//! named it): subject `linear`, judged as a fix and always enforced, no red pair, no failure.
//! The first pass, above, names `--hallen-basis pulse` and goes on being reported. That an
//! explicit `linear` is the default bit for bit is `hallen_basis_routes.rs`'s. A row's class says what the pass must see (`linear_expect`):
//! the classes of separate conductors (several since PR 9c), straight or bent, in free
//! space, standing on perfect ground (PR 9b) or over a ground (PR 9d), under either
//! ground solver, driven or receiving a plane wave (PR 9e), solve, labelled linear, and
//! since PR 9h so do junctions and radius steps in free space. That is every class the
//! gate has; a class that were refused would be held to its route's slug
//! ([`REFUSED_CLASS`]). The solved rows' values are pinned in
//! `baseline-linear.json` (bless `HALLEN_GATE_BLESS=baseline-linear`, from a clean
//! build of the commit it names) to the pulse baseline's tolerance.
//! `HALLEN_GATE_HOLDOUT=defer` skips the linear pass on the registered rows and fails
//! the test at its end: it is for developing before a registration's one run (PR 6
//! spec §4.4, PR 7 spec §6), and cannot pass a gate.
//!
//! **Registrations** (PR 7a; PR 7 spec §4.2, §4.3, §6). `holdout.toml` holds a list
//! of predictions, each committed before any candidate solve of its rows: H1 (the
//! holdout family, its top-level keys) and P7 (`[[registered]]`: the twelve rows of
//! the classes in [`P7_CLASSES`], loaded and current-driven, judged from PR 7a on in
//! both passes) and P8 (PR 8a; PR 8 spec §5.2, §8.2: the sixteen F15 rows of class
//! [`P8_CLASS`], bent wires, judged from PR 8a on, run once in PR 8b) and PR 9's four (PR
//! 9a; PR 9 spec §8.1, §16: P9C contact, P9A arrays, P9G ground images, P9W the plane
//! wave, judged from PR 9a on, each run once in the PR that implements its route). P9C
//! and P9W carry a derived prediction, values written before the run: no run starts
//! while one is incomplete, and the run is held to it, or, where one of its tolerances is
//! above the registration's own bound (P9W's three, PR 9e), is judged on the clauses with
//! the distances printed. PR 9g adds P9J (`fnd504-505-pr9g-graph-product.md` §7, §11): F16's
//! two rows, a T, judged from then on, and F17's two (three radius runs, no limit), listed so
//! that the run may start them; their one run is PR 9h's. Every registered row
//! has H1's guards: an exception approved before its registration's date is refused,
//! `waives_c2` only on a LOW-POWER row, and `defer` skips it. A claimed row the linear
//! pass must solve and has no value for is a failure, not a silent skip.
//!
//! **A registration's one run** (PR 8a; PR 8 spec §8.2). While a registration has no
//! result in `holdout.toml`, the linear pass never starts `fnec` on its rows unless
//! `HALLEN_GATE_ONE_RUN=<id>` names it, whatever `linear_expect` says of them: a tree
//! where the refusal is half removed would otherwise solve them while checking that
//! they refuse. Not run and expected to refuse: printed `DEFERRED`, green. Not run and
//! expected to solve: red, the registration awaits its one run. Named and expected to
//! refuse: red, nothing is run. Once the result is committed the rows run like any
//! other.
//!
//! **The reserved classes** (PR 9a; PR 9 spec §8.2, §16). The rule above holds for every
//! row of a class in [`RESERVED_CLASSES`] whether or not a registration lists it: a
//! reserved row that no registration lists is never started, by any name. That these
//! rows still refuse, or no longer do once their route solves, is checked in process, by
//! classification (`nec_solver`'s `every_reserved_gate_row_is_refused_by_its_class`).

use num_complex::Complex64 as C;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

mod common;

#[path = "../../../crates/nec_solver/tests/support/reserved_classes.rs"]
mod reserved_classes;
use reserved_classes::{reserved_refusal, RESERVED_CLASSES};

const RUN_TIMEOUT: Duration = Duration::from_secs(120);
/// `d_ohm` and `bound_ohm` in `expected-red.toml` and the exception file's pinned
/// distances are compared to this (two printed decimals).
const PIN_TOL_OHM: f64 = 0.006;
/// The same on a row read at a current, whose distances (and an exception's `u_ohm`) are
/// fractions of the limit's size: 0.006 there would be a third of nec2c's distance.
const PIN_TOL_REL: f64 = 6e-6;

fn pin_tol(current: bool) -> f64 {
    if current {
        PIN_TOL_REL
    } else {
        PIN_TOL_OHM
    }
}
const SCOPE_OUT_CONTROL: &str = "F1.U.n9";
const SCOPE_IN_CONTROL: &str = "F1.U.n11";
const CLAIMABLE: [&str; 6] = ["U", "T9", "T27", "T100", "O9", "O27"];
/// F9a, F9b and F10 from PR 7a (PR 7 spec §4.3, user decision D4 of 2026-12-22),
/// before any linear solve of their rows.
/// The F15 families from PR 8a (PR 8 spec §5.3, user decision D2 of 2026-12-23), before
/// any linear solve of their rows.
/// F11 to F14, DA-y and DA-n from PR 9a (PR 9 spec §6.3, §15.10), before any linear solve
/// of their rows; F14's default-solver rows are not judged, so never claimed. DA-d is
/// judged and not claimed: the spec's claims are on the four rows it had measured, and
/// DA-d had no limit then.
/// F16 from PR 9g, before any linear solve of its rows, less [`NOT_CLAIMED`].
const CLAIMABLE_FAMILIES: [&str; 16] = [
    "F1", "F2", "F9a", "F9b", "F10", "F15L", "F15U", "F15Z", "F15V", "F11", "F12", "F13", "F14",
    "F16", "DA-y", "DA-n",
];
/// Rows the claimed rule would take and that are not claimed, by name. F16.U.s3: decision
/// U6 on the PR 9 spec, before any junction was solved. Its limit is known to 1.217 ohm, so C3 there
/// asks for 3.193 ohm of pulse's 5.628, a margin of 2.6 u for a perfect reading; by the
/// gate's rule (2u no more than half pulse's distance) it is not LOW-POWER, so no rule
/// drops it.
const NOT_CLAIMED: [&str; 1] = ["F16.U.s3"];
/// A row class no committed row has, whose expectation is a refusal: every class the gate
/// has solves since PR 9h, and the tests of a refusing row inject one of this class.
const REFUSED_CLASS: &str = "refused-in-tests";
/// The row class of the holdout family: judged like `straight`.
const HOLDOUT: &str = "holdout";
/// The row classes of registration P7 (`holdout.toml`): judged like `straight` from
/// PR 7a on (PR 7 spec §4.2 item 1, user decision D3 of 2026-12-22).
const P7_CLASSES: [&str; 3] = ["load-lumped", "load-distributed", "current-source"];

/// The row class of registration P8 (`holdout.toml`), the bent wires: judged like
/// `straight` from PR 8a on (PR 8 spec §5.2 item 1).
const P8_CLASS: &str = "bend";

/// The reserved classes judged like `straight` from PR 9a on (PR 9 spec §6, §15.10), and
/// `junction` from PR 9g on (registration P9J). `ground-finite` holds F14's rows under both
/// ground solvers, of which only the Sommerfeld ones are judged ([`no_reference`]).
/// `radius-step` stays reported: F17 has no limit to be judged against.
const P9_CLASSES: [&str; 6] = [
    "plane-wave",
    "ground-contact",
    "ground-image",
    "ground-finite",
    "array",
    "junction",
];

/// Why no limit of nec2c's is a reference for a row whose family has one (PR 9 spec
/// §8.2, §15.7): the row is printed against F14's limit and F14r's, and enforced against
/// neither.
fn no_reference(row: &Row) -> Option<&'static str> {
    (row.class == "ground-finite" && !row.args.iter().any(|a| a == "sommerfeld")).then_some(
        "the pulse basis's finite ground is the reflection-coefficient model: its ladder \
         n 15 to 1023 passes nec2c's GN 2 limit and leaves it (14.0, 4.8, 1.7, 3.7, 5.4, 6.5, \
         7.3 u), and is 2 u from its GN 0 limit at n 1023, still drifting",
    )
}

/// Whether a row is under the one-run rule, by its class: a registered prediction's
/// (H1, P7 or P8) or a reserved class (PR 9a), each listed by a registration since PR 9g.
/// Test 13 pins `holdout.toml`'s registrations against it.
fn registered(row: &Row) -> bool {
    row.class == HOLDOUT
        || P7_CLASSES.contains(&row.class.as_str())
        || row.class == P8_CLASS
        || reserved_refusal(&row.class).is_some()
        || row.class == REFUSED_CLASS
}

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hallen-gate")
}

// ---------------------------------------------------------------------------
// Committed data

#[derive(Clone, Debug)]
struct Row {
    id: String,
    family: String,
    variant: String,
    class: String,
    deck: String,
    args: Vec<String>,
}

#[derive(Clone, Debug)]
struct Fam {
    status: String,
    current: bool,
    z: C,
    /// u in ohm, or u_rel for a current observable.
    u: f64,
    /// G's tolerance for C4′ (2u / R∞); None for a current observable.
    g: Option<f64>,
    r_box: [f64; 2],
    x_box: [f64; 2],
    flags: Vec<String>,
    top: Option<C>,
}

#[derive(Clone, Debug)]
struct Ref {
    limit_family: String,
    nec: Option<C>,
    observe: Option<(u64, u64)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Obs {
    value: C,
    route: String,
    scope_out: bool,
    stderr: Vec<String>,
}

#[derive(Clone, Debug)]
struct Baseline {
    commit: String,
    rows: BTreeMap<String, Obs>,
}

#[derive(Clone, Debug, Default)]
struct Entry {
    deck: String,
    kind: String,
    waives_c2: bool,
    waives_c1: bool,
    main_ohm: Option<f64>,
    nec_ohm: Option<f64>,
    measured_ohm: f64,
    ceiling_ohm: f64,
    u_ohm: f64,
    ledger: String,
    approved: String,
}

#[derive(Clone, Debug)]
struct Red {
    deck: String,
    clause: String,
    d: f64,
    bound: f64,
}

struct Gate {
    rows: Vec<Row>,
    fams: BTreeMap<String, Fam>,
    refs: BTreeMap<String, Ref>,
    baseline: Option<Baseline>,
    /// The linear pass's solved rows at PR 6's commit (`baseline-linear.json`).
    baseline_linear: Option<Baseline>,
    expected: Option<(String, Vec<Red>)>,
    claimed: Option<BTreeMap<String, String>>,
    exceptions: Vec<Entry>,
    /// `holdout.toml`'s registrations: H1 first (its top-level keys), then each
    /// `[[registered]]`.
    registrations: Vec<Registration>,
}

/// One pre-registered prediction of `holdout.toml`.
#[derive(Clone, Debug)]
struct Registration {
    /// `H1` for the top-level registration (its family), else the entry's `id`.
    id: String,
    /// The holdout family, for H1 only.
    family: Option<String>,
    /// The prediction's date, `YYYY-MM-DD`.
    date: String,
    prediction: String,
    rows: Vec<String>,
    /// The rows it claims under C3 and each judged row's own measurement (from PR 9a on;
    /// empty before).
    claims: Vec<String>,
    bounds: Vec<Bound>,
    /// A prediction computed before the run (`[registered.derived]`, PR 9 spec §16).
    derived: Option<Derived>,
    /// Whether its one run is recorded (H1's `[result]`, `[registered.result]`).
    resulted: bool,
}

/// A judged row's size, uncertainty, distances and bounds as its registration gives them.
#[derive(Clone, Debug)]
struct Bound {
    row: String,
    /// `size`, `u`, `d_nec`, `d_pulse`, `c1`, `c2`, `c3`.
    values: BTreeMap<String, f64>,
}

/// Values the one run must read, written before it.
#[derive(Clone, Debug)]
struct Derived {
    /// By row, as a fraction of the value's size; absent while it is still to be measured.
    tolerance_rel: BTreeMap<String, f64>,
    /// The registration's own bound on those: with any above it the prediction is too
    /// blunt to hold a run to, and the clauses alone judge (PR 9 spec §15.17, Version B).
    blind_above_rel: Option<f64>,
    values: BTreeMap<String, C>,
}

impl Derived {
    /// Whether the one run is held to the values; if not they are reported beside it.
    fn binds(&self) -> bool {
        let most = self.blind_above_rel.unwrap_or(f64::INFINITY);
        self.tolerance_rel.values().all(|t| *t <= most)
    }
}

impl Registration {
    /// What a derived prediction still lacks before a run may be made; `None`: nothing.
    fn incomplete(&self) -> Option<String> {
        let d = self.derived.as_ref()?;
        let without = |has: &dyn Fn(&String) -> bool| -> Vec<&String> {
            self.rows.iter().filter(|r| !has(r)).collect()
        };
        let open = without(&|r| d.tolerance_rel.contains_key(r));
        if !open.is_empty() {
            return Some(format!(
                "its derived prediction has no tolerance for {open:?}"
            ));
        }
        let missing = without(&|r| d.values.contains_key(r));
        (!missing.is_empty())
            .then(|| format!("its derived prediction has no value for {missing:?}"))
    }
}

/// The registration that lists a row.
fn registration_of<'a>(g: &'a Gate, id: &str) -> Option<&'a Registration> {
    g.registrations
        .iter()
        .find(|r| r.rows.iter().any(|x| x == id))
}

/// Whether the linear pass may start `fnec` on a row (PR 8 spec §8.2, PR 9 spec §8.2):
/// always, for a row no prediction covers; else only once its registration has a result,
/// or as the one run of that registration on a row expected to solve, and not while a
/// derived prediction of it is incomplete (PR 9 spec §16). A row of a covered
/// class that no registration lists may not be started at all.
fn may_start(g: &Gate, row: &Row, one_run: Option<&str>) -> bool {
    match registration_of(g, &row.id) {
        Some(h) if h.resulted => true,
        Some(h) => {
            one_run == Some(h.id.as_str())
                && linear_expect(row) == Expect::Solve
                && h.incomplete().is_none()
        }
        None => !registered(row),
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn json(path: &Path) -> serde_json::Value {
    serde_json::from_str(&read(path)).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn toml_file(path: &Path) -> Option<toml::Value> {
    path.is_file()
        .then(|| toml::from_str(&read(path)).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
}

fn pair(v: &serde_json::Value) -> C {
    C::new(
        v[0].as_f64().expect("a number"),
        v[1].as_f64().expect("a number"),
    )
}

fn strs(v: &serde_json::Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|s| s.as_str().expect("a string").to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn load() -> Gate {
    let dir = data_dir();
    let rows = json(&dir.join("rows.json"))["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|r| Row {
            id: r["id"].as_str().expect("id").to_string(),
            family: r["family"].as_str().expect("family").to_string(),
            variant: r["variant"].as_str().expect("variant").to_string(),
            class: r["class"].as_str().expect("class").to_string(),
            deck: r["deck"].as_str().expect("deck").to_string(),
            args: strs(&r["args"]),
        })
        .collect();
    let mut fams = BTreeMap::new();
    for (id, e) in json(&dir.join("limits.json"))["families"]
        .as_object()
        .expect("families")
    {
        let status = e["status"].as_str().expect("status").to_string();
        if status == "alias" {
            continue;
        }
        let current = e["observable"].as_str() == Some("i-centre");
        let has = e.get("limit").is_some();
        let fam = Fam {
            status,
            current,
            z: if has {
                pair(&e["limit"])
            } else {
                C::new(0.0, 0.0)
            },
            u: if current {
                e["u_rel"].as_f64().expect("u_rel")
            } else {
                e["u"].as_f64().unwrap_or(f64::NAN)
            },
            g: e["g"].as_f64(),
            r_box: if has {
                [
                    e["box"]["R"][0].as_f64().expect("box"),
                    e["box"]["R"][1].as_f64().expect("box"),
                ]
            } else {
                [0.0; 2]
            },
            x_box: if has {
                [
                    e["box"]["X"][0].as_f64().expect("box"),
                    e["box"]["X"][1].as_f64().expect("box"),
                ]
            } else {
                [0.0; 2]
            },
            flags: strs(&e["flags"]),
            top: e["ladder"]
                .as_array()
                .and_then(|l| l.last())
                .map(|p| pair(&p["value"])),
        };
        fams.insert(id.clone(), fam);
    }
    let refs_doc = json(&dir.join("refs.json"));
    let raw = refs_doc["rows"].as_object().expect("refs rows");
    let mut refs = BTreeMap::new();
    for (id, e) in raw {
        let own = e["nec2c"].get("value").map(pair);
        let nec = match e["twin"].as_str() {
            Some(t) => raw[t]["nec2c"].get("value").map(pair),
            None => own,
        };
        refs.insert(
            id.clone(),
            Ref {
                limit_family: e["limit_family"].as_str().expect("lf").to_string(),
                nec,
                observe: e.get("observe").map(|o| {
                    (
                        o["tag"].as_u64().expect("tag"),
                        o["seg"].as_u64().expect("seg"),
                    )
                }),
            },
        );
    }
    let read_baseline = |file: &str| {
        let b = json(&dir.join(file));
        Baseline {
            commit: b["commit"].as_str().expect("commit").to_string(),
            rows: b["rows"]
                .as_object()
                .expect("rows")
                .iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        Obs {
                            value: pair(&v["value"]),
                            route: v["route"].as_str().expect("route").to_string(),
                            scope_out: v["scope"].as_str() == Some("out"),
                            stderr: strs(&v["stderr"]),
                        },
                    )
                })
                .collect(),
        }
    };
    let baseline = dir
        .join("baseline.json")
        .is_file()
        .then(|| read_baseline("baseline.json"));
    let baseline_linear = dir
        .join("baseline-linear.json")
        .is_file()
        .then(|| read_baseline("baseline-linear.json"));
    let expected = toml_file(&dir.join("expected-red.toml")).map(|t| {
        let reds = t
            .get("red")
            .and_then(|r| r.as_array())
            .map(|a| {
                a.iter()
                    .map(|r| Red {
                        deck: r["deck"].as_str().expect("deck").to_string(),
                        clause: r["clause"].as_str().expect("clause").to_string(),
                        d: r["d_ohm"].as_float().expect("d_ohm"),
                        bound: r["bound_ohm"].as_float().expect("bound_ohm"),
                    })
                    .collect()
            })
            .unwrap_or_default();
        (
            t["baseline_commit"]
                .as_str()
                .expect("baseline_commit")
                .to_string(),
            reds,
        )
    });
    let claimed = toml_file(&dir.join("claimed.toml")).map(|t| {
        t.get("claimed")
            .and_then(|r| r.as_array())
            .map(|a| {
                a.iter()
                    .map(|r| {
                        (
                            r["deck"].as_str().expect("deck").to_string(),
                            r["ledger"].as_str().expect("ledger").to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    });
    let exceptions = toml_file(&dir.join("exceptions.toml"))
        .and_then(|t| t.get("listed").and_then(|r| r.as_array()).cloned())
        .unwrap_or_default()
        .iter()
        .map(|r| Entry {
            deck: r["deck"].as_str().unwrap_or_default().to_string(),
            kind: r["kind"].as_str().unwrap_or_default().to_string(),
            waives_c2: r
                .get("waives_c2")
                .and_then(toml::Value::as_bool)
                .unwrap_or(false),
            waives_c1: r
                .get("waives_c1")
                .and_then(toml::Value::as_bool)
                .unwrap_or(false),
            main_ohm: r.get("main_ohm").and_then(toml::Value::as_float),
            nec_ohm: r.get("nec_ohm").and_then(toml::Value::as_float),
            measured_ohm: r
                .get("measured_ohm")
                .and_then(toml::Value::as_float)
                .unwrap_or(f64::NAN),
            ceiling_ohm: r
                .get("ceiling_ohm")
                .and_then(toml::Value::as_float)
                .unwrap_or(f64::NAN),
            u_ohm: r
                .get("u_ohm")
                .and_then(toml::Value::as_float)
                .unwrap_or(f64::NAN),
            ledger: r
                .get("ledger")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            approved: r
                .get("approved")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
        })
        .collect();
    let reg = |t: &toml::Value, id: String, family: Option<String>| Registration {
        id,
        family,
        date: t["date"].as_str().expect("date").to_string(),
        prediction: t["prediction"].as_str().expect("prediction").to_string(),
        rows: t["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|r| r.as_str().expect("a row id").to_string())
            .collect(),
        claims: t
            .get("claims")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .map(|r| r.as_str().expect("a row id").to_string())
            .collect(),
        bounds: t
            .get("bounds")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .map(|b| Bound {
                row: b["row"].as_str().expect("row").to_string(),
                values: b
                    .as_table()
                    .expect("a table")
                    .iter()
                    .filter(|(k, _)| *k != "row")
                    .map(|(k, v)| (k.clone(), v.as_float().expect("a number")))
                    .collect(),
            })
            .collect(),
        derived: t.get("derived").map(|d| {
            let mut values = BTreeMap::new();
            // One tolerance for every row, or each value's own (P9W, PR 9e).
            let common = d.get("tolerance_rel").and_then(toml::Value::as_float);
            let mut tolerance_rel = BTreeMap::new();
            for v in d
                .get("value")
                .and_then(toml::Value::as_array)
                .into_iter()
                .flatten()
            {
                let row = v["row"].as_str().expect("row").to_string();
                let x = C::new(
                    v["re"].as_float().expect("re"),
                    v["im"].as_float().expect("im"),
                );
                assert!(values.insert(row.clone(), x).is_none(), "{row}: two values");
                let own = v.get("tolerance_rel").and_then(toml::Value::as_float);
                assert!(own.is_none() || common.is_none(), "{row}: two tolerances");
                if let Some(t) = own.or(common) {
                    assert!(t > 0.0, "{row}: tolerance {t}");
                    tolerance_rel.insert(row, t);
                }
            }
            Derived {
                tolerance_rel,
                blind_above_rel: d.get("blind_above_rel").and_then(toml::Value::as_float),
                values,
            }
        }),
        resulted: t.get("result").is_some(),
    };
    let mut registrations = Vec::new();
    if let Some(t) = toml_file(&dir.join("holdout.toml")) {
        let family = t["family"].as_str().expect("family").to_string();
        registrations.push(reg(&t, family.clone(), Some(family)));
        for r in t
            .get("registered")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = r["id"].as_str().expect("a registration's id").to_string();
            registrations.push(reg(r, id, None));
        }
    }
    Gate {
        rows,
        fams,
        refs,
        baseline,
        baseline_linear,
        expected,
        claimed,
        exceptions,
        registrations,
    }
}

// ---------------------------------------------------------------------------
// Running fnec

struct Run {
    ok: bool,
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn run_fnec(id: &str, args: &[String], deck: &Path, env: &[(String, String)]) -> Run {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
    cmd.args(args)
        .arg(deck)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        cmd.env(k, v);
    }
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
            let _ = child.kill();
            panic!("{id}: fnec ran past {RUN_TIMEOUT:?}");
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    Run {
        ok: status.success(),
        code: status.code(),
        stdout: out_t.join().expect("stdout reader"),
        stderr: err_t.join().expect("stderr reader"),
    }
}

/// One stderr line reduced to a class (spec §5).
fn stderr_class(line: &str) -> String {
    if line.starts_with("warning: line ") && line.contains(": XQ ignored") {
        "xq".into()
    } else if line.starts_with("diag:") {
        "diag".into()
    } else if line.starts_with("warning: coarse mesh:") {
        "coarse".into()
    } else if line.starts_with("warning: at the free wire end") {
        "short-tip".into()
    } else {
        line.chars()
            .take(48)
            .filter(|c| !c.is_ascii_digit())
            .collect()
    }
}

fn stderr_classes(stderr: &str) -> Vec<String> {
    let mut v: Vec<String> = stderr
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(stderr_class)
        .collect();
    v.sort();
    v
}

/// The command line of a row: `--exec cpu`, JSON output unless the row reads a
/// current, the row's own arguments and `extra`.
fn row_args(g: &Gate, row: &Row, extra: &[&str]) -> Vec<String> {
    let mut args: Vec<String> = vec!["--exec".into(), "cpu".into()];
    if g.refs[&row.id].observe.is_none() {
        args.extend(["--output-format".into(), "json".into()]);
    }
    args.extend(row.args.iter().cloned());
    args.extend(extra.iter().map(ToString::to_string));
    args
}

/// What a successful run of a row observed. Panics on a malformed one.
fn observe(g: &Gate, row: &Row, run: &Run) -> Obs {
    let value = if let Some((tag, seg)) = g.refs[&row.id].observe {
        common::text_current(&run.stdout, tag, seg)
            .unwrap_or_else(|| panic!("{}: no current for ({tag}, {seg})", row.id))
    } else {
        let v: serde_json::Value = serde_json::from_str(&run.stdout)
            .unwrap_or_else(|e| panic!("{}: json: {e}\n{}", row.id, run.stdout));
        C::new(
            v[0]["z_re"].as_f64().expect("z_re"),
            v[0]["z_im"].as_f64().expect("z_im"),
        )
    };
    let route = common::diag_field(&run.stderr, "route")
        .unwrap_or_else(|| panic!("{}: no route= in\n{}", row.id, run.stderr))
        .to_string();
    Obs {
        value,
        route,
        scope_out: run.stderr.contains("warning: coarse mesh:"),
        stderr: stderr_classes(&run.stderr),
    }
}

/// Solve every row with the binary in the pulse basis. Panics on a failed run.
fn solve_all(g: &Gate) -> BTreeMap<String, Obs> {
    let dir = data_dir();
    let mut out = BTreeMap::new();
    for row in &g.rows {
        let run = run_fnec(
            &row.id,
            &row_args(g, row, &["--hallen-basis", "pulse"]),
            &dir.join(&row.deck),
            &[],
        );
        assert!(run.ok, "{}: fnec exited non-zero:\n{}", row.id, run.stderr);
        assert!(
            !run.stderr.lines().any(|l| l.starts_with("error:")),
            "{}: fnec printed an error line:\n{}",
            row.id,
            run.stderr
        );
        out.insert(row.id.clone(), observe(g, row, &run));
    }
    out
}

/// What the linear pass must see on a row (PR 6 spec §3).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Expect {
    /// Exit 0, labelled linear.
    Solve,
    /// Refused by the session with this route slug.
    Refuse(&'static str),
}

/// The hand-written table of spec §3, by row class. A class it does not name panics:
/// a new class must be placed here by hand, not defaulted.
fn linear_expect(row: &Row) -> Expect {
    match row.class.as_str() {
        "straight" | "short-conductor" | HOLDOUT => Expect::Solve,
        // PR 7 (spec §4.2 item 3): loads and current sources on one conductor.
        "load-lumped" | "load-distributed" | "current-source" => Expect::Solve,
        // PR 8b (PR 8 spec §8.2): one bent conductor.
        P8_CLASS => Expect::Solve,
        // PR 9b: one conductor on perfect ground, its slug gone from the table.
        // The PR that implements a route flips its classes here.
        "ground-contact" => Expect::Solve,
        // PR 9c: several conductors (P9A).
        "array" => Expect::Solve,
        // PR 9d: over a ground, F14's Sommerfeld rows included (P9G).
        "ground-image" | "ground-finite" => Expect::Solve,
        // PR 9e: a receiving antenna (P9W).
        "plane-wave" => Expect::Solve,
        // PR 9h: junctions and radius steps in free space (P9J).
        "junction" | "radius-step" => Expect::Solve,
        REFUSED_CLASS => Expect::Refuse("tapered-wire"),
        other => match reserved_refusal(other).flatten() {
            Some(slug) => Expect::Refuse(slug),
            None => panic!("{}: class {other:?} has no linear expectation", row.id),
        },
    }
}

/// Whether a linear run is what `expect` says; `Err` names the difference.
fn linear_outcome(id: &str, expect: Expect, json_out: bool, run: &Run) -> Result<(), String> {
    match expect {
        Expect::Solve => {
            if !run.ok {
                return Err(format!("{id}: linear refused or failed:\n{}", run.stderr));
            }
            if run.stderr.lines().any(|l| l.starts_with("error:")) {
                return Err(format!("{id}: an error line:\n{}", run.stderr));
            }
            let label = common::diag_field(&run.stderr, "current_basis");
            if label != Some("linear") {
                return Err(format!("{id}: diag current_basis={label:?}, not linear"));
            }
            if json_out && !run.stdout.contains("\"hallen_basis\":\"linear\"") {
                return Err(format!(
                    "{id}: the JSON record does not say hallen_basis linear"
                ));
            }
            Ok(())
        }
        Expect::Refuse(slug) => {
            let sentence = format!(
                "error: the linear Hallén basis is not implemented for this deck's route ({slug})"
            );
            if run.ok || !run.stderr.contains(&sentence) {
                Err(format!(
                    "{id}: expected the refusal ({slug}), got exit {:?}:\n{}",
                    run.code, run.stderr
                ))
            } else {
                Ok(())
            }
        }
    }
}

/// The linear pass: every row in the default basis, none named. Returns the solved rows'
/// observations and every row whose outcome is not `linear_expect`'s. `defer` skips
/// the registered rows; `one_run` is `HALLEN_GATE_ONE_RUN` ([`linear_pass_rows`]).
fn solve_linear(
    g: &Gate,
    defer: bool,
    one_run: Option<&str>,
) -> (BTreeMap<String, Obs>, Vec<String>) {
    let dir = data_dir();
    let mut out = BTreeMap::new();
    let mut errs = Vec::new();
    for row in linear_pass_rows(g, defer, one_run) {
        let expect = linear_expect(row);
        let args = row_args(g, row, &[]);
        let run = run_fnec(&row.id, &args, &dir.join(&row.deck), &[]);
        let json_out = g.refs[&row.id].observe.is_none();
        match linear_outcome(&row.id, expect, json_out, &run) {
            Err(m) => errs.push(m),
            Ok(()) if expect == Expect::Solve => {
                out.insert(row.id.clone(), observe(g, row, &run));
            }
            Ok(()) => {}
        }
    }
    (out, errs)
}

/// The rows the linear pass runs: every row that [`may_start`], less the registered
/// rows under `defer`.
fn linear_pass_rows<'a>(g: &'a Gate, defer: bool, one_run: Option<&str>) -> Vec<&'a Row> {
    g.rows
        .iter()
        .filter(|r| !(defer && registered(r)))
        .filter(|r| may_start(g, r, one_run))
        .collect()
}

/// What the linear pass says of the registrations without a result (PR 8 spec §8.2),
/// and of the reserved classes with a row no registration lists (PR 9 spec §8.2): the
/// lines to print, and the failures.
fn one_run_state(g: &Gate, one_run: Option<&str>) -> (Vec<String>, Vec<String>) {
    let (mut notes, mut errs) = (Vec::new(), Vec::new());
    for &(class, _) in RESERVED_CLASSES {
        let unlisted: Vec<&Row> = g
            .rows
            .iter()
            .filter(|r| r.class == class && registration_of(g, &r.id).is_none())
            .collect();
        if unlisted.is_empty() {
            continue;
        }
        notes.push(format!(
            "RESERVED ({class}: {} rows, no registration; refusal not run)",
            unlisted.len()
        ));
        if unlisted.iter().any(|r| linear_expect(r) == Expect::Solve) {
            errs.push(format!(
                "{class}: rows expected to solve and no registration lists them"
            ));
        }
    }
    for h in g.registrations.iter().filter(|h| !h.resulted) {
        let solve = g
            .rows
            .iter()
            .filter(|r| h.rows.contains(&r.id))
            .any(|r| linear_expect(r) == Expect::Solve);
        let id = &h.id;
        match (solve, one_run == Some(id.as_str())) {
            (false, false) => notes.push(format!("DEFERRED ({id}: refusal not run)")),
            (false, true) => errs.push(format!(
                "{id}'s rows are expected to refuse; there is nothing to run"
            )),
            (true, false) => errs.push(format!(
                "{id} awaits its one run (HALLEN_GATE_ONE_RUN={id}); its rows were not run"
            )),
            (true, true) => {
                if let Some(why) = h.incomplete() {
                    errs.push(format!("{id}: {why}; its rows were not run"));
                }
            }
        }
    }
    if let Some(id) = one_run {
        if !g.registrations.iter().any(|h| h.id == id && !h.resulted) {
            errs.push(format!(
                "HALLEN_GATE_ONE_RUN={id:?} names no registration without a result"
            ));
        }
    }
    (notes, errs)
}

/// A registration's one run beside its derived prediction (PR 9 spec §15.17, §16): every
/// solved row of a registration without a result, against the value written before the run.
/// The distances to print, and those that are errors: beyond the row's tolerance, where the
/// prediction binds. Once the result is committed `baseline-linear.json` pins the rows.
fn derived_check(g: &Gate, lin: &BTreeMap<String, C>) -> (Vec<String>, Vec<String>) {
    let (mut notes, mut errs) = (Vec::new(), Vec::new());
    for h in g.registrations.iter().filter(|h| !h.resulted) {
        let Some(d) = &h.derived else { continue };
        for id in h.rows.iter().filter(|r| lin.contains_key(*r)) {
            let (Some(tol), Some(want)) = (d.tolerance_rel.get(id), d.values.get(id)) else {
                errs.push(format!(
                    "{id}: solved while {}'s prediction is incomplete",
                    h.id
                ));
                continue;
            };
            let off = (lin[id] - want).norm() / want.norm();
            let line = format!(
                "{id}: {} is {off:.3e} of its size from {}'s derived {want}, tolerance {tol:.1e}",
                lin[id], h.id
            );
            if d.binds() && (off > *tol || off.is_nan()) {
                errs.push(line);
            } else {
                let how = if d.binds() { "within" } else { "reported only" };
                notes.push(format!("{line} ({how})"));
            }
        }
    }
    (notes, errs)
}

/// The rows the linear pass must return a value for: those it runs whose outcome
/// table says `Solve`.
fn linear_must_solve(g: &Gate, defer: bool, one_run: Option<&str>) -> BTreeSet<String> {
    linear_pass_rows(g, defer, one_run)
        .into_iter()
        .filter(|r| linear_expect(r) == Expect::Solve)
        .map(|r| r.id.clone())
        .collect()
}

/// `HALLEN_GATE_VALUES=<path>`: both passes' Z at full precision, as JSON.
fn write_values(pulse: &BTreeMap<String, Obs>, linear: &BTreeMap<String, Obs>) {
    let Ok(path) = std::env::var("HALLEN_GATE_VALUES") else {
        return;
    };
    let mut rows = serde_json::Map::new();
    for (id, p) in pulse {
        rows.insert(
            id.clone(),
            serde_json::json!({
                "pulse": [p.value.re, p.value.im],
                "linear": linear.get(id).map(|o| [o.value.re, o.value.im]),
            }),
        );
    }
    let text = serde_json::to_string_pretty(&serde_json::json!({ "rows": rows })).expect("json");
    std::fs::write(&path, text + "\n").unwrap_or_else(|e| panic!("write {path}: {e}"));
}

// ---------------------------------------------------------------------------
// The baseline check (spec §5)

fn baseline_errors(
    g: &Gate,
    rows: &[&Row],
    base: &BTreeMap<String, Obs>,
    live: &BTreeMap<String, Obs>,
) -> Vec<String> {
    let mut errs = Vec::new();
    for row in rows {
        let (Some(b), Some(l)) = (base.get(&row.id), live.get(&row.id)) else {
            errs.push(format!("{}: missing from the baseline or the run", row.id));
            continue;
        };
        let current = g.refs[&row.id].observe.is_some();
        let tol = if current {
            2e-6 * b.value.norm()
        } else {
            1e-6 + 1e-9 * b.value.norm()
        };
        let dv = (l.value - b.value).norm();
        if dv > tol || dv.is_nan() {
            errs.push(format!(
                "{}: {} against the baseline's {} ({dv:.3e} apart, tolerance {tol:.3e})",
                row.id, l.value, b.value
            ));
        }
        if l.route != b.route {
            errs.push(format!(
                "{}: route {} against the baseline's {}",
                row.id, l.route, b.route
            ));
        }
        if l.scope_out != b.scope_out {
            errs.push(format!("{}: scope changed (out = {})", row.id, l.scope_out));
        }
        if l.stderr != b.stderr {
            errs.push(format!(
                "{}: stderr {:?} against the baseline's {:?}",
                row.id, l.stderr, b.stderr
            ));
        }
    }
    errs
}

// ---------------------------------------------------------------------------
// The judge (spec §6.2, §6.3, §7)

#[derive(Clone, Debug, PartialEq)]
enum Class {
    NoLimit,
    NoReference,
    OutOfScope,
    Unsettled,
    Reported(String),
    Judged,
}

impl Class {
    fn label(&self) -> String {
        match self {
            Class::NoLimit => "NO-LIMIT".into(),
            Class::NoReference => "NO-REF".into(),
            Class::OutOfScope => "OUT".into(),
            Class::Unsettled => "UNSETTLED".into(),
            Class::Reported(c) => format!("REP({c})"),
            Class::Judged => "JUDGED".into(),
        }
    }
}

/// The row's class, first match wins (spec §6.2).
fn class_of(row_class: &str, fam_status: &str, has_nec: bool, scope_out: bool) -> Class {
    if fam_status == "no-limit" {
        Class::NoLimit
    } else if !has_nec {
        Class::NoReference
    } else if scope_out {
        Class::OutOfScope
    } else if fam_status == "unsettled" {
        Class::Unsettled
    } else if row_class != "straight"
        && row_class != HOLDOUT
        && !P7_CLASSES.contains(&row_class)
        && row_class != P8_CLASS
        && !P9_CLASSES.contains(&row_class)
    {
        Class::Reported(row_class.to_string())
    } else {
        Class::Judged
    }
}

/// The scope controls (v2.1 §1.6): the harness never computes scope, so the two
/// pinned rows must read it from fnec's warning the right way round.
fn scope_controls(scope_out: &BTreeMap<String, bool>) -> Result<(), String> {
    match (
        scope_out.get(SCOPE_OUT_CONTROL),
        scope_out.get(SCOPE_IN_CONTROL),
    ) {
        (Some(true), Some(false)) => Ok(()),
        (o, i) => Err(format!(
            "scope controls: {SCOPE_OUT_CONTROL} warned = {o:?} (must be true), \
             {SCOPE_IN_CONTROL} warned = {i:?} (must be false)"
        )),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Required,
    Optional,
    None,
}

/// The corner-definite listing state over the five points (v2.1 §1.5).
fn listing_state(deltas: &[f64]) -> State {
    if deltas.iter().all(|d| *d > 0.0) {
        State::Required
    } else if deltas.iter().any(|d| *d > 0.0) {
        State::Optional
    } else {
        State::None
    }
}

/// The outcome of one (row, kind) on a fix subject (spec §7.3's table).
fn listing_outcome(
    id: &str,
    kind: &str,
    state: State,
    entry: Option<&Entry>,
    d_fix: f64,
) -> Result<(), String> {
    match (state, entry) {
        (State::Required, None) => Err(format!("{id}: unlisted regression ({kind})")),
        (State::None, Some(_)) => Err(format!("{id}: stale listing ({kind}), remove it")),
        (_, Some(e)) if d_fix > e.ceiling_ohm => Err(format!(
            "{id}: {kind} d_fix {d_fix:.4} above its ceiling {:.4}",
            e.ceiling_ohm
        )),
        _ => Ok(()),
    }
}

#[derive(Clone, Debug)]
struct Verdict {
    id: String,
    lf: String,
    class: Class,
    flags: Vec<String>,
    d_nec: Option<f64>,
    d_main: Option<f64>,
    d_fix: Option<f64>,
    two_u: f64,
    e: [Option<f64>; 3],
    g: Option<f64>,
    /// (clause, failed): only the clauses evaluated.
    clauses: Vec<(&'static str, bool)>,
    /// (kind, min, max, state) of d_fix(z) − d_x(z) over the five points.
    listing: Vec<(&'static str, f64, f64, State)>,
    low_power: bool,
}

impl Verdict {
    fn failed(&self) -> bool {
        self.clauses.iter().any(|(_, f)| *f)
    }
    fn fails(&self, clause: &str) -> Option<bool> {
        self.clauses
            .iter()
            .find(|(c, _)| *c == clause)
            .map(|(_, f)| *f)
    }
}

struct Judgement {
    rows: Vec<Verdict>,
    red: Vec<Red>,
    failures: Vec<String>,
}

struct Subject<'a> {
    values: &'a BTreeMap<String, C>,
    is_fix: bool,
    /// The rows a fix subject must carry a value for ([`linear_must_solve`]); a claimed
    /// one without a value is a failure (PR 7 spec §4.2 item 5). `None`: no such rows.
    must_have: Option<&'a BTreeSet<String>>,
}

/// G's error against the limit, e = Re(1/Z) / Re(1/Z∞) − 1.
fn g_err(z: C, zi: C) -> f64 {
    (1.0 / z).re / (1.0 / zi).re - 1.0
}

/// C4′ (user decision 1, 2026-12-20, after measurement M; review-M §3): a definite
/// flip of G's error between main and the fix fails only when nec2c's own error on
/// the deck is definite AND the fix lands on the side opposite to it. Where nec2c's
/// error cannot be told from zero there is no side to overshoot, and C4′ passes.
/// Arguments are the definite errors (None: within ±g).
fn c4_fails(en: Option<f64>, em: Option<f64>, ef: Option<f64>) -> bool {
    let flip = matches!((em, ef), (Some(a), Some(b)) if a.signum() != b.signum());
    let opposite_nec = matches!((en, ef), (Some(a), Some(b)) if a.signum() != b.signum());
    flip && opposite_nec
}

/// Whether a `waives_c1` entry may lift C1 on a row (user decision 2, 2026-12-20,
/// after measurement M; review-M §3): the row is C1-red in the committed
/// `expected-red.toml`, the fix is closer to the limit than main at all five
/// points of the estimator box (judged on the subject's values, not a stored
/// claim), and d_fix is within the entry's ceiling.
fn c1_waiver(
    id: &str,
    e: &Entry,
    in_expected_red: bool,
    closer_everywhere: bool,
    d_fix: f64,
) -> Result<(), String> {
    if !in_expected_red {
        Err(format!(
            "{id}: waives_c1 on a row that is not C1-red in expected-red.toml"
        ))
    } else if !closer_everywhere {
        Err(format!(
            "{id}: waives_c1 but the fix is not closer to the limit than main at all five points"
        ))
    } else if d_fix > e.ceiling_ohm {
        Err(format!(
            "{id}: waives_c1 but d_fix {d_fix:.4} is above its ceiling {:.4}",
            e.ceiling_ohm
        ))
    } else {
        Ok(())
    }
}

fn definite(e: Option<f64>, g: Option<f64>) -> Option<f64> {
    match (e, g) {
        (Some(e), Some(g)) if e.abs() > g => Some(e),
        _ => None,
    }
}

/// The judge: one pure function of the rows, limits, references, main values,
/// subject values, claimed rows and exceptions.
fn judge(
    g: &Gate,
    scope_out: &BTreeMap<String, bool>,
    main: &BTreeMap<String, C>,
    subj: &Subject,
    claimed: &BTreeSet<String>,
) -> Judgement {
    let mut rows = Vec::new();
    let mut red = Vec::new();
    let mut failures = Vec::new();
    let judged_ids: BTreeSet<&str> = g.rows.iter().map(|r| r.id.as_str()).collect();
    for row in &g.rows {
        let r = &g.refs[&row.id];
        let lf = r.limit_family.clone();
        let fam = &g.fams[&lf];
        let class = class_of(
            &row.class,
            &fam.status,
            r.nec.is_some() && no_reference(row).is_none(),
            scope_out.get(&row.id).copied().unwrap_or(false),
        );
        let has_limit = fam.status != "no-limit";
        let norm = if fam.current { fam.z.norm() } else { 1.0 };
        let dist = |x: C, z: C| (x - z).norm() / norm;
        let two_u = 2.0 * fam.u;
        let d_nec = if has_limit {
            r.nec.map(|x| dist(x, fam.z))
        } else {
            None
        };
        let d_main = if has_limit {
            main.get(&row.id).map(|x| dist(*x, fam.z))
        } else {
            None
        };
        let fix = subj.values.get(&row.id).copied();
        // Without a value every clause below is skipped, C3 included (PR 7 spec §4.2
        // item 5): a claimed row the subject must solve is failed here instead.
        if subj.is_fix
            && fix.is_none()
            && claimed.contains(&row.id)
            && subj.must_have.is_some_and(|m| m.contains(&row.id))
        {
            failures.push(format!(
                "claimed {}: the linear pass must solve it and has no value for it",
                row.id
            ));
        }
        let d_fix = if has_limit {
            fix.map(|x| dist(x, fam.z))
        } else {
            None
        };
        let mut flags = Vec::new();
        let low_power = matches!(d_main, Some(dm) if two_u > dm / 2.0);
        if row.class == HOLDOUT {
            flags.push("HOLDOUT".to_string());
        }
        // Every registration allows `waives_c2` on LOW-POWER rows only (PR 6 spec §3,
        // PR 7 spec §6 item 3).
        if registered(row) && subj.is_fix && !low_power {
            for e in g
                .exceptions
                .iter()
                .filter(|e| e.deck == row.id && e.waives_c2)
            {
                failures.push(format!(
                    "{}: waives_c2 on a registered row that is not LOW-POWER",
                    e.deck
                ));
            }
        }
        if class == Class::Judged {
            if low_power {
                flags.push("LOW-POWER".to_string());
            }
            flags.extend(
                fam.flags
                    .iter()
                    .filter(|f| f.starts_with("SHORT-LADDER"))
                    .cloned(),
            );
        }
        let e_of = |x: Option<C>| {
            if fam.current || !has_limit {
                None
            } else {
                x.map(|x| g_err(x, fam.z))
            }
        };
        let e = [e_of(r.nec), e_of(main.get(&row.id).copied()), e_of(fix)];
        let mut clauses = Vec::new();
        let mut listing = Vec::new();
        let entries: Vec<&Entry> = g.exceptions.iter().filter(|e| e.deck == row.id).collect();
        if let (Some(dn), Some(dm), Some(df)) = (d_nec, d_main, d_fix) {
            let pts = [
                C::new(fam.r_box[0], fam.x_box[0]),
                C::new(fam.r_box[0], fam.x_box[1]),
                C::new(fam.r_box[1], fam.x_box[0]),
                C::new(fam.r_box[1], fam.x_box[1]),
                fam.z,
            ];
            let (xf, xm, xn) = (fix.expect("fix"), main[&row.id], r.nec.expect("nec"));
            let c1_plain = df <= dn + two_u;
            let c1_entry = entries
                .iter()
                .find(|e| e.kind == "worse-than-nec2c" && e.waives_c1);
            let c1_check = c1_entry.map(|e| {
                let in_red = g.expected.as_ref().is_some_and(|(_, reds)| {
                    reds.iter().any(|x| x.deck == row.id && x.clause == "C1")
                });
                let closer = pts.iter().all(|z| dist(xf, *z) < dist(xm, *z));
                c1_waiver(&row.id, e, in_red, closer, df)
            });
            // An exception is approved for the fix subject: it judges no other one (the
            // pulse pass, nec2c or the ladder top as subject).
            let c1_waived = subj.is_fix && matches!(c1_check, Some(Ok(())));
            clauses.push(("C1", !c1_plain && !c1_waived));
            if class == Class::Judged && subj.is_fix {
                if let Some(Err(m)) = &c1_check {
                    failures.push(m.clone());
                }
                if c1_entry.is_some() && c1_plain {
                    failures.push(format!(
                        "{}: waives_c1 is stale: C1 passes without it",
                        row.id
                    ));
                }
            }
            let waiver = entries
                .iter()
                .find(|e| e.kind == "worse-than-main" && e.waives_c2);
            let c2_plain = df <= dm + two_u;
            let c2 = c2_plain || (subj.is_fix && waiver.is_some_and(|w| df <= w.ceiling_ohm));
            clauses.push(("C2", !c2));
            if subj.is_fix && claimed.contains(&row.id) {
                clauses.push(("C3", dm - df <= two_u));
            }
            if !fam.current {
                let (en, em, ef) = (
                    definite(e[0], fam.g),
                    definite(e[1], fam.g),
                    definite(e[2], fam.g),
                );
                clauses.push(("C4'", c4_fails(en, em, ef)));
            }
            // The listing: d_fix(z) − d_x(z) over the four corners and the centre.
            for (kind, other) in [("worse-than-main", xm), ("worse-than-nec2c", xn)] {
                let deltas: Vec<f64> = pts.iter().map(|z| dist(xf, *z) - dist(other, *z)).collect();
                let lo = deltas.iter().copied().fold(f64::INFINITY, f64::min);
                let hi = deltas.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                listing.push((kind, lo, hi, listing_state(&deltas)));
            }
            if class == Class::Judged && subj.is_fix {
                for (kind, _, _, state) in &listing {
                    let entry = entries.iter().find(|e| e.kind == *kind).copied();
                    if let Err(m) = listing_outcome(&row.id, kind, *state, entry, df) {
                        failures.push(m);
                    }
                }
                for e in &entries {
                    if e.waives_c2 && c2_plain {
                        failures.push(format!(
                            "{}: waives_c2 is stale: C2 passes without it",
                            row.id
                        ));
                    }
                    let (pin, want) = if e.kind == "worse-than-main" {
                        (e.main_ohm, dm)
                    } else {
                        (e.nec_ohm, dn)
                    };
                    if !matches!(pin, Some(p) if (p - want).abs() <= pin_tol(fam.current)) {
                        failures.push(format!(
                            "{}: {} pins {pin:?}, the centre distance is {want:.6}",
                            row.id, e.kind
                        ));
                    }
                    let u_tol = if fam.current { PIN_TOL_REL } else { 1e-3 };
                    if (e.u_ohm - fam.u).abs() > u_tol || e.u_ohm.is_nan() {
                        failures.push(format!(
                            "{}: u_ohm {} is not the family's {:.6}",
                            row.id, e.u_ohm, fam.u
                        ));
                    }
                }
            }
            if class == Class::Judged {
                for (clause, failed) in &clauses {
                    if *failed {
                        let bound = match *clause {
                            "C1" => dn + two_u,
                            "C2" => dm + two_u,
                            "C3" => dm - two_u,
                            _ => f64::NAN,
                        };
                        red.push(Red {
                            deck: row.id.clone(),
                            clause: clause.to_string(),
                            d: df,
                            bound,
                        });
                    }
                }
            }
        }
        rows.push(Verdict {
            id: row.id.clone(),
            lf,
            class,
            flags,
            d_nec,
            d_main,
            d_fix,
            two_u,
            e,
            g: fam.g,
            clauses,
            listing,
            low_power,
        });
    }
    // Entry validation that does not depend on a row's numbers.
    if subj.is_fix {
        let mut seen = BTreeSet::new();
        for e in &g.exceptions {
            let judged = rows
                .iter()
                .any(|v| v.id == e.deck && v.class == Class::Judged);
            if !judged_ids.contains(e.deck.as_str()) || !judged {
                failures.push(format!(
                    "{}: an exception on a row that is not JUDGED",
                    e.deck
                ));
            }
            if !seen.insert((e.deck.clone(), e.kind.clone())) {
                failures.push(format!("{}: two entries of kind {}", e.deck, e.kind));
            }
            if e.kind != "worse-than-main" && e.kind != "worse-than-nec2c" {
                failures.push(format!("{}: unknown kind {:?}", e.deck, e.kind));
            }
            if e.waives_c2 && e.kind != "worse-than-main" {
                failures.push(format!("{}: waives_c2 on a {} entry", e.deck, e.kind));
            }
            if e.waives_c1 && e.kind != "worse-than-nec2c" {
                failures.push(format!("{}: waives_c1 on a {} entry", e.deck, e.kind));
            }
            if e.ceiling_ohm.is_nan() || e.measured_ohm.is_nan() || e.ceiling_ohm < e.measured_ohm {
                failures.push(format!(
                    "{}: ceiling {} below measured {}",
                    e.deck, e.ceiling_ohm, e.measured_ohm
                ));
            }
            if e.approved.trim().is_empty() || e.ledger.trim().is_empty() {
                failures.push(format!(
                    "{}: an entry needs `approved` and `ledger`",
                    e.deck
                ));
            }
            if g.rows.iter().any(|r| r.id == e.deck && registered(r)) {
                if let Err(m) =
                    registered_entry_date(&e.deck, &e.approved, registration_of(g, &e.deck))
                {
                    failures.push(m);
                }
            }
        }
    }
    Judgement {
        rows,
        red,
        failures,
    }
}

/// An exception on a registered row must be approved on or after its registration's
/// date: `approved` starts with an ISO date `YYYY-MM-DD` not earlier than the
/// registration's `date` in `holdout.toml` (day granularity; see that file).
fn registered_entry_date(id: &str, approved: &str, h: Option<&Registration>) -> Result<(), String> {
    let Some(h) = h else {
        return Err(format!(
            "{id}: an exception on a registered row and no registration in holdout.toml"
        ));
    };
    let day = approved.get(..10).unwrap_or_default();
    let iso = day.len() == 10
        && day.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    if !iso {
        Err(format!(
            "{id}: an exception on a registered row needs `approved` to start with its date, got {approved:?}"
        ))
    } else if day < h.date.as_str() {
        Err(format!(
            "{id}: an exception on a registered row approved {day}, before the prediction {} of {}",
            h.id, h.date
        ))
    } else {
        Ok(())
    }
}

/// Whether the pulse basis is no farther from the limit on a T27 row than on its U
/// twin at the same mesh (PR 8 spec §5.3, user decision D2 (d) of 2026-12-23). There
/// pulse's tip error cancels part of its smooth-wire error, and C3, a clause on
/// distance, would ask the repair of the tip to beat that cancellation.
///
/// Variant T27 only. Of the rows claimed before this rule none is excluded by it, but
/// nine T9 and O27 rows also have pulse closer than their U twin: F1.T9 and F1.O27 at
/// n11, n15, n21 and n31, and H1.T9.n31. They were claimed before and stay claimed.
fn t27_not_above_its_u_twin(j: &Judgement, row: &Row) -> bool {
    if row.variant != "T27" {
        return false;
    }
    let d = |id: &str| {
        j.rows
            .iter()
            .find(|v| v.id == id)
            .and_then(|v| v.d_main)
            .unwrap_or_else(|| panic!("{}: no pulse distance for {id}", row.id))
    };
    d(&row.id) <= d(&row.id.replacen(".T27.", ".U.", 1))
}

/// The claimed rows the rule gives (spec §7.2), with their ledger rows.
fn claimed_by_rule(g: &Gate, j: &Judgement) -> BTreeMap<String, String> {
    let fam_of: BTreeMap<&str, &Row> = g.rows.iter().map(|r| (r.id.as_str(), r)).collect();
    j.rows
        .iter()
        .filter(|v| {
            let r = fam_of[v.id.as_str()];
            (CLAIMABLE_FAMILIES.contains(&r.family.as_str()) || r.class == HOLDOUT)
                && CLAIMABLE.contains(&r.variant.as_str())
                && v.class == Class::Judged
                && !v.low_power
                && !NOT_CLAIMED.contains(&v.id.as_str())
                && !t27_not_above_its_u_twin(j, r)
        })
        .map(|v| {
            let ledger = if fam_of[v.id.as_str()].variant == "U" {
                "FND-504"
            } else {
                "FND-505"
            };
            (v.id.clone(), ledger.to_string())
        })
        .collect()
}

fn claimed_errors(
    g: &Gate,
    rule: &BTreeMap<String, String>,
    file: &BTreeMap<String, String>,
    j: &Judgement,
) -> Vec<String> {
    let mut errs = Vec::new();
    for (id, ledger) in file {
        match rule.get(id) {
            Some(l) if l == ledger => {}
            Some(l) => errs.push(format!("claimed {id}: ledger {ledger}, the rule gives {l}")),
            None => {
                let why = j
                    .rows
                    .iter()
                    .find(|v| &v.id == id)
                    .map(|v| {
                        if v.class != Class::Judged {
                            v.class.label()
                        } else if v.low_power {
                            "LOW-POWER".into()
                        } else if NOT_CLAIMED.contains(&id.as_str()) {
                            "excluded by name".into()
                        } else if g
                            .rows
                            .iter()
                            .any(|r| &r.id == id && t27_not_above_its_u_twin(j, r))
                        {
                            "T27 with pulse no farther than its U twin".into()
                        } else {
                            "not a claimable variant".into()
                        }
                    })
                    .unwrap_or_else(|| "not a row".into());
                errs.push(format!("claimed {id}: not claimable ({why})"));
            }
        }
    }
    for id in rule.keys() {
        if !file.contains_key(id) {
            errs.push(format!(
                "{id} qualifies for the claimed list and is not on it"
            ));
        }
    }
    errs
}

fn red_errors(found: &[Red], expected: &[Red], current: &BTreeSet<String>) -> Vec<String> {
    let key = |r: &Red| (r.deck.clone(), r.clause.clone());
    let f: BTreeMap<_, _> = found.iter().map(|r| (key(r), r)).collect();
    let e: BTreeMap<_, _> = expected.iter().map(|r| (key(r), r)).collect();
    let mut errs = Vec::new();
    for (k, r) in &f {
        match e.get(k) {
            None => errs.push(format!(
                "new red row {} {}: d {:.6} > bound {:.6}",
                k.0, k.1, r.d, r.bound
            )),
            Some(x) => {
                let tol = pin_tol(current.contains(&k.0));
                if (x.d - r.d).abs() > tol || (x.bound - r.bound).abs() > tol {
                    errs.push(format!(
                        "{} {}: d {:.6} bound {:.6}, expected-red.toml says {} and {}",
                        k.0, k.1, r.d, r.bound, x.d, x.bound
                    ));
                }
            }
        }
    }
    for k in e.keys() {
        if !f.contains_key(k) {
            errs.push(format!(
                "{} {} turned green without a change to expected-red.toml",
                k.0, k.1
            ));
        }
    }
    errs
}

// ---------------------------------------------------------------------------
// The report (spec §6.4)

fn opt(v: Option<f64>, w: usize, p: usize) -> String {
    match v {
        Some(x) => format!("{x:>w$.p$}"),
        None => format!("{:>w$}", "—"),
    }
}

/// The lines the report adds on the rows [`no_reference`] names: the reason, and pulse's
/// distance to nec2c's limit under each of its two finite-ground models, with the fix's
/// where the subject has one.
fn no_reference_lines(g: &Gate, values: &BTreeMap<String, C>) -> Vec<String> {
    let rows: Vec<&Row> = g
        .rows
        .iter()
        .filter(|r| no_reference(r).is_some())
        .collect();
    let mut out: Vec<String> = rows
        .first()
        .and_then(|r| no_reference(r))
        .map(|why| format!("  no reference: {why}"))
        .into_iter()
        .collect();
    let base = g.baseline.as_ref().map(|b| &b.rows);
    for r in rows {
        for (lf, model) in [("F14", "GN 2"), ("F14r", "GN 0")] {
            let fam = &g.fams[lf];
            let of = |x: Option<C>| match x {
                Some(x) => {
                    let d = (x - fam.z).norm();
                    format!("{d:.4} Ω = {:.1} u", d / fam.u)
                }
                None => "—".into(),
            };
            out.push(format!(
                "  {} to nec2c {model} ({lf}): main {}, subject {}; not enforced",
                r.id,
                of(base.and_then(|b| b.get(&r.id)).map(|o| o.value)),
                of(values.get(&r.id).copied())
            ));
        }
    }
    out
}

fn report(g: &Gate, j: &Judgement, subject: &str, values: &BTreeMap<String, C>) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "Hallén gate report, subject {subject}");
    let mut by_fam: BTreeMap<String, Vec<&Verdict>> = BTreeMap::new();
    let order: Vec<String> = {
        let mut o: Vec<String> = Vec::new();
        for r in &g.rows {
            if !o.contains(&r.family) {
                o.push(r.family.clone());
            }
        }
        o
    };
    let fam_of: BTreeMap<&str, &str> = g
        .rows
        .iter()
        .map(|r| (r.id.as_str(), r.family.as_str()))
        .collect();
    for v in &j.rows {
        by_fam
            .entry(fam_of[v.id.as_str()].to_string())
            .or_default()
            .push(v);
    }
    for f in &order {
        let vs = &by_fam[f];
        let lf = &vs[0].lf;
        let fam = &g.fams[lf];
        if fam.status == "no-limit" {
            let _ = writeln!(s, "\n{f}  no-limit");
        } else {
            let unit = if fam.current { "rel" } else { "Ω" };
            let _ = writeln!(
                s,
                "\n{f}  {}{}  Z∞ {:.4} {:+.4}j  u {:.4} {unit}  2u {:.4}  g {}  {}",
                fam.status,
                if lf != f {
                    format!(" (limit of {lf})")
                } else {
                    String::new()
                },
                fam.z.re,
                fam.z.im,
                fam.u,
                2.0 * fam.u,
                fam.g
                    .map(|g| format!("{:.2} %", 100.0 * g))
                    .unwrap_or_else(|| "—".into()),
                fam.flags.join(",")
            );
        }
        let _ = writeln!(
            s,
            "{:<18} {:<16} {:>8} {:>8} {:>8} {:>8} {:<6} {:>7} {:>7} {:>7}  vs main (corners) | vs nec2c (corners)",
            "row", "class", "d_nec", "d_main", "d_fix", "bound", "C1", "e_nec%", "e_main%", "e_fix%"
        );
        // A distance relative to a current needs one digit more.
        let (dp, lp) = if fam.current { (5, 5) } else { (4, 3) };
        for v in vs {
            let bound = v.d_nec.map(|d| d + v.two_u);
            let c1 = match v.fails("C1") {
                None => String::new(),
                Some(f) => {
                    let word = if f { "red" } else { "green" };
                    if v.class == Class::Judged {
                        if f {
                            "RED".into()
                        } else {
                            "green".into()
                        }
                    } else {
                        format!("({word})")
                    }
                }
            };
            let other: Vec<String> = v
                .clauses
                .iter()
                .filter(|(c, f)| *c != "C1" && *f)
                .map(|(c, _)| format!("{c} RED"))
                .collect();
            let ep = |i: usize| match v.e[i] {
                Some(e) => {
                    let star = if definite(Some(e), v.g).is_some() {
                        "*"
                    } else {
                        " "
                    };
                    format!("{:>+6.2}{star}", 100.0 * e)
                }
                None => format!("{:>7}", "—"),
            };
            let lst = v
                .listing
                .iter()
                .map(|(_, lo, hi, st)| format!("{lo:+.lp$} … {hi:+.lp$} {st:?}"))
                .collect::<Vec<_>>()
                .join(" | ");
            let mut class = v.class.label();
            for f in &v.flags {
                class.push(' ');
                class.push_str(match f.as_str() {
                    "LOW-POWER" => "LP",
                    "HOLDOUT" => "HO",
                    _ => "SL",
                });
            }
            let _ = writeln!(
                s,
                "{:<18} {:<16} {} {} {} {} {:<6} {} {} {}  {} {}",
                v.id,
                class,
                opt(v.d_nec, 8, dp),
                opt(v.d_main, 8, dp),
                opt(v.d_fix, 8, dp),
                opt(bound, 8, dp),
                c1,
                ep(0),
                ep(1),
                ep(2),
                lst,
                other.join(" ")
            );
        }
        if f == "S" {
            // Class S: e over the five points (decision 4 of v2.1 needs it).
            let fam = &g.fams["S"];
            for v in vs {
                let pts = [
                    C::new(fam.r_box[0], fam.x_box[0]),
                    C::new(fam.r_box[0], fam.x_box[1]),
                    C::new(fam.r_box[1], fam.x_box[0]),
                    C::new(fam.r_box[1], fam.x_box[1]),
                    fam.z,
                ];
                let r = &g.refs[&v.id];
                let range = |x: Option<C>| -> String {
                    match x {
                        None => "—".into(),
                        Some(x) => {
                            let es: Vec<f64> = pts.iter().map(|z| 100.0 * g_err(x, *z)).collect();
                            let lo = es.iter().copied().fold(f64::INFINITY, f64::min);
                            let hi = es.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                            format!("{lo:+.1} … {hi:+.1} %")
                        }
                    }
                };
                let zm = g
                    .baseline
                    .as_ref()
                    .and_then(|b| b.rows.get(&v.id))
                    .map(|o| o.value);
                let _ = writeln!(
                    s,
                    "  {} e over the five points: main {}, nec2c {}",
                    v.id,
                    range(zm),
                    range(r.nec)
                );
            }
        }
        if f == "F14" {
            if let (Some(a), Some(b)) = (g.fams.get("F14"), g.fams.get("F14r")) {
                let _ = writeln!(
                    s,
                    "  model gap |Z∞(F14) − Z∞(F14r)| = {:.3} Ω (nec2c's GN 2 against its GN 0)",
                    (a.z - b.z).norm()
                );
            }
            for l in no_reference_lines(g, values) {
                let _ = writeln!(s, "{l}");
            }
        }
    }
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for v in &j.rows {
        *count.entry(v.class.label()).or_default() += 1;
    }
    let shadow_red = j
        .rows
        .iter()
        .filter(|v| v.class != Class::Judged && v.failed())
        .count();
    let lp = j
        .rows
        .iter()
        .filter(|v| v.flags.iter().any(|f| f == "LOW-POWER"))
        .count();
    let _ = writeln!(s, "\nTotals: {} rows", j.rows.len());
    for (k, n) in &count {
        let _ = writeln!(s, "  {k:<24} {n}");
    }
    let mut red_fams: BTreeMap<&str, usize> = BTreeMap::new();
    for r in &j.red {
        *red_fams.entry(fam_of[r.deck.as_str()]).or_default() += 1;
    }
    let _ = writeln!(
        s,
        "  red {} ({}), shadow-red {shadow_red}, LOW-POWER {lp}, claimed {}",
        j.red.len(),
        red_fams
            .iter()
            .map(|(f, n)| format!("{f}: {n}"))
            .collect::<Vec<_>>()
            .join(", "),
        g.claimed.as_ref().map(BTreeMap::len).unwrap_or(0)
    );
    let ho: Vec<&Verdict> = j
        .rows
        .iter()
        .filter(|v| v.flags.iter().any(|f| f == "HOLDOUT"))
        .collect();
    if !ho.is_empty() {
        let _ = writeln!(
            s,
            "  holdout {} rows ({} JUDGED), red {}: {}",
            ho.len(),
            ho.iter().filter(|v| v.class == Class::Judged).count(),
            j.red
                .iter()
                .filter(|r| ho.iter().any(|v| v.id == r.deck))
                .count(),
            g.registrations
                .iter()
                .find(|h| h.family.is_some())
                .map(|h| format!("prediction of {} in holdout.toml", h.date))
                .unwrap_or_else(|| "NO holdout.toml".into())
        );
    }
    for m in &j.failures {
        let _ = writeln!(s, "  FAIL {m}");
    }
    s
}

// ---------------------------------------------------------------------------
// Writers for the bless modes

fn utc_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil from days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// The commit a baseline is captured at (`HALLEN_GATE_BASELINE_COMMIT`) and the binary's
/// version. Panics unless the binary was built from a clean commit.
fn capture_identity() -> (String, String) {
    let commit = std::env::var("HALLEN_GATE_BASELINE_COMMIT")
        .expect("HALLEN_GATE_BASELINE_COMMIT=<the commit the binary is built from>");
    let v = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .arg("--version")
        .output()
        .expect("fnec --version");
    let version = String::from_utf8_lossy(&v.stdout).trim().to_string();
    assert!(
        !version.ends_with("-dirty)") && !version.ends_with("(unknown)"),
        "refusing to capture a baseline from `{version}`: build from a clean commit"
    );
    (commit, version)
}

fn baseline_row(o: &Obs) -> serde_json::Value {
    serde_json::json!({
        "value": [o.value.re, o.value.im],
        "route": o.route,
        "scope": if o.scope_out { "out" } else { "in" },
        "stderr": o.stderr,
    })
}

fn write_doc(file: &str, doc: &serde_json::Value) {
    let text = serde_json::to_string_pretty(doc).expect("json") + "\n";
    std::fs::write(data_dir().join(file), text).unwrap_or_else(|e| panic!("write {file}: {e}"));
}

fn write_baseline(g: &Gate, live: &BTreeMap<String, Obs>, file: &str) {
    let (commit, version) = capture_identity();
    let rows: serde_json::Map<String, serde_json::Value> = g
        .rows
        .iter()
        .filter_map(|r| Some((r.id.clone(), baseline_row(live.get(&r.id)?))))
        .collect();
    write_doc(
        file,
        &serde_json::json!({
            "schema": 1,
            "commit": commit,
            "fnec_version": version,
            "captured_utc": utc_now(),
            "rows": rows,
        }),
    );
}

/// Adds the rows `baseline.json` lacks, each with the commit, version and time of its own
/// capture, and leaves the others as they are: a family added later does not move
/// d_main of the rows judged before it.
fn add_to_baseline(g: &Gate, live: &BTreeMap<String, Obs>) -> usize {
    let (commit, version) = capture_identity();
    let mut doc = json(&data_dir().join("baseline.json"));
    let rows = doc["rows"].as_object_mut().expect("rows");
    let mut n = 0;
    for row in g.rows.iter().filter(|r| live.contains_key(&r.id)) {
        if rows.contains_key(&row.id) {
            continue;
        }
        let mut entry = baseline_row(&live[&row.id]);
        entry["commit"] = commit.clone().into();
        entry["fnec_version"] = version.clone().into();
        entry["captured_utc"] = utc_now().into();
        rows.insert(row.id.clone(), entry);
        n += 1;
    }
    write_doc("baseline.json", &doc);
    n
}

fn write_expected_red(commit: &str, red: &[Red], current: &BTreeSet<String>) {
    let mut s = String::from(
        "# The pulse basis's red set on the Hallén gate (FND-504/505). Written by\n\
         # HALLEN_GATE_BLESS=expected-red; the diff is the review. d_ohm is d_fix and\n\
         # bound_ohm the clause's bound (C1: d_nec + 2u), compared to 0.006. On F11's rows,\n\
         # read at a current, both are fractions of the limit's size, compared to 6e-6.\n",
    );
    let _ = writeln!(
        s,
        "schema = 1\nsubject = \"pulse\"\nbaseline_commit = \"{commit}\""
    );
    for r in red {
        let p = if current.contains(&r.deck) { 6 } else { 2 };
        let _ = write!(
            s,
            "\n[[red]]\ndeck = \"{}\"\nclause = \"{}\"\nd_ohm = {:.p$}\nbound_ohm = {:.p$}\n",
            r.deck, r.clause, r.d, r.bound
        );
    }
    std::fs::write(data_dir().join("expected-red.toml"), s).expect("write expected-red.toml");
}

fn write_claimed(claimed: &BTreeMap<String, String>, g: &Gate) {
    let mut s = String::from(
        "# The pre-registered claimed-fix list (design v2.1 sec. 3; PR 3 spec sec. 7.2): variants\n\
         # U, T9, T27, T100, O9, O27 of F1, F2, F9a, F9b, F10 (from PR 7a, PR 7 spec sec. 4.3),\n\
         # F15L, F15U, F15Z, F15V (from PR 8a, PR 8 spec sec. 5.3), F11 to F14, DA-y, DA-n\n\
         # (from PR 9a, PR 9 spec sec. 6.3 and 15.10), F16 (from PR 9g; F16.U.s3 excluded by\n\
         # name, decision U6) and the holdout (class holdout) that are JUDGED and not LOW-POWER on the pulse baseline, less a T27 row on\n\
         # which pulse is no farther from the limit than on its U twin at the same mesh (user\n\
         # decision D2 (d) of 2026-12-23): it drops F15Z.T27.s1 and F15V.T27.s1. The exclusion\n\
         # is scoped to T27: nine T9/O27 rows also have pulse closer than their U twin (F1.T9\n\
         # and F1.O27 at n11, n15, n21, n31; H1.T9.n31); they were claimed before this rule and\n\
         # stay claimed. C3 (d_main - d_fix > 2u) is evaluated on them for a fix subject.\n\
         # Written by HALLEN_GATE_BLESS=claimed.\n",
    );
    let _ = writeln!(s, "schema = 1");
    for row in &g.rows {
        if let Some(l) = claimed.get(&row.id) {
            let _ = write!(
                s,
                "\n[[claimed]]\ndeck = \"{}\"\nledger = \"{l}\"\n",
                row.id
            );
        }
    }
    std::fs::write(data_dir().join("claimed.toml"), s).expect("write claimed.toml");
}

// ---------------------------------------------------------------------------
// Shared pieces of the pure tests

fn base_values(g: &Gate) -> (BTreeMap<String, C>, BTreeMap<String, bool>) {
    let b = g.baseline.as_ref().expect("baseline.json is committed");
    (
        b.rows.iter().map(|(k, o)| (k.clone(), o.value)).collect(),
        b.rows
            .iter()
            .map(|(k, o)| (k.clone(), o.scope_out))
            .collect(),
    )
}

fn claimed_set(g: &Gate) -> BTreeSet<String> {
    g.claimed
        .as_ref()
        .map(|c| c.keys().cloned().collect())
        .unwrap_or_default()
}

fn current_rows(g: &Gate) -> BTreeSet<String> {
    g.refs
        .iter()
        .filter(|(_, r)| r.observe.is_some())
        .map(|(k, _)| k.clone())
        .collect()
}

fn all_rows(g: &Gate) -> Vec<&Row> {
    g.rows.iter().collect()
}

fn pulse_judgement(g: &Gate) -> Judgement {
    let (main, scope) = base_values(g);
    judge(
        g,
        &scope,
        &main,
        &Subject {
            values: &main,
            is_fix: false,
            must_have: None,
        },
        &claimed_set(g),
    )
}

// ---------------------------------------------------------------------------
// Test 1: the gate on the binary

#[test]
fn pulse_red_set_equals_expected_red() {
    let t0 = Instant::now();
    let g = load();
    let live = solve_all(&g);
    let solve_s = t0.elapsed().as_secs_f64();
    let scope: BTreeMap<String, bool> =
        live.iter().map(|(k, o)| (k.clone(), o.scope_out)).collect();
    scope_controls(&scope).unwrap_or_else(|e| panic!("{e}"));
    let bless = std::env::var("HALLEN_GATE_BLESS").unwrap_or_default();
    if bless == "baseline" {
        write_baseline(&g, &live, "baseline.json");
        panic!("baseline.json written; re-run without HALLEN_GATE_BLESS");
    }
    if bless == "baseline-add" {
        let n = add_to_baseline(&g, &live);
        panic!("{n} rows added to baseline.json; re-run without HALLEN_GATE_BLESS");
    }
    let base = g.baseline.as_ref().expect("baseline.json is committed");
    let errs = baseline_errors(&g, &all_rows(&g), &base.rows, &live);
    assert!(
        errs.is_empty(),
        "the pulse basis moved; re-capture the baseline in its own commit naming the cause — \
         d_main moves with it:\n{}",
        errs.join("\n")
    );
    let main: BTreeMap<String, C> = base
        .rows
        .iter()
        .map(|(k, o)| (k.clone(), o.value))
        .collect();
    let pulse: BTreeMap<String, C> = live.iter().map(|(k, o)| (k.clone(), o.value)).collect();
    let claimed = claimed_set(&g);
    let j = judge(
        &g,
        &scope,
        &main,
        &Subject {
            values: &pulse,
            is_fix: false,
            must_have: None,
        },
        &claimed,
    );
    let text = report(&g, &j, "pulse", &pulse);
    println!("{text}");
    if bless == "expected-red" {
        write_expected_red(&base.commit, &j.red, &current_rows(&g));
        panic!("expected-red.toml written; re-run without HALLEN_GATE_BLESS");
    }
    let rule = claimed_by_rule(&g, &j);
    if bless == "claimed" {
        write_claimed(&rule, &g);
        panic!("claimed.toml written; re-run without HALLEN_GATE_BLESS");
    }
    let (commit, expected) = g.expected.as_ref().expect("expected-red.toml is committed");
    assert_eq!(
        commit, &base.commit,
        "expected-red.toml's baseline_commit is not baseline.json's"
    );
    let errs = red_errors(&j.red, expected, &current_rows(&g));
    assert!(
        errs.is_empty(),
        "the red set differs from expected-red.toml:\n{}",
        errs.join("\n")
    );
    let errs = claimed_errors(
        &g,
        &rule,
        g.claimed.as_ref().expect("claimed.toml is committed"),
        &j,
    );
    assert!(errs.is_empty(), "claimed.toml:\n{}", errs.join("\n"));
    assert!(j.failures.is_empty(), "{}", j.failures.join("\n"));

    // The linear pass (PR 6), judged as a fix and always enforced.
    let defer = match std::env::var("HALLEN_GATE_HOLDOUT").as_deref() {
        Ok("defer") => true,
        Ok(other) => panic!("HALLEN_GATE_HOLDOUT={other:?}: the only value is `defer`"),
        Err(_) => false,
    };
    let one_run = std::env::var("HALLEN_GATE_ONE_RUN").ok();
    let one_run = one_run.as_deref();
    let (notes, one_run_errs) = one_run_state(&g, one_run);
    for n in &notes {
        println!("{n}");
    }
    let (lin, mut errs) = solve_linear(&g, defer, one_run);
    errs.extend(one_run_errs);
    write_values(&live, &lin);
    if bless == "baseline-linear" {
        assert!(errs.is_empty(), "linear outcomes:\n{}", errs.join("\n"));
        assert!(!defer, "a linear baseline is captured with every row");
        write_baseline(&g, &lin, "baseline-linear.json");
        panic!("baseline-linear.json written; re-run without HALLEN_GATE_BLESS");
    }
    let must = linear_must_solve(&g, defer, one_run);
    let solved: Vec<&Row> = g.rows.iter().filter(|r| must.contains(&r.id)).collect();
    // A missing pin is a failure, not a panic: the run still prints its report (the
    // holdout's one run comes before the pin is blessed, PR 6 spec §4.4).
    match g.baseline_linear.as_ref() {
        None => errs.push("baseline-linear.json is not committed".into()),
        Some(bl) => {
            errs.extend(baseline_errors(&g, &solved, &bl.rows, &lin));
            let extra: Vec<&String> = bl
                .rows
                .keys()
                .filter(|k| {
                    !g.rows
                        .iter()
                        .any(|r| &r.id == *k && linear_expect(r) == Expect::Solve)
                })
                .collect();
            if !extra.is_empty() {
                errs.push(format!(
                    "baseline-linear.json pins rows the pass does not solve: {extra:?}"
                ));
            }
        }
    }
    let values: BTreeMap<String, C> = lin.iter().map(|(k, o)| (k.clone(), o.value)).collect();
    let (notes, off) = derived_check(&g, &values);
    for n in notes {
        println!("{n}");
    }
    errs.extend(off);
    let jl = judge(
        &g,
        &scope,
        &main,
        &Subject {
            values: &values,
            is_fix: true,
            must_have: Some(&must),
        },
        &claimed,
    );
    let ltext = report(&g, &jl, "linear", &values);
    println!("{ltext}");
    if let Ok(p) = std::env::var("HALLEN_GATE_REPORT") {
        std::fs::write(&p, format!("{text}\n{ltext}")).unwrap_or_else(|e| panic!("write {p}: {e}"));
    }
    errs.extend(jl.red.iter().map(|r| {
        format!(
            "linear {} {}: d {:.4} > {:.4}",
            r.deck, r.clause, r.d, r.bound
        )
    }));
    errs.extend(jl.failures.iter().map(|f| format!("linear {f}")));
    assert!(errs.is_empty(), "the linear pass:\n{}", errs.join("\n"));
    assert!(
        !defer,
        "holdout deferred (HALLEN_GATE_HOLDOUT=defer): the linear pass skipped the \
         registered rows (H1, P7, P8, P9A, P9C, P9G, P9J, P9W), so this run cannot pass"
    );
    println!(
        "hallen_gate: {} rows solved in {solve_s:.2} s, {:.2} s in all",
        live.len(),
        t0.elapsed().as_secs_f64()
    );
}

// ---------------------------------------------------------------------------
// Tests 2-10: pure functions of the committed files

/// Test 2: nec2c's own readings as the subject are all green, and the subject path
/// reaches every JUDGED row (it cannot fail on arithmetic: d_nec ≤ d_nec + 2u).
#[test]
fn nec2c_as_subject_is_all_green() {
    let g = load();
    let (main, scope) = base_values(&g);
    let nec: BTreeMap<String, C> = g
        .refs
        .iter()
        .filter_map(|(k, r)| r.nec.map(|v| (k.clone(), v)))
        .collect();
    let j = judge(
        &g,
        &scope,
        &main,
        &Subject {
            values: &nec,
            is_fix: false,
            must_have: None,
        },
        &claimed_set(&g),
    );
    let reds: Vec<String> = j
        .rows
        .iter()
        .filter(|v| v.fails("C1") == Some(true))
        .map(|v| v.id.clone())
        .collect();
    assert!(reds.is_empty(), "nec2c as subject is red on C1: {reds:?}");
    let judged_here = j
        .rows
        .iter()
        .filter(|v| v.class == Class::Judged && v.fails("C1").is_some())
        .count();
    let judged = pulse_judgement(&g)
        .rows
        .iter()
        .filter(|v| v.class == Class::Judged)
        .count();
    assert_eq!(
        judged_here, judged,
        "the nec2c subject did not reach every JUDGED row"
    );
    println!("nec2c as subject: {judged_here} JUDGED rows, all green on C1");
}

/// Test 3: each limit family's finest ladder point as the subject is green on every
/// JUDGED row; then C1's edge on every JUDGED row.
#[test]
fn the_ladder_top_as_subject_is_all_green() {
    let g = load();
    let (main, scope) = base_values(&g);
    let top: BTreeMap<String, C> = g
        .rows
        .iter()
        .filter_map(|r| {
            let lf = &g.refs[&r.id].limit_family;
            g.fams[lf].top.map(|t| (r.id.clone(), t))
        })
        .collect();
    let j = judge(
        &g,
        &scope,
        &main,
        &Subject {
            values: &top,
            is_fix: false,
            must_have: None,
        },
        &claimed_set(&g),
    );
    let reds: Vec<String> = j
        .rows
        .iter()
        .filter(|v| v.class == Class::Judged && v.failed())
        .map(|v| format!("{} {:?}", v.id, v.clauses))
        .collect();
    assert!(reds.is_empty(), "the ladder top is red on: {reds:?}");
    let judged: Vec<&Verdict> = j.rows.iter().filter(|v| v.class == Class::Judged).collect();
    assert!(!judged.is_empty());
    for (scale, want_red) in [(0.99, false), (1.01, true)] {
        let edge: BTreeMap<String, C> = judged
            .iter()
            .map(|v| {
                let fam = &g.fams[&v.lf];
                let norm = if fam.current { fam.z.norm() } else { 1.0 };
                let b = v.d_nec.expect("d_nec") + v.two_u;
                (v.id.clone(), fam.z + C::new(scale * b * norm, 0.0))
            })
            .collect();
        let je = judge(
            &g,
            &scope,
            &main,
            &Subject {
                values: &edge,
                is_fix: false,
                must_have: None,
            },
            &claimed_set(&g),
        );
        for v in je.rows.iter().filter(|v| v.class == Class::Judged) {
            assert_eq!(
                v.fails("C1"),
                Some(want_red),
                "{} at {scale} of the bound",
                v.id
            );
        }
    }
}

/// An exception is approved for the fix subject and judges no other (PR 6; Fable's
/// review of the departure, 2026-12-22): a valid `waives_c1` and a valid
/// `waives_c2`, injected here so the pin does not depend on what
/// `exceptions.toml` holds, lift their clause when the subject is the fix and
/// leave it red when the same values are judged as any other subject.
#[test]
fn an_exception_lifts_its_clause_for_the_fix_subject_only() {
    let mut g = load();
    let (main, scope) = base_values(&g);
    g.exceptions.clear();
    let reds = g.expected.as_ref().expect("expected-red.toml").1.clone();
    let pulse = judge(
        &g,
        &scope,
        &main,
        &Subject {
            values: &main,
            is_fix: false,
            must_have: None,
        },
        &BTreeSet::new(),
    );
    // A JUDGED row of a plain family that main fails on C1, far enough out that a
    // value between it and the limit can fail C1 and still be closer than main.
    let v = pulse
        .rows
        .iter()
        .find(|v| {
            v.class == Class::Judged
                && !g.fams[&v.lf].current
                && reds.iter().any(|r| r.deck == v.id && r.clause == "C1")
                && v.d_main
                    .zip(v.d_nec)
                    .is_some_and(|(dm, dn)| dm > 2.0 * (dn + v.two_u))
        })
        .expect("a C1-red row of a plain family");
    let fam = &g.fams[&v.lf];
    let (z, xm) = (fam.z, main[&v.id]);
    let dm = (xm - z).norm();
    let entry = |kind: &str, c1: bool, c2: bool, ceiling: f64| Entry {
        deck: v.id.clone(),
        kind: kind.to_string(),
        waives_c2: c2,
        waives_c1: c1,
        main_ohm: None,
        nec_ohm: None,
        measured_ohm: ceiling - fam.u,
        ceiling_ohm: ceiling,
        u_ohm: fam.u,
        ledger: "test".to_string(),
        approved: "test".to_string(),
    };
    // C1: on the line from the limit to main, 1.25 × 2u past C1's bound.
    let c1_fix = z + (xm - z) * ((v.d_nec.expect("d_nec") + 1.25 * v.two_u) / dm);
    // C2: main moved 1.5 × 2u further from the limit.
    let c2_fix = xm + (xm - z) * (1.5 * v.two_u / dm);
    for (clause, x, e) in [
        (
            "C1",
            c1_fix,
            entry("worse-than-nec2c", true, false, (c1_fix - z).norm() + fam.u),
        ),
        (
            "C2",
            c2_fix,
            entry("worse-than-main", false, true, (c2_fix - z).norm() + fam.u),
        ),
    ] {
        let mut gw = load();
        gw.exceptions = vec![e];
        let values: BTreeMap<String, C> = [(v.id.clone(), x)].into();
        for (is_fix, want_red) in [(false, true), (true, false)] {
            let j = judge(
                &gw,
                &scope,
                &main,
                &Subject {
                    values: &values,
                    is_fix,
                    must_have: None,
                },
                &BTreeSet::new(),
            );
            let got = j.rows.iter().find(|r| r.id == v.id).expect("row");
            assert_eq!(
                got.fails(clause),
                Some(want_red),
                "{} {clause}, is_fix {is_fix}: {:?}",
                v.id,
                got.clauses
            );
        }
    }
}

/// Test 4: one reference swapped for main's value (v2.1 §4's known fail) changes the
/// red set by exactly that row.
#[test]
fn a_swapped_reference_fails_the_red_set() {
    let mut g = load();
    let (main, _) = base_values(&g);
    let row = "F1.T27.n11";
    g.refs.get_mut(row).expect("row").nec = Some(main[row]);
    let j = pulse_judgement(&g);
    let (_, expected) = g.expected.as_ref().expect("expected-red.toml");
    let errs = red_errors(&j.red, expected, &current_rows(&g));
    assert_eq!(
        errs,
        vec![format!(
            "{row} C1 turned green without a change to expected-red.toml"
        )],
        "the swap must change the red set by exactly {row}"
    );
}

/// Test 5: the scope controls can fail.
#[test]
fn the_scope_controls_can_fail() {
    let g = load();
    let (_, scope) = base_values(&g);
    assert!(scope_controls(&scope).is_ok());
    let mut a = scope.clone();
    a.insert(SCOPE_OUT_CONTROL.into(), false);
    assert!(
        scope_controls(&a).is_err(),
        "{SCOPE_OUT_CONTROL} without the warning"
    );
    let mut b = scope.clone();
    b.insert(SCOPE_IN_CONTROL.into(), true);
    assert!(
        scope_controls(&b).is_err(),
        "{SCOPE_IN_CONTROL} with the warning"
    );
}

/// Test 6: one synthetic row per class, first match wins.
#[test]
fn classes_follow_the_table() {
    assert_eq!(
        class_of("straight", "no-limit", false, true),
        Class::NoLimit
    );
    assert_eq!(
        class_of("straight", "settled", false, false),
        Class::NoReference
    );
    assert_eq!(
        class_of("straight", "settled", true, true),
        Class::OutOfScope
    );
    assert_eq!(
        class_of("straight", "unsettled", true, false),
        Class::Unsettled
    );
    assert_eq!(
        class_of("other", "settled", true, false),
        Class::Reported("other".into())
    );
    assert_eq!(class_of("straight", "settled", true, false), Class::Judged);
    assert_eq!(class_of("straight", "short", true, false), Class::Judged);
    // The classes of registration P7 are judged from PR 7a on (PR 7 spec §4.2 item 1).
    assert_eq!(
        class_of("load-lumped", "settled", true, false),
        Class::Judged
    );
    assert_eq!(
        class_of("load-distributed", "settled", true, false),
        Class::Judged
    );
    assert_eq!(
        class_of("current-source", "settled", true, false),
        Class::Judged
    );
    assert_eq!(
        class_of("current-source", "settled", true, true),
        Class::OutOfScope
    );
    // P8's class from PR 8a on (PR 8 spec §5.2 item 1).
    assert_eq!(class_of("bend", "settled", true, false), Class::Judged);
    // PR 9's from PR 9a on (PR 9 spec §6, §15.10), junction from PR 9g on; radius-step stays.
    for class in [
        "plane-wave",
        "ground-contact",
        "ground-image",
        "ground-finite",
        "array",
        "junction",
    ] {
        assert_eq!(
            class_of(class, "settled", true, false),
            Class::Judged,
            "{class}"
        );
    }
    assert_eq!(
        class_of("radius-step", "settled", true, false),
        Class::Reported("radius-step".into())
    );
    // Out of scope and no reference: NO-REFERENCE.
    assert_eq!(
        class_of("straight", "settled", false, true),
        Class::NoReference
    );
}

/// Test 7: the listing table's six outcomes; a stale waiver; a ceiling below d_fix.
#[test]
fn the_listing_table() {
    let e = Entry {
        ceiling_ohm: 1.0,
        ..Entry::default()
    };
    assert_eq!(listing_state(&[0.1, 0.2, 0.05, 0.3, 0.1]), State::Required);
    assert_eq!(listing_state(&[0.1, -0.2, 0.05, 0.3, 0.1]), State::Optional);
    assert_eq!(listing_state(&[-0.1, -0.2, 0.0, -0.3, -0.1]), State::None);
    // Positive at the four corners, negative at the centre: not required. On real
    // data this input cannot occur: {z : d_fix(z) > d_x(z)} is a half-plane, so a
    // sign shared by the four corners holds on the whole box, and Z∞ lies inside the
    // box (it is the midpoint of estimators the box spans). The centre point is
    // therefore redundant, and leaving it out of the judge changes no state (the
    // spec's sabotage of it stays green, PR 3). This line pins the rule only.
    assert_eq!(listing_state(&[0.1, 0.1, 0.1, 0.1, -0.01]), State::Optional);
    let g = load();
    for (id, f) in g.fams.iter().filter(|(_, f)| f.status != "no-limit") {
        assert!(
            (f.r_box[0]..=f.r_box[1]).contains(&f.z.re)
                && (f.x_box[0]..=f.x_box[1]).contains(&f.z.im),
            "{id}: Z∞ outside its estimator box, so the centre point is no longer redundant"
        );
    }
    let k = "worse-than-main";
    assert!(listing_outcome("r", k, State::Required, None, 0.5).is_err());
    assert!(listing_outcome("r", k, State::Required, Some(&e), 0.5).is_ok());
    assert!(listing_outcome("r", k, State::Optional, None, 0.5).is_ok());
    assert!(listing_outcome("r", k, State::Optional, Some(&e), 0.5).is_ok());
    assert!(listing_outcome("r", k, State::None, None, 0.5).is_ok());
    assert!(listing_outcome("r", k, State::None, Some(&e), 0.5).is_err());
    assert!(
        listing_outcome("r", k, State::Required, Some(&e), 1.01).is_err(),
        "above the ceiling"
    );
    // A stale waiver and a ceiling below d_fix, through the judge.
    let (mut g, main, fix) = port_gate();
    let (scope, _) = port_scope(&g);
    g.exceptions = port_entries(&g, &main, &fix);
    // T3 n11 passes C2 plainly: a waiver there is stale.
    g.exceptions.push(Entry {
        deck: "F1.T3.n11".into(),
        kind: "worse-than-main".into(),
        waives_c2: true,
        ..port_entry(&g, &main, &fix, "F1.T3.n11", "worse-than-main")
    });
    let j = judge(
        &g,
        &scope,
        &main,
        &Subject {
            values: &fix,
            is_fix: true,
            must_have: None,
        },
        &BTreeSet::new(),
    );
    assert!(
        j.failures
            .iter()
            .any(|m| m.contains("F1.T3.n11: waives_c2 is stale")),
        "{:?}",
        j.failures
    );
    let (mut g, main, fix) = port_gate();
    g.exceptions = port_entries(&g, &main, &fix);
    g.exceptions[0].ceiling_ohm = 0.1;
    g.exceptions[0].measured_ohm = 0.1;
    let j = judge(
        &g,
        &scope,
        &main,
        &Subject {
            values: &fix,
            is_fix: true,
            must_have: None,
        },
        &BTreeSet::new(),
    );
    assert!(
        j.failures.iter().any(|m| m.contains("above its ceiling")),
        "{:?}",
        j.failures
    );
}

// --- the port forecast fixture (spec §9.2 test 8)

fn port_gate() -> (Gate, BTreeMap<String, C>, BTreeMap<String, C>) {
    let full = load();
    let fx = json(&data_dir().join("fixtures/port-forecast.json"));
    assert_eq!(fx["tier"].as_str(), Some("port, not the product"));
    let mut rows = Vec::new();
    let mut refs = BTreeMap::new();
    let (mut main, mut fix) = (BTreeMap::new(), BTreeMap::new());
    for r in fx["rows"].as_array().expect("rows") {
        let id = r["id"].as_str().expect("id").to_string();
        let variant = id.split('.').nth(1).expect("variant").to_string();
        rows.push(Row {
            id: id.clone(),
            family: "F1".into(),
            variant,
            class: "straight".into(),
            deck: String::new(),
            args: Vec::new(),
        });
        refs.insert(
            id.clone(),
            Ref {
                limit_family: "F1".into(),
                nec: Some(pair(&r["nec2c"])),
                observe: None,
            },
        );
        main.insert(id.clone(), pair(&r["main"]));
        fix.insert(id, pair(&r["candidate"]));
    }
    let g = Gate {
        rows,
        fams: full.fams,
        refs,
        baseline: None,
        baseline_linear: None,
        expected: None,
        claimed: None,
        exceptions: Vec::new(),
        registrations: Vec::new(),
    };
    (g, main, fix)
}

fn port_scope(g: &Gate) -> (BTreeMap<String, bool>, ()) {
    (g.rows.iter().map(|r| (r.id.clone(), false)).collect(), ())
}

fn port_entry(
    g: &Gate,
    main: &BTreeMap<String, C>,
    fix: &BTreeMap<String, C>,
    id: &str,
    kind: &str,
) -> Entry {
    let fam = &g.fams["F1"];
    let d = |x: C| (x - fam.z).norm();
    let df = d(fix[id]);
    Entry {
        deck: id.into(),
        kind: kind.into(),
        waives_c2: false,
        waives_c1: false,
        main_ohm: Some(d(main[id])),
        nec_ohm: Some(d(g.refs[id].nec.expect("nec"))),
        measured_ohm: df,
        ceiling_ohm: df + fam.u,
        u_ohm: fam.u,
        ledger: "FND-505".into(),
        approved: "test".into(),
    }
}

/// v2.1 §1.5's five forecast entries.
fn port_entries(g: &Gate, main: &BTreeMap<String, C>, fix: &BTreeMap<String, C>) -> Vec<Entry> {
    let mut v = vec![
        Entry {
            waives_c2: true,
            ..port_entry(g, main, fix, "F1.E27.n11", "worse-than-main")
        },
        port_entry(g, main, fix, "F1.E27.n15", "worse-than-main"),
        port_entry(g, main, fix, "F1.T3.n11", "worse-than-nec2c"),
        port_entry(g, main, fix, "F1.T9.n11", "worse-than-nec2c"),
        port_entry(g, main, fix, "F1.T27.n11", "worse-than-nec2c"),
    ];
    for e in &mut v {
        e.ledger = "FND-505".into();
    }
    v
}

/// Test 8: the port's numbers through the judge and the listing check reproduce
/// v2.1 §1.5's forecast (a forecast on port numbers, not the product).
#[test]
fn the_port_forecast_reproduces() {
    let (mut g, main, fix) = port_gate();
    let (scope, _) = port_scope(&g);
    let j = judge(
        &g,
        &scope,
        &main,
        &Subject {
            values: &fix,
            is_fix: true,
            must_have: None,
        },
        &BTreeSet::new(),
    );
    let get = |id: &str| j.rows.iter().find(|v| v.id == id).expect("row").clone();
    let range = |v: &Verdict, kind: &str| {
        let l = v.listing.iter().find(|l| l.0 == kind).expect("kind");
        (l.1, l.2, l.3)
    };
    let close = |got: (f64, f64, State), lo: f64, hi: f64, st: State, what: &str| {
        assert!(
            (got.0 - lo).abs() <= 1e-3 && (got.1 - hi).abs() <= 1e-3 && got.2 == st,
            "{what}: {got:?}, forecast {lo} … {hi} {st:?}"
        );
    };
    let m = "worse-than-main";
    let n = "worse-than-nec2c";
    close(
        range(&get("F1.E27.n11"), m),
        0.250,
        0.478,
        State::Required,
        "E27 n11 vs main",
    );
    close(
        range(&get("F1.E27.n15"), m),
        0.047,
        0.271,
        State::Required,
        "E27 n15 vs main",
    );
    close(
        range(&get("F1.T3.n11"), n),
        0.047,
        0.087,
        State::Required,
        "T3 n11 vs nec2c",
    );
    close(
        range(&get("F1.T9.n11"), n),
        0.081,
        0.140,
        State::Required,
        "T9 n11 vs nec2c",
    );
    close(
        range(&get("F1.T27.n11"), n),
        0.040,
        0.072,
        State::Required,
        "T27 n11 vs nec2c",
    );
    close(
        range(&get("F1.E27.n31"), m),
        -0.098,
        0.111,
        State::Optional,
        "E27 n31 vs main",
    );
    close(
        range(&get("F1.T3.n11"), m),
        -0.030,
        0.049,
        State::Optional,
        "T3 n11 vs main",
    );
    // E27 n11 fails C2 by 0.006 Ω without its waiver.
    let e27 = get("F1.E27.n11");
    let over = e27.d_fix.expect("d") - (e27.d_main.expect("d") + e27.two_u);
    assert!((over - 0.006).abs() < 1e-3, "E27 n11 over C2 by {over}");
    assert_eq!(e27.fails("C2"), Some(true));
    // T_n11_t27 passes C4′ and would fail the literal C4.
    let t27 = get("F1.T27.n11");
    assert_eq!(t27.fails("C4'"), Some(false));
    let (em, ef) = (definite(t27.e[1], t27.g), definite(t27.e[2], t27.g));
    assert!(
        matches!((em, ef), (Some(a), Some(b)) if a.signum() != b.signum()),
        "literal C4 must fail: e_main {em:?}, e_fix {ef:?}"
    );
    // nec2c's +1.1 % is definite there and the fix lands on its side: C4′ passes on
    // either reading of the clause (2026-12-19 and 2026-12-20).
    let en = definite(t27.e[0], t27.g);
    assert!(en.is_some_and(|a| ef.is_some_and(|b| a.signum() == b.signum())));
    // No port row fails C4′.
    assert!(j.rows.iter().all(|v| v.fails("C4'") == Some(false)));
    // Without entries: five unlisted regressions.
    let unlisted: BTreeSet<String> = j
        .failures
        .iter()
        .filter(|f| f.contains("unlisted"))
        .map(|f| f.split(':').next().expect("id").to_string())
        .collect();
    let want: BTreeSet<String> = [
        "F1.E27.n11",
        "F1.E27.n15",
        "F1.T3.n11",
        "F1.T9.n11",
        "F1.T27.n11",
    ]
    .iter()
    .map(ToString::to_string)
    .collect();
    assert_eq!(unlisted, want);
    // With the five entries the check passes.
    g.exceptions = port_entries(&g, &main, &fix);
    let j = judge(
        &g,
        &scope,
        &main,
        &Subject {
            values: &fix,
            is_fix: true,
            must_have: None,
        },
        &BTreeSet::new(),
    );
    assert!(j.failures.is_empty(), "{:?}", j.failures);
    assert!(
        j.red.is_empty(),
        "{:?}",
        j.red
            .iter()
            .map(|r| (&r.deck, &r.clause))
            .collect::<Vec<_>>()
    );
    // With one removed it names that row.
    for k in 0..5 {
        let mut gg_ex = port_entries(&g, &main, &fix);
        let gone = gg_ex.remove(k);
        g.exceptions = gg_ex;
        let j = judge(
            &g,
            &scope,
            &main,
            &Subject {
                values: &fix,
                is_fix: true,
                must_have: None,
            },
            &BTreeSet::new(),
        );
        assert!(
            j.failures.iter().any(|f| f.starts_with(&gone.deck)),
            "removing {} {}: {:?}",
            gone.deck,
            gone.kind,
            j.failures
        );
    }
    // An entry for T_n11_t27 worse-than-main is stale.
    let mut ex = port_entries(&g, &main, &fix);
    ex.push(port_entry(&g, &main, &fix, "F1.T27.n11", m));
    g.exceptions = ex;
    let j = judge(
        &g,
        &scope,
        &main,
        &Subject {
            values: &fix,
            is_fix: true,
            must_have: None,
        },
        &BTreeSet::new(),
    );
    assert!(
        j.failures
            .iter()
            .any(|f| f.contains("F1.T27.n11: stale listing")),
        "{:?}",
        j.failures
    );
}

/// Test 9: the claimed list follows its rule, and each way it can be wrong fails. The
/// T27 exclusion (PR 8 spec §5.3, D2 (d)) on both sides: the two rows it drops are not
/// claimable and say why, a T27 row above its U twin is claimed, and a T9 row below its
/// twin stays claimed, since the rule is T27's alone.
#[test]
fn claimed_rows_follow_the_rule() {
    let g = load();
    let j = pulse_judgement(&g);
    let rule = claimed_by_rule(&g, &j);
    let file = g.claimed.clone().expect("claimed.toml");
    assert!(claimed_errors(&g, &rule, &file, &j).is_empty());
    let lp = j
        .rows
        .iter()
        .find(|v| v.class == Class::Judged && v.low_power)
        .expect("a LOW-POWER row");
    let mut a = file.clone();
    a.insert(lp.id.clone(), "FND-505".into());
    let e = claimed_errors(&g, &rule, &a, &j);
    assert!(e.iter().any(|m| m.contains("LOW-POWER")), "{e:?}");
    let nr = j
        .rows
        .iter()
        .find(|v| v.class == Class::NoReference)
        .expect("a NO-REF row");
    let mut b = file.clone();
    b.insert(nr.id.clone(), "FND-505".into());
    let e = claimed_errors(&g, &rule, &b, &j);
    assert!(e.iter().any(|m| m.contains("NO-REF")), "{e:?}");
    let mut c = file.clone();
    let first = c.keys().next().expect("a claimed row").clone();
    c.remove(&first);
    let e = claimed_errors(&g, &rule, &c, &j);
    assert!(e.iter().any(|m| m.contains(&first)), "{e:?}");

    let d = |id: &str| {
        j.rows
            .iter()
            .find(|v| v.id == id)
            .and_then(|v| v.d_main)
            .expect("a pulse distance")
    };
    for id in ["F15Z.T27.s1", "F15V.T27.s1"] {
        let v = j.rows.iter().find(|v| v.id == id).expect("row");
        assert!(v.class == Class::Judged && !v.low_power, "{id}");
        assert!(d(id) < d(&id.replace("T27", "U")), "{id} below its twin");
        assert!(!rule.contains_key(id), "{id} is claimed by the rule");
        let mut f = file.clone();
        f.insert(id.into(), "FND-505".into());
        assert_eq!(
            claimed_errors(&g, &rule, &f, &j),
            vec![format!(
                "claimed {id}: not claimable (T27 with pulse no farther than its U twin)"
            )]
        );
    }
    for id in ["F15L.T27.s5", "F15L.T27.s15", "F1.T27.n11"] {
        assert!(d(id) > d(&id.replace("T27", "U")), "{id} above its twin");
        assert!(rule.contains_key(id), "{id} is not claimed by the rule");
    }
    assert!(d("F1.T9.n11") < d("F1.U.n11"));
    assert!(
        rule.contains_key("F1.T9.n11"),
        "the exclusion is T27's alone"
    );
}

/// Test 10: the baseline check can fail.
#[test]
fn the_baseline_check_can_fail() {
    let g = load();
    let base = g.baseline.as_ref().expect("baseline").rows.clone();
    assert!(baseline_errors(&g, &all_rows(&g), &base, &base).is_empty());
    let id = "F1.T27.n11";
    for (dz, fails) in [(1e-5, true), (1e-7, false)] {
        let mut moved = base.clone();
        moved.get_mut(id).expect("row").value += C::new(dz, 0.0);
        let e = baseline_errors(&g, &all_rows(&g), &base, &moved);
        assert_eq!(!e.is_empty(), fails, "moved by {dz}: {e:?}");
        if fails {
            assert!(e[0].starts_with(id), "{e:?}");
        }
    }
    let mut r = base.clone();
    r.get_mut(id).expect("row").route = "graph".into();
    assert!(!baseline_errors(&g, &all_rows(&g), &base, &r).is_empty());
    let mut s = base.clone();
    s.get_mut(id).expect("row").stderr.pop();
    assert!(!baseline_errors(&g, &all_rows(&g), &base, &s).is_empty());
}

/// Test 11: C4′ as amended on 2026-12-20 after measurement M (review-M §3): a
/// definite flip fails only when nec2c's error is definite and the fix lands
/// opposite to it.
#[test]
fn c4_fails_only_opposite_a_definite_nec2c() {
    let (p, n) = (Some(0.03), Some(-0.05));
    // The new reading: a definite flip where nec2c is not definite passes.
    assert!(
        !c4_fails(None, n, p),
        "flip with nec2c indefinite must pass"
    );
    assert!(
        !c4_fails(None, p, n),
        "flip with nec2c indefinite must pass"
    );
    // A flip onto nec2c's definite side passes; opposite to it fails.
    assert!(!c4_fails(p, n, p));
    assert!(c4_fails(n, n, p));
    assert!(c4_fails(p, p, n));
    // No flip (same side, or either indefinite) never fails.
    assert!(!c4_fails(n, n, n));
    assert!(!c4_fails(p, None, n));
    assert!(!c4_fails(p, n, None));
    // Through the judge: F1.T27.n11 with main at -17.8 % (definite) and a fix at
    // +3 % in G, nec2c's reading replaced by one within g of the limit.
    let mut g = load();
    g.rows.retain(|r| r.id == "F1.T27.n11");
    let fam = g.fams["F1"].clone();
    let at_g = |e: f64| C::new(1.0, 0.0) / C::new((1.0 / fam.z).re * (1.0 + e), (1.0 / fam.z).im);
    g.refs.get_mut("F1.T27.n11").expect("row").nec = Some(at_g(0.001));
    let (main, scope) = base_values(&g);
    let fix: BTreeMap<String, C> = [("F1.T27.n11".to_string(), at_g(0.03))].into();
    let j = judge(
        &g,
        &scope,
        &main,
        &Subject {
            values: &fix,
            is_fix: false,
            must_have: None,
        },
        &BTreeSet::new(),
    );
    let v = &j.rows[0];
    assert!(
        definite(v.e[1], v.g).is_some() && definite(v.e[2], v.g).is_some(),
        "{:?}",
        v.e
    );
    assert!(definite(v.e[0], v.g).is_none(), "{:?}", v.e);
    assert_eq!(
        v.fails("C4'"),
        Some(false),
        "a flip with nec2c indefinite passes C4′"
    );
}

/// One judged row (F1.T27.n11, C1-red in expected-red.toml) with a fix subject
/// and one `waives_c1` entry; returns the row's C1 verdict and its failures.
fn waive_c1(
    row: &str,
    fix_of: impl Fn(C, C) -> C,
    ceiling_over_d: f64,
) -> (Option<bool>, Vec<String>) {
    let mut g = load();
    g.rows.retain(|r| r.id == row);
    let fam = g.fams["F1"].clone();
    let (main, scope) = base_values(&g);
    let xf = fix_of(main[row], fam.z);
    let df = (xf - fam.z).norm();
    let dn = (g.refs[row].nec.expect("nec") - fam.z).norm();
    g.exceptions = vec![Entry {
        deck: row.into(),
        kind: "worse-than-nec2c".into(),
        waives_c1: true,
        nec_ohm: Some(dn),
        measured_ohm: df,
        ceiling_ohm: df + ceiling_over_d,
        u_ohm: fam.u,
        ledger: "FND-505".into(),
        approved: "test".into(),
        ..Entry::default()
    }];
    let fix: BTreeMap<String, C> = [(row.to_string(), xf)].into();
    let j = judge(
        &g,
        &scope,
        &main,
        &Subject {
            values: &fix,
            is_fix: true,
            must_have: None,
        },
        &BTreeSet::new(),
    );
    let failures = j
        .failures
        .into_iter()
        .filter(|f| f.contains("waives_c1"))
        .collect();
    (j.rows[0].fails("C1"), failures)
}

/// Test 12: `waives_c1` (user decision 2, 2026-12-20, after measurement M): allowed
/// only on a row C1-red in the committed `expected-red.toml` whose fix is closer to
/// the limit than main at all five points, and within its ceiling.
#[test]
fn waives_c1_is_guarded() {
    // Halfway from main to the limit: closer at every point, still C1-red alone.
    let half = |m: C, z: C| z + 0.5 * (m - z);
    let (c1, f) = waive_c1("F1.T27.n11", half, 0.1);
    assert!(f.is_empty(), "a valid waiver: {f:?}");
    assert_eq!(c1, Some(false), "a valid waiver lifts C1");
    // A row that is not C1-red in expected-red.toml: refused, C1 stays red.
    let far = |m: C, z: C| z + 10.0 * (m - z);
    let (c1, f) = waive_c1("F1.T3.n11", far, 0.1);
    assert!(
        f.iter()
            .any(|m| m.contains("not C1-red in expected-red.toml")),
        "{f:?}"
    );
    assert_eq!(c1, Some(true));
    // The fix farther than main at a point (here at all five): refused, C1 stays red.
    let beyond = |m: C, z: C| z + 1.05 * (m - z);
    let (c1, f) = waive_c1("F1.T27.n11", beyond, 0.1);
    assert!(
        f.iter()
            .any(|m| m.contains("not closer to the limit than main")),
        "{f:?}"
    );
    assert_eq!(c1, Some(true));
    // Over its ceiling: refused, C1 stays red.
    let (c1, f) = waive_c1("F1.T27.n11", half, -0.01);
    assert!(f.iter().any(|m| m.contains("above its ceiling")), "{f:?}");
    assert_eq!(c1, Some(true));
}

/// Test 13: the registrations (H1: user decision 4, 2026-12-20; P7: user decisions
/// D3-D5, 2026-12-22; P8 and PR 9's four: user decisions of 2026-12-23; P9J, 2026-12-24). PR 9's are test
/// 22's in detail. `holdout.toml`'s H1 names
/// exactly the rows of class `holdout`, all of its family, P7 exactly the rows of
/// [`P7_CLASSES`] and P8 those of [`P8_CLASS`]; no row is in two. All are judged and
/// their claimable rows claimed (P7: all twelve; P8: the six of D2). An exception on
/// a registered row approved before its registration's date, or without a date, is
/// refused.
#[test]
fn the_registrations_are_listed_and_guarded() {
    let g = load();
    let ids = |f: &dyn Fn(&Row) -> bool| -> BTreeSet<String> {
        g.rows
            .iter()
            .filter(|r| f(r))
            .map(|r| r.id.clone())
            .collect()
    };
    let by_id = |id: &str| {
        g.registrations
            .iter()
            .find(|r| r.id == id)
            .unwrap_or_else(|| panic!("registration {id} in holdout.toml"))
            .clone()
    };
    let h = by_id("H1");
    let p7 = by_id("P7");
    let p8 = by_id("P8");
    assert_eq!(h.family.as_deref(), Some("H1"));
    assert_eq!(p7.family, None);
    let mut seen = BTreeSet::new();
    for r in &g.registrations {
        assert!(!r.prediction.trim().is_empty(), "{}: no prediction", r.id);
        for id in &r.rows {
            assert!(seen.insert(id.clone()), "{id} is listed twice");
        }
    }
    let listed = |r: &Registration| r.rows.iter().cloned().collect::<BTreeSet<String>>();
    assert_eq!(
        ids(&|r: &Row| r.class == HOLDOUT),
        listed(&h),
        "H1's rows against rows.json's class"
    );
    assert_eq!(
        ids(&|r: &Row| P7_CLASSES.contains(&r.class.as_str())),
        listed(&p7),
        "P7's rows against rows.json's classes"
    );
    assert_eq!(listed(&p7).len(), 12, "P7 registers the twelve rows");
    assert_eq!(
        ids(&|r: &Row| r.class == P8_CLASS),
        listed(&p8),
        "P8's rows against rows.json's class"
    );
    assert_eq!(listed(&p8).len(), 16, "P8 registers the sixteen rows");
    let p9 = ["P9C", "P9A", "P9G", "P9W", "P9J"].map(by_id);
    assert_eq!(
        g.registrations
            .iter()
            .map(|r| r.id.as_str())
            .collect::<Vec<_>>(),
        ["H1", "P7", "P8", "P9C", "P9A", "P9G", "P9W", "P9J"]
    );
    assert_eq!(
        seen,
        ids(&|r: &Row| registered(r)),
        "registered() against the lists: no reserved row is unlisted"
    );
    assert!(g
        .rows
        .iter()
        .filter(|r| r.class == HOLDOUT)
        .all(|r| Some(&r.family) == h.family.as_ref()));
    assert_eq!(
        class_of(HOLDOUT, "settled", true, false),
        Class::Judged,
        "a holdout row is judged"
    );
    assert_eq!(class_of(HOLDOUT, "settled", true, true), Class::OutOfScope);
    let j = pulse_judgement(&g);
    let rule = claimed_by_rule(&g, &j);
    for v in j.rows.iter().filter(|v| seen.contains(&v.id)) {
        let r = g.rows.iter().find(|r| r.id == v.id).expect("row");
        if r.class == HOLDOUT {
            assert!(v.flags.iter().any(|f| f == "HOLDOUT"), "{}", v.id);
        }
        let want = v.class == Class::Judged
            && !v.low_power
            && r.family != "DA-d"
            && r.id != "F16.U.s3"
            && CLAIMABLE.contains(&r.variant.as_str())
            && !t27_not_above_its_u_twin(&j, r);
        assert_eq!(
            rule.contains_key(&v.id),
            want,
            "{} on the claimed rule",
            v.id
        );
    }
    // PR 7 spec §4.3: all twelve of P7 are JUDGED, not LOW-POWER, and claimed.
    for id in &p7.rows {
        let v = j.rows.iter().find(|v| &v.id == id).expect("row");
        assert_eq!(v.class, Class::Judged, "{id}");
        assert!(!v.low_power, "{id} is LOW-POWER");
        assert!(rule.contains_key(id), "{id} is not claimed by the rule");
    }
    // PR 8 spec §5.1, §5.3 and user decision D2 of 2026-12-23: fifteen of P8 are JUDGED
    // (F15V.T27.s3 has no nec2c reading) and these six are claimed.
    for id in &p8.rows {
        let v = j.rows.iter().find(|v| &v.id == id).expect("row");
        let want = if id == "F15V.T27.s3" {
            Class::NoReference
        } else {
            Class::Judged
        };
        assert_eq!(v.class, want, "{id}");
    }
    let claimed: Vec<(&str, &str)> = p8
        .rows
        .iter()
        .filter_map(|id| rule.get(id).map(|l| (id.as_str(), l.as_str())))
        .collect();
    assert_eq!(
        claimed,
        [
            ("F15L.T27.s5", "FND-505"),
            ("F15L.T27.s15", "FND-505"),
            ("F15U.U.s1", "FND-504"),
            ("F15Z.U.s1", "FND-504"),
            ("F15V.U.s1", "FND-504"),
            ("F15V.U.s3", "FND-504"),
        ],
        "P8's claims"
    );
    assert!(report(&g, &j, "pulse", &BTreeMap::new()).contains(" HO "));
    // The date guard, through the judge on a fix subject, on a row of each.
    let (main, scope) = base_values(&g);
    let date_fail = |id: &str, approved: &str| {
        let mut gg = load();
        gg.exceptions = vec![Entry {
            deck: id.into(),
            kind: "worse-than-main".into(),
            measured_ohm: 1.0,
            ceiling_ohm: 1.0,
            u_ohm: 0.0,
            ledger: "FND-505".into(),
            approved: approved.into(),
            ..Entry::default()
        }];
        judge(
            &gg,
            &scope,
            &main,
            &Subject {
                values: &main,
                is_fix: true,
                must_have: None,
            },
            &BTreeSet::new(),
        )
        .failures
        .into_iter()
        .any(|m| m.contains("an exception on a registered row"))
    };
    for (reg, before) in [
        (&h, "2026-12-19 user"),
        (&p7, "2026-12-21 user"),
        (&p8, "2026-12-22 user"),
        (&p9[0], "2026-12-22 user"),
        (&p9[1], "2026-12-22 user"),
        (&p9[2], "2026-12-22 user"),
        (&p9[3], "2026-12-22 user"),
        (&p9[4], "2026-12-23 user"),
    ] {
        let id = &reg.rows[0];
        assert!(before < reg.date.as_str());
        assert!(date_fail(id, before), "{id}: approved before {}", reg.id);
        assert!(date_fail(id, "user, 2026-12-23"), "{id}: no leading date");
        assert!(
            !date_fail(id, &format!("{} user", reg.date)),
            "{id}: on {}'s date",
            reg.id
        );
        assert!(!date_fail(id, "2027-01-05 user"), "{id}: after {}", reg.id);
    }
    assert!(registered_entry_date(&h.rows[0], "2027-01-05 user", None).is_err());
}

/// Test 14: the linear pass's outcome table (PR 6 spec §3) places every row's class,
/// and its checker fails each way a run can differ from it.
#[test]
fn the_linear_outcome_table_and_its_checker() {
    let g = load();
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for r in &g.rows {
        let key = match linear_expect(r) {
            Expect::Solve => "solve".to_string(),
            Expect::Refuse(slug) => slug.to_string(),
        };
        *count.entry(key).or_default() += 1;
    }
    let want: BTreeMap<String, usize> = [("solve", 222)]
        .into_iter()
        .map(|(k, n)| (k.to_string(), n))
        .collect();
    assert_eq!(count, want);

    let run = |ok: bool, code: i32, stdout: &str, stderr: &str| Run {
        ok,
        code: Some(code),
        stdout: stdout.into(),
        stderr: stderr.into(),
    };
    let diag = |basis: &str| format!("diag: mode=hallen route=plain current_basis={basis}\n");
    let json = r#"[{"hallen_basis":"linear","z_re":1}]"#;
    assert!(linear_outcome(
        "r",
        Expect::Solve,
        true,
        &run(true, 0, json, &diag("linear"))
    )
    .is_ok());
    // A pulse answer, a pulse label, a missing JSON label, a refusal: all red.
    assert!(linear_outcome(
        "r",
        Expect::Solve,
        true,
        &run(true, 0, json, &diag("pulse"))
    )
    .is_err());
    let pulse_json = r#"[{"hallen_basis":"pulse","z_re":1}]"#;
    assert!(linear_outcome(
        "r",
        Expect::Solve,
        true,
        &run(true, 0, pulse_json, &diag("linear"))
    )
    .is_err());
    assert!(linear_outcome(
        "r",
        Expect::Solve,
        false,
        &run(false, 1, "", &diag("linear"))
    )
    .is_err());
    let refusal = "error: the linear Hallén basis is not implemented for this deck's route \
                   (tapered-wire) yet (FND-504, FND-505); solve it in the pulse basis: `fnec --hallen-basis pulse`\n";
    assert!(linear_outcome(
        "r",
        Expect::Refuse("tapered-wire"),
        true,
        &run(false, 1, "", refusal)
    )
    .is_ok());
    assert!(
        linear_outcome(
            "r",
            Expect::Refuse("bend"),
            true,
            &run(false, 1, "", refusal)
        )
        .is_err(),
        "the wrong slug"
    );
    assert!(
        linear_outcome(
            "r",
            Expect::Refuse("tapered-wire"),
            true,
            &run(true, 0, json, &diag("linear"))
        )
        .is_err(),
        "a row that should refuse solved"
    );
}

/// Test 15: on a registered row (H1, P7 or P8), `waives_c2` is allowed only where the row
/// is LOW-POWER (PR 6 spec §3, PR 7 spec §6 item 3); an unregistered row is not
/// guarded by this rule.
#[test]
fn waives_c2_on_the_holdout_only_where_low_power() {
    let g = load();
    let j = pulse_judgement(&g);
    let ho = |lp: bool| {
        j.rows
            .iter()
            .find(|v| {
                v.flags.iter().any(|f| f == "HOLDOUT")
                    && v.class == Class::Judged
                    && v.low_power == lp
            })
            .map(|v| v.id.clone())
            .unwrap_or_else(|| panic!("a judged holdout row with LOW-POWER = {lp}"))
    };
    let (main, scope) = base_values(&g);
    let fails = |id: &str| {
        let mut gg = load();
        gg.exceptions = vec![Entry {
            deck: id.into(),
            kind: "worse-than-main".into(),
            waives_c2: true,
            measured_ohm: 1.0,
            ceiling_ohm: 1.0,
            ledger: "FND-505".into(),
            approved: "2027-01-05 user".into(),
            ..Entry::default()
        }];
        judge(
            &gg,
            &scope,
            &main,
            &Subject {
                values: &main,
                is_fix: true,
                must_have: None,
            },
            &BTreeSet::new(),
        )
        .failures
        .into_iter()
        .any(|m| m.contains("waives_c2 on a registered row that is not LOW-POWER"))
    };
    assert!(fails(&ho(false)), "not LOW-POWER: refused");
    assert!(!fails(&ho(true)), "LOW-POWER: allowed");
    // P7: no row is LOW-POWER, so the guard refuses it on each of the twelve.
    for r in g
        .rows
        .iter()
        .filter(|r| P7_CLASSES.contains(&r.class.as_str()))
    {
        assert!(fails(&r.id), "{}: waives_c2 on a P7 row", r.id);
    }
    // P8 has both kinds.
    let mut kinds = BTreeSet::new();
    for r in g.rows.iter().filter(|r| r.class == P8_CLASS) {
        let v = j.rows.iter().find(|v| v.id == r.id).expect("row");
        assert_eq!(
            fails(&r.id),
            !v.low_power,
            "{}: waives_c2 on a P8 row",
            r.id
        );
        kinds.insert(v.low_power);
    }
    assert_eq!(kinds.len(), 2, "P8 has LOW-POWER rows and others");
    // F1.U.n11 is JUDGED, not LOW-POWER and registered nowhere: not this guard's.
    assert!(!fails("F1.U.n11"), "an unregistered row");
}

/// Test 16: FND-505's short-tip caveat is printed under pulse and never under linear
/// (PR 6 decision D7), as the binary printed it into the two committed baselines,
/// which every run of test 1 checks its stderr against. A loaded deck is run here
/// (PR 7 spec §8.4): the gate's own loaded short-tip rows are registered ones, so this
/// is F1.T27's construction at 21 segments, which no row has.
#[test]
fn the_short_tip_caveat_is_not_printed_under_linear() {
    let g = load();
    let pulse = &g.baseline.as_ref().expect("baseline.json").rows;
    let lin = &g
        .baseline_linear
        .as_ref()
        .expect("baseline-linear.json")
        .rows;
    let tip = |o: &Obs| o.stderr.iter().any(|c| c == "short-tip");
    assert!(tip(&pulse["F1.T27.n11"]), "pulse prints it on F1.T27.n11");
    assert!(!tip(&lin["F1.T27.n11"]), "linear does not");
    let printed: Vec<&String> = lin.iter().filter(|(_, o)| tip(o)).map(|(k, _)| k).collect();
    assert!(printed.is_empty(), "linear printed it on {printed:?}");
    assert!(pulse.values().filter(|o| tip(o)).count() > 50);

    let dir = common::TempDir::new("hallen-gate-short-tip");
    let deck = dir.join("loaded-t27-n21.nec");
    std::fs::write(
        &deck,
        "CE\nGW 1 1 0 0 -5.3534368 0 0 -5.3345534 0.001\n\
         GW 2 1 0 0 -5.3345534 0 0 -4.8435857 0.001\n\
         GW 3 19 0 0 -4.8435857 0 0 4.8435857 0.001\n\
         GW 4 1 0 0 4.8435857 0 0 5.3345534 0.001\n\
         GW 5 1 0 0 5.3345534 0 0 5.3534368 0.001\nGE 0\n\
         LD 0 3 5 5 50 0 0\nEX 0 3 10 0 1 0\nFR 0 1 0 0 14 0\nEN\n",
    )
    .expect("write the deck");
    let classes = |basis: &str| {
        let args = ["--exec", "cpu", "--hallen-basis", basis].map(String::from);
        let run = run_fnec("loaded-t27-n21", &args, &deck, &[]);
        assert!(run.ok, "{basis}: {}", run.stderr);
        assert_eq!(
            common::diag_field(&run.stderr, "current_basis"),
            Some(basis)
        );
        stderr_classes(&run.stderr)
    };
    let printed = |basis: &str| classes(basis).iter().any(|c| c == "short-tip");
    assert!(printed("pulse"), "pulse prints it on the loaded deck");
    assert!(!printed("linear"), "linear does not");
}

/// Test 17: a claimed row the linear pass must solve and has no value for fails the
/// judge, where before PR 7a every clause skipped it (PR 7 spec §4.2 item 5).
/// `defer` skips exactly the registered rows (H1, P7 and P8), a registration without a
/// result is not run either way (test 18), and `linear_must_solve` is the outcome
/// table's `Solve` rows among those run.
#[test]
fn a_claimed_row_without_a_linear_value_fails() {
    let g = load();
    let (main, scope) = base_values(&g);
    let claimed = claimed_set(&g);
    let must = linear_must_solve(&g, false, None);
    let deferred = linear_must_solve(&g, true, None);
    let ran = |defer: bool| -> BTreeSet<String> {
        linear_pass_rows(&g, defer, None)
            .iter()
            .map(|r| r.id.clone())
            .collect()
    };
    let (all, ran_deferred) = (ran(false), ran(true));
    for r in &g.rows {
        let resulted = registration_of(&g, &r.id).is_some_and(|h| h.resulted);
        let held = registered(r) && !resulted;
        assert_eq!(all.contains(&r.id), !held, "{}: run by the pass", r.id);
        assert_eq!(
            ran_deferred.contains(&r.id),
            !registered(r),
            "{}: run under defer",
            r.id
        );
        let solve = linear_expect(r) == Expect::Solve && !held;
        assert_eq!(must.contains(&r.id), solve, "{}", r.id);
        assert_eq!(
            deferred.contains(&r.id),
            solve && !registered(r),
            "{} under defer",
            r.id
        );
    }
    let missing = |values: &BTreeMap<String, C>, must: &BTreeSet<String>| -> Vec<String> {
        judge(
            &g,
            &scope,
            &main,
            &Subject {
                values,
                is_fix: true,
                must_have: Some(must),
            },
            &claimed,
        )
        .failures
        .into_iter()
        .filter(|f| f.contains("has no value"))
        .collect()
    };
    // Main's values on exactly the rows the pass must solve: nothing missing.
    let solved: BTreeMap<String, C> = main
        .iter()
        .filter(|(k, _)| must.contains(*k))
        .map(|(k, v)| (k.clone(), *v))
        .collect();
    assert!(missing(&solved, &must).is_empty());
    // One claimed row's value gone: named.
    let mut one = solved.clone();
    one.remove("F1.U.n11");
    assert_eq!(
        missing(&one, &must),
        vec!["claimed F1.U.n11: the linear pass must solve it and has no value for it"]
    );
    // An unclaimed row's value gone is not this check's (F1.U.n9 is out of scope).
    assert!(!claimed.contains("F1.U.n9"));
    let mut unclaimed = solved.clone();
    unclaimed.remove("F1.U.n9");
    assert!(missing(&unclaimed, &must).is_empty());
    // The registered rows gone: a failure on each claimed one, unless deferred.
    let mut reg_gone = solved.clone();
    reg_gone.retain(|k, _| !g.rows.iter().any(|r| &r.id == k && registered(r)));
    let want = g
        .rows
        .iter()
        .filter(|r| registered(r) && claimed.contains(&r.id) && must.contains(&r.id))
        .count();
    assert!(want > 0, "a claimed registered row the pass must solve");
    assert_eq!(missing(&reg_gone, &must).len(), want);
    assert!(missing(&reg_gone, &deferred).is_empty(), "deferred");
    // A pulse subject is never asked for a value.
    let pulse = judge(
        &g,
        &scope,
        &main,
        &Subject {
            values: &one,
            is_fix: false,
            must_have: Some(&must),
        },
        &claimed,
    );
    assert!(!pulse.failures.iter().any(|f| f.contains("has no value")));
}

/// Test 18: the rows of a registration without a result are not run in the linear pass
/// unless `HALLEN_GATE_ONE_RUN` names it (PR 8 spec §8.2): the four cells of its table,
/// a registration with a result, and a name that fits none. On the row filter with an
/// injected registration; nothing here starts `fnec`. Rows of a reserved class that no
/// registration lists are test 19's.
#[test]
fn an_unresulted_registration_is_not_run_without_its_name() {
    const ID: &str = "INJECTED";
    // The outcome table refuses the one kind, two rows given the class for it, and solves
    // the other. The injected registration is the only one that lists them.
    let refuse = ["F2.U.n11", "F2.T27.n11"];
    let solve = ["F1.U.n11", "F1.T27.n11"];
    let state = |rows: [&str; 2], resulted: bool, one_run: Option<&str>| {
        let mut g = load();
        for id in rows {
            let r = g.rows.iter_mut().find(|r| r.id == id).expect("row");
            if rows == refuse {
                r.class = REFUSED_CLASS.into();
            }
            assert_eq!(linear_expect(r) == Expect::Solve, rows == solve, "{id}");
        }
        g.registrations
            .retain(|r| r.resulted && !rows.iter().any(|id| r.rows.iter().any(|x| x == id)));
        g.registrations.push(Registration {
            id: ID.into(),
            family: None,
            date: "2026-12-23".into(),
            prediction: "injected".into(),
            rows: rows.map(String::from).to_vec(),
            claims: Vec::new(),
            bounds: Vec::new(),
            derived: None,
            resulted,
        });
        // An open registration dropped above takes its rows with it where their route
        // solves (as P9C's did in PR 9b until its one run): solving rows of a reserved class
        // that nobody lists are a failure of their own, `one_run_state`'s.
        let orphans: BTreeSet<String> = g
            .rows
            .iter()
            .filter(|r| registered(r) && registration_of(&g, &r.id).is_none())
            .filter(|r| linear_expect(r) == Expect::Solve)
            .map(|r| r.id.clone())
            .collect();
        g.rows.retain(|r| !orphans.contains(&r.id));
        let ran: BTreeSet<String> = linear_pass_rows(&g, false, one_run)
            .iter()
            .map(|r| r.id.clone())
            .collect();
        let others = g.rows.iter().filter(|r| !rows.contains(&r.id.as_str()));
        for r in others {
            // The reserved rows without a result stay out of the pass (test 19).
            let want = !registered(r) || registration_of(&g, &r.id).is_some();
            assert_eq!(ran.contains(&r.id), want, "{}", r.id);
        }
        let must = linear_must_solve(&g, false, one_run);
        let n = rows.iter().filter(|id| ran.contains(**id)).count();
        assert_eq!(
            rows.iter().filter(|id| must.contains(**id)).count(),
            if rows == solve { n } else { 0 }
        );
        let (notes, errs) = one_run_state(&g, one_run);
        let notes: Vec<String> = notes
            .into_iter()
            .filter(|n| !n.starts_with("RESERVED"))
            .collect();
        (n, notes, errs)
    };
    let none: Vec<String> = Vec::new();

    // Expected to refuse, not named: not run, printed, green.
    assert_eq!(
        state(refuse, false, None),
        (
            0,
            vec![format!("DEFERRED ({ID}: refusal not run)")],
            none.clone()
        ),
        "refuse, unset"
    );
    // Expected to refuse, named: not run, red.
    let (n, notes, errs) = state(refuse, false, Some(ID));
    assert_eq!((n, notes), (0, none.clone()), "refuse, named");
    assert_eq!(
        errs,
        vec![format!(
            "{ID}'s rows are expected to refuse; there is nothing to run"
        )]
    );
    // Expected to solve, not named: not run, red.
    let (n, notes, errs) = state(solve, false, None);
    assert_eq!((n, notes), (0, none.clone()), "solve, unset");
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(errs[0].contains(&format!("{ID} awaits its one run")));
    // Expected to solve, named: the one run.
    assert_eq!(
        state(solve, false, Some(ID)),
        (2, none.clone(), none.clone()),
        "solve, named"
    );

    // With a result the rows run, whatever they are expected to do.
    for rows in [refuse, solve] {
        assert_eq!(
            state(rows, true, None),
            (2, none.clone(), none.clone()),
            "{rows:?} with a result"
        );
    }
    // A name that fits no open registration is red, and opens none.
    let (n, _, errs) = state(solve, false, Some("OTHER"));
    assert_eq!(n, 0);
    assert!(errs.iter().any(|e| e.contains("names no registration")));
    let (_, _, errs) = state(solve, true, Some(ID));
    assert!(errs.iter().any(|e| e.contains("names no registration")));

    // The committed registrations: no row of one without a result is in the pass (H1,
    // P7 and P8 have theirs).
    let g = load();
    let ran = linear_pass_rows(&g, false, None);
    for h in g.registrations.iter().filter(|h| !h.resulted) {
        assert!(!h.rows.is_empty(), "{}", h.id);
        let started = ran.iter().filter(|r| h.rows.contains(&r.id)).count();
        assert_eq!(started, 0, "{}'s rows without its name", h.id);
    }
    for id in ["H1", "P7"] {
        assert!(
            g.registrations.iter().any(|r| r.id == id && r.resulted),
            "{id} has its result"
        );
    }
}

/// Test 19: no row of a reserved class is started in the linear pass without a result or
/// `HALLEN_GATE_ONE_RUN` naming its registration (PR 9 spec §8.2, §16; the hazard PR 8a
/// closed for F15). The classes are written here by hand, not read from the table under
/// test. Real rows and one injected row per class; nothing here starts `fnec`.
#[test]
fn no_reserved_row_is_started_without_a_result_or_its_one_run() {
    const CLASSES: [&str; 7] = [
        "plane-wave",
        "ground-contact",
        "ground-image",
        "ground-finite",
        "junction",
        "radius-step",
        "array",
    ];
    let table: Vec<&str> = RESERVED_CLASSES.iter().map(|(c, _)| *c).collect();
    assert_eq!(table, CLASSES);
    let started = |g: &Gate, one_run: Option<&str>| -> BTreeSet<String> {
        linear_pass_rows(g, false, one_run)
            .iter()
            .map(|r| r.id.clone())
            .collect()
    };
    // Every committed row of these classes, whatever name the environment gives.
    let mut g = load();
    let reserved: BTreeSet<String> = g
        .rows
        .iter()
        .filter(|r| CLASSES.contains(&r.class.as_str()))
        .map(|r| r.id.clone())
        .collect();
    assert!(reserved.len() >= 20, "{reserved:?}");
    let open: BTreeSet<String> = reserved
        .iter()
        .filter(|id| !registration_of(&g, id).is_some_and(|h| h.resulted))
        .cloned()
        .collect();
    let names = [
        "H1", "P8", "P9C", "P9A", "P9G", "P9W", "P9J", "junction", "array", "",
    ];
    for name in std::iter::once(None).chain(names.map(Some)) {
        let ran = started(&g, name);
        let hit: BTreeSet<&String> = open.iter().filter(|id| ran.contains(*id)).collect();
        // A name starts its own rows, once their route solves and their prediction is
        // complete, and nobody else's.
        let own: BTreeSet<&String> = g
            .rows
            .iter()
            .filter(|r| open.contains(&r.id) && linear_expect(r) == Expect::Solve)
            .filter(|r| {
                registration_of(&g, &r.id)
                    .is_some_and(|h| Some(h.id.as_str()) == name && h.incomplete().is_none())
            })
            .map(|r| &r.id)
            .collect();
        assert_eq!(hit, own, "started under {name:?}");
        // Every registration has its result, P9J's since PR 9h.
        assert!(own.is_empty(), "open and solving: {name:?} {own:?}");
    }
    // P9J has its result (PR 9h): F16 and F17 are in every pass, none is open, and its name
    // starts nothing a second time.
    let p9j = g.registrations.iter().find(|h| h.id == "P9J").expect("P9J");
    let four = ["F16.U.s1", "F16.U.s3", "F17.U.s1", "F17.T27.s1"].map(String::from);
    assert_eq!(p9j.rows, four);
    assert!(p9j.resulted && four.iter().all(|r| !open.contains(r)));
    let every = started(&g, None);
    assert!(four.iter().all(|r| every.contains(r)));
    let (notes, errs) = one_run_state(&g, None);
    assert_eq!((notes, errs), (Vec::<String>::new(), Vec::<String>::new()));
    let (_, errs) = one_run_state(&g, Some("P9J"));
    assert_eq!(errs.len(), 1, "a second run: {errs:?}");

    // One injected row per class, listed by nobody, then by an open registration, then
    // by one with a result.
    for class in CLASSES {
        let id = format!("INJECTED.{class}");
        g.rows.push(Row {
            id: id.clone(),
            family: "INJECTED".into(),
            variant: "U".into(),
            class: class.into(),
            deck: String::new(),
            args: Vec::new(),
        });
        for name in [None, Some("PX"), Some(class)] {
            assert!(
                !started(&g, name).contains(&id),
                "{id}: started unlisted under {name:?}"
            );
        }
        let (notes, _) = one_run_state(&g, None);
        assert!(
            notes
                .iter()
                .any(|n| n.starts_with(&format!("RESERVED ({class}: "))),
            "{class}: {notes:?}"
        );
        g.registrations.push(Registration {
            id: "PX".into(),
            family: None,
            date: "2026-12-23".into(),
            prediction: "injected".into(),
            rows: vec![id.clone()],
            claims: Vec::new(),
            bounds: Vec::new(),
            derived: None,
            resulted: false,
        });
        let refuses = linear_expect(g.rows.last().expect("a row")) != Expect::Solve;
        assert!(
            !started(&g, None).contains(&id),
            "{id}: started without the name"
        );
        assert_eq!(
            started(&g, Some("PX")).contains(&id),
            !refuses,
            "{id}: its one run, if the route solves"
        );
        g.registrations.last_mut().expect("PX").resulted = true;
        assert!(started(&g, None).contains(&id), "{id}: after its result");
        g.registrations.pop();
        g.rows.pop();
    }
}

/// P9G's one run starts all eight of its rows, F14's Sommerfeld pair and its default-solver
/// pair among them, and none of them without its name (PR 9 spec §18.R R8). The name is an
/// argument here; nothing starts `fnec`. The Sommerfeld rows were expected to be refused by
/// the argument parser until PR 9d: a table that still said so would have left them out of
/// the one run, unsaid.
#[test]
fn p9gs_one_run_starts_its_eight_rows() {
    let mut g = load();
    let h = g.registrations.iter_mut().find(|h| h.id == "P9G");
    // As it is before its result.
    let h = h.expect("P9G");
    h.resulted = false;
    let want: BTreeSet<String> = h.rows.iter().cloned().collect();
    assert_eq!(want.len(), 8);
    let somm = g
        .rows
        .iter()
        .filter(|r| want.contains(&r.id) && r.args.iter().any(|a| a == "sommerfeld"));
    assert_eq!(somm.count(), 2);
    let started = |one_run: Option<&str>| -> BTreeSet<String> {
        let rows = linear_pass_rows(&g, false, one_run);
        let ids = rows.iter().map(|r| r.id.clone());
        ids.filter(|id| want.contains(id)).collect()
    };
    assert_eq!(started(Some("P9G")), want);
    assert!(want.is_subset(&linear_must_solve(&g, false, Some("P9G"))));
    assert_eq!(started(None), BTreeSet::new());
    assert_eq!(started(Some("P9W")), BTreeSet::new());
    let (_, errs) = one_run_state(&g, None);
    assert!(errs.iter().any(|e| e.starts_with("P9G awaits its one run")));
}

/// Test 20: F14's two default-solver rows are printed against both of nec2c's ground
/// models and enforced against neither (PR 9 spec §8.2, §15.7), whatever the subject
/// reads there; the Sommerfeld rows on the same decks are judged.
#[test]
fn the_default_ground_rows_are_reported_and_never_enforced() {
    let g = load();
    let (main, scope) = base_values(&g);
    let default: Vec<&str> = g
        .rows
        .iter()
        .filter(|r| no_reference(r).is_some())
        .map(|r| r.id.as_str())
        .collect();
    assert_eq!(default, ["F14.U.n15", "F14.U.n31"]);
    // A subject far off on both kinds.
    let mut far = main.clone();
    for id in ["F14.U.n15", "F14.U.n31", "F14.U.n15.somm", "F14.U.n31.somm"] {
        *far.get_mut(id).expect("row") += C::new(50.0, 0.0);
    }
    for is_fix in [false, true] {
        let j = judge(
            &g,
            &scope,
            &main,
            &Subject {
                values: &far,
                is_fix,
                must_have: None,
            },
            &claimed_set(&g),
        );
        let class = |id: &str| &j.rows.iter().find(|v| v.id == id).expect("row").class;
        let c1 = |id: &str| j.red.iter().any(|r| r.deck == id && r.clause == "C1");
        for id in default.iter().copied() {
            assert_eq!(*class(id), Class::NoReference, "{id}");
            assert!(!j.red.iter().any(|r| r.deck == id), "{id} enforced");
            assert!(!j.failures.iter().any(|f| f.contains(&format!("{id}:"))));
            let somm = format!("{id}.somm");
            assert_eq!(*class(&somm), Class::Judged, "{somm}");
            assert!(c1(&somm), "{somm} is enforced");
        }
        let text = report(&g, &j, "far", &far);
        for id in default.iter() {
            for lf in ["GN 2 (F14)", "GN 0 (F14r)"] {
                assert!(text.contains(&format!("{id} to nec2c {lf}: main ")), "{id}");
            }
        }
    }
}

/// Test 21: on a row read at a current an exception's pins are fractions of the limit's
/// size and compared to 6e-6, not to an ohm row's 0.006, which is a third of nec2c's
/// own distance there; and C4′, a clause on a conductance, is not evaluated there.
#[test]
fn exception_pins_on_a_current_row_are_relative() {
    let (cur, ohm) = ("F11.U.n15", "F1.T27.n11");
    let pinned = |id: &str, slip: f64, u_slip: f64| -> Vec<String> {
        let mut g = load();
        g.rows.retain(|r| r.id == id);
        let (main, scope) = base_values(&g);
        let fam = g.fams[&g.refs[id].limit_family].clone();
        let norm = if fam.current { fam.z.norm() } else { 1.0 };
        let dn = (g.refs[id].nec.expect("nec") - fam.z).norm() / norm;
        // A fix a little further from the limit than nec2c, at every corner.
        let fix = fam.z + (g.refs[id].nec.expect("nec") - fam.z) * 1.2;
        g.exceptions = vec![Entry {
            deck: id.into(),
            kind: "worse-than-nec2c".into(),
            nec_ohm: Some(dn + slip),
            measured_ohm: 1.2 * dn,
            ceiling_ohm: 1.2 * dn + fam.u,
            u_ohm: fam.u + u_slip,
            ledger: "FND-504".into(),
            approved: "2027-01-05 user".into(),
            ..Entry::default()
        }];
        // The dates of registered rows are test 13's.
        g.registrations
            .iter_mut()
            .for_each(|r| r.date = "2026-01-01".into());
        let j = judge(
            &g,
            &scope,
            &main,
            &Subject {
                values: &[(id.to_string(), fix)].into(),
                is_fix: true,
                must_have: None,
            },
            &BTreeSet::new(),
        );
        assert_eq!(j.rows[0].class, Class::Judged, "{id}");
        assert_eq!(j.rows[0].fails("C4'").is_some(), !fam.current, "{id}: C4′");
        j.failures
            .into_iter()
            .filter(|f| f.contains("pins") || f.contains("u_ohm"))
            .collect()
    };
    assert_eq!(pinned(cur, 0.0, 0.0), Vec::<String>::new());
    assert_eq!(pinned(cur, 5e-6, 5e-6), Vec::<String>::new());
    assert_eq!(pinned(cur, 7e-6, 0.0).len(), 1, "a pin 7e-6 off");
    assert_eq!(pinned(cur, 0.0, 7e-6).len(), 1, "a u 7e-6 off");
    assert_eq!(pinned(ohm, 5e-3, 0.9e-3), Vec::<String>::new());
    assert_eq!(pinned(ohm, 7e-3, 0.0).len(), 1, "an ohm row's pin 7e-3 off");
}

/// The gate as P9C was registered in: its rows by the limit they were bounded by, which is for
/// another feed than theirs (FND-591). For the tests of that record only; [`load`], and so
/// every live pass, does not read the key. The one use is listed here: a registration that
/// would name a limit of its own changes this function.
fn as_registered() -> Gate {
    let mut g = load();
    let doc = toml_file(&data_dir().join("holdout.toml")).expect("holdout.toml");
    assert!(doc.get("registered_limit").is_none(), "H1 names no limit");
    let named: Vec<&toml::Value> = doc["registered"]
        .as_array()
        .expect("registered")
        .iter()
        .filter(|t| t.get("registered_limit").is_some())
        .collect();
    let [t] = named[..] else {
        panic!("one registration names its limit, not {}", named.len())
    };
    assert_eq!(t["id"].as_str(), Some("P9C"));
    assert_eq!(t["registered_limit"].as_str(), Some("F12"));
    assert!(t.get("result").is_some(), "its one run is over");
    for id in t["rows"].as_array().expect("rows") {
        let id = id.as_str().expect("a row");
        let row = g.rows.iter().find(|r| r.id == id).expect("row");
        assert_eq!(row.family, "F12", "the rows' own family");
        let r = g.refs.get_mut(id).expect("ref");
        assert_ne!(r.limit_family, "F12", "{id} is judged by another limit");
        r.limit_family = "F12".into();
    }
    g
}

/// Test 22: PR 9's registrations (PR 9 spec §6.3, §8.1, §15.7, §15.10, §16; P9J:
/// `fnd504-505-pr9g-graph-product.md` §7, §11). Each
/// lists exactly its class's rows; its bounds are every judged row's, recomputed here
/// from the committed limits, readings and baseline to their printed digits; its claims
/// are `claimed.toml`'s on its rows; and it says what is not blind and what must pass on
/// a development antenna first.
#[test]
fn the_pr9_registrations_carry_their_rows_bounds_and_claims() {
    let g = as_registered();
    let doc = toml_file(&data_dir().join("holdout.toml")).expect("holdout.toml");
    let j = pulse_judgement(&g);
    let claimed = claimed_set(&g);
    let table: [(&str, &[&str], usize, usize, usize); 5] = [
        // (id, classes, rows, judged, claimed)
        ("P9C", &["ground-contact"], 4, 4, 4),
        ("P9A", &["array"], 6, 6, 4),
        ("P9G", &["ground-image", "ground-finite"], 8, 6, 6),
        ("P9W", &["plane-wave"], 4, 4, 4),
        ("P9J", &["junction", "radius-step"], 4, 2, 1),
    ];
    for (id, classes, n, judged, claims) in table {
        let h = g
            .registrations
            .iter()
            .find(|r| r.id == id)
            .unwrap_or_else(|| panic!("{id} in holdout.toml"));
        let of = |ids: Vec<&String>| ids.into_iter().cloned().collect::<BTreeSet<String>>();
        let class_rows: BTreeSet<String> = g
            .rows
            .iter()
            .filter(|r| classes.contains(&r.class.as_str()))
            .map(|r| r.id.clone())
            .collect();
        assert_eq!(of(h.rows.iter().collect()), class_rows, "{id}'s rows");
        assert_eq!(h.rows.len(), n, "{id}: rows");
        let judged_rows: BTreeSet<String> = j
            .rows
            .iter()
            .filter(|v| h.rows.contains(&v.id) && v.class == Class::Judged)
            .map(|v| v.id.clone())
            .collect();
        assert_eq!(judged_rows.len(), judged, "{id}: judged");
        assert_eq!(
            of(h.bounds.iter().map(|b| &b.row).collect()),
            judged_rows,
            "{id}: a bound on every judged row"
        );
        assert_eq!(h.bounds.len(), judged, "{id}: a bound twice");
        for b in &h.bounds {
            let v = j.rows.iter().find(|v| v.id == b.row).expect("row");
            assert!(!v.low_power, "{} is LOW-POWER", b.row);
            let fam = &g.fams[&v.lf];
            let (dn, dm) = (v.d_nec.expect("d_nec"), v.d_main.expect("d_main"));
            let want: BTreeMap<&str, f64> = [
                ("size", fam.z.norm()),
                ("u", fam.u),
                ("d_nec", dn),
                ("d_pulse", dm),
                ("c1", dn + v.two_u),
                ("c2", dm + v.two_u),
                ("c3", dm - v.two_u),
            ]
            .into();
            assert_eq!(
                b.values.keys().map(String::as_str).collect::<Vec<_>>(),
                want.keys().copied().collect::<Vec<_>>(),
                "{}",
                b.row
            );
            for (k, w) in want {
                // Three decimals of an ohm, two of a size; five of a fraction.
                let half = match (fam.current, k) {
                    (true, _) => 0.51e-5,
                    (false, "size") => 0.51e-2,
                    (false, _) => 0.51e-3,
                };
                let got = b.values[k];
                assert!(
                    (got - w).abs() <= half,
                    "{} {k}: {got}, it is {w:.6}",
                    b.row
                );
            }
        }
        let want: BTreeSet<String> = h
            .rows
            .iter()
            .filter(|r| claimed.contains(*r))
            .cloned()
            .collect();
        assert_eq!(of(h.claims.iter().collect()), want, "{id}'s claims");
        assert_eq!(h.claims.len(), claims, "{id}: claims");
        // P9C's one run was PR 9b's, P9A's PR 9c's, P9G's PR 9d's, P9W's PR 9e's, P9J's
        // PR 9h's.
        assert!(h.resulted, "{id}: a result");

        let t = doc["registered"]
            .as_array()
            .expect("registered")
            .iter()
            .find(|t| t["id"].as_str() == Some(id))
            .expect("the table");
        for key in [
            "made_at",
            "decision",
            "candidate",
            "acceptance",
            "not_blind",
        ] {
            let v = t[key].as_str().unwrap_or_default();
            assert!(v.len() >= 40, "{id}: {key} = {v:?}");
        }
        assert_eq!(t["forecast"]["status"].as_str(), Some("reported-only"));
        assert_eq!(h.derived.is_some(), id == "P9C" || id == "P9W", "{id}");
    }

    // P9J: the claim is on s1 and not on s3, which the rule alone would claim; its forecast
    // names the distances above which the reading is a surprise for the user though the gate
    // be green (design §11 R9); and it says what it cannot see.
    let by_id = |id: &str| j.rows.iter().find(|v| v.id == id).expect("row");
    let p9j = g.registrations.iter().find(|r| r.id == "P9J").expect("P9J");
    assert_eq!(p9j.claims, ["F16.U.s1"]);
    let s3 = by_id("F16.U.s3");
    assert!(s3.class == Class::Judged && !s3.low_power, "F16.U.s3");
    for id in ["F17.U.s1", "F17.T27.s1"] {
        assert_eq!(by_id(id).class, Class::NoLimit, "{id}");
    }
    let t = doc["registered"].as_array().expect("registered").iter();
    let t = t.clone().find(|t| t["id"].as_str() == Some("P9J"));
    let t = t.expect("P9J's table");
    let cannot = t["cannot_see"].as_str().unwrap_or_default();
    assert!(cannot.len() >= 40, "cannot_see = {cannot:?}");
    let above = &t["forecast"]["surprise_above_ohm"];
    for (id, want) in [("F16.U.s1", 3.8), ("F16.U.s3", 2.5)] {
        assert_eq!(above[id].as_float(), Some(want), "{id}");
        let v = by_id(id);
        let c1 = v.d_nec.expect("d_nec") + v.two_u;
        assert!(want < c1, "{id}: the surprise is inside C1");
    }
    assert_eq!(above.as_table().expect("a table").len(), 2);
}

/// Test 23: a derived prediction (PR 9 spec §15.17, §16). While it lacks its tolerance or
/// a row's value no name starts a run; complete, the one run is held to it, each row to
/// its own tolerance; after the result it is not (the linear baseline is). A prediction
/// with one tolerance above its registration's bound starts, and is reported and not
/// judged (PR 9e, Version B). With an injected registration.
#[test]
fn a_derived_prediction_gates_its_run_and_is_checked_by_it() {
    let rows = ["F1.U.n11", "F1.T27.n11"];
    let z = |k: f64| C::new(80.0 * k, 45.0 * k);
    let gate = |tols: &[f64], valued: &[&str], resulted: bool, blind_above_rel: Option<f64>| {
        let mut g = load();
        g.registrations.retain(|r| r.resulted);
        g.registrations.push(Registration {
            id: "PX".into(),
            family: None,
            date: "2026-12-23".into(),
            prediction: "injected".into(),
            rows: rows.map(String::from).to_vec(),
            claims: Vec::new(),
            bounds: Vec::new(),
            derived: Some(Derived {
                tolerance_rel: rows
                    .map(String::from)
                    .into_iter()
                    .zip(tols.to_vec())
                    .collect(),
                blind_above_rel,
                values: valued.iter().map(|r| (r.to_string(), z(1.0))).collect(),
            }),
            resulted,
        });
        g
    };
    let started = |g: &Gate| {
        linear_pass_rows(g, false, Some("PX"))
            .iter()
            .filter(|r| rows.contains(&r.id.as_str()))
            .count()
    };
    for (g, why) in [
        (gate(&[], &rows, false, None), "has no tolerance"),
        (gate(&[1e-9], &rows, false, None), "has no tolerance"),
        (
            gate(&[1e-9; 2], &rows[..1], false, None),
            "has no value for",
        ),
    ] {
        assert_eq!(started(&g), 0, "{why}");
        let (_, errs) = one_run_state(&g, Some("PX"));
        assert!(
            errs.iter().any(|e| e.contains("PX") && e.contains(why)),
            "{why}: {errs:?}"
        );
        // A value that appears all the same is an error, not a pass.
        let solved: BTreeMap<String, C> = [(rows[1].to_string(), z(1.0))].into();
        assert_eq!(derived_check(&g, &solved).1.len(), 1, "{why}");
    }
    let g = gate(&[1e-9; 2], &rows, false, None);
    assert_eq!(started(&g), 2);
    assert!(!one_run_state(&g, Some("PX"))
        .1
        .iter()
        .any(|e| e.contains("PX")));
    let run = |k: f64| -> BTreeMap<String, C> {
        [(rows[0].to_string(), z(1.0)), (rows[1].to_string(), z(k))].into()
    };
    let errors = |g: &Gate, k: f64| derived_check(g, &run(k)).1;
    assert!(errors(&g, 1.0 + 0.9e-9).is_empty());
    let errs = errors(&g, 1.0 + 1.1e-9);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(errs[0].starts_with(rows[1]), "{errs:?}");
    assert!(errors(&gate(&[1e-9; 2], &rows, true, None), 2.0).is_empty());
    // Each row by its own: the second is wider than the first.
    let g = gate(&[1e-9, 1e-3], &rows, false, Some(1e-3));
    assert!(errors(&g, 1.0 + 0.9e-3).is_empty());
    assert_eq!(errors(&g, 1.0 + 1.1e-3).len(), 1);
    // One of the two above the bound: a run starts, no distance is an error, both are said.
    let g = gate(&[1e-9, 1.1e-3], &rows, false, Some(1e-3));
    assert_eq!(started(&g), 2);
    let (notes, errs) = derived_check(&g, &run(2.0));
    assert!(errs.is_empty(), "{errs:?}");
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes.iter().all(|n| n.contains("reported only")));
    // P9C is complete, its four values from PR 9a's derived run, and binds. P9W is complete
    // since PR 9e and does not: its tolerances are twice the largest of each row's three
    // measured defects, rounded up to two digits, and three are above its bound.
    let g = load();
    let of = |id: &str| g.registrations.iter().find(|r| r.id == id).expect("a P9");
    let d = of("P9C").derived.as_ref().expect("derived");
    assert!(d.binds() && d.tolerance_rel.len() == 4);
    assert!(d.tolerance_rel.values().all(|t| *t == 1e-9));
    assert_eq!(of("P9C").incomplete(), None);
    assert_eq!(of("P9W").incomplete(), None);
    let d = of("P9W").derived.as_ref().expect("derived");
    assert_eq!((d.values.len(), d.blind_above_rel), (4, Some(0.0019)));
    assert!(!d.binds());
    let doc = toml_file(&data_dir().join("holdout.toml")).expect("holdout.toml");
    let regs = doc["registered"].as_array().expect("registered");
    let p9w = regs.iter().find(|t| t["id"].as_str() == Some("P9W"));
    for v in p9w.expect("P9W")["derived"]["value"]
        .as_array()
        .expect("values")
    {
        let row = v["row"].as_str().expect("row");
        let defects = v["defects"].as_array().expect("defects");
        assert_eq!(defects.len(), 3, "{row}");
        let most = defects.iter().map(|x| x.as_float().expect("a number"));
        let twice = 2.0 * most.fold(0.0, f64::max);
        let unit = 10f64.powf(twice.log10().floor() - 1.0);
        let tau = (twice / unit).ceil() * unit;
        assert!((tau - d.tolerance_rel[row]).abs() < 1e-9, "{row}: {tau:e}");
    }
}

/// Test 24: the derived values of P9C and P9W judged openly (PR 9 spec §15.17, §16): as a
/// fix subject they pass every clause of theirs, claims included, and the one listing they
/// require is the one `holdout.toml` reports. So they do by the limits F12's rows are judged
/// by since FND-591.
#[test]
fn the_derived_values_pass_the_gates_clauses() {
    for g in [as_registered(), load()] {
        derived_values_pass(g);
    }
}

fn derived_values_pass(g: Gate) {
    let (main, scope) = base_values(&g);
    let values: BTreeMap<String, C> = g
        .registrations
        .iter()
        .filter_map(|h| h.derived.as_ref())
        .flat_map(|d| d.values.clone())
        .collect();
    let of_classes: BTreeSet<&str> = g
        .rows
        .iter()
        .filter(|r| r.class == "ground-contact" || r.class == "plane-wave")
        .map(|r| r.id.as_str())
        .collect();
    assert_eq!(
        values.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        of_classes
    );
    assert_eq!(values.len(), 8);
    let j = judge(
        &g,
        &scope,
        &main,
        &Subject {
            values: &values,
            is_fix: true,
            must_have: None,
        },
        &claimed_set(&g),
    );
    let mut required = Vec::new();
    for v in j.rows.iter().filter(|v| values.contains_key(&v.id)) {
        println!(
            "{}: d_fix {:.5}, d_nec {:.5}, d_pulse {:.5}, 2u {:.5}, {:?}",
            v.id,
            v.d_fix.expect("d_fix"),
            v.d_nec.expect("d_nec"),
            v.d_main.expect("d_main"),
            v.two_u,
            v.clauses
        );
        assert_eq!(v.class, Class::Judged, "{}", v.id);
        let current = v.id.starts_with("F11");
        let clauses: Vec<&str> = v.clauses.iter().map(|(c, _)| *c).collect();
        let want: &[&str] = if current {
            &["C1", "C2", "C3"]
        } else {
            &["C1", "C2", "C3", "C4'"]
        };
        assert_eq!(clauses, want, "{}", v.id);
        for (kind, _, _, state) in &v.listing {
            if *state == State::Required {
                required.push((v.id.as_str(), *kind));
            }
        }
    }
    assert!(j.red.is_empty(), "{:?}", j.red);
    assert_eq!(required, [("F12.T27.n7", "worse-than-nec2c")]);
}
