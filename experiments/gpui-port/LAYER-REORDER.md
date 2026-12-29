# Layer placement review and native indicator

Starting experiment tree: `385948702b4d7adae7f19b694df77792eabebedf`.
Shipping reference: `d50048b7ac60c95b6b689991c2b41ea0143e9b2b`.
Forge 2.30.0 was checksum-verified. This is a **host-required
structural proposal and indicator**, not an implemented drop action.
The existing inspectors deliberately refuse the structural routes,
and this increment does not upgrade those refusals to executable
authority.

## Actual reference semantics

- `crates/core/src/layers.rs::layers` gives top-first rows. A group
  entry precedes its whole unit; a mask is immediately above its paint
  owner. A collapsed group's descendants are omitted from the desktop
  list but remain in the actual document. `moving_with` supplies real
  dragged whole units; `moving` includes current and picked roots when
  dragging a chosen row, including hidden selections and a picked mask's
  paint owner. Desktop `layers.rs::follow_press` does not start a
  standalone mask reorder.
- `row_drop`, `drag_rows` and `row_drag.rs::RowDragging::moved` own
  desktop hit bands, held targets (0.5 seconds), gap/aside movement,
  actual order and scrolled rows. `follow_press` derives the dragged
  row's middle, scrolls at its actual panel edges, shows the actual
  insertion slot/held outline and calls `drop_row(id, place)` only on
  release. Do not approximate these rules from raw pointer coordinates
  in a second implementation.
- The core's `RowDrop::Above/Below` map a mask target to its paint
  owner, placing above that whole unit or below its complete unit, in
  the target's group. `Bottom` is the root stack bottom. `Onto` a group
  puts the drag at the top of that group, whereas onto a paint layer
  creates a new group with that paint underneath; it is not pixel
  merging. The held-mask case is not an independent target.
- `crates/engine/src/document.rs::slot`, `move_to/move_chosen_to` and
  `move_items_to` implement whole units, cycle exclusion, reparenting
  privacy witnesses and clip repair. Exact privacy admission cannot be
  inferred from just visible flags. The document retains private roots
  when leaving inherited private ancestry and rejects public roots
  joining private ancestry. Core `drop_row` preflights the actual trial
  before settling unrelated pen state; a real admitted drop is one undo
  step. Its actual return value matters. Neither the view nor a raw
  index-based insertion makes that determination.
- Model layer ownership is the active part/channel in the real model
  session. Matching local layer IDs in another texture set or role are
  not the same owner. A drag cannot transfer a row across them via
  `drop_row`; it is refused rather than using another material/channel.
  No channel pixel data, linked material edit, mesh drag or file drag is
  part of this module.

## Preview/host receipt lifecycle

1. Export `pub mod layer_reorder_view;`. The application retains the
   original inspector's actual immutable snapshot lease, makes
   `Tree::new(Snapshot::Artwork(&snap))` or
   `Tree::new(Snapshot::Material(&snap))` and uses its scoped row keys.
   Model snapshots intentionally have no public stamp accessor; this
   proposal borrows the exact original object rather than reconstructing
   authority from revision or local layer ID. The borrow is not native
   session retention. An async host that cannot keep that exact lease
   must refuse/stop the gesture. Flat snapshots compare their existing
   opaque public snapshot key. Never substitute a later snapshot.
2. Supply `Layout::new(&tree, actual_layout_epoch, viewport, laid_rows)`
   from the current measured window-coordinate row rectangles. The
   actual epoch is nonzero and advances when layout/scroll changes.
   Laid rows are a contiguous top-first subsequence of the original
   visible row projection, have finite nonzero geometry, don't overlap,
   and intersect the actual inspector viewport. Omitted prefix/suffix
   rows are scrolled out, not other documents' cached positions.
3. Use the **existing application capture/focus owner**, not another
   pointer router. After the existing host admits a drag from a real
   visible source row, its actual capture token is passed to
   `CapturedDrag::begin_pointer`. This type does not create, acquire or
   release OS capture, call core input, or take over canvas/pen
   gestures. For an accessible explicit placement mode, use
   `begin_keyboard` with the existing qualified focus/action lease.
   A mismatched old token cannot preview, release or cancel the
   current gesture. For keyboard alternatives use `keyboard_preview`
   for previous/next sibling (no automatic group selection or merge),
   `keyboard_target` for explicit group/paint/bottom positioning,
   `keyboard_release` for confirmation and `cancel` for Escape/focus
   loss. Actual key delivery and focus ownership remain host duties.
4. Pointer proposals use `pointer_preview` with the exact existing
   host capture, original snapshot, current layout, actual pointer
   location and **semantic placement supplied by the host**. The
   adapter deliberately does not derive desktop hover/dwell, gap or
   scroll placement from pointer Y: a qualified structural host would
   use the real shared core drag placement route. This lane only
   validates and presents a source/target intent. A mask target for
   Above/Below is normalized to the exact paint owner; line markers
   span the actual whole unit boundary (including its mask or visible
   descendants) rather than pretending to reorder into a mask/group.
   Onto group and Onto paint have explicit different labels; Bottom
   has a root-bottom label. If the relevant unit edge is not actually
   laid out, refuse instead of drawing a misleading line.
5. The conservative first view admits a single visible complete unit.
   Direct masks, locked source/visible moved descendants, locked
   destination, own-unit/cyclic targets, public-to-private visible
   ancestry, obviously unchanged sibling/bottom positions, and hidden
   or multi-chosen sets needing the actual full core inventory are
   refused. A collapsed source group, or an onto-collapsed group whose
   unit cannot be reviewed, needs expansion first. This is a
   qualification restriction, not a claim that the engine disallows
   all non-destructive movement of locks or chosen groups. Core
   explicitly supports group-parent changes and Onto grouping; those
   can appear as **host-required proposals** with original identities,
   never automatically admitted structural actions. Actual whole-unit,
   lock/privacy/clip and selected-root checks remain essential at the
   future real host.
6. `native::insertion(indicator, tokens)` produces a real GPUI
   canvas paint-only line or target outline in the measured window
   coordinates, mounted by the host in the same current layer
   viewport. It has no on_drag, on_drop or separate pointer capture.
   Pair it with `native::status`, whose actual textual/accessible
   label says structural host required (or the refusal). It is an
   insertion proposal, not optimistic stack mutation. Native overlay
   ownership and clipping must be qualified in the real mounted host.
7. Release only with the same captured token, exact original snapshot,
   same measured layout generation, same normalized placement and
   exactly equal final marker. Leaving the panel, geometry change or
   stale target refuses the proposal. Zero/no-op and refused releases
   cannot be automatically retried. Cancellation, focus loss, closing
   panel, a document or material/channel transition, or any external
   edit must discard the capture/lease/indicator before refresh.
   A released/cancelled capture is terminal. Do not leave last-frame
   markers or proposals alive after a host transition.
8. A validated release returns `HostRequired` holding the original
   borrowed snapshot, source, normalized destination, intended parent,
   and existing inspector structural HostRoute. It is **not** a
   Request, Applied result, or undo receipt. There is no path in this
   module that calls `drop_row`, `move_layer`, `group_picked` or a
   shadow reorder model. The structural control stays disabled until
   a later actual host has a reviewed, current core owner, re-reads
   the complete real moving units and target, applies the real
   `RowDragging`/core placement admission exactly once, records the
   actual host result, invalidates snapshots and redraws only from
   the authoritative stack. Do not turn a proposal into direct action
   by extracting its numeric ID. Multiple selection, external
   transfers, dragging between windows, linked model history and
   native OS capture qualification remain unimplemented.

## Verification

Eight new tests exercised actual top-first nested/masked units, all
semantic placements, cyclic/locked/private/hidden/chosen/no-op
refusals, one host-required release, foreign/old capture and layout,
outside release, cancellation, keyboard sibling and explicit group
proposal, old flat/model snapshot/part/channel identity, zero and
duplicate geometry, missing scrolled-off targets, busy admission and
no core calls. Together with the 31 prior layer/property/view tests:
39/39 lightweight tests passed. Strict formatting and the existing
denied Clippy lints with warnings denied passed.

Pinned GPUI 0.3.0 source reviewed: `elements/div.rs` on actual
drag/drop, on-drag-move and capture duties (intentionally not duplicated
here); `elements/canvas.rs` on real prepaint/paint element construction;
`window.rs` on `paint_quad`/fill; actual geometry and accessibility
status APIs. The native marker source was type-checked using a
source-reviewed signature-only GPUI fixture. This does not build or
run the native application. Required later native gates include actual
window/capture input, scrolled/occluded geometry, keyboard/accessibility
delivery, model scope transitions, real structural history and
privacy/lock admission, and renderer overlay appearance. No native
runtime or drop execution is claimed here.
