# Two-backing inverse resolution study

Open **Scientific Atelier → Pigment Lab → Two-backing inverse conditioning**.
The existing K/S mixture, immutable material recipe, CIE reference and color
actions remain independent. This collapsed study calculates no color and
installs nothing in a pigment slot or artwork.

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
