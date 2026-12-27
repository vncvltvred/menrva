# Wet Material: relief-skimming contact

The optional **Relief-skimming contact (virtual)** control in the native
Wet Material transport/contact panel makes light settled continuous bristles
prefer previously higher material. It is a scumbling-inspired contact
gate, not a new paint layer, pigment model, opacity curve, or pressure
measurement. This is distinct from the existing static **native paper
tooth / pressure-sensitive paper reach**, compliant ribbon shape, local
height leveling, face-flow yield gate and pressure squeeze.

## Primary research and limits

Baxter, Wendt and Lin, *IMPaSTo: A Realistic, Interactive Model for Paint*,
NPAR 2004, [DOI 10.1145/987657.987665](https://doi.org/10.1145/987657.987665),
[author-hosted full paper](https://gamma-web.iacs.umd.edu/IMPASTO/publications/Baxter-IMPaSTo_Web-NPAR04.pdf),
§4 and especially §4.2, Figure 5. Their viscous paint model uses surface
penetration/contact to determine paint transfer rather than treating
all accumulated material as equally accessible to a brush. This makes
light application on an already thick paint surface possible.
Curtis et al., *Computer-Generated Watercolor*, SIGGRAPH 1997,
[DOI 10.1145/258734.258896](https://doi.org/10.1145/258734.258896),
[author-hosted paper](https://grail.cs.washington.edu/wp-content/uploads/2015/08/curtis-1997-cgw.pdf),
§4.7, uses surface-height eligibility to represent drybrush contact.
Chen et al., *Wetbrush: GPU-based 3D Painting Simulation at the Bristle
Level*, SIGGRAPH Asia 2015,
[DOI 10.1145/2816795.2818066](https://doi.org/10.1145/2816795.2818066),
[author-hosted paper](https://wanghmin.github.io/publication/chen-2015-wgb/Chen-2015-WGB.pdf),
simulates actual bristle/paint interaction with particle and grid liquid
representations in its own system.

Menrva adopts the separation between contacted and uncontacted regions
and between the actual material surface and an ordinary alpha mask. It
does **not** implement those systems' mesh penetration, particles, 3D
fluid dynamics, oil-specific measured parameters or scientific
calibration. The gate below is an original bounded virtual surrogate.

## Native ownership and arithmetic

- Explicit session setting, strength 0–1024, default **0**. A positive
  value requires the existing actual continuous bristle footprint. The
  old cached mode and ordinary RGB/brush/plugin behavior remain unchanged.
  Disabling continuous contact sets the draft relief control to zero;
  reenabling does not silently restore it. Nothing is inferred from a
  selected RGB brush or automatically written into a project.
- Direct plain Wet Material, bound spectral, and chronological bound
  paths use the exact original admitted captured raw material owner.
  The compact pre-stroke height is the sum of all four pigment and
  binder stocks, mobile **and** fixed, per cell. Both native paths use
  this same immutable height reference for every settled dab within the
  stroke. Earlier committed strokes affect later strokes; the just-deposited
  relief of this stroke does not change its own contact gate. This
  explicitly preserves the existing chronology path's pre-rasterization
  and does not claim an evolving per-dab collision solver.
- At each actual settled dab, obtain its existing quantized touch after
  the original continuous geometry, alpha, opacity and optional static
  paper gate. Only positive-touch, writable cells participate in finding
  the maximum and minimum old height. An unowned, outside, or already
  paper-inhibited tall cell cannot support the brush.
- Let Q=1024, strength s, independently admitted normalized settled
  pressure rounded to Q10 p, and old local span R=max(2048, peak-min).
  Reach = floor(R*(Q-floor(s*(Q-p)/Q))/Q). The minimum 2048 virtual
  height span prevents arbitrarily tiny unevenness becoming a full
  contact contrast. For old height H, drop=max(peak-H,0). If drop is no
  greater than reach, gate=Q. Between reach and reach+floor(R/16)
  interpolate the gate down to zero (rounded integer result, feather
  at least one quantum); greater drop gives zero. Stronger skim or
  lower settled load reduces reach monotonically. Flat relief, full
  admitted load, or neutral strength gives the prior raster exactly.
  The unit range and feather are artistic, not physical heights or
  force constants.
- Apply the one support gate via existing touch modulation, with the
  independently carried pressure sidecar, if that existing flow mode
  is enabled. No double opacity, material allocation, new age, selection
  boundary, pressure measurement or chemical change. A zero-load
  continuous lift has zero contact; an inconsistent analytic adapter
  with positive touch at zero load is refused. A completely inhibited
  dab still performs no pulse. Any other separately enabled leveling
  or transfer can operate as before inside the admitted writable ROI;
  skimming is not a mask that impermeably holds all paint in valleys.
- Actual finite brush exchange, responsive donor limits, original
  receiver headroom, age/cohort inventory, exact projected raw planes,
  renderer, transaction owner and undo machinery are unchanged. The
  new gate cannot mint pigment or binder, move fixed stock, or bypass
  the prior native restrictions.
- Neutral mode does no new height allocation or gate scan. Enabled
  mode retains one compact u16 height plane (at most 256×256 cells,
  131,072 bytes) per existing bounded stroke. The plain path uses its
  already decoded film; chronological path streams the canonical raw
  decoder once and retains only heights. Each settled dab has at most
  two additional O(admitted ROI) scans and no new per-dab or per-cell
  heap allocation. Work remains inside existing finite dab/contact
  budgets. No unmeasured speed claims.

## Qualification

Exact gate tests cover increasing load/decreasing reach strength, full
and neutral endpoints, floor and feather. Native path fixtures use old
mobile/fixed ridge, exact finite deposit at high/low load in both
ordinary and aged kernels, equal raw/visible receipts, masked and
paper-inhibited ridge exclusion, cached/missing/zero-load refusal,
frozen pre-stroke two-dab identity on an initially flat layer, and
real articulated bristle geometry with known old relief. An actual
CanvasSession fixture installs an exact synthetic prior material region
through the existing native GPU transaction, then drives real settled
pen taps, including positive low-load ridge-vs-valley transfer,
full-load identity, prediction exclusion, stock conservation and
undo/redo. The actual desktop draft tests exercise opt-in retention
and continuous-contact disable/re-enable. Native qualification is
required; these are software tests, not a measurement of real paint.
