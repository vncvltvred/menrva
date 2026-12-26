# ProCraft supplemental research and implementation roadmap

Research date: 25 December 2026. This is a source-grounded technical
roadmap, not a list of already shipped features. Existing implementation,
native-tested work under qualification, and proposed changes are distinct.
Technical models have to demonstrate real application ownership and
behavior; a new label, swatch, or static thumbnail is not sufficient.

## 1. Painting and physical-material models

The native owner already retains independent pigment/binder stock, exact mobile
and fixed quantities, an immutable 81-band spectral palette, and age cohorts
with explicit modeled oxidative time. Actual continuous brush bundle geometry,
signed finite directional transport and stationary leveling have native
qualification. These are reduced virtual models, not a continuum liquid
solver, experimentally calibrated pigment kinetics, or a model of every
painting medium.

| Priority | Supplement | Scientific and implementation boundary | Native qualification |
|---|---|---|---|
| P0 | Paper and tooth contact | Freeze the actual native paper tile, declared controls and pen-down source. Modulate existing contact once; do not infer absorption or fiber orientation from height. Keep finite stock, paint age, and its exact private raw planes under the existing material owner. | Native actual paper and projected pen, dark/light controlled contact, stale source refusal, exact conserved five-channel stock, unchanged default. |
| P0 | Larger material canvases | Replace seven dense full raw GPU planes with immutable aligned canonical tiles, retaining exact visible output and a private swap, then consider transactional regional visible upload. A lossless native sparse tile index is separate from format interchange. | Exact material/pixel parity at tile boundaries; actual save/reopen, GPU-fault rollback and history. Measure peak memory and per-stroke latency on 1K, 2K and 4K; refuse unsupported devices or work. |
| P1 | Independent finite substrate reservoir | An explicitly declared absorption/capacity map can retain part of *newly deposited binder*, separately from surface paint. No old pigment identity or network can be inferred from a photograph; absorbed material has its own custody and future chemistry. | Every introduced binder unit appears on surface, retained support, or exact returned brush. Support capacity and actual distinct age persist across save/time/undo, old paint unchanged. |
| P1 | Yield and reversible rheology | Separate directional motion, a declared yield gate, shear response, and reversible structure recovery from irreversible oxidative network. Keep the current old finite flow path exact when disabled; do not call virtual response a measured viscosity. | Distinct same-load motion/threshold experiments, actual retained age and per-channel conservation; stale or missing state refuses. |
| P2 | Spatial brush pickup and stratigraphy | Preserve cohorts in independently finite brush contact regions and expose older/drier surfaces only by explicit retained strata. Do not clone a complete model film on ordinary pickup or erase its fixed network. | Same-path overlap, no same-dab borrowing, actual age-labeled redeposition, fixed network and destination room retained. |
| P2 | Native watercolor and ink models | Separate water/solvent and pigment delivery, adsorption, wicking, deposition, diffusion and evaporation from oil. Water media are not an oil preset with a renamed binder. | Closed finite inventory, actual region-specific deposited pigment and evaporated solvent, no unexplained saturation loss; optical display separate. |
| P3 | More complete oxidative and structural models | Shared oxygen only where true local layer exposure/geometry is retained, separate moisture conditioning and volatile inventory, bounded capillary leveling; cracks/sag or aging are opt-in studies until a validated retained structure owner exists. | Irreversible network, physically appropriate mass/boundary receipts, time-step/refinement comparisons and independent undo; no spontaneous artwork damage. |

Primary research: [Curtis et al., Computer-Generated Watercolor (1997)](https://grail.cs.washington.edu/wp-content/uploads/2015/08/curtis-1997-cgw.pdf);
[Baxter et al., IMPaSTo (2004)](https://gamma-web.iacs.umd.edu/IMPASTO/);
[WetBrush research](https://wanghmin.github.io/publication/chen-2015-wgb/);
[Thomson, Oxygen Starvation in Paint and Other Films](https://www.nationalgallery.org.uk/media/15858/thomson1978.pdf);
[DePolo et al., drying oil oxidation and polymerization (2024)](https://doi.org/10.1021/acs.macromol.4c01164);
[Modugno et al., humidity and oil paint (2019)](https://doi.org/10.1038/s41598-019-41893-9);
[Ranquet et al., Old Masters' paint rheology (2023)](https://doi.org/10.1038/s41467-023-36859-5).
These papers justify distinctions between physical mechanisms, not numeric
parameter calibration for the current virtual recipes.

## 2. Native brush, media and artist tooling

Existing native shape, grain, stabilization, pressure/tilt, color dynamics,
scattering and wet-mix settings are already present. Existing ordinary brush
studio, editable resources and 100 oil study designs should be extended through
the actual brush owner, not replaced with a second static catalogue.

- **Procedural tip workshop:** independently editable original angular nib,
  bristle comb and folded tip geometries, native supersampled mask, explicit
  shape draft and apply. No implicit replacement of old resource/brush identity.
- **Brush conformance lab:** same deterministic actual stroke with controllable
  pressure ramp, direction, speed, event cadence, tilt, rotation and spacing;
  compare native rendered and stored marks rather than a separate fake brush.
- **GIH interoperability:** actual admitted ordered image-pipe elements and
  compatible explicit selection semantics (incremental/random/pressure),
  retaining source bytes and separate unchanged static fallback. Preserve
  unrelated proprietary formats' honest limitations.
- **MyPaint:** only named and strictly validated standalone source through the
  existing plugin engine. No unverified fallback to a guessed generic brush.
- **Other generated or color brushes:** inspect VBR native numeric parameters,
  explicit colored source versus alpha-only mask, and unsupported resources.
  A fidelity report and bounded user-replaceable resource is preferable to
  claiming identical brush behavior without actual proof.
- **Personal resource management:** existing native 10 factory workspace
  layouts, custom layout book, brush search and stable oil catalogue are
  foundations. Extend documented resource provenance, meaningful grouping,
  import selection and controlled shortcuts rather than a duplicate UI.

Primary interoperability references: [GIMP GIH](https://developer.gimp.org/core/standards/gih/),
[GBR](https://developer.gimp.org/core/standards/gbr/),
[VBR](https://developer.gimp.org/core/standards/vbr/),
[Krita resource management](https://docs.krita.org/en/reference_manual/resource_management.html),
[Krita workspace documentation](https://docs.krita.org/en/reference_manual/resource_management/resource_workspace.html),
[Krita animated tips](https://docs.krita.org/en/tutorials/krita-brush-tips/animated_brushes.html).

## 3. Scientific color, document and three-dimensional material

Keep physical reference notation, measured or authored spectral coefficients,
viewing hypotheses, document color coordinates and actual native RGB preview
separate.

- **Exact imported profiles:** admit explicitly supported RGB matrix/TRC ICC
  source bytes in ordinary PNG import, preserve document-scoped identity,
  alpha and original encoded value semantics. Unprofiled legacy imports
  retain their existing route; unsupported, malformed, HDR or high-depth
  profiles must not be advertised as exact. Test a tagged and identical
  untagged file, native save/open, changed primaries and re-export.
- **Color studies as actual workflow:** explicit native scientific-region RGB
  or nearest existing Munsell palette, stamped immutable source and alpha
  policy; no pigment inference. Preserve exact 81-band integration and source
  palette identity independently; new analytical optical and material work
  must not modify the current paint owner merely by opening a study.
- **Model albedo:** actual unlit selected texture owner independent of lights
  and camera; refuse roughness/metal data as ordinary color. Future material
  control should preserve the distinct scalar owner, normal vector and
  linear vs encoded color arithmetic.
- **Odd-sized texture mipmaps:** use area-correct coverage of all actual
  source pixels and matching dirty-region propagation. Do not drop the last
  row or column; retain legacy even-level arithmetic until a separately
  qualified transfer-function change.
- **UV diagnostics and seams:** report native selected-set triangle/coverage
  statistics with explicit sampling limits, overlap/repeat/degenerate counts,
  and no unsupported UV tile inference. Current limited actual seam bleed
  is real; configurable export padding and island-aware filtering are new
  functionality rather than replacement of an absent renderer.
- **3D color/PBR:** exact sRGB transfer on base-color RGB and linear scalar
  channels from the declared standard. Lighting and material interpretation
  are independent; qualifier relative authored lights vs physical units.
  Normal/occlusion/tangent/alpha must remain typed channels. GLB/OBJ/USDZ
  export and future GLB import need strict material-channel and texture
  pack/unpack proof. True 3D oil material custody is a larger separate owner
  involving model texture space, seams, profile and package persistence; the
  existing UI must refuse creating unsupported live-oil stores.

Primary sources: [W3C PNG specification, third edition](https://www.w3.org/TR/png-3/),
[ICC specifications](https://www.color.org/specification/ICC.1-2022-05.pdf),
[Khronos glTF 2.0](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html),
[OpenUSD Preview Surface](https://openusd.org/release/spec_usdpreviewsurface.html),
[Purnomo et al., Seamless Texture Atlases](https://www.cs.jhu.edu/~graphics/papers/Purnomo04.pdf),
[Manson and Schaefer, Parameterization-Aware MIP-Mapping](https://josiahmanson.com/research/param_aware_mip/),
[CIE standard illuminant D65](https://doi.org/10.25039/CIE.DS.hjfjmt59),
[CIE 1931 matching functions](https://doi.org/10.25039/CIE.DS.xvudnb9b).
No standards reference table or research artwork is bundled by merely citing it.

## 4. Gallery, portable projects and file exchange

- **Gallery import routing:** each queued operation owns its actual target
  stack. A model with explicitly chosen companion files is one project; other
  images and layered documents stay distinct. Ambiguity must request an
  explicit choice rather than discarding other sources.
- **Native project backup:** a separate portable archive of an admitted saved
  native project can retain current exact layer IDs, pixels, private material,
  active history and source metadata. Compatibility packages intentionally
  omit private fields. Before exporting one, disclose the material loss.
  Native backup must refuse unknown/unvalidated owners, path collisions,
  modified source state, unsupported time-lapse/crop/plugin data and an
  existing target. Exact schema/hash/size and typed native restore are
  required before publication, not just a successful ZIP extraction.
- **OpenRaster:** a future distinct open exchange format for supported
  layered raster/group/operator/offset/opacity semantics, not an exact backup.
  Native material, unsupported blend/vector/plugin or history data loss
  requires explicit disclosure. Canonical bounded ZIP/XML/PNG, no path
  traversal, duplicate component IDs or unbounded decode.
- **Gallery find/sort:** preserve actual folder, item ID, stack order, multi-
  selection and drag semantics. Search/sort is a view, not an implicit
  mutation. Existing native animation and time-lapse export can receive real
  editable frame import and explicit timeline markers only if the owners
  retain timing and save/restore behavior.

Primary exchange sources: [OpenRaster layer stack](https://www.openraster.org/baseline/layer-stack-spec.html),
[OpenRaster file layout](https://www.openraster.org/baseline/file-layout-spec.html),
[OpenRaster baseline intent](https://www.openraster.org/baseline/baseline.html).

## 5. Platform, accessibility and release truth

Native Linux/Windows/macOS package identity and safe menu/file associations
should be separately tested from installation and graphical operation. Keep
existing user default handlers, exact file argument quoting, atomic
registration, complete license notices, and explicit tag identity. Real
hardware input, platform runtime permissions, signing, mobile app lifecycle,
accessibility tree and device tests are separately required before calling
beta complete.

Mobile Full, Pocket and iPad share Rust, but sharing a core is not the same
as having reachable interface controls. A bounded shared gradient row can
preserve actual interpolation choices and profile semantics in every native
preview. Retained material and recovery status should be visible without
claiming an unavailable mobile painting mode. A refused material/history
restore must not silently present the remaining visible image as fully
editable chemistry.

For accessibility, the existing command palette and customizable workspace
are useful starting points. The real UI still needs validated keyboard
navigation/focus, semantic names and state, visible selection and non-color
indicators, touch hit areas/keyboard alternatives, and actual assistive
technology proof on the supported platforms. These are improvements with
specific measurable gates, not a formal WCAG or accessibility certification.

Sources: [Freedesktop Desktop Entry Specification](https://specifications.freedesktop.org/desktop-entry-spec/latest/),
[Freedesktop Shared MIME-info](https://specifications.freedesktop.org/shared-mime-info-spec/latest/),
[Microsoft Open With](https://learn.microsoft.com/en-us/windows/win32/shell/how-to-include-an-application-in-the-open-with-dialog-box),
[WCAG 2.2](https://www.w3.org/TR/WCAG22/),
[AccessKit](https://accesskit.dev/).

## Implementation and qualification discipline

Priority is a small actual feature slice with exact source ownership,
reversible edits, strict input bounds and a negative control that would fail
if the feature were a screenshot or a no-op. Separate measurable fidelity,
CPU kernel timing, GPU readback time and whole-app latency. Use actual typed
native save/history and source identity tests, including independent pure
oracles and native UI interaction where appropriate. Never silently change
ordinary artistic behavior to advertise more physics or mark a feature
complete merely because an underlying algorithm exists.

The expanded README can distinguish existing native features, verified new
increments, and separately scheduled limits/device tests. Keep concrete
research-derived proposals tied to a real feature owner and preserve
the artist's ability to opt in, leave a mode, or continue an old document.
