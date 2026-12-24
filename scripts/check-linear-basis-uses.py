#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""List every file that can ask for the linear Hallén basis, and hold the list closed.

The Hallén gate reserves antennas (FND-504/505; PR 9 spec sec. 7, 15.14, 16): no
process may solve one in the linear basis before its registration's one run. The
content guard `assert_not_family_like` compares a deck with them, but only where a
test calls it; pytest, the worker's tests and a shell line never do. So every file of
the repository that contains a spelling of the linear basis is listed in
`scripts/linear-basis-allowlist.txt` with how its decks are kept off the reserved
families, and a file that is not listed fails.

The spellings: `HallenBasis::Linear` and the imports that hide it (`HallenBasis::{self,
Linear}`, `HallenBasis::*`, `HallenBasis as B`, `type B = HallenBasis`), `hallen-linear` (the
worker's string),
`hallen_basis="linear"` (Python, either quote, any spacing) and `--hallen-basis`, unless
`pulse` follows it directly (as text or as the next argument): most tests about the pulse
basis name it so since it stopped being the default.
Comments count: a file that only mentions one is listed as such.

An entry is `<path>  # <kind>: <reason>`. The kinds, and what is checked of each:

  * `product`  no test code asks for the basis: the file is not under a tests
               directory and is no Rust file with a `#[cfg(test)]` module;
  * `docs`     prose: the file is a `.md`;
  * `data`     read by a test that is listed itself;
  * `no-solve` the file has tests, and none of them solves in the linear basis;
  * `guarded`  the file calls `assert_not_family_like(`, before every linear solve;
  * `one-run`  the file is the gate's harness and calls `may_start(`;
  * `decks A, B`  no guard can be called there: the decks solved in the linear basis,
               compared by hand with the families and named here. Each name must still
               occur in the file.

  * `unguarded`  the file solves in the linear basis and calls no guard: as with the
               default-basis decks above, right only while every registration has its
               result, and refused beside one that has not.

An entry whose file no longer contains a spelling, or no longer exists, fails: the
list is the census and must stay exact.

It does NOT list the files that solve in linear by naming no basis. That is the default
since FND-504's PR 11, so nearly every test does, and no list of them could be kept. They
need no guard while no antenna is reserved, that is while every registration of the gate
(`apps/nec-cli/tests/data/hallen-gate/holdout.toml`) has its result. The checker therefore
reads that file too and fails on a registration without one: until its one run is spent,
any test, worker or shell line may solve its antennas by default, and the guard has to be
asked again of the default-basis decks first.

It is NOT complete, on purpose. It reads no deck: whether a listed file's decks are
like a reserved family is the reason's claim, and the guard's where it is called. It
does not see a flag typed in a shell, nor a spelling not listed above (a string built at run time, a wrapper's own name).

Usage:
    check-linear-basis-uses.py [--root DIR]
Exit 0 clean, 1 on any violation (each printed), 2 if the list, the registrations or the
file listing is missing or no file matches at all (a scan that finds nothing must not pass).
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ALLOWLIST = Path("scripts/linear-basis-allowlist.txt")
REGISTRATIONS = Path("apps/nec-cli/tests/data/hallen-gate/holdout.toml")
# An import can leave a bare `Linear` or another name for the type in the file, so the import
# itself is a spelling: `HallenBasis::{self, Linear}`, `HallenBasis::*`, and any renaming.
SPELLING = re.compile(
    r"""HallenBasis\s*::\s*(?:Linear\b|\*|\{[^}]*\b(?:Linear\b|self\s+as\b))"""
    r"""|\bHallenBasis\s+as\s|\btype\s+\w+\s*=\s*[\w:\s]*\bHallenBasis\b"""
    r"""|hallen-linear|hallen_basis\s*=\s*["']linear["']"""
    r"""|--hallen-basis(?!["'\s,=\\]*pulse\b)""")
# The checker, its self-test and its list name the spellings to look for them.
SELF = {"scripts/check-linear-basis-uses.py", "scripts/test-check-linear-basis-uses.py",
        ALLOWLIST.as_posix()}
KINDS = {"product", "docs", "data", "no-solve", "guarded", "one-run", "unguarded"}


def files(root: Path) -> list[str]:
    """Tracked files, and new ones git does not ignore: a file is seen before its commit."""
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    r = subprocess.run(["git", "-C", str(root), "ls-files", "-z", "-c", "-o", "--exclude-standard"],
                       capture_output=True, env=env)
    if r.returncode:
        raise RuntimeError(r.stderr.decode(errors="replace").strip())
    return sorted({f for f in r.stdout.decode().split("\0") if f})


def is_test(rel: str, text: str) -> bool:
    parts = rel.split("/")
    return ("tests" in parts[:-1] or parts[-1].startswith("test_") or parts[-1].endswith("_tests.rs")
            or (rel.endswith(".rs") and "#[cfg(test)]" in text))


def kind_error(rel: str, text: str, kind: str) -> str | None:
    if kind.startswith("decks "):
        names = [n.strip() for n in kind[len("decks "):].split(",")]
        gone = [n for n in names if not n or n not in text]
        return f"names decks that do not occur in it: {gone}" if gone else None
    if kind not in KINDS:
        return f"unknown kind {kind!r} (one of {sorted(KINDS)} or `decks <names>`)"
    if kind == "product" and is_test(rel, text):
        return "is listed as `product` and holds tests: say how their decks are kept off the families"
    if kind == "docs" and not rel.endswith(".md"):
        return "is listed as `docs` and is no .md file"
    if kind == "guarded" and "assert_not_family_like(" not in text:
        return "is listed as `guarded` and calls no assert_not_family_like("
    if kind == "one-run" and "may_start(" not in text:
        return "is listed as `one-run` and calls no may_start("
    return None


def open_registrations(text: str) -> tuple[list[str], int]:
    """The registrations of the gate without a result, and how many there are in all.
    The file's top level is the first one (H1), the rest are `[[registered]]`."""
    top = tomllib.loads(text)
    every = [(top.get("id", "H1"), top)] + [(r.get("id", "?"), r) for r in top.get("registered", [])]
    return [i for i, r in every if "result" not in r], len(every)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=".", type=Path)
    root = ap.parse_args().root
    allow = root / ALLOWLIST
    if not allow.is_file():
        print(f"check-linear-basis-uses: {allow} is missing", file=sys.stderr)
        return 2
    try:
        listing = files(root)
    except (RuntimeError, OSError) as e:
        print(f"check-linear-basis-uses: no file listing: {e}", file=sys.stderr)
        return 2

    try:
        waiting, registered = open_registrations((root / REGISTRATIONS).read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError) as e:
        print(f"check-linear-basis-uses: the gate's registrations cannot be read: {e}", file=sys.stderr)
        return 2

    problems: list[str] = [
        f"{REGISTRATIONS}: {i} has no result yet, and the default basis is linear: any test that names no "
        "basis may solve its antennas before their one run. Hold the default-basis decks to "
        "assert_not_family_like (or run the registration first)" for i in waiting]
    entries: dict[str, tuple[int, str]] = {}
    for n, raw in enumerate(allow.read_text(encoding="utf-8").splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        path, _, rest = line.partition("#")
        path = path.strip()
        kind, sep, reason = rest.strip().partition(": ")
        if not sep or not reason.strip():
            problems.append(f"{ALLOWLIST}:{n}: {path}: no `# <kind>: <reason>`")
        if path in entries:
            problems.append(f"{ALLOWLIST}:{n}: {path} listed twice (first line {entries[path][0]})")
        entries[path] = (n, kind.strip())

    seen: set[str] = set()
    for rel in listing:
        p = root / rel
        if rel in SELF or not p.is_file():
            continue
        text = p.read_bytes().decode("utf-8", errors="replace")
        hit = SPELLING.search(text)
        if not hit:
            continue
        seen.add(rel)
        if rel not in entries:
            line = text.count("\n", 0, hit.start()) + 1
            problems.append(
                f"{rel}:{line}: names the linear basis ({hit.group()!r}) and is not in {ALLOWLIST}: "
                "list it with how its decks are kept off the reserved antennas (FND-504/505)")
            continue
        n, kind = entries[rel]
        err = kind_error(rel, text, kind)
        if kind == "unguarded" and waiting:
            err = f"is listed as `unguarded` while {', '.join(waiting)} has no result"
        if err:
            problems.append(f"{ALLOWLIST}:{n}: {rel} {err}")
    for path, (n, _) in entries.items():
        if path not in seen:
            problems.append(f"{ALLOWLIST}:{n}: {path} no longer names the linear basis (or is gone); "
                            "delete its line")

    for p in problems:
        print(p, file=sys.stderr)
    if problems:
        return 1
    if not seen:
        print("check-linear-basis-uses: no file names the linear basis; nothing was checked",
              file=sys.stderr)
        return 2
    print(f"linear-basis uses OK: {len(seen)} listed files, none new and none stale; "
          f"all {registered} registrations have their result, so decks solved in linear by default "
          "need no guard (they are not listed)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
