# XI2 host for the experimental Studio window

The adapter is an optional component of Studio's existing native host. It adds no executable entry point, canvas, renderer, document worker or painting mouse path. It requires the XCB reader in `BACKEND-INPUT.md`, the backend export and the `gpui-input` plus `x11-tablet` features on Linux. It remains dormant until the shell owner wires it.

## Coordinator export

The existing `Seat` keeps its one `NativeInput` private. Its child can lend this owner to Studio without publishing the session internals or constructing a second router. Inside the existing inline `backend_contract::x11` module, directly before `pub struct Seat`, the coordinator can add

```rust
#[cfg(feature = "gpui-input")]
pub mod host {
    include!("x11_host.rs");
}
```

The include is relative to `native_input/backend_contract.rs`. The resulting module is `native_input::backend_contract::x11::host`. There are no root library, manifest, shell, or backend changes in the host patch.

## Studio ownership

* Retain one `host::Host::new(window, cx)` in the foreground bridge for a deliberately selected X11 pen window. An unsupported window stays unavailable. Use this in place of the bridge's separate `NativeInput` field. The existing `native::Host::input` implementation returns `self.pen.input()`. Leave the GPUI primary-click handler in `Studio::viewport` focus-only. Suppress any other canvas painting routes for the whole native mode, including opening, loss and shutdown. Genuine mouse painting requires independent source identity and is unavailable here.
* In the canvas prepaint callback call `pen.prepaint(window, token, bounds)` for that canvas alone. Retain the resulting `Canvas` alongside the corresponding painted frame. Replace it after every successful presentation and discard it when the canvas is hidden, unmeasured or invalidated. The new hitbox is normal and respects occlusion. Use it from the next foreground turn, after GPUI has installed the rendered frame. Never poll inside prepaint or paint.
* Supply a fresh `Current` using the live `Connection` token, `Gate::admission` geometry and focus, the current canvas binding's actual `FocusHandle`, and its presented `Canvas`. The caller must be on the Work page with a connected gate, no busy service or modal tool, confirmed canvas focus and matching measured geometry. Do not retain a raw window reference across turns. The adapter checks GPUI window identity, XCB surface, active display, visibility, activation, prompt, focus handle, snapped bounds, scale, router epoch and token before polling.
* Only after explicit device qualification call `pen.open(window, cx, current, &approved)`. Each approved `Tablet` specifies the exact slave ID, eraser state and paired tilt capability for this attachment. Reject empty lists and extra, missing or changed devices. This is an exact allowlist of the identified pens selected by this seat. Requalify on device changes. A server ID is reusable and the process property is advisory. No automatic retry or fallback makes a different device eligible.
* The only new worker performs blocking X11 connection setup. It gets the validated request and a one-slot sender. It has no GPUI or artwork access. The foreground never joins it. Retirement drops its receiver, so a delayed completion discards its connection. An unfinished opener prevents launching another one for this host. There is no application-level transport timeout. If a server fails to answer, input stays unavailable while the rest of Studio can continue.

## Polling and delivery

Use Studio's single foreground driver with a weak view and fresh window, for example one outstanding `on_next_frame` callback while eligible. Do not install a second platform event handler. Keep this callback separate from frame-production tickets. No native file-descriptor wake is installed. Schedule bounded subsequent turns while listening, including when the GPU has no dirty frame. Pause during worker backpressure. Use the same elapsed origin for `pump(window, cx, current, elapsed)` and the dispatcher tick clock. Each turn reads at most 32 reports and offers at most one command.

| Result | Foreground action |
|---|---|
| `Idle` | Yield. Wait for an outstanding worker reply or schedule a later input turn. |
| `More` | Schedule another foreground turn. Never loop indefinitely on ignored reports. |
| `Submit(Delivery { receipt, request })` | Keep the receipt and the exact worker ticket. Require `ticket.generation() == Some(receipt.token)`. Send `document_worker::Command::Input(request)` through the existing serialized worker. |
| `Stopped` | Stop scheduling the reader. Finish cancellation through the original owner as described below. |
| `Err(Stale)` | Discard the old callback. Never retry against a replacement window or token. |

Queue acceptance does not acknowledge dispatcher admission. Match the worker ticket and generation, then call `pen.settle(receipt, result)` with the inner `Event::Input(result)`. The worker must also advance accepted requests, drain actions and deadlines, and request redraw through Studio. For a definite pre-execution capacity refusal that returns the unchanged input, pass `Err(Refused { reason: Reject::Busy, request })` and wait for capacity. Each retry receives a fresh receipt. Never convert a lost reply, uncertain outcome or other failure into Busy. Call `pen.lost(receipt)` on uncertainty, stop the old owner and surface the failure. The adapter never replays uncertain work.

## Retirement

1. Stop immediately on focus loss, modal transfer, page departure, geometry or scale changes, close, session replacement, device loss or a known dropped report. Call `pen.retire(old_token, reason)` even while opening and even when no contact is active. At `Connection::publish`, handle changes before relying on `Admission::install` returning a cancellation. With no live contact it returns none. Also use `Connection::invalidate` and Studio's close path. No later frame or pointer event is required.
2. Use `pen.retiring()` on foreground worker turns until `Stopped`. It works without a window. Keep the bridge alive for outstanding replies. Ordinary focus or source loss enqueues a single FIFO cancellation only for contacts already admitted. Route any matching `Host::interrupted` cancellation into this same retirement and never enqueue it twice. A local down refused before admission does not receive an orphan cancellation.
3. For close, resize, replacement or lost delivery use the old worker's mandatory retirement barrier. Drain accepted work and actions, poll cancellation, and require real quiescence before releasing the binding. Preserve unresolved owner faults if the worker is gone. `Stopped` alone cannot establish engine quiescence. Call `pen.finish(old_token)` after settlement. A barrier retires that token for subsequent opening. Reopen with a fresh session token and explicit approval only after confirmed recovery.

## Qualification boundary

The local tests inject deterministic reports at the safe router boundary and exercise the actual bounded dispatcher with an in-memory trace sink. They establish ordering and retirement behavior. Window operation still requires the coordinated native build, actual Studio wiring, a trusted X display, positive device qualification and hardware checks for pressure, tilt, eraser, occlusion, delayed promotion, capture loss, hotplug and reactivation. No global grab or raw input selection is requested. Root selections in the existing backend monitor device topology and properties only.
