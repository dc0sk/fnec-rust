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

`six_pre_add_back` integrates all six with the tail subtracted, the form the Rust
holds before its add-back, for ρ of a wavelength and more (FND-367): the constants
of `the_remainder_integrals_match_an_independent_quadrature_beyond_a_wavelength`.

Run: python3 studies/sommerfeld-ground/remainder_oracle.py
Output: one line per (σ, ρ, d) with the constant the test carries, then one line
per far point with the six.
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


# The c∞ tail of each integral: K, K, −Kε/(ε+1), −Kε/(ε+1), −jKε/(ε+1), Kε/(ε+1).
SIX_ORDER = [0, 2, 0, 2, 1, 0]


def six_pre_add_back(rho, d, f, er, sig):
    """All six remainder integrals as `remainder_integrals` holds them before the
    closed-form tail is added back: each integrand minus j·c∞·e^{−λd}·J_n, so the
    tail's oscillation out to λ ≈ 45/d is gone and ρ of a wavelength and more
    integrates on panels no longer than 1.5 rad of λρ (FND-367's far-ρ check).
    The propagating branch is taken in θ (u = cos θ) to tame the square-root end."""
    k0 = 2 * np.pi * f / C0
    eps = eps_c(f, er, sig)
    K = (eps - 1) / (eps + 1)
    ke = K * eps / (eps + 1)
    dl = 1 / np.sqrt(abs(eps))
    cinf = [K, K, -ke, -ke, -1j * ke, ke]

    def sq(z):
        s = np.sqrt(z + 0j)
        return -s if s.imag > 0 else s

    def coef(i, kz0, lam):
        kz1 = sq(k0 * k0 * eps - lam * lam)
        rte = (kz0 - kz1) / (kz0 + kz1) + K
        rtm = (eps * kz0 - kz1) / (eps * kz0 + kz1) - K
        p, q = kz0 / k0, lam / k0
        return [rte, rte, rtm * p * p, rtm * p * p, rtm * p * q, rtm * q * q][i]

    def panels(fn, a, b, pts):
        edges = sorted(set([a, b] + [p for p in pts if a < p < b]))
        tot = 0j
        for lo, hi in zip(edges[:-1], edges[1:]):
            n = max(1, int(np.ceil((hi - lo) * k0 * max(rho, d, 1e-9) / 1.5)))
            xs = np.linspace(lo, hi, n + 1)
            for x0, x1 in zip(xs[:-1], xs[1:]):
                kw = dict(limit=200, epsabs=1e-14, epsrel=1e-10)
                tot += integrate.quad(lambda x: fn(x).real, x0, x1, **kw)[0]
                tot += 1j * integrate.quad(lambda x: fn(x).imag, x0, x1, **kw)[0]
        return tot

    out = []
    for i in range(6):
        jn = lambda x, n=SIX_ORDER[i]: special.jv(n, x)

        def fth(th, i=i, jn=jn):  # propagating, u = cos θ
            u = np.cos(th)
            lam = k0 * np.sin(th)
            v = k0 * np.exp(-1j * k0 * u * d) * coef(i, k0 * u, lam)
            tail = 1j * np.exp(-lam * d) * cinf[i] * k0 * u / max(np.sin(th), 1e-300)
            return (v - tail) * jn(lam * rho) * np.sin(th)

        def fe(v, i=i, jn=jn):  # evanescent, v = abs(kz0)/k0
            lam = k0 * np.sqrt(1 + v * v)
            val = 1j * k0 * np.exp(-k0 * v * d) * coef(i, -1j * k0 * v, lam)
            tail = 1j * np.exp(-lam * d) * cinf[i] * k0 * v / np.sqrt(1 + v * v)
            return (val - tail) * jn(lam * rho)

        pts = [dl * m for m in (1e-2, 1e-1, 1, 10, 100)]
        out.append(panels(fth, 0, np.pi / 2, [np.pi / 2 - p for p in pts])
                   + panels(fe, 0, 60 / (k0 * d), pts + [1, 3, 10, 30, 100, 300]))
    return out


# FND-367: ρ of one and one and a half wavelengths at 29.9 MHz over εr 13 / 0.005,
# where nec2c's `GN 2` stops being a reference; (ρ, d).
FAR_POINTS = [(10.0265, 0.31), (10.0265, 1.2), (15.0398, 0.31), (15.0398, 1.2)]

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
    print("FND-367: the six before the tail is added back, εr 13 / 0.005, 29.9 MHz")
    for rho, d in FAR_POINTS:
        six = six_pre_add_back(rho, d, 29.9e6, 13.0, 0.005)
        print(f"ρ {rho}  d {d}:  " + ", ".join(f"({v.real:+.6e}, {v.imag:+.6e})" for v in six))
