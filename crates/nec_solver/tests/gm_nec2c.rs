// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-119 — the `GM` card, pinned against `nec2c`.
//!
//! fnec used to read field I2 as a *last tag* and F7 as a *first tag*, giving a
//! tag-range filter NEC-2 does not define, and it had no `NRPT` concept at all —
//! so it generated at most one copy and standard decks silently lost wires.
//!
//! Every expectation below was captured from `/usr/bin/nec2c` on **2026-08-30**,
//! reading `TOTAL SEGMENTS USED` and the `SEGMENTATION DATA` table. Geometry is
//! asserted, not impedance: geometry is what the card decides, and it sidesteps
//! the known Hallén-vs-nec2c systematic difference entirely.
//!
//! Each case discriminates something the previous fnec got wrong. The corpus
//! could not: both its `GM` fixtures use `NRPT = 1`, where the last-tag reading
//! and the `NRPT` reading happen to agree.

use nec_parser::parse;
use nec_solver::{build_deck_geometry, build_geometry, GeometryError, Segment};

fn geometry(src: &str) -> Vec<Segment> {
    let deck = parse(src).expect("deck parses").deck;
    // Tests the GM deck expansion nec2c tabulates, so the deck geometry (FND-227).
    build_deck_geometry(&deck).expect("geometry builds")
}

fn tags(segs: &[Segment]) -> Vec<u32> {
    segs.iter().map(|s| s.tag).collect()
}

fn z_centres(segs: &[Segment]) -> Vec<f64> {
    segs.iter().map(|s| s.midpoint[2]).collect()
}

fn close(got: &[f64], want: &[f64], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}: length {:?}", got);
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert!(
            (g - w).abs() < 1e-3,
            "{what}: index {i} is {g}, nec2c says {w}"
        );
    }
}

/// `NRPT = 2`: two NEW structures, cumulative, tagged `tag + k*ITGI`.
///
/// nec2c: 9 segments, tags 1/11/21. fnec before the fix: 6, tags 1/11.
/// The cumulative part is what the z-centres pin — a non-cumulative reading
/// would put the third block at 0.67, not 1.67.
///
/// Reads the corpus deck, which records the nec2c capture in its comments. This
/// test built the same cards inline, so the deck file was gated by nothing and
/// an edit to it broke no test (FND-139).
#[test]
fn nrpt_generates_that_many_cumulative_copies() {
    let segs = geometry(include_str!("../../../corpus/dipole-gm-nrpt2-freesp.nec"));
    assert_eq!(segs.len(), 9, "nec2c: TOTAL SEGMENTS USED 9");
    assert_eq!(tags(&segs), vec![1, 1, 1, 11, 11, 11, 21, 21, 21]);
    close(
        &z_centres(&segs),
        &[
            -0.3333, 0.0, 0.3333, 0.6667, 1.0, 1.3333, 1.6667, 2.0, 2.3333,
        ],
        "cumulative translation",
    );
}

/// `NRPT = 0` is NEC's in-place move — and it applies `ITGI` to the tags too.
///
/// nec2c: 3 segments, ALL tag 11, shifted. fnec keyed in-place off `ITGI == 0`,
/// a different condition, and never retagged.
#[test]
fn an_in_place_move_also_applies_the_tag_increment() {
    let segs = geometry("GW 1 3 0 0 -.5 0 0 .5 .001\nGM 10 0 0 0 0 0 0 1. 0\nGE\nEN\n");
    assert_eq!(segs.len(), 3, "an in-place move copies nothing");
    assert_eq!(tags(&segs), vec![11, 11, 11], "nec2c retags in place");
    close(&z_centres(&segs), &[0.6667, 1.0, 1.3333], "in-place shift");
}

/// `ITS` selects a SUFFIX in definition order — not a tag range, and not
/// "every tag >= ITS".
///
/// Wires defined 5, 2, 3; moving from tag 2 moves wires 2 **and** 3 and leaves 5
/// alone. A range reading would move only wire 2; a "tags >= 2" reading would
/// also move wire 5. This is the only case that separates the three.
#[test]
fn its_selects_a_suffix_in_definition_order() {
    let segs = geometry(
        "GW 5 3 0 0 -.5 0 0 .5 .001\nGW 2 3 1 0 -.5 1 0 .5 .001\n\
         GW 3 3 2 0 -.5 2 0 .5 .001\nGM 0 0 0 0 0 0 0 10. 2.\nGE\nEN\n",
    );
    assert_eq!(segs.len(), 9);
    assert_eq!(tags(&segs), vec![5, 5, 5, 2, 2, 2, 3, 3, 3]);
    close(
        &z_centres(&segs),
        &[
            -0.3333, 0.0, 0.3333, 9.6667, 10.0, 10.3333, 9.6667, 10.0, 10.3333,
        ],
        "wire 5 unmoved; wires 2 AND 3 moved",
    );
}

/// `ITGI = 0` with `NRPT = 1` is a same-tag copy — the case the corpus fixture
/// `dipole-freesp-gm-inplace-shifted.nec` used to be, while claiming to test
/// in-place invariance.
#[test]
fn a_zero_increment_copy_keeps_the_tag() {
    let segs = geometry("GW 1 3 0 0 -.5 0 0 .5 .001\nGM 0 1 0 0 0 1. 0 0 0\nGE\nEN\n");
    assert_eq!(segs.len(), 6, "nec2c: 6 segments");
    assert_eq!(tags(&segs), vec![1; 6], "ITGI 0 leaves every tag alone");
    let xs: Vec<f64> = segs.iter().map(|s| s.midpoint[0]).collect();
    close(&xs, &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0], "copy translated in x");
}

/// An `ITS` naming a tag no wire carries is refused.
///
/// nec2c exits 255 with "NO SEGMENT HAS AN ITAG OF 7". fnec used to match
/// nothing, move nothing, and solve the unmoved structure at exit 0 — so a deck
/// that mistyped a tag got a confident answer about a different antenna.
#[test]
fn an_its_naming_no_wire_is_refused() {
    let deck = parse("GW 1 3 0 0 -.5 0 0 .5 .001\nGM 0 0 0 0 0 0 0 1. 7.\nGE\nEN\n")
        .expect("deck parses")
        .deck;
    let err = build_geometry(&deck).expect_err("tag 7 does not exist");
    assert!(
        matches!(
            err,
            GeometryError::StartTagNotFound {
                tag: 7,
                empty: false
            }
        ),
        "{err:?}"
    );
}

/// A tag-0 segment is never retagged, in either branch.
///
/// nec2c guards its retag with `if (itag[i] != 0)`: a tag-0 wire copied with
/// `ITGI = 10` gives 6 segments **all still tag 0**, translated but not
/// renumbered. Tag 0 means "untagged" in NEC, and incrementing it would invent
/// a tag the deck never named.
///
/// This test exists because sabotaging the exemption changed nothing: I had
/// implemented the rule with no test behind it, which the six other cases could
/// not see.
#[test]
fn a_tag_zero_segment_is_never_retagged() {
    let segs = geometry("GW 0 3 0 0 -.5 0 0 .5 .001\nGM 10 1 0 0 0 0 0 1. 0\nGE\nEN\n");
    assert_eq!(segs.len(), 6, "nec2c: 6 segments");
    assert_eq!(
        tags(&segs),
        vec![0; 6],
        "tag 0 means untagged; ITGI must not invent a tag"
    );
    close(
        &z_centres(&segs),
        &[-0.3333, 0.0, 0.3333, 0.6667, 1.0, 1.3333],
        "the copy is still made and still moved",
    );
}

/// The negative control the other cases need: an ordinary `GM` copy still works.
///
/// Without it, a change that refused every `GM` card would satisfy the refusal
/// test above and leave the rest looking fine.
#[test]
fn an_ordinary_gm_copy_is_unaffected() {
    let segs = geometry("GW 1 3 0 0 -.5 0 0 .5 .001\nGM 1 1 0 0 0 1. 0 0 0\nGE\nEN\n");
    assert_eq!(segs.len(), 6);
    assert_eq!(tags(&segs), vec![1, 1, 1, 2, 2, 2]);
}

/// FND-135. A same-tag copy (`ITGI = 0`) is addressed the way nec2c addresses
/// it — "tag 1 segment 77" is the 77th segment carrying tag 1, the copy's centre
/// — and it is solved as a wire of its own.
///
/// fnec numbered the copy's segments from 1 again, so segment 77 named nothing;
/// and it split wires only on a tag change, so the copy 3 m away was one
/// conductor with the original, jumping the gap.
///
/// Gated two ways. The identity needs no reference: the same two dipoles written
/// as tags 1 and 2, fed at tag 2 segment 26, are the same problem. nec2c 1.3.1
/// (captured 2026-09-27) gives 44.055 + j79.902 Ω for BOTH decks, and prints the
/// fed segment of the second as 77 as well.
#[test]
fn a_same_tag_copy_is_addressed_by_occurrence_and_solved_as_its_own_wire() {
    use nec_solver::{
        assemble_z_matrix_with_ground, build_deck_stamps, ground_model_from_deck,
        solve_hallen_routed, wire_endpoints_from_segs,
    };
    let solve = |text: &str, feed: (u32, u32)| {
        let deck = parse(text).expect("parses").deck;
        let segs = build_geometry(&deck).expect("geometry");
        let mut z = assemble_z_matrix_with_ground(&segs, 14.2e6, &ground_model_from_deck(&deck));
        let loads = build_deck_stamps(&deck, &segs, 14.2e6).diagonal;
        let routed = solve_hallen_routed(
            &deck,
            &segs,
            &mut z,
            14.2e6,
            &loads,
            nec_solver::HallenBasis::Pulse,
        )
        .expect("solves");
        let idx = segs
            .iter()
            .position(|s| s.tag == feed.0 && s.tag_index == feed.1)
            .expect("the fed segment exists");
        (
            num_complex::Complex64::new(1.0, 0.0) / routed.source_current(idx),
            wire_endpoints_from_segs(&segs).len(),
        )
    };
    let (copy, wires) = solve(
        "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGM 0 1 0 0 0 3 0 0 0\nGE 0\n\
         EX 0 1 77 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n",
        (1, 77),
    );
    assert_eq!(wires, 2, "the copy is its own wire, not a continuation");
    let (tagged, _) = solve(
        "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGW 2 51 3 0 -5.282 3 0 5.282 0.001\nGE 0\n\
         EX 0 2 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n",
        (2, 26),
    );
    assert!(
        (copy - tagged).norm() < 1e-9 * tagged.norm(),
        "same-tag copy {copy} vs two tags {tagged}"
    );
    assert!(
        (copy.re - 44.055).abs() < 2.0 && (copy.im - 79.902).abs() < 5.0,
        "{copy:.3}, nec2c 44.055 + j79.902"
    );
}
