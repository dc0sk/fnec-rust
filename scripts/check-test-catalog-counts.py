#!/usr/bin/env python3
"""Check `docs/project/test-catalog.md`'s counts against the real test binaries.

The catalog's per-crate unit-test table and its totals were hand-maintained and
drifted by more than a factor of two: it claimed ~532 `#[test]` functions and
"539 passing across 53 test binaries" while the workspace had grown past 1000
(FND-065, FND-143). A count typed by hand is a claim; this makes it a check.

The numbers come from `cargo test --workspace -- --list`, which enumerates what
the harness will actually run — not from grepping for `#[test]`, which misses
macro-generated cases and counts commented-out ones.

Note the configuration matters and is recorded in the doc: run under
`--workspace`, feature unification turns on `nec_accel/wgpu`, which adds four
lib tests that a bare `cargo test -p nec_accel` does not build at all.

Usage:
    python3 scripts/check-test-catalog-counts.py           # check, exit 1 on drift
    python3 scripts/check-test-catalog-counts.py --list-only  # print measured counts
    python3 scripts/check-test-catalog-counts.py --rows-only  # table shape only, no cargo
    … --catalog FILE                                          # another file (self-test)

Every table row must have its header's cell count (FND-510): GitHub drops the
cells past the header's and leaves a short row's last column blank, and this
script reads its counts by cell position.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CATALOG = ROOT / "docs/project/test-catalog.md"

# Table row label -> cargo package name whose *unit* (src/) tests it counts.
UNIT_ROWS = {
    "nec_solver": "nec_solver",
    "nec_worker": "nec_worker",
    "nec_report": "nec_report",
    "nec_accel": "nec_accel",
    "nec_parser": "nec_parser",
    "nec_project": "nec_project",
    "nec_model": "nec_model",
    "nec-gui": "nec_gui",
    "apps/nec-cli": "fnec",
}


def row_shape_problems(text: str) -> list[str]:
    """Table rows whose cell count is not their header's (FND-510).

    Cells are split on every unescaped `|`, inside a code span too: GitHub's
    tables do not let a code span protect one.
    """
    problems: list[str] = []
    want: int | None = None
    for n, line in enumerate(text.splitlines(), 1):
        row = line.strip()
        if not row.startswith("|"):
            want = None
            continue
        cells = len(re.split(r"(?<!\\)\|", row.removesuffix("|"))) - 1
        if want is None:
            want = cells
        elif cells != want:
            problems.append(
                f"line {n}: {cells} cells under a {want}-column header "
                f"(a literal `|` in a cell must be escaped or avoided): {row[:70]}…"
            )
    return problems


def executable_sources() -> dict[str, str]:
    """Each test executable's file name -> its repo-relative source file.

    The `--list` output names a target by a PACKAGE-relative path
    (`tests/current_source_junction.rs`), and two packages ship a file of that
    name, so keying on it merged them (FND-143). Cargo's JSON build messages
    give every test artifact its executable and its absolute `src_path`.
    """
    proc = subprocess.run(
        ["cargo", "test", "--workspace", "--no-run", "--message-format=json"],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
    )
    if proc.returncode != 0:
        sys.exit(f"cargo test --no-run failed (exit {proc.returncode})")
    out: dict[str, str] = {}
    for line in proc.stdout.splitlines():
        try:
            msg = json.loads(line)
        except json.JSONDecodeError:
            continue
        if msg.get("reason") != "compiler-artifact" or not msg.get("executable"):
            continue
        src = Path(msg["target"]["src_path"])
        try:
            rel = src.resolve().relative_to(ROOT.resolve()).as_posix()
        except ValueError:
            continue
        out[Path(msg["executable"]).name] = rel
    if not out:
        sys.exit("no test executables were reported — the JSON parse or the build is wrong")
    return out


def measured() -> tuple[Counter, Counter, int]:
    """(unit counts by crate, integration counts by repo-relative test file,
    doctest count)."""
    sources = executable_sources()
    # stderr must be MERGED, not captured separately: cargo prints the
    # "Running <target>" markers on stderr and the test names on stdout, so two
    # separate streams lose the interleaving that attributes a name to a target.
    # Concatenating them afterwards puts every marker after every name and the
    # parse silently attributes nothing — which is what the guard below caught.
    # CARGO_TERM_COLOR=never, because CI sets it to `always` and the ANSI reset
    # lands between "Running" and the target path — `Running\x1b[0m unittests
    # src/lib.rs` matches no regex that expects a space there. The `--list-only`
    # run is clean locally and failed in CI for exactly this reason; the floor
    # below is what turned a silent zero into a loud one. The strip is kept as
    # well, so the parse does not depend on the env var being honoured.
    proc = subprocess.run(
        ["cargo", "test", "--workspace", "--", "--list"],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        env={**os.environ, "CARGO_TERM_COLOR": "never"},
    )
    if proc.returncode != 0:
        sys.exit(f"cargo test --list failed (exit {proc.returncode}):\n{proc.stdout[-2000:]}")

    unit: Counter = Counter()
    integration: Counter = Counter()
    doctests = 0
    current: tuple[bool, str] | None = None
    in_doctests = False
    ansi = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
    for line in ansi.sub("", proc.stdout).splitlines():
        m = re.search(r"Running (?:unittests )?(\S+) \(([^)]+)\)", line)
        if m:
            src, binary = m.group(1), m.group(2).split("/")[-1]
            crate = re.sub(r"-[0-9a-f]{16}$", "", binary)
            is_unit = src.startswith("src/")
            if not is_unit:
                if binary not in sources:
                    sys.exit(f"no source file known for test binary {binary}")
                crate = sources[binary]
            current = (is_unit, crate)
            in_doctests = False
            continue
        # `Doc-tests <crate>` opens a section with NO "Running" line. Without
        # this branch its entries keep the previous binary's attribution and are
        # counted as integration tests: the 7 workspace doctests were charged to
        # whichever `tests/*.rs` was listed last, inflating that row by 7 and the
        # integration subtotal with it. Caught in review, not by the check —
        # the check was self-consistent with its own bug and passed.
        if re.match(r"\s*Doc-tests \S+", line):
            current = None
            in_doctests = True
            continue
        if line.rstrip().endswith(": test"):
            if in_doctests:
                doctests += 1
            elif current is not None:
                is_unit, crate = current
                (unit if is_unit else integration)[crate] += 1
    if not unit:
        sys.exit("no unit tests were enumerated — the parse or the build is wrong")
    return unit, integration, doctests


PARITY_MANIFEST = ROOT / "apps/nec-cli/tests/parity_manifest.txt"


def parity_cells() -> int:
    """The parity sweep's cell count, summed from its blessed manifest's `count` lines.

    The catalog quoted this by hand and was wrong twice in one day (580 for 582 in
    the v0.21.3 notes, 588 for 590 in the next PR's catalog) — while the manifest
    beside it carried the number. A count with a machine source in the tree is read
    from it.
    """
    total = 0
    for line in PARITY_MANIFEST.read_text(encoding="utf-8").splitlines():
        parts = line.split()
        if len(parts) == 3 and parts[0] == "count":
            total += int(parts[2])
    if total == 0:
        raise SystemExit(f"{PARITY_MANIFEST}: no `count` lines — the sum would be vacuous")
    return total


def main() -> int:
    catalog = CATALOG
    if "--catalog" in sys.argv:
        catalog = Path(sys.argv[sys.argv.index("--catalog") + 1])
    if "--list-only" not in sys.argv:
        # Before the cargo step: a misshapen row makes the counts below unreadable.
        shape = row_shape_problems(catalog.read_text(encoding="utf-8"))
        if shape:
            print(f"{catalog.name}: table rows with the wrong number of cells:")
            for p in shape:
                print(f"  - {p}")
            return 1
        if "--rows-only" in sys.argv:
            print(f"{catalog.name}: every table row has its header's cell count")
            return 0

    unit, integration, doctests = measured()
    total = sum(unit.values()) + sum(integration.values()) + doctests

    if "--list-only" in sys.argv:
        # Unit keys are crate names (the lib target's binary is named for its
        # crate); integration keys are TEST FILE names, because each `tests/*.rs`
        # is its own binary. They are printed separately so the two are not read
        # as one per-crate table.
        print("unit tests (src/), by crate:")
        for crate in sorted(unit):
            print(f"  {crate:24s} {unit[crate]:4d}")
        print("integration tests (tests/), by test file:")
        for f in sorted(integration):
            print(f"  {f:60s} {integration[f]:4d}")
        print(f"\nunit {sum(unit.values())} + integration {sum(integration.values())} "
              f"+ doctests {doctests} = {total}")
        return 0

    text = catalog.read_text(encoding="utf-8")
    problems: list[str] = []

    for label, crate in UNIT_ROWS.items():
        want = unit[crate]
        row = next(
            (l for l in text.splitlines()
             if l.startswith("|") and l.split("|")[1].strip().strip("`") == label),
            None,
        )
        if row is None:
            problems.append(f"no unit-table row for `{label}` (measured {want} unit tests)")
            continue
        cell = row.split("|")[2].strip()
        if cell != str(want):
            problems.append(f"`{label}`: table says {cell}, harness reports {want}")

    for name, want in (
        ("unit subtotal", sum(unit.values())),
        ("integration subtotal", sum(integration.values())),
        ("workspace total", total),
        ("parity cells", parity_cells()),
    ):
        marker = f"<!-- COUNT:{name.upper().replace(' ', '-')}="
        if marker not in text:
            problems.append(f"missing `{marker}{want} -->` marker in the catalog")
            continue
        after = text.split(marker, 1)[1]
        stated = after.split("-->", 1)[0].strip()
        if stated != str(want):
            problems.append(f"{name}: doc says {stated}, harness reports {want}")
            continue
        # The marker is machine-read; the number a HUMAN reads is the bold one
        # printed next to it. Checking only the marker lets the visible text say
        # anything — `**999**` beside `=565` passed until this was added.
        # The FIRST bold number after the marker, not "the number appears
        # somewhere nearby": a loose search matched the same digits reused in a
        # neighbouring sentence, and the sabotage (`**999**` beside `=565`)
        # passed anyway. The check has to name the exact token a reader sees.
        visible = after.split("-->", 1)[1][:200]
        first_bold = re.search(r"\*\*(\d+)\*\*", visible)
        if first_bold is None:
            problems.append(f"{name}: no bold number follows the marker to check")
        elif first_bold.group(1) != str(want):
            problems.append(
                f"{name}: the marker says {want} but the text a reader sees says "
                f"**{first_bold.group(1)}** — the visible claim and the checked value disagree"
            )

    # The per-file integration table, both ways (FND-143): every measured test
    # file has a row with its count, and every row names a file that exists.
    # Keys are repo-relative paths from `executable_sources`, so the two
    # `tests/current_source_junction.rs` files are two rows, not one.
    section = text.split("## Integration / contract tests", 1)[1].split("\n## ", 1)[0]
    rows: dict[str, str] = {}
    for line in section.splitlines():
        cells = line.split("|")
        if len(cells) > 3 and cells[1].strip().startswith("`") and cells[1].strip().endswith(".rs`"):
            key = cells[1].strip().strip("`")
            # A second row for one file used to overwrite the first, so a stale
            # duplicate passed whenever the later row was right (FND-295).
            if key in rows:
                problems.append(f"integration-table row `{key}` appears twice")
            rows[key] = cells[2].strip()
    for path, want in sorted(integration.items()):
        if path not in rows:
            problems.append(f"no integration-table row for `{path}` (measured {want})")
        elif rows[path] != str(want):
            problems.append(f"`{path}`: table says {rows[path]}, harness reports {want}")
    for path in sorted(set(rows) - set(integration)):
        problems.append(f"integration-table row `{path}` names no test binary the harness runs")
    if problems:
        print("docs/project/test-catalog.md counts are stale:")
        for p in problems:
            print(f"  - {p}")
        print("\nre-measure with: python3 scripts/check-test-catalog-counts.py --list-only")
        return 1

    print(f"test catalog counts OK — {total} tests "
          f"({sum(unit.values())} unit + {sum(integration.values())} integration)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
