#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
#
# Known-pass / known-fail cases for `gate-step-log.sh`, the step runner of
# `check-all.sh` (FND-494). Each case runs in a child bash whose log directory
# (FNEC_GATE_LOG_DIR) is a scratch directory, never the real one, so this runs
# inside a gate.
#
#   a. A failing 2000-line step, then a passing one: the failing step's log
#      still has its first line, the printed path exists, and the printed exit
#      status is the step's own (3).
#   b. All steps pass: the run directory is gone.
#   c. Two concurrent failing runs: two directories, each with its own output.
#   d. The log directory is a regular file: "LOG UNWRITABLE", non-zero, and no
#      "FAILED (exit 1)"; a step log that cannot be opened is likewise reported
#      as unwritable, not as the step's exit status.
#   e. N+3 planted run directories: N remain, the newest; a name that is not a
#      run directory is untouched.
#   f. A log directory inside the checkout is refused.
#   g. Structural: no literal tmpfs path in the comment-stripped text of
#      check-all.sh, the helper or .githooks/*; check-all's old step line is the
#      known-fail fixture, the host lock's `${XDG_RUNTIME_DIR:-/tmp}` default the
#      known-pass one.
#
# The scratch directory is removed when every case passes and kept (and named)
# when one fails.
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
HELPER="$ROOT/scripts/gate-step-log.sh"
# Every case names its own log directory; the caller's must not leak in.
unset FNEC_GATE_LOG_DIR FNEC_GATE_LOGS_KEEP
SCRATCH="$(mktemp -d "${HOME}/.cache/test-gate-step-log.XXXXXX")" || exit 1
fail=0
RUN_RE='^[0-9]{8}T[0-9]{6}-[A-Za-z0-9]{6}$'

bad() { echo "FAIL $1" >&2; shift; [[ $# -gt 0 ]] && printf '%s\n' "$@" >&2; fail=1; }

# gate NAME BODY: run BODY as a gate would, in the checkout, logging under
# $SCRATCH/NAME (or FNEC_GATE_LOG_DIR if the caller set one). Prints the output.
gate() {
    local dir="${FNEC_GATE_LOG_DIR:-$SCRATCH/$1}"
    (cd "$ROOT" && FNEC_GATE_LOG_DIR="$dir" bash -c "
        source '$HELPER'
        gate_log_init probe || exit 1
        $2
        gate_log_finish
        [[ \${#FAILED[@]} -eq 0 ]]" 2>&1)
}
# The run directories under DIR, one per line.
runs() { local d; for d in "$1"/*; do [[ -d "$d" && "${d##*/}" =~ $RUN_RE ]] && echo "$d"; done; }

# a. A long failing log survives the next step, under its own exit status.
out="$(gate a "run 'long failure' bash -c 'seq 1 2000; exit 3'; run 'later pass' true")"
log="$(sed -n 's/.*FAILED (exit [0-9]*) — full log: \(.*\) ([0-9]* lines)$/\1/p' <<<"$out")"
if [[ "$out" != *"FAILED (exit 3) — full log: "*"(2000 lines)"* ]]; then
    bad "a: no 'FAILED (exit 3)' with the full path and line count" "$out"
elif [[ ! -f "$log" ]]; then
    bad "a: the printed log path does not exist: $log" "$out"
elif [[ "$(head -1 "$log")" != 1 || "$(wc -l < "$log")" -ne 2000 ]]; then
    bad "a: the kept log lost lines (first '$(head -1 "$log")', $(wc -l < "$log") lines)"
elif [[ "$out" != *"logs kept: "* ]]; then
    bad "a: the run directory was not reported kept" "$out"
fi

# b. A passing run leaves nothing.
out="$(gate b "run one true; run two true")"; rc=$?
if [[ $rc -ne 0 || -n "$(runs "$SCRATCH/b")" ]]; then
    bad "b: exit $rc, run dirs left: $(runs "$SCRATCH/b")" "$out"
fi

# c. Two runs at once, without the host lock: each keeps its own output.
mkdir -p "$SCRATCH/c"
gate c "run step bash -c 'for i in 1 2 3; do echo MARK-one; sleep 0.3; done; exit 1'" > "$SCRATCH/c-one.out" &
p1=$!
gate c "run step bash -c 'for i in 1 2 3; do echo MARK-two; sleep 0.3; done; exit 1'" > "$SCRATCH/c-two.out" &
p2=$!
wait "$p1"; wait "$p2"
mapfile -t dirs < <(runs "$SCRATCH/c")
if [[ ${#dirs[@]} -ne 2 ]]; then
    bad "c: want 2 run dirs, got ${#dirs[@]}"
else
    seen=""
    for d in "${dirs[@]}"; do
        f="$(cat "$d"/01-step.log 2>/dev/null)"
        if [[ "$f" == $'MARK-one\nMARK-one\nMARK-one' ]]; then seen+=one
        elif [[ "$f" == $'MARK-two\nMARK-two\nMARK-two' ]]; then seen+=two
        else bad "c: $d/01-step.log is not one run's own output" "$f"; fi
    done
    [[ "$seen" == onetwo || "$seen" == twoone ]] || bad "c: the two runs' logs are not one each ($seen)"
fi

# d. The log directory cannot be made: refused as unwritable, not as a step.
: > "$SCRATCH/d-file"
out="$(FNEC_GATE_LOG_DIR="$SCRATCH/d-file" gate d "run step true")"; rc=$?
if [[ $rc -eq 0 || "$out" != *"LOG UNWRITABLE"* || "$out" == *"FAILED (exit 1)"* ]]; then
    bad "d: unwritable log dir, exit $rc" "$out"
fi
# ... and a step log that cannot be opened (its run directory replaced by a file).
out="$(gate d2 'rm -rf "$RUN_DIR" && : > "$RUN_DIR"; run step true')"; rc=$?
if [[ $rc -eq 0 || "$out" != *"LOG UNWRITABLE"* || "$out" == *"FAILED (exit"* || "$out" == *ok* ]]; then
    bad "d: unwritable step log, exit $rc" "$out"
fi

# e. Retention: N of N+3 older run dirs remain, the newest; other names stay.
mkdir -p "$SCRATCH/e/not-a-run" "$SCRATCH/e/20000101T000000-short"
for i in 1 2 3 4 5 6; do mkdir -p "$SCRATCH/e/2000010${i}T000000-abcdef"; done
out="$(FNEC_GATE_LOGS_KEEP=3 gate e "run step true")"; rc=$?
got="$(cd "$SCRATCH/e" && printf '%s ' *)"
want="20000101T000000-short 20000104T000000-abcdef 20000105T000000-abcdef 20000106T000000-abcdef not-a-run "
[[ $rc -eq 0 && "$got" == "$want" ]] || bad "e: retention left '$got', want '$want' (exit $rc)" "$out"

# f. Inside the checkout: refused, and nothing made there.
inside="$ROOT/gate-logs-probe-$$"
out="$(FNEC_GATE_LOG_DIR="$inside" gate f "run step true")"; rc=$?
if [[ $rc -eq 0 || "$out" != *"inside the checkout"* || -e "$inside" ]]; then
    bad "f: a log dir inside the checkout was not refused (exit $rc)" "$out"
fi
rm -rf "$inside"

# g. No literal tmpfs path outside comments in a gate script.
tmp_lines() { # FILE...: the non-comment lines naming /tmp/
    sed -E -e '/^[[:space:]]*#/d' -e 's/[[:space:]]#.*$//' "$@" | command grep -n '/tmp/'
}
printf '%s\n' '    if "$@" >/tmp/check-all-step.log 2>&1; then' > "$SCRATCH/g-fail"
printf '%s\n' '# a comment naming /tmp/ is prose' \
    '_hbl_path="${HEAVY_BUILD_LOCK:-${XDG_RUNTIME_DIR:-/tmp}/heavy-build.lock}"' \
    'x=1  # trailing prose about /tmp/' > "$SCRATCH/g-pass"
tmp_lines "$SCRATCH/g-fail" >/dev/null || bad "g: the scan missed the known-fail line"
if hits="$(tmp_lines "$SCRATCH/g-pass")"; then bad "g: the scan flagged a known-pass line" "$hits"; fi
for f in "$ROOT/scripts/check-all.sh" "$HELPER" "$ROOT"/.githooks/*; do
    if hits="$(tmp_lines "$f")"; then bad "g: $f names a /tmp/ path" "$hits"; fi
done

if [[ $fail -ne 0 ]]; then
    echo "scratch kept: $SCRATCH" >&2
    exit 1
fi
rm -rf "$SCRATCH"
echo "gate-step-log self-test OK"
