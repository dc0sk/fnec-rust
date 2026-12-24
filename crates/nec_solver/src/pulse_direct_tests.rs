// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! What the pulse basis and the sinusoidal solver make of their systems (FND-518): every
//! one [`solve_augmented`] is given while an antenna is solved, against a QR that shares no
//! step with the elimination.
//!
//! - currents, on every route and drive, with loads and at 1 kHz;
//! - a wire in short pieces, at values the QR gave;
//! - the ratio of the pivots: present on every square system, silent on sound ones;
//! - a singular system is refused, and a rectangular one answered as it always was.

use super::*;
use crate::validate::{pivot_ratio_caveat, PivotRatio, LINEAR_PIVOT_RATIO_CAVEAT};
use nec_model::deck::NecDeck;
use std::cell::RefCell;

const ONE: Complex64 = Complex64::new(1.0, 0.0);
const ZERO: Complex64 = Complex64::new(0.0, 0.0);

/// A system [`solve_augmented`] was given, and its answer.
struct Seen {
    m: Vec<Vec<Complex64>>,
    y: Vec<Complex64>,
    x: Vec<Complex64>,
    pivot_ratio: Option<f64>,
}

thread_local! {
    /// The systems of this thread while a test collects them.
    static SEEN: RefCell<Option<Vec<Seen>>> = const { RefCell::new(None) };
}

/// Called by [`solve_augmented`] with every system it answered.
pub(crate) fn record(
    m: Vec<Vec<Complex64>>,
    y: &[Complex64],
    solved: &(Vec<Complex64>, Option<f64>),
) {
    SEEN.with_borrow_mut(|seen| {
        if let Some(seen) = seen {
            seen.push(Seen {
                m,
                y: y.to_vec(),
                x: solved.0.clone(),
                pivot_ratio: solved.1,
            });
        }
    });
}

/// `f`'s result, and the systems solved meanwhile.
fn collecting<T>(f: impl FnOnce() -> T) -> (T, Vec<Seen>) {
    SEEN.set(Some(Vec::new()));
    let result = f();
    (result, SEEN.take().expect("collecting"))
}

/// Least squares by Householder reflections, the columns scaled by their 2-norms.
fn qr(mat: &[Vec<Complex64>], y: &[Complex64]) -> Vec<Complex64> {
    let n = mat[0].len();
    let norm = |c: &[Complex64]| c.iter().map(Complex64::norm_sqr).sum::<f64>().sqrt();
    // By columns, the right side the last of them.
    let mut a: Vec<Vec<Complex64>> = (0..n).map(|c| mat.iter().map(|r| r[c]).collect()).collect();
    let scale: Vec<f64> = a.iter().map(|c| norm(c)).collect();
    for (c, s) in a.iter_mut().zip(&scale) {
        c.iter_mut().for_each(|v| *v /= s);
    }
    a.push(y.to_vec());
    let mut diagonal = Vec::with_capacity(n);
    for k in 0..n {
        let (done, rest) = a.split_at_mut(k + 1);
        let mut v = done[k][k..].to_vec();
        let size = norm(&v);
        let turn = if v[0] == ZERO {
            ONE
        } else {
            v[0] / v[0].norm()
        };
        diagonal.push(-turn * size);
        v[0] += turn * size;
        let square: f64 = v.iter().map(Complex64::norm_sqr).sum();
        rest.par_iter_mut().for_each(|c| {
            let along: Complex64 = v.iter().zip(&c[k..]).map(|(p, q)| p.conj() * q).sum();
            let t = along * (2.0 / square);
            c[k..].iter_mut().zip(&v).for_each(|(q, p)| *q -= t * p);
        });
    }
    let mut x = vec![ZERO; n];
    for i in (0..n).rev() {
        let known: Complex64 = (i + 1..n).map(|j| a[j][i] * x[j]).sum();
        x[i] = (a[n][i] - known) / diagonal[i];
    }
    x.iter_mut().zip(&scale).for_each(|(v, s)| *v /= s);
    x
}

/// The largest distance of two solutions over the largest of `b`.
fn apart(a: &[Complex64], b: &[Complex64]) -> f64 {
    let top = b.iter().fold(0.0_f64, |t, v| t.max(v.norm()));
    a.iter()
        .zip(b)
        .fold(0.0_f64, |t, (p, q)| t.max((p - q).norm()))
        / top
}

const DIPOLE: &str = "GW 1 21 0 0 -5 0 0 5 .001\n";
const YAGI: &str =
    "GW 1 21 -3 0 -5.3 -3 0 5.3 .001\nGW 2 21 0 0 -5 0 0 5 .001\nGW 3 21 2 0 -4.8 2 0 4.8 .001\n";
const BENT: &str = "GW 1 21 0 0 -5 0 0 0 .001\nGW 2 21 0 0 0 0 4 3 .001\n";
const TEE: &str = "GW 1 21 0 0 -5 0 0 0 .001\nGW 2 21 0 0 0 0 0 5 .001\nGW 3 21 0 0 0 5 0 0 .001\n";
const LOOP: &str = "GW 1 9 0 0 0 5 0 0 .001\nGW 2 9 5 0 0 5 0 5 .001\nGW 3 9 5 0 5 0 0 5 .001\nGW 4 9 0 0 5 0 0 0 .001\n";
const STEP: &str = "GW 1 21 0 0 -5 0 0 0 .001\nGW 2 21 0 0 0 0 0 5 .002\n";

const GAP: &str = "EX 0 1 5 0 1 0\n";
const CURRENT: &str = "EX 4 1 5 0 1 0\n";
const WAVE: &str = "EX 1 1 1 0 60 30 0\n";

fn deck_of(cards: &str, extra: &str, mhz: f64) -> NecDeck {
    let text = format!("CE\n{cards}GE 0\n{extra}FR 0 1 0 0 {mhz} 0\nEN\n");
    nec_parser::parse(&text).expect("parses").deck
}

/// The deck solved in the pulse basis by the session every frontend calls.
fn hallen(cards: &str, extra: &str, mhz: f64) -> crate::HallenRouted {
    let deck = deck_of(cards, extra, mhz);
    let segs = crate::build_geometry(&deck).expect("geometry");
    let f = mhz * 1e6;
    let mut z = crate::assemble_z_matrix_with_ground(&segs, f, &crate::GroundModel::FreeSpace);
    let loads = crate::stamps::build_deck_stamps(&deck, &segs, f).diagonal;
    crate::solve_hallen_routed(&deck, &segs, &mut z, f, &loads, HallenBasis::Pulse).expect("solves")
}

/// The deck, of straight wires and forward chains, solved as `--solver sinusoidal` does before
/// it decides whether to fall back.
fn sinusoidal(cards: &str, extra: &str, mhz: f64) -> HallenSolution {
    let deck = deck_of(cards, extra, mhz);
    let given = crate::build_geometry(&deck).expect("geometry");
    let order = crate::SegmentOrder::chains(&given);
    let segs = order.segments(&given);
    let f = mhz * 1e6;
    let mut z = crate::assemble_z_matrix_with_ground(&segs, f, &crate::GroundModel::FreeSpace);
    let loads = order.apply(&crate::stamps::build_deck_stamps(&deck, &given, f).diagonal);
    crate::stamps::stamp_hallen_load_columns(&mut z, &segs, f, &loads, None);
    let r = crate::build_hallen_rhs(&deck, &segs, f).expect("a right side");
    let (ends, junctions) = crate::merged_grouping(&segs);
    let s = solve_hallen_sinusoidal_basis(&z, &r.rhs, &r.cos_vec, &r.sin_vec, &ends, &junctions)
        .expect("solves");
    HallenSolution {
        currents: order.restore_currents(&s.currents),
        ..s
    }
}

/// The impedance at deck segment `segment` of wire `tag`.
fn impedance(cards: &str, extra: &str, (tag, segment): (u32, u32), i: &[Complex64]) -> Complex64 {
    let segs = crate::build_geometry(&deck_of(cards, extra, 14.2)).expect("geometry");
    ONE / i[crate::find_deck_segment(&segs, tag, segment).expect("the fed segment")]
}

/// Checks each system of a solve against the QR: `unknowns` of it are currents, or the
/// sinusoidal solver's coefficients of them.
fn check(name: &str, unknowns: impl Fn(usize) -> usize, seen: &[Seen], ratio: Option<f64>) -> f64 {
    assert_eq!(seen.len(), 1, "{name}: the systems solved");
    let s = &seen[0];
    let n = unknowns(s.x.len());
    let off = apart(&s.x[..n], &qr(&s.m, &s.y)[..n]);
    println!("{name}: {off:.1e} of the largest, pivot ratio {ratio:?}");
    assert_eq!(
        s.pivot_ratio, ratio,
        "{name}: the ratio did not reach the caller"
    );
    off
}

/// Every route, drive and frequency of the pulse basis, loads up to the largest used, and
/// the system each solves: its currents are the QR's to 1e-10 of the largest. With the old
/// Tikhonov term in the way most are not, the worst by 2 %.
#[test]
fn the_pulse_currents_are_the_qr_solution() {
    let mut worst = (0.0_f64, String::new());
    for (wires, cards) in [
        ("dipole", DIPOLE),
        ("yagi", YAGI),
        ("bent", BENT),
        ("T", TEE),
        ("loop", LOOP),
        ("step", STEP),
    ] {
        for (drive, ex) in [("gap", GAP), ("current", CURRENT), ("wave", WAVE)] {
            for (load, ld, mhz) in [
                ("bare", "", 14.2),
                ("50 ohm", "LD 4 1 5 5 50 20\n", 14.2),
                ("1e9 ohm", "LD 4 1 7 7 1e9 0\n", 14.2),
                ("1 kHz", "", 0.001),
            ] {
                let name = format!("{wires}, {drive}, {load}");
                let (r, seen) = collecting(|| hallen(cards, &format!("{ld}{ex}"), mhz));
                let off = check(&name, |_| r.currents.len(), &seen, r.pivot_ratio);
                if off > worst.0 {
                    worst = (off, name);
                }
            }
        }
    }
    println!("worst: {worst:?}");
    assert!(worst.0 <= 1e-10, "{worst:?}");
}

/// Bends, junctions, loops and radius steps far smaller than a wavelength, fed and receiving:
/// the class whose answers FND-518 moved by more than 2e-5 though no wire of it is thick. It
/// is the old solve that was off, by 1e-5 of the largest current or more. (By size the move
/// passes 2e-5 below 6.3e-4 wavelengths of total wire; 1 kHz is 3e-5 to 7e-5 here.)
#[test]
fn the_old_solve_was_off_on_electrically_tiny_antennas() {
    for (wires, cards) in [("bent", BENT), ("T", TEE), ("loop", LOOP), ("step", STEP)] {
        for (drive, ex) in [("fed", GAP), ("receiving", WAVE)] {
            let (r, seen) = collecting(|| hallen(cards, ex, 0.001));
            let (s, n) = (&seen[0], r.currents.len());
            let exact = qr(&s.m, &s.y);
            let old = solve_normal_equations(&s.m, &s.y, s.x.len()).expect("solves");
            let off = [&s.x, &old].map(|x| apart(&x[..n], &exact[..n]));
            println!(
                "{wires}, {drive}: {:.1e}, the old solve {:.1e}",
                off[0], off[1]
            );
            assert!(off[0] <= 1e-9, "{wires}, {drive}: {:e}", off[0]);
            assert!(off[1] >= 1e-5, "{wires}, {drive}: {:e}", off[1]);
        }
    }
}

/// The same for the sinusoidal solver, whose loads are its hardest: at 1e7 ohm the old term
/// left it so far from its own solution that it fell back to the pulse basis.
#[test]
fn the_sinusoidal_currents_are_the_qr_solution() {
    let mut worst = (0.0_f64, String::new());
    for (wires, cards, conductors) in [("dipole", DIPOLE, 1), ("yagi", YAGI, 3)] {
        for (load, ld, mhz) in [
            ("bare", "", 14.2),
            ("1e5 ohm", "LD 4 1 7 7 1e5 0\n", 14.2),
            ("1e7 ohm", "LD 4 1 7 7 1e7 0\n", 14.2),
            ("1 kHz", "", 0.001),
        ] {
            let name = format!("{wires}, {load}");
            let (r, seen) = collecting(|| sinusoidal(cards, &format!("{ld}{GAP}"), mhz));
            // Two constants a conductor follow the coefficients.
            let off = check(&name, |all| all - 2 * conductors, &seen, r.pivot_ratio);
            if off > worst.0 {
                worst = (off, name);
            }
        }
    }
    println!("worst: {worst:?}");
    assert!(worst.0 <= 1e-10, "{worst:?}");
}

/// FND-509: the sinusoidal currents of a loaded split dipole do not depend on the order of its
/// cards, which moves the geometry by one unit in the last place. To 1e-12 of the largest;
/// the normal equations made 1e-9 of it.
#[test]
fn the_order_of_the_cards_leaves_the_sinusoidal_currents() {
    let wires = [
        "GW 1 7 0 0 -2.5 0 0 -0.7 .001\n",
        "GW 2 9 0 0 -0.7 0 0 0.9 .001\n",
        "GW 3 5 0 0 0.9 0 0 2.5 .001\n",
    ];
    let extra = "LD 4 3 2 2 30 0\nEX 0 2 4 0 1 0\n";
    let solved = [[0, 1, 2], [1, 2, 0], [2, 0, 1]].map(|order| {
        let cards: String = order.map(|i| wires[i]).concat();
        let segs = crate::build_geometry(&deck_of(&cards, extra, 29.9)).expect("geometry");
        let i = sinusoidal(&cards, extra, 29.9).currents;
        let mut of: Vec<_> = segs
            .iter()
            .zip(i)
            .map(|(s, i)| ((s.tag, s.tag_index), i))
            .collect();
        of.sort_by_key(|(k, _)| *k);
        of.into_iter().map(|(_, i)| i).collect::<Vec<_>>()
    });
    for other in &solved[1..] {
        let moved = apart(other, &solved[0]);
        println!("{moved:.1e} of the largest");
        assert!(moved <= 1e-12, "{moved:e}");
    }
}

/// The survey's dipole with 10 Mohm in its fifth segment (design 7.1). The sinusoidal solver's
/// own answer, at the QR's value, where the old one missed its equations by 2.2 % and the
/// command line printed the pulse basis's 36.6855 − j391.8263 instead.
#[test]
fn a_large_load_is_the_sinusoidal_solvers_own_answer() {
    let extra = "LD 4 1 5 5 1e7 0\nEX 0 1 11 0 1 0\n";
    let r = sinusoidal(DIPOLE, extra, 14.2);
    let z = impedance(DIPOLE, extra, (1, 11), &r.currents);
    println!("{z:.6}");
    let off = (z - Complex64::new(36.282_8, -392.818_0)).norm();
    assert!(off < 1e-3, "{off} ohm from the QR's value");
}

/// The thin dipole 1 m from a wire of 5 cm radius in `pieces` (FND-518).
fn beside_a_thick_wire(pieces: usize) -> String {
    format!("GW 1 41 0 0 -5 0 0 5 .001\nGW 2 {pieces} 1 0 -5 1 0 5 .05\n")
}

/// FND-518's own case, down to pieces of a quarter of the radius: the impedance the QR gives,
/// to 1e-7 of it, and it settles. The old term gave 14.73 − j58.48 at 801 pieces. The ratio
/// of the pivots stays silent: it is a sound answer.
#[test]
fn short_pieces_on_a_thick_wire_settle_in_the_pulse_basis() {
    let mut last: Option<(Complex64, f64)> = None;
    for (pieces, re, im) in THICK {
        let cards = beside_a_thick_wire(pieces);
        let extra = "EX 0 1 21 0 1 0\n";
        let r = hallen(&cards, extra, 14.2);
        let z = impedance(&cards, extra, (1, 21), &r.currents);
        let off = (z - Complex64::new(re, im)).norm() / z.norm();
        assert!(off < 1e-7, "{pieces}: {off:e} from the QR's value");
        let ratio = r.pivot_ratio.expect("a square system");
        println!("{pieces}: {z:.9}, pivot ratio {ratio:.1e}");
        assert_eq!(pivot_ratio_caveat(ratio), None, "{pieces}: {ratio:e}");
        let step = last.map_or(f64::INFINITY, |(before, _)| (z - before).norm());
        if let Some((_, before)) = last {
            assert!(step < 0.95 * before, "{pieces}: {step} ohm after {before}");
        }
        last = Some((z, step));
    }
}

/// `(pieces, R, X)` by the QR of this file, in ohms.
const THICK: [(usize, f64, f64); 4] = [
    (101, 2.605_767_117, -56.348_964_084),
    (201, 2.464_658_461, -55.252_954_082),
    (401, 2.379_481_639, -54.302_182_807),
    (801, 2.333_598_365, -53.486_175_728),
];

/// The ratio of the pivots is there on every route and silent on a load of 1e9 ohm and at
/// 1 kHz, both of which these solves answer well.
#[test]
fn the_pivot_ratio_is_silent_on_sound_pulse_solves() {
    let load = "LD 4 1 7 7 1e9 0\n";
    for (name, cards) in [
        ("dipole", DIPOLE),
        ("bent", BENT),
        ("T", TEE),
        ("loop", LOOP),
    ] {
        for (ex, ld, mhz) in [(GAP, load, 14.2), (WAVE, load, 14.2), (GAP, "", 0.001)] {
            let ratio = hallen(cards, &format!("{ld}{ex}"), mhz)
                .pivot_ratio
                .expect("a square system");
            println!("{name} {mhz} MHz: {ratio:.1e}");
            assert_eq!(pivot_ratio_caveat(ratio), None, "{name}: {ratio:e}");
        }
    }
}

/// The sinusoidal solver's ratio is silent, at its own limit, where its answer is sound: 1e9
/// ohm in the feed, 5.8e-7, which Hallén's limit would announce, and FND-518's thick wire in
/// 801 pieces. At 1e14 ohm it speaks: 5.8e-12, and a current 1e-5 of the largest off.
#[test]
fn the_sinusoidal_pivot_ratio_is_judged_at_its_own_limit() {
    let ratio = |cards: &str, extra: &str| {
        let ratio = sinusoidal(cards, extra, 14.2).pivot_ratio;
        let ratio = ratio.expect("a square system");
        println!("{ratio:.1e}");
        ratio
    };
    let loaded = |ohms: &str| ratio(DIPOLE, &format!("LD 4 1 11 11 {ohms} 0\nEX 0 1 11 0 1 0\n"));
    let sound = loaded("1e9");
    assert!(pivot_ratio_caveat(sound).is_some(), "{sound:e}");
    assert_eq!(PivotRatio::Sinusoidal(sound).caveat(), None);
    let thick = ratio(&beside_a_thick_wire(801), "EX 0 1 21 0 1 0\n");
    assert_eq!(PivotRatio::Sinusoidal(thick).caveat(), None);
    let doubtful = PivotRatio::Sinusoidal(loaded("1e14")).caveat();
    assert!(doubtful.is_some_and(|s| s.contains("nearly singular")));
}

/// A square system one part in 1e9 from a singular one is solved, and its ratio of the
/// pivots speaks: no antenna is known that makes the pulse basis's do so.
#[test]
fn the_pivot_ratio_speaks_on_a_nearly_singular_system() {
    let c = |re: f64| Complex64::new(re, 0.0);
    let m = |d: f64| vec![vec![c(1.0), c(2.0)], vec![c(1.0), c(2.0 + d)]];
    let (x, ratio) = solve_augmented(m(1e-9), &[c(3.0), c(3.0 + 1e-9)]).expect("solves");
    let ratio = ratio.expect("a square system");
    assert!(ratio < LINEAR_PIVOT_RATIO_CAVEAT, "{ratio:e}");
    assert!(pivot_ratio_caveat(ratio).is_some_and(|s| s.contains("nearly singular")));
    assert!((x[0] - ONE).norm() < 1e-5, "{x:?}");
    let (_, sound) = solve_augmented(m(1.0), &[c(3.0), c(4.0)]).expect("solves");
    assert_eq!(pivot_ratio_caveat(sound.expect("a square system")), None);
}

/// A square system without a solution is refused by name. The least squares of the arm for
/// rectangular ones would answer it, its Tikhonov term choosing one of many.
#[test]
fn a_singular_square_system_is_refused() {
    let c = |re: f64| Complex64::new(re, 0.0);
    let m = vec![vec![c(1.0), c(2.0)], vec![c(1.0), c(2.0)]];
    let y = [c(3.0), c(3.0)];
    assert!(solve_normal_equations(&m, &y, 2).is_ok());
    assert!(matches!(solve_augmented(m, &y), Err(SolveError::Singular)));
}

/// A rectangular system is still the old least squares, bit for bit: the bits are of the
/// solver before FND-518, on numbers that no library function enters. It has no pivot ratio.
#[test]
fn a_rectangular_system_is_answered_as_before() {
    let m: Vec<Vec<Complex64>> = (0..5)
        .map(|r| {
            (0..3)
                .map(|c| {
                    Complex64::new(((r * r + c) % 7) as f64, ((r + 2 * c * c) % 5) as f64 / 4.0)
                })
                .collect()
        })
        .collect();
    let y: Vec<Complex64> = (0..5)
        .map(|r| Complex64::new(1.0, r as f64 / 2.0))
        .collect();
    let (x, ratio) = solve_augmented(m, &y).expect("solves");
    let bits: Vec<[u64; 2]> = x.iter().map(|v| [v.re.to_bits(), v.im.to_bits()]).collect();
    println!("{x:?} {bits:#x?}");
    assert_eq!(bits, RECTANGULAR);
    assert_eq!(ratio, None);
}

const RECTANGULAR: [[u64; 2]; 3] = [
    [0x3fe0_7761_01ed_582e, 0x3fdf_1fbc_6d48_17fc],
    [0xbff8_bc46_24bd_a941, 0x3fe0_8bbf_aee3_f9d5],
    [0x3ff3_d787_97b8_e169, 0xbfd8_1823_e450_1057],
];
