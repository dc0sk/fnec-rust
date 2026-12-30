#!/usr/bin/env python3
"""Load the fnec_py wheel built for the Python running this, and solve with it.

A wheel is compiled for one Python version. pyo3 0.23 knows none after 3.13, so a
wheel for a later one is built with `PYO3_USE_ABI3_FORWARD_COMPATIBILITY`, and
only importing it there shows that it loads. scripts/build-release-assets.sh runs
this in the build container, once for each Python it built a wheel for.

Usage: pythonX.Y scripts/smoke-wheel.py <wheel-dir> <corpus-dir>
"""

import json
import sys
import tempfile
import zipfile
from pathlib import Path


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print(__doc__.strip().splitlines()[-1], file=sys.stderr)
        return 2
    tag = f"cp{sys.version_info.major}{sys.version_info.minor}"
    wheels = sorted(Path(argv[1]).glob(f"fnec_py-*-{tag}-{tag}-*.whl"))
    if len(wheels) != 1:
        print(f"smoke wheel: {len(wheels)} wheels for {tag} in {argv[1]}, expected 1", file=sys.stderr)
        return 1
    corpus = Path(argv[2])
    case = json.loads((corpus / "reference-results.json").read_text(encoding="utf-8"))["cases"]["dipole-freesp-51seg"]
    pin, gate = case["feedpoint_impedance"], case["tolerance_gates"]
    with tempfile.TemporaryDirectory() as tmp:
        with zipfile.ZipFile(wheels[0]) as z:
            z.extractall(tmp)
        sys.path.insert(0, tmp)
        import fnec_py

        got = fnec_py.solve_deck_str((corpus / case["deck_file"]).read_text(encoding="utf-8"))
    r, x = got["z_re"], got["z_im"]
    if abs(r - pin["real_ohm"]) > gate["R_absolute_ohm"] or abs(x - pin["imag_ohm"]) > gate["X_absolute_ohm"]:
        print(f"smoke wheel: {wheels[0].name} gives {r}+j{x} on the reference dipole; the corpus pins {pin}", file=sys.stderr)
        return 1
    print(f"smoke wheel OK — {wheels[0].name} in Python {sys.version.split()[0]}: {r:.6f}+j{x:.6f}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
