#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""The current near the open end of a thin tube, d radii from it (FND-529).

Prints the table of `crates/nec_solver/src/tip_current.rs`; `--check` compares that file with
it. Needs nothing but Python.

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
import cmath
import math
import pathlib
import re
import sys

# Two values an octave from 1/8 radius: the linear interpolation of the logarithms between
# them is what the solver does.
FIRST, PER_OCTAVE, COUNT = 0.125, 2, 41


def log_kernel(x):
    """ln(2 I0(x) K0(x)): both functions by the trapezoidal rule on their integrals, which
    converges exponentially; the asymptote 1/x beyond 1e4."""
    if x > 1e4:
        return -math.log(x)
    n = 24 + int(8 * math.sqrt(x))
    i0 = sum(math.exp(x * (math.cos(math.pi * (m + 0.5) / n) - 1)) for m in range(n)) / n
    h = 0.1 / (1 + math.sqrt(x))
    k0, t = 0.5, h
    while (e := x * 2 * math.sinh(t / 2) ** 2) < 40:
        k0 += math.exp(-e)
        t += h
    return math.log(2 * i0 * k0 * h)


def grid(step):
    """(x, ln(2 I0 K0)) at equal steps of ln x."""
    at = [math.exp(m * step) for m in range(round(-45 / step), round(45 / step))]
    return [(x * x, x * log_kernel(x)) for x in at]


def current(d, points, step, a=20.0, n=30, m=14):
    """The current at d radii, by the values of its transform at n + m + 1 points."""
    sums, total = [], 0.0
    for i in range(n + m + 1):
        s = complex(a, 2 * math.pi * i) / (2 * d)
        ss = s * s
        ln_plus = s / math.pi * step * sum(f / (xx + ss) for xx, f in points)
        term = (-1) ** i * (cmath.exp(-ln_plus) / ss).real
        total += term / 2 if i == 0 else term
        sums.append(total)
    mean = sum(math.comb(m, j) * sums[n + j] for j in range(m + 1)) / 2**m
    return math.exp(a / 2) / d * mean


def main():
    step = 0.02
    points = grid(step)
    at = [FIRST * 2 ** (i / PER_OCTAVE) for i in range(COUNT)]
    table = [current(d, points, step) for d in at]
    print("\n".join(f"    {u:.8e}," for u in table))
    if "--check" not in sys.argv:
        return
    finer = grid(step / 2)
    for d, u in list(zip(at, table))[::20]:
        for other in (
            current(d, points, step, a=24.0),
            current(d, points, step, n=45),
            current(d, finer, step / 2),
        ):
            assert abs(other / u - 1) < 1e-7, (d, other, u)
    assert abs(current(1e-6, points, step) / 1e-3 - 2 / math.sqrt(math.pi)) < 1e-6
    source = pathlib.Path(__file__).parent.parent / "crates/nec_solver/src/tip_current.rs"
    body = re.search(r"CURRENT: \[f64; \d+\] = \[(.*?)\];", source.read_text(), re.S)[1]
    pinned = [float(x.replace("_", "")) for x in re.findall(r"[\d._]+", body)]
    assert len(pinned) == COUNT, len(pinned)
    worst = max(abs(p / u - 1) for p, u in zip(pinned, table))
    assert worst < 1e-7, worst
    print("tip_current.rs has this table")


if __name__ == "__main__":
    main()
