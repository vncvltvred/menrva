# Virtual evaporation-induced concentration barrier

The **Drying skin** page of Paint Film Lab is a detached nonreactive experiment
on competition between solvent diffusion and surface loss. It is complementary
to the separate Oil Curing Studio, whose volatile tracer already diffuses and
evaporates while permeability changes with its virtual oxidative network.
Here the nonvolatile stock is inert, and local mobility changes with the
solvent fraction alone. There is no cure reaction, real paint binding,
canvas edit, or calibrated actual drying time.

## Dry-reference depth and the exact virtual ledger

A column contains 2–64 cells, ordered from exposed surface to closed backing.
Each cell has integer dry-reference depth weight w in 1–8. Its fixed
nonvolatile stock is N = 256w, and volatile solvent stock S is independently
stored, 0≤S≤1024w. The solver works in the fixed dry-reference coordinate;
none of its weights, axes or model pulses are physical lengths or times,
and the film does not deform or shrink. The admitted layouts can use equal
weights or progressively finer cells near the exposed or backed side.

The solvent loading per reference unit is L=S/w; the distinct virtual
solvent mass fraction is φ=S/(S+N). These are not interchangeable. Exact
stock is retained throughout; neither is rounded before computing fluxes.
A cell's mobility index is inspired by the concentration response in
Hennessy et al. (2017):

    m = m_dry + floor((m_wet − m_dry) * S^a / (S+N)^a).

The wet ceiling and dry floor are independently user-chosen virtual indices,
0≤m_dry≤m_wet≤256, and integer exponent 0≤a≤4. At a=0 the factor is 1,
giving constant wet mobility including at zero solvent. A zero dry floor can
make a depleted cell nonconducting in this reduced model.

With Q=1024 fixed, a face from cell i toward cell i+1 has signed exchange

    q_i = trunc[2*(S_i*w_(i+1) − S_(i+1)*w_i)
                * min(m_i,m_(i+1)) /
                (Q*w_i*w_(i+1)*(w_i+w_(i+1)))].

This is a discrete gradient in **loading** per dry-reference unit over the
distance between cell centers, (w_i+w_(i+1))/2. Mobility responds to **mass
fraction**. This is an illustrative fixed-coordinate finite-volume law,
not the source paper's moving-boundary PDE or a physical diffusion
coefficient. Positive q travels toward the backing; negative q travels
toward the exposed surface. Signed division truncates toward zero to whole
stock units. The top boundary emits only old solvent via

    emitted = floor(S_0 * E / (Q*w_0)), E ∈ [0,256].

The backing admits no flux. E=0 closes only the external sink, not internal
diffusion. Every offer is computed from the prior states; newly arriving
solvent cannot be re-emitted or relayed in the same pulse. The one-way sink
cannot supply material. Nonvolatile stock never travels or evaporates.

## Stability and comparisons

At a face, the update of a cell's loading has neighbor weight at most
2m/(Q*w_i*(w_i+w_j))≤1/4. The surface sink changes the top loading with
weight at most E/(Q*w_0)≤1/4. Any cell has at most two such terms. Integer
truncation only lowers the corresponding weights. Consequently, the new
loading lies between zero and the maximum old loading; with closed surface
it also respects the minimum old loading. Total outgoing stock can never
exceed the old stock and total incoming stock cannot exceed old solvent
capacity. Both conditions are checked; no clamping manufactures or discards
material. The signed interior exchange adds/subtracts exactly at the two
endpoints, and exterior loss increases the separate emitted ledger.
Thus, for each replay:

- nonvolatile stock is unchanged;
- initial solvent = retained solvent + emitted solvent exactly;
- a fully closed surface keeps all solvent even if profiles diffuse;
- no diffusion and no surface sink preserves the entire field;
- if the seed solvent loading is uniform and the surface opens, the first
  pulse cannot pass its newly created gradient deeper into the film.

Two profiles use the same immutable admitted seed, rates, and pulse count.
The **Frozen seed mobility** control keeps each cell's own initial
mobility index; if the starting profile is nonuniform, its spatial
mobility differences are retained. The **Evolving mobility** sample
recalculates the index only after each pulse, using the current solvent
fraction. They have the same initial indices and first-pulse exchanges.
They remain identical for exponent zero, or equal wet and dry mobility.
Subsequent differences isolate changes caused by the feedback instead of
an accidentally different initial mobility.

The default starts from a uniform solvent loading on a graded depth
layout. Surface-band and alternating profiles are also available.
Load/replay explicitly admits the draft; an invalid rate pair or seed
leaves both existing profiles intact. Rewind and reset replay the
immutable admitted seed, not elapsed actual drying time. At most 256
explicit pulses, 64 cells and 63 interior faces; there is no background
simulation or canvas-sized work on idle frames. Both depth graphs
represent actual discrete bins with their true weights, rather than
interpolating a measured continuum. Color is a plot legend, not paint.

The threshold-controlled contiguous surface region reports actual model
cells whose virtual fraction is at or below the threshold, from the
surface until the first exceeding cell. It is a display marker, not an
empirical or modeled glass-transition criterion. A threshold adjustment
changes no stock. Similarly, the next-pulse mobility profile is distinct
from the actual last-pulse face indices shown by the hover readout.
Fixed virtual coordinates omit volume shrinkage, swelling, evolving
phase morphology, viscoelastic stress, temperature, cross-diffusion,
chemical reactions and a physical atmosphere or equilibrium reservoir.

## Primary research and limits

- Hennessy, Ferretti, Cabral & Matar,
  [A minimal model for solvent evaporation and absorption in thin films](https://doi.org/10.1016/j.jcis.2016.10.074),
  *Journal of Colloid and Interface Science* 488 (2017), 61–71.
  [Open author manuscript](https://ora.ox.ac.uk/objects/uuid%3A58da82fe-cbbc-43c7-b0a8-f5fcdf55f16b/files/m26b0743f582fdb41fec5faa9cab75507),
  §2 Eqs. (1)–(3) and §3.1.3. Their nonlinear diffusion equation uses a
  solvent-fraction-dependent coefficient with wet/dry limits and a power
  exponent. A depletion gradient near the free surface may reduce
  solvent replenishment and form a solute-rich skin; the paper tests
  its moving-boundary model against controlled dynamic-vapor-sorption
  data. Our integer response borrows only the functional shape, not those
  fitted coefficients, physical thickness, boundary conditions, or
  experimental calibration. We retain a fixed, not moving, reference
  coordinate and deliberately derive the flux from loading in that
  coordinate.
- Börnhorst, Frankenhauser, Scharfer & Schabel,
  [Drying kinetic measurements of polymer nanolayers – Experimental
  results with a model-based validation and interpretation of solvent
  diffusion](https://doi.org/10.1016/j.polymer.2020.122595),
  *Polymer* 200 (2020), 122595. The publisher abstract describes
  quartz-crystal microbalance drying measurements and determination of
  composition-dependent solvent diffusion in defined polymer/solvent
  samples, including the strong concentration dependency relevant to a
  drying barrier. This is the experimental motivation for independent
  sink and local mobility parameters. The actual experiment's coefficients
  are not used; complete full text was not verified.
- Mattea, Ghoshal, Pabjańczyk & Stapf,
  [Poly(vinyl alcohol) film formation process using single-sided low-field
  NMR relaxometry: effect of initial concentration](https://doi.org/10.1016/j.micromeso.2013.03.036),
  *Microporous and Mesoporous Materials* (2013). The accessible paper
  description reports depth-resolved molecular relaxation heterogeneity
  in a drying PVOH system, with greater ordering near the exposed
  surface. This motivates showing a depth profile instead of a single
  average; its observed transition concentration is sample-specific and
  is not a threshold in this experiment.

These are coating/polymer studies, not measurements of a named artist
oil, brushstroke, solvent, pigment, drying schedule or conservation
treatment. The only results here are bounded numerical comparisons in
declared virtual units; no real mixture, preparation, environmental
setup or handling instruction follows from them.
