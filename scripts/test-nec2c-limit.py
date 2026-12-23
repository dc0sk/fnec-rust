#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Known-pass / known-fail cases for `nec2c-limit.py` (FND-504). Needs no nec2c.

The estimators against synthetic series and Run 3's points; the ladder and
segment/radius refusals; a stub nec2c that fails in each way a run can; real
nec2c outputs (fixtures) altered so each reading or echo check must refuse; the
monopole control and the EK agreement on synthetic limits; and `check` on the
committed `limits.json`, on an altered copy and on an altered `families.json`.

Run: python3 scripts/test-nec2c-limit.py
"""

from __future__ import annotations

import copy
import importlib.util
import json
import math
import os
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "nec2c-limit.py"
spec = importlib.util.spec_from_file_location("nec2c_limit", SCRIPT)
lim = importlib.util.module_from_spec(spec)
spec.loader.exec_module(lim)
FIX = lim.DATA / "fixtures"

failures: list[str] = []


def expect(label: str, got, want) -> None:
    if got != want:
        failures.append(f"{label}: got {got!r}, want {want!r}")


def refused(label: str, fn, *args, says: tuple) -> None:
    if not says:
        raise AssertionError(f"{label}: a refusal case names the refusal's text")
    try:
        fn(*args)
    except lim.Refusal as e:
        for s in says:
            if s not in str(e):
                failures.append(f"{label}: refused, but the message {str(e)!r} does not name {s!r}")
        return
    failures.append(f"{label}: not refused")


def accepted(label: str, fn, *args):
    try:
        return fn(*args)
    except lim.Refusal as e:
        failures.append(f"{label}: refused: {e}")
        return None


# Every script run finds an empty directory as its PATH: what this host has installed (nec2c
# above all) decides no case. A case that needs a stub names its directory, `path=`.
_NO_TOOLS = tempfile.TemporaryDirectory(prefix="n2c0")
WRITES = {"run": "--limits"}


def script(*args, path=None) -> tuple[int, str]:
    """(exit status, stderr). A mode that writes must name a scratch output."""
    flag = WRITES.get(args[0])
    if flag is not None and (flag not in args or lim.DATA in Path(args[args.index(flag) + 1]).resolve().parents
                             or Path(args[args.index(flag) + 1]).resolve() == lim.DATA):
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


D1 = [81, 121, 161, 243, 323, 405, 485, 647, 809, 971, 1215]


def by_model(points, model):
    e = lim.estimate(points)
    return [x for x in e["estimates"]["R"] if x["model"] == model]


# 1. M2 recovers a quadratic-in-1/N series exactly; M1 does not.
pts = [(n, 50 + 3 / n - 20 / n ** 2, 1.0) for n in D1]
m2 = by_model(pts, "M2")
expect("1: M2 windows", len(m2), 4)
expect("1: M2 gives 50 in every window", all(abs(x["limit"] - 50) < 1e-9 for x in m2), True)
expect("1: M1 does not", any(abs(x["limit"] - 50) > 1e-6 for x in by_model(pts, "M1")), True)

# 2. Mp recovers a power law on the grid, and off the grid within one grid step.
pts = [(n, 50 - 4 * n ** -0.6, 1.0) for n in D1]
mp = [x for x in by_model(pts, "Mp") if x["window"] == "all"][0]
expect("2: Mp on the grid gives 50", abs(mp["limit"] - 50) < 1e-9, True)
expect("2: Mp on the grid gives p = 0.600", abs(mp["p"] - 0.6) < 1e-12, True)
pts = [(n, 50 - 4 * n ** -0.6025, 1.0) for n in D1]
mp = [x for x in by_model(pts, "Mp") if x["window"] == "all"][0]
ns, ys = [float(n) for n, _, _ in pts], [y for _, y, _ in pts]
lo, hi = lim.fit_power(ns, ys, 0.600)[0], lim.fit_power(ns, ys, 0.605)[0]
expect("2: off the grid p is a neighbour", min(abs(mp["p"] - 0.600), abs(mp["p"] - 0.605)) < 1e-12, True)
expect("2: off the grid Z∞ is within one grid step", abs(mp["limit"] - 50) < abs(lo - hi), True)

# 3. Run 3's four families reproduce the spec's sec. 7.1 table to 1e-3.
legacy = json.loads((lim.DATA / "legacy-run3.json").read_text())["families"]
TABLE = {"d1": (79.550768, 45.663782, 0.196200, 12), "d0p1": (77.652716, 44.519417, 0.044625, 12),
         "d10": (84.334259, 48.419436, 0.820319, 9), "s1": (28.726936, -414.705526, 1.398746, 12)}
for key, (r, x, u, count) in TABLE.items():
    e = lim.estimate([tuple(p) for p in legacy[key]["pts"]])
    expect(f"3: {key} R∞", abs(e["limit"][0] - r) <= 1e-3, True)
    expect(f"3: {key} X∞", abs(e["limit"][1] - x) <= 1e-3, True)
    expect(f"3: {key} u", abs(e["u"] - u) <= 1e-3, True)
    expect(f"3: {key} estimates", e["count"], count)
    expect(f"3: {key} no MP-EDGE", e["mp_edge"], False)
expect("3: 38 legacy points", sum(len(d["pts"]) for d in legacy.values()), 38)

# 4. The ladder rule.
SHORT = {"reason": "test", "approved": "test"}
refused("4: 7 points", lim.ladder_flags, [100, 150, 200, 300, 500, 700, 1000], None, "T",
        says=("ladder of 7 points", "at least 8"))
F4 = [81, 121, 161, 243, 323, 405, 485, 647, 809]
refused("4: 9 points over 9.988 without short", lim.ladder_flags, F4, None, "T",
        says=("ladder of 9 points over 9.988",))
expect("4: 9 points over 9.988 with short", accepted("4", lim.ladder_flags, F4, SHORT, "T"), ["SHORT-LADDER(span)"])
refused("4: 5 points with short", lim.ladder_flags, [41, 61, 81, 101, 121], SHORT, "T",
        says=("short ladder of 5 points",))
refused("4: a short family with 8 points over a decade", lim.ladder_flags,
        [81, 121, 161, 243, 323, 405, 485, 810], SHORT, "T", says=("stale marking",))
expect("4: 8 points over a decade", accepted("4", lim.ladder_flags, [81, 121, 161, 243, 323, 405, 485, 810], None, "T"), [])
expect("4: F3's 6 points over 3.2", accepted("4", lim.ladder_flags, [41, 61, 81, 101, 121, 131], SHORT, "T"),
       ["SHORT-LADDER(points,span)"])


# 5. Segment/radius: every wire above 8 (thin) or 2 (EK).
def wire(ratio, n=10, r=0.001):
    return f"CM t\nCE\nGW 1 {n} 0 0 0 0 0 {ratio * n * r:.9f} {r}\nGE 0\nEX 0 1 1 0 1 0\nFR 0 1 0 0 14 0\nXQ\nEN\n"


refused("5: thin at 7.9", lim.check_ratio, wire(7.9), False, "T", says=("wire 1 at", "7.900, not above 8"))
refused("5: EK at 1.9", lim.check_ratio, wire(1.9), True, "T", says=("wire 1 at", "1.900, not above 2"))
expect("5: thin at 8.02", accepted("5", lim.check_ratio, wire(8.02), False, "T") is not None, True)
expect("5: EK at 2.2", accepted("5", lim.check_ratio, wire(2.2), True, "T") is not None, True)
two = wire(20.0).replace("GE 0", "GW 2 10 1 0 0 1 0 0.079 0.001\nGE 0")
refused("5: the second wire at 7.9", lim.check_ratio, two, False, "T", says=("wire 2 at", "7.900"))

# 6. A stub nec2c: each way a run can fail is refused, naming family and point.
fams = {f["id"]: f for f in json.loads((lim.DATA / "families.json").read_text())["families"]}
STUB = """#!/bin/sh
while [ $# -gt 0 ]; do case "$1" in -o) out="$2"; shift;; esac; shift; done
case "$STUB_MODE" in
  exit1) echo boom >&2; exit 1;;
  stderr) cp "$STUB_FIXTURE" "$out"; echo "a warning" >&2;;
  stdout) cp "$STUB_FIXTURE" "$out"; echo "a note";;
  noblock) sed '/ANTENNA INPUT PARAMETERS/,+4d' "$STUB_FIXTURE" > "$out";;
  good) cp "$STUB_FIXTURE" "$out";;
esac
exit 0
"""
with tempfile.TemporaryDirectory(prefix="n2ct") as tmp:
    tmp = Path(tmp)
    (tmp / "bin").mkdir()
    (tmp / "bin/nec2c").write_text(STUB)
    (tmp / "bin/nec2c").chmod(0o755)
    (tmp / "run").mkdir()
    old_path = os.environ["PATH"]
    os.environ["PATH"] = f"{tmp / 'bin'}:{old_path}"
    os.environ["STUB_FIXTURE"] = str(FIX / "F09b-n81.out")
    text = lim.point_deck(fams["F9b"], 81, False, tmp)
    run = ("F9b", "thin", 81, False, text, lim.expectation(text, False, "z"))
    for k, (mode, text_said) in enumerate((("exit1", "nec2c exit 1"), ("stderr", "printed on a good run: 'a warning'"),
                                           ("stdout", "printed on a good run: 'a note'"),
                                           ("noblock", "no ANTENNA INPUT PARAMETERS block"))):
        os.environ["STUB_MODE"] = mode
        refused(f"6: stub {mode}", lim.run_point, run, tmp / "run", k, None, says=("F9b", "81", text_said))
    os.environ["STUB_MODE"] = "good"
    pt = accepted("6: stub good", lim.run_point, run, tmp / "run", 9, None)
    expect("6: the good stub's Z", pt and pt["value"], [86.486, 51.453])
    os.environ["PATH"] = old_path

# 7. Impedance: A, B and C agree on a real output; a current altered by 1 % is refused.
f9b = (FIX / "F09b-n81.out").read_text()
f9b_exp = lim.expectation(lim.point_deck(fams["F9b"], 81, False, FIX), False, "z")
expect("7: Z of the fixture", accepted("7", lim.parse_point, f9b, f9b_exp, "F9b N=81"), complex(86.486, 51.453))
lines = f9b.split("\n")
row = [i for i, l in enumerate(lines) if "ANTENNA INPUT PARAMETERS" in l][0] + 3
f = lines[row].split()
lines[row] = lines[row].replace(f[4], f"{float(f[4]) * 1.01:.4E}")
refused("7: current altered by 1 %", lim.read_impedance, "\n".join(lines), "F9b N=81", says=("against C",))

# 8. The echo must be the request (through parse_point, as a run reads it).
expect("8: the fixture's echo", accepted("8", lim.parse_point, f9b, f9b_exp, "F9b N=81"), complex(86.486, 51.453))
refused("8: another segment count", lim.parse_point, f9b.replace("TOTAL SEGMENTS USED: 81", "TOTAL SEGMENTS USED: 83"),
        f9b_exp, "F9b N=81", says=("expected 81 segments",))
refused("8: EK asked, kernel line absent", lim.parse_point, f9b, dict(f9b_exp, ek=True), "F9b N=81",
        says=("extended kernel not echoed",))
refused("8: an LD deck echoing NOT LOADED", lim.parse_point,
        f9b.replace("ANTENNA ENVIRONMENT", "THIS STRUCTURE IS NOT LOADED\n ANTENNA ENVIRONMENT", 1), f9b_exp, "F9b N=81",
        says=("loading echo (NOT LOADED)",))
refused("8: another ground", lim.parse_point, f9b, dict(f9b_exp, env="PERFECT GROUND"), "F9b N=81",
        says=("expected 'PERFECT GROUND'",))
refused("8: another frequency", lim.parse_point, f9b, dict(f9b_exp, frequency=14.1), "F9b N=81",
        says=("echo frequency", "deck 14.1"))

# 9. The F11 current at the centre, read two ways.
f11 = (FIX / "F11-n81.out").read_text()
f11_exp = lim.expectation(lim.point_deck(fams["F11"], 81, False, FIX), False, "i-centre")
expect("9: I(41)", accepted("9", lim.parse_point, f11, f11_exp, "F11 N=81"), complex(-6.6123e-2, 4.1286e-2))
refused("9: phase altered", lim.read_current, f11.replace("7.7954E-02  148.020", "7.7954E-02  149.020"), 41, "F11 N=81",
        says=("against B",))

# 10. The monopole control.
z1, u1, u12 = [80.0, 46.0], 0.2, 0.15
tol = u12 + u1 / 2
for frac, want in ((0.9, True), (1.1, False)):
    z12 = [40.0 + frac * tol * math.cos(0.3), 23.0 + frac * tol * math.sin(0.3)]
    c = lim.monopole(z12, u12, z1, u1)
    expect(f"10: lhs = {frac} x tolerance", c["pass"], want)
    expect(f"10: tolerance at {frac}", abs(c["tolerance"] - tol) < 1e-12, True)


# 11. The EK agreement.
# A family with two sources: the named one is read, by tag and absolute segment.
dad_deck = lim.point_deck(fams["DA-d"], 15, False, FIX)
dad = (FIX / "DA-d-n15.out").read_text()
for tag, z in ((1, complex(61.345, 39.258)), (2, complex(87.806, 211.83))):
    e = lim.expectation(dad_deck, False, "z", {"tag": tag})
    expect(f"16: the source of tag {tag}", accepted("16", lim.parse_point, dad, e, "DA-d N=15"), z)
expect("16: the family reads tag 1", fams["DA-d"]["source"], {"tag": 1})
unnamed = lim.expectation(dad_deck, False, "z")
refused("16: two sources, none named", lim.parse_point, dad, unnamed, "DA-d N=15", says=("2 feedpoint rows",))
named = lim.expectation(dad_deck, False, "z", {"tag": 1})
second = next(l for l in dad.split("\n") if l.split()[:2] == ["2", "23"] and "-1.0000E+00" in l)
refused("16: a source row missing", lim.parse_point, dad.replace(second + "\n", ""), named, "DA-d N=15",
        says=("1 feedpoint rows", "exactly 2"))
refused("16: the row on another segment", lim.parse_point, dad, dict(named, source=dict(named["source"], abs_seg=9)),
        "DA-d N=15", says=("tag 1 segment 9",))
refused("16: no source on the tag", lim.expectation, dad_deck, False, "z", {"tag": 3}, says=("tag 3",))
# 17. The current on a named segment of a bent wire under a plane wave (DW-v).
dev = {f["id"]: f for f in json.loads((lim.DATA / "../hallen-dev/families.json").read_text())["families"]}
dwv = dev["DW-v"]
with tempfile.TemporaryDirectory(prefix="n2ct") as tmp:
    dwv_deck = lim.point_deck(dwv, 3, False, Path(tmp))
    sweep = Path(tmp) / "sweep.nec"
    sweep.write_text(dwv_deck.replace("EX 1 1 1", "EX 1 3 1"))
    r = subprocess.run([sys.executable, str(lim.FINE_MESH), str(sweep), "3"], capture_output=True, text=True)
    expect("17: a sweep is refused by the fine mesh", (r.returncode, "incidence sweep" in r.stderr), (1, True))
expect("17: the wave is passed as it is", "EX 1 1 1 0 60 20 0" in dwv_deck, True)
# Base segment 4 of arm 2 is that arm's 11th of 21 at S = 3, the 32nd of the deck.
expect("17: the observed segment", [lim.observed_at(dwv, s) for s in (1, 3, 57)],
       [{"tag": 2, "seg": 4}, {"tag": 2, "seg": 11}, {"tag": 2, "seg": 200}])
dwv_out = (FIX / "DW-v-s3.out").read_text()
dwv_exp = lim.expectation(dwv_deck, False, "i-segment", None, lim.observed_at(dwv, 3))
expect("17: absolute", dwv_exp["observe"]["abs_seg"], 32)
expect("17: I", accepted("17", lim.parse_point, dwv_out, dwv_exp, "DW-v S=3"), complex(2.2365e-2, 3.7291e-2))
o = dwv_exp["observe"]
refused("17: the segment beside it", lim.parse_point, dwv_out, dict(dwv_exp, observe=dict(o, abs_seg=33)), "DW-v S=3",
        says=("segment 33", "not tag 2 at"))
refused("17: the mirror segment on the other arm", lim.parse_point, dwv_out,
        dict(dwv_exp, observe=dict(o, abs_seg=11)), "DW-v S=3", says=("segment 11 is tag 1",))
refused("17: a segment the wire has not", lim.named_segment, dwv_deck, {"tag": 2, "seg": 22}, says=("the wire has 21",))
refused("17: no such tag", lim.named_segment, dwv_deck, {"tag": 3, "seg": 1}, says=("no such GW",))
refused("17: on a uniform family", lim.observed_at, dict(dwv, kind="uniform"), 3, says=("fine-mesh family only",))

expect("16: a two-wire ladder counts both wires", lim.ladder_segments(fams["DA-d"])[0], 162)
expect("16: a one-wire ladder counts one", lim.ladder_segments(fams["F1"])[0], 81)


def block(vals, limit, u):
    return {"ladder": [{"n": n, "value": v} for n, v in vals], "limit": limit, "u": u}


thin = block([(41, [80.0, 45.0]), (61, [80.5, 45.5])], [84.0, 48.0], 0.8)
expect("11: agree", lim.ek_agrees(thin, block([(41, [80.1, 45.0]), (81, [81.0, 46.0])], [84.2, 48.0], 1.0)), True)
expect("11: a shared point off by more than u/2",
       lim.ek_agrees(thin, block([(41, [80.41, 45.0])], [84.0, 48.0], 1.0)), False)
expect("11: limits apart by more than the summed u",
       lim.ek_agrees(thin, block([(41, [80.0, 45.0])], [84.0, 49.81], 1.0)), False)

# 12, 13. `check` on the committed data, on an altered limits copy and an altered families copy.
passes("12: check on the committed limits.json", "check")
with tempfile.TemporaryDirectory(prefix="n2ct") as tmp:
    tmp = Path(tmp)
    data = json.loads((lim.DATA / "limits.json").read_text()) if (lim.DATA / "limits.json").is_file() else None
    expect("12: limits.json is committed", data is not None, True)
    bad = copy.deepcopy(data or {"families": {"F5": {"ladder": [{"value": [0.0]}] * 4}}})
    bad["families"]["F5"]["ladder"][3]["value"][0] += 0.001
    (tmp / "limits.json").write_text(json.dumps(bad))
    exits("12: one F5 value moved by 0.001", 1, "check", "--limits", str(tmp / "limits.json"),
          says=("F5: stored limit is not its refit",))
    fdoc = json.loads((lim.DATA / "families.json").read_text())
    next(f for f in fdoc["families"] if f["id"] == "F5")["ladder"].pop(4)
    (tmp / "families.json").write_text(json.dumps(fdoc))
    exits("13: families.json with one ladder entry removed", 1, "check", "--families-file",
          str(tmp / "families.json"), says=("F5: ladder", "against families.json"))

    # 14. No nec2c on PATH: `run` exits 2 (asked before the runs, and again by a run itself: either alone keeps this).
    exits("14: run without nec2c", 2, "run", "--families", "F1", "--limits", str(tmp / "out.json"),
          says=("missing: nec2c is not on PATH",))
    expect("14: nothing written", (tmp / "out.json").exists(), False)

    # 15. Refused arguments (on a scratch output, so a refusal that stops working writes nothing committed).
    out = ("--families", "F1", "--limits", str(tmp / "out15.json"))
    exits("15: --jobs 5", 1, "run", "--jobs", "5", *out, says=("--jobs 5: 1 to 4",))
    exits("15: --keep /tmp/x", 1, "run", "--keep", "/tmp/x", *out, says=("--keep /tmp/x: not under /tmp",))
    expect("15: nothing written", (tmp / "out15.json").exists(), False)

if failures:
    print(f"test-nec2c-limit: {len(failures)} failure(s)", file=sys.stderr)
    for f in failures:
        print(f"  {f}", file=sys.stderr)
    sys.exit(1)
print("test-nec2c-limit: all cases pass")
