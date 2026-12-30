# Layer inspector integration qualification

Audited exact GPUI experiment commit
`589086ac697e4d34991c7d99a284b59059abcb54`, tree
`fceca23f83ba4864ab102d6c36036de1a456f283`, and shipping reference
`d50048b7ac60c95b6b689991c2b41ea0143e9b2b`. Forge 2.30.0 was verified.
This adds external-crate integration contracts, not another inspector,
application controller, or history engine.

## Actual surfaces and scope

The experiment exports the 2D/model snapshots, layer content view,
property editor, and reorder proposal modules (`src/lib.rs:23,37,54,72,94`).
`layers_panel.rs:451–456,547–602` and
`model_layers_panel.rs:704–729,776–806` own actual request admission,
epoch/session checks, revalidation and receipts. The view plans use
real `Snapshot` constructors/row iterators and create the existing
sealed requests (`layer_inspector_view.rs:397,567`).
`layer_property_editor.rs:272` suppresses only the replaced controls
of the exact selected row; its one-use bank and rename leases do not
implement a second layer stack.
`layer_reorder_view.rs:739–789` provides only a reviewed
host-required proposal; the history and structural host routes remain
explicitly unavailable in these inspectors.

Shipping core source uses top-first rows
(`crates/core/src/layers.rs:607`), actual current/picked semantics
(712,754), real layer opacity/blend/rename (1352,1384,1496),
whole-unit reorder (1073,1208), model ownership and tiles
(`scene3d.rs:2826,2887,3312,3332,3583,3607`).
The integration fixtures retain that read shape: nested groups,
adjacent mask above paint owner, duplicate names/IDs in distinct
model scopes, and actual typed channel roles. They are supplied
read metadata, not a mock mutable painting engine. Recorder sources
only return metadata and record exact typed calls; their apply
methods do not change opacity, visibility, selection, topology,
history, pixels, tile state or other source properties. Explicit
new source observations in tests are independent publications.

## Exact shell binding audit and blockers

- `src/main.rs:37–57` stores the generic native canvas connection,
  not a layer controller. `main.rs:343–355` supplies Gallery Files
  or delegates independently owned panel content to
  `link.host.panel(panel)`. `main.rs:357–382` mounts a provided view
  or accurately renders **No native controller**; availability in
  155–161 is tied to a real provided view. There is currently no
  production `main::native::Host` implementation constructing the
  native layer view, in the exact tree. The generic host protocol at
  674–695 includes `panel(&self, panel) -> Option<AnyView>`, not a
  qualified layer dispatch yet. This is the intended integration seam;
  adding a second session/controller or a placeholder that reports
  availability would be wrong.
- `document_session.rs:485–535` owns the live document, token and
  private core Arc on its serialized owner. `frame_source` explicitly
  grants only a renderer weak handle, not UI history/input/save
  authority (526–535). Its ordinary `snapshot` (537–561) gives current
  layer ID/name, revision and general status, not the complete
  layer/model snapshot required here. `document_worker.rs:71–119`
  has generic Snapshot/Input/Frame/History/Save/lifecycle commands
  and receipts but no typed layer inspector snapshot or execution
  message. Do not use the frame weak handle on GPUI thread or encode
  layer edits as raw pen commands to bypass that missing worker
  seam. Existing `DocumentSession::history` (603–624) is a separate
  core history boundary; the full desktop app modal/editor/channel/
  color restoration still requires the appropriate real host.
- **Concrete transport block at this exact preimage:** compile-time
  positive assertion proves `ViewPlan`, `Ticket`, and both existing
  sealed Request types are Send. A separate expected-failure
  `send::<PropertyPlan>()` metadata probe produces E0277 because
  `PropertyPlan` contains `EditHandle(Rc<RefCell<Bank>>)`
  (`layer_property_editor.rs:219`). The layer inspector and actual
  snapshot must stay on serialized owner; its property plan cannot
  currently cross the worker channel to GPUI thread. Resolve by
  sending a detached immutable one-use payload of the already-issued
  worker-originated tickets, then creating UI-local edit handles;
  do not reconstruct model stamps from numeric IDs. This is a
  separate minimal implementation fix, not a change hidden in
  integration tests.
- `ArtworkRename` has exact public generation keys. Model async
  rename and reorder proposal lease require the exact borrowed model
  snapshot (private stamp); no owned late model rename/structural
  action transport should be inferred from revision, part or name.
  A later opaque reviewed owner lease is needed for cross-thread
  delayed actions. Structural and history actions stay disabled
  until the real application host is integrated.

## Lightweight results

Run `cargo test --test layer_inspector_integration` when the actual
experiment dependency closure is ready. For this isolated lane a
tiny Rust library imported the five **exact tree** layer modules and
used a signature-only GPUI fixture previously source-reviewed from
pinned GPUI 0.3.0. The external test crate imported the real public
APIs, not substitute inspectors. Eleven new integration tests passed
plus 39 existing unit tests from those exact modules. Formatting and
the integration test's denied Clippy lints (warnings denied) passed.
The expected-failure transport test produced the exact E0277 noted
above; no failing test was inserted into the ordinary suite.

Coverage: genuine top-first nested mask/group read metadata;
distinct current/picked/lock/visibility; shared material alias rows
only once; opacity gesture + stale competing view request + exactly
one recorded core operation; suppression of duplicate prior property
controls and unique IDs for independently mounted views; old rename
stamp and same-source foreign inspector; unpublished source data
remains unchanged by the recorder; core refusal consumes admission
without optimistic UI or duplicate command; hidden selection and
masked/locked current refusal; model scope changes without revision,
same local ID in different role/part, borrowed model rename and
reorder refusal of newer owner; same-channel void result reported as
Uncertain if actual readback does not confirm; structural reorder and
undo/redo explicitly HostRequired and never applied. No test calls
native rendering, mutates a real artwork, or implements fake layer or
undo effects.

## Real acceptance gates before native enablement

1. Bind inspector instances to the same serialized actual document
   owner as input and editor actions. Add typed worker requests/
   responses for immutable view payloads and original scoped tickets,
   with exact session/generation checks. UI must never call core
   directly on an independent Arc. Retire/rebind both inspectors
   on owner switch, and cancel every view property/rename/drag
   lease before refresh, modal/history, selection or channel switch.
2. Mount the actual layer panel provider in the existing Studio Host
   / dock/drawer registry; publish availability only with a real
   owning view and dispatch. Wire width via actual measured layout;
   remove inline properties for the expanded property editor. Route
   name editing through the real text editor and bound stamp; do not
   enable delayed model rename without exact immutable authority.
3. Run locked dependency build and actual core integration tests,
   including the separately owned `layer_history_contract` on
   shown-canvas opacity/blend, masks/visibility/current/picks,
   rename, refusal and undo/redo. Re-run actual model shared-set,
   role/part switching and linked material history and brush colour
   synchronization. A real bool/Option/void readback must reflect
   actual operations; no fake worker or shadow document.
4. Native window acceptance: narrow/wide mounted layer panel, full
   labels and actual control hit/focus/keyboard/accessibility in
   dock/drawer. Press/release and focus loss across layout/
   selection/snapshot changes must cancel. Opacity is a single
   commit, not a duplicate plus/minus path or live preview. Check
   screen reader labels, tab sequence, disabled reasons and actual
   Increment/Decrement; verify GPUI paint/overlay clipping with real
   geometry. Do not count fixture metadata typechecking as this
   native runtime gate.
5. Structural drag stays unavailable until real shipping
   `RowDragging::moved`/owner geometry and full actual
   `moving_with`, private/lock/group admission are integrated.
   Confirm no hidden/cyclic/mask/repeated/cross-material action,
   then accept one qualified actual drop and one real core undo
   step. With no structural host, the existing proposal/indicator
   cannot mutate or report success. Same principle for modal-
   aware history and native text actions.

Current result: the cross-module pure contracts are qualified;
real layer panel provider, worker transfer, real-API feature build,
native input/render/accessibility and shown-core history gates are
not claimed by these tests.
