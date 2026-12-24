// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-504: a straight run one segment long is split into thirds for the Hallén solve,
//! as a free end's segment is. Which segments those are, that no other is touched, and
//! the size limit asked again after the split.

use nec_parser::parse;
use nec_solver::{
    build_deck_geometry, build_geometry, free_end_segments, ground_joins_wire_ends,
    one_segment_runs, GeometryError, Segment, SegmentPart, MAX_SEGMENTS,
};

fn deck(text: &str) -> nec_model::deck::NecDeck {
    parse(text).unwrap_or_else(|e| panic!("{e}: {text}")).deck
}

/// `segs` as the deck wrote them: which of its segments were split.
fn split(segs: &[Segment]) -> Vec<bool> {
    segs.iter()
        .filter(|s| s.is_deck_segment())
        .map(|s| s.part == SegmentPart::Centre)
        .collect()
}

/// A chain of straight runs with `pieces[i]` segments each, 0.5 m a segment, every
/// joint a right angle (x, y, z in turn, so it never meets itself), and one wire a run.
fn chain(pieces: &[usize]) -> String {
    let (mut p, mut out) = ([0.0f64, 0.0, 20.0], String::from("CE\n"));
    for (i, &n) in pieces.iter().enumerate() {
        let mut q = p;
        q[i % 3] += 0.5 * n as f64;
        out += &format!(
            "GW {} {n} {} {} {} {} {} {} .001\n",
            i + 1,
            p[0],
            p[1],
            p[2],
            q[0],
            q[1],
            q[2]
        );
        p = q;
    }
    out + "GE 0\nEX 0 1 1 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n"
}

/// Every run is listed, not the first alone, on chains whose runs are known by how they
/// were made: 200 of them, 2 to 13 runs of 1 to 3 pieces.
#[test]
fn every_run_of_one_piece_is_listed_and_split() {
    let mut x = 0x2545_f491_4f6c_dd1du64;
    let mut next = |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 33) % n
    };
    let mut several = 0;
    for _ in 0..200 {
        let pieces: Vec<usize> = (0..2 + next(12)).map(|_| 1 + next(3) as usize).collect();
        let text = chain(&pieces);
        let own = build_deck_geometry(&deck(&text)).unwrap();
        let mut want = Vec::new();
        let mut at = 0;
        for &n in &pieces {
            if n == 1 {
                want.push(at);
            }
            at += n;
        }
        several += usize::from(want.len() > 1);
        assert_eq!(one_segment_runs(&own), want, "{pieces:?}");
        let solved = build_geometry(&deck(&text)).unwrap_or_else(|e| panic!("{pieces:?}: {e}"));
        let marks: Vec<bool> = (0..own.len())
            .map(|i| i == 0 || i + 1 == own.len() || want.contains(&i))
            .collect();
        assert_eq!(split(&solved), marks, "{pieces:?}");
        assert!(one_segment_runs(&solved).is_empty(), "{pieces:?}");
    }
    assert!(several > 100, "{several} chains with more than one");
}

fn decks_under(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).expect("readable") {
        let p = e.expect("entry").path();
        if p.is_dir() {
            decks_under(&p, out);
        } else if p.extension().is_some_and(|x| x == "nec") {
            out.push(p);
        }
    }
}

/// Over every deck of the repository: a segment is split exactly where it has a free end
/// or is a run by itself, and the others are the deck's own to the bit. So a deck without
/// such a run has the geometry it had.
#[test]
fn no_segment_is_split_but_free_ends_and_runs() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for d in ["corpus", "apps", "crates"] {
        decks_under(&root.join(d), &mut files);
    }
    let (mut without, mut with) = (0, Vec::new());
    for f in &files {
        let Ok(parsed) = parse(&String::from_utf8_lossy(&std::fs::read(f).unwrap())) else {
            continue;
        };
        let (Ok(own), Ok(solved)) = (
            build_deck_geometry(&parsed.deck),
            build_geometry(&parsed.deck),
        ) else {
            continue;
        };
        let mut want = free_end_segments(&own, ground_joins_wire_ends(&parsed.deck));
        let runs = one_segment_runs(&own);
        for &i in &runs {
            want[i] = true;
        }
        assert_eq!(split(&solved), want, "{}", f.display());
        for (s, o) in solved
            .iter()
            .filter(|s| s.is_deck_segment())
            .zip(&own)
            .filter(|(s, _)| s.part == SegmentPart::Whole)
        {
            assert_eq!(
                (s.start, s.end, s.length, s.radius),
                (o.start, o.end, o.length, o.radius)
            );
        }
        if runs.is_empty() {
            without += 1;
        } else {
            with.push(f.file_name().unwrap().to_string_lossy().into_owned());
        }
    }
    println!("{without} decks without a run; with: {with:?}");
    assert!(without > 100, "only {without} decks without a run");
    assert!(
        with.iter()
            .any(|n| n == "u-one-segment-negative-r-freesp.nec"),
        "{with:?}"
    );
}

/// A deck inside the limit that the split takes past it is refused before the matrix is
/// asked for, and told why; one that stays inside solves its geometry.
#[test]
fn the_size_limit_is_asked_again_after_the_split() {
    let fits = MAX_SEGMENTS as usize / 3;
    let own = build_geometry(&deck(&chain(&vec![1; fits]))).unwrap();
    assert_eq!(own.len(), 3 * fits);
    let text = chain(&vec![1; fits + 1]);
    match build_geometry(&deck(&text)) {
        Err(e @ GeometryError::RunSplitExceedsBudget { .. }) => {
            let m = e.to_string();
            assert!(
                m.contains("one segment long") && m.contains(&(3 * (fits + 1)).to_string()),
                "{m}"
            );
        }
        other => panic!("{:?}", other.map(|s| s.len())),
    }
    // The deck's own segments, which the MPIE solves, are inside it.
    assert_eq!(build_deck_geometry(&deck(&text)).unwrap().len(), fits + 1);
}

/// A taper of `n` pieces on z, `rdel` in length and `r1` to `r2` in radius: as its `GC`
/// card and as one `GW` a piece, made in nec2c's own order of operations.
fn taper(n: u32, rdel: f64, r1: f64, r2: f64) -> [String; 2] {
    let card = format!("GW 1 {n} 0 0 1 0 0 6 0\nGC 0 0 {rdel} {r1} {r2}\n");
    let step = |s: &Segment| {
        format!(
            "GW 1 1 {} {} {} {} {} {} {}\n",
            s.start[0], s.start[1], s.start[2], s.end[0], s.end[1], s.end[2], s.radius
        )
    };
    let own = build_deck_geometry(&deck(&format!("CE\n{card}GE 0\nEN\n"))).unwrap();
    [card, own.iter().map(step).collect()]
}

/// A `GC` taper and its pieces written out have one Hallén geometry, every field of it,
/// alone and under each card that copies wires; and a taper is one wire in the deck's
/// own segments, which the MPIE solves.
#[test]
fn a_taper_card_and_its_pieces_written_out_are_one_geometry() {
    for (rdel, r1, r2) in [
        (1.1, 0.002, 0.002),
        (1.0, 0.0005, 0.002),
        (1.05, 0.002, 0.0005),
    ] {
        let [card, pieces] = taper(9, rdel, r1, r2);
        for (copy, of) in [
            ("", 1),
            ("GM 1 2 0 0 0 1.5 0 0\n", 3),
            ("GM 0 0 0 0 0 1.5 1 2\nGR 1 3\n", 3),
            ("GX 1 001\n", 2),
            ("GW 7 4 5 0 0 5 0 3 0.001\n", 2),
        ] {
            let build = |g: &str| build_geometry(&deck(&format!("CE\n{g}{copy}GE 0\nEN\n")));
            let (a, b) = (build(&card).unwrap(), build(&pieces).unwrap());
            assert_eq!(a, b, "{rdel} {r1} {r2} {copy:?}");
            let own = build_deck_geometry(&deck(&format!("CE\n{card}{copy}GE 0\nEN\n"))).unwrap();
            let wires: std::collections::BTreeSet<_> = own.iter().map(|s| s.wire).collect();
            assert_eq!(wires.len(), of, "{copy:?}");
        }
    }
}
