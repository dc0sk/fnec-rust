#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""The Hallén gate's decks and nec2c's reading on each (FND-504/505, PR 3).

    scripts/hallen-gate-refs.py gen               # writes decks/ from rows.json and families/
    scripts/hallen-gate-refs.py run   [--jobs 4]  # nec2c on every deck, writes refs.json
    scripts/hallen-gate-refs.py run --new-only    # nec2c on the rows refs.json lacks, adds them
    scripts/hallen-gate-refs.py check             # no nec2c

Data under `apps/nec-cli/tests/data/hallen-gate/`, or the directory `--data` names:
`../hallen-dev/` holds the development families DR (PR 8b's acceptance), DL (printed
only; PR 8 spec sec. 8.4, 17) and PR 9's (DC-L, DG-a, DG-s, DG-f, DG-v, DW-a, DW-v, DB-2, DB-n;
PR 9 spec sec. 7, 15.10) and the junction work's (DJ-a, DJ-b, DJ-p, DJ-q, DJ-n, DQ-r, DQ, DS;
PR 9g), which are no gate rows. A family's deck path is relative to the gate's directory in either. `rows.json` is the
pre-registered row set; `families.json` and `families/` give each family's base
deck; `limits.json` (from `nec2c-limit.py`) its limit. `gen` writes one deck per
row: the uniform deck (U) first, every other variant a split of it, so a feed,
a load and an observed segment stay on the same physical segment:

    T(t)  each end segment as two one-segment GWs, tip Δ0/t (on F12 the B end only)
    O(t)  the same at the A end only
    E(m)  each end segment as one GW of m segments
    G     each end segment as three GWs of Δ0/9, 2Δ0/9, 6Δ0/9 from the tip

`run` regenerates every deck in memory and refuses if any differs from the
committed file, then runs nec2c (at most 4 at once, in a scratch directory with
short names; nec2c aborts on a long path) on the committed bytes and reads Z (or
F11's centre current, or the current on the segment a family's `observe` names) with
`nec2c-limit.py`'s own readers. A deck with any wire
at segment/radius not above 8 is NO-REFERENCE and is not run: a number there
would be read as a reference. F17 and DS have no limit. F10 (EX 4) takes its twin's
reading, because nec2c reads EX 4 as a Hertzian source at a point.

`run --new-only` leaves every stored row as it is and records its own provenance, with
the rows it added, under `added`. A family fed at several sources is read at the one
its `source` names (`nec2c-limit.py`).

`check` needs no nec2c: decks regenerate byte for byte, `decks/` holds exactly
the rows' decks, `refs.json` has exactly the rows with the decks' sha256, every
segment/radius verdict is recomputed, every F10 twin holds, every family named
exists in `limits.json`.

Exit: 0 clean; 1 a refusal or a mismatch; 2 nec2c or an input file missing.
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
LIMIT_SCRIPT = HERE / "nec2c-limit.py"
FINE_MESH = HERE / "nec2c-fine-mesh.py"
TIMEOUT_S = 120
MAX_JOBS = 4
TWIN_READ_TOL = 2e-4


def _load_limit():
    # nec2c-limit.py has a main guard: its readers are used, not copied.
    spec = importlib.util.spec_from_file_location("nec2c_limit", LIMIT_SCRIPT)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


lim = _load_limit()
Refusal, Missing = lim.Refusal, lim.Missing
THIN_LIMIT = lim.THIN_LIMIT

# The variants of one-wire families: code -> (kind, parameter).
VARIANTS = {"U": ("uniform", None), "T3": ("T", 3), "T9": ("T", 9), "T27": ("T", 27), "T100": ("T", 100),
            "O9": ("O", 9), "O27": ("O", 27), "E9": ("E", 9), "E27": ("E", 27), "G": ("G", None)}
MULTI_WIRE = {"F15L", "F15U", "F15Z", "F15V", "F16", "F17", "DL-a", "DL-b", "DR-a", "DR-b", "DC-L", "DG-v",
              "DW-v", "DJ-a", "DJ-b", "DJ-p", "DJ-q", "DJ-n", "DQ-r", "DQ", "DS"}
# Multi-wire T27: which GW end is split, (tag or "last", "A" or "B").
MULTI_SPLITS = {"F15L": [("last", "B")], "F15U": [("last", "B")], "F15Z": [("last", "B")],
                "F15V": [("last", "B")], "F17": [(1, "A"), (3, "B")]}
ONE_WIRE_FINE = {"F7", "F9a"}   # fine-mesh one-wire families: the mesh nN is S = N / 15
SEG_CARDS = {"EX", "LD"}


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def sha256_file(p: Path) -> str:
    return sha256_bytes(p.read_bytes())


def read_json(p: Path):
    if not p.is_file():
        raise Missing(f"{p} is missing")
    return json.loads(p.read_text())


def fmt(x: float) -> str:
    s = f"{x:.7f}"
    return "0.0000000" if s == "-0.0000000" else s


def mesh_value(mesh: str) -> int:
    return int(mesh[1:])


# --------------------------------------------------------------------------
# The uniform deck


def family_map(fams_doc) -> dict:
    return {f["id"]: f for f in fams_doc["families"]}


def uniform_deck(row: dict, fams: dict, scratch: Path) -> str:
    """The U deck of a row's family at its mesh, first line `CM FND-504 gate <id>`."""
    fid = row["family"]
    base_id = "F1" if fid == "F10" else fid
    fam = fams[base_id]
    m = mesh_value(row["mesh"])
    if fid in MULTI_WIRE:
        if not row["mesh"].startswith("s"):
            raise Refusal(f"{row['id']}: a multi-wire family's mesh is s<S>")
        text = fine(fam, m, scratch, row["id"])
    elif base_id in ONE_WIRE_FINE:
        if not row["mesh"].startswith("n") or m % 15:
            raise Refusal(f"{row['id']}: {base_id}'s mesh is n<15·S>")
        text = fine(fam, m // 15, scratch, row["id"])
    else:
        if not row["mesh"].startswith("n"):
            raise Refusal(f"{row['id']}: a one-wire family's mesh is n<N>")
        text = lim.point_deck(fam, m, False, scratch)
    if fid == "F10":
        out = []
        for line in text.split("\n"):
            f = line.split()
            if f and f[0] == "EX" and f[1] == "0":
                line = "EX 4" + line[4:]
            out.append(line)
        text = "\n".join(out)
    lines = text.split("\n")
    if not lines[0].startswith("CM "):
        raise Refusal(f"{row['id']}: the base deck does not start with CM")
    lines[0] = f"CM FND-504 gate {row['id']}"
    text = "\n".join(lines)
    if not text.endswith("\n"):
        text += "\n"
    cards = lim.deck_cards(text)
    if [c[0] for c in cards[-2:]] != ["XQ", "EN"]:
        raise Refusal(f"{row['id']}: the deck does not end XQ, EN")
    return text


def fine(fam: dict, s: int, scratch: Path, label: str) -> str:
    base = (DATA / fam["deck"]).read_text()
    if s == 1:
        return base
    src = scratch / f"b{s}.nec"
    src.write_text(base)
    r = subprocess.run([sys.executable, str(FINE_MESH), str(src), str(s)], capture_output=True, text=True)
    src.unlink()
    if r.returncode:
        raise Refusal(f"{label}: nec2c-fine-mesh.py: {r.stderr.strip()}")
    return r.stdout if r.stdout.endswith("\n") else r.stdout + "\n"


# --------------------------------------------------------------------------
# Splits


def point(a, b, s):
    length = math.dist(a, b)
    return tuple(a[i] + s * (b[i] - a[i]) / length for i in range(3))


def gw_line(tag, n, p, q, radius_token):
    return f"GW {tag} {n} " + " ".join(fmt(c) for c in (*p, *q)) + f" {radius_token}"


def one_wire_split(kind: str, t, n: int, a, b, grounded_a: bool):
    """[(segments, from, to)] in tag order, and the map of an old segment k to
    (new tag, new k), or None where k is on a split end."""
    L = math.dist(a, b)
    d0 = L / n
    P = lambda s: point(a, b, s)
    if n < 3:
        raise Refusal(f"a split needs N >= 3, got {n}")
    if kind == "T" and grounded_a:
        pieces = [(n - 1, P(0), P(L - d0)), (1, P(L - d0), P(L - d0 / t)), (1, P(L - d0 / t), P(L))]
        remap = lambda k: (1, k) if k < n else None
    elif grounded_a:
        raise Refusal(f"variant {kind} on a grounded end is not defined")
    elif kind == "T":
        pieces = [(1, P(0), P(d0 / t)), (1, P(d0 / t), P(d0)), (n - 2, P(d0), P(L - d0)),
                  (1, P(L - d0), P(L - d0 / t)), (1, P(L - d0 / t), P(L))]
        remap = lambda k: (3, k - 1) if 1 < k < n else None
    elif kind == "O":
        pieces = [(1, P(0), P(d0 / t)), (1, P(d0 / t), P(d0)), (n - 1, P(d0), P(L))]
        remap = lambda k: (3, k - 1) if k > 1 else None
    elif kind == "E":
        pieces = [(t, P(0), P(d0)), (n - 2, P(d0), P(L - d0)), (t, P(L - d0), P(L))]
        remap = lambda k: (2, k - 1) if 1 < k < n else None
    elif kind == "G":
        pieces = [(1, P(0), P(d0 / 9)), (1, P(d0 / 9), P(d0 / 3)), (1, P(d0 / 3), P(d0)),
                  (n - 2, P(d0), P(L - d0)),
                  (1, P(L - d0), P(L - d0 / 3)), (1, P(L - d0 / 3), P(L - d0 / 9)), (1, P(L - d0 / 9), P(L))]
        remap = lambda k: (4, k - 1) if 1 < k < n else None
    else:
        raise Refusal(f"unknown split {kind}")
    return pieces, remap


def remap_cards(cards_out: list, card: list, remap, new_tags: list, label: str, split_tag: int):
    """Rewrite one EX or LD card addressing `split_tag` through `remap`."""
    f = card
    if f[0] == "EX":
        if f[1] not in ("0", "4", "5"):
            cards_out.append(" ".join(f))   # a plane wave (EX 1-3) names no segment
            return
        if int(f[2]) != split_tag:
            cards_out.append(" ".join(f))
            return
        got = remap(int(f[3]))
        if got is None:
            raise Refusal(f"{label}: {' '.join(f)} addresses a split end segment")
        f = list(f)
        f[2], f[3] = str(got[0]), str(got[1])
        cards_out.append(" ".join(f))
        return
    # LD
    if int(f[2]) != split_tag:
        cards_out.append(" ".join(f))
        return
    k1, k2 = int(f[3]), int(f[4])
    if k1 == 0 and k2 == 0:
        for tag in new_tags:
            g = list(f)
            g[2] = str(tag)
            cards_out.append(" ".join(g))
        return
    if k1 != k2:
        raise Refusal(f"{label}: {' '.join(f)} is a load over a segment range")
    got = remap(k1)
    if got is None:
        raise Refusal(f"{label}: {' '.join(f)} addresses a split end segment")
    f = list(f)
    f[2], f[3], f[4] = str(got[0]), str(got[1]), str(got[1])
    cards_out.append(" ".join(f))


def split_one_wire(text: str, kind: str, t, label: str) -> tuple[str, dict]:
    """The split of a one-GW deck, and where its centre segment went (for F11)."""
    lines = text.rstrip("\n").split("\n")
    gw = [i for i, l in enumerate(lines) if l.split()[:1] == ["GW"]]
    if len(gw) != 1:
        raise Refusal(f"{label}: a one-wire split needs exactly one GW, found {len(gw)}")
    f = lines[gw[0]].split()
    tag, n = int(f[1]), int(f[2])
    if tag != 1:
        raise Refusal(f"{label}: the GW is tag {tag}, not 1")
    a, b, rtok = tuple(map(float, f[3:6])), tuple(map(float, f[6:9])), f[9]
    ge1 = any(l.split()[:2] == ["GE", "1"] for l in lines)
    grounded_a = ge1 and abs(a[2]) < 1e-12
    if ge1 and abs(b[2]) < 1e-12:
        raise Refusal(f"{label}: the B end is on the ground plane; only a grounded A end is defined")
    pieces, remap = one_wire_split(kind, t, n, a, b, grounded_a)
    new_tags = list(range(1, len(pieces) + 1))
    out = []
    for i, l in enumerate(lines):
        g = l.split()
        if i == gw[0]:
            for k, (segs, p, q) in enumerate(pieces, 1):
                out.append(gw_line(k, segs, p, q, rtok))
        elif g and g[0] in SEG_CARDS:
            remap_cards(out, g, remap, new_tags, label, 1)
        elif g and g[0] not in lim.CARDS:
            raise Refusal(f"{label}: card {g[0]} is not mapped by the splitter")
        else:
            out.append(l)
    centre = None
    if n % 2 == 1:
        c = remap((n + 1) // 2)
        if c is not None:
            centre = {"tag": c[0], "seg": c[1],
                      "abs_seg": sum(p[0] for p in pieces[:c[0] - 1]) + c[1]}
    return "\n".join(out) + "\n", {"centre": centre}


def split_multi_wire(text: str, splits, t: int, label: str) -> str:
    """T(t) on named GW ends of a multi-wire deck (spec sec. 3.2)."""
    lines = text.rstrip("\n").split("\n")
    gws = [(i, l.split()) for i, l in enumerate(lines) if l.split()[:1] == ["GW"]]
    tags = [int(f[1]) for _, f in gws]
    ends = [(tuple(map(float, f[3:6])), tuple(map(float, f[6:9]))) for _, f in gws]
    next_tag = max(tags) + 1
    replaced, extra, remaps = {}, [], {}
    for which, end in splits:
        tag = tags[-1] if which == "last" else which
        if tag not in tags:
            raise Refusal(f"{label}: no GW tag {tag}")
        gi = tags.index(tag)
        i, f = gws[gi]
        n = int(f[2])
        a, b = ends[gi]
        rtok = f[9]
        tip = a if end == "A" else b
        for gj, (c, d) in enumerate(ends):
            if gj != gi and (math.dist(tip, c) < 1e-6 or math.dist(tip, d) < 1e-6):
                raise Refusal(f"{label}: the {end} end of tag {tag} meets another wire")
        L = math.dist(a, b)
        d0 = L / n
        P = lambda s: point(a, b, s)
        if end == "B":
            replaced[i] = gw_line(tag, n - 1, P(0), P(L - d0), rtok)
            extra += [gw_line(next_tag, 1, P(L - d0), P(L - d0 / t), rtok),
                      gw_line(next_tag + 1, 1, P(L - d0 / t), P(L), rtok)]
            remaps[tag] = (lambda tag, n: (lambda k: (tag, k) if k < n else None))(tag, n)
        else:
            replaced[i] = gw_line(tag, n - 1, P(d0), P(L), rtok)
            extra += [gw_line(next_tag, 1, P(0), P(d0 / t), rtok),
                      gw_line(next_tag + 1, 1, P(d0 / t), P(d0), rtok)]
            remaps[tag] = (lambda tag: (lambda k: (tag, k - 1) if k > 1 else None))(tag)
        next_tag += 2
    last_gw = gws[-1][0]
    out = []
    for i, l in enumerate(lines):
        g = l.split()
        if i in replaced:
            out.append(replaced[i])
        elif g and g[0] in SEG_CARDS and int(g[2]) in remaps:
            if g[0] == "LD" and g[3] == "0" and g[4] == "0":
                raise Refusal(f"{label}: a whole-tag load on a split multi-wire GW is not mapped")
            remap_cards(out, g, remaps[int(g[2])], [], label, int(g[2]))
        elif g and g[0] not in lim.CARDS:
            raise Refusal(f"{label}: card {g[0]} is not mapped by the splitter")
        else:
            out.append(l)
        if i == last_gw:
            out += extra
    return "\n".join(out) + "\n"


def row_deck(row: dict, fams: dict, scratch: Path) -> tuple[str, dict]:
    """The deck text of a row and its facts (the centre segment, for F11)."""
    text = uniform_deck(row, fams, scratch)
    v = row["variant"]
    if v == "U":
        meta = {"centre": None}
        ws = lim.wires(text)
        if len(ws) == 1 and ws[0][0] % 2 == 1:
            c = (ws[0][0] + 1) // 2
            meta["centre"] = {"tag": 1, "seg": c, "abs_seg": c}
        return text, meta
    if row["family"] in MULTI_WIRE:
        if v != "T27":
            raise Refusal(f"{row['id']}: a multi-wire family has U and T27 only")
        return split_multi_wire(text, MULTI_SPLITS[row["family"]], 27, row["id"]), {"centre": None}
    if v not in VARIANTS:
        raise Refusal(f"{row['id']}: unknown variant {v}")
    kind, t = VARIANTS[v]
    return split_one_wire(text, kind, t, row["id"])


# --------------------------------------------------------------------------
# Rows


def load_rows(path: Path) -> list:
    doc = read_json(path)
    rows = doc["rows"]
    ids = [r["id"] for r in rows]
    if len(set(ids)) != len(ids):
        raise Refusal("rows.json: duplicate ids")
    for r in rows:
        base = f"{r['family']}.{r['variant']}.{r['mesh']}"
        if r["id"] not in (base, base + ".somm"):
            raise Refusal(f"rows.json: id {r['id']} is not <family>.<variant>.<mesh>")
        if r["deck"] != f"decks/{base}.nec":
            raise Refusal(f"rows.json: {r['id']}'s deck {r['deck']} is not decks/{base}.nec")
    return rows


def deck_rows(rows: list) -> dict:
    """One representative row per deck file (F14's Sommerfeld row shares its deck)."""
    out = {}
    for r in rows:
        out.setdefault(r["deck"], r)
    return out


def generate(rows: list, fams: dict) -> dict:
    """{deck path: (text, meta, row)} for every deck."""
    out = {}
    with tempfile.TemporaryDirectory(prefix="hgr") as tmp:
        for deck, row in deck_rows(rows).items():
            text, meta = row_deck(row, fams, Path(tmp))
            out[deck] = (text, meta, row)
    return out


def ratio_verdict(text: str):
    """(min segment/radius, its tag, the NO-REFERENCE reason or None). Strict, as
    `nec2c-limit.py`: a wire not above 8 has no valid nec2c reading."""
    worst = None
    for f in lim.deck_cards(text):
        if f[0] == "GW":
            a, b = tuple(map(float, f[3:6])), tuple(map(float, f[6:9]))
            ratio = lim.seg_ratio(int(f[2]), a, b, float(f[9]))
            if worst is None or ratio < worst[0]:
                worst = (ratio, int(f[1]))
    ratio, tag = worst
    reason = None if ratio > THIN_LIMIT else f"tag {tag} at {ratio:.2f} radii per segment"
    return ratio, tag, reason


def limit_family(row: dict) -> str:
    """The family whose limit judges the row: its own, but for F10's twins of F1, and for F12,
    whose own ladder feeds the wire at its foot and whose rows feed it in the middle of a
    first segment 0.77 or 0.36 m long (FND-591)."""
    if row["family"] == "F12":
        return f"F12h{mesh_value(row['mesh'])}"
    return "F1" if row["family"] == "F10" else row["family"]


# How far a row's wires, sources and loads may lie from its limit family's, in wavelengths.
# The feed of F12's rows was 0.018 off; no other row is more than 5e-6.
SAME_PLACE = 1e-4


def antenna_of(text: str, observe: dict | None = None) -> dict:
    """What a deck is an antenna of, whatever its mesh: the straight wires (pieces end to end
    along one line and of one radius are one), the frequency and ground cards, and where each
    source and load is, and the segment `observe` whose current is read. In wavelengths."""
    cards = lim.deck_cards(text)
    fr = next(f for f in cards if f[0] == "FR")
    wave = 299.792458 / float(fr[5])
    segs, runs = [], []

    def along(a, b, t):
        return tuple(x + (y - x) * t for x, y in zip(a, b))

    for f in cards:
        if f[0] != "GW":
            continue
        tag, n, a, b = int(f[1]), int(f[2]), *(tuple(float(x) / wave for x in f[i:i + 3]) for i in (3, 6))
        segs += [(tag, j + 1, along(a, b, j / n), along(a, b, (j + 1) / n)) for j in range(n)]
        runs.append((a, b, float(f[9]) / wave))

    def joined(p, q):
        """Two straight pieces of one kind as one, where they meet end to end on one line."""
        if p[2] != q[2]:
            return None
        for a, m in ((p[0], p[1]), (p[1], p[0])):
            for n, b in ((q[0], q[1]), (q[1], q[0])):
                straight = math.dist(a, m) + math.dist(m, b) - math.dist(a, b)
                if math.dist(m, n) < 1e-9 and straight < 1e-9:
                    return (a, b, p[2])
        return None

    def whole(pieces):
        """`pieces`, each `(end, end, kind)`, with every two that join made one."""
        for i, p in enumerate(pieces):
            for j in range(i + 1, len(pieces)):
                one = joined(p, pieces[j])
                if one:
                    return whole([one if k == i else q for k, q in enumerate(pieces) if k != j])
        return pieces

    def place(tag, first, last):
        last = last or first or len(segs)
        hit = [s for i, s in enumerate(segs) if (s[0] == tag and first <= s[1] <= last)
               or (tag == 0 and first <= i + 1 <= last)]
        a, b = hit[0][2], hit[-1][3]
        return a, b, along(a, b, 0.5)

    sources, loads, spread = [], [], []
    for f in cards:
        if f[0] == "EX" and f[1] in ("0", "4", "5"):
            sources.append((f[1], [float(x) for x in f[5:7]], [place(int(f[2]), int(f[3]), int(f[3]))[2]]))
        elif f[0] == "EX":
            sources.append((f[1], [float(x) for x in f[2:]], []))
        elif f[0] == "LD":
            a, b, mid = place(int(f[2]), int(f[3]), int(f[4]))
            if f[1] in ("0", "1", "4"):
                loads.append((f[1], [float(x) for x in f[5:]], [mid]))
            else:
                spread.append((a, b, (f[1], *map(float, f[5:]))))
    if len(sources) == 1 and sources[0][0] in ("0", "4", "5"):
        # An impedance is the same whatever drives it: F10's rows are F1's, fed by a current.
        sources = [("any", [], sources[0][2])]
    if observe is not None:
        sources.append(("read", [], [place(observe["tag"], observe["seg"], observe["seg"])[2]]))
    return {"wires": whole(runs), "spread loads": whole(spread), "FR": fr,
            "GN": [f for f in cards if f[0] in ("GN", "GE")], "sources": sources, "loads": loads, "wave": wave}


def antenna_differs(a: dict, b: dict) -> str | None:
    """What makes two decks two antennas, or None."""
    def near(p, q):
        return math.dist(p, q) <= SAME_PLACE

    if (a["FR"], a["GN"]) != (b["FR"], b["GN"]):
        return "the frequency or ground cards"
    for what in ("wires", "spread loads"):
        left = list(b[what])
        for p in a[what]:
            same = [q for q in left if p[2] == q[2]
                    and (near(p[0], q[0]) and near(p[1], q[1]) or near(p[0], q[1]) and near(p[1], q[0]))]
            if not same:
                return f"the {what}"
            left.remove(same[0])
        if left:
            return f"the {what}"
    for what in ("sources", "loads"):
        if len(a[what]) != len(b[what]):
            return f"the number of {what}"
        for p, q in zip(a[what], b[what]):
            if p[:2] != q[:2]:
                return f"a value of the {what}"
            far = [math.dist(x, y) for x, y in zip(p[2], q[2]) if not near(x, y)]
            if far:
                return f"the place of the {what}, by {max(far) * a['wave']:.3f} m"
    return None


def observed_in(row: dict, fam: dict, text: str, meta: dict) -> dict | None:
    """The segment of a row's deck whose current is read, for a receiving antenna."""
    if fam.get("observable") == "i-centre":
        return meta["centre"]
    if fam.get("observable") == "i-segment":
        named = lim.named_segment(text, lim.observed_at(fam, mesh_value(row["mesh"])))
        return {k: named[k] for k in ("tag", "seg")}
    return None


def place_errors(rows: list, gen: dict, fams: dict) -> list:
    """Every row is the antenna its limit is for: the same wires, sources and loads at the same
    places, at the coarsest point of the limit's ladder and at the finest. A segment number
    names another place on every mesh (FND-591)."""
    def read_at(fam, v, text):
        """The segment whose current a ladder point is read at, for a receiving antenna."""
        if fam["observable"] == "i-segment":
            return lim.observed_at(fam, v)
        if fam["observable"] != "i-centre":
            return None
        (n, *_), = lim.wires(text)
        return {"tag": int(next(f for f in lim.deck_cards(text) if f[0] == "GW")[1]), "seg": (n + 1) // 2}

    errs, known = [], {}
    with tempfile.TemporaryDirectory(prefix="hgp") as tmp:
        for r in rows:
            fam = fams[limit_family(r)]
            if fam["kind"] in ("alias", "none"):
                continue
            if fam["id"] not in known:
                ends = (min(fam["ladder"]), max(fam["ladder"]))
                decks = [(v, lim.point_deck(fam, v, False, Path(tmp))) for v in ends]
                known[fam["id"]] = [(v, antenna_of(t, read_at(fam, v, t))) for v, t in decks]
            text, meta, _ = gen[r["deck"]]
            mine = antenna_of(text, observed_in(r, fam, text, meta))
            for v, theirs in known[fam["id"]]:
                what = antenna_differs(mine, theirs)
                if what:
                    errs.append(f"{r['id']}: not the antenna of its limit {fam['id']} at ladder point {v}: {what}")
                    break
    return errs


def twin_of(row: dict):
    if row["family"] != "F10":
        return None
    return f"F1.{row['variant']}.{row['mesh']}"


def feed_of(text: str):
    for f in lim.deck_cards(text):
        if f[0] == "EX" and f[1] in ("0", "4", "5"):
            return {"tag": int(f[2]), "seg": int(f[3])}
    return None


def plan(rows: list, gen: dict, limits: dict, fams: dict) -> dict:
    """Per row: what refs.json records without nec2c."""
    out = {}
    for r in rows:
        text, meta, _ = gen[r["deck"]]
        lf = limit_family(r)
        if lf not in limits["families"]:
            raise Refusal(f"{r['id']}: family {lf} is not in limits.json")
        fam = limits["families"][lf]
        ratio, tag, reason = ratio_verdict(text)
        observable = fam.get("observable", "z")
        entry = {"family": r["family"], "limit_family": lf, "observable": observable,
                 "deck_sha256": sha256_bytes(text.encode()), "segments": lim.expectation(text, False, "z")["segments"],
                 "min_ratio": round(ratio, 4), "min_ratio_tag": tag}
        if observable == "i-centre":
            if meta["centre"] is None:
                raise Refusal(f"{r['id']}: no observed centre segment")
            entry["observe"] = meta["centre"]
        elif observable == "i-segment":
            at = lim.observed_at(fams[r["family"]], mesh_value(r["mesh"]))
            named = lim.named_segment(text, at)
            entry["observe"] = {k: named[k] for k in ("tag", "seg", "abs_seg")}
        else:
            entry["feed"] = feed_of(text)
            source = fams[r["family"]].get("source")
            if source is not None and entry["feed"]["tag"] != source["tag"]:
                raise Refusal(f"{r['id']}: the read source is tag {source['tag']} and the first EX card "
                              f"tag {entry['feed']['tag']}; fnec's report is read at the first")
        entry["nec2c"] = None
        entry["no_reference"] = None
        entry["twin"] = None
        if fam.get("status") == "no-limit":
            entry["no_reference"] = f"family {lf} has no limit"
        elif reason is not None:
            entry["no_reference"] = reason
        elif twin_of(r):
            entry["twin"] = twin_of(r)
        out[r["id"]] = entry
    return out


def check_twins(rows: list, gen: dict) -> list:
    errs = []
    ids = {r["id"]: r for r in rows}
    for r in rows:
        tw = twin_of(r)
        if tw is None:
            continue
        if tw not in ids:
            errs.append(f"{r['id']}: twin {tw} is not a row")
            continue
        mine = gen[r["deck"]][0].split("\n")
        theirs = gen[ids[tw]["deck"]][0].split("\n")
        errs += twin_errors(r["id"], mine, theirs)
    return errs


def twin_errors(rid: str, mine: list, theirs: list) -> list:
    """An F10 deck must be its twin with `EX 4` for `EX 0` and its own CM."""
    if len(mine) != len(theirs):
        return [f"{rid}: {len(mine)} lines, its twin {len(theirs)}"]
    errs = []
    for k, (a, b) in enumerate(zip(mine, theirs)):
        if k == 0:
            continue
        if a.split()[:2] == ["EX", "4"]:
            if "EX 0" + a[4:] != b:
                errs.append(f"{rid}: line {k + 1} {a!r} is not its twin's {b!r} with EX 4")
        elif a != b:
            errs.append(f"{rid}: line {k + 1} {a!r} differs from its twin's {b!r}")
    if not any(l.split()[:2] == ["EX", "4"] for l in mine):
        errs.append(f"{rid}: no EX 4 card")
    return errs


# --------------------------------------------------------------------------
# nec2c


def run_one(rid: str, text: bytes, observable: str, observe, scratch: Path, k: int, source=None):
    inp, out = f"m{k}.nec", f"m{k}.out"
    (scratch / inp).write_bytes(text)
    t0 = time.monotonic()
    try:
        r = subprocess.run(["nec2c", "-i", inp, "-o", out], cwd=scratch, capture_output=True, timeout=TIMEOUT_S)
    except subprocess.TimeoutExpired:
        raise Refusal(f"{rid}: nec2c timed out after {TIMEOUT_S} s")
    except FileNotFoundError:
        raise Missing("nec2c is not on PATH")
    wall = time.monotonic() - t0
    if r.returncode != 0:
        raise Refusal(f"{rid}: nec2c exit {r.returncode}: {r.stderr.decode(errors='replace').strip()[-300:]}")
    if r.stdout or r.stderr:
        raise Refusal(f"{rid}: nec2c printed on a good run: {(r.stdout + r.stderr).decode(errors='replace').strip()[-300:]!r}")
    if not (scratch / out).is_file():
        raise Refusal(f"{rid}: nec2c wrote no output")
    report = (scratch / out).read_bytes()
    (scratch / inp).unlink()
    (scratch / out).unlink()
    value = parse(rid, text.decode(), report.decode(errors="replace"), observable, observe, source)
    return {"value": [value.real, value.imag], "out_sha256": sha256_bytes(report), "wall_s": round(wall, 3)}


def parse(rid: str, deck: str, report: str, observable: str, observe, source=None) -> complex:
    exp = lim.expectation(deck, False, observable, source, observe if observable == "i-segment" else None)
    lim.check_echo(report, exp, rid)
    if observable == "i-centre":
        return lim.read_current(report, observe["abs_seg"], rid, observe["tag"])
    if observable == "i-segment":
        o = exp["observe"]
        return lim.read_current(report, o["abs_seg"], rid, o["tag"], o["at"])
    return lim.read_impedance(report, rid, exp["source"])


def provenance(data: Path, fams: dict) -> dict:
    v = subprocess.run(["nec2c", "-v"], capture_output=True, text=True)
    pkg = subprocess.run(["rpm", "-q", "nec2c"], capture_output=True, text=True) if shutil.which("rpm") else None
    head = subprocess.run(["git", "-C", str(ROOT), "rev-parse", "HEAD"], capture_output=True, text=True)
    decks = {DATA / f["deck"] for f in fams.values() if f.get("deck")}
    paths = [os.path.relpath(p, ROOT) for p in (Path(__file__).resolve(), LIMIT_SCRIPT, FINE_MESH,
                                                data / "rows.json", data / "families.json", DATA / "families",
                                                data / "limits.json", data / "decks", *sorted(decks))]
    dirty = subprocess.run(["git", "-C", str(ROOT), "status", "--porcelain", "--", *paths],
                           capture_output=True, text=True)
    return {
        "nec2c_v": (v.stdout + v.stderr).strip(),
        "nec2c_package": pkg.stdout.strip() if pkg and pkg.returncode == 0 else None,
        "script_commit": head.stdout.strip() if head.returncode == 0 else None,
        "script_dirty": bool(dirty.stdout.strip()) if dirty.returncode == 0 else None,
        "script_sha256": sha256_file(Path(__file__).resolve()),
        "limit_script_sha256": sha256_file(LIMIT_SCRIPT),
        "fine_mesh_sha256": sha256_file(FINE_MESH),
        "limits_sha256": sha256_file(data / "limits.json"),
        "generated_utc": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    }


# --------------------------------------------------------------------------
# Modes


def inputs(args):
    rows = load_rows(args.data / "rows.json")
    fams = family_map(read_json(args.data / "families.json"))
    limits = read_json(args.data / "limits.json")
    return rows, fams, limits


def cmd_gen(args):
    rows, fams, _ = inputs(args)
    gen = generate(rows, fams)
    d = args.data / "decks"
    d.mkdir(exist_ok=True)
    for deck, (text, _, _) in gen.items():
        (args.data / deck).write_text(text)
    print(f"hallen-gate-refs: wrote {len(gen)} decks for {len(rows)} rows")
    return 0


def compare_decks(gen: dict, data: Path) -> list:
    errs = []
    for deck, (text, _, _) in gen.items():
        p = data / deck
        if not p.is_file():
            errs.append(f"{deck} is missing")
        elif p.read_bytes() != text.encode():
            errs.append(f"{deck} differs from its regeneration")
    present = {f"decks/{p.name}" for p in (data / "decks").iterdir()} if (data / "decks").is_dir() else set()
    for extra in sorted(present - set(gen)):
        errs.append(f"{extra} is not a row's deck")
    return errs


def cmd_run(args):
    if args.jobs < 1 or args.jobs > MAX_JOBS:
        raise Refusal(f"--jobs {args.jobs}: 1 to {MAX_JOBS}")
    rows, fams, limits = inputs(args)
    gen = generate(rows, fams)
    errs = compare_decks(gen, args.data) + check_twins(rows, gen)
    if errs:
        raise Refusal("; ".join(errs[:5]) + (f" (and {len(errs) - 5} more)" if len(errs) > 5 else ""))
    planned = plan(rows, gen, limits, fams)
    stored = None
    if args.new_only:
        stored = read_json(args.data / "refs.json")
        planned = {rid: e for rid, e in planned.items() if rid not in stored["rows"]}
        if not planned:
            raise Refusal("--new-only: refs.json has every row")
    if shutil.which("nec2c") is None:
        raise Missing("nec2c is not on PATH")
    prov = provenance(args.data, fams)
    if prov["script_dirty"] is not False:
        raise Refusal("the scripts or the gate data differ from HEAD (script_dirty): commit them first")
    todo = [(rid, e) for rid, e in planned.items() if e["no_reference"] is None and e["twin"] is None]
    t0 = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="hgr") as tmp:
        scratch = Path(tmp)
        byid = {r["id"]: r for r in rows}
        with ThreadPoolExecutor(args.jobs) as ex:
            futs = [ex.submit(run_one, rid, (args.data / byid[rid]["deck"]).read_bytes(), e["observable"],
                              e.get("observe"), scratch, k, fams[byid[rid]["family"]].get("source")) for k, (rid, e) in enumerate(todo)]
        refusals, missing = [], None
        for (rid, e), f in zip(todo, futs):
            try:
                e["nec2c"] = f.result()
            except Refusal as x:
                refusals.append(str(x))
            except Missing as x:
                missing = x
    wall = time.monotonic() - t0
    if missing:
        raise missing
    if refusals:
        for m in refusals:
            print(f"hallen-gate-refs: refused: {m}", file=sys.stderr)
        return 1
    if stored is None:
        doc = {"schema": 1, "provenance": prov, "rows": planned}
    else:
        doc = {"schema": 1, "provenance": stored["provenance"],
               "added": stored.get("added", []) + [{"rows": list(planned), "provenance": prov}],
               "rows": {**stored["rows"], **planned}}
    (args.data / "refs.json").write_text(json.dumps(doc, indent=1) + "\n")
    print(f"hallen-gate-refs: nec2c on {len(todo)} decks, {wall:.1f} s wall at {args.jobs} at once; "
          f"{sum(1 for e in planned.values() if e['no_reference'])} rows without a reference, "
          f"{sum(1 for e in planned.values() if e['twin'])} twins")
    return 0


def cmd_check(args):
    rows, fams, limits = inputs(args)
    gen = generate(rows, fams)
    errs = compare_decks(gen, args.data) + check_twins(rows, gen) + place_errors(rows, gen, fams)
    refs = read_json(args.data / "refs.json")
    stored = refs["rows"]
    want = plan(rows, gen, limits, fams)
    if set(stored) != set(want):
        errs.append(f"refs.json rows differ from rows.json: missing {sorted(set(want) - set(stored))[:5]}, "
                    f"extra {sorted(set(stored) - set(want))[:5]}")
    for rid, w in want.items():
        s = stored.get(rid)
        if s is None:
            continue
        for k, v in w.items():
            if k == "nec2c":
                continue
            if s.get(k) != v:
                errs.append(f"{rid}: stored {k} {s.get(k)!r} is not its recomputation {v!r}")
        reading = s.get("nec2c")
        if (w["no_reference"] is None and w["twin"] is None) != (reading is not None):
            errs.append(f"{rid}: a nec2c reading {'missing' if reading is None else 'present'} "
                        f"where the row {'has' if reading is None else 'has no'} reference of its own")
    if set(want) - set(stored) == set() and refs.get("provenance", {}).get("script_dirty") is not False:
        errs.append("refs.json: provenance script_dirty is not false")
    apart = [rid for a in refs.get("added", []) for rid in a["rows"]]
    if len(set(apart)) != len(apart) or not set(apart) <= set(stored):
        errs.append("refs.json: `added` names a row twice, or one that is not stored")
    if any(a["provenance"].get("script_dirty") is not False for a in refs.get("added", [])):
        errs.append("refs.json: an `added` run's script_dirty is not false")
    for m in errs:
        print(f"hallen-gate-refs check: {m}", file=sys.stderr)
    if errs:
        return 1
    print(f"hallen-gate-refs check: {len(rows)} rows on {len(gen)} decks; decks, refs.json and twins agree")
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("mode", choices=["gen", "run", "check"])
    ap.add_argument("--jobs", type=int, default=MAX_JOBS)
    ap.add_argument("--data", type=Path, default=DATA)
    ap.add_argument("--new-only", action="store_true", help="run: only the rows refs.json lacks, the stored ones kept")
    args = ap.parse_args(argv)
    try:
        return {"gen": cmd_gen, "run": cmd_run, "check": cmd_check}[args.mode](args)
    except Refusal as e:
        print(f"hallen-gate-refs: refused: {e}", file=sys.stderr)
        return 1
    except Missing as e:
        print(f"hallen-gate-refs: missing: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
