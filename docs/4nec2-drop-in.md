---
project: fnec-rust
doc: docs/4nec2-drop-in.md
status: living
last_updated: 2026-12-24
---

# fnec as 4nec2's kernel

4nec2 is a Windows front end for NEC-2. It does its solving by running an external kernel, `nec2dxs*.exe`, and reading the report that kernel writes. fnec can stand in for that kernel: 4nec2 stays as it is, and fnec solves (PAR-011).

## What has been tested, and what has not

This is a drop-in at an early evidence tier. Read this list before installing.

- **Tested:** 4nec2 V5.9.3 under **Wine 10.0** (win64 prefix) on Linux. Every deck type in `apps/nec-cli/tests/fixtures/par011/` that fnec prints was run through 4nec2's own *Generate* (`scripts/par011-wine-e2e.sh`), and 4nec2 read fnec's report each time:
  - a free-space dipole;
  - loads;
  - a perfect and a finite ground;
  - a frequency sweep;
  - two sources;
  - `GM`/`GX` symmetry;
  - a near field.
- **Not tested:** real Windows, and therefore Windows Defender and SmartScreen. The binary is **unsigned**.
- **64-bit Windows only.** 4nec2 itself is 32-bit, and starting a 64-bit kernel from it works under Wine's win64 prefix. There is no 32-bit build.
- **CPU only; on a large deck faster than a NEC-2 kernel from four threads, slower on one:** the kernel always runs fnec with `--exec cpu`; a calibrated default is not implemented: FND-357's device solve with a CPU pattern is in place, but the kernel stays on the CPU, because the Windows build has never opened a GPU device outside Wine and the digits would change with the graphics driver. The CPU route uses every thread since FND-404. Measured 2026-12-06 on a 32-thread Ryzen 9 9950X3D host shared with other jobs (load average 5 to 6; release build, median of five, a 1201-segment, 10.4 m dipole at 14.2 MHz, no pattern): the kernel route 0.224 s, 0.286 s with `RAYON_NUM_THREADS=4` and 0.896 s with `RAYON_NUM_THREADS=1`; nec2c 1.3.1 (a stand-in, **not** 4nec2's kernel) 0.60 s; `fnec --exec gpu` 0.41 s. With an `RP` card the kernel route takes 0.294 s (2.08 s on one thread). Before FND-404 the kernel route took 2.90 s, on one core whatever the thread count. The only 4nec2 measurement is the original finding's, on another host and a longer deck (`nec2dxs1K5.exe` under Wine 2.270 s against the kernel route's 12.893 s, 5.7×; the two decks' impedances are 79.7 + j46.6 Ω and 75.7 + j22.9 Ω, so they are different decks, not a changed answer). At 401 segments the finder measured 0.130 s against 0.169 s; that was not re-measured. Below a few hundred segments the difference is not noticeable.
- **fnec's answer, not NEC-2's.** The report has NEC-2's layout, but fnec solves it, with a Hallén formulation that differs from NEC-2's own. Its numbers differ from the old kernel's by fnec's discretisation; both converge to the same values as the mesh is refined. On a plain dipole its error is no larger than nec2c's on the same mesh (at 11 segments a half-wave 1.3 % of |Z| against 2.5 %). A line before `RUN TIME` names fnec as the solver and the Hallén basis it solved in.
- **The numbers changed with the default basis (FND-504, #827).** Up to v0.26.0 the kernel solved in the `pulse` basis; now it solves in `linear`, and its option line has no basis switch. For the old numbers run fnec yourself on the deck: `fnec --exec cpu --hallen-basis pulse --output-format nec2d NAME.inp`. A run too short for the new basis (one segment under 3 µm) is refused with that flag in the message.
- **Steps in wire radius** read differently from nec2c, by tens of percent at large steps, and there nec2c is wrong: see `docs/cli-guide.md`, "Steps in wire radius". 4nec2's own kernel was not tried on them.
- **A feed on a very short wire of one segment** between two bends reads very differently from NEC-2, while fnec's two formulations agree: on an inverted V at 14.2 MHz (21 segments a leg, 1 mm wire) fed on a 5 mm piece fnec reads 52.03 − j44.63 Ω, its MPIE solver 51.99 − j45.33 and nec2c 20.50 − j17.70; on a 0.1 m piece 52.29 − j42.00, 52.34 − j42.69 and 49.36 − j39.92.
- **What fnec cannot print yet is refused.** For those decks, 4nec2 shows "NEC error?", and F8 shows fnec's reason:
  - networks and transmission lines (`NT`, `TL`);
  - Sommerfeld ground (`GN 2`);
  - arcs, helices and tapers (`GA`, `GH`, `GC`);
  - excitations other than a voltage source;
  - more than one `FR` card;
  - several `RP`/`NE`/`XQ` runs;
  - see `docs/cli-guide.md` § *NEC-2D output* for the rest.
- **A deck name with a character outside ASCII is read in the Windows code page, as the old kernel reads it** (FND-438). 4nec2 writes the two names (`..\out\NAME.inp`, `.out`) in the active ANSI code page, and the old kernel opens them through the ANSI file API; fnec decodes them in that same code page, always, not UTF-8 first (some code-page names are also valid UTF-8 and would open another file). A byte sequence the code page does not define, or a NUL in a name, is refused and named. Text fnec itself writes into the output file stays ASCII, since 4nec2 reads that file in its code page: a failure names the input by its bytes (`ant\xe4.inp`), and a warning that quotes a name is escaped the same way. Verified under Wine 10 (code page 1252) only, feeding the kernel the names 4nec2 V5.9.3 wrote; never on Windows or with a double-byte code page.
- **A deck's own bytes are read as they stand, and a comment goes back to 4nec2 unchanged** (FND-489). The kernel runs fnec on the deck as `--exec cpu --output-format nec2d --deck-bytes`. Under `--deck-bytes` the deck is not decoded: a byte above 0x7F is carried through the solve and printed back as the same byte, so a `CM` line written in 4nec2's code page (`für` in CP 1252, or a double-byte character) reaches the `.out` as the deck held it, cut at 76 bytes as NEC-2 reads the card (A2,19A4). A message that quotes the deck's text shows such a byte as `\xNN`, as names are shown. Outside the kernel, `fnec deck.nec` still reads a deck as UTF-8 and refuses anything else. Measured 2026-12-16 under Wine (CP 1252), with 4nec2 V5.9.3's own `nec2dxs1K5.exe` as the reference: three decks — a CP-1252 `f\xfcr` comment, a 93-byte `CM` line of CP-1252 letters, and a comment that is not UTF-8 (`\x80\x81\xc3 \xff\xfe \xc3( \xa0\x85`) — give comment lines byte-identical to the old kernel's, blank padding included, and 4nec2 itself passes such a comment into the `.inp` unchanged. Not tried on Windows or under a double-byte code page.

## Build

```bash
scripts/build-windows-kernel.sh            # writes ~/.cache/fnec-windows-kernel/
```

The script cross-compiles fnec for `x86_64-pc-windows-gnu` in a rust container pinned by digest. It checks that the binary imports only DLLs every Windows 10+ install ships, and writes `fnec.exe` plus six copies under 4nec2's kernel names. `BUILD-INFO` records the image, the compiler, the linker and every file's sha256. The build is not yet byte-reproducible: two builds of one commit have differed.

Under SELinux (enforcing on Fedora) the container may not read or write a plain bind mount of your home, so the script never mounts the checkout: it copies the working tree (tracked and untracked files, with their own modification times) into `work.*` under the output directory, mounts that copy and its two caches (`target`, `cargo-home`) with `:Z`, and removes the copy when it exits. Only directories the script made are relabelled; your checkout keeps its label, and label separation is never turned off (FND-451). A `target` or `cargo-home` it did not make is refused: delete an older run's output directory once if the script says so. It takes the host-wide build lock.

## Install

4nec2 **chooses its kernel by segment count** (observed: decks of 9 to 84 segments ran `Nec2dXS1k5`, and a 2001-segment deck ran `Nec2dXS3k0`). So replace **all six** names. Replacing one would leave larger decks on the old kernel, silently.

1. Close 4nec2.
2. In 4nec2's `exe` folder, make a backup folder `backup-YYYYMMDD-HHMMSS` and copy the six `nec2dxs*.exe` into it. Record their sha256 there, for example in `MANIFEST.sha256`.
3. Copy the six files from the build output over the originals: `nec2dxs500.exe`, `nec2dxs1K5.exe`, `nec2dxs3k0.exe`, `nec2dxs5k0.exe`, `nec2dxs8k0.exe`, `nec2dxs11k.exe`.
4. Start 4nec2 and run a deck. The report's last lines name fnec (`SOLVED BY FNEC …`). The report is in `out\NAME.out`; F8 opens it in 4nec2.

## Roll back

1. Close 4nec2.
2. Copy the six originals back from the backup folder.
3. Check them against the recorded sha256 (`sha256sum -c MANIFEST.sha256` under Wine/Linux; `certutil -hashfile` on Windows).

`scripts/par011-wine-e2e.sh` does all of this itself: back up, install, run, check the reports, restore, verify. It refuses to start unless `exe\` holds 4nec2 V5.9.3's own six kernels (pinned sha256), so a leftover fnec is never backed up as an original, and a restore that does not verify says `KERNEL RESTORE FAILED` and exits 4. It drives 4nec2 by window title and F7, not by screen position, and names why a deck produced no output (FND-442).

## How it works

4nec2 writes the deck to `out\NAME.inp`, and the two paths to `exe\nec2d.tmp`. It then runs `4nec2.bat`, which runs the kernel with no arguments and `nec2d.tmp` on stdin. Started under one of those names with no arguments, fnec is the kernel (`fnec nec2d-kernel`):

1. It reads the two paths.
2. It solves the deck with `--output-format nec2d`.
3. It writes the report to the output file, ending in `RUN TIME`, which is how 4nec2 knows the run succeeded.

A deck fnec refuses or cannot read gets its reason written there instead, with no `RUN TIME`; 4nec2 then shows it as a NEC error. The full observed contract is in `docs/par011-dropin-evidence-memo.md`.

## Licence

fnec is GPL-3.0-only. A copy you pass on carries the same licence and must come with its source or a written offer of it; the source is this repository at the commit `BUILD-INFO` names.
