#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
#
# The full local gate, across BOTH cargo trees (FND-024): every check the CI
# workflow runs, run the same way (FND-066). The one CI job left out by default
# is coverage, an instrumented rebuild of the whole suite; `--coverage` adds it.
# An earlier version called itself "the full local gate" while omitting eight CI
# checks, the bindings pytest among them — which was then believed to be
# CI-only and cost two CI round trips on stale pinned values.
#
# `bindings/fnec_py` is deliberately excluded from the workspace — it is a cdylib
# with its own lockfile — so every `--workspace` command run at the root skips it
# entirely. That makes the obvious local gate a liar: `cargo fmt --all --check` at
# the root exits 0 on an unformatted bindings crate, and CI then fails on it.
# Measured, both directions:
#
#     misformat in crates/nec_solver   root `fmt --all --check` = 1   bindings = 1
#     misformat in bindings/fnec_py    root `fmt --all --check` = 0   bindings = 1
#
# The asymmetry is the whole trick: the bindings crate pulls the workspace crates
# in as *path* dependencies, so ONE `cargo fmt --all --check` run from
# `bindings/fnec_py` covers both trees, while the root run covers only its own.
# That is why the fmt step below runs there and not at the root.
#
# Usage:  scripts/check-all.sh [--fast] [--coverage]
#   --fast       skip the test suites (fmt, clippy, audit/deny and the doc checkers)
#   --coverage   also run CI's coverage gate (cargo llvm-cov, >= 75% lines)

set -uo pipefail

cd "$(dirname "$0")/.."
ROOT="$PWD"
FAST=0
COVERAGE=0
for arg in "$@"; do
    case "$arg" in
        --fast) FAST=1 ;;
        --coverage) COVERAGE=1 ;;
        *) echo "unknown argument: $arg" >&2; exit 2 ;;
    esac
done

# Mark this checkout as having a gate in flight, for the whole run. The gate reads
# the tree at every step, so an edit or commit made meanwhile (in any file) leaves
# a verdict that belongs to no state of the repo. On 2026-10-13 an agent `sed -i`'d
# a source file while its own sabotage run was live. The marker is a flock taken by
# hold-checkout.sh from the agent-skills repo; a guard-inflight PreToolUse hook then
# denies edits here until the gate exits. It is re-entrant through HOLD_CHECKOUT, so
# a gate wrapper that already holds it (or the pre-push hook under one) passes
# straight through. A second gate on this checkout while one runs is refused (75).
# Where the helper is absent (CI, another host), the gate runs as before.
HOLD="${FNEC_HOLD_CHECKOUT:-$HOME/git/coding-agent-skills/scripts/hooks/hold-checkout.sh}"
if [ -z "${HOLD_CHECKOUT:-}" ] && [ -x "$HOLD" ]; then
    exec "$HOLD" "$ROOT" -- "$ROOT/scripts/check-all.sh" "$@"
fi

# Queue behind any other heavy build on this machine, in any project, rather
# than race it for RAM. See the helper for why this is host-wide.
# shellcheck source=scripts/host-build-lock.sh
source "$ROOT/scripts/host-build-lock.sh" "check-all"

# GPU tests decide "skip or fail" and "re-run or fail" through nec_accel::gpu_test
# (FND-215). On a host with a GPU the suite has passed on (scripts/gpu-host.sh:
# amdgpu or nvidia; FND-419 — it asked nvidia-smi alone, so an AMD host never
# required one), a test that sees none fails instead of skipping; and each
# one-off re-run after a driver fault (FND-190) is logged, so a passing gate
# still reports it.
# shellcheck source=scripts/gpu-host.sh
source "$ROOT/scripts/gpu-host.sh"
gpu_host_decide /sys/class/drm
echo "GPU required: $([[ ${FNEC_GPU_REQUIRED-} == 1 ]] && echo yes || echo no) ($GPU_HOST_REASON)"
# For the kernel's GPU-fault lines at the end; journalctl's own time format.
GATE_START="$(date '+%Y-%m-%d %H:%M:%S')"

# Each step's output goes to its own file in this run's own directory, under
# ~/.cache/fnec/gate-logs/ (FNEC_GATE_LOG_DIR overrides): a failing step's full
# log is kept and named, a passing run leaves nothing behind (FND-494). It used
# to be one fixed file on the tmpfs that the next step truncated (FND-186).
# shellcheck source=scripts/gate-step-log.sh
source "$ROOT/scripts/gate-step-log.sh"
gate_log_init "$@" || exit 1
echo "gate logs: $RUN_DIR"
# The re-run log lives in the run directory too: a fixed path was shared by
# every gate on the host (FND-494).
GPU_RERUN_LOG="$RUN_DIR/gpu-reruns.log"
if ! { : > "$GPU_RERUN_LOG"; } 2>/dev/null; then
    echo "LOG UNWRITABLE $GPU_RERUN_LOG"
    exit 1
fi
export FNEC_GPU_RERUN_LOG="$GPU_RERUN_LOG"

pytest_bindings() {
    # Where cargo builds the binding: its own target/ by default, or wherever
    # CARGO_TARGET_DIR or a .cargo/config.toml sends it (a worktree's build output
    # belongs outside the worktree).
    local target
    target="$(cd "$ROOT/bindings/fnec_py" && cargo metadata --format-version 1 --no-deps |
        python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')" || return 1
    local venv="$target/pytest-venv" module="$target/pytest-module"
    if ! "$venv/bin/python" -c 'import pytest' 2>/dev/null; then
        python3 -m venv "$venv" && "$venv/bin/pip" install -q pytest || return 1
    fi
    (cd "$ROOT/bindings/fnec_py" && PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1 cargo build -q) || return 1
    mkdir -p "$module" &&
        cp "$target/debug/libfnec_py.so" "$module/fnec_py.abi3.so" || return 1
    PYTHONPATH="$module" "$venv/bin/python" -m pytest -q "$ROOT/bindings/fnec_py/tests"
}

# One invocation, both trees — see the note above.
run "fmt (both trees)" bash -c "cd '$ROOT/bindings/fnec_py' && cargo fmt --all --check"

run "clippy (workspace)" cargo clippy --workspace --all-targets -- -D warnings

# The Windows build's own code (FND-438: the active-code-page decoder, the only
# unsafe code in nec-cli) compiles nowhere else, so it is checked and linted for
# the Windows target here and in CI. A host without the target fails here, by
# name, rather than skip it: `rust-toolchain.toml` lists it, and
# `rustup target add x86_64-pc-windows-gnu` installs it. The binary and its unit
# tests (`--profile test` checks in test mode); the integration tests are Unix-only.
run "clippy (nec-cli, x86_64-pc-windows-gnu)" bash -c \
    'command -v rustup >/dev/null || { echo "rustup is not installed; the Windows target check needs it"; exit 1; }
     rustup target list --installed | command grep -qx x86_64-pc-windows-gnu ||
         { echo "the x86_64-pc-windows-gnu target is not installed: rustup target add x86_64-pc-windows-gnu"; exit 1; }
     cargo clippy --locked --target x86_64-pc-windows-gnu -p nec-cli --bin fnec --profile test -- -D warnings'

# pyo3 0.23 supports CPython up to 3.13; a newer local interpreter makes the build
# fail outright. CI pins 3.13 and must NOT set this — it is a local escape hatch,
# not something to gate on.
run "clippy (fnec_py)" bash -c \
    "cd '$ROOT/bindings/fnec_py' && PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1 cargo clippy --all-targets -- -D warnings"

if [[ $FAST -eq 0 ]]; then
    run "test (workspace)" cargo test --workspace

    # The bindings crate is outside the workspace, so `cargo test --workspace`
    # never reached it and NOTHING ran its Rust tests — `clippy --all-targets`
    # above compiles them and walks away. CI runs pytest against a built wheel,
    # which needs maturin and an interpreter pyo3 supports; these run anywhere.
    # Same asymmetry as the fmt note at the top of this file (FND-024).
    run "test (fnec_py)" bash -c \
        "cd '$ROOT/bindings/fnec_py' && PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1 cargo test"

    # CI's pytest, without maturin: a scratch venv under target/ (off the tmpfs,
    # ignored by git) and the cargo-built library copied onto PYTHONPATH under
    # the name Python imports. The first run needs network for `pip install`.
    run "pytest (fnec_py)" pytest_bindings

    # Checks the counts in docs/project/test-catalog.md against what the
    # harness lists; it builds nothing the suite above has not already built.
    run "test-catalog counts" python3 scripts/check-test-catalog-counts.py
fi

run "cargo audit" cargo audit
run "cargo deny" cargo deny check bans licenses sources

# Rule D also against this branch's PR base branch, so a stacked branch's
# rewrite of its parent's rows is red here, not after the parent merges
# (FND-491). The helper says where the name came from; empty is main alone.
LEDGER_REF="$(bash scripts/ledger-base-ref.sh)"
run "check-findings-ledger" python3 scripts/check-findings-ledger.py \
    ${LEDGER_REF:+--base-ref "$LEDGER_REF"}
for c in check-changelog-headings check-path-inventory \
         check-release-tags check-binding-version check-hooks-take-lock \
         check-physical-constants check-scratch-paths \
         check-json-string-interpolation check-env-var \
         check-linear-basis-uses; do
    run "$c" python3 "scripts/$c.py"
done
# Local too: the hooks and this script lint with the `rustc` on PATH, so a
# host a version ahead of the pin gates with a clippy CI does not run (FND-149).
run "toolchain pin (CI + local)" python3 scripts/check-toolchain-pin.py --local
run "SBOM describes the version" python3 scripts/check-sbom-version.py

# The three CI enforces that this script did not, so a stale artifact could only
# ever be caught after a push. All three are --check modes of generators, so the
# fix when one fails is to run the generator without --check and commit.
#
# Found the hard way: the corpus provenance stamps for three LD cases still said
# "produced in 0.3.0 on 2026-04-30" after FND-122 re-derived them on 2026-08-29,
# and the first thing to notice was a red `docs contract` job on the PR. Those
# stamps ARE the evidence-expiry mechanism — a validation dated before the change
# it validates is exactly what they exist to surface — so a stale one is a real
# defect, not paperwork.
run "docs frontmatter" bash scripts/validate-docs-frontmatter.sh
run "traceability matrix fresh" python3 scripts/gen-traceability-matrix.py --check
run "corpus provenance fresh" python3 scripts/derive-corpus-provenance.py --check

# The one checker with a committed self-test, and it only ran in CI — so a defect
# in the checker itself reached a release and was found by reading its output by
# hand (FND-062). A gate whose own test runs somewhere else is a gate you trust
# for reasons you cannot see locally.
run "check-release-tags self-test" python3 scripts/test-check-release-tags.py
# On a scratch lock file, so it runs inside this gate while the gate holds the
# real one (the re-entrancy it checks is what lets it).
run "host-build-lock self-test" bash scripts/test-host-build-lock.sh
# A failing step's full log survives later steps and concurrent gates, and no
# gate script names a literal tmpfs path (FND-494).
run "gate-step-log self-test" bash scripts/test-gate-step-log.sh
run "corpus provenance self-test" python3 scripts/test-derive-corpus-provenance.py
run "check-asset-platform self-test" python3 scripts/test-check-asset-platform.py
run "unreleased-empty self-test" python3 scripts/test-check-changelog-unreleased-empty.py
run "mint-resolve self-test" python3 scripts/test-mint-resolve.py
run "mint-ci-verdict self-test" python3 scripts/test-mint-ci-verdict.py
run "physical-constants self-test" python3 scripts/test-check-physical-constants.py
run "test-catalog rows self-test" python3 scripts/test-check-test-catalog-rows.py
# Ran only in benchmark-dashboard.yml, where nobody read it fail open (FND-351).
run "benchmark-gate self-test" bash scripts/test-benchmark-gate.sh
# The Pi benchmark scripts read and write CSV quote-aware (FND-443).
run "pi-benchmark CSV self-test" bash scripts/test-pi-benchmark-csv.sh
# The container builds mount a scratch copy and their own caches, each :Z, never
# the checkout (FND-451, FND-483); stub podman, no build.
run "container-build self-test" bash scripts/test-container-build.sh
# An apostrophe inside a single-quoted program (awk, python -c) ends the shell
# quoting. With an even number the shell still parses and the program is
# spliced silently, so `bash -n` and a self-test may not see it (FND-459).
# Only SC1011; a host without shellcheck fails here rather than skip.
run "shellcheck SC1011 (quote ended)" bash -c \
    'command -v shellcheck >/dev/null || { echo "shellcheck is not installed"; exit 1; }
     git ls-files -z "*.sh" | xargs -0 shellcheck -i SC1011'
run "findings-ledger self-test" python3 scripts/test-check-findings-ledger.py
run "scratch-paths self-test" python3 scripts/test-check-scratch-paths.py
run "json-string-interpolation self-test" python3 scripts/test-check-json-string-interpolation.py
run "env-var self-test" python3 scripts/test-check-env-var.py
run "linear-basis-uses self-test" python3 scripts/test-check-linear-basis-uses.py
run "gpu-host self-test" python3 scripts/test-gpu-host.py
run "nec2c-converged-series self-test" python3 scripts/test-nec2c-converged-series.py
# The Hallén gate's nec2c limits (FND-504): the self-test, then `check`, which
# refits the committed limits.json from its points; neither needs nec2c.
run "nec2c-limit self-test" python3 scripts/test-nec2c-limit.py
run "nec2c limits fresh" python3 scripts/nec2c-limit.py check
# The development families', beside the gate's (PR 8a): DR, which PR 8b's linear solve
# is held to before P8's one run, and DL, printed only. Not gate rows.
run "nec2c development limits fresh" python3 scripts/nec2c-limit.py check \
    --families-file apps/nec-cli/tests/data/hallen-dev/families.json \
    --limits apps/nec-cli/tests/data/hallen-dev/limits.json
# Its per-deck references (PR 3): the generator's self-test, then `check`, which
# regenerates every deck byte for byte and re-derives refs.json's verdicts; no nec2c.
run "hallen-gate-refs self-test" python3 scripts/test-hallen-gate-refs.py
run "hallen-gate decks and refs fresh" python3 scripts/hallen-gate-refs.py check
run "hallen-dev decks and refs fresh" python3 scripts/hallen-gate-refs.py check \
    --data apps/nec-cli/tests/data/hallen-dev

# Against the merge base, so it sees the doc-regression half — a doc comment can
# only come adrift from an item *relative to* where that item was documented.
BASE="$(git merge-base HEAD origin/main 2>/dev/null || echo '')"
if [[ -n "$BASE" ]]; then
    run "check-doc-attachment" python3 scripts/check-doc-attachment.py --base "$BASE"
    # CI runs this on pull requests, against the PR base; the merge base is
    # the local equivalent.
    run "version-bump docs" bash scripts/check-version-bump-docs.sh "$BASE" HEAD
else
    run "check-doc-attachment" python3 scripts/check-doc-attachment.py
fi

if [[ $COVERAGE -eq 1 ]]; then
    run "coverage (>= 75% lines)" cargo llvm-cov --workspace --summary-only --fail-under-lines 75
fi

echo
reruns=$(wc -l < "$GPU_RERUN_LOG")
echo "GPU re-runs after a driver fault (FND-190): $reruns; GPU required: $([[ ${FNEC_GPU_REQUIRED-} == 1 ]] && echo yes || echo no) ($GPU_HOST_REASON)"
sed 's/^/    /' "$GPU_RERUN_LOG"
# A GPU test failing on a faulted device reads as the code under test failing:
# 2026-12-07, amdgpu ring timeouts failed one test on commits that had passed.
# Where a step failed or a test re-ran, print the kernel's GPU-fault lines since
# the gate started, or say why they could not be read.
if [[ ${#FAILED[@]} -gt 0 || $reruns -gt 0 ]]; then
    if ! command -v journalctl >/dev/null 2>&1; then
        echo "kernel GPU faults: journalctl not available, not checked"
    elif ! klog="$(journalctl -k --since "$GATE_START" --no-pager -q 2>&1)"; then
        echo "kernel GPU faults: the kernel log could not be read: ${klog%%$'\n'*}"
    else
        faults="$(grep -E 'ring .* timeout|GPU reset|device wedged|NVRM: Xid' <<<"$klog" || true)"
        if [[ -z "$faults" ]]; then
            echo "kernel GPU faults since the gate started: none"
        else
            echo "kernel GPU faults since the gate started: $(wc -l <<<"$faults") — read these before the failures above"
            head -20 <<<"$faults" | sed 's/^/    /'
        fi
    fi
    # Each amdgpu card's state now — not at the fault, but a clock held low or
    # memory overcommitted persists (FND-423: 2026-12-07's timeouts came 116 s
    # apart until a reboot).
    for dev in /sys/class/drm/card[0-9]*/device; do
        [[ -r $dev/pp_dpm_sclk ]] || continue
        card="${dev%/device}"
        sclk="$(grep '\*' "$dev/pp_dpm_sclk" 2>/dev/null | tr -s ' ' | tr -d '\n')"
        busy="$(cat "$dev/gpu_busy_percent" 2>/dev/null)"
        mib() { local v; v="$(cat "$1" 2>/dev/null)" && echo "$((v >> 20))" || echo "?"; }
        echo "GPU ${card##*/} now: sclk ${sclk:-?}, busy ${busy:-?} %," \
            "VRAM $(mib "$dev/mem_info_vram_used")/$(mib "$dev/mem_info_vram_total") MiB," \
            "GTT $(mib "$dev/mem_info_gtt_used")/$(mib "$dev/mem_info_gtt_total") MiB"
    done
fi
# After the re-run summary above has read its log from the run directory.
gate_log_finish
if [[ ${#FAILED[@]} -eq 0 ]]; then
    echo "all gates passed"
    exit 0
fi
echo "FAILED: ${FAILED[*]}"
exit 1
