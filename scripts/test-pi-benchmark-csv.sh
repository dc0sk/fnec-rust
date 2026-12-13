#!/usr/bin/env bash
# FND-443: the Pi benchmark scripts read and write CSV quote-aware. FND-450:
# compare and summary find their columns by name, in any of the three forms. A deck,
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

# --- 8. columns by name (FND-450) ---------------------------------------------
# Every fixture is written by name from per-record values, and every column a
# reader uses holds a value no other column holds, so a positional read of any
# column shows in some value. The history form shifts every column by three.
cat > "${tmp}/fx.py" <<'PY'
import csv, sys, ast
HDR = {
  "local": "timestamp_unix_ms,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,exec,freq_mhz,abs_res,rel_res,diag_spread,sin_rel_res",
  "remote": "timestamp_utc,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,freq_mhz,abs_res,rel_res,exec_mode,diag_spread,sin_rel_res",
  "remote12": "timestamp_utc,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,freq_mhz,abs_res,rel_res",
  "history": "ingested_at_utc,git_sha,source_csv,timestamp_utc,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,freq_mhz,abs_res,rel_res,exec_mode,diag_spread,sin_rel_res",
}
DEF = {"timestamp_unix_ms": "1767225600000", "timestamp_utc": "2026-01-01T00:00:00Z",
       "ingested_at_utc": "2026-02-02T00:00:00Z", "git_sha": "abc", "source_csv": "s.csv",
       "target": "u@h", "run": "9", "pulse_rhs": "P", "freq_mhz": "14.2",
       "deck": "d.nec", "solver": "hallen", "status": "ok", "elapsed_ms": "100",
       "diag_mode": "hallen", "abs_res": "1.1e-03", "rel_res": "2.2e-03", "exec": "cpu",
       "diag_spread": "3.3e-01", "sin_rel_res": "4.4e-05"}
path, form, recs = sys.argv[1], sys.argv[2], ast.literal_eval(sys.argv[3])
hdr = (form[4:] if form.startswith("hdr:") else HDR[form]).split(",")
def cell(rec, name):
    key = "exec" if name == "exec_mode" else name
    return rec.get(key, DEF.get(key, "x-" + name))
with open(path, "w", newline="") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow(hdr)
    for r in recs:
        w.writerow([cell(r, n) for n in hdr])
PY
fx() { python3 -I "${tmp}/fx.py" "$@"; }
# The report row for a key, as a dict, from a compare CSV report.
cat > "${tmp}/rep.py" <<'PY'
import csv, sys
def rows(path):
    r = list(csv.reader(open(path, newline="")))
    return [dict(zip(r[0], x)) for x in r[1:]]
def key(path, deck, solver, ex=None):
    m = [x for x in rows(path) if x["deck"] == deck and x["solver"] == solver
         and (ex is None or x.get("exec") == ex)]
    assert len(m) == 1, (deck, solver, ex, rows(path))
    return m[0]
PY
pyr() { python3 -I -c "import sys; sys.path.insert(0, '${tmp}'); from rep import *; $1" "${@:2}"; }

# 8a. project, one file per form, checked cell by cell.
REC="{'deck':'p.nec','solver':'sinusoidal','status':'ok','elapsed_ms':'123','diag_mode':'sinusoidal','abs_res':'5e-3','rel_res':'6e-3','exec':'gpu','diag_spread':'7e-1','sin_rel_res':'8e-5'}"
project_is() { # form, expected canonical row (tab-joined), expected form word
  local f="${tmp}/pj-$1.csv"
  fx "${f}" "$1" "[${REC}]" &&
    python3 -I "${io}" project "${f}" > "${tmp}/pj.tsv" &&
    [[ "$(sed -n 1p "${tmp}/pj.tsv")" == $'deck\tsolver\tstatus\telapsed_ms\tdiag_mode\tabs_res\trel_res\texec\tdiag_spread\tsin_rel_res' ]] &&
    [[ "$(sed -n 2p "${tmp}/pj.tsv")" == "$2" ]] && [[ "$(wc -l < "${tmp}/pj.tsv")" -eq 2 ]] &&
    [[ "$(python3 -I "${io}" form "${f}")" == "$3" ]]
}
FULL=$'p.nec\tsinusoidal\tok\t123\tsinusoidal\t5e-3\t6e-3\tgpu\t7e-1\t8e-5'
check "project: local form by name" project_is local "${FULL}" local
check "project: remote form by name" project_is remote "${FULL}" remote
check "project: history form by name, every column shifted" project_is history "${FULL}" history
check "project: 12-column remote form, exec cpu, residuals n/a" \
  project_is remote12 $'p.nec\tsinusoidal\tok\t123\tsinusoidal\t5e-3\t6e-3\tcpu\tn/a\tn/a' remote
check "project: a header of only the four required names" \
  project_is "hdr:elapsed_ms,status,solver,deck" $'p.nec\tsinusoidal\tok\t123\t\tn/a\tn/a\tcpu\tn/a\tn/a' unknown

project_refused() { # header (comma list) [--require-mode]
  local rc=0
  fx "${tmp}/pr.csv" "hdr:$1" "[{}]" &&
    { python3 -I "${io}" project "${tmp}/pr.csv" ${2:+"$2"} > "${tmp}/pr.out" 2>/dev/null || rc=$?; }
  [[ "${rc}" -eq 1 && ! -s "${tmp}/pr.out" ]]
}
for miss in deck solver status elapsed_ms; do
  hdr="$(printf '%s\n' timestamp_utc deck solver status elapsed_ms diag_mode | command grep -vx "${miss}" | paste -sd,)"
  check "project: a header without ${miss} is refused, exit 1, nothing written" project_refused "${hdr}"
done
check "project: a column named twice is refused" project_refused "deck,solver,status,elapsed_ms,deck"
check "project: exec beside exec_mode is refused" project_refused "deck,solver,status,elapsed_ms,exec,exec_mode"
check "project: --require-mode refuses a header without diag_mode" \
  project_refused "deck,solver,status,elapsed_ms" --require-mode
check "project: both timestamps is refused as ambiguous" \
  project_refused "timestamp_unix_ms,timestamp_utc,deck,solver,status,elapsed_ms"
check "project: a history header with exec is refused as ambiguous" \
  project_refused "ingested_at_utc,deck,solver,status,elapsed_ms,exec"
form_refused() { # header (comma list): the form subcommand refuses it too
  local rc=0
  fx "${tmp}/fr.csv" "hdr:$1" "[{}]" && { python3 -I "${io}" form "${tmp}/fr.csv" > /dev/null 2>&1 || rc=$?; }
  [[ "${rc}" -eq 1 ]]
}
check "form: both timestamps is refused" form_refused "timestamp_unix_ms,timestamp_utc,deck,solver,status,elapsed_ms"

concat_refused() {
  local rc=0
  fx "${tmp}/ca.csv" local "[{}]" && fx "${tmp}/cb.csv" remote "[{}]" &&
    cat "${tmp}/ca.csv" "${tmp}/cb.csv" > "${tmp}/cc.csv" &&
    { python3 -I "${io}" project "${tmp}/cc.csv" > "${tmp}/cc.out" 2>/dev/null || rc=$?; }
  [[ "${rc}" -eq 1 && ! -s "${tmp}/cc.out" ]]
}
check "project: another form's header inside the file is refused" concat_refused
bom_prefix_ok() {
  fx "${tmp}/bp.csv" local "[${REC}]" &&
    python3 -I -c '
import sys
b = open(sys.argv[1], "rb").read().decode()
open(sys.argv[2], "wb").write(("﻿" + b).encode())
open(sys.argv[3], "w").write("".join("bench_csv:" + l for l in b.splitlines(True)))
' "${tmp}/bp.csv" "${tmp}/bom.csv" "${tmp}/pre.csv" &&
    [[ "$(python3 -I "${io}" project "${tmp}/bom.csv" | sed -n 2p)" == "${FULL}" ]] &&
    [[ "$(python3 -I "${io}" project "${tmp}/pre.csv" | sed -n 2p)" == "${FULL}" ]] &&
    [[ "$(python3 -I "${io}" form "${tmp}/pre.csv")" == local ]] &&
    [[ "$(python3 -I "${io}" form "${tmp}/bom.csv")" == local ]]
}
check "project: a BOM and fnec's bench_csv: prefix are stripped" bom_prefix_ok
prefix_lost_refused() {
  local rc=0
  printf 'bench_csv:deck,solver,status,elapsed_ms\nbench_csv:a,b,ok,1\nwarning: x,y,ok,2\n' > "${tmp}/pl.csv"
  python3 -I "${io}" project "${tmp}/pl.csv" > /dev/null 2>&1 || rc=$?
  [[ "${rc}" -eq 1 ]]
}
check "project: a record without the header's bench_csv: prefix is refused" prefix_lost_refused

# 8b. compare, two-file, history form: every reported value from its own column.
fx "${tmp}/hb.csv" history "[
 {'deck':'h.nec','solver':'hallen','elapsed_ms':'100','diag_mode':'dense','abs_res':'1e-3','rel_res':'2e-3','exec':'cpu','diag_spread':'3e-1','sin_rel_res':'4e-5'},
 {'deck':'h.nec','solver':'hallen','elapsed_ms':'300','diag_mode':'dense','abs_res':'3e-3','rel_res':'4e-3','exec':'cpu','diag_spread':'5e-1','sin_rel_res':'6e-5'},
 {'deck':'h.nec','solver':'hallen','status':'fail','elapsed_ms':'99999','diag_mode':'zz','abs_res':'9','rel_res':'9','exec':'cpu','diag_spread':'9','sin_rel_res':'9'}]"
fx "${tmp}/hc.csv" history "[
 {'deck':'h.nec','solver':'hallen','elapsed_ms':'250','diag_mode':'dense','abs_res':'5e-3','rel_res':'6e-3','exec':'cpu','diag_spread':'7e-1','sin_rel_res':'8e-5'}]"
hist_compare_ok() {
  "${S}/pi-benchmark-compare.sh" "${tmp}/hb.csv" "${tmp}/hc.csv" > "${tmp}/hcmp.csv" 2>/dev/null &&
    pyr '
r = key(sys.argv[1], "h.nec", "hallen", "cpu")
want = {"base_runs": "2", "cand_runs": "1", "base_avg_ms": "200.000", "cand_avg_ms": "250.000",
        "base_mode": "dense", "cand_mode": "dense",
        "base_abs_res": "2.000000e-03", "cand_abs_res": "5.000000e-03",
        "base_rel_res": "3.000000e-03", "cand_rel_res": "6.000000e-03",
        "base_diag_spread": "4.000000e-01", "cand_diag_spread": "7.000000e-01",
        "base_sin_rel_res": "5.000000e-05", "cand_sin_rel_res": "8.000000e-05"}
bad = {k: (r[k], v) for k, v in want.items() if r[k] != v}
assert not bad, bad
' "${tmp}/hcmp.csv"
}
check "compare: history form, each reported value read from its own column" hist_compare_ok

# 8c. G5 on the history form and on the local form.
g5_ok() { # form
  fx "${tmp}/g5-$1.csv" "$1" "[
   {'deck':'g.nec','exec':'cpu','elapsed_ms':'100'}, {'deck':'g.nec','exec':'cpu','elapsed_ms':'140'},
   {'deck':'g.nec','exec':'gpu','elapsed_ms':'60'},
   {'deck':'g.nec','exec':'gpu','status':'fail','elapsed_ms':'99999'}]" &&
    "${S}/pi-benchmark-compare.sh" --gpu-vs-cpu-max-pct 25 "${tmp}/g5-$1.csv" > "${tmp}/g5o.csv" 2>/dev/null &&
    pyr '
r = key(sys.argv[1], "g.nec", "hallen")
assert (r["cpu_runs"], r["gpu_runs"], r["cpu_avg_ms"], r["gpu_avg_ms"]) == ("2", "1", "120.000", "60.000"), r
' "${tmp}/g5o.csv"
}
check "compare G5: history form, cpu and gpu averages from their columns" g5_ok history
check "compare G5: local form (fnec --bench-csv), cpu and gpu averages" g5_ok local

# 8d. the 12-column form and empty residual cells.
r12_ok() {
  fx "${tmp}/r12.csv" remote12 "[{'deck':'t.nec'}]" &&
    "${S}/pi-benchmark-compare.sh" "${tmp}/r12.csv" "${tmp}/r12.csv" > "${tmp}/r12o.csv" 2>/dev/null &&
    pyr '
r = key(sys.argv[1], "t.nec", "hallen", "cpu")
assert (r["base_diag_spread"], r["base_sin_rel_res"], r["sin_rel_res_ratio"]) == ("n/a", "n/a", "n/a"), r
assert r["base_abs_res"] == "1.100000e-03", r
' "${tmp}/r12o.csv"
}
check "compare: a 12-column file keys exec cpu and reports its missing residuals n/a" r12_ok
empty_cells_ok() {
  fx "${tmp}/ec.csv" remote "[{'deck':'e.nec','diag_spread':'','sin_rel_res':''}]" &&
    "${S}/pi-benchmark-compare.sh" "${tmp}/ec.csv" "${tmp}/ec.csv" > "${tmp}/eco.csv" 2>/dev/null &&
    pyr '
r = key(sys.argv[1], "e.nec", "hallen", "cpu")
assert (r["base_diag_spread"], r["cand_sin_rel_res"]) == ("n/a", "n/a"), r
' "${tmp}/eco.csv"
}
check "compare: an empty diag_spread or sin_rel_res cell is n/a, not 0" empty_cells_ok
empty_base_sides_ok() {
  local rc=0
  fx "${tmp}/eb.csv" remote "[{'deck':'b.nec','elapsed_ms':'77'}]"
  "${S}/pi-benchmark-compare.sh" "${tmp}/empty.csv" "${tmp}/eb.csv" > "${tmp}/ebo.csv" 2>/dev/null || rc=$?
  [[ "${rc}" -eq 3 ]] && pyr '
r = key(sys.argv[1], "b.nec", "hallen", "cpu")
assert (r["base_runs"], r["cand_runs"], r["cand_avg_ms"], r["base_mode"]) == ("0", "1", "77.000", "missing"), r
' "${tmp}/ebo.csv"
}
check "compare: with an empty base the candidate rows stay the candidate's, exit 3" empty_base_sides_ok

# 8e. mixed forms.
fx "${tmp}/mloc.csv" local "[{'deck':'m.nec'}]"
fx "${tmp}/mrem.csv" remote "[{'deck':'m.nec'}]"
fx "${tmp}/mhis.csv" history "[{'deck':'m.nec'}]"
fx "${tmp}/munk.csv" "hdr:deck,solver,status,elapsed_ms,diag_mode" "[{'deck':'m.nec'}]"
mixed_refused() { # base cand
  local rc=0
  "${S}/pi-benchmark-compare.sh" --max-delta-pct 10 "$1" "$2" > "${tmp}/mx.out" 2>/dev/null || rc=$?
  [[ "${rc}" -eq 1 && ! -s "${tmp}/mx.out" ]]
}
check "compare: --max-delta-pct local against remote is refused, exit 1, no report" \
  mixed_refused "${tmp}/mloc.csv" "${tmp}/mrem.csv"
check "compare: --max-delta-pct history against local is refused" mixed_refused "${tmp}/mhis.csv" "${tmp}/mloc.csv"
check "compare: --max-delta-pct unknown against remote is refused" mixed_refused "${tmp}/munk.csv" "${tmp}/mrem.csv"
mixed_warned() {
  "${S}/pi-benchmark-compare.sh" "${tmp}/mloc.csv" "${tmp}/mrem.csv" > "${tmp}/mw.out" 2> "${tmp}/mw.err" &&
    command grep -q '^warning: base is local-form, candidate remote-form' "${tmp}/mw.err" &&
    pyr 'key(sys.argv[1], "m.nec", "hallen", "cpu")' "${tmp}/mw.out"
}
check "compare: local against remote without a threshold reports, with a warning" mixed_warned
same_form_quiet() {
  "${S}/pi-benchmark-compare.sh" --max-delta-pct 10 "${tmp}/mhis.csv" "${tmp}/mhis.csv" > /dev/null 2> "${tmp}/sf.err" &&
    [[ ! -s "${tmp}/sf.err" ]]
}
check "compare: history against history is not refused or warned" same_form_quiet

# 8f. mode drift.
drift_exit() { # expected-exit base-recs cand-recs [header-form]
  local rc=0
  fx "${tmp}/db.csv" "${4:-remote}" "$2" && fx "${tmp}/dc.csv" "${4:-remote}" "$3" &&
    { "${S}/pi-benchmark-compare.sh" --fail-on-mode-drift "${tmp}/db.csv" "${tmp}/dc.csv" > /dev/null 2>&1 || rc=$?; }
  [[ "${rc}" -eq "$1" ]]
}
check "compare: equal modes pass --fail-on-mode-drift (control)" \
  drift_exit 0 "[{'diag_mode':'dense'}]" "[{'diag_mode':'dense'}]"
check "compare: --fail-on-mode-drift refuses a file without a diag_mode column, exit 1" \
  drift_exit 1 "[{}]" "[{}]" "hdr:timestamp_utc,deck,solver,status,elapsed_ms"
check "compare: --fail-on-mode-drift fails when both sides have no mode, exit 2" \
  drift_exit 2 "[{'diag_mode':''}]" "[{'diag_mode':''}]"
check "compare: --fail-on-mode-drift fails on one empty mode among known ones, exit 2" \
  drift_exit 2 "[{'diag_mode':'dense'},{'diag_mode':''},{'diag_mode':'dense'}]" "[{'diag_mode':'dense'}]"
check "compare: --fail-on-mode-drift fails when both sides mix an empty mode with a known one" \
  drift_exit 2 "[{'diag_mode':'dense'},{'diag_mode':''}]" "[{'diag_mode':''},{'diag_mode':'dense'}]"

# 8g. summary on the history form and the 12-column form.
fx "${tmp}/sh.csv" history "[
 {'deck':'s.nec','solver':'sinusoidal','elapsed_ms':'10','diag_mode':'pulse','exec':'gpu','diag_spread':'2e-1','sin_rel_res':'3e-5','run':'r1'},
 {'deck':'s.nec','solver':'sinusoidal','elapsed_ms':'30','diag_mode':'pulse','exec':'gpu','diag_spread':'6e-1','sin_rel_res':'9e-5','run':'r2'},
 {'deck':'s.nec','solver':'sinusoidal','elapsed_ms':'50','diag_mode':'sinusoidal','exec':'gpu','diag_spread':'','sin_rel_res':'n/a','run':'r3'},
 {'deck':'s.nec','solver':'sinusoidal','status':'fail','elapsed_ms':'99999','diag_mode':'zz','exec':'gpu','diag_spread':'9','sin_rel_res':'9','run':'r4'}]"
summary_hist_ok() {
  "${S}/pi-benchmark-summary.sh" "${tmp}/sh.csv" > "${tmp}/sh.out" &&
    pyc "${tmp}/sh.out" <<'PY'
import csv, sys
sec = open(sys.argv[1]).read().split("--- ")
body = lambda i: sec[i].split("\n", 1)[1].strip()
s1 = [l.split() for l in body(1).splitlines()]
assert s1 == [["s.nec", "sinusoidal", "gpu", "30.0000"]], s1
s2 = sorted(l.split() for l in body(2).splitlines())
assert s2 == [["pulse", "2"], ["sinusoidal", "1"], ["zz", "1"]], s2
fb = list(csv.reader(body(3).splitlines()))
assert len(fb) == 3 and all(len(r) == 18 for r in fb), fb
assert sorted(r[7] for r in fb) == ["r1", "r2", "r4"], fb
s4 = [l.split() for l in body(4).splitlines()]
assert s4 == [["s.nec", "gpu", "3.000000e-05", "9.000000e-05"]], s4
s5 = [l.split() for l in body(5).splitlines()]
assert s5 == [["s.nec", "sinusoidal", "2.000000e-01", "6.000000e-01"]], s5
PY
}
check "summary: history form, every section from its own column, n/a and empty skipped" summary_hist_ok
summary_r12_ok() {
  fx "${tmp}/s12.csv" remote12 "[{'deck':'q.nec','solver':'sinusoidal','diag_mode':'sinusoidal'}]" &&
    "${S}/pi-benchmark-summary.sh" "${tmp}/s12.csv" > "${tmp}/s12.out" &&
    pyc "${tmp}/s12.out" <<'PY'
import sys
sec = open(sys.argv[1]).read().split("--- ")
body = lambda i: sec[i].split("\n", 1)[1].strip()
assert [l.split() for l in body(1).splitlines()] == [["q.nec", "sinusoidal", "cpu", "100.0000"]], body(1)
assert body(3) == "None found." and body(4) == "" and body(5) == "", sec
PY
}
check "summary: a 12-column file keys exec cpu and prints no residual rows" summary_r12_ok

if [[ "${failures}" -ne 0 ]]; then
  echo "${failures} check(s) failed"
  exit 1
fi
echo "all checks passed"
