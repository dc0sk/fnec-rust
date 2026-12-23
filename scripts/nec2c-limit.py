#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""nec2c's extrapolated limit Z∞ and its uncertainty u for each pre-registered family (FND-504).

    scripts/nec2c-limit.py plan  [--families F5,F12]
    scripts/nec2c-limit.py run   [--families F5,F12] [--jobs 4] [--keep DIR] [--budget-core-s 25000]
                                 [--max-run-core-s 1800]
    scripts/nec2c-limit.py check

The families are `apps/nec-cli/tests/data/hallen-gate/families.json`; the result is
`limits.json` beside it. `--families-file` and `--limits` name another pair: the
development families' (DR and DL, in `../hallen-dev/`; PR 8 spec sec. 8.4, 17) is kept
apart from the gate's. A deck path is relative to the gate's directory in either.

A family fed at several sources names the one its impedance is read at, `"source":
{"tag": T}`: nec2c must then print one feedpoint row per EX card, and the row of that
source, by tag and absolute segment, is read. Without the name, a deck with two
feedpoint rows is refused.

A family's `observable` is `z`; `i-centre`, the current on a straight wire's centre
segment; or `i-segment`, the current on the segment `"observe": {"tag": T, "seg": J}`
names on the family's own deck (DW-v, a bent wire under a plane wave; fine-mesh families
only). On a mesh S times finer that is segment S·J − (S − 1)/2, the same point of the
wire, and the row nec2c prints has to be on that tag and at that point.

A `run` over some of the families leaves the other entries as they are. An entry with
a `provenance` of its own was run apart; one without has the file's.

Each family is one antenna at one frequency. `run` meshes it
on a ladder of segment counts (a uniform template at N, or `nec2c-fine-mesh.py` at
odd S), runs nec2c on every point, and fits Z(N) by three models (M1 = Z∞ + a/N,
M2 = Z∞ + a/N + b/N², Mp = Z∞ + a·N^−p on a fixed grid of p) over four windows
(all, lowest dropped, highest dropped, upper half), R and X separately. Z∞ is the
midpoint of the M2 and Mp estimates per component; u is the diagonal of the box
spanned by all of them, M1 included. This is `an3.py`/`refs.py` of Run 3
(2026-12-18), in the standard library only.

Refused, naming the family and the point: a ladder under 8 points or under a factor
10 unless the family is marked `short` (then at least 6, and flagged); a point whose
any wire is at segment/radius <= 8 (<= 2 on the extended kernel); a nec2c run that
exits non-zero, prints anything at all, times out, or whose echo (segment count,
frequency, kernel, loading, ground) differs from the deck; an impedance whose three
readings disagree; a regenerated Run 3 point that differs from the legacy one.

`check` needs no nec2c: it refits every family from its stored points and compares
with what is stored, checks `families.json` and the decks against `limits.json`,
re-evaluates the Run 3 pins and the monopole control.

Exit: 0 clean; 1 a refusal or a mismatch; 2 nec2c or an input file missing; 3 a
control failed (`limits.json` is still written, with the failure recorded).
"""

from __future__ import annotations

import argparse
import datetime
import hashlib
import importlib.util
import json
import math
import os
import shutil
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
DATA = ROOT / "apps/nec-cli/tests/data/hallen-gate"
FINE_MESH = HERE / "nec2c-fine-mesh.py"
SERIES = HERE / "nec2c-converged-series.py"

# Run 3: 40 runs, sum of N^3 = 1.28e10, 4 min 43 s at 4 at once. A bound, not a
# forecast: the first full run here (2026-12-20, 246 runs, estimate 19 078 core-s)
# took 29.8 s at 4 at once. It prices F15U's top point (3111 segments) at 2650
# core-s, over the 1800 s per-run default, so that run passes --max-run-core-s 3000.
CORE_S_PER_N3 = 8.8e-8
GN2_FACTOR = 3.0
TIMEOUT_S = 1800
MAX_JOBS = 4
P_GRID = [0.05 + 0.005 * k for k in range(391)]
TOL_CHECK = 1e-9
TOL_LEGACY = 1e-3
THIN_LIMIT, EK_LIMIT = 8.0, 2.0
CARDS = {"CM", "CE", "GW", "GE", "GN", "EK", "EX", "LD", "FR", "XQ", "EN"}
ENV_LINES = {
    None: "FREE SPACE",
    1: "PERFECT GROUND",
    2: "FINITE GROUND - SOMMERFELD SOLUTION",
    0: "FINITE GROUND - REFLECTION COEFFICIENT APPROXIMATION",
}


class Refusal(Exception):
    """A refusal: exit 1, the message names what was refused."""


class Missing(Exception):
    """nec2c or an input file is missing: exit 2."""


def _load_series():
    # nec2c-converged-series.py has a main guard: its `adapt` and `impedances` are
    # reused. nec2c-fine-mesh.py runs at import and is called as a subprocess.
    spec = importlib.util.spec_from_file_location("n2c_series", SERIES)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


series = _load_series()


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def sha256_file(p: Path) -> str:
    return sha256_bytes(p.read_bytes())


def read_json(p: Path):
    if not p.is_file():
        raise Missing(f"{p} is missing")
    return json.loads(p.read_text())


# --------------------------------------------------------------------------
# Decks


def deck_cards(text: str):
    return [l.split() for l in text.split("\n") if l.split()]


def wires(text: str):
    out = []
    for f in deck_cards(text):
        if f[0] == "GW":
            a, b, r = tuple(map(float, f[3:6])), tuple(map(float, f[6:9])), float(f[9])
            out.append((int(f[2]), a, b, r))
    return out


def seg_ratio(n, a, b, r):
    return math.dist(a, b) / n / r


def min_ratio(text: str) -> float:
    return min(seg_ratio(*w) for w in wires(text))


def corner_ratio(ws):
    """Smallest segment/radius on a wire whose end meets another at an angle
    (as `nec2c-receive-series.py` computes it, at the deck's own mesh)."""
    def unit(a, b):
        d = [b[i] - a[i] for i in range(3)]
        n = sum(x * x for x in d) ** 0.5
        return [x / n for x in d]

    worst = None
    for i, (n, a, b, r) in enumerate(ws):
        u = unit(a, b)
        for j, (_, c, d, _) in enumerate(ws):
            if i == j:
                continue
            v = unit(c, d)
            meets = any(sum((p[k] - q[k]) ** 2 for k in range(3)) < 1e-12 for p in (a, b) for q in (c, d))
            collinear = abs(abs(sum(u[k] * v[k] for k in range(3))) - 1) < 1e-9
            if meets and not collinear:
                ratio = seg_ratio(n, a, b, r)
                worst = ratio if worst is None else min(worst, ratio)
    return worst


def check_ratio(text: str, ek: bool, label: str) -> float:
    """Every wire's segment/radius must exceed 8 (2 on the extended kernel)."""
    limit = EK_LIMIT if ek else THIN_LIMIT
    for k, w in enumerate(wires(text), 1):
        ratio = seg_ratio(*w)
        if not ratio > limit:
            raise Refusal(f"{label}: wire {k} at segment/radius {ratio:.3f}, not above {limit:g} "
                          f"({'EK' if ek else 'thin kernel'})")
    return min_ratio(text)


def validate_deck(text: str, label: str):
    lines = [l for l in text.split("\n") if l.strip()]
    if len(lines) < 4 or not lines[0].startswith("CM ") or lines[1] != "CE":
        raise Refusal(f"{label}: a family deck starts `CM <text>` then `CE`")
    if len(lines[0]) - 3 > 72:
        raise Refusal(f"{label}: the CM text is {len(lines[0]) - 3} characters, at most 72 (nec2c aborts on a long one)")
    if lines[-2:] != ["XQ", "EN"]:
        raise Refusal(f"{label}: a family deck ends `XQ`, `EN`")
    for f in deck_cards(text):
        if f[0] not in CARDS:
            raise Refusal(f"{label}: card {f[0]} is not accepted here")


def named_source(text: str, source: dict | None):
    """A several-source family's read source: how many EX cards the deck has, and the
    tag and absolute segment of the one on `source`'s tag. None without a name."""
    if source is None:
        return None
    cards = deck_cards(text)
    ex = [f for f in cards if f[0] == "EX"]
    mine = [f for f in ex if int(f[2]) == source["tag"]]
    if any(f[1] != "0" for f in ex) or len(mine) != 1:
        raise Refusal(f"source tag {source['tag']}: {len(mine)} of the {len(ex)} EX cards, one EX 0 is required")
    before = 0
    for f in cards:
        if f[0] == "GW":
            if int(f[1]) == source["tag"]:
                return {"rows": len(ex), "tag": source["tag"], "abs_seg": before + int(mine[0][3])}
            before += int(f[2])
    raise Refusal(f"source tag {source['tag']}: no such GW")


def named_segment(text: str, observe: dict | None):
    """An observed segment (`tag`, `seg` of this deck) with its absolute number and its
    midpoint in wavelengths, as nec2c's current table prints them. None without a name."""
    if observe is None:
        return None
    cards = deck_cards(text)
    wavelength = 299.792458 / float(next(f for f in cards if f[0] == "FR")[5])
    before = 0
    for f in cards:
        if f[0] != "GW":
            continue
        n = int(f[2])
        if int(f[1]) == observe["tag"]:
            j = observe["seg"]
            if not 1 <= j <= n:
                raise Refusal(f"observed segment {j} of tag {f[1]}: the wire has {n}")
            a, b = tuple(map(float, f[3:6])), tuple(map(float, f[6:9]))
            at = [(p + (q - p) * (j - 0.5) / n) / wavelength for p, q in zip(a, b)]
            return {"tag": observe["tag"], "seg": j, "abs_seg": before + j, "at": at}
        before += n
    raise Refusal(f"observed segment on tag {observe['tag']}: no such GW")


def observed_at(fam: dict, s: int) -> dict | None:
    """The observed segment of a fine-mesh family on its mesh S times finer."""
    if fam["observable"] != "i-segment":
        return None
    if fam["kind"] != "fine-mesh":
        raise Refusal(f"{fam['id']}: i-segment is read on a fine-mesh family only")
    o = fam["observe"]
    return {"tag": o["tag"], "seg": s * o["seg"] - (s - 1) // 2}


def expectation(text: str, ek: bool, observable: str, source: dict | None = None, observe: dict | None = None):
    cards = deck_cards(text)
    fr = [f for f in cards if f[0] == "FR"]
    gn = [f for f in cards if f[0] == "GN"]
    return {
        "segments": sum(int(f[2]) for f in cards if f[0] == "GW"),
        "frequency": float(fr[0][5]),
        "ek": ek,
        "loaded": any(f[0] == "LD" for f in cards),
        "env": ENV_LINES[int(gn[0][1]) if gn else None],
        "observable": observable,
        "source": named_source(text, source),
        "observe": named_segment(text, observe),
    }


# --------------------------------------------------------------------------
# Families, ladders and points


def ladder_flags(ladder, short, label: str):
    """The ladder rule (spec sec. 4.4). Returns the flags; raises a Refusal."""
    pts = len(ladder)
    span = max(ladder) / min(ladder) if pts else 0.0
    few, narrow = pts < 8, span < 10.0
    if not short:
        if few or narrow:
            raise Refusal(f"{label}: ladder of {pts} points over {span:.3f}: at least 8 over a factor 10, "
                          "or the family must be marked short")
        return []
    if not (few or narrow):
        raise Refusal(f"{label}: marked short but its ladder has {pts} points over {span:.3f} (a stale marking)")
    if pts < 6:
        raise Refusal(f"{label}: short ladder of {pts} points; at least 6")
    return ["SHORT-LADDER(" + ",".join(w for w, b in (("points", few), ("span", narrow)) if b) + ")"]


def ladder_segments(fam: dict) -> list:
    """What a stored ladder's key counts: S on a fine mesh, else the deck's segments, N
    on every GW of the template."""
    if fam["kind"] != "uniform":
        return fam["ladder"]
    counts = [f[2] for f in deck_cards((DATA / fam["deck"]).read_text()) if f[0] == "GW"]
    if any(c != "{N}" for c in counts):
        raise Refusal(f"{fam['id']}: a uniform family has {{N}} segments on every GW, got {counts}")
    return [len(counts) * n for n in fam["ladder"]]


def point_deck(fam: dict, value: int, ek: bool, scratch: Path) -> str:
    """The nec2c input for one ladder point, adapted as the corpus captures are."""
    base = (DATA / fam["deck"]).read_text()
    label = f"{fam['id']} {'S' if fam['kind'] != 'uniform' else 'N'}={value}"
    if fam["kind"] == "uniform":
        text = base.replace("{N}", str(value))
        if fam["feed"] == "centre":
            if value % 2 == 0:
                raise Refusal(f"{label}: a centre feed needs an odd N")
            text = text.replace("{K}", str((value + 1) // 2))
        elif fam["feed"] == "first":
            text = text.replace("{K}", "1")
        if "{" in text:
            raise Refusal(f"{label}: a token is left in the deck")
        return series.adapt(text, ek)
    # fine-mesh (and F17's diagnostic): adapt first, so an EK base is meshed on its own limit
    adapted = scratch / f"b{os.getpid()}_{fam['id']}_{value}_{int(ek)}.nec"
    adapted.write_text(series.adapt(base, ek))
    r = subprocess.run([sys.executable, str(FINE_MESH), str(adapted), str(value)], capture_output=True, text=True)
    adapted.unlink()
    if r.returncode:
        raise Refusal(f"{label}: nec2c-fine-mesh.py: {r.stderr.strip()}")
    return r.stdout if r.stdout.endswith("\n") else r.stdout + "\n"


def plan_family(fam: dict, scratch: Path):
    """Every run the family needs: (fid, part, value, ek, deck text, expectation)."""
    fid, kind = fam["id"], fam["kind"]
    if kind == "alias":
        return [], []
    validate_deck((DATA / fam["deck"]).read_text(), fid)
    parts = []
    if kind == "none":
        parts.append(("diagnostic", fam["diagnostic"]["ladder"], True))
        flags = []
    else:
        flags = ladder_flags(fam["ladder"], fam["short"], fid)
        parts.append(("thin", fam["ladder"], False))
        if fam.get("ek_ladder"):
            ladder_flags(fam["ek_ladder"], None, f"{fid} EK ladder")
            parts.append(("ek", fam["ek_ladder"], True))
    runs = []
    for part, ladder, ek in parts:
        for v in ladder:
            text = point_deck(fam, v, ek, scratch)
            label = f"{fid} {part} {'N' if kind == 'uniform' else 'S'}={v}"
            check_ratio(text, ek, label)
            runs.append((fid, part, v, ek, text,
                         expectation(text, ek, fam["observable"], fam.get("source"), observed_at(fam, v))))
    return runs, flags


def est_core_s(text: str) -> float:
    exp = expectation(text, False, "z")
    gn2 = exp["env"] == ENV_LINES[2]
    return CORE_S_PER_N3 * exp["segments"] ** 3 * (GN2_FACTOR if gn2 else 1.0)


# --------------------------------------------------------------------------
# Reading nec2c's output


def _section(lines, title):
    return [i for i, l in enumerate(lines) if title in l]


def read_impedance(text: str, label: str, source: dict | None = None) -> complex:
    """Z read three ways; any disagreement refuses (spec sec. 5.2). `source` is
    `named_source`'s: the row to read among several."""
    lines = text.split("\n")
    heads = _section(lines, "ANTENNA INPUT PARAMETERS")
    if not heads:
        raise Refusal(f"{label}: no ANTENNA INPUT PARAMETERS block")
    rows = series.impedances(text)
    want = source["rows"] if source else 1
    if len(heads) != 1 or len(rows) != want:
        raise Refusal(f"{label}: {len(rows)} feedpoint rows in {len(heads)} blocks; exactly "
                      f"{'one' if want == 1 else want} is required")
    table = [l.split() for l in lines[heads[0] + 3:heads[0] + 3 + want]]
    k = 0
    if source:
        hits = [i for i, f in enumerate(table) if f[:2] == [str(source["tag"]), str(source["abs_seg"])]]
        if len(hits) != 1:
            raise Refusal(f"{label}: {len(hits)} feedpoint rows on tag {source['tag']} "
                          f"segment {source['abs_seg']}; exactly one is required")
        k = hits[0]
    za = complex(*rows[k])
    f = table[k]
    zb = complex(float(f[6]), float(f[7]))
    v, i = complex(float(f[2]), float(f[3])), complex(float(f[4]), float(f[5]))
    if za != zb:
        raise Refusal(f"{label}: impedance read A {za} differs from read B {zb}")
    if i == 0 or abs(za - v / i) > 2e-4 * abs(za):
        raise Refusal(f"{label}: impedance {za} is not V/I = {v / i if i else 'inf'} (read A against C)")
    return za


def read_current(text: str, seg: int, label: str, tag: int = 1, at: list | None = None) -> complex:
    """I on segment `seg` (nec2c's absolute number) of tag `tag`, read two ways
    (spec sec. 5.3). The row must be on `tag` at z = 0, the wire's centre, or at the
    point `at` (wavelengths), to the four decimals nec2c prints."""
    lines = text.split("\n")
    heads = _section(lines, "CURRENTS AND LOCATION")
    if not heads:
        raise Refusal(f"{label}: no CURRENTS AND LOCATION table")
    found = None
    for l in lines[heads[-1]:]:
        f = l.split()
        if len(f) == 10 and f[0].isdigit() and f[1].isdigit() and int(f[0]) == seg:
            found = f
            break
        if "POWER BUDGET" in l:
            break
    if found is None:
        raise Refusal(f"{label}: no current row for segment {seg}")
    if at is not None:
        if found[1] != str(tag) or any(abs(float(p) - q) > 1.01e-4 for p, q in zip(found[2:5], at)):
            raise Refusal(f"{label}: segment {seg} is tag {found[1]} at {found[2:5]} wavelengths, "
                          f"not tag {tag} at {[round(q, 4) for q in at]}")
    elif found[1] != str(tag) or found[4] not in ("0.0000", "-0.0000"):
        raise Refusal(f"{label}: segment {seg} is tag {found[1]} at z = {found[4]}, not the wire's centre")
    ia = complex(float(found[6]), float(found[7]))
    ib = float(found[8]) * complex(math.cos(math.radians(float(found[9]))), math.sin(math.radians(float(found[9]))))
    if abs(ia - ib) > 2e-4 * abs(ia):
        raise Refusal(f"{label}: current {ia} is not magnitude/phase {ib} (read A against B)")
    return ia


def check_echo(text: str, exp: dict, label: str):
    """nec2c's echo must be the request (spec sec. 5.1)."""
    lines = text.split("\n")
    segs = [l for l in lines if "TOTAL SEGMENTS USED:" in l]
    if len(segs) != 1 or int(segs[0].split("TOTAL SEGMENTS USED:")[1].split()[0]) != exp["segments"]:
        raise Refusal(f"{label}: echo {segs!r}, expected {exp['segments']} segments")
    freqs = [l for l in lines if "FREQUENCY :" in l]
    if len(freqs) != 1:
        raise Refusal(f"{label}: {len(freqs)} FREQUENCY lines, expected one")
    f = float(freqs[0].split("FREQUENCY :")[1].split()[0])
    if abs(f - exp["frequency"]) > 5e-5 * exp["frequency"]:
        raise Refusal(f"{label}: echo frequency {f} MHz, deck {exp['frequency']}")
    kernel = any("THE EXTENDED THIN WIRE KERNEL WILL BE USED" in l for l in lines)
    if kernel != exp["ek"]:
        raise Refusal(f"{label}: extended kernel {'echoed' if kernel else 'not echoed'}, {'asked' if exp['ek'] else 'not asked'}")
    unloaded = any("THIS STRUCTURE IS NOT LOADED" in l for l in lines)
    if unloaded == exp["loaded"]:
        raise Refusal(f"{label}: loading echo ({'NOT LOADED' if unloaded else 'loaded'}) differs from the deck")
    envs = _section(lines, "ANTENNA ENVIRONMENT")
    if len(envs) != 1 or lines[envs[0] + 1].strip() != exp["env"]:
        got = lines[envs[0] + 1].strip() if len(envs) == 1 else f"{len(envs)} blocks"
        raise Refusal(f"{label}: environment {got!r}, expected {exp['env']!r}")


def parse_point(text: str, exp: dict, label: str) -> complex:
    check_echo(text, exp, label)
    if exp["observable"] == "i-centre":
        return read_current(text, (exp["segments"] + 1) // 2, label)
    if exp["observable"] == "i-segment":
        o = exp["observe"]
        return read_current(text, o["abs_seg"], label, o["tag"], o["at"])
    return read_impedance(text, label, exp["source"])


def run_point(run, scratch: Path, k: int, keep: Path | None) -> dict:
    """One nec2c run in `scratch`, short names (nec2c aborts on a long path)."""
    fid, part, v, ek, text, exp = run
    label = f"{fid} {part} point {v}"
    inp, out = f"m{k}.nec", f"m{k}.out"
    (scratch / inp).write_text(text)
    t0 = time.monotonic()
    try:
        r = subprocess.run(["nec2c", "-i", inp, "-o", out], cwd=scratch, capture_output=True, timeout=TIMEOUT_S)
    except subprocess.TimeoutExpired:
        raise Refusal(f"{label}: nec2c timed out after {TIMEOUT_S} s")
    except FileNotFoundError:
        raise Missing("nec2c is not on PATH")
    wall = time.monotonic() - t0
    if r.returncode != 0:
        raise Refusal(f"{label}: nec2c exit {r.returncode}: {r.stderr.decode(errors='replace').strip()[-300:]}")
    if r.stdout or r.stderr:
        raise Refusal(f"{label}: nec2c printed on a good run: {(r.stdout + r.stderr).decode(errors='replace').strip()[-300:]!r}")
    if not (scratch / out).is_file():
        raise Refusal(f"{label}: nec2c wrote no output")
    report = (scratch / out).read_bytes()
    if keep is not None:
        stem = f"{fid}_{part}_{v:04d}"
        shutil.copy(scratch / inp, keep / f"{stem}.nec")
        shutil.copy(scratch / out, keep / f"{stem}.out")
    value = parse_point(report.decode(errors="replace"), exp, label)
    ws = wires(text)
    cr = corner_ratio(ws)
    return {"n": exp["segments"], "s": None, "segments": exp["segments"], "value": [value.real, value.imag],
            "min_ratio": round(min_ratio(text), 4), "corner_ratio": None if cr is None else round(cr, 4),
            "in_sha256": sha256_bytes(text.encode()), "out_sha256": sha256_bytes(report), "wall_s": round(wall, 3)}


# --------------------------------------------------------------------------
# Estimators


def lsq(cols, y):
    """Least squares by the normal equations; returns (coefficients, rms residual)."""
    m = len(cols)
    a = [[sum(ci * cj for ci, cj in zip(cols[i], cols[j])) for j in range(m)] for i in range(m)]
    b = [sum(ci * yi for ci, yi in zip(cols[i], y)) for i in range(m)]
    for c in range(m):
        piv = max(range(c, m), key=lambda r: abs(a[r][c]))
        a[c], a[piv], b[c], b[piv] = a[piv], a[c], b[piv], b[c]
        for r in range(c + 1, m):
            f = a[r][c] / a[c][c]
            for k in range(c, m):
                a[r][k] -= f * a[c][k]
            b[r] -= f * b[c]
    x = [0.0] * m
    for c in range(m - 1, -1, -1):
        x[c] = (b[c] - sum(a[c][k] * x[k] for k in range(c + 1, m))) / a[c][c]
    res = [yi - sum(x[i] * cols[i][j] for i in range(m)) for j, yi in enumerate(y)]
    return x, math.sqrt(sum(r * r for r in res) / len(res))


def fit_power(ns, y, p):
    """Mp at a fixed p: (Z∞, rms). Columns scaled by the window's lowest N."""
    n0 = ns[0]
    co, rms = lsq([[1.0] * len(ns), [(n0 / n) ** p for n in ns]], y)
    return co[0], rms


def fit(ns, y, model):
    """(Z∞, rms, p, k) for one model on one window; k is Mp's grid index."""
    n0 = ns[0]
    ones, inv = [1.0] * len(ns), [n0 / n for n in ns]
    if model == "M1":
        co, rms = lsq([ones, inv], y)
        return co[0], rms, 1.0, None
    if model == "M2":
        co, rms = lsq([ones, inv, [t * t for t in inv]], y)
        return co[0], rms, None, None
    best = None
    for k, p in enumerate(P_GRID):
        zi, rms = fit_power(ns, y, p)
        if best is None or rms < best[1]:
            best = (zi, rms, p, k)
    return best


def windows(n):
    return {"all": (0, n), "drop-lo": (1, n), "drop-hi": (0, n - 1), "upper-half": (n // 2, n)}


def estimate(points):
    """points: [(n, re, im)]. Returns the estimate block of spec sec. 5.4."""
    pts = sorted(points)
    ns = [float(p[0]) for p in pts]
    est, edge = {"R": [], "X": []}, False
    for comp, col in (("R", 1), ("X", 2)):
        y = [float(p[col]) for p in pts]
        for model in ("M1", "M2", "Mp"):
            for w, (lo, hi) in windows(len(pts)).items():
                if hi - lo < 4:
                    continue
                zi, rms, p, k = fit(ns[lo:hi], y[lo:hi], model)
                if k is not None and k in (0, len(P_GRID) - 1):
                    edge = True
                est[comp].append({"model": model, "window": w, "limit": zi, "rms": rms, "p": p})
    centre, box = [], {}
    for comp in ("R", "X"):
        mid = [e["limit"] for e in est[comp] if e["model"] in ("M2", "Mp")]
        allv = [e["limit"] for e in est[comp]]
        centre.append((max(mid) + min(mid)) / 2)
        box[comp] = [min(allv), max(allv)]
    u = math.hypot(box["R"][1] - box["R"][0], box["X"][1] - box["X"][0])
    top = complex(pts[-1][1], pts[-1][2])
    z = complex(*centre)
    quantum = [10.0 ** (math.floor(math.log10(abs(c))) - 4) if c else None for c in (top.real, top.imag)]
    return {"estimates": est, "limit": centre, "box": box, "u": u, "top_distance": abs(z - top),
            "quantum": quantum, "mp_edge": edge, "count": len(est["R"])}


def fit_block(ladder, observable):
    """The stored fit of a ladder: estimates, limit, box, u, g or u_rel, flags."""
    e = estimate([(p["n"], p["value"][0], p["value"][1]) for p in ladder])
    block = {"estimates": e["estimates"], "limit": e["limit"], "box": e["box"], "u": e["u"],
             "top_distance": e["top_distance"], "quantum": e["quantum"]}
    if observable == "z":
        block["g"] = 2 * e["u"] / e["limit"][0]
    else:
        block["u_rel"] = e["u"] / abs(complex(*e["limit"]))
    block["mp_edge"] = e["mp_edge"]
    return block


def ek_agrees(thin: dict, ek: dict) -> bool:
    """Spec sec. 4.4: shared points within u_thin/2, limits within u_thin + u_ek."""
    tv = {p["n"]: complex(*p["value"]) for p in thin["ladder"]}
    for p in ek["ladder"]:
        if p["n"] in tv and abs(complex(*p["value"]) - tv[p["n"]]) > thin["u"] / 2:
            return False
    return abs(complex(*ek["limit"]) - complex(*thin["limit"])) <= thin["u"] + ek["u"]


def monopole(z12, u12, z1, u1) -> dict:
    """Spec sec. 7.2: Z∞(F12) against Z∞(F1)/2 within u(F12) + u(F1)/2."""
    lhs = abs(complex(*z12) - complex(*z1) / 2)
    tolerance = u12 + u1 / 2
    return {"lhs": lhs, "tolerance": tolerance, "u_f12": u12, "u_f1": u1, "pass": lhs <= tolerance}


def family_entry(fam: dict, flags: list, thin: list | None, ek: list | None, diag: list | None) -> dict:
    fid = fam["id"]
    entry = {"title": fam["title"], "gate": fam.get("gate", True)}
    if fam["kind"] == "alias":
        entry.update(status="alias", alias_of=fam["alias_of"], flags=[])
        return entry
    entry["deck_sha256"] = sha256_file(DATA / fam["deck"])
    if fam["kind"] == "none":
        entry.update(status="no-limit", reason=fam["no_limit_reason"], flags=[],
                     diagnostic={"kernel": fam["diagnostic"]["kernel"], "ladder": diag})
        return entry
    tb = fit_block(thin, fam["observable"])
    flags = list(flags)
    if tb.pop("mp_edge"):
        flags.append("MP-EDGE")
    entry.update(observable=fam["observable"], unit="ohm" if fam["observable"] == "z" else "ampere",
                 kernel="thin", adopted="thin", ladder=thin)
    entry.update(tb)
    if ek is not None:
        eb = fit_block(ek, fam["observable"])
        eb_flags = ["MP-EDGE"] if eb.pop("mp_edge") else []
        eb = dict(kernel="extended", ladder=ek, flags=eb_flags, **eb)
        eb["ek_agrees"] = ek_agrees(entry, eb)
        entry["ek"] = eb
        flags.append("EK")
    else:
        entry["ek"] = None
    entry["flags"] = flags
    entry["status"] = status_of(flags)
    if fam.get("legacy"):
        entry["legacy"] = {"key": fam["legacy"], "points_equal": True}
    entry["estimate_count"] = len(entry["estimates"]["R"])
    return entry


def status_of(flags) -> str:
    if "MP-EDGE" in flags or "MONOPOLE-CONTROL" in flags:
        return "unsettled"
    if any(f.startswith("SHORT-LADDER") for f in flags):
        return "short"
    return "settled"


def apply_controls(limits: dict) -> bool:
    """Recompute the monopole control from the stored limits; True when it passes."""
    fams = limits["families"]
    f1, f12 = fams.get("F1"), fams.get("F12")
    if not (f1 and f12 and "limit" in f1 and "limit" in f12):
        limits.setdefault("controls", {})["monopole"] = None
        return True
    c = monopole(f12["limit"], f12["u"], f1["limit"], f1["u"])
    limits.setdefault("controls", {})["monopole"] = c
    flags = [f for f in f12["flags"] if f != "MONOPOLE-CONTROL"]
    if not c["pass"]:
        flags.append("MONOPOLE-CONTROL")
    f12["flags"] = flags
    f12["status"] = status_of(flags)
    return c["pass"]


# --------------------------------------------------------------------------
# Provenance


def provenance(families_file: Path, decks: list) -> dict:
    v = subprocess.run(["nec2c", "-v"], capture_output=True, text=True)
    pkg = subprocess.run(["rpm", "-q", "nec2c"], capture_output=True, text=True) if shutil.which("rpm") else None
    head = subprocess.run(["git", "-C", str(ROOT), "rev-parse", "HEAD"], capture_output=True, text=True)
    paths = [str(Path(__file__).resolve().relative_to(ROOT)), str(FINE_MESH.relative_to(ROOT)),
             str(SERIES.relative_to(ROOT)), str(DATA.relative_to(ROOT) / "families.json"),
             str(DATA.relative_to(ROOT) / "families"),
             *(os.path.relpath(p, ROOT) for p in (families_file, *decks))]
    dirty = subprocess.run(["git", "-C", str(ROOT), "status", "--porcelain", "--", *paths],
                           capture_output=True, text=True)
    return {
        "nec2c_v": (v.stdout + v.stderr).strip(),
        "nec2c_package": pkg.stdout.strip() if pkg and pkg.returncode == 0 else None,
        "script_commit": head.stdout.strip() if head.returncode == 0 else None,
        "script_dirty": bool(dirty.stdout.strip()) if dirty.returncode == 0 else None,
        "script_sha256": sha256_file(Path(__file__).resolve()),
        "fine_mesh_sha256": sha256_file(FINE_MESH),
        "generated_utc": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    }


# --------------------------------------------------------------------------
# Modes


def load_families(path: Path) -> list:
    doc = read_json(path)
    fams = doc["families"]
    for f in fams:
        if f["kind"] not in ("alias",) and not (DATA / f["deck"]).is_file():
            raise Missing(f"{f['id']}: deck {f['deck']} is missing")
    return fams


def select(fams, names):
    if not names:
        return fams, True
    want = names.split(",")
    ids = {f["id"] for f in fams}
    unknown = [w for w in want if w not in ids]
    if unknown:
        raise Refusal(f"unknown families: {unknown}")
    return [f for f in fams if f["id"] in want], set(want) == ids


def cmd_plan(args):
    fams, _ = select(load_families(args.families_file), args.families)
    total = 0.0
    with tempfile.TemporaryDirectory(prefix="n2c") as tmp:
        for fam in fams:
            runs, flags = plan_family(fam, Path(tmp))
            if fam["kind"] == "alias":
                print(f"{fam['id']:5s} alias of {fam['alias_of']}: no runs")
            for fid, part, v, ek, text, exp in runs:
                c = est_core_s(text)
                total += c
                unit = "N" if fam["kind"] == "uniform" else "S"
                print(f"{fid:5s} {part:10s} {unit}={v:5d} segments={exp['segments']:5d} "
                      f"min D/a={min_ratio(text):8.3f} est={c:9.1f} core-s {' '.join(flags)}")
    print(f"total estimate {total:.0f} core-s ({total / MAX_JOBS / 60:.1f} min at {MAX_JOBS} at once)")
    return 0


def cmd_run(args):
    if args.jobs < 1 or args.jobs > MAX_JOBS:
        raise Refusal(f"--jobs {args.jobs}: 1 to {MAX_JOBS}")
    keep = None
    if args.keep:
        keep = Path(args.keep).resolve()
        if keep == Path("/tmp") or Path("/tmp") in keep.parents:
            raise Refusal(f"--keep {args.keep}: not under /tmp (a tmpfs)")
    if shutil.which("nec2c") is None:
        raise Missing("nec2c is not on PATH")
    for p in (FINE_MESH, SERIES):
        if not p.is_file():
            raise Missing(f"{p} is missing")
    fams, whole = select(load_families(args.families_file), args.families)
    if keep is not None:
        keep.mkdir(parents=True, exist_ok=True)
    legacy = read_json(args.legacy_file)["families"]
    with tempfile.TemporaryDirectory(prefix="n2c") as tmp:
        scratch = Path(tmp)
        planned, flags = [], {}
        for fam in fams:
            runs, fl = plan_family(fam, scratch)
            planned += runs
            flags[fam["id"]] = fl
        costs = [est_core_s(r[4]) for r in planned]
        if sum(costs) > args.budget_core_s:
            raise Refusal(f"estimated {sum(costs):.0f} core-s exceeds --budget-core-s {args.budget_core_s}")
        worst = max(range(len(costs)), key=costs.__getitem__, default=None)
        if worst is not None and costs[worst] > args.max_run_core_s:
            r = planned[worst]
            raise Refusal(f"{r[0]} {r[1]} point {r[2]}: estimated {costs[worst]:.0f} core-s, "
                          f"over --max-run-core-s {args.max_run_core_s}")
        t0 = time.monotonic()
        with ThreadPoolExecutor(args.jobs) as ex:
            futs = [ex.submit(run_point, r, scratch, k, keep) for k, r in enumerate(planned)]
        results, errors, missing = {}, {}, None
        for r, f in zip(planned, futs):
            try:
                pt = f.result()
            except Refusal as e:
                errors.setdefault(r[0], []).append(str(e))
                continue
            except Missing as e:
                missing = e
                continue
            fam = next(x for x in fams if x["id"] == r[0])
            if fam["kind"] != "uniform":
                pt["s"] = r[2]
            results.setdefault((r[0], r[1]), []).append(pt)
        wall = time.monotonic() - t0
    if missing:
        raise missing
    print(f"nec2c: {len(planned)} runs, {wall:.1f} s wall at {args.jobs} at once", file=sys.stderr)
    prov = provenance(args.families_file, [DATA / f["deck"] for f in fams if f["kind"] != "alias"])
    path = args.limits
    limits = json.loads(path.read_text()) if path.is_file() else {"schema": 1, "families": {}}
    for fam in fams:
        fid = fam["id"]
        if fid in errors:
            continue
        thin = sorted(results.get((fid, "thin"), []), key=lambda p: p["n"])
        if fam.get("legacy"):
            pts = {p[0]: [p[1], p[2]] for p in legacy[fam["legacy"]]["pts"]}
            for p in thin:
                if pts.get(p["n"]) != p["value"]:
                    errors.setdefault(fid, []).append(
                        f"{fid} thin point {p['n']}: {p['value']} differs from Run 3's {pts.get(p['n'])}")
            if sorted(pts) != [p["n"] for p in thin]:
                errors.setdefault(fid, []).append(f"{fid}: ladder {[p['n'] for p in thin]} is not Run 3's {sorted(pts)}")
            if fid in errors:
                continue
        ek = sorted(results.get((fid, "ek"), []), key=lambda p: p["n"]) if fam.get("ek_ladder") else None
        diag = sorted(results.get((fid, "diagnostic"), []), key=lambda p: p["n"]) if fam["kind"] == "none" else None
        entry = family_entry(fam, flags[fid], thin, ek, diag)
        entry["provenance"] = prov
        limits["families"][fid] = entry
    if whole and not errors:
        limits["provenance"] = prov
        for e in limits["families"].values():
            e.pop("provenance", None)
    order = [f["id"] for f in load_families(args.families_file)]
    limits["families"] = {k: limits["families"][k] for k in order if k in limits["families"]}
    limits = {"schema": 1, **({"provenance": limits["provenance"]} if "provenance" in limits else {}),
              "families": limits["families"], "controls": limits.get("controls", {})}
    passed = apply_controls(limits)
    path.write_text(json.dumps(limits, indent=1) + "\n")
    for fid, msgs in errors.items():
        for m in msgs:
            print(f"nec2c-limit: refused: {m}", file=sys.stderr)
    summary(limits)
    if errors:
        return 1
    if not passed:
        print("nec2c-limit: the monopole control failed; F12 is unsettled", file=sys.stderr)
        return 3
    return 0


def summary(limits):
    for fid, e in limits["families"].items():
        if "limit" in e:
            z = complex(*e["limit"])
            n = [p["n"] for p in e["ladder"]]
            print(f"{fid:5s} {e['status']:9s} limit {z.real:.6g}{z.imag:+.6g}j u={e['u']:.6g} "
                  f"points={len(n)} span={max(n) / min(n):.3f} flags={e['flags']}")
        else:
            print(f"{fid:5s} {e['status']}")
    c = limits.get("controls", {}).get("monopole")
    if c:
        print(f"monopole control: lhs={c['lhs']:.6f} tolerance={c['tolerance']:.6f} pass={c['pass']}")


def close(a, b, tol=TOL_CHECK) -> bool:
    if isinstance(a, dict) and isinstance(b, dict):
        return a.keys() == b.keys() and all(close(a[k], b[k], tol) for k in a)
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(close(x, y, tol) for x, y in zip(a, b))
    if isinstance(a, bool) or isinstance(b, bool) or a is None or b is None or isinstance(a, str):
        return a == b
    return abs(a - b) <= tol


def check_legacy(legacy: dict) -> list:
    errs = []
    for key, d in legacy.items():
        e = estimate([tuple(p) for p in d["pts"]])
        if not close(e["limit"], d["limit"], TOL_LEGACY) or not close(e["u"], d["u"], TOL_LEGACY):
            errs.append(f"legacy {key}: refit {e['limit']} u {e['u']} against the pins {d['limit']} u {d['u']}")
        if e["count"] != d["estimates"]:
            errs.append(f"legacy {key}: {e['count']} estimates, pinned {d['estimates']}")
    return errs


def cmd_check(args):
    fams = load_families(args.families_file)
    limits = read_json(args.limits)
    legacy = read_json(args.legacy_file)["families"]
    errs = check_legacy(legacy)
    stored = limits["families"]
    # the control from the stored limits (each refit below must match them)
    recomputed = {"families": json.loads(json.dumps(stored)), "controls": {}}
    apply_controls(recomputed)
    control = recomputed["controls"].get("monopole")
    if not close(control, limits.get("controls", {}).get("monopole")):
        errs.append(f"monopole control: stored {limits.get('controls', {}).get('monopole')} against {control}")
    if [f["id"] for f in fams] != list(stored):
        errs.append(f"families.json ids {[f['id'] for f in fams]} against limits.json {list(stored)}")
    for fam in fams:
        fid = fam["id"]
        e = stored.get(fid)
        if e is None:
            continue
        try:
            if fam["kind"] == "alias":
                want = family_entry(fam, [], None, None, None)
                if e.get("status") != "alias" or e.get("alias_of") != want["alias_of"]:
                    errs.append(f"{fid}: alias entry {e} differs")
                continue
            if e.get("deck_sha256") != sha256_file(DATA / fam["deck"]):
                errs.append(f"{fid}: deck sha256 differs from limits.json")
            if fam["kind"] == "none":
                got = [p.get("s") for p in e["diagnostic"]["ladder"]]
                if got != fam["diagnostic"]["ladder"]:
                    errs.append(f"{fid}: diagnostic ladder {got} against {fam['diagnostic']['ladder']}")
                continue
            flags = ladder_flags(fam["ladder"], fam["short"], fid)
            key = "n" if fam["kind"] == "uniform" else "s"
            got = [p[key] for p in e["ladder"]]
            if got != ladder_segments(fam):
                errs.append(f"{fid}: ladder {got} against families.json {ladder_segments(fam)}")
                continue
            ek = None
            if fam.get("ek_ladder"):
                ladder_flags(fam["ek_ladder"], None, f"{fid} EK ladder")
                ek = (e.get("ek") or {}).get("ladder")
                if ek is None or [p[key] for p in ek] != fam["ek_ladder"]:
                    errs.append(f"{fid}: EK ladder against families.json {fam['ek_ladder']}")
                    continue
            elif e.get("ek") is not None:
                errs.append(f"{fid}: an EK block families.json does not ask for")
            want = family_entry(fam, flags, e["ladder"], ek, None)
            if fid == "F12" and control is not None and not control["pass"]:
                want["flags"] = want["flags"] + ["MONOPOLE-CONTROL"]
                want["status"] = status_of(want["flags"])
            for k in ("estimates", "limit", "box", "u", "g", "u_rel", "top_distance", "quantum", "flags",
                      "status", "observable", "unit", "kernel", "adopted", "legacy", "gate", "ek",
                      "estimate_count"):
                if not close(want.get(k), e.get(k)):
                    errs.append(f"{fid}: stored {k} is not its refit")
            if fam.get("legacy"):
                pts = {p[0]: [p[1], p[2]] for p in legacy[fam["legacy"]]["pts"]}
                if {p["n"]: p["value"] for p in e["ladder"]} != pts:
                    errs.append(f"{fid}: stored points are not Run 3's ({fam['legacy']})")
        except Refusal as x:
            errs.append(str(x))
    for m in errs:
        print(f"nec2c-limit check: {m}", file=sys.stderr)
    if errs:
        return 1
    print(f"nec2c-limit check: {len(stored)} families, legacy pins and the monopole control agree")
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("mode", choices=["plan", "run", "check"])
    ap.add_argument("--families", default=None, help="comma-separated ids (plan, run)")
    ap.add_argument("--jobs", type=int, default=MAX_JOBS)
    ap.add_argument("--keep", default=None, help="copy every nec2c input and output here (not under /tmp)")
    ap.add_argument("--budget-core-s", type=float, default=25000.0)
    ap.add_argument("--max-run-core-s", type=float, default=float(TIMEOUT_S))
    ap.add_argument("--families-file", type=Path, default=DATA / "families.json")
    ap.add_argument("--limits", type=Path, default=DATA / "limits.json")
    ap.add_argument("--legacy-file", type=Path, default=DATA / "legacy-run3.json")
    args = ap.parse_args(argv)
    try:
        return {"plan": cmd_plan, "run": cmd_run, "check": cmd_check}[args.mode](args)
    except Refusal as e:
        print(f"nec2c-limit: refused: {e}", file=sys.stderr)
        return 1
    except Missing as e:
        print(f"nec2c-limit: missing: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
