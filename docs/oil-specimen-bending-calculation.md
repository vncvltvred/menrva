# Film Lab — specimen bending (inferred dimensional calculation)

This page is separate from the hypothetical **Shrinkage / restraint**
mechanics experiment. Open Scientific Atelier → Film Lab → **Specimen
bending**. Its initial eight numerical inputs are blank. Supply all of the
following for an actual specimen if you have appropriate measurements:

- Deflection magnitude (h), in the shrinkage-oriented coated-specimen
  measurement configuration of the paper, not an arbitrary signed image
  displacement.
- Contact span (L), substrate thickness (t), coating thickness (c).
- Substrate modulus (E_s), coating modulus (E_c).
- Apparent Poisson ratios (ν_s) and (ν_c), dimensionless.

Each length has its own µm/mm/cm/m unit selector; modulus uses Pa/kPa/MPa/GPa.
A unit selection changes the interpretation of the existing typed number,
not its saved digits. Use a decimal point or scientific notation. Optional
single-line specimen provenance can record a source, identifier or conditions.
User-entered numbers and provenance are **not independently verified**.

Select **Calculate specimen**. The receipt shows normalized inputs, both
separate stress terms, inferred internal coating stress in MPa, inferred
shrinkage as a dimensionless fraction and percent, and diagnostic ratios
and notices. **Copy specimen calculation receipt** retains supplied strings
and units, normalized values with extra numerical precision, source DOI,
provenance and notices. Extra numerical digits do not establish measurement
precision or uncertainty. Changing any field, unit or provenance invalidates
the previous receipt until explicitly recalculated.

Only on the explicit **Load synthetic example (NOT measured)** action are
synthetic numbers filled in. They are invented for checking the arithmetic,
not properties of an oil, substrate or specimen in the literature. Editing
the example leaves its synthetic-derived label intact. To start a separate
user-entered specimen choose **Clear specimen and receipt**. Navigating to
other Film Lab pages, including resetting the *virtual examples*, preserves
the separate specimen and its current receipt while this lab remains open.

## Exact published equations

The mathematical source is Janas et al. (2022), *Shrinkage and mechanical
properties of drying oil paints*, Heritage Science 10:181,
[DOI 10.1186/s40494-022-00814-2](https://doi.org/10.1186/s40494-022-00814-2).
The [authors' institute-hosted full paper, pp. 3–4](https://ikifp.edu.pl/wp-content/uploads/2022/11/c24220e3821157528ab5c59e7b249784.pdf)
gives the deflection-based equation followed by a conversion from stress
to cumulative inferred shrinkage. With the paper's symbols:

    S = h E_s t³ / [3 L² c(t+c)(1−ν_s)]
      + h E_c(t+c) / [L²(1−ν_c)]
    ε (%) = S(1−ν_c) × 100 / E_c

The application keeps **both** published terms rather than replacing
them with a thin coating approximation. Lengths are converted to mm and
moduli to MPa. It evaluates the same expression via dimensionless ratios
(h/L), (t/L), (t/c), (t/(t+c)), and ((t+c)/L); a common scale
factor in all four lengths cancels exactly in the mathematical equation.
Stress has modulus units; shrinkage fraction is (S(1−ν_c)/E_c), and
the explicitly labeled percent is 100 times the fraction. The sign convention
is a nonnegative magnitude for the paper's shrinkage arrangement. Negative
entered deflection is refused, not silently converted to a magnitude or
interpreted as a different measurement setup.

The synthetic demonstration has h=0.2 mm, L=20 mm, t=0.4 mm, c=0.1 mm,
E_s=2500 MPa, E_c=1000 MPa, ν_s=0.30 and ν_c=0.25. Both stress terms are
16/21 and 1/3 MPa respectively; their sum is 23/21 MPa, and inferred
shrinkage is 23/28000 as a fraction or 23/280 percent. These are
**synthetic** test values; no measured paint parameters or specimen
records are bundled.

## Admission, arithmetic limits and honest qualification

All values must be finite and admitted independently. Positive lengths
are supported in [10⁻⁹, 10⁶] mm; deflection may also be exactly zero.
Moduli must be [10⁻⁶, 10⁶] MPa. Both apparent Poisson ratios must be
strictly between −1 and +1, preventing a zero or sign-reversing denominator.
Deflection and combined thickness must each be smaller than the contact
span; a ratio of either to span at or above 0.1 is visibly flagged. These
are explicit *application* numerical and geometry guards, **not** validated
bounds or accuracy criteria stated by the authors. Zero deflection
cannot mask an invalid or missing material property; overflowing and
unrepresentably small converted inputs are refused rather than clamped.
The bounded constant-time calculation allocates no specimen-size arrays.

The paper reports one apparent Poisson ratio of 0.6 in Table 2, so the
algebraic calculation admits it rather than falsely treating the paper's
reported value as missing. A supplied ratio at or above 0.5 is explicitly
flagged as failing to establish the properties of a stable isotropic
linear-elastic material; only the arithmetic, not its physical validity,
is asserted. A high ratio to span likewise requires checking the source
measurement geometry.

The source experiment involved naturally aged paint specimens and used
coating/substrate deflection together with elastic and Poisson measurements
to infer contraction. Its tensile-test conditions, apparent material
properties and specimen uncertainty matter (paper pp. 3–6). Importing its
reported modulus or shrinkage entries alone cannot reconstruct a specimen
deflection measurement. The authors identify substantial uncertainty for
small elongations of some brittle specimens. The application does not
supply the experimental geometry or validate that the user's specimen
and test protocol meet the method's assumptions. It is not certified
against an ASTM test standard, and does not predict fatigue, cracking,
delamination, deformation of a whole painting, physical curing time, age,
safe handling, material recipes, or any response of a Menrva paint layer.

No artwork, brush, pigment selection, spectral palette, retained material,
chemical timeline, other virtual study, file or measurement instrument is
read or changed by this calculator. The paper and calculated relation are
cited for transparent reproducibility, not a claim of material calibration.
