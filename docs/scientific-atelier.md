# Scientific Atelier

Canvas Actions → View study → Scientific Atelier opens a read-only desktop study
workspace. The original canvas, brush, layer stack, and undo history remain
independent. The study works on bounded snapshots, not on a painting's native
pixel grid at arbitrary scale.

- **Scale:** inspect linear relative luminance at multiple coverage-weighted
  resolutions. Odd image dimensions preserve their contributing areas; missing
  coverage is not black.
- **Values:** see counts and alpha-weighted coverage, linear-Y distribution and
  quantiles, with explicit adjustable band thresholds. Exclude transparent
  pixels or composite onto an explicitly chosen neutral in linear light.
- **Edges:** compare adjacent linear-Y differences with Oklab a/b distances,
  which are distinct measures. Neither represents gaze, semantic importance,
  universal perceptual contrast, or calibrated observer responses.
- **Regions:** select actual half-open proxy-pixel rectangles and compare their
  weighted means, ranges, and edge summaries under an identical alpha policy.
- **Reference:** read a separately chosen local still PNG or JPEG into a bounded
  scientific receipt, with a file SHA-256, decoder-exposed metadata fingerprints,
  actual and upright dimensions, and manual pixel/relative landmark measurements.
  Similarity/affine landmark registration reports residuals and refuses invalid
  geometry. These are source-image coordinates, not known real-world units.

The canvas snapshot is admitted only for an actual matching laid-cache stamp and
known encoding. Built-in Display P3 is explicitly converted to display sRGB.
A CMYK proof preview is identified separately. Unverified custom ICC encodings
are refused rather than silently interpreted as sRGB. Stored reference proxies
are labeled as such; their original profile and extents are not asserted.
Original-file capture is bounded (64 MiB encoded, 24 million pixels, 16,384-pixel
side, 128 MiB decoded admission); decoder allocation hints are not a process
memory guarantee. No capture is written or embedded in the artwork.

Canvas Information's profile diagnostic distinguishes actual selected matrix/ICC
capabilities, direction, fallback, and unclipped linear channel excursions from
the existing clipped conversion. It is not a new per-document rendering-intent
engine, a CLUT inverse-gamut proof, or a calibrated display/press measurement.

The separate native Color Lab adds original controlled **Optics** exercises;
see [Optical studies](optical-studies.md). The Munsell Study Path composer uses
discrete actual atlas references, not interpolated or invented paint chips.
Nearest chart-grid substitutions and constrained display alternatives are
explicit, and selected repetitions are retained on export.

Scientific foundation: [W3C CSS Color 4](https://www.w3.org/TR/css-color-4/),
[W3C Compositing and Blending Level 1](https://www.w3.org/TR/compositing-1/),
[Oklab original description](https://bottosson.github.io/posts/oklab/),
[CIE standard illuminants](https://cie.co.at/datatable/cie-standard-illuminant-d65).
The supplied books by Palmer, Livingstone, Taft and Mayer, Long and Luke,
Cleland, and Munsell informed the ongoing wider study design. No textbook
illustrations are copied as digital calibration targets. These are artist's
tools and controlled demonstrations, not a physical optical laboratory.
