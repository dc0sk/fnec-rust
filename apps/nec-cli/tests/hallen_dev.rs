// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The development families of the linear basis (FND-504/505): antennas whose nec2c limits
//! were committed before the basis met them (`data/hallen-dev`). They are not gate rows
//! and not blind. The bent-wire work's (PR 8a; PR 8 spec §10, A9):
//!
//! - **DR**, a half-wave wire bent 35° at two thirds of its length, fed at its centre
//!   (DR-a) and beside the bend (DR-b), at two meshes. A9a: linear is closer to the limit
//!   than pulse. A9b: the gate's C1 (no further than nec2c at the same mesh, plus 2u), C2
//!   (nor than pulse, plus 2u) and C3 (closer than pulse by 2u), `u` the limit's own.
//! - **DL**, a longer one at high impedance, is printed only: its limit's `2u` is larger
//!   than half of pulse's own distance, so no clause on it has power.
//!
//! PR 9's (PR 9 spec §7, §15.10): contact (DC-L), ground images (DG-a, DG-s, DG-v, an
//! inverted V, and DG-f over Sommerfeld ground), a plane wave (DW-a, and DW-v, an inverted V, read
//! on a segment of its second arm) and two arrays (DB-2, a driven wire and its
//! director, and DB-n, the same with the director turned 45°), two meshes each. On every
//! row what a bound needs is asserted: the limit, its power against pulse, C1 and C3 as
//! the spec has them, and pulse red on C1 (not on DC-L). DC-L (PR 9b, A6), the arrays
//! (PR 9c, A15), the grounds (PR 9d, A6) and the plane wave (PR 9e, A6) solve under the
//! linear basis and are held to C1. C2 and C3 are printed there and not judged: the spec
//! asks C1 alone.
//!
//! The junction work's (PR 9g; `fnd504-505-pr9f-junctions.md` §5, §11 to §13): three or four
//! arms at one node, none a T (DJ-a, DJ-b, DJ-p, DJ-q, DJ-n), whose limits, power, bounds and
//! pulse distances are asserted; two closed loops, printed only (DQ-r, DQ); and a radius
//! step, which has no limit (DS). The linear basis solves them since PR 9h, and the DJ rows
//! are held to C1, C2 and C3.
//!
//! Every distance is printed before anything is asserted.

use num_complex::Complex64 as C;
use std::path::Path;
use std::process::Command;

mod common;

use nec_solver::{ground_model_from_deck, GroundModel, Segment};
#[path = "../../../crates/nec_solver/tests/support/f15_like.rs"]
mod f15_like;

fn pair(v: &serde_json::Value) -> C {
    C::new(v[0].as_f64().expect("re"), v[1].as_f64().expect("im"))
}

/// The feed impedance of `deck` in `basis` under `args`, through the binary, on `route`.
fn z(deck: &Path, basis: &str, args: &[&str], route: &str) -> C {
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(["--exec", "cpu", "--output-format", "json"])
        .args(["--hallen-basis", basis])
        .args(args)
        .arg(deck)
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{}: {stderr}", deck.display());
    for (key, want) in [("route", route), ("current_basis", basis)] {
        assert_eq!(common::diag_field(&stderr, key), Some(want), "{stderr}");
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    C::new(
        v[0]["z_re"].as_f64().expect("z_re"),
        v[0]["z_im"].as_f64().expect("z_im"),
    )
}

#[test]
fn the_linear_basis_on_the_bent_development_families() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hallen-dev");
    let json = |name: &str| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(dir.join(name)).expect("data")).expect("json")
    };
    let (refs, limits) = (json("refs.json"), json("limits.json"));
    let rows = refs["rows"].as_object().expect("rows");
    let bent = |id: &str| id.starts_with("DR-") || id.starts_with("DL-");
    let rows: Vec<_> = rows.iter().filter(|(id, _)| bent(id)).collect();
    assert_eq!(rows.len(), 8, "DR and DL, two feeds at two meshes");
    // The spec's bounds on DR (§10 A9b), so a changed file cannot move the clause.
    let bounds = [
        ("DR-a.U.s1", 1.542, 3.115),
        ("DR-a.U.s3", 1.009, 1.215),
        ("DR-b.U.s1", 1.645, 3.156),
        ("DR-b.U.s3", 1.259, 1.518),
    ];
    let mut failures = Vec::new();
    let mut judged = 0;
    for (id, r) in rows {
        let deck = dir.join("decks").join(format!("{id}.nec"));
        let text = std::fs::read_to_string(&deck).expect("the deck");
        let parsed = nec_parser::parse(&text).expect("parses").deck;
        let segs: Vec<Segment> = nec_solver::build_geometry(&parsed).expect("geometry");
        f15_like::assert_not_family_like(&parsed, &segs, &ground_model_from_deck(&parsed), 14e6);
        let family = &limits["families"][r["limit_family"].as_str().expect("family")];
        let limit = pair(&family["limit"]);
        let u = family["u"].as_f64().expect("u");
        let d_nec = (pair(&r["nec2c"]["value"]) - limit).norm();
        let (linear, pulse) = (
            z(&deck, "linear", &[], "paths"),
            z(&deck, "pulse", &[], "paths"),
        );
        let (d_fix, d_main) = ((linear - limit).norm(), (pulse - limit).norm());
        let (c1, c2, c3) = (d_nec + 2.0 * u, d_main + 2.0 * u, d_main - 2.0 * u);
        let low_power = 2.0 * u > d_main / 2.0;
        println!(
            "{id}: linear {:.4} + j{:.4}, d_fix {d_fix:.3}, d_pulse {d_main:.3}, \
             d_nec {d_nec:.3}, u {u:.3}; C1 {c1:.3}, C2 {c2:.3}, C3 {c3:.3} Ω{}",
            linear.re,
            linear.im,
            if low_power { ", LOW-POWER" } else { "" }
        );
        let Some((_, b1, b3)) = bounds.iter().find(|b| b.0 == id.as_str()) else {
            assert!(low_power, "{id}: has power, and no clause");
            continue;
        };
        judged += 1;
        assert!(!low_power, "{id}: no power");
        assert!((c1 - b1).abs() < 2e-3 && (c3 - b3).abs() < 2e-3, "{id}");
        if d_fix >= d_main {
            failures.push(format!("{id}: A9a, {d_fix:.3} is not under {d_main:.3} Ω"));
        }
        for (name, bound) in [("C1", c1), ("C2", c2), ("C3", c3)] {
            if d_fix > bound {
                failures.push(format!("{id}: A9b {name}, {d_fix:.3} above {bound:.3} Ω"));
            }
        }
    }
    assert_eq!(judged, 4, "DR's four rows");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// One development row of PR 9: its bounds as the spec has them (§7, §15.10), in ohm or,
/// on DW-a and DW-v, relative to the limit.
struct Dev9 {
    id: &'static str,
    c1: f64,
    c3: f64,
}

#[test]
fn the_development_antennas_of_pr_9_have_power_and_the_open_routes_meet_c1() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hallen-dev");
    let json = |name: &str| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(dir.join(name)).expect("data")).expect("json")
    };
    let (refs, limits, rows) = (json("refs.json"), json("limits.json"), json("rows.json"));
    let dev = |id, c1, c3| Dev9 { id, c1, c3 };
    let mut failures = Vec::new();
    let table = [
        dev("DC-L.U.s1", 0.777, 0.458),
        dev("DC-L.U.s3", 0.540, 0.160),
        dev("DG-a.U.n15", 2.454, 4.377),
        dev("DG-a.U.n31", 1.713, 2.359),
        dev("DG-s.U.n15", 1.966, 4.092),
        dev("DG-s.U.n31", 1.427, 2.204),
        dev("DG-f.U.n15.somm", 2.182, 4.182),
        dev("DG-f.U.n31.somm", 1.544, 2.237),
        dev("DW-a.U.n15", 0.02062, 0.04491),
        dev("DW-a.U.n31", 0.01445, 0.02405),
        dev("DB-2.U.n15", 1.386, 3.204),
        dev("DB-2.U.n31", 0.966, 1.758),
        dev("DB-n.U.n15", 1.142, 3.214),
        dev("DB-n.U.n31", 0.866, 1.756),
        dev("DG-v.U.s1", 1.143, 4.331),
        dev("DG-v.U.s3", 1.376, 1.628),
        dev("DW-v.U.s1", 0.03900, 0.09091),
        dev("DW-v.U.s3", 0.02594, 0.03454),
    ];
    let known: Vec<&str> = table.iter().map(|t| t.id).collect();
    let committed: Vec<&str> = rows["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|r| r["id"].as_str().expect("id"))
        .filter(|id| !id.starts_with("DR-") && !id.starts_with("DL-"))
        .filter(|id| !SECTION_GRAPH_FAMILIES.contains(&id.split('.').next().expect("family")))
        .collect();
    assert_eq!(committed, known, "rows.json against this table");
    for t in &table {
        let id = t.id;
        let row = rows["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .find(|r| r["id"] == id)
            .expect("row");
        let deck = dir.join(row["deck"].as_str().expect("deck"));
        let text = std::fs::read_to_string(&deck).expect("the deck");
        let parsed = nec_parser::parse(&text).expect("parses").deck;
        let segs: Vec<Segment> = nec_solver::build_geometry(&parsed).expect("geometry");
        f15_like::assert_not_family_like(&parsed, &segs, &ground_model_from_deck(&parsed), 14e6);
        let args: Vec<&str> = row["args"]
            .as_array()
            .expect("args")
            .iter()
            .map(|a| a.as_str().expect("an argument"))
            .collect();
        let r = &refs["rows"][id];
        let observe = r.get("observe").map(|o| {
            let n = |k: &str| o[k].as_u64().expect("tag and seg");
            (n("tag"), n("seg"))
        });
        let run = |basis: &str| {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_fnec"));
            cmd.args(["--exec", "cpu", "--hallen-basis", basis])
                .args(&args);
            if observe.is_none() {
                cmd.args(["--output-format", "json"]);
            }
            cmd.arg(&deck).output().expect("run fnec")
        };
        let out = run("pulse");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{id}: {stderr}");
        let pulse = if let Some((tag, seg)) = observe {
            common::text_current(&String::from_utf8_lossy(&out.stdout), tag, seg)
                .expect("a current")
        } else {
            let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
            C::new(
                v[0]["z_re"].as_f64().expect("z_re"),
                v[0]["z_im"].as_f64().expect("z_im"),
            )
        };
        let family = &limits["families"][r["limit_family"].as_str().expect("family")];
        assert_eq!(family["status"], "settled", "{id}");
        let limit = pair(&family["limit"]);
        // A current's distances and u are fractions of the limit's size.
        let (norm, u) = match observe {
            Some(_) => (limit.norm(), family["u_rel"].as_f64().expect("u_rel")),
            None => (1.0, family["u"].as_f64().expect("u")),
        };
        let d_nec = (pair(&r["nec2c"]["value"]) - limit).norm() / norm;
        let d_main = (pulse - limit).norm() / norm;
        let (c1, c3) = (d_nec + 2.0 * u, d_main - 2.0 * u);
        let low_power = 2.0 * u > d_main / 2.0;
        println!(
            "{id}: pulse {:.6} + j{:.6}, d_pulse {d_main:.5} = {:.1} u, d_nec {d_nec:.5}, \
             u {u:.5}; C1 {c1:.5}, C3 {c3:.5}{}",
            pulse.re,
            pulse.im,
            d_main / u,
            if low_power { ", LOW-POWER" } else { "" }
        );
        // The spec's printed bounds, to their last digit.
        let digit = if observe.is_some() { 2e-5 } else { 2e-3 };
        assert!((c1 - t.c1).abs() < digit, "{id}: C1 {c1}");
        assert!((c3 - t.c3).abs() < digit, "{id}: C3 {c3}");
        // DC-L at s3 has no power for C2 and C3; pulse is inside C1 on DC-L at both.
        assert_eq!(low_power, id == "DC-L.U.s3", "{id}: LOW-POWER");
        assert_eq!(
            d_main > c1,
            !id.starts_with("DC-L"),
            "{id}: pulse red on C1"
        );

        // Parallel wires, a level one over its image and a straight one in free space need
        // no transverse term.
        let plain = ["DB-2", "DG-a", "DG-f", "DW-a"]
            .iter()
            .any(|f| id.starts_with(f));
        let route = if plain { "plain" } else { "paths" };
        let linear = if let Some((tag, seg)) = observe {
            let out = run("linear");
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{id}: {stderr}");
            for (key, want) in [("route", route), ("current_basis", "linear")] {
                assert_eq!(common::diag_field(&stderr, key), Some(want), "{stderr}");
            }
            let stdout = String::from_utf8_lossy(&out.stdout);
            assert!(stdout.lines().any(|l| l == "HALLEN_BASIS linear"), "{id}");
            common::text_current(&stdout, tag, seg).expect("a current")
        } else {
            z(&deck, "linear", &args, route)
        };
        let d_fix = (linear - limit).norm() / norm;
        let unit = if observe.is_some() {
            "of the limit"
        } else {
            "Ω"
        };
        println!(
            "{id}: linear {:.6} + j{:.6}, d_fix {d_fix:.5} {unit}; C1 {c1:.5}, C2 {:.5}, \
             C3 {c3:.5} (C2, C3 not judged)",
            linear.re,
            linear.im,
            d_main + 2.0 * u
        );
        if d_fix.is_nan() || d_fix > c1 {
            failures.push(format!(
                "{id}: C1 (A6, A15), {d_fix:.5} above {c1:.5} {unit}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The practice families of section graphs (PR 9g), a test of their own.
const SECTION_GRAPH_FAMILIES: [&str; 8] =
    ["DJ-a", "DJ-b", "DJ-p", "DJ-q", "DJ-n", "DQ-r", "DQ", "DS"];

/// One junction row: nec2c's and pulse's distance to the limit, C1 and C3, in ohm, as the
/// junction design has them (`fnd504-505-pr9f-junctions.md` §5).
struct DevJ {
    id: &'static str,
    d_nec: f64,
    d_pulse: f64,
    c1: f64,
    c3: f64,
}

/// The practice antennas of the junction work (committed by PR 9g, solved since PR 9h). On
/// the DJ rows, what a bound needs: a settled limit, its power
/// against pulse, and the distances and bounds as the design has them; pulse is outside C1
/// on all ten, and linear is held to C1, C2 and C3 on them. The loops are printed: DQ-r's
/// `u` is not trusted (`families.json` says why) and DQ is unsettled. DS has no limit.
#[test]
fn the_junction_practice_antennas_have_power_and_meet_their_clauses() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hallen-dev");
    let json = |name: &str| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(dir.join(name)).expect("data")).expect("json")
    };
    let (refs, limits, rows) = (json("refs.json"), json("limits.json"), json("rows.json"));
    let families = json("families.json");
    let j = |id, d_nec, d_pulse, c1, c3| DevJ {
        id,
        d_nec,
        d_pulse,
        c1,
        c3,
    };
    let table = [
        j("DJ-a.U.s1", 0.823, 3.882, 1.182, 3.523),
        j("DJ-a.U.s3", 0.611, 1.756, 0.970, 1.397),
        j("DJ-b.U.s1", 1.594, 6.024, 2.081, 5.537),
        j("DJ-b.U.s3", 0.915, 2.619, 1.402, 2.132),
        j("DJ-p.U.s1", 0.697, 3.461, 1.012, 3.145),
        j("DJ-p.U.s3", 0.530, 1.545, 0.846, 1.230),
        j("DJ-q.U.s1", 1.339, 5.277, 1.787, 4.830),
        j("DJ-q.U.s3", 0.787, 2.299, 1.234, 1.852),
        j("DJ-n.U.s1", 2.088, 6.502, 2.698, 5.892),
        j("DJ-n.U.s3", 1.063, 2.818, 1.673, 2.208),
    ];
    let known: Vec<String> = SECTION_GRAPH_FAMILIES
        .iter()
        .flat_map(|f| ["s1", "s3"].map(|m| format!("{f}.U.{m}")))
        .collect();
    let committed: Vec<&serde_json::Value> = rows["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .filter(|r| SECTION_GRAPH_FAMILIES.contains(&r["family"].as_str().expect("family")))
        .collect();
    let ids: Vec<&str> = committed
        .iter()
        .map(|r| r["id"].as_str().expect("id"))
        .collect();
    assert_eq!(ids, known, "rows.json against the families");
    assert!(table.iter().all(|t| ids.contains(&t.id)));

    // The loops and the step carry no clause, and the data say so.
    let entry = |id: &str| {
        let f = families["families"].as_array().expect("families").iter();
        f.clone().find(|f| f["id"] == id).expect("the family")
    };
    for f in SECTION_GRAPH_FAMILIES {
        let why = entry(f)["u_not_trusted"].as_str();
        assert_eq!(why.is_some(), f == "DQ-r", "{f}: u_not_trusted");
        assert!(why.map_or(true, |w| w.len() >= 40), "{f}: {why:?}");
        let status = match f {
            "DQ" => "unsettled",
            "DS" => "no-limit",
            _ => "settled",
        };
        assert_eq!(limits["families"][f]["status"], status, "{f}");
    }

    let mut failures = Vec::new();
    for row in &committed {
        let id = row["id"].as_str().expect("id");
        assert_eq!(row["args"], serde_json::json!([]), "{id}");
        let deck = dir.join(row["deck"].as_str().expect("deck"));
        let text = std::fs::read_to_string(&deck).expect("the deck");
        let parsed = nec_parser::parse(&text).expect("parses").deck;
        let segs: Vec<Segment> = nec_solver::build_geometry(&parsed).expect("geometry");
        f15_like::assert_not_family_like(&parsed, &segs, &ground_model_from_deck(&parsed), 14e6);
        let pulse = z(&deck, "pulse", &[], "graph");

        let linear = z(&deck, "linear", &[], "graph");

        let r = &refs["rows"][id];
        let family = &limits["families"][row["family"].as_str().expect("family")];
        if family["status"] == "no-limit" {
            assert!(
                r["nec2c"].is_null() && r["no_reference"].is_string(),
                "{id}"
            );
            println!(
                "{id}: linear {:.6} + j{:.6}, pulse {:.6} + j{:.6}; no limit",
                linear.re, linear.im, pulse.re, pulse.im
            );
            continue;
        }
        let limit = pair(&family["limit"]);
        let u = family["u"].as_f64().expect("u");
        let d_nec = (pair(&r["nec2c"]["value"]) - limit).norm();
        let (d_fix, d_main) = ((linear - limit).norm(), (pulse - limit).norm());
        let (c1, c2, c3) = (d_nec + 2.0 * u, d_main + 2.0 * u, d_main - 2.0 * u);
        println!(
            "{id}: linear {:.6} + j{:.6}, d_fix {d_fix:.3}, d_pulse {d_main:.3}, \
             d_nec {d_nec:.3}, u {u:.3}; C1 {c1:.3}, C2 {c2:.3}, C3 {c3:.3} Ω",
            linear.re, linear.im
        );
        let Some(t) = table.iter().find(|t| t.id == id) else {
            println!("{id}: printed, no clause");
            continue;
        };
        // The design's three decimals.
        for (what, got, want) in [
            ("d_nec", d_nec, t.d_nec),
            ("d_pulse", d_main, t.d_pulse),
            ("C1", c1, t.c1),
            ("C3", c3, t.c3),
        ] {
            assert!(
                (got - want).abs() < 1.1e-3,
                "{id}: {what} {got}, not {want}"
            );
        }
        assert!(2.0 * u <= d_main / 2.0, "{id}: LOW-POWER");
        assert!(d_main > c1, "{id}: pulse is inside C1");
        for (what, bound) in [("C1", c1), ("C2", c2), ("C3", c3)] {
            if d_fix.is_nan() || d_fix > bound {
                failures.push(format!("{id}: {what}, {d_fix:.3} over {bound:.3} Ω"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

type OverGround = (&'static str, f64, &'static str, (f64, f64), [(f64, f64); 2]);
/// Antenna, metres raised, ground, nec2c's limit there and its readings at `s1` and `s3`.
const ROWS_OVER_GROUND: [OverGround; 6] = [
    (
        "DJ-a",
        6.853437,
        "perfect",
        (60.995, 21.264),
        [(61.033, 20.640), (60.742, 20.772)],
    ),
    (
        "DJ-a",
        6.853437,
        "finite",
        (54.942, 21.714),
        [(54.964, 21.000), (54.713, 21.191)],
    ),
    (
        "DJ-a",
        6.853437,
        "sommerfeld",
        (56.089, 19.692),
        [(56.145, 18.992), (55.864, 19.183)],
    ),
    (
        "DJ-n",
        6.350338,
        "perfect",
        (92.492, -51.693),
        [(93.363, -53.274), (92.793, -52.573)],
    ),
    (
        "DJ-n",
        6.350338,
        "finite",
        (83.199, -51.803),
        [(83.971, -53.584), (83.462, -52.757)],
    ),
    (
        "DJ-n",
        6.350338,
        "sommerfeld",
        (85.094, -54.634),
        [(85.946, -56.399), (85.384, -55.580)],
    ),
];

/// Printed and not judged (PR 9i, design section 7): DJ-a and DJ-n with their lowest point
/// 1.5 m up, over a perfect ground, a finite one, and the finite one with nec2c's Sommerfeld
/// ground, whose correction fnec does not take on a bent wire. nec2c's limits are extrapolated from ten
/// meshes of 90 to 1638 segments (`nec2c-limit.py`, 2026-12-24, all settled, u 0.18 to
/// 0.31 Ω). Over the finite ground fnec's reflection coefficient is the normal-incidence
/// one, nec2c's the angle's own (`GN 0`), so that distance is the ground models' too. No
/// registration covers these, so nothing but the route and the basis is asserted.
#[test]
fn the_junctions_over_ground_are_printed_beside_nec2c() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hallen-dev/decks");
    let scratch = common::TempDir::new("hallen-dev-over-ground");
    const FINITE: &str = "GE 0\nGN 2 0 0 0 13 0.005";
    let mut nearer = 0;
    for (name, up, ground, limit, nec) in ROWS_OVER_GROUND {
        for (mesh, nec) in ["s1", "s3"].iter().zip(nec) {
            let text = std::fs::read_to_string(dir.join(format!("{name}.U.{mesh}.nec")))
                .expect("a development deck");
            let raise = |l: &str| -> String {
                let mut f: Vec<String> = l.split_whitespace().map(str::to_string).collect();
                if f[0] == "GW" {
                    for z in [5, 8] {
                        f[z] = format!("{:.7}", f[z].parse::<f64>().expect("a height") + up);
                    }
                }
                f.join(" ") + "\n"
            };
            let card = if ground == "perfect" {
                "GE 0\nGN 1"
            } else {
                FINITE
            };
            let text = text.lines().map(raise).collect::<String>();
            assert!(text.contains("\nGE 0\n"), "{name}");
            let text = text.replace("GE 0", card);
            let parsed = nec_parser::parse(&text).expect("parses").deck;
            let segs: Vec<Segment> = nec_solver::build_geometry(&parsed).expect("geometry");
            let model = ground_model_from_deck(&parsed);
            assert!(!matches!(model, GroundModel::FreeSpace), "{name}");
            f15_like::assert_not_family_like(&parsed, &segs, &model, 14e6);
            let deck = scratch.join("over.nec");
            std::fs::write(&deck, &text).expect("write the deck");
            let limit = C::new(limit.0, limit.1);
            let [lin, pulse] = ["linear", "pulse"].map(|b| z(&deck, b, &[], "graph"));
            let d = [lin, pulse, C::new(nec.0, nec.1)].map(|v| (v - limit).norm());
            println!(
                "{name} {ground:10} {mesh}: linear {lin:.3} at {:.3} ohm, pulse {pulse:.3} at {:.3}, nec2c at {:.3}",
                d[0], d[1], d[2]
            );
            nearer += usize::from(d[0] < d[1]);
        }
    }
    println!("linear is the nearer to nec2c's limit on {nearer} of 12");
}

/// A receive sweep under the linear basis is its single directions (PR 9 spec §19 item 3):
/// on DW-v at 21 + 21 segments and on DC-L on perfect ground, two arrivals in θ by two in
/// φ, each row the largest current of that direction's own run over the sweep's largest,
/// to the four decimals of a decibel the report prints. It says `linear` once. On DJ-b, a
/// junction, too (PR 9i).
#[test]
fn a_linear_receive_sweep_is_its_single_directions() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hallen-dev/decks");
    let scratch = common::TempDir::new("hallen-dev-sweep");
    for (name, from) in [
        ("DW-v.U.s3", "EX 1 1 1 0 60 20 0"),
        ("DC-L.U.s1", "EX 0 1 1 0 1 0"),
        ("DJ-b.U.s1", "EX 0 1 4 0 1 0"),
    ] {
        let text = std::fs::read_to_string(dir.join(format!("{name}.nec"))).expect("the deck");
        let run = |ex: &str, basis: &str| -> String {
            assert!(text.contains(from), "{name}");
            let text = text.replace(from, ex);
            let parsed = nec_parser::parse(&text).expect("parses").deck;
            let segs: Vec<Segment> = nec_solver::build_geometry(&parsed).expect("geometry");
            let ground = ground_model_from_deck(&parsed);
            f15_like::assert_not_family_like(&parsed, &segs, &ground, 14e6);
            let deck = scratch.join("receive.nec");
            std::fs::write(&deck, &text).expect("write the deck");
            let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
                .args(["--exec", "cpu", "--hallen-basis", basis])
                .arg(&deck)
                .output()
                .expect("run fnec");
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{name}: {stderr}");
            assert_eq!(common::diag_field(&stderr, "current_basis"), Some(basis));
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        // The table under the line `title`, its rows of `n` numbers.
        let rows = |out: &str, title: &str, n: usize| -> Vec<Vec<f64>> {
            out.lines()
                .skip_while(|l| *l != title)
                .skip(1)
                .take_while(|l| !l.is_empty())
                .filter_map(|l| l.split_whitespace().map(|x| x.parse().ok()).collect())
                .filter(|r: &Vec<f64>| r.len() == n)
                .collect()
        };
        let sweep = |basis: &str| {
            rows(
                &run("EX 1 2 2 0 40 20 10 30 50", basis),
                "RECEIVE_PATTERN",
                3,
            )
        };
        let linear = sweep("linear");
        let peaks: Vec<f64> = linear
            .iter()
            .map(|r| {
                let single = run(&format!("EX 1 1 1 0 {} {} 10", r[0], r[1]), "linear");
                let i = rows(&single, "CURRENTS", 6);
                i.iter().map(|c| c[2].hypot(c[3])).fold(0.0, f64::max)
            })
            .collect();
        let top = peaks.iter().copied().fold(0.0, f64::max);
        let directions: Vec<[f64; 2]> = linear.iter().map(|r| [r[0], r[1]]).collect();
        assert_eq!(
            directions,
            [[40.0, 20.0], [40.0, 70.0], [70.0, 20.0], [70.0, 70.0]]
        );
        for (r, p) in linear.iter().zip(&peaks) {
            let want = 20.0 * (p / top).log10();
            println!("{name}: {r:?} dB, {want:.5} from its own run");
            assert!((r[2] - want).abs() < 1.5e-4, "{name}: {r:?} against {want}");
        }
        // The rows differ, and are not the pulse basis's.
        let low = linear.iter().map(|r| r[2]).fold(0.0, f64::min);
        assert!(low < -0.5, "{name}: {linear:?}");
        assert_ne!(linear, sweep("pulse"), "{name}");
    }
}

/// R5 (PR 9 spec §18.R): the Sommerfeld correction is the pulse basis's, taken unchanged
/// on the currents a solve hands it, which under the linear basis are the hats' values at
/// the midpoints. It opens with the route on every straight wire over finite ground, not
/// only on DG-f, so its size is printed in both bases on DG-f's wire, DG-s's, and an
/// upright one of 0.35 λ, 0.10 λ up. The two bases' currents differ by their own errors,
/// and the corrections by as much: under 2 % of the correction is asked. Measured
/// 1.07, 1.16 and 0.33 % (about 0.4 % was expected at this mesh).
#[test]
fn the_sommerfeld_correction_is_the_same_in_both_bases() {
    let dir = common::TempDir::new("hallen-dev-somm");
    let finite = "GE 0\nGN 2 0 0 0 13 0.005\n";
    let mut failures = Vec::new();
    for (name, card, route) in [
        (
            "DG-f",
            "GW 1 15 -5.3534368 0 2.1413747 5.3534368 0 2.1413747 0.001",
            "plain",
        ),
        (
            "DG-s's wire",
            "GW 1 15 -4.6362123 0 3.7474058 4.6362123 0 9.1008426 0.001",
            "paths",
        ),
        (
            "upright",
            "GW 1 15 0 0 2.1413747 0 0 9.6361862 0.001",
            "plain",
        ),
    ] {
        let text = format!("CE\n{card}\n{finite}EX 0 1 8 0 1 0\nFR 0 1 0 0 14 0\nEN\n");
        let parsed = nec_parser::parse(&text).expect("parses").deck;
        let segs: Vec<Segment> = nec_solver::build_geometry(&parsed).expect("geometry");
        f15_like::assert_not_family_like(&parsed, &segs, &ground_model_from_deck(&parsed), 14e6);
        let deck = dir.join("somm.nec");
        std::fs::write(&deck, &text).expect("write the deck");
        let dz = |basis: &str| {
            let at = |solver: &str| z(&deck, basis, &["--ground-solver", solver], route);
            at("sommerfeld") - at("rcm")
        };
        let (pulse, linear) = (dz("pulse"), dz("linear"));
        let apart = (linear - pulse).norm() / pulse.norm();
        println!(
            "R5 {name}: the correction is {:.4} {:+.4}j Ω in pulse, {:.4} {:+.4}j in linear, \
             {:.2} % apart (stop above 2 %)",
            pulse.re,
            pulse.im,
            linear.re,
            linear.im,
            100.0 * apart
        );
        assert!(pulse.norm() > 0.1, "{name}: no correction");
        if apart.is_nan() || apart > 0.02 {
            failures.push(format!("{name}: {pulse} and {linear}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
