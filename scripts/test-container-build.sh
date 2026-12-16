#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
#
# Self-test of what the container builds mount (FND-451, FND-483, FND-484):
# build-windows-kernel.sh and build-release-assets.sh run against this checkout
# with a stub `podman` (and `objdump`) first on PATH, which records its argv and
# the mtimes of the tree it was given, and builds nothing. Asserted:
#   - no mount names the checkout, and every mount source lies under the
#     script's own directory ($out for the kernel, the build dir for the assets);
#   - every mount carries Z, the source mount ro;
#   - no --security-opt and no --privileged;
#   - the exported files keep the checkout's mtimes (a copy stamped "now" or with
#     the commit's date would make cargo's cache lie, FND-451);
#   - the scratch copy is removed after a success and after a failure;
#   - a cache that is a symlink, or holds files the script did not make, is
#     refused before anything is mounted;
#   - BUILD-INFO names the exported tree.
# Needs git and python3; no podman, no network, no cargo build.
set -uo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo"
real_home="$HOME"
export RUSTUP_HOME="${RUSTUP_HOME:-$real_home/.rustup}"
export CARGO_HOME="${CARGO_HOME:-$real_home/.cargo}"
# On disk, not on a tmpfs (the release script refuses one), outside the worktree.
mkdir -p "$real_home/.cache"
scratch="$(mktemp -d "$real_home/.cache/fnec-test-container.XXXXXX")"
trap 'rm -rf -- "$scratch"' EXIT
export HEAVY_BUILD_LOCK="$scratch/heavy-build.lock"

fails=0
pass() { echo "ok   $1"; }
fail() { echo "FAIL $1"; fails=$((fails + 1)); }

mkdir -p "$scratch/bin" "$scratch/log"
cat > "$scratch/bin/podman" <<'STUB'
#!/usr/bin/env bash
# Stub: record argv and the source tree's mtimes; fake the build's outputs.
n=$(( $(cat "$STUB_LOG/count" 2>/dev/null || echo 0) + 1 ))
echo "$n" > "$STUB_LOG/count"
printf '%s\n' "$@" > "$STUB_LOG/argv.$n"
src="" target="" meta="" wheel=""
prev=""
for a in "$@"; do
    if [[ "$prev" == "-v" ]]; then
        host="${a%%:*}"; rest="${a#*:}"; ctr="${rest%%:*}"
        case "$ctr" in
            /src|/io) src="$host" ;;
            /target) target="$host" ;;
            /meta) meta="$host" ;;
            /wheel) wheel="$host" ;;
        esac
    fi
    prev="$a"
done
if [[ -n "$src" ]]; then
    python3 - "$src" > "$STUB_LOG/mtimes.$n" <<'PY'
import os, sys
root = sys.argv[1]
for d, _, fs in os.walk(root):
    for f in fs:
        p = os.path.join(d, f)
        print(f"{os.path.relpath(p, root)}\t{os.lstat(p).st_mtime_ns}")
PY
fi
[[ "${STUB_FAIL_RUN:-0}" == "$n" ]] && exit 1
if [[ -n "$meta" ]]; then
    echo "rustc stub" > "$meta/rustc-version"
    echo "mingw-w64 stub" > "$meta/linker-version"
fi
if [[ -n "$target" ]]; then
    mkdir -p "$target/x86_64-pc-windows-gnu/release" "$target/release"
    echo exe > "$target/x86_64-pc-windows-gnu/release/fnec.exe"
fi
exit 0
STUB
cat > "$scratch/bin/objdump" <<'STUB'
#!/usr/bin/env bash
echo "	DLL Name: KERNEL32.dll"
STUB
chmod +x "$scratch/bin/podman" "$scratch/bin/objdump"
export PATH="$scratch/bin:$PATH"

# check_mounts LABEL ARGV_FILE ROOT SRC_CTR: the mount rules on one recorded run.
check_mounts() {
    local label="$1" argv="$2" root="$3" srcctr="$4" prev="" a host opts bad_under="" bad_repo="" bad_z="" ro=""
    while IFS= read -r a; do
        if [[ "$prev" == "-v" ]]; then
            host="${a%%:*}"
            opts="${a##*:}"
            case "$(realpath -m "$host")" in
                "$(realpath -m "$root")"/*) ;;
                *) bad_under="$bad_under $host" ;;
            esac
            case "$(realpath -m "$host")" in
                "$repo" | "$repo"/*) bad_repo="$bad_repo $host" ;;
            esac
            [[ ",$opts," == *",Z,"* ]] || bad_z="$bad_z $a"
            [[ "$a" == *":$srcctr:"* && ",$opts," == *",ro,"* ]] && ro=1
        fi
        prev="$a"
    done < "$argv"
    [[ -z "$bad_under" ]] && pass "$label: every mount lies under $root" || fail "$label: mounts outside $root:$bad_under"
    [[ -z "$bad_repo" ]] && pass "$label: no mount names the checkout" || fail "$label: mounts the checkout:$bad_repo"
    [[ -z "$bad_z" ]] && pass "$label: every mount carries Z" || fail "$label: mounts without Z:$bad_z"
    [[ -n "$ro" ]] && pass "$label: the source mount is ro" || fail "$label: the source mount is not ro"
    if command grep -q -x -e '--security-opt' -e '--privileged' -e '--security-opt=.*' "$argv"; then
        fail "$label: argv carries --security-opt or --privileged"
    else
        pass "$label: no --security-opt, no --privileged"
    fi
}

# check_mtimes LABEL MTIMES_FILE: every exported file has the checkout's mtime.
check_mtimes() {
    local label="$1" file="$2" out
    if out="$(python3 - "$repo" "$file" <<'PY'
import os, sys
repo, listing = sys.argv[1], sys.argv[2]
n = bad = 0
for line in open(listing):
    rel, ns = line.rstrip("\n").split("\t")
    n += 1
    if os.lstat(os.path.join(repo, rel)).st_mtime_ns != int(ns):
        bad += 1
        if bad <= 3:
            print(f"mtime differs: {rel}")
if n < 100 or bad:
    print(f"{n} files exported, {bad} with another mtime")
    sys.exit(1)
print(f"{n} files")
PY
    )"; then
        pass "$label: exported files keep the checkout's mtimes ($out)"
    else
        fail "$label: $out"
    fi
}

no_work_left() {
    local label="$1" dir="$2"
    if compgen -G "$dir/work.*" > /dev/null; then
        fail "$label: scratch copy left in $dir"
    else
        pass "$label: scratch copy removed"
    fi
}

reset_log() { rm -f "$scratch/log"/*; }
export STUB_LOG="$scratch/log"

# --- build-windows-kernel.sh: success -----------------------------------------
kout="$scratch/kernel-out"
reset_log
if bash scripts/build-windows-kernel.sh --out "$kout" > "$scratch/k.out" 2>&1; then
    pass "kernel: a stubbed build succeeds"
else
    fail "kernel: a stubbed build failed: $(tail -3 "$scratch/k.out")"
fi
if [[ -f "$scratch/log/argv.1" ]]; then
    check_mounts "kernel" "$scratch/log/argv.1" "$kout" /src
    check_mtimes "kernel" "$scratch/log/mtimes.1"
else
    fail "kernel: podman was never run"
fi
no_work_left "kernel success" "$kout"
expect_tree="$(python3 -I scripts/export_tree.py "$repo" "$scratch/tree-check")"
rm -rf -- "$scratch/tree-check"
if command grep -q -x "tree $expect_tree" "$kout/BUILD-INFO" 2>/dev/null; then
    pass "kernel: BUILD-INFO names the exported tree"
else
    fail "kernel: BUILD-INFO does not name tree $expect_tree"
fi

# --- build-windows-kernel.sh: failure still removes the copy ------------------
reset_log
if STUB_FAIL_RUN=1 bash scripts/build-windows-kernel.sh --out "$kout" > "$scratch/k2.out" 2>&1; then
    fail "kernel: a failing container run was reported as success"
else
    pass "kernel: a failing container run fails the build"
fi
no_work_left "kernel failure" "$kout"

# --- refusals: symlinked cache, a cache with the user's files ------------------
reset_log
lout="$scratch/link-out"
mkdir -p "$lout" "$scratch/elsewhere"
ln -s "$scratch/elsewhere" "$lout/target"
if bash scripts/build-windows-kernel.sh --out "$lout" > "$scratch/k3.out" 2>&1; then
    fail "kernel: a symlinked target cache was accepted"
elif [[ -e "$scratch/log/argv.1" ]]; then
    fail "kernel: refused a symlinked cache only after mounting"
else
    pass "kernel: a symlinked target cache is refused before any mount"
fi
reset_log
uout="$scratch/user-out"
mkdir -p "$uout/target"
echo "the user's file" > "$uout/target/notes.txt"
if bash scripts/build-windows-kernel.sh --out "$uout" > "$scratch/k4.out" 2>&1; then
    fail "kernel: a target cache holding the user's files was accepted"
elif [[ -e "$scratch/log/argv.1" ]]; then
    fail "kernel: refused a user's directory only after mounting"
else
    pass "kernel: a target cache holding the user's files is refused before any mount"
fi

# --- build-release-assets.sh --dry-run: mounts, then a failing second run ------
reset_log
fake_home="$scratch/home"
mkdir -p "$fake_home"
rout="$scratch/release-out"
if HOME="$fake_home" STUB_FAIL_RUN=2 bash scripts/build-release-assets.sh --dry-run --out "$rout" > "$scratch/r.out" 2>&1; then
    fail "release: a failing container run was reported as success"
else
    pass "release: a failing container run fails the build"
fi
rbuild="$fake_home/.cache/fnec-release-build"
if [[ -f "$scratch/log/argv.1" && -f "$scratch/log/argv.2" ]]; then
    check_mounts "release run 1" "$scratch/log/argv.1" "$rbuild" /io
    check_mounts "release run 2" "$scratch/log/argv.2" "$rbuild" /io
    check_mtimes "release" "$scratch/log/mtimes.1"
else
    fail "release: podman did not run twice: $(tail -3 "$scratch/r.out")"
fi
no_work_left "release failure" "$rbuild"

if [[ "$fails" -ne 0 ]]; then
    echo "container-build self-test: $fails failure(s)"
    exit 1
fi
echo "container-build self-test OK"
