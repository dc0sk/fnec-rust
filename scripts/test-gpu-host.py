#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Self-test of scripts/gpu-host.sh, the gate's "must this host run the GPU
tests" decision (FND-419).

Each case builds a fake /sys/class/drm tree (devices, connectors, render nodes,
the `version` file, as on a real host) and runs the sourced function under a
PATH that holds only what the case plants, so a real nvidia-smi on the host
cannot decide a case. Both directions are checked: hosts that must require a
GPU and hosts that must not.

Run: python3 scripts/test-gpu-host.py
"""

import os
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SCRIPT = os.path.join(ROOT, "scripts", "gpu-host.sh")
BASH = shutil.which("bash")


def build(base, cards):
    """cards: {"card1": "amdgpu", ...}; returns the drm dir."""
    drm = os.path.join(base, "class", "drm")
    os.makedirs(drm)
    with open(os.path.join(drm, "version"), "w") as f:
        f.write("drm 1.1.0 20060810\n")
    for i, (card, driver) in enumerate(sorted(cards.items())):
        drvdir = os.path.join(base, "bus", "drivers", driver)
        os.makedirs(drvdir, exist_ok=True)
        dev = os.path.join(base, "devices", f"0000:0{i}:00.0")
        os.makedirs(dev)
        os.symlink(drvdir, os.path.join(dev, "driver"))
        os.makedirs(os.path.join(drm, card))
        os.symlink(dev, os.path.join(drm, card, "device"))
        # A connector: its `device` is the card, which has no `driver`.
        conn = os.path.join(drm, f"{card}-DP-1")
        os.makedirs(conn)
        os.symlink(os.path.join(drm, card), os.path.join(conn, "device"))
        render = os.path.join(drm, f"renderD{128 + i}")
        os.makedirs(render)
        os.symlink(dev, os.path.join(render, "device"))
    return drm


def run(drm, path_dir, preset=None):
    env = {"PATH": path_dir, "HOME": path_dir}
    if preset is not None:
        env["FNEC_GPU_REQUIRED"] = preset
    out = subprocess.run(
        [BASH, "-c",
         'source "$1"; gpu_host_decide "$2"; '
         'printf "%s|%s|%s" "${FNEC_GPU_REQUIRED+set}" "${FNEC_GPU_REQUIRED-}" "$GPU_HOST_REASON"',
         "_", SCRIPT, drm],
        env=env, capture_output=True, text=True)
    if out.returncode != 0:
        raise AssertionError(f"exit {out.returncode}: {out.stderr}")
    is_set, value, reason = out.stdout.split("|", 2)
    return (value if is_set else None), reason


def fake_nvidia_smi(path_dir, output, status=0):
    p = os.path.join(path_dir, "nvidia-smi")
    with open(p, "w") as f:
        f.write(f"#!/bin/sh\nprintf '%s' '{output}'\nexit {status}\n")
    os.chmod(p, 0o755)


CASES = [
    # (name, cards, nvidia-smi output or None, preset, want value, reason fragment)
    ("amdgpu", {"card1": "amdgpu"}, None, None, "1", "amdgpu, card1"),
    ("two amdgpu cards", {"card1": "amdgpu", "card2": "amdgpu"}, None, None, "1", "amdgpu"),
    ("nvidia sysfs", {"card0": "nvidia"}, None, None, "1", "nvidia, card0"),
    ("virtio + amdgpu", {"card0": "virtio_gpu", "card1": "amdgpu"}, None, None, "1", "amdgpu, card1"),
    ("virtio only", {"card0": "virtio_gpu"}, None, None, None, "no listed driver"),
    ("hyperv only", {"card0": "hyperv_drm"}, None, None, None, "no listed driver"),
    ("i915 only", {"card0": "i915"}, None, None, None, "i915 (card0) present but not in the required list"),
    ("no cards", {}, None, None, None, "no listed driver"),
    ("nvidia-smi lists a GPU", {"card0": "virtio_gpu"}, "GPU 0: Fake (UUID: x)\n", None, "1", "nvidia-smi"),
    ("nvidia-smi lists none", {"card0": "virtio_gpu"}, "", None, None, "no listed driver"),
    ("preset 0 on amdgpu", {"card1": "amdgpu"}, None, "0", "0", "preset FNEC_GPU_REQUIRED=0"),
    ("preset empty on amdgpu", {"card1": "amdgpu"}, None, "", "", "preset FNEC_GPU_REQUIRED="),
]


def main():
    failures = []
    for name, cards, smi, preset, want, fragment in CASES:
        base = tempfile.mkdtemp(prefix="fnec-gpu-host-")
        try:
            drm = build(os.path.join(base, "sys"), cards)
            path_dir = os.path.join(base, "bin")
            os.makedirs(path_dir)
            if smi is not None:
                fake_nvidia_smi(path_dir, smi)
            got, reason = run(drm, path_dir, preset)
            # "no listed driver" alone: a virtual display driver earns no notice.
            exact = fragment == "no listed driver"
            if got != want or (reason != fragment if exact else fragment not in reason):
                failures.append(f"{name}: got {got!r} ({reason!r}), want {want!r} ({fragment!r})")
        finally:
            shutil.rmtree(base)
    # An absent drm directory: the glob matches nothing.
    base = tempfile.mkdtemp(prefix="fnec-gpu-host-")
    try:
        got, reason = run(os.path.join(base, "missing"), base)
        if got is not None or "no listed driver" not in reason:
            failures.append(f"missing drm dir: got {got!r} ({reason!r})")
    finally:
        shutil.rmtree(base)
    for f in failures:
        print("FAIL", f)
    print(f"{len(CASES) + 1 - len(failures)}/{len(CASES) + 1} gpu-host cases pass")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
