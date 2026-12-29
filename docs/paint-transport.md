# Live paint contact, transport and material custody

Live Wet Material is a bounded inventory calculation tied to a real native painting owner. The response to a bristle footprint depends on mobile stock, contact, depth and admitted transfer; aesthetic parameters do not claim measured physical laws. Follow the contact controls first, then the shared donor/receiver arithmetic and the settled-stroke transaction. Finally, distinguish operations that preserve the owner from explicit raster edits and history transitions. The detached Film Lab worksheets never modify native stock.

Read the contact controls as separate dimensions of the same stroke: geometry determines the footprint, stored material determines local eligibility, and flow spends a bounded donor inventory. The final sections explain what happens when editing consumes a material owner and how undo preserves the exact prior state.

## In this chapter

- [Wet Material: mobile-film depth response](#oil-mobile-film-depth-response)
- [Wet Material: local pigment crowding](#oil-pigment-crowding)
- [Wet Material: relief-skimming contact](#oil-relief-skimming-contact)
- [Wet Material: chronological volatile-gradient flow](#oil-volatile-gradient-flow)
- [Cardinal-face donor inventory](#oil-cardinal-donor-quota)
- [Chronological native flow scratch](#oil-cohort-flow-scratch)
- [Settled Wet Material stamp output](#wet-material-settled-stamps)
- [Native material custody during layer edits](#native-material-editing)

<a name="oil-mobile-film-depth-response"></a>

## Wet Material: mobile-film depth response

Enable **Mobile-film depth response (virtual)** to scale height leveling and outward pressure squeeze according to the original donor cell’s stored mobile quantity. A thin glaze-like deposit may remain more stationary; above the chosen reference the former response is unchanged. Brush drag, crowding, ordinary contact, pickup, fresh deposition and explicit curing remain independent.

<a name="oil-mobile-film-depth-response--physical-motivation-not-a-calibrated-solver"></a>

### Physical motivation, not a calibrated solver

McGraw, Salez, Bäumchen, Raphaël and Dalnoki-Veress, *Self-Similarity
and Energy Dissipation in Stepped Polymer Films*, Physical Review
Letters 109 (2012), 128303,
[DOI 10.1103/PhysRevLett.109.128303](https://doi.org/10.1103/PhysRevLett.109.128303),
[author-hosted full paper](https://elieraphael.github.io/Publications/Self_Similarity_and_Energy.pdf),
Eq. 1 and Figs. 2–3, derive and experimentally investigate capillary
leveling in viscous polymer films. Under their lubrication assumptions
(no slip, stress-free free surface, small slope), the thickness-cubed
mobility multiplies the pressure-gradient-driven flux. The experiments
do not measure artists' oils or bristle squeeze.

Wang et al., *Leveling kinetics of coatings with solvent evaporation
and non-Newtonian rheology*, Progress in Organic Coatings 132 (2019),
169–177, [DOI 10.1016/j.porgcoat.2019.03.033](https://doi.org/10.1016/j.porgcoat.2019.03.033),
[author manuscript](https://backend.orbit.dtu.dk/ws/portalfiles/portal/196154024/Manuscript_revised_without_tracking_changes_with_SK_comments_.pdf),
§§3.1, 3.5, examine actual coating thickness, viscosity and waviness.
Their tested coatings showed a thickness relationship for final leveling,
but no clear observed leveling-rate trend across the initial thicknesses
in §3.1; transient viscosity was especially important. Their fitted
parameters are coating-specific, not artist oil data.

The existing native height-difference and pressure-drop offers are
bounded artistic mechanisms, not actual Laplace pressure gradients or
the thin-film equation. The new quadratic attenuation is inspired by
film thickness affecting pressure-driven mobility (the existing responsive
volume cap already depends on mobile stock), not a claim to implement
cubic lubrication flux, hydrostatic pressure, Newtonian rheology,
physical thickness, solvent, surface tension, or an SI measurement.

<a name="oil-mobile-film-depth-response--exact-native-model"></a>

### Exact native model

- Session control s in 0–1024, default **0**. It cannot initiate a new
  flow; only separately enabled leveling or pressure squeeze respond.
  With both disabled the control has no effect on direction drag, brush
  pickup/deposit, setting, contact, raw format or history.
- Let H=4096 virtual stock quanta per cell, an artistic reference rather
  than physical thickness. Let h=min(original donor total *mobile*
  stock, H), and Q=1024. The exact relative response is
  floor(((Q-s)*H²+s*h²)/H²). At max strength, h=1024 gives 64,
  h=2048 gives 256, h≥4096 gives Q. At low mobile stock, integer
  rounding may stop these mechanisms; lowering strength restores their
  original reach. This is not a calibrated dry point or irreversible
  setting. Fixed material does not count as mobile depth.
- In chronological mode sum the actual original mobile amount in all
  local admitted fragments, not their age-eligible amount. Original
  independently admitted per-cohort workability, global viscosity and
  mobility, and opt-in composition/crowding response still determine
  the existing responsive mobile-stock budget.
- Attenuate the existing bounded height-leveling offer once after its
  original integer conversion. Pressure squeeze receives the existing
  responsive cap times this gate, before its original pressure-drop
  offer. Directional drag retains its original cap and amount. Yield
  threshold sees the original admitted drive, including pressure drop:
  depth changes transport mobility, not the actual pressure sidecar or
  measured force. Original combined donor cap is not reduced, so drag
  is not inadvertently gated a second time. All accepted offers still
  share its original responsive cap and the original receiver room.
- Each synchronous pulse uses its original donor material and does not
  relay new arrivals within the same flow phase. Subsequent real dabs
  can respond to changed mobile depth. Existing brush exchange, pigment
  and binder identities, fixed custody, per-cohort chronological
  quantities, and exact native raw/optical projection remain unchanged.
  No new persisted data, mass, time step, per-cell array or allocation.
- Chronological flow computes the gate with the same bounded scan of at
  most four old mobile fragments used by composition response (no scan
  at neutral). Existing work admission explicitly charges the additional
  optional arithmetic and no optional cost when it is disabled.
  No performance benchmark or actual flow-rate prediction.

<a name="oil-mobile-film-depth-response--regression-gates"></a>

### Regression gates

Controlled actual finite-film pulses isolate donors with identical total
height and different mobile/fixed depth. At mobile 1024 with total height
8192, maximal depth resistance gives 128 leveling units, 16 pressure
squeeze units, and unchanged 512 directional units for the specified
equal rates. At mobile 4096 these mechanisms reproduce the original
leveling, squeeze, and drag exactly. Combined flow retains the common
original budget. A separate exact composition-plus-depth fixture gives
146 mixed-direction units from 128 unchanged depth-independent drag,
16 leveling, and 2 pressure squeeze after the original crowding cap. Tests cover local fixed-only difference, neutral setting,
global zero mobility/fully resistant viscosity, original yield and
writable mask, invalid/refused inputs, no relay, independent
pickup/deposit/setting, and exact stock.

Chronological native source fixtures use fresh thin/thick and actual
age-advanced mixed cohorts, calculate independent mobile depth and
workability, preserve age/clock/binder/pigment/fixed custody and exact raw
save/reopen. Actual native CanvasSession fixture seeds identical total
checkerboard relief with differing mobile/fixed amount via the native GPU
transaction; actual single settled continuous taps separately exercise
leveling and pressure squeeze, maintain exact stocks, change the
thin-film response, retain exact thick identity, and verify raw/visible
history and ordinary brush independence. Desktop draft retains the new
setting across catalogue and contact-mode changes. These fixtures
require native qualification; they do not measure real paint.

<a name="oil-pigment-crowding"></a>

## Wet Material: local pigment crowding

The optional **Pigment crowding (virtual)** setting changes how native transport and brush pickup respond to retained local wet stock. Current charge, colour and overall viscosity remain separate controls. Both ordinary and spectrally bound Wet Material, including chronological cohorts, admit this option without new saved document data or a new bristle mode.

<a name="oil-pigment-crowding--research-basis-and-model-boundary"></a>

### Research basis and model boundary

Krieger and Dougherty, *A Mechanism for Non-Newtonian Flow in Suspensions
of Rigid Spheres*, Transactions of the Society of Rheology 3 (1959),
137–152, [DOI 10.1122/1.548848](https://doi.org/10.1122/1.548848),
especially pp. 137–139, identify concentration and neighboring-particle
interaction as material factors in suspension flow. Their model and
experimental samples are not a measurement of artist oil paint.

Ranquet et al., *A holistic view on the role of egg yolk in Old Masters’
oil paints*, Nature Communications 14 (2023), article 1534,
[DOI 10.1038/s41467-023-36859-5](https://doi.org/10.1038/s41467-023-36859-5),
investigate actual paint rheology. Their experiments distinguish high-shear
viscosity, yield stress and particle interactions; supplementary Figures
8–9 compare viscosity as solids content changes. Particle conditioning
and interactions can change the response even at the same solids content.
Caroti et al., *On the preparation of model ultramarine blue oil paint
layers: factors affecting the wet paint flow and curing*, Journal of
Cultural Heritage 76 (2025), 239–250,
[DOI 10.1016/j.culher.2025.10.008](https://doi.org/10.1016/j.culher.2025.10.008)
(abstract and publisher's available section excerpts), investigate
differences in pigment, oil, composition and storage, including distinct
behavior for natural and synthetic ultramarines.

The artist-facing virtual rule is motivated only by the distinction
between concentration-dependent response and a single global viscosity.
It neither implements the Krieger–Dougherty constitutive model nor
predicts measured pigment volume concentration, intrinsic viscosity,
maximum packing fraction, shear rate, thixotropy, pigment particle
properties or brush adhesion. The particular concentration-to-mobility
curve and its application to pickup are deliberately adjustable artistic
surrogates. They are not measurements or physical paint formulation or
handling recommendations.

<a name="oil-pigment-crowding--exact-native-policy"></a>

### Exact native policy

- One explicit session control s in 0–1024, default **0**. It is not an
  inferred characteristic of pigment spectral data or RGB; applying a
  catalogue study retains the user's chosen control. It is independent
  of continuous versus cached contact and of paper, relief, pressure,
  yield and cure settings. No storage or format migration.
- From the current admitted local donor cell, let v be total *mobile*
  virtual stock over four pigment slots and binder, and b its actual
  mobile binder. Do not count fixed pigment or binder, brush charge,
  color pixels, or chemically eligible volume instead of local stock.
  In chronological mode use the sum of the actual current mobile parts,
  with original age-specific eligible stock retained separately.
- Q=1024; relative virtual response gate
  floor(((Q-s)*v²+s*b²)/v²) for v>0. Zero strength, empty donor and
  binder-only donor give Q; max strength with no mobile binder gives
  zero. At max strength and binder shares 1/4, 1/2, 3/4 the exact gates
  are 64, 256, 576. The bounded quadratic is original, monotone in
  binder share and decreasing in strength, with integer rounding.
  A binderless local mobile fragment may temporarily stay immobile at
  max setting without deleting or fixing it; lowering the control
  allows the original material response to resume.
- Apply that donor response once to the existing global responsive
  stock cap and to the existing height-driven leveling offer using
  identical gate. Drag and pressure squeeze derive from the attenuated
  cap. Existing yield gate, donor face allocation, receiver original
  capacity, masks, and fixed stock prohibition remain unchanged.
  The synchronous phase uses original pre-flux donors, so arrivals
  cannot relay during that phase.
- After flux, recompute from each actual post-flux cell for pickup;
  original age-eligible mobile offer remains bounded by chemical state.
  Existing original brush space and exact material sampling apply.
  Do not modify the future fraction of any constituent, deposit
  weights, existing brush supply, fresh deposit budget, setting,
  optical projection, or apparent contact/opacity.
- This gate allocates no extra field, material, per-face storage,
  persistent metadata or clock. An enabled age phase scans at most
  four current mobile fragments, with a single bounded integer ratio
  per participating donor; the stage explicitly charges the additional
  work against its existing cap. Zero uses prior arithmetic and
  original work admission. No remote source/destination or new
  eligibility semantics.

<a name="oil-pigment-crowding--qualification"></a>

### Qualification

Controlled two-cell native film fixtures cover exact drag, leveling,
squeeze and pickup at 25 and 75 percent model binder share; independent
global no-motion, neutral strength, pure pigment and pure binder,
original masked ownership, refusal, original receiver/brush capacity,
no same-phase relay, later-dab motion, fixed stock identity, and
fresh-deposition equality. Chronological fixtures include distinct
fresh cohort identities plus a genuinely aged and freshly deposited
mixture, exact local ratio times independently admitted age workability,
cohort/stock/clock receipts, fixed custody, raw projection and
save/reopen identity, and unchanged actual source bytes.

The native CanvasSession fixture uses real GPU transaction ownership
to seed a small synthetic old two-composition checkerboard, then actual
settled cached-tip pickup-only strokes. It verifies distinct local
retention at otherwise equal controls, no additional paint, raw/visible
difference, ordinary brush/color identity, invalid-draft refusal,
prediction exclusion, and byte-exact undo/redo/replay. Desktop draft
checks confirm catalogue and bristle-mode independence. These tests
require native qualification; no fixture measures real materials.

<a name="oil-relief-skimming-contact"></a>

## Wet Material: relief-skimming contact

Enable **Relief-skimming contact (virtual)** in Wet Material transport/contact to make lightly loaded, settled continuous bristles favor raised material. This scumbling-inspired gate does not create a layer, pigment model, opacity curve or force measurement. Native paper tooth/pressure-sensitive reach, compliant ribbon geometry, local leveling, yield resistance and pressure squeeze remain separate.

<a name="oil-relief-skimming-contact--primary-research-and-limits"></a>

### Primary research and limits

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

<a name="oil-relief-skimming-contact--native-ownership-and-arithmetic"></a>

### Native ownership and arithmetic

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

<a name="oil-relief-skimming-contact--qualification"></a>

### Qualification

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

<a name="oil-volatile-gradient-flow"></a>

## Wet Material: chronological volatile-gradient flow

This optional contact-driven native control redistributes retained age-tracked mobile paint directionally using a reduced-order model. It does not advance drying or chemical time. Film Lab Marangoni uses independent detached area, volume, tracer and diffusion fields; those values never become native artwork stocks.

<a name="oil-volatile-gradient-flow--physical-motivation-and-limits"></a>

### Physical motivation and limits

Cavadini, Erz, Sachsenheimer, Kowalczyk, Willenbacher, Scharfer and Schabel,
*Investigation of the flow field in thin polymer films due to inhomogeneous
drying*, Journal of Coatings Technology and Research 12 (2015), 921–926,
[DOI 10.1007/s11998-015-9725-9](https://doi.org/10.1007/s11998-015-9725-9),
[university-hosted full paper](https://www.mvm.kit.edu/download/ame/AME_Veroeffentlichung_J_Coat_Technol_Res_Kowalczyk_Sachsenheimer_2015.pdf),
Fig. 1, results and discussion, and Figs. 9–12: they measure liquid surface
and subsurface motion under locally different drying conditions and observe
bulk material transport and a remaining surface-height feature. Viscous
resistance suppresses this motion during solidification. Their experiment
is a specific polymer coating, not artists' oils or a brush stroke.

Miyamoto, Kaneda and Fukai, *Specific Behaviors of Polymer Solution Droplets
on Surfaces due to Solutal Marangoni Effect*, J. Chemical Engineering of
Japan 43 (2010), 618–622, [DOI 10.1252/jcej.43.618](https://doi.org/10.1252/jcej.43.618),
[publisher abstract](https://www.jstage.jst.go.jp/article/jcej/43/7/43_43.618/_article/-char/en),
report opposite flow direction under different material systems. This source
is used only for the stated qualitative result, not inferred coefficients.

The present model already has an explicitly virtual volatile-like
concentration at each retained cohort's exposed depth cell and independently
scales that cohort's offered mobile stock by its surface workability.
A distinct **lateral comparison** of actual neighboring cohort-derived
values can influence direction even on level paint and a stationary brush
dab. It is not another scalar workability multiplier, a measured surface
tension coefficient, a chemical mixing formula or a full Marangoni,
lubrication or viscoelastic fluid solver. The model cannot resolve which
cohort physically sits on top or an actual shared interface. It uses the
mobile binder-weighted proxy described below, not measured stratification,
temperature or real solvent concentration. The direction is explicitly
selected because it cannot be inferred without actual surface-tension
measurements for the formulation.

<a name="oil-volatile-gradient-flow--native-ownership-and-arithmetic"></a>

### Native ownership and arithmetic

- Signed session control S in [-1024,1024]. Default zero is the exact earlier
  behavior. Positive chooses movement toward higher retained tracer; negative
  chooses lower. Both exist only for chronological spectral material.
  Core refuses the nonzero control on legacy/palette-only material or an
  ordinary untracked Film step, rather than inventing its chemical history.
- For each known cohort take its current canonical exposed-depth-cell
  volatile value v, within the model's original dimensionless bounds.
  Quantize to q=floor(65535 v). A writable cell with original mobile binder
  amounts b_i has T=floor(sum(b_i q_i)/sum(b_i)). A cell with no mobile binder
  has no comparison, not zero. Fixed material and the not-yet-deposited fresh
  brush charge do not contribute. Cohorts retain their own chemistry after
  any movement; the model does not assign newly mixed reaction states or
  exchange separate local tracer molecules.
- On a writable cardinal face with two comparable original values let D be
  the positive selected-direction difference, otherwise zero. Let Q=1024,
  g=floor(D Q / 65535), and d=floor(floor(abs(S) g / Q) touch / Q), with touch
  the existing effective donor contact after paper/relief and stamp controls.
  Gradient volume offer is floor(floor(C d / Q)/4), where C is the original
  responsive age-eligible mobile donor budget, including independent global
  viscosity, mobility and optional pigment crowding. Equal tracer, no real
  touch, absent mobile binder and integer sub-quantum differences give no
  separate offer. It is an original bounded virtual face response inspired
  by the measured qualitative directional mechanism, not its SI equation.
- This offer and its drive join the existing donor face sum and yield
  response. The combined accepted face flux still shares the same single
  original C and the receiver's original capacity. Other established
  directional drag, height leveling and pressure squeeze retain their own
  equations; mobile-film depth only attenuates its existing leveling and
  squeeze pair. Capture the original local age rows for each real pulse,
  and do not relay arrivals within that pulse. Subsequent real dabs observe
  the new distribution through the same chronological owner.
- The accepted material moves with its exact cohort identity and proportional
  channel stock, never fixed network. No autonomous flow or elapsed time is
  introduced. No extra pressure, solvent stock, pigment stock, oxygen or
  chemistry mutation; the separate explicit advance alone evolves cohorts.
  As with earlier flow, existing pickup/deposit is a distinct later phase
  and may independently change canvas/brush stock. No format change.
- Allocate one small optional cohort table and lazy bounded per-ROI tracer
  rows only when the signed option is nonzero. The maximum 256×256 raster
  ROI and existing cumulative work/custody limits remain in force; optional
  work is explicitly charged. No default-path new buffer or timer.

Primary-source measurements motivate the mechanism only. Values are virtual
artistic settings, not prescriptions for paint formulation, solvent handling,
drying schedules or real-world treatment.

<a name="oil-cardinal-donor-quota"></a>

## Cardinal-face donor inventory

Drag and leveling calculate signed face requests from the immutable pre-flux donor stock and receiver height/headroom. Several faces can compete for that same inventory. Previously, sampling a shrinking donor once per face repeated integer residuals in face order. Four accepted one-unit transfers from an 8+8 pigment/binder donor give four binder units rather than the canonical proportional result of two pigment and two binder. The chronological path likewise favored later cohorts when equally eligible ages were resampled. The defect concerns distribution, not global conservation or an observed visible seam.

Each accepted total now receives its original one-shot proportion.
Chronology first apportions that total across its original eligible
cohorts, then uses cumulative integer face portions from those fixed
quotas. The ordinary and chronological paths share the same original
channel sample for each donor or admitted age lot. The accepted face
volumes, positions, local normal/lighting halo, workability, fixed
network, original recipient capacity, no same-pulse forwarding, existing
brush exchange and complete material/history ownership remain unchanged.
The split is bounded by four faces, five channels and four local
cohorts, with no per-unit iteration or persisted quota phase.
One accepted face preserves its exact former stock. Individual indivisible
quanta still need a deterministic order; this does not guarantee
channel-perfect rotational symmetry or calibrated fluid dynamics.

The existing pre-scratch allocation comparators retain their original
scratch mechanism and share this separately corrected quota step.
A distinct regression captures the former shrinking-donor result and
compares the canonical aggregate sample, unequal quantities, clipped
headroom, blocked cells and unchanged fixed stock. Actual native settled
dabs test fresh ordinary/chronological parity and two-age receipt
custody on either side of the arbitrary 256 coordinate boundary.
An independent full-setting fixture checks post-setting raw and relief
pixels across both 256-cell tile axes using differently partitioned
render windows and true canvas edges. No seam was demonstrated in the
existing one-output/one-read halo geometry; this fixture preserves that
behavior while correcting the actual material fraction issue. A separate
native GPU fixture seeds exact dry/mobile film, reads its real raw owner,
commits the actual settled-dab result using its read witness, and verifies
complete inverse-history bytes and unchanged colour profile.

Related numerical context: [LeVeque, High-Resolution Conservative Algorithms
for Advection in Incompressible Flow (1996)](https://doi.org/10.1137/0733033)
explains conservative face-flux methods for scalar transport. Menrva's
bounded integer artistic model is not that high-resolution solver; this
correction follows from its own accepted discrete inventory contract.

<a name="oil-cohort-flow-scratch"></a>

## Chronological native flow scratch

The chronological transport snapshot already determines the mobile offer of every fragment from its workability. The former outgoing-donor path recalculated those offers and allocated a short vector; each pulse also allocated new field, cardinal-flux and arriving-lot arrays. The revised path retains those allocations only within one bounded staged stroke.

Each active row copies the exact current ordered fragments and computes
their offers once. The four fixed entries are spent in the original
North/East/South/West sequence using the original integer prefix formula.
Every touching pulse reconstructs its row, writable flag, height, cohort
order, all eligibility words and original recipient headroom. Equal total
mass, equal row count or equal coordinates are never enough to reuse a
material offer. A different cohort or a newly deposited mobile parcel can
change the next pulse's true offer. New arrivals are still invisible to
other donors within the current flux phase; pickup and deposition retain
their original post-flux ordering.

Field, flux and arrival outer arrays have a stroke-local high-water length,
geometrically requested capacity no greater than the existing 256² cell
bound and only an exact active prefix per pulse. The field's copied row
vectors and drained arrival row vectors can retain small per-cell
allocation capacity. At successful staged transport, each exact final row
swaps into its previously loaded Stage slot: the replaced obsolete vector
is scratch, never authority. On any error the whole private stage is
discarded; no partial book, raw plane, stock, history or clock is published.
Inactive rows are never consulted; nothing is persisted between strokes.
Four integer offer words replace each outgoing donor's newly allocated
offer vector, at an extra 16 bytes per retained field row before alignment.
This can retain allocations after a smaller subsequent ROI within one
stroke; it is not a claim of lower peak RAM, measured allocator counts or
lower wall-clock latency. No rendering quality, work admission, chemistry,
geometry, or material quantities change.

<a name="oil-cohort-flow-scratch--qualification"></a>

### Qualification

The test-only immutable original flow kernel, copied from the exact earlier
source, uses the same stage preflight, brush exchange, export/phase custody,
book finalization, native raster and paper contact, and real renderer.
Compare the complete canonical book, every opaque plane, actual projected
RGBA, original source/owner, all returned age lots, flow/transport receipts
and rendering-work counters. There is no alternate production flow mode.

Run the focused core tests with filter `cohort_flow_scratch_`. These also
test same-cell same-stock replacement by a different independently
admitted cohort, poisoned retained row/flux/arrival arrays, varied smaller
ROIs/masks, exact native wet-on-wet flow and new supply, fully inhibited
contacts and actual five-cohort receiver refusal. Existing chronological
native flow and binder-custody tests remain applicable. Independent
integer array/offer oracle compares original and reused capture/ordered
face/debit results under changing geometry, workability and identity.
Native builds and runtime timing are separate from source apply checks
and numerical witness.

<a name="wet-material-settled-stamps"></a>

## Settled Wet Material stamp output

Wet Material commits at pen lift. The native `StrokeBuilder` advances through mapped, validated input samples and returns the complete final stamp list and, for analytic contact, settled footprints. The old loop retrieved provisional stamps after every `add()` even though the transaction discarded those intermediate results.

The native builder already has `add_quietly()` for this exact final-only
consumer. This first-party brush never attaches an outside engine or
holds provisional start output. Its quiet flag leaves input progression,
pressure, path/shape placement and bristle journal writes unchanged.
It skips provisional `finish_stamp` conversion and per-stamp provisional
bounds unions. Final `finish()` still computes all settled stamps and
reconstructs the full final bounds. Live ordinary paint, prediction
presentation and outside-engine owners retain their existing paths.

The native commit and pending-paper diagnostic share the original
single-sample ingestion/check schedule, now requesting no discarded
provisional output. The exact 512 intermediate and post-settle dab
limits, 2,048 mapped-sample and travel/owner guards, final bounds,
1,048,576 cumulative raster-contact cell limit, paper/pressure gates,
transport, projection and history remain unchanged. In particular,
coincident footprints still pay their original separate work; no
coarser raster, batch reinterpretation, prediction inclusion or altered
material limit is borrowed as a shortcut.

Tests `wet_settled_stamp_quiet_` compare original add and quiet
ingestion after every real engine sample on every original bristle
layout, cached and analytic/ribbon contact, pressure/motion smoothing,
and three pointer kinds; then compare all settled stamp fields,
material geometry bits, final bounds and every analytic footprint.
Additional controls cover the first over-budget sample and the exact
final cumulative ROI gate. Actual native material tests run both
sample sinks through the same captured Wet Material commit on the
same artwork after exact Undo. The original sink is private and used
only by the tests. They compare full visible bytes, all seven opaque
planes, binding/cohort bytes, receipts, refused real input and
Undo/Redo. Bound/chronological tests need the original CIE fixtures
and native GPU. Existing pending-paper/contact tests remain applicable.

No native benchmark or allocator count is implied by eliminating an
unused output vector. Each original provisional placement performed an
extra final-stamp conversion and bounds union; the final-only route
does not. Source inspection and independent work/admission arithmetic
are distinct from runtime qualification.

<a name="native-material-editing"></a>

## Native material custody during layer edits

Retained oil and ordinary raster data have separate ownership. A destructive edit may consume a layer, but never fabricates or silently transfers the underlying stock. The references below describe exact admission, history behaviour and the native regression gates.

<a name="native-material-editing--crop-and-resize-with-native-oil-custody"></a>

### Crop and Resize with native oil custody

The existing geometric crop constructor allocates a new Canvas and copies/resamples **visible RGBA** for the document layers. It does not carry the private conserved material planes, immutable spectral binding, cohort book, or raw ownership into that new Canvas. Retaining the old Canvas for one crop undo does not make the current artwork physically editable, and a later crop can replace that one across-crop carrier or discard redo. Even completely transparent ideal binder can contain actual finite stock.

Until an exact material-aware geometric remap and its complete saved history are qualified, refuse new geometric Crop and Resize whenever native oil is retained in an actual canvas, undo/redo, pending/opened data, or another across-crop canvas. This is intentionally conservative, even if the visible layer was explicitly rasterized and its material remains in undo. The user's native artwork is preserved; they can crop an independently created ordinary raster copy if they intentionally need a visible-only result. A pending uncommitted material pen is separately refused without cancelling its input. Exiting a mode is not a material conversion.

Preflight occurs before text/pen settlement, the native owner checks again under its lock, and both the final post-render and raster-only crop constructor reject an oil source. None of those paths can fall back to visible-only CPU resampling of private stock. A new geometric request emits a specific existing one-shot failure message, not a graphics memory diagnosis. Desktop/Android Full/Mini/iPad/Mini give advance warning at crop editor entry through one additive read-only UniFFI query. The editor can still commit only a DPI metadata change; if a requested pixel crop is refused, its draft DPI also does not commit. Existing undo/redo of a crop swaps actual retained canvases exactly; these historical operations are not new raster remaps. Explicit raster clipboard copies and ordinary crop quality/behavior remain unchanged.

Native gates:

- `cargo test --locked -p menrva-core --lib actual_legacy_material_crop_and_resize_refused_full_custody -- --nocapture`
- `cargo test --locked -p menrva-core --lib actual_aged_material_crop_and_resize_refused_full_custody -- --ignored --nocapture`
- `cargo test --locked -p menrva-core --lib actual_ordinary_crop_and_resize_unchanged_undo_reopen -- --nocapture`

Actual GPU required; the aged fixture additionally requires original local CIE D65/1931 source files. Both oil cases execute real pen input with deposited binder only, test direct integer/fractional/turned/resampled/shrunk/expanded/identity geometry refusal, verify exact visible/raw/cohort and layer/plane versions, history/canvas/revision, DPI-only operation and pen pending preservation. They also test an explicitly cleared owner retained in undo through save/reopen, a previous ordinary crop with material held only in its crop-redo carrier, and exact historical inverse restoration. The ordinary control exercises real crop/resample, undo/redo and reopen. No physical calibration, material interpolation or hidden flattening is added.

<a name="native-material-editing--native-oil-and-raster-clipboard-custody"></a>

### Native oil and raster clipboard custody

A layer's visible RGBA alpha is not proof that its private material is empty. The legacy three-band renderer intentionally has virtual binder sheen. An ideal transparent binder in a bound spectral/chronological store can have nonzero conserved stock and actual cohort metadata while its visible pixel is exactly transparent. This does not turn binder into visible pigment, and a visible alpha selection does not become a material-volume selection.

Copy, Copy Canvas, row Copy and Select Contents remain raster/visible-alpha operations; they do not export raw paint or infer chemistry. Copies from a live oil owner carry an explicit raster-only notice. Cut is refused for an actual oil owner (or its unresolved pending oil store), because a raster clipboard cannot carry its raw stock/history. Refused Cut leaves the prior clipboard, exact store, rendered layer, selection and history unchanged. Explicit ordinary Clear still follows its original raster/history policy; it is not a way to claim a material-preserving Cut.

Paste/Insert may reuse a genuinely empty ordinary raster, not an existing oil owner just because its display alpha is zero. When a native oil owner is selected, create a new ordinary layer using the existing import semantics. No raw material is transferred or reconstructed. A native project/history is the material-preserving archival path; an ordinary image clipboard never replaces it.

Native tests (actual GPU, second also original local CIE source files):

- `cargo test --locked -p menrva-core --lib actual_legacy_binder_raster_clipboard_keeps_oil_owner -- --nocapture`
- `cargo test --locked -p menrva-core --lib actual_ideal_aged_binder_raster_clipboard_keeps_hidden_owner -- --ignored --nocapture`

Both prove actual binder-only deposited stock from pen input, exact visible alpha semantics, separate pigment/binder quantities and native owner, non-destructive copy and refused Cut with/without selection, ordinary new-layer paste and insert even for all-transparent images, exact raw/store identity through save/reopen/undo/redo, and an unchanged ordinary blank reuse+Cut control. Mobile and desktop presentation should consume the same additive UniFFI notice API; regenerated platform bindings and real native controls require their own qualification.

<a name="native-material-editing--structural-oil-owner-custody"></a>

### Structural oil owner custody

An explicit Merge Down, Merge Layers, applied mask, flattened group or layer deletion changes an ordinary raster or removes an owner. It never transfers, recolors, merges or invents the private Wet Material stock, palette, or cohort book. The actual oil store descriptor and existing plane custody move into that action's existing undo step. Undo restores the exact original owner, raw data and chronology; redo retires it. Pure group/ungroup/move/selection and metadata operations preserve the owner. A selected material preparation or Live Oil mode explicitly ends when its owner is consumed, with a notice; undo does not re-enable that session mode.

An ordinary blank lower stays ordinary when upper paint is merged into it. A wet lower undergoing even an empty explicit raster merge is flattened to its baked visible raster, rather than retaining an ambiguous physical owner. An old document's sRGB/palette and private export safeguards remain active for oil in retained history. History may carry distinct earlier and later owners while the live canvas still admits only its single existing oil owner.

The old active-store dictionary held removed owners until their undo documents were dropped, although those owners should have been available only to the history step. This can block activating new Wet Material indefinitely and leave a removed owner inaccessible. The new operation captures exact removed IDs from its own document transition, not from the future queued frame's document. The ordinary merge compositing algorithm and its pixels are not changed; only material custody is moved and owner save versions invalidated. No new file or native ABI format.

Tests (actual GPU needed; second also original local CIE files as existing spectral gates):

- `cargo test --locked -p menrva-core --lib actual_legacy_oil_structural_owner_retirement_and_history -- --nocapture`
- `cargo test --locked -p menrva-core --lib actual_aged_oil_structural_owner_retirement_and_history -- --ignored --nocapture`

The native fixture exercises upper/lower merge, blank upper, exact original 7 planes and aged binding, group/ungroup/flatten, row and group deletion, explicit mask application, new independent owner on genuinely blank layer while old owner persists in undo, saved/current owner and both recovered history states, and ordinary merge. A preexisting historical save containing a ghost in its legacy active store dictionary is not silently repaired or discarded here; a dedicated backwards-history migration must independently validate exact historical ownership before changing that representation.

<a name="native-material-editing--destructive-layer-locks"></a>

### Destructive layer locks

A group's own lock icon indicates that group and its ancestor locks; it does not imply every descendant is unlocked. A destructive group Delete/Flatten must separately check the exact removed rows, including nested groups, paint and attached masks. Deleting a paint owner also removes its attached mask, so a mask's separate lock protects that destructive operation. Deleting only a mask still follows its own lock and inherited group lock, not a fictitious group-owner operation.

The shared engine performs this admission before removal or flatten. The session also checks it before settling an in-flight edit or entering the sole-group deletion fallback, then rechecks under the actual mutation owner. A locked scope changes no layer IDs, ancestry, raw/visible paint, document metadata, selection or undo. Chosen destructive operations check all affected rows before changing any. Pure group/ungroup/move/visibility and other non-destructive operations keep their existing rules. An unrelated locked layer outside the scope does not block an unlocked group.

Desktop, Android Full/Mini and iPad/Mini use the shared live destructive lock query rather than pretending an unlocked group's lock icon describes all descendants. Whole-group Flatten is disabled in a locked scope (Ungroup remains available); stale actions and row Delete routes enforce the same native check and display the existing lock reason. The query is additive UniFFI and requires normal regenerated bindings, not a changed persisted format.

Gates:

- `cargo test --locked -p menrva-engine --lib destructive_groups_refuse_locked_nested_rows_and_attached_masks_without_edit -- --nocapture`
- `cargo test --locked -p menrva-core --lib actual_locked_descendant_legacy_material_group_delete_and_flatten -- --nocapture`
- `cargo test --locked -p menrva-core --lib actual_locked_descendant_aged_material_group_delete_and_flatten -- --ignored --nocapture`

The last two require actual GPU; the aged fixture additionally requires the original local CIE D65/1931 files. They paint actual Wet Material inside a nested group, independently lock an attached mask, the paint owner and its inner group, check whole-group and direct row destructive admission, compare exact visible/raw/metadata/age/history and retained explicit painting mode on refusal, then prove harmless ungroup and the ordinary unlocked sole-group fallback/flatten plus exact material restoration by undo. The separate structural oil-owner retirement packet also verifies the missing owner's active dictionary cleanup; no private material is transferred here.

[Documentation home](README.md)
