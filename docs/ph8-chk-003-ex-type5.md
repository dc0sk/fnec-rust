---
project: fnec-rust
doc: docs/ph8-chk-003-ex-type5.md
status: living
last_updated: 2026-09-27
---

# PH8-CHK-003: EX type 5 (voltage source, current-slope discontinuity)

## Requirement / change

Roadmap `PH8-CHK-003` (CP-003, PRT-002): implement EX type 5 runtime semantics so
real 4nec2 decks that use it run instead of failing fast.

## What EX type 5 is

In NEC2, EX type 5 is a **voltage source** applied by the *current-slope
discontinuity* method — an alternative numerical model to type 0's *applied-field*
(delta-gap) method. Both impress a voltage at the source segment; they differ only
in how the source region is discretized.

## Decision: model type 5 as a voltage source via the applied-field method

fnec's Hallén formulation implements the **applied-field** voltage source (type 0).
EX type 5 is therefore modelled as a voltage source through the **same** path, so
its feedpoint impedance equals type 0's.

**What this costs, measured (FND-339).** NEC's current-slope-discontinuity numerics
are *not* reproduced, and nec2c's `EX 5` impedance differs from its own `EX 0` by an
amount that **depends on the mesh and does not converge**. Half-wave dipole, a = 1 mm,
29.9 MHz, centre-fed, nec2c 1.3.1 (2026-12-05), `EX 5` against nec2c's own `EX 0`
(the source-model effect alone, mesh residual of both removed by the ratio):

| segments | nec2c `EX 0` | nec2c `EX 5` | `EX 5` over `EX 0` in R / X |
|:--|:--|:--|:--|
| 21 | 79.004 + j41.448 | 85.060 + j43.919 | +7.7 % / +6.0 % |
| 51 | 79.366 + j41.884 | 86.241 + j45.151 | +8.7 % / +7.8 % |
| 101 | 79.539 + j42.111 | 87.920 + j46.316 | +10.5 % / +10.0 % |
| 201 | 79.655 + j42.281 | 90.624 + j47.939 | +13.8 % / +13.4 % |
| 401 | 79.737 + j42.407 | 95.108 + j50.447 | +19.3 % / +19.0 % |

nec2c's own `EX 0` settles (79.0 to 79.7 Ω) while its `EX 5` climbs 85.06 to 95.11 Ω
(steps of +1.2, +1.7, +2.7 and +4.5 Ω from the first row to the last), on even meshes
too (20 segments 84.485, 400 segments 95.086), and at a = 10 mm from 97.67 to
108.05 Ω between 21 and 101 segments. So there is no converged `EX 5` value for fnec
to be "6 %" or "7 %" away from: the gap is whatever the mesh makes it. Limits of this
evidence: one geometry, two radii, and at 401 segments Δ/a = 12.5; the mechanism was
not investigated and no cause is asserted (FND-372).

fnec gives the type-0 value for both cards, on both solvers (`EX 5` = `EX 0` to
round-off on hallen, mpie, pulse, continuity and sinusoidal). The earlier version of
this note called the gap "about 6 %" and "within fnec's general Hallén-vs-NEC
accuracy envelope"; that envelope was FND-156's bug (wires modelled one segment
short), fixed 2026-09-25, and the "about 6 %" was one mesh's figure. **The earlier
"no portability warning" decision is withdrawn:** a deck with an `EX 5` card now says,
once, that it is solved as `EX 0` (`ParseError::Ex5AsEx0`, in every front-end), in
words that carry no percentage — it is one geometry at one mesh. The trade stays what
it was: **deck portability** (CP-003) over a refusal, but not unflagged. No tolerance
is offered against nec2c, and none is gated: a gate pinned to the current difference
would turn red when the kernel improves, which is a gate that enforces a discrepancy.
What is gated is what the warning says, `EX 5` equal to `EX 0` (`ex_cards.rs`).

## Implementation

- `nec_model::card`: `ExcitationKind::feedpoint_role()` classifies both
  `VoltageSource` (type 0) and `VoltageSourceCurrentSlope` (type 5) as
  `FeedpointRole::DeltaGap`. (An `is_voltage_source()` predicate was added here
  first; it never had a caller and was removed — FND-074.)
- `nec_solver::excitation`: `build_excitation` / `build_hallen_rhs` accept both
  voltage-source types (were type-0-only). Unknown types (≥ 6) still error.
- Type 5 flows through the existing feedpoint/report path unchanged; it solves on
  both `--solver hallen` and `--solver pulse` (like type 0).

## Validation

- **`ex_cards.rs`** — EX type 5 feedpoint impedance equals type 0's to < 1e-3 Ω
  on the reference dipole (`--solver hallen`), the deck says it is solved as `EX 0`
  once, and the `EX 0` deck says nothing (FND-339); type 5 also solves under
  `--solver pulse`.
- **Corpus** — `dipole-ex5-freesp-51seg` now solves (74.23 + j13.9, == type 0; 78.83 + j42.44 since FND-156; its reference is fnec's own regression pin, not nec2c, and both `dipole-ex5-*` rows expect the FND-339 warning);
  `dipole-ex5-pulse-current-freesp-51seg` solves under pulse (−345.6 − j988.0,
  == type 0 pulse). Both had their "is not yet supported" contracts removed.
- The PAR-003 checklist no longer lists the EX5 pulse case as a must-error case
  (only EX1, which is a plane wave rejected under pulse).

## Test results

`cargo test --workspace`: **557 passed**, 0 failed; clippy clean.
`docs/card-support-matrix.md` EX type 5 → **Partial**.

## Remaining

The current-slope-discontinuity source model (for exact NEC type-5 parity) is not
implemented. It is deferred, not given up: the only reference does not converge on the
simplest geometry (above), so a gate could pin one mesh and nothing else, and the
NEC-2 Part I source model is not in the repository.
