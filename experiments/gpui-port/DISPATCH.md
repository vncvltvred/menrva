# Shared session dispatch and lifecycle

This standard-library-only increment follows [the input bridge](INPUT.md). It
does not integrate GPUI on a native device, build Menrva's engine, attach a
session, or execute real artwork actions. It establishes how a future host
must serialize admitted input and the real shared engine's returned commands.

## Dispatch the actual engine type, not a replacement command language

Implement `SessionPort` against the same `Arc<menrva_core::CanvasSession>`
used by the viewport. Use `Action = menrva_core::TouchCommand`; the
`Dispatcher` transports this opaque type rather than copying or projecting
the engine's command enum. Map the admitted `Kind` to the corresponding
`PointerKind` and the numeric `CoreSample` fields to `PenSample`. The
existing desktop uses the neutral numeric lean/direction and roll conventions
for absent pen axes; these are interface sentinels, not sensor measurements.
Before a measured pen contact dispatch `set_pen_tilt_known` in the same
ordered call sequence as `touch_down`. Simultaneous moves go through a single
`touch_moves(Vec<TouchMove>)`, an ordinary move through `touch_move`, a
terminal event with no sample through `touch_up(id, Vec::new())`. Use the
existing `touch_cancel_one`, `touch_cancel`, `touch_pointers` and
`touch_tick` functions as their names indicate.

Primary Menrva source:

- [Core touch inputs and commands](../../crates/core/src/touch.rs)
- [Input mailbox, ordering and held operations](../../crates/core/src/touch/mail.rs)
- [PenSample and PointerKind](../../crates/core/src/lib.rs)
- [Desktop input ownership, flush and deadlines](../../desktop/src/input.rs)
- [Desktop command handling](../../desktop/src/ui.rs)

The native UI sink is a separate responsibility, and it must exhaustively
handle the actual `TouchCommand` without a catch-all discard. The current
desktop `Ui::commands` distinguishes control requests (Undo, Redo, Clear,
Fit, CopyPaste), cursor and shape update notices, plugin/QuickMenu requests,
text editing/rasterize requests, panels and tool state, and ordered operations
that change artwork. In particular, preserve `PourAt` → `FillThreshold` →
`PourEnd`, and selection-threshold preview/commit semantics. The desktop
coalesces some previews over the UI frame and flushes a pending threshold
before a keeping `PourEnd`. The dispatcher exposes the last action in each
core-returned batch; this is **not** necessarily a visual-frame boundary.
The eventual sink must preserve that original frame-coalescing policy and
terminal flush rules, not replace them with arbitrary independent actions.

## Bounded requests and serialization

A dispatch token identifies one dispatcher, attached session generation and
serial ownership. The input-router epoch and dispatch token are distinct:
the host stamps both before buffering, and invalidates them in the same
serialized lifecycle transition. Old tokens and other windows cannot send
or consume requests within the new attachment.

The queue caps both request count and individual contact/sample weight.
A full queue returns the exact refused request (especially an Up or Cancel)
rather than dropping it. The host must retry it before later input or
explicitly abandon pending input under the emergency cancellation policy.
An individual simultaneous report admits only distinct contact IDs, and
reconciliation takes a bounded set of identities. No input samples are
silently combined or synthesized in the dispatcher. Existing admitted
historical/coalesced packets should remain in their actual chronological
order.

At most one core-returned action batch is held. No next core call is made
until the previous actions have been handled in order. The core itself
allocates the returned Vec; the dispatcher does not pretend to impose a cap
on an already-returned batch, or on the engine's own internal touch mail.
It holds one batch, not a growing collection of previous batches. Sink
refusals remain at the head only if no side effect occurred and the host
explicitly retries. An uncertain side effect freezes the bridge; never
automatically retry or silently skip the potentially applied action.
The real host must stop admitting input, resolve the fault and settle the
old session safely. It must not drop the old Arc as a recovery shortcut.

## Cancellation and session transitions

A geometry, focus or session change first closes admission in the capture
router. The host flushes already accepted input, enters
`begin_cancel`, and keeps the old dispatch token, session and action sink
alive. The normal barrier drains accepted requests and action batches, sends
a mandatory `touch_cancel()` to the **old session**, and routes any returned
commands against the old UI state. New requests are refused during the
barrier. If overload prevents retrying an input request, `abort_queue`
explicitly reports how many not-yet-run requests and sample/identity weights
were discarded, but still drains already-returned actions and sends the
mandatory cancellation. It is a conservative emergency path, not a normal
high-rate input algorithm.

A successful immediate return from cancellation does **not** prove
quiescence. Menrva's `touch/mail.rs` can defer work while canvas frames or
saving hold the engine; `touch_deadline()` includes ticks for input kept
meanwhile and deferred stroke-lift notifications. Preserve the session's
platform-clock origin and continue asking for real due ticks under the old
token. Before finishing, verify every prior action was handled, no queued
requests or touch deadline remain, and the backend has independently
proved cancellation quiescence.

Core's `any_touch_down`, `touch_input_kept`, `lift_waits` and
`lift_untold` are crate-private. No existing public single quiescence receipt
has been established; an actual host needs a qualified narrow shared core
contract covering these states and GPU-side deferred stroke completion, or
another demonstrably correct teardown protocol. Do **not** implement
`cancellation_quiescent` as a constant, or merely as a check for an empty
command vector. If proof cannot be established, the barrier remains closed.
This increment supplies no fake native receipt.

Only after verification can the bridge resume the same Arc with a fresh token
or return the old Arc to the application on detach. Saving and final
`release_canvas` remain explicit application operations; the dispatcher
never closes or destroys unsaved artwork. Finish the independent viewport
producer/consumer retirement before destroying native resources.

## GPUI scheduling and focus

The eventual GPUI entity should own the UI-side action sink and the focus
context, not a duplicate session. The official
[Actions and Key Bindings](https://gpui.rs/docs/concepts/actions/) and
[Focus](https://gpui.rs/docs/concepts/focus/) guides describe dispatch through
the focused element's path. Keep the canvas action context separate from
other UI and text-entry focus; an ordinary editing shortcut must not also
change the artwork. See the pinned
[GPUI v0.3.0 action implementation](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui/src/action.rs)
and [window implementation](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui/src/window.rs).

The [GPUI async/background work guide](https://gpui.rs/docs/concepts/async/)
also distinguishes slow background work from foreground view updates.
A real session dispatcher must use one serialized host owner and route
actions on the correct UI thread. Do not run potentially blocking core
input/frame/save calls on the GPUI main thread. This prototype is a
synchronous state machine so its behavior is deterministic and
independently testable; it does not claim a worker, thread-safe core
integration, correct native timers, GPUI focus or keyboard wiring.

## Verification

Run all independent prototype tests:

```sh
rustc --edition 2024 --test experiments/gpui-port/src/lib.rs -o /tmp/menrva-dispatch-tests
/tmp/menrva-dispatch-tests
```

The dispatcher tests exercise exact sample conversion, pen capability order,
opaque returned action order and batch boundaries, refusal of over-capacity
input while retaining a terminal event, cancellation when the queue is full,
old-session identity, deferred action/tick drain and externally verified
quiescence, foreign or stale generation rejection, and an uncertain action
fault that cannot replay. The harness is made of test-instrumented session
and action contracts, not real Menrva documents or hardware. Full GPUI and
CanvasSession execution, returned-command parity and native timing remain
unverified.
