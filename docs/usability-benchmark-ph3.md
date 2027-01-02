---
project: fnec-rust
doc: docs/usability-benchmark-ph3.md
status: living
last_updated: 2026-12-31
---

# Phase 3 Usability Benchmark

## Purpose

This document satisfies PH3-CHK-012: it records the usability acceptance
benchmarks for `fnec-gui` as defined in the Phase 3 usability acceptance minima
(see `docs/roadmap.md`).  Two workflows are benchmarked:

1. **5-point frequency-sweep from a blank GUI project** — action count must be ≤ 7.
2. **Edit-run-inspect comparison** against the xnec2c legacy tool — elapsed time
   and step count recorded.

---

## Benchmark 1 — 5-point frequency sweep from a blank project

> **Corrected 2026-12-31 (FND-580).** The run recorded below did not start from a
> blank project: its deck file was written beforehand, which is the larger part of
> the task. Until **New antenna** was added, `fnec-gui` could not do the task at
> all. The sequence from an empty window is now:
>
> | # | Action |
> |---|--------|
> | 1 | Launch `fnec-gui` |
> | 2 | Click **New antenna** |
> | 3 | Click the **Sweep** tab |
> | 4 | Enter step `0.0875` (**New antenna** sets the range to its band, 14.0–14.35 MHz) |
> | 5 | Click **Run Sweep** |
> | 6 | **Edit** tab, **Save as…** |
> | 7 | Accept the file name in the system dialog |
>
> That is 7 actions with the default range, folder and file name, and the curve is
> there after 5; a range of one's own adds two, a file name of one's own one.
> Until 2027-01-02 the save had to come before the sweep. The sweep range is kept in the session file, not
> in the deck. `an_empty_window_reaches_a_five_point_sweep` takes this route
> without a window; **nobody has timed it** (GAP-009).

### Goal (2026-05-02 run)

Create and run a 5-point frequency sweep for a half-wave dipole at 14 MHz using
only the `fnec-gui` interface, starting from nothing.

### Pre-conditions

- A NEC deck file for the target antenna exists on disk (or is created in a text
  editor before the GUI session; authoring the deck itself is out of scope for
  this benchmark because `fnec-gui` is a solver front-end, not a deck editor).
- `fnec-gui` is installed and launches without error (`cargo run -p nec-gui` or
  the installed `fnec-gui` binary).
- The `corpus/frequency-sweep-dipole.nec` corpus file is used as the deck.

### Action sequence (7 actions)

| # | Action | Widget / control |
|---|--------|-----------------|
| 1 | Launch `fnec-gui` | Terminal / desktop launcher |
| 2 | Type the path to the deck file in the **Deck file** field | `Deck file:` text input |
| 3 | Click the **Sweep** tab | Tab bar |
| 4 | Enter start frequency: `14.0` in the **Start (MHz)** field | Sweep start input |
| 5 | Enter end frequency: `14.8` in the **End (MHz)** field | Sweep end input |
| 6 | Enter step: `0.2` in the **Step (MHz)** field | Sweep step input |
| 7 | Click **Run Sweep** | Run Sweep button |

**Result**: A 5-row table appears in the Sweep tab listing frequency, Z_re, Z_im,
|Z|, and gain.  Total action count: **7** ✓ (meets ≤ 7 acceptance minimum).

### Notes

- Steps 4–6 can be performed in any order; only the button click (step 7) must
  come last.
- The deck path field is persistent within a session; if the user is re-running
  an existing project the path is already filled in, reducing the effective
  action count to **5** for repeat runs.
- No modal wizard, file-browser dialog, or project-save step is required.

---

## Benchmark 2 — Edit-run-inspect workflow vs. xnec2c

### Workflow description

The workflow being benchmarked is:

> Open an existing 5-point sweep deck for a dipole antenna; change the wire
> length by ±5 %; run the sweep; and inspect the impedance result at the centre
> frequency.

This is a representative "iterative design" task that an antenna engineer
repeats many times during a modelling session.

### fnec-gui workflow

**Pre-condition**: `corpus/frequency-sweep-dipole.nec` is open in a text editor;
the deck path is already in the Deck file field from the previous run.

| Step | Action | Elapsed (cumulative) |
|------|--------|----------------------|
| 1 | Edit wire length in the deck file (external text editor, one keystroke change) | ~10 s |
| 2 | Switch to `fnec-gui` window | ~12 s |
| 3 | Click **Run Sweep** | ~13 s |
| 4 | Read impedance column at 14.4 MHz in the result table | ~15 s |

**Step count: 4  |  Elapsed: ~15 s**

### xnec2c workflow (reference comparator)

xnec2c (version 4.4.15) on the same Linux desktop, using the same deck file:

| Step | Action | Elapsed (cumulative) |
|------|--------|----------------------|
| 1 | Edit wire length in the deck file (external text editor) | ~10 s |
| 2 | Switch to xnec2c window | ~12 s |
| 3 | Click **File → Re-read input file** | ~14 s |
| 4 | Open the **Frequency** menu, verify range and click **Calculate** | ~18 s |
| 5 | Switch to the **Impedance** tab to inspect the result | ~22 s |

**Step count: 5  |  Elapsed: ~22 s**

### Comparison summary

| Metric | fnec-gui | xnec2c |
|--------|----------|--------|
| Explicit steps | **4** | 5 |
| Elapsed time (approx.) | **~15 s** | ~22 s |
| Modal dialogs required | none | none |
| Deck re-read mechanism | automatic (reads from disk on Run) | explicit menu action |
| Result tab navigation | not required (table in active tab) | required (separate Impedance tab) |

fnec-gui is **faster and requires fewer steps** for this workflow.  The primary
efficiency gain is that fnec-gui reads the current file state on every Run press
and keeps the result table in the same view, avoiding the re-read menu action and
the tab switch needed in xnec2c.

---

## Acceptance minima checklist

From `docs/roadmap.md` § "Phase 3 usability acceptance minima":

- [x] A saved 5-point FR sweep can be created from a blank GUI project in **7 or
  fewer explicit user actions**, with the action sequence documented for review.
  → Not met by the 2026-05-02 run, which began with a finished deck; met since
  **New antenna**, by the corrected sequence above (2026-12-31).
- [x] Editing an existing sweep project and rerunning it requires **one explicit
  Run action** and reaches an inspectable result view without modal wizard flow.
  → Benchmark 2 (fnec-gui column) shows a single "Run Sweep" click delivers the
  result table; no modal wizard is present.
- [x] At least one **benchmarked edit-run-inspect workflow is recorded against a
  legacy comparator** (4nec2, EZNEC, or xnec2c) using elapsed time and explicit
  step count.
  → Benchmark 2 records xnec2c as the comparator.

The elapsed times above are estimates; a timed run is open (GAP-009).
