# shellcheck shell=bash
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
#
# Sourced, not run: the step runner of `scripts/check-all.sh`, and where each
# step's output goes (FND-494). Sourced because a step may be a shell function
# of the caller (check-all's `pytest_bindings`).
#
# Every step used to write one fixed file on the tmpfs, print its last 25 lines
# on a failure, and have the next step truncate it, so a failing step's full log
# was gone before anyone could read it (FND-186, and again 2026-12-15, FND-485).
# Now:
#
#   gate_log_init [ARGS...]   make this run's own directory under
#       ${FNEC_GATE_LOG_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/fnec/gate-logs},
#       named <YYYYmmddTHHMMSS>-<6 chars>, with run.txt (checkout, HEAD, ARGS,
#       start time); prune the run directories that sort older than this one to
#       the newest ${FNEC_GATE_LOGS_KEEP:-10}, touching no other name. Refuses
#       (returns 1) on a log directory inside the checkout or one it cannot
#       create. Sets RUN_DIR, FAILED=() and the step counter.
#   run NAME CMD...           run one step into $RUN_DIR/NN-<slug>.log. A pass
#       prints "ok" and removes the log; a failure prints the step's own exit
#       status, the log's full path and line count, and its last 25 lines, and
#       keeps it. A log that cannot be opened is reported as such ("LOG
#       UNWRITABLE"), the step is not run, and it counts as failed — never as the
#       step's exit status.
#   gate_log_finish           no step failed: remove $RUN_DIR; otherwise keep it
#       and say where. There is deliberately no EXIT trap that deletes: a killed
#       run's directory is evidence.

# The run-directory name: what prune may touch, and nothing else.
_GATE_RUN_RE='^[0-9]{8}T[0-9]{6}-[A-Za-z0-9]{6}$'

gate_log_init() {
    local top base keep name d
    if ! top="$(git rev-parse --show-toplevel 2>/dev/null)" || [[ -z "$top" ]]; then
        echo "gate logs: cannot find the checkout root from $PWD; refusing" >&2
        return 1
    fi
    top="$(realpath -m "$top")"
    base="$(realpath -m "${FNEC_GATE_LOG_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/fnec/gate-logs}")"
    if [[ "$base" == "$top" || "$base" == "$top"/* ]]; then
        echo "gate logs: $base is inside the checkout $top (git add would sweep it up); refusing" >&2
        return 1
    fi
    keep="${FNEC_GATE_LOGS_KEEP:-10}"
    if ! [[ "$keep" =~ ^[0-9]+$ ]]; then
        echo "gate logs: FNEC_GATE_LOGS_KEEP=$keep is not a whole number; refusing" >&2
        return 1
    fi
    if ! mkdir -p "$base" 2>/dev/null ||
        ! RUN_DIR="$(mktemp -d "$base/$(date +%Y%m%dT%H%M%S)-XXXXXX" 2>/dev/null)" ||
        ! { printf 'checkout: %s\nHEAD: %s\nargs: %s\nstarted: %s\n' \
                "$top" "$(git rev-parse HEAD 2>/dev/null || echo '?')" "$*" \
                "$(date '+%Y-%m-%d %H:%M:%S %z')" > "$RUN_DIR/run.txt"; } 2>/dev/null; then
        echo "LOG UNWRITABLE $base" >&2
        return 1
    fi
    name="${RUN_DIR##*/}"
    # Older run directories, newest first; keep the first $keep.
    local older=()
    for d in "$base"/*; do
        [[ -d "$d" && ! -L "$d" ]] || continue
        d="${d##*/}"
        [[ "$d" =~ $_GATE_RUN_RE && "$d" < "$name" ]] && older+=("$d")
    done
    if [[ ${#older[@]} -gt $keep ]]; then
        mapfile -t older < <(printf '%s\n' "${older[@]}" | LC_ALL=C sort -r)
        for d in "${older[@]:$keep}"; do
            rm -rf -- "${base:?}/$d"
        done
    fi
    FAILED=()
    GATE_STEP=0
    export RUN_DIR
}

run() {
    local name="$1"; shift
    local log status lines
    GATE_STEP=$((GATE_STEP + 1))
    log="$RUN_DIR/$(printf '%02d' "$GATE_STEP")-$(printf '%s' "$name" | tr -c 'A-Za-z0-9' '-').log"
    printf '%-34s' "$name"
    if ! { : > "$log"; } 2>/dev/null; then
        echo "LOG UNWRITABLE $log"
        FAILED+=("$name (log unwritable)")
        return 0
    fi
    "$@" > "$log" 2>&1
    status=$?
    if [[ $status -eq 0 ]]; then
        echo "ok"
        rm -f -- "$log"
    else
        lines="$(wc -l < "$log")"
        echo "FAILED (exit $status) — full log: $log ($lines lines)"
        tail -25 "$log" | sed 's/^/    /'
        FAILED+=("$name")
    fi
}

gate_log_finish() {
    if [[ ${#FAILED[@]} -eq 0 ]]; then
        rm -rf -- "${RUN_DIR:?}"
    else
        echo "logs kept: $RUN_DIR"
    fi
}
