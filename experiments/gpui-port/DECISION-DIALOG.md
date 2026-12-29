# Reviewed decision dialog

Reusable native GPUI confirmation presentation with a typed one-shot choice.
The shell owns modal focus and all dispatch. The document/session worker owns
actual save, discard, resume, replacement and close.

## Existing contracts are authoritative

The shipping-or-experimental platform/session code already contains important
guards. Do not bypass or duplicate them.

| Exact experiment source | Existing guard |
| --- | --- |
| `src/platform_services/exit.rs` | Existing OS prompt admits a dirty close only for explicit button index 1. None, index 0, disconnect or unexpected index do not authorize discarding. App-wide quit requires all windows to be accounted for (current implementation checks sole window). |
| `src/platform_services/lifecycle.rs` | `intercept_close` vetoes first and defers to host input drain. `request_exit` reserves the current window/document through Services, asks its actual native discard question, and returns worker-associated Pending<Clearance>. `finish_exit` requires the matching receipt, fresh document revision, drained barrier and no active native prompt. |
| `src/platform_services/admission.rs` | Revision includes exact canvas session plus edits and saved status, or gallery generation. Unknown saved status is dirty. The one-shot Gate/Held receipt remains owned until delivered or retired. |
| `src/document_session.rs` | Stamp includes session token, edits, sequence, recovery and phase. Review is after retirement/drain; leave must verify exact stamp, reviewing phase, dirty status and host/worker barriers. Save returns a new exact stamp, including sequence; errors may already have written bytes. Commit verifies leave before and after replacement preparation. Resume retains old artwork/history and returns a new input token. |
| `src/native_focus.rs`, `focus_accessibility.rs` | Existing semantic owner, modal capture/fallback and exact stamped event routing already own focus and native activation. GPUI Enter/Space also synthesize keyboard ClickEvent on release; native_focus deliberately filters that duplicate. |

The existing Services native OS prompt currently offers **Keep editing / Discard
changes**, not a three-button save dialog. This increment does not replace it
or manufacture its private Clearance. The new surface can present reviewed
Save/Discard/Cancel for a host-worker decision **instead of**, not on top of,
an already-active Services discard prompt. Until the shell intentionally
adopts the complete worker-reviewed route, its existing native OS prompt
remains the authority. Never open this surface concurrently with a Services
exit reservation/prompt. Do not translate a dialog receipt into
Pending<Clearance> or assume a discarded document has completed native exit.

## Reviewed ownership and choices

The caller keeps one `Dialog<R>` per window's decision controller; R is the
actual reviewed stamp type, not a path, title, selected index or edit count.
For the document worker, use `Dialog<document_session::Stamp>`; the provided
`document_review(snapshot, host_work)` (core-adapter) uses the exact Stamp and
requires reviewing phase, known dirty state, host settled and observed worker
busy checks. These are presentation prerequisites only; they cannot replace
the worker's fresh `check_leave` or its double validation.

1. After draining the old input/renderer/storage/session state, obtain a fresh
   review. Build `Specification::dirty_leave(Text, DirtyActions, save,
   discard)` only for a dirty, settled review. Localize every title, detail,
   button name, action consequence, pending text, and disabled reason. The
   caller supplies wording identifying the actual artwork and what would be
   lost. A clean document follows the worker's clean-leave path; it does not
   need a fabricated dirty decision. Other caller-owned decisions can use
   `Specification::caller` with explicit Continue/Cancel, an appropriate
   destructive flag and clear action details. These choices are still only
   intents, not permission from an unrelated service.
2. `dialog.open(fresh_owner_epoch, review, spec)` returns a Ticket for the
   one active modal. Epochs are monotonic and never reused even for the same
   artwork. `dialog.presentation()` carries the exact current immutable
   snapshot. Revisions of copy/availability at the same worker review require
   `revise(old_ticket, current_review, new_spec)` and create a new ticket;
   a changed document review retires the old UI and needs a fresh owner.
   Duplicate owners, stale tickets, blank/ambiguous labels or unavailable
   reasons fail closed.
3. The focus model receives `presentation.controls_for(geometry)` in its
   complete frame; actual controls use the owner Modal scope and fixed
   semantic control IDs. Cancel is the first tab stop and initial focus.
   Discard is explicitly destructive, separately named and described; the
   renderer emphasizes it using the caller's destructive palette in addition
   to words. Disabled choices retain explanation and discovery but no
   admitted focus handle or click listener. Tiny viewports with insufficient
   space publish no actionable controls; the active modal fallback remains
   available for safe dismissal. For pending worker processing all buttons
   are inert and a localized status is shown.
4. Open the existing NativeFocus modal with
   `open_modal(focus.stamp(), presentation.owner(), presentation.initial_focus())`,
   maintain existing focus synchronization and render only the active modal
   subtree. Do not mount covered controls or implicit text nodes. Use the
   existing fallback handle once, not a second native focus owner.
5. From a redeemed admitted native focus activation, the shared scope
   dispatch maps the exact rendered ticket + semantic FocusId to a Request.
   Escape/close maps only to that modal's Cancel. Pass the request and current
   freshly obtained worker review to `dialog.respond`. Stale/foreign/disabled
   input, duplicate answers and unrelated modal close are rejected. Never
   answer on render, focus, hover, selection, timeout, default index or OS
   prompt disappearance. The result is a non-cloneable `Receipt<R>`, not a
   write/close permission. Pending state rejects further button/keyboard
   answers, including additional Escape; cancellation of an already
   in-progress worker operation is a separate worker-owned workflow.
6. Move the receipt to the worker. `receipt.redeem(&fresh_review)` checks
   the exact original state and consumes a one-shot atomic admission token.
   Dropping/retiring the dialog before redemption revokes queued work.
   Retirement does not undo an already redeemed operation. On success consume
   `ReviewedOutcome::into_parts()` to read the exact ticket, review and
   explicit Choice. The worker still uses its actual operations and barriers.
   A stale review does not become permission to use the new one.
7. Only acknowledge a worker terminal outcome with `complete(ticket)` and
   close the exact native focus owner if it still belongs to this dialog.
   On failure or cancelled picker, do not replay the answer; read a new worker
   review or resume the old actual document. `retire(ticket)` alone revokes
   UI admission and returns no choice at all; it does not resume, discard or
   save a document. If the old worker review is stale, even Cancel does not
   authorize resuming a replaced token: retire presentation and reconcile
   the actual worker state safely.

### Dirty-document worker path

An explicit Cancel requests worker `resume(old_token)` (if still the matching
review), preserving history and rebinding input/focus to the returned token.
Save asks the worker to `save(stamp, Save::Current/As, HostWork::Settled)` with
the actual reviewed destination; if Save As is required, a real picker and
current destination admission own it. Only a confirmed
`SaveResult::Saved { stamp: new_stamp, .. }` and fresh clean worker review can
lead to `commit(new_stamp, Leave::OnlyIfClean, reviewed_next, Settled)`.
A failed save, unconfirmed durability, user-cancelled picker or stale review
does not mean discard. A separate explicit Discard uses the exact reviewed
original stamp and `Leave::DiscardReviewedChanges`, never the Save stamp by
guessing. Actual worker commit remains authoritative, including replacement
preparation and final barrier.

For native window close, the host still has to satisfy its platform lifecycle
gate and barrier. One possible composition after a successful worker-owned
Close is to obtain the **fresh current gallery/closed revision** (not a dirty
canvas revision) and have Services request native exit for that now-verified
clean state, with no duplicate discard prompt; actual worker/session/platform
integration must establish and verify this ordering. For Quit retain the
existing multi-window guard. This surface alone is neither close interception
nor shell integration.

## GPUI rendering connection

Use `native::scope_dispatch(&presentation, answer, focus_notice)` for both
native button callbacks and the active modal root keyboard capture; it
captures the exact presentation Ticket. The Answer callback receives
Request, not an action to execute directly. FocusNotice is a lifecycle
notification for held input cancellation; it is never a document action.
Native shortcuts do not dispatch through this modal.

Persist a `native::DecisionScroll::default()` per displayed modal. Call
`native::render(&presentation, &focus, style, access, dispatch, &scroll, cx)`,
where Style supplies measured viewport Geometry, themed Colours and Routing.
Geometry bounds width/height, uses stacked actions for narrow/shallow
viewports, and has a vertically scrollable body. The ScrollHandle tracks
actual body child positions and reveals the focused current action on a
changed owner/focus/geometry only, not every unrelated render. Native registry
and presentation metadata must match exactly or render returns
StalePresentation: retain modal ownership, clear admissions and render an
inert fallback until the state is reconciled, not the old active background.

Choose one routing mode: AlreadyCapturedByHost if the shell's one root
capture uses the same scope_dispatch, or CaptureHere to attach
native_focus::capture_keys once on this active modal root. Never call both,
never attach a second Enter/Space native key action, and do not attach
independent direct on_click handlers. NativeFocus's control builder admits
Mouse/Touch and explicit accessible focus/click through the same route,
filters GPUI ClickEvent::Keyboard, and redeems the model's one-shot key-up
receipt before delivering the choice. Existing keymap processing precedes
raw capture; don't register competing native keymap actions for these keys.

The surface calls `native_focus::modal_surface`, overrides the supported
GPUI role to AlertDialog for destructive decisions or Dialog for ordinary
ones, and sets a localized label and description. Buttons use Role::Button,
unique semantic IDs, localized label/detail and a visible disabled reason.
Pending feedback uses Role::Status. GPUI 0.3.0 exposes these roles through
AccessKit (0.24.0 [Role](https://docs.rs/accesskit/0.24.0/accesskit/enum.Role.html)).
It also exposes track_focus, aria_label, aria_description, accessibility_id,
role, occlude, overflow_y_scroll, track_scroll, and ScrollHandle::new and
scroll_to_item. The exact cached GPUI 0.3.0 crate was checked (SHA-256
`92c8921628e3982138048a3f759d156040a440ca299c99977a8472e4c311035c`).
The native focus module supplies actual focus handles, capture and the
duplicate-keyboard-click guard; this module adds no new activation path.

GPUI's pinned ordinary Div does **not** expose native aria_disabled,
aria_hidden or aria_modal setters. Descriptive text plus absent handlers is
not a verified native disabled state or modal announcement. Avoid covered
native nodes entirely, not just a visually occluding background. Focus
edge appearance and color contrast are caller-themed; actual native visual
contrast, focused scroll visibility, localized text wrap, small-window
behavior, modal/status speech, AccessKit role/name/state, keyboard traversal
and OS screen-reader interactions have not been observed.

This increment was source-tested with the real independent focus model,
including keyboard-only Enter default Cancel, Tab trapping/wrapping/skip of
disabled options, Escape on focused Discard returning Cancel, stale
modal/review/generation, queued revocation, one receipt and pending inert
controls, and no choice from focus/resize. The native view and
core-adapter helper have **not** been compiled with the GPUI dependency
graph or run; native tests remain explicit gates. Test actual shell dirty
close/switch with a failed Save As, cancelled chooser, stale worker review,
close/Escape, Enter/Space single action, document history preservation, save
readback, explicit discard, worker barrier, multi-window Quit refusal, and
fresh close without duplicate OS prompts. Inspect actual AccessKit trees,
focus restore and AT action outcomes on Linux Wayland/X11, Windows and macOS.
