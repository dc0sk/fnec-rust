---
project: fnec-rust
doc: docs/worker-deployment.md
status: living
last_updated: 2026-12-24
---

# Worker Node Deployment Guide

This guide covers how to install and configure `fnec` worker nodes for the
distributed frequency-sweep feature introduced in PH6-CHK-006.  Workers are
invoked over SSH; the controller spawns `fnec worker --stdio` on each remote
node and exchanges JSON-lines messages over the SSH stdio pipe.

---

## Prerequisites

Each worker node needs:

| Requirement | Minimum |
|---|---|
| CPU architecture | x86-64 or aarch64 |
| Rust toolchain (for build-from-source) | stable ≥ 1.78 |
| Pre-built `fnec` binary | PH6 release |
| SSH daemon | OpenSSH ≥ 8.0 |
| Free RAM | 256 MiB per simultaneous task |

Optional: a Vulkan-capable GPU (for GPU-accelerated Z-matrix assembly via
`nec_accel`).

---

## Installation

### Option A — Binary drop

Copy the pre-built `fnec` binary to the target node and mark it executable:

```sh
scp target/release/fnec worker1.example.com:/usr/local/bin/fnec
ssh worker1.example.com chmod +x /usr/local/bin/fnec
```

### Option B — Build from source on the node

```sh
ssh worker1.example.com
git clone https://github.com/yourusername/fnec-rust.git
cd fnec-rust
cargo build --release -p nec-cli
sudo install -m 755 target/release/fnec /usr/local/bin/fnec
```

---

## SSH Key Setup

The controller authenticates with each worker node over SSH using an
**ed25519** key pair.  Generate one dedicated key for the fnec service
account:

```sh
ssh-keygen -t ed25519 -C "fnec-worker-controller" -f ~/.ssh/fnec_worker_ed25519 -N ""
```

Deploy the public key to each worker node:

```sh
ssh-copy-id -i ~/.ssh/fnec_worker_ed25519.pub dc0sk@worker1.example.com
```

Verify the connection is non-interactive (no passphrase prompt):

```sh
ssh -i ~/.ssh/fnec_worker_ed25519 dc0sk@worker1.example.com fnec --version
```

**Keep non-interactive shell startup silent on stdout.** The worker's stdout is
the protocol channel, and over SSH it also carries whatever the login shell
prints before running `fnec` — an `echo` in `~/.bashrc`, a `/etc/profile.d`
script. The controller pairs each answer with its task, so such a line cannot
move a number, but it is skipped and reported once per connection (again after a reconnect):

```text
warning: worker 'ssh:worker1.example.com' wrote 1 line that was not the answer to task 'na-0' before answering it; ignored: "Welcome!". Keep the worker host's non-interactive shell startup silent on stdout (docs/worker-deployment.md)
```

Check with `ssh dc0sk@worker1.example.com true | od -c`: it must print nothing.
Guard an interactive greeting with `[[ $- == *i* ]]`, or send it to stderr. A
host that writes 64 such lines for one task is removed from the pool (FND-326).

A worker's stderr, and ssh's own, is shown on the controller's stderr one line
at a time as `warning: worker 'ssh:<host>' stderr: …`, each line cut to 512
bytes and with line breaks and bidi controls escaped (FND-448). At most 64 lines
are shown per worker across all its reconnects, then one `further lines not
shown`; the rest is read and dropped. A greeting on stderr is shown, and spent
from those 64, on every connection, so once a host has used them a later
reconnect's ssh error is not shown either: keep the greeting off. A line with no
line ending (a `\r` progress line) is shown when it ends.

---

## `hosts.toml` Configuration

The controller reads worker addresses from a TOML file (default path:
`~/.config/fnec/hosts.toml`).

### Minimal example

```toml
[[worker]]
hostname = "worker1.example.com"
ssh_user = "dc0sk"

[[worker]]
hostname = "worker2.example.com"
ssh_user = "dc0sk"
```

### Full field reference

```toml
[[worker]]
# Required: hostname or IP address of the worker node.
hostname = "worker1.example.com"

# Optional: SSH login user.  Defaults to the controller's current user.
ssh_user = "dc0sk"

# Optional: absolute path to fnec on the worker.  Defaults to "fnec"
# (resolved via $PATH on the worker).
binary_path = "/usr/local/bin/fnec"

```

`hostname`, `ssh_user` and `binary_path` are refused at load if one begins with
`-`, which ssh would read as an option (FND-449), or holds a character that
breaks a line or reorders text: a control character, U+2028/U+2029 or a bidi
control (FND-444). The error names the field.

Two further keys, `cpu_threads_override` and `gpu_weight_override`, are
**accepted and ignored**. They were documented here until v0.18.0 as a way to
cap task assignment on a shared node and to make a node attract more tasks, and
nothing ever read them (FND-104). They could not have worked under the scheduler
that shipped, either: each worker runs **one task at a time**, pulled from a
shared queue, so there is no lower concurrency to cap to, and a faster node
already takes more work simply by finishing sooner. Setting either one now
prints a `warning: [hosts]` line naming the host; existing files still parse.

---

## Worker Capability Cache

`nec_worker` provides a capability probe (`SshWorkerHandle::probe_capability`),
a cache for its results (`CapabilityCache`) and a helper that probes a whole
`hosts.toml` (`connect_all`). **The CLI uses none of them.** `fnec --hosts`
connects to each worker without probing and lets the workers pull tasks from a
shared queue, so nothing it does depends on a node's detected CPU or GPU. The
probe is still useful as a diagnostic from Rust code; it is not part of
scheduling.

### What a distributed report contains

A worker solves a task and returns one feedpoint impedance (`TaskResult::Ok`), so a
`fnec --hosts` report holds what that carries and nothing computed from currents
(FND-360, FND-403): per frequency a `FEEDPOINTS` block, then the `SWEEP_POINTS`
summary. There is no `SOURCES` or `CURRENTS` section and no pattern or near field: a
deck's `RP`, `NE` and `NH` cards are **not computed**, and the controller says so once
on stderr before it contacts any host (`warning: --hosts returns feedpoint impedances
only; not computed: …`). The same 3-frequency, 21-segment dipole prints 24 lines
distributed and 129 locally. For the pattern, a current table or a near field, run
without `--hosts`. Carrying the currents in the worker protocol, so the controller could
compute them, is a feature with version-skew rules of its own and is not built.

---

## Distributed GPU execution (PH7-CHK-004)

Running a distributed sweep with `--exec gpu` asks every worker to solve on its
GPU:

```bash
fnec --exec gpu --hosts hosts.toml antenna.nec
```

Each worker honours the request only if it actually has a usable wgpu adapter
**and** the deck is in the GPU-resident supported class (Hallén solver,
free-space ground, no `LD`/`TL`/`NT` cards). Otherwise it transparently falls back to
the f64 CPU solve — so a heterogeneous pool (some GPU nodes, some CPU-only)
returns correct impedance on every node. The worker reports which path it took
via the `exec_used` field (`"cpu"` | `"gpu"`) in each result. The GPU path is the
f32 GPU-resident solve from PH7-CHK-003; the f64 CPU solve remains the accuracy
reference for tolerance-gated work.

---

## Running the Worker Manually (Debugging)

To test the worker protocol by hand:

```sh
# On the worker node:
fnec worker --stdio
```

The worker reads newline-delimited JSON task messages from stdin and writes
result messages to stdout.  Send a shutdown command to exit cleanly:

```json
{"cmd":"shutdown"}
```

### Example task message

```json
{
  "task_id": "t001",
  "deck_hash": "sha256:aabbcc...",
  "deck_b64": "<base64-encoded NEC deck>",
  "solver_config": {
    "basis": "hallen",
    "ground_model": "none"
  },
  "frequency_hz": 14175000.0
}
```

The worker solves the deck at `frequency_hz`, which replaces the deck's `FR`
card: the deck is validated at that frequency, not at its `FR` (a deck whose own
`FR` is unusable is solved; a `TL` or `NT` that cannot be built at `frequency_hz`
is refused as `unsupported_config`, its message ending `(at … MHz, from
frequency_hz)`). An unusable `frequency_hz` (NaN, infinite, ≤ 0) is refused as
`unsupported_config` with `frequency_hz: … MHz is not a usable frequency` — after
the deck is parsed and its geometry built, so a task whose deck is also broken
reports the deck.

### Example result message (success)

```json
{
  "status": "ok",
  "task_id": "t001",
  "frequency_hz": 14175000.0,
  "impedance": { "re_ohm": 71.8, "im_ohm": 0.3 },
  "vswr_50": 1.44,
  "feedpoint_current_mag": 0.01394,
  "feedpoint_current_phase_deg": -0.24,
  "mesh": "end-run-and-step-cuts-laid-tapers",
  "hallen_basis": "linear"
}
```

`hallen_basis` is the Hallén basis the worker solved in (FND-504). A reply without it
— from a worker older than the field — reads `"pulse"`, which is what such a worker
solves. The controller checks it against the task's `basis` and fails the task, naming
the worker, when they differ, as it does for a `mesh` that is not its own.

### Example result message (error)

```json
{
  "status": "error",
  "task_id": "t001",
  "frequency_hz": 14175000.0,
  "error_code": "singular_matrix",
  "error_message": "factorization failed: matrix is singular at this frequency"
}
```

---

## Programmatic Usage (Rust API)

The `nec_worker` crate exposes two worker handle types:

- **`LocalWorkerHandle`** — spawns `fnec worker --stdio` as a subprocess on
  the local machine. Not used by the CLI: a run without `--hosts` solves
  in-process, and there is no `--workers` flag.
- **`SshWorkerHandle`** — spawns `ssh <user>@<host> <binary> worker --stdio`
  as a subprocess. This is what `fnec --hosts` uses.

Both implement `dispatch(&TaskMessage) -> Result<TaskResult, DispatchError>`.
`DispatchError` distinguishes a worker that could not be reached (the task is
retried on another worker) from one that answered with an unusable result (the
task is not retried, since the fault is in the task).

### Connecting to a single remote worker

```rust
use nec_worker::{HostEntry, SshWorkerHandle, WorkerSolverConfig, TaskMessage};

let entry = HostEntry {
    hostname: "worker1.example.com".to_string(),
    ssh_user: Some("dc0sk".to_string()),
    binary_path: Some("/usr/local/bin/fnec".to_string()),
    cpu_threads_override: None,
    gpu_weight_override: None,
};

let mut handle = SshWorkerHandle::connect(&entry)?;

let result = handle.dispatch(&TaskMessage {
    task_id: "t001".into(),
    deck_hash: "abc".into(),
    deck_b64: /* base64-encoded NEC deck */,
    solver_config: WorkerSolverConfig {
        basis: "hallen".into(),
        ground_model: "none".into(),
        exec: "cpu".into(), // or "gpu" to request the GPU-resident solve
    },
    frequency_hz: 14.175e6,
})?;

handle.shutdown()?;
```

### Batch discovery with capability probing

```rust
use nec_worker::{HostsConfig, connect_all};

let cfg = HostsConfig::from_file("hosts.toml")?;
let (handles, cache) = connect_all(&cfg);

// `cache` maps hostname -> Capability{cpu_threads, gpu_available, ...}
// Handles that fail to connect or probe are skipped with a warning.
```

### SSH connection options

Every `ssh` the controller runs — the worker connection, a reconnect, and the
capability probes — passes these options (one list, `SSH_OPTIONS` in
`crates/nec_worker/src/ssh_worker.rs`):

| Option | Value | Purpose |
|---|---|---|
| `BatchMode` | `yes` | Disable interactive prompts |
| `StrictHostKeyChecking` | `accept-new` | Record a never-seen host's key; **refuse a host whose key has changed** — see Security Notes |
| `ConnectTimeout` | `5` | Abort after 5 seconds if host is unreachable |

Host keys are kept in the controller user's own `~/.ssh/known_hosts`. Until
FND-154 was fixed the list carried `StrictHostKeyChecking=no` and
`UserKnownHostsFile=/dev/null`, which accepted any host key and never recorded
one.

---

## Solver Limitations

| Feature | Status |
|---|---|
| Pulse Hallén basis (`"hallen"`, `fnec --hallen-basis pulse`; also a task that names no basis) | ✓ Supported, on the CPU or the device |
| Linear Hallén basis (`"hallen-linear"`: what a controller asks for unless `--hallen-basis pulse` is given, FND-504) | On the CPU only. ✓ Solves one or more separate conductors in free space, standing on perfect ground, or over perfect or finite ground without touching it, each straight or bent and written in any order or direction, fed by voltage sources or a current source (`EX 4`), with any loads and with `TL`/`NT` between any two segments, on one wire or on two (on a bent or grounded wire or on one of several those three are covered by identity tests, not by a gate family); in all of these also junctions of three or more wires, closed loops and wires that change radius (over or on a ground by identity tests only), the last two without a trusted reference value, which the CLI, not the worker, warns of; the reply's `hallen_basis` is `"linear"`. ✗ Any other deck, one with a straight run of one segment under 3 µm for example, returns `unsupported_config` with the session's sentence naming the deck's route: `the linear Hallén basis is not implemented for this deck's route (<route>) yet (FND-504, FND-505); solve it in the pulse basis: …` |
| Other basis strings | ✗ Returns `unsupported_config`: `basis '<s>' not supported in worker; only 'hallen' and 'hallen-linear' are known` |
| `EX 0` / `EX 5` voltage source | ✓ Supported — both are delta gaps |
| `EX 4` current source | ✓ Supported — priced from the solved port voltage |
| `EX 1` / `2` / `3` plane wave | ✗ Solves, in either Hallén basis, then returns `unsupported_config`: a receive deck has no driven port, and this API reports only a feedpoint impedance |
| No `EX` card at all | ✗ Refused before solving, `unsupported_config` naming the missing card (FND-145) |
| Several delta gaps | Superposed; the **first** one's impedance is reported. `fnec --hosts` therefore refuses such a deck before contacting any host (FND-304); a task sent to the worker directly still gets the first |
| A plane wave beside a driven source, or two `EX 4` | ✗ Refused before solving |
| Ground | Taken from the deck's `GN` card. `solver_config.ground_model` says how a real ground is solved: `"none"` (or no field) and `"rcm"` by its reflection coefficient, `"sommerfeld"` with the surface wave (what a controller asks for unless `--ground-solver rcm` or `--hallen-basis pulse` is given), with `"hallen-linear"` only. Any other value, or `"sommerfeld"` with `"hallen"`, is **refused** with `unsupported_config`. The reply's `ground_solved` says what was done: `"none"` (no real ground), `"rcm"`, `"sommerfeld-applied"` or `"sommerfeld-declined-resolution"` (segments too long for their height, solved by the reflection coefficient) |

**Compatibility.** The default task is `"hallen-linear"` (FND-504). A worker of v0.26.0 or
earlier refuses it with its own sentence (`basis 'hallen-linear' not supported in worker;
only 'hallen' is implemented`), and the controller says what to do: install the same version
on that worker, or run with `--hallen-basis pulse` to keep using it. Pulse replies of such a
worker carry no `hallen_basis` and are accepted; they read `"pulse"`. Upgrade the workers
with the controller.

A worker of v0.27.1 or earlier refuses `"sommerfeld"` (`solver_config.ground_model =
'sommerfeld' is not honoured`), and the controller says to install the same version on it or
to run with `--ground-solver rcm`. **The controller asks for it on every deck over `GN 0` or
`GN 2`**, so such a worker solves none of those by default. With `--ground-solver rcm` it sends
`"none"`, which such a worker solves as before.

A worker that shows itself another version in one of these ways, or by a result on another
`mesh`, answers every task of the run so. The controller removes it with one warning, and its
points go to the workers that are left; with none left they fail and the run exits 1 (FND-566).

Until v0.18.0 this table said every excitation but `EX 0` was rejected and that
ground came from the `GE` card. `EX 4` and `EX 5` have been supported since
FND-051 and FND-031. The basis, `EX 4`, `EX 5`, plane-wave and no-`EX` rows are
pinned by tests in `crates/nec_worker/src/solve.rs`; the two-current-source and
ground rows by tests in `crates/nec_worker/src/worker.rs`. The superposition and
mixed-excitation rows come from `nec_solver` code the worker shares with every
other frontend (`build_hallen_rhs`, `validate::pre_solve_error`) and are tested
there rather than through the worker.

---

## Troubleshooting

### Worker exits immediately

- Confirm `fnec` is installed at the correct path on the worker node.
- Run `fnec worker --stdio < /dev/null` — it should exit cleanly with code 0.
- A worker that cannot read its stdin says
  `error: fnec worker: reading the task stream failed (…); the worker stops here`
  on stderr and exits 1 (FND-446); one that cannot write its answers to stdout
  says `writing an answer failed (…)` instead, and exits 1 too (FND-447). In a
  `--hosts` run that line reaches the controller's terminal as
  `warning: worker 'ssh:<host>' stderr: error: fnec worker: …`, before the
  pool's own line about the worker: the controller waits up to 0.5 s for a
  worker's stderr when its stdout closes (FND-448).

### SSH connection refused

- Verify the SSH daemon is running on the worker.
- Ensure the public key is in `~/.ssh/authorized_keys` on the worker node.
- Check that the SSH port is open in the node's firewall.

### High latency on first task

The first task on each node incurs extra latency for SSH connection setup.
Subsequent tasks reuse the same subprocess and connection.

### `singular_matrix` errors at isolated frequencies

This can occur near antenna resonance at certain discretisation lengths.
Use a finer segment count (e.g. 101 instead of 51) or avoid the exact
resonant frequency.

---

## Security Notes

- **Host keys are verified on every connection after the first**
  (`StrictHostKeyChecking=accept-new`, FND-154). The first connection to a
  worker records its key in `~/.ssh/known_hosts`; from then on a host that
  answers with a different key is refused, so nobody on the network path can
  pose as a known worker, receive its decks and return an impedance of their
  choosing. **The first connection is trust-on-first-use:** to close that
  window too, add each worker's key before its first use
  (`ssh-keyscan -H <host> >> ~/.ssh/known_hosts`, then compare the fingerprint
  with the worker's own `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`).
  A worker whose key legitimately changed (reinstalled) is refused with
  "Host key verification failed" until its old entry is removed with
  `ssh-keygen -R <host>`.
- The worker subprocess runs with the SSH user's full privileges on the
  worker node.  Use a dedicated service account with minimal filesystem
  permissions.
- Only send deck files you trust.  The worker does not sandbox deck
  execution.
- The `deck_hash` field in `TaskMessage` is informational only in this
  release; signature verification is planned for a future milestone.
