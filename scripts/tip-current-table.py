#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""The current near the open end of a thin tube, d radii from it (FND-529).

Prints the table of `crates/nec_solver/src/tip_current.rs`; `--check` compares that file with
it. Needs numpy and scipy.

Within a small part of a wavelength of the end the field is static, and a tube without field
along it has a charge q that makes a constant potential:

    int_0^inf K(d - t) q(t) dt = const   for d > 0,

K the potential of a ring of charge seen from the tube, whose Fourier transform is
2 I0(x) K0(x). By Wiener and Hopf the Laplace transform of q is 1/(s K+(s)) up to a factor, so
that of the current, q's integral from the end, is 1/(s^2 K+(s)), where for Re s > 0

    ln K+(s) = (s/pi) int_0^inf ln(2 I0(x) K0(x)) / (x^2 + s^2) dx.

It is inverted by Euler's summation (Abate and Whitt, 1995). No number here comes from a solver
or from a fit. At the end the current goes as 2 sqrt(d/pi), which the script checks, with the
inversion's own three parameters.
"""
import math
import pathlib
import re
import sys

import numpy as np
from scipy.special import ive, kve

# Two values an octave from 1/8 radius: the linear interpolation of the logarithms between
# them is what the solver does.
FIRST, PER_OCTAVE, COUNT = 0.125, 2, 41


def log_kernel(x):
    """ln(2 I0 K0), by its asymptote 1/x beyond 1e4."""
    near = np.minimum(x, 1e4)
    return np.log(2 * ive(0, near) * kve(0, near)) - np.log(x / near)


def current(d, a=20.0, n=30, m=14, step=0.01):
    """The current at d radii, by the values of its transform at n + m + 1 points."""
    grid = np.exp(np.arange(-50, 50, step))
    terms = []
    for i in range(n + m + 1):
        s = complex(a, 2 * math.pi * i) / (2 * d)
        x = abs(s) * grid
        ln_plus = s / math.pi * step * np.sum(log_kernel(x) * x / (x * x + s * s))
        terms.append((-1) ** i * (np.exp(-ln_plus) / (s * s)).real)
    terms[0] /= 2
    sums = np.cumsum(terms)[n:]
    mean = sum(math.comb(m, j) * sums[j] for j in range(m + 1)) / 2**m
    return math.exp(a / 2) / d * mean


def main():
    at = [FIRST * 2 ** (i / PER_OCTAVE) for i in range(COUNT)]
    table = [current(d) for d in at]
    for d, u in list(zip(at, table))[::8]:
        for other in ({"a": 24.0}, {"n": 45}, {"step": 0.005}):
            assert abs(current(d, **other) / u - 1) < 1e-7, (d, other)
    assert abs(current(1e-6) / math.sqrt(1e-6) - 2 / math.sqrt(math.pi)) < 1e-6
    between = max(
        abs(math.sqrt(table[i] * table[i + 1]) / current(math.sqrt(at[i] * at[i + 1])) - 1)
        for i in range(COUNT - 1)
    )
    print(f"// Between two values the interpolation is off by at most {between:.1e}.")
    print("\n".join(f"    {u:.8e}," for u in table))
    if "--check" in sys.argv:
        source = pathlib.Path(__file__).parent.parent / "crates/nec_solver/src/tip_current.rs"
        body = re.search(r"CURRENT: \[f64; \d+\] = \[(.*?)\];", source.read_text(), re.S)[1]
        pinned = [float(x.replace("_", "")) for x in re.findall(r"[\d._]+(?:e-?\d+)?", body)]
        assert len(pinned) == COUNT, len(pinned)
        worst = max(abs(p / u - 1) for p, u in zip(pinned, table))
        assert worst < 1e-7, worst
        print("tip_current.rs has this table")


if __name__ == "__main__":
    main()
