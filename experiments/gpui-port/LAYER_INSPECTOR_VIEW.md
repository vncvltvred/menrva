# Concrete GPUI layer inspector content

This increment starts from the integrated experiment
`c1da018628968f32c19985e5618889a6563a4665`, shipping reference
`d50048b7ac60c95b6b689991c2b41ea0143e9b2b`, using the existing
`layers_panel` and `model_layers_panel` snapshots. Forge 2.30.0 was
checksum-verified. The native functions are concrete GPUI 0.3.0
elements, not a screenshot, HTML imitation, or another document model.

## Mount and dispatch

Export `pub mod layer_inspector_view;`. On the content host, build
`Geometry::new(allocated_panel_width_in_logical_points)` and choose
`artwork_view(namespace, geometry, &artwork_snapshot)` or
`model_view(namespace, geometry, &model_snapshot)` from the actual
bound owner. A model viewed flat is still a model. The namespace is a
stable, unique mount name (for example, a specific inspector/drawer);
do not put names of layers or translated button labels in it.

Call `native::render(plan, Tokens::DARK, dispatch)` and place it in the
host's bounded flex region. The result is a real scrollable element
tree. Theme tokens are replaceable by the shell. The plan contains only
presentation fields and one-use existing inspector requests. It does
not allocate a core session, pixels, a history stack, or fake
thumbnails. It consumes the plan into the native element tree.

`native::Dispatch` is `Rc<dyn Fn(Ticket, &mut Window, &mut App)>`. Connect
it to the existing serialized inspector owner. Match `Ticket::Artwork`
and `Ticket::Material` and send the **contained original request** to
the appropriate inspector's `execute(request, actual_context)`; do not
generate a new request against the current document when an old click
arrives. Handle the actual outcome and refresh only once the operation
settles. When mounted from a native UI thread which is not the actual
canvas owner, dispatch through its existing queue; a redraw is not an
execution receipt. On focus loss, model/material/channel change, owner
transition or dismissal, cancel pending pointer/keyboard activations
and invalidate prior inspector snapshots using the established input
and focus barriers. On session replacement, recreate the inspector and
remount its content. Stable element identity is not a substitute for
that cancellation protocol.

Every action shown is derived from the exact snapshot admission.
Unavailable controls carry the concrete reason and no ticket; narrow
panels omit controls and display a widen notice. Visible/picked/current,
locked, inherited mesh state, shared material and selected channel
labels are not colour-only markers. The row name can be duplicated;
identities use actual existing row keys and control suffixes. The
artwork panel controls anchor to a real lowest-ID visible row in the
session (not a parsed name); model panel and mesh/material action IDs
include the actual active material/channel while mesh and material row
identity remains stable. Rows use the already scoped identity from the
underlying snapshot. The original sealed request epoch is still checked
at dispatch. If the lowest visible artwork ID changes, its panel
controls conservatively get new identities.

## Content and limitations

The artwork view presents the actual top-first rows, group disclosure,
mask nesting and selected/current/picked distinctions, background
visibility, Add paint/Pick all/Group picked and scoped row selection,
pick, visibility, fold, lock, solo, add mask and ungroup. On a current
non-mask row, opacity ±5 percentage points is a committed one-shot
request; blend previous/next uses the real core-provided mode order and
ID. Endpoint controls are disabled. This is not the desktop live
slider or inertial picker. Rename is explicitly unavailable until a
real text editor host preserves the reviewed snapshot identity. More
layer controls and destructive actions belong to the existing action
admission stages; don't imply they are mounted simply because their
core functions exist.

The model view presents each actual material and its real meshes in
order, then its active material's genuine layer stack exactly once,
with shared-material markers. Inactive sets have no invented layer
rows. Mesh selection and mesh/set lock/visibility use the actual
model snapshot routes; the active material row uses the scoped layer
routes. Tiles represent Color/Roughness/Metallic choices for the current
row with the real selected role. Cross-set, cross-role and select-then-
tile routes remain visibly disabled where the channel-colour transition
host is absent. No channel pixels, previews, destructive map actions
or linked brush operations are fabricated. The application retains the
history owner; this component has no independent undo/redo controls.

The geometry plan uses a 44 logical-point minimum action target,
stacks buttons from 144–219 logical points, wraps them at larger widths,
and suppresses interactive controls below 144 logical points. Group
indentation is bounded by width (max 48 points), not multiplied without
limit for deep nesting. Full nesting remains in semantic row text.
The default theme's muted text contrast against its five provided
surface colours calculates to at least 5.39:1 (ink at least 8.39:1);
these are palette calculations, not a native screen audit. No status
depends on that colour distinction alone.

## Native accessibility API audit

Pinned GPUI source `gpui-0.3.0/src/elements/div.rs` was reviewed:
`id`, `role`, `accessibility_id`, `aria_label`,
`aria_description`, `aria_selected`, `aria_expanded`,
`aria_toggled`, `tab_group`, `tab_index`, `focus_visible`
and `on_a11y_action` are real available methods. GPUI's built-in
`on_click` maps focused Enter/Space key-up to clicks only with the
matching focus generation; the component does not synthesize a second
keyboard callback. Native mouse and keyboard clicks share a one-shot
ticket with the explicit AccessKit Click handler. The latter does not
need to synthesize a pointer location in the layer list. An enabled
button consumes its event even if its ticket was already used. The
ticket is taken out of its slot before host code runs; reentry cannot
submit it twice. An unavailable control is instead a labelled Group
with a concrete reason, no click action, tab stop or focus registration;
the pinned fluent API does not provide a standalone disabled-state
setter. Rows are labelled groups with textual states and actual
expanded semantics, not a claimed full keyboard-roving ARIA tree.
The shell's existing native focus owner remains responsible for window
navigation and focus restoration.

## Evidence and qualification

Seven view tests exercise bounded geometry, discrete control endpoints,
stable keys versus actual scoped authority, current/picked/locked/
visible status, one-use slots, stale snapshots, never-actionable narrow
and busy controls, and material/channel refusal including equal IDs.
Run with the underlying eight 2D and eight model inspector tests:
23/23 lightweight tests passed. The standalone harness imported all
three real modules, with a **signature-only GPUI fixture** matching the
source-reviewed methods; no window was opened and no real GPUI or GPU
runtime was exercised. The real native element source was type-checked
against that fixture, formatted, and checked with the experiment's
denied Clippy lints and warnings denied. This does not replace a native
locked dependency build. Required later gate: actual GPUI crate
compilation, real window/UI layout at narrow/wide widths and deep
nesting, keyboard/assistive click delivery and focus loss, screen
reader role/labels, host dispatch to the real core, and linked model
history. Do not report any of those runtime gates as passed on this
fixture alone.
