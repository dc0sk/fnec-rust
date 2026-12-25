#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""nec2c's mesh series for a corpus deck, as a converged reference records it (FND-255).

    scripts/nec2c-converged-series.py DECK [--ek] [--to S]

Runs nec2c on DECK meshed 1, 3, 9, ... S times finer (`nec2c-fine-mesh.py`; S a
power of 3, default 9) and prints the feedpoint impedances as JSON:
`{"kernel": "thin"|"extended", "1x": [[R, X], ...], "3x": ..., ...}`, one [R, X]
per feedpoint row in nec2c's order (frequency, then source). With `--ek` the deck
gets `EK 0` after `GE` and every multiplier runs on the extended kernel, which a
mesh below the thin-wire limit needs; the series then also carries `9x_thin`, the
9x point on the thin kernel, so a test can check the two agree where both apply.
Where 9x is itself below the thin-wire limit the thin kernel does not apply there:
`9x_thin` is left out and the reason goes to stderr (FND-263: it aborted the
whole capture).

A finer mesh that joins other wire ends than DECK's own is refused (FND-545): NEC
joins ends within a thousandth of the shorter segment, so a finer mesh lets go of
ends drawn a little apart, and joins an end drawn against the middle of a segment
where it puts a node. The series would then compare different antennas. Read from
nec2c's own connection table, I- and I+ of SEGMENTATION DATA.

The deck is adapted for nec2c the way the corpus captures always were: leading
`CE` comment lines become `CM` (nec2c ends the comments at the first `CE`), and
`XQ` is added before `EN` when the deck has no `XQ` or `RP` (nec2c solves nothing
at `EN` without one). nec2c's runs go in a scratch directory with short names:
it aborts on a long input path.
"""

import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROW = re.compile(r"^ +\d+ +\d+ ")


def fail(msg):
    print(f"nec2c-converged-series: {msg}", file=sys.stderr)
    sys.exit(1)


def adapt(text, ek):
    lines = text.split("\n")
    head = 0
    while head < len(lines) and lines[head].startswith(("CM", "CE")):
        head += 1
    last_ce = max((k for k in range(head) if lines[k].startswith("CE")), default=None)
    out = []
    for k, line in enumerate(lines):
        if k < head and line.startswith("CE") and k != last_ce:
            line = "CM" + line[2:]
        if line.startswith("EN") and not any(c.startswith(("XQ", "RP")) for c in out):
            out.append("XQ")
        out.append(line)
        if ek and line.startswith("GE"):
            out.append("EK 0")
    return "\n".join(out)


def impedances(report):
    rows, lines, i = [], report.split("\n"), 0
    while i < len(lines):
        if "ANTENNA INPUT PARAMETERS" not in lines[i]:
            i += 1
            continue
        i += 1
        while i < len(lines) and not ROW.match(lines[i]):
            i += 1
        while i < len(lines) and ROW.match(lines[i]):
            f = lines[i].split()
            rows.append([float(f[6]), float(f[7])])
            i += 1
    return rows


def connections(report):
    """nec2c's (I-, I+) of each segment, in order; None when its table cannot be read."""
    rows, lines = [], iter(report.split("\n"))
    for line in lines:
        if "SEGMENTATION DATA" in line:
            break
    for line in lines:
        f = line.split()
        if len(f) == 12 and f[0] == str(len(rows) + 1) and f[9] == f[0]:
            rows.append((int(f[8]), int(f[10])))
        elif rows and not f:
            return rows
        elif rows:
            return None
    return None


def other_joints(base, fine, s):
    """Where the mesh `s` times finer connects other ends than the deck's own, or None.

    A connection is 0 (none), the segment itself (ground), or a segment number: positive
    when I+ meets that segment's start or I- its end, negative the other way round."""
    if len(fine) != s * len(base):
        return f"{len(fine)} segments, not {s} times {len(base)}"

    def image(v, k, minus):
        if v == 0:
            return 0
        if abs(v) == k:
            return s * (k - 1) + 1 if minus else s * k
        # I- > 0 and I+ < 0 name the other segment's end, the others its start.
        n = s * abs(v) if (v > 0) == minus else s * (abs(v) - 1) + 1
        return n if v > 0 else -n

    for k, (before, after) in enumerate(base, 1):
        first, last = s * (k - 1) + 1, s * k
        for i in range(first, last + 1):
            want = (image(before, k, True) if i == first else i - 1,
                    image(after, k, False) if i == last else i + 1)
            for what, got, wanted in zip(("start", "end"), fine[i - 1], want):
                if got != wanted:
                    return (f"the {what} of its segment {i}, in the deck's segment {k}, connects "
                            f"to {got or 'nothing'}, where the deck's own mesh would give "
                            f"{wanted or 'nothing'}")
    return None


class BelowThinWireLimit(Exception):
    pass


def run(deck, s, scratch, optional=False):
    fine = subprocess.run(
        [sys.executable, str(HERE / "nec2c-fine-mesh.py"), str(deck), str(s)],
        capture_output=True, text=True,
    )
    if fine.returncode:
        if optional and "segment/radius" in fine.stderr:
            raise BelowThinWireLimit(fine.stderr.strip())
        fail(f"{s}x: {fine.stderr.strip()}")
    inp, out = scratch / f"m{s}.nec", scratch / f"m{s}.out"
    inp.write_text(fine.stdout)
    r = subprocess.run(["nec2c", "-i", str(inp), "-o", str(out)], capture_output=True, text=True)
    if r.returncode or r.stderr.strip():
        fail(f"nec2c at {s}x: {r.stderr.strip() or r.returncode}")
    report = out.read_text()
    rows = impedances(report)
    if not rows:
        fail(f"nec2c at {s}x printed no feedpoint impedance")
    joins = connections(report)
    if joins is None:
        fail(f"nec2c at {s}x: its SEGMENTATION DATA cannot be read")
    return rows, joins


def main():
    args = sys.argv[1:]
    ek = "--ek" in args
    to = 9
    if "--to" in args:
        to = int(args[args.index("--to") + 1])
        del args[args.index("--to"): args.index("--to") + 2]
    args = [a for a in args if a != "--ek"]
    if len(args) != 1:
        fail("usage: nec2c-converged-series.py DECK [--ek] [--to S]")
    multipliers = [1]
    while multipliers[-1] < to:
        multipliers.append(multipliers[-1] * 3)
    if multipliers[-1] != to or to < 9:
        fail(f"--to {to}: must be a power of 3, at least 9 (three points)")
    text = Path(args[0]).read_text()
    series = {"kernel": "extended" if ek else "thin"}
    with tempfile.TemporaryDirectory(prefix="n2c") as tmp:
        scratch = Path(tmp)
        for variant, use_ek in ((("main", ek),) + ((("thin", False),) if ek else ())):
            deck = scratch / f"{variant}.nec"
            deck.write_text(adapt(text, use_ek))
            if variant == "main":
                for s in multipliers:
                    series[f"{s}x"], joins = run(deck, s, scratch)
                    if s == 1:
                        own = joins
                    if other := other_joints(own, joins, s):
                        fail(f"at {s}x nec2c joins other ends than on the deck's mesh, so the "
                             f"series would compare different antennas: {other}")
                continue
            try:
                series["9x_thin"], _ = run(deck, 9, scratch, optional=True)
            except BelowThinWireLimit as e:
                print(f"nec2c-converged-series: no 9x_thin: {e}", file=sys.stderr)
    counts = {len(v) for k, v in series.items() if k != "kernel"}
    if len(counts) != 1:
        fail(f"feedpoint row counts differ across the series: {counts}")
    print(json.dumps(series))


if __name__ == "__main__":
    main()
