# Native viewport reference transport

This path sends a display frame from Menrva to GPUI. It has one session, one job at a time and no per-stroke performance claim. The coordinator must enable the module and connect the shell before the window can show it. The supported egui application stays independent.

## Ownership and scheduling

1. On the existing serialized session owner call `SessionSource::bind_unshown` with the document owner's actual session Arc, its first GPU, a target budget, a shared staging pool and a monotonic origin for the session. Pass the same Arc to input and app actions. Never call the producer on the GPUI event thread. Menrva's `host.rs` inserts only the first GPU. `canvas_made()` detects a live canvas but cannot prove that a failed earlier bind left no device. The host must know this session has never been bound. Reuse its original source on reopen where safe. Adopting a previously bound session of unknown device requires a core identity API.
2. Send `binding()` to `NativeViewport::attach(Some(binding))`. Keep the publisher for the life of this window. A session switch must finish its existing input/action cancellation protocol. Drain the old reply even after detaching. Changing the binding hides the old image and forces layout again.
3. Use the clipped canvas widget rectangle and actual scale at layout. After flushing or cancelling old captured input call `resize`. Feed its returned geometry to input. The edges are snapped individually like GPUI 0.3.0 `window.rs:4021` and `util.rs:130–141`. This avoids drift at fractional DPI. Zero-area views are hidden and excessive targets are refused. No fit, rotation or extra zoom transformation is applied.
4. At initial admission and after `request_redraw`, call `begin`. Send only a returned task over a bounded channel. The worker calls `task.run(&mut source)` and returns the reply. For a job refused before it started return `task.cancel(reason)` instead. Always route back to the issuing window, including cancellation and stale completions. Do not detach a running operation by prematurely failing its ticket.
5. On the UI thread call `publish`. Notify the window only on `Completion::Accepted`. Rearm the producer when `wake().wants_frame` is true or its absolute deadline arrives. Ordinary input and document changes must request a redraw independently. A held frame, failed upload or saturated pool needs explicit recovery or the next real wake. Avoid immediate error-retry loops. The latest accepted frame remains visible on a transient failure.
6. Call `paint` once from a GPUI paint callback for the same rectangle at full opacity. Use no additional image fitting, tint, gray conversion or clipping transformation. A moved rectangle must pass layout again. `acknowledged()` identifies the ticket successfully queued into the scene. It is neither display timing nor a GPU fence. Do not forward it as pen-to-photon telemetry.
7. On compositor loss detach with `attach(None)`. On observed Menrva loss or new validation errors the UI invalidates the binding. Stop the old worker, retire the last reply and use the document owner's recovery path. Do not call `release_canvas` or rebind a different GPU to unsaved art. On close drain both channels. The bounded session readback waits are allowed only on the serialized worker.

## Render and byte evidence

The core owns the view, editing, compositing and display conversion. The reference target is single-sampled `Rgba8UnormSrgb` with `RENDER_ATTACHMENT | COPY_SRC`, one mip and one layer at exact admitted extent. `CanvasSession::draw` receives the same format and `Profile::Srgb`. The Menrva display pipelines branch on the target's sRGB flag and convert the surround before attachment encoding (`crates/gpu/src/canvas.rs:18205–18276`). Document-composite pixels, thumbnails, P3 and HDR are excluded.

The session submits internally. Its counter can advance without proving a successful target write. The private `read_rendered_texture` combines the drawing and copy encoders and cannot be called by this host. Instead each reference frame has an exclusive fresh texture and the following independent checks.

- The worker first clears every pixel to transparent black, using `Gpu::submit_proved` on that clear's encoder. The extra wait is deliberate. The only subsequent writer is the serialized session draw. Exactly one counted frame must advance.
- `menrva_gpu::read_texture` copies top-down tight rows and strips padding. Before creating the target the adapter checks the full 256-aligned pitch times height plus eight proof bytes against the device buffer limit. This conservative limit leaves room for Menrva's mark even for the largest strip. See `canvas.rs:23809–23876,23986–24030,24052–24092`, `lib.rs:1404` and `proof.rs:165–214`. A copy failure, mapping failure, new validation error or loss prevents acceptance.
- Every alpha must now be 255, so an untouched or partially written transparent target cannot pass. A completed copy alone cannot satisfy this test. This witnesses target coverage under the sole-writer contract. It cannot certify the correctness of every internal layer or shader. Compare actual output independently.
- Staging verifies length, capacity, ticket and layout. RGBA becomes BGRA in place. All channels are encoded bytes. Premultiplied and straight representations coincide at alpha 255. The transfer moves the same Vec into `image::RgbaImage::from_raw` as an uninterpreted container and then GPUI's BGRA `RenderImage`. Each accepted image has its own GPUI ID.

## Memory and GPUI ownership

Share one `StagingPool` across switches and consumers in the same budget. Reserve before any GPU readback. For a single producer and displayed image, two slots and twice the admitted per-frame bytes allow replacement. At 3840 × 2160 each payload is 33,177,600 bytes. The pool can retain at most 66,355,200 payload bytes for that configuration. Superseded accepted frames release the old permit. Backpressure refuses a readback before allocating another frame. Choose the actual target and aggregate budgets for the platform.

The pool excludes GPU resources, allocator overhead, the transient strip Vec in Menrva's large readback path (up to 16 MiB or a larger single aligned row), and backend uploads. There is one fresh target per job. Menrva can overlap two readback strips and retain buffers separately. These are logical bounds, not measured physical residency.

GPUI 0.3.0 `assets.rs:43–78` and `window.rs:5917–6028` use a borrowed BGRA slice. The Linux WGPU atlas copies it into an owned pending upload, swapping R/B for RGBA storage, and drains into `queue.write_texture` before the frame (`wgpu_atlas.rs:121,345–379,510–550,659`). That may cost another full frame of CPU payload plus backend staging. The original CPU lease remains with the current image. GPUI holds a weak reference and the atlas owns the upload independently. `drop_image` after paint requests eviction once inactive, respecting rendered and next-frame references (`window.rs:1262–1427,6055`). Do not count CPU release as atlas or compositor completion. Qualify each backend's own retention before enabling it. Restrict the UI to one upload per paint cycle.

## Shared texture feasibility

- Linux Wayland and X11 use `gpui_renderer_wgpu` 0.3.0 and wgpu 31.0.1. Menrva locks 30.0.1. A renderer-owned `WgpuContext` has device and queue fields, but `Window` exposes no general external-texture paint, imported semaphore or image retirement fence. A separately created context cannot establish shared device identity. Changing dependency versions alone cannot bridge this.
- Windows has a GPUI D3D11 path. Menrva's native graph includes DX12. A backend experiment needs compatible adapter identity, format and color validation, explicitly shared allocation, cross-device synchronization and verified consumer retirement. The window image API supplies none of those handles.
- Apple `Window::paint_surface` accepts retained CVPixelBuffer only on macOS and iOS. The pinned Metal renderer at `metal_renderer.rs:1210–1223` requires full-range bi-planar 4:2:0. Chroma subsampling cannot carry this exact RGBA reference. An RGB-compatible backend and an explicit completion contract are prerequisites.

For a future experiment first require one actual backend to expose a compatible producer/import API, device identity, wait and per-frame retirement signal. Compare a non-symmetric, odd-size color fixture against this readback at native scale, cycle two textures with out-of-order cancellation and force device replacement. Reject stale frames, unequal bytes, unbounded retention or unobserved consumer completion. No native import exists in this patch.

## Serial qualification

After the coordinator wires the module and refreshes the independent experiment lockfile, run from the workspace root with one approved build slot.

```sh
export CARGO_BUILD_JOBS=1
manifest=experiments/gpui-port/Cargo.toml
cargo test --locked --manifest-path "$manifest" --features native-viewport --lib -- --test-threads=1
cargo test --locked --manifest-path "$manifest" --features native-viewport --lib native_viewport::native_tests::session_to_gpui_matches_direct_display_bytes -- --exact --ignored --nocapture --test-threads=1
cargo run --locked --manifest-path "$manifest" --features native-viewport
```

Require exactly one pass from the explicit device test. It reads a real static session twice at each of two odd sizes and checks an independent direct display draw against the GPUI CPU image. Missing adapters must fail. The test bypasses the window and cannot establish presentation.

For the window run, first confirm that the shell actually replaced its unconnected canvas. Record artifact, driver, both adapters and device types, backend, scale, format, refresh and memory budgets. Capture a real asymmetric artwork with colored corners, translucent layers over the surround, selections, gradients, orientation markers and a profile conversion. Check exact native-scale bytes against the producer and identify any first divergence before accepting color parity. Test 1×, 1.25×, 1.5× and 2×, half-point edges, rapid resize, minimize/restore, close/reopen, pressure, tilt, eraser and promoted mouse suppression. Exercise cancellation during readback and simulated loss separately from physical driver loss. Track stale completions, atlas retirement, CPU capacity and memory plateau across at least 1,000 switches.

Use the same document, trace and device for paired measurements. After warmup log ticket and monotonic times for input admission, worker start, clear proof, draw return, copy ready, publish, paint, compositor presentation and observed output. Report sample count, dropped/coalesced frames, p50/p95/p99 and worst by stage at 1080p and 4K. Use platform presentation telemetry or a synchronized high-speed camera for actual display latency. Mark unavailable stages unknown. Do not promote this blocking reference path as a production stroke path.
