#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Known-pass / known-fail cases for `check-linear-basis-uses.py` (FND-504/505).

Each case builds a scratch git repository and runs the checker on it. Every spelling in
an unlisted file must fail; the same file listed must pass; a stale entry, an entry whose
file is gone, a duplicate, an entry without a kind or a reason, and each kind whose own
condition does not hold must fail; an ignored file and a file without a spelling must
pass; a registration of the gate without a result must fail, whichever it is; no list, no
registrations, no repository and nothing found at all must exit 2, not 0. The message is
checked too, so a case cannot pass on another case's reason.

Run: python3 scripts/test-check-linear-basis-uses.py
"""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
from pathlib import Path

CHECKER = Path(__file__).resolve().parent / "check-linear-basis-uses.py"
ENV = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
failures: list[str] = []
ran = 0


DONE = "[result]\ncommit = 'a'\n[[registered]]\nid = 'P1'\n[registered.result]\ncommit = 'b'\n"
HOLDOUT = "apps/nec-cli/tests/data/hallen-gate/holdout.toml"


def case(name: str, files: dict[str, str], allow: str | None, want: int, says: str = "",
         repo: bool = True, add: bool = True, holdout: str | None = DONE) -> None:
    global ran
    ran += 1
    with tempfile.TemporaryDirectory() as d:
        root = Path(d)
        if holdout is not None:
            files = {HOLDOUT: holdout, **files}
        for rel, body in files.items():
            p = root / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(body)
        (root / "scripts").mkdir(exist_ok=True)
        if allow is not None:
            (root / "scripts/linear-basis-allowlist.txt").write_text(allow)
        if repo:
            subprocess.run(["git", "init", "-q", d], check=True, env=ENV)
            if add:
                subprocess.run(["git", "-C", d, "add", "-A"], check=True, env=ENV)
        env = ENV if repo else {**ENV, "GIT_CEILING_DIRECTORIES": str(root.parent)}
        r = subprocess.run([sys.executable, str(CHECKER), "--root", d],
                           capture_output=True, text=True, env=env)
        out = r.stdout + r.stderr
        if r.returncode != want or says not in out:
            failures.append(f"{name}: exit {r.returncode}, want {want} saying {says!r}\n{out}")


A, T = "src/a.rs", "tests/t.rs"
USE = "let b = HallenBasis::Linear;\n"
OK = {A: USE}
LIST = f"{A}  # product: the flag\n"
NEW = "is not in scripts/linear-basis-allowlist.txt"

case("pass: a listed file", OK, LIST, 0, "1 listed files")
for i, spelled in enumerate([USE, 'basis = "hallen-linear"\n', 'f(d, hallen_basis="linear")\n',
                             "f(d, hallen_basis = 'linear')\n", "run --hallen-basis linear\n",
                             "// prose about HallenBasis::Linear\n",
                             "use crate::HallenBasis::{self, Linear, Pulse};\n",
                             "use nec_solver::HallenBasis::{\n    Pulse,\n    Linear,\n};\n",
                             "use nec_solver::{Segment, HallenBasis::{Linear as L}};\n",
                             "use nec_solver::HallenBasis::*;\n",
                             "use nec_solver::HallenBasis :: Linear;\n",
                             "use nec_solver::HallenBasis as B;\n",
                             "use nec_solver::{HallenBasis as B, Segment};\n",
                             "use nec_solver::HallenBasis::{self as B};\n",
                             "type B = nec_solver::HallenBasis;\n"]):
    case(f"fail: a new file, spelling {i}", {**OK, "x/new.py": spelled}, LIST, 1, NEW)
case("fail: a new file nobody added yet", {**OK, "x/new.py": USE}, LIST, 1, NEW, add=False)
case("pass: an ignored file", {**OK, ".gitignore": "out/\n", "out/log.txt": USE}, LIST, 0)
case("pass: a file that names only the pulse basis",
     {**OK, "x/p.py": 'f(d, hallen_basis="pulse")\nHallenBasis::Pulse\n'}, LIST, 0)
case("pass: imports that leave no name for the linear basis",
     {**OK, "x/p.rs": "use nec_solver::{HallenBasis, Linear};\nuse nec_solver::HallenBasis::{self, Pulse};\n"
                      "let b = HallenBasis::Pulse;\nfn f(b: HallenBasis) { b as u8; }\n"}, LIST, 0)
case("pass: the flag with pulse, as text and as the next argument",
     {**OK, "x/p.rs": 'run --hallen-basis pulse\n&["--hallen-basis", "pulse"]\n["--hallen-basis",\n    "pulse"]\n'},
     LIST, 0)
for i, spelled in enumerate(['["--hallen-basis", basis]\n', "`--hallen-basis` picks one\n",
                             '--hallen-basis pulse, then --hallen-basis linear\n',
                             '["--hallen-basis", "pulses"]\n']):
    case(f"fail: the flag without pulse after it {i}", {**OK, "x/p.rs": spelled}, LIST, 1, NEW)
case("fail: a stale entry", {**OK, "src/b.rs": "fn f() {}\n"},
     LIST + "src/b.rs  # product: r\n", 1, "no longer names the linear basis")
case("fail: an entry whose file is gone", OK, LIST + "src/b.rs  # product: r\n", 1, "or is gone")
case("fail: a duplicate entry", OK, LIST + LIST, 1, "listed twice")
case("fail: no reason", OK, f"{A}  # product\n", 1, "no `# <kind>: <reason>`")
case("fail: no kind", OK, f"{A}\n", 1, "no `# <kind>: <reason>`")
case("fail: an unknown kind", OK, f"{A}  # fine: r\n", 1, "unknown kind")

for name, rel, body in [("a tests directory", T, USE), ("a test_ file", "py/test_x.py", USE),
                        ("a _tests.rs file", "src/a_tests.rs", USE),
                        ("a test module", A, USE + "#[cfg(test)]\nmod tests {}\n")]:
    case(f"fail: product for {name}", {rel: body}, f"{rel}  # product: r\n", 1, "holds tests")
    case(f"pass: no-solve for {name}", {rel: body}, f"{rel}  # no-solve: r\n", 0)
case("fail: guarded without the call", {T: USE}, f"{T}  # guarded: r\n", 1, "assert_not_family_like(")
case("pass: guarded with the call", {T: "assert_not_family_like(&d, &s, f);\n" + USE},
     f"{T}  # guarded: r\n", 0)
case("fail: one-run without the call", {T: USE}, f"{T}  # one-run: r\n", 1, "may_start(")
case("pass: one-run with the call", {T: "may_start(g, r, n);\n" + USE}, f"{T}  # one-run: r\n", 0)
case("pass: named decks", {T: "A_DECK B_DECK\n" + USE}, f"{T}  # decks A_DECK, B_DECK: r\n", 0)
case("fail: a named deck is gone", {T: "A_DECK\n" + USE}, f"{T}  # decks A_DECK, B_DECK: r\n", 1,
     "['B_DECK']")
case("fail: docs that is code", OK, f"{A}  # docs: r\n", 1, "no .md file")
case("pass: docs", {"d.md": USE}, "d.md  # docs: r\n", 0)

case("fail: a registration without a result", OK, LIST, 1, "P2 has no result yet",
     holdout=DONE + "[[registered]]\nid = 'P2'\n[registered.forecast]\nx = 1\n")
case("fail: the first registration without a result", OK, LIST, 1, "H1 has no result yet",
     holdout="[[registered]]\nid = 'P1'\n[registered.result]\ncommit = 'b'\n")
WAITING = DONE + "[[registered]]\nid = 'P2'\n"
case("pass: unguarded, every registration has its result", {T: USE}, f"{T}  # unguarded: r\n", 0)
case("fail: unguarded beside a registration without one", {T: USE}, f"{T}  # unguarded: r\n", 1,
     "is listed as `unguarded` while P2 has no result", holdout=WAITING)
case("pass: every registration has its result, and says so", OK, LIST, 0, "all 2 registrations")
case("exit 2: no registrations file", OK, LIST, 2, "cannot be read", holdout=None)
case("exit 2: an unreadable registrations file", OK, LIST, 2, "cannot be read", holdout="[")

case("exit 2: no list", OK, None, 2, "is missing")
case("exit 2: nothing names it", {"src/b.rs": "x\n"}, "# empty\n", 2, "nothing was checked")
case("exit 2: no repository", OK, LIST, 2, "no file listing", repo=False)

if failures:
    print("\n".join(failures), file=sys.stderr)
    sys.exit(1)
print(f"check-linear-basis-uses self-test: {ran} cases")
