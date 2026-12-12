#!/usr/bin/env bash
# FND-443: the Pi benchmark scripts read and write CSV quote-aware. A deck,
# target or path holding a comma or a quote survives every script, a malformed
# file is refused whole with exit 1 (never 2 or 3, the compare gate's verdicts),
# and a refusal leaves no partial output and no partial history.
#
# Usage: scripts/test-pi-benchmark-csv.sh
# PI_SCRIPTS_DIR runs the scripts from another directory (sabotage copies).
# Exit code: 0 when every check passes, 1 otherwise.
set -euo pipefail

S="${PI_SCRIPTS_DIR:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)}"
tmp="$(mktemp -d)"
trap 'rm -rf "${tmp}"' EXIT
failures=0

check() { # name, command...
  local name="$1"
  shift
  if "$@"; then
    echo "ok   ${name}"
  else
    echo "FAIL ${name}"
    failures=$((failures + 1))
  fi
}

# Python with the CSV file as argv[1] and the expression code on stdin.
pyc() { python3 -I - "$@"; }

# Writes rows (a Python list of lists) as CSV with python's csv.writer, the
# bytes fnec's own writer is pinned to (FND-432).
write_csv() { # path, python-literal rows
  python3 -I -c '
import csv, sys, ast
rows = ast.literal_eval(sys.argv[2])
with open(sys.argv[1], "w", newline="", encoding="utf-8", errors="surrogateescape") as f:
    csv.writer(f, lineterminator="\n").writerows(rows)
' "$1" "$2"
}

CUR='["timestamp_utc","target","deck","solver","run","status","elapsed_ms","diag_mode","pulse_rhs","freq_mhz","abs_res","rel_res","exec_mode","diag_spread","sin_rel_res"]'
LEG='["timestamp_unix_ms","target","deck","solver","run","status","elapsed_ms","diag_mode","pulse_rhs","exec","freq_mhz","abs_res","rel_res","diag_spread","sin_rel_res"]'
D1='a,b.nec'
D2='a,"b".nec'

# --- 1. The converter -------------------------------------------------------
io="${S}/bench_csv_io.py"
python3 -I -c '
import sys
# A deck holding U+2028 and a form feed (str.splitlines splits both), and one
# byte that is not UTF-8.
rows = [b"h1,deck,h3\n", b"1,\"a,\"\"b\"\".nec\",x\n", b"2,q|x.nec,y\n",
        "3,u v\x0cw,z\n".encode(), b"4,n\xffu.nec,z\n", b"\n"]
open(sys.argv[1], "wb").write(b"".join(rows))
' "${tmp}/conv.csv"
rt_ok() {
  LC_ALL=C python3 -I "${io}" to-tsv "${tmp}/conv.csv" > "${tmp}/conv.tsv" &&
    LC_ALL=C python3 -I "${io}" from-tsv --fields 3 < "${tmp}/conv.tsv" > "${tmp}/conv.out" &&
    pyc "${tmp}/conv.csv" "${tmp}/conv.out" <<'PY'
import sys
a = open(sys.argv[1], "rb").read().rstrip(b"\n")
b = open(sys.argv[2], "rb").read().rstrip(b"\n")
sys.exit(0 if a == b else 1)
PY
}
check "converter round-trips quotes, U+2028, a form feed, a non-UTF-8 byte and a trailing blank line" rt_ok

refused_whole() { # csv-bytes-python-literal
  python3 -I -c 'import sys, ast; open(sys.argv[1], "wb").write(ast.literal_eval(sys.argv[2]))' "${tmp}/bad.csv" "$1"
  local rc=0
  python3 -I "${io}" to-tsv "${tmp}/bad.csv" > "${tmp}/bad.out" 2>/dev/null || rc=$?
  [[ "${rc}" -eq 1 && ! -s "${tmp}/bad.out" ]]
}
check "converter refuses a tab in the last record, exit 1, nothing written" refused_whole 'b"h1,h2\n1,2\n3,\"a\tb\"\n"'
check "converter refuses a ragged last record, exit 1, nothing written" refused_whole 'b"h1,h2\n1,2\n3,4,5\n"'
from_tsv_refused() {
  local rc=0
  printf 'a\tb\nc\td\ne\n' | python3 -I "${io}" from-tsv --fields 2 > "${tmp}/ft.out" 2>/dev/null || rc=$?
  [[ "${rc}" -eq 1 && ! -s "${tmp}/ft.out" ]]
}
check "from-tsv refuses a short last line, exit 1, nothing written" from_tsv_refused

# --- 2. history append, legacy (fnec's own --bench-csv) ---------------------
write_csv "${tmp}/legacy.csv" "[${LEG},
 ['1700000000000','local','${D2}','hallen','1','ok','12','hallen','','cpu-single','14.2','1e-3','3e-3','0.5','5e-5'],
 ${LEG},
 ['1700000001000','local','plain.nec','hallen','1','ok','13','hallen','','cpu-single','14.2','1e-3','4e-3','0.6','6e-5']]"
hist="${tmp}/h/history.csv"
legacy_ok() {
  "${S}/pi-benchmark-history.sh" append "${tmp}/legacy.csv" "${hist}" > /dev/null &&
    pyc "${hist}" "${D2}" <<'PY'
import csv, sys
rows = list(csv.reader(open(sys.argv[1], newline="")))
assert len(rows) == 3, rows                       # header + 2 rows, header skipped
assert all(len(r) == 18 for r in rows), rows
r = rows[1]
assert r[5] == sys.argv[2], r                      # deck
assert r[14] == "3e-3" and r[17] == "5e-5", r      # rel_res, sin_rel_res
assert r[15] == "cpu-single", r                    # exec_mode
assert all(x[8] != "status" for x in rows[1:]), rows
PY
}
check "legacy append keeps a quoted deck, its columns, and skips a repeated header" legacy_ok

malformed_keeps_history() {
  local before
  before="$(md5sum < "${hist}")"
  write_csv "${tmp}/legacy-bad.csv" "[${LEG},
   ['1700000002000','local','x.nec','hallen','1','ok','12','hallen','','cpu-single','14.2','1e-3','3e-3','0.5','5e-5'],
   ['1700000003000','local','x.nec','hallen','1','ok','12']]"
  local rc=0
  "${S}/pi-benchmark-history.sh" append "${tmp}/legacy-bad.csv" "${hist}" > /dev/null 2>&1 || rc=$?
  [[ "${rc}" -eq 1 && "$(md5sum < "${hist}")" == "${before}" ]]
}
check "a malformed input is refused, exit 1, history byte-identical" malformed_keeps_history

no_header_only_history() {
  local rc=0
  "${S}/pi-benchmark-history.sh" append "${tmp}/legacy-bad.csv" "${tmp}/new/history.csv" > /dev/null 2>&1 || rc=$?
  [[ "${rc}" -eq 1 && ! -e "${tmp}/new/history.csv" ]]
}
check "a refused first append creates no history" no_header_only_history

# --- 3. history append, current, from a path holding a comma and a `\t` -----
src_dir="${tmp}/r\\t,1"
mkdir -p "${src_dir}"
for n in 1 2; do
  write_csv "${src_dir}/run${n}.csv" "[${CUR},
   ['2026-01-0${n}T00:00:00Z','u@h,x','${D1}','hallen','1','ok','$((10 * n))','hallen','','14.2','1e-3','3e-3','cpu-single','0.5','5e-5']]"
done
hist2="${tmp}/h2/history.csv"
current_ok() {
  "${S}/pi-benchmark-history.sh" append "${src_dir}/run1.csv" "${hist2}" > /dev/null &&
    "${S}/pi-benchmark-history.sh" append "${src_dir}/run2.csv" "${hist2}" > /dev/null &&
    pyc "${hist2}" "${src_dir}/run1.csv" "${D1}" <<'PY'
import csv, sys
rows = list(csv.reader(open(sys.argv[1], newline="")))
assert len(rows) == 3 and all(len(r) == 18 for r in rows), rows
assert rows[1][2] == sys.argv[2], rows[1]          # source_csv, comma and `\t` intact
assert rows[1][4] == "u@h,x" and rows[1][5] == sys.argv[3], rows[1]
PY
}
check "current append keeps a source path holding a comma and a backslash-t" current_ok

# --- 4. trend ---------------------------------------------------------------
trend_ok() {
  "${S}/pi-benchmark-history.sh" trend "${hist2}" > "${tmp}/trend.csv" &&
    pyc "${tmp}/trend.csv" "${D1}" "${src_dir}/run2.csv" <<'PY'
import csv, sys
rows = list(csv.reader(open(sys.argv[1], newline="")))
assert rows[0][0] == "deck" and len(rows) == 2, rows
r = rows[1]
assert len(r) == 10 and r[0] == sys.argv[2] and r[3] == "2", r
assert r[4] == "10.000" and r[5] == "20.000" and r[9] == sys.argv[3], r
PY
}
check "trend reads a quoted deck and writes its row as CSV" trend_ok

# --- 5. compare ---------------------------------------------------------------
row() { # deck exec elapsed
  echo "['2026-01-01T00:00:00Z','u@h','$1','hallen','1','ok','$3','hallen','','14.2','1e-3','3e-3','$2','0.5','5e-5']"
}
write_csv "${tmp}/base.csv" "[${CUR}, $(row "${D2}" cpu-single 100), $(row "${D2}" gpu 100)]"
write_csv "${tmp}/same.csv" "[${CUR}, $(row "${D2}" cpu-single 100), $(row "${D2}" gpu 100)]"
write_csv "${tmp}/slow.csv" "[${CUR}, $(row "${D2}" cpu-single 200), $(row "${D2}" gpu 100)]"
write_csv "${tmp}/g5slow.csv" "[${CUR}, $(row "${D2}" cpu-single 100), $(row "${D2}" gpu 200)]"
cp "${tmp}/base.csv" "${tmp}/ragged.csv"
printf '2026,u@h,x.nec\n' >> "${tmp}/ragged.csv"
: > "${tmp}/empty.csv"

compare_row() { # expected-exit, csv-out, compare args...
  local want="$1" out="$2" rc=0
  shift 2
  "${S}/pi-benchmark-compare.sh" "$@" > "${out}" 2>/dev/null || rc=$?
  [[ "${rc}" -eq "${want}" ]] &&
    pyc "${out}" "${D2}" <<'PY'
import csv, sys
rows = list(csv.reader(open(sys.argv[1], newline="")))
assert rows[0][0] == "deck", rows
assert any(r[0] == sys.argv[2] and r[1] == "hallen" for r in rows[1:]), rows
PY
}
check "compare: equal files exit 0 with the quoted deck's row" \
  compare_row 0 "${tmp}/c0.csv" --max-delta-pct 10 "${tmp}/base.csv" "${tmp}/same.csv"
check "compare: a regression exits 2 and still prints the deck's row" \
  compare_row 2 "${tmp}/c2.csv" --max-delta-pct 10 "${tmp}/base.csv" "${tmp}/slow.csv"
check "compare G5: the quoted deck's gpu/cpu row, exit 0" \
  compare_row 0 "${tmp}/g5.csv" --gpu-vs-cpu-max-pct 1000 "${tmp}/base.csv"
check "compare G5: a violation exits 2 and still prints the deck's row" \
  compare_row 2 "${tmp}/g5v.csv" --gpu-vs-cpu-max-pct 25 "${tmp}/g5slow.csv"

compare_refused() { # expected-exit, compare args...
  local want="$1" rc=0
  shift
  "${S}/pi-benchmark-compare.sh" "$@" > "${tmp}/cr.out" 2>/dev/null || rc=$?
  [[ "${rc}" -eq "${want}" ]] && { [[ "${want}" -ne 1 ]] || [[ ! -s "${tmp}/cr.out" ]]; }
}
check "compare: a malformed candidate exits 1, no report" \
  compare_refused 1 --max-delta-pct 10 "${tmp}/base.csv" "${tmp}/ragged.csv"
check "compare: a malformed base exits 1, no report" \
  compare_refused 1 "${tmp}/ragged.csv" "${tmp}/base.csv"
check "compare G5: a malformed file exits 1, no report" \
  compare_refused 1 --gpu-vs-cpu-max-pct 25 "${tmp}/ragged.csv"
check "compare: an empty base compares nothing, exit 3" \
  compare_refused 3 "${tmp}/empty.csv" "${tmp}/base.csv"
check "compare G5: an empty file compares nothing, exit 3" \
  compare_refused 3 --gpu-vs-cpu-max-pct 25 "${tmp}/empty.csv"

# --- 6. summary -------------------------------------------------------------
write_csv "${tmp}/sum.csv" "[${CUR},
 ['2026-01-01T00:00:00Z','u@h','${D2}','sinusoidal','1','ok','10','pulse','','14.2','1e-3','3e-3','cpu','0.5','2e-5'],
 ${CUR},
 ['2026-01-01T00:00:00Z','u@h','${D2}','sinusoidal','2','ok','10','pulse','','14.2','1e-3','3e-3','cpu','0.5','7e-5']]"
summary_ok() {
  "${S}/pi-benchmark-summary.sh" "${tmp}/sum.csv" > "${tmp}/sum.out" &&
    pyc "${tmp}/sum.out" "${D2}" <<'PY'
import csv, sys
text = open(sys.argv[1]).read()
sec = text.split("--- ")
s2, s3, s4 = sec[2], sec[3], sec[4]
assert "diag_mode" not in s2.split("---", 1)[-1].split("\n", 1)[1], s2   # repeated header not counted
fb = [r for r in csv.reader(s3.split("\n", 1)[1].strip().splitlines())]
assert len(fb) == 2 and all(len(r) == 15 and r[2] == sys.argv[2] for r in fb), fb
line = [l for l in s4.splitlines() if l.startswith(sys.argv[2])]
assert len(line) == 1 and "2.000000e-05" in line[0] and "7.000000e-05" in line[0], s4
PY
}
check "summary reads a quoted deck, prints fallback rows as CSV, skips a repeated header" summary_ok

# --- 7. pi-remote-benchmark, with ssh and rsync stubbed -----------------------
stub="${tmp}/stub"
mkdir -p "${stub}" "${tmp}/ws"
touch "${tmp}/ws/Cargo.toml"
cat > "${stub}/rsync" <<'EOF'
#!/bin/sh
touch "${STUB_MARK}.rsync"
EOF
cat > "${stub}/ssh" <<'EOF'
#!/bin/sh
case "$*" in
  *"bash -s"*) cat > /dev/null; cat "${STUB_CANNED}"; touch "${STUB_MARK}.ssh" ;;
esac
EOF
chmod +x "${stub}/rsync" "${stub}/ssh"
# 14 fields: ts deck solver run status elapsed mode pulse_rhs freq abs rel exec diag_spread sin_rel_res.
# The second row is a failed run with no diag values: empty fields that an IFS
# read collapsed.
printf '%s\n' \
  $'2026-01-01T00:00:00Z\tcorp,us/d.nec\thallen\t1\tok\t12\thallen\t\t14.2\t1e-3\t3e-3\tcpu-single\t0.5\t5e-5' \
  $'2026-01-01T00:00:01Z\tcorp,us/d.nec\thallen\t2\tfail\t3\t\t\t\t\t\tcpu\t\t' > "${tmp}/canned.tsv"
printf '%s\n' $'2026-01-01T00:00:00Z\tshort\thallen' > "${tmp}/canned-bad.tsv"

remote() { # canned-file, out-csv; stdout to ${tmp}/remote.out
  (
    unset FNEC_BENCH_HISTORY FNEC_BENCH_TARGET FNEC_REMOTE_REPO_SUBDIR
    cd "${tmp}"
    PATH="${stub}:${PATH}" STUB_MARK="${tmp}/mark" STUB_CANNED="$1" \
      FNEC_LOCAL_DIR="${tmp}/ws" FNEC_BENCH_OUT="$2" FNEC_BOOTSTRAP_RUST=0 \
      "${S}/pi-remote-benchmark.sh" 'u@h,x.invalid' < /dev/null > "${tmp}/remote.out" 2>&1
  )
}
remote_ok() {
  rm -f "${tmp}/mark".*
  remote "${tmp}/canned.tsv" "${tmp}/out/r.csv" &&
    [[ -e "${tmp}/mark.rsync" && -e "${tmp}/mark.ssh" ]] &&
    pyc "${tmp}/out/r.csv" <<'PY'
import csv, sys
rows = list(csv.reader(open(sys.argv[1], newline="")))
assert len(rows) == 3 and all(len(r) == 15 for r in rows), rows
assert all(r[1] == "u@h,x.invalid" and r[2] == "corp,us/d.nec" for r in rows[1:]), rows
assert rows[2][5] == "fail" and rows[2][12] == "cpu" and rows[2][7] == "", rows[2]
PY
  # The script's own summary reads the CSV back.
  command grep -qF '  deck=corp,us/d.nec solver=hallen exec=cpu-single runs=1 avg_ms=12.0' "${tmp}/remote.out"
}
check "remote: target and deck with commas, a failed run's empty fields kept in place" remote_ok
remote_refused() {
  local rc=0
  remote "${tmp}/canned-bad.tsv" "${tmp}/out/bad.csv" || rc=$?
  [[ "${rc}" -eq 1 && ! -e "${tmp}/out/bad.csv" && -s "${tmp}/out/bad.csv.raw.tsv" ]]
}
check "remote: rows that are not 14 fields are refused, raw rows kept beside the CSV" remote_refused

if [[ "${failures}" -ne 0 ]]; then
  echo "${failures} check(s) failed"
  exit 1
fi
echo "all checks passed"
