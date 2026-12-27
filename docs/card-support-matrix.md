---
project: fnec-rust
doc: docs/card-support-matrix.md
status: living
last_updated: 2026-12-27
---

# NEC Card Support Matrix

This document is the canonical reference for supported, partial, and deferred NEC card behavior in fnec-rust.  It covers every card that appears in the corpus or is relevant to 4nec2 / NEC2 compatibility.

Every field of every card fnec parses is accounted for by one table, `nec_model::card::FIELD_DISPOSITION`, which two tests hold to the parser and the solver (the guard against a field accepted and never read, FND-280/283/285/298); the fields fnec ignores are listed in [Fields fnec reads and does not use](#fields-fnec-reads-and-does-not-use).

Legend: **Full** — complete implementation; **Partial** — accepted and produces useful output, but some semantics are deferred (see Notes column); **Deferred** — parsed for portability but ignored at runtime with an explicit warning; **N/A** — not applicable or not in scope.

## Line conventions

A deck line's **first character**, before anything is trimmed, decides whether it
is a card, as nec2c's `load_line` decides it (FND-329) — in the geometry, the
program cards and the `CM`/`CE` block alike:

- A line beginning with `#` is a comment, skipped silently (nec2c's documented
  form). `#LD …` is no card.
- A line beginning with a **space** is a comment too — nec2c discards it whole —
  so an indented card is **not applied**: ` LD 0 1 11 11 100 0 0` loads nothing,
  ` GW 2 …` builds no wire. fnec warns when the indented line names a card it
  knows, read as a card's name is read below but without the `CM`/`CE` rule
  (` GW 2 …` and ` GW2 …` warn; ` center-fed dipole` and ` CMfoo` do not)
  ("line N: … begins with a space, so NEC-2 reads it as a comment and fnec skips
  it too …; remove the indent to make it a card"); other indented text is
  silent. Before FND-329 fnec trimmed the indent and applied the
  card (164 Ω where nec2c reads 64 Ω).
- A line beginning with a **tab** is refused by name: nec2c reads its mnemonic as
  the tab and the next character and refuses the deck, so neither reading as a
  card nor as a comment would be nec2c's. Remove the tab to make it a card, or
  start the line with `#`. A line of whitespace alone is a blank line, tab or not.
- A line starting with `'` (after any indent) is a comment: 4nec2's convention,
  which nec2c refuses (exit 255, a data card error). fnec accepts it on purpose, a
  documented superset like `$NAME` templates — not a finding.
- A `CM` card **after** `CE` is read as a comment wherever it stands, and the deck
  solves. nec2c 1.3.1 refuses it — among geometry cards with "GEOMETRY DATA CARD
  ERROR", after `GE` with "FAULTY DATA CARD LABEL" — and so does 4nec2's V5.9.3
  kernel ("CARD ERROR - INVALID NUMBER AT INTEGER POSITION 1"), measured
  2026-12-17. A comment cannot change the antenna, so fnec accepts it on purpose,
  a documented leniency like the `'` comment (FND-503).
- A deck saved with a **UTF-8 byte-order mark** (EF BB BF before the first card)
  is refused, as nec2c refuses it, and the message names the mark — it is
  invisible in a terminal, so "unknown card 'CM'" would name a card that looks
  right (FND-502). Save the deck without it (`sed -i '1s/^\xEF\xBB\xBF//'
  deck.nec`). A UTF-16 mark is refused by the deck reader as not UTF-8.
- A comment or blank line between a tapered `GW` (radius 0) and its `GC` is no
  card between them; a `CM` there still is.
- A card's name is **columns 1–2**, as NEC-2 reads it (FND-500): `CMno blank
  here` is a comment reading "no blank here" and `CMCE` one reading "CE" (any
  text may follow `CM`/`CE`), and `GW1 11 …`, `GE0`, `FR0 …`, `GW+1`, `GN-1`
  are the spaced cards, as nec2c 1.3.1 and 4nec2's V5.9.3 kernel read them
  (measured 2026-12-17). The field readers judge what follows the two letters:
  `GW.5` is refused as a bad integer, as both refuse it. A longer word whose
  third letter is no digit, sign or `.` is still one name and refused as an
  unknown card: `END`, `FREQ`, `GWX`. V5.9.3 refuses `END` too; nec2c accepts
  it only because it skips text that is not a number. The message says which
  card NEC would take the word for (`'EN'` followed by `'D'`). Consequence: an
  unindented prose line that begins with `cm` or `ce` (`Center fed …`) is a
  silent comment, as in both references.
- Mnemonics are case-insensitive, fields are separated by whitespace or commas
  (FND-237), and CRLF line endings are read as LF.

Pinned against nec2c 1.3.1 in `apps/nec-cli/tests/line_comments_nec2c.rs`
and, for the card's name, `apps/nec-cli/tests/card_columns_nec2c.rs`.

### A field that is not a number

- fnec refuses it on every card — program cards, ignored cards, `EN` and every
  geometry card's nine fields (FND-345, FND-370) — by card, field and line.
- nec2c 1.3.1 does not read it as 0: it **skips** a token that starts with a
  letter and reads the next number in its place, so every later field moves one
  place left (FND-376, measured with its `DATA CARD` echo). `EX 0 1 11 x 2 3` is
  read as `EX 0 1 11 2 3.0` — an impedance print normalised to 3 Ω — and
  `LD 4 x 1 11 11 50 0` as `LD 4 1 11 11 50.0`, which applies the load. Only
  when nothing, or only zeros, follow the token does the skip look like a 0.
- nec2c stops (exit 255) on a token that starts numeric and then carries a stray
  character (`11x`, `0.5` in an integer field, `1d-3`).
- Consequence: a deck with a trailing comment or a unit after a card
  (`FR 0 1 0 0 29.9 0 MHz`, `XQ 'text`, `GE 0 end of geometry`) solves in nec2c
  and is refused by fnec — delete the text, or move it to a `CM` or `#` line.

Pinned in `apps/nec-cli/tests/nondigit_fields_nec2c.rs`.

## Geometry cards

| Card | Support | Notes |
|------|---------|-------|
| CM / CE | Full | Comment cards; preserved in parse, ignored at runtime |
| GW | Full | Wire-segment definition. The tag and the segment count are whole numbers inside `i32` (nec2c reads a C `int`), the tag not negative and the count at least 1: a negative or out-of-range value is refused by name and line, where it saturated to tag 0 or to the `u32` limit (FND-337). `GW -1` is a stated difference: nec2c solves it as tag −1, fnec's tags are unsigned |
| GE | Full | Geometry end. `GE I1` decides only whether a wire end on the ground plane is joined to its image (`1`) or left open (`0`, `-1`), as nec2c reads it; it does not select a ground — the last `GN` card does. "On the ground plane" is nec2c's band, within 10⁻³ of the segment's length of z = 0; under `GE 1` such an end is snapped to z = 0 (FND-243). Refused, by name: a value outside `-1..=1` (nec2c reads other values by sign, which NEC-2 does not define); `GE 1` with no `GN` ground (nec2c then solves free space while joining z = 0 ends to an absent image; fnec read it as a perfect ground until FND-241); and a wire end on the ground plane under `GE 0`/`-1` or with no `GE` card, which nec2c solves as an open end whose answer does not converge (FND-242). The blank fields (`I2`, `F1`–`F7`) are read and checked like every geometry field (FND-370); a non-zero `I2`, which NEC-2 does not define and nec2c 1.3.1 crashes on (SIGSEGV), is ignored with a warning. Pinned against nec2c in `apps/nec-cli/tests/ground_flags_nec2c.rs` |
| GM | Full | Geometry move, NEC-2 semantics: I2 = NRPT (number of new structures, 0 = move in place), F7 = ITS (the tag whose first segment begins the affected suffix, in definition order; 0 = whole structure). Copies are cumulative and tagged `tag + k*ITGI`; an in-place move applies ITGI to the tags too; tag-0 segments are never retagged; an ITS naming no wire is refused, as nec2c does. A stated difference (FND-374): a `GM` whose ITS names a tag **above every wire** is refused too ("no wire is defined before this card"), where nec2c ignores the card and solves the wires after it unmoved, even one carrying that tag — a `GM` moves only the wires above it, so solving it would answer for a different antenna (`apps/nec-cli/tests/copy_on_empty_nec2c.rs`). Trailing fields may be omitted. A `GM` with a copy count before any wire copies nothing, whatever the count, as nec2c does (FND-340). ITGI, NRPT and ITS are whole numbers (a fraction is refused, as nec2c stops on it), and NRPT and ITS may not be negative (FND-337). A negative ITGI is refused by name: it yields negative tag numbers that fnec's unsigned tags cannot represent. A same-tag copy (ITGI = 0) is numbered and addressed as nec2c does — segment *n* of a tag is its *n*-th occurrence, so "tag 1 segment 77" is the centre of a 51-segment wire's copy — and is its own wire (FND-135). Every card of `GW`, `GA`, `GH` and every copy `GM`, `GR` or `GX` makes is its own wire whatever it is tagged: a tag is a label for addressing, never part of the geometry, so a loop, a folded dipole or a stepped element written on one tag, or on tag 0, solves as it does on distinct tags and as nec2c solves it (FND-335). Pinned against nec2c in `crates/nec_solver/tests/gm_nec2c.rs` (captured 2026-08-30). One documented limit: a same-tag copy (ITGI=0) makes two segments share a (tag, index), and fnec addresses the first — nec2c can name the nth occurrence. No currently-working deck is affected; tracked as FND-135. Was wrong in two fields until FND-119 |
| GR | Full | Geometry repeat, as NEC-2 reads it (FND-247): `GR I1 I2` makes the structure so far occur `I2` times in all, the original included, 360°/`I2` apart about z, tags `+ I1` per occurrence (tag 0 kept, FND-248). NEC-2's card has no angle and nec2c ignores a third field; fnec accepts one that is 0 or 360/`I2` and refuses any other value by name, because fnec before 0.23.0 read `GR I1 k F1` as `k` *additional* copies `F1` degrees apart — the refusal gives that structure's spelling (`GR I1 k+1` or a `GM`). Also refused, as nec2c stops on them: `I2` below 1, fractional fields; and a negative `I1`. Pinned in `apps/nec-cli/tests/gr_card_nec2c.rs` A `GR` before any wire repeats nothing, whatever its count, as nec2c does (FND-340) |
| GS | Full | Scale the structure: `GS I1 I2 F1` multiplies the ends and radius of every segment defined so far — `GM`/`GR` copies included — by `F1`, as nec2c does; wires after it are not scaled, later `GM` moves are in the new units, two cards compound, and `I1`/`I2` are ignored. Refused, as nec2c stops on them: `F1` missing or not positive, and a fraction in `I1`/`I2` or text in any of the nine fields — the blank ones are read and checked too (FND-370). Pinned in `apps/nec-cli/tests/gs_card_nec2c.rs`. A geometry card (`GW`, `GM`, `GR`, `GS`, `GE`) after `GE` is refused, as nec2c refuses it (FND-245) |
| GX | Full | Reflect the structure: `GX I1 I2`, `I2`'s digits `XYZ` selecting the planes (x → −x for X, and so on), run z, then y, then x, as nec2c's `reflc` does. Each pass appends a mirrored copy of every segment present, tagged `tag + I1` (tag 0 stays 0), and the increment doubles per pass. Refused by name: a segment in or crossing its plane (nec2c stops on it; fnec also refuses the small crossings nec2c lets through to overlapping copies), a negative or fractional field, `I2` outside 0–999. A z-reflection over a ground buries the copy and is refused as a buried wire. Pinned in `apps/nec-cli/tests/gx_card_nec2c.rs` |
| GA | Partial | A wire arc, as nec2c's `arc` builds it: `GA ITG NS RADA ANG1 ANG2 RAD`, `NS` segments on a circle of radius `RADA` about the origin in the plane y = 0, from `ANG1` to `ANG2` degrees measured from +x toward +z; move it with `GM`. **Solved on `--solver mpie` only**: every node is a bend, so every straight run is one segment long, which the Hallén geometry refuses by name (its per-wire fallback read a half circle 40 % off nec2c). Refused, as nec2c hangs on or builds them wrong: `NS` < 1, `RADA` ≤ 0, a zero span or one over 360°, a segment spanning 180° or more. Segment table pinned against nec2c's; impedance converges to nec2c (`apps/nec-cli/tests/ga_gh_card_nec2c.rs`) |
| GH | Partial | A helix or spiral, as nec2c's `helix` builds it: `GH ITG NS S HL A1 B1 A2 B2 RAD`, `NS` segments from z = 0 up |`HL`|, `x = a(z)·cos(2πz/S)`, `y = b(z)·sin(2πz/S)`, uniform (`A2 = A1`, `B1 = 0` reading as `A1`) or tapered linearly (`B2 = 0` reading as `A2`); `HL < 0` is the other handedness. Read as NEC-2 / nec2c reads it (NEC-4's layout is not detected). **Solved on `--solver mpie` only**, as `GA`. Refused: `S` ≤ 0 (nec2c hangs on 0), `HL` = 0 (the flat spiral, which nec2c builds as zero-length segments), negative radii, every radius zero, and the two spellings nec2c reads otherwise than NEC-2 defines — `B2` given with `A2 = A1` (nec2c ignores it) and `B1 = 0` in a taper (nec2c starts the helix flattened). Pinned as `GA` |
| GC | Full | A tapered wire, as nec2c's `wire` builds it: a `GW` of radius 0 and directly after it `GC I1 I2 RDEL RAD1 RAD2` (`I1`/`I2` ignored, as NEC-2 defines them, but read and checked like the blank `F4`–`F7`: a fraction or text there is refused, as nec2c stops on it, FND-370), each segment `RDEL` times the one before (the first `L(1 − RDEL)/(1 − RDEL^NS)`), the radii geometric from `RAD1` to `RAD2`. Both solvers take each segment's radius; the Hallén solve takes the taper as one wire a segment, so each radius change is a joint on its section graph, and warns that no trusted reference value exists for radius steps (FND-504, PH10-CHK-003). Refused by name: a radius-0 `GW` without its `GC` next, a `GC` after anything else (nec2c's "GEOMETRY DATA CARD ERROR"), `RDEL`, `RAD1` or `RAD2` not positive, one segment given two radii (nec2c silently uses `RAD1`), a segment tapered under 2 radii or 3 µm. Each taper equals its written-out `GW` twin and approaches nec2c (`apps/nec-cli/tests/gc_card_nec2c.rs`) |
| GN type −1 | Full | Null-ground explicit free-space (same as omitting GN) |
| GN type 0 | Partial | Finite ground via a **normal-incidence scalar** reflection coefficient on the (correct-signed, PH9-CHK-006) image. Impedance is accurate (≈ Sommerfeld, ~10%, gated vs nec2c) for antenna heights ≥ ~0.2 λ; below 0.1 λ it is a reflection-coefficient approximation (no surface wave) and fnec **warns** — unless the exact **Sommerfeld surface wave** is enabled via `--ground-solver sommerfeld` for any straight wire — horizontal, vertical or tilted (PH9-CHK-006) — which reproduces nec2c GN2 incl. the low-height sign flip where every segment is no longer than its height and the wire is 0.01 λ up or more (below that it reads R 6–23 % low on a λ/2 dipole and further off on a longer wire, with a caveat; FND-367); bent or mixed geometry, and a segment longer than its height (FND-325), are declined with a warning and keep the scalar-Γ result. Angle/polarization-dependent Fresnel (RCM) is deferred |
| GN type 1 | Full | Perfect-conductor (PEC) image method (correct-signed image, PH9-CHK-006). Wires standing on the ground plane (the ground-mounted monopole) are solved by explicit images on `--solver hallen` (FND-082); on that doubled structure they take voltage and current sources, `LD` loads, `TL`/`NT` networks (each mirrored between the image ports) and incident plane waves, and wires grounded at both ends or meeting at a ground point solve as section graphs. Refused, by name: a wire lying in the plane, a doubled structure no route takes (a one-segment run), and a current source with a network (as everywhere, FND-123). `LD` loads with a plane wave solve, mirrored as the same load on the image (FND-197) |
| GN type 2 | Partial | Aliases the GN0 scalar finite-ground path by default; the true Sommerfeld surface wave is available via `--ground-solver sommerfeld` for a single straight wire (collinear segments), horizontal / vertical / tilted, with one feed and no TL/NT network and every segment no longer than its height (feedpoint Z only, nec2c GN2, PH9-CHK-006; caveated below 0.01 λ, where it reads R 6–23 % low on a λ/2 dipole and further off on a longer wire, FND-367; bent or side-by-side parallel geometry, several feeds, networks and a segment longer than its height (FND-325) are declined with a warning and keep the scalar-Γ result), or via `--solver mpie` for the full near-ground **currents/patterns** on **any wire above ground**, straight or bent, however close to it — the exact image over `GN 1` (FND-238), and over a finite ground that image scaled by `(εc − 1)/(εc + 1)` plus a tabulated Sommerfeld remainder (FND-239), checked against nec2c's converged value down to 0.05 m (and 2 mm for a vertical). Only a wire that reaches the `z=0` plane is rejected on the MPIE path |
| GN other | Refused | A type outside NEC-2's `-1..=2` is refused by name: nec2c solves it inconsistently (perfect-ground currents under a finite-ground pattern). Until FND-241 fnec solved it in free space with a warning. With several `GN` cards the last one is the ground, as in nec2c |

### GN field mapping

`GN I1 I2 I3 I4 F1 F2 F3 F4 F5 F6`, read by position like every card fnec parses (a missing field is zero; FND-283). The 4nec2/xnec2c form `GN I1 0 0 0 F1 F2 [0 0 0 0]` is accepted silently. Pinned in `crates/nec_parser/src/lib.rs` and `apps/nec-cli/tests/ground_flags_nec2c.rs` (nec2c 1.3.1).

| Field | NEC-2 meaning | fnec |
|-------|---------------|------|
| I1 | ground type | as above |
| I2 | NRADL, radial wires of a ground screen | over `GN 0`: **refused** — nec2c's currents change with the screen (a dipole 5 m up at 29.9 MHz over 13/0.005: 75.13 + j30.98 → 71.56 + j24.85 Ω with 16 radials of 20 m) and fnec does not model one; over `GN 2`: **refused**, as nec2c stops on it (RADIAL WIRE G.S. APPROXIMATION MAY NOT BE USED WITH SOMMERFELD GROUND OPTION); over `GN 1`/`GN -1`: ignored with a warning, as nec2c ignores it |
| I3, I4 | not read by NEC-2 | ignored with a warning when nonzero |
| F1, F2 | ε_r, σ (S/m) | the ground's medium; both zero (or omitted) names no medium: nec2c computes NAN there, and fnec takes average ground 13 / 0.005 **with a warning**, writes it onto the card (so the NEC-2D report and the GUI's fields show the medium the solve uses) and does nothing for `ε_r` or `σ` written out, `σ = 0` (a lossless ground) included (FND-338). A **negative `ε_r` is refused** by card, field 5 and line (FND-375): it was solved as `ε_r = 0` without a word, and nec2c is no reference there (NaN at exit 0 over `GN 2` for −13, finite numbers for −1). `ε_r = 0` with `σ` given is a pure-conductivity medium, solved as nec2c solves it; a negative `σ` is NEC's other form of the loss (FND-194) and is read |
| F3, F4 | with I2 ≠ 0: screen radius, wire radius | refused with I2 (above) |
| F3–F6 | with I2 = 0: a second medium or cliff (ε, σ, distance, height) | ignored with a warning: only nec2c's `RP` modes 2, 3, 5 and 6 read it, which fnec refuses; nec2c's `RP 0` pattern and currents are those of the first medium alone (measured) |
| all of I2–F6 | over `GN 1` / `GN -1` | ignored with a warning, as nec2c ignores them |

## Program-control cards

**Card groups (FND-327).** `LD`, `EX` and `TL`/`NT` each form a *group* of
consecutive cards, as nec2c's `iflow` has it. A card of another family — `FR`,
`GN`, `GD`, `KH`, `EK`, `CP`, `XQ`, `RP`, `NE`, `NH` and every other card but
`PT`, `PQ` and comments — between two cards of one family **discards the earlier
cards of that family** when the later one arrives: `LD 5 / EX / LD 17` loads
segment 17 only, `EX 1 / FR / EX 2` drives tag 2 only. fnec does the same, with
one warning naming the restarting card, the card that broke the group and every
discarded card. The echo of the deck (NEC-2D's `DATA CARD` list) still lists them;
the GUI editor and Save-as do not show or write a discarded card. Cards that are
together all stay: `TL` and `NT` are one family, and two loads on one segment add.

| Card | Support | Notes |
|------|---------|-------|
| FR | Full | `FR I1 I2 I3 I4 F1 F2`, read by position (FND-287): I1 step type (0 linear, 1 multiplicative), I2 the number of frequencies (0 reads as 1), F1 the frequency in MHz, F2 the step; I3/I4 are not read. Every step is solved and reported. fnec's old 4-field shorthand `FR I1 I2 F1 F2` (read before 0.26 by counting fields) is refused with its rewrite when a field 3 or 4 is written as a real, as nec2c stops on it; an all-integer `FR 0 1 30 0` reads I3 = 30 and F1 = 0, and its "0 MHz" refusal names the fifth field. An integer field holding a fraction is refused on every card (FND-300) |
| EN | Full | Terminates parse |

## Excitation cards

Excitation types follow canonical NEC2 numbering (see
`docs/ph8-chk-002-plane-wave-excitation.md`). Types 0 to 5 all solve; the Notes
column gives each partial type's limits. A type above 5 is refused by name
("EX: … is not yet supported"), never solved as type 0.

| Card | Support | Notes |
|------|---------|-------|
| EX type 0 | Full | Applied-field voltage-gap source; `I2 = 0` makes `I3` an absolute segment number, as NEC-2 and every other card's reference read it (FND-282; fnec looked for a wire tagged 0 until then). supported across all solver paths (Hallen, pulse, continuity, sinusoidal, mpie). I4's units digit 1 prints NEC-2's input-impedance table over a sweep, normalized to F3 or, with F3 = 0, to the sweep's largest \|Z\| (`INPUT_IMPEDANCE`, FND-309; in JSON each record's `input_impedance`, FND-314; NEC-2D refuses); units 2–9, and units 1 with a negative F3, are refused, as NEC-2 does not define them. The default Hallen path solves **degree-3+ (T/Y) junctions** and **closed loops** on its section graph (FND-162 stages 2+3) when the deck has voltage sources (or an EX 4 current source), LD loads and TL/NT networks allowed, perfect-ground contact through the image problem, every straight section ≥ 2 segments; outside that scope it falls back per wire and warns. `--solver mpie` (PH9-CHK-007) also solves junctions and loops, and gives near-ground currents over Sommerfeld ground; it feeds the graph node nearest the driven segment. Two type-0 cards on one segment drive it as NEC-2 does: the **last** card alone (nec2c assigns, `matrix.c:748`), with one FEEDPOINTS row and a warning per overridden card (FND-305; fnec summed them until then); a `TL`/`NT` port on a segment more than one card drives is refused, as nec2c prices that network from the first card and drives the structure with the last. F1 = F2 = 0, or blank, or any \|F1 + jF2\| below 1e-20 drives the source at **1 + j0 V**, as nec2c does (`main.c:586-588`), with a warning; the card echo keeps it as written (FND-328; fnec drove it at 0 V until then, or refused a lone one blaming the frequency) |
| EX type 1 | Partial | Incident plane wave, linear polarization. **Solves** on `--solver hallen` for a single straight wire (receiving antenna → induced `CURRENTS`, no feedpoint); validated vs nec2c shape + reciprocity (PH8-CHK-002). Straight non-junctioned multi-wire (parallel arrays) supported; **degree-2 junctioned geometry** (bends, start-to-start / end-to-end splits, inverted-V) now solves on continuous conductor paths (PH9-CHK-002 receive side); since FND-162 a bend is modelled (per-section terms, bend rows, corner term) and the induced currents track nec2c at a bend (90° L 3.6 %, U 1.1 %), gated at two meshes and by the absolute reciprocity level. **Over perfect ground** the forcing carries the ground-reflected wave, as nec2c's does (FND-170; it was absent, and a straight dipole came out 55 % off): straight, bent and junction decks track nec2c within their own free-space error (a 10 m dipole 5.8 → 3.3 % at 42 → 84 segments, free space 5.6 → 3.2 %; a T 0.56 %). Over finite ground (`GN 0`, `GN 2`) the reflected wave takes nec2c's Fresnel coefficients; its ratio to the free-space current matches nec2c's to 0.16 % 3 λ up in both polarizations, and 2.4 % at 0.24 λ, where fnec's own finite-ground matrix model shows. Wires touching perfect ground (a ground-mounted monopole) solve on the doubled structure — exactly the free-space double lit from θ and from 180° − θ, and a monopole 4.64 → 2.70 % from nec2c at 21 → 41 segments; a wave from below the ground plane (θ > 90°), and a wire lying in the plane are refused, by name; loads solve, mirrored as the same load on the image (FND-197); degree-3+ (T/Y) junctions and closed loops solve on the section graph (FND-162 stage 5; with `LD` or `--loads-config` loads as columns of the graph system, FND-197), and `--solver pulse` fails fast. NTHETA×NPHI incidence-angle sweeps emit a `RECEIVE_PATTERN` (PH9-CHK-001) |
| EX type 2 | Partial | Incident plane wave, right-hand elliptic. **Solves** on `--solver hallen` for a single straight wire via the complex polarization vector (axial ratio F6); reduces to linear for a z-wire / AR=0; tilted-wire currents match nec2c (PH8-CHK-002). Non-junctioned multi-wire supported |
| EX type 3 | Partial | Incident plane wave, left-hand elliptic. Same as type 2 with opposite handedness. The legacy `--ex3-i4-mode` flag is an obsolete no-op |
| EX type 4 | Partial | Current source (fnec's NEC-4-flavoured *segment* current; NEC-2's own EX 4 is an elementary Hertzian source at a POINT in space, a different drive, so nec2c cannot arbitrate between the two here). Since FND-118 a current source is the unit-voltage delta-gap solve rescaled by `i0 / I_feed`, which is exact for a linear system — so `Z = V/i0` equals the voltage-source impedance BY CONSTRUCTION, on every geometry and over any ground, not merely to within a tolerance. Before that it had its own augmented solver and agreed only in free space (0.02%), diverging 6.5% over ground and 6.4% on a bent conductor. Straight and degree-2 junctioned geometry both supported, and degree-3+ (T/Y) junctions and closed loops on the section graph (FND-162 stage 5); `--solver pulse` fails fast, and two current sources are refused (FND-129). Anchored against the MPIE kernel over ground in `apps/nec-cli/tests/current_source_ground_anchor.rs`, since the two drives agreeing is now definitional and cannot serve as its own gate. A current of 0 A (F1 = F2 = 0 or blank) is **refused** by name: NEC-2's 1 V default is for voltage sources only, and 0 A drives nothing (FND-328) |
| EX type 5 | Partial | Voltage source (current-slope discontinuity). **Solves** as a voltage source via fnec's applied-field method — same result as type 0 (PH8-CHK-003). NEC's separate current-slope source is not modelled, and the deck says so with a warning, once per deck (FND-339): nec2c's own EX 5 against its own EX 0, half-wave dipole, 1 mm, 29.9 MHz: R +7.7 % and X +6.0 % at 21 segments, +8.7 / +7.8 at 51, +10.5 / +10.0 at 101, +13.8 / +13.4 at 201, +19.3 / +19.0 at 401 (nec2c 1.3.1, 2026-12-05) — it does not converge with the mesh, so no fixed percentage is a bound; the "~6 %" this row used to give was one mesh's figure. The equality with type 0 is gated (`ex_cards.rs`); the difference from nec2c is not, because it is a mesh-dependent property of nec2c's source, not a target. Type-5 cards on a segment **add** to its drive — to each other and to the last type-0 card — as nec2c's `qdsrc` does (FND-305). A zero or blank voltage is 1 + j0 V with a warning, as for type 0 (nec2c `main.c:561-563`, FND-328); beside a type-0 card on the same segment it then adds 1 V, so fnec prints one row at V = 2 where nec2c prints a row per card — FND-305's representation, not a new difference |

## Load cards

| Card | Support | Notes |
|------|---------|-------|
| LD type 0 | Full | Series RLC: `Z = R + j(ωL − 1/(ωC))`. Every `LD` type is stamped on Hallén and, since PH10-CHK-004, on `--solver mpie` — there as the load times the segment's centre current, NEC's own model, projected on the triangle bases as the `EX` gap is |
| LD type 1 | Full | Parallel RLC: `Z = 1 / (1/R + 1/(jωL) + jωC)` |
| LD type 2 | Full | Series RLC per metre: type 0 with `R`, `L` and `C` each times the segment length Δ (Ω/m, H/m, F/m), as NEC-2 and nec2c define it. Until FND-280 fnec read it as a lumped series RL and ignored `C` |
| LD type 3 | Full | Parallel RLC per metre: type 1 with `R`, `L` and `C` each times Δ. Until FND-280 fnec read it as a lumped series RC |
| LD type 4 | Full | Series impedance (frequency-independent): `Z = R + jX` |
| LD type 5 | Full | Wire conductivity: the exact internal impedance of a solid round wire, `Z = dl · γ/(2π a σ) · I0(γa)/I1(γa)` with `γ = (1+j)/δ`, `δ = √(2/(ωμ0σ))` (`loads.rs`, `wire_internal_impedance`). It reduces to the DC resistance `dl/(σπa²)` at low frequency and to the surface impedance `dl(1+j)/(2πaσδ)` once δ ≪ a. **NEC-2D prints the same exact form; nec2c prints the surface form at every σ**, so the two agree only for δ ≪ a (copper, any HF wire): at σ = 100 S/m, 1 mm, 29.9 MHz (δ/a = 9.2) nec2c's 41.19 + j41.18 Ω on a 0.238 m segment is 18 times below the segment's 757.88 Ω DC resistance, and fnec's 757.88 + j2.24 Ω is the bound-respecting value — nec2c is not the reference there (FND-347; `corpus-validation-strategy.md`, "Where nec2c is not the reference"). The row used to give `dl/(2π·a·σ)`, which is neither |
| LD other | Refused | Any other type — a negative one included (`LD -1` is NEC-2's "clear the loads of an earlier run", meaningless in fnec's single run and undefined after another LD, FND-292) — a type-5 load with σ ≤ 0, an LD naming no segment, or a range NEC-2 cannot read (see the field mapping) is an error naming the card (FND-161). It used to be skipped with a warning, which solved the antenna without the load |

### LD field mapping

`LD  type  tag  seg_first  seg_last  F1  F2  F3`

| Type | F1 | F2 | F3 |
|------|----|----|-----|
| 0 | R (Ω) | L (H) | C (F) |
| 1 | R (Ω) | L (H) | C (F) |
| 2 | R (Ω/m) | L (H/m) | C (F/m) |
| 3 | R (Ω/m) | L (H/m) | C (F/m) |
| 4 | R (Ω) | X (Ω) | — |
| 5 | σ (S/m) | — | — |

The segment fields are read as NEC-2 and nec2c's `load()` read them (FND-282): `seg_first=0` applies to all segments of the tag (`seg_last` is then not read); `seg_last=0` means the same as `seg_first`; **`tag=0` makes `seg_first`/`seg_last` absolute segment numbers** — NEC's count of the deck's segments in build order, across every wire and copy — so `LD 4 0 32 32 …` loads the 32nd segment built, whatever its tag, and `LD 4 0 0 0 …` loads every segment. Until FND-282 fnec read `tag=0` as "every tag" with the range applied per tag, which loaded segment 11 of both wires on a two-dipole deck where nec2c loads one. Refused by name: `tag=0, seg_first=0, seg_last≠0` (NEC-2 has no segment 0; nec2c reads past its arrays there), `seg_first > seg_last` (nec2c's DATA FAULT), and a negative type (`LD -1`, NEC-2's "clear an earlier run's loads", FND-292). The same rule reads `--loads-config` ranges and the `PT` card's segment selection.

## Network cards

| Card | Support | Notes |
|------|---------|-------|
| TL | Partial | NEC-2 layout `TL I1 I2 I3 I4 F1 F2 F3 F4 F5 F6 [F7] [F8]` (see field table). Solved as a two-port network connected **across the port segments' gaps, in parallel** (NEC-2's model), not stamped into the matrix: Y11 = Y22 = coth(γℓ)/Z0, Y12 = −csch(γℓ)/Z0 with γℓ = αℓ + j·kℓ/vf; the F3–F6 shunt admittances add to Y11/Y22; negative Z0 = crossed line. Lossy via the F8 extension (total matched-line loss dB). Validated vs nec2c: `TL 1 26 2 26 50.0 0.1` across two λ/2 dipoles 1 m apart → fnec 84.05+j28.65, nec2c 84.826+j31.131. fnec's retired layout (`… NSEG TYPE Z0 LEN [VF]`) is **refused** at parse time with the NEC-2 rewrite in the message (FND-111, FND-123) |
| NT | Partial | Two-port network given directly as Y11 Y12 Y22 (`NT I1 I2 I3 I4 Y11r Y11i Y12r Y12i Y22r Y22i`), solved across the port gaps in parallel, exactly like TL (FND-123). Ports are read as TL's: tag 0 makes the segment an absolute segment number (FND-282), and segment 0 is the tag's centre only with a tag. Several networks at one port add; both ports on one segment act as a one-port Y11+Y22+2·Y12. A zero-admittance NT opens the wire at its ports (KCL forces zero current), as in NEC. Validated vs nec2c: a 2 m, 50 Ω line's Y between segments 20 and 32 of a dipole → fnec 63.35−j213.68, nec2c 64.51−j212.78 |
| NE | Partial | Near electric field (PH9-CHK-004); `I1`–`I4` are whole, non-negative numbers (a negative one is refused, where nec2c prints a table with no rows, FND-337); a count of 0 in `I2`–`I4` is refused, where nec2c prints the table's header and no rows (fnec printed one point), and `I1` other than 0 or 1 is refused, which nec2c reads as spherical but NEC-2 does not define (FND-373): the exact field of the solved currents, each segment with a continuous sinusoidal one (FND-558), emits a `NEAR_FIELD` section. Both **rectangular (`I1=0`) and spherical (`I1=1`)** grids are supported — spherical reinterprets the fields as `NX→R, NY→φ, NZ→θ` and maps to Cartesian, with point locations matching nec2c. Validated vs the far field at large range and vs nec2c from 5 cm of a wire; a point inside a wire gets the surface's field and a warning. **Over PEC (GN 1)** every segment's image is summed — a ground-mounted monopole equals its free-space double to round-off, a vertical dipole 30 m out is within 5 % of nec2c (FND-201). **Over a finite ground (GN 0/2)** the reflected field is not modelled and the CLI warns |
| NH | Partial | Near magnetic field (PH9-CHK-004): the magnetic field of the same currents as `NE`'s (FND-558), emits a `NEAR_H_FIELD` section. Rectangular and spherical grids supported (same convention as `NE`, and the same refusals of a zero count and of `I1` outside 0–1, FND-373). Validated by the far-field `|E|=η·|H|` relationship and by `curl E = −jωμ0·H` 2 cm from a wire. Same ground treatment as `NE` (PEC images; finite ground warned) |
| PT | Partial | Print control applied at runtime, as NEC-2 reads the card (PH9-CHK-004, FND-299): `I1 ≤ −1` suppresses the CURRENTS table; `I1 ≥ 0` with `I3 = 0` prints every segment, whatever `I1` and `I2` say (nec2c's rule); `I1 ≥ 0` with a range prints the segments `(I2, I3..I4)` select — the tag's own numbering, or absolute segment numbers when `I2` is 0 (FND-282), the same resolver as `LD`. `I1 = 1..3` are nec2c's receive-pattern print formats: fnec prints the selected segments in its own table and warns. Last PT card wins |

### TL field mapping

`TL  I1  I2  I3  I4  F1  F2  F3  F4  F5  F6  [F7]  [F8]` (NEC-2 layout)

| Field | Meaning |
|-------|---------|
| I1, I2 | Tag and segment of end 1. Tag 0 makes the segment an absolute segment number, as NEC-2 reads it (FND-282). Segment 0 with a tag is fnec shorthand for the tag's centre segment (the lower centre for even segment counts; a note is emitted); with tag 0 it names nothing and is refused |
| I3, I4 | Tag and segment of end 2 (same rules) |
| F1 | Characteristic impedance Z₀ (Ω). **Negative = crossed line** (180° reversal; negates Y12) |
| F2 | Line length (m). Zero or negative = the straight-line distance between the two segment centres (NEC-2 semantics) |
| F3, F4 | Shunt admittance at end 1, real and imaginary (S) |
| F5, F6 | Shunt admittance at end 2, real and imaginary (S) |
| F7 | fnec extension: velocity factor (default 1) |
| F8 | fnec extension: total matched-line loss in dB (default 0 = lossless) |

Missing trailing fields default to 0 as in NEC, except F7, which defaults to 1. `NSEG` and `TYPE` no longer exist.

**Retired layout.** fnec's old `TL t1 s1 t2 s2 NSEG TYPE Z0 LEN [VF]` is refused at parse time, and the error gives the NEC-2 rewrite — e.g. `TL 1 26 2 26 1 0 50.0 0.1 1.0` → `TL 1 26 2 26 50.0 0.1`; a lossy `TYPE=1` card (F3 = loss dB) → `… 0 0 0 0 1 <loss>`; a non-1 velocity factor → `… 0 0 0 0 <vf>`. Detection: ≥ 8 fields, field 5 a bare integer ≤ 16 and field 6 exactly `0` or `1`. A genuine NEC-2 card that happens to match is refused too; the message says to write Z₀ with a decimal point (e.g. `50.0`).

### TL / NT refusals

These are **errors, not warnings** (previously an unusable card was warned about and skipped, which solved a different antenna):

- any unusable TL/NT card: missing segment, fewer than 10 NT fields, non-numeric field, Z₀ = 0, velocity factor ≤ 0, loss < 0, electrical length a multiple of λ/2;
- a network with a non-Hallén solver (pulse / continuity / sinusoidal): "supported on --solver hallen only" (MPIE already rejected TL/NT);
- a network with a plane-wave or current-source drive: voltage (delta-gap) sources only.

The GPU-resident path declines any deck with TL/NT; such decks solve on the CPU.

## Output / post-processing cards

| Card | Support | Notes |
|------|---------|-------|
| RP | Partial | Far-field radiation pattern (`RP 0`); all RP grid points computed and included in the `RADIATION_PATTERN` report section. Gains are directivity × radiation efficiency over every ground, so lossy loads cost gain in free space and over PEC as in nec2c (FND-200). Read by position (FND-284), field table below; the other modes are refused (FND-285) |

### RP field mapping

`RP I1 I2 I3 I4 F1 F2 F3 F4 F5 F6`, read by position, a missing field zero: `RP 0 4 1 1000 0 0 30` is θ 0/30/60/90 at φ = 0, as nec2c reads it (fnec before 0.26 read seven fields as a card without XNDA, θ₀ = 1000). Pinned in `apps/nec-cli/tests/rp_cards_nec2c.rs` (nec2c 1.3.1).

| Field | NEC-2 meaning | fnec |
|-------|---------------|------|
| I1 | mode | `0` the far-field pattern. `1` (fields near the ground at RHO = F5, nec2c's `gfld`) is **refused**, as are `2`–`6` (patterns over a linear or circular cliff or a radial-wire screen) and any other value |
| I2, I3 | N_θ, N_φ | the grid; 0 reads as 1, as in nec2c |
| I4 | XNDA | an integer: a real here (`RP 0 37 73 0.0 0.0 5.0 5.0`, fnec's retired 7-field form, which nec2c refuses) is **refused** with its rewrite. Digits as nec2c splits them (FND-298): **X** (thousands) picks nec2c's column labels (1: vertical/horizontal) — the NEC-2D output (`--output-format nec2d`) honours it, fnec's own table has one layout; every 4nec2 deck writes `1000`, which fnec before 0.26 read as "normalize"; **N** (hundreds) ≠ 0 → `NORMALIZED_PATTERN` of the total gain (a component 1–4 warns that fnec normalizes the total); **D** (tens) ≠ 0 → this card's rows report **directive gain** (power gain without the radiation efficiency, nec2c's "DIRECTIVE GAINS"; a 50 Ω-loaded dipole −5.48/0.38/2.16 dB at θ 30/60/90 against power gains −7.61/−1.75/0.03, as nec2c); **A** (units) ≠ 0 → `AVERAGE_POWER_GAIN` line (solid-angle-weighted mean gain = radiation efficiency over the full sphere, matches nec2c to <1%; a loaded free-space dipole 0.454 vs 0.458; PH9-CHK-004) |
| F1–F4 | θ₀, φ₀, Δθ, Δφ (degrees) | the grid |
| F5 | RFLD, the range of the printed field | ignored with a warning when nonzero; the gains do not depend on it |
| F6 | GNOR, a normalization gain | ignored with a warning when nonzero under a normalization; fnec normalizes to the pattern's peak |

### Fields fnec reads and does not use

Every field position of every card fnec parses has a disposition in one table, `nec_model::card::FIELD_DISPOSITION`: consumed (it reaches the solve), refused, or ignored. This is the human copy of its ignored entries — a field NEC-2 defines that fnec reads and does not use, in the case named — checked line by line against the table by `crates/nec_parser/tests/card_matrix.rs`; a program card's field position NEC-2's card format leaves blank is not listed. A geometry card's nine fields are all read, as nec2c reads them (I1, I2 whole numbers, F1–F7 numbers, the tenth on unread), so its blank positions are listed: a fraction in I1/I2 or text anywhere in the nine refuses the deck by card, field and line, as nec2c stops on it, and a card takes no trailing text (FND-370). A consumed field is held to reach the report by `apps/nec-cli/tests/card_field_reach.rs`. "With a warning" means the parse warns, quoting the reason.

| Card | Case | Fields | fnec | Why |
|------|------|--------|------|-----|
| GC | after a GW of radius 0 | I1, I2, F4, F5, F6, F7 | ignored | NEC-2 leaves it blank; read and dropped, as nec2c drops it |
| GE | any | I2 | ignored, with a warning | GE I2 is not a NEC-2 field; nec2c 1.3.1 crashes on a non-zero value |
| GE | any | F1, F2, F3, F4, F5, F6, F7 | ignored | NEC-2 leaves it blank; read and dropped, as nec2c drops it |
| GR | any | F2, F3, F4, F5, F6, F7 | ignored | NEC-2 leaves it blank; read and dropped, as nec2c drops it |
| GS | any | I1, I2, F2, F3, F4, F5, F6, F7 | ignored | NEC-2 leaves it blank; read and dropped, as nec2c drops it |
| GX | any | F1, F2, F3, F4, F5, F6, F7 | ignored | NEC-2 leaves it blank; read and dropped, as nec2c drops it |
| GA | any | F5, F6, F7 | ignored | NEC-2 leaves it blank; read and dropped, as nec2c drops it |
| GN | I1 = 0, I2 = 0 | I3, I4 | ignored, with a warning | NEC-2 never reads GN I3/I4 |
| GN | I1 = 0, I2 = 0 | F3, F4, F5, F6 | ignored, with a warning | GN F3–F6 (a second medium or a cliff, NEC-2's GD parameters) only enter RP modes 2, 3, 5 and 6, which fnec refuses |
| GN | I1 = 2, I2 = 0 | I3, I4 | ignored, with a warning | NEC-2 never reads GN I3/I4 |
| GN | I1 = 2, I2 = 0 | F3, F4, F5, F6 | ignored, with a warning | GN F3–F6 (a second medium or a cliff, NEC-2's GD parameters) only enter RP modes 2, 3, 5 and 6, which fnec refuses |
| GN | I1 = 0, F1 = F2 = 0 | I3, I4 | ignored, with a warning | NEC-2 never reads GN I3/I4 |
| GN | I1 = 0, F1 = F2 = 0 | F3, F4, F5, F6 | ignored, with a warning | GN F3–F6 (a second medium or a cliff, NEC-2's GD parameters) only enter RP modes 2, 3, 5 and 6, which fnec refuses |
| GN | I1 = 2, F1 = F2 = 0 | I3, I4 | ignored, with a warning | NEC-2 never reads GN I3/I4 |
| GN | I1 = 2, F1 = F2 = 0 | F3, F4, F5, F6 | ignored, with a warning | GN F3–F6 (a second medium or a cliff, NEC-2's GD parameters) only enter RP modes 2, 3, 5 and 6, which fnec refuses |
| GN | I1 = 1 | I2, I3, I4, F1, F2, F3, F4, F5, F6 | ignored, with a warning | I2–F6 are ignored, as nec2c ignores them |
| GN | I1 = 1, I2 ≠ 0 | I2, I3, I4, F1, F2, F3, F4, F5, F6 | ignored, with a warning | I2–F6 are ignored, as nec2c ignores them |
| GN | I1 = -1 | I2, I3, I4, F1, F2, F3, F4, F5, F6 | ignored, with a warning | I2–F6 are ignored, as nec2c ignores them |
| EX | I1 = 0 (voltage source) | I4 | ignored | I4's units digit asks for the input-impedance table (INPUT_IMPEDANCE), which nec2c prints only for a sweep of two or more frequencies (main.c: nfrq == 1, no table); this deck solves one |
| EX | I1 = 0 (voltage source) | I4 | ignored | I4's tens digit, NEC-2's admittance-matrix asymmetry print, which nec2c 1.3.1 ignores too |
| EX | I1 = 0 (voltage source) | F3 | ignored | a voltage source's F3 is nec2c's impedance-normalization constant, read only for I4's print request |
| EX | I1 = 0 (voltage source) | F4, F5, F6 | ignored | NEC-2 leaves F4–F6 blank for a voltage source |
| EX | I1 = 0, I4 = 1, two frequencies (input-impedance print) | I4 | ignored | I4's tens digit, NEC-2's admittance-matrix asymmetry print, which nec2c 1.3.1 ignores too |
| EX | I1 = 0, I4 = 1, two frequencies (input-impedance print) | F4, F5, F6 | ignored | NEC-2 leaves F4–F6 blank for a voltage source |
| EX | I1 = 1 (linear plane wave) | I4 | ignored | I4's tens digit, NEC-2's admittance-matrix asymmetry print, which nec2c 1.3.1 ignores too |
| EX | I1 = 1 (linear plane wave) | I4 | ignored | I4's units digit is read for a voltage source only |
| EX | I1 = 1 (linear plane wave) | F6 | ignored | the axial ratio; NEC-2 reads it for the elliptic types 2 and 3 only |
| EX | I1 = 2 (elliptic plane wave) | I4 | ignored | I4's tens digit, NEC-2's admittance-matrix asymmetry print, which nec2c 1.3.1 ignores too |
| EX | I1 = 2 (elliptic plane wave) | I4 | ignored | I4's units digit is read for a voltage source only |
| RP | I1 = 0, XNDA's N = 0 | I4 | ignored | XNDA's X digit picks nec2c's column labels; fnec's table has one layout, and the NEC-2D output honours it |
| RP | I1 = 0, XNDA's N = 0 | F5 | ignored, with a warning | asks nec2c to print the field at that range |
| RP | I1 = 0, XNDA's N = 0 | F6 | ignored | GNOR is read only under XNDA's N digit, as nec2c reads it |
| RP | I1 = 0, XNDA's N ≠ 0 | I4 | ignored, with a warning | asks nec2c to normalize one gain component |
| RP | I1 = 0, XNDA's N ≠ 0 | F5 | ignored, with a warning | asks nec2c to print the field at that range |
| RP | I1 = 0, XNDA's N ≠ 0 | F6 | ignored, with a warning | asks nec2c to normalize to that gain |
| LD | I1 = 4 | F3 | ignored | NEC-2 reads no F3 for a series impedance |
| LD | I1 = 5 | F2, F3 | ignored | NEC-2 reads only F1, the conductivity, for a wire conductivity |
| LD | I1 = 4, I3 = 0 (the whole tag) | I4 | ignored | with I3 = 0 the whole tag is loaded and I4 is not read, as nec2c reads it |
| LD | I1 = 4, I3 = 0 (the whole tag) | F3 | ignored | NEC-2 reads no F3 for a series impedance |
| PT | I3 ≠ 0 | I1 | ignored, with a warning | selects one of NEC-2's receive-pattern print formats |
| PT | I3 = 0 | I2, I4 | ignored | with I3 = 0 every segment is printed, whatever I2 and I4 say |

## Cards fnec does not model

Every NEC card fnec does not parse is listed here, with what it does (FND-236).
**Ignored** cards cannot change the solved problem: each is skipped with one
warning saying why. An ignored card, and `EN`, are still **read** field by field as
every program card is (I1–I4 whole numbers, F1–F6 numbers; the eleventh field on is
unread), and a field that is not a number, or a fraction in an integer field, refuses
the deck by card, field and line (FND-345): nec2c stops on a fraction in any card's
integer field, and a card takes no trailing text, so a comment after it is refused. **Refused** cards would — skipping one solves a different
antenna (before `GS` was modelled, the feet-unit dipole of `gs_card_nec2c.rs`
with its `GS 0 0 .3048` skipped was a wire 3.28× too long: 227.14 + j451.81 Ω in
nec2c, where nec2c scaling it gives 79.042 + j45.909) — so the deck is refused with an error naming the card. A mnemonic
in neither list is refused as unknown, as nec2c refuses it. Which lines are
comments is in [Line conventions](#line-conventions). This table and `nec_parser::OTHER_CARDS` are checked against
each other (`crates/nec_parser/tests/card_matrix.rs`).

| Card | Treatment | What it is, and why |
|------|-----------|---------------------|
| XQ | Ignored | fnec always executes the deck, once, at its last `FR` card (an earlier `FR` is reported as replaced, FND-057); a pattern `XQ` asks for (I1 ≠ 0) is not produced — use an `RP` card |
| EK | Ignored | NEC's extended thin-wire kernel; fnec's kernel does not change, and NEC's thin-wire limit with `EK` (segment/radius > 2) is not fnec's |
| KH | Ignored | NEC's interaction-approximation range; fnec computes every interaction exactly |
| CP | Ignored | NEC's maximum-coupling calculation; its output is not produced |
| PQ | Ignored | Charge-density print control; fnec prints no charge densities |
| PL | Ignored | xnec2c's plot-file output; no plot file is written |
| WG | Ignored | Writes a Numerical Green's Function file; none is written |
| GF | Refused | A structure read from a Numerical Green's Function file |
| GD | Ignored | Additional ground parameters (a second medium or a cliff), which only enter nec2c's `RP` modes 2, 3, 5 and 6, which fnec refuses; the pattern is computed over the first medium, as nec2c's `RP 0` computes it (D3; it was refused until 0.26) |
| SP | Refused | A surface patch |
| SM | Refused | A set of surface patches |
| SC | Refused | A surface-patch continuation |
| NX | Refused | A further structure in the same file |
| SY | Refused | Symbol definitions — write the deck with `$NAME` templates and pass the values with `--vars` |

---

*See also*: [CLI guide](cli-guide.md) · [Design](design.md) · [Roadmap](roadmap.md)
