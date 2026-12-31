---
project: fnec-rust
doc: docs/python-bindings.md
status: living
last_updated: 2026-12-31
---

# fnec Python Bindings (`fnec_py`)

`fnec_py` is a PyO3-based native extension module that lets you call the
fnec NEC antenna solver directly from Python.

## Prerequisites

| Dependency | Version |
|:-----------|:--------|
| Rust (stable) | 1.75+ |
| Python | 3.9+ (CPython) |
| maturin | 1.x |

Install maturin:

```sh
pip install maturin
```

## Building and installing

```sh
cd bindings/fnec_py
PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1 maturin develop
```

The `PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1` environment variable is required
when using Python 3.14+ (pyo3 0.23 officially supports up to Python 3.13; the
flag enables the stable ABI for forward compatibility).

After `maturin develop` the module is installed into the active Python
environment in editable mode.

## API reference

### `solve_deck_str(deck: str, solver: str = "hallen", hallen_basis: str | None = None, ground_solver: str | None = None) -> dict`

Parse a NEC deck string, solve at the **first frequency** defined by the
deck's `FR` card, and return a dictionary with the feedpoint impedance.

```python
import fnec_py

deck = """
CM Half-wave dipole at 14 MHz
CE
GW 1 51 0.0 0.0 -5.0 0.0 0.0 5.0 0.001
GE 0
EX 0 1 26 0 1.0 0.0
FR 0 1 0 0 14.0 0.0
EN
"""

result = fnec_py.solve_deck_str(deck)
# ...or, for a geometry the Hallen formulation handles poorly:
# result = fnec_py.solve_deck_str(deck, solver="mpie")
print(result)
# {'freq_mhz': 14.0, 'tag': 1.0, 'seg': 26.0, 'z_re': 64.02, 'z_im': -54.67,
#  'z_abs': 84.18, 'z_arg_deg': -40.49, 'hallen_basis': 'linear',
#  'feedpoints': [{'tag': 1.0, 'seg': 26.0, 'z_re': 64.02, 'z_im': -54.67,
#                  'z_abs': 84.18, 'z_arg_deg': -40.49}]}
```

**Return dict fields**:

| Key | Type | Unit | Description |
|:----|:-----|:-----|:------------|
| `freq_mhz` | float | MHz | Solved frequency. |
| `tag` | float | — | Wire tag of the EX feedpoint. |
| `seg` | float | — | Segment number of the EX feedpoint. |
| `z_re` | float | Ω | Resistance (real part of Z). |
| `z_im` | float | Ω | Reactance (imaginary part of Z). |
| `z_abs` | float | Ω | Impedance magnitude. |
| `z_arg_deg` | float | ° | Impedance phase angle. |
| `feedpoints` | list[dict] | — | Every feedpoint, in deck order, each a dict of `tag` … `z_arg_deg` as above (no `freq_mhz`). The keys above are its first element (FND-308). |
| `hallen_basis` | str | — | The Hallén basis the solve answered in, `"pulse"` or `"linear"` (FND-504). Present for `solver="hallen"` only: the MPIE has no Hallén basis. |
| `ground_solver` | str | — | How a real ground (`GN 0`, `GN 2`) was solved: `"rcm"`, `"sommerfeld-applied"` or `"sommerfeld-declined-resolution"`. Present for `solver="hallen"` over such a ground only. |

`solver` selects the integral-equation formulation: `"hallen"` (default) or
`"mpie"`. Any other value raises `ValueError`. The MPIE solver is the one to
reach for on near-ground geometry, where the Hallén formulation is documented as
unreliable — see [mpie-solver-scope.md](mpie-solver-scope.md). Degree-3 (T/Y)
junctions and closed loops solve on `"hallen"` too (its section-graph route,
for voltage-source decks without perfect-ground contact); `"mpie"` is
an alternative there, and the one the warning names for a junction or loop deck
outside that scope.

`hallen_basis` selects the Hallén current basis (FND-504): `None` (the default) is
`"linear"`; `"pulse"` is the basis every fnec up to v0.26.0 solved in, so naming it gives
those releases' method. `"linear"` solves separate
conductors in free space, standing on perfect ground, or over perfect or finite ground
without touching it, each straight or bent and written in
any order or direction, fed by
voltage sources or a current source (`EX 4`) or receiving a plane wave (`EX 1`/`2`/`3`,
`solve_currents_deck_str` only), with any loads and with `TL`/`NT` between
any two segments, on one wire or on two (on a bent or grounded wire or on one of several
those three are covered by identity tests, not by a nec2c-referenced gate family), and in all
of these also junctions of three or more wires, closed loops and wires that change radius (over
or on a ground and under a plane wave they rest on identity tests too; a loop or a change of
radius warns that no trusted reference value exists for it). The result's
`hallen_basis` reads the basis it was solved in, and the two bases' numbers differ (a 21-segment λ/2 dipole at
14.2 MHz: 79.48 + j46.69 Ω, `"pulse"` 78.96 + j43.48). Any other deck
raises `RuntimeError` naming the deck's route, e.g. `the linear Hallén basis
is not implemented for this deck's route (one-segment-section) yet …` for a straight run of
one segment under 3 µm, and saying that `hallen_basis="pulse"` solves it (a longer one is solved in three pieces, and in `"pulse"` raises a
warning that names `hallen_basis="linear"`). Any other
string raises `ValueError("unknown hallen_basis '<s>' (expected: pulse|linear)")`, and
a string given with `solver="mpie"` raises `ValueError("hallen_basis applies to
solver='hallen' only")`. The same keyword, with the same rules, is on `sweep_deck_str`
and `solve_currents_deck_str`.

`ground_solver` selects how a real ground (`GN 0`, `GN 2`) is solved, as the CLI's
`--ground-solver` does: `"rcm"`, one reflection coefficient on the image, which misses the
surface wave of an antenna below about 0.1 λ; or `"sommerfeld"`, with the surface wave in the
solve. `None` (the default) is `"sommerfeld"`, and `"rcm"` with `hallen_basis="pulse"`. Up to
0.27.1 every real ground was solved as `"rcm"`. Without a real ground it changes nothing. Where a
segment is longer than five times its height the surface wave cannot be resolved: the answer is
then the `"rcm"` one, `ground_solver` in the result reads `"sommerfeld-declined-resolution"`, and
a warning names the wires and, except on a taper, how many segments each needs. Any other string raises `ValueError`, and so
does the argument with `solver="mpie"`, which has the surface wave in every solve, and
`"sommerfeld"` with `hallen_basis="pulse"`, which has it in none. The same keyword is on
`sweep_deck_str` and `solve_currents_deck_str`.

Raises `RuntimeError` on parse or solver failure.

### `sweep_deck_str(deck: str, solver: str = "hallen", hallen_basis: str | None = None, ground_solver: str | None = None) -> list[dict]`

Solve all frequency points defined by the deck's `FR` card(s) and return a
list of dicts (one per frequency point), each with the same fields as
`solve_deck_str`.

Raises `RuntimeError` for a deck with no `FR` card. It used to return an empty
list for that deck, at success, while `solve_deck_str` raised — one module
disagreeing with itself, and an empty result standing in for an error (FND-070).
These bindings read frequencies from the deck only; there is no `--sweep-config`
equivalent here.

```python
sweep_deck = """
CM Dipole sweep 14–16 MHz
CE
GW 1 51 0.0 0.0 -5.0 0.0 0.0 5.0 0.001
GE 0
EX 0 1 26 0 1.0 0.0
FR 0 3 0 0 14.0 1.0
EN
"""

records = fnec_py.sweep_deck_str(sweep_deck)
for r in records:
    print(f"{r['freq_mhz']:.1f} MHz  Z = {r['z_re']:.1f} + {r['z_im']:.1f}j Ω")
```

### `solve_currents_deck_str(deck: str, solver: str = "hallen", hallen_basis: str | None = None, ground_solver: str | None = None) -> dict`

Solve the deck at its first frequency and return the current on every segment —
the CLI's `CURRENTS` table:

```python
{'freq_mhz': 14.2,
 'currents': [{'tag': 1, 'seg': 1, 're': ..., 'im': ..., 'mag': ..., 'phase_deg': ...},
              ...],
 'hallen_basis': 'linear'}   # rows: one per segment, in geometry order; amperes, degrees
```

`hallen_basis` is present for `solver="hallen"` only, as in `solve_deck_str`, and
`ground_solver` over a real ground only.

This is the entry point for a **plane-wave receive deck** (`EX 1`/`2`/`3`). A
receiving antenna has no feedpoint, so `solve_deck_str` and `sweep_deck_str` have
no impedance to return for one and raise `RuntimeError` naming this function
(FND-108). It answers driven decks too, through the same solve as the impedance
functions.

The rows are wire currents. Where a feed is also a `TL`/`NT` port, the source
additionally delivers the network branch; that is not a wire current and is not
listed, as in the CLI and nec2c.

```python
receive = """CE
GW 1 51 0 0 -5.282 0 0 5.282 0.001
GE
EX 1 1 1 0 30 0 0
FR 0 1 0 0 14.2 0
EN
"""
centre = fnec_py.solve_currents_deck_str(receive)["currents"][25]
```

## Running the smoke tests

```sh
cd bindings/fnec_py
PYTHONPATH=../../.venv/lib/python3.14/site-packages python -m pytest tests/test_smoke.py -v
```

Adjust the `PYTHONPATH` Python version component to match your environment.

## Solver details

- Defaults to the **Hallen integral-equation solver** (same default as `fnec --solver hallen`), and accepts `solver="mpie"` for the MPIE formulation.
- Ground model, loads (`LD`), and transmission lines (`TL`) are applied.
- Every feedpoint is returned: the top-level `tag` … `z_arg_deg` keys are the
  first, and `feedpoints` is a list with one dict of those keys per feedpoint,
  in deck order — the CLI's `FEEDPOINTS` rows (FND-308).

## Limitations (scaffolding phase)

- No radiation-pattern output, so a receive deck returns its currents but not
  its receive pattern (the CLI computes that).
- Hallen and MPIE only: the pulse, continuity and sinusoidal *bases* that
  `fnec --solver` offers are not selectable from Python. (This line previously
  said "Hallen solver only"; `solver="mpie"` has been accepted since #413 /
  FND-055, so the leading clause was false while the parenthetical was true.)
- `PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1` required for Python 3.14+.
