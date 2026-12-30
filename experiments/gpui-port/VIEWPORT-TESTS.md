# Native viewport contract test

Two default controls in `tests/native_viewport_contract.rs` exercise an independent byte oracle. With the native feature, a third control exercises GPUI’s own headless atlas. One additional, explicitly selected test needs the actual Menrva headless GPU and GPUI graph. It fails if adapter creation fails. It never opens a window.

## Serial commands

Use the experimental manifest with its coordinated lock, the `native-viewport` feature and the matching library export. Run in the coordinator's serial slot from the repository root.

```sh
export CARGO_BUILD_JOBS=1
manifest=experiments/gpui-port/Cargo.toml
cargo test --locked --manifest-path "$manifest" --features native-viewport \
  --test native_viewport_contract -- --test-threads=1
cargo test --locked --manifest-path "$manifest" --features native-viewport \
  --test native_viewport_contract native::session_history_display_and_late_frames \
  -- --exact --ignored --test-threads=1 --nocapture
```

Expect three passes and one ignored in the first command and exactly one pass in the second. A missing test, empty filter or missing adapter fails qualification. Keep the printed backend, device type and adapter name. For a software Vulkan run set `WGPU_BACKEND=vulkan` and require both Vulkan and CPU in the reported adapter. A physical run requires separately identified hardware.

## Editable session setup

The test obtains a headless device for an editable canvas. It opens a fresh `CanvasSession`, binds it once through `SessionSource::bind_unshown` and `use_gpu`, then renders an initial blank display so the producer calls `show_in`. It calls `fit_view` before the first artwork change. The first edited display must differ from that blank frame. `CanvasSession::prepare_offscreen` reserves an export-only picture and is excluded from this test. A successful export or preview cannot establish editability.

## Coverage

- A synthetic straight RGBA image has four different opaque corner fields and seven alpha levels including hidden RGB. The test inserts it into an actual 65 × 37 sRGB session, hides the default white background, and checks both the copied layer and full canvas against floating-point premultiplication. Clear, undo, redo and a final undo must change and restore exact bytes. Localized history names do not decide success.
- The reference worker and a second session draw of the same static view use distinct RGBA8 sRGB targets. A direct WGPU copy to a fresh buffer, with an independently computed 256-byte row pitch and guard rows, checks every staged BGRA channel and opaque display alpha. The direct reader uses the engine submission proof but neither its texture readback utility nor staging conversion. Interior primary-color samples also check orientation. Repeated restored frames must match the initial display. Widths 63, 64 and 65 cross the 256-byte copy boundary.
- GPUI 0.3.0 uses the image ID and animation frame index together. Eight static frame transfers, including restored content and resized images, require distinct IDs and index zero. The test exercises GPUI’s own headless atlas, explicitly removes each old key, and verifies misses for that key and frame one while preserving the current key. A late detached reply must never construct an image. This checks CPU key ownership and explicit retirement. GPUI controls deferred eviction in a real window. Menrva wgpu 30 and GPUI wgpu 31 share no texture handles here. Matching versions alone cannot establish device or queue identity.
- The shared CPU payload pool admits at most two frames and 19,240 bytes. While a 9,620-byte image is retained, a 66 × 37 request exceeds that budget by 148 bytes and must leave the draw count unchanged. This is a staging permit check. Engine memory, atlas allocation and physical residency are separate.
- Pre-dispatch cancellation, repeated requests, delayed replies after same-extent DPI change and session switch, wrong ownership, zero area, invalid scale, oversized targets, second binding refusal and detach all have explicit expectations. One path reads bytes through the public publisher callback. The other constructs the actual GPUI image through `NativeViewport::publish` and requires no paint acknowledgement before a window has consumed it.

The direct display comparison isolates transport faults. It shares the core draw implementation, so renderer errors common to both paths need the additional source-byte and known-color checks. The test does not qualify native window paint, atlas retirement, compositor timing, driver reset, pen input or hardware latency. Follow NATIVE-VIEWPORT.md for those separate gates.
