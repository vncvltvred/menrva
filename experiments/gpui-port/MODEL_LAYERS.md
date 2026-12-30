# Model layer inspector: material ownership

The shipping reference is tree
`d50048b7ac60c95b6b689991c2b41ea0143e9b2b` (PR #9); the starting
integrated experiment tree is `89de3e8b3762ce88131d0b522cc7f9b58b7f62ae`.
Forge 2.30.0 was checksum-verified. This is a separate inspector from
`layers_panel`; it reuses that module's display metadata and exact
ordinary core operations without changing its 2D ownership contract.

## What the current desktop and core actually do

- `desktop/src/layers.rs::items` shows texture sets, meshes in their
  actual set order, and the currently painted set's layers under an
  opened mesh. Identical mesh names and even identical layer IDs in two
  sets are normal, not an identity match. Several meshes can own one
  texture set. They use its **one** layer stack, not one stack per mesh.
  The first model inspector presents that stack once under its active
  material, alongside the mesh aliases. This is a layout difference,
  not a new model structure.
- `CanvasSession::model_info` (core `scene3d.rs`) supplies texture set
  names and each mesh's real native index and set. `texture_set` and
  `model_channel` give the actual active paint scope; `active_submeshes`
  gives picks and `submeshes_hidden/locked`, `texture_sets_hidden/locked`
  give separately authored flags. An empty pick list intends the entire
  active set, subject to actual hidden/locked state. Same-set picks can
  toggle; the last pick stays. `pick_more_submeshes` refuses another
  texture set. Mesh/texture-set flag changes are real undo steps through
  `change_look`; inherited set flags are not mistaken for mesh flags.
- The paint roles are **Color (0), Roughness (1), Metallic (2)**. Imported
  normal-map/occlusion roles 3 and 4 are not equivalent editable paint
  tiles. The active role supplies the currently shown layer metadata.
  Color, Roughness and Metallic keep independent pixels and history;
  `State::choose_channel_with_panel_choices` and `follow_layers`
  propagate topology/settings and preserve each receiver's own sample
  encoding, profile, retained pixels and valid choices. An ID may match
  between roles because structure is shared, but it is not permission
  to write another role's pixels.
- `choose_channel_tile` / `leave_channel_tiles` make real history
  steps (including coupled steps across roles), unlike a fabricated
  UI-only channel switch. Desktop `channel_tray` selects a layer, then
  chooses its tile and follows the channel's brush colour. It marks the
  current row's selected tile only when `channel_tile_chosen` is true.
  Row selection while a channel tile is active can explicitly leave the
  tiles and return to Color. The new inspector calls the actual tile API
  only for a **current row in the same channel**; all multi-route and
  colour-changing transitions are declared host-required.
- `Layers::open_mesh` resets the channel and tray to Color/no chosen tile
  on a different set; it then chooses the real set and mesh.
  `follow_picked_mesh` tracks viewport selection and clears a tray whose
  part changed; `follow_channel` retains the real prior per-channel HSV
  and restores the selected channel's brush colour (scalar roles start
  black), including undo/redo and viewport selection. These operations
  are not interchangeable with unqualified `set_model_channel`.
- `replace_material_map` actually stretches and writes supplied pixels;
  the desktop file-dialog path is not a safe generic inspector action.
  `capture_shared_model_layer_delete` / `delete_shared_model_layer_reviewed`
  bind a destructive confirmation to the exact session, part, channel,
  revision and layer with a one-use receipt. No such action or image
  transfer is implemented here, and no arbitrary image mutator is
  dispatched. Raw model thumbnail/source APIs remain a separate render
  lane; no fake image or current preview is shown.
- `State::follow_tile_step` and linked material paint handling in
  `scene3d.rs` administer their own coupled history and preview.
  A Color stroke can own linked Roughness and Metallic targets; do not
  recreate those independent brush writes from layer UI state. The
  inspector neither opens linked paint nor edits material sources and
  channels in a loop. It submits ordinary metadata actions once on the
  actual active scope. Core owns linked material propagation.

## Host export/integration

1. Export `pub mod model_layers_panel;`, alongside `layers_panel`.
   Create a single `model_layers_panel::Inspector<CanvasSession>` bound
   weakly to the already owned model session. Use the same serialized
   input/action owner as the 2D adapter. Do **not** create a second
   `CanvasSession`, or use the 2D inspector for an opened model even when
   it is shown flat. If the session isn't a model, this inspector returns
   `NoModel` and clears its authority.
2. Read `Snapshot::materials`, then `meshes(material)` in native order.
   Use material and mesh `element_id` values for stable GPUI identity.
   Show distinct local vs inherited hidden and locked states and actual
   pick/intended markers. Use the active material's `rows(material)`
   exactly once; other materials return `WrongScope`. Each row key has
   session owner, part, actual channel and local layer ID. Parent/level,
   expanded, selected and checked fields distinguish group nesting,
   mask owner, selected/current/picked and visibility. Use `label` as a
   semantic textual description; visual grouping and keyboard/native
   accessibility bindings are the shell's job. Do not duplicate rows
   under every alias mesh. The snapshot has no inactive-channel pixel data.
3. Create the selected row's real channel tray with `tiles(row_key)`.
   Each of the three roles has its actual label, selected state, and
   enable/refusal result. Do not draw a rendered image from that status.
   Use `*_enabled` on controls and typed `*_request` on activation; disabled
   routes have meaningful reasons, not inert success. Preserve disabled
   controls and labels for a later real host. Row/mesh/material requests
   are sealed to the immutable snapshot stamp.
4. Treat `Context::Ready` exactly as the 2D inspector does: no pending
   core input, open stroke, layer slider, transform, text, editor,
   placement, history operation, or outstanding actions. The model
   read also refuses editing while `model_picture_box` is present.
   Do not sample by switching materials or channels. The actual adapter
   checks scope, model, choices and revision before/after its read,
   since channel changes can occur without an increment to layer
   revision. Read only on meaningful owner/frame updates, not every
   row's paint/layout. On model or flat-mode change, invalidate both
   inspectors, finish dispatcher cancellation, stop the old editor's
   gestures and discard its requests/drafts/trays before switching.
   Recreate on new session, refresh on a verified owner transition.
   Dropping/cancelling a draft submits no operation.
5. `execute` requires the same stamp, exact live read and ready
   context, then consumes one typed call on the active owner. Every
   submitted call invalidates the snapshot. Bool/Option core refusals
   return failure. Void mesh/material/tile operations additionally
   require post-read evidence for the exact promised effect. When
   application or post-read certainty is lost, report `Uncertain`;
   do not auto-retry or manufacture rollback. Always reread the actual
   session after submission, even when refused. The active mesh array
   remains the core's, not a second mutable selection.
6. For later host qualification: on a requested cross-set mesh open,
   validate actual set/index again, invalidate, perform the real
   channel/mesh transition in the desktop order, clear old tray, verify
   new part/channel/picked owners and perform the true channel-colour
   synchronization before publishing new UI. For a tile on another
   channel, validate the exact row/current owner, select the correct
   layer if necessary (do not proceed if selection fails or target
   changed), choose that tile through `choose_channel_tile`, then
   follow channel colour and rebind active row/tile. To select a row
   when its tile is chosen, follow the desktop leave-tile order and
   verify the selected row before further actions. Do not leave a
   partially completed transition labelled as success.
7. History remains host-required: use the shipping desktop ordering
   for modal crop/guide/transform/text and core history, then follow
   restored mesh/channel choices, shape, colour, selection notices and
   linked paint state before reading the next snapshot. Invalidate
   earlier requests before history moves even if the local numeric
   layer ID appears again. Never add a second undo stack or step
   directly through parked channel canvases.

## Verification and limitations

Eight new pure tests exercised duplicate names, a shared material stack,
mask parent/nesting, hidden descendants, distinct owners and same-ID
rows, external material and channel/flat changes without revision
changes, unsupported operations and placement, no duplicate submissions,
exact direct calls, cancellation and unverified void results. They ran
with the eight existing 2D inspector tests (16/16 total) via a tiny
standalone test crate that imports the two real experiment modules.
Run `cargo test --lib model_layers_panel` in the experiment with its
dependency closure when available, or use a temporary Rust test crate
with path modules for `src/layers_panel.rs` and
`src/model_layers_panel.rs` and run `rustc --edition=2024 --test`.
The feature-gated adapters and tests were metadata-compiled using a
signature-only fixture generated from the exact shipping core source
(structures and signatures extracted, not inferred; method bodies were
deliberately absent). That is a source contract check, not a real-core
or native binary build. A gated real-core unshown tiny OBJ test is
included for duplicate names/material-scoped local IDs, same-set mesh
picks, and external role/part transitions. It was not run during this
lightweight lane. Later gates: actual optional-core build/test, real
linked brush and tile undo/redo, channel colour memory, material view
focus, mesh visibility and lock undo, native input/render/accessibility,
and exact rendered thumbnail receipts. No unsupported role transition,
model preview, linked native material stroke or photo overwrite is
claimed by this increment.
