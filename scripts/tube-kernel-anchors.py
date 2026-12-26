#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Reference values for the kernel averaged round the wire (FND-524) and beside it (FND-547).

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


def ring(p):
    """The ring's radius at the distance p from the piece's line: K's line integral there is
    the mean of ln|p + a e1 - a e2| over both tubes, by QUADPACK over the larger of the two."""
    x = p / A
    if x == 0:
        return A
    if x >= 2:
        return 0.0
    t = 2 * math.asin(x / 2)
    beyond = quad(lambda u: math.log(2 * math.sin(u / 2)), t, math.pi, epsabs=1e-14, epsrel=1e-13, limit=400)[0]
    m = math.exp((t * math.log(x) + beyond) / math.pi)
    return A * math.sqrt(m * (m - x))


def kernel(p):
    """u -> (1/pi) int_0^pi exp(-jkR)/R dphi, R^2 = p^2 + u^2 + 4 r^2 sin^2(phi/2)."""
    r = ring(p)
    phi = (np.arange(256) + 0.5) * math.pi / 256

    def at(u):
        d = max(math.hypot(p, u), 1e-14 * A)  # log-singular, so the point itself carries nothing
        q = d * d + 4 * r * r
        static = 2 / (math.pi * math.sqrt(q)) * ellipkm1(d * d / q)
        dist = np.sqrt(d * d + 4 * r * r * np.sin(phi / 2) ** 2)
        return static + np.mean((np.exp(-1j * K * dist) - 1) / dist)

    return at


def kernel_slope(p):
    """u -> (dK/du)/u and (dK/dp)/p, along the piece's line and away from it, by the midpoint rule, the ring's own slope by differences: p >= 0.01 a."""
    n = 4096
    s2 = np.sin((np.arange(n) + 0.5) * math.pi / n / 2) ** 2
    r = ring(p)
    e = 1e-3 * p
    # Five points; at two radii the ring is gone on both sides.
    turn = 0.0
    if p < 2 * A - 3 * e:
        turn = (8 * (ring(p + e) ** 2 - ring(p - e) ** 2) - (ring(p + 2 * e) ** 2 - ring(p - 2 * e) ** 2)) / (12 * e)

    def at(u):
        dist = np.sqrt(p * p + u * u + 4 * r * r * s2)
        g = -(1 + 1j * K * dist) * np.exp(-1j * K * dist) / dist**3
        return np.mean(g), np.mean(g * (1 + 2 * s2 * turn / p))

    return at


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
        near = kernel(p * A)
        v = integral(lambda l: weight(W, l, h) * near(l - foot * A), h, foot * A)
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

            slope = kernel_slope(math.hypot(r[0], r[1]))

            def f(l):
                along, away = slope(l - r[2])
                axis = r - np.array([r[0], r[1], l])
                return weight(W, l, h) * (along * e.dot(axis) + away * e.dot([r[0], r[1], 0.0]))

            v = integral(f, h, r[2])
            print(f"({length!r}, {bend!r}, {t!r}, {v.real:.12e}, {v.imag:.12e}),")
