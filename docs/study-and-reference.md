# Scientific Atelier: image, reference and surface study

The Atelier is a way to examine an actual source without making another mark. The independent study panels share defined source snapshots, coordinates and encodings. Start with scale, values and regions; proceed to planar registration, native paper geometry, texture orientation or environment lighting according to the question. The numerical receipts document the source, not a calibration of a physical instrument.

Choose a source appropriate to the task: use the admitted canvas snapshot for composition and value studies, a matching reference image for planar registration, and the selected unlit texture for material colour. A rendered highlight is not a normal-map measurement, just as a photograph is not a measurement of surface tooth.

## In this chapter

- [Scientific Atelier](#scientific-atelier)
- [One exact base Oklab traversal](#scientific-base-lab-traversal)
- [Paper / Tooth Studio](#paper-tooth-studio)
- [Environment value compass](#environment-value-compass)
- [Selected normal-map orientation](#normal-map-orientation)

<a name="scientific-atelier"></a>

## Scientific Atelier

Open **Canvas Actions → View study → Scientific Atelier** on the desktop. Choose a canvas snapshot, reference image or supported unlit albedo source. Image analysis and comparison tabs operate on bounded snapshots, independent of the brush, original pixels, layers and undo history. They do not process an arbitrary full-resolution native pixel grid. The separate [Wet Material](oil-painting.md#wet-material) and [full-spectrum chronological material](oil-painting.md#spectral-chronological-material) controls admit native painting owners; modifying retained material requires a deliberate action.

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
see [Optical studies](colour-and-appearance.md#optical-studies). The Munsell Study Path composer uses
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

<a name="scientific-atelier--additional-scientific-studies"></a>

### Additional scientific studies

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
The optional [Angular reflection and ideal polarization study](pigment-and-optical-models.md#oil-angular-interface-polarization)
uses the same declared clear-interface indices while keeping its lossless
angular boundary and hypothetical escaped-return/analyzer model distinct
from the normal-incidence backing comparison and actual material optics.
Its separate [Oil sag · incline study](film-flow-and-drying.md#oil-sag-study) explores explicit
gravity-driven yield-limited transport in a closed homogeneous scratch
strip, with fixed stock, original receiver capacity and exact conserved
virtual unit receipts. It never applies a flow, timer or settings change
to the painting.
The [Ground uptake study](film-flow-and-drying.md#ground-uptake-study) compares two finite
porous-ground trials using constant-coefficient capillary transport and
explicit retained liquid versus original fixed surface stock. It is a
virtual prepared-ground thought experiment, not a physical calibration,
real pigment migration or a live paint setting.
The [Thixotropy study](film-flow-and-drying.md#thixotropy-study) isolates reversible shear-driven
structure breakdown and rest recovery from irreversible curing. An explicit
manual hold or separate matched up/down staircase produces bounded virtual
viscosity and stress-history receipts. No brush or chemical state changes.
The separate [Existing channel crack energy comparison](film-mechanics.md#channel-crack-energy-study)
compares normalized steady-state elastic driving energy and declared
fracture resistance for an already long, isolated ideal channel. It
contains no flaw nucleation, crack growth engine or artwork changes.
The separate [Pigment cluster population worksheet](film-flow-and-drying.md#pigment-population-study)
compares prescribed equal-size mergers and binary splits while conserving
exact primary-particle stock. It does not infer real paint kinetics,
particle diameters, viscosity or optical response.
The [Evaporation counterflow ledger](film-flow-and-drying.md#evaporation-counterflow-study)
compares depth-dependent nonvolatile tracer transport at identical
net volume replenishment with a prescribed, fully closed four-face
loop. It predicts neither a Marangoni velocity nor a final ring deposit.
[Contact-line geometry](film-flow-and-drying.md#contact-line-geometry-study) compares three
idealized spherical-cap profiles at equal prescribed volume, including a
single declared pinned-to-receding switch. It does not compute drying
time, wetting forces, flow or final pigment deposition.
[Through-thickness curl](film-mechanics.md#through-thickness-curl-study) compares
matched half-average preferred-strain profiles in a homogeneous
small-slope beam, both free to bend and held flat. The exact moment,
elastic mismatch and energy ledger does not infer real paper curl or
moisture transport.
[Finite-rate tension and relaxation](film-mechanics.md#finite-ramp-relaxation-study)
contrasts two finite tensile ramps to the same small strain and the
same hold in a hypothetical one-mode standard linear solid. Its
mechanical-energy ledger separates ramp work, storage and dissipative
loss without inferring actual paint properties or curing time.
[Elastic wrinkle onset](film-mechanics.md#elastic-wrinkle-onset-study) compares the
infinitesimal sinusoidal stability of two thin stiff films on ideal
elastic half-spaces. An exact onset classification and neutral-edge
wavelength interval do not infer physical wrinkles, growth or paint
curing and transport.
[Cylindrical pore entry and history](film-flow-and-drying.md#capillary-pore-hysteresis-study)
compares exact advancing/receding pressure thresholds and three
paths to the same pressure, with cylinder-volume weighted liquid
fractions and explicit marginal endpoints. It does not simulate
actual paper absorption, flow or trapping.
[Finite-column sediment equilibrium](film-flow-and-drying.md#sediment-diffusion-equilibrium-study)
contrasts two dilute noninteracting sphere populations under a
declared signed thermal buoyancy bias, with exact dilution admission
and normalized integrated volume fractions. It does not infer actual
sedimentation time, pigment deposition or granulation.
[Rayleigh particle scattering](pigment-and-optical-models.md#rayleigh-particle-scattering-study)
compares leading-order scattering by isolated hypothetical lossless
dielectric nanospheres, with exact external/internal size admission
and separate per-sphere and equal-volume population coefficients.
No pigment reflectance or material colour is inferred.
[Harmonic thin-film leveling](film-flow-and-drying.md#harmonic-thin-film-leveling-study)
uses an analytical small-amplitude periodic Newtonian film comparison
of capillary fourth-power and stabilizing normal-gravity second-power
mode decay. It keeps mean height exactly fixed and reports separate
mechanical excess energy, without actual drying time or paint flow.
[Anisotropic moisture restraint](film-mechanics.md#anisotropic-moisture-restraint-study)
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
simulate physical paint deposition. See [Paper / Tooth Studio](#paper-tooth-studio).

<a name="scientific-base-lab-traversal"></a>

## One exact base Oklab traversal

Follow the shared base-grid Oklab traversal and its exact-reuse verification.

Scientific Analysis already computes full D65 linear-sRGB Oklab at every
base-grid node for chromatic edges. Its complete report and exact region
summary formerly converted each admitted source colour again while
accumulating the coverage-weighted mean. Those are identical RGB values
from the same immutable Node, including alpha weighting and explicit
linear neutral compositing where selected.

The coverage-weighted mean now accumulates during the existing base-grid
edge-value traversal. The iteration order, f64 product and addition,
f32 report conversion, alpha policy and source/ROI admission are unchanged.
Later pyramid levels still compute their own exact linear-RGB aggregates
and Oklab edge values, and never contribute to this base mean. Histograms,
exact luminance ranks, bands, all native swatch ranking and perceptual
medoid selection keep their original behavior.

No additional storage, colour cache, precision reduction, source-pixel
sampling, monitor calibration or material inference is introduced. The
maximum 512² opaque source avoids 262,144 duplicate transforms in either
report or summary (three cube roots per transform). Empty and malformed
sources retain the same errors; no output or artwork is modified.

The test-only former path exercises the full exact report and summary and
compares all emitted float bits, integer counts, bands, level maps and
admission errors. A separate opt-in full-size same-artifact benchmark
alternates both routes and prints local test runtime medians without a
speed assertion. The operation counts describe actual transform calls in
the test artifact, not measured device or production latency.

Source basis: [Ottosson's original Oklab definition and linear sRGB
transform](https://bottosson.github.io/posts/oklab/). The application uses
its existing coefficients and arithmetic. [Rust f64::cbrt](https://doc.rust-lang.org/std/primitive.f64.html#method.cbrt)
does not promise cross-platform binary identity, so the bitwise fixture
compares the two paths in the same native artifact rather than claiming
a platform-independent floating-point proof.

<a name="paper-tooth-studio"></a>

## Paper / Tooth Studio

Compare independent height, sizing and fibre-axis fields with the bounded 128 × 128 paper study.

Open **Scientific Atelier → Paper / Tooth**. This is a separate, read-only, fixed 128 × 128 study, not a new painting mode or a modification of the existing Paper plugin.

<a name="paper-tooth-studio--independent-numerical-sources"></a>

### Independent numerical sources

- **Support height** is a normalized artistic surface code. Its value 0 denotes the study's lower relief and 255 upper relief, not micrometers. Capture the actual current Paper plugin to take its real 256 × 256 height tile as exact 2 × 2 area averages. The original tile SHA-256, picture-derived vs generated/stock origin, actual strength/scale/depth/tooth and backing/profile label remain available as snapshot provenance.
- **Absorption / sizing** is an independently authored hypothetical intake coefficient, not calculated from height, color, pore size or a photograph. **Axial fibers** encode a separately declared axis: 0 is horizontal, 128 is vertical, and 255 approaches horizontal from the other side (one period represents 180 degrees). Displayed line glyphs read those exact axis codes.
- All four presets are original fixed synthetic examples, not measurements or claims about named real papers. Each rectangular scalar field can be replaced separately by an explicitly declared, opaque 8-bit grayscale or equal-RGB 128 × 128 still PNG, up to 2 MiB. No rescaling, alpha flattening, automatic luminance conversion, profile interpretation, or inferred porosity/fiber is performed. Original file SHA-256 and actual scalar-sample SHA-256 are retained; the file path and bytes are not kept with the artwork. Replacing the height does not change other maps or the backing.
- The optional backing is separate from support/sizing, and the paint color is a separate snapshot. These RGB code numbers are interpreted as sRGB for the study, not calibrated pigment or ICC canvas appearances.

<a name="paper-tooth-studio--static-controlled-swatches"></a>

### Static controlled swatches

Capture the actual current Paint tool's native stamp coverage at 128 × 128 using the same CPU stamp preview machinery as the app, with real brush identity, current stored RGB, opacity and manual pressure slider. Synthetic circle is the explicit fallback. The sample is a fixed footprint, not a full stroke, moving grain, actual physical size, or wet paint.

For each equal cell the local byte ledger is:

1. Offered from actual stamp coverage × nominated pressure × coverage.
2. Contact after the independently selected normalized height-contact gate. More nominal pressure reaches into more hollows; full pressure releases the height gate. Tooth influence 0 ignores height.
3. Directional delivery after a bounded axial cos² alignment modifier. At fiber influence 0, changing axes has no effect.
4. Delivered is split by the independent absorption index and sizing influence, so delivered = absorbed + surface exactly. Both are abstract byte units, not actual water, pigment, conserved physical mass or deposition into the canvas.

Pressure A and B compare the same footprint/maps/coverage and settings. A surface image is an illustrative linear-light RGB display composite over the chosen opaque backing. Contact, delivered and absorption masks are alternate views of the same calculation. Exact totals remain visible. No lateral transport, drying, capillary model, measured topography or live painting-engine change is performed. The actual paper plugin/brush are read only when explicitly captured; all other values are session study state.

The distinction between support, sizing/ground and paint motivates independent fields. See existing computational appearance audit W01/W02. Research context: [Curtis et al., Computer-Generated Watercolor (SIGGRAPH 1997)](https://grail.cs.washington.edu/projects/watercolor/) and [Chu and Tai, MoXi (ACM TOG 2005)](https://dl.acm.org/doi/10.1145/1073204.1073221) demonstrate separate, real media transport approaches; this static contact exercise is deliberately not either simulation.

Storage: exactly three 128² scalar maps, one 128² stamp, two fixed 128² four-channel response buffers and bounded reusable map/swatch textures. Imports check size, header, decoder allocation, dimensions, channel equality and opacity before replacing a field. No arbitrary document-sized allocation or background artwork read is triggered by this tab.

<a name="paper-tooth-studio--surface-islands-equal-area-different-spatial-structure"></a>

### Surface islands: equal area, different spatial structure

Opt into **Explore surface islands (geometric study)** below the existing
brush swatches. This uses the same exact selected 128² height map and
source digest, including a previously captured native paper or explicitly
declared numeric PNG. It is independent of the brush stamp, pressure,
sizing, fiber axes, paint, backing and live Wet Material relief-skimming.
It never changes the selected map or artistic tool.

For each integer cut (c) from 0 through 256, the upper-area count is
`A(c) = sum of [height >= c]` over the 16,384 equal-area cells.
Every tied sample is included; 0 is all upper and 256 none. The graph
is an exact empirical complementary height distribution, rather than an
interpolated curve through arbitrary quantiles. It is shown on the
fixed code x-axis (0–256) and an absolute upper-area y-axis (0–100%).
These source codes are dimensionless, not measured micrometers.

At the chosen cut, the current arrangement is shown beside a synthetic
control which would result from sorting all the same original heights
in ascending row-major order. Its mask can be obtained exactly from the
upper-cell count alone, without sorting or altering the source. The
complete height histogram and every possible cut count are identical.
The spatial allocation need not be: both classes have independently
reported four-neighbor component counts, largest island and exact cell
counts. Unlike pairs along x and y count internal differing adjacent
codes in the binary mask; diagonals and tile-boundary wrapping are
excluded. These are grid descriptors, not physical perimeter, actual
fiber orientation, fractal dimension, connected three-dimensional
porosity, measured roughness parameters, or contact under load.

For example, a half-upper checkerboard and a half-upper horizontal
band have equal above-cut fraction and identical height histogram.
At a cut between the two heights the checkerboard has 8,192 single-cell
upper islands and 8,192 single-cell lower islands, with 16,256 unlike
pairs on each axis. The band has one island of each class and only
128 unlike y pairs. This deliberately isolated comparison helps an
artist reason about broken coverage patterns such as scumbling without
equating area alone with the appearance of real pigment or transfer.

Primary research context:

- Lee, Kim, Lee & Kim (2025), [Fractal Geometry: Surface Characterization
  of Printing Paper](https://doi.org/10.3390/fractalfract9020123),
  full text §1 Figure 1 and §§3.3–3.4. Measured printing-paper work
  distinguishes spatial complexity from simple roughness statistics.
  The present grid metrics are not their fitted fractal estimator.
- Das & Bhattacharya (2008), [Impact of Surface Topography on Print Quality
  in online Coated Folding Box Paperboard](https://ippta.co/wp-content/uploads/2021/01/2008_Issue_4_IPPTA_Articel_07.pdf),
  pp. 127–129, uses measured surface bearing-area curves derived from
  cumulative height distributions in controlled print trials. Our
  numerical count uses no physical height scale, profilometric filter
  or measured functional descriptors from that study.
- Oittinen & Saarelma (1993), [Basic Principles Related to the Influence
  of the Paper Surface in Printing](https://www.imaging.org/common/uploaded%20files/pdfs/Papers/1996/RP-0-66/2177.pdf),
  original annual conference full paper, distinguish initial spatial
  contact from spreading, deposition and splitting, and discuss how the
  size distribution of contacting and noncontacting regions contributes
  to print noise. No ink-transfer equation, pressure/contact force
  relationship or optical calibration is imported here.

This is geometry, not a physical scumble or printing model. It cannot
derive actual porosity, stiffness, wetting or transferred pigment. The
optional calculation performs no new artwork, paper-plugin or GPU
readback. Disabled means no result buffers or calculation. When enabled,
the 257-count curve is cached by exact existing height digest and the
two 128² masks by digest plus cut. Each partition traverses its finite
tile, with at most 16,384 entries in its visited flags and traversal
stack; the two partitions are evaluated sequentially. No whole-artwork
allocation, file, pressure setting, history, pigment or material ledger
is touched. The native controls and existing native stock/picture
capture path have focused exact source fixtures.

<a name="environment-value-compass"></a>

## Environment value compass

Inspect six white matte directions to assess the current environment light rather than a pigment or painted texture.

The Lighting Studio's Environment menu includes an optional, initially
collapsed **Environment value compass**. It examines six virtual white matte
planes facing right, left, up, down, toward and away from the viewer. Use it
to see the diffuse value balance and colour casts supplied by the current
environment before changing lights, texture paint or exposure.

The study borrows the actual applied environment's nine cosine-convolved
spherical-harmonic coefficients, and uses the same axis transform and
nonnegative irradiance evaluator as the model's diffuse environment light.
Studio camera axes are used while the studio is open; otherwise the model's
current camera-relative lighting turn is used. A selected or saved environment
name alone is not enough to establish that a panorama has been applied. While
the replacement waits for its ordinary renderer frame, the study explicitly
reports that it is waiting. It does not force a prefilter, render a picture,
read pixels back or reparse a panorama.

The six samples are relative linear RGB. Y uses the linear sRGB luminance
weights (0.2126, 0.7152, 0.0722). The value bars share the largest of these
six sampled Y values. The illustrative sRGB swatches share one maximum RGB
channel, not independent normalization or a measured display appearance.
Exposure is shown separately, including the six Y values multiplied by its
current setting. Signed opposite-plane contrast is (A−B)/(A+B), with a dark
pair reported as undefined. The six-plane minimum/maximum Y ratio is similarly
undefined at zero light. These six directions do not establish global extrema.

This is a bounded numerical study of the renderer's low-order diffuse
environment approximation, not lux, instrument measurements, a calibrated
monitor, incident radiance at an actual surface, or a complete rendering of
the model. It excludes point lights, gloss, normal and occlusion maps,
surface geometry and pigment. No artwork, model texture, brush, profile,
lighting parameter or undo state is changed by reading the study.

The low-frequency irradiance representation is described by Ravi Ramamoorthi
and Pat Hanrahan, *An Efficient Representation for Irradiance Environment
Maps*, SIGGRAPH 2001, pp. 497–500,
https://graphics.stanford.edu/papers/envmap/ .

<a name="normal-map-orientation"></a>

## Selected normal-map orientation

Analyze the selected retained normal map and distinguish orientation from lit appearance.

Canvas Information → Layers includes a collapsed **Selected normal-map
orientation** study for the current model texture set. Analyze explicitly
reads the retained RGBA8 normal texture associated with that material, not a
detached example normal or an image of the lit model.

The report identifies every retained raw byte by SHA-256, with exact whole-map
texel counts for the renderer's eight neutral-centre zero-direction RGB8
triplets, valid negative-Z directions, and nonopaque/zero alpha. A normal
texture's alpha is not interpreted as coverage by the normal shader. The
report describes the retained data which the renderer reads, not necessarily
the undecoded original image's bytes. Negative-Z orientations are reported,
not declared invalid art.

For angular work, maps through 256 pixels square use every texel. Larger
maps use a deterministic centre of each of 256×256 equal texture-coordinate
strata, so isolated defects may be missed in the angular results (not in the
exact integrity scan or digest). Vectors decode as (2R−255,2G−255,2B−255)/255,
with no display gamma or ICC transform. The eight zero-direction RGB8
triplets are excluded from normalized angles. Reported tilt is degrees from
encoded +Z, and azimuth is divided into eight 45-degree sectors centred on
encoded +U and +V directions. Samples within five degrees of either pole
have no stable azimuth for this study. The pre-normalization vector length
and mean normalized vector are dimensionless. The resultant length
(0–1) summarizes directional agreement, not physical roughness.

The retained byte owner is borrowed under the session lock and analyzed
outside it, with a maximum of 4096² texels and 65,536 angular samples. The
report has a weak identity receipt; replacing the map or selecting another
texture set invalidates the displayed study. Reopening a model does not
carry over an old report even if the bytes match. No continuous scanning,
GPU work, repaint/readback, repair of the map or artwork change is performed.

This is texture-space data analysis; the shader's actual differential
tangent frame, interpolated and filtered samples, transformed world normals,
lighting, UV islands and mesh areas are not measured by it. Unused texture
texels are included, and negative encoded Z is not an inferred normal-map
convention or geometry failure. No displacement height, calibrated material
roughness, or pigment property is inferred.

Background: Jim Blinn, *Simulation of Wrinkled Surfaces*, SIGGRAPH 1978
(https://www.microsoft.com/en-us/research/wp-content/uploads/1978/01/p286-blinn.pdf);
Morten Mikkelsen, *Simulation of Wrinkled Surfaces Revisited*, 2008
(https://page.mi.fu-berlin.de/block/htw-lehre/wise2012_2013/bel_und_rend/skripte/mikkelsen2008.pdf);
Khronos glTF 2.0 linear tangent-space normal texture conventions
(https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html). The diagnostic
uses Menrva's actual shader byte interpretation and its current zero-vector
refusal, not an assumption that every imported file conforms to glTF.

[Documentation home](README.md)
