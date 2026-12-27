# Wet Material: mobile-film depth response

The optional **Mobile-film depth response (virtual)** control changes
already implemented height leveling and outward pressure squeeze
according to the *stored mobile* amount in each original donor cell.
A thin glaze-like mobile film can keep more of its original position
while material above the chosen virtual reference behaves exactly as
before. This is independent of brush drag, pigment crowding, ordinary
contact, pickup, fresh deposition and explicit curing.

## Physical motivation, not a calibrated solver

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

## Exact native model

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

## Regression gates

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
