---
project: fnec-rust
doc: docs/cli-guide.md
status: living
last_updated: 2027-01-01
---

# CLI Guide — fnec (v0.30.0)

`fnec` is the command-line frontend for fnec-rust.  It reads a NEC deck file,
runs the configured solver, and prints a versioned text report to stdout
(feedpoints, currents, and RP-driven radiation pattern when requested).
Diagnostics are written to stderr.

## Synopsis

```
fnec [--solver <hallen|pulse|continuity|sinusoidal|mpie>] [--hallen-basis <pulse|linear>] [--ground-solver <rcm|sommerfeld>] [--pulse-rhs <raw|nec2>] [--exec <cpu|hybrid|gpu>] [--sin-fallback-rel-max <value>] [--hallen-residual-caveat <value>] [--experimental-solver] [--bench] [--bench-format <human|csv|json>] [--output-format <text|json|nec2d>] [--sweep-config <file.toml>] [--vars <vars.toml|vars.json>] [--loads-config <file.toml>] [--hosts <hosts.toml>] <deck.nec>
fnec sweep --resonance <file.nec.toml>
fnec converge [--factors 1,3,9] [--ends keep|centre] [--tol-pct 1] [--tol-ohm 0.5] [--solver <hallen|sinusoidal|mpie>] [--hallen-basis <pulse|linear>] [--ground-solver <rcm|sommerfeld>] [--exec <cpu|hybrid|gpu>] [--vars <file>] [--output-format <text|json>] <deck.nec>
fnec taper --sections "<dia>,<len> ..."
fnec match (--z <R>[+-]j<X> --freq <MHz> | <deck.nec> [solve options]) [--target <R>[+-]j<X>] [--output-format <text|json>]
fnec project convert <in.toml|in.md> [out.md|out.toml]
fnec worker --stdio
```

Exit codes: **0** success, **1** I/O or solver error, **2** usage error. An
argument that is not valid Unicode (a file name with a byte that is not UTF-8)
is a usage error naming it; rename the file.

4nec2 kernel mode (PAR-011):

- `fnec nec2d-kernel` is 4nec2's external-kernel contract. It reads two lines on stdin, the input deck's path and then the output file's, as 4nec2 feeds its kernel with `nec2dxs*.exe < nec2d.tmp`. It writes the NEC-2D report (see *NEC-2D output*) to the output file, with CRLF line ends and fnec's warnings as text lines before `RUN TIME`, where 4nec2 shows them on F8. Paths are taken relative to the working directory, and `\` is read as a separator off Windows.
- A deck fnec refuses or cannot read becomes the failure 4nec2's kernel writes: its reason in the output file and no `RUN TIME` line. 4nec2 then reports a NEC error and shows the text. The exit status is 0 whenever the output file was written, as the kernel's is, and 1 when stdin names no output file. At a terminal it prints its usage and exits 2.
- Under one of 4nec2's kernel names (`nec2dxs500`, `nec2dxs1K5`, `nec2dxs3k0`, `nec2dxs5k0`, `nec2dxs8k0`, `nec2dxs11k`, case-insensitive, or a name containing `4nec2`) and with no arguments, fnec is this kernel. With a deck argument the same name is plain fnec. The earlier filename-steered `--exec hybrid` default and its warnings are retired.
- The kernel solves on the CPU (`--exec cpu`) for now.
- The kernel runs fnec on the deck as `--exec cpu --output-format nec2d --deck-bytes`. `--deck-bytes` is the kernel's own argument, not for general use, and is not in the usage line: the deck is read as bytes rather than UTF-8, each byte above 0x7F is carried through the solve, and the NEC-2D report prints it back as the same byte, so a comment reaches 4nec2 in its own code page (FND-489). It needs `--output-format nec2d` and is refused with `--vars` (exit 2). Only stdout is mapped back: a message on stderr that quotes such a byte shows it as a private-use character (U+EF80..U+EFFF), which the kernel turns into `\xNN` before writing it to the output file. Every other way of running fnec reads a deck as UTF-8 and refuses a deck that is not.
- In the native profile (normal `fnec` binary name), when `--exec` is omitted, startup now runs a quick execution probe and auto-selects the best available execution mode for the current workload shape.

## Options

| Option | Values | Default | Description |
|--------|--------|---------|-------------|
| `--solver` | `hallen` \| `pulse` \| `continuity` \| `sinusoidal` \| `mpie` | `hallen` | MoM solver to use (see below) |
| `--hallen-basis` | `linear` \| `pulse` | `linear` | The current basis of the Hallén solve (FND-504). `linear` is the default since FND-504's last step (#827); **`pulse` is the basis every release up to v0.26.0 solved in, and naming it gives those releases' method** and the only one the graphics card solves (see `--exec`). The basis never changes silently: a deck `linear` cannot solve is refused, not solved in `pulse`. `linear` solves **one or more separate conductors, straight or bent, in free space, standing on perfect ground (`GN 1`), or over perfect or finite ground without touching it** — an array, a wire beside a bent one, a pair of verticals; each conductor is one wire, or several `GW` cards that join end to end into one, written in any order and either direction — fed by voltage sources (`EX 0`/`EX 5`) or a current source (`EX 4`), or receiving an incident plane wave (`EX 1`/`2`/`3`, a sweep of directions included), with any loads (`LD`, `--loads-config`) and with `TL`/`NT` networks between any two segments, on one wire or on two (with voltage sources only, as in `pulse`). Loads, `EX 4` and networks on a bent or a grounded wire or on one of several, two or more grounded wires, and a bent wire beside another are covered by identity tests, not by a nec2c-referenced gate family. **It also solves junctions of three or more wires, closed loops, and wires that change radius** (`route=graph`) in every arrangement above: in free space, over any ground, standing on perfect ground, and receiving. Over or on a ground and under a wave these rest on identity tests (the antenna against itself and its image written out, against the separate-conductor route, and by symmetry), not on a nec2c-referenced gate family. On five practice antennas with three or four arms at one point it is 0.36 to 1.21 Ω from nec2c's converged value at two meshes each, `pulse` 1.5 to 6.5 Ω. Two of them 1.5 m over a perfect ground read 0.42 to 0.92 Ω from nec2c's converged value there, `pulse` 1.8 to 6.3; over a finite ground 0.42 to 0.95 Ω from nec2c's with its reflection-coefficient ground (`GN 0`), `pulse` 1.8 to 6.4, but 2.1 to 2.9 Ω from nec2c's Sommerfeld ground (`GN 2`), where the ground model decides and `pulse` is the nearer on the finer mesh (1.5 and 1.9). Closed loops rest on exact self-checks and convergence, because no trusted reference value exists for them; where wires of different radius meet, a junction of unequal wires included, the results are not checked against a reference at all. `linear` prints a warning on both, over and on the ground too, and on a loop that only the ground closes (two legs standing on it and a bar across them); `pulse` prints the one on radius. It also warns when the system it solved is nearly singular (`the linear system is nearly singular`), on every route: it happens when a closed loop is far smaller than a wavelength (5 m square at 10 Hz). The numbers look plausible there and may be unreliable; it can also be printed where they are still good. A large load does not cause it, nor do segments shorter than the wire's radius since FND-524 (the fed one must be 2 radii long). Conductors are separate when their ends do not meet: a wire end that touches the inside of another wire's segment, and wires that pass within a few radii of each other at an angle, solve as separate conductors. `linear` resolves such a crossing and says nothing; `pulse` can be off by tens of percent or more where the gap is under 0.05 of a segment, and warns (FND-532). A grounded wire is solved with its image as one free-space wire, so a sloped one is a bent one, and its `diag:` line prints `rel_res=n/a`, as under `pulse`. The two bases differ most on a coarse mesh and close on each other as it is refined: on a 21-segment λ/2 dipole at 14 MHz `linear` reads 79.27 + j45.53 Ω where `pulse` reads 78.75 + j42.33. On thick wire in short segments `linear` is the one to use: its kernel is averaged round the wire's surface (FND-524), and a half-wave dipole of 6 mm wire is 0.5 to 0.1 % from an exact tube's conductance at 10 to 2 radii a segment, where `pulse` and `--solver mpie` have no limit in the mesh (FND-530). In 21 segments a dipole of 0.4 to 0.72 wavelengths is within 0.25 % of an exact tube, one a full wave long within 0.6 %: at a free end the current follows an open tube's (FND-529). The distances from nec2c on practice antennas given in this entry were measured before that change. Every other deck is refused with `error: the linear Hallén basis is not implemented for this deck's route (<route>) yet …` and `--hallen-basis pulse`, naming the route: `unsupported-topology`, or `one-segment-section` (a straight run of one segment under 3 µm, which is too short to be split; see "Straight runs one segment long" under `hallen`). A `GC` radius taper solves, as the wires of one radius each that it stands for. Over a finite ground it uses the same model as `pulse`, the scalar reflection coefficient (not nec2c's `GN 2`), with the same warnings about low height, and `--ground-solver sommerfeld` puts the surface wave into its solve (FND-526). On practice antennas over ground (level, sloped, a bent V, and one with the Sommerfeld correction) it is 0.55 to 1.13 Ω from nec2c's converged value at two meshes each, `pulse` 2.2 to 4.9 Ω. Two receiving practice antennas in free space, a straight λ/2 wire and an inverted V, read a current 0.6 to 1.8 % of its size from nec2c's converged value, `pulse` 2.8 to 10 %; several wires, loads, elliptic waves and a ground under a wave are covered by identity tests, not by a nec2c-referenced family. FND-505's short-tip caveat and FND-278's joined-gaps caveat are pulse-basis caveats and are not printed under `linear`; so is the warning about parallel wires, or a wire and its image in perfect ground, under 0.1 of a segment apart. The one about wires under 3 times the sum of their radii apart, where opposite currents crowd to the facing sides, is printed under both and by `--solver mpie` (FND-274). Applies to `--solver hallen` only: with any other solver it is a usage error (exit 2). `--solver sinusoidal` goes on solving on the pulse matrix. Not the same thing as `--solver pulse`, the Pocklington pulse solver, which has no Hallén basis (`current_basis=n/a`). The basis a run answered in is printed: `current_basis=` on the `diag:` line, `HALLEN_BASIS` in the text report, `hallen_basis` in JSON |
| `--ground-solver` | `rcm` \| `sommerfeld` | `sommerfeld` in the `linear` basis, else `rcm` | How a real ground (`GN 0` or `GN 2`) is solved. `sommerfeld` has the ground's surface wave in the solve: impedance, currents, input power and gain include it, for any wires clear of the ground (FND-526). It is the default since the release after v0.27.1. `rcm` uses one reflection coefficient on the image and is what every release up to v0.27.1 did unasked; below about 0.1 λ it is far off. A wire with a segment longer than five times its height is solved as `rcm`, with a warning that names the segments it needs. With `--hosts` the workers solve the same way. With `--hallen-basis pulse` and `--solver sinusoidal`, naming `sommerfeld` only corrects the feedpoint impedance of one straight wire. The report's `GROUND_SOLVER` line says what was done: see [below](#sommerfeld-surface-wave-ground) |
| `--pulse-rhs` | `raw` \| `nec2` | `nec2` | RHS scaling for pulse/continuity modes |
| `--experimental-solver` | flag | off | Required to run `--solver pulse` or `continuity`, which are unvalidated (FND-080). Without it those modes are refused; with it every result carries a `CAVEAT` line (text) or `caveat` field (JSON) |
| `--exec` | `cpu` \| `hybrid` \| `gpu` | `auto` (`cpu`; with `--hallen-basis pulse`, `gpu` for a supported deck past this host's calibrated crossover — `fnec calibrate`; see the Execution modes notes) | Execution backend preference. **The device solves `--hallen-basis pulse` only** (FND-504): `gpu` or `hybrid` without it solves on the CPU in the default basis `linear`, prints one line that says so and names the flag, and exits as any declined device run does; a radiation pattern may still run on the device under `gpu`. `cpu` solves the FR points of a sweep in parallel (rayon; `RAYON_NUM_THREADS` bounds it) with deterministic ordered output, and from 128 segments fills, forms the normal matrix and factorises each point across the same threads (FND-404): the digits are the one-thread route's, bit for bit. `hybrid` does that and runs a GPU lane beside the CPU pool, both taking points from one counter, for a deck the GPU solves when a hardware GPU is present (otherwise it says why and runs on the CPU only). `gpu` runs real wgpu kernels for the RP far-field and takes the **GPU-resident dense solve** on a free-space deck with no `LD`/`TL`/`NT` stamps and ≥ **16** segments; for such a point of ≥ 128 segments the host's Z-matrix is filled on the device too (a point the resident solve declines is filled in f64 on the CPU, FND-293; `fill_exec` in the `diag:` line says which), which warns, once, when the deck is below this host's calibrated crossover, where the device loses to the CPU (FND-185) — a sweep's crossover for a sweep, the single point's for one point, as the pick judges it (FND-402); nothing is said on an uncalibrated host, or from a calibration the pick would not use (another GPU, driver or CPU, or a sweep measured on another thread count). |
| `--sin-fallback-rel-max` | positive float | `1e-2` | Sinusoidal-only relative residual threshold for guarded fallback to Hallen. CLI flag takes precedence over `FNEC_SIN_FALLBACK_REL_MAX` env var |
| `--hallen-residual-caveat` | positive float | `1e-5` | The relative residual above which an f64 Hallén solve prints the FND-302 caveat (see `rel_res` under Diagnostics). CLI flag takes precedence over the `FNEC_HALLEN_REL_RESIDUAL_CAVEAT` env var, which `fnec converge`, `sweep --resonance`, `fnec worker` (so a `--hosts` run's workers), the GUI and `fnec_py` read too; an invalid value is refused (exit 2). No corpus deck reaches the default — the override exists to show the caveat firing, and to tighten it |
| `--allow-noncollinear-hallen` | flag | off | Compatibility placeholder; accepted but silently ignored. Has no effect on solver behaviour (Phase 1). |
| `--ex3-i4-mode` | `legacy` \| `divide-by-i4` | — | **Obsolete no-op.** Accepted for backward compatibility and silently ignored; `EX` type 3 now solves as a left-hand elliptic incident plane wave regardless (PH8-CHK-002). Neither value changes any result |
| `--bench` | flag | off | Enable benchmark instrumentation plumbing (also used by the GPU benchmark timing gates) |
| `--bench-format` | `human` \| `csv` \| `json` | `human` | Emit machine-readable benchmark records to stderr as `bench_csv:` or `bench_json:` lines while keeping the normal human-readable report on stdout |
| `--output-format` | `text` \| `json` \| `nec2d` | `text` | Report format on stdout. `json` writes one JSON record per solved frequency point instead of the text report. `nec2d` writes NEC-2D's own report layout, which 4nec2 reads (see *NEC-2D output* below). Diagnostics stay on stderr either way. Schema: `docs/json-output-schema.md` |
| `--sweep-config` | `<file.toml>` | — | Load a TOML frequency-sweep spec (range or explicit list). Replaces the `FR` card's frequency list for a batch solve — and **supplies** one when the deck has no `FR` card at all, which is the only way to solve such a deck (without it the run is refused). See `examples/sweep-spec.toml`. |
| `--vars` | `<file.toml\|file.json>` | — | Load a flat key→value map and substitute `$VAR` tokens in the deck before parsing. TOML (any extension except `.json`) and JSON flat-object files are both accepted. An undefined token causes a non-zero exit with a diagnostic. |
| `--loads-config` | `<file.toml>` | — | Load fnec-specific extended loads (Laplace-domain `Z(s) = N(s)/D(s)`) from a TOML file and stamp them on the solve alongside any `LD` cards, on every solver path, `--solver mpie` included. See **Laplace-domain loads** below. |
| `--hosts` | `<hosts.toml>` | — | Distribute the frequency points of a sweep across SSH worker nodes listed in a TOML file (`[[worker]]` entries with `hostname` / `ssh_user` / optional `binary_path`). There is no local fallback: a missing file, no `[[worker]]` entries, or no reachable worker exits **1** with a diagnostic. See `docs/worker-deployment.md` |

### Laplace-domain loads (`--loads-config`)

NEC-2 has no card for an arbitrary rational load, so fnec reads them from a TOML
file. A Laplace load is a **series** impedance `Z(s) = N(s) / D(s)` with `s = jω`,
where `numerator`/`denominator` are the polynomial coefficients in ascending
order (`a0 + a1·s + a2·s² + …`). This generalises the built-in `LD` loads and lets
you model arbitrary matching networks, traps with parasitic resistance, or
measured/curve-fitted loads.

```toml
# A series R + L load (Z = 150 + jωL, L = 2 µH) on tag 1, segment 20.
[[laplace_load]]
tag = 1            # required; 0 = all segments when seg_first = 0, else absolute segment numbers
seg_first = 20     # required; 0 = all segments of the tag (every segment with tag = 0)
# seg_last = 20    # omit or 0 = single segment
numerator   = [150.0, 2.0e-6]   # a0 + a1·s  ->  R + L·s
denominator = [1.0]
```

The file is checked as strictly as an `LD` card (FND-204, FND-207): only
`[[laplace_load]]` tables, only these five keys, `tag` and `seg_first` required
and non-negative integers, at least one load, a range that runs first to last,
and a load that names at least one segment of the geometry. Anything else is
refused by name rather than read as "all" or "none".

Equivalences (so you can cross-check against `LD`): a **series RLC**
(`R + jωL − j/(ωC)`) is `numerator = [1, R·C, L·C]`, `denominator = [0, C]`; a
flat resistor is `numerator = [R]`, `denominator = [1]`. Multiple `[[laplace_load]]`
entries are allowed. A denominator that vanishes at a swept frequency is skipped
with a warning rather than producing a non-finite matrix.

## Subcommands

### `fnec sweep --resonance <file.nec.toml>`

Runs a binary-search resonance-targeting pass over one template variable to
find the value at which the feedpoint reactance matches a target (typically 0 Ω
for series resonance).

The `.nec.toml` file is a TOML file containing two required tables:

```toml
[search]
var                   = "HALF_LEN"   # template variable to search
lo                    = 4.5          # lower bound
hi                    = 6.0          # upper bound
target_reactance_ohm  = 0.0          # target Z_im
tolerance_ohm         = 0.5          # convergence tolerance (default 0.5)
max_iter              = 50           # max bisection iterations (default 50)

[deck]
template = """
GW 1 51 0 0 -$HALF_LEN 0 0 $HALF_LEN 0.001
GE
EX 0 1 26 0 1.0 0.0
FR 0 1 0 0 14.2 0.0
EN
"""
```

The deck template must contain exactly one `FR` card (single frequency), and
the named variable must appear at least once as a `$VAR` token.

**Output** (stdout, structured text):

```
RESONANCE_SEARCH_RESULT
VAR HALF_LEN
CONVERGED_VALUE 5.121094
Z_RE 72.109321
Z_IM 0.216911
ITERATIONS 9
CONVERGED true
HALLEN_BASIS linear
```

Exit code **0** when converged or when max iterations reached (with a warning
on stderr); **1** if the root is not bracketed or a solver error occurs; **2**
for usage errors.

See `examples/resonance-search.nec.toml` for a complete worked example.

### `fnec converge [options] <deck.nec>`

The convergence-study helper (GAP-012): is the deck's mesh fine enough? It
solves the deck as written, then meshed 3× and 9× finer (every segment split in
three, then nine), and reports every feedpoint's impedance per mesh with whether
the series has **settled** — by the rule the corpus holds nec2c's own series to
(`nec_solver::convergence`, FND-255/256).

| Option | Default | Meaning |
|:-------|:--------|:--------|
| `--factors` | `1,3,9` | Mesh factors: odd integers, strictly increasing, geometric (each the previous × an odd integer ≥ 3), two or more. `1` is the deck unchanged; `1,3,9,27` is allowed. `1,3,5` is refused: the settle rule prices a geometric tail. |
| `--ends` | `keep` | A reference on a wire's first or last segment (a feed beside a junction, a base feed, a load beside a bend). `keep` holds it on the sub-segment touching the end, so the gap stays at the node; `centre` moves it to the centre sub-segment like any other reference, which is the rule `scripts/nec2c-fine-mesh.py` used for the corpus's converged references. |
| `--tol-pct`, `--tol-ohm` | `1`, `0.5` | Settled when the remaining drift is ≤ max(tol-ohm, tol-pct % × \|Z\| at the finest mesh) on R and on X. |
| `--solver`, `--hallen-basis`, `--ground-solver`, `--exec`, `--vars` | as the main command | `pulse`/`continuity` are refused here as there (FND-080). A probe solves one frequency at a time with no GPU lane, so `--exec hybrid` runs on the CPU: one `info:` line says so, and every point's `exec=` reads `cpu` (it read `hybrid`, FND-475). |
| `--output-format` | `text` | `text` or `json` ([schema](json-output-schema.md#fnec-converge-output)). |

`--sweep-config` and `--loads-config` are not taken (exit 2): the frequencies
are the deck's `FR`, and every (frequency, source) feedpoint row is its own
series.

**How the deck is refined** (`nec_solver::refine`): a segment reference `k`
becomes `S·k − (S−1)/2`, the sub-segment whose midpoint is the original's
(an end reference under `--ends keep` becomes `S·(k−1)+1` or `S·k`). `GW`,
`GA` and `GH` take `S` times the segments; a `GC` taper's step is taken to the
1/S power. A lumped `LD 0/1/4` over a range becomes one load per deck segment,
each at its point; a per-metre `LD 2/3/5` range covers the same length of wire.
A `TL`/`NT` port `0` is resolved to the tag's centre on the deck's own mesh
first. A straight run the deck writes as one segment is solved in three pieces at 1×
already (FND-504), so it is the same at 1× and at 3× and first gets finer at 9×: with
`--factors 1,3` alone, a deck that is mostly such runs looks settled when it is not.
A feed on such a wire needs `--ends centre`. `GM` copies carry the map. `PT`, `RP`, `NE`, `NH` are dropped (they do
not change the feedpoint), and the output says so; so is `EX` I4's
input-impedance print (FND-309), in a note of its own — the study reports every
mesh's impedance itself.

**Every mesh must be the same antenna** (FND-545). NEC joins ends within a thousandth of the
shorter segment, so what is joined can depend on the mesh. A factor whose mesh lets go of a
joint or ground contact the deck's mesh makes, or makes one it does not (a wire that ends
against another's segment, on a third of it), is refused with the ends and the place. Draw
ends that belong together on one point, and grounded ends at z = 0.

**Verdict, per row and axis.** With three meshes or more: the last two steps
`d1`, `d2`, their ratio `r = d2/d1`, and a tail, priced in one of two ways that
`TAIL_KIND_R` and `TAIL_KIND_X` name:

- `limit`, for `r` under 0.7: the steps shrink, and the tail is the distance to the
  limit, `d2·q/(1−q)`. `q` is `r`, but at least 1 over the factor between meshes: a
  step that nearly vanished is an error changing sign, not a series that has arrived.
- `meshes-left`, otherwise: there is no limit in sight, and the tail is the larger of the two
  steps times `MESHES_LEFT`, the refinements by that factor before the shortest segment is
  under 2 radii (rounded up, at least 1; the segment budget is not counted). It estimates how
  far the value moves over every mesh the wire still allows; it is not a bound.

`SETTLED true` when both tails are within the tolerance. On a `meshes-left` axis that means
the value is not expected to leave the tolerance however far you refine, not that it has a
limit; so `Z_EXTRAPOLATED`, the finest mesh plus the tail, is printed only when both axes
are `limit` (and neither's last step nearly vanished, `r` under 1 over the factor squared).
`CLASS` is the worse axis's: `settling`, `not-contracting`, `log-drift` (four meshes or more,
the last two ratios both in 0.7–1.3) or `diverging` (the last step over 1.3 times the one
before AND over the tolerance, so it depends on `--tol-ohm` and `--tol-pct`). Three meshes
cannot show a series that turns round after the third: it can read `settling` and move on.
Pass `--factors 1,3,9,27` where that matters. Two meshes give a step and
`SETTLED undecided`. Over a
real ground each `MESH` line ends `GSOLVER <value>` (the `diag:`
line's), and a row whose meshes differ there — the surface wave solved on one and
declined on another — is `SETTLED not-comparable`, with no tail, class or
extrapolation, and a warning: its steps measure the change of model, not of mesh
(FND-481; such a row was judged as a series before). A Hallén mesh's `MESH` line
ends ` BASIS <pulse|linear>`, the basis the probe answered in (FND-504), after
`GSOLVER` when that is present; a solver with no Hallén basis prints none, and the
JSON mesh object's `hallen_basis` is `null` for it. `SETTLED`
means the remaining drift is within the tolerance, not that a limit was reached:
a delta-gap feed's reactance drifts slowly with the mesh in every code, nec2c's
included (FND-232).

The deck's own warnings are printed once per mesh, under that mesh's prefix: a
superseded `FR` card, an `FR` card asking for more than 100 000 points (only the
first 100 000 are solved, as in the main command), a doubly fed segment (FND-390).
`fnec sweep --resonance` prints them once, on its first probe.

**Output** (stdout; each mesh's caveats, warnings and `diag:` line go to stderr
prefixed `mesh 3x: `):

```
CONVERGENCE_STUDY
SOLVER hallen
FACTORS 1,3,9
ENDS keep
TOL_OHM 0.500000 TOL_PCT 1.000000
ROW 1 FREQ_MHZ 14.200000 TAG 1 SEG 26
REF EX 1 26 -> 1x 26, 3x 77, 9x 230
MESH 1 SEGMENTS 51 Z_RE 79.703313 Z_IM 46.715892 ROUTE plain BASIS linear
MESH 3 SEGMENTS 153 Z_RE 79.721953 Z_IM 46.731940 ROUTE plain BASIS linear
MESH 9 SEGMENTS 459 Z_RE 79.724539 Z_IM 46.736070 ROUTE plain BASIS linear
STEPS_R 0.018639 0.002586
STEPS_X 0.016048 0.004130
TAIL_R 0.001293 TAIL_X 0.002065
TAIL_KIND_R limit TAIL_KIND_X limit MESHES_LEFT 3
CLASS settling
Z_EXTRAPOLATED 79.725832 46.738135
SETTLED true
ALL_SETTLED true
```

Per row, `REF` lists every mapped reference (`EX`, `LD`, `NT`, `TL`) and `NOTE`
lines carry what the user should know: dropped cards, a re-interpolated taper,
a mesh under nec2c's thin-kernel limit of 8 radii, and a reference touching a
wire end — under `--ends keep` its gap moves toward the node as the mesh
refines, so the series may have no limit (FND-277/278). `ALL_SETTLED` is
`false` if any row is not settled or not comparable, else `undecided` if any row
has two meshes, else `true`. The study exits 0 either way, as for an unsettled
row. A declined correction is said once per kind of decline, naming the meshes
(and, over several frequencies, the frequency of each) it hit.

**Refused** (exit 1, before any mesh is solved, nothing on stdout): a receiving
antenna (`EX 1/2/3`); a reference with tag 0 and a segment number (an absolute
segment number, not mapped yet — FND-282; give the wire a tag); under `keep`, a
reference into a one-segment wire (a wire as the solve sees it: two collinear cards of one radius are one wire, so a reference at their join is not an end); a factor that takes any segment under the
thin-wire kernel's 2 radii, or the structure past 10 000 segments (the message
names the largest usable factor); anything the main command refuses, on any
mesh, with its sentence and the factor.

Exit code **0** when the study completed, settled or not (a warning on stderr
when not); **1** on a refusal, an I/O error or a solver error at any mesh (the
meshes that solved are still printed); **2** for usage errors.

### `fnec taper --sections "<dia>,<len> …"`

The **Leeson step-tapered-radius correction** (D. B. Leeson, W6QHS, *Physical
Design of Yagi Antennas*, ch. 8). NEC-2-class cores — fnec included — mis-model an
element built from several tubing diameters (`--solver mpie` collapses it to the
first radius; `--solver hallen` breaks at the radius-change junctions). This
subcommand replaces a step-tapered element with the **equivalent uniform-diameter
element** (a corrected length and diameter) that has the same self-impedance near
resonance; model that uniform element in your deck instead.

Give the half-element sections from the **centre outward** as `diameter,length`
pairs in one consistent unit (the deck's units — metres):

```sh
# Book example (inches): 0.8"/0.4" dia sections, 50" each per half-element.
fnec taper --sections "0.8,50 0.4,50"
```

```
TAPER_EQUIVALENT_ELEMENT
SECTIONS 2
PHYS_HALF_LENGTH 100.000000
EQUIV_HALF_LENGTH 95.699193      # ℓ′ — half-length of the substitute cylinder
EQUIV_FULL_LENGTH 191.398386     # 2ℓ′ — full length for a GW card
EQUIV_RADIUS 0.296764            # a′ — radius for a GW card
EQUIV_DIAMETER 0.593528
KA 667.342                       # average characteristic impedance (diagnostic)
Z0 607.789
```

Build the antenna's `GW` as a **uniform** wire of full length `EQUIV_FULL_LENGTH`
and radius `EQUIV_RADIUS`. Scope: linear, essentially unloaded elements within
~±15 % of self-resonance (a no-op for uniform-diameter antennas).

### `fnec match` — L-network matching

The **matching-network helper** (GAP-012 / BL-IMPR-017). Given a feedpoint
impedance and a target, it prints every lossless L-network — one series and one
shunt element, ideal L or C, in both orders and for both roots, so up to four —
that **presents the target at the feedpoint**: `Z_in = Z_target`. The target is
50 Ω unless `--target` says otherwise, and may be complex; for a conjugate match
to a source `Z_S`, give `--target` as `Z_S*` (the conjugate).

The impedance comes from one of two places:

```sh
# Typed: R, R+jX or R-jX (no spaces), at a frequency in MHz.
fnec match --z 73+j42 --freq 14.2
fnec match --z 25 --freq 14.2 --target 50-j20

# Solved from a deck: the main command solves it (every solve option is taken —
# --solver, --vars, --sweep-config, --loads-config, …) and the first feedpoint's
# impedance at each frequency point is matched, one block per point.
fnec match corpus/monopole-pec-26seg.nec
fnec match antenna.nec --solver mpie --vars dims.toml --target 75
```

The deck route **is** the main command: the deck is solved by `fnec` itself with
the forwarded options and `--output-format json` (`--hallen-basis` among them: the
child's records name the basis they answered in, and a record in another basis than
the one asked for is an error, exit 1 — FND-504), so every refusal, caveat and
warning of a plain `fnec <deck.nec>` run appears on stderr unchanged, and a deck
the main command refuses (an unsupported `LD` type, a missing `FR`) is refused
here with the same sentence and exit code. A deck with several feedpoints is
matched at the first one the solve reports — the JSON record's top-level
impedance; every feedpoint is in its `feedpoints` array — and a `NOTE` line says
how many there are.

**Output** (stdout, structured text; `--output-format json` for the
[`fnec-match/1` document](json-output-schema.md#fnec-match-output-fnec-match1)):

```
MATCH_RESULT
FREQ_MHZ 14.200000
Z_LOAD 73.000000 42.000000
Z_TARGET 50.000000 0.000000
SOLUTIONS 2
SOLUTION 1 TOPOLOGY shunt-first SHUNT C 1.7840004332e-10 X_SHUNT -62.825627 SERIES L 5.4428187312e-7 X_SERIES 48.561499 Q 0.971 Z_IN 50.000000 0.000000
SOLUTION 2 TOPOLOGY shunt-first SHUNT L 2.7508511028e-6 X_SHUNT 245.434323 SERIES C 2.3080207225e-10 X_SERIES -48.561499 Q 0.971 Z_IN 50.000000 -0.000000
```

- `TOPOLOGY series-first`: the series element is at the load (the feedpoint) and
  the shunt element across the source side; `shunt-first`: the shunt element is
  across the load and the series element toward the source.
- `SHUNT`/`SERIES`: the element kind (`L` in henry, `C` in farad) and its value,
  then its reactance at `FREQ_MHZ` in Ω (`X_SHUNT` is the shunt element's own
  reactance, `−1/B`). `SHUNT none` or `SERIES none` is a one-element match.
- `Q`: the loaded Q of the match (`|X_t|/R_L` series-first, `|B_t|/G_L`
  shunt-first) — a high Q is a narrow match.
- `Z_IN`: the input impedance of that network terminated in `Z_LOAD`,
  **recomputed from the component values**, not copied from the target.
- `SOLUTIONS 0` with `NOTE already matched`: the load is the target within
  1e-9 relative.

The elements are ideal and lossless; a real inductor's loss and self-resonance
are not modelled. No NEC cards are written in this version — the
[automation guide](automation-guide.md#5-matching-networks) shows how to put a
solution into the deck as `LD 0` + `NT` and check it with a plain solve.

Exit code **0** with solutions or an already-matched load; **1** when no passive
network exists (a feedpoint resistance ≤ 0 Ω, named in the error), or when the
deck is refused or fails to solve (the main command's exit code); **2** for a
usage error (`--z` without `--freq`, a malformed impedance, a target with
non-positive resistance, a non-positive frequency, an unknown option).

### `fnec project convert <in.toml|in.md> [out.md|out.toml]`

Convert a project file between TOML and Markdown. The direction is taken from
each path's extension (`.md` = Markdown, anything else = TOML); with no output
path the converted document goes to stdout.

```sh
fnec project convert antenna.nec.toml antenna.md
fnec project convert antenna.md            # → stdout
```

### `fnec worker --stdio`

The remote solver behind `--hosts`. It reads newline-delimited JSON tasks on
stdin, one object per line, and writes results the same way on stdout, so it is **not** meant to be run by hand —
the controller spawns it over SSH on each worker node. It is documented here
because it is one of this project's four shipped artifacts and was previously
absent from both this guide and the binary's own usage text (FND-086); see
[worker-deployment.md](worker-deployment.md) for deploying it.

## Solver modes

### `hallen` (the default)

Augmented Hallén integral equation with 8-point Gauss-Legendre quadrature and
analytic singularity subtraction.  Produces physically accurate feedpoint
impedance for thin-wire antennas, straight, bent or joined.

The current is expanded in one of two bases (FND-504), printed as `current_basis=` on the
`diag:` line and `HALLEN_BASIS` in the report. **`linear`**, the default, is piecewise
linear; it solves separate conductors, straight or bent, junctions, closed loops and radius
steps, in free space, standing on perfect ground, or over perfect or finite ground,
its surface wave included, driven or receiving a plane wave, and refuses every
other deck, naming its route. **`pulse`** (`--hallen-basis pulse`) has one constant per
segment; it was the only basis up to v0.26.0, is what the graphics card solves, and is less
accurate at the same mesh. Nearly every Hallén impedance changed with the default: a plain
21-segment λ/2 dipole at 14.2 MHz reads 79.48 + j46.69 Ω where it read 78.96 + j43.48, and nec2c
at 65 times the mesh 79.71 + j46.74. `--solver sinusoidal` solves on the pulse matrix and
prints `pulse`; it takes no `--hallen-basis` and did not change.

A tag addresses a segment and nothing else: which segments form a wire, a loop or
a stepped element is decided by the cards that built them (one `GW`, `GA`, `GH` or
copy is one wire) and by where their ends meet, as nec2c decides it — so a loop,
a folded dipole or a stepped element written on one tag, or on tag 0, solves as it
does on distinct tags (FND-335).

Bent and junctioned geometry also solves: the augmented system enforces current
continuity at wire junctions per connected conductor path, so an inverted-V, a
top-hat-loaded vertical, or an end-to-end split solves rather than erroring.
Degree-3+ (T/Y) junctions and closed loops solve on a **section graph**
(FND-162 stages 2+3): every straight section has its own homogeneous constants,
each node is closed by a Kirchhoff current row plus equal-scalar-potential rows
(with the corner term), and a loop is a cycle of sections. A section ends at a bend
of more than 4.47e-5 rad (0.0026°), and also where a wire of many short cards has
turned by that much since the section began, so a finely divided curve is solved as
the curve it is on every Hallén route with sections (FND-515). `linear` also ends one at a
turn of 4.47e-6 rad (0.00026°) that has two segments or more on either side (FND-514). A fine
curve written as one card a segment is cut at every second joint at best, and turns below that
stay unseen: about 15 Ω per radian on a one-wave loop. Against nec2c 1.3.1
at 11/21/41 segments per wire the feedpoint error falls 3.19 → 1.68 → 0.74 % on
a stem-fed Y and 1.84 → 1.05 → 0.57 % on a 1 λ square loop
(`crates/nec_solver/tests/graph_nec2c.rs`). The graph route takes a deck
driven by voltage sources, current sources (`EX 4`) or a plane wave, with `LD` loads and, on a
voltage drive, `TL`/`NT` networks (FND-162 stage 5). One standing on perfect ground is solved as
its doubled image (a top-hat or folded monopole). Every straight section must be solved in at
least two segments (a run of one is split in three, below), and no wire may end on another
wire's interior. Over `GN 0` and `GN 2` the default basis solves with the ground's surface wave;
`pulse` uses the reflection-coefficient ground, where the low-height caveats apply. A junction or loop deck outside that scope keeps the
old per-wire fallback and is **warned about, not blocked**; the warning names
`--solver mpie` where the MPIE takes the deck. A negative feedpoint resistance
is reported as an explicit warning, since a passive antenna with one source
cannot have one (PH9-CHK-005); with several sources a port's own resistance may
be negative on a correct phased array, so the warning reads the net input power
and fires only when the sources together deliver negative power (FND-330).

**Coarse meshes.** On a straight dipole Hallén converges to nec2c's answer. In the
default basis its error on a coarse mesh is no larger than nec2c's: against nec2c at 641
segments, the 5 m, 1 mm dipole at 28 MHz is 1.3 % of |Z| off at 11 segments and 0.4 %
at 81, nec2c on the same meshes 2.5 and 0.6 %, `--hallen-basis pulse` 7.1 and 1.7 %. In
`pulse` give a wire 3–4× nec2c's segments for nec2c's reactance error (FND-315);
`fnec converge` shows where the series stands.

**The gap of a source** is four wire radii wide in the default basis, whatever the mesh, as
in `--solver mpie` (FND-588); so is that of a network port and of a lumped load (`LD` 0, 1, 4
and `--loads-config`). Up to 0.30.0 it was as wide as the segment allowed, so a finer mesh was
a different antenna: a full-wave dipole of 5 mm radius at 200 MHz fell from 593 to 326 Ω between
3 and 75 segments. It now reads 465 to 467 Ω on all of them, and a boundary-element solve of the
tube itself 465.5. `pulse` keeps its gap. To place the gap, a segment with one of these that is
over four radii long is solved in shorter pieces. The deck's segment numbers, `CURRENTS` rows and
cards mean what they did, and a deck solves four or more extra pieces for each. What is left:

- Short segments beside a long fed one, or the reverse, move the result by up to 1.5 %.
- Two such places side by side on segments under six radii long share part of their gaps:
  2 % at five radii, 5 % at three and a half.
- The transfer between two ports on coarse wires differs by direction by up to 1.2 %, and by
  0.1 % with three times the segments.
- A source on the last segment of a free end still has no limit in the mesh; move it one
  segment in.
- The far field of a long wire in segments near λ/10 can be a few hundredths of a decibel further
  off than before; finer segments remove it.
- With more than 64 loaded segments the loads are not placed this way, and the run says so.

**Steps in wire radius.** Where the radius changes along a wire, or at a corner, fnec and
nec2c can differ by tens of percent, more with a larger step or a finer mesh. The error is
nec2c's (FND-252, FND-572): its value goes on moving as the mesh is refined, and in free
space its average power gain falls below 1. On a short dipole with a step in each arm,
fnec follows the electrostatic capacitance within 1.5 % up to a step of 20:1; nec2c is
13 % off at 5:1.

**Free wire ends are refined** (FND-227): every segment at a free wire end — an end
no other segment shares, and not on the ground plane over a ground — is split into
three equal thirds for the Hallén and sinusoidal solves. The deck's segment is the
middle third: same tag and number, same midpoint, so `EX`, `LD`, `TL`, `NT` and `PT`
cards, the CURRENTS block and the FEEDPOINTS rows mean what they did. A source, load
or port on an end segment is therefore seen (it was not: ~10¹⁰ Ω, or no effect), and
every answer moves toward nec2c. A deck solves two segments more per free end. The MPIE solves the
deck's own segments.

A cut that would fall on another wire, here or in a run split as below, moves off it, so
that the two are not joined by mistake (FND-546). The middle piece keeps its number and
midpoint. A segment that other wires touch wherever it could be cut is refused.

**Straight runs one segment long are split** (FND-504): a run between two bends,
junctions, changes of radius or the ground that the deck writes as one segment is
solved in three equal pieces, the middle one keeping the deck segment's tag, number and
midpoint, as at a free end. The segments of a `GC` radius taper are such runs. Loops
and junctions with one were refused before, and a bent wire with one lost the effect of
all its bends. A run under 3 µm stays whole, because the ends of its thirds would count as
one point; it is refused or warned about as before. The MPIE solves the deck's own
segments, and `--solver sinusoidal` goes on refusing these decks.

In the `pulse` basis every such run is **warned about**, once a run of `fnec`, naming the
shortest by tag and segment:

```
warning: the straight run at tag 1 segment 1, 20 mm long, is one segment and is solved in three pieces; the pulse basis can be off by tens of ohms or more there, most on a short run that carries the source (FND-504); re-run with `--hallen-basis linear`
```

Against `linear`, on 1 mm wire at 14.2 MHz, `pulse` is 29 Ω off on an inverted V fed on a
5 mm wire and 115 Ω on one of 2.1 mm. On 1796 test decks at 10 to 21 MHz it is up to 18 Ω off
where the run is 0.1 m or more, with a median of 1.6, and hundreds of ohms on some shorter ones.
The warning has no length limit: on test decks no rule by length told the runs that
`pulse` solves well from the others. It is not printed for a run already written in two or
more segments, although a short one in three reads the same.

**Small steps in `pulse`, without a warning.** Besides the short runs above, the basis has two
more errors. It is kept for its old numbers, so they stay; `linear` has neither.

- A bend counts from about 4.5e-5 rad, and `pulse` steps there however slight the bend is: by
  0.5 % on a λ/2 dipole fed beside one, by up to 1.3 Ω on a fine arc of 100 cards (FND-512). Two
  such bends 0.26 m apart cost 0.4 Ω (FND-521).
- A run of one segment under 3 µm is solved whole. On a riser on perfect ground that is 1.5 %
  off in 2 µm pieces, and says nothing (FND-554). `linear` refuses such a run.

**A change of radius counts from 1 µm, or from 1 % on wire under 0.1 mm, in both bases.** A wire
whose radius changes by less is solved as one conductor. The impedance steps where the change
begins to count: on a λ/2 dipole in 21 segments by 0.04 % in `linear` and 0.1 % in `pulse`
on wire up to 2 mm in radius, by 0.18 % and 0.33 % on 25 mm tube. In 189 segments it is 0.05 %
or less on any wire (FND-506, FND-525).

A **feed on a free-end segment** (`EX 0/4/5` on a wire's first or last segment, the
end not joined to another wire or the ground) solves, with a warning (FND-294): a
gap there is singular in the thin-wire model, so its impedance keeps changing as the
mesh is refined — in nec2c too — and is not a property of the antenna. A 5 m wire
fed on segment 1 at 29.9 MHz reads 1852 − j1838 / 1205 − j5459 / 721 − j10980 Ω at
11 / 33 / 99 segments (nec2c 3078 − j1554 / 2793 − j8345 / 1701 − j17519). Feed a
segment in from the end, or model the feed's real geometry. A base-fed monopole on
`GN 1` is not at a free end and gets no warning (on `GN 0`/`2` the contact is
refused, FND-240).

A **`TL` or `NT` port on a free-end segment that its network drives** — an end-fed
wire through a feedline or a matching network, the feed on the network's other
port (or on a port a chain of coupling networks reaches) — is the same gap, and
warns the same way, naming the port and the feed (FND-311): nec2c's impedance at
such a port equals a direct end feed's at every mesh. A passive port, whose
network carries no feed, converges and is not caveated; nor is an `NT` with
`Y12 = 0`, which couples nothing.

A **short piece at a free wire end beside a much longer segment** puts the `pulse`
basis off (FND-505); the default stays right, and prints no caveat. The error is
up to 8 % of the admittance with a piece 10 times shorter, 16 % at 30, 40 % at 100 and
61 % at 300 (dipoles, masts and grounded Ls). The conductance reads high on a dipole
shorter than about 0.48 λ and low on a longer one. Under `--hallen-basis pulse`
such a deck warns, once per free end, naming the end and the long
segment. The rule reads the deck's own segments, walking in from the tip along
the straight conductor (across `GW` cards joined end to end, to a bend or a
junction): a segment `h` long whose near end is `d` from the tip trips it when
`h/d ≥ 7` and `ln((h/d)/3)·(d + h)/λ ≥ 0.01`, at a sweep's highest frequency
(`fnec converge` and `--hosts` judge the sweep once there; the main command judges
each point at its own). The thresholds are empirical — fitted on λ/2 dipoles at
14 MHz, 0.1–10 mm radii. Give the two comparable lengths, or solve in the default basis.

A **joint of a few degrees** puts the `pulse` basis off (FND-541); the default is right
there. Under `--hallen-basis pulse` one line names the narrowest joint where two segments
leave a point within `8° · √(longer/shorter)` of each other: always where their lengths
differ, and where they are alike when a feed, network port or load is on the segment at the
joint (under 3°, on one of the five nearest). A wire near perfect ground and its image make
such a joint too. The limit is empirical; at it the error is
mostly 5 to 10 %, up to 20 % at a ratio of 5.

A **mesh coarser than λ/20** warns on every solver and in both bases (FND-504): such
a mesh is less exact. A 1 λ wire in 5 segments reads its admittance 2 % off by default, 4 %
in the MPIE and 45 % in the `pulse` basis; a λ/2 dipole in 3 segments 1 %, 1 % and 33 %. The run warns once when any segment of the deck's own
mesh (not Hallén's refined free ends) is longer than λ/20 at the run's highest
usable frequency — the deck's `FR`, or `--sweep-config`'s list where it replaces
it — naming the longest segment and the count on its tag that brings it under:

```
warning: coarse mesh: tag 1 segment 1 is 0.056 λ long at 14.000 MHz, and 9 of the deck's 9 segments are longer than λ/20; … use at least 10 segments on tag 1
```

`fnec converge` judges each mesh it solves (`mesh 1x: warning: coarse mesh …`);
`fnec sweep --resonance` judges the first trial and, if the result's mesh differs,
the result too. λ/20 is a scope boundary (user, 2026-12-19), not a fitted
constant. The rule is per wavelength: a short conductor of few segments — 0.1 λ in
3 — is not warned, and nothing has been measured there.

The `--allow-noncollinear-hallen` flag is a no-op: it was the opt-in for the
experimental non-collinear path before that path became the default, and is now
accepted for backward compatibility and silently ignored.

Validated result — 51-segment λ/2 dipole, 14.2 MHz:

```
79.703313 + j46.715892 Ω  (nec2c: 79.35 + j46.22 Ω on this mesh, 79.71 + j46.74 at 27 times it;
                           --hallen-basis pulse: 79.331433 + j45.036800 Ω)
```

### `pulse` (EXPERIMENTAL — opt-in only)

Pulse-basis Pocklington EFIE.  **It has never produced a correct dipole
impedance**: 16+j47 Ω with `--pulse-rhs raw`, −346−j988 Ω with the default
`nec2` scaling, against nec2c's 79+j46 (FND-080). It runs only with
`--experimental-solver`, and every result then carries a `CAVEAT UNVALIDATED
SOLVER` header line (text) or a `caveat` field (JSON), so the warning travels
with the numbers and not only on stderr. Use `hallen`, `sinusoidal` or `mpie`
for results.

### `continuity` (EXPERIMENTAL — opt-in only)

Same Pocklington matrix as `pulse`, but solves via a continuity-enforcing rooftop
basis transform applied per wire chain on multi-wire decks when each wire has
at least two segments. Falls back to `pulse` when topology is infeasible for
the basis transform or when residual exceeds 1e-3. Subject to the same fundamental
divergence as `pulse`, and the same `--experimental-solver` gate.

### `sinusoidal`

Sinusoidal-basis solve path for the Hallen thin-wire system, with guarded fallback
when the residual-quality budget is exceeded.
It solves **straight wires and collinear chains** (including parallel arrays of
them), in any order of their `GW` cards and with any of them written backwards: a
chain is solved in walk order, a wire written against it turned end for end, and
reported in deck order, each segment's current in its own start→end sense (FND-233,
FND-249) — so the `GX` dipole, a half and its mirror meeting start-to-start, is the
one-wire dipole. A deck with a bend, a junction or a loop needs the conductor-path
or section-graph basis of `--solver hallen`, and `sinusoidal` refuses it by name
(FND-203) — it once answered such decks off by a factor of two to three with exit 0.
A wire one segment long inside a chain is part of the chain's conductor and solves
with it; it once fell back to the pulse basis and answered with a negative
resistance (FND-273).
If the projected sinusoidal solve exceeds the residual budget on a single
collinear chain, the CLI falls back to `hallen` and reports
`SOLVER_MODE sinusoidal->hallen(residual)`.

The residual budget does not vouch for the answer: it cannot see an error along the
direction the system sees least, and an impedance 130 % off once passed it (FND-520). A
system so nearly singular that this matters is announced: `the linear system is nearly
singular`, below a pivot ratio of 1e-10. A load of about 1e13 Ω or more does that; 1e9 Ω does not.

Residual budget precedence:

- `--sin-fallback-rel-max <value>` (if provided)
- `FNEC_SIN_FALLBACK_REL_MAX` environment variable
- built-in default `1e-2`

### `mpie` (second solver — junctions, loops, near-ground currents)

Opt-in mixed-potential EFIE whose current is a sine on each piece of wire
(PH9-CHK-007, FND-527). Unlike the Hallen hybrid — which folds the scalar potential into a
per-wire homogeneous term (`C·cos(ks) + D·sin(ks)`) and so cannot represent it — the MPIE carries the
vector and scalar potentials separately. It solves:

- **degree-3 (T/Y) junctions** — Kirchhoff's current law is satisfied by the
  junction basis itself. The default Hallén solve now handles these too, on its
  section graph (see `hallen` above); the MPIE is an independent alternative.
- **closed loops** — a cyclic chain with no endpoint condition (likewise also
  solved by the Hallén section graph).
- **near-ground currents (Sommerfeld)** — with `GN`/finite ground, the reflected
  field enters the matrix, so the surface wave is in the current solution itself,
  for **any wire above ground**, straight or bent, however close to it: the exact
  image over `GN 1`, and over a finite ground that image scaled by the ground's
  quasi-static factor plus a tabulated remainder (FND-238, FND-239). Segments
  longer than their height are fine. Only a wire that reaches or crosses the
  `z = 0` plane is rejected.

On the 51-segment λ/2 dipole the MPIE gives 79.65 + j46.44 Ω, against
Hallén's 79.70 + j46.72 Ω and nec2c's 79.35 + j46.22 Ω. It reads 8.16 + j57.35 Ω on the 5-element Yagi (Hallén 8.13 + j57.92, nec2c 8.17 + j56.54) and
66.98 − j62.55 Ω on a Y-junction (nec2c 67.22 − j63.03).

**Coarse meshes** (FND-527). Up to 0.28.0 the MPIE's current was a straight line between two
nodes, and a source sat on the ends of its segment. Error in admittance against the
converged value, before and now:

| antenna, segments | up to 0.28.0 | now | default solver |
|---|---|---|---|
| λ/2 dipole, 5 | 24 % | 1.1 % | 0.7 % |
| 1 λ wire, 7 | 208 % | 3.7 % | 2.4 % |
| inverted V, 3 a leg | 38 % | 3.0 % | 1.0 % |
| two-element Yagi, 5 an element | 49 % | 2.0 % | 0.9 % |
| λ/2 dipole with a 500 Ω coil, 9 | 56 % | 2.0 % | 0.1 % |
| ground plane, 4 radials 5 cm over soil, 5 a wire | 8.4 % | 1.1 % | 28 % |

- Thick wire still drifts as the mesh is refined (FND-530): a λ/2 dipole 214 radii long by
  about 2 % in impedance, and a 5 m dipole of 6 mm radius by about 1 % in conductance down to 2
  radii a segment. Near a full wave the resistance moves more: a 1 λ wire of 1 cm radius at
  14 MHz loses 6 % of it from 21 to 701 segments, more than half of that on the coarse mesh at
  21. The gap at the source narrows once a segment is shorter than four radii. The default
  solver's does not, and it moves by 0.4 %.
- **A segment longer than about 0.45 λ is refused**, by tag and number: one sine cannot
  describe its current.
- **An `LD` 0, 1 or 4 or a Laplace load on a segment under 2 wire radii long is refused**, as a
  feed there is: about half of a load's effect is lost at half a radius on thick wire, all of it
  at a quarter.

The MPIE's feed is NEC's: an `EX` gap at the middle of the driven segment (FND-224). It is
four wire radii wide, or as wide as the segment where that is shorter, and the current
reported there is the mean across it. **A feed on a segment at a free wire end is refused** —
there is no basis to drive, and the answer stayed 20–37 % from nec2c (FND-228);
feed one segment in.

`LD` loads and `--loads-config` are solved: a load at a point (`LD` 0, 1, 4) sits where a
source would, and a load per metre (`LD` 2, 3, 5) is spread along its segment. So a lossy
fed segment does not add exactly its own impedance to the feedpoint, here or by default (2 % less
on a half-wave dipole in 11 segments, 0.3 % in 101), as a load at a point there does.
A heavy load per metre on thick wire needs a finer mesh than the bare wire: with j4000 Ω/m on a 1 λ
dipole of 5 mm radius at 200 MHz the reactance reads 58, 51 and 47.5 Ω by default on 45, 75 and 141
segments, where a solve of the tube itself has 45.3, and nothing of use on 15 (FND-590). The solver takes voltage sources (`EX` 0, 5) only; `TL`
transmission lines, `NT` networks, incident plane waves, and current sources are
rejected on this path.

**Comparing the MPIE with Hallén off resonance** (FND-482). The two feed models differ by a
small shunt susceptance at the feed (9, 3 and −4 µS on a 1 λ wire of 1 mm at 29.9 MHz in 21,
111 and 1001 segments), while the conductances agree to 0.3 % or better. The impedance
difference is negligible near a series resonance and 3, 0.8 and 1.3 % on that wire, where
abs(Z) is about 3 kΩ. nec2c's susceptance there is 131 and 37 µS from the default's at 21 and 111.
Neither is shown to be nearer the truth. Compare the solvers by their conductance, and refine the mesh before reading reactance
at an antiresonance.

## `--pulse-rhs` values

Applies to `pulse`, `continuity`, and `sinusoidal` modes.

| Value | Behaviour |
|-------|-----------|
| `nec2` | Scale RHS by `−1/(λ)` — NEC2 sign/wavelength convention |
| `raw` | Use the excitation vector as-is (diagnostic use only) |

## Output format

`fnec --version` prints the version and the commit the binary was built from —
`fnec 0.23.0 (16a7d56c1d2e)` — with `-dirty` when fnec's sources (`crates/`,
`apps/nec-cli/`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`) differed from
that commit, untracked files included, and `(unknown)` for a build outside a git
checkout. The text report's last line, `FNEC_BUILD <version> (<commit>)` after
a blank line (no earlier line moves), and the NEC-2D report's `SOLVED BY
FNEC` note carry the same string, so a figure quoted from a report names the
binary that produced it. Quote it with the figure.

Report contract v1 is a stable, versioned text layout:

```
FNEC FEEDPOINT REPORT
FORMAT_VERSION 1
FREQ_MHZ <mhz>
SOLVER_MODE <mode>
PULSE_RHS <Raw|Nec2>
CAVEAT <text>            (only for an unvalidated solver: pulse/continuity)

FEEDPOINTS
TAG SEG V_RE V_IM I_RE I_IM Z_RE Z_IM
<tag> <seg> <v_re> <v_im> <i_re> <i_im> <z_re> <z_im>
...

SOURCES
N_SOURCES <n>
TYPE TAG SEG I4 V_RE V_IM
...

LOADS
N_LOADS <n>
TYPE TAG SEG_FIRST SEG_LAST F1 F2 F3
...

CURRENTS
TAG SEG I_RE I_IM I_MAG I_PHASE
...

RADIATION_PATTERN
N_POINTS <n>
THETA PHI GAIN_DB GAIN_V_DB GAIN_H_DB AXIAL_RATIO
...

RECEIVE_PATTERN
N_POINTS <n>
THETA PHI RESPONSE_DB
...

SWEEP_POINTS
N_POINTS <n>
FREQ_MHZ TAG SEG Z_RE Z_IM
...

INPUT_IMPEDANCE          (EX I4 units digit 1, two or more solved points)
SOURCE_TAG <tag> SOURCE_SEG <seg> SOURCE_SEGMENT <absolute segment>
NORMALIZATION_OHMS <factor> NORMALIZED_TO <F3|MAX>
N_POINTS <n>
FREQ_MHZ Z_RE Z_IM Z_ABS Z_PHASE_DEG ZN_RE ZN_IM ZN_ABS
...

HALLEN_BASIS <pulse|linear>   (Hallén and sinusoidal solves)

GROUND_SOLVER <value>   (over a real ground; immediately before FNEC_BUILD)

FNEC_BUILD <version> (<commit>)   (last in each point's report)
```

Feedpoint table columns:

| Column | Unit | Description |
|--------|------|-------------|
| TAG | — | GW tag number |
| SEG | — | 1-based segment index within the wire |
| V_RE / V_IM | V | Source voltage real/imag (`v_ex × segment_length`) |
| I_RE / I_IM | A | Current real/imag at the driven segment |
| Z_RE / Z_IM | Ω | Feedpoint impedance real/imag (`V_source / I`) |

The impedance is computed as:
$$Z_{\mathrm{in}} = \frac{V_{\mathrm{source}}}{I_{\mathrm{source}}} = R + jX$$

Formatting and ordering rules:

- Fixed-point numeric formatting with 6 decimals
- Exactly 8 whitespace-separated numeric columns per data row
- One data row per driven segment (zero-excitation segments skipped). A segment named by several `EX` cards is driven as NEC-2 drives it: the **last** type-0 card, plus every type-5 card (nec2c assigns a type-0 card's field and adds a type-5 card's). An overridden card has no row and earns a `warning:` naming it and the drive applied; `N_SOURCES` still counts every card (FND-305; fnec summed the cards until then, solving `EX 0 1 11 0 1 0` + `EX 0 1 11 0 0.5 0` at 1.5 V where NEC-2 drives 0.5 V — the same Z, three times the current and power). A `TL` or `NT` port on a segment more than one card drives is refused: nec2c prices that network from the first card and drives the structure with the last, an answer matching neither. The power that normalises the gain (and NEC-2D's POWER BUDGET) is the applied drive's; nec2c's INPUT POWER on a deck with an overridden card sums one row per card (×2 for two equal cards) and its gain inherits that — the one place fnec's number knowingly differs from nec2c's, which matches the deck with the overridden card deleted
- `SOURCES` appears when one or more `EX` cards are present, with source definitions in deck/card order
- `LOADS` appears when one or more `LD` cards are present, with load definitions in deck/card order
- `SWEEP_POINTS` is emitted once, after the last per-frequency report block, on every multi-frequency text run — one row per solved point, so a sweep can be read without parsing each block. It is pinned by `apps/nec-cli/tests/report_contract.rs`; this guide simply never mentioned it (FND-086).
- `INPUT_IMPEDANCE` is NEC-2's INPUT IMPEDANCE DATA table (FND-309), emitted once after `SWEEP_POINTS` when the last voltage-source `EX` card (type 0 or 5) has I4's units digit 1 and the run solved two or more frequencies — nec2c prints no table for one, and the rule is on the solved points, so `--sweep-config` decides it as it decides the sweep. Each point's impedance (`Z_ABS`, and `Z_PHASE_DEG` in degrees) and the same impedance divided by `NORMALIZATION_OHMS` (`ZN_*`, in E notation; the phase is not normalized): that card's F3 when F3 > 0 (`NORMALIZED_TO F3`), otherwise the largest `|Z|` of the sweep (`NORMALIZED_TO MAX`). The source is nec2c's: the last `EX 5`, or else the last `EX 0` — found by the segment it resolves to, so an overridden card earlier in the deck does not shift it (FND-305) — not necessarily the card carrying the digit, and not necessarily `SWEEP_POINTS`'s row, which is always the first feedpoint (on a deck fed `EX 0 1 …` then `EX 0 2 …`, `SWEEP_POINTS` lists tag 1 and `INPUT_IMPEDANCE` tag 2). `SOURCE_SEGMENT` is the absolute segment number nec2c's header prints. A deck with several `FR` cards solves the last (see the superseded-FR warning), so fnec prints one table where nec2c prints one per `FR`. Omitted, with a warning naming the failed frequency, when a point fails. A units digit of 2–9, or units 1 with a negative F3, is refused: NEC-2 does not define them. `--output-format json` carries it as each record's `input_impedance` (FND-314, see `docs/json-output-schema.md`); `--output-format nec2d` refuses the deck; the GUI and `fnec_py` do not carry it
- `HALLEN_BASIS` is the Hallén basis the point was solved in (FND-504): its own one-line section, after a blank line, before `GROUND_SOLVER` and `FNEC_BUILD`, which stays the last. Absent for `--solver mpie`, `pulse` and `continuity`, which have no Hallén basis. It is a section of its own rather than a header line so that no line of the `FORMAT_VERSION 1` layout moves
- `GROUND_SOLVER` is how a real ground (`GN 0`, `GN 2`) was solved (FND-526), the `diag:` line's `gsolver`: `sommerfeld-applied` with its surface wave, `rcm` by one reflection coefficient, `sommerfeld-declined-resolution` as `rcm` because a segment is too long for its height, `mpie-exact`, or one of the pulse basis's `sommerfeld-…` values. Absent in free space and over a perfect ground. `sweep --resonance` prints it too
- `RADIATION_PATTERN` appears only when at least one `RP` card is present in the deck
- `RADIATION_PATTERN` gains (`GAIN_DB`, `GAIN_V_DB`, `GAIN_H_DB`) are **gain** in dBi, not directivity: the directivity scaled by the radiation efficiency η = P_radiated / P_input, so the power lost in lossy loads (`LD` or `--loads-config`), lossy networks and a lossy ground all count, over every ground (FND-200). In the default basis, in free space or over `GN 1` and without a network, η is 1 less the loads' loss over P_input; otherwise P_radiated is the pattern's integral, which a coarse mesh gets too high: by 0.15 dB on a wire of three wavelengths at 10 segments a wavelength, by 0.5 at 5 (FND-511). `AVERAGE_POWER_GAIN` is always from the integral, so that it tells a bad mesh
- `NORMALIZED_PATTERN` appears when an `RP` card's `XNDA` field requests normalization (non-zero `N`, hundreds, digit, as nec2c splits XNDA; the `X` digit that every 4nec2 deck sets with `1000` picks only nec2c's column labels — fnec before 0.26 read it as normalize, FND-298); `GAIN_NORM_DB` is the total gain relative to the pattern peak (0 dB)
- An `RP` card whose `XNDA` `D` (tens) digit is set reports **directive gain** in its rows of `RADIATION_PATTERN`: the directivity, without the radiation efficiency, as nec2c's "DIRECTIVE GAINS" (FND-298). The other cards' rows stay power gains
- `RECEIVE_PATTERN` appears only for an incident-plane-wave `EX` card with an incidence-angle sweep (NTHETA·NPHI > 1); `RESPONSE_DB` is the normalized receive response (0 dB at the sweep peak), which tracks the transmit gain pattern by reciprocity
- `NEAR_FIELD` appears only when an `NE` card is present; it lists the complex `E = (Ex, Ey, Ez)` (V/m) on the card's rectangular grid. `NEAR_H_FIELD` is the magnetic companion for an `NH` card (`H = (Hx, Hy, Hz)`, A/m). Up to 0.27.0 both were wrong by large factors within about two segment lengths of a wire (FND-558). Since then the limits are the currents' own: a null of the field is filled to about 1 % of the field beside it, and within a centimetre of a wire's tip, or within a segment of a source, a lumped load or a joint of unequal wires or pieces, expect errors of 10 to 60 %; beside tips and sources NEC-2 has errors of the same size on the same segments. More segments reduce them. With segments longer than a third of a wavelength the values mean nothing, and the coarse-mesh warning says so. A point inside a wire gets the field at its surface, and a warning. Over a finite ground (`GN 0`, `GN 2`) the field the ground reflects is included since FND-562; up to 0.27.1 it was missing. A point below the ground, at the foot of a wire on it, or beyond what the ground's integrals resolve (kilometres over soil, nearer over sea water with wire and point close to it) gets the wires' own field alone, and a warning. Points hundreds of metres out can take up to a second each. On an `EX 1` to `3` deck the field is that of the currents, without the incident wave. Do not take exposure or safety distances from one run: check that they hold with more segments
- `CURRENTS` is controlled by a `PT` (print-control) card when present, as NEC-2 reads it (FND-299): `I1 ≤ −1` suppresses the section; `I3 = 0` prints every segment, whatever `I1` and `I2` say; otherwise the rows printed are segments `I3..I4` of tag `I2` (`I4 = 0` means `I3` alone), or absolute segment numbers `I3..I4` when `I2` is 0 (FND-282). `I1 = 1..3` are NEC-2's receive-pattern print formats: fnec prints the same rows in its own table and warns. The last `PT` card wins

## Diagnostics (stderr)

A diagnostic line is always printed after the solve:

```
diag: mode=hallen pulse_rhs=Nec2 exec=cpu freq_mhz=14.200000 abs_res=3.456789e-10 rel_res=2.345678e-08 diag_spread=1.000000e0 sin_rel_res=n/a sin_fallback_rel_max=1.000000e-02 route=plain contact=no drive=voltage ground=free gsolver=n/a loads=none fill_exec=cpu solve_exec=cpu rp_exec=none nf_exec=none current_basis=linear
```

| Field | Description |
|-------|-------------|
| `mode` | Effective solver path used (may differ from `--solver` if fallback occurred) |
| `pulse_rhs` | Active `--pulse-rhs` setting |
| `exec` | The device that solved the point: `cpu`, `gpu`, or `gpu(cpu-fallback)` (asked for the device, solved on the CPU). Never `hybrid`: under `--exec hybrid` each point names its lane (FND-475); the bench record's `run_exec` says the run was hybrid (FND-478) |
| `freq_mhz` | Frequency point solved for this report block |
| `abs_res` | Absolute L2 residual ‖Ax − b‖ of the system the route solved; `n/a` when the route computes none (FND-306) |
| `rel_res` | Relative L2 residual ‖Ax − b‖ / ‖b‖. What it is the residual of, and what judges it, depends on the route: **(1) an f64 Hallén solve** (`mode=hallen` with `solve_exec=cpu`, and `mode=sinusoidal->hallen(residual)`): ‖(Z + corner)·I − h − rhs‖ / ‖rhs‖ of the system the route solved — on a bent conductor path the corner term the solve adds is included (before FND-302 it was not, and a valid bent deck read up to 0.96). Above 1e-5 (`--hallen-residual-caveat`) it prints a `warning:` naming FND-302 — a caveat, not a refusal; a run or a probe prints it once, at its worst point. Since FND-518 the system is solved by elimination, which leaves about 1e-15 whatever the answer is worth: the caveat no longer fires at its default, and the one that tells a doubtful solve is `the linear system is nearly singular` (smallest over largest pivot below 1e-6), in either basis; no deck is known to trigger it in `pulse`. **(2) `solve_exec=gpu`**: the device's currents (its f32 fill and solve) against the f64 problem, the CPU's f64 fill (FND-307; until then against the device's own f32 fill, which a wrong fill passes). Above 1e-4 (`FNEC_DEVICE_REL_RESIDUAL_MAX`) the point declines to the f64 CPU solve with a `warning:` naming FND-307, then is judged as (1); never by the FND-302 caveat: healthy device solves grow from 3e-6 at 205 segments to 3.1e-5 at 6405 (the corpus yagi at 3×: 1.46e-5). The device also judges itself against its own fill at 1e-4. **(3) `mode=sinusoidal`**: the projection residual of a Galerkin solve tested at collocation rows it does not satisfy (~1e-3; 6.6e-4 on the corpus dipole), judged by `sin_fallback_rel_max`, never by FND-302. **(4) `mode=pulse` / `continuity`**: ‖Z·I − V‖ / ‖V‖, printed, not judged. `n/a` — never `0` — for the routes that compute no residual: the section graph, a PEC-contact image problem, a plane wave, a current source (`EX 4`) and `--solver mpie` |
| `diag_spread` | Conditioning proxy: max/min diagonal magnitude ratio of solved matrix |
| `sin_rel_res` | Sinusoidal pre-fallback relative residual; `n/a` when the sinusoidal basis did not run. It was `0` there, which read as a perfect sinusoidal solve that never happened — the FND-306 class, so it follows the same rule (D8) |
| `sin_fallback_rel_max` | Active sinusoidal residual fallback threshold after CLI/env/default precedence |
| `route` | The solve route the deck's shape asks for: `plain` (the merged straight basis), `paths` (the conductor-path basis: a bend or a reversed split), `graph` (the section graph: a junction, a loop, a radius step, or such a deck standing on PEC ground; `linear` solves every deck standing on PEC ground on the graph, and a plain mast still reads `plain` or `paths`; it printed `paths` before FND-363), `unsupported` (a topology the graph declines), `mpie`, `pulse` |
| `contact` | `yes` when the deck touches PEC and solved as its image problem |
| `drive` | `voltage`, `current` (an `EX 4` source) or `planewave` |
| `ground` | `free`, `pec`, `finite` |
| `gsolver` | Over a finite ground: `rcm`, or `sommerfeld-applied` / `-applied-below-band` (applied below the 0.01 λ it is measured accurate to, where the resistance reads low, FND-497) / `-applied-uncertain` (too large for the current the feed carries to be trusted, FND-415) / `-declined` / `-declined-resolution` (a segment longer than its height, FND-325) / `-declined-receive` / `-declined-nonphysical` (the correction would have made the resistance non-positive, FND-481); `mpie-exact` under `--solver mpie`, which fills the exact Sommerfeld kernels itself; `n/a` otherwise. The values are read by prefix: one beginning `sommerfeld-applied` means the impedance includes the correction (a suffix qualifies it); one beginning `sommerfeld-declined` means it is the `rcm` one. In the default basis the only values are `sommerfeld-applied` (the surface wave is in the solve, FND-526), and `-declined-resolution` (over five heights). In the pulse basis only the feedpoint impedance carries it: the row's V and I, the current table and the pattern come from the reflection-coefficient solve, so I ≠ V/Z, and an `info:` line says so once per run (FND-286). Under `--output-format json` each record of a point the correction was requested for carries this value as `gsolver` (FND-488) |
| `loads` | Where the run's loads came from: `none`, `deck` (`LD` cards), `config` (`--loads-config`), `deck+config` |
| `fill_exec` | Where the host Z-matrix was filled: always `cpu` (in f64) since FND-307. On a resident point (`solve_exec=gpu`) the device fills its own f32 matrix for its solve, and this f64 one is what its currents are checked against (`rel_res`); a point the device declines — before the solve (a load, a bend, a ground; FND-293) or at run time (no adapter, a lost device, a rejected answer) — is solved from it in f64, as `--exec cpu` and a `--hosts` worker do. It read `gpu` at 128 segments or more until FND-307, when the host matrix was the device's f32 fill. The key stays for the parity sweep and the FND-293 record |
| `current_basis` | The Hallén basis the point was solved in, last on the line (FND-504): `pulse` or `linear`, checked against the one asked for before anything is printed; `n/a` for a solver with no Hallén basis (`mpie`, `pulse`, `continuity`). A `--hosts` run's `diag: mode=distributed` line carries it after `worker=` |
| `solve_exec`, `rp_exec`, `nf_exec` | The executor that produced the solve, the radiation pattern and the near field (`cpu`, `gpu`, `none` when the deck asked for no such stage, or `skipped` when the deck has an `RP`/`NE`/`NH` card and the run does not compute it: `--output-format json` prints feedpoint impedances only, and so does a probe — `fnec match`, `converge`, `sweep --resonance` — FND-359) |

The decision fields (`route` onward) are what the parity sweep (`apps/nec-cli/tests/parity_sweep.rs`) classifies runs by: they record what the run did, read from the values it used.

When `--bench-format csv` is enabled, one header plus one machine-readable line per frequency point is emitted to stderr:

```
bench_csv:timestamp_unix_ms,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,exec,freq_mhz,abs_res,rel_res,diag_spread,sin_rel_res,run_exec
bench_csv:1714212345678,host,corpus/dipole-freesp-51seg.nec,hallen,1,ok,19,hallen,Nec2,cpu,14.200000,2.931358e-8,3.479257e-7,1.000000e0,n/a,cpu
```

`exec` is the device that solved the point; `run_exec` (last, since FND-478) is the schedule the whole run used: `cpu` (the CPU pool), `gpu` (the device, point by point) or `hybrid` (the CPU pool plus an open GPU lane). It is `hybrid` only when the lane opened: a `--exec hybrid` run without one (one frequency point, a deck the GPU does not solve, no device, too many unknowns; an `info:` line says which) is the CPU pool and says `cpu`. `--exec auto` is resolved first and never picks hybrid. A `--hosts` record is never `hybrid` (the controller has no lane): `cpu` or `gpu`, as the workers were asked. Under hybrid, which points the lane takes is a race, so `exec` splits one run between `gpu` and `cpu`; the benchmark scripts key such rows on `run_exec` instead (see `pi-benchmark-compare.sh` below). A reader that counts columns from the end of a record (the deck may hold a quoted comma) finds every field one place further left than before FND-478.

Each text field is quoted as RFC 4180 quotes one: a field holding a comma or a `"` is wrapped in `"`, each `"` in it doubled, so read the rows with a CSV reader, not by splitting on `,` (FND-432; before it a comma in the deck path or `$HOSTNAME` shifted every later column). A record ends in LF, not CRLF. A record whose `target`, `deck` or `exec` holds a line break (LF or CR) is not written: the record is one prefixed line, and a break would split it; a warning names the field, with its value quoted, once per run. `--bench-format json` carries any value.

`run` is the point's 1-based index in the sweep (one point: `1`), not a repeat count. `status` is `ok` for a point that solved and `fail` for one that did not (FND-467; before it a failed point wrote no record, so a benchmark compare could not count it). A `fail` record carries what is known without a solve: `elapsed_ms` is the time to the failure, `exec` the lane the point was given (`cpu` or `gpu`, as on an `ok` record; a GPU-lane point that failed after a fallback still reads `gpu`), `pulse_rhs` the run's, `freq_mhz` the point's; `diag_mode` is empty and the residuals are `n/a`. On a `--hosts` run a worker's error carries no lane and no `pulse_rhs`, so its `fail` record reads `exec=ssh-unknown`, `pulse_rhs=unknown`. A run that fails before its points are solved (a deck that does not parse, a geometry or excitation error, no reachable worker) writes no record at all.

When `--bench-format json` is enabled, one JSON object per frequency point is emitted to stderr with the same fields (`run_exec` included) under a `bench_json:` prefix; on a `fail` record `diag_mode` is `""` (a string, as on every record) and the residuals are `null`. A residual field the route did not compute (`abs_res`, `rel_res`, `sin_rel_res`; and `diag_spread` on a `--hosts` record, which the worker does not send) is `n/a` in the CSV and `null` in the JSON — never `0`, which read as a perfect solve (FND-306).

### GPU diagnostics (environment)

The standard wgpu switches apply to every route that uses the GPU — the CLI,
`fnec worker`, and the tests. (The Python binding and the GUI's solves do not use
fnec's GPU code.)

| Variable | Effect |
|---|---|
| `WGPU_BACKEND` | Restrict the backends wgpu may use, comma-separated: `vulkan` (`vk`), `gl` (`gles`, `opengl`), `dx12`, `metal`, `webgpu`, `noop`. Default: all. An unknown name is dropped — and if none is left there is no backend, so every GPU solve falls back to the CPU (`RUST_LOG=warn` shows wgpu's "unknown backend string"). On an NVIDIA host `gl` gets a GL 3.3 context, which has no compute shaders: the device request fails ("Parent device is lost"; wgpu logs that the version lacks `COMPUTE_SHADER`) and the solve falls back to the CPU. |
| `WGPU_VALIDATION=1` `WGPU_DEBUG=1` | Request the Vulkan validation layer and register wgpu's message channel for it; with `RUST_LOG=warn` its errors and warnings reach stderr as `[ERROR wgpu_hal::vulkan::instance] VALIDATION …`. Validation is on only when `WGPU_VALIDATION` is set — debug builds no longer turn it on by default, since the loader could crash inside the layer with two instances in one process (FND-214); `WGPU_DEBUG` keeps wgpu's default. Needs the layer installed (`vulkan-validationlayers` on Debian/Ubuntu); without it the request is skipped silently. With `WGPU_VALIDATION=1` alone the layer prints on **stdout**, mixed into the results. wgpu's channel deliberately hides one message, `VUID-StandaloneSpirv-None-10684` (a known naga bug, gfx-rs/wgpu#7696; FND-193), which the stdout route shows. |
| `RUST_LOG` | Print wgpu's log and fnec's GPU log to stderr: a level (`info`), `target=level` items, or both, comma-separated; the longest matching target wins, and a target matches only whole path segments — the targets are `wgpu_core`, `wgpu_hal`, `naga` and `nec_accel` (`wgpu=debug` matches none of them). `info` names the adapter fnec chose: `GPU adapter: NVIDIA GeForce GTX 1080 Ti (Vulkan, DiscreteGpu, driver NVIDIA 580.178.04)`. |

The other `WGPU_*` switches wgpu-types 29 reads (`WGPU_NOOP_BACKEND`,
`WGPU_GLES_MINOR_VERSION`, `WGPU_GPU_BASED_VALIDATION`, …) apply as well. Before
FND-190's investigation none of these took effect: fnec built its wgpu instance
without reading the environment, and nothing installed a logger.

The relative residual is defined as:
$$\mathrm{rel\_res} = \frac{\lVert Ax-b\rVert_2}{\lVert b\rVert_2}$$

## Examples

### Basic dipole run (Hallén, default)

```bash
fnec dipole.nec
```

### Explicit solver selection

```bash
fnec --solver hallen dipole.nec
```

### Execution backend selection

```bash
fnec --exec cpu dipole.nec
fnec --exec hybrid --hallen-basis pulse dipole.nec   # the device solves the pulse basis only
fnec --exec gpu --hallen-basis pulse dipole.nec
```

`cpu` solves a sweep's FR points in parallel (24 points of a 601-segment dipole: 12.2 s sequential, 3.7 s now). `hybrid` adds a GPU lane beside the CPU pool (see the Execution modes notes for when it pays). `gpu` runs the points in turn on the device. When `--exec` is omitted the native profile picks `cpu` or `gpu` from the deck (see the Execution modes notes).

### Experimental pulse mode (diagnostic only)

```bash
fnec --solver pulse --experimental-solver --pulse-rhs nec2 dipole.nec
```

### Sinusoidal mode with custom fallback threshold

```bash
fnec --solver sinusoidal --sin-fallback-rel-max 5e-3 dipole.nec
```

Overrides the default `1e-2` relative residual threshold. If the sinusoidal solve exceeds the budget the solver falls back to Hallén and reports `SOLVER_MODE sinusoidal->hallen(residual)`.

### Calibrating the CPU/GPU crossover

```bash
fnec calibrate              # about two minutes on a GPU host
fnec calibrate --print-key  # what a calibration is matched against
```

Measures where this host's GPU starts beating its CPU, so that a run without
`--exec` can pick the faster one. It times whole runs of `fnec` — `--exec cpu`
against `--exec gpu`, five alternating runs per size — on generated λ/2 dipoles
written with 100 to 2000 segments, for one frequency point and for a sweep of one
full wave of CPU threads, and keeps the first size from which the GPU's slowest
quartile beats the CPU's fastest at every larger size measured. GPU runs that fell
back to the CPU are dropped. Each kind stops on its own, after three winning sizes
in a row or once a CPU run's median passes 4 s, so the two kinds can end at
different sizes; a kind the GPU never beat is reported as "never, up to N" with N
that kind's own largest size measured (FND-411). A crossover that rests on fewer
winning sizes than three (the budget stopped the run first) is quoted with "the
GPU won at only the largest size measured", in the summary and in the pick's
`info: exec auto` reason; recalibrating on a quiet host is how to firm it up. Sizes are the segments a deck **solves** — its own
plus two per free wire end (FND-227), so a dipole written with 100 solves 104 —
which is the count the pick compares a deck by (FND-401); a file written before
that holds the written count, 4 fewer, inside the 100-segment step.

The result goes to `$XDG_CACHE_HOME/fnec/exec-calibration.toml` (else
`~/.cache/fnec/…`; `FNEC_EXEC_CALIBRATION` overrides the path), with the key it
applies to: the adapter the device is built on, its driver, and the CPU model. A
run whose host does not match, whose sweep has another thread count
(`RAYON_NUM_THREADS`), or whose file cannot be read stays on the CPU and says why.
On a host without a GPU it measures nothing and the pick stays on the CPU.

A calibration also records the **epoch** of the solvers it was measured against.
When a change moves the crossover the epoch goes up, and a file from an older one
is refused — the run stays on the CPU and says `run fnec calibrate again` — rather
than sending decks to whichever backend used to be faster. Epoch 2 (FND-404): the
CPU route became about 12× faster on a 32-thread host (a 1201-segment point 2.86 s
→ 0.235 s, where the device takes 0.41 to 0.51 s), so a crossover measured before
it is wrong. Epoch 3 (FND-518): the CPU route no longer forms the normal matrix, 0.169 s →
0.098 s at 1001 segments and 0.848 s → 0.393 s at 2001, one run each.

A calibration times `--hallen-basis pulse`, the only basis the device solves, so it decides
only runs that name that basis: a run in the default basis stays on the CPU whatever it
says. Where the calibration would have picked the device for the deck, the
`info: exec auto` line adds that `--hallen-basis pulse` solves on the GPU; a missing or
stale one is not mentioned there (FND-504).

**fnec offers to calibrate.** An interactive run (stdin and stderr both a
terminal) with `--hallen-basis pulse` and without `--exec`, of a deck the GPU solves and of at least 100 segments,
asks once when the host has no calibration — or when its GPU, driver or CPU changed
since the calibration was measured:

```
fnec: no CPU/GPU calibration for this host (NVIDIA GeForce RTX 2080 Ti, driver 595.99.02, …).
      Calibrate now? It takes a minute or two, longer on a slow GPU, and lets runs
      without --exec use the GPU where it is faster. [y/N]
```

On **y** it calibrates and the run goes on with the result; anything else (Enter
included) is remembered for this GPU, driver and CPU, and is not asked again until
one of them changes — `fnec calibrate` measures any time. Scripts, pipelines and
`--hosts` workers are never asked: a run without a terminal only prints the
`info:` line. Smaller decks are not asked about, since no host measured so far
picks the GPU below 100 segments and a "no" is final for the host.

### Sommerfeld surface-wave ground

```bash
fnec low-dipole-gn2.nec                      # with the surface wave: the default
fnec --ground-solver rcm low-dipole-gn2.nec  # as every release up to v0.27.1
```

A real ground (`GN 0`, `GN 2`) answers a wire near it with a surface wave. One reflection
coefficient on the image (`rcm`) misses it, and below ~0.1 λ with it the sign of what the
ground does to the resistance (PH9-CHK-006).

In the default basis the surface wave is **in the solve** (FND-526), without any option. The impedance, the
currents, the input power and the gain are those of the antenna over that ground, for any
wires clear of it: bent, joined, loops, several feeds, loads, networks, current sources. The
report says so in `GROUND_SOLVER sommerfeld-applied`, the `diag:` line in `gsolver=`.

`GN 0` and `GN 2` are solved alike. In NEC-2 `GN 0` asks for the simpler ground: nec2c's own
`GN 0` is an angle-dependent coefficient that fnec does not have, and a level wire 1 m up at
29.9 MHz over average ground reads up to 19 % from it, a dipole at 14.2 MHz 76 % at 0.5 m, 53 % at 1 m,
20 % at 2 m and 2 % at 5 m. fnec's result there is that of nec2c's
`GN 2`. As 4nec2's kernel (`fnec nec2d-kernel`) the deck's digit decides: `GN 0` is solved as
`rcm` and headed `REFLECTION COEFFICIENT APPROXIMATION`, `GN 2` with the surface wave.

It costs time where segments are close to the ground: up to 3.5 times that of `rcm` (1251
segments 5 cm up: 1.66 s for 0.48), and little from about a wavelength up.

A horizontal λ/2 dipole in 21 segments over `GN 2` average ground (14.2 MHz,
`GW 1 21 -5.278 0 h 5.278 0 h 0.001` fed at segment 11), against nec2c on nine times the
mesh, measured 2026-12-27:

| height | `--ground-solver rcm` | default | `--solver mpie` | nec2c, 9× mesh |
|---|---|---|---|---|
| 0.005 λ | 28.35 + j27.16 | 142.23 + j176.57 | 142.19 + j173.92 | 141.60 + j173.84 |
| 0.01 λ | 28.87 + j29.84 | 119.33 + j120.01 | 119.56 + j119.95 | 119.41 + j120.14 |
| 0.025 λ | 30.87 + j37.20 | 88.68 + j69.40 | 88.79 + j69.19 | 88.65 + j69.41 |
| 0.05 λ | 35.50 + j47.95 | 67.73 + j53.53 | 67.77 + j53.18 | 67.77 + j53.42 |
| 0.1 λ | 48.80 + j63.81 | 60.05 + j59.18 | 60.12 + j58.81 | 60.13 + j59.06 |

The gain follows. A 5 m wire 0.3 m up at 29.9 MHz has −5.30 dB at 40° from the zenith, nec2c
−5.31; `rcm` says −1.27 (FND-561).

A **receiving antenna** (`EX 1` to `3`) is solved the same way, its `CURRENTS` and its
`RECEIVE_PATTERN` (FND-563). The largest error of the current, as a share of the largest
current, on 5 m wires in 41 segments at 29.9 MHz against nec2c on nine times the mesh:

| wire | `--ground-solver rcm` | default |
|---|---|---|
| level, 0.1 m up | 306 % | 0.1 % |
| level, 0.3 m up | 118 % | 0.02 % |
| level, 0.3 m up, 50 Ω at its middle | 63 % | 0.02 % |
| tilted, 0.3 to 2.3 m | 11 % | 0.04 % |
| upright from 0.3 m | 3.8 % | 0.04 % |


Limits:

- **A segment longer than five times its height** is declined with a warning
  (`gsolver=sommerfeld-declined-resolution`) and the result is the `rcm` one. The error at
  that limit is about 2 %; more segments remove it.
- **A corner lower than about 5 % of the segments that meet there** has an impedance up to 8 % from
  nec2c's, and a received current up to 11 %, without a warning (FND-571): 40 m loops of 6 to 21 segments a side with a corner 2 cm up
  were 4.5 to 7.6 % off, 5 cm up 3.4 to 5.2 %. More segments help.
- **A wire less than about ten of its radii up**, and **a wire below 0.15 λ over a ground that
  conducts well** (σ/ωε0 over 100: sea water, good soil on the low bands), are solved with a
  warning: nec2c is no reliable reference there (FND-555). Thick wires 2.4 and 6 radii up were
  10 and 6 % from it on ordinary meshes; a level wire on 1001 segments is 1 % off at 2.4 radii, 5 % at
  1.6 and 16 % at 1.05, where `--solver mpie` stays within 3 %.
- **A wire in one line longer than about a wavelength** and low has no nec2c
  reference either (FND-367). Two 1.5 λ wires were 3 and 5 % from `--solver mpie`.
- **Comparing with nec2c yourself:** its `GN 2` is a few tenths of an ohm off, and far more
  on a long low wire, once part of the antenna is about a wavelength from the mirror image of
  another part (from 0.6 λ over wet ground). At 14.2 MHz that is a level dipole
  from about 10 m up. An independent calculation agrees with fnec there (FND-585).
- **Near fields** (`NE`, `NH`) have the ground's reflection, surface wave included,
  under `rcm` too (FND-562), but there from the wrong currents: the field of a level wire 0.5 m up at
  29.9 MHz is 50 % too large.
The low-height warning of an `rcm` run names `sommerfeld` wherever it takes the deck and
none of these limits is met.

#### With `--hallen-basis pulse` or `--solver sinusoidal`

There the option is a correction of the feedpoint impedance **after** the solve, for a single
straight wire with one feed and no `TL`/`NT` network. The row's V and I, the currents and the
pattern stay the `rcm` solve's, and an `info:` line says so. Bent, mixed or side-by-side
wires, several feeds and networks are declined with a warning (FND-206, FND-208).

Where it is measured right (FND-325): every segment **no longer than its own
height** above ground, and the antenna at **0.01 λ or more**. A segment longer than
its height leaves the correction's midpoint reaction sum unresolved — a horizontal
λ/2 dipole 0.02 m up on 0.238 m segments read 1185.64 + j132187.3 Ω against nec2c's
177.86 + j255.89 — so such a deck is declined with a warning naming `--solver mpie`
(`gsolver=sommerfeld-declined-resolution`), and keeps the `rcm` result; re-meshing
finer is not offered, because a resolved mesh at that height falls in the next
regime. Below 0.01 λ the correction applies but is first-order in the current and
reads R 6–23 % low at 0.002–0.01 λ on a λ/2 dipole (measured against nec2c), and
further off on a longer wire: the `info:` line says so, the `diag:` line (and the
JSON record's `gsolver`) reads `sommerfeld-applied-below-band`, `fnec match` adds a
`NOTE` that the matched resistance reads low (FND-497), and the low-height warning
names only the MPIE, which is within 1 % of nec2c there on the λ/2 dipole. On a
1.5 λ wire the only comparison is fnec's own MPIE (nec2c's `GN 2` is not a reference
once a segment is about a wavelength from the image of another, FND-585), as it was before
FND-527, which moved it by up to 3 % there: against it the correction reads R 15–59 % low below 0.01 λ, and above it the complex difference
|Z − Z_MPIE| is 15 % / 9 % / 5 % / 2.5 % of the MPIE's |Z| at 0.012 / 0.02 / 0.03 / 0.05 λ,
and other wires are further off: at 0.012 λ a 2.5 λ wire fed at a current maximum is 36 %
off, and with the feed at r ≈ 0.7 it is 13–58 % depending on length (FND-415, cross-solver). The
low-height warning names the correction only where it applies inside both bounds.

**A feed carrying a small fraction of the peak current** (FND-481). The correction is a
reaction over the uncorrected currents divided by the feed current squared, and where
the feed sits near a current minimum — a 1 λ wire fed at its centre, a λ/2 fed at its
end — it is several times wrong, and can turn the resistance negative: the 1 λ wire
0.012 λ over `GN 2` 13 / 0.005 read −1633 Ω at 2349 segments where fnec's MPIE read
+989 Ω. A correction that would make the (positive) `rcm` resistance zero or negative
is declined after the solve (`gsolver=sommerfeld-declined-nonphysical`): the row keeps
the `rcm` impedance, which is no more trustworthy there, and a warning gives the
corrected value and the feed's share of the peak current (`the feed carries 0.16× the
peak current`) and names `--solver mpie` where the MPIE takes the deck (not a
free-end feed or an `EX 4` source) and `fnec converge` always. The guard stands aside
on a run with a negative-resistance load. A positive answer that is still wrong gets a
warning instead (below): through the 1 λ wire's antiresonance the correction read 2.5×
and 4.9× the MPIE's R at 27 and 28 MHz. The low-height warning prices the correction on
the run's own currents and names it only where it would apply and be trusted, so an end-fed or `EX 4`
deck is not sent to a correction that then declines; `fnec converge` prints each mesh's
low-height warning after that mesh is solved, for the same reason, and inside a study the
decline names a larger `--factors` or `--solver mpie` instead of `fnec converge`. A sweep declines row by row and
says so once, after the sweep, naming the declined frequencies; the per-point warning
prints only on a single-frequency run. `fnec match` prices the `rcm` impedance of a
declined point and exits 0, the solve's warning on its stderr (as for every decline,
FND-325), and the block carries a `NOTE` naming the decline (`notes[]` in JSON; FND-488),
also on a sweep, where the per-point warning is held back. `fnec converge` marks a row whose meshes priced different models — one
applied, another declined, for any reason — `SETTLED not-comparable`.

**A correction too large for its feed** (FND-415). The correction is applied, with a
warning naming `--solver mpie`, `gsolver=sommerfeld-applied-uncertain` and a `NOTE` in
`fnec match`, where its size against the impedance it corrects, divided by the square of
the feed's share of the peak current, is over 0.5. A wire up to 0.6 λ is exempt when it
is fed in its middle fifth, at its current maximum (0.95 of the peak or more), and is at
least 30 of its radii up: such wires were within 9 %, and the λ/2 dipole of the table
above, within 2 %, is one. Measured on straight single wires over soil and dry ground,
against nec2c (under a wavelength) and fnec's MPIE (1 to 2.5 λ): each of 663 decks more
than 10 % off is warned about. It says *may*: about one good deck in five under a
wavelength gets it too, and most long ones. Over sea nec2c is no reference (FND-555);
there 170 decks were checked against the MPIE only, and its 4 bad ones are warned about. The errors it is about are large: a level 0.6 λ wire
0.02 λ up, fed a fifth along, reads 2751 − j9425 Ω for nec2c's 1350 − j1030. A wire tilted
by 15° or more was within about 10 % at every feed measured. A sweep says it once, with
its worst point.

### Distributed sweep across SSH workers

```bash
fnec --hosts hosts.toml frequency-sweep.nec
```

Spreads the sweep's frequency points across the `[[worker]]` nodes in
`hosts.toml`, gathering the results in frequency order. Distributed execution is
all-or-nothing — a missing file, an empty worker list, or no reachable worker
exits **1** rather than quietly solving locally. A deck with more than one
feedpoint is refused before any host is contacted: the worker returns one
feedpoint impedance per frequency, and the others used to be dropped with no
word (FND-304). **A distributed run prints feedpoint impedances only.** The worker returns
one impedance per frequency and no currents, so the controller has nothing to compute a
pattern or a near field from: the deck's `RP`, `NE` and `NH` cards are not computed, and the
run says so once before it dials any host (`warning: --hosts returns feedpoint impedances
only; not computed: the deck's RP card (2701 points × 3 frequencies). Run without --hosts
for them`; FND-360). The report is correspondingly shorter than a local run's for the same
deck: a `FEEDPOINTS` block per frequency and the `SWEEP_POINTS` summary, with no `SOURCES`
or `CURRENTS` section (a 3-frequency, 21-segment dipole: 24 lines against 129, FND-403). Each
point's block ends with `HALLEN_BASIS <basis>`, the basis the worker answered in; a worker
answering in another basis than the task asked for fails that task (FND-504).
A real ground is solved by the workers as by a local run, with its surface wave (FND-526). **A
worker of v0.27.1 or earlier does not know that request and is removed from the run on every
deck over `GN 0` or `GN 2`**: install the same version on it, or run with `--ground-solver rcm`.
With `--hallen-basis pulse`, naming `sommerfeld` is refused before any host is dialled.
The default basis is decided by the workers, not by the controller: a deck the
linear basis solves (separate conductors, junctions, loops and radius steps, in free space,
standing on perfect ground, or over perfect or finite ground) is solved there,
and any other is refused by each worker as that task's error, after the hosts are dialled
(a worker of v0.26.0 or earlier refuses the default basis on every deck). A worker that shows
itself another version, by such a refusal or by an answer on another mesh, in another basis or
over another ground, is removed with one warning that says what to do, and its points go to the
others; with none left each remaining point fails and the run exits 1 (FND-566). With
`--exec gpu` and no basis named the controller says once that the workers solve on their CPUs. Field reference and deployment steps:
`docs/worker-deployment.md`.

### Frequency sweep via external config file

```bash
fnec --sweep-config sweep.toml dipole.nec
```

`sweep.toml`:

```toml
[frequency]
start_mhz = 14.0
end_mhz   = 30.0
step_mhz  = 0.5
```

Overrides the deck's `FR` card. See [`examples/sweep-spec.toml`](../examples/sweep-spec.toml) for the full format.

A range expands to `start_mhz + i·step_mhz` — as an `FR` card does — for
`i = 0 … count − 1`, with
`count = floor((end − start)/step + 4ε·max(|start|, |end|)/step) + 1`
(ε = 2.2e-16): the end is included when it is on the grid to within rounding,
so `29.9 … 30.0 by 0.1` is two points and `1000 … 1000.001 by 1e-7` is 10 001,
while an end typed short of the grid is not reached (`1 … 1.99999 by 0.1` is 10).
`start_mhz = end_mhz` is one point. More than 100 000 points is refused, and so is
a step below the range's resolution, 8ε·max(|start|, |end|) — about 1.8e-12 MHz at
1000 MHz — where the points would not be distinct (FND-316). The GUI's
sweep tab expands its range by the same rule. The checks that read frequencies —
usable values, and a `TL`/`NT` that cannot be built at one of them — read this
list, not the deck's `FR`; such a refusal ends `(at 30 MHz, from --sweep-config)`.

### Variable template substitution

```bash
fnec --vars params.toml template.nec
```

`params.toml`:

```toml
HALF_LEN = "5.19"
RADIUS   = "0.001"
FREQ_MHZ = "14.2"
```

`template.nec`:

```
GW 1 51 0 0 -$HALF_LEN 0 0 $HALF_LEN $RADIUS
GE
EX 0 1 26 0 1.0 0.0
FR 0 1 0 0 $FREQ_MHZ 0.0
EN
```

JSON vars files are also accepted:

```bash
fnec --vars params.json template.nec
```

An undefined `$VAR` token causes a non-zero exit with a diagnostic on stderr.

### Resonance targeting (binary search)

```bash
fnec sweep --resonance examples/resonance-search.nec.toml
```

Finds the wire length at which feedpoint reactance crosses zero (series resonance).

### Machine-readable JSON output

```bash
fnec --output-format json dipole.nec
```

Writes a JSON array to stdout — one record per solved frequency point — and keeps diagnostics on stderr.

### NEC-2D output

```bash
fnec --output-format nec2d dipole.nec > dipole.out
```

This writes fnec's answer in the report layout NEC-2's Fortran kernel prints, with the same sections, line for line, column for column. 4nec2 reads only that layout: it rejects nec2c's valid output for the same deck. So this is the output a drop-in replacement for 4nec2's kernel must write (PAR-011). The layout follows NEC-2's own FORMAT statements and is gated against 15 decks that 4nec2 wrote and its kernel solved (`apps/nec-cli/tests/fixtures/par011/`).

**What the report holds.**
- The numbers are fnec's own: its impedances, currents, fields and power budget. A line before `RUN TIME` names fnec as the solver, and the Hallén basis it solved in: `… HALLEN/MPIE FORMULATION (LINEAR BASIS), NEC-2D OUTPUT LAYOUT` (FND-504; no basis under `--solver mpie`).
- fnec does not time the matrix fill and the factorisation separately, so `MATRIX TIMING` prints the point's whole solve as FILL.
- The `APPROXIMATE INTEGRATION` line repeats NEC-2's default range, which fnec does not use.

**What is refused.** The layout prints only what fnec computes, so these decks are refused before solving, with a non-zero exit:
- networks and transmission lines (`NT`, `TL`);
- Sommerfeld ground (`GN 2`);
- arcs, helices and tapers (`GA`, `GH`, `GC`);
- `PT`, `NH`, excitations other than `EX 0`, and per-length loads (`LD 2`, `LD 3`);
- more than one `FR` card, or more than one card that executes (`RP`, `NE`, `XQ`);
- an `RP` asking for major/minor axes, a normalised table, directive gain or a suppressed print.
- a report of more than 1 000 000 rows: the observation points of the deck's `RP` card (or `NE` card) times the `FR` frequency count. A NEC-2D report is built whole in memory, so it is capped before the solve (FND-332); `--output-format text` prints each frequency as it goes.

It is also refused with `--sweep-config`, `--loads-config` and `--hosts`.

Under `--exec gpu`, under `--exec hybrid`'s GPU lane, and without `--exec` on a host whose calibration picks the device, a NEC-2D run with `--hallen-basis pulse` may be solved on the GPU (FND-357); in the default basis it is solved on the CPU. Its pattern always runs on the CPU, from the device's currents, because the report prints the field components (E_θ, E_φ) that the device's far-field kernel does not keep; an `info:` line says so, and the `diag:` line reads `solve_exec=gpu rp_exec=cpu`. The device solve is single precision, so a report with any point it solved carries the line `SOLVED ON THE GPU IN SINGLE PRECISION: THE LAST DIGITS PRINTED ARE NOT SIGNIFICANT` before `RUN TIME`. Measured against the CPU report on 2026-12-06 (RX 9070 XT): the feed impedance within 3e-5 relative at 2401 segments (1e-5 at 1201, 2e-6 or less on the PAR-011 fixtures), the currents within 1e-4 of the largest current, a field that is zero by symmetry printing about 5e-7 of the largest field where the CPU prints about 1e-9. `--exec cpu` gives the CPU's digits.

With `--hallen-basis pulse` it is refused with `--ground-solver sommerfeld` over a finite ground (FND-286). That correction adds the surface wave to the feedpoint impedance only. NEC-2 derives the feed row's impedance from V and I, and the report's currents, power and pattern come from the uncorrected solve, so no block printed from that run would be consistent. For the corrected impedance use `--output-format text` or `json`. The default basis has the surface wave in the solve (FND-526), as `--solver mpie` has; both reports print, and their `ENVIRONMENT` block says `SOMMERFELD SOLUTION`, NEC-2's heading for that ground. Over free space or a perfect ground the flag requests nothing, and the report prints. NEC-2 solves `GN 2` as Sommerfeld's ground, so a `GN 2` deck is refused when the run solves it as `rcm` (`--ground-solver rcm`, or `--hallen-basis pulse`), and when its mesh is too coarse for the surface wave. Such a mesh over `GN 0` is printed under the heading `REFLECTION COEFFICIENT APPROXIMATION`.

The `ENVIRONMENT` block prints the ground the solve uses. For a negative `GN` conductivity, which NEC-2 reads as the imaginary part of the permittivity, it prints the conductivity that value stands for and εr − j·|σ|, as nec2c does: 3.950E-03 and 13 − j5 for `GN 0 0 0 0 13 -5` at 14.2 MHz (FND-303).

### Benchmark instrumentation

```bash
fnec --bench dipole.nec
fnec --bench --bench-format csv dipole.nec
fnec --bench --bench-format json dipole.nec
```

Prints per-solve timing and residual diagnostics. CSV/JSON machine-readable lines go to stderr with `bench_csv:` / `bench_json:` prefixes.

### GPU far-field acceleration

```bash
fnec --exec gpu dipole.nec
```

`--exec gpu` dispatches the radiation-pattern far-field and Z-matrix-fill
kernels through real wgpu compute shaders when a wgpu adapter is available,
falling back to CPU otherwise. The Z-matrix fill runs on the device only for a
point the GPU-resident solve below takes; any other point is filled in f64 on the
CPU, so its answer is `--exec cpu`'s to the byte (FND-293). The device's far-field kernel is f32, so its pattern is checked before it is printed (FND-346): the deck's
midpoints are recentred on their bounding box before the f32 cast (a deck 1e6 m from the origin read up to 0.087 dB off), and the peak row plus up to seven rows spread over the grid
are recomputed in f64 on the CPU and compared in linear power; a row more than **0.01 dB** off (`FNEC_DEVICE_PATTERN_MAX_DB` sets the bound; measured error 0.00002 to 0.0006 dB on the decks tried) sends the whole pattern to the CPU with a
`warning: …: the device pattern misses the f64 pattern (…); falling back to CPU RP`. The check does not see an error confined to
directions the sample does not name, or one below the bound. A pattern the device could not compute says which way it failed (no adapter, the device request, the readback), not always "no adapter".
The far-field kernel is free-space only, so over
a ground (`GN 1`, `GN 0/2`) the pattern runs on the CPU, which includes the
image or the reflected field, and an `info:` line says so (FND-205). It keeps
gains only, so a NEC-2D report's pattern runs on the CPU too (FND-357). For Hallén decks in the supported class
(free-space ground, nothing stamped by LD/TL/NT, and one straight wire or an end-to-start
collinear chain written in card order — a start-to-start split such as the `GX`
dipole, or a chain written out of order, takes the path basis on the CPU, FND-249)
it also runs the **GPU-resident dense solve** (PH7-CHK-003): the impedance matrix is filled and the system solved
entirely on the device, with only the solution vector returned. This path is
f32 (LU + iterative refinement) and matches the f64 CPU solve to ~0.01 Ω on the
reference dipole; the f64 CPU solve (`--exec cpu`) remains the accuracy
reference for corpus tolerance gates. The legacy `--gpu-fr` flag — which only
ran a CPU computation labelled as GPU — was removed in favour of this real GPU
path (PH7-CHK-001).

### Obsolete compatibility flags

```bash
fnec --allow-noncollinear-hallen --ex3-i4-mode divide-by-i4 dipole.nec
```

Both flags are accepted and silently ignored. `--allow-noncollinear-hallen` was
the opt-in for the experimental non-collinear Hallén path, which is now the
default; `--ex3-i4-mode` selected experimental `EX` type 3 semantics, which now
solve as a left-hand elliptic plane wave regardless. Neither changes any result;
they exist so older scripts keep running.

### Minimal deck for a 14.2 MHz half-wave dipole

```
GW 1 51 0 0 -5.282 0 0 5.282 0.001
GE
EX 0 1 26 0 1.0 0.0
FR 0 1 0 0 14.2 0.0
EN
```

---

## Test Rigs

The `scripts/` directory provides benchmark and validation rigs for CI gates,
remote execution, regression tracking, and documentation hygiene.

### Local benchmark matrix

```bash
scripts/run-benchmark-matrix.sh [output.json]
```

Runs a 3×3×3 matrix (deck × solver × exec-mode) with configurable repeats.
Writes a JSON artifact with per-run `elapsed_ms` and per-combination summary.

**Environment overrides**:

| Variable | Default |
|----------|---------|
| `FNEC_BINARY` | `./target/release/fnec` |
| `FNEC_BENCH_DECKS` | `corpus/dipole-freesp-51seg.nec corpus/dipole-ground-51seg.nec` |
| `FNEC_BENCH_SOLVERS` | `hallen pulse` |
| `FNEC_BENCH_RUNS` | `3` |
| `FNEC_BENCH_MODES` | `cpu-single cpu-multi gpu` |

### Remote SSH benchmark

```bash
scripts/pi-remote-benchmark.sh user@host
```

Syncs the workspace to a remote Linux host, builds a debug fnec
(`cargo build -q -p nec-cli`, run as `target/debug/fnec`), and runs a
configurable benchmark sweep. Results are written as CSV in `tmp/`.

Exit status (FND-465): `0` every run solved; `2` the CSV (and the history, if
set) is written and some runs failed: they are in it as `status=fail`, the
summary counts them per deck, solver and scenario (`failed=N`, a key whose
runs all failed listed with `n/a` averages), and an `error:` line says how
many; `1` refused or not completed: an empty deck, solver or scenario list,
an unknown scenario (refused before the sync), a failed sync, toolchain check
or remote run, no rows, malformed rows, a history helper missing (refused
before the sync, FND-474), or a history append that did not complete. Before
it, a run with failed runs exited 0, and its summary listed ok runs only.

One row is one fnec run, timed from outside, so it describes one frequency
point: the remote form takes single-frequency decks only (FND-462). A run that
printed more than one `diag:` line solved a sweep; its row is `status=fail`
with the per-point fields (`diag_mode`, `pulse_rhs`, `freq_mhz`, residuals)
blank, whatever fnec's own status, an `error:` line names the deck and the
point count once per deck, solver and scenario, and that combination's
remaining repeats are skipped. Before it the row kept the first point's mode
and frequency, so a fallback at a later point was invisible to
`--fail-on-mode-drift`. Benchmark a sweep locally (`fnec --bench-csv`).

**Key env overrides**: `FNEC_BENCH_DECKS`, `FNEC_BENCH_SOLVERS`,
`FNEC_BENCH_EXECS`, `FNEC_BENCH_RUNS`, `FNEC_BENCH_HISTORY`.

```bash
# Append results automatically to a persistent history CSV
FNEC_BENCH_HISTORY="benchmarks/pi-benchmark-history.csv" \
  scripts/pi-remote-benchmark.sh user@host
```

### Compare two benchmark CSVs

```bash
scripts/pi-benchmark-compare.sh base.csv candidate.csv
scripts/pi-benchmark-compare.sh --max-delta-pct 10 base.csv candidate.csv
scripts/pi-benchmark-compare.sh --gpu-vs-cpu-max-pct 25 candidate.csv
```

Prints per-deck per-solver deltas for timing and residual diagnostics.
The `--max-delta-pct` gate fails if candidate timing regresses beyond the
threshold. The `--gpu-vs-cpu-max-pct` single-file form compares GPU vs CPU
rows within one CSV (PH5-CHK-005 G5 gate). Exit 2 is a violation; exit 3
means nothing was compared (an empty CSV, or no `ok` row pair), which is not a
pass (FND-351). A row whose status is not `ok` is not averaged, but it is
counted (FND-463): a (deck, solver, exec) with such a row on either side is
named on stderr (`base_failed=N cand_failed=M`), as a warning in a plain
report and as a violation (exit 2) under `--max-delta-pct` or
`--fail-on-mode-drift`, since a gate over the surviving runs is not the gate
asked for. In the G5 form a non-`ok` `gpu` or `cpu-single` row, or a non-`ok`
`cpu` row where `cpu` is the baseline, always fails. G5 also fails (exit 2,
FND-476) when the `gpu` rows and the baseline's (`cpu-single`, else `cpu`) of a
(deck, solver) cover different frequency points (`point-set violation`, with
both point counts and up to five points on each side only), or when either
side holds unequal `ok`-row counts across its points (`uneven points
violation`): the averages would be over different points, so they are never
averaged around. A side whose rows carry no `freq_mhz` is one point and skips
the point-set check; evenness still applies. The report row is printed as for
any G5 violation, followed by one `note:` naming the possible causes: an
`--exec hybrid` file (its GPU lane takes points by a race), `gpu(cpu-fallback)`
points (G5 reads only `gpu`, `cpu-single` and `cpu` rows), or runs over
different `FR` ranges. For G5, put separate `--exec gpu` and `--exec cpu` runs
of the same decks in one file (a header repeated mid-file is accepted). Since
FND-478 a local record says the run's schedule (`run_exec`), and every reader
keys a row whose `run_exec` is `hybrid` as `exec=hybrid`, the key a remote
hybrid row has, not by the device a race gave the point. G5 reads no hybrid
row (a hybrid run solves on both devices at once, so it is neither side); a
(deck, solver) that has hybrid rows and lacks a `gpu` or a CPU side gets a
`note:` saying so. A local file from before FND-478 (no `run_exec` column)
cannot tell a hybrid run from separate gpu and cpu runs: two hybrid runs whose
lanes took complementary points pass the checks above, so G5 adds a `note:`
for such a file. Two hybrid files compare on one `hybrid` key per (deck,
solver), every point on both sides. Its average is a throughput proxy, not the
sweep's wall time: the lanes pull points from one counter and each is busy for
the whole sweep, so the per-point times sum to about lanes × wall time,
whichever lane took which point. It holds while both runs had the same lanes;
a lane that fell back to the CPU retired (one fewer lane), and compare, summary and
history `append` say so in a `warning:` naming the deck and solver, and the lane's first point
includes the device start-up. Under `--max-delta-pct` a hybrid baseline from
before FND-478 (`gpu` and `cpu` keys) against a new one (`hybrid`) shares no
key and fails (`no ok rows violation`, exit 2): re-run the baseline. A history without an `elapsed_form` column is
refused by G5 (exit 1, FND-479), as by `--max-delta-pct`. A violation (2) wins
over nothing compared (3). A local `fnec --bench` file writes a `fail` row for a
frequency point that did not solve (FND-467; before it, none), so that is
counted; a run that failed before its points were solved writes no row and
shows only as absent rows, and `--max-delta-pct` fails such rows (FND-464): a key with
`ok` rows on one side only, a frequency point on one side only, or a side
whose points hold unequal `ok`-row counts (a point that lost a run, which
skews the per-row average) is a violation, each side checked against itself
so `--runs` may differ; a plain report warns. A side with no `ok` row reports
`avg_ms`, `delta_ms` and `delta_pct` as `n/a`, not `0.000` / `-100.00%`.
Exit 1 is a usage error or a file that is missing or not valid
CSV: a record whose field count differs from its header's is refused whole.
The CSV is read quote-aware and the report is written as CSV, so a deck name
holding a comma or a quote survives; the scripts need `python3` (FND-443).

Columns are found by name in each file's header, so a file from
`fnec --bench-csv`, from `pi-remote-benchmark.sh` or from
`pi-benchmark-history.sh` is read alike; a header without `deck`, `solver`,
`status` or `elapsed_ms` is refused (exit 1). A file without an exec column
reads as `cpu`, one without a residual column as `n/a`. `elapsed_ms` means
fnec's per-point solve time in a local file and the whole run's wall clock in
a remote one, so two files of different forms are reported with a warning and
`--max-delta-pct` between them is refused (exit 1). A history is the form its
`elapsed_form` column names (`point`: local, `run`: remote); one whose rows
carry both is refused (exit 1) by compare in either form and by the summary
(FND-454). A history written before FND-454 has no `elapsed_form` and equals
no form, another such history included: compared with a warning, and refused
under `--max-delta-pct`. `--fail-on-mode-drift`
refuses a file with no `diag_mode` column and compares the mode per
frequency point (`freq_mhz`; a file without that column is one point per key),
since the solver picks it per point: a `--solver sinusoidal` sweep that falls
back to Hallén at some frequencies holds two modes in one key and still
matches itself. It fails (exit 2) a point whose mode differs between the two
sides, is unknown on either side (an `ok` row with an empty `diag_mode`,
FND-450), is mixed (the point's own rows disagree), or is on one side only, as
is a key on one side only (`missing`, FND-457); the violation line names the
point. The report's `base_mode` and `cand_mode` stay the key's, so a sweep
shows `mixed` there.
It checks `pulse_rhs` per key, and also fails a key whose rows disagree
on it ("mixed"): a file without a `pulse_rhs` column is refused, and a
`fnec --hosts` file, whose rows say `unknown`, fails every key (FND-453). The
report carries `base_pulse_rhs` and `cand_pulse_rhs` (25 columns).

A file whose rows name more than one `target` is refused (exit 1) unless
`--target NAME` selects one; it applies to both files, to the single-file G5
form and to `pi-benchmark-summary.sh`. A file with no `target` column counts as
one target. Base and candidate naming different targets are compared, with a
warning that the timings compare two machines. The target is a label, the ssh
string or the host's `$HOSTNAME` (`unknown` where that is not exported), not a
machine identity: one machine under two names is two targets, and two machines
both labelled `unknown` raise no warning (FND-452).

### Summarise a benchmark CSV

```bash
scripts/pi-benchmark-summary.sh results.csv
```

Prints average elapsed_ms grouped by (deck, solver, exec_mode) over the ok
runs, with `runs=N` (ok) and `failed=N` (status other than ok) per key, a key
whose runs all failed listed with `n/a`; unique `diag_mode` counts; the ok
sinusoidal rows that fell back to another mode; and `sin_rel_res` and
`diag_spread` min/max. A history whose rows carry both `elapsed_form` values
is refused (exit 1, FND-454). Before FND-473 a failed run was dropped without a
word, and a key whose runs all failed was missing.

### Benchmark history tracking

```bash
# Append a new snapshot
scripts/pi-benchmark-history.sh append results.csv benchmarks/pi-benchmark-history.csv

# Summarise long-term trend per (deck, solver, exec_mode, target)
scripts/pi-benchmark-history.sh trend benchmarks/pi-benchmark-history.csv
```

`append` takes a remote CSV (`pi-remote-benchmark.sh`) or a local one
(`fnec --bench-csv`, with or without the `bench_csv:` line prefix its stderr
carries; before FND-477 the prefixed file was refused, against the help), with
or without the local form's last column `run_exec` (FND-478). A local row whose
`run_exec` is `hybrid` goes into the history with `exec_mode` `hybrid`, the key
a remote hybrid row has, rather than the device a race gave the point, so
`trend` keeps a hybrid run as one trend; a row whose device is
`gpu(cpu-fallback)` there is warned about (its lane retired). The history's
header does not change. Each
history row ends in `elapsed_form`, what its `elapsed_ms` timed (FND-454):
`point` for a local file (fnec's solve time of one frequency point), `run` for
a remote one (the wall clock of a whole run). A history holds one form:
`append` refuses a file of the other form (exit 1, the history untouched), and
`trend` refuses a history whose rows carry both, so keep one history per form.
Before FND-454 both went into one history and `trend` averaged them together.
A history written before then has no `elapsed_form` column; `append` and
`trend` refuse it, since nothing in its rows tells the forms apart. If you
know which form it holds, add the column with that value on every row:

```bash
sed '1s/$/,elapsed_form/; 2,$s/$/,run/' old-history.csv > history.csv
```

The trend command shows `snapshots`, `first_avg_ms`, `latest_avg_ms`,
`delta_pct`, `latest_timestamp_utc`, `latest_git_sha`, `latest_source_csv`,
`first_failed`, `latest_failed` and `elapsed_form`. A snapshot is one appended CSV at one git
sha; its average is over its ok runs and its failed runs are counted. The
latest snapshot is the latest even when all its runs failed (`latest_avg_ms`
`n/a`, its sha and source named); `first_avg_ms` is the earliest snapshot
with an ok run. Before FND-473 a snapshot whose runs all failed was dropped,
and the latest columns named an older one. Both commands exit 0 whatever the
runs did: they report a record, the run that failed already said so.

### JSON regression gate

```bash
scripts/benchmark-compare-json.sh baseline.json candidate.json
scripts/benchmark-compare-json.sh --gates-file .benchmark-gates.toml base.json cand.json
```

Compares two JSON artifacts (produced by `run-benchmark-matrix.sh`) against
configurable TOML thresholds. Exit code 0 = all gates passed.

### Regression gate self-test

```bash
scripts/test-benchmark-gate.sh
```

Injects a synthetic regression and verifies that `benchmark-compare-json.sh`
correctly fires. Exit code 0 = gate logic works.

### Remote workspace test

```bash
scripts/pi-remote-workspace-check.sh user@host
```

Syncs the workspace to a remote host and runs `cargo test --workspace` there.
Requires SSH and rsync.

**Overrides**: `FNEC_TEST_COMMAND` (default: `cargo test --workspace`),
`FNEC_BOOTSTRAP_RUST` (default: 1).

### Version-bump documentation check

```bash
scripts/check-version-bump-docs.sh <base-ref> <head-ref>
```

Verifies that a version bump in `Cargo.toml` is accompanied by updates to
`docs/changelog.md`, `docs/releasenotes.md`, and `SBOM.spdx.json`.

### Documentation frontmatter validation

```bash
scripts/validate-doc-frontmatter.sh
```

Validates that every `docs/*.md` file has correct frontmatter
(`project`, `doc`, `status`, `last_updated`) and that `doc` matches the
file path.

### Documentation last-updated stamping

```bash
scripts/stamp-doc-last-updated.sh --from-git-diff <base-ref> <head-ref>
```

Updates `last_updated` to today's UTC date in all docs changed between
two git refs.

## Supported NEC cards

For the full card support matrix including field mappings and per-type details, see [docs/card-support-matrix.md](card-support-matrix.md). Which NEC-4 cards and features fnec supports, and which it defers, is in [docs/nec4-support.md](nec4-support.md).

Quick reference:

| Card | Support | Notes |
|------|---------|-------|
| GW | Full | Wire segment geometry definition. Wires are joined where segment ends meet (within a thousandth of a segment) and nowhere else, as in NEC-2. Wires nearer than their radii without a joint there, for example one ending on the middle of another's segment, are solved as not connected and named in a warning (FND-534); wires that cross exactly are refused, and so is a wire that never leaves another's radii where the two run side by side (FND-250, FND-537). A feed, port or lumped load on a segment inside another wire, or beside its own image in perfect ground, is named in a warning (FND-540). An end above the ground but nearer to it than its radius is an open end, and is named too (FND-539) |
| GE | Full | Geometry end; `GE 1` joins wire ends on the ground plane to their images, `GE 0`/`-1` leaves them open. The ground itself is the last `GN` card's; `GE 1` without one is refused (FND-241), and so is a wire on the ground without `GE 1` (FND-242) — see the card matrix |
| GM | Full | Geometry move: rotate/translate in place, or append transformed copies |
| GR | Full | Geometry repeat as NEC-2 reads it: `GR I1 I2` = `I2` occurrences in all, 360°/`I2` apart about z (e.g. `GR 1 4` for four radials from one). A third field other than 0 or 360/`I2` is refused: it is fnec's pre-0.23 reading (FND-247) |
| GS | Full | Scale the structure: every segment defined so far, ends and radius, by `F1` (e.g. `GS 0 0 0.3048` for a deck in feet); wires after it are not scaled |
| GX | Full | Reflect the structure in the planes `I2`'s digits `XYZ` select (e.g. `GX 0 001` makes a dipole from its upper half); copies tagged `tag + I1`, doubling per plane |
| GA | Partial | A wire arc (nec2c's `arc`), on the default solver as on `--solver mpie`. Each segment is a straight run of its own and is solved in three pieces, so `--hallen-basis pulse` is slow on a long one: 9 s at 160 segments, where the default takes 0.7 s |
| GH | Partial | A helix or spiral (nec2c's `helix`), read as NEC-2 / nec2c reads it; solved as `GA`. Turns under three wire diameters apart get a warning: no solver here, nor nec2c, models the charge and current that gather on the facing sides of such turns. The capacitance between turns reads about 30 % low at 1.2 diameters, 12 % at 1.6 and 3 % at 3; on a coil of 10 turns the self-resonance read 10, 3.5 and 1 % high and the inductance up to 4 % high. Neither solver is the better one there, and that nec2c is nearer the MPIE shows only that both take the same formula between wires (FND-589) |
| GC | Full | The taper of the `GW` directly before it, whose radius is 0: `GC 0 0 RDEL RAD1 RAD2`, each segment `RDEL` times the one before, radii geometric from `RAD1` to `RAD2`, as nec2c's `wire` builds it. Both solvers take each segment's radius; the Hallén solve takes the taper as one wire a segment, each step a joint, and warns that no trusted reference value exists for radius steps (FND-504). A segment tapered under 2 radii (or 3 µm) is refused |
| GN type −1 | Full | Explicit free space (same as omitting `GN`) |
| GN type 0 | Partial | Finite ground, solved as `GN 2`: with the surface wave (FND-526), so not NEC-2's reflection-coefficient result. `--ground-solver rcm` and `--hallen-basis pulse` take one normal-incidence reflection coefficient on the image, accurate for heights ≥ ~0.2 λ, and warn below 0.1 λ |
| GN type 1 | Full | Perfect-conductor (PEC) image method; ground-mounted wires (monopoles) solved by explicit images on `--solver hallen` (FND-082) — with voltage or current sources, loads, `TL`/`NT` networks and plane waves |
| GN type 2 | Partial | Finite ground with its Sommerfeld surface wave in the solve, any wires clear of the ground (FND-526); `--solver mpie` is a second, independent way to it |
| GN fields | — | Read by position, `GN I1 I2 I3 I4 F1 F2 F3 F4 F5 F6` (FND-283). A radial-wire screen (`I2` ≠ 0) over `GN 0` or `GN 2` is refused — nec2c's currents change with it and fnec does not model one; over `GN 1`/`GN -1` it is ignored with a warning, as nec2c ignores it. A finite `GN 0` or `GN 2` with F1 = F2 = 0 names no medium, and takes average ground (ε_r 13, σ 0.005 S/m) with a warning, where nec2c computes NAN; `--output-format nec2d` prints the same medium the solve uses (FND-338). `I3`/`I4` (never read by NEC-2) and a second medium in `F3`–`F6` (read only by `RP` modes 2/3/5/6) are ignored with a warning |
| EX type 0 | Full | Applied-field voltage-gap source, on every solver path. I4's units digit 1 prints the input impedance over a sweep, normalized to F3 (`INPUT_IMPEDANCE`, FND-309); 2–9 are refused |
| EX type 1 | Partial | Incident plane wave, linear polarization — solves on `--solver hallen` (receiving antenna → induced currents, no feedpoint), in both Hallén bases (the default, `linear`: junctions, loops and radius steps included, which rest on identity tests under a wave), including degree-2 junctioned geometry, and degree-3+ junctions and closed loops on the section graph (FND-162 stage 5; loads included, FND-197); in free space and over perfect or finite ground, with the ground-reflected wave (FND-170; in the default basis the surface wave is in the solve too, FND-563), including wires touching perfect ground — from below the ground plane refused. `--solver pulse` fails fast |
| EX type 2 | Partial | Incident plane wave, right-hand elliptic; solves on `--solver hallen` via the complex polarization vector |
| EX type 3 | Partial | Incident plane wave, left-hand elliptic (type 2 with opposite handedness). The legacy `--ex3-i4-mode` flag is an obsolete no-op |
| EX type 4 | Partial | Current source — solves on `--solver hallen`, forcing the specified current and reporting `Z = V/i0`; degree-2 junctions included, and degree-3+ junctions and loops on the section graph (the unit-gap solve scaled to `i0`, FND-162 stage 5) |
| EX type 5 | Partial | Voltage source (current-slope discontinuity) — solves as a voltage source, same result as type 0, with a warning that says so (once per deck, FND-339). NEC's current-slope source is not modelled, and nec2c's own EX 5 differs from its EX 0 by an amount that depends on the mesh: R +7.7 % at 21 segments, +19 % at 401 (half-wave dipole), so no fixed bound is quoted |
| FR | Full | `FR I1 I2 I3 I4 F1 F2`, read by position: the frequency is `F1`, the fifth field (`FR 0 1 0 0 14.2 0`); every step solved. fnec's old 4-field shorthand `FR 0 1 14.2 0` is refused with that rewrite (FND-287) |
| RP | Partial | `RP 0 NTH NPH XNDA θ0 φ0 Δθ Δφ`, read by position (FND-284): the far-field pattern. `XNDA` digits as nec2c splits them (FND-298): `N` (hundreds) adds `NORMALIZED_PATTERN`, `D` (tens) reports directive gain, `A` (units) adds `AVERAGE_POWER_GAIN`, `X` (thousands) picks column labels only. Modes 1–6 (fields near the ground, cliffs, radial screens) are refused (FND-285), and so is a real XNDA, fnec's retired 7-field form `RP 0 37 73 0.0 0.0 5.0 5.0` — write `RP 0 37 73 0 0.0 0.0 5.0 5.0` |
| NE / NH | Partial | Near electric / magnetic field, rectangular (`I1=0`) and spherical (`I1=1`) grids; emits `NEAR_FIELD` / `NEAR_H_FIELD`. Good to a few percent close to the wires too (FND-558). Over PEC ground the images are included, and over a finite ground the reflected field (FND-562) |
| LD type 0–5 | Full | Lumped series and parallel RLC (types 0, 1), series and parallel RLC per metre of segment (2, 3, FND-280), a lumped impedance (4) and wire conductivity (5). Tag 0 makes the segment fields absolute segment numbers, as NEC-2 reads them (FND-282); a negative type is refused (FND-292). Arbitrary rational `Z(s)` loads come from `--loads-config` |
| TL | Partial | NEC-2 layout `TL I1 I2 I3 I4 F1 F2 F3 F4 F5 F6 [F7] [F8]`, solved as a two-port network across the port gaps (see below). fnec's retired `… NSEG TYPE Z0 LEN [VF]` layout is refused with the NEC-2 rewrite in the error |
| PT | Partial | Print control as NEC-2 reads it (FND-299): `I1 ≤ −1` suppresses current output; `I3 = 0` prints all whatever `I1`/`I2`; a range prints segments `I3..I4` of tag `I2`, or absolute segments `I3..I4` when `I2` is 0 (FND-282); `I1 = 1..3` print the same rows with a warning. Last `PT` wins |
| NT | Partial | Two-port network (Y11 Y12 Y22) solved across the port gaps in parallel, as in NEC-2; `--solver hallen` with voltage sources only. Read by position like every card (a missing field is zero, as nec2c reads it). Unusable cards are errors, not warnings |
| CM / CE | Full | Comment cards; preserved in parse, ignored at runtime |
| EN | Full | Terminates parse |
| XQ, EK, KH, CP, PQ, PL, WG, GD | Warning | Cannot change the solved problem: skipped with one warning saying why (`XQ`: fnec runs once, at the last `FR`) |
| GF, SP, SM, SC, NX, SY | Refused | Would change the antenna, so the deck is refused naming the card (FND-236); for `SY` use `$NAME` templates with `--vars` |
| Other | Refused | A card fnec does not know is refused, as nec2c refuses it. A line beginning with `#` or a space is a comment, as nec2c reads it — so an indented card is skipped, with a warning naming it; a tab-led line is refused; a line starting with `'` is a comment (FND-329, see [Line conventions](card-support-matrix.md#line-conventions)); commas separate fields (FND-237). See [card-support-matrix.md](card-support-matrix.md#cards-fnec-does-not-model) |

### Load (LD) card support

The LD card applies impedance loads to antenna segments. Supported types:

| Type | Description | Fields |
|------|-------------|--------|
| 0 | Series RLC (lumped) | F1 = R (Ω), F2 = L (H), F3 = C (F) |
| 1 | Parallel RLC (lumped) | F1 = R (Ω), F2 = L (H), F3 = C (F) |
| 2 | Series RLC per metre (distributed) | F1 = R (Ω/m), F2 = L (H/m), F3 = C (F/m), each times the segment length (FND-280) |
| 3 | Parallel RLC per metre (distributed) | F1 = R (Ω/m), F2 = L (H/m), F3 = C (F/m), each times the segment length (FND-280) |
| 4 | Series impedance Z = R + jX | F1 = R (Ω), F2 = X (Ω) |
| 5 | Wire conductivity (distributed) | F1 = σ (S/m). The exact internal impedance of a round wire, as NEC-2D prints it; nec2c prints the surface-impedance limit at every σ, which agrees only while the skin depth is well under the wire radius (copper; below ~50 kHz for 1 mm copper it does not, FND-347) |

Example: `LD 4 1 26 26 50.0 -100.0` applies a 50 − j100 Ω load to tag 1, segment 26 (F2 is the reactance as a plain number; `-j100.0` is refused: `LD field 6: cannot parse '-j100.0'`).

### Transmission line (TL) and network (NT) card support

**TL field mapping** (NEC-2 layout: `TL I1 I2 I3 I4 F1 F2 F3 F4 F5 F6 [F7] [F8]`):
- I1, I2: tag and segment of end 1; I3, I4: tag and segment of end 2. Segment `0` is fnec shorthand for the tag's centre segment (the lower centre for an even segment count), with a note
- F1: characteristic impedance Z₀ (Ω). Negative = crossed line (180° reversal; negates Y12)
- F2: line length (m). Zero or negative = the straight-line distance between the two segment centres (NEC-2 semantics)
- F3, F4: shunt admittance at end 1, real and imaginary (S); F5, F6: shunt admittance at end 2 (S)
- F7 (fnec extension): velocity factor, default 1
- F8 (fnec extension): total matched-line loss in dB, default 0 (lossless)

Missing trailing fields default to 0 as in NEC, except F7 (default 1). Example: `TL 1 26 2 26 50.0 0.1` is a 50 Ω, 0.1 m lossless line between segment 26 of tags 1 and 2.

**Retired layout.** fnec's old `TL t1 s1 t2 s2 NSEG TYPE Z0 LEN [VF]` is refused at parse time, and the error gives the NEC-2 rewrite: `TL 1 26 2 26 1 0 50.0 0.1 1.0` → `TL 1 26 2 26 50.0 0.1`; a lossy `TYPE=1` card with F3 = loss dB → `… 0 0 0 0 1 <loss>`; a non-1 velocity factor → `… 0 0 0 0 <vf>`. A card is taken to be the old layout when it has ≥ 8 fields, field 5 is a bare integer ≤ 16 and field 6 is exactly `0` or `1`; a genuine NEC-2 card of that shape is refused too, and the message says to write Z₀ with a decimal point (`50.0`).

**Model.** TL and NT are two-port networks connected **across the port segments' gaps, in parallel** (NEC-2's model). The port voltage is the gap voltage; at an undriven port the network enforces KCL; at a driven port the source sits in parallel with the network, and the source current (segment current + network branch) is what the input impedance and power use — the `CURRENTS` table and far field use the wire current, as nec2c does. A TL's Y-parameters are Y11 = Y22 = coth(γℓ)/Z0, Y12 = −csch(γℓ)/Z0 with γℓ = αℓ + j·kℓ/vf, plus the shunt admittances on Y11/Y22; an NT gives Y11, Y12, Y22 directly. Several networks at one port add; both ports on one segment act as a one-port Y11+Y22+2·Y12. A zero-admittance NT is not "no network": it opens the wire at its ports, as in NEC.

Validated against nec2c: `TL 1 26 2 26 50.0 0.1` across two λ/2 dipoles 1 m apart, fed on wire 1 at 14.2 MHz → fnec 84.05+j28.65 Ω, nec2c 84.826+j31.131 Ω.

**Refused (errors, not warnings):** an unusable TL/NT card (missing segment, fewer than 10 NT fields, non-numeric field, Z₀ = 0, velocity factor ≤ 0, loss < 0, electrical length a multiple of λ/2); a network with a non-Hallén solver ("supported on --solver hallen only"; MPIE also rejects TL/NT); a network with a plane-wave or current-source drive (voltage/delta-gap sources only). A port on a segment more than one `EX` card drives (FND-305): nec2c prices the network from the first card's voltage and drives the structure with the last, so its answer mixes two drives and there is no reference to solve against — put one `EX` card on the segment. The GPU-resident path declines any deck with TL/NT, which then solves on the CPU.

## Notes

- Multi-source decks (multiple `EX` cards) are supported; one output line per source.
- The Hallén solver handles collinear, bent, and degree-2 junctioned geometry, and degree-3+ (T/Y) junctions and closed loops on its section graph when the deck is in scope (voltage or current sources, lumped loads and `TL`/`NT` networks allowed, perfect-ground contact through the image problem — see `hallen` above). A straight run one segment long is solved in three pieces (FND-504), with a warning in the `pulse` basis. Only a run under 3 µm stays whole: a junction or loop with one is *refused* (FND-251), naming the run and `--solver mpie` where the MPIE takes the deck; a bent conductor with one is refused in the default basis, and in `pulse` solves with a caveat that none of its bends is modelled. `--allow-noncollinear-hallen` and `--ex3-i4-mode` are obsolete no-ops kept for backward compatibility.
- `EX` type 0 is implemented on every solver path. Types 1–5 solve on `--solver hallen`; the plane-wave types (1, 2, 3) produce induced currents for a receiving antenna rather than a feedpoint impedance. See the card table above for the per-type geometry limits.
- `--exec cpu` and `--exec hybrid` solve FR points in parallel and keep the report in frequency order. Per-point warnings on stderr are whole lines but arrive in completion order; each `diag:` line names its `freq_mhz`. `RAYON_NUM_THREADS=1` restores a sequential sweep and one-thread kernels inside each point. A point's own kernels (the fill and the LU, from 128 segments, FND-404) share the pool with the sweep's points: a thread waiting on one may work on another point meanwhile, so a point's printed time (`--bench`, the NEC-2D `FILL=` line) is wall time and can include work done for another point, not the point's CPU time. Each point in flight holds its own matrices — up to about 7 × 16·N² bytes for N segments (measured per solver, re-measured 2026-12-06 with the threaded kernels and unchanged; the sinusoidal solver is the heaviest) — so the points in flight are also bounded by memory (FND-187): half of what the host and the process's cgroup leave available (Linux), which can cap `RAYON_NUM_THREADS` too. When it does, an `info:` line says how many points run at a time and why. `FNEC_SWEEP_MEMORY_BUDGET_MB` sets the budget explicitly in whole megabytes (a large value lifts it; `0` solves one point at a time); a value that is not a whole number, or not Unicode, is warned about and the sweep is budgeted as if the variable were unset (FND-437); a single-point run and `--exec gpu` are not budgeted in flight. A sweep is also printed a batch at a time (FND-332): it solves as many frequencies as the budget leaves room for beside the points in flight (at least the points in flight), prints them in frequency order, drops their tables and goes on, so its memory does not grow with the number of frequencies. `--output-format nec2d` still builds one report and is capped instead (above). The lines that need every point (the device count, the surface-wave note, the residual and negative-resistance caveats) are printed after the last point. A run that dies part way (an allocation failure, a panic, a closed pipe) leaves the blocks already printed on stdout and no closing `SWEEP_POINTS` section, with a non-zero status: check the status before trusting a short sweep. Independently of the sweep, the observation points of all the deck's `RP`, `NE` and `NH` cards together are limited to 1 000 000 per frequency (each card is limited to the same number), because every frequency point builds all their tables at once (FND-332); a deck over the limit is refused before solving.
- **Without `--exec`, a run in the default basis solves on the CPU** (`info: exec auto: selected_exec=cpu (the default basis `linear` runs on the CPU)`; FND-504). **With `--hallen-basis pulse` the deck picks the CPU or the GPU.** A free-space, voltage-driven Hallén deck that stamps nothing into the matrix at any run frequency — no `TL`/`NT` network, no Laplace load, no `LD` with a non-zero value (an `LD` that stamps zero is no load, FND-297 a) — on the plain basis (no bend, junction or loop), goes to the GPU when it solves at least **this host's crossover** in segments (its own plus two per free wire end), measured by `fnec calibrate` (below), when the calibration was measured on this host's GPU, driver and CPU. **Without a calibration the pick is the CPU**, and the `info:` line says to run `fnec calibrate`: the crossover is the device's start-up and per-point cost against the CPU's N³ solve, so it belongs to the card, its driver and the CPU beside it — on the project's RTX 2080 Ti beside a Ryzen 9 3900X it is about 600 segments, on a GTX 1080 Ti it was about 500, and on an integrated GPU the device may never win. A wrong threshold only costs time; an unmeasured one would be a guess. Everything else stays on the CPU, as do distributed (`--hosts`) runs: a worker is told `gpu` only when you pass it. An `--output-format nec2d` run is picked like any other; on the device its pattern runs on the CPU (see *NEC-2D output*). One `info: exec auto: selected_exec=… (reason)` line says what was picked and why. The device solve is f32, residual-checked and within 2 Ω of the CPU (measured ≤ 0.002 Ω on dipoles up to 3001 segments), so its trailing digits differ from a CPU run; `--exec cpu` gives the CPU's.
- The `exec=` field of each `diag:` line says what solved that point: `gpu` when the device did, `gpu(cpu-fallback)` when an `--exec gpu` point fell back (each fallback prints its reason). A GPU sweep ends with `info: k of M sweep points solved on the GPU`.
- **`--exec hybrid` runs a GPU lane beside the CPU pool.** One thread solves points on the GPU while every CPU worker solves points on the CPU, all taking the next point from one counter; each point's `exec=` says which (`gpu` or `cpu`), and the run ends with `k of M sweep points solved on the GPU`. `--exec hybrid` says nothing about a deck below the crossover (its lane is additive: it takes points the CPU pool would otherwise queue), and a sentence about a device point — the pattern fallback, a declined device solve — names the request (`--exec hybrid (GPU lane)`, `exec auto`, `--exec gpu`) rather than `--exec gpu` whatever you typed (FND-358). The lane opens for a deck the GPU solves when a hardware GPU is present and the system fits; otherwise one `info:` line says why and the run is CPU-only. If a GPU point comes back from the CPU (a lost device, FND-190), the lane stops and the rest runs on the CPU. **When it pays, measured** (GTX 1080 Ti, 24 threads): on long sweeps, points ≫ threads, by 9–13 % over the better of `cpu` and `gpu` (200 points: 401 segments 2.66 s against `cpu` 2.92 s; 601 segments 14.9 s against `gpu` 17.2 s). On a sweep with no more points than CPU threads it does **not**: every CPU worker takes a point at once and the GPU lane is starved — 24 points of 801 segments took 10.3 s against `gpu` 3.8 s. So the automatic pick never chooses it; it is for long sweeps near the CPU/GPU crossover. A scheduler that predicts each lane's per-point time would fix the short-sweep case and is not built.
