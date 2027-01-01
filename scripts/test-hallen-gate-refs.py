#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Known-pass / known-fail cases for `hallen-gate-refs.py` (FND-504/505). Needs no nec2c.

The row table's counts; the splitter's geometry and card remapping on named
decks; the segment/radius rule; the loaded-deck and tag-aware readers on real
nec2c outputs; the F10 twins; `check` on the committed data and on altered
copies; a stub nec2c that prints, and no nec2c at all.

Run: python3 scripts/test-hallen-gate-refs.py
"""

from __future__ import annotations

import collections
import importlib.util
import json
import math
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "hallen-gate-refs.py"
spec = importlib.util.spec_from_file_location("hallen_gate_refs", SCRIPT)
hgr = importlib.util.module_from_spec(spec)
spec.loader.exec_module(hgr)
lim = hgr.lim
DATA = hgr.DATA
FIX = DATA / "fixtures"

failures: list[str] = []


def expect(label: str, got, want) -> None:
    if got != want:
        failures.append(f"{label}: got {got!r}, want {want!r}")


def refused(label: str, fn, *args, says: tuple) -> None:
    if not says:
        raise AssertionError(f"{label}: a refusal case names the refusal's text")
    try:
        fn(*args)
    except hgr.Refusal as e:
        for s in says:
            if s not in str(e):
                failures.append(f"{label}: refused, but the message {str(e)!r} does not name {s!r}")
        return
    failures.append(f"{label}: not refused")


def accepted(label: str, fn, *args):
    try:
        return fn(*args)
    except hgr.Refusal as e:
        failures.append(f"{label}: refused: {e}")
        return None


# Every script run finds an empty directory as its PATH: what this host has installed (nec2c
# above all) decides no case. A case that needs a stub names its directory, `path=`.
_NO_TOOLS = tempfile.TemporaryDirectory(prefix="hgr0")
WRITES = {"run": "--data", "gen": "--data"}


def script(*args, path=None) -> tuple[int, str]:
    """(exit status, stderr). A mode that writes must name a scratch output."""
    flag = WRITES.get(args[0])
    if flag is not None and (flag not in args or DATA in Path(args[args.index(flag) + 1]).resolve().parents
                             or Path(args[args.index(flag) + 1]).resolve() == DATA):
        raise AssertionError(f"{args}: this mode writes and must be given a scratch {flag}")
    r = subprocess.run([sys.executable, str(SCRIPT), *args], capture_output=True, text=True,
                       env=dict(os.environ, PATH=str(path or _NO_TOOLS.name)))
    return r.returncode, r.stderr


def exits(label: str, want: int, *args, says: tuple, path=None) -> None:
    """The script must exit with `want` (not 0) and name each of `says` on stderr."""
    if not says or want == 0:
        raise AssertionError(f"{label}: a refusal case names the refusal's text")
    code, err = script(*args, path=path)
    if code != want:
        failures.append(f"{label}: exit {code}, want {want}; stderr {err.strip()[-300:]!r}")
    for s in says:
        if s not in err:
            failures.append(f"{label}: exit {code}, but stderr {err.strip()[-300:]!r} does not name {s!r}")


def passes(label: str, *args) -> None:
    code, err = script(*args)
    if code != 0:
        failures.append(f"{label}: exit {code}, want 0; stderr {err.strip()[-300:]!r}")


rows = hgr.load_rows(DATA / "rows.json")
fams = hgr.family_map(json.loads((DATA / "families.json").read_text()))
limits = json.loads((DATA / "limits.json").read_text())
byid = {r["id"]: r for r in rows}

# 1. The row table: spec sec. 2, with F2.T100 at n11, n15, n31 (user, 2026-12-20) and the
# holdout H1 (decision 4 of 2026-12-20, class holdout), and P9A's arrays (PR 9 spec 15.10).
COUNTS = {"F1": 70, "F2": 19, "F3": 16, "F4": 12, "F5": 12, "F6": 12, "F7": 4, "F8": 4, "S": 3, "F9a": 4,
          "F9b": 4, "F10": 4, "F11": 4, "F12": 4, "F13": 4, "F14": 4, "F15L": 4, "F15U": 4, "F15Z": 4,
          "F15V": 4, "F16": 2, "F17": 2, "H1": 16, "DA-y": 2, "DA-n": 2, "DA-d": 2}
expect("1: rows per family", dict(collections.Counter(r["family"] for r in rows)), COUNTS)
expect("1: 222 rows", len(rows), 222)
expect("1: 220 decks", len({r["deck"] for r in rows}), 220)
expect("1: ids unique", len({r["id"] for r in rows}), len(rows))
expect("1: Sommerfeld rows", sorted(r["id"] for r in rows if r["args"]), ["F14.U.n15.somm", "F14.U.n31.somm"])
expect("1: straight is F1-F8", {r["family"] for r in rows if r["class"] == "straight"},
       {"F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8"})
expect("1: F2.T100 meshes", sorted(r["mesh"] for r in rows if r["family"] == "F2" and r["variant"] == "T100"),
       ["n11", "n15", "n31"])
expect("1: holdout is H1's 16 rows", sorted(r["id"] for r in rows if r["class"] == "holdout"),
       sorted(f"H1.{v}.{m}" for v in ("U", "T9", "T27", "E27") for m in ("n11", "n15", "n21", "n31")))


def gws(text):
    return [f for f in lim.deck_cards(text) if f[0] == "GW"]


def ex(text):
    f = [f for f in lim.deck_cards(text) if f[0] == "EX"][0]
    return int(f[2]), int(f[3])


def length(f):
    return math.dist(tuple(map(float, f[3:6])), tuple(map(float, f[6:9])))


def total(text):
    return sum(length(f) for f in gws(text))


# 2. The generator on F1 at N = 11.
with tempfile.TemporaryDirectory(prefix="hgrt") as tmp:
    deck = lambda rid: accepted(f"2: {rid}", hgr.row_deck, byid[rid], fams, Path(tmp))[0]
    u = deck("F1.U.n11")
    d0 = total(u) / 11
    t27 = deck("F1.T27.n11")
    expect("2: T27 has 5 GWs", len(gws(t27)), 5)
    expect("2: T27 tip is Δ0/27", abs(length(gws(t27)[0]) - d0 / 27) < 1e-7 and abs(length(gws(t27)[4]) - d0 / 27) < 1e-7, True)
    expect("2: T27 feed", ex(t27), (3, 5))
    o27 = deck("F1.O27.n11")
    expect("2: O27 feed", ex(o27), (3, 5))
    expect("2: O27 last GW", int(gws(o27)[-1][2]), 10)
    e27 = deck("F1.E27.n11")
    expect("2: E27 segments", [int(f[2]) for f in gws(e27)], [27, 9, 27])
    expect("2: E27 feed", ex(e27), (2, 5))
    g = deck("F1.G.n11")
    pieces = [length(f) for f in gws(g)]
    want = [d0 / 9, 2 * d0 / 9, 6 * d0 / 9]
    expect("2: G pieces at the A end", all(abs(a - b) < 1e-6 for a, b in zip(pieces[:3], want)), True)
    expect("2: G pieces at the B end", all(abs(a - b) < 1e-6 for a, b in zip(pieces[4:], want[::-1])), True)
    expect("2: G feed", ex(g), (4, 5))
    for v in ("T3", "T9", "T27", "T100", "O9", "O27", "E9", "E27", "G"):
        expect(f"2: {v} length", abs(total(deck(f"F1.{v}.n11")) - total(u)) < 1e-6, True)

    # 3. Card remapping.
    cards = lambda rid: [" ".join(f) for f in lim.deck_cards(deck(rid)) if f[0] in ("LD", "EX")]
    expect("3: F9a.T27.n15", cards("F9a.T27.n15"),
           ["LD 0 3 3 3 2.0 2.0e-6 0", "LD 0 3 11 11 2.0 2.0e-6 0", "EX 0 3 7 0 1 0"])
    expect("3: F9b.T27.n15 LD 5 per tag", [c for c in cards("F9b.T27.n15") if c.startswith("LD")],
           [f"LD 5 {t} 0 0 1.0e6" for t in range(1, 6)])
    f12 = deck("F12.T27.n7")
    expect("3: F12.T27.n7 GE 1", any(f[:2] == ["GE", "1"] for f in lim.deck_cards(f12)), True)
    expect("3: F12.T27.n7 feed", ex(f12), (1, 1))
    expect("3: F12.T27.n7 GW 1", int(gws(f12)[0][2]), 6)
    f17 = deck("F17.T27.s1")
    expect("3: F17.T27.s1 feed", ex(f17), (2, 11))
    expect("3: F17.T27.s1 GW 1 and 3", [int(f[2]) for f in gws(f17) if f[1] in ("1", "3")], [9, 9])
    # The splitter refuses a card on a split end segment.
    bad = u.replace("EX 0 1 6", "EX 0 1 1")
    refused("3: a feed on the end segment", hgr.split_one_wire, bad, "T", 27, "probe", says=("split end",))

    # 7. F10 twins.
    for rid in ("F10.U.n15", "F10.U.n31", "F10.T27.n15", "F10.T27.n31"):
        mine, theirs = deck(rid).split("\n"), deck(hgr.twin_of(byid[rid])).split("\n")
        expect(f"7: {rid} is its twin with EX 4", hgr.twin_errors(rid, mine, theirs), [])
        moved = [" ".join(f[:3] + [str(int(f[3]) - 1)] + f[4:]) if f[:2] == ["EX", "4"] else l
                 for l, f in ((l, l.split()) for l in mine)]
        expect(f"7: {rid} with another segment refused", ["is not its twin's" in e for e in hgr.twin_errors(rid, moved, theirs)], [True])

    # 4. Segment/radius: the 14 rows of spec sec. 4.3, no other straight row.
    gen = hgr.generate(rows, fams)
    planned = hgr.plan(rows, gen, limits, fams)
    noref = sorted(rid for rid, e in planned.items() if e["no_reference"] and "radii" in e["no_reference"])
    expect("4: NO-REFERENCE by segment/radius", noref, sorted(
        ["F1.T100.n15", "F1.T100.n21", "F1.T100.n31", "F3.T9.n15", "F3.T9.n31"]
        + [f"F3.{v}.{m}" for v in ("T27", "E27") for m in ("n9", "n11", "n15", "n31")] + ["F15V.T27.s3"]))
    expect("4: F7.T27.n45 at 8.8 has a reference", planned["F7.T27.n45"]["no_reference"], None)
    expect("4: F17 has no limit", [planned[r]["no_reference"] for r in ("F17.U.s1", "F17.T27.s1")],
           ["family F17 has no limit"] * 2)
    # A family with two sources is read at the first EX card's, as fnec's report is.
    expect("4: DA-d's feed", planned["DA-d.U.n15"]["feed"], {"tag": 1, "seg": 8})
    moved = {**fams, "DA-d": dict(fams["DA-d"], source={"tag": 2})}
    refused("4: DA-d read at tag 2", hgr.plan, rows, gen, limits, moved, says=("tag 2",))
    # The rule is strict: a wire at exactly 8 is out.
    expect("4: at 8.0", hgr.ratio_verdict("GW 1 1 0 0 0 0 0 0.008 0.001\n")[2] is not None, True)
    expect("4: at 8.02", hgr.ratio_verdict("GW 1 1 0 0 0 0 0 0.00802 0.001\n")[2], None)

# 5. The loaded deck: Z from the input block, not the loading table.
f9b = (FIX / "F09b-n81.out").read_text()
f9b_deck = lim.point_deck(fams["F9b"], 81, False, FIX)
expect("5: F09b-n81", accepted("5", hgr.parse, "F9b", f9b_deck, f9b, "z", None), complex(86.486, 51.453))
alt = f9b.replace("     1                                                                        1.0000E+06     WIRE",
                  "     1                                               1.2345E+01  6.7890E+01  1.0000E+06     WIRE")
expect("5: the loading row was altered", alt != f9b, True)
expect("5: altered loading table", accepted("5", hgr.parse, "F9b", f9b_deck, alt, "z", None), complex(86.486, 51.453))

# 5b. A deck with two sources: the named one.
dad = (FIX / "DA-d-n15.out").read_text()
dad_deck = (DATA / "decks/DA-d.U.n15.nec").read_text()
expect("5b: DA-d", accepted("5b", hgr.parse, "DA-d", dad_deck, dad, "z", None, fams["DA-d"]["source"]),
       complex(61.345, 39.258))
refused("5b: DA-d, no source named", hgr.parse, "DA-d", dad_deck, dad, "z", None, says=("2 feedpoint rows",))

# 6. The tag-aware current.
f11 = (FIX / "F11.T27.n15.out").read_text()
f11_deck = (DATA / "decks/F11.T27.n15.nec").read_text()
obs = json.loads((DATA / "refs.json").read_text())["rows"]["F11.T27.n15"]["observe"]
expect("6: the observed segment", obs, {"tag": 3, "seg": 7, "abs_seg": 9})
expect("6: centre current on tag 3", accepted("6", hgr.parse, "F11.T27.n15", f11_deck, f11, "i-centre", obs),
       complex(-6.6347e-2, 4.1226e-2))
refused("6: asked for tag 1", hgr.parse, "F11.T27.n15", f11_deck, f11, "i-centre", dict(obs, tag=1), says=("tag 3",))
# 6b. The current on a named segment, on the row's own mesh.
DEV = DATA / "../hallen-dev"
dwv = (DATA / "fixtures/DW-v-s3.out").read_text()
dwv_deck = (DEV / "decks/DW-v.U.s3.nec").read_text()
obs = {"tag": 2, "seg": 11, "abs_seg": 32}
expect("6b: DW-v", accepted("6b", hgr.parse, "DW-v.U.s3", dwv_deck, dwv, "i-segment", obs), complex(2.2365e-2, 3.7291e-2))
refused("6b: on another output's mesh", hgr.parse, "DW-v.U.s1", (DEV / "decks/DW-v.U.s1.nec").read_text(), dwv,
        "i-segment", dict(obs, seg=4), says=("expected 14 segments",))

# 7b. Every row is the antenna of its limit (FND-591). F12's own ladder feeds the wire at its
# foot, so its rows are not judged by it; and each part of a deck counts.
fams_ = hgr.family_map(hgr.read_json(DATA / "families.json"))
rows_ = hgr.load_rows(DATA / "rows.json")
gen_ = hgr.generate(rows_, fams_)
expect("7b: the committed rows", hgr.place_errors(rows_, gen_, fams_), [])
f12 = [r for r in rows_ if r["family"] == "F12"]
own = hgr.limit_family
hgr.limit_family = lambda r: r["family"]
wrong = hgr.place_errors(f12, gen_, fams_)
hgr.limit_family = own
expect("7b: F12 by its own ladder", [w.split(":")[0] for w in wrong], [r["id"] for r in f12])
expect("7b: what is off", all("the place of the sources" in w for w in wrong), True)
ONE = "GW 1 3 0 0 -5 0 0 5 .001\nGE 0\nLD 4 1 1 1 9 0\nLD 5 1 1 3 1e7\nEX 0 1 2 0 1 0\nFR 0 1 0 0 14 0\n"
FINER = ("GW 1 3 0 0 -5 0 0 -1.6666666666666667 .001\nGW 2 6 0 0 5 0 0 -1.6666666666666667 .001\nGE 0\n"
         "LD 4 1 2 2 9 0\nLD 5 1 1 3 1e7\nLD 5 2 1 6 1e7\nEX 4 2 5 0 3 0\nFR 0 1 0 0 14 0\n")


def differs(a, b, *read):
    return hgr.antenna_differs(*(hgr.antenna_of(t, o) for t, o in zip((a, b), read or (None, None))))


expect("7b: another mesh, the same antenna", differs(ONE, FINER), None)
expect("7b: fed one segment on", differs(ONE, FINER.replace("EX 4 2 5", "EX 4 2 4")),
       "the place of the sources, by 1.111 m")
SAME = FINER.replace("GW 2 6", "GW 2 10").replace("LD 5 2 1 6", "LD 5 2 1 10").replace("EX 4 2 5", "EX 4 2 8")
expect("7b: on a third mesh", differs(ONE, SAME), None)
for a, b, what in (("GW 1 3 0 0 -5 0 0 -1.6", "GW 1 3 0 0 -5.1 0 0 -1.6", "the wires"),
                   ("-1.6666666666666667 .001\nGE", "-1.6666666666666667 .002\nGE", "the wires"),
                   ("LD 5 2 1 10 1e7\n", "", "the spread loads"), ("LD 5 2 1 10 1e7", "LD 5 2 1 10 2e7", "the spread loads"),
                   ("LD 4 1 2 2 9", "LD 4 1 2 2 8", "a value of the loads"), ("LD 4 1 2 2", "LD 4 1 3 3", "the place of the loads, by 1.111 m"),
                   ("LD 4 1 2 2 9 0\n", "", "the number of loads"), ("14 0", "15 0", "the frequency or ground cards"),
                   ("GE 0", "GE 1\nGN 1", "the frequency or ground cards")):
    expect(f"7b: {a!r} as {b!r}", (SAME.count(a), differs(ONE, SAME.replace(a, b))), (1, what))
at = {"tag": 1, "seg": 2}
expect("7b: read at the same segment", differs(ONE, ONE, at, at), None)
expect("7b: read elsewhere", differs(ONE, ONE, at, {"tag": 1, "seg": 3}), "the place of the sources, by 3.333 m")

# 8. `check` on the committed files, and on altered copies.
passes("8: check on the committed data", "check")
with tempfile.TemporaryDirectory(prefix="hgrt") as tmp:
    tmp = Path(tmp)

    def copy_data(name):
        d = tmp / name
        shutil.copytree(DATA, d, ignore=shutil.ignore_patterns("fixtures"))
        return d

    d = copy_data("byte")
    p = d / "decks/F1.T27.n11.nec"
    p.write_bytes(p.read_bytes().replace(b"0.001\n", b"0.002\n", 1))
    exits("8: one deck byte changed", 1, "check", "--data", str(d),
          says=("decks/F1.T27.n11.nec differs from its regeneration",))
    d = copy_data("row")
    refs = json.loads((d / "refs.json").read_text())
    refs["rows"].pop("F2.U.n15")
    (d / "refs.json").write_text(json.dumps(refs))
    exits("8: one refs.json row removed", 1, "check", "--data", str(d),
          says=("refs.json rows differ from rows.json: missing ['F2.U.n15']",))
    d = copy_data("extra")
    (d / "decks/F1.U.n13.nec").write_text("CM extra\n")
    exits("8: one extra file in decks/", 1, "check", "--data", str(d),
          says=("decks/F1.U.n13.nec is not a row's deck",))
    d = copy_data("reading")
    refs = json.loads((d / "refs.json").read_text())
    refs["rows"]["F3.T27.n11"]["nec2c"] = {"value": [84.0, 48.0], "out_sha256": "x", "wall_s": 0}
    (d / "refs.json").write_text(json.dumps(refs))
    exits("8: a reading on a NO-REFERENCE row", 1, "check", "--data", str(d),
          says=("F3.T27.n11: a nec2c reading present",))

    d = copy_data("feed")
    fams_doc = json.loads((d / "families.json").read_text())
    h7, h15 = (next(f for f in fams_doc["families"] if f["id"] == i) for i in ("F12h7", "F12h15"))
    h7.update(deck=h15["deck"], ladder=h15["ladder"])
    (d / "families.json").write_text(json.dumps(fams_doc))
    exits("8: a limit fed elsewhere than its rows", 1, "check", "--data", str(d),
          says=("F12.U.n7: not the antenna of its limit F12h7", "the place of the sources"))

    names = "`added` names a row twice, or one that is not stored"
    for label, change, said in (("twice", lambda a: a[0]["rows"].append(a[0]["rows"][0]), names),
                                ("not stored", lambda a: a[0]["rows"].append("F1.U.n999"), names),
                                ("dirty", lambda a: a[0]["provenance"].update(script_dirty=True),
                                 "an `added` run's script_dirty is not false")):
        d = copy_data(f"added-{label.replace(' ', '-')}")
        refs = json.loads((d / "refs.json").read_text())
        expect(f"8: refs.json has an `added` run ({label})", len(refs.get("added", [])) >= 1, True)
        if refs.get("added"):
            change(refs["added"])
        (d / "refs.json").write_text(json.dumps(refs))
        exits(f"8: an `added` run, {label}", 1, "check", "--data", str(d), says=(said,))

    # 9. A stub nec2c printing on stderr with exit 0; no nec2c on PATH.
    STUB = """#!/bin/sh
while [ $# -gt 0 ]; do case "$1" in -o) out="$2"; shift;; esac; shift; done
cp "$STUB_FIXTURE" "$out"; echo "a warning" >&2
exit 0
"""
    (tmp / "bin").mkdir()
    (tmp / "bin/nec2c").write_text(STUB)
    (tmp / "bin/nec2c").chmod(0o755)
    (tmp / "run").mkdir()
    old_path = os.environ["PATH"]
    os.environ["PATH"] = f"{tmp / 'bin'}:{old_path}"
    os.environ["STUB_FIXTURE"] = str(FIX / "F11.T27.n15.out")
    refused("9: stub printing on stderr", hgr.run_one, "F11.T27.n15", f11_deck.encode(), "i-centre", obs,
            tmp / "run", 0, says=("F11.T27.n15", "printed"))
    os.environ["PATH"] = old_path
    d = copy_data("nonec")
    exits("9: run without nec2c", 2, "run", "--data", str(d), says=("missing: nec2c is not on PATH",))
    expect("9: refs.json untouched", (d / "refs.json").read_bytes(), (DATA / "refs.json").read_bytes())
    exits("9: --new-only with nothing new", 1, "run", "--new-only", "--data", str(d),
          says=("--new-only: refs.json has every row",))

if failures:
    print(f"test-hallen-gate-refs: {len(failures)} failure(s)", file=sys.stderr)
    for f in failures:
        print(f"  {f}", file=sys.stderr)
    sys.exit(1)
print("test-hallen-gate-refs: all cases pass")
