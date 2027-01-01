// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

pub mod basis;
pub mod constants;
pub mod convergence;
mod corner;
pub mod current_source;
pub mod excitation;
mod factored;
pub mod farfield;
pub mod feedpoint;
pub mod frequency;
pub mod geometry;
pub mod ground_contact;
mod hallen_basis;
mod hallen_linear;
pub mod hallen_session;
mod hat_elem;
pub mod linear;
pub mod lnetwork;
pub mod loads;
pub mod matrix;
pub mod mpie;
pub mod mpie_session;
pub mod near_ground;
pub mod network;
pub mod planewave;
mod port_gap;
pub mod refine;
mod ring;
pub mod section_graph;
pub mod sommerfeld;
pub mod stamps;
pub mod surface_wave;
pub mod taper;
mod tip_current;
pub mod tl;
pub mod validate;

pub use basis::{ContinuityTransform, SinusoidalTransform};
pub use current_source::{solve_current_source_hallen, CurrentSourceError, CurrentSourceFeedpoint};
pub use excitation::{
    build_current_source_shape, build_current_source_shape_paths, build_excitation,
    build_hallen_rhs, build_hallen_rhs_from_sources, build_hallen_rhs_paths, delta_gap_sources,
    driven_segments, feedpoints, first_delta_gap_feedpoint, input_impedance_print,
    more_than_one_feedpoint, scale_excitation_for_pulse_rhs, CurrentSourceShape, DrivenSegment,
    DrivenSegments, ExcitationError, HallenRhs, ImpedanceNorm, ImpedancePrint,
};
pub use farfield::{
    average_power_gain, bilinear_interp_gain, compute_radiation_pattern,
    compute_radiation_pattern_with_total, efficiency_from_integral, farfield_wavenumber,
    feedpoint_input_power, gain_correction_db, gain_correction_db_from_integral, integrate_power,
    integrate_radiated_power, near_e_field, near_h_field, points_inside_wires,
    polarization_ellipse, power_integrals_on_this_thread, radiation_efficiency,
    radiation_pattern_and_gain_correction, rp_card_points, structure_loss_w, CurrentShape,
    FarFieldPoint, FarFieldResult, NearFieldE, NearFieldH, NearFieldPoint, PatternInput,
    PolarizationEllipse, PolarizationSense, RpGainGrid,
};
pub use feedpoint::{
    accepted_power_w, check_currents_finite, feed_drives, feedpoint_drive_voltage,
    feedpoint_impedance, finite_impedance, net_input_power_w, price_feed, price_feedpoints,
    FeedDrive, FeedpointError, NonFiniteCurrents, PriceError, PricedFeed, MIN_FEEDPOINT_CURRENT,
};
pub use frequency::{
    fr_sweeps, frequencies_hz, governing_fr_sweep, is_usable_frequency_mhz, linear_range_len,
    linear_range_mhz, lowest_usable_hz, superseded_fr_warnings, FrSweep, RangeError, MAX_FR_POINTS,
};
pub use geometry::{
    build_conductor_paths, build_deck_geometry, build_geometry, build_port_geometry,
    classify_unsupported_topology, deck_segment_in_range, deck_values, detect_wire_junctions,
    find_deck_segment, free_end_segments, geometry_for, ground_joins_wire_ends,
    ground_model_from_deck, joint_change, merge_collinear_wire_endpoints, missing_reference,
    one_segment_runs, wire_endpoints_from_segs, ConductorPath, GeometryError, GroundModel,
    JointChange, Segment, SegmentOrder, SegmentPart, UnsupportedTopology, WireJunction,
    MAX_SEGMENTS, MERGE_POS_TOL_M,
};
// `classify_paths`, `group_paths` and `PathRoute` are deliberately NOT re-exported:
// they are `pub(crate)`, because nothing outside this crate consumes them and a
// public API with no caller is surface that no test constrains.
pub use hallen_basis::{
    BasisMismatch, ConfirmedBasis, HallenBasis, DEFAULT_HALLEN_BASIS, PULSE_ROUTE_BASIS,
};
pub use hallen_linear::{on_a_full_pool, pool_is_full};
pub use hallen_session::{
    deck_has_current_source, deck_has_plane_wave, gpu_resident_class, gpu_resident_decline,
    hallen_leaves_a_bend_unmodelled, hallen_route, merged_grouping, path_end_rows,
    plan_hallen_planewave, solve_hallen_over_ground, solve_hallen_planewave_planned,
    solve_hallen_planewave_routed, solve_hallen_routed, solve_hallen_with_surface_wave,
    HallenDrive, HallenRoute, HallenRouted, HallenSessionError, PlaneWavePlan, ResidualInputs,
    ResidualRow, JUNCTION_TOL_M,
};
pub use linear::{
    free_end_row, hallen_constraint_rows, hallen_homogeneous, hallen_homogeneous_paths,
    merged_excitation_in_homogeneous_span, sin_eligible, solve, solve_hallen, solve_hallen_paths,
    solve_hallen_planewave, solve_hallen_sinusoidal_basis, solve_with_continuity_basis,
    solve_with_continuity_basis_per_wire, solve_with_sinusoidal_basis,
    solve_with_sinusoidal_basis_per_wire, BendLayout, BendRow, ConstraintRow,
    CurrentSourceSolution, HallenSolution, SolveError,
};
pub use loads::{
    add_laplace_loads, build_loads, laplace_impedance, laplace_load_error, ld_card_problem,
    lumped_part, run_load_diagonal, LaplaceLoad, LoadWarning,
};
pub use matrix::{
    assemble_pocklington_matrix, assemble_z_matrix, assemble_z_matrix_with_ground, ZMatrix,
};
pub use mpie::{
    assemble_free_space_z, assemble_with_ground, feed_node_for_segment, feed_reference_sign,
    geometry_from_segments, segment_currents, segments_for_farfield, solve_mpie,
    solve_mpie_free_space, solve_mpie_ground, straight_wire, MpieError, MpieGeometry, MpieSolution,
    MpieWire,
};
pub use mpie_session::{
    mpie_refusal, mpie_takes_deck, mpie_unsupported, solve_mpie_session, MpieSessionError,
    MpieUnsupported,
};
pub use near_ground::{points_without_reflection, WithoutReflection};
pub use network::{
    build_networks, solve_with_networks, NetworkSolution, NetworkSolveError, Networks, TwoPort,
};
pub use planewave::{
    build_planewave_hallen, build_planewave_hallen_paths, IncidentPlaneWave, PlaneWaveError,
    PlaneWaveHallen,
};
pub use stamps::{
    build_deck_stamps, pocklington_load_diagonal, stamp_hallen_load_columns, DeckStamps,
};
pub use taper::{leeson_equivalent_element, EquivalentElement, TaperSection};
pub use tl::line_admittance;

/// The content guard of registration P8, for this crate's own tests that solve a bent
/// deck in the linear basis (PR 8 spec §8.4).
#[cfg(test)]
#[path = "../tests/support/f15_like.rs"]
mod f15_like;

#[cfg(test)]
#[path = "../tests/support/unsplit_runs.rs"]
mod unsplit_runs;

/// The Hallén gate's reserved row classes, for the in-process check that each still
/// refuses the linear basis (PR 9 spec §8.2).
#[cfg(test)]
#[path = "../tests/support/reserved_classes.rs"]
mod reserved_classes;
