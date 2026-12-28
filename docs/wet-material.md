# Wet Material

Wet Material is a separate native paint owner. It is not the original RGB
Live Oil Relief layer, and ordinary RGB pixels are never inverted into guessed
pigment identities or fresh wet paint.

## Use

1. Use a built-in sRGB canvas no larger than 1024 × 1024 pixels and an actually
   blank, ordinary, visible, unlocked paint layer. Only one oil material owner
   is admitted at a time. The initial edition refuses selections, symmetry,
   drawing assistance, transformations and other unsupported owners.
2. Open **Scientific Atelier → Wet Material**. Select an explicitly authored
   virtual pigment (warm earth, deep blue, lake red, pale light), a round, flat
   or fan deformable contact, and its finite per-stroke brush charge. Controls
   include binder share, mobility, viscosity, directional drag, leveling,
   pickup and deposit. **Yield threshold (virtual)** is an optional local
   face-flow resistance: zero disables the optional threshold; nonzero values resist
   weak admitted drag or shallow local leveling until their combined virtual
   driving proxy exceeds the threshold. This changes neighboring mobile-stock
   offers only, not pressure, pickup, deposit, fixed stock or chemistry.
   At maximum, neighboring transport stops; explicit brush exchange still
   works. It's a dimensionless virtual gate, not calibrated yield stress,
   measured pressure or a Bingham fluid model. Real separation of yielding
   and brushability is motivated by [Ranquet et al. (2023)](https://doi.org/10.1038/s41467-023-36859-5)
   and [Weidner (2020)](https://doi.org/10.1007/s11998-019-00260-z); their
   material-specific measurements/model coefficients are not fitted or used.
   The charge and quantities are virtual integer units,
   not paint milliliters, measured viscosity, or named physical formulations.
3. Choose **Activate / apply draft** and close the studio after admission.
   Both the three-band and full-spectral modes refuse a new owner unless the
   selected ordinary layer's underlying RGBA bytes are all zero and it has no
   retained off-canvas paint. Layer opacity and the visible composite cannot
   make occupied paint eligible. Finish an open pen, layer settings drag, or
   plugin edit first. Refusal keeps the previous mode and artwork unchanged;
   it does not clear or convert an ordinary layer. A compatible existing
   material owner can continue. The Wet badge on Paint indicates the active mode. Paint with the native pen/finger input and
   the size and opacity sliders. Current contact is capped at a 48-pixel
   nominal diameter; bounded complete strokes commit on lift. A stroke
   admitted with Paint keeps that tool if the next tool is chosen or
   temporarily borrowed before lift. A new Erase or Smudge stroke in this
   mode is still refused; change back to Paint or explicitly exit Wet
   Material before ordinary erasing or smudging. All current document and
   material-owner admission checks still apply to the completing stroke.
   The source captures every admitted native dab at actual canvas resolution,
   using the compact stroke footprint with the necessary neighbor halo.
4. Optional **Pressure-sensitive paper reach** requires both continuous bristle contact and the active native Paper tooth. It uses the actual settled bristle's normalized contact load, not stamp alpha/opacity, to extend virtual contact below the original paper peak. Non-pressure pointers keep the bristle model's existing full-load convention. Only the tooth branch changes; the prior soft grain, zero-tooth and zero-strength controls retain their old behavior. A flat support has no pressure-dependent tooth relief. It is not measured force or micrometer depth, absorption, paint-film indentation, or any additional paint budget. The setting is off by default and is session-only; palette-only and chronological native paint use the same contact gate. A changed/missing paper or noncontinuous geometry refuses the operation rather than guessing a load.
5. Overlap distinct wet strokes to pick up, move and redeposit actual stock.
   A zero-charge brush only moves or picks up existing mobile stock.
   A native dab needs at least one nonzero effective, quantized contact cell
   after shape, opacity and paper/tooth gating. A wholly inhibited dab never
   triggers spontaneous local leveling or adds a history step. Partial contact
   retains the local writable footprint and neighbor transport.
   Directional drag and leveling now share a single per-dab responsive
   mobile-stock ceiling: the original admitted mobile quantity is reduced
   once by mobility and the inverse viscosity control, with integer
   truncation at each step. Chronological material further admits only
   the cohort's modeled workable mobile fraction. Stacking drag and
   leveling cannot overspend that shared ceiling. This corrects the
   former ordinary-material excess flow (the full-mobility/zero-viscosity
   limit is unchanged); it does not re-simulate already stored material,
   chemistry, saved stroke pixels or their undo history.
   Exiting Wet Material alone does not flatten the material. If a plugin
   is still holding the pen's input, finish waiting for that material stroke
   or explicitly cancel the open stroke before exiting or switching modes.
   A stroke that already lifted while waiting is not committed yet and is
   preserved for normal replay. If an actual structural edit removes its
   material owner, the stale waiting gesture is refused instead of becoming
   ordinary RGB paint or painting a different layer. Once the input has
   finished, Exit retains its normal behavior. A version 2 plugin's first
   document edit, or a layer read outside its own active edit step, waits
   for actual Wet Material pen input to settle. If the allowed wait expires
   or the plugin stops while that input is still open, the request is
   refused rather than cancelling or committing the artist's unlifted pen.
6. To test setting, prepare an explicit model sample target in **Oil Curing**,
   return to **Wet Material**, and choose **Apply model setting target to
   current material layer**. That single edit transfers the newly due mobile
   quantity into the fixed pool, independently per channel. It does not
   rewet fixed material and repeating the same absolute target is a no-op.

The setting action uses the selected sample's model network fraction, not a
chemical history reconstructed from the painting. A separate explicitly selected [chronological material owner](spectral-chronological-material.md)
retains actual modeled age cohorts; it does not reconstruct this older material's history. No wall-clock
timer mutates a project merely by sitting open or reopening.

## Material and display

Every cell contains four caller-known virtual pigment stocks and a binder
stock, with separate mobile and fixed quantities for all five. Each accepted
transport pulse conserves the exact integer quantities across the local
material and brush. A stroke introduces one explicitly finite charge and
returns its remaining load on lift. Pickup cannot deposit the same newly
picked-up material in the corresponding pulse, and fixed stock is not mobile.
Each dab apportions its **actually accepted** deposit once from its pre-dab
stock, then splits this fixed integer sample cumulatively across recipients.
This avoids binder-only depletion when a broad contact has many one-unit
deposits. Cell headroom, total permitted volume, and per-dab pickup ordering
are unchanged; clipped offers remain on the brush. Individual one-unit cells
cannot represent a fractional mixture, so this is a deterministic bounded
digital allocation, not a claim about physical pigment homogeneity.
Pickup keeps a separate pulse-local rounding period for each exact identical
mobile-stock distribution. The first take retains its canonical integer
sample; later identical donors do not repeatedly award the rounding remainder
to the same channel. Each donor still spends only its own eligible stock.
Closed borders, original receiver headroom and bounded work prevent silent
mass loss, saturation loss and same-pulse long-distance hops. Oversized or
stale strokes fail without partial publication.

The native visible layer derives its three illustrative optical bands from
the same four authored K/S profiles used by Pigment Lab. Thickness, bounded
directional relief and actual mobile fraction affect the display. The
three-band proxy is not full 81-band CIE spectral projection, measured
pigment, calibrated physical optics or solved three-dimensional fluid flow.
It is separate from the exact 81-band reference calculation in Pigment Lab and
the separately admitted [full-spectrum native material](spectral-chronological-material.md),
which deliberately admits actual colorimetric source tables before making an
sRGB preview. Raw stock is never modified to fit the display.

## Compliant ribbon contact (optional)

Enable **Continuous bristle contact**, then adjust **Compliant ribbon strain**
in the Wet Material draft. Zero uses the original analytic footprint exactly;
the cached contact bank and all ordinary RGB brushes are unchanged. A fresh
stationary touch also has no directional strain. Native causal motion and
normalized contact pressure drive an unoriented canvas-axis shape strain:
continuous motion stretches the existing small contact ellipses along their
shared direction and narrows them across it; turns and a pause relax their
shape over an explicit virtual 58 ms time scale. Existing signed bundle trails
still own material contact displacement. A reversal changes actual drag, but
does not invent a new stretch axis. Every ellipse retains its area before the
existing footprint envelope is enforced, and no new contact lobe, stamp,
pigment, binder, opacity, curing rate or age is introduced by this control.

This is an artist-controlled reduced-order shape response, motivated by
direction-dependent compliant brush contact, not a solved set of 3D elastic
rods, calibrated friction, measured force or observed bristle recovery times.
The session recipe is not added to the file format. The same native settled
journal controls normal, bound spectral and chronological material paths.
It adds a fixed-size shape state and at most 24 small ellipse transforms per
dab, without adding a per-pixel deformation solve, private plane or larger
region/stock budget. Nonzero shape strain requires continuous contact.
Old material custody, undo, retained pixels and source palette checks remain
authoritative.

## Paired bristle cohesion (optional)

The **Paired bristle cohesion (virtual)** control is available only for
continuous contact. Each existing coarse group has two subordinate elliptical
contact lobes. With cohesion selected, the two engaged centers approach their
common midpoint before the same native radius envelope. At strength zero this
operation is bypassed; at the maximum, 3/8 of the original pair separation
remains. This bounded artistic interpolation is independent of ribbon ellipse
strain and causal ferrule trail. It also acts on stationary contact. Neither a
lifted nor a nonengaged pair gains contact. Before envelope limiting, the
individual radii, angles, engagement and pair centroid remain unchanged.
Overlap still uses the existing maximum geometric occupancy, not additive
opacity. Actual footprint changes may change spatial pickup, deposition and
flow; the existing finite pigment and binder inventory remains authoritative.
No extra stock, private planes, stroke journal entries, material time or
larger footprint budget is introduced. Cached contact and ordinary RGB brushes are
unchanged, and the chosen strength is frozen for that stroke.

Primary physical inspiration is elastocapillary fibre aggregation:
[Bico et al. (2004)](https://doi.org/10.1038/432690a) observed elastic
structures adhering in pairs and then larger bundles; [Duprat et al.
(2012)](https://doi.org/10.1038/nature10779) showed that actual flexible-fibre
shapes depend on liquid amount, flexibility and geometry, with different
morphologies; [Moon and Ha (2024)](https://doi.org/10.1063/5.0233298) studied
capillary aggregation and viscous drainage in a withdrawn water-wetted,
paintbrush-like fibre bundle. Their experimental conditions do not supply
a coefficient for an oil stroke dragged along paper. The virtual interpolation
does not calculate capillary bridges, drainage, individual bristles, surface
tension, measured fibre elasticity, or infer wetness from stored stock. More
physical paint does not necessarily imply more clustering. The original
session defaults and document format remain unchanged.

## Bristle-guided directional drag (optional)

With continuous bristles enabled, **Bristle-guided drag (virtual)** gradually
biases the existing directional movement of mobile stock toward the actual
final contact ellipses. This is independent of the separate direction-dependent
ribbon strain: the latter deforms geometry, while guidance reads that already
deformed, bounded canvas-space geometry for the existing transport request.
Each engaged ellipse contributes its normalized squared radii anisotropy,
weighted by its own final area and engagement. Circular or exactly cancelling
orientations supply no directional preference. The aggregate traceless
descriptor has norm at most one. Multiplying the actual signed settled
tangent by a symmetric virtual matrix with eigenvalues between 0.5 and 1.5
then renormalizing preserves one original cardinal budget, not the matrix's
potential magnitude gain. The integer cardinal weights sum to 1024 for
nonzero motion. With nonzero prepared anisotropy, the smaller transformed
magnitude is quantized to the nearest integer, with exact half ties to even;
the other axis receives the complementary weight. Swapping or quarter-turning
the same represented transformed magnitudes therefore swaps or rotates their
integer weights without horizontal preference. This does not imply complete
rotational invariance of the cell lattice, raster footprint, or stock
apportionment. The disabled and isotropic legacy tangent quantization is
unchanged. Both kernels still divide the original responsive local drag
offer between admissible faces. Blocked/full directed offers are not
renormalized onto other faces: their unused credit stays with the donor.
Other explicitly active mechanisms may still use their independent accepted
face requests within the original shared cap.
The shared original stock, receiver capacity, crowding, viscosity, yield
and chemistry-owned age workability limits remain authoritative. Guidance
adds no fresh material, time, pressure, opacity or extra flow mechanism.
Stationary contact or drag zero cannot generate motion from guidance.
Leveling, squeeze, and any explicitly chosen volatile-gradient drive remain
the independent existing mechanisms. A zero setting uses the exact original
tangent path without calculating a tensor. Only continuous bristles have
this authority; cached tips and ordinary RGB painting are unchanged.

The conceptual precedent is anisotropic hydrodynamic mobility, particularly
[Bazant and Vinogradova (2008)](https://doi.org/10.1017/S002211200800356X),
who derive oriented interfacial mobility tensors for textured boundaries.
Their physical slip condition concerns surface stress and fluid velocity,
not these virtual lobe shapes. [Kusumaatmaja et al.
(2008)](https://doi.org/10.1021/la800649a) observed history-dependent
directional drop morphology on corrugated surfaces, including elongation
both parallel and transverse to grooves. Consequently we do not claim
an ellipse uniquely predicts actual oil mobility, slip length, brush fluid
traction or wetting. The matrix bound and strength here are authored virtual
art controls, not measured constitutive parameters or a solved fluid PDE.

## Durable state

The retained Wet Material store uses a new kind-3 carrier, distinct from
kind-2 relief. Seven opaque RGBA8 data planes encode exactly twenty little
endian bytes of ten u16 values per pixel, followed by a reserved zero byte,
without interpolation, premultiplication or color conversion. The actual
ordinary visible picture and all seven data planes are admitted and committed
as one checked transaction. Existing-owner transactions currently stage
private whole-layer textures before installation; bounded region calculation,
rather than global per-dab simulation, limits CPU work. This is a
correctness-first edition, not a measured real-time speed guarantee.

A PCSTORE/2 file binds dimensions, current layer hash and SHA256 of every
exact raw plane to fully decoded PNG data. Unknown/truncated/invalid material
does not become fabricated fresh paint. Undo and redo retain the raw
plane snapshots without differential tile omission, and the history index
introduces version 4 only for material history so old versions can fall back
to the visible document. Ordinary completed edits may explicitly flatten
material; incompatible untracked uploads and private raw-plane edits refuse.
Raw planes must never be interpolated through ordinary transformations.

## Scientific context

The independent finite-volume and contact model takes methodological
inspiration from [DAB](https://gamma-web.iacs.umd.edu/DAB/),
[IMPaSTo](https://gamma-web.iacs.umd.edu/IMPASTO/),
[WetBrush](https://wanghmin.github.io/publication/chen-2015-wgb/) and
the oil-chemistry literature cited in [Oil material studies](oil-material-studies.md).
No source code, measured bristle coefficients or physical paint samples from
those systems are embedded.
