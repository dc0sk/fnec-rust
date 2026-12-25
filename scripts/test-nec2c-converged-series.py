#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Known-pass / known-fail cases for `nec2c-converged-series.py` (FND-545). Needs no nec2c.

Its reading of nec2c's connection table, and the comparison of a finer mesh's joints
with the deck's own: kept, let go, made, grounded, reversed.

Run: python3 scripts/test-nec2c-converged-series.py
"""

import importlib.util
import sys
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent / "nec2c-converged-series.py"
spec = importlib.util.spec_from_file_location("series", SCRIPT)
series = importlib.util.module_from_spec(spec)
spec.loader.exec_module(series)

failures = []


def expect(label, got, want):
    if got != want:
        failures.append(f"{label}: got {got!r}, want {want!r}")


# nec2c 1.3.1's own table: a grounded mast of three segments, a wire of two at its top.
REPORT = """
                               ---------- SEGMENTATION DATA ----------
                                        COORDINATES IN METERS
                            I+ AND I- INDICATE THE SEGMENTS BEFORE AND AFTER I

   SEG    COORDINATES OF SEGM CENTER     SEGM    ORIENTATION ANGLES    WIRE    CONNECTION DATA   TAG
   No:       X         Y         Z      LENGTH     ALPHA      BETA    RADIUS    I-     I    I+   No:
     1    0.0000    0.0000    0.5000    1.0000   90.0000    0.0000    0.0010     1     1     2     1
     2    0.0000    0.0000    1.5000    1.0000   90.0000    0.0000    0.0010     1     2     3     1
     3    0.0000    0.0000    2.5000    1.0000   90.0000    0.0000    0.0010     2     3     4     1
     4    0.5000    0.0000    3.0000    1.0000    0.0000    0.0000    0.0010     3     4     5     2
     5    1.5000    0.0000    3.0000    1.0000    0.0000    0.0000    0.0010     4     5     0     2



  DATA CARD No:   1 GN   1     0     0     0  0.00000E+00  0.00000E+00  0.00000E+00  0.00000E+00
"""
MAST = [(1, 2), (1, 3), (2, 4), (3, 5), (4, 0)]
expect("the table", series.connections(REPORT), MAST)
expect("no table", series.connections("nothing here"), None)
expect("a row that does not parse", series.connections(REPORT.replace("1.5000    0.0000    3.0000", "1.50000.00003.0000")), None)

other = series.other_joints
# Two segments in a line, three times finer: the chain 1-6.
LINE = [(0, 2), (1, 0)]
CHAIN = [(0, 2), (1, 3), (2, 4), (3, 5), (4, 6), (5, 0)]
expect("the same mesh", other(MAST, MAST, 1), None)
expect("joint kept", other(LINE, CHAIN, 3), None)
expect("contact kept", other([(1, 0)], [(1, 2), (1, 3), (2, 0)], 3), None)
# Drawn towards each other: the end of segment 1 on the end of segment 2, and back to back.
expect("ends together", other([(0, -2), (0, -1)], [(0, 2), (1, 3), (2, -6), (0, 5), (4, 6), (5, -3)], 3), None)
expect("starts together", other([(-2, 0), (-1, 0)], [(-4, 2), (1, 3), (2, 0), (-1, 5), (4, 6), (5, 0)], 3), None)


def differs(label, base, fine, says):
    got = other(base, fine, 3)
    if got is None or says not in got:
        failures.append(f"{label}: got {got!r}, want it to say {says!r}")


apart = CHAIN[:2] + [(2, 0), (0, 5)] + CHAIN[4:]
differs("joint let go", LINE, apart, "the end of its segment 3, in the deck's segment 1, connects to nothing, where the deck's own mesh would give 4")
differs("contact let go", [(1, 0)], [(0, 2), (1, 3), (2, 0)], "the start of its segment 1, in the deck's segment 1, connects to nothing, where the deck's own mesh would give 1")
differs("joint made", LINE, CHAIN[:4] + [(4, 7), (5, 0)], "the end of its segment 5, in the deck's segment 2, connects to 7, where the deck's own mesh would give 6")
differs("another count", LINE, CHAIN[:5], "5 segments, not 3 times 2")

if failures:
    print("\n".join(failures), file=sys.stderr)
    sys.exit(1)
print("nec2c-converged-series self-test OK")
