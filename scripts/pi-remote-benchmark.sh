#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: scripts/pi-remote-benchmark.sh <ssh-target> [remote-repo-subdir]

Sync the current workspace to a remote Linux host and run repeatable nec-cli
benchmarks on selected corpus decks/solvers. Results are written as CSV.

Arguments:
  ssh-target          Optional remote SSH target, for example: user@192.168.1.10
                      If omitted, FNEC_BENCH_TARGET is used.
  remote-repo-subdir  Optional remote path under HOME
                      (default: FNEC_REMOTE_REPO_SUBDIR or git/fnec-rust);
                      [A-Za-z0-9._-] names joined by /, no . or ..
                      component, else refused before the sync (FND-470)

Environment overrides:
  FNEC_LOCAL_DIR       Local workspace to sync (default: current directory)
  FNEC_BENCH_TARGET    Default SSH target when ssh-target argument is omitted
  FNEC_REMOTE_REPO_SUBDIR
                       Default remote path under HOME (default: git/fnec-rust)
  FNEC_BOOTSTRAP_RUST  Install rustup if cargo is missing (default: 1)
  FNEC_BENCH_DECKS     Space-separated deck paths relative to workspace.
                       Single-frequency decks only: a row is one run, timed
                       whole, so it describes one point. A run that solved
                       more than one point is a fail row with its per-point
                       fields blank, said once, its repeats skipped (FND-462).
                       default: "corpus/dipole-freesp-51seg.nec corpus/dipole-ground-51seg.nec corpus/yagi-5elm-51seg.nec"
  FNEC_BENCH_SOLVERS   Space-separated solver names
                       default: "hallen pulse sinusoidal"
  FNEC_BENCH_EXECS     Space-separated benchmark scenarios:
                       cpu-single | cpu | gpu
                       default: "cpu-single cpu"
                       hybrid is refused (FND-480): a run here times one
                       frequency point (FND-462), and hybrid's GPU lane opens
                       only on a sweep, so a hybrid run is the cpu scenario
                       under another name. Benchmark hybrid locally
                       (fnec --bench-csv, whose run_exec column says hybrid).
                       cpu-single forces RAYON_NUM_THREADS=1 for a stable
                       single-thread baseline while still using --exec cpu.
  FNEC_BENCH_RUNS      Number of repeated runs per deck+solver (default: 3)
  FNEC_BENCH_OUT       Output CSV path (default: tmp/pi-benchmark-<UTC timestamp>.csv)
  FNEC_BENCH_HISTORY   Optional history CSV path. When set, appends FNEC_BENCH_OUT
                       into this persistent history via scripts/pi-benchmark-history.sh,
                       which refuses a history of per-point (local) timings (FND-454).

The CSV is written and read quote-aware (python3 required), so a deck or
target holding a comma or quote survives (FND-443).

Exit status (FND-465):
  0  every run solved; the CSV (and the history, if set) is written
  1  refused or not completed: a usage or input error, an empty deck, solver
     or scenario list, an unknown scenario, a failed sync, toolchain check or
     remote run, rows that are not 14 fields, the history helper missing
     (refused before the sync), or a history append that did not complete;
     no CSV, or a CSV written but the history append not
  2  the CSV (and the history, if set) is written, and some runs failed: they
     are in it as status=fail, counted in the summary as failed=N
EOF
}

if [[ ${1:-} == "-h" || ${1:-} == "--help" ]]; then
  usage
  exit 0
fi

if [[ $# -gt 2 ]]; then
  usage >&2
  exit 1
fi

ssh_target="${1:-${FNEC_BENCH_TARGET:-}}"
remote_repo_subdir="${2:-${FNEC_REMOTE_REPO_SUBDIR:-git/fnec-rust}}"
local_dir="${FNEC_LOCAL_DIR:-$PWD}"
bootstrap_rust="${FNEC_BOOTSTRAP_RUST:-1}"
bench_decks="${FNEC_BENCH_DECKS:-corpus/dipole-freesp-51seg.nec corpus/dipole-ground-51seg.nec corpus/yagi-5elm-51seg.nec}"
bench_solvers="${FNEC_BENCH_SOLVERS:-hallen pulse sinusoidal}"
bench_execs="${FNEC_BENCH_EXECS:-cpu-single cpu}"
bench_runs="${FNEC_BENCH_RUNS:-3}"
out_csv="${FNEC_BENCH_OUT:-tmp/pi-benchmark-$(date -u +%Y%m%dT%H%M%SZ).csv}"
history_csv="${FNEC_BENCH_HISTORY:-}"
out_dir="$(dirname "${out_csv}")"

if [[ -z "${ssh_target}" ]]; then
  echo "error: missing ssh-target argument and FNEC_BENCH_TARGET is not set" >&2
  usage >&2
  exit 1
fi

if [[ ! -f "${local_dir}/Cargo.toml" ]]; then
  echo "error: ${local_dir} does not look like a Cargo workspace root (missing Cargo.toml)" >&2
  exit 1
fi

if ! [[ "${bench_runs}" =~ ^[0-9]+$ ]] || [[ "${bench_runs}" -lt 1 ]]; then
  echo "error: FNEC_BENCH_RUNS must be a positive integer" >&2
  exit 1
fi

# FND-465: checked here, before any sync, so an unknown scenario or an empty
# list is a refusal (exit 1), never a remote exit that loses the rows already
# run, and a run of nothing is not reported as a run that passed.
for pair in "FNEC_BENCH_DECKS=${bench_decks}" "FNEC_BENCH_SOLVERS=${bench_solvers}" "FNEC_BENCH_EXECS=${bench_execs}"; do
  read -r -a words <<<"${pair#*=}"
  if [[ ${#words[@]} -eq 0 ]]; then
    echo "error: ${pair%%=*} is empty: no benchmark runs" >&2
    exit 1
  fi
done
# The remote subdir is a path under the remote home, synced with --delete:
# plain names only (FND-470). A "." or ".." component would point the sync at
# the home itself or above it, and rsync and the remote cd read it through
# the remote shell, where a quote or space breaks it.
if [[ ! "${remote_repo_subdir}" =~ ^[A-Za-z0-9._-]+(/[A-Za-z0-9._-]+)*$ ]] ||
  [[ "/${remote_repo_subdir}/" == */./* || "/${remote_repo_subdir}/" == */../* ]]; then
  echo "error: remote repo subdir must be a relative path of [A-Za-z0-9._-] names, no . or .. component: ${remote_repo_subdir}" >&2
  exit 1
fi

for bench_exec in ${bench_execs}; do
  case "${bench_exec}" in
    cpu-single | cpu | gpu) ;;
    hybrid)
      echo "error: the hybrid scenario is refused here: a remote run times one frequency point (FND-462), and hybrid's GPU lane opens only on a sweep, so it would time the cpu scenario under the name hybrid; benchmark hybrid locally with fnec --bench-csv (FND-480)" >&2
      exit 1
      ;;
    *)
      echo "error: unsupported benchmark exec scenario: ${bench_exec} (FNEC_BENCH_EXECS: cpu-single cpu gpu)" >&2
      exit 1
      ;;
  esac
done

case "${ssh_target}" in
  *$'\t'* | *$'\r'* | *$'\n'*)
    echo "error: ssh-target holds a tab or line break" >&2
    exit 1
    ;;
esac

# FND-443: checked before the Pi run, not after it.
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
csv_io="${script_dir}/bench_csv_io.py"
if ! command -v python3 >/dev/null 2>&1; then
  echo "error: $0 needs python3 to write benchmark CSV" >&2
  exit 1
fi
if [[ ! -f "${csv_io}" ]]; then
  echo "error: missing ${csv_io}" >&2
  exit 1
fi
# A requested history append that cannot happen is refused here, not after
# the run (FND-474). The helper is run with bash, as this script is
# documented to be, so it needs no exec bit.
history_script="${script_dir}/pi-benchmark-history.sh"
if [[ -n "${history_csv}" && ! -f "${history_script}" ]]; then
  echo "error: FNEC_BENCH_HISTORY is set but the history helper is missing: ${history_script}" >&2
  exit 1
fi

mkdir -p "${out_dir}"
work_dir="$(mktemp -d)"
trap 'rm -rf "${work_dir}"' EXIT
raw_tsv="${work_dir}/raw.tsv"

echo "[1/4] Syncing workspace to ${ssh_target}:~/${remote_repo_subdir}"
rsync -az --delete \
  --exclude target \
  --exclude .git \
  "${local_dir}/" "${ssh_target}:~/${remote_repo_subdir}/" || {
  echo "error: syncing the workspace to ${ssh_target} failed" >&2
  exit 1
}

echo "[2/4] Ensuring Rust toolchain on ${ssh_target}"
# ssh forwards its stdin to the remote command: these checks get none, or a
# caller looping `while read host; do ...; done < hosts` would lose the rest
# of its list to the first host (FND-471).
if [[ "${bootstrap_rust}" == "1" ]]; then
  ssh -o BatchMode=yes "${ssh_target}" '
    set -e
    if [[ ! -x "$HOME/.cargo/bin/cargo" ]]; then
      curl https://sh.rustup.rs -sSf | sh -s -- -y
    fi
    . "$HOME/.cargo/env"
    rustc -V
    cargo -V
  ' </dev/null || {
    echo "error: the Rust toolchain check on ${ssh_target} failed" >&2
    exit 1
  }
else
  ssh -o BatchMode=yes "${ssh_target}" '
    set -e
    . "$HOME/.cargo/env"
    rustc -V
    cargo -V
  ' </dev/null || {
    echo "error: the Rust toolchain check on ${ssh_target} failed" >&2
    exit 1
  }
fi

# One POSIX single-quoted word for the remote login shell, whatever the value
# holds (FND-470): each ' becomes '\''. A deck or solver with a quote reached
# the remote command as a quote of its own and broke or rewrote it.
sq() { printf "'%s'" "${1//\'/\'\\\'\'}"; }

echo "[3/4] Running remote benchmarks"
remote_rc=0
ssh -o BatchMode=yes "${ssh_target}" \
  "REMOTE_REPO_SUBDIR=$(sq "${remote_repo_subdir}") BENCH_DECKS=$(sq "${bench_decks}") BENCH_SOLVERS=$(sq "${bench_solvers}") BENCH_EXECS=$(sq "${bench_execs}") BENCH_RUNS=$(sq "${bench_runs}") bash -s" <<'EOF' > "${raw_tsv}" || remote_rc=$?
set -euo pipefail

# Each run's output goes to a directory of this run's own (FND-466). A fixed
# /tmp/fnec_out.txt was shared by every run on the host: a concurrent run read
# the other's diag line, and another user's file made every redirect fail, so
# every run read as failed with no diagnostic.
scratch="$(mktemp -d)"
trap 'rm -rf "${scratch}"' EXIT

extract_field() {
  local key="$1"
  local diag_line="$2"
  awk -v k="${key}=" '{ for (i = 1; i <= NF; i++) { if (index($i, k) == 1) { sub(k, "", $i); print $i; exit } } }' <<<"${diag_line}"
}

. "$HOME/.cargo/env"
cd "$HOME/${REMOTE_REPO_SUBDIR}"
# The body arrives on stdin (bash -s): a child that read stdin here, before
# the loop, would eat the loop and the run would return no rows (FND-471).
cargo build -q -p nec-cli </dev/null

for deck in ${BENCH_DECKS}; do
  for solver in ${BENCH_SOLVERS}; do
    for bench_exec in ${BENCH_EXECS}; do
      case "${bench_exec}" in
        cpu-single)
          exec_arg="cpu"
          bench_rayon="1"
          bench_stub_gpu="0"
          ;;
        cpu)
          exec_arg="cpu"
          bench_rayon=""
          bench_stub_gpu="0"
          ;;
        gpu)
          exec_arg="gpu"
          bench_rayon=""
          bench_stub_gpu="1"
          ;;
        *)
          echo "error: unsupported benchmark exec scenario: ${bench_exec}" >&2
          exit 2
          ;;
      esac

      run=1
      while [[ "${run}" -le "${BENCH_RUNS}" ]]; do
        ts="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
        start_ns="$(date +%s%N)"
        status="ok"

        if [[ -n "${bench_rayon}" ]]; then
          export RAYON_NUM_THREADS="${bench_rayon}"
        else
          unset RAYON_NUM_THREADS || true
        fi
        export FNEC_ACCEL_STUB_GPU="${bench_stub_gpu}"

        basis_args=()
        # The basis by name: the device solves pulse only, and the history was
        # timed in it.
        if [[ "${solver}" == "hallen" ]]; then basis_args=(--hallen-basis pulse); fi
        if ! target/debug/fnec --solver "${solver}" "${basis_args[@]}" --experimental-solver --exec "${exec_arg}" "${deck}" </dev/null >"${scratch}/out.txt" 2>"${scratch}/err.txt"; then
          status="fail"
        fi

        end_ns="$(date +%s%N)"
        elapsed_ms="$(( (end_ns - start_ns) / 1000000 ))"

        # One row is one run, so it describes one frequency point: a run that
        # printed more than one diag line solved a sweep, and its first line
        # would stand for every point, hiding a later fallback from the drift
        # gate (FND-462). It fails, with its per-point fields blank, whatever
        # fnec's own status; a sweep with a failed point prints fewer lines,
        # but fnec then fails, so its row is a fail row already.
        diag_count="$(awk '/^diag: / { n++ } END { print n + 0 }' "${scratch}/err.txt")"
        multi_point=0
        diag_line=""
        if [[ "${diag_count}" -gt 1 ]]; then
          multi_point=1
          status="fail"
          echo "error: ${deck} solved ${diag_count} frequency points (solver=${solver} exec=${bench_exec}); the remote form records one row per run, so it takes single-frequency decks only (FND-462)" >&2
        else
          diag_line="$(awk '/^diag: / { print; exit }' "${scratch}/err.txt" || true)"
        fi
        mode="$(extract_field mode "${diag_line}")"
        pulse_rhs="$(extract_field pulse_rhs "${diag_line}")"
        freq_mhz="$(extract_field freq_mhz "${diag_line}")"
        abs_res="$(extract_field abs_res "${diag_line}")"
        rel_res="$(extract_field rel_res "${diag_line}")"
        diag_spread="$(extract_field diag_spread "${diag_line}")"
        sin_rel_res="$(extract_field sin_rel_res "${diag_line}")"

        printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' \
          "${ts}" "${deck}" "${solver}" "${run}" "${status}" "${elapsed_ms}" \
          "${mode}" "${pulse_rhs}" "${freq_mhz}" "${abs_res}" "${rel_res}" "${bench_exec}" "${diag_spread}" "${sin_rel_res}"

        # The deck does not become single-frequency on a repeat: one fail row
        # and one message per (deck, solver, exec), not one per run.
        if [[ "${multi_point}" -eq 1 ]]; then
          break
        fi
        run="$((run + 1))"
      done
    done
  done
done
EOF
# The remote body's own status (cargo's 101, ssh's 255, a scenario guard's 2)
# is not passed through: 2 means "written, with failed runs" (FND-465).
if [[ "${remote_rc}" -ne 0 ]]; then
  echo "error: the remote benchmark run on ${ssh_target} did not complete (exit ${remote_rc}); no CSV written" >&2
  exit 1
fi
# A run of nothing is not a run that passed (FND-465); the lists are checked
# above, so this is the remote side returning no rows.
if [[ ! -s "${raw_tsv}" ]]; then
  echo "error: the remote benchmark run on ${ssh_target} returned no rows; no CSV written" >&2
  exit 1
fi

echo "[4/4] Writing CSV to ${out_csv}"
# The remote rows are TSV with 14 fields; the target goes in as field 2. awk on
# tabs keeps an empty field (a failed run has no diag values), where an IFS read
# collapsed consecutive tabs and shifted every later column. The target reaches
# awk through ENVIRON, never -v, which would read escapes.
{
  printf 'timestamp_utc\ttarget\tdeck\tsolver\trun\tstatus\telapsed_ms\tdiag_mode\tpulse_rhs\tfreq_mhz\tabs_res\trel_res\texec_mode\tdiag_spread\tsin_rel_res\n'
  BENCH_TARGET="${ssh_target}" awk -F'\t' '{ print $1 "\t" ENVIRON["BENCH_TARGET"] substr($0, length($1) + 1) }' "${raw_tsv}"
} > "${work_dir}/rows.tsv"
if ! python3 -I "${csv_io}" from-tsv --fields 15 < "${work_dir}/rows.tsv" > "${work_dir}/out.csv"; then
  kept="${out_csv}.raw.tsv"
  cp "${raw_tsv}" "${kept}"
  echo "error: the remote rows are not 14 tab-separated fields each; kept them in ${kept}" >&2
  exit 1
fi
mv "${work_dir}/out.csv" "${out_csv}"

echo "Benchmark summary (averages over ok runs; failed runs counted, FND-465):"
python3 -I "${csv_io}" to-tsv "${out_csv}" > "${work_dir}/out.tsv" || {
  echo "error: cannot read back ${out_csv}" >&2
  exit 1
}
awk -F'\t' '
  NR == 1 { next }
  {
    key = $3 "\t" $4 "\t" ((NF >= 13 && $13 != "") ? $13 : "cpu")
    seen[key] = 1
  }
  # Any status but ok is a failed run: counted, never averaged.
  $6 != "ok" { failed[key] += 1; next }
  {
    count[key] += 1
    total[key] += $7
    if (!(key in min) || $7 < min[key]) {
      min[key] = $7
    }
    if (!(key in max) || $7 > max[key]) {
      max[key] = $7
    }
  }
  END {
    # runs= is the ok runs the average is over; a key whose runs all failed
    # is listed too, with n/a, not left out.
    for (k in seen) {
      split(k, parts, "\t")
      if (count[k] > 0) {
        printf "  deck=%s solver=%s exec=%s runs=%d avg_ms=%.1f min_ms=%d max_ms=%d failed=%d\n", parts[1], parts[2], parts[3], count[k], total[k] / count[k], min[k], max[k], failed[k]
      } else {
        printf "  deck=%s solver=%s exec=%s runs=0 avg_ms=n/a min_ms=n/a max_ms=n/a failed=%d\n", parts[1], parts[2], parts[3], failed[k]
      }
    }
  }
' "${work_dir}/out.tsv"

echo "CSV written: ${out_csv}"

# Said before the history append, which can refuse under set -e (FND-465).
read -r failed_runs all_runs < <(awk -F'\t' 'NR > 1 { n++; if ($6 != "ok") f++ } END { print f + 0, n + 0 }' "${work_dir}/out.tsv")
if [[ "${failed_runs}" -gt 0 ]]; then
  echo "error: ${failed_runs} of ${all_runs} runs failed; the CSV holds them as status=fail" >&2
fi

if [[ -n "${history_csv}" ]]; then
  # Its own status is not passed through: 2 means "written, with failed
  # runs" here (FND-474), and a failure inside it can be any status.
  history_rc=0
  bash "${history_script}" append "${out_csv}" "${history_csv}" || history_rc=$?
  if [[ "${history_rc}" -ne 0 ]]; then
    echo "error: the history append to ${history_csv} did not complete (exit ${history_rc}); the CSV is written: ${out_csv}" >&2
    exit 1
  fi
  # The history is the record: a failed run is kept in it, not left out.
  if [[ "${failed_runs}" -gt 0 ]]; then
    echo "note: appended to ${history_csv}, including ${failed_runs} failed rows" >&2
  fi
fi

if [[ "${failed_runs}" -gt 0 ]]; then
  exit 2
fi
