---
project: fnec-rust
doc: docs/ph9-chk-004-near-field.md
status: living
last_updated: 2026-12-27
---

# PH9-CHK-004: near electric and magnetic field (NE / NH cards)

## Requirement / change

Roadmap `PH9-CHK-004` (CP-003, PRT-003): near-field output. fnec computed the
far-field radiation pattern but had no near-field capability. This adds the `NE`
card — the electric field on a grid of observation points near the antenna, for
EMC / coupling / field-exposure analysis.

## Design

The near field is post-processing over the already-solved segment currents (like
the radiation pattern — no solver changes). Since FND-558 each half of a segment
carries the sinusoid (`I″ = −k²I`) through its midpoint's current and the current at
its node. At a node the outward currents add to nothing, and the arms share the charge
as in NEC-2, a thick wire holding more. The field of such a current is closed: with `u`
from the point to an end along the wire, `ρ` across it, `R² = u² + ρ²` and `[·]` the
far end less the near one,

```
jk·E_z   = (η/4π)·[ −(I·u/R·(1/R + jk) + I′)·e^{-jkR}/R ]
jk·ρ·E_ρ = (η/4π)·[ (I·ρ²/R³ − jk·I·u²/R² − I′·u/R)·e^{-jkR} ]
ρ·H_φ    = (1/4π)·[ (I·u/R + I′/jk)·e^{-jkR} ]
```

It includes the point charge a current leaves where it stops; those cancel at every
node. `ρ` is never less than the wire's radius.

Before, each segment was one Hertzian element `I·L·û` at its midpoint, whose end
charges cancel nowhere: wrong by orders of magnitude within about two segment lengths
of a wire.

- `nec_solver::near_e_field(segs, i_vec, freq, points) -> Vec<NearFieldE>`.
- `nec_model::NeCard` + parser: `NE I1 NX NY NZ X0 Y0 Z0 DX DY DZ` (rectangular
  grid; `I1 = 0`). Spherical (`I1 ≠ 0`) is skipped with a warning.
- `nec-cli::solve_session::build_near_field_rows` generates the grid and emits a
  `NEAR_FIELD / X Y Z EX_RE EX_IM EY_RE EY_IM EZ_RE EZ_IM` report section.

### Magnetic field (NH card)

The `NH` card is the exact magnetic companion, of the same currents, reusing the same
grid layout and infrastructure.

`nec_solver::near_h_field` emits a `NEAR_H_FIELD / X Y Z HX_RE … HZ_IM` section.

### Over real ground (FND-562)

`src/near_ground.rs` adds the field a finite ground reflects of the given currents: `K ×` the
perfect ground's image in closed form, and a remainder of six radial integrals, summed over
three points a piece of segment. E's integrals are the solver's; H's follow from the same plane
waves with the reflected polarisations changed places (`k̂ × p̂ = ŝ`, `k̂ × ŝ = −p̂`). They come from
a table where that takes fewer of them than the points do.

nec2c checks E where every segment's image is within 0.95 λ of the point (within 0.4 %,
over 13 / 0.005; nearer over wetter ground, `docs/corpus-validation-strategy.md`). It
does not check H, which over `GN 2` it takes from a reflection-coefficient image; `curl E` does.

### Accuracy boundary

Against nec2c on a nine times finer mesh, eight antennas, 2 cm to 10 m from the wires:
1 to 4 % at the median point, E and H. The rest is the currents' own error: their slope
jumps at each midpoint, which fills a null to about 1 % of the field beside it; within a
centimetre of a tip, whose steeper current (FND-529) only the solve knows, and within a segment of a source, a lumped load or a joint of
unequal wires or pieces expect 10 to 60 %; beside tips and sources NEC-2 has errors
of the same size on the same mesh. With segments longer than λ/3 the values mean nothing
(the node rule is held at λ/3, past which it would reach a pole), and the coarse-mesh
warning says so. A point
inside a wire gets the surface's field, and a warning.

## Validation (`crates/nec_solver/tests/near_field.rs`)

- **Far-limit vs gain-derived far field** — at 200 λ the field is transverse
  (`E_r/E_θ < 0.01`) and its magnitude matches the independently gain-derived far
  field `|E_θ| = √(G·2η·P_in/4π)/r` to **0.02 %**. This validates both the
  formula and the absolute normalization.
- **Broadside polarization** — on the equatorial x-axis a z-dipole's E field is
  purely z-polarized (parallel to the wire), with `Ey = 0` by symmetry.
- **Magnetic far-limit** — at 200 λ the ratio `|E|/|H|` equals the free-space
  impedance `η = 376.73 Ω` (to 0.02 %) and `H` is azimuthal (transverse to `r̂`,
  purely `φ̂`), confirming the plane-wave `E ⟂ H ⟂ r̂` relationship.

- **Near the wires** (`apps/nec-cli/tests/near_field_near_wires.rs`, FND-558) — nec2c from
  5 cm on, `curl E = −jωμ0·H` at 2 cm, a monopole's foot, a step in radius.

## Test results

`cargo test --workspace`: **583 passed**, 0 failed (was 581; +3 near-field tests);
clippy clean. The `NEAR_FIELD` section only appears when an `NE` card is present,
so existing report contracts are unaffected. `docs/card-support-matrix.md` gains
`NE` and `NH` → Partial.
