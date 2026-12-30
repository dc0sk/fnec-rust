---
project: fnec-rust
doc: docs/release-process.md
status: living
last_updated: 2026-12-30
---

# Cutting a release

The steps from a merged release PR to a published GitHub release. The version
bump, changelog, release notes and SBOM are the release PR's job, and
`check-version-bump-docs.sh` holds it to them. This page covers what comes after.

## 1. Everything the tag will carry is in the notes

By default the mint workflow tags **main's tip**, not the release PR's merge
commit, so anything merged after the release PR ships in the tag. The mint refuses
while `[Unreleased]` has any content at the commit it would tag
(`check-changelog-unreleased-empty.py`), so a merge after the release PR blocks the
mint rather than slipping into it. There are two routes:

1. **Fold the later entries in, then mint the tip** — the default. Move each
   `[Unreleased]` entry under the release's heading with a docs PR, then mint with
   no `sha`. Any number the notes quote as "measured at the release commit" is
   re-measured at the tip. (0.19.0: #482 folded #481 in after the release PR #480;
   0.20.0 #510 and 0.23.0 #603 had to be fixed after the tag.)
2. **Mint at the release PR's merge commit with `sha=`** — when the later merges
   must not ship in this release. Every check then runs at that commit, and its own
   `[Unreleased]` is the one read; the later entries stay under main's
   `[Unreleased]` for the next release.

Past `MAX_UNTAGGED_AGE_DAYS` (7) only route 2 works: `check-release-tags` fails
every PR's `docs contract` job, which is required. A docs PR that also raised the
limit would pass its own CI, because a PR's CI runs the PR's copy of the checker;
that silences the alarm and is not a route.

## 2. Mint the tag

Actions → **Mint release tag** → *Run workflow*, version left empty. Or:
`gh workflow run release-tag.yml`. For route 2, give the release PR's merge
commit as a full 40-character SHA:
`gh workflow run release-tag.yml -f sha=<40-hex merge commit>`. It must be an
ancestor of main, and the version is the one its tree declares (`version`, if
given, must match it). The run's summary and log then list the commits on main
after it that the tag leaves out, and the tag message says it was minted at a
requested commit, with main's tip and the count of later commits.

The workflow refuses to re-tag. It checks the changelog and release-notes
sections, that `[Unreleased]` is empty, the binding version and the SBOM, and it
requires green CI at the commit it tags: every job of the push-event `CI` run
there (`scripts/mint-ci-verdict.py`). Scheduled and dispatch runs at that commit
do not decide — the weekly run fails on the release's age, and must not block
the mint it asks for — but the run summary lists any that are not green. When it
refuses, the word says what to do:

- **pending** — a job has not finished (the run was dispatched too soon after
  the merge). Wait for the named run, then dispatch again.
- **cancelled** — a later push to main cancelled the run (`cancel-in-progress`).
  `gh run rerun <id>` with the named run, wait for it, then dispatch again.
- **failed** — a job failed, timed out, failed to start, or needs approval. Fix
  it on main.
- **not-run** — a job was skipped or neutral; no ci.yml job has an `if:`, so find
  out why.
- **unknown** — GitHub reported a conclusion the script does not know. Read it,
  then add it to the script's table.
- **none** — no push-event CI run at the commit: it reached main without a push
  run, which should not happen. Find out how before minting it.
- **could not read** — the `gh` call itself failed; its message is quoted. Not a
  verdict; dispatch again once the API answers. Never tag by hand: the v0.25.0 tag was
placed by hand (FND-322) because neither route existed; the `sha` input is that
route.

## 3. Build the assets in the container

```sh
git checkout main && git pull --ff-only       # HEAD on the new tag, clean tree
scripts/build-release-assets.sh
```

This builds the CLI, the GUI and a wheel for each of Python 3.14 and 3.15 in one digest-pinned manylinux2014
container, with the toolchain from `rust-toolchain.toml`, and copies the SBOM. It
then:

- loads each wheel in its own Python in the container and solves the corpus reference
  dipole against its pin (`scripts/smoke-wheel.py`). The image's Python 3.15 is a release
  candidate, so run the script once more with a final one before publishing:
  `python3.15 -I scripts/smoke-wheel.py <asset dir> corpus`;
- smoke-solves the same dipole with the built CLI;
- checks that the SBOM names the version;
- checks that the CLI's `--version` names the tag's commit, which the script
  computes on the host (`scripts/build-commit.sh`) and passes into the container,
  since the container cannot read `.git`;
- runs `scripts/check-asset-platform.py`, which refuses any asset requiring a
  newer glibc than the floor in `docs/project/release-asset-platform.toml`.

It takes the host-wide build lock itself, so don't wrap it in `flock`. It refuses
to write inside the worktree or on a tmpfs. Assets land in
`~/.cache/fnec-release-v<version>`, and the cargo cache in `~/.cache/fnec-release-build`.
`--dry-run` builds and checks without the tag, for trying the pipeline first. Every
run empties the compiled output there first, so nothing of a trial build reaches
the release files (FND-573); only the downloaded sources are kept.

The container never mounts the checkout (FND-483): the script copies the
working tree into `work.*` under `~/.cache/fnec-release-build`, mounts that copy
and the build directory's caches with `:Z` (under SELinux, which relabels them),
and removes the copy when it exits. A cache directory there that the script did
not make, such as one from a release before this change, is refused: delete
`~/.cache/fnec-release-build` once and rerun.

**Why a container** (FND-168): a native artifact inherits the build host's glibc.
On a rolling-release host, 0.19.0's new `sinh`/`cosh` calls bound GLIBC_2.44. The
host-built wheel would have stopped loading on every older distro, and maturin
only warned. Never build a release asset on the host. Raising the glibc floor
is a decision: edit the baseline file in a commit and say so in the release
notes.

The GUI links only core system libraries and loads Wayland, X11 and Vulkan at
runtime. Opening its window is a manual check on a machine with a display.

## 4. Publish

```sh
V=0.19.0; A=~/.cache/fnec-release-v$V
python3 - "$V" <<'PY' > $A.notes.md
import re, sys, pathlib
v = sys.argv[1]   # the heredoc is quoted, so $V must come in as an argument (FND-183)
t = pathlib.Path("docs/releasenotes.md").read_text()
m = re.search(rf"^## {re.escape(v)}[^\n]*\n(.*?)(?=^## \d|\Z)", t, re.M | re.S)
if not m:
    sys.exit(f"no '## {v}' section in docs/releasenotes.md")
print(m.group(1).strip())
PY
gh release create v$V --verify-tag --title "v$V — <release title>" --notes-file $A.notes.md $A/*
```

Then check the release page: it should be marked Latest, with five assets: CLI, GUI, two wheels, SBOM.

## 5. Clean up

Delete `~/.cache/fnec-release-v<version>`, its notes file, and
`~/.cache/fnec-release-build`. The cargo target is about 1.3 GB. Keep the
container image for the next release; `podman rmi` it when done with releases
for a while.
