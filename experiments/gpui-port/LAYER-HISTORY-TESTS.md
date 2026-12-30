# Actual 2D layer and history contract

From the repository root, using the experiment's qualified toolchain,
dependency resolution and platform packages:

```sh
cd experiments/gpui-port
cargo test --features core-adapter --test layer_history_contract -- --test-threads=1
```

Three tests use small real unshown CanvasSessions, the actual public GPUI
Inspector and native document data. They do not ask for a window or a GPU.
The fourth test is additionally gated by the native-viewport feature and
explicitly requires a real editable offscreen GPU canvas for undo/redo. Run it as an additional required history qualification on a
machine with an admitted backend:

```sh
cargo test --features core-adapter,native-viewport --test layer_history_contract offscreen_real_history_undo_redo_round_trips_layer_stack_and_pixel_members -- --ignored --exact --test-threads=1
```

The explicit test uses the actual editable host path (Gpu::headless() and
CanvasSession::use_gpu/show_in/fit_view), not the export/preview-only
prepare_offscreen() API. It fails if actual canvas preparation fails; it never returns
early as a success when the backend is unavailable. Ordinary headless success
therefore leaves offscreen history **unqualified**, not passed. A
feature-disabled target is intentionally empty. Add `--locked` after the
experiment's independent lockfile is qualified.

## Real fixtures and assertions

Each test creates its own small synthetic straight-RGBA image with asymmetric
paint, partial alpha, transparent pixels and full nonzero bounds. The expected
six premultiplied pixels are independent literal values. Files are generated
only beneath an exclusive newly created scratch directory; the public
Menrva desktop image reader independently decodes the native layer PNGs.
The test verifies the base and actual duplicate raw pixels, and the new
empty layer's actual compact 1×1 transparent PNG.

- The real Inspector adds a paint layer, renames two different stable IDs to
  the same name, toggles visibility and lock, rejects rename while locked,
  unlocks and commits opacity. No mock LayerSource is used. An idle save must
  work after the committed opacity rather than leave an open slider edit.
  The test asserts actual top-first core stack order, current layer ID,
  projected metadata and exact pixel bytes after duplication and reorder,
  through the native save and reopen.
- Duplicate and drag reorder are expressly **host-owned** actions in the
  current typed inspector. Its direct request must be refused with
  HostRequired; this disposable test's caller explicitly invalidates the
  Inspector and invokes the actual shared-core duplicate/move methods. This
  is not a claim that the native GPUI host's corresponding actions exist.
- Draft cancel, busy execution, an invalidated duplicate request, a real
  outside core mutation between admission and execution, foreign inspector
  and row identity, invalid values and already-current pick are checked
  against real session metadata and revision; refusals cannot mutate the
  unrelated session or repeat a stale command.
- A fresh unshown pending-pixel document has no GPU-backed layer history.
  Actual no-op/invalid row actions preserve the layer revision, list and
  saved pixels. The inspector refuses Undo/Redo with NoHistory. Direct core
  unsupported history calls can advance an internal revision, so the
  assertion is unchanged document contents and prior save acknowledgment,
  not a stronger invented revision invariant.
- The explicit offscreen test records the real layer projections after
  six independently asserted meaningful actions: add, duplicate, reorder,
  visibility, lock and opacity. Undo/Redo remains a host-required route
  whenever history is available; the fixture invokes the actual core
  history methods after invalidating the Inspector, checks each exact
  previous/next stack projection, verifies no extra history step remains
  at either end, saves at the ends, checks removed layer files and exact
  surviving/restored pixels, and reopens the final real native artwork.

## Limits

No physical tablet, GPUI window, native drag gesture, host history handler,
GPU compositing result, user artwork or real user preference files are used.
The raw layer PNG oracle verifies storage and isolated layer pixels, not a
visible composite's color management or frame timing. The offscreen test
qualifies core history when actually run with a real backend; it is not a
proof of the app's undo/redo host route. Metadata-only source/compiler checks
and feature-off tests must never be represented as real core execution.
