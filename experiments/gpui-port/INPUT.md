# Contact admission and input bridge

This prototype follows the [viewport](VIEWPORT.md) and [staged presentation](STAGING.md)
contracts. It does not connect GPUI events to a real CanvasSession or paint a
demonstration. The independently tested input router establishes the boundary
for an eventual platform adapter, without creating a second brush/gesture
implementation.

## The actual shared input API

The core's [`PenSample`](../../crates/core/src/lib.rs) is expressed in target
window pixels. Pressure is normalized to 0–1 (ignored for fingers); tilt is
radians from upright, orientation and roll are radians, and `time_ms` is the
platform's event clock. `desktop/src/input.rs` uses the
[`CanvasSession` touch API](../../crates/core/src/touch.rs), not a parallel
stroke engine. A host must dispatch the commands in their admitted order:

| Router command | Shared core entry point |
| --- | --- |
| Down | For pen kinds, `set_pen_tilt_known(tilt_known)` before `touch_down(id, kind, vec![sample])`. |
| Move | `touch_move(id, vec![sample])`. |
| Simultaneous native contact report | Admit through `move_together`, then call `touch_moves(Vec<TouchMove>)` once with all contacts. |
| Up | `touch_up(id, samples)`; an absent final sample means an empty vector, not an invented pressure or position. |
| CancelOne | `touch_cancel_one(id)`. |
| CancelAll | `touch_cancel()`. |

The core returns `Vec<TouchCommand>` from these calls; the host must execute
or route the returned commands according to the established desktop interface
contract. Do not ignore commands for layer clearing, quick menus, undo/redo,
eyedropper, view settling, and other behavior. Further integration must forward
`touch_tick` on actual deadlines and reconcile lost native releases via the
platform's known contact set and the existing `touch_pointers` entry point.

`CaptureRouter` converts logical window points through the admitted
`viewport::Geometry` only once. The engine remains responsible for document
zoom, rotation, pan and gestures; the native shell never inverts those
transforms. Each real contact has a stable host-assigned key (device and
contact identity). Do not reuse a contact identifier for another physical
press, including consecutive presses on one mouse. A fresh epoch identifies
the router window and configuration generation; the host stamps events
before queueing, not after a replacement. Only one input router may own an
editable CanvasSession at a time, even if a second display projects its view.

The GUI host must flush prior admitted samples, dispatch cancellation to the
old session, and then change session, geometry or keyboard focus. Session
invalidation clears geometry and focus; no further contact is admitted until
the new session is ready. A new press requires a canvas hit and canvas focus.
Interface and first focusing clicks do not paint; a captured contact keeps
its admitted identity while crossing a panel and releases or cancels
normally. Focus loss, geometry changes and device/session replacement end
capture. The router cannot install OS-level capture or recover lost events
on its own; actual native capture/activation behavior remains a platform
qualification gate.

## Measured axes and absent capabilities

For stylus/eraser contacts, valid actual pressure is forwarded unchanged.
The adapter never supplies a mouse value or the last pen value when a pen
packet omits pressure. An unmeasured/zero-pressure landing is not admitted
as a stroke: the core can otherwise start at full pressure after a pen
waiting timeout. The native adapter must distinguish hover from contact
and wait for a measured pressed sample before initiating the pen contact.
Real zero pressure during an already admitted contact is retained. If a
known, genuine release has no usable final pressure, dispatch the core's
empty final sample vector; invalid/reordered positions, times or axes
cancel instead of making a fabricated sample. An eraser switch cannot
silently reinterpret an active stylus contact as another kind.

For a genuine mouse, numeric 1.0 is the existing documented non-sensor
mouse convention, not a claim of pressure measurement. Finger force is
preserved when supplied; otherwise its explicit unmeasured kind maps to the
core's conventional value at dispatch, where finger pressure is ignored.
A driver-generated compatibility mouse event never initiates, moves or
ends a native pen/finger contact. The platform must classify compatibility
events from actual source identity, not merely suppress all mouse while
any pen is present.

Keep unknown lean/roll as options until constructing the required
`PenSample`. When lean is unknown at down, call
`set_pen_tilt_known(false)`; the existing desktop host uses numeric
`tilt = 0.0`, `orientation = FRAC_PI_2` when absent, and `roll = 0.0`
where no barrel-roll sensor data is reported. These are core-interface
sentinels, not inferred observations. If a stroke began with measured
lean, a later move with missing lean is rejected rather than substituting
the neutral sentinel. Platform reports that begin without measured lean
retain that capability for the stroke's lifetime; a later real axis
observation is still carried as optional metadata. The host must preserve
the native pen capability policy consistently, not enable a new pressure
or tilt feature mid-contact.

## GPUI v0.3.0 source audit

- The exact release's
  [interactive.rs lines 148–163, 185–197 and 494–503](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui/src/interactive.rs#L148-L163)
  define mouse down/up/move with window point position, buttons and modifiers.
  The initial down includes `first_mouse` (a focusing click). These events
  carry no tablet device ID, pressure, tilt, barrel roll or eraser identity.
- [MousePressureEvent](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui/src/interactive.rs#L243-L252)
  carries normalized pressure and a pressure stage, not tablet identity.
  Do not infer a pen from this event.
- [TouchEvent](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui/src/interactive.rs#L88-L136)
  carries an opaque touch ID, phase, logical position, optional force and
  optional predicted position. It has no eraser/lean/roll fields or native
  pen identity, and its raw capture dispatch contract is marked pending.
  The adapter must not assume full native multi-contact capture from the
  type definition alone. Prediction remains separate from admitted real
  samples and is not used to commit paint.
- [Window event listeners](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui/src/window.rs#L6443-L6466)
  provide frame-scoped mouse/key listener registration during paint.
  These are event wiring primitives, not guarantees of OS pointer capture,
  device identity or pen hardware availability across platforms.

GPUI native mouse integration still needs explicit primary-button policy,
hit testing under occlusion, first-click focus and pointer capture. Tablet
requirements need the qualified native platform sources used by each
Menrva target (the existing desktop `pen` module already has platform-specific
handling). No native GPUI integration or hardware test is claimed here.
Keyboard actions, modifier/key drags, wheel/pinch, hover, pen buttons,
historical/coalesced packet delivery, accessibility and IME interactions
remain separate parity gates.

## Verification

Run the pure Rust tests without GPUI:

```sh
rustc --edition 2024 --test experiments/gpui-port/src/lib.rs -o /tmp/menrva-input-tests
/tmp/menrva-input-tests
```

Tests cover preserved measured pen/eraser axes, physical coordinate mapping
and captured outside motion, missing pressure and hover, genuine vs synthetic
mouse, invalid/reordered samples, epoch invalidation across focus/session/
geometry/window changes, distinct devices, bounded contacts, incomplete
release, pen-kind changes and atomic simultaneous movement admission.
They do not prove Wintab, Windows Ink, AppKit, X11 or Wayland hardware input,
GPUI capture or the CanvasSession's actual rendered brush response.
