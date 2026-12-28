---
project: fnec-rust
doc: docs/project/path-inventory.md
status: living
last_updated: 2026-12-24
---

# Path inventory for cross-cutting concerns

A cross-cutting concern — a validation, a limit, a diagnostic — is only as good as
the *least* covered path that reaches it. This file enumerates, for each concern,
**every production execution path**, traced top-down from a shipped artifact, and
what proves the concern reaches it.

Shipped artifacts: `fnec` (CLI), `fnec-gui` (GUI), `fnec_py` (Python extension
module), and `fnec worker --stdio` (the remote solver behind `--hosts`). The last
one is the easiest to forget, and duly was — see C1.

**Rule this file exists to enforce:** *"covers all paths"* may not be written in any
project artifact without a per-path list here or a single-seam proof, and the
evidence must exercise the production entry point, not a convenience wrapper.

Gaps are not hidden here. Each links to its findings-ledger ID.

---

## C1 — Pre-solve deck validation (`nec_solver::validate`)

Rejects geometry outside the solver's supported class (crossing wires, a source on
a degenerate segment, a wire reaching an active ground) and collects the caveats.

| # | Path | Entry point | Covered | Evidence |
|:--|:-----|:------------|:--------|:---------|
| 1 | CLI, local solve | `nec-cli/src/main.rs` `main()` | yes | `apps/nec-cli/tests/geometry_diagnostics.rs`; `coarse_mesh_warning.rs`: `a_dipole_of_nine_segments_is_warned_and_of_eleven_is_not`, `the_mesh_is_judged_at_the_runs_highest_frequency` (FND-504) |
| 2 | GUI, impedance | `nec-gui` `solve_deck_str` | yes | `gui_refuses_the_geometry_the_cli_refuses` |
| 3 | GUI, sweep | `nec-gui` `SweepJob::prepare`; its strip is `validate::diagnose_at` over the swept list, sent as `DeckWarnings` by `sweep_stream` (FND-344) | yes | `every_gui_solve_path_applies_the_same_rejection`; `a_sweep_of_a_deck_whose_own_fr_is_unusable_shows_the_deck_caveats`; `the_strip_for_a_run_is_empty_when_the_run_is_refused`; `the_deck_strip_arrives_before_the_first_point`; `the_strip_carries_the_coarse_mesh_warning` (FND-504, a sweep's top) |
| 4 | GUI, currents + pattern | `nec-gui` `solve_for_currents` | yes | `every_gui_solve_path_applies_the_same_rejection` |
| 5 | Python bindings | `fnec_py.solve_deck_str` / `sweep_deck_str` | yes | `bindings/fnec_py/tests/test_smoke.py`; `diagnose_carries_the_coarse_mesh_warning` (FND-504, the list the bindings read) |
| 6 | CLI, distributed | `nec-cli/src/main.rs`, above the `--hosts` branch | yes | `distributed_run_refuses_geometry_before_contacting_any_host`; `the_distributed_caveats_come_from_the_shared_producer`; `a_non_hallen_distributed_run_gets_no_hallen_caveats`; `a_distributed_run_is_warned_once_by_the_controller` (FND-504) |
| 7 | Remote worker | `nec_worker/src/solve.rs` `solve_deck_at_frequency_with_exec` | errors yes, caveats via the controller † | `worker_refuses_geometry_the_cli_refuses` |
| 8 | CLI, `converge` and `sweep --resonance` | `nec-cli/src/solve_session.rs` `probe_feedpoints` (refusal per probe; caveats once per mesh under `converge`, prefixed `mesh Nx: `, once per search under `--resonance`) | yes | `converge_contract.rs`: `the_fr_warnings_are_printed_on_every_route`, `sweep_resonance_names_a_superseded_fr_card_once`, `one_fr_card_is_silent_on_every_route`, `the_solver_neutral_warnings_are_printed_on_every_solver`, `converge_solves_every_point_of_a_multi_point_fr_card`; `resonance_contract.rs`: `a_resonance_search_refuses_a_governing_fr_card_of_several_points` (FND-417: one frequency, refused before any caveat), `a_resonance_search_refuses_a_template_of_several_feedpoints` (FND-427: one driven segment, refused before any caveat, after `pre_solve_error`); `converge_warns_on_the_coarse_mesh_only`, `a_resonance_search_reports_the_mesh_at_its_result` (FND-504) |

† This concern has two halves — reject the unsupported class, **and** collect the
caveats. The worker does the first; the second is done for it by the controller,
which holds the deck, the geometry, the ground model and the frequencies before it
dispatches anything (`distributed_pre_solve_caveats`, FND-020).

Every row that prints caveats prints `validate::solver_neutral_warnings`, the one
list of what holds whatever the solver, the deck's `FR` caveats included (FND-390):
rows 1 and 6 with the run's frequencies (`--sweep-config` leaves the `FR` caveats
out, FND-210), rows 2, 4 and 5 through `diagnose`, row 3 through `diagnose_at`
with the swept list (which leaves them out too, FND-418), and row 8 with the
deck's. Row 8 had no line here until FND-390, which is why neither FND-341 nor
FND-390 was caught by this table: an inventory with no row for a route cannot go
red for it.

That split is deliberate rather than incidental. A caveat computed worker-side
goes silent against an older worker, because a worker is a separately installed
binary — so anything the controller can derive for itself belongs to the
controller, and only what the worker's own solve *did* travels on the wire (the
stamp warnings of FND-026). Row 7 is therefore covered, but not by the worker.

Both paths call one producer, `validate::hallen_geometry_caveats`, so a caveat
added there reaches both by construction — demonstrated by adding a probe caveat to
the producer and watching it appear on the local *and* distributed routes of the
real binary, with no call site touched.

That is a stronger claim than the one this row made first. The original gate
compared the distributed output against a hand-copied list of the same three calls,
which would have stayed green if a *fourth* caveat were added — the very failure it
claimed to prevent. Caveats that depend on options one frontend owns (a declined
`--ground-solver sommerfeld`) deliberately stay with that frontend.

Paths 6 and 7 are the same request seen from two ends, and **neither** validated
until #390 (FND-013): `--hosts` returned from `main()` before the validation block,
and the worker went from `build_geometry` straight to the solve, so a deck the CLI
refuses locally was dispatched to every worker and solved.

The fix is one shared block **above** the `--hosts` branch rather than a copy
inside `run_distributed_solve`. Placement is load-bearing, not stylistic:
`WorkerPool` spawns an SSH process per host the moment it is constructed, so a
check inside the distributed function would connect to every host before noticing
the deck was never solvable.

Path 7 is not redundant with path 6. The worker is a **separately installed
binary**, reached at whatever `binary_path` the hosts file names, so it may be a
different fnec version with a different supported class — a controller can never
speak for it. `run_worker_stdio` is also public API fed by arbitrary stdin. Path 7
is the authoritative end; path 6 is fail-fast UX.

## C2 — Negative-resistance tripwire

A passive structure accepts non-negative **net** input power, `Σ ½Re(V·I*) ≥ 0`.
With one driven source that is `Re(Z) ≥ 0`; with several it constrains the sum
only — a phased array's absorbing port is negative on a correct result (FND-330).
When the net power is negative the result is unphysical and the user must be told.

| # | Path | Covered | Evidence |
|:--|:-----|:--------|:---------|
| 1 | CLI, `--solver hallen` | yes | `apps/nec-cli/tests/junction_feedpoint.rs` |
| 2 | CLI, `--solver mpie` | yes | armed as a standing tripwire in #365 |
| 3 | CLI, pulse / continuity / sinusoidal | yes | every basis reports (FND-080/081); the pulse bases take the same net-power predicate with their own wording (FND-330) — `several_ports_are_judged_on_their_net_power` |
| 3b | CLI, several sources, any basis | yes | one line per violating point, silence for a passive array — `negative_resistance_array.rs` (nec2c-anchored phased pair, order-swapped, swept, and the 1 µV-second-source control) |
| 4 | GUI, single solve, Hallén | yes | `a_negative_resistance_solve_carries_a_caveat` |
| 4b | GUI, single solve, MPIE | yes | the cause is routed by `SolverContext` since #415, so the GUI's MPIE arm is the CLI's — `the_mpie_arm_blames_the_solver_rather_than_the_geometry` covers the shared producer |
| 5 | GUI, sweep | yes | `the_sweep_caveat_is_one_line_for_the_whole_sweep`; the swept cause takes the same context; a several-source point carries every feed and the net power, and the aggregate is decided on `passivity_witness_re` as the CLI's and the bindings' are (FND-336, FND-381) — `a_phased_arrays_absorbing_first_feed_carries_no_caveat` (silent) and `a_several_source_sweep_that_delivers_negative_power_earns_the_aggregate` (fires) |
| 6 | Python bindings | yes | `test_a_negative_resistance_deck_raises_a_warning`; several sources: `test_a_phased_arrays_absorbing_port_raises_no_negative_resistance_warning` |
| 7 | Remote worker (`--hosts`) | yes | `a_negative_distributed_result_earns_a_caveat_naming_the_real_feedpoint` |

C2 demonstrated before the fix: a 3-segment 40 m wire reports `Re(Z) = -162.547 Ω`;
the CLI warned, `fnec_py` raised nothing. The same build did raise a `UserWarning`
for a low-ground deck, so the channel worked — the check simply was not on it.

The check is *post*-solve, so it is deliberately **not** part of `validate::diagnose`,
which the GUI and the bindings adopted in #369/#370 and which is contracted to run
without a matrix. That is why wiring the pre-solve seam did not carry this one with
it, and why closing the gap needed its own seam,
`validate::negative_resistance_warning`, called after each solve.

Row 7 is covered **controller-side**, not in the worker. A worker is a separately
installed binary, so a check that lived only there would go silent against an older
worker — reproducing the finding under version skew. The controller already has the
impedance and the deck, so it covers every worker ever built.

Rows 4 and 5 are one check with two presentations. The single solve appends to the
`SolveResult.warnings` the panel already renders; the sweep gets **one aggregate
line** naming how many points went negative, because the cause is a property of the
geometry and does not vary across frequency — a per-point warnings field would
repeat one diagnosis up to `MAX_SWEEP_POINTS` times while restating values the point
already carries.

## C3 — GPU-resident solve accuracy gate

An f32 solve that has not converged must not be reported as a result.

| # | Path | Covered | Evidence |
|:--|:-----|:--------|:---------|
| 1 | `solve_hallen_gpu_resident` | yes | `gpu_resident_never_reports_a_diverged_solve` |
| 2 | resident currents vs the f64 problem | yes | `device_residual_f64.rs` (FND-307): the CLI's residual is against the CPU's f64 fill and declines above `DEVICE_REL_RESIDUAL_MAX`; the worker the same (`worker_device_residual.rs`). `fill_zmatrix_wgpu` no longer feeds a solve |
| 3 | RP far-field kernels | yes | no linear solve, but an f32 kernel: the device pattern is recentred before the cast and spot-checked in f64 (FND-346) — `device_pattern::tests` (the check and its wiring, adapter-free), `pack_tests` (the recentring), `gpu_rp_exec.rs` (a deck 1e6 m out, a bound no f32 pattern meets). What it does not see: directions the sample does not name, and errors below `DEVICE_PATTERN_MAX_DB_DEFAULT` |

Single seam: every GPU-resident solve returns through one function, and the gate is
in it. There is no second way to reach that kernel.

## C4 — Ground-model diagnostics

| # | Path | Covered | Evidence |
|:--|:-----|:--------|:---------|
| 1 | CLI low-antenna-over-finite-ground | yes | `apps/nec-cli/tests/sommerfeld_ground_cli.rs` |
| 2 | CLI declined Sommerfeld request | yes | `declined_sommerfeld_geometry_is_reported_not_silent` |
| 3 | GUI / Python **single solve** low-ground | yes | carried by `validate::diagnose`. Since #415 it is raised only on the Hallén arm — the MPIE carries the Sommerfeld surface wave in its Z-matrix, so the caveat describes a limitation it does not have |
| 4 | GUI **sweep** low-ground | yes | `a_sweep_earns_the_caveats_its_range_deserves_not_the_fr_cards`, with `a_sweep_that_stays_high_earns_no_low_ground_caveat` as its mirror. The send is pinned by `the_deck_strip_arrives_before_the_first_point` |
| 5 | CLI distributed low-ground | yes | `the_low_ground_check_uses_the_worst_case_frequency_not_the_first`; with the surface wave in the solve, declined or refused by an old worker: `hosts_solve_with_the_surface_wave_as_the_local_run_does` |
| 6 | GUI / Python declined Sommerfeld | n/a | since #863 both take the default of their basis, which has the surface wave in the solve since #867, and the shared `validate` says a decline; `fnec_py` has `ground_solver=`, the GUI no control |
| 7 | The caveat's **remedy** (FND-217) | yes | named only on the CLI's main command, only on a deck `sommerfeld::correction_verdict` accepts (the same test the solve gates on), and only to a run that has not asked: parity sweep `R-remedy` (`low-dipole-gn2`, with `low-inverted-v-gn2` and `low-two-fed-gn2` for the two halves). Named by `--hosts` in the default basis only, as it refuses the flag in the pulse basis (`the_distributed_caveats_name_the_sommerfeld_remedy_in_the_default_basis_only`). Not named by `sweep --resonance` (no such flag there), the GUI (`gui_surfaces_the_warnings_the_cli_surfaces`) or the bindings (no such option). Every CLI path's remedies are rerun by the parity sweep's `R-remedy/<path>/…` cells (FND-221) |

Row 3's "yes" was unqualified until #399 split it. The check is frequency-dependent,
and a *sweep* is a different frequency from the deck's `FR` card — so covering the
single solve says nothing about the sweep, which is row 4.

Row 4's caveat is computed from the same `validate::swept_low_ground_caveat` the
distributed path uses, so the two describe a range identically. The message send
that carries it to the panel used to be unpinned — inline in `FnecGui::update`,
where deleting it left every test green — and is now covered by
`nec_gui::sweep_stream`, whose tests assert the order of the whole sequence rather
than the presence of each message.

## C5 — Load / TL / NT builder warnings

Malformed `LD`, `TL` and `NT` cards are skipped; the user must learn they were.

> **2026-09-26 (FND-111/FND-123):** an unusable `TL` or `NT` card is now an
> **error**, not a skip-with-warning, and TL/NT are solved as two-port networks
> across the port gaps rather than stamped. The rows below still describe the
> warning-delivery paths; the TL/NT part of this concern no longer applies.

| # | Path | Covered | Evidence |
|:--|:-----|:--------|:---------|
| 1 | CLI | yes | printed in `solve_session.rs` |
| 2 | GUI | yes | collected in `validate_deck` (#369) |
| 3 | Python bindings | yes | raised as `UserWarning` (#370) |
| 4 | Remote worker | yes | `a_skipped_card_warning_survives_the_wire_to_a_real_worker` (subprocess boundary); `a_malformed_card_the_worker_skips_is_reported_not_swallowed`; wire compatibility both ways. The controller's `eprintln` itself is review-verified, not test-pinned |
| 5 | `NT` stamping — GUI, Python, worker | yes | all six assembly sites go through `build_deck_stamps`; `test_nt_deck_matches_the_corpus_reference` |

## C6 — Which `EX` card is the feedpoint

A deck's `EX` cards are not interchangeable. A plane wave has **no** feedpoint —
its tag and segment fields carry NTHETA and NPHI — while types 0 and 5 are delta
gaps and type 4 is a current source that is a feedpoint but is priced differently.
Every site that reports an impedance, or names where one came from, has to answer
this.

| # | Path | Covered | Evidence |
|:--|:-----|:--------|:---------|
| 1 | `build_hallen_rhs` (delta-gap RHS) | yes | through `driven_segments` (C8), whose `match` on `ExcitationKind` has no wildcard; `unknown_ex_type_is_error` |
| 2 | `build_hallen_rhs_paths` | yes | through `driven_segments`; same error channel |
| 3 | `build_excitation` (EFIE voltage vector) | yes | through `driven_segments` |
| 4 | Remote worker | yes | `a_type_5_voltage_source_is_a_feedpoint_here_as_it_is_everywhere_else` |
| 5 | CLI feedpoint rows | yes | `feedpoints`, keyed on the role; `dipole-ex4-freesp-51seg` corpus gate |
| 6 | GUI | yes | `a_plane_wave_is_not_read_as_the_feedpoint` |
| 7 | Python bindings | yes | `test_a_plane_wave_is_not_read_as_the_feedpoint` |
| 8 | CLI distributed diagnostic | yes | `the_caveat_names_the_same_feedpoint_the_worker_reported` |
| 9 | `validate::source_risk_geometry_error` | yes | `a_plane_wave_does_not_trigger_a_source_risk_rejection`; end-to-end `a_receive_only_deck_is_not_refused_for_a_source_it_does_not_have` |
| 10 | `validate::feedpoint_at_junction_warnings` | yes | `an_unrecognised_excitation_is_not_treated_as_a_junction_feedpoint` |
| 11 | MPIE session feedpoint | yes | `driven_segments` (C8 row 6), since FND-305; before that `first_delta_gap_feedpoint`, since [FND-037](findings-ledger.md) closed in #414 — the shared `solve_mpie_session` no longer depends on gates in another function |

Rows 1–3 do not call the reporting seam: building an RHS needs an
`UnsupportedType` error channel that naming a feedpoint does not. Since FND-305
they share one owner instead, `driven_segments` (C8), which carries that channel and
matches on `ExcitationKind` with no wildcard arm, so a new excitation type breaks
the build in one place rather than defaulting into whichever branch was last.

The reporting seam needs no error channel for `Unknown`: every reporting site sits
strictly downstream of `build_excitation`/`build_hallen_rhs`, which reject an
unknown type before any current exists to report.

Rows 8 and 4 are the same call by construction now. That parity used to be a
comment asking two files to be kept in step, and they diverged twice inside a
single review.

---

## C8 — Which drive a segment carries

Two `EX` cards may name one segment. NEC-2 drives it with the last type-0 card plus
every type-5 card (nec2c assigns a type-0 card's field, `matrix.c:748`, and adds a
type-5 card's in `qdsrc`); fnec summed every card until FND-305. The answer has one
owner, `driven_segments` in `crates/nec_solver/src/excitation.rs`; every site below
reads it, and none counts or iterates cards to decide a drive.

| # | Path | Covered | Evidence |
|:--|:-----|:--------|:---------|
| 1 | `build_excitation` (EFIE vector; pulse/continuity read it) | yes | `every_builder_drives_the_segment_with_the_last_type0_card`; `proptest_two_cards_on_one_segment_follow_nec2s_rule` |
| 2 | `delta_gap_sources` → `build_hallen_rhs` (plain Hallén, sinusoidal) | yes | `an_overridden_card_leaves_the_currents_byte_identical`; `every_route_applies_the_rule` (sinusoidal) |
| 3 | `build_hallen_rhs_paths` (conductor paths) | yes | `every_route_applies_the_rule` (paths) |
| 4 | `graph_feeds` (section graph) | yes | `every_route_applies_the_rule` (graph) |
| 5 | Network `driven` list (`solve_with_networks`, first match) | yes | `a_port_on_a_doubly_fed_segment_is_priced_from_the_drive_applied` (beneath the frontends' refusal, the only place it is reachable: a per-card list leaves every frontend test green) |
| 6 | MPIE feeds (`solve_mpie_session`) | yes | `every_route_applies_the_rule` (mpie) |
| 7 | PEC-contact image deck (cards copied in order) | yes | `every_route_applies_the_rule` (image) |
| 8 | CLI feedpoint rows (`build_feedpoint_rows`, `feedpoint_abs_segments`) | yes | `the_last_type0_card_drives_the_segment_as_nec2c` |
| 9 | Input power (`feedpoint_input_power`) for gain and POWER BUDGET | yes | `power_and_gain_follow_the_applied_drive_not_the_cards`; GUI `two_ex_cards_on_one_segment_drive_it_with_the_last_on_both_gui_paths` |
| 10 | Feedpoint pricing — the CLI rows, `fnec_py`, the GUI, the worker and the gain correction's input power, all through `nec_solver::price_feedpoints` / `feed_drives` and `accepted_power_w` (FND-380) | yes | `two_delta_gaps_are_two_feeds_in_deck_order`, `a_tag_0_card_is_named_by_its_resolved_segment`, `a_current_source_needs_its_port_voltage` (`feedpoint.rs`); `a_worker_feed_row_is_priced_from_the_drive_the_solve_applied`; bindings `two_ex_cards_on_one_segment_are_one_row_with_a_warning` |
| 11 | Sommerfeld one-feed test (`correction_verdict`, FND-325) | yes | `a_doubly_fed_single_feed_still_takes_the_sommerfeld_correction` |
| 12 | `--hosts` multi-feed refusal (`more_than_one_feedpoint`) | yes | `a_doubly_fed_single_feed_is_one_distributed_feedpoint_with_its_warning`; `more_than_one_feedpoint_counts_the_feedpoint_rows` |
| 13 | FND-309 source lookup (`source_abs_seg`) | yes | `the_input_impedance_print_finds_the_source_by_its_segment` |
| 14 | Feed caveats (`feedpoint_at_junction_warnings`, `free_end_feed_warnings`, `mpie_low_ground_measured`) | yes | one per driven segment, through the owner |
| 15 | Override warning (`overridden_source_warnings`) | yes | derived from the owner's `overridden` list; `the_last_type0_card_drives_the_segment_as_nec2c` |
| 16 | TL/NT port refusal (`network_on_multiply_fed_segment_error`) | yes | `a_network_port_on_a_doubly_fed_segment_is_refused` (CLI, worker, bindings), `a_network_port_on_a_doubly_fed_segment_is_refused_on_both_gui_paths` |

---

## C7 — Which Hallén basis a deck gets

Plain per-wire, or continuous conductor paths. FND-121 was this decision made in
four places with one diverged: a split inverted-V came back 264.88 + j410.86 from
the CLI and 9.15 - j767.60 from the worker, `status: ok`, `warnings: []`.

The decision itself is one function — `hallen_session::classify_paths` — and the
solves that consume it are two entry points, not one, because two callers cannot
use `solve_hallen_routed`:

- the receive sweep solves the same geometry once per incidence direction, and
  `solve_hallen_routed` takes `&mut ZMatrix` and adds the load columns as one-shot
  deltas, so a per-direction call would stamp them N times;
- `solve_current_source_hallen` must distinguish *reducible* from *unsupported*
  topology, which the routed entry point's `Option` deliberately does not.

Both now go through named exports of the same decision rather than re-deriving it.

| # | Path | Entry point | Covered | Evidence |
|:--|:-----|:------------|:--------|:---------|
| 1 | CLI, local solve | `nec-cli/src/solve_session.rs` `solve_hallen_over_ground` | yes | `apps/nec-cli/tests/receive_junction.rs`; `apps/nec-cli/tests/hallen_basis_routes.rs` (R1–R6, R9, R10) |
| 2 | CLI, receive-pattern sweep | `nec_solver::solve_hallen_planewave_routed` | yes | `apps/nec-cli/tests/receive_junction.rs` |
| 3 | GUI | `nec-gui/src/solve.rs` `solve_hallen_over_ground` | yes | `apps/nec-gui/tests/gui_smoke.rs` |
| 4 | Python bindings | `bindings/fnec_py/src/lib.rs` `solve_hallen_over_ground` | yes | `bindings/fnec_py/tests/test_smoke.py` |
| 5 | Remote worker | `nec_worker/src/solve.rs` `solve_hallen_routed` | yes | `apps/nec-cli/tests/worker_integration.rs`; `apps/nec-cli/tests/hallen_basis_routes.rs` (R14) |
| 6 | Current-source drive, any frontend | `nec_solver::solve_current_source_hallen` | yes | `apps/nec-cli/tests/ex_cards.rs`; `apps/nec-cli/tests/hallen_basis_routes.rs` (R7) |
| 7 | Caveat suppression | `nec_solver::validate` `feedpoint_at_junction_warnings` | yes | `apps/nec-cli/tests/junction_feedpoint.rs` (`split_dipole_fed_away_does_not_warn`, `degree3_tee_junction_fed_now_solves`); `nec_solver::validate` `an_unrecognised_excitation_is_not_treated_as_a_junction_feedpoint` (the warning's positive control, on the deck's own segments: since FND-251 `build_geometry` refuses the one-segment-stem T it fires on) |

Row 6 is the one that reads as redundant and is not. Its arm must tell
`Reducible` from `Unsupported`: a collinear chain is reducible *and* carries a
junction, so the two-way reading refuses `dipole-ex4-collinear-split-51seg.nec`,
which solves today. `reducible_collinear_split_current_source_keeps_the_per_wire_basis`
is that gate, and it fails when the arms are merged.

Row 6 carries straight and collinear wires only. A bent or reversed path, like a
junction, loop or radius step, is refused with `NeedsRoutedSolve`: its solve is
row 1's `solve_hallen_routed`, the only one that sees the run's loads and ports
as gaps (FND-310). The session reaches row 6 only on reducible geometry.

**The route table (FND-504/505, pulse half).** `apps/nec-cli/tests/hallen_basis_routes.rs`
spells one physical wire (λ/2, 14 MHz, 1 mm, 21 segments; R5, R6, R8 and R22 other
antennas from PR 9a on) once per route and asserts the
`diag:` field that proves each route was taken (`route=plain`, `paths`, `graph`,
`contact=yes`, `ground=pec`, `drive=current`, `drive=planewave`, `loads=deck`/`config`,
`mode=distributed`) and its spread from the plain spelling, bounded in
`apps/nec-cli/tests/data/hallen-gate/routes.toml`. No new path: it is evidence on rows 1,
5 and 6, plus `converge` and `match`, which reach row 1 through the main command. On the
pulse basis every route agrees to 1.9e-7 Ω or better except the section graph (0.0738 Ω,
FND-506). The flag's half (PR 4): every case also runs under `--hallen-basis pulse`, which
must print run 1's numbers bit for bit and `current_basis=pulse` (since #827, when `linear`
became the default, run 1 names `pulse` and a plain run must print the linear run's), and under
`--hallen-basis linear`, which must solve where the table says `solve` (R1 pinned 2.5–2.9 Ω
from its pulse Z, the aliases and `EX 4` within 1e-5 Ω of R1's linear Z, R4c within 0.01;
the feed's `NT` against R1 shunted, R9u and R10 against their twins, and R10's load 29–30 Ω
from R1; PR 6, PR 7) and
otherwise be refused naming the route slug the table gives (five slugs since PR 9c);
five flag-only cases (R11 `--solver sinusoidal`, R12 `--exec gpu`, R13 `--exec hybrid`,
R21 `--solver mpie`, R22 `--ground-solver sommerfeld`) pin the usage refusals and the
device's decline. Which basis is asked for and answered in is concern C9.

PR 8a adds five spellings of row 1's conductor-path route (R3o R1's wire in three `GW`s,
R3b a 35° bend, R3e its `EX 4`, R3x two perpendicular wires, R3s a one-segment piece
between two bends), each `route=paths` on pulse. PR 8b solves the first three under
linear (R3, R3o within 1e-5 Ω of R1's linear Z, R3b against its twin and 6.0–6.2 Ω from
R1, R3e against R3b) and refuses R3s as `one-segment-section`; R3x solves since PR 9c. No new path.

PR 9a respells four cases on development antennas, so that a route's first linear solve in
a test is never the gate's own antenna: R5 an inverted L in contact (DC-L, `route=paths`
where the monopole was plain; its twin the L and its image as one free-space path), R6 at
0.10 λ (DG-a), R8 a wave from 45° (DW-a), R22 as R6 over finite ground (DG-f). No new path.
Every file that can ask for the basis is listed in `scripts/linear-basis-allowlist.txt`.

PR 9b solves R5 under linear (against its twin to 2.6e-8 Ω, within 0.777 Ω of nec2c's
limit, `rel_res=n/a` asserted) and adds four grounded cases: R5v a wire 45° off vertical,
which its image bends (solves, against its twin), R5s a riser of one segment
(`one-segment-section`), R5p two grounded wires (solved since PR 9c) and R5j a junction
above the ground (`section-graph`). No new path: contact is `solve_ground_contact` inside
row 1's `solve_hallen_routed`, in both bases.

PR 9c solves several separate conductors under linear, on the route pulse takes (`plain`
when all are parallel, `paths` otherwise). The slug `several-conductors` is gone: a deck
that is no set of open chains has a junction or a loop, which `section-graph` or
`unsupported-topology` names. Solved now, each against a twin: R2p two parallel wires
(R1's copy at 2 m), R9w a `TL` between them (twin: its admittance as an `NT`), R5p two
grounded wires and R6's twin (a pair fed in opposition); R3x two perpendicular wires,
which do not couple and read R1's Z. Two are new: R3t a bent wire beside a skew one, R5g a
grounded wire beside a free one. R2p, R3t and R9w also hold their distance from R1 in a
bracket, since a twin loses the same coupling its spelling does. No new path.

FND-515 (#818): where a wire is cut into straight sections is one function,
`hallen_session::straight_runs`, read by the conductor-path route in both bases
(`section_starts`) and by the section graph (`section_graph`), and so is each section's
frame (`section_tangent`). The third reader of a wire's straightness, the plain route's
collinear merge, has no sections in pulse; the linear basis cuts there too. Held on each by
T1 in `hallen_curved_tests.rs`, `hallen_linear_path_tests.rs` and `section_graph.rs`. No new
path.

FND-504/505, PR 9d (#819): the linear basis's rows take the ground's images from the same
list as pulse's corner term, `hallen_session::corner_sources` (each segment's own piece,
then its image with the weight −Γ), and leave out a wire's own pieces by the same rule,
`CornerSource::acts_on`. No new path; one refusal is gone from two parsers (`cli_args.rs`,
`converge_cmd.rs`), and the Sommerfeld correction (`price_correction`) reads the currents
at the midpoints in both bases.

FND-504/505, PR 9e (#820): a plane wave drives the linear basis through the function a gap
does, `PathLinear::sample`, at midpoint and tip rows alike (`Excitation`), and both bases take
the wave from one list, `IncidentField::terms` (direct, and over a ground reflected): pulse
sums it at a midpoint (`at`), linear integrates it along each piece (`path_entry`).
`plan_hallen_planewave` has no deck, so it asks the geometry's share of the refusal rows,
`linear_geometry_unimplemented`, which `linear_unimplemented` calls too: one copy. Its plan
holds the linear matrix and route; the caller's matrix is read under a pulse plan only.

FND-504/505, PR 9g (#821): no path is new and none is gone. Junctions, loops and radius
steps still refused the linear basis under `section-graph` on every frontend; sixteen
practice decks of theirs (`data/hallen-dev`: DJ, DQ, DS) asserted the refusal, and pulse
solves all of them on `route=graph`.

FND-504/505, PR 9h (#822): one new path, the linear basis on the section graph in free
space (`crates/nec_solver/src/hallen_linear_graph.rs`, `GraphLinear`), beside the path route
(`PathLinear`) behind one type, `LinearRoute`. Which of the two a deck takes is
`hallen_session::graph_of`, the function pulse asks, so `route=` is the same in both bases.
The rows, elements, transverse term and source terms are the path route's functions; the
nodes' rows, the end currents and the elimination are the graph's own. The session's gap,
`EX 4` and network arms call `LinearRoute` and do not know which it is. The slug
`section-graph` is gone and two are new, `section-graph-ground` (asked of the doubled wires
where the antenna touches the ground) and `section-graph-wave`. A change of radius the graph
does not carry is refused where every path route is built, `hallen_linear::linear_paths`
(driven, receiving, over a ground, doubled): `one-segment-section` where a straight run of
one segment keeps the graph from taking the deck, `tapered-wire` inside a `GC` taper, which
`has_tapered_section` asks of a graph's sections too. The receive plan has no
graph in the linear basis: it refuses one by name. Three frontends print the new
near-singular caveat, the CLI, the worker and the Python bindings, from one list,
`validate::solved_system_caveats`; the GUI has it since #825.

FND-504/505, PR 9i (#823): no new path. `LinearRoute` is now the route of a receiving
antenna and of a ground too, on a graph as on the paths: the receive plan holds one
(`into_owned`), a wave's source terms are two functions both routes call (`wave_at`, and
`wave_slope_at` for the nodes' potential rows), and the images are the one list of
`corner_sources`. An antenna standing on perfect ground is a graph of the doubled wires in
free space; what the doubling hides, a riser of one segment, is asked of the deck's own
wires in `linear_geometry_unimplemented`, whether the deck is driven or receiving. The slugs
`section-graph-ground` and `section-graph-wave` are gone, three remain. A receiving solve
returns its pivot ratio as a driven one does, so the near-singular caveat needs no frontend
change; the label of a loop or a radius step is asked of the doubled wires
(`validate::unreferenced_graph_caveats`), a loop the ground closes included. A `--hosts` run
takes that label from the controller, the near-singular caveat from the worker.

FND-504/505, PR 10a (#824): no new path. Both kinds of `LinearRoute` are factored by one
function, `LinearRoute::factor`, after the loads are stamped, and the factors
(`FactoredRoute`, over `factored.rs` `FactoredSquare`) answer every drive: the deck's gaps, a
network port's unit gap, an `EX 4` unit source, each direction of a receive sweep. No solve
takes the matrix again. The path route no longer passes through `solve_normal_equations`,
which pulse and the sinusoidal solver kept until #825, so the near-singular caveat, already printed by
the CLI, the worker and the bindings, now covers separate conductors too.

FND-518 (#825): no new path, and one solve for the five there are. `solve_hallen`,
`solve_hallen_paths`, the plane wave's `planewave_solution`, `solve_hallen_sinusoidal_basis`
and `GraphSystem::solve` all end in `linear::solve_augmented`, which factors a square system
(`FactoredSquare`) and passes a rectangular one, which no session builds, to
`solve_normal_equations`. Its pivot ratio is `Some` exactly when the factorisation ran and
reaches every frontend, the GUI now included (`SolveQuality`); the CLI marks it with the
solver it is of (`validate::PivotRatio`), because the sinusoidal solver has its own limit and
a sweep can hold points of both. The device route is as it was and has none.

FND-504 (#826): no new path. `geometry::build_geometry`, which every Hallén and sinusoidal
solve goes through, splits a straight run of one segment in three beside the free ends it
always split; `geometry::one_segment_runs` lists the runs by the two walks that refuse one
(`section_graph::one_segment_runs`, `hallen_linear::single_piece_sections`). A `GC` taper is
one wire a segment there. `build_deck_geometry` (the MPIE, `pulse` and `continuity`
solvers) is untouched. `one-segment-section` is left to runs under 3 µm, and no parsed deck
reaches `tapered-wire`. The pulse basis's warning on a split run comes from both
geometry-caveat producers, `hallen_geometry_caveats` and `hallen_geometry_caveats_swept`, so the
CLI, the GUI, the bindings and the `--hosts` controller print it; each names the linear
basis its own way (`Remedies::linear`).

## C9 — Which basis a Hallén solve is asked for, and which it answered in

The Hallén current basis (FND-504, FND-505): `--hallen-basis pulse|linear`, default
`DEFAULT_HALLEN_BASIS` (linear since #827). Two halves, both per path. The basis asked for must
reach the session (`solve_hallen_routed`, `plan_hallen_planewave`), which solves
`linear` on separate conductors, in free space, over any ground or standing on perfect
ground, straight or bent,
with voltage or current feeds or under a plane wave, loads and networks, on junctions, loops
and radius steps too, and refuses it on every other route
(`linear_unimplemented`, one of three slugs; PR 6 to PR 9i). Every solve of that route — the deck's gaps, a network port's unit gap, an
`EX 4` source's — goes through `hallen_linear::FactoredRoute::solve` with its own source list;
and the basis the session answered in must be checked against the one asked for
(`HallenBasis::confirm`) before the frontend prints anything — the only way to get the
printable label, `ConfirmedBasis`. A frontend that passes the flag to its check but not
to its session fails with the mismatch text instead of the route's, and one that drops
the flag answers in the default under its label, which the route table's R1 reads as
0 Ω between the bases. Only `pulse` detects a dropped flag: the default
and `linear` are one value. The caveats follow the basis too: FND-505's short-tip caveat
is produced for `pulse` only (`SolverContext::hallen_basis`, and a `basis` argument to
`hallen_geometry_caveats` and `_swept`), pinned by `apps/nec-cli/tests/hallen_gate.rs`
`the_short_tip_caveat_is_not_printed_under_linear` and `crates/nec_solver/src/validate.rs`
`the_short_tip_caveat_is_the_pulse_basis_only`; both of them on perfect ground by
`the_pulse_row_caveats_on_perfect_ground_are_the_pulse_basis_only`.

| # | Path | Asked for → answered in | Covered | Evidence |
|:--|:-----|:------------------------|:--------|:---------|
| 1 | CLI `--solver hallen`, local solve | `nec-cli/src/solve_session.rs` `solve_frequency_point` → `solve_hallen_over_ground` → `solve_hallen_routed` or `solve_hallen_with_surface_wave`; confirmed before `decision_record` and the report | yes | `apps/nec-cli/tests/hallen_basis_routes.rs` (R1–R7, R9, R10: three runs each); `apps/nec-cli/tests/core_flags_contract.rs` `the_hallen_basis_is_printed_before_the_build_line_and_on_the_diag_line` |
| 2 | CLI receive-pattern sweep | `plane_wave_receive_sweep` → `plan_hallen_planewave`, confirmed against `PlaneWavePlan::basis` | yes | `apps/nec-cli/tests/hallen_basis_routes.rs` (R8); `crates/nec_solver/src/hallen_session.rs` `the_receive_plan_refuses_and_answers_as_the_deck_route_does` |
| 3 | CLI `--exec gpu` / `hybrid`, and no `--exec` | `exec_profile::basis_off_the_device` keeps a basis other than `PULSE_ROUTE_BASIS` on the CPU and says so once, `auto_off_the_device` where the host's calibration would have picked the device; `gpu_resident_decline` declines it too, then row 1 | yes | `apps/nec-cli/tests/default_basis_exec.rs` (no `--exec`); `apps/nec-cli/tests/exec_modes.rs` `a_device_mode_without_a_basis_solves_the_default_on_the_cpu_and_says_so_once`; `apps/nec-cli/tests/hallen_basis_routes.rs` (R12, R13); `crates/nec_solver/tests/gpu_resident_decline.rs` `a_linear_basis_run_is_declined` |
| 4 | CLI `--hosts` → worker | `run_distributed_solve` sends `HallenBasis::worker_basis`; the worker (`nec_worker/src/solve.rs`, `from_worker_basis`) refuses by route; the pool checks the reply (`nec_worker/src/pool.rs`), the controller confirms it before printing | yes | `apps/nec-cli/tests/hallen_basis_routes.rs` (R14); `apps/nec-cli/tests/worker_basis.rs`; `crates/nec_worker/src/solve.rs` `the_basis_string_is_parsed_and_linear_is_decided_by_route` |
| 5 | `fnec converge` | its own parser (`converge_cmd.rs`), `probe_config` → row 1 through `probe_feedpoints`; `ProbePoint` carries the confirmed label to `MESH` and JSON | yes | `apps/nec-cli/tests/hallen_basis_routes.rs` (R17) |
| 6 | `fnec match` | forwards the flag to the main command and checks each child record's `hallen_basis` against the forwarded arguments (`solve_deck_feedpoints`) | yes | `apps/nec-cli/tests/hallen_basis_routes.rs` (R18) |
| 7 | GUI | `GUI_HALLEN_BASIS` (the default, no control) → `solve_hallen_over_ground` in `solve_currents`, confirmed; `impedance_lines` prints it | yes | `apps/nec-gui/src/solve.rs` `the_impedance_lines_name_the_hallen_basis` |
| 8 | Python bindings | `hallen_basis=` → `solve_structure` → `solve_hallen_over_ground`, confirmed; the dict's `hallen_basis` | yes | `bindings/fnec_py/tests/test_smoke.py` (`test_the_linear_hallen_basis_solves_separate_wires_and_refuses_others_by_route`, `test_an_explicit_linear_basis_is_the_default_exactly`) |
| 9 | `fnec sweep --resonance` | takes no solver options: `run_sweep_subcommand` asks `DEFAULT_HALLEN_BASIS`, confirmed; `print_result` prints it as `HALLEN_BASIS` | yes | `apps/nec-cli/tests/resonance_contract.rs` `resonance_search_worked_example_converges` |
| 10 | 4nec2 kernel | `KERNEL_ARGS` is fixed: the default basis, named on the NEC-2D report's `SOLVED BY` line (`nec2d_out.rs`) | yes | `apps/nec-cli/tests/nec2d_ground_route.rs` |
| 11 | `fnec calibrate` timing runs | `time_run` (`exec_calibration.rs`) names `pulse`, the only basis the device solves | yes | `apps/nec-cli/src/exec_calibration.rs` `the_timing_runs_name_the_pulse_basis` |

`--solver sinusoidal`, `pulse` and `continuity` use `PULSE_ROUTE_BASIS` and do not follow the
default (`solve_session.rs` `only_the_hallen_mode_follows_the_default_basis`).

---

## Maintaining this

`scripts/check-path-inventory.py` verifies the file cannot rot into fiction: every
cited test file must exist in the tree, and every row marked as a gap must cite a
findings-ledger ID that is really in the ledger. It runs in CI.

It checks references, not coverage — whether a cited test genuinely exercises its
path is a question for the test, not for a grep.
