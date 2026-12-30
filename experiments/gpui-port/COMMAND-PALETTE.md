# Command search and admission

The isolated palette model is a catalog and modal input contract, not a
replacement for the desktop's action implementation. Its reference is the
qualified Menrva tree `d50048b7ac60c95b6b689991c2b41ea0143e9b2b`, specifically
`desktop/src/ui/command_palette.rs`, `desktop/src/actions.rs` and the
`Interface::key_shortcut`, `Interface::run_action` and `action_showing`
methods in `desktop/src/ui.rs`. The experiment base is GPUI tree
`78faf928675e86dc0e588e90f8dcf98e3a678078`.

The 96 catalog entries are the union of the desktop's standard command rows
for model and 2D artworks: 13 key actions, five file actions, three special
panel targets, and 75 action targets (including all ten view studies).
Export types and flip/rotate directions retain their payloads; model PNG,
layer PNG and flattened PNG are not aliases. IDs identify operations, not
labels or filtered row indices. They are local palette IDs, not plugin API
names. Default shortcut labels are just search metadata, not a user's
current bindings or synthetic keyboard events. English label and description
keys are explicit; native localization and translated aliases are a later
host responsibility. Toggle titles describe the operation without asserting
its current checked state.

## Availability and routing

Keep all 96 entries searchable, including unavailable commands. The desktop
omits unavailable rows; the experiment shows them with a precise reason.
Conditions reflect the desktop's model/2D menu variants, pasteable
clipboard, drawing guide, allowed layout editing, time-lapse recording
existence, SVG availability and view-study availability. Normal view is
always a meaningful study choice. Undo and redo additionally require a
current history possibility; obtain that from actual core/controller state.
The host must then qualify every exact target, not simply a category or
command family. In the current experiment no native action host is wired, so
the catalog claims no executable commands.

The action routes must preserve the actual desktop semantics:

- **Key:** `KeyIntent::app_command` (with core-adapter) gives an actual
  `menrva_core::AppCommand::Key` and `KeyShortcut`. The desktop restores
  hidden bars for Actions, Colours or Layers, asks the plugin dispatcher,
  executes the exact keyboard semantic handler if permitted and calls
  command completion. Undo, redo and tool changes have additional real host
  behavior. A direct core `undo` or fabricated keypress is not equivalent.
- **File:** the shipping palette queues `ui::Action::{New,Open,Save,SaveAs,Gallery}`
  for its outer application. Respect native dialogs, document saving and
  session replacement; do not interpret an intent as proof of a completed save.
- **Panel:** the desktop restores hidden bars and opens the brush or color
  popover, choosing Munsell or the palette mode where appropriate.
- **Menu:** the named action and payload mirror `Act` from the real
  desktop rows. The page variant restores bars, opens Actions and selects
  the requested page. Other entries go to the existing action semantics.
  `StudyIntent::core_study` maps exactly to the shared core view study when
  enabled; the host still owns the full action.
  Opening a dialog is not its eventual export, import or artwork mutation.

Scopes distinguish window/workflow requests from artwork requests but neither
can bypass a valid canvas owner. Dynamic plugin control/export indices,
plugin transient actions, unsupported camera/AR rows and arbitrary pointer
coordinates are intentionally outside the static catalog, as in the
desktop command palette's allowlist. A later plugin catalog must have its own
stable IDs and authorization, not hidden indices or strings routed into
these targets.

## Focus, lifetime and action receipts

A long-lived `Palette<SessionToken>` belongs to the same serialized input
owner as the viewport. On the desktop the gate requires idle input, an
empty command queue, no pending workspace request, no typing/modal,
editing/crop/guide/transform/text/other open mode, no held or dragged pen or
layout, no plugin keyboard capture, and a visible canvas. The native host
combines those actual ownership conditions into the six explicit readiness
fields. These are affirmative, false by default. They must be sampled again
before a palette activation, with the palette itself excluded from the
"other modal" check. A consumed input stream or empty returned batch alone
is not proof of quiescence. The model does not cancel strokes, claim focus or
infer these facts.

Opening from actual canvas focus obtains an epoch ticket; the native
widget must acquire search focus, handle the platform's
Control/Command+Shift+P, and route all palette events exclusively. Query
changes preserve the selected command if it still matches, otherwise
choose the first match. Rows have query-revision and open-epoch tickets
rather than indexes. A stale pointer or keyboard row cannot target a
reordered list. Enter on Close closes, Enter on a focused row refers to
that row, and the search accepts Enter only when a candidate exists.
Repeat Enter is ignored; Escape wins over simultaneous click/Enter.
When the current action is disabled, the palette stays open for another
choice and the host receives no call.

The model checks the active opaque owner and epoch before any request,
then the current readiness and exact per-target availability before
invocation. The host still must validate its current session and state
when executing the synchronous invocation. A native asynchronous bridge
would need a separate, generation-bound, one-shot receipt protocol, not an
optimistic Applied result. Applied means the action's relevant semantic
effect happened; Refused means no effect; Uncertain means do not replay.
Every invocation consumes the modal before calling the host, regardless of
receipt. No duplicate activation can be caused by another event or delayed
row callback from that opening. Reopen requires an explicit new epoch.

The Closing state continues to shield canvas input through the entire
close turn. Native focus loss or artwork/session eviction calls cancel for
the old owner, then release only once focus and input have actually
transferred or been revoked. The old generation cannot release a newer
modal. A window host must not restore canvas focus to a different document.
Do not recreate the model or reset its epoch while stale callbacks can arrive.

## Verification boundary

The standalone module tests cover identity uniqueness, exact direction and
export payload distinctions, stable deterministic query ranking, history
and document conditions, all-target unavailability without a qualified
host, stale row/session and readiness changes, explicit refusals, focus,
cancellation precedence, repeat Enter, close-turn shielding and exactly
once invocation for all three receipt outcomes. The source-only feature
test uses the actual core enum declarations, not the full core runtime.
Native GPUI rendering, accessibility, focus transfer and actual application
actions are still unqualified. No shipping desktop module, dispatch module
or native focus implementation is changed here.
