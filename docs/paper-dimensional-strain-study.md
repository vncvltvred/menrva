# Paper dimensional strain: detached two-state comparison

Scientific Atelier / Paint Film Lab offers a **Paper dimensional strain**
page for declared lengths or matched planar coordinates of the same paper
region in two states. It is an input calculator only. Nothing is measured,
automatically inferred from artwork, or applied to a painting, material,
paper support, layer or curing state. This is distinct from the virtual
Lateral Paper Transport model, film shrinkage/restraint, specimen bending
and strip adhesion experiments.

## Research context and boundary

- Vonk, Peerlings, Geers and Hoefnagels, *Effect of restrained versus free
  drying on hygro-expansion of hardwood and softwood fibers and paper
  handsheet*, Cellulose 30 (2023), 11135–11156,
  [DOI 10.1007/s10570-023-05473-5](https://doi.org/10.1007/s10570-023-05473-5)
  and [author-institution version of record](https://pure.tue.nl/ws/portalfiles/portal/314722620/s10570-023-05473-5.pdf).
  The sheet-scale experiment (pp. 11139–40, Figure 2) derives in-plane
  deformation through image correlation with linear shape functions.
  It explicitly addresses distortions from out-of-plane deformation.
  Its separate fibre-scale measurements include directional and shear
  strains and demonstrate the complexity of moisture-dependent responses.
- Vonk, Geers and Hoefnagels, *Full-field hygro-expansion characterization
  of single softwood and hardwood pulp fibers*, Nordic Pulp & Paper
  Research Journal 36(1) (2021), 61–74,
  [DOI 10.1515/npprj-2020-0071](https://doi.org/10.1515/npprj-2020-0071).
  The author-institution and publisher abstract describe principal
  quantities computed from measured strain fields, distinguishing
  direction of deformation from assumed fibre alignment.

Menrva transfers the ideas of separating measured gauge directions,
axis-independent principal quantities and the need for consistent
in-plane measurement. No source measurements, image-correlation
algorithm, fibre constitutive law, moisture uptake model, laboratory
protocol, institutional specimen data, or conservation treatment is
embedded. The three-point affine calculation and optional held-out
fourth point are original local dimensional arithmetic, not the
published GDIC apparatus or full-field technique. The user must supply
already-obtained measurements and their context; the app does not
recommend a way to expose, condition or treat an actual artwork.

## Input and custody

- Independent gauge lengths mode: two measured positive lengths before
  and the corresponding two after. Separate explicit units per state,
  micrometres, millimetres, centimetres, metres or inches (25.4 mm).
  Gauges not assumed orthogonal; area, shear, principal directions and
  rotation are **not** inferred from two length changes.
- Matched coordinates mode: three exact matching fiducials O/A/B in
  consistent Cartesian handedness before and after, again separate
  units per state. Their two vectors from O establish the local reference
  and target frames. If a fourth independent point D is supplied,
  it must be present in both states and distinct from every fitted
  point; it is **not** used to fit the affine map. User declares the
  specimen, axes, correspondence and measurement context. Do not infer
  machine/cross direction or fibre orientation from coordinates alone.
- Moisture is optional. If supplied, both percentages must use one
  explicit basis: ambient RH (0–100), water / dry material mass
  (0–1000, application bound), or water / total sample mass (0–<100).
  These are distinct; the app does not convert them, infer RH-to-moisture
  sorption or make equilibrium assumptions. Endpoint secants describe
  the pair, not a causal, fitted, reversible or equilibrium coefficient.
- No initial measured constants. A specifically clicked synthetic
  example is entirely invented and retains the NOT measured designation
  on edit. Cleared data starts a new user-declared record. Blank, nonfinite
  and nonzero-underflowed decimal text is refused. Units change the
  interpretation of raw values, not the input text. Oversized UI edits
  retain previous text atomically, without truncation and with result
  invalidation.
- Geometry, active unit, moisture basis/values, witness, mode and
  provenance changes invalidate the report and its copy action. The
  copy receipt includes the exact raw source strings, units, declarations,
  synthetic/entered origin and derived quantities. Page navigation and
  unrelated virtual-example reset retain this local dimensional study;
  its own Clear action starts a blank one.

## Arithmetic and admission

Lengths are normalized to mm, with engineering strain (L1-L0)/L0 and
stretch L1/L0. Coordinates are differenced in the entered units first
then converted to mm. For source vectors a,b and corresponding
target vectors a',b', the orientation-preserving map is

    F = [a',b'] [a,b]^-1
    C = F^T F
    E = (C-I)/2.

Translation cancels. E_xx, E_xy, E_yy (tensor shear, not doubled
engineering shear) are in the declared original frame. Rigid rotation
of the target left-multiplies F and leaves C, E and principal stretches
unchanged. Triangle-area ratio J equals det(F) mathematically and is
computed from original oriented triangle area ratios.

For orientation-preserving F, the greater singular stretch is
one half of the sum of hypot(F00+F11, F10-F01) and
hypot(F00-F11, F10+F01). The lesser is J/larger, avoiding subtraction of
near-equal large values. A tiny admitted numerical near-isotropic
reversal is sorted, preserving the computed product. Principal Green
strains are (stretch²-1)/2. Major axis is half atan2(2Cxy,Cxx-Cyy)
modulo pi in the original frame and withheld where relative stretch gap
is at most 1e-10. Proper polar rotation is relative to the entered
coordinate frames; the shape diagram aligns origins but retains this
rotation. A different frame orientation does not prove actual specimen
rotation.

A fourth point D is predicted by F applied to its source-relative
coordinates, then compared with actual target-relative coordinates.
Report the residual vector, its mm norm and norm / larger after gauge.
A zero residual of one witness cannot establish global affinity,
correct registration, absence of projection distortion, or uncertainty.

Numerical bounds: lengths 0.0001–1,000,000 mm, absolute coordinates at
most 1,000,000 mm, all finite. Additionally require coordinate gauge
size at least max(0.0001 mm, 1e6 * binary64 epsilon * maximum absolute
coordinate scale); this limits subtraction conditioning, not experimental
uncertainty. Both triangle absolute sine at least 0.001 and ratio of
larger to smaller gauge at most 1000. Refuse opposite handedness and
gauge/principal stretches outside 0.001–1000. These are application
admission bounds, not paper mechanics or laboratory accuracy limits.

If a common moisture basis is supplied, endpoint gauge strain secants
are 100*(engineering strain)/(after percentage-before percentage)
in strain percent per percentage-point change. An equal or nearly
equal difference below 1e-8 pp does not produce a secant. Direction,
reversibility, causal response, environmental equilibration, sample
water content and out-of-plane strain remain unknown. No physical
prediction, recommendations, chemical law or material calibration.

## Acceptance

Core tests cover mixed length units, pure translation/rotation
objectivity, diagonal stretches, nonorthogonal/sheared/rotated coordinate
frames, area ratio, handedness and singular/near-collinear refusal,
extreme coordinate precision guard, unknown shear/area in length-only
mode, optional unfit fourth-point residual, moisture basis validation
and equal/tiny/negative moisture changes. Native-source controls test
blank and explicit synthetic input, actual text edits, unit selection,
mode switch, optional witness, stale copy invalidation, exact copy,
reflection refusal and Clear. The outer Film Lab fixture keeps the
dimensional result through navigation/virtual reset while actual virtual
paper transport resets separately. Native software qualification is
required; none of these tests establish physical measurement fidelity.
