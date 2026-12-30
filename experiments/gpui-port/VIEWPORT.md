# Viewport bridge contract

This increment adds the independent `viewport` library. Its producer and
presentation gate can be tested without compiling GPUI or opening a window.
The shell still says that no canvas is attached. No native painting is
implemented or implied by these tests.

## Ownership and coordinates

The window must keep the existing `Arc<menrva_core::CanvasSession>`, never a
second document or a separate zoom/rotation model. A `FrameRequest<S>` holds
the same session Arc until the one outstanding producer job is complete.
`Viewport<S, F>` accepts exactly one current-generation presentation lease and
one in-flight job. Repeated redraws coalesce. Frame tickets identify the
controller, configuration generation and serial, so completions from replaced
documents, another window, resized or hidden views, and lost devices cannot
replace the current presentation.

The GPUI view must obtain the actual clipped canvas widget's layout bounds in
logical window points, not the entire application window and not the proposed
panel size. Construct `Geometry` with those bounds, display scale, the engine
device's actual pixel-edge limit, and a per-target byte limit. Invalid geometry
remains hidden rather than rendering lower quality. Conversion is performed
once from logical points to local target pixels, with half-open bounds for new
presses. Captured contacts retain their outside coordinates. The shared
`PenSample` and `view_gesture` APIs already accept window-pixel positions.
The core performs the document-space mapping; an extra frontend inverse zoom
or rotation would be wrong. The input host must flush old mapped samples and
release or cancel its contact capture before replacing geometry, as the existing
desktop path does on resize and scale changes.

## Connect the producer, not a duplicate renderer

The reference producer should use the host APIs in
[`crates/core/src/host.rs`](../../crates/core/src/host.rs) and
[`crates/core/src/lib.rs`](../../crates/core/src/lib.rs):

1. Initialize the real session with the chosen Menrva `Gpu` on a worker; the
   existing `CanvasSession::use_gpu` only inserts a device when none exists.
   A GPUI device or texture is not automatically compatible. Never bind a
   second surface to GPUI's native window.
2. Set `set_display_scale` to the measured display density and `show_in` to
   the first admitted target extent, then `resize_window` on extent changes.
   Sidebars outside the widget should not also be counted as fit/room insets.
   `fit_view` is a user action or a defined fitting policy, not an unconditional
   per-frame call that would reset the core view.
3. Allocate the exact-sized target on the session's device with
   `RENDER_ATTACHMENT` plus the route's required usages. Initially qualify a
   four-byte sRGB target with opaque alpha (RGBA or BGRA). Invoke
   `CanvasSession::draw(&view, format, (width, height), Profile::Srgb, started)`
   and retain its returned deadline and `wants_frame` signal. Keep GPU waits
   away from the GPUI main thread.
4. Check that `frames_drawn()` advanced, rather than interpreting the returned
   `Option<Duration>` as a successful frame: `draw` may return early when
   holding frames. A changed CPU frame counter is not GPU execution proof.
   Observe the producer fence, validate rendering and device-loss status.
   In particular `Gpu::sent`/`finished` observe queue completion, not the
   correctness of pixels. The renderer's stricter internal
   `read_rendered_texture` proves a render and first copy in one encoder;
   plain `read_texture` and an advancing counter do not provide that
   same proof. Require an explicit valid-render receipt before claiming parity.
5. Report the exact `ReadyFrame` ticket, extent, presentation metadata and
   an owned, ready resource lease. On failure call `fail` only once the job
   really stopped. A new geometry, session or device invalidates presentation;
   it does not authorize freeing an outstanding job or commands that already
   reference the resource.
6. On the UI thread accept the current completion and request a GPUI redraw.
   The presentation payload must be retained by the UI backend until the
   **consumer GPU completion**, not merely until the next render callback or
   `Viewport::presented` replacement. The device owner limits target/staging
   resources beyond the controller's one-job/one-presentation CPU bound.
   Quitting must drain or cancel consumers and producers before destroying
   native resources. `release_canvas` is terminal for a saved, closed session,
   not a generic device switch; don't call it to recover unsaved work.

## Two distinct transport routes

**Staged reference:** A headless Menrva device can render without a shared
native GPUI GPU. Read back the target (the public `menrva_gpu::read_texture`
returns tightly packed rows from the top). Validate byte count and declared
channel order, swizzle RGBA/BGRA deliberately if required, and transfer an owned
CPU frame. GPUI 0.3.0's
[tagged image-source implementation](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui/src/elements/img.rs)
accepts an `Arc<RenderImage>`; `img(...)` paints using `paint_image`.
That is a reference transport with a fresh atlas upload, not zero-copy
native texture sharing. Measure copy traffic and latency; 4K RGBA alone is
about 33.2 MB per frame before padding, transfer copies, and GPU upload.
Never label raw `Canvas::read_composite` bytes as display sRGB: those are
premultiplied document composite pixels and omit the host's display
transforms, surround, selection, and view effects.

**Native transport:** `Route::NativeInterop` is an explicit contract for a
future qualified adapter, not a working GPUI API. A producer texture must
either be created on the exact device/queue exposed by the compositor or
imported through a backend-supported resource and synchronization protocol.
Inspect the pinned backend's device, queue, texture format, import and
consumer-fence APIs per operating system. If a safe public native import is
absent, a minimal maintained backend extension or another presentation
architecture must be qualified, rather than coercing incompatible handles.
An ordinary image element does not establish shared device identity.

Both routes must agree on clip geometry, top-to-bottom orientation, channel
order, color space, alpha mode, and producer/consumer ownership. Changing any
of them invalidates a presentation. Additional work must separately qualify
sRGB/P3 and color-managed targets on supported displays, pen input, device
loss recovery, correct clipping, and performance.

## Verification

The library is deliberately standard-library-only:

```sh
rustc --edition 2024 --test experiments/gpui-port/src/lib.rs -o /tmp/menrva-viewport-tests
/tmp/menrva-viewport-tests
```

The tests exercise fractional DPI and half-open hit bounds, captured outside
coordinates, rejected zero and excessive extents, resize/session/window
generation isolation, duplicate completion rejection, hidden viewport/device
reset, metadata mismatch, redraw coalescing and counter exhaustion. They do
not prove the underlying GPU render, app integration or OS-specific input.
