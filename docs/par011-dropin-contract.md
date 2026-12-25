---
project: fnec-rust
doc: docs/par011-dropin-contract.md
status: living
last_updated: 2026-12-24
---

# PAR-011 4nec2 Drop-In Contract

This document captures the current documentation contract for PAR-011:

- deterministic Windows install and rollback procedure for external-kernel replacement
- explicit binary-name matrix and intended segment-band mapping
- process-contract template for host-to-kernel invocation capture

This is a contract and evidence-capture spec only. It does not claim full drop-in parity.

## Binary-name matrix (contract)

| Binary name | Intended segment band |
|:------------|:----------------------|
| `nec2dxs500.exe` | up to 500 segments |
| `nec2dxs1K5.exe` | up to 1500 segments |
| `nec2dxs3k0.exe` | up to 3000 segments |
| `nec2dxs5k0.exe` | up to 5000 segments |
| `nec2dxs8k0.exe` | up to 8000 segments |
| `nec2dxs11k.exe` | up to 11000 segments |

## Windows install and rollback procedure (deterministic)

Assumptions:

- 4nec2 installation path has an `EXE` folder (default pattern: `C:\\4NEC2\\EXE`).
- Operator has write permission in the install folder.
- Replacement kernel executable is prepared and validated independently.

### Install/replace steps

1. Close 4nec2.
2. In the 4nec2 `EXE` folder, create a timestamped backup directory:
   - `backup-YYYYMMDD-HHMMSS`.
3. Copy each existing `nec2dxs*.exe` candidate into the backup directory.
4. Copy replacement executable(s) into the `EXE` folder using the exact target filename(s) from the matrix above.
5. Record a replacement manifest file in the backup directory:
   - target filename
   - replacement file SHA256
   - original file SHA256
   - timestamp
6. Start 4nec2 and select the intended `Nec2dXS*.exe` kernel in 4nec2 settings.
7. Run a known reference deck and capture run metadata (selected kernel filename, exit status, and output artifacts).

### Rollback steps

1. Close 4nec2.
2. Select the backup directory associated with the active replacement rollout.
3. Copy each original `nec2dxs*.exe` file from backup back into `EXE`, overwriting replacement files.
4. Reopen 4nec2 and reselect the previously used kernel setting if needed.
5. Run the same reference deck used in step 7 above and confirm behavior has returned to pre-replacement baseline.
6. Record rollback completion timestamp and operator note in the same manifest.

## Process-contract template (capture form)

Use this template when observing host (4nec2) to kernel-process behavior.

| Field | Captured value | Notes |
|:------|:---------------|:------|
| Host tool version | TBD | Example: 4nec2 version/build string |
| Kernel binary name | TBD | One of `nec2dxs*.exe` |
| Full command line (`argv`) | TBD | Include all flags and positional arguments |
| Working directory (`cwd`) | TBD | Record absolute path |
| Environment variables | TBD | Include only variables observed as relevant |
| stdin behavior | TBD | Whether stdin is used, and expected format |
| stdout behavior | TBD | Stream format and parse assumptions |
| stderr behavior | TBD | Diagnostic/error parse assumptions |
| Exit code success | TBD | Success code(s) expected by host |
| Exit code failure classes | TBD | Distinguish parse, runtime, timeout, IO |
| Timeout behavior | TBD | Host timeout threshold and handling |
| Input file side effects | TBD | Files read/created/updated |
| Output file side effects | TBD | Files produced and overwrite rules |

## Acceptance-test mapping (phase 0)

- `AT-PAR011-0001`: satisfied by matrix and evidence links in `docs/par011-dropin-evidence-memo.md`.
- `AT-PAR011-0002`: satisfied by deterministic install and rollback procedure in this document.
- `AT-PAR011-0003`: satisfied by process-contract template in this document.

## Phase 1 compatibility behavior specification

> **Superseded 2026-10-16 (P2b).** The filename-steered `--exec hybrid` default and its two warning classes are retired. Under a kernel name with no arguments, fnec is now 4nec2's kernel (`fnec nec2d-kernel`, `docs/cli-guide.md` § 4nec2 kernel mode); with a deck argument the same name is plain fnec, and no warning is printed. The text below records the scaffold as it was; the acceptance tests AT-PAR011-0101 and 0102 no longer describe the binary.

This section freezes the expected behavior of the current filename-steered compatibility scaffold. It documents the behavior that exists today; it does not claim full external-kernel parity.

### Execution-mode precedence rule

Precedence is strict:

1. An explicit `--exec <cpu|hybrid|gpu>` flag always wins.
2. If `--exec` is omitted and the drop-in profile is active, execution defaults to `hybrid`.
3. If `--exec` is omitted and the native profile is active, the normal startup auto-probe policy applies.

Implication:

- drop-in profile activation may change the default execution path
- drop-in profile activation must not override an explicit operator choice

### Warning and diagnostic contract

When the drop-in profile is active, stderr warning classes are fixed to two cases:

1. Steered-default case:
   - `warning: 4nec2 drop-in compatibility profile detected by binary name; default execution path steered to exec=hybrid`
2. Explicit-preserved case:
   - `warning: 4nec2 drop-in compatibility profile detected by binary name; preserving explicit --exec=<value>`

Diagnostic expectations:

- the warning is emitted on stderr, not stdout
- the normal `diag:` line's `exec=` says what solved each point: `exec=cpu`, `exec=gpu` when the device solved it, or `exec=gpu(cpu-fallback)` when it fell back — under the steered `hybrid` too, whose points run on the CPU pool or its GPU lane
- no additional drop-in-specific stdout markers are introduced in the current scaffold

### File side-effect and lifecycle constraints

Current scaffold expectation:

- filename steering changes only in-process execution-mode selection and emitted diagnostics
- it does not add new temporary files, cache files, manifests, or host-visible compatibility artifacts
- it does not alter the existing report-stream split: human/machine report content remains on stdout; warnings and benchmark/diagnostic records remain on stderr

Expected side-effect constraints for the current scaffold:

1. Input deck handling:
   - read the provided deck path only
   - do not rewrite the input deck in place
2. Output files:
   - no new compatibility-profile-specific output files are created
   - any future file-based compatibility layer must define overwrite rules explicitly before implementation
3. Cleanup:
   - no new temporary compatibility files implies no additional cleanup phase in the current scaffold
4. Existing-file behavior:
   - because no new drop-in-specific files are created, existing unrelated files in the working directory must remain untouched by profile activation alone

## Acceptance-test mapping (phase 1)

- `AT-PAR011-0101`: satisfied by the execution-mode precedence rule above.
- `AT-PAR011-0102`: satisfied by the fixed warning/diagnostic classes above.
- `AT-PAR011-0103`: satisfied by the file side-effect and lifecycle constraints above.

## Phase 2 validation and benchmark specification

This section defines the artifacts that future PAR-011 validation work must capture before any full compatibility claim is made.

### Compatibility fixture schema

Each fixture record must describe one observed host-to-kernel execution of a specific drop-in binary variant.

Required fields:

| Field | Type | Description |
|:------|:-----|:------------|
| `fixture_id` | string | Stable identifier, for example `par011-nec2dxs500-dipole-freesp-51seg-win10-001` |
| `captured_at_utc` | string | ISO-8601 UTC timestamp |
| `host_tool` | object | Host metadata: product name, version, build, platform |
| `kernel_binary` | object | Binary filename, SHA256, intended segment band |
| `deck` | object | Deck filename, SHA256, segment count band, working corpus/reference tag |
| `process` | object | `argv`, `cwd`, relevant environment variables, timeout threshold |
| `stdio_contract` | object | Captured stdout/stderr channel behavior summary |
| `exit_contract` | object | Expected and observed exit code classification |
| `file_effects` | object | Input/output/temp files read, written, overwritten, or deleted |
| `result_summary` | object | High-level outcome: success/failure class plus key produced artifacts |

Concrete example record:

```json
{
   "fixture_id": "par011-nec2dxs500-dipole-freesp-51seg-win10-001",
   "captured_at_utc": "2026-05-30T18:45:00Z",
   "host_tool": {
      "name": "4nec2",
      "version": "TBD",
      "platform": "Windows 10 x64"
   },
   "kernel_binary": {
      "filename": "nec2dxs500.exe",
      "sha256": "965fb451c44dfef421d4e901accce176383195741b2220bd15742610f34a9b4d",
      "segment_band": 500
   },
   "deck": {
      "filename": "dipole-freesp-51seg.nec",
      "sha256": "TBD",
      "segment_band": "<=500",
      "corpus_tag": "reference-dipole"
   },
   "process": {
      "argv": ["nec2dxs500.exe", "TBD"],
      "cwd": "C:\\4NEC2\\EXE",
      "timeout_seconds": "TBD"
   },
   "stdio_contract": {
      "stdout": "TBD",
      "stderr": "TBD"
   },
   "exit_contract": {
      "expected_success_code": "TBD",
      "observed_exit_code": "TBD"
   },
   "file_effects": {
      "inputs": ["TBD"],
      "outputs": ["TBD"],
      "temporary": ["TBD"]
   },
   "result_summary": {
      "status": "captured-template",
      "artifacts": ["TBD"]
   }
}
```

Fixture coverage requirements:

1. At least one fixture per binary variant in the matrix.
2. At least one successful run fixture and one representative failure-class fixture.
3. One fixture per distinct segment band actually exercised.

### Benchmark protocol

Benchmark objective:

- compare replacement-kernel throughput against the legacy single-thread external baseline on identical decks and environment conditions

Protocol requirements:

1. Compare like-for-like binary bands:
    - `nec2dxs500.exe` on decks within the 500-segment band
    - `nec2dxs1K5.exe` on decks within the 1500-segment band
    - `nec2dxs3k0.exe` on decks within the 3000-segment band
    - `nec2dxs5k0.exe` on decks within the 5000-segment band
    - `nec2dxs8k0.exe` on decks within the 8000-segment band
    - `nec2dxs11k.exe` on decks within the 11000-segment band
2. Use identical decks, host tool settings, working directory rules, and output paths for legacy-vs-replacement comparisons.
3. Record at least 5 runs per deck/binary pair and report median elapsed time.
4. Separate cold-cache notes from steady-state timing notes when filesystem caching cannot be controlled.
5. Record machine metadata for every benchmark set:
    - CPU model
    - core/thread count
    - RAM size
    - storage type
    - OS version/build
    - 4nec2 version/build
6. Record workload metadata for every benchmark set:
    - binary filename
    - deck filename and SHA256
    - segment count
    - solver mode or host run mode
    - timeout threshold

### Success criteria

Compatibility success criteria:

1. Fixture captures exist for every binary variant in scope.
2. Process contract fields (`argv`, `cwd`, stdio classes, exit codes) are filled with observed values, not `TBD` placeholders.
3. File side-effect captures are concrete enough to distinguish created, overwritten, and deleted artifacts.

Performance success criteria:

1. Replacement-kernel median elapsed time is reported against the legacy single-thread baseline for each exercised segment band.
2. Throughput claims must be phrased per band, not as one aggregate number across all binaries.
3. Any claim of improvement must cite the exact machine metadata and run count used.

## Acceptance-test mapping (phase 2)

- `AT-PAR011-0201`: satisfied by the fixture schema and concrete example record above.
- `AT-PAR011-0202`: satisfied by the benchmark protocol band and machine-metadata requirements above.
- `AT-PAR011-0203`: satisfied by the explicit compatibility and performance success criteria above.

## Remaining work boundary

The documentation-contract portion of PAR-011 is now complete. Remaining PAR-011 items are no longer contract-definition tasks; they require either:

1. external evidence capture on a real 4nec2/Windows setup, or
2. implementation work that changes runtime behavior beyond the current filename-steered scaffold

To avoid low-value documentation churn, future PAR-011 docs updates should be bundled with real evidence capture or implementation changes rather than shipped as stand-alone micro-PRs.

### External evidence capture bundle

The next evidence-oriented pass should capture the following in one run where practical:

1. side-by-side binary selection behavior in 4nec2 settings and whether selection is automatic or manual
2. observed `argv`, `cwd`, stdin/stdout/stderr, exit-code, and timeout behavior for at least one successful and one failing run
3. file side effects: inputs, outputs, temporary files, overwrite behavior, and cleanup rules
4. dependency surface: any DLL/runtime requirements plus loader/search-path assumptions
5. fixture records for each binary variant actually exercised
6. benchmark data against the legacy single-thread baseline with machine metadata attached

### Non-assumptions until evidence exists

Until the external capture bundle above is completed, the project should not assume:

- side-by-side kernel selection is automatic
- no runtime DLLs are required outside the observed package root (the bundled kernel imports only `KERNEL32.dll` and `msvcrt.dll`; Windows loader behaviour is unobserved)
- file side effects are limited to the current best-guess template (superseded under Wine: see the memo)
- timeout/exit semantics match the current fnec CLI contract (they do not: the kernel exits 0 on a deck error, and success is the output file's `RUN TIME` line; see the memo)
- throughput gains are uniform across all segment-band binaries

## Observed contract and implementation plan (2026-10-15)

The process contract, file effects, `.inp` preprocessing and the output 4nec2
accepts have now been observed with a real 4nec2 V5.9.3 under Wine. The results
are in `docs/par011-dropin-evidence-memo.md` § *Observed under Wine*, and the
fixture pairs are in `apps/nec-cli/tests/fixtures/par011/`. Three of those facts
decide the design:

- **The layout must be NEC-2D's.** 4nec2 rejects nec2c's valid output, so a drop-in
  must print the original Fortran NEC-2D layout. Every block 4nec2 reads must be
  present: structure, segmentation, the card echo, input parameters, currents,
  power budget, patterns and the final `RUN TIME` line.
- **Errors go into the output file.** The failure contract is the output text, not
  the exit code. A refusal writes its message and omits `RUN TIME`, and 4nec2 shows
  it to the user.
- **Free-text lines are tolerated** anywhere tested, so fnec's caveats and a banner
  naming fnec can be printed without breaking the parse.

Fable reviewed the plan. Three of its points shaped it: kernel mode is an explicit
subcommand, the writer follows the NEC-2 FORMAT statements, and the work is split
in two (output format first, kernel mode second).

1. **P2a: `--output-format nec2d`** (in place 2026-10-16; `docs/cli-guide.md` § NEC-2D output). fnec's output for a deck 4nec2 wrote loads in 4nec2: impedance, SWR, segments, geometry and the pattern show (screenshot evidence in the PR). The normal CLI writes the NEC-2D layout. The
   writer transcribes one shared result structure; anything it lacks is added there
   first, so the writer never computes physics of its own. Two gates check it:
   - a layout gate: the fixtures' lines are compared with fnec's after
     width-preserving numeric masking, and must match byte for byte;
   - a transcription gate: every printed number equals fnec's own result to print
     precision.

   The transcription gate is to the solving backend's result: a point the GPU
   solved (`--exec gpu`, or the automatic pick on a calibrated host) is single
   precision, and the report says so in a line before `RUN TIME` (FND-357).

   Fortran number printing (`1PE12.5`, `F10.5`, zero and overflow cases) gets its
   own unit tests.
2. **P2b: kernel mode** (in place 2026-10-16; `apps/nec-cli/tests/par011_kernel.rs` runs it in a 4nec2-like tree, by its subcommand and under the kernel's name). `fnec nec2d-kernel` reads the two paths from stdin, and the
   `nec2dxs*` names dispatch to it when given no deck argument; a TTY stdin prints
   usage. It treats end-of-file as `EN` and writes failures to the file. A deck
   whose card sequence fnec's solve model cannot follow is refused: a second `FR`
   or a geometry card after `XQ` or `RP`, `GN 2` until fnec's Sommerfeld path is
   chosen for it, surface patches, and NEC-4 mode. The filename-steered `--exec
   hybrid` scaffold is retired in the same change.
3. **P3: Windows build** (in place 2026-10-16: `scripts/build-windows-kernel.sh`, `scripts/par011-wine-e2e.sh`, `docs/4nec2-drop-in.md`; tested under Wine only). An x86_64 Windows build (the observed prefix is win64),
   shipped under the six `nec2dxs*` names and **always running `--exec cpu`**: a
   calibrated default is not implemented. The kernel runs fnec on the deck as
   `--exec cpu --output-format nec2d --deck-bytes`, so in the default Hallén basis,
   `linear` since FND-504 (`docs/4nec2-drop-in.md` says how to get the old numbers); `--deck-bytes` (FND-489) reads
   the deck as bytes, so a comment reaches the `.out` in 4nec2's code page.
   FND-357 (a device solve with a CPU pattern, the NEC-2D bar on the device lifted) is in place; a default would also need the
   drop-in profile joining the automatic pick, which runs for the native profile
   only (`main.rs`; FND-348), and is decided against for now: the Windows build has
   never opened a GPU device outside Wine, and a 4nec2 user's digits would change
   with the graphics driver.
   Its cost (FND-404): the CPU route uses every thread, so on a 1201-segment dipole
   the kernel takes 0.22 s on 32 threads and 0.29 s on 4 against nec2c's 0.60 s, and
   0.90 s on one (measured 2026-12-06; `docs/4nec2-drop-in.md`).
   It is installed into this host's 4nec2 by the
   documented backup procedure and checked end to end. The Wine harness is a manual
   check, self-tested by feeding it nec2c's output, which 4nec2 must reject.
