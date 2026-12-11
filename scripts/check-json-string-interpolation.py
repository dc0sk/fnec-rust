#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Refuse a value interpolated into a hand-written JSON string without escaping.

The CLI wrote JSON strings four ways (FND-431): `bench.rs` escaped `\\` and `"`
only, `converge` added `\\n`, a record's `caveat` and `input_impedance.normalized_to`
escaped nothing, the worker's serialisation fallback put an error's text in raw,
and an example quoted with `{:?}` (Rust `Debug`, whose `\\u{7f}` and `\\0` are not
JSON). The bench line's deck path is the user's, so a tab in a file name wrote a
record no strict parser reads and a line feed forged a second line. Every site now
goes through one writer (`json_write::json_str`, or serde's `json!`/`Value`); this
gate is what stops the next unescaped one. A sentence in a PR cannot see it.

Matched, per line, with a JSON key before the value:
  * `\\"key\\":\\"…{x}…\\"` — an interpolation inside a quoted value, escaped form;
  * `"key":"…{x}…"` — the same inside a raw string (`r#"…"#`);
  * `"key":{x:?}` / `\\"key\\":{:?}` — `Debug` used as a JSON quoter.
`{{` is a literal brace, not an interpolation. A value written as `\\"key\\":{}`
with the argument from `json_str` is the sanctioned form and does not match.

Scanned: every `.rs` file under `crates/`, `apps/` and `bindings/` (examples
included), outside `target/`. Exempt: integration-test directories
(`<top>/<crate>/tests/`), and a file's lines from its first `#[cfg(test)]` on —
test code builds expected JSON by hand on purpose. Lines whose code starts with
`//` are skipped.

Usage:
    check-json-string-interpolation.py [--root DIR]
Exit 0 clean, 1 on any match (each printed as path:line), 2 if no `.rs` file was
scanned (a gate that scans nothing must not pass).
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

SCAN_DIRS = ("crates", "apps", "bindings")

# An interpolation: `{` not part of `{{`, and not followed by `{` or `}`-less junk.
_INTERP = r"(?<!\{)\{(?!\{)"
PATTERNS: list[tuple[str, re.Pattern[str]]] = [
    ("unescaped interpolation in a JSON string", re.compile(r'\\"\w+\\":\s*\\"(?:(?!\\").)*?' + _INTERP)),
    ("unescaped interpolation in a raw JSON string", re.compile(r'"\w+":\s*"(?:(?!").)*?' + _INTERP)),
    ("Debug used as a JSON quoter", re.compile(r'\\?"\w+\\?":\s*\{[^{}]*:\?\}')),
]


def scan_file(path: Path, rel: str) -> list[str]:
    hits = []
    for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        stripped = line.strip()
        if stripped.startswith("#[cfg(test)]"):
            break
        if stripped.startswith("//"):
            continue
        for name, pat in PATTERNS:
            if pat.search(line):
                hits.append(f"{rel}:{n}: {name}: {stripped}")
                break
    return hits


def exempt(rel: Path) -> bool:
    parts = rel.parts
    integration_test = len(parts) > 3 and parts[2] == "tests"
    return "target" in parts or integration_test


def scan(root: Path) -> tuple[int, list[str]]:
    scanned = 0
    hits: list[str] = []
    for top in SCAN_DIRS:
        base = root / top
        if not base.is_dir():
            continue
        for path in sorted(base.rglob("*.rs")):
            rel = path.relative_to(root)
            if exempt(rel):
                continue
            scanned += 1
            hits.extend(scan_file(path, rel.as_posix()))
    return scanned, hits


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent)
    args = ap.parse_args()
    scanned, hits = scan(args.root)
    if scanned == 0:
        print(f"check-json-string-interpolation: no .rs file under {args.root}", file=sys.stderr)
        return 2
    if hits:
        print(
            "a value interpolated into a hand-written JSON string without escaping "
            "(write `\\\"key\\\":{}` with `json_write::json_str(..)`, or use serde_json::json!):",
            file=sys.stderr,
        )
        for h in hits:
            print(f"  {h}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
