//! Stable report-format helpers shared by frontends.
//!
//! The primary public surface is [`ReportInput`], which accepts already-solved
//! numerical results plus optional operator tables and radiation-pattern rows.
//! [`render_text_report`] renders those inputs into the versioned text contract
//! currently used by the CLI (`FORMAT_VERSION 1`).
//!
//! This crate intentionally owns report formatting only. It does not solve,
//! postprocess, or discover data on its own; callers provide structured rows so
//! future frontends can share the same report contract without duplicating the
//! formatting rules ad hoc.
//!
// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

use num_complex::Complex64;

pub mod fortran;
pub mod nec2d;
pub mod sweep;

pub use sweep::{
    input_impedance_table, render_sweep_sections, InputImpedanceNorm, InputImpedanceOutcome,
    InputImpedanceRequest, InputImpedanceTable, SweepFeed, SweepPoint, SweepSections,
};

/// One row in the segment current distribution table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurrentRow {
    pub tag: usize,
    pub seg: usize,
    pub current: Complex64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FeedpointRow {
    pub tag: usize,
    pub seg: usize,
    pub v_source: Complex64,
    pub current: Complex64,
    pub z_in: Complex64,
}

/// One row in the source-definition table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SourceRow {
    pub excitation_type: u32,
    pub tag: u32,
    pub seg: u32,
    pub i4: u32,
    pub voltage_real: f64,
    pub voltage_imag: f64,
}

/// One row in the load-definition table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoadRow {
    pub load_type: i32,
    pub tag: u32,
    pub seg_first: u32,
    pub seg_last: u32,
    pub f1: f64,
    pub f2: f64,
    pub f3: f64,
}

/// One row in the radiation-pattern table (one (θ, φ) point).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PatternRow {
    /// Zenith angle θ in degrees (0 = +z axis).
    pub theta_deg: f64,
    /// Azimuth angle φ in degrees.
    pub phi_deg: f64,
    /// Total directivity (dBi).
    pub gain_total_dbi: f64,
    /// Theta-polarised (vertical) component directivity (dBi).
    pub gain_theta_dbi: f64,
    /// Phi-polarised (horizontal) component directivity (dBi).
    pub gain_phi_dbi: f64,
    /// Polarization axial ratio in NEC-2's signed convention: minor over major
    /// axis in `[-1, 1]`, 0 linear, ±1 circular, the sign the rotation sense.
    pub axial_ratio: f64,
    /// `(R·E_θ, R·E_φ)` in volts, as NEC-2 prints them (`e^{-jkR}` dropped);
    /// `None` when the pattern was computed where the fields are not kept (the
    /// GPU pattern path returns gains only).
    pub e_field: Option<(Complex64, Complex64)>,
    /// The polarization ellipse NEC-2 prints beside the fields, from the same
    /// fields; `None` exactly when `e_field` is.
    pub ellipse: Option<Ellipse>,
}

/// A pattern point's polarization ellipse as NEC-2 prints it (PAR-011).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ellipse {
    /// Minor over major axis, in `[0, 1]`.
    pub axial_ratio: f64,
    /// The major axis's angle from the θ direction, degrees.
    pub tilt_deg: f64,
    pub sense: Sense,
}

/// NEC-2's rotation sense of a polarization ellipse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sense {
    /// No field: NEC-2 prints a blank.
    None,
    Linear,
    Right,
    Left,
}

/// One row of an incident-plane-wave receive pattern (PH9-CHK-001): the antenna's
/// normalized response as a function of the wave's arrival direction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReceivePatternRow {
    /// Incidence zenith angle θ in degrees.
    pub theta_deg: f64,
    /// Incidence azimuth angle φ in degrees.
    pub phi_deg: f64,
    /// Normalized receive response in dB (0 dB at the sweep's peak). Derived from
    /// the peak induced current, which tracks the transmit gain pattern by
    /// reciprocity.
    pub response_db: f64,
}

/// One row of a near electric-field table: the complex `E = (Ex, Ey, Ez)` (V/m)
/// at an observation point (metres). PH9-CHK-004.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NearFieldRow {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub ex: Complex64,
    pub ey: Complex64,
    pub ez: Complex64,
}

/// One row of a near magnetic-field table: the complex `H = (Hx, Hy, Hz)` (A/m)
/// at an observation point (metres). PH9-CHK-004.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NearHFieldRow {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub hx: Complex64,
    pub hy: Complex64,
    pub hz: Complex64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReportInput<'a> {
    pub solver_mode: &'a str,
    pub pulse_rhs: &'a str,
    /// A caveat that must travel with the result itself, not only on stderr —
    /// printed as a `CAVEAT` header line. `None` for validated solvers, so their
    /// output is unchanged.
    pub caveat: Option<&'a str>,
    /// The build that produced the result — `0.23.0 (16a7d56c1d2e)`, a commit
    /// with `-dirty` or `(unknown)` — printed as an `FNEC_BUILD` line, so a
    /// figure quoted from the report names its binary (FND-264). Printed last, as
    /// its own section, so every earlier line keeps its position. `None` omits it.
    pub build: Option<&'a str>,
    /// The Hallén basis the solve answered in, confirmed against the one asked
    /// for — `pulse` or `linear` — printed as a one-line `HALLEN_BASIS` section
    /// immediately before `FNEC_BUILD`, so no earlier line moves (FND-504).
    /// `None` for a solver with no Hallén basis (pulse, continuity, MPIE), and
    /// then omitted.
    pub hallen_basis: Option<&'a str>,
    /// How a real ground was solved — `sommerfeld-applied`, `rcm`, … — printed as a
    /// one-line `GROUND_SOLVER` section after the basis (FND-526). `None` without a
    /// real ground, and then omitted.
    pub ground_solver: Option<&'a str>,
    pub frequency_hz: f64,
    pub rows: &'a [FeedpointRow],
    /// Source-definition table captured from EX cards.
    pub source_table: &'a [SourceRow],
    /// Load-definition table captured from LD cards.
    pub load_table: &'a [LoadRow],
    /// Segment current distribution table.  When non-empty, appended after the
    /// feedpoint section as `CURRENTS / TAG SEG I_RE I_IM I_MAG I_PHASE` rows.
    pub current_table: &'a [CurrentRow],
    /// Radiation-pattern table.  When non-empty, appended after the currents
    /// section as `RADIATION_PATTERN / THETA PHI GAIN_DB GAIN_V_DB GAIN_H_DB AXIAL_RATIO` rows.
    pub pattern_table: &'a [PatternRow],
    /// Incident-plane-wave receive pattern.  When non-empty, appended as
    /// `RECEIVE_PATTERN / THETA PHI RESPONSE_DB` rows (PH9-CHK-001).
    pub receive_pattern_table: &'a [ReceivePatternRow],
    /// Near electric-field table.  When non-empty, appended as
    /// `NEAR_FIELD / X Y Z EX_RE EX_IM EY_RE EY_IM EZ_RE EZ_IM` rows (PH9-CHK-004).
    pub near_field_table: &'a [NearFieldRow],
    /// Near magnetic-field table.  When non-empty, appended as
    /// `NEAR_H_FIELD / X Y Z HX_RE HX_IM HY_RE HY_IM HZ_RE HZ_IM` rows (PH9-CHK-004).
    pub near_h_field_table: &'a [NearHFieldRow],
    /// When true (RP `XNDA` X-digit set), a `NORMALIZED_PATTERN /
    /// THETA PHI GAIN_NORM_DB` section — the total gain relative to the pattern
    /// peak — is emitted from `pattern_table` (PH9-CHK-004).
    pub normalize_pattern: bool,
    /// When set (RP `XNDA` A-digit), an `AVERAGE_POWER_GAIN <value>` line — the
    /// solid-angle-weighted mean gain over the pattern region — is emitted
    /// (PH9-CHK-004).
    pub avg_power_gain: Option<f64>,
}

/// One frequency point's result, owned: the tables [`ReportInput`] borrows.
///
/// The solve returns this rather than rendered text, so that each output format
/// prints the same tables (PAR-011: the NEC-2D writer transcribes what the text
/// report prints, and must not compute a second answer of its own).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PointReport {
    pub solver_mode: String,
    pub pulse_rhs: String,
    pub caveat: Option<String>,
    pub frequency_hz: f64,
    pub rows: Vec<FeedpointRow>,
    pub source_table: Vec<SourceRow>,
    pub load_table: Vec<LoadRow>,
    pub current_table: Vec<CurrentRow>,
    pub pattern_table: Vec<PatternRow>,
    pub receive_pattern_table: Vec<ReceivePatternRow>,
    pub near_field_table: Vec<NearFieldRow>,
    pub near_h_field_table: Vec<NearHFieldRow>,
    pub normalize_pattern: bool,
    pub avg_power_gain: Option<f64>,
    /// NEC-2's power budget; `None` when nothing is driven (a receive deck).
    pub power_budget: Option<PowerBudget>,
    /// [`ReportInput::hallen_basis`].
    pub hallen_basis: Option<&'static str>,
    /// [`ReportInput::ground_solver`].
    pub ground_solver: Option<&'static str>,
}

/// One frequency point's power budget as NEC-2 reports it (PAR-011): watts,
/// peak amplitudes. NEC-2 takes the radiated power as the input less the losses,
/// not as a pattern integral.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PowerBudget {
    pub input_w: f64,
    /// The power the series loads dissipate, `½·Σ|Iₙ|²·Re Zₙ`.
    pub structure_loss_w: f64,
    /// The power networks and transmission lines dissipate, or `None` where fnec
    /// does not separate it (a deck with `NT` or `TL`).
    pub network_loss_w: Option<f64>,
}

impl PowerBudget {
    /// The input less both losses, when both are known.
    pub fn radiated_w(&self) -> Option<f64> {
        self.network_loss_w
            .map(|net| self.input_w - self.structure_loss_w - net)
    }

    /// The radiated power over the input, in percent.
    pub fn efficiency_pct(&self) -> Option<f64> {
        self.radiated_w().map(|rad| 100.0 * rad / self.input_w)
    }
}

impl PointReport {
    /// The borrowed view the text renderer reads.
    pub fn as_input(&self) -> ReportInput<'_> {
        ReportInput {
            solver_mode: &self.solver_mode,
            pulse_rhs: &self.pulse_rhs,
            caveat: self.caveat.as_deref(),
            build: None,
            hallen_basis: self.hallen_basis,
            ground_solver: self.ground_solver,
            frequency_hz: self.frequency_hz,
            rows: &self.rows,
            source_table: &self.source_table,
            load_table: &self.load_table,
            current_table: &self.current_table,
            pattern_table: &self.pattern_table,
            receive_pattern_table: &self.receive_pattern_table,
            near_field_table: &self.near_field_table,
            near_h_field_table: &self.near_h_field_table,
            normalize_pattern: self.normalize_pattern,
            avg_power_gain: self.avg_power_gain,
        }
    }
}

/// **Extension point EP-2 — feedpoint result filter.**
///
/// Implementors receive the slice of [`FeedpointRow`] values computed for a
/// single frequency point and return a filtered or transformed
/// `Vec<FeedpointRow>`.  The hook runs after solve and before report
/// rendering, so it cannot affect solver behaviour.
///
/// # Safety model
///
/// Implementations are plain in-process Rust.  All values passed through
/// `rows` are plain numeric data; no network, filesystem, or FFI access is
/// reachable through this interface.
///
/// # Example
///
/// ```
/// use nec_report::{ResultFilter, FeedpointRow};
/// use num_complex::Complex64;
///
/// struct DropHighImpedance { threshold_ohms: f64 }
///
/// impl ResultFilter for DropHighImpedance {
///     fn filter(&self, rows: &[FeedpointRow]) -> Vec<FeedpointRow> {
///         rows.iter()
///             .filter(|r| r.z_in.re.abs() < self.threshold_ohms)
///             .copied()
///             .collect()
///     }
/// }
///
/// let row = FeedpointRow {
///     tag: 1, seg: 1,
///     v_source: Complex64::new(1.0, 0.0),
///     current: Complex64::new(0.01, 0.0),
///     z_in: Complex64::new(50.0, 0.0),
/// };
/// let f = DropHighImpedance { threshold_ohms: 200.0 };
/// assert_eq!(f.filter(&[row]).len(), 1);
///
/// let big = FeedpointRow { z_in: Complex64::new(300.0, 0.0), ..row };
/// assert_eq!(f.filter(&[big]).len(), 0);
/// ```
pub trait ResultFilter {
    /// Returns a filtered or transformed copy of `rows`.  The original
    /// report pipeline is unaffected; callers may discard the result.
    fn filter(&self, rows: &[FeedpointRow]) -> Vec<FeedpointRow>;
}

/// **Extension point EP-3 — custom report section.**
///
/// Implementors produce an arbitrary text block that is appended verbatim
/// after the standard sections in the report output.  The section name and
/// content are entirely under the implementor's control.
///
/// # Safety model
///
/// Implementations are plain in-process Rust.  The trait carries no handles
/// to network sockets, file descriptors, or FFI pointers.  The report
/// pipeline calls `render()` once per section after all standard sections
/// have been built; it cannot influence solver behaviour.
///
/// # Example — summary statistics section
///
/// ```
/// use nec_report::{ReportSection, FeedpointRow, ReportInput, render_text_report_with_sections};
/// use num_complex::Complex64;
///
/// /// Appends a one-line |Z| summary.
/// struct ImpedanceSummary<'a> { rows: &'a [FeedpointRow] }
///
/// impl ReportSection for ImpedanceSummary<'_> {
///     fn render(&self) -> String {
///         let mut out = String::from("IMPEDANCE_SUMMARY\n");
///         for r in self.rows {
///             let mag = (r.z_in.re * r.z_in.re + r.z_in.im * r.z_in.im).sqrt();
///             out.push_str(&format!("TAG {} SEG {} |Z|={:.3} Ω\n", r.tag, r.seg, mag));
///         }
///         out
///     }
/// }
///
/// let row = FeedpointRow {
///     tag: 1, seg: 26,
///     v_source: Complex64::new(1.0, 0.0),
///     current: Complex64::new(0.013471, -0.002522),
///     z_in: Complex64::new(74.242874, 13.899516),
/// };
/// let input = ReportInput {
///     solver_mode: "hallen",
///     pulse_rhs: "Nec2",
///     caveat: None,
///     build: None,
///     hallen_basis: None,
///     ground_solver: None,
///     frequency_hz: 14_200_000.0,
///     rows: &[row],
///     source_table: &[],
///     load_table: &[],
///     current_table: &[],
///     pattern_table: &[],
///     receive_pattern_table: &[],
///     near_field_table: &[],
///     near_h_field_table: &[],
///     normalize_pattern: false,
///     avg_power_gain: None,
/// };
/// let section = ImpedanceSummary { rows: &[row] };
/// let report = render_text_report_with_sections(&input, &[&section]);
/// assert!(report.contains("IMPEDANCE_SUMMARY\n"));
/// assert!(report.contains("|Z|=75."));
/// ```
pub trait ReportSection {
    /// Renders the custom section to a string.  The returned text is appended
    /// after all standard sections.  Trailing newlines are the implementor's
    /// responsibility.
    fn render(&self) -> String;
}

/// Renders a text report and appends zero or more custom sections from EP-3
/// implementors.
///
/// If `extra_sections` is empty this behaves identically to
/// [`render_text_report`].
///
/// # Example
///
/// ```
/// use nec_report::{ReportSection, FeedpointRow, ReportInput, render_text_report_with_sections};
/// use num_complex::Complex64;
///
/// struct Banner;
/// impl ReportSection for Banner {
///     fn render(&self) -> String { "MY_SECTION\nhello world\n".to_string() }
/// }
///
/// let row = FeedpointRow {
///     tag: 1, seg: 1,
///     v_source: Complex64::new(1.0, 0.0),
///     current: Complex64::new(0.02, 0.0),
///     z_in: Complex64::new(50.0, 0.0),
/// };
/// let input = ReportInput {
///     solver_mode: "hallen", pulse_rhs: "Nec2", caveat: None, build: None, hallen_basis: None, ground_solver: None,
///     frequency_hz: 14e6,
///     rows: &[row],
///     source_table: &[], load_table: &[],
///     current_table: &[], pattern_table: &[], receive_pattern_table: &[], near_field_table: &[], near_h_field_table: &[], normalize_pattern: false, avg_power_gain: None,
/// };
/// let report = render_text_report_with_sections(&input, &[&Banner]);
/// assert!(report.contains("MY_SECTION\nhello world\n"));
/// ```
pub fn render_text_report_with_sections(
    input: &ReportInput<'_>,
    extra_sections: &[&dyn ReportSection],
) -> String {
    let mut out = render_text_report(input);
    for section in extra_sections {
        out.push('\n');
        out.push_str(&section.render());
    }
    out
}

pub fn render_text_report(input: &ReportInput<'_>) -> String {
    let mut out = String::new();

    out.push_str("FNEC FEEDPOINT REPORT\n");
    out.push_str("FORMAT_VERSION 1\n");
    out.push_str(&format!("FREQ_MHZ {:.6}\n", input.frequency_hz / 1e6));
    out.push_str(&format!("SOLVER_MODE {}\n", input.solver_mode));
    out.push_str(&format!("PULSE_RHS {}\n", input.pulse_rhs));
    if let Some(caveat) = input.caveat {
        out.push_str(&format!("CAVEAT {caveat}\n"));
    }
    out.push('\n');
    out.push_str("FEEDPOINTS\n");
    out.push_str("TAG SEG V_RE V_IM I_RE I_IM Z_RE Z_IM\n");

    for row in input.rows {
        out.push_str(&format_feedpoint_row(row));
        out.push('\n');
    }

    if !input.source_table.is_empty() {
        out.push('\n');
        out.push_str("SOURCES\n");
        out.push_str(&format!("N_SOURCES {}\n", input.source_table.len()));
        out.push_str("TYPE TAG SEG I4 V_RE V_IM\n");
        for row in input.source_table {
            out.push_str(&format_source_row(row));
            out.push('\n');
        }
    }

    if !input.load_table.is_empty() {
        out.push('\n');
        out.push_str("LOADS\n");
        out.push_str(&format!("N_LOADS {}\n", input.load_table.len()));
        out.push_str("TYPE TAG SEG_FIRST SEG_LAST F1 F2 F3\n");
        for row in input.load_table {
            out.push_str(&format_load_row(row));
            out.push('\n');
        }
    }

    if !input.current_table.is_empty() {
        out.push('\n');
        out.push_str("CURRENTS\n");
        out.push_str("TAG SEG I_RE I_IM I_MAG I_PHASE\n");
        for row in input.current_table {
            out.push_str(&format_current_row(row));
            out.push('\n');
        }
    }

    if !input.pattern_table.is_empty() {
        out.push('\n');
        out.push_str("RADIATION_PATTERN\n");
        out.push_str(&format!("N_POINTS {}\n", input.pattern_table.len()));
        out.push_str("THETA PHI GAIN_DB GAIN_V_DB GAIN_H_DB AXIAL_RATIO\n");
        for row in input.pattern_table {
            out.push_str(&format_pattern_row(row));
            out.push('\n');
        }
    }

    if !input.receive_pattern_table.is_empty() {
        out.push('\n');
        out.push_str("RECEIVE_PATTERN\n");
        out.push_str(&format!("N_POINTS {}\n", input.receive_pattern_table.len()));
        out.push_str("THETA PHI RESPONSE_DB\n");
        for row in input.receive_pattern_table {
            out.push_str(&format!(
                "{:.4} {:.4} {:.4}\n",
                row.theta_deg, row.phi_deg, row.response_db
            ));
        }
    }

    if !input.near_field_table.is_empty() {
        out.push('\n');
        out.push_str("NEAR_FIELD\n");
        out.push_str(&format!("N_POINTS {}\n", input.near_field_table.len()));
        out.push_str("X Y Z EX_RE EX_IM EY_RE EY_IM EZ_RE EZ_IM\n");
        for r in input.near_field_table {
            out.push_str(&format!(
                "{:.4} {:.4} {:.4} {:.6e} {:.6e} {:.6e} {:.6e} {:.6e} {:.6e}\n",
                r.x, r.y, r.z, r.ex.re, r.ex.im, r.ey.re, r.ey.im, r.ez.re, r.ez.im
            ));
        }
    }

    if !input.near_h_field_table.is_empty() {
        out.push('\n');
        out.push_str("NEAR_H_FIELD\n");
        out.push_str(&format!("N_POINTS {}\n", input.near_h_field_table.len()));
        out.push_str("X Y Z HX_RE HX_IM HY_RE HY_IM HZ_RE HZ_IM\n");
        for r in input.near_h_field_table {
            out.push_str(&format!(
                "{:.4} {:.4} {:.4} {:.6e} {:.6e} {:.6e} {:.6e} {:.6e} {:.6e}\n",
                r.x, r.y, r.z, r.hx.re, r.hx.im, r.hy.re, r.hy.im, r.hz.re, r.hz.im
            ));
        }
    }

    if input.normalize_pattern && !input.pattern_table.is_empty() {
        let peak = input
            .pattern_table
            .iter()
            .map(|r| r.gain_total_dbi)
            .fold(f64::NEG_INFINITY, f64::max);
        out.push('\n');
        out.push_str("NORMALIZED_PATTERN\n");
        out.push_str(&format!("N_POINTS {}\n", input.pattern_table.len()));
        out.push_str("THETA PHI GAIN_NORM_DB\n");
        for r in input.pattern_table {
            let norm = if r.gain_total_dbi > -900.0 {
                r.gain_total_dbi - peak
            } else {
                r.gain_total_dbi
            };
            out.push_str(&format!(
                "{:.4} {:.4} {:.4}\n",
                r.theta_deg, r.phi_deg, norm
            ));
        }
    }

    if let Some(apg) = input.avg_power_gain {
        out.push('\n');
        out.push_str(&format!("AVERAGE_POWER_GAIN {apg:.4}\n"));
    }

    // The Hallén basis, its own one-line section just before the build line: in
    // the header it would move `FEEDPOINTS` off its line (FND-504).
    if let Some(basis) = input.hallen_basis {
        out.push('\n');
        out.push_str(&format!("HALLEN_BASIS {basis}\n"));
    }

    // How the ground was solved, which decides the numbers of a low antenna.
    if let Some(ground) = input.ground_solver {
        out.push('\n');
        out.push_str(&format!("GROUND_SOLVER {ground}\n"));
    }

    // Last, after a blank line, so no line a positional parser reads moves.
    if let Some(build) = input.build {
        out.push('\n');
        out.push_str(&format!("FNEC_BUILD {build}\n"));
    }

    out
}

pub fn format_feedpoint_row(row: &FeedpointRow) -> String {
    format!(
        "{} {} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6}",
        row.tag,
        row.seg,
        row.v_source.re,
        row.v_source.im,
        row.current.re,
        row.current.im,
        row.z_in.re,
        row.z_in.im,
    )
}

pub fn format_current_row(row: &CurrentRow) -> String {
    let mag = row.current.norm();
    let phase = row.current.arg().to_degrees();
    format!(
        "{} {} {:.6e} {:.6e} {:.6e} {:.4}",
        row.tag, row.seg, row.current.re, row.current.im, mag, phase
    )
}

pub fn format_source_row(row: &SourceRow) -> String {
    format!(
        "{} {} {} {} {:.6} {:.6}",
        row.excitation_type, row.tag, row.seg, row.i4, row.voltage_real, row.voltage_imag,
    )
}

pub fn format_load_row(row: &LoadRow) -> String {
    format!(
        "{} {} {} {} {:.6} {:.6} {:.6}",
        row.load_type, row.tag, row.seg_first, row.seg_last, row.f1, row.f2, row.f3,
    )
}

pub fn format_pattern_row(row: &PatternRow) -> String {
    format!(
        "{:.4} {:.4} {:.4} {:.4} {:.4} {:.4}",
        row.theta_deg,
        row.phi_deg,
        row.gain_total_dbi,
        row.gain_theta_dbi,
        row.gain_phi_dbi,
        row.axial_ratio,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_feedpoint_row_is_stable() {
        let row = FeedpointRow {
            tag: 1,
            seg: 26,
            v_source: Complex64::new(0.1234567, -0.7654321),
            current: Complex64::new(1.0, -2.0),
            z_in: Complex64::new(74.242874, 13.899516),
        };

        let line = format_feedpoint_row(&row);
        assert_eq!(
            line,
            "1 26 0.123457 -0.765432 1.000000 -2.000000 74.242874 13.899516"
        );
    }

    #[test]
    fn report_has_contract_headers_and_table() {
        let rows = [FeedpointRow {
            tag: 1,
            seg: 26,
            v_source: Complex64::new(1.0, 0.0),
            current: Complex64::new(0.013471, -0.002522),
            z_in: Complex64::new(74.242874, 13.899516),
        }];
        let report = render_text_report(&ReportInput {
            solver_mode: "hallen",
            pulse_rhs: "Nec2",
            caveat: None,
            build: None,
            hallen_basis: None,
            ground_solver: None,
            frequency_hz: 14_200_000.0,
            rows: &rows,
            source_table: &[],
            load_table: &[],
            current_table: &[],
            pattern_table: &[],
            receive_pattern_table: &[],
            near_field_table: &[],
            near_h_field_table: &[],
            normalize_pattern: false,
            avg_power_gain: None,
        });

        assert!(report.starts_with("FNEC FEEDPOINT REPORT\nFORMAT_VERSION 1\n"));
        assert!(report.contains("FREQ_MHZ 14.200000\n"));
        assert!(report.contains("SOLVER_MODE hallen\n"));
        assert!(report.contains("PULSE_RHS Nec2\n"));
        assert!(report.contains("FEEDPOINTS\n"));
        assert!(report.contains("TAG SEG V_RE V_IM I_RE I_IM Z_RE Z_IM\n"));
        assert!(report.contains("1 26 1.000000 0.000000 0.013471 -0.002522 74.242874 13.899516\n"));
        // No CURRENTS section when current_table is empty.
        assert!(!report.contains("CURRENTS\n"));
    }

    /// FND-504: `HALLEN_BASIS` is its own section, immediately before
    /// `FNEC_BUILD`, and absent without a Hallén basis; the header is unchanged.
    #[test]
    fn the_hallen_basis_is_the_section_before_the_build_line() {
        let rows = [FeedpointRow {
            tag: 1,
            seg: 26,
            v_source: Complex64::new(1.0, 0.0),
            current: Complex64::new(0.013471, -0.002522),
            z_in: Complex64::new(74.242874, 13.899516),
        }];
        let input = |basis, ground| ReportInput {
            solver_mode: "hallen",
            pulse_rhs: "Nec2",
            caveat: None,
            build: Some("0.0.0 (test)"),
            hallen_basis: basis,
            ground_solver: ground,
            frequency_hz: 14_200_000.0,
            rows: &rows,
            source_table: &[],
            load_table: &[],
            current_table: &[],
            pattern_table: &[],
            receive_pattern_table: &[],
            near_field_table: &[],
            near_h_field_table: &[],
            normalize_pattern: false,
            avg_power_gain: None,
        };
        let with = render_text_report(&input(Some("pulse"), None));
        assert!(
            with.ends_with("\n\nHALLEN_BASIS pulse\n\nFNEC_BUILD 0.0.0 (test)\n"),
            "{with}"
        );
        let without = render_text_report(&input(None, None));
        assert!(!without.contains("HALLEN_BASIS"), "{without}");
        assert_eq!(
            with.replace("\nHALLEN_BASIS pulse\n", ""),
            without,
            "the section is the only difference"
        );
        let over_ground = render_text_report(&input(Some("linear"), Some("rcm")));
        assert!(
            over_ground.ends_with(
                "\n\nHALLEN_BASIS linear\n\nGROUND_SOLVER rcm\n\nFNEC_BUILD 0.0.0 (test)\n"
            ),
            "{over_ground}"
        );
    }

    #[test]
    fn report_includes_currents_section_when_provided() {
        let rows = [FeedpointRow {
            tag: 1,
            seg: 26,
            v_source: Complex64::new(1.0, 0.0),
            current: Complex64::new(0.013471, -0.002522),
            z_in: Complex64::new(74.242874, 13.899516),
        }];
        let current_table = [
            CurrentRow {
                tag: 1,
                seg: 1,
                current: Complex64::new(0.0, 0.0),
            },
            CurrentRow {
                tag: 1,
                seg: 26,
                current: Complex64::new(0.013471, -0.002522),
            },
        ];
        let report = render_text_report(&ReportInput {
            solver_mode: "hallen",
            pulse_rhs: "Nec2",
            caveat: None,
            build: None,
            hallen_basis: None,
            ground_solver: None,
            frequency_hz: 14_200_000.0,
            rows: &rows,
            source_table: &[],
            load_table: &[],
            current_table: &current_table,
            pattern_table: &[],
            receive_pattern_table: &[],
            near_field_table: &[],
            near_h_field_table: &[],
            normalize_pattern: false,
            avg_power_gain: None,
        });

        assert!(report.contains("CURRENTS\n"));
        assert!(report.contains("TAG SEG I_RE I_IM I_MAG I_PHASE\n"));
        // Tip segment: magnitude should be effectively zero.
        let lines: Vec<&str> = report.lines().collect();
        let curr_lines: Vec<&&str> = lines
            .iter()
            .skip_while(|l| **l != "TAG SEG I_RE I_IM I_MAG I_PHASE")
            .skip(1)
            .collect();
        assert!(
            curr_lines.len() >= 2,
            "expected at least 2 current rows, got {}",
            curr_lines.len()
        );
    }

    #[test]
    fn format_current_row_is_stable() {
        let row = CurrentRow {
            tag: 1,
            seg: 26,
            current: Complex64::new(0.013471, -0.002522),
        };
        let line = format_current_row(&row);
        // Verify the line has 6 whitespace-separated columns.
        let cols: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(
            cols.len(),
            6,
            "current row should have 6 columns, got: {line}"
        );
        assert_eq!(cols[0], "1");
        assert_eq!(cols[1], "26");
        // I_MAG should be positive.
        let mag: f64 = cols[4].parse().unwrap();
        assert!(mag > 0.0);
    }

    #[test]
    fn pattern_row_format_is_stable() {
        let row = PatternRow {
            theta_deg: 90.0,
            phi_deg: 0.0,
            gain_total_dbi: 2.1428,
            gain_theta_dbi: 2.1428,
            gain_phi_dbi: -999.99,
            axial_ratio: 0.0,
            e_field: None,
            ellipse: None,
        };
        let line = format_pattern_row(&row);
        let cols: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(cols.len(), 6, "pattern row should have 6 columns: {line}");
        assert_eq!(cols[0], "90.0000");
        assert_eq!(cols[1], "0.0000");
    }

    #[test]
    fn report_includes_radiation_pattern_section_when_provided() {
        let rows = [FeedpointRow {
            tag: 1,
            seg: 26,
            v_source: Complex64::new(1.0, 0.0),
            current: Complex64::new(0.013471, -0.002522),
            z_in: Complex64::new(74.242874, 13.899516),
        }];
        let pattern = [PatternRow {
            theta_deg: 90.0,
            phi_deg: 0.0,
            gain_total_dbi: 2.14,
            gain_theta_dbi: 2.14,
            gain_phi_dbi: -999.99,
            axial_ratio: 0.0,
            e_field: None,
            ellipse: None,
        }];
        let report = render_text_report(&ReportInput {
            solver_mode: "hallen",
            pulse_rhs: "Nec2",
            caveat: None,
            build: None,
            hallen_basis: None,
            ground_solver: None,
            frequency_hz: 14_200_000.0,
            rows: &rows,
            source_table: &[],
            load_table: &[],
            current_table: &[],
            pattern_table: &pattern,
            receive_pattern_table: &[],
            near_field_table: &[],
            near_h_field_table: &[],
            normalize_pattern: false,
            avg_power_gain: None,
        });
        assert!(report.contains("RADIATION_PATTERN\n"));
        assert!(report.contains("N_POINTS 1\n"));
        assert!(report.contains("THETA PHI GAIN_DB GAIN_V_DB GAIN_H_DB AXIAL_RATIO\n"));
    }

    #[test]
    fn report_includes_sources_and_loads_in_stable_section_order() {
        let rows = [FeedpointRow {
            tag: 1,
            seg: 26,
            v_source: Complex64::new(1.0, 0.0),
            current: Complex64::new(0.013471, -0.002522),
            z_in: Complex64::new(74.242874, 13.899516),
        }];
        let source_table = [SourceRow {
            excitation_type: 0,
            tag: 1,
            seg: 26,
            i4: 0,
            voltage_real: 1.0,
            voltage_imag: 0.0,
        }];
        let load_table = [LoadRow {
            load_type: 2,
            tag: 1,
            seg_first: 26,
            seg_last: 26,
            f1: 5.0,
            f2: 1e-6,
            f3: 0.0,
        }];
        let report = render_text_report(&ReportInput {
            solver_mode: "hallen",
            pulse_rhs: "Nec2",
            caveat: None,
            build: None,
            hallen_basis: None,
            ground_solver: None,
            frequency_hz: 14_200_000.0,
            rows: &rows,
            source_table: &source_table,
            load_table: &load_table,
            current_table: &[],
            pattern_table: &[],
            receive_pattern_table: &[],
            near_field_table: &[],
            near_h_field_table: &[],
            normalize_pattern: false,
            avg_power_gain: None,
        });

        let feed_idx = report.find("FEEDPOINTS\n").expect("missing FEEDPOINTS");
        let source_idx = report.find("SOURCES\n").expect("missing SOURCES");
        let load_idx = report.find("LOADS\n").expect("missing LOADS");
        assert!(feed_idx < source_idx);
        assert!(source_idx < load_idx);
        assert!(report.contains("N_SOURCES 1\n"));
        assert!(report.contains("TYPE TAG SEG I4 V_RE V_IM\n"));
        assert!(report.contains("N_LOADS 1\n"));
        assert!(report.contains("TYPE TAG SEG_FIRST SEG_LAST F1 F2 F3\n"));
    }

    // ── EP-3 ReportSection tests ────────────────────────────────────────

    struct FixedSection(&'static str);
    impl ReportSection for FixedSection {
        fn render(&self) -> String {
            self.0.to_string()
        }
    }

    fn minimal_input<'a>(rows: &'a [FeedpointRow]) -> ReportInput<'a> {
        ReportInput {
            solver_mode: "hallen",
            pulse_rhs: "Nec2",
            caveat: None,
            build: None,
            hallen_basis: None,
            ground_solver: None,
            frequency_hz: 14_200_000.0,
            rows,
            source_table: &[],
            load_table: &[],
            current_table: &[],
            pattern_table: &[],
            receive_pattern_table: &[],
            near_field_table: &[],
            near_h_field_table: &[],
            normalize_pattern: false,
            avg_power_gain: None,
        }
    }

    #[test]
    fn render_with_sections_no_extra_is_identical_to_base() {
        let rows = [FeedpointRow {
            tag: 1,
            seg: 26,
            v_source: Complex64::new(1.0, 0.0),
            current: Complex64::new(0.013471, -0.002522),
            z_in: Complex64::new(74.242874, 13.899516),
        }];
        let input = minimal_input(&rows);
        assert_eq!(
            render_text_report(&input),
            render_text_report_with_sections(&input, &[])
        );
    }

    #[test]
    fn render_with_sections_appends_custom_section() {
        let rows = [FeedpointRow {
            tag: 1,
            seg: 1,
            v_source: Complex64::new(1.0, 0.0),
            current: Complex64::new(0.02, 0.0),
            z_in: Complex64::new(50.0, 0.0),
        }];
        let input = minimal_input(&rows);
        let section = FixedSection("MY_SECTION\nsome data\n");
        let report = render_text_report_with_sections(&input, &[&section]);
        assert!(report.contains("MY_SECTION\nsome data\n"));
        // Standard headers still present.
        assert!(report.contains("FEEDPOINTS\n"));
    }

    #[test]
    fn render_with_sections_multiple_sections_appended_in_order() {
        let rows = [FeedpointRow {
            tag: 1,
            seg: 1,
            v_source: Complex64::new(1.0, 0.0),
            current: Complex64::new(0.02, 0.0),
            z_in: Complex64::new(50.0, 0.0),
        }];
        let input = minimal_input(&rows);
        let s1 = FixedSection("SECTION_A\n");
        let s2 = FixedSection("SECTION_B\n");
        let report = render_text_report_with_sections(&input, &[&s1, &s2]);
        let a_pos = report.find("SECTION_A\n").expect("SECTION_A missing");
        let b_pos = report.find("SECTION_B\n").expect("SECTION_B missing");
        assert!(a_pos < b_pos, "sections should appear in order");
    }

    #[test]
    fn ep3_summary_statistics_section_renders_impedance() {
        let rows = [
            FeedpointRow {
                tag: 1,
                seg: 1,
                v_source: Complex64::new(1.0, 0.0),
                current: Complex64::new(0.02, 0.0),
                z_in: Complex64::new(50.0, 0.0),
            },
            FeedpointRow {
                tag: 1,
                seg: 26,
                v_source: Complex64::new(1.0, 0.0),
                current: Complex64::new(0.013471, -0.002522),
                z_in: Complex64::new(74.242874, 13.899516),
            },
        ];

        struct PeakImpedanceSection<'a>(&'a [FeedpointRow]);
        impl ReportSection for PeakImpedanceSection<'_> {
            fn render(&self) -> String {
                let peak = self
                    .0
                    .iter()
                    .map(|r| (r.z_in.re * r.z_in.re + r.z_in.im * r.z_in.im).sqrt())
                    .fold(f64::NEG_INFINITY, f64::max);
                format!("PEAK_IMPEDANCE\n|Z|_max={:.3}\n", peak)
            }
        }

        let input = minimal_input(&rows);
        let section = PeakImpedanceSection(&rows);
        let report = render_text_report_with_sections(&input, &[&section]);
        assert!(report.contains("PEAK_IMPEDANCE\n"));
        // Peak |Z| ≈ sqrt(74.24² + 13.90²) ≈ 75.22 Ω
        assert!(report.contains("|Z|_max=75."));
    }

    // ── Corner-case tests (BL-IMPR-004) ─────────────────────────────────

    /// Empty feedpoint slice: FEEDPOINTS header + column header must still
    /// appear; no data rows should follow.
    #[test]
    fn report_with_empty_feedpoint_rows_renders_headers_only() {
        let report = render_text_report(&ReportInput {
            solver_mode: "hallen",
            pulse_rhs: "Nec2",
            caveat: None,
            build: None,
            hallen_basis: None,
            ground_solver: None,
            frequency_hz: 14_200_000.0,
            rows: &[],
            source_table: &[],
            load_table: &[],
            current_table: &[],
            pattern_table: &[],
            receive_pattern_table: &[],
            near_field_table: &[],
            near_h_field_table: &[],
            normalize_pattern: false,
            avg_power_gain: None,
        });
        assert!(report.contains("FEEDPOINTS\n"));
        assert!(report.contains("TAG SEG V_RE V_IM I_RE I_IM Z_RE Z_IM\n"));
        // No numeric data row should follow the column header.
        let after_header = report
            .split("TAG SEG V_RE V_IM I_RE I_IM Z_RE Z_IM\n")
            .nth(1)
            .unwrap_or("");
        let first_line = after_header.lines().next().unwrap_or("");
        assert!(
            first_line.is_empty(),
            "expected no data row after empty feedpoints, got: {first_line:?}"
        );
    }

    /// Empty pattern table: RADIATION_PATTERN section must be omitted.
    #[test]
    fn report_omits_radiation_pattern_section_when_empty() {
        let rows = [FeedpointRow {
            tag: 1,
            seg: 1,
            v_source: Complex64::new(1.0, 0.0),
            current: Complex64::new(0.02, 0.0),
            z_in: Complex64::new(50.0, 0.0),
        }];
        let report = render_text_report(&minimal_input(&rows));
        assert!(!report.contains("RADIATION_PATTERN\n"));
    }

    /// NaN in feedpoint z_in: the formatter must not panic; the output line
    /// should still have 8 columns with the NaN tokens in the Z columns.
    #[test]
    fn format_feedpoint_row_survives_nan_z_in() {
        let row = FeedpointRow {
            tag: 1,
            seg: 1,
            v_source: Complex64::new(1.0, 0.0),
            current: Complex64::new(0.02, 0.0),
            z_in: Complex64::new(f64::NAN, f64::NAN),
        };
        let line = format_feedpoint_row(&row);
        let cols: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(cols.len(), 8, "must produce 8 columns even for NaN: {line}");
    }

    /// NaN in pattern gain field: formatter must not panic and must produce 6
    /// columns.
    #[test]
    fn format_pattern_row_survives_nan_gain() {
        let row = PatternRow {
            theta_deg: 90.0,
            phi_deg: 0.0,
            gain_total_dbi: f64::NAN,
            gain_theta_dbi: f64::NAN,
            gain_phi_dbi: f64::NEG_INFINITY,
            axial_ratio: 0.0,
            e_field: None,
            ellipse: None,
        };
        let line = format_pattern_row(&row);
        let cols: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(cols.len(), 6, "must produce 6 columns even for NaN: {line}");
    }

    /// Very large impedance values (wide columns): formatter should not panic
    /// and the Z columns should contain the large magnitude.
    #[test]
    fn format_feedpoint_row_handles_very_large_z() {
        let row = FeedpointRow {
            tag: 999,
            seg: 9999,
            v_source: Complex64::new(1.0, 0.0),
            current: Complex64::new(1e-12, 0.0),
            z_in: Complex64::new(1e12, -1e12),
        };
        let line = format_feedpoint_row(&row);
        let cols: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(cols.len(), 8, "must produce 8 columns for large Z: {line}");
        // Z_RE column (index 6) should contain the large magnitude.
        let z_re: f64 = cols[6].parse().expect("Z_RE must be parseable");
        assert!((z_re - 1e12).abs() < 1.0, "Z_RE={z_re} expected ~1e12");
    }

    /// Very large gain values in pattern row: formatter must handle them.
    #[test]
    fn format_pattern_row_handles_very_large_gain() {
        let row = PatternRow {
            theta_deg: 0.0,
            phi_deg: 0.0,
            gain_total_dbi: 1e6,
            gain_theta_dbi: 1e6,
            gain_phi_dbi: -1e6,
            axial_ratio: 1e9,
            e_field: None,
            ellipse: None,
        };
        let line = format_pattern_row(&row);
        let cols: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(
            cols.len(),
            6,
            "must produce 6 columns for large gain: {line}"
        );
    }

    /// Pattern rows at the poles (θ=0 and θ=180): formatter must not panic.
    #[test]
    fn format_pattern_row_at_poles() {
        for theta in [0.0_f64, 180.0_f64] {
            let row = PatternRow {
                theta_deg: theta,
                phi_deg: 0.0,
                gain_total_dbi: 2.15,
                gain_theta_dbi: 2.15,
                gain_phi_dbi: -999.99,
                axial_ratio: 0.0,
                e_field: None,
                ellipse: None,
            };
            let line = format_pattern_row(&row);
            let cols: Vec<&str> = line.split_whitespace().collect();
            assert_eq!(
                cols.len(),
                6,
                "must produce 6 columns at theta={theta}: {line}"
            );
            let t: f64 = cols[0].parse().unwrap();
            assert!((t - theta).abs() < 0.001, "theta round-trip failed: {t}");
        }
    }

    /// `format_source_row` stability: 6 columns, correct field order.
    #[test]
    fn format_source_row_is_stable() {
        let row = SourceRow {
            excitation_type: 0,
            tag: 1,
            seg: 26,
            i4: 0,
            voltage_real: 1.0,
            voltage_imag: -0.5,
        };
        let line = format_source_row(&row);
        let cols: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(cols.len(), 6, "source row must have 6 columns: {line}");
        assert_eq!(cols[0], "0"); // excitation_type
        assert_eq!(cols[1], "1"); // tag
        assert_eq!(cols[2], "26"); // seg
        assert_eq!(cols[3], "0"); // i4
    }

    /// `format_load_row` stability: 7 columns, correct field order.
    #[test]
    fn format_load_row_is_stable() {
        let row = LoadRow {
            load_type: 2,
            tag: 1,
            seg_first: 10,
            seg_last: 20,
            f1: 5.0,
            f2: 1e-6,
            f3: 0.0,
        };
        let line = format_load_row(&row);
        let cols: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(cols.len(), 7, "load row must have 7 columns: {line}");
        assert_eq!(cols[0], "2"); // load_type
        assert_eq!(cols[2], "10"); // seg_first
        assert_eq!(cols[3], "20"); // seg_last
    }

    // ── EP-2 ResultFilter tests ──────────────────────────────────────────

    struct IdentityFilter;
    impl ResultFilter for IdentityFilter {
        fn filter(&self, rows: &[FeedpointRow]) -> Vec<FeedpointRow> {
            rows.to_vec()
        }
    }

    struct DropAll;
    impl ResultFilter for DropAll {
        fn filter(&self, _rows: &[FeedpointRow]) -> Vec<FeedpointRow> {
            vec![]
        }
    }

    struct ThresholdFilter {
        max_re_ohms: f64,
    }
    impl ResultFilter for ThresholdFilter {
        fn filter(&self, rows: &[FeedpointRow]) -> Vec<FeedpointRow> {
            rows.iter()
                .filter(|r| r.z_in.re.abs() <= self.max_re_ohms)
                .copied()
                .collect()
        }
    }

    fn two_feedpoint_rows() -> [FeedpointRow; 2] {
        [
            FeedpointRow {
                tag: 1,
                seg: 1,
                v_source: Complex64::new(1.0, 0.0),
                current: Complex64::new(0.02, 0.0),
                z_in: Complex64::new(50.0, 0.0),
            },
            FeedpointRow {
                tag: 1,
                seg: 26,
                v_source: Complex64::new(1.0, 0.0),
                current: Complex64::new(0.013471, -0.002522),
                z_in: Complex64::new(300.0, 0.0),
            },
        ]
    }

    #[test]
    fn result_filter_identity_returns_all_rows() {
        let rows = two_feedpoint_rows();
        let filtered = IdentityFilter.filter(&rows);
        assert_eq!(filtered.len(), rows.len());
        for (a, b) in rows.iter().zip(filtered.iter()) {
            assert_eq!(a, b);
        }
    }

    #[test]
    fn result_filter_drop_all_returns_empty() {
        let rows = two_feedpoint_rows();
        let filtered = DropAll.filter(&rows);
        assert!(filtered.is_empty());
    }

    #[test]
    fn result_filter_threshold_passes_only_matching_rows() {
        let rows = two_feedpoint_rows();
        let f = ThresholdFilter { max_re_ohms: 100.0 };
        let filtered = f.filter(&rows);
        assert_eq!(filtered.len(), 1, "only the 50 Ω row should pass");
        assert!((filtered[0].z_in.re - 50.0).abs() < 1e-9);
    }

    #[test]
    fn result_filter_on_empty_slice_returns_empty() {
        let filtered = IdentityFilter.filter(&[]);
        assert!(filtered.is_empty());
        let filtered = ThresholdFilter { max_re_ohms: 1.0 }.filter(&[]);
        assert!(filtered.is_empty());
    }

    #[test]
    fn result_filter_threshold_with_nan_z_in_does_not_panic() {
        let rows = [FeedpointRow {
            tag: 1,
            seg: 1,
            v_source: Complex64::new(1.0, 0.0),
            current: Complex64::new(0.02, 0.0),
            z_in: Complex64::new(f64::NAN, 0.0),
        }];
        // NaN.abs() is NaN, which is not <= any finite threshold, so it
        // should be silently dropped rather than panic.
        let f = ThresholdFilter { max_re_ohms: 100.0 };
        let filtered = f.filter(&rows);
        assert!(
            filtered.is_empty(),
            "NaN z_in should be dropped by threshold filter"
        );
    }
}
