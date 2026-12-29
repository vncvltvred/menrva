# Oil Studio and native material painting

Ordinary editable oil-inspired brushes, Live Oil Relief, and Wet Material all render marks through the native studio but retain different underlying state. Choose a painting mode explicitly before creating a new material layer; the catalogue alone never creates retained stock. Full spectral material and chronology require admitted source coefficients and separate controls. This manual explains setup, hand contact, optical projection, explicit time advancement and the detached strata comparison; see the companion transport chapter for detailed inventory and edit custody.

The relationship between the three modes is easy to miss in a rendered stroke. Ordinary oil brushes can simulate an impasto-like mark without storing height; Live Oil Relief stores a virtual amount for lighting; Wet Material stores conserved stock that may survive invisibly in a transparent binder. Selecting an oil brush does not enable either retained state model.

## In this chapter

- [Oil Studio: 100 original, editable brush studies](#oil-studio)
- [Experimental live oil relief](#live-oil-relief)
- [Wet Material](#wet-material)
- [Full-spectrum Wet Material and chronological oil](#spectral-chronological-material)
- [Spectral Strata Study](#wet-strata-study)
- [Oil material studies and deformable contact](#oil-material-studies)

<a name="oil-studio"></a>

## Oil Studio: 100 original, editable brush studies

From the Brush Library’s plus menu, choose **Add 100 Oil Brushes**. The action appends ten sets of ten native editable brushes, with original short names, stable catalogue numbers and independent library-slot IDs. Installation is explicit; reinstalling creates new disambiguated editable sets rather than overwriting existing copies. Adjust pressure curves, opacity, shape, grain, size and applicable wet-mix settings in ordinary Brush Studio. The current brush, colour, canvas, stock library, historic origins, imports and saved artwork remain unchanged. The native stamp renderer, rather than the retained material solver, owns these brush presets.

These designs use the existing shape and grain masks (not 100 new brush-tip assets), authored native spacing, orientation, size/opacity, pressure/lean and scatter, and the app's current GPU mixing modes. Nineteen opt in to the existing wet-color mixing controls; eighty-one do not. All use the currently selected artist color, never a baked color variant. Names such as "knife", "impasto", "lift", and "resin" describe intended visible mark character, not actual palette-knife mechanics, scraping, chemistry, or actual retained paint height. Some visual "dry" studies intentionally preserve translucent openings. A glaze-like or scumble-like effect still depends on the artist's chosen colors and underpainting.

<a name="oil-studio--grounded-art-direction"></a>

### Grounded art direction

This is an original catalogue of digital mark studies, not historical brush replicas or a reconstruction of images from books. Relevant institutional explanations:

- [National Gallery: Oil](https://www.nationalgallery.org.uk/paintings/glossary/oil) describes the historical medium and its comparatively slow drying. Underpainting, blocking and glazing here are distinct transferable brush grammars, not an implementation of the oil binder.
- [National Gallery: Glaze](https://www.nationalgallery.org.uk/paintings/glossary/glaze) distinguishes translucent films and [Scumble](https://www.nationalgallery.org.uk/paintings/glossary/scumble) describes the thin lighter layer. These suggest capped/translucent smooth coverage vs broken ground-aware thin cover; the program does not impose a paint color or claim pigment optics.
- [National Gallery: Impasto](https://www.nationalgallery.org.uk/paintings/glossary/impasto) and [Getty: The Emotion behind Van Gogh's Brushstrokes](https://www.getty.edu/news/impasto-paint-how-to-van-gogh-art-style-technique/) describe genuinely built-up physical paint. We have not inferred thickness from those works; present Knife presets draw loaded-looking shape and edge marks only.
- [The Metropolitan Museum of Art: Impressionism, Art and Modernity](https://www.metmuseum.org/essays/impressionism-art-and-modernity) discusses the discrete broken touches and color interactions of the period. The Broken group uses explicit separated spacing, varied form, direction and controlled jitter; it does not choose the artist's palette or claim optical pigment mixing.
- The Model group uses narrow-to-broad turns, disappearing edges, soft-to-hard transitions and fine pressure response in contrast to broken marks. The Gesture group combines controlled scatter, alternative geometry and the existing color-carry modes, without duplicating any artist's exact brush or painting.

<a name="oil-studio--current-vs-future-material-guide"></a>

### Current vs future material guide

The source's typed `FutureMaterial` is a separate authored guide for a prospective, explicitly opted-in retained layer owner. Values 0..100 mean only relative design intent. No field is a calibrated mass, thickness, viscosity, yield stress, elapsed drying time, reflectance coefficient, pigment concentration, or real transmittance. The rigid distinction matters: the existing ordinary `Brush` parser can retain `height_amount` as studio metadata, and `PickUp.height` belongs to explicitly admitted retained-layer/plugin stamps, not an ordinary brush preset. None of these 100 brushes writes that height control or a PickUp, enables a new stored layer, changes the existing paper or pigment model, bypasses alpha/selection constraints, or grants physical deposit. A future relief owner may consume a validated distinct deposit hint after explicit admission. Existing wet pull/charge/dilution/attack/grade and body describe the current color-mix renderer; those aren't material science constants either. Never map brush RGB to a named pigment or derive physical values from a label.

Future tuple order: **deposit / load capacity / pickup / adhesion / flow resistance / leveling / set mobility / transmission hint**. Source is the immutable `oil_studio::PRESETS` catalogue and lookup `oil_studio::preset(id)`. The editable library copy is not a trusted material receipt even if its number remains in its name.

**Explicit optional Wet Material mapping:** in Scientific Atelier → Wet Material → Oil Studio material studies, choose a stable catalogue ID and select **Use material study as draft**. This maps the original deposit, pickup, flow resistance and leveling hints to relative 0..1024 controls; load capacity maps to 0..850,000 virtual brush-load units. The qualified age-preserving native flow route admits the catalogue's leveling and retains current artist-selected drag. The separate Stage3-compatible zero-flow mapping remains available for old bounded callers; no automatic upgrade or transport activation occurs. Adhesion, setting mobility and transmission hints remain unapplied because they have no equivalent admitted owner. The chosen pigment slot, binder share, bristle/contact mode, mobility, current immutable palette and curing settings are preserved. The three-band or full spectral optical owner remains independent. Mapping is a starting draft only, never a grant; activate explicitly and paint through the actual bounded native pen path. It does not apply the installed library brush’s mask, infer pigment from RGB, bind a palette, simulate knife scraping or assert calibrated material physics.

<a name="oil-studio--catalogue-all-exactly-100"></a>

### Catalogue (all exactly 100)

<a name="oil-studio--oil--ground--underpainting-blocked-masses-working-grounds"></a>

#### Oil / Ground — Underpainting, blocked masses, working grounds.

| ID | Name | Current color-mix path | Intended native mark | Future tuple (inactive) |
|---|---|---|---|---|
| OIL-001 | Panel Seal | dry | Broad continuous ground with overlapping fixed flat footprints. | 36/75/8/80/48/72/45/12 |
| OIL-002 | Umber Map | dry | Lean broken block-in with same stationary ground tooth between strokes. | 26/52/10/64/72/32/30/35 |
| OIL-003 | Rubbed Ground | dry | Soft axially squashed veil, useful for wiping-looking broad mass. | 12/42/14/57/35/81/65/72 |
| OIL-004 | Grisaille Scaffold | dry | Fine edges work into square tonal patches with pressure-stable tip width. | 58/63/8/75/65/46/39/20 |
| OIL-005 | Imprimatura Sweep | dry | Soft wash-shaped stamp and capped broad opaque-distance stroke. | 10/35/10/54/30/86/73/85 |
| OIL-006 | Cross-Grain Foundation | dry | Follows the mark while grain is fixed so crossing strokes retain texture. | 48/72/18/73/65/24/29/16 |
| OIL-007 | Ground Drag | dry | Asymmetric dry tips stretch the foundation into directional scratches. | 32/50/6/70/82/15/19/30 |
| OIL-008 | Value Mass Trowel | dry | Wide geometric stamp, reduced pressure response and dense build-up. | 78/90/14/85/76/16/22/8 |
| OIL-009 | Powdered Sketch | dry | Open granular dots and pressure-dependent opacity on a narrow size band. | 14/38/5/42/75/11/22/55 |
| OIL-010 | Notan Wedge | dry | Counter-turned hard wedge blocks, one clean mark per crossing. | 59/64/10/76/72/25/28/13 |

<a name="oil-studio--oil--glaze--early-oil-and-renaissance-inspired-thin-translucent-marks"></a>

#### Oil / Glaze — Early oil and Renaissance-inspired thin translucent marks.

| ID | Name | Current color-mix path | Intended native mark | Future tuple (inactive) |
|---|---|---|---|---|
| OIL-011 | Amber Film | dry | Soft uniform glaze cap with no tooth interruption; user selects color. | 4/28/6/51/18/96/86/95 |
| OIL-012 | Velatura Ribbon | dry | Flattened elliptical film with stroke direction and smooth opacity layering. | 11/31/9/55/27/86/75/82 |
| OIL-013 | Resinous Veil | dry | Transparent soft roll fades with light pressure over a fixed fine grain. | 6/38/18/55/22/89/80/90 |
| OIL-014 | Cameo Edge Film | dry | Hard elliptical edge lays capped thin color without wet pickup. | 7/30/4/62/31/77/65/88 |
| OIL-015 | Layered Reflection | wet, before stroke | Capped narrow swaths sample original before-stroke color through native wet glaze. | 8/46/23/58/25/82/76/84 |
| OIL-016 | Tinted Haze | wet, before stroke | Diffuse wet glaze with long overlapping softness; samples captured before stroke. | 9/34/40/48/15/95/89/92 |
| OIL-017 | Facet Varnish | dry | Precise hard-ended thin slivers to organize specular facets; no physical varnish. | 12/37/4/64/32/78/63/76 |
| OIL-018 | Feather Film | dry | Feather-like trails and pressure-scaled soft thin transfers. | 5/28/8/46/23/88/74/89 |
| OIL-019 | Transparent Stipple | dry | Fixed exposed background between discrete patterned dots, low coverage. | 9/24/3/52/42/60/58/76 |
| OIL-020 | Petal Glaze | dry | Rounded irregular imprint, cumulative translucent values rather than cap. | 14/43/13/56/34/72/68/75 |

<a name="oil-studio--oil--bristle--baroque-and-direct-bristle-modeling"></a>

#### Oil / Bristle — Baroque and direct bristle modeling.

| ID | Name | Current color-mix path | Intended native mark | Future tuple (inactive) |
|---|---|---|---|---|
| OIL-021 | Split Hog | dry | Follows curved paths with pronounced bristle tip separation and grain motion. | 69/85/20/84/78/22/24/12 |
| OIL-022 | Splayed Hog | dry | Long broad streaks rotate across stroke, preserving coarse bristle direction. | 66/80/15/78/82/17/23/17 |
| OIL-023 | Chiaroscuro Chisel | dry | Hard straight edges and pressure-shaped narrow chisel for decisive light-dark boundaries. | 74/83/12/86/78/19/20/7 |
| OIL-024 | Spring Bristle Filbert | dry | Rounded coarse elongated tip flexes width under slow pressure change. | 63/81/26/76/69/39/36/19 |
| OIL-025 | Dry Hog Cut | dry | Narrow dragged tooth leaves dry gaps in an otherwise opaque stroke. | 43/63/6/70/91/9/14/27 |
| OIL-026 | Spiral Filament | dry | Counter-following ridged brush breaks regular directional marks into arcs. | 54/65/13/71/70/43/51/24 |
| OIL-027 | Blunt Bright | dry | Short flat stock tip and compact high-opacity squared shape, for planar modeling. | 74/77/10/84/79/20/26/8 |
| OIL-028 | Forked Light | dry | Separated twig-like lobes retain sparse openings between multiple dabs. | 39/54/12/65/80/28/31/25 |
| OIL-029 | Soft Bristle Merge | wet, current stroke | Loaded bristle stamps wet-source current stroke, preserving directional grain. | 73/91/41/76/61/34/51/14 |
| OIL-030 | Broken Fan Light | dry | Spread wisps cross plane, with multi-dab stagger for broken opaque light. | 48/68/13/69/71/24/28/24 |

<a name="oil-studio--oil--model--academic-and-portrait-edge-modeling"></a>

#### Oil / Model — Academic and portrait edge modeling.

| ID | Name | Current color-mix path | Intended native mark | Future tuple (inactive) |
|---|---|---|---|---|
| OIL-031 | Velvet Filbert | dry | Solid soft oval turns along a mark to preserve one modeled edge. | 37/64/14/75/42/77/58/33 |
| OIL-032 | Licked Transition | dry | Very soft round small close stamps with capped opacity ramp. | 20/56/21/73/25/89/74/58 |
| OIL-033 | Sable Contour | dry | Narrow hard-edged round tip with substantial width pressure response and taper. | 34/58/8/74/56/60/45/26 |
| OIL-034 | Cheek Plane | dry | Flattened irregular loaded brush holds width while pressure shapes opacity. | 51/70/19/77/50/60/47/22 |
| OIL-035 | Lost Edge Mop | wet, before stroke | Diffuse asymmetric soft brush picks before stroke, thin film at gentle pressure. | 19/44/54/63/24/90/85/65 |
| OIL-036 | Hard-Light Modeler | dry | Lean angular stamp retains flat edge at corner, strong pressure width. | 67/74/12/86/72/24/27/9 |
| OIL-037 | Silk Shoulder | dry | Rotates with lean direction to shape transitions and textured elliptical lay. | 36/61/16/69/39/74/64/35 |
| OIL-038 | Thin Shadow Bridge | wet, current stroke | Gentle cumulative oil-looking shade between edges; smooth native wet pick from current. | 18/50/48/68/28/80/76/61 |
| OIL-039 | Linen Turn | dry | Coarse stationary weave on soft rounded filbert for tactile plane transitions. | 44/68/16/75/54/53/44/33 |
| OIL-040 | Satin Corner | dry | Imprint fixed flat angle, reverse opacity response for feathering on firm pressing. | 50/65/6/83/57/61/41/29 |

<a name="oil-studio--oil--scumble--feathered-broken-lightly-applied-atmosphere"></a>

#### Oil / Scumble — Feathered, broken, lightly applied atmosphere.

| ID | Name | Current color-mix path | Intended native mark | Future tuple (inactive) |
|---|---|---|---|---|
| OIL-041 | Dry Sky Veil | dry | Low-opacity dry coarse coverage across a soft cloud form and stationary tooth. | 19/41/7/45/84/22/30/46 |
| OIL-042 | Soot Scumble | dry | Broken pressure bleed against rough fixed texture, small stippled disc. | 20/40/4/58/90/13/22/49 |
| OIL-043 | Mist Wisp | dry | Thin elongated pressure-tapered fan, soft overlap at longer spacing. | 8/29/5/47/35/83/69/78 |
| OIL-044 | Crossed Chalk Film | dry | Two diagonal hatch impressions and offset gaps lay a thin broken field. | 18/42/5/55/85/19/26/53 |
| OIL-045 | Dusty Horizon | dry | Long narrow rotating dry edge with near-fixed height and softness on press. | 23/50/7/58/78/28/41/44 |
| OIL-046 | Furled Cloud | dry | Multiple differently angled broken soft puffs, fixed coarse underlayer. | 27/50/11/62/79/31/42/39 |
| OIL-047 | Lean Linen Feather | dry | Soft elongated feather oriented by actual tilt, paper marks held in place. | 15/39/8/50/70/43/53/55 |
| OIL-048 | Grit Frost | dry | Wide stock square broken by sparse pores and slow cumulative overlap. | 29/48/5/61/94/12/17/28 |
| OIL-049 | Wind-Torn Wash | wet, before stroke | Low wet dilution from-before under sparse dried-looking broad streaks. | 16/36/29/49/49/73/70/68 |
| OIL-050 | Flecked Air | dry | Tiny random dabs of multi-tip with extremely low sustained transfer, color untouched. | 14/31/3/41/81/28/31/61 |

<a name="oil-studio--oil--broken--impressionist-inspired-discrete-and-directional-strokes"></a>

#### Oil / Broken — Impressionist-inspired discrete and directional strokes.

| ID | Name | Current color-mix path | Intended native mark | Future tuple (inactive) |
|---|---|---|---|---|
| OIL-051 | Sunlit Dash | dry | Broad discrete flat touches with a modest pressure response and deliberate gaps. | 68/77/9/82/75/17/23/10 |
| OIL-052 | Division Dot | dry | Separated round hard dabs, fixed small size response for optical mixture. | 54/62/4/77/66/23/23/13 |
| OIL-053 | Tachist Chips | dry | Offset square dot pattern with angled scatter and multi-stamp count. | 58/68/9/77/75/16/21/12 |
| OIL-054 | Water Shiver | dry | Long thin marks remain turned orthogonally as the path changes. | 32/54/8/66/50/55/47/31 |
| OIL-055 | Faceted Meadow | dry | Rotating diamond-shaped marks with variable spacing impressions but clean opaque fill. | 69/74/12/80/80/22/29/12 |
| OIL-056 | Grassy Bristle | dry | Long multi-lobe grass tip follows path side-on to create parallel short streaks. | 53/65/10/72/78/19/25/18 |
| OIL-057 | Orchard Dabs | dry | Irregular compact dab contours with independent count and jitter. | 48/65/16/72/64/39/36/24 |
| OIL-058 | Broken Wave | dry | Directional wave-shaped streak uses counter-follow and curved uneven footprint. | 59/68/18/73/73/26/32/16 |
| OIL-059 | Pavement Patch | dry | Chunky square patch and fixed coarse grain with low pressure opacity sensitivity. | 73/82/11/83/82/18/23/9 |
| OIL-060 | Light Filament | dry | Narrow spindle creates elongated daubs that retain separation in short turns. | 52/62/6/79/70/24/24/14 |

<a name="oil-studio--oil--wet--alla-prima-opt-in-native-wet-color-mixing"></a>

#### Oil / Wet — Alla prima opt-in native wet-color mixing.

| ID | Name | Current color-mix path | Intended native mark | Future tuple (inactive) |
|---|---|---|---|---|
| OIL-061 | Loaded Alla Prima | wet, current stroke | Native current-stroke mixing with generous load and modest pickup under an irregular tip. | 84/94/35/82/57/39/51/10 |
| OIL-062 | Wet Sable Seam | wet, current stroke | Narrow compliant round gently pulls neighboring color through a smooth path. | 28/44/76/63/24/83/85/49 |
| OIL-063 | Brushed Fusion | wet, current stroke | Bristle separation remains while loaded current-stroke blending samples dense color. | 66/83/61/74/44/57/64/20 |
| OIL-064 | Dragged Transition | wet, current stroke | Asymmetric elongated tip with high pull and low charge for color-leading tails. | 17/27/87/55/25/72/90/53 |
| OIL-065 | Wet Fan Softener | wet, current stroke | Multiple fan wisps and high blur soften broken contours without a solid circular tip. | 15/30/72/52/21/91/87/63 |
| OIL-066 | Layer-Locked Tint | wet, before stroke | True before-stroke wet sample: repeated stamps do not use fresh same-stroke color. | 31/55/53/68/32/74/77/48 |
| OIL-067 | Wet Overlap Block | wet, current stroke | Strong chisel with wet from-current load and body, clean pressure-stable widths. | 88/95/40/85/72/27/43/7 |
| OIL-068 | Rims in the Wet | wet, before stroke | Hard tapered oval retains pronounced edge as diluted mix transfers from-before. | 53/73/47/76/51/48/57/26 |
| OIL-069 | Flocculated Mix | wet, current stroke | Granular moving grain, variable regular dabs and native graded wet mixing. | 40/58/65/64/47/56/78/35 |
| OIL-070 | Vein Pull | wet, current stroke | Long hair ridges pull color from previous positions, narrower at light pressure. | 24/45/82/72/38/61/82/42 |

<a name="oil-studio--oil--knife--firm-flat-substantial-looking-edge-deposits-no-2d-relief-yet"></a>

#### Oil / Knife — Firm, flat, substantial-looking edge deposits; no 2D relief yet.

| ID | Name | Current color-mix path | Intended native mark | Future tuple (inactive) |
|---|---|---|---|---|
| OIL-071 | Broad Knife Lay | dry | Firm opaque square-cornered loaded lay; actual digital thickness is not stored yet. | 100/98/7/90/90/8/12/4 |
| OIL-072 | Diamond Knife | dry | Broad planar edged diamond turns in the hand for overlapping faceted strokes. | 89/94/10/87/84/13/18/5 |
| OIL-073 | Trowel Edge | dry | Very narrow rigid flat blade-like digital footprint, aligns perpendicular to stroke. | 75/83/12/86/92/8/15/7 |
| OIL-074 | Lobed Daub | dry | Rounded lumpy loaded imprint builds saturated discrete paint-like masses. | 95/99/14/89/86/12/15/5 |
| OIL-075 | Scored Knife | dry | Sparse directional hatch breaks firm dense fill into scratch-like striations, not actual scrape. | 82/91/12/85/95/5/10/7 |
| OIL-076 | Pushed Bank | wet, current stroke | Broad wet flat current-stroke body lending neighboring-color carry at boundaries. | 96/100/50/90/88/12/43/5 |
| OIL-077 | Palette Knife Flick | dry | Short wedge dabs in turning directions with hard narrow tip. | 84/89/10/84/87/12/16/6 |
| OIL-078 | Relief Comb Illusion | dry | Distinct bristle clusters on moving dry patches leave actual texture breaks. | 90/97/17/86/94/7/12/7 |
| OIL-079 | Opposed Plane | dry | Counter-steering hard square forms opposing edge rhythms despite same travel. | 82/92/5/89/89/11/13/5 |
| OIL-080 | Peaked Deposit Illusion | dry | Broken dense triangular or irregular solid dab with pressure late onset, no actual peaks. | 98/98/6/90/96/5/14/4 |

<a name="oil-studio--oil--detail--small-liners-drawn-filaments-and-articulate-marks"></a>

#### Oil / Detail — Small liners, drawn filaments and articulate marks.

| ID | Name | Current color-mix path | Intended native mark | Future tuple (inactive) |
|---|---|---|---|---|
| OIL-081 | Rigger Hairline | dry | Long smooth geometric round with strong pressure-size reduction and line taper. | 22/47/7/76/50/67/48/20 |
| OIL-082 | Lettering Filbert | dry | Tiny angled fixed flat imprint makes serif-like corner turns rather than round stroke. | 42/55/5/81/66/39/38/14 |
| OIL-083 | Incised-Look Edge | dry | Hard needle marks leave spaces between dabs; draws color only, no cut. | 24/45/4/74/79/15/19/21 |
| OIL-084 | Botanical Vein | dry | Spindle-shaped responsive narrow tip with strong pressure and directional continuity. | 32/51/9/72/58/47/41/24 |
| OIL-085 | Hair Glint | dry | Distinct thin multiple striations fixed axial orientation and fine spacing. | 41/55/7/78/71/25/26/14 |
| OIL-086 | Tiny Restored Dot | dry | Precise round hard discrete dot, opacity sensitive rather than width sensitive to pressure. | 18/35/2/62/39/58/41/34 |
| OIL-087 | Fine Crosshatch | dry | Tight cluster of directional filaments with sparse stationary offset hatch. | 29/46/4/74/73/22/26/19 |
| OIL-088 | Chromatic Stitch | dry | Slanted small stock line follows counter-angle and periodic separated placement. | 32/48/4/75/66/31/34/21 |
| OIL-089 | Wet Micro Blend | wet, current stroke | Actual narrow wet blending on scarce charge with current color and soft pressure. | 13/28/76/59/29/83/88/63 |
| OIL-090 | Quill Tip | dry | Angular narrow hooked stroke imprint with strong width variation and finger taper. | 37/49/7/76/69/29/30/16 |

<a name="oil-studio--oil--gesture--modern-expressive-and-mixed-mark-grammars"></a>

#### Oil / Gesture — Modern expressive and mixed mark grammars.

| ID | Name | Current color-mix path | Intended native mark | Future tuple (inactive) |
|---|---|---|---|---|
| OIL-091 | Thrown Bristle | dry | Scattered multiple bristle stamps with wide count jitter, preserving actual fixed colors. | 57/74/12/69/75/22/29/15 |
| OIL-092 | Gestural Splay | dry | Broad hair footprint with variable angle and actual pressure width for sweeping ribbons. | 72/86/17/80/78/23/29/15 |
| OIL-093 | Broken Ribbon | dry | Concave-looking jagged stock hook trail aligned side-on, sparse path modulation. | 50/71/11/70/84/15/25/27 |
| OIL-094 | Sponge-Lift Look | dry | Real sponge-shaped dots; reverse pressure opacity means stronger press leaves less color, no lift/removal. | 19/43/9/52/74/30/39/45 |
| OIL-095 | Flicked Scatter | dry | Multi-stamp flick tips with random rotation and large separation, for dispersed marks. | 34/51/3/60/67/39/33/21 |
| OIL-096 | Vortex Drag | wet, current stroke | Counter-following cloud streaks carry current native wet color on high pull and graded load. | 54/69/85/67/47/68/82/26 |
| OIL-097 | Torn Plane | dry | Hard irregular shard contour rotates absolutely while random rotation gives varied patch edges. | 75/84/11/82/85/14/20/10 |
| OIL-098 | Graphite-Like Oil Sketch | dry | Dry elongated charcoal tooth with fine jitter, following pressure-dependent light marks. | 17/38/4/55/88/15/23/47 |
| OIL-099 | Imperfect Mosaic | dry | Geometric block with independent randomized rotations and clipped shape, irregular edge tiling. | 68/81/9/78/81/19/23/10 |
| OIL-100 | Open-Weave Gesture | dry | Multiple broad feather strokes with substantial fixed weave windows and direction-sensitive paths. | 62/79/13/76/88/13/19/17 |

<a name="oil-studio--verification"></a>

### Verification

Source qualification requires 100 stable IDs, 10 groups of 10, every native texture index and numeric range admitted and no hidden material fields, plus 100 distinct effective native command fingerprints: actual stock-mask bytes, applicable `StrokeStyle` values, and final seeded `StrokeBuilder` dabs from one identical curved pressure/tilt/roll path. That is a deterministic native command/asset proof, **not** a claim that all 100 rasterized paintings are perceptually unique or that they reproduce physical oils. Subsequent actual native test stages verify explicit library menu click, unique slots, prior brush and canvas revision unchanged, actual brush editor mutation, all recipe controls and texture/curve identity through the existing disk library parser, and edited owner preserved on reinstall. Product-native runtime status is established by the serialized build rather than this document.

No external brush file or copyrighted demonstration image is shipped with the pack. All recipes are authored in source and use Menrva's own current generated mask library. No additional dependency or global stock registry migration.

<a name="oil-studio--bounded-native-transport-scratch"></a>

### Bounded native transport scratch

The legacy wet material native stroke now owns one reusable temporary
transport workspace for its already-admitted settled dabs. The synchronous
cardinal flux array and finite pickup/deposit arrays are mutually exclusive
ordered phases; one safe, flat four-word-per-cell allocation serves both.
The complete ORIGINAL mobile donor snapshot is still captured before any
accepted edge modifies the field. The exact pulse-local cyclic pickup
table clears all logical entries between dabs; only allocation capacity is
retained. This does not extend numerical rounding phases between dabs.

No ROI is enlarged or replaced by a guess: actual contact, paper gating,
one-cell material halo, capture, capacity constraints, setting, raw-plane
encoding and native renderer are unchanged. No allocation is eagerly
filled for an invisible, unreached or invalid dab. The one-shot transport
API still uses fresh scratch; the reusable version validates the same
length/rates/motion before modifying either material or scratch. No
workspace authority survives the stroke. The chronological material engine
retains its existing independent cohort stock, age checks and transaction.

The supported local working area is at most 256 × 256 cells. The shared
four u32 words and one five-u32 Stock snapshot request at most 36 bytes per
admitted high-water cell (not including vector allocator rounding, actual
ROI/contact/patch storage, renderer or bounded pickup map). Capacity grows
only when needed, with requested geometric growth capped by the existing
MAX_CELLS. This replaces six fresh vector constructions per pulse with
both transport and exchange active, not the required reset/snapshot
operations. Actual capacity, native allocations and latency depend on the
workload; no frame-time or quality-speed tradeoff is claimed. The map can
retain a stroke-high-water allocation until the end of that stroke.

Gates `transport_scratch_` compare exact preimage fresh-allocation
implementation with the production kernel under different shapes, masks,
rates and reused poisoned buffers; check capacity/pointer stability,
per-pulse independent quotas and no mutation on refusal. The same actual
native capture, contact, paper, variable dabs and renderer then compare
all seven raw planes, visible bytes, brush stock, report and renderer work
counts. A fresh chronological control also verifies matching raw/display
stock and unchanged exact cohort identity/clock/custody. Existing
`aged_native_flow_retains_stricter_workability_and_original_fixed_cohort_stock`
and `native_adapters_skip_fully_inhibited_contact_but_keep_partial_footprint_leveling`
remain relevant native gates. Source and native runtime qualification stay
separate.

<a name="live-oil-relief"></a>

## Experimental live oil relief

Deposit and shade virtual relief using native pen input, contact bundles and the supported canvas limits.

Live Oil Relief is a first-party painting mode, separate from the ordinary editable oil brush catalogue. It deposits material and unlit paint through the actual pressure-sensitive native stroke path, then derives a directional relief preview. The material and unlit paint remain separate from the displayed shaded result.

<a name="live-oil-relief--use"></a>

### Use

1. Open a built-in sRGB canvas with at most 4,194,304 pixels (the equivalent of 2048 × 2048).
2. Select an unlocked, visible ordinary paint layer without alpha lock, and choose the Paint tool.
3. Open the **Brushes +** menu. Choose **Live Oil / Low**, **Live Oil / Body**, **Live Oil / Ridge**, or one of the three deformable bristle layouts (Round, Flat, Fan).
4. Paint with the normal pen/finger input and size and opacity sliders. The current oil-mode badge shows which preset is active. The ordinary selected brush is not replaced.
5. Choose **Exit Live Oil** from the same menu to return to the ordinary brush. Exiting the mode does not itself flatten the layer's material.

The original three presets use different dimensionless deposition and color pickup shares, and the same original soft bristle mask. Low deposits less relief; Body deposits a fuller volume; Ridge deposits the largest amount. These are artistic controls of the simulated medium, not measurements of real oil thickness.

<a name="live-oil-relief--deformable-bristle-layouts"></a>

### Deformable bristle layouts

Round, Flat, and Fan retain a stroke-local reduced-order elastic contact model of twelve authored bristle bundles. Pressure spreads and engages contacts, pen lean offsets them, direction and causal motion bend the tuft with an overdamped spring and a bounded relaxation time. The engine supplies actual settled stroke geometry and time; no elapsed time is invented for repeated sample timestamps. A fresh stroke resets the contact model. Predicted geometry is processed on a cloned builder rather than advancing committed paint.

Each layout has a cached bank of 36 original 64 × 64 relative contact masks covering four pressure tiers and nine directional deformation classes. A settled stamp selects the mask once; its actual orientation and native pressure flow drive the same contact through both unlit paint and relief. This is a quantized rendering of a continuous reduced-order contact model, not a mesh-based 3D individual-hair or calibrated force simulation. Original Low/Body/Ridge brushes keep their old geometry and selected brush library behavior.

Research context: [DAB](https://gamma-web.iacs.umd.edu/DAB/), [A Versatile Interactive 3D Brush Model](https://gamma-web.iacs.umd.edu/BRUSH/), [An Efficient Brush Model for Physically-Based 3D Painting](https://cse.hkust.edu.hk/VCB/), [Industrial-Strength Painting with a Virtual Bristle Brush](https://research.adobe.com/publication/industrial-strength-painting-with-a-virtual-bristle-brush/) and [WetBrush](https://wanghmin.github.io/publication/chen-2015-wgb/). The implementation and authored coefficients are independent and are not reproductions of those systems.

<a name="live-oil-relief--ownership-and-limitations"></a>

### Ownership and limitations

- One material-bearing relief paint layer per canvas is admitted. Unsupported tools, custom profiles, alpha-locked, hidden or locked layers, transformations, adjustments and symmetry are explicitly refused rather than silently replacing the stroke with normal flat paint.
- The virtual deposited amount is bounded and recorded separately from unlit premultiplied color. Local directional lighting is based on actual neighboring amount samples, not a decorative filter on otherwise unchanged pixels.
- Predictions do not deposit material. Undo/redo and saved project history retain the material planes and reproduce stored relief after reopening. The session's tool selection itself is not a document property.
- An ordinary edit that flattens the material leaves the displayed paint; undo restores the retained material state where history is available. Incompatible profile changes are refused while live material is present or retained in history.
- This is an early digital relief medium, not a calibrated pigment or solvent model. The three new contact layouts model reduced-order bristle deformation; they do not simulate every individual hair, real material contact or three-dimensional fluid flow.

<a name="wet-material"></a>

## Wet Material

Wet Material stores finite pigment and binder quantities separately from the displayed raster. Live Oil Relief remains a different native RGB material owner. Neither mode reconstructs pigment identities or fresh wet paint from ordinary RGB.

<a name="wet-material--use"></a>

### Use

1. Use a built-in sRGB canvas no larger than 1024 × 1024 pixels and an actually
   blank, ordinary, visible, unlocked paint layer. Only one oil material owner
   is admitted at a time. The initial edition refuses selections, symmetry,
   drawing assistance, transformations and other unsupported owners.
2. Open **Scientific Atelier → Wet Material**. Select an explicitly authored
   virtual pigment (warm earth, deep blue, lake red, pale light), a round, flat
   or fan deformable contact, and its finite per-stroke brush charge. Controls
   include binder share, mobility, viscosity, directional drag, leveling,
   pickup and deposit. **Yield threshold (virtual)** is an optional local
   face-flow resistance: zero disables the optional threshold; nonzero values resist
   weak admitted drag or shallow local leveling until their combined virtual
   driving proxy exceeds the threshold. This changes neighboring mobile-stock
   offers only, not pressure, pickup, deposit, fixed stock or chemistry.
   At maximum, neighboring transport stops; explicit brush exchange still
   works. It's a dimensionless virtual gate, not calibrated yield stress,
   measured pressure or a Bingham fluid model. Real separation of yielding
   and brushability is motivated by [Ranquet et al. (2023)](https://doi.org/10.1038/s41467-023-36859-5)
   and [Weidner (2020)](https://doi.org/10.1007/s11998-019-00260-z); their
   material-specific measurements/model coefficients are not fitted or used.
   The charge and quantities are virtual integer units,
   not paint milliliters, measured viscosity, or named physical formulations.
3. Choose **Activate / apply draft** and close the studio after admission.
   Both the three-band and full-spectral modes refuse a new owner unless the
   selected ordinary layer's underlying RGBA bytes are all zero and it has no
   retained off-canvas paint. Layer opacity and the visible composite cannot
   make occupied paint eligible. Finish an open pen, layer settings drag, or
   plugin edit first. Refusal keeps the previous mode and artwork unchanged;
   it does not clear or convert an ordinary layer. A compatible existing
   material owner can continue. The Wet badge on Paint indicates the active mode. Paint with the native pen/finger input and
   the size and opacity sliders. Current contact is capped at a 48-pixel
   nominal diameter; bounded complete strokes commit on lift. A stroke
   admitted with Paint keeps that tool if the next tool is chosen or
   temporarily borrowed before lift. A new Erase or Smudge stroke in this
   mode is still refused; change back to Paint or explicitly exit Wet
   Material before ordinary erasing or smudging. All current document and
   material-owner admission checks still apply to the completing stroke.
   The source captures every admitted native dab at actual canvas resolution,
   using the compact stroke footprint with the necessary neighbor halo.
4. Optional **Pressure-sensitive paper reach** requires both continuous bristle contact and the active native Paper tooth. It uses the actual settled bristle's normalized contact load, not stamp alpha/opacity, to extend virtual contact below the original paper peak. Non-pressure pointers keep the bristle model's existing full-load convention. Only the tooth branch changes; the prior soft grain, zero-tooth and zero-strength controls retain their old behavior. A flat support has no pressure-dependent tooth relief. It is not measured force or micrometer depth, absorption, paint-film indentation, or any additional paint budget. The setting is off by default and is session-only; palette-only and chronological native paint use the same contact gate. A changed/missing paper or noncontinuous geometry refuses the operation rather than guessing a load.
5. Overlap distinct wet strokes to pick up, move and redeposit actual stock.
   A zero-charge brush only moves or picks up existing mobile stock.
   A native dab needs at least one nonzero effective, quantized contact cell
   after shape, opacity and paper/tooth gating. A wholly inhibited dab never
   triggers spontaneous local leveling or adds a history step. Partial contact
   retains the local writable footprint and neighbor transport.
   Directional drag and leveling now share a single per-dab responsive
   mobile-stock ceiling: the original admitted mobile quantity is reduced
   once by mobility and the inverse viscosity control, with integer
   truncation at each step. Chronological material further admits only
   the cohort's modeled workable mobile fraction. Stacking drag and
   leveling cannot overspend that shared ceiling. This corrects the
   former ordinary-material excess flow (the full-mobility/zero-viscosity
   limit is unchanged); it does not re-simulate already stored material,
   chemistry, saved stroke pixels or their undo history.
   Exiting Wet Material alone does not flatten the material. If a plugin
   is still holding the pen's input, finish waiting for that material stroke
   or explicitly cancel the open stroke before exiting or switching modes.
   A stroke that already lifted while waiting is not committed yet and is
   preserved for normal replay. If an actual structural edit removes its
   material owner, the stale waiting gesture is refused instead of becoming
   ordinary RGB paint or painting a different layer. Once the input has
   finished, Exit retains its normal behavior. A version 2 plugin's first
   document edit, or a layer read outside its own active edit step, waits
   for actual Wet Material pen input to settle. If the allowed wait expires
   or the plugin stops while that input is still open, the request is
   refused rather than cancelling or committing the artist's unlifted pen.
6. To test setting, prepare an explicit model sample target in **Oil Curing**,
   return to **Wet Material**, and choose **Apply model setting target to
   current material layer**. That single edit transfers the newly due mobile
   quantity into the fixed pool, independently per channel. It does not
   rewet fixed material and repeating the same absolute target is a no-op.

The setting action uses the selected sample's model network fraction, not a
chemical history reconstructed from the painting. A separate explicitly selected [chronological material owner](#spectral-chronological-material)
retains actual modeled age cohorts; it does not reconstruct this older material's history. No wall-clock
timer mutates a project merely by sitting open or reopening.

<a name="wet-material--material-and-display"></a>

### Material and display

Every cell contains four caller-known virtual pigment stocks and a binder
stock, with separate mobile and fixed quantities for all five. Each accepted
transport pulse conserves the exact integer quantities across the local
material and brush. A stroke introduces one explicitly finite charge and
returns its remaining load on lift. Pickup cannot deposit the same newly
picked-up material in the corresponding pulse, and fixed stock is not mobile.
Each dab apportions its **actually accepted** deposit once from its pre-dab
stock, then splits this fixed integer sample cumulatively across recipients.
This avoids binder-only depletion when a broad contact has many one-unit
deposits. Cell headroom, total permitted volume, and per-dab pickup ordering
are unchanged; clipped offers remain on the brush. Individual one-unit cells
cannot represent a fractional mixture, so this is a deterministic bounded
digital allocation, not a claim about physical pigment homogeneity.
Pickup keeps a separate pulse-local rounding period for each exact identical
mobile-stock distribution. The first take retains its canonical integer
sample; later identical donors do not repeatedly award the rounding remainder
to the same channel. Each donor still spends only its own eligible stock.
Closed borders, original receiver headroom and bounded work prevent silent
mass loss, saturation loss and same-pulse long-distance hops. Oversized or
stale strokes fail without partial publication.

The native visible layer derives its three illustrative optical bands from
the same four authored K/S profiles used by Pigment Lab. Thickness, bounded
directional relief and actual mobile fraction affect the display. The
three-band proxy is not full 81-band CIE spectral projection, measured
pigment, calibrated physical optics or solved three-dimensional fluid flow.
It is separate from the exact 81-band reference calculation in Pigment Lab and
the separately admitted [full-spectrum native material](#spectral-chronological-material),
which deliberately admits actual colorimetric source tables before making an
sRGB preview. Raw stock is never modified to fit the display.

<a name="wet-material--compliant-ribbon-contact-optional"></a>

### Compliant ribbon contact (optional)

Enable **Continuous bristle contact**, then adjust **Compliant ribbon strain**
in the Wet Material draft. Zero uses the original analytic footprint exactly;
the cached contact bank and all ordinary RGB brushes are unchanged. A fresh
stationary touch also has no directional strain. Native causal motion and
normalized contact pressure drive an unoriented canvas-axis shape strain:
continuous motion stretches the existing small contact ellipses along their
shared direction and narrows them across it; turns and a pause relax their
shape over an explicit virtual 58 ms time scale. Existing signed bundle trails
still own material contact displacement. A reversal changes actual drag, but
does not invent a new stretch axis. Every ellipse retains its area before the
existing footprint envelope is enforced, and no new contact lobe, stamp,
pigment, binder, opacity, curing rate or age is introduced by this control.

This is an artist-controlled reduced-order shape response, motivated by
direction-dependent compliant brush contact, not a solved set of 3D elastic
rods, calibrated friction, measured force or observed bristle recovery times.
The session recipe is not added to the file format. The same native settled
journal controls normal, bound spectral and chronological material paths.
It adds a fixed-size shape state and at most 24 small ellipse transforms per
dab, without adding a per-pixel deformation solve, private plane or larger
region/stock budget. Nonzero shape strain requires continuous contact.
Old material custody, undo, retained pixels and source palette checks remain
authoritative.

<a name="wet-material--paired-bristle-cohesion-optional"></a>

### Paired bristle cohesion (optional)

The **Paired bristle cohesion (virtual)** control is available only for
continuous contact. Each existing coarse group has two subordinate elliptical
contact lobes. With cohesion selected, the two engaged centers approach their
common midpoint before the same native radius envelope. At strength zero this
operation is bypassed; at the maximum, 3/8 of the original pair separation
remains. This bounded artistic interpolation is independent of ribbon ellipse
strain and causal ferrule trail. It also acts on stationary contact. Neither a
lifted nor a nonengaged pair gains contact. Before envelope limiting, the
individual radii, angles, engagement and pair centroid remain unchanged.
Overlap still uses the existing maximum geometric occupancy, not additive
opacity. Actual footprint changes may change spatial pickup, deposition and
flow; the existing finite pigment and binder inventory remains authoritative.
No extra stock, private planes, stroke journal entries, material time or
larger footprint budget is introduced. Cached contact and ordinary RGB brushes are
unchanged, and the chosen strength is frozen for that stroke.

Primary physical inspiration is elastocapillary fibre aggregation:
[Bico et al. (2004)](https://doi.org/10.1038/432690a) observed elastic
structures adhering in pairs and then larger bundles; [Duprat et al.
(2012)](https://doi.org/10.1038/nature10779) showed that actual flexible-fibre
shapes depend on liquid amount, flexibility and geometry, with different
morphologies; [Moon and Ha (2024)](https://doi.org/10.1063/5.0233298) studied
capillary aggregation and viscous drainage in a withdrawn water-wetted,
paintbrush-like fibre bundle. Their experimental conditions do not supply
a coefficient for an oil stroke dragged along paper. The virtual interpolation
does not calculate capillary bridges, drainage, individual bristles, surface
tension, measured fibre elasticity, or infer wetness from stored stock. More
physical paint does not necessarily imply more clustering. The original
session defaults and document format remain unchanged.

<a name="wet-material--bristle-guided-directional-drag-optional"></a>

### Bristle-guided directional drag (optional)

With continuous bristles enabled, **Bristle-guided drag (virtual)** gradually
biases the existing directional movement of mobile stock toward the actual
final contact ellipses. This is independent of the separate direction-dependent
ribbon strain: the latter deforms geometry, while guidance reads that already
deformed, bounded canvas-space geometry for the existing transport request.
Each engaged ellipse contributes its normalized squared radii anisotropy,
weighted by its own final area and engagement. Circular or exactly cancelling
orientations supply no directional preference. The aggregate traceless
descriptor has norm at most one. Multiplying the actual signed settled
tangent by a symmetric virtual matrix with eigenvalues between 0.5 and 1.5
then renormalizing preserves one original cardinal budget, not the matrix's
potential magnitude gain. The integer cardinal weights sum to 1024 for
nonzero motion. With nonzero prepared anisotropy, the smaller transformed
magnitude is quantized to the nearest integer, with exact half ties to even;
the other axis receives the complementary weight. Swapping or quarter-turning
the same represented transformed magnitudes therefore swaps or rotates their
integer weights without horizontal preference. This does not imply complete
rotational invariance of the cell lattice, raster footprint, or stock
apportionment. The disabled and isotropic legacy tangent quantization is
unchanged. Both kernels still divide the original responsive local drag
offer between admissible faces. Blocked/full directed offers are not
renormalized onto other faces: their unused credit stays with the donor.
Other explicitly active mechanisms may still use their independent accepted
face requests within the original shared cap.
The shared original stock, receiver capacity, crowding, viscosity, yield
and chemistry-owned age workability limits remain authoritative. Guidance
adds no fresh material, time, pressure, opacity or extra flow mechanism.
Stationary contact or drag zero cannot generate motion from guidance.
Leveling, squeeze, and any explicitly chosen volatile-gradient drive remain
the independent existing mechanisms. A zero setting uses the exact original
tangent path without calculating a tensor. Only continuous bristles have
this authority; cached tips and ordinary RGB painting are unchanged.

The conceptual precedent is anisotropic hydrodynamic mobility, particularly
[Bazant and Vinogradova (2008)](https://doi.org/10.1017/S002211200800356X),
who derive oriented interfacial mobility tensors for textured boundaries.
Their physical slip condition concerns surface stress and fluid velocity,
not these virtual lobe shapes. [Kusumaatmaja et al.
(2008)](https://doi.org/10.1021/la800649a) observed history-dependent
directional drop morphology on corrugated surfaces, including elongation
both parallel and transverse to grooves. Consequently we do not claim
an ellipse uniquely predicts actual oil mobility, slip length, brush fluid
traction or wetting. The matrix bound and strength here are authored virtual
art controls, not measured constitutive parameters or a solved fluid PDE.

<a name="wet-material--durable-state"></a>

### Durable state

The retained Wet Material store uses a new kind-3 carrier, distinct from
kind-2 relief. Seven opaque RGBA8 data planes encode exactly twenty little
endian bytes of ten u16 values per pixel, followed by a reserved zero byte,
without interpolation, premultiplication or color conversion. The actual
ordinary visible picture and all seven data planes are admitted and committed
as one checked transaction. Existing-owner transactions currently stage
private whole-layer textures before installation; bounded region calculation,
rather than global per-dab simulation, limits CPU work. This is a
correctness-first edition, not a measured real-time speed guarantee.

A PCSTORE/2 file binds dimensions, current layer hash and SHA256 of every
exact raw plane to fully decoded PNG data. Unknown/truncated/invalid material
does not become fabricated fresh paint. Undo and redo retain the raw
plane snapshots without differential tile omission, and the history index
introduces version 4 only for material history so old versions can fall back
to the visible document. Ordinary completed edits may explicitly flatten
material; incompatible untracked uploads and private raw-plane edits refuse.
Raw planes must never be interpolated through ordinary transformations.

<a name="wet-material--scientific-context"></a>

### Scientific context

The independent finite-volume and contact model takes methodological
inspiration from [DAB](https://gamma-web.iacs.umd.edu/DAB/),
[IMPaSTo](https://gamma-web.iacs.umd.edu/IMPASTO/),
[WetBrush](https://wanghmin.github.io/publication/chen-2015-wgb/) and
the oil-chemistry literature cited in [Oil material studies](#oil-material-studies).
No source code, measured bristle coefficients or physical paint samples from
those systems are embedded.

<a name="spectral-chronological-material"></a>

## Full-spectrum Wet Material and chronological oil

Ordinary RGB paint and Live Oil Relief retain separate owners. Wet Material (increment 02) stores a finite four-pigment/binder field, three illustrative optical bands and an optional sample setting target. Full spectral material adds an immutable four-spectrum palette at owner admission. Chronological material also records explicit ages. The engine never reconstructs a pigment, spectrum or age from RGB pixels or older material stores.

<a name="spectral-chronological-material--prepare-and-paint"></a>

### Prepare and paint

1. Start with a genuinely blank ordinary paint layer in a built-in sRGB
   canvas no larger than 1024 × 1024. Existing incompatible stores, selections,
   symmetry, assisted drawing and transforms are refused. New activation checks
   the selected layer's actual uncomposited RGBA and retained off-canvas paint,
   not its opacity or thumbnail. Refusal neither clears ordinary pixels nor
   replaces the preceding session mode; finish open pen and layer edits first.
2. In **Scientific Atelier → Pigment Lab**, keep the four authored virtual
   curves or separately import compatible K/S coefficient CSVs. Supply the
   original CIE D65 and CIE 1931 2° CSVs. The original data files are checked
   against the same exact source hashes as the reference study. All four slots
   must have the same accepted protocol; specify the assumed depth-to-length
   scale, then explicitly choose **Prepare immutable palette**. The depth
   field accepts an entire bounded 32-byte numeric edit or refuses it: a
   pasted/IME-composed exponent cannot be truncated to a valid prefix.
   An incomplete composition or refused edit blocks palette preparation/use
   until corrected; prior prepared immutable recipes are never overwritten
   by such an edit.
3. In **Wet Material**, select **Full spectral material**. Optionally select
   **Track chronological curing** before activation. A bound layer keeps the
   existing recipe and mode; reopening it does not require loading the
   original files again. The selected four slots have the source names rather
   than being inferred from the ordinary brush's RGB. Activation and draft
   preparation alone do not paint or mint a material owner.
4. Select the finite brush load, binder share, pigment slot and contact. The
   optional continuous analytic contact uses 24 independently compliant
   virtual fibre bundles with pressure, tilt and causal drag. It is distinct
   from the cached contact bank. The native pressure/opacity is applied once.
5. Paint using the native pen path. A bounded complete stroke commits at lift.
   Actual mobile and fixed stock remains separate from display RGB. Existing
   palette-only material retains the finite wet transport rules. An age-tracked
   stroke can pick up different aged mobile lots and redeposit them on later
   contact, carrying their original age. Earlier fixed paint cannot be moved. Actual signed cardinal drag and
   leveling can transfer mobile stock while retaining each cohort's original
   age and fixed material. A completely inhibited native dab (including one
   whose effective contact quantizes entirely to zero) is not a redistribution
   or time pulse. Partial actual contact still admits local leveling. Older paint left on the brush at lift is recorded as export, never quietly
   treated as new supply. Deposit quantities are first accepted against
   original cell headroom, then apportioned once over the pre-dab age-lot
   workability offers. Each selected lot's exact pigment/binder sample is
   split cumulatively across accepted recipients, rather than repeatedly
   resampling the remainder at each cell. This preserves lot origin and
   aggregate composition even when many recipient cells get one unit.
Pickup also carries a pulse-local integer rounding period over identical
positive age-lot workability distributions, separately from each exact
age-lot/mobile-channel distribution. This avoids consistently preferring
the last eligible cohort or binder during sparse pickup. Different actual
eligibility/stock vectors remain independent. The shared numerical phase lives only in the
current pulse; no age or paint passes between donors and no phase is persisted.
A surviving chronological cohort must retain at least one aggregate binder
unit; that is a digital custody invariant, not a physical minimum
binder concentration. Individual fragments may be binder-free. The
exchange keeps an exact per-cohort projected balance, including only
already funded deposits from the pre-dab brush. A sparse pickup that
would remove the final binder from otherwise surviving stock instead
takes one mobile pigment unit left in that exact local donor, preserving
the total pickup. If that donor cannot make the exchange, the whole stroke
refuses rather than taking pigment from an unrelated cell or its fixed
film. A deposited sample requiring binder may select it only from that
same pre-funded lot's remainder before the cumulative split. Complete
cohort withdrawal remains valid; existing binder elsewhere in the
cohort or a genuinely pre-funded same-cohort deposit is respected.
No newly picked material is redeposited in the same dab.

Cohort retirement is decided from the complete retained film at a committed
lift, not from one empty pixel or a temporary lot on the brush. Identical
fresh chemistry at the same explicit birth tick can share a still-active
cohort, including a single exchange that replaces its original paint with
fresh stock and returns the old stock. The returned material still appears
in the exact export ledger. Even byte-identical paint in that exchange may
create a real material edit without advancing time. A globally empty cohort
at a committed lift is retired, and fresh paint with identical chemistry in
a later stroke creates a new cohort rather than resurrecting that ID.
A locally empty cell does not retire surviving material elsewhere. The
bound owner and retired export history persist through empty raw planes,
save/reopen and undo/redo. Subsequent explicit model time never advances
retired chemistry. These are numerical age and custody rules, not a
claim that a digital contact represents complete physical paint withdrawal.

Chronological model time retains the same chemistry substeps, global per-lot
per-channel network targets, and prior fixed stock. Newly due fixed units
are placed spatially by exact proportional midpoint deadlines rather than
restarting row-end residual allocation every tick. This minimizes weighted
integer fixed-fraction disparity under each fragment's current fixed lower
bound, without moving any material. Uniform eight-cell samples no longer
accumulate the first eight newly fixed units in just the final cell. The
complete action has the same spatial outcome as partitioned model time
with identical inputs and no intervening paint edits, including save/reopen.
Older already-fixed distributions are not retroactively corrected. This is
a numerical allocation policy, not a calibrated local curing law.

A bound palette is immutable for the life of the layer. Preparing another
palette in Pigment Lab does not change the material. Ordinary RGB preview
selection remains a separate action. Exact source CSV and reference table
bytes are retained inside the native material project and history, not merely
local file paths. If you share the project, those source bytes travel with it.
The CIE files originate from [D65](https://doi.org/10.25039/CIE.DS.hjfjmt59)
and [1931](https://doi.org/10.25039/CIE.DS.xvudnb9b), each CC BY-SA 4.0;
no standards data is bundled with the app.

<a name="spectral-chronological-material--chronological-curing"></a>

### Chronological curing

Each admitted new lot is born at the current explicit layer clock. Choose a
virtual oil/medium, depth, initial oxygen and conditioning before introducing
the brush load. A cohort retains its own eight-cell depth-resolved model of
oxygen exposure, irreversible oxidative network formation and separate
volatile loss. Choose explicit hypothetical temperature, humidity, boundary
oxygen and exposure, then **Advance retained material time**. Ticks are fixed
model subdivisions; the display uses model hours (eight ticks per hour).
There is no wall-clock progression.

The original exposed-surface factor links oxygen exchange, one-way volatile
loss and reversible humidity conditioning. Optionally enable **Independent
boundary exchange** to set separate 0–1 factors for those three external
processes. This is the same explicit climate draft as Oil Curing Studio;
opening it never changes the retained age book. A zero oxygen factor does
not stop dissolved oxygen or already formed intermediates from reacting.
Closing the vapor exchange does not add volatile material; closing
conditioning exchange does not stop chemistry. Changing a boundary draft
does not rewrite previous age, birth time, pigment or paint ownership.
The original linked behavior and chemistry snapshots are unchanged; these
remain hypothetical factors rather than real barrier or airflow measurements.

The cohort clock and film parameters survive subsequent paint contacts. Actual
mobile-to-fixed material transfer follows the modeled network fraction, with
exact channel conservation; volatile loss can advance chemistry and affect
workability without falsely converting material to fixed stock. A metadata-only
clock step is a real undoable edit. The absolute sample setting target is
unavailable in chronological mode.

The bounded sparse ledger permits at most 64 cohorts, four different cohorts
in any one cell, 65,536 nonempty cell/cohort fragments, and at most 4096 time
ticks per action, with a tighter actual work cap. Age-paint strokes have a
512-dab / 1,048,576 contact-cell budget. The age-aware directional and leveling route uses synchronous bounded
cardinal transfers from each actual dab, preserving pre-flux donor stock and
receiver headroom. Its modeled workable mobile fraction supplies the same
mobility/viscosity-reduced aggregate response ceiling as palette-only or
ordinary wet material. This ceiling is shared by drag and leveling rather
than spent separately. Fresh Neat stock with full workability has the same
response under identical contact/controls; other formulations and aging
may reduce their admitted mobile quantity. It never relays just-arrived paint
twice in the same dab or moves fixed material. Palette-only wet material
retains its own route. Exceeding a budget or failing a validation refuses the
whole operation rather than thinning, replacing or discarding material.

<a name="spectral-chronological-material--optical-scientific-and-performance-limits"></a>

### Optical, scientific and performance limits

Full-spectrum projection calculates all 81 bands from 380 through 780 nm
with separate K and S. It mixes coefficients by the actual retained stocks,
not display RGB; an exact composition cache avoids repeated solves without
quantizing the quantities. There is a hard 8,192 unique composition budget in
each native bounded region. The model emits display sRGB and one alpha value,
so wavelength-selective transmission through arbitrary underlying RGB art
cannot be exactly represented. Relief and sheen are illustrative display
overlays, not measured material optics. Imported coefficient provenance is
declared by the user; neither source hashes nor the solver measure real paint.

This is a reduced virtual chemistry model, not a calibrated laboratory oil
formulation, timing recommendation, physical geometry or continuum fluid
solver. It does not simulate all hydrolysis, long-term oxidation, cracking,
wrinkling, shrinkage, genuinely coupled oxygen competition between mixed
formulations, or independent real fibre geometry. The 24 contacts are virtual
bundle elements, not a deformable 3D brush mesh. See the scientific references
in [Oil material studies](#oil-material-studies).

Both raw and visible fields, the immutable spectral source and the age book
(if present) use one atomic transaction and a distinct kind-4 native store.
PCSTORE/3 and conditional history version 5 bind exact bodies, owner, revision
and raw plane bytes. A corrupt history can fall back to a separate valid current
store; it cannot invent paint age or swap recipes. Ordinary edits that flatten
material do not invent new spectral/chemical metadata. Crop currently flattens
the new visible side while retaining the undoable prior exact material.

A streaming canonical raw-plane verification replaces redundant copying,
decoding and re-encoding. In an alternating release-mode numerical benchmark
of exact same input, verification of a 1024² sparse scattered 65,536-fragment
layer took 6.26 ms median versus 34.07 ms previously (full metadata decoding
and verification 9.49 ms versus 38.28 ms; 18 samples each). It still compares
every actual plane byte, with the same strict malformed-pixel error precedence.
These are isolated cloud CPU measurements, not paint FPS or physical GPU
qualification. Native texture commits retain private whole-layer staging for
rollback. A bounded compact read witness skips duplicate precommit readback
only when the original kind-3 owner/rectangle/version is exact.

<a name="wet-strata-study"></a>

## Spectral Strata Study

On the desktop, open **Scientific Atelier → Wet Material → Spectral Strata Study**. After a full-spectral (kind4) stroke, explicitly capture a settled cell from the selected material owner. A real spectral cell containing zero stock is a valid transparent sample. A fresh raster, preparation alone, legacy kind3 store, missing or foreign binding, busy source, bad coordinate or incompatible model owner refuses. The existing single-oil-store policy is unchanged.

Capture reads the seven actual RGBA8 *data* planes for one pixel with the native read receipt and exact immutable palette binding, store ID and layer/plane revisions. All twenty stock bytes, opacity sentinels and reserved byte are admitted with the existing canonical codec. Chronological stores additionally decode their original bounded age book and compare its exact projected selected cell. This is a local cell witness, not a full-image validation claim; full native mutation and persistence checks remain independent. The sample retains original mobile and fixed amounts, palette and snapshot identity. Opening, capturing, calculating, recapturing or dismissing this study does not switch modes, finish a pending pen stroke, flush an edit, select a brush color, create a palette, advance model time, change a document or public material layer, or make an undo step. Changing selection/revision/planes or busy state makes an existing snapshot visibly detached/stale; an existing frozen study remains inspectable, not automatically refreshed.

The hypothetical stratum uses the same immutable palette and explicitly chosen five conserved model quantities, capped at 65,535 total, on a neutral flat reflectance backing [0,1]. It is never an inferred underlying surface, real material or second retained store. Actual mobile and fixed quantities are summed for optical projection exactly as in the existing Wet Material spectral renderer. The existing measured-declared / model protocol and assumed depth-unit scale are retained, not silently calibrated. Both captured and declared films use the actual existing 81-band isolated slab calculation, from identical K/S mixing and black-backed intrinsic two-flux routine; the existing RGBA conversion and rendering stay unchanged.

A reciprocal passive diffuse slab has reflectances r_f and r_b and shared transmittance t, satisfying r_f+t<=1, r_b+t<=1. For the current homogeneous slab, r_f=r_b. For each of 81 wavelengths, lower-stack return B_n=rho, D_i=(1-r_bi)+r_bi(1-B_i+1), B_i=r_fi+t_i*(t_i/D_i)*B_i+1. From unit downward incidence, d_i+1=d_i*(t_i/D_i), u_i+1=B_i+1*d_i+1; the slab's raw loss is a_fi d_i+a_bi u_i+1, and ground loss=(1-rho)d_n. Here a_f=1-r_f-t and a_b=1-r_b-t mathematically; for actual homogeneous K/S bands the trace retains their directly evaluated stable absorption in both directions instead of reconstructing it by subtracting rounded R/T. Ideal closed cavity limit with D=0 and t=0 passes no input into the lower cavity. Each band independently requires finite passive fractions and absolute energy residual <=2e-12; invalid results are not published. Model comparisons shown: captured alone; declared film above it; declared below it. All use the exact palette's original authenticated CIE D65 and CIE 1931 2° files, existing relative response and D65/sRGB numerical display conversion, separately marked gamut clipping. Relative Y shares are a luminance-weighted diagnostic, not per-band incident radiant power; the exact per-band loss arrays and balance maximum are kept independently. No spectral inference from ordinary RGB; no claims for wet/dry optical differences, directional transport, Fresnel interfaces, gloss, relief, physically calibrated thickness, actual stratigraphic order or print/monitor color proof.

<a name="wet-strata-study--optional-transmissive-backing"></a>

### Optional transmissive backing

**Allow rear transmission (virtual backing)** is a separate detached
comparison mode. The default is the original opaque terminal and retains
its exact result. Declare neutral wavelength-independent diffuse backing
reflectance `rho` and transmission `tau`, both between zero and one with
`tau <= 1-rho`; invalid input is refused without clipping or renormalizing
the declared fractions. **Use maximum passive transmission** explicitly sets
`tau` to `1-rho` for a lossless backing without clipping another declaration.
There is no incident light from behind the terminal
and light escaping it does not return. The backing is not a real measured
transparent support, another actual layer, or inferred from RGB.

For a fixed `rho`, repeated return above the terminal is unchanged. From
the same stable trace, let `d_n` be the downward flux incident on its front.
The terminal absorption is `(1-rho-tau)*d_n`; rear exiting transmission is
`tau*d_n`. Their sum equals the original opaque boundary's nonreturned
flux. At `tau=0` the original slab losses, ground loss, reflection and
numerical front display are exact. A clear film over `rho=0,tau=1` transmits
all incident flux; a perfectly reflecting film admits no rear flux. The
original directly evaluated finite-slab loss remains authoritative rather
than reconstructing it by subtracting rounded reflection and transmission.
All five shares (front return, captured-film loss, declared-film loss,
backing absorption, rear exit) must close each of 81 wavelengths within
the same 2e-12 absolute balance bound. Three film-order results show
separate numerical front reflection and rear transmission reference
swatches, relative D65/1931 Y diagnostics (sum 100), and expandable
per-band fractions. Rear transmission is a stimulus under the same declared
*front* illumination, not a simulated rear lamp, display-alpha value,
measured luminance or calibrated filter.

All actual and hypothetical film quantities remain the same independent
finite inventories. A nonzero charge of optically empty model binder has
positive assumed thickness but can transmit identically to an empty slab:
optical values never debit, infer or redefine material quantities. Neither
the current raw planes, visible paint, palette, brush, chronology, nor
undo history is changed. This is not a live optical layer compositor and
does not replace the existing RGBA preview or the separately declared
finite spectral backing-layer study. A real directional/refractive
boundary, fluorescence, specular interfaces, measured support spectra,
rear illumination, or calibrated heterogeneous paint transport would
require their own admitted data and model.

The compositional precedent includes [Hébert, Hersch and Becker (2007)](https://doi.org/10.1364/JOSAA.24.002628)
and the reflected/transmitted sheet comparisons of [Hébert, Hersch and
Simonot (2008)](https://doi.org/10.1364/JOSAA.25.002066).
[Prahl, van Gemert and Welch (1993)](https://doi.org/10.1364/AO.32.000559)
illustrate measuring distinct reflection and transmission and treating
different interfaces in a more general adding-doubling transport model.
No fitted optical coefficients, angular scattering, or measured interface
parameters from these studies are transplanted into this virtual terminal.

Scope: 28 bytes of material payload (GPU read staging may be larger), one bounded immutable palette, optional existing bounded age book (up to 64 cohorts and 65,536 fragments/2 MiB metadata envelope), two intrinsic 81-band films and three 81-band stacks per explicit calculation. The age book parser operates after releasing the State lock; actual GPU read and source identity capture are locked; there is no GPU read or re-render on ordinary UI frames. A later regional study or real optical layer compositor requires separate read/runtime budgeting and material store ownership; this first tranche deliberately does not change the single-owner guard.

Scientific sources and boundaries:
- P. Kubelka, *New Contributions to the Optics of Intensely Light-Scattering Materials*, JOSA 38 (1948), DOI [10.1364/JOSA.38.000448](https://doi.org/10.1364/JOSA.38.000448): finite diffuse layers and internal return model. This implementation reuses the existing stable finite-slab routine rather than deriving a new chemistry.
- M. Hébert et al., layered reflectance and transmittance, [JOSA A 25, 2066 (2008)](https://opg.optica.org/viewmedia.cfm?seq=0&uri=josaa-25-8-2066): layered reciprocal/asymmetric transfer. No claim the reduced-order slab represents specular glazing interfaces or all heterogeneous paint.
- Original CIE D65 and CIE 1931 2° data already authenticated by the immutable palette. Relative response and numerical display conversion use the existing software reference, not monitor calibration.

Native gates:
- cargo test --locked -p menrva-core --lib wet_strata_ -- --nocapture (require TWO PORT and SPLIT SLAB markers).
- PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV point at the existing authorized original local files, then cargo test --locked -p menrva-core --lib actual_kind4_wet_strata_capture_native_untouched_and_stale -- --ignored --nocapture (require NATIVE CAPTURE marker; both palette-only and aged paint, actual raw+visible+immutable owner+history state, refusals, and post-undo frozen comparison).
- Same actual authorized CIE files and headless GPU, cargo test --locked -p menrva-desktop --bin menrva native_wet_strata_panel_actual_capture_and_compare_controls -- --ignored --nocapture (require UI marker; actual egui capture and compare buttons over native material, no editing changes).
- Re-run existing native spectral projector/unit tests, core age and original desktop Studio user journeys before claiming integration ready.

<a name="oil-material-studies"></a>

## Oil material studies and deformable contact

Two independent opt-in Scientific Atelier pages model material properties: Pigment Lab examines optical coefficients, and Oil Curing examines declared depth-column kinetics. The following reference describes their separate inputs, numerical assumptions and boundaries.

<a name="oil-material-studies--pigment-lab"></a>

### Pigment Lab

The finite homogeneous diffuse two-flux model uses separate wavelength-dependent
absorption K and scattering S on the common 380–780 nm grid in 5 nm increments.
Mixtures use explicit normalized constituent volume parts under one compatible
declared formulation and protocol; they are not averaged RGB or K/S ratios.
Choose the original authored virtual set or import actual separate coefficient
CSV files. Set film thickness and an ideal or explicitly admitted backing
spectrum. An imported backing is reviewed in two steps: selecting a local
CSV freezes its bounded original bytes and shows its raw SHA-256, then scope
confirmation binds that exact selection to the declared complete method and
origin. Import uses the frozen snapshot (not a later file reopen) and validates
the CSV. New selection or method/origin changes require fresh confirmation;
cancellation, discarded/failed selection and refused import never replace
the admitted support or prior calculation. A successful import requires
recalculating the main mixture; independent finite-backing history remains
frozen. The model reports reflection, film absorption, backing absorption and
the original coefficient curves. Each successfully evaluated positive-volume
constituent also freezes its original 1-based slot identity. The visible
calculation and copied receipt distinguish the admitted CSV's original byte
length and SHA-256 from its parsed coefficients; same names and numerically
equivalent CSVs need not be identical byte sources. Virtual constituents
instead retain their original V1 profile number, not a fabricated CSV hash.
Zero-volume slots do not get listed as constituents. The independent
[Mass versus volume basis study](pigment-and-optical-models.md#pigment-concentration-basis-study)
compares the direct mass-number proxy and an exact ratio of density-converted
volumes, using the same model, declared bulk densities and shared film/backing;
no measured model accuracy is inferred. The independent
[98% hiding-contrast study](pigment-and-optical-models.md#pigment-hiding-contrast-study) compares
model film thicknesses on contrasting opaque supports: exact uniform
pure-scattering control or actual verified-source spectral mixture on
ideal black and a brighter support. It does not infer physical hiding
power, visibility or a calibrated spreading rate. Failed source replacement
preserves the existing admitted slot and result. A successful replacement
of an occupied zero-volume slot keeps it inactive and retains the calculated
positive-volume mixture, while the separate four-slot material preparation
is invalidated. Replacing a positive-volume constituent requires recalculation;
only first admission into a genuinely empty zero-amount slot defaults to one. The worksheet's source hash is not instrument calibration,
measurement uncertainty or physical pigment authentication. Exact original
bytes remain with the admitted slot (the separate native material palette
continues its existing custody). The kernel also supports constrained fitting
from two contrasting known drawdowns; that inverse method is not exposed as
a shortcut for identifying unknown pigments from RGB. The independent
[Two-backing inverse conditioning study](pigment-and-optical-models.md#pigment-inverse-conditioning)
compares strict point fits and finite-resolution componentwise enclosures
without altering the admitted coefficient sources or preparing material. The
[Finite spectral backing comparison](pigment-and-optical-models.md#finite-spectral-backing) stacks two
independently selected K/S sources over the actual chosen opaque support,
compares ideal white and the analytical infinite lower-layer limit, and
keeps distinct per-layer power shares without preparing or applying paint.
Both the spectral and three-band illustrative film models use the same
stable direct absorbed fraction. For x=d√(K(K+2S)), u=tanh(x)/√(K(K+2S))
(with its continuous zero limit), e=exp(−x), D=1+(K+S)u,
A=(K u+(1−e)²/(1+e²))/D; small x uses the accurate expm1 difference.
This is algebraically 1−R−T but avoids numerical cancellation. Exactly
lossless scattering (K=0) and zero thickness give exactly zero absorption;
tiny positive physical model losses retain their scale. Reflection,
transmission, backed reflection, source admissions and inverse equations
retain the original arithmetic. Per-layer passive traces carry admitted
direct loss rather than rebuilding it from rounded R/T.

For an sRGB preview import original CIE standard illuminant D65 and 1931 2°
matching-function CSVs from their source pages. Exact original byte digests and
full grids must pass the existing CIE parser. The app does not bundle CIE files,
fabricate observer values, or download anything automatically. The calculation
reports sampled relative XYZ, the small sampled-white adaptation to D65,
linear sRGB before clipping, and gamut status. An out-of-gamut or unverified
display result does not become a native paint color. An explicit in-gamut
preview selection only changes the next sRGB brush color, including the
existing RGB Live Oil brush; the current artwork and material history do not
change. It does not assign a spectral material to the canvas. A separate explicit
immutable palette preparation and native Wet Material mode can do that; see
[Full-spectrum Wet Material and chronological oil](#spectral-chronological-material).

Numerical context: [Kubelka's two-flux theory](https://opg.optica.org/josa/abstract.cfm?uri=josa-38-5-448),
[effective absorption/scattering determination](https://pubmed.ncbi.nlm.nih.gov/19531287/),
[two-constant model](https://www.tandfonline.com/doi/abs/10.1179/sic.2007.52.4.299),
[oil-paint calibration limits](https://www.nature.com/articles/s40494-018-0181-6).
Data: [CIE D65](https://doi.org/10.25039/CIE.DS.hjfjmt59) and
[CIE 1931](https://doi.org/10.25039/CIE.DS.xvudnb9b), both separately licensed
CC BY-SA 4.0. Original files are not bundled. In the native spectral material mode, the
explicitly admitted source bytes are retained in the artwork and history.

<a name="oil-material-studies--oil-curing"></a>

### Oil Curing

Two independently created virtual film columns have eight depth cells,
explicit oxygen and volatile transport budgets, precursor, network and retained
non-network binder-site inventories. Actual oxygen availability limits
activation; network formation is irreversible in this model. Thickness,
illustrative oil/medium, boundary oxygen, temperature and reversible humidity
conditioning affect the modeled profiles. Volatile loss is separate from
chemical-network development. Time is advanced only by explicit fixed-step
model controls; nothing advances on render, sleep, reopening or wall-clock
elapsed time. The studio compares depth curves and numerical inventories, and
can prepare a model sample's absolute fixed-fraction target. **Copy setting
proposal** identifies that immutable sample's admitted film depth, starting
oxygen activity and starting conditioning proxy at round-trip numeric
precision. Editing a new-sample or climate draft, advancing the other film,
or refusing a reset does not rewrite the admitted starting setup or its
proposal. A successful reset or advance of the prepared film invalidates its
proposal; explicitly prepare again to copy the new state. The starting
values are not the evolving oxygen or conditioning, and a proposal is not a
complete recorded climate schedule. Volatile loss can change workability
without creating network or fixed material.

Canonical saved chemistry now also checks necessary oxygen-depth causality:
reaction only partitions local oxygen/consumed equivalents, a boundary
disturbance reaches at most one adjacent depth cell per tick, and cumulative
suffix inventories are bounded by the actual face diffusion and top exchange
parameters.
With initially zero dissolved oxygen, a stronger repeated-summation bound
limits arrival at each depth. A balanced but physically unreachable deep
oxygen snapshot is refused, not repaired or re-simulated. This does not
authenticate a historical climate schedule, calibrate real paint, change the
wire format, or change any valid model advance or stored pigment quantities.
The independently transported volatile tracer has analogous necessary
depletion-depth ceilings and a cumulative one-way top-emission limit.
A ledger cannot release an entire deep tracer reservoir in one tick just
because its sum balances. This is admission against the existing virtual
model's maximum rates, not a real solvent evaporation measurement or cure.

The next-advance conditions begin with the original linked exposed-surface
factor. **Independent boundary exchange** optionally separates oxygen
entry/exit, one-way volatile loss, and the reversible humidity-conditioning
proxy. Each factor lies in 0–1. Activating the independent controls copies
the existing linked factor; returning to linked mode uses the oxygen factor
for all three. No sample changes until explicit advance. Closing oxygen
exchange does not erase dissolved oxygen or stop reactions already underway.
Closing volatile loss does not replenish tracer or stop its internal
redistribution; the virtual exterior tracer reservoir remains zero. Closing
conditioning exchange freezes only the reversible conditioning variable.
These are distinct boundary assumptions, not a physical ventilation, vapor
pressure, real covering/varnish permeance, or environmental drying model.
Humidity still is not modeled as calibrated oxidation or hydrolysis.

These are original illustrative parameters, not measured oil kinetics,
chemical identification, a laboratory drying schedule, conservation advice or
a physical viscosity calibration. A uniform sample does not identify the
chemical history of a real painting. The previous RGB relief layer does not
gain chemical state from this study; no canvas material is changed by the
study or its transient target.

Research: [Thomson, Oxygen Starvation in Paint and Other Films](https://www.nationalgallery.org.uk/media/15858/thomson1978.pdf),
[DePolo et al., Comprehensive Characterization of Drying Oil Oxidation and Polymerization](https://doi.org/10.1021/acs.macromol.4c01164),
[Modugno et al., Relative humidity effects](https://doi.org/10.1038/s41598-019-41893-9),
[Ranquet et al., Egg yolk in Old Masters' oil paints](https://doi.org/10.1038/s41467-023-36859-5),
[Structure characterization of cured drying-oil films](https://doi.org/10.1002/app.31260).

Deformable Live Oil round, flat and fan contacts are documented separately in
[live oil relief](#live-oil-relief). They work through the real native paint
path; exact spectral pigments and aged chemistry are not inferred from their
existing RGB/relief storage. Wet-film material transport and chronological material are separately owned
native modes: see [Wet Material](#wet-material) and [Full-spectrum Wet Material
and chronological oil](#spectral-chronological-material).

[Documentation home](README.md)
