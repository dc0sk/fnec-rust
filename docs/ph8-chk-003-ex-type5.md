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
to be "6 %" or "7 %" away from: the gap is whatever the mesh makes it.

**What the gap is a function of, measured (FND-372).** The ratio of nec2c's `EX 5`
impedance to its own `EX 0` impedance is nearly real (imaginary part 0.0004 to 0.018
in the table below), so `EX 5` reads as `EX 0` with the current scaled down, and the
scale is a function of the fed segment's length D over its radius a:

> Z(`EX 5`) / Z(`EX 0`) ≈ ln(D / 2a) / (ln(D / a) − 1)

No constant in it was fitted to the table below; the form was tried after the product
(ratio − 1)(ln(D/a) − 1) sat at 0.29 to 0.31 in the first radius's column, and
1 − ln 2 = 0.307. Four radii and D/a from 10 to 980, 5 m wire, 29.9 MHz, centre-fed,
nec2c 1.3.1 (2026-12-06; `scripts/nec2c-ex5-ratio.py` regenerates it):

| a | segments | D/a | nec2c `EX 0` | nec2c `EX 5` | ratio | law | abs(ratio) over law |
|:--|:--|:--|:--|:--|:--|:--|:--|
| 0.1 mm | 51 | 980 | 77.260 + j39.621 | 81.246 + j41.475 | 1.0506 − j0.0019 | 1.0521 | −0.1 % |
| 0.1 mm | 101 | 495 | 77.343 + j39.737 | 81.740 + j41.887 | 1.0563 − j0.0011 | 1.0590 | −0.3 % |
| 0.1 mm | 401 | 125 | 77.424 + j39.866 | 83.396 + j42.902 | 1.0769 − j0.0004 | 1.0802 | −0.3 % |
| 1 mm | 51 | 98 | 79.366 + j41.884 | 86.241 + j45.151 | 1.0847 − j0.0036 | 1.0856 | −0.1 % |
| 1 mm | 101 | 49.5 | 79.539 + j42.111 | 87.920 + j46.316 | 1.1042 − j0.0023 | 1.1057 | −0.1 % |
| 1 mm | 201 | 24.9 | 79.655 + j42.281 | 90.624 + j47.939 | 1.1369 − j0.0016 | 1.1386 | −0.2 % |
| 1 mm | 401 | 12.5 | 79.737 + j42.407 | 95.108 + j50.447 | 1.1921 − j0.0013 | 1.2014 | −0.8 % |
| 3 mm | 51 | 32.7 | 81.272 + j43.574 | 91.638 + j48.535 | 1.1245 − j0.0057 | 1.1234 | +0.1 % |
| 3 mm | 101 | 16.5 | 81.562 + j43.913 | 95.456 + j50.938 | 1.1680 − j0.0043 | 1.1701 | −0.2 % |
| 10 mm | 21 | 23.8 | 84.079 + j45.492 | 97.669 + j50.902 | 1.1520 − j0.0179 | 1.1414 | +0.9 % |
| 10 mm | 51 | 9.8 | 85.173 + j46.340 | 104.990 + j55.555 | 1.2249 − j0.0142 | 1.2392 | −1.1 % |

The same D/a from different (segments, radius) pairs gives nearly the same ratio
(D/a 24.9 at 1 mm and 201 segments, 23.8 at 10 mm and 21: 1.137 and 1.152). On decks
the law was not read from (`--checks`), a prediction that could have failed: even
meshes fed beside the centre within 0.3 %; other lengths and frequencies near
resonance or off it, a square loop, within 1 to 2.3 %; far from a mirror-symmetric
feed (an 8 m or 10 m wire, 50 MHz, an L fed on one arm, a dipole fed a quarter of the
way along) within 6 %, the sign and size right everywhere (ratio 1.04 to 1.15 where the
law says 1.09 to 1.13). Mirror-image feed segments (26 and 76 of 101, the same `EX 0`
impedance 162.710 + j69.164) read +3.1 % and −3.1 %, and the two centre segments of an
even mesh differ, so nec2c's `EX 5` source does not sit at the segment centre: a second,
position-dependent term that shrinks with the mesh. That is consistent with NEC-2
placing the type-5 source at a segment end; it was not verified.

Boundary of the law: 51 segments and up, D/a from 10 to 1000, one frequency band, the
decks above. At 11 and 21 segments the position term dominates (the product is 0.33
to 0.44); below D/a = 8 it fails outright (D/a 4.2: ratio 1.170, law 1.72), where the
thin-wire model is itself outside its range.

So nec2c's `EX 5` is its `EX 0` scaled by a factor that depends on the segment length
over the radius; it does not converge with the mesh at a fixed radius, by construction
(an explicit logarithm of the segment length in the source model, not numerical
noise), and tends to `EX 0` only as the radius goes to zero at a fixed mesh. **The
source of the factor in nec2c was not read** (its source is not on the host that
measured this): whether it is NEC-2's type-5 model as written, which every NEC-2
engine would share, or a nec2c defect is not established, and no cause is asserted.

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

The current-slope-discontinuity source model (for exact NEC type-5 parity, option D)
is **not planned** (FND-372). The target is a mesh-dependent factor on the `EX 0`
answer (above): reproducing it would make fnec's `EX 5` answer depend on the mesh in
the same way, and the only reference does not converge on the simplest geometry, so a
gate could pin one mesh and nothing else. If drop-in numeric parity with 4nec2 on
`EX 5` decks is ever wanted, the law gives its size in advance; reopen FND-372 then
with nec2c's source (or the NEC-2 Part I source model) read, to attribute the factor.
