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
            latest_timestamp_utc, latest_git_sha, latest_source_csv,
            first_failed, latest_failed, elapsed_form
          A snapshot is one (source_csv, git_sha) of a combo. Its average is
          over its ok runs; its failed runs (status != ok) are counted. The
          latest snapshot is the latest even when all its runs failed: then
          latest_avg_ms is n/a and the sha and source name it (FND-473).
          first_avg_ms is the earliest snapshot with an ok run, n/a (and
          first_failed n/a) when none has one; delta_pct is n/a when either
          average is n/a or the first is 0. elapsed_form is the history's
          one form (below).

History CSV schema:
  ingested_at_utc,git_sha,source_csv,<original benchmark CSV columns...>,elapsed_form

  elapsed_form says what elapsed_ms timed (FND-454): `point` for a local
  file (`fnec --bench-csv`: fnec's solve time of one frequency point), `run`
  for a remote one (pi-remote-benchmark.sh: the wall clock of a whole fnec
  run). A history holds one form: append refuses a file of the other form,
  exit 1, and trend refuses a history whose rows carry both. Keep one history
  per form. A history written before FND-454 has no elapsed_form column and
  is refused by append and trend: nothing in its rows tells the two forms
  apart. If you know which form it holds, add an elapsed_form column with
  point or run on every row.

Notes:
  - trend averages ok rows only and counts the others per snapshot.
  - The benchmark CSV must be produced by scripts/pi-remote-benchmark.sh or
    `fnec --bench-csv`.
  - Supports both current header (`timestamp_utc,...,exec_mode,...`) and
    legacy local header (`timestamp_unix_ms,...,exec,...`), with or without its
    last column run_exec (FND-478). A local row whose run_exec is hybrid goes in
    with exec_mode hybrid, the key a remote hybrid row has, not the device a
    race gave the point; one whose device is gpu(cpu-fallback) is warned about
    (the lane retired). The legacy form is
    what `fnec --bench-csv` prints on stderr; its `bench_csv:` line prefix
    is stripped when the header carries it (every record must then carry
    it, FND-477: the header is checked after the prefix is stripped), and a
    header repeated mid-file (one per fnec run) is skipped.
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

history_header='ingested_at_utc,git_sha,source_csv,timestamp_utc,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,freq_mhz,abs_res,rel_res,exec_mode,diag_spread,sin_rel_res,elapsed_form'
# The header written before FND-454: its rows do not say what elapsed_ms timed.
old_history_header='ingested_at_utc,git_sha,source_csv,timestamp_utc,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,freq_mhz,abs_res,rel_res,exec_mode,diag_spread,sin_rel_res'

old_history_refused() {
  echo "error: $1 was written before FND-454: its rows do not record whether elapsed_ms timed a frequency point (local form) or a whole run (remote form), and nothing in them tells the two apart" >&2
  echo "  start a new history, or, if you know which form it holds, add an elapsed_form column with point or run on every row" >&2
  exit 1
}

# The elapsed_form values a history TSV's rows carry (field 19), sorted and
# space-separated: empty for no rows. A value other than point or run is
# refused.
history_forms() {
  awk -F'\t' '
    NR == 1 { next }
    $19 != "point" && $19 != "run" {
      printf "error: history row %d has elapsed_form \"%s\", not point or run\n", NR, $19 > "/dev/stderr"
      bad = 1
      exit
    }
    { seen[$19] = 1 }
    END {
      if (bad) exit 1
      out = ""
      if ("point" in seen) out = "point"
      if ("run" in seen) out = out (out == "" ? "" : " ") "run"
      print out
    }
  ' "$1"
}

form_words() {
  case "$1" in
    point) echo "per-point timings (local form)" ;;
    run) echo "per-run timings (remote form)" ;;
    *) echo "per-point and per-run timings" ;;
  esac
}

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

    # The header is read after the converter has stripped fnec's bench_csv:
    # prefix and a BOM (FND-477): the raw first line of a file the help says
    # is accepted carried the prefix and matched no header.
    need_csv_io
    to_tsv "${in_csv}" "${work_dir}/in.tsv"
    in_header="$(head -n 1 "${work_dir}/in.tsv" | tr '\t' ',')"
    current_csv_header='timestamp_utc,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,freq_mhz,abs_res,rel_res,exec_mode,diag_spread,sin_rel_res'
    legacy_header='timestamp_unix_ms,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,exec,freq_mhz,abs_res,rel_res,diag_spread,sin_rel_res'
    # The local header since FND-478: the run's schedule, run_exec, last.
    run_exec_header="${legacy_header},run_exec"
    format=""
    if [[ "${in_header}" == "${current_csv_header}" ]]; then
      format="current"
      elapsed_form="run"
    elif [[ "${in_header}" == "${legacy_header}" || "${in_header}" == "${run_exec_header}" ]]; then
      format="legacy"
      elapsed_form="point"
    else
      echo "error: unsupported benchmark CSV header in ${in_csv}" >&2
      echo "expected one of:" >&2
      echo "  ${current_csv_header}" >&2
      echo "  ${legacy_header}" >&2
      echo "  ${run_exec_header}" >&2
      exit 1
    fi

    if [[ -f "${history_csv}" ]]; then
      existing_history_header="$(head -n 1 "${history_csv}")"
      if [[ "${existing_history_header}" == "${old_history_header}" ]]; then
        old_history_refused "${history_csv}"
      fi
      if [[ "${existing_history_header}" != "${history_header}" ]]; then
        echo "error: history CSV header mismatch in ${history_csv}" >&2
        echo "expected: ${history_header}" >&2
        echo "actual:   ${existing_history_header}" >&2
        exit 1
      fi
      # One history, one form (FND-454): per-point and per-run timings
      # averaged together are not one quantity.
      to_tsv "${history_csv}" "${work_dir}/history.tsv"
      held="$(history_forms "${work_dir}/history.tsv")"
      if [[ -n "${held}" && "${held}" != "${elapsed_form}" ]]; then
        echo "error: ${history_csv} holds $(form_words "${held}"); ${in_csv} holds $(form_words "${elapsed_form}"): keep them in separate histories (FND-454)" >&2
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
    # Values reach awk through ENVIRON, never -v, which would read escapes
    # (a path holding `\t` would gain a tab).
    export BENCH_TS="${ingested_at}" BENCH_SHA="${git_sha}" BENCH_SRC="${source_name}" BENCH_FORM="${elapsed_form}"
    if [[ "${format}" == "current" ]]; then
      awk -F'\t' '
        NR == 1 { next }
        {
          printf "%s\t%s\t%s\t%s\t%s\n", ENVIRON["BENCH_TS"], ENVIRON["BENCH_SHA"], ENVIRON["BENCH_SRC"], $0, ENVIRON["BENCH_FORM"]
        }
      ' "${work_dir}/in.tsv" > "${work_dir}/rows.tsv"
    else
      # legacy local format: exec column appears before freq/abs/rel and
      # timestamp is in unix-ms form; normalize both field order and timestamp.
      # A row whose run_exec ($16, FND-478) is hybrid goes in under exec_mode
      # hybrid, the key a remote hybrid row has: its device ($10) is the lane a
      # race gave it. A lane point that fell back retired the lane, which the
      # key no longer shows, so it is said.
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
          ex = $10
          if ($16 == "hybrid") {
            ex = "hybrid"
            if ($10 == "gpu(cpu-fallback)" && !((($3) SUBSEP ($4)) in retired)) {
              retired[$3, $4] = 1
              printf "warning: %s %s: the hybrid run\047s GPU lane fell back to the CPU, so its lane retired; rows from it are kept under exec_mode hybrid (FND-478)\n", $3, $4 > "/dev/stderr"
            }
          }
          printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n",
            ENVIRON["BENCH_TS"], ENVIRON["BENCH_SHA"], ENVIRON["BENCH_SRC"],
            iso_ts, $2, $3, $4, $5, $6, $7,
            $8, $9, $11, $12, $13, ex, $14, $15, ENVIRON["BENCH_FORM"]
        }
      ' "${work_dir}/in.tsv" > "${work_dir}/rows.tsv"
    fi
    from_tsv 19 < "${work_dir}/rows.tsv" > "${work_dir}/rows.csv"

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

    existing_history_header="$(head -n 1 "${history_csv}")"
    if [[ "${existing_history_header}" == "${old_history_header}" ]]; then
      old_history_refused "${history_csv}"
    fi
    if [[ "${existing_history_header}" != "${history_header}" ]]; then
      echo "error: unsupported history CSV header in ${history_csv}" >&2
      exit 1
    fi

    need_csv_io
    to_tsv "${history_csv}" "${work_dir}/history.tsv"
    # One form per trend (FND-454): a history whose rows carry both (two
    # histories concatenated) would average two different quantities.
    held="$(history_forms "${work_dir}/history.tsv")"
    if [[ "${held}" == *" "* ]]; then
      echo "error: ${history_csv} holds per-point and per-run timings; elapsed_ms is not one quantity across them: keep one form per history (FND-454)" >&2
      exit 1
    fi
    export BENCH_FORM="${held}"
    tmp_agg="${work_dir}/agg.tsv"

    # Aggregate one snapshot row per (source_csv, git_sha, deck, solver,
    # exec_mode, target); the target goes after the timestamp, the failed
    # count last, so the sort keys below keep their fields. Every row forms
    # its snapshot, a failed one too (FND-473): a snapshot whose runs all
    # failed is kept, with avg n/a, not dropped.
    awk -F'\t' '
      NR == 1 { next }
      {
        snapshot = $3 "\t" $2 "\t" $6 "\t" $7 "\t" $16 "\t" $5
        seen[snapshot] = 1
        if ($9 == "ok") {
          count[snapshot] += 1
          sum[snapshot] += $10
        } else {
          failed[snapshot] += 1
        }
        if (!(snapshot in latest_ts) || $4 > latest_ts[snapshot]) {
          latest_ts[snapshot] = $4
        }
      }
      END {
        for (k in seen) {
          split(k, p, "\t")
          avg = "n/a"
          if (count[k] > 0) {
            avg = sprintf("%.6f", sum[k] / count[k])
          }
          printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%d\n", p[1], p[2], p[3], p[4], p[5], avg, latest_ts[k], p[6], failed[k]
        }
      }
    ' "${work_dir}/history.tsv" | LC_ALL=C sort -t $'\t' -k3,3 -k4,4 -k5,5 -k8,8 -k7,7 > "${tmp_agg}"

    {
      echo "deck,solver,exec_mode,target,snapshots,first_avg_ms,latest_avg_ms,delta_pct,latest_timestamp_utc,latest_git_sha,latest_source_csv,first_failed,latest_failed,elapsed_form" | tr ',' '\t'
      awk -F'\t' '
        # An average is carried as text and tested for n/a before any
        # arithmetic: n/a + 0 is 0, and n/a != 0 is true (FND-473).
        {
          combo = $3 "\t" $4 "\t" $5 "\t" $8
          seen[combo] = 1
          snaps[combo] += 1
          # The earliest snapshot with an ok run.
          if (!(combo in first) && $6 != "n/a") {
            first[combo] = $6
            first_failed[combo] = $9
          }
          latest[combo] = $6
          latest_failed[combo] = $9
          latest_ts[combo] = $7
          latest_sha[combo] = $2
          latest_src[combo] = $1
        }
        END {
          for (combo in seen) {
            split(combo, p, "\t")
            f = "n/a"
            ff = "n/a"
            if (combo in first) {
              f = sprintf("%.3f", first[combo] + 0.0)
              ff = first_failed[combo]
            }
            l = "n/a"
            if (latest[combo] != "n/a") {
              l = sprintf("%.3f", latest[combo] + 0.0)
            }
            delta = "n/a"
            if (f != "n/a" && l != "n/a" && first[combo] + 0.0 != 0) {
              delta = sprintf("%+.2f%%", ((latest[combo] - first[combo]) / first[combo]) * 100.0)
            }
            printf "%s\t%s\t%s\t%s\t%d\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n", p[1], p[2], p[3], p[4], snaps[combo], f, l, delta, latest_ts[combo], latest_sha[combo], latest_src[combo], ff, latest_failed[combo], ENVIRON["BENCH_FORM"]
          }
        }
      ' "${tmp_agg}" | LC_ALL=C sort
    } | from_tsv 14
    ;;

  *)
    echo "error: unknown command: ${cmd}" >&2
    usage >&2
    exit 1
    ;;
esac