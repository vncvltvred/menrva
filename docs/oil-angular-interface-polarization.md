# Film Lab — angular reflection and ideal polarization

Open **Scientific Atelier → Film Lab → Clear interface**, then opt into
**Explore angular reflection and ideal polarization**. The original
normal-incidence diffuse/body-return example above is unchanged. This
optional numerical study shares only its two declared refractive indices
(1–4); its separate angle, incident polarization, analyzer and
depolarized-return budget do not use that example's attenuation, backing,
surface color or body contribution. No real pigment, spectral index,
coating thickness, roughness, BRDF, artwork pixels or history are used.

## Lossless smooth boundary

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

## Independent ideal analyzer budget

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

## Primary research and exact limits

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
