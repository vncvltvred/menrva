# XI2 host for the experimental Studio window

The current Studio shell is frame-only. Physical painting remains disabled and hardware capture is unverified. On Linux, `native_input/backend_contract.rs` already exports `native_input::backend_contract::x11::host` with `x11-tablet` and `gpui-input`. The connected worker calls also require `core-adapter`. See `BACKEND-INPUT.md` for the XCB reader.

## Studio ownership

* Retain one `host::Host::new(window, cx)` in the foreground bridge for a deliberately selected X11 pen window. An unsupported window stays unavailable. Use this in place of the bridge's separate `NativeInput` field. Have `native::Host::input` return `self.pen.input()`. Leave the GPUI primary-click handler in `Studio::viewport` focus-only. Suppress any other canvas painting routes for the whole native mode, including opening, loss and shutdown. Genuine mouse painting requires independent source identity and is unavailable here.
* In the canvas prepaint callback call `pen.prepaint(window, token, bounds)` for that canvas alone. Retain the resulting `Canvas` alongside the corresponding painted frame. Replace it after every successful presentation and discard it when the canvas is hidden, unmeasured or invalidated. The new hitbox is normal and respects occlusion. Use it from the next foreground turn, after GPUI has installed the rendered frame. Never poll inside prepaint or paint.
* Supply a fresh `Current` using the live `Connection` token, `Gate::admission` geometry and focus, the current canvas binding's actual `FocusHandle`, and its presented `Canvas`. The caller must be on the Work page with a connected gate, no busy service or modal tool, confirmed canvas focus and matching measured geometry. Do not retain a raw window reference across turns. The adapter checks GPUI window identity, XCB surface, active display, visibility, activation, prompt, focus handle, snapped bounds, scale, router epoch and token before polling.
* After explicit device qualification, call `pen.open(window, cx, current, &approved)` and retain the returned `Attachment` as `key`. Keep `key` through opening, delivery and retirement. A focus change can replace the input epoch while `key.token()` still identifies the same document. Each approved `Tablet` specifies the exact slave ID, eraser state and paired tilt capability for this attachment. Reject empty lists and extra, missing or changed devices. This is an exact allowlist of the identified pens selected by this seat. Requalify on device changes. A server ID is reusable and the process property is advisory. No automatic retry or fallback makes a different device eligible.
* The only new worker performs blocking X11 connection setup. It gets the validated request and a one-slot sender. It has no GPUI or artwork access. The foreground never joins it. Retirement drops its receiver, so a delayed completion discards its connection. An unfinished opener prevents launching another one for this host. There is no application-level transport timeout. If a server fails to answer, input stays unavailable while the rest of Studio can continue.

## Polling and delivery

Use Studio's single foreground driver with a weak view, fresh window and monotonic elapsed clock. Do not install a second event handler. Keep input scheduling separate from frame-production tickets. No native file-descriptor wake is installed. Schedule bounded turns even when the GPU has no dirty frame. Pause polling during worker backpressure. Each poll reads at most 32 reports and offers at most one command. Choose one delivery path per attachment.

### Connected driver (`core-adapter`)

Call `pen.input_turn(key, elapsed, Some((window, cx, current)), &mut worker)` at most once per foreground turn with the original idle worker. This path handles polling, submission, action drains and deadlines. Keep manual polling and settlement out of this path. Handle the `Turn` from both `input_turn` and `input_reply`.

* On `Waiting(ticket)`, retain the exact ticket. The sole driver passes the matching raw reply to `pen.input_reply(key, &reply)` before flattening it. A foreign reply leaves the ticket outstanding. On lost delivery, call `pen.input_lost(key, ticket)` and preserve the retirement barrier.
* On `Wake { after, redraw }`, schedule one later turn, yielding even for zero delay. Queue a redraw if `redraw` is true. Before taking an ordinary queued draw, require `pen.can_submit_draw(key)` to return `Ok(true)`. Keep the draw queued through partial drains and pending cancellation. Check GPU readiness and frame identity separately.
* On `Blocked(reason)`, surface the exact blocked action without retrying it. On `Stopped { reason, barrier }`, follow the retirement rules below.

### Manual polling

Call `pen.pump(key, window, cx, current, elapsed)` with the same elapsed origin as the dispatcher tick clock. Handle the result on the foreground thread.

| Result | Foreground action |
|---|---|
| `Idle` | Yield. Wait for an outstanding worker reply or schedule a later input turn. |
| `More` | Schedule another foreground turn. Never loop indefinitely on ignored reports. |
| `Submit(Delivery { receipt, request })` | Keep the receipt and the exact worker ticket. Require `ticket.generation() == Some(receipt.token)`. Send `document_worker::Command::Input(request)` through the existing serialized worker. |
| `Stopped { token, reason, barrier }` | Stop scheduling the reader. Finish cancellation through the original owner as described below. |
| `Err(Stale)` | Discard the stale callback. Never retry against a replacement window or token. |

Queue acceptance does not acknowledge dispatcher admission. Match the worker ticket and generation, then call `pen.settle(receipt, result)` with the inner `Event::Input(result)`. The worker must also advance accepted requests, drain actions and deadlines, and request redraw through Studio. For a definite pre-execution capacity refusal that returns the unchanged input, pass `Err(Refused { reason: Reject::Busy, request })` and wait for capacity. Each retry receives a fresh receipt. Never convert a lost reply, uncertain outcome or other failure into Busy. Call `pen.lost(receipt)` on uncertainty, stop the old owner and surface the failure. The adapter never replays uncertain work.

## Retirement

1. Stop immediately on focus loss, modal transfer, page departure, geometry or scale changes, close, session replacement, device loss or a known dropped report. Call `pen.retire(key, reason)` synchronously even while opening and even when no contact is active. At `Connection::publish`, handle changes before relying on `Admission::install` returning a cancellation. With no live contact it returns none. Also use `Connection::invalidate` and Studio's close path. No later frame or pointer event is required.
2. After `retire`, continue connected turns with `pen.input_turn(key, elapsed, None, &mut worker)` or manual polling with `pen.retiring(key)` until `Stopped`. Neither path needs a window. Keep the bridge alive for outstanding replies. Ordinary focus or source loss enqueues a single FIFO cancellation only for contacts already admitted. Route any matching `Host::interrupted` cancellation into this same retirement and never enqueue it twice. A local down refused before admission does not receive an orphan cancellation.
3. When `barrier` is true, including close, resize, replacement, lost delivery or `PendingDeadline`, use the old worker's mandatory retirement barrier. Drain accepted work and actions, poll cancellation, and require real quiescence before releasing the binding. Preserve unresolved owner faults if the worker is gone. `Stopped` alone cannot establish engine quiescence. Call `pen.finish(key)` after settlement. A barrier retires the document token for subsequent opening. Reopen with a fresh session token and explicit approval only after confirmed recovery.

## Host signatures

```text
pub fn open(&mut self, window: &Window, cx: &App, current: Current<'_>, expected: &[Tablet]) -> Result<Attachment, Stop>
pub fn pump(&mut self, key: Attachment, window: &Window, cx: &App, current: Current<'_>, elapsed: Duration) -> Result<Poll, Reject>
pub fn retire(&mut self, key: Attachment, reason: Stop) -> Result<(), Reject>
pub fn retiring(&mut self, key: Attachment) -> Result<Poll, Reject>
pub fn finish(&mut self, key: Attachment) -> Result<(), Reject>

pub fn input_turn<J: Send + 'static, D: Send + 'static>(
    &mut self, key: Attachment, elapsed: Duration,
    live: Option<(&Window, &App, Current<'_>)>,
    worker: &mut crate::document_worker::DocumentWorker<J, D>,
) -> Result<super::Turn, Reject>
pub fn input_reply<J, D>(&mut self, key: Attachment, reply: &crate::document_worker::Reply<J, D>) -> Result<super::Turn, Reject>
pub fn can_submit_draw(&self, key: Attachment) -> Result<bool, Reject>
```

## Qualification boundary

The local tests inject deterministic reports at the safe router boundary and exercise the actual bounded dispatcher with an in-memory trace sink. They establish ordering and retirement behavior. Window operation still requires the coordinated native build, actual Studio wiring, a trusted X display, positive device qualification and hardware checks for pressure, tilt, eraser, occlusion, delayed promotion, capture loss, hotplug and reactivation. No global grab or raw input selection is requested. Root selections in the existing backend monitor device topology and properties only.
