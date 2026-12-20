---
project: fnec-rust
doc: docs/external/pymininec.md
status: living
last_updated: 2026-12-19
---

# Reference: pymininec (schlatterbeck/pymininec)

External reference captured for **inspiration and cross-validation**, not a
dependency. Recorded 2026-08-21.

- **Repository:** <https://github.com/schlatterbeck/pymininec>
- **Author:** Dr. Ralf Schlatterbeck (Open Source Consulting)
- **License:** MIT (permissive — ideas and, with attribution, code/test vectors
  may be reused; fnec itself is under its own `COPYING`).
- **Language:** Python 3 + NumPy/SciPy.
- **Companion:** `plot-antenna` (matplotlib/Plotly visualisation: elevation /
  azimuth / 3-D / VSWR, HTML export).

## What it is

A modern, vectorised Python rewrite of the 1980s **MININEC3** BASIC code
(Mini-Numerical Electromagnetics Code, US Navy / NOSC). It computes feedpoint
impedance, current distribution, and near/far fields by the **method of
moments** — but in the **MININEC formulation**, which is *different from NEC-2's*
(different basis/weighting and Green's-function handling). This distinction is
the single most useful thing about it for us: it is an **independent third
formulation** alongside fnec's Hallén/MPIE solvers and the `nec2c` oracle.

## Formulation notes

- MoM with pulse-on-segment unknowns. A wire of *N* segments carries *N−1*
  "pulses" (the interior connection points that hold current/loads); junctions
  are handled by explicit topology bookkeeping.
- Impedance matrix via Gaussian quadrature; self/near terms use elliptic
  integrals (now `scipy.special.ellipk`, which fixed typo'd hard-coded
  coefficients in the original BASIC).
- Segmentation guidance: segment length ≤ λ/20; endpoint coincidence matched
  within 1/1000 of the smallest segment (same spirit as NEC's fuzzy join).

## Capabilities (breadth worth noting)

- **Geometry:** straight wires with tapering (unequal segment lengths), **arcs**
  (inscribed-polygon approximation), **helices/spirals** (optional radius
  taper), plus geometry **transforms** — rotate (X/Y/Z), translate, scale
  (optionally per-element).
- **Excitation:** multiple feedpoints, complex voltage.
- **Loads:** simple Z, **series RLC**, **trap** (series RL in parallel with C),
  **Laplace-domain** (arbitrary rational s-domain networks), distributed
  **skin-effect conductivity**, and **insulated-wire** loading (dielectric
  sleeve, per Wu 1961).
- **Ground:** perfect ground; **multilayer media** with linear or circular
  boundaries; **radial-wire** ground screens (count/radius); terrain via height
  variation.
- **Output:** far field (dBi or V/m), near field, feedpoint Z across sweeps,
  current distributions. Sweep = start / increment / step-count.
- **CLI ergonomics:** options readable from files (with comments), shortest
  unique-prefix abbreviation. It does **not** read NEC card decks — its geometry
  language is its own (it can emit BASIC-format input for its own regression).

## Validation approach (methodology to borrow)

- Regression against the **original BASIC** MININEC (versions 9/12/13), run
  through two independent BASIC interpreters (`pcbasic`, `Yabasi`) to separate
  algorithm bugs from interpreter/precision effects.
- 100 % statement coverage via `pytest`; fixtures use `.mini` (input),
  `.pout`/`.bout` (Python/BASIC outputs).
- **Literature benchmark antennas:** 7 MHz dipole, inverted-L, T-antenna, and a
  12-element Yagi — plus Lewallen's straight/bent-dipole examples and the
  Zeineddin near/far-field thesis study.

## Known accuracy character vs NEC-2 (so we compare fairly)

- MININEC's resonant frequency runs **slightly high** (it models an antenna as
  effectively a touch too long).
- Near/far-field magnitudes: the BASIC code reads slightly **high** vs NEC, the
  Python rewrite slightly **low** vs NEC — largely single- vs double-precision
  history.
- Thin-wire assumption violations (fat wires, tight junctions, ground-plane
  contact on helices) give non-physical impedance — same failure class we guard
  against in fnec.

## Measured in fnec's use: validity regime and the H (FND-264, 2026-10-17)

pymininec 1.2.0 (`pip install pymininec` into a scratch venv, not a project
dependency), run with `--option none` and the impedance read from `SOURCE DATA`.

**Regime, as measured at 7.1 MHz.** On a 10 m straight dipole and on the H below
the series converges, then turns away between a segment of 0.0625 m and
0.031 m (stem half n = 80 → 160), at radius 1e-3 and 1e-5 alike, MININEC versions
12 and 13 identical. So at this frequency the limit is segment length, not
segment/radius; frequency was not varied. **Revised 2026-12-19 (FND-490):** on a λ/2 dipole (1 mm) at 7.1, 14 and 28 MHz the turn falls at the same segment count, 160–240 segments (best at λ/240 to λ/320; at 14 MHz X = 43.45, 43.70, 43.65, 43.07, 42.01, 38.69 Ω at n = 80, 120, 160, 240, 320, 480), so it is not a segment length; splitting the dipole into two wires does not move it. With the 0.24 λ result above (a turn at 160–320 segments, λ/1350 to λ/675) a limit in total segment count fits both runs and a limit in segments per λ does not; the two were not varied apart. Its best 14 MHz point, 79.30 + j43.65 Ω, is 2.2 % of abs Z from nec2c's limit (G 2.3 % high), so it cannot referee a gap of a few percent. Inside it, MININEC carries a bias: on
the straight dipole (a = 1e-3, X at n = 10 … 320: −969.9, −965.2, −962.2, −960.7,
−962.0, −972.2) its best point is about 0.7 % more negative in X than nec2c's
limit (21 / 63 / 189 / 567 segments: −988.7, −969.3, −961.2, −957.4, ≈ −954).

**The H** (`corpus/series/h-top-hat-41-25.nec`'s geometry: 10 m stem, 3 m hats,
a = 1e-3): `pymininec -f 7.1 -w 1,2n,0,0,-5,0,0,5,.001 -w 2,m,0,0,5,-3,0,5,.001
-w 3,m,0,0,5,3,0,5,.001 -w 4,m,0,0,-5,-3,0,-5,.001 -w 5,m,0,0,-5,3,0,-5,.001
--excitation-pulse n --option none`, m = 3n/5, one pulse at the stem centre, so
the per-gap figure is Z/2. Per gap at n = 5 / 10 / 20 / 40 / 80: 16.24 − j62.93,
16.47 − j56.25, 16.57 − j52.96, 16.62 − j51.54, 16.62 − j51.61 (n = 80 at the
regime's edge; 160 reads −j54.66, 320 −j68.14). Extrapolated geometrically from
n = 10 / 20 / 40, about 16.64 − j50.5 (from 5 / 10 / 20, −j49.8). fnec settled:
16.695 − j49.78. MININEC sits on the same side of fnec as on the straight dipole,
by about the same amount. nec2c on the extended kernel reads −j53.32 at 27× and
is still moving toward fnec (`apps/nec-cli/tests/converged_reference.rs`).

## Ideas & inspiration for fnec

Ranked by value to us. See the whole-project gap review that accompanies this
note; several of these are logged there as backlog candidates, not commitments.

1. **Use pymininec as an independent cross-validation oracle.** Our validation
   strategy was built to avoid blind `nec2c` parity because fnec's Hallén result
   appeared to differ from `nec2c` *systematically* — since FND-156 (2026-09-25)
   that difference is known to have been a free-end boundary defect, and Hallén
   now tracks `nec2c` to a few ohms on the corpus (remaining: ~4 Ω residual X at
   51 segments; the off-centre-feed error, FND-158, was the missing `sin(k·s)`
   homogeneous term, added 2026-09-26 — bent conductor paths and junction-ended
   wires remain approximate, FND-162). A
   MININEC-formulation code is a genuinely independent third data point: where
   fnec, `nec2c`, and pymininec **all** agree we have high confidence; where fnec
   sits between the other two, formulation bias is a candidate cause — but
   ablate it before accepting it (FND-156's "formulation offset" turned out to be
   a bug). Concretely: add a small opt-in study (like `studies/`) that runs the
   same handful of canonical antennas through all three and tabulates R/X and
   pattern shape, keeping MININEC's known high-resonance bias in mind.
2. **Richer loads — trap and Laplace-domain.** fnec has LD0–LD5 (incl. the newly
   corrected LD5 skin-effect). A **trap** (RL‖C) and a general **Laplace/rational
   s-domain** load would cover trap-loaded verticals/Yagis and matching networks
   that users actually build. Natural extension of the existing `loads.rs`.
3. **Geometry primitives: arc and helix, plus scale/rotate transforms.** fnec
   supports `GW` and `GM` (move); arcs (`GA`) and helices (`GH`) plus a scale
   transform would let users model loops, quads, and helicals directly instead
   of hand-expanding them into wires.
4. **Radial-wire ground screen / multilayer ground.** Directly relevant to the
   vertical-over-ground and unun-vertical cases where fnec currently needs an
   explicit counterpoise (it forbids `z=0` contact). A radial-screen ground model
   would let a base-fed monopole be modelled the way hams actually build it.
5. **Insulated-wire loading (Wu 1961).** A per-segment dielectric-sleeve model —
   matters for insulated antennas and velocity-factor effects; complements the
   distributed skin-effect path.
6. **Named literature benchmarks in the corpus.** Adopt the same canonical set
   (7 MHz dipole, inverted-L, T, 12-el Yagi, Lewallen bent dipole) as named,
   documented fixtures so regressions cite a literature source, not just a prior
   fnec run.

## Cited references (from pymininec)

- Julian, Logan, Rockway (1982), *MININEC: A Mini-Numerical Electromagnetics
  Code*, NOSC TD 516 (ADA121535).
- Logan & Rockway (1986), *The New MININEC (Version 3)*, NOSC TD 938 (ADA181682).
- Lewallen (1991), *MININEC: The Other Edge of the Sword*, QST.
- Zeineddin (1993), *Numerical Electromagnetics Codes* (near-field accuracy
  thesis, Ohio University).
- Cebik (2003), antenna-modelling example series.
- Chipman (1968), *Theory and Problems of Transmission Lines* (skin effect).
- Wu (1961), *Theory of the Dipole Antenna and the Two-Wire Transmission Line*
  (insulated-wire model).
- Burke & Poggio (1981, 1996), NEC method documentation.
