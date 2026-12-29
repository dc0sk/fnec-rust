#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Refuse a hand-built scratch path in the CLI's integration tests.

Tests in one binary run in parallel, so a scratch file's name must be unique
per call, and a name keyed on the clock is not: two `SystemTime::now()` reads
returned the same nanosecond, one test's load file replaced another's, and a
test that had to see a refusal solved a valid load (FND-319; FND-001 was the
same collision in `exec_modes`). `common::TempDeck` now owns uniqueness (pid +
counter, `create_new`). A file that calls `std::env::temp_dir()` itself carries
its own copy of the rule, and a sentence asking for `TempDeck` cannot see a new
one. A grep can.

What it sees (FND-352). The gate used to match one spelling, `temp_dir(`, and seven
files that built their paths another way passed it. It now matches two kinds of
thing, on any line outside a `//` comment:

  * a path ROOT a test must not name itself: `temp_dir(`, `CARGO_TARGET_TMPDIR`,
    `OUT_DIR`, a `.tmp/` directory, a string literal that begins `"/tmp`;
  * a link or copy PRIMITIVE: `symlink(`, `hard_link(`, `fs::copy(` — `fs::copy`
    opens its destination with truncation, and with the destination a symlink to
    the binary under test it emptied the binary (FND-410). Aliases come from
    `common::TempAlias`, copies from `common::copy_new`;
  * `mkdir` in a stand-in's shell script. As a claim that only one of several
    racers may win it does not hold everywhere: uutils' `mkdir` was measured to let
    two succeed (FND-244), and tests that used it passed locally and failed in CI
    (FND-566; there the cause is suspected, not measured). Use the shell's own
    exclusive create: `(set -C; : > "$claim") 2>/dev/null`. `mkdir -p` claims
    nothing and passes.

It is NOT complete, by design and on purpose: a new root spelled some other way
and written with `fs::write` passes. The complete form (ban every creation
primitive outside `common/mod.rs`) is a 35-file migration of legitimate writes
inside a `TempDir`, and was not judged worth it for a low finding; the list above
is what the tree used, plus the three primitives that did damage. Add a pattern
the day a new spelling appears, with a self-test case.

Scanned: every `.rs` file under `apps/nec-cli/tests/`, and no other directory: the unit
tests of `crates/nec_worker` are out of scope. Exempt: `common/mod.rs`,
the owner, and the files listed in `scripts/scratch-paths-allowlist.txt` (42
predated this gate; all but `temp_deck_contract.rs`, which tests the guards'
primitives on known paths, moved onto `TempDeck` / `TempDir` / `TempAlias`,
FND-320, FND-352, FND-410). The list may only shrink: an entry whose file
matches no pattern, or no longer exists, is itself an error, so a migrated file
must leave the list in the same change. Line comments are stripped first, so
prose naming a pattern is not a use of it.

Usage:
    check-scratch-paths.py [--root DIR]
Exit 0 clean, 1 on any violation (each printed), 2 if the scanned directory or
the owner is missing (a gate that scans nothing must not pass).
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

TESTS = Path("apps/nec-cli/tests")
OWNER = TESTS / "common" / "mod.rs"
ALLOWLIST = Path("scripts/scratch-paths-allowlist.txt")
# (pattern, what it is). Keep the limit stated in the docstring honest.
PATTERNS = [
    (re.compile(r"\btemp_dir\s*\("), "temp_dir()"),
    (re.compile(r"\bCARGO_TARGET_TMPDIR\b"), "CARGO_TARGET_TMPDIR"),
    (re.compile(r"\bOUT_DIR\b"), "OUT_DIR"),
    (re.compile(r"\.tmp/"), "a .tmp/ directory"),
    (re.compile(r'"/tmp\b'), 'a "/tmp literal'),
    (re.compile(r"\bsymlink\s*\("), "symlink()"),
    (re.compile(r"\bhard_link\s*\("), "hard_link()"),
    (re.compile(r"\bfs::copy\s*\("), "fs::copy()"),
    (re.compile(r"\bmkdir\s+(?!-p\b)[^\s(]"), "a shell mkdir (claim a role with `set -C`)"),
]


def strip_comment(line: str) -> str:
    """The line up to a `//` that is outside a string literal."""
    in_str = False
    i = 0
    while i < len(line):
        c = line[i]
        if c == "\\" and in_str:
            i += 2
            continue
        if c == '"':
            in_str = not in_str
        elif not in_str and line.startswith("//", i):
            return line[:i]
        i += 1
    return line


def calls(path: Path) -> list[tuple[int, str]]:
    """(1-based line, what matched) of `path`'s lines that match a pattern, outside a comment."""
    out = []
    for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        code = strip_comment(line)
        for pattern, what in PATTERNS:
            if pattern.search(code):
                out.append((n, what))
    return out


def read_allowlist(path: Path) -> tuple[dict[str, int], list[str]]:
    """Entries (path -> line number) and format problems."""
    entries: dict[str, int] = {}
    problems: list[str] = []
    for n, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        entry, sep, reason = line.partition("#")
        entry = entry.strip()
        if not sep or not reason.strip():
            problems.append(f"{path}:{n}: {entry!r} gives no reason (`<path>  # <reason>`)")
        if entry in entries:
            problems.append(f"{path}:{n}: {entry} listed twice (first line {entries[entry]})")
        entries[entry] = n
    return entries, problems


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=".", type=Path)
    root = ap.parse_args().root
    tests, owner, allow = root / TESTS, root / OWNER, root / ALLOWLIST
    for p in (tests, owner, allow):
        if not p.exists():
            print(f"check-scratch-paths: {p} is missing; nothing to check", file=sys.stderr)
            return 2

    allowed, problems = read_allowlist(allow)
    seen: set[str] = set()
    for f in sorted(tests.rglob("*.rs")):
        rel = f.relative_to(root).as_posix()
        if f == owner:
            continue
        lines = calls(f)
        if not lines:
            continue
        seen.add(rel)
        if rel not in allowed:
            for n, what in lines:
                problems.append(
                    f"{rel}:{n}: builds a scratch path or alias by hand ({what}); use "
                    f"common::TempDeck / TempDir / TempAlias, which own the name's uniqueness "
                    f"(FND-319, FND-352)"
                )
    for entry, n in sorted(allowed.items(), key=lambda e: e[1]):
        if entry not in seen:
            problems.append(
                f"{ALLOWLIST}:{n}: {entry} no longer matches any scratch-path pattern (or is gone); "
                f"delete its line — the list only shrinks"
            )

    if problems:
        for p in problems:
            print(p, file=sys.stderr)
        return 1
    print(f"scratch paths OK — {len(seen)} allowlisted file(s), no new hand-built path")
    return 0


if __name__ == "__main__":
    sys.exit(main())
