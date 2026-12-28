# Scientific Atelier

Canvas Actions → View study → Scientific Atelier opens the desktop scientific
workspace. Its reference and comparison tabs remain read-only and independent
of the original canvas, brush, layer stack and undo history. The study works on
bounded snapshots, not on a painting's native pixel grid at arbitrary scale.
The separate [Wet Material](wet-material.md) and [full-spectrum chronological
material](spectral-chronological-material.md) controls explicitly admit native
painting owners and can change the actual material only on a deliberate action.

- **Scale:** inspect linear relative luminance at multiple coverage-weighted
  resolutions. Odd image dimensions preserve their contributing areas; missing
  coverage is not black.
- **Values:** see counts and alpha-weighted coverage, linear-Y distribution and
  quantiles, with explicit adjustable band thresholds. Exclude transparent
  pixels or composite onto an explicitly chosen neutral in linear light.
- **Edges:** compare adjacent linear-Y differences with Oklab a/b distances,
  which are distinct measures. Neither represents gaze, semantic importance,
  universal perceptual contrast, or calibrated observer responses.
- **Regions:** select actual half-open proxy-pixel rectangles and compare their
  weighted means, ranges, and edge summaries under an identical alpha policy.
- **Reference:** read a separately chosen local still PNG or JPEG into a bounded
  scientific receipt, with a file SHA-256, decoder-exposed metadata fingerprints,
  actual and upright dimensions, and manual pixel/relative landmark measurements.
  Similarity/affine landmark registration reports residuals and refuses invalid
  geometry. These are source-image coordinates, not known real-world units.

The canvas snapshot is admitted only for an actual matching laid-cache stamp and
known encoding. Built-in Display P3 is explicitly converted to display sRGB.
A CMYK proof preview is identified separately. Unverified custom ICC encodings
are refused rather than silently interpreted as sRGB. Stored reference proxies
are labeled as such; their original profile and extents are not asserted.
Original-file capture is bounded (64 MiB encoded, 24 million pixels, 16,384-pixel
side, 128 MiB decoded admission); decoder allocation hints are not a process
memory guarantee. No capture is written or embedded in the artwork.

The Reference tab's optional **Save new Study Capsule** creates a separate
bounded (64 KiB), versioned JSON receipt. Use it for a reference photograph or
oil swatch study with no landmarks, or a complete valid manual planar
registration. It records exact original and decoder-metadata fingerprints,
encoded/upright/preview dimensions, normalized landmarks, manual target pixel
coordinates, and the numerical fit and residuals. It includes no image bytes,
source path, raw metadata, color conversion or inferred physical measurement;
it never replaces an existing destination. An unchanged source is required
before publication. **Open Study Capsule** separately asks for the matching
original PNG/JPEG, validates the exact receipt and recomputes the fit to a
declared small numerical tolerance; missing, altered, malformed or mismatched
sources/results are refused. The previous study stays in place on refusal.
This is a reproducible analytical image-coordinate record, not authentication,
calibrated color data, or a chemical/oil simulation; it does not restore
Perspective construction UI state, document data or brush settings.

Canvas Information's profile diagnostic distinguishes actual selected matrix/ICC
capabilities, direction, fallback, and unclipped linear channel excursions from
the existing clipped conversion. It is not a new per-document rendering-intent
engine, a CLUT inverse-gamut proof, or a calibrated display/press measurement.

The separate native Color Lab adds original controlled **Optics** exercises;
see [Optical studies](optical-studies.md). The Munsell Study Path composer uses
discrete actual atlas references, not interpolated or invented paint chips.
Nearest chart-grid substitutions and constrained display alternatives are
explicit, and selected repetitions are retained on export.

Scientific foundation: [W3C CSS Color 4](https://www.w3.org/TR/css-color-4/),
[W3C Compositing and Blending Level 1](https://www.w3.org/TR/compositing-1/),
[Oklab original description](https://bottosson.github.io/posts/oklab/),
[CIE standard illuminants](https://cie.co.at/datatable/cie-standard-illuminant-d65).
The supplied books by Palmer, Livingstone, Taft and Mayer, Long and Luke,
Cleland, and Munsell informed the ongoing wider study design. No textbook
illustrations are copied as digital calibration targets. These are artist's
tools and controlled demonstrations, not a physical optical laboratory.

## Additional scientific studies

**Structure** reuses the same immutable, explicitly admitted display source and
alpha policy. It separates directional energy and signed polarity, connected
value/chroma regions (with exact source-proxy pixel area and perimeter), and
near-equal-Y chromatic boundaries. The four/eight-neighbor setting is explicit.
This is a deterministic numerical segmentation of the image, not semantic
recognition, eye tracking, or an estimate of perceptual attention.

**Reference → Perspective construction** draws an equal-interval projected
planar grid and optional projected circular locus on the chosen original-image
preview. Four ordered marks define a declared coplanar parallelogram, not a
calibrated camera. Circles additionally require an explicit rectangular aspect;
ratios are limited to parallel lengths or same-plane areas. Independent finite
or parallel (at-infinity) vanishing fits report residuals/conditioning and
refuse singular or incompatible marks. See [Criminisi et al., Single View
Metrology](https://www.robots.ox.ac.uk/~lav/Papers/criminisi_etal_ijcv2000/criminisi_etal_ijcv2000.html)
and [Hartley and Zisserman, Multiple View Geometry, chapter 2](https://doi.org/10.1017/CBO9780511811685.005).

**Film Lab** holds controlled hypothetical optical and material studies,
independent of the painting engine. Synthetic, dimensionless three-band reflection/transmission,
coverage versus hiding, normal-incidence interface reflection, layer-order
comparisons, and virtual curing/rewetting conserve their stated quantities. No
named pigment is calibrated; these are independent linear-sRGB bands, not
spectral reflectance or a predictive physical watercolor/oil solver.
The optional [Angular reflection and ideal polarization study](oil-angular-interface-polarization.md)
uses the same declared clear-interface indices while keeping its lossless
angular boundary and hypothetical escaped-return/analyzer model distinct
from the normal-incidence backing comparison and actual material optics.
Its separate [Oil sag · incline study](oil-sag-study.md) explores explicit
gravity-driven yield-limited transport in a closed homogeneous scratch
strip, with fixed stock, original receiver capacity and exact conserved
virtual unit receipts. It never applies a flow, timer or settings change
to the painting.
The [Ground uptake study](ground-uptake-study.md) compares two finite
porous-ground trials using constant-coefficient capillary transport and
explicit retained liquid versus original fixed surface stock. It is a
virtual prepared-ground thought experiment, not a physical calibration,
real pigment migration or a live paint setting.
The [Thixotropy study](thixotropy-study.md) isolates reversible shear-driven
structure breakdown and rest recovery from irreversible curing. An explicit
manual hold or separate matched up/down staircase produces bounded virtual
viscosity and stress-history receipts. No brush or chemical state changes.
The separate [Existing channel crack energy comparison](channel-crack-energy-study.md)
compares normalized steady-state elastic driving energy and declared
fracture resistance for an already long, isolated ideal channel. It
contains no flaw nucleation, crack growth engine or artwork changes.
The separate [Pigment cluster population worksheet](pigment-population-study.md)
compares prescribed equal-size mergers and binary splits while conserving
exact primary-particle stock. It does not infer real paint kinetics,
particle diameters, viscosity or optical response.
The [Evaporation counterflow ledger](evaporation-counterflow-study.md)
compares depth-dependent nonvolatile tracer transport at identical
net volume replenishment with a prescribed, fully closed four-face
loop. It predicts neither a Marangoni velocity nor a final ring deposit.
[Contact-line geometry](contact-line-geometry-study.md) compares three
idealized spherical-cap profiles at equal prescribed volume, including a
single declared pinned-to-receding switch. It does not compute drying
time, wetting forces, flow or final pigment deposition.
[Through-thickness curl](through-thickness-curl-study.md) compares
matched half-average preferred-strain profiles in a homogeneous
small-slope beam, both free to bend and held flat. The exact moment,
elastic mismatch and energy ledger does not infer real paper curl or
moisture transport.
[Finite-rate tension and relaxation](finite-ramp-relaxation-study.md)
contrasts two finite tensile ramps to the same small strain and the
same hold in a hypothetical one-mode standard linear solid. Its
mechanical-energy ledger separates ramp work, storage and dissipative
loss without inferring actual paint properties or curing time.
[Elastic wrinkle onset](elastic-wrinkle-onset-study.md) compares the
infinitesimal sinusoidal stability of two thin stiff films on ideal
elastic half-spaces. An exact onset classification and neutral-edge
wavelength interval do not infer physical wrinkles, growth or paint
curing and transport.
[Cylindrical pore entry and history](capillary-pore-hysteresis-study.md)
compares exact advancing/receding pressure thresholds and three
paths to the same pressure, with cylinder-volume weighted liquid
fractions and explicit marginal endpoints. It does not simulate
actual paper absorption, flow or trapping.
[Finite-column sediment equilibrium](sediment-diffusion-equilibrium-study.md)
contrasts two dilute noninteracting sphere populations under a
declared signed thermal buoyancy bias, with exact dilution admission
and normalized integrated volume fractions. It does not infer actual
sedimentation time, pigment deposition or granulation.
[Rayleigh particle scattering](rayleigh-particle-scattering-study.md)
compares leading-order scattering by isolated hypothetical lossless
dielectric nanospheres, with exact external/internal size admission
and separate per-sphere and equal-volume population coefficients.
No pigment reflectance or material colour is inferred.
[Harmonic thin-film leveling](harmonic-thin-film-leveling-study.md)
uses an analytical small-amplitude periodic Newtonian film comparison
of capillary fourth-power and stabilizing normal-gravity second-power
mode decay. It keeps mean height exactly fixed and reports separate
mechanical excess energy, without actual drying time or paint flow.
[Anisotropic moisture restraint](anisotropic-moisture-restraint-study.md)
compares a prescribed uniform moisture change in four flat aligned
normal-plane-stress restraint conditions. Reciprocal normal compliance
and exact small-strain bounds are admitted independently; no actual
uptake, material response or buckling is inferred.

**Paper / Tooth** uses independent bounded height, absorption and axial fiber
fields. It can import explicitly declared numeric maps, or read the actual
active native paper height and current Paint brush stamp without changing them.
Pressure comparisons are a separate controlled static contact/coverage model
with explicit absorbed/surface bookkeeping. A photograph is not treated as
measured absorption or fiber orientation, and the illustrative swatch does not
simulate physical paint deposition. See [Paper / Tooth Studio](paper-tooth-studio.md).
