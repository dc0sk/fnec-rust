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
use std::process::Command;

mod common;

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

const HALLEN: &[&str] = &["--solver", "hallen"];
const MPIE: &[&str] = &["--solver", "mpie"];

fn solve(deck: &str, args: &[&str]) -> (f64, f64) {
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
            "GW 1 1 {} {} {} {} {} {} {rad}",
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
/// times about 1.3, rounded up, floor 0.3 %. Hallen radius 3.01 / 1.08 / 0.06;
/// Hallen length 4.09 / 1.94 / 0.98; MPIE length 2.22 / 0.83 / 0.61.
const CAPS_RADIUS_HALLEN: [f64; 3] = [4.0, 1.5, 0.3];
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
/// 79.859 + j42.174 at 189. Hallén 79.118 + j39.223, 79.635 + j41.186, 79.881 +
/// j42.123.
/// (A uniform 1 mm wire converges the same way: nec2c 79.647 + j42.268 at 189,
/// Hallén 79.609 + j41.630.) The MPIE, each segment its own radius, 78.842 +
/// j41.719, 79.485 + j42.738, 79.803 + j43.121. That the three agree says little
/// about tapers: this one is thin below the feed and thick above, and the two
/// arms' errors cancel — a taper symmetric about the feed separates them, and
/// there nec2c is no reference (`mpie_mixed_radii.rs`, FND-252). Hallén warns.
/// Hallén is banded against nec2c at each mesh (3.01, 1.08, 0.06 % measured); the
/// MPIE is NOT: its distance to nec2c is 0.50, 0.67, 1.05 % and grows with the
/// mesh, which is FND-252's radius-change territory, not a defect here.
#[test]
fn a_radius_taper_is_its_twin_and_approaches_nec2c() {
    for args in [HALLEN, MPIE] {
        same(
            solve(&deck(&gc(21, 1.0, 0.0005, 0.002), 11), args),
            solve(&deck(&twin(21, 1.0, 0.0005, 0.002), 11), args),
            &format!("radius taper vs its twin, {args:?}"),
        );
    }
    let zs: Vec<(f64, f64)> = MESHES
        .iter()
        .map(|&(ns, _, feed)| solve(&deck(&gc(ns, 1.0, 0.0005, 0.002), feed), HALLEN))
        .collect();
    approaches(&zs, &NEC2C_RADIUS, CAPS_RADIUS_HALLEN, "radius taper").unwrap();
    let (_, stderr) = fnec(&deck(&gc(21, 1.0, 0.0005, 0.002), 11), MPIE).expect("solves");
    assert!(!stderr.contains("radius"), "{stderr}");
    let (_, stderr) = fnec(&deck(&gc(21, 1.0, 0.0005, 0.002), 11), HALLEN).expect("solves");
    assert!(
        stderr.contains("tapers in radius along its length") && stderr.contains("--solver mpie"),
        "{stderr}"
    );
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
/// taper, its radii included. Hallén at 21 segments is 0.11 % from nec2c's figure
/// (cap 1.5 %; the radii reversed would be 4.5 % away, so this is a second
/// direction check). The MPIE is held to its twin only: with RDEL 1.05 the centre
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
    let z = solve(&deck(&gc(21, 1.05, 0.0005, 0.002), 11), HALLEN);
    assert!(
        100.0 * dist(z, (95.595, 44.110)) / 95.595f64.hypot(44.110) <= 1.5,
        "both tapers, Hallén {z:?} vs nec2c 95.595 + j44.110"
    );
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
