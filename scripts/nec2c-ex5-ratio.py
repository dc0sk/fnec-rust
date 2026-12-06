#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""nec2c's `EX 5` impedance over its own `EX 0` impedance, against a law in D/a (FND-372).

    scripts/nec2c-ex5-ratio.py [--checks]

Regenerates the tables in `docs/ph8-chk-003-ex-type5.md`. For each deck nec2c
(1.3.1 on the PATH) solves the same geometry twice, once with `EX 0` and once with
`EX 5` on the same segment, and the script prints the two impedances, their ratio
and the law

    Z(EX 5) / Z(EX 0) = ln(D / 2a) / (ln(D / a) - 1)

with D the fed segment's length and a its radius. The default run is the
collapse table: a 5 m wire on z, 29.9 MHz, fed at the centre, four radii, meshes
of 21 to 401 segments. `--checks` adds the decks the law was not read from (even
meshes, other lengths and frequencies, off-centre feeds, an L and a loop), where
it is a prediction that could have failed.

This measures the reference, not fnec: fnec solves `EX 5` as `EX 0` and says so
(FND-339). No test gates on these numbers; a gate on them would be a gate on
nec2c's behaviour. Where the factor comes from inside nec2c was not read.

nec2c's runs go in a scratch directory with short names: it aborts on a long
input path.
"""

import math
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROW = re.compile(r"^ +\d+ +\d+ ")
FREQ = 29.9


def fail(msg):
    print(f"nec2c-ex5-ratio: {msg}", file=sys.stderr)
    sys.exit(1)


def impedance(report):
    """The first feedpoint row's (R, X) from a nec2c report."""
    lines = report.split("\n")
    for i, line in enumerate(lines):
        if "ANTENNA INPUT PARAMETERS" not in line:
            continue
        for row in lines[i + 1:]:
            if ROW.match(row):
                f = row.split()
                return complex(float(f[6]), float(f[7]))
    return None


def nec2c(scratch, geometry, ex, tag, seg, freq):
    deck = (
        f"CE\n{geometry}GE 0\nEX {ex} {tag} {seg} 0 1 0\n"
        f"FR 0 1 0 0 {freq} 0\nXQ\nEN\n"
    )
    inp, out = scratch / f"e{ex}.nec", scratch / f"e{ex}.out"
    inp.write_text(deck)
    r = subprocess.run(["nec2c", "-i", str(inp), "-o", str(out)], capture_output=True, text=True)
    if r.returncode or r.stderr.strip():
        fail(f"nec2c on\n{deck}: {r.stderr.strip() or r.returncode}")
    z = impedance(out.read_text())
    if z is None:
        fail(f"nec2c printed no feedpoint impedance for\n{deck}")
    return z


def law(d_over_a):
    return math.log(d_over_a / 2.0) / (math.log(d_over_a) - 1.0)


def row(scratch, label, geometry, tag, seg, d, a, freq=FREQ):
    z0 = nec2c(scratch, geometry, 0, tag, seg, freq)
    z5 = nec2c(scratch, geometry, 5, tag, seg, freq)
    ratio = z5 / z0
    pred = law(d / a)
    err = 100.0 * (abs(ratio) / pred - 1.0)
    print(
        f"| {label} | {d / a:.1f} | {z0.real:.3f} {z0.imag:+.3f}j | "
        f"{z5.real:.3f} {z5.imag:+.3f}j | {ratio.real:.4f} {ratio.imag:+.4f}j | "
        f"{pred:.4f} | {err:+.1f} % |"
    )


def dipole(n, a, length=5.0):
    return f"GW 1 {n} 0 0 {-length / 2} 0 0 {length / 2} {a}\n"


HEADER = "| deck | D/a | nec2c EX 0 | nec2c EX 5 | ratio | law | abs(ratio) over law |\n|---|---|---|---|---|---|---|"


def main():
    args = sys.argv[1:]
    if args not in ([], ["--checks"]):
        fail("usage: nec2c-ex5-ratio.py [--checks]")
    with tempfile.TemporaryDirectory(prefix="n2c") as tmp:
        scratch = Path(tmp)
        print("Collapse: 5 m wire on z, 29.9 MHz, centre-fed")
        print(HEADER)
        for a, meshes in (
            (0.0001, (51, 101, 401)),
            (0.001, (51, 101, 201, 401)),
            (0.003, (51, 101)),
            (0.01, (21, 51)),
        ):
            for n in meshes:
                row(scratch, f"a = {a * 1000:g} mm, {n} segments", dipole(n, a), 1, (n + 1) // 2, 5.0 / n, a)
        if not args:
            return
        print()
        print("Checks: decks the law was not read from")
        print(HEADER)
        for n in (50, 100, 200):
            row(scratch, f"5 m, 1 mm, {n} segments, fed {n // 2 + 1}", dipole(n, 0.001), 1, n // 2 + 1, 5.0 / n, 0.001)
        for length, freq, n, a in (
            (3.0, 29.9, 101, 0.001),
            (5.0, 14.0, 101, 0.001),
            (1.0, 29.9, 51, 0.0002),
            (8.0, 29.9, 101, 0.001),
            (10.0, 29.9, 201, 0.001),
            (5.0, 50.0, 101, 0.0005),
        ):
            label = f"{length:g} m, {a * 1000:g} mm, {n} segments, {freq:g} MHz"
            row(scratch, label, dipole(n, a, length), 1, (n + 1) // 2, length / n, a, freq)
        row(
            scratch,
            "square loop 4 x 2.5 m, 25 a side, 1 mm",
            "GW 1 25 0 0 0 2.5 0 0 .001\nGW 2 25 2.5 0 0 2.5 0 2.5 .001\n"
            "GW 3 25 2.5 0 2.5 0 0 2.5 .001\nGW 4 25 0 0 2.5 0 0 0 .001\n",
            1, 13, 0.1, 0.001,
        )
        row(
            scratch,
            "L 2.5 + 2.5 m, 50 + 50, 1 mm, fed arm 1 segment 20",
            "GW 1 50 0 0 0 2.5 0 0 .001\nGW 2 50 2.5 0 0 2.5 0 2.5 .001\n",
            1, 20, 0.05, 0.001,
        )
        for seg in (26, 40, 76):
            row(scratch, f"5 m, 1 mm, 101 segments, fed {seg}", dipole(101, 0.001), 1, seg, 5.0 / 101, 0.001)


if __name__ == "__main__":
    main()
