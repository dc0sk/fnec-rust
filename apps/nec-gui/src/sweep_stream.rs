// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! The streaming sweep task, extracted so its messages can be tested.
//!
//! This body lived inline in `FnecGui::update`, where nothing could reach it:
//! deleting any of its `send` calls left the whole suite green, so the caveats
//! #395 and #400 added were carried by review alone (FND-034). It captures no
//! `self` — only the deck text, the sweep bounds and the output sink — so lifting
//! it out costs nothing and makes every message it emits assertable.

use iced::futures::{Sink, SinkExt};

use crate::app_state::Message;
use crate::solve::SweepJob;

/// Run a sweep, emitting messages as it goes.
///
/// The order is the contract, and each part of it was a bug once:
///
/// 1. `DeckWarnings` with the deck-caveat strip for THIS run, **before** the first
///    point, so a long sweep does not withhold "the antenna is too low" until it
///    ends (FND-042). The strip is the job's: the deck's caveats at the
///    frequencies the sweep solves, not the deck's `FR` (FND-344). It is sent from
///    here, not spawned beside the stream, so the wiring is asserted by this
///    module's tests and cannot be undone in the binary unseen. A sweep refused at
///    `prepare` sends an EMPTY strip: a refused run has no numbers to qualify, and
///    the previous run's strip must not outlive it.
/// 2. `SweepPointComputed` per frequency, so the chart fills in live.
/// 3. `SweepCaveats` with the negative-resistance aggregate — on **both** the
///    success and the mid-sweep-failure path. The failure path used to return
///    without it, so points already on screen were never qualified (FND-014).
/// 4. `SweepStreamDone`, or `SweepComplete(Err)` if the sweep failed.
#[allow(clippy::too_many_arguments)] // the run ids and the sweep's bounds are one call's inputs
pub async fn run_sweep_stream(
    // The deck-caveat refresh this sweep carries, when the action armed one
    // (`refreshes_deck_warnings`; `RunSweep` always does).
    warn: Option<crate::app_state::RunId>,
    // The run this stream reports under. Threaded through the signature rather
    // than stamped by the caller on receipt, so the unit tests here — which
    // collect every emitted message — can assert that EVERY message carries it.
    // The many-message leg is then lib-tested rather than review-carried.
    run: crate::app_state::RunId,
    deck_text: String,
    start_mhz: f64,
    end_mhz: f64,
    step_mhz: f64,
    solver: crate::solve::SolverKind,
    // Every send result is discarded, so no bound on the error type is needed;
    // requiring one would document a constraint this function does not have.
    output: &mut (impl Sink<Message> + Unpin),
) {
    let job = match SweepJob::prepare(&deck_text, start_mhz, end_mhz, step_mhz, solver) {
        Ok(job) => job,
        Err(e) => {
            if let Some(w) = warn {
                let _ = output.send(Message::DeckWarnings(w, Vec::new())).await;
            }
            let _ = output.send(Message::SweepComplete(run, Err(e))).await;
            return;
        }
    };
    run_prepared_sweep_stream(warn, run, &job, output).await;
}

/// [`run_sweep_stream`] on a job already prepared — the half its tests can hand
/// a job with its own caveat threshold ([`SweepJob::with_caveat_threshold`]).
pub(crate) async fn run_prepared_sweep_stream(
    warn: Option<crate::app_state::RunId>,
    run: crate::app_state::RunId,
    job: &SweepJob,
    output: &mut (impl Sink<Message> + Unpin),
) {
    if let Some(w) = warn {
        let _ = output
            .send(Message::DeckWarnings(w, job.deck_warnings().to_vec()))
            .await;
    }

    // Accumulated here because the job holds the geometry and the UI thread does
    // not, so the aggregate has to be computed on this side.
    let mut seen = Vec::new();
    // The worst Hallén residual of the run, for the one FND-302 line.
    let mut worst_rel: Option<f64> = None;
    for &f in job.freqs_mhz() {
        match job.solve_at_with_residual(f) {
            Ok((pt, rel)) => {
                worst_rel = nec_solver::validate::worst_residual(worst_rel, rel);
                seen.push(pt.clone());
                let _ = output.send(Message::SweepPointComputed(run, pt)).await;
            }
            Err(e) => {
                // `Failed(e, kept)` preserves the streamed points, so this
                // caveat sits alongside them rather than alone (FND-033). The
                // comment here claimed the opposite long after that changed, and
                // the table still behaved as though it were true — it matched the
                // phase separately and omitted the `Failed` arm, so the points
                // reached the chart and not the list (FND-099). Both views derive
                // from `sweep_points()` now.
                let _ = output
                    .send(Message::SweepCaveats(
                        run,
                        job.run_caveats(&seen, worst_rel),
                    ))
                    .await;
                let _ = output.send(Message::SweepComplete(run, Err(e))).await;
                return;
            }
        }
    }

    let _ = output
        .send(Message::SweepCaveats(
            run,
            job.run_caveats(&seen, worst_rel),
        ))
        .await;
    let _ = output.send(Message::SweepStreamDone(run)).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::channel::mpsc;
    use iced::futures::StreamExt;

    /// Drive the stream to completion and collect everything it sent.
    ///
    /// The run id comes from a real `AppState` rather than a literal: `RunId`'s
    /// field is private, so this harness cannot fabricate one — which is what
    /// makes `every_message_carries_the_run_id` below an honest assertion.
    fn run_with_ids(
        deck: &str,
        start: f64,
        end: f64,
        step: f64,
    ) -> (
        crate::app_state::RunId,
        crate::app_state::RunId,
        Vec<Message>,
    ) {
        let mut state = crate::app_state::AppState::default();
        state.apply(&Message::RunSweep);
        let id = state
            .current_sweep_run()
            .expect("RunSweep arms the sweep pipeline");
        // `RunSweep` arms the caveat refresh too, as the binary reads it back.
        let warn = state
            .current_deck_warnings_run()
            .expect("RunSweep arms a deck-caveat refresh");
        let (mut tx, rx) = mpsc::channel::<Message>(256);
        let deck = deck.to_string();
        let msgs = iced::futures::executor::block_on(async move {
            run_sweep_stream(
                Some(warn),
                id,
                deck,
                start,
                end,
                step,
                crate::solve::SolverKind::Hallen,
                &mut tx,
            )
            .await;
            drop(tx);
            rx.collect::<Vec<_>>().await
        });
        (id, warn, msgs)
    }

    fn run_with_id(
        deck: &str,
        start: f64,
        end: f64,
        step: f64,
    ) -> (crate::app_state::RunId, Vec<Message>) {
        let (id, _, msgs) = run_with_ids(deck, start, end, step);
        (id, msgs)
    }

    fn run(deck: &str, start: f64, end: f64, step: f64) -> Vec<Message> {
        run_with_id(deck, start, end, step).1
    }

    /// FND-115: the streaming leg is the one that delivers MANY messages, so a
    /// stamp missing from any single send would let that message be accepted by
    /// whatever run happened to be current. Asserted here, over every message the
    /// stream emits, rather than left to review of the send sites.
    #[test]
    fn every_message_carries_the_run_id() {
        let (id, warn, msgs) = run_with_ids(CLEAN, 14.0, 14.2, 0.1);
        assert!(!msgs.is_empty(), "the stream must emit something");
        for m in &msgs {
            // The strip rides the refresh run the action armed, not the sweep's.
            if let Message::DeckWarnings(w, _) = m {
                assert_eq!(*w, warn, "the strip must carry the refresh's run id");
                continue;
            }
            let carried = match m {
                Message::SweepCaveats(r, _)
                | Message::SweepPointComputed(r, _)
                | Message::SweepComplete(r, _)
                | Message::SweepStreamDone(r) => *r,
                other => panic!("unexpected message from the sweep stream: {other:?}"),
            };
            assert_eq!(carried, id, "every emitted message must carry the run id");
        }
    }

    /// The deck-caveat strips the stream sent, in order.
    fn strips(msgs: &[Message]) -> Vec<&Vec<String>> {
        msgs.iter()
            .filter_map(|m| match m {
                Message::DeckWarnings(_, w) => Some(w),
                _ => None,
            })
            .collect()
    }

    fn caveats(msgs: &[Message]) -> Vec<&Vec<String>> {
        msgs.iter()
            .filter_map(|m| match m {
                Message::SweepCaveats(_, c) => Some(c),
                _ => None,
            })
            .collect()
    }

    // 0.634 m over GN 2: 0.030 lambda at 14.2 MHz, well below the 0.1 lambda
    // threshold, so every point of this sweep earns the low-ground caveat.
    const LOW_DIPOLE: &str = "CM low over ground\nCE\nGW 1 21 -5.282 0 0.634 5.282 0 0.634 0.001\nGE 1\nGN 2 0 0 0 13 0.005\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
    const CLEAN: &str = "CM plain dipole\nCE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";

    #[test]
    fn the_deck_strip_arrives_before_the_first_point() {
        // The reason this send exists: a user watching a long sweep should not
        // learn only at the end that the antenna was too low the whole way
        // (FND-042). Ordering is the assertion — a caveat sent at the end would
        // still be "present" but would not do its job.
        let msgs = run(LOW_DIPOLE, 14.0, 14.4, 0.1);
        let first_strip = msgs
            .iter()
            .position(|m| matches!(m, Message::DeckWarnings(_, w) if !w.is_empty()))
            .expect("a strip");
        let first_point = msgs
            .iter()
            .position(|m| matches!(m, Message::SweepPointComputed(..)))
            .expect("a point");
        assert!(
            first_strip < first_point,
            "the strip must precede the first point: {msgs:?}"
        );
        assert!(
            strips(&msgs)[0]
                .iter()
                .any(|w| w.contains("above finite ground")),
            "{:?}",
            strips(&msgs)[0]
        );
        // One producer, one place on screen: the panel's aggregate does not repeat
        // the low-ground line the strip carries.
        assert!(caveats(&msgs)
            .iter()
            .all(|c| c.iter().all(|w| !w.contains("above finite ground"))));
    }

    #[test]
    fn a_completed_sweep_ends_with_stream_done() {
        let msgs = run(CLEAN, 14.0, 14.4, 0.1);
        assert!(
            matches!(msgs.last(), Some(Message::SweepStreamDone(_))),
            "{msgs:?}"
        );
        assert_eq!(
            msgs.iter()
                .filter(|m| matches!(m, Message::SweepPointComputed(..)))
                .count(),
            5
        );
        // A clean deck still sends the strip and the aggregate, both empty — the
        // receiver appends the aggregate, so an empty send is the honest "nothing
        // to add", and the strip replaces what the last run left.
        assert_eq!(strips(&msgs).len(), 1);
        assert!(strips(&msgs)[0].is_empty());
        assert_eq!(caveats(&msgs).len(), 1);
        assert!(caveats(&msgs).iter().all(|c| c.is_empty()));
    }

    #[test]
    fn the_final_caveat_carries_the_negative_resistance_aggregate() {
        // Every other fixture here produces an EMPTY aggregate — the clean deck
        // trivially, the failing deck because it dies on point zero — so none of
        // them observes what the aggregate sends actually contain. Presence and
        // position were pinned; content and wiring were not, and replacing both
        // aggregate sends with the *geometry* producer passed the entire suite.
        //
        // A U whose middle run is one segment sweeps negative at every point: Hallén
        // models neither bend (FND-162). It was a Y with a one-segment arm until
        // FND-251 refused that.
        const BENT_NEGATIVE_R: &str = "CM U whose middle run is one segment: Hallén leaves its bends unmodelled (FND-162)\nCE\nGW 1 10 0 0 3.52 0 0 0 .00704\nGW 2 1 0 0 0 0.704 0 0 .00704\nGW 3 10 0.704 0 0 0.704 0 3.52 .00704\nGE 0\nEX 0 1 5 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
        let msgs = run(BENT_NEGATIVE_R, 13.8, 14.6, 0.2);
        assert!(
            matches!(msgs.last(), Some(Message::SweepStreamDone(_))),
            "{msgs:?}"
        );
        let sent = caveats(&msgs);
        assert_eq!(sent.len(), 1, "{msgs:?}");
        assert!(
            sent[0]
                .iter()
                .any(|w| w.contains("negative feedpoint resistance")),
            "the final caveat must be the negative-resistance aggregate, not the \
             deck strip: {:?}",
            sent[0]
        );
    }

    #[test]
    fn a_deck_that_cannot_be_prepared_reports_the_failure_and_nothing_else() {
        // `prepare` rejects the geometry the CLI rejects, so this is the path a
        // crossing-wires deck takes.
        let msgs = run(CLEAN, 14.4, 14.0, 0.1); // start >= end
                                                // The failure, and an EMPTY strip: a refused run has no numbers to
                                                // qualify, and the last run's strip must not outlive it.
        assert_eq!(msgs.len(), 2, "{msgs:?}");
        assert!(matches!(&msgs[0], Message::DeckWarnings(_, w) if w.is_empty()));
        assert!(matches!(msgs[1], Message::SweepComplete(_, Err(_))));
    }

    #[test]
    fn a_sweep_with_no_solvable_points_still_reports_its_caveats() {
        // The mid-sweep failure path used to `return` without sending the
        // aggregate, so points already on screen were never qualified (FND-014).
        // A deck whose geometry prepares but whose solve fails exercises it.
        //
        // That fixture used to be a deck with no `EX` card at all. Such a deck is
        // now refused by `pre_solve_error` inside `prepare`, so it never reaches
        // the loop this test exists to pin: the stream emits one
        // `SweepComplete(Err)` and no `SweepCaveats` at all, and the `assert_eq!`
        // below fails. The fixture was replaced because the test broke loudly,
        // not to head off a silent pass. A plane-wave receive deck is the honest
        // replacement, and a better one: it is a real class rather than a
        // degenerate one, and it still exercises the failure path this pins —
        // it prepares, then fails per point at the pricing step. It prepares (geometry builds, the excitation vector
        // builds, nothing refuses it) and then fails per point at the pricing
        // step, because a receive deck has no driven port to price.
        const RECEIVE_ONLY: &str = "CM incident plane wave, no driven port\nCE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 1 1 11 0 90.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let msgs = run(RECEIVE_ONLY, 14.0, 14.2, 0.1);
        assert!(
            matches!(msgs.last(), Some(Message::SweepComplete(_, Err(_)))),
            "{msgs:?}"
        );
        // Exactly one `SweepCaveats`: the failure path's aggregate, the only one
        // there is now that the deck strip travels as `DeckWarnings`. Deleting that
        // send leaves none.
        assert_eq!(
            caveats(&msgs).len(),
            1,
            "the failure path must send its aggregate: {msgs:?}"
        );
        // Residual, recorded rather than papered over: this pins the failure-path
        // aggregate's *presence*, not its content. The deck dies on point zero, so
        // `seen` is empty and the aggregate is legitimately empty — replacing it
        // with `Vec::new()` still passes. Constructing a non-empty one would need a
        // frequency-dependent failure inside `solve_at`, and no such mode exists:
        // its errors come from the excitation, a singular matrix, or a missing
        // feedpoint, none of which appear partway through a sweep. The completion
        // path's aggregate IS content-pinned, by the test below.
        assert!(
            !msgs
                .iter()
                .any(|m| matches!(m, Message::SweepStreamDone(_))),
            "a failed sweep must not report completion: {msgs:?}"
        );
    }

    /// FND-302 positive control through the real stream: at a threshold of
    /// 1e-30 every judged point is above it, and the run sends the caveat exactly
    /// once, in the final aggregate. Deleting the `worst_rel` fold or the
    /// `run_caveats` chain turns this red.
    #[test]
    fn the_residual_caveat_fires_once_per_sweep_when_the_threshold_is_crossed() {
        let mut state = crate::app_state::AppState::default();
        state.apply(&Message::RunSweep);
        let id = state.current_sweep_run().expect("run id");
        let job = SweepJob::prepare(CLEAN, 14.0, 14.4, 0.1, crate::solve::SolverKind::Hallen)
            .expect("prepares")
            .with_caveat_threshold(1e-30);
        let (mut tx, rx) = mpsc::channel::<Message>(256);
        let msgs = iced::futures::executor::block_on(async move {
            run_prepared_sweep_stream(None, id, &job, &mut tx).await;
            drop(tx);
            rx.collect::<Vec<_>>().await
        });
        let fired: usize = caveats(&msgs)
            .iter()
            .map(|c| c.iter().filter(|w| w.contains("FND-302")).count())
            .sum();
        assert_eq!(fired, 1, "{msgs:?}");
        // The default threshold on the same deck: silent.
        assert!(caveats(&run(CLEAN, 14.0, 14.4, 0.1))
            .iter()
            .all(|c| c.iter().all(|w| !w.contains("FND-302"))));
    }
}
