# Native source fidelity and study tools

These features are deliberately separate from the legacy compatible artwork
package and the ordinary painting path. They use actual saved and selected
native owners; a study never commits material or a mark merely by opening it.

## Closed Gallery native backup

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

## Native Paper / Tooth into Wet Material

A separate opt-in uses the selected real native Paper tile, frozen at pen
down together with its scale, strength and tooth. The bounded height sample
modulates the actual contact footprint once; the same finite transported
stock and independent chronological cohort bookkeeping still apply. A
changed or unavailable source is refused. This is a virtual contact model,
not measured absorption, porosity, adhesion or pigment chemistry; leveling
remains independent. Grain-only visual rendering and ordinary painting do
not change. A 256 × 256 native paper map supplies the mip-filtered repeating
sample; transparent visual appearance is not used as a substitute for height.

## Brush Studio experiments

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

## Model texture fidelity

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

## Palette management

Palette cards in the native docked and floating desktop color panels expose
**Rename** in the existing overflow menu; both use the same inline native
name editor. Tapping a name remains a shortcut. Choosing Rename by itself
changes no saved palette, swatch, active palette or paint. The same explicit
menu route is authored in Full Android, Pocket and iPad color panels; actual
mobile/device builds remain independently unverified. This supplements the
existing response to upstream [#610](https://github.com/bearcraft-studios/procraft/issues/610).
