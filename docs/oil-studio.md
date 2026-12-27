# Oil Studio: 100 original, editable brush studies

**Current owner:** native Brush Studio and the existing Menrva stamp renderer. Open the Brush Library's plus menu and choose **Add 100 Oil Brushes**. Ten sets are appended to the current library, each with ten separately editable native brushes. Each has a short original name and its stable catalogue number; the installed copies receive normal independent library slot IDs. Nothing is added automatically. Reinstall is an explicit fresh set of editable copies with disambiguated set names, not an overwrite. Use ordinary Brush Studio, including pressure curves, opacity, shape, grain, size and applicable wet-mix settings. Existing stock brushes, chosen brushes, color, canvas, historical brush origins, brush imports, and saved artworks are not reassigned by installation.

These designs use the existing shape and grain masks (not 100 new brush-tip assets), authored native spacing, orientation, size/opacity, pressure/lean and scatter, and the app's current GPU mixing modes. Nineteen opt in to the existing wet-color mixing controls; eighty-one do not. All use the currently selected artist color, never a baked color variant. Names such as "knife", "impasto", "lift", and "resin" describe intended visible mark character, not actual palette-knife mechanics, scraping, chemistry, or actual retained paint height. Some visual "dry" studies intentionally preserve translucent openings. A glaze-like or scumble-like effect still depends on the artist's chosen colors and underpainting.

## Grounded art direction

This is an original catalogue of digital mark studies, not historical brush replicas or a reconstruction of images from books. Relevant institutional explanations:

- [National Gallery: Oil](https://www.nationalgallery.org.uk/paintings/glossary/oil) describes the historical medium and its comparatively slow drying. Underpainting, blocking and glazing here are distinct transferable brush grammars, not an implementation of the oil binder.
- [National Gallery: Glaze](https://www.nationalgallery.org.uk/paintings/glossary/glaze) distinguishes translucent films and [Scumble](https://www.nationalgallery.org.uk/paintings/glossary/scumble) describes the thin lighter layer. These suggest capped/translucent smooth coverage vs broken ground-aware thin cover; the program does not impose a paint color or claim pigment optics.
- [National Gallery: Impasto](https://www.nationalgallery.org.uk/paintings/glossary/impasto) and [Getty: The Emotion behind Van Gogh's Brushstrokes](https://www.getty.edu/news/impasto-paint-how-to-van-gogh-art-style-technique/) describe genuinely built-up physical paint. We have not inferred thickness from those works; present Knife presets draw loaded-looking shape and edge marks only.
- [The Metropolitan Museum of Art: Impressionism, Art and Modernity](https://www.metmuseum.org/essays/impressionism-art-and-modernity) discusses the discrete broken touches and color interactions of the period. The Broken group uses explicit separated spacing, varied form, direction and controlled jitter; it does not choose the artist's palette or claim optical pigment mixing.
- The Model group uses narrow-to-broad turns, disappearing edges, soft-to-hard transitions and fine pressure response in contrast to broken marks. The Gesture group combines controlled scatter, alternative geometry and the existing color-carry modes, without duplicating any artist's exact brush or painting.

## Current vs future material guide

The source's typed `FutureMaterial` is a separate authored guide for a prospective, explicitly opted-in retained layer owner. Values 0..100 mean only relative design intent. No field is a calibrated mass, thickness, viscosity, yield stress, elapsed drying time, reflectance coefficient, pigment concentration, or real transmittance. The rigid distinction matters: the existing ordinary `Brush` parser can retain `height_amount` as studio metadata, and `PickUp.height` belongs to explicitly admitted retained-layer/plugin stamps, not an ordinary brush preset. None of these 100 brushes writes that height control or a PickUp, enables a new stored layer, changes the existing paper or pigment model, bypasses alpha/selection constraints, or grants physical deposit. A future relief owner may consume a validated distinct deposit hint after explicit admission. Existing wet pull/charge/dilution/attack/grade and body describe the current color-mix renderer; those aren't material science constants either. Never map brush RGB to a named pigment or derive physical values from a label.

Future tuple order: **deposit / load capacity / pickup / adhesion / flow resistance / leveling / set mobility / transmission hint**. Source is the immutable `oil_studio::PRESETS` catalogue and lookup `oil_studio::preset(id)`. The editable library copy is not a trusted material receipt even if its number remains in its name.

**Explicit optional Wet Material mapping:** in Scientific Atelier → Wet Material → Oil Studio material studies, choose a stable catalogue ID and select **Use material study as draft**. This maps the original deposit, pickup, flow resistance and leveling hints to relative 0..1024 controls; load capacity maps to 0..850,000 virtual brush-load units. The qualified age-preserving native flow route admits the catalogue's leveling and retains current artist-selected drag. The separate Stage3-compatible zero-flow mapping remains available for old bounded callers; no automatic upgrade or transport activation occurs. Adhesion, setting mobility and transmission hints remain unapplied because they have no equivalent admitted owner. The chosen pigment slot, binder share, bristle/contact mode, mobility, current immutable palette and curing settings are preserved. The three-band or full spectral optical owner remains independent. Mapping is a starting draft only, never a grant; activate explicitly and paint through the actual bounded native pen path. It does not apply the installed library brush’s mask, infer pigment from RGB, bind a palette, simulate knife scraping or assert calibrated material physics.

## Catalogue (all exactly 100)

### Oil / Ground — Underpainting, blocked masses, working grounds.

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

### Oil / Glaze — Early oil and Renaissance-inspired thin translucent marks.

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

### Oil / Bristle — Baroque and direct bristle modeling.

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

### Oil / Model — Academic and portrait edge modeling.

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

### Oil / Scumble — Feathered, broken, lightly applied atmosphere.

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

### Oil / Broken — Impressionist-inspired discrete and directional strokes.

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

### Oil / Wet — Alla prima opt-in native wet-color mixing.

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

### Oil / Knife — Firm, flat, substantial-looking edge deposits; no 2D relief yet.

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

### Oil / Detail — Small liners, drawn filaments and articulate marks.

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

### Oil / Gesture — Modern expressive and mixed mark grammars.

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

## Verification

Source qualification requires 100 stable IDs, 10 groups of 10, every native texture index and numeric range admitted and no hidden material fields, plus 100 distinct effective native command fingerprints: actual stock-mask bytes, applicable `StrokeStyle` values, and final seeded `StrokeBuilder` dabs from one identical curved pressure/tilt/roll path. That is a deterministic native command/asset proof, **not** a claim that all 100 rasterized paintings are perceptually unique or that they reproduce physical oils. Subsequent actual native test stages verify explicit library menu click, unique slots, prior brush and canvas revision unchanged, actual brush editor mutation, all recipe controls and texture/curve identity through the existing disk library parser, and edited owner preserved on reinstall. Product-native runtime status is established by the serialized build rather than this document.

No external brush file or copyrighted demonstration image is shipped with the pack. All recipes are authored in source and use Menrva's own current generated mask library. No additional dependency or global stock registry migration.

## Bounded native transport scratch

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
