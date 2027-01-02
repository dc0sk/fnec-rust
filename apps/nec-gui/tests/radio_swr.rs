// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// GUI-CHK-011: what the Sweep tab says about the 50 Ω side of the feed — the
// transformer, the usable ranges, the summary, the band buttons and Wider.

use nec_gui::app_state::{persists_to_session, AppState, Message, SweepPhase};
use nec_gui::bands::BANDS;
use nec_gui::plot::{swr, PlotMetric};
use nec_gui::radio_swr::{
    chart_title, cursor_text, plotted_value, summary, swr_at_radio, usable_ranges, Transformer,
};
use nec_gui::session::Session;
use nec_gui::solve::{sweep_deck_str, FeedRow, SolverKind, SweepPoint};

fn point(freq_mhz: f64, z_re: f64, z_im: f64) -> SweepPoint {
    SweepPoint {
        freq_mhz,
        z_re,
        z_im,
        ..SweepPoint::default()
    }
}

/// `n` points from `f0` in steps of `df`, with impedance `z(f)`.
fn sweep(f0: f64, df: f64, n: usize, z: impl Fn(f64) -> (f64, f64)) -> Vec<SweepPoint> {
    (0..n)
        .map(|i| {
            let f = f0 + i as f64 * df;
            let (r, x) = z(f);
            point(f, r, x)
        })
        .collect()
}

/// 50 Ω with a reactance that rises by `slope` Ω a MHz through zero at `f0`. Its
/// SWR is 2 where |X| = 50/√2.
fn dip(f0: f64, slope: f64) -> impl Fn(f64) -> (f64, f64) {
    move |f| (50.0, slope * (f - f0))
}
const X_AT_2: f64 = 35.355_339_059_327_38;

#[allow(clippy::field_reassign_with_default)] // AppState has private fields.
fn done(points: Vec<SweepPoint>) -> AppState {
    let mut state = AppState::default();
    state.sweep_phase = SweepPhase::Done(points);
    state
}

// ── Transformer ──────────────────────────────────────────────────────────────

#[test]
fn a_transformer_divides_the_antenna_impedance_by_its_ratio() {
    for (t, n) in Transformer::ALL.into_iter().zip([1, 4, 6, 9, 49, 64]) {
        assert_eq!(t.ratio(), n);
        let n = f64::from(n);
        assert!((swr_at_radio(50.0 * n, 0.0, t) - 1.0).abs() < 1e-12, "{t}");
        assert!((swr_at_radio(100.0 * n, 0.0, t) - 2.0).abs() < 1e-12, "{t}");
        assert!(
            (swr_at_radio(30.0 * n, 40.0 * n, t) - 3.0).abs() < 1e-12,
            "{t}"
        );
        assert_eq!(Transformer::from_label(&t.label()), t);
    }
    assert_eq!(
        swr_at_radio(72.0, -9.0, Transformer::None),
        swr(72.0, -9.0, 50.0)
    );
    assert!(Transformer::To49.label().starts_with("49:1"));
    assert_eq!(Transformer::from_label("5:1"), Transformer::None);
}

/// The chart, its title, the cursor line and the summary name and use the ratio;
/// |Z| and the antenna's impedance stay the antenna's.
#[test]
fn every_view_of_the_sweep_goes_through_the_transformer() {
    let p = point(14.1, 2450.0, 0.0);
    let t = Transformer::To49;
    assert!((plotted_value(PlotMetric::Swr, &p, t) - 1.0).abs() < 1e-12);
    assert_eq!(plotted_value(PlotMetric::Swr, &p, Transformer::None), 10.0);
    assert_eq!(plotted_value(PlotMetric::ZMag, &p, t), 2450.0);
    assert_eq!(
        chart_title(PlotMetric::Swr, t),
        "SWR at 50 Ω through 49:1 vs f (MHz)"
    );
    assert_eq!(
        chart_title(PlotMetric::Swr, Transformer::None),
        "SWR at 50 Ω vs f (MHz)"
    );
    assert_eq!(chart_title(PlotMetric::ZMag, t), "|Z| (Ω) vs f (MHz)");
    assert_eq!(
        cursor_text(&p, t),
        "cursor: 14.100 MHz   Z = 2450.00 + j0.00 Ω   |Z| = 2450.0 Ω   \
         SWR at 50 Ω through 49:1 = 1.00   50 Ω side: 50.00 + j0.00 Ω"
    );
    assert_eq!(
        cursor_text(&point(7.0, 0.0, -75.0), Transformer::None),
        "cursor: 7.000 MHz   Z = 0.00 - j75.00 Ω   |Z| = 75.0 Ω   SWR at 50 Ω = ∞"
    );

    let mut state = done(vec![p]);
    assert!(state.sweep_cursor_text().contains("SWR at 50 Ω = 49.00"));
    state.apply(&Message::SweepTransformerSelected(t));
    assert!(state.sweep_cursor_text().contains("through 49:1 = 1.00"));
    assert!(state.sweep_summary()[0].contains("through 49:1, ideal transformer, no cable loss"));
    assert!(state.sweep_summary()[1].starts_with("Lowest swept SWR: 1.00 at 14.100 MHz"));
    assert!(
        matches!(state.sweep_phase, SweepPhase::Done(_)),
        "no new solve"
    );
}

// ── Usable ranges ────────────────────────────────────────────────────────────

/// Where the impedance is a straight line in frequency the edges are exact, on
/// any mesh; the same antenna seen through a transformer has the same edges.
#[test]
fn the_edges_of_a_usable_range_lie_between_the_swept_points() {
    for (df, n) in [(0.1, 11), (0.017, 60)] {
        let pts = sweep(7.0, df, n, dip(7.43, 200.0));
        let (r, hidden) = usable_ranges(&pts, Transformer::None);
        assert_eq!((r.len(), hidden.len()), (1, 0));
        let half = X_AT_2 / 200.0;
        assert!((r[0].low - (7.43 - half)).abs() < 1e-9, "{r:?}");
        assert!((r[0].high - (7.43 + half)).abs() < 1e-9, "{r:?}");
        assert!(!r[0].open_low && !r[0].open_high);
        let inside = pts.iter().filter(|p| swr(p.z_re, p.z_im, 50.0) <= 2.0);
        assert_eq!(r[0].points, inside.count());

        let high = sweep(7.0, df, n, |f| (2450.0, 49.0 * 200.0 * (f - 7.43)));
        let (h, _) = usable_ranges(&high, Transformer::To49);
        assert!((h[0].low - r[0].low).abs() < 1e-9 && (h[0].high - r[0].high).abs() < 1e-9);
    }
}

/// A series circuit, whose reactance is not a straight line: Q 20, 50 kHz steps. It
/// bends by 0.0125 Ω between two points, at 282 Ω a MHz: 44 Hz.
#[test]
fn a_curved_reactance_moves_the_edges_by_tens_of_hertz() {
    let (f0, q) = (7.1, 20.0);
    let pts = sweep(6.5, 0.05, 25, |f| (50.0, 50.0 * q * (f / f0 - f0 / f)));
    let (r, _) = usable_ranges(&pts, Transformer::None);
    let b = X_AT_2 / (50.0 * q);
    for (got, sign) in [(r[0].low, -1.0), (r[0].high, 1.0)] {
        let want = f0 * (sign * b / 2.0 + (b * b / 4.0 + 1.0).sqrt());
        assert!((got - want).abs() < 5e-5, "{got} for {want}");
    }
}

#[test]
fn a_range_that_reaches_an_end_of_the_sweep_is_open_there() {
    let (r, _) = usable_ranges(&sweep(7.0, 0.05, 9, dip(7.0, 200.0)), Transformer::None);
    assert!(r[0].open_low && !r[0].open_high && r[0].low == 7.0);
    let (r, _) = usable_ranges(&sweep(7.0, 0.05, 9, dip(7.4, 200.0)), Transformer::None);
    assert!(!r[0].open_low && r[0].open_high);
    let (r, _) = usable_ranges(&sweep(7.0, 0.01, 9, dip(7.04, 1.0)), Transformer::None);
    assert!(r[0].open_low && r[0].open_high && r[0].points == 9);
}

/// Two dips, one of them so narrow that no swept point is in it.
#[test]
fn every_dip_is_found_and_one_between_two_points_is_suspected() {
    let two = |f: f64| {
        if f < 7.245 {
            (50.0, 400.0 * (f - 7.1))
        } else if f < 7.255 {
            (1000.0, 0.0)
        } else {
            (50.0, 400.0 * (f - 7.4))
        }
    };
    let (r, hidden) = usable_ranges(&sweep(7.0, 0.01, 51, two), Transformer::None);
    assert_eq!(r.len(), 2, "{r:?}");
    assert!(r[0].high < 7.2 && r[1].low > 7.3);
    assert!(hidden.is_empty());

    // 3 kHz wide at 7.1025 MHz, on a 5 kHz grid.
    let pts = sweep(7.0, 0.005, 61, dip(7.1025, X_AT_2 / 0.0015));
    let (r, hidden) = usable_ranges(&pts, Transformer::None);
    assert!(r.is_empty());
    assert_eq!(hidden.len(), 1);
    assert!((hidden[0].0 - 7.1).abs() < 1e-9 && (hidden[0].1 - 7.105).abs() < 1e-9);
    // A line that passes the circle by is no dip.
    let (r, hidden) = usable_ranges(
        &[point(7.0, 110.0, -100.0), point(7.1, 110.0, 100.0)],
        Transformer::None,
    );
    assert!(r.is_empty() && hidden.is_empty());
}

#[test]
fn impedances_that_are_no_numbers_or_have_no_swr_break_nothing() {
    let pts = [
        point(7.0, f64::NAN, 0.0),
        point(7.1, 50.0, 0.0),
        point(7.2, -20.0, 0.0),
        point(7.3, f64::NAN, f64::NAN),
    ];
    let (r, hidden) = usable_ranges(&pts, Transformer::None);
    assert_eq!((r.len(), hidden.len()), (1, 0));
    assert_eq!(r[0].low, 7.1);
    // 25 Ω is SWR 2: 25/70 of the way from 50 Ω to −20 Ω.
    assert!((r[0].high - (7.1 + 0.1 * 25.0 / 70.0)).abs() < 1e-9);
    let text = summary(&pts, Transformer::None, false).join("\n");
    assert!(
        text.contains("Lowest swept SWR: 1.00 at 7.100 MHz"),
        "{text}"
    );

    let none = [
        point(7.0, 0.0, 5.0),
        point(7.1, -5.0, 5.0),
        point(7.2, f64::NAN, 0.0),
    ];
    let lines = summary(&none, Transformer::None, false);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1], "The SWR is infinite at every swept point.");
}

// ── The summary ──────────────────────────────────────────────────────────────

#[test]
fn the_summary_says_where_and_how_wide() {
    let lines = summary(
        &sweep(7.0, 0.01, 51, dip(7.232, 200.0)),
        Transformer::None,
        false,
    );
    assert_eq!(
        lines,
        [
            "Swept 7.000 to 7.500 MHz, 51 points. SWR at 50 Ω, no cable loss.",
            // The lowest point of the sweep, not the match between two of them.
            "Lowest swept SWR: 1.01 at 7.230 MHz (antenna 50.0 - j0.4 Ω).",
            "SWR 2 or less: 7.055 to 7.409 MHz (354 kHz).",
        ]
    );
    assert!(summary(&[], Transformer::None, false).is_empty());
    assert_eq!(
        summary(&[point(7.0, 50.0, 0.0)], Transformer::None, false).len(),
        2
    );
}

#[test]
fn the_summary_says_when_a_figure_is_open_or_poor() {
    let text = |pts: &[SweepPoint], stopped| summary(pts, Transformer::None, stopped).join("\n");
    let end = "The lowest point is at the end of the sweep: the dip may lie beyond it. Try Wider.";
    let few = "Few swept points in the dip";

    let t = text(&sweep(7.0, 0.05, 9, dip(6.99, 200.0)), false);
    assert!(
        t.contains("from below 7.000 to 7.167 MHz (at least 167 kHz)"),
        "{t}"
    );
    assert!(t.contains(end) && t.contains(few), "{t}");
    let t = text(&sweep(7.0, 0.01, 41, dip(7.42, 200.0)), true);
    assert!(t.contains("to above 7.400 MHz (at least"), "{t}");
    assert!(t.contains("41 points; the sweep stopped there."), "{t}");
    assert!(t.contains(end) && !t.contains(few), "{t}");

    // SWR 5 and more at the end: the antenna does not fit, widening will not help.
    let t = text(&sweep(7.0, 0.01, 41, |f| (400.0, 100.0 * f)), false);
    assert!(
        t.contains("No swept point has SWR 2 or less.") && !t.contains(end),
        "{t}"
    );

    // An antenna far from resonance: no five-digit SWR with two decimals.
    let t = text(&sweep(5.25, 0.05, 5, |_| (8.2, -3276.3)), false);
    assert!(t.contains("Lowest swept SWR: over 100 at"), "{t}");

    // 4 points in the dip are few, 5 are not.
    let half = |n: f64| X_AT_2 / (0.01 * n / 2.0);
    let t = text(&sweep(7.0, 0.01, 41, dip(7.205, half(4.0))), false);
    assert!(t.contains(few), "{t}");
    let t = text(&sweep(7.0, 0.01, 41, dip(7.2, half(5.0))), false);
    assert!(!t.contains(few), "{t}");

    let t = text(&sweep(7.0, 0.005, 61, dip(7.1025, X_AT_2 / 0.0015)), false);
    assert!(t.contains("No swept point has SWR 2 or less."), "{t}");
    assert!(
        t.contains("A dip may lie between 7.100 and 7.105 MHz: use a smaller step."),
        "{t}"
    );

    // Six dips: four are named, two counted.
    let t = text(
        &sweep(0.25, 0.01, 600, |f| (50.0, 400.0 * (f - f.floor() - 0.5))),
        false,
    );
    assert_eq!(t.matches(" kHz)").count(), 4, "{t}");
    assert!(t.contains("and 2 more."), "{t}");

    // A narrow range keeps a decimal.
    let t = text(&sweep(7.0, 0.0005, 41, dip(7.01, X_AT_2 / 0.0026)), false);
    assert!(t.contains("(5.2 kHz)"), "{t}");
}

#[test]
fn the_summary_names_the_feed_when_there_are_several() {
    let feed = FeedRow {
        tag: 1,
        seg: 6,
        z_re: 50.0,
        z_im: 0.0,
    };
    let mut p = point(7.0, 50.0, 0.0);
    p.feeds = vec![feed, feed];
    assert!(summary(&[p], Transformer::None, false)[0].contains("1 point, feed 1 of 2."));
}

#[test]
fn a_summary_waits_for_the_end_of_the_sweep_and_survives_a_failure() {
    let mut state = AppState::default();
    state.apply(&Message::DeckPathChanged("a.nec".into()));
    assert!(state.sweep_summary().is_empty() && state.sweep_cursor_text().is_empty());
    state.apply(&Message::RunSweep);
    let run = state.current_sweep_run().expect("armed");
    for p in sweep(7.0, 0.01, 9, dip(7.04, 200.0)) {
        state.apply(&Message::SweepPointComputed(run, p));
        assert!(state.sweep_summary().is_empty(), "points still arrive");
    }
    state.apply(&Message::SweepComplete(run, Err("singular".into())));
    assert!(state.sweep_summary()[0].contains("the sweep stopped there"));
    state.sweep_phase = SweepPhase::Done(state.sweep_points().to_vec());
    assert!(!state.sweep_summary()[0].contains("stopped"));
}

// ── Bands and Wider ──────────────────────────────────────────────────────────

/// A band fills the fields and nothing else: the sweep on screen stays, and its
/// summary goes on naming the range it was made for.
#[test]
fn a_band_button_fills_the_fields_and_starts_nothing() {
    for b in BANDS {
        let mut state = done(sweep(7.0, 0.01, 9, dip(7.04, 200.0)));
        state.apply(&Message::SweepBandSelected(b));
        assert_eq!(
            state.sweep_params(),
            Ok((b.start, b.end, b.step)),
            "{}",
            b.label
        );
        assert!(matches!(state.sweep_phase, SweepPhase::Done(_)));
        assert!(state.sweep_summary()[0].starts_with("Swept 7.000 to 7.080 MHz"));
    }
}

#[test]
fn wider_rewrites_the_fields_and_is_off_without_a_range() {
    let mut state = AppState::default();
    state.apply(&Message::SweepBandSelected(BANDS[5]));
    state.apply(&Message::SweepWider);
    let fields = |s: &AppState| {
        [
            s.sweep_start.clone(),
            s.sweep_end.clone(),
            s.sweep_step.clone(),
        ]
    };
    assert_eq!(fields(&state), ["13.825", "14.525", "0.01"]);

    for (start, end) in [("x", "14.35"), ("14.2", "14.2")] {
        state.apply(&Message::SweepStartChanged(start.into()));
        state.apply(&Message::SweepEndChanged(end.into()));
        assert_eq!(state.wider_sweep(), None);
        let before = fields(&state);
        state.apply(&Message::SweepWider);
        assert_eq!(fields(&state), before);
    }
}

// ── Session ──────────────────────────────────────────────────────────────────

#[test]
fn the_new_choices_are_saved_and_a_strange_label_opens_as_none() {
    for m in [
        Message::SweepBandSelected(BANDS[0]),
        Message::SweepWider,
        Message::SweepTransformerSelected(Transformer::To9),
    ] {
        assert!(persists_to_session(&m), "{m:?}");
    }
    let mut state = AppState::default();
    state.apply(&Message::SweepTransformerSelected(Transformer::To9));
    Session::from_toml("sweep_transformer = \"5:1\"\n")
        .expect("parse")
        .apply_to(&mut state);
    assert_eq!(state.sweep_transformer, Transformer::None);
}

/// A new antenna keeps the transformer, as it keeps the solver and the range.
#[test]
fn a_new_antenna_keeps_the_transformer() {
    let mut state = AppState::default();
    state.apply(&Message::SweepTransformerSelected(Transformer::To9));
    state.apply(&Message::NewDeck);
    assert_eq!(state.sweep_transformer, Transformer::To9);
}

// ── A real antenna, and the window ───────────────────────────────────────────

/// A half-wave wire for 20 m fed at its end against 1 m of counterpoise: no use on
/// 50 Ω, a match through 49:1, on both solvers.
#[test]
fn an_end_fed_half_wave_is_matched_through_49_to_1() {
    const DECK: &str = "CE\nGW 1 41 0 0 10 10.15 0 10 .0008\nGW 2 5 0 0 10 -1 0 10 .0008\n\
        GE 0\nEX 0 1 1 0 1 0\nFR 0 1 0 0 14.1 0\nEN\n";
    for solver in [SolverKind::Hallen, SolverKind::Mpie] {
        let pts = sweep_deck_str(DECK, 14.0, 14.35, 0.05, solver).expect("sweep");
        let best = |t| {
            pts.iter()
                .map(|p| swr_at_radio(p.z_re, p.z_im, t))
                .fold(f64::INFINITY, f64::min)
        };
        assert!(best(Transformer::None) > 40.0, "{solver}");
        assert!(best(Transformer::To49) < 1.2, "{solver}");
    }
}

/// What the headless tests cannot see: the window draws and words the sweep with
/// the functions tested above, and builds one button a band from the table.
#[test]
fn the_window_uses_the_tested_functions() {
    let main = include_str!("../src/main.rs");
    let chart = include_str!("../src/sweep_plot.rs");
    for (name, src) in [("main.rs", main), ("sweep_plot.rs", chart)] {
        assert!(!src.contains("swr("), "{name} computes an SWR of its own");
    }
    for needed in [
        "plotted_value(self.metric, p, self.transformer)",
        "chart_title(self.metric, self.transformer)",
    ] {
        assert!(chart.contains(needed), "{needed}");
    }
    for needed in [
        "transformer: self.state.sweep_transformer,",
        "text(self.state.sweep_cursor_text())",
        ".sweep_summary()",
        "BANDS.map(|b|",
        "text(b.label)",
        "Message::SweepBandSelected(b)",
        "self.state.wider_sweep().map(|_| Message::SweepWider)",
        "Message::SweepTransformerSelected,",
    ] {
        assert!(main.contains(needed), "{needed}");
    }
}
