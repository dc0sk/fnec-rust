// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! PH10-CHK-002 — the `GC` card (a tapered wire), as nec2c's `wire` builds it.
//!
//! `GW … 0` then `GC 0 0 RDEL RAD1 RAD2`: each segment `RDEL` times as long as the
//! one before, the radii geometric from `RAD1` to `RAD2`. Refused until now (and a
//! `GW` radius of 0 with it). Each taper is held two ways: the `GC` deck equals
//! its written-out twin — one `GW` per segment, coordinates and radii in Rust's
//! shortest round-trip form — in fnec, on both solvers, and nec2c 1.3.1 prints the
//! same digits for the two (captured 2026-10-15); and at each mesh fnec is within
//! a stated band of nec2c's value at that same mesh, and refining approaches
//! nec2c's finest value, each step nearer than the last (FND-333: the step check
//! alone passed a series shifted by -5, -10 or -50 ohm, a wrong `RDEL` and wrong
//! radii). Every centre-fed fixture is blind to the direction of the taper (the
//! reversed taper is the mirror antenna), so `a_reversed_taper_is_not_the_taper`
//! feeds off centre, where nec2c's two directions are 11 % and 760 % apart.
use nec_solver::{ground_model_from_deck, GroundModel, Segment};
use std::process::Command;

mod common;
#[path = "../../../crates/nec_solver/tests/support/f15_like.rs"]
#[allow(dead_code)]
mod f15_like;

/// `fnec` on `deck` with `args`: Ok((feedpoint Z, stderr)) or Err(stderr).
fn fnec(deck: &str, args: &[&str]) -> Result<((f64, f64), String), String> {
    let dir = common::TempDir::new("gc");
    let path = dir.join("deck.nec");
    std::fs::write(&path, deck).expect("write deck");
    let out = Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(args)
        .arg(&path)
        .output()
        .expect("run fnec");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.status.success() {
        return Err(stderr);
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let row: Vec<f64> = stdout
        .lines()
        .skip_while(|l| *l != "FEEDPOINTS")
        .nth(2)
        .expect("feedpoint row")
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    Ok(((row[6], row[7]), stderr))
}

const HALLEN: &[&str] = &["--solver", "hallen", "--hallen-basis", "pulse"];
const MPIE: &[&str] = &["--solver", "mpie"];
const LINEAR: &[&str] = &["--solver", "hallen", "--hallen-basis", "linear"];

fn solve(deck: &str, args: &[&str]) -> (f64, f64) {
    if args.contains(&"linear") {
        let d = nec_parser::parse(deck).expect("parses").deck;
        let segs: Vec<Segment> = nec_solver::build_geometry(&d).expect("geometry");
        let ground: GroundModel = ground_model_from_deck(&d);
        f15_like::assert_not_family_like(&d, &segs, &ground, 29.9e6);
    }
    fnec(deck, args)
        .unwrap_or_else(|e| panic!("{deck}\nwas refused: {e}"))
        .0
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn same(a: (f64, f64), b: (f64, f64), what: &str) {
    assert!(
        dist(a, b) <= 1e-9 * a.0.hypot(a.1),
        "{what}: {a:?} vs {b:?}"
    );
}

fn deck(geometry: &str, feed: u32) -> String {
    format!("CE\n{geometry}\nGE 0\nEX 0 1 {feed} 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n")
}

/// A 5 m wire on the z axis, `ns` segments, tapered `rdel`, `r1` → `r2`.
fn gc(ns: u32, rdel: f64, r1: f64, r2: f64) -> String {
    format!("GW 1 {ns} 0 0 -2.5 0 0 2.5 0\nGC 0 0 {rdel} {r1} {r2}")
}

/// The same wire written out as nec2c's `wire` makes it: one GW per segment.
fn twin(ns: u32, rdel: f64, r1: f64, r2: f64) -> String {
    sections(ns, rdel, r1, r2, 1)
}

/// [`twin`] with `k` segments in each of its `ns` sections, on tag 1 throughout: the
/// same stepped wire, finer. Fed at the middle of section `f` by segment
/// `(f - 1) * k + (k + 1) / 2`.
fn sections(ns: u32, rdel: f64, r1: f64, r2: f64, k: u32) -> String {
    let (p1, p2) = ([0.0, 0.0, -2.5], [0.0, 0.0, 2.5]);
    let mut d: [f64; 3] = std::array::from_fn(|k| p2[k] - p1[k]);
    let (mut delz, rd) = if (rdel - 1.0f64).abs() >= 1e-6 {
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        d = d.map(|c| c / len);
        (len * (1.0 - rdel) / (1.0 - rdel.powf(f64::from(ns))), rdel)
    } else {
        d = d.map(|c| c / f64::from(ns));
        (1.0, 1.0)
    };
    let rrad = (r2 / r1).powf(1.0 / (f64::from(ns) - 1.0));
    let (mut rad, mut s) = (r1, p1);
    let mut lines = Vec::new();
    for i in 0..ns {
        let mut e = [s[0] + d[0] * delz, s[1] + d[1] * delz, s[2] + d[2] * delz];
        if i + 1 == ns {
            e = p2;
        }
        lines.push(format!(
            "GW 1 {k} {} {} {} {} {} {} {rad}",
            s[0], s[1], s[2], e[0], e[1], e[2]
        ));
        delz *= rd;
        rad *= rrad;
        s = e;
    }
    lines.join("\n")
}

/// Each step nearer nec2c's value at the finest mesh than the step before, and
/// at every mesh within `caps` (a fraction of |Z|, in percent) of nec2c's value
/// at that same mesh (`nec2c`). Err names the first failure. A band at one mesh
/// would leave the coarse meshes users run unchecked; the monotone check alone
/// let a series shifted by -5 ohm through (FND-333).
fn approaches(
    zs: &[(f64, f64)],
    nec2c: &[(f64, f64); 3],
    caps: [f64; 3],
    what: &str,
) -> Result<(), String> {
    for ((z, n), cap) in zs.iter().zip(nec2c).zip(caps) {
        let pct = 100.0 * dist(*z, *n) / n.0.hypot(n.1);
        if pct > cap {
            return Err(format!(
                "{what}: {z:?} is {pct:.2} % from nec2c's {n:?} at the same mesh, cap {cap} %"
            ));
        }
    }
    let e: Vec<f64> = zs.iter().map(|z| dist(*z, nec2c[2])).collect();
    if !e.windows(2).all(|w| w[1] < w[0]) {
        return Err(format!(
            "{what}: refining does not approach nec2c: {zs:?} vs {:?}",
            nec2c[2]
        ));
    }
    Ok(())
}

/// nec2c 1.3.1 at 21 / 63 / 189 segments (captured 2026-12-05): the radius taper
/// 0.5 -> 2 mm, and the length taper RDEL 1.1 at 2 mm.
const NEC2C_RADIUS: [(f64, f64); 3] = [(79.247, 41.920), (79.655, 42.156), (79.859, 42.174)];
const NEC2C_LENGTH: [(f64, f64); 3] = [(146.99, 63.828), (149.15, 64.761), (150.10, 65.227)];
/// The caps, percent of |Z|: the distance measured on 2026-12-05 (main d7be18b)
/// times about 1.3, rounded up, floor 0.3 %. Hallen radius 3.01 / 1.08 / 0.06, before
/// each step was a node (FND-504); Hallen length 4.09 / 1.94 / 0.98; MPIE length
/// 2.22 / 0.83 / 0.61.
const CAPS_RADIUS_HALLEN: [f64; 3] = [4.0, 1.5, 0.3];
/// The radius taper in the linear basis against [`REFINED_RADIUS`]: the caps above, measured
/// 0.06 / 0.02 / 0.002 % (0.77 / 0.41 / 0.19 before FND-529, 0.17 / 0.10 / 0.05 before
/// FND-588). (The last was 1.5 % while the kernel was the reduced one, FND-524:
/// the refined value then moved by 0.2 % from 3 to 9 pieces a section; now by 0.06 %.)
const CAPS_RADIUS_LINEAR: [f64; 3] = [4.0, 1.5, 0.3];
/// The radius taper's 189 sections with 9 pieces each in fnec's OWN linear basis: no
/// outside reference exists. nec2c has not settled on a radius step (FND-252). At 27 a
/// section fnec refuses the deck (0.98 radii a piece).
const REFINED_RADIUS: (f64, f64) = (80.088602, 43.605455);
const CAPS_LENGTH_HALLEN: [f64; 3] = [5.5, 2.6, 1.3];
const CAPS_LENGTH_MPIE: [f64; 3] = [3.0, 1.2, 0.9];

/// The checker's own known-pass and known-fail inputs, no solve: the measured
/// Hallen radius series passes; the ledger's counter-examples, that series with X
/// shifted by -5, -10 or -50 ohm or scaled by 0.9 or 0.5, are refused (each of
/// them passed the monotone check alone).
#[test]
fn the_band_check_passes_the_measured_series_and_refuses_the_shifted_ones() {
    let ok = [
        (79.117975, 39.222977),
        (79.634665, 41.185513),
        (79.881098, 42.12336),
    ];
    approaches(&ok, &NEC2C_RADIUS, CAPS_RADIUS_HALLEN, "measured").expect("measured series");
    for dx in [-5.0, -10.0, -50.0] {
        let shifted = ok.map(|(r, x)| (r, x + dx));
        assert!(
            approaches(&shifted, &NEC2C_RADIUS, CAPS_RADIUS_HALLEN, "shift").is_err(),
            "X shifted by {dx} passed"
        );
    }
    for k in [0.9, 0.5] {
        let scaled = ok.map(|(r, x)| (r * k, x * k));
        assert!(
            approaches(&scaled, &NEC2C_RADIUS, CAPS_RADIUS_HALLEN, "scale").is_err(),
            "Z scaled by {k} passed"
        );
    }
    // And the one-sided direction: the monotone check alone refuses a series that
    // turns away from nec2c even inside the bands.
    let turns = [ok[0], ok[2], ok[1]];
    assert!(approaches(&turns, &NEC2C_RADIUS, [9.0; 3], "turns").is_err());
}

/// The three meshes: 21, 63 and 189 segments, `RDEL^(1/m)` so the profile is the
/// same wire's, and the feed on the segment at the same place (the centre third
/// of the coarse feed segment).
const MESHES: [(u32, f64, u32); 3] = [(21, 1.0, 11), (63, 3.0, 32), (189, 9.0, 95)];

/// A radius taper, 0.5 → 2 mm, centre-fed: nec2c 79.247 + j41.920 at 21
/// segments for the GC deck and its twin alike, 79.655 + j42.156 at 63,
/// 79.859 + j42.174 at 189. The MPIE, each segment its own radius, 78.842 +
/// j41.719, 79.485 + j42.738, 79.803 + j43.121.
///
/// Every piece is a straight run between two radius steps, and each step is a node of
/// the Hallén solve since FND-504. Pulse then reads 79.208 + j39.638, 79.723 + j41.800,
/// 79.956 + j42.771 (before, with one homogeneous solution over the whole wire, 79.118 +
/// j39.223, 79.635 + j41.186, 79.881 + j42.123: 0.06 % from nec2c at 189, by chance).
/// The first two are banded against nec2c at the same mesh (2.55, 0.40 %). The third is
/// 0.67 % from a value nec2c has not settled on, and is a regression pin.
///
/// Accuracy is judged in the linear basis, against fnec's own refined value
/// ([`REFINED_RADIUS`]): 80.092 + j43.658, 80.092 + j43.624, 80.089 + j43.607, each
/// nearer than the last.
#[test]
fn a_radius_taper_is_its_twin_and_approaches_its_refined_value() {
    for args in [HALLEN, LINEAR, MPIE] {
        same(
            solve(&deck(&gc(21, 1.0, 0.0005, 0.002), 11), args),
            solve(&deck(&twin(21, 1.0, 0.0005, 0.002), 11), args),
            &format!("radius taper vs its twin, {args:?}"),
        );
    }
    let series = |args: &[&str]| -> Vec<(f64, f64)> {
        MESHES
            .iter()
            .map(|&(ns, _, feed)| solve(&deck(&gc(ns, 1.0, 0.0005, 0.002), feed), args))
            .collect()
    };
    let pulse = series(HALLEN);
    for i in [0, 1] {
        let (n, cap) = (NEC2C_RADIUS[i], CAPS_RADIUS_HALLEN[i]);
        let pct = 100.0 * dist(pulse[i], n) / n.0.hypot(n.1);
        assert!(pct <= cap, "{:?} is {pct:.2} % from nec2c {n:?}", pulse[i]);
    }
    // No accuracy claim: what each basis prints at 189 segments.
    assert!(dist(pulse[2], (79.955969, 42.771117)) < 1e-4, "{pulse:?}");
    let linear = series(LINEAR);
    assert!(dist(linear[2], (80.088876, 43.607451)) < 1e-4, "{linear:?}");
    approaches(
        &linear,
        &[REFINED_RADIUS; 3],
        CAPS_RADIUS_LINEAR,
        "radius taper, linear",
    )
    .unwrap();
    // 21 sections of 27 pieces: the two bases settle on one value, 0.18 Ω apart, and the
    // MPIE's on the same sections is 79.993 + j43.457, 0.2 % from linear's.
    let fine = deck(&sections(21, 1.0, 0.0005, 0.002, 27), 10 * 27 + 14);
    let (p, l) = (solve(&fine, HALLEN), solve(&fine, LINEAR));
    assert!(dist(p, l) < 0.5, "refined: pulse {p:?}, linear {l:?}");
    assert!(dist(l, (80.1044, 43.6751)) < 2e-3, "{l:?}");
    // The two spellings carry the same caveats, and none says the step is not modelled.
    for args in [HALLEN, LINEAR, MPIE] {
        let lines = |g: String| -> Vec<String> {
            let (_, stderr) = fnec(&deck(&g, 11), args).expect("solves");
            assert!(!stderr.contains("tapers in radius along"), "{stderr}");
            let warnings = stderr.lines().filter(|l| l.starts_with("warning"));
            warnings.map(String::from).collect()
        };
        assert_eq!(
            lines(gc(21, 1.0, 0.0005, 0.002)),
            lines(twin(21, 1.0, 0.0005, 0.002))
        );
    }
}

/// The MPIE solves the deck's own segments: its `GC` answers are pinned to every printed
/// digit, so what the Hallén geometry does with the pieces cannot reach them. Taken again
/// when its currents became sines (FND-527).
#[test]
fn the_mpie_reads_a_taper_as_it_did() {
    for (ns, rdel, r1, r2, feed, want) in [
        (21, 1.0, 0.0005, 0.002, 11, (79.927558, 43.065948)),
        (21, 1.1, 0.002, 0.002, 11, (149.384174, 63.955215)),
        (21, 1.05, 0.0005, 0.002, 11, (96.004626, 40.511182)),
        (21, 1.0, 0.0005, 0.002, 6, (163.627394, 71.600646)),
        (63, 1.0, 0.0005, 0.002, 32, (80.025752, 43.355548)),
    ] {
        let z = solve(&deck(&gc(ns, rdel, r1, r2), feed), MPIE);
        assert!(dist(z, want) < 2e-6, "{ns} {rdel}: {z:?} vs {want:?}");
    }
}

/// A length taper, RDEL 1.1 at 21 segments, 2 mm: nec2c 146.99 + j63.828 at 21
/// for the GC deck and its twin alike, 149.15 + j64.761 at 63, 150.10 + j65.227
/// at 189. Hallén 145.77 + j57.388, 148.56 + j61.671, 149.78 + j63.650; the
/// MPIE 144.54 + j61.262, 148.22 + j63.782, 149.52 +
/// j64.416. (At 5 mm the 189-segment mesh is refused: its shortest segment is
/// 1.7 radii.) Banded against nec2c at each mesh, both solvers.
#[test]
fn a_length_taper_is_its_twin_and_approaches_nec2c() {
    for args in [HALLEN, MPIE] {
        same(
            solve(&deck(&gc(21, 1.1, 0.002, 0.002), 11), args),
            solve(&deck(&twin(21, 1.1, 0.002, 0.002), 11), args),
            &format!("length taper vs its twin, {args:?}"),
        );
        let zs: Vec<(f64, f64)> = MESHES
            .iter()
            .map(|&(ns, m, feed)| {
                solve(
                    &deck(&gc(ns, 1.1f64.powf(1.0 / m), 0.002, 0.002), feed),
                    args,
                )
            })
            .collect();
        let caps = if args == HALLEN {
            CAPS_LENGTH_HALLEN
        } else {
            CAPS_LENGTH_MPIE
        };
        approaches(&zs, &NEC2C_LENGTH, caps, &format!("length taper, {args:?}")).unwrap();
    }
    // One radius throughout: neither solver warns about a radius change.
    for args in [HALLEN, MPIE] {
        let (_, stderr) = fnec(&deck(&gc(21, 1.1, 0.002, 0.002), 11), args).expect("solves");
        assert!(!stderr.contains("changes radius"), "{stderr}");
    }
}

/// Both at once (RDEL 1.05, 0.5 → 2 mm; nec2c 95.595 + j44.110 for the GC deck
/// and its twin alike), and the cards compose as nec2c composes them: GS scales a
/// taper, its radii included. nec2c has not settled here: its 21 sections cut in 27 read
/// 97.09 + j48.02 and still move. So the linear basis is judged against its OWN refined
/// value, 96.360 + j41.354 (the MPIE's on the same sections: 96.123 + j40.989, 0.4 % off):
/// 95.966 + j40.331, 1.0 % (cap 1.5 %, as before; the radii reversed are 14 % away, so
/// this is a second direction check). Pulse reads 94.786 + j36.167, 5.2 % from that value,
/// and is a regression pin, no accuracy claim; refined it reads 96.211 + j40.919, 0.46 Ω
/// from linear. (Before FND-504 its 21 pieces read 95.624 + j44.225, 0.11 % from
/// nec2c's 21 and 2.9 % from the refined value.) The MPIE is held to its twin only: with RDEL 1.05 the centre
/// index is 37 % along the wire, the radius profile is not symmetric about the
/// feed, and the MPIE sits 5.1 % from nec2c (94.498 + j38.817 against 95.595 +
/// j44.110) with the sign following the radius direction — nec2c is no
/// reference for it here (FND-252).
#[test]
fn both_tapers_at_once_and_a_scaled_taper() {
    same(
        solve(&deck(&gc(21, 1.05, 0.0005, 0.002), 11), HALLEN),
        solve(&deck(&twin(21, 1.05, 0.0005, 0.002), 11), HALLEN),
        "length and radius taper vs its twin",
    );
    same(
        solve(&deck(&gc(21, 1.05, 0.0005, 0.002), 11), MPIE),
        solve(&deck(&twin(21, 1.05, 0.0005, 0.002), 11), MPIE),
        "length and radius taper vs its twin, MPIE",
    );
    let fine = deck(&sections(21, 1.05, 0.0005, 0.002, 27), 10 * 27 + 14);
    let (p, l) = (solve(&fine, HALLEN), solve(&fine, LINEAR));
    assert!(dist(p, l) < 0.5, "refined: pulse {p:?}, linear {l:?}");
    let z = solve(&deck(&gc(21, 1.05, 0.0005, 0.002), 11), LINEAR);
    assert!(
        100.0 * dist(z, l) / l.0.hypot(l.1) <= 1.5,
        "both tapers, linear {z:?} vs refined {l:?}"
    );
    let z = solve(&deck(&gc(21, 1.05, 0.0005, 0.002), 11), HALLEN);
    assert!(dist(z, (94.786406, 36.167155)) < 1e-4, "pulse {z:?}");
    same(
        solve(
            &deck(
                "GW 1 21 0 0 -1.25 0 0 1.25 0\nGC 0 0 1.05 .00025 .001\nGS 0 0 2",
                11,
            ),
            HALLEN,
        ),
        solve(&deck(&gc(21, 1.05, 0.0005, 0.002), 11), HALLEN),
        "GS 2 on a taper",
    );
}

/// The direction of a taper, which a centre-fed deck cannot see (its reverse is
/// its mirror image: RDEL 1.1 and 1/1.1, radii 0.5 -> 2 and 2 -> 0.5 give the
/// same digits on Hallén and in nec2c). Fed on segment 6 of 21 the two directions
/// are different antennas, and nec2c 1.3.1 (captured 2026-12-05) prints for the
/// GC deck and its twin alike: RDEL 1/1.1, 2 mm 80.491 + j42.637, reversed
/// (RDEL 1.1) 772.00 - j13.10; radii 0.5 -> 2 mm 161.25 + j70.230, reversed
/// 143.14 + j63.571. fnec, both solvers, is within 5 % of its own direction's
/// value and farther than 5 % from the other's, and equals its twin.
#[test]
fn a_reversed_taper_is_not_the_taper() {
    let near = |z: (f64, f64), n: (f64, f64)| 100.0 * dist(z, n) / n.0.hypot(n.1);
    // (name, GC deck, twin deck, nec2c for this deck, nec2c for the reverse)
    let cases = [
        (
            "RDEL 1/1.1",
            gc(21, 1.0 / 1.1, 0.002, 0.002),
            twin(21, 1.0 / 1.1, 0.002, 0.002),
            (80.491, 42.637),
            (772.00, -13.10),
        ),
        (
            "radii 0.5 -> 2 mm",
            gc(21, 1.0, 0.0005, 0.002),
            twin(21, 1.0, 0.0005, 0.002),
            (161.25, 70.230),
            (143.14, 63.571),
        ),
        (
            "radii 2 -> 0.5 mm",
            gc(21, 1.0, 0.002, 0.0005),
            twin(21, 1.0, 0.002, 0.0005),
            (143.14, 63.571),
            (161.25, 70.230),
        ),
    ];
    for (name, g, t, own, other) in cases {
        for args in [HALLEN, MPIE] {
            let z = solve(&deck(&g, 6), args);
            same(
                z,
                solve(&deck(&t, 6), args),
                &format!("{name} vs its twin, {args:?}"),
            );
            assert!(
                near(z, own) <= 5.0,
                "{name} {args:?}: {z:?} is {:.1} % from nec2c {own:?}",
                near(z, own)
            );
            assert!(
                near(z, other) > 5.0,
                "{name} {args:?}: {z:?} is within 5 % of the REVERSED taper's {other:?}"
            );
        }
    }
}

/// Refused by name, each beside a spelling that solves: what nec2c stops on (a
/// radius-0 GW with no GC after it, a GC after anything else, a zero radius), what
/// it builds wrong (a ratio of 0 or below, a negative radius, one segment given
/// two radii — nec2c silently uses RAD1), and a taper too short for the thin-wire
/// kernel (RDEL 0.6 ends at 73 µm on a 1 mm wire; fed on its third segment,
/// nec2c 125.33 + j56.663 and fnec's twin 123.13 + j37.435).
#[test]
fn what_nec2c_stops_on_or_builds_wrong_is_refused_by_name() {
    // Fed on a plain dipole beside the taper, so a one-segment taper can be built.
    let fed = |geometry: &str| {
        format!(
            "CE\n{geometry}\nGW 2 11 1 0 -2.5 1 0 2.5 .001\nGE 0\nEX 0 2 6 0 1 0\n\
             FR 0 1 0 0 29.9 0\nEN\n"
        )
    };
    let refused = |d: &str| match fnec(d, HALLEN) {
        Err(e) => e,
        Ok((z, _)) => panic!("{d}\nsolved {z:?}, expected a refusal"),
    };
    for (geometry, needle) in [
        (
            "GW 1 9 0 0 -1 0 0 1 0",
            "follow it with `GC 0 0 RDEL RAD1 RAD2`",
        ),
        (
            "GW 1 9 0 0 -1 0 0 1 .001\nGC 0 0 1 .001 .002",
            "a GC tapers the GW directly before it",
        ),
        (
            "GW 1 9 0 0 -1 0 0 1 0\nCM\nGC 0 0 1 .001 .002",
            "follow it with",
        ),
        (
            "GW 1 9 0 0 -1 0 0 1 0\nGC 0 0 0 .001 .002",
            "must be positive",
        ),
        (
            "GW 1 9 0 0 -1 0 0 1 0\nGC 0 0 -1.1 .001 .002",
            "must be positive",
        ),
        ("GW 1 9 0 0 -1 0 0 1 0\nGC 0 0 1 0 .002", "GC field 4 = '0'"),
        (
            "GW 1 9 0 0 -1 0 0 1 0\nGC 0 0 1 .001 -.002",
            "GC field 5 = '-.002'",
        ),
        (
            "GW 1 1 0 0 -1 0 0 1 0\nGC 0 0 1 .001 .002",
            "one segment cannot taper",
        ),
        (
            "GW 1 21 0 0 -2.5 0 0 2.5 0\nGC 0 0 0.6 .001 .001",
            "shorter than 2 radii",
        ),
    ] {
        let e = refused(&fed(geometry));
        assert!(e.contains(needle), "{geometry}: {e}");
    }
    let e =
        refused("CE\nGW 1 9 0 0 -1 0 0 1 0\nGC 0 0 1 .001 .002\nGE 0\nGC 0 0 1 .001 .002\nEN\n");
    assert!(e.contains("after GE"), "{e}");
    // The spellings beside them that solve.
    for geometry in [
        "GW 1 9 0 0 -1 0 0 1 0\nGC 0 0 1 .001 .002",
        "GW 1 9 0 0 -1 0 0 1 0\n\nGC 5 5 1.2 .001 .002",
        "GW 1 1 0 0 -1 0 0 1 0\nGC 0 0 1 .001 .001",
        "GW 1 21 0 0 -2.5 0 0 2.5 0\nGC 0 0 0.8 .001 .001",
    ] {
        solve(&fed(geometry), HALLEN);
    }
}

/// FND-369: a taper and its mirror image are the same antenna and must read the
/// same impedance. RDEL 1/1.1 fed on segment 6 is the mirror of RDEL 1.1 fed on
/// segment 16 (the two segment tables agree to 1e-15 m). The MPIE read the pair
/// 1.6e-2 ohm apart at 21 segments (1.7e-4 of abs Z) and 9.4e-3 at 63: its
/// near-pair integral treated the observer and source legs differently and the
/// fill keeps one triangle, so the answer followed the order of the segments.
/// Hallén is the control (it read both alike already). nec2c 80.491 + j42.637
/// for both at 21.
#[test]
fn a_taper_and_its_mirror_image_read_the_same() {
    let r = 1.1f64.powf(1.0 / 3.0);
    for (ns, rdel, feed_a, feed_b) in [(21, 1.1, 6, 16), (63, r, 17, 47)] {
        for args in [HALLEN, MPIE] {
            same(
                solve(&deck(&gc(ns, 1.0 / rdel, 0.002, 0.002), feed_a), args),
                solve(&deck(&gc(ns, rdel, 0.002, 0.002), feed_b), args),
                &format!("{ns} segments, RDEL 1/{rdel} vs {rdel}, {args:?}"),
            );
        }
    }
}

/// FND-369 over a perfect ground: the image term goes through the same
/// reaction, so the mirror pair must agree there too. The 21-segment taper
/// horizontal 0.05 m over `GN 1`: the MPIE read 0.059796 + j1.002134 and
/// 0.059798 + j1.016279 for the two orders (1.4e-2 apart on abs Z near 1).
#[test]
fn a_taper_and_its_mirror_image_read_the_same_over_a_perfect_ground() {
    let ground = |rdel: f64, feed: u32| {
        format!(
            "CE\nGW 1 21 -2.5 0 .05 2.5 0 .05 0\nGC 0 0 {rdel} .002 .002\nGE 1\nGN 1\n\
             EX 0 1 {feed} 0 1 0\nFR 0 1 0 0 29.9 0\nEN\n"
        )
    };
    for args in [HALLEN, MPIE] {
        same(
            solve(&ground(1.0 / 1.1, 6), args),
            solve(&ground(1.1, 16), args),
            &format!("0.05 m over GN 1, {args:?}"),
        );
    }
}
