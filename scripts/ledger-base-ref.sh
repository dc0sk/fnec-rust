#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
#
# The branch check-all passes to `check-findings-ledger.py --base-ref` (FND-491):
# the base branch of this branch's open PR, so rule D also sees a stacked
# parent's rows, as CI sees them through `github.base_ref`. Prints the name on
# stdout (empty: judge against main alone) and where it came from on stderr.
#
#   1. LEDGER_BASE_REF, if set and not empty (`main` says "not stacked").
#   2. `gh pr view --json baseRefName,state`, used only when the PR is OPEN (a
#      merged PR's base branch is gone or stale), under `timeout`, so an offline
#      host or a hung gh costs seconds, not the gate.
#   3. Otherwise empty, with the reason. The checker then judges rule D against
#      main alone -- today's behaviour, never a weaker one -- and names any
#      origin/ branch HEAD carries beyond main.
#
# The checker itself never calls gh, so its self-test stays hermetic; this
# script is tested there with a stub gh on PATH.

set -uo pipefail

if [[ -n "${LEDGER_BASE_REF:-}" ]]; then
    echo "ledger change base: $LEDGER_BASE_REF (LEDGER_BASE_REF)" >&2
    echo "$LEDGER_BASE_REF"
    exit 0
fi
if ! json="$(timeout 10 gh pr view --json baseRefName,state 2>/dev/null)"; then
    echo "ledger change base: main (gh pr view failed or timed out: no PR for this branch, offline, detached HEAD or no gh)" >&2
    exit 0
fi
if ! parsed="$(python3 -c '
import json, sys
d = json.loads(sys.argv[1])
print(d["state"], d["baseRefName"])
' "$json" 2>/dev/null)"; then
    echo "ledger change base: main (gh pr view printed no state and base branch)" >&2
    exit 0
fi
state="${parsed%% *}"
name="${parsed#* }"
if [[ $state != OPEN ]]; then
    echo "ledger change base: main (this branch's PR is $state, not OPEN)" >&2
    exit 0
fi
echo "ledger change base: $name (base branch of this branch's open PR, gh)" >&2
echo "$name"
