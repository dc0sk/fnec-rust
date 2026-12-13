#!/usr/bin/env python3
"""Quote-aware CSV <-> TSV for the Pi benchmark scripts (FND-443).

The scripts keep their logic in awk, which cannot read quoted CSV. They read
through this converter and write through it:

  bench_csv_io.py to-tsv FILE        CSV (RFC 4180) -> one TSV line per record
  bench_csv_io.py project FILE [--require-mode]
                                     the benchmark columns by name, in one
                                     canonical TSV layout (CANON), header first
  bench_csv_io.py form FILE          local / remote / history / unknown / empty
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
USAGE = ("usage: bench_csv_io.py to-tsv FILE | project FILE [--require-mode] | form FILE"
         " | from-tsv --fields N")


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


def to_tsv(path):
    header, rows = read_records(path)
    if header is None:
        return ""
    return "".join("\t".join(rec) + "\n" for rec in [header] + [r for _, r in rows])


# The canonical layout the compare and summary awk programs read, by position
# (FND-450): every input form is projected onto it by column name.
CANON = ["deck", "solver", "status", "elapsed_ms", "diag_mode",
         "abs_res", "rel_res", "exec", "diag_spread", "sin_rel_res"]
REQUIRED = ["deck", "solver", "status", "elapsed_ms"]
NOT_COMPUTED = ["abs_res", "rel_res", "diag_spread", "sin_rel_res"]


def form_of(path, header):
    """local (fnec --bench-csv), remote (pi-remote-benchmark.sh), history
    (pi-benchmark-history.sh) or unknown; a header matching two is refused."""
    names = set(header)
    if "timestamp_unix_ms" in names and "timestamp_utc" in names:
        raise Refused(f"{shown(path)}: header has both timestamp_unix_ms and timestamp_utc")
    if "ingested_at_utc" in names:
        if "timestamp_unix_ms" in names or "exec" in names:
            raise Refused(f"{shown(path)}: header mixes the history form with the local one")
        return "history"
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
    for name in REQUIRED + (["diag_mode"] if require_mode else []):
        if name not in seen:
            raise Refused(f"{shown(path)}: header has no {name} column")


def project(path, require_mode):
    header, rows = read_records(path)
    if header is None:
        return ""
    form_of(path, header)
    checked_header(path, header, require_mode)
    at = {name: i for i, name in enumerate(header)}
    exec_col = at.get("exec_mode", at.get("exec"))
    out = ["\t".join(CANON) + "\n"]
    for n, rec in rows:
        if rec[at["status"]] == "status":
            raise Refused(f"{shown(path)}: record {n} is another header (a different form concatenated)")
        cells = []
        for name in CANON:
            if name == "exec":
                cells.append(rec[exec_col] if exec_col is not None else "cpu")
            elif name in at:
                cells.append(rec[at[name]])
            elif name in NOT_COMPUTED:
                cells.append("n/a")
            else:
                cells.append("")
        out.append("\t".join(cells) + "\n")
    return "".join(out)


def form(path):
    header, _ = read_records(path)
    return (form_of(path, header) if header is not None else "empty") + "\n"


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
    if len(argv) == 2 and argv[0] == "to-tsv":
        text = to_tsv(argv[1])
    elif len(argv) in (2, 3) and argv[0] == "project" and argv[2:] in ([], ["--require-mode"]):
        text = project(argv[1], argv[2:] == ["--require-mode"])
    elif len(argv) == 2 and argv[0] == "form":
        text = form(argv[1])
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
