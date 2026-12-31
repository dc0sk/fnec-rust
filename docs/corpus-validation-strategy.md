---
project: fnec-rust
doc: docs/corpus-validation-strategy.md
status: living
last_updated: 2026-12-31
---

# Corpus Validation Strategy

## Overview

The golden reference corpus is the primary mechanism for measuring numerical parity with NEC2/NEC4 and validating that fnec-rust is production-ready.

This document describes the corpus philosophy, validation process, and CI integration.

## Corpus philosophy

### Reference-centric validation

All numerical work is validated against a **golden reference corpus** run through an external reference engine (xnec2c preferred; 4nec2 fallback when needed). Internal self-consistency testing is necessary but insufficient; we measure against external truth.

### Tolerance matrix is the contract

Acceptance criteria are defined in `docs/requirements.md` (Numerical compatibility tolerance matrix) per metric:

- Input resistance R: ≤ 0.1% relative or ≤ 0.05 Ω absolute (whichever is wider)
- Input reactance X: ≤ 0.1% relative or ≤ 0.05 Ω absolute (whichever is wider)
- Maximum gain: ≤ 0.05 dB
- Pattern gain per sample: ≤ 0.1 dB
- Segment current magnitude: ≤ 0.1% relative
- Segment current phase: ≤ 0.1 °
- SWR: ≤ 0.01 absolute

**Exceeding any tolerance is a CI failure**, not a warning. Tolerance creep is not acceptable.

### Staged corpus growth

The current Phase 1 corpus includes:
1. Half-wave dipole, free space (the ground truth)
2. Half-wave dipole shifted via GM in-place transform (translation-invariance regression)
3. Half-wave dipole, over perfect ground (validates image/Sommerfeld treatment)
4. 5-element Yagi (validates multi-wire coupling and array gain)
5. Loaded dipole (validates geometry edge cases and wire-wire coupling)
6. Frequency sweep (validates frequency-domain convergence)
7. Multi-source case (validates multi-driver support)
8. Multi-source generated via GR (geometry-repeat equivalence regression)
9. Multi-source generated via GM copy (geometry-move equivalence regression)

As phases progress, the corpus grows to include:
- Complex geometries (helix, spirals, bent wires)
- Advanced ground models (Sommerfeld, buried antennas)
- Near-field patterns and edge diffraction
- Very large and very small segmentation (convergence boundaries)

Each corpus case is defined in `corpus/README.md` with:
- Geometry description and NEC deck
- Expected reference result from xnec2c
- Tolerance gates for this case
- Status (captured, validated, etc.)

## NEC-5 validation coverage matrix (PAR-008)

This matrix maps NEC-5 Validation Manual scenario classes to current fnec-rust corpus coverage.
The intent is not to claim full NEC-5 capability; it is to make coverage explicit, tolerance-gated, and auditable.

| NEC-5 validation class | Manual section/theme | fnec-rust in-scope equivalent | Corpus mapping | Gate metrics | Current status |
|:-----------------------|:---------------------|:-------------------------------|:---------------|:-------------|:---------------|
| Thin-wire kernel behavior | 2.1 Thin-wire Kernel | Hallen thin-wire wire-only behavior at resonance | `dipole-freesp-51seg` | R, X | Covered (external reference captured; CI-gated) |
| Source model behavior | Wire source-model comparisons (Section 2 wire modeling themes) | EX type 0 voltage-source behavior in wire-only decks | `dipole-freesp-51seg`, `multi-source` | R, X per source | Covered for EX type 0 (single-source and multi-source corpus cases) |
| Convergence for dipole antenna | 2.3 Convergence for a Dipole Antenna | Frequency behavior around dipole resonance (segmentation expansion tracked separately) | `frequency-sweep-dipole` | R, X trend across sweep | Covered for FR sweep points (segmentation-variant subcases deferred) |
| Wires over ground | 4.1 Horizontal Wires over Ground | Single wire over ideal/perfect ground in current scope | `dipole-ground-51seg` | R, X (+ optional external R/X gates) | Covered for PEC image-method class; deeper external parity tightening remains ongoing |
| Loop antennas over ground | 4.2 Loop Antennas over Ground | One-wavelength square loop over average ground; small and loaded loops are not covered | `square-loop-gn2-21seg` | R, X against nec2c; pattern/gain (future) | Covered for R and X |
| Surface meshing and wire-surface junctions | Surface/junction validation themes (wire+patch classes) | Wire-surface coupling and patch meshing | No current equivalent corpus case | Junction current continuity and field behavior (future) | Out of scope in current architecture |
| Monopole on finite box and patch-ground classes | 3.1 Monopole on a Box | Finite conducting surfaces and mixed wire/surface models | No current equivalent corpus case | R, X, pattern/gain vs reference | Out of scope in current architecture |

### Coverage interpretation rules

- A row is considered covered for PAR-008 scope when at least one reproducible corpus case is mapped and enforced with explicit tolerance gates in CI.
- External-reference depth is tracked separately in each case status and remains a quality dimension for parity tightening, not a blocker for matrix mapping completeness.
- Out-of-scope rows remain explicit and tracked; they are not treated as failures until their phase target is active.

### Out-of-scope rationale (current phase)

- Surface meshing, wire-surface junctions, and finite box/patch classes are out of scope because current solver architecture is wire-focused and does not implement NEC-5 mixed wire/surface capability.
- Ground-case regression is now modeled for GN=1 (PEC image method), but external-reference parity evidence for this class is still incomplete.

### Entry/exit criteria for PAR-008 completion

- Matrix rows above remain synchronized with corpus cases and `corpus/reference-results.json` status.
- Each in-scope row must have at least one reproducible corpus mapping with explicit tolerance gates bound to `docs/requirements.md` metrics.
- Out-of-scope rows must include phase target and rationale until implemented.

### PAR-008 completion status (current)

- Scenario-class mapping is complete for current wire-solver architecture scope.
- In-scope mapped classes have reproducible corpus coverage and explicit tolerance gates.
- Out-of-scope NEC-5 classes are documented with rationale and retained in roadmap/backlog for later phases.
- PAR-008 is therefore considered complete as a coverage-matrix deliverable; deeper external-reference parity work continues under class-specific parity items.

### PH2-CHK-007 traceability matrix (enforced)

This table is the CI-enforced mapping used by `apps/nec-cli/tests/corpus_validation.rs`.
Rows are intentionally explicit about status:

- `in-scope implemented`: must map to one or more existing corpus case IDs.
- `in-scope deferred`: must map to one or more existing corpus case IDs that currently lock deferred/partial behavior.
- `out-of-scope`: must use `-` for corpus mapping.

| Row ID | NEC-5 validation class | Status | Corpus case IDs |
|:-------|:------------------------|:-------|:----------------|
| PH2N5-001 | Thin-wire kernel behavior | in-scope implemented | `dipole-freesp-51seg` |
| PH2N5-002 | Source model behavior (wire source classes) | in-scope implemented | `dipole-freesp-51seg`, `multi-source`, `dipole-ex1-pulse-current-freesp-51seg`, `dipole-ex4-pulse-current-freesp-51seg`, `dipole-ex5-pulse-current-freesp-51seg` |
| PH2N5-003 | Convergence for dipole antenna | in-scope implemented | `frequency-sweep-dipole` |
| PH2N5-004 | Wires over ground | in-scope implemented | `dipole-ground-51seg`, `dipole-gn0-fresnel-51seg`, `dipole-gn2-deferred`, `dipole-gn2-near-ground-51seg` |
| PH2N5-005 | Loop antennas over ground | in-scope implemented | `square-loop-gn2-21seg` |
| PH2N5-006 | Lumped-load and conductivity behavior on wires | in-scope implemented | `dipole-ld-loaded-51seg`, `dipole-ld-per-metre-series-51seg`, `dipole-ld-per-metre-parallel-51seg` |
| PH2N5-007 | Transmission-line networks on wire models (2026-09-26: NEC-2 `TL` layout, solved as a two-port network across the port gaps as in NEC-2; `tl-two-dipoles-linked` nec2c-gated — fnec 85.27+j31.10 vs nec2c 84.826+j31.131. The four decks were migrated from fnec's retired `NSEG TYPE` layout; `-nseg0` keeps its name but now tests length 0 = centre-to-centre distance. FND-111, FND-123) | in-scope implemented | `tl-two-dipoles-linked`, `tl-two-dipoles-linked-seg0`, `tl-two-dipoles-linked-nseg0`, `tl-two-dipoles-linked-seg0-even52` |
| PH2N5-008 | PT/NT network portability behavior (2026-09-26: PT is applied, and NT is solved as a two-port network, FND-123; the NT/PT decks' malformed filler `NT 1 1 26 1 1 26 50.0 0.0` was replaced by well-formed NT cards) | in-scope implemented | `dipole-pt-freesp-51seg`, `dipole-nt-freesp-51seg`, `dipole-pt-nt-freesp-51seg`, `dipole-nt-pt-freesp-51seg` |
| PH2N5-009 | Surface meshing and wire-surface junctions | out-of-scope | - |
| PH2N5-010 | Monopole on finite box and patch-ground classes | out-of-scope | - |

### PH6-CHK-002 traceability matrix

This matrix adds three difficult-geometry wire-only cases that push current-distribution
sensitivity, inter-element coupling, and segment-aspect-ratio stress beyond the
baseline dipole family. Defined in `docs/nec5-frontier.md`.

Rows use the same status vocabulary as the PH2-CHK-007 matrix above. Each deck is gated
against nec2c's settled value within 0.7 Ω in R and in X (FND-578).

| Row ID | NEC-5 validation class | Status | Corpus case IDs |
|:-------|:------------------------|:-------|:----------------|
| PH6N5-001 | Non-collinear wire junction (bent/V-dipole) | in-scope implemented | `vdipole-bent-120deg-51seg` |
| PH6N5-002 | Near-field inter-element coupling (close parallel dipoles) | in-scope implemented | `coupled-parallel-dipoles-51seg` |
| PH6N5-003 | Loaded passive element in multi-wire Yagi | in-scope implemented | `yagi-3elm-loaded-reflector-21seg` |

## Validation workflow

### Step 1: Reference capture (manual, one-time per case)

For each corpus case:

1. Write the NEC deck file (e.g., `corpus/dipole-freesp-51seg.nec`)
2. Run through reference engine:
   ```bash
  xnec2c --batch -j0 -i corpus/dipole-freesp-51seg.nec --write-csv .tmp-work/dipole-freesp.csv
   ```
  If xnec2c hangs in headless Linux (known with some 4.4.x builds), run 4nec2 or EZNEC under Wine/VM and export equivalent impedance/report data.
3. Extract key results (impedance, gain, pattern samples, currents)
4. Record in `corpus/reference-results.json` (manual edit or helper script):
   ```bash
   scripts/import-reference-impedance.py \
     --case dipole-ground-51seg \
     --real 63.12 --imag -18.45 \
    --source "4nec2 or EZNEC (Wine 9.x)" \
    --status "Reference captured via Windows NEC engine under Wine"
   ```

   For full runs, use batch import:
   ```bash
   scripts/import-reference-impedance.py --batch-file .tmp-work/reference-import.json
   ```

   JSON shape remains:
   ```json
   {
     "dipole-freesp-51seg": {
       "feedpoint_impedance": {
         "real_ohm": 79.655201,
         "imag_ohm": 46.731095
       },
       "tolerance_gates": {
         "R_percent_rel": 0.1,
         "X_percent_rel": 0.1,
         "R_absolute_ohm": 0.05,
         "X_absolute_ohm": 0.05
       }
     }
   }
   ```
5. Update `corpus/README.md` status to "Reference captured"

### Step 2: Integration test (automatic in CI)

CI runs `cargo test -p nec-cli --test corpus_validation`:

```rust
#[test]
fn corpus_validation_dipole_freesp() {
    // Run fnec-rust: fnec --solver hallen corpus/dipole-freesp-51seg.nec
    // Extract impedance from output: 79.655201+46.731095j
    // Compare: |79.655 - 79.655| <= 0.05 Ω ✓, |46.731 - 46.731| <= 0.05 Ω ✓
    // Assert pass or fail
}
```

Each test:
1. Runs fnec-rust on the corpus deck with the specified solver
2. Parses the feedpoint impedance (and other metrics if available)
3. Checks against tolerance gates from `corpus/reference-results.json`
4. Fails the entire CI gate if any tolerance is exceeded

### Step 3: Phase gate

Before Phase 1 → Phase 2 transition:
- All corpus cases must have references captured
- All validation tests must pass
- Documented blocker resolution: **BLK-003** (4nec2 report format contract locked; golden corpus results validated within tolerance)

## CI integration

### Local pre-commit

```bash
cargo test                  # Unit tests
cargo test -p nec-cli --test corpus_validation  # Corpus validation
```

### GitHub Actions (`.github/workflows/`)

`corpus-validation.yml` workflow behavior:

1. Runs on every commit to main and PRs
2. Builds/runs the nec-cli test target via Cargo
3. Runs corpus tests: `cargo test -p nec-cli --test corpus_validation`
4. Reports per-case tolerance status (summary table in PR comment)
5. Fails the CI gate if any case exceeds tolerance

Example PR comment:

```
## Corpus Validation Results

| Case | Status | R (Ω) | X (Ω) | Tolerance | Pass |
|:-----|:-------|:------|:------|:----------|:-----|
| dipole-freesp | ✓ | 79.66 | 46.73 | ±0.05 | PASS |
| dipole-ground | ⏳ | — | — | — | SKIPPED (ref TBD) |
| yagi-5elm | ⏳ | — | — | — | SKIPPED (ref TBD) |

**Overall**: 1 pass, 2 skipped, 0 failures ✓
```

## Host tooling dependencies

The following external tools are required for the reference-capture and validation workflow used in this repository:

| Tool | Required | Purpose |
|:-----|:--------:|:--------|
| `gh` (GitHub CLI) | Yes | PR/issue automation, milestone/label management, and workflow integration from terminal runs |
| `jq` | Yes | JSON inspection and extraction in terminal workflows (corpus status, reference field queries) |
| `wine` | Conditional | Run Windows NEC engines (4nec2/EZNEC/NEC2 binaries) when native xnec2c batch execution is unstable |
| `xnec2c` | Preferred | Primary external NEC2 reference engine for golden-reference capture |
| 4nec2 or EZNEC + NEC2 executable (`nec2dxs500.exe`/equivalent) | Fallback | External reference capture path when xnec2c is unavailable or unstable on host |
| `pdftotext` | Conditional | Extract text from NEC-5 Validation Manual for planning and traceability work |

Notes:
- zsh command autocorrect prompts (for example, suggesting `jaq` when `jq` is missing) indicate the originally requested tool is not installed.
- Project workflow assumes `jq` for scripts/commands unless explicitly stated otherwise.

## PAR-002 finite-ground validation slice

This section defines the first validation slice for PAR-002 (advanced ground parity plan).

Objectives:

1. Add at least one finite-conductivity near-ground corpus fixture with stable reference captures.
2. Add explicit tolerance gates for finite-ground impedance behavior (R/X) in `corpus/reference-results.json`.
3. Keep PEC (`GN 1`) behavior independently gated so PAR-002 work cannot regress current ground support.

Capture and gating workflow (PAR-002):

1. Select a simple near-ground geometry that already behaves stably under PEC gating.
2. Capture external finite-ground references (xnec2c preferred; 4nec2/EZNEC fallback).
3. Record source metadata in `corpus/reference-results.json` and define conservative initial R/X gates.
4. Add or update corpus validation expectations so finite-ground cases are CI-enforced.
5. Tighten tolerances only after repeated stable captures across at least two independent runs.

Current PH2-CHK-002 status:

1. Supported low above-ground GN2 class is now corpus-gated via `dipole-gn2-near-ground-51seg`.
2. Unsupported buried active-ground class remains fail-fast via `dipole-gn2-buried-unsupported`.
3. Both contracts explicitly forbid the legacy GN2 deferred-warning text so guardrail and supported-path coverage stay distinct.

Acceptance checklist for PAR-002 closure:

1. Finite-ground corpus fixture(s) are present and documented in `corpus/README.md`.
2. Finite-ground reference values and tolerance gates are present in `corpus/reference-results.json`.
3. `cargo test -p nec-cli --test corpus_validation` passes with finite-ground gates enabled.
4. `docs/nec4-support.md` accurately reflects the GN subset status after implementation.

## Where nec2c is not the reference

nec2c is the absolute gate for fnec's numbers, and a gate is only as good as its
own agreement with the physics. The places in this table are recorded where nec2c itself is
wrong or unconverged, so a difference there is nec2c's. Each entry names the ledger
row that holds the measurement; none of them widens a tolerance anywhere else.

| Case | What nec2c does | What the reference is instead | Row |
|------|-----------------|-------------------------------|-----|
| A sharp 90° apex fed at the bend (free-space inverted-V) | Its error grows with the mesh (1.8 → 2.6 → 3.3 % at 21 → 41 → 81 segments a leg) because its source sits on the segment touching the bend; a same-mesh comparison reads that as fnec's ~3 % | nec2c's own converged value (9× mesh, the feed on the sub-segment at the original segment's midpoint), which fnec's MPIE reaches within 0.6 % | FND-229 (rejected) |
| A wire close to a highly conductive finite ground (`GN 2`, σ ≳ 10⁵ S/m, height ≪ segment length) | Its `GN 2` answer does not tend to its own `GN 1` as σ grows (a horizontal dipole 0.1 m up: 2.05 + j30.42 Ω at σ = 10⁵ S/m against 0.05 + j4.17) | The perfect-ground limit and an independent formulation; for a wire longer than about a wavelength also FND-367 | FND-239, FND-367 |
| A level wire lower than about 0.15 λ over `GN 2` with σ/(ω·ε0) over about 100: sea water at every frequency, σ over 0.02 S/m at 3.5 MHz, over 0.17 at 29.9 | The resistance it says the ground adds falls short: 0.85 of the MPIE's at σ/(ω·ε0) = 300, 0.59 at 600, 0.29 from 2400 on (level λ/2 wire 0.08 λ up); at 0.02 λ up it can be several times too much | fnec's MPIE, which a surface-impedance calculation, `(1 + j)·Rs·∫H² dS / I²` over the perfect ground's surface field, supports within 10 % from σ/(ω·ε0) = 2400 up | FND-555 |
| Any deck over `GN 2` with a point of the structure far from the **image** of another, at any height. The limit depends on the ground: 0.95 λ over 13 / 0.005 and 20 / 0.01 (εr / S/m), 0.83 λ over 13 / 0.03 and 30 / 0.005, 0.58 λ over 30 / 0.03, all but the first from one level λ/2 dipole; other grounds are not measured. For a low antenna the distance to an image is about the distance between the two points; for a level one it is at least twice the height | Its ground part jumps. Over 13 / 0.005 at 14.2 MHz it is within 0.03 Ω of the reference up to 0.97 λ, then off by 0.93 Ω on a one-wave loop 8 m up and 0.66 at 10 m, 0.77 on a level λ/2 dipole 12 m up, 0.36 on an upright one 5 m up, whatever the mesh, and still 0.2 to 0.3 at 20 m. Over 30 / 0.03 a level λ/2 dipole 5 m up (0.69 λ) is 0.33 off. Low and long antennas break by far more: hundreds of ohms beyond 1 λ up to 0.10 λ high, a negative input resistance on a passive 1.5 λ wire at 0.125 λ (−513.74 − j4.64 Ω). On an upright λ/2 dipole up to 2 m from the ground, where only the far ends are past the limit, the error stays at 0.03 Ω. `GN 0`, `GN 1` and free space are unaffected. The cause inside nec2c is not attributed (its source was not read) | `studies/sommerfeld-ground/plane_wave_reference.py`: the ground's part from plane waves and Fresnel's coefficients, sharing no code with either program; it takes the currents from the program, so it checks the ground and not the currents. fnec's default is within 0.001 Ω of it on nine times the mesh over 13 / 0.005 and 30 / 0.03, gated in `surface_wave_cli.rs`. For low long wires also fnec's MPIE and `remainder_oracle.py`. `scripts/nec2c-gn2-separation-limit.py` shows the jump without a reference; both are run by hand when nec2c is upgraded, and no test asserts nec2c's wrong value | FND-367, FND-579, FND-585 |
| A step in radius along a wire | Drifts with the mesh and does not settle: a 0.5 λ wire of 1, 3 and 1 mm thirds in free space reads X = 18.4, 26.6 and 34.0 Ω at 51, 153 and 459 segments, where `linear`, `pulse` and the MPIE read −13.0 to −13.6 | fnec's three methods against each other (within 4 % at 0.4 and 0.5 λ, in free space and over ground); for a short dipole with a step in each arm the electrostatic capacitance, which fnec follows within 1.5 % at steps up to 20:1 and nec2c misses by 5 % at 2:1 and 13 % at 5:1 | FND-252, FND-572 (rejected) |
| An uneven joint of three wires (a tee, a tripod with unlike arms, unlike radii) | Breaks its own reciprocity, by 1 to 3 % of the largest current with one radius and up to 9.5 % with a 5 mm stem on 1 mm arms, at 135 segments an arm as at 15; driven and received currents alike. Three equal arms at 120° keep it within 0.03 % | fnec's MPIE, its driven currents turned into received ones by reciprocity (free space, 14.2 and 29.9 MHz) | FND-564 (rejected) |
| `LD 5` where the skin depth is not well under the wire radius | The surface-impedance limit `dl(1+j)/(2πaσδ)` at every σ: 41.19 + j41.18 Ω at σ = 100 S/m, 1 mm, 29.9 MHz (δ/a = 9.2), 18 times below the segment's 757.88 Ω DC resistance; 4.119 + j4.118 against 7.794 + j2.205 at σ = 10⁴ | The exact internal impedance `γ/(2πaσ)·I0(γa)/I1(γa)`, NEC-2D's value to four figures, bounded below by the DC resistance. *Why* nec2c gives the surface form was not investigated | FND-347 |

`LD 5` with copper (σ = 5.8×10⁷ S/m) is not an exception: the two forms agree
to 0.6 % of 0.054 Ω at 1 mm and 29.9 MHz, and every copper `LD 5` gate against
nec2c keeps its tolerance.

## Adding new corpus cases

To add a new corpus case:

1. Write the NEC deck: `corpus/my-case.nec`
2. Update `corpus/README.md` with case description
3. Add stub to `corpus/reference-results.json` with `null` values and status "Deck created; reference TBD"
4. Run reference capture (manual): `xnec2c --batch -j0 -i corpus/my-case.nec --write-csv ...` (or 4nec2/EZNEC export when xnec2c is unstable)
5. Update `corpus/reference-results.json` with real values
6. Ensure the new case is represented in `corpus/reference-results.json` (the harness is table-driven and reads from the JSON table)
7. Update status in `corpus/README.md`: "Reference captured"
8. Commit together

## Status quo (April 2026)

- ✅ Corpus framework established (`corpus/README.md`, 9 active case families)
- ✅ Regression references and tolerance gates maintained in `corpus/reference-results.json`
- ✅ Validation test is active and table-driven (`apps/nec-cli/tests/corpus_validation.rs`)
- ✅ CI workflow wired (`.github/workflows/corpus-validation.yml`)
- ⏳ External-reference parity capture is still in progress for some classes/cases
- ⏳ Full Phase 1→2 gate remains open pending external-reference closure and deferred scope items

## Next steps

**Immediate (Phase 1):**
1. Complete external-reference captures for remaining in-scope cases (xnec2c preferred, 4nec2 fallback)
2. Keep `corpus/reference-results.json` synchronized with case additions and tolerance-gate intent
3. Keep `.github/workflows/corpus-validation.yml` green and extend per-case summaries where useful
4. Maintain corpus pass status while unresolved/deferred cases remain explicitly documented

**Later (Phase 2):**
1. Expand corpus with complex geometries
2. Add near-field validation cases
3. Add convergence boundary tests (very large/small segmentation)
4. Document corpus sensitivity and interpretation guidelines

## References

- `corpus/README.md` — Corpus case definitions and geometry descriptions
- `corpus/reference-results.json` — Reference results and tolerance gates
- `apps/nec-cli/tests/corpus_validation.rs` — Integration test implementation
- `docs/requirements.md` — Tolerance matrix and numerical compatibility policy
- `docs/roadmap.md` — Phase gates and blocker definitions
