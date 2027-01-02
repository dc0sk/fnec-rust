// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! GUI-CHK-012: a new antenna from its type, band and height.

use nec_gui::app_state::{ActiveTab, AppState, Message, SweepPhase};
use nec_gui::bands::{Band, BANDS};
use nec_gui::radio_swr::{swr_at_radio, Transformer};
use nec_gui::session::Session;
use nec_gui::solve::{deck_warnings, deck_warnings_at, load_model_doc_str, solve_deck_str};
use nec_gui::solve::{sweep_deck_str, SolverKind};
use nec_gui::starter::{Built, Choice, Kind, Soil};
use nec_solver::validate::RunFrequencies;

fn choice(kind: Kind, band: &str, height: &str, soil: Soil) -> Choice {
    let band = Band::from_label(band);
    Choice {
        kind,
        band,
        height: height.into(),
        soil,
        trim: 1.0,
    }
}

fn built(kind: Kind, band: &str, height: &str, soil: Soil) -> Built {
    choice(kind, band, height, soil)
        .build()
        .unwrap_or_else(|e| panic!("{kind} {band} {height}: {e}"))
}

type Wire = (u32, [f64; 3], [f64; 3]);

fn wires(b: &Built) -> Vec<Wire> {
    let doc = load_model_doc_str(&b.deck).expect("the built deck parses");
    doc.wires
        .iter()
        .map(|w| {
            let c = w.to_card().expect("a wire");
            (c.segments, c.start, c.end)
        })
        .collect()
}

fn length(w: &Wire) -> f64 {
    (0..3)
        .map(|k| (w.1[k] - w.2[k]).powi(2))
        .sum::<f64>()
        .sqrt()
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 2e-4)
}

/// 20 m band: 14.175 MHz.
const LAMBDA_20: f64 = 299.792458 / 14.175;

/// Coordinates from the geometry the guide describes, not from the module.
#[test]
fn each_type_has_the_shape_it_is_named_for() {
    let h = 12.0;
    let w = wires(&built(Kind::Dipole, "20 m", "12", Soil::Average));
    let half = 0.483 * LAMBDA_20 / 2.0;
    assert_eq!(w.len(), 1);
    assert!(near(w[0].1, [-half, 0.0, h]) && near(w[0].2, [half, 0.0, h]));
    assert_eq!(w[0].0 % 2, 1, "a middle segment to feed");

    let w = wires(&built(Kind::InvertedV, "20 m", "12", Soil::Average));
    let leg = 0.487 * LAMBDA_20 / 2.0;
    let (x, z) = (leg * 0.75f64.sqrt(), h - leg / 2.0);
    assert_eq!(w.len(), 2);
    assert!(near(w[0].1, [-x, 0.0, z]) && near(w[1].2, [x, 0.0, z]));
    assert!(near(w[0].2, [0.0, 0.0, h]) && w[0].2 == w[1].1, "{w:?}");

    let w = wires(&built(Kind::Vertical, "20 m", "12", Soil::Average));
    let l = 0.239 * LAMBDA_20;
    let d = l * 0.5f64.sqrt();
    assert_eq!(w.len(), 5);
    assert!(near(w[0].1, [0.0, 0.0, h]) && near(w[0].2, [0.0, 0.0, h + l]));
    for (i, (x, y)) in [(d, 0.0), (0.0, d), (-d, 0.0), (0.0, -d)]
        .into_iter()
        .enumerate()
    {
        assert!(near(w[i + 1].2, [x, y, h - d]), "radial {i}: {w:?}");
        assert_eq!(w[i + 1].1, w[0].1, "radial {i} starts at the base");
    }

    let w = wires(&built(Kind::EndFed, "20 m", "12", Soil::Average));
    let gap = 0.005 * LAMBDA_20;
    assert_eq!(
        (w.len(), w[0].0),
        (3, 1),
        "a one-segment wire has the source"
    );
    assert!(near(w[0].1, [-gap, 0.0, h]) && near(w[0].2, [gap, 0.0, h]));
    assert!(w[1].1 == w[0].2 && near(w[1].2, [0.470 * LAMBDA_20, 0.0, h]));
    assert!(w[2].1 == w[0].1 && near(w[2].2, [-0.05 * LAMBDA_20, 0.0, h]));

    let w = wires(&built(Kind::DeltaLoop, "20 m", "12", Soil::Average));
    let side = 1.06 * LAMBDA_20 / 3.0;
    let low = h - side * 0.75f64.sqrt();
    assert_eq!(w.len(), 3);
    assert!(near(w[0].1, [-side / 2.0, 0.0, low]) && near(w[0].2, [side / 2.0, 0.0, low]));
    assert!(near(w[1].2, [0.0, 0.0, h]));
    assert!(w[0].2 == w[1].1 && w[1].2 == w[2].1 && w[2].2 == w[0].1);
    assert_eq!(w[0].0 % 2, 1, "a middle segment to feed");
}

/// Reflection at 50 Ω behind a transformer.
fn gamma(re: f64, im: f64, ratio: f64) -> (f64, f64) {
    let (a, b, c) = (re / ratio - 50.0, im / ratio, re / ratio + 50.0);
    let d = c * c + b * b;
    ((a * c + b * b) / d, (b * c - a * b) / d)
}

/// nec2c 1.3.1 on the same decks: 20 m, 12 m up, free space and average soil.
/// The V, dipole and loop are within 0.01 in reflection; the other two have their
/// source where the two programs' source models differ.
#[test]
fn each_type_agrees_with_nec2c() {
    for (kind, ratio, tolerance, free, soil) in [
        (Kind::Dipole, 1.0, 0.01, (70.88, -8.59), (61.81, -11.12)),
        (Kind::InvertedV, 1.0, 0.01, (57.23, -9.23), (51.32, -15.41)),
        (Kind::Vertical, 1.0, 0.04, (49.88, -4.61), (49.87, -2.79)),
        (Kind::EndFed, 49.0, 0.05, (2206.7, 51.26), (2146.0, 356.65)),
        (Kind::DeltaLoop, 2.0, 0.01, (114.83, -2.58), (134.36, -0.53)),
    ] {
        for (s, want) in [(Soil::FreeSpace, free), (Soil::Average, soil)] {
            let r = solve_deck_str(&built(kind, "20 m", "12", s).deck, SolverKind::Hallen)
                .expect("solves");
            let (a, b) = (gamma(r.z_re, r.z_im, ratio), gamma(want.0, want.1, ratio));
            let off = (a.0 - b.0).hypot(a.1 - b.1);
            assert!(
                off < tolerance,
                "{kind} {s}: {} {:+}j, nec2c {want:?}, {off:.4}",
                r.z_re,
                r.z_im
            );
        }
    }
}

/// Where the SWR behind the type's transformer is lowest, as a part of the centre
/// frequency away from it, on a grid of 0.25 %; and the SWR there.
fn dip(deck: &str, kind: Kind, centre: f64) -> (f64, f64) {
    let step = centre * 0.0025;
    let pts = sweep_deck_str(
        deck,
        centre - 12.0 * step,
        centre + 12.0 * step,
        step,
        SolverKind::Hallen,
    )
    .expect("sweeps");
    pts.iter()
        .map(|p| {
            let s = swr_at_radio(p.z_re, p.z_im, kind.transformer());
            (p.freq_mhz / centre - 1.0, s)
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .expect("points")
}

#[test]
fn the_lowest_swr_falls_near_the_middle_of_the_band() {
    for kind in Kind::ALL {
        for band in ["40 m", "20 m", "10 m"] {
            for soil in Soil::ALL {
                let b = built(kind, band, "15", soil);
                let (off, swr) = dip(&b.deck, kind, Band::from_label(band).centre());
                assert!(
                    off.abs() < 0.0205 && swr < 1.8,
                    "{kind} {band} {soil}: {off} {swr}"
                );
                // Free space has no soil to move it.
                if soil == Soil::FreeSpace {
                    assert!(off.abs() < 0.0105, "{kind} {band}: {off}");
                }
            }
        }
    }
}

/// Three times the segments must not move the dip: an end-fed wire fed in a
/// segment beside the joint moved by 1 %.
#[test]
fn the_dip_does_not_follow_the_number_of_segments() {
    for kind in Kind::ALL {
        let b = built(kind, "20 m", "12", Soil::FreeSpace);
        let mut finer = String::new();
        let mut feed = None;
        for line in b.deck.lines() {
            let mut f: Vec<String> = line.split(' ').map(str::to_owned).collect();
            if f[0] == "GW" {
                let n: u32 = f[2].parse().expect("segments");
                // The one-segment feed stays one segment.
                if n > 1 {
                    f[2] = (3 * n).to_string();
                }
                if feed.is_none() {
                    feed = Some(n > 1);
                }
            }
            if f[0] == "EX" && feed == Some(true) {
                let s: u32 = f[3].parse().expect("segment");
                // The middle third of the old segment, so the source stays put.
                f[3] = (3 * s - 1).to_string();
            }
            finer.push_str(&f.join(" "));
            finer.push('\n');
        }
        assert_ne!(finer, b.deck);
        let centre = Band::from_label("20 m").centre();
        let (a, c) = (dip(&b.deck, kind, centre), dip(&finer, kind, centre));
        assert!(
            (a.0 - c.0).abs() < 0.003 && (a.1 - c.1).abs() < 0.1,
            "{kind}: {a:?} against {c:?}"
        );
    }
}

/// Every type, band and height either says what it needs or gives a deck that
/// parses, stays above the ground and earns no warning anywhere in the band; the
/// loop has the solver's standing one.
#[test]
fn every_choice_is_refused_or_builds_clean() {
    let (mut refused, mut ok) = (0, 0);
    for kind in Kind::ALL {
        for band in BANDS {
            for height in ["1", "3", "10", "30"] {
                let c = choice(kind, band.label, height, Soil::Average);
                let b = match c.build() {
                    Ok(b) => b,
                    Err(e) => {
                        assert!(e.contains("needs a height of at least"), "{e}");
                        refused += 1;
                        continue;
                    }
                };
                ok += 1;
                for w in wires(&b) {
                    let low = w.1[2].min(w.2[2]);
                    assert!(low > 0.49, "{kind} {band} {height}: {low}");
                    let per_wave = 299.792458 / band.end / (length(&w) / f64::from(w.0));
                    assert!(per_wave > 20.0, "{kind} {band}: {per_wave}");
                }
                let mut said = deck_warnings(&b.deck, SolverKind::Hallen);
                said.extend(deck_warnings_at(
                    &b.deck,
                    SolverKind::Hallen,
                    RunFrequencies::Given {
                        hz: &[band.start * 1e6, band.end * 1e6],
                        source: "the sweep",
                    },
                ));
                said.retain(|w| !(kind == Kind::DeltaLoop && w.contains("closed loop")));
                assert!(said.is_empty(), "{kind} {band} {height}: {said:?}");
            }
        }
    }
    assert!(refused > 20 && ok > 150, "{refused} refused, {ok} built");
}

/// The height a refusal names is enough, and a centimetre less is not.
#[test]
fn the_height_a_refusal_names_is_the_lowest_that_builds() {
    for kind in Kind::ALL {
        for band in BANDS {
            let e = choice(kind, band.label, "0.1", Soil::FreeSpace)
                .build()
                .expect_err("too low");
            let named = e
                .split("at least ")
                .nth(1)
                .and_then(|t| t.split(' ').next())
                .expect("a height");
            let m: f64 = named.parse().expect("a number");
            assert!(choice(kind, band.label, named, Soil::FreeSpace)
                .build()
                .is_ok());
            let less = format!("{:.2}", m - 0.01);
            let e = choice(kind, band.label, &less, Soil::FreeSpace).build();
            assert!(e.is_err(), "{kind} {band}: {less} of {named}");
        }
    }
}

#[test]
fn a_height_that_is_no_height_is_refused_in_words() {
    for h in ["", " ", "ten", "inf", "NaN", "1e999"] {
        let e = choice(Kind::Dipole, "20 m", h, Soil::Average).build();
        let e = e.expect_err(h);
        assert!(e.contains("in metres"), "{h}: {e}");
    }
    for h in ["0", "-5"] {
        let e = choice(Kind::Dipole, "20 m", h, Soil::Average).build();
        assert!(e.expect_err(h).contains("at least 1.00 m"));
    }
    let e = choice(Kind::Dipole, "20 m", "501", Soil::Average).build();
    assert!(e.expect_err("too high").contains("at most 500 m"));
    // A decimal comma is how half of Europe types it.
    assert_eq!(
        built(Kind::Dipole, "20 m", "7,5", Soil::Average).deck,
        built(Kind::Dipole, "20 m", "7.5", Soil::Average).deck
    );
}

/// The lengths in the sentence are the lengths of the wires.
#[test]
fn the_summary_names_the_lengths_to_cut() {
    for (kind, which) in [
        (Kind::Dipole, vec![0]),
        (Kind::InvertedV, vec![0, 1]),
        (Kind::Vertical, vec![0, 1, 2, 3, 4]),
        (Kind::DeltaLoop, vec![0, 1, 2]),
    ] {
        let b = built(kind, "40 m", "20", Soil::Average);
        let w = wires(&b);
        for i in which {
            let l = format!("{:.2} m", length(&w[i]));
            assert!(b.summary.contains(&l), "{l}: {}", b.summary);
        }
        assert!(b.deck.contains(b.summary.split(": ").nth(1).expect("text")));
    }
    let b = built(Kind::EndFed, "40 m", "20", Soil::Average);
    let w = wires(&b);
    // Cut from the feed point, which is in the middle of the source's wire.
    for l in [w[1].2[0], -w[2].2[0]] {
        assert!(b.summary.contains(&format!("{l:.2} m")), "{}", b.summary);
    }
    assert!(b.summary.contains("49:1"));
    // The bands where 49:1 does not reach SWR 2 at every height are named.
    for band in BANDS {
        let b = built(Kind::EndFed, band.label, "10", Soil::Average);
        let (_, swr) = dip(&b.deck, Kind::EndFed, band.centre());
        let told = b.summary.contains("a little above 2");
        assert_eq!(told, swr > 1.9, "{band}: {swr}");
    }
}

/// Only a level wire, only over soil, and only when low.
#[test]
fn a_low_wire_over_soil_is_told_that_its_dip_moves() {
    let says = |k, band, h, s| built(k, band, h, s).summary.contains("the dip moves");
    assert!(says(Kind::Dipole, "160 m", "3", Soil::Average));
    assert!(says(Kind::EndFed, "160 m", "3", Soil::Average));
    assert!(!says(Kind::Dipole, "160 m", "3", Soil::FreeSpace));
    assert!(!says(Kind::Dipole, "160 m", "4", Soil::Average));
    assert!(!says(Kind::Dipole, "20 m", "1", Soil::Average));
}

fn with(c: Choice) -> AppState {
    let mut state = AppState::default();
    state.apply(&Message::StarterKindSelected(c.kind));
    state.apply(&Message::StarterBandSelected(c.band));
    state.apply(&Message::StarterHeightChanged(c.height));
    state.apply(&Message::StarterSoilSelected(c.soil));
    state
}

#[test]
fn build_fills_the_editor_the_range_and_the_transformer() {
    let c = choice(Kind::EndFed, "40 m", "9", Soil::Average);
    let mut state = with(c.clone());
    let before = state.sweep_start.clone();
    assert!(!state.editor.loaded, "a choice alone builds nothing");
    state.apply(&Message::NewDeck);
    assert_eq!(state.active_tab, ActiveTab::Editor);
    let want = load_model_doc_str(&c.build().expect("builds").deck).expect("parses");
    assert_eq!(
        state.editor.doc.to_deck_string(),
        want.to_deck_string(),
        "the editor holds the built antenna"
    );
    assert_ne!(state.sweep_start, before);
    assert_eq!(
        (&*state.sweep_start, &*state.sweep_end, &*state.sweep_step),
        ("7", "7.3", "0.005")
    );
    assert_eq!(state.sweep_transformer, Transformer::To49);
    assert!(matches!(state.sweep_phase, SweepPhase::Idle));
    // The next one is of its own type and does not keep the 49:1.
    state.apply(&Message::StarterKindSelected(Kind::DeltaLoop));
    state.apply(&Message::StarterHeightChanged("20".into()));
    assert_eq!(
        state.sweep_transformer,
        Transformer::To49,
        "not before Build"
    );
    state.apply(&Message::NewDeck);
    assert_eq!(state.sweep_transformer, Transformer::To2);
}

/// A refused choice asks nothing and leaves antenna, range and transformer.
#[test]
fn a_refused_choice_changes_nothing() {
    let mut state = with(choice(Kind::Dipole, "20 m", "10", Soil::Average));
    state.apply(&Message::NewDeck);
    state.apply(&Message::EditWireAdd);
    let held = state.editor.doc.to_deck_string();
    state.apply(&Message::StarterKindSelected(Kind::InvertedV));
    state.apply(&Message::StarterBandSelected(Band::from_label("160 m")));
    state.active_tab = ActiveTab::Sweep;
    state.apply(&Message::NewDeck);
    assert_eq!(state.editor.doc.to_deck_string(), held);
    assert_eq!(state.editor.pending_discard, None, "nothing to ask");
    assert_eq!(state.sweep_start, "14");
    assert_eq!(
        state.active_tab,
        ActiveTab::Editor,
        "where the form says why"
    );
    // Agreed to lose the edits for a choice that fits, then changed it.
    state.apply(&Message::StarterBandSelected(Band::from_label("20 m")));
    state.apply(&Message::NewDeck);
    assert!(state.editor.pending_discard.is_some());
    state.apply(&Message::StarterHeightChanged(String::new()));
    state.apply(&Message::DiscardConfirmed);
    assert_eq!(state.editor.doc.to_deck_string(), held);
}

#[test]
fn the_choices_survive_a_restart() {
    let c = choice(Kind::Vertical, "30 m", "6.5", Soil::FreeSpace);
    let text = Session::from_state(&with(c.clone()))
        .to_toml()
        .expect("toml");
    let mut state = AppState::default();
    Session::from_toml(&text)
        .expect("parses")
        .apply_to(&mut state);
    assert_eq!(state.starter, c);
    // A file of another build: unknown labels fall back.
    let mut other = Session::from_toml("deck_path = \"a.nec\"\n").expect("parses");
    other.apply_to(&mut state);
    assert_eq!(state.starter, Choice::default());
    other.starter_kind = "Yagi".into();
    other.starter_band = "70 cm".into();
    other.starter_soil = "sea".into();
    other.apply_to(&mut state);
    assert_eq!(state.starter, Choice::default());
    for m in [
        Message::StarterKindSelected(Kind::Dipole),
        Message::StarterBandSelected(BANDS[0]),
        Message::StarterHeightChanged("3".into()),
        Message::StarterSoilSelected(Soil::Average),
    ] {
        assert!(nec_gui::app_state::persists_to_session(&m), "{m:?}");
    }
}

/// The binary shows the form in both states of the Edit tab.
#[test]
fn the_edit_tab_shows_the_form() {
    let main = include_str!("../src/main.rs");
    assert_eq!(main.matches("self.starter_form(),").count(), 2);
    for part in [
        "Message::StarterKindSelected",
        "Message::StarterBandSelected",
        "Message::StarterSoilSelected",
        ".on_input(Message::StarterHeightChanged)",
        "on_press_maybe(built.is_ok().then_some(Message::NewDeck))",
        "format!(\"refused: {e}\")",
    ] {
        assert!(main.contains(part), "{part}");
    }
}
