# Native single-line query editor

The command palette view accepts a shell-provided actual editor element. This
increment supplies a reusable GPUI entity in `src/search_editor.rs`, with a
renderer-independent editing model and pinned native input implementation.
It does not own the palette, document, shortcut dispatch or which modal is open.

## Integration and ownership

Add the module export and a direct dependency in the experiment manifest:

```toml
unicode-segmentation = "=1.13.3"
```

This is the exact version/checksum in the shipping workspace's lockfile:
`c6f5d3c3b1bf09027a88a6bc961fc00497d651009560b5463668dc81b0fa87a8`.
GPUI itself uses unicode-segmentation but does not re-export its trait. The
editor uses actual extended grapheme segmentation, not scalar-count deletion.
The module and docs are delivered separately; the integrator owns Cargo/lib/main.

For a new palette modal, use that modal's stable search FocusId and current
registry's FocusHandle to create **one** editor entity (not one per render).
The shell stores the one-way `EditorPermit`. Revoke it before closing,
replacing, hiding/disabling or remounting the editor; use a new owner/handle
and entity for a replacement. The permit cannot be revived. The editor also
requires real native window and handle focus before accepting text input.
A focus/window blur ends an unfinished draft without publishing it.

Illustrative host connection (actual entity/event APIs checked in pinned GPUI):

```rust,ignore
let permit = EditorPermit::new(search_focus_id);
let editor = cx.new(|editor_cx| SearchEditor::new(
    permit.clone(),
    search_focus_handle.clone(),
    palette.query(),
    appearance,
    window,
    editor_cx,
));
let subscription = cx.subscribe_in(&editor, window, |host, source, edit: &QueryEdit, window, cx| {
    // Host implementation: verify *both* the current modal/ticket and permit,
    // source entity/owner and edit.revision against the live editor.
    host.accept_query_edit(source, edit, window, cx);
});
// Retain editor, permit and subscription in this owner. The palette view
// receives the same editor entity as an element and the same focus handle.
```

`QueryEdit` contains exact FocusId, monotonic editor revision and the full
committed query. Only a real user text mutation emits it. The subscriber must
check the currently live editor/permit, compare revision with the editor's
current revision, and use the current palette query admission/open ticket
before updating the palette. Stale callbacks or queued events from an old
owner must not be acted upon. If the model actually stores a different query,
call `editor.reconcile_committed(actual_query, window, cx)`; it updates without
emitting a user edit and resets draft/history on differing authoritative text.
A matching readback preserves the current draft/selection. The shell retains
all dispatch and input cancellation.

Use `editor.composing()` when supplying the root focus router's KeyPolicy.
While native composition is active, Enter, Escape, Tab, arrows, printable input
and editing keys belong to native IME/editor input. Otherwise the shell's
palette handler owns Up/Down, Enter, Escape and the focus model owns Tab.
The editor binds **no** raw printable input, native keymap action or artwork
action; typed content enters only through the platform's input handler.
Owner-local arrows Left/Right, Home/End, Backspace/Delete, Shift selection,
Ctrl/Cmd Select All/Copy/Cut/Paste, local Undo/Redo have one bubble handler.
Do not bind a second action to these keys in the root keymap or palette view.
Use the existing native focus capture or another single keyboard ownership
route, never both activation paths. Pointer selection is local; GPUI's
track_focus uses the provided native handle and the shell reconciles focus.

## Unicode, IME, and clipboard behavior

Committed text stays valid UTF-8 and uses extended grapheme boundaries
for carets, deletion, selections and arbitrary native replacement ranges;
UTF-16 platform offsets are converted without dividing a surrogate pair.
Native preedit uses an independent draft transaction and exact marked byte
range, so a combining mark introduced beside an existing character can be
replaced without deleting the original adjacent base. IME draft selections
are UTF-16/scalar aligned, even inside a grapheme, to preserve the native
composition engine's range; committed editing returns to grapheme boundaries.

The command palette's existing search cap is 100 Unicode scalars. The editor
also caps at 100, but clips incoming text at whole grapheme boundaries, keeps
unselected suffixes and refuses an insertion that cannot fit without silently
deleting the selection. Newlines, tabs and Unicode line separators become
spaces; other control characters are dropped. A hostile oversized clipboard
or combining sequence does not cause an unbounded stored draft. Undo/redo
is query-local and bounded to 32 snapshots per direction; preedit has no
committed history entry.

Native `replace_and_mark_text_in_range` edits only the draft, and
`replace_text_in_range` explicitly commits it. In the pinned X11/Wayland
source, pointer/IME cancellation invokes unmark or deletes the marked range;
the pinned Windows Japanese IME zero-composition path supplies empty text.
Pinned macOS discardsMarkedText and then unmarks on click/focus transfer.
Accordingly `unmark_text`, empty marked replacement, empty preedit, focus
loss and revoke conservatively discard an unconfirmed draft and restore the
unchanged committed selection. Do not publish text from a preedit update or
from a cancel signal. macOS IMEs that use unmark alone for an intended
commit need actual platform verification; the current implementation
requires an explicit committed insertion and does not claim universal IME
compatibility. Native surrounding-text operations outside the simple single
line and complex IME partial-selection protocols also require native QA.

Clipboard reads/writes occur only in an actively admitted editor's explicit
Ctrl/Cmd clipboard operation or a platform-delivered paste. Refuse other
clipboard variants and metadata. GPUI's ClipboardItem::text can fall back to
external file paths; this implementation intentionally accepts a real
ClipboardEntry::String only, never that path fallback. Repeated held clipboard,
undo and select-all keys do not perform a second operation. No external
clipboard process, document clipboard, automatic clipboard read or network.

## Native painting and verified API boundaries

Source audited at published `gpui-0.3.0.crate` SHA-256
`92c8921628e3982138048a3f759d156040a440ca299c99977a8472e4c311035c`.
The native entity follows the exact canvas example in GPUI's
`src/input.rs`: paint calls
`window.handle_input(&focus, ElementInputHandler::new(bounds, entity), app)`
only while the owning handle/window are focused and the permit is live.
It implements real EntityInputHandler range reads, selection, marked range,
committed/marked replacement, unmark, paste, text length, selection
setter, candidate bounds and point→UTF-16 query.

- GPUI `WindowTextSystem::shape_line` takes actual UTF-8 text and styled
  TextRun lengths. Use the real text style/font fallback and paint
  `ShapedLine::paint_background` and `paint`: selected text receives a
  background run, marked text receives an underline run, and a caret is
  painted from the shaped line. Horizontal offset follows the caret within
  a clipped native paint viewport. Pointer hits use shaped-line indices
  snapped to a grapheme, no fake fixed-width calculation.
- Cached paint geometry is used only if its display string still matches the
  current model. Candidate bounds and pointer hit positions use actual shaped
  positions, not an estimated character width. The pinned line layout's
  closest-index/x-for-index API does not establish correct visual BiDi caret
  affinity or ligature-internal positions. The single-range rectangle is
  suitable as an initial single-line candidate/caret geometry, not verified
  fragmented native selection geometry for mixed RTL/LTR runs. Real BiDi
  caret, native selection fragments, cursor blinking and long drag scrolling
  remain native acceptance work.
- Actual native SearchInput role, localized label, value and placeholder are
  associated with the stable untranslated ID and provided focus handle
  (AccessKit 0.24.0
  [Role](https://docs.rs/accesskit/0.24.0/accesskit/enum.Role.html)).
  Retired controls have no focus/input handlers; the host removes hidden or
  covered editor subtrees entirely. Standard Div lacks the public disabled
  state, native full text-run selection metadata and an easily typed
  SetValue action via GPUI's current re-exports; do not advertise a fully
  accessible native text editor on those facts alone. Native screen-reader
  edit/action behavior must be separately implemented/qualified as needed.
- After application-driven edits and selection movement, call the real
  native text-state notifications and GPUI redraw; platform-driven
  callbacks already own their native transaction. The editor emits one
  event on committed query change only.

Source-verified APIs: GPUI `input.rs` EntityInputHandler methods and
ElementInputHandler/new, `window.rs` handle_input/notify_text_input_changed/
notify_text_selection_changed/request_virtual_keyboard/with_content_mask/
paint_quad, `elements/canvas.rs` actual prepaint/paint closure types,
`text_system.rs` shape_line/TextRun, `text_system/line.rs` paint and
paint_background, `text_system/line_layout.rs` closest_index_for_x and
x_for_index, `style.rs` TextStyle::to_run and UnderlineStyle,
`app/context.rs` on_blur, observe_window_activation, subscribe_in and emit,
`app.rs` native clipboard and stop_propagation, `platform.rs` ClipboardEntry,
ClipboardString, UTF16Selection, and `elements/div.rs` track_focus, native
mouse/key listeners, accessible roles/labels/values.

No actual GPUI crate-graph compilation or graphical native input runtime has
been executed for this increment. Renderer-independent source tests are run
with the exact Unicode segmentation crate and focus model; they exercise the
actual buffer implementation, not a substituted scalar editor. Native
qualification must build the full exact experiment, then test actual focus
and type/paste/cut/undo, Japanese/Chinese/Korean/non-Latin IMEs including
cancel/commit/selection/blur and pointer click cancellation, stale modal
owner and queued callback, RTL/ligature/emoji geometry and horizontal scroll,
screen-reader tree/edit action, focus contrast, and absence of artwork/reset
commands while entering text. Test each target platform and input protocol;
Wayland, X11, Windows, macOS source presence alone does not prove runtime
behavior.
