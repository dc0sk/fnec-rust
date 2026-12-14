#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: scripts/pi-benchmark-summary.sh [--target <name>] <benchmark.csv>

Summarize a benchmark CSV produced by scripts/pi-remote-benchmark.sh,
`fnec --bench-csv` or scripts/pi-benchmark-history.sh: columns are found by
name in the header (FND-450).

Sections:
  1. Average elapsed_ms grouped by deck, solver, exec_mode, over ok runs,
     with runs=N (the ok runs) and failed=N (status != ok); a key whose
     runs all failed is listed with avg n/a (FND-473)
  2. Unique diag_mode values with counts
  3. Sinusoidal ok rows that fell back to another diag_mode
  4. sin_rel_res min/max by deck and exec_mode for solver=sinusoidal
  5. diag_spread min/max by deck and solver

Notes:
  - Rows with status != ok are left out of every average, min and max, and
    section 3; section 1 counts them per key, and section 2 counts all rows.
  - The fallback section only prints when mismatches exist.
  - The CSV is read quote-aware (python3 required); a record whose field
    count differs from the header's is refused, exit 1 (FND-443).
  - A header without deck, solver, status or elapsed_ms is refused, exit 1.
  - A history whose rows carry both elapsed_form values (per-point and
    per-run timings) is refused, exit 1 (FND-454): section 1 would average
    two different quantities.
    A missing exec column reads as cpu; sections 4 and 5 count only numeric
    values, never n/a or an empty cell.
  - A file whose rows name more than one target is refused, exit 1, unless
    --target selects one (FND-452); a file with no target column is one target.
    With --target, a file with rows but none for it, or with no target column,
    is refused. A target is a label (the ssh string or $HOSTNAME), not a
    machine identity.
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

# Whether --target was given is its own flag: an empty target is a target.
target_args=()
if [[ ${1:-} == "--target" ]]; then
  if [[ $# -lt 2 ]]; then
    echo "error: --target requires a name" >&2
    exit 1
  fi
  target_args=(--target "$2")
  shift 2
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
# FND-450: the columns are found by name in the header and projected onto one
# canonical layout, so a local, remote or history file is read alike:
# deck solver status elapsed_ms diag_mode abs_res rel_res exec diag_spread
# sin_rel_res target pulse_rhs ($1..$12 below). Section 3 prints the rows as
# they were read, from the plain conversion: both come from one reader and one
# --target selection, line for line (FND-452).
tsv="${work_dir}/in.tsv"
orig="${work_dir}/orig.tsv"
python3 -I "${csv_io}" project "${csv}" ${target_args[@]+"${target_args[@]}"} > "${tsv}" &&
  python3 -I "${csv_io}" to-tsv "${csv}" ${target_args[@]+"${target_args[@]}"} > "${orig}" || {
  echo "error: cannot read benchmark CSV ${csv}" >&2
  exit 1
}
fields="$(awk -F'\t' 'NR == 1 { print NF; exit }' "${orig}")"

echo "--- 1. Average elapsed_ms grouped by deck, solver, exec_mode ---"
# FND-473: every key is listed, a failed run counted, never dropped: a key
# whose runs all failed shows avg n/a, not nothing.
awk -F'\t' '
NR > 1 {
  key = $1 "\t" $2 "\t" $8
  seen[key] = 1
  if ($3 == "ok") {
    sum[key] += $4
    count[key] += 1
  } else {
    failed[key] += 1
  }
}
END {
  for (k in seen) {
    if (count[k] > 0) {
      printf "%s\t%.4f\truns=%d\tfailed=%d\n", k, sum[k] / count[k], count[k], failed[k]
    } else {
      printf "%s\tn/a\truns=0\tfailed=%d\n", k, failed[k]
    }
  }
}
' "${tsv}" | LC_ALL=C sort | format_table

echo
echo "--- 2. Unique diag_mode values present, with counts ---"
awk -F'\t' '
NR > 1 {
  count[$5] += 1
}
END {
  for (mode in count) {
    printf "%s\t%d\n", mode, count[mode]
  }
}
' "${tsv}" | LC_ALL=C sort | format_table

echo
echo "--- 3. Ok rows where solver=sinusoidal and diag_mode != sinusoidal ---"
awk -F'\t' '
# A failed row has no diag_mode and is not a fallback; section 1 counts it.
side == "p" && FNR > 1 && $3 == "ok" && $2 == "sinusoidal" && $5 != "sinusoidal" { pick[FNR] = 1 }
side == "o" && (FNR in pick) { print $0 }
' side=p "${tsv}" side=o "${orig}" > "${work_dir}/fallback.tsv"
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
# Only a number counts: "n/a" (not computed, FND-306) or an empty cell would
# read as a perfect 0 (FND-450).
function isnum(v) { return v ~ /^[-+]?[0-9]*\.?[0-9]+([eE][-+]?[0-9]+)?$/ }
NR > 1 && $3 == "ok" && $2 == "sinusoidal" && isnum($10) {
  key = $1 "\t" $8
  val = $10 + 0.0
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
function isnum(v) { return v ~ /^[-+]?[0-9]*\.?[0-9]+([eE][-+]?[0-9]+)?$/ }
NR > 1 && $3 == "ok" && isnum($9) {
  key = $1 "\t" $2
  val = $9 + 0.0
  if (!(key in min) || val < min[key]) min[key] = val
  if (!(key in max) || val > max[key]) max[key] = val
}
END {
  for (k in min) {
    printf "%s\t%.6e\t%.6e\n", k, min[k], max[k]
  }
}
' "${tsv}" | LC_ALL=C sort | format_table