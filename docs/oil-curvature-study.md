# Paint Film Lab — curvature-energy relaxation

Open Scientific Atelier → Paint Film Lab → Curvature. The detached closed-grid
study is independent of the canvas and all live Wet Material settings.
Choose one of five virtual patterns, mobile/fixed heights, surface weight,
optional numerical mobile-height uniformity weight, transfer resistance,
threshold and maximum face transfer. Load/replay the draft explicitly at
an integer model sweep. Advance, return one sweep or reset the loaded
example; earlier states are exact recomputations from the unchanged seed.
Physical dissipation is **not** reversible. Idle frames do not advance it.

Both grids use one shared height scale; amber and slate are category keys,
not pigment mixtures or optical rendering. Crossed cells are outside the
closed graph and cannot donate, receive or influence its energy. Their
existing stock remains part of the exact inventory. Four illustrative pigment
categories and one carrier are separately conserved in both mobile and fixed
inventories; fixed stock stays in its original cell.

## Independent model

For each admitted cell let m be total mobile height, f the fixed height and
H=m+f. For the closed graph of unique cardinal faces and admitted cells:

- E = γ Σ_faces (H_i−H_j)² + η Σ_cells m_i².
- Local curvature-like energy gradient L_i = Σ_neighbors(H_i−H_j).
- A signed integer x transfers mobile stock from i to j, with its feasible
  interval restricted by donor volume, recipient **current** free space and
  the chosen maximum face amount. The exact energy change is
  ΔE=A*x²+2*g*x, with A=γ(deg_i+deg_j+2)+2η and
  g=γ(L_j−L_i)+η(m_j−m_i). The direct shared edge changes by 2*x.
- Minimize ΔE+R*x²+2Y|x| over the admitted integer interval. Nonnegative
  weights R/Y penalize transfers, not the energy being reported. If
  |g|≤Y, zero is optimal; otherwise test zero and floor/ceil of the
  clipped continuous magnitude (|g|−Y)/(A+R), opposite the sign of g.
  Prefer the smaller magnitude on a tie; zero wins zero-gain ties.
- Each accepted nonzero move strictly decreases E because its penalized
  objective is negative. Proportional integer channel sampling preserves
  every category exactly; no fractional stock is invented. A full-grid
  energy recomputation, exact inventory and per-cell fixed/closed owner
  checks independently verify every returned sweep.

Sequential local sweeps visit each cardinal face once, row major east then
south; reverse order on alternate sweeps. Unlike live native synchronous
dab flow, a later face may move a just-arrived stock in the same sweep.
There is no claim of rotational invariance, continuous-time accuracy,
global minimization of a constrained integer graph, chemical kinetics,
real paint viscosity, calibrated surface tension, contact angles, thin-film
height/pressure in SI units or physical rate of leveling. The optional
η term is explicitly numerical, not a field measured from oil paint.

Core permits up to 64×64 cells, 65,535 total units per cell, 64 explicit
sweeps per replay, weights up to 1,024 and threshold up to 10⁹.
Maximum work is 64 × 8,064 = 516,096 face visits plus bounded per-sweep
verification. No unbounded relaxation, persistent material mutation,
background clock, GPU dependency or file I/O.

## Research grounding and validation scope

- [Zhornitskaya & Bertozzi, *Positivity-Preserving Numerical Schemes for
  Lubrication-Type Equations* (2000), DOI 10.1137/S0036142998335698](https://www.math.ucla.edu/~bertozzi/papers/ZhornitskayaBertozzi.pdf),
  especially equations 1.4–1.5, derives mass conservation and surface
  gradient-energy dissipation for positive solutions to a thin-film
  lubrication PDE. This experiment takes those invariants seriously but
  does not implement their entropy-discretization scheme.
- [Salez et al., *Numerical solutions of thin-film equations for polymer
  flows*, DOI 10.1140/epje/i2012-12114-x (2012)](https://elieraphael.github.io/Publications/Numerical_solutions_of_thin_film.pdf),
  equations 9–10, derives curvature-dependent pressure in the small-slope
  lubrication regime and shows why curvature can matter independently of
  a neighboring pair's height difference. The experiments are on polymer
  films, not measured artist oil paint; their physical assumptions and
  material values are not assigned to this virtual grid.
- [Vantzos, Raz & Ben-Chen, *Real-time viscous thin films*, DOI
  10.1145/3272127.3275086 (2018)](https://cris.technion.ac.il/en/publications/real-time-viscous-thin-films/),
  describes a local conservative gradient-flow scheme with discrete
  energy and nonnegative heights. This implementation independently
  derives a scalar constrained integer pair update; it does not adopt
  their GPU scheme or assert that scheme's numerical accuracy.

Core source fixtures cover exact closed checkerboard and irregular T-mask
fields, equal-height neighbors with distinct curvature gradients, fixed
stock, full cells, zero/quantized transfer, malformed requests, maximum
grid/weights and brute independent small-mask energy minimization.
The native detached UI fixture drives actual control clicks, back/replay
and invalid setup refusal. These are mathematical/custody and UI acceptance
checks, not laboratory calibration or a new live brush transport mode.
