#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Known-pass / known-fail cases for `check-env-var.py`.

A pattern-ban gate that matches nothing passes every tree, so each spelling a
lossy environment read can take is planted in a scratch tree here and must fail
it (the five readers main carried before FND-436 among them); the sanctioned and
lossless forms and the exemptions must pass; an allow-list entry whose file
exists and matches nothing must fail; and a tree with no `.rs` file must exit 2.

Run: python3 scripts/test-check-env-var.py
"""

from __future__ import annotations

import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).parent
CHECKER = HERE / "check-env-var.py"
SRC = "apps/nec-cli/src/x.rs"
CLEAN = "fn f() { let n = 1; }\n"

failures: list[str] = []
ran = 0


def run(files: dict[str, str]) -> int:
    with tempfile.TemporaryDirectory() as d:
        root = Path(d)
        for rel, text in files.items():
            p = root / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(text)
        r = subprocess.run(
            [sys.executable, str(CHECKER), "--root", str(root)], capture_output=True, text=True
        )
        return r.returncode


def expect(name: str, files: dict[str, str], want: int) -> None:
    global ran
    ran += 1
    got = run(files)
    if got != want:
        failures.append(f"{name}: exit {got}, want {want}")


# Known-fail: the spellings main carried at 1e7401f, and the others.
for name, code in [
    ("match on env::var", 'match std::env::var(NAME) { Ok(r) => r, Err(_) => d }'),
    ("if let Ok env::var", 'if let Ok(v) = std::env::var("FNEC_SWEEP_MEMORY_BUDGET_MB") {}'),
    ("else-if env::var", '} else if let Ok(raw) = std::env::var("FNEC_SIN_FALLBACK_REL_MAX") {'),
    ("imported env", 'use std::env;\nfn f() { let _ = env::var("X"); }'),
    ("env::vars", "for (k, v) in std::env::vars() {}"),
    ("env::vars_os", "for (k, v) in std::env::vars_os() {}"),
    ("bare var imported", "use std::env::var;\nfn f() { let _ = var(\"X\"); }"),
    ("bare var in a group", "use std::env::{args, var};"),
    ("var_os into_string", 'let v = std::env::var_os("X").and_then(|v| v.into_string().ok());'),
    ("var_os into_string over lines",
     'let v = std::env::var_os("X")\n    .and_then(|v| v.into_string().ok())\n    .is_some();'),
    ("var_os to_str", 'let v = std::env::var_os("X").as_deref().and_then(|v| v.to_str());'),
    ("var_os lossy", 'let v = std::env::var_os("X").map(|v| v.to_string_lossy().into_owned());'),
]:
    expect(f"fail: {name}", {SRC: code + "\n"}, 1)

BAD = 'let _ = std::env::var("X");\n'
for top in ("crates/nec_solver/src/v.rs", "apps/nec-cli/build.rs", "bindings/fnec_py/src/lib.rs",
            "apps/nec-gui/src/g.rs"):
    expect(f"fail: scanned {top}", {top: BAD}, 1)
expect("fail: above #[cfg(test)]", {SRC: BAD + "#[cfg(test)]\nmod t {}\n"}, 1)
# An allowed site's text in another file is not allowed.
expect("fail: allowed text in another file", {SRC: 'let h = std::env::var("HOSTNAME");\n'}, 1)
# An allow-list entry whose file exists and matches nothing.
expect("fail: stale allow-list entry", {"apps/nec-cli/build.rs": CLEAN}, 1)

# Known-pass.
for name, code in [
    ("the helper", 'match nec_solver::validate::env_override(NAME)? { Some(r) => r, None => d }'),
    ("lossless var_os", 'let p = std::env::var_os("HOME").map(PathBuf::from);'),
    ("var_os is_some", 'let on = std::env::var_os("WGPU_VALIDATION").is_some();'),
    ("set_var", 'std::env::set_var("X", "1");'),
    ("var_os then to_str later",
     'let p = std::env::var_os("HOME");\nlet s = other.to_str();'),
]:
    expect(f"pass: {name}", {SRC: code + "\n"}, 0)
expect("pass: line comment", {SRC: "// " + BAD}, 0)
expect("pass: after #[cfg(test)]", {SRC: CLEAN + "#[cfg(test)]\nmod t {\n    " + BAD + "}\n"}, 0)
expect("pass: integration test", {"apps/nec-cli/tests/t.rs": BAD, SRC: CLEAN}, 0)
expect("pass: target dir", {"crates/target/x.rs": BAD, SRC: CLEAN}, 0)
expect("pass: allowed site", {"apps/nec-cli/build.rs":
                              'let c = match std::env::var("FNEC_BUILD_COMMIT") {\n'}, 0)
expect("pass: outside scanned dirs", {"studies/x.rs": BAD, SRC: CLEAN}, 0)

expect("exit 2: no .rs file", {"README.md": "x\n"}, 2)

if failures:
    print(f"test-check-env-var: {len(failures)} of {ran} cases failed:")
    for f in failures:
        print(f"  {f}")
    sys.exit(1)
print(f"test-check-env-var: {ran} cases passed")
