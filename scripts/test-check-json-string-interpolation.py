#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Known-pass / known-fail cases for `check-json-string-interpolation.py`.

A pattern-ban gate that matches nothing passes every tree, so each spelling an
unescaped JSON string was actually written in on this repo before FND-431 is
planted in a scratch tree here and must fail it; the sanctioned forms and the
exemptions (`tests/`, `#[cfg(test)]` onward, comments, `target/`) must pass; and
a tree with no `.rs` file must exit 2, not 0.

Run: python3 scripts/test-check-json-string-interpolation.py
"""

from __future__ import annotations

import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).parent
CHECKER = HERE / "check-json-string-interpolation.py"
SRC = "apps/nec-cli/src/x.rs"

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


CLEAN = 'fn f() { let n = 1; }\n'

# The spellings main carried at f99e31c, one per case (known-fail).
for name, line in [
    ("bench positional", r'eprintln!("bench_json:{{\"target\":\"{}\",\"run\":{}}}", t, r);'),
    ("caveat named", r'.map(|c| format!(",\"caveat\":\"{c}\""))'),
    ("continuation line", r'         \"normalized_to\":\"{}\",\"zn_re\":{},\"zn_im\":{}}}",'),
    ("text before the interpolation",
     r'format!(r#"{{"error_code":"internal","error_message":"serialization error: {e}"}}"#)'),
    ("raw constant", r'writeln!(w, r#"{{"task_id":"{UNKNOWN_TASK_ID}"}}"#);'),
    ("Debug, raw", r'println!(r#"{{"adapter":{{"name":{name:?},"backend":{b:?}}}}}"#);'),
    ("Debug, escaped positional", r'println!("{{\"name\":{:?}}}", n);'),
    ("space after the colon", r'format!("{{\"deck\": \"{}\"}}", d)'),
]:
    expect(f"fail: {name}", {SRC: line + "\n"}, 1)

# Each scanned top-level directory, examples included (known-fail).
BAD = r'format!("{{\"deck\":\"{d}\"}}")' + "\n"
for top in ("apps/nec-cli/examples/e.rs", "crates/nec_worker/src/w.rs", "bindings/fnec_py/src/lib.rs"):
    expect(f"fail: scanned {top}", {top: BAD}, 1)
# A `tests` module under src/ is not the integration-test directory.
expect("fail: src/tests/ module", {"apps/nec-cli/src/tests/m.rs": BAD}, 1)
# Lines before a test module are still scanned.
expect("fail: above #[cfg(test)]", {SRC: BAD + "#[cfg(test)]\nmod t {}\n"}, 1)

# Known-pass.
for name, line in [
    ("value from json_str", r'format!("{{\"deck\":{},\"run\":{}}}", json_str(d), r)'),
    ("constant value", r'format!("{{\"status\":\"ok\",\"run\":{r}}}")'),
    ("literal braces", r'format!(r#"{{"a":"{{x}}"}}"#)'),
    ("json! macro", r'serde_json::json!({ "error_message": format!("e: {e}") })'),
    ("worker literal", r'input.push_str("{\"cmd\":\"shutdown\"}\n");'),
    ("plain message", r'eprintln!("unknown key \"{k}\" in {path}");'),
    ("Debug outside JSON", r'eprintln!("got {x:?}");'),
    ("contains a colon", r'if s.contains(":") { f(); }'),
]:
    expect(f"pass: {name}", {SRC: line + "\n"}, 0)
expect("pass: line comment", {SRC: "// " + BAD}, 0)
expect("pass: after #[cfg(test)]", {SRC: CLEAN + "#[cfg(test)]\nmod t {\n    " + BAD + "}\n"}, 0)
expect("pass: integration test", {"apps/nec-cli/tests/t.rs": BAD, SRC: CLEAN}, 0)
expect("pass: crate integration test", {"crates/nec_worker/tests/t.rs": BAD, SRC: CLEAN}, 0)
expect("pass: target dir", {"crates/target/x.rs": BAD, SRC: CLEAN}, 0)
expect("pass: outside scanned dirs", {"studies/x.rs": BAD, SRC: CLEAN}, 0)

# Nothing scanned: the wrong root, which must not pass.
expect("exit 2: no .rs file", {"README.md": "x\n"}, 2)

if failures:
    print(f"test-check-json-string-interpolation: {len(failures)} of {ran} cases failed:")
    for f in failures:
        print(f"  {f}")
    sys.exit(1)
print(f"test-check-json-string-interpolation: {ran} cases passed")
