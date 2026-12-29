# Pigment Lab: absorption, scattering and optical phenomena

Select the optical mechanism before entering data. Diffuse two-flux film arithmetic, specular dielectric boundaries, coherent transparent films, small-particle scattering and fluorescence all admit different assumptions. The finite-layer and inverse worksheets keep mixtures and layer order independent; the other experiments distinguish angles, wavelength, time-gate counts and tone-response data rather than using RGB as measured material. The following references state inputs, numerical outputs, source literature and limits for each comparison.

Diffuse layer arithmetic starts from admitted absorption and scattering coefficients and conservation of energy. The interface and coherence exercises replace neither those coefficients nor the native layer compositor. Fluorescence requires explicit excitation/return assumptions or authored gate counts; ordinary RGB samples cannot provide missing material measurements.

## In this chapter

- [Mass versus volume basis in the same diffuse film](#pigment-concentration-basis-study)
- [Finite spectral backing comparison](#finite-spectral-backing)
- [Hiding contrast versus model thickness](#pigment-hiding-contrast-study)
- [Two-backing inverse resolution study](#pigment-inverse-conditioning)
- [Film Lab — angular reflection and ideal polarization](#oil-angular-interface-polarization)
- [Film Lab — directional brushstroke highlight](#oil-directional-gloss-study)
- [Coherent transparent-film color](#coherent-transparent-film-study)
- [Rayleigh sphere scattering: per sphere versus equal particle volume](#rayleigh-particle-scattering-study)
- [Visible fluorescence: a virtual spectral-power redistribution study](#visible-fluorescence-study)
- [Three equal fluorescence gates: authored lifetime arithmetic](#fluorescence-lifetime-gate-study)
- [Cyanotype characteristic-curve study (detached)](#cyanotype-characteristic-curve-study)

<a name="pigment-concentration-basis-study"></a>

## Mass versus volume basis in the same diffuse film

In **Scientific Atelier → Pigment Lab → Explore mass and volume mixture basis**, compare constituent concentration weights within the same homogeneous finite two-flux film. Select a synthetic control or two distinct admitted compatible coefficient slots. The detached calculation does not fit a calibrated mass-specific model, identify real paint, update the parent mixture, apply colour or bind native material.

<a name="pigment-concentration-basis-study--assumptions-and-arithmetic"></a>

### Assumptions and arithmetic

Declare each mass (m_i) in mg and whole-constituent bulk density (rho_i)
in mg/mL. The nominal ideal additive volume is (m_i/rho_i) mL.
Densities refer to the same prepared material represented by the
constituent's effective K/S, not the isolated dry pigment in a binder.
The worksheet assumes simple additive volume and fixed volume-additive
coefficients, with the same thickness and ideal uniform opaque backing
in both cases.

Compare two conditional calculations:

* **Mass numbers as proxy volume parts:** use the numeric mass ratio
  (m_A:m_B) as an assumption for normalized volume parts in the same K/S
  model. These are not independently mass-calibrated K/S coefficients.
* **Density-converted volume parts:** use the true ratio of nominal
  additive volumes under the declared densities. Reduce the exact integer
  pair (m_A rho_B:m_B rho_A) to its simplest ratio. This avoids roundoff
  of each nominal volume before normalizing. Each cross-product is at
  most 1e9 and is exactly representable as binary64 before Mixture
  normalizes it. Both conditions share existing K/S interpolation,
  finite slab and opaque support model code, not a new optical solver.

Bounds: masses 0–100000 mg, at least one positive; both densities
1–10000 mg/mL. Thickness integer thousandths of the declared length
(virtual length or mm) 0–64000; ideal uniform backing integer
thousandths 0–1000. These are software study limits, not measured
density ranges for artists' paint. Any selected pair requires explicit
same-protocol admission and a current declaration that these are the
whole coefficient constituents and density values associated with the
actual source identities. Missing sources, incorrect protocols, absent
densities and all-zero mass are refused. A replacement with an equivalent
numeric table but different original admitted bytes and any density
change invalidate that declaration. The evaluated source and calculation
are independent of the mutable draft and parent mixture; refuse without
relabeling its previous evaluated result or copied receipt.

When density ratios are equal, both reduced ratios exactly coincide.
With one positive mass the normalized mixtures also coincide. At zero
thickness the backing alone determines return. The comparison evaluates
both with same conditions and displays 81 bands of modeled backed
reflectance, no calibrated RGB approximation or perceptual claim. Copy
retains original admitted slot byte identities (or explicit virtual
example source identity), common protocol, exact mass/density controls,
nominal volume fractions, exact reduced part fractions, input K/S and
both modeled K/S, backed returned fractions, film and backing losses
at all 81 wavelengths.

<a name="pigment-concentration-basis-study--independent-control"></a>

### Independent control

The original authored example uses wavelength-independent K=0 for each
constituent, S=0 (A) and S=3 (B), unit virtual thickness and black ground.
Equal 1000 mg masses with declared densities 1000 and 2000 mg/mL
give 1 and 0.5 mL, hence exact volume parts 2:1. The unconverted mass
numbers instead give equal proxy parts 1:1. The effective scattering
values are 1 and 1.5 respectively. For a lossless scattering layer with
thickness d over ideal black, independent two-flux algebra gives
(R = S d / (1+S d)). Thus the density-converted model returns 1/2,
mass proxy returns 3/5, and film loss is zero for both.
Interchanging the densities gives converted parts 1:2 and R=2/3.
Equal density produces coincident model curves and a single nonzero
mass yields a pure constituent for either basis. No physical pigment
or measured specimen is designated by this example.

<a name="pigment-concentration-basis-study--research-scope"></a>

### Research scope

[Dichter (2023), Kubelka–Munk model of full-gamut oil colour mixing,
pp. 70–78, especially "Specifying concentration" p. 75](https://doi.org/10.82019/JAIC.3207)
analyzes opaque mixtures of five commercial oil paints, explicitly
comparing paint mass, estimated paint volume, pigment mass and pigment
volume proxies with separate fitted K/S for each. In that experiment,
accounting for estimated density and oil-absorption did not yield a
significant benefit. Its inference is specific to the experiment and
uncertain formulations, not proof that mass and volume are generally
interchangeable. We neither reproduce its sample data nor refit that
calibration. This worksheet asks what one declared volume-basis model
does under two different weights. [Kirchner et al. (2018), Reconstruction
of Van Gogh's palette](https://doi.org/10.1186/s40494-018-0181-6) illustrates
actual prepared optical measurements and calibrations needed for a
physical painting study. [Yang and Kruse (2004), Revised Kubelka–Munk
theory, I](https://doi.org/10.1364/JOSAA.21.001933) explains limitations
of linear coefficient additivity in other composite systems. Real paint
is affected by formulation, pigment loading, dispersion, oil absorption,
interactions, packing, density measurement and calibration basis; this
study cannot infer them or rank proxy accuracy without independent
compatible measurements.

<a name="pigment-concentration-basis-study--qualification"></a>

### Qualification

Core `gravimetric_volume_basis_exact_fractions_and_shared_film`,
`gravimetric_volume_basis_exact_range_and_incompatible_controls`.
Desktop `native_mass_volume_basis_curves_exact_copy_and_refused_density`
and `native_mass_volume_basis_exact_source_declaration_and_replacement`
use actual egui curves, AccessKit inputs, native button events and
clipboard outputs, exact source-byte change and renewed declaration.
The parent opt-in fixture checks the ordinary main mixture remains
unchanged. The independent Fraction oracle is separate source-only
evidence; native execution is a separate qualification stage.

<a name="finite-spectral-backing"></a>

## Finite spectral backing comparison

Compare ordered finite optical films over explicit backing choices without volume-mixing the layers.

**Scientific Atelier → Pigment Lab → Finite spectral backing layers.**
Select two admitted K/S source slots and their separate thicknesses (0–64 of
the declared length unit). They remain optical layers, never volume-mixed.
The same slot can serve both layers to study a split film. Reverse order
swaps the source and thickness pairs. The selected opaque support above may
be an ideal scalar or an admitted exact 81-band reflectance table. The
comparison also uses an independent mathematical ideal white support, not
a model of a particular white pigment. Both layer sources use the current
admitted protocol. The core additionally allows separate formulation/method
labels when origin and length units agree; this does not certify physical
compatibility.

Calculate explicitly. For each of 81 bands compare:

- The finite upper and finite lower film over the chosen opaque support.
- The same films over ideal white (rho=1), with support loss exactly zero.
- Upper film alone on the chosen support (the original opaque-backing case).
- The same finite upper film over an analytical semi-infinite lower film:
  R∞=S/(K+S+√(K(K+2S))). If both coefficients vanish, this optical hiding
  limit is undefined at that band, not black, white or a fabricated value.
  For pure absorption the lower limit is black; for pure scattering it is
  perfect diffuse reflection. Finite thickness capped at 64 is not the
  infinite limit, especially for weakly scattering or purely scattering
  layers. The original support receives no flux in the nonempty infinite
  limit; its would-be loss is assigned to absorption in the lower medium.

The isolated K/S film calculator is exactly the existing Pigment Lab
homogeneous diffuse two-flux routine. The multiple return and per-layer
absorption use the existing Wet Strata reciprocal passive trace (no second
solver). For a lower film r_l,t_l above opaque support g, the effective
backing returned to the upper film is b=r_l+t_l²g/(1−r_l g), with the
closed perfect-return cavity limit handled by the shared trace. The upper
film then returns r_u+t_u²b/(1−r_u b), but both layers receive their own
down/up fluxes for separate absorption. Unlike treating the lower material
as a fixed opaque swatch, the true support contributes after transmission.
All four returned/upper-loss/lower-loss/support-loss shares per band close
to unit incident energy; a passive/balance refusal publishes no result.

The graph and chosen-band ledger show the actual spectral comparisons,
isolated R/T, effective lower return, support influence and finite-to-infinite
difference. Missing infinite bands stay missing and break the curve.
Differences are unweighted reflectance fractions, not CIE color differences,
luminance or uncertainty. The full 81-row receipt preserves both exact
coefficient spectra, source protocol/identity (including CSV SHA-256 or
authored virtual profile), support receipt, thicknesses and four energy
budgets.

Example (original numerical model, not measured paint): upper K=.1, S=.9,
d=.2; lower K=.8, S=1.7, d=.1. Support .1 returns approximately .290296
(upper loss .023140, lower loss .070907, support loss .615657), while ideal
white returns .824516. The infinite lower returns .437191 with the finite
upper film. At lower thickness 64 this absorbing example converges
numerically to that limit; a pure scattering lower K=0,S=1 at thickness 64
on support .1 still differs by approximately .014612 in reflected fraction.
Reversing the finite layers changes the return to .275560.

The report owns frozen clones of the two admitted source slots and the exact
selected support; a changed source CSV (even when its coefficients are
numerically identical), applied protocol, missing source or support makes it
visibly stale and prevents treating it as a current result. The current input
controls/support are labelled for the next comparison. Beneath the stale
warning (or the current-result notice), the evaluated inputs show the actual
frozen upper/lower slot numbers, thicknesses, source/protocol identities,
CSV digests or virtual source references, and the actual evaluated support
receipt and condition. Thus an equal-valued same-name replacement or a
different declared support setup cannot relabel the plotted old result.
Refused imports do not replace a previously admitted support. Stale reports
remain copyable with the original unchanged exact receipt; explicit
recalculation is required.
Changing the child source selections/order/thickness expires the local
report. No GPU read, current canvas access, material mutation, palette
preparation, CIE input change, brush preview or undo action is involved.
The separate [Wet Strata Study](oil-painting.md#wet-strata-study) starts from an actual
captured retained spectral material cell and remains unchanged. The separate
[Coherent transparent-film color study](#coherent-transparent-film-study)
uses ideal smooth dielectric interfaces with optical phase instead of
diffuse K/S and does not alter this layered material comparison.

Primary research: [Kubelka (1948), finite diffuse two-flux
theory](https://doi.org/10.1364/JOSA.38.000448);
[Kubelka (1954), nonhomogeneous layers](https://doi.org/10.1364/JOSA.44.000330);
[Hébert, Hersch and Becker (2007), layered optical
composition](https://doi.org/10.1364/JOSAA.24.002628);
[Van Gogh paint reconstruction and optical parameters
(2018)](https://doi.org/10.1186/s40494-018-0181-6). Layer-interface reflections,
directionality, Fresnel, roughness, wet/dry changes, realistic glaze
interfaces, nonuniform films and coefficients depending on particle packing,
binder or chemical state are not inferred or simulated here. This is a
detached reduced-order numerical study, not measured/calibrated physical
paint or a reconstruction of any painting.

<a name="pigment-hiding-contrast-study"></a>

## Hiding contrast versus model thickness

Open **Scientific Atelier → Pigment Lab → Explore 98% hiding contrast (model thickness)** to compare the numerical threshold over two uniform opaque supports. This is neither a photometric measurement nor a physical spreading rate, compliance test or estimate of an individual observer’s visibility.

<a name="pigment-hiding-contrast-study--historical-criterion-and-model-domain"></a>

### Historical criterion and model domain

[H. D. Bruce, A photometric method for measuring the hiding power of
paints, Bureau of Standards Technologic Paper 306 (1926), pp. 173–185,
especially p. 177](https://nvlpubs.nist.gov/nistpubs/nbstechnologic/nbstechnologicpaperT306.pdf)
measured actual prepared dry films over contrasting glass supports and
selected a 98% brightness contrast criterion for the purpose of that
experiment. We adopt that numeric contrast target only, not the
measurement method, equipment, specimen preparation, spreading-rate
conversion, human-visibility assertion or later standards.

Use an ideal homogeneous passive finite two-flux film with common K/S
and thickness over dark and light uniform opaque supports. Write
(C=R_d/R_l) for uniform wavelength-independent return; for the verified
spectral mode use sampled diffuse (Y_d/Y_l) from exact admitted original
CIE D65 and 1931 2-degree tables, both relative to the same diffuser
white (Yw=100). The actual model calls the existing slab/backing kernel
and relative-response calculation. One isolated slab per band supplies
both backing returns; no independent or approximate solver.

* **Exact uniform nonabsorbing scattering control.** Authored K=0 in
  every band and S as an integer per 1024 virtual inverse length,
  range 0–64. All bands return the same fraction, independent of any
  normalized positive spectral weighting; display return ×100 without
  calling it measured CIE Y. Both supports are authored fractions.
  For x=Sd, support reflectance g, the existing conservative slab
  implies (R_g=(g+x(1-g))/(1+x(1-g))). Thus
  (1-C=(g_l-g_d)/[(1+x(1-g_d))(g_l+x(1-g_l))]).
  The positive denominator is nondecreasing; the ratio is monotone.
  With integer thickness/1000, S/1024 and support fractions/1000,
  the return fractions and contrast are exact rational count products;
  threshold membership compares integer 50*numerator to 49*denominator,
  not decimal percent, with checked domain bounds well within u128.
* **Current evaluated positive-volume spectral mixture.** The darker
  support must be ideal black (0), brighter support positive; no
  fallback to synthetic matching functions/illuminant. For each band,
  isolated slab reflectance r is nondecreasing: the ordinary two-flux
  thickness derivative is r'=S−2(K+S)r+Sr²; it tends toward the passive
  stable smaller root. The extra return over support g is
  (g t²/(1-rg)); using t'/t=−(K+S)+Sr, its logarithmic derivative
  times (1−rg) is −2K−S(1−r)(2−g(1+r)) ≤0, away from zero/limit cases.
  Thus the black numerator increases and the extra supported term
  decreases; summing with nonnegative common Y weights preserves
  that relationship. Their ratio is nondecreasing when the brighter
  return is positive. A nonblack spectral dark support is explicitly
  refused for this threshold search, rather than assuming an unproven
  global monotonic domain. The 49/50 predicate compares represented
  binary64 Y significands multiplied by 50 and 49 with aligned binary
  exponent, so a rounded display ratio cannot pass. This is an exact
  comparison of *numerical model output*, not a proof of physical
  precision. Undefined, nonfinite, unordered or nonpositive bright
  output refuses. Evaluated threshold-order contradictions refuse.

All support selectors use integer thousandths with 0≤dark<light≤1.
The uncoated contrast must be below 98% (already-similar backings are
not a hiding discrimination). The maximum modeled thickness is an
integer thousandths of length from 1 to 64000 (≤64 virtual lengths
or mm according to the admitted protocol). Compute the first meeting
grid value by monotone binary bracket and report adjacent below/meeting
grid depths; no claim of an exact continuous physical threshold. If
the cap fails, report **not reached within the model cap**, no
extrapolation. The displayed graph separately samples up to 129 depth
positions; all numerical membership uses the unrounded predicate,
not that graph or a rounded percent. Identical evaluation depths
reuse one immutable result inside the explicit comparison.

<a name="pigment-hiding-contrast-study--discriminating-synthetic-examples"></a>

### Discriminating synthetic examples

* S=2, K=0, dark=0, light=1 gives contrast x/(1+x), threshold
  x=49, depth=24.5. The exact model grid bracket is 24.499–24.500
  and the meeting ratio is exactly 49/50.
* Dark=0.2, light=0.8 gives C=1−15/(4x²+21x+20); the threshold
  optical depth is 11.136926645640864. S=89/512 and cap=64 gives
  C=0.9799649386426246 (97.99649386426246%). Despite a rounded display
  of 98.0%, the target is **not reached**. S=3/16 instead reaches
  the threshold at depth about 59.39694211008461 and the exact
  model grid bracket is 59.396–59.397.
* Equal supports or already-similar uncoated supports are refused.
  Zero scattering produces unchanged supports and no hiding threshold
  in this pure-scattering control. A source-backed very absorbing
  zero-scattering film may have zero *represented* lighter return;
  that is refused, not declared hiding.

<a name="pigment-hiding-contrast-study--custody-and-use"></a>

### Custody and use

The chart overlays normalized darker return and lighter return plus
the contrast ratio on a common 0–1 vertical axis; the 98% line belongs
only to the contrast ratio. The calculated result freezes the exact
selected source mode, current mixture and its positive-volume slot
receipts, original verified light and observer receipts (spectral mode),
all virtual controls and the threshold bracket. Changing the parent
mixture or a draft cannot silently relabel or rebuild it; explicit
successful Evaluate updates it. Copy emits unrounded modeled values,
exact uniform rational fractions or the numerical Y membership
predicate, and all source metadata. This worksheet never applies a
brush color or prepares material, and its numerical results do not
calibrate measured sample geometry, physical film thickness, actual
pigments, fluorescence, gloss, surface texture, drying or visibility.

Core selectors: `hiding_contrast_exact_uniform_boundary_and_unreachable_rounded`,
`hiding_contrast_exact_binary_boundary_and_undefined_return`. Native
`native_hiding_contrast_actual_curves_exact_cap_and_refused_draft`
checks actual 129-point egui paths, AccessKit inputs and real copy
for reached/unreached/rounded-boundary and refused recovery.
The parent route and original-CIE ignored positive/negative source
fixtures exercise the independent mixture and frozen source owners.
Standalone Fraction/Decimal oracle is separate from native qualification.

<a name="pigment-inverse-conditioning"></a>

## Two-backing inverse resolution study

Expand **Scientific Atelier → Pigment Lab → Two-backing inverse conditioning** to compare the numerical resolution of the coefficient inverse. The collapsed worksheet neither calculates a brush colour nor installs material in a pigment slot or artwork. Parent K/S mixture, immutable recipe, CIE reference and apply-colour actions remain independent.

Use the original authored examples or import a local UTF-8 CSV (64 KiB max):
`wavelength_nm,dark_ground,light_ground,film_over_dark,film_over_light`.
Exactly 81 ascending rows, 380–780 nm every 5 nm, finite fractions in [0,1].
The two film readings must represent one uniform thickness, preparation and
measurement setup, over the two independently known opaque backings. Declare
positive thickness and units, and a reading resolution step q (0, or 1e-9
through 0.1 in absolute reflectance fraction). The authored examples generate
both film readings with the existing forward model, then round each to q;
imported readings are not rounded or modified. Explicitly confirm the common
thickness, exact backs and reading-resolution assumptions before evaluating any
local table; changing these assumptions requires renewed confirmation. A failed
import retains the prior admitted data and result. The admitted-source view
identifies original CSV byte count and SHA-256, calculated after strict
admission. The evaluated view and **Copy full inverse diagnostic** preserve
the exact evaluated source, original UTF-8 CSV header, row count/grid and
declared units with all 81 per-band receipts. Same basename and identical
parsed values do not erase distinct original byte identity (for example,
different decimal spelling or line endings). A successful replacement
expires the old report and confirmation; a failed admission changes neither.
The digest identifies original input bytes, not a retained original file,
hardware verification, a physical pigment, or metrological provenance.
Authored model reports retain their actual source parameters and virtual
units rather than claiming a CSV origin.

Hold thickness and both backing fractions exact. For each observed film
reading y_i admit the independent interval [y_i−q/2, y_i+q/2] intersected with
[0,1]. This is a declared quantization/sensitivity experiment, not an estimate
of device errors. Zero q treats the recorded fractions as exact. The original
strict point fit and its refusal reasons stay separate: a conditional interval
does not override the backing-contrast (0.05), transmission (1e-6), coefficient
or forward consistency guards.

For homogeneous diffuse film reflectance r, transmission t and exact backing
g_i, y_i = r + t²g_i/(1−rg_i). With Δg=g_1−g_0>0, r =
(g_1 y_0−g_0 y_1)/(Δg−g_0 g_1(y_1−y_0)). On a rectangle with positive
denominator the derivatives in the two readings have opposite signs
(nonnegative in y_0, nonpositive in y_1), giving opposing-corner extrema.
Enclose t²=(y_1−y_0)(1−rg_0)(1−rg_1)/Δg with independent interval factors and
intersect necessary passive constraints 0≤r,t≤1 and r+t≤1. Identical backings
cannot identify both coefficients; contradictory equal-backing readings and
other certainly incompatible intervals are refused. Reversed backing order and
numerically unresolved denominator are separate. If a reliable positive
transmission lower bound cannot be established at the existing guard, report
no separate finite coefficient interval; an opaque-limit reading is compatible
with arbitrarily weak transmission without resolving the optical scale.

With x=d√(K(K+2S)), u=sinh²(x/2)=((1−t)²−r²)/(4t),
F=x/sinh(x)=asinh(√u)/√(u(1+u)) (F(0)=1). F decreases monotonically in
nonnegative u. Then Kd=((1−r)²−t²)F/(2t) and Sd=(r/t)F. Propagate
nonnegative componentwise bounds through these relations; positive lower t
is necessary. Bounds are conservative mathematical relaxations approximated
in floating point, not necessarily tight or jointly attainable; even existence
of a consistent physical point is not implied by a finite rectangle. Basic
arithmetic widens adjacent floats and F adds small numerical slack; libm is not
a certified interval or metrology implementation. Limits of both the exact
model and its interval arithmetic are explicitly separate from measured error.

Illustrative comparison: true virtual K=.8, S=1.7, d=.37, q=.001.
Backings .04/.91 yield K roughly [.7910,.8056], S [1.6867,1.7032];
backings .48/.52 yield K [.6567,.9710], S [1.5473,1.9071] while the strict
point fit declines weak contrast. .4999/.5001 cannot establish a positive
denominator over the full reading rectangle. An optically thick example
(K=200, S=100, d=2) has unresolved lower transmission even on black/white
backings. These are original model controls, not pigment measurement data.

Research: [Kubelka, New Contributions to the Optics of Intensely
Light-Scattering Materials, Part I (1948)](https://doi.org/10.1364/JOSA.38.000448);
[Latour, Elias & Frigerio, Determination of the Absorption and Scattering
Coefficients of Pigments (2009)](https://doi.org/10.1366/000370209788559719)
studied experimental protocols including black/white-backed paint;
[Levinson, Berdahl & Akbari (2005)](https://doi.org/10.1016/j.solmat.2004.11.012)
examined spectrometer-based extraction and interface/illumination assumptions.
Finite two-flux inversion is not general radiative transfer. This study omits
actual film-thickness variability, backing uncertainty, sample heterogeneity,
surface scattering and Fresnel correction, instrument response, covariance,
fluorescence and model discrepancy. It does not identify pigment chemistry
from reflectance or derive K/S from RGB, one opaque reflectance, or a Munsell chip.

<a name="oil-angular-interface-polarization"></a>

## Film Lab — angular reflection and ideal polarization

Within **Scientific Atelier → Film Lab → Clear interface**, expand **Explore angular reflection and ideal polarization**. The optional study shares the normal-incidence example’s two declared refractive indices (1–4) only. Separate controls define angle, incident polarization, analyzer and depolarized return; attenuation, backing, surface colour and body contribution in the original example are not inputs. No pigment, spectral index, thickness, roughness, BRDF, canvas pixels or history are measured or modified.

<a name="oil-angular-interface-polarization--lossless-smooth-boundary"></a>

### Lossless smooth boundary

For a planar boundary between lossless isotropic dielectrics with indices
n₁ and n₂, incidence angle θ is measured from the normal. The study admits
0°–89.9°; a true grazing direction is excluded. The reflected s axis has
electric field perpendicular to the incidence plane, p in that plane.
At non-normal subcritical incidence:

    sin θt = (n₁/n₂) sin θ
    Rs = [(n₁ cos θ − n₂ cos θt)/(n₁ cos θ + n₂ cos θt)]²
    Rp = [(n₂ cos θ − n₁ cos θt)/(n₂ cos θ + n₁ cos θt)]²
    Ts = 1 − Rs, Tp = 1 − Rp

These are **power** fractions, not electric-field amplitudes.
No absorption occurs at this ideal boundary. The two axes have separately
conserved unit incident power; they are not two additional energy sources.
Normal incidence uses exactly the existing scalar boundary F₀ expression.
Matching indices give identically zero reflection, not an arbitrary
Brewster null. For different indices the analytical Brewster angle is
arctan(n₂/n₁); pure p reflects zero at that angle. If n₁>n₂, the critical
angle is arcsin(n₂/n₁). Its tangent limit transmits zero normal power;
above it there is no propagating real refracted direction, and both
reflectances are one. The model does not represent phase retardation or
evanescent fields.

The chart samples 181 fixed incidence angles and evaluates the current
and analytical special directions independently. The exact-angle buttons
use the computed analytical values without rounding to plot samples.
The special critical control is unavailable if it lies beyond 89.9°.
Individual near-critical values are sensitive to floating-point rounding;
the source uses the continuous tangent limit at the rounded critical
boundary. The plot and displayed numerical precision are an educational
comparison, not a sensitivity or accuracy guarantee for physical optics.

<a name="oil-angular-interface-polarization--independent-ideal-analyzer-budget"></a>

### Independent ideal analyzer budget

Choose pure incident s, pure incident p, or equal incoherent s/p incident
power. Let w be the incident s share (1, 0 or 1/2 respectively), and g
the explicitly designated hypothetical already-escaped fraction of the
first-pass transmitted power. No physical reverse-interface propagation,
body scattering, real polarization behavior or material coefficients are
inferred from it.

    S = w Rs, P = (1−w) Rp
    T = 1−S−P
    D = gT, U = T−D
    B = S+P+D, B+U = 1

D is assumed fully depolarized and U is an unreturned residual, not
classified as absorption or rear transmission. T is an intermediate
quantity, not one more final energy contribution. This virtual budget
is independent of the original normal-incidence body's multiple passes
and not a spectral result from Wet Strata.

Two orthogonal ideal linear analyzers at a selected angle α from reflected
s and α+90° have normalized readings

    I(α) = S cos²α + P sin²α + D/2
    I(α+90°) = S sin²α + P cos²α + D/2

Their sum is B. The virtual degree of linear polarization is
|S−P|/B when B>0 and undefined when nothing returns. This incoherent
diagonal intensity exercise does not consider ellipticity, phase,
coherence cross-terms, directional collection efficiency, detector
response, exposure, ambient light or real photo calibration. The
incident s or p cases and their exactly crossed analyzer demonstrate
the ideal separated specular term. For unpolarized incident light,
a crossed-axis choice alone generally cannot remove both reflected
components. It does not automatically isolate actual pigment color.

Example: normalized indices 1 and 1.5 (illustrative only), normal pure s
incidence, g=1/2. The interface reflects 0.04 and first-pass transmission
is 0.96; D=0.48, U=0.48. The two ideal readings are 0.28 and 0.24,
swapping when the analyzer rotates 90°. With equal incoherent s/p
incidence each reading becomes 0.26 under the same virtual return.
No values represent a named oil, pigment or varnish.

<a name="oil-angular-interface-polarization--primary-research-and-exact-limits"></a>

### Primary research and exact limits

The standard smooth-interface equations follow Fresnel boundary
conditions/Snell refraction and conservation of energy. Independent
mathematical reference: University of Tennessee Physics 421,
[Reflection and refraction](https://labs.phys.utk.edu/mbreinig/phys421/modules/m1/reflection.html),
including the equivalent angle-difference expressions and Brewster
condition.

- Grillini et al. (2024), [Relationship between reflectance and degree
  of polarization in the VNIR-SWIR: A case study on art paintings with
  polarimetric reflectance imaging spectroscopy](https://doi.org/10.1371/journal.pone.0303018),
  full primary paper, §2 dichromatic assumption and discussion. Actual
  mockup oil-painting measurements show polarization and reflectance
  depend on wavelength and local geometry; the practical signal is not
  captured by a single plane. The paper motivates the distinction between
  specular and depolarized return, not the chosen illustrative parameters.
- Nayar, Fang & Boult (1997), [Separation of Reflection Components
  Using Color and Polarization](https://cave.cs.columbia.edu/old/publications/pdfs/Nayar_IJCV97.pdf),
  author-hosted primary paper, distinguishes diffuse/specular return and
  uses polarization plus color constraints for real images. This numerical
  study is not that image-separation algorithm and cannot recover a
  pigment image or remove reflections from actual photographs.
- The measured [Practical Total Appearance Imaging of Paintings](https://library.imaging.org/admin/apis/public/api/ist/website/downloadArticle/archiving/9/1/art00036)
  (Berns and Chen, 2012 proceedings) reports a broader painting appearance
  workflow with cross-polarized imaging, normals and reflectance.
  Cross-polarized output and conventional studio appearance are distinct.
  No dataset or instrument parameters are imported by this study.

The separate existing **Directional gloss** tool uses a virtual anisotropic
Ward-shape directional envelope, not these Fresnel coefficients. No
combination of the two is implied, and none of the above changes the
actual painting renderer. The study resets with virtual examples.
Disabled means no angular calculation/cache; the fixed-size curve is
cached only by the two exact declared index values and no artwork
readback or GPU allocation is involved.

Native selectors:
`polarization_boundary_normal_brewster_critical_and_equal_index`,
`polarization_observation_exact_crossed_and_unpolarized_ambiguity`,
`polarization_bounded_profile_reciprocity_and_refusals` and
`native_film_angular_polarization_opt_in_brewster_critical_and_independent_body_budget`.

<a name="oil-directional-gloss-study"></a>

## Film Lab — directional brushstroke highlight

Open **Scientific Atelier → Film Lab → Directional gloss** to compare an illustrative directional reflection. This detached optical experiment is not a gloss-meter reading, a measured brush or pigment profile or a renderer of the current canvas. Oil Curing and Wet Material remain independent.

Adjust the two independent virtual widths along and across a brushstroke,
its axial orientation, and the light and viewer directions. Both directions
point outward from the flat virtual surface; polar angle is measured from
the normal and azimuth counterclockwise from +x, the shared zero reference.
Stroke orientation is axial (180° periodic), while viewing and light
azimuths are 360° periodic. All direction controls use 0.1° steps, polar
angles from 0 to 89.9° (strictly above the tangent plane). The chosen
virtual widths in [0.02,1] are dimensionless parameters, **not measured
RMS roughness values for paint**.

The two comparison cards use the same width pair, light, viewer and
reflectance budget, changing only the stroke axis by 90°. Rotate the
stroke, equalize its widths, turn the viewer's azimuth, or choose the
mirror-aligned viewer. The angular chart sweeps viewer azimuth while holding
viewer polar and all other inputs fixed. Each curve uses the same absolute
H scale from 0 to 1. Its marker is the actual selected tenth-degree
direction, not the nearest or interpolated five-degree sample. The
half-vector slope chart shows the two analytical H=e⁻¹ contours in fixed
surface coordinates; it is not a physical height profile or a brush image.
An actual half-vector slope outside the contour plot is reported, not
clipped to a misleading border.

A separate reflectance ceiling and directional share control the virtual
energy envelope; equalizing both widths cannot change the directional
highlight through a rotation alone. A mirror-aligned viewer reaches
H=1 even for different widths. The lobe width changes angular distribution,
not the normalization of the peak to 1. The source review and numerical
model do not fit these widths to the user's paint or any named physical
material.

<a name="oil-directional-gloss-study--mathematical-definition-and-energy-scope"></a>

### Mathematical definition and energy scope

The anisotropic elliptical Gaussian **shape** comes from Gregory J. Ward,
*Measuring and Modeling Anisotropic Reflection* (1992),
[DOI 10.1145/133994.134078](https://doi.org/10.1145/133994.134078),
[LBL-31698 primary report, pp. 9–10, §4.2 Eq. 5a](https://eta-publications.lbl.gov/sites/default/files/lbl-31698.pdf).
With surface normal n, light L, viewer V, and orthonormal stroke axes xᵗ
(along) and yᵗ (across), the half-vector slope components are
(s_x=(L_x+V_x)/(L_z+V_z)), (s_y=(L_y+V_y)/(L_z+V_z)).
Rotate these into the actual stroke frame to get (s_∥,s_⊥). Equivalently,
these are the tangent of the half-normal angle resolved along and across
the stroke. Set

    q = (s_∥/α_∥)² + (s_⊥/α_⊥)²
    H = exp(−q) ∈ [0,1]

The shape is exactly the elliptical exponential in Ward Eq. 5a; this
implementation deliberately does **not** use the original Ward BRDF
normalizing prefactor or claim its exact diffuse or specular reflectance
coefficients. The later Geisler-Moroder & Dür paper documents problems
with the Ward normalization at grazing angles. We use a simpler,
explicitly conservative **illustrative** reciprocal envelope instead.
Let R∈[0,1] be an upper bound on the modeled reflected fraction, g∈[0,1]
the portion allocated to the directional shape:

    f_virtual(L,V) = R[(1−g) + gH(L,V)] / π
    I_directional = π f_virtual
    I_weighted = I_directional (L·n)

Here I_directional is a bounded virtual coefficient; I_weighted applies the
incident cosine separately, and neither is measured luminance or an
instrument gloss reading. Reciprocity follows from dependence of H on
L+V. Since H≤1, f_virtual≤R/π. Integrating the continuous virtual envelope
over outgoing directions with the projected-solid-angle measure yields
a result at most R, because ∫hemisphere cosθ dω=π. That ceiling is
analytic and independent of the sampling grid. The unused directional
energy need not be zero and is not assigned a physical absorption,
transmission or fluorescence interpretation. This construction does not
include a Fresnel curve, shadowing/masking, multiple scattering, local
height occlusion, polarization, spectral behavior or real-paint fitting.

The optional number labelled **Estimated total fraction** uses a fixed
48 radial midpoint × 144 azimuth projected-disk quadrature (6912 H
evaluations per orientation). Uniform projected disk area corresponds to
cosθ dω/π on the hemisphere. Its bounded mean H is substituted into the
same virtual budget; the exact diffuse contribution is R(1−g), the
estimated directional component is Rg〈H〉, and their estimated sum is
R[(1−g)+g〈H〉]. This is a numerical estimate for the illustrative envelope,
not a calibrated integral. A very narrow or grazing lobe can be
underresolved by this finite rule. The analytical ceiling still holds.
No reported grid timing or accuracy is evidence about an actual paint.

The two axis rotations use integer tenths-degree angle quarters with
shared residual trigonometry and exact sign/permutation operations.
A 90° turn accompanied by swapping α_∥ and α_⊥ yields the same exponent
and highlight; if widths are equal, the isotropic exponent directly
uses the fixed-frame slope norm, independent of orientation. The angular
and contour arrays have fixed sizes. The profile cache owns only the
widths, axial orientation (canonical zero for equal widths), light
direction (canonical azimuth at normal), and viewer polar. Viewer azimuth
and budget edits update current exact samples/readouts without repeating
the hemisphere quadrature. No paint-size allocators, asynchronous jobs,
wall-clock advancement or GPU textures are involved.

<a name="oil-directional-gloss-study--measured-topography-motivation-and-boundaries"></a>

### Measured topography motivation and boundaries

- Ward's report, cited above, fitted an elliptical angular distribution
  to actual goniometric reflectance data for its investigated surfaces.
  Its examples do **not** supply calibrated roughness for these digital
  brushstrokes.
- [Digital Cultural Heritage Preservation in Art Painting: A Surface
  Roughness Approach to the Brush Strokes](https://doi.org/10.3390/s20216269)
  (Sensors 2020, 20:6269), §§3.2.2–3.3, used optical and probe-based surface
  metrology. In the studied painted sample, a spatial directionality
  descriptor changed near a scale of 80 µm: smaller structures appeared
  relatively isotropic and larger structures revealed brush-imposed
  orientation. That is a scale- and specimen-dependent observation,
  not a universal brush threshold or a fitted Ward width.
- Borg et al., [Canvas Painting Analysis Using Spectroscopic Analysis
  and Microcharacterisation Techniques](https://doi.org/10.3390/s22041442)
  (Sensors 2022, 22:1442), §3.3/Fig. 6, measured surface microtopography
  with 3-D optical profilometry. Their test sample's bristle traces
  included elongated ridges and valleys indicating stroke direction.
  Surface topology and measured optical behavior are distinct sources
  of evidence.
- Geisler-Moroder & Dür, [A New Ward BRDF Model with Bounded
  Albedo](https://doi.org/10.1111/j.1467-8659.2010.01735.x) (2010),
  discuss the grazing-angle energy issue in prior Ward models. Our
  conservative teaching envelope is neither their replacement BRDF nor
  a claim of adopting its fitted absolute reflectance.

These primary studies support a directional, scale-aware way to think
about relief and reflection. None warrants choosing measured
α parameters from a screen image or inferring real material, paint
preparation, coating gloss, chemical age, reflectometer units, or
conservation outcomes. All defaults are synthetic teaching parameters.
The global **Reset virtual examples** action resets this virtual page
but preserves the independent user-entered **Specimen bending** page.

<a name="coherent-transparent-film-study"></a>

## Coherent transparent-film color

Open **Scientific Atelier → Pigment Lab → Explore coherent thin-film color (ideal optics)**. Compare two incidence angles for a transparent virtual film between smooth parallel media. Unlike diffuse K/S, finite spectral backing and Wet Strata, this calculation retains phase within each wavelength. The Clear Interface polarization exercise describes one lossless boundary; this model accounts for coherent interaction between two. The worksheet neither identifies pigments nor measures, applies or infers material, light or spectra from RGB; it does not change the brush colour.

<a name="coherent-transparent-film-study--bounded-mathematical-model"></a>

### Bounded mathematical model

Three independently declared, wavelength-independent real refractive
indices (incident medium, film, exit medium) lie in 1–4. The film has
virtual geometric thickness 0–600 nm. Two incidence angles A and B are
relative to the same surface normal, in 0°–80°. This demonstration is
restricted to smoothly parallel isotropic lossless nonmagnetic media,
and strictly real propagating directions with cosine at least 0.05
in **all three media**. That margin is an explicit numerical study
domain, not a physical material threshold. Inputs outside it, including
near-critical, total internal reflection and possible evanescent
tunneling cases, are refused; no approximate reflected-power fallback.
The zero-thickness comparison still uses this same admitted geometry.

Given indices nⱼ and incidence θ₀, Snell's relationship is
nⱼ sinθⱼ = n₀ sinθ₀. Define real tangential-field admittance
qⱼ = nⱼ cosθⱼ for s and qⱼ = nⱼ/cosθⱼ for p. The signed interface
amplitudes (consistent tangential electric-field convention) and single
boundary normal-power transmission are

    a = (q₀ − q₁)/(q₀ + q₁)
    b = (q₁ − q₂)/(q₁ + q₂)
    t₀₁ = 4 q₀ q₁/(q₀ + q₁)²
    t₁₂ = 4 q₁ q₂/(q₁ + q₂)².

For one-way optical phase δ = 2π n₁ d cosθ₁ / λ in vacuum
wavelength λ, the coherent reflection amplitude is the familiar
(a + b exp(2iδ))/(1 + ab exp(2iδ)). Its squared magnitude is evaluated
without subtracting nearly equal reflectance terms:

    Nr = (a+b)² cos²δ + (a−b)² sin²δ
    Nt = t₀₁ t₁₂
    D  = (1+ab)² cos²δ + (1−ab)² sin²δ.

The two nonnegative independent numerators must satisfy Nr+Nt=D
within 2e−12 relative numerical tolerance, with a positive denominator.
The published normalized power fractions are Nr/(Nr+Nt) and Nt/(Nr+Nt).
No loss term, independently clipped reflectance or hidden saturation.
An absent film (d=0) explicitly reduces to the direct incident/exit
boundary; an index-matched interface likewise reduces to a single
boundary. The s/p input options are pure axes; the unpolarized selection
averages their intensities, not coherent electric-field amplitudes.

A separate uniform optical-phase mathematical comparator retains both
interfaces but averages phase (not roughness or actual scattering).
With Ra=a², Rb=b² its numerator pair is

    Nr_avg = Ra t₁₂ + Rb t₀₁
    Nt_avg = t₀₁ t₁₂
    D_avg  = 1−Ra Rb.

This is equivalent to summing the independent reflected and transmitted
ray powers without phase. It is constant with wavelength for the declared
nondispersive indices and independent of thickness, even when the
coherent comparison explicitly has no film. It is not an estimate
of physical phase decoherence or actual optical roughness.

<a name="coherent-transparent-film-study--display-and-artist-use"></a>

### Display and artist use

The absolute plot uses the existing fixed 380–780 nm inclusive,
5 nm, 81-band grid, with coherent A/B and dashed uniform-phase
references. Every single band conserves modeled reflected + transmitted
power. Changing thickness moves interference extrema; changing only
angle can alter their spectral positions/weights. Thin resonances can
fall between samples; this teaching plot is not an adaptive
goniospectrophotometer or a continuous spectral reconstruction.
The reflection and transmission views and s/p selection reuse the
same calculation. The sampled ideal color does not determine actual
pigment coefficients.

Optional numerical swatches use only the Pigment Lab's already
explicitly admitted byte-authenticated original CIE D65 and CIE 1931
2° observer tables. No new network download or arbitrary declared
table can stand in for them. The standard light-weighting and shared
relative perfect-diffuser white integrate both directional power
spectra separately and use the existing D65/sRGB numerical reference,
with gamut warning retained. The raw relative XYZ of reflected and
transmitted components sums to the same sampled white; the corresponding
encoded HEX colors need not sum visually. Directional specular and
transmitted power spectra are not the diffuse reflectance factor of an
object; these swatches are illustrative reference colorimetric weightings,
not physically measured or perceived paint color or calibrated screen
appearance. Clearing a CIE input immediately removes swatches but
retains the independent spectrum. No paint-color apply or material
palette prepared by this study.

The original default is a wholly illustrative film n=(1, 2.2, 1.5),
d=160 nm, angles 0° and 50°. On the original authenticated data and
this finite grid, independent numerical calculation gives unpolarized
relative reflected Y approximately 18.32094 and 15.15001; numerical
display previews #427F8F and #377393, respectively. The values are not
a material recommendation or fitted artist pigment. The true appearance
of effect paints depends on platelet geometry/orientation, layer
distribution, absorption, binder, dispersion, scattering, illumination
and observation, which are deliberately excluded here.

<a name="coherent-transparent-film-study--primary-context-and-qualification"></a>

### Primary context and qualification

- Schramm, Gondek & Meyer (1997), [Light Scattering Simulations using
  Complex Subsurface Models](https://graphicsinterface.org/wp-content/uploads/gi1997-7.pdf),
  Graphics Interface, pp. 56–65, full primary paper §3.1. Explicit
  wavelength-dependent interfaces, partial-wave phase and analytical
  stacked-film propagation are distinguished from measured complex
  textured material scattering. This study is a single film, not their
  full virtual goniospectrophotometer or subsurface model.
- Gondek, Meyer & Newman (1994), [Wavelength dependent reflectance
  functions](https://doi.org/10.1145/192161.192202), SIGGRAPH, primary
  university record/abstract. The use of phase and wavelength in computer
  graphics supports the distinct study, not a calibration.
- Stavenga (2014), [Thin film and multilayer optics cause structural
  colors of many insects and birds](https://doi.org/10.1016/j.matpr.2014.09.007),
  primary article and author-institution record; single-film Airy formula
  and measured biological structural-color examples. No organism model
  or dataset is imported.
- Nadal & Early (2004), [Color measurements for pearlescent
  coatings](https://doi.org/10.1002/col.10210), [NIST primary publication
  record/abstract](https://www.nist.gov/publications/color-measurements-pearlescent-coatings-0).
  Actual measurements find angle-dependent spectral color, motivating
  the matched-angle comparison. The article's measured coating behavior,
  experimental data, preparation and geometry are not modeled or
  calibrated here.
- Existing authenticated standard datasets:
  [CIE D65](https://doi.org/10.25039/CIE.DS.hjfjmt59) and
  [CIE 1931 2°](https://doi.org/10.25039/CIE.DS.xvudnb9b).
  The exact local original inputs remain user-selected through existing
  receipt admission.

Disabled means no calculation or result cache. Only exact virtual film
input changes rebuild the bounded spectral comparison (two angles,
three polarization choices, 81 wavelengths each); view changes reuse
it. The optional colorimetric result additionally keys the selected
polarization and exact existing light/observer source hashes; it is
removed on unavailable/invalid standard data and on failed optical
admission. No real artwork, texture, palette, filesystem output, pigment
inventory or render history is affected.

Native selectors: `coherent_film_absent_and_matching_interface_controls`,
`coherent_film_angle_color_phase_average_and_energy`,
`coherent_film_real_standard_required_for_optional_preview`,
`coherent_film_actual_cie_power_previews_and_complements` (original CIE
paths required), and the desktop
`native_coherent_film_opt_in_angle_controls_and_no_paint_or_standard_guess`,
`native_coherent_film_real_cie_reference_clear_and_axis_cache` (same
original files). These are software numerical acceptance tests, not
measured paint qualification.

<a name="rayleigh-particle-scattering-study"></a>

## Rayleigh sphere scattering: per sphere versus equal particle volume

This detached leading-order worksheet derives a dilute single-sphere scattering cross section from declared radius and real dielectric contrast. The Hiding & Coverage two-flux coefficients, clear/angular-interface reflection, pigment mixture and coherent-film studies describe distinct optical mechanisms. None is replaced by this experiment, and no actual paint or appearance model is changed.

<a name="rayleigh-particle-scattering-study--primary-evidence-and-limits"></a>

### Primary evidence and limits

* Su et al. (2021), [Simultaneous and independent capture of multiple Rayleigh dielectric nanospheres with sine-modulated Gaussian beams](https://doi.org/10.1038/s41598-020-80470-3),
  equation (8), gives the Rayleigh scattering cross section of a
  dielectric sphere in a medium with relative refractive index.
  The present experiment uses only that optical cross section, no
  optical force, trapping or beam model.
* Cox, DeWeerd and Linden (2002), [An experiment to measure Mie and
  Rayleigh total scattering cross sections](https://doi.org/10.1119/1.1466815),
  report visible-range experimental comparisons for dielectric
  spheres in suspension. Larger particles need the more general
  Lorenz–Mie solution. This worksheet does not fit their data.
* Labidi et al. (2025), [Dipole-like scattering by Rayleigh-sized
  particles with medium-matched real and general imaginary part of the
  refractive index](https://doi.org/10.1016/j.optcom.2025.131515),
  introduction, explicitly distinguishes the external size requirement
  x≪1 and internal requirement |m x|≪1. Real index matching alone
  does not eliminate scattering by absorbing particles. Here no
  imaginary refractive index or absorption is allowed.
* [Effect of particle size on pigments colour](https://doi.org/10.1002/col.22062)
  reports optical/colorimetric studies of differently ground
  historical-pigment specimens. Actual optical properties depend on
  more than radius; the present hypothetical nanospheres cannot
  represent those paint specimens. Independent particle scattering
  also depends on dispersion state and correlations, as illustrated
  by [Multiscale dispersion-state characterization of nanocomposites
  using optical coherence tomography](https://pmc.ncbi.nlm.nih.gov/articles/PMC4997610/).

The worksheet assumes isolated homogeneous isotropic, lossless,
nonmagnetic dielectric spheres embedded in an infinite homogeneous
lossless medium with constant real absolute refractive indices across
the considered vacuum wavelengths. Two independent monodisperse
populations have the same medium, sphere material and particle-volume
fraction but independently authored radii. Neither interactions,
near-field coupling, particle correlations, shape, size distribution,
multiple scattering, absorption, spectral dispersion, path length
or detector acceptance is modeled. At nanometer sizes an actual bulk
dielectric index may not even describe a real particle; it is a declared
hypothetical continuum property here. The radii admitted by the
conservative size gate are much smaller than most ordinary artists'
pigments. No inference from an RGB color or named pigment, no
calibrated actual scattering or color prediction is made.

<a name="rayleigh-particle-scattering-study--exact-declared-conditions-and-small-particle-admission"></a>

### Exact declared conditions and small-particle admission

Q=1024. The two sphere radii a_q are Q10 nanometers in [1,16].
The medium and particle real absolute indices n_m,q and n_p,q are
Q10 in [1,2]. The shared sphere volume fraction φ is authored in
ppm [0,1000] (0–0.1%). This is a deliberately low virtual concentration,
not a proof of independent scattering for real suspensions.

For vacuum wavelength λ0, wavenumber k_m=2π n_m/λ0, relative
index m=n_p/n_m, exterior size x=k_m a and interior size m x.
The modeled wavelengths are all 81 points 380–780 nm, step 5 nm.
Both size parameters decrease with wavelength because the declared
indices are constant. The exact admission using π<22/7 is

```text
upper = 44 a_q max(n_m,q,n_p,q)/(7*380*Q²)
upper ≤ 1/10
```

for both radii. This guarantees the external and internal
dimensionless parameters are each below one tenth over the entire
declared waveband. It is an intentionally restrictive numerical
domain for a leading-order approximation, not a guarantee of an
actual optical accuracy or proof of material validity. Even zero
contrast or zero concentration cannot bypass it. Both actual
shortest-wavelength parameters and the exact rational upper bound
are included in the receipt.

<a name="rayleigh-particle-scattering-study--distinguishing-the-quantities"></a>

### Distinguishing the quantities

For these real lossless dielectric indices, define the signed
polarizability factor exactly as a ratio of integer squares,

```text
D = (n_p² − n_m²)/(n_p² + 2 n_m²)
  = (m²−1)/(m²+2)
Q_sca = (8/3) x⁴ D²
C_sca = π a² Q_sca
N = φ / ((4π/3) a³)
β_s = N C_sca
```

Q_sca is the dimensionless scattering efficiency (scattering cross
section divided by geometric cross section). C_sca is a total
single-sphere scattering cross section, reported in nm². N is the
number of spheres per cubic metre at the common volume fraction,
with a converted to metres. β_s is the independent-sphere scattering
coefficient per metre; equivalently (3φ/(4a_nm)) Q_sca × 10⁹.
The code checks this direct expression against N times C_sca with
explicit nm²→m² conversion. This is **not** a Kubelka–Munk diffuse-
flux coefficient, material reflectance, visual color, proportion of
scatter detected in a particular direction, nor actual extinction
of a finite optical layer.

The per-sphere cross section varies with a⁶, corresponding to
equal particle count if other inputs were fixed. Actual two-population
comparison instead holds particle-volume fraction φ fixed, so N
scales as a⁻³ and β_s as a³. Both scale with λ0⁻⁴ at the assumed
constant indices. Ratios for A/B are exact rational powers of the
authored radius ratio, and 380/780 per-sphere wavelength ratio is
(780/380)⁴. If the two real indices match exactly, D and all scattering
outputs are zero with nonzero N still possible; ratio of zero
scattering quantities is undefined. A zero particle-volume fraction
leaves the hypothetical per-sphere cross section unchanged, N and
β_s zero, and makes their A/B ratios undefined. Adjacent real-index
quanta on either side of an exact match retain a small positive
cross section; they are not rounded to zero.

The default A radius 1 nm, B radius 3 nm, n_m=1.25, n_p=1.5,
φ=500 ppm has D=11/86. Cross-section B/A is 729, bulk B/A 27,
number density B/A 1/27. At 550 nm A C_sca≈5.6992254912804e−9 nm²,
B C_sca≈4.154735383143412e−6 nm², A β_s≈6.802949315494585e−4 m⁻¹,
B β_s≈1.836796315183538e−2 m⁻¹. At these indices, an authored B
radius of 4127/1024 nm passes the conservative rational gate;
4128/1024 nm fails, rather than rounded or clipped to fit.
These are illustrative dielectric numerical results, not actual
oil, watercolour or synthetic pigment specifications.

Independent high-precision verification compares the production
cross section against the electric dipole polarizability volume
form k⁴ α²/(6π), α=4π a³ D, and the direct physical number-density
product. A separate set of independent 55-digit Lorenz–Mie series
controls checks the size of the approximation difference at 96 chosen admitted points (including index contrast and the short-wave
admission edge). The largest observed relative leading-order/full-series
difference in those controls was about 0.934%, at external size .099951
and internal size .0499755. It is not the production model or a proof
of a global error bound. The sampled full-series differences are
expected because the Rayleigh formula is only leading order.

Both plotted spectra use one A/B linear scale per quantity, with
independent units and explicit zero scale fallback. The user can
inspect any of the 81 admitted wavelengths without altering inputs.
The Copy receipt retains exact declared Q10 radii and indices,
concentration, signed ratio, size-bound ratio, defined/undefined
cross-section/number/bulk ratios and selected wavelength plus all
round-trip spectral values. Refused or changed drafts leave the
admitted spectrum and receipt intact until Evaluate succeeds.
The worksheet never changes artwork or material properties.

<a name="rayleigh-particle-scattering-study--before-a-real-pigment-optical-model"></a>

### Before a real pigment optical model

Measure wavelength-dependent complex refractive indices, shape and
size distributions, binder properties, particle interactions and
aggregation, actual layer structure/thickness, surface/interface
reflection, substrate and optical measurement geometry. Validate
the individual and collective scattering/absorption response with
primary measurements and a model appropriate to its size and
concentration regime. Dependent scattering, multiple scattering
and spectral appearance require additional transport and colorimetric
steps. None is obtained from a declared radius/real index, and none
is implemented here.

<a name="visible-fluorescence-study"></a>

## Visible fluorescence: a virtual spectral-power redistribution study

Under the standard Pigment Lab mixture’s Calculate control, expand **Explore visible fluorescence (virtual photon budget)**. Choose uniform passive numerical reflectance or the parent’s current calculated passive K/S spectrum. The second option requires a successful, still-current parent calculation; an expired source refuses rather than falling back to older data or a uniform spectrum. Coefficients, pigment identity, backing, diffuse/coherent models, retained inventory, palette and brush colour stay unchanged. A current passive model is not evidence of fluorescence in real paint.

<a name="visible-fluorescence-study--explicit-stokes-only-model"></a>

### Explicit Stokes-only model

The bounded common grid contains 81 equally spaced samples from 380 to
780 nm in increments of 5 nm. All outside-grid radiation (including
most UV excitation), fading, dye transfer, self-quenching, reabsorption,
scattering and directionality are omitted. The optional synthetic flat
visible incident weights are not an actual standard lamp. Alternatively,
explicitly choose the already admitted exact CIE D65 file's **visible
samples**; no UV or other wavelengths are fetched or inferred.

Normalize the selected incident weights once to a unit-summed relative
radiant-energy budget Eᵢ. A receives the full selected source; B removes
the declared excitation-band bins without renormalization. Both share
the original input scale and identical base Rᵢ ∈ [0,1]. The excitation
and emission ranges are separately declared inclusive exact-grid
intervals, with every emission wavelength strictly longer than every
excitation wavelength. Invalid, overlapping or anti-Stokes intervals
are refused.

Let f∈[0,1] be the synthetic redirect share and q∈[0,1] the virtual
escaping photon yield. At each input bin:

    elasticᵢ = Eᵢ Rᵢ
    excᵢ = Eᵢ (1−Rᵢ) f, if in excitation range; otherwise 0
    other_unreturnedᵢ = Eᵢ − elasticᵢ − excᵢ

This is a strictly co-located virtual energy allocation from the
otherwise unreturned base budget, not a physical layer over the base.
No extra fluorescence is added independently of available energy.
Rᵢ is unchanged even when excitation is enabled. Conceptual photon-count
proxies are excᵢ λᵢ (common hc factor omitted). Their sum N is the
collected proxy count. Uniform allocation of qN across M emission
bins produces

    emissionⱼ = qN / (M λⱼ), only in the emission range
    outgoingⱼ = elasticⱼ + emissionⱼ

Thus longer wavelength photons may redistribute power into a bin whose
incident power is low or even zero. This is outgoing power, not a
passive reflectance factor. The synthetic separable off-diagonal
radiant-power redistribution is equivalent to a wavelength-pair
operator with coefficients (1−Rᵢ) f q λᵢ/(M λⱼ)
for allowed source/destination bins. It is neither a measured
bispectral Donaldson matrix nor a dye's excitation/emission spectra.
The strict wavelength ordering and q≤1 guarantee emitted radiant power
does not exceed captured excitation power. The non-emitted captured
remainder is independently reported:

    excitation_unreturned = sum(excᵢ) − sum(emissionⱼ)
    total_input = total_outgoing + other_unreturned + excitation_unreturned

The unreturned terms are not assigned measured heat, chemistry or
transmission. The photon-count proxy is not radiant energy or actual
count in a known exposure. A white passive base, zero redirect, zero
yield, or absent excitation produces zero added emission. B necessarily
has no emission by this construction, not by claiming the actual
physical light would never excite a real dye.

<a name="visible-fluorescence-study--comparative-optical-readouts"></a>

### Comparative optical readouts

Two spectral plots share one numerical vertical power scale and the
same input reference. Incident, elastic return, fluorescence and
combined outgoing power are separate traces, with exact aggregate
incident, elastic, excitation, emitted, two unreturned and photon
proxy readouts. A local output can exceed the same incident wavelength
while the overall radiant-power ledger remains closed. The per-bin
data are finite model numbers, not a calibration or a material dose.

For the monochromatic synthetic case E400=1, base R=.25, capture=1,
yield=.5, one emission bin at 600 nm, the input, excitation and emitted
photon proxies are distinct. Reflected 400-nm power is .25; excitation
power .75 corresponds to proxy 300. The emitted proxy 150 at 600 nm
has power .25, leaving .5 excitation power unreturned. The 600-nm
incident value is zero while the outgoing value is .25. No division
by the unilluminated spectral bin or fictitious infinite reflectance
is performed.

When the selected source is the existing byte-authenticated original
D65 and the exact admitted original CIE 1931 2° observer is also
available, optional synthetic output swatches are evaluated as
**outgoing spectral power**, not as passive reflectance. The relative
reference XYZ is the original full visible D65 perfect-diffuser
weighting with Y=100; A elastic-only, A combined and B combined use
that same white/exposure. Each outgoing spectrum is multiplied only
by the observer functions, with the common original normalization;
it is **not multiplied again by the original light spectrum**.
Raw relative XYZ can exceed its reference-white component, and raw
linear sRGB can lie outside the display gamut. The numerical display
uses the existing D65/Bradford and sRGB conversion constants in a
separate permissive radiance path, explicitly reporting clipping and
raw values. The old passive-object XYZ bounds/admission are unchanged.
B does not readapt to a new white. These are controlled displayed
reference numbers, not a measured fluorescent object's appearance,
calibrated image, physical light source or brush color.

With the original example settings, uniform .25 base and exact D65
visible source, independent numerical results on 81 points are
A elastic-only #898989 (Y=25), A combined #CFD07A (Y≈59.80441) and
B combined #878D00 (Y≈24.11194, clipped preview flagged). The synthetic
example is neither a real dye nor an artist paint formula.

<a name="visible-fluorescence-study--primary-evidence-and-boundaries"></a>

### Primary evidence and boundaries

- Connors-Rowe, Morris & Whitmore (2005), [Evaluation of Appearance
  and Fading of Daylight Fluorescent Watercolors](https://cool.culturalheritage.org/jaic/articles/jaic44-02-002.html),
  full primary study, JAIC 44(2), 75–94, §2. The actual samples had
  distinct excitation/emission spectra, illumination-dependent
  fluorescence and sometimes self-quenching or donor/acceptor transfer.
  This study adopts only the longer-wavelength redistribution and
  illumination dependence, not those measured curves or complex dye
  mechanisms.
- Reiß, Prestel & Giering (2022), [The light aging behavior of daylight
  fluorescent paints](https://doi.org/10.1186/s40494-022-00812-4),
  actual mockup fluorescence spectra and color/aging experiments
  ([primary open full text](https://pmc.ncbi.nlm.nih.gov/articles/PMC9610339/)).
  Real fluorescence in paint can augment the reflected band intensity
  and vary with dye transformations. No aging, treatment recommendation,
  chemistry, measured spectra or material constants are modeled here.
- Beckett & Shugar (2022), [Following the Light: Use of Multimodal Imaging
  and Fiber Optic Spectroscopy to Evaluate Aging in Daylight Fluorescent
  Artists’ Pigments](https://doi.org/10.3390/colorants1020013), full
  primary publisher paper. Pigments' fluorescence depends on excitation
  and state; separate optical signal measurements are not obtainable
  from an ordinary color code.
- Donaldson (1954), [Spectrophotometry of fluorescent
  pigments](https://doi.org/10.1088/0508-3443/5/6/303), original publisher
  abstract, measured excitation/emission wavelength-pair tables and
  light-dependent color calculations. No measured table, efficiency or
  full bispectral model imported.

The existing exact
[CIE D65](https://doi.org/10.25039/CIE.DS.hjfjmt59) and
[CIE 1931 2°](https://doi.org/10.25039/CIE.DS.xvudnb9b)
receipts gate only this numerical preview. No new file or network
operation occurs in the child. Disabled means no calculation or cache;
enabled result is keyed on exact passive source spectral values,
source choice and virtual settings. The optional observer result
is invalidated on any expired optical result, missing original source
or missing authenticated observer. Nothing is installed into the
document, measured palette, brush or retained Wet Material.

Native selectors:
`fluorescence_single_bin_photon_budget_and_blocked_excitation`,
`fluorescence_uniform_reference_zero_controls_nonnegative_and_invalid`,
`fluorescence_synthetic_light_and_matching_functions_cannot_claim_standard`,
`fluorescence_original_d65_direct_power_colorimetry_not_passive_reflectance`
(original CIE paths), desktop
`native_visible_fluorescence_passive_parent_current_source_and_stale_refusal`
and `native_visible_fluorescence_exact_cie_direct_power_and_clear`
(same original paths).

For an independent authored temporal comparison, see [Three equal fluorescence gates](#fluorescence-lifetime-gate-study). It neither modifies nor derives a lifetime from this steady-state spectral-power budget.

<a name="fluorescence-lifetime-gate-study"></a>

## Three equal fluorescence gates: authored lifetime arithmetic

Open **Scientific Atelier → Pigment Lab → Explore time-gated fluorescence (authored counts)** to examine a declared lifetime/count comparison. This educational worksheet is independent of the visible-fluorescence spectral budget, Kubelka–Munk mixture, authentic CIE data, brush and live paint. It does not acquire images, estimate calibrated FLIM, decompose multiple emitters or identify a pigment.

<a name="fluorescence-lifetime-gate-study--declared-model"></a>

### Declared model

Assume one ideal excitation impulse, equal sensitivity/exposure, a positive
common gate width (d) equal to the separation of adjacent gate starts, and an
identical, explicitly authored background count in each gate. No subsequent
excitation, measured detector response or real specimen is represented.
The user supplies three nonnegative integer integrated counts (G_1,G_2,G_3)
(including that background (g)), not point intensity samples.

If the emission is (A e^{-t/\tau}), its ideal corrected integral in consecutive
gate (j) (indexed from zero) is

```text
D_j = integral[j*d to (j+1)*d] A*exp(-t/tau) dt
    = A*tau*(1-exp(-d/tau))*exp(-j*d/tau).
D_j = G_j-g
b/a = exp(-d/tau_12),  c/b = exp(-d/tau_23)
tau_12 = d/log(a/b),  tau_23 = d/log(b/c)
```

where `(a,b,c) = (D_0,D_1,D_2)`. Here `d` is supplied in integer ps and
the displayed lifetime uses ns. Each pair gives an apparent lifetime conditional
on the single-exponential assumption in that pair. The first two gates predict
a third corrected integral of exactly (b^2/a). A common ideal lifetime is
reported only when the exact integers satisfy (a c=b^2). Otherwise both
pairwise values remain visible but there is no shared lifetime result.
This is exact synthetic algebra, not a noise tolerance, likelihood, model
selection, confidence interval or evidence of physical significance.
A matching three-gate progression does not prove one physical emitter.

Bounded input: gate width 1–1,000,000 ps, integer observed/background counts
0–1,000,000,000. Each corrected count must be positive; both corrected pairs
must strictly decrease for a finite positive lifetime in this model. Equal or
increasing counts are refused rather than returning infinity, a signed
nonphysical lifetime or an ideal zero. All count products fit in signed
64-bit storage. The exact residual is represented as `(a*c-b*b)/a`;
its sign is computed before floating division, not by subtracting rounded
values. Near-equal ratios use `log1p((a-b)/b)`. A finite positive lifetime
is checked explicitly; the input bounds are software limits only.

<a name="fluorescence-lifetime-gate-study--source-and-chart-custody"></a>

### Source and chart custody

The actual chart uses three equal consecutive time slots and a common linear
count scale. Background and corrected signal form stacked bars; the third
gold line is the predicted *total* (corrected prediction plus background).
No pictorial curve is reconstructed. Numeric ratios, prediction and residual
appear both as exact count fractions and derived floating values. Copy emits
exact input integers, fractions and round-tripping numeric values, including
the active model limits and missing uncertainty/instrument-response status.
The separate draft cannot relabel a previously evaluated chart or receipt;
only a successful Evaluate replaces it. The default is an original authored
synthetic example, not a published/material specimen record.

```text
d=2000 ps, observed=[105,55,30], background=5
corrected=[100,50,25], common lifetime 2/ln(2)=2.885390081777927 ns
predicted corrected third=2500/100=25, residual=0/100
```

Changing only observed third count to 40 yields corrected `[100,50,35]`,
the same first-pair lifetime and a longer second-pair apparent lifetime;
residual `1000/100=10`, no common result. Setting it to 5 (zero corrected
signal) or 55 (flat second pair) refuses the draft and retains the former
admitted report. For exact integer `[1000000000,999999999,999999998]` and no
background, the residual numerator is **−1**, even when binary floating
division rounds the predicted third integral to the observed integer;
no common result is emitted. The exact rational `-1/1000000000` preserves
the discrepancy even if it cannot be visually separated on a chart.

<a name="fluorescence-lifetime-gate-study--research-basis-and-limits"></a>

### Research basis and limits

* [Silva, Domingues and Morgado (2018), Accurate Rapid Lifetime
  Determination on Time-Gated FLIM Microscopy with Optical Sectioning,
  Eq. 1 and §4](https://doi.org/10.1155/2018/1371386).
  Derives the equal-duration integrated-pair relation and studies response
  deconvolution. Real excitation and detector timing spread influence the
  measured decay; an uncorrected ratio need not be a physical lifetime.
* [Chang and Mycek (2010), Enhancing precision in time-domain
  fluorescence lifetime imaging, §§3–4](https://doi.org/10.1117/1.3494566).
  An actual acquisition and uncertainty study shows dependencies on gate
  placement, signal level and detection noise, including non-Poisson
  contributions. This worksheet does not assume that an authored integer
  count supplies a real measurement variance.
* [Mattana et al. (2022), Automated Phasor Segmentation of Fluorescence
  Lifetime Imaging Data for Discriminating Pigments and Binders Used in
  Artworks](https://doi.org/10.3390/molecules27051475).
  Studies physical artistic samples and time-correlated detection with
  phasor analysis. Pigment/binder combinations, optical interference,
  quenching and sample conditions complicate interpretation. Our worksheet
  has neither those measurements nor their analysis.
* [Wilda et al. (2023), Visualising Varnish Removal for Conservation of
  Paintings by Fluorescence Lifetime Imaging](https://doi.org/10.1186/s40494-023-00957-w).
  Actual collection-conservation imaging motivates why temporal information
  can supplement steady-state emission; it does not establish that this
  authored worksheet can characterize any varnish or artwork.

Measured interpretation would require admitted timing/response calibration,
pulse and acquisition conditions, filter/detector metadata, raw count
provenance, known uncertainty/background model, appropriate decay fitting
and independent sample evidence. No IRF or uncertainty is supplied,
estimated or inferred here. Multi-exponential emitters, optical reabsorption,
quenching, spectral response, acquisition saturation, gain/time-varying
background and measurement noise are out of scope. No real measurement
or optical correction is claimed.

<a name="fluorescence-lifetime-gate-study--qualification-selectors"></a>

### Qualification selectors

* Core: `fluorescence_gate_integral_and_exact_single_decay_consistency`,
  `fluorescence_gate_near_unity_exact_residual_and_refusals`.
* Desktop: `native_fluorescence_lifetime_gates_actual_chart_clipboard_refusal`
  checks actual egui stacked rectangles and prediction line, native
  AccessKit edit, actual Copy, changed/refused/recovered draft.
  `native_lifetime_gate_route_preserves_spectral_pigment_owner` checks
  the actual opt-in Pigment Lab route remains separate from the mixture.
* The companion independent high-precision oracle supplied with the
  source handoff uses exact rational count arithmetic and integrates the
  ideal exponential over all three equal gates. Native fixtures must be
  run separately; source checks do not establish platform results.

<a name="cyanotype-characteristic-curve-study"></a>

## Cyanotype characteristic-curve study (detached)

Open **Scientific Atelier → Film Lab → Cyanotype tonal response** to inspect a declared, bounded local table and make an explicit numerical query. The page leaves the artwork, selected colour, layers, brush, retained material, profile and curing state unchanged. It is a characteristic-curve exercise, not a cyanotype filter, printing process or conservation tool.

<a name="cyanotype-characteristic-curve-study--evidence-and-limits"></a>

### Evidence and limits

Mike Ware, *A Blueprint for Conserving Cyanotypes*, Topics in Photographic
Preservation 10 (2003), pp. 2–18,
[original paper](https://resources.culturalheritage.org/pmgtopics/2003-volume-ten/10_02_Ware.html),
reports measured cyanotype characteristic curves (Figure 1) as reflectance
density versus logarithmic relative exposure. The experiments recorded the red
channel of a diffuse-reflectance densitometer and compared the same tonal steps
before and after a distinct condition. The magnitude of change was nonuniform
across tones. The paper also distinguishes actual exposure reversal and light
fading from exposure-response assumptions; its results do not justify a
universal monotonic curve, or extrapolation between apparatus and conditions.

This page transfers the characteristic-curve and same-coordinate comparison
principles, not Ware's measured curves, process parameters, experimental
apparatus, conservation treatment, or chemical procedures. No paper data are
digitized or embedded. The interpolation and multivalued inverse are original
Menrva educational arithmetic, not a model claimed by Ware. The explicitly
loaded example is wholly invented and remains marked NOT measured if edited.
A clean new source entry is user-declared, never certified by the app.

<a name="cyanotype-characteristic-curve-study--enter-and-inspect"></a>

### Enter and inspect

- Enter 2–64 nonempty, strictly increasing rows of positive relative exposure
  ratios H, then dimensionless density D_A, optionally D_B on **every** row.
  Decimal points and whitespace separators only. Blank lines are ignored;
  mixed columns, duplicate or unordered H, nonfinite values, nonzero
  underflow, more than 16,384 bytes, and missing references are refused.
  There is no sorting, averaging, truncation, or automatic resampling.
  An oversized UI edit is refused atomically: the prior text remains,
  the previous result is invalidated, and the rejected input is not
  interpreted as a shorter valid table.
- Declare the common relative exposure reference and the density measurement
  channel, optical signal reference and context, including the identities
  of A and B if paired. These are user metadata, not independently verified.
  The app's ratio range is 1e-12 to 1e12, log spacing at least 1e-9,
  density 0–6. These are numerical admission bounds, not physical limits.
- Calculate density at an exact or intermediate relative H, or enumerate
  all modeled relative-H solutions for a target density on A or B.
  The chart uses a common log exposure and density scale and marks source
  knots independently from model segments; chart colours are identifiers.
  Optional interval secants are slopes in density per log10 exposure,
  not measured derivatives.
- Copy includes original entered rows and metadata, source URL, selected
  mode, query and result. Changed data, references, query, or mode invalidate
  the old result and its copy action. Navigation and the unrelated virtual
  examples reset preserve the local tonal study. Its own Clear action
  starts a fresh entered source. No automatic file or artwork write occurs.

<a name="cyanotype-characteristic-curve-study--from-a-nominal-step-tablet-to-a-paired-study"></a>

### From a nominal step tablet to a paired study

Keep the negative's **transmission density** D_t separate from the print's
**reflection density** D_r. If the source, measurement basis and exposure
duration are shared, a step's relative transmitted exposure is
H/H_ref = 10^(D_t,ref - D_t). The print-side reflection densities belong in
the A and B columns. Do not paste the negative's density as either of those
output values.

For example, Stouffer's [T2115 nominal targets](https://stouffer.net/T2115spec.htm)
provide the following *nominal* transmission coordinates, using step 1 as the
relative reference. The output values in this worksheet are entirely invented
to demonstrate the paired input format; none is a measured print value.

| Step ID | Nominal D_t | Derived relative H | Invented D_A | Invented D_B |
| --- | ---: | ---: | ---: | ---: |
| 21 | 3.05 | 0.001 | 0.15 | 0.13 |
| 11 | 1.55 | 0.03162277660168379 | 0.40 | 0.35 |
| 3 | 0.35 | 0.5011872336272722 | 0.80 | 0.65 |
| 1 | 0.05 | 1 | 1.20 | 1.00 |

The app accepts only the last three numeric columns, in the increasing-H
order shown here (the negative's density order is reversed with the complete
paired rows kept together). To try this synthetic worksheet, paste:

```text
0.001 0.15 0.13
0.03162277660168379 0.40 0.35
0.5011872336272722 0.80 0.65
1 1.20 1.00
```

Use an exposure reference such as “Nominal transmission targets; step 1
reference” and explicitly label the density context “Invented paired reflection
densities, same declared channel/reference; not measured.” A physical tablet
may have [individual calibrated readings](https://www.stouffer.net/using21step.htm);
nominal targets do not establish its particular UV transmission.
Ware also explains why [visible darkening is not an inkjet negative's UV
transmission](https://www.mikeware.co.uk/pages/main/instructions/preparations.html).
Printer gray percentages, visible-density readings and exposure durations are
not interchangeable exposure ratios.

For a real paired comparison, maintain the same original exposure coordinate,
reflection channel and density reference in A and B, and document what changed
between states. Ware's Figure 1 uses original print exposure on the x-axis
and compares reflected density before and after a separate light-fading
condition. The latter is not a new x-coordinate. His reported positive
density loss uses the opposite sign to Menrva's B−A when A is initial and B
is later. At the synthetic knot 0.5011872336272722 this gives −0.15 in the
app and +0.15 loss; on a shared reflected-signal reference the ratio B/A
is 10^0.15 ≈ 1.4125, not an increase of 15 percentage points in reflectance
or a CIELAB change. Figure-derived or nominal values should retain their
source and approximate precision. Grouped density-loss summaries such as
Ware's Table 4 are not original paired H/A/B knots.

<a name="cyanotype-characteristic-curve-study--numerical-model"></a>

### Numerical model

Let x = log10(H), where H is the positive exposure ratio to the declared
common reference. For each trace independently, exact knots return the
supplied D. Between adjacent knots use

    t = (x - x0)/(x1 - x0)
    D = D0 + t*(D1 - D0).

No extrapolation is allowed. A paired density change at the same H is
Delta D = D_B - D_A. Under the declared reflection-density convention,
the relative signal ratio is 10^(-D); this is not sRGB, spectral
reflectance, or perceived lightness.

The inverse walks every segment whose closed endpoint density range
includes the target, returning a point or the entire plateau interval.
A shared true target knot joins adjacent components. Nonmonotone curves
can have multiple disjoint solutions; all are retained and no one is
chosen automatically. A target outside all entered intervals has no
modeled solution in the admitted domain, not no possible real-world
exposure. H values at source boundaries remain exact; interior inverse
values use the mathematical log interpolation and floating-point power
conversion. Extremely close computed values may be indistinguishable in
floating point; printed digits do not establish measurement uncertainty.

No absolute light dose, illumination setting, exposure duration, reciprocity,
spectral response, chemistry, pigment mixture, calibration, physical
process, formulation, or conservation outcome is inferred.

<a name="cyanotype-characteristic-curve-study--acceptance"></a>

### Acceptance

Source tests check exact supplied knots, a geometric exposure midpoint,
paired density difference and relative signal, no extrapolation, reversed
segments, plateaus, shared endpoints, empty inverse sets, absent B,
malformed source refusal, bounds, and exposure-reference rescaling.
Native egui source tests act on the real input controls and result-copy
command, checking blank/synthetic/edited/entered ownership, stale result
refusal, both mathematical directions, complete plateau and reversal
solutions, and independent page/reset behavior. They must be run in the
normal native qualification stage; no measurement claim follows from
those software tests.

[Documentation home](README.md)
