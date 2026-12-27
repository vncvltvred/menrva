# Wet Material: local pigment crowding

The optional **Pigment crowding (virtual)** control makes the existing
live transport and brush pickup respond differently to the material
already in each local wet cell, independently of the current brush
charge, color and global viscosity. This applies to ordinary and
spectrally bound Wet Material, including chronological cohorts. It
requires no new document data or bristle mode.

## Research basis and model boundary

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

## Exact native policy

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

## Qualification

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
