#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Known-pass / known-fail cases for `check-test-catalog-counts.py`'s row shape.

The failing cases are run WITHOUT `--rows-only`, so they prove the default
invocation, the one the gate runs, checks the shape before it measures (FND-510).

Run: python3 scripts/test-check-test-catalog-rows.py
"""

from __future__ import annotations

import subprocess
import sys
import tempfile
from pathlib import Path

CHECKER = Path(__file__).parent / "check-test-catalog-counts.py"
HEAD = "text\n\n| Test file | # | Validates | Gates |\n|:--|:--|:--|:--|\n"
GOOD = "| `a.rs` | 1 | x | FND-1 |\n"


def run(text: str, *flags: str) -> tuple[int, str]:
    with tempfile.TemporaryDirectory() as d:
        f = Path(d) / "catalog.md"
        f.write_text(text, encoding="utf-8")
        r = subprocess.run(
            [sys.executable, str(CHECKER), "--catalog", str(f), *flags],
            capture_output=True,
            text=True,
        )
        return r.returncode, r.stdout + r.stderr


failures: list[str] = []
for name, text in {
    "good rows": HEAD + GOOD,
    "an escaped pipe": HEAD + "| `a.rs` | 1 | `\\|Z\\|` | FND-1 |\n",
    "an empty last cell": HEAD + "| `a.rs` | 1 | x | |\n",
    "a second table of another width": HEAD + GOOD + "\n| a | b |\n|--|--|\n| 1 | 2 |\n",
}.items():
    code, out = run(text, "--rows-only")
    if code != 0:
        failures.append(f"{name}: must pass, exit {code}: {out}")
for name, row in {
    "a missing cell": "| `b.rs` | 1 | FND-2 — x |\n",
    "a pipe in a code span": "| `b.rs` | 1 | `|Z|²` | FND-2 |\n",
    "text appended after the closing pipe": "| `b.rs` | 1 | x | FND-2 |; more\n",
}.items():
    code, out = run(HEAD + GOOD + row)
    if code != 1 or "line 6: " not in out:
        failures.append(f"{name}: must fail naming line 6, exit {code}: {out}")

if failures:
    print("test-check-test-catalog-rows: FAILED")
    for f in failures:
        print(f"  - {f}")
    sys.exit(1)
print("test-check-test-catalog-rows: OK — 4 passing and 3 failing cases")
