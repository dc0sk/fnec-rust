#!/usr/bin/env python3
"""Quote-aware CSV <-> TSV for the Pi benchmark scripts (FND-443).

The scripts keep their logic in awk, which cannot read quoted CSV. They read
through this converter and write through it:

  bench_csv_io.py to-tsv FILE        CSV (RFC 4180) -> one TSV line per record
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
USAGE = "usage: bench_csv_io.py to-tsv FILE | from-tsv --fields N"


class Refused(Exception):
    pass


def shown(s):
    return s.encode(ENC, ERRORS).decode(ENC, "backslashreplace")


def to_tsv(path):
    with open(path, encoding=ENC, errors=ERRORS, newline="") as f:
        try:
            records = list(csv.reader(f, strict=True))
        except csv.Error as e:
            raise Refused(f"{shown(path)}: not valid CSV: {e}")
    out = []
    header = None
    for n, rec in enumerate(records, start=1):
        if not rec:
            continue
        if header is None:
            header = rec
        elif rec == header:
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
        out.append("\t".join(rec) + "\n")
    return "".join(out)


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
