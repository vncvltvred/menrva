# Native command palette surface

This increment presents the existing command palette model as a real GPUI
modal component. It adds no command implementation, keyboard registration,
independent text editor, document state or focus registry. The base is
local GPUI tree `fc66e5d0728cc078b80438a054dcb9bb3688978a` (head
`260fa55932803c476e0fd78a4afc1b96d55b67b1`); the shipping reference remains
Menrva tree `d50048b7ac60c95b6b689991c2b41ea0143e9b2b`.

## Projection and visual design

`Presentation::capture` consumes the actual ordered `Palette::rows`
and selected command, resolves each sealed row ticket against the existing
catalog, and reads actual host availability. The projection has no second
search algorithm, no current-row index that could retarget an action, and
no optimistic artwork mutation. It displays all matching commands, even
disabled ones, the number available, specific refusal reasons, a meaningful
empty state, and default shortcut labels (not claimed live rebinding).
English labels are the catalog's current labels. Localization can change
them without changing command identity.

The centered charcoal dialog uses warm ink, one restrained crimson
selection fill, and a teal keyboard/assistive focus border. The two states
are deliberately separate: selecting a search result does not itself move
native focus; focusing a list row does not silently change the search's
selected command. The result list is the scrolling region and remains
bounded by the modal body; title, search/notice, count and eligible close
control remain outside that region. Each row carries a title, category,
brief description and default shortcut hint, plus a specific visible
disabled reason where applicable. All rows, including disabled options,
have actual semantic list-option names and descriptions, selected state,
and list position/size. The accessibility label explicitly says
"unavailable" on disabled options; GPUI 0.3.0 does not expose a disabled
ARIA setter, so disabled rows install **no focus handle or action**. The
dialog root and status/list nodes have their native semantic roles. No
live screen-reader announcement or platform accessibility result is
claimed before actual native testing.

The shell passes logical available size to `Geometry::for_body`. The
surface never exceeds that size, with smooth insets and a cap of 640 by 560
logical pixels. In a compact full layout labels and shortcut hints stack.
If 240 by 260 cannot fit, the palette renders only a 44-pixel-minimum close
target rather than clipping a nonfunctional search/list. Below a physical
44 by 44 logical-pixel area the renderer returns an explicit error and the
modal owner must cancel or decline opening; do not trap the user. Actual
font scaling, screen geometry and native layout must be tested by the
integrating shell. The scroll handle is supplied by the owner and reused.
`Reveal` moves it only when the selected or actual keyboard/assistive
focused row changes identity or rank, or when returning from close-only
geometry; ordinary repaints and unchanged availability must not pull a
manual scroll back to selection.

## Identity and native focus contract

The shell captures a `Stamp` from its active opaque session identity,
palette open ticket, real focus/modal owner epoch and nonzero monotonically
advancing presentation frame. It registers `view.controls()` with its
existing window focus owner. Search and Close have reserved semantic IDs.
Row control IDs derive from the fixed command IDs, not row order or
translation. This namespace is collision-checked over all 96 catalog IDs
before any view is produced; a collision is an error, not silent aliasing.

The native renderer takes the registered focus handles and the existing
window focus fallback; aliased/missing eligible handles or an editor
handle that does not match its registry identity are rejected. The
shell passes the current keyboard/assistive-visible focus identity to
paint and reveal the correct row. The returned concrete
`Stateful<Div>` is the modal root, tracking that one fallback and carrying
the Dialog role. Install the existing native focus owner's root capture
on this element once. Do not create another Dialog or competing fallback.

The rendered view emits a sealed `Request` through a single shell-owned
dispatch callback: Activate (the actual `RowTicket`), Close,
RequestFocus, or committed EditQuery. Pointer and assistive events
preserve their distinct origins. The callback must first validate
the current view stamp (`Presentation::validate`), then use the real
native focus owner's generation-bound pointer/assistive admission and
redeem its action ticket, then recheck current view and palette readiness
at the actual palette model call. `Request::control_id` supplies the
precise native focus identity for this route. An assistive Focus event
changes only focus, never an artwork command. The host performs
`cx.notify()` on actual changes and owns cancellation and closing shields.

Keyboard acceptance stays exclusively on the existing focus owner's
capture path (or its explicitly selected single local search route).
GPUI 0.3.0 first dispatches keymap actions, before raw capture, and
synthesizes `ClickEvent::Keyboard` for clean unmodified Enter/Space on
keyup. This view intentionally ignores and stops all synthesized keyboard
click callbacks: the focus owner's accepted one-shot keyboard ticket is
already the activation. Do not install another `bind_keys` shortcut,
raw event callback, or ShortcutGate keyboard-click claim for the same
palette control. Its mouse/touch click callback and AccessKit Click/Focus
callbacks are native but still require the host's current stamped owner
admission. A stale frame/row/disabled selection never reaches a replacement
target. The palette model itself consumes any accepted activation before
invoking the action host, preserving its existing exactly-once contract.

For the search owner, accept unmodified Up/Down, Enter and Escape only
through the single palette-local keyboard path, not both native focus and
a search widget shortcut. Preserve IME/preedit ownership; batch
simultaneous cancel/activate through the model's Escape-first behavior.
Tab moves native focus without executing a command. On opening/closing,
the host must keep the canvas shield and expose only the active modal tree
to accessibility; a visual overlay alone is not proof of input isolation.

## Actual search editor boundary

GPUI 0.3.0 has no ready-made search/text-input widget in its public
components. A real editor uses `EntityInputHandler` and
`ElementInputHandler`, registered with `Window::handle_input` during
paint; the handler owns UTF-16 ranges, marked text, selection, caret,
native focus, clipboard and composition. This view accepts a shell-supplied
real editor `EditorPart { element: AnyElement, focus: FocusHandle }`;
the editor uses the exact registry handle for `view.search_id()` and a
meaningful input label ("Find a command"). Compose the shell-owned editor
entity as the element rather than adding a second input handler here.
The editor's committed-query callback calls `view.edit_query(&text)`,
routes its stamped Request to the owner, and synchronizes the actual
bounded palette query returned by the model. Preedit is not a committed
query. The view caps the request to the existing 100-character model
bound. It never treats raw `keystroke.key` as inserted text.

If no qualified editor is supplied, use `SearchEditor::Unavailable` with
a visible nonempty reason, and no editor element. The component shows
that reason and any current read-only query, not a fake focusable search
field. The available row controls and Close remain usable through the
real focus owner. Close-only geometry similarly omits an unusable editor.
A mismatch between requested qualified status and actual supplied element
is a typed renderer error. A separate native text-editor increment can
supply this interface; do not claim IME functionality from this view.

## Verification boundary

Nine new standalone tests exercise exact model result ordering, availability
and refusal descriptions, stable focus IDs across all rows and filtering,
stale frame/open/session and row revisions, bounded committed query,
geometry across boundary sizes, selection/key-focus reveal behavior, and
an actual existing FocusModel -> current Presentation -> actual
Palette.handle keyboard receipt (one invocation, no click echo). Together
with the exact earlier palette and focus model tests, the standalone suite
passes 30 tests and strict repository Clippy lints. Pinned GPUI source
checks verify the actual accessible roles/action enums, native focus
handle API, scroll methods, callback signatures, IME registration method
and native click synthesis; the same GPUI 0.3.0 source bytes were checked
in both local source archives. No GPUI runtime render or native action
host build has been performed in this increment. Native layout, scrolling
under OS scaling, real editor composition, all focus transitions,
screen-reader output and application action outcomes remain qualification
gates, not results implied by these projection tests.
