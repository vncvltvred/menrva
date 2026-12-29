<p align="center">
  <img src="assets/app-icon/menrva-ios-rounded-1024.png" alt="Menrva's Sentinel Nib: a stylised owl with a burgundy and verdigris M-shaped brow and a gold pen nib" width="128">
</p>

<h1 align="center">Menrva</h1>
<p align="center"><strong>Digital painting, Munsell colour and experimental paint simulation.</strong></p>

<p align="center">
  <img src="docs/images/menrva-showcase/line-counts/method.svg" alt="Method · Pigment &amp; proof">
  <img src="docs/images/menrva-showcase/line-counts/status.svg" alt="Status · Perpetually curious">
  <img src="docs/images/menrva-showcase/line-counts/science.svg" alt="Science · Allegedly">
  <img src="docs/images/menrva-showcase/line-counts/entropy.svg" alt="Entropy · Compositional">
  <br>
  <img src="docs/images/menrva-showcase/line-counts/precision.svg" alt="Precision · Aesthetic uncertainty">
  <img src="docs/images/menrva-showcase/line-counts/verdict.svg" alt="Verdict · Further study required">
  <img src="docs/images/menrva-showcase/line-counts/margin-of-error.svg" alt="Margin of error · Artistic license">
</p>

<p align="center">
  <img src="docs/images/menrva-showcase/line-counts/total.svg" alt="Total source lines">
  <img src="docs/images/menrva-showcase/line-counts/rust.svg" alt="Rust source lines">
  <img src="docs/images/menrva-showcase/line-counts/kotlin.svg" alt="Kotlin source lines">
  <img src="docs/images/menrva-showcase/line-counts/swift.svg" alt="Swift source lines">
  <img src="docs/images/menrva-showcase/line-counts/wgsl.svg" alt="WGSL source lines">
  <br>
  <img src="docs/images/menrva-showcase/line-counts/python.svg" alt="Python source lines">
  <img src="docs/images/menrva-showcase/line-counts/shell.svg" alt="Shell source lines">
  <img src="docs/images/menrva-showcase/line-counts/java.svg" alt="Java source lines">
  <img src="docs/images/menrva-showcase/line-counts/powershell.svg" alt="PowerShell source lines">
  <img src="docs/images/menrva-showcase/line-counts/nix.svg" alt="Nix source lines">
  <br>
  <sub>Tracked source lines, including tests, comments and blank lines. <a href="docs/images/menrva-showcase/line-counts/counts.json">Count details</a> · <a href="tools/generate_loc_badges.py">Regenerate badges</a></sub>
</p>

**Menrva is an independent fork of [ProCraft by BearCraft Studios](https://github.com/bearcraft-studios/procraft).** The project builds on the original Rust brush engine, GPU renderer, layered artwork and cross-platform foundation. The purpose is to unite painting with the study of colour and materials in a single session.

[Download Menrva](https://github.com/vncvltvred/menrva/releases) · [Installation and migration](#coming-from-procraft) · [Documentation](docs/README.md).

Menrva supports examining a Munsell reference without replacing the current brush colour, comparing image values against two neutral backgrounds, and analysing spectral absorption in a virtual oil film. Closing a study returns the artist to the same painting. Experimental Wet Material mode also offers finite deposits of pigment and binder, with separate material state and undo history. Conventional painting remains independent of the experimental modes.

The original authorship, licences and assets remain credited in [NOTICE](NOTICE) and [ATTRIBUTION.md](ATTRIBUTION.md). Menrva is a distinct project without any claim of upstream endorsement.

> [!IMPORTANT]
> **To upstream and future maintainers/forkers:** All original Menrva code authored by the maintainer is dedicated to the public domain under [the Unlicense](UNLICENSE), within the scope of the maintainer's copyright. Reuse is welcome. ProCraft's maintainers may cherry-pick or adapt any such commits. The dedication does not change the terms or attribution of inherited ProCraft code, third-party contributions, dependencies or assets.

> [!NOTE]
> Feature requests and bug reports are wholeheartedly welcome. Menrva includes numerous fixes for upstream bugs, and further reports help guide development.

## Contents

- [So... Menrva?](#so-menrva) and [A desktop atelier](#a-desktop-atelier)
- [Painting](#painting), [Layers and composition](#layers-composition-and-transformation), [Typography](#typography), [Workspaces](#ten-desktop-workspaces)
- [Munsell colour](#munsell-colour-atlas) and [Scientific Atelier](#scientific-atelier)
- [Oil Studio and live material](#oil-studio-and-native-material-painting), [Gallery](#gallery-and-artwork-library), [Reference](#reference-windows-and-navigation), [3D painting](#painting-on-a-three-dimensional-surface)
- [Animation](#animation-pages-and-time-lapse), [Plugins](#an-extensible-studio), [Coming from ProCraft](#coming-from-procraft)
- [Downloads](#downloading-menrva), [Engineering](#engineering-philosophy), [Building](#building-from-source), [Credits](#credits-and-licence)

## So... Menrva?

The name comes from **Menrva**, the Etruscan goddess conventionally associated with the Roman **Minerva** and the Greek **Athena**. The three goddesses belong to closely related but distinct religious traditions in the ancient Mediterranean, not a single uniform cult. In Etruscan art, the name Menrva appears on inscribed bronze mirrors; a bronze tripod from Vulci also depicts Menrva alongside Hercle, the Etruscan counterpart of Herakles. Roman Minerva and Greek Athena were associated with practical intelligence and skilled work as well as wisdom, the arts and strategic thought. Athena's owl is among the most recognizable emblems of the tradition.

The Etruscan name reflects a connection between Menrva and the workmanship of surviving objects. An engraved mirror bears the physical inscription cut into bronze. The association with Athena and Minerva evokes knowledge and the arts, a fitting name for a project centred on studying instruments through use and materials through practice.

> [!NOTE]
> The name expresses an interpretation of the historical associations, not an assertion of identity between the three traditions.

The Sentinel Nib is the emblem of Menrva. Two strokes form an M and suggest an owl's brow. The gold point below the brow resembles a fountain pen nib. Burgundy and black belong to the ground; verdigris recalls the patina on ancient bronze and gold picks out the nib. The colours appear throughout the project artwork and documentation. The canvas surround and measurement tools remain neutral.

For historical context, see the Metropolitan Museum of Art's [inscribed Etruscan bronze mirror](https://www.metmuseum.org/art/collection/search/247074), [bronze tripod depicting Menrva and Hercle](https://www.metmuseum.org/art/collection/search/255068), and [Roman art educator's resource on the relationship between Greek, Italic and Etruscan deities](https://resources.metmuseum.org/resources/metpublications/pdf/Roman_Art_A_Resource_for_Educators.pdf#page=83). The [Met's Athena/Minerva educational guide](https://www.metmuseum.org/it/-/media/files/learn/family%20map%20and%20guides/percy%20jackson.pdf#page=6) describes the owl and association with the arts.

## A desktop atelier

<p align="center"><img src="docs/images/menrva-showcase/art/composite.png" alt="Counterpoint in Oxide, a nonrepresentational interplay of burgundy and verdigris planes, dark strokes and fractured gilding" width="90%"></p>

_Counterpoint in Oxide_ works with scumbled burgundy and verdigris against a dark ground. A fractured seam of gold divides the composition; darker strokes resist the seam. The canvas demonstration uses six independently editable layers. The [OpenRaster artwork, layer images and generator](docs/images/menrva-showcase/art/) are included.

<p align="center">
  <a href="docs/images/menrva-showcase/live/workspace-layer-brush.mp4"><img src="docs/images/menrva-showcase/live/workspace-layer-brush-preview.webp" alt="Native desktop interaction recording: the broken gilt seam layer is hidden and restored, the brush library opens, and the workspace changes" width="100%"></a>
</p>

The recorded desktop interaction hides and restores the broken gilt seam, selects a brush and moves between workspaces. The final artwork matches the original. Select the recording to open the full clip.

The editor retains the original canvas, tool rail, size and opacity controls, and undo and redo. On the desktop, open a workspace to place the relevant existing panels around the canvas. Choose Legacy for the original layout. Layout changes do not change the artwork.

## Painting

Choose a brush and adjust the diameter or opacity. In Brush Studio, edit the stroke path, shape, grain, taper, rendering, colour dynamics and stabilization independently. Pressure and tilt from a supported host affect the stroke according to the brush's settings. Try changes on the drawing pad before painting the artwork. Stock and imported brushes remain editable within source-format and engine limits.

The stock library provides original brushes suited to sketching, inking, drawing, painting, watercolour-inspired marks, calligraphy, airbrushing, spray, charcoal, texture and abstraction. Oil Studio adds 100 editable oil-inspired brushes. The ordinary digital brush engine and the experimental native retained-material modes remain separate, so a large conventional painting does not acquire a different storage model.

Shape and Grain now open purpose-specific source libraries. Search and browse only the relevant catalog, then import the full-resolution source rather than a thumbnail. Stable brush identities connect search results to the corresponding library entry; compact preview work stays bounded to visible rows.

### Exchanging brush files

Import compatible files through the file manager or the Brush Library's **+ → Add from File**. Imports produce a conversion or native brush within source-format limits; a separately supported plugin engine provides no guarantee of complete replication of every external application's renderer or undocumented parameters.

| Format                                            | Import behaviour                                                                                     | Optional engine                                      |
| ------------------------------------------------- | ---------------------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| `.brush`, `.brushset`, `.brushlibrary`            | Read editable native brush settings                                                                  | Not required                                         |
| `.abr` (Photoshop)                                | Convert admitted tips, textures and dynamics to native brushes                                       | No full Photoshop engine                             |
| `.gbr`, `.vbr` (GIMP)                             | Import tip shape, including generated shape                                                          | No separate full GIMP engine                         |
| `.gih` (GIMP)                                     | Static tips; admitted one-dimensional incremental, random or pressure animation supported separately | Bundled Krita-style animated pipe                    |
| `.kpp`, `.bundle` (Krita)                         | Convert supported brushes and resources                                                              | Bundled Krita tools for supported engines            |
| `.myb` (MyPaint)                                  | Strict admitted standalone JSON                                                                      | Bundled Krita tools required; no guessed fallback    |
| `.sut`, `.sutg` (Clip Studio Paint)               | Convert supported brush information; encrypted textures use available previews                       | No full Clip Studio engine                           |
| PNG/JPEG containing compatible ibisPaint QR codes | Convert compatible code settings; unavailable external images are not reconstructed                  | Bundled ibis brushes engine for admitted QR settings |

Plugins are separately enabled through **Actions → Plugins**. See [native interoperability](docs/getting-started.md#readme-interoperability) and [stock brushes](docs/getting-started.md#stock-brushes).

## Layers, composition and transformation

Work with paint layers, opacity, blend modes, groups, clipping and layer masks, alpha lock and reference layers. Menrva preserves the layer structure separately from the rendered image and keeps layers off the GPU in compressed storage when necessary. Native history records editable layer changes and the supported private material data. A displayed raster alone does not contain the complete history.

The transformations range from freeform and uniform manipulation to distortion and warp, with snapping and interpolation options. Selections can be automatic, freehand, rectangular or elliptical, with feathering and ordinary selection operations. Quick shapes, drawing guides and assistance, 2D and isometric grids, perspective and symmetry offer optional geometric control. Effects, whether applied to a layer or painted over specific regions where supported, include hue/saturation/brightness, colour balance, curves, gradient maps, blur, noise, sharpening, Bloom, glitch, halftone, chromatic aberration, liquify and clone. Text, reference images, page and animation assists are available in the ordinary painting workflow.

### Automatic selection

The magic wand offers **Close gaps** (0–8 pixels) and **Sample layer** (Automatic, Active layer or Reference layer). The virtual barrier closes small breaks in an outline during selection without painting over the opening or changing the source image. Zero-gap automatic sampling preserves the previous default. Reference-layer sampling requires an actual eligible reference layer. The controls exist in desktop, Android, iPad and Mini source; device qualification remains separate.

Destructive layer operations inspect the complete affected scope, including attached masks and locked descendants. Pass-through group, clip and filter merges require an admitted backdrop; an unsupported merge refuses rather than baking an incomplete composite. Private oil inventories and visible alpha have separate custody. See [selection and typography](docs/getting-started.md#selection-and-typography) and [native material editing](docs/paint-transport.md#native-material-editing).

### Typography

The adaptive inspector keeps the canvas available while editing text. Compact and expandable layouts expose Typeface, Design and Attributes, with scrollable controls on narrow screens. Character styling explicitly distinguishes **Whole text**, **Selected characters** and **Next typed characters**; **Select All** restores whole-text scope without conflating paragraph controls with character ranges. Cancel restores the prior text styling transaction. Pan and zoom remain separate from text manipulation.

The responsive inspector and character-scope controls have desktop and native mobile implementations; the available layout depends on the edition and measured window.

## Workspaces and scientific tools

### Ten desktop workspaces

Menrva retains the original interface and adds ten desktop arrangements for the same tools. Open Actions, Canvas, Workspaces. Each layout has a saved arrangement. Save up to sixteen named custom workspaces and restore a preset's starting layout. Choosing a layout never selects another brush, changes a painting or enables an artwork mode.

| Workspace                   | Arrangement                                                    |
| --------------------------- | -------------------------------------------------------------- |
| Professional Desktop Studio | Layers and Brushes on the right; familiar painting controls.   |
| Minimal Canvas-first        | Clear the painting area; keep essential commands above the canvas. |
| Color                       | Open the colour panel, palettes and Munsell atlas.             |
| Brush & material            | Keep the brush library on the left.                            |
| Layers & composite          | Give layers and adjustments more room.                         |
| Reference & perspective     | Bring Canvas actions and colour within reach of the reference. |
| Animation                   | Compact layer panel; enable Animation Assist when needed.      |
| Type & graphic              | Group Actions and Adjustments in tabs.                         |
| 3D & texture                | Arrange Brushes, Layers and colour for an imported model.      |
| Scientific study            | Keep colour and Canvas study controls nearby.                  |

Select Legacy interface to return to the original layout.

> [!TIP]
> Open Commands with Ctrl/Command + Shift + P and search for Workspaces or another available action. Navigate the results with arrow keys, choose with Enter and close with Escape.

## Munsell colour atlas

A second, abstract composition illustrates the colour and scientific studies.

<p align="center"><img src="docs/images/menrva-showcase/abstract-art/composite.png" alt="Open Letters, an abstract arrangement of burgundy and verdigris planes, a broken gold ellipse and a black counterstroke" width="90%"></p>

_Open Letters_ uses the same palette as the icon. Contrasting hues have nearly equal relative luminance. The two authored control regions in the composite are warm #BF6973 and cool #339088, with calculated linear sRGB luminance differing by about 0.000106. The gold arc and black diagonal establish stronger value boundaries. The composition is a reproducible display-space exercise, without any claim of photographic calibration or perceptual equiluminance for every observer. The [six layers and generator](docs/images/menrva-showcase/abstract-art/) record the exact input.

<p align="center"><a href="docs/images/menrva-showcase/live/munsell-atlas-solid-study.mp4"><img src="docs/images/menrva-showcase/live/munsell-atlas-solid-study-preview.webp" alt="Recorded desktop interaction rotating the Munsell solid and changing the displayed value slice" width="100%"></a></p>

Select a chart entry, rotate the discrete tree, filter the outside-gamut entries, change the slice and section, compare the candidate on two neutral grounds, then apply a selected colour. The painting's pixels remain unchanged.

The colour picker reveals the chromas available at different values for a fixed hue, a range obscured by a conventional wheel.

Open Colors, Munsell. The atlas includes 2,734 chromatic references from the historical renotation, plus eleven separately calculated ideal neutrals. Choose one of ten hue families and the corresponding 2.5, 5, 7.5 or 10 page. The forty leaves vary in shape. Value runs up the page; chroma runs across the page. Empty spaces are absent source entries.

Inspect a sample's notation, sRGB HEX/RGB and difference from the current brush colour. Type a known notation or navigate with the arrow keys. Choose Use color to apply a displayable sample. The atlas also retains references outside sRGB and marks out-of-gamut previews as clipped. Use clipped approx. is an explicit choice.

The original Illuminant C chromaticity and corrected relative luminance stay alongside the Bradford-adapted D65 XYZ and Lab values. The screen displays an approximate sRGB encoding. The historical numerical atlas is bundled for offline use.

> [!NOTE]
> Renotation coordinates and encoded screen RGB are different data. The atlas is not a measurement of a modern physical Munsell book, a calibrated display, or a pigment formulation.

### The colour solid

Dedicated solid views reveal the unequal chroma ranges concealed by the table alone.

- Tree: rotate the orthographic solid around the neutral value axis.
- Slice: fix a value and inspect all forty hue rays.
- Section: compare opposing hue leaves around the shared neutral axis.
- Range: map the 40 × 11 hue/value grid. Inspect available chromas, gamut status and a working colour key.

In Range, restrict hue, value and chroma, pin up to twelve in-gamut references and save the chosen palette with a source note. Exact chart substitutions remain distinct from Local Estimate, an interpolation limited to supported local neighbourhoods. A missing sample remains missing; an estimate never becomes a renotation chip.

### Colour Study

Choose Study to compare a candidate without replacing the current brush colour.

- Compare, Value, Chroma and Hue: inspect ΔE00 between the displayed colours on neutral grounds, or browse chart sequences with chosen attributes fixed.
- Gamut alternatives: find a lower chroma at the same hue and value, or the nearest in-gamut unquantized reference. The global match can change hue or value.
- Context Lab: keep the same RGB target while changing the surrounds and surrounding shapes.
- Appearance: evaluate the CAM16 correlates J, C, h, Q, M and s with declared white, adapting luminance, background and surround.
- Path: construct colour sequences and compare area relationships with actual reference entries.
- Shadows: compare neutral attenuation with an artist-oriented value/chroma trajectory. Neither route predicts the pigments in a real shadow.
- Measurements: compare declared colour measurements or imported reflectance, illuminant and observer data.

The Context Lab includes a patterned-surround exercise with equal center and ground areas across rows, columns and checks, plus independent familiar-shape and geometric neutral adjustments. The Chroma study compares two equal-nominal-luminance paths: linear-light interpolation toward neutral and fixed-CIELAB-hue contraction. Both preserve the distinction between derived screen codes and actual Munsell references.

Measurement Lab offers optional HyAB large-difference comparisons, declared scalar standard uncertainty with explicit correlation, first-order relative-Y to L* uncertainty propagation for admitted XYZ pairs under a fixed common white, and paired Type A repeatability from 2–32 independently declared matched measurement runs. Missing uncertainty or correlation remains unknown, not zero. The three uncertainty exercises maintain separate declarations and never infer instrument precision from a screen colour.

The managed current-colour reference records the conversion route and available ICC source identity, separating the D50 profile connection-space white and media-white metadata from the D65 adopted white used by the display appearance model. Copy receipts preserve the input codes, source reference and declared viewing conditions without changing the palette, brush or artwork.

See [Munsell context, chroma and numerical distance](docs/colour-and-appearance.md#munsell-context-and-metrics) and [measurement and appearance](docs/colour-and-appearance.md#munsell-measurement-research).

Copy notation, HEX/RGB and gamut status, or save genuine in-gamut entries to an ordinary palette. A forty-chip hue study occupies two palettes of thirty and ten slots. Identical exports do not duplicate palettes or overwrite the default.

See [the atlas](docs/colour-and-appearance.md#munsell-colour-atlas), [the solid](docs/colour-and-appearance.md#munsell-solid), [the range and key studies](docs/colour-and-appearance.md#munsell-range-key-research), [measurement research](docs/colour-and-appearance.md#munsell-measurement-research) and the [source provenance](crates/core/src/munsell-data-PROVENANCE.md) and [licence](crates/core/src/munsell-data-LICENSE.txt). The numerical source follows [Newhall, Nickerson and Judd](https://doi.org/10.1364/JOSA.33.000385); the [RIT Munsell Color Science Laboratory](https://www.rit.edu/science/munsell-color-science-lab-educational-resources) documents the renotation. [CAM16](https://doi.org/10.1002/col.22131) models related-colour appearance under declared conditions, not an individual viewer.

### Spectral measurements and appearance

In Spectral Pair Lab, import passive reflectance curves, an illuminant and observer functions. The generic CSV format contains 81 samples at 5 nm intervals, from 380 to 780 nm. Menrva checks the entire grid and retains the file identity, method and declared origin. Missing or duplicate wavelengths fail import. Compare the same A/B pair under the reference condition, an alternate light or an alternate observer. Each alternative changes just one spectral input.

Only recognized original CIE observer files enable the standardized sampled XYZ/Lab and colour-difference calculations. Generic functions still yield a numerical response. Spectral CAM16 requires the exact CIE 1931 2° observer and the white calculated from the admitted illuminant. Spectral CAM16 does not estimate the appearance of a selected RGB colour under a different lamp.

Spectral grid sensitivity removes selected samples from a complete record, reconstructs the gaps within the record's endpoints and compares the change against the original. Paired illuminant mismatch attribution describes how each wavelength contributes to the difference between A and B under two lights, with one observer. Neither study predicts an unknown true spectrum or certifies a perceptual match.

Supply the original [CIE data tables](https://www.cie.co.at/data-tables). Menrva checks exact file hashes rather than accepting a filename as proof. See [Spectral Pair Lab](docs/colour-and-appearance.md#munsell-spectral-pair), [grid sensitivity](docs/colour-and-appearance.md#spectral-grid-sensitivity) and [mismatch attribution](docs/colour-and-appearance.md#spectral-mismatch-attribution) for the formats, source terms and equations.

The normal Classic, Disc, Harmony, Value and Palettes controls remain. Harmony's Color Lab has Optics exercises in identical targets on different grounds, spatial mixtures and layer order. Compare encoded RGB with linear-light averages. Choose encoded RGB, linear light, OKLab sRGB or OKLab Display P3 in the gradient map. Canvas Information shows the profile's numerical transform capabilities and unclipped channels. The tools do not measure paint or calibrate a printer or display. Menrva also retains ordinary image-palette extraction, notes and palette renaming.

## Scientific Atelier

<p align="center"><a href="docs/images/menrva-showcase/live/scientific-atelier.mp4"><img src="docs/images/menrva-showcase/live/scientific-atelier-preview.webp" alt="Recorded desktop interaction opening Scientific Atelier and switching between scale, value and edge studies of the abstract artwork" width="100%"></a></p>

Open the Atelier on the abstract artwork, inspect the scale ladder, value distribution, separate edge maps and region comparison, then close the study. The original layer structure, pixels and edit count are unchanged.

Open Actions, Canvas, View study, Scientific Atelier. The tools work from a bounded snapshot of the actual canvas, reference image or selected model's unlit albedo. The original image stays intact. A source revision expires the earlier result; the tool records the image identity, colour encoding, alpha policy and calculation settings.

| Tab           | Available studies                                                                                                          |
| ------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| Scale         | Relative luminance at several resolutions. Area weighting preserves the contributing area of odd-sized images.                |
| Values        | Pixel counts, alpha-weighted luminance distribution, quantiles and editable bands.                                            |
| Edges         | Adjacent linear-luminance differences and separate OKLab chromatic distances.                                                 |
| Regions       | Compare selected rectangles and the corresponding distributions and contrasts under the same alpha policy.                                    |
| Structure     | Directional energy and polarity, connected value/chroma regions, boundaries with similar relative Y.                          |
| Reference     | Import a local PNG/JPEG, register landmarks, inspect residuals, construct planar grids, projected circles and vanishing fits. |
| Film Lab      | Detached optical, liquid-transport, mechanical and tonal-response experiments.                                                                              |
| Paper / Tooth | Change separate height, absorption/sizing and fibre-axis fields; compare a captured native brush footprint and surface-island geometry.                   |
| Backings      | Place the same source on two neutral grounds, preserve alpha and examine stable, gained, lost or reversed edge differences.   |
| Pigment Lab   | Set absorption/scattering curves, mixture quantities, backing and thickness; compare inverse, coherent, fluorescence and hiding studies.                           |
| Oil Curing    | Compare two virtual depth columns, chemical and volatile inventories, boundary exchange and model time.                       |
| Wet Material  | Prepare and explicitly activate a finite material layer; inspect the material stocks and optional chronology.                          |

For image analysis, Menrva converts admitted Display P3 to sRGB. CMYK proof previews carry a distinct label and unsupported custom encodings fail admission rather than silently changing interpretation. View Study offers three, five and eleven relative-value bands and generic protan/deutan/tritan-anomaly models. The studies leave the artwork unchanged and do not diagnose an individual viewer.

In Reference, save a Study Capsule to record the original file and metadata fingerprints, dimensions and optional manual planar registration in a new bounded JSON file. The capsule contains no image bytes and never overwrites a destination. Reopen the capsule with the matching original, then verify the geometry again. The recorded coordinates are image measurements, not a camera calibration or real-world lengths.

See [Scientific Atelier](docs/study-and-reference.md#scientific-atelier), [Optical studies](docs/colour-and-appearance.md#optical-studies), [Paper / Tooth](docs/study-and-reference.md#paper-tooth-studio), [native fidelity](docs/getting-started.md#native-fidelity-studies), [CSS Color 4](https://www.w3.org/TR/css-color-4/), [W3C compositing](https://www.w3.org/TR/compositing-1/) and [Criminisi et al.'s single-view metrology](https://www.robots.ox.ac.uk/~lav/Papers/criminisi_etal_ijcv2000/criminisi_etal_ijcv2000.html). Art and vision studies inform the original exercises; no textbook images are reproduced.

### Film Lab

Film Lab separates optical effects, liquid movement and mechanical response into detached numerical experiments. Original viewing controls remain alongside the expanded worksheets.

| Family | Studies |
| --- | --- |
| Film optics | Hiding and coverage, clear-interface reflection, angular reflection and ideal polarization, layer order, directional brushstroke gloss and Rayleigh sphere scattering |
| Rewetting, liquid flow and uptake | Rewet and lock, oil sag, finite capillary ground uptake, curvature-energy relaxation, lateral paper-water transport, contact-line geometry, capillary pore-entry history, surface-tension-gradient flow (Marangoni), harmonic capillary/gravity leveling and thixotropy |
| Evaporation and particles | Drying-skin concentration barrier, evaporative pigment rim, prescribed evaporation counterflow, pigment-settling column, finite sedimentation–diffusion equilibrium and reversible pigment-cluster population |
| Film and paper mechanics | Shrinkage/restraint, dimensional strain, anisotropic moisture restraint, through-thickness curl, finite tensile-ramp relaxation, existing channel-crack energy, elastic wrinkle onset, specimen bending and ideal flexible-strip adhesion |
| Tonal response | Cyanotype characteristic-curve study from an explicitly declared source table |

The exercises use controlled virtual quantities, declared parameters and independently admitted numerical inputs. Film geometry, chemical time, mechanical energy and optical response remain distinct. No worksheet measures or changes a native painting by opening the control. The [liquid transport and drying](docs/film-flow-and-drying.md), [film mechanics](docs/film-mechanics.md) and [pigment and optical models](docs/pigment-and-optical-models.md) chapters explain the exact models and qualification boundaries.

### Pigment Lab

Pigment Lab keeps absorption K and scattering S separate in a finite homogeneous two-flux film. Use authored virtual spectra or compatible K/S coefficient CSVs and explicit volume proportions. The solver uses all 81 bands from 380 to 780 nm. Thickness and backing are independent inputs; the report gives reflected, transmitted and absorbed fractions.

Two-backing inverse conditioning reveals cases where similar backing measurements or finite resolution make coefficients poorly determined. Finite spectral backing compares an upper film over a second finite film and an opaque support, ideal white and the analytical infinite-lower-film limit. Lossless pure scattering and zero thickness produce exactly zero absorption in the model.

Additional detached optical comparisons distinguish mass-based concentration proxies from nominal volume mixture fractions, compare represented spectra against a 98% hiding-contrast threshold and place ordered finite films over opaque or transmissive backings. The coherent thin-film worksheet retains phase at two smooth interfaces, while visible fluorescence follows a virtual Stokes-only spectral-power budget. A separate three-gate lifetime exercise starts from authored counts, independent of the spectral-power calculation. None identifies a pigment, certifies a physical formulation or acquires instrument data. The lab does not infer a unique pigment or recipe from RGB or Munsell notation.

Supply the exact original CIE D65 and 1931 2° files for the sRGB preview. See the pre-clipping gamut result. Choose an in-gamut preview to change the next ordinary brush colour, or separately prepare an immutable four-slot palette with the associated protocol and virtual depth scale for Wet Material.

See [Oil material studies](docs/oil-painting.md#oil-material-studies), [two-backing inverse conditioning](docs/pigment-and-optical-models.md#pigment-inverse-conditioning), [finite spectral backing](docs/pigment-and-optical-models.md#finite-spectral-backing) and [Kubelka's finite diffuse layer model](https://doi.org/10.1364/JOSA.38.000448). The original [CIE D65](https://doi.org/10.25039/CIE.DS.hjfjmt59) and [1931 2°](https://doi.org/10.25039/CIE.DS.xvudnb9b) files have separate CC BY-SA 4.0 terms and are not bundled.

## Oil Studio and native material painting

Menrva offers three distinct ways to work with oil-inspired marks. Ordinary brushes work with the ordinary raster painting engine. Live Oil Relief retains virtual paint amount and unlit colour for shading. Wet Material retains finite pigment and binder in mobile and fixed pools, with optional spectral and age data.

### 100 editable oil brushes

Open the Brush Library's + menu and choose Add 100 Oil Brushes. The catalogue comprises ten sets of ten: Ground, Glaze, Bristle, Model, Scumble, Broken, Wet, Knife, Detail and Gesture. The marks use different native shapes, grains, spacing, orientation, pressure and transfer controls, drawing on underpainting, glazing, direct bristle work, chiaroscuro, alla prima, scumble and broken touch. Nineteen use the existing wet-colour mixing controls. Eighty-one do not. Every installed brush remains editable and uses the selected colour.

In Wet Material, open Oil Studio material studies and choose Use material study as draft. The command copies the supported virtual transport values from a catalogue entry. Pigment, binder, spectrum, bristle settings and curing parameters stay independent; unsupported catalogue hints remain unapplied. See [all 100 brush studies](docs/oil-painting.md#oil-studio).

### Live Oil Relief

[Watch Live Oil Relief (MP4, 12 seconds)](docs/images/menrva-showcase/live/oil-live-relief.mp4). On a blank scratch canvas, the script chooses Body and Flat bristles from the Brush Library and commits three pressure-sensitive strokes through the native input path. The resulting relief marks retain the associated material data.

The Brush Library + menu offers Live Oil / Low, Body, Ridge and Round, Flat and Fan bristles. Low, Body and Ridge deposit different virtual amounts. The deformable options use twelve compliant virtual bundles responding to pressure, tilt, motion and relaxation with cached contacts.

The engine retains the simulated paint amount and unlit colour separately from the lit preview. Predicted pen movement deposits no material. Work with the ordinary pen and size/opacity controls. Exit Live Oil leaves the material in the layer.

Live Oil Relief requires built-in sRGB, at most 4,194,304 pixels and one eligible material layer. Menrva refuses unsupported selections, transforms, locks and profiles instead of painting a flat stroke. The reduced-order relief model represents neither virtual thickness in millimetres, an individual-hair brush mesh nor measured pigment optics. See [Live Oil Relief](docs/oil-painting.md#live-oil-relief).

### Wet Material

[Watch Wet Material (MP4, 18 seconds)](docs/images/menrva-showcase/live/oil-wet-material.mp4). The script opens the material controls, activates continuous contact, makes three finite-charge strokes, then reads the committed material record. The demonstration uses the illustrative three-band mode rather than full-spectrum paint or a calibrated physical pigment. The marks are intentionally small so the virtual quantities and contact behaviour can be inspected independently.

Create a genuinely blank, visible, unlocked paint layer in built-in sRGB, no larger than 1024 × 1024 pixels. Menrva checks the underlying paint, not just visible opacity. In Scientific Atelier, Wet Material, choose a pigment, contact and finite per-stroke charge. Set binder share, mobility, viscosity, pickup, deposit, directional drag, leveling and optional yield threshold. Activate / apply draft starts the mode. A successful native stroke commits on pen lift.

Each cell retains mobile and fixed quantities for four pigment stocks and binder. The brush introduces a finite charge. Deposits, pickup, later-contact redeposition and local face transfers conserve exact stock; fixed stock doesn't move. Set the load to zero to pick up or move existing paint. The optional yield gate can stop weak drag or leveling while exchange remains available. A fully inhibited contact creates neither redistribution nor an undo step.

Continuous bristle contact replaces the cached contact bank with a 24-bundle analytic footprint. Compliant ribbon strain changes the footprint's directional shape during movement. Use active paper tooth for material contact restricts the footprint using the selected native paper. With both enabled, Pressure-sensitive paper reach changes how the virtual load reaches the tooth. The contact controls neither add opacity nor claim measured absorption, force or bristle dimensions.

Choose three illustrative optical bands in the original Wet Material mode, or Full spectral material to render all 81 bands from the prepared immutable palette. Menrva retains the raw stock independently of display RGB. The native limits are a 48-pixel nominal brush diameter, 512 settled dabs, 1,048,576 total contact-cell visits and bounded regions. The applicable spectral projection budget admits 8,192 unique compositions. Menrva refuses oversized work rather than substituting lower-resolution paint.

See [Wet Material](docs/oil-painting.md#wet-material), [native paper and fidelity](docs/getting-started.md#native-fidelity-studies), [transport scratch](docs/paint-transport.md#oil-cohort-flow-scratch) and [settled-stamp processing](docs/paint-transport.md#wet-material-settled-stamps).

The continuous contact model adds independent compliant ribbon strain, paired bristle cohesion and bristle-guided directional drag. Additional optional gates account for local pigment crowding, mobile-film depth, relief-skimming contact and age-tracked volatile gradients. Gross transfers and net displacement appear separately in the material receipts. Cardinal-face requests share one admitted proportional donor allocation rather than repeatedly sampling shrinking stocks. The original behavior remains available with the additional controls disabled. See [live paint contact, transport and state](docs/paint-transport.md).

### Chronological curing

In Full spectral material, Track chronological curing gives newly introduced binder-bearing stock a birth time on the model clock. The corresponding age cohort records formulation, depth, initial oxygen and conditioning. An eight-cell depth model tracks oxygen exposure, irreversible modelled network formation and separate volatile loss. Old mobile paint preserves the original age during brush pickup and redeposition.

Set hypothetical temperature, humidity, boundary oxygen and exposure. Separate oxygen exchange, vapor loss and reversible humidity conditioning. Choose Advance retained material time. Eight model ticks equal one model hour; only the explicit advance command advances the clock. Painting, sleep and ordinary elapsed time do not. Earlier material can become less workable as the model advances.

The age book is bounded to 64 cohorts, four per occupied cell and 65,536 cell/cohort fragments. An advance admits up to 4096 ticks, with a tighter work budget. The app refuses inconsistent quantities and necessary depth-causality violations. The rates and formulations are virtual, not fitted drying schedules or conservation advice.

Native history retains the visible image, material planes, exact palette and age record together. Undo and redo restore the recorded data. Source data travel with a saved or shared spectral material project. Exiting the mode leaves the material intact. Some deliberate raster structural edits retire material into undo history. Menrva refuses new pixel Crop and Resize requests resulting in the loss of retained material, including material only held in history. A visible PNG is not a backup of the retained material.

> [!CAUTION]
> Before cropping or resizing artwork with retained oil material, save a separate ordinary raster copy. The ordinary raster crop and resize tools cannot remap the retained stock and age data.

See [chronological material](docs/oil-painting.md#spectral-chronological-material), [curing studies](docs/oil-painting.md#oil-material-studies), [layer custody](docs/paint-transport.md#native-material-editing--structural-oil-owner-custody), [crop and resize](docs/paint-transport.md#native-material-editing--crop-and-resize-with-native-oil-custody), [raster clipboard](docs/paint-transport.md#native-material-editing--native-oil-and-raster-clipboard-custody), plus [DePolo et al.](https://doi.org/10.1021/acs.macromol.4c01164), [Thomson on oxygen starvation](https://www.nationalgallery.org.uk/media/15858/thomson1978.pdf) and [Modugno et al. on humidity](https://doi.org/10.1038/s41598-019-41893-9).

### Spectral Strata Study

Open Scientific Atelier, Wet Material, Spectral Strata Study, then capture a settled cell in the selected spectral material layer. The study reads the cell's saved stock and palette, and checks the selected cell against the age record where present. A changed or busy source marks the frozen capture as detached.

Compare the captured film alone, a second hypothetical film above the captured film, or the same film underneath on a neutral backing. Both films use the admitted 81-band palette. The second film contains declared scratch quantities, not a second painted layer. The report accounts for reflected, transmitted and absorbed energy without altering the painting. The study represents neither actual paint stratigraphy, directional gloss, thin-film interference nor a new native multilayer paint compositor. See [Spectral Strata Study](docs/oil-painting.md#wet-strata-study).

## Gallery and artwork library

The Gallery is the local working library. The grid shows artwork and stacks; creation, import, organisation, selection, sharing and deletion belong to the Gallery rather than the painting canvas. Arrange artworks and stacks, open or rename an entry, or select several entries for a batch operation. Each stack maintains independent ordering, and an operation on a selected stack is not a synonym for selecting an unrelated root artwork. Gallery entries retain stable source information rather than treating a displayed order or a thumbnail as the artwork's identity.

The desktop grid culls offscreen rows. Thumbnail work is bounded and asynchronous, with admission checked against the relevant source. A stale or replaced source cannot simply reuse a thumbnail because a recycled cell happens to occupy the same screen position. The architecture avoids unnecessary work for large libraries without promising a particular loading time on every disk or GPU.

### Gallery Finder (Linux)

Open the Gallery search icon or press Ctrl+F to search saved artwork and stack metadata. Finder operates on a bounded, asynchronous read-only snapshot. Search supports normalized title and stack terms, explanations for saved-name-only matches, exact pixel dimensions, and minimum physical print dimensions at a declared PPI in the saved orientation. Sort by Gallery order, Recent or Name; navigate visible result pages from the keyboard.

**Verify metadata** checks the selected manifest, not every artwork payload. **Preview saved raster** prepares a verified public-layer snapshot only for admitted raster structures and blending, excluding private layers. Unsupported or incomplete source data refuse rather than falling back to an unrelated thumbnail. Finder cannot open, edit, delete or move artwork; return to ordinary Gallery for those actions. See [Gallery Finder](docs/getting-started.md#gallery-finder).

### Native work versus interchange

A native working project is distinct from a portable export. Menrva can import multiple selected art files, open native projects, and work with supported subsets of layered interchange and ordinary raster formats. Importers inspect actual data and can refuse malformed or unsupported input. For an OBJ requiring companion material or texture inputs, the relevant companion must belong to the admitted source rather than being guessed from an unrelated selection. Existing native artwork is not replaced by a separate open/import operation.

Common raster formats include PNG, JPEG, WebP, GIF, BMP and TIFF. Layered and document workflows include supported Procreate, PSD/PSB, OpenRaster and PDF cases. 3D import routes include the supported OBJ and USD-family cases. Support does not imply universal format or application compatibility: unsupported combinations and colour encodings must be distinguished from faithfully editable data. Keep the original source if a format cannot be represented exactly, and use the appropriate editable export or native backup instead of assuming that a flattened image contains a complete project history.

See [interoperability scope and limitations](docs/getting-started.md#readme-interoperability).

### Earlier copies and bounded native backups

If a retained earlier copy is available, use **Earlier copy** from the artwork's contextual actions. Confirm **Make copy** to create a separate editable artwork, leaving the current project and retained version intact. Choose **Show copy** to navigate to the verified new destination, or finish without changing the current view. The recovery operation has defined native admissibility limits and does not provide unlimited version history, cloud backup, or arbitrary recovery of corrupted files.

Where recorded, the earlier-version notice describes the actual reason and available date or age. Incomplete saves, unavailable native material or off-canvas paint and unresolved recovery stages produce explicit refusal or recovery notices instead of silently substituting a flattened project. Gallery selection, share, drag, backup and import actions retain the originally reviewed artwork or destination through asynchronous work.

A native fidelity backup (`.pcbak`) is a separate bounded file format for an admitted closed ordinary 2D artwork. The backup retains the supported editable project structure, the admitted undo/redo data and compatible material planes, and supports restoration to a distinct destination. The integrity digest detects changes to the packaged bytes; the digest is not a signature or authentication of a trusted source. The backup does not claim to include external plugin files, all model/board data, every earlier version, time-lapse media or every off-canvas ownership state. Export important works separately and keep independent backups.

See [native fidelity studies, admission and exact limitations](docs/getting-started.md#native-fidelity-studies).

## Reference windows and navigation

Open **Actions → Canvas → Reference** to add a native floating reference window. Position and resize the window independently of the painting canvas. The available modes provide a live overview of the artwork or a separate local reference image; on an actual supported 3D model, the corresponding model reference mode is also available. Pan and zoom the reference without pasting the reference image into the painting's layer stack. Reference display state belongs to the artwork. The ordinary imported-reference route uses a bounded display representation, without any guarantee of preserving every original source pixel or profile for scientific analysis.

Reference windows support examining the composition from a distance while working closely on one region, comparing a study against a chosen image, or keeping a model reference nearby while texturing. Use the normal canvas fit, rotation and navigation controls to return to an overview of the editing surface. A Reference window is distinct from the colour study controls and from calibrated source measurements.

## Painting on a three-dimensional surface

Work directly on admitted imported meshes, using the same painting language in a different spatial context. The 3D canvas supports OBJ/MTL and supported USD-family meshes, including packaged USDZ companions. Choose a texture set, rotate the model or work in flattened UV space, then project marks and imported imagery onto the model surface. Mesh visibility, pick and lock controls let the artist isolate the region being painted. Colour, roughness and metallic channels retain layered painting information; imported normal and ambient-occlusion maps supply supplementary surface detail. An HDR environment and up to four editable lights allow inspection of the effect of texture and illumination together, rather than confusing the colour of a material with the incident lighting.

The native layered artwork retains the admitted model and texture sets. Supported exports include OBJ with textures, USDZ, GLB for external viewers, individual PNG maps, rendered window images (PNG, JPEG or TIFF), and animated GIF/APNG turntables. Sampled UV diagnostics, area-conscious odd-sized mip handling, and selected-set albedo study provide additional ways to investigate the surface before export. The Scientific Atelier's selected albedo input is a source-colour study, not an analysis of a lit screenshot, and keeps the admitted texture-set identity separate.

The Environment value compass compares six virtual white matte directions under the current HDR environment. The selected normal-map orientation study reads the retained normal texture of the current set rather than a rendered screenshot. Both give an independent view of surface or lighting data without applying paint. See [environment value compass](docs/study-and-reference.md#environment-value-compass) and [normal-map orientation](docs/study-and-reference.md#normal-map-orientation).

The 3D canvas is a paint and texture workflow, not a general-purpose mesh modeler, character rigging suite or exhaustive USD/glTF editor. GLB is an export route, the normal and ambient-occlusion maps are not ordinary brush-painted channels, and format fidelity depends on the admitted model/material subset. See [native interoperability](docs/getting-started.md#readme-interoperability) and [native fidelity studies](docs/getting-started.md#native-fidelity-studies).

## Animation, pages and time-lapse

A painting can become a sequence without leaving the project. Animation Assist handles frame-oriented artwork with frame controls, preview and timing. Page Assist lets a document be navigated as pages when that mode is appropriate. Both modes require explicit activation rather than workspace layout changes. The time-lapse workflow preserves the recorded progression of the artwork independently of the current layers, supports compatible video export, and does not treat an already-existing partial or malformed recording as a verified complete video.

Structural frame edits preserve imported hold durations; playback stops when the underlying frame topology changes. The desktop timeline renders visible cards rather than expanding every held frame, while unresolved thumbnail work retries only the affected frames.

Share a finished piece through the admitted output for the job: PNG or JPEG for a rendered image, TIFF and supported layered interchange for other workflows, PDF for pages, animated GIF or MP4 for motion, and the native format or bounded backup when editable state matters. The precise format and platform limits are documented in [native interoperability](docs/getting-started.md#readme-interoperability). A portable visual rendering is not a replacement for the editable project and the corresponding material and history records.

## An extensible studio

Menrva retains the upstream plugin architecture. Filters can use a small WGSL program in the renderer, while sandboxed WebAssembly plugins can extend the interface and supported tools. The existing plugin API retains historical compatibility contracts and manifest keys. A plugin can provide custom panels and controls, supported artwork or layer types and admitted brush engines; artwork-modifying capabilities follow the plugin interface's explicit rules and permissions.

The historical `.procraft-plugin` extension intentionally remains recognizable. A rename of the application does not require a compatible plugin to be repackaged or the original author and licence to be removed. Plugins can be imported and enabled through **Actions → Plugins**; not every extension is available or fully compatible across every host.

The [plugin developer guide](docs/plugins.md), [plugin store documentation](docs/plugin-store.md#plugin-store), and [Mini plugin integration](docs/plugin-store.md#plugins-mini-ios) describe the actual boundaries. Compatible plugins can extend the application; plugin support is not evidence that every foreign brush engine, plugin manifest or file format is supported.

Checked native document replacement can require the original revision, listed parent and held receipt before mutation. Checked note updates can compare the exact note and grant state before retry. The additive version 2 methods protect the reviewed source from stale replacements while retaining earlier compatibility routes. Storage Folder uses checked publication, and plugin canvas operations respect pending native Wet Material input. See the [version 2 reference](docs/plugins/v2.md).

## Testing and device support

The added scientific interfaces are desktop-first. The shared engine source supports the underlying material and colour kernels; equivalent Android/iPad/iPhone scientific control surfaces are not implied. The native desktop's painting UI, numerical tests and software-Vulkan renderer have been exercised on Linux in targeted regression suites. The results do not establish a uniform GPU/device performance or retail-release guarantee.

| Area                                                                            | Current implementation and evidence                                                                                                                                                               | Important boundary                                                                                                                                                                                               |
| ------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Munsell Atlas, Solid, Colour Study and palette exports                          | Real source data; independent numerical comparison and native desktop pointer, keyboard, persistence and source-custody tests at historical feature integrations.                                 | Approximate sRGB display; no instrument, real pigment or individual observer calibration. No equivalent native phone/tablet atlas claimed.                                                                       |
| Spectral Pair, CAM16 bridge, grid sensitivity and paired illuminant attribution | Strict import/response, exact source identity and actual desktop UI fixtures, including authorized local original CIE files in the verified-file controls.                                        | No bundled CIE spectra; generic imports are not authenticated measurements.                                                                                                                                      |
| Scientific Atelier, Paper/Tooth, Backings and reference geometry                | Native source snapshots, independent panels, capsule source validation and selected native interaction tests.                                                                                     | Bounded proxies and declared geometry, not unbounded source-resolution analytics, measured porosity or solved camera calibration.                                                                                |
| Expanded Film Lab and Pigment Lab diagnostics                              | Numerical kernels, historical targeted native tests, passive-energy checks and conserved virtual ledgers.                                                                                                | Detached studies, not automatically applied real chemistry, pigment mixing from RGB or calibrated paint constitutive laws.                                                                                       |
| Oil Studio and Live Oil Relief                                                  | Native editable brush catalogue and retained virtual relief path; real stroke/pressure and layer ownership tests.                                                                                 | Ordinary brush catalogue is not an oil simulation; independent bounded Live Oil owner.                                                                                                                           |
| Wet Material and chronological oil                                              | Pen input, raw stock, age ledger, spectral rendering, save/undo/custody and bounded transport fixtures; exact equality in native tests against earlier settled-stamp and scratch implementations. | Small experimental canvas/region limits; no exact chemical calibration, arbitrary-layer spectral scene compositor, geometric material remapping, every wet-on-wet phenomenon or real-time GPU latency guarantee. |
| Native 3D texture/Albedo studies                                                | Selected texture source analysis, UV diagnostics and area-correct odd-size mip calculations in the real model ownership path.                                                                     | Not a material inverse from RGB, a calibrated BRDF/lighting measurement or a full physically exact rendering suite.                                                                                              |
| Gallery Finder and adaptive typography | Linux read-only capture/query/preview and native text inspector routes with targeted source regression fixtures. | No modification through Finder; equivalent Finder on other operating systems not claimed. |
| Automatic selection and source library | Optional bounded gap barrier, explicit sampling owner and distinct Shape/Grain catalogs in platform source. | Existing defaults preserved; individual device behavior still needs native validation. |

### Further development

Development goals, not current capabilities:

- [ ] Broader canvas and material-region limits, with bounded memory and retained-state regression tests.
- [ ] A full-spectrum compositor for arbitrary multilayer artwork and material-aware geometry changes.
- [ ] Higher-fidelity contact and fluid transport models, with independent numerical and native tests.
- [ ] Physical curing, cracking, wrinkling and other film models with appropriate measured parameters and validation.
- [ ] Native device qualification for the newer scientific and material workflows.

RGB colour alone cannot identify real pigment spectra, surface roughness or chemistry.

See [Supplemental research and implementation roadmap](docs/engineering-and-research.md#supplemental-research) and [Native interoperability](docs/getting-started.md#readme-interoperability) for wider model, file exchange, painting and source-admission boundaries.

## Coming from ProCraft

The ordinary painting workflow remains recognizable for artists migrating from ProCraft. The original Rust engine and conventional brush tools remain the foundation, and Menrva retains compatible native artwork recognition and supported interchange formats. New material owners and scientific studies are optional workflows.

<p align="center"><img src="assets/app-icon/menrva-mini-256.png" width="80" alt="Menrva Mini Sentinel Nib icon"></p>

Menrva has a **new installed application identity** on Android and iOS. The main application uses `hex.vncvltvred.menrva`; the separate phone edition, **Menrva Mini**, uses `hex.vncvltvred.menrva.mini`. The new identities are separate from older ProCraft installations.

> [!WARNING]
> Export original projects, brushes and palettes from ProCraft before changing applications. Import the exported files into Menrva and verify each transfer while the original app is still installed. Menrva-specific material and study data may not round-trip to ProCraft or other applications. Keep the native originals and ordinary exports.

Read the [Android identity migration instructions](docs/getting-started.md#android-identity-migration) and [iOS identity migration instructions](docs/getting-started.md#ios-identity-migration) before moving an existing working library.

## Downloading Menrva

<p align="center"><a href="https://github.com/vncvltvred/menrva/releases"><strong>View the published Menrva releases on GitHub</strong></a></p>

Menrva is in beta. The repository's release workflow defines the following packages; a defined build target is not a promise that every file is present in a particular release. Check the published release's actual assets for the target system.

| Platform               | Package when published                               | Notes                                                                                                                                                               |
| ---------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Android tablets        | `menrva-<version>-android-arm64.apk`                 | Legacy armeabi-v7a for older 32-bit hardware and x86_64 for compatible Intel/AMD devices; choose the correct architecture.                                          |
| Android phones         | `menrva-mini-<mini-version>-android-arm64.apk`       | Separate Mini application and phone UI. Other ABI variants are defined.                                                                                             |
| Windows x64            | `menrva-<version>-windows-x64.msi` or portable ZIP   | The ARM64 variant is only for compatible Windows on ARM devices.                                                                                                    |
| Windows ARM64          | `menrva-<version>-windows-arm64.msi` or portable ZIP | Not interchangeable with the x64 installer.                                                                                                                         |
| Linux x86_64 / aarch64 | architecture-specific AppImage, DEB or TAR.GZ        | Video and PDF workflows on Linux use system FFmpeg and Poppler utilities. AppImage zsync companions are produced for qualifying public release tags.                |
| macOS                  | `menrva-<version>-macos-universal.dmg`               | Native macOS source and release job exist; availability depends on the actual Apple build and publication. Signing/notarization require the associated credentials. |
| iPad                   | `menrva-<version>-ipados-unsigned.ipa`               | Unsigned sideloading route, subject to actual artifact publication and device qualification.                                                                        |
| iPhone                 | `menrva-mini-<mini-version>-iphoneos-unsigned.ipa`   | Distinct native compact Mini source and bundle identity; simulator/device qualification remains separate.                                                           |

Both Mini downloads use the version in [Mini’s version file](mini/android/version.properties). A [nightly build](docs/getting-started.md#release-workflow) adds the same date and build number to the Full and Mini versions.

Android users can also follow the fork's GitHub releases through [Obtainium](https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/vncvltvred/menrva). The [upstream ProCraft community](https://discord.gg/AbYsjXU8rj) is an upstream community, not an official claim of Menrva support or endorsement.

### Linux packaging

The existing release flow builds the actual AppImage, Debian package and portable archive for the configured Linux architectures. Additional RPM, Arch, Flatpak and Snap packaging definitions and tests are in [packaging/linux](packaging/linux/). The additional definitions are candidate package formats, not a claim that all repositories or stores have published or signed packages. Native installation, sandbox permissions, distro integration and architecture qualification remain distinct checks.

For NixOS, the repository also provides a flake. The checked-in package pin still references an exact historical upstream package until a Menrva artifact has been published and pinned; the older attribute remains a compatibility alias.

- Run: `nix run github:vncvltvred/menrva` (flakes enabled).
- Add `menrva.url = "github:vncvltvred/menrva";` to the flake inputs and use `nixpkgs.overlays = [ menrva.overlays.default ];` with `environment.systemPackages = [ pkgs.menrva ];`.
- Alternatively use nixpkgs' `appimage-run` on the appropriate published AppImage.

The public tagged release channel can provide the matching `.AppImage.zsync` delta-update metadata. The metadata is not an application, update service or signature. An external compatible AppImage updater may use the companion metadata against the matching release.

### iPad and iPhone

Where the corresponding unsigned IPA is published, installation requires a suitable sideloading or signing workflow for the device and account. The iPad and iPhone Mini are separate application bundles. See the [iOS identity migration guide](docs/getting-started.md#ios-identity-migration) and the actual Apple-target build instructions below. Follow the sideloading tool's current documentation for signing, device trust, Developer Mode and any account-specific expiry or install restrictions; the requirements are not controlled by Menrva.

## Engineering philosophy

Menrva uses the shared Rust engine and wgpu renderer, Kotlin/Jetpack Compose on Android, egui on desktop and SwiftUI over the native core on Apple's mobile platforms. Engineering priorities include bounded memory, direct ownership of source data and elimination of repeated computation. For example, the settled Wet Material path reuses transport scratch space while computing the same donor and receiver quantities for every dab.

Recent optimisation targets exact reuse rather than reduced output quality: immutable scientific analysis results and paper/tooth maps, spectral and colour-transfer lookup tables, bounded model visibility and projected depth scratch, albedo mip and texture bindings, virtualized Gallery and animation rows, visible brush previews, and in-place time-lapse frame compaction. Source-level improvements avoid repeated work without promising universal frame-rate gains. The optional [Forge development cache](docs/engineering-and-research.md#forge-development-cache) provides an isolated Linux build-cache path; engine-only code generation remains an explicitly gated experiment, separate from release builds.

Optimisation aims to preserve decoded pixels, rendering quality, source records, pen history and the meaning of undo/redo as work becomes faster. Numerical and source-level checks can show that a particular copy, scan or optical operation is avoided; actual latency and memory improvements require matched workloads on the same hardware, controlled input and comparable artifacts. Native targeted tests on Linux software Vulkan are meaningful evidence for the corresponding code paths, not a promise of instantaneous rendering or equal performance on a physical Android tablet, iPhone or discrete GPU.

Scientific computations also keep a clear distinction between measured inputs, declared models, virtual parameters and display approximations. A study should make assumptions as clear as results. Exactness within a bounded model should never be confused with the complete complexity of the material world.

## Building from source

The code is organised as a shared native engine and platform-specific clients. From a checked-out repository, use the relevant platform tools, locked dependency state and current build documentation rather than guessing the necessary version or build architecture.

### Desktop

```sh
cargo run --release -p menrva-desktop
```

The Windows package pipeline uses [packaging/windows/package.ps1](packaging/windows/package.ps1) and WiX v5; Linux uses [packaging/linux/package.sh](packaging/linux/package.sh), nfpm and appimagetool. See [release workflow](docs/getting-started.md#release-workflow) for exact tag-derived version, independent architecture, signing and artifact verification behaviour.

### Android

With Rust's `aarch64-linux-android` and `x86_64-linux-android` targets, JDK 17 or newer, Android SDK API 37, NDK 29.0.14206865, and a compatible pinned cargo-ndk installed, build from the `android` folder:

```sh
./gradlew assembleFullRelease -Pprocraft.abis=arm64-v8a
./gradlew assembleMiniRelease -Pprocraft.abis=arm64-v8a
```

The commands build the main and Mini flavors respectively, including the native Rust library and generated Kotlin bindings. A release-signed distribution requires the relevant release credentials; a debug-signed build is not a substitute for a published release. For local iterative work, choose the appropriate debug task in Android Studio or Gradle. The compact test module now uses `:mini-ui`; use `-Pprocraft.mini=true` to admit the separate library tests. Earlier property and lifecycle-task aliases remain supported; historical plugin wire values are unchanged.

### Apple mobile platforms

On a Mac with Xcode and XcodeGen, the checked-in scripts generate the supported family-specific builds:

```sh
ios/build-ipa.sh --edition ipad
ios/build-ipa.sh --edition mini
bash ios/test-mini.sh
```

The last command requires an Apple silicon Mac and runs the hosted and UI tests on an available iPhone simulator with iOS 17 or later. Source/build scripts alone are not confirmation that the actual target device passed. Review Apple's toolchain and signing requirements before attempting distribution.

### Repository map

| Path                              | Responsibility                                                                                                              |
| --------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| [crates/engine](crates/engine)    | Editable document, layer and brush models, geometry, file interchange foundations and view state.                           |
| [crates/gpu](crates/gpu)          | Native wgpu textures, painting, compositing and projection; GPU-backed display, model rendering and readback.               |
| [crates/core](crates/core)        | Shared native session, history and interaction ownership, scientific models, Gallery, export, plugin and UniFFI boundaries. |
| [desktop](desktop)                | egui desktop editor, workspaces and currently desktop-first scientific interfaces.                                          |
| [android](android)                | Main Android application and Gradle build orchestration.                                                                    |
| [Mini source](mini)             | Native compact Android edition source and shared build logic.                                |
| [ios](ios)                        | iPadOS and iPhone Mini SwiftUI integrations over the shared native core, Apple build tooling.                               |
| [plugins](plugins) and [sdk](sdk) | Bundled plugin implementations and developer interface.                                                                     |
| [packaging](packaging)            | Native platform package definitions, desktop integration and release verification.                                          |

`cargo test --workspace` is the ordinary broad Rust test command. Some native GPU, CIE dataset or platform fixtures require explicit local prerequisites. See the linked feature documents for bounded cases and exact format requirements. Testing an individual source path is not equivalent to qualifying every application build.

## Translation and accessibility

Application strings use the shared translation system. Pass new labels, accessibility text and notices through `tr`; use complete messages with numbered placeholders where values reorder between languages. Keep persistent keys, brush settings and artist-authored artwork names outside the translation lookup. Run `python tools/check_i18n.py --catalog` to list message keys and `python tools/check_i18n.py --catalog --complete` to inspect missing translations. The language catalogs live in [crates/core/src/i18n](crates/core/src/i18n), with registration in [crates/core/src/i18n.rs](crates/core/src/i18n.rs).

The application follows the system language unless a supported language is selected in preferences. Android generates native strings through the Gradle build; Apple's localisation scripts and the desktop's saved preferences maintain the corresponding host routes. The historical `PROCRAFT_LANGUAGE` environment variable remains a compatibility control for a single desktop run. Plugin manifest localisations likewise retain existing interface keys.

## Credits and licence

The inherited ProCraft source remains available under [MIT](LICENSE-MIT) **or** [Apache-2.0](LICENSE-APACHE), at the recipient's option, as provided by the original project. The Menrva maintainer separately dedicates original Menrva contributions to the public domain under [the Unlicense](UNLICENSE), within the scope of the maintainer's copyright. The dedication leaves upstream licensing obligations, third-party terms and attribution intact. A file or commit combining inherited and original material retains the applicable original terms for the inherited portions. The official template is available from [unlicense.org](https://unlicense.org/) (SPDX identifier [Unlicense](https://spdx.org/licenses/Unlicense.html)).

The original ProCraft engine, interface and artwork demonstration remain the work of the upstream contributors. The source repository preserves attribution for the upstream painting _Dusk_ and the historical tablet demonstration. _Counterpoint in Oxide_ and _Open Letters_ are original procedural illustrations. The videos record Menrva's desktop renderer during scripted feature interactions and, in the oil clips, native synthetic pressure strokes, rather than tablet recordings or measurements of physical pigment. The layer images, generators and capture receipts are included.

Fonts, icons, light panoramas, libraries, original numerical data and the corresponding licences are documented in [NOTICE](NOTICE), [ATTRIBUTION.md](ATTRIBUTION.md), and the relevant feature-specific provenance files. Historical format names, licenses and attribution are retained rather than rewritten to imply that the fork originated upstream work.

---

<p align="center">
  <a href="https://tenor.com/view/breaking-bad-yeah-science-smile-gif-13264844">
    <img src="docs/images/menrva-showcase/yeah-science.gif" alt="Jesse Pinkman: Yeah, science!" width="750">
  </a>
</p>

<h1 align="center">Now artists can science!</h1>
