---
project: fnec-rust
doc: docs/benchmarks.md
status: living
last_updated: 2026-12-13
---

# Benchmarks

This is the single canonical benchmark document.
It compares baseline results across three targets and explicitly covers four benchmark modes:

- CPU single-thread
- CPU multithread
- GPU
- Hybrid (CPU multithread + GPU)

## Target Aliases

Use a local, gitignored hosts/env mapping to resolve aliases to real SSH targets.

Example (local only):

```bash
# .benchmark-hosts.env (gitignored)
export FNEC_HOST_LOCAL_ALIAS="local-workstation"
export FNEC_HOST_T480_ALIAS="target-t480"
export FNEC_HOST_PI5_ALIAS="target-pi5"
export FNEC_REMOTE_REPO_SUBDIR="git/fnec-rust"
```

Optional SSH alias resolution (local only):

```sshconfig
Host target-t480
  HostName <private-lan-hostname-or-ip>
  User <local-username>

Host target-pi5
  HostName <private-lan-hostname-or-ip>
  User <local-username>
```

## Source CSVs

Three-target baseline CSVs:

- local-workstation: `tmp/local-baseline-20260427T111026Z.csv`
- target-t480: `tmp/t480-baseline-20260427T101204Z.csv`
- target-pi5: `tmp/pi5-baseline-20260427T101239Z.csv`

All datasets contain 81 rows with 0 non-ok rows.

## Baseline Benchmark Matrix

- Decks: `dipole-freesp-51seg`, `dipole-ground-51seg`, `yagi-5elm-51seg`
- Solvers: `hallen`, `pulse`, `sinusoidal`
- Exec modes: `cpu`, `hybrid`, `gpu`
- Repeats: 3

Total rows: $3 \times 3 \times 3 \times 3 = 81$.

## Mode Provenance

Baseline three-target results in this document come from the exec sweep `cpu`, `hybrid`, `gpu`.

Since 2026-09-30 `--exec cpu` and `--exec hybrid` solve a sweep's FR points in
parallel (hybrid's GPU-candidate points no longer run one at a time after the
rest). Rows measured before then are sequential for `cpu`. Per-point
`elapsed_ms` is now wall time under contention with the other points in flight;
`RAYON_NUM_THREADS=1 --exec cpu` is still the single-thread baseline. Since 2026-10-01
`--exec hybrid` also runs a GPU lane beside the CPU pool on decks the GPU solves,
so a local hybrid sweep is no longer a CPU-only number (see `docs/cli-guide.md`).
The lane needs a sweep: a one-point run has none. A `pi-remote-benchmark.sh` row
times one frequency point (FND-462), so its `hybrid` scenario was the CPU pool
under another name; since FND-480 the script refuses it, and hybrid is
benchmarked locally, where the record's `run_exec` says whether the lane opened
(FND-478).

For explicit four-mode coverage, an additional local verification sweep was run on `corpus/frequency-sweep-dipole.nec` with `--solver hallen` and 3 repeats per mode:

- CPU single-thread:
  - `RAYON_NUM_THREADS=1`
  - `--exec cpu`
- CPU multithread:
  - `RAYON_NUM_THREADS=$(nproc)`
  - `FNEC_ACCEL_STUB_GPU=0`
  - `--exec hybrid`
- GPU:
  - `RAYON_NUM_THREADS=$(nproc)`
  - `--exec gpu`
- Hybrid (CPU multithread + GPU):
  - `RAYON_NUM_THREADS=$(nproc)`
  - `--exec hybrid`

Note: this earlier four-mode sweep predates the real GPU kernels. The
`FNEC_ACCEL_STUB_GPU` env var was retired in PH7-CHK-001; `--exec gpu` now
dispatches the real wgpu RP / Z-matrix-fill / GPU-resident-solve kernels when an
adapter is available, falling back to CPU otherwise. For real discrete-GPU
kernel measurements and the GPU-beats-CPU crossover, see
[Real discrete-GPU crossover](#real-discrete-gpu-crossover-ph7-chk-005) below.

## Method Notes

- Local and remote CSV headers differ (`exec` vs `exec_mode`, timestamp naming, column order; the local form ends in `run_exec` since FND-478, the run's schedule beside the point's device, and every reader keys a local row whose `run_exec` is `hybrid` as `hybrid`, as a remote hybrid row was). `pi-benchmark-history.sh append` reorders the local form; `pi-benchmark-compare.sh` and `-summary.sh` find their columns by name in each file's header, so the local, remote (12 or 15 columns) and history forms are all read alike (FND-450).
- `elapsed_ms` is not one quantity across forms: in a local (`fnec --bench-csv`) file it is fnec's own solve time per frequency point, in a remote file the wall clock of the whole run. `pi-benchmark-compare.sh` warns when its two files are of different forms and refuses `--max-delta-pct` between them. A history holds one form and records it in `elapsed_form` (FND-454).
- Timing includes full CLI invocation path, not just kernel-only execution.
- A record names neither fnec's version nor the Hallén basis nor the ground solver (FND-569). Rows of two versions compare speed only where both solved with the same defaults: the basis became `linear` in 0.27.0, which moved the standard decks too, and the ground solver over `GN 0` and `GN 2` became `sommerfeld` after 0.27.1, which moves none of the standard decks (free space and `GN 1`). In a series meant to last, pass `--hallen-basis` and `--ground-solver`.
- `pi-remote-benchmark.sh` times a debug build (`cargo build -q -p nec-cli`, `target/debug/fnec`), as it has since its first version; its rows are not release timings (FND-472).
- `hybrid` and `gpu` can include fallback paths; mode counts are included to guard against drift.

## Persistent History

To retain benchmark snapshots over time in a tracked, non-`tmp/` location, use:

```bash
bash ./scripts/pi-benchmark-history.sh append <candidate.csv> benchmarks/pi-benchmark-history.csv
```

Or append automatically after each remote benchmark run:

```bash
FNEC_BENCH_HISTORY="benchmarks/pi-benchmark-history.csv" \
  bash ./scripts/pi-remote-benchmark.sh <user@host>
```

History schema (`benchmarks/pi-benchmark-history.csv`):

- `ingested_at_utc`
- `git_sha`
- `source_csv`
- all original benchmark CSV fields from `scripts/pi-remote-benchmark.sh`

Summarize long-term trend by deck/solver/exec mode:

```bash
bash ./scripts/pi-benchmark-history.sh trend benchmarks/pi-benchmark-history.csv
```

## Baseline Results (Three Targets)

### Solver Average Runtime (ms)

| Target Alias | hallen | pulse | sinusoidal |
|---|---:|---:|---:|
| local-workstation | 487.444 | 128.407 | 142.000 |
| target-t480 | 489.037 | 129.370 | 141.630 |
| target-pi5 | 934.185 | 228.111 | 253.407 |

### Hallen Average By Deck (ms)

| Target Alias | dipole-freesp-51seg | dipole-ground-51seg | yagi-5elm-51seg |
|---|---:|---:|---:|
| local-workstation | 22.778 | 23.111 | 1416.444 |
| target-t480 | 20.333 | 21.000 | 1425.778 |
| target-pi5 | 25.889 | 28.556 | 2748.111 |

### Diagnostic Mode Counts

All targets produced the same routing/fallback pattern:

- `hallen`: 27
- `pulse`: 27
- `sinusoidal->hallen(residual)`: 18
- `sinusoidal->pulse(topology)`: 9

### Relative Performance Ratios

target-pi5 vs local-workstation:

- hallen: $934.185 / 487.444 \approx 1.916\times$
- pulse: $228.111 / 128.407 \approx 1.776\times$
- sinusoidal: $253.407 / 142.000 \approx 1.785\times$

target-pi5 vs target-t480:

- hallen: $934.185 / 489.037 \approx 1.910\times$
- pulse: $228.111 / 129.370 \approx 1.763\times$
- sinusoidal: $253.407 / 141.630 \approx 1.789\times$

## Four-Mode Coverage Results (Local Verification)

Deck: `corpus/frequency-sweep-dipole.nec`  
Solver: `hallen`  
Repeats: 3 runs per mode  
Rows per mode: 15 (5 frequencies $\times$ 3 runs)

| Mode | Runtime config | Avg elapsed_ms |
|---|---|---:|
| CPU single-thread | `RAYON_NUM_THREADS=1`, `--exec cpu` | 13.9 |
| CPU multithread | `RAYON_NUM_THREADS=$(nproc)`, `FNEC_ACCEL_STUB_GPU=0`, `--exec hybrid` | 16.5 |
| GPU | `RAYON_NUM_THREADS=$(nproc)`, `FNEC_ACCEL_STUB_GPU=1`, `--exec gpu` | 14.1 |
| Hybrid (CPU multithread + GPU) | `RAYON_NUM_THREADS=$(nproc)`, `FNEC_ACCEL_STUB_GPU=1`, `--exec hybrid` | 16.8 |

For regression checks, compare candidate runs against baseline with `scripts/pi-benchmark-compare.sh --fail-on-mode-drift`. Since FND-453 it compares `pulse_rhs` as well as `diag_mode`, since FND-457 the mode per frequency point, since FND-463 a non-`ok` run on either side fails it rather than being dropped, and since FND-452 a file holding several targets needs `--target NAME` (see the CLI guide).

## G5 Gate: CPU-vs-GPU Benchmark Gate (PH5-CHK-005)

Gate definition: the GPU RP path must not exceed 1.25× CPU RP elapsed time on the large RP grid deck (GPU ≥ 0.8× CPU speed).

### Deck

`corpus/dipole-freesp-rp-large-grid.nec` — 51-segment half-wave dipole at 14.2 MHz, 37×73 = 2701 observation points.

### CI gate

```
cargo test --test gpu_benchmark_gate
```

Passes when GPU median wall time across 3 repetitions ≤ 1.25× CPU median.

### Offline script gate

```bash
scripts/pi-benchmark-compare.sh --gpu-vs-cpu-max-pct 25 <candidate.csv>
```

Fails (exit 2) if any (deck, solver) combination has GPU avg time > 1.25× CPU avg time,
and exits 3 when it compared nothing: no (deck, solver) has both an `ok` GPU row and
an `ok` CPU row (FND-351). A non-`ok` GPU or `cpu-single` row, or a non-`ok`
`cpu` row where `cpu` is the baseline, fails it (exit 2, FND-463): the gate is
not run on the surviving runs, and a failed `cpu-single` baseline does not
silently become the multi-thread `cpu` row.

### Implementation notes

- `run_rp_farfield_batch_wgpu` uses `force_fallback_adapter: false` (production function).
  On machines without a hardware GPU the function returns `None` in ≤ 10 ms and falls back to CPU.
  The software rasterizer (`force_fallback_adapter: true`) is intentionally excluded from the
  production batch path to avoid the ~350 ms llvmpipe shader-compile overhead.
- The batch shader (`rp_farfield_batch.wgsl`) computes the observation points from one buffer of
  directions, replacing the previous per-point encode/submit/poll loop that caused O(N) wgpu
  round-trip overhead. Since FND-422 the directions are cut into GPU jobs of at most 1e8
  segment-direction updates (the device Hallén solve's budget, FND-420), one dispatch and one
  submit each, waited for in turn; every RP card of the corpus is one job. One dispatch of every
  direction was one job with no bound, and amdgpu resets the GPU under a job past its 2 s lockup
  timeout.

### Baseline results (local workstation, 2026-05-04)

Deck: `corpus/dipole-freesp-rp-large-grid.nec` (37×73 = 2701 points)  
Solver: hallen  
Build: debug  
Repeats: 3 (median reported)

| Path | Median elapsed (µs) | Ratio |
|---|---:|---:|
| `--exec cpu` | 364,987 | 1.000× (reference) |
| `--exec gpu` | 417,995 | 1.145× |

Gate limit: ≤ 1.25× CPU. **Result: PASS.**

Note: CPU/GPU on this machine differ by ~53 ms (wgpu hardware adapter enumeration overhead)
even when the GPU dispatch falls back to CPU for the MoM solve. On Pi5 (no discrete GPU),
the wgpu init fast-fails and both paths run at identical CPU-only speed.

## Real discrete-GPU crossover (PH7-CHK-005)

Real-hardware measurements of the two production GPU kernels against their CPU
equivalents, locating the problem-size crossover where the GPU path wins. These
are **not** the CI software rasterizer — they are a real Vulkan GPU.

- **Adapter**: `AMD Radeon Graphics (RADV RENOIR)` — Vulkan backend, integrated GPU.
- **Harness**: `apps/nec-cli/examples/gpu_crossover.rs`
  (`cargo run --release -p nec-cli --example gpu_crossover`).
- **Artifact**: `benchmarks/real-gpu-crossover.json` (representative run).
- Numbers below are a representative run on one workstation. The scaling is
  general; **the crossover is the host's** — card, driver and CPU — so it is not a
  property of fnec. The automatic `--exec` pick uses this host's own, measured by
  `fnec calibrate` (see `docs/cli-guide.md`).

### Z-matrix fill — kernel-only (device-init excluded)

GPU dispatch time measured with `microbench_zmatrix_dispatch` (PH7-CHK-002),
which pays the ~tens-of-ms wgpu device-init **once** and times reused dispatches;
CPU is `assemble_z_matrix`. CPU cost grows ≈ O(N²); GPU dispatch is roughly flat.

| N segments | CPU (µs) | GPU dispatch (µs) | GPU speedup |
|---:|---:|---:|---:|
| 32 | 125 | 70 | 1.8× |
| 64 | 506 | 57 | 8.9× |
| 128 | 2,013 | 102 | 19.7× |
| 256 | 8,068 | 113 | 71× |
| 512 | 32,434 | 195 | 166× |
| 768 | 73,015 | 391 | 187× |
| 1,024 | 129,791 | 682 | 190× |
| 1,536 | 311,100 | 1,300 | 239× |

**Crossover: once the device is initialized, the GPU Z-fill beats the CPU below
32 segments** (the smallest size measured) and the lead widens to ~240× by 1,536
segments. The one-time device-init (~25 ms here) is the only reason a *single*
small solve does not benefit — it is amortized across a frequency sweep or a
GPU-resident solve (PH7-CHK-003) that reuses the device.

### RP far-field — production wall-clock (device-init included)

GPU = `run_rp_farfield_batch_wgpu` (the production path, which re-acquires the
device each call, so this *includes* device-init); CPU = `compute_radiation_pattern`.
64-segment wire, θ-sweep with the given point count.

| Observation points | CPU (µs) | GPU wall (µs) | GPU speedup |
|---:|---:|---:|---:|
| 181 | 62,985 | 42,992 | 1.5× |
| 721 | 63,186 | 42,159 | 1.5× |
| 2,701 | 65,229 | 42,127 | 1.5× |
| 8,101 | 70,068 | 42,318 | 1.7× |
| 16,201 | 80,082 | 44,516 | 1.8× |

Even with device-init included, the GPU RP path is ~1.5–1.8× faster than CPU
across the range and the lead grows with point count. (Both sides carry a large
fixed cost at these sizes; the GPU's fixed cost is device-init, isolated
separately by the PH7-CHK-002 microbenchmark.)

### Takeaway

For the supported GPU kernels on this AMD target, the GPU is the faster path
whenever the device-init is amortized (any sweep, or a single large problem). The
break-even for a *single* small Z-fill is set by device-init (~25 ms), not by the
kernel — which is exactly why PH7-CHK-002 reports the two separately and
PH7-CHK-003/004 keep the device resident across a solve / a worker's task stream.
