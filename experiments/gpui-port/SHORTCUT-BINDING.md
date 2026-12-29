# Hardware shortcut ownership

This increment adds a toolkit-independent gate and default gesture resolver
for the command catalog already in the experiment. It is based on local
GPUI tree `3947eedddb214bc805aa5d3bd0fd6af4d969cf76` and shipping Menrva
tree `d50048b7ac60c95b6b689991c2b41ea0143e9b2b`. It does not install a
native event listener or qualify any real action host.

## Shipping behavior and supported subset

The reference is `desktop/src/ui.rs::shortcuts`, `press`,
`canvas_press`, `key_shortcut`, `repeats`, `keys_taken` and
`editor_takes`; `desktop/src/input.rs` owns reserved tap/drag/window keys;
`crates/core/src/keys.rs::key_shortcut` owns the common shortcut parser.

| Gesture (platform command modifier = Ctrl or Mac Command) | Existing catalog ID | Hardware route |
| --- | --- | --- |
| Command Z | history.undo | Core key; repeat |
| Command Shift Z; Ctrl Y off Apple | history.redo | Core key; repeat |
| Command 0 | view.fit | Direct desktop view |
| Command Shift 0 (or shifted right parenthesis) | view.reset-rotation | Direct desktop rotation |
| B / E | tool.paint / tool.erase | Core key |
| C / L | panel.color / panel.layers | Core key |
| S / V | tool.selection / tool.transform | Core key |
| U or Command U | adjust.hsb | Core key |
| Command B | adjust.balance | Core key |
| X | color.swap | Core key |
| K or Command K | panel.actions | Core key |
| Command S / Command Shift S | file.save / file.save-as | Desktop file workflow |
| Command N / Command O | file.new / file.open | Desktop file workflow |
| Command Shift P | separate OpenPalette request | Native palette ownership |

IDs and exact payloads are looked up in the existing catalog rather than
recreated as string actions. All thirteen palette key targets are covered,
but direct fit is deliberately separate: the same raw command-zero passed
to the core parser would toggle the interface. The desktop's own file and
view shortcuts take precedence over the common parser. Command Shift S
does not enter selection or redo. On the supported unmodified letter paths,
Shift alone is accepted as in the core; Command U and K are actual aliases.
Command Y is not a redo on Apple's platforms.

The desktop's full keymap is broader: copy/cut/paste, eyedropper, deselect,
duplicates, clearing layers, perspective guide, grey view, brush-size keys,
nudges, zoom, interface and quick menu. Some correspond to a different
palette target but have distinct hardware semantics. These are not quietly
remapped to such a target. Uncatalogued keys are explicitly unqualified;
unknown physical keys pass to their real owner, not a fabricated action.
R/Shift-R and Space are the native input owner's tap/drag keys; Escape and
F11 are also handled outside the ordinary desktop shortcut loop. The
resolver delegates R, Space and Escape rather than synthesizing a palette
rotation or quick menu. Native F11 and other unknown keys are outside this
gate's bounded key set. No drag or pen handling is provided.

Mac platform means Command (GPUI modifier `platform`), non-Apple means
Control. The other physical modifier and Fn are not silently dropped.
`prefer_character_input` wins over shortcut admission (including AltGr
and IME text). Alt chords are refused unless a qualified plugin remaps them
to this supported subset. This is deliberately narrower than the shipping
parser's loose command+alt fallback and file path. A different modifier
policy needs real platform and plugin qualification, not incidental
selection of an unmodified tool.

## Qualification and precedence

The host owns current core/session identity and the actual plugin keymap.
On the desktop, input taken by typing, text editing, a modal/full-screen
page or another key-owning panel blocks the ordinary loop. A plugin's panel
asking for a key takes that press, then the plugin key remapping hook is
consulted before file/view/core semantics. Plugin-first alternate actions
have their own precedence; core key actions go through
`AppCommand::Key` dispatch and command completion. None of these gates may
be bypassed by calling the direct core methods because a default label looks
correct.

For this reason `ShortcutHost::admit_key` must return a qualified applied
mapping, a proven default, a consumed/intercepted press, or unqualified.
A default is not assumed when the plugin system is absent or unknown.
The host reports support for the exact hardware route, separately from
the catalog's own support and context availability, and invokes it only
with the current opaque owner. Core routes use the actual
`KeyIntent::app_command` and plugin semantics, file routes queue the
desktop-equivalent file intent (not a claim that a save completed), and
direct view routes use their actual desktop behavior. OpenPalette is a
separate, explicitly supported owner request, not a command ID.

The host translates actual scope to Canvas, CropOrGuide, Lighting, Typing,
Modal, PluginCapture, PaletteSearch, PaletteButton or Outside. The shipping
editors accept view movement and history in Crop/Guide, but not history
in Lighting; new/open are blocked while editing. The bounded gate retains
their directly represented fit/reset/save and permitted history routes,
with real editor-specific readiness still required. The native host is
responsible for the rest of the editor behavior.

Repeat is allowed only for an initially admitted history press with
an Applied receipt, the same session/focus/scope and unchanged gesture
and mapping, availability and hardware support checked again. Refusal,
uncertainty, owner/readiness loss or a remapping conflict stop repeats.
A new owner never inherits a held key. This is conservatively narrower
than the desktop when modifier/plugin changes occur during a held key.
Releasing and freshly pressing is required. One-shot actions, including
new/save/palette toggle and panel/tool changes, do not repeat.

## GPUI 0.3.0 integration recipe (not wired)

The pinned GPUI source was inspected, not a later Zed API. The following
public fields and handlers are in `src/interactive.rs`,
`src/platform/keystroke.rs`, `src/elements/div.rs` and
`src/window.rs`:

1. Keep a single `ShortcutGate<SessionToken>` in the real serialized owner.
   Obtain the same generation-bound focus/scope from the native focus
   owner for each callback. Use `KeyDownEvent.keystroke.key` (not
   `key_char`), `keystroke.modifiers`' five booleans, `is_held` and
   `prefer_character_input` to construct `KeyDown`. Pass the platform's
   actual modifier convention to `Platform`. Keyup uses
   `Key::from_release_key` so the shifted zero spelling clears its press.
2. Attach `InteractiveElement::capture_key_down` and
   `capture_key_up` on that owner's ancestor. When `Decision::consumed()`
   is true, use `cx.stop_propagation()` before bubble listeners run;
   this is the documented event propagation API. Do not rely on
   `window.prevent_default()` alone (its public documented use concerns
   mouse focus). Handle `DelegateNative` exclusively through the separately
   qualified native input owner, or explicitly refuse if absent. Normal
   passthrough goes to text/modal/button ownership, never another
   duplicate shortcut handler.
3. **Important:** GPUI `Window::dispatch_key_event` processes its keymap
   actions before the lower-level capture/bubble callbacks. Do not also
   register these same gestures with `bind_keys` or a separate action
   handler in the active focused context. Use this single qualified raw
   route, with keymap collisions rejected at integration. A native
   keybinding-based design would instead need a single prequalified
   action path; mixing them is not proof of exclusivity.
4. For `Decision::Palette`, queue the exact search/navigation/cancel event
   with the palette's open ticket for its serialized event turn, using its
   existing Escape-first batch arbitration. Do not run a second native
   action from that callback. Search Enter owns down and up; repeated
   Enter is suppressed. Up/down may navigate on repeat. A focused palette
   row or Close button instead delegates plain Enter/Space to GPUI's
   normal keyboard-click route.
5. GPUI records an eligible Enter/Space down in the element's
   `pending_keyboard_down` with `window.focus_generation`; its bubble
   keyup constructs `ClickEvent::Keyboard(KeyboardClickEvent { button, .. })`
   only if that generation is unchanged. In the clicked button's
   `on_click`, for `ClickEvent::Keyboard` use the actual
   `KeyboardButton::Enter` or `Space` to claim the gate's one-shot release
   ticket with current focus identity. Only a successful claim is routed
   to the palette's own current row/close ticket. Mouse/touch clicks keep
   their original route. The claim is invalidated on intervening key or
   modifier events, focus transfer, repeat without first down, or
   revocation, so a raw search Enter and synthetic click cannot activate
   twice. The palette's row revision also rejects a stale/reused widget.
6. Wire `on_modifiers_changed` to `modifiers_changed`; revoke the gate
   on native focus loss, session/window replacement and cancellation.
   GPUI's active-focus generation and the host's separate opaque session
   token are both required. The gate cannot establish actual focus,
   physical keyboard identity, or input readiness on its own; GPUI's
   logical key names are the available key identity for this phase.

Without native wiring and verified host support all hardware commands are
unqualified. These tests verify the ownership model, not application
execution or accessibility compliance. Native tests still need actual
keymap collision exclusion, focus transitions (including loss, restore,
foreign editor, search IME, keyboard button and mouse click), AltGr and
Windows/Linux/Mac layouts, plugin remapping/capture, and real action receipt
routing.

## Local verification

The 11 new standalone tests exercise the exact catalog identities,
platform normalization, save/redo precedence, repeat and uncertain
receipts, scope and requalification, native delegation, focus ABA and
button release custody. The optional core-adapter test compares every
qualified CoreKey variant across the supported letter/modifier matrix to
the actual shared `key_shortcut` parser, including its direct-fit conflict.
Source-only qualification extracted the exact shipping parser and enum
declarations and ran it with the exact existing palette source; it is not
a full Menrva or native GPUI runtime build.
