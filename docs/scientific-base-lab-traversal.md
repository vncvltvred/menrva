# One exact base Oklab traversal

Scientific Analysis already computes full D65 linear-sRGB Oklab at every
base-grid node for chromatic edges. Its complete report and exact region
summary formerly converted each admitted source colour again while
accumulating the coverage-weighted mean. Those are identical RGB values
from the same immutable Node, including alpha weighting and explicit
linear neutral compositing where selected.

The coverage-weighted mean now accumulates during the existing base-grid
edge-value traversal. The iteration order, f64 product and addition,
f32 report conversion, alpha policy and source/ROI admission are unchanged.
Later pyramid levels still compute their own exact linear-RGB aggregates
and Oklab edge values, and never contribute to this base mean. Histograms,
exact luminance ranks, bands, all native swatch ranking and perceptual
medoid selection keep their original behavior.

No additional storage, colour cache, precision reduction, source-pixel
sampling, monitor calibration or material inference is introduced. The
maximum 512² opaque source avoids 262,144 duplicate transforms in either
report or summary (three cube roots per transform). Empty and malformed
sources retain the same errors; no output or artwork is modified.

The test-only former path exercises the full exact report and summary and
compares all emitted float bits, integer counts, bands, level maps and
admission errors. A separate opt-in full-size same-artifact benchmark
alternates both routes and prints local test runtime medians without a
speed assertion. The operation counts describe actual transform calls in
the test artifact, not measured device or production latency.

Source basis: [Ottosson's original Oklab definition and linear sRGB
transform](https://bottosson.github.io/posts/oklab/). The application uses
its existing coefficients and arithmetic. [Rust f64::cbrt](https://doc.rust-lang.org/std/primitive.f64.html#method.cbrt)
does not promise cross-platform binary identity, so the bitwise fixture
compares the two paths in the same native artifact rather than claiming
a platform-independent floating-point proof.
