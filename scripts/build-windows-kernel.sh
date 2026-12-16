#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
#
# Build fnec for 64-bit Windows, to install as 4nec2's kernel (PAR-011 P3).
#
#   scripts/build-windows-kernel.sh [--out DIR]
#
# Cross-compiles `nec-cli` for x86_64-pc-windows-gnu in a rust container pinned by
# digest (the toolchain matches rust-toolchain.toml), with Debian's mingw-w64.
# Output goes outside the worktree (default ~/.cache/fnec-windows-kernel): `fnec.exe`,
# the six copies 4nec2 runs (it picks its kernel by segment count, so all six are
# replaced, see docs/4nec2-drop-in.md), and BUILD-INFO with the image digest, the
# linker version and every file's sha256.
#
# The import table is checked against the DLLs every Windows 10+ install ships:
# wgpu links dxgi.dll and opengl32.dll at load time, both system DLLs; anything
# else would make the kernel fail to start on a machine without it, so the build
# refuses it.
#
# Tested only under Wine 10.0 (win64 prefix) with 4nec2 V5.9.3, never on Windows.
# The binary is unsigned. Not a release asset.
#
# SELinux (FND-451). The container mounts only what this script owns, each with
# `:Z` (scripts/container-export.sh): a copy of the working tree (tracked and
# untracked files, their own mtimes) under $out/work.*, removed on exit, and the
# caches $out/target and $out/cargo-home, which carry a marker the script left. The
# checkout is never mounted, so it is never relabelled; `--security-opt
# label=disable` is never used. The build takes the host-wide build lock, so two
# runs on one $out cannot relabel a cache under each other (FND-484).
set -euo pipefail

IMAGE="docker.io/library/rust:1.98.1-bookworm@sha256:c49256cbe5ea0188bc658a689500d70c41eb51f009a7a7be209caf60a944f3ec"
TARGET="x86_64-pc-windows-gnu"
NAMES=(nec2dxs500 nec2dxs1K5 nec2dxs3k0 nec2dxs5k0 nec2dxs8k0 nec2dxs11k)
# Every DLL the build may import: present on every Windows 10 and later.
ALLOWED="api-ms-win-core-synch-l1-2-0.dll api-ms-win-core-winrt-error-l1-1-0.dll \
bcryptprimitives.dll combase.dll dxgi.dll gdi32.dll kernel32.dll msvcrt.dll ntdll.dll \
oleaut32.dll opengl32.dll rpcrt4.dll setupapi.dll user32.dll userenv.dll ws2_32.dll"

out="$HOME/.cache/fnec-windows-kernel"
while [[ $# -gt 0 ]]; do
    case "$1" in
        --out) out="$2"; shift 2 ;;
        *) echo "usage: $0 [--out DIR]" >&2; exit 2 ;;
    esac
done

repo="$(git rev-parse --show-toplevel)"
real="$(realpath -m "$out")"
case "$real" in
    "$repo"|"$repo"/*) echo "$out is inside the worktree; build output belongs outside it" >&2; exit 1 ;;
esac
command -v podman >/dev/null || { echo "podman is needed" >&2; exit 1; }
command -v objdump >/dev/null || { echo "objdump (binutils) is needed for the import check" >&2; exit 1; }

# shellcheck source=scripts/host-build-lock.sh
source "$repo/scripts/host-build-lock.sh" "build-windows-kernel"
# shellcheck source=scripts/container-export.sh
source "$repo/scripts/container-export.sh"

mkdir -p "$out"
cx_owned_dir "$out/target"
cx_owned_dir "$out/cargo-home"
# The container cannot read .git: name the commit (and a dirty tree) here, as
# build.rs would (FND-264), from the same snapshot that is copied.
cx_export "$repo" "$out"
commit="$cx_label"
mkdir "$cx_work/meta"
podman run --rm \
    -v "$cx_src":/src:ro,Z \
    -v "$cx_work/meta":/meta:Z \
    -v "$out/target":/target:Z \
    -v "$out/cargo-home":/cargo-home:Z \
    -e CARGO_TARGET_DIR=/target -e CARGO_HOME=/cargo-home \
    -e FNEC_BUILD_COMMIT="$commit" "$IMAGE" bash -c "
    set -euo pipefail
    apt-get update -qq && apt-get install -y -qq gcc-mingw-w64-x86-64 >/dev/null
    rustup target add $TARGET >/dev/null
    dpkg-query -W -f='mingw-w64 \${Version}\n' gcc-mingw-w64-x86-64 > /meta/linker-version
    rustc --version > /meta/rustc-version
    cd /src && cargo build --release --locked --target $TARGET -p nec-cli
"
exe="$out/target/$TARGET/release/fnec.exe"
[[ -f "$exe" ]] || { echo "no $exe" >&2; exit 1; }

bad=""
while read -r dll; do
    lower="${dll,,}"
    [[ " $ALLOWED " == *" $lower "* ]] || bad="$bad $dll"
done < <(objdump -p "$exe" | sed -n 's/^\s*DLL Name: //p' | sort -u)
if [[ -n "$bad" ]]; then
    echo "fnec.exe imports DLLs Windows does not ship everywhere:$bad" >&2
    exit 1
fi

cp "$exe" "$out/fnec.exe"
for n in "${NAMES[@]}"; do cp "$exe" "$out/$n.exe"; done
{
    echo "fnec Windows kernel build"
    echo "commit $cx_head"
    echo "build $commit"
    echo "tree $cx_tree"
    echo "image $IMAGE"
    cat "$cx_work/meta/rustc-version" "$cx_work/meta/linker-version"
    (cd "$out" && sha256sum fnec.exe "${NAMES[@]/%/.exe}")
} > "$out/BUILD-INFO"
cat "$out/BUILD-INFO"
