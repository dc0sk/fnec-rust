#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'EOF'
Usage:
  scripts/pi-benchmark-history.sh append <benchmark.csv> [history.csv]
  scripts/pi-benchmark-history.sh trend <history.csv>

Commands:
  append  Append one benchmark CSV into a persistent history CSV.
          If history.csv is omitted, defaults to benchmarks/pi-benchmark-history.csv.

  trend   Summarize trend per (deck, solver, exec_mode, target) from history CSV
          snapshots; two targets are two trends, never averaged (FND-452).
          Output columns:
            deck, solver, exec_mode, target, snapshots,
            first_avg_ms, latest_avg_ms, delta_pct,
            latest_timestamp_utc, latest_git_sha, latest_source_csv

History CSV schema:
  ingested_at_utc,git_sha,source_csv,<original benchmark CSV columns...>

Notes:
  - Only rows with status=ok are used by trend.
  - The benchmark CSV must be produced by scripts/pi-remote-benchmark.sh.
  - Supports both current header (`timestamp_utc,...,exec_mode,...`) and
    legacy local header (`timestamp_unix_ms,...,exec,...`). The legacy form is
    what `fnec --bench-csv` prints on stderr; its `bench_csv:` line prefix
    is stripped when the header carries it (every record must then carry
    it), and a header repeated mid-file (one per fnec run) is skipped.
  - CSV is read and written quote-aware (python3 required), so a deck or path
    holding a comma or quote survives (FND-443). A file with a record whose
    field count differs from its header's is refused whole, exit 1, and the
    history is left untouched.
EOF
}

# FND-443: CSV is read quote-aware through one converter into TSV for awk,
# and written back through it.
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
csv_io="${script_dir}/bench_csv_io.py"
need_csv_io() {
  if ! command -v python3 >/dev/null 2>&1; then
    echo "error: $0 needs python3 to read benchmark CSV" >&2
    exit 1
  fi
  if [[ ! -f "${csv_io}" ]]; then
    echo "error: missing ${csv_io}" >&2
    exit 1
  fi
  work_dir="$(mktemp -d)"
  trap 'rm -rf "${work_dir}"' EXIT
}
to_tsv() {
  python3 -I "${csv_io}" to-tsv "$1" > "$2" || {
    echo "error: cannot read benchmark CSV $1" >&2
    exit 1
  }
}
from_tsv() {
  python3 -I "${csv_io}" from-tsv --fields "$1" || {
    echo "error: cannot write CSV" >&2
    exit 1
  }
}

default_history="benchmarks/pi-benchmark-history.csv"

if [[ ${1:-} == "-h" || ${1:-} == "--help" || $# -eq 0 ]]; then
  usage
  exit 0
fi

cmd="$1"
shift

case "${cmd}" in
  append)
    if [[ $# -lt 1 || $# -gt 2 ]]; then
      usage >&2
      exit 1
    fi

    in_csv="$1"
    history_csv="${2:-${default_history}}"

    if [[ ! -f "${in_csv}" ]]; then
      echo "error: benchmark CSV not found: ${in_csv}" >&2
      exit 1
    fi

    in_header="$(head -n 1 "${in_csv}")"
    current_csv_header='timestamp_utc,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,freq_mhz,abs_res,rel_res,exec_mode,diag_spread,sin_rel_res'
    legacy_header='timestamp_unix_ms,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,exec,freq_mhz,abs_res,rel_res,diag_spread,sin_rel_res'
    format=""
    if [[ "${in_header}" == "${current_csv_header}" ]]; then
      format="current"
    elif [[ "${in_header}" == "${legacy_header}" ]]; then
      format="legacy"
    else
      echo "error: unsupported benchmark CSV header in ${in_csv}" >&2
      echo "expected one of:" >&2
      echo "  ${current_csv_header}" >&2
      echo "  ${legacy_header}" >&2
      exit 1
    fi

    history_header='ingested_at_utc,git_sha,source_csv,timestamp_utc,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,freq_mhz,abs_res,rel_res,exec_mode,diag_spread,sin_rel_res'
    if [[ -f "${history_csv}" ]]; then
      existing_history_header="$(head -n 1 "${history_csv}")"
      if [[ "${existing_history_header}" != "${history_header}" ]]; then
        echo "error: history CSV header mismatch in ${history_csv}" >&2
        echo "expected: ${history_header}" >&2
        echo "actual:   ${existing_history_header}" >&2
        exit 1
      fi
    fi

    ingested_at="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
    git_sha="$(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
    source_name="${in_csv}"
    case "${source_name}" in
      *$'\t'* | *$'\r'* | *$'\n'*)
        echo "error: benchmark CSV path holds a tab or line break: ${source_name}" >&2
        exit 1
        ;;
    esac

    # Everything is converted and checked before the history is touched, and
    # the rows land with one append: a refusal leaves the history as it was.
    need_csv_io
    to_tsv "${in_csv}" "${work_dir}/in.tsv"
    # Values reach awk through ENVIRON, never -v, which would read escapes
    # (a path holding `\t` would gain a tab).
    export BENCH_TS="${ingested_at}" BENCH_SHA="${git_sha}" BENCH_SRC="${source_name}"
    if [[ "${format}" == "current" ]]; then
      awk -F'\t' '
        NR == 1 { next }
        {
          printf "%s\t%s\t%s\t%s\n", ENVIRON["BENCH_TS"], ENVIRON["BENCH_SHA"], ENVIRON["BENCH_SRC"], $0
        }
      ' "${work_dir}/in.tsv" > "${work_dir}/rows.tsv"
    else
      # legacy local format: exec column appears before freq/abs/rel and
      # timestamp is in unix-ms form; normalize both field order and timestamp.
      awk -F'\t' '
        function iso_from_unix_ms(ms, sec, cmd, out) {
          sec = int(ms / 1000)
          cmd = "date -u -d @" sec " +%Y-%m-%dT%H:%M:%SZ"
          cmd | getline out
          close(cmd)
          return out
        }
        NR == 1 { next }
        {
          iso_ts = iso_from_unix_ms($1 + 0)
          printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n",
            ENVIRON["BENCH_TS"], ENVIRON["BENCH_SHA"], ENVIRON["BENCH_SRC"],
            iso_ts, $2, $3, $4, $5, $6, $7,
            $8, $9, $11, $12, $13, $10, $14, $15
        }
      ' "${work_dir}/in.tsv" > "${work_dir}/rows.tsv"
    fi
    from_tsv 18 < "${work_dir}/rows.tsv" > "${work_dir}/rows.csv"

    mkdir -p "$(dirname "${history_csv}")"
    if [[ ! -f "${history_csv}" ]]; then
      printf '%s\n' "${history_header}" > "${history_csv}"
    fi
    cat "${work_dir}/rows.csv" >> "${history_csv}"

    echo "Appended benchmark rows from ${in_csv} to ${history_csv}"
    ;;

  trend)
    if [[ $# -ne 1 ]]; then
      usage >&2
      exit 1
    fi

    history_csv="$1"
    if [[ ! -f "${history_csv}" ]]; then
      echo "error: history CSV not found: ${history_csv}" >&2
      exit 1
    fi

    if ! head -n 1 "${history_csv}" | grep -q '^ingested_at_utc,git_sha,source_csv,timestamp_utc,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,freq_mhz,abs_res,rel_res,exec_mode,diag_spread,sin_rel_res$'; then
      echo "error: unsupported history CSV header in ${history_csv}" >&2
      exit 1
    fi

    need_csv_io
    to_tsv "${history_csv}" "${work_dir}/history.tsv"
    tmp_agg="${work_dir}/agg.tsv"

    # Aggregate one snapshot row per (source_csv, git_sha, deck, solver,
    # exec_mode, target); the target goes last, after the timestamp.
    awk -F'\t' '
      NR == 1 { next }
      $9 != "ok" { next }
      {
        snapshot = $3 "\t" $2 "\t" $6 "\t" $7 "\t" $16 "\t" $5
        count[snapshot] += 1
        sum[snapshot] += $10
        if (!(snapshot in min) || $10 < min[snapshot]) {
          min[snapshot] = $10
        }
        if (!(snapshot in max) || $10 > max[snapshot]) {
          max[snapshot] = $10
        }
        if (!(snapshot in latest_ts) || $4 > latest_ts[snapshot]) {
          latest_ts[snapshot] = $4
        }
      }
      END {
        for (k in count) {
          split(k, p, "\t")
          avg = sum[k] / count[k]
          printf "%s\t%s\t%s\t%s\t%s\t%.6f\t%s\t%s\n", p[1], p[2], p[3], p[4], p[5], avg, latest_ts[k], p[6]
        }
      }
    ' "${work_dir}/history.tsv" | LC_ALL=C sort -t $'\t' -k3,3 -k4,4 -k5,5 -k8,8 -k7,7 > "${tmp_agg}"

    {
      echo "deck,solver,exec_mode,target,snapshots,first_avg_ms,latest_avg_ms,delta_pct,latest_timestamp_utc,latest_git_sha,latest_source_csv" | tr ',' '\t'
      awk -F'\t' '
        {
          src = $1
          sha = $2
          deck = $3
          solver = $4
          exec_mode = $5
          avg = $6 + 0.0
          ts = $7
          target = $8
          combo = deck "\t" solver "\t" exec_mode "\t" target

          if (!(combo in seen)) {
            seen[combo] = 1
            snaps[combo] = 1
            first[combo] = avg
            latest[combo] = avg
            latest_ts[combo] = ts
            latest_sha[combo] = sha
            latest_src[combo] = src
            next
          }

          snaps[combo] += 1
          latest[combo] = avg
          latest_ts[combo] = ts
          latest_sha[combo] = sha
          latest_src[combo] = src
        }
        END {
          for (combo in seen) {
            split(combo, p, "\t")
            delta = "n/a"
            if (first[combo] != 0) {
              delta = sprintf("%+.2f%%", ((latest[combo] - first[combo]) / first[combo]) * 100.0)
            }
            printf "%s\t%s\t%s\t%s\t%d\t%.3f\t%.3f\t%s\t%s\t%s\t%s\n", p[1], p[2], p[3], p[4], snaps[combo], first[combo], latest[combo], delta, latest_ts[combo], latest_sha[combo], latest_src[combo]
          }
        }
      ' "${tmp_agg}" | LC_ALL=C sort
    } | from_tsv 11
    ;;

  *)
    echo "error: unknown command: ${cmd}" >&2
    usage >&2
    exit 1
    ;;
esac