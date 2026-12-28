# Hiding contrast versus model thickness

**Scientific Atelier → Pigment Lab → Explore 98% hiding contrast
(model thickness)**. A detached numerical threshold comparison over two
uniform opaque supports, not a photometric measurement, physical
spreading rate, compliance test or observer visibility prediction.

## Historical criterion and model domain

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

## Discriminating synthetic examples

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

## Custody and use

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
