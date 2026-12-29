---
project: fnec-rust
doc: docs/distributed-execution-design.md
status: living
last_updated: 2026-12-24
---

# Distributed Execution Design

## Purpose and Scope

This document is the gating prerequisite for PH6-CHK-006 (SSH-backed worker
deployment) and PH6-CHK-007 (result-cache layer, withdrawn 2026-09-27 — §5).  No cluster code ships until
all five design sections here carry an explicit, non-TBD decision.

Distributed execution targets large frequency-sweep and parameter-sweep
workloads where a single workstation CPU/GPU is the throughput bottleneck.
The design scope is trusted-LAN nodes under operator control (home lab,
university cluster, shared office network).  Public-internet adversarial
networks are out of scope for Phase 6; they are addressed in a later
hardening milestone.

---

## 1. Transport Protocol

**Decision: SSH, with JSON-framed messages over a persistent stdio channel.**

### Rationale

SSH is the only transport that satisfies all three constraints simultaneously:

1. **Zero-infrastructure requirement** — Every Linux/macOS/Windows node already
   has an SSH daemon.  No message broker (NATS, RabbitMQ, gRPC server) needs to
   be installed or maintained on worker nodes.

2. **Proven auth model** — SSH public-key authentication is mature, audited, and
   understood by the operator community that fnec-rust targets.  Adding a
   separate token infrastructure would duplicate identity management.

3. **Portable-Linux support** — Raspberry Pi 4/5 runs `sshd` from Raspberry Pi
   OS out of the box.  The transport requirement imposes no additional
   dependencies on constrained ARM nodes.

### Channel model

The controller opens one SSH connection per worker node.  Over that connection
it spawns the remote worker binary in a single long-lived subprocess:

```
ssh <worker-host> fnec worker --stdio
```

The worker reads newline-delimited JSON task messages from `stdin` and writes
newline-delimited JSON result messages to `stdout`.  Errors and diagnostics are
written to `stderr`, which the SSH channel carries separately. The controller
reads it and shows each line labelled, one line at a time and at most 64 per
worker, as `warning: worker '<label>' stderr: …`; it is never passed through as
it was written, which let a worker write a line of its own (FND-448).

This design avoids any custom port or daemon; the SSH connection itself is the
only network socket.

`stdout` is the protocol channel, and over SSH it is shared with whatever the
remote login shell prints before `exec`ing the worker — a `.bashrc` `echo`, a
`/etc/profile.d` script. That is tolerated: a line that is not the answer to
the task in flight is skipped, and the controller warns once per connection, naming
it and quoting the first lines (§3.3). Keep non-interactive shell startup silent
on stdout (`docs/worker-deployment.md`); a worker that writes 64 such lines for
one task is evicted as not speaking the protocol (FND-326).

### Message framing

Each message is a single UTF-8 JSON object followed by a newline (`\n`).
Messages are never split across lines.  The maximum message size is 4 MiB;
larger payloads (e.g. bulk far-field patterns) are chunked into multiple result
messages tagged with a `chunk_seq` field.

The 4 MiB maximum (`MAX_LINE_BYTES`, newline included) is enforced on both ends
by one bounded read, `nec_worker::protocol::read_bounded_line`: the read itself is
capped, so an over-long line is never allocated, and its tail is drained to the
newline so the next line is read as itself. The worker answers an over-long task
line with a `resource_exhausted` error result (FND-096); the controller skips an
over-long line as a stray (§3.3), the stream being back in sync (FND-331), and
keeps reading for the task's answer.

### Reconnect policy

If an SSH connection drops mid-sweep, the controller marks all in-flight tasks
for that node as failed and redistributes them to remaining nodes or to the
local CPU.  Reconnect is attempted once after a 5-second back-off; if it fails,
the node is removed from the active pool for the duration of the run and a
warning is logged.

---

## 2. AuthN / AuthZ Model

**Decision: SSH public-key authentication (ed25519).  No token or password
paths are supported in the worker protocol.**

### Identity model

Each worker node is identified by its hostname/IP and an ed25519 key pair.  The
controller authenticates to the worker using a key from the operator's SSH agent
or from `~/.ssh/id_ed25519` (standard OpenSSH key discovery order).  No
fnec-specific keyring or certificate authority is introduced.

The worker node must have the controller's public key in its
`~/.ssh/authorized_keys` before any distributed run.  This is a one-time
operator setup step documented in `docs/worker-deployment.md` (PH6-CHK-006
artifact).

### Authorisation scope

The worker node authenticates the *operator*, not individual fnec jobs.  Once
the SSH connection is established, any task submitted over that connection is
accepted.  Job-level authorisation (per-deck ACLs) is out of scope for Phase 6.

### Key management constraints

- **Password auth is disabled** in the worker's `sshd_config`
  (`PasswordAuthentication no`).  The deployment guide enforces this.
- **Agent forwarding is not required** — the controller connects outbound to
  workers; workers never need to reach back to the controller.
- **Host key verification is on** — the controller's SSH invocation passes
  `StrictHostKeyChecking=accept-new` with the user's own `~/.ssh/known_hosts`
  (FND-154): a never-seen worker's key is recorded, a changed key is refused.
  Operators who want no trust-on-first-use window add worker keys to
  `known_hosts` during initial setup. (This section once said `yes`, while the
  code passed `no` with `/dev/null` as the known-hosts file.)

### Future path

If fnec-rust gains a web-facing coordinator role (out of scope for Phase 6), a
short-lived HMAC token layer can be layered on top of the SSH channel without
changing the worker stdio protocol.

---

## 3. Worker Contract

### 3.1 Input format

Each task message is a JSON object with the following mandatory fields:

```jsonc
{
  "task_id": "na-0",               // opaque controller-assigned id: `{deck_hash}-{index}`
  "deck_hash": "<sha256-hex>",     // SHA-256 of the canonical deck bytes
  "deck_bytes": "<base64>",        // full deck, base64-encoded
  "solver_config": {               // serialised SolverConfig struct
    "basis": "hallen-linear",      // the default (FND-504) | "hallen" (the pulse basis, and what an absent field means)
    "ground_model": "none",        // how a real ground is solved: "none" or "rcm" | "sommerfeld" (FND-526)
    "excitation_mode": "voltage_source"
  },
  "frequency_hz": 14.175e6         // single frequency point for this task
}
```

The controller always sends the full deck bytes even on cache-miss paths, so the
worker is stateless between tasks and needs no shared filesystem with the
controller.

### 3.2 Output format

A successful result message:

```jsonc
{
  "task_id": "na-0",               // echoed from the input task
  "status": "ok",
  "frequency_hz": 14.175e6,
  "impedance": {
    "re_ohm": 72.3,
    "im_ohm": -1.7
  },
  "vswr_50": 1.46,
  "feedpoint_current_mag": 0.01384,
  "feedpoint_current_phase_deg": -1.34,
  "exec_used": "cpu",                 // optional; absent from an older worker
  "ground_solved": "rcm",             // optional likewise: "none" | "rcm" | "sommerfeld-applied" | "sommerfeld-declined-resolution"
  "warnings": []                      // optional; caveats the deck earned
}
```

A failed result message:

```jsonc
{
  "task_id": "na-0",
  "status": "error",
  "frequency_hz": 14.175e6,
  "error_code": "singular_matrix",    // machine-readable code
  "error_message": "Z-matrix is singular at 14.175 MHz — check geometry",
  "warnings": []                      // optional; see below
}
```

`warnings` is optional on **both** shapes and defaults to empty, so an older
worker that sends no field still deserialises and an older controller ignores a
newer worker's. That is the only kind of protocol change that is safe in both
directions here, and it is why new `error_code` values are not added instead.

On the error shape it carries the caveats the deck earned *before* the solve
failed: a deck can be both flawed and refused, and without this the flaw is lost
(FND-059). A task refused before the deck is parsed at all — an undecodable
payload — carries none.

Defined `error_code` values:

| Code | Meaning |
|:-----|:--------|
| `singular_matrix` | Z-matrix factorisation failed (NaN/Inf or zero pivot) |
| `parse_error` | Deck failed to parse on the worker — a card the parser recognises carrying a field it cannot read. Free text is *not* this: it parses cleanly and is refused later as `unsupported_config`. Also used for a task line or base64 payload the worker cannot decode. That is a transport fault rather than a deck fault, and the code cannot distinguish them without a new `ErrorCode` — so those messages open with `transport:` and state that **no deck was read** (FND-060) |
| `unsupported_config` | The deck parsed but the worker will not solve it, **or the task asked for something it cannot honour** — a `solver_config.ground_model` it does not know, which the worker refuses rather than discarding (FND-019), or `"sommerfeld"` in the pulse basis (FND-526). Also: a solver config it does not offer, geometry outside the supported class (FND-013) **or that fails to build at all**, an `EX` naming a segment the geometry lacks (FND-021), or **no feedpoint to price** — a plane-wave (`EX 1`/`2`/`3`) receive deck, refused before the matrix fill with a message naming where it solves: the CLI, the GUI's Currents tab, or `fnec_py.solve_currents_deck_str` (FND-049, FND-108). A current source is priced, not refused (FND-051) |
| `resource_exhausted` | Worker ran out of memory |
| `internal` | Catch-all for unexpected panics |

The `SolveError` → `error_code` mapping is **exhaustive** (`crates/nec_worker/src/worker.rs`), so a
new solver error forces a decision here rather than inheriting whichever code a catch-all happened to
name. It stopped being a catch-all in FND-049, after `NoFeedpoint` spent its life crossing the wire as
`parse_error`. New codes are **not** added lightly: `ErrorCode` is an externally-tagged serde enum with
no `#[serde(other)]` fallback, so an unknown variant fails deserialisation of the whole result line,
which the pool then reads as a dead worker and evicts. One deck could cascade an old controller into
draining its pool.

### 3.3 Failure semantics

- **Hard failure** (`status: "error"`): The worker emits the error result and
  then continues waiting for the next task.  It does **not** exit.  The
  controller logs the failure, does not cache the result, and **does not retry**.
  This paragraph said "default: retry once" until 2026-08-31, and the code has
  never retried it: a `status: "error"` line is a statement about the *task*, so
  the worker is healthy and a retry would fail identically.  The doc is corrected
  to the behaviour rather than the behaviour to the doc, because the behaviour is
  the right one (FND-102).

- **Worker crash** (SSH channel closes unexpectedly, or the worker accepts a task
  and does not answer within its deadline): The controller treats the in-flight
  task for that node as failed and the node is removed from the pool.  The task
  is redistributed, but only **twice**: a task that two workers have died holding
  is blamed by name and the remaining pool is kept.  Without that budget one
  deterministic crash walks a task across every node and ends the run with "all
  workers in pool failed" — which is what happened before 2026-08-31.

  A worker that was **unreachable** — connect or write failed, so it never
  received the task — does not count against the task, which may keep looking for
  a live node.

- **Another version** (FND-566): a worker that answers on another mesh, in another
  basis or over another ground than asked, or refuses the request itself (`basis
  '…' not supported in worker`, `solver_config.ground_model = '…' is not
  honoured`), would answer every task of the run so. It is removed with one
  warning, and the task goes on without a strike. Kept, it refused at once and
  took most of a sweep from the workers that could solve it. A refusal of the
  deck is the task's, and the worker stays.

  A mesh too coarse for the surface wave is declined by the controller before any
  task is sent, and its tasks ask for `ground_model` `"none"`: the answer is the
  reflection coefficient's, which a worker of v0.27.1 gives too (FND-569).

- **Worker panic**: An unwinding panic is caught and emitted as
  `error_code: "internal"`, so it takes the hard-failure path above rather than
  closing the channel.  An abort, an OOM kill or a hung GPU device still closes
  it, and those are what the deadline and the retry budget cover.

- **Controller abort** (`Ctrl-C` / `SIGTERM` to the controller): The controller
  sends a `{"cmd": "shutdown"}` message to each worker over the SSH channel,
  then waits up to 2 seconds for graceful exit before closing the SSH connection
  forcibly.  Partially completed tasks are not written to the cache.

- **Result ordering**: Results may arrive out-of-order relative to submission
  order.  The controller matches results to tasks via `task_id`.

- **Pairing an answer with its task** (FND-326): each worker has one task in
  flight, and the controller reads that worker's stdout until a line names it.
  The `task_id` is not a UUID, whatever earlier drafts of this section said:
  the CLI sends `{deck_hash}-{index}` (`na-0`, `na-1`, …), unique within one
  run, and the capability probe a constant — enough under one task in flight.
  The rule, line by line:
  - a line that is not a result (a shell banner, junk), a result naming another
    task (a late answer nobody waits for), a line past the 4 MiB maximum, and a
    line that is not UTF-8 text (FND-439: it used to end the read, so the worker
    read as closed) are **strays**: skipped, and warned about once per worker
    connection with the first lines quoted, cut to 120 bytes and escaped (a
    line that is not text with each byte outside printable ASCII as `\xNN`);
  - a line naming the task, or naming `"unknown"` — the worker's sentinel for a
    task line whose **id** it could not read (a line that is not JSON or has no
    string `task_id`, or is past the maximum, or is not UTF-8 text: FND-060,
    FND-096, FND-441; a line whose id is
    readable is answered with that id, FND-355) — is the task's answer; one
    task in flight makes `"unknown"` unambiguous, and a matcher that skipped it
    would wait out the deadline on a corrupt task and evict a healthy worker;
  - a line naming the task that is not a readable result, a solved (`ok`)
    result for `"unknown"`, and a solved result whose `frequency_hz` is not the
    task's are the task's **unusable** answer: a task fault, the worker stays
    (the frequency is compared to 1e-14 — the worker echoes the `f64` it was sent,
    which v0.27.1 and earlier read back one bit off at times, FND-565;
    an `error` result is not compared, as it carries `0.0` for an unreadable
    task);
  - 64 strays for one task (`MAX_STRAY_LINES`) is a worker fault, as a timeout
    is: evicted, and the task takes a strike. The task's one deadline covers the
    whole read, and a stray past it ends the wait; the controller queues at most
    65 unread lines per worker, so a worker that writes without end waits on
    the controller instead of filling its memory.

  The CLI then checks each solved point's `frequency_hz` against the frequency
  it asked for, a tripwire behind the rule above.

---

## 4. Work-Split Strategy

**Decision: frequency-point-parallel decomposition.  Each frequency point is
one independent unit of work.  Workers pull tasks from a shared queue, one at a
time.**

> **As built, not as designed.** This section specified a capacity-weighted
> round-robin, a pipeline depth of 2, and a local fallback. None of the three
> was built. What shipped is the pull loop described below, and the
> `hosts.toml` keys that were meant to feed the weighting are accepted and
> ignored with a warning (FND-104). The original design text was removed rather
> than kept beside the real one, because a reader of a `living` doc takes it as
> a description of the code.

### Decomposition unit

A single frequency solve (one value of `frequency_hz`) is the smallest unit of
work because:

1. The MoM Z-matrix depends on frequency; there is no sub-frequency
   parallelism within a single solve.
2. A typical sweep has 10–1000 frequency points; that is enough parallelism
   to fill a small cluster without finer decomposition.
3. The deck is small (≤ a few KiB) and the result is small; per-task
   message overhead is negligible relative to solve time above 50 segments.

Geometry parallelism (splitting the segment matrix across nodes) is
architecturally possible but deferred: it is only beneficial above ~5000
segments and adds complex aggregation logic.  It is tracked as a future
extension (not a Phase 6 target).

### Assignment: a pull loop

`WorkerPool::dispatch_batch` gives each worker one thread. Each thread takes the
next unclaimed task index from a shared atomic counter, sends that task to its
worker and **blocks** until the answer comes back, then takes the next. There is
no weight and no scheduler decision: a faster node finishes sooner and so
claims more tasks. The effect is the same one a capacity weight was meant to
produce, and it works from observed speed rather than from a configured number.

### Chunk size and pipeline depth

One task per message, and **one task in flight per worker**. There is no
pre-loaded second task, so a worker sits idle for one round-trip between tasks.
On a LAN with solves above ~50 segments that round-trip is small compared to the
solve itself.

The worker process and the solve are both single-threaded, so a multi-core host
runs one solve at a time. A per-host concurrency setting (several connections to
the same host) would be a real lever, and cheap to add to the pool. It would
need an honestly named key of its own, though. Reusing `cpu_threads_override`
for it would give a field named "CPU threads" the meaning "SSH connections".

### Failure handling, and no local fallback

A worker that cannot be reached is removed from the pool, and its task goes back
on the queue for a survivor. A worker that answers with an unusable result keeps
its place; that task is reported as failed and not retried, since the fault lies
with the task and a retry would fail the same way. If **every** worker is gone
the run fails. There is **no** fallback to a local solve: `--hosts` is
all-or-nothing, as `docs/cli-guide.md` states.

---

## 5. Result-Cache Design — not planned

**Decision (2026-09-27, the maintainer, FND-155): no result cache.** This
section designed a SHA-256-keyed flat-file cache on the controller
(`~/.cache/fnec-rust/result-cache/`, key = SHA-256 of deck bytes, canonical
solver config and frequency; LRU eviction to 512 MiB; `fnec cache` commands; an
integrity check on read). None of it was built. What existed was
`nec_worker::ResultCache`, an in-memory FIFO keyed the same way, which nothing
called — so the "cache hit skips the remote solve" this section promised never
happened on any run. The type, its contract tests and the `sha2` dependency were
removed rather than left looking like a feature, and PH6-CHK-007 is withdrawn.

Why not build it: nobody has asked for it, a distributed sweep re-solves only
what changed when the user changes the deck anyway, and a cache is one more
place a stale answer can come from — the solver has changed values several
times in 2026-09 alone (FND-156/158/159), and every such change would have had
to invalidate it. The full design is in this file's git history if a need
appears.

---

## Design Decision Summary

| Concern | Decision |
|:--------|:---------|
| Transport | SSH stdio; newline-delimited JSON messages |
| AuthN | SSH public-key (ed25519); no password/token path |
| AuthZ | Connection-level; per-job ACLs deferred |
| Worker lifecycle | Long-lived subprocess; stateless between tasks |
| Work decomposition | Frequency-point parallel; one point per task |
| Assignment | Pull loop: each worker claims the next task when it finishes one (as built; the weighted round-robin was never implemented — FND-104) |
| Pipeline depth | 1 task per worker |
| Local fallback | None — `--hosts` is all-or-nothing |
| Result cache | **Not planned** — designed, never built, and withdrawn (§5, FND-155) |

---

## See Also

- [docs/architecture.md](architecture.md) — system-level architecture
- [docs/roadmap.md](roadmap.md) — PH6-CHK-005/006/007 checklist entries
- `docs/worker-deployment.md` — per-node setup guide (PH6-CHK-006 artifact)
- `crates/nec_accel/src/wgpu_device.rs` — GPU dispatch reference for capacity weight rationale
