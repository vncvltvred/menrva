# Studio menu projection

The shipping egui desktop has the Actions tabs, contextual menus, a
command palette, and keyboard shortcuts; it does not contain a six-heading
operating-system menu bar to copy. This increment supplies a new
File / Edit / View / Layer / Tools / Help menu hierarchy from the **existing**
typed command catalog and exact shipping behavior. The reference is Menrva
tree `d50048b7ac60c95b6b689991c2b41ea0143e9b2b`, particularly
`desktop/src/ui/command_palette.rs`, `desktop/src/actions.rs`,
`desktop/src/ui.rs::run_action`, `key_shortcut` and `action_showing`,
and `crates/core/src/keys.rs`. The experiment base is tree
`647e5918e5e9aa62b0aa19cc039fb398e6646f83` (head
`13cb10fda40264015fa5c78d6bfdeeddd03cf970`).

## A compact, complete menu

The grouping is a presentation decision, not another action catalog.
Each of the 96 existing command IDs appears exactly once; its exact label,
typed target and payload, description, default shortcut and availability
are taken from the prior catalog, rather than reimplemented here. The
initial group order is File, Edit, View, Layer, Tools, Help. Related
inline groups have separators; groups of export formats, time-lapse,
color, drawing guide, input settings, model tools and view studies use
submenus. Separators are between groups, not every individual submenu.
No document operation is inferred by parsing the displayed label.

File contains new/open/save/save-as/gallery, insert and the exact export
formats, including separate model, layer and animation destinations.
Edit contains history, clipboard and artwork modification, while View
contains viewport fit/rotation, workspaces, view studies and visible
controls. Artwork flip is never treated as viewport rotation. Layer
contains the real Layers panel, text and animation/page assist routes.
Tools contains the existing painting, erasing, selection, transform,
brush/color, adjustment, guide, model and input settings targets. Help
contains the existing shortcuts and advanced settings targets. The
shipping Layers panel also has new/duplicate/delete and the shipping Help
area has About/Licences/log actions, but these are outside the current
palette's typed catalog. This increment neither invents them nor removes
them from their existing owner; their native menu support needs separate
qualification. The shipping dynamic plugin controls/exports and other
index-based targets remain excluded. No extra placeholder functions are
presented as available actions.

Everything remains discoverable even when unavailable. Each row checks
the actual palette condition (history, clipboard, model, guide, recording,
SVG, layout or study) and the exact existing action host. An inactive
window, not-ready input owner or missing artwork supplies a separate
reason. In a no-document gallery, only New/Open may be offered if the
real window command owner explicitly supports them; the "Window" metadata
on a Save action does not make saving a nonexistent artwork valid. An
unqualified host has no executable commands.

Checked state is not a locally toggled flag. An observation must match the
authoritative owner and document/request revision. It can carry actual
Paint/Erase selection, Animation/Page Assist, Drawing Guide, Reference,
Size & Opacity sidebar, time-lapse recording, model-flat/paint-through, and
the current ViewStudy. These are observed shipping state fields; legacy
gray view or unknown state is **not** a claim that Normal is selected.
Unknown checkable state is displayed as unconfirmed, never inferred from a
click or default false. The view study choices and paint/erase state have
radio semantics in the fallback. GPUI's OS menu supports a checked bool
but not an unknown/radio-specific builder here, so unconfirmed state is
marked in its label.

## One action owner and one activation

Use a long-lived `MenuGate<Owner>` belonging to the actual window owner;
its nonzero window namespace is unique while any callbacks could arrive.
The host provides the opaque current window/document command token,
revision, ready/active state, document presence and matching observation.
The gate creates a monotonically increasing publication, resolving one
snapshot. Every enabled item has a private sealed ticket; disabled items
have none. Publish whenever the authoritative context/availability changes,
the active window changes, or after consuming a publication. Do not copy
the old observation back as the current revision.

On selection, the existing shared, serialized command owner calls
`MenuGate::dispatch` with that exact ticket and *fresh* context and Host.
The gate verifies window/session/revision/publication including the active
surface, rechecks live readiness and palette availability, then calls the
same `Host::invoke(owner, exact_target)` used by the command palette.
A current activation attempt consumes its publication even if support
was withdrawn, or the host refuses or returns an uncertain receipt. The
menu owner republishes afterward; it must not replay a request. Old native
menu objects and old in-app callbacks cannot activate a new document or
another row. A second legitimate selection requires the fresh publication;
if a native callback arrives before republishing, it is rejected instead
of being optimistically treated as another action. Revoke on cancellation,
window or document loss. This does not cancel strokes or establish
quiescence itself; the real input and focus owners establish those facts.
No host is installed by this module.

The menu uses the palette's semantic action route, not simulated hardware
input. The desktop keyboard Ctrl/Command+0 direct-fit path, for example,
is distinct from the palette's plugin-mediated FitView. No extra
`bind_keys`, raw key listener or OS clipboard action is installed here;
the existing keyboard and text owners remain authoritative.

## Pinned native OS menu API and Linux fallback

GPUI 0.3.0 exports `Menu::new().items(...)`, `MenuItem::action`,
`separator`, `submenu`, `checked`, `disabled` and
`App::set_menus`. `build_os` constructs the actual menu tree using those
APIs, with disabled explanations in the visible label because this builder
has no description/tooltip field. `NativeMenuAction` carries only a
private publication ticket (or none for a disabled item). Its GPUI
Action derive uses `no_json, no_register`, which permits typed direct
dispatch without registering an invocable string/JSON keybinding. A
qualified native shell installs one typed action listener at the real
active command owner and checks `NativeMenuAction::ticket()`; it delegates
the ticket to the one gate above. It must not bind keys to these menu
actions or install OS clipboard equivalents: copying text and copying
artwork have distinct owners. Default desktop shortcut hints are metadata,
not claimed current platform accelerator bindings.

`App::set_menus` replaces application-wide menus, not per-window state;
install/rebuild only from the authoritative active window owner, and
remove previously installed OS menus on a transition to in-app menus only
if that owner installed them. The pinned GPUI app-menu validation
callback calls `App::is_action_available`; Window availability checks
action listeners by **type**, not our ticket's current payload/context.
Therefore it is not sufficient authorization. Populate the static disabled
and checked flags from the current snapshot and always recheck on
activation. The platform may have an older menu open; that ticket is
stale once a new publication exists. No native listener is installed
automatically by `install_os`.

The pinned Linux platform 0.3.0 `set_menus` merely stores OwnedMenu
values in its common state; `get_menus` clones those values. The
Linux package contains no consumer that presents those native menu
values or calls the stored action/validation callbacks. A successful
setter on Linux therefore does not demonstrate an operating-system menu
bar. The conservative default is `StoredOnly`, which selects the
in-app component. Other platform presentation is unverified in this
increment; it uses the in-app default unless a host independently
qualifies the actual native OS menu. The gate chooses one Surface only;
its OS and in-app builders reject the other surface. A native/OS event
echo and an in-app event cannot share an admissible publication.

## Native in-app menu

`Fallback` derives a presentation for the closed bar, compact root menu,
one open heading, or one nested submenu. Desktop width displays six short
headings; narrow width displays a single Menu entry with the same six
headings inside it. The shell provides actual available logical body size;
below 144 by 176 the component refuses rather than clipping unreachable
controls. The bounded panel uses the current charcoal palette, uncluttered
labels, visible menu separators, checked status only as observed, explicit
disabled reason text, and a distinct keyboard/assistive focus border.
A fixed navigation header retains the close/back targets; results scroll
within the menu. `Reveal` scrolls an actual focus row into view (including
separator indices), resets on path changes, and does not reset a deliberate
manual scroll merely because the menu was repainted or republished. The
shell measures actual geometry and font scaling before native qualification.

Register `Fallback::controls` with the one existing window focus owner.
While closed use the workspace scope; while open use its real monotone
modal owner epoch. The native fallback receives the registry's actual
focus handles, and the one modal fallback handle for an open menu. It
returns a typed GPUI MenuBar or Menu element with native menu-item roles,
semantic names/descriptions, explicit unavailable labels and known
check/radio states. GPUI has no disabled ARIA setter in this version, so
disabled controls receive no focus/activation handle. Native focus handle
mismatches fail closed.

The shell stores the current Fallback path and increments the
presentation frame on change. Requests are stamped to this path,
publication, frame and focus owner. Validate against the current
Fallback before asking the native focus owner to admit pointer/assistive
focus or activation and redeem its exact ticket. The accepted command
then goes to MenuGate::dispatch; navigation, back, close and focus
are only UI intents and do not run an artwork action. Keyboard activation
arrives exclusively through the existing focus owner. This view ignores
GPUI's synthesized `ClickEvent::Keyboard`, while actual pointer/touch and
AccessKit Focus/Click have distinct callbacks. The host applies its
existing keyboard/modal isolation and restoration, and shields the whole
canvas during opening/closing. Do not add a second menu keyboard capture
or parallel shortcut path.

## Verification boundary

Nine new standalone tests pass with the exact preceding command palette
and focus model tests (30 combined), formatting and strict repository
Clippy lints. They exercise all 96 identities and typed payloads,
grouping/separators and complete coverage, exact view-versus-artwork
distinctions, disabled/no-document/model conditions, observed/stale
check states, active surface/window/revision changes, refusal and
uncertain receipts, compact path navigation and scroll/focus behavior,
and real existing FocusModel one-shot keyboard redemption through the
same Host. Independent source checks use the exact shipping and local
Git objects and actual pinned GPUI/AccessKit/Linux/macro sources.
Native module compilation, OS menu installation/validation, native
pointer/keyboard/assistive event routing, actual rendering and action
effects remain unqualified in this increment.
