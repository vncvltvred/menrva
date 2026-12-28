# Paper / Tooth Studio

Open **Scientific Atelier → Paper / Tooth**. This is a separate, read-only, fixed 128 × 128 study, not a new painting mode or a modification of the existing Paper plugin.

## Independent numerical sources

- **Support height** is a normalized artistic surface code. Its value 0 denotes the study's lower relief and 255 upper relief, not micrometers. Capture the actual current Paper plugin to take its real 256 × 256 height tile as exact 2 × 2 area averages. The original tile SHA-256, picture-derived vs generated/stock origin, actual strength/scale/depth/tooth and backing/profile label remain available as snapshot provenance.
- **Absorption / sizing** is an independently authored hypothetical intake coefficient, not calculated from height, color, pore size or a photograph. **Axial fibers** encode a separately declared axis: 0 is horizontal, 128 is vertical, and 255 approaches horizontal from the other side (one period represents 180 degrees). Displayed line glyphs read those exact axis codes.
- All four presets are original fixed synthetic examples, not measurements or claims about named real papers. Each rectangular scalar field can be replaced separately by an explicitly declared, opaque 8-bit grayscale or equal-RGB 128 × 128 still PNG, up to 2 MiB. No rescaling, alpha flattening, automatic luminance conversion, profile interpretation, or inferred porosity/fiber is performed. Original file SHA-256 and actual scalar-sample SHA-256 are retained; the file path and bytes are not kept with the artwork. Replacing the height does not change other maps or the backing.
- The optional backing is separate from support/sizing, and the paint color is a separate snapshot. These RGB code numbers are interpreted as sRGB for the study, not calibrated pigment or ICC canvas appearances.

## Static controlled swatches

Capture the actual current Paint tool's native stamp coverage at 128 × 128 using the same CPU stamp preview machinery as the app, with real brush identity, current stored RGB, opacity and manual pressure slider. Synthetic circle is the explicit fallback. The sample is a fixed footprint, not a full stroke, moving grain, actual physical size, or wet paint.

For each equal cell the local byte ledger is:

1. Offered from actual stamp coverage × nominated pressure × coverage.
2. Contact after the independently selected normalized height-contact gate. More nominal pressure reaches into more hollows; full pressure releases the height gate. Tooth influence 0 ignores height.
3. Directional delivery after a bounded axial cos² alignment modifier. At fiber influence 0, changing axes has no effect.
4. Delivered is split by the independent absorption index and sizing influence, so delivered = absorbed + surface exactly. Both are abstract byte units, not actual water, pigment, conserved physical mass or deposition into the canvas.

Pressure A and B compare the same footprint/maps/coverage and settings. A surface image is an illustrative linear-light RGB display composite over the chosen opaque backing. Contact, delivered and absorption masks are alternate views of the same calculation. Exact totals remain visible. No lateral transport, drying, capillary model, measured topography or live painting-engine change is performed. The actual paper plugin/brush are read only when explicitly captured; all other values are session study state.

The distinction between support, sizing/ground and paint motivates independent fields. See existing computational appearance audit W01/W02. Research context: [Curtis et al., Computer-Generated Watercolor (SIGGRAPH 1997)](https://grail.cs.washington.edu/projects/watercolor/) and [Chu and Tai, MoXi (ACM TOG 2005)](https://dl.acm.org/doi/10.1145/1073204.1073221) demonstrate separate, real media transport approaches; this static contact exercise is deliberately not either simulation.

Storage: exactly three 128² scalar maps, one 128² stamp, two fixed 128² four-channel response buffers and bounded reusable map/swatch textures. Imports check size, header, decoder allocation, dimensions, channel equality and opacity before replacing a field. No arbitrary document-sized allocation or background artwork read is triggered by this tab.

## Surface islands: equal area, different spatial structure

Opt into **Explore surface islands (geometric study)** below the existing
brush swatches. This uses the same exact selected 128² height map and
source digest, including a previously captured native paper or explicitly
declared numeric PNG. It is independent of the brush stamp, pressure,
sizing, fiber axes, paint, backing and live Wet Material relief-skimming.
It never changes the selected map or artistic tool.

For each integer cut (c) from 0 through 256, the upper-area count is
`A(c) = sum of [height >= c]` over the 16,384 equal-area cells.
Every tied sample is included; 0 is all upper and 256 none. The graph
is an exact empirical complementary height distribution, rather than an
interpolated curve through arbitrary quantiles. It is shown on the
fixed code x-axis (0–256) and an absolute upper-area y-axis (0–100%).
These source codes are dimensionless, not measured micrometers.

At the chosen cut, the current arrangement is shown beside a synthetic
control which would result from sorting all the same original heights
in ascending row-major order. Its mask can be obtained exactly from the
upper-cell count alone, without sorting or altering the source. The
complete height histogram and every possible cut count are identical.
The spatial allocation need not be: both classes have independently
reported four-neighbor component counts, largest island and exact cell
counts. Unlike pairs along x and y count internal differing adjacent
codes in the binary mask; diagonals and tile-boundary wrapping are
excluded. These are grid descriptors, not physical perimeter, actual
fiber orientation, fractal dimension, connected three-dimensional
porosity, measured roughness parameters, or contact under load.

For example, a half-upper checkerboard and a half-upper horizontal
band have equal above-cut fraction and identical height histogram.
At a cut between the two heights the checkerboard has 8,192 single-cell
upper islands and 8,192 single-cell lower islands, with 16,256 unlike
pairs on each axis. The band has one island of each class and only
128 unlike y pairs. This deliberately isolated comparison helps an
artist reason about broken coverage patterns such as scumbling without
equating area alone with the appearance of real pigment or transfer.

Primary research context:

- Lee, Kim, Lee & Kim (2025), [Fractal Geometry: Surface Characterization
  of Printing Paper](https://doi.org/10.3390/fractalfract9020123),
  full text §1 Figure 1 and §§3.3–3.4. Measured printing-paper work
  distinguishes spatial complexity from simple roughness statistics.
  The present grid metrics are not their fitted fractal estimator.
- Das & Bhattacharya (2008), [Impact of Surface Topography on Print Quality
  in online Coated Folding Box Paperboard](https://ippta.co/wp-content/uploads/2021/01/2008_Issue_4_IPPTA_Articel_07.pdf),
  pp. 127–129, uses measured surface bearing-area curves derived from
  cumulative height distributions in controlled print trials. Our
  numerical count uses no physical height scale, profilometric filter
  or measured functional descriptors from that study.
- Oittinen & Saarelma (1993), [Basic Principles Related to the Influence
  of the Paper Surface in Printing](https://www.imaging.org/common/uploaded%20files/pdfs/Papers/1996/RP-0-66/2177.pdf),
  original annual conference full paper, distinguish initial spatial
  contact from spreading, deposition and splitting, and discuss how the
  size distribution of contacting and noncontacting regions contributes
  to print noise. No ink-transfer equation, pressure/contact force
  relationship or optical calibration is imported here.

This is geometry, not a physical scumble or printing model. It cannot
derive actual porosity, stiffness, wetting or transferred pigment. The
optional calculation performs no new artwork, paper-plugin or GPU
readback. Disabled means no result buffers or calculation. When enabled,
the 257-count curve is cached by exact existing height digest and the
two 128² masks by digest plus cut. Each partition traverses its finite
tile, with at most 16,384 entries in its visited flags and traversal
stack; the two partitions are evaluated sequentially. No whole-artwork
allocation, file, pressure setting, history, pigment or material ledger
is touched. The native controls and existing native stock/picture
capture path have focused exact source fixtures.
