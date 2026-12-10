// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Turning a solved feedpoint into an impedance, or refusing to.
//!
//! `Z = V/I` needs a non-zero `I`. Six places computed it, and all six had the
//! same fallback:
//!
//! ```text
//! if current.norm() > 1e-60 { v / current } else { v }
//! ```
//!
//! The `else` branch prints the **source voltage** as an impedance. That is not
//! a degraded answer, it is a different quantity wearing the units of the one
//! that was asked for. Measured on `main` before this module, all at exit 0 with
//! no warning:
//!
//! | deck | `I` | reported `Z` |
//! |------|-----|--------------|
//! | plane wave beside a driven source | 0 + j0 | 1.000000 + j0.000000 |
//! | `EX 0 ... 0.0 0.0` (zero amplitude) | 0 + j0 | 0.000000 + j0.000000 |
//! | `FR ... 1e-300` | 0 + j0 | 1.000000 + j0.000000 |
//!
//! The first two are FND-050 and FND-058; the third is the residue #417 could
//! not reach, because `1e-300` is finite and positive and only *underflows* once
//! the matrix is built.
//!
//! **`NaN` is a separate answer from zero.** `current.norm() > 1e-60` is false
//! for `NaN` too, so a diverged solve took the same branch and got the same
//! sentence — "the current is zero" is the wrong thing to say about a solve that
//! did not converge. The two are distinguished here.

use nec_model::card::FeedpointRole;
use num_complex::Complex64;

/// Below this magnitude a feedpoint current is treated as no current at all.
///
/// One named constant because there were six literals and a seventh convention
/// (`1e-30`) in the GPU tests. A driven feedpoint at 1 V would need |Z| > 10^60 Ω
/// to trip this falsely, so it separates an exact-zero right-hand side from any
/// current a real antenna carries.
pub const MIN_FEEDPOINT_CURRENT: f64 = 1e-60;

/// The driving voltage at one feedpoint, or `None` if this caller cannot say.
///
/// One function because the answer depends on the DRIVE, and that dependence was
/// being re-decided per caller. The CLI knew a current source is priced from its
/// solved port voltage; `feedpoint_input_power` did not, and used the delta-gap
/// expression for every drive. On an `EX 4` deck the excitation vector is all
/// zeros — `apply_ex` returns early for a current source without ever writing
/// `v` — so the shared producer computed `P_in = 0.0` exactly, `gain_correction_db`
/// declined on its `input_power <= 0.0` guard, and the GUI's `unwrap_or(0.0)`
/// reported directivity as gain: 6.34 dBi where the CLI says 0.56 (FND-114).
///
/// **`None` for a current source without a port voltage is deliberate, and is not
/// the same as zero.** The obvious fallback — use the delta-gap expression anyway
/// — is precisely the bug above, kept alive for the next caller that forgets to
/// thread the port through. A caller that cannot supply it must decline the
/// feedpoint, so the failure mode is a missing correction rather than a wrong
/// number laundered through a plausible-looking formula.
pub fn feedpoint_drive_voltage(
    role: FeedpointRole,
    seg_length: f64,
    v_at_feed: Complex64,
    port_voltage: Option<Complex64>,
) -> Option<Complex64> {
    match role {
        FeedpointRole::CurrentSource => port_voltage,
        _ => Some(v_at_feed * seg_length),
    }
}

/// A solved current vector that is not a number.
///
/// Reported by [`check_currents_finite`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NonFiniteCurrents {
    /// Index of the first segment whose current is not finite.
    pub first_bad: usize,
    /// How many segments were solved for.
    pub total: usize,
}

impl std::fmt::Display for NonFiniteCurrents {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (i, n) = (self.first_bad, self.total);
        write!(
            f,
            "the solve did not converge: segment {i} of {n} has a current that is \
             not a finite number, so everything derived from it — impedance, \
             pattern, gain — would be meaningless"
        )
    }
}

impl std::error::Error for NonFiniteCurrents {}

/// Refuse a solved current vector that contains a non-finite entry.
///
/// [`FeedpointError::NonFiniteCurrent`] guards the same thing, but only at the
/// feedpoint, and therefore only on decks that HAVE one. A plane-wave receive
/// deck has none, so a fully diverged solve printed 51 rows of `NaN NaN NaN NaN`
/// and exited 0 — while the identical deck with `EX 0` instead of `EX 1` exited 1
/// with the right diagnostic. The guard existed and the sibling path had none
/// (FND-126).
///
/// This is the shared check, deliberately a free function rather than a hook
/// inside one solver: the CLI's GPU-resident arm and its receive-pattern sweep
/// exist precisely because they bypass the session entry points, so there is no
/// single choke point that covers everything. One implementation, called at every
/// site that produces currents, is the honest shape.
pub fn check_currents_finite(currents: &[Complex64]) -> Result<(), NonFiniteCurrents> {
    match currents
        .iter()
        .position(|c| !c.re.is_finite() || !c.im.is_finite())
    {
        Some(first_bad) => Err(NonFiniteCurrents {
            first_bad,
            total: currents.len(),
        }),
        None => Ok(()),
    }
}

/// Why a feedpoint has no impedance to report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedpointError {
    /// The current is zero, so `V/I` is undefined. Not an approximation to
    /// recover from: there is no impedance, and the source voltage is not one.
    NoCurrent { tag: usize, seg: usize },
    /// The solve produced a non-finite current. Distinct from zero because the
    /// cause and the remedy differ — this is a failed solve, not a null port.
    NonFiniteCurrent { tag: usize, seg: usize },
    /// A finite current, but `V/I` is not a finite number: a non-finite drive
    /// voltage, a quotient beyond f64 (a huge port voltage over a small current),
    /// or a current so large that `|I|²` overflows, where the division would give
    /// exactly `0` — a finite wrong answer (FND-429). The worker's FND-117
    /// sentence, so every frontend refuses this value in the same words.
    NonFiniteImpedance { tag: usize, seg: usize },
}

impl FeedpointError {
    /// True for the failed-solve kinds (a non-finite current or impedance), as
    /// against a port with no current: the worker reports these as a solve that
    /// did not converge (FND-117), not as an unsupported deck.
    pub fn is_non_finite(&self) -> bool {
        matches!(
            self,
            Self::NonFiniteCurrent { .. } | Self::NonFiniteImpedance { .. }
        )
    }
}

impl std::fmt::Display for FeedpointError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoCurrent { tag, seg } => write!(
                f,
                "no current flows at the feedpoint (tag {tag}, segment {seg}), so it has \
                 no impedance: Z = V/I is undefined at I = 0. A common cause is a \
                 frequency so small the solve underflows"
            ),
            Self::NonFiniteCurrent { tag, seg } => write!(
                f,
                "the solved current at the feedpoint (tag {tag}, segment {seg}) is not a \
                 finite number, so the solve did not converge and its impedance would be \
                 meaningless"
            ),
            Self::NonFiniteImpedance { tag, seg } => write!(
                f,
                "the solve produced a non-finite feedpoint impedance at tag {tag} segment \
                 {seg}, so it did not converge and the impedance would be meaningless"
            ),
        }
    }
}

/// `Z = V/I`, or why there is none.
///
/// Used for both families: the delta-gap case divides the source voltage by the
/// solved current, and the current-source case divides the solved port voltage by
/// the impressed current. They are the same division and had the same defect, so
/// they get the same seam.
pub fn feedpoint_impedance(
    v: Complex64,
    i: Complex64,
    tag: usize,
    seg: usize,
) -> Result<Complex64, FeedpointError> {
    if !i.re.is_finite() || !i.im.is_finite() {
        return Err(FeedpointError::NonFiniteCurrent { tag, seg });
    }
    if i.norm() <= MIN_FEEDPOINT_CURRENT {
        return Err(FeedpointError::NoCurrent { tag, seg });
    }
    // num-complex divides by `|I|²` directly: past |I| ≈ 1.3e154 that is infinite
    // and `V/I` comes out exactly 0, finite and wrong (FND-429).
    if !i.norm_sqr().is_finite() {
        return Err(FeedpointError::NonFiniteImpedance { tag, seg });
    }
    finite_impedance(v / i, tag, seg)
}

/// `z`, or [`FeedpointError::NonFiniteImpedance`] when either part is not finite.
///
/// The check [`feedpoint_impedance`] ends with, public so a caller that adds to
/// the priced `Z` afterwards (the CLI's Sommerfeld correction) asks the same
/// question of the sum, in the same words (FND-429).
pub fn finite_impedance(z: Complex64, tag: usize, seg: usize) -> Result<Complex64, FeedpointError> {
    if z.re.is_finite() && z.im.is_finite() {
        Ok(z)
    } else {
        Err(FeedpointError::NonFiniteImpedance { tag, seg })
    }
}

/// What drives one segment, and what it carries: the pricing loop's first half,
/// before any division. [`feed_drives`] makes it; [`price_feedpoints`] adds `Z`.
#[derive(Debug, Clone, PartialEq)]
pub struct FeedDrive {
    /// The global segment index of the driven segment.
    pub idx: usize,
    /// The resolved segment's own tag, not the card's (a tag-0 card names an
    /// absolute segment number, FND-282).
    pub tag: usize,
    /// The resolved segment's index within its wire.
    pub seg: usize,
    /// [`FeedpointRole::DeltaGap`] or [`FeedpointRole::CurrentSource`].
    pub role: FeedpointRole,
    /// The drive voltage through [`feedpoint_drive_voltage`]; `None` for a current
    /// source whose port voltage the caller could not supply.
    pub v: Option<Complex64>,
    /// The solved current at the segment, as the caller passed it.
    pub current: Complex64,
}

/// One entry per driven segment, in deck order (FND-305): the one walk of
/// `driven_segments` + [`feedpoint_drive_voltage`] that every pricing site had
/// copied. A segment beyond `v_vec` or `currents` is skipped, as the far-field
/// producer always did; the solvers hand over vectors as long as `segs`.
///
/// `currents` is what the source delivers at the segment — for a delta gap the
/// wire current plus any TL/NT branch in parallel (FND-123); for a current source
/// the solved current, which the constraint holds at the impressed one.
pub fn feed_drives(
    deck: &nec_model::deck::NecDeck,
    segs: &[crate::Segment],
    v_vec: &[Complex64],
    currents: &[Complex64],
    port_voltage: Option<Complex64>,
) -> Result<Vec<FeedDrive>, crate::ExcitationError> {
    let driven = crate::driven_segments(deck, segs)?;
    Ok(driven
        .iter()
        .filter(|d| d.idx < v_vec.len() && d.idx < currents.len() && d.idx < segs.len())
        .map(|d| FeedDrive {
            idx: d.idx,
            tag: segs[d.idx].tag as usize,
            seg: segs[d.idx].tag_index as usize,
            role: d.role,
            v: feedpoint_drive_voltage(d.role, segs[d.idx].length, v_vec[d.idx], port_voltage),
            current: currents[d.idx],
        })
        .collect())
}

/// The real power one port accepts, `½·Re(V·I*)` — the one formula, so the
/// per-port rows, the net sum and the radiation-efficiency reference cannot
/// differ in sign or factor.
pub fn accepted_power_w(v: Complex64, current: Complex64) -> f64 {
    0.5 * (v * current.conj()).re
}

/// One priced feedpoint: [`FeedDrive`] with its voltage resolved and `Z = V/I`.
#[derive(Debug, Clone, PartialEq)]
pub struct PricedFeed {
    pub idx: usize,
    /// The resolved segment's tag and index within its wire (FND-282).
    pub tag: usize,
    pub seg: usize,
    pub role: FeedpointRole,
    pub v: Complex64,
    pub current: Complex64,
    pub z: Complex64,
}

impl PricedFeed {
    /// `½·Re(V·I*)`: what this port accepts. May be negative for one port of a
    /// phased array (FND-330).
    pub fn power_w(&self) -> f64 {
        accepted_power_w(self.v, self.current)
    }
}

/// `Σ ½·Re(V·I*)` over priced feeds: the net power the driven ports accept, which
/// is what passivity constrains (FND-330).
pub fn net_input_power_w(feeds: &[PricedFeed]) -> f64 {
    feeds.iter().map(PricedFeed::power_w).sum()
}

/// Why [`price_feed`] priced no impedance. Typed so the worker can tell a failed
/// solve ([`FeedpointError::is_non_finite`]) from a deck it cannot price (FND-429).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PriceError {
    /// A current source whose port voltage the caller could not supply.
    NoPortVoltage,
    /// The division refused it.
    Feedpoint(FeedpointError),
}

impl std::fmt::Display for PriceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoPortVoltage => f.write_str("a current source without a solved port voltage"),
            Self::Feedpoint(e) => e.fmt(f),
        }
    }
}

/// One drive priced: its voltage resolved and `Z = V/I`, or the reason it has
/// none. `missing_port_voltage` is asked for a current source whose port voltage
/// the caller did not supply; `None` from it refuses, which is every caller but
/// the CLI's retained pulse path (FND-130).
pub fn price_feed(
    d: &FeedDrive,
    mut missing_port_voltage: impl FnMut(&FeedDrive) -> Option<Complex64>,
) -> Result<PricedFeed, PriceError> {
    let v =
        d.v.or_else(|| missing_port_voltage(d))
            .ok_or(PriceError::NoPortVoltage)?;
    let z = feedpoint_impedance(v, d.current, d.tag, d.seg).map_err(PriceError::Feedpoint)?;
    Ok(PricedFeed {
        idx: d.idx,
        tag: d.tag,
        seg: d.seg,
        role: d.role,
        v,
        current: d.current,
        z,
    })
}

/// Every driven segment priced, in deck order: the loop the CLI, `fnec_py`, the
/// GUI and the worker each wrote their own copy of.
///
/// A zero or non-finite current is refused by name through
/// [`feedpoint_impedance`], with the RESOLVED segment's tag and index — the CLI
/// used to name the card's own, which for a tag-0 card is an absolute segment
/// number. See [`price_feed`] for `missing_port_voltage`.
pub fn price_feedpoints(
    deck: &nec_model::deck::NecDeck,
    segs: &[crate::Segment],
    v_vec: &[Complex64],
    currents: &[Complex64],
    port_voltage: Option<Complex64>,
    mut missing_port_voltage: impl FnMut(&FeedDrive) -> Option<Complex64>,
) -> Result<Vec<PricedFeed>, String> {
    feed_drives(deck, segs, v_vec, currents, port_voltage)
        .map_err(|e| e.to_string())?
        .iter()
        .map(|d| price_feed(d, &mut missing_port_voltage).map_err(|e| e.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ordinary_feedpoint_divides() {
        let z = feedpoint_impedance(Complex64::new(1.0, 0.0), Complex64::new(0.01, 0.0), 1, 11)
            .expect("a real feedpoint");
        assert!((z.re - 100.0).abs() < 1e-9, "{z}");
    }

    #[test]
    fn a_zero_current_has_no_impedance_rather_than_the_source_voltage() {
        let e = feedpoint_impedance(Complex64::new(1.0, 0.0), Complex64::new(0.0, 0.0), 1, 26)
            .expect_err("zero current defines no impedance");
        assert_eq!(e, FeedpointError::NoCurrent { tag: 1, seg: 26 });
        // The message must name the port: a deck can have several.
        assert!(e.to_string().contains("tag 1") && e.to_string().contains("segment 26"));
    }

    /// FND-429: a finite current whose quotient is not finite is refused, and so is
    /// a current so large that `|I|²` overflows, where the division gives exactly 0.
    #[test]
    fn a_non_finite_impedance_is_refused_at_the_division() {
        let c = Complex64::new;
        let cases = [
            ("overflowing quotient", c(1e308, 0.0), c(1e-50, 0.0)),
            ("NaN voltage", c(f64::NAN, 0.0), c(0.01, 0.0)),
            ("infinite voltage", c(f64::INFINITY, 0.0), c(0.01, 0.0)),
            ("|I|² overflows", c(1.0, 0.0), c(1e200, 0.0)),
        ];
        for (name, v, i) in cases {
            let e = feedpoint_impedance(v, i, 1, 26).expect_err(name);
            assert_eq!(
                e,
                FeedpointError::NonFiniteImpedance { tag: 1, seg: 26 },
                "{name}"
            );
            assert!(e.is_non_finite(), "{name}");
            assert!(e
                .to_string()
                .contains("non-finite feedpoint impedance at tag 1 segment 26"));
        }
        // The edges stay answers: a large finite quotient, a large finite current.
        assert!(feedpoint_impedance(c(1e250, 0.0), c(1e-50, 0.0), 1, 26).is_ok());
        assert!(feedpoint_impedance(c(1.0, 0.0), c(1e150, 0.0), 1, 26).is_ok());
        assert!(!FeedpointError::NoCurrent { tag: 1, seg: 26 }.is_non_finite());
        assert!(FeedpointError::NonFiniteCurrent { tag: 1, seg: 26 }.is_non_finite());
        // The check the CLI asks of a corrected sum.
        assert!(finite_impedance(c(50.0, f64::INFINITY), 2, 3).is_err());
        assert_eq!(finite_impedance(c(50.0, 1.0), 2, 3), Ok(c(50.0, 1.0)));
    }

    /// `NaN` fails every comparison, so it took the zero branch and earned the
    /// zero sentence. The cause and the remedy are different.
    #[test]
    fn a_non_finite_current_is_not_reported_as_no_current() {
        let e = feedpoint_impedance(
            Complex64::new(1.0, 0.0),
            Complex64::new(f64::NAN, 0.0),
            1,
            11,
        )
        .expect_err("NaN is not an impedance");
        assert_eq!(e, FeedpointError::NonFiniteCurrent { tag: 1, seg: 11 });
        assert!(e.to_string().contains("did not converge"), "{e}");
    }

    /// The threshold must not refuse a current a real antenna could carry.
    #[test]
    fn a_tiny_but_physical_current_still_divides() {
        // 1 uA at 1 V is |Z| = 1e6 ohm — extreme, and nowhere near the threshold.
        assert!(
            feedpoint_impedance(Complex64::new(1.0, 0.0), Complex64::new(1e-6, 0.0), 1, 11).is_ok()
        );
    }

    // --- price_feedpoints: one table for the walk every frontend shared ------

    fn deck_and_segs(src: &str) -> (nec_model::deck::NecDeck, Vec<crate::Segment>) {
        let deck = nec_parser::parse(src).expect("parse").deck;
        let segs = crate::build_geometry(&deck).expect("geometry");
        (deck, segs)
    }

    fn c(re: f64, im: f64) -> Complex64 {
        Complex64::new(re, im)
    }

    /// Two wires of 11 segments: tag 1 is segments 0..11, tag 2 is 11..22.
    const TWO_WIRES: &str = "GW 1 11 0 0 -2.5 0 0 2.5 0.001\nGW 2 11 2 0 -2.5 2 0 2.5 0.001\nGE\n";

    /// The index of `(tag, seg)`: the mesh splits a free end in thirds (FND-227),
    /// so segment 6 of an 11-segment wire is not index 5.
    fn at(segs: &[crate::Segment], tag: u32, seg: u32) -> usize {
        crate::find_deck_segment(segs, tag, seg).expect("a segment of the deck")
    }

    /// A voltage vector with `volts` over the segment's length at `idx`.
    fn volts_at(segs: &[crate::Segment], idx: usize, volts: Complex64) -> Vec<Complex64> {
        let mut v = vec![c(0.0, 0.0); segs.len()];
        v[idx] = volts / segs[idx].length;
        v
    }

    #[test]
    fn two_delta_gaps_are_two_feeds_in_deck_order() {
        let (deck, segs) =
            deck_and_segs(&format!("{TWO_WIRES}EX 0 2 6 0 0 1\nEX 0 1 6 0 1 0\nEN\n"));
        let (a, b) = (at(&segs, 1, 6), at(&segs, 2, 6));
        let mut v = volts_at(&segs, b, c(0.0, 1.0));
        v[a] = c(1.0, 0.0) / segs[a].length;
        let mut i = vec![c(0.0, 0.0); segs.len()];
        i[a] = c(0.01, -0.002);
        i[b] = c(0.02, 0.004);
        let feeds = price_feedpoints(&deck, &segs, &v, &i, None, |_| None).expect("priced");
        // Deck order is the cards' order, not the segments': tag 2 first.
        assert_eq!(
            feeds.iter().map(|f| (f.tag, f.seg)).collect::<Vec<_>>(),
            [(2, 6), (1, 6)]
        );
        assert!((feeds[0].z - c(0.0, 1.0) / c(0.02, 0.004)).norm() < 1e-12);
        assert!((feeds[1].z - c(1.0, 0.0) / c(0.01, -0.002)).norm() < 1e-12);
        let net = net_input_power_w(&feeds);
        let want =
            0.5 * (c(0.0, 1.0) * c(0.02, -0.004)).re + 0.5 * (c(1.0, 0.0) * c(0.01, 0.002)).re;
        assert!((net - want).abs() < 1e-15, "{net} vs {want}");
    }

    /// FND-305: two `EX` cards on one segment are one feed, driven as the last.
    #[test]
    fn two_cards_on_one_segment_are_one_feed() {
        let (deck, segs) = deck_and_segs(&format!(
            "{TWO_WIRES}EX 0 1 6 0 1 0\nEX 0 1 6 0 0.5 0\nEN\n"
        ));
        let a = at(&segs, 1, 6);
        let v = volts_at(&segs, a, c(0.5, 0.0));
        let mut i = vec![c(0.0, 0.0); segs.len()];
        i[a] = c(0.01, 0.0);
        let feeds = price_feedpoints(&deck, &segs, &v, &i, None, |_| None).expect("priced");
        assert_eq!(feeds.len(), 1);
        assert!((feeds[0].z.re - 50.0).abs() < 1e-9);
    }

    /// A current source is priced from the port voltage over the held current,
    /// and with no port voltage it is refused, not priced as a delta gap.
    #[test]
    fn a_current_source_needs_its_port_voltage() {
        let (deck, segs) = deck_and_segs(&format!("{TWO_WIRES}EX 4 1 6 0 1 0\nEN\n"));
        let a = at(&segs, 1, 6);
        let v = vec![c(0.0, 0.0); segs.len()];
        let mut i = vec![c(0.0, 0.0); segs.len()];
        i[a] = c(1.0, 0.0);
        let feeds = price_feedpoints(&deck, &segs, &v, &i, Some(c(80.0, 45.0)), |_| None)
            .expect("priced from the port voltage");
        assert!((feeds[0].z - c(80.0, 45.0)).norm() < 1e-12);
        assert_eq!(feeds[0].role, FeedpointRole::CurrentSource);
        let e = price_feedpoints(&deck, &segs, &v, &i, None, |_| None).expect_err("no port");
        assert!(e.contains("without a solved port voltage"), "{e}");
        // The caller's own answer for that case (the CLI's retained pulse path).
        let f = price_feedpoints(&deck, &segs, &v, &i, None, |_| Some(c(3.0, 0.0)))
            .expect("the fallback prices it");
        assert!((f[0].z - c(3.0, 0.0)).norm() < 1e-12);
    }

    /// FND-282: a tag-0 card names an absolute segment (the second wire's segment
    /// 6 here, whatever the mesh makes its number), and a refused feed names the
    /// segment the card RESOLVED to, not the card's own `tag 0`.
    #[test]
    fn a_tag_0_card_is_named_by_its_resolved_segment() {
        let (deck0, segs) = deck_and_segs(&format!("{TWO_WIRES}EX 0 2 6 0 1 0\nEN\n"));
        let abs = segs[at(&segs, 2, 6)].abs_index;
        drop(deck0);
        let (deck, segs) = deck_and_segs(&format!("{TWO_WIRES}EX 0 0 {abs} 0 1 0\nEN\n"));
        let b = at(&segs, 2, 6);
        let v = volts_at(&segs, b, c(1.0, 0.0));
        let zero = vec![c(0.0, 0.0); segs.len()];
        let e = price_feedpoints(&deck, &segs, &v, &zero, None, |_| None).expect_err("I = 0");
        assert!(e.contains("tag 2") && e.contains("segment 6"), "{e}");
        assert!(!e.contains("tag 0"), "{e}");
    }

    /// A plane wave beside a source is not a feed: no row, no tag/segment
    /// borrowed from its NTHETA/NPHI.
    #[test]
    fn a_plane_wave_is_not_a_feed() {
        let (deck, segs) = deck_and_segs(&format!(
            "{TWO_WIRES}EX 1 1 0 0 90 0 0 0 0\nEX 0 2 6 0 1 0\nEN\n"
        ));
        let b = at(&segs, 2, 6);
        let v = volts_at(&segs, b, c(1.0, 0.0));
        let mut i = vec![c(0.0, 0.0); segs.len()];
        i[b] = c(0.02, 0.0);
        let feeds = price_feedpoints(&deck, &segs, &v, &i, None, |_| None).expect("priced");
        assert_eq!(
            feeds.iter().map(|f| (f.tag, f.seg)).collect::<Vec<_>>(),
            [(2, 6)]
        );
    }

    /// A non-first feed with no current refuses the whole walk, by name.
    #[test]
    fn a_second_feed_with_no_current_is_refused_by_name() {
        let (deck, segs) =
            deck_and_segs(&format!("{TWO_WIRES}EX 0 1 6 0 1 0\nEX 0 2 6 0 1 0\nEN\n"));
        let (a, b) = (at(&segs, 1, 6), at(&segs, 2, 6));
        let mut v = volts_at(&segs, a, c(1.0, 0.0));
        v[b] = c(1.0, 0.0) / segs[b].length;
        let mut i = vec![c(0.0, 0.0); segs.len()];
        i[a] = c(0.01, 0.0);
        let e = price_feedpoints(&deck, &segs, &v, &i, None, |_| None).expect_err("I = 0");
        assert!(e.contains("tag 2") && e.contains("segment 6"), "{e}");
    }
}
