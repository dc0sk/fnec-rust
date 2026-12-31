#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""What a ground adds to an antenna's impedance, from plane waves (FND-579, FND-585).

A reference for the ground's part of Z where nec2c's `GN 2` is none. By reciprocity

    Z(ground) - Z(free space) = -Int E_refl[J_ground] . J_free dl / (I_ground I_free),

exact for the currents of the two solves, the I at the feed. E_refl is the plane-wave
spectrum of J_ground, each wave reflected by Fresnel's coefficient for its polarisation,
over the travelling waves (k_rho = k sin t) and the evanescent ones (k_rho = k cosh u); both
substitutions take the 1/k_z out. No Sommerfeld table, no asymptotic form, no code of
either program: it tests the ground, NOT the currents, which it takes from the program.

Usage: python3 plane_wave_reference.py [--fnec PATH] [--refine 9] [--nec2c] deck.nec ...
Decks: straight GW wires above ground, each with its own tag, one EX 0 feed, one frequency,
`GN 2 0 0 0 eps sigma` or `GN 1` (the control); anything else is refused. The currents run on
the wires' axes, so a wire a few radii up is not covered. The sum is made twice, the second
time on twice the points, and the change printed: on a wire under about 0.02 wl it is not
small, and the row is worth no more than it. --nec2c asks nec2c for its own share, under its
own currents.
Needs numpy. Runs on the processor only. Nothing is asserted.
"""
import argparse
import os
import re
import subprocess
import tempfile

import numpy as np

C = 299792458.0
MU = 4e-7 * np.pi
EPS = 1 / (MU * C * C)


def read_deck(path, refine):
    """(wires, feed, MHz, ground) with every wire on `refine` times its segments (odd)."""
    wires, feed, mhz, ground = [], None, None, "none"
    with open(path) as f:
        cards = [re.split(r"[ ,\t]+", line.strip()) for line in f]
    for c in cards:
        if c[0] == "GW":
            v = [float(x) for x in c[3:10]]
            if any(w[0] == c[1] for w in wires):
                raise SystemExit(f"{path}: tag {c[1]} is on two wires")
            wires.append((c[1], int(c[2]) * refine, np.array(v[:3]), np.array(v[3:6]), v[6]))
        elif c[0] == "EX":
            if c[1] != "0" or feed:
                raise SystemExit(f"{path}: one EX 0 feed only")
            feed = (c[2], (int(c[3]) - 1) * refine + (refine + 1) // 2)
        elif c[0] == "FR":
            if mhz or int(c[2]) > 1:
                raise SystemExit(f"{path}: one frequency only")
            mhz = float(c[5])
        elif c[0] == "GN":
            if ground != "none" or c[1] not in ("1", "2") or any(float(x) for x in c[2:5] + c[7:]):
                raise SystemExit(f"{path}: one GN 1 or plain GN 2 card only")
            ground = None if c[1] == "1" else (float(c[5]), float(c[6]))
        elif c[0] not in ("CM", "CE", "GE", "XQ", "EN", ""):
            raise SystemExit(f"{path}: card {c[0]} is not covered")
    if not wires or not feed or not mhz or ground == "none":
        raise SystemExit(f"{path}: needs GW, EX, FR and GN 1 or GN 2")
    if feed[0] not in [w[0] for w in wires]:
        raise SystemExit(f"{path}: no wire has the feed's tag {feed[0]}")
    if min(min(w[2][2], w[3][2]) for w in wires) <= 0:
        raise SystemExit(f"{path}: a wire at or under the ground")
    return wires, feed, mhz, ground


def deck_text(wires, feed, mhz, gn):
    gw = "".join(
        f"GW {t} {n} {' '.join(repr(float(x)) for x in (*a, *b))} {r}\n" for t, n, a, b, r in wires
    )
    return (
        f"CM x\nCE\n{gw}GE 0\n{gn}EX 0 {feed[0]} {feed[1]} 0 1 0\n"
        f"FR 0 1 0 0 {mhz} 0\nXQ\nEN\n"
    )


def solve(program, text, segments):
    """(Z, the current of every segment) by fnec at `program`, or by nec2c."""
    with tempfile.TemporaryDirectory() as d:
        with open(os.path.join(d, "d.nec"), "w") as f:
            f.write(text)
        nec = program == "nec2c"
        # nec2c stops on a long path, so both run in the directory.
        cmd = [program, "-i", "d.nec", "-o", "d.out"] if nec else [program, "--exec", "cpu", "d.nec"]
        run = subprocess.run(cmd, cwd=d, check=True, capture_output=True, text=True, timeout=600)
        out = run.stdout
        if not nec and "\nGN 2" in text and "gsolver=sommerfeld-applied " not in run.stderr:
            raise SystemExit("fnec did not solve this deck with the surface wave")
        if nec:
            with open(os.path.join(d, "d.out")) as f:
                out = f.read()
    table, z, cur = None, None, []
    for line in out.splitlines():
        f = line.split()
        if "ANTENNA INPUT PARAMETERS" in line or line == "FEEDPOINTS":
            table = "feed"
        elif "CURRENTS AND LOCATION" in line or line == "CURRENTS":
            table = "currents"
        elif not f or not f[0].isdigit():
            continue
        elif table == "feed" and z is None:
            z = complex(float(f[6]), float(f[7]))
        elif table == "currents" and len(cur) < segments:
            cur.append(complex(*(float(x) for x in (f[6:8] if nec else f[2:4]))))
    if z is None or len(cur) != segments:
        raise SystemExit(f"{program}: {len(cur)} of {segments} currents, Z {z}")
    return z, np.array(cur)


def moments(wires, cur):
    """Three Gauss points a segment and J dl at each, the current constant on a segment."""
    x, w = np.polynomial.legendre.leggauss(3)
    points, jdl, k = [], [], 0
    for _, n, a, b, _ in wires:
        step = (b - a) / n
        mid = a + (np.arange(n)[:, None, None] + 0.5 + x[None, :, None] / 2) * step
        points.append(mid.reshape(-1, 3))
        jdl.append((cur[k : k + n, None, None] * (w[None, :, None] / 2) * step).reshape(-1, 3))
        k += n
    return np.vstack(points), np.vstack(jdl)


def ground_share(wires, i_ground, i_free, feed, mhz, ground, nt=200, nu=200, nphi=128):
    """Z(ground) - Z(free space). Inside, time goes as exp(-iwt): conjugate in and out."""
    omega = 2e6 * np.pi * mhz
    k = omega / C
    p, jg = moments(wires, np.conj(i_ground))
    _, jf = moments(wires, np.conj(i_free))
    x, w = np.polynomial.legendre.leggauss(nt)
    t, wt = (x + 1) * np.pi / 4, w * np.pi / 4
    x, w = np.polynomial.legendre.leggauss(nu)
    top = np.arcsinh(20 / (k * p[:, 2].min()))  # exp(-2 k_z h) is exp(-40) there
    u, wu = (x + 1) * top / 2, w * top / 2
    kr = np.r_[k * np.sin(t), k * np.cosh(u)]
    kz = np.r_[k * np.cos(t) + 0j, 1j * k * np.sinh(u)]
    weight = np.r_[k * np.sin(t) * wt + 0j, k * np.cosh(u) * wu / 1j]  # k_rho dk_rho / k_z
    if ground is None:
        te, tm = -np.ones_like(kz), np.ones_like(kz)
    else:
        er = ground[0] + 1j * ground[1] / (omega * EPS)
        k2 = np.sqrt(er * k * k - kr**2 + 0j)
        te, tm = (kz - k2) / (kz + k2), (er * kz - k2) / (er * kz + k2)
    total = 0
    for phi in (np.arange(nphi) + 0.5) * 2 * np.pi / nphi:
        c, s = np.cos(phi), np.sin(phi)
        along, up = np.outer(kr, p[:, 0] * c + p[:, 1] * s), np.outer(kz, p[:, 2])
        g = np.exp(-1j * (along - up)) @ jg
        f = np.exp(1j * (along + up)) @ jf
        cross = (s * g[:, 0] - c * g[:, 1]) * (s * f[:, 0] - c * f[:, 1])
        plane = kz * (c * g[:, 0] + s * g[:, 1]) + kr * g[:, 2]
        plane = plane * (-kz * (c * f[:, 0] + s * f[:, 1]) + kr * f[:, 2]) / k**2
        total += np.sum(weight * (te * cross + tm * plane))
    total *= 2 * np.pi / nphi * omega * MU / (8 * np.pi**2)
    return np.conj(total / np.conj(i_ground[feed] * i_free[feed]))


def longest_image(wires, mhz):
    ends = [e for w in wires for e in (w[2], w[3])]
    return max(np.linalg.norm(a - b * [1, 1, -1]) for a in ends for b in ends) * mhz * 1e6 / C


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--fnec", default="fnec")
    ap.add_argument("--refine", type=int, default=9, help="odd; every wire's segments times this")
    ap.add_argument("--nec2c", action="store_true")
    ap.add_argument("decks", nargs="+")
    args = ap.parse_args()
    if args.refine % 2 == 0:
        raise SystemExit("--refine must be odd: the feed's segment keeps its middle")
    fnec = os.path.abspath(args.fnec) if os.sep in args.fnec else args.fnec
    for path in args.decks:
        wires, feed, mhz, ground = read_deck(path, args.refine)
        before = 0
        for w in wires:
            if w[0] == feed[0]:
                break
            before += w[1]
        gn = "GN 1\n" if ground is None else f"GN 2 0 0 0 {ground[0]} {ground[1]}\n"
        print(f"{os.path.basename(path)}: longest distance to an image {longest_image(wires, mhz):.3f} wl")
        for program in [fnec] + (["nec2c"] if args.nec2c else []):
            n = sum(w[1] for w in wires)
            zg, ig = solve(program, deck_text(wires, feed, mhz, gn), n)
            zf, i0 = solve(program, deck_text(wires, feed, mhz, ""), n)
            at = (wires, ig, i0, before + feed[1] - 1, mhz, ground)
            ref, coarse = ground_share(*at, nt=400, nu=400, nphi=256), ground_share(*at)
            own = zg - zf
            print(
                f"  {os.path.basename(program):6s} plane waves {ref:.3f} (sum moved {abs(ref - coarse):.4f})"
                f"  its own {own:.3f}  off {abs(own - ref):.3f} ohm"
            )


if __name__ == "__main__":
    main()
