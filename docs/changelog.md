---
project: fnec-rust
doc: docs/changelog.md
status: living
last_updated: 2027-01-02
---

# Changelog

All notable changes to this project are recorded here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Sections
from 0.13.0 and earlier predate the Keep a Changelog headings and are left as written.

## [Unreleased]

### Added

- **The Sweep tab of `fnec-gui` shows the SWR through a transformer and says where the antenna is
  usable** (GUI-CHK-011). Pick 4:1, 6:1, 9:1, 49:1 or 64:1 and the chart, the cursor and the summary
  follow without a new solve; until now every SWR was against the bare 50 Ω. A summary names the
  lowest swept SWR, the ranges with SWR 2 or less and their width, and says when the step is too
  coarse or the range too narrow. Buttons for the bands from 160 m to 2 m fill in the range, and
  **Wider** doubles it. Cable and transformer losses are not in the figures.
- **A new antenna starts from its type, band and height** (GUI-CHK-012). The Edit tab of `fnec-gui`
  builds a dipole, an inverted V, a vertical with four radials, an end-fed half wave or a delta loop
  for a band from 160 m to 2 m, over average soil or in free space, and names the lengths to cut.
  A height the antenna does not fit under is refused with the height it needs. **Build** also sets
  the Sweep tab to the band and to the antenna's transformer; 2:1 joins that list.
- **A new antenna is solved without saving it first** (GUI-CHK-013). While it has no file, Solve,
  Sweep, Pattern, Currents and the 3-D buttons solve what the editor shows, and a change to it clears
  the results of the antenna before. After the first **Save as…** they read the file, as before.
- **The Sweep tab says how much to cut** (GUI-CHK-014). For an antenna from the new-antenna form it
  names the centimetres that bring the lowest SWR to the frequency you want, and **Apply** changes
  the model so. Type the frequency your own antenna shows, and it answers for that one too.

### Changed

- **New antenna builds the antenna of the form's choices**, a dipole for 20 m over average soil
  unless you choose another, and sets the sweep range and the transformer. It used to open a fixed
  vertical dipole in free space and leave the range alone.

### Fixed

- **The sweep chart's title and axis numbers were black on dark grey.** They have the colour of the
  other text now, and the title no longer touches the frame.
- **Naming another deck file, or none, could leave a new antenna's results on screen as if they were
  the file's.** They go when the buttons change from one antenna to the other.
- **The example `vertical_1to6_unun_16m.nec` no longer sends you to `--solver mpie`** (FND-593). It
  said the default solver cannot do the junction at its base. It can: the two agree within 2.5 % over
  the sweep, and within 1 % away from the high-impedance peaks.

## [0.31.0] — 2027-01-02 — Mind the gap

### Added

- **Arcs (`GA`) and helices (`GH`) solve in the default solver** (FND-587), and with
  `--hallen-basis pulse`. Only `--solver mpie` took them, which refuses `TL` and `NT` cards, current
  sources, plane waves and a wire that ends on the ground; an arc with one of those had no solver. A card
  gives the numbers its segments written as `GW` cards give. A coil
  whose turns are under three wire diameters apart gets a warning on every solver (FND-589).

### Changed

- **Results of the default solver move, most at high-impedance feeds** (FND-588). The gap of a
  source, of a `TL` or `NT` port and of a lumped load is now four wire radii wide, as in
  `--solver mpie`. It was as wide as the segment allowed, so a finer mesh gave another answer: a
  full-wave dipole of 5 mm radius fell from 593 to 326 Ω between 3 and 75 segments, and now reads
  465 to 467, for 465.5 from a solve of the tube itself. A half-wave dipole of thin wire moves by
  0.1 to 0.2 Ω. Coarse meshes gain most: a 1 λ wire in 5 segments is 2 % off where it was 17.
  `--hallen-basis pulse`, `--solver sinusoidal` and `--solver mpie` give what they gave. A deck with
  dozens of lumped loads can take several times as long. The guide lists what is left, under "The gap
  of a source".
- **Loads per metre (`LD` 2, 3, 5) settle sooner with the mesh in the default solver** (FND-590).
  The load's voltage is spread along the segment, and its effect at the segment's own middle was left
  out. Copper and steel antennas move by a few tenths of a per cent of the load's share at most; a
  heavy load per metre on thick wire moves most: 105 → 58 Ω of reactance on 45 segments where 45.3 is right.

### Fixed

- **The line beside the solver picker in `fnec-gui` was wrong** (FND-586). It said the default solver
  cannot do junctions of three or more wires or closed loops, and the MPIE no loads. They can, and
  did; no result changes. The GUI and command-line guides understated the default solver too.

## [0.30.0] — 2027-01-01 — A blank page

### Added

- **`fnec-gui` starts a design without a deck file.** **New antenna** opens the editor with a
  half-wave dipole for 14.2 MHz to change. After the first **Save as…** the Solve and Sweep tabs
  use the new file. A note says when they would solve something other than what the editor shows.
- **An independent check of real ground** (FND-579, FND-585). A new test holds what the ground adds
  to the impedance to a plane-wave calculation on five antennas; fnec is within 0.001 Ω of it on a
  fine mesh. nec2c's `GN 2` is 0.3 to 0.8 Ω off on four of them, and the guide says when to expect that.
- **Four antennas in the test corpus** (FND-578), held to nec2c within 0.7 Ω: a V-dipole, two close
  dipoles, a Yagi with a loaded reflector, and a loop over average ground.

### Fixed

- **Load deck into editor asks before it discards unsaved changes** (FND-581). It dropped them silently.
- **The Edit tab, Save as… and Apply + Solve of `fnec-gui` can be reached in the window it opens**
  (FND-583). They were squeezed to slivers, and scrollbars covered the last table row. The window
  now opens at 1280 × 800, and the tabs, the editor's buttons and the sweep inputs wrap.
- **Undo after a save counts as an unsaved change** (FND-584). The editor showed a different
  antenna from the file and called it saved.
- **The line above the 3-D view follows an edit and a change of solver** (FND-582). It kept
  describing the currents or pattern that had just been cleared, or stayed at "Loading geometry…".
- **`--help` works after a subcommand** (FND-577): `fnec sweep --help` prints that command's usage
  and exits 0. It was an error, and `fnec worker --help` started the worker and waited.
- **The SWR formula in `docs/json-output-schema.md` was wrong** (FND-576): it gave 3.36 for an
  antenna whose SWR is 2.34. If you copied it into a script, replace it. The sample outputs in the
  README and the guides are now what fnec prints, and a test compares them on every change.

## [0.29.0] — 2026-12-30 — Around the bend

### Added

- **A Python package for Python 3.15**, beside the one for 3.14.

### Changed

- **`--solver mpie` is right on coarse meshes** (FND-527). **Every MPIE result changes**, in the
  command line, the GUI and `fnec_py`: by under 1 % on a finely cut dipole, by far more on a coarse mesh or
  near an antiresonance. A half-wave dipole in 5 segments was 24 % off in admittance and is 1.1 %
  off; a full-wave wire in 7 was 208 % off and is 3.6 %. The current is now a sine on each piece
  of wire, a source and a lumped load act at the middle of their segment, and gains are taken
  from that current. This does not touch the default solver. An MPIE run takes 1.3 to 1.45 times as long.
- The MPIE refuses a segment longer than about 0.45 λ and names it. It solved such a deck
  before, wrongly.
- The MPIE refuses a load at a point (`LD` 0, 1, 4, a Laplace load) on a segment under two wire
  radii long. On thick wire it lost half of a load's effect at half a radius and all of it at a
  quarter, without a word. On thin wire a load on 1 to 2 radii was solved well and is refused too.
- In the MPIE a load per metre (`LD` 2, 3, 5) on the fed segment is spread along it, so it no
  longer adds exactly its own impedance to the feedpoint.
- The coarse-mesh warning gives each solver's error; it said both solvers were 8 to 32 % off.
- In the MPIE a thick wire's free end is cut two wire radii from the end, however short its
  segment (FND-574). Conductance there was up to 1 % off on 6 mm wire at 30 MHz and 3 % on 5 cm
  tube at 14 MHz, stepping with the mesh; from 20 to 3 radii a segment it is within 0.3 % of
  the default solver's fine mesh, and below that up to 0.6 % under it.

### Fixed

- The default solver sees slight bends (FND-514). A wire of many short cards that turns by less
  than 0.0026° at each joint was solved with those turns left out: on a one-wave square loop with
  slightly bowed sides by 0.03 % of the impedance at 25 cards a side and 0.27 % at 200, the
  resistance 0.4 % low. Turns down to 0.00026° now count, **where the cards have two segments or
  more**. With one segment a card little is gained: a loop of 200 such cards a side stays 0.18 %
  off, and is 0.03 % off with two. A straight wire of many cards with
  rounded coordinates may move in the fifth digit. `--hallen-basis pulse` is unchanged.
- Wires of many short cards that turn or have rounded coordinates solve faster in the default
  solver where they took seconds (FND-575): that loop at 50 cards a side in 0.5 s for 6.1 s, a
  dipole of 400 cards with 6 decimals in 2.2 s for 6.3 s (8 threads). Some that had no visible
  turn before are slower, for the turns that now count: a T of 6 cm cards with 6 decimals takes
  0.6 s for 0.2 s, a loop of such one-segment cards 1.1 s for 0.2 s, and on one thread
  4.2 s for 1.2 s and 7.8 s for 0.9 s.
- The release script compiles every release file from the tag. It could reuse the output of an
  earlier trial build (FND-573).

## [0.28.0] — 2026-12-29 — Down to earth

### Changed

- **A real ground is solved with its surface wave without any option** (FND-526, #867). **Every
  result over `GN 0` and `GN 2` changes**, in the command line, the GUI, `fnec_py`, `--hosts`,
  `converge`, `match` and `sweep --resonance`. fnec took one reflection coefficient, which misses
  the surface wave, and warned about low antennas; the result is now that of a full Sommerfeld
  ground, within about 1 % of nec2c's refined values in most cases. A level half-wave dipole over
  average ground at 14.2 MHz, resistance in ohms:

  | height | up to 0.27.1 | now | nec2c, 9× mesh |
  |---|---|---|---|
  | 0.025 λ | 30.9 | 88.7 | 88.7 |
  | 0.05 λ | 35.5 | 67.7 | 67.8 |
  | 0.1 λ | 48.8 | 60.1 | 60.1 |

  - **For the old ground: `--ground-solver rcm`**, in `fnec_py` `ground_solver="rcm"`. It gives
    0.27.1's impedances but for the small change at free wire ends below (FND-529). The pulse
    basis and `--solver sinusoidal` do not change. In free space and over `GN 1` only the entries on
    free wire ends (FND-529) and patterns (FND-511) below apply.
  - **Workers of 0.27.1 or older refuse every deck that is solved with the surface wave**, and are
    taken out of a `--hosts` run with a warning, unless `--ground-solver rcm` is given.
  - A wire with a segment longer than five times its height is still solved the old way, far off
    there. The warning now names the segments it needs, and `--solver mpie`. Radials a few
    centimetres up are the usual case.
  - `GN 0` is solved as `GN 2`, so it is not nec2c's `GN 0`: a dipole at 14.2 MHz is 53 % from it 1 m up
    and 2 % at 5 m. As 4nec2's kernel (`fnec nec2d-kernel`), fnec goes by the digit: `GN 0` as before, `GN 2`, which was refused, with the surface
    wave. `--output-format nec2d` still refuses `GN 2` with `--ground-solver rcm`, and on a mesh too
    coarse for the surface wave. fnec's `rcm` is not nec2c's `GN 0` either.
  - Corners and wire ends close to the ground are solved too (FND-570, FND-571): a 40 m loop with
    its lowest corner 5 cm up reads 105 − j84 Ω for nec2c's 109 − j88, a 20 m V with its corner
    2 cm up 65 − j63 for 66 − j65. With a corner under 5 % of a segment up, impedances are still up
    to 8 % from nec2c, without a warning; more segments help. Tips a millimetre up are solved as well.
  - Wires of many segments close to the ground take up to 3.5 times as long as with `rcm`.
  - The text report has a new line `GROUND_SOLVER` before `FNEC_BUILD` over a real ground, and so
    has `sweep --resonance`. JSON records and `converge` name the ground solver over every real
    ground: `gsolver` was there only with `--ground-solver sommerfeld`. In `converge` a `MESH` line has
    the new field `GSOLVER` before `BASIS`. The `info:` line of that
    option is gone.
- **`--ground-solver sommerfeld` puts the ground's surface wave into the solve** (FND-526,
  FND-561). It used to correct the feedpoint impedance of one straight wire afterwards; the
  currents, the input power and the gain stayed those of the simpler ground. Now all of them
  include it, for any wires clear of the ground: bent, joined, loops, several feeds, networks.
  - **Impedances under this option change, by several times on a wire fed far from its current
    maximum.** A 1 λ wire 0.012 λ up fed at its centre reads 1024 − j1304 Ω for nec2c's
    1082 − j1392 on five times the mesh, an antiresonance, where nec2c's own meshes differ
    too; it was declined. A λ/2 dipole 0.025 λ up reads
    88.7 + j69.4 for 88.6 + j69.4; it was 87.4 + j70.6.
  - **Gains under this option change**: 4 dB lower on a 5 m wire 0.3 m up at 29.9 MHz, now
    0.01 dB from nec2c's.
  - Segments up to five times their height are taken, once before. Beyond that the run warns
    and gives the reflection coefficient's result, as before.
  - It warns where nothing confirms the result: a wire less than ten radii up, and a low wire
    over sea water.
  - In JSON and on the `diag:` line, `sommerfeld-applied-below-band`, `-applied-uncertain`,
    `-declined` and `-declined-nonphysical` no longer occur in this basis.
  - `--output-format nec2d` takes the option, and heads its ground `SOMMERFELD SOLUTION`. So
    does `--solver mpie` over a finite ground now: it printed `REFLECTION COEFFICIENT
    APPROXIMATION` above results with the surface wave in them.
  - The low-height warning of a run with `--ground-solver rcm` names the option for bent and
    joined wires too. `--hallen-basis pulse` and `--solver sinusoidal` keep the correction as it
    was.

- **The default basis is nearer the truth on a coarse mesh** (FND-529, #855). At a wire's free end
  the current now falls as it does on a real tube, not in a straight line. Twenty dipoles in 21
  segments have a conductance 0.15 % from an exact tube's in the middle and 0.52 % at most; it
  was 0.50 and 1.87 %. The back gain of a Yagi in 11 segments an element is 0.05 dB from its
  fine-mesh value, for 0.93.
  - **Every answer with a free wire end moves a little**: a 51-segment half-wave dipole reads
    79.66 + j46.73 Ω for 79.60 + j46.38. `pulse`, `mpie` and `sinusoidal` are unchanged.
  - Not better: dipoles a full wave long, up to 0.13 percentage points farther off than before.
  - Antennas of many short wires take longer, 30 skew ones of five segments 2.2 times as long
    (0.5 to 1.0 s on 8 threads); ordinary ones less than 1 ms.

### Added

- **`--hosts` runs solve with the surface wave of a real ground** (FND-526): `--ground-solver
  sommerfeld` with `--hosts` was refused, and now gives the local run's impedance (the last bit may differ), in the default
  basis (it stays refused with `--hallen-basis pulse`). It needs workers of this version. The `diag: mode=distributed` line has a new field `gsolver`.
- **`fnec_py` solves with the surface wave of a real ground** (FND-526): `ground_solver="sommerfeld"`
  on `solve_deck_str`, `sweep_deck_str` and `solve_currents_deck_str`, as `--ground-solver` on the
  command line. Over a real ground the result has a new key
  `ground_solver`, which says how the ground was solved (a comparison of whole result dicts sees
  it), and the warning about a low antenna names the argument.
- **A sweep in `fnec_py` warns once about the deck**, at its worst frequency: a warning that quotes a
  frequency came once a point.
- **The GUI's Solve tab says how a real ground was solved**, in a line after the basis.

### Fixed

- **A `--hosts` sweep no longer loses points to a rounding** (FND-565). A frequency such as
  3.764 MHz in steps of 0.006 could reach the worker one bit off; its answer was then refused as
  another point's and the run exited 1 (2 of 51 points of `FR 0 51 0 0 3.5 0.006`). Workers of
  earlier versions answer all points too. With this version on both sides an impedance is the local
  run's to the last bit. The last digit of a number in `fnec match <deck>` can move for the same
  reason, and a reactance of zero can change its sign.
- **`sweep --resonance` no longer says it converged where the reactance jumps** past the target
  (FND-567, #867). It closed in on the jump and printed `CONVERGED true` with a reactance tens of
  ohms off. It prints `false` now, and names the two ground models if the jump is between them.
- **`--hosts` asks no worker for the surface wave on a mesh too coarse for it** (FND-569, #868). Such a
  deck is solved by the reflection coefficient, which workers of 0.27.1 can do; they were removed.
- **An outdated worker no longer fails most of a `--hosts` sweep** (FND-566). It refused at once
  what it does not know, and so took most points from the workers that could solve them: 1 of 12
  solved with one worker of each kind. It is now removed from the run with one warning that says
  what to do, and the others solve all points. A worker on another mesh or in another basis,
  which failed its share, is removed too.
- **The pattern of a coarse mesh is nearer the antenna's** (FND-511, #862), in the default basis.
  The far field took each segment's current as constant; it now takes two values a segment, from
  the current the near field uses. **Printed gains and far fields change slightly without any
  option.** Side lobes within 20 dB of the top, of a wire of three wavelengths against a mesh nine
  times finer: 1.43 dB off before and 0.22 now at 10 segments a wavelength, 0.39 and 0.08 at 20.
  - In free space and over `GN 1` the efficiency is 1 less the loads' loss over the input power, no
    longer the pattern's integral over it. A half-wave dipole of lossy wire in 5 segments is
    0.03 dB off, it was 0.19; a lossy Yagi in 11 segments an element 0.007, it was 0.05. With a
    network (`TL`, `NT`) or over a finite ground it stays the integral, so on 5 segments a lossy
    antenna's gain can step by 0.1 dB between `GN 1` and a finite ground.
  - With a negative resistance the gain can now exceed the directivity, as it should: it was capped.
  - `AVERAGE_POWER_GAIN` stays the pattern's integral over the input power, so it still tells a bad
    mesh; on a lossy antenna in a coarse mesh it is no longer the mean of the printed gains.
  - Worse than before, where two errors used to cancel: the top gain of a long level wire over soil
    (three wavelengths, 10 m up: 0.15 dB too high for 0.10 at 10 segments a wavelength, 0.54 for
    0.16 at 5); lossy antennas whose loss the coarse solve misjudges (a dipole of lossy wire a tenth
    of a wavelength long in 5 segments: 0.18 dB too low for 0.14 too high); and meshes of 0.3
    wavelengths a segment and more, which the coarse-mesh warning names (a wire of 1.5 wavelengths
    in 5 segments: lobes 2.1 dB off for 0.25).
  - A pattern costs up to twice as much, because twice the elements are summed: 0.68 s for 0.46 on
    1201 segments and 16,380 directions, 4 s for 2 in a sweep of 51 points with full patterns.
  - `--hallen-basis pulse`, `--solver mpie` and `--solver sinusoidal` print what they did.
- **Near fields over real ground have the field the ground reflects in them** (FND-562, #861):
  `NE` and `NH` over `GN 0` and `GN 2` printed the wires' own field alone, with a warning. On
  5 m wires 0.1 and 0.5 m up at 29.9 MHz that was 21 to 606 % from nec2c within a wavelength; now
  E is within 0.4 % at 24 such points. **The printed values change** whatever the solver; with
  `--ground-solver rcm` a low wire's field keeps the error of its currents: 50 % too much for a
  level wire 0.5 m up.
  - H is the curl of E to 0.2 %, from 5 to 500 m away. nec2c cannot check it: its H over `GN 2` is that
    of a reflection-coefficient image, and its E low over the ground jumps by up to a hundred
    times once a segment's image is a wavelength away.
  - Points below the ground, at the foot of a wire on it, or beyond what the ground's integrals
    resolve (kilometres over soil) still get the wires' own field; a warning counts them.
  - Points hundreds of metres out can take up to a second each. 10,000 points of E and H within
    15 m of a wire take 0.15 s in all.
  - The currents of wires more than three wavelengths apart, or that far from their images, move
    by up to 7e-6 of the largest over real ground; nearer they are the same in every printed digit.
- **A receiving antenna near real ground can be solved with the surface wave** (FND-563, #860):
  `EX 1` to `3` in the default basis, the current table and the receive pattern.
  `--ground-solver sommerfeld` used to decline them; it is the default now, so **received currents
  over real ground change**. The reflection coefficient's received current on a level 5 m wire at
  29.9 MHz is 4 times nec2c's 0.1 m up and twice 0.3 m up; it is now within 0.1 %.
  - With `--ground-solver rcm` the low-height warning now speaks of the received current, not of a
    feedpoint impedance, and says how large the error can be.

## [0.27.1] — 2026-12-27 — Close to the wire

### Security

- **The GUI no longer contains `zbus`** (RUSTSEC-2026-0724, FND-559, #853): through it another
  program on the same Linux computer could cut the window off from the desktop's message bus,
  and with it from its file dialogs. The CLI never contained it. The dialogs now use the
  system's own `libdbus-1`, and `zenity` where that is missing.

### Fixed

- **`NE` and `NH` are right close to a wire** (FND-558, #852). Within about two segment lengths
  of a wire every earlier version printed fields that were far too large, or in places too
  small, without a warning: 839 V/m at 5 cm from a 21-segment half-wave dipole at 1 V, where
  nec2c reads 7.03. Each segment was summed as one point source at its middle, whose end
  charges do not cancel against its neighbours'. It now carries a continuous current with the
  exact field of one. On eight antennas the electric field from 2 cm to 10 m is within 1 to
  4 % of nec2c on a nine times finer mesh at the median point. What stays uncertain is in the CLI
  guide: nulls, wire tips, and beside sources, lumped loads and joints of unequal wires.
  Impedances, currents, gains and patterns do not change.

### Changed

- **The default basis uses every processor core on small antennas too** (FND-557, #854). Below
  128 pieces it worked on one. On 32 threads a ground plane of 45 segments takes 32 ms where it
  took 187, 30 skew wires of one segment 75 ms for 993. Sweeps of more points than threads take as long
  as before, and the results are the same.

### Added

- **A warning for `NE`/`NH` points inside a wire** (FND-558, #852): the field printed there is
  the one at the wire's surface.

## [0.27.0] — 2026-12-26 — Linear by default

### Changed

- **BREAKING: `linear` is the default Hallén basis, so most impedances change** (FND-504,
  FND-505, #827). It is the more accurate one: of the Hallén gate's 143 judged rows `pulse`
  fails 85 and `linear` none. A plain 21-segment dipole (10.564 m, 1 mm, 14.2 MHz) reads
  79.39 + j46.12 Ω where it read 78.96 + j43.48; nec2c, refined until it settles, reads
  79.71 + j46.74. Coarse, bent and joined antennas move more, finely cut straight ones less.
  - **For the old numbers** pass `--hallen-basis pulse` (`converge`, `match` and the main
    command) or `hallen_basis="pulse"` in Python; #827 left those results unchanged to the
    bit; `pulse` itself was repaired in this release too (#818, #825, #826 and others). The
    GUI and `fnec sweep --resonance` have no such option.
  - **No fallback.** A deck `linear` cannot solve is refused, with the command that solves it
    in `pulse`; the basis never changes silently. One kind is left: a straight run shorter
    than 3 µm between two nodes.
  - **Every output names the basis**, now also the NEC-2D report's `SOLVED BY` line and
    `fnec sweep --resonance` (`HALLEN_BASIS`). The "experimental" line is gone. Warnings about
    faults of `pulse` alone (a short piece at a free end, a run cut in three) are printed in
    `pulse` only, which `--solver pulse`, `continuity` and `sinusoidal` go on using.
  - **`fnec sweep --resonance`** finds a slightly shorter antenna: by 0.30, 0.17 and 0.09 % of
    the half length at 11, 21 and 51 segments.
  - **The graphics card solves `pulse` only.** Without a named basis `--exec gpu` and
    `--exec hybrid` solve on the processor, exit as a declined device run does, and say once
    that `--hallen-basis pulse` uses the card; without `--exec` the `exec auto` line says
    the same where the card would have been picked. The radiation pattern may still run on the
    card.
  - **Workers must be updated together with the controller.** The default task is now
    `hallen-linear`, which an older worker refuses; the controller says to install the same
    version there, or to use `--hallen-basis pulse`.
  - **The 4nec2 kernel** solves in `linear` too and has no option for it. For the old numbers
    run `fnec --hallen-basis pulse --output-format nec2d` on the deck.
  - **Speed.** Against `pulse` on the processor a run takes 1.6 to 1.8 times as long on one
    dipole of 151 to 1001 segments (2.7 times, 4 ms for 2, at 51), 2.3 times on a 21-point sweep, 4.9 times on a ground plane of 5 x 21 segments (6.5
    over a ground) and 1.7 to 2.0 times at 5 x 251.
  - **Less certain than the rest:** wires that change thickness have no reference value; loops
    and junctions over real ground were checked by identities only; a tilted wire with
    `--ground-solver sommerfeld` reads about 0.6 Ω high in reactance (FND-526).

  The entries below that call `linear` experimental, or say it differs from the default,
  describe the steps on the way.

- **`linear` solves a wire of many joints two to four times faster** (FND-549). Whether a
  source can drive the antenna at all is now read off the solution; before, a separate
  projection on one core took most of the time. A taper of 501 pieces, each of its own
  radius, takes 2.0 s instead of 5.9 on 8 threads. 1338 decks print the same. Where the
  equations are close to singular, at very low frequencies, the projection still decides.
- **`linear` solves antennas standing on perfect ground two to four times faster**
  (FND-551). They were solved together with their mirror image, twice the wire; now the image
  is only a source. A mast of 501 pieces, each of its own radius, takes 3.3 s instead of 12.5
  on 8 threads, one of 251 pieces 0.7 instead of 2.2; plain wires of about 1500 segments take
  half as long. The impedances are the same to 2 parts in 10¹¹ on 16 shapes and the 28
  repository decks over `GN 1`, and to 3 in 10⁸ where a wire leaves the ground a hair off
  upright. The `diag:` line of such a solve now has a residual (`abs_res`, `rel_res`), which
  read `n/a`, and another `diag_spread`. The caveat on nearly singular equations can come or
  go below about 10 Hz.
- **A `TL` or `NT` card on a grounded antenna lit by a plane wave is refused** (FND-553), in
  both bases, as it is clear of the ground. It was left out without a word.
- **A wire crossing close beside another is solved right in `linear`** (FND-531, #830). Where a
  wire passed close by between the ends of its own segments the integral along the other one
  stepped over the nearest point: of 400 random crossings 3 to 30 mm apart 23 read more than
  0.1 % off and 5 more than 1 %, one of them R = −42 Ω for 25; coarse and slanted ones up to
  37 %. Decks without such a crossing read as before. `pulse` is unchanged, and unreliable there
  (FND-532).
- **`linear` is right on thick wire cut into short pieces** (FND-524, #829). Its equations put
  the current on the wire's axis, which has no limit as the pieces get shorter; they now
  average the field round the wire's surface, at bends, junctions and over ground too.
  `pulse`, `--solver mpie` and `--solver sinusoidal` are unchanged to the bit.
  - A 5 m dipole of 6 mm wire at 29.9 MHz in pieces of 2.1 radii has a conductance 0.12 % from
    an exact tube's, computed by an independent program; it was 1.34 % off and moving away.
    A 10 m wire of 5 cm radius beside a dipole, which moved the feed by up to 4.7 Ω too much
    in reactance, is within 0.5 Ω.
  - Usual antennas move little: over 129 decks by 0.014 % in the middle, 0.4 % at most.
  - **Coarse pieces of thick wire get worse**, because the old error hid part of another one
    (FND-529): 6 mm wire in 43 pieces 0.55 to 0.97 % off, 5 cm wire in 11 pieces 0.5 to 2.9 %.
  - `the linear system is nearly singular` is no longer printed for pieces shorter than the
    wire's radius, whose answers now settle as they are cut finer (the fed segment must still
    be 2 radii long). What still causes it is a loop far smaller
    than a wavelength, and the warning names that too.
  - It takes longer than before: 1.2 to 1.3 times on one straight wire of 1400 to 1500 pieces,
    1.4 to 1.7 times on a T of 70 to 480, and on small antennas 1.4 times in the middle and
    2.3 at most (6 to 15 ms).
- **`fnec converge` prices a slow drift instead of calling it diverging, so more rows read
  `SETTLED true`** (FND-523, #828). A series whose steps do not shrink had an infinite tail
  whatever their size: a loop moving 0.02 then 0.07 Ω against a 1.7 Ω tolerance read
  `CLASS diverging`, `SETTLED false`. It is now judged by how far it can be expected to move
  over the meshes the wire still allows. Over 99 decks judged from three meshes and checked
  on finer ones, axes held back though they stayed within the tolerance fall from 43 to 22 of
  468; on 42 further decks, axes called settled that then moved out of it fall from 9 to 5
  of 190.
  - **`SETTLED true` no longer promises `Z_EXTRAPOLATED`** (JSON: `settled: true` with
    `extrapolated: null`): a drift has no limit to print. Scripts that read the extrapolated
    value of every settled row must fall back to the finest mesh, as the
    [automation guide](automation-guide.md) now shows.
  - New: `TAIL_KIND_R … TAIL_KIND_X … MESHES_LEFT` (JSON `tail_kind`, `meshes_left`) say which
    of the two a tail is, and `CLASS` has the new word `not-contracting`. `diverging` is kept
    for steps that grow and are over the tolerance.
  - A last step that nearly vanished no longer prices a tail of almost nothing.
- **A straight run one segment long is solved in three pieces** (FND-504, #826): **default
  results change** on decks with a run between bends, junctions, changes of radius or the
  ground that is written as one segment; every other deck reads as before to the bit. The
  geometry is the one the deck written with three segments there has, and tables, loads,
  feeds and networks keep the deck's numbers. The MPIE is unchanged.
  - **Refused before, solved now**, in both bases of Hallén: a loop or junction with such a
    run, a folded dipole with one-segment ends included. `--hallen-basis linear` also takes
    bent wires, grounded risers and changes of radius with one, and `GC` radius tapers.
    Nineteen such decks in `linear` are within 1 % of nec2c on nine times the segments.
  - **Moved in the default basis:** a bent wire with one now has its bends modelled:
    `corpus/u-one-segment-negative-r-freesp.nec` −2.117 − j444.86 → 2.296 − j454.42 Ω, nec2c
    2.354 − j461.67; a jog of 0.4 m in a 10 m wire 75.59 + j23.08 → 68.30 − j1.15, nec2c
    68.64 + j0.67; an inverted V fed on a 0.2 m wire 61.13 − j0.18 → 55.49 − j18.49, nec2c
    55.77 − j16.78. A grounded riser of one segment moves by 0.1 to 0.2 Ω, and a T on
    one 0.9038 − j165.29 → 0.8823 − j159.46, nec2c 0.8822 − j160.42.
  - **Worse in the default basis: very short runs, most of all fed ones.** On an inverted V
    of 1 mm wire at 14.2 MHz fed on a 5 mm wire `pulse` was 24 Ω from `linear` and is 29; on
    one of 2.1 mm it was 36 and is 115. Above about 10 mm it is nearer than before. An unfed
    jog of 20 mm goes from 0.4 to 5.6 Ω off. Shallow bends are worse at any length: a wire
    with a run between two bends of 10° was up to 7.4 Ω off with a run of 0.1 m or more
    and is up to 13.5.
  - **`GC` radius tapers** are solved as one wire a segment, each step a joint. In the
    default basis a taper of ratio 1.05 goes from 2.9 to 5.2 % off its refined value; a
    telescoping element written with one segment a tube goes from 24 to 10 Ω off, and no
    longer jumps by 34 Ω when one tube gets a second segment. The caveat that Hallén does
    not model a taper (FND-252) is gone with its cause.
  - **Two new warnings in the default basis.** Every run solved in three pieces is named,
    with `--hallen-basis linear` as the remedy, because no rule by length told the runs
    `pulse` gets wrong from the others. And a change of radius warns that no trusted
    reference value exists for it, as `linear` already did; no number changes with it.
  - A run under 3 µm stays whole and is refused or warned about as before, because the
    ends of its thirds would count as one point. A deck that the split takes past the
    segment limit is refused and told so. `fnec converge` solves such a run in three pieces at 1×
    and at 3×; its refusal of a feed on a one-segment wire names `--ends centre` first.

- **The Hallén session's public signatures take the basis asked for** (FND-504):
  `solve_hallen_routed`, `solve_hallen_planewave_routed`, `plan_hallen_planewave`,
  `gpu_resident_decline` and `ResidualInputs::plain` gained a `HallenBasis`
  argument; `HallenRouted` and `PlaneWavePlan` report the basis solved in.
  `plan_hallen_planewave` and `ResidualInputs::residual` now return `Result`: a
  matrix of another basis than the one asked for is `SolveError::BasisMismatch`
  there, as it is at the entry of `solve_hallen`, `solve_hallen_paths`,
  `solve_hallen_planewave`, `solve_hallen_sinusoidal_basis` and the section graph.
  `ZMatrix` carries the basis it was assembled in (`ZMatrix::basis`).

- **A Sommerfeld correction applied below its measured band says so outside
  stderr** (FND-497, #792). Below 0.01 λ the `diag:` line read
  `gsolver=sommerfeld-applied`, the value of a correction inside the band, and
  only the run's `info:` line carried the caveat that the resistance reads low.
  It now reads `sommerfeld-applied-below-band`, and so do the JSON record's
  `gsolver` and `fnec converge`'s `GSOLVER` / `meshes[].gsolver`. `fnec match`
  adds a note to such a block, in text and in `notes[]`: the matched resistance
  reads low, and `--solver mpie` is the measured remedy. Read the value by
  prefix: `sommerfeld-applied…` means the impedance includes the correction.

- **Hallén digits on electrically long bent wires** (FND-487, #783). A
  90° L with 10 λ arms at 14 MHz, fed λ/4 from its end, reads 284.2 − j36.1 Ω
  instead of 277.5 − j58.1 (nec2c 290.8 − j24.8); at twice the segments,
  285.4 − j21.8 instead of 279.9 − j44.3 (nec2c 286.9 − j17.7). The other
  decks measured (L, U, Z and H shapes, sections up to 5 λ) moved by less
  than 0.1 Ω.

- **Two projections skip the work they always threw away** (FND-455, #782).
  `--solver sinusoidal`'s projection summed every row of `T` for every basis
  function, though `T` is zero outside each wire's own block; it now sums only
  over the nonzero span it reads from `T`, and takes the whole range when any
  element of `Z·T` is not finite, where a skipped `0·∞` would have been a NaN.
  `--solver continuity` walked every row of a column to find its few nonzero
  coefficients; it now lists them once. Both give the same bits: a 5-wire,
  1205-segment yagi solves in 1.23 s instead of 1.93 s on one thread with
  `--solver sinusoidal`, and a 1201-segment dipole with `--solver continuity`
  (which then falls back to pulse) in 0.96 s instead of 3.0 s.

- **`fnec converge` calls a row whose meshes priced different ground models
  `SETTLED not-comparable`** (FND-481, #781). Under `--ground-solver
  sommerfeld` the correction can apply on one mesh and decline on another
  (an end-fed λ/2 0.03 λ up declines at 63 segments and applies at 189); such
  a row was judged as a mesh series, including the existing mix of
  `sommerfeld-declined-resolution` and `sommerfeld-applied`. It now gets no
  tail, class or extrapolation, a warning, and `ALL_SETTLED false`; the exit
  stays 0. Each `MESH` line ends `GSOLVER <value>` under the flag, and each
  JSON mesh carries `gsolver` (`null` without it). The run's decline warning
  is said once per kind of decline, naming each frequency's meshes, where it
  kept only the first decline's sentence.

- **A local bench record says the run's schedule: `run_exec`, last in
  `bench_csv:` and a key in `bench_json:`** (FND-478, #776). `exec` names the
  device that solved the point, so a `--exec hybrid` sweep split its records
  between `gpu` and `cpu` by a race, and nothing told a hybrid file from
  separate gpu and cpu runs. `run_exec` is `cpu`, `gpu` or `hybrid`, the last
  only when the GPU lane opened (a hybrid run without one is the CPU pool and
  says `cpu`; a `--hosts` record is never `hybrid`). The benchmark scripts key a
  row whose `run_exec` is `hybrid` as `exec=hybrid`, as a remote hybrid row
  was: two hybrid files compare on one key with every point on both sides (a
  throughput proxy while both had the same lanes); G5 reads no hybrid row and
  notes a key that has them and lacks a side, and notes a local file without
  `run_exec`; a hybrid lane that fell back is warned (it retired); history
  `append` writes such a row with `exec_mode` `hybrid`, its header unchanged.
  The local header gains a 16th field: a reader matching it exactly must add
  `run_exec`, and one counting columns from the end of a record finds every
  field one place further left. A hybrid baseline from before it shares no key
  with a new one: `--max-delta-pct` fails it (`no ok rows violation`); re-run
  the baseline.

- **A benchmark history holds one timing form, and says which** (FND-454,
  #773). Each `pi-benchmark-history.sh` row ends in a new column,
  `elapsed_form`: `point` for a local `fnec --bench-csv` file (fnec's solve time
  of one frequency point), `run` for a `pi-remote-benchmark.sh` file (the wall
  clock of a whole run). `append` refuses a file of the other form, and
  `trend` (which gains an `elapsed_form` column) refuses a history whose rows
  carry both; before, both forms went into one history and `trend` averaged
  them. `pi-benchmark-compare.sh` and `pi-benchmark-summary.sh` refuse a history
  holding both (exit 1) and read one form's history as that form, so compare's
  cross-form rule applies to it; a history without the column equals no form,
  and `--max-delta-pct` refuses it. **Upgrade:** a history written before this
  is refused by `append` and `trend`; if you know which form it holds, add the
  column: `sed '1s/$/,elapsed_form/; 2,$s/$/,run/' old.csv > new.csv` (or
  `point`). Design reviewed by Fable.

- **The thread-invariance tests no longer compare a report with a digest taken
  on another host** (FND-460, #756): a report's last printed digit depends on the
  host's libm and the CPU it dispatches on, so the two committed digests in
  `dense_cpu_threads.rs` held on CI only by chance. Each test now compares one
  thread with a pool pinned to four (an unset pool is one thread on a one-core
  host) and checks the report solved; bit identity to the old code stays with
  the `nec_solver` unit tests.

- **The Hallén solver forms the corner term of a bent or junctioned wire across
  all cores** (FND-413, #753): the integral of every source over every observing
  segment, which was nearly all of such a point's time, is formed row by row on
  the rayon pool from 128 segments up, bit for bit what the serial loop gave. An
  inverted V on a vertical feeder over PEC (443 segments, a junction), one
  frequency: 3.17 s → 0.22 s on 32 threads; the same V as a bend, 1.22 s →
  0.09 s. A sweep with more points than cores gains little, since its points
  already run in parallel. The report is byte-identical on one thread and on all.

- **The pre-push gate and CI check that no apostrophe ends a single-quoted
  program in a shell script** (FND-459, #755), with `shellcheck -i SC1011`: an
  apostrophe in an awk comment did so twice, and with two of them the script
  still parses and the program is spliced silently. `scripts/check-all.sh`
  now needs `shellcheck` installed.

- **`--solver sinusoidal` forms its Galerkin projection about twelve times
  faster** (FND-414, #752). The projection `Tᵀ·Z·T` summed each element down a
  column of row-major arrays, one cache miss per term, on one thread: 3.5 s of a
  4.4 s single-thread solve of a 1201-segment dipole. It is now accumulated
  along contiguous rows, four output rows per pass, and formed across the
  thread pool from 128 basis functions. Every element keeps its terms and
  their order, so the results are the same bits: a 1201-segment dipole takes
  0.31 s instead of 3.8–4.0 s (1.78 s instead of 4.6 s on one thread).

- **A malformed `FNEC_SWEEP_MEMORY_BUDGET_MB` budgets the sweep as if it were
  unset** (FND-437, #742): on half of what the host and the process's cgroup
  leave available (Linux), or with no cap where that is not known. A value that
  is not a whole number of megabytes (`lots`, empty, `-1`, `1.5`) used to run the
  sweep with no budget at all, after a warning; a value that is not Unicode used
  to take the host's budget with nothing said, and since FND-436 is warned about
  the same way. The warning now says what the sweep is budgeted on
  (`…; the sweep is budgeted as if it were unset: half the available memory
  (N MB)`). Accepted as before: blanks around the number and a leading `+`; a
  number past what 64 bits hold now saturates, as any large value lifts the
  budget, where it was refused as malformed; `0` stays a budget of nothing, one
  point at a time. The `info:` line that says the budget caps the points in flight
  now names an explicit budget as `FNEC_SWEEP_MEMORY_BUDGET_MB`'s, where it called
  every budget "half the available memory".

- **The main command's JSON writes every number in its shortest round-trip form**
  (FND-429, #734): a whole number is a float (`"freq_mhz":14.0`, was `14`) and a
  value below 1e-5 or from 1e16 uses an exponent (`-1.6354833868653675e-5`, was
  `-0.000016354833868653675`). The values are identical; a script that compares
  the JSON as text sees new bytes. This is the form `fnec converge` already wrote.

- **`fnec sweep --resonance` refuses a template whose `FR` card asks for more than
  one frequency** (FND-417, #731). It searched at the card's first point and
  printed a result that names no frequency, exit 0: a five-point card converged to
  the one-point card's answer, and a descending card searched at its highest
  frequency. It now exits 1 and says to give the card one point. `fnec converge`
  and the main command still solve every point.

- **`fnec sweep --resonance` refuses a template that drives more than one segment**
  (FND-427, #733). It tuned the first feedpoint's reactance while the others kept
  driving, and printed a result that names no port, exit 0. It now exits 1 and
  says to drive one segment; two `EX 0` cards on one segment are still one
  feedpoint and are searched.

- **The far-field power integral runs on every thread: a 1201-segment point with an
  `RP` card solves in 0.30 s where it took 4.25 s, with the same digits** (FND-412,
  #712). With an `RP` card every frequency point integrates the radiated power
  over the sphere (181 × 360 directions × N segments), twice — once to normalise
  the pattern and once for the gain correction — in two copies of the loop, one
  thread each: 1.2 s of a 1201-segment point. There is now one copy; its terms
  are computed a θ row per task across the rayon pool and added in the serial
  order, so the sum is bit-identical (a unit test compares it with both old
  copies word for word). Measured 2026-12-06, median of 5, load average 8 to 10:
  1201 segments with `RP`, `--exec cpu` 4.25 s → 0.296 s (1.51 s with FND-404
  alone; 2.16 s on one thread), `--exec gpu` 2.38 s → 0.54 s; 301 segments 0.357 s
  → 0.034 s. The integral is still evaluated twice per point: the two consumers
  compute the wavenumber two ways (`2π/(c/f)` and `2πf/c`), which differ in the
  last bit for about a third of frequencies, so one shared value would not be
  bit-identical (FND-412 stays open for that).

- **The dense CPU route uses every thread: a 1201-segment point solves in 0.21 s
  where it took 3.0 s, with the same digits** (FND-404, #710). From 128 segments
  the Z-matrix fill and the normal matrix's rows run across the rayon pool, and the
  LU updates the rows below each pivot concurrently while 64 or more remain; below
  those sizes each runs on one thread, so a sweep of small decks (its points
  already on every core) is unchanged: a 200-point, 51-segment sweep reads 13 ms
  before and after. Each kernel does the same operations in the same order per
  element, so every result is bit-identical to one thread (unit tests per kernel,
  and a CLI test pins the 1201-segment report to the pre-change digest at
  `RAYON_NUM_THREADS=1` and at the default). Measured 2026-12-06 on a shared
  32-thread Ryzen 9 9950X3D, median of 5, load average 5 to 9: 1201 segments, no
  pattern, 2.98 s → 0.214 s (4 threads 0.281 s, 1 thread 0.879 s; nec2c 1.3.1
  takes 0.60 s); with an `RP` card 4.11 s → 1.46 s, the rest being the far-field
  power integral (FND-412); a 64-point, 301-segment sweep 0.229 s → 0.136 s.
  `RAYON_NUM_THREADS` now bounds the threads inside a point as well, and a sweep
  point's printed time is wall time that can include another point's work. **Run
  `fnec calibrate` again:** the calibration epoch is now 2 and a file from epoch 1
  is refused (the run stays on the CPU and says so), because the CPU now beats the
  device on decks the old crossover sent to it. The per-point memory figure was
  re-measured and stands at about 7 × 16·N².

- **The CPU route forms its normal matrix about 6× faster, with the same bits**
  (FND-404, #709). The Hallén least-squares solve formed `MᴴM` with a triple loop
  that read two entries one heap row apart for every term and computed both
  triangles of a Hermitian matrix: 2.24 s of a 2.86 s point on a 1201-segment
  dipole (78 %; the fill is 3 %, the LU 15 %). The sums now run over a
  column-major copy, upper triangle only, four columns at a time, and the lower
  triangle is the exact mirror. Every entry is the same terms added in the same
  order, so the matrix is bit-identical (a unit test compares every word with the
  old loop) and every printed digit is unchanged. Still one thread: the 1201-segment
  point takes 1.15 s where it took 3.55 s (median of 5, load average 6 to 14 on a
  shared 32-thread host). The column-major copy costs one more `16·N²` bytes while
  the matrix is formed.

- **A GPU crossover that rests on fewer winning sizes than `fnec calibrate` stops
  at says so** (FND-411, #713). A calibration stops after three winning sizes in a row,
  or earlier once a CPU run passes 4 s, so a threshold can rest on one win at the
  edge of what was measured: this workstation's sweep crossover (1000 segments)
  does. `fnec calibrate`'s summary and the automatic pick's reason now add "the
  GPU won at only the largest size measured" (or "the 2 largest sizes") in that
  case. The pick itself and what is measured are unchanged; recalibrating on a
  quiet host is how to firm such a threshold up.
- **One pricing for every feedpoint: the CLI, `fnec_py`, the GUI, the worker and the
  gain correction price through `nec_solver::price_feedpoints`** (FND-380, #695).
  Five frontends each walked the driven segments, resolved the drive voltage and
  divided it by the current, and three more copies of `Σ ½Re(V·I*)` sat beside
  them. Two differences between the copies were pinned and decided: a zero current
  at a tag-0 `EX` card named the card's own `tag 0, segment 32` in the CLI and the
  resolved `tag 2, segment 11` in `fnec_py`; it now names the resolved segment
  everywhere (FND-282). A current source is priced from the current the solve
  holds at its segment in every frontend, where `fnec_py`, the GUI and the worker
  used the card's `i0` — the same number to the printed digit, because the
  constraint holds the current at `i0` (a `TL`/`NT` at a current source is
  refused). Corpus digits, the GUI and the Python bindings are unchanged.

- **A worker names the task it could not decode when it can read the task's id**
  (FND-355, #696). `fnec worker --stdio` answered a task line it could not fully
  decode (a `null` or missing `frequency_hz`, a wrong-typed field) with
  `task_id: "unknown"`, so the operator's message and any pipelined controller lost
  which task failed. It now answers with the line's own `task_id` when that is a
  string; a line with no readable id, a duplicated `task_id` and an over-long line
  still answer `"unknown"`. Controllers are unchanged: they accept the task's id or
  `"unknown"`, so every released controller reads the new answers.

- **The Hallén "reciprocity" tests say what they test** (FND-353, #693). Three unit
  tests in `nec_solver::matrix` named reciprocity used a mirrored pair of identical
  segments, so they held by geometry and could not fail on a confused observer and
  source (the point-matched pulse-basis Hallén matrix is not symmetric for unequal
  segments). They are renamed for what holds, and two tests through
  `assemble_z_matrix` pin what the element reads: the source segment's length, not
  the observer's, and `abs(A01)/abs(A10) = l1/l0` far apart, which fails on a
  transposed fill. Tests only; no change to the product. A port-level reciprocity
  gate was not added: no sabotage it would fail was found (see the ledger).

- **The scratch-path test gate sees more than one spelling** (FND-352, #688).
  `scripts/check-scratch-paths.py` matched `temp_dir(` only, and seven CLI test files
  that built their scratch paths another way passed it while printing OK. It now
  also matches `CARGO_TARGET_TMPDIR`, `OUT_DIR`, a `.tmp/` path, a `"/tmp` literal
  and the link and copy primitives `symlink(`, `hard_link(` and `fs::copy(`, and
  says in its docstring what it still cannot see. The last four files move onto
  `TempDeck` / `TempDir`. Tests and tooling only; no change to the product.

- **A sweep's run-level stderr lines come after its points, and a sweep killed
  half way leaves a prefix on stdout** (FND-332, part 2). The lines that need every
  point (`N of M sweep points solved on the GPU`, the surface-wave note, the
  residual caveat and the negative-resistance aggregate) now follow the last
  point and precede the closing `SWEEP_POINTS` section or JSON document; before,
  they preceded the first. A single-frequency run keeps its order byte for byte,
  and `--hosts`, which holds no tables, keeps its own. A text sweep that dies
  (an allocation abort, a panic, a closed pipe, Ctrl-C) used to leave stdout
  empty and now leaves the complete blocks printed so far, with no closing
  `SWEEP_POINTS` section and a non-zero status; a script that reads stdout
  should check the status.

- **A deck's observation grids are capped in total, and a NEC-2D report has a row
  cap** (FND-332, part 1, #677). `MAX_GRID_POINTS` capped each `RP`, `NE` or `NH`
  card on its own, but a frequency point builds every card's table at once: four
  maximal `RP` cards at one frequency held 833 MB with nothing bounding their
  number, and a 1000 x 1000 grid held about 180 MB per frequency of a sweep (112 MB
  of it after the point was done; nec2c holds 3.0 MB flat). The cards' points are
  now summed against the same 1 000 000 at the shared gate, so a deck of two such
  cards is refused in every frontend before solving, as one that large already was
  when it sat on one card. A NEC-2D report, which is built whole, is refused before
  the solve above 1 000 000 rows (grid points x frequencies). Part 2 (a sweep that
  prints each frequency as it completes) follows; until then a text or JSON sweep
  still holds every frequency's tables. Tests: `grid_run_budget.rs` and
  `the_grid_cards_of_one_deck_are_capped_in_total`.

- **The negative-resistance caveat is decided on net input power when several
  sources drive the deck, so a phased array's absorbing port is no longer called
  "physically impossible"** (FND-330, #676). A passive N-port accepts non-negative
  *net* power, `Σ ½Re(V·I*) ≥ 0`; one port's active impedance carries the mutual
  coupling and is negative on a correct array — two 5 m dipoles 1.25 m apart,
  `EX 0 1 11 0 1 0` / `EX 0 2 11 0 -0.7071 -0.7071`, 29.9 MHz: nec2c 1.3.1 prints
  feed 2 at −6.3977 + j53.763 Ω absorbing 1.0912e-3 W of the 6.1230e-3 W feed 1
  delivers (INPUT POWER 5.0318e-3 W = RADIATED), and fnec's −5.715 + j50.991 had
  the same sign and a "result is unreliable — please report it" line, in the CLI,
  the sweep aggregate ("4 of 5 sweep points…"), the GUI and `fnec_py`. A point
  whose ports together accept power is now silent; one that delivers negative
  power is ONE line naming the net power and the negative ports. A single source
  is unchanged to the byte (`Re Z < 0`), and a second source does not silence a
  wrong solve: the corpus U plus a 1 µV dipole 500 m away still warns (net
  −5.35e-6 W; nec2c +5.52e-6 W). The pulse and continuity bases take the same
  predicate. The GUI's single solve decides on net power; its sweep points carry
  one feed (FND-336), so a several-source GUI sweep gets no negative-resistance
  aggregate. Anchors and the order-swapped deck:
  `apps/nec-cli/tests/negative_resistance_array.rs`.

- **`--output-format nec2d` without `--exec`, or with `--exec hybrid`, stays on the
  CPU** (FND-334, #675). The automatic pick and hybrid's GPU lane chose the device
  for a free-space deck with an `RP` card; the device pattern keeps no field
  components, so the solve was paid for and the report then refused: a 505-segment
  dipole exited 1 with 0 bytes on stdout, and a 55-segment `--exec hybrid` sweep
  did the same (the lane has no size threshold). The request is now decided
  before the pick, ahead of the device probe and the calibration offer: exit 0 with
  the `--exec cpu` report, and one `info:` line giving the reason (the pick's own
  line, or hybrid's "runs on the CPU only"). An explicit `--exec gpu` is still
  refused before solving. The guide's example drops `--exec cpu`.

- **A group of `LD`, `EX` or `TL`/`NT` cards that another card interrupts is
  discarded when the family's next card arrives, as nec2c discards it**
  (FND-327, #674). nec2c's `iflow` frees the earlier cards of a family when an
  LD, EX or TL/NT card follows any card but its own family's, PT's or PQ's; fnec
  kept every card, exit 0, no word. `LD 5 / EX / LD 17` on a 10 m dipole now
  gives 83.549 − j58.430 as nec2c does, where fnec gave 101.57 − j63.44 with both
  loads; two dipoles with `EX 1 / LD / EX 2` drive tag 2 alone (41.089 − j99.902,
  INPUT POWER 1.7607e-3 W, one FEEDPOINTS row), and `TL 50 / EX / TL 300` is the
  300 Ω line alone. `FR`, `GN`, `GD` and the other cards fnec ignores break a
  group too; `PT`, `PQ`, `CM` and comment lines do not. The parser drops the
  earlier cards with one warning naming the restarting card, the card that
  broke the group and each discarded card; the deck echo keeps them, as nec2c's
  does. A discarded card is not shown by the GUI editor nor written by Save-as.
  See the card-support matrix's [Program-control cards](card-support-matrix.md#program-control-cards).
- **An `EX` voltage source written with no voltage is driven at 1 V, as NEC-2
  drives it** (FND-328, #672). nec2c replaces a type-0 or type-5 voltage below
  1e-20 — `EX 0 1 11 0`, blank fields read as zero — with 1 + j0 V; fnec kept
  the 0. A lone such source exited 1 with a diagnosis blaming "a zero-amplitude
  source and a frequency so small the solve underflows"; one beside a driven
  source solved silently at 0 V, a parasitic element nec2c does not have. Two
  parallel dipoles, `EX 0 1 11 0 1 0` / `EX 0 2 11 0 0 0`, now give both rows
  V = 1, 154.62 + j46.507 Ω (nec2c 154.74 + j49.819), and the lone source
  78.955 + j43.484 Ω (nec2c 79.034 + j45.856), with a warning naming the line
  (`write the voltage to silence this`). The 1 V reaches the solve, the SOURCES
  table, NEC-2D's INPUT PARAMETERS and the GUI editor alike; the card echo keeps
  the card as written, as nec2c's does. fnec's own `EX 4` current source at 0 A,
  which NEC-2 has no default for, is refused by name before a solve.
- **`url` 2.5.8 → 2.5.9 (RUSTSEC-2026-0592)**, a stack overflow in
  `Url::origin()` on nested `blob:` URLs; `cargo audit` failed on it from
  2026-12-02. `Cargo.lock` only (`form_urlencoded` 1.2.2 → 1.2.3 with it).
- **The benchmark comparison scripts no longer pass when they compared
  nothing** (FND-351). `scripts/benchmark-compare-json.sh` printed "Result:
  PASSED" for a candidate that was not JSON, a missing file or an empty
  summary, because its loops read `jq` through a process substitution whose
  failure `set -e` never sees; the dashboard's "Compare against CI baseline"
  step then reported `gate=passed`. It now refuses each of those, and a
  candidate that shares no entry with the baseline, with exit 1.
  `scripts/pi-benchmark-compare.sh` exits 3 when no row pair was compared (an
  empty CSV, or GPU rows that all failed), in its G5 and two-file modes.
  `scripts/test-benchmark-gate.sh` covers every case and now runs in
  `scripts/check-all.sh` as well as in CI.
- **A deck line beginning with `#` or a space is a comment, as nec2c reads it;
  an indented card is no longer applied** (FND-329, #671). nec2c's `load_line`
  discards a line whose first character is `#` or a space; fnec trimmed every
  line first, so ` LD 0 1 11 11 100 0 0` on a 10 m dipole loaded 100 Ω that
  nec2c never applies — 163.69 − j57.72 Ω, exit 0, no warning, where nec2c
  reads 64.355 − j55.751 — and ` GW 2 …` built a parasitic element nec2c does
  not have. The first byte now decides, before the trim, in the geometry, the
  program cards and the CM/CE block alike: fnec gives 63.687 − j57.724 for the
  indented load, with a warning naming the line when its first word is a card
  (`remove the indent to make it a card`); `#` lines (`#LD …`, `# a note`),
  which fnec refused as unknown cards, are skipped silently, also between a
  tapered `GW` and its `GC`; and a tab-led line, which nec2c refuses and fnec
  solved as a card, is refused by name ("remove the tab, or start the line with
  `#`"). The NEC-2D output's COMMENTS block reads the same rule. `'` stays a
  comment, a documented superset of nec2c. See the card-support matrix's
  [Line conventions](card-support-matrix.md#line-conventions).
- **`--ground-solver sommerfeld` declines a mesh coarser than its height instead
  of returning a reactance up to 500× wrong** (FND-325). Its reaction sum samples
  the reflected kernel once per segment pair, and where a segment is longer than
  its height above ground it keeps the kernel's peak and never samples the lobe
  that cancels it: a λ/2 dipole 0.02 m up on 0.238 m segments read
  1185.64 + j132187.3 Ω, exit 0, against nec2c's 177.86 + j255.89, and the
  low-ground warning named the flag as the remedy. The correction now applies
  only where every segment is no longer than its midpoint's height — the same
  bound for horizontal and tilted wires, measured ≤ 2.5 % from nec2c at 1.0 —
  and otherwise keeps the reflection-coefficient result with a warning naming
  `--solver mpie` (`gsolver=sommerfeld-declined-resolution`). Below 0.01 λ an
  applied correction carries a caveat on its `info:` line (first-order in the
  current, it reads R 5–20 % low there). The low-ground warning names the flag
  only where it applies inside both bounds — one verdict,
  `sommerfeld::correction_verdict`, for the solve, the caveat, the advice and
  the `diag:` line. `fnec converge` says a decline once per run, naming the
  meshes it hit. The ρ-grid's interpolation error inside the bound is FND-354.
- **The mint's CI gate says pending, cancelled or failed, and judges the push CI
  run** (FND-324). Dispatched 21 s after a merge, the Mint release tag workflow
  refused with "CI is not green (failed)" while two jobs were still running; a
  run cancelled by a later push read "failed" too. `scripts/mint-ci-verdict.py`
  now judges every job of the push-event `CI` run at the commit and names the
  state, the jobs, the run and the remedy (wait, `gh run rerun`, fix main),
  reading every page of the API itself: `gh api --paginate --jq` reduced each
  page separately, so a commit with more than 30 check runs could never be
  minted. Scheduled and dispatch runs no longer decide, so the weekly run that
  fails on an unminted release's age cannot block that release's mint; they are
  listed in the run summary. `docs/release-process.md` step 2 says what each
  refusal word asks for.

- **The controller's read of a worker's answer is bounded** (FND-331). The
  distributed controller read each worker's stdout with an unbounded `lines()`,
  so a worker (local or over `--hosts`) writing a line without end grew one
  string until the controller aborted on out-of-memory; the 15-minute deadline
  bounded the wait, not the allocation. It now reads with the same bounded,
  draining read the worker has used on its own stdin since FND-096: a line past
  the protocol's 4 MiB maximum is refused without being allocated, its tail is
  drained so the next line is read as itself, and the line is skipped as a
  stray, with a warning, while the worker stays in the pool (FND-326). `MAX_LINE_BYTES` and that read now live once, in
  `nec_worker::protocol`, for both ends.
- **A distributed sweep's answers are paired with the frequencies they answer**
  (FND-326). The controller took the next line on a worker's stdout as the
  answer to the task just sent, and over SSH that stdout also carries whatever
  the remote login shell prints: one `.bashrc` `echo` failed the first point
  ("unusable result") and printed every later impedance against the next
  frequency — 13.5 MHz showed 13 MHz's 60.70 − j80.94 — with exit 1 and no word
  of the shift. The controller now reads until the line that names the task by
  `task_id` (or the worker's `"unknown"`, its answer to a task line it could not
  read). A line that is not a result, a result for another task and an
  over-long line (FND-331) are skipped, and a warning names the worker, quotes
  the lines and asks for its shell startup to be kept silent on stdout; the run
  exits 0 with the right numbers. A solved answer whose `frequency_hz` is not
  the task's fails that point and keeps the worker; a worker that writes 64
  lines that answer nothing for one task is removed from the pool, and the
  controller holds at most 65 unread lines from a worker however fast it writes
  (FND-356).
  The CLI also checks each point's frequency against the one it asked for.

### Added

- **`--hallen-basis linear` solves junctions, closed loops and radius steps over ground,
  standing on it, and receiving** (FND-504, FND-505, #823; experimental): over perfect and
  finite ground, on perfect ground, and under a plane wave, with everything the free-space
  case takes; **its results differ from the default**. No reference antenna of the gate
  covers these combinations. They rest on identities: a grounded antenna equals itself and
  its image written out, a bent wire equals the same wire on the separate-conductor route,
  and symmetric antennas stay symmetric, all to rounding. Two practice junctions 1.5 m over
  a perfect or a finite ground read 0.42 to 0.95 Ω from nec2c's converged value with the
  same kind of ground, `pulse` 1.8 to 6.4 Ω; against nec2c's Sommerfeld ground both bases
  are 1.5 to 4.1 Ω off, `linear` the further on the finer mesh, because fnec's Sommerfeld
  correction does not cover these antennas in either basis (it warns). The warning about loops and
  radius steps without a reference value now covers these decks and names a loop that only
  the ground closes. The refusals `section-graph-ground` and `section-graph-wave` are gone; a
  grounded riser of one segment (`one-segment-section`) and a `GC` taper (`tapered-wire`)
  are still refused. Pulse results, and the linear results of every deck that solved before,
  are unchanged to the bit.

- **`--hallen-basis linear` solves junctions, closed loops and radius steps in free space**
  (FND-504, FND-505, #822; experimental). Three or more wires that meet at a point, closed
  loops, and wires that change radius now solve in the linear basis with voltage or current
  sources, loads, `TL`/`NT` networks and sweeps; **its results differ from the default**. On
  five practice antennas with three or four arms at one point it is 0.36 to 1.21 Ω from
  nec2c's converged value at two meshes each, where `pulse` is 1.5 to 6.5 Ω. On the gate's
  T-shaped antenna, registered before any was solved and run once, it is 3.3 and 1.6 Ω away
  and `pulse` 12.8 and 5.6; that reference is itself uncertain by 1.2 Ω. Closed loops
  and changes of radius have no trusted reference value: loops rest on exact self-checks and
  convergence, a change of radius is not checked against a reference, and `linear` warns of
  both. A second new warning, `the linear system is nearly singular`, covers a short piece
  between two junctions cut into segments far shorter than the wire radius, where the
  impedance looks plausible and can be wrong. The same antennas over any ground or under a
  plane wave were still refused by this change, as `section-graph-ground` and `section-graph-wave`
  instead of `section-graph`. `linear` now also refuses two decks it took for a wire of one
  radius: a `GC` radius taper (`tapered-wire`) and a change of radius on a deck where a
  straight run is one segment long (`one-segment-section`), where a 3:1 step read 9.7 Ω from
  the same wire on a finer mesh. A solve on 18 to 390 segments takes 10 to 57 ms against 3 to
  37 ms for `pulse` (whole run, 32 threads). Pulse results, and the linear results of every other deck
  that solved before, are unchanged to the bit.

- **The Hallén gate judges a T-shaped antenna and registers the linear basis's prediction
  for junctions** (FND-504, FND-505, #821). `pulse` fails its accuracy bound on both of the
  T's rows, 12.8 and 5.6 Ω from nec2c's converged value (85 rows in all), and the coarser
  one is claimed. `holdout.toml` registers P9J before `linear` can solve any junction; it
  also lists the wire of three radii, which has no reference value. Because the T's own
  reference is uncertain by 1.2 Ω, eight practice antennas join `hallen-dev/`: five with
  three or four arms at one point and sharp reference values, two closed loops, and one
  wire of two radii. New finding FND-517: a radius step under 1 µm is read as no step, which
  matters on wires around 0.1 mm. Developer tooling; no result changes, and `linear` still
  refuses junctions, loops and radius steps.

- **`--hallen-basis linear` solves receiving antennas** (FND-504, FND-505, #820;
  experimental). A deck lit by a plane wave (`EX 1`, `2` or `3`), one direction or a sweep,
  now solves in the linear basis wherever a driven one does: separate conductors, straight
  or bent, loaded, in free space, on perfect ground or over a ground, through the main
  command and the Python bindings; **its results differ from the default**. On two practice
  antennas in free space, a straight λ/2 wire and an inverted V, the observed current is
  0.65 to 1.84 % of its size from nec2c's converged value at two meshes each, where `pulse`
  is 2.8 to 10.1 %. On the gate's four rows, a straight wire under a broadside wave,
  registered before any was solved and run once, it is 0.33 to 1.04 % away and `pulse`
  2.7 to 11.7 %. The wave is integrated exactly along the wire, not taken at each
  segment's midpoint as `pulse` does. A 37 × 73 receive sweep on 41 + 41 segments takes 1.2
  to 1.6 times as long as in `pulse` (2.8 to 3.4 s against 2.1 to 2.3 s on 32 threads), a
  single direction on 301 segments 23 to 39 ms against 15 to 22 ms (whole run). The refusal
  `plane-wave` is gone; `--hosts` still refuses a receive deck. Pulse results are unchanged.

- **`--hallen-basis linear` solves antennas over ground** (FND-504, FND-505, #819;
  experimental). Wires over a perfect or a finite ground, not touching it, now solve in the
  linear basis with everything it takes in free space, and `--ground-solver sommerfeld`
  works with it, on the main command and `fnec converge`; **its results differ from the
  default**. The ground model is the one `pulse` uses, warnings included. On four practice
  antennas (a level and a sloped λ/2 wire and a bent V over `GN 1`, a level wire with the
  Sommerfeld correction) it is 0.55 to 1.13 Ω from nec2c's converged value at two meshes
  each, where `pulse` is 2.2 to 4.9 Ω. On the gate's own six rows over ground, registered
  before any was solved and run once, it is 0.45 to 1.30 Ω away and `pulse` 2.7 to 13.3 Ω.
  Without the Sommerfeld correction it keeps the reflection model's own error: over average
  ground the finer mesh reads 1.13 Ω from nec2c's `GN 2`, `pulse` 0.99 Ω. The Sommerfeld correction itself is 0.3 to 1.2 % of
  its size different between the bases. A level wire of 301 segments takes 20 ms against
  15 ms for `pulse`, a sloped one 54 ms against 23 ms (whole run, 32 threads). The refusal
  `ground-image` and the usage error with `sommerfeld` are gone. A wire touching or
  crossing a finite ground, below ground or lying in it is refused as under `pulse`. Pulse
  results are unchanged.

- **`--hallen-basis linear` solves arrays: several separate conductors** (FND-504,
  FND-505, #817; experimental). A Yagi's or a phased array's wires, a wire beside a bent
  one, two or more verticals on a `GN 1` ground and a `TL` or `NT` between two wires now
  solve in the linear basis; **its results differ from the default**. On two practice
  arrays with nec2c limits, a λ/2 wire and its director 0.10 λ away, parallel and turned
  45°, it is 0.42 to 0.64 Ω from the limit at 15 and 31 segments per wire, where `pulse`
  is 2.0 to 3.5 Ω and nec2c 0.6 to 1.1 Ω from it. On the gate's six array rows (a λ/2 wire
  beside a parallel and a skew one, and two driven wires), registered in advance and run
  once, it is 0.50 to 1.20 Ω from the limit where nec2c is 0.81 to 2.06 Ω and `pulse` 2.05
  to 4.59 Ω. Three wires of 101 segments take 0.023 s
  against 0.020 s for `pulse` (whole run, 32 threads). The refusal `several-conductors` is
  gone. A wire end touching the inside of another wire's segment, and wires crossing
  within a few radii, solve as separate conductors without a warning, as under `pulse`.
  Pulse results are unchanged.

- **`--hallen-basis linear` solves one conductor on perfect ground** (FND-504, FND-505,
  #816; experimental). A wire that touches a `GN 1` ground — a vertical, an inverted L, a
  sloping wire — now solves in the linear basis, with voltage sources, `EX 4`, loads and
  networks; **its results differ from the default**. It is solved as one free-space wire
  with its image, as `pulse` solves it, and reads what that wire written out by hand
  reads. On an inverted L (0.15 λ up, 0.10 λ along) it is 0.32 and 0.19 Ω from nec2c's
  converged value at two meshes, where `pulse` is 0.69 and 0.40 Ω from it. On the Hallén
  gate's four quarter-wave verticals it is 0.28 to 0.40 Ω from it, `pulse` 1.2 to 7.2 Ω,
  exactly as registered in #815. The refusal
  `pec-contact` is gone: two grounded wires are `several-conductors`, a junction or a wire
  grounded at both ends is `section-graph`, and a grounded riser of a single segment is
  refused as `one-segment-section`. The short-tip caveat and FND-278's joined-gaps caveat
  are not printed under `linear` there either. Pulse results are unchanged.

- **The Hallén gate judges ground contact, ground images, plane waves and arrays, and
  registers the linear basis's predictions for them** (FND-504, FND-505, #815). Twenty
  more rows are judged, among them three new two-wire arrays with nec2c limits (222 rows,
  220 decks): `pulse` fails its accuracy bound on all twenty (83 in all) and 18 are
  claimed (77). `holdout.toml` registers P9C, P9A, P9G and P9W before `linear` can solve
  any of them. For the monopole in contact and for the plane wave the prediction is exact:
  the values the first run must read, computed from solves the basis already does, with
  every bound met. No reserved row is started under `linear` before its one run, the
  content guard covers every reserved antenna, the route table uses other antennas, and
  `scripts/check-linear-basis-uses.py` refuses a new file that names the basis without
  being listed. The two rows on fnec's default ground are printed and not judged, because
  its model is not nec2c's. Developer tooling; no result changes, and `linear` still
  refuses all of these routes.

- **`--hallen-basis linear` solves one bent conductor** (FND-504, FND-505, #814;
  experimental). A free-space wire with bends — an inverted V, an L, a U, or a straight
  wire whose `GW` cards are reversed or out of order — now solves in the linear basis,
  with voltage sources, `EX 4`, loads and networks as on a straight one; **its results
  differ from the default**. The current runs straight across a bend and each bend adds
  two conditions, one scalar potential and the jump of the tangential vector potential.
  On a λ/2 wire bent by 35° at two thirds of its length, fed at two places, it reads
  0.43 to 0.96 Ω from nec2c's converged value where `pulse` reads 1.58 to 3.65 Ω. On an
  L, a U, a Z and an inverted V (16 decks), whose required accuracy was committed before
  they were solved, it is closer than `pulse` on every deck and met the requirement on
  all 15 that could be judged. Loads, `EX 4` and
  networks on a bent wire are covered by identity tests, not by a gate family. The
  refusal `conductor-paths` is gone: two separate wires are `several-conductors`, and a
  straight piece of one segment is refused as `one-segment-section` (new). FND-278's
  joined-gaps caveat is a pulse-basis caveat and is not printed under `linear`. Pulse
  results are unchanged.

- **The Hallén gate judges its bent wires, and registers the linear basis's
  prediction for them** (FND-504, FND-505, #813). The 16 rows of class `bend`
  (families F15L, F15U, F15Z, F15V) are judged in both passes: the pulse red set
  gains three C1-red rows (63 in all) and six rows are claimed under C3 (59). Before
  any linear solve of a bend, `holdout.toml` registers P8: every judged row passes C1,
  C2 and C4′ with no waiver, every claimed row C3. The linear pass does not solve a
  registration's rows until it has a result, except under
  `HALLEN_GATE_ONE_RUN=<id>`; a content guard refuses decks like these antennas under
  any spelling; the route table gains five conductor-path rows; and two
  development families with nec2c limits, not gate families, are committed under
  `apps/nec-cli/tests/data/hallen-dev/`: DR, a half-wave wire bent by 35°, which the
  linear basis must pass before P8's one run, and DL, printed only because its limits
  are too uncertain to judge by. Developer tooling; no result changes.

- **`--hallen-basis linear` takes loads, current sources and networks on its one
  wire** (FND-504, FND-505, #812; experimental). `LD` cards and `--loads-config`,
  an `EX 4` source in place of `EX 0`, and `TL`/`NT` cards between segments of the
  same straight free-space wire now solve in the linear basis; its results differ
  from the default. A load at the feed shifts Z by itself to 2e-7 Ω, a current
  source reads the voltage source's Z to 1e-12 Ω, and a shunt on an undriven
  segment reads its series load to 5e-8 Ω. The refusals `loads`, `networks` and
  `current-source` are gone; seven routes remain refused, among them
  `several-conductors`: **a `TL` between two wires, the card's common use, is still
  refused**, and `EX 4` with a network is refused in both bases as before. An `EX 4`
  solve prints a residual under `linear` (`n/a` under `pulse`). An `LD 5` load is
  lumped per piece, as in `pulse`. Pulse results are unchanged.

- **`--hallen-basis linear` solves one straight conductor** (FND-504, FND-505;
  experimental; bent ones: the first entry above). A single wire in free space — one `GW`, or several joined end to
  end into one straight conductor — fed by voltage sources (`EX 0`/`EX 5`) (loads,
  networks and `EX 4`: the entry above) is solved with piecewise-linear current (hats, zero at
  both tips) and Hallén's equation matched at both tips as well as at every
  segment midpoint. **Its results differ from the default**: a 21-segment λ/2
  dipole at 14 MHz reads 79.18 + j44.97 Ω where `pulse` reads 78.75 + j42.33.
  Every other deck is refused naming its route:
  `unsupported-topology` (new: a geometry the routes do not name),
  `several-conductors` (new, replacing `plain`: an array of separate wires),
  `one-segment-section`, `section-graph`, `pec-contact`, `ground-image`,
  `plane-wave`. Through every frontend that
  takes the flag: the main command, `--hosts` (the workers solve it), `fnec
  converge`, `fnec match` and `fnec_py`; `--exec gpu`/`hybrid` solve it on the
  CPU. Its residual covers the two tip rows, and FND-505's short-tip caveat (a
  pulse-basis caveat) is not printed under it. On the Hallén gate it passes with
  24 user-approved exceptions, and on the holdout family H1, solved once before
  any of them was written, every red row and listing is of a kind its committed
  prediction allows; the gate now judges `linear` on every run and pins its
  values (`baseline-linear.json`). The default stays `pulse`, and pulse results
  are unchanged.

- **`GpuSolveDeclined::is_transient()`** (FND-424, #727): whether a GPU solve's
  decline is a fault of the moment (no adapter, a failed device) that one re-run
  may clear, rather than one of its input. The GPU tests decide their re-run
  through it instead of a copied match arm.
- **`--output-format json` records say whether their impedance carries the
  Sommerfeld correction** (FND-488, #786): each record of a point the correction
  was requested for (`--ground-solver sommerfeld`) carries `gsolver`, the `diag:`
  line's value for that point — a value beginning `sommerfeld-applied` where
  `z` includes the correction (FND-497), or one beginning
  `sommerfeld-declined` where `z` is the reflection-coefficient result. The key
  is absent where the correction was not in play (the flag not given,
  `--solver mpie`, no finite ground, `--hosts`); absent says nothing about
  whether `z` includes the ground's surface wave, which under `--solver mpie` it
  does. `fnec match` notes a block whose correction was declined.
- **A Hallén caveat for a short piece at a free wire end** (FND-505): where a
  free end is a short piece beside a much longer segment, Hallén's pulse basis
  reads the conductance low (2.4–20 % on λ/2 dipoles, where nec2c and the MPIE
  stay within a few percent). Such a deck now warns once per free end, naming
  the end, the long segment and their ratio, and points to comparable lengths or
  `--solver mpie`. The rule (`h/d ≥ 7` and `ln((h/d)/3)·(d + h)/λ ≥ 0.01`, judged
  on the deck's own segments, per frequency point; `fnec converge`, `--hosts`
  and the GUI judge a sweep once at its highest frequency) is empirical, a
  stopgap until the basis redesign that fixes the defect; the MPIE does not warn.
- **nec2c's extrapolated limit for each family of the Hallén gate** (FND-504):
  `scripts/nec2c-limit.py` runs nec2c on a ladder of meshes for each of the 23
  pre-registered families in `apps/nec-cli/tests/data/hallen-gate/families.json`
  and fits the limit Z∞ and its uncertainty u (three models over four windows,
  Run 3's estimators), refusing a ladder under 8 points or a decade unless it is
  marked short, a mesh below segment/radius 8, and any nec2c run that prints
  anything or echoes another deck. The result, `limits.json`, is committed with
  its nec2c version; `nec2c-limit.py check` refits it without nec2c in the gate
  and CI. It reproduces Run 3's four limits (79.551 + j45.664 Ω, u = 0.196 Ω on
  the 1 mm λ/2 dipole), and the λ/4 monopole's limit equals half that within the
  combined u. Developer tooling; no solve changes.

- **The hat element, unrouted** (FND-504/505): `crates/nec_solver/src/hat_elem.rs`
  integrates a current linear on each half of a source piece, the element the
  linear Hallén basis will fill with. It is within 1e-9 (worst 1.8e-11) of an
  independent reference on self, tip, adjacent, near, far and off-axis pairs at
  0.1 and 10 mm, the reference pinned by QUADPACK values from
  `scripts/hat-element-anchors.py`. Nothing calls it yet and
  `--hallen-basis linear` was refused until the entry above. Developer code; no
  result changes.

- **The Hallén gate, report-only** (FND-504/505): `apps/nec-cli/tests/hallen_gate.rs`
  solves 216 pre-registered rows (214 decks: λ/2 dipoles at four radii, other
  lengths, an off-centre feed, loads, `EX 4`, a plane wave, ground, bends, a
  junction, a radius step; each with uniform and split free ends) and judges each
  against nec2c's extrapolated limit for its family with the family's uncertainty.
  The decks and nec2c's reading on each are generated by
  `scripts/hallen-gate-refs.py` and committed with provenance; the pulse basis's
  values at main are pinned in `baseline.json`, and its red set (51 rows, the
  FND-504/505 rows) must equal `expected-red.toml`. The route test
  `apps/nec-cli/tests/hallen_basis_routes.rs` records how far Hallén's routes are
  apart on a straight wire: 1.9e-7 Ω or better, except the section graph at
  0.074 Ω (FND-506). The gate rule was amended on 2026-12-20, after measurement
  M and Fable's re-review of it (§3): a definite flip of G's error fails C4′ only
  when nec2c's own error on the deck is definite and the fix lands opposite to it,
  and an exception row may carry `waives_c1`, refused unless the row is C1-red in
  `expected-red.toml`, the fix is closer to the limit than main at all five points
  of the estimator box, and it is within its ceiling. A holdout family H1 (λ/2 at
  0.5 mm; U, T9, T27, E27 at 11–31 segments) was added on 2026-12-20 with its
  prediction for the candidate basis committed first (`holdout.toml`), before any
  candidate solve on it; its rows are judged like F1/F2, flagged HO in the
  report, and an exception on one approved before the prediction's date is
  refused. Its 0.3 mm first form was replaced before any fnec solve because nec2c's
  ladder at that radius did not settle. Developer tooling; no result changes.

- **The Hallén gate judges its loaded and `EX 4` rows, and registers the linear
  basis's prediction for them** (FND-504/505, #810). The rows of classes
  `load-lumped`, `load-distributed` and `current-source` (families F9a, F9b, F10;
  twelve rows) are judged like the straight ones in both passes: the pulse red
  set gains their nine C1-red rows (60 in all), and all twelve are claimed under
  C3 (53 claimed). Before any linear solve of them, `holdout.toml` gains a second
  registration, P7: all twelve pass C1–C4′ with no `waives_c1` and no
  `waives_c2`, listings allowed, and the four `EX 4` rows equal their one-wire
  twins' linear Z within 1e-6 Ω. The holdout's guards cover every registered row
  (an exception approved before its registration's date is refused, `waives_c2`
  only on a LOW-POWER row, `HALLEN_GATE_HOLDOUT=defer` skips them and fails the
  run), and a claimed row the linear pass must solve and has no value for now
  fails instead of skipping every clause. The route table gains R9u (a shunt `NT`
  on an undriven segment against `LD 4` of its 1/y: 3.53e-6 Ω apart on pulse) and
  R9w (a `TL` between two wires). Developer tooling; no result changes.

- **A warning for a mesh coarser than λ/20** (FND-504): fnec's Hallén and MPIE
  solvers converge slowly on a coarse mesh — on a λ/2 dipole at 18 segments per
  wavelength both read the conductance 8 % high, and 26 to 32 % high at 6. A run
  in which any segment of the deck's own mesh is longer than λ/20 at the run's
  highest usable frequency (the deck's `FR`, or the list that replaces it) now
  warns once, naming the longest segment, how many are over, and the segment
  count on its tag that would bring it under. On every solver (`hallen`, `mpie`,
  `sinusoidal`, `pulse`, `continuity`) and frontend: the main command and
  `--hosts`, `fnec converge` (per mesh), `fnec sweep --resonance` (re-judged at
  the result), the GUI's caveats strip and the bindings. λ/20 is the redesign's
  scope boundary (user, 2026-12-19), not a fitted accuracy constant; the rule is
  per wavelength, so a short conductor of few segments (0.1 λ in 3) is not
  warned, and nothing has been measured there.

- **`--hallen-basis <pulse|linear>`, the Hallén current basis, and the basis
  printed wherever a Hallén result is** (FND-504, FND-505). `pulse` is the basis
  every release has solved in, and the default. `linear`, the piecewise-linear
  basis being built, was refused on every deck when the flag came in (it now
  solves one conductor, straight or bent, the first entry above): the run prints
  `info: --hallen-basis linear is experimental (FND-504, FND-505)` and stops with
  `the linear Hallén basis is not implemented for this deck's route (<route>) yet
  …`, naming the deck's route (`plain`, `conductor-paths`, `section-graph`,
  `pec-contact`, `ground-image`, `current-source`, `plane-wave`, `networks`,
  `loads`). The flag applies to `--solver hallen` only (any other solver: exit 2),
  is refused with `--ground-solver sommerfeld` when `linear`, and is taken by
  `fnec converge` and forwarded by `fnec match`, which checks that its child
  answered in the basis asked for. The basis a result was solved in, checked
  against the one asked for before anything is printed, is shown as
  `current_basis=` (last on the `diag:` line; `n/a` for a solver with no Hallén
  basis), a `HALLEN_BASIS` section immediately before `FNEC_BUILD` in the text
  report (no line of the `FORMAT_VERSION 1` layout moves), `hallen_basis` in JSON
  records and in `converge`'s mesh objects (` BASIS` on its `MESH` lines), and
  `Basis      : pulse` on the GUI's Solve tab (no control yet). Pulse results are
  unchanged: the Hallén gate's baseline passes unre-blessed and
  `--hallen-basis pulse` prints the default run's numbers bit for bit.

- **The worker protocol carries the basis** (FND-504). A task's `basis` is
  `"hallen"` (pulse) or `"hallen-linear"`, which the worker refuses by route as
  `unsupported_config` where the session does; an `ok` reply names the basis it solved in
  (`hallen_basis`, read as `"pulse"` when absent, so an older worker's replies are
  accepted), and the controller fails a task whose reply names another basis than
  the task's, as it does a reply on another mesh. A `--hosts` run prints the basis
  in each point's block and on its `diag: mode=distributed` line. The controller
  does not refuse `linear` itself: the hosts are dialled first, and the worker
  solves or refuses it as the session does (the first entry above).

- **`fnec_py` takes `hallen_basis=`** (FND-504) on `solve_deck_str`,
  `sweep_deck_str` and `solve_currents_deck_str`: `None` (the default, `"pulse"`)
  or `"linear"` (solved on one straight conductor, otherwise refused by route with
  `RuntimeError`); another string, or the
  keyword with `solver="mpie"`, raises `ValueError`. Each result dict of a Hallén
  solve carries `hallen_basis`.

### Fixed

- **`--ground-solver sommerfeld` is right for a straight wire with a card written backwards**
  (FND-556). A half-wave wire close to soil, written as three cards with the middle one turned
  round, read 95.40 + j192.51 Ω for 108.07 + j93.92, with no warning. Wires written as one
  card, or as cards end to end, do not change.
- **`--ground-solver sommerfeld` warns where its correction is not to be trusted** (FND-415).
  The correction assumes a small change. On a nearly level wire close to the ground, longer
  than half a wave or fed away from its middle, it could be several times off, and only a
  negative resistance was caught. Such a result now comes with a warning naming
  `--solver mpie`, and reads `gsolver=sommerfeld-applied-uncertain` on the `diag:` line and in
  JSON; `fnec match` adds a `NOTE`. The low-height warning no longer recommends the correction
  there. No impedance changes, and a half-wave dipole fed at its middle is not warned about.
- **A small gap closed at a joint no longer bends the wire** (FND-536, #841). NEC joins wire
  ends up to a thousandth of a segment apart. fnec moved the end and tilted the one segment
  beside it, which then counted as a bend: `pulse` was up to 18 % off the same antenna drawn
  closed, or refused it, `linear` up to 0.5 % and the MPIE 0.03 %. The whole wire is now laid
  straight, up to the next joint, bend or free end, and reads as the closed drawing. Two
  cases still bend: a short wire drawn to the side of the wires at both its ends, and a wire
  that would come to cross or to leave a third one. Decks whose ends meet exactly are
  unchanged. A distributed sweep needs workers of the same
  version.
- **`linear` is right between close parallel wires** (FND-547, #846). It read the inductance
  between two wires too high where they run a few radii apart: by 8.8 % at 3 radii, 2.35 % at
  5 and 0.43 % at 10. From 2.2 radii on it is now within 0.02 % of `ln(p/a)`, the value for
  currents spread evenly round each wire; `pulse` and the MPIE keep about half the old
  excess. That currents crowd to the facing sides is still in no solver here, and the warning
  on close wires gives new figures for it. **Antennas with wires that close move by percents**,
  in reactance: a level wire 1.5 radii above perfect ground by 8 %, a hairpin 2.5 radii wide
  by 12 %, a 10° V of 12.5 mm wire by 3 %, a wire rising at 5° from perfect ground by 2 %.
  Others hardly move: 119 of the repository's 393 decks, by 0.03 % at most. `pulse`, the MPIE and the sinusoidal solver are unchanged to the bit. A
  distributed sweep needs workers of the same version.
- **`--hallen-basis pulse` now says that it is off at a narrow joint** (FND-541, #845). Where
  two wires meet at a few degrees it was wrong without a word: by 100 % at 3° with the feed
  beside the joint, and wherever the feed is when the pieces at the joint differ in length.
  The default basis is right there. No result changes.
- **The warning on a short piece at a wire's end no longer says the conductance reads low**
  (FND-552, #844). It reads high on a dipole shorter than about 0.48 λ. The warning, given
  with `--hallen-basis pulse` only, now says how far off the answer can be and names the
  default basis as a remedy. When it is given is unchanged, and so is every result.
- **A taper in many small steps is no longer solved as one radius** (FND-549, #843). Steps of
  under a micrometre and 1 % were ignored one by one, whatever they added up to, and a finer
  mesh made every taper such a one: `linear` was up to 15 % off, `pulse` up to 17 %, and on
  slanted wires with rounded coordinates 26 and 33 %. Most of these decks had a warning;
  those with one step just over a micrometre had none. Every step now counts on a wire whose
  radii spread over more than 1 %, or a micrometre, between two junctions or free ends,
  round bends too; a difference of a millionth is a rounding and no step. A
  mast of 5.35 m from 30 to 20 µm in 63 pieces at 7 MHz reads X = −677.2 Ω for −661.7. At
  the threshold the answer jumps, by up to 0.3 % in `linear` and 0.7 % in `pulse` on the
  straight wires tried.
  - **It takes longer, and has a limit:** each piece of such a taper is solved as three, so
    a free one of 501 pieces takes about 2 s for 0.1 and a mast of 501 on perfect ground
    about 12 s for 0.3 (8 threads). One of more than 3333 pieces is refused, where it was
    solved as one radius.
  - A distributed sweep needs workers of the same version.
- **A radius step on thin wire is no longer ignored** (FND-517, #840). Two wires whose radii
  differ by less than a micrometre were solved as one wire of one radius, however thin they
  are: a corner of 0.5 and 0.05 µm wires read 30.6 − j8.0 Ω for 33.7 − j2.3. A step of more
  than 1 % now counts too. Wire of 0.1 mm radius and more reads as before to the bit. With
  `--hallen-basis pulse` such a step can move the answer 1 to 3 Ω the wrong way where a
  piece stands alone between two of them, as larger steps always have there. A piece shorter
  than 3 µm that stands alone so is refused by the default basis. A distributed sweep needs
  workers of the same version.
- **Points within a micrometre of each other are refused where they are not joined**
  (FND-543, #839). The solvers take two such points for one. NEC joins them only within a
  thousandth of a segment, so in pieces under a millimetre a gap could be solved as a joint:
  an L in 0.5 mm pieces, 0.6 µm open, read 51.9 − j166 Ω for 11.2 − j814. A wire in pieces
  under a micrometre was wrong as well. Both are now refused with what to draw instead, and
  so is a wire end up to half a micrometre above perfect ground when another wire stands
  on it.
- **`--solver mpie` says which segment it cannot feed, and what to do** (FND-542, #839). A
  feed on a wire of one segment between two junctions was refused with "no interior
  (degree-2) node to drive". The message now names the tag and segment, and the way out:
  three pieces there, fed in the middle.
- **Wires that only touch are no longer joined where Hallén cuts a segment** (FND-546, #838).
  The Hallén solver cuts the segment at a free wire end in three. Another wire that ended
  exactly on a cut was solved as connected there, or the deck was refused as a junction: a
  stem ending 2 m along a wire of 3 m segments read 8.59 − j1171 Ω, and 2.75 − j2099 a
  centimetre to either side. The cut now moves off the other wire, and the "without a joint"
  warning appears as it does elsewhere. Two wires that cross at a cut are refused as any
  crossing is; they were solved as one conductor. Other results do not change by a bit. A
  distributed sweep needs workers of the same version.
- **`fnec converge` no longer compares two different antennas** (FND-545, #837). NEC joins wire
  ends within a thousandth of their segment, so a finer mesh can let go of a joint or ground
  contact the deck's own mesh makes, or make one it does not. A vertical drawn 0.1 mm above
  perfect ground read 52.8 + j29.7 Ω as written, 24.9 − j712 and 24.9 − j707 on the finer
  meshes, and "settled". The study is now refused, naming the ends, the place and what to
  draw. `scripts/nec2c-converged-series.py` refuses the same with nec2c.
- **A wire end just above the ground is named** (FND-539, #836). As in NEC-2 an end is on the
  ground only within a thousandth of its segment. A little higher it is an open end, and
  nothing said so: a vertical fed at a third of its height reads 25.00 − j719 Ω with its base
  half a millimetre up and 52.81 + j29.66 standing on perfect ground. Every solver and
  frontend now prints one line for an end nearer to the ground than its radius, with a way out
  that fits the deck. No result changes.
- **Wires joined at an acute angle are solved however finely they are cut** (FND-537, #835).
  They were refused as "one conductor drawn on top of another" once their segments were
  shorter than about the sum of the radii over the sine of the angle: a 1 mm guy at 30° from
  the top of a 50 mm radius mast in 100 pieces, for example. The check now compares whole
  straight wires, so its answer no longer depends on the mesh. Duplicates and wires laid
  along each other are refused as before. No result that was given before changes.
  - Unjoined wires that cross at a small angle, or part from each other, are solved at every
    mesh, with the warning below.
  - Beside such a joint in segments under about 2 mm, nodes less than 1 µm apart are refused
    by name: the solvers would take them for one.
- **A feed, port or lumped load inside another wire is named** (FND-540, #835), or beside its
  own image in perfect ground. Beside a joint of a few degrees cut fine the solvers differ
  several times over there, and nothing said so. Every solver and frontend now prints one line.
- **Wires that touch without being joined are named** (FND-534, #834). A wire drawn through
  another a fraction of a millimetre off, or ending on the middle of another's segment, is
  solved as not connected, as in NEC-2, and nothing said so: a dipole crossed by such a wire
  reads 45 Ω of reactance where the joined antenna reads 101. Every solver and frontend now
  prints one line with the two segments, the point, and what to do. No result changes.
  - Two wires that cross exactly are now refused also where their segments are about 1 mm or
    shorter; there the check took them for parallel.
- **`--hallen-basis pulse` no longer crashes where a joint closes a small gap between
  crossing wires** (FND-535, #832). It refuses the deck, names the segment, and gives two ways
  out: the default basis, which solves it, or the joint drawn exactly.
- **The warning about close wires says what is true of the solver that ran** (FND-532,
  FND-533, FND-516, #831). It was measured on `pulse` and printed on every solver.
  - **Every solver:** parallel wires under 3 times the sum of their radii apart, where
    opposite currents crowd to the facing sides (2 % in reactance at that spacing, 14 % at half
    of it, in the default basis). Between 3 and 10 times, and for segments longer than the spacing, `linear`, the
    default, and the MPIE no longer warn: they are right there.
  - **`--hallen-basis pulse` and the solvers that use its matrix:** parallel wires under 0.1
    of a segment apart, and, new, wires that cross without meeting under 0.05 of a segment
    apart. There it can be off by tens of percent or more, and said nothing about crossings.
  - **A wire low over perfect ground** is warned about like the pair it forms with its image.
- **The default solver no longer answers wrongly for a thick wire in very short pieces**
  (FND-518, FND-509, #825). **Default results change**, and so do `--solver sinusoidal`'s.
  A small term added to the equations to keep them solvable (a Tikhonov term) is gone; they
  are now solved by elimination with pivoting, as the linear basis's already were.
  - *Where the change is large.* A dipole 1 m from a parasitic of 5 cm radius in 801 pieces
    read 14.73 − j58.48 Ω, exit 0 and no warning; it now reads 2.33 − j53.49. In 401 pieces
    2.424 − j54.350 becomes 2.379 − j54.302. A dipole of 5 cm radius itself in 801 pieces:
    116.42 + j8.73 becomes 78.23 + j10.21, and 181.88 − j9.52 becomes 78.15 + j10.18 under
    `sinusoidal`.
  - *Ordinary antennas.* On every example, corpus and gate deck in the repository the
    feedpoint impedance, or the largest received current, moves by at most 5.3e-6 of its size
    (the five-element Yagi, 8.345854 + j54.507004 to 8.345826 + j54.506715 Ω), and by at most
    2.4e-4 under `sinusoidal`. No verdict of the gate changes.
  - *Antennas far smaller than a wavelength* with a bend, junction, loop or radius step move
    more than 2e-5 when their total wire is below about 6e-4 wavelengths: at 1 kHz up to 0.2 %
    of the reactance and 0.6 % of a received current on 10 m of wire. The new values are the
    solution of the equations to 1e-9; the old ones were off.
  - *`sinusoidal` answers itself where it used to fall back.* With a load of 1e7 Ω or more in a
    dipole it gave up on its own solution, warned and printed the pulse basis's: 36.6855 −
    j391.8263 Ω is now 36.2828 − j392.8180. With 1e6 Ω it did not notice, and 36.827 −
    j400.402 is now 36.571 − j392.838. No deck in the repository is affected.
  - *New warning.* A near-singular system is announced for the default basis too, below the
    ratio the linear basis uses (1e-6), and for `sinusoidal` below 1e-10; no ordinary deck is
    known to reach either. The check for a solve that misses its own equations (`FND-302`)
    stays, but an elimination satisfies its equations whatever the answer is worth, so it no
    longer fires at its default threshold.
  - *A wire far too thin to compute with* (a radius near 1e-320) is still refused.
  - *Faster.* A dipole of 1001 segments takes 0.10 s for 0.17, of 2001 segments 0.39 s for
    0.85 (whole run, 32 threads, one run each). A calibration of `fnec calibrate` made before
    this is refused as out of date; without `--exec`, runs stay on the CPU until it is made
    again.

- **`--hallen-basis linear` no longer answers wrongly for a thick wire in very short pieces,
  and solves large antennas faster** (FND-518, FND-519, #824;
  experimental). A dipole 1 m from a parasitic of 5 cm radius read 2.39 − j52.95 Ω with the
  parasitic in 201 pieces and 11.02 − j56.16 with 801, exit 0 and no warning; it now settles,
  2.35 − j52.27 at 401 and 2.32 − j51.66 at 801. The cause was a small term added to the
  equations to keep them solvable. The linear basis is now solved by elimination with
  pivoting and no such term, factored once per frequency for all sources, network ports and
  wave directions. The default basis, `pulse`, had the same fault and is fixed separately
  (#825, above). **Linear results move slightly**: of the gate's 222 rows, 37 by more
  than 1e-6 Ω, 35 of these by less than 4e-5. Two move further, both a 10 mm thick λ/2 wire
  with 4.3 mm end pieces and both beyond the bound set for this change (1e-4 Ω + 1e-8 of
  abs(Z)): F3.E27.n31 by 4.93e-4 Ω and F3.T27.n31 by 4.69e-4. The term is why, measured on
  their own equations: with it the old values come back exactly, with its weight at zero the
  old method is 1.29e-7 and 1.16e-7 Ω from the new values. No verdict changes. The near-singular warning now covers separate
  wires too, no longer appears because of a large load (1e8 Ω on one segment set it off), and
  says that the numbers may be unreliable: it can also appear on a sound answer, as on the
  801 pieces above. Whole run with one source on 32 threads: separate wires of 1000, 2000 and 3000
  segments 0.27, 1.07 and 2.5 s (0.34, 1.7 and 6.2 before), a junction 0.51, 1.9 and 4.2 s
  (0.56, 2.2 and 5.9).

- **A finely curved wire is no longer solved as a straight one with a false
  field of its own** (FND-515, #818). **Default results change for a wire written
  as many cards that each turn by less than 0.0026° (4.47e-5 rad) against the one
  before**, a digitised or computed curve for example. Every deck and gate row in the
  repository keeps its result to the last bit. A straight wire of several cards beside
  a bend can move too, where rounded coordinates put its end more than 1e-4 of its
  radius off its first card's line: by 2e-5 Ω with 7 decimals on 1 mm wire. Such a curve was taken as one straight section however
  far it turned, and its own pieces then acted on it from beside its axis, with no
  warning. A λ/2 dipole of 100 cards at 4e-5 rad per join read 75.31 + j2.67 Ω and
  now reads 79.36 + j44.95 (written straight 79.37 + j44.91, nec2c 79.38 + j45.38);
  under `--hallen-basis linear` 75.39 + j3.12 is now 79.48 + j45.43, the straight
  wire's to 1e-4 Ω. A U whose middle arm is such a curve moves by 3.5 Ω in the
  default basis (61.69 + j186.36 to 60.65 + j182.99), and a T with a curved top by
  16.7 Ω (9.91 − j566.71 to 9.78 − j583.38, written straight 9.78 − j583.39). The
  default basis still reads such a curve up to about 1.3 Ω from the straight wire,
  the step it has at every bend (FND-512), and a turn too small to be a bend still
  costs up to 0.024 Ω on a curved arm between two bends (FND-514).

- **The 4-point Gauss–Legendre table had two wrong digits** (FND-507). The outer
  node read 0.861 136 311 594 953 (exact 0.861 136 311 594 052 6) and the inner
  weight 0.652 145 154 862 626 (exact 1/2 + √30/36 = 0.652 145 154 862 546), errors
  of 9e-13 and 8e-14 in the self term of the Hallén and Pocklington fills. Results
  move in the last digits only: no corpus value or Hallén gate pin moved (both at
  their 1e-6 Ω tolerances). The sinusoidal card-order test now compares to 1e-7
  of |Z| instead of printed digits, which the solve's rounding noise can flip
  (FND-509). A test now checks every Gauss–Legendre table in the
  solver by the monomials it must integrate exactly. The same digits are corrected
  in four study scripts under `studies/`; the GPU shader's f32 table was right.

- **A deck saved with a UTF-8 byte-order mark is refused naming the mark**
  (FND-502). It was refused as `unknown card 'CM'` (the mark is invisible in a
  terminal); the message now names the bytes EF BB BF and how to remove them, in
  every frontend and as 4nec2's kernel (`--deck-bytes`). The deck is still refused,
  as nec2c refuses it.

- **A deck that is not UTF-8 is refused naming the line and byte of its first
  bad byte, and how to convert it** (FND-498, #794). `fnec deck.nec`,
  `fnec converge` and `fnec match` said only "stream did not contain valid
  UTF-8"; they now share `nec_parser::read_deck` and say, e.g., `not UTF-8
  text: line 3, byte 5 (0xFC, file offset 16); a deck must be UTF-8. If it was
  saved in a Windows code page, convert it, e.g. iconv -f CP1252 -t UTF-8
  old.nec > new.nec`. A file that ends inside a UTF-8 character, and one that
  starts with a UTF-16 byte-order mark, are named as such. The GUI's six deck
  reads go through it too. The deck is still refused, exit 1; a file that cannot
  be read keeps the operating system's words, and 4nec2's kernel still reads
  the deck's bytes as they stand (FND-489).

- **A card written with no blank after its two-letter name (`CMtext`, `GW1 11
  …`, `FR0 1 …`) is read as NEC-2 reads it** (FND-500, #793) instead of refused
  as an unknown card. A longer word (`END`, `FREQ`) is still refused, and the
  message now says which card NEC would take it for.

- **`scripts/check-all.sh` keeps a failing step's full log** (FND-494, #791).
  Every step wrote one fixed file on the tmpfs, the gate printed its last 25
  lines, and the next step truncated it. Each gate run now has its own
  directory under `~/.cache/fnec/gate-logs/` (`FNEC_GATE_LOG_DIR` overrides),
  one log per step; a failing step's log is kept and the gate prints its full
  path and line count with the step's own exit status. A run with no failure
  leaves nothing behind; the last 10 failing runs are kept
  (`FNEC_GATE_LOGS_KEEP`). A log that cannot be written is reported as
  `LOG UNWRITABLE`, not as the step failing. The GPU re-run log moved into the
  run directory too. Self-test `scripts/test-gate-step-log.sh`.

- **`nec_accel`'s unit tests reach the FND-485 guard through the crate's own
  name too** (FND-499, #790). The self dev-dependency that turns the `wgpu`
  feature on linked a second copy of the crate into the unit-test binary, with
  its own GPU context; `extern crate self` now shadows it there.

- **A `nec_worker` unit test no longer replaces the process-wide panic hook**
  (FND-495, #789). Any sibling test that panicked meanwhile failed with no
  message, and a failure inside the test would have left the hook silenced for
  the rest of the binary. libtest's capture already hides the deliberate panic.

- **The findings-ledger checker's rule D sees a stacked branch rewrite its
  parent's rows** (FND-491, #788). `check-findings-ledger.py --base-ref NAME`
  also judges rule D against `merge-base HEAD origin/NAME`, so a row fixed on
  the PR's base branch keeps its PR numbers and is not deleted. Renumbering a
  stacked PR with a global replace had rewritten its parent's rows, and with
  `--pr` the replace turned the expected red green. Rule A, citation ancestry
  and `--pr` stay on main's base. CI passes `github.base_ref`; `check-all.sh`
  takes the open PR's base branch from `gh` (`scripts/ledger-base-ref.sh`,
  `LEDGER_BASE_REF` overrides), else main with the reason printed.

- **`the_shared_gpu_context_is_built_at_most_once` no longer fails at random**
  (FND-485, #785). Two sibling unit tests of the GPU re-run policy dropped the
  process-wide GPU context on their re-run, and libtest runs them in parallel
  with the counting test, which then built a second device. The re-run's reset
  is now a parameter: the unit tests count it, and one inner function wires the
  real drop for `gpu_attempt` and `gpu_attempt_with`. The calls that change the
  shared context panic in the crate's unit tests, a structural test holds each
  `tests/*.rs` file that touches it to one `#[test]`, and the assertion names
  the possible causes.

- **The Hallén corner term is resolved on long sections** (FND-487, FND-456,
  #783). Each row's corner integral was formed from scratch with a fixed
  number of points whatever its length: 1e-5 of the row maximum off at 3 λ,
  of order 1 at 10 λ, and a source end just outside the breakpoint radius
  fell inside one wide panel. The term is now two running integrals per
  section and source, read by every row and by the node rows, in pieces no
  longer than λ/16 or a twentieth of the section, graded toward the section's
  nodes and every nearby source end. A section with more than one radius
  keeps the per-row form. A 3 λ × 1500-segment bent wire solves in 3.7 s
  instead of 5.9 s.

- **`--ground-solver sommerfeld` no longer prints a negative resistance as
  corrected** (FND-481, #781). On a feed carrying a small fraction of the
  wire's peak current — a 1 λ wire fed at its centre, a λ/2 fed at its end —
  the correction turned the resistance negative and the `diag:` line said
  `sommerfeld-applied`: the 1 λ wire 0.012 λ over `GN 2` 13 / 0.005 read
  −1633 Ω at 2349 segments, against +989 Ω from fnec's MPIE. A correction that
  would make the positive `rcm` resistance zero or negative is now declined
  after the solve (`gsolver=sommerfeld-declined-nonphysical`, the row keeps
  the `rcm` impedance), with a warning giving the corrected value, the feed's
  share of the peak current, `--solver mpie` where the MPIE takes the deck and
  `fnec converge`. A run with a negative-resistance load is not guarded. The
  low-height warning named the correction for end-fed and `EX 4` decks it then
  declined: it now prices the correction on the run's own currents and names
  it only where it would apply. A sweep declines row by row and names the
  declined frequencies once; `fnec match` prices the `rcm` impedance (exit 0).
  `fnec converge` prints each mesh's low-height warning after that mesh is
  solved, naming the correction only where it applies at every frequency
  (it named it before the solve, from the geometry alone, for an end-fed
  λ/2 it then declined at 63 segments). Inside a study the decline names a
  larger `--factors` or `--solver mpie` rather than `fnec converge`. The
  decline prints a negative R and a negative X with the same ASCII `-`.
  A positive answer that is still wrong beside such a feed is not caught
  (FND-415, open).

- **The device far-field pattern runs as GPU jobs of bounded work** (FND-422,
  #780). `--exec gpu` computed an RP grid as one dispatch of every direction
  over every segment: one GPU job with no bound, and amdgpu resets the GPU under
  a job past its 2 s lockup timeout. The CLI's largest pattern (1e6 directions
  over 10 000 segments) is about 1e10 updates, under a second on an RX 9070 XT,
  so the risk was a slower GPU. The directions are now cut into jobs of the
  device Hallén solve's budget (1e8 updates), one submit each, waited for in
  turn; every RP card of the corpus is still one job, and the pattern is the
  same bits however it is cut. A direction no job wrote now declines the device
  pattern to the CPU instead of printing, and a pattern past the device's buffer
  limits is refused by name.

- **A radiation pattern integrates the radiated power once per frequency
  point** (FND-412, #778). The pattern's normalisation and the gain
  correction's efficiency are the same sphere integral, and each point computed
  it twice on the CPU, three times on the device route (the f64 spot check ran
  it again), in the CLI and both GUI pattern views. A 37-point lossy sweep with
  an `RP` card takes 548 ms where it took 1066 ms on one thread. The far field
  now uses one wavenumber, `2π/(C0/f)`, the pattern's: the radiation
  efficiency's moved by about one last bit where `2πf/C0` differed, so η's
  bits move; no printed digit changed on 77 decks (corpus, PAR-011 fixtures,
  five lossy `RP` decks).

- **The container builds never mount the checkout** (FND-451, FND-483,
  FND-484, #777). `build-windows-kernel.sh` failed under SELinux enforcing: a
  plain bind mount of the home directory can be neither read nor written by
  the container. `build-release-assets.sh` worked there only by mounting the
  checkout `ro,Z`, which relabelled every file in it. Both now copy the
  working tree (tracked and untracked files, with their own mtimes, so cargo's
  cache stays honest) into a scratch directory under their own output, mount
  that copy and their caches with `:Z`, and remove the copy on exit; a cache
  directory they did not make, or a symlink, is refused. The kernel build now
  takes the host-wide build lock, caches the cargo registry, and records the
  exported tree's digest in `BUILD-INFO`. An existing
  `~/.cache/fnec-release-build` from an earlier release is refused once:
  delete it. Self-test `scripts/test-container-build.sh` (stub podman) runs in
  `check-all.sh` and CI.
- **As 4nec2's kernel on Windows, fnec reads file names in the ANSI code
  page** (FND-438, #779). 4nec2 writes the two names on stdin in the active
  code page, so a deck named with a non-ASCII character (`ANTÄ.nec`) ran under
  4nec2's own kernel and was refused by fnec. fnec now decodes them with
  `MultiByteToWideChar`, refuses an undefined byte or a NUL by name, and keeps
  the report text it writes ASCII. Deck content was still read as UTF-8
  until FND-489 (below).
- **As 4nec2's kernel, fnec reads a deck's bytes as they stand** (FND-489,
  #787). A `CM` line written in 4nec2's code page (`f\xfcr` in CP 1252) was
  refused ("stream did not contain valid UTF-8"), where 4nec2's own kernel
  solved the deck. The kernel now runs fnec with `--deck-bytes`, its own
  argument: the deck is not decoded, each byte above 0x7F is carried through
  the solve and printed back into the `.out` as the same byte, so the comment
  reaches 4nec2 as the deck held it, cut at 76 bytes. Under Wine (CP 1252)
  three decks' comment lines are byte-identical to 4nec2 V5.9.3's
  `nec2dxs1K5.exe`. A deck outside the kernel is still read as UTF-8 and
  refused otherwise (a clearer refusal is FND-498).

  the report text it writes ASCII. Deck content is still read as UTF-8.

- **`pi-remote-benchmark.sh` refuses the `hybrid` scenario** (FND-480, #776).
  A remote run times one frequency point (FND-462), and hybrid's GPU lane opens
  only on a sweep, so every remote `hybrid` row timed the CPU pool under the
  name hybrid. It is refused before any sync, exit 1, naming the reason;
  hybrid is benchmarked locally, where `run_exec` says whether the lane opened.

- **The G5 gate (`pi-benchmark-compare.sh --gpu-vs-cpu-max-pct`) compares
  GPU and CPU over the same points** (FND-476, #774, in part). It averaged the
  `gpu` rows and the CPU baseline's whatever points each covered: an
  `--exec gpu` file whose other points fell back to the CPU was gated on its
  one surviving point, and a hybrid file on whatever points its GPU lane won.
  A (deck, solver) whose two sides cover different frequency points, or whose
  either side repeats its points unevenly, now fails (exit 2) with the point
  counts, the points on one side only and the possible causes. It cannot tell
  a hybrid file from separate runs: two hybrid runs with complementary lanes
  still pass (FND-478, open). G5 also refuses a history without an
  `elapsed_form` column, as `--max-delta-pct` does (FND-479, #774).
- **`pi-remote-benchmark.sh` no longer lets a sweep deck pass as its first
  point** (FND-462, #773). The row of a run took its mode, frequency and
  residuals from the first `diag:` line only, so a fallback at a later point
  was invisible to `--fail-on-mode-drift`. A run that solved more than one
  point is now a `fail` row with those fields blank, said once per deck,
  solver and scenario, its repeats skipped: the remote form takes
  single-frequency decks (the default decks are).
- **`pi-benchmark-history.sh append` takes the `bench_csv:`-prefixed file its
  help says it accepts** (FND-477, #773). It compared the raw first line with
  the local header before the prefix was stripped, so `fnec --bench-csv`'s
  stderr as captured was refused as an unsupported header.
- **`fnec converge --exec hybrid` says its points ran on the CPU** (FND-475,
  #772). A probe has no GPU lane, yet every `diag:` line read `exec=hybrid`;
  it now reads `exec=cpu`, and one `info:` line says hybrid runs on the CPU
  only there. The label is fixed where it is made (`exec_label` names the
  device, never the request), and the main command now says the same of a
  one-frequency deck under `--exec hybrid`, which was silent.
- **`pi-benchmark-history.sh trend` and `pi-benchmark-summary.sh` say when
  runs failed** (FND-473, #770). Trend dropped a snapshot whose runs all
  failed, so its latest columns named an older snapshot; it now keeps it
  (`latest_avg_ms` n/a), takes `first_avg_ms` from the earliest snapshot with
  an ok run, and adds `first_failed` and `latest_failed`. The summary lists a
  key whose runs all failed (`n/a`), adds `runs=N` and `failed=N` per key, and
  no longer lists a failed row as a sinusoidal fallback.

- **`pi-remote-benchmark.sh` appends to the history whatever the helper's
  mode, and refuses a run whose history append cannot happen** (FND-474,
  #769). With `FNEC_BENCH_HISTORY` set and `pi-benchmark-history.sh` not
  executable, it warned, skipped the append and exited as if it had appended.
  The helper now runs under `bash`, so the exec bit no longer matters; a
  missing helper is refused before the sync (exit 1); and an append that
  fails is exit 1 whatever the helper's own status (its 2 had read as "runs
  failed").

- **`pi-remote-benchmark.sh` gives no stdin to the commands that must not
  read it** (FND-471, #768). The remote body arrives on stdin (`bash -s`), so
  a `cargo build` that read it would have eaten the benchmark loop and
  returned no rows; the toolchain checks' `ssh` forwarded the caller's stdin,
  so a `while read host; do …; done < hosts` loop lost its list to the first
  host. The two `ssh` checks, the remote build and the remote fnec now read
  `/dev/null`.

- **`pi-remote-benchmark.sh` quotes the values it passes to the remote shell**
  (FND-470, #766). The decks, solvers, scenarios, run count and subdir were
  spliced into the remote command between plain single quotes, so a deck
  named `o'neil.nec` broke the command, and a list holding a quote and a
  command ran that command on the target. Each value is now one POSIX
  single-quoted word. The remote subdir, synced with `--delete`, must be a
  relative path of plain names with no `.` or `..` component, or the run is
  refused before the sync: a subdir of `.` pointed the sync at the remote
  home itself.

- **`pi-benchmark-compare.sh` averages per point on a side whose points hold
  unequal ok-row counts** (FND-469, #765). A point that failed in some runs
  kept fewer rows, so the per-row `avg_ms` and residual means shifted toward
  the other points with no change in any point's time; a plain report printed
  the skewed value. Such a side now reports the mean of its per-point means.
  A side with equal counts keeps the row mean, byte for byte. Base and
  candidate can still be averaged over different point sets (a point on one
  side only), which stays a warning in a plain report.

- **`pi-benchmark-compare.sh --fail-on-mode-drift` compares a key with no
  `freq_mhz` on one side at key level** (FND-468, #764). Its rows became two
  disjoint points, each reported `missing`, even when the modes agreed. The
  key's modes are now compared once (`freq_mhz=n/a`), as the FND-464 point
  check already did; a sweep whose points hold different modes is `mixed`
  there and cannot pass against such a side.

- **`pi-remote-benchmark.sh` says when runs failed, and exits 2** (FND-465,
  #763). It exited 0 when runs failed and its summary listed ok runs only, so
  a key whose every run failed was absent. The summary now gives `failed=N`
  per key (a key whose runs all failed with `n/a` averages), an `error:` line
  counts the failed runs, the CSV and history keep them as `status=fail`, and
  the run exits 2. Exit 1 now means refused or not completed only: an unknown
  scenario or an empty list is refused before the sync (an unknown scenario
  was the remote's own exit 2, losing the rows already run), and a failed
  sync, toolchain check or remote run is exit 1, not its own status.

- **`pi-remote-benchmark.sh` keeps each run's output in a directory of its
  own on the target** (FND-466, #762). Every run wrote to fixed
  `/tmp/fnec_out.txt` and `/tmp/fnec_err.txt`, so two runs against one host
  read each other's diag line, and another user's file there made every
  redirect fail, recording every run as failed with no diagnostic. The remote
  body now uses a `mktemp -d` directory, removed when it exits. Its first test
  runs the remote body for real through a stub `ssh`.

- **A `--bench` run writes a `fail` record for a point that did not solve**
  (FND-467, #761). A failed frequency point printed its error and wrote no
  `bench_csv:` / `bench_json:` record, so a benchmark compare could not count
  a local failure. It now writes one with `status=fail`, the time to the
  failure, the lane the point was given, the run's `pulse_rhs` and the point's
  frequency; `diag_mode` is empty and the residuals `n/a` (JSON: `""` and
  `null`). A `--hosts` failure reads `exec=ssh-unknown`, `pulse_rhs=unknown`.
  A run that fails before its points are solved still writes no record.

- **`pi-benchmark-compare.sh --max-delta-pct` fails rows one side lacks**
  (FND-464, #760). A key with `ok` rows on one side only was never checked, so
  a candidate missing a deck passed (reported as `-100.00%`), and a frequency
  point missing on one side, or lost in some runs, shifted the key's average
  unseen. Such a key, point or uneven side is now a violation under
  `--max-delta-pct` and a warning in a plain report; each side is checked
  against itself, so `--runs` may differ. Report format change: a side with no
  `ok` row reads `n/a` in `*_avg_ms`, `delta_ms` and `delta_pct`, not `0.000`
  / `-100.00%`.

- **`pi-benchmark-compare.sh` counts failed runs instead of dropping them**
  (FND-463, #759). A row whose status was not `ok` was skipped, so a candidate
  with two of three runs failed was gated on the survivor, and an all-failed
  candidate read as a 100 % speed-up that passed `--max-delta-pct`. Such a key
  is now named on stderr, as a warning in a plain report and as a violation
  (exit 2) under `--max-delta-pct`, `--fail-on-mode-drift` or the G5
  `--gpu-vs-cpu-max-pct` form, where a failed `cpu-single` baseline no longer
  falls back silently to the multi-thread `cpu` row. Report columns are
  unchanged.

- **`pulse_rhs` has one spelling** (FND-458, #758). The stderr diag line,
  which `pi-remote-benchmark.sh` reads for remote rows, formatted it with
  `Debug`, while the report and the `--bench` rows used the contract string:
  `Raw` / `Nec2` in both today, but nothing tied them, and no test named the
  bench rows' value. The diag line now prints the contract string, and a test
  holds every surface to it. Output is unchanged.

- **`pi-benchmark-compare.sh --fail-on-mode-drift` compares the solver mode per
  frequency point** (FND-457, #757). A key whose mode was "mixed" on both sides
  passed, whatever the mix, so a sweep with two of five points falling back
  passed against one with four. The mode is picked per point, so the gate now
  compares each point: one whose mode differs, is unknown, is mixed within the
  point, or is on one side only fails, and a sweep matches itself. A file
  without `freq_mhz` is one point per key.

- **The benchmark compare, summary and history trend keep targets apart, and
  the drift gate sees `pulse_rhs`** (FND-452, FND-453, #754). A file whose rows
  named two targets averaged both machines into one key, and
  `pi-benchmark-history.sh trend` did so for every history. Compare and summary
  now refuse such a file (exit 1, naming the targets) unless the new
  `--target NAME` selects one; trend reports each target on its own row, under a
  new `target` column. Base and candidate naming different targets are still
  compared, with a warning. `--fail-on-mode-drift` now also fails a key whose
  `pulse_rhs` differs between the files, or is unknown or mixed on either side,
  and refuses a file without the column; a file from `fnec --hosts`, whose rows
  say `unknown`, fails every key. The compare report gains `base_pulse_rhs` and
  `cand_pulse_rhs`.

- **`pi-benchmark-compare.sh` and `pi-benchmark-summary.sh` find their columns
  by name** (FND-450, #751). They read columns by position in the remote
  layout, so a file from `fnec --bench-csv` was compared under its `rel_res`
  value as the exec and with its residuals read from the wrong columns, and a
  `pi-benchmark-history.sh` file was not read at all. Both now project each
  file's header onto one layout through `bench_csv_io.py project`; a header
  without `deck`, `solver`, `status` or `elapsed_ms`, a name given twice, or
  another form's header inside the file is refused (exit 1). A missing
  residual column, or an empty residual cell, is reported `n/a`, where a
  12-column file's `diag_spread` and `sin_rel_res` were reported 0 and the
  summary's minima read an empty cell as 0. Compare warns when its two files
  are of different forms, since `elapsed_ms` is per point in one and per run
  in the other, and refuses `--max-delta-pct` between them.
  `--fail-on-mode-drift` refuses a file without `diag_mode` and now fails a
  key whose mode is unknown on either side, so a run that passed with empty
  modes can now exit 2. An empty base file no longer has the candidate's rows
  read as the base's.

- **`scripts/par011-wine-e2e.sh` no longer clicks at fixed screen positions**
  (FND-442, #750). It clicked 4nec2's menu where it sat on one host, so on
  another the deck loaded, nothing was generated, and the run said only "no
  output file". It now finds 4nec2's main window by title, opens the Generate
  dialog with F7 and clicks Generate relative to the dialog, waiting for each
  window instead of sleeping. A deck without output says why: no main window,
  no dialog, `nec2d.tmp` not written for the deck, or no `.out` within 60 s.
  The `.out` is found under either name 4nec2 uses, in any letter case, and
  read once from a copy. Before installing it refuses unless the six kernels
  are 4nec2 V5.9.3's originals (`E2E_TRUST_KERNELS=1` for another version,
  still refusing an fnec kernel); a restore that does not verify says
  `KERNEL RESTORE FAILED` and exits 4. Wine now runs in the install's own
  prefix (`~/.wine-4nec2` when present).

- **The Pi benchmark scripts read and write CSV quote-aware** (FND-443, #749).
  `pi-benchmark-history.sh`, `-compare.sh`, `-summary.sh` and
  `pi-remote-benchmark.sh` split CSV on every comma and wrote it unquoted, so a
  deck, ssh target or path holding a comma or quote shifted every later column
  (an appended legacy row put `pulse_rhs` under `rel_res` and dropped
  `sin_rel_res`, exit 0). They now read through one converter,
  `scripts/bench_csv_io.py` (python3 `csv`), and write through it, so their
  CSV reports quote such a field too. Behaviour changes:
  - the scripts need `python3`;
  - a file with a record whose field count differs from its header's is
    refused whole, exit 1, where it was misread; so is one with a field holding
    a tab or line break. `pi-benchmark-compare.sh` keeps exit 2 and 3 for its
    verdicts;
  - a refused `append` leaves the history untouched;
  - a header repeated mid-file, as concatenated `--bench-csv` runs give, is
    skipped instead of read as a row;
  - `pi-remote-benchmark.sh` keeps a failed run's empty diagnostic fields in
    place: its tab-separated read collapsed them and shifted `exec_mode` left. If
    the remote rows cannot be written it keeps them beside the CSV as
    `<out>.raw.tsv`;
  - report rows are sorted bytewise (`LC_ALL=C`).

- **A worker's stderr, and ssh's, is shown labelled and bounded, not passed
  through** (FND-448, #748). It was inherited, so the remote side could write any
  line of its own on the controller's stderr (a forged `diag:` line, a terminal
  escape), unlabelled and without limit. Each line now reads
  `warning: worker '<label>' stderr: …`, cut to 512 bytes and made one line; 64
  lines per worker are shown, then one `further lines not shown`, and the rest is
  drained so the worker never blocks. The controller waits up to 0.5 s for a
  worker's stderr when its stdout closes and when the worker is shut down or
  killed, so the worker's own explanation comes before the pool's line about it.

- **Text from a worker or `hosts.toml` can no longer start a line of its own on
  stderr** (FND-444, #747). A line break in a worker's error message, warning,
  `exec_used` or `mesh`, or in a host name, reached the controller's stderr as it
  was, where it could forge a `diag:` or `bench_json:` line. Each worker answer is
  now made one line where it is decoded: line breaks, U+2028/U+2029 and the bidi
  controls are shown as escapes (`\n`, `\u{2028}`). `hosts.toml` refuses such a
  character in `hostname`, `ssh_user` or `binary_path`, and its parse error no
  longer echoes one. A worker's own stderr still reaches the terminal as it is
  written (FND-448).
- **A worker that cannot write its answers says so and exits 1** (FND-447,
  #746). The worker discarded every write and flush error on stdout, so with its
  answers going nowhere it read and solved task after task. It now stops at the
  first failed write and prints `error: fnec worker: writing an answer failed (…);
  the worker stops here`. A Rust stdout swallows EBADF, so a worker whose stdout
  was closed outright still sees no error.

- **A worker whose task stream cannot be read says so and exits 1** (FND-446,
  #745). `fnec worker --stdio` took a read error on stdin for the end of it,
  exited 0 and said nothing. It now prints `error: fnec worker: reading the task
  stream failed (…); the worker stops here` and exits 1.
  `nec_worker::run_worker_stdio` returns `Result<(), nec_worker::WorkerStreamError>`
  (`Read` or `Write`, FND-447) to carry it.

- **The SSH capability probe says why it fell back** (FND-445, #745). A probe
  whose ssh failed read as a 4-thread host with no GPU, silently, and ssh's exit
  status was never read. `probe_capability` now reads the status first and prints
  one `warning: worker '…': …; assuming …` line per fallback, quoting what came
  back. It reaches library callers of `connect_all` only; the CLI does not probe.

- **The calibration offer does not take an answer it could not read for a "no"
  it remembers** (FND-440, #744). The `[y/N]` prompt read
  `read_line(..).is_ok() && "y"`, so end of input (Ctrl-D), a read error or an
  answer that is not UTF-8 went down the decline path and was recorded as "not
  asking again on this host". Such an answer is now no answer: fnec says so,
  remembers nothing, and asks again on the next run. An empty line is still "no",
  the prompt's default.

- **A worker line that is not UTF-8 is refused or skipped, not decoded lossily
  or read as the worker closing** (FND-439, FND-441, #743). The worker decoded its
  task line lossily, so a byte that is not UTF-8 inside the task id came back as
  U+FFFD; the controller filed the answer as a stray, waited out the task's
  deadline and evicted a healthy worker. It now answers such a line with a
  `parse_error` under `"unknown"` (`transport: the task line is not UTF-8 text
  (byte \xff at offset N), so no deck was read`) and reads on. On the controller's
  side a worker stdout line that is not UTF-8 ended the pipe's reader, so a
  remote login banner in Latin-1 read as a closed worker (over SSH, a reconnect
  and resend that met the same banner). It is now a stray line, skipped and
  warned about with its bytes shown as `\xNN`, cut to 120 bytes; a corrupt answer
  line costs the task's deadline, as any garbled answer does.


- **A `bench_csv:` record quotes its text fields, so a comma or a quote in the
  deck path or `$HOSTNAME` no longer shifts its columns** (FND-432, #741). Each of
  `target`, `deck`, `solver`, `diag_mode`, `pulse_rhs` and `exec` is quoted as
  RFC 4180 quotes a field (wrapped in `"`, each `"` doubled, when it holds a comma
  or a quote); read the rows with a CSV reader. A record whose field holds a line
  break is not written, since the record is one stderr line: a warning names the
  field, its value quoted, once per run, and `--bench-format json` carries it. The
  in-repo `scripts/pi-benchmark-history.sh` read it quote-aware only from
  FND-443 (#749).
- **fnec as 4nec2's kernel names a file name it cannot read, instead of saying
  there was none** (FND-435, #740). A line of `nec2d.tmp` that is not UTF-8 text,
  as 4nec2 on Windows writes a deck name with a character outside ASCII, was
  reported as "STDIN NAMED NO INPUT FILE", and an unreadable stdin as "did not
  name an input and an output file". The input name's defect is now the failure
  4nec2 shows (`FNEC: THE INPUT FILE NAME ON STDIN IS NOT UTF-8 TEXT:
  ..\out\ANT\xc4.inp; USE AN ASCII FILE NAME`); an output name's is on stderr,
  with nothing written, since no name can be trusted to be the one 4nec2 reads.
  4nec2 shows no stderr, and both lines carry the deck's name, so for such a deck
  4nec2 still shows no fnec message; reading the ANSI code page as the old kernel
  does is FND-438. Each line is read to at most 4096 bytes.

- **An environment override set to bytes that are not valid Unicode is refused
  or warned about, not silently ignored** (FND-436, #739). `std::env::var`
  reports such a value as an error, and every override reader took any error for
  "unset", so `FNEC_HALLEN_REL_RESIDUAL_CAVEAT`, `FNEC_SIN_FALLBACK_REL_MAX`,
  `FNEC_DEVICE_REL_RESIDUAL_MAX`, `FNEC_DEVICE_PATTERN_MAX_DB` and
  `FNEC_SWEEP_MEMORY_BUDGET_MB` ran on their defaults with nothing said while a
  malformed text value was refused. All five now read through one function,
  `nec_solver::validate::env_override`, and treat such a value as malformed:
  `invalid NAME="1e\xFF-3" (not valid Unicode)`, refused where a malformed
  value is refused (exit 2 on a solve, 1 under `converge`, an error from the
  worker, the GUI and `fnec_py`) and warned about where it is warned about (the
  sweep budget, which is then budgeted as if it were unset, FND-437). A
  new gate, `scripts/check-env-var.py`, refuses an environment read that loses
  such a value, with an allow-list of the reads where unset is the right reading.

- **The GUI refuses a dialog-picked path that is not valid Unicode instead of
  writing to, or reading, another file** (FND-434, #738). The three file dialogs
  turned the picked path into text with `to_string_lossy()`, so a byte that is
  not UTF-8 became U+FFFD: Browse… then failed "cannot read" on a name never
  chosen, and Save as… to such a file name wrote the deck to a different file
  from the one confirmed in the dialog and bound the document to it. Browse…
  now shows the refusal under the path rows and leaves the paths as they were;
  Save as… reports it as a failed save and writes nothing. Through the XDG
  portal; where rfd falls back to zenity, such a pick still comes back as a
  silent cancel (rfd reads zenity's answer as UTF-8).

- **An argument that is not valid Unicode is a usage error, not a panic**
  (FND-433, #737). `fnec` read its arguments with `std::env::args()`, which
  panics on one, so a deck named with a byte that is not UTF-8 ended in a Rust
  panic and exit 101 before anything ran. It now exits 2 with `error: argument N
  is not valid Unicode: "<name>"`, before any route, the 4nec2 kernel's included.
  The program's own name is never refused, and the 4nec2 profile is read from the
  raw name: a kernel name holding such a byte is not taken for the kernel.

- **A `bench_json:` record escapes the strings it writes, so a deck path holding
  a tab or a line feed no longer breaks it** (FND-431, #736). The record escaped
  `\` and `"` only, and its `deck` is the user's path, `target` is `$HOSTNAME`,
  and on a `--hosts` record `exec` carries the worker's own word: a tab wrote a
  line no strict JSON parser reads, and a line feed split the record in two, the
  second line written by the file name and able to start `bench_json:` itself.
  Every string the CLI writes into hand-written JSON now goes through one writer
  (`json_str`, serde_json's escaper) beside the float writer of FND-429; the
  record's `caveat` and `input_impedance.normalized_to`, `converge`'s strings
  (fnec's own words, unchanged in bytes), the worker's two hand-written error
  lines and the `gpu_crossover` example's adapter names (written with Rust
  `Debug`, which is not JSON) go through it or through serde. A new gate,
  `scripts/check-json-string-interpolation.py`, refuses a value interpolated into
  a JSON string by hand.

- **A feedpoint impedance that is not a finite number is refused on every
  frontend, and the JSON writers write no `NaN`** (FND-429, #734). The shared
  division `feedpoint_impedance` refused a non-finite current but not a
  non-finite quotient, and divided by `|I|²` unchecked, so a current above about
  1.3e154 A gave exactly `Z = 0`. It now refuses both, in the distributed
  worker's FND-117 sentence; the worker reports it as `singular_matrix`, as
  FND-117 did, rather than `unsupported_config`, and a non-finite current now
  takes that code too. The CLI asks the same of the impedance after the
  Sommerfeld correction. The main command's JSON wrote a float with `Display`,
  which prints `NaN` and `inf`; every hand-written JSON float now goes through
  one writer (`null` when not finite, as `converge` and `match` already did),
  and `z_abs` is computed by `hypot`, finite above 1e154 Ω. The `bench_json:`
  line writes a non-finite frequency or residual as `null`.

- **The GUI's single-frequency views say which point of a several-point `FR` card
  they solved** (FND-428, #735). The Solve, Currents and Pattern tabs and the 3-D
  views solve the first point and said nothing about the rest; only the Solve
  tab's status line named the frequency. The Deck caveats strip now says which
  point was solved, of how many, and how to solve the others (the Sweep tab's
  typed range, or `fnec` on the deck); every status line names the frequency; the
  3-D views refresh the strip; and the CLI's "only the first 100000 are solved"
  sentence, false of these views, is not shown there.

- **`--ground-solver sommerfeld` over an absurdly conductive ground refuses
  instead of printing `NaN` as the impedance** (FND-416, #732). Past the range of
  f64 (σ above about 4e149 S/m on a 5 m wire, depending on its height) the
  surface-wave correction overflowed and the main command printed `NaN NaN` with
  exit 0 under "Z includes the surface-wave correction"; an `FR` sweep and
  `fnec converge` did the same, and `fnec match` failed naming the wrong cause.
  Every route now exits 1 and suggests `GN 1`, the perfect ground such a value
  describes.

- **A large deck solved with `--exec gpu` no longer resets an AMD GPU** (FND-420,
  #726). The device Hallén solve was one GPU job; past about 4000 segments it
  ran longer than amdgpu's 2 s lockup timeout, the driver reset the GPU, and fnec
  fell back to the CPU reporting an f32 solve that "did not converge". The solve
  now runs as jobs of bounded work (a 4201-segment deck: 305 jobs of at most
  about 21 ms on an RX 9070 XT), with the same answer to the bit. A job that does
  not finish is reported as "the device did not finish the solve" and treated as
  a device fault, not as a numerical failure.
- **The gate requires the GPU tests on an AMD host too** (FND-419, #725).
  `scripts/check-all.sh` asked `nvidia-smi` alone, so on an AMD host a GPU test
  that missed the adapter skipped and the gate passed. `scripts/gpu-host.sh` now
  decides from `nvidia-smi` or the DRM card's driver (`amdgpu`, `nvidia`), the
  gate prints which rule decided, and where a step failed or a test re-ran it
  prints the kernel's GPU-fault lines since it started.
- **`--output-format nec2d` can be solved on the GPU: the device solves the point
  and the CPU computes its pattern** (FND-357, #716). An explicit `--exec gpu`
  NEC-2D run was refused, and the automatic pick and hybrid's lane kept NEC-2D on
  the CPU (FND-334), because the device's far-field kernel keeps gains only and the
  report prints the field components. A point the report needs field components
  from now takes the CPU pattern whatever solved it (`diag: … solve_exec=gpu
  rp_exec=cpu`, and an `info:` line says why), so all three are lifted. A report any
  point of which the device solved carries `SOLVED ON THE GPU IN SINGLE PRECISION:
  THE LAST DIGITS PRINTED ARE NOT SIGNIFICANT` before `RUN TIME`. Measured against
  the CPU report (RX 9070 XT, 2026-12-06): the impedance within 3e-5 relative at
  2401 segments, the currents within 1e-4 of the largest, a null field about 5e-7
  of the largest. Since FND-404 the CPU beats the device on this host up to about
  2000 segments without a pattern, so the gain is for large decks and hosts with
  few cores; `fnec calibrate` decides. The 4nec2 kernel keeps `--exec cpu`.

- **The below-0.01 λ caveat of `--ground-solver sommerfeld` names only the
  measurement that reproduces, and the docs say where nec2c's `GN 2` is not a
  reference** (FND-367, #723). The caveat said "R 5–20 % low (measured against nec2c on a
  λ/2 dipole and a 1.5 λ wire)"; the λ/2 dipole reproduces (6–23 %), the 1.5 λ wire
  cannot have been measured against nec2c, whose `GN 2` breaks — by hundreds of
  ohms, a negative input resistance included — once two points of a deck are about
  a wavelength apart below 0.25 λ. It now reads "R 6–23 % low … on a λ/2 dipole
  (measured against nec2c), and further off on a longer wire". The rule, measured
  with two dipoles and no second reference, is in
  `docs/corpus-validation-strategy.md`, with a reproduction script
  (`scripts/nec2c-gn2-separation-limit.py`); the cause inside nec2c is not
  attributed. "Within ~3 %" is scoped to the λ/2 dipole wherever it was quoted:
  on a 1.5 λ wire the correction is 13 % / 6 % / 4 % from the MPIE at 0.012 /
  0.02 / 0.03 λ (FND-415, open). Also filed: FND-416 (`--ground-solver sommerfeld`
  at an absurd σ prints NaN with exit 0).
- **A wire with a vertical part over a highly conductive `GN 2` reads the perfect
  ground's impedance in the limit, on both the MPIE and `--ground-solver sommerfeld`**
  (FND-366, #722). The remainder integrals both paths share sampled the turn of the
  TM reflection coefficient at grazing incidence, 1/√abs(εc) wide, with a uniform
  step; once the step was wider, each branch's end sample stood for a whole half
  step and left a floor that no σ removed: a 5 m vertical wire at 29.9 MHz read
  −0.236 − j0.396 Ω from `GN 1` at σ = 1e7 S/m, and the transition at σ = 1e2 … 1e4
  was off by up to 0.4 Ω. Both branches are now graded toward grazing incidence
  (−0.0002 − j0.0003 Ω at σ = 1e7; within 0.001 Ω of a 16× reference through the
  transition). Real grounds move by under 0.4 % of R (sea water at 137 kHz – 1.8
  MHz) and soil by ≤ 0.0003 Ω. `reflected_e_projected_fast` takes the same rule, and
  its doc no longer claims machine precision.
- **A calibration's "never beat the CPU, up to N" names that kind's own largest
  size** (FND-411, #711). `fnec calibrate` stores one `measured_up_to`, the smaller of
  the single point's and the sweep's last size, and the pick's reason, the
  `--exec gpu` warning and `fnec calibrate`'s own summary quoted it for either
  kind: a sweep measured to 1000 segments beside a single point stopped at 700 was
  said to have lost "up to 700". Each kind's limit is now read from its own
  samples, which every calibration file already holds; a file without samples of
  a kind keeps the stored number, still true as a lower bound. No schema change,
  no recalibration needed. The summary now asks the pick's rule instead of
  carrying its own copy of it.
- **`fnec converge` and `fnec sweep --resonance` print the deck's `FR` warnings,
  and the GUI's sweep strip stops naming a card its range replaced** (FND-390,
  FND-418, #708). A deck with two `FR` cards was told its first card is superseded by
  the main command and by nothing else on the CLI: `converge` solved the last card
  in silence on every solver, and a 100 001-point `FR` was studied at 100 000
  frequencies without the main command's "only the first 100000 are solved".
  The `FR` warnings are now part of the one list of what holds whatever the
  solver, printed by every route; `converge` prints them once per mesh
  (`mesh 3x: warning: …`), `sweep --resonance` once. The list leaves them out
  for a run whose frequencies replace the deck's `FR`, the CLI's `--sweep-config`
  as before and now the GUI's sweep too. The main command prints the warning
  after the deck's refusals instead of before them, so a refused deck prints its
  error alone, as the GUI and `fnec_py` do.
- **Hallén converges across a radius step: its kernel reads the observer segment's
  radius** (FND-362, #720). The mutual element and the corner term took the source
  segment's radius, so on a conductor whose radius changes the series diverged once
  segments were shorter than about 10 radii of the thicker wire, silently (exit 0, no
  caveat; `fnec converge` printed `CLASS diverging`): a 5 m element with 3 mm arms on a
  6 mm centre read X −2.8 Ω at 21 centre segments and +9.8 Ω at 201, where the MPIE
  settles near −1 Ω. With the observer's radius the series settles within 0.04 Ω of the
  MPIE's extrapolated value. Hallén answers on conductors whose radius changes move: by
  under 0.5 Ω where segments are over 10 radii long, by up to several ohms on finer
  meshes (toward the MPIE); a bend between unequal radii moves in R (1.6 Ω at the
  2-radii floor). Decks of one radius are unchanged bit for bit. The GPU fill follows
  the same rule and a new CPU/GPU parity test holds it on unequal radii.
- **The MPIE's answer no longer depends on the order a deck's cards are written**
  (FND-369, #706). Between two near segments of unequal length the near-pair
  integral treated the observer and the source leg differently, and the fill keeps
  one triangle of the matrix, so the impedance followed the order of the segments:
  an L of 7 + 11 segments read 138.396 + j14.036 ohm written one way and
  138.471 + j14.343 written the other (0.32 ohm), a `GC` taper and its mirror image
  0.016 ohm apart. A near pair is now integrated both ways round and averaged; far
  pairs, and meshes of equal segments, are unchanged to the printed digit. Values on
  decks with unequal neighbouring segments move by up to a few tenths of an ohm
  (0.16 ohm on the L, toward the value a finer quadrature converges on).
- **The card matrix says what nec2c does with a field that is not a number**
  (FND-376, #719). fnec refuses such a field on every card, on purpose; nec2c
  1.3.1 does not read it as 0, as this changelog and the findings ledger said: it
  skips a token that starts with a letter and reads the next number in its place,
  so later fields move left (`EX 0 1 11 x 2 3` is `EX 0 1 11 2 3.0` to it). A
  trailing comment or unit after a card (`FR … 29.9 0 MHz`) therefore solves in
  nec2c and is refused by fnec. Documentation and a pinning test only.
- **Every geometry card's nine fields are read and checked, as nec2c reads them**
  (FND-370, #717). A position a card does not use was never read, so `GS 0.5 0 1`,
  `GC 0 0.5 1 .001 .001`, `GE 0 0.5`, `GR 0 1 0 0.5x` or `GX 0 0 1x` solved to the
  plain dipole where nec2c 1.3.1 stops on the `.` or the `x` (exit 255). Now `I1`
  and `I2` must be whole numbers and `F1`–`F7` numbers on every geometry card, the
  ones fnec ignores too, and a field that is not refuses the deck by card, field and
  line, as FND-345 did for program cards; the tenth field on is still unread, as
  nec2c leaves it. **Trailing text inside a geometry card's nine fields is now
  refused** (`GE 0 end of geometry`, `GS 0 0 1 scale`), where nec2c and fnec both
  accepted it: one rule for every card — move the text to a `CM` line. A non-zero
  `GE` I2, which NEC-2 does not define and nec2c 1.3.1 crashes on, is ignored with a
  warning.
- **An `NE`/`NH` card with a count of 0, or a coordinate type other than 0 or 1, is
  refused** (FND-373, #721). nec2c 1.3.1 prints the near-field table's header and
  no rows for a 0 in `I2`, `I3` or `I4`; fnec read it as 1 — `RP`'s rule, which is
  nec2c's for `RP` only — and printed one point (`NE 0 0 1 1 …`), or NX·NZ points
  with NY = 0. The card is now refused by card, field and line, as a `GW` segment
  count of 0 is, and the grid itself gives no points for 0. nec2c reads any
  non-zero `I1` as spherical (`NE 2` and `NE 7` print the `NE 1` table); NEC-2
  defines 0 and 1, so another value is refused, as `GE`'s and `GN`'s were (FND-241).
- **A finite `GN` with a negative relative permittivity is refused** (FND-375, #718).
  `GN 0 0 0 0 -13 0.005` was solved as ε_r = 0 without a word — the permittivity's
  division guard clamped it — so a 5 m vertical dipole 5 m up read
  79.486665 + j38.155650, digit-identical to the ε_r = 0 card. nec2c 1.3.1 is no
  reference: it gives 80.594 + j40.668 over `GN 0`, and NaN at exit 0 over `GN 2`.
  The deck is now refused by card, field 5 and line. `ε_r = 0` with σ given (a
  pure-conductivity medium), a negative σ (NEC's other form of the loss) and `GN 1`'s
  ignored F1 are unchanged.
- **A `GM` whose ITS names a tag above every wire now says that no wire is defined
  before it** (FND-374, rejected as a defect, #714). The deck is still refused, on
  purpose: nec2c 1.3.1 ignores such a card and solves the wires after it unmoved,
  even a wire carrying the named tag, which would be an answer for a different
  antenna. The message read "no segment has tag 5, so there is nothing to move from
  there"; it now says the card moves only the wires above it, and what nec2c does
  instead. A `GM` with ITS = 0 before any wire names nothing and stays a no-op
  (FND-340).
- **An explicit `--exec gpu` sweep is warned by the sweep's crossover, as the
  automatic pick judges it, and the `--exec` sentences count the segments a deck
  solves** (FND-401, FND-402, #705). The small-deck warning always quoted the
  single-point crossover and skipped the pick's thread-count and host checks: on a
  host calibrated at 500 segments for one point and 1000 for a sweep, a 700-segment
  `--exec gpu` sweep was told nothing, and a calibration from another GPU was
  quoted as this host's. One rule now serves both, and the warning speaks only from
  a calibration the pick would use. The sentences say "a deck that solves 55
  segments" where they said "a 55-segment deck" of a deck written with 51 (two
  more segments per free wire end), and `fnec calibrate` records the solved count
  its dipoles are compared by, not the `GW` card's (4 fewer).
- **The sweep-calibration `info:` line no longer prints a run of spaces** (FND-400,
  #704): "this run has              32 — run `fnec calibrate` again" is now "this
  run has 32 — …". The message literal was broken over a line without its `\`
  continuation; the unit test now pins the whole sentence.
- **The 4nec2 kernel's docs say what it does: always `--exec cpu`, and slower than a
  NEC-2 kernel on a large deck** (FND-348, FND-404, #702). `docs/par011-dropin-contract.md`
  marked P3 "in place … defaulting to `--exec cpu` unless the host has been
  calibrated", which the code never implemented; `docs/4nec2-drop-in.md` said "CPU
  only" with no cost. Both now say the kernel always runs `--exec cpu`, that a
  calibrated default needs FND-357 (a device solve with a CPU pattern) and the
  drop-in profile joining the automatic pick (since #675 the NEC-2D bar and the
  profile both keep the device out, so dropping the flag would change nothing), and
  what it costs on a 1201-segment dipole (2.90 s against nec2c's 0.58 s and 0.50 s
  for the device; nec2c is a stand-in, the only 4nec2 measurement is the audit's
  2.270 s against 12.893 s). The kernel's arguments are one constant, `KERNEL_ARGS`,
  and a unit test reads both docs and fails if the constant or either doc changes
  alone. No behaviour changes. Files FND-404: the CPU route uses one core and is
  about 5× nec2c's serial time at 1201 segments (two facts, the stage unmeasured).
  Since FND-404 (above) the kernel is faster than nec2c on that deck from four
  threads on (0.29 s against 0.60 s) and slower on one (0.90 s); the docs say so.

- **`--hosts` says which of a deck's `RP`/`NE`/`NH` cards it does not compute**
  (FND-360, FND-403, #700). A distributed run of a deck with an `RP` card returned
  the feedpoint impedances, exit 0, and dropped the pattern without a word: a
  3-frequency, 21-segment dipole with `RP 0 37 73 …` printed 24 lines and no
  `RADIATION_PATTERN` section where the same deck run locally printed three, and
  nothing on stderr mentioned the card. The run now warns once, before any host is
  dialled, in the words every feedpoints-only run uses (`warning: --hosts returns
  feedpoint impedances only; not computed: the deck's RP card (2701 points × 3
  frequencies). Run without --hosts for them`; `NE` and `NH` named the same way, JSON
  too). A warning, not a refusal: the impedances returned are complete and correct,
  where FND-304's dropped feedpoints were an answer of the same kind lost.
  `docs/cli-guide.md` and `docs/worker-deployment.md` now say what a distributed
  report contains (a `FEEDPOINTS` block per frequency and `SWEEP_POINTS`; no `SOURCES`
  or `CURRENTS`, 24 lines against 129 for the same plain deck, FND-403). Stderr only.

- **`--output-format json` and the probes build only what they print** (FND-359,
  #697). A JSON run built the pattern and near-field tables of every frequency and
  printed none of them: a four-frequency sweep of a 1e6-point `RP` card held 744 MB
  for 1 130 bytes of output, and a `NE 100 100 100` card cost 0.8 s and 98 MB per
  point. `sweep --resonance` paid it at every bisection step (17.5 s and 121 MB for
  an `NE 100 100 100` template against 0.00 s without the card, the same stdout);
  `fnec match` runs a JSON child and paid it too. They are no longer built. The
  `diag:` line reads `rp_exec=skipped` / `nf_exec=skipped` for a card the deck has
  (`none` keeps meaning the deck has none; documented in the diag table), a JSON run
  says once on stderr which cards it did not compute (`info: this run prints
  feedpoint impedances only; not computed: the deck's RP card (2701 points × 4
  frequencies). The text report carries them`, worded by the cards and not by a flag,
  so `fnec match` does not name one the user never typed), and the sweep's memory
  budget no longer counts the grid of a format that builds none, so a JSON sweep of
  an `RP` deck is not throttled for tables nobody prints. **Stderr and the `diag:`
  line change; the JSON document and the text and NEC-2D reports do not.** The
  plane-wave receive sweep is still computed (it is fallible, so skipping it would
  change an exit status), and the grid cap of #677 still refuses an over-cap deck in
  JSON. `docs/json-output-schema.md` documents it. Follow-up: `--hosts` drops the
  same cards without a word (FND-360).

- **A point on the device names the request that put it there, and `--exec hybrid` no
  longer prints a sentence about `--exec gpu`** (FND-358, #682). The small-deck
  warning keyed on the point's mode, and a hybrid lane point is solved in `Gpu` mode,
  so a user who typed `--exec hybrid` read "`--exec gpu` on a 55-segment deck: … slower
  than the CPU below 550 segments" (5 of 5 runs of a 12-point sweep; a 2-point sweep is
  a race the CPU workers usually win). Hybrid's lane is additive, so the warning is
  silent there, and silent under the automatic pick, which judges a sweep against its own
  crossover. The pattern-fallback line and the device-residual decline (also the
  worker's) had the same defect and now read `--exec hybrid (GPU lane)` or `exec auto`
  where that is the request; an explicit `--exec gpu` reads as before. Stderr only; no
  result changes. Files FND-400, FND-401, FND-402.

- **The GUI shows every feedpoint of a multi-source deck, names each by tag and
  segment, and its sweep decides the negative-resistance caveat on net power**
  (FND-336, FND-381, #703). `feedpoint_impedance` priced the first `EX` card and
  carried one `z`; the Solve panel showed it unnamed and a sweep point held
  `freq`, `Re Z` and `Im Z` and nothing else. Two 10 m dipoles 2.5 m apart at
  14.2 MHz driven in quadrature (nec2c 1.3.1: 30.707 − j24.471 and −24.104 − j56.066 Ω,
  6.7226e-3 W) showed 31.530 − j26.134 and no sign of the second; with the cards the
  other way round the one number was a bare negative resistance. Solve now lists
  every feed ("Feed 2 (tag 2 segment 11): Z = −25.628 − j59.769 Ω"), the net input
  power and the count; the sweep's chart, table and cursor follow the first feed and
  the status line says so ("plotting feed tag 1 segment 11 (1 of 2 feedpoints)"),
  while every point carries all of them. FND-381: #676 made the sweep return no
  negative-resistance aggregate for any deck with several sources, which is the
  rejected "suppress on two or more sources" option alive in one path — the
  corpus U that solves to a wrong −2.117 − j444.861 Ω (nec2c +2.354 − j461.67 Ω)
  beside a 1 µV dipole 500 m away earned the CLI's "3 of 3 sweep points report
  negative feedpoint resistance" and the GUI's single solve's net-power line, and
  the GUI sweep said nothing. Every point is judged on its feeds now (the lowest
  port's resistance only when the ports together deliver negative power), so a
  phased array's absorbing port still earns nothing. The single-solve warning is
  handed every port, so it names the negative one when it is not the first.
  **Behaviour change:** a deck whose second source carries no current
  (a feed with no current) is now refused by name, as the CLI refuses it; the GUI
  solved it and showed feed 1.

- **The GUI's deck-caveat strip is asked of the frequencies the run solves: a sweep
  of a deck whose own `FR` is unusable shows the deck's caveats** (FND-344, #701).
  The strip asked `diagnose`, which reads the deck's `FR`, while `SweepJob::prepare`
  asks the swept range: an end-fed wire with `FR 0 1 0 0 -14.2` swept 10-12 MHz
  solved three points and showed an empty strip, where `fnec --sweep-config` prints
  the free-end-feed caveat (FND-294) at each. The trigger was wider than the row
  said: any refusal that reads the frequency (a `TL` exactly half a wave long at the
  deck's `FR` only) refused the strip for a sweep that runs, and the
  frequency-dependent notes (joined gaps at a bend, load and network notes) were
  read at the deck's `FR`. New `validate::diagnose_at` takes the run's frequencies
  (the sweep's range; the lowest usable one stands for the frequency-dependent
  caveats and the load/network notes) and `SweepJob::deck_warnings` is its answer,
  sent by the sweep stream before the first point; after a sweep the strip's heading
  names the swept range. **Behaviour change:** the sweep panel no longer carries a
  low-ground line of its own (`SweepJob::geometry_caveats` is gone); the strip
  carries it, so the same line is never said twice. On the MPIE a sweep the solver
  refuses (an end-fed feed, a `TL`) now leaves the strip empty, as `prepare`
  refuses it.

- **A deck with an `EX 5` card now says it is solved as `EX 0`, and the docs stop
  calling the difference from nec2c "about 6 %"** (FND-339, #699). fnec solves `EX 5`
  through the applied-field source and gives `EX 0`'s impedance; the unflagged number
  differs from nec2c's `EX 5`, and nec2c's own `EX 5` differs from its `EX 0` by an
  amount that depends on the mesh and does not converge: half-wave dipole, 1 mm,
  29.9 MHz, R +7.7 % and X +6.0 % at 21 segments, +8.7 / +7.8 at 51, +10.5 / +10.0
  at 101, +13.8 / +13.4 at 201, +19.3 / +19.0 at 401 (nec2c 1.3.1). The parse now
  warns once per deck, at the first `EX 5`, in every front-end, in words that carry no
  percentage; the card-support matrix, the CLI guide, the roadmap, the traceability
  matrix, the README and `docs/ph8-chk-003-ex-type5.md` quote the table instead of
  the "~6 %" and drop the "within fnec's general accuracy envelope" justification,
  which was FND-156's bug. **PH8-CHK-003's "no portability warning" decision is
  withdrawn** (the tests and the two `dipole-ex5-*` corpus rows that forbade the old
  warning now expect the new one). No number moves. The gap against nec2c is not
  gated, deliberately: a gate pinned to the current difference would turn red on a
  kernel improvement; `EX 5` equal to `EX 0` is.

- **A `GM` or `GR` with a huge count before any wire no longer spins an empty loop**
  (FND-340, #698). `GM 0 2147483647 …` ahead of the first `GW` took 4.9 s (`GM 0
  4294967295` 9.7 s, three such cards 14 s) and `GR 0 2147483647` 32.5 s on this
  host, once per run and not per frequency, because the segment budget multiplies the
  count by the zero segments there are and passes; the count's passes were the whole
  cost. `GR 5 2147483647` before the wire also ended in a tag-overflow refusal about
  a structure that has no tags. Both cards now copy nothing when there is nothing to
  copy, as nec2c does (it solves each in a millisecond; 79.004 + j41.448 on a 5 m,
  21-segment dipole), through one helper that bounds the copy count for both. The
  budget refusal after a real wire, and a real tag overflow, are unchanged. (The
  ledger's 2.07 s for `GR` was another host's figure; no build before the
  tagged-wire change of FND-335 was timed, so this entry does not say what slowed it.)

- **An integer field that would saturate or truncate is refused, by name and line**
  (FND-337, #684). `GM`'s ITGI read `GM 1.5 1 …` as 1 and solved a two-wire array nec2c
  stops on (exit 255); a negative `GW` tag, `GM` NRPT or ITS and `NE`/`NH` I1-I4
  saturated to 0 (`GW -1` tagged 0, `GM … -2` read ITS 0, `GM 1 -1 …` moved in
  place); a value past `u32` saturated to its limit. `parse_u32` and `parse_i32`,
  the lossy readers, are deleted, so every integer field now goes through the one
  range-checked reader, and `nec_parser` denies the lossy casts so a new card cannot
  bring one back. **Behaviour changes:** a negative `GW` tag (nec2c solves it as tag
  -1; fnec's tags are unsigned), a `GW` segment count below 1 (it was refused by the
  geometry builder without a line), and a negative `GM` NRPT/ITS or `NE`/`NH` I1-I4
  are now refused at the parse; **a `GW` tag, `GM` count or `NE` field above
  2147483647 is refused, including `GW 3000000000 …`, which used to solve with that
  tag exactly** (nec2c reads a C `int` and wraps it). Whole numbers written as reals
  (`GW 1. 21. …`, `GM 1.0 …`), tag 0, `GM 0 0` and a bare `GM` are unchanged. The
  geometry cards' own integer fields that fnec never reads (`GS`, `GC`, `GE`'s second
  field) were left unchecked here; FND-370, above, now reads and checks them.

- **A finite `GN 0` or `GN 2` that names no medium now says so, and the NEC-2D report
  prints the medium the solve used** (FND-338, FND-371, #694). With ε_r and σ both zero or
  blank nec2c prints NAN in every column; fnec solved on average ground (ε_r 13,
  σ 0.005 S/m) without a word, and `--output-format nec2d` printed `RELATIVE
  DIELECTRIC CONST.= 0.000`, `CONDUCTIVITY= 0.000E+00` and a complex constant of
  `1.00000E-06` above an input-parameters row of the 13 / 0.005 solve, a second
  reader of the card with its own default. The parse now warns once ("GN 0 names no
  medium (F1 = F2 = 0); fnec takes average ground, relative permittivity 13,
  conductivity 0.005 S/m, and nec2c computes NAN here; write the medium to silence
  this") in every front-end, writes the 13 / 0.005 onto the card (one constant in
  `nec_model`), and the report reads the solver's own reading of the card. No
  impedance moves (vertical dipole, 29.9 MHz: 76.272519 + j38.678110 with and without
  the medium written; nec2c 76.421 + j41.272 for the explicit card). `σ = 0`,
  `ε_r = 0` written out, `GN 1`, `GN -1` and no `GN` are untouched and silent.
  **File change:** the GUI now shows 13 / 0.005 in a bare ground's fields, so Save as
  writes `GN 2 0 0 0 13 0.005` where the file said `GN 2`.

- **The device far-field pattern is recentred, checked against f64 and says why it
  fell back** (FND-346, #692). The device's pattern kernel formed `k * (mid . r)` in
  f32 from midpoints cast as they were, so a deck far from the origin lost its metres
  to the cast: an end-fire pair 1e5 m out read up to 0.0074 dB off the CPU's pattern
  and one 1e6 m out 0.0869 dB (nec2c 1.3.1 and the CPU identical at every offset). The
  midpoints are now subtracted from their bounding-box centre in f64 before the cast,
  in the pattern kernel and in every Z-fill packer (the same cast made the device
  solve decline at 1e5 and 1e6 on its residual, with advice that did not apply); a
  gain, the theta/phi relative phase and the axial ratio are unchanged by the common
  phase this removes. The pattern is also spot-checked: the peak row plus up to seven
  spread rows are recomputed in f64 and compared in linear power, and a row more than
  0.01 dB off (`FNEC_DEVICE_PATTERN_MAX_DB`; measured 0.00002 to 0.0006 dB across
  four decks, 1201 segments among them) sends the whole pattern to the CPU. A device
  pattern that was not computed names its cause instead of "no wgpu adapter
  available" for a lost device or a failed map. **Results change** only on a deck
  whose centre is far from the origin, in the fourth decimal at 1e5 m; a deck near
  the origin may move in the fourth decimal of a gain too. The check does not see
  an error confined to unsampled directions or below the bound. Rides on #682's
  `DeviceOrigin` for the sentence's label.

- **An ignored card, and `EN`, with a field NEC could not read now refuse the deck, by
  card, field and line** (FND-345, #691). `KH 0.5`, `PQ 0.5`, `WG 1.5`, `CP 1.5 1 2 1`,
  `PL 1.5`, `EK 0.5`, `GD 0.5`, `XQ 0.5`, `EN 0.5` and `CP 99999999999 1 2 1` solved
  with only an "ignored" warning (and `EN 0.5` with no message at all), where nec2c
  stops (exit 255, "NON-NUMERICAL CHARACTER '.' IN INTEGER FIELD"; for `EN 0.5` after
  it has solved), and `--output-format nec2d` refused them with a generic sentence
  naming no line. Every program card is now read by the one positional reader and
  refused by its message; `ProgramCard.fields` is no longer an `Option`, and NEC-2D's
  generic refusal is gone. **Breaking for a deck that ran:** this reverses the tested
  decision that "a card fnec ignores is not checked", and is stricter than nec2c on a
  field that starts with a non-digit (`PQ x`, `EN x`: nec2c skips the token and
  reads the next number in its place, FND-376), as typed cards
  already are. The case that will actually meet it is **a trailing comment**: `XQ
  'comment` and `EK ! x` solve in nec2c and are now refused, with a message that says a
  card takes no trailing text (a typed card, short of ten fields, already refused the
  same). None of the 75 tracked decks is affected. `FR 0 1 29.9 0` keeps its shorthand
  message and `NX 0.5` its "not modelled" reason.

- **`LD 5` away from copper: the reference limit is recorded and pinned** (FND-347, #690). Test and documentation only; no solver change. fnec's wire-conductivity load is the exact internal impedance of a round wire, which NEC-2D prints to four figures; nec2c prints the surface-impedance limit at every conductivity, which agrees only once the skin depth is well under the radius. On the fed segment of a 5 m, 21-segment, 1 mm wire at 29.9 MHz the series delta at 100 S/m is 757.883 + j2.237 Ω on the Hallén, MPIE and sinusoidal solvers (the closed form evaluated with scipy: 757.883 + j2.237; the segment's DC resistance 757.88 Ω) against nec2c's 41.19 + j41.18, 18 times below the DC resistance, which no conductor has; at 10⁴ S/m 7.794 + j2.205 against 4.119 + j4.118; at copper 0.0544 + j0.0541 against 0.054 + j0.054. Every nec2c-gated `LD 5` test uses copper, where the forms agree, so none of them could have seen a change that moved fnec toward nec2c. New: `ld5_per_metre_matches_the_independent_bessel_evaluation` and `ld5_is_bounded_below_by_the_dc_resistance` (the physical bound, red under a surface-form body, which the copper gates do not catch), and `ld5_reference_limit.rs` (the three solvers, and not within 50 % of nec2c's value, with the row named in the message). `corpus-validation-strategy.md` gains "Where nec2c is not the reference" (FND-229, FND-239/367 and this), and `card-support-matrix.md` and the `LD 5` doc comment say which program the load matches where.

- **`diag: route=` names a section-graph solve `graph`** (FND-363, #689). The record printed `route=paths` for every deck the section graph solved (a radius step, a T, a loop, the doubled image problem of a grounded junction) as for one the conductor-path basis solved, so no output said which of the two a run took and the parity sweep compared a field that could not tell them apart. `route=` is now `plain`, `paths`, `graph`, `unsupported`, `mpie` or `pulse`; `fnec converge`'s `ROUTE` column and JSON `route` carry the same value, and `json-output-schema.md` and `cli-guide.md` list it. **Output change:** a deck that printed `route=paths` and takes the graph now prints `route=graph`; anything that matches the string `route=paths` for those decks must follow. The parity manifest moves 90 cells `route=paths` → `route=graph` (and gains one `reached route=graph` line) and nothing else. `HallenRoute` keeps `paths` true for a graph solve, so the GPU gate, the sinusoidal fallback and every other consumer are unchanged; the label lives in `HallenRoute::basis_label()` and the CLI holds no copy.

- **The slant caveat exempts no wire for touching the ground** (FND-361, #687). `slanted_over_ground_warning` skipped every segment of a tag that has a segment on z = 0, so it read the tag: a tilted wire sharing a grounded wire's tag lost the caveat, and the same grounded sloper was cautioned or not by how its cards were numbered (two cards on tags 1,2: cautioned; tags 1,1 or one card: not). The exemption's reason was false where the caveat can fire: the caveat is reachable only in the Hallén section fallback (a straight run one segment long elsewhere in the deck), which drops the bend rows and the corner term that would couple a grounded wire to its image. A 45° sloper (0,0,0)→(4,0,4) on `GN 1`, 99 segments, fed mid-segment, reads 49.936 + j114.689 with its layout and 66.306 + j167.968 in the fallback (nec2c 49.831 + j114.98: 33 % in R and 46 % in X, growing with the mesh), where a grounded vertical moves 0.01 %. The exemption is deleted, so a grounded sloper in the fallback now gets the slant line **in addition to** the bend caveat it already got (a one-segment run always sits between bends; the slant line is the one that names the tilt, and it was withheld). The text gives the grounded figures beside the clear-wire 7.5 % / 13.5 %, and does not offer `--solver mpie` for a grounded sloper, which the MPIE refuses. None of the 75 tracked decks prints the slant caveat before or after.

- **`fnec converge --solver mpie` prints the solver-neutral warnings** (FND-341, #686). `probe_feedpoints` printed the list that holds whatever the solver (the close-parallel caveat, FND-274, and the overridden-source warning, FND-305) only inside the Hallén-caveat arm, so `converge --solver mpie` dropped what the main command prints on every solver: a deck with two `EX` cards on one segment, or two wires 4 mm apart, printed the warning once under `fnec --solver mpie`, once per mesh under `converge` on Hallén and sinusoidal, and not at all under `converge --solver mpie`. It is now printed once per mesh on every solver; the Hallén geometry caveats stay off the MPIE. `sweep --resonance` is unaffected (it runs Hallén only). `converge` still prints no superseded-`FR` warning on any solver (FND-390, open).

- **Two wires that cross mid-span are refused whatever their tags** (FND-343, #685). `segment_intersection_error` skipped every pair of segments on one tag before it looked at their geometry, so a second `GW 1` crossing the first, a `GM` turnstile with tag increment 0 (`GM 0 1 0 90 0 0 0 0 1`) and a `GR 0` copy were solved with exit 0 and no word, where the same crossing on two tags (and `GM 1`, `GR 1`) was refused with "unsupported intersecting-wire geometry". The skip is deleted; no pair is exempted by a label, and a pair inside one straight wire cannot qualify (its neighbours share an endpoint, and collinear segments meet at an end, never mid-span). **Some decks that returned a number are now refused:** an asymmetric cross on one tag read 81.425 + j37.640 (Hallén) with no caveat, and the symmetric turnstile read the plain dipole's 78.858 + j38.829 because the crossed wire carries no current by symmetry. The refusal names the pair by its tag and the segment's number within that tag, so on one tag the numbers are absolute (`tag 1 seg 12 and tag 1 seg 32`). nec2c is no reference for a crossing without a junction: it answers 116.43 + j32.590 for the asymmetric deck, 41 % in R from its own 82.340 + j39.808 for the same conductors joined at the crossing, which fnec solves (Hallén 81.778 + j37.489, MPIE 81.810 + j39.134) and which is the remedy the refusal implies. Measured across the 75 tracked `*.nec` decks: no exit status changes. Tests: `crossing_wires_are_refused_whatever_their_tags` (nine decks, Hallén and MPIE), `a_crossing_made_a_junction_solves_against_nec2c`, `what_is_not_a_crossing_is_not_refused`, and three `validate.rs` unit tests; the `the_open_members_of_the_tag_class_are_still_open` entry that pinned the bug is deleted.

- **A test run can no longer truncate the binary under test** (FND-410, #683). Two
  CLI test files kept their own copy of the drop-in alias helper; one never got
  FND-001's counter, so two parallel tests could pick one alias path, and the
  loser's `fs::copy` fallback opened that path, a symlink to `target/debug/fnec`,
  for writing: every spawn of the binary then failed `Text file busy`, and the
  binary was left at 0 bytes, which cargo does not rebuild (CI run 46921680362).
  One owner, `common::TempAlias`, now makes every alias in a directory of its
  own, and no creation primitive it uses can write through an existing path. No
  change to the product.

- **`--ground-solver sommerfeld` reads its surface-wave correction off the kernel, not
  off a grid coarser than the kernel** (FND-354, FND-365, #681). The correction
  tabulated the difference kernel on a uniform 256-point ρ grid (a horizontal wire)
  or a uniform 40 × 40 `(Δs, Σs)` grid (any other straight wire), steps the segment
  bound lets exceed the ground distance, so the peak at `2H` was interpolated
  wrongly and the answer moved with the mesh: a 15 m wire 0.10 m up read X 399.55
  on 157 segments and 352.69 on 315 (the kernel read directly: 296.0 and 294.7), and
  now reads 316.26 and 315.60. The tilted branch was worse and inside both of
  FND-325's bounds, with no warning: 15 m, centre 0.6 m, 189 segments, a hundredth
  of a degree of tilt moved Z by 2.06 + j1.47 Ω and 3° read X 29 Ω below the
  `--solver mpie` value (174.74 + j41.70 against 176.37 + j71.09); it now reads
  177.40 + j74.65, and flat and tilted agree to 0.001 Ω. Both branches take one sum,
  the perfect image's field in closed form plus the MPIE fill's remainder table,
  which resolves the peak by construction. On a 5 m wire 0.3 m up at 3°, nec2c
  reads X 62.100 and fnec 61.198 before, 62.011 after. **Results change:** a corrected
  impedance moves in the fourth or fifth digit on a well-resolved deck (the 5 m /
  0.30 m control moves 0.04 Ω) and by ohms where the grid was wrong — tilted wires
  near ground, and long low wires. The table costs up to about 3 s per frequency on
  a long low wire over a conductive ground (a 65 m wire 0.05 m up over `σ = 1e7`);
  it is faster on every tilted wire and on ordinary ground. `docs/cli-guide.md`'s
  λ/2-dipole table, stale by about 5 Ω in X (FND-368), is re-measured. Follow-ups
  filed: FND-366 (a perfect-conductor floor in the remainder integrals) and FND-367
  (nec2c's `GN 2` on wires over a wavelength, and the caveat's "1.5 λ wire" clause).

- **A wire is one generated wire, not a run of one tag: a loop, a folded dipole or
  a stepped element written on one tag is solved as the wires it is** (FND-335,
  FND-342, #680). The Hallén wire list started a wire only where the tag changed,
  so the cards of a one-tag deck were one "straight, uniform run" with the bends
  and steps inside it. A 2.5 m square loop, four `GW` cards or `GW` + `GR 0 4`,
  read 48.369 + j103.821 Ω with exit 0 and no warning where nec2c 1.3.1 gives
  109.65 − j152.24 and fnec on four tags 107.529 − j149.210; a delta loop
  141.167 + j184.739 against nec2c 103.73 − j176.44 (now 100.551 − j170.709); a
  folded dipole 79.857 + j151.704 against 345.808 + j195.248 on four tags (nec2c
  345.28 + j221.1), and the close-parallel caveat the four-tag deck prints was
  missing on one tag (FND-342). A stepped element on one tag (the ledger's
  3 / 6 / 3 mm deck) took the plain route and printed a caveat that calls three
  `GW` cards "the wire" that "tapers along its length" — the answer depended on the
  numbering, three Hallén values for one geometry (74.386 − j4.742, 78.344 +
  j35.004, 75.964 + j15.009 at 20 segments); it is now 74.386 − j4.742 on every
  numbering (74.614 − j2.097 at 61 segments, within 2.2 Ω and 4.3 Ω of nec2c's
  Leeson-equivalent uniform element 72.469 + j2.186).
  A loop with a vertex on a `GN 1` ground on all-zero tags was a fourth answer
  (−43.788 + j1672.573; now 36.870 − j1024.294 on every numbering, nec2c 41.996 −
  j1099.2) because the image's tag `tag + max_tag` is 0 again. Each segment now
  carries the ordinal of the card — or of the copy a `GM`, `GR` or `GX` card
  made — that generated it, and the wire list breaks on that, never on the tag;
  `fnec converge` reads the same wires, so a feed at the join of two collinear
  cards keeps its centre sub-segment (a collinear join is no wire end) and its
  one-segment refusal names the wire. **Results change for existing one-tag
  decks — the MPIE was right on every numbering — and some decks that returned a
  number are now refused:** a loop whose sides are one segment long
  (`GW 1 1` + `GR 0 8`, an octagon of 0.16 m) answered 0.1845 + j147.313 where
  nec2c gives 0.01768 + j193.67, and is now refused with the sentence the
  distinct-tag deck always got. Two decks that settled differently under
  `fnec converge` — a feed at a collinear join — now settle on the one-card
  deck's value. `FND-343` (equal-tag crossing wires) and the slant caveat's
  grounded-tag set (FND-361, fixed in #687) read the tag the same way; the new

  deck's value. `FND-343` (equal-tag crossing wires, fixed in #685) and the slant caveat's
  grounded-tag set (FND-361) read the tag the same way; the new
  `tag_numbering_is_a_label` check holds the rest of the class.

- **The `GC` taper gates bound fnec against nec2c at every mesh, and see the taper's direction** (FND-333, #679). Test-only. The two nec2c checks in `gc_card_nec2c.rs` asked only that each finer mesh sit nearer nec2c's 189-segment value, so a series shifted by −5, −10 or −50 Ω in X, a wrong `RDEL` (1.05 for 1.1, 35 % off) or wrong radii (0.5 → 1 mm) passed, and every centre-fed fixture reads the same whichever way the taper runs. Each series is now banded against nec2c at the same mesh (Hallén radius 4 / 1.5 / 0.3 %, length 5.5 / 2.6 / 1.3 %; MPIE length 3 / 1.2 / 0.9 %), `a_reversed_taper_is_not_the_taper` feeds segment 6 on both solvers against nec2c and the twin, and the band helper has a known-fail test of its own. No product change.

- **A sweep is solved and printed a batch at a time, so its memory stops growing
  with its frequency count** (FND-332, part 2, #678). The CLI held every
  frequency's pattern and near-field tables until the last was solved: a
  1000 x 1000 grid cost about 180 MB per frequency, N = 8 reached 1.47 GB, and
  N = 32 under a 4 GB address-space limit aborted with exit 134 and no output
  (nec2c holds 3.0 MB flat). The sweep now solves as many frequencies as the
  memory budget leaves room for (the points in flight plus the finished tables
  waiting), prints and drops them, and goes on; the budget counts the tables and
  the report being rendered, and the batch is finite even without a budget and for
  `--exec gpu`. On the branch, 24 frequencies of a 500 000-point grid under
  `ulimit -v` 1 GB abort unbatched and finish at 566 MB. The report on stdout is
  byte-identical whatever the batch size or thread count. A NEC-2D run moves its
  point reports instead of cloning each one beside the original.

- **`scripts/nec2c-fine-mesh.py` keeps the size of a lumped load on several segments** (FND-528,
  #833). A load on a whole wire was repeated on every finer piece, which multiplied it. No
  reference value in the repository came from such a deck.
- **The findings-ledger checker keeps a merged row's PR numbers and judges a cited commit
  against the base** (FND-421, #728; FND-425, #730), **and two tests no longer read an
  unrelated log line as a result** (FND-426, #729; FND-508, #806).

### Docs

- **Ledger-only changes: findings filed, measured again or rejected:** FND-461 rejected,
  FND-475 and FND-476 filed (#771); FND-492 and FND-504 measured, FND-493 not reproduced
  (#795); FND-490 (#798); FND-511, FND-522, FND-525 and FND-548 (#848).
- **nec2c's `GN 2` is recorded as no reference low over well conducting ground**, sea water
  among it, nor at a step in radius (FND-555, #849).
- **Eleven test-catalog rows show their requirement ids and full text again**
  (FND-510, #811). They had a missing cell, a pipe inside a code span, or text after
  the closing pipe, which GitHub renders blank or not at all; the catalog checker
  now refuses a row whose cell count is not its header's.

- **The card-support matrix documents a `CM` after `CE`** (FND-503): fnec reads
  it as a comment and solves, where nec2c and 4nec2's kernel refuse the deck — a
  deliberate leniency, like the `'` comment.

- **The Sommerfeld remainder's perfect-ground floor is explained and bounded**
  (FND-430, #775; rejected as a defect). Toward a perfect ground the correction
  keeps about 1e-4 Ω that does not depend on σ: the quadrature error of the
  static term the remainder subtracts and adds back exactly. Removing it would
  undo FND-239's tail subtraction, so the digits stay; a comment at the
  add-back records the mechanism and a test holds the floor under 5e-4 Ω.
- **The CLI guide says `pi-remote-benchmark.sh` builds a debug fnec** (FND-472,
  #767); it said "builds release". `docs/benchmarks.md` now says remote rows
  are timed on a debug build.

- **The 4nec2 kernel's cost is re-measured after FND-404, and three findings from
  measuring it are filed** (FND-348, FND-404, #715). `docs/4nec2-drop-in.md`,
  contract P3 and `docs/backlog.md` said the kernel (always `--exec cpu`) is
  slower than a NEC-2 kernel on a large deck; on the same 1201-segment dipole it
  now takes 0.224 s on 32 threads and 0.286 s on 4 against nec2c's 0.60 s, and
  0.896 s on one. FND-404 is marked fixed. Filed: FND-412 (the far-field power
  integral is still evaluated twice per point, because its two callers compute the
  wavenumber two ways that differ in the last bit), FND-413 (the Hallén graph
  route spends 4.5 s per point in `corner::graded_breaks` at 406 segments) and
  FND-414 (`--solver sinusoidal`'s projections are two serial `N³` loops), all
  [low] and open.

- **nec2c's `EX 5` is measured as its `EX 0` times a function of the segment length
  over the radius** (FND-372). `docs/ph8-chk-003-ex-type5.md` records the law
  Z(EX 5) / Z(EX 0) ≈ ln(D/2a) / (ln(D/a) − 1), held within about 1 % on four radii
  and D/a from 10 to 980 and within 6 % on decks it was not read from, with its
  boundary; nec2c's `EX 5` therefore cannot converge with the mesh at a fixed radius.
  Where the factor comes from inside nec2c was not read. NEC-2's slope-discontinuity
  source (option D) is now "not planned" rather than deferred: reproducing it would
  make fnec's `EX 5` answer mesh-dependent in the same way. The scan is
  `scripts/nec2c-ex5-ratio.py`; no test gates on it.
- **The roadmap's gaps table says which gaps the tree has closed.** GAP-004,
  GAP-010, GAP-011, GAP-012 and GAP-014 are marked resolved, each with the PR and
  file that closed it; GAP-002 and GAP-008 are resolved by the links they lacked
  (`docs/cli-guide.md` now points to `docs/nec4-support.md`, and
  `docs/contributing.md` to `docs/dependency-policy.md`); GAP-009 stays open
  pending a maintainer's decision. BLK-001 and BLK-002 carry their resolution
  dates. FND-320's file counts are defined: 42 test files at filing (the
  ledger's earlier 39 could not be reproduced), 41 migrated by #659, 1 left.
- **GAP-009 is recorded as open in every tracker.** `docs/requirements.md` and
  the requirements register called it resolved while the roadmap called it
  open; all three now say open and why: the Phase 3 benchmark's times are
  estimates, its "blank project" starts from an existing deck, its only
  comparator is xnec2c, and it was never re-run on the redesigned GUI.
- **Two spliced tables are whole again** (FND-349, FND-350). In
  `docs/card-support-matrix.md` an excitation paragraph inside the table, which
  still said only `EX` type 0 solves, sits above it and says types 0 to 5 solve.
  In `docs/json-output-schema.md` the `fnec converge` example closes its fence
  and its field table is back under its own heading, not under `fnec match`.

### Security

- **A `hosts.toml` value beginning with `-` is no longer read by ssh as an
  option** (FND-449, #747). A `hostname`, `ssh_user` or `binary_path` such as
  `-oProxyCommand=…` reached ssh as an option, which runs a local command: OpenSSH
  parses options after the destination too. Every ssh fnec spawns now ends its
  options with `--`, and `hosts.toml` refuses such a value at load, naming the field.

- **serde_json 1.0.149 → 1.0.157** (RUSTSEC-2026-0649, RUSTSEC-2026-0650). The two
  advisories, published 2026-12-06, failed `cargo audit` on main and every open PR:
  a `RawValue` deserialised from a map skipped JSON validation, and parsing a
  `Value` from untrusted input could overflow the stack. fnec parses JSON in the CLI,
  `fnec match`, the GUI and the worker protocol. Lockfile-only bump; the bindings'
  lockfile has no serde_json.

## [0.26.0] — 2026-11-01 — As NEC-2 reads it

### Added

- **`--output-format json` carries `EX` I4's input-impedance table** as each
  record's `input_impedance` object (FND-314): the feedpoint it follows
  (`feedpoint_index` into `feedpoints`, `source_tag`, `source_seg`,
  `source_abs_seg`), `normalization_ohms`, `normalized_to` (`"F3"` or `"MAX"`)
  and the normalized `zn_re`, `zn_im`, `zn_abs`. Present exactly when the text
  report prints the table, from the same decision, on both the local and the
  `--hosts` route; a sweep that lost a point carries it on no record and says
  so on stderr. The warning that JSON had no form for it is gone. An added
  field, so v1 consumers are unaffected.

- **`fnec converge`, the convergence-study helper** (GAP-012, BL-IMPR-017).
  It solves a deck as written and meshed 3× and 9× finer (`--factors`, odd and
  geometric: `1,3,9` by default, `1,3,9,27` allowed) and reports, for every
  frequency and source, the impedance per mesh, the steps, the geometric tail of
  the last two and whether the series has settled within max(0.5 Ω, 1 % of |Z|)
  on R and on X (`--tol-ohm`, `--tol-pct`) — the rule the corpus holds nec2c's
  own series to, now one function in `nec_solver::convergence`. A settled row
  carries its extrapolated limit; a drifting or diverging one is a result, exit
  0 with a warning. On `corpus/dipole-freesp-51seg.nec` it reads 79.33 / 79.54 /
  79.65 Ω, settled, extrapolated 79.748 + j46.750 Ω (nec2c at 27×: 79.710 +
  j46.719). The refinement (`nec_solver::refine`) maps every `EX`, `LD`, `NT`
  and `TL` reference to the sub-segment that models the same point — the rule
  `scripts/nec2c-fine-mesh.py` uses, held to it on all 11 converged corpus
  decks — except that a reference on a wire's first or last segment keeps its
  end by default (`--ends keep`; `--ends centre` is the script's rule), and says
  that such a gap moves toward the node as the mesh refines (FND-277/278).
  Refused by name before any mesh is solved: a receiving antenna, a tag-0
  segment reference (FND-282), a one-segment wire's reference under `keep`, a
  factor that takes any segment under 2 radii or the structure past 10 000
  segments (naming the largest usable factor), and whatever the main command
  refuses, at any mesh. Text and JSON (`fnec-converge/1`) output; see
  `docs/cli-guide.md` and the worked example in `docs/automation-guide.md`.

- **`fnec match` — the L-network matching helper** (GAP-012 / BL-IMPR-017,
  FR-012). Given a feedpoint impedance — typed as `--z <R>[+-]j<X>` at
  `--freq <MHz>`, or solved from a deck by the main command with every solve
  option — and a target (`--target`, default 50 Ω, complex allowed), it prints
  every lossless L-network that presents the target at the feedpoint: both
  topologies, both roots, up to four, each with its component values at the
  frequency, its reactances, its loaded Q and its input impedance recomputed
  from the components. A one-element match is reported once with no rounding
  residue as a component; an already-matched load says so; a feedpoint
  resistance that is not positive is refused by name. Text and
  `--output-format json` (`fnec-match/1`). The math is
  `nec_solver::lnetwork`; the deck route runs the main command itself, so a
  deck is refused with the main command's sentence. No NEC cards are written:
  the automation guide shows the `LD 0` + `NT` recipe, which the contract
  test round-trips on the corpus monopole (50.000000 − j0.000016 Ω).

- **Every feedpoint in the JSON report and in `fnec_py`** (FND-291, FND-308).
  Each `--output-format json` record gains `feedpoints`: one object per
  feedpoint (`tag`, `seg`, `z_re`, `z_im`, `z_abs`, `z_arg_deg`), in the text
  report's `FEEDPOINTS` order, always present. The record carried the first
  feedpoint alone with no marker, so a two-source deck (1 V and j1 V on two
  dipoles: 76.48 + j206.98 and 60.68 + j35.15 Ω) lost its second row. The array
  still has one record per frequency and the top-level fields are still the
  first feedpoint, so existing consumers are unchanged; a receive deck still
  prints `[]`. `fnec_py`'s `solve_deck_str` / `sweep_deck_str` dicts gain the
  same `feedpoints` list (its sweep negative-resistance caveat now reads the
  lowest feedpoint resistance, as the CLI's does, and each feedpoint gets its own
  negative-resistance warning). `fnec match` still matches the first feedpoint;
  its note now counts the record's feedpoints instead of re-parsing the deck for
  `EX` cards, and reads "the deck has N feedpoints".

- **`INPUT_IMPEDANCE`: `EX` I4's input-impedance print** (FND-309). A voltage
  source's I4 units digit 1 asks NEC-2 for its INPUT IMPEDANCE DATA table, which
  fnec parsed, echoed in `SOURCES` and dropped. The text report now prints it
  once after `SWEEP_POINTS`, as nec2c 1.3.1 reads the request: the last
  voltage-source card decides, F3 > 0 is the factor and F3 = 0 the sweep's
  largest |Z|, the source is the last `EX 5` or else the last `EX 0` (named
  `SOURCE_TAG`/`SOURCE_SEG`/`SOURCE_SEGMENT`), the phase is not normalized, and
  there is no table for a single solved frequency or over a sweep with a failed
  point. On `EX 0 1 6 11 1 0 50`, `FR 0 2 0 0 29.9 1` (a 5 m dipole): nec2c 78.614 +
  j40.951 Ω → 1.5723 + j0.81903, fnec within 0.6 % of |Z|. The report's
  `FORMAT_VERSION` stays 1: the section is additive. `--output-format json`
  carries it per record (FND-314, above), `--output-format nec2d` refuses the deck,
  `fnec converge` notes the request as dropped, and the GUI and `fnec_py` do not
  carry it. The local and distributed runs now print `SWEEP_POINTS` (unchanged,
  to the byte) and the new section through one renderer,
  `nec_report::render_sweep_sections`, where they had two copies.

- **`--hallen-residual-caveat <value>` and `FNEC_HALLEN_REL_RESIDUAL_CAVEAT`**
  set the FND-302 caveat's threshold (default 1e-5), on the pattern of
  `--sin-fallback-rel-max`: the flag over the variable, an invalid value
  refused with exit 2. The variable reaches every frontend — `fnec converge`,
  `sweep --resonance`, `fnec worker`, the GUI and `fnec_py` — so the caveat can
  be shown to fire through each of them; no corpus deck reaches the default.

- **One table of what fnec does with every field of every card** (#635).
  `nec_model::card::FIELD_DISPOSITION` gives each field position of each card the
  parser types a disposition — consumed, refused, ignored with a warning, silent,
  kept and unread, or unused by NEC-2's format — with the deck and values that
  probe it. `crates/nec_parser/tests/card_matrix.rs` holds the parser to it and
  `apps/nec-cli/tests/card_field_reach.rs` holds the solve to it (a consumed
  value must change the solution or be refused); every ignored field is listed
  in `docs/card-support-matrix.md`. It guards the class of FND-280/283/285/298, a
  field accepted and never read; it does not catch a field read wrongly, which
  only the nec2c-anchored gates do.

### Changed

- **Two `EX` cards on one segment drive it as NEC-2 does** (FND-305). fnec summed
  every card; NEC-2 applies the last type-0 card naming a segment (nec2c assigns its
  field) and adds every type-5 card's. On a 21-segment dipole fed `EX 0 1 11 0 1 0`
  then `EX 0 1 11 0 0.5 0` at 14.2 MHz fnec solved a 1.5 V drive; it now drives
  0.5 V and its CURRENTS block is the 0.5 V deck's to every digit, as nec2c's is
  (|I| 5.547e-3 A against nec2c's 5.4722e-3, 1.4 %). The impedance was the same either way
  (78.955 + j43.484 Ω), which is why the finding hid. FEEDPOINTS, the JSON
  `feedpoints` array and the bindings' rows have one row per driven segment, and
  each overridden card earns a warning naming itself and the drive applied;
  `N_SOURCES` still counts cards. Gain and NEC-2D's POWER BUDGET follow the applied
  drive (1.18 mW, 2.16 dBi); nec2c's own INPUT POWER on such a deck sums one row
  per card (3.55 mW, −2.61 dBi over the identical E-field), so it is not the
  reference there. One owner, `nec_solver::driven_segments`, decides the drive for
  the EFIE vector, every Hallén right-hand side, the section graph, the network
  solve, the MPIE, the feedpoint rows and the input power. EX I4's
  `INPUT_IMPEDANCE` finds its source by segment.
- `solve_current_source_hallen` refuses a bent or reversed conductor path with
  `CurrentSourceError::NeedsRoutedSolve`, as it has refused a junction or loop
  since FND-211, and solves straight and collinear wires only (FND-310). Its
  path arm was a second copy of the routed solve's that differed in two ways:
  it built its gap list from the deck's `LD` cards, so a caller that stamped
  `--loads-config` loads got gaps without them, and it marked only its own
  source as a gap, not the run's other feeds and ports. No frontend reached it —
  the routed solve answers every such deck — and the two agreed exactly on
  every deck its tests carry, measured before the arm went. Its two FND-270
  tests now run through `solve_hallen_routed`, one with a load only the
  diagonal carries.

- **`EX` I4 units digits 2–9, and units 1 with a negative F3, are refused** on a
  voltage source (types 0 and 5; FND-309). NEC-2 defines 0 and 1. nec2c reads 2
  as a fixed factor even when F3 = 0 (printing `INF`) and 3–9, or a negative F3,
  as the sweep's largest |Z| whatever F3 says. A plane wave's I4 is not read and
  still parses. The field-disposition guard's `KnownGap` escape hatch, whose one
  entry this was, is removed.
- **A residual the route did not compute reads `n/a`, not `0`** (FND-306, D8).
  The section graph, a PEC-contact image, a plane wave, a current source and
  `--solver mpie` compute no residual and printed `abs_res=0.000000e0
  rel_res=0.000000e0`, which reads as a perfect solve. The `diag:` line and
  `--bench-format csv` now print `n/a` there and `--bench-format json` `null`;
  the same for `sin_rel_res` when the sinusoidal basis did not run (it was
  documented as "0 for non-sinusoidal paths") and for every residual field and
  `diag_spread` of a `--hosts` bench record, which the worker does not send.
  `scripts/pi-benchmark-compare.sh` and `-summary.sh` average only numeric
  samples, so `n/a` no longer averages in as a 0.

- **The CLI tests build every scratch path through `common::TempDeck` or
  `common::TempDir`** (FND-320, #656, #659). 41 of the 42 test files calling
  `std::env::temp_dir()` built theirs by hand, each with its own copy of the
  uniqueness rule, 16 on `SystemTime` nanoseconds alone (FND-319's mechanism). `TempDir` is
  `TempDeck`'s directory sibling, with the same per-process counter. A new gate,
  `scripts/check-scratch-paths.py` with its self-test, run by `check-all.sh` and
  CI, refuses a hand-built scratch path outside `common/mod.rs` unless
  `scripts/scratch-paths-allowlist.txt` lists it with a reason; one entry is
  left, `temp_deck_contract.rs`, which tests `TempDeck::try_at` on a planted path.

### Removed

- **A compiled pytest cache file is no longer tracked** (#646):
  `bindings/fnec_py/tests/__pycache__/test_smoke.cpython-314-pytest-9.0.3.pyc`
  was committed before `.gitignore` listed `__pycache__/`.

### Fixed

- **The mint can tag a release commit behind main's tip** (FND-322). The Mint
  release tag workflow takes an optional `sha` input: a full 40-character commit
  id that is an ancestor of main. Every check runs at that commit, the version is
  the one its tree declares, the run lists the commits on main it leaves out, and
  the tag message says it was minted at a requested commit. Without it, a release
  left unminted past `check-release-tags`' 7-day limit could not be minted at
  all: the mint refuses while the tip's `[Unreleased]` has content, and the docs
  PR that would fold those entries in fails its own required `docs contract` job
  on the age. v0.25.0 hit this (release PR #628, #629–#655 merged after it) and
  was tagged by hand at its release commit, 39e0fa5. The check would have failed
  in CI and was red locally in `check-all.sh`; no CI run fell between day 8 and
  the tag. The age refusal now names the `sha=` remedy, and
  `docs/release-process.md` gives both routes. The resolve step moved into
  `scripts/mint-resolve.py`, which reads the version with the shared
  `cargo_version` parser instead of its own copy.
- **A GPU device lost during a readback declines to the CPU instead of aborting
  `fnec`** (FND-321). wgpu 30 reports a lost device by panicking inside
  `Device::poll`, not by an error, so the "the device was lost — falling back to
  CPU" path never ran for a loss: an `--exec gpu` solve whose device was lost
  ended the process. The one wait every readback shares now catches that panic
  and reports a lost device, with wgpu's own words, and the solve falls back as
  it does for a timeout. wgpu's panic line still appears on stderr ahead of the
  warning.

- **A GPU-resident solve is checked against the f64 problem** (FND-307), in the
  CLI and in a `--hosts` worker. The device fills and solves in f32 and judged
  itself against its own fill, and the CLI's residual was against the same f32
  fill, so a defect in the fill passed both (a planted 1e-4 diagonal error read
  8e-9); the worker computed no residual of the device's currents at all. The
  residual is now against the CPU's f64 fill, and above 1e-4
  (`FNEC_DEVICE_REL_RESIDUAL_MAX`) the point declines to the f64 CPU solve with a
  warning. Healthy solves read 3e-6 at 205 segments to 3.1e-5 at 6405. A point
  the device declines at run time is now solved from the f64 matrix, not the f32
  one. `fill_exec` reads `cpu` on every point. The f64 fill adds 26–48 % to a
  resident solve that stays 25–90× faster than the CPU's.
- **A `TL` or `NT` port on a segment more than one `EX` card drives is refused**
  (FND-305), on every frontend. nec2c prices that network from the first card and
  drives the structure with the last: on two dipoles with `EX 0 1 11` 1 V, then
  0.5 V, and `TL 1 11 2 11 50` its current (9.33e-3 + j9.41e-3 A) matches neither
  card's deck and it reports 2.3 mW of NETWORK LOSS on a lossless line, so there
  is no answer to gate against.
- **A single feed spelt with two `EX` cards takes the Sommerfeld correction and
  the `--hosts` route** (FND-305): both counted cards, so `--ground-solver
  sommerfeld` declined such a deck as multi-feed and `--hosts` refused it, while
  the report showed one feedpoint. The worker's feed row prices the drive the
  solve applies (FND-297 d), which is now the last card's.
- **A sweep range whose step is below its resolution is refused** in
  `--sweep-config` and the GUI's sweep tab (FND-316). Below 8ε·max(|start|, |end|)
  — 1.8e-12 MHz at 1000 MHz — the count rule's rounding term exceeds half a
  step, and `1000 … 1000.000000000001 by 1e-13` counted 20 points, with
  duplicate frequencies, for 11. The new `RangeError::StepBelowResolution`
  names the step and the resolution. `FR` cards are unchanged: their count is
  written on the card, and nec2c runs a zero or tiny step as repeated points.
- **A `TL`/`NT` port on a free-end segment that its network drives is caveated**
  as a free-end feed (FND-311): an end-fed wire through a feedline or a matching
  network solved with exit 0 and no word, while the same wire fed directly on its
  end segment warns (FND-294). nec2c's impedance at such a port equals the direct
  end feed's to four digits at every mesh (a 10 m wire at 14.2 MHz, 11 → 297
  segments), and the source behind an `NT` diverges in both codes (fnec 673 −
  j1362 → 55 − j7549 Ω, nec2c 1011 − j1525 → 69 − j8376 Ω). A port is judged when
  its network component — the ports joined by a `TL`, or an `NT` with `Y12 ≠ 0` —
  holds a feed; a passive port, whose current falls as the mesh refines, is not.
  Every Hallén route prints it, through the same producer as FND-294's caveat.
  The port resolution is now one function (`tl::resolve_ports`) that the solve
  and the caveat share.
- **Hallén's coarse-mesh accuracy on a dipole is measured and stated** (FND-315):
  fnec converges to nec2c's limit (any offset under 0.1 % of |Z| on a 0.2 mm wire,
  measured to 2561 segments; the MPIE joins it), but its reactance error on a
  coarse mesh is 2.5–3× nec2c's, so it needs 3–4× the segments for nec2c's
  accuracy. `cli-guide.md` and `4nec2-drop-in.md` say so, and a new gate,
  `dipole_shared_limit.rs`, holds the shared limit against nec2c at 161 and 641
  segments, where no gate held it better than X ± 8 Ω. No number changes.

- **The GUI's sweep and the distributed worker check the frequencies they run,
  not the deck's `FR`** (FND-290, FND-210's class). Both asked the deck, whose
  `FR` the sweep range and the wire's `frequency_hz` replace: a deck with
  `FR 0 1 0 0 -5 0` was refused at a usable 14.2 MHz ("FR: -5 MHz is not a usable
  frequency"), so under `--hosts --sweep-config` every point failed on the worker;
  and a `TL` exactly λ/2 long at a swept 30 MHz, on a deck whose `FR` is 29.9,
  was accepted, solved 29.9 and failed mid-sweep. One gate, `pre_solve_error_at`
  with `RunFrequencies::Given`, now serves the CLI, the GUI and the worker; it
  names where the list came from (`--sweep-config`, `the sweep`, `frequency_hz`)
  and a network refusal ends `(at 30 MHz, from …)`. The negative-FR dipole sweeps
  at 79.33 + j45.04 Ω (nec2c 79.348 + j46.223). **The worker's error order
  changes:** its own check of `frequency_hz` ran before the parse and is gone —
  the shared gate is now its only one, after parse and geometry — so a task whose
  deck and frequency are both bad reports the deck. The message is now
  `frequency_hz: <f> MHz is not a usable frequency; …`, still `unsupported_config`.
  The GUI's negative-resistance caveat prices the deck's loads at the swept
  frequencies too: on a deck with no `FR` it saw no loads at all, and blamed a
  feedpoint its own −200 Ω load made negative on the geometry.
- **One linear range expander** (FND-297 c): `--sweep-config`'s range mode and the
  GUI's sweep tab each accumulated `f += step`, with their own count formula and
  cap, so whether the end was included depended on rounding drift (the CLI gave
  `0.1 … 0.101 by 1e-7` 10 000 points, dropping the 10 001st). Both now call
  `nec_solver::linear_range_mhz`: `start + i·step`, the `FR` card's derivation,
  for `count = floor((end − start)/step + 4ε·max(|start|, |end|)/step) + 1`,
  capped at 100 000. **The GUI allows a one-point sweep** (Start = End), as the CLI
  always did (D5); its tab and its job now refuse exactly what the CLI refuses.
- **`--hosts` refuses a deck with more than one feedpoint, and its records name
  the feedpoint** (FND-304). The distributed worker returns one feedpoint
  impedance per frequency, so a two-source deck was answered for the first and
  the second dropped with no word, in text and JSON; it is now refused before
  any host is contacted (`nec_solver::more_than_one_feedpoint`). Its JSON records
  said `tag 0 seg 0` for every point; they name the feedpoint's own segment now,
  resolved as the local report's rows are (a tag-0 `EX` reports its wire), and
  so does its negative-resistance caveat.

- **The Hallén `rel_res` describes the system the route solved** (FND-302). On
  a bent conductor path the solve adds a corner term to its tangential rows; the
  residual left it out, so it measured the corner correction instead of the
  solve. The corpus U refined 3× read `rel_res = 0.678` and the corpus split-V
  0.96 — valid decks whose solves are exact: with the corner in the residual
  they read 4.7e-11 and 1.1e-10, and the 3× U's impedance is 1.3 % (R) / 0.65 %
  (X) from nec2c's at the same mesh. The residual is now one method,
  `ResidualInputs::residual`, computed at `solve_hallen_routed`'s exit
  (`HallenRouted::residual`), and above 1e-5 an f64 Hallén solve earns a
  warning naming FND-302 on the CLI, the worker, the GUI (single solve and
  sweep, once per run) and `fnec_py` — a caveat, not a refusal: no corpus deck
  reaches it (72 f64 solves of the corpus at 1×, 3× and six decks at 9×: at most
  3.55e-8 up to 3×, 6.82e-8 at 9×). Not judged by it: a GPU-resident f32 solve
  (the device gates its own at 1e-4; the corpus yagi at 3× reads 1.4e-5 there
  and 3.2e-8 on the CPU) and the sinusoidal basis, whose projection residual
  (~6.6e-4) `--sin-fallback-rel-max` judges. Which residual is judged is one typed
  predicate, `validate::ResidualKind::judged_by_hallen_caveat` (`HallenF64` only),
  set where each residual is computed; the worker's device arm asserts it at
  compile time.
- **`--exec gpu` fills the matrix in f32 only for a point the device solves, and
  the `diag:` record says where the fill ran** (FND-293). The device filled the
  Z-matrix of every free-space `--exec gpu` deck of 128 segments or more; when the
  GPU-resident solve then declined the point — a load, a bend — the CPU solved
  that f32 matrix: 106.383566 + j36.388674 Ω against `--exec cpu`'s
  106.383595 + j36.388745 Ω on a 201-segment dipole with `LD 4 1 50 50 50 0`,
  recorded `solve_exec=cpu` with nothing about the fill, and different from a
  `--hosts` worker, which fills in f64. Whether the resident solve takes a point is
  now decided once, before the fill (class, stamps, Laplace loads, size and the
  homogeneous-span test); a declined point is filled in f64 and answers as
  `--exec cpu` to the byte. The new `fill_exec=cpu|gpu` field, before
  `solve_exec`, names the fill's executor; `fill_exec=cpu solve_exec=gpu` is a
  resident solve of 16–127 segments, below the fill's floor
  (`docs/cli-guide.md`).
- **The automatic `--exec` pick asks the solve's own predicate** (FND-297 a). It
  kept any deck with an `LD`, `TL` or `NT` card on the CPU, so an 801-segment
  dipole with `LD 4 1 200 200 0 0` — a load that stamps nothing — was picked
  `cpu` where `--exec gpu` solved it on the device (both 79.784 + j42.218 Ω).
  `nec_solver::gpu_resident_decline` asks the stamps by value at every run
  frequency, and is the one copy for the pick, the CLI's fill and resident solve,
  and the worker.

- **`--output-format nec2d` refuses `--ground-solver sommerfeld` over a finite
  ground** (FND-286). The correction adds the surface wave to the feedpoint
  impedance only, and the NEC-2D feed row takes Z from V and I. On a dipole
  0.528 m over `GN 0 … 13 0.005` the report printed the uncorrected 30.70 + j34.15 Ω,
  where the text report prints the corrected 86.90 + j67.68 Ω (nec2c GN 2:
  87.80 + j68.63). The currents, power and pattern were also uncorrected, so
  carrying the corrected Z would not make the block consistent. The run is now
  refused before it solves, and the message names `--output-format text`/`json`
  and `--solver mpie` as remedies. `--solver mpie` with nec2d prints 87.41 +
  j68.00 Ω, and that block is consistent (Z = V/I). The 4nec2 kernel route never
  passes the flag. The test for "the correction is requested" is now one function
  (`sommerfeld_requested`), used by both the feedpoint rows and the refusal. Every
  NEC-2D refusal, of options and of cards, is in `nec2d_out::check_admissible`.
  A text or JSON run whose impedance carries the correction now prints one `info:`
  line per run: V, I, the currents and the pattern are the reflection-coefficient
  solve's, so I ≠ V/Z.
- **A worker prices its feedpoint from the drive the solve applied, as the CLI
  does** (FND-297 d). `fnec worker` took a feed row's voltage from the `EX` card,
  where the CLI, the GUI and the Python bindings take the drive at the segment.
  The two differ only when two `EX` cards share a segment: the solve sums them, and
  the worker divided one card's voltage by the summed drive's current. On a
  21-segment dipole with `EX 0 1 11 0 1 0` and `EX 0 1 11 0 0.5 0` it returned
  52.64 + j28.99 Ω where the CLI says 78.96 + j43.48 Ω. The worker, the GUI and the
  bindings now all price the row through `nec_solver::feedpoint_drive_voltage`.
  How two cards on one segment combine is FND-305, fixed in this release: nec2c
  applies the last card, and so does fnec now.
- **One definition of the speed of light, μ0, ε0 and η0** (FND-297 b). Fourteen
  modules in four crates defined their own, and eight more sites wrote the value
  inline. They now read `nec_model::constants` (re-exported as
  `nec_solver::constants`). The `C0`, `MU0` and `ETA0` copies were bit-identical,
  so nothing that uses them moves. The two `EPS0` values were not: the Sommerfeld
  ground used 8.854 187 817e-12 and the MPIE 8.854 187 812 8e-12, which does not
  match its own μ0 = 4π·10⁻⁷. Both now use 1/(μ0 c²) = 8.854 187 817 62e-12. One
  value cannot keep both, so this moves ε0 by 7·10⁻¹¹ (Sommerfeld) and 5·10⁻¹⁰
  (MPIE) relative. Measured: the Sommerfeld-corrected impedance of
  `corpus/dipole-gn2-near-ground-51seg.nec` does not change at printed precision;
  MPIE reactances move by 1 in the sixth decimal (43.924969 → 43.924970 Ω over that
  ground, 45.954885 → 45.954886 Ω on `dipole-freesp-51seg`). A new gate,
  `scripts/check-physical-constants.py`, run by `scripts/check-all.sh` and CI with a
  self-test, refuses these literals anywhere else in the Rust sources.
- **The NEC-2D report prints a negative-σ ground as the ground the solve uses**
  (FND-303). `nec2d_out::environment` had its own copy of the permittivity rule
  and missed NEC-2's negative-σ form. For `GN 0 0 0 0 13 -5` at 14.2 MHz it printed
  CONDUCTIVITY −5.000E+00 and 13 + j6329, where nec2c prints 3.950E-03 and 13 − j5.
  This reached 4nec2 through the kernel route. The line now takes its values from
  `nec_solver::sommerfeld::complex_permittivity` and a new sibling,
  `conductivity_s_per_m`, so the negative-σ rule lives in one module.
- **A feed on a segment at a free wire end is caveated** (FND-294). Such a gap is
  singular in the thin-wire model: a 5 m wire fed on segment 1 at 29.9 MHz reads
  1839 − j1839 / 1244 − j5690 / 746 − j11638 Ω at 11 / 33 / 99 segments (nec2c
  3078 − j1554 / 2793 − j8345 / 1701 − j17519), where a feed 0.68 m in converges in
  both codes, yet it came back with exit 0 and nothing said. Every Hallén route now
  warns `feedpoint tag T segment S is on a segment at a free wire end; …` — the CLI
  per point and per sweep, `fnec converge` per mesh, `--hosts`, the GUI and fnec_py,
  through the one producer they share (`frequency_independent_caveats`). A caveat,
  not a refusal: nec2c answers these decks and end-fed antennas are common. Feeds
  are `EX` 0, 4, 5; a `TL`/`NT` port there is judged when its network drives it
  (FND-311, below). A base-fed monopole
  over `GN 1` is not caveated — its end joins the ground (as it would over `GN 0`
  or `2`, where the contact is refused, FND-240). "At a free
  end" is one predicate, `nec_solver::geometry::at_free_end`, on the refined Hallén
  geometry and the deck geometry alike; the MPIE's end-feed refusal (FND-228) uses
  it too, with unchanged answers. No number changes.
- **The joined-gaps caveat sees `--loads-config` loads** (FND-288). FND-278's
  caveat — a source, port or lumped load on each of the two segments either side
  of a real bend — built its gap list from the deck's `LD` cards, while the solve
  took the run's diagonal with the Laplace loads composed in. A feed beside a bend
  with a j1000 Ω load as `LD 4` warned; the same load as a `[[laplace_load]]`
  solved with the same joined row (172.98 + j2026.80 Ω against 172.99 + j2026.95)
  and said nothing. "Which loads does this run have" is now one function,
  `nec_solver::run_load_diagonal` (the deck's `LD` loads plus the Laplace loads),
  and the CLI solve, the MPIE plan, the caveat and the negative-load fact behind
  FND-209's caveat (`RunLoads::of_run`, formerly `of_deck`, which read the deck's
  cards alone for the GUI, the bindings, the probes and `--hosts`) all go through
  it; over PEC ground the caveat judges the image problem with the loads the solve
  stamps there (`image_loads`), which a Laplace load cannot reach through the image
  deck's cards. `hallen_geometry_caveats`, `hallen_geometry_caveats_swept` and
  `joined_gaps_at_a_bend_warning` take the run's Laplace loads (`&[]` for a
  frontend with none). No number changes: only the CLI's main command takes
  `--loads-config`.
- **Tag 0 on `EX`, `LD`, `TL`, `NT` and `PT` names an absolute segment number, as
  NEC-2 defines it** (FND-282). fnec read tag 0 as "the wire tagged 0" for a point
  reference and as "every tag" for a range, so on two 21-segment dipoles
  `EX 0 0 32` was refused where nec2c feeds wire 2's 11th segment, and
  `LD 4 0 11 11 0 1000` loaded segment 11 of *both* wires (79.04 + j1041.2 Ω)
  where nec2c loads one (22.282 + j1060.1). With a `GW 0` wire present, `EX 0 0 11`
  fed that wire instead of the 11th segment built. Absolute numbers are NEC's
  build order — across `GM`, `GR` and `GX` copies, skipping the thirds of a refined
  free end, and carried onto the images of the perfect-ground image problem —
  resolved in one place (`find_deck_segment` for a point, `deck_segment_in_range`
  for a range), so every solver and frontend reads them alike, the `--loads-config`
  Laplace loads and NEC-2D's "loaded twice" note included. A feedpoint row reports
  the resolved segment's own tag and number. Two ranges NEC-2 cannot read are now
  refused by name: `LD t 0 0 k` with `k ≠ 0` (nec2c reads past its arrays) and a
  range written backwards (nec2c's DATA FAULT); `TL 0 0 …`/`NT 0 0 …` are refused,
  since fnec's segment-0 "centre of the tag" shorthand needs a tag.
  **Migration:** a deck that used tag 0 with a segment number meaning "this
  segment on every wire" now loads one segment; write one card per tag
  (`LD 4 1 11 11 …` + `LD 4 2 11 11 …`). `LD t 0 0 0` (every segment) is unchanged.
- **`PT` selects the printed currents as NEC-2 reads it** (FND-299). `I3 = 0`
  prints every segment whatever `I1` and `I2` say (`PT 1 2 0 0` printed tag 2
  alone), and a range restricts the print with `I1 = 0` too (`PT 0 0 20 24` printed
  everything; it now prints absolute segments 20–24, nec2c's five rows). `I1 = 1..3`
  (NEC-2's receive-pattern print formats) print the same rows, with a warning.
  **Migration:** to print one tag's currents, write `PT 0 t 1 n` with its range.
- **A negative `LD` type is refused** (FND-292). NEC-2's `LD -1` clears the loads
  of an earlier run in a multi-run deck; fnec accepted it and kept the loads
  (178.86 + j38.83 Ω), and nec2c's own answer depends on the card's position
  (1039.4 − j374.95 Ω after another `LD`). **Migration:** remove the card.
- **`FR`, `RP`, `GN`, `LD`, `EX`, `TL`, `NT` and `PT` are read by position, as
  NEC-2 reads every card** (FND-284, FND-287): I1–I4 integers then F1–F6 reals,
  a missing field zero, through the parser's one field reader. fnec chose a
  layout by counting fields, so the canonical five-field `FR 0 1 0 0 29.9` read
  I3 as the frequency and was refused as 0 MHz (nec2c: 79.004 + j41.448 Ω), and
  the seven-field `RP 0 4 1 1000 0 0 30` read XNDA as θ₀ and printed four rows at
  θ = 1000 (nec2c: θ 0/30/60/90). A short `NT` reads its missing admittances as
  zero instead of being refused for having fewer than ten fields.
  **Migration:** fnec's own shorthands are refused with their rewrite in the
  message, as nec2c refuses them: the 4-field `FR 0 1 29.9 0` (write
  `FR 0 1 0 0 29.9 0`), and the 7-field `RP` with a real XNDA,
  `RP 0 37 73 0.0 0.0 5.0 5.0` (write `RP 0 37 73 0 0.0 0.0 5.0 5.0`). An
  all-integer `FR 0 1 30 0` now reads F1 = 0, and its "0 MHz" refusal says the
  frequency is the fifth field. Decks the GUI saved before this release used the
  4-field `FR`; it now writes `FR I1 I2 0 0 F1 F2`.
- **`RP`'s XNDA digits are read as nec2c splits them** (FND-298): X (thousands)
  column labels, N (hundreds) normalization, D (tens) directive gain, A (units)
  average gain. fnec read the thousands digit as "normalize", so **every 4nec2
  deck (`RP 0 … 1000 …`) printed a `NORMALIZED_PATTERN` it did not ask for — it no
  longer does**; `0500` now normalizes. The D
  digit is now honoured: that card's rows report directive gain (a 50 Ω-loaded
  dipole −5.48/0.38/2.16 dB at θ 30/60/90, as nec2c, where fnec printed the power
  gains −7.61/−1.75/0.03). `RFLD` (F5), and `GNOR` (F6) under a normalization,
  are ignored with a warning. The GUI writes N for normalize.
- **`RP` modes other than 0 are refused** (FND-285). `RP 1` asks for the fields
  near the ground at RHO (nec2c's `gfld`) and modes 2–6 for patterns over a cliff
  or a radial screen; fnec printed an `RP 0` gain pattern for each, exit 0.
- **`GN`'s radial-wire screen is refused over a finite ground** (FND-283). `GN 0
  16 0 0 13 .005 20 .001` moves nec2c's dipole 5 m up from 75.13 + j30.98 to
  71.56 + j24.85 Ω; fnec read neither I2 nor F3/F4 and solved 74.89 + j28.36 for
  both. Over `GN 2` nec2c stops on it, and fnec now says so. What nec2c ignores is
  ignored with a warning and leaves the answer unchanged: I2–F6 over `GN 1` or
  `GN -1`, I3/I4, and a second medium in F3–F6 (only `RP` modes 2/3/5/6 read it).
  **`GD` is now ignored with that reason instead of refused** (D3).
  **Migration:** model the radials as wires above the ground with
  `--solver mpie`, or remove I2–F4.
- **An integer field holding a fraction is refused, on every card** (FND-300).
  `29.9` in an integer field was truncated to 29 without a word; nec2c stops on
  it. Whole numbers written as reals (`4.`, `1.0`, as 4nec2 writes them) are still
  accepted. A negative count or segment reference on `EX`, `LD`, `TL`, `NT`, `PT`,
  `FR` or `RP` is refused too; it used to read as 0.
- **The four corpus `RP` decks are readable by nec2c** (FND-301). They used the
  7-field real-XNDA form nec2c refuses, so no nec2c run on the decks as committed
  stood behind their pattern references; rewritten to the 8-field card, re-run on
  nec2c 1.3.1 (same samples), and `dipole-ground-rp-51seg` is now gated against
  nec2c too (16 corpus cases external, was 15).
- **The docs say what the code does** (FND-295). The cli-guide's `LD` table
  read types 2 and 3 as lumped series RL / RC (they are series / parallel RLC per
  metre, FND-280; so did the card matrix's field table), and its example
  `LD 4 1 26 26 50.0 -j100.0` is refused — it reads `LD 4 1 26 26 50.0 -100.0`.
  The automation guide's exit-code table, two tables run together, gave 2 for an
  undefined `$VAR`, which exits 1 (a usage error is 2). The card matrix's `GN 1`
  row said loaded plane-wave decks are refused (they solve, FND-197). The README
  described `GE`/`GN` before FND-241/242 and quoted figures from before FND-227;
  re-measured. `traceability-matrix.md` cited 13 functions that no longer exist
  and `implementation-map.md` a deleted file, with 35 source files missing; the
  test catalog listed `sommerfeld_ground_cli.rs` twice, which its count checker
  passed because a later row overwrote the first — it now refuses a duplicate.
  `gpu-arch.md` said CI runs the GPU tests on a software rasterizer: no CI job has
  an adapter, so there they skip and GPU-vs-CPU gates compare the CPU with
  itself; it now says so. `json-output-schema.md` promised a `schema_version`
  field fnec never emitted.
- **Validation gates that could not fail on the defect they guard** (FND-289,
  FND-296). The MPIE's perfect-ground gate held a Python oracle's 5.87 Ω that
  shared FND-157's defect, and five other gates (the vertical dipole over
  `GN 2`, the inverted V over ground, the free-space dipole, a helix, a bend fed
  beside it) held bands wide enough, or references unconverged enough, that the
  defect or a 1 % solver error passed; each is now held to nec2c's converged value
  or documented where nec2c has none. Several tests that asserted only what
  stderr lacked passed on a refusal — two `TL` tests ran fnec's retired layout —
  and now show the deck solved. A GPU test skips only on a genuinely absent
  adapter: a failed device request or readback on a found one is a failure.
- **Findings-ledger rows cite commits that exist on `main`** (FND-317). 26
  rows cited branch commits as "Fixed in <hash>"; the PRs were squash-merged, so
  the hashes were on no branch and absent from a fresh clone. They now name the
  PR. `scripts/check-findings-ledger.py` fails on a cited commit that is not an
  ancestor of HEAD unless `(#N)` follows it, and refuses a shallow clone rather
  than pass it; its self-test, `scripts/test-check-findings-ledger.py`, runs in
  `check-all.sh` and CI. A `fixed` row must also cite a PR number: a commit
  hash alone no longer satisfies it, since a hash on `main` can be the base the
  fix was measured on (FND-310's row passed on one).
- **A ledger row that turns `fixed` must name the PR that fixed it** (FND-323).
  Any `#N` in a `fixed` row's evidence satisfied the checker, so FND-320's row,
  citing `#656` (the PR that added the ban) beside a placeholder `FIXED in
  #PRNUM`, passed `check-all.sh` locally on an uncommitted tree. It was never
  committed, and no CI run exists for #659. A row whose state turns `fixed`
  against `merge-base HEAD origin/main` (or `--base REF`; with neither the
  checker exits 2) now needs `FIXED in #N` in its evidence; the 114 older rows
  without that phrase are grandfathered by their state at the base. A
  placeholder (`#PRNUM`, `#TBD`, `#?`) outside backticks is refused on every
  row, and in PR CI the cited number must be the PR's own or a merged one's,
  so a predicted number that another PR took fails. The same class as FND-134
  and FND-317, a third time.

- **Two CLI tests running in parallel no longer share a scratch file** (FND-319,
  #655). CI on #650 failed `loads_config_validation`'s tag-9 refusal with exit 0
  and the impedance of the test beside it: both named their files by
  `SystemTime` nanoseconds and read the same value. `common::TempDeck` now owns
  uniqueness (`fnec-t{pid}-{n}-{file_name}`, a per-process counter), opens the
  file `create_new` and refuses a name with a directory part;
  `temp_deck_contract.rs` gates it.

### Docs

- **The findings ledger records the v0.25.0 audit** (FND-282..302, #629) and six
  findings from the batch A/B design (FND-303..308, #634). Each is fixed in this
  release, under the entries above.

## [0.25.0] — 2026-10-22 — Where wires meet

### Changed

- **Hallén refuses a loop or junction with a straight run one segment long**
  (FND-251). Its section graph cannot take the run, and the per-wire fallback it
  used to solve on read 2 to 18 times off nec2c, or reported a false "no current
  flows at the feedpoint". The refusal names the run, the fix (give it two
  segments) and `--solver mpie` where the MPIE takes the deck.
  `corpus/u-one-segment-negative-r-freesp.nec` replaces the refused Y-junction
  fixture.

### Fixed

- **Hallén answers a feed and a load on the two segments either side of a bend
  as it answers them on a straight wire** (FND-278). With a gap on both segments
  beside a node — a source, a network port or a lumped-load step on each — the
  current between the two kinks is one arc through the node, and the row that
  joined the two sections read the j1000 Ω case 44 % low in resistance at a bend
  of 2 × 10⁻⁴ rad (97.65 against the straight wire's 175.34 Ω). The row is now
  continuity of the tangential vector potential, on the conductor paths and on
  the section graph alike, and at a vanishing bend it is the straight solve
  exactly. At a real bend it drops the jump of that potential at the corner, and
  no reference converges there (nec2c's drifts with the mesh), so the result
  carries a caveat naming the MPIE, which models the corner; a gap on one side
  only keeps FND-270's rule.

- **Hallén's corner term vanishes as a bend straightens** (FND-281). Its
  integral along the source segment ran on eight Gauss points, whose error near
  the source's end did not shrink with the bend angle, so a 2e-4 rad bend was not
  the straight join. The part along the source is now taken in closed form.
  Real bends move by under 0.01 Ω; a feed and a load either side of a near-straight
  node moved by up to 9 %.

- **`LD 2` and `LD 3` are per metre, as NEC-2 defines them** (FND-280). fnec
  read `LD 2` as a lumped series R + L, ignoring the segment length and C, and
  `LD 3` as a lumped series R + C. NEC-2 and nec2c read type 2 as a series RLC
  and type 3 as a parallel RLC, R in Ω/m, L in H/m and C in F/m, each times the
  segment length. A deck using either now gives nec2c's answer: a 21.2 µH/m coil
  on a 0.264 m segment read 4.4 − j4537 Ω on Hallén against nec2c's
  131.0 + j1620. **A deck written for fnec's old reading changes answer**: to
  keep a lumped load, write it as `LD 0` (series) or `LD 1` (parallel). The
  corpus decks `dipole-ld-series-rl-51seg` and `dipole-ld-series-rc-51seg` are
  now `dipole-ld-per-metre-series-51seg` and `dipole-ld-per-metre-parallel-51seg`.

- **A build refuses a target dir another checkout of the repo builds in**
  (FND-279). Cargo treats two worktrees sharing one `CARGO_TARGET_DIR` as one
  compile unit and judges the tree with older files up to date, so its
  `cargo test` ran the other tree's code: a pre-push gate read a pre-fix value.
  `scripts/host-build-lock.sh` records the first checkout to build in a dir and
  refuses any other, naming the remedy.

- **A remedy names the MPIE only for a deck the MPIE solves** (FND-276). The
  check behind every "The MPIE solves this deck" and every caveat's
  `--solver mpie` read the deck alone, so it recommended the MPIE for a feed at
  a free wire end, a feed on a one-segment run between two junctions and a wire
  standing on the ground, each of which the MPIE then refused. It now asks the
  MPIE solve's own refusals, on the MPIE's own segments. A GUI sweep on the MPIE
  is refused for such a deck when it is planned, not on its first point.

- **Hallén answers a feed beside a bend as it answers a feed beside a straight
  join** (FND-270). The row that joins two straight sections extrapolated the
  current across the slope jump a feed makes, so a dipole drawn as two halves
  read 1 % lower in resistance at a bend of 2 × 10⁻⁴ rad than straight, and a
  1 rad bend fed beside it 1.9 % below converged nec2c instead of the 1.3 % the
  straight dipole sits at. Current sources, network ports and a step in the
  lumped load beside a node are covered too, on the conductor paths and on the
  section graph (junctions, loops, radius steps): a 1000 Ω coil beside a bend
  read 15 % from nec2c, now within the straight wire's own 4 %. A junction of
  three or more wires keeps the old row (FND-277).

- **Parallel wires closer than ten radius sums, or than their segment length,
  carry a caveat** (FND-274). A wire laid 2 mm beside a 1 mm-radius dipole read
  32 − j94 Ω on Hallén, 159 + j259 on the MPIE and 1271 + j2069 on nec2c, with no
  warning. Under ten radius sums Hallén and the MPIE part by 4 to 21 %; with
  segments longer than the spacing nec2c moves by more than 5 % under its own
  refinement. The caveat names which applies, on every solver and frontend.

- **A Hallén-only geometry refusal names the MPIE the way each frontend reaches
  it** (FND-271). A `GA`/`GH` deck or a loop with a one-segment run was refused
  with "`--solver mpie` on a local run" on every frontend, a flag the GUI,
  `--hosts`, `sweep --resonance` and the Python bindings do not take. Each now
  names its own way, and only for a deck the MPIE takes: an arc driven by a
  plane wave is no longer pointed at a solver that refuses it.

- **`--solver sinusoidal` solves a chain with a one-segment wire on its own
  basis** (FND-273). It judged "two segments per wire" on the deck's `GW` cards,
  not on the merged conductor it solves, and fell back to the experimental pulse
  basis: a 4 + 1 + 4 dipole read −75.96 + j1.41 Ω against nec2c's
  78.81 + j40.99, with exit 0. The pulse fallback is gone from this solver.

- **A receiving junction standing on PEC ground is no longer captioned
  "unreliable"** (FND-272). The route check asked the image problem for a
  voltage feed, which a plane-wave deck has none of, so a T on the ground read
  `route=unsupported` with the T/Y caveat although its solve is the section
  graph and within 1.5 % of nec2c.

- **Seven quoted nec2c figures are the answer for their test's own deck** (FND-259):
  the vertical MPIE ground gate holds nec2c's converged 90.173 + j38.991, the MPIE
  far-field gate nec2c's 2.17 dBi, and five comments quote the deck they describe. No
  tolerance moved.
- **Every nec2c reference captured below its thin-wire limit records its extended-kernel
  twin** (FND-260): the receive T over PEC, the transverse inverted-V, the 21-wire
  interior join and corpus `dipole-loaded` agree with `EK 0` within 0.044 %.
- **A worker that stops reading its task can no longer block the controller**
  (FND-244). A task line longer than the pipe buffer (64 KiB; a many-wire deck's can be)
  waited forever on a worker that had stopped reading. The write now has the task's
  deadline; a worker that does not take its task is evicted, and the task, never
  delivered, is not blamed for it and moves on.
- **`--solver sinusoidal` solves a dipole written start-to-start** (FND-249): the
  `GX` spelling, a half and its mirror, and any chain with a wire written backwards.
  The wire is turned end for end inside the solve, and its currents are reported in
  its own sense, as nec2c and `--solver hallen` report them; it was refused as a
  junction.
- **Segments drawn on top of each other are refused by name** (FND-250). Two segments
  lying along each other, closer than their radii, solved silently to garbage on both
  solvers (a wire laid along a dipole's upper half read −3.35 − j234 Ω on Hallén and
  176.8 + j334.8 on the MPIE, where nec2c reads the antenna meant at 203.8 + j383.2),
  or, as an exact duplicate, were refused as a junction or as "no current flows".
- **Wire ends join where nec2c joins them** (FND-246). Two segment ends within 10⁻³ of
  the shorter segment's length (by the sum of the coordinate differences, as nec2c
  measures) are one junction; fnec joined only within 1 µm, so a T whose stem stopped
  50 µm short of the bar, or a dipole drawn as two halves 50 µm apart, solved open
  with no warning. Ends that nec2c's rule joins from one side only, and chains of
  near-misses that never meet at one point, are refused; nec2c aborts or hangs on them.
- **A bent conductor with a one-segment run always carries its caveat** (FND-251).
  The caveat waited for a single bend of 10° or more, so a half circle of 9° bends,
  48 % off nec2c, solved silently.

### Docs

- **A feed beside a junction of three or more wires is measured, not changed**
  (FND-277). A ground plane fed on the segment beside its radials sits 0.27 %
  further from converged nec2c than fed two segments up, at 10 segments per
  wire, and 0.15 % at 20: a mesh error that halves with the mesh, which the MPIE
  shares. No junction row moved it by more than 0.06 %, so the row stays; a test
  pins the convergence.

- **Phase 10 is marked complete** in the roadmap, and PAR-011's backlog entry
  records what shipped in 0.23.0 and the two criteria still open (a run on Windows,
  the throughput comparison against 4nec2's own kernel).
- **The requirements gap list states each gap's evidence, and GAP-012 is open again.**
  `docs/requirements.md` still listed ten of GAP-003..014 as open definition work
  while the register marked them all resolved. Each line now says resolved or open
  and names its evidence. GAP-012 (AutoEZ-class automation) was ticked in the roadmap, the
  register, the traceability matrix and backlog PAR-005 with only two of its four
  classes built: variable sweeps and resonance targeting exist, a convergence-study
  helper and a matching-network helper do not. Those two are BL-IMPR-017. GAP-006
  records that it closed without the wireframes and feedback notes its criterion
  asks for, and GAP-013 that its matrix has no owner column.

## [0.24.0] — 2026-10-19 — Named builds

### Added

- **`fnec --version` names the commit it was built from** (FND-266): `fnec 0.23.0
  (16a7d56c1d2e)`, `-dirty` when fnec's sources differed from that commit, or
  `(unknown)` outside a git checkout. The text report ends with the same string on
  an `FNEC_BUILD` line, and the NEC-2D report's `SOLVED BY FNEC` note carries it,
  so a figure quoted from a report names the binary that produced it. Release and
  Windows builds compute it on the host and pass it into the container.

### Fixed

- **The mint refuses while `[Unreleased]` has entries** (FND-268). The Mint release
  tag workflow tags main's tip; it now runs `scripts/check-changelog-unreleased-empty.py`
  against that commit, so a PR merged after the release PR blocks the mint until its
  entry moves under the release heading, instead of shipping unlisted (0.19.0, 0.20.0,
  0.23.0).
- **A build in a linked worktree refuses to put `target/` inside it** (FND-269).
  `scripts/host-build-lock.sh`, sourced by the repo hooks and `check-all.sh`, asks
  cargo where it will build and refuses with the remedy (`export CARGO_TARGET_DIR=…`
  outside the worktree) — a `git commit` hook had built 12 GB there.
- **Receive-current gates at junctions measure one antenna against one converged
  nec2c reference** (FND-265). The T at 45°, the loaded T and the inverted-L on
  `GN 1` are each solved at 21 and 63 per wire against nec2c meshed finer — the
  same points, one reference — from checked-in decks and series in
  `corpus/series/` (`scripts/nec2c-receive-series.py`). The loaded T's load now
  sits at the same point on both meshes (it was two antennas), and its old
  reference was nec2c's thin kernel below its thin-wire limit. At the T node the
  two codes settle apart, nec2c drifting toward fnec; those pins hold a band and
  fnec's own convergence. Found along the way: nec2c's extended kernel breaks at a
  corner below about 9 radii a segment (FND-267); the series script flags it.
- **The H's junction-condition evidence is re-derived from live code** (FND-264).
  Its gate held Hallén to an MPIE constant with no recorded producer and pinned a
  10–14 % gap to nec2c as if the codes converged apart. Now Hallén and the MPIE are
  both solved in the test at two meshes of one antenna and must converge together
  (2.02 % → 0.47 %); the nec2c gap stays as a same-mesh tripwire on a checked-in
  deck (`corpus/series/h-top-hat-41-25.nec`), and nec2c's own series on it — still
  moving toward fnec at 27× — is pinned as diverging. FND-264's claim that today's
  MPIE sits 3 % from Hallén was a stale-binary measurement and is withdrawn; so is
  FND-191's "converge to answers 12 % apart". pymininec, a third code, agrees with
  fnec within its measured validity regime. The equal-potential decision stands.

## [0.23.0] — 2026-10-16 — Inside 4nec2

### Added

- **A Windows build of fnec to install as 4nec2's kernel** (PAR-011 P3).
  `scripts/build-windows-kernel.sh` cross-compiles it in a pinned container and
  refuses imports Windows does not ship. `docs/4nec2-drop-in.md` gives install
  and rollback. 4nec2 picks its kernel by segment count, so all six names are
  replaced. Tested in 4nec2 V5.9.3 under Wine 10.0 (`scripts/par011-wine-e2e.sh`):
  4nec2 reads fnec's report for every printable deck type and shows fnec's reason
  for a refused one. Not tested on Windows itself, and unsigned.
- **`fnec nec2d-kernel`: fnec as 4nec2's external kernel** (PAR-011). It reads
  the two paths 4nec2 writes to `nec2d.tmp` from stdin and writes the NEC-2D report
  to the output file (CRLF, with fnec's warnings where 4nec2 shows them). A
  refused or unreadable deck becomes the kernel's failure: the reason and no
  `RUN TIME` line, at exit 0, as 4nec2's kernel exits. Under one of the kernel's
  names (`nec2dxs1K5` and the others) with no arguments, fnec is this kernel. Run
  in a 4nec2-like tree by its subcommand and under the kernel's name. A Windows
  build to put in 4nec2's `exe` folder comes next.
- **`--output-format nec2d` writes NEC-2D's own report layout** (PAR-011). The
  output has the sections NEC-2's Fortran kernel prints, line for line and column
  for column, and 4nec2 reads it. 4nec2 rejects any other layout, even nec2c's valid
  output. Every line goes through NEC-2's own FORMAT statements, via a small
  Fortran FORMAT interpreter (`nec_report::fortran`). It is gated against 15 decks
  4nec2 wrote and its kernel solved: the same lines, the same text, every number
  ending in its field's column with its format's shape, and every bookkeeping
  integer (segment and tag numbers, connection data) the kernel's. A second gate
  checks that the numbers are fnec's own. Decks whose output it cannot yet print
  are refused before solving (`docs/cli-guide.md`). This is the format half of the
  4nec2 drop-in kernel; the kernel mode itself comes next.
- **The `GS` card scales the structure** (PH10-CHK-002), as nec2c does: every
  segment defined so far, ends and radius, `GM`/`GR` copies included; wires after
  it are not scaled, and two cards compound. A deck written in feet with
  `GS 0 0 0.3048` solves again — refused since 0.22.0, and before that solved
  unscaled with a warning (290.5 + j218.5 Ω where nec2c gives 84.8 + j45.8). A
  factor that is missing or not positive is refused, as nec2c stops on it.
- **The `GA` (wire arc) and `GH` (helix) cards** (PH10-CHK-002), built as
  nec2c's `arc` and `helix` build them — segment tables pinned against nec2c's —
  and **solved with `--solver mpie`**, which converges to nec2c (a half-circle
  arc 1.3 % from nec2c's 90-segment value at 90). Every node is a bend, so the
  Hallén solve refuses them by name, naming the MPIE: its per-wire fallback read
  a half circle 40 % off. What nec2c hangs on or builds wrong is refused (a zero
  arc radius or turn spacing, a flat spiral, a segment of 180° or more), and so
  are the two `GH` spellings nec2c reads otherwise than NEC-2 defines. The GUI
  viewport draws such a deck's own segments, the mesh the MPIE solves.
- **The `GC` card tapers a wire** (PH10-CHK-002), as nec2c's `wire` builds it:
  `GW … 0` then `GC 0 0 RDEL RAD1 RAD2`, each segment `RDEL` times the one
  before and the radii geometric from `RAD1` to `RAD2`. Each taper equals its
  written-out `GW` twin and refining approaches nec2c's value. The Hallén solve
  models every segment's radius, as `--solver mpie` now does too (see Changed).
  Refused by
  name: a radius-0 `GW` without its `GC` directly after it, a `GC` after anything
  else, a ratio or radius that is not positive, one segment given two radii
  (nec2c silently uses `RAD1`), and a taper whose segments fall under two radii
  or 3 µm (RDEL 0.6 on a 1 mm wire: nec2c and fnec 19 Ω apart in X). The GUI keeps a
  tapered wire out of its wire table, so no edit can split it from its `GC`.
- **The `GX` card reflects the structure** (PH10-CHK-002), as nec2c's `reflc`
  does: the planes `I2`'s digits select, z then y then x, each pass copying every
  segment present with its tag increased (tag 0 stays 0) and the increment
  doubling. Half a dipole with `GX 0 001` solves as the dipole. A segment in or
  across its plane is refused, as nec2c stops on it.

- **`--solver mpie` takes loads** (PH10-CHK-004): every `LD` type and
  `--loads-config`'s Laplace loads, which it refused. A load is its segment's
  centre current times its impedance, NEC's own model, stamped as the transpose of
  the current readout — so a load on the fed segment adds exactly its impedance.
  A series-loaded dipole 0.05 λ over `GN 2` reads 84.10 + j87.15 Ω against
  nec2c's 84.30 + j87.41, where Hallén reads 51.1 + j81.6; a trap dipole, a copper
  dipole and a Y with a loaded arm converge to nec2c too. `TL` and `NT` stay
  refused on the MPIE. `solve_mpie_session` takes the Laplace loads (`&[]` for a
  frontend without that input) and builds the deck's loads itself, refusing one
  that names no segment by name; `solve_mpie_sources` takes a per-segment load
  vector. `RunLoads::outside_deck` is gone: nothing withholds the MPIE remedy for a
  `--loads-config` run any more.

### Changed

- **The filename-steered `--exec hybrid` default for 4nec2 kernel names is
  retired** (PAR-011), with its two warnings. A kernel name with a deck argument is
  now plain fnec; with none, it is the kernel. The tests that pinned the steering
  now pin its absence.
- **wgpu 30** (from 29.0.3; naga 30.0.1 with it) for the GPU path. Adapters are
  requested with `apply_limit_buckets: false` (bucketing hides a browser's adapter
  from untrusted content; fnec takes the real limits), and a readback whose
  mapped range cannot be read now falls back as a failed map does. It does not fix
  FND-193: the two workgroup-array validation errors remain until gfx-rs/wgpu#9295
  lands.
- **`--solver mpie` models each segment's own radius** (PH10-CHK-003). It solved
  every segment with the first one's and warned; a Yagi with a 10 mm reflector
  and a 2 mm driven element read 73.63 + j41.81 Ω where nec2c gives 70.40 +
  j29.00, and now 70.15 + j28.81. A radius step along a wire matches the
  first-order closed form and a stepped Yagi element its Leeson equivalent. The
  mixed-radius caveat is gone, and an `MpieGeometry` carries `radii`, one per
  segment (`MpieGeometry::uniform` for one radius); a geometry without one
  positive radius per segment is refused by name.
- **Hallén models a radius step** (FND-252). A straight stepped wire was one
  section with one homogeneous solution, which made the current jump at the step
  and carried a tenth of its reactance or less — 25 Ω off on a Yagi element
  stepped 2:1, and nec2c drifts the same way, so it is no reference there. It now
  takes the step on the section graph (current continuous, potential equal), on
  every drive: a feed step matches the first-order closed form, and the stepped
  element reads 76.40 + j14.16 against its Leeson equivalent's 75.11 + j16.52
  (it read 77.65 + j38.85). Hallén warns, naming `--solver mpie`, only where it
  still cannot: a `GC` taper along one wire, or a step beside a run one segment
  long. Separate wires of different radius, as a Yagi's elements, never warn.
- **`scripts/check-all.sh` holds the checkout while it runs.** Where the agent-skills
  `hold-checkout.sh` is installed (override the path with `FNEC_HOLD_CHECKOUT`), the
  gate takes a per-checkout flock for its whole run, so a `guard-inflight` hook denies
  edits and commits to the tree it is certifying. A second gate on the same checkout
  is refused (exit 75) instead of racing the first. Where the helper is absent, as in
  CI, nothing changes.
- **A release's changelog compare links are checked.** `scripts/check-version-bump-docs.sh`
  now requires, on a version bump, the new version's compare link and an
  `[Unreleased]` link from it. The links had stopped at v0.19.0 for eleven
  releases; 0.20.0–0.22.0 are filled in.

### Fixed

These five shipped in the tag (merged after the release PR, before the mint;
moved here from `[Unreleased]` after it, as 0.20.0's were):

- **The off-apex inverted-V gate measures one antenna at two meshes** (FND-258).
  It fed segment 5 of 21 and 10 of 41 per arm — 0.214 and 0.232 of the arm, two
  antennas whose nec2c values differ by 770 Ω in X — each against nec2c on its
  own mesh. It now feeds 0.36 of the arm at 21 and 63 per arm, against nec2c's
  converged 933.23 + j892.42 (81×): fnec 3.2 % then 1.6 %.
- **Junction gates carry nec2c's own slow convergence** (FND-256). At a degree-3
  junction nec2c settles slowly or not at all over the meshes its thin-wire limit
  allows. The five stem-fed Y / T gates are held to nec2c's 27N on its extended
  kernel, at three times nec2c's measured tail: 2.2 % for the Y decks, 3.5 % for
  the T decks (were 2 % against nec2c's thin kernel below its thin-wire limit; fnec
  refined heads for the same limit). The tee fed at its node and the T through a
  bar, where nec2c drifts by a near-constant step, take three such steps out of
  their tolerance. Two junctions were recorded open rather than re-pointed: the H
  (FND-264) and the receive-current gates (FND-265).
- **`scripts/nec2c-converged-series.py --ek` no longer aborts** when the 9× thin-kernel
  cross-check is below the thin-wire limit (FND-263); it leaves that point out.
- **Twelve gates measured against nec2c on the test's own mesh now measure against
  nec2c's converged value** (FND-257), the deck meshed 27× finer, each series in
  the test. nec2c's own refinement moved those references by a third of their gate
  or more, up to 145 %. Four gates widen with their reason, each where fnec refined
  heads for nec2c's limit and the gap is fnec's discretisation at the test's mesh:
  the MPIE Yagi's X (1.5 → 2.5 Ω), the apex-fed V (1 → 3 %), the 0.05λ GN2
  dipole's X (1.0 → 1.5 Ω) and the two fed dipoles (1.5 → 3.0 Ω). The MPIE loop's
  gate tightens.
- **A converged nec2c reference must have settled within its gate** (FND-255).
  The corpus's converged references were held only to "each refinement moves less
  than the last", which a series still drifting passes. Now the drift left past
  the last point must be at most a third of the tolerance fnec is held to against
  it, on R and X. Four references had not settled at 9× and are re-captured at
  27× on nec2c's extended kernel by the new `scripts/nec2c-converged-series.py`;
  each records its kernel. One gate widens with its reason recorded:
  `dipole-nt-tl-equiv-freesp-51seg`'s external X, 2.0 → 3.0 Ω, for fnec's own
  discretisation at the deck's 51 segments (fnec and nec2c refined head for the
  same limit, −209.17 and −209.14 Ω).

- **The average power gain is NEC-2's** (FND-262). Each pattern sample now
  carries the solid angle it stands for, and a null counts as zero gain. Before,
  samples were weighted by sin θ and nulls were skipped, so on a 30° grid a
  lossless dipole averaged 1.024 instead of NEC-2's 0.988 (102.4 % radiation
  efficiency in 4nec2).
- **The pre-commit hook takes the host-wide build lock** (FND-261). Its
  workspace-wide `cargo clippy` ran unlocked, beside any other heavy build on the
  machine, the way the gate was OOM-killed three times before the lock existed.
  `scripts/check-hooks-take-lock.py` now keeps every repo hook that runs cargo
  behind the lock, in `check-all.sh` and CI.
- **The GPU solve's shaders pass Vulkan validation** (FND-193): its two
  reductions used workgroup arrays, which naga decorates with `ArrayStride` —
  rejected by the validation layer and liable to be misread by a strict driver.
  They now leave one partial per lane in storage and the next dispatch reduces
  them; the shader has no workgroup memory and no barrier, the answers are
  byte-identical, and the layer reports nothing. Without waiting on
  gfx-rs/wgpu#9295.
- **The GPU solve's accuracy gate declines a solve whose residual norms are
  missing** (FND-253). A zero right-hand-side norm read as a relative residual
  of 0 and passed.
- **`GR` is read as NEC-2 reads it** (FND-247). **Breaking for decks written in
  fnec's old reading.** `GR I1 I2` makes the structure occur `I2` times in all,
  the original included, 360°/`I2` apart; fnec read `I2` as *additional* copies
  at an angle from a third field NEC-2's card does not have. A ground plane with
  four radials written `GR 1 4` was refused for a missing field, and written
  `GR 1 4 90` solved five overlapping radial sets to −24.26 − j3702 Ω where
  nec2c gives 22.77 + j4.46. A third field is now accepted when it is 0 or
  360/`I2`, and refused otherwise, naming the old reading's structure in NEC-2
  spelling (`GR 1 1 180` → `GR 1 2`; a partial fan → a `GM`). The decks that
  change silently are the ones that were garbage before: a third field of 0
  (coincident copies, −25.2 − j3852 Ω) or of 360/`I2` (one copy too many,
  coinciding with the original); `GR n 0 …`, a no-op before, is refused.
  `corpus/multi-source-gr-180.nec` is rewritten `GR 1 2`, same structure.
- **A `GR` copy of a tag-0 wire keeps tag 0** (FND-248), as nec2c keeps it and as
  `GM` already did; `GM`, `GR` and `GX` now share one tag rule.
- **A geometry card after `GE` is refused** (FND-245), as nec2c refuses it. A
  `GW`, `GM`, `GR`, `GS`, `GX` or second `GE` after `GE` used to be read and solved.
- **`GE` and `GN` read as nec2c reads them** (FND-241, FND-242, FND-243). **Some
  decks that solved before are now refused, and one answer changes.**
  - The ground is the last `GN` card's. `GE 1` with no `GN` was read as a perfect
    ground, where nec2c solves free space; it is now refused, naming `GN 1` (the
    ground fnec used to infer) and `GE 0` as the two fixes.
  - `GE I1` decides only whether a wire end on the ground is joined to its image.
    A wire standing on the ground under `GE 0`, `GE -1` or with no `GE` card was
    solved joined; nec2c leaves the base open there and its answer does not
    converge (a λ/4 monopole on `GN 1`: 58 − j7611 Ω at 21 segments, 56 − j15556
    at 63). Refused now, naming `GE 1`.
  - An end within 10⁻³ of its segment's length of z = 0 is on the ground, as in
    nec2c, and is snapped to it under `GE 1`. A monopole whose base sat 1 µm up
    read 29.26 − j5497 Ω instead of nec2c's 39.88 + j23.11, with no warning.
  - `GE` outside `-1..=1` and `GN` outside `-1..=2` are refused by name: `GN 3`
    used to solve free space with a warning. The two warnings that said "treating
    as free-space" while solving over the ground (`GE -1`, `GE 2`) are gone.

## [0.22.0] — 2026-10-14 — Close to the ground

`--solver mpie` is right close to the ground — a perfect one by its exact image,
a finite one by that image scaled plus a tabulated remainder — where it read
reactances hundreds of ohms off without a warning. **A deck with a card fnec does
not model is now refused instead of solved as a different antenna** (the reason
for the minor version), and comma-separated fields are read. The GPU path retries
a driver fault instead of falling back for the rest of the run. The findings
ledger went from 233 / 0 open to **240 / 0 open**.

### Fixed

- **`--solver mpie` close to a finite ground** (FND-239). Over `GN 0` / `GN 2`
  the ground term of a bent or non-horizontal wire was still sampled too coarsely
  near the ground: four radials 0.1 m over `GN 2` read 128.4 + j131.7 Ω where
  nec2c gives 38.5 + j22.3, and a vertical dipole 0.05 m up read 115 + j81 at
  21 segments and 133 + j112 at 63, moving away from nec2c's 107.7 + j56.7 as the
  mesh was refined. The finite ground is now the exact image scaled by the
  ground's quasi-static factor, plus a remainder tabulated once per solve and
  integrated on panels graded toward the image, for every geometry: those decks
  read 38.4 + j21.6 and 105.8 + j54.8, converging on nec2c's converged value, and
  segments longer than their height no longer matter. The caveat #573 added is
  gone, and the raised-radial remedy (FND-240) no longer asks for short segments.
  Finite-ground MPIE runs are also faster — that four-radial deck at 315 segments
  from 107 s to 0.9 s. Every finite-ground `--solver mpie` answer moves a little
  (≤ 0.1 % where the old paths were resolved). Over a ground as conductive as sea
  water, close to it, nec2c's `GN 2` is not a reference — it does not tend to its
  own `GN 1` as σ grows (a horizontal dipole 0.1 m up: 2.05 + j30.42 Ω at
  σ = 10⁵ S/m against 0.05 + j4.17) — and fnec's is held to that limit and to an
  independent formulation instead. (#575)
- **`--solver mpie` close to a perfect ground** (FND-238). A bend or junction closer
  to the ground than about one segment read a wildly wrong reactance with no
  warning — an L 0.05 m over `GN 1` gave 53.4 − j4766.9 Ω where nec2c gives
  39.96 + j22.69 — because the ground term was evaluated once per segment pair, at
  the midpoints. Over a perfect ground it is now the exact image for every
  geometry: that L reads 39.97 + j22.54, converging to nec2c's own converged value.
  Over a finite ground the coarse term remains (FND-239), and a run where it matters
  now says so and names the remedy. (#573)
- **A card fnec does not model no longer solves a different antenna** (FND-236).
  Every card the parser did not know was skipped with one warning and the deck
  solved anyway: a deck scaled from feet with `GS 0 0 0.3048` read 290.5 + j218.5 Ω
  where nec2c gives 84.8 + j45.8, and a `GH` helix simply vanished. Cards that
  would change the antenna (`GA`, `GH`, `GS`, `GX`, `GC`, `GF`, `GD`, `SP`, `SM`,
  `SC`, `NX`, `SY`) are now refused by name, and so is any card fnec does not know,
  as nec2c does; cards that cannot change it (`XQ`, `EK`, `KH`, `CP`, `PQ`, `PL`,
  `WG`) still warn and are skipped, each saying why. A `'` line is a comment, and a
  `GW` radius of 0 or below is refused with its reason. **A deck that solved with an
  "unknown card" warning now stops**: remove the card, or for `SY` use `$NAME`
  templates with `--vars`. (#570)
- **Comma-separated fields are read** (FND-237), as NEC reads them:
  `GW,1,21,0,0,-2.5,0,0,2.5,.001` solves as its spaced twin. (#570)
- **One driver fault no longer sends the rest of a run to the CPU** (FND-234). A
  failed adapter or device request was cached for the life of the process, so on a
  host whose driver hides the GPU or loses the device for a moment (FND-190) every
  later point of an `--exec gpu` sweep, and every task of a `fnec worker`, fell back
  to the CPU. A failure is now retried after 1, 2, 4 … s, at most a minute, and a
  device lost mid-run backs off the same way instead of being rebuilt at every
  point. (#569)

### Changed

- **The MPIE's "3 % at a sharp apex" was nec2c's** (FND-229, rejected). An
  inverted V fed on the segment beside its 90° apex differed from nec2c by 3 %
  however fine the mesh — measured at the same mesh. Against nec2c's own converged
  value fnec converges (1.6 → 1.0 → 0.6 % at 21 / 41 / 81 segments an arm), and
  it is nec2c whose error grows with its source on the segment touching the bend
  (1.8 → 3.3 %); a test now holds the MPIE to the converged value. (#576)
- **The raised-radial remedy says how to solve it** (FND-240): with `--solver mpie`
  and the segments near the ground shorter than their height. The default solve of
  raised radials that low is approximate (a vertical and two radials 1 m over `GN 2`:
  31.0 + j1.1 Ω on Hallén against nec2c's 35.2 + j3.7), and the test now checks each
  named remedy against nec2c's converged value at two meshes instead of only that it
  solves. (#574)
- **The refusal of a wire touching a finite ground says why, and what solves.**
  NEC-2's own answer does not converge there: a base-fed quarter-wave vertical on
  average ground reads 154, 254, 454, 851 and 1627 Ω resistance at 21 to 321
  segments in nec2c, so there is no reference to build a contact model against. The
  message now says so and names two models that do solve — `GN 1` with the ground
  loss as a series resistance at the base, or radials raised above the ground — and
  a test runs both. (#572)
- **`docs/nec4-support.md` says where fnec stands on NEC-4, and nothing else**
  (FND-235). It had described Phase 1 — PEC ground only, no JSON, no near fields —
  in two card tables that contradicted the canonical card-support matrix on almost
  every row. Card status now lives only in `docs/card-support-matrix.md`, and a test
  holds that table to every card the parser reads. The AutoEZ purchase review, due
  2026-09-30, is recorded: still no purchase, next review 2027-04-13. (#571)

- **Every GPU test re-runs once on a driver fault, and skips only where no GPU is
  expected** (FND-215). One policy, `nec_accel::gpu_test`, replaces the per-test
  handling: five tests failed outright on one lost device, two passed having run
  nothing, and a re-run after a failed device request was handed the cached failure
  instead of a fresh device. On a host whose NVIDIA driver lists a GPU,
  `scripts/check-all.sh` makes a test that sees none fail rather than skip, and
  reports how many re-runs the gate took. A structural test keeps every test on the
  policy. (#568)

## [0.21.7] — 2026-10-12 — Free ends

The segment at a free wire end is solved instead of left coarse: a feed or a load
there is answered, and every Hallén answer with a free end moves toward nec2c. The
MPIE drives a gap as NEC does, `--solver sinusoidal` takes a chain in any card order,
and the corpus's nec2c references are nec2c's converged answer. The findings ledger
went from 226 / 0 open to **233 / 0 open**.

### Fixed

- **The MPIE's feed is NEC's** (FND-224): an `EX` gap now drives both triangle bases
  of the driven segment, half the voltage each, instead of one end node half a
  segment from where the current is read. An off-centre feed was 6.5 % from nec2c at
  21 segments; it is 1.1 %. Mirrored ports agree exactly; a centre-fed dipole's
  currents are symmetric; the Y-junction is 0.9 % from nec2c (was 2.9 %). (#561)
- **The MPIE refuses a feed on a segment at a free wire end** (FND-228), which it
  answered 20–37 % from nec2c however fine the mesh; feed one segment in. (#561)
- **A source on the segment at a free wire end is refused on the Hallén path** (FND-227)
  instead of answered with ~10¹⁰ Ω and exit 0. There the source lies wholly in the
  solve's homogeneous solution, so the currents came out as regularisation noise — on
  the plain, conductor-path, section-graph and sinusoidal routes, for a current source
  and a `TL`/`NT` port alike, on CPU, GPU and the worker. The message names the remedy:
  move it one segment in, or make the end segment a 3-segment wire and feed its middle.
  A source beside a bend or junction still solves. (#562)
- **A source, load or port at a free wire end is solved** (FND-227, FND-230): every
  segment at a free wire end is split into three equal thirds for the Hallén solve.
  The deck's segment is the middle third — same number, same midpoint — so every card
  and every output row means what it did. An end-fed wire answers 1510.6 − j4102.9 Ω
  (λ/2 at 21 segments; it read 8.2×10¹⁰ Ω, refused since #562), and an `LD` on an end
  segment, which did nothing, is seen (ΔZ within 9 % of nec2c's). (#564)
- **`--solver sinusoidal` takes a collinear chain in any `GW` order** (FND-233). A
  straight conductor written over several cards solved when the cards were listed end
  to end and was refused as "a bend, split, junction or loop" when one was listed out
  of place. The sinusoidal arm now solves the segments in chain order and reports
  them in deck order; the same deck gives the same impedance and currents in every
  card order. A T junction or a wire written backwards is still refused. (#565)

### Changed

- **Every Hallén answer with a free wire end moves toward nec2c** (FND-227). The coarse
  end segment had cost accuracy everywhere: the 51-segment reference dipole is
  79.33 + j45.04 Ω (was 78.83 + j42.43; nec2c 79.35 + j46.22), the 5-element Yagi
  8.35 + j54.51 (was 8.84 + j49.49; nec2c 8.17 + j56.54). A deck solves two more
  segments per free end, which the `info:` line and the GPU crossover count. The MPIE
  is unchanged — it takes the deck's own segments. A `--hosts` worker of an older fnec
  is refused rather than blended into a sweep on another mesh. (#564)
- **The corpus's nec2c references are nec2c's converged answer** (FND-232): eleven cases
  captured on the deck's own mesh are re-captured on a mesh nine times finer, each
  segment reference at the same point (`scripts/nec2c-fine-mesh.py`), with the 1 / 3 /
  9 × series stored beside it. Refined the same way, fnec reaches the same value — the
  dipole 79.65 + j46.36 against nec2c's 79.66 + j46.65 — and a new gate checks that
  fnec moves toward each reference when its mesh is refined. The split-V's external
  gate widens to 5 / 8 Ω: fnec at 21 segments is 3.8 / 6.3 Ω from the converged value,
  its own discretisation, where same-mesh nec2c had agreed by cancellation. (#566)

## [0.21.6] — 2026-10-09 — Ask once

fnec now offers to calibrate instead of waiting to be told to: an interactive run
asks once per GPU, driver and CPU, and asks again when one of them changes. The
findings ledger went from 225 / 0 open to **226 / 0 open**.

### Added

- **fnec offers to calibrate.** An interactive run without `--exec`, of a deck the
  GPU solves, asks once — "Calibrate now? [y/N]" — when the host has no calibration,
  or when its GPU, driver or CPU changed since it was calibrated. A "no" is
  remembered for that GPU, driver and CPU; scripts and pipelines are never asked.
  (#559)

### Fixed

- **The no-calibration hint no longer sends GPU-less hosts to `fnec calibrate`**
  (FND-226): it now reads "if it has a GPU, `fnec calibrate` lets it be picked".
  (#559)

## [0.21.5] — 2026-10-08 — Measured here

The automatic CPU/GPU pick now uses a crossover measured on the machine it runs on,
by the new `fnec calibrate`, instead of one machine's number shipped to everyone.
An uncalibrated host stays on the CPU until it is calibrated. The findings ledger
went from 224 / 0 open to **225 / 0 open**.

### Changed

- **The automatic `--exec` pick uses this host's own CPU/GPU crossover.** `fnec
  calibrate` (new) measures it — whole runs, `--exec cpu` against `--exec gpu`, for
  one point and a sweep — and stores it keyed by the GPU, its driver and the CPU.
  **Without a calibration a run stays on the CPU** and says to run `fnec calibrate`;
  the built-in threshold (550 segments, measured on one machine) is gone (FND-225).
  (#557)

### Removed

- **The roadmap's "publish discrete-GPU crossover evidence" item and FND-008** are
  closed as not a project property — one host's crossover says nothing about
  another's; per-host calibration replaces them. Phase 8's delivered items are
  ticked, and FND-004 (the DCIM port's blocker) is closed. (#556, #557)

## [0.21.4] — 2026-10-07 — Advice you can take

Every remedy fnec's warnings name is now one the run can take: four defects of that
one class (FND-209 before, FND-221 and FND-222 here, FND-217/218 in 0.21.3) and a
standing check across every path. The low-ground warning now points at the MPIE,
after fixing a silent wrong answer in the MPIE's ground (FND-223) that the advice
would otherwise have sent users to. The findings ledger went from 219 / 0 open to
**224 / 0 open** (FND-224 deferred with its measurement).

### Added

- **Every parity cell pins its run's decision record**, not only the set of values
  reached: a label both runs of a pair compute wrongly — as FND-220's was — now fails
  its cell. (#551)
- **Every remedy on every path is checked.** The parity sweep's `R-remedy` relation now
  runs each remedy a caveat names, as its words say, on every path that prints caveats
  — the main command, `--sweep-config`, `--hosts` and `sweep --resonance` — and fails
  if the run it describes is refused. Four defects of this one class were found one
  path at a time (FND-209, 217, 218, 221); this is the standing check. (#550)
- **The near-ground regime is a standing gate.** The parity sweep's `R-lowground`
  relation runs a λ/2 dipole at 0.025, 0.05 and 0.1 λ over GN 2 and a low inverted-V,
  at two meshes, under `--solver mpie` and under Hallén with `--ground-solver
  sommerfeld`, against nec2c GN 2: each gap must shrink with the mesh and stay under
  its cap. Measured: the MPIE 0.3–0.6 % from nec2c at 41 segments, the Hallén
  correction 3.0–5.3 %. BL-IMPR-015 is closed on these numbers, its DCIM port
  rejected: DCIM was ~7 % from the exact kernel the MPIE already uses, to save
  part of a ground overhead of 0.15–0.34 s per frequency. (#548)

### Changed

- **The low-ground warning names `--solver mpie` first.** Below ~0.1 λ over a finite
  ground the warning named only `--ground-solver sommerfeld`, a feedpoint-only
  correction 3–5 % from nec2c GN 2. It now names the MPIE, which puts the surface
  wave into the solve and is ~0.5 % from nec2c, wherever that is measured — one feed
  on one unbranched wire, straight or bent — and the correction where it applies. The
  GUI's single solve and sweep both name its MPIE setting; `sweep --resonance` names
  neither, since its search runs Hallén. A low vertical dipole joins the near-ground
  gate. (#554)

### Fixed

- **`--solver mpie` over ground solves stacked and side-by-side parallel wires
  correctly** (FND-223). Parallel wires not on one line took the single-wire ground
  path, which ignores their sideways offset: a dipole stacked above another read
  56.75 + j87.72 against nec2c's 31.01 + j85.60; it now reads 30.43 + j84.02. A wire
  five wavelengths away no longer moves the answer. Such decks now take the slower
  per-pair ground path. (#553)
- **A geometry caveat no longer offers the MPIE to a run it cannot take** (FND-222):
  the junction, bend and slant caveats named `--solver mpie` to a run with
  `--loads-config`, which the MPIE refuses. (#552)
- **`--hosts` no longer tells the user to add `--solver mpie`** (FND-221), which it
  refuses: it says to run without `--hosts`, as `fnec --solver mpie`. (#550)
- **The `diag:` record names the MPIE's ground model** (FND-220): over a finite
  ground it said `gsolver=rcm`, but the MPIE fills the exact Sommerfeld kernels
  itself. It now says `gsolver=mpie-exact`. (#548)

## [0.21.3] — 2026-10-06 — Every spelling

A standing check that every way of asking fnec the same question gets the same
answer — the parity sweep — and the three defects it and its reviews found on the
way (FND-216, FND-217, FND-218), plus a re-measured GPU crossover (FND-219) for the
host's new card. The findings ledger went from 213 / 0 open to **219 / 0 open**.

### Added

- **The parity sweep** (`apps/nec-cli/tests/parity_sweep.rs`): a standing check for the
  audit's main defect class — a decision keyed on one axis while the run has another.
  582 cells, each running the CLI where two spellings must agree or an identity must
  hold: the same load as an `LD` card and from `--loads-config`; `--exec gpu`/`hybrid`/
  auto against `--exec cpu`; the deck's `FR` against `--sweep-config`; `EX 4` against
  `EX 0`; a deck on PEC against its free-space double; a feed load against its share
  of the gain; the distributed worker against the local CLI; invalid loads refused
  both ways; a shunt network's exact identity; every remedy a caveat names, rerun; a
  sweep point against that frequency alone; Hallén against nec2c references; the MPIE
  and sinusoidal solvers against Hallén at every feed, at two meshes where it matters.
  Every outcome, count and reached decision is pinned in a reviewed manifest.
  Re-introducing fifteen past defects fails it fifteen times; it found FND-216 and
  FND-217. (#540, #541, #542)
- **The `diag:` line records what the run decided**: `route`, `contact`, `drive`,
  `ground`, `gsolver`, `loads`, and the executor of each stage (`solve_exec`,
  `rp_exec`, `nf_exec`).

### Changed

- **Without `--exec`, one frequency point goes to the GPU from 550 segments,
  not 500.** The crossover is the device's start-up against the CPU's N³ solve,
  so it belongs to the card: re-measured on the host's new RTX 2080 Ti (driver
  595.91.07), whose start-up is ≈ 0.35 s against the GTX 1080 Ti's 0.18 s. Every
  10 segments, median of 15: 530 a tie (0.40 s each), 550 the GPU (0.41 s against
  0.45). The first setting of this change, 600 (#538), came from a 50-segment grid
  and kept 540–599-segment runs on the slower CPU, by up to 27 % (FND-219). The
  sweep threshold (550) measured the same on both cards.

### Fixed

- **`sweep --resonance` no longer names a flag it refuses, or repeats itself** (FND-218).
  Its caveats said "re-run with `--solver mpie`", which the subcommand refuses as an
  unknown option, and printed once per probe — 12 copies in an 11-iteration search.
  They now print once, and point at the main command for the MPIE. (#544)
- **The low-ground caveat now names its remedy** (FND-217). An antenna below ~0.1 λ
  over finite ground is warned that its feedpoint impedance lacks the Sommerfeld surface
  wave; on the command line it now adds "re-run with `--ground-solver sommerfeld`" when
  the correction applies to the deck (one feed, no network, one straight wire) — the
  same test the correction itself is gated on, so the advice cannot promise what the
  run would decline. `--hosts`, `sweep --resonance`, the GUI and the Python bindings,
  which cannot ask for the correction, do not name it. (#543)

- **`--exec gpu` printed an amplitude ratio as the pattern's `AXIAL_RATIO`**
  (FND-216): the device kernel returned only the two polarisation intensities, so a
  tilted dipole — linearly polarised everywhere — read 2.22, 2.15, 5.25 … where the
  CPU reads 0. The kernel now returns the complex components and the axial ratio is
  the CPU's Stokes formula. The gains were always right.

- **Debug-build GPU tests loaded the Vulkan validation layer, and the loader
  could crash inside it** (FND-214): wgpu turns validation on in every debug
  build, and with two instances in one process the loader segfaulted in the
  layer (2 of 30 suite loops), killing the test binary. Validation is now opt-in
  with `WGPU_VALIDATION=1`; release builds never enabled it.
- **The G6 Z-fill parity gate re-runs once on a driver fault on a present
  adapter**, as G5 does (FND-190). The host's NVIDIA faults (FND-190) are gone
  after a card and driver change: 0 Xids in 1,890 GPU tests on 595.91.07.

## [0.21.2] — 2026-10-05 — Every axis

A targeted audit of v0.21.1 (FND-199 to FND-213, #525–#536) for the shape of
FND-197/198: a decision keyed on one input source or one dispatch axis while
the run has another. Thirteen confirmed defects, ten of them silent wrong
answers; two on the default path — **gain ignored load losses in free space and
over PEC** (FND-200) and **near fields ignored the ground** (FND-201). All are
fixed but one, rejected with a measurement (FND-212). The findings ledger went
from 198 / 0 open to **213 / 0 open**.

### Fixed

- **`--sweep-config` replaced the deck's `FR` cards, but they still refused
  and described the run** (FND-210). A deck whose `FR` was negative was refused
  although the sweep file supplied a valid frequency and that card never runs,
  and a deck with two `FR` cards was warned that fnec runs at the last card's
  frequency before solving the sweep's. Under `--sweep-config` the pre-solve
  checks now read the list that will run (networks priced at those
  frequencies), and the superseded-`FR` caveat is not printed.

- **`--solver mpie` drove only the first voltage source** (FND-202). A second
  `EX 0`/`EX 5` was dropped while the report still priced it: two parallel
  dipoles 3 m apart, both fed, answered 42.69 + j77.76 and 15.73 − j118.01 Ω
  against nec2c's 145.37 + j34.69 on both — exit 0, in the CLI, the GUI and the
  Python bindings (one shared session). Every delta gap is now in the MPIE's
  excitation vector, each with its own polarity: 144.80 + j34.49 at 21 segments
  per wire and 145.39 + j34.59 at 41, antiphase 12.32 + j52.00 / 12.39 + j53.13
  (nec2c 12.39 + j53.13 / 12.44 + j53.63).
- **`--solver sinusoidal` answered bent, split, junction and loop decks on a
  basis that cannot solve them** (FND-203). It is the plain merged-conductor
  solve, without the conductor paths (FND-121) or the section graph (FND-162),
  so a split-V came back 10.27 − j731.22 Ω where Hallén gives 270.43 + j443.20
  and nec2c 268.56 + j452.26, and a T 4.19 − j1010.07 against nec2c's 107.54 −
  j366.35 — exit 0, its residual check passing. It now refuses those decks by
  name, deciding with the Hallén session's own route; straight wires and
  collinear chains solve as before.
- **A `--loads-config` file was read leniently, and every lenient reading was a
  silent wrong answer** (FND-204, FND-207). A load naming no segment — a wrong
  tag, a reversed range, an out-of-range segment — solved the antenna unloaded,
  where the same load as an `LD` card is refused. A misspelled or missing key
  read as 0, which means "all": `segment = 11` loaded every segment (866.41 −
  j431.27 Ω against the intended 162.97 − j54.38); a float tag loaded every wire;
  a negative one wrapped; a misspelled table read as "no loads" and so also
  slipped past the refusals keyed on loads being given. The file is now checked
  like an `LD` card: one table name, five keys, `tag` and `seg_first` required
  non-negative integers, at least one load, and each load must name a segment.
- **`--exec gpu` printed a free-space radiation pattern over any ground**
  (FND-205). The device's far-field kernel has no image and no reflected field,
  and it ran on every `--exec gpu` deck — although the solve itself correctly
  declined ground decks to the CPU. A vertical dipole over PEC printed −8.62 /
  −2.56 / +0.67 dBi at θ 20/40/60 where the CPU and nec2c give −3.12 / −0.26 /
  −15.04; over GN 2 −13.68 / −7.63 / −4.40 against −5.06 / −1.59 / −2.94; exit 0.
  Over ground the pattern now runs on the CPU, with an `info:` line saying so.
- **`--ground-solver sommerfeld` corrected decks its formula does not cover**
  (FND-206, FND-208). The correction is a one-port reaction over currents along
  one line, but it was applied to every feed of a multi-feed deck (each port got
  the whole structure's reaction: two fed wires 2 m over GN 2 answered 76.29 −
  j65.29 Ω against nec2c's 75.01 − j30.15, where rcm gives 65.39 − j33.57), to
  side-by-side parallel wires (with the along-the-wire kernel for an
  across-the-wire offset), and to network decks (with the network's branch
  current in the antenna's reaction, R 8 % off) — exit 0, and it silenced the
  low-ground warning. These decks now decline, keep the rcm answer and say so;
  a single collinear wire with one feed is corrected as before.
- **The negative-resistance caveat misread loads from `--loads-config`**
  (FND-209). A dipole with a −200 Ω load reports Re Z ≈ −122 Ω — the load's own
  resistance at the feed — and the caveat said the reason was not identified,
  then chose its remedy from the deck's cards: with the load from a loads file
  it said to re-run with `--solver mpie`, which refuses loads files. The caveat
  now reads the run's resolved loads: a negative load is named as the cause, in
  the CLI, the GUI and the Python bindings, and the MPIE is recommended only to
  a run it would take.

- **A distributed worker asked for `exec: gpu` solved a collinear split on the
  wrong basis** (FND-199). It handed the device the raw per-card grouping, which
  the device declined on every split, and its fallback was a plain Hallén solve
  on that same grouping — not the routed solve every other path uses. A 1+9+9+1
  split dipole answered 1032.2 − j3723.8 Ω under `fnec --hosts … --exec gpu`
  against 76.68 + j32.87 under `--exec cpu` and from the CLI (nec2c 79.41 +
  j45.63), with `exec_used: cpu` and no warning. The device now takes the
  merged-conductor grouping the CLI's GPU path uses, and every fallback is the
  routed CPU solve; on this host the device accepts all three splits gated and
  agrees with the CPU to 3e-5 Ω.
- **Gain ignored load losses in free space and over perfect ground** (FND-200).
  The pattern's directivity became gain through the radiation efficiency only
  over a lossy finite ground; free space and PEC were taken as lossless, so a
  lossy `LD` or `--loads-config` load reported its directivity as gain. A λ/2
  dipole with 100 Ω at its feed printed 2.17 dBi against nec2c's −1.20
  (efficiency 45.89 %), exit 0, in the CLI and the GUI. The correction now
  applies over every ground: −1.27 dBi at 21 segments and −1.23 at 41 (nec2c
  −1.20 / −1.18), over PEC −1.31 / −1.28 (nec2c −1.26 / −1.24), and the average
  power gain 0.454 (nec2c 0.458). Lossless decks are unchanged.
- **Near fields ignored the ground** (FND-201). `NE`/`NH` summed the real
  segments' currents only, so over any ground the returned field was missing: a
  vertical dipole over PEC read |Ez| 0.0234 V/m 30 m out where nec2c reads 0.0387
  (−40 %), |Ex| 91 % low 9 m up, and a ground-mounted monopole lost its whole
  image half — exit 0, no warning. Over PEC every segment's image is now summed:
  the dipole is within 5 % of nec2c (the free-space model's own error here is
  ~4 %), and a monopole and a horizontal dipole equal their free-space doubles
  to round-off. Over a finite ground, where the reflected field is not modelled,
  fnec now warns instead of printing the numbers silently.

### Changed

- `solve_current_source_hallen` keeps one contract — a stamped matrix — and
  refuses a junction or loop deck the section graph takes with the new
  `CurrentSourceError::NeedsRoutedSolve`, pointing at `solve_hallen_routed`
  (FND-211). Its graph arm wanted an unstamped matrix and rebuilt the deck's
  loads, so a library caller following the documentation applied loads twice
  on such a deck (the FND-198 defect) and dropped Laplace loads. No frontend
  called it there.

## [0.21.1] — 2026-10-04 — Loads in their place

Three changes since v0.21.0 (#521–#523). **Two silent wrong answers are fixed**,
both in v0.20.0 and v0.21.0: a current source on a loaded junction or loop deck
applied its loads twice (FND-198), and a `--loads-config` load on such a deck lit
by a plane wave was solved 25 % off nec2c with exit 0 (FND-197). With them, the
last receive refusals are lifted: plane waves on wires touching perfect ground,
current sources and TL/NT networks there, and loaded junction, loop and contact
decks lit by a plane wave all solve. The findings ledger went from 196 / 0 open
to **198 / 0 open**.

### Added

- **A plane wave on wires touching perfect ground solves** (FND-170): a
  ground-mounted monopole, or an inverted-L whose foot is on the ground, receives
  instead of being refused. The deck solves on its doubled structure — the wires
  and their mirror images, in free space — lit by the incident field over perfect
  ground. For θ̂ polarization that is exactly the free-space double lit from θ and
  from 180° − θ, which fnec reproduces to round-off (and nec2c to its printed
  digits). Against nec2c, a λ/4 monopole at θ = 45° is 4.64 → 2.70 % off at
  21 → 41 segments (the doubled dipole's own free-space receive level), an
  inverted-L 0.59 → 0.37 %. A receive sweep builds the doubled structure and its
  matrix once per frequency. Still refused, by name: LD loads on such a deck.

- **A current source, and TL/NT networks, on wires touching perfect ground.**
  Both were refused on a ground contact. A current source now drives the doubled
  structure as a gap pair scaled to the impressed current, so its impedance is
  the voltage source's to round-off (a monopole, an inverted-L, a top-hat). Each
  network gets an image between the mirrored ports — the same card, crossed-line
  sign and shunts included — and the contact deck's feed impedance equals an
  independently drawn free-space double's to round-off. Against nec2c, two
  monopoles joined by a TL, a crossed TL or an NT are 1.29 / 1.11 / 0.84 Ω off
  at 21 segments and 0.78 / 0.68 / 0.51 Ω at 41, closer than the same pair
  without the network (2.39 → 1.48 Ω). A current source with a network stays refused, as
  everywhere (FND-123).

### Fixed

- **A current source on a loaded junction or loop deck applied its loads twice**
  (FND-198). The routed solve stamped the loads into the matrix for the plain
  basis, then the section graph added them again as columns: a T with a 100 Ω +
  2 µH load answered 153.73 − j1530.41 Ω under `EX 4` where the voltage source
  gives 85.48 − j1536.34. The graph now builds from the unstamped matrix, and the
  current source prices exactly as the voltage source — with `LD` loads and with
  `--loads-config` ones.
- **A `--loads-config` load on a junction or loop deck lit by a plane wave was
  solved over the wrong form of the load** (FND-197). The same load as an `LD`
  card was refused; through the CLI's Laplace loads it reached a graph system
  built from the plain basis's stamps, 25 % off nec2c on a loaded T, with exit 0.
  The receive plan now owns its matrix: the graph takes the loads as columns of
  its own system, and a loaded deck off the graph solves the plan's own stamped
  copy, never the caller's. Loaded junction and loop decks lit by a plane wave
  solve, `LD` and `--loads-config` alike — a loaded T 0.96 → 0.68 % from nec2c,
  a loaded loop 0.87 → 0.51 % at 21 → 41 per wire — and so do loaded decks
  touching perfect ground.

### Changed

- `plan_hallen_planewave` and `solve_hallen_planewave_routed` take the
  per-segment load diagonal (as `solve_hallen_routed` does); a receive solve
  given none for a deck with `LD` cards refuses rather than solving unloaded.

## [0.21.0] — 2026-10-03 — The wave meets the ground

Nine changes since v0.20.0 (#511–#519). **An incident plane wave over ground
solves** — perfect and finite — with nec2c's ground-reflected wave, where it was
refused. Four defects are fixed: a negative ground conductivity read as a
lossless ground (FND-194), a GPU fault that could hang `--exec gpu` for good
(FND-196), a parallel sweep with no memory bound (FND-187), and a shader construct
Vulkan validation rejects (FND-193, fnec's share). The wgpu diagnostic switches
work. The findings ledger went from 192 findings / 2 open to **196 / 0 open**:
FND-187 fixed; FND-190 (a host NVIDIA driver fault) and the upstream half of
FND-193 deferred with owners; FND-195 rejected on measurement.

### Added

- **An incident plane wave over perfect ground solves** (FND-170). The receive
  forcing now carries the ground-reflected wave as nec2c's `etmns` does — evaluated
  at each segment's mirror point, the mirrored polarization scaled by the
  reflection coefficients — on every receive route: straight wires, bent paths
  and the junction/loop graph, whose corner terms now take the ground images too.
  Against nec2c over `GN 1`, at 21 → 41 segments per wire, a horizontal dipole is
  10.9 → 5.9 % off (55 % before), a vertical dipole 9.8 → 5.4 %, an inverted-V
  8.0 → 4.6 % — each within a point of the same deck's free-space error — and a T
  1.05 → 0.56 %. **Over finite ground** (`GN 0`, `GN 2`) the reflected wave takes
  nec2c's Fresnel coefficients: 3 λ up, the ratio of the current over ground to
  the same deck's free-space current matches nec2c's to 0.27 → 0.16 % in both
  polarizations; at 0.24 λ it is 2.4 % off, which is fnec's finite-ground matrix
  model, not the wave. `--ground-solver sommerfeld` cannot apply to a receive
  solve (it corrects a feedpoint impedance) and now says so instead of passing
  over it. Still refused, by name: a wave from below the ground plane (θ > 90°,
  single or as a receive-sweep row) and wires touching the ground.

- The standard wgpu environment switches now take effect on every GPU route:
  `WGPU_BACKEND` restricts the backend, `WGPU_VALIDATION=1` requests the Vulkan
  validation layer, and `RUST_LOG` prints wgpu's log and the chosen adapter to
  stderr. fnec built its wgpu instance without reading the environment and
  installed no logger, so all three were silently ignored. With them, FND-190's
  GPU Xids were measured at the same rate on Vulkan only, GL only (which runs no
  shader) and both, and the first validation run found FND-193 (naga 29 emits
  SPIR-V the validation layer rejects; not the Xid cause).

### Fixed

- **A parallel CPU sweep's memory is budgeted** (FND-187). Each point in flight
  holds its own matrices — measured 3.0–6.5 × 16·N² bytes depending on the solver
  — and the sweep ran one point per core with no bound: about 14 GB for a
  3001-segment deck on 24 cores. The points in flight are now capped at half of
  the memory the host and the process's cgroup leave available, the cap is said
  in an `info:` line, and `FNEC_SWEEP_MEMORY_BUDGET_MB` sets it explicitly.

- **One of the three shader constructs Vulkan validation rejected is gone**
  (FND-193). The Z-matrix fill's Gauss–Legendre tables were constant arrays,
  which naga copies into a local variable with a layout decoration the spec
  forbids; they are vectors now, with the same values. The two that remain are
  workgroup arrays, which need naga's own fix (gfx-rs/wgpu PR #9295); a strict
  driver that misread them would fail fnec's residual check and fall back to
  the CPU.

- **A GPU fault the driver did not report could hang `fnec --exec gpu` for good**
  (FND-196). Every device readback waited without a limit; on this NVIDIA host an
  exception on the compute channel left the work's fence unsignalled with no
  lost-device error, and the process slept in the driver indefinitely — about one
  run in 300. A readback now waits at most 120 s (the largest device solve takes
  about 1.3 s), then drops the GPU context, falls back to the CPU and says why.

- **A `GN` card with a negative conductivity solved over the wrong ground**
  (FND-194). NEC reads a negative `SIG` as the imaginary part of the relative
  permittivity itself (εc = εr − j·|SIG|): nec2c takes `GN 2 0 0 0 13 -5` at
  14.2 MHz as 3.95 mS/m. fnec clamped it to σ = 0 in the matrix — the lossless
  ground's answer, 70.59 − j26.56 Ω instead of 72.51 − j26.71 Ω on a dipole 5 m
  up — and used it with the sign flipped in the far field. One function now
  turns a ground card into its complex permittivity, and the matrix, the far
  field and the incident plane wave all take it from there.

## [0.20.0] — 2026-10-02 — Every wire sees the others

Twenty-six changes since v0.19.0 (#483–#509). **Hallén now couples every
non-parallel pair of wires, ground images included**: a 45° dipole over ground
went from its free-space value (7.3 % off nec2c) to 2.9 %, an inverted-V over
ground from 13 % to 4.7 %, and a wire crossing another carries current where it
carried none. **Junctions and loops are solved, not warned about** (FND-162,
complete): a T, Y or loop deck — with loads, on perfect ground, driven by a current
source, with TL/NT networks or lit by a plane wave — converges on nec2c, where it
was garbage (a stem-fed Y: −1.83 − j1673 Ω against 23.66 − j1756). A T drawn with
its stem on a bar joint is now a T (FND-192, it was two unconnected wires). Where
fnec and nec2c take different junction conditions (an H-shaped deck, 12 %) the
difference is documented and gated (FND-191). The plane-wave receive solve
models a bend. **One rule decides what is straight**, so a wire split with
rounded coordinates (0.32 − j930 Ω) and a stepped-radius element (−7.3 − j1147 Ω)
now solve. What fnec still cannot answer is refused, with the reason named. The
**GPU-resident solve is rebuilt** — it returned garbage on NVIDIA hardware — and is
now 11× the CPU at 1001 segments; without `--exec`, fnec picks the GPU for a large
enough deck, and a CPU sweep solves its points in parallel. Release assets are
built in a pinned container. The findings ledger went from 167 findings / 0 open
to **192 / 2 open**: FND-187 (a sweep's memory has no budget) and FND-190 (a host
NVIDIA driver fault, handled by falling back to the CPU).

### Added

- **A plane wave on a junction or loop deck solves (FND-162 stage 5).** The receive
  solve refused T, Y and loop decks; the wave is now a gap on every segment of the
  section-graph system, built once per frequency and reused for every incidence
  direction. A 1 λ loop and a T converge on nec2c's current table within 0.6 % at 41
  segments per wire. With this, every junction and loop deck either solves or is
  refused with its reason named.
- **TL and NT networks on a junction or loop deck solve (FND-162 stage 5).** A
  quad's phasing line, or a line across a Y, used to keep the deck on the
  unreliable per-wire fallback. They are superposed over the section-graph solve,
  as on every other deck: two 1 λ loops fed through a 50 Ω phasing line converge
  on nec2c 1.54 → 0.83 %.
- **A current source (EX 4) on a junction or loop deck solves (FND-162 stage 5).**
  It was refused as an unsupported topology. A current source is the voltage solve
  scaled to its impressed current, so it takes the same section-graph solve, loads
  included; its `Z = V/i0` equals the voltage-gap impedance at the same segment.
- **Junction and loop decks touching perfect ground solve (FND-162 stage 5).** A
  folded monopole (grounded at both legs) and a top-hat monopole were refused
  ("cannot represent"); doubled by their images they are section graphs. The
  folded monopole converges on nec2c 0.73 → 0.49 %. A top-hat monopole is 12 % from
  nec2c — a junction-condition difference (FND-191, below), not an error: fnec's
  MPIE agrees with it within 0.6 %.
- **FND-191, a documented difference from nec2c.** Where a stem meets charged hats
  at both ends (an H, a grounded top-hat, a double-Y), fnec's equal-potential
  junction condition and NEC-2's Wu–King condition converge to answers 12–20 %
  apart; on T, Y and T-dipole decks they agree within 2 %. fnec keeps its condition
  (the maintainer's decision, with the ablation evidence in the ledger).
- **Loaded junction and loop decks solve on the section graph (FND-162 stage 5).**
  A T, Y or loop with `LD` loads (a trap, a loading coil) fell back to the per-wire
  basis, unreliable and warned. A load is now a column of the graph system — the
  gap its own current drives — and these decks converge on nec2c like the unloaded
  ones: a 1 λ loop with 100 Ω + 2 µH beside a corner 2.05 → 1.43 % at 21 → 41
  segments per side, a loaded Y 1.67 → 0.73 %.
- **Hallén solves T/Y junctions and closed loops (FND-162 stages 2 and 3).** A
  junction where three or more wires meet, and a conductor with no free end, fell
  back to one term per wire with pairwise junction rows: a stem-fed Y answered
  −1.83 − j1673 Ω against nec2c's 23.66 − j1756, a 1 λ square loop ≈ 17 − j1163
  against 111.01 − j146.27, both behind a warning. They are now solved on a
  section graph — every straight section with its own constants, each node closed
  by Kirchhoff's current law and equal potential with the corner term — and
  converge on nec2c: the Y 1.68 → 0.74 % and the loop 1.05 → 0.57 % at 21 → 41
  segments per wire, a T fed on its node 7.0 → 4.1 %, the loop over perfect ground
  0.81 → 0.44 %. Every frontend takes it, and the topology and junction-feed
  warnings no longer fire for these decks. The graph takes voltage-driven decks
  without loads or networks, clear of ground contact, whose straight runs are at
  least two segments; anything else keeps the fallback and its warning. The
  `dipole-loaded` corpus case moves 12.92 − j893.25 → 13.10 − j889.05 (its
  top-hat loop now takes the graph; it converges on nec2c 0.78 → 0.17 %).

### Changed

- **A junction or loop deck fnec's junction solve refuses now says what to change.**
  The topology warning ends with the place and the edit — "the straight run at tag
  2 segment 1 is one segment long; give it at least two segments". One-segment runs stay
  refused: carrying the current unchanged across one was measured and stayed
  10.5 % off nec2c at 81 segments (a folded dipole's jumpers; two-segment jumpers
  converge to 0.9 %).
- **`--exec hybrid` runs a real GPU lane beside the CPU pool.** Its "GPU-candidate
  lane" was a stub that sent every point back to the CPU with a warning. Now one
  thread solves points on the GPU while the CPU workers solve the rest, all taking
  the next point from one counter; each point's `exec=` says which, and a lost
  device (FND-190) stops the lane rather than failing points. It pays on long
  sweeps: 200 points of 601 segments 14.9 s against 17.2 s on the GPU alone and
  29.5 s on the CPU. It does not on short ones — 24 points of 801 segments took
  10.3 s against 3.8 s on the GPU, because every CPU worker takes a point at once —
  so the automatic pick never chooses it. The per-frequency dispatch seam and its
  warning are removed, and `exec=` under `hybrid` names `cpu` or `gpu`.
- **The GPU solve is about three times faster on large decks.** Its triangular
  solves ran in a single GPU invocation, three times per solve (0.73 s each at
  2048 unknowns); they now take one dispatch per column. A 2049-segment dipole
  solves in 1.3 s on a GTX 1080 Ti (was 3.5 s; the CPU takes 69 s), 3001 segments
  in 2.8 s (was 7.6 s), within 0.0015 Ω of the CPU. The automatic pick follows the
  new crossover: 500 segments for one frequency (was 600), 550 for a sweep (was 800).
- **Without `--exec`, fnec picks the GPU for a large enough deck.** A free-space,
  voltage-driven Hallén deck on the plain basis, with no loads or networks, goes to
  the GPU at 500 segments or more for one frequency (601 segments: 0.27 s against
  the CPU's 0.52 s) and 550 or more for a sweep (24 points of 701 segments: 2.9 s
  against 6.8 s), when a hardware GPU is present; everything else, and every
  distributed run, stays on the CPU. One `info: exec auto:` line names the choice
  and why. The device solve is f32 and within 2 Ω of the CPU (≤ 0.002 Ω measured),
  so its last digits differ; `--exec cpu` gives the CPU's. The pick no longer
  chooses `hybrid` for every multi-point run.
- **`exec=` says what ran.** It read `gpu(cpu-fallback)` on every point of
  `--exec gpu`, including the ones the device solved; it now reads `gpu` there, and
  a GPU sweep reports how many of its points the device solved. The small-deck
  "slower than the CPU" warning fires only below the crossover, and once per run
  instead of once per sweep point.
- **A CPU frequency sweep solves its points in parallel.** `--exec cpu` (the
  default) took them one at a time, and `--exec hybrid` ran half of them in
  parallel and then its GPU-candidate half one at a time on a single thread.
  24 points of a 601-segment dipole: 12.2 s on `cpu` and 7.1 s on `hybrid`, now
  3.7 s on either (301 segments: 1.75 s → 0.18 s). The report is unchanged, byte
  for byte; per-point warnings on stderr arrive in completion order.
  `RAYON_NUM_THREADS` bounds the parallelism, and with it memory (FND-187).

### Fixed

- **A T drawn with its stem standing on a bar joint is a T (FND-192).** NEC connects
  coincident segment ends wherever they are; fnec connected only wire ends, so the
  common way of drawing a T — a bar plus a stem ending on one of its joints — was
  solved as two unconnected wires, silently: 12.3 − j1123 Ω where nec2c gives
  23.0 − j66.9. Two wires crossing at a shared joint were likewise unconnected.
  Both are now connections for every solve route; the T converges on nec2c (1.7 %
  at 41 segments) and equals the same T drawn as two halves.
- **`--exec gpu` no longer crashes at 2048 segments, and takes decks past 1024
  (FND-188, FND-189).** The Z-matrix fill dispatched N²/64 workgroups in one
  dimension and panicked past the 65 535 limit (exit 101) on every free-space
  deck of 2048 segments or more; the dense solve declined above 1024 unknowns,
  silently. Dispatches are now 2-D grids, and the only size limit is the
  device's storage binding (16 384 unknowns on a GTX 1080 Ti). A 2049-segment
  dipole solves in 3.5 s on the device against 69 s on the CPU, 3001 segments in
  7.6 s against 248 s, within 0.002 Ω of the CPU.
- **Concurrent first use of the GPU crashed the process (FND-186).** Four threads
  creating wgpu instances at once segfaulted on an NVIDIA driver, which is how a
  `nec_accel` unit test failed intermittently with its name lost. Every wgpu
  instance, adapter and device is now created under one lock, the shared device
  is built once, and a failed device request prints the driver's reason.

- **The GPU-resident solve is correct on NVIDIA GPUs, and faster than the CPU on
  large decks (FND-185).** It ran in one workgroup and handed its matrix between
  invocations through storage buffers; on an NVIDIA GTX 1080 Ti a write was not
  visible to the other invocations after the barrier, and the solve returned
  garbage (every answer fell back to the CPU, so none was wrong). It is rebuilt
  with every hand-off at a dispatch boundary and factors the system directly:
  residual 2e-7 to 1.2e-6 on that card, within 0.0003 Ω of the CPU up to 1001
  segments, and 5x faster than the CPU at 1001 segments (0.90 s against 4.56 s).
  The `--exec gpu` warning now says where it loses and where it wins. (#497)

- **The host-wide build lock no longer deadlocks on a nested take (FND-184).**
  A shell that took the lock and then ran `scripts/check-all.sh` waited on its own
  parent forever, and every other project's build queued behind it. The helper
  now reuses the lock its process tree already holds (the inherited fd 9); an
  unrelated process still waits. A committed self-test covers both. (#496)

- **Hallén couples non-parallel wires and sees a slanted wire's ground image
  (FND-162 stage 4, FND-171, FND-174).** The tangential kernel couples two
  segments through the cosine of the angle between them and dropped the part of
  `∇·A` a non-parallel source adds. So perpendicular wires did not couple at all, a
  45° dipole over ground solved to its free-space value, and an inverted-V over
  ground drifted from nec2c as the mesh was refined. The corner term of #481 needs
  no shared node, so it now takes every non-parallel source, images included,
  and straight conductors take the path basis when they need it. Against nec2c at
  two meshes, converging: the 45° dipole 2.9 %, the inverted-V 4.7 %, the crossing
  wire 6.2 % (was zero). Integration near a source's endpoint now refines there,
  which keeps a crossing 5 cm apart antisymmetric. Decks of parallel, horizontal
  or vertical wires are unchanged; the corpus does not move. (#495)

- **An SSH host that cannot be reached no longer counts as a worker the task
  killed (FND-176).** Each such host spent one of the task's two strikes, so two
  unreachable hosts failed a healthy task with live workers untried. `ssh` exits
  255 when it fails itself, and that is now reported as unreachable; a remote
  worker that dies still counts. (#493)

- **Six smaller findings from the 2026-09-28 review (FND-178 to FND-183).** A
  receive deck under `--hosts` is refused before any host is dialled. The
  bent-conductor caveat judges the segments the solve runs on, so a base doubled
  by its ground image no longer warns falsely. The GUI and `fnec_py` refuse
  before building the excitation, so a deck with two faults names the same one
  on every frontend. A bad `--hosts` path is reported even for an undriven deck.
  `build-release-assets.sh` refuses a tmpfs or a foreign non-empty `--out`
  before deleting anything. The release doc's notes snippet takes its version
  from `$V`. (#492)

- **The corpus provenance check sees a re-pin within the current release
  (FND-177).** It compared only each case's version stamp, so a stored value
  changed within the release under development passed with its old stamp. Each
  case now carries a fingerprint of its own data, and the check fails when the
  data no longer matches it; a committed self-test covers the case. (#491)

- **A slanted wire over ground is warned about (FND-171).** Hallén couples a
  segment to another through the cosine of the angle between them, and a wire
  slanted near 45° is almost perpendicular to its own ground image: a 45° dipole
  10 m over perfect ground solved to the free-space value, to every digit, and
  drifts further from nec2c as the mesh is refined (7.5 % at 45°, 13.5 % at 30°).
  Every frontend warned for a wire 15–75° from horizontal that stands clear of
  the ground, and pointed to `--solver mpie` (#490). Since #495 such a wire is
  modelled, and the warning fires only where a straight run one segment long
  sends the layout back to one term per path.

- **`fnec sweep --resonance` refuses what every other frontend refuses
  (FND-173).** Its probe called none of the shared refusals: an unsupported `LD`
  solved without the load and reported convergence, a negative frequency
  converged, and crossing wires solved. It now runs `pre_solve_error` on every
  substituted deck and prints the geometry caveats once. (#489)

- **One rule decides whether two wire cards form one straight conductor
  (FND-172, FND-175).** The collinear merge and the path classifier each had
  their own, and a wire between them solved to garbage, silently: two cards with a
  2.7e-5 rad kink from 4-decimal coordinates gave 0.32 − j930 Ω (nec2c
  119.8 − j71.1), and a stepped-radius element −7.35 − j1181. Both now solve on
  the conductor-path basis: the kinked wire equals the one-card wire, and the
  stepped element is 4.3 % from nec2c and converging. (#488)

- **An incident plane wave over ground is refused (FND-170).** The receive
  forcing has no ground-reflected wave, so over ground its induced currents were
  wrong, silently: 55 % off nec2c on a straight dipole over perfect ground. No
  solver here models the reflected wave, so every frontend now refuses the deck and
  says to remove the `GN` card to solve in free space. (#486)

- **The plane-wave receive solve models a bend (FND-162).** It kept one
  homogeneous term per path, on the belief that its forcing jumps at a bend. The
  forcing is a sum of delta-gap feeds and smooth at every node, so the receive
  solve now uses the driven solve's section layout, bend rows and corner term.
  Induced currents against nec2c at two meshes each: a 90° L from 106–122 % off
  to 6.3 % / 3.6 %, the same L with one arm unlit 3.3 %, a two-bend U 1.1 %, an
  inverted-V 1.1 %. The receive-pattern sweep plans the layout once per geometry,
  so a 2701-direction pattern takes 10 s, not 264 s. The bent-conductor warning
  now fires only where a bend is still unmodelled — a straight run one segment
  long — for every drive (about 26 % off). The reciprocity test now checks the
  absolute receive level from the transmit impedance; its angle spread alone had
  passed with the bend unmodelled. (#485)

- **`fnec --version` and `fnec --help` answer (FND-169).** Both were "unknown
  option": exit 2, with the usage on stderr, whose first line `fnec <version>`
  read like a version report. `--version`/`-V` now print `fnec <version>` on
  stdout and exit 0; `--help`/`-h` print the version and usage on stdout and
  exit 0. (#484)

- **Release assets are built in a pinned manylinux container and refused if
  their glibc floor rises (FND-168).** A host build ties each asset to the
  host's glibc. 0.19.0's `sinh`/`cosh` calls would have made the wheel need
  glibc 2.44, and the binaries had drifted 2.43 → 2.44 unnoticed.
  `scripts/build-release-assets.sh` builds all four assets in the container
  (binaries need 2.16, the wheel 2.14, same answers to the digit), and
  `scripts/check-asset-platform.py` refuses anything above the committed 2.17
  floor. Procedure: `docs/release-process.md`. (#483)

## [0.19.0] — 2026-09-27 — One answer, however the deck is written

Thirty changes since v0.18.0 (#451–#481). **The Hallén solver's answers
moved onto nec2c's**: a λ/2 dipole went from 74.24 + j13.90 Ω to 78.83 + j42.43
(nec2c 79.35 + j46.22), after four fixes to how it models a wire's ends, its
asymmetric currents, mixed segment lengths and its own regularisation
(FND-156/158/159/164). An inverted-V written end-to-start, the usual spelling,
went from −24.1 − j1321.3 Ω to 83.8 + j189.0 (FND-167), and Hallén now models
a bend, converging on nec2c with the mesh (FND-162). Wires standing on
perfect ground now solve (FND-082), the Python bindings answer receive decks,
and what fnec still cannot model — plane-wave receive on a bent conductor, unusable loads,
the unvalidated pulse bases — is now refused or warned about by name.

The findings ledger went from 149 findings / 33 open to **167 / 0 open**, one of
them (FND-162) deferred for its remaining stages — junctions of degree three or
more, loops, perpendicular coupling and plane-wave receive on a bend — with the
bend itself fixed. Every value quoted below and in the release notes was re-measured
at the release commit.


### Added

- **`fnec_py.solve_currents_deck_str`** returns the per-segment currents of a deck
  at its first frequency, and is the Python route for a **plane-wave receive
  deck** (FND-108), which the impedance functions cannot answer. It shares the
  impedance functions' solve, and is gated against nec2c's induced currents. (#466)

### Removed

- **`nec_worker::ResultCache` and `cache_key`, the result-cache contract tests,
  and the `sha2` dependency (FND-155).** The distributed result cache was
  designed and documented but never called: no sweep ever reused a result. The
  maintainer chose to remove it rather than build it; PH6-CHK-007 is withdrawn
  and `distributed-execution-design.md` §5 now says so. (#467)
- **Dead public API with no caller anywhere:** `WorkerPool::new_ssh` (FND-073),
  `ExcitationKind::is_voltage_source` (FND-074; `feedpoint_role` is the
  classification every caller uses), and the GUI's `sweep_deck_path` and
  `MeshData::segment_count` (FND-075). (#468)
- **The tolerance parameter of `nec_solver::detect_wire_junctions` (FND-079).**
  Every caller passed the same `1e-6`, as a bare literal at most of them; the
  function now reads `JUNCTION_TOL_M` itself, so no caller can pass another. (#468)

- **`nec_worker::Capability::assignment_weight`**, the code form of a capacity
  weighting scheme that was designed and never built (FND-104). It had no caller
  outside its own tests. (#454)

### Security

- **`--hosts` now verifies worker SSH host keys (FND-154).** Every controller
  `ssh` passes `StrictHostKeyChecking=accept-new` with the user's own
  `~/.ssh/known_hosts`, replacing `StrictHostKeyChecking=no` and
  `UserKnownHostsFile=/dev/null`: a never-seen worker still connects (its key is
  recorded), and a worker whose key has changed is refused rather than trusted.
  **Upgrade note:** a worker reinstalled with a new host key fails with "Host key
  verification failed" until `ssh-keygen -R <host>` removes the old entry. The
  four hand-copied option lists are now one. (#467)

- **`docs/worker-deployment.md` now states that `--hosts` connects with SSH
  host-key verification disabled** (`StrictHostKeyChecking=no`,
  `UserKnownHostsFile=/dev/null`). Before, its SSH-options table left both options
  out, and its Security Notes did not mention host keys. The behaviour itself is
  unchanged and recorded as FND-154: turning verification on would change how
  every existing cluster first connects. Run `--hosts` only on a network you
  control. (#467)

### Fixed

- **A bent conductor under plane-wave receive is warned about (FND-162).** Hallén
  had no bend condition, and every bent deck was solved without one, silently: a 90°
  L came out 40 % off in R. The driven solve now models the bend (next entry); the
  plane-wave receive solve does not yet (~55 % off at an L's corner), and for those
  decks every frontend warns, with the measured error, and points to `--solver mpie`.
  The GUI and the Python bindings reach it too: `validate::diagnose` calls the
  shared caveat producer instead of keeping its own list. (#479, #481)

- **Hallén models a bend (FND-162, stage 1b).** A bent conductor's driven solve
  was up to 57 % off nec2c: Hallén's rows held the tangential potential only, and
  at a corner the contribution of the other, non-parallel section was missing.
  Each straight section now carries its own homogeneous term; every bend gets a
  current-continuity row and an equal-potential row; and the corner term enters
  the matrix. Measured against nec2c at two meshes each, converging: a 90° L
  3.1 %, a two-bend U and a Z about 1 %, an inverted-V fed away from its apex
  5.0 %, the corpus split-V 1.8 % (was 28 %). Every bent deck's impedance moves;
  the corpus is re-pinned, with the split-V's nec2c band tightened from 30 % to
  3 %. The bent-conductor caveat now fires only for plane-wave receive decks,
  whose solve does not model the bend yet. Details: `docs/hallen-bends.md`. (#481)

- **A bent chain written end-to-start is solved on the conductor-path basis
  (FND-167).** The route counted a path as "trivial" (straight) when its segments
  were forward and contiguous, without checking that they were straight, so the
  usual way to write an inverted-V took the per-wire basis with a pairwise
  junction row: −20.9 − j1274.6 Ω, where nec2c and the same antenna written
  start-to-start give 86.8 + j197.2. It now equals the start-to-start form
  exactly. Bent decks fed off the apex, and L shapes, move from garbage to finite
  but are still well off nec2c (FND-162). (#478, #479)

- **The per-file integration table in the test catalog is checked (FND-143).**
  `check-test-catalog-counts.py` maps each test binary to its source file through
  cargo's JSON build messages and requires one row per file with its measured
  count. It found 18 wrong rows and 36 files with no row; the table is
  regenerated. (#477)

- **Gate G5 measures something (FND-165).** It timed two whole `fnec`
  processes and skipped whenever stderr carried one of three strings, two of
  which every `--exec gpu` run prints, so it skipped everywhere and never
  enforced. It now times what its documentation always named — the GPU RP
  far-field kernel against the CPU far-field, in-process, device started once —
  and skips only without a hardware adapter. Measured on an AMD Renoir:
  5.7 ms against 460 ms (debug build). (#476)

- **A release cannot be tagged with a stale SBOM (FND-068).**
  `scripts/check-sbom-version.py` requires every workspace member in
  `SBOM.spdx.json` at the workspace version; the release workflow runs it on the
  tree it tags, and CI and `check-all.sh` run it on every change. The eight CI
  jobs are now required status checks on `main`. (#469, #475)

- **A T/Y-junction deck is no longer solved on the GPU with the pairwise
  junction rows (FND-166).** Such decks route to the plain basis, and the GPU
  gates in the CLI and the worker asked only whether the path basis was needed,
  so `--exec gpu` on a deck of 16 or more segments sent them to the device. The
  route now records the unsupported topology, and one method,
  `HallenRoute::gpu_resident_supported`, answers for both gates. (#474)

- **A corpus re-pin merged on a later day than its branch commit no longer turns
  `main` red (FND-160).** The provenance freshness check compared each case's
  `last_produced_on` date, which a squash-merge changes without changing the data.
  It now compares the version (which survives the squash) and only requires a date
  to be present; the date is still written. (#467)
- **A GPU gate can no longer pass a broken device solve as "no GPU, skipped"
  (FND-163).** `nec_accel::solve_hallen_gpu_resident` returns `GpuSolveDeclined`
  (`NoAdapter`, `DeviceFailed`, `OutOfClass`, `NotConverged`) instead of `None`
  for all four, and every GPU test skips only on `NoAdapter` — and only on a host
  without a hardware adapter (`nec_accel::hardware_adapter_present`). The Z-fill,
  microbenchmark, RP and worker GPU tests apply the same rule, and the CLI and
  worker GPU tests now fail when a GPU host answered from the CPU fallback. (#462, #468)
- **The worker's GPU path asks for a delta-gap drive, as the CLI's does
  (FND-147).** It excluded only current sources. (#468)
- **One `nec_accel::MIN_GPU_RESIDENT_SEGS` for the CLI and the worker (FND-078)**,
  with its (absent) provenance stated; the PH7-CHK-003 doc named the Z-fill
  path's threshold of 128, which the resident path never used. (#468)
- **`cargo test -p nec_accel` compiles (FND-144).** Its GPU tests need the
  `wgpu` feature, which only a workspace run turned on; the crate's tests now
  enable it themselves. (#468)
- **`scripts/check-all.sh` runs what CI runs (FND-066):** `cargo audit`,
  `cargo deny`, the bindings pytest (a scratch venv under `target/` and the
  cargo-built library, no maturin needed), the test-catalog count check and the
  version-bump docs check, plus CI's coverage gate behind `--coverage`. (#469)
- **One `Cargo.toml` version parser for the scripts (FND-067, FND-068).**
  `derive-corpus-provenance.py` and `check-version-bump-docs.sh` took the first
  `version` line and split on quotes; both, and `check-release-tags.py`, now use
  `scripts/cargo_version.py` (`tomllib`). (#469, #475)
- **A CLI sweep reports negative feedpoint resistance once, not once per point
  (FND-069).** A 50-point sweep over a junctioned deck printed 50 lines, each
  with its own `Re Z`; the GUI and `fnec_py` already aggregated through the
  shared producer. The local and the distributed sweep now print one line
  ("N of M sweep points …"); a single frequency keeps the per-point sentence. (#471)
- **A bad `--hosts` path is reported even when the deck is refused too
  (FND-150).** The hosts file is now read with `--sweep-config`, before any
  deck-level refusal; a deck with no frequency used to end the run first, so the
  missing file was never mentioned. (#471)
- **`corpus/dipole-gm-nrpt2-freesp.nec` is gated (FND-139).** The GM `NRPT = 2`
  test built the same cards inline, so the corpus deck — which records the nec2c
  capture — was checked by nothing; the test now reads the deck. (#471)
- **The GUI's file dialogs no longer freeze it (FND-071).** Open deck, Open vars
  and Save as… used blocking dialogs inside the update loop; they are async now,
  run as tasks, and Save as… writes the document as it was when chosen. (#472)

- **The GUI saves a deck atomically (FND-152).** Both Save and Save as… wrote
  with a truncate-then-write, so an interrupted save left a partial deck. They
  now write a temporary file beside the deck and rename it over, keeping the
  deck's permissions and writing through a symlink. (#472)
- **The GUI no longer saves over a `--vars` template (FND-153).** A deck loaded
  through a vars file holds the substituted values, and Save wrote them over the
  template's `$VARIABLES`. Save is refused for such a document, with the reason;
  Save as… writes the instantiated deck to another file. (#472)
- **An editor edit that fails validation still retires the viewport's pending
  solves (FND-141).** They were retired only when the edit rendered, so a
  currents, pattern or geometry result in flight across a half-typed coordinate
  landed on the edited document. (#472)
- **The GUI's caveat strip describes the deck that was solved (FND-072).** Solve,
  Pattern, Currents and Sweep read the deck once and feed the same text to the
  caveats, which were a second, independent read; Apply+Solve's caveats now come
  from the edited document rather than the file on disk. (#472)
- **A same-tag `GM` copy is numbered, addressed and solved as nec2c does it
  (FND-135).** Its segments restarted at 1, so an `EX`/`LD`/`NT`/`PT` naming the
  copy (e.g. tag 1 segment 77 on a 51-segment wire copied once) reached the
  original or nothing; and a run of one tag was one wire however far apart, so a
  translated copy was solved as one conductor with the original. Segment numbers
  within a tag now count its occurrences (nec2c's `isegno`), and a wire also ends
  where the next segment does not start at its end. A dipole and its same-tag
  copy fed at segment 77 now equal the same pair written as two tags, to 1e-9,
  and nec2c's 44.055 + j79.902 Ω. (#473)
- **The Hallén solve's regularisation no longer biases the answer (FND-164).**
  Its normal equations added an absolute `λ = 1e-8`; measured against the λ → 0
  limit, that moved a 2 cm dipole's R by 4.7 %, a coupled pair by 0.25 % and a
  λ/2 dipole by 0.009 Ω. The five solvers now share one routine that equilibrates
  the columns and adds a relative 1e-12, which sits at the limit on every deck
  measured. Every Hallén impedance moves by the bias it carried. (#473)

- **The Hallén free-end rows use true segment lengths (FND-159).** The
  extrapolation weights assumed the end segment and its neighbour were equally
  long. That is exact within one `GW`, but not for a collinear chain whose end is
  a one-segment `GW` of a different length. A 0.78 m end segment beside 0.2 m
  segments put the reactance 26 Ω off: 75.11 + j19.58 against nec2c's
  79.34 + j45.73. It now reads 78.13 + j40.07. The Z-matrix carries the lengths
  from assembly. (#465)

- **`--solver mpie` is now accurate: its self and adjacent terms were
  under-integrated (FND-157).** A 6-point Gauss rule cannot resolve the reduced
  kernel's peak, whose width is the wire radius (1 mm on a 200 mm segment). The
  static `1/R` part is now subtracted and integrated exactly; only the smooth
  remainder is integrated numerically. Against nec2c:
  - dipole: 74.4 → **78.9** Ω (79.1);
  - 5-element Yagi: 43.5 → **8.20 + j55.78** Ω (8.17 + j56.54);
  - Y-junction: −j322 → **65.4 − j61.6** Ω (67.2 − j63.0);
  - horizontal dipole over GN2: 73.9 → **77.6** Ω (77.6). (#464)

  The Python oracle several MPIE tests pinned against used the same 6-point
  rule and agreed with the defect; those tests now use nec2c. A term-by-term
  brute-force quadrature test guards the exact integrals.

- **Wires standing on perfect ground are solved: the ground-mounted monopole
  works (FND-082).** A wire touching z = 0 over `GN 1` used to be refused as
  "buried". It is now solved by explicit images. Over PEC the problem is exactly
  free space with the geometry mirrored, and the wire and its image meet at the
  base, so current flows through it. A λ/4 monopole gives 39.30 + j21.38 Ω
  against nec2c's 39.58 + j23.21, and equals the explicitly doubled free-space
  deck to rounding. A wire in the ground plane, below it, grounded at both ends,
  or sharing a ground point with another wire is refused, as is contact with
  finite ground, where there is no trustworthy model (nec2c answers 179 − j261 Ω
  for a λ/4 vertical). Hallén only, with voltage sources. (#463)

- **Hallén now carries both homogeneous solutions, cos(k·s) and sin(k·s)
  (FND-158). Every answer with an asymmetric current changes.** It carried the
  cos term alone, which is exact only when the current is symmetric about the
  conductor's midpoint: a centre-fed isolated dipole, or a symmetric array.
  Everything else was a least-squares compromise. Measured against nec2c:
  - a 0.55 λ wire fed off-centre: 324 → **370** Ω (nec2c 367);
  - a vertical dipole over perfect ground: 113.6 → **102.5** Ω (103.2);
  - a dipole beside an axially offset parasitic: **459 → 27.3** Ω (25.5). (#462)

  Both columns are now in the plain, conductor-path, sinusoidal and
  current-source solves, and in the GPU-resident shader. Wires touching a
  junction keep cos only: they need junction conditions fnec does not yet
  impose (FND-162), and they already warn and recommend `--solver mpie`. The
  default ground model (reflection coefficient) now reads 92.7 Ω on the
  near-ground vertical dipole, against nec2c's Sommerfeld 97.3;
  `--ground-solver sommerfeld` gives 96.6. The earlier 97.2 was two errors
  cancelling.

- **`TL` and `NT` are solved as networks across the port gaps (FND-123).**
  Before, they were stamped as series impedances into the dimensionless Hallén
  matrix, which left them effectively inert. Two dipoles 1 m apart, linked by a
  50 Ω, 0.1 m line between the feeds:
  - nec2c gives **84.83 + j31.13 Ω**;
  - fnec now gives **84.05 + j28.65 Ω**;
  - the old stamp moved the feed by only 0.37 Ω. (#458)

  A driven port feeds its network in parallel, so the input impedance and power
  include the network branch, as nec2c's do. Networks run on `--solver hallen`
  with voltage sources; other solvers and drives are refused rather than
  approximated. Every `TL`/`NT` corpus row moved, and four now carry nec2c
  gates.

- **`LD` loads are now correct on `--solver sinusoidal`, `pulse` and
  `continuity` (FND-124).** These three bases added the load in ohms to the
  matrix diagonal, which is the wrong scaling for all of them. A 1050 Ω load at
  the feed raised Z_in by +7348 + j1416 Ω on sinusoidal, and by −4592 Ω on pulse
  and continuity. Each basis now takes the load in its own derived form:
  - Sinusoidal uses the Hallén load columns, stamped before the basis
    projection.
  - Pulse and continuity use a diagonal of `Z_p/Δl`, scaled exactly as the
    source vector is, under either `--pulse-rhs` mode.
  A feed load now shifts Z_in by exactly Z_L on every basis. An off-feed load on
  sinusoidal gives 130.93 + j30.40 Ω against nec2c's 131.33 + j34.31. The
  "unvalidated diagonal stamp" warning is gone. Pulse and continuity remain
  unphysical even unloaded (FND-080); their loads are now right, their matrix
  is not. (#457, #461)

- **The default Hallén solver no longer models every wire one segment short —
  every Hallén answer changes (FND-156).** The free-end boundary rows imposed
  `I = 0` on the end segment's *midpoint*, half a segment inside each wire tip.
  They now extrapolate the current to zero at the physical tip
  (`1.5·I_end − 0.5·I_inner` for equal segments). This applies at all five solve
  sites that carried the rows: the plain and sinusoidal bases, the plane-wave
  receive solve, both conductor-path solves, and the GPU-resident solve, which
  now takes its rows from the caller instead of building its own. What changes:
  - The corpus half-wave dipole moves from 74.24 + j13.90 Ω to **78.83 + j42.44
    Ω**. nec2c gives 79.35 + j46.22.
  - A five-element Yagi moves from 30.63 + j5.02 Ω to **8.85 + j49.61 Ω** (nec2c
    8.17 + j56.54).
  - A dipole 0.024 λ over average ground moves from 92.27 + j13.62 Ω to **97.16
    + j44.13 Ω** (nec2c 97.32 + j44.15).
  - Radiation patterns, currents and sweeps derived from these solves move with
    them. (#456)

  The ~30 Ω reactance gap to nec2c had been documented for months as a
  "systematic formulation difference" and absorbed into 35–47 Ω external
  tolerances. It was never a formulation difference. The Python reference used
  to cross-check the solver had the same rows, so the two agreed to the digit.
  The pulse, continuity and MPIE solvers are unaffected. Two residual
  differences from nec2c that the fix exposed rather than caused are tracked as
  FND-158 (bent conductor paths, and off-centre feeds near antiresonance) and
  FND-159 (one-segment wires).

- **A sweep that fails partway now lists the points it computed**, instead of
  drawing them on the chart above an empty table. `sweep_points()` matched
  `Streaming | Done | Failed` while `sorted_sweep_rows()` matched only the first
  two — one phase enum, two matches, one of them missing an arm — so the chart,
  the cursor readout and the status line showed data the table discarded
  (FND-099). The points are preserved into `Failed` deliberately; the table now
  derives from the same function as the chart rather than re-matching the phase. (#453)

- **The GUI's `Save deck` writes to the file the document belongs to, not to
  whatever the deck-path box says.** That box is global chrome, editable on the
  Editor tab itself, and `Save` cloned it live — so loading deck A, retyping the
  box to B without loading it, and clicking Save truncated B with A's text
  (FND-103). Ordinary click sequence, default config, an unrelated file
  destroyed. (#452)
- **`Save as…` now rebinds the document**, so a later `Save deck` goes to the
  file just written rather than back to the previous one. Not recorded in the
  ledger row; found by measuring it. (#452)
- The editor shows an **`Editing:`** line naming the file `Save` will write to.
  The document's file and the chrome's deck path are two different facts and can
  legitimately differ; before this they could not, because Save simply used the
  chrome, which is how it came to truncate an unrelated file. (#452)

### Changed

- **Heavy builds queue behind each other across projects.** `check-all.sh` and the
  pre-push hook take a host-wide `flock` (`scripts/host-build-lock.sh`), shared with
  other projects on the machine, so two workspace test runs no longer race for RAM —
  three gate runs had been OOM-killed and read as code failures (#455). The lock
  fails closed when it cannot be taken (#469).
- The findings ledger records the maintainer's 2026-09-26 decisions on the core-solver
  findings and their order (#459).

- **One Rust toolchain pin, `rust-toolchain.toml` at 1.98.1, and CI moves to it
  (FND-149).** CI pinned 1.97.1 in seven places and nothing pinned the host, so
  the hooks linted with whatever clippy was installed. `check-toolchain-pin.py`
  fails CI when a workflow names another version, and `check-all.sh` also when
  the local `rustc` differs — a host without rustup is held to the pin that way. (#470)
- **The `--solver` values are one list (FND-148).** Parsing, the two error
  messages and the usage line each spelled the five modes out, and the usage line
  in a different order (`pulse|hallen|…`); it now reads
  `hallen|pulse|continuity|sinusoidal|mpie` like the errors, which are built from
  `SolverMode::ALL`, and a test ties the usage line to it. (#471)
- **The pulse solver's current-source path is marked dormant, and its corpus row
  no longer carries a reference it cannot produce (FND-130).** `EX 4` with any
  solver but Hallén is refused, so the path finds nothing to act on; it is kept
  with the pulse bases (FND-080), documented as dormant. The corpus row's
  -345.6 - j988.0 Ω was unread — the row expects the refusal — but read as live. (#461, #471)

- **A plane-wave receive deck is refused by an impedance-only frontend with the
  reason and the route**, not "no driven feedpoint (EX voltage source) found in
  deck". The GUI's Solve tab points at its Currents tab, `fnec_py`
  at `solve_currents_deck_str`, and the distributed worker — whose protocol
  carries only an impedance, and is unchanged — at those and the CLI. The worker
  now refuses such a deck before the matrix fill rather than after a full solve.
  The shared sentence lives in `validate::unpriceable_feedpoint_error`, which
  used to name only current sources — a class every frontend has priced since
  FND-045 — and so was never reached (FND-146). (#466)

- **`--solver pulse` and `--solver continuity` run only with the new
  `--experimental-solver` flag (FND-080).** These modes have never produced a
  correct dipole impedance: 16+j47 Ω (raw RHS) or −346−j988 Ω (default), against
  nec2c's 79+j46. They are kept for experiment, and their caveat now travels with
  every result: a `CAVEAT UNVALIDATED SOLVER` header line in the text report, and
  a `caveat` field in each JSON record. Output from validated solvers is
  unchanged. (#461)
- **A negative feedpoint resistance is reported on every solver (FND-081).**
  Pulse, continuity and sinusoidal were silent. Sinusoidal is as accurate as
  Hallén, and a negative resistance is physically impossible whatever produced
  it. (#461)
- **An `LD` card fnec cannot apply is refused (FND-161).** This covers an
  unsupported load type, a type-5 load with σ ≤ 0, and a card naming no segment.
  Each is now an error naming the card. Before, it was skipped with a warning,
  which solved the antenna without the load; `TL`/`NT` got the same treatment in
  #458. A `--loads-config` Laplace load that cannot be evaluated at a frequency is
  refused the same way. (#460)
- **`TL` cards are read in the NEC-2 layout (FND-111)**:
  `TL t1 s1 t2 s2 Z0 LEN Y1r Y1i Y2r Y2i`, plus two optional fnec extensions,
  F7 (velocity factor) and F8 (matched-line loss in dB). A negative Z0 is a
  crossed line, and a length of 0 means the distance between the segment
  centres, both as NEC-2 has them. fnec's old layout
  (`TL t1 s1 t2 s2 NSEG TYPE Z0 LEN VF`) misread every standard deck. It is now
  **refused**, with the NEC-2 rewrite in the message, rather than silently
  reinterpreted. (#458)
- **A `TL` or `NT` card fnec cannot use is an error, not a warning.** This covers
  a missing segment, fewer than 10 `NT` fields, a non-numeric field, and a line
  an exact number of half-wavelengths long. Skipping such a card solved a
  different antenna from the one the deck describes; nec2c refuses these too. (#458)

- **`hosts.toml`'s `cpu_threads_override` and `gpu_weight_override` are accepted
  and now warned about, not silently ignored** (FND-104). They were documented as
  ways to cap assignment to a shared node and to make a node attract more tasks,
  and nothing ever read them. Under the scheduler that shipped they cannot mean
  either thing: each worker runs one task at a time, pulled from a shared queue,
  so there is nothing to cap and a faster node already takes more work by
  finishing sooner. Setting either key prints a `warning: [hosts]` line naming
  the host, before any connection is made. Existing files still parse. (#454)
- `docs/distributed-execution-design.md` §4 now describes the scheduler that
  shipped (a pull loop, one task in flight per worker, no local fallback) in
  place of the weighted round-robin, pipeline depth 2 and local fallback it had
  specified. None of those three was built. (#454)

- **A deck with no frequency at all is refused instead of silently succeeding.**
  `fnec deck.nec` on a deck with no `FR` card exited **0 having written zero
  bytes to stdout *and* stderr** — a silent success, indistinguishable from a run
  that worked — while the GUI and `fnec_py`'s `solve_deck_str` refused the same
  deck and `fnec_py`'s `sweep_deck_str` returned `[]` (FND-070). Four frontends,
  three wordings and one silence; now one sentence, via
  `validate::no_frequency_error`. (#451)

  The check is typed on the **resolved** frequency list, not on the deck, which
  is what keeps `--sweep-config` working: that flag *supplies* frequencies for a
  deck that has no `FR` card, so a deck-typed check in `pre_solve_error` — the
  gate every frontend already calls — would have refused a working, documented
  capability. That capability was gated by no test until now.

  BREAKING for anyone scripting `fnec` on a frequency-less deck and reading exit
  0. `docs/json-output-schema.md`'s claim that such a deck yields `[]` was never
  true (it yielded zero bytes, so `json.loads` raised) and is now withdrawn
  rather than honoured — FND-084's proposed one-line fix, "emit `[]` before the
  early return", was **not** taken: it applies only to JSON mode and would have
  spent `[]`, which already means *solved, with no feedpoint to price*, on a deck
  that was never solved at all.

  Deliberately divergent from nec2c, which defaults an `FR`-less deck to
  299.8 MHz (λ = 1 m) and answers it — measured on a 10.5 m dipole it reports
  133.18 + j280.36 Ω, pricing the wire as 10.5 λ. A plausible number for a deck
  the user did not write.

## [0.18.0] — 2026-09-08 — Nothing drives it, so there is no solve

Eighteen changes since v0.17.0, in three clusters. **Remediation of the
2026-08-28 whole-project audit** (#432–#442) closed both criticals and every
high, and finished with the checkers themselves — so every green reported
earlier in that cycle had rested on gates that were not yet verified. **A
documentation-honesty cluster** (#443–#447) replaced adjectives with counts and
gated the counts. **Two solver fixes** (#448, #449) close the cycle, one of them
breaking.

The findings ledger went from 137 findings / 35 open to **149 / 33 open — zero
critical, zero high**. It grew because fixing things found things: three of this
cycle's remediation diagnoses were wrong and were refuted by measurement before
any code was written.

### Changed


- **A deck with no `EX` card is now refused instead of solved** (FND-145, #449).
  BREAKING for
  JSON consumers: `fnec` printed `[]` and exited 0 for such a deck, a behaviour
  `docs/json-output-schema.md` documented under "Absence of feedpoint data".
  (Not under that file's "Stability guarantee" section, which covers the field
  set — the behaviour was documented rather than guaranteed, but consumers
  relied on it either way.) In text mode it also printed a full `CURRENTS` table
  of exact zeros, a `RADIATION_PATTERN` of `-999.9900`, and a `diag` line
  reading `abs_res=0 rel_res=0` — a structure nothing drives, reported as a
  converged solve. It now exits 1 with a named reason and writes nothing to
  stdout. The check lives in `nec_solver::validate::pre_solve_error`, so it
  reaches all four frontends and all five `--solver` modes; a guard in the
  Hallén RHS builders would have left `--solver pulse` and `--solver
  continuity` printing zeros, since those drive off `build_excitation`.
- Consequence worth knowing before you upgrade: a deck with **neither** `EX` nor
  `FR` also changes, from exit 0 to exit 1, because the validator runs ahead of
  the `FR` check. A deck with an `EX` but no `FR` is unchanged (it still exits 0
  writing zero bytes — that is FND-084, still open).
- This deliberately diverges from nec2c, conditionally. Measured 2026-09-07 on a
  21-segment dipole with `FR` and no `EX`: with an `XQ`, nec2c exits 0 and prints
  a `CURRENTS AND LOCATION` table of `0.0000E+00`; with an `RP`, exit 0 with
  `-nan` gains and `EFFICIENCY = -nan` rather than a floor value; with neither,
  exit 0 and no currents or radiation section at all — it never executes. So the
  zeros are an artefact of printing unconditionally, and fnec went further than
  the oracle in two ways nec2c does not: stamping a convergence figure on the
  result, and feeding a JSON API from it.
- The GUI, `fnec_py` and the worker had **no** no-`EX` check at all before this:
  the only one in the tree was a validator declared inside the CLI's own `main`.
  The GUI's currents and pattern views therefore drew an all-zero overlay with
  no caveat whatsoever; the worker and `fnec_py` did refuse, but only after the
  wasted solve and with the wrong reason ("no driven feedpoint"), which is the
  sentence a plane-wave receive deck gets. All four now refuse through the one
  shared predicate, before any solve.

- **`GM` is now the NEC-2 card, not a card with the same name** (FND-119, #435).
  BREAKING for decks written against fnec's previous reading: fnec took `I2` as
  a last tag and `F7` as a first tag, and had no `NRPT` concept at all, so
  standard decks lost wires **in silence**. Five rules, all previously wrong,
  each pinned against nec2c and each sabotage-verified separately — `NRPT`
  decides copy-versus-in-place, copies are cumulative and tagged `tag + k*ITGI`,
  an in-place move retags too, tag-0 segments never retag, and `ITS` selects a
  suffix in definition order.
- **A current source is now the unit-voltage solve rescaled by `i0/I_feed`**,
  exactly, rather than a separately-driven solve (FND-118, #437). `Z = V/I` is a
  property of the port, not of the drive. The original diagnosis was wrong and
  the ablation refuted it: sweeping the constraint weight across nine orders of
  magnitude moved `R` by 0.28% against a 6.5% gap. The real cause was that over
  finite ground the augmented Hallén system becomes inconsistent (residual 3e-7
  in free space, 5.8% over ground), so the two drives were minimising different
  objectives over a flat valley.
- **The worker bounds every wait and budgets every retry** (FND-101, FND-102,
  FND-136, FND-137, #439). There had been **no timeout of any kind** in the
  worker crate. Three deadlines now: solve 15 min (matched to the kernel TCP
  retransmission bound), probe 30 s, shutdown 2 s then kill. One reader thread
  per *worker* rather than per dispatch, so nothing leaks, and `DispatchError`
  splits on *when* the worker died.
- **`corpus/README.md` states its evidence tier as a count, and a checker
  enforces it** (#446). It had claimed the corpus validates against "NEC
  reference engines (primary: xnec2c, fallback: 4nec2)" and that "every NEC deck
  in this corpus is validated against a reference engine". The recorded
  reference engine is fnec itself for most rows; xnec2c is used by nothing (it
  hangs headless in CI) and 4nec2 by nothing either. Now: 50 cases, 9 externally
  gated, checked rather than asserted.

### Removed

- **`nec_solver`'s `gpu` feature**, which pulled `nec_accel` into the dependency
  graph with no source-level consumer, and the **`FNEC_ACCEL_STUB_GPU`
  documented control**, which zero shipped code read while 53 inert
  manipulations of it sat across 14 test files (FND-105, FND-106, FND-107,
  #440). Neither produced a wrong number; both told a reader something untrue.
  The startup probe also printed `gpu_available=false` on a machine whose GPU
  fnec's wgpu far-field kernels do in fact use.

### Fixed


- **A straight wire written as two collinear `GW` cards can now be lit by an
  incident plane wave** (FND-142, #448). `build_planewave_hallen` grouped segments by raw `GW`
  card while its delta-gap sibling grouped by merged conductor, so the join read
  as a junction and the deck was refused — though the same geometry driven by
  `EX 0` or `EX 4` solved (FND-142).

- **The GUI's background runs each carry an identity, so a stale one cannot win**
  (FND-115, FND-116, #433). One defect seen twice: a completion message carried
  no identity, so the reducer could not tell a run it launched from one it had
  disowned. `RunId` is minted in one place with a private inner value, so neither
  the binary nor a test can fabricate a stamp, and the id lives *in* the phase so
  a discard orphans in-flight work structurally. One guard before the match, not
  eleven per-arm `if`s — deleting it fails all eight stale-rejection tests at
  once.
- **An edit retires a deck load or save that is still in flight** (FND-133,
  #445). The two editor-pipeline completions that applied unconditionally —
  `EditDeckLoaded(Ok)`, which resets the undo history, and `DeckSaved(Ok)`, which
  calls `mark_saved()`. The obvious fix (give them run ids like the other eleven
  completions) is **inert**, and the design review caught that before any code
  was written: run identity rejects a *superseded* run, and neither defect
  involves one.
- **An oversized grid is refused before it is allocated** (FND-093, FND-094,
  FND-096, #438). One defect class in three places: a deck-supplied dimension
  multiplied into an allocation with nothing checking the product. `RP 0 65535
  65535` asked for 68,717,379,600 bytes in a single call and aborted; `NE 0 500
  500 500` for 3.2 GB. Refused in the `pre_solve_error` chain, so one refusal
  reaches all four frontends, and every product is computed in `u64` — `65536 *
  65536` is 0 in `u32`, so a `u32` check would have waved the largest request
  through as the smallest.
- **The plane-wave routing decision has one home, not three** (FND-128, FND-140,
  #444). Reviewing the design first turned up a fifth copy nobody had logged, and
  showed that sharing the predicate alone would have left the part that actually
  diverges — the CLI sweep duplicated the *whole* `PlaneWave` arm: predicate,
  `path_of`/`free_ends` grouping, builder choice and solver dispatch.
- **Four checkers are now as strict as the claims they publish** (FND-088,
  FND-089, FND-090, FND-091, #441). The gates that verify everything else were
  themselves unverified. The ledger checker skipped any row misspaced at its
  leading pipe and then announced a green count excluding it — a planted row gave
  exit 0 and "137 finding(s)" against 138 present. The doc-attachment gate went
  blind at the first `cfg(test)` and stayed blind, losing every production item
  in files that open with a test module — 1576 items checked before that fix, 1655
  immediately after it, 1681 at this release.
- **An advertised external corpus gate can actually fail** (#443).
  `split-v-conductor-path-freesp` declared `ExternalR_absolute_ohm: 4.0` and
  `ExternalX_absolute_ohm: 42.0` but stored its nec2c numbers under
  `external_reference`, while the validator reads only
  `external_reference_candidate` — so both gates were never evaluated and the row
  could drift arbitrarily far from nec2c while staying green on a parity gate it
  advertised.
- **The corpus reaches the conductor-path basis** (FND-132, #436). Probing every
  deck found **zero** that routed to the PH9-CHK-002 conductor-path basis, so it
  was exercised only by in-source unit tests — the state in which FND-121, a
  critical finding about that same basis being wired to one frontend of four,
  went uncaught by the corpus. Two gates: the fixture asserts it takes the path
  basis, and a standing check asserts the corpus still contains something that
  does, so the gap cannot be re-opened by deleting one deck.
- **The docs describe the binary that shipped** (FND-063, FND-064, FND-065,
  FND-083, FND-085, FND-086, #447). Seven audit rows of "a doc describes a
  version of fnec that is not the one installed", each verified by *running* the
  binary rather than reading it — because three of the seven turned out to say
  something different from what the row claimed. The README had described six
  cards as staged or ignored at runtime; all six solve. The test catalog's counts
  were not off by one but by more than a factor of two, and are now derived by a
  CI checker rather than typed.
- **Ledger citations name the PR, not a branch hash squash-merge discards**
  (FND-134, #434). All 22 fixed-row citations from the previous cycle were bare
  commit hashes unresolvable from `main`.
- The audit's closing state is recorded in `docs/dev/reviews/review-260828.md`
  (#442), including that six rows needed no fix, being duplicates that survived
  verification.

## [0.17.0] — 2026-08-28 — Nothing left open

Nine changes bringing the findings ledger to **zero open items**: 20 findings
reached a terminal state, 19 fixed and one deferred with an owner and a reason.
Several were closed by *recording* rather than coding — a dated "not yet" was
what one of them literally asked for — and one turned out to have been fixed
already, standing open only because nothing could check it either way.

### Added

- **`fnec project convert`** — the CLI entry point for project files (FND-006,
  FND-016). GAP-015 asked for Markdown project import and export "with documented
  schema, round-trip stability tests, **and explicit CLI/API entry points**". The
  library half shipped and the item was marked Done citing only that half; the
  entry point was never written, which is also why `nec_project` sat in the CLI's
  manifest as a dependency no source file imported. One omission, two findings.

  Format comes from each path's extension. Conversion parses then renders through
  `nec_project`, so the converter cannot be more permissive than the loader it
  delegates to, and it renders before touching the destination — a conversion that
  cannot be produced does not truncate the file it was going to replace.

### Fixed

- **The GPU cluster closed out** (FND-009, FND-010, FND-011, FND-012; FND-008
  deferred). Four findings that had stood since the Phase-6 review, none of them
  a code defect in the usual sense.

  `--exec gpu` now **warns where the GPU-resident dense solve is taken**: it was
  measured at 0.04×–0.48× the CPU at every tested size, for a structural reason
  (its LU dispatches one workgroup, so it runs on a single compute unit). That
  recommendation existed in a design document, which nobody running the flag
  reads. The Z-fill and far-field kernels on the same flag are 100–290× and
  56–234× faster, so the warning names *which part* loses rather than
  discouraging the flag.

  `nec_accel::gpu_kernels` is now `kernel_reference`, and `HallenFrGpuKernel` is
  `HallenFrReferenceKernel`. The emulation behaviour was removed long ago; the
  name was the last true part of "a path can report CPU time under a GPU-sounding
  name". `GpuSegment` and `GpuFarFieldPoint` keep theirs — those really are the
  layouts the shaders consume.

  `docs/gpu-arch.md` carries a **dated statement** of which backends have actually
  been run: only wgpu Vulkan, only on an integrated adapter. Previously a reader
  could infer from "via wgpu" that the others had been tried, because nothing said
  otherwise.

  **FND-008 is deferred, not closed**: it asks for benchmark evidence from a
  discrete GPU, and that needs hardware rather than work.

- **The remote worker solves current-source decks** (FND-051). It was the last of
  the four frontends refusing one, which was a scope choice rather than a
  technical limit: `FeedpointResult` already carried impedance and current, so
  `Z = V_port/i0` fits the existing wire format and the port voltage never has to
  cross it. `corpus/dipole-ex4-freesp-51seg.nec` returns 74.227929 + j13.896926
  through `--hosts`, identical to the other three.

  The GPU-resident path is excluded for this class: it solves a delta-gap
  right-hand side from raw segment inputs and cannot represent a forced current,
  so such a deck stays on the CPU rather than being answered with the wrong
  physics.

- **The GUI reported directivity as gain over lossy ground** (FND-053). The CLI
  has converted directivity to gain since PH9-CHK-003; the GUI never did, so one
  deck's pattern meant different things on the two frontends with nothing saying
  which. Measured on `corpus/dipole-gn2-near-ground-51seg.nec`: the CLI's peak is
  **0.2997 dBi** and the GUI's was **6.3355** — a 6.04 dB overstatement, exactly
  the ground loss it was not accounting for. Both GUI pattern views apply the
  shared correction now.

- **A failed sweep keeps the points it computed** (FND-033). A sweep that failed
  at point 400 of 500 discarded 399 real answers at the moment of failure, and
  left the negative-resistance caveat — which describes exactly those points —
  standing beside an error with nothing to point at.

- **`fnec_py` gained a solver argument** (FND-055) —
  `solve_deck_str(deck, solver="mpie")`, defaulted to `"hallen"` so existing
  callers are unaffected. It was the last frontend without one, so a Python caller
  with a T/Y junction was told to reach for a different program.

- **A `fnec_py` sweep reports negative resistance once, not per point**
  (FND-032). The per-point sentence embeds the impedance, so every point's text
  differed and deduplication could not see it — a 500-point junctioned sweep
  raised 500 warnings. It now emits the same aggregate line the GUI does, from the
  same producer.

- **The distributed path stops wasting your time and stops misnaming faults**
  (FND-018, FND-060, FND-019).

  `--hosts` with any solver but Hallén now refuses **before dialling a host**. The
  worker implements the Hallén basis only, so every task was going to fail — after
  the pool had connected to every host, once per frequency point.

  A transport fault no longer reads as a deck fault. A corrupt task line or an
  undecodable payload shares `ErrorCode::ParseError` with a real syntax error,
  because a new code would fail an older controller's whole result line — so those
  messages now open with `transport:` and say **no deck was read**, and a genuine
  deck fault is tested not to claim it is one.

  `solver_config.ground_model` reads as though it selects a ground model and never
  did — ground comes from the deck's `GN` card. A controller sending anything but
  `"none"` is now told, rather than having its choice silently discarded.

- **A feedpoint with no current has no impedance, and says so** (FND-050,
  FND-058, and FND-030's residual). Six places computed `Z = V/I`, and all six fell back to printing the
  **source voltage** when the current was zero — not a degraded answer but a
  different quantity wearing the units of the one asked for. Measured before the
  fix, all at exit 0 with no warning:

  | deck | `I` | reported `Z` |
  |:---|:---|:---|
  | plane wave beside a driven source | 0 + j0 | 1.000000 + j0.000000 |
  | `EX 0 ... 0.0 0.0` (zero amplitude) | 0 + j0 | 0.000000 + j0.000000 |
  | `FR ... 1e-300` | 0 + j0 | 1.000000 + j0.000000 |

  One division now, in `nec_solver::feedpoint`. It also separates **non-finite
  from zero**: `current.norm() > 1e-60` is false for `NaN`, so a diverged solve
  took the zero branch and was told its current was zero — the wrong sentence for
  a solve that did not converge. That closes FND-030's remaining half: v0.16.0
  stopped a non-finite field *entering* from a deck, and this stops a non-finite
  current *leaving* as an impedance.

  **A plane wave beside a driven source is refused**, and the reference settles
  why that loses nothing: nec2c answers that deck 79.348 + j46.223, *bit-identical*
  to the same deck with the plane wave deleted, so NEC-2 discards rather than
  superposes. fnec's three frontends had meanwhile been giving three different
  answers for it. A plane-wave-**only** receive deck is untouched.

- **One reading of a deck's frequencies, and it matches the reference** (FND-057).
  Five places decided which `FR` card a deck is solved at, and they disagreed: the
  CLI took the **first** card, `fnec_py` swept **every** card, the GUI read the
  first card in three more places, and the validator expanded a fourth way.

  `nec2c` settles it, and **neither implementation was right**. `FR 14.2` then
  `FR 7.1` solves at 7.1 MHz; reversing the cards solves at 14.2 — the **last**
  card governs. And `FR 2 3 0 0 14.2 0.1` runs 14.2/14.3/14.4, so an unrecognised
  `step_type` is linear, where the CLI used only the start frequency.

  All five now derive from one function in `nec_solver::frequency`.

  A superseded `FR` card is **warned about rather than dropped in silence**: such
  a deck is usually written `FR/XQ/FR/RP`, which NEC-2 runs both halves of and
  fnec — having no execution-card sequencing — cannot. Saying nothing would
  discard a run the author asked for.

  No deck in the repository has two `FR` cards, so no existing result changes.

- **An unrecognised `EX` type is flagged while you type, not at solve** (FND-039).
  A deck with, say, `EX 9` rendered as clean in the GUI's keystroke-time caveat
  strip and then failed the moment Solve was pressed, with nothing in between.

  It is a **warning** rather than an error deliberately: the strip renders
  `diagnose`'s warnings and swallows its errors, on the reasoning that a hard
  rejection is the running action's job to report. An error here would have
  changed nothing. The wording says the solve will refuse, so it warns without
  implying the deck might work — and the solve still refuses it.

- **The release-tag checker no longer misreports what it examined** (FND-062).
  `in_flight` was set whenever the newest changelog section matched the workspace
  version, whether or not that version was tagged — so a *tagged* release was
  called "in flight", and the count of versions checked subtracted it even though
  its tag had been verified. Found by reading the checker's own output during the
  v0.16.0 release, where it said `7 released version(s) checked ... 0.16.0 in
  flight` about a tag minted minutes before.

  Its self-test now asserts the checker's **output**, not only its exit code.
  Every prior case read the exit code, which is why a wrong summary survived: the
  checker passed while under-reporting its own coverage.


## [0.16.0] — 2026-08-28 — What the solver will not answer

Sixteen changes closing nineteen findings. Most are the same decision in
different places: when fnec cannot answer honestly it refuses, rather than
printing a number. Seven new findings were opened and deliberately left open —
see `docs/project/findings-ledger.md`.

### Added

- **`scripts/check-doc-attachment.py`** — a gate for doc comments that came
  adrift from the item they describe (FND-061). Two shapes, both of which
  compile, pass clippy and pass every test: a blank line between a `///` block
  and its item, or new code inserted *between* them — which hands the previous
  item's rationale to the new item's rustdoc and leaves the original
  undocumented.

  The second shape is invisible statically, because the doc is still contiguous
  with *a* function, just the wrong one. So the check takes a base revision and
  reports an item that **had** a doc comment and no longer does. It runs in the
  local gate and the CI docs job against the merge base.

  It exists because the mistake happened four times in one working session, three
  caught only because a reviewer was reading the file — and the fourth after a
  written rule against it already existed. A rule forgotten four times wants a
  gate, not another sentence.

- **The GUI has a solver picker** (FND-007). Decks with a T/Y junction, a closed
  loop, or currents near lossy ground could only be solved correctly from the
  CLI; the GUI warned about them and told the user to leave. It now offers
  **Hallén** and **MPIE**, and the choice reaches every tab.

  The branch is in the one shared solve step, so Solve, Sweep, Currents and
  Pattern all follow the picker together. A picker that changed only the tab in
  front of you would be the FND-038 defect one solver over.

  It reproduces the CLI exactly: the pinned free-space dipole (74.437414 +
  j41.753720) and the degree-3 Y-junction (63.673674 - j322.199211) — the case
  the MPIE exists for, where Hallén returns R≈8 garbage.

  **Caveats now know which solver is running.** A T/Y deck on the MPIE no longer
  carries the Hallén topology caveat, which was not merely redundant there but
  false — and whose remedy would have recommended the solver already running.
  Nothing in the GUI quotes a CLI flag any more: `validate::SolverContext` carries
  the remedy, so each frontend phrases it for its own users. The same change
  retired the CLI's private per-solver negative-resistance arm into the shared
  producer.

  A deck the MPIE cannot represent — `LD`, `TL`, `NT` — is **refused** on that
  solver rather than solved with the card ignored, and a sweep refuses it when the
  job is prepared rather than after queueing every point.

  Switching solver **discards every solved view** — impedance, sweep, pattern,
  currents, the 3-D overlay and the deck caveats — and results from a solve still
  in flight when you switch no longer repopulate them. Leaving any of them up
  would put one solver's impedance beside another's pattern with nothing saying
  so, which is the disagreement the picker exists to prevent. The choice is
  written to the session file, like the chart-metric picker beside it.

  One CLI string changed wording: the junctionless negative-resistance cause now
  reads "re-run with `--solver mpie` to cross-check" instead of "cross-check with
  `--solver mpie`", because the remedy is supplied by the caller now. The topology
  remedy, the MPIE "solver defect" cause, and the `LD`/`TL`/`NT` refusals are
  byte-identical.

  Only the two production solvers are offered. The experimental pulse, continuity
  and sinusoidal modes are known-inaccurate for thin-wire antennas, and a picker
  is an invitation to use what it lists. `fnec_py` still has no solver choice —
  recorded as FND-055 rather than left as an oversight.

- **`scripts/check-all.sh`** — the full local gate over **both** cargo trees
  (FND-024). `bindings/fnec_py` sits outside the workspace, so `cargo fmt --all
  --check` at the root exits 0 on an unformatted bindings crate and CI fails on it
  instead; that happened, and cost a red build on a two-line import wrap after
  every local check had passed. The fmt step runs from `bindings/fnec_py`, which
  sees both trees because the workspace crates are path dependencies there.

- **The GUI and the Python bindings solve current-source decks** (FND-045). They
  used to decline an `EX 4` deck and say "use the fnec CLI" — but the machinery
  was never missing, only unwired: `nec_solver` has exported
  `solve_hallen_current_source` all along, and the routing around it lived in the
  CLI. `corpus/dipole-ex4-freesp-51seg.nec` now gives **74.227929 + j13.896926**
  in the GUI, identical to the CLI, and the tests assert the CLI's corpus value so
  the frontends cannot drift.

  It was **not** safe to share this until two defects were fixed first: a
  collinear split delivered half the requested current (FND-048), and a deck
  carrying both drive kinds was answered rather than refused (FND-036). Promoting
  the glue before those would have turned one wrong frontend into four.

  The branch is at the *solve* step, not the pricing step — a current-driven
  deck's excitation vector is all zeros, so `V/I` has nothing to divide. All three
  GUI paths go through one shared step, because solving on the Solve tab while the
  sweep, currents and pattern views refused would be the same one-tab-over defect
  this arc keeps turning up.

  The remote worker still refuses them: a scope choice rather than a technical
  one, recorded as FND-051 so the remaining difference is deliberate and visible.

- **A release-tag minting workflow** (FND-046) — a button, not a trigger.

  The obvious design is "push to main, version has no tag, mint it". It was
  proposed, and this repository's own history refutes it: at `2f51d63`, the
  v0.15.0 release-PR merge that push-minting would have tagged, `pyproject.toml`
  says 0.4.0 against a 0.6.0 crate — the FND-044 wheel-label defect, live. The
  real tag sits two commits later at `1354fda`, after the defect was found by
  hand-building the wheel. Auto-minting would have created the tag that then had
  to be deleted, and a "never move a tag" rule would have set the automation
  against the person fixing it.

  The pause between *merged* and *tagged* is where the only recent release defect
  was caught. `workflow_dispatch` keeps it and removes the other half of the risk:
  a human decides that a release is ready, and the machine verifies the commit and
  refuses to tag one that does not deserve it. Demonstrated against real history —
  the pre-mint check exits 1 at `2f51d63` and 0 at `1354fda`.

  Verification runs **before** the tag is pushed, never after: a red job standing
  beside a published bad tag is worse than no automation, because the workflow may
  not delete it. `contents: write` is scoped to the one job, which installs no
  toolchain and builds nothing — a job whose token can rewrite release history
  should not also run build scripts from the dependency tree.

  Dropping the unattended repair mode reopened the deleted-tag blind spot, so
  `check-release-tags.py`'s in-flight exemption now **expires with age** and CI
  gained a weekly schedule. A push-triggered check cannot notice that nothing
  happened, and "a release was merged and never tagged" is exactly nothing
  happening.

  Hardened before its first run, which is the only cheap moment. The tag message
  is written with `--cleanup=verbatim`, because git's default for `-F` deletes
  every line beginning with `#` — and a Keep-a-Changelog body is structured by
  exactly those. Measured on the 0.15.0 section: four `###` headings in the file,
  four preserved with the flag, **zero without it**, which would have merged four
  categorised lists into one stream where a breaking change and a bugfix are
  indistinguishable. The job also gains `checks: read` — job-level `permissions:`
  replaces the map rather than extending it, so the check-runs gate was relying on
  that endpoint answering unauthenticated, which is true only while the repository
  is public. Plus `--paginate`, so a failing check past the first page of thirty
  cannot pass unseen, and every resolved value now reaches the shell through
  `env:` instead of `${{ }}` interpolation.

- **A release-tag integrity check** (FND-043). Five versions — 0.4.0, 0.5.0,
  0.6.0, 0.8.0 and 0.9.0 — were released without tags, so they have changelog
  sections and no ref to check out, compare against or link. And v0.15.0 was
  first tagged at a commit whose tree still said `fnec_py` 0.4.0, caught by hand
  minutes before publishing by building the wheel and reading its filename.

  `scripts/check-release-tags.py` asserts both directions: every released version
  has a tag, and every tag names the version its own tree declares. The newest
  section is exempt only while it matches the workspace version at `HEAD` — a
  release PR must not fail its own gate, but a stray section is not excused.

  It runs in the docs job and on `push: tags: 'v*'`, which is the one moment a
  bad tag can be caught before anyone acts on it. A push-triggered check
  otherwise fires only when something *else* pushes, so a release merged and
  never tagged would stay green until the next release PR — possibly months away.

  The five are grandfathered as a frozen set rather than a `BEFORE` cutoff,
  because the gaps interleave with present tags and a cutoff would stop guarding
  v0.3.0 and v0.7.0 against deletion — not hypothetical, since v0.15.0 was
  deleted and re-pushed during its own release. v0.14.0's wheel-label defect is
  exempted separately and by name: that tag is published and immutable, and
  re-pointing it to satisfy a checker would be worse than the defect it records.

  Ships with `scripts/test-check-release-tags.py`, the first committed self-test
  among these checkers — the gates that let both findings through were passing
  honestly while looking in the wrong place. It builds throwaway git repositories
  to exercise the decisions themselves, after review showed three ways to hollow
  the checker out with every pure-function case still green.

  One limit is recorded rather than glossed: a *deleted* tag is invisible for the
  newest release, because "newest section, no tag" cannot be distinguished from
  "release in flight" from inside the repository — and the newest is the only tag
  anyone has actually deleted. Closing that needs the minting workflow (FND-046),
  not a better detector.

### Changed

- **The MPIE solve is a library capability, not CLI glue** (FND-007 groundwork,
  FND-037, FND-052). `solve_mpie_session` moved from the CLI into
  `nec_solver::mpie_session`, so a second frontend can offer the MPIE without
  reimplementing which excitation feeds the geometry and which decks it must
  refuse.

  The refusals moved **with** it, into the solve rather than beside it. The MPIE's
  triangle basis has nowhere to stamp an `LD`, `TL` or `NT`, and its delta-gap
  feed cannot represent an incident field, so a deck carrying either would be
  solved with the offending card silently ignored. Those checks sat in a
  CLI-private function; a caller that skipped them got no answer, it got a wrong
  one. `MpieUnsupported` is typed rather than a string, because a CLI naming a
  flag, a GUI naming its picker and a Python exception are three audiences for one
  decision.

  The mixed-radius caveat moved too (FND-052) — the MPIE solves the whole geometry
  with the first segment's radius, and that warning was an `eprintln!` in the CLI.
  A shared solve whose caveat stayed behind is how one frontend ends up quietly
  approximating.

  Feedpoint selection is now `first_delta_gap_feedpoint`, closing FND-037 at the
  move: the old `!is_plane_wave()` test admitted a type-4 current source and any
  unrecognised `EX` type, and was safe only because callers happened to reject
  those first. A shared function may not depend on what its callers checked.

  No answer changed: the free-space dipole (74.437414 + j41.753720), the degree-3
  Y-junction (63.673674 - j322.199211), a dipole over `GN 2` (73.857642 +
  j30.548668), an `EX 5` dipole and an apex-fed inverted-V are all digit-identical
  to before the move. The first three are now pinned as acceptance values so any
  frontend adopting the MPIE must reproduce them.

  **Two messages did change wording**, both because a shared string cannot name a
  CLI flag: the mixed-radius caveat now opens "the MPIE solver models a single
  wire radius" rather than "`--solver mpie` models…", and the no-interior-node
  error drops a duplicated subject. The `LD`/`TL`/`NT` refusals and the
  plane-wave/current-source refusals are byte-identical.

### Fixed

- **A refused deck still reports the caveats it earned** (FND-059). A deck can be
  both flawed *and* refused — an unrecognised card **and** no driven feedpoint —
  and `TaskResult::Error` had nowhere to carry the first. The reader was told the
  solve stopped and never that a line had been ignored on the way there, which is
  often the reason it stopped.

  The field is `#[serde(default)]`, additive both ways like the one FND-026 added
  to `Ok`: an older worker sends none and this reads empty, and an older
  controller ignores a newer worker's. A new `ErrorCode` variant would not have
  been — `ErrorCode` has no `#[serde(other)]`, so an unknown one fails the whole
  result line, which the pool reads as a dead worker and evicts.

  The controller had been destructuring the error with `..`, which is exactly how
  the `Ok` arm's warnings went unread for a release, so the decision of what to
  print is now a named function a test can reach rather than a line inside a loop.
  A task refused *before* anything is parsed reports no caveats, and that is
  asserted too — it must not invent them for a deck that never existed.

  The caveats are collected *before* the right-hand-side build rather than after,
  so a flaw found later than the parse survives too: a skipped `LD` plus an `EX`
  naming a segment the geometry lacks used to report the refusal with the load
  never mentioned.

- **The remote worker stops losing information the local path keeps** (FND-049,
  FND-041). Two separate leaks, same class.

  A deck that **parsed cleanly** crossed the wire as `parse_error`. The
  `SolveError` → `ErrorCode` mapping ended in a catch-all, so anything it had not
  named inherited `ParseError` — including `NoFeedpoint`, which a plane-wave
  (`EX 1`) receive deck returns and which the local CLI solves happily. The reader
  went hunting for a syntax mistake that was not there. The mapping is exhaustive
  now, so a new `SolveError` forces a decision at compile time rather than
  silently inheriting the wrong code; a genuine syntax error still earns
  `ParseError`.

  Separately, the worker parsed the deck and dropped its caveats on the next line
  (`let deck = parse_result.deck;`), so an ignored card was never reported. That
  was masked for the CLI, which parses the identical bytes locally and prints its
  own — invisible for exactly one caller and total for every other, including
  anything driving the public `run_worker_stdio`.

  Sending them exposed a second-order defect in the same change: the CLI already
  prints local parse warnings **once**, so an M-point distributed sweep would have
  printed the same caveat M+1 times where a local run prints 1. The controller now
  prints each distinct worker line once, keyed on the rendered text so the same
  message from *different* workers is still shown separately — which is exactly
  what a mixed-version pool needs.

- **A degenerate frequency is refused instead of answered** (FND-056, FND-030).
  Nothing validated `FR` at all, and the results were not merely wrong but
  confidently wrong. Measured on a 21-segment dipole before the fix:

  | deck | reported | warnings |
  |:---|:---|:---|
  | `FR ... 0.0` | `Z = 1.000000 + j0.000000` | none, exit 0 |
  | `FR ... -14.2` | `67.161824 + j32.275596` | none, exit 0 |
  | `FR 0 5 0 0 10.0 -3.0` | solves and prints `FREQ_MHZ -2.000000` | none, exit 0 |

  At zero the current is driven to zero, so `Z = V/I` takes its zero-current
  branch and prints the `EX` **source voltage** back as an impedance. At −14.2 MHz
  the answer is the exact complex **conjugate** of the +14.2 MHz one, so a typo'd
  minus sign flips the reactance between capacitive and inductive and reports it
  as fact.

  `validate::frequency_error` is folded into the shared `pre_solve_error`
  aggregate, so all four frontends refuse together. It checks the **generated**
  frequency list rather than the card's first field: a descending sweep passes any
  start-value test and still walks into negative frequency.

  Finiteness is checked in **hertz**, not megahertz. Every frontend multiplies by
  1e6, so a *finite* field near the top of the range becomes an infinite
  frequency: `FR 0 1 0 0 1e303 0` — every field finite, so the parser passes it —
  produced `FREQ_MHZ inf`, `NaN` currents and `Z = 1.000000 + j0.000000`, both
  defects at once from a deck the first version of this check accepted.

  The check takes the **extremes** of each `FR` card rather than expanding it.
  `steps` is a `u32`, and this runs inside `pre_solve_error` — which the GUI calls
  on every Apply+Solve and the worker on every task — so collecting the list would
  have let two integers stall those processes from inside validation. Both
  expansions are monotone, so the first and last elements decide the rest.

  The GUI's sweep range needed its own guard — it comes from the UI and never
  reaches an `FR` card, so a sweep from −5 MHz was invisible to the shared check.
  Its docstring had promised "positive float" all along while nothing checked it.

- **Non-finite deck fields are rejected at the parser** (FND-030). `f64::from_str`
  accepts `NaN`, `inf` and `-inf`, and a NEC deck is plain text, so
  `GW 1 21 0 0 NaN 0 0 5.0 0.001` printed a feedpoint row of `NaN NaN NaN NaN NaN
  NaN` at exit 0 with **no** warning. `NaN` defeats the downstream checks by being
  *unordered* rather than wrong: `current.norm() > 1e-60` is false for it, so the
  feedpoint takes its zero-current branch, and `z_re < 0.0` is false too, so no
  caveat fires. Rejecting in `parse_f64` closes the class for every card and every
  frontend at once — integer fields included, which go through `f64` because
  4nec2 emits "1.0" and so inherited the same acceptance: `NaN as u32` is 0 and
  `inf as u32` is `u32::MAX`, so `FR 0 NaN 0 0 14.2 0` parsed and solved as a
  one-step sweep.

  This closes the *input* routes only. A genuinely diverged CPU solve producing
  `NaN` is a separate route and stays open.

- **A deck driven by two kinds of source is now refused instead of answered
  wrongly** (FND-036). A dipole carrying both an `EX 0` and an `EX 4` reported
  **0.678 + j0.086 Ω** for the voltage feedpoint, where the same deck without the
  current source gives **74.243 + j13.900** — a hundredfold error at exit 0 with
  no warning. The current-source path replaces the right-hand side, so the delta
  gap was priced over currents its own drive never produced.

  Superposition would be the physically correct answer and is real solver work.
  Refusing is the honest interim: those numbers were never meaningful, so nothing
  is lost by declining to print them. The message names both offending cards,
  because "remove one" is unactionable if you cannot tell which two are fighting.

  All four frontends refuse it, through a new `validate::pre_solve_error`
  aggregate. That is deliberately not bolted into `geometry_error`: this is not a
  geometry problem, and a reader asking "why was my deck refused" would never
  think to look there.

- **A distributed run now says when it did not run where you asked** (FND-040).
  `--exec gpu --hosts` against a host with no adapter produced a CPU solve in
  silence. The worker had always reported which path it took; the controller
  discarded it, and wrote `ssh` into the benchmark record — naming the transport
  and hiding the execution path, so every distributed record read the same
  whether the work ran on a GPU or a CPU. It now warns, and records
  `ssh-{exec_used}`.

  It reports the **fact and not a cause**. An earlier draft added "that host has
  no usable adapter", which the controller cannot know and which is often false —
  the worker also declines the device for a deck under 16 segments, for anything
  but free-space or deferred ground, and for any live `LD`/`TL`/`NT` stamp.
  PH7-CHK-004's own acceptance evidence is that case: a loaded deck falling back
  on a GPU-capable node. Asserting an adapter fault there would have printed a
  wrong diagnosis on every worker of a healthy cluster, where the local CLI stays
  silent.

  Only on an explicit `--exec gpu`: without the flag the startup probe inspects
  the *controller's* adapter and can select GPU by itself, which says nothing
  about a remote host.

  `exec_used` defaults to `cpu` for a worker too old to send it — accurate rather
  than merely safe, since GPU execution and the field shipped together, so a
  worker that omits it has no GPU path to report.

- **A bad `EX` reference is no longer called a parse error** (FND-021). An `EX`
  naming a segment the geometry does not contain crossed the wire labelled
  `parse_error`, sending the reader to hunt for a syntax mistake in a deck that
  parsed cleanly. It is now `unsupported_config` — deliberately not a new
  `ErrorCode` variant, because that enum is serialised and adding one breaks an
  older controller's deserialisation outright, unlike the additive `warnings`
  field of FND-026.

- **A current source on a collinear-split wire delivered half its current**
  (FND-048). `solve_hallen_current_source` pins `I = 0` at the first and last
  segment of every entry in the endpoint list it is handed, and the
  current-source path passed the raw per-`GW` list — so a dipole written as two
  collinear cards carried a spurious zero at the join. With the source sitting on
  it, the solver was asked for `I = 1 A` and `I = 0` at the same segment, and
  least squares split the difference.

  | deck | Z | delivered current |
  |---|---|---|
  | 51-segment `EX 4` dipole | 74.228 + j13.897 Ω | 1.0 A |
  | identical geometry, two collinear `GW`s | **36.953 + j7.013 Ω** | **0.5 A** |
  | same split, `EX 0` control | 74.307 + j13.893 Ω | — |

  Exit 0, no warning. The voltage path has merged collinear joins since
  PH9-CHK-002; this one never did. Neither existing `EX 4` fixture is split, so
  nothing caught it.

  The new gate asserts the **delivered current** before the impedance. An
  impedance can be wrong for many reasons; a current source that does not deliver
  its own stated current has violated the boundary condition the user wrote down.

  Found while designing FND-045 — checking whether this glue was safe to share
  with the GUI and the bindings, which is exactly the sharing that would have
  turned one wrong frontend into four.

- **A current-source deck is now declined by name, not blamed on a missing card**
  (FND-038). `fnec-gui` and `fnec_py` fell through their feedpoint loop to
  "deck has no EX card" — false for a deck whose only excitation *is* an `EX`
  card, and it sent the reader hunting for something that was right there. A
  current source is a feedpoint; pricing one needs the solved port voltage, which
  only the CLI's Hallén path computes.

  The message now names the `EX` type, the tag and segment, the reason and the
  remedy:

  ```
  EX type 4 (current source) on tag 1 segment 26: a current-source feedpoint is
  priced from the solved port voltage, which this path does not compute; use the
  fnec CLI for this deck
  ```

  `validate::unpriceable_feedpoint_error` is the shared producer, with the remedy
  left to the caller because it genuinely differs — the distributed path says
  "run without `--hosts`". It absorbs the worker's inline copy in the same change,
  so the third frontend never grew a third wording.

  Two more of the same shape, found in review. The Currents and Pattern tabs had
  no such guard at all, so an `EX 4` deck rendered zero currents and a meaningless
  pattern while the Solve tab declined by name — FND-038's original defect, alive
  one tab over. And the remaining fallback still said "deck has no EX card" for a
  **plane-wave receive deck**, which has one; both frontends now use the worker's
  truthful "no driven feedpoint (EX voltage source) found in deck".

## [0.15.0] — 2026-08-25 — Every frontend tells the same truth

Nine changes closing sixteen findings, all of one shape: a check, a caveat or a
stamp that existed on one frontend and not the others, so the same deck got
different answers — or different silence — depending on how you asked. `fnec`,
`fnec-gui`, `fnec_py` and `fnec worker --stdio` are four shipped artifacts, and
this release is mostly about making that stop mattering.

### Added

- **A path inventory for cross-cutting concerns**
  (`docs/project/path-inventory.md`), enumerating every production execution path
  each concern must reach and what proves it does. Writing it immediately found
  **three gaps that "all three frontends" language had hidden**: the distributed
  `--hosts` path skips pre-solve validation at both ends (FND-013), the
  negative-resistance tripwire is CLI-only (FND-014), and the remote worker
  discards the load/TL builder warnings while `NT` cards are never stamped off the
  CLI path at all (FND-015). `scripts/check-path-inventory.py` fails CI if a cited
  test has been renamed away or a gap row links to no finding, so the inventory
  cannot decay into a coverage claim backed by nothing.

- **A findings ledger** (`docs/project/findings-ledger.md`). Discoveries used to
  scatter — one in a review document, one in a changelog entry, one in a design
  doc, one only in a spoken "still open: X, Y, Z". Nothing was lost, but that was
  down to the recital rather than to any structure. Every finding now gets an ID
  and a state, newest-first, and only `open` is non-terminal: `fixed` must cite the
  change, `deferred` must name an owner, `rejected` must give a rationale.
  `scripts/check-findings-ledger.py` enforces that shape in CI, so a deferred row
  with no owner fails the build instead of sitting there looking resolved. Seeded
  with 12 findings — 7 open, including the ones that previously existed only in
  conversation.

### Changed

- **GPU benchmark evidence refreshed, and the GPU-resident solve measured for the
  first time.** The stored crossover artifact predated #372/#373. Re-run on current
  code, the device caching shows up plainly: RP far-field production wall-clock
  drops from ~42 000 µs to ~1 000 µs (the ~23 ms per-call device init is gone), and
  the Z-fill kernel beats the CPU from N ≈ 32–64, by up to 290 ×.

  The harness gained a dense-solve section, which had never been measured — the
  feature was accepted on accuracy alone. **The GPU-resident solve is slower than
  the CPU at every size tested (0.04 × at N=32 rising to 0.48 × at N=256) and has no
  crossover**; at N=512 the #373 residual gate declines it outright. The cause is
  structural: the LU dispatches a *single workgroup*, so it runs on one compute
  unit while the other kernels spread across the device — more GPU hardware cannot
  fix it. This is what makes `--exec gpu` slower end to end despite two kernels
  that win by two orders of magnitude. Recorded in
  `docs/ph7-chk-003-gpu-resident-solve.md` § Performance.

  Two claims corrected while checking: that document's results were headed "real
  discrete GPU" when the adapter is `IntegratedGpu`, and its accuracy conclusion
  was stated without the size boundary it holds at.

### Fixed

- **The `fnec_py` wheel was labelled with the wrong version, and had been since
  v0.14.0** (FND-044). `bindings/fnec_py` declares its version in both
  `Cargo.toml` and `pyproject.toml`, and maturin stamps the *pyproject* one onto
  the built wheel — which is what `pip install` delivers and `pip show` reports.
  The v0.14.0 bump touched only `Cargo.toml`, so that release announced
  "fnec_py 0.4.0 → 0.5.0" and published a package calling itself 0.4.0, carrying
  0.5.0's breaking behaviour. The release checklist's own consistency command
  greps `Cargo.toml` files and so could not see it. Both files now say 0.6.0, and
  `scripts/check-binding-version.py` fails CI if they ever disagree.

- **The GUI's sweep stream is testable, and its message sequence is pinned**
  (FND-034). The body lived inline in `FnecGui::update`, where nothing could reach
  it: deleting any of its three `send` calls left the whole suite green, so the
  caveats added in the two previous changes were carried by review alone.

  It captures no `self` — only the deck text, the sweep bounds and the output sink
  — so `nec_gui::sweep_stream::run_sweep_stream` takes the sink as a `Sink` and
  tests drive it with a futures channel.

  The tests assert the **sequence**, not the presence of each message. The
  geometry caveats must arrive before the first point, because sending them at the
  end would still be "present" while failing to do their job; and the
  mid-sweep-failure path must send *two* caveat messages rather than at least one.
  That second distinction matters: `any()` was satisfied by the pre-loop send even
  with the failure-path aggregate deleted, so that sabotage survived until the
  assertion counted instead.

  One residual is recorded rather than glossed. The failure-path aggregate is
  pinned for presence and position, not content: the only deck that reaches that
  branch fails on its first point, so its aggregate is legitimately empty, and
  `solve_at` has no frequency-dependent failure mode to build a better fixture
  from. The completion path's aggregate *is* content-pinned — which closes the
  regression that matters, since sending the wrong producer with the right count
  and order previously passed the entire suite.

- **A GUI sweep now warns about the range it actually runs** (FND-042). The
  caveat panel evaluates the low-over-ground check at the deck's `FR` card
  frequency — right for a single solve, wrong for a sweep, whose range the user
  types into the UI. A deck with `FR` at 60 MHz and its antenna 0.634 m up is a
  comfortable 0.127 λ there; swept down to 14.2 MHz it sits at 0.030 λ, deep into
  the caveat's range, and nothing said so. `SweepJob::solve_at` emitted no
  geometry caveat at all.

`validate::swept_low_ground_caveat` now owns both the worst-case frequency choice
  and the annotation that says which points it applies to, so the CLI's distributed
  path and the GUI sweep describe the same range identically. They had already
  drifted: one named the affected count and the other did not, so a 14–60 MHz sweep
  read as wholly affected in one frontend and partly in the other. Both had also
  found the caveat by substring match, which breaks the moment its wording changes.

  Caveats are sent when the job is *prepared* rather than when it finishes — a user
  watching a long streaming sweep should not be told at the end that the antenna was
  too low for the whole range.

  The sweep panel carries **only** the frequency-dependent caveat. The deck-caveat
  strip above the tab already renders the topology and junction ones, which do not
  vary with frequency, so emitting the full set there printed the same sentence
  twice on one screen for a junction-fed deck — the normal case for a sweep that
  earns caveats at all.

  The test fixture is clean at its `FR` frequency and low across its swept range,
  so the two answers genuinely differ; without that the test would pass against
  the old behaviour. Its mirror asserts a sweep that stays high says nothing.

  Found in the review of #399 — the same miss class that PR fixed for `--hosts`,
  still live in the GUI.

- **A distributed run now carries the same pre-solve caveats as a local one**
  (FND-020). `--hosts` emitted the deferred-ground and unsupported-topology
  caveats but not `low_finite_ground_warning` or `feedpoint_at_junction_warnings`,
  so a dipole at 0.03 λ over `GN 2`, or one fed on a junction, came back through
  `--hosts` as bare numbers where every other path qualifies them.

  Done controller-side, not on the wire. These are pure functions of the deck, its
  geometry, the ground model and the frequency — all of which the controller holds
  before it dispatches anything — and a caveat computed worker-side goes silent
  against an older worker. Only what the worker's own solve actually *did* needs
  to travel, which is the FND-026 stamp warnings and nothing else.

  The low-ground check is the only frequency-dependent one, and a sweep has many
  frequencies. It trips below 0.1 λ, so the **lowest** frequency is the worst case;
  reporting there catches any sweep that dips below the threshold anywhere, and a
  count is added when only some points are affected. One line per swept point would
  have repeated a fixed geometric fact up to thousands of times.

  Both paths now call one producer, `validate::hallen_geometry_caveats`, so a
  caveat added there reaches both by construction. Demonstrated rather than
  asserted: a probe caveat added to the producer alone appears on the local *and*
  distributed routes of the real binary, with no call site touched.

  The caveats are gated on the Hallén solver, as the local path already gated
  them: the MPIE models junctions, loops and the surface wave correctly, and
  `--hosts --solver mpie` is reachable while FND-018 is open — so without the gate
  the topology caveat told such a user to re-run with the solver they were already
  using.

- **A distributed run no longer swallows the caveats only it can see** (FND-026).
  The worker built its `LD`/`TL`/`NT` stamp warnings and dropped them: a
  malformed card that every other frontend reports was silently ignored under
  `--hosts`. Unlike the result-shape checks the controller performs for itself,
  these have to travel on the wire — the controller never parses the deck's
  stamps, so a worker that discards them ends the story.

  `TaskResult::Ok` gains `#[serde(default)] warnings: Vec<String>`, the same
  treatment `exec_used` already had. Compatibility is gated in **both**
  directions, because a worker is a separately installed binary and a
  mixed-version pool is the normal case: a new controller reading an old
  worker's line (no field) and an old controller reading a new worker's (unknown
  field). The second test also stops anyone adding `deny_unknown_fields` later —
  it protects the next field as much as this one.

  A repeated caveat prints once per frequency point, matching the local CLI,
  which also re-prints stamp warnings per frequency: each distributed task
  re-parses the deck independently. Verified rather than assumed — a three-point
  local sweep of a malformed-`NT` deck prints the caveat three times.

  Gated across a real process boundary, not only through serde: the round-trip
  test serialises inside one build and so cannot catch a worker binary that never
  fills the field, while `a_skipped_card_warning_survives_the_wire_to_a_real_worker`
  dispatches to `fnec worker --stdio` as an actual subprocess.

  **Deployed workers still need upgrading.** An older one sends no warnings and
  the controller prints none — the field cannot conjure a caveat the worker never
  transmitted.

- **A receive-only deck was refused for a source it does not have** (FND-035).
  `validate::source_risk_geometry_error` read every `EX` card with no type
  filter, so a plane wave's NTHETA and NPHI — which live in the fields a driven
  source uses for tag and segment — could match a short fat segment and reject
  the deck outright. On **every** frontend, since the check reaches
  `geometry_error` and so `diagnose`.

  Demonstrated on a deck with no driven source anywhere: `exit 1`,
  `unsupported source-risk geometry: EX on tiny segment tag 1 seg 2`. There is no
  source on that segment. It now solves.

  `feedpoint_at_junction_warnings` had the same shape with a plane-wave-only
  skip, so an unrecognised `EX` type counted as a feedpoint and could earn a deck
  a junction-feed caveat it had not earned. Both now go through
  `nec_solver::feedpoints`, which is the FND-031 seam — a current source stays
  included in both, because a current source on a junction has its feed current
  split across the joined wires exactly as a voltage source does.

  `source_risk_geometry_error` now takes `&NecDeck` rather than `&[Card]` — a
  breaking change to `nec_solver`'s public signature. The crates are
  workspace-versioned and not published independently, so nothing outside this
  repository can be affected today; noted because that stops being true the day
  they are.

  An `EX` type fnec does not recognise is no longer refused *here*. It is still
  refused, by `build_excitation`, with a message that names the type instead of
  blaming a segment whose meaning for an unknown type is itself unknown — and
  that is what the GUI and the Python bindings already reported, since both call
  `build_excitation` before `geometry_error`. So this also makes the three
  frontends agree on a deck they previously described differently.

  Each negative control ships with a **positive control on the same geometry**:
  put a real source on that segment, or a real feed on that junction, and the
  check must still fire. Without them a check that had simply stopped working
  would pass. New fixture `corpus/receive-planewave-fat-segment.nec`, gated
  end-to-end at the CLI rather than only in a unit test, because this changes
  which decks are *refused*.

- **One answer to "which `EX` card is the feedpoint"** (FND-031). Eight sites
  decided this for themselves, with four different filters, and two of the
  differences were bugs.

  The worker skipped every `EX` that was not type 0 — while `build_hallen_rhs`,
  which the worker calls, *drives* a type-5 card as a delta gap. So it assembled
  the physics for a type-5 source, solved it, and then refused to read the answer,
  reporting "no EX type-0 card found in deck". A deck the CLI and the Python
  bindings both solve to **74.242874 + j13.899516 Ω** was rejected outright by
  `--hosts`. And the GUI and the bindings filtered nothing at all, so a plane wave
  standing ahead of the driven source had its NTHETA/NPHI read as a feedpoint tag
  and segment — grid dimensions reported as an antenna location.

  `ExcitationKind::feedpoint_role()` now classifies the card and
  `nec_solver::feedpoints` / `first_delta_gap_feedpoint` answer the deck-level
  question. It is a **classification, not a predicate**, because no single boolean
  serves every caller: a type-4 current source is not a delta gap but *is* a
  feedpoint, priced from the solved port voltage and corpus-pinned at
  74.23 + j13.9 Ω under PH8-CHK-001 — a seam filtering on "voltage source" would
  have silently deleted that row. (That was the design first proposed here, and
  review caught it before any code was written.)

  The three RHS builders keep their own loops and their `UnsupportedType` error
  channel — building an RHS is a different question from naming a feedpoint — but
  no longer their own *policy*: all three `match` on the role with **no wildcard
  arm**, so a new excitation type breaks the build in three places instead of
  falling into whichever branch happened to be last.

  The distributed diagnostic added in #395 and the worker's extraction are now the
  same call. That parity was a comment asking two files to be kept in step, and
  they diverged twice inside a single review.

  New fixture `corpus/dipole-planewave-then-source-51seg.nec`, which pins
  *resolution* rather than a value: a deck carrying a plane wave routes to the
  receive path, so its driven-feedpoint impedance is degenerate by design.

  One behaviour change comes with it, in the right direction but not yet with the
  right words: a current-source-only (`EX 4`) deck now **errors** in the GUI and
  `fnec_py`, where the old unfiltered loop solved a zero RHS and reported `V/I`
  from it as an impedance. Neither frontend can price a current source — that
  needs the solved port voltage — but the message they raise names the wrong
  problem, so FND-038 tracks giving them the named rejection the worker got here.

  Three sites are **not** covered and are recorded rather than quietly left:
  `validate::source_risk_geometry_error` (FND-035 — no filter, so a plane wave can
  spuriously *reject* a valid receive deck on every frontend),
  `feedpoint_at_junction_warnings` (FND-035), and the MPIE session's own lookup
  (FND-037, which admits current sources and unrecognised types as delta gaps).
  They change which decks are refused, which wants its own negative controls.

- **Every frontend now warns when a result is physically impossible** (FND-014).
  A passive antenna cannot have a negative input resistance, so `Re(Z) < 0` on the
  Hallén path means the reported impedance is unreliable. The check was private to
  the CLI with a single call site, so the GUI, the Python bindings and a `--hosts`
  run returned that number with no caveat at all. An inverted-V fed away from its
  apex reports **-5.973 - j1122.555 Ω**: the CLI has flagged it since PH9-CHK-005,
  the other three said nothing.

  `nec_solver::validate::negative_resistance_warning` is now the shared seam,
  reached by every frontend — the worker's share of it runs controller-side, for
  the reason below. It is the one *post*-solve check in that module and is documented as the exception —
  deliberately **not** part of `diagnose`, which the GUI calls on every keystroke
  with no matrix in hand and which must stay solve-free.

  Three details worth stating, because each was a decision rather than an
  oversight. The distributed path is covered **controller-side**, not in the
  worker: a worker is a separately installed binary, so a warning that lived only
  there would go silent against an older one — reproducing the finding under
  version skew. The MPIE arm stayed in the CLI, because its message is a claim
  about that binary's solver arsenal rather than about the deck. And the GUI sweep
  gets **one aggregate line** naming how many points went negative, not a
  per-point warnings field: the cause is a property of the geometry and does not
  vary with frequency, so per-point strings would repeat one diagnosis up to
  `MAX_SWEEP_POINTS` times while restating values the point already carries.

  New fixture `corpus/inverted-v-negative-r-freesp.nec` — deliberately *not* a
  parity case; its number is known-wrong, and that is the point.

  A known trade, recorded rather than discovered later: `fnec_py`'s sweep now
  raises one `UserWarning` per negative point, because the message embeds `Re Z`
  and its dedup keys on exact text (FND-032). The GUI aggregates for this reason;
  the bindings do not yet.

  `NaN` is deliberately **not** caught here: the sentence would read "has negative
  resistance (Re Z = NaN Ω)" and blame a junctioned geometry that is not the cause.
  A `NaN` impedance is a non-converged solve and wants its own diagnostic
  (FND-030). One predicate, `is_negative_resistance`, now decides this for the
  shared seam, the CLI's MPIE arm and the sweep counter alike, so they cannot
  disagree about a single value.

- **A negative-resistance deck could be sent to a solver that rejects it**
  (FND-029). The diagnosis offered `--solver mpie` as a cross-check without asking
  whether the MPIE can take the deck. `validate::mpie_compatible_deck` exists for
  exactly this and `unsupported_topology_warning` already obeyed it, but the
  CLI-private copy did not — so a junctionless deck carrying an `LD` card was
  pointed at a solver that refuses `LD` outright. Latent while the check reached
  one frontend; promoting it to a shared seam would have spread it to three more.
  Found in design review, before the code was written.

- **All frontends now apply the same deck stamps** (FND-015, FND-023).
  `build_nt_stamps` was called only from the CLI, so an `NT` deck solved to
  70.633 + j14.009 Ω there and 74.243 + j13.900 Ω — the plain-dipole answer —
  through the GUI, the Python bindings and the remote worker. `LD`, `TL` and `NT`
  now come from one seam, `nec_solver::build_deck_stamps`, used by all six
  assembly sites and by the GUI's warnings-only path, so the caveats shown and the
  stamps applied can no longer describe different card sets.

  The same change fixes `--exec gpu` discarding stamps (FND-023). The GPU-resident
  path re-fills and solves on the device, so every host-side stamp is dropped when
  it succeeds — and both gates guarding it asked *which card types are present*
  from separately maintained lists, the CLI's omitting `NT`. They now ask
  `DeckStamps::is_identity()` — whether the deck actually stamps anything — and the
  CLI additionally declines the device path when `--loads-config` supplied Laplace
  loads, which the gate cannot see. Verified on hardware: an `NT` deck gave
  74.234 + j13.898 Ω under `--exec gpu` against 70.633 + j14.009 Ω on the CPU, and
  `--exec gpu --loads-config …` returned the *unloaded* 74.234 + j13.898 Ω where
  CPU gives 442.655 − j971.944 Ω — a load the user explicitly passed, discarded.
  Both now match `--exec cpu` exactly, while a deck that stamps nothing still
  reaches the device: a plain dipole gives 74.234166 Ω under `--exec gpu` against
  74.242874 Ω on the CPU, the f32 signature that shows the gate is declining
  rather than the adapter being absent — and that 74.234166 is exactly what the
  `NT` deck used to return.

  Two smaller behaviour changes come with it. A deck whose `LD` or `TL` cards
  stamp *nothing* — a malformed `TL`, an unsupported `LD` type, an `LD 4` with
  R = X = 0 — is no longer forced onto the CPU by the mere presence of the card,
  so under `--exec gpu` it now takes the device path and its f32 arithmetic
  (within the divergence rejection added in #373). And an unsupported-`LD`
  warning was pushed once per matching segment, so an `LD 9` spanning 21 segments
  printed 21 identical lines; the seam deduplicates, and it prints once.

  **Deployed remote workers are not updated by this.** A worker is a separately
  installed binary; an older one keeps ignoring `NT`, so a mixed pool will disagree
  with a local solve until every worker is upgraded.

- **`--hosts` with `--loads-config` silently dropped the loads** (FND-025).
  `run_distributed_solve` takes no Laplace parameter and the worker protocol
  carries no field for them, so a distributed run of a loaded deck returned the
  *unloaded* impedance — FND-023's signature one layer up, and on the CPU path
  too. The combination is now rejected before any host is contacted. Found by the
  strong-model review of the FND-023 fix, which declined to accept "the
  user-passed-load-discard class is fixed" while this one stood.

- **`--hosts` with `--ground-solver sommerfeld` silently ignored the flag**
  (FND-027). Same shape, second instance: `run_distributed_solve` does not take
  it and the worker derives its ground model from the deck alone, so a
  distributed run returned the uncorrected reflection-coefficient impedance with
  no warning. On `corpus/dipole-gn2-near-ground-51seg.nec` that is
  92.266 + j13.617 Ω against 95.524 + j12.166 Ω with the PH9-CHK-006 correction —
  a 3.26 Ω change for a flag the user passed explicitly. Also rejected now. The
  review found this by asking which *other* flags the distributed path drops the
  same way, rather than accepting the first instance as the whole defect; the
  remaining flags were swept and are either rejected loudly by the worker,
  applied before the branch, or performance-only.

- **The path-inventory checker was satisfied by its own comment.** It validated
  only backticked names of 15+ characters, so the invented symbol `solve_task` —
  a function that never existed — sat in the inventory and the findings ledger
  through two reviews without the gate noticing. Tightening it to any snake_case
  identifier exposed two further ways it confirmed whatever it was given: it
  substring-matched, so a truncated name resolved to the real one it prefixes, and
  it searched `docs/` and `scripts/`, so a name resolved either to its own mention
  in the file under check or to the examples in the checker's own explanatory text.
  Now whole-word, source-tree-only, and sabotage-verified against both (FND-022).

- **A distributed solve no longer skips pre-solve validation** (FND-013). `--hosts`
  returned from `main()` *before* the validation block, and the worker went from
  `build_geometry` straight to the solve, so a deck the CLI refuses locally was
  dispatched to every worker and solved — the worker returned 49.53 − j173.05 Ω for
  wires crossing mid-span. The check is now one shared block **above** the
  `--hosts` branch, which also puts it ahead of `WorkerPool` construction: the pool
  spawns an SSH process per host the moment it is built, so a check placed inside
  the distributed function would contact every host before noticing the deck was
  never solvable. The worker validates independently too — it is a separately
  installed binary, possibly a different version, so a controller cannot speak for
  it — reporting `UnsupportedConfig` rather than a geometry error, which would have
  crossed the wire mislabelled as `parse_error`. The distributed path also now
  emits the unsupported-topology caveat it never saw.

- **The CLI test suite no longer leaks temp decks.** Six integration-test files
  wrote uniquely-named decks to the system temp directory and never removed them,
  while the other eighteen cleaned up. Repeated `cargo test --workspace` runs left
  **437** stray `fnec-*` files in `/tmp`. They now use a shared `common::TempDeck`
  guard that deletes on drop — so it also cleans up after a *panicking* test, which
  the trailing `fs::remove_file(&path)` convention does not. A full workspace run
  now leaves 6 fixed-name GUI fixtures that overwrite rather than accumulate,
  down from ~437 unique files (FND-017).

- **The GUI's warning marker rendered as an empty box.** `⚠` (U+26A0) has no glyph
  in iced's default font, so every caveat in the Solve panel had been drawn with a
  tofu box in front of it — since well before the caveats strip existed. Found by
  actually looking at a screenshot; the tests could not see it. All three sites now
  use plain `warning:` / `error:` text, matching what the CLI prints. Box-drawing
  (`─`) and `Ω` do render, so the rule is to stay inside what the shipped font
  covers rather than assuming symbol support.

- **Corpus reference values now carry per-case provenance, and the file-wide claim
  they replace was wrong for 37 of 48 cases.** `reference_engine_version` asserted
  one engine version for the whole corpus; the cases were in fact last produced by
  builds ranging from 0.2.0 to 0.9.0, across ten dates. Each case now records
  `last_produced_on` and `last_produced_in` — the date and workspace version of the
  commit where its stored values *last changed* — derived from git history by
  `scripts/derive-corpus-provenance.py`, which replays every commit that touched
  the file and fingerprints each case's own subtree. A new CI step re-checks it, so
  a case added without provenance, or one whose values change without a re-derive,
  fails the build. Derived rather than asserted: it can be re-run and disagreed
  with.

- **The GUI shows deck caveats on every tab, not just the Solve panel.** The
  warnings `nec_solver::validate` produces describe the *deck* — its geometry, its
  ground model, its topology — but only `impedance_view` rendered them, so a user
  who ran nothing but sweeps or patterns saw none of it and had no way to know the
  numbers on screen were flagged as unreliable. A deck-caveats strip now sits above
  the tab content, populated by `solve::deck_warnings` whenever any action reads
  the deck, and cleared when the deck path changes so stale caveats never describe
  the wrong file. The strip and the Solve panel read from the same source, so they
  cannot disagree.

- **The negative-resistance warning no longer blames a cause the deck cannot
  have.** It offered "commonly a junctioned-geometry limitation (see PH9-CHK-002)"
  unconditionally, so a deck containing a *single straight wire* — no junction
  anywhere in it — sent the reader after a cause that is not present. A badly
  under-segmented 40 m wire (3 segments over ~1.9 λ) reproduces it at −162.5 Ω.
  The explanation is now chosen from `nec_solver::validate::has_wire_junction`,
  which uses the same merged-conductor grouping the junction warning does, so the
  two cannot disagree; a junctionless deck is told the usual cause does not apply
  and pointed at a cross-check instead. Where a junction really is present the
  junction explanation is unchanged.

### Docs

- **Roadmap `GAP-015` corrected from Done to Partial** (FND-006). Its acceptance
  criterion asks for Markdown project import/export *"with documented schema,
  round-trip stability tests, and explicit CLI/API entry points"*, and it was marked
  Done citing only the library functions and their tests. No frontend imports
  `nec_project` — `apps/nec-cli/Cargo.toml` declares it as a dependency that is
  never used, which is now logged separately as FND-016. The library half is
  delivered; the half the criterion names is not, and the row now says so.

## [0.14.0] — 2026-08-23 — Frontend validation parity + GPU and MPIE correctness

Every finding of the 2026-07-19 project review is closed in this release. The
headline is correctness rather than features: three separate paths were returning
answers that were quietly wrong — `--solver mpie` on one legal way of writing a
deck, `--exec gpu` on larger decks, and the GUI and Python bindings on geometry the
CLI refuses outright.

**Breaking:** `nec_model::card::NeCard` is renamed, and the Python bindings now
raise on decks they used to solve. Both are covered by the migration guide in
`docs/releasenotes.md`.

### Added

- **`nec_solver::validate` — a shared pre-solve validation module** (review-260719
  FIND-004/006/007/008, step 1 of 3). The hard geometry rejections (wires crossing
  mid-span, a source on a degenerate segment, a wire reaching an active ground) and
  the geometry/ground warnings lived inside the CLI binary, where the GUI and the
  Python bindings could not reach them — so a deck the CLI refused outright solved
  silently and wrongly on the other two frontends. They are now pure functions of
  `(&NecDeck, &[Segment], &GroundModel, freq_hz)` that *return* diagnostics
  (`nec_model::ValidationDiagnostic`) instead of printing them, with `diagnose()`
  as the one-call entry point for a frontend. The CLI delegates to them and its
  message text is unchanged, byte for byte, as its contract tests require. Wiring
  the GUI and the Python bindings follows in separate changes.

### Changed

- **`nec_model::card::NeCard` is renamed `NearFieldCard`** (review-260719
  FIND-012). `Card` has both `Ne(NeCard)` and `Nh(NeCard)`: NEC-2 gives the two
  cards an identical field layout, so one struct is right — but naming and
  documenting it as the *electric* field card meant an `NH` card was carried in a
  type whose docs said it meant something else. The struct now describes the
  observation grid, which is what it holds, and the requested quantity stays where
  it belongs: the `Card::Ne` / `Card::Nh` variant. A breaking change to
  `nec_model`'s public API; every in-repo consumer (parser, GUI deck writer, the
  Python bindings) is updated and compiles.

- **A distributed sweep now uses every worker at once** (review-260719 FIND-009).
  `WorkerPool::dispatch` blocks until one worker answers, and `--hosts` drove it
  one frequency point at a time, so N−1 workers sat idle: M points cost
  `M × latency` instead of `M/N × latency`. The new `dispatch_batch` gives each
  worker a thread pulling from a shared cursor, so a fast node takes more work than
  a slow one without any scheduling policy. Measured on 8 tasks over 4 local
  workers: **9.25 s → 2.47 s** (3.75×, against an ideal of 4×).

  Failure handling is unchanged: a worker that errors is dropped from the pool and
  the task it was holding is retried on a survivor rather than lost. Results are
  indexed by task, so report order does not depend on which worker finished first —
  only the `worker=` diagnostic label varies, which was never a stable contract.

- **The wgpu device is built once per process, not once per kernel call**
  (review-260719 FIND-005). Every GPU entry point independently called
  `Instance::new` + `request_adapter` + `request_device`, so a frequency sweep paid
  full device initialisation **twice per frequency point** — 20 initialisations for
  a 10-point sweep, measured. A 10-point sweep of a 301-segment dipole under
  `--exec gpu` goes from **5.30 s to 4.17 s** (21 %), with `--exec cpu` unchanged at
  1.70 s over the same runs. The solved impedances are byte-identical to the
  pre-change build.

  Two call sites deliberately keep building their own: the two
  `force_fallback_adapter: true` probes, which select the software adapter on
  purpose, and `microbench_zmatrix_dispatch`, which **times** device acquisition as
  one of its reported metrics — handing it a cached device would corrupt the
  measurement it exists to produce. A device lost mid-run drops the cached context
  so the next solve rebuilds, rather than pinning the rest of the process to the
  CPU fallback.

  Note this does not make `--exec gpu` faster than `--exec cpu` on this hardware
  (4.17 s vs 1.70 s); it removes one specific overhead. The accuracy gate above
  costs part of it back.

- **The defensive guards flagged as untested now have tests** (review-260719
  FIND-014/016), 26 cases across four modules. `nec_solver::network` had **no tests
  at all** — its seven `NT` rejection paths (short card, non-integer identifiers,
  non-numeric admittances, either endpoint missing, both endpoints on one segment,
  singular admittance matrix) are now covered, along with the supported path
  checked against `[Z] = [Y]⁻¹`. `nec_solver::tl` gains its five rejection paths,
  and `nec_project::from_markdown` its six. Each rejection mutates one field of a
  fixture that is separately asserted to be *accepted*, so a failure means the
  guard fired rather than the fixture being broken.

  For FIND-016, `probe_capability` still needs a reachable host and stays untested,
  but the part that can actually be wrong — parsing what comes back — is split out
  of the SSH call into `parse_cpu_threads` / `parse_gpu_available` and tested,
  failure defaults included. Those defaults matter: a node parsed as having zero
  threads would drop out of scheduling entirely, and an erroring GPU probe must
  never promote a node to GPU-capable.

- **A test-infrastructure race that could fail any CI run.** `exec_modes`' drop-in
  alias paths were keyed on `(alias_name, nanoseconds)`, but six matrix tests loop
  over the *same* alias-name list in parallel — two threads could take one name in
  the same nanosecond, and the loser's `fs::copy` then failed with `ETXTBSY`
  because the winner was already executing that file. It took down this release
  branch's first coverage run. The key now carries a process-wide counter. (#379)

### Fixed

- **`--solver mpie`: feedpoint impedance no longer depends on `GW` direction.**
  The MPIE's nodal basis takes its reference current direction from the incidence
  order of the fed node's two arms. When the driven segment's `GW` card is written
  *outward* from the shared node — an apex-fed inverted-V entered as two `GW`
  cards that both start at the apex — that direction opposes the segment's own
  tangent, and the CLI's rebuilt `V/I` came out negated: a physically impossible
  **negative resistance** (−40.6 − j8.0 Ω) for the same antenna the end-to-start
  form solved correctly at +40.7 + j8.1 Ω (nec2c 43.5 + j12.4). The solve is now
  re-referenced to the `EX` source polarity. The library's own `MpieSolution::z_in`
  was always correct — only the CLI rebuild lost the sign — so no validated
  library result changes. The negative-resistance tripwire is now also armed on
  the MPIE path (previously `hallen`-only), so a defect of this shape cannot pass
  silently again.

- **`--exec gpu` no longer reports a diverged solve as a result.** The GPU-resident
  Hallén solve is f32, and its normal-equations form squares the condition number,
  so it loses accuracy as the segment count grows. Nothing checked the answer: on a
  301-segment λ/2 dipole one frequency point came back at 101 Ω against the CPU's
  75 Ω, another at **−1.98 Ω** — a negative resistance for a passive antenna — and
  a 151-segment deck was off by 7 %. The 2 Ω tolerance the shader header claims
  "the host validates" existed only in a 51-segment parity test, never in the
  production path.

  The shader now returns its own relative residual `‖y − Mx‖ / ‖y‖` and the host
  rejects a non-converged solve, falling back to the f64 CPU solve with a warning.
  The threshold (`1e-4`) is derived from measurement rather than picked: across
  51–301 segments every accurate solve sits at or below 7e-5 while the smallest
  inaccurate one is 8.9e-4, an order of magnitude clear. After the gate, `--exec
  gpu` matches `--exec cpu` within 0.6 Ω at every size tested, and the negative
  resistances are gone.

  The residual pass and the added CPU fallbacks cost some of the device-caching
  win back: the 10-point 301-segment sweep runs ~4.9 s against 4.2 s ungated and
  5.3 s before either change. `--exec cpu` remains faster (~1.7 s) on this
  hardware.

- **`--ground-solver sommerfeld` diagnostics now tell the truth about what ran.**
  The low-height finite-ground warning ("…does not model the Sommerfeld surface
  wave") was unconditional on height and ignored `--ground-solver`, so it fired
  even when the Sommerfeld correction *had* been applied — denying the very
  surface wave the reported `Z` included. It is now suppressed once the correction
  actually applies. Conversely, the correction covers straight wires only and used
  to decline bent or mixed geometry **in silence**, leaving the user believing they
  had the surface wave when they had the reflection-coefficient result; a declined
  request now warns and points at `--solver mpie`. A request that was never made
  is not a decline, and a declined request keeps the low-height warning.

- **The GUI now applies the same pre-solve validation as the CLI** (review-260719
  FIND-006/007, step 2 of 3). It went straight from `build_geometry` to
  `solve_hallen`, so a deck the CLI refuses outright — wires crossing mid-span, a
  source on a degenerate segment, a wire reaching into an active ground — solved
  silently in the GUI and displayed a wrong impedance. All three GUI solve paths
  (impedance, sweep, currents/pattern) now reject it, so the pattern views cannot
  draw a plausible-looking result for geometry the impedance view refuses. The
  warning set is widened to the CLI's: low-antenna-over-finite-ground, feedpoint on
  a junction, unrecognised `GE I1`, and the parser's own warnings, which the GUI
  used to discard. Both frontends read their message text from
  `nec_solver::validate`, so they can no longer drift apart.

  Still GUI-side gaps, unchanged here: the sweep, pattern and currents views render
  no warnings (only the impedance panel does), and the GUI remains Hallén-only —
  the topology warning names the CLI's `--solver mpie` rather than offering a
  solver choice.

- **The Python bindings now validate too, and are finally covered by CI**
  (review-260719 FIND-004, step 3 of 3). `fnec_py.solve_deck_str` /
  `sweep_deck_str` went from `build_geometry` straight to `solve_hallen`, so a deck
  the CLI refuses outright returned a plausible-looking impedance; those decks now
  raise `RuntimeError` with the same message the CLI prints. Non-fatal caveats — an
  unreliable topology, a very low antenna over finite ground, parser warnings, and
  the load/TL builder warnings the bindings used to discard — are raised as Python
  `UserWarning`s, so they show by default and can be filtered or escalated with the
  standard `warnings` module. A sweep emits each distinct caveat once rather than
  once per frequency point.

  `bindings/fnec_py` is excluded from the cargo workspace, so **every `--workspace`
  CI job skipped it** — it could be broken by any `nec_solver` API change with
  nothing noticing until someone built a wheel by hand. A new `python bindings` job
  runs fmt, clippy `-D warnings`, a maturin build and the pytest suite. Python is
  pinned to 3.13, the newest CPython pyo3 0.23 supports.

- **`docs/cli-guide.md` parity sweep** (review-260719 FIND-001/002/003). The guide
  had drifted roughly ten minor versions behind the code. The synopsis and options
  table now match the binary's own `USAGE` — `--ground-solver`, `--output-format`
  and `--hosts` were entirely undocumented — `--ex3-i4-mode` is documented as the
  obsolete no-op it is rather than as a behavioural switch, and the card
  quick-reference is resynced with the authoritative `docs/card-support-matrix.md`
  (EX 1–5, PT, NT, TL, GN, NE/NH). Also corrected: the `hallen` section still said
  non-collinear geometry was rejected, the `mpie` section still scoped near-ground
  currents to a straight horizontal wire, the TL section still called lossy lines
  deferred, and the Notes still called GPU acceleration unwired. Two claims were
  written from *measured* behaviour rather than existing prose — `--hosts` has no
  local fallback (missing file or unreachable worker exits 1), and
  `--ground-solver sommerfeld` corrects any straight wire, not only a horizontal
  one, while declining bent geometry silently.
- The 2026-07-19 multi-agent project review is now committed
  (`docs/dev/reviews/review-260719.md`) with a remediation-status block, so it
  reads as a dated snapshot rather than an open worklist.

- **Corpus reference provenance corrected** (review-260719 FIND-015, though not in
  the way it was reported). `reference_engine_version` records *which engine
  produced the stored reference values*; the workspace being at 0.13.0 does not
  make 0.13.0 the right value, and bumping it would have claimed a regeneration
  that never happened. The real problems were that 48 cases accumulated across many
  releases all carry one provenance string, and that the documented example in
  `docs/nec-requirements.md` showed two keys (`schema_version`, `last_updated`) the
  file does not have. The field is now marked as the initial baseline, a
  `provenance_note` records that later cases are not separately stamped, and the
  example matches the real file. Per-case provenance remains unrecorded — the
  substantive gap, and larger than the review item.
- **The 2026-07-19 review is fully dispositioned.** Every finding is now closed
  with evidence, including the four that did not become code changes, each with the
  reasoning recorded rather than silently dropped. The review itself is committed at
  `docs/dev/reviews/review-260719.md`.

## [0.13.0] — 2026-08-23 — Laplace loads + Leeson taper + project-quality hardening

Two new user-facing features from the pymininec cross-validation review, plus a
substantial project-quality pass (CI, traceability, coverage). The default Hallén
solver and the validated corpus are unchanged.

### Features

- **Laplace-domain loads** (`--loads-config <file.toml>`): an arbitrary rational
  series load `Z(s) = N(s)/D(s)` (`s = jω`), generalising the LD 0–5 lumped loads
  and covering matching networks, traps with parasitic R, and curve-fitted loads.
  Hallén/pulse paths; reproduces the equivalent `LD` network to numerical
  tolerance. Rejected on `--solver mpie`. (#357)
- **Leeson step-tapered-radius correction** (`fnec taper --sections "<dia>,<len> …"`):
  replaces a stepped-diameter (telescoping-tubing) element with its equivalent
  uniform-diameter element, per D. B. Leeson, *Physical Design of Yagi Antennas*
  ch. 8. Validated to the digit against the book's worked example. (#360)

### Fixes

- **GPU readback** now degrades to the CPU path on a device-lost / dropped-map
  failure after dispatch instead of panicking. (#355)

### Project quality

- **Core CI** — fmt / clippy `-D warnings` / test / `cargo audit` / `cargo deny` /
  docs contract on every PR (previously local git hooks only), a **coverage floor**,
  SHA-pinned actions, and least-privilege workflow permissions. (#350, #352, #356)
- **Machine-enforced requirements traceability** — a machine-readable
  `docs/project/requirements.toml` register bound to tests by `// VERIFIES: <ID>`
  comments, with a GAP/dangling checker in the test gate and a generated matrix. (#354)
- **Docs** — pymininec reference, frontmatter-validator scope fix + stale
  cli-guide version, the 2026-08-21 gap review, and the Sommerfeld–Norton "Level 2"
  DCIM scoping + a validated Python prototype (studies). (#351, #353, #358–#363)

### Known limitations

- Unchanged from 0.12.0. `fnec taper` is for linear, essentially unloaded elements
  within ~±15 % of self-resonance; Laplace loads and the taper subcommand are CLI
  features (not wired into the GUI).

## [0.12.0] — 2026-07-13 — GPU 3-D antenna workbench (GUI redesign) + pre-release correctness fixes

The headline is a full redesign of `nec-gui` into a **GPU-accelerated 3-D antenna
workbench** on iced 0.13 (10 phased increments, GUI-CHK-001..010), plus a
pre-release review pass that fixed several latent solver-math and GUI-honesty
bugs. The CLI, the default Hallén solver, and the validated corpus are unchanged.

### Added

- **3-D antenna workbench GUI (`nec-gui`).** A resizable single-window workbench:
  a persistent **wgpu 3-D viewport** (wire geometry, current-magnitude coloring,
  translucent radiation-pattern lobe; orbit / zoom / pan / reset; axes & ground-grid
  toggles) beside task tabs. (#315–#321, #336)
- **Streaming frequency sweep with a live chart.** The sweep streams point-by-point
  into an **SWR / |Z|-vs-frequency canvas plot** with a draggable frequency cursor
  and readout. (#332, #333, #334)
- **Visual deck editor.** Edit `GW` wires and `EX`/`GN`/`LD`/`FR` control cards in
  tables (pick-lists for enumerated fields), **add/remove** cards, **undo/redo**
  (Ctrl+Z / Ctrl+Shift+Z), live 3-D preview on every valid edit, **Apply + Solve**,
  and **Save / Save as…**. Backed by a new NEC deck **writer** (`deck_write`,
  round-trip-tested against the corpus). (#323, #324, #326, #328, #329, #331)
- **Native file dialogs** (Browse / Save as, via `rfd`) and **session persistence**
  (deck/vars paths, sweep range, chart metric, camera pose, view options restored on
  restart). (#337, #338)
- **RP `XNDA` A-digit average power gain** (#314) and **spherical `NE`/`NH`
  near-field grids** (#313).
- **`--solver mpie` composition** with JSON output, frequency sweep, and
  ground-pattern paths; the Hallén guard now recommends `--solver mpie` for
  degree-3 junctions and closed loops. (#311, #312)

### Fixed

- **LD type-5 wire conductivity** used a dimensionally wrong formula (Ω·m, ~10⁴–10⁵×
  too small, no reactance). Replaced with the exact round-wire skin-effect internal
  impedance (DC ↔ surface-impedance limits). (#340)
- **MPIE ignored the `EX` source voltage** — feedpoint impedance was scaled by V for
  any deck with a source voltage ≠ 1 V. Now voltage-independent. (#341)
- **MPIE** warns on mixed wire radii (single-radius kernel) and no longer
  double-counts the Sommerfeld surface wave under `--ground-solver sommerfeld`. (#342)
- **`AXIAL_RATIO`** reported `|Eθ|/|Eφ|` (not an axial ratio); now the Stokes-parameter
  polarization axial ratio. (#343)
- **GUI no longer solves silently-wrong geometries.** Junction/loop/deferred-ground
  and unsupported-load caveats are surfaced on the Solve tab (the GUI runs Hallén;
  it recommends the CLI `--solver mpie`). (#344)
- **GUI robustness:** a runaway sweep is capped instead of freezing the app (#345);
  the MPIE rejects empty/zero-length geometry instead of panicking (#346); the
  viewport pane no longer overflows the window (#322); magnitude bars render as
  widgets, not tofu block characters (#319).

### Known limitations

- The GUI runs the **Hallén** solver only; junctions, closed loops, and near-ground
  currents over finite ground are flagged with a ⚠ and should be solved with the CLI
  (`fnec --solver mpie`).
- GUI rendering (the wgpu viewport + canvas plot) is exercised by the visual gate
  (`cargo run -p nec-gui`); all non-rendering logic is headless-tested
  (workspace coverage 82%).

## [0.11.0] — 2026-07-10 — MPIE second solver + Sommerfeld surface-wave ground

This release ships two large Phase-9 efforts. The headline is a **second solver**,
`--solver mpie` (a subsectional mixed-potential EFIE), which retires the three
frontiers the Hallén architecture structurally could not reach — degree-3 (T/Y)
junctions, closed loops, and near-ground currents/patterns. Alongside it, the
**Sommerfeld surface-wave ground** is available on the Hallén path as an opt-in
feedpoint-Z correction, `--ground-solver sommerfeld`. Every increment was
de-risked in Python and validated against live nec2c before landing. The default
Hallén path is unchanged, so the validated corpus is untouched.

### Added

- **`--solver mpie` — subsectional mixed-potential EFIE (PH9-CHK-007).** An opt-in
  second solver with a piecewise-linear (triangle) current basis that carries the
  vector and scalar potentials separately (the Hallén reduction folds the scalar
  potential into a per-wire homogeneous term and so cannot represent it). This
  reaches geometry classes the Hallén path guards or mis-solves:
  - **Degree-3 (T/Y) junctions** — Kirchhoff's current law is satisfied by the
    junction basis itself (N−1 arm-pair "dipole" bases per degree-N node), so a
    symmetric Y-junction converges monotonically to nec2c (R 68.75/69.33/69.84 at
    N=10/20/40 → 71.5 Ω) where the entire-domain Hallén prototype *diverged* past
    80 Ω.
  - **Closed loops** — a cyclic all-degree-2 chain the same basis handles with no
    endpoint condition; a 1λ square loop converges to nec2c 109.7 − j146.2.
  - **Near-ground currents/patterns (Sommerfeld in the Z-matrix)** — the reflected
    mixed-potential kernels (horizontal) and a reflected-E-field-dyadic reaction
    (any straight or bent orientation) put the surface wave into the *current
    solution*, not just the feedpoint Z: a horizontal λ/2 dipole over GN2
    reproduces nec2c to <8 %, a vertical dipole to ~7 %, and an inverted-V captures
    the surface-wave shift.
  - Because it keeps the scalar potential, the MPIE's absolute reactance tracks
    nec2c without the Hallén ~32 Ω offset (a λ/2 dipole reports 74 + j42 Ω vs
    Hallén's 74 + j5 Ω). Free-space patterns/gain reuse the existing radiation sum
    (λ/2 dipole 2.15 dBi, planar Y-junction 1.94 dBi = nec2c). Models geometry +
    voltage sources (`EX` type 0); `LD`/`TL`/`NT`, plane waves, and current sources
    are rejected on this path. New `crates/nec_solver/src/mpie.rs`; wired through
    `--solver mpie`. See `docs/mpie-solver-scope.md` and `docs/cli-guide.md`.

- **`--ground-solver sommerfeld` — Sommerfeld surface-wave near-ground impedance
  (PH9-CHK-006).** An opt-in correction on the Hallén path that upgrades the
  feedpoint impedance of a straight wire over finite ground from the
  reflection-coefficient (RCM) approximation to the exact Sommerfeld half-space
  (nec2c GN2), including the surface-wave sign flip below ~0.05 λ that the scalar
  model gets wrong. Default `rcm` is unchanged (zero behavior change). Built on a
  validated 1-D Sommerfeld reflected-field kernel and its arbitrary-orientation
  dyadic (`crates/nec_solver/src/sommerfeld.rs`). See
  `docs/ph9-chk-006-sommerfeld-ground.md`.

### Notes

- The MPIE and Sommerfeld ground solver are **opt-in**; the default Hallén +
  scalar-Γ paths are unchanged, so the validated corpus and every existing gate are
  untouched (zero regression).
- Out of scope on the MPIE ground path: wires that cross the `z = 0` plane (buried
  geometry, a different physical problem).

## [0.10.0] — 2026-07-08 — Phase 9: general junction basis, junction receive/current-source, near-ground impedance
### Added

- **Near-ground impedance accuracy boundary + low-height guard (PH9-CHK-006)** — a
  height sweep against nec2c (reflection-coefficient GN0 vs exact Sommerfeld GN2)
  characterizes where fnec's finite-ground impedance is trustworthy: it is genuinely
  accurate (≈ Sommerfeld, within ~10 %) for antenna heights ≥ ~0.2 λ — now gated
  (`ground_impedance.rs`: a 0.25 λ horizontal dipole ΔR +9.9 Ω vs Sommerfeld +11.0)
  — and degrades below, becoming unreliable under ~0.1 λ where the surface wave
  dominates (at 0.025 λ the reflection-coefficient ΔR is −24 Ω vs the +9 Ω truth — a
  sign error). `warn_if_low_finite_ground` now warns when the lowest conductor point
  is below 0.1 λ over finite ground that the impedance is a reflection-coefficient
  approximation with no surface wave. This completes PH9-CHK-006's acceptance
  criteria (accurate class gated, low-height/buried classes guarded, boundary
  documented). Notably, angle-dependent Fresnel (nec2c GN0 RCM) is **not** a
  worthwhile increment — fnec's scalar Γ already reproduces it where it matters; only
  the Sommerfeld/Norton surface wave (nec2c GN2) closes the < 0.1 λ gap, and it stays
  deferred. See `docs/ph9-chk-006-sommerfeld-ground.md`.

### Fixed

- **Near-ground feedpoint impedance had the wrong-signed ground effect
  (PH9-CHK-006)** — the method-of-images reflection term in the Hallén Z matrix
  (`matrix.rs::image_segment`) used the image current `(Jx, Jy, −Jz)` instead of the
  correct PEC image `(−Jx, −Jy, +Jz)` (Balanis Table 4-1) — the exact negation. So
  the reflected contribution entered *every* near-ground impedance with the wrong
  sign: a horizontal λ/2 dipole 0.1 λ over average ground reported 92 − j48 Ω where
  nec2c gives ≈52 + j63 Ω (radiation resistance rose over ground instead of
  dropping). The far-field image path was separately correct, so radiation patterns
  validated while impedance was silently wrong, and the ground-impedance references
  were fnec self-regressions that had pinned the buggy values. Fixed to match the
  far-field image; validated against nec2c via the ground-induced ΔZ (which cancels
  fnec's systematic reactance offset) across four geometries — ΔR sign now correct
  everywhere, near-ground vertical ΔR +18.0 Ω vs nec2c +18.0, horizontal −26 vs −27,
  PEC external-R parity tightened from ≈7 Ω to 0.93 Ω. New gate
  `crates/nec_solver/tests/ground_impedance.rs`; corpus + `ground_diagnostics`
  ground references refreshed to the corrected values. The finite-ground reflection
  still uses a normal-incidence scalar Γ (angle-dependent Fresnel / Sommerfeld remain
  deferred). See `docs/ph9-chk-006-sommerfeld-ground.md`.

- **Closed-loop / T-junction geometries no longer silently return garbage
  (PH9-CHK-002/005 guardrail)** — the conductor-path solve does not handle closed
  loops or degree-3+ (T/Y) junctions, and fnec falls back to the per-wire basis for
  them, whose result is unreliable for the whole geometry. Previously this was only
  warned when the *feed* sat on the junction, so a **loop fed mid-wire produced a
  silent, wrong impedance** (a 1λ square loop reported ≈20 − j1210 Ω vs the nec2c
  truth ≈111 − j146 Ω). A new whole-geometry guard (`classify_unsupported_topology`
  in `geometry.rs`, `warn_if_unsupported_topology` in `solve_session.rs`) now emits a
  class-specific warning (`closed loop` / `T/Y junction`) whenever the topology is
  out of scope, regardless of feed placement. A closed-loop Hallén *solve* was
  prototyped against nec2c but its periodic closure did not validate, so it stays
  deferred (guarded) rather than shipped unvalidated — see
  `docs/ph9-chk-002-general-junction.md`.

### Added

- **PH9-CHK-002 current-source junctions CLI-wired (degree-2)** — the CLI
  current-source path (`solve_current_source_hallen`) now routes degree-2 junctioned
  geometry through the conductor-path solver, so an EX-type-4 current source on a
  bent or connected antenna solves and reports a feedpoint `Z = V/i0` where it
  previously failed fast. Reducible decks keep the per-wire path; degree-3+ (T/Y) and
  closed loops fail fast with a diagnostic. End-to-end gate: a start-to-start split
  dipole's CLI current-source feedpoint `Z` (74.40 + j14.52 Ω) matches the
  voltage-source deck's `Z` (74.41 + j14.52 Ω) to ~2×10⁻⁴
  (`apps/nec-cli/tests/current_source_junction.rs`). This completes the PH9-CHK-002
  degree-2 junction work across all three excitation classes (transmit, plane-wave
  receive, current source). `docs/card-support-matrix.md` EX type 4 updated.

- **PH9-CHK-002 current-source junction solve core (degree-2)** — the conductor-path
  model now also backs the **EX-type-4 current source**, the symmetric-source cousin
  of the plane-wave receive path. Like the voltage delta-gap it needs only one
  homogeneous constant `cos(k·s)` per path (the current is symmetric about the feed)
  plus the unknown port voltage `V`; `solve_hallen_current_source_paths` applies
  `I = 0` at each path's free ends and forces `I[src] = i0`, and
  `build_current_source_shape_paths` builds the unit-voltage source shape over the
  path. Validated by internal consistency: on a start-to-start split dipole and a
  bent inverted-V the current-source `Z = V/i0` matches the voltage-source feedpoint
  impedance to ~2–3×10⁻⁴ (74.40+j14.52 Ω split, 55.51−j11.94 Ω inverted-V), with the
  forced feed current honoured exactly. Self-contained solve core (no CLI/corpus
  churn); CLI wiring is the follow-up increment. See
  `docs/ph9-chk-002-general-junction.md`.

- **PH9-CHK-002 receive-side junctions CLI-wired (degree-2, plane wave)** — the CLI
  plane-wave receive path (`solve_plane_wave_hallen`) now routes degree-2 junctioned
  geometry through the conductor-path solver, so a **receiving** bent or connected
  antenna (bend, start-to-start / end-to-end split, inverted-V) solves and emits a
  `RECEIVE_PATTERN` where it previously failed fast with `JunctionedGeometryNotSupported`.
  Reducible decks (single wires, collinear chains, parallel arrays) keep the
  validated per-wire path; degree-3+ (T/Y) and closed loops still fail fast.
  End-to-end gate: a start-to-start split dipole's receive sweep shows the correct
  z-dipole shape and matches its own transmit gain pattern by reciprocity to
  0.025 dB (`apps/nec-cli/tests/receive_junction.rs`). `docs/card-support-matrix.md`
  EX type 1 updated. See `docs/ph9-chk-002-general-junction.md`.

- **PH9-CHK-002 receive-side junction solve core (degree-2, plane wave)** — the
  conductor-path model now backs a *distributed*-excitation solver, so a
  **receiving** bent or connected antenna solves on continuous paths. A plane wave
  induces an asymmetric current, so each conductor path carries **two** homogeneous
  constants (`cos`/`sin`) with `I = 0` at its two free ends only
  (`solve_hallen_planewave_paths`); the forcing sums the incident field over the
  whole path with the traversal-sign + signed-arc-length convention
  (`build_planewave_hallen_paths`). Validated internally: a start-to-start split
  dipole (one arm reversed) reproduces the validated per-wire receive solver to
  machine precision (~1e-11) on the identical mesh, and a bent inverted-V's induced
  feed current tracks its transmit far-field by reciprocity to 1.5 % across a ~8×
  gain range. This is the self-contained solve core (new solver + validation, no
  CLI/corpus churn); routing it into the CLI receive path is the follow-up
  increment. See `docs/ph9-chk-002-general-junction.md`.

- **PH9-CHK-002 general junction basis (degree-2)** — the Hallén delta-gap solve now
  handles **any degree-2 conductor chain** — bends, start-to-start / end-to-end
  splits, and inverted-V apex feeds — not just collinear splits. `build_conductor_paths`
  walks the wire-endpoint graph into continuous *conductor paths* and the solve
  carries a per-segment traversal sign and signed arc-length, so the homogeneous
  `cos(k·s)` basis stays continuous across the junction with one shared constant per
  path (`build_hallen_rhs_paths` / `solve_hallen_paths`). A λ/2 dipole split at the
  feed now solves 74.41 + j14.52 Ω whether the join is end-to-start or start-to-start
  (was −34 − j1447); a 30°/45°/90° inverted-V matches nec2c's radiation resistance to
  2–4 %. The junction-fed feedpoint warning is suppressed for these now-correct
  cases; degree-3+ (T/Y) junctions, closed loops, and receive-side junctions remain
  guarded (PH9-CHK-005). Zero regression (594 tests). See
  `docs/ph9-chk-002-general-junction.md`.

- **PH9-CHK-004 near electric and magnetic field (`NE` / `NH` cards)** — fnec can now compute the near
  electric field on a rectangular grid of observation points (`NE I1 NX NY NZ X0
  Y0 Z0 DX DY DZ`), emitting a `NEAR_FIELD` report section. The field is the
  Hertzian-element sum over the solved segment currents (full 1/r, 1/r², 1/r³
  terms). Validated: at 200 λ it is transverse and its magnitude matches the
  independently gain-derived far field to 0.02 %; on a dipole's equatorial axis it
  is axis-polarized with the cross-component vanishing by symmetry. Point-element
  accuracy holds away from the wire surface; very-near-the-wire (extended kernel)
  and spherical grids are out of scope. The `NH` card is the exact magnetic
  companion (`NEAR_H_FIELD` section), validated by the far-field `|E| = η·|H|`
  relationship. `docs/card-support-matrix.md` `NE`/`NH` → Partial.

- **PH9-CHK-004 `PT` print-control** — the `PT` (print-control) card is now applied
  at runtime instead of being parsed-and-ignored: `I1 ≤ −1` suppresses the segment
  current output, `I1 = 0` prints all currents (default), and `I1 ≥ 1` restricts
  the output to tag `I2` and the optional segment range `I3..I4` (last `PT` card
  wins). The former "PT card support is currently deferred" warning is removed;
  `docs/card-support-matrix.md` `PT` → Partial.

### Fixed

- **Benchmark Dashboard CI workflow** — `.github/workflows/benchmark-dashboard.yml`
  had never succeeded (0/30 runs, failing at 0 s). Two causes: (1) the gh-pages
  `index.html` heredocs placed their body at column 0, which terminated the YAML
  `run: |` block scalar and made the whole workflow file invalid; the heredoc
  bodies are now indented into the block scalar (and `$(date)` is captured into a
  shell var so it actually expands). (2) The real-run timing comparison was a hard
  gate, but absolute times for these sub-10 ms corpus decks (plus the GPU-stub
  first-dispatch init cost) are dominated by shared-runner noise, so it flagged a
  "regression" on essentially every run; the real-run comparison is now
  **informational** (a warning annotation + the published dashboard), while the
  deterministic `gate-injection-test` job remains the real gate on the comparison
  logic. Added an explicit `permissions: contents: write` for the gh-pages deploy.

## [0.9.0] — 2026-07-05 — Phase 9 progress: receive patterns, ground gain, junction robustness
### Added

- **Negative-resistance guardrail (PH9-CHK-005)** — a passive antenna cannot have a
  negative input resistance, so a negative `Re(Z)` on the Hallén path now warns that
  the result is unphysical (a junctioned-geometry limitation; see PH9-CHK-002). This
  complements the junction-*fed* warning by catching cases fed *away* from a bad
  junction (e.g. a bent dipole fed mid-arm). Scoped to `--solver hallen` (the pulse
  current-source path has documented negative-`R` values); no valid Hallén corpus
  case trips it.

- **PH9-CHK-002 collinear junction fix** — a straight conductor split across
  several `GW` cards is now solved as one wire. Root cause: fnec's Hallén
  homogeneous solution (`cos(k·s)` + constant) was built per `GW` wire and reset at
  each junction. `merge_collinear_wire_endpoints` merges end-to-start, equal-radius,
  collinear wire chains into one logical conductor for the homogeneous basis; a λ/2
  dipole split at its feed now solves **74.41 + j14.52 Ω** (was −34 − j1447 —
  negative resistance). The merge is a strict no-op for single wires, parallel
  arrays, bends, and stepped-radius junctions, so those are byte-for-byte unchanged.
  Non-collinear junctions (bends, T/Y) remain guarded by PH9-CHK-005.

- **PH9-CHK-005 junction-fed feedpoint guardrail** — feeding a segment that sits
  at a wire junction gives an unphysical impedance in fnec's per-segment `V/I` (a
  half-wave dipole split into two wires and fed at the junction reports
  −34−j1447 Ω instead of the true 74+j14 Ω, because the feed current splits across
  the joined wires). The CLI now **warns** when the driven segment is on a
  junction instead of silently reporting the wrong impedance; the accurate fix is
  PH9-CHK-002. Feeds away from junctions and single-wire geometries are unaffected.

- **PH9-CHK-001 incident-plane-wave receive-pattern sweep** — a plane-wave `EX`
  card with an incidence-angle grid (NTHETA×NPHI, Δθ/Δφ) now produces a
  `RECEIVE_PATTERN` section: the antenna's response vs the wave's arrival
  direction. The per-angle response is the peak induced current — resolved
  empirically to match the transmit gain pattern by reciprocity to <0.01 dB, so no
  arbitrary terminal is needed. `ExCard` gains F4/F5 (Δθ/Δφ). EX types 1/2/3 →
  angle sweeps supported.

- **PH9-CHK-003 absolute gain over finite ground** — the radiation pattern over a
  lossy finite ground now reports **gain** (not directivity): it is scaled by the
  radiation efficiency `η = P_radiated / P_input` (the ground-absorbed power), so
  the reported dBi matches nec2c's absolute gain. Closes the ~1.3 dB
  directivity-vs-gain offset documented in PH8-CHK-006. The normalization constant
  is validated by a lossless free-space dipole (η = 0.9996 ≈ 1); a horizontal
  dipole over average ground matches nec2c's absolute gain to 0.06 dB. Free-space /
  PEC (lossless, η ≈ 1) are unchanged. New public `radiation_efficiency`.

### Docs

- **PH9-CHK-002 junction accuracy diagnosed** — a verified root-cause analysis of
  why junctioned multi-wire feedpoints are mis-solved. A controlled experiment
  (single 52-seg wire → 74.41+j14.52 Ω; the same dipole as two wires → negative
  resistance; *merging* the wire grouping does **not** help) pins the cause to the
  Hallén **homogeneous solution**: the `cos(k·s)` along-wire coordinate resets per
  `GW` wire and the homogeneous constant is independent per wire, so the basis is
  discontinuous across a junction. It is *not* the current-continuity constraint.
  The collinear case of this fix is now implemented (see the PH9-CHK-002 Added entry above); bends/T-junctions remain. See `docs/ph9-chk-002-junction-feed-diagnosis.md`.

- **Phase 9 drafted** (`docs/roadmap.md` "Phase 9: accuracy frontier & scattering
  breadth") — six planned items grounded in the surviving `PRT-*` gaps and the
  Phase 8 frontier deferrals: incidence-angle sweeps + receive pattern, junctioned
  multi-wire receive solves, absolute gain over lossy ground, PT + full RP output
  modes, a difficult-geometry accuracy corpus, and a first Sommerfeld/buried
  near-ground increment. A draft for review; first-frontier priority is a product
  decision.

### Fixed

- **`RP` card XNDA field** — the radiation-pattern card parser now accepts the
  canonical 8-field NEC form (`RP mode Nθ Nφ XNDA θ0 φ0 Δθ Δφ`) in addition to
  fnec's legacy 7-field form. Previously a standard 8-field `RP` card mis-parsed
  θ0 (it read the XNDA/I4 value as θ0), so real 4nec2 pattern decks produced an
  all-null pattern. Distinguished by field count; XNDA does not affect the angle
  grid.

## [0.8.0] — 2026-07-04 — Phase 8 complete: mainstream deck portability
### Added

- **PH8-CHK-005 lossy transmission line** — `TL` cards with `tl_type != 0` now
  stamp a lossy line, `Z0·coth(γℓ)` / `Z0·csch(γℓ)` with complex `γℓ = αℓ + jβℓ`
  (velocity factor 1, `F3` = matched-line loss in dB). Reduces exactly to the
  lossless `−jZ0·cot/csc` at 0 dB. Validated: lossless limit <1e-9, attenuation
  monotone with loss, high-loss input impedance → Z0. **Completes the Phase 8
  checklist (PH8-CHK-001..006).** `docs/card-support-matrix.md` `TL other` →
  Partial.

- **PH8-CHK-006 radiation pattern over finite ground** — the far-field over a
  finite (imperfect) ground now uses the Fresnel reflection-coefficient
  approximation instead of the free-space pattern (only PEC ground had an image
  before). A horizontal/vertical antenna over real earth now shows the correct
  ground lobe and horizon null. Validated: PEC limit matches to <0.05 dB; the
  pattern shape matches nec2c to 0.053 dB (horizontal dipole over average ground).
  fnec reports directivity; the ~1.3 dB offset vs nec2c gain (ground-loss
  efficiency) is documented.

- **PH8-CHK-003 EX type 5 (voltage source)** — EX type 5 (voltage source,
  current-slope discontinuity) now solves: fnec models it via its applied-field
  method, so the feedpoint impedance equals type 0's, on both `--solver hallen`
  and `--solver pulse`. This completes the EX-source family (types 0–5).
  Deck-portability (CP-003): type-5 decks run instead of failing. NEC's separate
  current-slope numerics (~6% different) are a documented non-goal.
  `docs/card-support-matrix.md` EX type 5 → Partial.

- **PH8-CHK-001/002 non-junctioned multi-wire** — incident plane waves and
  current sources now solve on **one or more straight, non-junctioned wires**
  (e.g. a parallel dipole array), not just a single wire. The plane-wave Hallén
  forcing is per-wire (own axis, own along-wire coordinate, same-wire kernel
  sum). Validated: each wire's induced-current shape matches nec2c (~10%); a
  symmetric-broadside wave induces equal currents on two parallel wires (5e-11);
  a two-wire current-source port impedance matches the voltage source. Junctioned
  geometry fails fast.
- **PH8-CHK-002 elliptic plane waves (EX types 2/3)** — right- and left-hand
  elliptic incident plane waves now solve on `--solver hallen`. The incident
  field uses a complex polarization vector (`ê = û_maj + j·sense·AR·û_minor`,
  axial ratio from EX F6, handedness from the type). Validated: on a z-wire (or
  axial ratio 0) elliptic reduces exactly to linear; on a tilted wire the induced
  currents match nec2c's elliptic reference (5.4% shape). `ExCard` gains a
  `polarization_ratio` field. The legacy `--ex3-i4-mode` flag is now an obsolete
  no-op (type 3 is a plane wave). EX types 2/3 → Partial.
- **PH8-CHK-004 NT two-port network** — user-runnable: `NT` cards are stamped
  into the Z matrix by converting their admittance parameters to impedance
  parameters (`[Z]=[Y]⁻¹`), mirroring the TL stamp. A well-formed reciprocal NT
  reproduces the equivalent TL feedpoint impedance end to end
  (`dipole-nt-tl-equiv-freesp-51seg`, matches to ~1e-5 Ω). The blanket "NT
  deferred" warning is removed; malformed / singular-admittance / missing-endpoint
  cards warn and are skipped. `docs/card-support-matrix.md` NT → Partial.
- **PH8-CHK-001 current source (NEC2 EX type 4)** — user-runnable end to end:
  `solve_hallen_current_source` treats the port voltage as an unknown and forces
  `I[src]=i0`, the exact dual of the delta-gap voltage source; validated by
  impedance-consistency (current-source Z equals voltage-source Z to 2×10⁻⁴). The
  CLI routes single-straight-wire type-4 decks on `--solver hallen` and reports
  `FEEDPOINTS Z=V/i0`; the `dipole-ex4` corpus case validates the impedance.
  Multi-wire geometry and non-Hallén solvers fail fast.
  `docs/card-support-matrix.md` EX type 4 → Partial.
- **Project traceability layer** (`docs/project/`): a consolidated
  requirement → design → implementation → tests → results matrix with a
  per-push maintenance rule (#256).
- **PH8-CHK-002 CLI wiring** — incident plane-wave decks are now user-runnable:
  `--solver hallen` on a single straight wire with a linear plane wave (EX type 1)
  produces a receiving-antenna solve — induced `CURRENTS`, no feedpoint impedance.
  Elliptic polarization (types 2/3), multi-wire geometry, and non-Hallén solvers
  fail fast with actionable diagnostics. `docs/card-support-matrix.md` EX type 1
  → Partial.
- **PH8-CHK-002 solve core** — incident plane-wave Hallén solve:
  `nec_solver::planewave` builds the plane-wave forcing RHS (tangential incident
  field integrated with the delta-gap Hallén normalization), and
  `solve_hallen_planewave` solves it with a two-DOF (cos+sin) homogeneous system
  — the freedom classical Hallén needs for an asymmetric receive current. The
  shared delta-gap `solve_hallen` is untouched. Validated: nec2c induced-current
  shape parity 4.3%, broadside symmetry exact, Rayleigh–Carson reciprocity vs the
  validated transmit far-field exact. Not yet wired into the CLI (next
  increment).
- **PH8-CHK-002 code foundation** — NEC2 EX-type alignment in code: an
  `ExcitationKind` classifier (single source of the NEC2 0–5 numbering),
  `ExCard.polarization_deg` (plane-wave polarization field F3, read by the
  parser), and a NEC2-category-accurate reject diagnostic (e.g. *"incident
  plane wave, linear polarization (type 1) … is not yet supported"*). EX types
  1–5 still fail fast — the plane-wave/current-source solves are later
  increments — so no corpus contract changed. `docs/card-support-matrix.md` EX
  rows corrected to NEC2 numbering.

### Changed

- **Dependency hygiene**: documented, scoped exception for two `quick-xml` DoS
  advisories (RUSTSEC-2026-0194/0195) in `.cargo/audit.toml` + `deny.toml` —
  build-time-only Wayland proc-macro path, root fix blocked upstream. Revisit
  when wayland-scanner ships `quick-xml >= 0.41`.

## [0.7.0] — 2026-06-27 — Phase 7 complete: GPU productionization
### Added

- **PH7-CHK-006 — native ROCm/SYCL backend: dated deferral**. `docs/multi-vendor-gpu.md`
  records a verified, dated deferral: the AMD target (Renoir `gfx90c` APU) is
  outside AMD's ROCm support matrix, no ROCm/HIP/OpenCL/SYCL toolchain is present,
  and a native backend would duplicate kernels for no correctness gain over the
  already-validated RADV Vulkan path. Concrete blockers + revisit trigger and the
  backend matrix updated; corrected a stale "GPU dispatch deferred" note now that
  PH7-CHK-003/004 dispatch real kernels.

- **PH7-CHK-005 — real discrete-GPU benchmark evidence**: harness
  `apps/nec-cli/examples/gpu_crossover.rs` measures the Z-matrix-fill and RP
  kernels against CPU on a real AMD GPU (`RADV RENOIR`, Vulkan). Artifact
  `benchmarks/real-gpu-crossover.json`; crossover documented in `docs/benchmarks.md`
  (Z-fill kernel-only: GPU beats CPU below 32 segments, up to ~240× at 1536;
  RP wall-clock 1.5–1.8× faster). Refreshes the retired `FNEC_ACCEL_STUB_GPU`
  references in `docs/benchmarks.md`. See `docs/ph7-chk-005-real-gpu-benchmark.md`.

- **PH7-CHK-002 — in-process GPU microbenchmark**: `nec_accel::microbench_zmatrix_dispatch`
  pays the wgpu device-initialization cost once and times many reused kernel
  dispatches, so per-dispatch time is isolated from device-init (which the
  across-process G5 gate cannot separate). Returns `GpuMicrobench { device_init_us,
  dispatch_min_us, dispatch_median_us, .. }`. Artifact schema documents the
  optional `gpu_microbench` object (and corrects the retired `FNEC_ACCEL_STUB_GPU`
  reference). Measured ~61 ms device-init vs ~0.27 ms dispatch; non-flaky over 10
  runs. See `docs/ph7-chk-002-gpu-microbenchmark.md`.

- **PH7-CHK-004 — distributed GPU execution**: `--exec gpu` is wired through the
  `nec_worker` SSH pool. New `WorkerSolverConfig.exec` request and
  `TaskResult.exec_used` report fields (serde-default for wire back-compat);
  `solve_deck_at_frequency_with_exec` dispatches the GPU-resident solve
  (PH7-CHK-003) on a node with a wgpu adapter for the supported deck class, and
  falls back to the CPU solve otherwise. `nec_worker` now depends on `nec_accel`
  (wgpu). See `docs/ph7-chk-004-distributed-gpu-execution.md`.

- **PH7-CHK-003 — GPU-resident Hallén solve**: `solve_hallen_gpu_resident`
  (`crates/nec_accel`, `shaders/hallen_normal_solve.wgsl`) fills the Z-matrix and
  solves the regularized normal-equations system entirely on the GPU — Jacobi
  equilibration + complex LU (partial pivoting) + Björck least-squares refinement
  — returning only the solution vector (the N×N matrix never leaves the device).
  Wired into CLI `--exec gpu` for the supported Hallén class (free-space, no
  LD/TL). Matches the f64 CPU solve to ~0.01 Ω on the reference dipole. f32
  precision; the f64 CPU solve stays the corpus-gate reference. See
  `docs/ph7-chk-003-gpu-resident-solve.md`.

### Changed

- **PH7-CHK-001 — retired the GPU CPU-emulation scaffold**: removed every code path
  that reported CPU compute as GPU work. `nec_accel::gpu_kernels` is now documented
  and named as the **CPU reference** far-field kernel (parity baseline for the wgpu
  shaders); `compute_hallen_fr_*_stub` renamed to `*_cpu`. Removed the
  `FNEC_ACCEL_STUB_GPU` env hack, `ExecutionPath::GpuStubEmulation`,
  `execute_frequency_point`, the dead `HallenRhsGpuKernel`/`PocklingtonMatrixGpuKernel`
  structs, and the "accelerator stub backend … CPU emulation" warnings. See
  `docs/ph7-chk-001-gpu-stub-retirement.md`.

### Removed

- **`--gpu-fr` CLI flag**: it only ran a CPU computation labelled as GPU. Superseded by
  `--exec gpu`, which dispatches the real wgpu RP / Z-matrix-fill kernels.

## [0.6.0] — 2026-05-05
### Added

- **Phase 6 complete** — all seven PH6-CHK items done (CI benchmark dashboard, NEC-5 frontier decision, sinusoidal-basis EFIE, multi-vendor GPU validation, distributed execution design, SSH-backed worker deployment, SHA-256 result cache).
- **`nec_worker` crate**: new library crate implementing the distributed worker protocol — `TaskMessage`/`TaskResult` JSON-lines protocol, `HostsConfig` TOML, per-node `CapabilityCache`, `solve_deck_at_frequency()` Hallén pipeline, `run_worker_stdio()` event loop, and `LocalWorkerHandle` subprocess controller.
- **`fnec worker --stdio` subcommand**: worker node mode added to `nec-cli`; spawns a JSON-lines solve loop on stdin/stdout for SSH-pipe transport.
- **SHA-256 result cache (`ResultCache`)**: deterministic cache keyed on `hash(deck + solver_config + freq_hz)`; FIFO-bounded capacity; hit/miss/invalidation contract tests; 5-point sweep reuse demonstrated.
- **CI benchmark dashboard (PH6-CHK-001)**: GitHub Actions workflow publishing benchmark JSON artifacts; regression delta threshold enforced.
- **NEC-5 frontier decision doc** (`docs/nec5-frontier.md`): explicit wire-only continuation decision; ≥3 corpus expansion cases mapped to PH6N5-* rows.
- **Sinusoidal-basis EFIE (PH6-CHK-003)**: piecewise-sinusoidal matrix assembly in `nec_solver`; EXPERIMENTAL warning retired.
- **Multi-vendor GPU doc** (`docs/multi-vendor-gpu.md`): Vulkan/Metal/DX12/OpenCL backend matrix; AMD validation; ROCm/SYCL deferred path documented.
- **Distributed execution design doc** (`docs/distributed-execution-design.md`): SSH stdio transport, ed25519 authN, worker contract, frequency-point work-split, result-cache design.
- **Worker deployment guide** (`docs/worker-deployment.md`): per-node SSH key setup, `hosts.toml` reference, wire protocol examples, troubleshooting.

## [0.5.0] — 2026-05-04
### Added

- **Phase 2 complete** — all eight PH2-CHK items done (ground models, buried-wire guardrails, source/load/network semantics, report/table parity, corpus truth expansion, geometry diagnostics, NEC-5 validation matrix, scriptability preservation).
- **Phase 5 complete** — all seven PH5-CHK GPU acceleration items done (G1–G7 gates: architecture decision, wgpu scaffold, RP WGSL kernel, CLI `--exec gpu` wiring, CPU-vs-GPU benchmark gate, Z-matrix fill WGSL kernel, full GPU Hallén solve path).

## [0.4.0] — 2026-05-02
### Added

- **PH5-CHK-007 (Full GPU Hallén solve path — gate G7)**: `--exec gpu` now uses `fill_zmatrix_wgpu` (from PH5-CHK-006) to fill the Hallén A-matrix on the GPU for free-space and deferred-ground decks, then feeds the result to the existing CPU LU (`solve_hallen`). Ground-augmented models (PEC, finite ground) retain the CPU fill path. `ZMatrix::from_flat` constructor added to `nec_solver` for building a `ZMatrix` from a flat row-major `Vec<Complex64>`. GPU path falls back to CPU with a `stderr` warning when no wgpu adapter is available. New gate G7 end-to-end test `crates/nec_accel/tests/gpu_hallen_solve.rs`: builds a 51-segment dipole at 14 MHz, fills Z on GPU, solves with CPU Hallén, checks feedpoint impedance within ±2 Ω of all-CPU reference; achieved ΔR=0.000 Ω, ΔX=0.000 Ω (GPU f32 precision is sufficient for accurate solve).

- **PH5-CHK-006 (GPU Z-matrix fill WGSL kernel — gate G6)**: New `crates/nec_accel/src/shaders/zmatrix_fill.wgsl` — WGSL compute shader that fills the N×N Hallén A-matrix; each thread computes one element Z[i,j]. Off-diagonal elements use 8-point GL with reduced kernel; self elements use 4-point GL smooth part + analytic log singularity subtraction (identical algorithm to CPU `assemble_z_matrix`). New public async `fill_zmatrix_wgpu(segments, freq_hz)` in `wgpu_device.rs` packs f64 segment data (including radius) into a `GpuSegmentZ` buffer, dispatches `ceil(N²/64)` workgroups, and reads back `Vec<ZElem>` (re, im f32 pairs, row-major). New `ZSegmentInput` type in `nec_accel` avoids circular dependency with `nec_solver`. New parity test `crates/nec_accel/tests/gpu_zmatrix_parity.rs`: builds a 51-segment dipole, compares GPU vs CPU Z-matrix with max relative error ≤ 1×10⁻⁴; passes vacuously when no GPU adapter is available. Achieved max rel err = 2.12×10⁻⁶ on local hardware.

- **PH5-CHK-004 (CLI `--exec gpu` wired to wgpu RP kernel — gate G4)**: `--exec gpu` now dispatches the RP far-field computation through the real wgpu compute kernel (`run_rp_farfield_batch_wgpu`) instead of the CPU stub. New `run_rp_farfield_batch_wgpu()` in `wgpu_device.rs` reuses the wgpu device, compiled pipeline, and segment/current buffers across all observation points — only the 16-byte uniforms buffer is updated per point via `queue.write_buffer`. When no adapter is available a stderr warning is emitted and the code gracefully falls back to the CPU path. New `pub fn integrate_radiated_power()` exported from `nec_solver` computes the total radiated power normalisation integral needed to convert GPU `U_θ/U_φ` outputs to gain (dBi). `nec-cli` now depends on `nec_accel` with `features = ["wgpu"]` and `pollster` for synchronous dispatch. New integration test `gpu_rp_exec.rs`: two tests — gain parity check (≤0.5 dBi) vs CPU reference, and exec diag field assertion. All `cargo test -p nec-cli` tests pass.

- **PH5-CHK-003 (RP WGSL kernel — milestone gate G3)**: New `crates/nec_accel/src/shaders/rp_farfield.wgsl` — a WGSL compute shader that computes far-field radiation intensity components `(U_θ, U_φ)` for one observation direction by summing over all wire segments (matches the algorithm in `gpu_kernels::far_field_components` exactly). New public async function `run_rp_farfield_wgpu()` in `wgpu_device.rs` dispatches the shader end-to-end: packs f64 segment/current data into f32 GPU buffers, sets up bind group and pipeline from the embedded shader, dispatches one workgroup, and reads back `RpGpuResult { u_theta, u_phi }`. `bytemuck = "1"` added to workspace and `nec_accel` (wgpu-feature-gated) for zero-copy buffer packing. New parity test `wgpu_rp_farfield_parity_vs_cpu_stub` asserts GPU gains match CPU stub within 0.5 dBi across 5 observation directions on a 3-segment dipole; vacuously passes when no adapter is available (headless CI safe). All 15 `nec_accel` tests pass with `--features wgpu`.

- **PH5-CHK-002 (wgpu scaffold — milestone gate G2)**: Added `wgpu = "29"` to `nec_accel` behind `--features wgpu` flag. New `crates/nec_accel/src/wgpu_device.rs`: `enumerate_compute_adapters()` lists all runtime-visible adapters; `run_noop_compute_pipeline()` compiles and dispatches a trivial WGSL no-op shader end-to-end, returning `NoOpPipelineResult::Success` or `NoOpPipelineResult::NoAdapterAvailable` (graceful on headless CI). `pollster` added as dev-dependency for blocking async tests. Two new tests in `nec_accel`: adapter enumeration (no panic) and no-op pipeline (success or graceful skip). Baseline (no-feature) build unchanged.

- **PH5-CHK-001 (GPU architecture decision)**: New `docs/gpu-arch.md` locking the Phase 5 GPU acceleration architecture: wgpu (Rust-native, Vulkan/Metal/DX12/OpenCL) chosen as primary API; WGSL as compute shader language; RP far-field gain computation chosen as first-offload candidate (embarrassingly parallel, existing stub baseline in `nec_accel::gpu_kernels`); real-hardware validation minimum defined (G3 gate on workstation + Pi5 before matrix-fill work); 7-gate milestone sequence G1–G7 defined; CPU fallback contract specified. Resolves GAP-007. Phase 5 checklist PH5-CHK-001…007 added to `docs/roadmap.md`.

- **PH4-CHK-007 (Phase 5 entry criteria)**: New `docs/phase5-entry-criteria.md` defining 5 measurable go/no-go criteria before GPU acceleration work begins: (1) CPU baseline benchmarks locked on 2+ targets, (2) solver tolerance validated on 4+ corpus decks, (3) Phase 4 plugin surface (EP-1…EP-4) declared stable, (4) `cargo deny` policy clean, (5) Phase 4 checklist complete. All 5 criteria are met as of 2026-05-03. References `docs/benchmarks.md` baseline tables and `docs/requirements.md` tolerance matrix. Passes frontmatter CI gate.

- **PH4-CHK-006 (automation guide)**: New `docs/automation-guide.md` documenting all automation surfaces: JSON output consumption, batch sweep patterns, `--vars` template workflows, resonance targeting, optimizer loop patterns (golden-section and scipy), and the `fnec_py` Python binding. New `examples/optimize_swr.py`: a self-contained end-to-end script (stdlib only) that drives `fnec --output-format json` to find the dipole half-length minimising SWR at 14.2 MHz. Runs end-to-end in ~18 solver calls. Fixed pre-existing frontmatter failures in `docs/json-output-schema.md` and `docs/python-bindings.md` (wrong key names — now compliant with CI gate).

- **PH4-CHK-005 (EP-4 DeckValidator)**: Added `DeckValidator` trait, `ValidationDiagnostic` struct, `DiagnosticLevel` enum, and `run_validators()` helper to `nec_model`. Validators receive a read-only `&NecDeck` and return a `Vec<ValidationDiagnostic>`; `run_validators` aggregates results across all validators without short-circuiting. CLI wires in a built-in `NoExCardValidator` (warning-level) on every solve path, emitting `warning: [validator] …` to stderr. Error-level diagnostics produce a non-zero exit code. `docs/plugin-api-design.md` updated: EP-4 section added, pipeline diagram updated, EP-4 removed from the "Planned" table. Tests: 7 unit tests in `crates/nec_model`, 2 doctests (`DeckPostProcessor`, `DeckValidator`), 4 integration tests in `apps/nec-cli/tests/deck_validator.rs`.

- **PH4-CHK-004 (Python bindings)**: New `bindings/fnec_py/` crate (PyO3 0.23, cdylib). Exposes `solve_deck_str(deck: str) -> dict` and `sweep_deck_str(deck: str) -> list[dict]` returning `{freq_mhz, tag, seg, z_re, z_im, z_abs, z_arg_deg}`. Uses Hallen solver internally. Build: `PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1 maturin develop` from `bindings/fnec_py/`. 8 smoke tests in `bindings/fnec_py/tests/test_smoke.py`. Build instructions in `docs/python-bindings.md`.

- **PH4-CHK-003 (`--output-format json`)**: `fnec` now accepts `--output-format json` on all solve/sweep paths. Output is a JSON array — one record per frequency point — with fields `freq_mhz`, `tag`, `seg`, `z_re`, `z_im`, `z_abs`, `z_arg_deg`. Text output unchanged when flag is omitted. Schema locked in `docs/json-output-schema.md` (schema v1). 5 contract tests in `apps/nec-cli/tests/json_output_contract.rs`.

- **PH4-CHK-002 (EP-3 custom report sections)**: Added `ReportSection` trait and `render_text_report_with_sections()` to `nec_report`. Callers pass a `&[&dyn ReportSection]` slice; each section's `render()` output is appended after the standard report sections. Two doctests (`ImpedanceSummary`, `Banner`) and 4 unit tests (identity, single-section append, multi-section ordering, `PeakImpedanceSection` worked example). `docs/plugin-api-design.md` updated with EP-3 section description, revised pipeline diagram, and updated future-EP table (EP-4/5/6). `cargo test -p nec_report`: 11 unit tests + 3 doctests.

- **PH4-CHK-001 (dependency policy + cargo-deny)**: Authored `docs/dependency-policy.md` resolving BLK-005. Covers the SPDX allowlist (13 identifiers), deny-list (GPL-2.0-only, AGPL, SSPL, BUSL, proprietary), GPLv2 vs. GPLv3 compatibility rules, exception request process, duplicate-version and source policies, and tooling instructions. Added `deny.toml` with `cargo-deny` v2 schema: unconditional allowlist, `self_cell` exception (Apache-2.0 option), advisory deny, duplicate-version warn, sources deny for unknown registries and git deps. `cargo deny check licenses` passes cleanly. BLK-005 marked resolved. Fixed stale SBOM format flag in `docs/steering.md` (`spdx-json` → `spdx_json_2_3`). Added Phase 4 implementation checklist (PH4-CHK-001..007) to `docs/roadmap.md`.

- **PH3-CHK-012 (Phase 3 usability benchmark)**: Authored `docs/usability-benchmark-ph3.md` satisfying all three Phase 3 usability acceptance minima. Benchmark 1 records the 5-point frequency sweep from a blank `fnec-gui` project in exactly **7 explicit actions** with a step-by-step table. Benchmark 2 records an edit-run-inspect workflow comparison against xnec2c: fnec-gui completes in 4 steps (~15 s) vs. xnec2c's 5 steps (~22 s). The document includes the acceptance-minima checklist with all items ticked.

- **PH3-CHK-011 (nec-gui pattern slice + current-distribution views)**: Added two new tabs to `fnec-gui`: Pattern and Currents. The Pattern tab computes an elevation-plane (fixed φ) radiation-pattern slice in 5° θ steps (37 points) using the existing `nec_solver::compute_radiation_pattern` API; the Currents tab shows per-segment current magnitudes as a text bar chart. Implementation: `solve.rs` gains `PatternPoint`, `CurrentPoint`, `pattern_slice_deck_str/path`, `current_distribution_deck_str/path`, and a shared `solve_for_currents()` helper that builds geometry once. `app_state.rs` extended with `ActiveTab::Pattern/Currents`, `PatternPhase`, `CurrentsPhase`, `PatternDisplayRow`, `CurrentDisplayBar` (data-to-plot mapping structs), `can_run_pattern()`, `can_run_currents()`, `pattern_phi()`, `pattern_display_rows()`, `current_display_bars()`, `pattern_status_text()`, `currents_status_text()`. `main.rs` updated with four-tab bar, `pattern_view()`, `currents_view()`, `pattern_table()`, `currents_bars()` helpers. Added 20 new headless tests (6 pattern state machine, 3 currents state machine, 4 data-to-plot mapping, 4 pattern pipeline, 3 current pipeline) for a total of **47 smoke tests**.

- **PH3-CHK-010 (nec-gui sweep views)**: Added frequency-range sweep setup and result inspection views to `fnec-gui`. The GUI gains a Solve/Sweep tab bar switching between the existing single-frequency panel and a new sweep panel. The sweep panel provides Start/End/Step (MHz) text inputs, a Run Sweep button, a progress/status line, and a sortable four-column result table (Freq, Z_re, Z_im, |Z|). Column headers are clickable sort buttons with ascending/descending toggle indicators. Implementation: `app_state.rs` extended with `ActiveTab`, `SweepPhase`, `SweepSortCol`, `SweepSetup` fields, new `Message` variants (`TabSelected`, `SweepStartChanged`, `SweepEndChanged`, `SweepStepChanged`, `RunSweep`, `SweepComplete`, `SweepSortBy`), `can_sweep()`, `sweep_params()`, `sorted_sweep_rows()`, `sweep_status_text()`. `solve.rs` gains `SweepPoint` struct and `sweep_deck_str` / `sweep_deck_path` functions that build geometry once and iterate the impedance-matrix solve over each frequency. `main.rs` updated with tab bar, `sweep_view()`, `sweep_result_table()`, `sweep_row()` helpers. Added 14 new headless tests to `gui_smoke.rs` covering sweep state machine (8 tests) and sweep pipeline (5 tests), for a total of 27 smoke tests.

- **PH3-CHK-009 (nec-gui iced desktop window)**: Implemented the `fnec-gui` desktop frontend using `iced` 0.13. The binary presents a dark-themed window with a deck path text input, a Solve button, and a result panel showing frequency, Z_re, Z_im, and |Z|. The solve pipeline runs asynchronously via `Task::perform`. Implementation split: `apps/nec-gui/src/lib.rs` + `app_state.rs` (state machine — no iced dep, fully headless-testable) + `solve.rs` (Hallen solve wrapper calling `nec_solver` directly). Added 13 headless smoke tests in `apps/nec-gui/tests/gui_smoke.rs` covering state machine transitions (8 tests) and solve pipeline correctness (5 tests). Added `.github/workflows/gui-smoke.yml` CI gate running `cargo test -p nec-gui --test gui_smoke`.
### Added

- **PH3-CHK-008 (resonance-targeting helper)**: Added `fnec sweep --resonance <file.nec.toml>` subcommand that binary-searches one template variable to find the feedpoint reactance closest to a target (typically 0 Ω for series resonance). The `.nec.toml` file embeds both a `[search]` table (variable name, lo/hi bounds, target reactance, tolerance, max iterations) and a `[deck]` table containing the NEC template string. Implementation: `apps/nec-cli/src/resonance_search.rs` (`ResonanceFile` TOML struct, `bisect()` function, `print_result()`). Integrates with the template engine from PH3-CHK-007 and re-runs the full geometry/solve pipeline for each probe point. Added `examples/resonance-search.nec.toml` worked example (14.2 MHz dipole resonance search); added 3 contract tests in `apps/nec-cli/tests/resonance_contract.rs` (convergence, unbounded-range error, missing-flag usage error).

- **PH3-CHK-007 (variable-substitution engine)**: Added `nec_parser::template` module with a `substitute()` function that replaces `$VAR` tokens in NEC deck strings from a `HashMap<String, String>`. `$$` produces a literal `$`; undefined tokens return a `TemplateError` with the variable name and 1-based line number. CLI: `--vars <file>` flag loads a flat TOML or JSON key→value map and applies substitution before parsing. Added `apps/nec-cli/src/vars_config.rs` (TOML via `toml` crate; JSON via minimal hand-rolled parser). Added 5 contract tests in `apps/nec-cli/tests/template_contract.rs`. Corpus example: `corpus/variable-dipole.nec` (template) + `corpus/dipole-vars.toml` (vars). `--vars` documented in `docs/cli-guide.md` synopsis and options table.

- **PH3-CHK-006 (`--sweep-config` CLI flag)**: Added `--sweep-config <file.toml>` flag to the `fnec` binary. A TOML sweep-config file specifies a frequency list as either a linear range (`start_mhz`, `end_mhz`, `step_mhz`) or an explicit point list (`points_mhz = [...]`). When supplied, the sweep-config frequencies replace those derived from the deck's `FR` card; the full solve pipeline runs once per point and emits one structured output block per frequency on stdout. Implementation: `apps/nec-cli/src/sweep_config.rs` (TOML reader + validation); `apps/nec-cli/Cargo.toml` gains `serde` and `toml` workspace deps; `apps/nec-cli/tests/sweep_contract.rs` adds 5 contract tests (single-point explicit, multi-point explicit, range point-count, ordering stability, machine-parseability); `examples/sweep-spec.toml` provides a range-based reference example.

- **PH3-CHK-005 (run history API)**: Extended `nec_project` with `RunHistory` (transparent `Vec<RunRecord>`), `RunRecord` (ISO 8601 timestamp, `SolverConfig` snapshot, `ResultSummary`), and `ResultSummary` (impedance Re/Im, optional peak gain dBi, sweep point count). `ProjectFile` gains `run_count()`, `last_run()`, and `run_by_index()` query methods plus `RunHistory::push`. History is absent from TOML when empty; `peak_gain_dbi` is omitted when `None`. 5 history tests added (13 integration + 1 doctest total).

- **PH3-CHK-004 (nec_project TOML format)**: Implemented `ProjectFile`, `SolverConfig`, and `NamedRun` structs with serde/toml round-trip in `crates/nec_project/src/lib.rs`. Public API: `ProjectFile::from_toml` / `to_toml`; `ProjectError` with version-guard (`UnsupportedVersion`). 8 integration tests + 1 doctest in `crates/nec_project/tests/project_roundtrip.rs`. Project TOML format documented in `docs/project-format.md`.

- **PH3-CHK-003 (plugin API design)**: Added `docs/plugin-api-design.md` covering the extension surface, safety model (no network/filesystem/FFI through the trait interface), pipeline diagram, and future EP-3..5 scope. Implemented two working extension points: `DeckPostProcessor` trait (EP-1) in `crates/nec_model/src/lib.rs` (called after parse, before geometry build) and `ResultFilter` trait (EP-2) in `crates/nec_report/src/lib.rs` (called after solve, before report rendering). Both are exercised by doctests. BLK-004 updated to resolved.

- **PH3-CHK-002 (contributing guide)**: Added `docs/contributing.md` covering build workflow, pre-push sequence (`cargo fmt` → `cargo check` → `cargo test`), branch conventions, PR process, corpus-gate requirements, documentation frontmatter rules, and architecture orientation for new contributors. Added contributor orientation cross-references to `docs/architecture.md` and `docs/design.md`. The `validate-doc-frontmatter` CI gate picks up the new file automatically via its existing `docs/*.md` glob.

- **PH3-CHK-001 (card-status index)**: Added `## PH3-CHK-001 complete card status index` section to `docs/nec4-support.md` with a 25-row flat table listing every known NEC-2/NEC-4 mnemonic, its parser status (`recognized` / `unknown`), and functional status. Documents the GM/GR gap (geometry builder implemented but parser not yet wired). `par001_card_status_table_complete` test in `apps/nec-cli/tests/corpus_validation.rs` enforces all 12 parser-recognized mnemonics and 3 out-of-scope entries are present in CI.

- **Non-collinear multi-wire Hallen support (Phase 2)**: The Hallen solver now handles junctioned and non-collinear multi-wire topologies (e.g. `dipole-loaded` top-hat geometry, inverted-V, Yagi with passive elements) via a segmented hybrid reformulation:
  - `build_hallen_rhs` now computes per-wire local cos(k·s) homogeneous vectors using each wire's own midpoint as s=0, replacing the old global s-axis.
  - Passive (non-driven) wires receive rhs=0; all EX cards contribute to the source map (multi-source support).
  - `detect_wire_junctions()` in `geometry.rs` identifies shared wire endpoints; `solve_hallen` enforces KCL continuity rows for junction segments instead of the default I=0 endpoint condition.
  - `--allow-noncollinear-hallen` flag is now silently accepted (no-op) rather than deferred; non-collinear geometries are supported by default.
  - `dipole-loaded` corpus gate now passes: Z ≈ 12.39 − j918 Ω (external NEC2 reference: 13.46 − j896 Ω).
  - References for TL-coupled multi-dipole cases and Yagi 5-element case updated to reflect correct passive-wire rhs=0 behavior.

### Changed

- Extracted geometry validation helpers (`sinusoidal_a4_topology_supported`, `segment_intersection_error`, `source_risk_geometry_error`, `buried_wire_geometry_error`, and private math/graph helpers) into `apps/nec-cli/src/geometry_validation.rs`, and extracted all warning functions into `apps/nec-cli/src/warnings.rs`. `main.rs` is now reduced to frontend wiring, enums/constants, bench-emit helpers, and `fn main()`.
- Extracted per-frequency solve-session logic from `apps/nec-cli/src/main.rs` into a new `apps/nec-cli/src/solve_session.rs` module: all math helpers (`l2_norm`, `matrix_diagonal_spread`, `residual_zi_minus_v`, `residual_hallen`), pulse-source constraint helpers, report builders (`build_feedpoint_rows`, `build_source_rows`, `build_load_rows`), frequency/dispatch helpers (`frequencies_from_fr`, `build_hybrid_lane_plan`), all four structs (`FrequencySolveResult`, `SweepPointSummary`, `PulseCurrentSourceConstraint`, `HybridLanePlan`), and `solve_frequency_point` now live in `solve_session`. The function gains an explicit `sinusoidal_topology_supported: bool` parameter, computed once in `main()` before the solve closure, replacing the internal call to `sinusoidal_a4_topology_supported` inside the solve path.

- Continued CLI decomposition by extracting execution-profile policy logic (4nec2 drop-in detection/steering and startup auto-probe mode selection) from `apps/nec-cli/src/main.rs` into `apps/nec-cli/src/exec_profile.rs`.
- Started three accepted review follow-ups: parser fuzz scaffolding now exists under `fuzz/`, CLI argument parsing/usage text now lives in `apps/nec-cli/src/cli_args.rs`, and `nec_solver` now carries a first property-based Hallen reciprocity invariant test.
- Review follow-up triage now assigns owners and concrete closure criteria for the remaining GAP items, adds measurable Phase 3 usability minima, documents experimental residual budgets and the scoped GN0/GN2 finite-ground validity envelope, and starts documenting crate-level public surfaces for `nec_report` and `nec_project`.
- Report contract coverage now locks combined sweep-plus-operator-table ordering on stdout: multi-frequency runs with `LD` cards must emit one full per-frequency block in `FEEDPOINTS -> SOURCES -> LOADS -> CURRENTS` order before the final `SWEEP_POINTS` summary.
- Added a supported low above-ground GN2 near-ground corpus contract (`dipole-gn2-near-ground-51seg`) and tightened PH2-CHK-002 docs/tests so supported near-ground coverage is distinguished from buried active-ground fail-fast guardrails.
- Geometry diagnostics now also fail fast for source-risk tiny segments: `EX` requests on `L/r < 2` emit an actionable deferred-class error before solve.
- GN type 0 is now active as a simple finite-ground model in Hallen impedance assembly (complex Fresnel-style image scaling from EPSE/SIG) instead of the prior deferred free-space fallback warning path.
- Phase 2 current/phase corpus coverage now includes both `dipole-freesp-51seg` and `dipole-ground-51seg`, so CI locks representative free-space and PEC-ground current magnitude/phase samples instead of only the base dipole case.
- EX type 1 now has a first real implementation slice for `--solver pulse`: the pulse solver enforces the requested driven-segment current and reports the resulting source voltage/impedance. Hallen and other non-pulse paths still keep the staged portability fallback warning.
- EX type 2 is now accepted as a staged portability fallback: the CLI warns that incident-plane-wave semantics are still pending, and current runtime behavior treats EX type 2 like EX type 0 until a dedicated implementation lands.
- EX type 4 now has a first real implementation slice for `--solver pulse`: the pulse solver enforces the requested driven-segment current and reports the resulting source voltage/impedance. Hallen and other non-pulse paths still keep the staged portability fallback warning.
- EX type 5 now has a first real implementation slice for `--solver pulse`: the pulse solver enforces the requested driven-segment current and reports the resulting source voltage/impedance. Hallen and other non-pulse paths still keep the staged portability fallback warning.
- TL `NSEG>1` cards for lossless lines (`type=0`) are now accepted in the executable network subset using the same uniform-line stamp semantics as `NSEG=1`; the previous deferred "TL with NSEG=... not yet supported" runtime warning path is removed.
- Phase 2 traceability coverage is now stricter: the enforced PH2-CHK-007 matrix explicitly maps newer EX current-source, LD load-family, TL subset, and PT/NT deferred-portability corpus classes, and CI now requires those row IDs to remain present.
- PT cards are now parsed for staged portability and emit an explicit deferred-support warning at runtime; PT electrical semantics are still pending and currently ignored.
- NT cards are now parsed for staged portability and emit an explicit deferred-support warning at runtime; NT electrical semantics are still pending and currently ignored.
- CLI report contract v1 now includes stable operator tables for source/load definitions: `SOURCES` (`TYPE TAG SEG I4 V_RE V_IM`) and `LOADS` (`TYPE TAG SEG_FIRST SEG_LAST F1 F2 F3`) sections, emitted in deterministic order between `FEEDPOINTS` and `CURRENTS`.
- Scriptability contracts now explicitly lock stdout ordering around the new tables (`FEEDPOINTS -> SOURCES -> CURRENTS`) and enforce that `LOADS` table output stays report-only on stdout while warnings remain stderr-only.
- Loaded-case tracking now also locks the default Hallen hard-fail contract on `dipole-loaded` (non-collinear topology error, exit code 1, and no report on stdout) to keep Phase 1 gap behavior explicit and deterministic.

### Added

- RP card execution is now wired into the CLI report path.
- Text reports now include a `RADIATION_PATTERN` section when one or more `RP` cards are present.
- Added corpus regression deck `corpus/dipole-freesp-rp-51seg.nec` and contract coverage for pattern-table rendering.
- Added `docs/benchmarks.md` with a validated three-host baseline comparison (local workstation, T480, Raspberry Pi 5).
- Added a collaboration efficiency guide with rate-limit-aware prompting patterns at `docs/copilot-efficiency-guide.md`.
- Added `docs/par011-dropin-evidence-memo.md` as a dedicated evidence scaffold for deferred 4nec2 drop-in compatibility work.
- **GPU kernel stubs** (Phase A expansion): Extended `nec_accel::gpu_kernels` module with additional kernel scaffolds:
  - `HallenRhsGpuKernel` for Hallén RHS vector computation with excitation handling
  - `PocklingtonMatrixGpuKernel` for matrix assembly with segment-pair element distribution
  - `KernelTiming` struct for capturing prep/exec/retrieval timing data (microsecond resolution)
  - 4 new unit tests for kernel construction and sizing (12 total nec_accel lib tests)
  - GPU-compatible data structures prepared for future CUDA/OpenCL replacement
- **CLI GPU FR integration** (Phase B): Added `--gpu-fr` command-line flag to dispatch radiation pattern computation to GPU kernel stub:
  - Far-field points routed through `HallenFrGpuKernel` when flag is enabled
  - Maintains full output parity with CPU far-field path
  - Integration tested with 6 GPU stub tests + existing exec_modes contract tests
- **Performance benchmarking** (Phase D): Added optional timing instrumentation for GPU kernel operations:
  - `--bench` CLI flag to enable benchmarking mode
  - `--bench-format <human|csv|json>` to emit machine-readable benchmark records while preserving the standard human-readable report output
  - `FNEC_GPU_BENCH` environment variable control (set to "1" to enable timing collection)
  - `compute_hallen_fr_point_with_timing()` API returns `(result, KernelTiming)` tuples
  - Timing breakdown: prep (coordinate transform), exec (far-field summation), retrieval (stub: zero)
  - Ready for future GPU timing collection once real CUDA/OpenCL kernels are wired
- Corpus validation framework already supports pattern and current-gate scenarios (Phase C); enhancements documented for future use.

### Changed

- Added missing `GE` cards to three corpus decks (`dipole-ld-series-rc-51seg`, `dipole-ld-series-rl-51seg`, `tl-two-dipoles-linked-seg0`) so `corpus_deck_sanity` passes consistently in local hooks and CI.
- Native CLI startup now auto-selects execution mode when `--exec` is omitted by running a quick execution probe (CPU threads, frequency-point count, and accelerator dispatch availability) and choosing among `cpu`/`hybrid`/`gpu` heuristically for the current workload shape.
- Consolidated benchmark documentation into a single canonical file (`docs/benchmarks.md`) and removed the duplicate `docs/benchmark.md` shim.
- Benchmark docs now explicitly map reported numbers to four execution modes: CPU single-thread, CPU multithread, GPU, and hybrid (CPU multithread + GPU), with a dedicated local four-mode coverage result block.
- Sinusoidal topology gating advanced through A4: the solver now accepts collinear wire-chain geometries (including multi-wire chains) with orientation/order-agnostic endpoint connectivity checks, and still falls back for disconnected/branched/unsupported topologies.
- Added a gitignored benchmark host env pattern (`.benchmark-hosts.env` with tracked `.benchmark-hosts.env.example`) and updated `scripts/pi-remote-benchmark.sh` to accept env defaults (`FNEC_BENCH_TARGET`, `FNEC_REMOTE_REPO_SUBDIR`).
- Remote benchmark tooling now supports execution-mode sweeps (`FNEC_BENCH_EXECS`) and records `diag_spread` plus `sin_rel_res` in benchmark CSV output and comparison reports.
- Added `scripts/pi-benchmark-summary.sh` to summarize a single benchmark CSV without pandas or ad hoc shell commands.
- Added `sin_rel_res` to CLI diagnostics: the sinusoidal basis relative residual captured before any fallback decision, enabling solver-quality trending across runs (0.0 for non-sinusoidal modes).
- Added `diag_spread` to CLI diagnostics as a conditioning proxy (ratio of max/min diagonal magnitudes of the solved system matrix), enabling quick stability checks in automation.
- Added sinusoidal A2 regression checks that compare sinusoidal-mode impedance output against Hallen on `dipole-freesp-51seg` and `frequency-sweep-dipole` corpus decks.
- Sinusoidal solver routing is now topology-gated for A1: it runs only on single-wire collinear decks and otherwise falls back explicitly to pulse with `sinusoidal->pulse(topology)` diagnostics.
- Completed PAR-008 coverage-matrix scope: NEC-5 validation scenario classes are now explicitly mapped to current corpus-backed in-scope equivalents, with out-of-scope classes and rationale documented for phased deferral.
- Updated support and CLI docs to mark RP pattern output as implemented in the text-report path (with remaining export/near-field scope still deferred).
- Corpus validation now numerically checks stored RP pattern samples instead of only asserting pattern-table presence.
- Corpus validation now also checks the stored vertical/horizontal gain columns and axial ratio for locked RP sample angles.
- RP corpus angle coverage was expanded from 2 locked sample angles to 7 locked angles across the theta sweep.
- Added a second RP corpus case with non-z-axis geometry and multi-phi sample locking to validate true azimuth-cut coverage.
- Corpus validation now also records external-reference deltas for RP pattern samples when `external_reference_candidate.pattern_samples` is present.
- Added `nec2c` external RP sample candidates for the multi-phi x-axis corpus case so parity tracking now covers both current RP decks.
- RP corpus cases can now opt into external-pattern CI gates via `ExternalGain_absolute_dB` and `ExternalAxialRatio_absolute` in `tolerance_gates`.
- Corpus validation now also supports optional external impedance CI gates (`ExternalR_*`/`ExternalX_*`) for scalar, multi-source, and frequency-sweep candidates.
- Enabled the first external impedance CI-gated case (`frequency-sweep-dipole`) with absolute candidate thresholds (`ExternalR_absolute_ohm=15.0`, `ExternalX_absolute_ohm=50.0`).
- Enabled a second external impedance CI-gated case (`dipole-ground-51seg`) with absolute candidate thresholds (`ExternalR_absolute_ohm=10.0`, `ExternalX_absolute_ohm=30.0`).
- Roadmap now defines a required benchmark-mode matrix across all target classes: CPU single-threaded, CPU multithreaded, and GPU offload.
- CLI now accepts `--exec <cpu|hybrid|gpu>` for real runs; `hybrid`/`gpu` are scaffolded execution modes that currently fall back to CPU with explicit diagnostics.
- `--exec hybrid` now performs coarse-grain multithreaded FR sweep solving (parallel per-frequency solve with ordered report output); GPU execution remains scaffolded.
- `--exec hybrid` now uses split-lane FR scheduling (CPU-parallel lane + GPU-candidate lane) with deterministic ordered report output; GPU-candidate lane points currently emit explicit fallback warnings and execute on CPU until GPU kernels are wired.
- Hybrid and GPU-mode fallback routing now flows through a concrete `nec_accel` dispatch API (`dispatch_frequency_point`) so future GPU kernel wiring has a stable integration seam.
- Added an opt-in accelerator stub dispatch path (`FNEC_ACCEL_STUB_GPU=1`) so `DispatchDecision::RunOnGpu` can be exercised end-to-end in CLI hybrid and gpu execution flows without changing output contracts.
- Added a tracked parity item for filename-steered 4nec2 solver-binary drop-in compatibility mode, including contract-preservation and throughput validation goals.
- Retargeted 4nec2 external-kernel drop-in compatibility work to a farther-future window (Phase 4-5) after assessing real NEC2MP replacement artifacts and integration scope.
- Expanded PAR-011 with an implementation discovery checklist (binary-name matrix, install/invocation contract, file side effects, dependency surface, fixtures, and benchmark protocol) to reduce future re-research cost.
- Added GNU NEC (`https://sourceforge.net/projects/gnu-nec/`) as an additional open-source reference candidate in architecture and PAR-011 source notes.
- Refined filename-steered 4nec2 compatibility warnings to explicitly report whether execution was auto-steered or an explicit `--exec` value was preserved.
- Extended drop-in compatibility contract tests to cover both `nec2dxs*` and `4nec2*` alias-name detection paths.
- Populated `docs/par011-dropin-evidence-memo.md` with concrete NEC2MP artifact evidence (inventory, readme findings, SHA256 fingerprints) and a phased docs-only PAR-011 implementation plan with `AT-PAR011-*` acceptance tests.
- Explicitly postponed PAR-011 compatibility harness-skeleton work in current scope (option 3 deferred).
- Explicitly postponed PAR-011 compatibility harness-skeleton work in current scope (option 3 deferred).
- **PH2-CHK-003 — LD/TL/NT implemented semantics (2026-05-10)**: LD cards (types 0–5) and TL lossless-line cards (`type=0`) are now parsed in `nec_parser` and applied as impedance stamps in the solver; NT cards are parsed for staged portability and emit a deferred-support warning instead of an unknown-card warning. 5 `ld_loads.rs` and 3 `tl_cards.rs` integration tests updated to Phase-2 assertions; 14 corpus reference entries in `reference-results.json` updated (3 LD loaded-value cases, 4 TL coupled-dipole cases, 7 NT deferred-warning cases); `parser_warnings.rs`, `report_contract.rs`, and `scriptability_contract.rs` tests updated to Phase-2 contracts.
- **PH2-CHK-007 — NEC-5 validation matrix ticked done (2026-04-30)**: The PH2-CHK-007 traceability matrix in `docs/corpus-validation-strategy.md` (row IDs `PH2N5-001` … `PH2N5-010`) carries explicit `in-scope implemented` / `in-scope deferred` / `out-of-scope` statuses with corpus case mappings, and `phase2_nec5_matrix_rows_are_traceable_to_corpus_cases` in `apps/nec-cli/tests/corpus_validation.rs` enforces row-ID presence, status validity, and corpus-case existence in CI. The PH2-CHK-007 done signal is therefore already met by prior PH2-CHK-005 work; this entry records the roadmap tick.
- **PH2-CHK-002 — Buried/near-ground guardrails ticked done (2026-04-30)**: `buried_wire_geometry_error` in `apps/nec-cli/src/geometry_validation.rs` fails fast with an actionable diagnostic when active-ground decks include `z<0` segments; `buried_wire_with_active_ground_fails_fast_with_actionable_error` and `near_ground_wire_with_active_ground_runs_without_deferred_warning` regression tests lock both branches in `apps/nec-cli/tests/ground_diagnostics.rs`; supported `dipole-gn2-near-ground-51seg` and unsupported `dipole-gn2-buried-unsupported` corpus fixtures are gated by warning / forbidden-warning / `expected_hallen_error_contains` contracts; `par002_ground_checklist_cases_are_present_and_contracted` enforces the matrix. The PH2-CHK-002 done signal is therefore already met by prior PH2-CHK-001 work; this entry records the roadmap tick.
- **PH2-CHK-004 — Report/table parity ticked done (2026-04-30)**: All 6 table sections implemented and CI-locked — `FEEDPOINTS`, `SOURCES`, `LOADS`, `CURRENTS`, `RADIATION_PATTERN`, `SWEEP_POINTS`; 5 report-contract tests in `apps/nec-cli/tests/report_contract.rs` lock headers, row parsing, section presence, and per-frequency block ordering (`FEEDPOINTS → SOURCES → LOADS → CURRENTS → SWEEP_POINTS`); 7 scriptability-contract tests in `apps/nec-cli/tests/scriptability_contract.rs` enforce machine-parseable stdout and stderr-only warnings. The PH2-CHK-004 done signal is already met by prior PH2-CHK-003 + 0.3.0 report work; this entry records the roadmap tick.
- **PH2-CHK-008 — Scriptability preservation ticked done (2026-04-30)**: 7 scriptability-contract tests lock stdout-only report stream, stderr-only warnings/bench records, `LOADS`-on-stdout (Phase-2), and exit-code contracts (code 1 on file-read error, code 2 on bad args); 11 core-flags-contract tests lock `--solver`, `--pulse-rhs`, `--exec`, `--bench-format` error/usage contracts and combined-flag success run. All 18 tests pass with zero regression after Phase-2 table and diagnostic additions; this entry records the roadmap tick.

## 0.2.0 — 2026-05-01

### Added

- **GM/GR card support**: GM (Geometry Move) and GR (Geometry Repeat) cards are now parsed and
  applied during geometry expansion. GM rotates/translates wire ranges (in-place or as copies with
  incremented tags); GR repeats all existing wires by successive z-axis rotations.
- **Segment current distribution table**: CLI output now includes a `CURRENTS` section listing
  TAG, SEG, I_RE, I_IM, I_MAG, I_PHASE (deg) for every segment after the feedpoint table.
- **Multi-wire Hallen fix**: per-wire homogeneous constants and endpoint constraints; passive wires
  now correctly receive zero RHS. Yagi and multi-source corpus validation now produces correct
  impedances (Yagi: 30.6+j5.0 Ω, multi-source: 152.4+j31.6 Ω each port).

### Changed

- GE I1=-1 warning now says "requests below-ground wire handling (no image method);
  treating as free-space" instead of a generic "not yet supported" message.
- GE I1=other unknown values now include the valid range hint
  `(valid values: 0=free-space, 1=PEC image, -1=below-ground)`.
- Updated corpus reference values for yagi-5elm-51seg and multi-source decks.

## 2026-04-24

### Added

- Added Phase 1 `GN` card support for perfect-ground (`GN 1`) Hallen runs.
- Added PEC image-method contribution path in Hallen matrix assembly.
- Added parser and solver tests that cover GN parsing and ground-aware matrix behavior.

### Changed

- Updated corpus ground regression reference (`dipole-ground-51seg`) to GN-aware Hallen values.
- Updated support boundary documentation to reflect current GN status (`GN 1` supported; Sommerfeld/Norton deferred).

## 2026-04-22

### Added

- Standard frontmatter requirements for all docs under `docs/`.
- Requirements, steering, roadmap, architecture, design, backlog, SBOM, and memory structure.
- CI automation design for docs stamping and validation.

### Changed

- Documented recent MoM kernel investigations and convergence behavior in new solver notes.
- Added an applied-math reference document with key EFIE/Pocklington/Hallen formulas.
- Added an implementation plan for continuity-enforcing rooftop/sinusoidal basis work.
- Added prominent README support/sponsoring note.
- Added project-local temporary work folder ignore guidance.
- Added regression tests for Hallén RHS symmetry/shape and Hallén/continuity solver behavior.
- Added CLI solver mode selection (`--solver hallen|pulse|continuity`) and single-chain continuity routing.
- Added documented mode benchmark deltas across segment counts in solver findings.
- Added explicit Hallen vs Pocklington matrix routing by solver mode and post-change benchmark notes.
- Added NEC2 reference-inspired pulse RHS wavelength normalization path:
  $$\\frac{1}{dl\\,\\lambda}$$
  and validation notes.

<!-- Compare links.
     Only the contiguous tagged range is linkable: v0.4.0, v0.5.0, v0.6.0,
     v0.8.0 and v0.9.0 were released without tags, so there is no ref to compare
     against and inventing one would be worse than the gap (FND-043). -->

[Unreleased]: https://github.com/dc0sk/fnec-rust/compare/v0.31.0...HEAD
[0.31.0]: https://github.com/dc0sk/fnec-rust/compare/v0.30.0...v0.31.0
[0.30.0]: https://github.com/dc0sk/fnec-rust/compare/v0.29.0...v0.30.0
[0.29.0]: https://github.com/dc0sk/fnec-rust/compare/v0.28.0...v0.29.0
[0.28.0]: https://github.com/dc0sk/fnec-rust/compare/v0.27.1...v0.28.0
[0.27.1]: https://github.com/dc0sk/fnec-rust/compare/v0.27.0...v0.27.1
[0.27.0]: https://github.com/dc0sk/fnec-rust/compare/v0.26.0...v0.27.0
[0.26.0]: https://github.com/dc0sk/fnec-rust/compare/v0.25.0...v0.26.0
[0.25.0]: https://github.com/dc0sk/fnec-rust/compare/v0.24.0...v0.25.0
[0.24.0]: https://github.com/dc0sk/fnec-rust/compare/v0.23.0...v0.24.0
[0.23.0]: https://github.com/dc0sk/fnec-rust/compare/v0.22.0...v0.23.0
[0.22.0]: https://github.com/dc0sk/fnec-rust/compare/v0.21.7...v0.22.0
[0.21.7]: https://github.com/dc0sk/fnec-rust/compare/v0.21.6...v0.21.7
[0.21.6]: https://github.com/dc0sk/fnec-rust/compare/v0.21.5...v0.21.6
[0.21.5]: https://github.com/dc0sk/fnec-rust/compare/v0.21.4...v0.21.5
[0.21.4]: https://github.com/dc0sk/fnec-rust/compare/v0.21.3...v0.21.4
[0.21.3]: https://github.com/dc0sk/fnec-rust/compare/v0.21.2...v0.21.3
[0.21.2]: https://github.com/dc0sk/fnec-rust/compare/v0.21.1...v0.21.2
[0.21.1]: https://github.com/dc0sk/fnec-rust/compare/v0.21.0...v0.21.1
[0.21.0]: https://github.com/dc0sk/fnec-rust/compare/v0.20.0...v0.21.0
[0.20.0]: https://github.com/dc0sk/fnec-rust/compare/v0.19.0...v0.20.0
[0.19.0]: https://github.com/dc0sk/fnec-rust/compare/v0.18.0...v0.19.0
[0.18.0]: https://github.com/dc0sk/fnec-rust/compare/v0.17.0...v0.18.0
[0.17.0]: https://github.com/dc0sk/fnec-rust/compare/v0.16.0...v0.17.0
[0.16.0]: https://github.com/dc0sk/fnec-rust/compare/v0.15.0...v0.16.0
[0.15.0]: https://github.com/dc0sk/fnec-rust/compare/v0.14.0...v0.15.0
[0.14.0]: https://github.com/dc0sk/fnec-rust/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/dc0sk/fnec-rust/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/dc0sk/fnec-rust/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/dc0sk/fnec-rust/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/dc0sk/fnec-rust/releases/tag/v0.10.0
[0.7.0]: https://github.com/dc0sk/fnec-rust/releases/tag/v0.7.0
