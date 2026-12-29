# Focus, editor, menu, and reviewed decision integration tests

This increment exercises the actual checked-in pure models at their shared
boundaries. It is not a simulated native GPUI window. The test only substitutes
opaque native handle identities and recording command/session ports. Real
dispatcher-issued SessionToken, NativeInput, command catalogue, palette and
view, menu gate, query editor, decision dialog, and the private registry used
by NativeFocus are exercised together.

## Running the test

From the assembled repository, after the native dependency graph resolves:

```sh
cargo test --manifest-path experiments/gpui-port/Cargo.toml \
    --test focus_editor_integration -- --test-threads=1
cargo clippy --manifest-path experiments/gpui-port/Cargo.toml \
    --test focus_editor_integration -- -D warnings
```

The integration target deliberately includes the exact
`src/native_focus/state.rs` source as a test-only module to exercise the same
one-shot native-handle admission without making a private production registry
public. Its existing 12 unit tests are therefore retained in this test binary:
9 distinct new cross-module tests + 12 retained registry tests = 21 total.
The source-only qualification compiled the actual toolkit-independent modules
with actual locked unicode-segmentation 1.13.3, excluding **only** native
presentation submodules in command_palette_view, studio_menu, search_editor
and decision_dialog, then compiled this real integration test against that
assembled model library. No fake GPUI type, fabricated platform event or
mock accessibility tree was substituted. The native wrapper/Cargo target
itself still requires full GPUI compilation.

Tests cover:

- Japanese IME draft remains outside committed palette query/revision, even
  with Enter/Escape/Tab during composition. Actual QueryEdit publication uses
  current permit, owner/revision, active Search focus and live Presentation
  request validation; matching readback does not alter the query. Old
  filtered result tickets are stale.
- Plain keyboard down/repeat/up yields one native-focus receipt; redeem once.
  Synthesized keyboard-click echo is ignored. Even independently admitted
  pointer/assistive events in the Closing turn cannot replay the palette
  command. Focus/cancel restore and release of the palette shield are
  explicit. Disabled/no-editor controls cannot gain focus, publish a query
  or invoke artwork.
- Menu and command palette may contain the exact same command hash/control
  number, but different modal owner epochs. Covered menu bindings cannot
  act, foreign row IDs reject, a stale menu publication fails live readiness
  during palette, and a fresh menu publication consumes one command.
- Retired editor permit and queued QueryEdit from an old session/modal are
  rejected even after reopening under a new real Dispatcher token.
- IME/typing route admits no hardware Undo or palette-enter action; an old
  typing release after transfer cannot reach a new canvas through the
  NativeFocus registry. The alternative ShortcutGate keyboard-click
  admission is tested separately, not run concurrently with native focus
  capture for one gesture.
- Actual NativeInput admits one synthetic measured stylus device report,
  preserving pressure, measured lean and target-pixel position. Palette
  opening while a hold/accepted requests are outstanding is refused.
  Changing canvas→interface focus cancels old capture once; the actual
  Dispatcher drains the accepted down and mandatory cancellation, refuses
  completion without independent quiescence, then issues a fresh token.
  No stale lift, promoted mouse or modal pen down enters the new owner.
  Decision Cancel and focus restoration create no recorded extra engine or
  artwork command. A new explicit down after canvas restoration gets a
  different press identity; old capture cannot end it. The recording
  SessionPort supplies a deterministic independent quiescence witness
  for the test only, not real core settlement or hardware proof.
- A reviewed Discard receipt cannot be redeemed against a different current
  document token, and an old menu action cannot be dispatched to that
  replacement. No touch/command owner invocation follows.

## Concrete staged shell audit and integration requirements

Audited the staged main.rs in the local port, 1237 lines at original review.
The included model/view modules exist and are exported, but **not all are
mounted in the executable**:

- Studio owns Navigation, NativeFocus, workspace chooser, gallery slot,
  services and optional canvas link. Its local_key handles workspace
  Up/Down only. Root capture uses `KeyPolicy::default()`, so actual editor
  composition/readiness is not supplied. There is no palette model, search
  editor entity/permit/subscription, studio menu gate or reviewed dialog
  branch in Studio. Its footer explicitly says "Command search unavailable".
- main opens Studio::new with no saved preference and no document. Although
  set_gallery and connect exist, neither is called by this executable's
  startup. Thus the current launch is an honest disconnected shell, not a
  live native command palette, IME editor, menu or dirty-document dialog.
- close_reviewed uses existing Services.request_exit / native two-choice OS
  prompt and worker barrier. The new reviewed Save/Discard/Cancel
  presentation is not connected to that lifecycle yet; it must not be
  stacked on the existing OS prompt or used to manufacture Clearance.
- Canvas focus/visibility goes through Connection.publish →
  Gate.admission → Admission.install (set geometry/focus) →
  NativeInput cancellation, then the host's interrupted callback.
  Preserve this native cancellation path when new modal controllers are
  connected, including independent proof before accepting new input.
- Palette view's public free `stamp(owner, open, modal, frame)` is the
  constructor for its private stamp fields. Supply exact current values;
  modal owner epochs must be unique across menu, search, and decision.
  Registry frame stamps and view/palette/menu revision checks are distinct,
  and validity of one does not authorize changing another.
- Genuine mouse/touch and explicit AT callbacks in palette/menu views
  produce a view request; root must still admit through current NativeFocus
  and revalidate the exact view request/current worker state. Their direct
  callbacks are not a substitute for native focus admission. They ignore
  GPUI ClickEvent::Keyboard, which must use the root capture's one-shot
  receipt. The alternative ShortcutGate route is only appropriate if that
  raw-key-up activation path is not also installed.
- Source-level host caution: ShortcutGate.key_up returns PassThrough for
  a previously Passed key without same-focus validation. It does not itself
  invoke a document command; however PassThrough cannot be considered an
  admission for a new canvas's raw input. The actual NativeFocus
  registry prevents stale owner-local release/repeat delivery; the
  NativeInput/Dispatcher path must also cancel physical holds on transfer.
  Set the palette/search policy from the editor's actual composing state,
  not solely event.prefer_character_input; during composing the separate
  shortcut gate must stay in Typing/local scope. An open palette's own
  modal is not a *competing* modal in readiness, but other modals are.
- MenuGate independently consumes one menu publication. Revoke that
  publication or pass the genuinely false active readiness while a
  palette/decision owns the modal. Do not dispatch raw scope as a command
  identity. Exact command target and owner are still the shared host's
  authorization. When query changes or the editor is replaced, check the
  live EditorPermit plus exact QueryEdit revision and current palette
  stamp/focus; never interpret IME preview as an EditQuery request.

These are source-witnessed wiring findings, not failures reproduced on a
running native display. None require weakening the existing ownership
gates. No shell/module fix other than the integration tests belongs to this
specific increment.

## Pinned native source and actual display witness plan

Pinned GPUI version: published gpui-0.3.0, archive SHA-256
`92c8921628e3982138048a3f759d156040a440ca299c99977a8472e4c311035c`.

- `window.rs`: key binding resolution precedes dispatch_key_down_up_event;
  root capture alone cannot undo an already executed keymap action.
  Explicit AccessKit action handling returns before default Click's
  synthesized mouse down/up or Focus handling. Window handle_input installs
  the native handler during paint only for actual focus; a stale logical
  owner cannot be assumed to be the current text handler.
- `elements/div.rs`: plain Enter/Space down tracks window focus generation;
  corresponding clean release produces ClickEvent::Keyboard. Do not also
  dispatch a raw activation or invoke a second action from this echo.
  role/aria_label/aria_description/accessibility_id/on_a11y_action exist;
  ordinary Div has no public aria_disabled, aria_hidden or aria_modal. The
  covered UI must leave the native tree, and absence of a handler is not
  proof of correctly announced disabled state.
- `input.rs` EntityInputHandler and ElementInputHandler provide native
  text/IME/UTF-16 range interface; native editor uses them rather than
  treating raw keys as text. Actual platform composition and BiDi
  selection/candidate rect behavior still need verification.
- `interactive.rs` MouseDownEvent lacks physical device ID/hardware time.
  MousePressureEvent is not a tablet tool identity. NativeInput.gpui accepts
  only its explicitly mouse-only route and rejects unsupported pressure/
  touch variants; native device qualification is still false. The tests
  check explicit device-report conversion and epoch admission only.

Native witness command after qualifying dependencies:

```sh
cargo run --manifest-path experiments/gpui-port/Cargo.toml \
    --features native-viewport
```

At the audited startup this can show disconnected Studio/workspace chooser;
it cannot prove the unmounted search, menu, dirty dialog or real artwork.
After shell bootstrapping and wiring these controllers, use a disposable
Gallery/artwork and an actual supported platform tablet/IME/reader. Required
witnesses:

1. Record startup source/commit, real window backend, native OS input owner,
   actual opened artwork token and capture provenance. Draw one physical
   stylus stroke (pressure/tilt/eraser as supported), verify one accepted
   stroke, no promoted mouse, and actual history/dirty baseline. While a
   contact is held, a command palette request must refuse or the deliberate
   transfer must route one cancellation and await old-owner work; do not
   relabel the original press into a fresh input generation.
2. Open command palette after real quiescence. Compose Japanese/Chinese/
   Korean text with actual native IME: preedit is rendered but query/catalog
   revision unchanged; candidate commit publishes it once. Check Esc,
   Enter, Tab during IME, text clipboard, local undo without artwork undo,
   stale result selection and old editor event after closing/reopening.
3. With keyboard only, traverse launcher→search→row→close and reopen;
   verify visible ring, scroll reveal, disabled rows omitted from focus,
   Enter/Space once, pointer/AT once, exact restoration and no canvas change
   for focus-only operations. Inspect actual native accessibility tree
   with a real AT connection (Window.debug_a11y_tree_json when active),
   checking names, values, role, focus, hidden/disabled state and actual
   edit/activation behavior; a tree dump alone is not screen-reader
   runtime qualification.
4. In-app vs OS menu qualification is platform-specific. While another
   modal owns focus, a previously issued menu ticket must refuse, including
   duplicate native keyboard click and document replacement.
5. Dirty window close/switch: verify fresh worker review, Cancel restores
   old artwork/token via resume, Save picker cancel/failed/unconfirmed
   durability does not close, successful Save uses its fresh returned
   stamp and clean leave, explicit Discard only its original exact stamp,
   and one worker action per choice. Confirm no duplicate native OS prompt
   and actual platform barrier before destroying a window.
6. Preserve actual native logs/screenshots/AT tree and artwork history
   readback before cleanup. Verify Wayland/X11, Windows and macOS separately;
   source API presence and source-only green tests do not qualify those
   native paths or OS pen capture.
