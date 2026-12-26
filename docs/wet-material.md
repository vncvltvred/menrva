# Wet Material

Wet Material is a separate native paint owner. It is not the original RGB
Live Oil Relief layer, and ordinary RGB pixels are never inverted into guessed
pigment identities or fresh wet paint.

## Use

1. Use a built-in sRGB canvas no larger than 1024 × 1024 pixels and an actually
   blank, ordinary, visible, unlocked paint layer. Only one oil material owner
   is admitted at a time. The initial edition refuses selections, symmetry,
   drawing assistance, transformations and other unsupported owners.
2. Open **Scientific Atelier → Wet Material**. Select an explicitly authored
   virtual pigment (warm earth, deep blue, lake red, pale light), a round, flat
   or fan deformable contact, and its finite per-stroke brush charge. Controls
   include binder share, mobility, viscosity, directional drag, leveling,
   pickup and deposit. The charge and quantities are virtual integer units,
   not paint milliliters, measured viscosity, or named physical formulations.
3. Choose **Activate / apply draft** and close the studio. The Wet badge on
   Paint indicates the active mode. Paint with the native pen/finger input and
   the size and opacity sliders. Current contact is capped at a 48-pixel
   nominal diameter; bounded complete strokes commit on lift. The source
   captures every admitted native dab at actual canvas resolution, using
   the compact stroke footprint with the necessary neighbor halo.
4. Overlap distinct wet strokes to pick up, move and redeposit actual stock.
   A zero-charge brush only moves or picks up existing mobile stock.
   Exiting Wet Material alone does not flatten the material.
5. To test setting, prepare an explicit model sample target in **Oil Curing**,
   return to **Wet Material**, and choose **Apply model setting target to
   current material layer**. That single edit transfers the newly due mobile
   quantity into the fixed pool, independently per channel. It does not
   rewet fixed material and repeating the same absolute target is a no-op.

The setting action uses the selected sample's model network fraction, not a
chemical history reconstructed from the painting. A separate explicitly selected [chronological material owner](spectral-chronological-material.md)
retains actual modeled age cohorts; it does not reconstruct this older material's history. No wall-clock
timer mutates a project merely by sitting open or reopening.

## Material and display

Every cell contains four caller-known virtual pigment stocks and a binder
stock, with separate mobile and fixed quantities for all five. Each accepted
transport pulse conserves the exact integer quantities across the local
material and brush. A stroke introduces one explicitly finite charge and
returns its remaining load on lift. Pickup cannot deposit the same newly
picked-up material in the corresponding pulse, and fixed stock is not mobile.
Closed borders, original receiver headroom and bounded work prevent silent
mass loss, saturation loss and same-pulse long-distance hops. Oversized or
stale strokes fail without partial publication.

The native visible layer derives its three illustrative optical bands from
the same four authored K/S profiles used by Pigment Lab. Thickness, bounded
directional relief and actual mobile fraction affect the display. The
three-band proxy is not full 81-band CIE spectral projection, measured
pigment, calibrated physical optics or solved three-dimensional fluid flow.
It is separate from the exact 81-band reference calculation in Pigment Lab and
the separately admitted [full-spectrum native material](spectral-chronological-material.md),
which deliberately admits actual colorimetric source tables before making an
sRGB preview. Raw stock is never modified to fit the display.

## Durable state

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

## Scientific context

The independent finite-volume and contact model takes methodological
inspiration from [DAB](https://gamma-web.iacs.umd.edu/DAB/),
[IMPaSTo](https://gamma-web.iacs.umd.edu/IMPASTO/),
[WetBrush](https://wanghmin.github.io/publication/chen-2015-wgb/) and
the oil-chemistry literature cited in [Oil material studies](oil-material-studies.md).
No source code, measured bristle coefficients or physical paint samples from
those systems are embedded.
