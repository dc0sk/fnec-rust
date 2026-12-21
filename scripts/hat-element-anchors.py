#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Anchor constants for the hat element's in-test reference (FND-504/505, PR 5).

Each anchor is  I = integral over the source piece of  w(l) * exp(-j k R) / R  dl,
  R = sqrt(|obs - (mid + l*dir)|^2 + a^2),  l in [-L/2, L/2],
  w linear from w[0] (l = -L/2) to w[1] (l = 0) and from w[1] to w[2] (l = +L/2),
with the source piece centred on the origin along +z, WITHOUT the cos(alpha) factor.

Method: QUADPACK (scipy.integrate.quad) on the kernel as written above. No substitution, no
closed form, no singularity subtraction: nothing here is shared with the product's element or
with the Rust test's sinh-substitution reference. Panels are split at l = 0 (the weight's kink)
and at the foot of the perpendicular; break points are handed to QUADPACK near the foot.

Run by hand (needs scipy); not part of the gate. Paste the printed table into the test.
"""
import math
from scipy.integrate import quad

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

def anchor(obs, L, a, w):
    h = L / 2.0
    ax = obs[2]
    p2 = obs[0] ** 2 + obs[1] ** 2
    b = math.sqrt(p2 + a * a)
    cuts = sorted({-h, 0.0, h} | ({ax} if -h < ax < h else set()))
    re = im = 0.0
    for l0, l1 in zip(cuts[:-1], cuts[1:]):
        left = 0.5 * (l0 + l1) < 0.0
        beta = (w[1] - w[0]) / h if left else (w[2] - w[1]) / h

        def f(l, imag):
            r = math.sqrt(p2 + (l - ax) ** 2 + a * a)
            v = (w[1] + beta * l) / r
            return -v * math.sin(K * r) if imag else v * math.cos(K * r)

        pts = sorted(x for x in (ax + s * b * m for s in (-1, 1) for m in (1, 4, 16, 64, 256, 1024, 4096))
                     if l0 < x < l1) or None
        re += quad(f, l0, l1, args=(False,), points=pts, epsabs=1e-16, epsrel=1e-14, limit=5000)[0]
        im += quad(f, l0, l1, args=(True,), points=pts, epsabs=1e-16, epsrel=1e-14, limit=5000)[0]
    return re, im

if __name__ == "__main__":
    print(f"k = {K!r}")
    for name, obs, L, a, w in ANCHORS:
        re, im = anchor(obs, L, a, w)
        print(f"{name:22s} obs={obs} L={L} a={a} w={w}: {re:.15e} {im:+.15e}j")
