---
project: fnec-rust
doc: docs/sbom.md
status: living
last_updated: 2027-01-02
---

# SBOM

This file is the **curated** view: the significant components used in or referenced by
fnec-rust, with license, authors, activity status and source URL. Update it whenever a
dependency is added, removed, or its status changes.

The **complete** machine-readable SBOM is generated per release and attached to the GitHub
release as `SBOM-v<version>.spdx.json` (SPDX 2.3, `cargo sbom`). It covers the full
transitive graph — 525 packages at v0.19.0 — where this table covers the ones a reader
needs to reason about. Both are shipped; neither replaces the other.

**No dependency left, arrived or moved between v0.30.0 and v0.31.0.** Set difference over
`(name, versionInfo)` pairs: 410 packages before and after; only the nine workspace members' own
versions moved (0.30.0 → 0.31.0).

**No dependency left, arrived or moved between v0.29.0 and v0.30.0.** Set difference over
`(name, versionInfo)` pairs: 410 packages before and after; only the nine workspace members' own
versions moved (0.29.0 → 0.30.0).

**No dependency left, arrived or moved between v0.28.0 and v0.29.0.** Set difference over
`(name, versionInfo)` pairs: 410 packages before and after; only the nine workspace members' own
versions moved (0.28.0 → 0.29.0).

**No dependency left, arrived or moved between v0.27.1 and v0.28.0.** Set difference over
`(name, versionInfo)` pairs: 410 packages before and after; only the nine workspace members' own
versions moved (0.27.1 → 0.28.0).

**119 packages left and 3 arrived between v0.27.0 and v0.27.1.** Set difference over
`(name, versionInfo)` pairs: 526 packages before, 410 after. All of it is the GUI's file
dialogs: `rfd` 0.14.1 → 0.17.2, which no longer brings `zbus` 4.4.0 (RUSTSEC-2026-0724) and
the `ashpd`, `async-*`, `dark-light` and `url` trees behind it; `pollster` 0.4.0 and
`objc2-app-kit` 0.3.2 arrived with it. The other entries that moved are the nine workspace
members' own versions (0.27.0 → 0.27.1). No entry covers the system's `libdbus-1`, which
the GUI loads at run time where it is present.

**No dependency left or arrived between v0.26.0 and v0.27.0; three moved.** Set difference
over `(name, versionInfo)` pairs: 526 packages before and after. `serde_json` 1.0.149 →
1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650), `url` 2.5.8 → 2.5.9 (RUSTSEC-2026-0592) and
with it `form_urlencoded` 1.2.2 → 1.2.3; the other entries that moved are the nine workspace
members' own versions (0.26.0 → 0.27.0). One `DEPENDS_ON` relationship arrived, `nec_solver`
on `rayon` (FND-404).

**No dependency left or arrived between v0.25.0 and v0.26.0.** Set difference over
`(name, versionInfo)` pairs: 526 packages before and after; the only entries that moved
are the nine workspace members' own versions (0.25.0 → 0.26.0). Two edges inside the
graph moved from development to normal dependencies, so the SBOM gains two `DEPENDS_ON`
relationships (1545 → 1547): `nec-cli` on `serde_json` 1.0.149 (`fnec match`, #630) and
`nec_accel` on `nec_model` (the shared physical constants, FND-297 b, #644).

**No dependency left or arrived between v0.24.0 and v0.25.0.** Set difference over
`(name, versionInfo)` pairs: 526 packages before and after; the only entries that moved
are the nine workspace members' own versions (0.24.0 → 0.25.0).

**No dependency left or arrived between v0.23.0 and v0.24.0.** Set difference over
`(name, versionInfo)` pairs: 526 packages before and after; the only entries that moved
are the nine workspace members' own versions (0.23.0 → 0.24.0).

**The wgpu 29 → 30 bump between v0.22.0 and v0.23.0** (525 packages before, 526 after;
set difference over `(name, versionInfo)` pairs). `wgpu`, `wgpu-core`, `wgpu-hal`,
`wgpu-types`, `wgpu-naga-bridge`, the three `wgpu-core-deps-*` and `naga` moved 29.0.3 →
30.0.1, with `naga-types` 30.0.1 new; `gpu-descriptor` 0.3.2 and `gpu-descriptor-types`
0.2.0 left; `bit-set` 0.9.1 → 0.10.0. The web-target crates moved with it (`wasm-bindgen`
0.2.120 → 0.2.129 and its four siblings, `js-sys`/`web-sys` 0.3.97 → 0.3.106), and two
arrived under them: `syn` 3.0.9 (beside the existing 2.x, for `wasm-bindgen-macro-support`)
and `tokio` 1.53.3 (for `wasm-bindgen-futures`, reached from the GUI's `iced`). Apart from
these, only the nine workspace members' own versions moved (0.22.0 → 0.23.0).

**One dependency left between v0.18.0 and v0.19.0 and none arrived:** `sha2` 0.10.9,
which only the unused result cache called (removed, FND-155). Established by set
difference over `(name, versionInfo)` pairs between the old and new SBOM: 526 packages
before, 525 after; apart from `sha2`, the only entries that moved are the nine workspace
members' own versions (0.18.0 → 0.19.0). Set *difference*, not a hash of the sets —
Python's set hashing is randomised per process, which produced a false "identical"
during an earlier release.

## Conventions

- Activity: Active | Maintenance | Inactive | Unknown
- Role: Runtime | Dev | CI | Reference (reference = used for validation/study only, not linked or compiled into fnec-rust)
- License column uses SPDX identifiers.

## Project crates (fnec-rust internal)

| Component | Role | License | Activity | Source |
|:----------|:----:|:-------:|:--------:|:------|
| nec_parser | Runtime | GPL-3.0-only | Active | crates/nec_parser |
| nec_model | Runtime | GPL-3.0-only | Active | crates/nec_model |
| nec_solver | Runtime | GPL-3.0-only | Active | crates/nec_solver |
| nec_accel | Runtime | GPL-3.0-only | Active | crates/nec_accel |
| nec_report | Runtime | GPL-3.0-only | Active | crates/nec_report |
| nec_project | Runtime | GPL-3.0-only | Active | crates/nec_project |
| nec_worker | Runtime | GPL-3.0-only | Active | crates/nec_worker |
| nec-cli | Runtime | GPL-3.0-only | Active | apps/nec-cli |
| nec-gui | Runtime | GPL-3.0-only | Active | apps/nec-gui |
| nec-tui | Runtime | GPL-3.0-only | Active | apps/nec-tui |

## External runtime dependencies (to be confirmed as selected)

| Dependency | Purpose | License | Activity | Source |
|:-----------|:--------|:-------:|:--------:|:------|
| rayon | CPU parallelism | MIT OR Apache-2.0 | Active | https://github.com/rayon-rs/rayon |
| iced | GUI framework | MIT | Active | https://github.com/iced-rs/iced |
| ratatui | TUI framework | MIT | Active | https://github.com/ratatui-org/ratatui |
| faer | Linear algebra | MIT OR Apache-2.0 | Active | https://github.com/sarah-ek/faer-rs |
| wgpu | GPU compute backend | MIT OR Apache-2.0 | Active | https://github.com/gfx-rs/wgpu |

**License note**: all external runtime dependencies must be compatible with GPL-3.0-only distribution.
Verify each crate's SPDX before adding it. MIT, Apache-2.0, BSD, GPL-3.0-only, and LGPL-2.1-or-later variants are compatible. GPL-2.0-only is **not** compatible.

## CI and tooling

| Tool | Purpose | License | Activity | Source |
|:-----|:--------|:-------:|:--------:|:------|
| GitHub Actions | CI/CD | Proprietary (SaaS) | Active | https://github.com/features/actions |
| actions/checkout | Checkout action | MIT | Active | https://github.com/actions/checkout |
| cargo | Rust build/test | MIT OR Apache-2.0 | Active | https://github.com/rust-lang/cargo |
| rustfmt | Code formatting | MIT OR Apache-2.0 | Active | https://github.com/rust-lang/rustfmt |
| clippy | Linting | MIT OR Apache-2.0 | Active | https://github.com/rust-lang/rust-clippy |
| cargo-sbom | SPDX SBOM generation (run on version bump) | MIT OR Apache-2.0 | Active | https://github.com/psastras/sbom-rs |
| GitHub CLI (`gh`) | PR/issue/milestone automation | MIT | Active | https://github.com/cli/cli |
| jq | JSON querying in automation and terminal workflows | MIT | Active | https://github.com/jqlang/jq |
| Wine | Windows binary compatibility layer for 4nec2/NEC2 fallback runs | LGPL-2.1-or-later | Active | https://www.winehq.org/ |
| poppler (`pdftotext`) | PDF text extraction for validation-manual analysis workflows | GPL-2.0-or-later | Active | https://poppler.freedesktop.org/ |

## Reference implementations (study and validation only — no code inclusion)

| Component | Role | License | Activity | Source | Notes |
|:----------|:----:|:-------:|:--------:|:------|:------|
| xnec2c (KJ7LNW fork) | Reference | GPL-3.0-only | Active | https://github.com/KJ7LNW/xnec2c | **No code may be copied or adapted into fnec-rust.** Used as reference engine to generate golden test corpus outputs and as algorithmic study material only. |
| xnec2c-optimize | Reference | GPL-3.0-only (plus unknown notices) | Maintenance | https://github.com/KJ7LNW/xnec2c-optimize | External optimizer-loop comparator for objective-driven geometry tuning workflows around xnec2c. Study and workflow-parity reference only. |
| yeti01/nec2 | Reference | Unknown | Maintenance | https://github.com/yeti01/nec2 | Open NEC2 FORTRAN baseline for classic batch execution and Sommerfeld/Norton-capable CLI behavior. Study/validation only. |
| tmolteno/necpp | Reference | GPL-2.0-only | Active | https://github.com/tmolteno/necpp | Embeddable NEC2-compatible library baseline for automation, bindings, and geometry diagnostics. Study only; **must not be incorporated** due to GPL-2.0-only incompatibility. |
| 4nec2 | Reference | Proprietary freeware | Maintenance | https://www.4nec2.net/ | Primary product workflow comparator and fallback external reference when xnec2c is unsuitable. No code inclusion. |
| EZNEC Pro+ | Reference | Proprietary freeware | Maintenance | https://www.eznec.com/ | Workflow and usability comparator, especially for mainstream antenna-design tasks. No code inclusion. |
| AutoEZ | Reference | Proprietary commercial | Active | https://www.eznec.com/AutoEZ.htm | Automation-workflow comparator for variable studies, resonance search, convergence analysis, matching-network helpers, and orchestration. Purchase deferred until Phase 3 workflow benchmarking. |
| NEC-5 Validation Manual (Burke 2019, LLNL-SM-791163) | Reference | Publication (rights reserved) | Maintenance | https://ipo.llnl.gov/sites/default/files/2020-07/NEC5%20Validation%20Manual%20092419.pdf | Validation-coverage reference for scenario classes: kernel behavior, source models, dipole convergence, surface/junction behavior, and loops/wires over ground. |

## License compatibility policy (GAP-008)

- fnec-rust is GPL-3.0-only.
- All runtime and dev dependencies must be GPL-3.0-compatible (MIT, Apache-2.0, BSD, GPL-3.0-only, LGPL-2.1-or-later are acceptable).
- GPL-2.0-only code is **incompatible** and must never be incorporated.
- Reference-role entries are exempt from the compatibility requirement but must be clearly marked.
