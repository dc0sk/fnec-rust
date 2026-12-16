#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Copy a checkout's working tree into a scratch directory for a container build.

    export_tree.py REPO DEST

Copies every file `git ls-files -co --exclude-standard` names (tracked and
untracked-not-ignored), minus the tracked files deleted from the working tree,
with their own mtimes (`shutil.copy2`), into DEST, which must not exist yet.
Prints one line: the tree digest, a sha256 over every exported path and its
content, so a build can say exactly which tree it built (FND-451).

Why a copy and not `git archive`. A container under SELinux enforcing may not
read the user's checkout, and relabelling it (`:Z`) would change the label of
every file the user owns: so the build mounts a copy instead (FND-451/483). The
copy keeps the files' real mtimes on purpose: `git archive` stamps every file
with the commit's date, and cargo, finding sources older than the last build in
the persistent target directory, would judge a crate Fresh and ship the
previous build's code under the new commit's label (the FND-264 class). With the
real mtimes the cache is exactly as fresh as with the bind mount it replaces.
Untracked files are copied too, as the bind mount saw them and as
`build-commit.sh` counts them toward "-dirty".
"""

import hashlib
import os
import shutil
import subprocess
import sys


def git_list(repo, *args):
    out = subprocess.run(
        ["git", "-C", repo, "ls-files", "-z", *args],
        check=True,
        capture_output=True,
    ).stdout
    return [p for p in out.split(b"\0") if p]


def main(argv):
    if len(argv) != 2:
        print("usage: export_tree.py REPO DEST", file=sys.stderr)
        return 2
    repo, dest = argv
    top = subprocess.run(
        ["git", "-C", repo, "rev-parse", "--show-toplevel"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout.strip()
    if os.path.lexists(dest):
        print(f"export_tree.py: {dest} exists; the export goes into a new directory", file=sys.stderr)
        return 1
    deleted = set(git_list(top, "--deleted"))
    files = sorted(set(git_list(top, "-co", "--exclude-standard")) - deleted)
    os.makedirs(dest)
    digest = hashlib.sha256()
    for rel in files:
        src = os.path.join(os.fsencode(top), rel)
        dst = os.path.join(os.fsencode(dest), rel)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        digest.update(rel + b"\0")
        if os.path.islink(src):
            target = os.readlink(src)
            os.symlink(target, dst)
            digest.update(b"link\0" + target + b"\0")
        else:
            shutil.copy2(src, dst)
            with open(dst, "rb") as f:
                digest.update(hashlib.sha256(f.read()).digest())
    print(digest.hexdigest())
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
