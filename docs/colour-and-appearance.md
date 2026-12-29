# Colour, appearance and the Munsell atlas

A chart chip, an encoded screen colour, a recorded measurement and a spectral reflectance answer different questions. Start with the historical discrete renotation and its working colour key. Move to context, colour-distance and uncertainty comparisons only after defining the appropriate source. The spectral exercises admit explicit illuminant, observer and reflectance records; no displayed RGB value stands in for a measured paint spectrum.

**A working comparison:** stage two real atlas references, keep the brush unchanged, and inspect the codes on a neutral ground. If the question concerns the observer or illuminant rather than the screen codes, move to the recorded-measurement or spectral route. The source and display quantities remain separate in all receipts.

## In this chapter

- [Munsell colour atlas](#munsell-colour-atlas)
- [Munsell Solid](#munsell-solid)
- [Munsell range, colour key and local estimates](#munsell-range-key-research)
- [Munsell context, chroma and numerical distance](#munsell-context-and-metrics)
- [Colour measurement, appearance and spectral comparisons](#munsell-measurement-research)
- [Spectral Pair Lab — explicit imported numerical data](#munsell-spectral-pair)
- [Spectral grid sensitivity — a recorded-sample holdout experiment](#spectral-grid-sensitivity)
- [Paired-illuminant spectral mismatch attribution](#spectral-mismatch-attribution)
- [Optical studies: Context, Spatial mix and Planes](#optical-studies)
- [Fixed RGB-bin means for large perceptual palettes](#perceptual-palette-fixed-bin-means)

<a name="munsell-colour-atlas"></a>

## Munsell colour atlas

Open the **Munsell** tab in Colors. The first view selects the displayable reference nearest the current brush colour. Keep that colour, HEX and CIEDE2000 comparison visible while browsing or staging another chip. Applying a sample is a separate action.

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

<a name="munsell-colour-atlas--colour-science"></a>

### Colour science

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

<a name="munsell-colour-atlas--verification"></a>

### Verification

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

<a name="munsell-colour-atlas--colour-study"></a>

### Colour Study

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

<a name="munsell-colour-atlas--tests"></a>

#### Tests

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

<a name="munsell-solid"></a>

## Munsell Solid

The atlas displays a single hue leaf of the admitted renotation. **Solid** presents the same references in three complementary diagrams:

- **Tree**: the neutral value axis runs from N0 (ideal black) to N10 (ideal
  white). Hue rotates about that axis. Chroma moves outward, with unequal
  branch lengths derived from actual source entries at each value. Rotate
  the orthographic view, inspect ten principal hue axes plus the active hue,
  or show all forty. This is a discrete sampled tree, not a smooth RGB/HSV
  sphere, an analytic physical gamut boundary, or a reconstructed book plate.
- **Slice**: fix a value, then examine the forty hue rays and concentric chroma
  intervals at that value. N0 and N10 contain the neutral reference alone.
- **Section**: inspect two opposing hue leaves around the neutral spine, with
  actual chroma and value positions within each leaf.

All three views use the same canonical table identity. Choosing a sample
stages it; the existing explicit **Use color** owner commits it. Out-of-sRGB
entries are separately marked as such; their preview is not a claim of
reproducing physical paint. **Displayable** and **Outside** filters never
manufacture entries or alter the scale of the source topology. The atlas's
existing exact notation, source data, gamut alternative, palette and color
study workflows remain available.

The core separately indexes the maximum actual source chroma, maximum
in-gamut reference chroma, counts and possible gamut reentry at each H/V
coordinate. A missing reference is not an extrapolated color. An exact
opposite lookup requires the same declared value/chroma and never assigns
hue to an ideal neutral. The admitted database has 2,734 chromatic renotation
targets and 11 ideal neutral-axis entries, not individually measured modern
physical book chips.

Historical conventions: Albert H. Munsell's original [Atlas chart A](https://en.wikisource.org/wiki/Page:Atlas_of_the_Munsell_color_system.djvu/11),
[chart C](https://en.wikisource.org/wiki/Page:Atlas_of_the_Munsell_color_system.djvu/13),
[horizontal mid-value section](https://en.wikisource.org/wiki/Page:Atlas_of_the_Munsell_color_system.djvu/31),
and [A Color Notation](https://www.gutenberg.org/files/26054/26054-h/26054-h.htm).
Modern source and limits: [RIT Munsell Color Science Laboratory educational
resources](https://www.rit.edu/science/munsell-color-science-lab-educational-resources).
No original scanned color plate is reproduced. Numerical source geometry and
display gamut are explicitly distinct; actual monitor calibration and
physical pigment appearance require independent measurement.

<a name="munsell-range-key-research"></a>

## Munsell range, colour key and local estimates

A Munsell hue leaf is not a rectangle. Its outer chroma boundary changes with value, and the admitted renotation contains gaps. Range makes that asymmetry easier to examine without replacing the exact chart with a continuous wheel.

<a name="munsell-range-key-research--establish-a-working-key"></a>

### Establish a working key

1. Open **Colors → Munsell → Solid → Range**.
2. Inspect the 40 × 11 hue/value grid. Restrict hue, value and chroma to the desired working range.
3. Compare the available chromas and gamut status at each coordinate. The maximum source chroma need not equal the maximum displayable chroma.
4. Pin up to twelve displayable references. Save the chosen palette with its source note.

The palette consists of actual admitted reference codes. A staged reference is independent of the currently selected brush colour until the explicit apply action.

<a name="munsell-range-key-research--exact-references-versus-estimates"></a>

### Exact references versus estimates

A chart substitution must identify a real entry. For continuous exploration, Local Estimate interpolates only supported local neighbourhoods. An estimate remains a derived result, not a new entry in the historical renotation. Neither an absent cell nor a clipped display approximation gains the identity of a physically measured chip.

The source atlas has 2,734 chromatic references and eleven calculated ideal neutrals. See the [atlas and source verification](#munsell-colour-atlas), [solid topology and historical context](#munsell-solid), and [dataset provenance](../crates/core/src/munsell-data-PROVENANCE.md).

<a name="munsell-context-and-metrics"></a>

## Munsell context, chroma and numerical distance

The following independent studies share the atlas but answer different questions. None commits a brush colour or invents a new renotation entry.

<a name="munsell-context-and-metrics--equal-y-chroma-paths"></a>

### Equal-Y chroma paths

In Munsell Study → Chroma, expand **Equal-Y chroma paths** with an exact displayable chromatic atlas reference staged. Select a percentage toward neutral using presets or ±1% controls, then compare two derived screen-code samples. Neither path is the discrete Munsell chroma ladder: these are separate numerical constructions, not additional atlas references, measurements, paint formulas, or modifications to the selected color. An outside-sRGB source is refused rather than admitted via its clipped preview. A neutral source has no chromatic hue and is refused. The neutral endpoint of either valid path also has undefined hue.

The same exact atlas **display** sRGB8 code is the source for both routes, not its unquantized renotation XYZ. Decode using the IEC sRGB transfer, take the precise linear sRGB-to-CIE XYZ D65 matrix and its white axis (Yw ≈ 1), then let Y be the relative luminance of the source. Both paths begin at the exact decoded source and end at the same equal-channel neutral.

- **Linear light:** for neutral fraction t, interpolate each linear channel toward Y: rgb(t) = (1−t) rgb₀ + t (Y,Y,Y). The resulting relative Y is constant apart from floating-point noise. Convert the resulting XYZ to CIELAB. Neither the CIELAB chroma nor its hue angle need decrease or remain fixed at the same rate as the other path.
- **Fixed Lab hue:** convert the same source to nominal D65 CIELAB, hold L* constant, then scale a* and b* by (1−t). The mathematical h_ab is constant until the neutral endpoint; C* contracts directly with (1−t). Convert the target back to linear sRGB via the existing CIELAB inverse and D65 matrix. Matrix/inverse numerical roundoff is separate from quantization. No target outside nominal sRGB is clipped into a displayed sample; it has no swatch.

Both share nominal L*/Y, not guaranteed identical luminance after RGB8 quantization, actual screen luminance, brightness, or perceived lightness. Hue angle is the CIELAB numerical atan2 coordinate; signed differences are circular in [−180°,180°), not Munsell hue units. Fixed CIELAB angle is not a guarantee of constant perceived hue. The separately shown code Y derives from decoded RGB8. The copy receipt preserves the staged reference identity, exact input code, both prequantized paths, actual admitted code Lab/Y, and undefined or refused states at 0/25/50/75/100% plus the selected percent without duplicates. No extrapolated spectrum or actual pigment is inferred, and no selected brush, palette, canvas or original reference is changed.

**Scientific motivation:** Hue appearance and purity are known to interact. The CIE [Abney phenomenon](https://cie.co.at/eilvterm/17-22-070) concerns how perceived hue can change under purity variation at fixed dominant wavelength; the specific experiments used controlled spectral stimuli and observing conditions, not these numerical RGB code ramps. See Kurtenbach, Sternheim & Spillmann (1984), *Change in hue of spectral colors by dilution with white light (Abney effect)*, JOSA A 1, 365–372, [DOI](https://doi.org/10.1364/josaa.1.000365), and Mizokami, Werner, Crognale & Webster (2006), *Nonlinearities in color coding: compensating color appearance for the eye's spectral sensitivity*, Journal of Vision 6(9), 996–1007, [DOI](https://doi.org/10.1167/6.9.12). This teaching exercise compares the arithmetic properties of two display-code coordinate constructions; it does not reproduce those experiments or simulate/predict an individual hue shift, observer adaptation, perception threshold, actual spectral purity or calibration. Source matrix and transfer follow the app's existing [W3C precise color conversion code](https://www.w3.org/TR/css-color-4/#color-conversion-code).

<a name="munsell-context-and-metrics--familiar-shape-neutral-adjustment"></a>

### Familiar shape neutral adjustment

In Munsell Study → Context Lab, expand **Familiar shape neutral adjustment**. This is an independent original painter exercise. Two simple static silhouettes use the same fixed neutral sRGB ground and equal opaque foreground area (126 of 576 cells each). Choose a shared target L* (50, 60 or 70), then select the fruit or geometric control and adjust a* / b* individually until each looks neutral to you. Each click moves the selected target by one CIELAB unit (±20 maximum on either axis); resetting one does not reset the other, and swapping positions does not exchange the authored values. Numeric settings start hidden; reveal or copy them whenever useful. No reference, brush, palette, artwork or other Context Lab field is changed.

This teaching exercise was inspired by familiar-object achromatic adjustments studied by:

- Hansen, Olkkonen, Walter & Gegenfurtner (2006), *Memory modulates color appearance*, Nature Neuroscience 9, 1367–1368. [DOI](https://doi.org/10.1038/nn1794).
- Olkkonen, Hansen & Gegenfurtner (2008), *Color appearance of familiar objects: effects of object shape, texture, and illumination changes*, Journal of Vision 8(5):13. [DOI](https://doi.org/10.1167/8.5.13).

These authors examined adjustments to familiar natural-object images and controls, finding object-related chromatic shifts under their particular experimental conditions; naturalness and texture matter. In particular, the latter study reported no effect for its outline-only condition. Here the banana-like crescent and rectangle are original simplified geometric cell silhouettes, not research images, photorealistic stimuli, or matched contours. Both share foreground and background areas, not all spatial statistics. A difference is not expected or required for these simplified shapes. The exercise neither estimates an individual memory-color index nor predicts a result, tests vision, measures observer bias, reproduces an experiment, or calibrates the screen. A personal adjustment, including no difference, is simply an observation; it is not clinical or psychophysical evidence.

The numerical settings are nominal display CIELAB with the sRGB D65 reference white (Yw=1), not measured color or Munsell notation. Use the app’s existing CIELAB inverse, precise D65 XYZ-to-linear-sRGB matrix and IEC sRGB transfer ([W3C conversion code](https://www.w3.org/TR/css-color-4/#color-conversion-code)). The bounded design refuses nonadmitted settings rather than clipping. It draws exact opaque RGB8 codes; the separately calculated nominal Lab of those quantized codes can differ from the targets, including small lightness differences despite the common nominal L*. The copy receipt retains both exact integer targets, actual RGB8 and its numerical Lab, position, cell counts, fixed ground, and the authored a*/b* difference. It contains no inferred typical color, calibration or observer score.

<a name="munsell-context-and-metrics--patterned-surround-study"></a>

### Patterned Surround Study

In the Munsell Study Context Lab, set two displayable stored atlas grounds A/B. Stage a displayable center and expand **Patterned surround study**. Compare the split plate with rows, columns or checks and three static pitches. The same center occupies the same sixteen cells in both; the remaining 128 cells contain exactly sixty-four of each stored ground. The circle controls, selected brush, atlas reference and palette remain independent. A clipped/outside-sRGB center is not admitted; choose a valid atlas target.

The paired plates are original static painter exercises inspired by evidence that perceived color can depend on the spatial distribution of surrounding chromaticities, not just their individual values or average. The studies below used controlled chromatic stimuli and observer measurements, not these plates. There is no predicted illusion, personal visibility threshold, individual equiluminance, flicker, psychophysical scoring or calibrated display claim.

- Monnier & Shevell (2003), *Large shifts in color appearance from patterned chromatic backgrounds*, Nature Neuroscience 6, 801–802. [DOI](https://doi.org/10.1038/nn1099).
- Monnier & Shevell (2004), *Chromatic induction from S-cone patterns*, Vision Research 44, 849–856. [PubMed](https://pubmed.ncbi.nlm.nih.gov/14992830/).
- Shevell & Monnier (2005), *Color shifts from S-cone patterned backgrounds: contrast sensitivity and spatial frequency selectivity*, Vision Research (2005). [DOI](https://doi.org/10.1016/j.visres.2004.11.013).

The arithmetic mean is a separate nominal display-code exercise. Decode each exact atlas display sRGB code to linear light (IEC sRGB transfer, [W3C precise linear RGB/D65 matrix](https://www.w3.org/TR/css-color-4/#color-conversion-code)). The mean equals (64 A + 64 B + 16 center)/144 per linear channel; relative Y is the corresponding CIE D65 Y on Yw=1, not Munsell Value. Encode this mean only for the separate swatch. This is not a pigment mixture, prediction of optical blending or perceptual match. Different viewer/display conditions can produce different observations. Copy records both plate roles, exact source notation/HEX, geometry/pitch, cell counts and the numerical mean.

<a name="munsell-context-and-metrics--optional-hyab-supplement-for-large-numerical-color-differences"></a>

### Optional HyAB supplement for large numerical color differences

The same-condition A/B report can optionally include **HyAB**, the hybrid
metric in Abasi, Amani Tehran & Fairchild, *Distance metrics for very large
color differences*, [DOI 10.1002/col.22451](https://doi.org/10.1002/col.22451),
[author paper, Eq. 3](https://markfairchild.org/PDFs/PAP40.pdf#page=4).
The authors studied observers' comparative judgments for large CIELAB
differences, often on the order of ten or more units. HyAB separates
lightness magnitude from Euclidean distance in the a*, b* plane:
`abs(ΔL*) + hypot(Δa*, Δb*)`. It is an additional research metric, not a
replacement for standard ΔE00/ΔE76, an automatic switch based on distance,
a claim of individual salience, or a calibrated detection/acceptance threshold.
Only compatible recorded A/B conditions/protocols admit it; the copy report
includes its two numerical parts only when selected. Atlas comparisons and
discrete nearest-target ranking remain exclusively the existing ΔE00 route.
For example, differences (12,8,6) and (0,18,0) have ΔE76 about 15.62 and 18,
but HyAB 22 and 18. This is a difference in mathematical ordering, not a
prediction that any particular person will rank them that way.

<a name="munsell-measurement-research"></a>

## Colour measurement, appearance and spectral comparisons

Choose the comparison according to the actual available data. The nominal screen RGB code, source atlas coordinates, declared tristimulus measurements and spectral reflectance are not interchangeable.

| Question | Tool | Required distinction |
| --- | --- | --- |
| How far apart are two encoded screen colours? | [Atlas Study](#munsell-colour-atlas) | Quantized sRGB codes under the stated reference white |
| How do two declared colour measurements compare? | Measurement Lab and [optional HyAB](#munsell-context-and-metrics--optional-hyab-supplement-for-large-numerical-color-differences) | Compatible recorded protocols and conditions |
| How does the numerical appearance model respond to viewing conditions? | [Appearance Lab](#munsell-colour-atlas--colour-study) | Hypothetical adopted white, adapting luminance, background and surround |
| How do two passive reflectances respond under an imported light and observer? | [Spectral Pair Lab](#munsell-spectral-pair) | Complete admitted wavelength grids and verified observer identity |
| How sensitive is the result to spectral sampling or illumination? | [Grid sensitivity](#spectral-grid-sensitivity) and [mismatch attribution](#spectral-mismatch-attribution) | Recorded-sample reconstruction versus signed wavelength attribution |

<a name="munsell-measurement-research--detached-uncertainty-and-repeatability"></a>

### Detached uncertainty and repeatability

For a same-condition admitted A/B pair, expand **Declare scalar standard uncertainty (optional)** and choose one CIELAB coordinate. Supply both nonnegative standard uncertainties in that coordinate's units and an explicit correlation between −1 and +1. Empty input is unknown, not zero. The difference's standard uncertainty comes from the two variances and their covariance; the declaration is not transferred from another coordinate system.

**Propagate declared Y uncertainty to L* (optional)** requires two original admitted XYZ records, not Lab-derived Y. Supply relative-Y uncertainties and correlation under an explicitly fixed common Yn=100. The first-order tangent estimate can be inadequate near a physical bound or for large uncertainty. **Paired scalar repeatability (optional Type A study)** requires two original XYZ or two original Lab records and 2–32 entered matched reading pairs. Confirm that runs are independent under the declared common condition and protocol. The result concerns the mean of the entered differences and is not an uncertainty estimate for the original records or an instrument certification.

Changing the admitted pair or coordinate clears the corresponding detached declarations. Copy reports separately; no automatic transfer between studies. See [scalar uncertainty](../desktop/src/colours/munsell_picker/study/measurement/uncertainty.rs), [Y propagation](../desktop/src/colours/munsell_picker/study/measurement/y_uncertainty.rs), and [paired repeatability](../desktop/src/colours/munsell_picker/study/measurement/repeatability.rs).

<a name="munsell-measurement-research--what-the-source-must-establish"></a>

### What the source must establish

The historical Munsell renotation preserves Illuminant C xyY and corrected relative-Y separate from adapted D65 data and quantized display codes. An imported ICC profile provides a conversion route; its media-white tag does not constitute a measurement of the actual paper or monitor. The CAM16 display study evaluates two nominal display codes. The spectral CAM16 route instead uses sampled XYZ derived from a compatible admitted observer and its computed diffuser white.

The spectral import retains the source label, method, exact file identity and grid. For standardized sampled CIE XYZ/Lab, use an admitted original CIE observer file; generic numerical functions remain generic. Spectral CAM16 has its own stricter 1931 2° observer requirement. The [Spectral Pair Lab reference](#munsell-spectral-pair) gives the exact file format, source hashes, external CIE table requirements, formulas and tests.

<a name="munsell-measurement-research--research-boundaries"></a>

### Research boundaries

Neither numerical distance nor a model appearance correlate establishes an individual's visual threshold. A painted RGB code cannot identify a unique real reflectance, pigment mixture or physical illumination. For the mathematical references, see [CAM16](https://doi.org/10.1002/col.22131), [CIE colorimetry](https://www.cie.co.at/publications/colorimetry-part-3-cie-tristimulus-values-2), [ICC profile connection space](https://www.color.org/whyd50/) and the detailed study pages linked above.

<a name="munsell-spectral-pair"></a>

## Spectral Pair Lab — explicit imported numerical data

**Source-ready, native qualification pending.** Open **Munsell → Study → Measurements → Spectral Pair Lab** to compare imported numerical data. Measurement Lab accepts declared tristimulus values; Context/Optics explores screen stimuli; CAM16 uses hypothetical appearance conditions; Shadow and Solid have distinct purposes. Spectral Pair never changes atlas, brush, palette, ICC/profile, paint film, geometry or artwork. Neither a hue label nor RGB supplies a pigment, physical light, thickness or spectral reflectance.

<a name="munsell-spectral-pair--input-and-real-ownership"></a>

### Input and real ownership

Select A/B reflectance, reference SPD, optional alternate SPD, reference observer, and optional alternate observer. Use an actual regular local CSV file, chosen explicitly or typed path, with an artist's source label. No data fetch or built-in physical sample. Each import attempts a new immutable typed source; only a successful import replaces that slot. Failed imports preserve both prior receipt and prior calculated result. Changes to draft fields are not applied to admitted sources; the panel labels the admitted source and its exact SHA256 separately. Clear is explicit. Recalculate after successful replacement; no stale combinations.

For generic user files, use one exact header and 81 ascending rows (380,385,…,780 nm). No gaps, interpolation, repeated wavelengths, extra columns, NaN or hidden metadata. Maximum 128 KiB; regular file checked before and after open, existing safe Unix nonblocking fd opening, bounded byte read; no book/image/clipboard scanning. Fields:
- reflectance: `wavelength_nm,reflectance_fraction` (finite 0..1) or `wavelength_nm,reflectance_percent` (finite 0..100, normalized once).
- relative illuminant power: `wavelength_nm,relative_spd` (finite nonnegative, positive values present, bounded up to 1e12).
- three nonnegative matching functions: `wavelength_nm,x_bar,y_bar,z_bar` (each channel finite in 0..1e6 and positive somewhere on the common grid). These user-declared functions are not automatically CIE data even if the file label claims it.

Both reflectance files require explicit passive opaque/nonfluorescent/non-emissive scope. They need the same declared specific instrument/setup/geometry, backing and UV, all reported, and same origin type. “Declared measured values” are not independently verified instrument readings. “Authored synthetic exercise” is explicitly not measured. The other two table types carry a declared source label and independently hashed original numeric bytes. No default standard or custom data inserted. The separate
[Spectral grid sensitivity](#spectral-grid-sensitivity) experiment retains
real wavelengths from this complete record, then estimates omitted rows
inside the same endpoints without importing, replacing or authenticating
a reconstructed spectrum. Import requirements are unchanged. The
[Paired illuminant mismatch attribution](#spectral-mismatch-attribution)
keeps both admitted SPDs and the same observer, decomposing signed linear
per-wavelength changes in within-condition mismatch without a spectral
correction or a standardized metamerism index. The separate Pigment Lab
[Visible fluorescence study](pigment-and-optical-models.md#visible-fluorescence-study) models an
explicitly hypothetical longer-wavelength redistribution as outgoing
power; it does not relax this lab's passive/nonfluorescent admission.

<a name="munsell-spectral-pair--official-datasets-optional-and-not-bundled"></a>

### Official datasets, optional and not bundled

If the actual raw original CIE CSV is supplied by the user, the source's hardcoded SHA256 recognition is from CIE-published metadata for only six exact versions. It accepts the headerless original format only if the full raw SHA matches, the role and complete original grid validate, values are present in supported columns, and the fixed common computation grid can be extracted exactly. For known CIE 1964 only the documented unsupported z-bar tail at ≥560 nm may use NaN→0 and only with the exact original recognized SHA. Generic NaN is always refused. C and D65 metadata description/column bounds differ; validated exact original bytes must match one enumerated grid, and the receipt reports actual original grid. No arbitrary file renamed as CIE passes the branch. No original CIE data bytes are distributed with this code, downloaded, reconstructed from source snippets, or claimed sampled already. Actual original-file end-to-end admission requires the supplied raw file; metadata-only identity branch is not yet qualified against a real original file. Synthetic standard claims fail; generic strict-format processing has its own native tests.

CIE original numerical datasets are separately CC BY-SA 4.0 International; DOI metadata and attribution displayed upon exact original SHA recognition. [Dataset index](https://www.cie.co.at/data-tables), [license](https://creativecommons.org/licenses/by-sa/4.0/). Optional source DOI links are user-clickable in the UI; no network action occurs without the user's own click in the application.

| Original file / DOI | Published metadata SHA256 |
|---|---|
| CIE_xyz_1931_2deg.csv, [CIE 1931 2°](https://doi.org/10.25039/CIE.DS.xvudnb9b) | fa663e3535a7e0763a745993a1f0a192eb0275ac46ad2d1befd7626841e713c1 |
| CIE_xyz_1964_10deg.csv, [CIE 1964 10°](https://doi.org/10.25039/CIE.DS.sqksu2n5) | 1b27fd4e8ca1167b47c3a6aee3aafe56abc57eae51fa20032cb83704224a27dc |
| CIE_std_illum_A_1nm.csv, [illuminant A](https://doi.org/10.25039/CIE.DS.8jsxjrsn) | 61ef23fe146b8b665c74706717ab28cec7db6c9022993490bdc71991f43cb59b |
| CIE_std_illum_D50.csv, [illuminant D50](https://doi.org/10.25039/CIE.DS.etgmuqt5) | b23049c6f7b266c1c1fbe147aa271e8930ca02d6e569c5ae1804c036faea4193 |
| CIE_std_illum_D65.csv, [illuminant D65](https://doi.org/10.25039/CIE.DS.hjfjmt59) | e76f210bffff3d552ef7113025da5f325d5dfec200dd4b878b1a2f3a507032cb |
| CIE_illum_C.csv, [historical illuminant C](https://doi.org/10.25039/CIE.DS.mjdd2enu) | 51c53bf065345fc1fb9d50aff40fb0a2ce370bcf35121a3dc4bafc0888602f0b |

University of Eastern Finland's actual historical matte/glossy Munsell spectra expressly limit their use to research and do not grant commercial licensing; none bundled ([source](https://sites.uef.fi/spectral/databases-software/munsell-colors-matt-spectrofotometer-measured/)). This app permits an authorized user's own measurements/values only and imports no institution's protected sample scans. RIT numerical renotation is not a reflectance table of measured present-day cards; no such spectrum is inferred from its xyY. No external experimental book plates or copyrighted images are reproduced.

<a name="munsell-spectral-pair--calculation-and-limitations"></a>

### Calculation and limitations

On the common equal-weight wavelength grid let L(λ) be the actual imported relative SPD and functions c₁,c₂,c₃. For ordinary passive scalar R(λ) compute weighted sums Σ R L cᵢ over exactly 81 samples, normalizing to the same perfect diffuser reference by k=100/Σ L c₂. Equal 5nm Δλ cancels in this ratio. A global positive SPD scale and a common global positive scale of the function set cancel as well; normalized source maxima avoid overflow without altering energy ratios. Require actual positive stable overlap (normalized denominator ≥1e-12), finite normalized values and bound numeric response at 1e9. Extreme or degenerate inputs refuse. This is a sampled rectangular/equal-spacing approximation, not instrument calibration or proof of every ASTM E308 integration or spectral interpolation method. It never fabricates missing endband or transforms XYZ from another white. Show each relative sample response, exact computed white, signed B–A vector, nonperceptual Euclidean response L2 and exact per-band max/RMS fraction difference.

Only an exact verified original CIE1931 or 1964 matching-function source, with positive suitable reference white, enables sampled CIE XYZ, common-reference-white CIELAB and existing audited numerical ΔE00/76. Generic user inputs provide normalized 3-channel responses, *not* standardized CIELAB or CIEDE2000. The output is a numerical approximation under the stated imported conditions, not a guaranteed perceptual match, metamer index, threshold, personal vision model, physical paint formula, or screen color. Same-reference residual and alternate-condition result are displayed independently. Reference SPD + observer is held fixed; alternate SPD changes only the illumination; alternate observer changes only observer. If both alternates are present, they are separately tested, not combined into a confounded new condition. Neither the two Lab distances nor the generic response differences are universal measures of visibility under disparate adaptation, whites or observers. A computed original C white may differ from the historical atlas's fixed source C white because of actual grid and normalization; this feature never commits a Munsell source lookup or relabels computed white as that exact atlas basis.

Read: [ISO/CIE 11664-3](https://www.cie.co.at/publications/colorimetry-part-3-cie-tristimulus-values-2) regarding spectral sampling and tristimulus values; [CIE 11664-1](https://www.cie.co.at/publications/colorimetry-part-1-cie-standard-colorimetric-observers-0) regarding 2° and 10° observers; [CIE changes in observer](https://cie.co.at/publications/special-metamerism-index-change-observer) and [CIE metamerism terminology](https://cie.co.at/eilvterm/17-23-007) distinguish same-condition matching from alternate conditions. [Original theoretical chromaticity-mismatch boundaries](https://opg.optica.org/josa/abstract.cfm?uri=josa-65-3-327) motivate the independent nullspace test; no envelope/solver is claimed. [NIST surface color](https://www.nist.gov/publications/045-surface-color?pub_id=906902) motivates known geometry and calibrated physical instrument documentation. Earlier reviewed Fairchild third edition and Wyszecki/Stiles second edition distinguish stimulus, colorimetry and appearance; the existing optical and context studies already teach surroundings without changing code. See the deeper physical measurement/data rights research note for full bibliography and the broader 26-mechanism plan.

<a name="munsell-spectral-pair--original-independent-mathematical-control-not-a-fabricated-physical-spectrum"></a>

### Original independent mathematical control, not a fabricated physical spectrum

The test set uses four nonzero bins of *fictional* three-component numerical matching functions (clearly synthetic test only), not a standard observer. Reference scalar SPD weights all unity, first three function rows coordinate unit vectors, fourth all ones. Sample A R=.5, B changes the first three bins to .75 and fourth to .25. Under reference weights A=B=(50,50,50), white=(100,100,100); B differs spectrally (max .25 and RMS 1/18). Alternate SPD doubles the fourth relative weight: A stays 50 in each channel and B becomes 125/3≈41.66667. Alternate observer with only fourth x coefficient doubled instead with reference SPD: white=(150,100,100), A=(75,50,50), B=(62.5,50,50), x-only difference -12.5. Rescaling SPD by 7 preserves responses. Black, ideal diffuser, flat neutral scaling and same-spectrum zero difference are separate gates. All generic outputs explicitly omit CIE Lab/ΔE00 even if the label claims a standard observer. A future real official-CIE numerical fixture requires the independently sourced exact original tables, not fabricated test metadata.

Native tests exercise real temp-file imports through actual buttons, malformed replacement refusing while preserving exact prior admitted receipt/report, valid replacement clearing report and recalculating, independent condition changes, explicit source clear, and actual nested UI route. No actual measured paint or commercial physical sample is claimed from those original mathematical test files. No write to or implicit use of an artist's real canvas; optional explicit copy of the report with source receipts.

<a name="munsell-spectral-pair--spectral-cam16-appearance-separate-calculation"></a>

### Spectral CAM16 appearance (separate calculation)

The Spectral Pair Lab can also calculate CAM16 for the admitted pair, only
when that calculation uses the exact hash-verified CIE 1931 2° observer.
The existing CIE 1964 10° and generic function comparisons remain separate.
Each reference or alternate SPD uses its actual sampled XYZ and normalized
diffuser white (Y=100), not D65 substituted by name. Relative SPD is not
absolute adapting luminance; choose LA, Yb, surround and optional full
illuminant discount as explicit hypothetical viewing conditions. No RGB
reinterpretation, physical relighting, or display color is generated.
The existing display-referred D65 Appearance Lab is unchanged.

Each compatible condition reports J, C, h, Q, M, s for A and B plus signed
within-condition differences. Hue difference is undefined if either hue is
undefined. This is not a universal appearance difference or cross-white
Lab distance. A numerical condition outside the supported CAM16 domain
does not invalidate its independent spectral colorimetry. Changing an
appearance condition clears only that appearance result, while a successful
source replacement clears both reports; a refused import preserves them.
Copy a source/condition receipt explicitly, without touching the canvas.

Model references: [CIE 248:2022 CIECAM16](https://www.cie.co.at/publications/cie-2016-colour-appearance-model-colour-management-systems-ciecam16)
uses the CIE 1931 standard observer; [Li et al. 2017 CAM16/CAT16/UCS](https://doi.org/10.1002/col.22131).
The model correlates are conditional numerical quantities, not an observer's
measured response, a temporal adaptation model, or calibrated lamp/display output.

Additional default tests reject generic observer data (including a claimed
standard name) and the 1964 observer identity. The exact official-file
positive fixtures are kept explicit, not silently skipped by an optional
lookup inside a normal test. They need external original CIE CSV files;
their known hashes and provenance are already documented above. Set
MENRVA_TEST_CIE1931_CSV and MENRVA_TEST_D65_CSV to the exact files and
run the named ignored core test
spectral_appearance_verified_cie1931_d65_and_alternate_spd and native desktop
test munsell_native_spectral_appearance_verified_white_and_independent_viewing_conditions
with the test runner's --ignored argument. A separately selected
spectral_appearance_verified_cie1964_still_refuses fixture requires
MENRVA_TEST_CIE1964_CSV. Missing explicit input fails that selected test;
the app and patch do not bundle or acquire those datasets. The numerical
oracle uses authored ramp reflectances and an authored alternate SPD with
the real standard observer, not measured paint or a real lamp.

<a name="spectral-grid-sensitivity"></a>

## Spectral grid sensitivity — a recorded-sample holdout experiment

Open **Munsell → Study → Measurements → Spectral Pair Lab → Spectral grid sensitivity**. Choose one admitted A or B reflectance and the reference SPD and observer; neither the other reflectance nor alternate conditions is required. Measured-declared or synthetic sources must retain the admitted complete passive method. Reconstructing gaps does not infer or authenticate a higher-resolution physical spectrum.

Choose nominal spacing 5–100 nm in 5 nm increments and an interior phase
(offset from 380 nm, in 5 nm steps, below the nominal spacing). Keep exactly
the original rows whose grid index modulo the stride equals the offset.
Always retain both original 380 and 780 nm endpoints; with an offset or
non-divisor spacing the edge intervals can be shorter. Between every pair
of retained readings, use a convex linear interpolation at the omitted
original 5 nm coordinates. Retained rows and endpoints stay bit-exact;
constant segments stay exact; all interpolated values lie in their two
endpoint bounds. No extrapolated wavelengths, overshooting higher-order
fit, imported coarse spectrum, or fabricated source receipt. A 5 nm
baseline keeps all 81 rows.

Both curves are evaluated with the same unchanged admitted SPD, observer
and existing 81-band equal-spacing weighted sum (not coarse integration).
This deliberately isolates reflectance sampling and reconstruction from
changing quadrature, illuminant, observer, or normalization simultaneously.
Calculation A is the original and B the reconstruction; show same-condition
sampled response/white, signed B−A, max and RMS record differences. Verified original CIE 1931/1964 observers
and suitable sampled white enable XYZ, common-white L*a*b*, ΔE00 and ΔE76;
generic functions still have relative responses only. D65 is never
substituted for a different reference light.

A graph marks exact retained readings. Evaluate all possible 5 nm offsets
(at most 20) on the same record/conditions to show alignment sensitivity. Largest observed
sample RMS, relative response L2 and available ΔE00 are reported separately,
ties keeping the smallest phase. This finite tested-phase spread is
**not** a bound on unobserved reflectance, instrument error or physical
colorimetric accuracy. A narrow retained feature can be incorrectly spread
to nearby dropped bins by linear interpolation; a shifted grid can entirely
miss the feature. An apparently identical weighted response does not imply
spectral equality.

Original numerical control with exact official CIE D65 and 1931 2° tables:
all 81 original fractions .25 except one authored spike to 1 at 565 nm.
The full 5 nm sampled XYZ is (26.124048274, 28.409097552, 27.229593703)
and sampled white is (95.042966940,100,108.880054703). At nominal 20 nm,
phase 0 drops the spike and produces XYZ (23.760741735,25,27.220013676),
ΔE00 ≈ 7.143939904 and ΔE76 ≈ 7.278650231. Phase 5 retains the spike
but linearly spreads it, giving XYZ (33.202027916,38.526428555,27.268313853),
ΔE00 ≈ 12.397271313 and ΔE76 ≈ 18.098454211. These fixtures are not
measured paint, a representative pigment or a universal error claim.

Reports own the exact source reflectance and reference SPD/observer receipts.
Successful selected-source/reference replacement or clear, or changing
the sample/grid controls, expires this independent report; malformed
replacement, unrelated sample/alternate changes and other Spectral Pair or
CAM16 operations leave it unchanged. Copy explicitly retains all 81
original/estimated values, retained-node markers, source receipts, chosen
comparison and each phase diagnostic. None of the reconstructed values
becomes an admitted spectral table or brush/palette/atlas/document input.

Scientific context:
- [ISO/CIE 11664-3:2019, CIE tristimulus values](https://www.cie.co.at/publications/colorimetry-part-3-cie-tristimulus-values-2):
  standard calculation uses 1 nm over 360–830 nm, with documented abridged
  methods up to 5 nm and 380–780 nm when appropriate. This larger-interval
  numerical holdout into the app's existing 5 nm approximation is not a
  certified standard procedure or a replacement for appropriate measurement.
- [CIE 167:2005, recommended spectral tabulation practice](https://cie.co.at/publications/recommended-practice-tabulating-spectral-data-use-colour-computations):
  choice of grid and compatible tabulations matters. Linear reconstruction
  here is an explicit bounded educational choice, not a claim that it is
  the CIE-recommended reconstruction for every measurement.
- [Y. Ohno, Obtaining Spectral Data for Colorimetry (2003)](https://www.nist.gov/publications/obtaining-spectral-data-colorimetry-0):
  evaluates interval, bandpass and wavelength errors as distinct mechanisms.
- [Lehtonen, Parkkinen and Jääskeläinen, Optimal sampling of color spectra (2006)](https://doi.org/10.1364/JOSAA.23.002983):
  sampling needs depend on spectral content and illuminant. The holdout
  changes only reflectance and cannot recover instrument bandpass, unknown
  intervening narrow features, spectral tails or true specimen variation.

Official files remain local and unbundled. Set MENRVA_TEST_CIE1931_CSV
and MENRVA_TEST_D65_CSV, then run ignored tests
spectral_grid_verified_d65_cie1931_independent_holdout_xyz_lab_and_deltae
and munsell_native_spectral_grid_verified_cie_source_xyz_lab_and_copy.
Default fixtures cover exact nodes/endpoints, generic refusal and source custody.

<a name="spectral-mismatch-attribution"></a>

## Paired-illuminant spectral mismatch attribution

Open **Munsell → Study → Measurements → Spectral Pair Lab → Paired illuminant mismatch attribution** to explain the signed wavelength contributions to the difference between the reference and alternate conditions. Admit A/B reflectance with matching complete scope, method and origin, two SPD records, and one reference observer. An alternate observer is not used. Import actual measured-declared or authored drawdown/mixture spectra; never derive spectra from RGB, an atlas chip, a match or a mixture’s numerical colour.

For each recorded wavelength i and component j, let d_i=R_B(i)−R_A(i).
With the exact same sampled observer c_j, raw weight w_i=L_i c_j and
normalization k=100/Σ_i L_i c_2, each condition has normalized weights
W^r and W^t. Each illuminant has its **own** actual sampled diffuser white.
The existing integration safely scales SPD and matching functions by common
maxima first; both pair calculation and attribution share that kernel.

Reference signed contribution C^r_ij=d_i W^r_ij; alternate C^t_ij=d_i W^t_ij.
Direct illumination reweighting C^s_ij=d_i(W^t_ij−W^r_ij). Therefore the
alternate within-condition pair response is the reference within-condition
residual plus the signed reweighting sum. The reweighting is not an
absolute physical power change, a cross-white Lab difference, or an
adaptation transform. Neither source is modified to force an exact match.

For each linear component and each condition independently show positive
sum P, magnitude N of negative terms, compensated signed net and total
activity P+N. Algebraic cancellation is 2 min(P,N)/(P+N) when activity
is positive; undefined when both sums vanish. This ratio is not a
perceptual metric. The signed plot uses a common component scale across
all three modes; the selected band displays actual reflectance difference,
two normalized weights and all three contributions. Signed sums and
positive/negative partitions must close against the ordinary pair vectors
and their difference within an arithmetic roundoff allowance, scaled to
the sampled diffuser whites (512 f64 machine epsilons per condition).
The displayed closure is a numerical check, not instrument error.

The two ordinary pair responses and CIE Lab/ΔE if permitted remain
separate under their respective whites. A residual in the reference
condition is retained and never declared an exact metameric match.
Generic functions have relative response components only. The exact
standard observer identity gates are unchanged. Exact original SPD receipts
are retained, along with peak-normalized SPD shape difference and L1
change in observer weights. A different label, globally scaled SPD or
different power only at an observer-unweighted wavelength need not
produce changed effective weights.

Original controls (not physical measured paint):
- Toy three-component weighting: reference contributions cancel to zero;
  the authored alternate SPD doubles the fourth weighted bin. Each
  alternate component mismatch is −25/3, comprising +25/3 and −50/3
  contributions. The reweighting sum is −25/3; cancellation fractions
  are 1 reference, 2/3 alternate, 0 for the reweighting. Identical spectra
  have zero activity, not 100% cancellation.
- Independently computed original four-bin numerical nullspace fixture on
  actual admitted D65/CIE 1931: A=.5 at all bands; B differs only at
  460 (.4979630783729242), 530 (.5939390425121143), 580 (.3293209158650963)
  and 630 nm (.75). Reference mismatch is numerical zero. Explicit
  authored test SPD uniform 1 except 630 nm=3 yields sampled signed
  XYZ mismatch approximately (1.554067101, .598650627, .001444295), with
  within-condition ΔE00 ≈3.334089956. The 630 nm signed reweighting alone
  is (1.566962251, .646396321, .0001219615); other wavelengths offset
  it. The alternate is not a physical lamp or a standard illuminant.

The independent frozen report preserves exact original A/B, both SPD
records and observer. Successful relevant import/clear expires it;
failed import, alternate-observer replacement and other study controls
do not. Copy the complete 81-row receipt including exact source hashes,
actual conditions, weights, signed contributions and closure statistics.
No computation commits a color, changes artwork, or replaces an
admitted source. This is not ISO/CIE's special metamerism index, a
correction of an initially non-matching pair, a color-rendering quality
assessment or prediction about an individual observer.

Research: [CIE metamerism index terminology](https://cie.co.at/eilvterm/17-23-007);
[CIE special metamerism index and change in illuminant/observer](https://cie.co.at/publications/special-metamerism-index-change-observer);
[ISO/CIE daylight-simulator assessment](https://cie.co.at/publications/standard-method-assessing-spectral-quality-daylight-simulators-visual-appraisal-and);
[Wyszecki (1968), intersections of spectral reflectance curves](https://doi.org/10.1364/JOSA.58.000032);
[Metamer mismatching underlies color difference sensitivity (2021)](https://pmc.ncbi.nlm.nih.gov/articles/PMC8626845/);
[NIST metamerism definition](https://www.nist.gov/glossary-term/39341).
The signed linear accounting is an educational diagnostic, not their
published standardized metamerism index methods.

For exact original CIE positive fixtures, set MENRVA_TEST_CIE1931_CSV
and MENRVA_TEST_D65_CSV; run the named ignored
spectral_mismatch_attribution_verified_cie_d65_authored_nullspace_control
and munsell_native_spectral_mismatch_attribution_verified_d65_separate_test_spd.
No original CIE bytes acquired or bundled by this study.

<a name="optical-studies"></a>

## Optical studies: Context, Spatial mix and Planes

Compare identical colors on different grounds, spatial mixtures and planes in the non-destructive optical exercises.

Open Harmony, choose **Color lab / Lab**, then **Optics**. This shares the existing native docked, floating and compact color lab. It does not edit the canvas, layer properties, brush, profile, color history or palettes.

- **Pin current** holds the displayed RGB numbers until explicitly repinned. Choose controlled black/white, current/secondary or pinned/stored background pairs, or choose individual sources. Missing sources are unavailable rather than silently substituted.
- **Context** places an identical 4×4 target in two 16×16 fields. Contact / gap adds a common two-cell-wide mid-gray ring (#808080) around the right target. The target is identical in both fields; the ring changes the target-to-pattern spacing. Arrangement uses two genuinely different spatial patterns, both in contact and with identical area counts. The colored region contains 240 cells in contact, 192 with a gap; the fraction is measured only over that region, not the covered target or neutral ring.
- **Spatial mix** uses a real equal-area 16×16 grid, with exact 0, 25, 50, 75 or 100 percent A. Stripes, checker and clustered dots with three spatial scales preserve actual cell counts. The two opaque mean comparison chips are encoded-RGB channel means and sRGB-linear-light means. Neither is a claim of perceived fusion.
- **Planes** compares A above B and B above A over one explicitly opaque backing. Each layer's opacity is independent. The source-over weights for A above B are alpha_A, (1−alpha_A)alpha_B, and (1−alpha_A)(1−alpha_B) for the backing; reverse A and B for the other ordering. Inputs are evaluated without intermediate 8-bit rounding, once on encoded channels and once after the standard transfer-function decode. Final alpha is 100 percent.

The studies interpret stored RGB numbers as sRGB for the stated exercise, not necessarily as the document's ICC encoding. Logical equal-area cells are nominal artwork geometry; neither a calibrated monitor, measured retinal response, pigment or spectral mixing, nor the painting engine's actual document composite is being measured. The plates are original controlled exercises, not reconstructions of protected textbook plates. Munsell's exact tabulated references, existing Context S/M/L fields, CAM16, and the geometric Harmony wheel remain unchanged.

Primary math references: [CSS Color Module Level 4, sRGB and linear-light sRGB](https://www.w3.org/TR/css-color-4/), [Compositing and Blending Level 1, simple alpha and source-over](https://www.w3.org/TR/compositing-1/#simplealphacompositing).

Core qualification selectors: `optical_study_exact_pattern_area_all_scales_and_distinct_arrangements`, `optical_study_context_exact_identical_target_and_remote_area`, `optical_study_three_plane_order_exact_and_no_intermediate_rounding`. Native desktop selectors: `colour_education_native_optics_docked_tab_and_pin_leave_the_actual_document_unchanged`, `colour_education_native_optics_real_cells_pattern_fraction_planes_and_missing_inputs`.

<a name="perceptual-palette-fixed-bin-means"></a>

## Fixed RGB-bin means for large perceptual palettes

Understand which source pixels participate in palette extraction and how large-source representatives are selected.

The opt-in image-palette extractor keeps an exact histogram through 4,096
distinct admitted RGB values. Above that limit its ordinary path uses the original
4,096 RGB bins, frequency weights, integer channel sums, and one actual
source representative per occupied box. Pixels with alpha 128 or less
remain excluded. No RGB interpretation, perceptual objective, or
representative-selection rule changes.

Previously the second source scan redivided the same three channel sums
by the same frozen weight for every candidate in a bin. The large path
now calculates the original binary64 divisions once per occupied bin
before that scan. Empty entries use a zero placeholder and perform no
division. The full actual candidate sequence, squared RGB distances,
total ordering of those distances and smaller-RGB ties are unchanged.
There is no reciprocal multiplication, rounded mean, candidate
deduplication or sampling. Each chosen representative still becomes
one existing Oklab Point with that bin's original frequency, and the
weighted medoid iterations and final native hue/numeric order are untouched.

The cache is local to the large extraction only: at most 4,096 triples
of f64 (98,304 bytes), discarded before Point construction. Small
histograms and zero-count requests do not allocate it or compute bin
means. At the desktop decoder's 32 million admitted-pixel upper bound,
the mean computation changes from one three-division evaluation per
candidate to at most 4,096 evaluations. With all 4,096 bins occupied,
95,987,712 divisions are eliminated; fewer occupied bins avoid more. This is an exact work-count bound, not zero
allocation, a runtime guarantee, or a measured device speed.

The test-only former route runs the same full palette extractor with
repeated bin means. It compares every representative distance bit, RGB,
frequency and final chosen palette, including the threshold, alpha
boundary, excluded actual midpoint, tied candidates, reversed source,
sparse bins and synthetic large integer conversion. A real internal
palette owner appends the resulting exact ordered swatches and reopens
them with its untouched default. The opt-in multi-million-pixel benchmark
alternates complete extractions on the same source, checks exact output
and actual mean evaluations, and prints runtime medians without a speed
assertion.

The arithmetic uses the same [Rust numeric cast](https://doc.rust-lang.org/reference/expressions/operator-expr.html#numeric-cast)
and [f64 total comparison](https://doc.rust-lang.org/std/primitive.f64.html#method.total_cmp)
as the existing implementation. The source retains the original
[Oklab](https://bottosson.github.io/posts/oklab/) Point transform without
changing or approximating it.

<a name="perceptual-palette-fixed-bin-means--embedded-color-profiles-in-desktop-perceptual-import"></a>

### Embedded color profiles in desktop perceptual import

The opt-in desktop import now binds the decoder's reported embedded ICC to
the same decoded pixels and converts supported RGB matrix/TRC samples through
D50 PCS to sRGB8 at their original dimensions. Tagged RGB16 is interpreted
at the original integer depth before the single target encoding; there is no
spatial reduction. Unsupported attached profiles are refused instead of
silently labeling unknown device codes as sRGB. An exact built-in sRGB tag
or no reported attached profile retains the previous RGB8 interpretation.
A non-sRGB profile over alpha-bearing samples whose straight alpha is not
established by the decoder route (e.g. tagged TIFF with unknown association)
is refused. This is not a general ICC, TIFF, or other file-metadata audit.

Medoids represent actual interpreted sRGB pixel codes (including ordinary
target-gamut clipping), not raw wide-gamut device codes, invented averages,
physical pigments, or a display calibration. The existing straight alpha
8-bit boundary remains alpha >128, with equal frequency weight for every
admitted pixel. The normal legacy picture-palette action is unchanged.

<a name="perceptual-palette-fixed-bin-means--sparse-large-source-refinement"></a>

### Sparse large-source refinement

An image may contain thousands of unique colors yet occupy only a few of the
4-bit-per-channel boxes (one box contains 16³ possible RGB8 codes). If the
exact histogram overflows its 4,096-code cap and the occupied boxes cannot
supply the requested swatches, only that exceptional path refines. A single
additional source scan counts exact RGB frequencies inside the already
occupied boxes. With at most 30 requested slots, memory for these counts is
bounded by 29 × 4,096 eight-byte counters (950,272 bytes), plus a fixed parent
lookup, and no per-pixel Oklab storage.

Split each occupied box into eight finer RGB boxes, stopping at the first
resolution with enough real candidates. Each preceding level contained
fewer than the requested slots, hence no chosen level has more than
8 × 29 = 232 candidate boxes. Each candidate remains the actual admitted
RGB code nearest its frequency-weighted box mean, deterministic smaller-RGB
tie; the existing frequency-weighted Oklab medoids and final native palette
order remain unchanged. No refinement of the ordinary exact-histogram or
sufficiently occupied 4-bit path; no change to the alpha threshold or
embedded-profile interpretation. A full 4-bit box plus a single different
RGB code formerly supplied two representatives when 30 were requested;
the refinement visits nine 5-bit boxes, then 65 6-bit boxes, and supplies
30 actual selected source codes. These are work/space bounds, not measured
device runtime or a guarantee of globally optimal clustering.

[Documentation home](README.md)
