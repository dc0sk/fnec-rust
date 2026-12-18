// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! What frequencies a deck asks to be solved at.
//!
//! **One derivation, because there were five readings.** The CLI expanded the
//! *first* `FR` card and treated an unrecognised `step_type` as "the start
//! frequency alone"; `fnec_py` expanded *every* card and treated it as linear;
//! the GUI read the first card's frequency in three separate places; and
//! `validate` expanded a fourth way to check for degenerate values. A two-`FR`
//! deck therefore solved at different frequencies depending on which frontend
//! you asked — the house defect, live (FND-057).
//!
//! **The reference settles it, and neither implementation was right.** Measured
//! against `nec2c` 1.3.3 on a 21-segment 10.5 m dipole with one `XQ`:
//!
//! | deck | nec2c reports |
//! |------|---------------|
//! | `FR 14.2` alone | 78.860 + j44.755 |
//! | `FR 7.1` alone | 13.792 − j914.16 |
//! | `FR 14.2` then `FR 7.1` | 13.792 − j914.16, header `FREQUENCY : 7.1000E+00 MHz` |
//! | `FR 7.1` then `FR 14.2` | 78.860 + j44.755, header `1.4200E+01 MHz` |
//!
//! So the **last** `FR` before execution governs — the CLI's "first" is wrong.
//! And `FR 2 3 0 0 14.2 0.1` runs 14.2/14.3/14.4 in nec2c, so an unrecognised
//! `step_type` is **linear** — the CLI's "start alone" is wrong there too, while
//! `fnec_py` was right.
//!
//! fnec has no execution-card sequencing: it ignores `XQ` (with a warning) and
//! runs one implicit execution, so "the `FR` in force at that execution" is the
//! last one before `EN`. A deck written as `FR/XQ/FR/RP` expected both to run,
//! which fnec cannot do — so a superseded card earns a warning rather than
//! silence, via [`superseded_fr_warnings`].

use nec_model::card::{Card, FrCard};
use nec_model::deck::NecDeck;

/// Upper bound on the points one `FR` card may expand to.
///
/// `steps` is a `u32`, so `FR 0 400000000 0 0 14.0 0.0` asks for 3.2 GB of
/// `f64`. The validator was taught not to allocate that in #417; the *expander*
/// still did, and a tiny `step_mhz` keeps the extremes in range so validation
/// passes. Matches the GUI's own sweep cap, which exists for the same reason.
pub const MAX_FR_POINTS: usize = 100_000;

/// The one definition of "a frequency the solver can answer", in MHz.
///
/// Every frequency entry point calls this: the `FR` card expansion, the CLI's
/// `--sweep-config` (both `points_mhz` and range mode), and the worker's wire
/// `frequency_hz`. Before it existed the rule lived in four copies with three
/// different domains — the FR seam checked finite-and-positive, the GUI checked
/// finiteness first *because* every comparison against NaN is false, and
/// `--sweep-config` checked only `<= 0.0`, which NaN and `+inf` walk straight
/// through (FND-076, FND-076, FND-109).
///
/// Finiteness is tested first and explicitly. `f > 0.0` alone is not a
/// positivity test in the presence of NaN: it is false, so a bare `<= 0.0`
/// rejection lets NaN pass.
pub fn is_usable_frequency_mhz(f: f64) -> bool {
    f.is_finite() && f > 0.0 && (f * 1e6).is_finite()
}

/// Why a `start..end by step` range (MHz) cannot be expanded.
///
/// A value, not a sentence: each frontend names its own fields (`--sweep-config`'s
/// `frequency.start_mhz`, the GUI's "start"), so the wording is theirs and the rule
/// is [`linear_range_mhz`]'s.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RangeError {
    /// `start` is not a usable frequency ([`is_usable_frequency_mhz`]): NaN,
    /// infinite, zero, negative, or infinite once converted to hertz.
    StartNotUsable(f64),
    /// `step` is not finite and > 0.
    StepNotPositive(f64),
    /// `end` is not finite.
    EndNotFinite(f64),
    /// `end < start`. `end == start` is one point, not an error.
    EndBeforeStart { start: f64, end: f64 },
    /// The step is below the range's resolution, `8ε·max(|start|, |end|)` MHz: the
    /// step at which the count rule's rounding term reaches half a step. Below it
    /// a typed end is no longer counted to its nearest grid point — at about
    /// `2ε·max` the points `start + i·step` collide — so `1000 … 1000.000000000001
    /// by 1e-13` counted 20 points, with duplicate frequencies, for 11 (FND-316).
    /// `max` is the frequency the resolution belongs to.
    StepBelowResolution {
        step: f64,
        resolution: f64,
        max: f64,
    },
    /// The range asks for more than [`MAX_FR_POINTS`] points. Always finite: past
    /// the resolution refusal `span/step ≤ 1/(8ε)`.
    TooManyPoints { requested: f64 },
}

/// How many points `start..end by step` (MHz) expands to — the count
/// [`linear_range_mhz`] produces, without allocating it.
///
/// **The endpoint rule**, stated because three expanders each had their own:
///
/// ```text
/// count = floor((end − start)/step + 4ε·max(|start|, |end|)/step) + 1
/// ```
///
/// with ε = `f64::EPSILON`. `end` is included when it lies on the grid to within
/// the arithmetic's own rounding. The step must be at least the resolution
/// `8ε·max` ([`RangeError::StepBelowResolution`]), the step at which the term is
/// at most half a step: then the count is the typed end's nearest grid point —
/// `n` or `n + 1` for `n = floor(exact span/step) + 1`, never a whole point past
/// or short of it — and consecutive points are at least 6 ulp of the largest
/// frequency apart, so distinct and increasing. Below it the term exceeds half a
/// step and over-counts, and near `2ε·max` the points collide (FND-316). An `FR`
/// card has its count written on it and is not refused: nec2c runs a zero or
/// tiny step as repeated points.
///
/// The tolerance term is that rounding, in steps. Five roundings feed
/// `span/step` — `start`, `end` and `step` as stored, the subtraction and the
/// division — each at most ½ε·max/step since 0 < start ≤ end, so ≤ 2.5ε·max/step
/// in all; 4ε covers that bound with margin and is about 4 ulp of the largest
/// frequency in MHz, far below any typed decimal's distance from a grid point.
/// The multiplier rests on that bound, not on a test: no typed-input range can
/// tell 4ε from 2ε or 3ε (the final addition rounds to nearest and never below
/// an integer count). Without the term `1000 … 1000.001 by 1e-7` gives 10 000
/// points rather than 10 001, because 1000.001 is stored 1.1e-13 short and
/// `span/step` comes out 9999.99999976.
///
/// There is no fixed `1e-9` step slack, though both old expanders carried one
/// (`end + step·1e-9`) and the batch A/B review first proposed it
/// (`floor(span/step + 1e-9) + 1`): that slack absorbs a deficit of 1e-9·step MHz,
/// which fails at small steps where the endpoint's own rounding is larger, and its
/// only other effect is to count an end the user typed short of the grid —
/// `1 … 1.99999999995 by 0.1` would be 11 points ending at 2.0.
///
/// Refused before anything is counted: an unusable `start`, a step that is not
/// finite and > 0, a non-finite `end`, `end < start`, a step below the
/// resolution, and a count over [`MAX_FR_POINTS`].
pub fn linear_range_len(start: f64, end: f64, step: f64) -> Result<usize, RangeError> {
    if !is_usable_frequency_mhz(start) {
        return Err(RangeError::StartNotUsable(start));
    }
    if !step.is_finite() || step <= 0.0 {
        return Err(RangeError::StepNotPositive(step));
    }
    if !end.is_finite() {
        return Err(RangeError::EndNotFinite(end));
    }
    if end < start {
        return Err(RangeError::EndBeforeStart { start, end });
    }
    // Before the count: below the resolution the count means nothing, so a
    // sub-resolution step over a wide span is named for its step, not its size.
    // `8ε·max` is exact (a power of two times `max`), so `step == resolution` is
    // accepted with the tolerance term exactly half a step.
    let max = start.abs().max(end.abs());
    let resolution = 8.0 * f64::EPSILON * max;
    if step < resolution {
        return Err(RangeError::StepBelowResolution {
            step,
            resolution,
            max,
        });
    }
    // Computed, never discovered by pushing: `f += step` is a no-op for a large
    // start and a tiny step, so a loop that counts as it goes may not terminate
    // (FND-109).
    let tolerance = 4.0 * f64::EPSILON * max / step;
    let count = ((end - start) / step + tolerance).floor() + 1.0;
    if count > MAX_FR_POINTS as f64 {
        return Err(RangeError::TooManyPoints { requested: count });
    }
    Ok(count as usize)
}

/// The frequencies (MHz) of `start..end by step`: `start + i·step` for
/// `i < linear_range_len(start, end, step)`.
///
/// **The one linear expander.** `--sweep-config`'s range mode and the GUI's sweep
/// tab each had their own, accumulating `f += step` — whose rounding drift grows
/// with every point, so whether the endpoint was included depended on which way
/// the drift went — with different count formulas, different caps and (GUI only) a
/// refusal of a one-point range. This is the derivation an `FR` card uses
/// ([`FrSweep::frequency_mhz`]), so a range and the card it stands in for
/// expand to the same values bit for bit.
pub fn linear_range_mhz(start: f64, end: f64, step: f64) -> Result<Vec<f64>, RangeError> {
    let n = linear_range_len(start, end, step)?;
    Ok((0..n).map(|i| start + step * (i as f64)).collect())
}

/// One `FR` card's sweep, as a value.
///
/// Everything that needs to know a deck's frequencies goes through this, so a
/// second reading cannot appear without deleting the first.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrSweep {
    pub start_mhz: f64,
    pub step_mhz: f64,
    /// `step_type == 1`. Every other value is linear, which is what the
    /// reference does — not "the start frequency alone".
    pub multiplicative: bool,
    pub steps: u32,
}

impl FrSweep {
    pub fn from_card(fr: &FrCard) -> Self {
        Self {
            start_mhz: fr.frequency_mhz,
            step_mhz: fr.step_mhz,
            multiplicative: fr.step_type == 1,
            steps: fr.steps,
        }
    }

    /// How many points this card asks for. At least one: NEC treats `steps = 0`
    /// as a single frequency rather than none.
    pub fn len(&self) -> usize {
        self.steps.max(1) as usize
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    /// The `i`-th frequency. **The single derivation** — `frequencies_mhz` and
    /// `extremes_mhz` both call this, so a validator and an expander cannot come
    /// to different answers about the same card.
    pub fn frequency_mhz(&self, i: usize) -> f64 {
        if self.multiplicative {
            // `powi` takes an i32; beyond that the magnitude is already far past
            // anything finite, so clamping cannot mask a value in range.
            self.start_mhz * self.step_mhz.powi(i.min(i32::MAX as usize) as i32)
        } else {
            self.start_mhz + self.step_mhz * (i as f64)
        }
    }

    /// The frequencies this card asks for, in order, bounded by [`MAX_FR_POINTS`].
    pub fn frequencies_mhz(&self) -> Vec<f64> {
        (0..self.len().min(MAX_FR_POINTS))
            .map(|i| self.frequency_mhz(i))
            .collect()
    }

    /// First and last of the frequencies this card **actually expands to**.
    ///
    /// Kept for reporting a sweep's span. It is deliberately **not** what
    /// validation checks: the extremes bracket every value between them only in
    /// *magnitude*, and a negative multiplicative ratio alternates in *sign*, so
    /// an odd point count puts a negative frequency strictly between two
    /// positive extremes (FND-097). Indexing is over the truncated length, so
    /// this and [`Self::frequencies_mhz`] cannot describe different sets
    /// (FND-100). Use [`Self::unusable_frequency_mhz`] to validate.
    pub fn extremes_mhz(&self) -> [f64; 2] {
        let last = self.len().min(MAX_FR_POINTS) - 1;
        [self.frequency_mhz(0), self.frequency_mhz(last)]
    }

    /// The first frequency this card expands to that the solver cannot answer,
    /// or `None` if every one of them is usable.
    ///
    /// Checks **every** expanded value rather than the endpoints. That costs at
    /// most [`MAX_FR_POINTS`] comparisons and is the only form that is correct
    /// for a sign-alternating multiplicative sweep; an endpoint test silently
    /// admitted `FR 1 3 0 0 10.0 -2.0`, which solved at −20 MHz and printed a
    /// confident conjugate impedance (FND-097).
    pub fn unusable_frequency_mhz(&self) -> Option<f64> {
        (0..self.len().min(MAX_FR_POINTS))
            .map(|i| self.frequency_mhz(i))
            .find(|f| !is_usable_frequency_mhz(*f))
    }

    /// Whether this card asks for more points than will be expanded.
    pub fn is_truncated(&self) -> bool {
        self.len() > MAX_FR_POINTS
    }
}

/// Every `FR` card in the deck, in order.
pub fn fr_sweeps(deck: &NecDeck) -> Vec<FrSweep> {
    deck.cards
        .iter()
        .filter_map(|c| match c {
            Card::Fr(fr) => Some(FrSweep::from_card(fr)),
            _ => None,
        })
        .collect()
}

/// The `FR` card that governs the solve: the **last** one.
///
/// See the module docs — measured against nec2c in both orders.
pub fn governing_fr_sweep(deck: &NecDeck) -> Option<FrSweep> {
    fr_sweeps(deck).pop()
}

/// The lowest usable frequency (finite, > 0) of a run's list, or `None`.
///
/// The frequency a sweep's frequency-dependent caveats are judged at: the low-ground
/// and joined-gap caveats worsen as the frequency falls, so the lowest point is the
/// worst case and if it does not trip there it trips nowhere. A load or network
/// note (`build_deck_stamps`) is read at it too — a note about "the run" has to
/// name a frequency of the run, and the deck's `FR` is not one.
pub fn lowest_usable_hz(freqs_hz: &[f64]) -> Option<f64> {
    freqs_hz
        .iter()
        .copied()
        .filter(|f| f.is_finite() && *f > 0.0)
        .fold(None, |m: Option<f64>, f| Some(m.map_or(f, |m| m.min(f))))
}

/// The highest usable frequency (finite, > 0) of a run's list, or `None`.
///
/// The frequency FND-505's short-free-end caveat is judged at: its floor grows
/// with the segments' electrical length, so the highest point is the worst case.
pub fn highest_usable_hz(freqs_hz: &[f64]) -> Option<f64> {
    freqs_hz
        .iter()
        .copied()
        .filter(|f| f.is_finite() && *f > 0.0)
        .fold(None, |m: Option<f64>, f| Some(m.map_or(f, |m| m.max(f))))
}

/// The frequencies (Hz) the deck will actually be solved at.
pub fn frequencies_hz(deck: &NecDeck) -> Vec<f64> {
    governing_fr_sweep(deck)
        .map(|s| s.frequencies_mhz().into_iter().map(|f| f * 1e6).collect())
        .unwrap_or_default()
}

/// One warning per `FR` card the last one supersedes.
///
/// Not silence. A deck with several `FR` cards was usually written as
/// `FR/XQ/FR/RP`, where NEC-2 runs *both* — fnec has no execution-card
/// sequencing and runs one, so dropping the earlier ones without saying so
/// silently discards runs the author asked for.
pub fn superseded_fr_warnings(deck: &NecDeck) -> Vec<String> {
    let sweeps = fr_sweeps(deck);
    if sweeps.len() < 2 {
        return Vec::new();
    }
    let governing = sweeps[sweeps.len() - 1];
    sweeps[..sweeps.len() - 1]
        .iter()
        .enumerate()
        .map(|(i, s)| {
            format!(
                "FR card {} ({} MHz) is superseded by the last FR card ({} MHz): fnec runs \
                 one execution per deck, at the frequencies the last card asks for. NEC-2 \
                 would run an earlier card too if an execution card followed it, which fnec \
                 does not model",
                i + 1,
                s.start_mhz,
                governing.start_mhz
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nec_parser::parse;

    fn deck_of(fr: &str) -> NecDeck {
        parse(&format!(
            "GW 1 21 0 0 -5.2782 0 0 5.2782 0.001\nGE 0\n{fr}\nEX 0 1 11 0 1.0 0.0\nEN\n"
        ))
        .expect("deck parses")
        .deck
    }

    /// The oracle result, pinned. `nec2c` on this deck reports
    /// `FREQUENCY : 7.1000E+00 MHz` and 13.792 - j914.16, which is the *second*
    /// card's answer; reversing the cards gives the other one. The CLI took the
    /// first card and `fnec_py` took both.
    #[test]
    fn the_last_fr_card_governs_as_nec2c_does() {
        let d = deck_of("FR 0 1 0 0 14.2 0\nFR 0 1 0 0 7.1 0");
        assert_eq!(frequencies_hz(&d), vec![7.1e6]);
        let r = deck_of("FR 0 1 0 0 7.1 0\nFR 0 1 0 0 14.2 0");
        assert_eq!(frequencies_hz(&r), vec![14.2e6]);
    }

    /// An `FR` card's count is written on it, so it cannot over-count, and NEC
    /// runs a zero step as repeated points: nec2c 1.3.1 answers `FR 0 3 0 0 28 0`
    /// with three 28 MHz blocks (measured 2026-10-29). Not refused — the
    /// resolution rule is the range expander's alone (FND-316).
    #[test]
    fn an_fr_card_with_a_zero_step_is_repeated_points() {
        assert_eq!(frequencies_hz(&deck_of("FR 0 3 0 0 28 0")), vec![28e6; 3]);
    }

    /// `nec2c` runs `FR 2 3 0 0 14.2 0.1` as 14.2/14.3/14.4 — linear. The CLI
    /// treated an unrecognised `step_type` as the start frequency alone.
    #[test]
    fn an_unrecognised_step_type_is_linear_as_nec2c_does() {
        let d = deck_of("FR 2 3 0 0 14.2 0.1");
        let f: Vec<f64> = frequencies_hz(&d).iter().map(|h| h / 1e6).collect();
        assert_eq!(f.len(), 3);
        assert!((f[1] - 14.3).abs() < 1e-9, "{f:?}");
        assert!((f[2] - 14.4).abs() < 1e-9, "{f:?}");
    }

    #[test]
    fn a_multiplicative_card_multiplies() {
        let d = deck_of("FR 1 3 0 0 10.0 2.0");
        let f: Vec<f64> = frequencies_hz(&d).iter().map(|h| h / 1e6).collect();
        assert_eq!(f.len(), 3);
        assert!(
            (f[1] - 20.0).abs() < 1e-9 && (f[2] - 40.0).abs() < 1e-9,
            "{f:?}"
        );
    }

    /// A superseded card is warned about, not silently dropped: the deck was
    /// probably written as `FR/XQ/FR/RP`, where NEC-2 runs both.
    #[test]
    fn a_superseded_card_is_named_rather_than_silently_dropped() {
        let w = superseded_fr_warnings(&deck_of("FR 0 1 0 0 14.2 0\nFR 0 1 0 0 7.1 0"));
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("14.2") && w[0].contains("7.1"), "{w:?}");
        // Negative control: one card supersedes nothing.
        assert!(superseded_fr_warnings(&deck_of("FR 0 1 0 0 14.2 0")).is_empty());
    }

    /// The extremes must agree with the list they summarise, or a validator and
    /// an expander built on this type could still disagree — the defect being
    /// closed, one layer down.
    #[test]
    fn the_extremes_agree_with_the_expansion() {
        for fr in [
            "FR 0 5 0 0 14.0 0.1",
            "FR 0 5 0 0 10.0 -3.0",
            "FR 1 4 0 0 10.0 2.0",
            "FR 1 4 0 0 10.0 0.5",
            "FR 0 1 0 0 14.2 0",
        ] {
            let s = governing_fr_sweep(&deck_of(fr)).expect("a card");
            let list = s.frequencies_mhz();
            let [first, last] = s.extremes_mhz();
            assert_eq!(first, list[0], "{fr}");
            assert_eq!(last, *list.last().unwrap(), "{fr}");
        }
    }

    /// `steps` is a `u32`; the expander must not allocate what it asks for.
    #[test]
    fn an_enormous_step_count_is_bounded() {
        let s = governing_fr_sweep(&deck_of("FR 0 400000000 0 0 14.0 0.0")).expect("a card");
        assert!(s.is_truncated());
        let t = std::time::Instant::now();
        let list = s.frequencies_mhz();
        assert_eq!(list.len(), MAX_FR_POINTS);
        assert!(t.elapsed().as_millis() < 500, "expansion was not bounded");
    }

    #[test]
    fn a_deck_with_no_fr_card_asks_for_no_frequencies() {
        let d = parse("GW 1 21 0 0 -1 0 0 1 0.001\nGE 0\nEN\n")
            .expect("parses")
            .deck;
        assert!(frequencies_hz(&d).is_empty());
        assert!(governing_fr_sweep(&d).is_none());
    }
}

#[cfg(test)]
mod usable_frequency_tests {
    use super::*;

    /// The endpoint test that this replaced passed this card: both extremes are
    /// positive (10 and +40 MHz) while the middle point is −20 MHz, because a
    /// negative ratio alternates in sign and only the *magnitude* is monotone.
    /// The deck solved at −20 MHz, exit 0, no warning (FND-097).
    #[test]
    fn a_negative_multiplicative_ratio_is_caught_between_positive_extremes() {
        let s = FrSweep {
            start_mhz: 10.0,
            step_mhz: -2.0,
            multiplicative: true,
            steps: 3,
        };
        let [lo, hi] = s.extremes_mhz();
        assert!(
            lo > 0.0 && hi > 0.0,
            "extremes must both be positive: {lo}, {hi}"
        );
        assert_eq!(s.unusable_frequency_mhz(), Some(-20.0));
    }

    /// The validator judged the untruncated card while the expander truncated,
    /// so one run could warn "only the first 100000 are solved" and then refuse
    /// the deck for a point it had just said it would not solve (FND-100).
    #[test]
    fn validation_and_expansion_describe_the_same_set_when_truncated() {
        let s = FrSweep {
            start_mhz: 30.0,
            step_mhz: -0.0001,
            multiplicative: false,
            steps: 400_001,
        };
        assert!(s.is_truncated());
        let expanded = s.frequencies_mhz();
        let [lo, hi] = s.extremes_mhz();
        assert_eq!(lo, expanded[0]);
        assert_eq!(hi, *expanded.last().unwrap());
        assert!(
            expanded.iter().all(|f| is_usable_frequency_mhz(*f)),
            "every solved point is positive, so the card must not be refused"
        );
        assert_eq!(s.unusable_frequency_mhz(), None);
    }

    /// `f > 0.0` is false for NaN, so a bare `<= 0.0` rejection lets NaN pass.
    /// That is how NaN reached the solver through `--sweep-config` (FND-076).
    #[test]
    fn nan_and_infinity_are_not_usable_frequencies() {
        assert!(!is_usable_frequency_mhz(f64::NAN));
        assert!(!is_usable_frequency_mhz(f64::INFINITY));
        assert!(!is_usable_frequency_mhz(-f64::INFINITY));
        assert!(!is_usable_frequency_mhz(0.0));
        assert!(!is_usable_frequency_mhz(-14.2));
        assert!(
            !is_usable_frequency_mhz(1e303),
            "finite in MHz but overflows to inf once converted to hertz"
        );
        assert!(
            is_usable_frequency_mhz(1e300),
            "1e306 Hz is large but finite"
        );
        assert!(is_usable_frequency_mhz(14.2));
    }
}

#[cfg(test)]
mod linear_range_tests {
    use super::*;

    /// The ranges floating point is hostile to, with the count a user who typed
    /// them means. `0.1 … 0.3` stores `span/step` as 1.9999999999999998 and
    /// `1000 … 1000.001 by 1e-7` as 9999.99999976, so a plain
    /// `floor(span/step) + 1` loses their last point; the rounding term restores
    /// it. `0.079 … 0.25458 by 1e-5` (a deficit of 1.29ε·max/step, the largest
    /// Fable's scan found) and `1.421 … 65.451 by 0.005` pin the term on cases
    /// that are not exact-ulp coincidences. Every step is at least 5e5 times its
    /// range's resolution: negative controls for that refusal (FND-316), not
    /// boundary cases.
    const HOSTILE: [(f64, f64, f64, usize); 8] = [
        (29.9, 30.0, 0.1, 2),
        (1.0, 2.0, 0.1, 11),
        (0.1, 0.3, 0.1, 3),
        (14.0, 14.35, 0.05, 8),
        (1000.0, 1000.001, 1e-7, 10_001),
        (0.1, 0.101, 1e-7, 10_001),
        (0.079, 0.25458, 1e-5, 17_559),
        (1.421, 65.451, 0.005, 12_807),
    ];

    #[test]
    fn floating_point_hostile_ranges_count_what_was_typed() {
        for (start, end, step, want) in HOSTILE {
            assert_eq!(
                linear_range_len(start, end, step),
                Ok(want),
                "{start} … {end} by {step}"
            );
            let list = linear_range_mhz(start, end, step).expect("expands");
            assert_eq!(list.len(), want, "{start} … {end} by {step}");
            // The last point is `end` to within rounding, never a step past it.
            let last = *list.last().unwrap();
            assert!(
                (last - end).abs() <= 8.0 * f64::EPSILON * end,
                "{start} … {end} by {step}: last point {last}"
            );
        }
    }

    /// The expansion is `start + i·step`, the derivation an `FR` card uses — so a
    /// range and the card it stands in for agree bit for bit. Accumulating
    /// `f += step` (what both old expanders did) drifts away from that within a
    /// few hundred points at a large start and a small step.
    #[test]
    fn the_range_expands_as_an_fr_card_does() {
        for (start, end, step, n) in HOSTILE {
            let card = FrSweep {
                start_mhz: start,
                step_mhz: step,
                multiplicative: false,
                steps: n as u32,
            };
            assert_eq!(
                linear_range_mhz(start, end, step).expect("expands"),
                card.frequencies_mhz(),
                "{start} … {end} by {step}"
            );
        }
    }

    /// An end short of the grid by more than the arithmetic's rounding is not
    /// reached: the old expanders' `step·1e-9` slack would have counted 2.0 here;
    /// rounding (≤ 4ε·2 ≈ 1.8e-15 MHz) cannot. Fails if a fixed 1e-9 term is
    /// restored.
    #[test]
    fn an_end_short_of_the_grid_by_more_than_rounding_is_not_reached() {
        assert_eq!(linear_range_len(1.0, 1.99999999995, 0.1), Ok(10));
        assert_eq!(linear_range_len(1.0, 1.99999, 0.1), Ok(10));
        assert_eq!(linear_range_len(14.0, 14.349999, 0.05), Ok(7));
    }

    /// D5: `start == end` is one point, as `--sweep-config` always allowed. The
    /// GUI refused it.
    #[test]
    fn a_one_point_range_is_one_point() {
        assert_eq!(linear_range_mhz(14.2, 14.2, 0.1), Ok(vec![14.2]));
        // A step wider than the span is one point too.
        assert_eq!(linear_range_mhz(14.2, 14.25, 0.1), Ok(vec![14.2]));
    }

    #[test]
    fn every_refusal_is_its_own_variant() {
        for bad in [f64::NAN, f64::INFINITY, 0.0, -5.0, 1e303] {
            assert!(
                matches!(
                    linear_range_len(bad, 30.0, 0.1),
                    Err(RangeError::StartNotUsable(_))
                ),
                "start {bad}"
            );
        }
        for bad in [f64::NAN, f64::INFINITY, 0.0, -0.1] {
            assert!(
                matches!(
                    linear_range_len(14.0, 30.0, bad),
                    Err(RangeError::StepNotPositive(_))
                ),
                "step {bad}"
            );
        }
        for bad in [f64::NAN, f64::INFINITY] {
            assert!(
                matches!(
                    linear_range_len(14.0, bad, 0.1),
                    Err(RangeError::EndNotFinite(_))
                ),
                "end {bad}"
            );
        }
        assert_eq!(
            linear_range_len(14.4, 14.0, 0.1),
            Err(RangeError::EndBeforeStart {
                start: 14.4,
                end: 14.0
            })
        );
        assert!(matches!(
            linear_range_len(1000.0, 1000.000000000001, 1e-13),
            Err(RangeError::StepBelowResolution { .. })
        ));
    }

    /// FND-316: the ledger's range, `1000 … 1000.000000000001 by 1e-13`, counted
    /// 20 points with duplicates for 11. Its resolution is 8ε·1000.000000000001.
    #[test]
    fn a_step_below_the_resolution_is_refused() {
        let end = 1000.000000000001;
        assert_eq!(
            linear_range_len(1000.0, end, 1e-13),
            Err(RangeError::StepBelowResolution {
                step: 1e-13,
                resolution: 8.0 * f64::EPSILON * end,
                max: end,
            })
        );
        // A wide span too: named for its step, not for its size.
        assert!(matches!(
            linear_range_len(1.0, 1e300, f64::MIN_POSITIVE),
            Err(RangeError::StepBelowResolution { .. })
        ));
    }

    /// The threshold from both sides, on literals. The resolution belongs to the
    /// range's largest frequency, its end: `1000 … 1000.0000000000177` has
    /// resolution 8ε·end = 1.776356839400282e-12 MHz, exact, and at that step it
    /// is 11 points ending on the end. One ulp below (`next_down`) it is refused.
    /// Fails if the factor drifts to 4ε (the refused case is accepted) or to 16ε,
    /// or `<` becomes `<=` (the accepted case is refused).
    #[test]
    fn the_resolution_is_eight_ulp_of_the_frequency() {
        let end = 1000.0000000000177;
        let res = 8.0 * f64::EPSILON * end;
        assert_eq!(res, 1.776356839400282e-12);
        let pts = linear_range_mhz(1000.0, end, res).expect("at the resolution");
        assert_eq!(pts.len(), 11);
        assert!(pts.windows(2).all(|w| w[1] > w[0]), "{pts:?}");
        assert_eq!(pts[10], end);
        assert!(matches!(
            linear_range_len(1000.0, end, res.next_down()),
            Err(RangeError::StepBelowResolution { .. })
        ));
    }

    /// What the resolution buys, over a scan at and above it: points distinct and
    /// increasing, and the last within half a step (plus rounding) of the end,
    /// never a whole point past or short of it. Not `last ≤ end + ½step`: at the
    /// resolution the tolerance term is exactly ½ step, and the span's own
    /// rounding adds to it (Fable measured 0.555 step on ranges like these).
    #[test]
    fn above_the_resolution_the_count_is_the_nearest_grid_point() {
        for start in [1.0, 30.0, 1000.0, 3e5] {
            for mult in [1.0, 1.5, 4.0, 1e3] {
                for n in [1.0, 7.0, 100.0] {
                    for frac in [0.0, 0.25, 0.49, 0.51, 0.75, 0.999] {
                        let step0 = 8.0 * f64::EPSILON * start * mult;
                        let end = start + (n + frac) * step0;
                        let max = end;
                        let step = step0.max(8.0 * f64::EPSILON * max);
                        let pts = linear_range_mhz(start, end, step).expect("above resolution");
                        let last = *pts.last().unwrap();
                        let what = format!("{start} … {end} by {step}");
                        assert!(pts.windows(2).all(|w| w[1] > w[0]), "{what}");
                        assert!(
                            last - end <= 0.5 * step + 4.0 * f64::EPSILON * max,
                            "{what}: last {last}"
                        );
                        assert!(end - last < step, "{what}: last {last}");
                    }
                }
            }
        }
    }

    /// The cap is the `FR` card's: at it is fine, one past it is refused, and so
    /// is a span of a million steps. The count is always finite: a step below the
    /// resolution, which `span/step` could overflow on, is refused first.
    #[test]
    fn the_count_is_capped_at_max_fr_points() {
        let at = (MAX_FR_POINTS - 1) as f64;
        assert_eq!(linear_range_len(1.0, 1.0 + at, 1.0), Ok(MAX_FR_POINTS));
        assert!(matches!(
            linear_range_len(1.0, 1.0 + at + 1.0, 1.0),
            Err(RangeError::TooManyPoints { .. })
        ));
        assert!(matches!(
            linear_range_len(1.0, 30_000.0, 1e-7),
            Err(RangeError::TooManyPoints { .. })
        ));
        assert_eq!(
            linear_range_len(1.0, 1e6, 1.0),
            Err(RangeError::TooManyPoints {
                requested: 1_000_000.0
            })
        );
    }
}
