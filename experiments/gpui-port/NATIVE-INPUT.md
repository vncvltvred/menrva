# Native pointer intake

The [adapter](src/native_input.rs) owns one window's capture policy. The [pen conversions](src/native_input/platform_pen.rs) consume identified hardware reports. Only the existing [router](INPUT.md) creates engine contact IDs and maps logical window points into viewport pixels. Only the [canvas owner](CANVAS-ADAPTER.md) and the shared engine act on the artwork.

## Source selection

Choose one route for the lifetime of the adapter. Use `NativeOnly` when a trusted platform feed owns input. Deliver real primary mice, identified fingers and tablets from that feed. Reject compatibility mouse and unknown origins before slot matching. Do not route GPUI's untagged mouse, trackpad pressure or raw touch into the canvas in this mode. This excludes promotions before contact, mid-stroke and after lift while allowing a distinct genuine mouse. Do not infer identity from proximity, position, timestamps or recent pen activity.

`GpuiMouseOnly` requires a host that has established a mouse-only source. It cannot prove the origin of an untagged mouse. Keep this path disabled on mixed sources unless the backend rules out promotion. Neither route alone qualifies pen hardware or OS capture. `capabilities()` keeps those gates open. Do not display availability based on a build feature.

## Per-platform evidence

| Source | Available data and boundary |
| --- | --- |
| GPUI 0.3.0 | `interactive.rs` lines 88–136, 148–197, 240–253, 494–503 and 687–696 expose touch ID, optional force, predicted position, mouse buttons and point coordinates. No pen tool identity or per-packet time reaches these mouse events. Mouse pressure is a trackpad gesture. Neither force nor prediction implies a stylus. |
| Windows Ink | The supported [pointer path](../../desktop/src/pen.rs) at 1160–1182 reads PT_PEN, validity masks, inverted/eraser flags and physical contact. Supply only verified pointer data. Ink pressure uses 1024 units. Both tilt axes must be present. Rotation is in clockwise degrees. A cancelled pointer is a cancellation even if a mouse up follows. |
| WinTab | The [desktop reader](../../desktop/src/pen/wintab.rs) at 1001–1021 distinguishes the cursor end, azimuth, altitude and optional twist. Supply a known pressure range and only measured orientation channels. Select one backend for a physical device. |
| Linux X11 | The [XI2 path](../../desktop/src/pen.rs) at 373–397 and 780–824 uses the device's valuator ranges. Bind to real source device and contact before conversion. GPUI's X11 client at 1239–1384 emits ordinary button and motion events without a usable pen source tag. |
| Linux Wayland | Bind [tablet v2](../../desktop/src/pen/wayland.rs) events on the verified target surface. Create one `WaylandTool::for_tool` per accepted proximity-in, then feed subsequent tool events to `protocol_event` in order. Each frame carries changed state. Pressure uses 65535 units. Consume the entire `Delivery` iterator. A measured single-frame tap returns down and up in order. Explicit removal cancels the ticket. Never use a competing wl_pointer compatibility stream. |
| macOS | [AppKit handling](../../desktop/src/pen.rs) at 577–579 and 699–710 identifies the end at proximity and reads measured tablet points. Preserve the desktop orientation convention with right/up axes spread over 60 degrees. No roll is inferred. GPUI's macOS `events.rs` pressure stage cannot substitute for this source. |

The platform readers in the supported desktop own a different window and event loop. No hooks, globals or native handles are imported from that application. This module consumes reports and does not start a reader.

## Ownership and lifecycle

1. Retain one `NativeInput` on the GPUI window thread. Install verified `Geometry` and `Focus::Canvas` before an eligible press. A focus-only click or obscured hit is never an artwork down. Capture the epoch at native ingress, before crossing any queue. Retain the exact returned `Capture` for each physical press. A slot is reusable only after lift or cancellation.
2. Supply measured logical positions and a monotonic clock shared with `touch_tick`. Map the compositor's wrapping millisecond counter to that clock outside the translator. Refuse an unresolvable timestamp. Mouse-only GPUI uses real callback elapsed time with hardware time explicitly unavailable. Never rescale by the document zoom.
3. Preserve pressure, lean and roll as optional measurements. Reject missing or zero initial pen pressure until a real pressed sample arrives. An up without a final measurement carries no invented point. A changed pen end cancels the original contact. A refused atomic multi-contact move leaves all contacts unchanged. Handle a tool switch in that batch by cancelling its original ticket before retrying eligible movement.
4. Maintain capture across in-window panel crossings. Release only the canvas's own GPUI capture on loss. Use `set_focus` on focus changes, `set_geometry` for actual viewport changes, and `invalidate` on uncertain capture, device replacement, session replacement or teardown. A known lost contact can use `cancel(capture)`. Retire outstanding Wayland tool state after an epoch change. Neither an old release nor retained hover pressure may start a new stroke.
5. Keep the GPUI entity and hitboxes on their window thread. Send only admitted commands and the original session token to the serialized `CanvasInputOwner` host. Submit each through `Request::Contact` or use a single `Request::Simultaneous` for synchronized moves. Retain refused requests and any remaining tap commands in order. On teardown use the dispatcher's cancellation barrier instead of submitting a duplicate global cancel. Drain actions and deadlines and prove quiescence before switching tokens or sessions.

Native hardware, transport, hit testing, OS capture and final rendered brush behavior require separate platform and device qualification.
