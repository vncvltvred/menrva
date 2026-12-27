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
