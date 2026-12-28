# Ground uptake · finite capillary supply

Scientific Atelier → Film Lab → **Ground uptake** compares two independent,
unit-area hypothetical porous columns. Both receive the same starting
eligible mobile vehicle and immobile surface stock, but each can have a
different depth, pore fraction, capillary suction, permeability, viscosity,
and already occupied pore volume. Draft edits never reinterpret a loaded
experiment; **Load both virtual grounds** explicitly admits both or neither.
**Advance** changes virtual ticks only, and **Reset loaded trials** returns
to the exact loaded starting point.

The illustrative Open, Resistive size, Closed size, Low suction and Prefilled
choices are numerical counterexamples, not measured materials or advice on
priming formulations. This distinguishes a resistive but still permeable
ground from one with no model drive, and a thin finite-capacity ground from
a deep ground with slow uptake. Altering the loading to a scant mobile supply
makes supply exhaustion observable independently of pore filling.

## Mathematical owner and source

Assume one horizontal/shallow homogeneous connected porous column, unit
area, wet pore space completely filled behind one sharp front at depth
(x), constant porosity (phi), permeability (k), capillary pressure
difference (P), fluid viscosity (mu), negligible driving effects from
gravity/inertia, and a saturated entrance while eligible supply remains.
A reduced Darcy law gives the inward volume flux
(dm/dt=kP/(mu x)); the filled pore volume is (m=phi x).
Consequently the loaded initially filled volume (m_0) evolves as

```text
m(t)^2 = m0^2 + 2 phi k P t / mu.
```

This is the square-root imbibition family of [Washburn, The Dynamics of
Capillary Flow (1921)](https://doi.org/10.1103/PhysRev.17.273).
[Gate and Windle, Absorption of Oils into Porous Coatings (1973), pp.
438–451](https://doi.org/10.15376/frc.1973.2.438) used applied oil films,
porous mineral coatings, and time-dependent absorption/gloss experiments
to investigate oil/coating relationships. Their paper motivates the
separate pore and liquid terms, not selection of real coefficients here.
Distinct artist-ground implications are documented in the actual technical
study [Technical examination of Liu Kang’s Paris and Shanghai painting
supports (1929–1937)](https://doi.org/10.1186/s40494-021-00492-6).
The [reconstructed sixteenth-century underdrawing isolation-layer
experiments](https://doi.org/10.1186/s40494-022-00649-x) also demonstrate
why a ground interface cannot simply be treated as an impermeable plane.
None supplies a calibration of these virtual trials.

The core uses exact whole-volume quanta (1024 per unit). Depth and each
coefficient are also scaled by 1024. It searches the largest integer
filled-volume value (M) obeying

```text
M^2 mu_q <= M0^2 mu_q + 2 phi_q k_q P_q t
M <= min(floor(depth_q * phi_q / 1024), M0 + starting_surface_mobile).
```

All terms are nonnegative and bounded; the largest valid RHS is below
2^44 and is evaluated exactly in `u64`. The monotone integer search
takes at most 13 iterations per trial. Unlike repeatedly flooring a small
per-step flux, this absolute-age analytical integration preserves partition
independence and retains subquantum progress implicitly. It does not reset
the penetration front or surface supply at each requested tick. A zero
permeability or suction admits no additional uptake. The finite cap stops
at whole pore room or available mobile vehicle, whichever is attained
first; an exact fraction of geometric depth may remain below 100% when
nominal pore volume has a discarded subquantum.

The initial pore liquid, new surface-origin liquid retained by the ground,
remaining mobile surface stock, and original fixed surface stock remain
separate. The same liquid-volume inventory is conserved exactly in each
trial; the fixed surface remainder is bit-for-bit unchanged. The virtual
front depth is computed from the actual retained pore amount, not a rounded
per-time visual estimate. The side-by-side receipts use the same paint
loading, whereas the initial pore liquid amounts may
differ by explicit choice. The chart is a bounded closed-form reference
path of the loaded parameters and does not advance time.

**Copy loaded trials data (TSV)** records only the current admitted tick,
shared starting surface stocks, both loaded Q10 grounds, both actual stocks
and exact flags. The nominal capacity and geometric front ratios retain
their independent integer numerators and denominators (the front depth
in Q10 is M×1024/phi_q, and front fraction of geometric depth is
M×1024/(phi_q×depth_q)); the whole-quantum capacity is reported separately.
The copied receipt does not adopt edited/refused draft coefficients or
the illustrative future chart horizon. For example, depths 127 and 128
with porosity 16 have whole-quantum capacities 1 and 2, respectively.
With prefill 1 and identical permeability 1, suction 96, viscosity 1024,
both initially have front depth 64 Q10, but only the 128-depth ground
accepts one additional quantum at the first tick (the drive inequality
holds at equality). The 127-depth ground is already at whole-quantum
capacity although its geometric front fraction is only 64/127. All
coefficients remain illustrative rather than measurements.

The model deliberately does not account for actual polymerization,
evaporation, rheological thickening, pigment or binder chemistry,
partial-saturation fronts, surface sealing evolution, lateral wicking,
real-layer permeability gradients, swelling, diffusion, external pressure,
gravity-limited equilibrium, runoff, support drainage, or optical outcomes.
It does not assume that removed actual paint pigment is replaced or that a
quantity of liquid lost from the surface implies a measured degree of
underbinding, drying or sinking-in. Neither a real substrate nor a brush,
document, profile, retained stock, undo history or ordinary painting clock
is altered. No hidden timer, asset, background job, or calibration table is
installed.
