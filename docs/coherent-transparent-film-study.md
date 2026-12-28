# Coherent transparent-film color

**Scientific Atelier → Pigment Lab → Explore coherent thin-film color
(ideal optics).** This optional independent study compares two incidence
angles of the same virtual transparent film between two smooth parallel
media. Optical phase is retained within each sampled wavelength, unlike the
existing diffuse K/S mixture, finite spectral backing and Wet Strata
transfer models. The Clear Interface angular polarization study describes
one lossless boundary; here two interfaces interact coherently. No
pigment identification, real paint composition, applied material,
measurement, spectral inference from RGB, or brush-color action occurs.

## Bounded mathematical model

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

## Display and artist use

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

## Primary context and qualification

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
