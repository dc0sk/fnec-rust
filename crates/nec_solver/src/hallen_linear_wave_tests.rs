// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The linear basis under an incident plane wave (FND-504/505, PR 9 spec §19, §19.R).
//!
//! The forcing itself is held to quadrature beside its closed form (`crate::planewave`,
//! A8). Here receiving antennas are solved, each through [`solve`], which asks the
//! content guard first, against the same antenna written another way, or against its own
//! transmit solve. The gate's receiving antenna, a half-wave wire in free space under a
//! wave from broadside, is under a prediction (P9W): its one run is not a test's, so no
//! wave here is within 20° of broadside to such a wire, sweeps and twins included.

use super::*;
use crate::hallen_session::linear_port_tests::{self as port, Solved};
use crate::planewave::IncidentPlaneWave;
use crate::HallenBasis;

const F: f64 = 14e6;
const BASES: [HallenBasis; 2] = [HallenBasis::Pulse, HallenBasis::Linear];

/// DW-a's wire, half a wavelength in free space.
const WIRE: &str = "GW 1 15 0 0 -5.3534368 0 0 5.3534368 0.001\n";
/// DW-v, which is DG-v in free space: arms of 0.25 λ drooping 45°.
const VEE: &str = "GW 1 7 -3.7854515 0 2.6386726 0 0 6.4241241 0.001\n\
                   GW 2 7 0 0 6.4241241 3.7854515 0 2.6386726 0.001\n";
/// DG-s's wire: 30° from level, its centre 0.30 λ up.
const SLOPED: &str = "GW 1 15 -4.6362123 0 3.7474058 4.6362123 0 9.1008426 0.001\n";
/// A level wire of 0.35 λ, 0.10 λ up. DG-a's own half wavelength is not taken: with its
/// mirror 0.20 λ away it is the gate's DA-d.
const LEVEL: &str = "GW 1 15 -3.7474058 0 2.1413747 3.7474058 0 2.1413747 0.001\n";
/// A wire of 0.35 λ parallel to nothing here.
const BESIDE: &str = "GW 3 15 -2.1 2.5 2.4 3.7 4.9 5.9 0.001\n";
/// DC-L: a riser of 0.15 λ on the ground and 0.10 λ along.
const CONTACT: &str = "GW 1 6 0 0 0 0 0 3.2120621 0.001\n\
                       GW 2 4 0 0 3.2120621 2.1413747 0 3.2120621 0.001\n";

fn parse(text: &str) -> (nec_model::deck::NecDeck, Vec<Segment>, GroundModel) {
    let deck = nec_parser::parse(text).expect("parses").deck;
    let segs = crate::build_geometry(&deck).expect("geometry");
    let ground = crate::ground_model_from_deck(&deck);
    crate::f15_like::assert_not_family_like(&deck, &segs, &ground, F);
    (deck, segs, ground)
}

/// The routed solve, after the content guard, in either basis.
fn solve(text: &str, basis: HallenBasis) -> Solved {
    parse(text);
    port::solve(text, basis)
}

/// `gws` over the ground cards `ground`, with `cards` and the source `ex`.
fn deck(gws: &str, ground: &str, cards: &str, ex: &str) -> String {
    format!("CE\n{gws}{ground}{cards}{ex}\nFR 0 1 0 0 14 0\nEN\n")
}

const FREE: &str = "GE 0\n";

fn largest(currents: &[Complex64]) -> f64 {
    currents.iter().map(|c| c.norm()).fold(0.0, f64::max)
}

/// The largest distance of two lists of currents, over the largest current of `a`.
fn apart(a: &[Complex64], b: impl IntoIterator<Item = Complex64>) -> f64 {
    let b: Vec<Complex64> = b.into_iter().collect();
    assert_eq!(a.len(), b.len());
    let off = a.iter().zip(&b).map(|(a, b)| (a - b).norm());
    off.fold(0.0, f64::max) / largest(a)
}

/// The mirror images of the `GW` cards `gws`, each written from the same end, their tags
/// raised by 10.
fn mirrored(gws: &str) -> String {
    gws.lines()
        .map(|l| {
            let mut f: Vec<String> = l.split_whitespace().map(String::from).collect();
            f[1] = (f[1].parse::<u32>().expect("a tag") + 10).to_string();
            for z in [5, 8] {
                f[z] = format!("{}", -f[z].parse::<f64>().expect("a height"));
            }
            f.join(" ") + "\n"
        })
        .collect()
}

/// T1 (PR 9 spec §19, §19.R R4): a receiving antenna over perfect ground is the sum of two
/// free-space solves of its wires and their mirrors, under the same wave and under the one
/// from 180° − θ with η negated and the sense of an ellipse reversed: the reflected field
/// vector is `−M p`, and `−M θ̂(θ) = θ̂(180° − θ)`, `−M φ̂ = −φ̂`. Within 1e-7 of the largest
/// current, read from the solver, in both bases: level, sloped, bent, two wires, on the
/// ground, and there with a load on both halves.
///
/// A level wire has one cosine for both waves; the sloped and bent ones have two. The
/// direct wave alone is printed beside it: what the reflected one is worth.
#[test]
fn a_receiving_antenna_over_perfect_ground_is_the_sum_of_two_waves_on_its_twin() {
    let on = "GE 1\nGN 1\n";
    let over = "GE 0\nGN 1\n";
    let pair = format!("{LEVEL}{BESIDE}");
    let load = "LD 4 1 2 2 50 20\n";
    // Name, wires, ground, load, EX type, θ, φ, η, axial ratio.
    type Case<'a> = (&'a str, &'a str, &'a str, &'a str, u8, [f64; 4]);
    let cases: [Case; 10] = [
        ("level", LEVEL, over, "", 1, [50.0, 30.0, 25.0, 0.0]),
        (
            "level, elliptic",
            LEVEL,
            over,
            "",
            2,
            [50.0, 30.0, 25.0, 0.5],
        ),
        ("sloped", SLOPED, over, "", 1, [75.0, 10.0, 20.0, 0.0]),
        (
            "sloped, elliptic",
            SLOPED,
            over,
            "",
            3,
            [75.0, 10.0, 20.0, 0.4],
        ),
        ("bent", VEE, over, "", 1, [50.0, 30.0, 25.0, 0.0]),
        ("bent, elliptic", VEE, over, "", 3, [50.0, 30.0, 25.0, 0.4]),
        ("two wires", &pair, over, "", 1, [50.0, 30.0, 25.0, 0.0]),
        ("contact", CONTACT, on, "", 1, [50.0, 30.0, 25.0, 0.0]),
        (
            "contact, elliptic",
            CONTACT,
            on,
            "",
            2,
            [65.0, 20.0, 40.0, 0.5],
        ),
        (
            "contact, loaded",
            CONTACT,
            on,
            load,
            1,
            [50.0, 30.0, 25.0, 0.0],
        ),
    ];
    let mut failures = Vec::new();
    for (name, gws, ground, load, kind, [theta, phi, eta, ratio]) in cases {
        let ex = |kind: u8, theta: f64, eta: f64| {
            format!("EX {kind} 1 1 0 {theta} {phi} {eta} 0 0 {ratio}")
        };
        let grounded = deck(gws, ground, load, &ex(kind, theta, eta));
        let both = format!("{gws}{}", mirrored(gws));
        let image_load = load.replace("LD 4 1 ", "LD 4 11 ");
        let twin = |ex: &str| deck(&both, FREE, &format!("{load}{image_load}"), ex);
        for basis in BASES {
            let g = solve(&grounded, basis).r.currents;
            let direct = solve(&twin(&ex(kind, theta, eta)), basis).r.currents;
            let reflected = solve(
                &twin(&ex([1, 3, 2][usize::from(kind) - 1], 180.0 - theta, -eta)),
                basis,
            );
            let n = g.len();
            assert_eq!(direct.len(), 2 * n, "{name}");
            let sum = direct.iter().zip(&reflected.r.currents).map(|(a, b)| a + b);
            let off = apart(&g, sum.take(n));
            let alone = apart(&g, direct[..n].iter().copied());
            println!(
                "T1 {name}, {basis:?}: {off:.2e} of {:.4e} A (tol 1e-7); the direct wave \
                 alone {alone:.2e}",
                largest(&g)
            );
            if off.is_nan() || off > 1e-7 {
                failures.push(format!("{name}, {basis:?}: {off:e}"));
            }
            if alone < 0.05 {
                failures.push(format!(
                    "{name}, {basis:?}: the reflected wave is nothing here"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The `GW` card `card` written from its other end.
fn turned(card: &str) -> String {
    let mut f: Vec<&str> = card.split_whitespace().collect();
    for i in 3..6 {
        f.swap(i, i + 3);
    }
    f.join(" ") + "\n"
}

/// T3 (PR 9 spec §19): a card written from its other end, or in another place, is the same
/// antenna: every current of DW-a's wire and of DW-v is the same, or its negative where
/// the segment is read the other way, within 1e-9 of the largest.
#[test]
fn a_receiving_antenna_reads_the_same_in_any_spelling() {
    let cards: Vec<String> = VEE.lines().map(|l| format!("{l}\n")).collect();
    let (a, b) = (cards[0].clone(), cards[1].clone());
    let v = "EX 1 1 1 0 60 20 0";
    let w = "EX 1 1 1 0 45 0 0";
    // Name, wires, respelled wires, wave, the tags turned.
    let cases: [(&str, String, String, &str, &[u32]); 5] = [
        ("DW-a turned", WIRE.into(), turned(WIRE), w, &[1]),
        (
            "DW-v, cards exchanged",
            VEE.into(),
            format!("{b}{a}"),
            v,
            &[],
        ),
        (
            "DW-v, arm 1 turned",
            VEE.into(),
            format!("{}{b}", turned(&a)),
            v,
            &[1],
        ),
        (
            "DW-v, arm 2 turned",
            VEE.into(),
            format!("{a}{}", turned(&b)),
            v,
            &[2],
        ),
        (
            "DW-v, both turned and exchanged",
            VEE.into(),
            format!("{}{}", turned(&b), turned(&a)),
            v,
            &[1, 2],
        ),
    ];
    for (name, gws, respelled, ex, reversed) in cases {
        let one = solve(&deck(&gws, FREE, "", ex), HallenBasis::Linear);
        let two = solve(&deck(&respelled, FREE, "", ex), HallenBasis::Linear);
        let n = one
            .segs
            .iter()
            .filter(|s| s.tag == 1)
            .map(|s| s.tag_index)
            .max();
        let n = n.expect("tag 1");
        let theirs = one.segs.iter().map(|s| {
            if s.is_deck_segment() {
                if reversed.contains(&s.tag) {
                    -two.r.currents[two.at((s.tag, n + 1 - s.tag_index))]
                } else {
                    two.r.currents[two.at((s.tag, s.tag_index))]
                }
            } else {
                // A flank of a refined end has no address; `apart` still needs an entry.
                one.r.currents[s.global_index]
            }
        });
        let off = apart(&one.r.currents, theirs);
        println!("T3 {name}: {off:.2e} of the largest current (tol 1e-9)");
        assert!(off <= 1e-9, "{name}: {off:e}");
    }
}

/// T5 (PR 9 spec §19.R R7): an antenna moved by `d` in free space meets the same wave with
/// another phase, so every current is multiplied by `exp(+jk r̂·d)`: the sign and the
/// reference of the phase, on DW-a's wire and on DW-v with a wire beside it.
#[test]
fn a_moved_antenna_has_its_currents_turned_by_the_waves_phase() {
    let d = [3.1, -4.7, 2.3];
    let k = 2.0 * std::f64::consts::PI * F / C0;
    let two = format!("{VEE}{BESIDE}");
    for (name, gws, theta, phi) in [
        ("DW-a", WIRE, 45.0_f64, 0.0_f64),
        ("pair", &two, 60.0, 20.0),
    ] {
        let moved: String = gws
            .lines()
            .map(|l| {
                let mut f: Vec<String> = l.split_whitespace().map(String::from).collect();
                for i in 0..6 {
                    let x: f64 = f[3 + i].parse().expect("a coordinate");
                    f[3 + i] = format!("{:.10}", x + d[i % 3]);
                }
                f.join(" ") + "\n"
            })
            .collect();
        let ex = format!("EX 1 1 1 0 {theta} {phi} 0");
        let (t, p) = (theta.to_radians(), phi.to_radians());
        let r = [t.sin() * p.cos(), t.sin() * p.sin(), t.cos()];
        let turn = Complex64::from_polar(1.0, k * (r[0] * d[0] + r[1] * d[1] + r[2] * d[2]));
        assert!((turn - turn.conj()).norm() > 0.1 && (turn - 1.0).norm() > 0.1);
        for basis in BASES {
            let here = solve(&deck(gws, FREE, "", &ex), basis).r.currents;
            let there = solve(&deck(&moved, FREE, "", &ex), basis).r.currents;
            let off = apart(&there, here.iter().map(|i| i * turn));
            println!("T5 {name}, {basis:?}: {off:.2e} of the largest current (tol 1e-8)");
            assert!(off <= 1e-8, "{name}, {basis:?}: {off:e}");
        }
    }
}

/// R5 (PR 9 spec §19.R): a wave with no field along the antenna is an answer, not an
/// error. One of no amplitude gives exactly no current; one polarised across the wire
/// (at 45°), or arriving along it from either end, gives none beyond rounding, bounded
/// against the same wave polarised in the wire's plane. Over a ground a wave along the
/// wire is not null: its reflection is not along it.
#[test]
fn a_wave_with_no_field_along_the_wire_drives_no_current() {
    let current = |gws: &str, ground: &str, ex: &str, basis| {
        largest(&solve(&deck(gws, ground, "", ex), basis).r.currents)
    };
    for basis in BASES {
        let co = current(WIRE, FREE, "EX 1 1 1 0 45 0 0", basis);
        assert!(co > 1e-2, "{co}");
        for (name, ex) in [
            ("polarised across", "EX 1 1 1 0 45 0 90"),
            ("from the upper end", "EX 1 1 1 0 0 0 0"),
            ("from the lower end", "EX 1 1 1 0 180 0 0"),
        ] {
            let i = current(WIRE, FREE, ex, basis);
            println!("R5 {name}, {basis:?}: {i:.1e} A of {co:.2e} (tol 1e-12 of it)");
            assert!(i <= 1e-12 * co, "{name}, {basis:?}: {i:e}");
        }
        let grounded = current(SLOPED, "GE 0\nGN 1\n", "EX 1 1 1 0 60 0 0", basis);
        println!("R5 along a sloped wire over perfect ground, {basis:?}: {grounded:.2e} A");
        assert!(grounded > 1e-2, "{grounded}");
    }
    let (_, segs, ground) = parse(&deck(WIRE, FREE, "", "EX 1 1 1 0 45 0 0"));
    let route = PathLinear::new(&segs, &ground, F, &[]).expect("one path");
    let nothing = IncidentPlaneWave {
        theta_deg: 45.0,
        phi_deg: 0.0,
        eta_deg: 0.0,
        axial_ratio: 0.0,
        sense: 0.0,
        e0: 0.0,
    };
    let field = IncidentField::new(&nothing, &ground, F);
    let r = route
        .solve(&route.matrix(), Excitation::Wave(&field))
        .expect("an answer");
    assert!(
        r.currents.iter().all(|i| i.norm() == 0.0),
        "{:?}",
        r.currents
    );
    // No source at all stays an error.
    assert!(route.solve(&route.matrix(), &[]).is_err());
}

/// One plan serves every direction of a sweep: each current is, to the bit, that of a
/// plan made for the direction alone and of the routed solve. DW-v loaded, over perfect
/// ground too, and on the ground. The matrix handed in is a pulse fill, which a linear
/// plan does not read.
#[test]
fn a_receive_plan_answers_every_direction_as_its_own_solve() {
    let load = "LD 4 1 2 2 50 20\n";
    for (gws, ground) in [
        (VEE, FREE),
        (VEE, "GE 0\nGN 1\n"),
        (CONTACT, "GE 1\nGN 1\n"),
    ] {
        // The whole sweep's card, for the guard.
        parse(&deck(gws, ground, load, "EX 1 3 2 0 25 10 30 20 40"));
        let mut plan = None;
        let mut seen: Vec<Vec<Complex64>> = Vec::new();
        for (theta, phi) in (0..3).flat_map(|i| (0..2).map(move |j| (25 + 20 * i, 10 + 40 * j))) {
            let text = deck(gws, ground, load, &format!("EX 1 1 1 0 {theta} {phi} 30"));
            let (deck, segs, model) = parse(&text);
            let loads = crate::stamps::build_deck_stamps(&deck, &segs, F).diagonal;
            let new = || {
                crate::plan_hallen_planewave(
                    &segs,
                    F,
                    &model,
                    &loads,
                    &loads,
                    HallenBasis::Linear,
                    crate::surface_wave::ReflectedField::ScalarImage,
                )
                .expect("plans")
            };
            let plan = plan.get_or_insert_with(new);
            assert_eq!(plan.basis(), HallenBasis::Linear);
            let z = crate::assemble_z_matrix_with_ground(&segs, F, &model);
            assert_eq!(z.basis(), HallenBasis::Pulse);
            let by = |plan: &crate::PlaneWavePlan| {
                crate::solve_hallen_planewave_planned(&deck, &segs, &z, F, plan).expect("solves")
            };
            let shared = by(plan);
            assert_eq!(shared, by(&new()), "θ {theta}, φ {phi}");
            assert_eq!(shared, solve(&text, HallenBasis::Linear).r.currents);
            assert!(seen
                .iter()
                .all(|s| apart(&shared, s.iter().copied()) > 1e-3));
            seen.push(shared);
        }
        assert_eq!(seen.len(), 6);
    }
}

/// `∫ I_tx E_t ds` over the deck, the current `I_tx` of a unit source and the wave's own
/// field along each segment, written here from the angles (not from the product's field):
/// `E = θ̂ cos η + φ̂ sin η` times `exp(+jk r̂·r)`. The pulse current is a step per
/// segment, taken at its midpoint; the linear one is a line from midpoint to midpoint
/// along the path, a bend included, and falls to zero at the two tips.
///
/// The currents are the ones the report lists, one per segment of the deck: a refined
/// tip's flanks are left out, as in the values registered for P9W.
fn reaction(segs: &[Segment], i_tx: &[Complex64], wave: [f64; 3], basis: HallenBasis) -> Complex64 {
    let [theta, phi, eta] = wave.map(f64::to_radians);
    let k = 2.0 * std::f64::consts::PI * F / C0;
    let r = [
        theta.sin() * phi.cos(),
        theta.sin() * phi.sin(),
        theta.cos(),
    ];
    let e: [f64; 3] = std::array::from_fn(|i| {
        let th = [
            theta.cos() * phi.cos(),
            theta.cos() * phi.sin(),
            -theta.sin(),
        ];
        let ph = [-phi.sin(), phi.cos(), 0.0];
        th[i] * eta.cos() + ph[i] * eta.sin()
    });
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    // Simpson over half a segment, 16 intervals: 1e-11 of it at these lengths.
    const STEPS: u32 = 16;
    let simpson = (0..=STEPS).map(|m| {
        let w = if m == 0 || m == STEPS {
            1.0
        } else {
            f64::from(2 + 2 * (m % 2))
        };
        (f64::from(m) / f64::from(STEPS), w / f64::from(3 * STEPS))
    });
    let simpson: Vec<(f64, f64)> = simpson.collect();
    // Each deck segment's start, direction and length, and its current.
    let pieces: Vec<([f64; 3], [f64; 3], f64, Complex64)> = segs
        .iter()
        .filter(|s| s.is_deck_segment())
        .map(|s| {
            let (u, l) = (s.direction, s.deck_length());
            let start = std::array::from_fn(|i| s.midpoint[i] - 0.5 * l * u[i]);
            (start, u, l, i_tx[s.global_index])
        })
        .collect();
    for pair in segs.windows(2) {
        let gap = (0..3).map(|i| (pair[0].end[i] - pair[1].start[i]).abs());
        assert!(gap.fold(0.0, f64::max) < 1e-6, "one path, written along it");
    }
    let mut sum = Complex64::new(0.0, 0.0);
    for (n, &(start, u, length, i_here)) in pieces.iter().enumerate() {
        let field = |t: f64| {
            let at = std::array::from_fn(|i| start[i] + u[i] * t);
            Complex64::from_polar(dot(e, u), k * dot(r, at))
        };
        if basis == HallenBasis::Pulse {
            sum += i_here * field(0.5 * length) * length;
            continue;
        }
        // The current at an end of the segment: on the line to the neighbour's midpoint,
        // or zero at a tip. The decks here are one path, written along it.
        let at_end = |m: Option<usize>| match m {
            Some(m) => {
                let (_, _, other, there) = pieces[m];
                (i_here * other + there * length) / (other + length)
            }
            None => Complex64::new(0.0, 0.0),
        };
        let before = at_end(n.checked_sub(1));
        let after = at_end((n + 1 < pieces.len()).then_some(n + 1));
        for (from, a, b) in [(0.0, before, i_here), (0.5, i_here, after)] {
            for &(x, w) in &simpson {
                let i = a + (b - a) * x;
                sum += i * field((from + 0.5 * x) * length) * (w * 0.5 * length);
            }
        }
    }
    sum
}

/// `|I_rx − ∫ I_tx E_t ds| / |I_rx|` at the segment `at`, both solved in `basis`.
fn reciprocity_defect(
    gws: &str,
    load: &str,
    at: (u32, u32),
    wave: [f64; 3],
    basis: HallenBasis,
) -> f64 {
    let [theta, phi, eta] = wave;
    let rx = solve(
        &deck(gws, FREE, load, &format!("EX 1 1 1 0 {theta} {phi} {eta}")),
        basis,
    );
    let tx = solve(
        &deck(gws, FREE, load, &format!("EX 0 {} {} 0 1 0", at.0, at.1)),
        basis,
    );
    let i = rx.r.currents[rx.at(at)];
    let volts = reaction(&tx.segs, &tx.r.currents, wave, basis);
    (i - volts).norm() / i.norm()
}

/// `gws` with each card's segments multiplied by the odd `s`; [`fine`] is the segment
/// that keeps the midpoint of base segment `j`.
fn refined(gws: &str, s: u32) -> String {
    gws.lines()
        .map(|l| {
            let mut f: Vec<String> = l.split_whitespace().map(String::from).collect();
            f[2] = (f[2].parse::<u32>().expect("segments") * s).to_string();
            f.join(" ") + "\n"
        })
        .collect()
}

fn fine(j: u32, s: u32) -> u32 {
    (j - 1) * s + s.div_ceil(2)
}

/// T2 (PR 9 spec §19, §19.R R2, R8): the current a wave drives at a segment is
/// `+∫ I_tx E_t ds`, `I_tx` the current of 1 V there. Off the centre of DW-a's wire, on
/// DW-v, and on DW-a's wire with a load beside a tip; at the centre of a symmetric wire
/// two mirrored directions give one current, and a wrong sign of the phase is unseen.
/// The two sides agree in the limit, not on a mesh: the defect falls at each of three
/// meshes and is inside the antenna's own C1 on the two C1 has (DW-a 0.02062 and 0.01445,
/// DW-v 0.03900 and 0.02594 of the current, spec §7 and §19.R R10).
#[test]
fn a_received_current_is_the_reaction_of_the_transmit_current() {
    type Case<'a> = (
        &'a str,
        &'a str,
        Option<(u32, &'a str)>,
        (u32, u32),
        [f64; 3],
        [f64; 2],
    );
    let a = [0.02062, 0.01445];
    let v = [0.03900, 0.02594];
    let cases: [Case; 5] = [
        ("DW-a off centre", WIRE, None, (1, 4), [45.0, 0.0, 0.0], a),
        (
            "DW-a off centre, from below",
            WIRE,
            None,
            (1, 4),
            [120.0, 0.0, 0.0],
            a,
        ),
        ("DW-v", VEE, None, (2, 4), [60.0, 20.0, 0.0], v),
        (
            "DW-v, other polarisation",
            VEE,
            None,
            (1, 3),
            [40.0, 70.0, 35.0],
            v,
        ),
        (
            "DW-a loaded",
            WIRE,
            Some((2, "50 20")),
            (1, 6),
            [45.0, 0.0, 0.0],
            a,
        ),
    ];
    let mut failures = Vec::new();
    for (name, gws, load, (tag, j), wave, bound) in cases {
        for basis in BASES {
            let d = [1, 3, 9].map(|s| {
                let load = load.map_or(String::new(), |(at, z)| {
                    format!("LD 4 1 {0} {0} {z}\n", fine(at, s))
                });
                reciprocity_defect(&refined(gws, s), &load, (tag, fine(j, s)), wave, basis)
            });
            println!(
                "T2 {name}, {basis:?}: {:.3e} {:.3e} {:.3e} at 1, 3 and 9 times the mesh",
                d[0], d[1], d[2]
            );
            if basis == HallenBasis::Pulse {
                continue;
            }
            if !(d[0] < bound[0] && d[1] < bound[1]) {
                failures.push(format!("{name}: {d:?} not inside {bound:?}"));
            }
            if !(d[2] < d[1] && d[1] < d[0]) {
                failures.push(format!("{name}: {d:?} does not fall"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// P9W's tolerance (PR 9 spec §19.R R1): the reciprocity defect at the centre of F1's
/// wire, which is DW-a's, on the four meshes of the gate's receiving antenna, under waves
/// 45°, 55° and 65° from the wire. The rule, fixed before any linear defect was measured:
/// twice the largest of a mesh's three, rounded up to two digits, one number per mesh.
/// It is written in the gate's `holdout.toml`; here each is computed again.
///
/// Three of the four are above the 0.0019 the registration allows, so P9W is judged by its
/// clauses (Version B). The defect is nearly the same in every direction and is `(kh)²/12`,
/// 3.66e-3 and 8.6e-4 at the two spacings `h`: what a line between midpoints loses of the
/// area under a cosine.
#[test]
fn the_registered_tolerance_of_the_receiving_antenna_follows_its_rule() {
    let decks = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/nec-cli/tests/data/hallen-gate/decks");
    let registered = [
        // Registered, and by the rule now: the width of the feed's gap (FND-588) moved the
        // transmit antenna's current by enough to round two of them up.
        ("U.n15", 8.2e-3, 8.3e-3),
        ("U.n31", 2.0e-3, 2.0e-3),
        ("T27.n15", 7.4e-3, 7.5e-3),
        ("T27.n31", 1.8e-3, 1.8e-3),
    ];
    for (mesh, registered, want) in registered {
        // F1, the transmit antenna: no deck of the receiving one is read.
        let text = std::fs::read_to_string(decks.join(format!("F1.{mesh}.nec"))).expect("F1");
        let of = |card: &str| -> String {
            let lines = text.lines().filter(|l| l.starts_with(card));
            lines.map(|l| format!("{l}\n")).collect()
        };
        let source = of("EX");
        let f: Vec<u32> = source
            .split_whitespace()
            .skip(1)
            .take(3)
            .map(|x| x.parse().expect("an integer"))
            .collect();
        assert_eq!(f[0], 0, "{source}");
        for basis in BASES {
            let d = [45.0, 55.0, 65.0]
                .map(|t| reciprocity_defect(&of("GW"), "", (f[1], f[2]), [t, 0.0, 0.0], basis));
            let twice = 2.0 * d.into_iter().fold(0.0, f64::max);
            let unit = 10f64.powf(twice.log10().floor() - 1.0);
            let tau = (twice / unit).ceil() * unit;
            println!(
                "tau {mesh}, {basis:?}: {:.4e} {:.4e} {:.4e}, twice the largest {twice:.4e}, \
                 rounded up {tau:.1e}",
                d[0], d[1], d[2]
            );
            if basis == HallenBasis::Linear {
                assert!(
                    (tau - want).abs() < 1e-9,
                    "{mesh}: {tau:e} for {want:e}, registered {registered:e}"
                );
            }
        }
    }
}
