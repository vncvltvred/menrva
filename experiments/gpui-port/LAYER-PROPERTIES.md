# Bound layer property editor

This increment uses the integrated native experiment at tree
`0a42b0a73d96052b9fdb376e154a432e9aee5d5a`, the shipping core reference
`d50048b7ac60c95b6b689991c2b41ea0143e9b2b`, and verified Forge 2.30.0.
It is an expanded content view of the real selected layer, not a second
document, slider history, preview pipeline, or text editor.

## Host mounting and lifecycle

1. Export `pub mod layer_property_editor;`. Feed the currently rendered
   inspector snapshot to `artwork(namespace, snap)` or
   `material(namespace, snap)`. A model shown flat is still a model.
   No visible current row (for example, a current descendant under a
   closed group) is explicit `NoCurrentRow`; show a neutral status rather
   than silently targeting another visible row.
2. The plan's ID derives from the true row key; its target is either
   the exact artwork snapshot key or actual model part/channel/local
   row key. Make a clone of its `EditHandle` on the existing content
   owner. Before publishing a different snapshot, disposing the editor,
   changing focus/selection/material/channel/session, or allowing
   another edit or history step, call `handle.cancel()` and retire that
   plan. `follow_artwork` and `follow_material` additionally cancel
   when a published owner/selection changes. The latter checks actual
   model scope/current row/revision/display values for UI cancellation;
   it is not an epoch credential. Invalidate model drafts unconditionally
   when the host invalidates/replaces its snapshot, even if values later
   match. Do not keep old pointer callbacks or name drafts alive across
   those barriers.
3. While this editor is mounted, call
   `suppress_inline_properties(&mut view_plan, property_plan.target)`
   before rendering the layer list. This removes only the selected
   row's old Rename, plus/minus opacity and Previous/Next blend action
   controls; it leaves selection, visibility, locks, all other rows and
   model tile controls intact. Do not mount the same property editor
   twice for the same selection. This is a replacement path, not a
   second way for one gesture to commit the same property.
4. Use `native::render(&plan, tokens, rename_editor_element,
   blend_expanded, dispatch)` in the shell's bound property region.
   The host owns the blend disclosure/open-state control; when expanded
   the actual core blend list is scrollable. Its keyed choices have
   real IDs in the core's order, current status and actual admission.
   An unavailable option has a textual reason and no click action.
   The supplied rename editor is optional and belongs to N5's actual
   text-editing lifecycle. If unavailable, its absence is explicit.
5. Submit only the original `layer_inspector_view::Ticket` received
   by the host dispatch to the correct serialized artwork/model owner.
   It remains sealed to the inspector's actual snapshot epoch. Re-read
   the document and construct the next plan only after the acknowledged
   operation; no optimistic property update or duplicate action.
   Treat refused/stale/no-effect/uncertain receipts according to the
   actual inspector. The GPUI view's refusal handling does not claim
   successful core mutation.

## Opacity and blend behavior

The actual core accepts opacity in [0,1]. The editor offers exact
whole-percent commits, with the committed source value still shown on
its bar. A bounded bank of 101 potential values contains only existing
sealed requests generated from the **original** snapshot; none is
submitted during plan construction. It does not open a 101-step core
history, nor call the core 101 times. Existing snapshot validity and
menu/core admission still decide the eventual action. The same bank
also holds the actual blend choices. Exactly one successful ticket
extraction empties the rest of the bank, across all input modalities
and opacity/blend. A no-change or invalid choice is explicitly refused,
not a manufactured history step.

The native opacity bar uses the pinned GPUI canvas prepaint layout
bounds and paints only the current authoritative value with
`Window::paint_quad`. Primary pointer-down records geometry, never
dispatches. Pointer-up inside the same measured track quantizes to an
actual 0–100% choice. Outside release, coordinate/geometry change,
modified gesture or cancellation cannot issue a ticket. There is no
drag-preview mutation, optimistic bar movement, or hidden pending
slider state. Native arrow keys and the ±1% buttons select one bounded
step; Home/End select limits. Held-key repeat does not create extra
purposeful requests. Existing 2D core adapter commits exactly one
`set_layer_opacity(..., true)` or `set_layer_blend` action. The model
adapter uses the same metadata operation on the actual active scope
only; it does not propagate extra writes to other channels. Blend list
choice commits a concrete ID, not a label, index or fake preview.
Mask property restrictions and other refusal reasons come from the
actual snapshot. Native layout should provide the property area at an
interactive width of at least 144 logical points.

Accessible opacity is a labelled Slider with min/max/value/step on the
pinned GPUI surface and real AccessKit Increment/Decrement handlers.
The explicit buttons use labelled stateful elements and native
Enter/Space click behavior with shared admission. The Slider does not
advertise a made-up SetValue handler for unreexported AccessKit
ActionData. Disabled controls have readable reasons and no action or
tab stop. Keep native focus/blur, owner transitions and pointer
capture cancellation in the existing application host.

## Rename integration without unsafe retargeting

The 2D `ArtworkRename::begin(snapshot, row_key)` creates an owned
asynchronous text-editor offer with initial name and the exact public
`SnapshotKey`. On confirm, consume it with
`offer.commit(exact_current_snapshot, text)`. It checks the original
generation/current owner and name again before issuing a real ticket.
Dismissal consumes the offer with `cancel`. Empty names, over 256
Unicode scalar values, embedded control characters and unchanged names
are explicit refusals (no invisible truncation by this editor). The
core remains the final rename author.

The model snapshot's stamp is intentionally private in the existing
module; revision and part/channel/local ID alone cannot identify its
epoch, particularly after invalidation/undo or role round-trips.
`MaterialRename::begin(&original_snapshot, row_key)` therefore borrows
that exact immutable snapshot. `commit(text)` can issue its original
sealed rename ticket without rebuilding from a later model. If the
application cannot retain that exact snapshot lease for the entire
model text-edit lifecycle, it must render the no-editor status instead
of mounting a delayed model rename against a guessed epoch. A future
explicit opaque model stamp/lease API could safely support an owned
async offer. This lane purposely adds no new model stamp API or second
text editor.

## Source-reviewed verification

Pinned GPUI 0.3.0 source reviewed at `elements/div.rs` for stateful
role/value/focus methods, pointer-down/up/out and keyboard callbacks,
`elements/canvas.rs` for measured prepaint and paint signatures,
`geometry.rs` for actual Pixels arithmetic and `as_f32`,
`window.rs` for `paint_quad`, `fill`, and `prevent_default`,
and `interactive.rs`/keyboard modifiers for held-key handling.
No native window was created in this lightweight lane.

Eight new property tests plus 23 underlying layer/model/view tests
(31 total) passed using the real experiment modules imported into a
standalone harness and a source-reviewed signature-only GPUI fixture.
They exercise bounded coordinates and Unicode naming, exact mode IDs,
one-release/one-ticket/one-call, no live edit before release, no
duplicate operation across property choices, changed geometry and
outside release refusal, cancel on focus/selection/owner publication,
busy/locked/mask/missing-row status, stale selection and model role/part
tickets with duplicate local IDs, both rename lease contracts, and
exact suppression of the old inline actions. Formatting and denied
Clippy lints with warnings denied passed. Signature-fixture typechecking
is not a real native dependency build or runtime test. Required later
native gates: actual window layout, pointer press/release with focus
and geometry changes, keyboard and screen-reader value actions, N5
editor delivery, serialized core admission, shown-canvas opacity/blend
history and model-linked channel history.
