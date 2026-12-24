// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! Which expansion a Hallén solve is asked for, and which it answered in
//! (FND-504, FND-505).
//!
//! Every frontend passes a [`HallenBasis`] to the Hallén session, and every
//! frontend checks the basis the session solved against the one it asked for,
//! through [`HallenBasis::confirm`], before it prints or returns anything. Only
//! a [`ConfirmedBasis`] has a printable label, so a printer cannot name a basis
//! that did not pass that check.

/// The current expansion of a Hallén solve.
///
/// No `Default`, no `Display`: the default a frontend asks for is the named
/// constant [`DEFAULT_HALLEN_BASIS`], so `grep DEFAULT_HALLEN_BASIS` lists every
/// frontend default, and the printable form is [`ConfirmedBasis::label`] only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HallenBasis {
    /// Piecewise-constant (pulse) current: every Hallén solve before FND-504.
    Pulse,
    /// Piecewise-linear current. Refused on every route in this release.
    Linear,
}

/// What the Hallén solver is asked for when the user names nothing. PR 11 changes
/// this line.
pub const DEFAULT_HALLEN_BASIS: HallenBasis = HallenBasis::Pulse;
/// The basis of the routes that solve in pulse whatever the default is: the
/// sinusoidal solver, the experimental `pulse` and `continuity` solvers, the
/// device, and the execution calibration, which times the device. It does not
/// follow [`DEFAULT_HALLEN_BASIS`]. `nec_accel` cannot name this type.
pub const PULSE_ROUTE_BASIS: HallenBasis = HallenBasis::Pulse;

/// The one place the two names are written.
fn name(b: HallenBasis) -> &'static str {
    match b {
        HallenBasis::Pulse => "pulse",
        HallenBasis::Linear => "linear",
    }
}

impl HallenBasis {
    /// The values `--hallen-basis` and the Python keyword accept, for messages.
    pub const FLAG_ALTERNATION: &'static str = "pulse|linear";

    /// Parse a user-facing value: `pulse` or `linear`; anything else `None`.
    pub fn from_flag(s: &str) -> Option<Self> {
        match s {
            "pulse" => Some(Self::Pulse),
            "linear" => Some(Self::Linear),
            _ => None,
        }
    }

    /// The worker protocol's `solver_config.basis` string: `hallen` for the
    /// pulse basis, as it always was, and `hallen-linear`, which a worker older
    /// than this type refuses. A wire string, not a label.
    pub fn worker_basis(self) -> &'static str {
        match self {
            Self::Pulse => "hallen",
            Self::Linear => "hallen-linear",
        }
    }

    /// The inverse of [`Self::worker_basis`]; any other string is `None`.
    pub fn from_worker_basis(s: &str) -> Option<Self> {
        match s {
            "hallen" => Some(Self::Pulse),
            "hallen-linear" => Some(Self::Linear),
            _ => None,
        }
    }

    /// The output-layer check: the basis a solve answered in must be the one
    /// asked for. The only constructor of [`ConfirmedBasis`].
    pub fn confirm(requested: Self, solved: Self) -> Result<ConfirmedBasis, BasisMismatch> {
        if requested == solved {
            Ok(ConfirmedBasis(solved))
        } else {
            Err(BasisMismatch { requested, solved })
        }
    }
}

/// A basis that went through [`HallenBasis::confirm`]: the only value with a
/// printable label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfirmedBasis(HallenBasis);

impl ConfirmedBasis {
    /// `pulse` or `linear`, as `diag:`, the text report, the JSON record, the
    /// worker reply, the GUI and the bindings print it.
    pub fn label(self) -> &'static str {
        name(self.0)
    }

    /// The confirmed basis.
    pub fn basis(self) -> HallenBasis {
        self.0
    }
}

/// A solve answered in another basis than the one asked for: a frontend or the
/// session dropped the argument. An internal error, never a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BasisMismatch {
    pub requested: HallenBasis,
    pub solved: HallenBasis,
}

impl std::fmt::Display for BasisMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "internal: the {} Hallén basis was asked for and the solve answered in the {} basis (FND-504)",
            name(self.requested),
            name(self.solved)
        )
    }
}

impl std::error::Error for BasisMismatch {}

/// `pulse`/`linear` for an unconfirmed basis, for this crate's own error texts
/// only (a mismatch names both sides, one of which is by definition unconfirmed).
pub(crate) fn error_name(b: HallenBasis) -> &'static str {
    name(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_and_worker_strings_round_trip() {
        for b in [HallenBasis::Pulse, HallenBasis::Linear] {
            let label = HallenBasis::confirm(b, b).unwrap().label();
            assert_eq!(HallenBasis::from_flag(label), Some(b));
            assert_eq!(HallenBasis::from_worker_basis(b.worker_basis()), Some(b));
        }
        assert_eq!(HallenBasis::Pulse.worker_basis(), "hallen");
        assert_eq!(HallenBasis::Linear.worker_basis(), "hallen-linear");
        for bad in ["", "Pulse", "hallen", "sinusoidal", "linear "] {
            assert_eq!(HallenBasis::from_flag(bad), None, "{bad:?}");
        }
        for bad in ["", "pulse", "linear", "hallen-pulse", "sinusoidal"] {
            assert_eq!(HallenBasis::from_worker_basis(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn confirm_passes_equal_bases_and_refuses_unequal_ones() {
        let c = HallenBasis::confirm(HallenBasis::Pulse, HallenBasis::Pulse).unwrap();
        assert_eq!((c.basis(), c.label()), (HallenBasis::Pulse, "pulse"));
        let c = HallenBasis::confirm(HallenBasis::Linear, HallenBasis::Linear).unwrap();
        assert_eq!((c.basis(), c.label()), (HallenBasis::Linear, "linear"));
        assert_eq!(
            HallenBasis::confirm(HallenBasis::Linear, HallenBasis::Pulse),
            Err(BasisMismatch {
                requested: HallenBasis::Linear,
                solved: HallenBasis::Pulse
            })
        );
        assert!(HallenBasis::confirm(HallenBasis::Pulse, HallenBasis::Linear).is_err());
    }

    #[test]
    fn the_mismatch_text_names_both_bases() {
        let e = BasisMismatch {
            requested: HallenBasis::Linear,
            solved: HallenBasis::Pulse,
        };
        assert_eq!(
            e.to_string(),
            "internal: the linear Hallén basis was asked for and the solve answered in the \
             pulse basis (FND-504)"
        );
    }
}
