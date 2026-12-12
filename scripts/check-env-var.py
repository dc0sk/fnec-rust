#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Refuse an environment read that takes a value which is not valid Unicode for unset.

`std::env::var` returns `Err` both for an unset variable and for one set to bytes
that are not valid Unicode, and every override reader in the workspace took any
`Err` for unset: `FNEC_SWEEP_MEMORY_BUDGET_MB=$'\\xff'` ran on the host's budget
and `FNEC_HALLEN_REL_RESIDUAL_CAVEAT=$'\\xff'` on the default threshold, with
nothing said, while `='x'` was refused (FND-436). Every override now goes through
`nec_solver::validate::env_override`, which refuses such a value; this gate is
what stops a sixth reader. A sentence cannot see one. A grep can.

Matched (comments and everything from a file's first `#[cfg(test)]` on skipped):
  * `env::var(`            — the reader itself;
  * `env::vars(`           — which panics on such a value;
  * `use std::env::var` / `use std::env::{…, var, …}` — `var(` called bare;
  * `var_os(…)` converted with `into_string`, `to_str` or `to_string_lossy`
    in the same statement — the same loss by another spelling (FND-352: a ban
    on one spelling is a ban on none).
A lossless `var_os` (a path kept as `OsString`) is not matched.

Scanned: every `.rs` file under `crates/`, `apps/` and `bindings/`, outside
`target/` and integration-test directories (`<top>/<crate>/tests/`).

Allowed: the sites in ALLOWED below, each with its reason. An entry whose file
exists and that matches nothing fails the gate too, so the list cannot outlive
the code it excuses.

Usage:
    check-env-var.py [--root DIR]
Exit 0 clean, 1 on any match or stale entry, 2 if no `.rs` file was scanned.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

SCAN_DIRS = ("crates", "apps", "bindings")

# (path, text on the matched line, reason)
ALLOWED: list[tuple[str, str, str]] = [
    ("crates/nec_solver/src/validate.rs", "std::env::var(name)",
     "env_override itself: the one reader that tells unset from not Unicode"),
    ("apps/nec-cli/src/main.rs", 'std::env::var("HOSTNAME")',
     "a label for the bench record: falling back to the next name is right"),
    ("apps/nec-cli/src/main.rs", 'std::env::var("COMPUTERNAME")',
     "a label for the bench record: falling back to `unknown` is right"),
    ("apps/nec-cli/build.rs", 'std::env::var("FNEC_BUILD_COMMIT")',
     "build time: a value that is not Unicode falls back to git's commit"),
    ("crates/nec_accel/src/wgpu_device.rs", 'std::env::var("RUST_LOG")',
     "a log filter, severity nil; nec_accel does not depend on nec_solver"),
    ("crates/nec_accel/src/gpu_test.rs", "std::env::var(GPU_REQUIRED_ENV)",
     "a flag compared with \"1\": not Unicode is not \"1\", as any other value"),
    ("crates/nec_accel/src/gpu_test.rs", "std::env::var(RERUN_LOG_ENV)",
     "test infrastructure's re-run log path; a path that is not Unicode writes no log (low, FND-436 review)"),
    ("crates/nec_accel/src/kernel_reference.rs", 'std::env::var_os("FNEC_GPU_BENCH")',
     "a flag compared with \"1\": not Unicode is not \"1\", as any other value"),
]

LINE_PATTERNS: list[tuple[str, re.Pattern[str]]] = [
    ("env::var(", re.compile(r"\benv::var\s*\(")),
    ("env::vars(", re.compile(r"\benv::vars(?:_os)?\s*\(")),
    ("bare `var` imported", re.compile(r"\buse\s+std::env::(?:var\b|\{[^}]*\bvar\b)")),
]
# Over a statement, which may span lines: `var_os(...)` to the next `;`.
VAR_OS_LOSSY = re.compile(r"var_os\s*\([^;]*?\.(?:into_string|to_str|to_string_lossy)\s*\(", re.S)


def code_lines(text: str) -> list[str]:
    """The file's lines up to its first `#[cfg(test)]`, line comments blanked."""
    out = []
    for line in text.splitlines():
        if line.strip().startswith("#[cfg(test)]"):
            break
        out.append("" if line.strip().startswith("//") else line)
    return out


def exempt(rel: Path) -> bool:
    parts = rel.parts
    return "target" in parts or (len(parts) > 3 and parts[2] == "tests")


def scan(root: Path) -> tuple[int, list[str], set[int]]:
    scanned = 0
    hits: list[str] = []
    used: set[int] = set()
    for top in SCAN_DIRS:
        base = root / top
        if not base.is_dir():
            continue
        for path in sorted(base.rglob("*.rs")):
            rel = path.relative_to(root)
            if exempt(rel):
                continue
            scanned += 1
            lines = code_lines(path.read_text(encoding="utf-8"))
            found: list[tuple[int, str]] = []
            for n, line in enumerate(lines, 1):
                for name, pat in LINE_PATTERNS:
                    if pat.search(line):
                        found.append((n, name))
                        break
            text = "\n".join(lines)
            for m in VAR_OS_LOSSY.finditer(text):
                found.append((text.count("\n", 0, m.start()) + 1, "var_os converted to text"))
            for n, name in found:
                line = lines[n - 1]
                allowed = [
                    i for i, (p, needle, _) in enumerate(ALLOWED)
                    if p == rel.as_posix() and needle in line
                ]
                if allowed:
                    used.update(allowed)
                else:
                    hits.append(f"{rel.as_posix()}:{n}: {name}: {line.strip()}")
    return scanned, hits, used


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent)
    args = ap.parse_args()
    scanned, hits, used = scan(args.root)
    if scanned == 0:
        print(f"check-env-var: no .rs file under {args.root}", file=sys.stderr)
        return 2
    # Only where the entry's file exists: the self-test's scratch trees hold none.
    stale = [
        ALLOWED[i] for i in range(len(ALLOWED))
        if i not in used and (args.root / ALLOWED[i][0]).is_file()
    ]
    if hits:
        print(
            "an environment read that takes a value which is not valid Unicode for unset "
            "(use nec_solver::validate::env_override, or allow it in scripts/check-env-var.py "
            "with a reason):",
            file=sys.stderr,
        )
        for h in hits:
            print(f"  {h}", file=sys.stderr)
    if stale:
        print("allow-list entries that match nothing (remove them):", file=sys.stderr)
        for p, needle, _ in stale:
            print(f"  {p}: {needle}", file=sys.stderr)
    return 1 if hits or stale else 0


if __name__ == "__main__":
    sys.exit(main())
