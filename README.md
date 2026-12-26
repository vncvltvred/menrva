<p align="center">
  <img src="assets/app-icon/menrva-1024.png" alt="Menrva's app icon: a paintbrush in a warm-to-cool blend, in a black outline, on a black tile" width="128">
</p>

<h1 align="center">Menrva</h1>

<p align="center">
  <b>An open-source painting app for Android tablets, Windows and Linux, with its own Rust engine and GPU renderer: a Kotlin/Jetpack Compose UI on Android, the same interface in egui on the desktop.</b><br>
  Pressure-sensitive brushes, layers with blend modes, adjustments, selection and transform, animation and 3D painting, written from scratch.
</p>

## About Menrva

Menrva is an independent fork of [ProCraft by BearCraft Studios](https://github.com/bearcraft-studios/procraft), building on the original painting engine with Munsell colour science, scientific painting tools, and a deeply configurable studio. Original authorship and license notices remain in [NOTICE](NOTICE) and [ATTRIBUTION.md](ATTRIBUTION.md).

### Scientific painting and colour (desktop fork)

- [Munsell atlas and Colour Study](docs/munsell-colour-atlas.md): the real sparse
  Munsell renotation lattice, colour comparison, gamut alternatives, exact
  notation, contextual and appearance experiments, and study palettes.
- [Scientific Atelier](docs/scientific-atelier.md): editable value/edge studies,
  independent references, [optical experiments](docs/optical-studies.md),
  [Paper / Tooth](docs/paper-tooth-studio.md), and model pigment/film studies.
- [Oil Studio](docs/oil-studio.md): 100 editable native oil-inspired brushes;
  [Live Oil Relief](docs/live-oil-relief.md): retained amount/relief and deformable
  contacts in the native painting path.
- [Wet Material](docs/wet-material.md): actual finite pigment/binder amounts,
  wet contact transport and explicit sample setting, with exact save/undo.
- [Full-spectrum material and chronological oil](docs/spectral-chronological-material.md):
  optional 81-band immutable pigment palette, distinct depth-resolved age cohorts,
  explicit chemistry time, aged pickup/redeposition, and 24-bundle continuous contact.
- [Native source fidelity and study tools](docs/native-fidelity-studies.md):
  bounded exact native backup, actual paper contact, procedural mark workshop,
  detached stroke conformance and actual selected-model UV/mipmap diagnostics.

The scientific studies are independent of artwork unless an explicit action
commits a color, material, or other supported change. The live material owners
are bounded experimental models, not laboratory-calibrated paint chemistry.
They preserve exact retained state rather than silently converting ordinary RGB
or unsupported legacy material. The linked documentation states the admitted
canvas sizes, source requirements, physics approximations and platform limits.

See [Supplemental research and implementation roadmap](docs/supplemental-research.md)
for the primary research, exact ownership boundaries, verification gates and
prioritized further work across painting, brushes, 3D, color, and file exchange.
The [native interoperability notes](docs/readme-interoperability.md) describe
current file/brush behavior and the boundaries of platform qualification.

<p align="center">
  <a href="https://github.com/vncvltvred/procraft-munsell/releases"><img src="https://raw.githubusercontent.com/Kunzisoft/Github-badge/main/get-it-on-github.png" alt="Get it on GitHub" height="60"></a>
  <a href="https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/vncvltvred/procraft-munsell"><img src="https://raw.githubusercontent.com/ImranR98/Obtainium/main/assets/graphics/badge_obtainium.png" alt="Get it on Obtainium" height="60"></a>
  <a href="https://discord.gg/AbYsjXU8rj"><img src="docs/images/discord-badge.svg" alt="Join the upstream ProCraft community on Discord" height="60"></a>
</p>

<p align="center">
  <a href="https://discord.gg/AbYsjXU8rj"><img alt="Discord: upstream community" src="https://img.shields.io/badge/Discord-join%20the%20community-5865F2?style=flat&logo=discord&logoColor=white"></a>
  <img alt="Rust engine" src="https://img.shields.io/badge/engine-Rust-lightblue?style=flat&logo=rust&logoColor=white">
  <img alt="GPU renderer: wgpu" src="https://img.shields.io/badge/renderer-wgpu-lightblue?style=flat">
  <img alt="Kotlin and Jetpack Compose" src="https://img.shields.io/badge/UI-Kotlin%20%C2%B7%20Jetpack%20Compose-blue?style=flat">
  <img alt="Minimum: Android 8 (API 26)" src="https://img.shields.io/badge/min-Android%208%20%28API%2026%29-blue?style=flat">
  <img alt="Target: Android 16 (API 36)" src="https://img.shields.io/badge/target-Android%2016%20%28API%2036%29-blue?style=flat">
  <img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=flat">
  <img alt="Desktop: Windows and Linux" src="https://img.shields.io/badge/desktop-Windows%20%C2%B7%20Linux-blue?style=flat">
  <img alt="Status: beta" src="https://img.shields.io/badge/status-beta-lightblue?style=flat">
</p>

<p align="center">
  <sub>From <a href="https://github.com/vncvltvred/procraft-munsell/releases">Releases</a>: Android tablets take the <code>arm64.apk</code> (the <code>legacy-armeabi-v7a.apk</code> is only for older 32-bit tablets, the <code>x86_64.apk</code> for Chromebooks with an Intel or AMD chip), or Obtainium, for updates; Windows the <code>windows-x64</code> <code>.msi</code> installer or portable <code>.zip</code> (the <code>windows-arm64</code> ones are only for ARM laptops, such as Snapdragon ones: any other PC says "This app can't run on your PC"); Linux the <code>.AppImage</code>, the <code>.deb</code> or the <code>.tar.gz</code> (videos and PDFs there use the system's <code>ffmpeg</code> and <code>poppler-utils</code>), or on NixOS <a href="#installing-on-nixos">its own package</a>; iPads the <code>ipados-unsigned.ipa</code>, and iPhones the distinct <code>menrva-mini-&lt;version&gt;-iphoneos-unsigned.ipa</code> when published, with a sideloading tool (<a href="#installing-on-an-ipad">how</a>). Android phones use the independent <code>menrva-mini-&lt;version&gt;-android-arm64.apk</code> when published.</sub>
</p>

<p align="center">
  <img src="assets/app-icon/menrva-mini-256.png" alt="Menrva Mini's app icon: the same paintbrush in a black outline on a dark cream tile" width="56" align="absmiddle">&nbsp;&nbsp;
  <b>Menrva Mini</b>
</p>

<p align="center">
  <img src="docs/images/switch-interface.jpg" alt="Historical illustration of switching from Full to the compact phone UI, now labeled Mini, under Actions › Prefs › Interface" width="80%">
</p>

<p align="center">
  <a href="#painting">Painting</a> ·
  <a href="#layers-and-colour">Layers &amp; colour</a> ·
  <a href="#adjustments-and-transform">Adjustments &amp; transform</a> ·
  <a href="#actions">Actions</a> ·
  <a href="#planned-features">Planned features</a> ·
  <a href="#building-instructions">Building</a>
</p>

<br>

<p align="center">
  <img src="docs/images/demo.webp" alt="Dusk painted in upstream ProCraft before the Menrva rebrand, from a blank canvas, at a person's pace: the Soft Airbrush picked in the brush library and its size set; colours picked on the Classic square; the sky filled indigo by dragging the colour onto the canvas and airbrushed in bands of purple, magenta, orange and gold; a new layer for a glow and one for the sun, a circle that snaps round and is filled; two ranges of hills outlined and filled; pines and birds inked; stars airbrushed and made to glow with Bloom; the Layers panel opened on its seven layers" width="100%">
  <br>
  <sub><b>Dusk</b>, painted from a blank canvas on a Lenovo Legion Tab: the brush library, the colour picker, the layers, a sun snapped round and filled, hills filled the same way, pines, stars with Bloom. About 1:20; the <a href="docs/images/demo.mp4">full video</a> (MP4, 2:21) shows every menu at close to real speed. Every stroke is a pen stroke with pressure, eased in and out, played by the <a href="tools/showcase">demo script</a>.</sub>
</p>

<br>

<p align="center">
  <img src="docs/images/canvas.jpg" alt="The finished Dusk on the canvas: a sky from deep indigo through purple, magenta and orange to gold, a pale sun with a soft glow, birds, two ranges of purple hills with dark pines, and stars; the top bar with Gallery and the tools, and the sidebar with the size and opacity sliders, undo and redo" width="100%">
  <br>
  <sub>The canvas: the tools along the top, size and opacity in the sidebar, the whole screen for the painting.</sub>
</p>

<br>

## Painting

<table>
<tr>
<td width="50%"><img src="docs/images/brushes.jpg" alt="The Brush library over Dusk: the sets Sketching, Inking, Drawing, Painting (chosen), Watercolour, Calligraphy, Airbrushing, Spray Paint, Charcoals, Textures and Abstract, each with its icon, and the Painting set's brushes with a preview stroke each"><br><sub>The brush library: eleven sets of our own brushes, each previewed with a stroke.</sub></td>
<td width="50%"><img src="docs/images/studio.jpg" alt="The Brush Studio on Round Brush: the tabs from Stroke path to About this brush, the Shape tab with its shape source and input style, and the Drawing Pad with a pressure scribble"><br><sub>The Brush Studio: stroke path, stabilization, taper, shape, grain, rendering, wet mix, colour dynamics and more, tried out on the drawing pad.</sub></td>
</tr>
</table>

<br>

## Brush files

Brushes come in from a file manager (open with Menrva) or from the brush library's **+ › Add from File**.

| File Type | Parsing Method | Plugin Engine Support |
|---|---|---|
| `.brush`, `.brushset`, `.brushlibrary` | read as they are, every setting kept; edited in the Brush Studio | not needed |
| `.abr` (Photoshop) | tips, textures and dynamics made into Menrva brushes | not yet |
| `.gbr`, `.vbr` (GIMP) | native tip import, including generated brush shape | no separate full GIMP engine |
| `.gih` (GIMP) | individual static tips remain available | optional bundled Krita-style animated pipe for admitted one-dimensional incremental, random or pressure-selected files; other files retain native static fallback |
| `.kpp`, `.bundle` (Krita) | made into Menrva brushes | bundled **Krita tools** plugin: supported brush engines and its own studio; not exact parity for all Krita presets |
| `.myb` (MyPaint) | strict admitted standalone JSON source | bundled Krita tools plugin required; no guessed ordinary fallback |
| `.sut`, `.sutg` (Clip Studio Paint) | made into Menrva brushes; textures it keeps encrypted come in as their previews | not yet |
| A picture (`.png`, `.jpg`) of ibisPaint brush QR codes, through **Add from File** | compatible code settings can be converted into native brushes; codes do not contain arbitrary image assets | bundled **ibis brushes** engine and its own studio for admitted QR settings; unavailable assets cannot be reconstructed |

<sub>A brush made from another app's file keeps its look as closely as Menrva's engine allows; a plugin engine draws it the way that app does. Plugins are off until you turn them on in Actions › Plugins.</sub>

<br>

## Layers and colour

<table>
<tr>
<td width="50%"><img src="docs/images/layers.jpg" alt="The Layers panel over Dusk: seven layers, each with its thumbnail (stars, pines, the near and far hills, the sun, its glow and the sky), their blend mode letters and visibility boxes, and the background colour"><br><sub>Layers with blend modes, opacity, alpha lock, clipping masks, masks and groups. Layers past what the GPU holds are kept compressed, so artworks with hundreds of layers open and paint smoothly.</sub></td>
<td width="50%"><img src="docs/images/colour.jpg" alt="The Colors panel on its Disc tab: a hue ring around a saturation and brightness disc, the current and previous colours, and the Classic, Harmony, Value and Palettes tabs"><br><sub>Colour: disc, classic, harmony, value (with hex) and palettes.</sub></td>
</tr>
</table>

<br>

## Adjustments and transform

<table>
<tr>
<td width="50%"><img src="docs/images/adjust.jpg" alt="Hue, Saturation, Brightness on Dusk's sky: the hue moved to 40 percent turns the sky blue at the top and pink at the horizon, with the Hue, Saturation and Brightness sliders below"><br><sub>Hue, saturation, brightness on the sky layer, live. Also colour balance, curves, gradient map, blurs, noise, sharpen, bloom, glitch, halftone, chromatic aberration, liquify and clone, on the layer or painted on.</sub></td>
<td width="50%"><img src="docs/images/transform.jpg" alt="Transform in Warp on the sun layer: a mesh with corner handles over the sun, and the toolbar with Freeform, Uniform, Distort and Warp, then Advanced Mesh, Flip Horizontal, Flip Vertical, Rotate 45, Fit to Canvas, Bilinear and Reset"><br><sub>Transform: freeform, uniform, distort and warp, with snapping. Selection: automatic, freehand, rectangle and ellipse, with feather.</sub></td>
</tr>
</table>

<br>

## Actions

<p align="center">
  <img src="docs/images/actions.jpg" alt="The Actions panel on its Canvas tab over Dusk: Crop and Resize, the Animation Assist, Page Assist, Drawing Guide and Reference switches, Edit Drawing Guide, Flip horizontal, Flip vertical and Canvas information, under the Add, Canvas, Share, Video, Prefs and Help tabs" width="100%">
  <br>
  <sub>Actions: add files, photos and text; the canvas, its guides and assists; share as PNG, JPEG, PSD, PDF, TIFF, GIF or MP4; a time-lapse of every artwork; preferences and gesture controls.</sub>
</p>

<br>

## Planned features

Menrva is in beta, on Android tablets, on the desktop (Windows and Linux) and on the iPad.

| Area | Status |
|---|---|
| Canvas: the top bar, the sidebar (size, opacity, modify, undo, redo), full screen, gestures (pinch, rotate, quick fit, two- and three-finger taps, scrub to clear) | ✅ |
| Brush engine: shape and grain sources, stroke path, stabilization, taper, rendering and glazes, wet mix, colour dynamics, pen pressure and tilt; the library and the Brush Studio | ✅ |
| Layers: blend modes, opacity, alpha lock, clipping masks, masks, groups, merge, the reference layer; large artworks kept compressed off the GPU | ✅ |
| Colour: disc, classic, harmony, value and palettes; history; eyedropper; filling by dragging the colour onto the canvas | ✅ |
| Adjustments, each with its toolbar, on the layer or painted on | ✅ |
| Selection (automatic, freehand, shapes, feather) and transform (freeform, uniform, distort, warp, snapping) | ✅ |
| Shapes that snap clean, drawing guides and drawing assist (2D, isometric, perspective, symmetry), text | ✅ |
| Animation and page assists, the reference window | ✅ |
| Gallery: stacks, presets, file import, share, animation and time-lapse; destination-bound multi-file import, explicit model-companion grouping and bounded native-history backup | 🚧 working native workflows; further search and exchange work |
| 3D painting: actual OBJ/USDZ models, texture sets, projected paint and flat UV tools, PBR texture channels, lights/environments, selected-set albedo study, exact odd-size mip handling and sampled UV diagnostic | 🚧 working native workflows; further color, export and material fidelity work |
| Desktop: Windows and Linux, opt-in native workspaces, keyboard and pen interface, installer, AppImage and .deb; optional macOS release build | 🚧 beta · native Linux software-Vulkan regression and package checks; platform input/installer proof still needed |
| iPad: the same app in SwiftUI over the shared engine, with the Apple Pencil's hover, squeeze and barrel roll; an unsigned .ipa to sideload | 🚧 beta |
| Plugins: `.procraft-plugin` files you import in Actions › Plugins, each off until you turn it on and gone without a trace when you turn it off. Filters (a few lines of WGSL, under Adjustments) and sandboxed WebAssembly that changes how the app behaves, such as Interface, Touch offset and ColorDrop tools. How to write one: [docs/plugins.md](docs/plugins.md) | ✅ |
| More for plugins: buttons that change the artwork (asking permission first), panels of their own, the colour picker drawn their way, kinds of artwork and of layer of their own, such as Vector layers | ✅ |
| Brush engines in plugins: supported Krita/MyPaint material and GIMP animated pipe imports, ibis QR engine with its own studio | 🚧 native supported subsets; unsupported resources, parameters and full foreign-app parity remain explicit limitations |
| Reference pictures on the canvas and round it, never part of the artwork, with Krita's sets of them (`.krf`): the Krita tools plugin (on the iPad they show, without its pickers yet) | ✅ |
| Phones: Menrva Mini, independent Android phone flavor and native iPhone compact layout; iPhone device/simulator qualification pending | 🚧 |

<sub>✅ works today · 🚧 in progress · ⬜ not started · 🚫 not planned</sub>

<br>

## Installing on an iPad

Menrva uses the new installed identity `hex.vncvltvred.menrva`; Menrva Mini uses `hex.vncvltvred.menrva.mini`. They are separate installations from the old applications. Export the original artwork/brushes/palettes and retain the old installation until transfers are verified. See [iOS identity migration](docs/ios-identity-migration.md) and [Android identity migration](docs/android-identity-migration.md). The distinct iPhone build uses the same shared engine and a native compact UI; its simulator/device qualification is pending, not guaranteed by the Linux desktop tests.

Apps don't install on an iPad straight from the web, so the iPad app (`menrva-<version>-ipados-unsigned.ipa` from [Releases](https://github.com/vncvltvred/procraft-munsell/releases)) goes on with a sideloading tool, which signs it with your own Apple ID:

* **AltStore** (with a Windows PC or a Mac): install AltServer on the computer and, through it, AltStore on the iPad, then in AltStore's My Apps tap **+** and pick the .ipa.
* **SideStore** (no computer once it is set up): install it as its own guide says, then in its My Apps tap **+** and pick the .ipa.
* **Sideloadly** (Windows or Mac): plug the iPad in, drop the .ipa on Sideloadly, enter your Apple ID and press Start.

The first time, iPadOS asks you to trust your Apple ID (Settings › General › VPN & Device Management) and, from iPadOS 16, to turn on Developer Mode (Settings › Privacy & Security). With a free Apple ID an app signed this way runs for 7 days before it must be refreshed (AltStore and SideStore do that by themselves while the computer or the app is reachable), and only 3 such apps can be installed at once.

<br>

## Installing on NixOS

The checked-in pin still references an exact historical upstream package until a Menrva release is published and pinned. The updater verifies both architecture checksums, and the old package attribute remains a compatibility alias.

The AppImage and the `.deb` look for their libraries where NixOS doesn't keep them, so this repository is also a flake, for x86_64 and aarch64, which packages the latest release with all it needs (flakes turned on: `experimental-features = nix-command flakes`):

* **Run it**: `nix run github:vncvltvred/procraft-munsell`
* **Add it to your configuration**: `menrva.url = "github:vncvltvred/procraft-munsell";` among your flake's inputs, then `nixpkgs.overlays = [ menrva.overlays.default ];` and `environment.systemPackages = [ pkgs.menrva ];`
* Or run the AppImage with nixpkgs' `appimage-run`: `appimage-run menrva-<version>-linux-x86_64.AppImage`

Public pushed release tags in the existing GitHub latest channel (including non-nightly beta/RC releases under the current release policy) also build a matching architecture-specific `.AppImage.zsync` beside the AppImage. The embedded locator targets the repository that built it, not a hardcoded upstream. The build verifies that locator in the final native runtime and checks the companion's exact filename, length and digest. External compatible AppImage update tools can use the companion for delta updates after release publication. Manual, nightly and nonpublic builds do not advertise this channel. No updater runs from Menrva, and the companion is not an application or a signature.

<br>

## Building Instructions
*One Gradle command builds the whole app: it compiles the Rust engine with [cargo-ndk](https://github.com/bbqsrc/cargo-ndk) and generates the Kotlin bindings.*

* Clone this repository
* Make sure you have at least 6 GB of free disk space
* enter `android` and run `./gradlew assembleFullRelease -Pprocraft.abis=arm64-v8a` (`assembleMiniRelease` for Menrva Mini), or open that folder in Android Studio and press Run.
* the desktop app: `cargo run --release -p menrva-desktop` from the repository's root; its installer and packages with `packaging/windows/package.ps1` (WiX v5) and `packaging/linux/package.sh` (nfpm, appimagetool).
  The desktop Colors panel also includes the [Munsell colour atlas](docs/munsell-colour-atlas.md), with all 40 hue leaves, a neutral axis and gamut-aware HEX inspection.
* the iPad app, on a Mac with Xcode and XcodeGen: `ios/build-ipa.sh --edition ipad` makes its unsigned .ipa. For iPhone, `ios/build-ipa.sh --edition mini` produces a separate Menrva Mini .ipa; `ios/test-mini.sh` qualifies the hosted and UI tests on a supported iPhone simulator. See [Mini plugin integration](docs/plugins/mini-ios.md).

Build time dependencies:

<details>
  <summary>required tools</summary>

  ```
      rustup, with the aarch64-linux-android and x86_64-linux-android targets
      cargo install cargo-ndk --version "^4" --locked
      Android SDK (API 37) and NDK 29.0.14206865
      JDK 17 or newer
  ```
</details>

`cargo test --workspace` runs the engine's and the renderer's tests on the desktop.

| Path | What |
|---|---|
| `crates/engine` | document, brushes, stroke geometry, canvas view (no GPU) |
| `crates/gpu` | wgpu renderer: layers, strokes, compositing, display |
| `crates/core` | what both apps share above the renderer: the canvas session, every touch and gesture, the tools' state (adjustments, transform, selection, crop, Recolor) and which of them a button ends, the gallery, presets, gradients, time-lapse, the brush library's files, the layer menu, exports and their file names, and keyboard shortcuts; with the Android app's UniFFI bindings |
| `android` | the Android app (Gradle) |
| `desktop` | the desktop app (egui) for Windows and Linux |
| `ios` | the iPad app (SwiftUI over `crates/core`) |
| `packaging` | the desktop app's Windows installer and Linux packages, as the release workflow builds them |

The original platform table is a beta roadmap, not a cross-platform test
certificate. The fork's selected native tests run on a software Vulkan Linux
device. Windows/macOS package build checks and Android/Pocket/iPad shared-core
source changes are distinct from installed-device, tablet/pen, accessibility,
and actual platform UI verification. See
[release workflow](docs/release-workflow.md) and
[supplemental research](docs/supplemental-research.md).

## Translations

Pass new app labels, accessibility text, and notices through `tr`. Use a full message
with numbered placeholders for values that may move in another language. Keep saved
keys, brush settings, and artwork names out of the lookup.

Run `python tools/check_i18n.py --catalog` to list the English messages. The
App translations are in `crates/core/src/i18n/`. Edit the second string in each
pair and keep its placeholders. Register new language catalogs
in `crates/core/src/i18n.rs` using language tags such as `pt-BR`. Missing entries
use the parent language or English.
The app follows the system language unless one is picked under Help › Advanced
settings › Language (System is the default). On Android the pick is the app's own
language, the same as Settings › Apps › Menrva › Language from Android 13 (AppCompat
keeps it before); the tablet and Pocket interfaces share it. The desktop keeps it in
its settings file. The iPad uses iOS's own language setting for the app, in the
Settings app. Set `PROCRAFT_LANGUAGE` to start the desktop app in a language for one
run.

Android generates its localized widget strings from `android/app/build.gradle.kts`.
`ios/localize.sh` generates the system Settings, bundle, and widget strings for
iPad. The pull request check flags new hardcoded text in app and plugin sources
and checks the catalogs' placeholders. A message no catalog has yet shows in English;
`python tools/check_i18n.py --catalog --complete` lists each one a catalog lacks.

Put plugin translations in the manifest's `locales` object, keyed by language tag
and then by English message. Manifest labels and descriptions use their text as keys.
The packaging scripts put these translations in `assets/procraft-locales.json`.
Version 2 plugins can mark labels, choices, and notices with a local `message!` macro.
For text with values, call `ui.translate` with the source message and its numbered values.
Version 1 plugins use `kit::message!` and declare interface 24 or later when passing values.

<br>

## License

[MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE), at your option.

- **Third-party material:** the Inter font, Lucide icons and the light panoramas the app bundles,
  and the libraries it's built with, are listed in [NOTICE](NOTICE).
- **Every asset**, with its author, source and licence, is in [ATTRIBUTION.md](ATTRIBUTION.md).
- **Icons** drawn using vector outlines ([`tools/icons/draw_icons.py`](tools/icons/draw_icons.py),
  to the [style guide](docs/icons/STYLE_GUIDE.md)).
- **The demo painting**, *Dusk*, is our own, made in the app.

<br>

## Misc info for myself

Try to use [semantic commit](https://kapeli.com/cheat_sheets/Semantic_Commits.docset/Contents/Resources/Documents/index)
messages. Use `feat:` / `fix:` / `chore:` / `docs:` / etc.
