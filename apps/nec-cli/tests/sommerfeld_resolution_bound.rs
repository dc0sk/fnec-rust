// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// FND-325: `--ground-solver sommerfeld` samples its reaction sum once per segment
// pair, and over a ground closer than a segment's length the kernel's peak is kept
// and its cancelling lobe never sampled: a λ/2 dipole 0.02 m up on 0.238 m segments
// read 1185.64 + j132187.3 Ω, exit 0, against nec2c's 177.86 + j255.89 — and the
// low-ground warning named the flag as the remedy. The correction now declines a
// segment longer than its height (naming the MPIE), caveats itself below 0.01 λ,
// and the warning names it only where it applies inside both bounds.
//
// Every nec2c number below is nec2c 1.3.1 on the test's own deck text
// (`horizontal(h, n, feed)` or `TILT3` with `XQ`; one card per line), captured
// 2026-11-14 with `nec2c -i deck.nec -o deck.out`, ANTENNA INPUT PARAMETERS row.
// nec2c is the reference at σ = 0.005: outside FND-239's non-reference regime
// (σ ≥ 1e5), and it and the MPIE converge to each other under refinement on the
// 0.02 m deck (0.1 % apart at 441 segments, FND-325's row).

use std::process::{Command, Output};

mod common;

/// A 5 m horizontal wire `h` metres over `GN 2` 13 / 0.005 at 29.9 MHz (λ = 10.03 m),
/// `n` segments, fed at `feed` — the finding's deck, as nec2c ran it.
fn horizontal(h: f64, n: u32, feed: u32) -> String {
    format!(
        "CE\nGW 1 {n} -2.5 0 {h} 2.5 0 {h} 0.001\nGE 0\nEX 0 1 {feed} 0 1 0\n\
         GN 2 0 0 0 13 0.005\nFR 0 1 0 0 29.9 0\nXQ\nEN\n"
    )
}

/// The same 5 m wire tilted 3°, its low end 0.02 m up: the general (non-horizontal)
/// branch, whose grid has the same defect (lowest-midpoint Δ/z = 9.1). nec2c
/// 119.72 + j121.94; the shipped correction read 99.79 − j214.51, X sign-wrong.
const TILT3: &str = "CE\nGW 1 21 -2.4966 0 0.02 2.4966 0 0.28168 0.001\nGE 0\nEX 0 1 11 0 1 0\n\
                     GN 2 0 0 0 13 0.005\nFR 0 1 0 0 29.9 0\nXQ\nEN\n";

/// `args`, in the pulse basis unless they name a basis or a solver: the correction after
/// the solve is that basis's. The default basis has the surface wave in the solve
/// (FND-526, `surface_wave_cli.rs`).
fn in_pulse<'a>(args: &[&'a str]) -> Vec<&'a str> {
    let named = args.contains(&"--hallen-basis") || args.contains(&"--solver");
    let basis: &[&str] = if named {
        &[]
    } else {
        &["--hallen-basis", "pulse"]
    };
    [args, basis].concat()
}

fn fnec(args: &[&str], deck: &str) -> Output {
    let path = common::TempDeck::new("somm-bound.nec", deck);
    Command::new(env!("CARGO_BIN_EXE_fnec"))
        .args(in_pulse(args))
        .arg(path.path())
        .output()
        .expect("run fnec")
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// Every FEEDPOINTS row, verbatim (TAG SEG V_RE V_IM I_RE I_IM Z_RE Z_IM).
fn feed_rows(o: &Output) -> Vec<String> {
    stdout(o)
        .lines()
        .filter(|l| {
            let p: Vec<&str> = l.split_whitespace().collect();
            p.len() == 8 && p[0].parse::<u32>().is_ok() && p[1].parse::<u32>().is_ok()
        })
        .map(str::to_string)
        .collect()
}

fn feed_z(o: &Output) -> (f64, f64) {
    let rows = feed_rows(o);
    let p: Vec<&str> = rows
        .first()
        .expect("a feedpoint row")
        .split_whitespace()
        .collect();
    (p[6].parse().unwrap(), p[7].parse().unwrap())
}

/// |Z − Z_ref| / |Z_ref|.
fn rel(z: (f64, f64), r: (f64, f64)) -> f64 {
    (z.0 - r.0).hypot(z.1 - r.1) / r.0.hypot(r.1)
}

const DECLINED_RESOLUTION: &str = "solved by the ground's reflection coefficient alone";
const SOMMERFELD_REMEDY: &str = "`--ground-solver sommerfeld`";
const MPIE_REMEDY: &str = "re-run with `--solver mpie`";
const BAND_CAVEAT: &str = "below the 0.01 λ the correction is measured accurate to";

/// The run succeeded, declined for resolution, said so naming the MPIE, and
/// reported the plain run's impedance unchanged.
fn assert_declines(label: &str, deck: &str) {
    let somm = fnec(&["--ground-solver", "sommerfeld"], deck);
    let plain = fnec(&[], deck);
    let err = stderr(&somm);
    assert!(
        somm.status.success(),
        "{label}: exit {:?}\n{err}",
        somm.status
    );
    common::assert_diag_field(&err, "gsolver", "sommerfeld-declined-resolution");
    assert!(
        err.contains(DECLINED_RESOLUTION),
        "{label}: no decline:\n{err}"
    );
    let decline = err
        .lines()
        .find(|l| l.contains(DECLINED_RESOLUTION))
        .unwrap();
    assert!(
        decline.contains("re-run with `--solver mpie`"),
        "{label}: the decline must name the MPIE: {decline}"
    );
    assert!(
        !err.contains("Z includes the surface-wave correction"),
        "{label}: a declined run claims the correction:\n{err}"
    );
    // Paired with the diag field: a decline that left the outcome `applied`
    // (or applied the delta) fails one or the other.
    assert_eq!(
        feed_rows(&somm),
        feed_rows(&plain),
        "{label}: a declined correction must report the rcm feedpoint row"
    );
}

/// G1: the finding's deck (Δ/H 11.9), the 3° tilt (general branch, Δ/z 9.1) and
/// the boundary deck (Δ/H 1.59, where the shipped correction read X +18 % from
/// nec2c's 110.13 + j88.807) all decline. A bound loosened to 2× passes the
/// first two and applies on the third.
#[test]
fn a_segment_longer_than_its_height_declines_the_correction() {
    let finding = horizontal(0.02, 21, 11);
    assert_declines("H 0.02 m, 21 segments", &finding);
    // The rcm row it keeps: 31.02 + j18.77, not the corrected 1185.64 + j132187.3 the finding reported.
    let z = feed_z(&fnec(&["--ground-solver", "sommerfeld"], &finding));
    assert!(
        (z.0 - 31.02).abs() < 0.05 && (z.1 - 18.77).abs() < 0.05,
        "the finding deck: {z:?}"
    );
    assert_declines("3° tilt, low end 0.02 m", TILT3);
    assert_declines(
        "H 0.15 m, 21 segments (the boundary)",
        &horizontal(0.15, 21, 11),
    );
}

/// G1's negative controls: a mesh inside the bound still takes the correction
/// and lands within 3 % of nec2c. A bound tightened to 0.5× declines both.
#[test]
fn segments_no_longer_than_their_height_still_take_the_correction() {
    for (label, deck, nec2c) in [
        // Δ/H 0.79, 0.030 λ. nec2c 86.445 + j56.522; measured 85.71 + j55.23
        // (1.4 %), rcm 33.55 + j30.83.
        (
            "H 0.30 m at 29.9 MHz",
            horizontal(0.3, 21, 11),
            (86.445, 56.522),
        ),
        // `sommerfeld_ground_cli.rs`'s geometry over GN 2: Δ/H 0.95, 0.025 λ.
        // nec2c 87.797 + j68.626 on this deck text; measured 86.90 + j67.68 (1.2 %),
        // rcm 30.70 + j34.15.
        (
            "H 0.528 m at 14.2 MHz",
            "CE\nGW 1 21 -5.278 0 0.528 5.278 0 0.528 0.001\nGE 0\nEX 0 1 11 0 1 0\n\
             GN 2 0 0 0 13 0.005\nFR 0 1 0 0 14.2 0\nXQ\nEN\n"
                .to_string(),
            (87.797, 68.626),
        ),
    ] {
        let somm = fnec(&["--ground-solver", "sommerfeld"], &deck);
        let err = stderr(&somm);
        assert!(somm.status.success(), "{label}:\n{err}");
        common::assert_diag_field(&err, "gsolver", "sommerfeld-applied");
        assert!(!err.contains("declined"), "{label}: declined:\n{err}");
        assert!(
            !err.contains(BAND_CAVEAT),
            "{label}: inside the band:\n{err}"
        );
        let z = feed_z(&somm);
        let plain = feed_z(&fnec(&[], &deck));
        assert!(
            rel(z, nec2c) < 0.03 && rel(plain, nec2c) > 0.3,
            "{label}: corrected {z:?}, rcm {plain:?}, nec2c {nec2c:?}: {:.2} %",
            100.0 * rel(z, nec2c)
        );
    }
}

/// The low-ground warning line of a run's stderr.
fn low_ground_line(err: &str) -> String {
    err.lines()
        .find(|l| l.contains("above finite ground (below ~0.1 λ)"))
        .unwrap_or_else(|| panic!("no low-ground warning:\n{err}"))
        .to_string()
}

/// G2: advice equals cure. On a deck the correction declines, the low-ground
/// warning names the MPIE alone; inside the bound it names both — on the main
/// command, on an FR sweep and on `fnec converge`.
#[test]
fn the_low_ground_warning_names_the_correction_only_where_it_cures() {
    // 0.02 m is also below the 0.01 λ band, which withholds the advice on its own;
    // 0.15 m (0.015 λ, Δ/H 1.59) is above it, so only the mesh bound can.
    let low = horizontal(0.02, 21, 11);
    let coarse = horizontal(0.15, 21, 11);
    let ok = horizontal(0.3, 21, 11);
    let sweep = |d: &str| d.replace("FR 0 1 0 0 29.9 0", "FR 0 3 0 0 29.9 0.1");
    for (label, args, decks_declined, deck_ok) in [
        (
            "main command",
            vec![],
            vec![low.clone(), coarse.clone()],
            ok.clone(),
        ),
        (
            "FR sweep",
            vec![],
            vec![sweep(&low), sweep(&coarse)],
            sweep(&ok),
        ),
        (
            "converge",
            vec!["converge", "--factors", "1,3"],
            vec![low.clone(), coarse.clone()],
            ok.clone(),
        ),
    ] {
        for deck in &decks_declined {
            let declined = low_ground_line(&stderr(&fnec(&args, deck)));
            assert!(
                declined.contains(MPIE_REMEDY) && !declined.contains(SOMMERFELD_REMEDY),
                "{label}: a declined deck's warning: {declined}"
            );
        }
        let applies = low_ground_line(&stderr(&fnec(&args, &deck_ok)));
        assert!(
            applies.contains(MPIE_REMEDY) && applies.contains(SOMMERFELD_REMEDY),
            "{label}: a deck inside the bound: {applies}"
        );
    }
}

/// G3: `fnec converge` and `fnec match` carry the decline. Converge's rows are
/// the rcm study's and the decline is said once, naming the meshes it hit (1×:
/// Δ/H 11.9, 3×: 3.97); match prices the rcm impedance and the child solve's
/// decline reaches its stderr.
#[test]
fn converge_and_match_carry_the_decline() {
    let deck = horizontal(0.02, 21, 11);
    let args = ["converge", "--factors", "1,3"];
    let somm = fnec(
        &[&args[..], &["--ground-solver", "sommerfeld"]].concat(),
        &deck,
    );
    let plain = fnec(&args, &deck);
    let err = stderr(&somm);
    assert!(somm.status.success(), "converge:\n{err}");
    let mesh_rows = |o: &Output| -> Vec<String> {
        stdout(o)
            .lines()
            .filter(|l| l.trim_start().starts_with("MESH "))
            .map(str::to_string)
            .collect()
    };
    assert!(
        !mesh_rows(&plain).is_empty(),
        "no MESH rows:\n{}",
        stdout(&plain)
    );
    // Each MESH line names the model it priced (FND-481); the numbers are the same.
    let untagged = |o: &Output, tag: &str| -> Vec<String> {
        mesh_rows(o)
            .iter()
            .map(|l| {
                // The tag sits before the line's last field, ` BASIS pulse` (FND-504).
                l.strip_suffix(" BASIS pulse")
                    .and_then(|l| l.strip_suffix(tag))
                    .map(|l| format!("{l} BASIS pulse"))
                    .unwrap_or_else(|| panic!("no `{tag} BASIS pulse`: {l}"))
            })
            .collect()
    };
    assert_eq!(
        untagged(&somm, " GSOLVER sommerfeld-declined-resolution"),
        untagged(&plain, " GSOLVER rcm"),
        "converge applied a declined correction"
    );
    let declines: Vec<&str> = err
        .lines()
        .filter(|l| l.contains(DECLINED_RESOLUTION))
        .collect();
    assert_eq!(declines.len(), 1, "one decline per run:\n{err}");
    assert!(
        declines[0].starts_with("warning: converge: ")
            && declines[0].contains("(declined at mesh 1x, 3x;"),
        "{}",
        declines[0]
    );
    assert!(
        err.contains("gsolver=sommerfeld-declined-resolution"),
        "{err}"
    );

    let z_load = |o: &Output| {
        stdout(o)
            .lines()
            .find(|l| l.starts_with("Z_LOAD "))
            .map(str::to_string)
            .unwrap_or_else(|| panic!("no Z_LOAD:\n{}", stdout(o)))
    };
    let m_somm = fnec(&["match", "--ground-solver", "sommerfeld"], &deck);
    let m_plain = fnec(&["match"], &deck);
    assert!(m_somm.status.success(), "match:\n{}", stderr(&m_somm));
    assert_eq!(z_load(&m_somm), z_load(&m_plain));
    assert!(
        stderr(&m_somm).contains(DECLINED_RESOLUTION),
        "{}",
        stderr(&m_somm)
    );
}

/// G4: below 0.01 λ a resolved mesh takes the correction with a caveat, and the
/// low-ground warning no longer recommends it. λ/2 at 0.05 m (0.005 λ) on 189
/// segments (Δ/H 0.53): nec2c 148.71 + j170.92. The caveat says "R 6–23 % low";
/// the value is pinned within 15 % so the sentence is a measured band, not prose.
/// Measured 131.30 + j166.15 (2026-12-17): 8.0 % from nec2c, R 11.7 % low; rcm
/// 31.25 + j21.84. Before #681 (FND-354, FND-365) the correction read its kernel
/// from a coarse grid and gave 131.41 + j184.65 (2026-11-14, 9.7 %) (FND-501).
#[test]
fn below_the_measured_band_the_correction_is_caveated_and_not_recommended() {
    let deck = horizontal(0.05, 189, 95);
    let somm = fnec(&["--ground-solver", "sommerfeld"], &deck);
    let err = stderr(&somm);
    assert!(somm.status.success(), "{err}");
    // FND-497: the diag line says the correction applied below its band, and
    // the JSON record of the same deck says what the diag line says.
    common::assert_diag_field(&err, "gsolver", BELOW_BAND);
    let json = fnec(
        &["--ground-solver", "sommerfeld", "--output-format", "json"],
        &deck,
    );
    assert!(json.status.success(), "{}", stderr(&json));
    assert_eq!(
        common::assert_json_gsolver_matches_diag(&stdout(&json), &stderr(&json)),
        [Some(BELOW_BAND.to_string())]
    );
    let info = err
        .lines()
        .find(|l| l.contains("Z includes the surface-wave correction"))
        .unwrap_or_else(|| panic!("no info line:\n{err}"));
    assert!(
        info.contains(BAND_CAVEAT) && info.contains("0.0050 λ") && info.contains("--solver mpie"),
        "{info}"
    );
    let nec2c = (148.71, 170.92);
    let z = feed_z(&somm);
    assert!(rel(z, nec2c) < 0.15, "{z:?} vs nec2c {nec2c:?}");
    let plain = low_ground_line(&stderr(&fnec(&[], &deck)));
    assert!(
        plain.contains(MPIE_REMEDY) && !plain.contains(SOMMERFELD_REMEDY),
        "below the band the warning must not recommend the correction: {plain}"
    );

    // 0.30 m (0.030 λ): no caveat (the recommendation there is G2's), and the
    // in-band value exactly (FND-497).
    let above = stderr(&fnec(
        &["--ground-solver", "sommerfeld"],
        &horizontal(0.3, 21, 11),
    ));
    assert!(
        above.contains("Z includes the surface-wave correction") && !above.contains(BAND_CAVEAT),
        "{above}"
    );
    common::assert_diag_field(&above, "gsolver", "sommerfeld-applied");
}

/// The `gsolver` value of a correction applied below its measured band (FND-497).
const BELOW_BAND: &str = "sommerfeld-applied-below-band";

/// The `fnec match` note a block solved below the band carries (FND-497).
const MATCH_BELOW_BAND_NOTE: &str = "the Sommerfeld correction applied below the 0.01 λ it is \
     measured accurate to (sommerfeld-applied-below-band): the matched resistance reads low; \
     --solver mpie is the measured remedy";

/// A sweep that crosses 0.01 λ while applying at both points: the 5 m wire
/// 0.09 m up on 63 segments (0.079 m, Δ/H 0.88), 29.9 MHz (0.0090 λ) and
/// 33.5 MHz (0.0101 λ). At 35 MHz the feed is past the current's maximum, and the
/// correction applies with FND-415's warning instead.
fn crossing_sweep() -> String {
    horizontal(0.09, 63, 32).replace("FR 0 1 0 0 29.9 0", "FR 0 2 0 0 29.9 3.6")
}

/// FND-497: a sweep's records say, point by point, which side of the band the
/// correction applied on — below-band, then applied — and each equals its
/// point's diag line. The value was one `sommerfeld-applied` for both.
#[test]
fn a_sweep_across_the_band_names_each_points_side_of_it() {
    let o = fnec(
        &["--ground-solver", "sommerfeld", "--output-format", "json"],
        &crossing_sweep(),
    );
    let err = stderr(&o);
    assert!(o.status.success(), "{err}");
    assert_eq!(
        common::assert_json_gsolver_matches_diag(&stdout(&o), &err),
        [
            Some(BELOW_BAND.to_string()),
            Some("sommerfeld-applied".to_string())
        ]
    );
    // The caveat names the lower point's height, once for the run.
    assert!(
        err.contains(BAND_CAVEAT) && err.contains("0.0090 λ"),
        "{err}"
    );
}

/// FND-497: `fnec match` notes exactly the block solved below the band, in its
/// text report and in its JSON `notes`, and that block carries no decline note:
/// the impedance matched includes the correction.
#[test]
fn match_notes_exactly_the_block_below_the_band() {
    let sweep = crossing_sweep();
    let args = ["match", "--ground-solver", "sommerfeld"];
    let text = fnec(&args, &sweep);
    assert!(text.status.success(), "{}", stderr(&text));
    let notes: Vec<String> = stdout(&text)
        .lines()
        .filter(|l| l.starts_with("NOTE "))
        .map(str::to_string)
        .collect();
    assert_eq!(
        notes,
        [format!("NOTE {MATCH_BELOW_BAND_NOTE}")],
        "{notes:?}"
    );
    // The one note sits in the first (29.9 MHz) block.
    let first_block = stdout(&text)
        .split("MATCH_RESULT")
        .nth(1)
        .expect("a block")
        .to_string();
    assert!(
        first_block.contains("FREQ_MHZ 29.900000") && first_block.contains(MATCH_BELOW_BAND_NOTE),
        "{first_block}"
    );

    let json = fnec(&[&args[..], &["--output-format", "json"]].concat(), &sweep);
    assert!(json.status.success(), "{}", stderr(&json));
    let v: serde_json::Value = serde_json::from_slice(&json.stdout).expect("json");
    let blocks: Vec<(f64, Vec<String>)> = v["blocks"]
        .as_array()
        .expect("blocks")
        .iter()
        .map(|b| {
            let notes = b["notes"]
                .as_array()
                .expect("notes")
                .iter()
                .map(|n| n.as_str().expect("a string").to_string())
                .collect();
            (b["freq_mhz"].as_f64().expect("freq"), notes)
        })
        .collect();
    assert_eq!(
        blocks,
        [
            (29.9, vec![MATCH_BELOW_BAND_NOTE.to_string()]),
            (33.5, vec![])
        ]
    );
}

/// FND-497: `fnec converge` on the G4 deck (0.005 λ): every mesh applied below
/// the band, so the row is one ground model and not "not-comparable". Measured
/// 2026-12-17 (this branch): 1x 131.30 + j166.15, 3x 131.51 + j166.60 in the
/// pulse basis, SETTLED undecided (two meshes).
#[test]
fn converge_below_the_band_compares_its_meshes() {
    let o = fnec(
        &[
            "converge",
            "--factors",
            "1,3",
            "--ground-solver",
            "sommerfeld",
        ],
        &horizontal(0.05, 189, 95),
    );
    let out = stdout(&o);
    assert!(o.status.success(), "{}", stderr(&o));
    let meshes: Vec<&str> = out.lines().filter(|l| l.starts_with("MESH ")).collect();
    assert!(
        meshes.len() == 2
            && meshes
                .iter()
                .all(|m| m.ends_with(&format!("GSOLVER {BELOW_BAND} BASIS pulse"))),
        "{out}"
    );
    assert!(
        out.contains("SETTLED ") && !out.contains("not-comparable"),
        "{out}"
    );
}

/// G6 (FND-240): the remedy the decline names is accurate where it names it. The
/// MPIE on the finding's deck and on three times its mesh against nec2c on nine times:
/// nec2c reads 177.86 + j255.89, 183.63 + j258.92 and 186.20 + j260.39 at 1×, 3× and 9×,
/// still rising; the MPIE 187.33 + j260.88 and 188.00 + j261.30, 0.4 % and 0.6 % off
/// (FND-527), where it was 4.6 % and 1.4 % off with straight-line currents.
#[test]
fn the_mpie_the_decline_names_is_accurate_on_the_finding_deck() {
    let gaps: Vec<f64> = [
        (horizontal(0.02, 21, 11), (186.20, 260.39)),
        (horizontal(0.02, 63, 32), (186.20, 260.39)),
    ]
    .iter()
    .map(|(deck, nec2c)| {
        let o = fnec(&["--solver", "mpie"], deck);
        assert!(o.status.success(), "{}", stderr(&o));
        rel(feed_z(&o), *nec2c)
    })
    .collect();
    assert!(
        gaps.iter().all(|g| *g < 0.01),
        "MPIE vs nec2c: {:.2} % at 1x, {:.2} % at 3x",
        100.0 * gaps[0],
        100.0 * gaps[1]
    );
}

/// A straight wire `len` long, its centre `h` up, tilted `tilt` degrees in the xz
/// plane, `n` segments fed at `feed`, over `GN 2` 13 / 0.005 at 29.9 MHz.
fn tilted(len: f64, h: f64, tilt: f64, n: u32, feed: u32) -> String {
    let a = tilt.to_radians();
    let (dx, dz) = (len / 2.0 * a.cos(), len / 2.0 * a.sin());
    format!(
        "CE\nGW 1 {n} {:.5} 0 {:.5} {:.5} 0 {:.5} 0.001\nGE 0\nEX 0 1 {feed} 0 1 0\n\
         GN 2 0 0 0 13 0.005\nFR 0 1 0 0 29.9 0\nXQ\nEN\n",
        -dx,
        h - dz,
        dx,
        h + dz
    )
}

/// G5a (FND-354): the correction read its kernel off a uniform 256-point ρ grid, a
/// step of `L/255` against a peak `2H` wide, so the same 15 m wire 0.10 m up gave a
/// different answer on every mesh: X 399.55 on 157 segments and 352.69 on 315
/// (9.7 % apart; the kernel read directly is stable at 296.0 / 294.7). It now reads
/// 316.26 and 315.60 — 0.17 % apart. Needs no reference: the mesh is the control.
/// The deck is at 0.00997 λ, so the below-the-band caveat must still be there: the
/// fix does not touch the verdict.
#[test]
fn the_correction_does_not_depend_on_the_mesh_it_is_read_on() {
    let z: Vec<(f64, f64)> = [(157u32, 79u32), (315, 158)]
        .iter()
        .map(|&(n, feed)| {
            let o = fnec(
                &["--ground-solver", "sommerfeld"],
                &tilted(15.0, 0.10, 0.0, n, feed),
            );
            let err = stderr(&o);
            assert!(o.status.success(), "{n} segments:\n{err}");
            // A 1.5 λ wire: past what the correction is good for (FND-415), which
            // the label says first; the caveat on the height stays.
            common::assert_diag_field(&err, "gsolver", "sommerfeld-applied-uncertain");
            assert!(err.contains(BAND_CAVEAT), "{n} segments: caveat:\n{err}");
            feed_z(&o)
        })
        .collect();
    assert!(
        rel(z[0], z[1]) < 0.01,
        "157 segments {:?}, 315 segments {:?}: {:.2} % apart",
        z[0],
        z[1],
        100.0 * rel(z[0], z[1])
    );
}

/// G5b (FND-354): the horizontal and the general branch read two different grids,
/// so tilting a wire by a hundredth of a degree — its ends 1.3 mm apart in height —
/// moved the corrected Z by 2.06 + j1.47 Ω (15 m wire, centre 0.6 m, 189 segments).
/// Both branches now read one table: 0.001 Ω. Needs no reference.
#[test]
fn a_hundredth_of_a_degree_of_tilt_moves_the_corrected_impedance_by_nothing() {
    let z = |tilt: f64| {
        let o = fnec(
            &["--ground-solver", "sommerfeld"],
            &tilted(15.0, 0.6, tilt, 189, 95),
        );
        assert!(o.status.success(), "{}", stderr(&o));
        common::assert_diag_field(&stderr(&o), "gsolver", "sommerfeld-applied-uncertain");
        feed_z(&o)
    };
    let (flat, nudged) = (z(0.0), z(0.01));
    assert!(
        (flat.0 - nudged.0).hypot(flat.1 - nudged.1) < 0.1,
        "flat {flat:?}, 0.01° {nudged:?}"
    );
}

/// G5c (FND-354): the 3° wire against the MPIE, which reads the same table through a
/// separate integration. The 40 × 40 `(Δs, Σs)` grid left X 29 Ω low (174.74 + j41.70
/// against 176.37 + j71.09, 15.5 %); then 177.40 + j74.65, 1.9 % from the MPIE.
/// Tier: cross-solver agreement between two fnec formulations that share the
/// remainder table — not a validation. nec2c is not a reference on this 1.5 λ wire
/// at this height: its `GN 2` is not, once a segment is about a wavelength from the
/// image of another (FND-585; the rule is in `docs/corpus-validation-strategy.md`). Pinned too, so a drift of the value itself is seen.
#[test]
fn the_tilted_wire_agrees_with_the_mpie_it_shares_its_table_with() {
    let deck = tilted(15.0, 0.6, 3.0, 189, 95);
    let somm = fnec(&["--ground-solver", "sommerfeld"], &deck);
    let mpie = fnec(&["--solver", "mpie"], &deck);
    assert!(somm.status.success() && mpie.status.success());
    let (z, m) = (feed_z(&somm), feed_z(&mpie));
    assert!(
        rel(z, m) < 0.03,
        "sommerfeld {z:?} against the MPIE {m:?}: {:.2} %",
        100.0 * rel(z, m)
    );
    assert!(
        (z.0 - 177.395946).hypot(z.1 - 74.647543) < 0.5,
        "pinned value 177.40 + j74.65: {z:?}"
    );
}

/// G7 (FND-354), validation tier: the tilted branch against nec2c where nec2c is
/// credible — a 5 m wire, centre 0.3 m, 3°, 63 segments (nec2c 1.3.1, this deck
/// text, ANTENNA INPUT PARAMETERS: 88.742 + j62.100). The grid read X 61.198 (0.90 Ω
/// low); the table reads 62.011 (0.09 Ω). The only nec2c evidence for the tilted fix.
/// In the pulse basis, by name (FND-504): its own X error and the correction's cancel on
/// this mesh, and refined it misses the same limit; the test below has the linear basis.
#[test]
fn the_tilted_branch_reads_the_reactance_nec2c_does_on_a_short_wire() {
    let o = fnec(
        &["--ground-solver", "sommerfeld", "--hallen-basis", "pulse"],
        &tilted(5.0, 0.3, 3.0, 63, 32),
    );
    assert!(o.status.success(), "{}", stderr(&o));
    common::assert_diag_field(&stderr(&o), "gsolver", "sommerfeld-applied");
    let z = feed_z(&o);
    assert!(
        (z.1 - 62.100).abs() < 0.4 && (z.0 - 88.742).abs() < 3.0,
        "{z:?} against nec2c 88.742 + j62.100"
    );
}

/// The same wire in the linear basis, the default (FND-504): pinned, and nearer nec2c on
/// nine times the pieces (89.215 + j62.574) than the pulse basis is. It read
/// 87.936 + j63.603 with the correction after the solve (FND-526), and 89.219 + j62.544
/// until FND-588.
#[test]
fn the_tilted_wire_in_the_linear_basis_is_nearer_the_refined_nec2c_value() {
    let z = |extra: &[&str]| {
        let args = [&["--ground-solver", "sommerfeld", "--hallen-basis"], extra].concat();
        let o = fnec(&args, &tilted(5.0, 0.3, 3.0, 63, 32));
        assert!(o.status.success(), "{}", stderr(&o));
        common::assert_diag_field(&stderr(&o), "gsolver", "sommerfeld-applied");
        (feed_z(&o), stdout(&o))
    };
    let (linear, out) = z(&["linear"]);
    assert!(out.lines().any(|l| l == "HALLEN_BASIS linear"), "{out}");
    let (pulse, _) = z(&["pulse"]);
    assert!(
        (linear.0 - 89.288).hypot(linear.1 - 62.527) < 0.01,
        "pinned value 89.288 + j62.527: {linear:?}"
    );
    let nec2c = (89.215, 62.574);
    assert!(
        rel(linear, nec2c) < 1e-3 && rel(pulse, nec2c) > 5e-3,
        "linear {linear:?}, pulse {pulse:?}, nec2c x9 {nec2c:?}"
    );
}

/// FND-488: the resolution decline is named in the JSON record as on the
/// `diag:` line, on the finding's deck.
#[test]
fn the_json_record_names_the_resolution_decline() {
    let o = fnec(
        &["--ground-solver", "sommerfeld", "--output-format", "json"],
        &horizontal(0.02, 21, 11),
    );
    let err = stderr(&o);
    assert!(o.status.success(), "{err}");
    assert_eq!(
        common::assert_json_gsolver_matches_diag(&stdout(&o), &err),
        [Some("sommerfeld-declined-resolution".to_string())]
    );
}

/// FND-556: a λ/2 wire 0.015 λ up written as three cards, each forwards or
/// backwards, is one antenna. With the middle card backwards the correction read
/// 95.40 + j192.51 Ω for 108.07 + j93.92 (the MPIE 111.32 + j92.27), and said
/// nothing. Every other way over a ground is held to the same: none was wrong.
#[test]
fn a_card_written_backwards_changes_no_impedance() {
    let deck = |back: [bool; 3], ground: &str| {
        let x = [-2.506627, -1.520414, 1.520414, 2.506627];
        let cards: String = [12, 37, 12]
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let (a, b) = if back[i] {
                    (x[i + 1], x[i])
                } else {
                    (x[i], x[i + 1])
                };
                format!("GW {} {n} {a} 0 0.1504 {b} 0 0.1504 0.001\n", i + 1)
            })
            .collect();
        format!("CE\n{cards}GE 0\nEX 0 2 19 0 1 0\n{ground}\nFR 0 1 0 0 29.9 0\nXQ\nEN\n")
    };
    const SOIL: &str = "GN 2 0 0 0 13 0.005";
    let ways: [(&[&str], &str); 6] = [
        (
            &["--ground-solver", "sommerfeld", "--hallen-basis", "linear"],
            SOIL,
        ),
        (
            &["--ground-solver", "sommerfeld", "--hallen-basis", "pulse"],
            SOIL,
        ),
        (&["--hallen-basis", "linear"], SOIL),
        (&["--solver", "mpie"], SOIL),
        (&["--hallen-basis", "linear"], "GN 1"),
        (&["--solver", "mpie"], "GN 1"),
    ];
    for (args, ground) in ways {
        let z = |back: [bool; 3]| {
            let o = fnec(args, &deck(back, ground));
            let err = stderr(&o);
            assert!(o.status.success(), "{args:?} {ground}: {err}");
            if args.contains(&"sommerfeld") {
                common::assert_diag_field(&err, "gsolver", "sommerfeld-applied");
            }
            feed_z(&o)
        };
        let plain = z([false; 3]);
        for back in [
            [false, true, false],
            [true, false, false],
            [true, false, true],
            [true, true, true],
        ] {
            let turned = z(back);
            assert!(
                rel(turned, plain) < 1e-6,
                "{args:?} {ground}, {back:?} backwards: {turned:?} for {plain:?}"
            );
        }
    }
}
