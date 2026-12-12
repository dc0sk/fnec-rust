#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: scripts/pi-benchmark-summary.sh <benchmark.csv>

Summarize a benchmark CSV produced by scripts/pi-remote-benchmark.sh.

Sections:
  1. Average elapsed_ms grouped by deck, solver, exec_mode
  2. Unique diag_mode values with counts
  3. Sinusoidal rows that fell back to another diag_mode
  4. sin_rel_res min/max by deck and exec_mode for solver=sinusoidal
  5. diag_spread min/max by deck and solver

Notes:
  - Rows with status != ok are ignored in aggregate summaries.
  - The fallback section only prints when mismatches exist.
  - The CSV is read quote-aware (python3 required); a record whose field
    count differs from the header's is refused, exit 1 (FND-443).
EOF
}

format_table() {
  if command -v column >/dev/null 2>&1; then
    column -t -s $'\t'
  else
    cat
  fi
}

if [[ ${1:-} == "-h" || ${1:-} == "--help" ]]; then
  usage
  exit 0
fi

if [[ $# -ne 1 ]]; then
  usage >&2
  exit 1
fi

csv="$1"
if [[ ! -f "${csv}" ]]; then
  echo "error: benchmark CSV not found: ${csv}" >&2
  exit 1
fi

# FND-443: read quote-aware through one converter into TSV for awk.
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
csv_io="${script_dir}/bench_csv_io.py"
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
tsv="${work_dir}/in.tsv"
python3 -I "${csv_io}" to-tsv "${csv}" > "${tsv}" || {
  echo "error: cannot read benchmark CSV ${csv}" >&2
  exit 1
}
fields="$(awk -F'\t' 'NR == 1 { print NF; exit }' "${tsv}")"

echo "--- 1. Average elapsed_ms grouped by deck, solver, exec_mode ---"
awk -F'\t' '
NR > 1 && $6 == "ok" {
  key = $3 "\t" $4 "\t" $13
  sum[key] += $7
  count[key] += 1
}
END {
  for (k in sum) {
    printf "%s\t%.4f\n", k, sum[k] / count[k]
  }
}
' "${tsv}" | LC_ALL=C sort | format_table

echo
echo "--- 2. Unique diag_mode values present, with counts ---"
awk -F'\t' '
NR > 1 {
  count[$8] += 1
}
END {
  for (mode in count) {
    printf "%s\t%d\n", mode, count[mode]
  }
}
' "${tsv}" | LC_ALL=C sort | format_table

echo
echo "--- 3. Rows where solver=sinusoidal and diag_mode != sinusoidal ---"
awk -F'\t' 'NR > 1 && $4 == "sinusoidal" && $8 != "sinusoidal" { print $0 }' "${tsv}" > "${work_dir}/fallback.tsv"
if [[ -s "${work_dir}/fallback.tsv" ]]; then
  # Printed as CSV rows, as they were read.
  python3 -I "${csv_io}" from-tsv --fields "${fields}" < "${work_dir}/fallback.tsv" || {
    echo "error: cannot print the fallback rows as CSV" >&2
    exit 1
  }
else
  echo "None found."
fi

echo
echo "--- 4. For solver=sinusoidal, summarize sin_rel_res min/max by deck and exec_mode ---"
awk -F'\t' '
# "n/a" (not computed, FND-306) is skipped: awk would read it as a perfect 0.
NR > 1 && $6 == "ok" && $4 == "sinusoidal" && $15 != "n/a" {
  key = $3 "\t" $13
  val = $15 + 0.0
  if (!(key in min) || val < min[key]) min[key] = val
  if (!(key in max) || val > max[key]) max[key] = val
}
END {
  for (k in min) {
    printf "%s\t%.6e\t%.6e\n", k, min[k], max[k]
  }
}
' "${tsv}" | LC_ALL=C sort | format_table

echo
echo "--- 5. For all rows, summarize diag_spread min/max by deck and solver ---"
awk -F'\t' '
NR > 1 && $6 == "ok" {
  key = $3 "\t" $4
  val = $14 + 0.0
  if (!(key in min) || val < min[key]) min[key] = val
  if (!(key in max) || val > max[key]) max[key] = val
}
END {
  for (k in min) {
    printf "%s\t%.6e\t%.6e\n", k, min[k], max[k]
  }
}
' "${tsv}" | LC_ALL=C sort | format_table