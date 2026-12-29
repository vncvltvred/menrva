# Painting, projects, recovery and installation

Menrva is first an everyday painting studio. Start with the brush library, selecting colours, layers and text; optional scientific tools do not change those ordinary workflows. Move through project and gallery management before handling backups or platform migration. Release and recovery instructions belong here because they govern installation and preservation of artwork, not brush behavior.

Begin with the editing action rather than the file format. A brush preset carries ordinary source settings; a painted layer carries raster and history; a native material layer can retain additional stock and age data. The Gallery owns file selection and recovery, so the sections on backup and migration explain when the ordinary editor must refuse instead of replacing or flattening a project.

## In this chapter

- [The stock brush library](#stock-brushes)
- [Selection, typography and brush source editing](#selection-and-typography)
- [Gallery Finder (Linux)](#gallery-finder)
- [Native file, brush and platform interoperability](#readme-interoperability)
- [Native source fidelity and study tools](#native-fidelity-studies)
- [Android app identity migration](#android-identity-migration)
- [iOS app identity migration](#ios-identity-migration)
- [Android graphics recovery](#graphics-recovery)
- [Release workflow](#release-workflow)

<a name="stock-brushes"></a>

## The stock brush library

Menrva inherits 394 stock brushes in 37 sets from upstream ProCraft. The brushes from earlier releases follow the stock sets in a separate Legacy set. Existing brush identities remain intact.

<a name="stock-brushes--how-the-stock-brushes-are-made"></a>

### How the stock brushes are made

- **Settings.** Each inherited stock brush is an original upstream variant of a familiar brush type. The generator adjusts eligible numerical controls by 1% to 3% using the brush name as a stable seed.
  How far each value moves is fixed by the brush's name, so the library is the same in every build.
  Switches and choices stay as they are: blend modes, rendering modes and the like. So do curves,
  values of none, and values at either end of their control, where moving would change what the
  control does (no jitter stays no jitter). The brushes therefore draw a little differently from
  the types they are modelled on, as far as those small changes take them.
- **Names.** Brushes with plain descriptive names (pencil grades, Technical Pen, Soft Airbrush,
  Charcoal Block and the like) keep them. Every brush with a distinctive name has a name of its own.
- **Shapes and grains.** The original shapes and grains are generated in code with the proportions, tones and coverage intended for each brush. Each is drawn the first time
  a brush needs it, and brushes that use the same one share it.
- **Previews.** The library draws each brush's preview with the inherited native engine, from the brush's
  own settings.

The upstream stock library retains its original provenance.

The settings live in `crates/core/src/stock_brushes.rs`, written by `write_stock_brushes` in
`crates/core/src/stock_library.rs`, which builds the brushes from them.

<a name="stock-brushes--your-brushes-and-the-legacy-set"></a>

### Your brushes and the Legacy set

Brushes are known by where they came from, so the update changes nothing about them:

- The brushes of earlier versions ship as they were, in the Legacy set.
- A brush you changed keeps its changes.
- Artworks that remember a brush still find it.
- The first time the stock sets join a library kept by an earlier version, its sets of earlier
  brushes go into the Legacy set, after the stock sets. This only applies to sets left as they
  shipped: under their own name, and holding nothing but brushes that shipped in them. Sets you
  renamed or added brushes to stay where they are. Your tools, Recent brushes and QuickMenu
  buttons follow the brushes they were on.
- Restore default brushes puts deleted stock and Legacy brushes back where they ship.
- The Legacy set's brushes are also in [`legacy-brushes/`](../legacy-brushes), a brush set file
  for each set they first came in, to import on their own.

<a name="selection-and-typography"></a>

## Selection, typography and brush source editing

The ordinary editor retains its raster, layer, history and text owners. These controls add more specific choices without changing native file or plugin formats.

### Fill an area or change the background in Menrva Mini on Android

Tap **More** to expand the tools. Tap the colour circle to choose a paint colour, then drag the circle from the tools onto the area you want to fill. Lift to apply **ColorDrop**. For finer control, pause over the area until the threshold appears and slide left or right before lifting. Lift outside the artwork to cancel.

To change the canvas background, open **Layers** and tap the swatch or the **Background color** label. Choose a colour and tap **Done** to return to Layers. The checkbox controls visibility separately. Your brush keeps its colour.

<a name="selection-and-typography--close-small-gaps-in-automatic-selection"></a>

### Close small gaps in automatic selection

1. Choose Automatic selection (magic wand).
2. Set **Close gaps** from zero to eight pixels. Zero disables the virtual barrier.
3. Choose **Sample layer**: Automatic, Active layer or Reference layer. Use an actual eligible reference layer for the explicit reference route.
4. Adjust the ordinary threshold and inspect the resulting selection. The additional barrier affects selection connectivity, not paint in the sampled source.

The gap barrier is computed independently of the source pixels and can be reused during threshold adjustments. The default remains Automatic with zero gap correction. Unchanged fills, refused destinations and pending input preserve the relevant artwork and history rather than settling an unrelated editing operation. See [native material editing](paint-transport.md#native-material-editing).

The desktop, Android Full/Mini and iOS source expose the controls. Existing synthetic tests establish bounded topology and sampling cases; they do not guarantee the same result for every brush texture or device.

<a name="selection-and-typography--style-text-while-retaining-the-canvas"></a>

### Style text while retaining the canvas

The adaptive typography inspector supports compact and expanded layouts. Narrow layouts expose Typeface, Design and Attributes with scrollable controls and fixed action access where applicable. Character styling distinguishes Whole text, Selected characters and Next typed characters; use Select All to expand the character selection. Paragraph-level commands remain independent. Cancel restores the prior style transaction instead of committing a partial edit.

Background pan and zoom remain distinct from character manipulation; rotated text uses its actual hit geometry. Mobile input arbitration separates multi-touch navigation from text gestures. Exact layouts vary by platform and window size.

<a name="selection-and-typography--choose-shape-or-grain-sources"></a>

### Choose Shape or Grain sources

Brush Studio opens the source catalog belonging to the active Shape or Grain editor. Both preserve the existing full-size import and search routes. A displayed thumbnail does not establish the wrong editor's source ownership.

Source references: [desktop text](../desktop/src/text.rs), [desktop source editor](../desktop/src/source_editor.rs), [Android selection UI](../android/app/src/main/java/hex/vncvltvred/menrva/ui/SelectionUi.kt), [Android text UI](../android/app/src/main/java/hex/vncvltvred/menrva/ui/TextUi.kt), [iOS text tool](../ios/Menrva/TextTool.swift).

<a name="gallery-finder"></a>

## Gallery Finder (Linux)

The desktop Gallery's search control and Ctrl+F open a read-only Finder on Linux. Finder searches a bounded snapshot of saved artwork and stack metadata. Opening an artwork or changing its stored data remains the responsibility of the ordinary Gallery.

<a name="gallery-finder--find-a-saved-artwork"></a>

### Find a saved artwork

1. Open the Gallery and choose the search control or Ctrl+F. Complete an existing modal interaction first.
2. Enter artwork or stack name terms. Search normalizes Unicode and case; a result can explain terms matched only against a saved name rather than the displayed title.
3. Optionally enter both exact pixel dimensions. Leave both blank to search all admitted dimensions. For a physical size, enable **Minimum print size**, enter positive width and height in millimetres (up to two decimal places, using a period) and a positive whole PPI. The converted pixel threshold uses the saved orientation; it is not a print-quality or calibration guarantee.
4. Sort using **Gallery order**, **Recent** or **Name**. Navigate visible result rows with the keyboard.
5. Select a result and choose **Verify metadata** or, where eligible, **Preview saved raster**.

Refresh captures a new snapshot. An earlier selected result is not automatically adopted by the replacement query. Escape first closes the open sort control, if present, then closes Finder.

<a name="gallery-finder--verification-and-preview"></a>

### Verification and preview

Metadata verification checks the reviewed manifest against the current saved source. A matching manifest does not prove that all referenced artwork files are readable or valid.

**Preview saved raster** prepares a bounded verified public-raster snapshot. Private layers are excluded. Unsupported blending, structure, incomplete or changed inputs and excessive resource requirements refuse. Preview is not full project opening, editing, an export or a general renderer of every native artwork. Cancel can abandon preview work without selecting another artwork.

Finder reports indexing/search activity, incomplete saved order and resource limits. The scanner admits up to 50,000 rows, 100,000 visits, 64 MiB retained metadata and 512 MiB read budget; individual manifests, titles and query lengths have their own limits. Treat incomplete coverage as incomplete evidence, not proof that an absent artwork does not exist.

Implementation reference: [Finder desktop UI](../desktop/src/gallery_finder.rs), [bounded index/query](../crates/core/src/gallery/finder.rs) and [raster preparation](../crates/core/src/project/finder_prepare.rs). Native source fixtures cover selection and query ownership, print-size admission and public-raster preparation. Comparable device/render latency and support outside Linux are not established by those fixtures.

<a name="readme-interoperability"></a>

## Native file, brush and platform interoperability

Check what editable artwork, brush, image, profile and model formats actually preserve.

The README is a feature map, not a platform certification. New native
behavior is tied to the real file, brush, gallery and profile owners.
The existing compatible layered package format remains unchanged.

<a name="readme-interoperability--gallery-import-and-compatible-export"></a>

### Gallery import and compatible export

A queued import retains the stack or root chosen for that import. Each
ordinary image, document or package is a separate item unless the user
explicitly groups eligible model companions. Multiple ambiguous models
must be separate imports; a selected missing or duplicate companion is
refused rather than silently dropped. Existing layered and swatch ZIP files
are classified by their actual bounded archive directory entries.

A compatible layered package is a visual editable exchange format, not
a guarantee of exact private material, chemistry or undo custody. A
retained current or historical native oil owner causes an explicit
material-loss warning before the compatible package save/share. Gallery
drag is not allowed to silently bypass this disclosure. Your original
saved artwork stays unchanged. A separate exact saved native project
backup is distinct work described in the research roadmap.

<a name="readme-interoperability--tagged-ordinary-png-import"></a>

### Tagged ordinary PNG import

The desktop's ordinary PNG artwork route now distinguishes an explicitly
admitted source profile from an untagged legacy image. RGB matrix/TRC ICC
profiles are bounded and parsed strictly. Exact generated built-in profile
bytes identify that built-in; a differently encoded profile that happens to
have the same title remains a separate document-scoped custom source.
Metadata and decoded pixels are read from one immutable snapshot in the
tagged path. Save/open and PNG export preserve admitted document-profile
bytes and the normal native premultiplication convention.

Unsupported color encodings are explicitly refused instead of being
silently misassigned to sRGB. The supported path is bounded 8-bit RGB,
RGB-alpha or palette PNG, not all ICC LUT profiles, HDR, 16-bit tagged
images or arbitrary grayscale profiles. Transparent pixels are retained
under ordinary premultiplication: zero-alpha hidden RGB and low-alpha
rounding are not additional precision claims. Untagged and explicitly
standard sRGB native imports retain the old default route. Palette and
scientific reference file owners remain separate. See the
[PNG specification](https://www.w3.org/TR/png-3/) and
[ICC specification](https://www.color.org/specification/ICC.1-2022-05.pdf).

<a name="readme-interoperability--brush-file-interoperability"></a>

### Brush file interoperability

The bundled Krita-style engine can admit one-dimensional animated
GIMP image pipes with validated exact ordered cells and supported
incremental, random or pressure selection. File limits and unsupported
modes are explicit; ordinary individual static tips remain available.
This does not reproduce every GIMP painting engine. Standalone named
MyPaint `.myb` sources must pass the real plugin's admitted version and
recognized-setting validation. An unrelated JSON file or plugin-off route
does not silently become a generic brush. Existing bundle import engines
remain independent. The exact original GIH bytes are retained in the
plugin payload; normal native brush and library resource ownership remain
unchanged.

See [GIMP GIH format](https://developer.gimp.org/core/standards/gih/) and
[GIMP GBR format](https://developer.gimp.org/core/standards/gbr/).

<a name="readme-interoperability--platform-changes-and-verification-scope"></a>

### Platform changes and verification scope

Linux package integration recognizes the native artwork MIME type,
updates a user-local AppImage menu entry atomically, and does not change
an explicitly chosen default handler. Staged executable package identity
is checked by the executable on supported matching hosts. The Windows
Open With registration source and macOS build paths are different platform
owners; an installer authoring change is not actual installed-machine or
graphics qualification.

Mobile Full, Mini and iPad source panels share the bounded exact native
gradient-row calculations and source interpolation choice. The toolkit
preview between samples is still a display approximation, not a calibrated
monitor. The shared retained-material custody status and recovery warning
are read-only; the added mobile panel source is not a claim that new
native oil painting controls work on tablets. A recovery notice identifies
actual unavailable material or refused history without destroying separately
valid saved pixels or suppressing the existing desktop notice.

Desktop native core/renderer/GUI tests use software Vulkan on the cloud.
Actual Kotlin/Swift platform builds, physical tablets, installed Windows
Open With behavior, and macOS signing/device input are independently
unverified here. A feature with unverified native platform behavior must
remain labeled as such.

<a name="native-fidelity-studies"></a>

## Native source fidelity and study tools

Inspect native backup, brush and paper experiments, texture fidelity and palette custody before choosing an interchange route.

These features are deliberately separate from the legacy compatible artwork
package and the ordinary painting path. They use actual saved and selected
native owners; a study never commits material or a mark merely by opening it.

<a name="native-fidelity-studies--closed-gallery-native-backup"></a>

### Closed Gallery native backup

Choose a closed, individually selected Gallery artwork and **Native project backup**.
The `.pcbak` archive is distinct from `.procraft` and `.procreate`: it retains
exact saved document/layer bytes, admitted native material planes and the
current active undo/redo history. Each permitted entry is tied to a canonical
versioned manifest and SHA-256 digest; these digests detect byte changes, not
prove authorship. The writer stages and verifies before publication, refuses
overwrite, and does not modify the original. The importer restores into a
fresh Gallery destination hidden until source and actual native renderer
admission pass. An archive cannot write over another artwork or escape the
new project folder. Keep a separate ordinary compatible export for sharing.

A refused restore removes only the admitted partial files and its own empty
staging directory. If ownership cannot be verified, or the app stops during
restore, the dedicated `making.run` journal keeps that staging folder hidden
and prevents automatic expiry or publication on restart. Keep the original
`.pcbak` archive and retry its import into the Gallery. For a refused restore
the log records the uncertain staging location; after a process interruption
the dedicated journal identifies retained stages in the actual Gallery folder.
Copy any retained folder for offline inspection before making changes;
do not clear the journal to force an unverified artwork into the Gallery. This retention policy is specific to native-backup restores;
ordinary imports keep their existing cleanup behavior.

Initial admitted scope: ordinary 2D native documents up to 1024 × 1024,
128 layers, 2048 files, and 256 MiB total stored payload. Model, Board,
external plugin-owned data, retained crop and off-canvas layers are not
admitted. Time-lapse and previous-version folders are expressly excluded;
this is not a complete computer backup. Unsupported or corrupt data is
refused instead of silently substituting a flattened image. A filesystem
without hard-link support may refuse publication rather than overwrite.

<a name="native-fidelity-studies--native-paper--tooth-into-wet-material"></a>

### Native Paper / Tooth into Wet Material

A separate opt-in uses the selected real native Paper tile, frozen at pen
down together with its scale, strength and tooth. The bounded height sample
modulates the actual contact footprint once; the same finite transported
stock and independent chronological cohort bookkeeping still apply. A
changed or unavailable source is refused. This is a virtual contact model,
not measured absorption, porosity, adhesion or pigment chemistry; leveling
remains independent. Grain-only visual rendering and ordinary painting do
not change. A 256 × 256 native paper map supplies the mip-filtered repeating
sample; transparent visual appearance is not used as a substitute for height.

<a name="native-fidelity-studies--brush-studio-experiments"></a>

### Brush Studio experiments

The Shape Editor's procedural workshop offers three original families:
Split Chisel (open fork), Bristle Comb (separate tapered teeth), and Folded
Nib (oblique blade and asymmetric shoulder). Width and family-specific
detail are bounded unitless controls, not physical instrument dimensions.
The explicit Apply action stages the original antialiased 256 × 256 mask
as an ordinary native shape; ordinary Studio commit/cancel ownership is
preserved. Existing brush painting is unchanged until a deliberate choice.

Stroke Conformance Lab is a detached comparison of the original versus currently
staged ordinary brush using the application's real StrokeBuilder and normal
GPU preview path. Ten reproducible scenarios cover uniform/sparse sampling,
pressure, speed, corners, reversals, taps, holds, known tilt and missing tilt.
The visible summary reports finalized dabs, sample timing and path/radius/
alpha metrics. A fixed seed and bounded work permit comparable traces;
this is not a tablet-polling benchmark, prediction model, or physical brush
measurement. Plugin, dual, and live material engines are explicitly outside
this first lab. Opening or comparing does not modify the artwork.

<a name="native-fidelity-studies--model-texture-fidelity"></a>

### Model texture fidelity

Odd-size texture mips use exact area overlap of the source texels, preserving
the whole source extent at an odd edge; dirty-region propagation accounts
for noninteger support. Existing even 2×2 encoding is preserved. This is a
mipmap correction, not a claim of calibrated PBR material fidelity or new
texture-format support. Canvas Information can separately analyze the actual
selected model texture set's geometry and UVs. The sampled 256 × 256 UV
occupancy distinguishes unused, unique and shared areas, degeneracy and
aggregate density per original coordinate unit. Repeated UVs outside the
unit tile are disclosed, not treated as distinct UDIM tiles. The report is
read-only and independent of the selected color/scalar channel or view.

The existing Model Albedo scientific route remains separate from geometry
reports and oil custody. The selected color-layer composite is unlit and precedes the shader's material fallback. Export actual captured region RGB and nearest real
Munsell references as native palettes; use the normal swatch browser for
subsequent ordinary paint. A saved palette does not change the source model
or acquire a calibrated spectral pigment identity.

<a name="native-fidelity-studies--palette-management"></a>

### Palette management

Palette cards in the native docked and floating desktop color panels expose
**Rename** in the existing overflow menu; both use the same inline native
name editor. Tapping a name remains a shortcut. Choosing Rename by itself
changes no saved palette, swatch, active palette or paint. The same explicit
menu route is authored in Full Android, Mini and iPad color panels; actual
mobile/device builds remain independently unverified. This supplements the
existing response to upstream [#610](https://github.com/bearcraft-studios/procraft/issues/610).

<a name="android-identity-migration"></a>

## Android app identity migration

Move artwork and brush libraries to Menrva Full or Mini without deleting the prior Android installation.

Android Full (Menrva) uses `hex.vncvltvred.menrva` and Mini uses
`hex.vncvltvred.menrva.mini`. These are new installed identities, not an
in-place update of the former ProCraft packages. The new Gradle flavor is
`mini`; it produces `assembleMiniRelease` and `app-mini-release.apk`.

Before installing, keep the prior app installed and export representative
native artworks, custom brush libraries and palettes using the app's Share
commands. Copy any original font, profile, plugin and other imported source
files to a separate backup. Import into the new edition and verify editability,
layers, time-lapse and 3D source materials as appropriate. Preferences, gallery
arrangement, retained previous revisions, permissions and other private state
may need separate recreation; the migration does not transfer or remove the
old app's private storage. Native `.procraft` artwork and plugin formats remain
recognized. Do not delete the original app or backup before checking results. New gallery exports use Pictures/Menrva or Movies/Menrva; existing exports in historical folders are not moved or deleted.

The release uses the new installed IDs and validates the packaged manifest and
native JNI export symbols, with distinct Full/Mini artifact names. Existing
signed distribution identities do not become the new apps automatically.
Verify both packages on their supported Android hardware; Linux source and
synthetic checks do not prove device behavior or release signing.

<a name="ios-identity-migration"></a>

## iOS app identity migration

Prepare an independent backup before installing the separately identified iPad or iPhone edition.

Menrva for iPad (hex.vncvltvred.menrva) and Menrva Mini for iPhone
(hex.vncvltvred.menrva.mini) are separate installations. The iPad's optional
Recent artwork widget is hex.vncvltvred.menrva.RecentWidget, in
group.hex.vncvltvred.menrva; Mini does not use that group or widget.

<a name="ios-identity-migration--before-changing-an-installed-app"></a>

### Before changing an installed app

The preceding bundle identifier (io.github.artcraftandroid.procraft) is a
different application. iOS will not move its private data or settings to the
new app automatically. Keep the original app installed while the new one is
tested; do not remove the old app first.

1. In the original app, select artworks in the Gallery and share the native
   package format (formerly named ProCraft) to Files or another backup
   location. Keep the original .procraft suffix and check that the files exist.
2. Share custom brushes, brush sets or the brush library from Brushes, and any
   custom palettes using their Share commands. Retain the original ICC profiles,
   font files, plugin packages and other imported source files separately.
3. Install the desired new edition, then import the files through its Gallery
   or relevant library. Verify representative layer stacks, materials, 3D
   artwork, time-lapse and editable text before trusting the transfer.
4. Recreate settings and custom layout choices as necessary. The gallery
   arrangement, all historical versions, plugin permissions/preferences,
   app-specific settings, colour history and other private state are not
   guaranteed by importing an artwork package. Keep the original or backup
   until the migrated work is verified.

The migration does not search, copy, or delete a different app's private
container or read the old app group. The optional widget is newly installed;
its thumbnail is regenerated by the iPad app after saving/opening work.
Old document identifiers remain explicitly imported and supported, with
unchanged file extensions and package format. The iPad advertises the new
native document identifiers as their owner; Mini imports the same identifiers.
The operating system may choose either handler when both apps support the same
extension. The new widget uses the unique
hex.vncvltvred.menrva://recent route; older menrva://recent and
procraft://recent URLs remain accepted when delivered to Menrva. Mini has
its distinct menrvamini://recent route.

<a name="ios-identity-migration--provisioning-and-release"></a>

### Provisioning and release

Register the new explicit app IDs in the Apple Developer account, enable the
new app group for the iPad app and widget, and reissue their provisioning
profiles. Supply separate iPad, Mini and widget profiles to the signing
workflow. Prior explicit profiles for the old IDs will not sign the new
products. An existing uploaded App Store app record cannot be renamed to a
different bundle identifier; a new record is necessary.

Native release qualification must generate the actual Xcode project, inspect
both archive Info.plists and signed entitlements, install the editions
independently, exercise old/new package import and export and widget routing,
and run the Mini unit/UI test targets on a supported iPhone simulator. Source
checks alone do not prove operating-system document resolution or signing.

Apple: [Changing the bundle identifier](https://developer.apple.com/documentation/xcode/changing-the-bundle-identifier),
[App Groups Entitlement](https://developer.apple.com/documentation/BundleResources/Entitlements/com.apple.security.application-groups),
[Defining file and data types for your app](https://developer.apple.com/documentation/uniformtypeidentifiers/defining-file-and-data-types-for-your-app).

<a name="graphics-recovery"></a>

## Android graphics recovery

If Menrva exits before the gallery appears, open **Menrva Graphics Recovery**
(or **Menrva Mini Graphics Recovery**) from the Android launcher. It is a separate,
software-rendered settings screen and does not load a painting model. When the
normal app is working, Graphics Recovery is also available in Advanced settings.

1. Choose **OpenGL ES only** to avoid Vulkan entirely, or choose another backend
   for diagnosis.
2. Turn on **Defer GPU warm-up** if the app fails before an artwork is opened.
3. If the driver still crashes, try the opt-in **GPU compatibility profile
   (conservative rendering)**. It disables the storage-buffer compute paths used
   by some brushes and canvas operations, using existing simpler GPU rendering
   paths where supported. Graphics capabilities are reduced and GPU-compute
   plugins are unavailable. Presentation falls back to standard sRGB and FIFO
   display pacing; drawing or display may be slower. This is not a CPU-only
   renderer, nor a guarantee that every graphics driver will work. The recovery
   screen may suggest trying the profile after repeated recorded driver crashes on the
   current system; only you can enable it.
4. Save recovery settings. Save and close any open artwork first if the normal
   app is still running. From App info, force stop the app and reopen its usual
   launcher icon. **Do not clear storage.**

The choices are applied once at process start. Deferment skips the gallery's
eager GPU pipeline warm-up, not the GPU needed by an actual artwork or other
graphics operation. Selecting one backend excludes the other from adapter
enumeration and fallback. The compatibility profile does not change your
selected backend or warm-up setting. Each backend and compatibility combination
has its own graphics history and pipeline cache directory, so automatic
selection's recorded driver failures are not overwritten with differently
numbered backends or a different rendering profile. Automatic selection,
eager warm-up and ordinary rendering remain the defaults.

Recovery does not delete artwork, existing graphics records, app preferences,
or application data. Selecting Automatic again reuses the existing automatic
history. If neither graphics backend can create a working device, the recovery
screen is still available, but drawing requires a driver update or a targeted
rendering fix.

<a name="release-workflow"></a>

## Release workflow

Menrva's GitHub Actions [release workflow](../.github/workflows/release.yml) builds distribution artifacts from an explicit version, verifies each producer's outputs and stages a draft GitHub release. The workflow does not silently publish the draft. The presence of a build job does not establish that an artifact was produced or passed native device qualification.

<a name="release-workflow--choose-the-release-route"></a>

### Choose the release route

| Trigger | Version source | Result |
| --- | --- | --- |
| Push a version tag, such as `v0.2.0` | Checked resolver outputs from the tag | Draft GitHub release |
| Push a nightly tag, such as `v0.2.0-nightly.20261228.1` | Tag, base version, date and daily build number | Draft prerelease, never the latest stable release |
| Actions → Release → Run workflow | Checked-in manual-build defaults, with requested Apple mobile targets | Test artifacts in the Actions run, no release publication |

The resolver runs before costly fan-out; see [release-name.sh](../packaging/release-name.sh), [mini-release-name.sh](../packaging/mini-release-name.sh) and the associated [release tests](../packaging/release-test.sh). Platform jobs receive the resulting versions and build identifiers. The tracked Gradle defaults and lockfile are not edited by the tagged build.

<a name="release-workflow--platform-matrix-and-signing"></a>

### Platform matrix and signing

- **Android:** Full and Mini APKs for ARM64, legacy ARMv7 and x86_64. Release distribution requires the configured release key. Native symbol and alignment checks examine the actual packages.
- **Windows:** x64 and optional native ARM64 MSI and portable ZIP. Package definitions retain the documented legacy installer identifiers where required for upgrade compatibility.
- **Linux:** x86_64 and optional aarch64 AppImage, DEB and portable archive. Public tags on the latest release channel include matching zsync metadata. This includes beta and release candidate tags. Nightlies and manual builds omit it.
- **macOS:** universal DMG on public repositories unless `RELEASE_MAC=false`. Developer ID signing and notarization use the configured Apple credentials when available; otherwise the package uses the workflow's ad-hoc route.
- **iPad and iPhone Mini:** separate unsigned IPA artifacts on public repositories, enabled for tag builds by `RELEASE_IPAD=true` and `RELEASE_IPHONE_MINI=true`, respectively. The manual workflow exposes separate choices for the two targets. Optional tester signing is a manual-run route with the corresponding certificate and provisioning profile. Signed tester artifacts are separate from the unsigned public release artifacts.

> [!IMPORTANT]
> Signing a tester IPA does not make a device eligible for installation. The profile, installed application identity and device/account requirements must agree. Do not disclose signing keys in a log or report. See the [Apple mobile migration guide](#ios-identity-migration).

<a name="release-workflow--verify-before-publishing"></a>

### Verify before publishing

Review the Platform build receipts job and the actual outputs of each producer. Optional Apple or ARM jobs may not produce a file; report a skipped, failed or unavailable build rather than treating omission as success. The release job downloads the admitted immutable run artifacts, validates the expected inventory, computes SHA-256 checksums and drafts the release. Review the contents and notes before publishing.

Separate workflow and package references: [release inventory](../packaging/release-inventory.py), [artifact download verification](../packaging/release-download.py), [Linux package directory](../packaging/linux/), [Apple mobile build](../ios/build-ipa.sh), [tester signing](../ios/sign-ipa.sh).

## Supplementary files and examples

- [Legacy brush-set imports](../legacy-brushes/README.md)
- [Menrva Mini interface differences](../mini/DEVIATIONS.md)
- [Historical demonstration tooling](../tools/showcase/README.md)

[Documentation home](README.md)
