# Cyanotype characteristic-curve study (detached)

The Scientific Atelier's Paint Film Lab has a **Cyanotype tonal response**
page. It operates on a bounded local table of declared source values and an
explicit query only. Nothing in the page changes an artwork, selected colour,
paint layer, brush, material, profile, or curing state. It is not a digital
cyanotype filter, printing process, or conservation tool.

## Evidence and limits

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

## Enter and inspect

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

## From a nominal step tablet to a paired study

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

## Numerical model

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

## Acceptance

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
