#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Anchor constants for the hat element's in-test reference (FND-504/505, PR 5).

Each anchor is  I = integral over the source piece of  w(l) * K(|obs - (mid + l*dir)|)  dl,
  K(d) = (1/pi) int_0^pi exp(-j k R) / R dphi,  R^2 = d^2 + 4 a^2 sin^2(phi/2),  l in [-L/2, L/2],
  w linear from w[0] (l = -L/2) to w[1] (l = 0) and from w[1] to w[2] (l = +L/2),
with the source piece centred on the origin along +z, WITHOUT the cos(alpha) factor.

Method: QUADPACK (scipy.integrate.quad) on K, its static part as a complete elliptic integral and
the rest by the midpoint rule. No substitution, no
closed form, no singularity subtraction: nothing here is shared with the product's element or
with the Rust test's sinh-substitution reference. Panels are split at l = 0 (the weight's kink)
and at the foot of the perpendicular; break points are handed to QUADPACK near the foot.

Run by hand (needs scipy); not part of the gate. Paste the printed table into the test.
"""
import math
import numpy as np
from scipy.integrate import quad
from scipy.special import ellipkm1

K = 2.0 * math.pi * 14.0e6 / 299792458.0

ANCHORS = [
    # name, obs point, L, a, w
    ("A1 self",              (0.0, 0.0, 0.0),    1.0,   1e-3, (0.0, 1.0, 0.5)),
    ("A2 self, thin",        (0.0, 0.0, 0.0),    1.0,   1e-4, (0.2, 1.0, 0.9)),
    ("A3 adjacent, unequal", (0.0, 0.0, 0.456),  0.9,   1e-3, (0.2, 1.0, 0.9)),
    ("A4 tip, thick",        (0.0, 0.0, 0.5),    1.0,   1e-2, (0.5, 1.0, 0.0)),
    ("A5 far, half support", (0.0, 0.0, 10.0),   1.0,   1e-3, (0.0, 0.0, 0.5)),
    ("A6 off axis",          (0.03, 0.04, 0.2),  1.0,   1e-3, (0.2, 1.0, 0.9)),
    ("A7 30 m, short piece", (0.0, 0.0, 30.0),   0.012, 1e-3, (0.2, 1.0, 0.9)),
]

PHI = (np.arange(128) + 0.5) * math.pi / 128


def kernel(d, a, imag):
    d = max(d, 1e-14 * a)  # log-singular: the point itself carries nothing
    q = d * d + 4 * a * a
    r = np.sqrt(d * d + 4 * a * a * np.sin(PHI / 2) ** 2)
    if imag:
        return -float(np.mean(np.sin(K * r) / r))
    return 2 / (math.pi * math.sqrt(q)) * ellipkm1(d * d / q) - float(np.mean(2 * np.sin(K * r / 2) ** 2 / r))


def anchor(obs, L, a, w):
    h = L / 2.0
    ax = obs[2]
    p2 = obs[0] ** 2 + obs[1] ** 2
    b = math.sqrt(p2 + a * a)
    # No ring from two radii off the piece's line (FND-547); no anchor lies between.
    assert p2 == 0 or p2 >= 4 * a * a
    a = a if p2 == 0 else 0.0
    cuts = sorted({-h, 0.0, h} | ({ax} if -h < ax < h else set()))
    re = im = 0.0
    for l0, l1 in zip(cuts[:-1], cuts[1:]):
        left = 0.5 * (l0 + l1) < 0.0
        beta = (w[1] - w[0]) / h if left else (w[2] - w[1]) / h

        def f(l, imag):
            return (w[1] + beta * l) * kernel(math.sqrt(p2 + (l - ax) ** 2), a, imag)

        pts = sorted(x for x in (ax + s * b * m for s in (-1, 1) for m in [10.0**e for e in range(-12, 0)] + [1, 4, 16, 64, 256, 1024, 4096])
                     if l0 < x < l1) or None
        re += quad(f, l0, l1, args=(False,), points=pts, epsabs=1e-15, epsrel=1e-13, limit=5000)[0]
        im += quad(f, l0, l1, args=(True,), points=pts, epsabs=1e-15, epsrel=1e-13, limit=5000)[0]
    return re, im

if __name__ == "__main__":
    print(f"k = {K!r}")
    for name, obs, L, a, w in ANCHORS:
        re, im = anchor(obs, L, a, w)
        print(f"{name:22s} obs={obs} L={L} a={a} w={w}: {re:.15e} {im:+.15e}j")
