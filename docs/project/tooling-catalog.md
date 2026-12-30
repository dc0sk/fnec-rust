---
project: fnec-rust
doc: docs/project/tooling-catalog.md
status: living
last_updated: 2026-12-24
---

# Helper & validation tooling catalog

The **tooling layer**: the scripts, harnesses, corpus, and external reference
engines that produce and defend the test evidence. These sit alongside the test
layer — they generate references, gate contracts, and benchmark performance.

## Release / contract gates (`scripts/`)

| Tool | Purpose | Gates |
|:-----|:--------|:------|
| `validate-docs-frontmatter.sh` | Validate the 4-key frontmatter block on every `docs/*.md` | Doc contract |
| `validate-doc-frontmatter.sh` | Thin alias delegating to the plural script | Doc contract |
| `check-version-bump-docs.sh` | A `Cargo.toml` version bump must ship changelog + releasenotes + SBOM changes | Release contract |
| `stamp-doc-last-updated.sh` | Stamp `last_updated` on changed docs for PR automation | Doc contract |
| `build-release-assets.sh` | Build CLI, GUI, a wheel for Python 3.14 and one for 3.15 (+ SBOM) in the pinned manylinux container; smoke-solve the reference dipole; run the platform check (FND-168). Mounts a copy of the working tree, never the checkout (FND-483). See `docs/release-process.md` | Release contract |
| `smoke-wheel.py` | Load the `fnec_py` wheel built for the Python running it and solve the reference dipole against its pin; run by `build-release-assets.sh` in the container, once a Python | Release contract |
| `build-windows-kernel.sh` | Cross-compile fnec for x86_64 Windows in a digest-pinned container, refuse non-system DLL imports, write fnec.exe and 4nec2's six kernel names with BUILD-INFO (PAR-011). Mounts a copy of the working tree and its own caches with `:Z`, never the checkout (FND-451) | Manual |
| `container-export.sh`, `export_tree.py` | What a container build may mount: a copy of the working tree with its own mtimes, and cache directories the script made (`:Z`), never the checkout; self-test `test-container-build.sh` with a stub podman (FND-451, FND-483) | Release contract |
| `par011-wine-e2e.sh` | Install that build into a Wine 4nec2 under all six names, run fixture decks through 4nec2's Generate, check the reports 4nec2 reads (fnec banner + RUN TIME, or the refusal), restore and verify the originals (PAR-011) | Manual |
| `check-asset-platform.py` | Refuse a release asset needing a newer glibc than `docs/project/release-asset-platform.toml`, or a wheel without a manylinux tag; self-test `test-check-asset-platform.py` | Release contract |
| `host-build-lock.sh` | Take the host-wide heavy-build lock; re-entrant within one process tree (FND-184); refuses in a linked worktree whose cargo target dir lies inside it; refuses a target dir another checkout claimed (FND-279); self-test `test-host-build-lock.sh` | Host safety |
| `gate-step-log.sh` | Sourced step runner of `check-all.sh`: one directory per gate run under `~/.cache/fnec/gate-logs/` (`FNEC_GATE_LOG_DIR`), one log per step, a failing step's log kept with its full path printed, a passing run's directory removed, failing runs pruned to the last `FNEC_GATE_LOGS_KEEP` (10); an unwritable log is reported as such; refuses a log directory inside the checkout (FND-494); self-test `test-gate-step-log.sh` | `check-all.sh` |
| `check-changelog-unreleased-empty.py` | Refuse a mint while `docs/changelog.md`'s `[Unreleased]` has any content at the commit being tagged (release-process step 1); self-test `test-check-changelog-unreleased-empty.py` | `release-tag.yml`; self-test in `check-all.sh`, CI |
| `mint-resolve.py` | Resolve the version and commit the Mint release tag workflow tags: main's tip by default, or the `sha` input (full 40 hex, an ancestor of main, version from its own tree), listing the later commits it leaves out (FND-322); self-test `test-mint-resolve.py` | `release-tag.yml` (self-test is its first step); self-test in `check-all.sh`, CI |
| `mint-ci-verdict.py` | Decide whether CI is green at the commit the mint tags: judges the push-event runs of `ci.yml` at that SHA, every job, reading every `gh api --paginate` page itself (never `--jq`); says green, pending (exit 75), cancelled (`gh run rerun`), failed, not-run, unknown or none; scheduled and dispatch runs are listed, not obeyed (FND-324); self-test `test-mint-ci-verdict.py` against a fake `gh` | `release-tag.yml` (self-test is its second step); self-test in `check-all.sh`, CI |
| `check-hooks-take-lock.py` | Every repo hook under `.githooks/` that runs cargo sources `host-build-lock.sh` first (FND-261) | `check-all.sh`, CI |

## Benchmark harnesses (`scripts/`)

| Tool | Purpose |
|:-----|:--------|
| `run-benchmark-matrix.sh` | Run the three-mode matrix (CPU single-thread / CPU multi-thread / GPU) |
| `benchmark-compare-json.sh` | Compare two benchmark JSON artifacts and compute regression deltas |
| `test-benchmark-gate.sh` | Exercise the benchmark regression gate locally |
| `pi-benchmark-compare.sh` | Raspberry Pi CPU/GPU comparison (NFR-001a reference hardware) |
| `pi-benchmark-history.sh` | Track Pi benchmark history across runs |
| `pi-benchmark-summary.sh` | Summarize Pi benchmark results |
| `pi-remote-benchmark.sh` | Drive a benchmark on a remote Pi over SSH |
| `pi-remote-workspace-check.sh` | Verify the remote Pi workspace before a remote run |
| `bench_csv_io.py` | The Pi scripts' one quote-aware CSV reader and writer: CSV to TSV for awk and back, refusing a malformed file whole with exit 1 (FND-443) |
| `test-pi-benchmark-csv.sh` | Self-test: a deck, target or path with a comma or quote survives all four Pi scripts; refusals exit 1 and leave no partial output (FND-443); `check-all.sh`, CI |

## Reference-data helpers (`scripts/`)

| Tool | Purpose |
|:-----|:--------|
| `import-reference-impedance.py` | Import external (NEC2/4nec2) reference impedances into `corpus/reference-results.json` |
| `fix_patterns.py` | Batch-fix/normalize corpus RP pattern-sample data |
| `nec2c-fine-mesh.py` | A deck meshed S× finer with every segment reference at the same point, refusing cards it cannot map (a plane wave from one direction needs no mapping; a sweep is refused, #820) and sub-thin-wire meshes (FND-232) |
| `nec2c-converged-series.py` | nec2c's 1/3/9/…× feedpoint series for a corpus deck as JSON, with its kernel (`--ek`: extended, plus the 9× thin point) — what a converged reference stores (FND-255); refuses a mesh that joins other ends than the deck's own (FND-545) |
| `test-nec2c-converged-series.py` | Self-test of `nec2c-converged-series.py`, no nec2c: its reading of nec2c's connection table, and a finer mesh's joints kept, let go, made (FND-545) |
| `nec2c-receive-series.py` | nec2c's plane-wave receive currents for a deck at 1/3/9/…× on the extended kernel, read at the original segments, with each multiplier's smallest corner segment/radius flagged under 10 (FND-265, FND-267) |
| `nec2c-limit.py` | nec2c's extrapolated limit Z∞ and its uncertainty u for each pre-registered family of the Hallén gate (`apps/nec-cli/tests/data/hallen-gate/families.json` → `limits.json`): a ladder of meshes per family, three models over four windows, the monopole control; `plan` prints the runs and their estimated cost, `run` needs nec2c (at most 4 at once), `check` refits the committed points without it (FND-504); `--families-file`/`--limits` point it at the development families in `hallen-dev/` (DR, PR 8b's acceptance; DL, printed only; PR 9's; the junction work's DJ, DQ and DS, PR 9g); a family with several sources names the one read, one with a current as its observable the centre segment or a tag and segment (#820), and a partial `run` keeps the other families' entries and provenance |
| `test-nec2c-limit.py` | Self-test of `nec2c-limit.py`, no nec2c and none looked for (its scripts run with an empty `PATH`), each refusal by its own sentence: estimators on synthetic series and Run 3's points, the ladder and segment/radius refusals, a stub nec2c failing each way, altered real outputs, the control, a deck with two sources read at the named one, a two-wire ladder, a current read at a named segment on every mesh of a ladder, `check` on altered copies |
| `hallen-gate-refs.py` | The Hallén gate's decks and nec2c's reading on each (`apps/nec-cli/tests/data/hallen-gate/rows.json` → `decks/`, `refs.json`): `gen` writes one deck per pre-registered row, every variant (T, O, E, G end splits) a split of the uniform deck with feed, loads and observed segment kept in place; `run` needs nec2c (at most 4 at once, refuses uncommitted inputs) and reads Z, F11's centre current or the current of a named segment (DW-v, #820) with `nec2c-limit.py`'s readers, skipping rows at segment/radius ≤ 8 (NO-REFERENCE) and F10's `EX 4` (its `EX 0` twin's reading); `check` regenerates every deck byte for byte and re-derives `refs.json` without nec2c (FND-504/505); `--data` points it at `hallen-dev/`, the decks of the development families (DR, DL, PR 9's, and the junction work's DJ, DQ and DS), which are not gate rows; `run --new-only` adds rows beside the committed ones and records their own run |
| `test-hallen-gate-refs.py` | Self-test of `hallen-gate-refs.py`, no nec2c and none looked for, each refusal by its own sentence: the row table's counts, the splitter's geometry and card remapping, the segment/radius rule, the loaded-deck and tag-aware readers on real outputs, a current at a named segment and its refusals, the F10 twins, `check` on altered copies, a stub nec2c that prints, no nec2c on `PATH` |
| `check-linear-basis-uses.py` | Every file that names the linear Hallén basis (an import that hides the name included) is listed in `scripts/linear-basis-allowlist.txt` with how its decks stay off the Hallén gate's reserved antennas: an unlisted file, a stale entry or a `guarded` file without the guard's call fails, and so does a registration in `holdout.toml` without its result (`unguarded`): since `linear` is the default a deck needs no spelling to reach it, and only because every registration has its result do such decks need no guard; it does not list them, and says so; it reads no deck and sees no shell line (FND-504/505); self-test `test-check-linear-basis-uses.py` |
| `hat-element-anchors.py` | QUADPACK values of the hat element's integral on seven pairs (self, thin self, unequal adjacent, a thick tip, far half support, off axis, 30 m from a short piece), with no substitution or closed form; the constants pinned in `crates/nec_solver/src/hat_elem.rs`'s reference test. By hand, needs scipy; not in the gate (FND-504/505) |

## In-repo example harnesses

| Harness | Purpose | Backs |
|:--------|:--------|:------|
| `apps/nec-cli/examples/gpu_crossover.rs` | Measure the real discrete-GPU vs CPU crossover; emits `benchmarks/real-gpu-crossover.json` | PH7-CHK-005 |

## Corpus & reference data (`corpus/`)

The corpus is the numerical ground truth (NFR-004, COMP-002/008). ~40 `.nec`
decks plus:

| Artifact | Role |
|:---------|:-----|
| `corpus/reference-results.json` | Golden reference values + per-metric tolerances; consumed by `corpus_validation.rs` |
| `corpus/reference-import-template.json` | Template for importing new external references |
| `corpus/README.md` | Corpus conventions and provenance |
| `corpus/dipole-*.nec`, `yagi-*.nec`, `tl-*.nec`, `multi-source-*.nec` | Deck fixtures spanning free-space/ground/loaded/RP/TL/multi-source/GM-GR classes |

Benchmark artifacts live under `benchmarks/` (`ci-baseline.json`,
`real-gpu-crossover.json`).

## External validation engines

Cross-tool validation references (not vendored; invoked from the host):

| Tool | Role | Notes |
|:-----|:-----|:------|
| `nec2c` (`/usr/bin/nec2c`) | NEC-2 reference engine for external parity | Has an input-path-length limit — use short paths like `/tmp/nec/`. For source-free scattering decks (plane wave) an `XQ` execute card is required to print the induced `CURRENTS AND LOCATION` table. |
| Python MoM reference (`hallen_reference.py`) | Independent Hallén cross-check | Phase 0 baseline validation |
| xnec2c / 4nec2 | Mainstream comparators | Design/behaviour references (roadmap parity tables) |

### PH8-CHK-002 external reference (in-flight)

`docs/dev/ph8-planewave-ref-theta30.nec` — a checked-in `nec2c` harness deck
(`EX 1 1 1 0 30 0 0` + `XQ 0`) that makes `nec2c` solve and print the induced
currents for a θ=30° incident plane wave. This is the external parity reference for
the PH8-CHK-002 plane-wave RHS work.

## Software-bill-of-materials

`SBOM.spdx.json` (regenerated via `cargo sbom > SBOM.spdx.json`) — required to
change on any version bump by `check-version-bump-docs.sh`; backs DEC-007 license
tracking.
