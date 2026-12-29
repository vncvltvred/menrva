# Focus ownership and accessibility in the GPUI experiment

This increment introduces a window-local Rust contract in `src/focus_accessibility.rs`.
It does not load documents, instantiate GPUI, alter shipping UI, or dispatch artwork
operations. Native controls must adopt the contract before this can be called an accessible
GPUI interface.

## Shipping baseline and parity obligations

Audited against the shipping PR #9 snapshot (d500) and the experimental tree
`78faf928675e86dc0e588e90f8dcf98e3a678078`.

| Shipping source | Existing behavior to preserve |
| --- | --- |
| `desktop/src/main.rs`, window event routing | Ctrl+X/C/V target the app's layer clipboard on canvas and the system clipboard in text fields. F11 / platform fullscreen is an explicit window-level action, not a tool binding. |
| `desktop/src/ui.rs`, `keys_taken`, `shortcut_keys_excluded`, `shortcuts` | Command palette, workspaces, scientific atelier, actual text editing, colour controls, animation/actions and adjustments can own keys. The shortcut path also checks canvas/editor visibility. Plugin key prompts and rebindings precede normal dispatch; repeated presses only repeat explicitly repeatable actions. |
| `desktop/src/input.rs`, `space_key` and key-drag route | Canvas-specific Space taps/holds and modifier gestures are not ordinary button activation. The native input owner must cancel these when focus/lifecycle ownership changes. |
| `desktop/src/ui/command_palette.rs`, `command_ready`, `show_command_palette` | Palette opening/closing blocks pointer and canvas input for the entire transition frame. Results are revalidated against the current list before action dispatch. |
| `desktop/src/gallery_finder.rs`, query-owned key/IME and AccessKit paths | The gallery owns navigation and Enter while query composition is not active. IME and accessibility replacements have their own admission. Tests inspect actual AccessKit button identity and filter virtualized rows. |
| `desktop/src/colours/munsell_picker.rs`, focus/navigation paths | Arrow keys navigate the focused swatch/grid and Enter confirms. Native response IDs are stable within their actual owner. This is a composite widget, not a collection of global drawing shortcuts. |
| `desktop/src/locale.rs`, `crates/core/src/i18n.rs` | `PROCRAFT_LANGUAGE` (one run) overrides the stored preference, then OS language. Existing `tr(source)` supplies translated copy; rendered text is not semantic identity. |

The initial `experiments/gpui-port/src/main.rs` is a mouse-oriented preview: layout and
inspector `div().on_click(...)` handlers, static tool labels, no tracked focus,
no native modal or text input, no drawing attachment. Do not count placeholder tools
as enabled, focusable actions or describe the shell as parity-complete.

## Model and ownership policy

- One model per window. `FocusId = (OwnerEpoch, control)` describes the actual logical
  element, never the index in a filtered list, translated label, or GPUI handle. Allocate
  nonzero, monotonically increasing owner epochs per window; new owner lifetime means
  new epoch. Stable control numbers may be reused only inside the same logical owner.
- Reconcile a complete registry with a strictly increasing frame number. Every node
  carries a meaningful localized name and source key, a role, visibility, availability
  and explicit tab order. Equal order follows registry order. Duplicate identity or
  empty name/key rejects the whole frame; the last valid registry stays unchanged.
  Do not render/register callbacks from a rejected frame. If the previous owners are
  no longer live, suspend routing until a valid frame is installed.
- Only visible, enabled controls in the active scope receive focus/actions. Visible
  disabled controls retain their labels in the active subtree. Nested modals trap Tab
  and Shift+Tab, including when empty. Only the top owner may close, and restoration
  targets the exact still-valid predecessor or the first current eligible control.
  Reused modal epochs are rejected. Underlying UI must also be inert in the native
  tree, pointer routing and existing document dispatcher.
- Use `EventStamp` for callbacks captured by native renders. It records both frame
  and modal/window boundary. A later modal or OS-activation round trip invalidates it
  even without an intervening render. Focus, role or window changes cancel pending
  activation; an interrupted down/up pair cannot activate a replacement.
- Text editors own raw text, system clipboard, IME and local editing bindings.
  Ordinary Tab/Shift+Tab traverse only when composition is inactive; Escape in a text
  owner is local first. Composite widgets own arrows, selection, local activation.
  Only an explicit app binding may reach app chrome from ordinary controls; document
  and tool bindings require active canvas focus, a ready document and no modal.
  This intentionally conservative shell gate does not claim shipping plugin rebinding,
  window fullscreen, transform-editor or every nonmodal panel route is ported.
- Model activation is once on matching plain Enter/Space release, not key repeat,
  focus traversal, arbitrary key-up, or pointer-focus observation. Pointer and
  assistive clicks call the same explicit `activate` admission, not the key path.
  `Owner` is a local raw-input decision, never an invitation to run document shortcuts.
  Only explicitly admitted `Activate` and `Shortcut` intents can enter a real action
  dispatcher, which must still validate current availability and session ownership.
- `key_up` retains local ownership for supported named keys only. Arbitrary physical
  key identities, press/release and IME state remain the native input adapter's
  responsibility. Cancel that adapter's held-tool/gesture state on every focus,
  modal, document or window transfer; do not send a stale release to a new owner.
- Focus visibility follows keyboard/assistive interaction, is suppressed by pointer
  focus and window deactivation, and returns on keyboard navigation. The visual
  implementation must reserve ring space and remain distinguishable from selection
  and hover. Verify contrast and geometry in the actual native render.

## Pinned GPUI 0.3.0 integration recipe

Source inspected: published `gpui-0.3.0.crate` (SHA-256
`92c8921628e3982138048a3f759d156040a440ca299c99977a8472e4c311035c`)
and version-matched `gpui_platform` crates. Public source links:
[GPUI 0.3.0](https://docs.rs/crate/gpui/0.3.0/source/),
[platform implementation](https://docs.rs/crate/gpui_platform/0.3.0/source/).
The following is an integration recipe, not a compiled native adapter.

1. Add `pub mod focus_accessibility;` in the experiment library when integrating.
   Store `FocusModel` in the window view and a stable map from model IDs to
   `FocusHandle`, created once per mounted native owner using
   `cx.focus_handle()` (`App::focus_handle`). Prune handles on owner removal.
   GPUI `FocusHandle::focus(window, cx)` / `Window::focus(&handle, cx)`,
   `FocusHandle::is_focused(window)`, `Window::focused(cx)`, and
   `Window::blur(cx)` are real methods (`src/window.rs`). Apply `Decision::Focus`
   to the corresponding current handle after registering it; if none is eligible,
   focus an active modal container (non-tab-stop) or blur, never the underlying canvas.
   Synchronize the focus returned from the model only while its window is active.
   Reconcile a native focus observation via `request_focus(model.stamp(), id, origin)`
   only after resolving it to the current owner/handle, and refuse/reconcile
   attempted transfers outside scope. Keep subscriptions from `Context::on_focus`,
   `on_blur` and `observe_window_activation` alive; activation state comes from
   `window.is_window_active()`. On blur, cancel local and canvas holds immediately.

2. A current eligible button uses the native primitives below (import
   `gpui::{div, rgb, Role, prelude::*}`; `handle` is the stable owner handle).
   The unique untranslated author/element ID includes the owner epoch and control
   number. Use visible translated text from `tr` and the same resolved label for
   icon-only controls. Selection is separately mapped with `aria_selected`;
   toggles, values and range controls use the actual applicable `aria_*` properties.

   ```rust,ignore
   div()
       .id(stable_id.clone())
       .role(Role::Button)
       .accessibility_id(stable_id)
       .aria_label(localized_name.clone())
       .track_focus(handle)
       .focus_visible(|s| s.border_2().border_color(rgb(0x50b8aa)))
       .child(localized_name)
   ```

   Every method above exists on the stateful/interactive element API in
   `src/elements/div.rs` (role, accessibility ID, label, tracking, focus-visible).
   Reserve the border in the default style and use the product theme's tested focus
   token; a color sample alone does not establish contrast. For the model's
   assistive/programmatic focus visibility, use `focus_visible(id)` to style the
   eligible focused element even if GPUI's keyboard-modality flag differs.
   `tab_index`, `tab_stop`, `tab_group`, `Window::focus_next` and `focus_prev`
   also exist, but do **not** mix native Tab actions with this model's traversal.
   Avoid registering a native tab stop on hidden, disabled or covered controls.

3. Normalize `KeyDownEvent.keystroke.key` ("tab", "enter", "space", "escape");
   `is_held`, `prefer_character_input`, and actual text composition determine repeat
   and input ownership. `Modifiers` has shift/control/alt/platform/function.
   Preserve the original native event for local text/composite and physical tool
   routes; `Key::Other` is not a substitute for physical identity.
   Bind root capture `capture_key_down` / `capture_key_up` (available on the
   interactive element) once, and handle `Focus`, `Handled`, `Activate`,
   `Dismiss` and `Shortcut` once. On consumed keys call both
   `window.prevent_default()` and `cx.stop_propagation()`. Pass `Owner` only
   down the eligible owner's local path; no unscoped root document action.
   GPUI keymap processing precedes raw key-down/up dispatch in
   `Window::dispatch_key_event` / `finish_dispatch_key_event`, so prevent
   conflicts in the keymap itself: assign only scoped native `key_context`
   bindings, or route before keymap using `App::intercept_keystrokes` when needed.
   Do not assume capture alone overrides already-run keymap actions. Keep actual
   IME composition inside the text input implementation.

4. GPUI's built-in `on_click` can synthesize `ClickEvent::Keyboard` on plain Enter
   or Space **release** when the focus generation matches. With the model's key
   router, filter keyboard click variants out of `on_click`; accept only Mouse/Touch
   and use `activate(stamp, id, Origin::Pointer)`. Successful activation also
   sets the logical focus: synchronize its native handle, then dispatch its intent.
   Do not bind an independent
   keyboard action that invokes the button again. An explicit
   `on_a11y_action(AccessibleAction::Click, ...)` maps to
   `activate(stamp, id, Origin::Assistive)`, with a single owner-aware dispatch;
   similarly register Focus to owner-checked `request_focus`. GPUI handles explicit
   action listeners before its default AccessKit click-to-mouse/focus behavior
   (`Window::handle_a11y_action`), so use the explicit listener instead of
   triggering an additional synthesized click. Do not register handlers on disabled
   or covered controls. All callbacks check current frame/boundary and dispatcher
   state, including across modal opening/closing.

5. Use `role(Role::Dialog)` and a localized label on active modal, and only expose
   the current active scope. GPUI 0.3.0's ordinary `Div` has no public
   `aria_disabled`, `aria_hidden`, or `aria_modal` setter in the inspected
   source. Do not pretend a disabled description or absence of handlers is a
   correctly exposed platform disabled state. Do not leave the covered background
   merely visually obscured: it must be absent from the active tree (including
   implicit text nodes), pointer and key hit paths. For complete semantics use an
   appropriate supported/custom element with AccessKit node metadata, or resolve
   this upstream API gap; GPUI depends on AccessKit 0.24.0. Verify the resulting tree,
   not just the rendered visual appearance. GPUI's `aria_active_descendant` exists
   for a descendant of a focused composite, so a command/finder search selection
   can keep its text focus without creating a second keyboard activation path.

Native source support is confirmed: `Window::is_a11y_enabled()`,
`is_a11y_active()`, `debug_a11y_tree_json()`, explicit a11y handlers, and
AccessKit adapters in the pinned Linux X11/Wayland, macOS and Windows platform
crates. **Not verified:** compiled GPUI binding in this shell, native focus
movement or actual AccessKit tree, disabled/modal/pruned subtree announcement,
screen-reader actions/announcements, real IME and clipboard events, focus contrast,
or OS-specific UI rendering. The model does not provide a complete text editor,
visual list virtualization, document access or a keyboard drawing substitute.

## Verification

Run the standalone module under the repository's Rust/Clippy policy:

```sh
rustc --edition 2024 --test -D warnings src/focus_accessibility.rs -o /tmp/gpui-focus-tests
/tmp/gpui-focus-tests
```

The tests exercise the actual contract source without a GPUI or document mock:
ordered/wrapping forward/reverse focus, disabled/hidden rejection, nested and
empty modal trapping, stale frame/scope/OS callbacks, exact restoration and
replacement owner fallback, localization independent of stable IDs, clean
keyboard activation under repeat and interruption, clipboard/IME priority,
shortcut readiness and repeat gates, held Space ownership, and a fake
intent receiver proving focus-only interactions emit no artwork commands.
Run the native acceptance suite separately: keyboard-only Studio → canvas →
panel → modal → nested modal → restore, hidden/disabled focus rejection,
native tree role/name/state/identity and click/focus validation, composition
and clipboard checks across platforms, and no canvas history/dirty changes for
focus-only navigation. Those remain gates before advertising accessibility parity.
