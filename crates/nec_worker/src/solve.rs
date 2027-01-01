// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Minimal Hallén solve path used by the distributed worker.
//!
//! Two `basis` values are supported: `"hallen-linear"`, the linear Hallén basis and a
//! task's default, and `"hallen"`, the pulse one (FND-504).  Others return
//! [`SolveError::UnsupportedConfig`].  This is sufficient for PH6-CHK-006;
//! additional bases are added in subsequent milestones.

#[cfg(test)]
mod tests {
    use super::*;

    const DIPOLE: &str = include_str!("../../../corpus/dipole-freesp-51seg.nec");
    const DIPOLE_EX5: &str = include_str!("../../../corpus/dipole-ex5-freesp-51seg.nec");
    const DIPOLE_EX4: &str = include_str!("../../../corpus/dipole-ex4-freesp-51seg.nec");
    const DIPOLE_EX1: &str = include_str!("../../../corpus/dipole-ex1-freesp-51seg.nec");

    /// The corpus-pinned feedpoint impedance of `case`, read from the one file the
    /// CLI's corpus gate reads, so a re-pin moves every frontend's check at once.
    /// The worker's copies of it had already drifted (78.834 against the corpus's
    /// 78.825) before FND-227 moved both.
    fn corpus_z(case: &str) -> (f64, f64) {
        let refs: serde_json::Value =
            serde_json::from_str(include_str!("../../../corpus/reference-results.json"))
                .expect("reference-results.json parses");
        let z = &refs["cases"][case]["feedpoint_impedance"];
        (
            z["real_ohm"].as_f64().expect("real_ohm"),
            z["imag_ohm"].as_f64().expect("imag_ohm"),
        )
    }

    /// FND-021: an `EX` naming a segment the geometry does not contain is a
    /// semantic error, not a syntax one. It crossed the wire as `parse_error`,
    /// sending the reader to hunt for a typo in a deck that parsed cleanly.
    #[test]
    fn a_bad_ex_reference_is_not_reported_as_a_parse_error() {
        let deck = "CM EX names a segment the wire does not have\nCE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 0 1 99 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let err = solve_deck_at_frequency(deck, 14.2e6, "hallen").unwrap_err();
        match &err {
            SolveError::UnsupportedConfig(m) => {
                assert!(m.contains("segment"), "{m}");
            }
            other => panic!("expected UnsupportedConfig, got {other:?}"),
        }
        assert!(
            !err.to_string().starts_with("parse error"),
            "the deck parsed; blaming its syntax misdirects: {err}"
        );
    }

    /// The negative control: a deck that genuinely does not parse must still be a
    /// parse error, or the fix above would have traded one mislabel for another.
    ///
    /// The obvious fixture does not work. Free text — "this is not a NEC deck" —
    /// parses cleanly and fails later as `GeometryError("deck contains no GW
    /// cards")`, which `solve_rejects_garbage_input` already pins. A real parse
    /// failure needs a card the parser recognises carrying a field it cannot read.
    #[test]
    fn genuinely_unparseable_input_is_still_a_parse_error() {
        let deck = "CE\nGW 1 abc 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEN\n";
        let err = solve_deck_at_frequency(deck, 14.2e6, "hallen").unwrap_err();
        assert!(
            matches!(err, SolveError::ParseError(_)),
            "expected ParseError, got {err:?}"
        );
        assert!(err.to_string().starts_with("parse error"), "{err}");
    }

    /// FND-026: the worker built these warnings and threw them away, so a
    /// distributed run was the one frontend that silently ignored a malformed
    /// card. Unlike the result-shape checks the controller does for itself, these
    /// have to travel on the wire — the controller never parses the deck's stamps,
    /// so if the worker drops them nobody ever learns the card was skipped.
    #[test]
    fn a_malformed_card_the_worker_skips_is_reported_not_swallowed() {
        // A card note that accompanies a successful solve: segment 0 read as the
        // tag's centre. (This used a malformed NT, then an unsupported LD; both are
        // refused now rather than skipped, FND-123 and FND-161.)
        let deck = "CM NT given by segment 0\nCE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nNT 1 0 1 0 0.001 0 0 0 0 0\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let r = solve_deck_at_frequency(deck, 14.2e6, "hallen").expect("deck still solves");
        assert!(
            r.warnings
                .iter()
                .any(|w| w.contains("interpreting segment 0 as center segment 26")),
            "the skipped card must be reported: {:?}",
            r.warnings
        );
    }

    /// FND-041: the worker parsed the deck, produced caveats, and dropped them on
    /// the next line (`let deck = parse_result.deck;`). Masked for the CLI, which
    /// parses the identical bytes locally and prints its own — so the loss was
    /// invisible for exactly one caller and total for every other, including
    /// anything driving the public `run_worker_stdio`.
    #[test]
    fn a_parse_caveat_reaches_the_caller_instead_of_being_dropped() {
        // A card that cannot change the antenna is a *warning*, not an error: the
        // deck still solves, and the user still needs to know a line was ignored.
        let deck = "CM ignored card\nCE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\n\
                    PQ 0\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let r = solve_deck_at_frequency(deck, 14.2e6, "hallen").expect("deck still solves");
        assert!(
            r.warnings.iter().any(|w| w.contains("PQ ignored")),
            "the ignored card must reach the caller: {:?}",
            r.warnings
        );
    }

    /// FND-236: an unknown card is refused on the worker as on the CLI — it used
    /// to be skipped with a warning and the deck solved as a different antenna.
    #[test]
    fn an_unknown_card_is_a_parse_error_on_the_worker() {
        let deck = "GW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\n\
                    ZZ 1 2 3\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let err = solve_deck_at_frequency(deck, 14.2e6, "hallen")
            .expect_err("an unknown card is refused");
        assert!(format!("{err:?}").contains("ZZ"), "{err:?}");
    }

    #[test]
    fn a_clean_deck_reports_no_warnings() {
        let r = solve_deck_at_frequency(DIPOLE, 14.2e6, "hallen").expect("solve");
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    }

    /// FND-031: the worker drove a type-5 card as a delta gap through
    /// `build_hallen_rhs`, solved it, and then refused to read the answer —
    /// "no EX type-0 card found in deck" for a deck the CLI and `fnec_py` both
    /// solve to the corpus value (74.243 + j13.900 before FND-156). The distributed path rejected a deck the
    /// other three frontends handle.
    #[test]
    fn a_type_5_voltage_source_is_a_feedpoint_here_as_it_is_everywhere_else() {
        let r = solve_deck_at_frequency(DIPOLE_EX5, 14.2e6, "hallen-linear")
            .expect("EX 5 is a voltage source fnec models as a delta gap");
        // The corpus reference for this deck, which the CLI already matches.
        let (re, im) = corpus_z("dipole-ex5-freesp-51seg");
        assert!(
            (r.impedance_re - re).abs() < 0.1,
            "R = {} Ω against {re}",
            r.impedance_re
        );
        assert!(
            (r.impedance_im - im).abs() < 0.1,
            "X = {} Ω against {im}",
            r.impedance_im
        );
        // FND-339: and the worker carries the deck's "solved as EX 0" caveat, as it
        // carries every parse warning (FND-041), so a distributed run says it too.
        assert!(
            r.warnings
                .iter()
                .any(|w| w.contains("EX 5 is solved as an EX 0")),
            "{:?}",
            r.warnings
        );
    }

    /// FND-051: the worker was the last frontend refusing a current-source deck,
    /// while the CLI, the GUI and `fnec_py` all priced one. That was a scope
    /// choice, not a technical one — the machinery has been in `nec_solver` since
    /// #412, and `FeedpointResult` already carried impedance and current, so the
    /// wire format never needed the port voltage.
    ///
    /// The assertion is the CLI's corpus-pinned value, so the four frontends
    /// cannot drift apart.
    /// The GPU-resident path solves a delta-gap right-hand side from raw segment
    /// inputs, so it cannot serve a current source at all — it must stay on the
    /// CPU rather than being answered with the wrong physics.
    #[test]
    fn a_current_source_deck_never_takes_the_gpu_resident_path() {
        let r = solve_deck_at_frequency_with_exec(DIPOLE_EX4, 14.2e6, "hallen", "gpu")
            .expect("still solved");
        assert_eq!(
            r.exec_used, "cpu",
            "a current source must not go to the GPU"
        );
        // ...and the answer is the one the CPU path gives in the pulse basis, the only
        // one the resident path solves (79.33 ohm; the corpus pins the linear basis's).
        let re = solve_deck_at_frequency(DIPOLE_EX4, 14.2e6, "hallen")
            .expect("the CPU path solves")
            .impedance_re;
        assert!((re - 79.331456).abs() < 0.05, "{re}");
        assert!(
            (r.impedance_re - re).abs() < 0.05,
            "{} against {re}",
            r.impedance_re
        );
    }

    #[test]
    fn a_current_source_deck_is_priced_and_agrees_with_the_cli() {
        let r = solve_deck_at_frequency(DIPOLE_EX4, 14.2e6, "hallen-linear")
            .expect("the worker prices a current source now");
        let (re, im) = corpus_z("dipole-ex4-freesp-51seg");
        assert!(
            (r.impedance_re - re).abs() < 0.05 && (r.impedance_im - im).abs() < 0.05,
            "worker gave {} + j{}, the corpus pins {re} + j{im}",
            r.impedance_re,
            r.impedance_im
        );
        // The reported current is the impressed one, which is what was asked for.
        assert!((r.current_mag - 1.0).abs() < 1e-9, "{}", r.current_mag);
    }

    /// A plane wave has no feedpoint at all: its tag/segment fields carry
    /// NTHETA/NPHI. It must not be read as one, and the refusal must say where a
    /// receive deck CAN be solved (FND-108).
    #[test]
    fn a_plane_wave_deck_is_refused_as_a_receive_deck_with_a_route() {
        let err = solve_deck_at_frequency(DIPOLE_EX1, 14.2e6, "hallen").unwrap_err();
        // Pinned to the message, not only the variant: FND-035's spurious
        // source-risk rejection is also an `UnsupportedConfig`, raised by the
        // same `pre_solve_error` earlier, and must not keep this green.
        let SolveError::UnsupportedConfig(m) = &err else {
            panic!("{err:?}")
        };
        assert!(m.contains("receiving antenna has no feedpoint"), "{m}");
        assert!(m.contains("solve_currents_deck_str"), "{m}");
    }

    #[test]
    fn solve_dipole_at_resonance() {
        let result = solve_deck_at_frequency(DIPOLE, 14.175e6, "hallen").unwrap();
        // Free-space half-wave dipole at resonance: ~73 + j13 Ω
        assert!(
            result.impedance_re > 50.0 && result.impedance_re < 100.0,
            "R = {} Ω",
            result.impedance_re
        );
        assert!(
            result.impedance_im > -20.0 && result.impedance_im < 50.0,
            "X = {} Ω",
            result.impedance_im
        );
        assert!(result.current_mag > 0.0);
    }

    #[test]
    fn solve_rejects_unsupported_basis() {
        let err = solve_deck_at_frequency(DIPOLE, 14.0e6, "pulse").unwrap_err();
        assert!(matches!(err, SolveError::UnsupportedConfig(_)));
    }

    #[test]
    fn solve_rejects_empty_deck() {
        let err = solve_deck_at_frequency("", 14.0e6, "hallen").unwrap_err();
        assert!(
            matches!(err, SolveError::GeometryError(_)),
            "empty deck produced: {err}"
        );
    }

    #[test]
    fn solve_rejects_garbage_input() {
        // Refused at the parse since FND-236 — "NOT" is no card fnec knows — where
        // it used to be skipped and fail later as an empty geometry.
        let err = solve_deck_at_frequency("NOT A NEC DECK", 14.0e6, "hallen").unwrap_err();
        assert!(
            matches!(err, SolveError::ParseError(_)),
            "garbage input produced: {err}"
        );
    }

    /// An undriven deck is refused for the reason it is undriven, not with the
    /// generic "no driven feedpoint".
    ///
    /// This used to expect `NoFeedpoint`, which the worker reached by solving the
    /// deck (to all zeros) and then failing to find a feedpoint to price. Both
    /// this deck and a plane-wave receive deck landed on that one variant, so the
    /// wire could not tell "nothing drives this structure" from "the drive is
    /// receive-only, which this API cannot price". `pre_solve_error` now refuses
    /// the first before any matrix is filled.
    ///
    /// `UnsupportedConfig` is an existing wire variant, so no controller breaks:
    /// adding an `ErrorCode` variant would have, since older controllers fail the
    /// whole result line on an unknown one.
    #[test]
    fn solve_undriven_deck_is_refused_by_reason() {
        // Deck with geometry but no EX card.
        let deck = "CM test\nGW 0 1 0 0 0 0 0 1 0.001\nGE 0\nFR 0 1 0 0 14.175 0\nEN\n";
        let err = solve_deck_at_frequency(deck, 14.175e6, "hallen").unwrap_err();
        match &err {
            SolveError::UnsupportedConfig(m) => assert!(
                m.contains("no EX card"),
                "the refusal must name the missing drive: {m}"
            ),
            other => panic!("expected UnsupportedConfig naming the missing EX, got {other:?}"),
        }
    }

    #[test]
    fn solve_error_display() {
        let err = SolveError::SingularMatrix("det=0".into());
        assert_eq!(err.to_string(), "singular matrix: det=0");
    }

    /// FND-429: a non-finite current or impedance crosses the wire as the solve
    /// that did not converge (`SingularMatrix`, FND-117's code); a port with no
    /// current, or no port voltage, as an unsupported deck.
    #[test]
    fn a_non_finite_price_is_a_solve_that_did_not_converge() {
        use nec_solver::{FeedpointError as F, PriceError as P};
        for e in [
            P::Feedpoint(F::NonFiniteImpedance { tag: 1, seg: 26 }),
            P::Feedpoint(F::NonFiniteCurrent { tag: 1, seg: 26 }),
        ] {
            assert!(matches!(price_error(e), SolveError::SingularMatrix(_)));
        }
        for e in [
            P::Feedpoint(F::NoCurrent { tag: 1, seg: 26 }),
            P::NoPortVoltage,
        ] {
            assert!(matches!(price_error(e), SolveError::UnsupportedConfig(_)));
        }
    }

    /// FND-504: `"hallen"` is the pulse basis and says so; `"hallen-linear"`
    /// reaches the session, which solves separate conductors in the linear basis (PR 6,
    /// bent ones PR 8, several PR 9c), their loads included (PR 7), and refuses a one-segment
    /// piece too short to split by route, its sentence verbatim; any other string
    /// is refused before the deck is read.
    #[test]
    fn the_basis_string_is_parsed_and_linear_is_decided_by_route() {
        let fp = solve_deck_at_frequency(DIPOLE, 14.0e6, "hallen").expect("pulse solves");
        assert_eq!(fp.hallen_basis, "pulse");
        let lin = solve_deck_at_frequency(DIPOLE, 14.0e6, "hallen-linear").expect("linear solves");
        assert_eq!(lin.hallen_basis, "linear");
        let gap = (lin.impedance_re - fp.impedance_re).hypot(lin.impedance_im - fp.impedance_im);
        assert!(gap > 0.1, "linear is not pulse: {gap}");
        // A series load at the feed shifts Z by itself, so the worker's load path
        // reaches the linear solve.
        let ex = DIPOLE
            .lines()
            .find(|l| l.starts_with("EX "))
            .expect("DIPOLE has a source");
        let f: Vec<&str> = ex.split_whitespace().collect();
        let loaded = DIPOLE.replace(ex, &format!("LD 4 {} {} {} 50 20\n{ex}", f[2], f[3], f[3]));
        let l = solve_deck_at_frequency(&loaded, 14.0e6, "hallen-linear").expect("solves");
        let off = (l.impedance_re - lin.impedance_re - 50.0)
            .hypot(l.impedance_im - lin.impedance_im - 20.0);
        assert!(off < 1e-4, "the load shifts Z by itself: {off} Ω off");
        // Two equal wires 2 m (0.095 λ) apart, the first fed: an array solves (PR 9c), and
        // the second wire is there.
        let pair = "CE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGW 2 21 2 0 -5.282 2 0 5.282 0.001\n\
                    GE\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        let p = solve_deck_at_frequency(pair, 14.0e6, "hallen-linear").expect("an array solves");
        assert_eq!(p.hallen_basis, "linear");
        assert!((p.impedance_re - lin.impedance_re).abs() > 10.0, "{p:?}");
        // A straight piece of one segment between two bends, too short to be solved in
        // three, is refused by its route.
        let single = pair.replace(
            "GW 2 21 2 0 -5.282 2 0 5.282 0.001\n",
            crate::unsplit_runs::STUB_JOG,
        );
        match solve_deck_at_frequency(&single, 14.0e6, "hallen-linear") {
            Err(SolveError::UnsupportedConfig(m)) => assert_eq!(
                m,
                "the linear Hallén basis is not implemented for this deck's route \
                 (one-segment-section) yet (FND-504, FND-505); solve it in the pulse basis: \
                 `fnec --hallen-basis pulse`, or in Python `hallen_basis=\"pulse\"`"
            ),
            other => panic!("expected the session's refusal, got {other:?}"),
        }
        for bad in ["pulse", "linear", "sinusoidal", ""] {
            match solve_deck_at_frequency(DIPOLE, 14.0e6, bad) {
                Err(SolveError::UnsupportedConfig(m)) => assert_eq!(
                    m,
                    format!(
                        "basis '{bad}' not supported in worker; only 'hallen' and \
                         'hallen-linear' are known"
                    )
                ),
                other => panic!("{bad:?}: expected the basis refusal, got {other:?}"),
            }
        }
    }

    /// A 5 m square of 1 mm wire from `z0` up.
    fn square(z0: f64, ge: &str) -> String {
        let z1 = z0 + 5.0;
        format!(
            "CE\nGW 1 7 0 0 {z0} 5 0 {z0} 0.001\nGW 2 7 5 0 {z0} 5 0 {z1} 0.001\n\
             GW 3 7 5 0 {z1} 0 0 {z1} 0.001\nGW 4 7 0 0 {z1} 0 0 {z0} 0.001\n\
             {ge}\nEX 0 1 4 0 1 0\nFR 0 1 0 0 14 0\nEN\n"
        )
    }

    /// A solve whose system is nearly singular says so among the warnings (PR 9h): a loop at
    /// 10 Hz, which it is not at 14 MHz. It was a 4 mm bar in 0.11 mm pieces until the linear
    /// basis averaged its kernel round the wire (FND-524).
    #[test]
    fn a_nearly_singular_linear_solve_is_among_the_warnings() {
        for (freq, want) in [(10.0, 1), (14.0e6, 0)] {
            let r = solve_deck_at_frequency(&square(0.0, "GE 0"), freq, "hallen-linear")
                .expect("solves");
            let said = r.warnings.iter().filter(|w| w.contains("nearly singular"));
            assert_eq!(said.count(), want, "{freq}: {:?}", r.warnings);
        }
    }

    /// So it does over a perfect ground, 6 m up (PR 9i). The missing reference of a loop or a
    /// radius step is the controller's to say, as every caveat read from the deck is
    /// (`the_controller_labels_what_has_no_reference` in the CLI).
    #[test]
    fn a_nearly_singular_linear_solve_over_the_ground_is_among_the_warnings() {
        for (freq, want) in [(10.0, 1), (14.0e6, 0)] {
            let r = solve_deck_at_frequency(&square(6.0, "GE 0\nGN 1"), freq, "hallen-linear")
                .expect("solves");
            let said = r.warnings.iter().filter(|w| w.contains("nearly singular"));
            assert_eq!(said.count(), want, "{freq}: {:?}", r.warnings);
        }
    }

    #[test]
    fn feedpoint_result_is_deterministic() {
        let a = solve_deck_at_frequency(DIPOLE, 14.0e6, "hallen").unwrap();
        let b = solve_deck_at_frequency(DIPOLE, 14.0e6, "hallen").unwrap();
        assert!((a.impedance_re - b.impedance_re).abs() < 1e-12);
        assert!((a.impedance_im - b.impedance_im).abs() < 1e-12);
    }
}

use nec_solver::surface_wave::GroundSolver;
use nec_solver::{
    assemble_z_matrix_with_ground, build_hallen_rhs, ground_model_from_deck, HallenBasis,
};
use num_complex::Complex64;

/// Feedpoint impedance and current at the first `EX` voltage source.
#[derive(Debug, Clone)]
pub struct FeedpointResult {
    pub impedance_re: f64,
    pub impedance_im: f64,
    pub current_mag: f64,
    pub current_phase_deg: f64,
    /// Execution path actually taken: `"cpu"` | `"gpu"` (PH7-CHK-004).
    pub exec_used: String,
    /// Caveats this solve earned: the deck's own parse warnings (FND-041),
    /// followed by those raised while filling the matrix — a malformed `LD`, `TL`
    /// or `NT` card that was skipped (FND-026). The worker is the only place the
    /// matrix-fill ones exist, so dropping them is the same as never producing
    /// them; the parse ones are merely *masked* for the CLI, which parses the
    /// same bytes locally, and lost outright for every other caller.
    pub warnings: Vec<String>,
    /// The Hallén basis the solve answered in, confirmed against the one the
    /// task asked for: `"pulse"` | `"linear"` (FND-504).
    pub hallen_basis: &'static str,
    /// How the ground was solved, as the wire's `ground_solved` names it.
    pub ground_solved: &'static str,
}

// The shared floor below which the GPU-resident solve is not attempted.
use nec_accel::MIN_GPU_RESIDENT_SEGS;

/// What the worker says to a receive deck. The worker's protocol carries a
/// feedpoint impedance and nothing else, so the route is another frontend; the
/// wire format stays as it is (FND-108).
const RECEIVE_DECK_REMEDY: &str = "the distributed worker returns feedpoint impedances only; \
     solve it locally with the fnec CLI, the GUI's Currents tab, or \
     fnec_py.solve_currents_deck_str";

/// A pricing refusal as the worker reports it. A non-finite current or impedance
/// is a solve that did not converge, the code FND-117 gave it (`worker.rs`), not
/// an unsupported deck (FND-429).
fn price_error(e: nec_solver::PriceError) -> SolveError {
    match &e {
        nec_solver::PriceError::Feedpoint(f) if f.is_non_finite() => {
            SolveError::SingularMatrix(e.to_string())
        }
        _ => SolveError::UnsupportedConfig(e.to_string()),
    }
}

/// Errors from the worker solve path.
#[derive(Debug, Clone)]
pub enum SolveError {
    ParseError(String),
    GeometryError(String),
    SingularMatrix(String),
    UnsupportedConfig(String),
    /// The deck asks for more of some resource than this worker will allocate.
    ///
    /// Distinct from `UnsupportedConfig` because the remedy is different: the
    /// deck is well-formed and the geometry is supported, it is simply too big.
    /// `ErrorCode::ResourceExhausted` has been on the wire since this crate's
    /// first commit with no producer; this is what it was for (FND-125).
    ResourceExhausted(String),
}

impl std::fmt::Display for SolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SolveError::ParseError(m) => write!(f, "parse error: {m}"),
            SolveError::GeometryError(m) => write!(f, "geometry error: {m}"),
            SolveError::SingularMatrix(m) => write!(f, "singular matrix: {m}"),
            SolveError::UnsupportedConfig(m) => write!(f, "unsupported config: {m}"),
            SolveError::ResourceExhausted(m) => write!(f, "resource exhausted: {m}"),
        }
    }
}

impl std::error::Error for SolveError {}

/// Run a Hallén solve on `deck_str` at `freq_hz` and return the feedpoint result.
///
/// The `basis` parameter must be `"hallen-linear"` or `"hallen"`; any other value returns
/// [`SolveError::UnsupportedConfig`]. Always uses the CPU solve; the GPU-capable
/// variant is [`solve_deck_at_frequency_with_exec`].
pub fn solve_deck_at_frequency(
    deck_str: &str,
    freq_hz: f64,
    basis: &str,
) -> Result<FeedpointResult, SolveError> {
    solve_deck_at_frequency_with_exec(deck_str, freq_hz, basis, "cpu")
}

/// Run a Hallén solve, honouring an `exec` preference (`"cpu"` | `"gpu"`).
///
/// When `exec == "gpu"` and the deck is in the GPU-resident supported class
/// (free-space/deferred ground, no LD/TL stamps, ≥ [`MIN_GPU_RESIDENT_SEGS`]
/// segments), the worker dispatches `nec_accel::solve_hallen_gpu_resident` on the
/// merged-conductor grouping (PH7-CHK-003) and reports `exec_used = "gpu"`.
/// Otherwise — out of class, no wgpu adapter, or a declined or rejected device
/// answer — it runs the same routed f64 CPU solve as `exec = "cpu"`
/// (`exec_used = "cpu"`), so the two can differ only by the device's rounding
/// (FND-199). PH7-CHK-004.
pub fn solve_deck_at_frequency_with_exec(
    deck_str: &str,
    freq_hz: f64,
    basis: &str,
    exec: &str,
) -> Result<FeedpointResult, SolveError> {
    solve_deck_reporting_warnings(deck_str, freq_hz, basis, exec, GroundSolver::Rcm).0
}

/// The solve, plus the caveats the deck earned **whether or not it succeeded**.
///
/// A deck can be both flawed and refused — an unrecognised card *and* a bad `EX`
/// reference — and the plain `Result` shape loses the first when it reports the
/// second. On success the returned list is the same one carried in
/// [`FeedpointResult::warnings`]; on failure it is the only copy (FND-059).
pub fn solve_deck_reporting_warnings(
    deck_str: &str,
    freq_hz: f64,
    basis: &str,
    exec: &str,
    ground_solver: GroundSolver,
) -> (Result<FeedpointResult, SolveError>, Vec<String>) {
    let mut warnings = Vec::new();
    let result = solve_inner(deck_str, freq_hz, basis, exec, ground_solver, &mut warnings);
    (result, warnings)
}

/// `warnings` is an out-parameter rather than part of the return type because
/// every early exit here is a `?`, and threading a second value through eight of
/// them would mean rewriting each one to say nothing new.
fn solve_inner(
    deck_str: &str,
    freq_hz: f64,
    basis: &str,
    exec: &str,
    ground_solver: GroundSolver,
    warnings: &mut Vec<String>,
) -> Result<FeedpointResult, SolveError> {
    // `"hallen"` is the pulse basis, as it always was; `"hallen-linear"` asks for
    // the linear basis, which a worker older than FND-504 refuses here by this
    // same test. The session decides which routes it implements (FND-504).
    let Some(requested) = HallenBasis::from_worker_basis(basis) else {
        return Err(SolveError::UnsupportedConfig(format!(
            "basis '{basis}' not supported in worker; only 'hallen' and 'hallen-linear' are known"
        )));
    };

    // The pulse basis has the surface wave only as a correction of the finished impedance,
    // which the worker does not make: refused, where the local solve would correct.
    if ground_solver == GroundSolver::Sommerfeld && requested == HallenBasis::Pulse {
        return Err(SolveError::UnsupportedConfig(
            "solver_config.ground_model = 'sommerfeld' needs basis 'hallen-linear' (FND-526)"
                .to_string(),
        ));
    }

    // 1. Parse
    let parse_result =
        nec_parser::parse(deck_str).map_err(|e| SolveError::ParseError(e.to_string()))?;
    let deck = parse_result.deck;
    // The parse caveats travel with the result. Discarding them here was the same
    // as never producing them for anything driving `run_worker_stdio`, which is
    // public API: the CLI happens to parse the identical bytes locally and print
    // its own, so the loss was masked for exactly one of the callers (FND-041).
    warnings.extend(parse_result.warnings.iter().map(ToString::to_string));

    // 2. Build geometry
    let kind = nec_solver::validate::SolverKind::Hallen;
    let segs = nec_solver::geometry_for(&deck, kind, requested, &[]).map_err(|e| match e {
        // Well-formed deck, supported geometry, simply too big — a different
        // remedy from "this config is not supported", so a different code.
        nec_solver::GeometryError::SegmentBudgetExceeded { .. }
        | nec_solver::GeometryError::RunSplitExceedsBudget { .. } => {
            SolveError::ResourceExhausted(e.to_string())
        }
        other => SolveError::GeometryError(other.to_string()),
    })?;
    let ground = ground_model_from_deck(&deck);

    // 2b. Refuse geometry outside the solver's supported class, exactly as the CLI
    // does locally (FND-013).
    //
    // This is not a redundant second check behind the controller's: the worker is a
    // SEPARATELY INSTALLED binary, reached over SSH at whatever `binary_path` the
    // hosts file names, so it may be a different fnec version with a different
    // supported class. A controller can never speak for it. `run_worker_stdio` is
    // also public API fed by arbitrary stdin, so this is the only end that is
    // authoritative about what this build will solve.
    //
    // Reported as `UnsupportedConfig` rather than `GeometryError`: the latter falls
    // into `process_task`'s catch-all and would cross the wire labelled
    // `parse_error`, which is simply untrue and would send a user looking at their
    // deck's syntax. Adding a new `ErrorCode` variant instead would break older
    // controllers, which fail the whole result line on an unknown variant.
    //
    // At the wire's frequency, which is the one this task solves: the deck's `FR`
    // never runs here. Asking the deck refused a task for a negative `FR` it
    // replaces, and priced the deck's networks at the deck's frequency instead of
    // this one (FND-290). This is also the worker's only usability check of
    // `frequency_hz` — a negative one returned the exact complex conjugate with
    // `status: ok` before FND-098 — and it stays on this end because
    // `run_worker_stdio` is public API fed by arbitrary stdin and the controller
    // may be a different version. It runs after parse and geometry, so a task
    // whose deck and frequency are both bad reports the deck.
    if let Some(err) = nec_solver::validate::pre_solve_error_at(
        &deck,
        &segs,
        &ground,
        nec_solver::validate::RunFrequencies::Given {
            hz: &[freq_hz],
            source: "frequency_hz",
        },
    ) {
        return Err(SolveError::UnsupportedConfig(err));
    }

    // 2c. Stamps are computed here, before the RHS, because their *caveats* must
    // be in hand if the RHS build fails. `build_deck_stamps` needs only the deck,
    // the segments and the frequency, so nothing about the ordering is forced —
    // and with it after step 3, a deck that was both flawed (a skipped `LD`) and
    // refused (an `EX` naming a missing segment) reported the refusal with the
    // flaw missing, which is FND-059's own sentence one exit over. Applying them
    // stays at step 4, where the matrix exists.
    let stamps = nec_solver::build_deck_stamps(&deck, &segs, freq_hz);
    warnings.extend(stamps.warnings.iter().cloned());

    // 3. Build Hallén RHS
    let hallen_rhs = build_hallen_rhs(&deck, &segs, freq_hz).map_err(|e| {
        use nec_solver::ExcitationError;
        match e {
            ExcitationError::UnsupportedType { ex_type, .. } => SolveError::UnsupportedConfig(
                format!("EX type {ex_type} not supported in worker Hallén path"),
            ),
            // Not ParseError: the deck parsed. `ExcitationError` has exactly two
            // variants and `UnsupportedType` is matched above, so this arm is
            // `SegmentNotFound` and nothing else — an `EX` naming a segment the
            // geometry does not contain. Labelling that "parse error" sends the
            // reader hunting for a syntax mistake that is not there (FND-021), the
            // same mislabel class FND-013's fix avoided for geometry. It stays a
            // catch-all so a future variant lands on the safer of the two codes.
            //
            // `UnsupportedConfig` rather than a new `ErrorCode` variant: the enum
            // is serialised on the wire, so adding a variant breaks an older
            // controller's deserialisation outright — unlike the additive
            // `warnings` field of FND-026, which was compatible both ways.
            other => SolveError::UnsupportedConfig(other.to_string()),
        }
    })?;

    // 3b. A deck with nothing to price — a plane-wave receive deck — is refused
    // here, before the matrix fill it cannot use. It used to be solved in full
    // and then refused as `NoFeedpoint`, with a sentence that named no remedy.
    // After the stamps, so a flawed receive deck still reports its flaw (FND-059),
    // and after the RHS build, whose refusal of an EX type outside 0-5 names the
    // real cause — `feedpoints` skips such a card, so ahead of it this would
    // misreport the deck as a receive deck. Still before the O(N^2) fill.
    if nec_solver::feedpoints(&deck).next().is_none() {
        return Err(SolveError::UnsupportedConfig(
            nec_solver::validate::unpriceable_feedpoint_error(&deck, RECEIVE_DECK_REMEDY),
        ));
    }

    // 4. Assemble Z-matrix
    let mut z_mat = assemble_z_matrix_with_ground(&segs, freq_hz, &ground);
    // Loads and TL/NT networks reach the solve as data, applied by the routed
    // session in the basis that runs (FND-122, FND-123).

    // A current source is a real feedpoint, but it needs its own solve — the
    // excitation vector is all zeros, so `V/I` has nothing to divide. The routed
    // session runs it and returns the port voltage it is priced from (FND-051).
    let mut current_source_port: Option<Complex64> = None;

    // 6. Solve — GPU-resident (PH7-CHK-003) for the supported class when
    // requested, else the f64 CPU solve.
    // The route decides which member of the Hallén family this deck needs, and
    // it is the same decision every frontend makes (FND-121). The device path
    // below implements exactly one of them — the plain delta-gap solve — so it
    // must ask, rather than assume.
    let gpu_eligible = exec == "gpu"
        && segs.len() >= MIN_GPU_RESIDENT_SEGS
        // The device solves the plain delta-gap route on the merged-straight
        // basis, in free space, and re-solves from raw segment inputs, discarding
        // host-side stamps — the one predicate shared with the CLI's solve, its
        // fill and its automatic pick (FND-297 a). This gate was already
        // value-based rather than a card-type list, which is why it never had the
        // CLI's NT hole (FND-023). A worker has no Laplace loads.
        && nec_solver::gpu_resident_decline(&deck, &segs, &ground, &[freq_hz], &[], requested)
            .is_none();

    // The device solves the merged-conductor basis the CLI's GPU-resident path
    // uses: collinear `GW` runs as one conductor, a junction row only where
    // distinct conductors meet. Handed the raw per-card grouping instead, its
    // constraint rows outnumbered its unknowns on every collinear split, so it
    // declined them all — and the fallback below was a plain `solve_hallen` on
    // that same raw grouping, without the FND-158 term: a 1+9+9+1 split dipole
    // came back 1032.2 - j3723.8 under `exec: gpu` against 76.68 + j32.87 under
    // `exec: cpu` and from the CLI, labelled `exec_used: cpu` (FND-199).
    let merged = nec_solver::merged_grouping(&segs);
    // An excitation the homogeneous constants absorb whole (FND-227) is the
    // routed CPU solve's to refuse, saying why.
    let gpu_eligible = gpu_eligible
        && !nec_solver::merged_excitation_in_homogeneous_span(
            &hallen_rhs.rhs,
            &hallen_rhs.cos_vec,
            &hallen_rhs.sin_vec,
            &merged.0,
            &merged.1,
        );
    let device_currents = if gpu_eligible {
        let (merged_endpoints, junction_tuples) = merged;
        let n = segs.len();
        let z_inputs: Vec<nec_accel::ZSegmentInput> = segs
            .iter()
            .map(|s| nec_accel::ZSegmentInput {
                midpoint: s.midpoint,
                direction: s.direction,
                length: s.length,
                radius: s.radius,
            })
            .collect();
        match pollster::block_on(nec_accel::solve_hallen_gpu_resident(
            &z_inputs,
            &hallen_rhs.rhs,
            &hallen_rhs.cos_vec,
            &hallen_rhs.sin_vec,
            &merged_endpoints,
            &nec_solver::sin_eligible(&merged_endpoints, &junction_tuples),
            &nec_solver::hallen_constraint_rows(
                &merged_endpoints,
                &junction_tuples,
                &segs.iter().map(|s| s.length).collect::<Vec<_>>(),
            ),
            freq_hz,
        )) {
            // Checked against the f64 problem, `z_mat`, as the CLI checks it: the
            // device judges only itself, against its own f32 fill, and this arm
            // computed no residual at all (FND-307). Above the shared bound the
            // routed CPU solve below answers, with the warning.
            Ok(x) if x.len() >= n => {
                let (currents, c_hom_per_wire) = x.split_at(n);
                nec_solver::check_currents_finite(currents)
                    .map_err(|e| SolveError::UnsupportedConfig(e.to_string()))?;
                let h = nec_solver::hallen_homogeneous(
                    &hallen_rhs.cos_vec,
                    &hallen_rhs.sin_vec,
                    c_hom_per_wire,
                    &merged_endpoints,
                    &junction_tuples,
                );
                // The device solved its own fill, in its one basis; the f64 check
                // is against `z_mat` in that basis.
                let (_, rel) = nec_solver::ResidualInputs::plain(
                    h,
                    hallen_rhs.rhs.clone(),
                    nec_solver::PULSE_ROUTE_BASIS,
                )
                .residual(&z_mat, currents)
                .map_err(|e| SolveError::UnsupportedConfig(e.to_string()))?;
                let max = nec_solver::validate::device_residual_max()
                    .map_err(SolveError::UnsupportedConfig)?;
                match nec_solver::validate::device_residual_decline("--exec gpu", rel, max) {
                    Some(w) => {
                        warnings.push(w);
                        None
                    }
                    None => Some(currents.to_vec()),
                }
            }
            // No adapter, a device fault, or a rejected f32 answer (or a short
            // result) — the routed CPU solve below, which `exec_used` reports.
            _ => None,
        }
    } else {
        None
    };

    // The device takes no real ground.
    let mut ground_solved = "none";
    let (currents, exec_used, solved) = if let Some(x) = device_currents {
        // No FND-302 caveat on the device's answer, by the shared predicate and
        // not by omission: it was judged above against the f64 problem at
        // `DEVICE_REL_RESIDUAL_MAX` (FND-307), declining to the CPU arm below,
        // which is judged. Checked at compile time, so a change to the predicate
        // breaks this arm's build.
        const _: () =
            assert!(!nec_solver::validate::ResidualKind::DeviceSolveF64.judged_by_hallen_caveat());
        (x, "gpu", nec_solver::PULSE_ROUTE_BASIS)
    } else {
        // One call for every Hallén route: plane-wave, current-source, and
        // delta-gap on either the merged-conductor or the conductor-path basis.
        // This branch used to be a plain `solve_hallen`, so a bent or split
        // geometry came back 9.15 - j767.60 where the CLI — which had the paths
        // arm — gave 264.88 + j410.86 and nec2c 268.56 + j452.26 (FND-121). The
        // device's fallback is this branch too, not a second, plainer solve.
        // A route the requested basis is not implemented on is refused here, the
        // session's sentence verbatim (FND-504).
        let (routed, over) = nec_solver::solve_hallen_over_ground(
            &deck,
            &segs,
            &mut z_mat,
            freq_hz,
            &stamps.diagonal,
            requested,
            ground_solver,
        )
        .map_err(|e| SolveError::UnsupportedConfig(e.to_string()))?;
        current_source_port = routed.port_voltage;
        ground_solved = over.label().unwrap_or("none");
        // The one residual predicate, so a worker's answer carries the caveat
        // the local CLI prints for the same solve (FND-302).
        // `FNEC_HALLEN_REL_RESIDUAL_CAVEAT` reaches the worker too, so the
        // caveat's wiring can be shown to fire across the wire.
        let threshold = nec_solver::validate::residual_caveat_threshold()
            .map_err(SolveError::UnsupportedConfig)?;
        warnings.extend(nec_solver::validate::solved_system_caveats(
            routed.residual.map(|(_, rel)| rel),
            threshold,
            routed
                .pivot_ratio
                .map(nec_solver::validate::PivotRatio::Hallen),
        ));
        // Only the feedpoint is read from these, so they are the SOURCE currents:
        // a feed that is also a TL/NT port includes the network branch (FND-123).
        (routed.source_currents(), "cpu", routed.basis)
    };
    // The output-layer check (FND-504): the reply names the basis the solve
    // answered in, and only one that is the basis asked for.
    let confirmed = HallenBasis::confirm(requested, solved)
        .map_err(|e| SolveError::UnsupportedConfig(e.to_string()))?;

    // 7. Extract the feedpoint, through the shared seam.
    //
    // This loop used to filter `excitation_type != 0` by hand, which contradicted
    // the physics it had just run: `build_hallen_rhs` drives a type-5 card as a
    // delta gap, so the worker solved such a deck and then refused to read the
    // answer, reporting "no EX type-0 card found" for a deck the CLI, the GUI and
    // the Python bindings all solve to the digit (FND-031).
    //
    // A current source is priced here now (FND-051). It was refused while only the
    // CLI could compute the port voltage `Z = V_port/i0` needs; that machinery has
    // been in `nec_solver` since #412, and `FeedpointResult` already carries
    // impedance and current, so nothing about the wire format had to change — the
    // port voltage never crosses it.
    //
    // The first driven segment, priced through the shared seam the CLI, GUI and
    // bindings price through (FND-297 d). The worker returns one feedpoint; a deck
    // with several is refused upstream, by the CLI's controller
    // (`more_than_one_feedpoint`, FND-304) — not here — so `[0]` is the only one a
    // deck that reaches this point has.
    //
    // The drive is the one the solve applied at the segment, from `build_excitation`
    // — the last type-0 card, as NEC-2 does (FND-305): this once read the card's own
    // voltage and priced the summed drive's current with one card's voltage,
    // 52.57 + j25.89 where the CLI said 78.86 + j38.83.
    let v_vec = nec_solver::build_excitation(&deck, &segs)
        .map_err(|e| SolveError::UnsupportedConfig(e.to_string()))?;
    let drives = nec_solver::feed_drives(&deck, &segs, &v_vec, &currents, current_source_port)
        .map_err(|e| SolveError::UnsupportedConfig(e.to_string()))?;
    if let Some(first) = drives.first() {
        let feed = nec_solver::price_feed(first, |_| None).map_err(price_error)?;
        return Ok(FeedpointResult {
            // Parse caveats first: they describe the deck the rest was derived
            // from, so they read before the matrix-fill ones.
            warnings: warnings.clone(),
            impedance_re: feed.z.re,
            impedance_im: feed.z.im,
            current_mag: feed.current.norm(),
            current_phase_deg: feed.current.im.atan2(feed.current.re).to_degrees(),
            exec_used: exec_used.to_string(),
            hallen_basis: confirmed.label(),
            ground_solved,
        });
    }

    // Unreachable: step 3b refused every deck without a feedpoint, before the
    // solve. Worded apart from that refusal so a receive deck reaching here —
    // step 3b gone, and a full solve wasted — fails the tests that pin it.
    Err(SolveError::UnsupportedConfig(
        "internal: solved a deck with no feedpoint to price".to_string(),
    ))
}

#[cfg(test)]
mod validation_tests {
    use super::*;

    /// Two wires crossing mid-span — geometry the CLI refuses locally.
    const CROSSING: &str = "\
GW 1 11 -5 0 0 5 0 0 0.001
GW 2 11 0 -5 0 0 5 0 0.001
GE 0
EX 0 1 6 0 1.0 0.0
FR 0 1 0 0 14.2 0
EN
";
    /// The same wires meeting at an endpoint instead — legal, and must still solve.
    const ENDPOINT_JUNCTION: &str = "\
GW 1 11 -5 0 0 0 0 0 0.001
GW 2 11 0 0 0 0 5 0 0.001
GE 0
EX 0 1 6 0 1.0 0.0
FR 0 1 0 0 14.2 0
EN
";

    /// The worker is a separately installed binary reached over SSH, so it cannot
    /// rely on its controller having validated anything (FND-013).
    #[test]
    fn worker_refuses_geometry_the_cli_refuses() {
        let err = solve_deck_at_frequency_with_exec(CROSSING, 14.2e6, "hallen", "cpu")
            .expect_err("crossing wires must be refused");
        match err {
            SolveError::UnsupportedConfig(m) => {
                assert!(m.contains("intersecting-wire"), "unexpected message: {m}");
            }
            // Not GeometryError: that falls into `process_task`'s catch-all and
            // would cross the wire labelled `parse_error`.
            other => panic!("expected UnsupportedConfig, got {other:?}"),
        }
    }

    /// Negative control: the guard must reject the unsupported class, not everything.
    #[test]
    fn worker_still_solves_legal_geometry() {
        let r = solve_deck_at_frequency_with_exec(ENDPOINT_JUNCTION, 14.2e6, "hallen", "cpu")
            .expect("an endpoint junction is legal and must still solve");
        assert!(
            r.impedance_re.is_finite() && r.impedance_im.is_finite(),
            "expected a finite impedance, got {} + j{}",
            r.impedance_re,
            r.impedance_im
        );
    }
}

#[cfg(test)]
mod wire_frequency_gate_tests {
    use super::*;

    const DIPOLE: &str =
        "CE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";

    /// The frequency arrives on the wire, not in the deck: `pre_solve_error`
    /// reads the deck's FR card, so a negative `frequency_hz` returned the exact
    /// complex conjugate with `status: ok` and no warning, on the very class the
    /// FR seam refuses for every deck-borne path (FND-098). The check is now the
    /// shared gate's, given the wire frequency (FND-290), and names the field.
    #[test]
    fn a_negative_wire_frequency_is_refused_not_conjugated() {
        let ok = solve_deck_at_frequency(DIPOLE, 14.2e6, "hallen").expect("control must solve");
        let err = solve_deck_at_frequency(DIPOLE, -14.2e6, "hallen")
            .expect_err("a negative wire frequency must be refused");
        assert!(
            matches!(err, SolveError::UnsupportedConfig(ref m)
                if m.contains("not a usable frequency") && m.starts_with("frequency_hz: ")),
            "{err:?}"
        );
        // Pin what the bug actually produced, so a regression cannot pass by
        // failing for some other reason: the refused value used to come back as
        // the conjugate of the control.
        assert!(
            ok.impedance_im.abs() > 1.0,
            "control reactance should be non-trivial"
        );
    }

    #[test]
    fn a_non_finite_wire_frequency_is_refused() {
        for f in [f64::NAN, f64::INFINITY, 0.0] {
            let err = solve_deck_at_frequency(DIPOLE, f, "hallen").expect_err("must be refused");
            assert!(
                matches!(err, SolveError::UnsupportedConfig(ref m) if m.contains("not a usable frequency")),
                "{f}: {err:?}"
            );
        }
    }

    /// FND-345: the worker refuses what the parser refuses, and an ignored card's
    /// unreadable field is the parser's to refuse: `KH 0.5` solved here, with no
    /// word, before.
    #[test]
    fn a_task_with_an_unreadable_field_on_an_ignored_card_is_refused() {
        let deck = DIPOLE.replace("EN\n", "KH 0.5\nEN\n");
        let err = solve_deck_at_frequency(&deck, 14.2e6, "hallen").expect_err("must be refused");
        assert!(
            matches!(&err, SolveError::ParseError(m) if m.contains("KH field 1 = '0.5'")),
            "{err:?}"
        );
    }

    /// FND-370: a geometry card's field its arm does not use is the parser's to
    /// refuse too: `GS 0.5 0 1` solved here, as in every frontend, where nec2c stops.
    #[test]
    fn a_task_with_an_unreadable_geometry_field_is_refused() {
        let deck = DIPOLE.replace("GE\n", "GS 0.5 0 1\nGE\n");
        assert_ne!(deck, DIPOLE);
        let err = solve_deck_at_frequency(&deck, 14.2e6, "hallen").expect_err("must be refused");
        assert!(
            matches!(&err, SolveError::ParseError(m) if m.contains("GS field 1 = '0.5'")),
            "{err:?}"
        );
    }

    /// FND-290 moved the wire-frequency check from before the parse into the
    /// shared gate, which runs after geometry: a task whose deck and frequency
    /// are both bad now reports the deck. Pinned so the order is a decision,
    /// not an accident.
    #[test]
    fn a_task_with_a_broken_deck_and_a_bad_frequency_reports_the_deck() {
        let err = solve_deck_at_frequency(
            // A fault only the geometry builder sees: a wire of zero length (the
            // parser refuses NS < 1 since FND-337, so that no longer proves the order).
            "GW 1 5 0 0 0 0 0 0 0.001
GE
EN
",
            -1e6,
            "hallen",
        )
        .expect_err("must be refused");
        assert!(
            !matches!(err, SolveError::UnsupportedConfig(ref m) if m.contains("usable frequency")),
            "the deck's fault must be reported first: {err:?}"
        );
    }
}

#[cfg(test)]
mod frontend_parity_tests {
    use super::*;

    /// Bent and split geometry, the class FND-121 was measured on: an apex-fed
    /// inverted-V and a start-to-start split fed mid-wire. Both need the
    /// conductor-path basis; both used to be answered here on the plain one.
    const SPLIT_V: &str = "CE\nGW 1 21 0 0 3 -5 0 0 .001\nGW 2 21 0 0 3 5 0 0 .001\nGE\nEX 0 1 11 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
    const INVERTED_V: &str = "CE\nGW 1 21 -5 0 0 0 0 3 .001\nGW 2 21 0 0 3 5 0 0 .001\nGE\nEX 0 1 21 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
    const STRAIGHT: &str =
        "CE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE\nEX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";

    /// The worker and the library seam every other frontend calls must agree on
    /// the same deck at the same frequency.
    ///
    /// This is the gate that was missing. The worker reached its answer through
    /// its own `build_hallen_rhs` + `solve_hallen`, so it could — and did —
    /// diverge from the CLI without any test noticing: a split inverted-V came
    /// back 9.15 - j767.60 here against 264.88 + j410.86 there, `status: ok`,
    /// `warnings: []`, with nec2c at 268.56 + j452.26.
    #[test]
    fn the_worker_agrees_with_the_shared_solver_seam_on_path_geometry() {
        for (name, deck_str) in [
            ("split-V", SPLIT_V),
            ("inverted-V", INVERTED_V),
            ("straight", STRAIGHT),
        ] {
            let got = solve_deck_at_frequency(deck_str, 14.2e6, "hallen")
                .unwrap_or_else(|e| panic!("{name}: worker solve failed: {e}"));

            // The same deck through the library seam the CLI, GUI and bindings use.
            let deck = nec_parser::parse(deck_str).expect("parses").deck;
            let segs = nec_solver::build_geometry(&deck).expect("geometry");
            let ground = nec_solver::ground_model_from_deck(&deck);
            let mut z = nec_solver::assemble_z_matrix_with_ground(&segs, 14.2e6, &ground);
            let routed = nec_solver::solve_hallen_routed(
                &deck,
                &segs,
                &mut z,
                14.2e6,
                &[],
                HallenBasis::Pulse,
            )
            .unwrap_or_else(|e| panic!("{name}: routed solve failed: {e}"));

            let ex = nec_solver::first_delta_gap_feedpoint(&deck).expect("feedpoint");
            let idx =
                nec_solver::find_deck_segment(&segs, ex.tag, ex.segment).expect("feed segment");
            let v = Complex64::new(ex.voltage_real, ex.voltage_imag);
            let want = v / routed.currents[idx];

            assert!(
                (got.impedance_re - want.re).abs() < 1e-6
                    && (got.impedance_im - want.im).abs() < 1e-6,
                "{name}: worker {} + j{} vs shared seam {} + j{}",
                got.impedance_re,
                got.impedance_im,
                want.re,
                want.im
            );
        }
    }
    /// Collinear splits, the class the device used to decline and the fallback
    /// used to solve on the raw per-card grouping. The 1+9+9+1 split came back
    /// 1032.2 - j3723.8 under `exec: gpu` against 76.68 + j32.87 under
    /// `exec: cpu` and from the CLI (nec2c 79.41 + j45.63), labelled
    /// `exec_used: cpu` (FND-199). With no adapter — CI — the fallback is what
    /// runs, which is the half that was wrong; with one, the device must land on
    /// the same answer to its single-precision rounding.
    #[test]
    fn exec_gpu_answers_a_collinear_split_as_exec_cpu_does() {
        const ONE_NINE_NINE_ONE: &str = "CE\nGW 1 1 0 0 -5.282 0 0 -4.5 .001\nGW 2 9 0 0 -4.5 0 0 0 .001\nGW 3 9 0 0 0 0 0 4.5 .001\nGW 4 1 0 0 4.5 0 0 5.282 .001\nGE\nEX 0 2 9 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        const THREE_FIFTEEN_THREE: &str = "CE\nGW 1 3 0 0 -5.282 0 0 -4 .001\nGW 2 15 0 0 -4 0 0 4 .001\nGW 3 3 0 0 4 0 0 5.282 .001\nGE\nEX 0 2 8 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        const TEN_TEN: &str = "CE\nGW 1 10 0 0 -5.282 0 0 0 .001\nGW 2 10 0 0 0 0 0 5.282 .001\nGE\nEX 0 1 10 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n";
        for (name, deck_str) in [
            ("1+9+9+1", ONE_NINE_NINE_ONE),
            ("3+15+3", THREE_FIFTEEN_THREE),
            ("10+10", TEN_TEN),
        ] {
            let cpu = solve_deck_at_frequency_with_exec(deck_str, 14.2e6, "hallen", "cpu")
                .unwrap_or_else(|e| panic!("{name}: exec cpu failed: {e}"));
            let solve_gpu = || {
                solve_deck_at_frequency_with_exec(deck_str, 14.2e6, "hallen", "gpu")
                    .unwrap_or_else(|e| panic!("{name}: exec gpu failed: {e}"))
            };
            let mut gpu = solve_gpu();
            // With an adapter the device must TAKE the split: handed the raw
            // grouping it declined every one, and the fallback hid that. A
            // device fault on this host's driver (FND-190) earns one re-run,
            // as the hybrid lane's tests do.
            if gpu.exec_used == "cpu"
                && pollster::block_on(nec_accel::wgpu_device::hardware_adapter_present())
            {
                gpu = solve_gpu();
                assert_eq!(
                    gpu.exec_used, "gpu",
                    "{name}: a hardware adapter is present, but the device declined the split twice"
                );
            }
            let z_cpu = Complex64::new(cpu.impedance_re, cpu.impedance_im);
            let z_gpu = Complex64::new(gpu.impedance_re, gpu.impedance_im);
            // The fallback is the identical f64 solve; the device rounds in f32.
            let tol = if gpu.exec_used == "cpu" { 1e-9 } else { 1e-3 } * z_cpu.norm();
            assert!(
                (z_gpu - z_cpu).norm() <= tol,
                "{name}: exec gpu ({}) {z_gpu} vs exec cpu {z_cpu}",
                gpu.exec_used
            );
            eprintln!(
                "{name}: exec gpu ({}) {z_gpu} vs exec cpu {z_cpu}",
                gpu.exec_used
            );
        }
    }
}
