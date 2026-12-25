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
