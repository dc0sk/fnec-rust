#!/usr/bin/env python3
"""Quote-aware CSV <-> TSV for the Pi benchmark scripts (FND-443).

The scripts keep their logic in awk, which cannot read quoted CSV. They read
through this converter and write through it:

  bench_csv_io.py to-tsv FILE [--target NAME]
                                     CSV (RFC 4180) -> one TSV line per record
  bench_csv_io.py project FILE [--require-mode] [--target NAME]
                                     the benchmark columns by name, in one
                                     canonical TSV layout (CANON), header first
  bench_csv_io.py header FILE        the header's column names, one per line
                                     (after the bench_csv: prefix and a BOM)
  bench_csv_io.py form FILE          local / remote / history / unknown / empty
                                     (a history with elapsed_form: local or
                                     remote, the form its rows came from)
  bench_csv_io.py cross-target BASE CAND
                                     a warning on stderr when the two files
                                     each name one target and they differ

--target NAME keeps only the records whose `target` is NAME (FND-452): a file
with records but none for NAME, or with no target column, is refused. project
without --target refuses a file whose records name more than one target;
to-tsv without it keeps every record (the history reads several targets).
  bench_csv_io.py from-tsv --fields N TSV on stdin -> CSV on stdout

to-tsv takes the field count from the file's own header: every record must
have as many fields as the header. A record equal to the header after the first
(files concatenated from several runs) is dropped. Blank records are skipped. A
field holding a tab, CR or LF cannot be a TSV field and is refused. An empty
file gives no output.

from-tsv splits lines on LF only (never str.splitlines, which also splits on
U+2028, FF and others) and fields on tab only; every line must have N fields.

Both read and validate ALL input before writing anything, so a refusal leaves
no partial output. Any refusal or failure exits 1, never 2 or 3, which the
compare gate uses for its verdicts. Bytes that are not UTF-8 round-trip
(surrogateescape).
"""

import csv
import io
import os
import sys

ENC = "utf-8"
ERRORS = "surrogateescape"
USAGE = ("usage: bench_csv_io.py to-tsv FILE [--target NAME]"
         " | project FILE [--require-mode] [--target NAME] | header FILE | form FILE"
         " | cross-target BASE CAND | from-tsv --fields N")


class Refused(Exception):
    pass


def shown(s):
    return s.encode(ENC, ERRORS).decode(ENC, "backslashreplace")


PREFIX = "bench_csv:"


def read_records(path):
    """The file's header and data records, checked as every reader needs them.

    A UTF-8 BOM on the first name is dropped. A file whose header begins with
    fnec's `bench_csv:` stderr prefix has it stripped from every record (FND-450).
    Blank records are skipped and a record equal to the header after the first
    is dropped. A ragged record, or a field holding a tab, CR or LF, is refused.
    Returns (None, []) for a file with no records.
    """
    with open(path, encoding=ENC, errors=ERRORS, newline="") as f:
        try:
            records = list(csv.reader(f, strict=True))
        except csv.Error as e:
            raise Refused(f"{shown(path)}: not valid CSV: {e}")
    header = None
    prefixed = False
    rows = []
    for n, rec in enumerate(records, start=1):
        if not rec:
            continue
        if header is None and rec[0].startswith("\ufeff"):
            rec[0] = rec[0][1:]
        if header is None:
            prefixed = rec[0].startswith(PREFIX)
        if prefixed:
            if not rec[0].startswith(PREFIX):
                raise Refused(f"{shown(path)}: record {n} lacks the {PREFIX} prefix its header has")
            rec[0] = rec[0][len(PREFIX):]
        if header is None:
            header = rec
            continue
        if rec == header:
            continue
        if len(rec) != len(header):
            raise Refused(
                f"{shown(path)}: record {n} has {len(rec)} fields, the header has {len(header)}"
            )
        for col, field in enumerate(rec, start=1):
            if any(c in field for c in "\t\r\n"):
                raise Refused(
                    f"{shown(path)}: record {n} column {col} holds a tab or line break: {field!r}"
                )
        rows.append((n, rec))
    if header is not None:
        for col, field in enumerate(header, start=1):
            if any(c in field for c in "\t\r\n"):
                raise Refused(f"{shown(path)}: header column {col} holds a tab or line break")
    return header, rows


def quoted(s):
    return '"' + shown(s) + '"'


def targets_of(header, rows):
    """The distinct targets the records name, sorted; None with no target column."""
    if "target" not in header:
        return None
    i = header.index("target")
    return sorted({rec[i] for _, rec in rows})


def selected(path, header, rows, target):
    """The records of target `target` (FND-452); every record when it is None.

    A target is a label (the ssh string, or the host's $HOSTNAME), not a machine
    identity: one machine under two names is two targets.
    """
    # No records selects nothing and refuses nothing: the gate's own "nothing
    # compared" (exit 3) speaks for an empty or header-only file.
    if target is None or not rows:
        return rows
    present = targets_of(header, rows)
    if present is None:
        raise Refused(f"{shown(path)}: has no target column, so --target cannot select rows")
    i = header.index("target")
    kept = [(n, rec) for n, rec in rows if rec[i] == target]
    if not kept:
        raise Refused(
            f"{shown(path)}: no records for target {quoted(target)}; targets present: "
            + ", ".join(quoted(t) for t in present)
        )
    return kept


def to_tsv(path, target=None):
    header, rows = read_records(path)
    if header is None:
        return ""
    rows = selected(path, header, rows, target)
    return "".join("\t".join(rec) + "\n" for rec in [header] + [r for _, r in rows])


# The canonical layout the compare and summary awk programs read, by position
# (FND-450): every input form is projected onto it by column name.
CANON = ["deck", "solver", "status", "elapsed_ms", "diag_mode",
         "abs_res", "rel_res", "exec", "diag_spread", "sin_rel_res",
         "target", "pulse_rhs", "freq_mhz"]
REQUIRED = ["deck", "solver", "status", "elapsed_ms"]
NOT_COMPUTED = ["abs_res", "rel_res", "diag_spread", "sin_rel_res"]


# A history row's elapsed_form (FND-454): what its elapsed_ms timed, and so
# the form of the file it came from.
ELAPSED_FORMS = {"point": "local", "run": "remote"}


def form_of(path, header, rows=()):
    """local (fnec --bench-csv), remote (pi-remote-benchmark.sh), history
    (pi-benchmark-history.sh) or unknown; a header matching two is refused.

    A history whose header has elapsed_form is the form its rows came from:
    local for `point`, remote for `run` (FND-454). One whose rows carry both is
    mixed, and refused: a history holds one form, and elapsed_ms averaged over
    both is not one quantity. One with no elapsed_form column (written before
    FND-454) is "history": what its rows timed is not recorded."""
    names = set(header)
    if "timestamp_unix_ms" in names and "timestamp_utc" in names:
        raise Refused(f"{shown(path)}: header has both timestamp_unix_ms and timestamp_utc")
    if "ingested_at_utc" in names:
        if "timestamp_unix_ms" in names or "exec" in names:
            raise Refused(f"{shown(path)}: header mixes the history form with the local one")
        if "elapsed_form" not in names:
            return "history"
        i = header.index("elapsed_form")
        found = set()
        for n, rec in rows:
            if rec[i] not in ELAPSED_FORMS:
                raise Refused(
                    f"{shown(path)}: record {n} elapsed_form is {quoted(rec[i])}, not point or run"
                )
            found.add(rec[i])
        if len(found) > 1:
            raise Refused(
                f"{shown(path)}: holds per-point (local) and per-run (remote) timings;"
                " elapsed_ms is not one quantity across them: keep one form per history (FND-454)"
            )
        if not found:
            return "empty"
        return ELAPSED_FORMS[found.pop()]
    if "timestamp_unix_ms" in names:
        return "local"
    if "timestamp_utc" in names:
        return "remote"
    return "unknown"


def checked_header(path, header, require_mode):
    seen = set()
    for name in header:
        if name in seen:
            raise Refused(f"{shown(path)}: header names column {shown(name)} twice")
        seen.add(name)
    if "exec" in seen and "exec_mode" in seen:
        raise Refused(f"{shown(path)}: header has both exec and exec_mode")
    # The mode the drift gate compares is the solver's route and its right-hand
    # side: diag_mode (FND-450) and pulse_rhs (FND-453).
    for name in REQUIRED + (["diag_mode", "pulse_rhs"] if require_mode else []):
        if name not in seen:
            raise Refused(f"{shown(path)}: header has no {name} column")


def project(path, require_mode, target=None):
    header, rows = read_records(path)
    if header is None:
        return ""
    form_of(path, header, rows)
    checked_header(path, header, require_mode)
    at = {name: i for i, name in enumerate(header)}
    exec_col = at.get("exec_mode", at.get("exec"))
    for n, rec in rows:
        if rec[at["status"]] == "status":
            raise Refused(f"{shown(path)}: record {n} is another header (a different form concatenated)")
    # Several targets would average into one key (FND-452). Counted over every
    # record, ok or not; a file with no target column is one target.
    present = targets_of(header, rows)
    if target is None and present is not None and len(present) > 1:
        raise Refused(
            f"{shown(path)}: records name {len(present)} targets ("
            + ", ".join(quoted(t) for t in present)
            + "); select one with --target NAME"
        )
    rows = selected(path, header, rows, target)
    # FND-478: a local row whose run_exec is hybrid keys as hybrid, as a remote
    # hybrid row does: the device in its exec column is the lane a race gave the
    # point, so keying on it splits one run across gpu and cpu. A lane point
    # that fell back to the CPU retired the lane, which the key no longer shows,
    # so it is said, once per (deck, solver).
    run_exec_col = at.get("run_exec")
    retired = set()
    out = ["\t".join(CANON) + "\n"]
    for n, rec in rows:
        hybrid = run_exec_col is not None and rec[run_exec_col] == "hybrid"
        if hybrid and exec_col is not None and rec[exec_col] == "gpu(cpu-fallback)":
            key = (rec[at["deck"]], rec[at["solver"]])
            if key not in retired:
                retired.add(key)
                sys.stderr.write(
                    f"warning: {shown(path)}: deck {quoted(key[0])} solver {quoted(key[1])}:"
                    " the hybrid run's GPU lane fell back to the CPU, so its lane retired;"
                    " its rows are keyed as hybrid all the same (FND-478)\n"
                )
                sys.stderr.flush()
        cells = []
        for name in CANON:
            if name == "exec":
                if hybrid:
                    cells.append("hybrid")
                else:
                    cells.append(rec[exec_col] if exec_col is not None else "cpu")
            elif name in at:
                cells.append(rec[at[name]])
            elif name in NOT_COMPUTED:
                cells.append("n/a")
            else:
                cells.append("")
        out.append("\t".join(cells) + "\n")
    return "".join(out)


def header_names(path):
    header, _ = read_records(path)
    return "".join(name + "\n" for name in (header or []))


def form(path):
    header, rows = read_records(path)
    return (form_of(path, header, rows) if header is not None else "empty") + "\n"


def cross_target(base, cand):
    """Warn when base and candidate each name one target and they differ: the
    timings then compare two machines (FND-452). A file with no target column,
    or no records, names none, and nothing is said. Only reached without
    --target, so project has already refused a file naming several."""
    named = []
    for path in (base, cand):
        header, rows = read_records(path)
        present = targets_of(header, rows) if header is not None else None
        named.append(present[0] if present and len(present) == 1 else None)
    if named[0] is not None and named[1] is not None and named[0] != named[1]:
        sys.stderr.write(
            f"warning: base is target {quoted(named[0])}, candidate target {quoted(named[1])}:"
            " the timings compare two machines\n"
        )
        sys.stderr.flush()
    return ""


def from_tsv(fields):
    data = sys.stdin.buffer.read().decode(ENC, ERRORS)
    lines = data.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    rows = []
    for n, line in enumerate(lines, start=1):
        rec = line.split("\t")
        if len(rec) != fields:
            raise Refused(f"line {n} has {len(rec)} fields, expected {fields}")
        rows.append(rec)
    buf = io.StringIO()
    csv.writer(buf, lineterminator="\n").writerows(rows)
    return buf.getvalue()


def main(argv):
    if len(argv) >= 2 and argv[0] in ("to-tsv", "project"):
        require_mode, target, rest = False, None, argv[2:]
        while rest:
            if rest[0] == "--require-mode" and argv[0] == "project" and not require_mode:
                require_mode, rest = True, rest[1:]
            elif rest[0] == "--target" and len(rest) >= 2 and target is None:
                target, rest = rest[1], rest[2:]
            else:
                raise Refused(USAGE)
        if argv[0] == "to-tsv":
            text = to_tsv(argv[1], target)
        else:
            text = project(argv[1], require_mode, target)
    elif len(argv) == 2 and argv[0] == "form":
        text = form(argv[1])
    elif len(argv) == 2 and argv[0] == "header":
        text = header_names(argv[1])
    elif len(argv) == 3 and argv[0] == "cross-target":
        text = cross_target(argv[1], argv[2])
    elif len(argv) == 3 and argv[0] == "from-tsv" and argv[1] == "--fields":
        try:
            fields = int(argv[2])
        except ValueError:
            raise Refused(USAGE)
        if fields < 1:
            raise Refused(USAGE)
        text = from_tsv(fields)
    else:
        raise Refused(USAGE)
    sys.stdout.buffer.write(text.encode(ENC, ERRORS))
    sys.stdout.buffer.flush()


if __name__ == "__main__":
    # Exit through os._exit so nothing can fail at interpreter shutdown with a
    # status other than 0 or 1 (a late flush failure would exit 120).
    try:
        main(sys.argv[1:])
    except Refused as e:
        sys.stderr.write(f"bench_csv_io: {e}\n")
        sys.stderr.flush()
        os._exit(1)
    except Exception as e:  # an unreadable file, a closed stdout, ...
        try:
            sys.stderr.write(f"bench_csv_io: {e}\n")
            sys.stderr.flush()
        except Exception:
            pass
        os._exit(1)
    os._exit(0)
