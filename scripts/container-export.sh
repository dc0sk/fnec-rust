# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
#
# What a container build may mount, and how (FND-451, FND-483). Sourced, not
# executed, by build-windows-kernel.sh and build-release-assets.sh.
#
# Under SELinux enforcing a container may neither read nor write a plain bind
# mount of the user's home (measured 2026-12-14). Two ways out were wrong: `:Z`
# on the checkout relabels every file the user owns (build-release-assets.sh did
# that, FND-483), and `--security-opt label=disable` turns the separation off.
# So a container mounts only directories this script owns, each with `:Z`:
#
#   - a scratch COPY of the working tree (cx_export), never the checkout itself;
#   - cache directories it created or marked earlier (cx_owned_dir), never one
#     the user named and filled: `:Z` relabels whatever is in it.
#
# `:Z` is a no-op where SELinux is off, so there is one code path.

cx_marker=".fnec-container-dir"
cx_work=""
cx_work_parent=""

# cx_owned_dir DIR: make DIR safe to mount with :Z, or refuse. A symlink is
# refused (the label would land on its target); a new or empty directory is
# created and marked; an existing non-empty one must carry the marker this
# function leaves, so a directory with the user's own files is never relabelled.
cx_owned_dir() {
    local dir="$1"
    if [[ -L "$dir" ]]; then
        echo "$dir is a symlink; a container cache must be a directory this script made" >&2
        exit 1
    fi
    if [[ -e "$dir" && ! -d "$dir" ]]; then
        echo "$dir is not a directory" >&2
        exit 1
    fi
    if [[ -d "$dir" && ! -e "$dir/$cx_marker" && -n "$(ls -A "$dir" 2>/dev/null)" ]]; then
        echo "$dir holds files this script did not make; a container mount would relabel them (FND-483)." >&2
        echo "Name another directory, or delete $dir if it is an old cache of this script." >&2
        exit 1
    fi
    mkdir -p "$dir"
    touch "$dir/$cx_marker"
}

cx_cleanup() {
    if [[ -n "$cx_work" && -n "$cx_work_parent" && "$cx_work" == "$cx_work_parent"/work.* && -d "$cx_work" ]]; then
        rm -rf -- "$cx_work"
    fi
}

# cx_export REPO PARENT: copy REPO's working tree to a new $PARENT/work.XXXXXX/src
# (export_tree.py: tracked and untracked files, their own mtimes) and remove it
# when the calling script exits. Sets cx_work, cx_src and cx_tree (the export's
# content digest). PARENT must be a directory the caller owns (cx_owned_dir).
#
# One snapshot: the commit label and HEAD are taken before and after the copy,
# and a tree that changed meanwhile is refused, so BUILD-INFO names what was
# built rather than what HEAD is by the time the build ends.
cx_export() {
    local repo="$1" parent="$2" head_before label_before
    head_before="$(git -C "$repo" rev-parse HEAD)"
    label_before="$("$repo/scripts/build-commit.sh")"
    cx_work_parent="$parent"
    cx_work="$(mktemp -d "$parent/work.XXXXXX")"
    trap cx_cleanup EXIT
    cx_src="$cx_work/src"
    cx_tree="$(python3 -I "$repo/scripts/export_tree.py" "$repo" "$cx_src")" || {
        echo "cannot export the working tree of $repo" >&2
        exit 1
    }
    if [[ "$(git -C "$repo" rev-parse HEAD)" != "$head_before" \
          || "$("$repo/scripts/build-commit.sh")" != "$label_before" ]]; then
        echo "the checkout changed while it was copied; run the build again" >&2
        exit 1
    fi
    cx_head="$head_before"
    cx_label="$label_before"
}
