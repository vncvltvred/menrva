# Mass versus volume basis in the same diffuse film

**Scientific Atelier → Pigment Lab → Explore mass and volume mixture basis**.
This detached comparison changes only the assumed constituent concentration
weights of the existing homogeneous finite two-flux model. It uses an
original synthetic control or two distinct currently admitted compatible
coefficient slots. It does not fit a calibrated mass-specific coefficient
model, identify real paint, update the main mixture, apply color or bind a
native material.

## Assumptions and arithmetic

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

## Independent control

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

## Research scope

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

## Qualification

Core `gravimetric_volume_basis_exact_fractions_and_shared_film`,
`gravimetric_volume_basis_exact_range_and_incompatible_controls`.
Desktop `native_mass_volume_basis_curves_exact_copy_and_refused_density`
and `native_mass_volume_basis_exact_source_declaration_and_replacement`
use actual egui curves, AccessKit inputs, native button events and
clipboard outputs, exact source-byte change and renewed declaration.
The parent opt-in fixture checks the ordinary main mixture remains
unchanged. The independent Fraction oracle is separate source-only
evidence; native execution is a separate qualification stage.
