# Film Lab — directional brushstroke highlight

Open Scientific Atelier → Film Lab → **Directional gloss**. This is a
detached, illustrative directional reflection study, not a measured gloss
meter, a real brush or pigment profile, a renderer of the current artwork,
or a modification of the Oil Curing / Wet Material state.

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

## Mathematical definition and energy scope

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

## Measured topography motivation and boundaries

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
