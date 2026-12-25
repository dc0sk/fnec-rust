#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Reference values for the kernel averaged round the wire (FND-524).

Prints the tables pinned in `crates/nec_solver/src/ring.rs`'s tests. Needs scipy.
The kernel is taken in its other form: the static part as a complete elliptic
integral, the smooth rest by the midpoint rule, and the integral over the piece by
QUADPACK, so no averaging rule, closed form or quadrature table is shared with fnec.
"""
import math

import numpy as np
from scipy.integrate import quad
from scipy.special import ellipkm1

K0 = 2 * math.pi * 29.9e6 / 299792458.0
K = K0
A = 6e-3


def kernel(d):
    """(1/pi) int_0^pi exp(-jkR)/R dphi, R^2 = d^2 + 4 a^2 sin^2(phi/2)."""
    d = max(d, 1e-14 * A)  # log-singular, so the point itself carries nothing
    q = d * d + 4 * A * A
    static = 2 / (math.pi * math.sqrt(q)) * ellipkm1(d * d / q)
    phi = (np.arange(256) + 0.5) * math.pi / 256
    r = np.sqrt(d * d + 4 * A * A * np.sin(phi / 2) ** 2)
    return static + np.mean((np.exp(-1j * K * r) - 1) / r)


def kernel_slope(d):
    """K'(d)/d = (1/pi) int_0^pi G'(R)/R dphi, by the midpoint rule: d >= 0.05 a."""
    n = 4096
    phi = (np.arange(n) + 0.5) * math.pi / n
    r = np.sqrt(d * d + 4 * A * A * np.sin(phi / 2) ** 2)
    return np.mean(-(1 + 1j * K * r) * np.exp(-1j * K * r) / r**3)


def integral(f, h, foot):
    """int_{-h}^{h} f, cut at the kink, at the foot and in decades round the foot."""
    cuts = {-h, 0.0, h}
    for e in range(-12, 8):
        for s in (-1, 1):
            cuts.add(foot + s * A * 10.0**e)
    cuts.add(foot)
    cuts = sorted(c for c in cuts if -h <= c <= h)
    # The foot at the piece's end but for rounding leaves a sliver holding the singularity.
    cuts = [c for i, c in enumerate(cuts) if i == 0 or c - cuts[i - 1] > 1e-13 * A]
    total = 0j
    for lo, hi in zip(cuts, cuts[1:]):
        for part, unit in ((np.real, 1), (np.imag, 1j)):
            total += unit * quad(lambda l: float(part(f(l))), lo, hi, epsabs=0, epsrel=1e-11, limit=200)[0]
    return total


def weight(w, l, h):
    return w[1] + (w[2] - w[1]) * l / h if l > 0 else w[1] + (w[1] - w[0]) * l / h


W = (0.2, 1.0, 0.9)
print("// (piece / a, foot / a, p / a, re, im)")
# 1000 radii of 6 mm are 6 m, 0.6 of a wavelength, where the element's own 8-point rule is
# 5e-7 off with either kernel's width: that row is taken at a tenth of the frequency.
for length in (0.003, 0.3, 2.1, 20.0, 160.0, 1000.0):
    K = K0 / 10 if length > 500 else K0
    h = length * A / 2
    for foot, p in ((0.0, 0.0), (h / A, 0.0), (h / A + 0.4, 0.0), (0.7 * h / A, 0.3), (0.0, 0.01), (h / A, 0.01), (1.3 * h / A, 2.0), (h / A + 30.0, 5.0)):
        v = integral(lambda l: weight(W, l, h) * kernel(math.hypot(l - foot * A, p * A)), h, foot * A)
        print(f"({length!r}, {foot!r}, {p!r}, {v.real:.12e}, {v.imag:.12e}),")

K = K0
print("// corner term, weights (0.2, 1, 0.9): (piece / a, bend in rad, distance along the section / a, re, im)")
for length in (0.3, 2.1, 20.0):
    h = length * A / 2
    for bend in (0.1, 1.0, 2.5):
        for t in (0.2, 1.5, 40.0):
            # The piece along z, its end at the node; the section leaves the node at `bend`.
            tan = np.array([math.sin(bend), 0.0, math.cos(bend)])
            s = np.array([0.0, 0.0, 1.0])
            r = np.array([0.0, 0.0, h]) + t * A * tan
            e = s - s.dot(tan) * tan

            def f(l):
                d = r - l * s
                return weight(W, l, h) * kernel_slope(math.sqrt(d.dot(d))) * e.dot(d)

            v = integral(f, h, r[2])
            print(f"({length!r}, {bend!r}, {t!r}, {v.real:.12e}, {v.imag:.12e}),")
