# Watercolor paper transport study (detached)

Paint Film Lab's Watercolor Paper Transport page compares finite water
admission into virtual paper pores and conservative lateral redistribution.
The grid contains no artwork, real pigment, live Oil Relief material, or
scientific measurement. This is distinct from Ground Uptake's independent
constant-property one-dimensional depth trials, Evaporative Rim's solvent
loss/replenishment and pigment capture, and Drying Skin's depth-dependent
solvent/mobility feedback. It does not replace those experiments.

## Primary evidence and scope

- Curtis, Anderson, Seims, Fleischer and Salesin, *Computer-Generated
  Watercolor*, SIGGRAPH 1997, pp. 421–430,
  [DOI 10.1145/258734.258896](https://doi.org/10.1145/258734.258896),
  [author-hosted paper](https://grail.cs.washington.edu/wp-content/uploads/2015/08/curtis-1997-cgw.pdf),
  §4.6 and Figure 3. Their computer-watercolor model distinguishes surface
  flow, pigment deposition, and capillary-layer water; its capillary
  mechanism redistributes pore water on a four-neighbor lattice with local
  capacity and enables expansion of a wet region. Menrva adopts the
  conceptual separation, not their full simulation or pseudocode.
- Bloch, Bloch, Olejnik and Brissaud, *Anisotropy and Fiber Orientation:
  A Key Player in the Lateral Imbibition of Cellulose Paper*, Fibers
  12(7), 56 (2024), [DOI 10.3390/fib12070056](https://doi.org/10.3390/fib12070056),
  §§2, 4–5. They found direction-dependent liquid spread associated with
  fibre orientation, using ethanol in the studied papers. This motivates
  independently directional conductance, not a calibrated conversion from
  their paper anisotropy to aqueous pigment transport.
- Chang et al., *Dynamics of liquid imbibition through paper with
  intra-fibre pores*, JFM 845 (2018), 36–50,
  [DOI 10.1017/jfm.2018.235](https://doi.org/10.1017/jfm.2018.235);
  Chang and Kim, *Dynamics of water imbibition through paper with swelling*,
  JFM 892 (2020), A39,
  [DOI 10.1017/jfm.2020.219](https://doi.org/10.1017/jfm.2020.219).
  Publisher abstracts identify effects of intrafibre voids and water-induced
  swelling beyond a simple Washburn model. Neither is represented in this
  fixed-capacity virtual lattice.
- Baron, Su and Vaidya, *Splash Dynamics of Paint on Dry, Wet, and Cooled
  Surfaces*, Fluids 1(2), 12 (2016),
  [DOI 10.3390/fluids1020012](https://doi.org/10.3390/fluids1020012),
  §§3 and 6, report actual watercolor splash patterns affected by media
  properties and initial wetting; their study explicitly did not resolve the
  initial absorption process. Menrva's detached study predicts neither
  those splash curves nor their deposited pigment patterns.

A passive label identifies a subset of the finite source liquid; it is not
added matter or entrained real pigment. Initial prewet pore water is
unlabelled. Grid resolution, rates, capacity, threshold, pulses and
quantization are all arbitrary virtual units, not measurements of actual
paper, pigment, water viscosity, diffusivity, contact angle, capillary
pressure, elapsed time or chemistry. Anisotropic rates are an original
controlled educational model. No physical process recipe, treatment or
conservation recommendation is given.

## Conservation and numerical model

Each cell contains pore capacity C (0–1024), pore water W (0–C), surface pool
U (0–4096), and separately labelled fractions T_W ≤ W, T_U ≤ U. A capacity
of zero is an impermeable pore mask. All quantities are integer volume
quanta; Q = 1024.

From the old state first reserve local surface admission

    a = min(U, absorption-cap, C-W).

For a cardinal face with positive old normalized difference
W_A/C_A - W_B/C_B between nonblocked cells, the outward offer is

    raw = floor(k/Q * min(C_A,C_B) * (W_A/C_A - W_B/C_B))
    q   = min(raw, floor(k/Q * (C_B-W_B-a_B))).

The implementation uses the exact integer cross-product instead of
floating-point normalized occupancy. If equal, no flow. The opposite sign
reverses the donor; each face is considered once. Outside the grid there is
no offer. Horizontal plus vertical rate is at most 256, so each cell's sum
of incident rates is at most Q/2. Since raw is no greater than the donor's
old water times k/Q, and q is no greater than the receiver's unreserved
old room times k/Q, outgoing water and incoming room cannot overdraw.
Without surface admission, each pulse's pore occupancy remains between
the old connected-neighbor occupancy extrema (a subconvex combination
even after truncation). No within-pulse relay or evaporative loss occurs.

For each donor, assign its labelled water across the admitted outfaces in
a fixed north/east/south/west order. At cumulative outgoing volume V,
cumulative label = floor(T_W*V/W); the current parcel receives the difference
from the preceding prefix. This keeps both traced and untraced portions
within their old inventories, unlike independent per-face rounding. Any
one-quantum tie asymmetry in the label is deterministic. Pure fully labelled
water follows the water exactly. Equal occupancy does not cause independent
label diffusion. No pigment dispersion, adsorption or chemistry is modeled.

## Native comparison

- Load uniform capacity, alternating capacity stripes, deterministic
  capacity mottling, or a deliberately impermeable barrier with two gaps.
  Adjust capacity, variation, old prewet fraction, finite central surface
  source, absorption cap, mean virtual face conductance, directional bias
  and axis. Two copies of the exact same seed evolve independently.
- For mean rate b ≤128 and bias fraction d ≤1024, offset=floor(b*d/Q).
  Directional pair (b+offset,b-offset) or its swap is compared with
  isotropic (b,b). The total rate is identical, not faster by design.
  Absorption can nevertheless differ as local headroom histories diverge,
  so both actual admitted and remaining stocks are shown. The loaded
  shared per-cell/per-pulse absorption cap is labelled separately beside
  the actual face rates, never inferred from cumulative absorption or
  the mutable draft.
- Real native diagrams show pore occupancy relative to capacity, labelled
  pore stock per cell, pore capacity, or a display-only wetness mask.
  The mask uses nonzero pore stock and occupancy ≥ the selected threshold;
  threshold zero means any nonzero pore water. It never gates transport.
  All corresponding maps share scale; displayed RGB codes are identifiers,
  not simulated watercolor optical appearance. Cumulative absorption and
  face transfer receipts are sums of admitted volumes, not distinct
  unique water parcels.
- Labelled-pore mean-square displacement about the central starting source
  is sum(labelled * distance²) / labelled_pore. The engine keeps exact
  doubled-coordinate square moments (handles half-cell centers); zero
  labelled pore water means undefined. Displayed wet extent can include
  prewet background; it is threshold-dependent, not a sharp physical front.
- **Copy loaded paper chart data (TSV)** exports the exact admitted
  active setup, pulse count, shared absorption cap, actual directional/control
  face rates, each seed/current/control cell's integer water and label
  stocks, inventories, cumulative actual transfers, exact displacement
  moments and numerical displacement. The separate display-only map and
  wetness threshold identify how the chart's wet-cell metrics were
  obtained. This is chart data, not a full pulse-history archive or
  measured accuracy.
- Explicit load/replay, forward, rewind and loaded reset. Draft changes
  cannot mutate either loaded trial. Map/threshold edits do not advance.
  No hidden animation clock, save, artwork access, automatic renewal or
  mutation of existing oil features. Outer virtual-example reset resets
  this study but preserves entered dimensional/tonal data in other pages.
- Primitive grids up to 31×31 and batches up to 32 pulses, one bounded
  scratch allocation set reused per batch; study timeline max 256 pulses.
  The study uses original fixed integer-admission rules, not numerical
  integration of Richards, Darcy, Washburn, or Navier–Stokes equations.
  Grid quantization can stop very small offers, and no resolution/time
  invariance or real-paper calibration is claimed.

Native source fixtures cover old-state no-relay and surface reservation,
closed barriers, normalized unequal capacities, quantization, zero-rate and
zero-bias controls, exact water and label conservation, finite bounds,
occupancy extrema, actual directional vs isotropic and 90-degree axis
transpose on the fully labelled uniform seed, replay equivalence and failed
load ownership. Real egui controls exercise advance, rewind, diagram change,
draft/loaded separation, barrier load and outer-reset isolation. These
software checks require native qualification and do not establish physical
watercolor behavior.
