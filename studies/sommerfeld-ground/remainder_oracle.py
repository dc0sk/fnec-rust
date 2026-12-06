#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Independent quadrature of the remainder integrals (FND-366).

`sommerfeld::remainder_integrals` integrates

    six[i] = ∫ (λ/kz0) e^{−j kz0 d} c_i(λ) J_n(λρ) dλ,   c_5 = (R_TM − K)·(λ/k0)²,  n = 0,

with a trapezoid rule, subtracting the large-λ tail c∞·j·e^{−λd}·J_n inside the
integrand and adding it back in closed form. This script integrates six[5] directly
with scipy's adaptive quadrature instead — no tail split — on its own variables
u = kz0/k0 (propagating) and v = abs(kz0)/k0 (evanescent), with break points at
multiples of the grazing width abs(δ) = 1/√abs(εc), so the turn of R_TM there is
resolved, and truncated where e^{−k0·v·d} = e^{−60}. It shares no code with the
Rust: the value it prints is what `remainder_integrals(ρ, d)[5]` must return, and
the unit test `the_vertical_remainder_integral_matches_an_independent_quadrature`
carries these constants.

Run: python3 studies/sommerfeld-ground/remainder_oracle.py
Output: one line per (σ, ρ, d) with the constant the test carries.
"""
import numpy as np
from scipy import integrate, special

C0 = 299792458.0
EPS0 = 8.8541878128e-12


def eps_c(f, er, sig):
    return er - 1j * sig / (2 * np.pi * f * EPS0)


def six5(rho, d, f, er, sig):
    """six[5], integrated directly: no tail is subtracted, so nothing is added back."""
    k0 = 2 * np.pi * f / C0
    eps = eps_c(f, er, sig)
    K = (eps - 1) / (eps + 1)
    dl = 1 / np.sqrt(abs(eps))

    def sq(z):
        s = np.sqrt(z + 0j)
        return -s if s.imag > 0 else s

    def rtm(kz0, lam):
        kz1 = sq(k0 * k0 * eps - lam * lam)
        return (eps * kz0 - kz1) / (eps * kz0 + kz1)

    def fp(u):  # propagating, kz0 = k0 u, (λ/kz0) dλ = −k0 du (orientation absorbed)
        lam = k0 * np.sqrt(1 - u * u)
        return k0 * np.exp(-1j * k0 * u * d) * (rtm(k0 * u, lam) - K) * (1 - u * u) * special.j0(lam * rho)

    def fe(v):  # evanescent, kz0 = −j k0 v, (λ/kz0) dλ = j k0 dv
        lam = k0 * np.sqrt(1 + v * v)
        return 1j * k0 * np.exp(-k0 * v * d) * (rtm(-1j * k0 * v, lam) - K) * (1 + v * v) * special.j0(lam * rho)

    def q(fn, a, b, pts):
        pts = sorted(p for p in pts if a < p < b)
        kw = dict(points=pts, limit=2000, epsabs=1e-13, epsrel=1e-11)
        return integrate.quad(lambda x: fn(x).real, a, b, **kw)[0] + 1j * integrate.quad(
            lambda x: fn(x).imag, a, b, **kw
        )[0]

    pts = [dl * m for m in (1e-2, 1e-1, 1, 10, 100)]
    vmax = 60 / (k0 * d)
    return q(fp, 0, 1, pts) + q(fe, 0, vmax, pts + [1, 10])


# (σ, ρ, d) at 29.9 MHz over εr 13 — the points of the unit test.
POINTS = [
    (1e7, 0.0, 1.457),
    (1e7, 2.4536, 2.5206),
    (1e3, 0.0, 3.5836),
    (1e2, 2.4536, 2.5206),
    (5.0, 0.0, 1.457),
    (0.005, 0.0, 1.457),
]

if __name__ == "__main__":
    for sig, rho, d in POINTS:
        v = six5(rho, d, 29.9e6, 13.0, sig)
        print(f"σ {sig:g}  ρ {rho}  d {d}:  {v.real:+.6e} {v.imag:+.6e}j")
