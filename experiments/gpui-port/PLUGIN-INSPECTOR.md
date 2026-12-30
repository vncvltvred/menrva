# Installed plugin inspector

This is a native GPUI projection of Menrva's installed plugin inventory,
not a store, downloader, settings editor, command console or general code
runner. The shipping reference is `d50048b7ac60c95b6b689991c2b41ea0143e9b2b`;
local experiment base `5dc74d0ad089239cdc087e6c6b9b1a1b2a65d618` (head
`178781fc80841e1da75ea51fa7e3a17230723937`). The actual reference is
`crates/core/src/plugins.rs`, `plugins/v2.rs`, `plugin_api.rs`,
`plugin_host.rs`, `plugin_commands.rs`, `commands.rs`, and
`desktop/src/actions.rs`, `actions/folds.rs`, `ui.rs`.

## Source inventory and displayed state

The real public `Plugins::plugins()` gives installed records including
manifest source, version, publisher, capability parts, actions, controls,
features, artwork/layer kinds, on/off/problem/held-back status and API
version. `Plugins::commands()` returns the app command API followed by
currently registered plugin commands across running v2 hosts.
`Plugins::placed_actions_in(place)` gives actual displayed manifest actions
or Rust-only registration-bound `OwnedMenuAction` receipts, separately for
the seven actual PluginPlace variants. The core's card projection may
include cached last-known v2 settings/menu labels while a plugin is off or
starting. A label, an enabled switch or a command name alone is not proof
of a live callback.

With core-adapter, `core_adapter::Capture::read` accepts the *existing*
owned plugin manager. It reads those APIs, restricted state, pending safe
mode and generation; it does not create a store or load any files, and never
calls a plugin action or command. Reads are bracketed with public generation
and restricted/safe-mode checks; the result is still not an atomic snapshot
of every runtime registry. A conflicting/orphan callback, duplicate plugin
identity, stale generation or oversized capture produces a typed error
rather than a fabricated inventory. The shell should refresh after a
registry change. It must not substitute the bundled manifest list for the
actual installed records: that could start plugins or misstate the user's
configuration. No actual user installation inventory is claimed from these
source-level tests.

The projection separates app-command API entries, registered plugin-owned
names (`<plugin id>:<name>`, exactly matched against installed ID), and
unmatched names. Duplicate command names are explicitly ambiguous.
Commands include their real group and argument metadata but are
inspection-only. Installed plugins sort deterministically by case-folded
display name then exact ID; search retains the shipping name/description
matching behavior while including publisher, version, exact identity and
actual action or registered-command names/groups. Category filters expose
manifest hooks, filter and brush-set parts, artwork/layer kinds, action
availability records and registered command inventory. Separate views
expose app command API or unmatched command names. Pages are 32 rows, with
explicit counts and typed Previous/Next; no overlarge native result tree.
There are upper bounds on capture record counts (8192 plugins, 65536
actions and commands); oversized inventory fails explicitly rather than
hiding records. Selected plugin detail is a bounded metadata summary, not
a duplicate copy of its action list. No selected file/folder locations,
texture pixels or plugin private data are copied into the presentation.

Enabled, Off, Problem and Held back describe actual core status.
File/Catalogue reports import source, **not trust**; Restricted mode's real
core `held_back` value is authoritative. A v1 plugin's declared legacy
permission labels describe its imports, not a new authorization policy.
The permission enum resides in a non-reexported module in this baseline,
so the adapter maps only its exact known Debug variant spellings to
informational labels (unknown variants remain unknown). V2 has broad artwork
and own-file capabilities; the UI shows the shipping full-access warning
and observed network-switch boolean when present, not inferred domains,
credentials or grants. No setting, network or permission is changed by
this surface. The private host idle method accounts for startup, busy work
and queued messages, but it is not an exposed Plugins inventory API.
Enabled does not mean idle. Host qualification may report its own current
busy/input state; the projection does not invent runtime idle.

## Exact callback custody

The shipping art-plugin card uses its named manifest action (or V2 cached
card label) only when on and problem-free. Manifest/named actions are
explicitly unavailable for execution by this inspector: there is no
registration-bound public receipt for them. The core `run_action` or
`run_command` APIs search current names and are not invoked here. Similarly
bare `CommandInfo` entries are read-only; their names and empty argument
list do not authenticate a current registration. No JSON arguments or raw
command runner is supplied.

Only one exact, live, unambiguous registered **Card** menu action can
receive a qualified action-request ticket. Other placements require their
actual owner (current layer, frame, pen position, adjustment/canvas or
Layers panel) and are shown with explicit refusal rather than inventing
coordinates or context. The detached route records the actual menu and
target registration pair. A menu registration may refer to an app action
or missing target with zero target registration; presence of a receipt is
not a guarantee of successful execution. The real core admits or refuses
the precise live callback at dispatch. The actual core owned-menu method
checks current active CanvasSession, editor state, current weak hosts and
menu/target registration, and queues a v2 callback (not proof that it
finished). Only the existing qualified application action owner may
perform that route after an explicit installed-action click.

The view checks current installed plugin ID/version, exact action
descriptor and registration; held-back/off/problem, safe-mode decision,
missing artwork, open editor, input ownership and host capability reject
the request. Under Restricted mode, the host must explicitly qualify
actual allowed provenance; File/Catalogue is insufficient. Unqualified
host, busy host and unknown/ambiguous/cached routes yield explanatory
unavailable rows. Generations and the actual owner are freshly rechecked
in the gate before any action admission. A current request consumes the
publication before returning its non-cloneable Accepted value. No
automatic retry or duplicate callback can retarget the operation.

A core-adapter Capture retains only the original weak registrations for
Card callbacks. `take_registered` verifies the same manager, current
generation, restricted/safe mode, plugin ID/version/on/problem and current
exact menu/target registration, then removes the original receipt.
It returns a non-cloneable BoundReceipt retaining accepted owner,
identity, manager and generation. Immediately before the actual existing
owner dispatch, `into_owned` verifies the same owner and manager/state.
The host must still ensure the same live CanvasSession; the existing core
owned-menu route performs final callback admission. The inspector and its
adapter **never call that runtime method** or execute plugin code. A changed
registration is not a renamed action, and re-registering an identical
label changes the native action focus identity.

## Native presentation

The reusable GPUI view is an ordinary shell-owned inspector, not a separate
action or focus owner. Register its visible eligible controls with the
existing window focus registry using a distinct panel/modal semantic owner
epoch. The component accepts the actual search editor entity and the exact
registry FocusHandle; an unavailable editor has an explicit read-only
notice, no simulated text field. The host submits committed query text,
not IME preedit or raw keys. The view has tabs for installed categories,
a bounded plugin page, and selected About / Actions / Commands details;
app/unmatched commands are separate inspection tabs. Read-only command
rows have no focus/activate route. Disabled action rows have visible
refusal reasons and no native focus/action handle. Inert duplicate
descriptors have presentation-only element IDs, never action identities.

Every actionable control has a generation/publication-bound typed Request
(inspection navigation, exact callback ticket or focus). The host
validates the current View before applying navigation or redeeming its
single native focus admission, then freshly requalifies any callback via
the gate and original receipt store. The view ignores all GPUI synthesized
Keyboard clicks; the existing focus owner accepts keyboard activation
once. Mouse/touch and assistive events preserve origins and use the same
host callback. No shortcut is installed in the inspector or palette.
Host-supplied scroll handles reveal actual keyboard/assistive focus in
bounded pages without pulling unrelated repaints back to selection.
Compact layouts stack the two panes, with an explicit too-small error
rather than inaccessible tiny targets. Real native layout/font scaling,
focus, IME, accessibility and application command receipt integration
remain qualification gates.

## Verification boundary

Seven new standalone tests plus the exact prior focus model suite pass
(21 tests): sorted/filtered actual-shaped inventory, complete bounded
pagination, cached vs registered actions, ownership/duplicate/orphan
checks, restricted/safe/busy/editor/no-artwork refusal, replacement
registration and stale/duplicate admission, and existing native focus
model one-shot receipt routing. A read-only source-declaration/signature
fixture checks the core-adapter compile against the exact public data
shapes and tests original weak-receipt custody (22 combined); its runtime
class is deliberately a harmless fixture, not a built core or running
plugin. Strict repository Clippy, formatting, source checks against the
exact shipping Git objects and pinned GPUI/AccessKit source passed.
The native GPUI module is source-reviewed, not compiled or rendered in
this increment. No installation, network action, permission change, or
arbitrary plugin execution was performed.
