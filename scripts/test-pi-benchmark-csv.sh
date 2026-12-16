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
  # Setup checked too: a missing file is refused with exit 1 and no output,
  # which is this check's own pass condition.
  python3 -I -c 'import sys, ast; open(sys.argv[1], "wb").write(ast.literal_eval(sys.argv[2]))' "${tmp}/bad.csv" "$1" || return 1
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
assert all(len(r) == 19 for r in rows), rows
assert rows[0][18] == "elapsed_form" and all(x[18] == "point" for x in rows[1:]), rows  # FND-454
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
assert len(rows) == 3 and all(len(r) == 19 for r in rows), rows
assert all(x[18] == "run" for x in rows[1:]), rows   # remote: per-run timings (FND-454)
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
assert len(r) == 14 and r[0] == sys.argv[2] and r[3] == "u@h,x" and r[4] == "2", r
assert rows[0][13] == "elapsed_form" and r[13] == "run", rows   # FND-454
assert r[5] == "10.000" and r[6] == "20.000" and r[10] == sys.argv[3], r
assert r[7] == "+100.00%" and (r[11], r[12]) == ("0", "0"), r   # all ok: no failed runs (FND-473)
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
  *"bash -s"*) cat > /dev/null; cat "${STUB_CANNED}"; touch "${STUB_MARK}.ssh"; exit "${STUB_SSH_RC:-0}" ;;
  *) readlink "/proc/$$/fd/0" >> "${STUB_MARK}.ssh0" ;;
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

remote() { # canned-file, out-csv, [VAR=value ...]; stdout to ${tmp}/remote.out
  local canned="$1" out="$2"
  shift 2
  rm -f "${tmp}/mark".*
  (
    unset FNEC_BENCH_HISTORY FNEC_BENCH_TARGET FNEC_REMOTE_REPO_SUBDIR
    cd "${tmp}"
    env PATH="${stub}:${PATH}" STUB_MARK="${tmp}/mark" STUB_CANNED="${canned}" \
      FNEC_LOCAL_DIR="${tmp}/ws" FNEC_BENCH_OUT="${out}" FNEC_BOOTSTRAP_RUST=0 "$@" \
      "${S}/pi-remote-benchmark.sh" 'u@h,x.invalid' < "${REMOTE_STDIN:-/dev/null}" > "${tmp}/remote.out" 2>&1
  )
}
out_has() { command grep -qxF "$1" "${tmp}/remote.out"; }
# One && chain: `check` runs this inside `if`, where set -e is off, so a
# statement on a line of its own would leave only the last one deciding (it
# did: the exit status, the marks and the CSV assertions here decided nothing).
remote_ok() {
  local rc=0
  remote "${tmp}/canned.tsv" "${tmp}/out/r.csv" || rc=$?
  [[ "${rc}" -eq 2 ]] &&
    [[ -e "${tmp}/mark.rsync" && -e "${tmp}/mark.ssh" ]] &&
    pyc "${tmp}/out/r.csv" <<'PY' &&
import csv, sys
rows = list(csv.reader(open(sys.argv[1], newline="")))
assert len(rows) == 3 and all(len(r) == 15 for r in rows), rows
assert all(r[1] == "u@h,x.invalid" and r[2] == "corp,us/d.nec" for r in rows[1:]), rows
assert rows[2][5] == "fail" and rows[2][12] == "cpu" and rows[2][7] == "", rows[2]
PY
    # The script's own summary reads the CSV back; a key whose runs all failed
    # is listed (FND-465), and the failure is said and exits 2.
    out_has '  deck=corp,us/d.nec solver=hallen exec=cpu-single runs=1 avg_ms=12.0 min_ms=12 max_ms=12 failed=0' &&
    out_has '  deck=corp,us/d.nec solver=hallen exec=cpu runs=0 avg_ms=n/a min_ms=n/a max_ms=n/a failed=1' &&
    out_has 'error: 1 of 2 runs failed; the CSV holds them as status=fail'
}
check "remote: target and deck with commas, a failed run's empty fields kept in place, exit 2" remote_ok
ROK=$'2026-01-01T00:00:00Z\td.nec\thallen\t1\tok\t12\thallen\t\t14.2\t1e-3\t3e-3\tcpu\t0.5\t5e-5'
# Any status but ok is a failed run, not only `fail`.
RFAIL=$'2026-01-01T00:00:01Z\td.nec\thallen\t2\terror\t3\t\t\t\t\t\tcpu\t\t'
printf '%s\n' "${ROK}" > "${tmp}/canned-ok.tsv"
printf '%s\n' "${ROK}" "${RFAIL}" > "${tmp}/canned-mixed.tsv"
: > "${tmp}/canned-empty.tsv"
remote_all_ok() {
  remote "${tmp}/canned-ok.tsv" "${tmp}/out/ok.csv" &&
    out_has '  deck=d.nec solver=hallen exec=cpu runs=1 avg_ms=12.0 min_ms=12 max_ms=12 failed=0' &&
    ! command grep -q '^error' "${tmp}/remote.out"
}
check "remote: every run ok exits 0 and says no failure (control)" remote_all_ok
remote_mixed() {
  local rc=0
  remote "${tmp}/canned-mixed.tsv" "${tmp}/out/mx.csv" || rc=$?
  [[ "${rc}" -eq 2 ]] &&
    out_has '  deck=d.nec solver=hallen exec=cpu runs=1 avg_ms=12.0 min_ms=12 max_ms=12 failed=1'
}
check "remote: an ok and a failed run of one key: the average over the ok one, failed=1, exit 2" remote_mixed
remote_refused_1() { # name, canned, VAR=value...; exit 1, no CSV
  local name="$1" canned="$2" rc=0
  shift 2
  remote "${canned}" "${tmp}/out/${name}.csv" "$@" || rc=$?
  [[ "${rc}" -eq 1 && ! -e "${tmp}/out/${name}.csv" ]] && command grep -q '^error: ' "${tmp}/remote.out"
}
empty_list() {
  remote_refused_1 el "${tmp}/canned-ok.tsv" FNEC_BENCH_SOLVERS=' ' && [[ ! -e "${tmp}/mark.rsync" ]] &&
    out_has 'error: FNEC_BENCH_SOLVERS is empty: no benchmark runs'
}
check "remote: an empty solver list is refused before any sync, exit 1" empty_list
bad_exec() {
  remote_refused_1 be "${tmp}/canned-ok.tsv" FNEC_BENCH_EXECS='cpu bogus' && [[ ! -e "${tmp}/mark.rsync" ]] &&
    command grep -qF 'error: unsupported benchmark exec scenario: bogus' "${tmp}/remote.out"
}
check "remote: an unknown scenario is refused before any sync, exit 1 (it was the remote's exit 2)" bad_exec
hybrid_exec() {
  remote_refused_1 bh "${tmp}/canned-ok.tsv" FNEC_BENCH_EXECS='cpu hybrid' && [[ ! -e "${tmp}/mark.rsync" ]] &&
    command grep -qF 'error: the hybrid scenario is refused here' "${tmp}/remote.out" &&
    command grep -qF '(FND-480)' "${tmp}/remote.out"
}
check "remote: the hybrid scenario is refused before any sync, exit 1: one point never opens its lane (FND-480)" hybrid_exec
remote_died() {
  remote_refused_1 rd "${tmp}/canned-ok.tsv" STUB_SSH_RC=255 &&
    command grep -qF 'did not complete (exit 255); no CSV written' "${tmp}/remote.out"
}
check "remote: a remote run that does not complete is exit 1, not its own status" remote_died
no_rows() {
  remote_refused_1 nr "${tmp}/canned-empty.tsv" && command grep -qF 'returned no rows; no CSV written' "${tmp}/remote.out"
}
check "remote: a remote run with no rows is exit 1, not a pass" no_rows
toolchain_stdin() { # bootstrap 0 or 1: the step-2 ssh reads nothing of the caller stdin
  printf 'host-a\nhost-b\n' > "${tmp}/hosts.txt"
  REMOTE_STDIN="${tmp}/hosts.txt" remote "${tmp}/canned-ok.tsv" "${tmp}/out/ts.csv" FNEC_BOOTSTRAP_RUST="$1" &&
    [[ "$(cat "${tmp}/mark.ssh0")" == /dev/null ]]
}
check "remote: the toolchain check gets no stdin, bootstrap off (FND-471)" toolchain_stdin 0
check "remote: the toolchain check gets no stdin, bootstrap on (FND-471)" toolchain_stdin 1
history_kept() {
  local rc=0 h="${tmp}/out/hist.csv"
  rm -f "${h}"
  remote "${tmp}/canned-mixed.tsv" "${tmp}/out/hk.csv" FNEC_BENCH_HISTORY="${h}" || rc=$?
  [[ "${rc}" -eq 2 ]] &&
    command grep -qF "note: appended to ${h}, including 1 failed rows" "${tmp}/remote.out" &&
    pyc "${h}" <<'PY'
import csv, sys
rows = list(csv.DictReader(open(sys.argv[1], newline="")))
assert sorted(r["status"] for r in rows) == ["error", "ok"], rows
PY
}
check "remote: a failed run is appended to the history, said, and exits 2" history_kept
history_refused() {
  local rc=0 h="${tmp}/out/badhist.csv"
  printf 'not,a,history\n' > "${h}"
  remote "${tmp}/canned-mixed.tsv" "${tmp}/out/hr.csv" FNEC_BENCH_HISTORY="${h}" || rc=$?
  [[ "${rc}" -eq 1 ]] && out_has 'error: 1 of 2 runs failed; the CSV holds them as status=fail' &&
    command grep -qF "error: the history append to ${h} did not complete (exit 1); the CSV is written: ${tmp}/out/hr.csv" "${tmp}/remote.out" &&
    [[ -s "${tmp}/out/hr.csv" ]]
}
check "remote: failed runs and a refused history append: both said, exit 1" history_refused
# The helper as found beside the script (FND-474): a copy of the scripts with
# the helper changed. hcopy mode: noexec (helper without its exec bit),
# missing, or rc2 (a helper that exits 2).
hcopy() {
  local d="${tmp}/hcopy"
  rm -rf "${d}"; mkdir -p "${d}"
  cp "${S}/pi-remote-benchmark.sh" "${S}/bench_csv_io.py" "${S}/pi-benchmark-history.sh" "${d}/" || return 1
  case "$1" in
    noexec) chmod -x "${d}/pi-benchmark-history.sh" ;;
    missing) rm "${d}/pi-benchmark-history.sh" ;;
    rc2) printf '#!/usr/bin/env bash\nexit 2\n' > "${d}/pi-benchmark-history.sh" ;;
  esac
}
hremote() { # canned, out-csv, history: the copy of the script, stdout to remote.out
  rm -f "${tmp}/mark".* "$2" "$3"
  (
    unset FNEC_BENCH_TARGET FNEC_REMOTE_REPO_SUBDIR
    cd "${tmp}"
    env PATH="${stub}:${PATH}" STUB_MARK="${tmp}/mark" STUB_CANNED="$1" \
      FNEC_LOCAL_DIR="${tmp}/ws" FNEC_BENCH_OUT="$2" FNEC_BOOTSTRAP_RUST=0 FNEC_BENCH_HISTORY="$3" \
      bash "${tmp}/hcopy/pi-remote-benchmark.sh" h < /dev/null > "${tmp}/remote.out" 2>&1
  )
}
helper_noexec() {
  hcopy noexec && hremote "${tmp}/canned-ok.tsv" "${tmp}/out/hn.csv" "${tmp}/out/hn-hist.csv" &&
    pyc "${tmp}/out/hn-hist.csv" <<'PY'
import csv, sys
rows = list(csv.DictReader(open(sys.argv[1], newline="")))
assert [r["status"] for r in rows] == ["ok"], rows
PY
}
check "remote: a history helper without its exec bit still appends, exit 0 (FND-474)" helper_noexec
helper_missing() {
  local rc=0
  hcopy missing && { hremote "${tmp}/canned-ok.tsv" "${tmp}/out/hm.csv" "${tmp}/out/hm-hist.csv" || rc=$?; } &&
    [[ "${rc}" -eq 1 && ! -e "${tmp}/mark.rsync" && ! -e "${tmp}/out/hm.csv" && ! -e "${tmp}/out/hm-hist.csv" ]] &&
    command grep -qF "error: FNEC_BENCH_HISTORY is set but the history helper is missing: ${tmp}/hcopy/pi-benchmark-history.sh" "${tmp}/remote.out"
}
check "remote: a missing history helper is refused before any sync, exit 1 (FND-474)" helper_missing
helper_rc2() {
  local rc=0
  hcopy rc2 && { hremote "${tmp}/canned-ok.tsv" "${tmp}/out/h2.csv" "${tmp}/out/h2-hist.csv" || rc=$?; } &&
    [[ "${rc}" -eq 1 && -s "${tmp}/out/h2.csv" ]] &&
    command grep -qF "error: the history append to ${tmp}/out/h2-hist.csv did not complete (exit 2); the CSV is written: ${tmp}/out/h2.csv" "${tmp}/remote.out"
}
check "remote: a history helper exiting 2 is exit 1, not passed through (FND-474)" helper_rc2
remote_refused() {
  local rc=0
  remote "${tmp}/canned-bad.tsv" "${tmp}/out/bad.csv" || rc=$?
  [[ "${rc}" -eq 1 && ! -e "${tmp}/out/bad.csv" && -s "${tmp}/out/bad.csv.raw.tsv" ]]
}
check "remote: rows that are not 14 fields are refused, raw rows kept beside the CSV" remote_refused

# 7b. The remote body, run for real (FND-466). The ssh stub runs its last
# argument, the remote command, in a shell as ssh would, with a fake HOME, a
# TMPDIR of the body's own and a PATH that holds no real cargo: a stub missing
# from it would otherwise fall through to a real `cargo build` of this tree.
# Each run's output must go to a directory of the run's own (a fixed
# /tmp/fnec_out.txt was shared by every run on the host), removed at the end.
real="${tmp}/real"
mkdir -p "${real}/bin" "${real}/home/.cargo" "${real}/home/rr/target/debug" "${real}/rtmp"
: > "${real}/home/.cargo/env"
# ssh joins every argument after the host with spaces and hands the line to the
# remote login shell (FND-470): so does this stub, after its options and host.
cat > "${real}/bin/ssh" <<'EOF'
#!/bin/sh
while [ "$#" -gt 0 ]; do
  case "$1" in -o) shift 2 ;; -*) shift ;; *) break ;; esac
done
shift
case "$*" in
  *"bash -s"*) HOME="${REAL_HOME}" TMPDIR="${REAL_TMP}" PATH="${REAL_BIN}:/usr/bin:/bin" exec sh -c "$*" ;;
esac
EOF
cat > "${real}/bin/rsync" <<'EOF'
#!/bin/sh
exit 0
EOF
# cargo reads its stdin: before the loop that would be the rest of the body.
cat > "${real}/bin/cargo" <<'EOF'
#!/bin/sh
echo "$*" >> "${HOME}/cargo.log"
cat >> "${HOME}/cargo-stdin.log"
EOF
# fnec: logs its argv, the scenario's variables and where its stdout and stderr
# go (/proc/$$: inside $(...) /proc/self/fd/1 is the substitution's pipe), then
# fails for fails.nec or prints a diag line in solve_session's field order.
cat > "${real}/home/rr/target/debug/fnec" <<'EOF'
#!/bin/sh
printf '%s|%s|%s|%s|%s|%s\n' "$*" "${RAYON_NUM_THREADS-unset}" "${FNEC_ACCEL_STUB_GPU-unset}" \
  "$(readlink /proc/$$/fd/1)" "$(readlink /proc/$$/fd/2)" "$(readlink /proc/$$/fd/0)" >> "${HOME}/fnec.log"
for deck; do :; done
printf '%s\n' "${deck}" >> "${HOME}/decks.log"
case "$*" in *fails.nec*) exit 1 ;; esac
# A sweep prints one diag line per point; sweepfail.nec as well, then fails.
D="diag: mode=m-$2 pulse_rhs=Nec2 exec=cpu freq_mhz=7.100000 abs_res=1.1e-3 rel_res=2.2e-3 diag_spread=3.3e-1 sin_rel_res=4.4e-5 sin_fallback_rel_max=1.000000e-02 route=plain"
case "$*" in
  *sweepfail.nec*) printf '%s\n%s\n' "$D" "$D" >&2; exit 1 ;;
  *sweep.nec*) printf '%s\n%s\n' "$D" "$D" >&2; exit 0 ;;
esac
echo "diag: mode=m-$2 pulse_rhs=Nec2 exec=cpu freq_mhz=7.100000 abs_res=1.1e-3 rel_res=2.2e-3 diag_spread=3.3e-1 sin_rel_res=4.4e-5 sin_fallback_rel_max=1.000000e-02 route=plain" >&2
EOF
chmod +x "${real}/bin/"* "${real}/home/rr/target/debug/fnec"
remote_real() {
  local rc=0
  (
    unset FNEC_BENCH_HISTORY FNEC_BENCH_TARGET
    cd "${tmp}"
    PATH="${real}/bin:${PATH}" REAL_HOME="${real}/home" REAL_TMP="${real}/rtmp" REAL_BIN="${real}/bin" \
      FNEC_LOCAL_DIR="${tmp}/ws" FNEC_BENCH_OUT="${tmp}/out/real.csv" FNEC_BOOTSTRAP_RUST=0 \
      FNEC_BENCH_DECKS="a.nec fails.nec" FNEC_BENCH_SOLVERS="hallen" FNEC_BENCH_EXECS="cpu-single gpu" \
      FNEC_BENCH_RUNS=1 "${S}/pi-remote-benchmark.sh" h rr < /dev/null > "${tmp}/real.out" 2>&1
  ) || rc=$?
  # fails.nec fails, so the run exits 2 (FND-465), the CSV written.
  [[ "${rc}" -eq 2 ]] &&
    command grep -qx 'build -q -p nec-cli' "${real}/home/cargo.log" &&
    [[ -s "${real}/home/fnec.log" ]] &&
    [[ -z "$(ls -A "${real}/rtmp")" ]] &&
    [[ -e "${real}/home/cargo-stdin.log" && ! -s "${real}/home/cargo-stdin.log" ]] &&
    pyc "${tmp}/out/real.csv" "${real}/home/fnec.log" "${real}/rtmp" <<'PY'
import csv, re, sys
rows = [dict(zip(r[0], x)) for r in [list(csv.reader(open(sys.argv[1], newline="")))] for x in r[1:]]
log = [l.rstrip("\n").split("|") for l in open(sys.argv[2])]
assert len(rows) == 4 and len(log) == 4, (rows, log)
own = re.compile(re.escape(sys.argv[3]) + r"/tmp\.[^/]+/(out|err)\.txt$")
for argv, rayon, stub, out, err, inp in log:
    # fnec gets no stdin (FND-471): the body arrives there.
    assert inp == "/dev/null", inp
    assert own.match(out) and out.endswith("/out.txt"), out
    assert own.match(err) and err.endswith("/err.txt"), err
    # Scenario mapping: cpu-single is --exec cpu on one thread; gpu sets the stub.
    if "--exec gpu" in argv:
        assert (rayon, stub) == ("unset", "1"), (argv, rayon, stub)
    else:
        assert "--exec cpu" in argv and (rayon, stub) == ("1", "0"), (argv, rayon, stub)
ok = [r for r in rows if r["deck"] == "a.nec"]
bad = [r for r in rows if r["deck"] == "fails.nec"]
assert [r["exec_mode"] for r in ok] == ["cpu-single", "gpu"], ok
for r in ok:
    assert (r["status"], r["diag_mode"], r["pulse_rhs"], r["freq_mhz"]) == ("ok", "m-hallen", "Nec2", "7.100000"), r
    # rel_res and sin_rel_res differ, so a prefix match of one on the other shows.
    assert (r["abs_res"], r["rel_res"], r["diag_spread"], r["sin_rel_res"]) == ("1.1e-3", "2.2e-3", "3.3e-1", "4.4e-5"), r
for r in bad:
    assert r["status"] == "fail" and r["diag_mode"] == "" and r["rel_res"] == "", r
PY
}
check "remote: the body run for real, each run's output in a directory of its own, removed after" remote_real
# real_run decks: the real body once, hallen on cpu, one run; leaves the exit
# status in real_rc and the decks fnec was given in decks.log.
real_run() {
  real_rc=0
  rm -f "${real}/home/fnec.log" "${real}/home/decks.log" "${real}/home/pwned"*
  (
    unset FNEC_BENCH_HISTORY FNEC_BENCH_TARGET
    cd "${tmp}"
    PATH="${real}/bin:${PATH}" REAL_HOME="${real}/home" REAL_TMP="${real}/rtmp" REAL_BIN="${real}/bin" \
      FNEC_LOCAL_DIR="${tmp}/ws" FNEC_BENCH_OUT="${tmp}/out/rq.csv" FNEC_BOOTSTRAP_RUST=0 \
      FNEC_BENCH_DECKS="$1" FNEC_BENCH_SOLVERS="hallen" FNEC_BENCH_EXECS="cpu" \
      FNEC_BENCH_RUNS=1 "${S}/pi-remote-benchmark.sh" h rr < /dev/null > "${tmp}/real.out" 2>&1
  ) || real_rc=$?
}
real_quote() { # a quote in a deck name reaches fnec and the CSV verbatim
  real_run "o'neil.nec" &&
    [[ "${real_rc}" -eq 0 ]] && [[ "$(cat "${real}/home/decks.log")" == "o'neil.nec" ]] &&
    pyc "${tmp}/out/rq.csv" <<'PY'
import csv, sys
rows = list(csv.DictReader(open(sys.argv[1], newline="")))
assert [r["deck"] for r in rows] == ["o'neil.nec"], rows
PY
}
check "remote: a deck with a quote reaches the remote body verbatim (FND-470)" real_quote
real_inject() { # a list that would close the quote is deck names, run nothing else
  # shellcheck disable=SC2016 # the $HOME is the payload, not to expand here
  real_run 'x.nec'"'"'; touch $HOME/pwned; '"'" &&
    [[ "${real_rc}" -eq 0 ]] && [[ ! -e "${real}/home/pwned" ]] &&
    [[ "$(cat "${real}/home/decks.log")" == "x.nec';"$'\n'"touch"$'\n''$HOME/pwned;'$'\n'"'" ]]
}
check "remote: a deck list holding a quote and a command runs no command, its words are decks" real_inject
subdir_refused() { # value; refused before any sync
  rm -f "${tmp}/out/sd.csv"
  remote_refused_1 sd "${tmp}/canned-ok.tsv" FNEC_REMOTE_REPO_SUBDIR="$1" && [[ ! -e "${tmp}/mark.rsync" ]] &&
    command grep -qF 'error: remote repo subdir must be a relative path' "${tmp}/remote.out"
}
# (An empty value is the default subdir, as an unset one.)
for v in . .. git/.. ./git /abs "o'neil" "a b" "git//x" "git/"; do
  check "remote: subdir '${v}' is refused before any sync, exit 1 (FND-470)" subdir_refused "${v}"
done
subdir_ok() {
  remote "${tmp}/canned-ok.tsv" "${tmp}/out/sdok.csv" FNEC_REMOTE_REPO_SUBDIR=git/fnec-rust.v2_x && [[ -e "${tmp}/mark.rsync" ]]
}
check "remote: a plain subdir path is accepted (control)" subdir_ok

# --- 8. columns by name (FND-450) ---------------------------------------------
# Every fixture is written by name from per-record values, and every column a
# reader uses holds a value no other column holds, so a positional read of any
# column shows in some value. The history form shifts every column by three.
cat > "${tmp}/fx.py" <<'PY'
import csv, sys, ast
HDR = {
  "local": "timestamp_unix_ms,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,exec,freq_mhz,abs_res,rel_res,diag_spread,sin_rel_res",
  "local16": "timestamp_unix_ms,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,exec,freq_mhz,abs_res,rel_res,diag_spread,sin_rel_res,run_exec",
  "remote": "timestamp_utc,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,freq_mhz,abs_res,rel_res,exec_mode,diag_spread,sin_rel_res",
  "remote12": "timestamp_utc,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,freq_mhz,abs_res,rel_res",
  "history": "ingested_at_utc,git_sha,source_csv,timestamp_utc,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,freq_mhz,abs_res,rel_res,exec_mode,diag_spread,sin_rel_res,elapsed_form",
  "history_old": "ingested_at_utc,git_sha,source_csv,timestamp_utc,target,deck,solver,run,status,elapsed_ms,diag_mode,pulse_rhs,freq_mhz,abs_res,rel_res,exec_mode,diag_spread,sin_rel_res",
}
DEF = {"timestamp_unix_ms": "1767225600000", "timestamp_utc": "2026-01-01T00:00:00Z",
       "ingested_at_utc": "2026-02-02T00:00:00Z", "git_sha": "abc", "source_csv": "s.csv",
       "target": "u@h", "run": "9", "pulse_rhs": "P", "freq_mhz": "14.2",
       "deck": "d.nec", "solver": "hallen", "status": "ok", "elapsed_ms": "100",
       "diag_mode": "hallen", "abs_res": "1.1e-03", "rel_res": "2.2e-03", "exec": "cpu",
       "diag_spread": "3.3e-01", "sin_rel_res": "4.4e-05", "elapsed_form": "run",
       "run_exec": "cpu"}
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
REC="{'deck':'p.nec','solver':'sinusoidal','status':'ok','elapsed_ms':'123','diag_mode':'sinusoidal','abs_res':'5e-3','rel_res':'6e-3','exec':'gpu','diag_spread':'7e-1','sin_rel_res':'8e-5','freq_mhz':'7.100000'}"
project_is() { # form, expected canonical row (tab-joined), expected form word
  local f="${tmp}/pj-$1.csv"
  fx "${f}" "$1" "[${REC}]" &&
    python3 -I "${io}" project "${f}" > "${tmp}/pj.tsv" &&
    [[ "$(sed -n 1p "${tmp}/pj.tsv")" == $'deck\tsolver\tstatus\telapsed_ms\tdiag_mode\tabs_res\trel_res\texec\tdiag_spread\tsin_rel_res\ttarget\tpulse_rhs\tfreq_mhz' ]] &&
    [[ "$(sed -n 2p "${tmp}/pj.tsv")" == "$2" ]] && [[ "$(wc -l < "${tmp}/pj.tsv")" -eq 2 ]] &&
    [[ "$(python3 -I "${io}" form "${f}")" == "$3" ]]
}
FULL=$'p.nec\tsinusoidal\tok\t123\tsinusoidal\t5e-3\t6e-3\tgpu\t7e-1\t8e-5\tu@h\tP\t7.100000'
check "project: local form by name" project_is local "${FULL}" local
check "project: remote form by name" project_is remote "${FULL}" remote
check "project: history form by name, every column shifted; a run history is remote-form (FND-454)" project_is history "${FULL}" remote
check "project: a history without elapsed_form reads by name; its form is unrecorded" project_is history_old "${FULL}" history
check "project: 12-column remote form, exec cpu, residuals n/a" \
  project_is remote12 $'p.nec\tsinusoidal\tok\t123\tsinusoidal\t5e-3\t6e-3\tcpu\tn/a\tn/a\tu@h\tP\t7.100000' remote
check "project: a header of only the four required names" \
  project_is "hdr:elapsed_ms,status,solver,deck" $'p.nec\tsinusoidal\tok\t123\t\tn/a\tn/a\tcpu\tn/a\tn/a\t\t\t' unknown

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
  project_refused "deck,solver,status,elapsed_ms,pulse_rhs" --require-mode
check "project: --require-mode refuses a header without pulse_rhs (FND-453)" \
  project_refused "deck,solver,status,elapsed_ms,diag_mode" --require-mode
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
    { local rc=0; "${S}/pi-benchmark-compare.sh" --gpu-vs-cpu-max-pct 25 "${tmp}/g5-$1.csv" > "${tmp}/g5o.csv" 2>/dev/null || rc=$?
      [[ "${rc}" -eq 2 ]]; } &&
    pyr '
r = key(sys.argv[1], "g.nec", "hallen")
assert (r["cpu_runs"], r["gpu_runs"], r["cpu_avg_ms"], r["gpu_avg_ms"]) == ("2", "1", "120.000", "60.000"), r
' "${tmp}/g5o.csv"
}
# The failed gpu row fails G5 (FND-463, exit 2) and its poison value stays out
# of the averages.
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
  fx "${tmp}/eb.csv" remote "[{'deck':'b.nec','elapsed_ms':'77'}]" || return 1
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
check "compare: a run-form history against itself is not refused or warned" same_form_quiet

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
assert s1 == [["s.nec", "sinusoidal", "gpu", "30.0000", "runs=3", "failed=1"]], s1
s2 = sorted(l.split() for l in body(2).splitlines())
assert s2 == [["pulse", "2"], ["sinusoidal", "1"], ["zz", "1"]], s2
fb = list(csv.reader(body(3).splitlines()))
assert len(fb) == 2 and all(len(r) == 19 for r in fb), fb
assert sorted(r[7] for r in fb) == ["r1", "r2"], fb   # r4 failed: not a fallback (FND-473)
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
assert [l.split() for l in body(1).splitlines()] == [["q.nec", "sinusoidal", "cpu", "100.0000", "runs=1", "failed=0"]], body(1)
assert body(3) == "None found." and body(4) == "" and body(5) == "", sec
PY
}
check "summary: a 12-column file keys exec cpu and prints no residual rows" summary_r12_ok

# --- 9. target (FND-452) and pulse_rhs (FND-453) -----------------------------
# Runs a script and keeps its exit status, stdout and stderr.
run() { # out-prefix, script, args...
  local o="$1" rc=0
  shift
  "$@" > "${tmp}/${o}.out" 2> "${tmp}/${o}.err" || rc=$?
  echo "${rc}" > "${tmp}/${o}.rc"
}
rc_is() { [[ "$(cat "${tmp}/$1.rc")" -eq "$2" ]]; }
CMP="${S}/pi-benchmark-compare.sh"
SUM="${S}/pi-benchmark-summary.sh"
# Two targets; B's rows first, each value distinct, so a row of the wrong
# target shows in every average.
fx "${tmp}/two.csv" remote "[
 {'target':'B','deck':'t.nec','elapsed_ms':'900','solver':'sinusoidal','diag_mode':'pulse','run':'rB1'},
 {'target':'B','deck':'t.nec','elapsed_ms':'700','solver':'sinusoidal','diag_mode':'pulse','run':'rB2'},
 {'target':'A','deck':'t.nec','elapsed_ms':'100','solver':'sinusoidal','diag_mode':'pulse','run':'rA1'},
 {'target':'A','deck':'t.nec','elapsed_ms':'300','solver':'sinusoidal','diag_mode':'sinusoidal','run':'rA2'}]"
fx "${tmp}/oneA.csv" remote "[{'target':'A','deck':'t.nec','elapsed_ms':'400','solver':'sinusoidal','diag_mode':'pulse'}]"
fx "${tmp}/oneB.csv" remote "[{'target':'B','deck':'t.nec','elapsed_ms':'400','solver':'sinusoidal','diag_mode':'pulse'}]"

two_refused() { # out-prefix, script, args...
  run "$@" && rc_is "$1" 1 && [[ ! -s "${tmp}/$1.out" ]] &&
    command grep -q 'records name 2 targets ("A", "B"); select one with --target NAME' "${tmp}/$1.err"
}
check "target: compare refuses a base naming two targets, exit 1, names both" \
  two_refused tb "${CMP}" "${tmp}/two.csv" "${tmp}/oneA.csv"
check "target: compare refuses a candidate naming two targets" \
  two_refused tc "${CMP}" "${tmp}/oneA.csv" "${tmp}/two.csv"
check "target: G5 refuses a file naming two targets" \
  two_refused tg "${CMP}" --gpu-vs-cpu-max-pct 25 "${tmp}/two.csv"
check "target: summary refuses a file naming two targets" two_refused ts "${SUM}" "${tmp}/two.csv"
fail_row_counts() {
  fx "${tmp}/tf.csv" remote "[{'target':'A','deck':'f.nec'},{'target':'B','deck':'f.nec','status':'fail'}]" &&
    run tf "${CMP}" "${tmp}/tf.csv" "${tmp}/tf.csv" && rc_is tf 1
}
check "target: a target named only by a fail row still counts" fail_row_counts

select_compare() {
  run sc "${CMP}" --target A "${tmp}/two.csv" "${tmp}/oneA.csv" && rc_is sc 0 &&
    pyr '
r = key(sys.argv[1], "t.nec", "sinusoidal", "cpu")
assert (r["base_runs"], r["base_avg_ms"], r["cand_avg_ms"]) == ("2", "200.000", "400.000"), r
' "${tmp}/sc.out"
}
check "target: compare --target A reads only A's rows of a two-target file" select_compare
select_g5() {
  fx "${tmp}/g2.csv" remote "[
   {'target':'B','deck':'g.nec','exec':'cpu','elapsed_ms':'1000'},{'target':'B','deck':'g.nec','exec':'gpu','elapsed_ms':'9000'},
   {'target':'A','deck':'g.nec','exec':'cpu','elapsed_ms':'100'},{'target':'A','deck':'g.nec','exec':'gpu','elapsed_ms':'90'}]" &&
    run sg "${CMP}" --target A --gpu-vs-cpu-max-pct 25 "${tmp}/g2.csv" && rc_is sg 0 &&
    pyr '
r = key(sys.argv[1], "g.nec", "hallen")
assert (r["cpu_avg_ms"], r["gpu_avg_ms"]) == ("100.000", "90.000"), r
' "${tmp}/sg.out"
}
check "target: G5 --target A reads only A's rows" select_g5
select_summary() {
  run ss "${SUM}" --target A "${tmp}/two.csv" && rc_is ss 0 &&
    pyc "${tmp}/ss.out" <<'PY'
import csv, sys
sec = open(sys.argv[1]).read().split("--- ")
body = lambda i: sec[i].split("\n", 1)[1].strip()
assert [l.split() for l in body(1).splitlines()] == [["t.nec", "sinusoidal", "cpu", "200.0000", "runs=2", "failed=0"]], body(1)
# Section 3 prints A's fallback row from the plain conversion: B's rows come
# first in the file, so an unfiltered copy would print rB1 here.
fb = list(csv.reader(body(3).splitlines()))
assert [r[4] for r in fb] == ["rA1"] and fb[0][1] == "A", fb
PY
}
check "target: summary --target A, every section A's, section 3 aligned" select_summary

absent_refused() {
  run ta "${CMP}" --target C "${tmp}/two.csv" "${tmp}/oneA.csv" && rc_is ta 1 && [[ ! -s "${tmp}/ta.out" ]] &&
    command grep -q 'no records for target "C"; targets present: "A", "B"' "${tmp}/ta.err"
}
check "target: --target C with no C rows is refused, naming the targets present" absent_refused
header_only_3() {
  fx "${tmp}/ho.csv" remote "[]" &&
    run h1 "${CMP}" --target A "${tmp}/ho.csv" "${tmp}/ho.csv" && rc_is h1 3 &&
    run h2 "${CMP}" --target A "${tmp}/empty.csv" "${tmp}/oneA.csv" && rc_is h2 3 &&
    fx "${tmp}/hn.csv" "hdr:deck,solver,status,elapsed_ms" "[]" &&
    run h3 "${CMP}" --target A "${tmp}/hn.csv" "${tmp}/hn.csv" && rc_is h3 3
}
check "target: an empty or header-only file under --target is exit 3, not refused" header_only_3
no_column() {
  fx "${tmp}/nc2.csv" "hdr:deck,solver,status,elapsed_ms" "[{'deck':'t.nec','solver':'sinusoidal'}]" &&
    run n2 "${CMP}" "${tmp}/nc2.csv" "${tmp}/oneA.csv" && rc_is n2 0 &&
    ! command grep -q 'compare two machines' "${tmp}/n2.err" &&
    run n3 "${CMP}" --target A "${tmp}/nc2.csv" "${tmp}/oneA.csv" && rc_is n3 1 &&
    command grep -q 'has no target column, so --target cannot select rows' "${tmp}/n3.err"
}
check "target: a file with no target column is one target; --target on it is refused" no_column
empty_target() {
  fx "${tmp}/et.csv" remote "[{'target':'','deck':'e.nec','elapsed_ms':'11'},{'target':'A','deck':'e.nec','elapsed_ms':'99'}]" &&
    run et "${CMP}" --target "" "${tmp}/et.csv" "${tmp}/et.csv" && rc_is et 0 &&
    pyr '
r = key(sys.argv[1], "e.nec", "hallen", "cpu")
assert (r["base_runs"], r["base_avg_ms"]) == ("1", "11.000"), r
' "${tmp}/et.out"
}
check 'target: --target "" selects the rows with an empty target' empty_target
odd_names() {
  local q='u@h,x"y'
  fx "${tmp}/on.csv" remote "[{'target':'${q//\'/}','deck':'o.nec','elapsed_ms':'5'},{'target':'B','deck':'o.nec','elapsed_ms':'50'}]" &&
    run o1 "${CMP}" --target "${q}" "${tmp}/on.csv" "${tmp}/on.csv" && rc_is o1 0 &&
    pyr 'r = key(sys.argv[1], "o.nec", "hallen", "cpu"); assert r["base_avg_ms"] == "5.000", r' "${tmp}/o1.out" ||
    return 1
  # A literal backslash-t reaches the warning verbatim (no escape reading); a
  # byte that is not UTF-8 is shown escaped, not dropped.
  fx "${tmp}/bs.csv" remote "[{'target':'p\\\\tq','deck':'t.nec','solver':'sinusoidal'}]" &&
    run o2 "${CMP}" "${tmp}/bs.csv" "${tmp}/oneA.csv" && rc_is o2 0 &&
    command grep -qF 'warning: base is target "p\tq", candidate target "A"' "${tmp}/o2.err" ||
    return 1
  python3 -I -c '
import sys
open(sys.argv[1], "wb").write(b"target,deck,solver,status,elapsed_ms\nA,d,h,ok,1\nz\xff,d,h,ok,2\n")' "${tmp}/nu.csv" &&
    run o3 "${CMP}" "${tmp}/nu.csv" "${tmp}/nu.csv" && rc_is o3 1 &&
    command grep -qF '("A", "z\xff")' "${tmp}/o3.err"
}
check "target: names with a comma, quote, backslash or non-UTF-8 byte survive" odd_names
cross_warned() {
  run cw "${CMP}" "${tmp}/oneA.csv" "${tmp}/oneB.csv" && rc_is cw 0 &&
    command grep -qF 'warning: base is target "A", candidate target "B": the timings compare two machines' "${tmp}/cw.err" &&
    pyr 'key(sys.argv[1], "t.nec", "sinusoidal", "cpu")' "${tmp}/cw.out" &&
    run cx "${CMP}" --max-delta-pct 1000 "${tmp}/oneA.csv" "${tmp}/oneB.csv" && rc_is cx 0 &&
    command grep -qF 'compare two machines' "${tmp}/cx.err"
}
check "target: base A against candidate B is compared, with a warning (also with a threshold)" cross_warned
same_target_quiet() { # control: passes before the change too
  run sq "${CMP}" "${tmp}/oneA.csv" "${tmp}/oneA.csv" && rc_is sq 0 && [[ ! -s "${tmp}/sq.err" ]]
}
check "target: same target on both sides warns nothing (control)" same_target_quiet

# pulse_rhs: diag_mode is equal and known in every case, so only pulse_rhs
# can fail; the violation must name pulse_rhs and the mode check stay quiet.
rhs_case() { # expected-exit base-recs cand-recs [flag]
  local rc=0
  fx "${tmp}/rb.csv" remote "$2" && fx "${tmp}/rc.csv" remote "$3" &&
    { "${CMP}" ${4:+"$4"} "${tmp}/rb.csv" "${tmp}/rc.csv" > "${tmp}/rh.out" 2> "${tmp}/rh.err" || rc=$?; }
  [[ "${rc}" -eq "$1" ]] && ! command grep -q '^mode drift violation' "${tmp}/rh.err" &&
    if [[ "$1" -eq 2 ]]; then command grep -q '^pulse_rhs drift violation' "${tmp}/rh.err"; else [[ ! -s "${tmp}/rh.err" ]]; fi
}
check "pulse_rhs: drift fails --fail-on-mode-drift, exit 2, naming pulse_rhs" \
  rhs_case 2 "[{'pulse_rhs':'Nec2'}]" "[{'pulse_rhs':'Raw'}]" --fail-on-mode-drift
check "pulse_rhs: an empty pulse_rhs on both sides fails, exit 2" \
  rhs_case 2 "[{'pulse_rhs':''}]" "[{'pulse_rhs':''}]" --fail-on-mode-drift
check "pulse_rhs: a literal unknown (fnec --hosts rows) fails, exit 2" \
  rhs_case 2 "[{'pulse_rhs':'unknown'}]" "[{'pulse_rhs':'unknown'}]" --fail-on-mode-drift
check "pulse_rhs: mixed on both sides fails, exit 2" \
  rhs_case 2 "[{'pulse_rhs':'Raw'},{'pulse_rhs':'Nec2'}]" "[{'pulse_rhs':'Nec2'},{'pulse_rhs':'Raw'}]" --fail-on-mode-drift
check "pulse_rhs: equal on both sides passes (control)" \
  rhs_case 0 "[{'pulse_rhs':'Nec2'}]" "[{'pulse_rhs':'Nec2'}]" --fail-on-mode-drift
rhs_reported() {
  rhs_case 0 "[{'pulse_rhs':'Nec2'}]" "[{'pulse_rhs':'Raw'}]" &&
    pyr '
r = key(sys.argv[1], "d.nec", "hallen", "cpu")
assert (r["base_pulse_rhs"], r["cand_pulse_rhs"]) == ("Nec2", "Raw"), r
' "${tmp}/rh.out"
}
check "pulse_rhs: without the flag a drift is reported in its columns, exit 0, quiet" rhs_reported
rhs_unknown_reported() {
  rhs_case 0 "[{'pulse_rhs':'Nec2'},{'pulse_rhs':'unknown'}]" "[{'pulse_rhs':'Nec2'},{'pulse_rhs':''}]" &&
    pyr '
r = key(sys.argv[1], "d.nec", "hallen", "cpu")
assert (r["base_pulse_rhs"], r["cand_pulse_rhs"]) == ("unknown", "unknown"), r
' "${tmp}/rh.out"
}
check "pulse_rhs: a row saying unknown makes the key unknown, as an empty one does" rhs_unknown_reported
g5_no_rhs() {
  fx "${tmp}/g5r.csv" remote "[{'deck':'g.nec','exec':'cpu','elapsed_ms':'100','pulse_rhs':'Nec2'},{'deck':'g.nec','exec':'gpu','elapsed_ms':'90','pulse_rhs':'Raw'}]" &&
    run gr "${CMP}" --gpu-vs-cpu-max-pct 25 "${tmp}/g5r.csv" && rc_is gr 0
}
check "pulse_rhs: G5 does not compare pulse_rhs between gpu and cpu rows (by design)" g5_no_rhs

trend_targets() {
  fx "${tmp}/ht.csv" history "[
   {'target':'A','deck':'h.nec','elapsed_ms':'10'},{'target':'B','deck':'h.nec','elapsed_ms':'1000'}]" &&
    "${S}/pi-benchmark-history.sh" trend "${tmp}/ht.csv" > "${tmp}/ht.out" &&
    pyc "${tmp}/ht.out" <<'PY'
import csv, sys
rows = list(csv.reader(open(sys.argv[1], newline="")))
assert rows[0][3] == "target", rows[0]
got = sorted((r[3], r[5]) for r in rows[1:])
assert got == [("A", "10.000"), ("B", "1000.000")], rows
PY
}
check "trend: two targets are two trends, never averaged" trend_targets

# --- 10. diag_mode per frequency point (FND-457) -----------------------------
# A sinusoidal sweep picks its mode per point (a fallback at some frequencies),
# so one key may hold several modes and still match; a point whose own rows
# disagree, a point on one side only, or a differing point fails.
SN=sinusoidal; FB='sinusoidal->hallen(residual)'
pt() { # freq mode ... -> a python list of remote records, one per pair
  local out="[" sep=""
  while [[ $# -gt 0 ]]; do
    out+="${sep}{'solver':'sinusoidal','freq_mhz':'$1','diag_mode':'$2'}"; sep=","; shift 2
  done
  printf '%s]' "${out}"
}
mode_case() { # expected-exit form base-recs cand-recs flag(or -) [line fragment ...]
  local rc=0 want="$1" form="$2" b="$3" c="$4" flag="$5"; shift 5
  fx "${tmp}/mb.csv" "${form}" "${b}" && fx "${tmp}/mc.csv" "${form}" "${c}" &&
    { if [[ "${flag}" == - ]]; then "${CMP}" "${tmp}/mb.csv" "${tmp}/mc.csv"; else "${CMP}" "${flag}" "${tmp}/mb.csv" "${tmp}/mc.csv"; fi > "${tmp}/m.out" 2> "${tmp}/m.err" || rc=$?; }
  [[ "${rc}" -eq "${want}" ]] || return 1
  if [[ "${want}" -eq 0 ]]; then [[ ! -s "${tmp}/m.err" ]] || return 1; fi
  local frag
  for frag in "$@"; do command grep -F -- "${frag}" "${tmp}/m.err" | command grep -q '^mode drift violation' || return 1; done
}
check "mode per point: one point mixed on both sides fails, exit 2, naming mixed and the point" \
  mode_case 2 remote "$(pt 10 $SN 10 "$FB")" "$(pt 10 $SN 10 "$FB")" --fail-on-mode-drift \
  'base_mode=mixed cand_mode=mixed freq_mhz=10'
check "mode per point: a sweep with a fallback at the same points on both sides passes" \
  mode_case 0 remote "$(pt 10 $SN 12 "$FB" 14 $SN)" "$(pt 14 $SN 10 $SN 12 "$FB")" --fail-on-mode-drift
check "mode per point: the same share of fallbacks at other points fails" \
  mode_case 2 remote "$(pt 10 $SN 12 "$FB")" "$(pt 10 "$FB" 12 $SN)" --fail-on-mode-drift \
  "base_mode=${SN} cand_mode=${FB} freq_mhz=10" "base_mode=${FB} cand_mode=${SN} freq_mhz=12"
check "mode per point: 2 of 5 points falling back against 4 of 5 fails" \
  mode_case 2 remote "$(pt 10 $SN 12 "$FB" 14 "$FB" 16 $SN 18 $SN)" \
  "$(pt 10 "$FB" 12 "$FB" 14 "$FB" 16 "$FB" 18 $SN)" --fail-on-mode-drift \
  'freq_mhz=10' 'freq_mhz=16'
check "mode per point: mixed on one side only fails" \
  mode_case 2 remote "$(pt 10 $SN 10 "$FB")" "$(pt 10 $SN)" --fail-on-mode-drift \
  "base_mode=mixed cand_mode=${SN} freq_mhz=10"
check "mode per point: a point on one side only fails as missing" \
  mode_case 2 remote "$(pt 10 $SN 12 $SN)" "$(pt 10 $SN)" --fail-on-mode-drift \
  "base_mode=${SN} cand_mode=missing freq_mhz=12"
check "mode per point: one mode at every point passes (control)" \
  mode_case 0 remote "$(pt 10 $SN 12 $SN)" "$(pt 12 $SN 10 $SN)" --fail-on-mode-drift
check "mode per point: without --fail-on-mode-drift a mixed point does not fail" \
  mode_case 0 remote "$(pt 10 $SN 10 "$FB")" "$(pt 10 $SN 10 "$FB")" -
check "mode per point: no freq_mhz column is one point per key, and mixed there fails" \
  mode_case 2 "hdr:deck,solver,status,elapsed_ms,diag_mode,pulse_rhs" \
  "$(pt 10 $SN 12 "$FB")" "$(pt 10 $SN 12 "$FB")" --fail-on-mode-drift \
  'base_mode=mixed cand_mode=mixed freq_mhz=n/a'

# A key with no freq_mhz on one side (a blank cell) is compared at key level
# (FND-468): before, its rows on each side were disjoint points, two "missing".
# mode_one: as mode_case, and exactly one violation line, none "missing".
mode_one() {
  mode_case "$@" &&
    [[ "$(command grep -c '^mode drift violation' "${tmp}/m.err")" -eq 1 ]] &&
    ! command grep -q 'missing' "${tmp}/m.err"
}
check "mode, no freq_mhz on one side: the same mode passes" \
  mode_case 0 remote "$(pt '' $SN)" "$(pt 7.1 $SN)" --fail-on-mode-drift
check "mode, no freq_mhz on one side: a differing mode fails once, at key level" \
  mode_one 2 remote "$(pt '' $SN)" "$(pt 7.1 "$FB")" --fail-on-mode-drift \
  "base_mode=${SN} cand_mode=${FB} freq_mhz=n/a"
check "mode, no freq_mhz on one side: two modes there fail as mixed" \
  mode_one 2 remote "$(pt '' $SN '' "$FB")" "$(pt 7.1 $SN)" --fail-on-mode-drift \
  "base_mode=mixed cand_mode=${SN} freq_mhz=n/a"
check "mode, no freq_mhz on one side: a sweep of one mode against it passes" \
  mode_case 0 remote "$(pt '' $SN)" "$(pt 10 $SN 12 $SN)" --fail-on-mode-drift
check "mode, no freq_mhz on one side: a sweep with a fallback cannot pass against it (mixed)" \
  mode_one 2 remote "$(pt '' $SN)" "$(pt 10 $SN 12 "$FB")" --fail-on-mode-drift \
  "base_mode=${SN} cand_mode=mixed freq_mhz=n/a"
one_side_blank_key() { # a key on one side only, its rows without freq_mhz: still missing
  mode_case 2 remote "[{'deck':'x.nec','solver':'sinusoidal','freq_mhz':'','diag_mode':'${SN}'},{'solver':'sinusoidal','freq_mhz':'10','diag_mode':'${SN}'}]" \
    "$(pt 10 $SN)" --fail-on-mode-drift \
    "deck=x.nec solver=sinusoidal exec=cpu base_mode=${SN} cand_mode=missing freq_mhz=n/a" &&
    [[ "$(command grep -c '^mode drift violation' "${tmp}/m.err")" -eq 1 ]]
}
check "mode, no freq_mhz: a key on one side only is still missing" one_side_blank_key

# --- 11. failed runs are counted, not dropped (FND-463) -----------------------
# fr: expected-exit, base-recs, cand-recs, then compare flags ("-" for none).
# Leaves fr.out / fr.err. A failed row's elapsed_ms is a poison value, so an
# average that took it in shows in the report.
fr() {
  local want="$1" b="$2" c="$3" rc=0
  shift 3
  [[ "${1:-}" == "-" ]] && shift
  fx "${tmp}/frb.csv" remote "${b}" && fx "${tmp}/frc.csv" remote "${c}" &&
    { "${CMP}" "$@" "${tmp}/frb.csv" "${tmp}/frc.csv" > "${tmp}/fr.out" 2> "${tmp}/fr.err" || rc=$?; }
  [[ "${rc}" -eq "${want}" ]]
}
err_has() { command grep -qxF "$1" "${tmp}/fr.err"; }
FOK="{'deck':'f.nec','elapsed_ms':'100'}"
FBAD="{'deck':'f.nec','status':'fail','elapsed_ms':'99999'}"
FERR="{'deck':'f.nec','status':'error','elapsed_ms':'99999'}"
cand_partial() { # gate flags
  fr 2 "[${FOK}]" "[${FOK},${FBAD},${FERR}]" "$@" &&
    err_has 'failed runs violation: deck=f.nec solver=hallen exec=cpu base_failed=0 cand_failed=2' &&
    pyr '
r = key(sys.argv[1], "f.nec", "hallen", "cpu")
assert (r["cand_runs"], r["cand_avg_ms"]) == ("1", "100.000"), r
' "${tmp}/fr.out"
}
check "failed runs: two of three candidate runs failed under --max-delta-pct, exit 2" \
  cand_partial --max-delta-pct 1000
check "failed runs: the same under --fail-on-mode-drift, exit 2" \
  cand_partial --fail-on-mode-drift
cand_partial_plain() {
  fr 0 "[${FOK}]" "[${FOK},${FBAD},${FERR}]" - &&
    err_has 'warning: failed runs: deck=f.nec solver=hallen exec=cpu base_failed=0 cand_failed=2' &&
    ! command grep -q 'violation' "${tmp}/fr.err"
}
check "failed runs: a plain report warns and exits 0" cand_partial_plain
base_failed() {
  fr 2 "[${FOK},${FBAD}]" "[${FOK}]" --max-delta-pct 1000 &&
    err_has 'failed runs violation: deck=f.nec solver=hallen exec=cpu base_failed=1 cand_failed=0'
}
check "failed runs: a failed base row fails too, naming the side" base_failed
cand_all_failed() {
  fr 2 "[${FOK}]" "[${FBAD}]" --max-delta-pct 15 &&
    err_has 'failed runs violation: deck=f.nec solver=hallen exec=cpu base_failed=0 cand_failed=1'
}
check "failed runs: an all-failed candidate no longer passes --max-delta-pct as -100%" cand_all_failed
both_failed_report() {
  local g="{'deck':'g.nec','elapsed_ms':'100'}"
  fr 2 "[${FBAD},${g}]" "[${FBAD},${g}]" --max-delta-pct 1000 &&
    err_has 'failed runs violation: deck=f.nec solver=hallen exec=cpu base_failed=1 cand_failed=1' &&
    ! command grep -q '^mode drift violation' "${tmp}/fr.err" &&
    pyr 'assert [r["deck"] for r in rows(sys.argv[1])] == ["g.nec"], rows(sys.argv[1])' "${tmp}/fr.out" &&
    fr 2 "[${FBAD},${g}]" "[${g}]" --fail-on-mode-drift &&
    err_has 'failed runs violation: deck=f.nec solver=hallen exec=cpu base_failed=1 cand_failed=0' &&
    ! command grep -q 'deck=f.nec.*missing' "${tmp}/fr.err" &&
    pyr 'assert [r["deck"] for r in rows(sys.argv[1])] == ["g.nec"], rows(sys.argv[1])' "${tmp}/fr.out"
}
check "failed runs: a key failed on both sides, or failed and absent, is named but adds no row or mode violation" \
  both_failed_report
precedence() {
  fr 2 "[${FBAD}]" "[${FBAD}]" --max-delta-pct 15 &&
    err_has 'failed runs violation: deck=f.nec solver=hallen exec=cpu base_failed=1 cand_failed=1' &&
    fr 3 "[${FBAD}]" "[${FBAD}]" - &&
    err_has 'warning: failed runs: deck=f.nec solver=hallen exec=cpu base_failed=1 cand_failed=1'
}
check "failed runs: a violation (2) wins over nothing compared (3); a plain report is 3 with the warning" precedence
all_ok_quiet() { # control: passes before the change too
  fr 0 "[${FOK},${FOK}]" "[${FOK}]" --max-delta-pct 1000 --fail-on-mode-drift && [[ ! -s "${tmp}/fr.err" ]]
}
check "failed runs: all rows ok, no warning (control)" all_ok_quiet
other_target() {
  fr 0 "[{'target':'A','deck':'f.nec'},{'target':'B','deck':'f.nec','status':'fail'}]" \
    "[{'target':'A','deck':'f.nec'}]" --target A --max-delta-pct 1000 && [[ ! -s "${tmp}/fr.err" ]]
}
check "failed runs: a failed row of a target --target did not select is not counted" other_target

# G5: g5: expected-exit, recs; leaves g5.out / g5.err.
g5() {
  local rc=0
  fx "${tmp}/g5f.csv" remote "$2" &&
    { "${CMP}" --gpu-vs-cpu-max-pct 1000 "${tmp}/g5f.csv" > "${tmp}/g5.out" 2> "${tmp}/g5.err" || rc=$?; }
  [[ "${rc}" -eq "$1" ]]
}
g5_err() { command grep -qxF "$1" "${tmp}/g5.err"; }
GG="{'deck':'g.nec','exec':'gpu','elapsed_ms':'60'}"
GS="{'deck':'g.nec','exec':'cpu-single','elapsed_ms':'100'}"
GC="{'deck':'g.nec','exec':'cpu','elapsed_ms':'10'}"
g5_cs_failed() {
  g5 2 "[${GG},${GC},{'deck':'g.nec','exec':'cpu-single','status':'fail'}]" &&
    g5_err 'failed runs violation: deck=g.nec solver=hallen gpu_failed=0 cpu_single_failed=1 cpu_failed=0'
}
check "failed runs G5: every cpu-single run failed, the cpu fallback baseline does not pass" g5_cs_failed
g5_cpu_not_baseline() {
  g5 0 "[${GG},${GS},{'deck':'g.nec','exec':'cpu','status':'fail'},{'deck':'g.nec','exec':'hybrid','status':'fail'}]" &&
    [[ ! -s "${tmp}/g5.err" ]]
}
check "failed runs G5: a failed cpu or hybrid row beside cpu-single is not read, exit 0" g5_cpu_not_baseline
g5_cpu_baseline() {
  g5 2 "[${GG},${GC},{'deck':'g.nec','exec':'cpu','status':'fail'}]" &&
    g5_err 'failed runs violation: deck=g.nec solver=hallen gpu_failed=0 cpu_single_failed=0 cpu_failed=1'
}
check "failed runs G5: a failed cpu row where cpu is the baseline fails" g5_cpu_baseline

# --- 12. rows on one side only (FND-464) --------------------------------------
# pt2: deck, then freq:count pairs; one ok row per count at that point.
pt2() {
  local d="$1" out="" f n i
  shift
  while [[ $# -gt 0 ]]; do
    f="${1%%:*}"; n="${1##*:}"; shift
    for ((i = 0; i < n; i++)); do out+="{'deck':'${d}','freq_mhz':'${f}'},"; done
  done
  printf '[%s]' "${out%,}"
}
GK="$(pt2 g.nec 10:1)"
both() { printf '[%s,%s]' "${1:1:${#1}-2}" "${2:1:${#2}-2}"; }
one_sided_cand() {
  # Uneven base points: a one-sided key gets its key line only, no point or
  # uneven line.
  fr 2 "$(both "$(pt2 a.nec 10:2 12:1)" "${GK}")" "${GK}" --max-delta-pct 1000 &&
    err_has 'no ok rows violation: deck=a.nec solver=hallen exec=cpu side=candidate' &&
    [[ "$(command grep -c 'deck=a.nec' "${tmp}/fr.err")" -eq 1 ]] &&
    pyr '
r = key(sys.argv[1], "a.nec", "hallen", "cpu")
assert (r["cand_runs"], r["cand_avg_ms"], r["delta_ms"], r["delta_pct"], r["base_avg_ms"]) == ("0", "n/a", "n/a", "n/a", "100.000"), r
' "${tmp}/fr.out"
}
check "one side: a key with no ok row on the candidate fails --max-delta-pct, once, its cells n/a" one_sided_cand
one_sided_base() {
  fr 2 "${GK}" "$(both "$(pt2 a.nec 10:1)" "${GK}")" --max-delta-pct 1000 &&
    err_has 'no ok rows violation: deck=a.nec solver=hallen exec=cpu side=base' &&
    pyr '
r = key(sys.argv[1], "a.nec", "hallen", "cpu")
assert (r["base_runs"], r["base_avg_ms"], r["delta_ms"], r["delta_pct"], r["cand_avg_ms"]) == ("0", "n/a", "n/a", "n/a", "100.000"), r
' "${tmp}/fr.out"
}
check "one side: a key with no ok row on the base fails --max-delta-pct" one_sided_base
one_sided_plain() {
  fr 0 "$(both "$(pt2 a.nec 10:1)" "${GK}")" "${GK}" - &&
    err_has 'warning: no ok rows: deck=a.nec solver=hallen exec=cpu side=candidate' &&
    ! command grep -q 'violation' "${tmp}/fr.err"
}
check "one side: a plain report warns and exits 0" one_sided_plain
one_sided_precedence() {
  fr 2 "[]" "${GK}" --max-delta-pct 1000 &&
    err_has 'no ok rows violation: deck=g.nec solver=hallen exec=cpu side=base' &&
    fr 3 "[]" "${GK}" - &&
    err_has 'warning: no ok rows: deck=g.nec solver=hallen exec=cpu side=base'
}
check "one side: an empty base is a violation (2) under --max-delta-pct, nothing compared (3) without" one_sided_precedence
point_one_sided() {
  fr 2 "$(pt2 a.nec 10:1 12:1)" "$(pt2 a.nec 10:1)" --max-delta-pct 1000 &&
    err_has 'no ok rows at point violation: deck=a.nec solver=hallen exec=cpu freq_mhz=12 side=candidate' &&
    fr 2 "$(pt2 a.nec 10:1)" "$(pt2 a.nec 10:1 12:1)" --max-delta-pct 1000 &&
    err_has 'no ok rows at point violation: deck=a.nec solver=hallen exec=cpu freq_mhz=12 side=base'
}
check "one side: a frequency point on one side only fails, each side" point_one_sided
uneven() {
  fr 2 "$(pt2 a.nec 10:3 12:3)" "$(pt2 a.nec 10:3 12:2)" --max-delta-pct 1000 &&
    err_has 'uneven points violation: deck=a.nec solver=hallen exec=cpu side=candidate min_rows=2 max_rows=3' &&
    ! command grep -q 'at point' "${tmp}/fr.err" &&
    fr 2 "$(pt2 a.nec 10:1 12:2)" "$(pt2 a.nec 10:1 12:1)" --max-delta-pct 1000 &&
    err_has 'uneven points violation: deck=a.nec solver=hallen exec=cpu side=base min_rows=1 max_rows=2'
}
check "one side: a point that lost a run (unequal rows per point) fails, each side" uneven
runs_differ() { # control: each side is even within itself
  fr 0 "$(pt2 a.nec 10:3 12:3)" "$(pt2 a.nec 12:5 10:5)" --max-delta-pct 1000 && [[ ! -s "${tmp}/fr.err" ]]
}
check "one side: --runs 3 against 5 at every point passes (control)" runs_differ
blank_freq() {
  fr 0 "[{'deck':'a.nec','freq_mhz':''}]" "[{'deck':'a.nec','freq_mhz':'7.100000'}]" --max-delta-pct 1000 &&
    [[ ! -s "${tmp}/fr.err" ]]
}
check "one side: no freq_mhz on one side compares the key as one point" blank_freq
other_target_sided() {
  fr 0 "[{'target':'A','deck':'g.nec'},{'target':'B','deck':'b.nec'}]" "[{'target':'A','deck':'g.nec'}]" \
    --target A --max-delta-pct 1000 && [[ ! -s "${tmp}/fr.err" ]]
}
check "one side: a key of a target --target did not select is not counted" other_target_sided

# --- 13. a side with unequal rows per point averages per point (FND-469) ------
# pe: deck, then freq:elapsed:abs_res triples, one ok row each.
pe() {
  local d="$1" out="" f e r
  shift
  for t in "$@"; do
    IFS=: read -r f e r <<<"${t}"
    out+="{'deck':'${d}','freq_mhz':'${f}','elapsed_ms':'${e}','abs_res':'${r}'},"
  done
  printf '[%s]' "${out%,}"
}
# Point 10 kept three runs, point 12 one: the row mean is 20 ms and 2.575e-2,
# the mean of the point means 30 ms and 5.05e-2.
UNEV="$(pe a.nec 10:10:1e-3 10:10:1e-3 10:10:1e-3 12:50:1e-1)"
EVEN="$(pe a.nec 10:10:1e-3 12:50:1e-1)"
uneven_side_avg() { # side whose points are uneven: base or cand
  local b="${EVEN}" c="${EVEN}" col=cand
  if [[ "$1" == base ]]; then b="${UNEV}"; col=base; else c="${UNEV}"; fi
  fr 0 "${b}" "${c}" - &&
    err_has "warning: uneven points: deck=a.nec solver=hallen exec=cpu side=$( [[ "$1" == base ]] && echo base || echo candidate) min_rows=1 max_rows=3" &&
    COL="${col}" pyr '
import os
c = os.environ["COL"]
r = key(sys.argv[1], "a.nec", "hallen", "cpu")
assert (r[c + "_runs"], r[c + "_avg_ms"], r[c + "_abs_res"]) == ("4", "30.000", "5.050000e-02"), r
assert (r["delta_ms"], r["abs_res_ratio"]) == ("+0.000", "1"), r
' "${tmp}/fr.out"
}
check "uneven points: the base averages per point, timing and residual" uneven_side_avg base
check "uneven points: the candidate averages per point, timing and residual" uneven_side_avg cand
# Control: an even side keeps the row mean, byte for byte (it can differ from
# the mean of point means in the last ulp, and the delta gate is strict). With
# timing that difference hangs on summation order, so the control is a
# residual: two rows at each point, one of them n/a at point 12. The row mean
# of the numeric samples is 3.4e-2; the mean of point means would be 5.05e-2.
even_row_mean() {
  local e
  e="$(pe a.nec 10:10:1e-3 10:10:1e-3 12:50:1e-1 12:50:n/a)"
  fr 0 "${e}" "${e}" - && [[ ! -s "${tmp}/fr.err" ]] &&
    pyr '
r = key(sys.argv[1], "a.nec", "hallen", "cpu")
assert (r["base_runs"], r["base_avg_ms"], r["base_abs_res"], r["cand_abs_res"]) == ("4", "30.000", "3.400000e-02", "3.400000e-02"), r
' "${tmp}/fr.out"
}
check "even points: the row mean, unchanged (a residual with an n/a reads 3.4e-2, not 5.05e-2)" even_row_mean

# --- FND-473: trend and summary say when runs failed ---------------------------
# Snapshots in time order: s1 (sha a1), s2 (a2), s3 (a3); one combo throughout.
# hrow sha src ts status elapsed
hrow() { echo "{'git_sha':'$1','source_csv':'$2','timestamp_utc':'$3','status':'$4','elapsed_ms':'$5','deck':'f.nec'}"; }
T1=2026-12-01T00:00:00Z T2=2026-12-02T00:00:00Z T3=2026-12-03T00:00:00Z
# trend_is: history records, then the expected (snapshots, first, latest,
# delta, sha, source, first_failed, latest_failed) of the one combo.
trend_is() {
  fx "${tmp}/tf.csv" history "[$1]" &&
    "${S}/pi-benchmark-history.sh" trend "${tmp}/tf.csv" > "${tmp}/tf.out" 2> "${tmp}/tf.err" &&
    pyc "${tmp}/tf.out" "$2" <<'PY'
import csv, sys
rows = list(csv.reader(open(sys.argv[1], newline="")))
assert rows[0][11:] == ["first_failed", "latest_failed", "elapsed_form"] and len(rows) == 2, rows
r = rows[1]
got = [r[4], r[5], r[6], r[7], r[9], r[10], r[11], r[12]]
assert len(r) == 14 and got == sys.argv[2].split(","), (got, r)
PY
}
trend_latest_failed() {
  trend_is "$(hrow a1 r1.csv $T1 ok 10),$(hrow a2 r2.csv $T2 ok 20),$(hrow a3 r3.csv $T3 fail 5),$(hrow a3 r3.csv $T3 fail 7)" \
    "3,10.000,n/a,n/a,a3,r3.csv,0,2"
}
check "trend: a latest snapshot whose runs all failed is the latest, avg n/a, failed counted" trend_latest_failed
trend_first_failed() {
  trend_is "$(hrow a1 r1.csv $T1 fail 5),$(hrow a2 r2.csv $T2 ok 10),$(hrow a3 r3.csv $T3 ok 20)" \
    "3,10.000,20.000,+100.00%,a3,r3.csv,0,0"
}
check "trend: first is the earliest snapshot with an ok run, so a failed first keeps the delta" trend_first_failed
trend_mixed() {
  trend_is "$(hrow a1 r1.csv $T1 ok 10),$(hrow a1 r1.csv $T1 fail 99999),$(hrow a2 r2.csv $T2 ok 30),$(hrow a2 r2.csv $T2 fail 99999),$(hrow a2 r2.csv $T2 fail 99999)" \
    "2,10.000,30.000,+200.00%,a2,r2.csv,1,2"
}
check "trend: a mixed snapshot averages its ok runs and counts the failed, first and latest" trend_mixed
trend_all_failed() {
  trend_is "$(hrow a1 r1.csv $T1 fail 5),$(hrow a2 r2.csv $T2 fail 6)" \
    "2,n/a,n/a,n/a,a2,r2.csv,n/a,1" && [[ ! -s "${tmp}/tf.err" ]]
}
check "trend: a combo with no ok run anywhere prints n/a, no awk error" trend_all_failed

summary_failed() {
  fx "${tmp}/sf.csv" remote "[
   {'deck':'a.nec','solver':'sinusoidal','status':'fail','elapsed_ms':'5','diag_mode':''},
   {'deck':'a.nec','solver':'sinusoidal','status':'fail','elapsed_ms':'7','diag_mode':''},
   {'deck':'b.nec','solver':'sinusoidal','status':'ok','elapsed_ms':'40','diag_mode':'sinusoidal'},
   {'deck':'b.nec','solver':'sinusoidal','status':'fail','elapsed_ms':'99999','diag_mode':''}]" &&
    "${S}/pi-benchmark-summary.sh" "${tmp}/sf.csv" > "${tmp}/sf.out" &&
    pyc "${tmp}/sf.out" <<'PY'
import sys
sec = open(sys.argv[1]).read().split("--- ")
body = lambda i: sec[i].split("\n", 1)[1].strip()
s1 = sorted(l.split() for l in body(1).splitlines())
assert s1 == [["a.nec", "sinusoidal", "cpu", "n/a", "runs=0", "failed=2"],
              ["b.nec", "sinusoidal", "cpu", "40.0000", "runs=1", "failed=1"]], s1
assert body(3) == "None found.", body(3)   # failed rows are not fallbacks
PY
}
check "summary: a key whose runs all failed is listed n/a, failed runs counted, none a fallback" summary_failed

# --- FND-454: one history holds one form, and says which ---------------------
# fresh_hist name: a history of one local (point) append, or one remote (run).
fresh_hist() { # name, input csv
  rm -rf "${tmp}/f454/$1"
  "${S}/pi-benchmark-history.sh" append "$2" "${tmp}/f454/$1/history.csv" > /dev/null
}
other_form_refused() { # first-input, second-input, first-form-words, second-form-words
  fresh_hist of "$1" || return 1
  local before rc=0
  before="$(md5sum < "${tmp}/f454/of/history.csv")"
  "${S}/pi-benchmark-history.sh" append "$2" "${tmp}/f454/of/history.csv" > /dev/null 2> "${tmp}/of.err" || rc=$?
  [[ "${rc}" -eq 1 && "$(md5sum < "${tmp}/f454/of/history.csv")" == "${before}" ]] &&
    command grep -qF "holds $3" "${tmp}/of.err" && command grep -qF "holds $4" "${tmp}/of.err" &&
    command grep -qF "(FND-454)" "${tmp}/of.err"
}
check "history: a remote file is refused into a local history, exit 1, history byte-identical (FND-454)" \
  other_form_refused "${tmp}/legacy.csv" "${src_dir}/run1.csv" "per-point timings (local form)" "per-run timings (remote form)"
check "history: a local file is refused into a remote history, exit 1, history byte-identical (FND-454)" \
  other_form_refused "${src_dir}/run1.csv" "${tmp}/legacy.csv" "per-run timings (remote form)" "per-point timings (local form)"
same_form_appends() {
  fresh_hist sf "${tmp}/legacy.csv" &&
    "${S}/pi-benchmark-history.sh" append "${tmp}/legacy.csv" "${tmp}/f454/sf/history.csv" > /dev/null &&
    [[ "$(wc -l < "${tmp}/f454/sf/history.csv")" -eq 5 ]]
}
check "history: a second local file appends to a local history (control)" same_form_appends

fx "${tmp}/hold.csv" history_old "[{'deck':'o.nec'},{'deck':'o.nec','elapsed_ms':'200'}]"
old_append_refused() {
  local before rc=0
  before="$(md5sum < "${tmp}/hold.csv")"
  "${S}/pi-benchmark-history.sh" append "${src_dir}/run1.csv" "${tmp}/hold.csv" > /dev/null 2> "${tmp}/oa.err" || rc=$?
  [[ "${rc}" -eq 1 && "$(md5sum < "${tmp}/hold.csv")" == "${before}" ]] &&
    command grep -qF "was written before FND-454" "${tmp}/oa.err" &&
    command grep -qF "add an elapsed_form column with point or run on every row" "${tmp}/oa.err"
}
check "history: append to a history without elapsed_form is refused, with the upgrade, exit 1" old_append_refused
old_trend_refused() {
  local rc=0
  "${S}/pi-benchmark-history.sh" trend "${tmp}/hold.csv" > "${tmp}/ot.out" 2> "${tmp}/ot.err" || rc=$?
  [[ "${rc}" -eq 1 && ! -s "${tmp}/ot.out" ]] &&
    command grep -qF "add an elapsed_form column with point or run on every row" "${tmp}/ot.err"
}
check "history: trend of a history without elapsed_form is refused, with the upgrade, exit 1" old_trend_refused

# A history whose rows carry both forms: two histories concatenated by hand.
fx "${tmp}/hmix.csv" history "[{'deck':'x.nec','elapsed_form':'point'},{'deck':'x.nec','elapsed_form':'run','elapsed_ms':'900'}]"
fx "${tmp}/hbad.csv" history "[{'deck':'x.nec','elapsed_form':'wall'}]"
trend_mix_refused() { # history, stderr text
  local rc=0
  "${S}/pi-benchmark-history.sh" trend "$1" > "${tmp}/tm.out" 2> "${tmp}/tm.err" || rc=$?
  [[ "${rc}" -eq 1 && ! -s "${tmp}/tm.out" ]] && command grep -qF "$2" "${tmp}/tm.err"
}
check "history: trend of a history holding both forms is refused, exit 1" \
  trend_mix_refused "${tmp}/hmix.csv" "holds per-point and per-run timings"
check "history: trend of an elapsed_form other than point or run is refused, exit 1" \
  trend_mix_refused "${tmp}/hbad.csv" 'elapsed_form "wall"'
trend_point_form() {
  fx "${tmp}/hpt.csv" history "[{'deck':'p.nec','elapsed_form':'point'}]" &&
    "${S}/pi-benchmark-history.sh" trend "${tmp}/hpt.csv" > "${tmp}/hpt.out" &&
    pyc "${tmp}/hpt.out" <<'PY'
import csv, sys
rows = list(csv.reader(open(sys.argv[1], newline="")))
assert rows[0][13] == "elapsed_form" and rows[1][13] == "point", rows
PY
}
check "history: trend names the history's form, point (control for run in section 4)" trend_point_form

# Every reader goes through project, which refuses a mixed history.
reader_refused() { # label, command...
  local rc=0
  "${@:2}" > "${tmp}/rr.out" 2> "${tmp}/rr.err" || rc=$?
  [[ "${rc}" -eq 1 && ! -s "${tmp}/rr.out" ]] && command grep -qF "keep one form per history (FND-454)" "${tmp}/rr.err"
}
check "history: project refuses a history holding both forms" reader_refused p python3 -I "${io}" project "${tmp}/hmix.csv"
check "history: form refuses a history holding both forms" reader_refused f python3 -I "${io}" form "${tmp}/hmix.csv"
check "history: summary refuses a history holding both forms" reader_refused s "${S}/pi-benchmark-summary.sh" "${tmp}/hmix.csv"
check "history: compare's G5 form refuses a history holding both forms" \
  reader_refused g "${S}/pi-benchmark-compare.sh" --gpu-vs-cpu-max-pct 25 "${tmp}/hmix.csv"
check "history: compare refuses a mixed history against itself, plain" \
  reader_refused c "${S}/pi-benchmark-compare.sh" "${tmp}/hmix.csv" "${tmp}/hmix.csv"
check "history: compare refuses a mixed history against itself, --max-delta-pct" \
  reader_refused m "${S}/pi-benchmark-compare.sh" --max-delta-pct 10 "${tmp}/hmix.csv" "${tmp}/hmix.csv"

# A history without elapsed_form equals no form, itself included.
old_cmp_refused() {
  local rc=0
  "${S}/pi-benchmark-compare.sh" --max-delta-pct 10 "${tmp}/hold.csv" "${tmp}/hold.csv" > "${tmp}/oc.out" 2> "${tmp}/oc.err" || rc=$?
  [[ "${rc}" -eq 1 && ! -s "${tmp}/oc.out" ]] && command grep -qF "cannot compare it (FND-454)" "${tmp}/oc.err"
}
check "compare: --max-delta-pct between two histories without elapsed_form is refused, exit 1" old_cmp_refused
check "compare: --max-delta-pct with an old history on the candidate side only is refused" \
  mixed_refused "${tmp}/mrem.csv" "${tmp}/hold.csv"
old_cmp_warned() {
  "${S}/pi-benchmark-compare.sh" "${tmp}/hold.csv" "${tmp}/hold.csv" > "${tmp}/ow.out" 2> "${tmp}/ow.err" &&
    command grep -q '^warning: a history without an elapsed_form column' "${tmp}/ow.err" &&
    pyr 'key(sys.argv[1], "o.nec", "hallen", "cpu")' "${tmp}/ow.out"
}
check "compare: two histories without elapsed_form report, with a warning" old_cmp_warned
point_hist_vs_remote() {
  local rc=0
  fx "${tmp}/hpt2.csv" history "[{'deck':'m.nec','elapsed_form':'point'}]" &&
    { "${S}/pi-benchmark-compare.sh" --max-delta-pct 10 "${tmp}/hpt2.csv" "${tmp}/mrem.csv" > "${tmp}/pr.out" 2> "${tmp}/pr.err" || rc=$?; } &&
    [[ "${rc}" -eq 1 && ! -s "${tmp}/pr.out" ]] &&
    command grep -q '^error: base is local-form, candidate remote-form' "${tmp}/pr.err"
}
check "compare: --max-delta-pct between a point history and a remote file is refused, base named local-form" point_hist_vs_remote
point_hist_vs_local() {
  "${S}/pi-benchmark-compare.sh" --max-delta-pct 10 "${tmp}/hpt2.csv" "${tmp}/mloc.csv" > /dev/null 2> "${tmp}/pl.err" &&
    [[ ! -s "${tmp}/pl.err" ]]
}
check "compare: a point history against a local file compares, quiet (control)" point_hist_vs_local

# --- FND-477: append takes the bench_csv:-prefixed file its help names --------
prefixed_appends() {
  write_csv "${tmp}/plain477.csv" "[${LEG},
   ['1700000000000','local','p.nec','hallen','1','ok','12','hallen','','cpu','14.2','1e-3','3e-3','0.5','5e-5']]" &&
    sed 's/^/bench_csv:/' "${tmp}/plain477.csv" > "${tmp}/pref477.csv" &&
    command grep -q '^bench_csv:timestamp_unix_ms,' "${tmp}/pref477.csv" &&
    rm -rf "${tmp}/f477" &&
    "${S}/pi-benchmark-history.sh" append "${tmp}/pref477.csv" "${tmp}/f477/a.csv" > /dev/null &&
    "${S}/pi-benchmark-history.sh" append "${tmp}/plain477.csv" "${tmp}/f477/b.csv" > /dev/null &&
    pyc "${tmp}/f477/a.csv" "${tmp}/f477/b.csv" <<'PY'
import csv, sys
a = list(csv.reader(open(sys.argv[1], newline="")))
b = list(csv.reader(open(sys.argv[2], newline="")))
assert len(a) == 2 and len(b) == 2, (a, b)
# The same row but for ingested_at_utc and source_csv.
assert a[0] == b[0] and a[1][3:] == b[1][3:] and a[1][18] == "point", (a, b)
assert a[1][3] == "2023-11-14T22:13:20Z", a
PY
}
check "history: append takes a bench_csv:-prefixed local file as the plain one (FND-477)" prefixed_appends

# --- FND-462: the remote form takes single-frequency decks only ---------------
real_sweep() { # decks, runs
  real_rc=0
  rm -f "${real}/home/fnec.log" "${real}/home/decks.log"
  (
    unset FNEC_BENCH_HISTORY FNEC_BENCH_TARGET
    cd "${tmp}"
    PATH="${real}/bin:${PATH}" REAL_HOME="${real}/home" REAL_TMP="${real}/rtmp" REAL_BIN="${real}/bin" \
      FNEC_LOCAL_DIR="${tmp}/ws" FNEC_BENCH_OUT="${tmp}/out/sw.csv" FNEC_BOOTSTRAP_RUST=0 \
      FNEC_BENCH_DECKS="$1" FNEC_BENCH_SOLVERS="hallen" FNEC_BENCH_EXECS="cpu gpu" \
      FNEC_BENCH_RUNS="$2" "${S}/pi-remote-benchmark.sh" h rr < /dev/null > "${tmp}/real.out" 2>&1
  ) || real_rc=$?
}
sweep_refused() {
  real_sweep "sweep.nec a.nec" 3 &&
    [[ "${real_rc}" -eq 2 ]] &&
    # One fnec run of the sweep per exec: its repeats are skipped.
    [[ "$(command grep -c '^sweep.nec$' "${real}/home/decks.log")" -eq 2 ]] &&
    [[ "$(command grep -c '^a.nec$' "${real}/home/decks.log")" -eq 6 ]] &&
    [[ "$(command grep -c 'error: sweep.nec solved 2 frequency points .*(FND-462)' "${tmp}/real.out")" -eq 2 ]] &&
    command grep -qF 'error: sweep.nec solved 2 frequency points (solver=hallen exec=gpu)' "${tmp}/real.out" &&
    pyc "${tmp}/out/sw.csv" <<'PY'
import csv, sys
rows = list(csv.DictReader(open(sys.argv[1], newline="")))
sw = [r for r in rows if r["deck"] == "sweep.nec"]
ok = [r for r in rows if r["deck"] == "a.nec"]
assert [r["exec_mode"] for r in sw] == ["cpu", "gpu"], sw
for r in sw:
    assert r["status"] == "fail", r
    assert all(r[c] == "" for c in ("diag_mode", "pulse_rhs", "freq_mhz", "abs_res", "rel_res", "diag_spread", "sin_rel_res")), r
assert len(ok) == 6 and all(r["status"] == "ok" and r["diag_mode"] == "m-hallen" for r in ok), ok
PY
}
check "remote: a sweep deck fails once per exec, fields blank, repeats skipped, said, exit 2 (FND-462)" sweep_refused
sweep_fail_blank() {
  real_sweep "sweepfail.nec" 1 &&
    [[ "${real_rc}" -eq 2 ]] &&
    command grep -qF 'error: sweepfail.nec solved 2 frequency points' "${tmp}/real.out" &&
    pyc "${tmp}/out/sw.csv" <<'PY'
import csv, sys
rows = list(csv.DictReader(open(sys.argv[1], newline="")))
assert len(rows) == 2, rows
for r in rows:
    assert r["status"] == "fail" and r["diag_mode"] == "" and r["freq_mhz"] == "", r
PY
}
check "remote: a sweep whose fnec fails still has its per-point fields blank (FND-462)" sweep_fail_blank

# --- G5 point sets (FND-476, FND-479) -------------------------------------------
# ps: expected exit, then exec:freq:count triples on one deck (local form, with
# run_exec cpu: no row of a hybrid run, FND-478; PS_FORM=local writes the form
# from before run_exec); leaves ps.out / ps.err. A freq of "-" is a blank
# freq_mhz.
ps() {
  local want="$1" out="" e f n i rc=0
  shift
  for x in "$@"; do
    e="${x%%:*}"; x="${x#*:}"; f="${x%%:*}"; n="${x##*:}"
    [[ "${f}" == "-" ]] && f=""
    for ((i = 0; i < n; i++)); do out+="{'deck':'s.nec','exec':'${e}','freq_mhz':'${f}'},"; done
  done
  fx "${tmp}/ps.csv" "${PS_FORM:-local16}" "[${out%,}]" &&
    { "${S}/pi-benchmark-compare.sh" --gpu-vs-cpu-max-pct 1000 "${tmp}/ps.csv" > "${tmp}/ps.out" 2> "${tmp}/ps.err" || rc=$?; }
  [[ "${rc}" -eq "${want}" ]] && [[ "$(wc -l < "${tmp}/ps.out")" -eq 2 ]]
}
ps_err() { command grep -qxF "$1" "${tmp}/ps.err"; }
ps_note() { command grep -qF "Put separate --exec gpu and --exec cpu runs of the same decks in one file (FND-476)." "${tmp}/ps.err"; }
ps_fallback() { # fixture A: one gpu point, the rest fell back
  ps 2 gpu:10:1 'gpu(cpu-fallback):11:1' 'gpu(cpu-fallback):12:1' cpu:10:1 cpu:11:1 cpu:12:1 &&
    ps_err 'point-set violation: deck=s.nec solver=hallen gpu_points=1 cpu_points=3 only_gpu=none only_cpu=11;12' &&
    ps_note && ! command grep -q "uneven points violation" "${tmp}/ps.err"
}
check "G5: an --exec gpu file whose other points fell back is a point-set violation, exit 2, row printed (FND-476)" ps_fallback
ps_disjoint() {
  ps 2 gpu:10:1 gpu:9:1 cpu:3:1 cpu:4:1 &&
    ps_err 'point-set violation: deck=s.nec solver=hallen gpu_points=2 cpu_points=2 only_gpu=9;10 only_cpu=3;4' && ps_note
}
check "G5: disjoint gpu and cpu points fail, the lists sorted numerically (FND-476)" ps_disjoint
ps_subset() {
  ps 2 gpu:1:1 gpu:2:1 gpu:3:1 cpu:1:1 cpu:2:1 &&
    ps_err 'point-set violation: deck=s.nec solver=hallen gpu_points=3 cpu_points=2 only_gpu=3 only_cpu=none'
}
check "G5: a gpu point set that holds the cpu one is still a violation (FND-476)" ps_subset
ps_capped() {
  ps 2 gpu:1:1 gpu:2:1 gpu:3:1 gpu:4:1 gpu:5:1 gpu:6:1 gpu:7:1 cpu:8:1 &&
    ps_err 'point-set violation: deck=s.nec solver=hallen gpu_points=7 cpu_points=1 only_gpu=1;2;3;4;5;+2 more only_cpu=8'
}
check "G5: a point list shows five points and counts the rest (FND-476)" ps_capped
ps_uneven() { # fixture C: appended hybrid runs, equal sets, unequal repeats
  ps 2 gpu:1:2 gpu:2:1 cpu:1:1 cpu:2:2 &&
    ps_err 'uneven points violation: deck=s.nec solver=hallen exec=gpu min_rows=1 max_rows=2' &&
    ps_err 'uneven points violation: deck=s.nec solver=hallen exec=cpu min_rows=1 max_rows=2' &&
    ps_note && ! command grep -q "point-set violation" "${tmp}/ps.err"
}
check "G5: equal point sets repeated unevenly fail on each uneven side, never averaged (FND-476)" ps_uneven
ps_uneven_one_side() {
  ps 2 gpu:1:1 gpu:2:1 cpu:1:2 cpu:2:1 &&
    ps_err 'uneven points violation: deck=s.nec solver=hallen exec=cpu min_rows=1 max_rows=2' &&
    ! command grep -q "exec=gpu" "${tmp}/ps.err"
}
check "G5: an uneven baseline alone fails (FND-476)" ps_uneven_one_side
ps_complementary() { # fixture B: the residual FND-478 closes for new files
  PS_FORM=local ps 0 gpu:1:1 cpu:2:1 gpu:2:1 cpu:1:1 &&
    [[ "$(cat "${tmp}/ps.err")" == "note: ${tmp}/ps.csv has no run_exec column (written before FND-478): a hybrid run in it cannot be told from separate --exec gpu and --exec cpu runs" ]]
}
check "G5: two complementary hybrid runs in a file from before run_exec pass every rule, with only the note that says so (FND-478)" ps_complementary
ps_cpu_single() {
  ps 0 gpu:1:1 cpu-single:1:1 cpu:2:1 cpu:3:1 cpu:3:1 && [[ ! -s "${tmp}/ps.err" ]]
}
check "G5: points are judged against cpu-single where it is the baseline, not cpu (FND-476)" ps_cpu_single
ps_cpu_single_differs() {
  ps 2 gpu:1:1 cpu-single:2:1 cpu:1:1 &&
    ps_err 'point-set violation: deck=s.nec solver=hallen gpu_points=1 cpu-single_points=1 only_gpu=1 only_cpu-single=2'
}
check "G5: a cpu-single baseline on other points fails, though cpu matches (FND-476)" ps_cpu_single_differs
ps_no_freq() {
  ps 0 gpu:-:1 cpu:1:1 cpu:2:1 && [[ ! -s "${tmp}/ps.err" ]]
}
check "G5: a side with no freq_mhz skips the set check (FND-464, FND-468)" ps_no_freq
ps_no_freq_uneven() {
  ps 2 gpu:-:1 cpu:1:1 cpu:2:2 &&
    ps_err 'uneven points violation: deck=s.nec solver=hallen exec=cpu min_rows=1 max_rows=2'
}
check "G5: evenness still holds where the set check is skipped (FND-476)" ps_no_freq_uneven
ps_equal() {
  ps 0 gpu:1:2 gpu:2:2 cpu:1:3 cpu:2:3 && [[ ! -s "${tmp}/ps.err" ]]
}
check "G5: equal point sets, each side even, pass (control; run counts may differ)" ps_equal
g5_old_history() {
  local rc=0
  fx "${tmp}/g5old.csv" history_old "[{'deck':'o.nec','exec':'gpu'},{'deck':'o.nec','exec':'cpu'}]" &&
    { "${S}/pi-benchmark-compare.sh" --gpu-vs-cpu-max-pct 1000 "${tmp}/g5old.csv" > "${tmp}/g5old.out" 2> "${tmp}/g5old.err" || rc=$?; }
  [[ "${rc}" -eq 1 && ! -s "${tmp}/g5old.out" ]] &&
    command grep -qF "so the G5 gate cannot read it (FND-479)" "${tmp}/g5old.err"
}
check "G5: a history without elapsed_form is refused, exit 1 (FND-479)" g5_old_history
g5_new_history() {
  fx "${tmp}/g5new.csv" history "[{'deck':'o.nec','exec':'gpu'},{'deck':'o.nec','exec':'cpu'}]" &&
    "${S}/pi-benchmark-compare.sh" --gpu-vs-cpu-max-pct 1000 "${tmp}/g5new.csv" > /dev/null 2> "${tmp}/g5new.err" &&
    [[ ! -s "${tmp}/g5new.err" ]]
}
check "G5: a history with elapsed_form is read (control)" g5_new_history

# --- FND-478: a local row says the run's schedule (run_exec) ------------------
# h: a local16 record of deck h.nec; device, run_exec, freq, elapsed.
h() { echo "{'deck':'h.nec','exec':'$1','run_exec':'$2','freq_mhz':'$3','elapsed_ms':'${4:-100}'}"; }
hy_project() {
  fx "${tmp}/hy.csv" local16 "[$(h gpu hybrid 1),$(h cpu hybrid 2),$(h cpu cpu 3),$(h gpu gpu 4)]" &&
    python3 -I "${io}" project "${tmp}/hy.csv" > "${tmp}/hy.tsv" 2> "${tmp}/hy.err" &&
    [[ "$(cut -f8 "${tmp}/hy.tsv" | tr '\n' ' ')" == "exec hybrid hybrid cpu gpu " ]] &&
    [[ ! -s "${tmp}/hy.err" ]]
}
check "project: a row whose run_exec is hybrid keys as hybrid, others keep their device (FND-478)" hy_project
hy_retired() {
  fx "${tmp}/hr.csv" local16 "[$(h gpu hybrid 1),$(h 'gpu(cpu-fallback)' hybrid 2),$(h 'gpu(cpu-fallback)' hybrid 3)]" &&
    python3 -I "${io}" project "${tmp}/hr.csv" > "${tmp}/hr.tsv" 2> "${tmp}/hr.err" &&
    [[ "$(cut -f8 "${tmp}/hr.tsv" | tr '\n' ' ')" == "exec hybrid hybrid hybrid " ]] &&
    [[ "$(command grep -c "lane retired" "${tmp}/hr.err")" -eq 1 ]] &&
    command grep -qF 'deck "h.nec" solver "hallen": the hybrid run' "${tmp}/hr.err"
}
check "project: a hybrid lane that fell back is warned once per key, still keyed hybrid (FND-478)" hy_retired
hy_no_retired_without_hybrid() {
  fx "${tmp}/hn.csv" local16 "[$(h 'gpu(cpu-fallback)' gpu 1)]" &&
    python3 -I "${io}" project "${tmp}/hn.csv" > /dev/null 2> "${tmp}/hn.err" && [[ ! -s "${tmp}/hn.err" ]]
}
check "project: a gpu run's fallback point is not a retired lane (control)" hy_no_retired_without_hybrid
hy_two_file() {
  fx "${tmp}/hb.csv" local16 "[$(h gpu hybrid 1),$(h cpu hybrid 2)]" &&
    fx "${tmp}/hc.csv" local16 "[$(h cpu hybrid 1),$(h gpu hybrid 2)]" &&
    "${S}/pi-benchmark-compare.sh" --max-delta-pct 1000 "${tmp}/hb.csv" "${tmp}/hc.csv" > "${tmp}/h2.out" 2> "${tmp}/h2.err" &&
    pyr 'r = rows(sys.argv[1]); assert len(r) == 1 and r[0]["exec"] == "hybrid" and r[0]["base_runs"] == "2", r' "${tmp}/h2.out" &&
    ! command grep -q "violation" "${tmp}/h2.err"
}
check "compare: two hybrid runs whose lanes took other points gate on one hybrid key, exit 0 (FND-478)" hy_two_file
hy_upgrade() {
  local rc=0
  fx "${tmp}/hu-old.csv" local "[{'deck':'h.nec','exec':'gpu','freq_mhz':'1'},{'deck':'h.nec','exec':'cpu','freq_mhz':'2'}]" &&
    fx "${tmp}/hu-new.csv" local16 "[$(h gpu hybrid 1),$(h cpu hybrid 2)]" &&
    { "${S}/pi-benchmark-compare.sh" --max-delta-pct 1000 "${tmp}/hu-old.csv" "${tmp}/hu-new.csv" > /dev/null 2> "${tmp}/hu.err" || rc=$?; }
  [[ "${rc}" -eq 2 ]] &&
    command grep -qF "no ok rows violation: deck=h.nec solver=hallen exec=gpu" "${tmp}/hu.err" &&
    command grep -qF "no ok rows violation: deck=h.nec solver=hallen exec=hybrid" "${tmp}/hu.err"
}
check "compare: a hybrid baseline from before run_exec against a new one shares no key, exit 2 (FND-478)" hy_upgrade
hy_g5() { # expected exit, records; leaves hg.err
  local want="$1" rc=0
  fx "${tmp}/hg.csv" "${3:-local16}" "[$2]" &&
    { "${S}/pi-benchmark-compare.sh" --gpu-vs-cpu-max-pct 1000 "${tmp}/hg.csv" > /dev/null 2> "${tmp}/hg.err" || rc=$?; }
  [[ "${rc}" -eq "${want}" ]]
}
hy_g5_only() {
  hy_g5 3 "$(h gpu hybrid 1),$(h cpu hybrid 2)" &&
    command grep -qF "note: deck=h.nec solver=hallen: its hybrid rows are not a GPU or a CPU side (a hybrid run solves on both at once), and it lacks both sides" "${tmp}/hg.err" &&
    command grep -qF "(FND-478)" "${tmp}/hg.err"
}
check "G5: a file of hybrid rows only compares nothing, exit 3, and says why (FND-478)" hy_g5_only
hy_g5_lacks_cpu() {
  hy_g5 3 "$(h gpu hybrid 1),$(h gpu gpu 1)" &&
    command grep -qF "and it lacks a CPU side" "${tmp}/hg.err"
}
check "G5: hybrid rows beside a gpu side alone name the missing CPU side (FND-478)" hy_g5_lacks_cpu
hy_g5_both_sides() {
  hy_g5 0 "$(h gpu hybrid 1),$(h gpu gpu 1),$(h cpu cpu 1)" &&
    ! command grep -q "FND-478" "${tmp}/hg.err"
}
check "G5: hybrid rows beside both sides are not noted, gpu vs cpu compared (control)" hy_g5_both_sides
hy_g5_remote() {
  hy_g5 0 "{'deck':'h.nec','exec':'cpu-single'},{'deck':'h.nec','exec':'cpu'},{'deck':'h.nec','exec':'hybrid'},{'deck':'h.nec','exec':'gpu'}" remote &&
    [[ ! -s "${tmp}/hg.err" ]]
}
check "G5: a remote file of every scenario says nothing about its hybrid rows (control)" hy_g5_remote
hy_g5_old_local() {
  hy_g5 0 "{'deck':'h.nec','exec':'gpu'},{'deck':'h.nec','exec':'cpu'}" local &&
    command grep -qF "has no run_exec column (written before FND-478)" "${tmp}/hg.err"
}
check "G5: a local file without run_exec is noted, still compared (FND-478)" hy_g5_old_local
hy_g5_new_local() {
  hy_g5 0 "$(h gpu gpu 1),$(h cpu cpu 1)" && [[ ! -s "${tmp}/hg.err" ]]
}
check "G5: a local file with run_exec is not noted (control)" hy_g5_new_local
hy_history() {
  rm -f "${tmp}/hh.csv"
  fx "${tmp}/hh-in.csv" local16 "[$(h gpu hybrid 1),$(h cpu hybrid 2),$(h 'gpu(cpu-fallback)' hybrid 3),$(h gpu gpu 4)]" &&
    "${S}/pi-benchmark-history.sh" append "${tmp}/hh-in.csv" "${tmp}/hh.csv" > /dev/null 2> "${tmp}/hh.err" &&
    pyc "${tmp}/hh.csv" <<'PY' &&
import csv, sys
r = list(csv.reader(open(sys.argv[1], newline="")))
assert len(r[0]) == 19 and r[0][15] == "exec_mode", r[0]   # no header change
assert [x[15] for x in r[1:]] == ["hybrid", "hybrid", "hybrid", "gpu"], r
PY
    [[ "$(command grep -c "lane retired" "${tmp}/hh.err")" -eq 1 ]]
}
check "history: a local hybrid row goes in under exec_mode hybrid, a retired lane warned, no header change (FND-478)" hy_history
hy_history_old() {
  rm -f "${tmp}/ho.csv"
  fx "${tmp}/ho-in.csv" local "[{'deck':'h.nec','exec':'gpu'}]" &&
    "${S}/pi-benchmark-history.sh" append "${tmp}/ho-in.csv" "${tmp}/ho.csv" > /dev/null &&
    fx "${tmp}/ho-in2.csv" local16 "[$(h gpu hybrid 1)]" &&
    "${S}/pi-benchmark-history.sh" append "${tmp}/ho-in2.csv" "${tmp}/ho.csv" > /dev/null &&
    pyc "${tmp}/ho.csv" <<'PY'
import csv, sys
r = list(csv.reader(open(sys.argv[1], newline="")))
assert [x[15] for x in r[1:]] == ["gpu", "hybrid"], r
PY
}
check "history: a file from before run_exec and one after append into one history (FND-478)" hy_history_old
hy_summary() {
  fx "${tmp}/hs.csv" local16 "[$(h gpu hybrid 1 100),$(h cpu hybrid 2 300)]" &&
    "${S}/pi-benchmark-summary.sh" "${tmp}/hs.csv" > "${tmp}/hs.out" 2>&1 &&
    command grep -qE '^h\.nec +hallen +hybrid +200\.0000 +runs=2 ' "${tmp}/hs.out"
}
check "summary: a hybrid run's rows are summarised under one hybrid key (FND-478)" hy_summary

if [[ "${failures}" -ne 0 ]]; then
  echo "${failures} check(s) failed"
  exit 1
fi
echo "all checks passed"
