---
project: fnec-rust
doc: docs/gui-guide.md
status: living
last_updated: 2027-01-01
---

# fnec-gui user guide

`fnec-gui` is the desktop workbench for the fnec antenna-modelling engine — a
GPU-accelerated, rotatable/zoomable 3-D view beside task-oriented panels for
solving, sweeping, plotting patterns, inspecting currents, and editing the deck.

Launch it from the workspace root:

```sh
cargo run -p nec-gui
```

## Window layout

The window is a single **resizable split** (xnec2c-style):

- **Left — control pane.** The deck inputs and a tab bar: **Solve · Sweep ·
  Pattern · Currents · Edit**. The active tab's results appear below.
- **Right — 3-D viewport.** Always visible, regardless of the active tab.

Drag the divider between the panes to rebalance them.

At the top of the control pane:

- **Deck file** — path to a `.nec` deck. Type it, or click **Browse…** for a
  native file picker.
- **New antenna** — start without a file: the Edit tab opens with the antenna of
  its form (see [A new antenna](#a-new-antenna)), at first a dipole for 20 m, 10 m
  up over average soil. Both path boxes are emptied and everything solved for the
  previous antenna is cleared; the sweep range and the transformer become the new
  antenna's, your solver stays.
- **Vars file** — optional `.toml`/`.json` variable map for decks that use
  `$VAR` tokens. **Browse…** picks one.

Solve, Sweep, Pattern, Currents and the 3-D buttons read the deck **file**. When
that is not what the editor shows (another file, or unsaved changes) a note under
the path rows says which file they read.

A new antenna has no file yet. Until its first **Save as…**, and while the **Deck
file** box is empty, those buttons solve what the editor shows. Each change to the
antenna then clears the results, because they belong to the one before it. After
the save they read the file again: save after a change to see it in the results.
Closing the window does not ask, so an antenna that was never saved is gone.

The GUI keeps paths as text, so a path picked in a dialog that is not valid
Unicode (a file or folder name with a byte that is not UTF-8) is refused: under
the path rows for **Browse…**, as a failed save for **Save as…**. Rename the file
or folder whose name the message shows with an escaped byte.

## The 3-D viewport

| Action | Gesture |
|:-------|:--------|
| Orbit | left-drag |
| Zoom | mouse wheel |
| Pan | middle- or right-drag |
| Reset view | **Reset view** button |

Controls above the view:

- **Load geometry** — parse the deck and draw its wires (no solve). The camera
  frames the antenna automatically. The number of wire segments shown is that of
  the solved mesh: a free wire end's segment is divided in three, so a
  51-segment dipole shows 55.
- **Solve currents** + **Color by |I|** — solve and paint each wire by current
  magnitude (hot = feedpoint peak, cold = tips); a legend shows the mA range.
- **Solve pattern** + **Show pattern** — compute the full-sphere far field and
  overlay a translucent 3-D radiation lobe.
- **Axes** / **Grid** — toggle the xyz axis triad and the z=0 ground grid.

## Solve tab

Click **Solve** to run a single-frequency solve of the deck; the feedpoint
frequency, resistance, reactance, and |Z| are shown. A deck with several sources
lists every feedpoint, in deck order, each named by its wire tag and segment, with
the net input power; the negative-resistance caveat is decided on that net power,
so a phased array's absorbing port is shown, not flagged.

The Solve tab, the Currents and Pattern tabs and the 3-D currents and pattern
views solve **one** frequency: the first point of the deck's governing (last)
`FR` card, which each of them names in its status line. A card of several points
earns a note in the Deck caveats strip saying which point was solved and of how
many. The Sweep tab does not read the card: to solve the other points, enter
their range on the Sweep tab, or run `fnec` on the deck, which solves every point.

> **Solver note.** The **Solver** picker above the tabs chooses between:
>
> - **Hallén** — the default, and the right answer for most decks.
> - **MPIE** — the mixed-potential second solver, a second opinion on the same
>   antenna, independent of the first; close to a finite ground too. It also solves
>   junctions where three or more wires meet and closed loops, as does Hallén, and
>   takes `LD` loads. It refuses `TL` and `NT` cards and a wire that touches the
>   ground; Hallén solves networks, and a wire standing on perfect ground.
>
> A Hallén solve's Solve tab ends with `Basis      : linear`, the Hallén current basis
> it was solved in (FND-504). The window has no control for the basis: for the `pulse`
> numbers it showed up to v0.26.0, run `fnec --hallen-basis pulse` on the deck. An MPIE
> solve prints no such line. Over a real ground (`GN 0`, `GN 2`) a line `Ground     : sommerfeld-applied`
> follows: the ground's surface wave is in the solve (FND-526). `sommerfeld-declined-resolution`
> means a segment is too long for its height, and the ground was solved by its reflection
> coefficient alone, which is far off there; the warning says how many segments it takes. For
> the numbers shown up to v0.27.1 run `fnec --ground-solver rcm` on the deck.
>
> The choice applies to **every** tab — Solve, Sweep, Pattern and Currents — so
> the impedance on screen and the pattern beside it always come from the same
> solver. Changing it clears solved results, because the numbers showing were
> produced by the other one.
>
> On Hallén, a wire with segments too long for its height over a real ground shows a warning
> naming the segments it needs, and the MPIE. A straight run
> one segment long between bends, junctions or radius steps is solved in three
> pieces (FND-504). A radius step, a `GC` taper included, and a closed loop warn that
> no trusted reference exists for them. A deck with such a run under 3 µm is refused
> on Hallén, naming the MPIE or `fnec --hallen-basis pulse`; the view still draws it,
> and the MPIE solves it.
> On MPIE, those warnings are absent.
>
> The MPIE stamps `LD` loads. It has no solve for transmission lines or
> networks: a deck with `TL` or `NT` is **refused** on that solver rather than
> solved with the card ignored. Switch back to Hallén for those decks.
>
> The GUI also surfaces the refusals for ground cards fnec does not model (an
> undefined `GN` type or `GE` flag, `GE 1` without a `GN`, a wire on the ground
> without `GE 1`) and warnings for unsupported loads. The deck editor does not edit
> `GE`; change it in the deck text.
>
> A `GS` scale card stays where it is in the deck. A wire added in the table joins
> the wire block, which comes before a `GS` that follows the wires, so the new wire
> is scaled with the rest — as NEC reads that deck. The same holds for `GX`: a wire
> added before it is reflected too, so it appears twice (or four or eight times).
>
> A deck with a `GA` arc or `GH` helix solves with either solver, within what each takes
> (above). A coil with turns under three wire diameters apart gets a warning with either:
> neither models it well (`cli-guide.md`, the `GH` row).

## Sweep tab

Enter a **Start / End / Step** (MHz) and click **Run Sweep**. Results **stream
in live** — the chart and table fill as each frequency solves.

The **band** buttons (160 m to 2 m) put a band's range in the three fields, and **Wider** doubles
the range round its centre with the same number of points. Neither starts the sweep. The ranges are
the widest of the three ITU regions: what you may use is in your licence.

The range replaces the deck's `FR` card, and expands as `fnec --sweep-config`
expands one (`start + i·step` up to the end, which is included when it lies on
the grid; Start = End is a single point; at most 100 000 points; a step below the
range's resolution, about 1.8e-12 MHz at 1000 MHz, is refused). The deck is
checked at the swept frequencies before the first one solves — a deck whose own
`FR` is unusable still sweeps, and a transmission line that cannot be built at one
swept frequency is refused up front, naming that frequency. The **Deck caveats**
strip above the tabs is asked of the same frequencies: after a sweep it reads "for
the swept range a-b MHz" and describes the sweep (the low-ground and joined-gap
cautions are judged at the lowest swept frequency, load and transmission-line notes
at the same one, the coarse-mesh warning (FND-504) at the highest), so a deck whose own `FR` is unusable shows the same cautions
here that the command line prints for it. A sweep that is refused leaves the strip
empty. The strip describes the last action until the next one refreshes it.

- **Chart** — SWR or |Z| against frequency, with a red **frequency cursor**. With
  several sources the chart, the table and the cursor follow the FIRST feedpoint,
  and the status line says which ("plotting feed tag T segment S (1 of N
  feedpoints)"); every point still carries all of them, and the negative-resistance
  caveat for the sweep is decided on the net input power, as the single solve's is.
- **SWR / |Z|** picker — choose the plotted quantity.
- **Transformer** — the ratio between the antenna and the 50 Ω side, from 4:1 to 64:1 with the
  antenna on the high side, or none. The SWR in the chart, the cursor line and the summary is then
  the one on the 50 Ω side: an end-fed half wave of about 2350 Ω shows SWR 47 without one and close
  to 1 through 49:1. It changes at once, because nothing is solved again. |Z| and the table stay the
  antenna's own. The choice is kept for the next antenna; the chart's title always names it.
- **Frequency slider** — scrub the cursor across the swept range; the readout
  shows the exact frequency, Z, |Z|, and SWR at the nearest point.
- The result **table** is sortable by any column.

When the sweep ends, a **summary** above the chart says what it found, for the range that was swept,
which need not be the one in the fields by then:

- **Lowest swept SWR**, its frequency and the antenna's impedance there. It is the lowest of the
  swept points; the best frequency can lie between two of them.
- **SWR 2 or less** — every such range and its width. The edges lie between swept points, with the
  impedance taken as a straight line from one to the next: on six wire antennas they were within
  0.2 kHz of a fine sweep at the steps the band buttons set, and within 4 kHz at 100 kHz. "From
  below" and "to above" mean that the range reaches the end of the sweep and may go on.
- **Few swept points in the dip**, **A dip may lie between …** — the step is too coarse for this
  antenna. A dip much narrower than the step can be missed without a word, most easily with a small
  loaded antenna or a magnetic loop: sweep with a smaller step if you expect one.
- **Try Wider** — the lowest point is the first or the last one.

### How much to cut

Under the chart, for an antenna from the form of the Edit tab that was not edited since:

- **Lowest SWR wanted at** — the middle of the band, or what you type. After a sweep that has the
  lowest point inside its range, the line below says what to add or cut and where. **Apply** changes
  the model that way; **Undo** in the Edit tab takes it back. Click **Run Sweep** to see the result,
  after a save if the antenna has a file.
- **My own antenna has it at** — the frequency your analyser shows on the real one. The line says
  what to do to that antenna. It needs no sweep, and the model stays as it is.

Both use one rule: the frequency goes as one over the length. Against the solver, one application
left under 5 % of the move in most cases, up to 10 % for a V or a loop near the ground, and more on
2 m. So cut a little less than it says and measure again. Change every wire that is named: with the
upright of a vertical cut and its radials left, a quarter of the move is missing. Wire folded back on
itself counts about as cut off, but that is not modelled, nor is insulation. A move of more than a
tenth is refused: build the antenna for the other frequency.

The transformer is ideal and there is no cable. Both lose power in a real station, which makes the
SWR at the radio look better than these figures, and a real transformer also shifts the dip a little.
An antenna far below 50 Ω, such as a short loaded whip, needs a transformer the other way round,
which is not offered.

## Pattern tab

Enter an azimuth **φ** and click **Run Pattern** for an elevation-plane slice
(θ = 0–180°); the gain-vs-θ table has a bar for each angle. For the full 3-D
lobe, use **Solve pattern** in the viewport instead.

## Currents tab

Click **Run Currents** for the per-segment current-distribution bar chart. For
the 3-D coloured view, use **Solve currents** in the viewport.

## Edit tab — the visual deck editor

Click **Load deck into editor** to turn the deck into editable tables, or
build a new antenna. If the editor holds unsaved changes, both
ask before discarding them; closing the window does not ask. Every
valid edit **previews live** in the 3-D viewport.

### A new antenna

Pick the type, the band, the ground and the height, read what it gives, and click
**Build**. A choice alone changes nothing in the editor.

| Type | Height is that of | Transformer |
|------|-------------------|-------------|
| Dipole, level | the wire, 1 m or more | none |
| Inverted V, legs 30° below level | the top | none |
| Vertical with 4 radials, 45° below level | the feed, where the radials meet | none |
| End-fed half wave with a counterpoise of 0.05 wavelengths | the wire, 1 m or more | 49:1 |
| Delta loop, point up, fed in the level side | the top | 2:1 |

An antenna that does not fit under the height is refused, and the line says what
it needs: the ends of a V stay 1.5 m up, those of radials 0.5 m, the level side of
a loop 1 m.

The lengths are a start, not a cutting list. Each type has one length in
wavelengths for all bands, for bare wire of 1.6 mm. At 4 m up or more the lowest
SWR fell within 2.5 % of the middle of the band; nearer the ground, over other
soil or with insulated wire it lies elsewhere, so cut long and trim. An end-fed
wire on 160 m and 2 m can stay a little above SWR 2 through 49:1. The delta loop
carries the solver's standing note about closed loops.

**Build** also puts the band in the Sweep tab and picks the transformer, so **Run
Sweep** shows the new antenna's SWR at once.

**Wires (GW).** One row per wire — Tag, Segments, x1/y1/z1, x2/y2/z2, radius.

- **+ Add wire** appends a wire; **Del** removes one.
- Invalid input (bad number, radius ≤ 0, zero-length wire) shows a ⚠ reason and
  keeps the last good preview.

**Sources & environment (EX / GN / LD / FR).** An editor per control card in the
deck; the enumerated fields (ground type, load type, frequency step type) are
pick-lists. Use **+ Ground / + Load / + Source** to insert a card a deck doesn't
have yet, and each row's **Del** to remove one. A finite-ground `GN 0` or `GN 2`
that names no medium (ε_r and σ both zero or blank) is average ground, 13 and 0.005
S/m: the parse says so in the deck's warnings, and the ground's fields show 13 and
0.005 from then on, so **Save as** writes `GN 2 0 0 0 13 0.005` where the file said
`GN 2` (nec2c computes NAN for the bare card).

**Actions.**

- **Undo / Redo** (or `Ctrl+Z` / `Ctrl+Shift+Z` / `Ctrl+Y`) — full edit history;
  typing a value coalesces into one undo step.
- **Save deck** writes back over the file the document belongs to — the one it
  was loaded from, or the one the last **Save as…** wrote. That file is shown on
  the *Editing:* line under the editor, and it is **not** necessarily the deck
  path in the box at the top: retyping that box points the Load/Solve chrome
  somewhere else without moving the document. Until v0.18.0 `Save deck` used the
  box, so loading deck A, retyping the box to B and clicking Save truncated B
  with A's text (FND-103).
- **Save as…** opens a native save dialog and rebinds the document to the file it
  writes, so a later **Save deck** goes there too. A new antenna's first save also
  fills an empty **Deck file** box: from then on Solve and Sweep read that file,
  and a later change needs a save before they show it. Changing the
  antenna while the dialog is open leaves the document without that file: save
  again.
- **Apply + Solve** solves the edited in-memory deck and shows the impedance,
  without saving first.

## Session persistence

fnec-gui remembers your last session — deck and vars paths, the sweep range and
chart metric, the camera pose, and the axes/grid toggles — in
`$XDG_CONFIG_HOME/fnec-gui/session.toml` (or `~/.config/fnec-gui/session.toml`).
Reopening the app restores them; load the deck again to redraw its geometry.

## Keyboard shortcuts

| Shortcut | Action | Where |
|:---------|:-------|:------|
| `Ctrl+Z` | Undo | Edit tab |
| `Ctrl+Shift+Z` / `Ctrl+Y` | Redo | Edit tab |

(On macOS, `Cmd` substitutes for `Ctrl`.)
