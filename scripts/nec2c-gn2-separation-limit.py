#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Reproduce nec2c's `GN 2` separation limit (FND-367); run by hand when nec2c changes.

Two λ/2 dipoles side by side, 0.06 λ over `GN 2` 13 / 0.005 at 29.9 MHz, 35 segments
each, the first driven. ΔZ = Z(with the parasite) − Z(alone) must fall smoothly to 0
as the spacing S grows; it needs no second reference. nec2c 1.3.1 agrees with fnec's
MPIE to 0.001 Ω up to S = 0.83 λ (largest separation, end to end, 0.969 λ), departs
by 0.005 Ω at 0.84 λ and 0.13 Ω at 0.86 λ (0.995 λ), and breaks once the largest
separation passes one wavelength: +68.7 − j75.3 Ω at 0.90 λ, the MPIE's 0.04 Ω.

What counts is the distance from a point to the IMAGE of another, at any height
(FND-585); this low, that is nearly the distance between the two. The rule, with its
limit for each ground measured, is in docs/corpus-validation-strategy.md. The cause
inside nec2c is not attributed.

Usage: python3 scripts/nec2c-gn2-separation-limit.py [path/to/fnec]   (default: fnec on PATH)
Needs nec2c on PATH. Prints one row per spacing; nothing is asserted.
"""
import math
import os
import shutil
import subprocess
import sys
import tempfile

F_MHZ = 29.9
LAM = 299.792458 / F_MHZ
N = 35
GROUND = "GN 2 0 0 0 13 0.005"


def deck(spacing, height, parasite=True):
    half = LAM / 4
    lines = ["CM FND-367 two dipoles", "CE",
             f"GW 1 {N} {-half:.5f} 0 {height:.5f} {half:.5f} 0 {height:.5f} 0.001"]
    if parasite:
        lines.append(f"GW 2 {N} {-half:.5f} {spacing:.5f} {height:.5f} {half:.5f} {spacing:.5f} {height:.5f} 0.001")
    lines += ["GE 0", GROUND, f"EX 0 1 {(N + 1) // 2} 0 1.0 0.0", f"FR 0 1 0 0 {F_MHZ} 0", "XQ", "EN"]
    return "\n".join(lines) + "\n"


def nec2c_z(path):
    out = path + ".out"
    r = subprocess.run(["nec2c", "-i", path, "-o", out], capture_output=True, text=True)
    if r.returncode != 0 or not os.path.exists(out):
        raise RuntimeError(f"nec2c exit {r.returncode}: {r.stderr[-400:]}")
    text = open(out).read()
    i = text.find("ANTENNA INPUT PARAMETERS")
    if i < 0:
        raise RuntimeError("nec2c printed no ANTENNA INPUT PARAMETERS")
    for line in text[i:].splitlines()[1:8]:
        f = line.split()
        if len(f) >= 8 and f[0].isdigit():
            return complex(float(f[6]), float(f[7]))
    raise RuntimeError("nec2c: no feedpoint row")


def fnec_z(fnec, path):
    r = subprocess.run([fnec, "--solver", "mpie", path], capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError(f"fnec exit {r.returncode}: {r.stderr[-400:]}")
    lines = r.stdout.splitlines()
    row = lines[lines.index("FEEDPOINTS") + 2].split()
    return complex(float(row[6]), float(row[7]))


def main():
    fnec = sys.argv[1] if len(sys.argv) > 1 else "fnec"
    for tool in ("nec2c", fnec):
        if shutil.which(tool) is None:
            sys.exit(f"{tool}: not found")
    height = 0.06 * LAM
    with tempfile.TemporaryDirectory() as tmp:
        def run(text, name):
            p = os.path.join(tmp, name)
            open(p, "w").write(text)
            return nec2c_z(p), fnec_z(fnec, p)
        n0, m0 = run(deck(0, height, parasite=False), "alone.nec")
        print(f"alone: nec2c {n0:.4f}  fnec MPIE {m0:.4f}")
        print(" S [λ]  max pair [λ]  nec2c ΔZ                fnec MPIE ΔZ")
        for s in (0.5, 0.8, 0.83, 0.84, 0.86, 0.864, 0.868, 0.88, 0.9, 1.0, 1.5, 3.0):
            n, m = run(deck(s * LAM, height), f"s{s}.nec")
            print(f" {s:5.3f}  {math.hypot(s, 0.5):6.3f}        {n - n0:+.4f}   {m - m0:+.4f}")


if __name__ == "__main__":
    main()
