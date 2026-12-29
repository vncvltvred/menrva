# Synthetic native pen input and editable history contract

Run the window-independent report/press-ticket test:

```sh
cd experiments/gpui-port
cargo test --test pen_history_contract -- --test-threads=1
```

It supplies generated WinTab-shaped reports, not a real system driver or
physical tablet. It checks measured pressure, inclination, barrel-roll and
event-clock bits; zero pressure and promoted mouse refusal; wrong device
kind; pen-to-eraser transition cancellation; and stale press tickets on a
reused physical slot. The source advertises neither native device
qualification nor native OS capture/hardware time through this fixture.

## Explicit real editable GPU gate

The second test requires both the core-adapter and native-viewport features
and a qualified actual headless GPU backend. Run it explicitly:

```sh
cargo test --features core-adapter,native-viewport --test pen_history_contract editable_gpu::editable_pen_pressure_tilt_eraser_and_one_undo_per_press -- --ignored --exact --test-threads=1
```

The feature must supply its actual optional Menrva GPU dependency. Use the
experiment's resolved/qualified dependency graph and platform toolchain.
Add `--locked` once the separate experiment lockfile is qualified. The
test fails if device creation or an editable core canvas fails; it never
returns success without an actual GPU. This is not the export/preview
`prepare_offscreen` path: that selects picture-only canvas behavior.
The test uses `Gpu::headless` and the actual editable desktop shared-core
entry points `CanvasSession::use_gpu`, `show_in` and `fit_view`.
There is no native window, GPUI texture import, or presentation driver.

- Two independent real shared-core sessions receive the same generated
  asymmetric synthetic image and configured paint/erase brushes. One is
  driven through the actual NativeInput → CaptureRouter → CanvasInputOwner
  path; the other receives independently calculated literal PenSample
  coordinates, pressure, inclination, orientation, roll and milliseconds
  directly through the actual CanvasSession touch methods. A recording
  action host certifies full batch delivery only, not completed native UI
  effects. Actual core action batches and sample bits are compared.
- The image has two distinct opaque corner anchors and an otherwise clear
  canvas; this bounds the native layer PNG's dimensions without a crop
  oracle. Actual layer PNGs are saved after each admitted completed stroke
  and decoded through the public desktop image reader. Every asymmetric
  raw stored pixel must agree with the direct real-core reference. This is
  a native saved-layer oracle, not a visual GPU-composite screenshot.
- The test sets and rereads concrete brush controls, including fully
  pressure-linked size, controlled opacity/shaping, a tilt opacity response
  and configured paint/eraser diameters. Low and high measured force on
  nonoverlapping equal-length paths must have distinctly different alpha
  coverage. The known lean must visibly fade an equal-pressure upright
  counterpart, and the inverted stylus removes actual pixels without
  replacing the selected paint tool or altering the other three stroke
  bands. Roll transport is checked exactly, but this round fixture's input
  style does not activate barrel-roll rotation, so rendered roll is not
  asserted.
- Promoted mouse, wrong device/kind, a separately identified finger during
  the pen contact, reusing a physical slot, stale release, explicit contact
  cancellation and session-retirement cancellation are exercised. The
  direct core supplies the reference palm/gesture output. A cancelled
  press may neither publish a pixel change nor manufacture an extra
  artwork history item. Both sessions must be quiescent before saving,
  rather than using save to force an unfinished stroke closed.
- There are five completed physical-report presses. Test every previous
  and next actual saved pixel state through real core undo/redo, including
  the all-undone and all-redone endpoints. No empty extra history item is
  acceptable. Reopen the actual last-saved artwork with an editable GPU
  canvas, assert original layer identity and saved pixels, then verify
  the last physical stroke's persisted undo and redo pixels again. Check
  actual GPU error reporting and release only the test-owned canvases.

Fixtures are tiny and exclusively scratch-owned; no user document, user
preferences, external artwork, plugin, physical pen, OS raw handle or real
presentation is used. A successful pure test or metadata-only interface
check is not a real-core/GPU test result. Keep the actual GPU gate outstanding
until it runs successfully on a qualified editable backend.
