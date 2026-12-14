#!/usr/bin/env bash
set -euo pipefail

usage() {
    cat <<'EOF_USAGE'
Usage: scripts/pi-benchmark-compare.sh [options] <base.csv> <candidate.csv>
       scripts/pi-benchmark-compare.sh --gpu-vs-cpu-max-pct <number> <candidate.csv>

Compare two benchmark CSV files produced by scripts/pi-remote-benchmark.sh and
print per deck+solver deltas for timing and residual diagnostics.

In the two-file form, base.csv is compared to candidate.csv.

In the single-file form (--gpu-vs-cpu-max-pct), GPU rows are compared to CPU
rows within candidate.csv for the same (deck, solver) combination. If both
`cpu-single` and legacy `cpu` rows exist, `cpu-single` is used as the CPU
baseline. Fails if any GPU average exceeds the CPU average by more than the
given percentage.
This is the G5 gate (PH5-CHK-005): GPU ≥ 0.8× CPU (limit: 25%).

Columns in output (two-file mode):
    deck, solver, exec, base_runs, cand_runs, base_avg_ms, cand_avg_ms, delta_ms, delta_pct,
    base_mode, cand_mode, base_abs_res, cand_abs_res, abs_res_ratio,
    base_rel_res, cand_rel_res, rel_res_ratio,
    base_diag_spread, cand_diag_spread, diag_spread_ratio,
    base_sin_rel_res, cand_sin_rel_res, sin_rel_res_ratio,
    base_pulse_rhs, cand_pulse_rhs

Columns in output (single-file mode):
    deck, solver, cpu_runs, gpu_runs, cpu_avg_ms, gpu_avg_ms, ratio

Notes:
    - Rows with status != ok are not averaged, but are counted (FND-463):
      in the two-file form a (deck, solver, exec) with a non-ok row on either
      side is named on stderr ("warning: failed runs: ... base_failed=N
      cand_failed=M"), and fails (exit 2, "failed runs violation") under
      --max-delta-pct or --fail-on-mode-drift. In the G5 form a non-ok gpu or
      cpu-single row, or a non-ok cpu row where cpu is the baseline, always
      fails. A failed-runs violation (2) wins over nothing compared (3).
    - G5 also fails (exit 2, FND-476) when the gpu rows and the baseline's of a
      (deck, solver) cover different frequency points ("point-set
      violation", counts and up to five points each side only) or either side
      holds unequal ok-row counts across its points ("uneven points
      violation"); the report row is still printed, and one "note:" names the
      possible causes (an --exec hybrid file, gpu(cpu-fallback) points, other
      FR ranges). A side with no freq_mhz is one point: the set check is
      skipped, evenness holds. Put separate --exec gpu and --exec cpu runs in
      one file. A local row whose run_exec is hybrid (FND-478) keys as
      exec=hybrid in every mode, as a remote hybrid row does: G5 reads no
      hybrid row, and a (deck, solver) with hybrid rows and no gpu or no CPU
      side gets a "note:". A local file with no run_exec column (written before
      FND-478) gets a "note:" in G5: two hybrid runs with complementary lanes
      in it still pass. Two hybrid files compare on one hybrid key, a
      throughput proxy valid while both had the same lanes; a lane that fell
      back (gpu(cpu-fallback) under run_exec hybrid) retired, and is warned.
      A history without elapsed_form is refused, exit 1 (FND-479). A
      local `fnec --bench` file writes a "fail" row for a frequency point that
      did not solve (FND-467), so this counts it; a run that failed before its
      points were solved writes no row, and --max-delta-pct sees that as
      missing rows (below).
    - Under --max-delta-pct, rows on one side only fail (exit 2, FND-464): a
      key with ok rows on one side only ("no ok rows violation ... side=" the
      side without), a frequency point on one side only within a key on both
      ("no ok rows at point violation"; skipped for a key with no freq_mhz on
      one side), and a side whose points hold unequal ok-row counts ("uneven
      points violation", a point that lost a run). Each side is checked
      against itself, so --runs may differ. A plain report warns. A side with
      no ok row reports avg_ms, delta_ms and delta_pct as n/a.
    - avg_ms and the residual means are row means: base_runs and cand_runs
      are row counts. On a side whose points hold unequal ok-row counts they
      are the mean of its per-point means instead (FND-469), so a point that
      lost a run does not shift them. Base and candidate can still be averaged
      over different point sets (a point on one side only, warned above).
    - Ratio columns are candidate/base (two-file) or gpu/cpu (single-file).
    - If a base value is zero, percentage/ratio fields are reported as n/a.
    - Exit 1 on a usage error or a file that is missing or not valid CSV (a
      record whose field count differs from its header's, FND-443); exit 2 on
      a threshold, G5 or mode-drift violation; exit 3 when nothing
      was compared (no GPU row with a CPU row, or no key with an ok row in both
      files): a gate that compared nothing does not pass (FND-351).
    - A residual field the route did not compute is "n/a" (FND-306); only numeric
      samples are averaged, and a key with none reports n/a, never 0.
    - The CSV is read quote-aware (python3 required) and the report is written
      as CSV, so a deck name holding a comma or quote survives (FND-443).
    - Columns are found by name in each file's header (FND-450), so a file from
      `fnec --bench-csv`, from pi-remote-benchmark.sh (12 or 15 columns) or from
      pi-benchmark-history.sh is read alike; a header without deck, solver,
      status or elapsed_ms is refused (exit 1). A missing exec column reads as
      cpu, a missing residual column as n/a.
    - elapsed_ms is fnec's per-point solve time in a local file and the whole
      run's wall clock in a remote one: two files of different forms are
      reported with a warning, and --max-delta-pct between them is refused.
      A history is the form its elapsed_form column names (point: local, run:
      remote); one whose rows carry both is refused (exit 1) in every mode
      (FND-454). A history without that column (written before FND-454) equals
      no form, itself included: warned, and refused under --max-delta-pct.
    - A file whose rows name more than one target is refused (exit 1) unless
      --target selects one (FND-452); a file with no target column is one
      target. Base and candidate naming different targets are compared, with a
      warning that the timings compare two machines. A target is a label (the
      ssh string, or the host's $HOSTNAME, "unknown" where it is not exported),
      not a machine identity: no warning does not prove one machine.
    - base_pulse_rhs / cand_pulse_rhs are the key's pulse_rhs on each side,
      merged as the mode is: "unknown" where an ok row has none (or says
      "unknown", as `fnec --hosts` rows do), "mixed" where its rows disagree.

Options:
  --max-delta-pct <number>      Fail if candidate timing regression exceeds this percentage.
                                Only positive (slower) regressions are checked. Also fails
                                on rows one side lacks (a key, a frequency point, or a
                                run at some points: FND-464) and on non-ok rows (FND-463).
  --fail-on-mode-drift          Fail if candidate diag_mode differs from base diag_mode
                                at any frequency point (freq_mhz; a file without it is
                                one point per key, as is a key without it on one side,
                                FND-468: a sweep whose points hold different modes
                                cannot pass against it), or is unknown at a point on either
                                side (an ok row with no mode), or mixed at one point
                                (its rows disagree), or a point or key is on one side
                                only ("missing", FND-457); a key may hold several modes
                                across its points. Likewise pulse_rhs, per key, which also fails when it is unknown
                                or mixed on either side (FND-453). A file without a
                                diag_mode or pulse_rhs column is refused (exit 1).
                                Not checked in the single-file (G5) form.
  --target <name>               Read only the rows of this target, in both files (and
                                in the single-file form); a file with rows but none
                                for it, or with no target column, is refused (exit 1).
  --gpu-vs-cpu-max-pct <number> Single-file mode: fail if GPU avg exceeds CPU avg by more
                                than this percentage for any (deck, solver) combo.
                                Use 25 for the G5 gate (GPU ≥ 0.8× CPU).
  -h, --help                    Show this help text.
EOF_USAGE
}

if [[ ${1:-} == "-h" || ${1:-} == "--help" ]]; then
    usage
    exit 0
fi

max_delta_pct=""
fail_on_mode_drift=0
gpu_vs_cpu_max_pct=""
# Whether --target was given is its own flag: an empty target is a target.
target_given=0
target=""

while [[ $# -gt 0 ]]; do
    case "$1" in
        --max-delta-pct)
            shift
            if [[ $# -eq 0 ]]; then
                echo "error: --max-delta-pct requires a numeric value" >&2
                exit 1
            fi
            max_delta_pct="$1"
            ;;
        --fail-on-mode-drift)
            fail_on_mode_drift=1
            ;;
        --target)
            shift
            if [[ $# -eq 0 ]]; then
                echo "error: --target requires a name" >&2
                exit 1
            fi
            target_given=1
            target="$1"
            ;;
        --gpu-vs-cpu-max-pct)
            shift
            if [[ $# -eq 0 ]]; then
                echo "error: --gpu-vs-cpu-max-pct requires a numeric value" >&2
                exit 1
            fi
            gpu_vs_cpu_max_pct="$1"
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        --)
            shift
            break
            ;;
        -*)
            echo "error: unknown option: $1" >&2
            usage >&2
            exit 1
            ;;
        *)
            break
            ;;
    esac
    shift
done

if [[ -n "${gpu_vs_cpu_max_pct}" ]]; then
    if [[ $# -ne 1 ]]; then
        echo "error: --gpu-vs-cpu-max-pct requires exactly one CSV file argument" >&2
        usage >&2
        exit 1
    fi
else
    if [[ $# -ne 2 ]]; then
        usage >&2
        exit 1
    fi
fi

if [[ -n "${max_delta_pct}" ]] && ! [[ "${max_delta_pct}" =~ ^[0-9]+([.][0-9]+)?$ ]]; then
    echo "error: --max-delta-pct must be a non-negative number" >&2
    exit 1
fi
if [[ -n "${gpu_vs_cpu_max_pct}" ]] && ! [[ "${gpu_vs_cpu_max_pct}" =~ ^[0-9]+([.][0-9]+)?$ ]]; then
    echo "error: --gpu-vs-cpu-max-pct must be a non-negative number" >&2
    exit 1
fi

# FND-443: the CSV is read quote-aware, through one converter, into TSV for
# awk; the report is written back as CSV through it. A refusal exits 1 before
# any report row, never 2 or 3, which are this gate's verdicts.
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
# FND-450: the columns are found by name in each file's own header and projected
# onto one canonical layout, so a local (`fnec --bench-csv`), remote or history
# file is read alike: deck solver status elapsed_ms diag_mode abs_res rel_res
# exec diag_spread sin_rel_res target pulse_rhs ($1..$12 below).
target_args=()
[[ "${target_given}" == "1" ]] && target_args=(--target "${target}")
project() {
    python3 -I "${csv_io}" project "$1" ${3:+"$3"} ${target_args[@]+"${target_args[@]}"} > "$2" || {
        echo "error: cannot read benchmark CSV $1" >&2
        exit 1
    }
}
form_of() {
    python3 -I "${csv_io}" form "$1" || {
        echo "error: cannot read benchmark CSV $1" >&2
        exit 1
    }
}
from_tsv() {
    python3 -I "${csv_io}" from-tsv --fields "$1" || {
        echo "error: cannot write the report as CSV" >&2
        exit 1
    }
}

if [[ -n "${gpu_vs_cpu_max_pct}" ]]; then
    # --- Single-file mode: GPU-vs-CPU comparison (gate G5) ---
    cand_csv="$1"
    if [[ ! -f "${cand_csv}" ]]; then
        echo "error: file not found: ${cand_csv}" >&2
        exit 1
    fi

    project "${cand_csv}" "${work_dir}/cand.tsv"
    # G5 is always a gate, so a history that does not record what its rows
    # timed is refused, as --max-delta-pct refuses it in the two-file form
    # (FND-479). A history holding both forms is refused by project.
    if [[ "$(form_of "${cand_csv}")" == "history" ]]; then
        echo "error: a history without an elapsed_form column does not record whether elapsed_ms timed a point or a run, so the G5 gate cannot read it (FND-479)" >&2
        exit 1
    fi
    # A local file from before FND-478 does not say which rows a hybrid run
    # wrote: its gpu and cpu rows may be one hybrid run's two lanes, which
    # FND-476's point checks catch only when the lanes took different points.
    if [[ "$(form_of "${cand_csv}")" == "local" ]]; then
        cols="$(python3 -I "${csv_io}" header "${cand_csv}")" || {
            echo "error: cannot read benchmark CSV ${cand_csv}" >&2
            exit 1
        }
        if ! printf '%s\n' "${cols}" | grep -qx 'run_exec'; then
            echo "note: ${cand_csv} has no run_exec column (written before FND-478): a hybrid run in it cannot be told from separate --exec gpu and --exec cpu runs" >&2
        fi
    fi
    rc=0
    awk -F'\t' -v max_pct="${gpu_vs_cpu_max_pct}" '
    # Points of one side, sorted and joined with ";", at most five shown
    # (FND-476). Values from split() that look numeric compare as numbers.
    function shown(arr, n,    i, j, v, s) {
        for (i = 2; i <= n; i++) {
            v = arr[i]
            for (j = i - 1; j >= 1 && later(arr[j], v); j--) arr[j + 1] = arr[j]
            arr[j + 1] = v
        }
        s = ""
        for (i = 1; i <= n && i <= 5; i++) s = s (i > 1 ? ";" : "") (arr[i] == "" ? "(blank)" : arr[i])
        if (n > 5) s = s ";+" (n - 5) " more"
        return (n == 0) ? "none" : s
    }
    function later(a, b) { return a > b }
    FNR == 1 { next }
    # A non-ok row is counted before it is skipped (FND-463): G5 on the
    # survivors of a failed run is not the gate asked for.
    {
        ex = $8
        k = $1 "\t" $2
        # A hybrid run solves on both devices at once (FND-478): its rows are
        # neither side of G5 and are not read, but a key that has them and
        # lacks a side is told why it compared nothing.
        if (ex == "hybrid") hy[k] = 1
        if (ex == "gpu") g_any[k] = 1
        else if (ex == "cpu-single") cs_any[k] = 1
        if ($3 != "ok") {
            if (ex == "gpu") g_f[k]++
            else if (ex == "cpu-single") cs_f[k]++
            else if (ex == "cpu") cl_f[k]++
            next
        }
        if (ex == "cpu-single") { cpu_single_c[k]++; cpu_single_t[k] += $4 }
        else if (ex == "cpu") { cpu_legacy_c[k]++; cpu_legacy_t[k] += $4 }
        else if (ex == "gpu") { gpu_c[k]++; gpu_t[k] += $4 }
        else next
        # The ok rows of each side per frequency point (FND-476). A blank
        # freq_mhz is its own point, as in the two-file form (FND-468).
        pc[ex SUBSEP k SUBSEP $13]++
        if ($13 != "") fq[ex SUBSEP k] = 1
    }
    END {
        fail = 0
        # Per side (exec, key): its point count and its least and most ok
        # rows at one point.
        for (pp in pc) {
            split(pp, q, SUBSEP)
            s = q[1] SUBSEP q[2]
            np[s]++
            if (!(s in lo) || pc[pp] < lo[s]) lo[s] = pc[pp]
            if (pc[pp] > hi[s]) hi[s] = pc[pp]
        }
        # A non-ok gpu or cpu-single row always counts; a non-ok cpu row only
        # where cpu is the baseline (no cpu-single row of any status): with
        # every cpu-single row failed the baseline would silently become the
        # multi-thread cpu scenario. Other execs are not read by G5.
        for (k in g_any) {
            nf = g_f[k] + cs_f[k] + ((k in cs_any) ? 0 : cl_f[k])
            if (nf > 0) {
                split(k, p, "\t")
                printf "failed runs violation: deck=%s solver=%s gpu_failed=%d cpu_single_failed=%d cpu_failed=%d\n", p[1], p[2], g_f[k], cs_f[k], ((k in cs_any) ? 0 : cl_f[k]) > "/dev/stderr"
                fail = 1
            }
        }
        for (k in gpu_c) {
            if (gpu_c[k] == 0) continue
            if (k in cpu_single_c && cpu_single_c[k] > 0) {
                cpu_avg = cpu_single_t[k] / cpu_single_c[k]
                cpu_runs = cpu_single_c[k]
            } else if (k in cpu_legacy_c && cpu_legacy_c[k] > 0) {
                cpu_avg = cpu_legacy_t[k] / cpu_legacy_c[k]
                cpu_runs = cpu_legacy_c[k]
            } else {
                continue
            }
            bx = (k in cpu_single_c && cpu_single_c[k] > 0) ? "cpu-single" : "cpu"
            split(k, p, "\t")
            # G5 compares a gpu average with a CPU one, so both must be taken
            # over the same frequency points, each point the same number of
            # times (FND-476): a gate, never averaged around. A side whose
            # rows carry no freq_mhz is one point, and the set check is
            # skipped for the key (FND-464, FND-468); evenness still holds.
            if (fq["gpu" SUBSEP k] && fq[bx SUBSEP k]) {
                ng = 0; nb = 0
                delete og; delete ob
                for (pp in pc) {
                    split(pp, q, SUBSEP)
                    if (q[2] != k) continue
                    if (q[1] == "gpu" && !((bx SUBSEP k SUBSEP q[3]) in pc)) og[++ng] = q[3]
                    if (q[1] == bx && !(("gpu" SUBSEP k SUBSEP q[3]) in pc)) ob[++nb] = q[3]
                }
                if (ng > 0 || nb > 0) {
                    printf "point-set violation: deck=%s solver=%s gpu_points=%d %s_points=%d only_gpu=%s only_%s=%s\n", p[1], p[2], np["gpu" SUBSEP k], bx, np[bx SUBSEP k], shown(og, ng), bx, shown(ob, nb) > "/dev/stderr"
                    fail = 1
                    hint = 1
                }
            }
            for (si = 1; si <= 2; si++) {
                sx = (si == 1) ? "gpu" : bx
                s = sx SUBSEP k
                if (lo[s] != hi[s]) {
                    printf "uneven points violation: deck=%s solver=%s exec=%s min_rows=%d max_rows=%d\n", p[1], p[2], sx, lo[s], hi[s] > "/dev/stderr"
                    fail = 1
                    hint = 1
                }
            }
            gpu_avg = gpu_t[k] / gpu_c[k]
            if (cpu_avg > 0) compared++
            r = (cpu_avg > 0) ? gpu_avg / cpu_avg : 0
            printf "%s\t%s\t%d\t%d\t%.3f\t%.3f\t%.4f\n", p[1], p[2], cpu_runs, gpu_c[k], cpu_avg, gpu_avg, r
            if (max_pct != "" && cpu_avg > 0) {
                delta_pct = (gpu_avg - cpu_avg) / cpu_avg * 100.0
                if (delta_pct > (max_pct + 0.0)) {
                    printf "G5 violation: deck=%s solver=%s gpu_avg_ms=%.3f cpu_avg_ms=%.3f ratio=%.4f exceeds limit %.0f%%\n", p[1], p[2], gpu_avg, cpu_avg, r, max_pct > "/dev/stderr"
                    fail = 1
                }
            }
        }
        for (k in hy) {
            has_base = (k in cpu_single_c && cpu_single_c[k] > 0) || (k in cpu_legacy_c && cpu_legacy_c[k] > 0)
            if (k in gpu_c && gpu_c[k] > 0 && has_base) continue
            split(k, p, "\t")
            printf "note: deck=%s solver=%s: its hybrid rows are not a GPU or a CPU side (a hybrid run solves on both at once), and it lacks %s; put separate --exec gpu and --exec cpu runs of the deck in one file (FND-478)\n", p[1], p[2], ((k in gpu_c && gpu_c[k] > 0) ? "a CPU side" : (has_base ? "a gpu side" : "both sides")) > "/dev/stderr"
        }
        if (hint) print "note: the gpu and CPU averages above are over different points or unevenly repeated ones. Possible causes: an --exec hybrid file (its GPU lane takes points by a race), gpu(cpu-fallback) points (G5 reads only gpu, cpu-single and cpu rows), or runs over different FR ranges. Put separate --exec gpu and --exec cpu runs of the same decks in one file (FND-476)." > "/dev/stderr"
        if (fail) exit 2
        if (compared == 0) {
            print "error: nothing compared: no (deck, solver) has both an ok GPU row and an ok CPU row with a positive average" > "/dev/stderr"
            exit 3
        }
    }
    ' "${work_dir}/cand.tsv" > "${work_dir}/rows.tsv" || rc=$?
    {
        printf 'deck\tsolver\tcpu_runs\tgpu_runs\tcpu_avg_ms\tgpu_avg_ms\tratio\n'
        LC_ALL=C sort "${work_dir}/rows.tsv"
    } | from_tsv 7
    exit "${rc}"

else
    # --- Two-file mode: baseline vs candidate comparison ---
    base_csv="$1"
    cand_csv="$2"

    if [[ ! -f "${base_csv}" ]]; then
        echo "error: base file not found: ${base_csv}" >&2
        exit 1
    fi
    if [[ ! -f "${cand_csv}" ]]; then
        echo "error: candidate file not found: ${cand_csv}" >&2
        exit 1
    fi

    require_mode=""
    [[ "${fail_on_mode_drift}" == "1" ]] && require_mode="--require-mode"
    project "${base_csv}" "${work_dir}/base.tsv" "${require_mode}"
    project "${cand_csv}" "${work_dir}/cand.tsv" "${require_mode}"
    # A local file times each frequency point inside fnec; a remote one times the
    # whole run from outside; a history can hold either (pi-benchmark-history.sh
    # append takes both). Across forms elapsed_ms is not one quantity, so a timing
    # threshold between them is refused, and a plain report is warned about.
    base_form="$(form_of "${base_csv}")"
    cand_form="$(form_of "${cand_csv}")"
    # A history written before FND-454 does not record what its rows timed: it
    # equals no form, not even another such history, whose rows may differ.
    if [[ "${base_form}" == "history" || "${cand_form}" == "history" ]]; then
        if [[ -n "${max_delta_pct}" ]]; then
            echo "error: a history without an elapsed_form column does not record whether elapsed_ms timed a point or a run, so --max-delta-pct cannot compare it (FND-454)" >&2
            exit 1
        fi
        echo "warning: a history without an elapsed_form column does not record whether elapsed_ms timed a point or a run (FND-454)" >&2
    elif [[ "${base_form}" != "empty" && "${cand_form}" != "empty" && "${base_form}" != "${cand_form}" ]]; then
        if [[ -n "${max_delta_pct}" ]]; then
            echo "error: base is ${base_form}-form, candidate ${cand_form}-form: elapsed_ms measures different things, so --max-delta-pct cannot compare them" >&2
            exit 1
        fi
        echo "warning: base is ${base_form}-form, candidate ${cand_form}-form: elapsed_ms measures different things in each" >&2
    fi
    if [[ "${target_given}" != "1" ]]; then
        python3 -I "${csv_io}" cross-target "${base_csv}" "${cand_csv}" || {
            echo "error: cannot read benchmark CSV" >&2
            exit 1
        }
    fi
    rc=0
    awk -F'\t' -v max_delta_pct="${max_delta_pct}" -v fail_mode_drift="${fail_on_mode_drift}" '
    function pct(delta, base) {
        if (base == 0) return "n/a"
        return sprintf("%+.2f%%", (delta / base) * 100.0)
    }
    function ratio(cand, base) {
        if (cand == "n/a" || base == "n/a" || base == 0) return "n/a"
        return sprintf("%.6g", cand / base)
    }
    # A residual field is a number or "n/a" (not computed, FND-306). awk reads
    # "n/a" as 0, which would average a route that computes nothing into a
    # perfect residual, so only numeric samples count; none at all is "n/a".
    function isnum(v) { return v ~ /^[-+]?[0-9]*\.?[0-9]+([eE][-+]?[0-9]+)?$/ }
    function acc(arr, cnt, k, v) { if (isnum(v)) { arr[k] += v; cnt[k] += 1 } }
    function mean(arr, cnt, k) { return (cnt[k] > 0) ? arr[k] / cnt[k] : "n/a" }
    function fmt(v) { return (v == "n/a") ? "n/a" : sprintf("%.6e", v) }
    # A side mean (FND-469). A side whose points hold equal ok-row counts keeps
    # the row mean, verbatim: it equals the mean of per-point means in real
    # arithmetic but not always in floating point, and the --max-delta-pct
    # compare is strict. A side with unequal counts (a point that failed in
    # some runs) takes the mean of its per-point means, so a point that lost a
    # run does not shift the average toward the others. tot/n are the per-key sums of
    # the side, ptot/pn its per-point ones; a point with no numeric sample
    # for the field is not a point for it, and none at all is n/a.
    function side_mean(tot, n, ptot, pn, k, uneven,    pk, q, s, m) {
        if (!uneven) return mean(tot, n, k)
        s = 0; m = 0
        for (pk in pts) {
            split(pk, q, SUBSEP)
            if (q[1] != k || !(pn[pk] > 0)) continue
            s += ptot[pk] / pn[pk]; m++
        }
        return (m > 0) ? s / m : "n/a"
    }
    # An ok row with no diag_mode makes the mode of its key "unknown", whatever the
    # other rows say: a mode the gate cannot read does not match (FND-450).
    function m_merge(n, curr, nxt) {
        if (nxt == "") nxt = "unknown"
        if (n == 1) return nxt
        if (curr == nxt) return curr
        return (curr == "unknown" || nxt == "unknown") ? "unknown" : "mixed"
    }
    # pulse_rhs merges the same way (FND-453). A cell saying "unknown", as
    # `fnec --hosts` rows do, already is the unknown of m_merge.

    # The side comes from the operand assignment before each file, not NR == FNR,
    # which an empty base file would make true for the candidate (FND-450).
    FNR == 1 { next }
    # A non-ok row is counted before it is skipped (FND-463), on its own key
    # set: a key with only failed rows must not enter all[] or pts[].
    $3 != "ok" {
        fk[$1 "\t" $2 "\t" $8] = 1
        if (side == "b") b_f[$1 "\t" $2 "\t" $8]++
        else c_f[$1 "\t" $2 "\t" $8]++
        next
    }
    side == "b" {
        k = $1 "\t" $2 "\t" $8
        all[k] = 1
        b_c[k] += 1
        b_t[k] += $4
        acc(b_a, b_an, k, $6)
        acc(b_r, b_rn, k, $7)
        acc(b_d, b_dn, k, $9)
        acc(b_s, b_sn, k, $10)
        b_m[k] = m_merge(b_c[k], b_m[k], $5)
        b_h[k] = m_merge(b_c[k], b_h[k], $12)
        pk = k SUBSEP $13
        pts[pk] = 1
        b_pc[pk] += 1
        b_pt[pk] += $4
        acc(b_pa, b_pan, pk, $6)
        acc(b_pr, b_prn, pk, $7)
        acc(b_pd, b_pdn, pk, $9)
        acc(b_ps, b_psn, pk, $10)
        b_pm[pk] = m_merge(b_pc[pk], b_pm[pk], $5)
        if ($13 != "") b_fq[k] = 1
        next
    }
    side == "c" {
        k = $1 "\t" $2 "\t" $8
        all[k] = 1
        c_c[k] += 1
        c_t[k] += $4
        acc(c_a, c_an, k, $6)
        acc(c_r, c_rn, k, $7)
        acc(c_d, c_dn, k, $9)
        acc(c_s, c_sn, k, $10)
        c_m[k] = m_merge(c_c[k], c_m[k], $5)
        c_h[k] = m_merge(c_c[k], c_h[k], $12)
        pk = k SUBSEP $13
        pts[pk] = 1
        c_pc[pk] += 1
        c_pt[pk] += $4
        acc(c_pa, c_pan, pk, $6)
        acc(c_pr, c_prn, pk, $7)
        acc(c_pd, c_pdn, pk, $9)
        acc(c_ps, c_psn, pk, $10)
        c_pm[pk] = m_merge(c_pc[pk], c_pm[pk], $5)
        if ($13 != "") c_fq[k] = 1
    }
    END {
        fail = 0
        # A key on both sides whose rows carry no freq_mhz on one side is one
        # point there, so its points cannot be paired: the point checks below
        # compare it at key level (FND-464, FND-468). One predicate, read by
        # each check.
        for (k in all) kl[k] = (b_c[k] > 0 && c_c[k] > 0 && !(b_fq[k] && c_fq[k]))
        # The ok-row counts of each side per point, over every key (a key on
        # one side only included): unequal counts make the means of that
        # side per point (FND-469). The warnings below keep their own pass.
        for (pk in pts) {
            split(pk, q, SUBSEP)
            k = q[1]
            if (b_pc[pk] > 0) { if (!(k in b_mn) || b_pc[pk] < b_mn[k]) b_mn[k] = b_pc[pk]; if (b_pc[pk] > b_mx[k]) b_mx[k] = b_pc[pk] }
            if (c_pc[pk] > 0) { if (!(k in c_mn) || c_pc[pk] < c_mn[k]) c_mn[k] = c_pc[pk]; if (c_pc[pk] > c_mx[k]) c_mx[k] = c_pc[pk] }
        }
        for (k in all) { b_un[k] = (b_mn[k] != b_mx[k]); c_un[k] = (c_mn[k] != c_mx[k]) }
        # Failed rows on either side (FND-463): a gate averaged over the
        # survivors is not the gate asked for, so under a gate flag they fail;
        # a plain report warns.
        gate = (max_delta_pct != "" || fail_mode_drift == "1")
        for (k in fk) {
            split(k, p, "\t")
            printf "%s: deck=%s solver=%s exec=%s base_failed=%d cand_failed=%d\n", (gate ? "failed runs violation" : "warning: failed runs"), p[1], p[2], p[3], b_f[k], c_f[k] > "/dev/stderr"
            if (gate) fail = 1
        }
        # Rows on one side only (FND-464). --max-delta-pct compares averages,
        # and an average over a key or point the other side lacks is not the
        # same quantity: a key with ok rows on one side only fails, as does,
        # within a key on both sides, a frequency point on one side only or a
        # side whose points hold unequal ok-row counts (a point that failed in
        # some runs, which skews the per-row average). Each side is checked
        # against itself, so --runs may differ between sides. A key whose rows
        # carry no freq_mhz on one side is one point there: the point check
        # is skipped for it. A plain report warns.
        dg = (max_delta_pct != "")
        for (k in all) {
            if (b_c[k] > 0 && c_c[k] > 0) continue
            split(k, p, "\t")
            printf "%s: deck=%s solver=%s exec=%s side=%s\n", (dg ? "no ok rows violation" : "warning: no ok rows"), p[1], p[2], p[3], ((b_c[k] > 0) ? "candidate" : "base") > "/dev/stderr"
            if (dg) fail = 1
        }
        for (pk in pts) {
            split(pk, q, SUBSEP)
            k = q[1]
            if (!(b_c[k] > 0 && c_c[k] > 0)) continue
            nb = b_pc[pk] + 0; nc = c_pc[pk] + 0
            if ((nb == 0 || nc == 0) && !kl[k]) {
                split(k, p, "\t")
                printf "%s: deck=%s solver=%s exec=%s freq_mhz=%s side=%s\n", (dg ? "no ok rows at point violation" : "warning: no ok rows at point"), p[1], p[2], p[3], q[2], ((nb > 0) ? "candidate" : "base") > "/dev/stderr"
                if (dg) fail = 1
            }
            if (nb > 0) { if (!(k in b_lo) || nb < b_lo[k]) b_lo[k] = nb; if (nb > b_hi[k]) b_hi[k] = nb }
            if (nc > 0) { if (!(k in c_lo) || nc < c_lo[k]) c_lo[k] = nc; if (nc > c_hi[k]) c_hi[k] = nc }
        }
        for (k in b_lo) {
            if (b_lo[k] == b_hi[k]) continue
            split(k, p, "\t")
            printf "%s: deck=%s solver=%s exec=%s side=base min_rows=%d max_rows=%d\n", (dg ? "uneven points violation" : "warning: uneven points"), p[1], p[2], p[3], b_lo[k], b_hi[k] > "/dev/stderr"
            if (dg) fail = 1
        }
        for (k in c_lo) {
            if (c_lo[k] == c_hi[k]) continue
            split(k, p, "\t")
            printf "%s: deck=%s solver=%s exec=%s side=candidate min_rows=%d max_rows=%d\n", (dg ? "uneven points violation" : "warning: uneven points"), p[1], p[2], p[3], c_lo[k], c_hi[k] > "/dev/stderr"
            if (dg) fail = 1
        }
        # diag_mode is compared per frequency point (FND-457): the solver picks
        # it per point (a sinusoidal sweep falls back to hallen at some
        # frequencies), so a key may hold several modes and still match. A
        # point fails where its modes differ, where it is on one side only,
        # where its mode is unknown, or where its own rows disagree (two
        # routes averaged into one point). A file with no freq_mhz column is
        # one point per key, and so is a key whose rows carry no freq_mhz on
        # one side (FND-468): its merged modes are compared once, freq_mhz=n/a.
        # A sweep whose points hold different modes is mixed there, so it
        # cannot pass against a side with no freq_mhz: which point fell back
        # cannot be told.
        if (fail_mode_drift == "1") {
            for (pk in pts) {
                split(pk, q, SUBSEP)
                if (kl[q[1]]) continue
                split(q[1], p, "\t")
                pbm = (b_pc[pk] > 0) ? b_pm[pk] : "missing"
                pcm = (c_pc[pk] > 0) ? c_pm[pk] : "missing"
                if (pbm != pcm || pbm == "unknown" || pbm == "mixed") {
                    printf "mode drift violation: deck=%s solver=%s exec=%s base_mode=%s cand_mode=%s freq_mhz=%s\n", p[1], p[2], p[3], pbm, pcm, (q[2] == "" ? "n/a" : q[2]) > "/dev/stderr"
                    fail = 1
                }
            }
            for (k in kl) {
                if (!kl[k]) continue
                split(k, p, "\t")
                if (b_m[k] != c_m[k] || b_m[k] == "unknown" || b_m[k] == "mixed") {
                    printf "mode drift violation: deck=%s solver=%s exec=%s base_mode=%s cand_mode=%s freq_mhz=n/a\n", p[1], p[2], p[3], b_m[k], c_m[k] > "/dev/stderr"
                    fail = 1
                }
            }
        }
        for (k in all) {
            split(k, p, "\t")
            br = b_c[k]+0; cr = c_c[k]+0
            ba = (br>0)?side_mean(b_t, b_c, b_pt, b_pc, k, b_un[k]):0
            ca = (cr>0)?side_mean(c_t, c_c, c_pt, c_pc, k, c_un[k]):0
            babs = side_mean(b_a, b_an, b_pa, b_pan, k, b_un[k]); cabs = side_mean(c_a, c_an, c_pa, c_pan, k, c_un[k])
            brel = side_mean(b_r, b_rn, b_pr, b_prn, k, b_un[k]); crel = side_mean(c_r, c_rn, c_pr, c_prn, k, c_un[k])
            bdiag = side_mean(b_d, b_dn, b_pd, b_pdn, k, b_un[k]); cdiag = side_mean(c_d, c_dn, c_pd, c_pdn, k, c_un[k])
            bsin = side_mean(b_s, b_sn, b_ps, b_psn, k, b_un[k]); csin = side_mean(c_s, c_sn, c_ps, c_psn, k, c_un[k])
            bm = (br>0)?b_m[k]:"missing"; cm = (cr>0)?c_m[k]:"missing"
            bh = (br>0)?b_h[k]:"missing"; ch = (cr>0)?c_h[k]:"missing"

            if (br > 0 && cr > 0) compared++
            if (br > 0 && cr > 0 && ba > 0) {
                delta_pct_num = ((ca - ba) / ba) * 100.0
                if (max_delta_pct != "" && delta_pct_num > (max_delta_pct + 0.0)) {
                    printf "threshold violation: deck=%s solver=%s exec=%s delta_pct=%+.2f%% exceeds max %s%%\n", p[1], p[2], p[3], delta_pct_num, max_delta_pct > "/dev/stderr"
                    fail = 1
                }
            }
            # A mixed pulse_rhs fails too: two right-hand sides averaged into one
            # key are not one route, whatever the other side holds (FND-453).
            if (fail_mode_drift == "1" && (bh != ch || bh == "unknown" || bh == "mixed")) {
                printf "pulse_rhs drift violation: deck=%s solver=%s exec=%s base_pulse_rhs=%s cand_pulse_rhs=%s\n", p[1], p[2], p[3], bh, ch > "/dev/stderr"
                fail = 1
            }

            # A side with no ok row has no average: n/a, not 0 (FND-464).
            bas = (br > 0) ? sprintf("%.3f", ba) : "n/a"
            cas = (cr > 0) ? sprintf("%.3f", ca) : "n/a"
            dms = (br > 0 && cr > 0) ? sprintf("%+.3f", ca - ba) : "n/a"
            dps = (br > 0 && cr > 0) ? pct(ca - ba, ba) : "n/a"
            printf "%s\t%s\t%s\t%d\t%d\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n",
                p[1],p[2],p[3],br,cr,bas,cas,dms,dps,bm,cm,fmt(babs),fmt(cabs),ratio(cabs,babs),fmt(brel),fmt(crel),ratio(crel,brel),fmt(bdiag),fmt(cdiag),ratio(cdiag,bdiag),fmt(bsin),fmt(csin),ratio(csin,bsin),bh,ch
        }
        if (fail) {
            exit 2
        }
        if (compared == 0) {
            print "error: nothing compared: no (deck, solver, exec) has an ok row in both files" > "/dev/stderr"
            exit 3
        }
    }
    ' side=b "${work_dir}/base.tsv" side=c "${work_dir}/cand.tsv" > "${work_dir}/rows.tsv" || rc=$?
    {
        echo "deck,solver,exec,base_runs,cand_runs,base_avg_ms,cand_avg_ms,delta_ms,delta_pct,base_mode,cand_mode,base_abs_res,cand_abs_res,abs_res_ratio,base_rel_res,cand_rel_res,rel_res_ratio,base_diag_spread,cand_diag_spread,diag_spread_ratio,base_sin_rel_res,cand_sin_rel_res,sin_rel_res_ratio,base_pulse_rhs,cand_pulse_rhs" | tr ',' '\t'
        LC_ALL=C sort "${work_dir}/rows.tsv"
    } | from_tsv 25
    exit "${rc}"
fi
