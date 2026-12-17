#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Known-pass / known-fail cases for `check-findings-ledger.py`'s commit rule.

A cited commit must be an ancestor of the base or carry its PR number (FND-317,
FND-425). A rule that matches no citation passes every ledger, so each phrasing
the ledger cites commits in is planted here with a hash that is NOT on HEAD and must fail;
the same phrasing with an ancestor, or with `(#N)` after a dead hash, must pass;
and a shallow clone or a directory outside git must exit 2, not 0.

A `fixed` row must also carry a PR number: a hash alone, even an ancestor, is
not a citation of the fix (FND-310's row passed on its measurement base). So the
phrasing cases below end in `; #1.`, to test the ancestry rule on its own, and
the rows that owe a PR and carry only a data-shaped hash must fail.

Rule A (FND-323) asks a row that turns `fixed` against a base to name its fixing
PR (`fixed in #N`). The scratch repo's root commit therefore commits a ledger
whose FND-001 is already `fixed` with no such phrase, and every `check()` passes
`--base` at it: FND-001 is grandfathered, so the ancestry cases still test the
ancestry rule alone (one mechanism per case). Rule A's own cases use `check2()`,
which puts a new FND-002 above FND-001 or flips FND-001 from a base where it is
`open`; rule B (the placeholder ban) and `--pr` (narrow C) have their own cases,
and the default base -- `merge-base HEAD origin/main` -- is proven once. Rule D
(FND-421: a row fixed at the base keeps its PR numbers) has its own base, with
a merged FND-002 citing #657 and a grandfathered FND-001. The ancestry rule
judges against the base, not HEAD (FND-425), so BASE sits above `on_main`, and
the branch-commit cases run through the default base with HEAD on a branch.

FND-491: with `--base-ref NAME` rule D is also judged against `merge-base HEAD
origin/NAME`, the change base K, so a stacked child that rewrites or deletes its
unmerged parent's rows is red; rule A, citation ancestry and `--pr` stay on the
base M. The fixture: origin/main holds a merged FND-002 (#657), origin/parent
adds FND-003 (#777, subject `(#777)` as FND-425's branch commit), HEAD is a
child commit on it; a second, stale parent forks below FND-002 and the child
has taken main in. Every red case asserts its message: before the fix every
`--base-ref` case exited 2 for usage. Also checked: ci.yml's ledger step passes
`github.base_ref` through env, check-all passes the helper's name, and the
helper (`ledger-base-ref.sh`) against a stub gh on PATH.

Run: python3 scripts/test-check-findings-ledger.py
"""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
CHECKER = HERE / "check-findings-ledger.py"
ENV = {
    **os.environ,
    "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@t", "GIT_COMMITTER_NAME": "t",
    "GIT_COMMITTER_EMAIL": "t@t", "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull,
}

failures: list[str] = []
ran = 0


def git(cwd: Path, *args: str) -> str:
    r = subprocess.run(["git", *args], cwd=cwd, env=ENV, capture_output=True, text=True,
                       check=True, stdin=subprocess.DEVNULL)
    return r.stdout.strip()


HEADER = (
    "| ID | Found | State | Finding | Evidence / owner |\n"
    "|:---|:------|:------|:--------|:-----------------|\n"
)
# The grandfathered baseline: fixed, citing a PR, with no `fixed in #N` phrase.
BASELINE = HEADER + "| FND-001 | 2026-01-01 | fixed | a finding | #1 |\n"
BASE = ""  # the root commit, which carries BASELINE; set below


def run_checker_out(cwd: Path, *extra: str) -> tuple[int, str, str]:
    r = subprocess.run(
        [sys.executable, str(CHECKER), "--ledger", "ledger.md", *extra],
        cwd=cwd, env=ENV, capture_output=True, text=True,
    )
    # A crash exits 1 too, and would pass every known-fail case: refuse it.
    if "Traceback (most recent call last)" in r.stderr:
        failures.append(f"checker crashed on {extra}: {r.stderr.strip().splitlines()[-1]}")
    return r.returncode, r.stdout, r.stderr


def run_checker(cwd: Path, *extra: str) -> int:
    return run_checker_out(cwd, *extra)[0]


def check(cwd: Path, evidence: str) -> int:
    (cwd / "ledger.md").write_text(
        HEADER + f"| FND-001 | 2026-01-01 | fixed | a finding | {evidence} |\n"
    )
    return run_checker(cwd, "--base", BASE)


def expect(name: str, cwd: Path, evidence: str, want: int) -> None:
    global ran
    ran += 1
    got = check(cwd, evidence)
    if got != want:
        failures.append(f"{name}: exit {got}, want {want} -- evidence {evidence!r}")


def check2(cwd: Path, rows: str, *extra: str) -> int:
    """A ledger of the given rows (newest first) against `extra`'s base."""
    (cwd / "ledger.md").write_text(HEADER + rows)
    return run_checker(cwd, *extra)


def expect2(name: str, cwd: Path, rows: str, want: int, *extra: str) -> None:
    global ran
    ran += 1
    got = check2(cwd, rows, *extra)
    if got != want:
        failures.append(f"{name}: exit {got}, want {want} -- rows {rows!r} {extra}")


def expect3(name: str, cwd: Path, rows: str, want: int, extra: tuple[str, ...],
            says: tuple[str, ...] = (), not_says: tuple[str, ...] = (),
            problems: int | None = None) -> None:
    """expect2 that also reads the output: each of `says` must appear in it,
    none of `not_says`, and with `problems` the stderr holds that many lines
    naming the ledger (one per problem)."""
    global ran
    ran += 1
    (cwd / "ledger.md").write_text(HEADER + rows)
    got, out, err = run_checker_out(cwd, *extra)
    text = out + err
    if got != want:
        failures.append(f"{name}: exit {got}, want {want} -- {extra}\n{text}")
        return
    for w in says:
        if w not in text:
            failures.append(f"{name}: output lacks {w!r} -- {extra}\n{text}")
    for w in not_says:
        if w in text:
            failures.append(f"{name}: output has {w!r} -- {extra}\n{text}")
    n = sum(1 for ln in err.splitlines() if ln.startswith("ledger.md"))
    if problems is not None and n != problems:
        failures.append(f"{name}: {n} problem(s), want {problems} -- {extra}\n{text}")


def commit_tree(cwd: Path, ledger: str | None, parent: str | None = None,
                msg: str = "a base", parents: tuple[str, ...] = ()) -> str:
    """A commit holding `ledger` as ledger.md (or nothing), parentless unless
    `parent` (or `parents`) is given; HEAD untouched."""
    if ledger is None:
        tree = git(cwd, "mktree")  # stdin is empty: the empty tree
    else:
        blob = subprocess.run(["git", "hash-object", "-w", "--stdin"], cwd=cwd, env=ENV,
                              input=ledger, capture_output=True, text=True, check=True)
        tree = subprocess.run(["git", "mktree"], cwd=cwd, env=ENV, capture_output=True,
                              text=True, check=True,
                              input=f"100644 blob {blob.stdout.strip()}\tledger.md\n").stdout.strip()
    ps = ((parent,) if parent else ()) + parents
    return git(cwd, "commit-tree", tree, *(a for q in ps for a in ("-p", q)), "-m", msg)


def row(fid: str, state: str, evidence: str) -> str:
    return f"| {fid} | 2026-01-01 | {state} | a finding | {evidence} |\n"


with tempfile.TemporaryDirectory() as d:
    repo = Path(d) / "repo"
    repo.mkdir()
    git(repo, "init", "-q", "-b", "main")
    (repo / "ledger.md").write_text(BASELINE)
    git(repo, "add", "ledger.md")
    git(repo, "commit", "-q", "-m", "root")
    git(repo, "commit", "-q", "--allow-empty", "-m", "on main")
    on_main = git(repo, "rev-parse", "--short=7", "HEAD")
    # A branch commit that is then left behind, as a squash-merge leaves it.
    git(repo, "checkout", "-q", "-b", "side", "HEAD~1")
    git(repo, "commit", "-q", "--allow-empty", "-m", "branch only")
    off_main = git(repo, "rev-parse", "--short=7", "HEAD")
    git(repo, "checkout", "-q", "main")
    # The base is main's tip, above on_main: a cited commit must be its ancestor
    # (FND-425), so on_main is a strict ancestor and BASE the boundary.
    git(repo, "commit", "-q", "--allow-empty", "-m", "base tip")
    BASE = git(repo, "rev-parse", "HEAD")
    dead = "deadbee"  # in no object store
    digits = "2503790"  # an all-digit hash, as FND-121 cited one

    # Every citation phrasing the ledger uses (known-fail with a non-ancestor).
    phrasings = [
        "Fixed in {h}: the fix.",
        "**FIXED in {h} (this PR).**",
        "**Part (a) fixed in {h}:** the fix.",
        "Fixed in this PR ({h}): the fix.",
        "Sabotages ({h}): `x` reddens.",
        "After the ruling ({h}: one predicate).",
        "fixed, squashed to {h}.",
        "measured on main {h}, then.",
        "the release commit {h} passes.",
        "Reproduced on `{h}`.",
        "fixed in {h}.",
    ]
    phrasings = [p + "; #1." for p in phrasings]
    for p in phrasings:
        expect(f"fail: non-ancestor in {p!r}", repo, p.format(h=off_main), 1)
        expect(f"fail: missing commit in {p!r}", repo, p.format(h=dead), 1)
        expect(f"pass: ancestor in {p!r}", repo, p.format(h=on_main), 0)
    expect("fail: all-digit missing hash", repo, f"fixed in {digits} (this PR); #1.", 1)
    expect("fail: full 40-hex non-ancestor", repo,
           f"fixed in {git(repo, 'rev-parse', off_main)}; #1.", 1)

    # A dead hash that carries its PR number (known-pass).
    expect("pass: dead hash (#N)", repo, f"Fixed in {dead} (#12); #1.", 0)
    expect("pass: dead hash (PR #N, squashed)", repo,
           f"fixed in {dead} (PR #12, squashed to {on_main}): x; #1.", 0)
    expect("pass: dead hash nested (PR #N)", repo, f"silent ({dead} (PR #12, squashed to {on_main})); #1.", 0)
    expect("pass: non-ancestor (#N)", repo, f"Fixed in {off_main} (#12); #1.", 0)
    expect("pass: PR only", repo, "Fixed in #12 (this PR); #1.", 0)
    # #N far from the hash does not excuse it.
    expect("fail: #N not attached", repo, f"Fixed in {dead} (this PR), see #12.", 1)

    # A fixed row whose only hash is data, or an ancestor with no PR (known-fail).
    expect("fail: fixed, the hash is the measurement base", repo,
           f"**FIXED (this PR)** by deleting the copy; agreed on main {on_main}.", 1)
    expect("fail: fixed in an ancestor, no PR", repo, f"Fixed in {on_main}.", 1)
    expect("pass: the same with (#N)", repo,
           f"**FIXED (this PR)** by deleting the copy; agreed on main {on_main} (#12); #1.", 0)
    expect("pass: ancestor; #N", repo, f"Fixed in {on_main}; #12; #1.", 0)

    # Not commit citations (known-pass): prose mentions and numbers.
    expect("pass: prose list", repo, f"says NONE of {dead}, {off_main} or {dead} is reachable; #1.", 0)
    expect("pass: ed25519 / sizes / floats", repo,
           "SSH ed25519; allocation of 2147483648 bytes; was 8.854187817e-12; #1.", 0)

    # Rule A: a row that turns fixed names its fixing PR (FND-323).
    g = row("FND-001", "fixed", "#1")  # the grandfathered row, as at BASE
    b = ("--base", BASE)
    expect2("A fail: new fixed row cites only an unrelated #N", repo,
            row("FND-002", "fixed", "Builds on #656; done.") + g, 1, *b)
    for ev in ("**FIXED in #657 (this PR).** done", "Fixed by PR #657", "fixed in pr #657"):
        expect2(f"A pass: new fixed row, {ev!r}", repo, row("FND-002", "fixed", ev) + g, 0, *b)
    expect2("A fail: the phrase in the Finding column, not the evidence", repo,
            "| FND-002 | 2026-01-01 | fixed | fixed in #657 | Builds on #656. |\n" + g, 1, *b)
    base_open = commit_tree(repo, HEADER + row("FND-001", "open", "Builds on #656."))
    expect2("A fail: open -> fixed with no phrase (the FND-320 shape)", repo,
            row("FND-001", "fixed", "Builds on #656; done."), 1, "--base", base_open)
    expect2("A pass: open -> fixed with the phrase", repo,
            row("FND-001", "fixed", "Builds on #656. **FIXED in #657 (this PR).**"), 0,
            "--base", base_open)
    expect2("A pass: grandfathered row unchanged", repo, g, 0, *b)
    # Grandfathering is by state at the base, not by text: an edited row that
    # was already fixed is not re-judged.
    expect2("A pass: grandfathered row edited, still no phrase", repo,
            row("FND-001", "fixed", "Builds on #656, reworded; #1."), 0, *b)
    no_ledger = commit_tree(repo, None)
    expect2("A fail: no ledger at the base, fixed row without the phrase", repo,
            g, 1, "--base", no_ledger)
    expect2("A pass: no ledger at the base, fixed row with the phrase", repo,
            row("FND-001", "fixed", "Fixed in #1."), 0, "--base", no_ledger)
    expect2("exit 2: --base that is not a commit", repo, g, 2, "--base", "no-such-ref")

    # Rule B: a placeholder PR number, any state, outside backticks.
    expect("B fail: #PRNUM in a grandfathered row", repo, "Fixed in #PRNUM (this PR); #1.", 1)
    expect("B fail: #TBD", repo, "Fixed in #TBD; #1.", 1)
    expect("B fail: #?", repo, "Fixed in #? ; #1.", 1)
    expect("B fail: #N in prose", repo, "cite it as #N; #1.", 1)
    expect("B pass: `#N` in backticks (the FND-317 / FND-134 shape)", repo,
           "the form `FIXED in #N` and `#NNN`; #1.", 0)
    expect2("B fail: #PRNUM in an open row", repo,
            row("FND-002", "open", "FIXED in #PRNUM later") + g, 1, *b)

    # Narrow C: with --pr, the cited number is this PR's or a merged one's.
    git(repo, "commit", "-q", "--allow-empty", "-m", "fix: a thing (#42)")
    git(repo, "commit", "-q", "--allow-empty", "-m", "Merge pull request #43 from x/y")
    b = ("--base", git(repo, "rev-parse", "HEAD"))  # merged PRs are read from the base
    for n, want, why in ((657, 0, "this PR"), (42, 0, "a squash subject"),
                         (43, 0, "a merge subject"), (999, 1, "neither")):
        expect2(f"C {'pass' if want == 0 else 'fail'}: --pr 657, cites #{n} ({why})", repo,
                row("FND-002", "fixed", f"**FIXED in #{n} (this PR).**") + g, want,
                *b, "--pr", "657")
    expect2("C pass: cites #999 without --pr (the local lane does not decide it)", repo,
            row("FND-002", "fixed", "**FIXED in #999 (this PR).**") + g, 0, *b)
    expect2("exit 2: --pr not a number", repo, g, 2, *b, "--pr", "PRNUM")

    # Rule D: a row fixed at the base keeps every PR number on its line (FND-421).
    d2 = lambda ev: row("FND-002", "fixed", ev)
    d1 = lambda finding, ev: f"| FND-001 | 2026-01-01 | fixed | {finding} | {ev} |\n"
    merged_row = "**FIXED in #657 (this PR).** done"
    base_d = commit_tree(repo, HEADER + d2(merged_row) + d1("see #5", "#1"),
                         parent=git(repo, "rev-parse", "HEAD"))
    bd = ("--base", base_d)
    expect2("D pass: merged rows unchanged", repo, d2(merged_row) + d1("see #5", "#1"), 0, *bd)
    expect2("D fail: a merged row's fix rewritten to the current PR (the incident)", repo,
            d2("**FIXED in #700 (this PR).** done") + d1("see #5", "#1"), 1, *bd)
    expect2("D pass: a second fixing PR added (FND-411's part B)", repo,
            d2(merged_row + " Part B fixed in #42.") + d1("see #5", "#1"), 0, *bd)
    expect2("D pass: --pr, the added fix number is merged", repo,
            d2(merged_row + " Part B fixed in #42.") + d1("see #5", "#1"), 0, *bd,
            "--pr", "700")
    expect2("D fail: --pr, the added fix number is neither this PR nor merged", repo,
            d2(merged_row + " Part B fixed in #999.") + d1("see #5", "#1"), 1, *bd,
            "--pr", "700")
    expect2("D pass: the same without --pr (decided in CI only)", repo,
            d2(merged_row + " Part B fixed in #999.") + d1("see #5", "#1"), 0, *bd)
    expect2("D fail: a number in the Finding column rewritten", repo,
            d2(merged_row) + d1("see #700", "#1"), 1, *bd)
    expect2("D fail: a grandfathered row's #1 rewritten to #657", repo,
            d2(merged_row) + d1("see #5", "#657"), 1, *bd)
    expect2("D pass: a correction that keeps the old number on the line", repo,
            d2("**FIXED in #658; was miscited as #657.** done") + d1("see #5", "#1"), 0, *bd)
    expect2("D fail: a row fixed at the base deleted", repo, d1("see #5", "#1"), 1, *bd)
    expect2("D pass: a merged row reopened is outside D", repo,
            row("FND-002", "open", "reopened") + d1("see #5", "#1"), 0, *bd)

    # The default base, merge-base HEAD origin/main: every lane's path.
    expect2("exit 2: no --base and no origin/main", repo, g, 2)
    git(repo, "update-ref", "refs/remotes/origin/main", BASE)
    expect2("default base: grandfathered row passes", repo, g, 0)
    expect2("default base: new unphrased fixed row fails", repo,
            row("FND-002", "fixed", "Builds on #656.") + g, 1)
    # D through the default base: HEAD on a commit holding base_d's ledger.
    d_head = git(repo, "commit-tree", f"{base_d}^{{tree}}", "-p", "HEAD", "-m", "d base")
    git(repo, "update-ref", "refs/remotes/origin/main", d_head)
    git(repo, "checkout", "-q", "-f", "-B", "dlane", d_head)
    expect2("default base: D fails the incident", repo,
            d2("**FIXED in #700 (this PR).** done") + d1("see #5", "#1"), 1)
    expect2("default base: D passes the merged rows unchanged", repo,
            d2(merged_row) + d1("see #5", "#1"), 0)
    # FND-491: `--base-ref main` makes K the base, so nothing changes.
    expect2("491 R11: --base-ref main, D fails the incident as without it", repo,
            d2("**FIXED in #700 (this PR).** done") + d1("see #5", "#1"), 1, "--base-ref", "main")
    expect2("491 R11: --base-ref main, D passes the merged rows as without it", repo,
            d2(merged_row) + d1("see #5", "#1"), 0, "--base-ref", "main")
    expect2("491 R11: --base-ref main, a deletion fails as without it", repo,
            d1("see #5", "#1"), 1, "--base-ref", "main")
    git(repo, "checkout", "-q", "-f", "main")
    git(repo, "update-ref", "refs/remotes/origin/main", BASE)
    git(repo, "update-ref", "-d", "refs/remotes/origin/main")

    # FND-425: a cited commit is judged against the base, through the default
    # base with HEAD on a branch -- the lane where HEAD and the base differ. A
    # commit only the branch holds (its own, or a stacked parent's after main
    # was merged in) is refused bare, as a squash merge drops it.
    def branch(name: str, at: str) -> None:
        (repo / "ledger.md").write_text(BASELINE)
        git(repo, "checkout", "-q", "-f", "-B", name, at)

    def commit(msg: str) -> str:
        git(repo, "commit", "-q", "--allow-empty", "-m", msg)
        return git(repo, "rev-parse", "--short=7", "HEAD")

    main_tip = git(repo, "rev-parse", "main")
    git(repo, "update-ref", "refs/remotes/origin/main", main_tip)
    branch("feat", "main")
    own = commit("feat: own work")
    commit("wip (#77)")
    expect2("425 pass: a strict ancestor of the base", repo,
            row("FND-001", "fixed", f"measured on main {on_main}; #1."), 0)
    expect2("425 pass: the base itself", repo,
            row("FND-001", "fixed", f"measured on main {main_tip[:7]}; #1."), 0)
    expect2("425 fail: the branch's own commit, bare (FND-317's shape, pre-merge)", repo,
            row("FND-001", "fixed", f"Fixed in {own} (this PR); #1."), 1)
    expect2("425 pass: the branch's own commit with (#N)", repo,
            row("FND-001", "fixed", f"Fixed in {own} (#7); #1."), 0)
    expect2("425 fail: --pr, a branch commit's (#N) subject is not a merged PR", repo,
            row("FND-002", "fixed", "**FIXED in #77 (this PR).**") + g, 1, "--pr", "900")
    ran += 1
    (repo / "ledger.md").write_text(HEADER + row("FND-001", "fixed", f"Fixed in {own}; #1."))
    msg = subprocess.run([sys.executable, str(CHECKER), "--ledger", "ledger.md"], cwd=repo,
                         env=ENV, capture_output=True, text=True).stderr
    if not all(w in msg for w in (f"{own} (#N)", "git fetch origin", "not from the base")):
        failures.append(f"425: the refusal names neither cause: {msg!r}")
    # The incident: a stacked child takes main in after its parent squashed.
    branch("parent", "main")
    parent_commit = commit("parent work")
    branch("child", "parent")
    commit("child work")
    branch("main", "main")
    squash = commit("feat: the parent (#8)")
    git(repo, "update-ref", "refs/remotes/origin/main", "main")
    branch("child", "child")
    git(repo, "merge", "-q", "--no-edit", "main")
    expect2("425 fail: the parent's branch commit, bare, after main was merged in (#727)", repo,
            row("FND-001", "fixed", f"Fixed in {parent_commit}; #1."), 1)
    expect2("425 pass: the same with the parent's (#N)", repo,
            row("FND-001", "fixed", f"Fixed in {parent_commit} (#8); #1."), 0)
    # A stale origin/main refuses a commit newer on main: a refusal, not a pass.
    git(repo, "update-ref", "refs/remotes/origin/main", main_tip)
    expect2("425 fail: stale origin/main, a newer main commit is refused", repo,
            row("FND-001", "fixed", f"measured on main {squash}; #1."), 1)
    git(repo, "update-ref", "refs/remotes/origin/main", "main")
    expect2("425 pass: the same after a fetch", repo,
            row("FND-001", "fixed", f"measured on main {squash}; #1."), 0)
    branch("main", "main")
    git(repo, "update-ref", "-d", "refs/remotes/origin/main")

    # FND-491: rule D against the change base K = merge-base HEAD origin/NAME.
    g1 = row("FND-001", "fixed", "#1")
    f2 = row("FND-002", "fixed", "**FIXED in #657 (this PR).** Part B fixed in #5.")
    f3 = row("FND-003", "fixed", "**FIXED in #777 (this PR).** done")
    f3_rewritten = row("FND-003", "fixed", "**FIXED in #779 (this PR).** done")
    f4 = row("FND-004", "fixed", "**FIXED in #779 (this PR).** done")
    main0 = git(repo, "rev-parse", "main")
    main1 = commit_tree(repo, HEADER + f2 + g1, parent=main0, msg="feat: FND-002 (#657)")
    par = commit_tree(repo, HEADER + f3 + f2 + g1, parent=main1, msg="parent work (#777)")
    child = commit_tree(repo, HEADER + f3 + f2 + g1, parent=par, msg="child work")
    git(repo, "update-ref", "refs/remotes/origin/main", main1)
    git(repo, "update-ref", "refs/remotes/origin/parent", par)
    git(repo, "checkout", "-q", "-f", "-B", "child", child)
    kp = ("--base-ref", "parent")
    pr779 = ("--pr", "779")
    clean = f4 + f3 + f2 + g1
    incident = f4 + f3_rewritten + f2 + g1
    expect3("491 R1 before: CI's old form takes the incident (the FND-491 shape)", repo,
            incident, 0, pr779)
    expect3("491 R1: the parent's #777 rewritten to #779 is red against origin/parent", repo,
            incident, 1, kp + pr779,
            says=("FND-003 was fixed at the change base (origin/parent) and has lost #777",
                  "or merge `origin/parent`", f"change base {par[:7]} (merge-base origin/parent)"),
            problems=1)
    expect3("491 R2: clean child, the expected red names #777 only (rule A stays on M)", repo,
            clean, 1, kp + pr779, says=("FND-003 cites #777 as the fix",), problems=1)
    expect3("491 R2: clean child without --pr passes", repo, clean, 0, kp)
    expect3("491 R3: a bare citation of the parent tip is judged against M (FND-425)", repo,
            row("FND-004", "fixed", f"**FIXED in #779 (this PR).** on commit {par[:7]}")
            + f3 + f2 + g1, 1, kp,
            says=(f"FND-004 cites commit {par[:7]}", "not from the base"), problems=1)
    expect3("491 R4: the parent's (#777) subject is not a merged PR", repo,
            row("FND-004", "fixed", "**FIXED in #777 (this PR).** done") + f3 + f2 + g1,
            1, kp + pr779, says=("FND-004 cites #777 as the fix",), problems=2)
    expect3("491 R5: the parent's row deleted", repo, f4 + f2 + g1, 1, kp + pr779,
            says=("FND-003 was fixed at the change base (origin/parent) and is gone",),
            problems=1)
    expect3("491 R6: an unknown --base-ref exits 2, no fallback", repo, clean, 2,
            ("--base-ref", "nosuch"), says=("no origin/nosuch",), not_says=("rule D: change base",))
    expect3("491 R10: a parent row gaining a fix number is judged by rule A", repo,
            f4 + row("FND-003", "fixed", "**FIXED in #777 (this PR).** done; fixed in #900")
            + f2 + g1, 1, kp + pr779, says=("FND-003 cites #900 as the fix",), problems=2)
    expect3("491 R12: no --base-ref, the stacked parent is named as a hint", repo, clean, 0, (),
            says=("change base", "= base, no --base-ref",
                  "HEAD carries origin/parent beyond main; if stacked, set LEDGER_BASE_REF=parent"))
    expect3("491: no hint with --base-ref", repo, clean, 0, kp, not_says=("LEDGER_BASE_REF",))
    # R9: origin/parent rebased onto main, sharing only main with HEAD.
    rebased = commit_tree(repo, HEADER + f3 + f2 + g1, parent=main1, msg="parent work, rebased (#777)")
    if rebased == par:
        failures.append("491 R9 fixture: the rebased parent is the same object as the parent")
    git(repo, "update-ref", "refs/remotes/origin/parent", rebased)
    expect3("491 R9: a rebased parent says K holds nothing beyond main", repo, clean, 0, kp,
            says=("change base holds nothing beyond main",))
    git(repo, "update-ref", "refs/remotes/origin/parent", par)
    expect3("491 R9: no such warning while the parent is stacked", repo, clean, 0, kp,
            not_says=("holds nothing beyond main",))
    # Today's late catch: the parent squashes to main, the child takes main in
    # with its rewrite and is retargeted to main. The squash has P's tree and
    # parent, so only its subject keeps it a different object (Fable's hazard).
    squash = commit_tree(repo, HEADER + f3 + f2 + g1, parent=main1, msg="feat: the parent (#777)")
    if squash in (par, rebased):
        failures.append("491 fixture: the squash is the same object as the parent")
    git(repo, "update-ref", "refs/remotes/origin/main", squash)
    merged_child = commit_tree(repo, HEADER + incident, parent=child, parents=(squash,),
                               msg="Merge origin/main")
    git(repo, "checkout", "-q", "-f", "-B", "child", merged_child)
    expect3("491: after the parent squashed, the rewrite is red against main", repo,
            incident, 1, ("--base-ref", "main") + pr779,
            says=("FND-003 was fixed at the base and has lost #777",), problems=1)
    # The stale parent: forked below FND-002, while the child took main in.
    git(repo, "update-ref", "refs/remotes/origin/main", main1)
    par2 = commit_tree(repo, HEADER + f3 + g1, parent=main0, msg="parent work (#777)")
    child2 = commit_tree(repo, HEADER + f3 + g1, parent=par2, msg="child work")
    child2m = commit_tree(repo, HEADER + f3 + f2 + g1, parent=child2, parents=(main1,),
                          msg="Merge origin/main")
    git(repo, "update-ref", "refs/remotes/origin/parent2", par2)
    git(repo, "checkout", "-q", "-f", "-B", "child2", child2m)
    k2 = ("--base-ref", "parent2")
    expect3("491 stale: clean passes", repo, f3 + f2 + g1, 0, k2,
            says=(f"change base {par2[:7]}",), not_says=("holds nothing beyond main",))
    expect3("491 R7: a main row the stale parent lacks, rewritten, is red against M", repo,
            f3 + row("FND-002", "fixed", "**FIXED in #779 (this PR).** Part B fixed in #5.") + g1,
            1, k2, says=("FND-002 was fixed at the base and has lost #657",), problems=1)
    expect3("491 5a: a main row the stale parent lacks, deleted, is red against M", repo,
            f3 + g1, 1, k2, says=("FND-002 was fixed at the base and is gone",), problems=1)
    expect3("491 5c: a row fixed at M only keeps its old unmerged fix number", repo,
            f3 + f2 + g1, 0, k2 + ("--pr", "777"))
    git(repo, "checkout", "-q", "-f", "main")
    for ref in ("main", "parent", "parent2"):
        git(repo, "update-ref", "-d", f"refs/remotes/origin/{ref}")

    # The wiring: CI passes the PR's base branch through env, check-all the
    # helper's name. A checker no lane calls with --base-ref decides nothing.
    ran += 1
    ci = (HERE.parent / ".github" / "workflows" / "ci.yml").read_text()
    start = ci.find("- name: Findings ledger rows are well-formed")
    step = ci[start:ci.find("\n      - name:", start + 1)] if start >= 0 else ""
    run_part = step[step.find("run:"):] if "run:" in step else ""
    if not ("BASE_REF: ${{ github.base_ref }}" in step.split("run:")[0]
            and '${BASE_REF:+--base-ref "$BASE_REF"}' in run_part
            and "${{" not in run_part):
        failures.append(f"491 CI: the ledger step does not pass github.base_ref through env "
                        f"as --base-ref:\n{step}")
    ran += 1
    check_all = (HERE / "check-all.sh").read_text()
    if not ('LEDGER_REF="$(bash scripts/ledger-base-ref.sh)"' in check_all
            and 'check-findings-ledger.py \\\n    ${LEDGER_REF:+--base-ref "$LEDGER_REF"}' in check_all):
        failures.append("491 check-all: the ledger step does not pass the helper's --base-ref")

    # The helper, against a stub gh on PATH.
    stub_dir = Path(d) / "stubbin"
    stub_dir.mkdir()
    (stub_dir / "gh").write_text(
        "#!/usr/bin/env bash\n"
        '[ "$*" = "pr view --json baseRefName,state" ] || exit 97\n'
        '[ -n "${STUB_GH_SLEEP:-}" ] && exec sleep "$STUB_GH_SLEEP"\n'
        'printf %s "${STUB_GH_OUT:-}"\n'
        'exit "${STUB_GH_RC:-0}"\n'
    )
    (stub_dir / "gh").chmod(0o755)
    helper = HERE / "ledger-base-ref.sh"

    def helper_case(name: str, env: dict, want: str, says: str, max_s: float = 8.0) -> None:
        global ran
        ran += 1
        e = {k: v for k, v in ENV.items() if k != "LEDGER_BASE_REF"}
        e.update(env, PATH=f"{stub_dir}{os.pathsep}{ENV.get('PATH', '')}")
        t0 = time.monotonic()
        r = subprocess.run(["bash", str(helper)], cwd=repo, env=e, capture_output=True, text=True)
        dt = time.monotonic() - t0
        if r.returncode != 0 or r.stdout.strip() != want or says not in r.stderr or dt > max_s:
            failures.append(f"491 helper {name}: exit {r.returncode}, printed "
                            f"{r.stdout.strip()!r} (want {want!r}), {dt:.1f} s, stderr {r.stderr!r}")

    opened = '{"baseRefName":"parent","state":"OPEN"}'
    helper_case("open, stacked", {"STUB_GH_OUT": opened}, "parent", "open PR, gh")
    helper_case("open, on main", {"STUB_GH_OUT": '{"baseRefName":"main","state":"OPEN"}'},
                "main", "open PR, gh")
    helper_case("merged", {"STUB_GH_OUT": '{"baseRefName":"parent","state":"MERGED"}'},
                "", "is MERGED, not OPEN")
    helper_case("gh failing", {"STUB_GH_OUT": opened, "STUB_GH_RC": "1"}, "",
                "gh pr view failed")
    helper_case("LEDGER_BASE_REF overrides gh", {"STUB_GH_OUT": opened,
                "LEDGER_BASE_REF": "other"}, "other", "(LEDGER_BASE_REF)")
    helper_case("gh hangs: timeout", {"STUB_GH_SLEEP": "60"}, "", "timed out", max_s=30.0)

    # Without full history the rule cannot be decided: exit 2, never a green.
    shallow = Path(d) / "shallow"
    subprocess.run(["git", "clone", "-q", "--depth", "1", f"file://{repo}", str(shallow)],
                   env=ENV, check=True, capture_output=True)
    expect("exit 2: shallow clone", shallow, f"Fixed in {on_main}.", 2)
    outside = Path(d) / "nogit"
    outside.mkdir()
    env_no_git = dict(ENV, GIT_CEILING_DIRECTORIES=d)
    ran += 1
    (outside / "ledger.md").write_text("| FND-001 | 2026-01-01 | fixed | a | #1 |\n")
    r = subprocess.run([sys.executable, str(CHECKER), "--ledger", "ledger.md"],
                       cwd=outside, env=env_no_git, capture_output=True, text=True)
    if r.returncode != 2:
        failures.append(f"exit 2: outside git: exit {r.returncode}, want 2")

if failures:
    for f in failures:
        print(f"FAIL {f}", file=sys.stderr)
    print(f"{len(failures)} of {ran} case(s) failed", file=sys.stderr)
    sys.exit(1)
print(f"check-findings-ledger self-test OK — {ran} case(s)")
