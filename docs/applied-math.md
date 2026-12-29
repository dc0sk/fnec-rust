---
project: fnec-rust
doc: docs/applied-math.md
status: living
last_updated: 2026-12-26
---

# Applied Math Reference

## Overview

This document provides the theoretical foundation for fnec-rust's antenna solver. The solver uses the **Method of Moments (MoM)** to discretize Maxwell's equations, specifically the Electric Field Integral Equation (EFIE) or Hallén equation for thin-wire antennas.

**Key concepts:**
- **Integral equation**: The field scattered by a wire is expressed as a convolution of the unknown current with the free-space Green's function.
- **Discretization**: Wires are divided into segments, and current is approximated using basis functions (pulse, rooftop, or sinusoidal).
- **Point matching (collocation)**: The integral equation is enforced at test points (one per segment), producing a linear system $Z \cdot I = v$.
- **Matrix assembly**: The impedance matrix $Z$ contains entries computed via Green's function integrals; the RHS $v$ encodes excitation and boundary conditions.
- **Solution**: After solving for segment currents, feedpoint impedance is computed as $Z_{\mathrm{in}} = V_{\mathrm{source}} / I_{\mathrm{source}}$.

Formulations differ in:
- **EFIE vs. Hallén**: EFIE is a second-kind equation; Hallén is first-kind with homogeneous solutions.
- **Basis functions**: Pulse basis is simple but ill-conditioned; continuity-enforcing bases (rooftop, sinusoidal) improve convergence.
- **Numerical solution**: Direct methods (QR, SVD) are preferred over normal equations for stability.

See individual sections below for mathematical details on each formulation and practical solver notes.

## Symbols

- f: frequency [Hz]
- omega = 2*pi*f
  $$\omega = 2\pi f$$
- c0: speed of light in vacuum
- mu0, eps0: free-space constants
- eta0 = sqrt(mu0/eps0) and k = omega/c0 = 2*pi/lambda
  $$\eta_0 = \sqrt{\frac{\mu_0}{\varepsilon_0}}, \qquad k = \frac{\omega}{c_0} = \frac{2\pi}{\lambda}$$
- G(R) = exp(-j*k*R)/R (free-space Green's function)
  $$G(R) = \frac{e^{-jkR}}{R}$$

## Thin-wire EFIE (axial component)

For wire current I(z') and test point z, the boundary condition is:

E_inc(z) + E_scat(z) = 0
$$E_{\mathrm{inc}}(z) + E_{\mathrm{scat}}(z) = 0$$

With standard potential form:

E_scat = -j*omega*A_t - grad_t(Phi)
$$E_{\mathrm{scat}} = -j\omega A_t - \nabla_t \Phi$$

For a filamentary z-directed wire:

A_z(z) = (mu0/(4*pi)) * integral I(z') * G(R) dz'
$$A_z(z) = \frac{\mu_0}{4\pi}\int I(z')\,G(R)\,dz'$$

and scalar-potential contribution from charge (via continuity equation) introduces derivative terms in Pocklington form.

## Pocklington operator form

A common axial operator form is:

E_scat(z) = -(j*omega*mu0/(4*pi)) * integral I(z') * [ k^2 + d^2/dz^2 ] G(R) dz'
$$E_{\mathrm{scat}}(z) = -\frac{j\omega\mu_0}{4\pi}\int I(z')\left[k^2 + \frac{d^2}{dz^2}\right]G(R)\,dz'$$

After integration by parts (piecewise basis), endpoint derivative terms appear.

## Hallen form

Hallen recasts the wire equation into a first-kind integral equation with homogeneous terms, commonly represented as:

integral I(z') * G(R) dz' = F(z) + C1*cos(k*z) + C2*sin(k*z)
$$\int I(z')\,G(R)\,dz' = F(z) + C_1\cos(kz) + C_2\sin(kz)$$

For a current symmetric about the conductor's midpoint (a centre-fed isolated dipole) the `sin` component vanishes, so a `cos`-only solve is exact there — but only there. Any asymmetry (an off-centre feed, a parasitic or ground image that couples unevenly, an unequal collinear pair) needs both constants; a `cos`-only solve then returns a least-squares compromise, not the Hallén solution.

**fnec (since 2026-09-26, FND-158)** carries **both** `C1` and `C2` on every conductor with two free ends (`nec_solver::sin_eligible`: a merged conductor of ≥ 2 segments with no junction endpoint, and every conductor path of ≥ 2 segments) — in the delta-gap, conductor-path, sinusoidal-basis, current-source and GPU-resident solves; the plane-wave solves already did. Wires that end on a junction row in the plain route keep `cos` only: W wires with W − 1 current-continuity rows give W + 1 conditions for 2W constants, and closing that system needs equal-scalar-potential rows at each node plus one KCL row (Mei 1965; King/Wu) — not implemented, tracked as FND-162. That junction class is already guarded (warning; `--solver mpie` recommended). Along a *bent* conductor path the 1-D Hallén equation is incomplete at each bend; since FND-162 stage 1b each straight section carries its own `(C, D)`, every bend adds a continuity row and an equal-potential row, and the transverse divergence from non-parallel sections (Mei 1965's corner term, `nec_solver::corner`) enters the matrix — see `docs/hallen-bends.md` for the measured convergence to nec2c.

## Segment discretization notes

Given segment length dl and center-fed voltage source V0:

- Field-like RHS convention (point matching):
  rhs[m] may be represented in V/m units.
- Feedpoint reporting must remain:
  Z_in = V_source / I_source
  $$Z_{\mathrm{in}} = \frac{V_{\mathrm{source}}}{I_{\mathrm{source}}}$$

If internal rhs stores V0/dl at the driven segment, then:

V_source = (V0/dl) * dl
$$V_{\mathrm{source}} = \left(\frac{V_0}{dl}\right)dl$$

## Basis continuity and conditioning

Pulse basis (piecewise-constant current) allows per-segment jumps and can require strong cancellation of large terms. This often degrades conditioning in thin-wire EFIE systems.

Continuity-enforcing basis sets (rooftop/triangular or sinusoidal-like segment coupling) reduce non-physical junction behavior and generally improve practical convergence of feedpoint impedance.

## Useful matrix relationships

Given a pulse-basis segment-current vector I_seg and a continuity basis vector a with transformation T:

I_seg = T * a
$$I_{\mathrm{seg}} = Ta$$

Then original system Z * I_seg = v becomes:

Z * T * a = v
$$ZTa = v$$

A normal-equation solve (or QR/SVD preferred) can be formed as:

(T^H * Z^H * Z * T) * a = T^H * Z^H * v
$$\left(T^H Z^H Z T\right)a = T^H Z^H v$$

Recover segment currents by I_seg = T*a after solve.

## Numerical remarks

- Reduced-kernel self terms usually require singularity subtraction:
  G(R_eff) = [G(R_eff)-1/R_eff] + 1/R_eff
  $$G(R_{\mathrm{eff}})=\left[G(R_{\mathrm{eff}})-\frac{1}{R_{\mathrm{eff}}}\right]+\frac{1}{R_{\mathrm{eff}}}$$
  with analytic integral for 1/R_eff part.
- **The linear Hallén basis has no reduced kernel (FND-524).** The current runs on the
  wire's surface, so its kernel is the mean round it,
  $$K(d)=\frac{1}{\pi}\int_0^\pi \frac{e^{-jkR}}{R}\,d\varphi,\qquad R^2=d^2+4a^2\sin^2(\varphi/2),$$
  with `d` the distance between the two points on the axes and `a` the observer's radius. It
  is the exact kernel of a tube for two points on one axis, and is used as it stands there. The reduced one has no limit in the mesh: on a 5 m,
  6 mm dipole at 29.9 MHz the conductance passed the exact tube's at ten radii a piece and
  was 1.34 % under it at 2.1, where the mean is 0.12 % over it. The mean grows as `−ln d`
  where the reduced kernel stays finite, so the integrals take that part out in closed form
  (`nec_solver::ring`, `hat_elem`) and the one along a section is graded to it
  (`corner::running_hat_cs`). `pulse`, `sinusoidal` and the MPIE keep the reduced kernel.
- **Beside a wire the ring narrows (FND-547).** Uniform current round a tube acts outside it as
  a line does, so two parallel wires `p` apart have `ln(p/a)` per length, and the mean above
  would add `a²/p²` to it (the reduced kernel adds half that). For an observer at the distance
  `p` from the line of the source piece the ring's radius is therefore `r`, `4a²` becoming
  `4r²` above, with `x = p/a`:
  $$\frac{r^2}{a^2}=m\,(m-x),\qquad \ln m=\frac{t\ln x+\mathrm{Cl}_2(t)}{\pi},\qquad t=2\arcsin(x/2),$$
  and `r = 0`, the plain `1/R`, from `x = 2` on. `m` is chosen so that a long straight source
  gives the mean of its logarithm over the observer's surface. It is derived for parallel
  wires and a model at an angle. As `K` now depends on `p` too, the
  transverse term's part across the source has the factor `1 + 2 sin²(φ/2)·(r²/a²)′/x`.
- **End terms (FND-547).** The transverse term replaces the divergence of the vector potential
  by the integral of `w′K` over the hats. The two differ by `[w K]` at the ends of each piece,
  which cancel at a node only where both pieces have one kernel. At every bend and branch the
  linear basis therefore adds `[w K]` for each piece that ends there
  (`corner::run_end_terms`). Without them the current dips by up to 8 % beside a bend. A bend
  under 4.47e-6 rad, or one with a single piece on one side of it, is inside a straight
  section (FND-514) and has none, and the section's own pieces take the whole ring in the
  terms at its ends.
- **Which radius the Hallén reduced kernel takes (FND-362).** `R_eff = sqrt(|r − r′|² + a²)`
  with `a` the **observer** segment's radius, in the mutual element
  (`nec_solver::matrix::elem`, its GPU copy `zmatrix_fill.wgsl`) and in the corner term
  (`nec_solver::corner::f_n`). Row `i` of the Hallén system is the vector potential on
  segment `i`'s surface, `C cos ks + D sin ks` plus the forcing along ONE line; with the
  source's radius a thin section summed its own segments at the thin radius and a thick
  neighbour's at the thick one, the potential on no single line. The mismatch lives
  within a few radii of a step, so it shows only on fine meshes. The MPIE is the reference
  there (nec2c drifts on a step itself, FND-252); its pair radius is the geometric mean,
  which its Galerkin symmetry needs, and is a different formulation. Measured on a 5 m
  element at 29.9 MHz, 3 mm arms on a 6 mm centre, centre-fed (Hallén on the section
  graph, ohms):

  | centre segments | MPIE | source radius (before) | observer radius | geometric mean |
  |---|---|---|---|---|
  | 21 | 74.672 − j1.670 | 74.430 − j2.840 | 74.415 − j2.992 | 74.423 − j2.914 |
  | 41 | 74.794 − j1.348 | 74.736 − j1.522 | 74.674 − j2.111 | 74.706 − j1.805 |
  | 81 | 74.889 − j1.133 | 75.097 + j0.720 | 74.853 − j1.528 | 74.980 − j0.348 |
  | 121 | 74.936 − j1.032 | 75.463 + j3.441 | 74.935 − j1.290 | 75.212 + j1.206 |
  | 201 | 74.991 − j0.929 | 76.300 + j9.837 | 75.021 − j1.111 | 75.695 + j4.676 |

  With the source's radius the series diverged once segments were under about 10 radii
  of the thicker wire; with the observer's it settles, and `fnec converge --factors 1,3,9`
  extrapolates to 75.321 − j0.607 against the MPIE's 75.309 − j0.570. Any symmetric mean
  keeps about half the drift; the node rows' end extrapolation is not the cause (turning
  it off leaves the drift). A deck of one radius is unchanged bit for bit (the operand
  is the same number). The quadrature near a source's end is still graded on the
  source's radius (`corner::graded_breaks`), since it resolves that end's peak. The
  Pocklington element's mutual branch takes the bare distance and has no radius to choose.
- The augmented Hallén system is square on every route, and is factored directly with partial pivoting
  (FND-518). Its normal equations squared the condition number, and the Tikhonov term that kept them
  solvable moved a thick wire's impedance by ohms. An elimination's residual says nothing about the
  worth of its answer; the ratio of its smallest pivot to its largest does, and is caveated.
- Constraint enforcement (tip current, symmetry, feed normalization) should be explicit and unit-tested.

## Experimental solver residual budgets

The fallback-capable experimental modes use explicit residual budgets as safety rails, not as parity claims.

- `continuity`: relative L2 residual budget is `1e-3` (`CONTINUITY_REL_RESIDUAL_MAX` in `apps/nec-cli/src/solve_session.rs`). If the continuity-basis solve exceeds this threshold, the CLI emits a warning and falls back to the pulse solution path.
- `sinusoidal`: relative L2 residual budget defaults to `1e-2` (`SINUSOIDAL_REL_RESIDUAL_MAX_DEFAULT` in `apps/nec-cli/src/solve_session.rs`). It is user-tunable via `--sin-fallback-rel-max` or `FNEC_SIN_FALLBACK_REL_MAX` (CLI flag takes precedence). If the projected sinusoidal-basis solve exceeds the active threshold on a topology that otherwise passes the A4 topology gate, the CLI emits a warning and falls back to Hallen. The residual cannot see an error along the direction the system sees least (FND-520); a system near enough to singular for that is announced from its pivot ratio, below 1e-10.
- `sin_rel_res` in CLI diagnostics records the pre-fallback sinusoidal residual so automation can distinguish a successful sinusoidal solve from a guarded fallback.

These thresholds are intentionally stricter than "solver did not crash" but looser than the compatibility tolerance matrix. They exist to prevent experimental modes from silently returning numerically poor results while a more stable fallback exists.

## Scoped finite-ground approximation (GN0/GN2)

The current GN0/GN2 implementation is a scoped finite-ground approximation, not a full Sommerfeld/Norton ground solver.

- Runtime model: Hallen image contribution is scaled by a complex Fresnel-style reflection factor derived from `EPSE` and `SIG`.
- Current validation scope: above-ground wire cases that are explicitly locked in corpus CI (`dipole-gn0-fresnel-51seg`, `dipole-gn2-deferred`, and `dipole-gn2-near-ground-51seg`).
- Current non-goals: buried conductors (`z < 0`) and wires touching finite ground (wires standing on PEC ground are solved by explicit images, FND-082), loop/patch/surface classes, and broad claims of NEC-4-class accuracy outside the contracted corpus cases.

Known limitations of this approximation class:

- very low-height conductors where full Sommerfeld current distribution and surface-wave effects dominate
- strongly conductive or highly frequency-sensitive soil cases beyond the current regression set
- geometries whose ground interaction is not well captured by a single image/reflection-factor correction

Promotion path:

1. Keep expanding externally captured near-ground and finite-conductivity corpus fixtures.
2. Document the validity envelope of the Fresnel-style approximation against those fixtures.
3. Replace or complement the current approximation with a fuller Sommerfeld/Norton implementation when Phase 2 ground scope requires it.
