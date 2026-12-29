# Layer inspector: ownership and first qualified routes

This independent port starts with the existing document, not a mock layer
stack. The shipping reference for this increment is tree
`d50048b7ac60c95b6b689991c2b41ea0143e9b2b` (PR #9), with the held
experiment at `78faf928675e86dc0e588e90f8dcf98e3a678078`.
Forge 2.30.0 was checksum-verified and its Rust standard consulted.

## Audit and contract

- `crates/core/src/layers.rs`: `CanvasSession::layers()` lists top first, with
  `LayerInfo.parent` denoting a paint owner for masks or a group for other
  rows, and `depth` counting groups only. `crates/engine/src/document.rs`:
  the group header is above its unit; the mask is immediately above its
  paint owner. Keep this exact order. The reference panel in
  `desktop/src/layers.rs` hides descendants of a collapsed group, not the
  group's actual current/picked descendants. A mask has no independent
  reorder or opacity/blend control in the desktop layer list.
- `layers_panel.rs` samples actual row metadata and core revision. A
  snapshot is immutable; only weak session ownership is retained. An
  opaque row key is stable when the same layer moves, folds, or is renamed.
  A separate epoch guards requests. No row index, title, pointer address,
  or document-local ID alone is authority across an owner change.
- The scan validates top-first grouping, actual owner adjacency, unique
  identities and exactly one current layer; a malformed tree is refused
  rather than silently repaired. A collapsed subtree is not actionable.
  No pixel data, thumbnail capture, history storage or rendering runs
  here. The inspector is a projection, not a second document.
- Visibility uses `tap_visibility` and `hold_visibility`, not the inverse
  of the icon: a tap during solo clears solo and does not flip the stored
  visibility. `select_layer` clears picks and is undoable; `pick_layer`
  toggles another row without making it current. `pick_all_layers` and
  `group_picked` use the actual chosen set including hidden rows.
- `set_group_collapsed` is a non-undoable display change by design.
  `rename_layer`, `set_layer_opacity(..., true)`, `set_layer_blend`,
  `set_layer_locked`, `add_mask`, `ungroup`, `set_layer_alpha_lock`,
  `set_layer_clipped`, `set_layer_reference` and
  `set_background_visible` are the same core operations as the desktop
  routes. Add uses `add_layer`, including plugin notification. Menu-backed
  commands check the fresh real `layer_options`; capacity, privacy,
  inherited lock and scope remain ultimately core-owned. A false or empty
  result is not fabricated success. Always reread after submitting.
- A mask has its own stable ID and current/picked/visibility/lock/name;
  its semantics never collapse into the paint owner's identity. Filter,
  text, plugin, private, clipped, assisted and reference metadata remain
  distinct (including real plugin label colour). No fake editability for
  omitted actions.
- Rename, blend selection and opacity use one-shot committed values.
  Cancel/drop a request before submission to make no core change. In
  particular opacity never opens the desktop's pending live edit and so
  cannot leak a half-finished undo step. Live opacity and inertial blend
  preview are explicitly unimplemented host routes until their finish
  barriers and focus-loss handling exist.

## GPUI shell export recipe

1. Add `pub mod layers_panel;` to the experiment library. With
   `core-adapter`, the real `CanvasSession` implements `LayerSource`.
   Create one `Inspector<CanvasSession>` on the same serialized owner that
   owns core input and application actions, passing the existing
   `Arc<CanvasSession>`. Do not make the GPU/UI render thread a new
   synchronous document owner. Destroy/recreate the inspector on document
   switch. A foreign row or stale request must never retarget a new session.
2. Refresh from that owner once the actual application state is qualified;
   use `Context::Ready` only when there are no input contacts/live edits,
   outstanding dispatcher actions, text/transform/fill/modal operations,
   or owner transitions that could conflict. Otherwise render the snapshot
   disabled with `Busy` or `Unknown`. Before outside document edits, input
   transitions, history or owner changes, call `invalidate()` (even if the
   action does not increment layer revision). Refresh only after completion.
3. Present a scrollable "Layers" section, then the selected-row properties
   and background section as appropriate. Iterate `snapshot.rows()` without
   sorting by name. Use `RowKey::element_id()` (plus a control suffix) for
   stable GPUI element IDs. Use `label` for the accessible row text, `level`
   and `Parent` for semantic nesting, `expanded` for disclosure state,
   `checked` for visibility, `selected` and `data.current/picked` for
   distinct selection markers. Read names, type and state from `data` and
   blend labels from `blend_label` / `blend_choices()`. Keep long text
   readable, provide keyboard equivalents for row selection, pick,
   visibility and fold, and keep status visible in text rather than color
   alone. Use the same `row_enabled` / `panel_enabled` result for drawn
   controls and keyboard admission. The module supplies semantics and
   labels, not a claim of platform screen-reader or keyboard delivery.
4. Form a typed request from the **currently rendered** snapshot, using
   `row_request` or `panel_request`. For a numeric value or text draft,
   generate the request on commit; preserve the original snapshot key
   while editing, and drop the request if dismissed. Do not apply on each
   render or on cancel. Duplicate queued requests are invalidated by the
   first submission. At dispatch, `execute` requires ready context,
   the same epoch, a live bound session and a fresh equal core read.
   It never returns a receipt for a failed call, and invalidates after
   submission even on core refusal. Reread the authoritative snapshot
   before showing changes.
5. Provide real application handlers before enabling anything labelled
   `HostRequired`. `desktop/src/ui.rs::undo/redo` have orders for crop,
   guide, transform and text editors, core steps, notices, Munsell target,
   shape and model-channel restoration. Do not equate an unconditional
   call to `CanvasSession::undo/redo` with the whole application route.
   This inspector preserves core history rather than impersonating its owner.
   No undo or redo may target an old row after history moves; invalidate
   and refresh. `NoHistory` differs from an absent host route.

## Deliberate gaps

Native input/read sequencing, keyboard focus, actual GPUI rendering and
screen-reader verification, history host, row drag/drop, reviewed deletion
(including the desktop last-layer clear exception), duplication, combining,
merging, flattening, selection-content overlays, clipboard, pixel
operations, filter/text/plugin panels, sharing, icons/thumbnails and
background colour editor are not implemented by this increment. A model's
layers may have identical IDs in different texture sets/channels; the
desktop uses actual part/channel and shared-mesh review receipts. Model
sessions therefore expose an explicit unsupported inspector, never a
misleading flat 2D tree. Don't enable missing controls merely because they
have a label or a route name.

## Verification

The source's standalone projection tests cover group/mask/source order,
collapse, stable row identity vs epoch, malformed trees, external edits
even without a changed revision, cross-panel authority, one-shot request
replay prevention, exact typed calls, cancel, busy/unknown, invalid and
disabled requests, model scope refusal, core refusal and owner loss.
Run `rustc --edition=2024 --test -D warnings src/layers_panel.rs -o /tmp/layers-tests && /tmp/layers-tests`
from the experiment directory. The optional production adapter has also
been metadata-compiled against a **signature-only fixture extracted from
the exact shipping core source**, not linked against a real core build.
The feature-gated unshown real-core test exercises actual layer creation,
pick/group, rename, opacity, masks, folding and externally changed
authority when the dependency closure is available. It was not executed
in this lightweight lane. Later qualification must run real-core tests,
shown-canvas native undo/redo including opacity/visibility/selection
history, keyboard navigation, focus loss, external history invalidation,
and integration with dispatcher cancellation. Don't report fixture
compilation or pure tests as native GPU/UI qualification.
