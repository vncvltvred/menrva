# Native GPUI focus adapter

`native_focus.rs` connects the previously verified `focus_accessibility`
contract to real GPUI 0.3.0 handles, native events and element metadata. It is
an opt-in window-owned adapter, not a second command dispatcher or a canvas
input implementation. The shell must export the module and adopt it.

## Window integration

- Construct one `NativeFocus::new(window, cx)` per window entity. Keep the
  subscription from `NativeFocus::observe_window` alive. Its callback cancels
  physical host holds on deactivation; the host must also cancel its canvas
  input on `HostIntent::FocusChanged`, modal/document replacement and actual
  native cancellation. This module never synthesizes pen/stroke operations.
- Each completed render registers its entire logical subtree using
  `replace_frame(frame, controls, cx)`, monotonically numbered. Include
  logical background controls for restoration but mount only bindings from
  the current scope. A rejected malformed/aliased frame suspends callbacks;
  render a safe inactive surface until a valid frame arrives. A stale frame
  alone does not displace the current valid one.
- The registry owns stable `FocusHandle` objects. A same-owner rerender,
  translated name, tab ordering change and temporary modal cover preserve
  handles. Remove, disable, hide, role/scope change or logical owner replacement
  drops admission; old callbacks carry their original frame and boundary.
  Actual text/composite views must adopt the binding's handle (or expose a
  focused owner with that handle), and report native focus with the applicable
  origin using `observe_focus` or stamped `request_focus`. The module has no
  independent text editor. It rejects unknown native focus handles.
- Root tracks the fallback handle once, on the active scope's actual container.
  Mount `modal_surface` as the exclusive interactive dialog surface when a
  modal owns input. Avoid mounting covered controls or their implicit text
  nodes behind it: GPUI's `occlude` prevents mouse hit-through but does not
  itself remove old accessibility nodes. When the target is not mounted yet,
  focus the active fallback (or blur if unavailable) and suspend delivery until
  synchronization. After each accepted render call
  `focus.sync_after_render(access, window, cx)`; it schedules only if the
  desired handle is not already rendered and focused, and revalidates the stamp
  before focusing. Never restore an unrendered/removed handle. Use an immediate
  `sync_focus` after explicit modal/owner/focus transitions; the next committed
  frame reconciles a not-yet-mounted target.

### Event contract

Wire `capture_keys(root, stamp, access, key_policy, local_key, dispatch, cx)`
once on the active root; it listens for GPUI's real `KeyDownEvent` /
`KeyUpEvent` and changed modifiers. The shell supplies:

- an accessor to its window's single `NativeFocus`;
- `KeyPolicy` (document readiness, actual current text composition, and
  optional already-classified shortcut);
- an owner-local key callback, e.g. workspace chooser arrow navigation that
  returns true only for a consumed local operation;
- `Dispatch` for typed `HostIntent`. FocusChanged is a lifecycle notice
  (cancel prior physical input, not an artwork operation). Activate is a
  redeemed one-shot ID, Dismiss is an explicit modal owner request, Shortcut
  is a classified scope, not a newly inferred binding. The real action
  dispatcher still revalidates current ownership, availability, session and
  original binding context before executing. When the host consumes canvas
  shortcuts through another dedicated gate, set `KeyPolicy.shortcut = None`
  here and retain that single route; never install two action handlers for
  the same shortcut. A focus lifecycle notification must not itself execute
  the selected control.

GPUI processes keymap actions before raw capture. In the pinned source,
`dispatch_key_event` resolves key bindings before
`finish_dispatch_key_event` / `dispatch_key_down_up_event`.
Do not install a competing global, Tab, Enter/Space or drawing keymap action.
Use scoped bindings or intercept before keymap as required by the host.
The adapter uses both `window.prevent_default()` and
`cx.stop_propagation()` for consumed events. Owner-local input can propagate
to the current real editor/owner, not to another root-level tool dispatcher.
Unclassified key names are not hardware scan codes; real canvas/IME handling
remains in the native-specific adapter.

Native GPUI's `on_click` emits a keyboard click on plain Enter or Space release.
This adapter routes that press/release through the typed model and issues a
single activation ticket at the admitted release. Redeem it once before action
dispatch. Native `ClickEvent::Keyboard` **never** issues another ticket:
the provided control builder accepts Mouse/Touch variants only. If another
native view implements its own pointer/a11y callbacks (e.g. command palette),
use its stamped binding with `pointer_or_assistive` and `redeem`; do not also
attach the generic click handler. Explicit AccessKit Focus and Click callbacks
are model-admitted, not synthetic extra clicks. Held, stale and interrupted
keys cannot follow a replacement or reactivated owner. Repeatable shortcuts
must begin with an admitted down in the same owner and route, so a previously
denied held key cannot begin mutating an artwork when readiness changes.

### Workspace chooser connection

Keep the existing `WorkspaceChooser` state and existing UI-only preference
dispatch. The adapter provides:

- `workspace_triggers`: two stable accessible launcher controls with caller-
  resolved localized labels. `workspace_choices`: all ten layouts or sixteen
  features, with explicit catalog IDs, actual translated labels and live
  availability. The number in a `FocusId` is not the filtered row index.
- In the current admitted launcher callback use `workspace_intent` to obtain
  OpenPresets/OpenFeatures. Allocate a fresh monotonically increasing modal
  owner, open the existing chooser state, then call
  `open_modal(stamp, owner, chooser.cursor.map(|c| workspace_choice_id(owner,c)))`.
  If the child controls are not mounted yet, the initial requested choice
  is applied on the first complete valid frame, if still enabled. Opening,
  closing and restoring focus never select a workspace or save preferences.
- Render generic `control` using the matching admitted binding and appropriate
  GPUI role/selection metadata, or adopt that binding in the existing native
  view. Do **not** combine its old direct `on_click` with this adapter.
  For a chooser row use role ListBoxOption, selected = the active preset/feature,
  and a localized disabled description. Choice cursor and active choice are
  independent.
- Attach `workspace_scroll` to a persistent GPUI ScrollHandle. On focus change
  call `reveal_workspace_focus`: it updates only the chooser cursor and calls
  `scroll_to_item` using the currently mounted child order. Arrow callbacks
  can call `step_workspace_focus` with the modal's exact owner; it skips
  disabled targets and does not dispatch or persist. Tab is model-owned, not
  a second chooser activation path.
- On a redeemed choice, call `workspace_intent` again against the current
  chooser, exact modal owner and fresh availability. Apply the resulting
  existing ControlIntent only if admitted. For Dismiss, close only the current
  modal with the latest stamp; use the existing chooser's dismiss callback,
  notify and reconcile. The model restores the previous available launcher,
  not a stale row or a guessed active feature.

## Source-proven and still pending

The reference is the exact published `gpui-0.3.0.crate` SHA-256
`92c8921628e3982138048a3f759d156040a440ca299c99977a8472e4c311035c`,
not a different Zed source checkout. In its source:

| Source | Verified API/behavior |
| --- | --- |
| `app.rs`, `app/context.rs` | `App::focus_handle`, `stop_propagation`, `Context::listener`, `weak_entity`, `observe_window_activation`, `on_next_frame`; Context dereferences to App. |
| `app/entity_map.rs` | `WeakEntity::update` accepts an AppContext and a scoped entity mutation closure. |
| `window.rs` | FocusHandle equality/clone, `tab_stop`, `is_rendered`, `is_focused`, Window `focused`, `focus`, `blur`, `is_window_active`, `prevent_default`, next-frame callbacks, keymap-before-raw route and explicit a11y-action-first behavior. |
| `interactive.rs`, `platform/keystroke.rs` | Actual native key-down/up fields and modifier flags, ClickEvent Mouse/Touch/Keyboard. |
| `elements/div.rs` | `track_focus`, capture key down/up, modifiers changed, `on_click` keyboard promotion, `role`, `aria_label`, `accessibility_id`, `aria_description`, `aria_selected`, `on_a11y_action`, `occlude`, `overflow_y_scroll`, `track_scroll`, ScrollHandle `scroll_to_item`. |
| `styled.rs` | Style methods delegated to GPUI macros; pinned window prompts explicitly use border_1 and border_color. |

AccessKit 0.24.0 [Role](https://docs.rs/accesskit/0.24.0/accesskit/enum.Role.html)
has Dialog and ListBox. GPUI exposes the role and action aliases via its public
exports. The visible focus edge reserves one-pixel border width and uses caller-provided
palette colors. Disabled elements keep their accessible names and explanation,
but ordinary Div in this pinned crate has no public aria_disabled, aria_hidden
or aria_modal setter. The adapter does not pretend that removing handlers or
descriptive text conveys the native disabled state. A real custom/supported
element and native tree verification are still required for complete semantics.

**No native GPUI compilation, display, OS accessibility or application runtime
claim is made here.** The actual source-based registry and workspace bridge
are tested renderer-free; the native wrapper is source-signature checked.
A native build needs the exact crate graph and platform system dependencies.
Before shipping, test keyboard-only whole-window traversal, nested/empty modal
root fallback and restoration, native focus pointer/AT/IME transitions, actual
scrolled row visibility, a single Enter/Space/AccessKit activation, disabled and
covered native tree exposure, focus visibility/contrast and no document history
or dirty-state changes from focus or dismissal. Repeat on Linux Wayland/X11,
Windows UIA and macOS VoiceOver; native a11y availability in sources is not proof
that those interactions work.
