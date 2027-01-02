---
project: fnec-rust
doc: docs/releasenotes.md
status: living
last_updated: 2027-01-02
---

# Release Notes

## 0.31.0 — Mind the gap

The default solver no longer gives a feed another gap when you cut the wire finer, and it solves
arcs and helices.

**Every result of the default solver with a source, a line or network port or a load
changes, also in the GUI and in Python.** A bare wire lit by a plane wave reads what it did. Most
change little: on the 52 decks of `corpus/` and `examples/` with a feed, half move by less than 0.1 %
in impedance and two by more than 1 %. Of all 339 such decks in the repository, many of them coarse
test meshes, 58 move by more than 1 %; the largest change is 24 %, in a deck whose segments are up
to half a wavelength long. **Run a deck again if** its feed has a high impedance, its wire is thick,
its mesh is coarse, or it carries a heavy load per metre.

`--hallen-basis pulse`, `--solver sinusoidal` and `--solver mpie` print the numbers 0.30.0 printed on
all of them; only a figure quoted in the coarse-mesh warning differs.

**The gap of a source** (FND-588), of a `TL` or `NT` port and of a lumped load is now four wire radii
wide, as in `--solver mpie`. It was as wide as the segment allowed, so each finer mesh was a different
antenna. Resistance of a full-wave dipole of 5 mm radius at 200 MHz, where a solve of the tube itself
gives 465.5 Ω:

| | 3 segments | 75 segments |
|---|---|---|
| 0.30.0 | 593 Ω | 326 Ω |
| 0.31.0 | 465 to 467 Ω | 465 to 467 Ω |

Coarse meshes gain most: a full-wave wire in 5 segments was 17 % off in admittance and is 2 %. Some
antennas are now further from nec2c than before, a small square loop and a T among them. On those two,
refining nec2c's mesh moves it toward the new value. What is left, such as a source on the last
segment of a free end, is in the command-line guide under "The gap of a source".

- **Far fields** move with the currents: by under 0.001 dB on a half-wave dipole in 51 segments, and by
  tenths of a decibel on coarse meshes, mostly toward the fine-mesh value. A long wire in segments of
  λ/10 or longer can be further off than before; finer segments remove it.
- **Time.** Each source, port and lumped load adds four or more pieces to the solve. A deck with dozens
  of lumped loads can take several times as long. Past 64 loaded segments the loads keep the old gap,
  and the run says so.

**Loads per metre** (`LD` 2, 3 and 5) settle sooner with the mesh (FND-590). Copper and steel
antennas hardly move. A dipole of thick wire with 4000 Ω of reactance per metre read 105 Ω of
reactance on 45 segments and reads 58, where 45.3 is right; 141 segments give 47.5. On 15 segments
no solver in fnec gets such a load right.

**Arcs (`GA`) and helices (`GH`)** solve in the default solver (FND-587) and with
`--hallen-basis pulse`, also with lines, networks, current sources, plane waves and an end on perfect
ground. Until now only `--solver mpie` took them, and it takes none of those. A `GH` helix
whose turns are less than three wire diameters apart gets a warning with any solver (FND-589): the
capacitance at its feed reads about 12 % low at 1.6 diameters and 30 % low at 1.2. nec2c has the same
error.

**In the GUI,** the line beside the solver picker is right again (FND-586). It said the default solver
could not do junctions or closed loops, and the MPIE no loads.

The Python bindings move to fnec_py 0.21.0: same functions, with the new results, and arcs and helices
in the default solver.

## 0.30.0 — A blank page

The GUI can start an antenna without a deck file, and its editor can be reached in the window it
opens. **No result changes:** all 397 decks in the repository, run on the processor with each of the
four solver choices, give the same report and the same messages as 0.29.0, apart from the
`FNEC_BUILD` line.

**If you copied the SWR formula from `docs/json-output-schema.md` into a script, replace it**
(FND-576). It gave 3.36 for an antenna whose SWR is 2.34. The SWR fnec
shows was right. The correct formula, with Z the feedpoint impedance and Z0 the line's, is
Γ = (Z − Z0)/(Z + Z0), SWR = (1 + |Γ|)/(1 − |Γ|). Z is the complex number, not its magnitude.

**In the GUI:**

- **New antenna** opens the editor with a half-wave dipole for 14.2 MHz to change. **Save as…**
  writes it to a file, which the Solve and Sweep tabs then use. They read files, not the editor, and
  a note now says when the two differ.
- **The window opens at 1280 × 800**, and the tabs, the editor's buttons and the sweep inputs wrap.
  The Edit tab, **Save as…** and **Apply + Solve** were squeezed to slivers in the old one (FND-583).
- **Unsaved changes are safer.** **Load deck into editor** asks before it discards them (FND-581),
  and undoing past a save counts as a change again (FND-584). Closing the window still does not ask.
- The line above the 3-D view no longer describes a result that was cleared (FND-582).

**In the command line,** `--help` works after a subcommand: `fnec sweep --help` prints that
command's usage and exits 0. It was an error, and `fnec worker --help` started a worker (FND-577).

**If you compare fnec with nec2c over real ground,** note that nec2c's `GN 2` goes wrong on larger
antennas (FND-579). What counts is the distance from one point of the antenna to the mirror image
of another:

| Ground (ε_r, σ in S/m) | nec2c's `GN 2` is off beyond |
|---|---|
| 13, 0.005 and 20, 0.01 | 0.95 wavelengths |
| 13, 0.03 | 0.83 wavelengths |
| 30, 0.005 | 0.83 wavelengths |
| 30, 0.03 | 0.58 wavelengths |

Other grounds were not measured.

fnec was compared with an independent calculation from plane waves. On five antennas with a fine mesh
it agrees within 0.001 Ω in what the ground adds to the impedance; nec2c is 0.3 to 0.8 Ω off on four
of them. The test runs with every change from now on, and `docs/corpus-validation-strategy.md` has
the details.

The Python bindings move to fnec_py 0.20.1, rebuilt without a change.

## 0.29.0 — Around the bend

The second solver, `--solver mpie`, is now right on coarse meshes. The default solver sees very
slight bends. It solves long fine curves, and long straight wires of hundreds of cards with rounded
coordinates, several times faster; small antennas with rounded coordinates and joints take longer.
There is a Python package for Python 3.15.

**Every result of `--solver mpie` changes, gains too, also in the GUI and in Python: run those decks
again.** Finely cut dipoles move by
under 1 %, coarse meshes and antennas near an antiresonance by far more. Error in admittance
against the converged value:

| Antenna, segments | 0.28.0 | 0.29.0 |
|---|---|---|
| half-wave dipole, 5 | 24 % | 1.1 % |
| full-wave wire, 7 | 208 % | 3.6 % |
| two-element Yagi, 5 an element | 49 % | 2.0 % |
| ground plane, 4 radials 5 cm over soil, 5 a wire | 8.4 % | 1.1 % |

On the 300 decks in the repository that both versions solve with the MPIE, the impedance is now
nearer the default solver's on every one: 0.5 % from it in the middle and 7 % at most, for 3 % and
132 %.

**Without options, results stay as they are** unless an antenna has very slight bends. Of the 393
decks in the repository the same 359 solve as in 0.28.0, and none changes its impedance. Neither
does any with `--hallen-basis pulse` or `--solver sinusoidal`. A straight wire of many cards with
rounded coordinates may move in the fifth digit.

**What to do when upgrading:**

- **`--solver mpie` refuses two kinds of deck it used to solve,** and names the segment: one with a
  segment longer than about 0.45 wavelengths, and one with a load at a point (`LD` 0, 1, 4) on a
  segment shorter than two wire radii. Use more segments for the first and longer ones for the
  second. Two of the repository's decks are refused now, both for a segment of 0.53 wavelengths.
- **In the MPIE a load per metre (`LD` 2, 3, 5) on the fed segment** no longer adds exactly its own
  impedance to the feedpoint.
- **Update workers and controller of a `--hosts` run together.** A 0.28.0 worker is not recognised as
  older. It still leaves slight bends out, so its points would differ from the others'.
- **Python:** take the package for your version, `cp314` or `cp315`.

**Slight bends** (FND-514). A turn of less than 0.0026° between two cards used to be left out, and on
a long fine curve these turns add up. A one-wave square loop with slightly bowed sides was up to
0.27 % off in impedance at 200 cards a side. Turns down to 0.00026° now count.

- **Give such cards two segments each.** With one segment a card little is gained: a loop of 200
  one-segment cards a side, compared with the MPIE, is 0.18 % off, for 0.20 % before. With two
  segments a card it is 0.03 %, for 0.21 %, and that is what the two solvers differ by on straight
  sides too.

**Speed.** Whole runs on a Ryzen 9 9950X3D, 0.28.0 → 0.29.0:

| Run | 8 threads | 1 thread |
|---|---|---|
| bowed loop, 200 cards of two segments | 6.2 → 0.5 s | 20 → 3.3 s |
| straight dipole, 400 cards, 6 decimals | 6.2 → 2.2 s | 32 → 12 s |
| T, 6 cm cards, 6 decimals | 0.20 → 0.62 s | 1.2 → 4.3 s |
| loop, 6 cm one-segment cards, 6 decimals | 0.22 → 1.06 s | 0.9 → 7.8 s |
| dipole, 501 segments, one card | 49 → 50 ms | |
| the same with `--solver mpie` | 253 → 332 ms | |

The T and the small loop are slower because their rounded joints now count as bends. More decimals
in the coordinates help such decks: with 7 the dipole above takes 0.3 s (0.2 s in 0.28.0).

**Known limits:**

- Thick wire drifts a little as the mesh is refined, in both solvers: `--solver mpie` by about 2 % in
  impedance on a half-wave dipole 214 radii long.
- The limits over real ground listed under 0.28.0 below still hold for the default solver.

The Python bindings move to fnec_py 0.20.0, because `solver="mpie"` gives other results.

## 0.28.0 — Down to earth

fnec now solves antennas over real ground with the ground's surface wave, without any option.
Every earlier version used one reflection coefficient by default, which is far off for low
antennas. The other changes: the default method is closer to the truth on coarse meshes, near
fields over real ground are right, and `--hosts` sweeps lose no points.

**Every result over a real ground (`GN 0`, `GN 2`) changes: run those decks again.** The lower
the antenna, the larger the change. A level half-wave dipole in 51 segments over average ground
(εr 13, 0.005 S/m) at 14.2 MHz, impedance in ohms:

| Height | 0.27.1 | 0.28.0 | nec2c 1.3.1, 9× mesh |
|---|---|---|---|
| 0.025 λ (0.5 m) | 31.0 + j38.0 | 89.0 + j70.7 | 88.9 + j70.6 |
| 0.05 λ (1.1 m) | 35.6 + j48.8 | 68.0 + j54.7 | 68.0 + j54.7 |
| 0.1 λ (2.1 m) | 49.0 + j64.7 | 60.3 + j60.5 | 60.3 + j60.4 |
| 0.25 λ (5.3 m) | 91.7 + j63.6 | 91.0 + j62.4 | 91.0 + j62.3 |

Half a wavelength up it moves by 1 %. Gains change too: the gain of a low antenna was too high, by about 5 dB for a 5 m wire 0.2 m up
at 30 MHz. Received currents 0.1 m up were four times too large.

**In free space and over perfect ground, impedances move a little:** by 0.36 % in the middle and
1.2 % at most on the 41 such decks with a feedpoint in `corpus/`, by up to 2.1 % on wires of few
segments. At a wire's free end the current now falls as on a real tube (FND-529). On coarse
meshes gains and side lobes move as well (FND-511). Measured on a release build of the release
branch against 0.27.1, on the processor, on all 393 decks of the repository: none is newly refused
or newly solved.

**What to do when upgrading:**

- **For the old ground** pass `--ground-solver rcm`, or `ground_solver="rcm"` in Python. The
  impedances are then 0.27.1's but for the change at free wire ends above: mostly about 1 % or less, 6 % for
  two dipoles close together over soil. Loops without a free end read exactly as before. The GUI
  and the 4nec2 kernel have no such option.
- **Update workers and controller together.** Workers of 0.27.1 or older refuse every deck that is
  solved with the surface wave, which is nearly every one over a real ground, and are removed from
  the run with a warning, unless you pass `--ground-solver rcm`.
- **Programs that read the output,** over a real ground and with every solver:
  - The text report has a new line `GROUND_SOLVER` before `FNEC_BUILD`, `fnec sweep --resonance`
    too, and JSON records always carry `gsolver`. In `fnec converge` a `MESH` line has a new field
    `GSOLVER` **before** `BASIS`. The `diag:` line of a `--hosts` run has a new field `gsolver`,
    and in Python the result has a new key `ground_solver`.
  - The value is `sommerfeld-applied`, `sommerfeld-declined-resolution` (solved with the reflection
    coefficient, because a segment is too long), `rcm`, or `mpie-exact`. In the default basis
    `sommerfeld-applied-below-band`, `-applied-uncertain`, `-declined` and
    `-declined-nonphysical` no longer occur.
  - Default runs no longer print the warning about a low antenna.
- **`--output-format nec2d`** solves `GN 0` with the surface wave too, and heads it `SOMMERFELD
  SOLUTION`. It accepts `GN 2`, refused until now, and `--solver mpie` with it. It still refuses
  `GN 2`, with exit code 1, when a segment is too long for the surface wave, or with
  `--ground-solver rcm`.
- **As 4nec2's kernel (`fnec nec2d-kernel`)** the `GN` card's digit decides. `GN 0` is solved with
  the reflection coefficient, as before. `GN 2`, refused until now, is solved with the surface
  wave, but gets no report when a segment is too long for it: low radials are the usual case.

**Unchanged:** `--hallen-basis pulse`, `--solver mpie` and `--solver sinusoidal` print the same
text reports as 0.27.1 on all 393 decks, apart from the new line. Only near fields over real ground
and `--output-format nec2d` change there.

**Fixed, among others:**

- **Near fields over real ground** (`NE`, `NH`) had only the wires' own field, without the one the
  ground reflects (FND-562): 21 to 606 % off on two low wires, now within 0.4 % for E. **The
  printed values change whatever the solver.**
- **`--hosts` sweeps** could lose points to a rounding of the frequency (FND-565) or to one
  outdated worker in the pool (FND-566).
- **`sweep --resonance`** said it had converged where the reactance only jumps past the target
  (FND-567).
- **Patterns of coarse meshes:** the side lobes of a wire of three wavelengths in 31 segments are
  0.22 dB off, for 1.43 (FND-511).

**Known limits over real ground:**

- **A wire with a segment longer than five times its height** is still solved the old way, and is
  far off. Radials a few centimetres up are the usual case. The warning says how many segments
  the wire needs, and names `--solver mpie`.
- **A corner lower than 5 % of its segments' length** can be up to 8 % off in impedance and 11 %
  in received current, **without a warning**. More segments help.
- **A wire less than ten radii above the ground** is solved with a warning: 1 % off at 2.4 radii,
  16 % at 1.05 for a level wire in 1001 segments, 10 % at 2.4 radii for thick ones on ordinary
  meshes. `--solver mpie` stays within 3 % on the level wire.
- **A low wire over sea water** is unconfirmed, and warned of.
- **`GN 0` is solved as `GN 2`**, so it is not nec2c's `GN 0`, a simpler ground: a dipole at
  14.2 MHz over average ground is 76 % from it 0.5 m up, 53 % at 1 m, 20 % at 2 m and 2 % at 5 m.
  It agrees with nec2c's `GN 2` within 1 %. `--ground-solver rcm` is not nec2c's `GN 0` either.

nec2c is no reference where a wire changes its thickness, nor for received currents where three
wires of unequal segments meet: there it breaks the power balance or reciprocity, and fnec does
not (FND-572, FND-564).

**Speed.** Whole runs on 8 threads of a Ryzen 9 9950X3D, median of 7:

| Run | 0.27.1 | 0.28.0 |
|---|---|---|
| dipole, 51 segments, free space | 2.6 ms | 2.8 ms |
| dipole, 501 segments, free space | 50 ms | 48 ms |
| the same 10 m above soil | 74 ms | 92 ms |
| dipole, 51 segments, 101 frequencies, 10 m above soil | 79 ms | 147 ms |
| dipole, 51 segments, pattern of 16 380 directions | 31 ms | 44 ms |
| dipole, 1251 segments, 5 cm above soil | 0.44 s | 0.63 s |

Antennas of many short wires can take 2.2 times as long, wires of many segments close to the ground
up to 3.5 times as long as with `--ground-solver rcm`.

**Upgrading from 0.26.0 or earlier:** read the 0.27.0 section below first; it changed most
impedances.

The Python bindings move to fnec_py 0.19.0.

## 0.27.1 — Close to the wire

Three repairs to 0.27.0: the near field close to a wire, a security problem in the GUI's file
dialogs, and unused processor cores. **Impedances, currents, gains and patterns do not
change:** all 57 decks in `corpus/`, run as written on the processor, give the same report and
the same messages as 0.27.0, apart from the `FNEC_BUILD` line.

**If you have used `NE` or `NH` cards near a wire, run those decks again.** Within about two
segment lengths of a wire every version up to 0.27.0 printed fields that were wrong by up to
thousands of times, without a warning (FND-558). The size of the electric field in V/m beside
a 5 m dipole of 21 segments of 0.24 m, 1 mm wire, 1 V at 29.9 MHz, 0.6 m from its middle:

| Distance from the wire | 0.27.0 | 0.27.1 | nec2c 1.3.1, 9× mesh |
|---|---|---|---|
| 2 cm | 280 | 10.8 | 10.8 |
| 5 cm | 189 | 4.34 | 4.31 |
| 25 cm | 1.27 | 0.906 | 0.900 |
| 1 m | 0.327 | 0.327 | 0.325 |

On eight antennas the electric field from 2 cm to 10 m is now within 1 to 4 % of nec2c on a
nine times finer mesh at the median point. It stays uncertain in nulls, within a centimetre of
a wire tip, and within a segment of a source, a lumped load or a joint of unequal wires;
beside the source of the dipole above, 2 cm from the wire, it reads 4.9 V/m where nec2c reads
5.8. A point inside a wire gets the field at the wire's surface, and a new warning.

**Security, GUI only:** the GUI no longer contains `zbus` (RUSTSEC-2026-0724, FND-559).
Through it another program on the same Linux computer could cut the window off from the
desktop's message bus, and with it from its file dialogs. The dialogs now use the system's own
`libdbus-1`, and `zenity` where that is missing. The CLI and the Python package never
contained it. The program is built from 410 packages instead of 526.

**Speed:** the default method uses every processor core on small antennas too (FND-557); below
128 pieces it used one. Whole runs on 32 threads of a Ryzen 9 9950X3D, median of 15:

| Run | 0.27.0 | 0.27.1 |
|---|---|---|
| dipole, 21 segments | 2.3 ms | 1.7 ms |
| ground plane, 5 wires of 9 segments | 187 ms | 32 ms |
| 30 separate skew wires of 1 segment | 993 ms | 75 ms |

A sweep of more frequencies than there are threads takes as long as before.

**Upgrading from 0.26.0 or earlier:** read the 0.27.0 section below first; it changed most
impedances.

The Python bindings move to fnec_py 0.18.1.

## 0.27.0 — Linear by default

fnec's default method, Hallén, now describes the current on a wire by straight lines
between points instead of steps. This `linear` basis is closer to nec2c and takes bent
wires, junctions, loops, arrays, grounds, loads and receiving antennas. Antennas of a few
hundred segments or more are solved several times faster than in 0.26.0, small ones take a
few milliseconds longer. The rest of the release is about answers that were wrong and said
nothing: where wires touch, taper, cross or run close together, and where a card was read
otherwise than NEC-2 reads it.

**Most impedances change: by one or two percent on finely cut wires, by more on coarse
ones.** Measured on a release build of the release branch against 0.26.0 (built from its
tag), all 57 decks in `corpus/`, run as written on the processor: no deck is newly refused or
newly solved. Of the 45 with a feedpoint the first one moves by 1.5 % of |Z| in the middle and
4.9 % at most. The corpus is mostly one dipole in 51 segments. Sixteen other antennas of 7 to
41 segments a wire (dipoles, inverted Vs, loops, verticals, a Moxon) move by 3.6 % in the
middle, and a three-element Yagi of 11 segments an element by 17 %; each moves towards nec2c on
three times the mesh.

| Deck (Ω) | 0.26.0 | 0.27.0 | nec2c 1.3.1, finer mesh |
|---|---|---|---|
| `dipole-freesp-51seg` | 79.33 + j45.04 | 79.59 + j46.37 | 79.66 + j46.65 (9×) |
| `dipole-ground-51seg` | 74.76 + j42.78 | 75.01 + j44.10 | 75.07 + j44.38 (9×) |
| `yagi-5elm-51seg` | 8.35 + j54.51 | 8.17 + j57.18 | 8.14 + j57.71 (9×) |
| `u-one-segment-negative-r-freesp` | −2.12 − j444.86 | 2.25 − j444.67 | 2.27 − j448.82 (3×) |

Of the 143 judged rows of the Hallén gate, decks held to nec2c's converged values, `linear`
fails none and `pulse`, the old basis, 85.

**What to do when upgrading:**

- **For the old basis** pass `--hallen-basis pulse`, or `hallen_basis="pulse"` in Python.
  The corpus then reads as in 0.26.0 to 0.0005 %, except the U with a one-segment
  side in the table above, which moves by 2.4 %: `pulse` was repaired too (see Fixed). The
  GUI, the 4nec2 kernel and `fnec sweep --resonance` have no such option.
- **Update workers and controller together.** A worker of 0.26.0 or earlier refuses the
  new default.
- **The graphics card solves `pulse` only.** In the default basis the solve stays on the
  processor, with `--exec gpu` too, and says so. If you use the card with
  `--hallen-basis pulse`, run `fnec calibrate` again: an older calibration is refused.

**Breaking for deck and CLI users:**

- **An indented card is a comment** (FND-329), as in nec2c, with a warning when it looks like
  a card. `#` starts a comment line. A line led by a tab is refused.
- **A group of `LD`, `EX`, `TL` or `NT` cards interrupted by another card starts over**
  (FND-327), as in nec2c, with a warning naming what was dropped.
- **`EX 0` with no voltage, or with 0 V written, drives 1 V** (FND-328), as in NEC-2, with a
  warning. A second source set to 0 V to short a port is now driven, which changes the result.
- **Refused now, most by card, field and line:** a field that is not a number on a card fnec
  ignores, on `EN` or in a field it does not use, a comment after such a card included
  (`XQ 'note`; FND-345, FND-370); a negative `GW` tag (FND-337); `NE`/`NH` with a count of 0
  (FND-373); a finite `GN` with a negative permittivity (FND-375); two wires that cross at
  mid-span, whatever their tags (FND-343); a `TL`/`NT` network on a grounded antenna lit by a
  plane wave (FND-553); points under a micrometre apart that are not joined (FND-543); `RP`,
  `NE` and `NH` cards of more than 1 000 000 points together (FND-332).
- **`fnec sweep --resonance`** refuses a template with several frequencies or several driven
  segments (FND-417, FND-427).
- **`fnec converge`:** `SETTLED true` no longer promises an extrapolated value, and there is a
  new class, `not-contracting` (FND-523). Wires that a finer mesh would join or part are
  refused (FND-545).
- **Machine-read output:** the text report gains `HALLEN_BASIS` before `FNEC_BUILD`, the
  `diag:` line `current_basis` and new `gsolver` values, JSON records `hallen_basis` and
  `gsolver`; JSON numbers are written in their shortest form (`14.0`, `1e-5`; FND-429). `fnec converge` prints
  `BASIS` on each `MESH` line and a new `TAIL_KIND_R … MESHES_LEFT` line; the NEC-2D report's
  `SOLVED BY` line names the basis. A sweep's run-level lines on stderr now follow its points. A local
  `bench_csv:` record ends in a new field, `run_exec` (FND-478), and a benchmark history
  needs an `elapsed_form` column (FND-454).

**Breaking for Rust library users:** the public Hallén functions take a `HallenBasis`, and
some now return `Result` (FND-504); the changelog lists them.

**Fixed, among others:**

- **Loops, folded dipoles and stepped elements written on one tag** were solved as one
  straight wire (FND-335): a 2.5 m square loop read 48 + j104 Ω and
  now reads 107 − j152; nec2c 110 − j152.
- **Tapers in many small steps** were solved as one radius (FND-549), and **finely curved
  wires** as straight ones (FND-515).
- **Thick wire in very short pieces** could move the impedance of a dipole beside it by more
  than 10 Ω (FND-518).
- **`--ground-solver sommerfeld`** could be up to 500 times off on a coarse mesh (FND-325) and
  was wrong with a card written backwards (FND-556). It now declines what it cannot resolve,
  and warns where its correction is too large to trust (FND-415).
- **A phased array's absorbing port** is no longer called physically impossible (FND-330).
- **A distributed sweep** could print answers against the wrong frequency when a remote
  shell wrote to its output (FND-326).
- **A large deck on an AMD graphics card** could reset the card (FND-420).

**New warnings** name wires that touch without being joined (FND-534), an end just above the
ground (FND-539), a feed or load inside another wire (FND-540), a mesh coarser than λ/20
(FND-504), a `GN` that names no medium (FND-338) and, in the default basis, every closed loop
and every change of radius, for which there is no trusted reference value.

**Speed.** Whole runs on 8 threads of a Ryzen 9 9950X3D that was also busy with other work,
median of 7, against 0.26.0:

| Run | 0.26.0 | 0.27.0 |
|---|---|---|
| dipole, 51 segments | 3 ms | 7 ms |
| dipole, 501 segments | 0.23 s | 0.09 s |
| dipole, 1501 segments | 11.9 s | 0.73 s |
| dipole, 51 segments, 101 frequencies | 20 ms | 74 ms |
| ground plane, 5 wires of 21 segments | 0.27 s | 0.35 s |
| ground plane, 5 wires of 101 segments | 5.5 s | 0.43 s |

**Security:** a `hosts.toml` value beginning with `-` can no longer reach ssh as an option,
which could run a local command (FND-449). `url` 2.5.9 and `serde_json` 1.0.157 carry the
fixes for RUSTSEC-2026-0592, -0649 and -0650.

**Unchanged:** `--solver mpie` and `--solver sinusoidal` read as in 0.26.0 to 0.01 % on the
sixteen antennas above.

**Known limits:** wires that change thickness have no reference value, because nec2c does not
settle there; loops and junctions over real ground were checked by identities only; `linear`
with `--ground-solver sommerfeld` reads a short tilted wire about 0.6 Ω high in reactance
(FND-526). Low over sea water and other well conducting ground nec2c is no reference either
(FND-555). All comparisons here are with other calculations, not with measured antennas.

The Python bindings move to fnec_py 0.18.0: the changes above reach them too, and result
dicts gain `hallen_basis`.

Ledger: 321 findings at v0.26.0, 527 now; 14 are open, none rated high.

## 0.26.0 — As NEC-2 reads it

Most of this release reads a deck the way NEC-2 reads it. fnec chose a card's layout by
counting its fields, read tag 0 as a wire tag, summed two `EX` cards on one segment,
and accepted fields it never used: `RP`'s mode and XNDA digits, `GN`'s radial screen, a
fraction in an integer field. Each is now read as nec2c 1.3.1 reads it, or refused by
name with the rewrite. Two new commands, `fnec match` and `fnec converge`, and the JSON
report carrying every feedpoint, are the additions.

**Answers move on decks that solved before.** Measured on a release build of the
release branch (main 7345002 plus the version bump) against the published 0.25.0
binary, over all 57 decks in `corpus/`, run as written:

| | 0.25.0 | 0.26.0 |
|---|---|---|
| 49 decks (five of them refused by both, with the same message) | — | the same bytes, apart from the `FNEC_BUILD` line |
| the seven `dipole-*pt*` decks (`PT 0 1 26 0`) | 51 `CURRENTS` rows | the one row the card selects, segment 26 (FND-299) |
| `dipole-ex4-gn2-near-ground-51seg` | source current `1 + j0` | `1 − j5.6e-17` (`-0.000000` in `FEEDPOINTS`); the impedance is unchanged |
| the `diag:` line of the 52 decks that solve (stderr) | `sin_rel_res=0.000000e0` | `n/a` where the route computes no residual, and a new `fill_exec` field (FND-306, FND-293) |

**Breaking for deck and CLI users** — each refused card names its rewrite:

- **Cards are read by position** (FND-284). The 4-field `FR 0 1 29.9 0` is refused:
  write `FR 0 1 0 0 29.9 0`. The 7-field `RP` with a real XNDA is refused: write the
  8-field card. Decks the GUI saved before this release used the 4-field `FR`.
- **Tag 0 names an absolute segment number** (FND-282). `LD 4 0 11 11 …` loaded segment
  11 of every wire; it now loads absolute segment 11. Write one card per tag to load a
  segment on every wire.
- **`PT` selects as NEC-2 does** (FND-299): a range restricts the print with `I1 = 0`
  too. To print one tag's currents, write `PT 0 t 1 n`.
- **`RP`'s XNDA thousands digit no longer normalizes** (FND-298): a 4nec2 deck's
  `RP 0 … 1000 …` stops printing `NORMALIZED_PATTERN`; write `0500` to ask for it. The D
  digit now reports directive gain.
- **Refused now:** `RP` modes 1–6 (FND-285); `GN`'s radial screen over a finite ground
  (FND-283; model the radials as wires under `--solver mpie`); a negative `LD` type
  (FND-292); a fraction in an integer field, and a negative count or segment reference
  (FND-300); `EX` I4 units digits 2–9 on a voltage source (FND-309); a `TL`/`NT` port on
  a segment two `EX` cards drive (FND-305); `--output-format nec2d` with
  `--ground-solver sommerfeld` over a finite ground (FND-286); `--hosts` on a deck with
  more than one feedpoint (FND-304); a `--sweep-config` range whose step is below its
  resolution (FND-316). `GD` is now ignored with a warning instead of refused.
- **Two `EX` cards on one segment apply the last** (FND-305), as nec2c does; fnec summed
  them. The impedance is the same either way, the currents, gain and power are not.
- **Machine-read records:** the `diag:` line and `--bench-format csv` print `n/a` (JSON
  `null`) for a residual the route did not compute, where they printed `0` (FND-306);
  the `diag:` line gains `fill_exec` before `solve_exec` (FND-293). A `--hosts` worker's
  error for a task whose deck and frequency are both bad now reports the deck, and its
  frequency message starts `frequency_hz:` (FND-290).

**Breaking for Rust library users:** `nec_solver::solve_current_source_hallen` returns
`CurrentSourceError::NeedsRoutedSolve` for a bent or reversed conductor path (FND-310),
as it has for a junction or loop since FND-211; call `nec_solver::solve_hallen_routed`.
No frontend reached that arm. `nec_solver::linear_range_mhz` and its `RangeError` (with
`StepBelowResolution`, FND-316) are new in this release, so they break nothing.

**Not breaking (additive):** the JSON report's `feedpoints` array (FND-291) and
`input_impedance` object (FND-314) — v1 consumers are unaffected and the top-level
fields are still the first feedpoint's; `fnec_py`'s `feedpoints` list (FND-308); the
text report's `INPUT_IMPEDANCE` section (FND-309; `FORMAT_VERSION` stays 1); new caveats
on stderr for a feed at a free wire end (FND-294) and a driven `TL`/`NT` port there
(FND-311), and for a Hallén residual above 1e-5 (FND-302, `--hallen-residual-caveat`).

**Added:**

- **`fnec match`** gives every lossless L-network that presents a target impedance at
  the feedpoint, typed or solved from a deck; text and `fnec-match/1` JSON. Unit tests
  on `nec_solver::lnetwork` and the CLI contract test `match_contract.rs`.
- **`fnec converge`** solves a deck meshed 1×, 3× and 9× finer and says whether the
  feedpoint has settled, with the extrapolated limit of a settled series; text and `fnec-converge/1` JSON.
  `converge_contract.rs` pins its series on the corpus dipole to fnec's own measured
  values (9×: 79.6473 + j46.3620 Ω) and recomputes its verdict from them; nec2c's 27×
  value there, 79.710 + j46.719 Ω, is quoted beside it, not gated.
- **Every feedpoint in JSON and in `fnec_py`**, and `EX` I4's input-impedance table in
  the text report and in JSON.

**Fixed, among others:** a GPU-resident solve is checked against the f64 problem and
declines to the CPU above 1e-4 (FND-307), and a device lost during a readback declines
instead of aborting `fnec` (FND-321); the GUI's sweep and the worker check the
frequencies they run, through one range expander (FND-290, FND-297 c); one definition of
the physical constants, which moves ε0 by under 10⁻⁹ relative and MPIE reactances by 1
in the sixth decimal (FND-297 b); the NEC-2D report prints a negative-σ ground as the
solve uses it (FND-303). The changelog lists each with its numbers.

**Evidence:** the nec2c numbers behind these changes are held by tests that compare
fnec with values recorded from nec2c 1.3.1 runs — `tag_zero_nec2c.rs`
(`LD 4 0 11 11 0 1000`: nec2c 22.282 + j1060.1 Ω, held within 8 % of |Z|, a band that
tells the right segment from a wrong one), `rp_cards_nec2c.rs`,
`two_sources_one_segment_nec2c.rs` (|I| within 3 % of nec2c's 5.4722e-3 A), `dipole_shared_limit.rs` (FND-315) — and the
card-field disposition table (`card_matrix.rs`, `card_field_reach.rs`) holds every field
of every card to being used, refused or ignored with a warning. These are reference
gates against nec2c, not field measurements.

**Release tooling:** the Mint release tag workflow takes an optional `sha` input to tag
a release commit behind main's tip (FND-322; see `docs/release-process.md`), and the
findings-ledger checker now requires a `fixed` row to name its fixing PR (FND-317,
FND-323). Neither changes what fnec computes.

The Python bindings move to fnec_py 0.17.0: the parser and solver changes above reach
them too, and solve and sweep dicts gain `feedpoints`.

Ledger: 281 findings at v0.25.0, 321 now (FND-282 to FND-323; 312 and 313 were never
assigned), none open; FND-005 stays deferred.

## 0.25.0 — Where wires meet

Most of this release is about the places where wires meet: ends a hair apart, segments
drawn on top of each other, a feed beside a bend or a junction, a loop with a run one
segment long. Decks there used to solve silently to a wrong answer. Each is now solved
the way nec2c solves it, refused by name, or carries a caveat that names the cause.

**One change moves answers on decks that solved before: `LD 2` and `LD 3`** (FND-280).
NEC-2 defines both per metre of segment, type 2 as a series RLC and type 3 as a parallel
RLC. fnec read type 2 as a lumped series R + L and type 3 as a lumped series R + C. A deck
using either now gives nec2c's reading. **To keep a lumped load, write it as `LD 0`
(series) or `LD 1` (parallel).** The two corpus decks are renamed
`dipole-ld-per-metre-series-51seg` and `dipole-ld-per-metre-parallel-51seg`.

Measured on a release build of the release branch (main 693d653 plus the version bump)
against the published 0.24.0 binary, over all 57 decks in `corpus/`:

| | 0.24.0 | 0.25.0 |
|---|---|---|
| 53 decks | — | the same bytes, apart from the `FNEC_BUILD` line |
| `dipole-ld-per-metre-series-51seg` | 89.331 + j134.258 Ω | 81.403 + j63.518 Ω (FND-280) |
| `dipole-ld-per-metre-parallel-51seg` | 89.331 − j11163.058 Ω | 81.403 + j45.037 Ω (FND-280) |
| `split-v-conductor-path-freesp` | 274.8166 + j452.4096 Ω | 274.8186 + j452.4146 Ω, the corner term at a real bend (FND-281) |
| `u-one-segment-negative-r-freesp` | — | the same numbers; its caveat is reworded (FND-251) |

**Refused now, by name and with the fix** (these solved before, to a wrong answer):

- **A loop or junction with a straight run one segment long, on Hallén** (FND-251): the
  per-wire fallback read 2 to 18 times off nec2c. Give the run two segments, or use the
  MPIE where it takes the deck.
- **Segments drawn on top of each other** (FND-250).
- **Ends that nec2c joins from one side only, and chains of near-misses that never meet at
  one point** (FND-246); nec2c aborts or hangs on them.

**Fixed:**

- **Wire ends join where nec2c joins them** (FND-246): within 10⁻³ of the shorter
  segment's length, not 1 µm.
- **A feed beside a bend is solved as a feed beside a straight join** (FND-270), and **a
  feed and a load either side of a node** as on a straight wire (FND-278). At a real bend
  the second case carries a caveat naming the MPIE: no reference converges there.
- **Hallén's corner term vanishes as a bend straightens** (FND-281).
- **`--solver sinusoidal`** solves a dipole written start-to-start (FND-249) and a chain
  with a one-segment wire on its own basis (FND-273); it read −75.96 + j1.41 Ω against
  nec2c's 78.81 + j40.99 there, with exit 0.
- **A remedy names the MPIE only for a deck the MPIE solves** (FND-276), and in the form
  each frontend takes (FND-271).
- **Caveats:** parallel wires closer than ten radius sums (FND-274); a bent conductor with
  a one-segment run, at any bend angle (FND-251). A receiving junction on PEC ground is
  no longer captioned unreliable (FND-272).
- **A worker that stops reading its task no longer blocks the controller** (FND-244).

Measured, not changed: a feed beside a junction of three or more wires (FND-277) sits
0.27 % further from nec2c than fed away from it, a mesh error that halves with the mesh;
a test pins its convergence.

The Python bindings move to fnec_py 0.16.0: the solver changes above reach them too.

Ledger: 269 findings at v0.24.0, 281 now, none open.

## 0.24.0 — Named builds

A figure quoted from fnec now names the binary that produced it. `fnec --version`
prints the commit it was built from, `fnec 0.24.0 (<12-hex commit>)`, with `-dirty`
when fnec's sources differed from that commit and `(unknown)` outside a git
checkout. The text report ends with the same string on an `FNEC_BUILD` line, and
the NEC-2D report's `SOLVED BY FNEC` note carries it. The release build computes it
on the host and passes it into the container. This is what makes the release
0.24.0: a script that reads `fnec --version` whole, or reads the report's last
line, sees a new form. The report's positional sections are unchanged; the build
line is a trailer after them.

Measured on a release build of the release branch (main 19c3d50 plus the version
bump) against the published 0.23.0 binary:

| | 0.23.0 | 0.24.0 |
|---|---|---|
| `fnec --version` | `fnec 0.23.0` | `fnec 0.24.0 (<commit>)` |
| text report, all 57 decks in `corpus/` | — | the same bytes, plus a blank line and `FNEC_BUILD 0.24.0 (<commit>)` on the 52 that solve; the 5 refusals unchanged |
| a dipole, `--output-format nec2d` | `SOLVED BY FNEC 0.23.0 (NOT NEC-2)` | `SOLVED BY FNEC 0.24.0 (<commit>) (NOT NEC-2)`; nothing else moved |

No solver output changed. The rest is the test suite and the release tooling:

- **Junction gates measure against converged references** (FND-264, FND-265,
  FND-267). The H's Hallén and MPIE are solved live and converge together; the
  receive gates at junctions hold one antenna at two meshes to one converged nec2c
  reference from checked-in decks. Where nec2c itself drifts (the H, the T node) the
  gate holds a band and fnec's own convergence. nec2c's extended kernel breaks at a
  wire corner below about 9 radii a segment (FND-267), and the series script flags
  it. FND-191's "converge to answers 12 % apart" is withdrawn; the equal-potential
  junction decision stands.
- **The mint refuses while `[Unreleased]` has entries** (FND-268), so a tag can no
  longer carry changes its notes do not list, as 0.19.0, 0.20.0 and 0.23.0 did.
- **A build in a linked git worktree refuses to put `target/` inside it** (FND-269).

Ledger: 265 findings at v0.23.0, 269 now, 7 open.

## 0.23.0 — Inside 4nec2

4nec2 is a Windows front end for NEC-2 that solves by running an external kernel,
`nec2dxs*.exe`, and reading the report it writes. fnec can now be that kernel.
`--output-format nec2d` writes NEC-2D's own report, line for line and column for
column, the one layout 4nec2 accepts, and `fnec nec2d-kernel` keeps the kernel's
contract. Under one of the kernel's names with no arguments, fnec is the kernel.
`scripts/build-windows-kernel.sh` builds it for Windows, and `docs/4nec2-drop-in.md`
covers install and rollback. In 4nec2 V5.9.3 under Wine 10.0, 4nec2 read fnec's
report for every printable deck type tried: a dipole, loads, perfect and finite
ground, a sweep, two sources, `GM`/`GX` and a near field. It shows fnec's reason for
a deck fnec refuses. **Tested under Wine only, never on Windows; the binary is
unsigned and 64-bit, and is not among this release's assets.**

Measured on the release build against the published 0.22.0 binary. nec2c 1.3.1
solves each deck as written:

| | 0.22.0 | 0.23.0 | nec2c |
|---|---|---|---|
| a half-wave dipole, `--output-format nec2d` | not an option | the NEC-2D report, read by 4nec2 | — |
| the same dipole on a 30° pattern grid: average power gain (4nec2 shows it as the radiation efficiency) | 1.0241 | 0.9892 | 0.98844 |
| a dipole written in feet with `GS 0 0 .3048`, 21 segments | refused, naming `GS` | 78.96 + j43.54 Ω | 79.04 + j45.91 Ω |
| a half-circle `GA` arc, `--solver mpie`, 90 segments | refused, naming `GA` | 67.35 + j100.72 Ω | 67.83 + j101.95 Ω |
| a series-loaded dipole 0.05 λ over `GN 2`, `--solver mpie`, 189 segments | refused: `LD` not supported | 84.10 + j87.15 Ω | 84.30 + j87.41 Ω |
| a Yagi, 10 mm reflector and 2 mm driven element, `--solver mpie`, 189 segments | 73.63 + j41.81 Ω | 70.15 + j28.81 Ω | 70.43 + j28.98 Ω |
| four radials as `GR 1 4` | refused: `GR` needs 3 fields | 22.13 + j2.96 Ω | 22.77 + j4.45 Ω |
| a Yagi element stepped 2:1 in radius, Hallén, 379 segments | 77.65 + j38.85 Ω | 76.40 + j14.16 Ω | not a reference¹ |

¹ nec2c drifts on a radius step (j31.8 to j35.7 Ω as the mesh is refined). The
element's Leeson equivalent, a uniform wire, gives 75.11 + j16.52 Ω under nec2c.

- **fnec as 4nec2's kernel** (PAR-011): the NEC-2D report, the kernel mode, the
  Windows build and an end-to-end harness (`scripts/par011-wine-e2e.sh`). 4nec2
  picks its kernel by segment count, so an install replaces all six names. The old
  filename-steered `--exec hybrid` default for those names is retired: under a
  kernel name, fnec is plain fnec with a deck argument, and the kernel with none.
- **More of NEC-2's geometry cards**: `GS` scales, `GA` and `GH` build arcs and
  helices (solved by `--solver mpie`; Hallén refuses them by name), `GC` tapers a
  wire, `GX` reflects. Each is built as nec2c builds it.
- **`--solver mpie` takes loads** (every `LD` type and `--loads-config`), and
  **models each segment's own radius**. **Hallén models a radius step** along a
  wire (FND-252).
- **`GR`, `GE` and `GN` are read as NEC-2 reads them** (FND-241 to FND-243,
  FND-247). **Some decks that solved before are now refused, or solve to a
  different answer.** This is what makes the release 0.23.0:
  - `GR I1 I2` makes `I2` occurrences in all, the original included. fnec used
    to read `I2` as additional copies, so a third field other than 0 or 360/`I2`
    is refused, with the NEC-2 spelling named.
  - `GE 1` with no `GN` is refused, where fnec used to infer a perfect ground.
  - A wire standing on the ground needs `GE 1`.
  - A geometry card after `GE` is refused.
- **The average power gain is NEC-2's** (FND-262): each sample weighted by the
  solid angle it stands for, a null counted as zero.
- **The GPU path** moves to wgpu 30, and its shaders pass Vulkan validation
  (FND-193). Its accuracy gate declines a solve whose residual norms are missing
  (FND-253).

- **Gates against nec2c measure against its converged value** (FND-255 to FND-258,
  FND-263; merged after the release PR and carried by the tag). A converged
  reference must have settled within its gate; twelve gates that compared fnec with
  nec2c on the test's own mesh now compare with nec2c meshed 27× finer; junction
  gates carry nec2c's own slow convergence; the off-apex inverted-V gate measures
  one antenna at two meshes. Tests and reference data only — no solver output
  changed.

Ledger: 240 findings at v0.22.0, 265 at the 0.23.0 tag, 9 open. The
reference-convergence audit's FND-255 to FND-258 are fixed in the tag; FND-259,
FND-260 and its follow-ups FND-264 and FND-265 are recorded and open.

## 0.22.0 — Close to the ground

`--solver mpie` put the ground's reflected term into the matrix with one kernel
evaluation per segment pair, at the midpoints. That holds where the ground is far
away next to a segment's length, and fails without a warning close to it: a bend or
a junction a few centimetres up read a reactance hundreds of ohms off. 0.22.0 uses
the exact image over a perfect ground (`GN 1`), and over a finite one that image
scaled by the ground's quasi-static factor plus a Sommerfeld remainder tabulated
once per solve and integrated as finely as the ground's nearness asks.

Measured on the release build against the published 0.21.7 binary. nec2c 1.3.1 is
its converged value (the deck on a mesh nine times finer) for the ground rows, and
the deck as written for the card rows:

| | 0.21.7 | 0.22.0 | nec2c |
|---|---|---|---|
| `--solver mpie`, an L (5.28 m vertical + 5.3 m radial) bent 0.05 m over `GN 1`, 21 / 63 segments a wire | 36.68 − j1645.77 / 39.39 − j111.57 Ω | 39.97 + j22.54 / 40.06 + j22.92 Ω | 40.12 + j23.21 Ω |
| `--solver mpie`, four radials 0.1 m over `GN 2`, 21 / 63 segments a wire | 128.37 + j131.75 / 38.57 + j23.38 Ω | 38.39 + j21.57 / 38.48 + j21.89 Ω | 38.47 + j22.35 Ω |
| the same deck at 63 segments a wire: solve time | 111 s | 0.96 s | — |
| `--solver mpie`, a vertical dipole 0.05 m over `GN 2`, 21 / 63 segments | 115.15 + j81.13 / 133.38 + j111.59 Ω | 105.85 + j54.84 / 107.02 + j56.16 Ω | 107.70 + j56.75 Ω |
| a dipole written in feet with `GS 0 0 0.3048` | 254.82 + j462.20 Ω, one "unknown card" warning | refused, naming `GS` | 78.90 + j45.03 Ω |
| the half-wave dipole written with commas (`GW,1,21,…`) | "no EX card" — every card unknown | 78.86 + j42.90 Ω, as its spaced twin | 78.94 + j45.28 Ω |

- **A card fnec does not model is refused** (FND-236). Cards that change the antenna
  (`GA`, `GH`, `GS`, `GX`, `GC`, `GF`, `GD`, `SP`, `SM`, `SC`, `NX`, `SY`) and any
  card fnec does not know stop the run by name, as nec2c does; cards that cannot
  change it (`XQ`, `EK`, `KH`, `CP`, `PQ`, `PL`, `WG`) warn and are skipped, each
  saying why. **A deck that solved with an "unknown card" warning now stops** —
  this is the change that makes the release 0.22.0. A `'` line is a comment, and a
  `GW` radius of 0 or below is refused with its reason (FND-237: fields may be
  separated by commas).
- **Every finite-ground `--solver mpie` answer moves**, by ≤ 0.1 % where the old
  term was resolved (FND-239); close to the ground it now converges on nec2c, and a
  segment longer than its height is fine. Over a ground as conductive as sea water,
  close to it, nec2c is not a reference: its `GN 2` does not tend to its own `GN 1`
  as σ grows for horizontal wires (a horizontal dipole 0.1 m up: 2.05 + j30.42 Ω
  at σ = 10⁵ S/m against 0.05 + j4.17), and fnec is held to that limit instead.
- **A wire touching a finite ground is still refused, and now says why**: nec2c's
  own answer does not converge there (a base-fed quarter-wave vertical on average
  ground: 154, 254, 454, 851, 1627 Ω resistance at 21 to 321 segments). The refusal
  names two models that do solve, and a test checks each against nec2c's converged
  value at two meshes (FND-240).
- **The GPU path retries a driver fault** (FND-234): a failed adapter or device is
  retried after 1, 2, 4 … s, at most a minute, instead of sending the rest of an
  `--exec gpu` sweep or a `fnec worker`'s tasks to the CPU.
- **The MPIE's "3 % at a sharp apex" was nec2c's** (FND-229, rejected): against
  nec2c's converged value an apex-fed 90° inverted V converges (0.6 % at 81
  segments an arm), while nec2c's same-mesh error grows with its source on the
  segment touching the bend.
- **`docs/nec4-support.md` says where fnec stands on NEC-4** (FND-235), with the card
  tables in `docs/card-support-matrix.md` alone.

## 0.21.7 — Free ends

Hallén's basis has no freedom at a free wire end: the segment there carried the
coarsest current of the wire, a source on it lay wholly in the homogeneous solution,
and a load on it did nothing. 0.21.7 splits every segment at a free wire end into
three equal thirds for the Hallén solve. The deck's segment is the middle third —
same number, same midpoint — so every card and every output row means what it did.

Measured on the release build against the published 0.21.6 binary, default solver
unless named, nec2c 1.3.1 on the same deck:

| | 0.21.6 | 0.21.7 | nec2c |
|---|---|---|---|
| reference dipole, 51 segments (`corpus/dipole-freesp-51seg.nec`) | 78.83 + j42.43 Ω | 79.33 + j45.04 Ω | 79.35 + j46.22 Ω |
| 5-element Yagi, driven element (`corpus/yagi-5elm-51seg.nec`) | 8.84 + j49.49 Ω | 8.35 + j54.51 Ω | 8.17 + j56.54 Ω |
| 5 m wire, 21 segments, 29.9 MHz, fed on its end segment | 9.9 × 10¹⁰ Ω, exit 0 | 1553 − j4046 Ω | 3385 − j5530 Ω |
| the same wire centre-fed, 50 Ω on its end segment: ΔZ from the load | 0 (the load did nothing) | 0.44 − j0.09 Ω | 0.44 − j0.08 Ω |
| `--solver mpie`, the same wire fed on segment 6 | 161.94 + j68.26 Ω (6.4 % off) | 150.16 + j64.99 Ω (1.1 % off) | 151.60 + j66.10 Ω |
| `--solver mpie`, fed on its end segment | 3659 − j3311 Ω | refused: feed one segment in | — |
| `--solver sinusoidal`, a straight dipole written as three `GW` cards out of order | refused as a bend or junction | 91.85 + j35.13 Ω, the same in every card order | — |

An end-fed wire has no converged answer in either code — a delta gap at a free end
is a different antenna at every mesh (nec2c reads 3385 − j5530, 2519 − j9790 and
1853 − j15429 Ω on this wire at 21, 41 and 81 segments) — so the end-fed row shows
the 0.21.6 failure, not an agreement. The ΔZ row is the one to compare.

- **Every Hallén answer with a free wire end changes.** A deck solves two more
  segments per free end, which the `info:` line and the GPU crossover count. A
  `--hosts` worker of an older fnec is refused rather than blended into a sweep on
  another mesh. The MPIE is unchanged — it takes the deck's own segments.
- **The MPIE's feed is NEC's** (FND-224): a gap drives both triangle bases of the
  driven segment, half the voltage each. Mirrored ports agree exactly, and the
  Y-junction is 0.9 % from nec2c (was 2.9 %). A feed on an end segment, which the
  MPIE answered 20–37 % from nec2c at any mesh, is refused (FND-228).
- **`--solver sinusoidal` solves a collinear chain in any `GW` order** (FND-233) and
  reports it in deck order. A T junction or a wire written backwards is still refused.
- **The corpus's nec2c references are converged** (FND-232): eleven cases are
  re-captured on a mesh nine times finer, each segment reference at the same point
  (`scripts/nec2c-fine-mesh.py`), with the 1 / 3 / 9 × series stored beside them. A
  new gate checks that fnec moves toward each reference when its mesh is refined.
  The split-V's gate widens to 5 / 8 Ω: at 21 segments fnec is 3.8 / 6.3 Ω from the
  converged value, its own discretisation, where same-mesh nec2c had agreed with it
  by erring the same way.

## 0.21.6 — Ask once

0.21.5 made the automatic CPU/GPU pick use a crossover measured on each machine,
and left an uncalibrated machine on the CPU until someone ran `fnec calibrate`.
0.21.6 asks instead.

An interactive run — stdin and stderr both a terminal — without `--exec`, of a deck
the GPU solves and of at least 100 segments, asks once when the machine has no
calibration, or when its GPU, driver or CPU changed since it was calibrated:

```
fnec: no CPU/GPU calibration for this host (NVIDIA GeForce RTX 2080 Ti, driver 595.99.02, …).
      Calibrate now? It takes a minute or two, longer on a slow GPU, and lets runs
      without --exec use the GPU where it is faster. [y/N]
```

**y** calibrates and the same run goes on with the result. Anything else — Enter
included — is remembered for that GPU, driver and CPU, and not asked again until one
of them changes; `fnec calibrate` measures any time. Scripts, pipelines, `--hosts`
workers and tests are never asked.

Measured on the release build against the published 0.21.5 binary, with scratch
calibration paths:

| | 0.21.5 | 0.21.6 |
|---|---|---|
| piped run, no calibration: the `info:` line | "run `fnec calibrate` to let the GPU be picked" — also on machines with no GPU | "if it has a GPU, `fnec calibrate` lets it be picked" |
| interactive run, no calibration | no prompt | asks once; a "no" is remembered |
| interactive run after a "no" | — | no prompt; "calibration was declined on this host earlier" |
| interactive run after a driver change (595.91.07 → 595.99.02, this machine's own update) | stays on the CPU | asks to re-calibrate, naming what changed |

Accepting took 103 s here (600 segments for one point and for a 24-point sweep,
under the new driver as under the old), and the run then took the GPU for its
701-segment deck; its redirected output held only the deck report.

- The current GPU, driver and CPU are read without building the GPU device, so the
  check costs an interactive run little.
- Two calibrations at once are refused (a lock beside the calibration file), and the
  refusal is not recorded as a "no".
- **Fixed (FND-226):** without a calibration, the `info:` line told every machine to
  run `fnec calibrate` — including ones with no GPU, where it measures nothing.

## 0.21.5 — Measured here

Without `--exec`, fnec chooses between the CPU and the GPU. Until now it chose by a
threshold measured on one machine — the project's RTX 2080 Ti beside a 24-thread
CPU — and applied it everywhere. The crossover belongs to the card, its driver and
the CPU beside it: it moved from 500 to 600 to 550 segments in one week on two
cards, and on an integrated GPU the device may never win. 0.21.5 measures it where
it runs.

**Run `fnec calibrate` once on each machine with a GPU** (about two minutes).
Until then, runs without `--exec` stay on the CPU and say so.

Measured on the release build against the published 0.21.4 binary, on the project's
RTX 2080 Ti (driver 595.91.07) beside a Ryzen 9 3900X; one frequency point, median
of 5 whole runs:

| λ/2 dipole, no `--exec` | 0.21.4 | 0.21.5, uncalibrated | 0.21.5, calibrated |
|---|---|---|---|
| 520 segments | CPU, 0.38 s | CPU, 0.38 s | CPU, 0.38 s |
| 700 segments | GPU, 0.43 s | **CPU, 0.93 s** | GPU, 0.44 s |

`fnec calibrate` on that host took about 100 s and found 600 segments for one point
and for a 24-point sweep, the same in two separate runs.

- **`fnec calibrate`** times whole runs of fnec, `--exec cpu` against `--exec gpu`,
  on generated dipoles of 100 to 2000 segments — five alternating runs per size, for
  one point and for a sweep of one full wave of CPU threads — and keeps the first
  size from which the GPU's slowest quartile beats the CPU's fastest at every larger
  size. GPU runs that fell back to the CPU are dropped. `--print-key` shows what a
  calibration is matched against.
- The result is stored in `$XDG_CACHE_HOME/fnec/exec-calibration.toml`
  (`FNEC_EXEC_CALIBRATION` overrides the path), keyed by the GPU the device is built
  on, its driver and the CPU model. A run on another GPU, driver or CPU, a sweep with
  another thread count, or an unreadable file stays on the CPU and says why. Re-run
  `fnec calibrate` after changing any of them.
- The warning for `--exec gpu` on a deck below the crossover quotes this host's
  calibration, and says nothing where there is none.
- The built-in thresholds are gone, with the four places that quoted them (which
  disagreed). The roadmap's request to publish one discrete GPU's crossover as
  project evidence is closed as not meaningful.

## 0.21.4 — Advice you can take

When fnec warns that an answer is approximate, it names a remedy. 0.21.4 makes every
remedy one the run can actually take, on every path, and checks that standingly. It
also points the low-ground warning at the more accurate solver, after fixing a
silent wrong answer in that solver's ground. The findings ledger went from 219 / 0
open to **224 / 0 open**.

Every value below was measured on the release build against the published 0.21.3
binary; nec2c 1.3.1 for the reference.

| | 0.21.3 | 0.21.4 | reference |
|---|---|---|---|
| `--solver mpie`, a λ/2 dipole 4 m above another, both over GN 2 | 56.75 + j87.72 | 30.43 + j84.02 | nec2c 31.01 + j85.60 |
| λ/2 dipole 0.6 m over GN 2: what the low-ground warning names | `--ground-solver sommerfeld` | `--solver mpie`, then `--ground-solver sommerfeld` | — |
| … that dipole's Z: default / `--solver mpie` | 30.83 + j31.10 | 30.83 + j31.10 / 83.36 + j63.89 | nec2c 83.77 + j64.57 |
| a T junction under `--hosts`: the remedy named | "re-run with `--solver mpie`" (refused by `--hosts`) | "run it without `--hosts`, as `fnec --solver mpie`" | — |
| a T junction with a `--loads-config` load: the remedy named | "re-run with `--solver mpie`" (refused: the MPIE takes no loads file) | none | — |
| `diag:` record for the MPIE over GN 2 | `gsolver=rcm` | `gsolver=mpie-exact` | — |

- **The MPIE solves stacked and side-by-side parallel wires over ground correctly**
  (FND-223). Parallel wires not on one line took the single-wire ground path, which
  ignores their sideways offset — 28 % off on the stacked pair above, and a wire
  five wavelengths away moved the answer by a third. Such decks now take the
  per-pair ground path: correct, and slower (2 s for that pair).
- **The low-ground warning names the MPIE first** where its accuracy is measured —
  one feed on one unbranched wire, straight or bent: ~0.5 % from nec2c GN 2 at
  0.025–0.1 λ, against 3–5 % for the feedpoint-only Sommerfeld correction. The GUI
  names its MPIE setting in both the single solve and the sweep.
- **No warning names a remedy its own path refuses** (FND-221, FND-222). The parity
  sweep now reruns every named remedy on the main command, `--sweep-config`,
  `--hosts` and `sweep --resonance`.
- The CLI guide's Sommerfeld section quoted stale figures; it now carries the
  measured table (default, correction, MPIE and nec2c at three heights).

### Test infrastructure

- **A standing near-ground gate** (parity sweep `R-lowground`): horizontal and
  vertical dipoles at 0.025–0.1 λ and a low inverted-V over GN 2, both near-ground
  solvers against nec2c at two meshes; a gap must shrink with the mesh and stay
  under its cap. BL-IMPR-015 is closed on it: its DCIM port was rejected, being
  ~7 % from the exact kernel the MPIE already uses.
- **Every parity cell pins its run's decision record** — a label both runs of a pair
  computed wrongly (FND-220) now fails its cell. The sweep has 609 cells.
- The catalog's parity count is checked against the manifest.
- FND-224 (deferred): the MPIE's two ports on a symmetric two-fed wire differ, by an
  amount that halves with each mesh doubling — first-order discretisation of its
  nodal feed; an improvement is recorded.

## 0.21.3 — Every spelling

fnec can be asked the same question many ways — a load as an `LD` card or from a
file, on the CPU or the GPU, one frequency or a sweep, locally or through a worker.
0.21.2 found ten silent wrong answers where two such ways disagreed. 0.21.3 adds the
**parity sweep**, a standing test that asks 582 such pairs and fails on any
difference, and fixes what it and its reviews found. The findings ledger went from
213 findings / 0 open to **219 / 0 open**.

Every value below was measured on the release build against the published 0.21.2
binary, on the host's RTX 2080 Ti (driver 595.91.07).

| | 0.21.2 | 0.21.3 | reference |
|---|---|---|---|
| `--exec gpu` pattern of a tilted dipole, `AXIAL_RATIO` at θ 30/60/90° | 0.78 / 2.15 / 4.50 | 0 / 0 / 0 | CPU: 0 / 0 / 0 |
| λ/2 dipole 0.6 m over GN 2: the low-ground caveat's remedy | none | "re-run with `--ground-solver sommerfeld`" | — |
| … that dipole's feedpoint Z, default / with the remedy | 30.83 + j31.10 | 30.83 + j31.10 / 82.26 + j58.21 | nec2c 83.77 + j64.57 |
| `sweep --resonance` on a T: copies of the topology caveat | 12, each "re-run with `--solver mpie`" (a flag it refuses) | 1, pointing at the main command | — |
| One 520-segment point, no `--exec`: pick and time | GPU, 0.45 s | CPU, 0.38 s | — |

- **The GPU pattern's axial ratio is the polarisation ellipse's** (FND-216): the
  device kernel returned only the two polarisation intensities, and the host
  printed their ratio. A linearly polarised antenna read as elliptical wherever both
  components were present. The gains were always right.
- **The low-ground caveat names its remedy** (FND-217): the default ground model
  is a reflection coefficient, which misses the surface wave below ~0.1 λ — on this
  dipole by a factor of 2.7 in resistance. On the command line the caveat now names
  `--ground-solver sommerfeld` wherever that correction applies (one feed, no
  network, one straight wire) — the same test the correction itself uses — and only
  to a run that has not asked for it. Paths that cannot ask for it (`--hosts`,
  `sweep --resonance`, the GUI, the bindings) do not name it.
- **`sweep --resonance` says each caveat once, with a remedy it can take** (FND-218).
- **Without `--exec`, one point goes to the GPU from 550 segments** (was 500, set
  for the old GTX 1080 Ti). The 2080 Ti's device start-up is about 0.35 s, twice the
  1080 Ti's; measured every 10 segments, the two tie at 530 and the GPU wins from
  540. An intermediate setting of 600 (#538, never released) was found too high while
  measuring these notes (FND-219). The sweep crossover (550) is unchanged.
- **The `diag:` line records what the run decided**: `route`, `contact`, `drive`,
  `ground`, `gsolver`, `loads`, and the executor of each stage (`solve_exec`,
  `rp_exec`, `nf_exec`). The parity sweep compares these between runs.

### The parity sweep

`apps/nec-cli/tests/parity_sweep.rs`, part of every gate (about 3 minutes in a debug
build). Each cell runs the CLI where two spellings must agree or an identity must
hold, and compares the whole outcome — exit status, the reason for a refusal, the
decision record and every printed number. Its relations: the same load spelled two
ways; every execution mode against the CPU; `FR` against `--sweep-config`; a current
against a voltage source; a deck on PEC against its free-space double; a feed load
against its share of the gain; the worker against the local CLI; invalid loads
refused both ways; a shunt network against the exact parallel impedance; every
remedy a caveat names, rerun; a sweep point against that frequency alone; Hallén
against nec2c; the MPIE and sinusoidal solvers against Hallén, and the gap shrinking
with the mesh where it is large. Every outcome is pinned in a reviewed manifest, so
a change in any answer is a diff someone reads. Re-introducing fifteen past defects
fails it fifteen times, each in the relation built for it.

### Host and test infrastructure

- The host's NVIDIA faults (FND-190) are gone after the card and driver change:
  0 Xids in 1,890 GPU tests and 900 runs on 595.91.07.
- **Debug builds no longer load the Vulkan validation layer unless asked**
  (`WGPU_VALIDATION=1`, FND-214): wgpu enabled it in every debug build, and with two
  instances in one process the loader could crash inside it. Release builds never
  enabled it.
- The G6 Z-fill parity gate re-runs once on a driver fault on a present adapter, as
  G5 does. FND-215 (five more GPU tests without that allowance) is deferred.

## 0.21.2 — Every axis

A targeted audit of 0.21.1 for one shape — a decision made on one axis (an
input source, the solver, the execution mode, the ground) while the run has
another — found thirteen defects; ten were silent wrong answers. All are fixed
(#525–#536) but one performance nit, rejected with a measurement. The findings
ledger went from 198 findings / 0 open to **213 / 0 open**.

Every value below was measured at the release commit (release build), 0.21.1
with its published binary — except the worker row, which needs a worker and is
the gate's own measurement (#526).

### Default path

| | 0.21.1 | 0.21.2 | nec2c |
|---|---|---|---|
| λ/2 dipole with a 100 Ω load, free space: gain at θ = 90° | +2.17 dBi | −1.27 dBi | −1.20 dBi |
| vertical dipole 5–15 m over PEC: near field Ez 30 m out, z = 5 m | 0.0234 V/m | 0.0370 V/m | 0.0387 V/m |

- **Gain now charges load losses over every ground** (FND-200): the efficiency
  correction ran over a lossy finite ground only, so a lossy load in free space
  or over PEC printed its directivity as gain — in the CLI and the GUI. The RP
  average power gain follows (0.454 against nec2c's 0.458).
- **Near fields include the ground** (FND-201): over PEC every segment's image
  is now summed — a ground-mounted monopole equals its free-space double to
  round-off. Over a finite ground the reflected field is not modelled, and fnec
  now says so.

### Opt-in paths

| | 0.21.1 | 0.21.2 |
|---|---|---|
| `--solver mpie`, two fed dipoles 3 m apart (nec2c 145.37 + j34.69 both) | 42.69 + j77.76, 15.73 − j118.01 | 144.80 + j34.49 both |
| `--solver sinusoidal`, a T junction (nec2c 107.54 − j366.35) | 4.19 − j1010.07 | refused by name |
| `--exec gpu` pattern, vertical dipole over PEC, θ 20/40/60° (CPU and nec2c −3.12 / −0.26 / −15.04) | −8.62 / −2.56 / +0.67 dBi | −3.12 / −0.26 / −15.04 dBi |
| `--hosts … --exec gpu`, 1+9+9+1 split dipole (CPU 76.68 + j32.87) | 1032.2 − j3723.8 | 76.68 + j32.87 |
| `--loads-config` load on tag 9 of a one-wire deck | solved unloaded | refused: names no segment |
| `--loads-config` with `segment = 11` for `seg_first` | every segment loaded (866.41 − j431.27) | refused: unknown key |
| `--ground-solver sommerfeld`, two fed wires 2 m over GN 2 (nec2c 75.01 − j30.15) | 76.29 − j65.29, silent | declined, rcm 65.39 − j33.57 with a warning |

Also: MPIE now superposes every voltage source (FND-202); the worker's GPU path
falls back to the routed solve (FND-199); the Sommerfeld correction declines
side-by-side wires and network decks (FND-206, FND-208); the negative-resistance
caveat names a negative load as the cause whichever way it was given (FND-209);
under `--sweep-config` the deck's `FR` no longer refuses or describes the run
(FND-210).

### Library API

- `near_e_field` / `near_h_field` take the ground model.
- `validate::SolverContext` carries `loads: RunLoads` (every frontend sets it);
  `validate::pre_solve_error_at` takes the frequencies that will run.
- `solve_current_source_hallen` refuses a section-graph deck with
  `CurrentSourceError::NeedsRoutedSolve`; `solve_hallen_routed` solves it.
- `laplace_load_error` checks Laplace loads against the geometry.

### Versions

Workspace 0.21.1 → **0.21.2**; `fnec_py` 0.12.1 → **0.12.2**. No dependency left
or arrived; the SBOM has 525 packages.

## 0.21.1 — Loads in their place

Three changes since 0.21.0 (#521–#523). Two silent wrong answers, both in 0.20.0
and 0.21.0, are fixed; the last refusals on the receive path and on wires
touching perfect ground are lifted. The findings ledger went from 196 findings /
0 open to **198 / 0 open**.

Every value below was measured at the release commit (release builds), 0.21.0
with its published binary.

### Fixed

| | 0.21.0 | 0.21.1 |
|---|---|---|
| T (4 m stem, 3 m halves, 21 per wire), `LD 0 2 1 1 100 2e-6 0`, **`EX 4`** at 1/4 | 153.73 − j1530.41 Ω | 85.48 − j1536.34 Ω — the voltage source's, exactly |
| the same T lit at θ = 90°, 300 Ω from **`--loads-config`** on 2/5: current there | 2.596 mA ∠ −109.0°, exit 0 | 2.343 mA ∠ −121.5° (nec2c 2.346 mA ∠ −121.5°) |

Both came from one root cause: the junction solver built its system from a
matrix already stamped with the loads in another form.

- **A current source on a loaded junction or loop deck** (FND-198) had its loads
  applied twice. It now prices exactly as the voltage source, with `LD` loads and
  with `--loads-config` ones.
- **A `--loads-config` load on a junction or loop deck lit by a plane wave**
  (FND-197) passed a refusal meant for `LD` cards and was solved 25 % off. The
  same load as an `LD` card was refused; now both solve, identically.

### Now solved

| deck | 0.21.0 | 0.21.1 |
|---|---|---|
| λ/4 monopole on perfect ground lit by a plane wave | refused | solves: 2.70 % from nec2c at 41 segments |
| the monopole fed by a current source | refused | 39.19 + j21.01 Ω, exactly its voltage-source impedance |
| two monopoles on perfect ground joined by a 50 Ω TL (30 MHz) | refused | 23.97 + j18.37 Ω (nec2c 24.22 + j19.63 at 21 segments; 0.78 Ω off at 41) |
| a loaded T or loop lit by a plane wave | refused | 0.68 % / 0.51 % from nec2c at 41 per wire |

On wires touching perfect ground the deck solves on its doubled structure — the
wires and their images in free space — and a plane wave there is exactly the
free-space double lit from θ and from 180° − θ (to round-off; nec2c to its
printed digits). Each network gets an image between the mirrored ports. Still
refused, by name: a wave from below the ground plane, a wire lying in it, a
straight run one segment long, and a current source with a network.

### Library API

`plan_hallen_planewave` and `solve_hallen_planewave_routed` take the per-segment
load diagonal, as `solve_hallen_routed` does; given none for a deck with `LD`
cards they refuse rather than solving it unloaded.

### Versions

Workspace 0.21.0 → **0.21.1**; `fnec_py` 0.12.0 → **0.12.1**. No dependency left
or arrived; the SBOM has 525 packages.

## 0.21.0 — The wave meets the ground

Nine changes since 0.20.0 (#511–#519). An incident plane wave over ground now
solves — perfect and finite — with the ground-reflected wave nec2c uses, where
0.20.0 refused it. Four defects are fixed, one of them a silent wrong answer: a
negative ground conductivity was read as a lossless ground. The findings ledger
went from 192 findings / 2 open to **196 / 0 open**.

Every value below was measured at the release commit (release builds, 14.2 MHz),
0.20.0 with its published binary; the nec2c 1.3.1 references are the ones the
test suite pins.

### Plane waves over ground solve (FND-170)

0.20.0 refused an incident plane wave over any ground (exit 1): its receive
forcing had only the direct wave, which had made a dipole over perfect ground
55 % off nec2c. The forcing now adds the ground-reflected wave as nec2c's `etmns`
does — evaluated at each segment's mirror point, the mirrored polarization scaled
by the reflection coefficients — on every receive route (straight wires, bent
paths, junctions and loops), and the corner terms of bent and junction decks take
the ground images too.

| deck, against nec2c over the ground | 0.20.0 | 0.21.0, 21 → 41 segments per wire |
|---|---|---|
| horizontal dipole over perfect ground, θ = 45° | refused | 10.91 → 5.91 % |
| vertical dipole over perfect ground, θ = 60° | refused | 9.77 → 5.38 % |
| inverted-V over perfect ground | refused | 7.95 → 4.61 % |
| T over perfect ground | refused | 1.05 → 0.56 % |
| dipole 3 λ over average ground (`GN 2`, εr 13, 5 mS/m), ratio to free space, θ̂ and φ̂ | refused | 0.27 → 0.16 % |

The error is the largest current difference over the whole table, relative to the
peak. The straight and bent decks sit at the same deck's own free-space error,
which is how fnec's Hallén solver approaches nec2c's current table, transmit and
receive alike (FND-195, rejected as a receive defect). Over finite ground the
reflected wave matches nec2c closely; close to the ground (0.24 λ) the ratio is
2.4 % off, which is fnec's simpler finite-ground matrix, not the wave.

Still refused, by name: a wave from below the ground plane (θ > 90°, as nec2c's
own pattern skips), and a plane wave on wires touching the ground.
`--ground-solver sommerfeld` cannot apply to a receive solve and now says so.

### Fixed

| | 0.20.0 | 0.21.0 |
|---|---|---|
| `GN 2 0 0 0 13 -5` (negative σ: NEC's ε″ = 5), 10 m dipole 5 m up | 70.586 − j26.565 Ω — the lossless ground | 72.513 − j26.706 Ω, as σ = 3.95 mS/m |
| `--exec gpu` when the driver drops a fence without reporting a lost device | hangs for good (about 1 run in 300 on this host) | falls back to the CPU after 120 s and says why |
| parallel CPU sweep, 8 points, N = 1001, 8 threads | no memory bound | at most 7 × 16·N² bytes per point in flight (measured peak 553 MB hallen, 760 MB sinusoidal, against a budgeted 908 MB) |

- **Negative ground conductivity** (FND-194). NEC reads a negative `SIG` as the
  imaginary part of the permittivity itself; nec2c takes the card above as
  3.95 mS/m. fnec's matrix clamped it to zero and its far field used it with the
  sign flipped. One function now turns a ground card into its permittivity.
- **A GPU readback that never finishes** (FND-196). On this host's NVIDIA driver
  a fault on fnec's compute channel left the work's fence unsignalled, and the
  process slept in the driver indefinitely. A readback now waits at most 120 s —
  the largest device solve takes about 1.3 s.
- **Sweep memory** (FND-187). Each point in flight holds its own matrices — the
  sinusoidal solver the most, 6.5 × 16·N² — and the sweep ran one point per core:
  about 14 GB for a 3001-segment deck on 24 cores. The points in flight are now
  capped at half the memory the host and the process's cgroup leave available;
  an `info:` line says so when it caps, and `FNEC_SWEEP_MEMORY_BUDGET_MB` sets the
  budget explicitly.
- **A shader construct Vulkan validation rejects** (FND-193). The Z-matrix
  fill's integration tables are vectors now, not constant arrays (same values).
  Two workgroup arrays remain, which need wgpu's own fix (gfx-rs/wgpu PR #9295).

### Diagnostics

The standard wgpu switches now take effect: `WGPU_BACKEND` restricts the backend,
`WGPU_VALIDATION=1 WGPU_DEBUG=1` routes Vulkan validation to stderr, and
`RUST_LOG=info` names the adapter fnec chose. The CLI guide's "GPU diagnostics"
section lists them.

### Known issue

**NVIDIA driver faults on the build host** (FND-190, deferred). The GTX 1080 Ti
host's driver (580.178.04) raises Xid faults in about 2–5 % of GPU runs, Xwayland
included; fnec falls back to the CPU on each, and says why. The only driver
branch Ubuntu offers this card is the installed one.

### Versions

Workspace 0.20.0 → **0.21.0**; `fnec_py` 0.11.0 → **0.12.0**. No dependency left
or arrived; the SBOM has 525 packages.

## 0.20.0 — Every wire sees the others

Twenty-six changes since 0.19.0 (#483–#509). Hallén now couples wires that are
not parallel — including a slanted wire and its own image in the ground — and models
a bend under an incident plane wave; **junctions and closed loops are solved** on a
section graph, with loads, on perfect ground, with current sources, networks and
plane waves; a T drawn through a bar joint is a T; one rule decides which wire cards
are one straight wire; and the GPU-resident solve works on NVIDIA hardware, beats
the CPU from about 500 segments, and is picked automatically. The findings ledger
went from 167 findings / 0 open to **192 / 2 open**; the open two are FND-187 (a
CPU sweep's memory has no budget) and FND-190 (an NVIDIA driver fault on the build
host, which fnec handles by falling back to the CPU).

Every value below was measured at the tagged commit (`34f89fb`, release builds,
14.2 MHz unless stated), 0.19.0 with its published binary; the nec2c 1.3.1
references are the ones the test suite pins.

### Answers that change

| deck | nec2c 1.3.1 | fnec 0.19.0 | fnec 0.20.0 |
|---|---|---|---|
| 45° dipole 10 m over perfect ground, 81 segments | 78.44 + j42.59 | 80.00 + j48.96 (7.3 %) | 78.09 + j39.99 (2.9 %) |
| inverted-V, apex 10 m over perfect ground, 81 per arm | 55.06 + j9.59 | 56.27 + j16.74 (13.0 %) | 53.14 + j7.83 (4.7 %) |
| 10 m wire split into two cards, 4-decimal coordinates | 119.79 − j71.13 | **0.32 − j930.33** | 118.00 − j77.69 (4.9 %) |
| stepped-radius element, 4 / 8 / 4 mm | 76.90 + j35.22 | **−7.31 − j1146.97** | 75.87 + j38.73 (4.3 %) |
| wire 0.7 m over a fed vertical dipole: its peak current | 3.56e-4 A | **0** | 3.45e-4 A |
| 90° L receiving a plane wave: current at the corner | — | 122 % of the peak off | 3.6 % |
| λ/2 dipole, 51 segments (control) | 79.35 + j46.22 | 78.83 + j42.43 | 78.83 + j42.43 |

The causes. Hallén couples two segments through the cosine of the angle between
them, which drops the part of the scalar potential a non-parallel wire adds; the
bend's corner term of 0.19.0 turned out not to need a shared node, so it now takes
every non-parallel source, the ground images included (FND-171, FND-174, FND-162).
The receive solve kept one term per path, on a belief that its source "jumps at a
bend" — it is a sum of feeds and does not (FND-162). And two copies of "is this
straight?" disagreed between 1e-6 and 4.5e-5 rad and on the radius, and the decks
in between landed on the junction rows that give garbage (FND-172, FND-175). Each
converges on nec2c as the mesh is refined.

*Migration.* Re-baseline stored results for slanted wires over ground, bent receive
decks, and decks with non-parallel wires. Decks of parallel, horizontal or vertical
wires do not move; the corpus did not move.

### Junctions and loops are solved (FND-162)

0.19.0 solved a junction of three or more wires, and a closed loop, on one term per
wire with pairwise junction rows — garbage, behind a warning. Each straight section
now has its own constants, and each node is closed by Kirchhoff's current law and
equal scalar potential with the corner term; a loop is a cycle of sections.

| deck (nec2c 1.3.1, 21 → 41 segments per wire) | fnec 0.19.0 | fnec 0.20.0, error |
|---|---|---|
| Y fed on its stem | −1.83 − j1673 (nec2c 23.66 − j1756 at 11) | 1.68 → 0.74 % |
| T fed on its stem | ≈ 0 − j1300 | 2.23 → 1.33 % |
| 1 λ square loop | ≈ 17 − j1163 (nec2c 111.01 − j146.27) | 1.05 → 0.57 % |
| loop with a 100 Ω + 2 µH load beside a corner | per-wire fallback | 2.05 → 1.43 % |
| folded monopole on perfect ground (both legs grounded) | refused (exit 1) | 0.73 → 0.49 % (21/5 → 41/9) |
| two 1 λ loops on a 50 Ω phasing line | per-wire fallback | 1.54 → 0.83 % |
| 1 λ loop lit broadside by a plane wave: current table | refused | 0.78 → 0.48 % of the peak |

A current source on such a deck gives exactly the voltage gap's impedance (to
1e-9). Still refused, each with its reason named: a straight run one segment long
(measured 10.5 % off at 81 segments; the warning names the run and says to give it
two), a plane wave on a loaded junction deck, networks or a current source with
perfect-ground contact.

**A documented difference from nec2c (FND-191).** fnec closes a junction with equal
scalar potential; NEC-2 with Wu–King's equal charge density. On T, Y and T-dipole
decks the two agree within 2 %; on an H — a stem fed in its middle with a hat at
each end, which is also how a top-hat monopole on perfect ground is solved — they
converge 12 % apart (16.69 − j50.31 against nec2c 16.47 − j57.43 at 7.1 MHz), and on
a double-Y 20 %. fnec's MPIE, separate code with no imposed junction condition,
agrees with fnec within 0.6 %. fnec keeps its condition; the H is gated against the
MPIE and the gap to nec2c is pinned by a test.

**A T drawn through a bar joint is a T (FND-192).** NEC connects coincident segment
ends wherever they lie; fnec connected only wire ends, so a T drawn as a bar plus a
stem ending on one of its joints — the usual EZNEC way — was two unconnected wires,
silently: 12.31 − j1123.3 Ω where nec2c gives 23.00 − j66.87. It is now a T on every
route, equal to the T drawn as halves; two wires crossing at a shared joint are four
arms. No corpus deck moved.

*Migration.* Re-baseline stored results for junction and loop decks (they were
warned as unreliable), and for any T or X drawn through a joint.

### Refused, where 0.19.0 answered

- **An incident plane wave over ground** (FND-170): the receive source has no
  ground-reflected wave, so over ground the induced currents were wrong — 55 % off
  on a straight dipole over perfect ground. Remove the `GN` card to solve in free
  space.
- **`fnec sweep --resonance`** now refuses everything the other frontends refuse
  (FND-173): an unsupported `LD` solved without the load and reported convergence;
  a negative frequency converged.
- A plane-wave deck under `--hosts` is refused before any host is dialled (FND-178).

### Warned about

- The bent-conductor and slanted-wire warnings now fire only where the bend or the
  image is still unmodelled: a straight run one segment long (FND-162, FND-171).

### GPU

- **The GPU-resident solve is correct on NVIDIA GPUs** (FND-185). On a GTX 1080 Ti
  it returned garbage — a write inside one workgroup was not visible to the rest
  after the barrier — and every answer fell back to the CPU. It is rebuilt with
  every hand-off at a dispatch boundary, and it factors the system directly.
- **It is now faster than the CPU on large decks**: 1001 segments in 0.43 s against
  the CPU's 4.64 s (0.19.0: 8.70 s on the GPU), 2049 segments in 1.3 s against 69 s.
  Its triangular solves run one dispatch per column; it no longer panics at 2048
  segments or declines silently above 1024 (FND-188, FND-189).
- **Without `--exec`, fnec picks the GPU** for a supported deck of 500 segments or
  more (one frequency) or 550 (a sweep), when a hardware GPU is present; `--exec
  cpu` keeps the CPU's digits (the device solve is f32, within 2 Ω). The `exec=`
  label says what solved each point. `--exec hybrid` runs a real GPU lane beside the
  CPU pool, which pays on long sweeps only, so the automatic pick never chooses it.
- **A CPU sweep solves its points in parallel**: 24 points of a 601-segment dipole in
  3.7 s, from 12.2 s.
- Concurrent first use of the GPU no longer crashes the process (FND-186).

### Other fixes

- `fnec --version` and `fnec --help` print to stdout and exit 0 (FND-169).
- A bad `--hosts` path is reported for an undriven deck too (FND-181); a deck with
  two faults names the same one on every frontend (FND-180); an SSH host that
  cannot be reached no longer counts as a worker the task killed (FND-176).

### Project and CI

- **Release assets are built in a pinned manylinux container** and refused if their
  minimum glibc rises (FND-168): the binaries need glibc 2.16, the wheel 2.17.
  `docs/release-process.md` records the steps.
- The host-wide build lock is re-entrant within one process tree (FND-184); the
  corpus provenance check sees a re-pin within the current release (FND-177).

### Versions

Workspace 0.19.0 → **0.20.0**; `fnec_py` 0.10.0 → **0.11.0**. No dependency left or
arrived; the SBOM has 525 packages.

## 0.19.0 — One answer, however the deck is written

Thirty changes since 0.18.0 (#451–#481). The Hallén solver's answers moved
onto nec2c's, bent conductors are modelled rather than approximated, a common way of writing an inverted-V stopped producing garbage,
wires on perfect ground solve, and what fnec still cannot model is refused or
warned about by name. The findings ledger went from 149 findings / 33 open to
**167 / 0 open**.

Every value below was re-measured at the release commit (release builds, 14.2 MHz).

### Answers that change

Read this before upgrading if you have recorded results. **Every Hallén impedance
moves**, most by a few percent and some by a great deal:

| deck | nec2c 1.3.1 | fnec 0.18.0 | fnec 0.19.0 |
|---|---|---|---|
| λ/2 dipole, 51 segments, centre-fed | 79.35 + j46.22 | 74.24 + j13.90 | 78.83 + j42.43 |
| same dipole, fed off-centre (segment 13) | 171.58 + j81.93 | 155.15 + j17.27 | 170.01 + j73.98 |
| two dipoles 1 m apart, one fed | 6.28 + j37.74 | 3.31 − j14.54 | 5.40 + j32.54 |
| collinear chain, 3 + 30 segments | 83.19 + j47.59 | 69.12 − j34.67 | 81.07 + j38.27 |
| inverted-V written end-to-start, apex feed | 86.79 + j197.23 | **−24.06 − j1321.25** | 83.82 + j189.02 |
| λ/4 monopole standing on PEC ground | 39.58 + j23.21 | refused | 39.29 + j21.37 |

The causes, each a separate fix. The free-end rows modelled every wire one segment
short (FND-156). The homogeneous solution carried `cos` alone, so an asymmetric
current could not be represented (FND-158). Free ends used equal weights across
unequal segments (FND-159). A fixed regularisation term biased small and coupled
problems (FND-164: 4.7 % on a 2 cm dipole). A bent chain written end-to-start
was routed to the wrong basis entirely (FND-167). And a bend had no condition at
all (FND-162): each straight section now carries its own terms, every bend adds
continuity and equal-potential rows, and the corner coupling between non-parallel
sections enters the matrix. The residual against nec2c on the
dipole is now 0.7 % in R and 8 % in X, first-order in segment length.

On bent conductors the error now converges with the mesh: against nec2c, a 90° L
is 3.1 % off at 41 segments per arm, a two-bend U about 1 %, an inverted-V fed
away from its apex 5.0 %, and the apex-fed inverted-V in the table 4.0 / 3.0 / 2.5 %
at 21 / 41 / 81 segments per arm. Before the bend was modelled, that inverted-V
read 0.4 % at 21 segments, by two errors cancelling, and moved *away* from nec2c
under refinement. Details are in `docs/hallen-bends.md`.

*Migration.* Re-baseline any stored Hallén results. The corpus references were
re-pinned against these changes and are gated against nec2c where one exists.

### Refused or gated, where 0.18.0 answered

- **`--solver pulse` and `--solver continuity` need `--experimental-solver`**
  (FND-080). They have never produced a correct dipole impedance. With the flag,
  every result carries a `CAVEAT UNVALIDATED SOLVER` line (text) or a `caveat`
  field (JSON). Without it: exit 2, `error: --solver pulse is not a validated solver
  and runs only with --experimental-solver …`.
- **An `LD` card fnec cannot apply is refused**, not skipped with a warning
  (FND-161): `error: LD 9 1 26 26: load type 9 is not supported (fnec models LD
  types 0-5)`, exit 1.
- **`TL` uses the NEC-2 card layout** (FND-111). fnec's old layout is refused with
  its rewrite: `TL 1 26 2 26 1 0 50.0 0.1 1.0` → `TL 1 26 2 26 50.0 0.1`. `TL`/`NT`
  are now solved as networks across the port gaps (FND-123), and an unusable one is
  an error.
- **A deck with no frequency from any source is refused** (#451): exit 1, `error:
  FR: this deck has no frequency to solve at …`; it used to exit 0 writing nothing.
- **A same-tag `GM` copy is numbered as nec2c numbers it** (FND-135): segment *n* of
  a tag is its *n*-th occurrence, so an `EX`/`LD` naming the copy now reaches it, and
  a translated copy is its own wire.

*Migration.* Scripts calling the pulse bases add `--experimental-solver`. Decks with
the old `TL` layout take the printed rewrite.

### Warned about, where 0.18.0 was silent

- **A plane-wave receive solve on a bent conductor** (FND-162): the driven solve
  models a bend, the receive solve does not yet (~55 % off at an L's corner). Those
  decks warn on every frontend and point to `--solver mpie`.
- A CLI sweep reports negative feedpoint resistance **once**, counting the points
  (FND-069).

### New

- **Wires standing on perfect ground solve** by explicit images (FND-082). Finite
  ground contact is refused.
- **`fnec_py.solve_currents_deck_str`** returns per-segment currents and answers
  plane-wave receive decks (FND-108). The impedance-only frontends refuse a receive
  deck with the route to use.
- The MPIE's near-pair static term is integrated exactly (FND-157).

### Distributed execution

- **`--hosts` verifies worker SSH host keys** with `StrictHostKeyChecking=accept-new`
  (FND-154). *Upgrade note:* a worker reinstalled with a new host key fails with
  "Host key verification failed" until `ssh-keygen -R <host>` removes the old entry.
- The unused result cache is removed; PH6-CHK-007 is withdrawn (FND-155).

### GUI

- Saves are atomic, and Save is refused over a deck loaded through a `--vars`
  template (Save as… still writes the instantiated deck) (FND-152, FND-153).
- File dialogs no longer block the window (FND-071).

### Project and CI

- **All eight CI jobs are required status checks on `main`**, and a release cannot
  be tagged with a stale SBOM (FND-068).
- One Rust toolchain pin, `rust-toolchain.toml` at **1.98.1**, is checked in CI and
  locally (FND-149).
- `scripts/check-all.sh` runs everything CI runs, including the Python bindings'
  pytest (FND-066). The GPU gates can no longer pass a CPU fallback as a skip
  (FND-163, FND-165).

### Versions

Workspace 0.18.0 → **0.19.0**; `fnec_py` 0.9.0 → **0.10.0**. One dependency left
(`sha2`) and none arrived; the SBOM has 525 packages.

## 0.18.0 — Nothing drives it, so there is no solve

Eighteen changes since 0.17.0: remediation of the 2026-08-28 whole-project audit
(#432–#442), a documentation-honesty cluster (#443–#447), and two solver fixes
(#448, #449). Both criticals and every high from that audit are closed. The
ledger went from 137 findings / 35 open to **149 / 33 open — zero critical, zero
high**; it grew because fixing things found things.

Every value quoted below was re-measured at the release commit.

### Answers that change

Read this before upgrading if you have recorded results or scripted `fnec`.

**A deck with no `EX` card is now refused.** It used to be *solved* — to the zero
vector, which is the correct answer to "what current flows in a structure nothing
drives" — and then reported as though that were a result: a full `CURRENTS` table
of `0.000000e0`, a `RADIATION_PATTERN` of `-999.9900`, and a `diag` line reading
`abs_res=0 rel_res=0`, which advertises a flat response as perfect convergence.

```console
$ fnec no-ex.nec ; echo "exit=$?"      # 0.17.0
...2469 bytes of zeros...
exit=0
$ fnec no-ex.nec ; echo "exit=$?"      # 0.18.0
error: [validator] EX: this deck has no EX card, so nothing drives it and there is no solve — ...
exit=1
```

*Migration.* If you consume `--output-format json`, note that **stdout now
carries nothing at all for this deck — not `[]`** — and the exit code is 1. An
optimizer loop that fed such a deck in and parsed an empty array back out was
recording a null result where it should have reported an error; it must now
branch on the exit code. `docs/json-output-schema.md` documented the old
behaviour under "Absence of feedpoint data" (not under its "Stability guarantee"
section, which covers the field set) and is rewritten to match.

A deck with **neither** `EX` nor `FR` also moves from exit 0 to exit 1, because
validators run ahead of the `FR` check. A deck with an `EX` but no `FR` is
**unchanged** — it still exits 0 writing zero bytes, which is a separate known
defect (FND-084, open).

This diverges from nec2c deliberately, and conditionally. Measured against this
host's nec2c on a 21-segment dipole with `FR` and no `EX`: with an `XQ` it exits
0 and prints a `CURRENTS AND LOCATION` table of `0.0000E+00`; with an `RP`, exit
0 with `-nan` gains and `EFFICIENCY = -nan`; with neither, exit 0 and no currents
section at all — it never executes. The zeros are an artefact of printing
unconditionally rather than a workflow, and fnec had gone further than the oracle
in two ways nec2c does not: stamping a convergence figure on the result, and
feeding a JSON API from it.

**`GM` decks change geometry, and this is the change most likely to move your
numbers.** fnec read `I2` as a last tag and `F7` as a first tag, and had no
`NRPT` concept at all, so a standard NEC-2 deck **lost wires in silence**. All
five rules were wrong and all five are now pinned against nec2c.

*Migration.* Re-run any deck containing a `GM` card and compare the segment
count before trusting a stored result. A deck that was quietly losing wires will
now build the geometry its author wrote, so its impedance and pattern will
differ — that is the fix, not a regression.

**Current-source (`EX 4`) impedances shift slightly.** `Z = V/I` is a property of
the port, not of the drive, so a current source is now the unit-voltage solve
rescaled by `i0/I_feed` — exact for a linear system — rather than a separately
driven solve. Over finite ground the augmented Hallén system is inconsistent
(residual 3e-7 in free space against 5.8% over ground), so the two drives had
been minimising different objectives over a flat valley, pinning the port voltage
to only ~4%.

**A collinear `GW` split can now be lit by an incident plane wave**, where it was
refused outright. The plane-wave builder grouped segments by raw `GW` card while
its delta-gap sibling — and the solver it feeds — grouped by merged conductor.
Gated by an equality on an identically-segmented pair (25 + 25 against 50 over
the same span, so every segment midpoint coincides): **relative agreement
1.1e-12** re-measured at this commit, against a gate of 1e-9.

The refusal had been protecting against something real. Measured during that
fix's sabotage verification: with the conductor merge applied to the junction
test but *not* to the along-wire coordinate, the deck stops being refused and
**solves — at relative error 1.0004**. Accepting the geometry without also
sharing the coordinate would have been the worse bug, so the two halves were
sabotaged separately.

### Refusals that are new

Three classes of deck that used to be accepted are now refused, all of them for
answers that could not have been right:

- an oversized `RP`/`NE` grid, before it is allocated rather than after
  (`RP 0 65535 65535` asked for 68,717,379,600 bytes in one call and aborted);
- a deck nothing drives, above;
- a `GM` card with a negative `ITGI`, refused by name.

### Under the hood

The worker gained deadlines — there had been **no timeout of any kind** in that
crate. Solve 15 min (matched to the kernel TCP retransmission bound), probe 30 s,
shutdown 2 s then kill.

The GUI's background runs each carry an identity, so a stale completion cannot
overwrite a newer one, and an edit now retires a deck load or save still in
flight.

`nec_solver`'s `gpu` feature and the `FNEC_ACCEL_STUB_GPU` control are
**removed**: the first pulled `nec_accel` into the dependency graph with no
source-level consumer, and the second was documented as a live control that zero
shipped code read.

### On the evidence behind these notes

The gates that verify everything else were themselves unverified until #441, and
they came last in the cycle — so every green reported earlier in it rested on
checkers that had not been checked. Two examples of what that was hiding: the
ledger checker skipped any row misspaced at its leading pipe and then announced a
green count excluding it, and the doc-attachment gate went blind at the first
`cfg(test)` and stayed blind, losing every production item in files that open
with a test module — 1576 items checked before that fix, 1655 immediately after
it, and 1681 at this release.

The corpus is a **regression gate, not an external-validation gate**: of 50
cases, 9 are externally gated and the rest are pinned against fnec's own earlier
output. `corpus/README.md` now says so as a count, and a checker enforces the
count. Treat "matches the corpus" as "has not changed", not as "agrees with
NEC-2".

## 0.17.0 — Nothing left open

Nine changes that bring the findings ledger to **zero open items**. Twenty
findings reached a terminal state — nineteen fixed, one deferred with an owner
and a stated reason — plus one found and fixed inside this cycle.

Every value quoted below was re-measured at the release commit.

### Answers that change

Read this before upgrading if you have recorded results.

**The GUI was overstating gain by 6 dB over lossy ground.** It reported
*directivity* where the CLI reported *gain*; the CLI has applied the
radiation-efficiency correction since PH9-CHK-003 and the GUI never did. On
`corpus/dipole-gn2-near-ground-51seg.nec` the CLI's peak is **0.2997 dBi** and the
GUI's was **6.3355** — the difference is exactly the ground loss it was not
accounting for. If you took a gain figure off a GUI pattern over `GN 2`, re-read
it.

**A deck with several `FR` cards now solves at a different frequency.** `nec2c`
takes the **last** `FR` card before execution; the CLI took the *first* and
`fnec_py` swept *all* of them, so both were wrong and differently wrong. An
unrecognised `step_type` is linear, where the CLI previously used only the start
frequency. Superseded `FR` cards are now warned about rather than silently
dropped. No deck in the corpus has more than one `FR` card, so nothing shipped
here changes — but your decks might.

**Decks with no feedpoint current are refused rather than answered.** `Z = V/I`
with `I = 0` is undefined, and six places used to print the *source voltage*
instead — a different quantity in the units of the one you asked for. This
affects a plane wave beside a driven source (also refused outright now, because
NEC-2 discards rather than superposes them — nec2c answers such a deck
identically to the same deck with the plane wave deleted), a zero-amplitude
source, and a frequency small enough to underflow.

### New

**`fnec project convert <in> [out]`** — the CLI entry point for Markdown project
import and export. GAP-015 asked for one and was marked Done citing only the
library half, which is also why `nec_project` sat in the CLI's manifest as a
dependency nothing imported.

**`fnec_py` takes a solver argument** — `solve_deck_str(deck, solver="mpie")`,
defaulted to `"hallen"`. It was the last frontend without a choice.

**The remote worker prices current-source decks**, so all four frontends now
return 74.227929 + j13.896926 for the same `EX 4` deck.

### Told, rather than left to find out

**`--hosts` with a non-Hallén solver refuses before dialling a host.** Every task
was going to fail; the answer was knowable before the first connection.

**A transport fault no longer reads as a deck fault.** A corrupt task line shares
an error code with a real syntax error — a new code would break an older
controller — so those messages now open with `transport:` and say no deck was
read.

**A refused deck still reports the caveats it earned**, and a failed sweep keeps
the points it computed. Previously the negative-resistance caveat could stand
beside an error with nothing left to describe.

**`--exec gpu` says which part is slow.** The GPU-resident dense solve measures
0.04×–0.48× the CPU for a structural reason; the Z-fill and far-field kernels on
the same flag are 100–290× and 56–234× faster. That was recorded in a design
document nobody running the flag reads.

### Migration

- **`fnec_py` 0.7.0 → 0.8.0.** Additive: the new `solver=` argument defaults to
  the previous behaviour.
- **No wire-protocol break.** `TaskResult::Error` gained an optional `warnings`
  field; an older worker and a newer controller interoperate in both directions.
- **`nec_accel::gpu_kernels` is now `kernel_reference`**, and `HallenFrGpuKernel`
  is `HallenFrReferenceKernel`. Internal crate; no published API is affected.
- **If a deck now exits 1**, the message names what it objects to. Every refusal
  added here replaced a wrong number.

### Verification

`cargo test --workspace` — 991 tests. `fmt`, `clippy -D warnings` across both
cargo trees, six document checkers and the tag checker's own self-test, all green
in CI on the release commit.
Evidence tier: unit and end-to-end tests against a CPU solve, plus corpus
cross-checks against `nec2c` — which also settled the `FR` and plane-wave
questions above. No hardware-in-the-loop or field tier is claimed, and GPU
benchmark evidence remains integrated-adapter only (FND-008, deferred).

## 0.16.0 — What the solver will not answer

Sixteen changes closing **nineteen** findings, and seven new ones opened and left
open. Most of the nineteen are the same decision made in different places: **when
fnec cannot answer honestly, it must say so rather than print a number**.

The seven new ones are recorded rather than fixed, so the gaps this release did
*not* close are visible: `docs/project/findings-ledger.md` has each with its
reason.

Every value quoted below was re-measured at the release commit, not carried
forward from the change that produced it.

### Answers that change

Read this section before upgrading if you have recorded results.

**Decks that used to produce a number now exit 1.** Each of these was returning a
confident, wrong answer:

| deck | before | now |
|:-----|:-------|:----|
| `FR ... 0.0` (zero frequency) | `Z = 1.000000 + j0.000000` | refused |
| `FR ... -14.2` (negative frequency) | `67.161824 + j32.275596` — the **conjugate** of the +14.2 answer | refused |
| `FR 0 5 0 0 10.0 -3.0` (sweep descending through zero) | solved and printed `FREQ_MHZ -2.000000` | refused |
| a voltage source **and** a current source in one deck | `0.678 + j0.086 Ω` against a true 74.243 | refused, naming both cards |
| any card field of `NaN`, `inf` or `-inf` | a feedpoint row of `NaN NaN NaN NaN NaN NaN`, exit 0 | refused at the parser |

The negative-frequency case is the one to check your decks for. It returned the
exact complex conjugate of the correct answer, so a typo'd minus sign flipped the
reactance between capacitive and inductive — the difference between adding a
capacitor and adding an inductor — and reported it as fact.

**A current source on a collinear split wire delivered half its current.** A
51-segment `EX 4` dipole written as one `GW` gave 74.228 + j13.897 Ω at
`I = 1.0`; the identical geometry written as two collinear `GW` cards gave
**36.953 + j7.013 Ω at I = 0.5**. Exit 0, no warning. If you modelled a
current-driven antenna in split segments, re-run it.

### New

**The GUI has a solver picker.** Decks with a T/Y junction, a closed loop, or
currents near lossy ground could only be solved correctly from the command line;
the GUI warned about them and told you to leave. It now offers **Hallén** and
**MPIE**, and the choice applies to every tab — Solve, Sweep, Pattern and
Currents follow it together, so the impedance on screen and the pattern beside it
always come from the same solver.

It reproduces the CLI exactly: 74.437414 + j41.753720 for a free-space dipole,
63.673674 - j322.199211 for a degree-3 Y-junction — the case the MPIE exists for,
where the Hallén path returns an unphysical R≈8.

Changing the solver clears every solved view, because the numbers showing came
from the other one.

**The GUI and `fnec_py` solve current-source (`EX 4`) decks.** They used to
decline and point at the CLI. `corpus/dipole-ex4-freesp-51seg.nec` now gives
74.227929 + j13.896926 in the GUI, identical to the CLI.

**Caveats know which solver is running.** On the MPIE, a T/Y deck no longer
carries the Hallén topology caveat — which was not merely redundant there but
false, and whose remedy recommended the solver already running. Nothing in the
GUI quotes a command-line flag at you any more.

### The distributed path stops losing information

Three fixes, one shape: a caller over the wire learned less than a caller running
the identical code locally.

- A deck that **parsed cleanly** crossed the wire as `parse_error`. A plane-wave
  (`EX 1`) receive deck has no driven feedpoint for the worker to price — a
  statement about what the worker supports, not about your deck's syntax — and
  the local CLI solves it happily.
- Parse caveats were computed and dropped, so an ignored card was never reported.
- A deck that was both flawed **and** refused lost the flaw: you were told the
  solve stopped and never that a line had been ignored on the way there, which is
  often the reason it stopped.

`TaskResult`'s `warnings` field is optional on both shapes and defaults to empty,
so a mixed-version pool keeps working in both directions. **No protocol change is
required** — `--hosts` against an older worker behaves as before.

### Migration

- **`fnec_py` 0.6.0 → 0.7.0.** No API change. It gains current-source decks and
  the shared refusals; a deck it used to answer wrongly now raises.
- **No wire-protocol break.** An older worker and a newer controller interoperate,
  and the reverse.
- **If a deck now exits 1**, the message names what it objects to. Every refusal
  added here replaced a wrong number, not a right one.

### Verification

`cargo test --workspace` — 957 tests. `fmt`, `clippy -D warnings` across both
cargo trees, and six document checkers, all green in CI on the release commit.
Evidence tier: unit and end-to-end tests against a CPU solve, plus corpus
cross-checks against `nec2c`. No hardware-in-the-loop or field tier is claimed.

## 0.15.0 — Every frontend tells the same truth

fnec ships **four** artifacts: `fnec`, `fnec-gui`, `fnec_py`, and
`fnec worker --stdio`. Nine changes in this release close sixteen findings that
all have one shape — a check, a caveat or a matrix stamp that existed on one of
them and not the others, so the same deck got a different answer, or a different
silence, depending on how you asked for it.

Nothing here is a new capability you asked for. It is the removal of a class of
surprise.

### Answers that change

Read this section before upgrading if you have recorded results.

**An `NT` deck solved through `fnec-gui` or `fnec_py` now returns a different
number, and the new one is right.** `NT` network stamps were applied only by the
CLI. `corpus/dipole-nt-tl-equiv-freesp-51seg.nec` gave 70.633 + j14.009 Ω on
`fnec` and 74.243 + j13.900 Ω — the plain-dipole answer, with the network simply
missing — everywhere else. The same was true of `--exec gpu`, which re-solved on
the device and discarded every host-side stamp: a `--loads-config` run returned
the *unloaded* impedance, a 6× error on the deck we measured.

**A deck whose first `EX` card is a plane wave now reports a different
feedpoint** in `fnec-gui` and `fnec_py`. Both took "the first `EX` card"
literally, and a plane wave's tag and segment fields carry NTHETA and NPHI — grid
dimensions, not an antenna location.

**A current-source-only (`EX 4`) deck now raises in `fnec_py`** where it returned
an impedance computed from a zero right-hand side. Pricing a current-source
feedpoint needs the solved port voltage, which only the CLI's Hallén path
computes. The message you get says the deck has no `EX` card, which is not the
real reason — that wording is wrong and is tracked as FND-038. Use `fnec` for
current-source decks.

(Fixed after tagging, in #404: the refusal now names the `EX` type, the tag and
segment, and what to do instead. See the `Unreleased` section of the changelog —
this paragraph describes v0.15.0 as tagged.)

**`EX 5` decks now solve under `--hosts`.** The worker drove a type-5 card as a
delta gap and then refused to read the answer it had computed, reporting "no EX
type-0 card found in deck" for a deck the CLI and the bindings both solve to
74.243 + j13.900 Ω.

**A receive-only deck is no longer refused.** A plane wave whose NTHETA/NPHI
happened to collide with a short fat segment triggered a source-risk rejection —
about a source the deck does not contain — on every frontend.

### Flags that are now refused instead of ignored

`--hosts` silently dropped two answer-changing options. Both are now rejected
before any host is contacted:

- `--loads-config` — the worker protocol carries no field for Laplace loads, so
  the run returned the unloaded impedance.
- `--ground-solver sommerfeld` — the worker derives its ground from the deck and
  never applies the surface-wave correction. On
  `corpus/dipole-gn2-near-ground-51seg.nec` that is 92.266 + j13.617 Ω against
  95.524 + j12.166 Ω with the correction.

If you were passing either with `--hosts`, you were not getting what you asked
for. Run without `--hosts`, or drop the flag.

### Caveats you will now see that you did not before

- **A physically impossible result is flagged everywhere.** A passive antenna
  cannot have a negative input resistance; the CLI has said so since PH9-CHK-005
  and the other three said nothing.
- **A distributed run carries the same pre-solve caveats as a local one** — the
  low-over-ground and junction-fed warnings, not just the topology one.
- **A distributed run reports the cards its worker skipped.** A malformed `LD`,
  `TL` or `NT` was ignored in silence.
- **A GUI sweep warns about the range it actually runs**, not the frequency on
  the deck's `FR` card.

A `fnec_py` sweep over a junctioned deck now raises one `UserWarning` per
negative point, because the message carries the impedance. Filter with the
standard `warnings` module if that is noisy for you; a quieter form is tracked as
FND-032.

### Upgrading a distributed pool

**Workers must be upgraded together with the controller.** A worker is a
separately installed binary. An older one sends no stamp warnings, so the
controller prints none — the field cannot conjure a caveat that was never
transmitted. The wire format is compatible in both directions, so a mixed pool
runs; it just under-reports.

### Versions

`fnec_py` goes 0.5.0 → **0.6.0**: it raises where it used to return, and returns
different numbers for `NT` and plane-wave-first decks.

**If you installed the v0.14.0 wheel, `pip show fnec_py` told you 0.4.0.** That
was wrong. `bindings/fnec_py` declares its version in two files and maturin
stamps the `pyproject.toml` one onto the wheel; the v0.14.0 bump touched only
`Cargo.toml`, so the package carried 0.5.0's breaking behaviour under 0.4.0's
name — the exact opposite of what a version is for. Nothing about the code you
installed was wrong, only its label. Found while building this release's wheel
and noticing it was still named `fnec_py-0.4.0`; both files now agree, and CI
fails if they ever disagree again (FND-044).

### Unchanged

The default `--exec cpu` Hallén path on a deck with none of the above, the CLI
report contract, and every validated corpus reference.

## 0.14.0 — Frontend validation parity + GPU and MPIE correctness

Every finding of the 2026-07-19 project review is closed in this release. The
headline is **correctness, not features**: three separate paths were returning
answers that were quietly wrong, and none of them warned.

The default `--exec cpu` Hallén path, the CLI report contract, and the validated
corpus are unchanged.

### Three paths that were silently wrong

**`--solver mpie` depended on how you wrote the deck.** An apex-fed inverted-V
entered as two `GW` cards that both start at the apex reported **−40.6 − j8.0 Ω** —
a negative resistance, physically impossible for a passive antenna — where the same
antenna written as a continuous tip → apex → tip chain solved correctly at
+40.7 + j8.1 Ω (nec2c: 43.5 + j12.4). The MPIE's nodal basis takes its reference
current direction from the incidence order of the fed node's arms, and the CLI
rebuilt `V/I` without carrying that reference. The library's own
`MpieSolution::z_in` was always right, so no validated library result changes.

**`--exec gpu` returned diverged solves on larger decks.** The GPU-resident solve
is f32 and its normal-equations form squares the condition number, so it degrades
with segment count — but nothing checked the answer. On a 301-segment λ/2 dipole
one frequency point came back at 101 Ω against the CPU's 75 Ω and another at
−1.98 Ω; a 151-segment deck was off by 7 %. The solve now reports its own relative
residual and the host falls back to the f64 CPU solve when it has not converged.

**The GUI and the Python bindings solved decks the CLI refuses.** Wires crossing
mid-span, a source on a degenerate segment, a wire reaching into an active ground —
all rejected by the CLI, all silently solved elsewhere, because the checks lived
inside the CLI binary where no other frontend could reach them.

### What to do about it

If you have results from **0.13.0 or earlier**, they are worth re-checking when
they came from any of:

- `--solver mpie` on a deck whose driven wire is written *outward* from a junction
- `--exec gpu` on a deck over roughly 100 segments
- the GUI or `fnec_py` on geometry you have not separately validated

A negative resistance in an old report is the clearest tell. `--exec cpu` on the
Hallén path was never affected.

### Also in this release

- **Distributed sweeps use every worker at once.** `--hosts` dispatched one
  frequency point at a time, leaving N−1 workers idle. Measured on 8 tasks over 4
  workers: **9.25 s → 2.47 s**.
- **The wgpu device is built once per process** instead of twice per frequency
  point (20 initialisations for a 10-point sweep). A 10-point 301-segment sweep
  under `--exec gpu` drops from 5.30 s to 4.17 s; the accuracy gate above costs
  part of that back, landing at ~4.9 s. Note `--exec cpu` remains faster (~1.7 s)
  on integrated-GPU hardware — this release removes specific overheads, it does not
  make the GPU path the faster choice.
- **`--ground-solver sommerfeld` diagnostics tell the truth about what ran** — the
  low-height warning no longer denies a correction that was applied, and a request
  declined for bent geometry now says so instead of silently returning the
  reflection-coefficient result.
- **`docs/cli-guide.md` had drifted about ten minor versions** and is resynced;
  `--ground-solver`, `--output-format` and `--hosts` were entirely undocumented.
- **26 new tests** for previously unexercised rejection paths, including
  `nec_solver::network`, which had none at all.
- **The Python bindings are under CI for the first time.** `bindings/fnec_py` is
  excluded from the cargo workspace, so every `--workspace` job had been skipping
  it; its committed lockfile still pinned the crates at 0.4.0 against a workspace
  at 0.13.0.

## Migration guide

### `nec_model::card::NeCard` is renamed `NearFieldCard` (breaking, Rust API)

`Card` carries both `Ne(NeCard)` and `Nh(NeCard)` — NEC-2 gives the two cards an
identical field layout — but the struct was named and documented as the *electric*
field card, so every `NH` card was held in a type whose docs said otherwise. The
struct now describes the observation grid; which field is requested stays in the
`Card::Ne` / `Card::Nh` variant.

```rust
// before
use nec_model::card::NeCard;
let grid = NeCard { coord_type: 0, nx: 5, /* … */ };

// after — identical fields, new name
use nec_model::card::NearFieldCard;
let grid = NearFieldCard { coord_type: 0, nx: 5, /* … */ };
```

A mechanical rename: no field, variant or behaviour changed. If you only match on
`Card::Ne(..)` / `Card::Nh(..)` without naming the struct, nothing changes.

### `fnec_py` rejects invalid decks instead of returning a number (breaking, Python API)

`fnec_py` 0.4.0 → **0.5.0**. `solve_deck_str` / `sweep_deck_str` used to solve any
deck that parsed. They now apply the same validation the CLI does, so a deck
outside the solver's supported class raises `RuntimeError` instead of returning a
plausible-looking impedance.

```python
# 0.4.0: returned a dict, with a wrong impedance in it
# 0.5.0: raises RuntimeError("unsupported intersecting-wire geometry between …")
result = fnec_py.solve_deck_str(deck_with_crossing_wires)
```

If your code must survive a bad deck, catch it:

```python
try:
    result = fnec_py.solve_deck_str(deck)
except RuntimeError as e:
    ...  # the message is the same one the CLI prints
```

Non-fatal caveats — an unreliable topology, a very low antenna over finite ground,
parser warnings — are now raised as Python `UserWarning`s rather than discarded.
They are visible by default and filter like any other warning:

```python
import warnings
with warnings.catch_warnings():
    warnings.simplefilter("ignore")     # or "error" to treat them as failures
    result = fnec_py.solve_deck_str(deck)
```

The returned dict keys are unchanged.

### Nothing else requires action

`--exec gpu` now falls back to the CPU solve where it previously returned a wrong
answer, so results change only where they were wrong. The `worker=` label in
distributed diagnostics may name a different worker per point now that the sweep
runs concurrently; report ordering is unchanged.


## 0.13.0 — Laplace loads + Leeson taper + project-quality hardening

This release adds two CLI features that came out of a cross-validation review
against [pymininec](https://github.com/schlatterbeck/pymininec), and a large
project-quality pass. **The default Hallén solver, the CLI report contract, and
the validated corpus are unchanged** — the new features are additive.

### `--loads-config` — Laplace-domain loads

NEC-2 has no card for an arbitrary rational load, so fnec reads them from a small
TOML file. A Laplace load is a **series** impedance `Z(s) = N(s)/D(s)` with `s = jω`,
where `numerator`/`denominator` are ascending-order polynomial coefficients:

```toml
# Series R + L (Z = 150 + jωL, L = 2 µH) on tag 1, segment 20:
[[laplace_load]]
tag = 1
seg_first = 20
numerator   = [150.0, 2.0e-6]
denominator = [1.0]
```

This generalises the built-in LD 0–5 loads (a series RLC is `N = [1, R·C, L·C]`,
`D = [0, C]`) and lets you model arbitrary matching networks, traps with parasitic
resistance, or measured/curve-fitted loads. Stamped on the MoM diagonal alongside
any `LD` cards; reproduces the equivalent `LD` network to numerical tolerance.
Hallén/pulse paths only — rejected with `--solver mpie`, and not wired into the
`sweep --resonance` subcommand. See `docs/cli-guide.md` and
`examples/laplace-load-rlc.toml`.

### `fnec taper` — Leeson step-tapered-radius correction

NEC-2-class cores — fnec included — mis-model an element built from several tubing
diameters (`--solver mpie` collapses it to the first radius; `--solver hallen`
breaks at the radius-change junctions). `fnec taper` implements D. B. Leeson's
correction (*Physical Design of Yagi Antennas*, ch. 8): it replaces a
step-tapered element with the **equivalent uniform-diameter element** (a corrected
length and diameter) that has the same self-impedance near resonance — model that
uniform element in your deck.

```sh
$ fnec taper --sections "0.8,50 0.4,50"
EQUIV_FULL_LENGTH 191.398386
EQUIV_RADIUS 0.296764
...
```

Validated to the digit against the book's worked example. Scope: linear,
essentially unloaded elements within ~±15 % of self-resonance; a no-op for
uniform-diameter antennas.

### Fixes and internals

- **GPU readback** now degrades to CPU on a mid-run device failure instead of
  panicking.
- **Project quality:** the repo now runs core **CI** on every PR (fmt, clippy
  `-D warnings`, tests, `cargo audit`, `cargo deny`, docs contract, coverage
  floor); requirements traceability is **machine-enforced** (a `requirements.toml`
  register bound to tests, GAP/dangling-checked in the test gate); and the
  Sommerfeld–Norton "Level 2" DCIM path has a validated Python prototype
  (`studies/sommerfeld-ground/`) ahead of a future Rust port.

### Upgrading

Drop-in. `cargo build --release` as before; existing decks and the CLI report
format are unchanged. The two new features are opt-in (`--loads-config` and the
`fnec taper` subcommand). No new runtime dependencies.

## 0.12.0 — GPU 3-D antenna workbench (GUI redesign) + pre-release correctness fixes

This release redesigns `nec-gui` from four text tabs into a **GPU-accelerated 3-D
antenna workbench**, and lands a batch of correctness fixes surfaced by a
whole-project pre-release review. **Nothing on the CLI / solver path changes
behaviour except the documented bug fixes below**; the default Hallén solver and
the validated corpus are untouched.

### The new GUI (`cargo run -p nec-gui`)

An xnec2c-style single window with a resizable split: controls and results on the
left, an always-visible **3-D viewport** on the right.

- **3-D viewport** — renders the wire geometry (wgpu), paints each wire by current
  magnitude, and overlays a translucent 3-D radiation-pattern lobe. Left-drag
  orbits, the wheel zooms, middle/right-drag pans, and **Reset view** re-frames.
  Checkboxes toggle the axis triad and the z=0 ground grid.
- **Sweep tab** — **Run Sweep** streams results into a live **SWR / |Z|** chart that
  fills in as each frequency solves; a metric pick-list switches the plotted
  quantity and a frequency slider scrubs a cursor across the swept range.
- **Edit tab — the visual deck editor** — load a deck to edit its `GW` wires and its
  `EX`/`GN`/`LD`/`FR` control cards in tables (pick-lists for ground/load/step
  types). **+ Ground / + Load / + Source** insert cards a deck lacks; per-row **Del**
  removes them. Every valid edit **previews live** in the 3-D view. **Undo/Redo**
  (`Ctrl+Z` / `Ctrl+Shift+Z`) covers the whole edit history. **Apply + Solve**
  solves the edited in-memory deck; **Save deck** / **Save as…** write it out.
- **Native file dialogs** for the deck and vars paths, and **session persistence** —
  reopening the app restores your deck/vars paths, sweep range, chart metric,
  camera pose, and view options from `~/.config/fnec-gui/session.toml`.

A full walkthrough is in [`docs/gui-guide.md`](gui-guide.md).

> **GUI solver scope.** The GUI runs the **Hallén** solver. For geometries it does
> not model accurately — junctions where ≥3 wires meet, closed loops, and
> near-ground currents over finite ground — the Solve tab shows a ⚠ caveat and
> recommends solving with the command line, which has the mixed-potential second
> solver: `fnec --solver mpie [--ground-solver sommerfeld] deck.nec`.

### Correctness fixes

A pre-release review found several **latent** bugs (the corpus only exercises 1 V
sources and resistive loads, so no test caught them):

- **LD5 wire conductivity** was `dl/(2πaσ)` — dimensionally Ω·m and ~10⁴–10⁵× too
  small with no reactance. It is now the exact round-wire skin-effect internal
  impedance, matching DC resistance at low frequency and surface impedance at high
  frequency.
- **`--solver mpie`** always solved at 1 V, so a deck with an `EX` voltage ≠ 1 V had
  its reported impedance multiplied by that voltage. Impedance is now
  voltage-independent, as it must be.
- **MPIE** now warns when a deck mixes wire radii (its reduced kernel uses one
  radius) and no longer double-counts the Sommerfeld surface wave when both
  `--solver mpie` and `--ground-solver sommerfeld` are given.
- The **`AXIAL_RATIO`** column reported `|Eθ|/|Eφ|`, which is not an axial ratio;
  it is now the polarization-ellipse axial ratio (signed minor/major, in [-1, 1]).

None of these are breaking changes — no migration is required. If you have decks
using `LD 5` (wire loss), `EX` voltages other than 1 V, `--solver mpie` with mixed
radii or Sommerfeld ground, or read the axial-ratio column, the **numbers change to
the correct values**.

### Upgrading

Drop-in. `cargo build --release` as before; the CLI is unchanged apart from the
fixes above. The GUI adds the `rfd` and `iced` (canvas) dependencies.

## 0.11.0 — MPIE second solver + Sommerfeld surface-wave ground

This release ships the two largest remaining Phase-9 efforts. Both are **opt-in**;
the default Hallén solver and scalar-Γ ground are unchanged, so nothing in the
validated corpus moves.

### `--solver mpie` — a second solver (PH9-CHK-007)

fnec's default Hallén solver is fast and accurate for the mainstream case, but its
formulation folds the scalar potential into a per-wire homogeneous `cos(k·s)` term.
Three important geometry classes live *in* that scalar potential, so Hallén cannot
represent them and instead guards or mis-solves them: degree-3 (T/Y) junctions,
closed loops, and the near-ground surface wave.

`--solver mpie` is a subsectional **mixed-potential EFIE** with a piecewise-linear
(triangle) current basis that carries the vector and scalar potentials separately.
It retires all three frontiers:

- **Degree-3 junctions.** A degree-N junction node carries N−1 arm-pair basis
  functions, so Kirchhoff's current law holds by construction — no explicit
  constraint row. A symmetric Y-junction (3 × 5 m arms at 120°) converges
  *monotonically* to nec2c's 71.5 Ω under mesh refinement (68.75 / 69.33 / 69.84 Ω
  at 10 / 20 / 40 segments per arm). The earlier entire-domain Hallén prototype
  *diverged* on this case (radiation resistance climbed past 80 Ω).
- **Closed loops.** A loop is a cyclic all-degree-2 chain with no free end; the same
  basis handles it with no endpoint condition. A 1 λ square loop converges to
  nec2c's 109.7 − j146.2 Ω. (The Hallén periodic closure never validated: it gave
  ≈20 − j1210 Ω.)
- **Near-ground currents and patterns.** The Sommerfeld reflected potential kernels
  (horizontal wires) and a reflected-E-field-dyadic reaction (any straight or bent
  orientation) are added to the impedance matrix, so the surface wave enters the
  *current solution* — not just the feedpoint Z. A horizontal λ/2 dipole over
  average ground (GN2) matches nec2c to <8 %, a vertical dipole to ~7 %, and an
  apex-fed inverted-V captures the surface-wave reactance shift.

Because the MPIE keeps the scalar potential explicit, its absolute reactance tracks
nec2c without the Hallén ~32 Ω offset — a λ/2 dipole reports 74 + j42 Ω versus
Hallén's 74 + j5 Ω (nec2c 78.85 + j44.70). Free-space radiation patterns and gain
reuse the existing radiation sum (λ/2 dipole 2.15 dBi, planar Y-junction 1.94 dBi,
both matching nec2c).

**Scope.** The MPIE models geometry driven by voltage sources (`EX` type 0). Loads
(`LD`), transmission lines (`TL`), networks (`NT`), incident plane waves, and
current sources are rejected on this path — use the Hallén solver for those. Over
ground it handles any wire (straight or bent, any orientation) *above* the `z = 0`
plane; a wire that crosses the ground plane (buried geometry) is out of scope.

**Usage.**

```
fnec --solver mpie deck.nec
```

The feed is a delta-gap at the graph node nearest the `EX`-driven segment (a
half-segment offset from NEC's segment-gap feed that vanishes under refinement).
See `docs/cli-guide.md` and `docs/mpie-solver-scope.md`.

### `--ground-solver sommerfeld` — surface-wave near-ground impedance (PH9-CHK-006)

On the Hallén path, finite ground uses a normal-incidence scalar reflection
coefficient (RCM). That is accurate for antenna heights ≥ ~0.2 λ but misses the
surface wave below that — at 0.025 λ the scalar model even gets the *sign* of the
resistance shift wrong. `--ground-solver sommerfeld` replaces the scalar image with
the exact Sommerfeld half-space correction for a straight wire's feedpoint
impedance (nec2c GN2), including the low-height sign flip. The default (`rcm`) is
unchanged.

```
fnec --ground-solver sommerfeld deck.nec
```

For near-ground *currents and patterns* (not just feedpoint Z), use `--solver mpie`.
See `docs/ph9-chk-006-sommerfeld-ground.md`.

### No migration needed

Both features are additive and opt-in. Existing decks and flags behave exactly as
in 0.10.0.

## 0.10.0 — Phase 9: general junction basis, junction receive/current-source, near-ground impedance

This release carries the second, larger wave of Phase 9 (the accuracy & scattering
frontier). The headline is the **general degree-2 junction basis** — bent, split, and
connected antennas now solve correctly across all three excitation classes — together
with a **foundational fix to near-ground impedance** and honest guards for the
geometries that are still out of scope. Phase 9 is still not complete (degree-3+ T/Y
junctions, closed-loop solving, and the Sommerfeld surface wave remain), but every
increment here is validated against nec2c or by reciprocity/consistency.

### General junction basis (PH9-CHK-002)

The Hallén homogeneous solution (`cos(k·s)` + constant) was previously built per `GW`
wire and reset at each junction, so any bent or split geometry mis-solved (often to a
negative resistance). It is now solved on continuous **conductor paths** with a
per-segment traversal sign and signed arc-length, across **all three excitation
classes**:

- **Transmit (voltage delta-gap).** Bends, start-to-start / end-to-end splits, and
  inverted-V apex feeds now solve. A λ/2 dipole split at its feed gives
  **74.41 + j14.52 Ω** (was −34 − j1447); 30°/45°/90° inverted-Vs match nec2c
  radiation resistance to 2–4 %.
- **Plane-wave receive.** A receiving bent/connected antenna solves on continuous
  paths (two homogeneous DOF for the asymmetric induced current) and emits a
  `RECEIVE_PATTERN` where it previously failed fast. Validated by reciprocity: the
  CLI split-dipole receive sweep matches its transmit pattern to 0.025 dB.
- **Current source (EX type 4).** The forced-current solve on junctioned geometry
  reports a feedpoint `Z = V/i0` that matches the voltage-source impedance to
  ~2–3×10⁻⁴ (split dipole and inverted-V).

Out-of-scope topologies — **closed loops** and **degree-3+ (T/Y) junctions** — are now
**guarded**: a whole-geometry warning fires regardless of feed placement, so a loop
fed mid-wire no longer silently returns a wrong impedance (a 1λ loop reported
≈20 − j1210 Ω vs the true ≈111 − j146). A closed-loop solve was prototyped against
nec2c but its periodic closure did not validate, so it stays deferred rather than
shipped unvalidated.

### Near-ground impedance (PH9-CHK-006)

- **Ground-image sign fix.** The method-of-images reflection term in the Hallén Z
  matrix used the image current `(Jx, Jy, −Jz)` instead of the correct PEC image
  `(−Jx, −Jy, +Jz)` — the exact negation — so *every* near-ground feedpoint impedance
  had the wrong-signed ground effect (a horizontal dipole 0.1 λ over ground reported
  92 − j48 Ω where nec2c gives ≈52 + j63). The separately-correct far-field image
  hid it. Validated against nec2c via the ground-induced ΔZ across four geometries.
- **Accuracy boundary + guard.** fnec's finite-ground impedance is now accurate
  (≈ Sommerfeld, ~10 %) for antenna heights ≥ ~0.2 λ (gated vs nec2c GN2) and degrades
  below; a low-height warning fires under 0.1 λ that the impedance is a
  reflection-coefficient approximation without the Sommerfeld surface wave.

### Near fields and output control (PH9-CHK-004)

- **Near electric and magnetic fields.** `NE` and `NH` cards compute the near E/H
  field on a rectangular grid (Hertzian-element sum over the solved currents),
  emitting `NEAR_FIELD` / `NEAR_H_FIELD` sections; validated against the far field at
  range (0.02 %) and the `|E| = η·|H|` relation.
- **`PT` print-control** is applied at runtime (suppress / all / tag-and-segment
  restriction).

### Tooling

- **Benchmark Dashboard CI** was fixed (it had never passed): invalid heredoc YAML is
  corrected, the noisy real-run timing comparison is now informational, and the
  gh-pages deploy has explicit write permission.

### Known limitations (deferred to a later release)

- **Degree-3+ (T/Y) junction solving** and **closed-loop solving** — guarded, not
  solved; both need a genuinely different basis (branching KCL / periodic closure).
- **Sommerfeld/Norton surface-wave ground** — the exact near-ground correction for
  antennas below ~0.1 λ; the reflection-coefficient model is used and guarded there.
- fnec's Hallén operator carries a documented ~32 Ω systematic reactance offset vs
  nec2c; validate impedance by shape / delta / reciprocity, not absolute parity.

## 0.9.0 — Phase 9 progress: receive patterns, ground gain, junction robustness

This release consolidates the first wave of Phase 9 (the accuracy & scattering
frontier). Phase 9 is **not complete** — the general junction-basis reformulation
and Sommerfeld ground remain — but these increments are validated and worth
shipping.

### Receiving antennas and scattering

- **Incident-plane-wave receive pattern.** A plane-wave `EX` card with an
  incidence-angle grid (NTHETA×NPHI, Δθ/Δφ) now produces a `RECEIVE_PATTERN`
  section — the antenna's response versus the wave's arrival direction. The
  per-angle response is the peak induced current, which was shown to match the
  transmit gain pattern by reciprocity to < 0.01 dB.

### Ground

- **Absolute gain over finite ground.** The radiation pattern over a lossy ground
  is now reported as **gain** (not directivity): it is scaled by the radiation
  efficiency `η = P_radiated / P_input`, so the reported dBi matches nec2c's
  absolute gain (0.06 dB on a horizontal dipole over average ground). This closes
  the ~1.3 dB directivity-vs-gain offset noted in 0.8.0.

### Junction robustness

- **Collinear junction fix.** A straight conductor split across several `GW` cards
  is now solved as one wire. Root cause: fnec's Hallén homogeneous solution
  (`cos(k·s)` + constant) was built per `GW` wire and reset at each junction. A
  λ/2 dipole split at its feed now solves **74.41 + j14.52 Ω** (was −34 − j1447 —
  a negative resistance). The fix is a strict no-op for single wires, parallel
  arrays, bends, and stepped-radius junctions.
- **Junction guardrails.** Two complementary checks make the *remaining* junction
  limitations visible instead of silently wrong: a pre-solve warning when a
  feedpoint sits on a wire junction, and a post-solve warning when the Hallén
  feedpoint resistance is negative (physically impossible for a passive antenna).
  A result without a warning can be trusted to be physical.
- **Diagnosis.** The junction failure mode is documented with a verified
  root-cause analysis and a scoped fix plan (`docs/ph9-chk-002-junction-feed-diagnosis.md`).

### Fixed

- **`RP` card `XNDA` field.** The radiation-pattern parser now accepts the
  canonical 8-field NEC `RP` card (with the `XNDA`/I4 output-options field), not
  only fnec's legacy 7-field form. Real 4nec2 pattern decks previously mis-parsed
  θ0 and produced an all-null pattern.

## 0.8.0 — Phase 8 complete: mainstream deck portability

This release closes the remaining source, network, transmission-line, and
ground-pattern gaps that forced users to hand-simplify mainstream NEC-2 / 4nec2
decks. Every card below is user-runnable and validated; where fnec's Hallén model
diverges from NEC the trade-off is documented.

### Excitation sources (EX)

- **NEC2 EX-type alignment.** fnec's EX-type numbering now matches NEC2: type 0
  voltage source, types 1/2/3 incident plane waves (linear / right- / left-elliptic),
  type 4 current source, type 5 voltage source. Real 4nec2 decks are no longer
  misread.
- **Incident plane wave (EX 1/2/3)** — a receiving-antenna solve on `--solver hallen`:
  induced `CURRENTS`, no feedpoint. Linear and elliptic polarization (axial ratio
  from EX F6); one or more straight, non-junctioned wires (parallel arrays).
  Validated against `nec2c` induced-current shape and by Rayleigh–Carson
  reciprocity against the transmit far-field.
- **Current source (EX 4)** — forces a specified current and reports the feedpoint
  `Z = V/I`; validated by impedance-consistency with the voltage source (2×10⁻⁴).
  Also supports non-junctioned multi-wire arrays.
- **EX type 5** — solved as a voltage source (applied-field model), so type-5 decks
  run. NEC's separate current-slope numerics (~6 %) are a documented non-goal.

### Networks and transmission lines

- **NT two-port networks** — the network's admittance parameters are converted to
  impedance parameters (`[Z] = [Y]⁻¹`) and stamped into the matrix like a TL. A
  well-formed NT reproduces the equivalent TL feedpoint impedance end to end.
- **Lossy transmission line** (`tl_type ≠ 0`) — stamps `Z0·coth(γℓ)` / `Z0·csch(γℓ)`
  with complex `γℓ = αℓ + jβℓ` (`F3` = matched-line loss in dB). Reduces exactly to
  the lossless line at 0 dB.

### Ground

- **Radiation pattern over finite ground** — the far field over imperfect ground now
  uses the Fresnel reflection-coefficient model (was free-space). Antennas over real
  earth show the correct ground lobe and horizon null; the pattern shape matches
  `nec2c` to 0.05 dB. fnec reports directivity (a documented ~1.3 dB offset from
  `nec2c` gain reflects ground-loss efficiency).

### Project

- **Traceability layer** (`docs/project/`) — a consolidated requirement → design →
  implementation → tests → results matrix, kept current before every push.

### Deferred (documented frontiers)

Junctioned-multi-wire plane wave, NTHETA/NPHI angle sweeps, buried-wire / Sommerfeld
ground, non-reciprocal NT, and the `RP`-card `XNDA` parser field — each recorded with
its specific blocker.

## 0.7.0 — Phase 7 complete: GPU productionization

This release turns the GPU path from a working-but-host-bound scaffold into a
production accelerator, and makes the GPU surface honest end-to-end.

### GPU-resident solve

- **`--exec gpu` now solves on the device.** For Hallén decks in the supported
  class (free-space ground, no `LD`/`TL` cards), the impedance matrix is filled
  **and** the regularized normal-equations system is solved entirely on the GPU —
  Jacobi equilibration + complex LU with partial pivoting + Björck least-squares
  refinement — and only the solution vector returns. The N×N matrix never leaves
  the device. f32 precision; matches the f64 CPU solve to ~0.01 Ω on the
  reference dipole. The f64 CPU solve (`--exec cpu`) remains the accuracy
  reference for tolerance-gated work.

### Distributed GPU execution

- **`fnec --exec gpu --hosts hosts.toml`** asks each worker to solve on its GPU.
  GPU-capable nodes use their GPU; CPU-only nodes (or out-of-class decks) fall
  back transparently, so a heterogeneous pool returns correct impedance on every
  node. New `exec` request / `exec_used` report fields are serde-default, so
  pre-0.7 peers interoperate.

### Benchmarking and evidence

- **In-process GPU microbenchmark** isolates per-kernel dispatch time from the
  one-time wgpu device-init (which the across-process gate cannot separate).
- **Real discrete-GPU crossover** measured on AMD (RADV RENOIR, Vulkan): once the
  device is initialized, the GPU Z-fill beats CPU below 32 segments and scales to
  ~240× by 1,536 segments; RP wall-clock is 1.5–1.8× faster. See `docs/benchmarks.md`.

### Honesty / cleanup

- **Retired the GPU CPU-emulation scaffold.** No code path reports CPU compute as
  GPU time anymore. Removed the `FNEC_ACCEL_STUB_GPU` env hack, the
  `ExecutionPath::GpuStubEmulation` path, and dead stub structs.
- **Removed the `--gpu-fr` flag** (it ran a CPU computation labelled as GPU);
  superseded by `--exec gpu`.

### Deferred

- **Native ROCm/SYCL** backend is deferred with a dated, verified rationale (the
  AMD target's Renoir APU is outside ROCm's support matrix; the wgpu Vulkan path
  already covers AMD). See `docs/multi-vendor-gpu.md`.

## 0.6.0 — Phase 6 complete: distributed execution, multi-vendor GPU, sinusoidal EFIE

### Distributed worker deployment

- **`fnec worker --stdio`**: new worker node mode — spawns a JSON-lines solve loop on stdin/stdout for SSH-pipe transport. Run one worker per node; the controller dispatches frequency-point tasks and collects results.
- **`nec_worker` crate**: `TaskMessage`/`TaskResult` protocol, `HostsConfig` TOML node list, per-node `CapabilityCache` (CPU threads, GPU availability, wgpu backend), `LocalWorkerHandle` subprocess controller.
- **SHA-256 result cache**: `ResultCache` keyed on `hash(deck + solver_config + freq_hz)`; FIFO-bounded capacity; cache hit skips the remote solve. A 5-point sweep with one changed deck reuses 4 cached results and re-solves only the changed point.
- **Deployment guide**: `docs/worker-deployment.md` — SSH key setup, `hosts.toml` field reference, wire protocol examples, troubleshooting.

### Solver and accuracy

- **Sinusoidal-basis EFIE**: piecewise-sinusoidal matrix assembly now fully implemented in `nec_solver`. The EXPERIMENTAL warning is retired; all corpus dipole decks pass the impedance tolerance gate in sinusoidal mode.

### Multi-vendor GPU

- **`docs/multi-vendor-gpu.md`**: Vulkan/Metal/DX12/OpenCL backend matrix; AMD Vulkan validation result; Intel ANV, Nvidia MX150, and Pi 5 V3DV coverage; ROCm/SYCL deferred path rationale.

### CI and observability

- **Benchmark dashboard**: GitHub Actions workflow runs the CPU/GPU/multithreaded matrix on every push to `main`, publishes JSON artifacts to Actions summary, and fails on configurable regression deltas.

### Architecture decisions

- **NEC-5 frontier**: `docs/nec5-frontier.md` documents the explicit wire-only continuation decision with ≥3 new difficult-geometry corpus cases mapped to `PH6N5-*` validation rows.
- **Distributed execution design**: `docs/distributed-execution-design.md` — SSH stdio transport, ed25519 authN, worker contract, frequency-point work-split, and result-cache design.

## 0.5.0 — Phase 2 + Phase 5 complete

### GPU acceleration (Phase 5)

- **`--exec gpu`**: full Hallén solve path — GPU Z-matrix fill (WGSL compute shader) + CPU LU solve. Free-space and deferred-ground decks with N ≥ 128 segments use the GPU path; smaller problems and ground-augmented models retain the CPU path. Falls back gracefully to CPU when no wgpu adapter is available.
- **RP far-field GPU kernel**: `--exec gpu` dispatches the radiation-pattern far-field computation through a real wgpu WGSL compute shader (gate G4 onward). Gain parity ≤ 0.5 dBi vs CPU on all corpus RP cases.
- **`ZMatrix::from_flat`**: new constructor for building a `ZMatrix` from GPU-produced flat row-major data.
- **CPU-vs-GPU benchmark gate (G5)**: GPU path asserted no more than 25% slower than CPU on large RP grid (37×73 = 2701 points); gate is skipped gracefully in CI without hardware GPU.
- Gate G6: GPU Z-matrix fill max relative error 2.12×10⁻⁶ vs CPU (limit 1×10⁻⁴) on 51-segment dipole at 14 MHz.
- Gate G7: GPU fill + CPU solve feedpoint ΔR=0 Ω, ΔX=0 Ω vs all-CPU reference.

### Ground and geometry (Phase 2)

- **GN2 near-ground**: above-ground GN type 2 decks solve correctly with a near-ground corpus fixture and tolerance gate.
- **Buried-wire guardrails**: buried-wire requests on active ground models fail fast with an actionable diagnostic; supported near-ground class is corpus-gated.
- **GN0 Fresnel finite ground**: Hallen matrix assembly uses a complex Fresnel-style reflection factor from EPSE/SIG for GN type 0 simple finite-ground decks.
- **PEC ground RP**: ground-plane image contribution correctly applied to far-field computation with above-horizon normalization and below-horizon null contract.
- **Geometry diagnostics**: intersecting wires, tiny source segments (L/r < 2), and invalid junction topologies detected before solve with actionable error messages.

### Source, load, and network (Phase 2)

- **EX type 5 (pulse-mode current source)**: driven-segment current path implemented; suppresses legacy portability warning on `--solver pulse`.
- **LD family**: distributed and lumped load semantics implemented and corpus-gated.
- **TL subset**: transmission-line card semantics wired into solve path.

### Report and scriptability (Phase 2)

- **SOURCES / LOADS sections**: stable, machine-parseable report sections with deterministic ordering (`FEEDPOINTS → SOURCES → LOADS → CURRENTS`).
- **SWEEP_POINTS summary**: per-frequency sweep summary section after all report blocks.
- **Scriptability preserved**: stderr-only diagnostics and stable stdout machine stream remain hard contracts after all Phase 2 additions.

## 0.4.0 — Phase 3 complete

### GUI

- **`fnec-gui` desktop application** (iced 0.13): dark-themed window with deck path field and four-tab layout: Solve, Sweep, Pattern, and Currents.
- **Solve tab**: one-click single-frequency Hallen solve; displays frequency, Z_re, Z_im, and |Z|.
- **Sweep tab**: frequency range input (Start / End / Step MHz), Run Sweep button, sortable four-column result table (Freq, Z_re, Z_im, |Z|). Column headers are clickable sort toggles.
- **Pattern tab**: elevation-plane radiation pattern slice (37 points, 0–180° θ in 5° steps at a user-chosen φ angle) rendered as a text bar chart normalised to the peak gain.
- **Currents tab**: per-segment current magnitude distribution bar chart for the loaded deck. Peak segment gets a full-width bar; bars are normalised 0–1.
- Headless state-machine architecture: all GUI logic lives in `app_state.rs` (no iced dependency), tested by 47 smoke tests.

### CLI

- **`--sweep-config <file.toml>`**: batch frequency sweep from a TOML spec (linear range or explicit point list); one structured output block per frequency point.
- **`--vars <file>`**: variable-substitution engine (`$VAR` tokens in NEC deck templates replaced from a flat TOML/JSON map at parse time).
- **`fnec sweep --resonance <file.nec.toml>`**: binary-search resonance targeting; finds the wire length that minimises feedpoint reactance within user-defined bounds.

### Project file

- **`nec_project` crate**: versioned TOML project format (`ProjectFile`, `SolverConfig`, `NamedRun`) with serde round-trip and version-guard (`UnsupportedVersion`).
- **Run history**: `RunHistory` / `RunRecord` / `ResultSummary` appended on each solve; queryable by count, last-run, and index.

### Solver

- GN type 0 finite-ground model active in Hallen impedance assembly (Fresnel-style complex image scaling from EPSE/SIG).
- Non-collinear multi-wire Hallen support: junction detection (KCL rows), per-wire local cos(k·s) homogeneous vectors, passive-wire rhs=0.
- EX type 1/4/5 first implementation slice in pulse-solver mode.
- EX type 2 staged portability fallback (warning; treated as EX type 0).
- PT and NT cards parsed with staged portability warnings.
- TL `NSEG>1` lossless-line acceptance.
- GN2 near-ground corpus contract added and passing.

### Documentation

- `docs/contributing.md` — build/test workflow, branch conventions, corpus-gate requirements.
- `docs/plugin-api-design.md` — extension surface, safety model, EP-1 `DeckPostProcessor`, EP-2 `ResultFilter`.
- `docs/project-format.md` — TOML project file format reference.
- `docs/usability-benchmark-ph3.md` — Phase 3 usability benchmarks: 7-action 5-point sweep, edit-run-inspect comparison vs. xnec2c.
- All Phase 3 usability acceptance minima satisfied.

## 0.2.0

### Solver

- **Multi-wire Hallen fix**: three correlated bugs corrected — passive wires now receive zero RHS,
  each wire uses its own arc-length coordinate for the cos(k·s) term, and each wire gets an
  independent homogeneous constant C_w with its own endpoint constraints. This makes Yagi and
  multi-source antenna analysis correct.
- Corpus validation passing for yagi-5elm-51seg and multi-source decks.

### Parser / Geometry

- **GM card** (Geometry Move): parse and apply rotate + translate transformations to wire tag ranges.
  When `tag_increment == 0` wires are modified in place; when > 0 new copies are appended with
  incremented tag numbers.
- **GR card** (Geometry Repeat): parse and apply z-axis rotation repeats. Each additional copy
  is rotated by a cumulative multiple of `angle_deg` and assigned incremented tag numbers.

### Report

- **Current distribution table**: `CURRENTS` section appended to CLI report output after the
  feedpoint table. Columns: TAG SEG I_RE I_IM I_MAG I_PHASE.

### CLI

- GE I1=-1 warning updated to describe below-ground wire handling intent.
- GE I1=unknown warnings now include the valid value range hint.

## Unreleased

*(nothing currently queued)*

---

## Previous: 0.1.0

### Solver

- Added NEC `GN` card support for Phase 1 perfect ground (`GN 1`) in Hallen mode.
- Hallen matrix assembly now includes a PEC image-method contribution for `GN 1` decks.
- CLI Hallen runs no longer silently ignore `GN`; ground decks now produce distinct feedpoint impedances.

### Corpus

- Updated `dipole-ground-51seg` golden reference to the new GN-aware Hallen regression value.

### Documentation

- Established mandatory frontmatter contract for every `docs/*.md` file.
- Defined PR automation approach for `last_updated` stamping and frontmatter validation.
- Documented governance, roadmap, and delivery process for docs maintenance.
