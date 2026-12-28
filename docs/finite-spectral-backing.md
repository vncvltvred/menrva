# Finite spectral backing comparison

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
The separate [Wet Strata Study](wet-strata-study.md) starts from an actual
captured retained spectral material cell and remains unchanged. The separate
[Coherent transparent-film color study](coherent-transparent-film-study.md)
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
