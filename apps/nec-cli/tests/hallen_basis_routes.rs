// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The Hallén route table, pulse half (FND-504/505; design v2.1 §5.4; PR 3 spec §8).
//!
//! One physical wire — the F1 dipole at 21 segments, 14 MHz, 1 mm — spelled once
//! per route the CLI can take (plain, paths, graph, PEC contact, ground image,
//! current drive, plane wave, NT (on the feed, R9, and on an undriven segment
//! against its series-load twin, R9u), loads by card and by config, `--hosts`,
//! `converge`, `match`). Each case must exit 0, show the `diag:` fields that prove
//! its route was forced (a deck that falls back to the plain route fails here
//! instead of passing on it), and land within `routes.toml`'s spread bounds of its
//! reference. The spreads are printed: they are how far the routes are apart on the
//! pulse basis today, the baseline the linear basis must not make worse (PR 4 on).
//!
//! The basis flag's half (PR 4 spec §8). Every case runs three times:
//!
//! 1. no flag — the linear basis, the default since FND-504 (PR 11): run 3's outcome,
//!    every number **bit-equal** to run 3's and the same stderr class list;
//! 2. `--hallen-basis pulse` — exit 0, the assertions above, `current_basis=pulse` on
//!    the `diag:` line and the basis in the record (`"hallen_basis":"pulse"`, or
//!    `HALLEN_BASIS pulse` in a text report);
//! 3. `--hallen-basis linear` — on a `refuse` row a non-zero exit, empty stdout,
//!    and the session's refusal naming exactly the route slug
//!    `routes.toml` gives (a usage row: exit 2 and its usage text); on a `solve` row
//!    (PR 6) exit 0, `current_basis=linear`, a `rel_res` number
//!    (`rel_res=n/a` on a grounded row, R5 and R5v: its residual would be the doubled
//!    system's, PR 9 spec §15.9) and the basis in the record, and the Z pinned: R1's at a distance from its pulse Z,
//!    the others within `max_ohm` of R1's linear Z, of it shunted (R9), of the
//!    twin's (R9u, R10, R3b) or of an earlier row's (R3e), and R10's load and R3b's
//!    bend at a distance from R1.
//!
//! How a frontend that ignores the flag shows: on a `refuse` row, if it drops the
//! flag before the session, run 3 exits 0 with a number (red on the exit status); if
//! it passes the flag to the output check but not to the session, run 3 fails with
//! the `BasisMismatch` text, which is not the slug sentence (red on the text). On a
//! `solve` row a dropped flag prints the pulse Z labelled pulse (red on the label and
//! on R1's pulse gap), and a mislabelled one prints the pulse Z labelled linear (red
//! on the gap and on the distance from R1). **Run 3
//! cannot see a dropped flag**: the default and an explicit `linear` are the same value
//! (until FND-504 changed the default that was run 2). Run 2 is the detector: it asserts
//! `current_basis=pulse` and the pulse spreads.
//!
//! R3o, R3b, R3e, R3x and R3s (PR 8a; PR 8 spec §6) are the conductor-path route
//! beyond R3's straight wire: cards out of order, a 35° bend and its re-spelling, the
//! bend on a current source, two perpendicular wires, and a one-segment piece
//! between two bends. The linear basis solves the first three since PR 8b, R3x since
//! PR 9c, and R3s since its single piece is split in three (FND-504): its twin is written
//! so. R3u, R1 with a run beside it that is too short to split, is refused by name.
//!
//! PR 9c opened the rows with several conductors: R2p (a parallel pair), R3t (a bent wire
//! beside a skew one), R5p (two grounded wires), R5g (a grounded wire beside a free one),
//! R9w (a `TL` between two wires) and R6's twin. R3x is a null: each wire lies in the
//! other's symmetry plane, so it must read R1's Z, and it says nothing about coupling
//! between wires that are not parallel. A twin cannot see coupling lost from both of its
//! spellings either: R2p, R3t and R9w hold their distance from R1 in a bracket too.
//!
//! R5, R6, R8 and R22 are development antennas (PR 9 spec §7, §8.3), not the F1 dipole
//! of the other rows: an inverted L on a perfect ground, a half wave 0.10 λ over one, a
//! half wave under a wave from 45°, and that second wire over a finite ground. Until
//! PR 9a they were the gate's F12, F13, F11 and F14, which a linear route would have
//! solved here before their registered run. Every spelling and twin passes
//! `assert_not_family_like` first, so no row can become a linear solve of a registered
//! or reserved antenna.
//!
//! R5 solves in the linear basis since PR 9b, held to its hand-doubled twin and to
//! nec2c's limit, and so does R5v, a grounded wire 45° off vertical, which its image
//! makes a bent one. R4, a radius step, solves on the section graph since PR 9h, and
//! R5j, a junction above the ground, since PR 9i, held to its hand-doubled twin. R5s (a riser
//! of one segment) solves since the riser is split, held to its twin in three pieces.
//!
//! R12 and R13 ask for the device; where none is present the CLI's own fallback
//! answers, and the pulse run asserts only exit 0 and `current_basis=pulse`.

use num_complex::Complex64 as C;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

mod common;

use nec_solver::{ground_model_from_deck, GroundModel, Segment};
#[path = "../../../crates/nec_solver/tests/support/f15_like.rs"]
mod f15_like;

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

/// A `GW` card at twelve decimals, for the bent spellings.
fn gw12(tag: usize, n: usize, a: [f64; 3], b: [f64; 3]) -> String {
    format!(
        "GW {tag} {n} {:.12} {:.12} {:.12} {:.12} {:.12} {:.12} 0.001",
        a[0], a[1], a[2], b[0], b[1], b[2]
    )
}

/// R1's wire in two cards, 14 segments from the lower tip to the node and 7 beyond it,
/// those turned by 35° in the x–z plane; `reversed` writes them tip to node.
fn bent_wires(reversed: bool) -> [String; 2] {
    let d = 2.0 * H / N as f64;
    let node = -H + 14.0 * d;
    let (s, c) = 35.0_f64.to_radians().sin_cos();
    let tip = [7.0 * d * s, 0.0, node + 7.0 * d * c];
    let upper = if reversed {
        gw12(2, 7, tip, z(node))
    } else {
        gw12(2, 7, z(node), tip)
    };
    [gw12(1, 14, z(-H), z(node)), upper]
}

/// R1's wire and its copy 2 m beside it (R2p, R9w).
fn two_wires() -> [String; 2] {
    [
        gw(1, N, z(-H), z(H), "0.001"),
        gw(2, N, [2.0, 0.0, -H], [2.0, 0.0, H], "0.001"),
    ]
}

/// 0.10 λ in metres: the height of DG-a and DG-f, and DC-L's top.
const LOW: f64 = 2.1413747;

/// The deck(s) of a case: (spelling, twin).
fn spellings(id: &str) -> (String, Option<String>) {
    // DW-a: 45° off the wire.
    let plane = "EX 1 1 1 0 45 0 0";
    match id {
        "R1" | "R11" | "R12" | "R13" | "R14" | "R17" | "R18" | "R21" => (r1(), None),
        // The twin lists the parasite first and writes it top to bottom.
        "R2p" => (
            deck(&two_wires(), "GE 0", "", "EX 0 1 11 0 1 0"),
            Some(deck(
                &[
                    gw(2, N, [2.0, 0.0, H], [2.0, 0.0, -H], "0.001"),
                    gw(1, N, z(-H), z(H), "0.001"),
                ],
                "GE 0",
                "",
                "EX 0 1 11 0 1 0",
            )),
        ),
        "R22" => (
            deck(
                &[gw(1, N, [-H, 0.0, LOW], [H, 0.0, LOW], "0.001")],
                "GE 0\nGN 2 0 0 0 13 0.005",
                "",
                "EX 0 1 11 0 1 0",
            ),
            Some(deck(
                &[
                    gw(1, 10, [-H, 0.0, LOW], [-H / N as f64, 0.0, LOW], "0.001"),
                    gw(
                        2,
                        1,
                        [-H / N as f64, 0.0, LOW],
                        [H / N as f64, 0.0, LOW],
                        "0.001",
                    ),
                    gw(3, 10, [H / N as f64, 0.0, LOW], [H, 0.0, LOW], "0.001"),
                ],
                "GE 0\nGN 2 0 0 0 13 0.005",
                "",
                "EX 0 2 1 0 1 0",
            )),
        ),
        "R2" => (
            deck(&one_segment_gws(), "GE 0", "", "EX 0 11 1 0 1 0"),
            None,
        ),
        "R3" => (three_wires(false, "0.001"), None),
        "R3c" => (three_wires(true, "0.001"), None),
        "R3o" => {
            let c = H / N as f64;
            (
                deck(
                    &[
                        gw(1, 10, z(c), z(H), "0.001"),
                        gw(2, 10, z(-H), z(-c), "0.001"),
                        gw(3, 1, z(-c), z(c), "0.001"),
                    ],
                    "GE 0",
                    "",
                    "EX 0 3 1 0 1 0",
                ),
                None,
            )
        }
        "R3b" => (
            deck(&bent_wires(false), "GE 0", "", "EX 0 1 11 0 1 0"),
            Some(deck(&bent_wires(true), "GE 0", "", "EX 0 1 11 0 1 0")),
        ),
        "R3e" => (
            deck(&bent_wires(false), "GE 0", "", "EX 4 1 11 0 1 0"),
            None,
        ),
        "R3x" => (
            deck(
                &[
                    gw(1, N, z(-H), z(H), "0.001"),
                    gw(2, N, [2.0, -H, 0.0], [2.0, H, 0.0], "0.001"),
                ],
                "GE 0",
                "",
                "EX 0 1 11 0 1 0",
            ),
            None,
        ),
        // R3b's bent wire, fed, and a 0.35 λ wire beside it that is parallel to neither
        // arm. The twin writes the straight one first and both backwards.
        "R3t" => {
            let [lower, upper] = bent_wires(false);
            let [_, reversed] = bent_wires(true);
            let (a, b) = ([2.0, -2.649816, -1.649816], [2.0, 2.649816, 3.649816]);
            let ex = "EX 0 1 11 0 1 0";
            (
                deck(&[lower.clone(), upper, gw12(3, 15, a, b)], "GE 0", "", ex),
                Some(deck(&[gw12(3, 15, b, a), reversed, lower], "GE 0", "", ex)),
            )
        }
        "R3s" => {
            // R1's 21 segments as 10 + 1 + 10, the single one turned by 35°.
            let d = 2.0 * H / N as f64;
            let (s, c) = 35.0_f64.to_radians().sin_cos();
            let p = [
                z(-H),
                z(-H + 10.0 * d),
                [d * s, 0.0, -H + (10.0 + c) * d],
                [d * s, 0.0, -H + (20.0 + c) * d],
            ];
            let turned = |n: usize| {
                deck(
                    &[
                        gw12(1, 10, p[0], p[1]),
                        gw12(2, n, p[1], p[2]),
                        gw12(3, 10, p[2], p[3]),
                    ],
                    "GE 0",
                    "",
                    "EX 0 1 5 0 1 0",
                )
            };
            (turned(1), Some(turned(3)))
        }
        "R4" => (three_wires(true, "0.001002"), None),
        "R4c" => (three_wires(true, "0.0010005"), None),
        // DC-L: 0.15 λ up and 0.10 λ along; the twin is it and its image in one path.
        "R5" => {
            let (up, along) = (3.2120621, LOW);
            (
                deck(
                    &[
                        gw(1, 6, z(0.0), z(up), "0.001"),
                        gw(2, 4, z(up), [along, 0.0, up], "0.001"),
                    ],
                    "GE 1\nGN 1",
                    "",
                    "EX 0 1 1 0 1 0",
                ),
                Some(deck(
                    &[
                        gw(1, 4, [along, 0.0, -up], z(-up), "0.001"),
                        gw(2, 12, z(-up), z(up), "0.001"),
                        gw(3, 4, z(up), [along, 0.0, up], "0.001"),
                    ],
                    "GE 0",
                    "",
                    "EX 0 2 6 0 1 0\nEX 0 2 7 0 1 0",
                )),
            )
        }
        // R5s, R5p, R5j, R5v (PR 9b): not one is within the guard's reach of F12, by
        // their lengths (R5p, R5j: 0.15 λ), their bend (R5s) or their slope (R5v).
        "R5s" => {
            let riser = |n: usize| {
                deck(
                    &[
                        gw(1, n, z(0.0), z(0.5), "0.001"),
                        gw(2, 10, z(0.5), [4.8, 0.0, 0.5], "0.001"),
                    ],
                    "GE 1\nGN 1",
                    "",
                    &format!("EX 0 1 {} 0 1 0", n.div_ceil(2)),
                )
            };
            (riser(1), Some(riser(3)))
        }
        // R1 and the stub whose run is too short to split.
        "R3u" => (
            r1().replace("GE 0\n", &format!("{}GE 0\n", common::STUB_JOG)),
            None,
        ),
        "R5p" => (
            deck(
                &[
                    gw(1, 6, z(0.0), z(3.2120621), "0.001"),
                    gw(2, 6, [2.0, 0.0, 0.0], [2.0, 0.0, 3.2120621], "0.001"),
                ],
                "GE 1\nGN 1",
                "",
                "EX 0 1 1 0 1 0",
            ),
            Some(deck(
                &[
                    gw(1, 12, z(-3.2120621), z(3.2120621), "0.001"),
                    gw(
                        2,
                        12,
                        [2.0, 0.0, -3.2120621],
                        [2.0, 0.0, 3.2120621],
                        "0.001",
                    ),
                ],
                "GE 0",
                "",
                "EX 0 1 6 0 1 0\nEX 0 1 7 0 1 0",
            )),
        ),
        // The free wire is 0.21 λ long and slopes, so neither it nor its image is F13's.
        "R5g" => {
            let (a, b) = ([2.0, 0.0, 1.0], [3.5, 1.0, 5.0]);
            let mirror = |p: [f64; 3]| [p[0], p[1], -p[2]];
            (
                deck(
                    &[
                        gw(1, 6, z(0.0), z(3.2120621), "0.001"),
                        gw(2, 9, a, b, "0.001"),
                    ],
                    "GE 1\nGN 1",
                    "",
                    "EX 0 1 1 0 1 0",
                ),
                Some(deck(
                    &[
                        gw(1, 12, z(-3.2120621), z(3.2120621), "0.001"),
                        gw(2, 9, a, b, "0.001"),
                        gw(3, 9, mirror(a), mirror(b), "0.001"),
                    ],
                    "GE 0",
                    "",
                    "EX 0 1 6 0 1 0\nEX 0 1 7 0 1 0",
                )),
            )
        }
        "R5j" => (
            deck(
                &[
                    gw(1, 6, z(0.0), z(3.2120621), "0.001"),
                    gw(2, 4, z(3.2120621), [1.5, 0.0, 3.2120621], "0.001"),
                    gw(3, 4, z(3.2120621), [-1.5, 0.0, 3.2120621], "0.001"),
                ],
                "GE 1\nGN 1",
                "",
                "EX 0 1 1 0 1 0",
            ),
            Some(deck(
                &[
                    gw(1, 12, z(-3.2120621), z(3.2120621), "0.001"),
                    gw(2, 4, z(3.2120621), [1.5, 0.0, 3.2120621], "0.001"),
                    gw(3, 4, z(3.2120621), [-1.5, 0.0, 3.2120621], "0.001"),
                    gw(4, 4, z(-3.2120621), [1.5, 0.0, -3.2120621], "0.001"),
                    gw(5, 4, z(-3.2120621), [-1.5, 0.0, -3.2120621], "0.001"),
                ],
                "GE 0",
                "",
                "EX 0 1 6 0 1 0\nEX 0 1 7 0 1 0",
            )),
        ),
        "R5v" => {
            let s = 3.2120621 / 2.0_f64.sqrt();
            let (tip, image) = ([s, 0.0, s], [s, 0.0, -s]);
            (
                deck(
                    &[gw(1, 6, z(0.0), tip, "0.001")],
                    "GE 1\nGN 1",
                    "",
                    "EX 0 1 1 0 1 0",
                ),
                Some(deck(
                    &[
                        gw(1, 6, image, z(0.0), "0.001"),
                        gw(2, 6, z(0.0), tip, "0.001"),
                    ],
                    "GE 0",
                    "",
                    "EX 0 1 6 0 1 0\nEX 0 2 1 0 1 0",
                )),
            )
        }
        "R6" => (
            deck(
                &[gw(1, N, [-H, 0.0, LOW], [H, 0.0, LOW], "0.001")],
                "GE 0\nGN 1",
                "",
                "EX 0 1 11 0 1 0",
            ),
            Some(deck(
                &[
                    gw(1, N, [-H, 0.0, LOW], [H, 0.0, LOW], "0.001"),
                    gw(2, N, [-H, 0.0, -LOW], [H, 0.0, -LOW], "0.001"),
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
        "R9u" => (
            deck(
                &[gw(1, N, z(-H), z(H), "0.001")],
                "GE 0",
                "NT 1 6 1 6 0.02 0 0 0 0 0\n",
                "EX 0 1 11 0 1 0",
            ),
            Some(deck(
                &[gw(1, N, z(-H), z(H), "0.001")],
                "GE 0",
                "LD 4 1 6 6 50 0\n",
                "EX 0 1 11 0 1 0",
            )),
        ),
        // The twin is the line's own admittance as an NT: Y11 = −j·cot βl / Z0 and
        // Y12 = +j·csc βl / Z0.
        "R9w" => {
            let bl = 2.0 * std::f64::consts::PI * 14e6 / 299_792_458.0 * 2.0;
            let (y11, y12) = (-1.0 / bl.tan() / 50.0, 1.0 / bl.sin() / 50.0);
            let net = |card: &str| deck(&two_wires(), "GE 0", card, "EX 0 1 11 0 1 0");
            (
                net("TL 1 11 2 11 50.0 2.0 0 0 0 0\n"),
                Some(net(&format!(
                    "NT 1 11 2 11 0 {y11:.17} 0 {y12:.17} 0 {y11:.17}\n"
                ))),
            )
        }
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

/// What a `--hallen-basis linear` run said before the solve until that basis became the
/// default (FND-504): no run says it.
const EXPERIMENTAL: &str = "is experimental";

/// The three route slugs of the session's refusal (PR 8 spec §1.3: `conductor-paths`
/// went when the route became a conductor path, and `one-segment-section` came; PR 9b:
/// `pec-contact` went when a grounded conductor solved; PR 9c: `several-conductors` when
/// arrays did; PR 9d: `ground-image`; PR 9e: `plane-wave`; PR 9h: `section-graph` solved
/// in free space, and `tapered-wire` came; PR 9i: `section-graph-ground` and
/// `section-graph-wave`, what 9h had left of it, went).
const SLUGS: [&str; 3] = [
    "unsupported-topology",
    "one-segment-section",
    "tapered-wire",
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
    if let Err(e) = basis_label(id, which, o, "pulse") {
        panic!("{e}");
    }
}

/// Whether a run says it answered in `basis`, by the same reading as
/// [`assert_pulse_basis`]; `Err` names what was missing.
fn basis_label(id: &str, which: &str, o: &Out, basis: &str) -> Result<(), String> {
    if id != "R17" && common::diag_field(&o.stderr, "current_basis") != Some(basis) {
        return Err(format!(
            "{id} ({which}): current_basis={basis} expected in\n{}",
            o.stderr
        ));
    }
    let json = || -> Result<serde_json::Value, String> {
        serde_json::from_str(&o.stdout).map_err(|e| format!("{id} ({which}): json: {e}"))
    };
    match id {
        "R8" => {
            let line = format!("HALLEN_BASIS {basis}");
            if !o.stdout.lines().any(|l| l == line) {
                return Err(format!("{id} ({which}): no {line} line in\n{}", o.stdout));
            }
        }
        "R17" => {
            for m in json()?["rows"][0]["meshes"].as_array().expect("meshes") {
                if m["hallen_basis"].as_str() != Some(basis) {
                    return Err(format!("{id}: {m}"));
                }
            }
        }
        "R18" => {}
        _ => {
            for rec in json()?.as_array().expect("records") {
                if rec["hallen_basis"].as_str() != Some(basis) {
                    return Err(format!("{id} ({which}): {rec}"));
                }
            }
        }
    }
    Ok(())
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
        // The linear basis solves (PR 6). The numbers are the caller's to check.
        "solve" => {
            if o.code != Some(0) {
                return fail("must solve in the linear basis");
            }
            if o.stderr.contains(EXPERIMENTAL) {
                return fail("the linear basis is the default, not an experiment");
            }
            basis_label(id, which, o, "linear")?;
            // The residual covers the tip rows and is printed (PR 6 spec §4.5 test 3).
            // `converge` prints no diag line, and `--hosts` prints the controller's,
            // which carries no residual. A row that says `rel_res = "n/a"` stands on
            // perfect ground or receives a plane wave: asserted absent, so a change that fills it is seen.
            let rel_res = common::diag_field(&o.stderr, "rel_res");
            if let Some(v) = want.get("rel_res") {
                assert_eq!(v.as_str(), Some("n/a"), "{id}: the one value it takes");
                if rel_res != Some("n/a") {
                    return fail("rel_res=n/a expected");
                }
            } else if id != "R17"
                && id != "R14"
                && !rel_res
                    .and_then(|v| v.parse::<f64>().ok())
                    .is_some_and(|r| r.is_finite() && r < 1e-6)
            {
                return fail("rel_res must be a number below 1e-6");
            }
            if let Some(t) = want.get("diag").and_then(toml::Value::as_table) {
                for (k, v) in t {
                    let v = v.as_str().expect("diag values are strings");
                    if common::diag_field(&o.stderr, k) != Some(v) {
                        return fail(&format!("diag {k}={v} expected"));
                    }
                }
            }
        }
        "refuse" => {
            // A `twin_linear` table is the twin's own outcome: its slug is `route`.
            let key = if which == "twin" && want.get("twin_route").is_some() {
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
            if o.stderr.contains(EXPERIMENTAL) {
                return fail("the linear basis is the default, not an experiment");
            }
            if !no_record(&o.stdout) {
                return fail("stdout must carry no record");
            }
        }
        other => panic!("{id}: unknown outcome {other}"),
    }
    Ok(())
}

/// A row's `limit`: nec2c's own for its antenna.
fn limit_of(r: &toml::Value) -> C {
    let limit = r["limit"].as_array().expect("a limit");
    let at = |k: usize| limit[k].as_float().expect("a limit is two numbers");
    C::new(at(0), at(1))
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
    // of the three slugs — for its twin too, where it has one. A row without one fails
    // here by name.
    for r in routes {
        let id = r["id"].as_str().expect("id");
        let Some(lin) = r.get("linear") else {
            panic!("{id}: no `linear` key");
        };
        if let Some(tl) = r.get("twin_linear") {
            assert!(spellings(id).1.is_some(), "{id}: twin_linear and no twin");
            if tl["outcome"].as_str() == Some("refuse") {
                let t = tl.get("route").and_then(toml::Value::as_str);
                assert!(
                    t.is_some_and(|s| SLUGS.contains(&s)),
                    "{id}: twin_linear route {t:?} is not one of {SLUGS:?}"
                );
            }
        }
        match lin["outcome"].as_str() {
            Some("solve") => {
                assert!(
                    ["pulse_gap", "max_ohm", "max_rel"]
                        .iter()
                        .any(|k| lin.get(*k).is_some()),
                    "{id}: a solve row pins its Z"
                );
                let twin = lin.get("ref").and_then(toml::Value::as_str) == Some("twin");
                assert!(
                    !twin || spellings(id).1.is_some(),
                    "{id}: a twin reference and no twin"
                );
                let twin_solves = r
                    .get("twin_linear")
                    .is_none_or(|t| t["outcome"].as_str() == Some("solve"));
                assert!(!twin || twin_solves, "{id}: its reference must solve");
                assert_eq!(
                    lin.get("limit_ohm").is_some(),
                    r.get("limit").is_some(),
                    "{id}: a limit binds the linear Z too"
                );
            }
            Some("refuse") => {
                let slug = lin.get("route").and_then(toml::Value::as_str);
                assert!(
                    slug.is_some_and(|s| SLUGS.contains(&s)),
                    "{id}: linear route {slug:?} is not one of {SLUGS:?}"
                );
                if spellings(id).1.is_some() && r.get("twin_linear").is_none() {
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

    // No spelling is one of the gate's registered or reserved antennas (PR 8 spec §8.4,
    // PR 9 spec §7, §8.3), whatever this row's outcome is today. Every deck here is at
    // 14 MHz (`deck`).
    for r in routes {
        let id = r["id"].as_str().expect("id");
        let (spelling, twin) = spellings(id);
        for text in [Some(spelling), twin].into_iter().flatten() {
            let d = nec_parser::parse(&text).expect("the spelling parses").deck;
            let segs: Vec<Segment> = nec_solver::build_geometry(&d).expect("the geometry builds");
            f15_like::assert_not_family_like(&d, &segs, &ground_model_from_deck(&d), 14e6);
        }
    }

    let dir = common::TempDir::new("hallen-routes");
    let hosts = {
        let (h, p) = hosts_dir(&dir);
        (h.to_str().expect("utf-8").to_string(), p)
    };
    let json = ["--exec", "cpu", "--output-format", "json"];
    let json: Vec<&str> = [&json[..], &["--hallen-basis", "pulse"]].concat();
    let r1_out = fnec(&dir, &json, "R1.nec", &r1(), None);
    let z1 = feeds(&r1_out)[0];
    let mut spreads: BTreeMap<String, f64> = BTreeMap::new();
    // Each earlier row's pulse Z, which a row may name as its `ref`.
    let mut z_pulse: BTreeMap<String, C> = BTreeMap::new();
    let mut failures = Vec::new();
    let mut z1_lin: Option<C> = None;
    // Each earlier row's linear Z, which a row may name as its linear `ref`.
    let mut z_linear: BTreeMap<String, C> = BTreeMap::new();
    for r in routes {
        let id = r["id"].as_str().expect("id");
        let invs = invocations(id, r, &dir, &hosts);
        let linear = &r["linear"];

        // Run 3: `--hallen-basis linear` on every spelling. `zl_case` is the
        // spelling's Z, which a twin reference compares when the twin has run.
        let mut zl_case: Option<C> = None;
        for inv in &invs {
            let want = match (inv.twin, r.get("twin_linear")) {
                (true, Some(t)) => t,
                _ => linear,
            };
            let o = inv.run(&dir, Some("linear"));
            if let Err(e) = check_flag_outcome(id, inv.role(), want, &o) {
                failures.push(format!("linear: {e}"));
                continue;
            }
            // No flag is the linear basis, the default since FND-504: the same outcome, the
            // same numbers bit for bit, and the same lines, but that the device line says
            // `the default basis`. Not of a flag error, which no flag cannot make.
            if want["outcome"].as_str() != Some("usage") {
                let d = inv.run(&dir, None);
                if let Err(e) = check_flag_outcome(id, inv.role(), want, &d) {
                    failures.push(format!("no flag: {e}"));
                    continue;
                }
                let lines = |o: &Out| {
                    stderr_classes(&o.stderr.replace("the default basis `", "the basis `"))
                };
                assert_eq!(
                    lines(&d),
                    lines(&o),
                    "{id} ({}): the stderr class lists differ",
                    inv.role()
                );
                if want["outcome"].as_str() == Some("solve") {
                    let bits = |o: &Out| {
                        numbers(id, o)
                            .iter()
                            .map(|x| x.to_bits())
                            .collect::<Vec<_>>()
                    };
                    if bits(&d) != bits(&o) {
                        failures.push(format!(
                            "{id} ({}): no flag printed {:?}, --hallen-basis linear {:?}",
                            inv.role(),
                            numbers(id, &d),
                            numbers(id, &o)
                        ));
                    }
                }
            }
            if want["outcome"].as_str() != Some("solve") {
                continue;
            }
            // R6: the pair fed in opposition is its own mirror image, so its two feeds
            // read one Z.
            if let Some(max) = want.get("feeds_ohm").and_then(toml::Value::as_float) {
                let zs = feeds(&o);
                assert_eq!(zs.len(), 2, "{id}: two feeds");
                let d = (zs[0] - zs[1]).norm();
                println!(
                    "{id:<4} linear feeds {} and {d:.3e} Ω apart (max {max})",
                    zs[0]
                );
                if d.is_nan() || d > max {
                    failures.push(format!("{id}: linear feeds {zs:?} are {d:.3e} Ω apart"));
                }
            }
            // A twin's own table (`twin_linear`) is its outcome; what its Z is compared
            // with is the row's.
            let twin_ref = linear.get("ref").and_then(toml::Value::as_str) == Some("twin");
            let want = if inv.twin { linear } else { want };
            if inv.twin && !twin_ref {
                continue;
            }
            let zl = first_z(id, &o);
            if !inv.twin {
                zl_case = Some(zl);
                z_linear.insert(id.to_string(), zl);
                // R10: the load is there, which a twin that dropped it too would not show.
                if let Some(b) = want.get("r1_gap").and_then(toml::Value::as_array) {
                    let (lo, hi) = (
                        b[0].as_float().expect("r1_gap"),
                        b[1].as_float().expect("r1_gap"),
                    );
                    let d = (zl - z1_lin.expect("R1 solves first")).norm();
                    println!("{id:<4} linear |Z − Z_R1| = {d:.4} Ω (in [{lo}, {hi}])");
                    if !(d >= lo && d <= hi) {
                        failures.push(format!(
                            "{id}: linear Z {zl} is {d:.4} Ω from R1's linear Z, outside [{lo}, {hi}]"
                        ));
                    }
                }
                // R5: nec2c's limit, within the gate's C1 on that mesh (PR 9 spec §15.9).
                if let Some(bound) = want.get("limit_ohm").and_then(toml::Value::as_float) {
                    let d = (zl - limit_of(r)).norm();
                    println!("{id:<4} linear {d:.4} Ω from its limit (max {bound})");
                    if d.is_nan() || d > bound {
                        failures.push(format!(
                            "{id}: linear Z {zl} is {d:.4} Ω from its limit, above {bound}"
                        ));
                    }
                }
                if twin_ref {
                    continue;
                }
            }
            if let Some(gap) = want.get("pulse_gap").and_then(toml::Value::as_array) {
                let (lo, hi) = (
                    gap[0].as_float().expect("gap"),
                    gap[1].as_float().expect("gap"),
                );
                let d = (zl - z1).norm();
                println!(
                    "{id:<4} linear Z = {} + j{}, {d:.4} Ω from pulse",
                    zl.re, zl.im
                );
                if !(d >= lo && d <= hi) {
                    failures.push(format!(
                        "{id}: linear Z {zl} is {d:.4} Ω from the pulse Z, outside [{lo}, {hi}]"
                    ));
                }
                if id == "R1" {
                    z1_lin = Some(zl);
                }
            }
            // R8, a current: relative to its twin's.
            if let (true, Some(max)) = (inv.twin, want.get("max_rel")) {
                let max = max.as_float().expect("max_rel");
                let Some(i) = zl_case else {
                    failures.push(format!("{id}: the twin solved, its spelling did not"));
                    continue;
                };
                let d = (i - zl).norm() / zl.norm();
                println!("{id:<4} linear I = {i} A, its twin's {d:.3e} away (max {max})");
                if d.is_nan() || d > max {
                    failures.push(format!(
                        "{id}: linear {i} A is {d:.3e} from the twin's {zl}, above {max}"
                    ));
                }
            }
            if let Some(max) = want.get("max_ohm").and_then(toml::Value::as_float) {
                let zr1 = z1_lin.expect("R1 is the table's first row and solves in linear");
                let (zr, name) = match want["ref"].as_str() {
                    Some("R1") => (zr1, "R1's linear"),
                    Some("shunt") => (1.0 / (1.0 / zr1 + 0.002), "R1's linear shunted"),
                    Some("twin") => {
                        let Some(z) = zl_case else {
                            failures.push(format!("{id}: the twin solved, its spelling did not"));
                            continue;
                        };
                        (z, "the spelling's")
                    }
                    Some(earlier) if earlier != id && z_linear.contains_key(earlier) => {
                        (z_linear[earlier], "an earlier row's linear")
                    }
                    other => panic!("{id}: unknown linear ref {other:?}"),
                };
                let d = (zl - zr).norm();
                println!("{id:<4} linear spread {d:.3e} Ω (max {max})");
                if d.is_nan() || d > max {
                    failures.push(format!(
                        "{id}: linear Z {zl} is {d:.3e} Ω from {name} {zr}, above {max}"
                    ));
                }
            }
        }

        // A flag-only case: `--hallen-basis pulse` has its own outcome; no spread.
        if let Some(pf) = r.get("pulse_flag") {
            for inv in &invs {
                let o = inv.run(&dir, Some("pulse"));
                if let Err(e) = check_flag_outcome(id, inv.role(), pf, &o) {
                    failures.push(format!("pulse: {e}"));
                }
                // R2p: the route it must reach, which a geometry change would leave.
                check_diag(id, inv.role(), &o.stderr, r.get("diag"));
            }
            continue;
        }

        let pulse = &r["pulse"];
        assert_eq!(
            pulse["outcome"].as_str(),
            Some("agree"),
            "{id}: pulse outcome"
        );

        // Run 2: `--hallen-basis pulse`.
        let run1: Vec<Out> = invs
            .iter()
            .map(|inv| {
                let o = inv.run(&dir, Some("pulse"));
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
                let args = [&args[..], &["--hallen-basis", "pulse"]].concat();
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
                println!("{id:<4} Z = {} + j{}", za[0].re, za[0].im);
                z_pulse.insert(id.to_string(), za[0]);
                match r.get("ref").and_then(|v| v.as_str()) {
                    Some("R1") => (za[0] - z1).norm(),
                    Some("shunt") => (za[0] - 1.0 / (1.0 / z1 + 0.002)).norm(),
                    Some("twin") => {
                        let zb = feeds(&run1[1]);
                        // Every feed of the twin must equal the case (R5: both of them).
                        zb.iter().map(|z| (za[0] - z).norm()).fold(0.0, f64::max)
                    }
                    Some(earlier) if z_pulse.contains_key(earlier) && earlier != id => {
                        (za[0] - z_pulse[earlier]).norm()
                    }
                    other => panic!("{id}: unknown ref {other:?}"),
                }
            }
        };
        // R5: the pulse Z's distance from the antenna's own limit, nec2c's (PR 9 spec §16).
        if r.get("limit").is_some() {
            let bound = pulse["limit_ohm"].as_float().expect("limit_ohm");
            let d = (z_pulse[id] - limit_of(r)).norm();
            println!("{id:<4} {d:.4} Ω from its limit (max {bound})");
            if d.is_nan() || d > bound {
                failures.push(format!(
                    "{id}: pulse Z is {d:.4} Ω from its limit, above {bound}"
                ));
            }
        }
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
        "R1", "R10", "R11", "R12", "R13", "R14", "R17", "R18", "R2", "R21", "R22", "R2p", "R3",
        "R3b", "R3c", "R3e", "R3o", "R3s", "R3t", "R3u", "R3x", "R4", "R4c", "R5", "R5g", "R5j",
        "R5p", "R5s", "R5v", "R6", "R7", "R8", "R9", "R9u", "R9w",
    ];
    let mut got: Vec<&str> = routes
        .iter()
        .map(|r| r["id"].as_str().expect("id"))
        .collect();
    got.sort();
    assert_eq!(got, want, "routes.toml's cases");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The content guard on a deck of this file at `mhz`.
fn guarded(text: &str, mhz: f64) {
    let d = nec_parser::parse(text).expect("the deck parses").deck;
    let segs: Vec<Segment> = nec_solver::build_geometry(&d).expect("the geometry builds");
    f15_like::assert_not_family_like(&d, &segs, &ground_model_from_deck(&d), mhz * 1e6);
}

/// What no basis models over a ground is refused before the solve under `--hallen-basis
/// linear` as without it, in the same words (PR 9 spec §18.R R7): a wire that touches or
/// crosses a finite ground, one that crosses perfect ground or lies below it or in it, an
/// end on the plane that `GE` leaves unjoined, and one within a thousandth of a segment of
/// it. No route slug stands between these and the linear basis since PR 9d.
#[test]
fn what_no_basis_models_at_the_ground_is_refused_under_linear_too() {
    let wire = |a: [f64; 3], b: [f64; 3]| gw(1, 6, a, b, "0.001");
    let up = |z0: f64| wire([0.0, 0.0, z0], [1.2, 0.0, z0 + 3.0]);
    let (pec, finite) = ("GN 1", "GN 2 0 0 0 13 0.005");
    let cases = [
        (
            "touches finite",
            up(0.0),
            "GE 1",
            finite,
            "touches or crosses the finite ground",
        ),
        (
            "crosses finite",
            up(-1.2),
            "GE 0",
            finite,
            "touches or crosses the finite ground",
        ),
        (
            "crosses perfect",
            up(-1.2),
            "GE 1",
            pec,
            "lies below the ground plane",
        ),
        (
            "below perfect",
            up(-4.0),
            "GE 0",
            pec,
            "lies below the ground plane",
        ),
        (
            "in the plane",
            wire([-1.6, 0.0, 0.0], [1.6, 0.0, 0.0]),
            "GE 1",
            pec,
            "lies in the ground plane",
        ),
        (
            "unjoined",
            up(0.0),
            "GE 0",
            pec,
            "ends on the ground plane but",
        ),
        // 0.4 mm on a segment of 0.54 m.
        (
            "nearly on",
            up(4e-4),
            "GE 0",
            pec,
            "ends on the ground plane but",
        ),
    ];
    let dir = common::TempDir::new("hallen-ground-refusals");
    for (name, card, ge, gn, text) in cases {
        let body = deck(&[card], &format!("{ge}\n{gn}"), "", "EX 0 1 3 0 1 0");
        guarded(&body, 14.0);
        let run = |basis: &str| {
            let args = ["--exec", "cpu", "--hallen-basis", basis];
            let o = fnec_status(&dir, &args, "refused.nec", &body, None);
            assert_eq!(o.code, Some(1), "{name}, {basis}: {}", o.stderr);
            assert!(no_record(&o.stdout), "{name}, {basis}: {}", o.stdout);
            let errors = o.stderr.lines().filter(|l| l.starts_with("error:"));
            errors.map(String::from).collect::<Vec<_>>()
        };
        let (pulse, linear) = (run("pulse"), run("linear"));
        assert!(
            pulse.len() == 1 && pulse[0].contains(text),
            "{name}: {pulse:?}"
        );
        assert_eq!(pulse, linear, "{name}");
    }
}

/// A sweep over a finite ground is its frequencies run one at a time, bit for bit (PR 9
/// spec §18.R R3): the reflection coefficient is each frequency's own. DG-s's wire, and
/// DG-f's under the Sommerfeld correction.
#[test]
fn a_linear_sweep_over_finite_ground_is_its_single_runs() {
    let dir = common::TempDir::new("hallen-ground-sweep");
    let freqs = ["13.5", "14", "14.5"];
    let sloped = gw(
        1,
        15,
        [-4.6362123, 0.0, 3.7474058],
        [4.6362123, 0.0, 9.1008426],
        "0.001",
    );
    let level = gw(1, 15, [-H, 0.0, LOW], [H, 0.0, LOW], "0.001");
    for (card, solver) in [(sloped, "rcm"), (level, "sommerfeld")] {
        let zs = |fr: &str| -> Vec<C> {
            let body = deck(
                std::slice::from_ref(&card),
                "GE 0\nGN 2 0 0 0 13 0.005",
                "",
                "EX 0 1 8 0 1 0",
            )
            .replace("FR 0 1 0 0 14 0", fr);
            assert!(body.contains(fr));
            for f in freqs {
                guarded(&body, f.parse().expect("MHz"));
            }
            let args = [
                "--exec",
                "cpu",
                "--hallen-basis",
                "linear",
                "--ground-solver",
                solver,
                "--output-format",
                "json",
            ];
            let o = fnec(&dir, &args, "sweep.nec", &body, None);
            assert_eq!(
                common::diag_field(&o.stderr, "current_basis"),
                Some("linear")
            );
            let v: serde_json::Value = serde_json::from_str(&o.stdout).expect("json");
            let part = |r: &serde_json::Value, k: &str| r[k].as_f64().expect("a number");
            let recs = v.as_array().expect("records").iter();
            recs.map(|r| C::new(part(r, "z_re"), part(r, "z_im")))
                .collect()
        };
        let swept = zs("FR 0 3 0 0 13.5 0.5");
        let single: Vec<C> = freqs
            .iter()
            .flat_map(|f| zs(&format!("FR 0 1 0 0 {f} 0")))
            .collect();
        println!("{solver}: {swept:?}");
        assert_eq!(swept, single, "{solver}");
        assert!((swept[0] - swept[1]).norm() > 1.0 && (swept[1] - swept[2]).norm() > 1.0);
    }
}

/// A sweep of a junction, of a loop and of a radius step is its frequencies run one at a
/// time, bit for bit: the graph's end block and pivots are each frequency's own (PR 9h).
/// DJ-b's wires, a triangle and a wire of two radii; DJ-a 1.5 m over a finite ground and
/// standing on a perfect one, and the first over the Sommerfeld ground, whose correction is
/// not taken there (PR 9i).
#[test]
fn a_linear_sweep_on_the_section_graph_is_its_single_runs() {
    let dir = common::TempDir::new("hallen-graph-sweep");
    let freqs = ["13.5", "14", "14.5"];
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hallen-dev/decks");
    let read = |name: &str| {
        std::fs::read_to_string(data.join(format!("{name}.nec"))).expect("a development deck")
    };
    const FINITE: &str = "GE 0\nGN 0 0 0 0 13 0.005";
    for (name, text, solver) in [
        ("DJ-b", read("DJ-b.U.s1"), "rcm"),
        ("DQ-r", read("DQ-r.U.s1"), "rcm"),
        ("DS", read("DS.U.s1"), "rcm"),
        (
            "DJ-a over",
            raised(&read("DJ-a.U.s1"), 6.8534368, FINITE),
            "rcm",
        ),
        (
            "DJ-a over, sommerfeld",
            raised(&read("DJ-a.U.s1"), 6.8534368, "GE 0\nGN 2 0 0 0 13 0.005"),
            "sommerfeld",
        ),
        (
            "DJ-a on",
            raised(&read("DJ-a.U.s1"), 5.3534368, "GE 1\nGN 1"),
            "rcm",
        ),
    ] {
        let card = text.lines().find(|l| l.starts_with("FR")).expect("an FR");
        let run = |fr: &str, f: &[&str]| -> Vec<C> {
            let body = text.replace(card, fr);
            for f in f {
                guarded(&body, f.parse().expect("MHz"));
            }
            let args = [
                "--exec",
                "cpu",
                "--hallen-basis",
                "linear",
                "--ground-solver",
                solver,
                "--output-format",
                "json",
            ];
            let o = fnec(&dir, &args, "graph-sweep.nec", &body, None);
            for (key, want) in [("current_basis", "linear"), ("route", "graph")] {
                assert_eq!(common::diag_field(&o.stderr, key), Some(want), "{name}");
            }
            let v: serde_json::Value = serde_json::from_str(&o.stdout).expect("json");
            let part = |r: &serde_json::Value, k: &str| r[k].as_f64().expect("a number");
            let recs = v.as_array().expect("records").iter();
            recs.map(|r| C::new(part(r, "z_re"), part(r, "z_im")))
                .collect()
        };
        let swept = run("FR 0 3 0 0 13.5 0.5", &freqs);
        let single: Vec<C> = freqs
            .iter()
            .flat_map(|f| run(&format!("FR 0 1 0 0 {f} 0"), &[f]))
            .collect();
        println!("{name}: {swept:?}");
        assert_eq!(swept, single, "{name}");
        assert!((swept[0] - swept[1]).norm() > 1.0 && (swept[1] - swept[2]).norm() > 1.0);
    }
}

/// `text` with every wire raised by `up` metres, over `ground` instead of free space. The
/// raised end of a wire that reached down to `-up` is at height 0 exactly.
fn raised(text: &str, up: f64, ground: &str) -> String {
    assert_eq!(text.lines().filter(|l| *l == "GE 0").count(), 1, "{text}");
    let line = |l: &str| -> String {
        let mut f: Vec<String> = l.split_whitespace().map(str::to_string).collect();
        if f[0] != "GW" {
            return if l == "GE 0" { ground } else { l }.to_string();
        }
        for z in [5, 8] {
            f[z] = format!("{:.7}", f[z].parse::<f64>().expect("a height") + up);
        }
        f.join(" ")
    };
    text.lines().map(|l| line(l) + "\n").collect()
}

/// Two Y-shaped nodes 4 mm apart on 1 mm wire, its bar cut into 0.11 mm pieces, where
/// the linear system was nearly singular before FND-524. `n` divides the segment counts (3: 0.33 mm pieces).
fn four_millimetre_bar(n: usize, fr: &str) -> String {
    let (x, y) = ([4.63621222, -2.67671838], [3.70896978, 2.1453747]);
    let t = [0.0, 0.0, 0.004];
    let arm = |tag, sign: f64| gw(tag, 90 / n, [sign * x[0], 0.0, x[1]], [0.0; 3], "0.001");
    let top = |tag, sign: f64| gw(tag, 75 / n, t, [sign * y[0], 0.0, y[1]], "0.001");
    let gws = [
        arm(1, 1.0),
        arm(2, -1.0),
        gw(3, 36 / n, [0.0; 3], t, "0.001"),
        top(4, 1.0),
        top(5, -1.0),
    ];
    let ex = format!("EX 0 1 {} 0 1 0", 54 / n);
    let body = deck(&gws, "GE 0", "", &ex).replace("FR 0 1 0 0 14 0", fr);
    assert!(body.contains(fr));
    guarded(&body, 14.0);
    body
}

/// A 5 m square of 1 mm wire, its side a millionth of a wavelength or less at 10 Hz
/// (`FR 0 1 0 0 0.00001 0`): the one kind of deck known to be nearly singular since the
/// linear basis has the kernel's mean round the wire (FND-524), in either basis.
fn small_loop(fr: &str) -> String {
    let c = [[0.0; 3], [5.0, 0.0, 0.0], [5.0, 0.0, 5.0], [0.0, 0.0, 5.0]];
    let gws = [0, 1, 2, 3].map(|i| gw(i + 1, 7, c[i], c[(i + 1) % 4], "0.001"));
    deck(&gws, "GE 0", "", "EX 0 1 4 0 1 0").replace("FR 0 1 0 0 14 0", fr)
}

/// Two legs of 2.5 m on a perfect ground and a bar across them: a loop with its image.
fn small_arch(fr: &str) -> String {
    let c = [[0.0; 3], [0.0, 0.0, 2.5], [3.0, 0.0, 2.5], [3.0, 0.0, 0.0]];
    let gws = [0, 1, 2].map(|i| gw(i + 1, 6, c[i], c[i + 1], "0.001"));
    deck(&gws, "GE 1\nGN 1", "", "EX 0 2 3 0 1 0").replace("FR 0 1 0 0 14 0", fr)
}

/// What the linear basis says of an antenna it cannot vouch for (PR 9h): the near-singular
/// system once per run, of a single point and of a sweep, and not of the same antenna at
/// 14 MHz; and the missing reference of a loop and of a radius step. All of it on stderr: the record has the fields it has in pulse.
#[test]
fn the_linear_basis_caveats_are_printed_once_and_change_no_record() {
    let dir = common::TempDir::new("hallen-graph-caveats");
    let said = |args: &[&str], body: &str, text: &str| {
        let o = fnec(&dir, args, "caveat.nec", body, None);
        o.stderr.lines().filter(|l| l.contains(text)).count()
    };
    const SINGULAR: &str = "warning: the linear system is nearly singular";
    let lin = ["--exec", "cpu", "--hallen-basis", "linear"];
    let pulse = ["--exec", "cpu", "--hallen-basis", "pulse"];
    let (one, slow) = ("FR 0 1 0 0 14 0", "FR 0 1 0 0 0.00001 0");
    let checked = |body: String, mhz: f64| {
        guarded(&body, mhz);
        body
    };
    let wave = |ex: &str| {
        let body = small_loop(slow).replace("EX 0 1 4 0 1 0", ex);
        assert!(body.contains(ex));
        checked(body, 1e-5)
    };
    let over = raised(&small_loop(slow), 6.0, "GE 0\nGN 1");
    let sweep = small_loop("FR 0 2 0 0 0.00001 0.000001");
    let square = || checked(small_loop(slow), 1e-5);
    for (what, args, body, want) in [
        ("one point", &lin[..], square(), 1),
        ("a sweep", &lin[..], checked(sweep, 1.1e-5), 1),
        ("at 14 MHz", &lin[..], checked(small_loop(one), 14.0), 0),
        ("over ground", &lin[..], checked(over, 1e-5), 1),
        ("on ground", &lin[..], checked(small_arch(slow), 1e-5), 1),
        ("a wave", &lin[..], wave("EX 1 1 1 0 40 20 10"), 1),
        (
            "a receive sweep",
            &lin[..],
            wave("EX 1 2 2 0 40 20 10 30 50"),
            1,
        ),
        ("no flag", &lin[..2], square(), 1),
        ("pulse", &pulse[..], square(), 1),
        // Pieces a ninth of the radius long: announced with the reduced kernel (FND-524).
        (
            "a short bar",
            &lin[..],
            checked(four_millimetre_bar(1, one), 14.0),
            0,
        ),
    ] {
        assert_eq!(said(args, &body, SINGULAR), want, "{what}");
    }

    // Nor on separate conductors: a parasitic of 0.2 m radius beside a dipole, in pieces of
    // a sixth of its radius (announced until FND-524) and of four fifths of it. A load of 1e9 Ω, an open
    // gap, makes no system singular (FND-519), here and on a radius step.
    let checked = |gws: &[String], load: &str, ex: &str| {
        let body = deck(gws, "GE 0", load, ex);
        guarded(&body, 14.0);
        body
    };
    let beside = |n: usize, load: &str| {
        let gws = [
            gw(1, 41, [0.0, 0.0, -5.0], [0.0, 0.0, 5.0], "0.001"),
            gw(2, n, [1.0, 0.0, -5.0], [1.0, 0.0, 5.0], "0.2"),
        ];
        checked(&gws, load, "EX 0 1 21 0 1 0")
    };
    let step = [
        gw(1, 21, [0.0, 0.0, -5.0], [0.0; 3], "0.001"),
        gw(2, 21, [0.0; 3], [0.0, 0.0, 5.0], "0.002"),
    ];
    const OPEN: &str = "LD 4 2 10 10 1e9 0\n";
    let step = checked(&step, OPEN, "EX 0 1 11 0 1 0");
    for (what, basis, body, want) in [
        ("short pieces", "linear", beside(301, ""), 0),
        ("short pieces in pulse", "pulse", beside(301, ""), 0),
        ("longer pieces", "linear", beside(61, ""), 0),
        ("a large load", "linear", beside(61, OPEN), 0),
        ("a large load on a graph", "linear", step, 0),
    ] {
        let args = ["--exec", "cpu", "--hallen-basis", basis];
        assert_eq!(said(&args, &body, SINGULAR), want, "{what}");
    }

    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hallen-dev/decks");
    let read = |name: &str| {
        std::fs::read_to_string(data.join(format!("{name}.nec"))).expect("a development deck")
    };
    let wave = |text: String| -> String {
        let ex = text.lines().find(|l| l.starts_with("EX")).expect("an EX");
        text.replace(ex, "EX 1 1 1 0 60 20 0")
    };
    const OVER: &str = "GE 0\nGN 0 0 0 0 13 0.005";
    // Two legs standing on the ground and a bar across them: a loop closed by its image.
    let arch = deck(
        &[
            gw(1, 6, [0.0; 3], [0.0, 0.0, 2.5], "0.001"),
            gw(2, 6, [0.0, 0.0, 2.5], [3.0, 0.0, 2.5], "0.001"),
            gw(3, 6, [3.0, 0.0, 2.5], [3.0, 0.0, 0.0], "0.001"),
        ],
        "GE 1\nGN 1",
        "",
        "EX 0 2 3 0 1 0",
    );
    for (name, body, kind) in [
        ("DQ-r", read("DQ-r.U.s1"), Some("this closed loop")),
        ("DS", read("DS.U.s1"), Some("this radius step")),
        ("DJ-b", read("DJ-b.U.s1"), None),
        (
            "DQ-r over",
            raised(&read("DQ-r.U.s1"), 8.0, OVER),
            Some("this closed loop"),
        ),
        (
            "DQ-r, wave",
            wave(read("DQ-r.U.s1")),
            Some("this closed loop"),
        ),
        ("DS, wave", wave(read("DS.U.s1")), Some("this radius step")),
        ("an arch", arch, Some("this loop closed through the ground")),
        (
            "DJ-a on",
            raised(&read("DJ-a.U.s1"), 5.3534368, "GE 1\nGN 1"),
            None,
        ),
    ] {
        guarded(&body, 14.0);
        let label = "no trusted reference value exists";
        assert_eq!(said(&lin, &body, label), usize::from(kind.is_some()));
        if let Some(kind) = kind {
            assert_eq!(said(&lin, &body, kind), 1, "{name}");
        }
        // Pulse says the radius steps, by its own name, and no loop.
        let step = kind.filter(|k| k.contains("radius step"));
        assert_eq!(
            said(&pulse, &body, label),
            usize::from(step.is_some()),
            "{name} in pulse"
        );
        if let Some(step) = step {
            let own = format!("the pulse basis solves {step}");
            assert_eq!(said(&pulse, &body, &own), 1, "{name} in pulse");
        }
        let keys = |basis: &str| -> Vec<String> {
            let args = [
                "--exec",
                "cpu",
                "--output-format",
                "json",
                "--hallen-basis",
                basis,
            ];
            let o = fnec(&dir, &args, "caveat.nec", &body, None);
            assert!(!o.stdout.contains("reference value"), "{}", o.stdout);
            let v: serde_json::Value = serde_json::from_str(&o.stdout).expect("json");
            // A receiving antenna has no feedpoint, so no record in either basis.
            let Some(record) = v[0].as_object() else {
                assert!(body.contains("\nEX 1 "), "{name}: no record");
                return Vec::new();
            };
            record.keys().cloned().collect()
        };
        assert_eq!(keys("linear"), keys("pulse"), "{name}");
    }
}

/// The two bases are two discretisations of one integral equation, so on one antenna
/// they must close on each other as the mesh is refined (FND-504, PR 11): two bent
/// antennas, neither a gate antenna, at 1, 3 and 9 times the mesh. Measured
/// 2026-12-24: the inverted V 1.37 / 0.60 / 0.31 % of |Z|, the inverted L 1.20 / 0.56 /
/// 0.28 %. A basis that moves away from the other's limit fails here whichever of the two
/// moved; which one is nearer at the coarse mesh is the gate's question.
#[test]
fn the_two_bases_close_on_each_other_as_a_bent_wire_is_refined() {
    let v = |k: usize| {
        format!(
            "CE\nGW 1 {0} -4 0 -2 0 0 2 .001\nGW 2 {0} 0 0 2 4 0 -2 .001\nGE 0\nEX 0 1 {1} 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n",
            21 * k,
            20 * k + k.div_ceil(2)
        )
    };
    let l = |k: usize| {
        format!(
            "CE\nGW 1 {} 0 0 0 0 0 5 .001\nGW 2 {} 0 0 5 4 0 5 .001\nGE 0\nEX 0 1 {} 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n",
            15 * k,
            11 * k,
            7 * k + k.div_ceil(2)
        )
    };
    let tmp = common::TempDir::new("bases-close");
    for (name, deck) in [
        ("inverted V", &v as &dyn Fn(usize) -> String),
        ("inverted L", &l),
    ] {
        let gaps: Vec<f64> = [1, 3, 9]
            .into_iter()
            .map(|k| {
                let text = deck(k);
                guarded(&text, 14.2);
                let z = |basis: &str| {
                    let o = fnec(
                        &tmp,
                        &[
                            "--exec",
                            "cpu",
                            "--hallen-basis",
                            basis,
                            "--output-format",
                            "json",
                        ],
                        "d.nec",
                        &text,
                        None,
                    );
                    basis_label(name, basis, &o, basis).unwrap_or_else(|e| panic!("{e}"));
                    feeds(&o)[0]
                };
                let (lin, pulse) = (z("linear"), z("pulse"));
                (lin - pulse).norm() / lin.norm()
            })
            .collect();
        eprintln!("{name}: gap {gaps:.5?} at 1x, 3x, 9x");
        assert!(
            gaps[1] < 0.6 * gaps[0] && gaps[2] < 0.6 * gaps[1],
            "{name}: the gap between the bases does not close: {gaps:?}"
        );
        assert!(
            gaps[2] < 0.004,
            "{name}: the bases are {:.2} % apart at nine times the mesh",
            100.0 * gaps[2]
        );
    }
}
