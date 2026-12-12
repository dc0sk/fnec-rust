#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
#
# End-to-end check of fnec as 4nec2's kernel, in a real 4nec2 under Wine
# (PAR-011 P3). Manual, not CI: it needs Wine, a 4nec2 install, Xvfb and xdotool.
#
#   scripts/par011-wine-e2e.sh KERNEL_DIR [DECK...]
#
# KERNEL_DIR holds the six kernel names to install (what
# scripts/build-windows-kernel.sh wrote). DECK names are the fixture decks in
# apps/nec-cli/tests/fixtures/par011 (default: the 7 printable ones and nt_net).
#
# The install is FOURNEC2_DIR (a `<prefix>/drive_c/4nec2`) or WINEPREFIX's
# drive_c/4nec2; with neither, ~/.wine-4nec2 if it exists, else ~/.wine. Wine runs
# in that prefix. The display is E2E_DISPLAY (default :99); an Xvfb is started
# there unless a display already answers, and a reused display that shows another
# 4nec2 fails each deck with "Main window: 2 found".
#
#   1. The six kernels in exe/ must be 4nec2 V5.9.3's originals (pinned sha256
#      below), or the run refuses before touching anything: a leftover fnec from a
#      run that died would otherwise be backed up as "original" (FND-442).
#      E2E_TRUST_KERNELS=1 accepts other kernels, for another 4nec2 version, but
#      still refuses one carrying fnec's banner. They are backed up
#      (exe/backup-<time>/, sha256 MANIFEST) and fnec is installed under all six
#      names (4nec2 picks its kernel by segment count).
#   2. For each deck (copied to models/zzpar011/): 4nec2 is started on it, its
#      main window is found by title, F7 opens the Generate dialog, and Generate
#      is clicked relative to the dialog. No position on the screen is assumed:
#      fixed positions missed the menu on another host (FND-442).
#   3. The cause of a failure is named, in this order: the main window did not
#      appear (or more than one); the Generate dialog did not appear; 4nec2 did
#      not write nec2d.tmp for this deck; it did, but no .out came within 60 s.
#      Otherwise the .out (either name 4nec2 uses: the full one, or the
#      eight-character one it renames from) is copied once and checked: a
#      printable deck must end in RUN TIME and carry fnec's banner, a refused one
#      (nt_net) must hold fnec's reason and no RUN TIME. The oracle is the file
#      4nec2 reads, not a screenshot.
#   4. The kernels are restored and checked against the pinned hashes (or, with
#      E2E_TRUST_KERNELS=1, the manifest). A failed restore says KERNEL RESTORE
#      FAILED, keeps the backup, and exits 4; a verified one removes the backup.
# A screenshot of each deck is kept beside the results.
#
# E2E_MOVE_MAIN=X,Y moves 4nec2's main window there before F7, to check that
# nothing depends on where it opens.
#
# 4nec2 skips Generate when the deck's .out is already newer than the deck, and
# shows the old result: the deck's .inp and .out (and its DOS 8.3 name's, in any
# letter case) are deleted before each run, so a stale file cannot pass for a
# fresh one.
#
# Exit: 0 every deck passed; 1 a deck failed or the run was refused; 4 the
# kernels could not be restored.
set -euo pipefail

kernels="${1:?usage: $0 KERNEL_DIR [DECK...]}"
shift
decks=("$@")
[[ ${#decks[@]} -gt 0 ]] || decks=(dip_free dip_ld dip_pec dip_gn0 dip_sweep two_src gm_gx nf nt_net)
repo="$(git rev-parse --show-toplevel)"
fixtures="$repo/apps/nec-cli/tests/fixtures/par011"
names=(nec2dxs500 nec2dxs1K5 nec2dxs3k0 nec2dxs5k0 nec2dxs8k0 nec2dxs11k)
# 4nec2 V5.9.3's own kernels, in the order of `names`.
pinned=(
    53bc739de6db04191b6344a5cfc486ea7238cfc48bb966571b52d1691f55fd5b
    70cf205821423623bded9a2a3ba776ca3adae3eb5d39d4ef7b67637483405841
    8c2063661f3ac0bcaf4cd4733d71384e6e450899596badd55a62e2db4a4b840b
    13c10f24d7d2ea5cf2f060cffbaae57ce039a7e8d9db79786d3ee9bac4ba9e02
    3a29c322efc134066650e78b7e54bf2387e8f36d5caa289fc3b16f2703cc9cd1
    2fb857ef4edd15c5a46fb2fe694502e965652e71f69855151b05210ddd410ace
)
main_title='^Main \[V'
dialog_title='^Generate \(F7\)'

refuse() { echo "refused: $*" >&2; exit 1; }

for t in wine Xvfb xdotool import timeout sha256sum; do
    command -v "$t" >/dev/null || refuse "$t is needed"
done

# The install and its Wine prefix. The deck is opened as C:\4nec2\..., so the
# install must be the prefix's drive_c/4nec2.
if [[ -n "${FOURNEC2_DIR:-}" ]]; then
    prefix="${FOURNEC2_DIR%/drive_c/4nec2}"
    [[ "$prefix" != "$FOURNEC2_DIR" ]] || refuse "FOURNEC2_DIR must be <wineprefix>/drive_c/4nec2: $FOURNEC2_DIR"
    if [[ -n "${WINEPREFIX:-}" && "$(realpath -m "$WINEPREFIX")" != "$(realpath -m "$prefix")" ]]; then
        refuse "WINEPREFIX ($WINEPREFIX) and FOURNEC2_DIR ($FOURNEC2_DIR) disagree"
    fi
elif [[ -n "${WINEPREFIX:-}" ]]; then
    prefix="$WINEPREFIX"
elif [[ -d "$HOME/.wine-4nec2" ]]; then
    prefix="$HOME/.wine-4nec2"
else
    prefix="$HOME/.wine"
fi
export WINEPREFIX="$prefix"
nec2="$prefix/drive_c/4nec2"
exe="$nec2/exe"
outdir="$nec2/out"
[[ -f "$exe/4nec2.exe" ]] || refuse "no 4nec2 at $exe/4nec2.exe"
for n in "${names[@]}"; do
    [[ -f "$kernels/$n.exe" ]] || refuse "$kernels has no $n.exe"
done

originals_in() { # dir: are the six there 4nec2's own?
    local i
    for i in "${!names[@]}"; do
        [[ "$(sha256sum < "$1/${names[$i]}.exe" | cut -d' ' -f1)" == "${pinned[$i]}" ]] || return 1
    done
}
trusted="${E2E_TRUST_KERNELS:-0}"
if ! originals_in "$exe"; then
    newest="$(ls -d "$exe"/backup-* 2>/dev/null | tail -n 1 || true)"
    if [[ "$trusted" != 1 ]]; then
        refuse "$exe does not hold 4nec2 V5.9.3's original kernels; restore them first${newest:+ (the newest backup is $newest)}, or set E2E_TRUST_KERNELS=1 for another 4nec2 version"
    fi
    for n in "${names[@]}"; do
        if grep -aq 'SOLVED BY FNEC' "$exe/$n.exe"; then
            refuse "$exe/$n.exe is an fnec kernel, not 4nec2's${newest:+ (the newest backup is $newest)}"
        fi
    done
fi

results="${E2E_RESULTS:-$HOME/.cache/fnec-par011-e2e/$(date +%Y%m%d-%H%M%S)}"
mkdir -p "$results"

export DISPLAY="${E2E_DISPLAY:-:99}"
display_up() { xdotool getdisplaygeometry >/dev/null 2>&1; }
xvfb=""
if ! display_up; then
    Xvfb "$DISPLAY" -screen 0 1600x1200x24 > "$results/xvfb.log" 2>&1 &
    xvfb=$!
    for _ in $(seq 20); do display_up && break; sleep 0.5; done
    display_up || { kill "$xvfb" 2>/dev/null || true; refuse "Xvfb did not start on $DISPLAY"; }
fi

# Backup, then the trap, then the install: a refusal above leaves no trap to
# "restore" a run that touched nothing.
backup="$exe/backup-$(date +%Y%m%d-%H%M%S)"
mkdir -p "$backup"
for n in "${names[@]}"; do cp "$exe/$n.exe" "$backup/"; done
(cd "$backup" && sha256sum "${names[@]/%/.exe}" > MANIFEST.sha256)

wait_no_main() { # seconds
    local i
    for ((i = 0; i < $1 * 2; i++)); do
        [[ -z "$(xdotool search --name "$main_title" 2>/dev/null || true)" ]] && return 0
        sleep 0.5
    done
    return 1
}
restore() {
    pkill -x 4nec2.exe 2>/dev/null || true
    wait_no_main 20 || true
    local n ok=1
    for n in "${names[@]}"; do cp "$backup/$n.exe" "$exe/$n.exe" || ok=0; done
    if [[ "$ok" == 1 ]]; then
        if [[ "$trusted" == 1 ]]; then
            (cd "$exe" && sha256sum -c "$backup/MANIFEST.sha256" --quiet) || ok=0
        else
            originals_in "$exe" || ok=0
        fi
    fi
    if [[ "$ok" == 1 ]]; then
        rm -rf "${backup:?}"
        echo "kernels restored and verified"
        return 0
    fi
    echo "KERNEL RESTORE FAILED: $exe does not hold the originals; they are in $backup" >&2
    return 1
}
on_exit() {
    local status=$? restored=1
    restore || restored=0
    rm -rf "${nec2:?}/models/zzpar011"
    # Kill only an Xvfb this started: `kill 0` would signal the whole process group.
    [[ -n "$xvfb" ]] && kill "$xvfb" 2>/dev/null
    [[ "$restored" == 1 ]] || exit 4
    exit "$status"
}
trap on_exit EXIT
for n in "${names[@]}"; do cp "$kernels/$n.exe" "$exe/$n.exe"; done
mkdir -p "$nec2/models/zzpar011"

mtime() { stat -c %.9Y "$1" 2>/dev/null || echo none; }
found_out() { # the deck's .out under either name, in any letter case
    find "$outdir" -maxdepth 1 -type f \( -iname "$1.out" -o -iname "$2.out" \) 2>/dev/null | head -n 1
}
last_line() { tr -d '\r' < "$1" | grep -v '^ *$' | tail -n 1; }

fail=0
for d in "${decks[@]}"; do
    deck_fail() {
        echo "$d: FAIL — $1"
        fail=1
        import -window root "$results/$d.png" 2>/dev/null || true
    }
    # The deck as 4nec2 opens it: the fixture's .inp plus EN.
    { tr -d '\r' < "$fixtures/$d.inp"; echo EN; } | sed 's/$/\r/' > "$nec2/models/zzpar011/$d.nec"
    lc="${d,,}"
    short="${lc:0:8}"
    find "$outdir" -maxdepth 1 -type f \( -iname "$lc.inp" -o -iname "$lc.out" -o -iname "$short.inp" -o -iname "$short.out" \) -delete

    pkill -x 4nec2.exe 2>/dev/null || true
    if ! wait_no_main 20; then deck_fail "the previous 4nec2 is still open"; continue; fi
    tmp_before="$(mtime "$exe/nec2d.tmp")"
    (cd "$exe" && wine 4nec2.exe "C:\\4nec2\\models\\zzpar011\\$d.nec" > "$results/$d.wine.log" 2>&1 &)

    mains="$(timeout 30 xdotool search --sync --onlyvisible --name "$main_title" 2>/dev/null || true)"
    count="$(grep -c . <<< "$mains" || true)"
    if [[ "$count" != 1 ]]; then deck_fail "Main window: $count found"; continue; fi
    main="$mains"
    if [[ -n "${E2E_MOVE_MAIN:-}" ]]; then
        xdotool windowmove "$main" "${E2E_MOVE_MAIN%,*}" "${E2E_MOVE_MAIN#*,}"
        sleep 0.5
    fi
    # Focus Main by a click in its Environment box (below the menu bar), then F7.
    xdotool mousemove --window "$main" 100 300 click 1
    sleep 0.5
    xdotool key --window "$main" F7 2>/dev/null
    dialogs="$(timeout 15 xdotool search --sync --onlyvisible --name "$dialog_title" 2>/dev/null || true)"
    count="$(grep -c . <<< "$dialogs" || true)"
    if [[ "$count" != 1 ]]; then deck_fail "Generate dialog: $count found"; continue; fi
    echo "$d: $(xdotool getwindowname "$dialogs")"
    sleep 0.5
    # "Use original file" is preselected; Generate sits at 40,155 in the dialog.
    xdotool mousemove --window "$dialogs" 40 155 click 1

    # 4nec2 writes nec2d.tmp, naming this deck's .inp, before it starts a kernel.
    wrote=0
    for _ in $(seq 20); do
        if [[ "$(mtime "$exe/nec2d.tmp")" != "$tmp_before" ]]; then
            named="$(tr -d '\r' < "$exe/nec2d.tmp" | head -n 1)"
            named="${named,,}"
            if [[ "$named" == "..\\out\\$short.inp" || "$named" == "..\\out\\$lc.inp" ]]; then wrote=1; break; fi
        fi
        sleep 0.5
    done
    if [[ "$wrote" != 1 ]]; then deck_fail "4nec2 did not write nec2d.tmp for this deck"; continue; fi

    # The .out is done when it ends in RUN TIME, or has not changed for 3 s
    # (fnec writes its file whole; the original kernels stream).
    out=""
    stable=0
    prev=""
    for _ in $(seq 120); do
        out="$(found_out "$lc" "$short")"
        if [[ -n "$out" ]]; then
            last_line "$out" 2>/dev/null | grep -q '^ RUN TIME' && break
            now="$(stat -c '%s %.9Y' "$out" 2>/dev/null || true)"
            if [[ -n "$now" && "$now" == "$prev" ]]; then
                stable=$((stable + 1))
                [[ "$stable" -ge 6 ]] && break
            else
                stable=0
            fi
            prev="$now"
        fi
        sleep 0.5
    done
    if [[ -z "$out" ]]; then deck_fail "4nec2 wrote nec2d.tmp for this deck; no .out after 60 s"; continue; fi

    # Read it once, from a copy: 4nec2 may rename the eight-character name.
    copy="$results/$lc.out"
    if ! cp "$out" "$copy" 2>/dev/null; then
        out="$(found_out "$lc" "$short")"
        if [[ -z "$out" ]] || ! cp "$out" "$copy" 2>/dev/null; then
            deck_fail "the .out vanished before it could be read"
            continue
        fi
    fi
    import -window root "$results/$d.png" 2>/dev/null || true
    echo "$d: output $(basename "$out")"
    if [[ "$d" == nt_net ]]; then
        if grep -q "FNEC: " "$copy" && ! grep -q "RUN TIME" "$copy"; then
            echo "$d: ok — refused, the kernel's failure written"
        else
            echo "$d: FAIL — a refused deck must leave fnec's reason and no RUN TIME"; fail=1
        fi
    elif grep -q "SOLVED BY FNEC" "$copy" && last_line "$copy" | grep -q "^ RUN TIME"; then
        echo "$d: ok — solved by fnec, RUN TIME written"
    else
        echo "$d: FAIL — no fnec banner or no RUN TIME (another kernel ran, or fnec failed)"; fail=1
    fi
done
pkill -x 4nec2.exe 2>/dev/null || true
echo "results: $results"
exit "$fail"
