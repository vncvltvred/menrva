# Munsell colour atlas

Open the normal Colors panel and select the **Munsell** tab. The atlas starts
at the nearest displayable Munsell reference to your current colour. Its
current swatch, HEX and CIEDE2000 difference remain separate from the chip
you are browsing.

- Choose one of ten hue families, then a 2.5, 5, 7.5 or 10 hue page.
  The neutral axis (N) is available independently and on the hue pages.
- The rows are Munsell value (lighter at the top); the columns are chroma.
  Blank cells are absent from the source atlas. Scroll in either direction
  to explore the actual sparse lattice, including chroma 38 where present.
- Click a chip to inspect its notation and approximate sRGB HEX/RGB. The
  existing brush colour is unchanged until you choose **Use color**.
  **Copy HEX** copies the displayed code.
- A crossed chip is a real tabulated reference outside the sRGB gamut. It
  can be inspected or copied; **Use clipped approx.** explicitly selects the
  clipped RGB, rather than silently claiming an accurate physical match.
- Arrows, Home and End navigate actual chips with keyboard focus; Enter
  commits a displayable candidate. The ordinary panel close behaviour
  leaves unapplied candidates behind. Opacity is not part of the atlas.

The same widget is available in the desktop docked, floating and compact
pickers, including existing background/gradient/animation colour ownership.
The established Classic, Disc, Harmony, Value and Palettes models remain
available. This change does not add a native Android or iPad picker.

## Colour science

This is a discrete reference atlas, not a new continuous HSV model.
The package contains the 2,734 chromatic entries in the historical Munsell
renotation real-colour dataset (40 hue leaves), plus 11 separately calculated
ideal neutrals. It excludes extrapolated imaginary chromatic values.

The renotation's Illuminant C xyY values are transformed to D65 via Bradford
chromatic adaptation, with the historical luminance normalization applied
once. Linear RGB gamut is checked before sRGB encoding and clipping. Nearest
matching minimizes CIEDE2000 on the actual quantized sRGB display codes and
uses stable canonical tie order. RGB/HEX is an approximate device-independent
sRGB representation, not a pigment recipe, physical chip measurement, or
absolute monitor calibration.

Sources, numerical provenance, immutable pinned dataset revision and license:
[dataset provenance](../crates/core/src/munsell-data-PROVENANCE.md),
[dataset license](../crates/core/src/munsell-data-LICENSE.txt).
The source data are bundled offline; opening the picker never makes a network
request. Its reference table and derived Lab coordinates are initialized once.

## Verification

The source tests cover atlas cardinality, canonical hue/neutral notation,
unique reference IDs, published numerical color-difference examples, gamut
flagging and nearest matching. Desktop tests cover real sparse chart
coordinates, explicit candidate/approximation state, and the actual docked
egui widget's colour/history/background ownership.

Development qualification on Linux x86_64: locked real desktop type-check
(including test code) passed. Standalone core tests passed 5/5, including
malformed-data fail-closed controls. All 2,734 chromatic HEX conversions and
gamut flags matched an independently derived Bradford/sRGB matrix reference.
There are 1,526 in-gamut chromatic references, 1,208 marked out of gamut and
11 ideal neutral references, all browseable.

All four focused desktop native tests passed, including the actual egui
pointer-driven docked tab, selected-color ownership and background/history
isolation, plus keyboard navigation and actual egui clipboard commands.
The desktop-native test was compiled with the same source and locked
dependencies using only the desktop library output of the shared core
(the unrelated mobile dynamic library was omitted for that test build due
to the available temporary disk budget). The original Cargo manifest and
lock file are unchanged.

To reproduce the data, provide the exact pinned upstream source and license
files named in the provenance, and run:
```sh
python3 tools/import-munsell.py /path/to/real.py /path/to/COLOUR-LICENSE
```
It checks all three immutable SHA-256 hashes and parses numeric literals
without executing upstream Python.

The complete desktop colours-module regression cohort (14 tests, including
the four new tests) passed. The ordinary colour-button flow and pop-up palette
integration also passed their existing native tests (16 desktop tests total).

## Colour Study

From the atlas, choose **Study** to focus on the staged reference without replacing your selected colour. Return with **Atlas** or commit using **Use color**. The notation field accepts exact Munsell references, including neutral notations such as N5 or N 5/0 and common spacing/case variants. Missing references are never rounded or fabricated.

- **Compare:** display the current and staged colours together, with HEX/RGB and display-space ΔE00. Choose N2, N5, N8 or same-value neutral surroundings without altering either colour.
- **Value, Chroma, Hue:** explore genuine available references along one axis while fixing the other two. Neutrals have no hue; unavailable references remain missing.
- **Gamut alternatives:** inspect the highest available in-gamut chroma below the target on the same H/V leaf, or the globally nearest in-gamut unquantized reference. Global matches may shift hue or value. Selecting a suggestion stages it without committing.
- **Context and Appearance Labs:** explore fixed source RGB against editable grounds and shapes, or evaluate CAM16 appearance correlates (J, C, h, Q, M, s) under explicit viewing conditions. These are numerical studies, not individual perceptual predictions or calibrated monitor/print proofs. Display sRGB/D65 is assumed unless specified otherwise.
- **Copy and save studies:** export exact notation, HEX and gamut status, with clipped previews explicitly marked. Save only genuine in-gamut RGB references to ordinary palettes in canonical order, split into groups of 30 without duplicates, overwrites or changes to the default palette.
- **Additional colour tools:** Canvas Information proof diagnostics, encoded RGB/linear-light/OKLab gradient interpolation, perceptual image-palette medoids, native palette notes, discrete Munsell harmony, layer-opacity comparisons, non-destructive value masses and colour-vision models. Interpolation and compositing do not simulate physical pigment mixtures.

The atlas preserves the original Illuminant C xyY measurements and corrected relative-Y alongside Bradford-adapted D65 XYZ/Lab. Eleven ideal neutrals are explicitly marked; exact source identity and gamut warnings remain distinct from quantized RGB previews and nearest-colour inference.

Appearance Lab predicts only the two actual nominal sRGB display codes under
its shared hypothetical D65 adopted white (relative XYZ, nominal Yw=100).
The opt-in managed current reference can produce one code through a built-in
D65 RGB matrix or the document's exact owned RGB/press ICC's D50 profile
connection space (PCS, Y=1). The chart separates that conversion white and
any raw media-white tag from the actual model adopted white. It does not
reinterpret PCS coordinates as CAM16 operands or treat the ICC tag as a
measurement of the paper/monitor in use. The existing nominal display-white
exception is also explicit when an encoded white is shown as white rather
than the converted PCS value.

**Copy appearance report** records the exact two input codes, atlas
notation and clipped-preview status, current conversion route with available
owned ICC source-byte SHA-256 and white metadata, exact adopted white and
declared viewing conditions, full numerical correlates, and the separately
marked original atlas source. **Copy current reference** records only the
managed current code and conversion provenance, never a CAM16 condition.
**Copy source data** preserves its separate original source TSV regardless
of managed profile or model conditions. None changes the brush, profile,
selected reference or artwork; no actual pigment or monitor measurement is
inferred. See [ICC's explanation of D50 PCS and media white](https://www.color.org/whyd50/)
and [ICC.1:2022](https://www.color.org/specifications/ICC.1-2022-05.pdf)
for the provenance distinction.

Numerical validation covered 2,734 physical renotation rows, 2,745 adapted XYZ/Lab entries (maximum absolute difference 4.36e-8), and 28,134 CAM16 comparisons (maximum non-hue difference 2.246e-10; hue difference 2.126e-7 degrees). See Li et al. (2017), [Comprehensive color solutions: CAM16, CAT16 and CAM16-UCS](https://doi.org/10.1002/col.22131).

### Tests

Eight standalone color-kernel tests passed, including all 2,745 canonical
notation roundtrips and absent-coordinate refusal. An independent
numerical derivation checked all 1,537 in-gamut identity matches and all
1,208 outside-gamut nearest source IDs; maximum ΔE disagreement was
approximately 6.11×10⁻⁹. All same-leaf lower-chroma search outcomes agreed,
and the earlier 2,745 RGB/gamut display table remained unchanged.

The optimized Linux native colors suite passed all 16 tests, including
the six Munsell tests. The actual Studio pointer/text-entry test verified
notation Find, TSV clipboard output, real persistent 40-hue palette
export into 30+10 slots, repeat no-op and out-of-gamut exclusion; the
brush, opacity and default palette remained unchanged. Both existing
ordinary color-button and pop-up palette integration tests passed.
The pop-up test repeated successfully after an unrelated background EGL teardown warning on
the first run.
