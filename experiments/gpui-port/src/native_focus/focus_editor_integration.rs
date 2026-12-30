//! Integration at actual model/worker-port boundaries, not a native UI test.
//! The only doubles are opaque native-handle identities and recorded engine
//! or command-owner invocations. No synthetic OS event or CanvasSession proof.

use crate::focus_accessibility;

// The private, generic registry used verbatim by NativeFocus. This lets the
// test inspect actual one-shot activation admission without creating an OS
// window or inventing a surrogate GPUI framework.
use super::state as registry;

use crate::{
    command_palette_model as palette, command_palette_view as view, decision_dialog as dialog,
    dispatch::{self, AfterCancel, CoreMove, CoreSample, Dispatcher, SessionPort, SessionToken, Transition},
    input_bridge::{self, Command, ContactKey, Kind, Pressure, Rejection},
    native_input::{self, Device, NativeInput, Point, Tool, platform_pen::Pen},
    search_editor::{EditorPermit, Effect, QueryBuffer, QueryEdit},
    shortcut_binding as shortcut, studio_menu as menu,
    viewport::{Geometry, LogicalRect, TargetLimits},
};
use focus_accessibility::{
    Control, FocusId, Key, KeyDown, Modifiers, Origin, OwnerEpoch, Role, Scope, Shortcut, ShortcutScope,
};
use palette::Host as _;
use registry::{Registry, Route};
use std::{
    fmt::Debug,
    num::NonZeroU64,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

type TestResult<T = ()> = Result<T, String>;

fn ok<T, E: Debug>(result: Result<T, E>) -> TestResult<T> {
    result.map_err(|error| format!("{error:?}"))
}

fn some<T>(value: Option<T>, context: &str) -> TestResult<T> {
    value.ok_or_else(|| format!("missing {context}"))
}

const WORK: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN);
const PALETTE: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(1));
const MENU: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(2));
const DECISION: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(3));
const NEXT: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(4));
const CANVAS: FocusId = FocusId { owner: WORK, control: 30 };

fn frame(n: u64) -> TestResult<NonZeroU64> {
    some(NonZeroU64::new(n), "nonzero frame")
}

fn canvas() -> Control {
    Control {
        id: CANVAS,
        scope: Scope::Workspace,
        role: Role::Canvas,
        label_key: "Canvas",
        label: "Canvas".into(),
        tab_order: 0,
        visible: true,
        enabled: true,
    }
}

// Handles are opaque integers here, allocated separately from semantic IDs.
// Every transfer, revocation and ticket below uses the actual native registry.
#[derive(Default)]
struct FocusFixture {
    registry: Registry<u64>,
    handle: u64,
}

impl FocusFixture {
    fn install(&mut self, generation: u64, mut controls: Vec<Control>) -> TestResult<Route> {
        controls.insert(0, canvas());
        assert!(self.registry.active());
        let handle = &mut self.handle;
        ok(self.registry.replace_frame(generation, controls, |_| {
            *handle += 1;
            *handle
        }))
    }

    fn actual(&self) -> Option<u64> {
        self.registry.focused_handle().copied()
    }

    fn down(&mut self, logical: &str, event: KeyDown) -> Route {
        let actual = self.actual();
        self.registry.key_down(self.registry.stamp(), actual.as_ref(), logical, event, true)
    }

    fn up(&mut self, logical: &str, key: Key) -> Route {
        let actual = self.actual();
        self.registry.key_up(self.registry.stamp(), actual.as_ref(), logical, key, Modifiers::default())
    }
}

fn down(key: Key) -> KeyDown {
    KeyDown { key, modifiers: Modifiers::default(), held: false, composing: false, shortcut: None }
}

fn ready() -> palette::Readiness {
    palette::Readiness {
        canvas_shown: true,
        input_quiescent: true,
        commands_drained: true,
        no_other_modal_or_mode: true,
        no_held_or_dragging_input: true,
        no_plugin_key_capture: true,
    }
}

fn capture(
    model: &palette::Palette<SessionToken>,
    host: &CommandRecorder,
    ticket: palette::OpenTicket,
    modal: OwnerEpoch,
    generation: u64,
    editor: view::SearchEditor,
) -> TestResult<view::Presentation<SessionToken>> {
    ok(view::Presentation::capture(
        model,
        host,
        view::stamp(host.owner, ticket, modal, frame(generation)?),
        view::Geometry::for_body(680, 500),
        editor,
    ))
}

fn row<'a>(presentation: &'a view::Presentation<SessionToken>, name: &str) -> TestResult<&'a view::Row> {
    some(presentation.rows().iter().find(|row| row.id().as_str() == name), name)
}

#[derive(Clone, Debug, PartialEq)]
enum Touch {
    Tilt(bool),
    Down(u64, Kind, Vec<CoreSample>),
    Move,
    Up,
    Cancel,
    Other,
}

/// Recording the real SessionPort calls makes the action boundary observable.
/// This is not a CanvasSession or a claim about actual artwork history.
#[derive(Default)]
struct Port {
    touches: Mutex<Vec<Touch>>,
    quiescent: AtomicBool,
}

impl Port {
    fn record(&self, event: Touch) {
        if let Ok(mut touches) = self.touches.lock() {
            touches.push(event);
        }
    }

    fn trace(&self) -> TestResult<Vec<Touch>> {
        self.touches.lock().map(|trace| trace.clone()).map_err(|_| "port trace poisoned".into())
    }
}

impl SessionPort for Port {
    type Action = ();
    fn set_pen_tilt_known(&self, known: bool) {
        self.record(Touch::Tilt(known));
    }
    fn touch_down(&self, id: u64, kind: Kind, samples: Vec<CoreSample>) -> Vec<()> {
        self.record(Touch::Down(id, kind, samples));
        Vec::new()
    }
    fn touch_move(&self, _: u64, _: Vec<CoreSample>) -> Vec<()> {
        self.record(Touch::Move);
        Vec::new()
    }
    fn touch_moves(&self, _: Vec<CoreMove>) -> Vec<()> {
        self.record(Touch::Move);
        Vec::new()
    }
    fn touch_up(&self, _: u64, _: Vec<CoreSample>) -> Vec<()> {
        self.record(Touch::Up);
        Vec::new()
    }
    fn touch_cancel_one(&self, _: u64) -> Vec<()> {
        self.record(Touch::Other);
        Vec::new()
    }
    fn touch_cancel(&self) -> Vec<()> {
        self.record(Touch::Cancel);
        Vec::new()
    }
    fn touch_pointers(&self, _: Vec<u64>) -> Vec<()> {
        self.record(Touch::Other);
        Vec::new()
    }
    fn touch_tick(&self, _: f64) -> Vec<()> {
        self.record(Touch::Other);
        Vec::new()
    }
    fn touch_deadline(&self) -> Option<f64> {
        None
    }
    fn cancellation_quiescent(&self) -> bool {
        self.quiescent.load(Ordering::Acquire)
    }
}

fn session() -> TestResult<(Dispatcher<Port>, Arc<Port>, SessionToken)> {
    let port = Arc::new(Port::default());
    let mut dispatcher = ok(Dispatcher::new(16, 16))?;
    let token = ok(dispatcher.attach(Arc::clone(&port)))?;
    Ok((dispatcher, port, token))
}

struct CommandRecorder {
    owner: SessionToken,
    context: palette::Context,
    invocations: Vec<(SessionToken, palette::Target)>,
    hardware: Vec<shortcut::Binding>,
    palette_opens: usize,
    plugin_checks: usize,
}

impl CommandRecorder {
    fn new(owner: SessionToken) -> Self {
        Self {
            owner,
            context: palette::Context { can_undo: true, ..palette::Context::default() },
            invocations: Vec::new(),
            hardware: Vec::new(),
            palette_opens: 0,
            plugin_checks: 0,
        }
    }
}

impl palette::Host<SessionToken> for CommandRecorder {
    fn context(&self, _: SessionToken) -> palette::Context {
        self.context
    }
    fn supports(&self, owner: SessionToken, target: palette::Target) -> bool {
        owner == self.owner
            && matches!(
                target,
                palette::Target::Key(
                    palette::KeyIntent::Paint | palette::KeyIntent::Undo | palette::KeyIntent::FitView
                )
            )
    }
    fn invoke(&mut self, owner: SessionToken, target: palette::Target) -> palette::Receipt {
        if self.supports(owner, target) {
            self.invocations.push((owner, target));
            palette::Receipt::Applied
        } else {
            palette::Receipt::Refused
        }
    }
}

impl shortcut::ShortcutHost<SessionToken> for CommandRecorder {
    fn admit_key(&mut self, _: shortcut::Focus<SessionToken>, _: shortcut::Gesture, _: bool) -> shortcut::KeyAdmission {
        self.plugin_checks += 1;
        shortcut::KeyAdmission::Default
    }

    fn supports_shortcut(&self, focus: shortcut::Focus<SessionToken>, binding: shortcut::Binding) -> bool {
        self.supports(focus.owner, binding.target())
    }

    fn invoke_shortcut(
        &mut self,
        focus: shortcut::Focus<SessionToken>,
        binding: shortcut::Binding,
    ) -> palette::Receipt {
        if self.supports_shortcut(focus, binding) {
            self.hardware.push(binding);
            palette::Receipt::Applied
        } else {
            palette::Receipt::Refused
        }
    }

    fn supports_palette_open(&self, focus: shortcut::Focus<SessionToken>) -> bool {
        self.owner == focus.owner
    }
    fn open_palette(&mut self, focus: shortcut::Focus<SessionToken>) -> palette::Receipt {
        if self.supports_palette_open(focus) {
            self.palette_opens += 1;
            palette::Receipt::Applied
        } else {
            palette::Receipt::Refused
        }
    }
}

/// The real shell must perform these checks when receiving QueryEdit. This
/// tiny test adapter intentionally uses the actual query and palette models;
/// it is not a proposed replacement for the native shell's dispatch.
fn apply_edit(
    buffer: &QueryBuffer,
    edit: &QueryEdit,
    focus: &FocusFixture,
    presentation: &view::Presentation<SessionToken>,
    model: &mut palette::Palette<SessionToken>,
) -> TestResult<()> {
    if !buffer.permit().is_live()
        || buffer.composing()
        || edit.owner != presentation.search_id()
        || buffer.permit().id() != edit.owner
        || buffer.revision() != edit.revision
        || buffer.committed_text() != edit.query
        || focus.registry.focused() != Some(edit.owner)
        || focus.registry.scope() != Scope::Modal(presentation.stamp().modal())
    {
        return Err("stale/uncommitted query callback".into());
    }
    let request = ok(presentation.edit_query(&edit.query))?;
    ok(presentation.validate(&request))?;
    let view::Action::EditQuery(query) = request.action() else {
        return Err("wrong query request".into());
    };
    ok(model.set_query(presentation.stamp().owner(), presentation.stamp().open(), query, palette::Focus::Search))
}

fn accept_row(
    presentation: &view::Presentation<SessionToken>,
    request: &view::Request<SessionToken>,
    model: &mut palette::Palette<SessionToken>,
    host: &mut CommandRecorder,
) -> TestResult<palette::Outcome> {
    ok(presentation.validate(request))?;
    let view::Action::Activate(ticket) = request.action() else {
        return Err("not a row activation".into());
    };
    Ok(model.handle(
        presentation.stamp().owner(),
        presentation.stamp().open(),
        ready(),
        palette::Focus::Row(*ticket),
        &[palette::Event::Click(*ticket)],
        host,
    ))
}

#[test]
fn ime_preview_does_not_publish_query_and_committed_edit_invalidates_old_rows() -> TestResult {
    let (_worker, port, owner) = session()?;
    let mut host = CommandRecorder::new(owner);
    let mut model = palette::Palette::default();
    let ticket = ok(model.open(owner, ready(), palette::Focus::Canvas))?;
    let initial = capture(&model, &host, ticket, PALETTE, 2, view::SearchEditor::Ready)?;
    let old_paint = row(&initial, "tool.paint")?;
    let old_request = ok(initial.activate_control(initial.row_id(old_paint), Origin::Pointer))?;
    let old_row_ticket = old_paint.ticket();
    let mut focus = FocusFixture::default();
    assert_eq!(focus.install(1, vec![])?, Route::Focus(Some(CANVAS)));
    assert_eq!(
        focus.registry.open_modal(focus.registry.stamp(), PALETTE, Some(initial.search_id())),
        Route::Focus(None)
    );
    assert_eq!(focus.install(2, initial.controls())?, Route::Focus(Some(initial.search_id())));

    let mut buffer = QueryBuffer::new(EditorPermit::new(initial.search_id()), model.query());
    assert_eq!(buffer.preedit(None, "ぺいんと", Some(0..2)), Effect::Preview);
    assert_eq!(buffer.visible_text(), "ぺいんと");
    assert_eq!(buffer.committed_text(), "");
    assert_eq!(model.query(), "");
    assert_eq!(model.rows(owner, ticket).map(|r| r.len()), Ok(initial.rows().len()));
    for (key, name) in [(Key::Enter, "enter"), (Key::Escape, "escape"), (Key::Tab, "tab")] {
        assert_eq!(
            focus.down(name, KeyDown { composing: buffer.composing(), ..down(key) }),
            Route::Owner(initial.search_id())
        );
        assert_eq!(focus.up(name, key), Route::Owner(initial.search_id()));
    }
    // Even a mistakenly forwarded preedit notification is refused by the
    // owner adapter; no command selection or query can be published.
    assert!(apply_edit(&buffer, &buffer.change(), &focus, &initial, &mut model).is_err());
    assert_eq!(buffer.replace(None, "paint"), Effect::Committed);
    let edit = buffer.change();
    apply_edit(&buffer, &edit, &focus, &initial, &mut model)?;
    assert_eq!(model.query(), "paint");
    assert_eq!(buffer.reconcile(model.query()), Effect::Unchanged);
    let updated = capture(&model, &host, ticket, PALETTE, 3, view::SearchEditor::Ready)?;
    assert_eq!(focus.install(3, updated.controls())?, Route::Focus(Some(updated.search_id())));
    assert_eq!(updated.validate(&old_request), Err(view::Error::Stale));
    assert_eq!(
        model.handle(
            owner,
            ticket,
            ready(),
            palette::Focus::Search,
            &[palette::Event::Click(old_row_ticket)],
            &mut host
        ),
        palette::Outcome::Refused(palette::Reject::Stale)
    );
    assert!(host.invocations.is_empty());
    assert!(port.trace()?.is_empty());
    Ok(())
}

#[test]
fn keyboard_release_and_pointer_assistive_echo_invoke_at_most_one_palette_target() -> TestResult {
    let (_worker, port, owner) = session()?;
    let mut host = CommandRecorder::new(owner);
    let mut model = palette::Palette::default();
    let ticket = ok(model.open(owner, ready(), palette::Focus::Canvas))?;
    let p = capture(&model, &host, ticket, PALETTE, 2, view::SearchEditor::Ready)?;
    let id = p.row_id(row(&p, "tool.paint")?);
    let mut focus = FocusFixture::default();
    let _ = focus.install(1, vec![])?;
    assert_eq!(focus.registry.open_modal(focus.registry.stamp(), PALETTE, Some(id)), Route::Focus(None));
    assert_eq!(focus.install(2, p.controls())?, Route::Focus(Some(id)));
    let original_stamp = focus.registry.stamp();
    let binding = some(focus.registry.binding(id), "current focused binding")?;
    assert_eq!(binding.stamp, original_stamp);
    assert!(binding.focus_visible);
    let down_route = focus.down("enter", down(Key::Enter));
    assert_eq!(down_route, Route::Consume);
    assert!(down_route.consumed());
    for _ in 0..16 {
        assert_eq!(focus.down("enter", KeyDown { held: true, ..down(Key::Enter) }), Route::Consume);
    }
    let Route::Activate(release) = focus.up("enter", Key::Enter) else {
        return Err("missing admitted key-up activation".into());
    };
    let admitted = some(focus.registry.redeem(release), "one key-up receipt")?;
    assert_eq!(admitted, id);
    assert_eq!(focus.registry.redeem(release), None);
    let request = ok(p.activate_control(admitted, Origin::Keyboard))?;
    assert_eq!(accept_row(&p, &request, &mut model, &mut host)?, palette::Outcome::Invoked(palette::Receipt::Applied));
    assert!(model.shields_canvas());
    assert_eq!(focus.registry.pointer_or_assistive(original_stamp, id, Origin::Keyboard), Route::Consume);
    assert_eq!(focus.up("enter", Key::Enter), Route::Consume);
    // Even a second *admitted* pointer/AT notification during the closing
    // turn cannot replay the already consumed palette invocation.
    for origin in [Origin::Pointer, Origin::Assistive] {
        let Route::Activate(echo) = focus.registry.pointer_or_assistive(original_stamp, id, origin) else {
            return Err("expected independently admitted pointer/AT notification".into());
        };
        let echoed = some(focus.registry.redeem(echo), "echo ID")?;
        let request = ok(p.activate_control(echoed, origin))?;
        assert_eq!(accept_row(&p, &request, &mut model, &mut host)?, palette::Outcome::Refused(palette::Reject::Stale));
    }
    assert_eq!(host.invocations, [(owner, palette::Target::Key(palette::KeyIntent::Paint))]);
    assert_eq!(focus.registry.close_modal(focus.registry.stamp(), PALETTE), Route::Focus(Some(CANVAS)));
    ok(model.release(owner, ticket))?;
    assert!(!model.shields_canvas());
    assert_eq!(focus.registry.pointer_or_assistive(original_stamp, id, Origin::Assistive), Route::Consume);
    assert!(port.trace()?.is_empty());
    Ok(())
}

#[test]
fn disabled_row_and_unmounted_editor_do_not_admit_focus_activation_or_query() -> TestResult {
    let (_worker, _, owner) = session()?;
    let mut host = CommandRecorder::new(owner);
    host.context.can_undo = false;
    let mut model = palette::Palette::default();
    let ticket = ok(model.open(owner, ready(), palette::Focus::Canvas))?;
    let p = capture(&model, &host, ticket, PALETTE, 2, view::SearchEditor::Unavailable("Editor not mounted"))?;
    let undo = row(&p, "history.undo")?;
    let disabled = p.row_id(undo);
    assert_eq!(undo.available, Err(palette::Disabled::NoUndo));
    assert_eq!(p.edit_query("undo"), Err(view::Error::Hidden));
    assert_eq!(p.request_focus(p.search_id(), Origin::Assistive), Err(view::Error::Hidden));
    assert_eq!(p.activate_control(disabled, Origin::Pointer), Err(view::Error::Disabled(palette::Disabled::NoUndo)));
    let mut focus = FocusFixture::default();
    let _ = focus.install(1, vec![])?;
    let _ = focus.registry.open_modal(focus.registry.stamp(), PALETTE, Some(p.close_id()));
    assert_eq!(focus.install(2, p.controls())?, Route::Focus(Some(p.close_id())));
    let binding = some(focus.registry.binding(disabled), "visible disabled row")?;
    assert!(binding.handle.is_none());
    assert!(!binding.control.enabled);
    assert_eq!(focus.registry.request_focus(focus.registry.stamp(), disabled, Origin::Assistive), Route::Consume);
    assert_eq!(
        focus.registry.pointer_or_assistive(focus.registry.stamp(), disabled, Origin::Assistive),
        Route::Consume
    );
    assert!(host.invocations.is_empty());
    Ok(())
}

fn menu_context(owner: SessionToken, revision: u64, ready: bool) -> TestResult<menu::Context<SessionToken>> {
    Ok(menu::Context {
        owner,
        revision: frame(revision)?,
        active_window: true,
        document_open: true,
        ready,
        observed: None,
    })
}

#[test]
fn menu_palette_same_catalog_id_has_distinct_modal_owner_and_consumes_one_route() -> TestResult {
    let (_worker, port, owner) = session()?;
    let mut host = CommandRecorder::new(owner);
    let mut menu_gate = menu::MenuGate::new(frame(41)?);
    let context = menu_context(owner, 1, true)?;
    let snapshot = ok(menu_gate.publish(context, menu::NativeCapability::StoredOnly, true, &host))?;
    let menu_view = ok(menu::Fallback::new(
        &snapshot,
        menu::Path::Group(menu::Group::Edit),
        frame(2)?,
        MENU,
        Scope::Modal(MENU),
        menu::Geometry::for_body(420, 500),
    ))?;
    let undo_control = some(menu_view.controls().into_iter().find(|c| c.label_key == "history.undo"), "menu undo")?;
    let menu_request = ok(menu_view.activate(undo_control.id, Origin::Pointer))?;
    let menu::Event::Activate(menu_ticket) = menu_request.event() else { return Err("not a menu ticket".into()) };
    let mut model = palette::Palette::default();
    let ticket = ok(model.open(owner, ready(), palette::Focus::Canvas))?;
    let palette_view = capture(&model, &host, ticket, PALETTE, 2, view::SearchEditor::Ready)?;
    let palette_undo = palette_view.row_id(row(&palette_view, "history.undo")?);
    assert_eq!(undo_control.id.control, palette_undo.control);
    assert_ne!(undo_control.id, palette_undo);
    assert_eq!(palette_view.activate_control(undo_control.id, Origin::Assistive), Err(view::Error::Stale));
    assert_eq!(menu_view.activate(palette_undo, Origin::Keyboard), Err(menu::Error::Stale));
    let mut focus = FocusFixture::default();
    let _ = focus.install(1, vec![])?;
    let _ = focus.registry.open_modal(focus.registry.stamp(), PALETTE, Some(palette_undo));
    let mut controls = palette_view.controls();
    controls.extend(menu_view.controls());
    let _ = focus.install(2, controls)?;
    // Even a present but covered owner cannot acquire a native handle.
    assert!(focus.registry.binding(undo_control.id).is_none());
    assert_eq!(
        focus.registry.pointer_or_assistive(focus.registry.stamp(), undo_control.id, Origin::Pointer),
        Route::Consume
    );
    // Published menu must be revoked or fail live readiness during a palette.
    assert_eq!(
        menu_gate.dispatch(menu_ticket, menu_context(owner, 1, false)?, &mut host),
        Err(menu::Error::Disabled(menu::MenuDisabled::NotReady))
    );
    assert!(host.invocations.is_empty());
    assert_eq!(menu_gate.dispatch(menu_ticket, context, &mut host), Err(menu::Error::Stale));
    // Close the palette and publish a fresh menu after the real scope changes.
    ok(model.cancel(owner, ticket))?;
    assert_eq!(focus.registry.close_modal(focus.registry.stamp(), PALETTE), Route::Focus(Some(CANVAS)));
    ok(model.release(owner, ticket))?;
    let fresh_context = menu_context(owner, 2, true)?;
    let fresh = ok(menu_gate.publish(fresh_context, menu::NativeCapability::StoredOnly, true, &host))?;
    let menu_view = ok(menu::Fallback::new(
        &fresh,
        menu::Path::Group(menu::Group::Edit),
        frame(3)?,
        MENU,
        Scope::Modal(MENU),
        menu::Geometry::for_body(420, 500),
    ))?;
    let _ = focus.registry.open_modal(focus.registry.stamp(), MENU, Some(undo_control.id));
    assert_eq!(focus.install(3, menu_view.controls())?, Route::Focus(Some(undo_control.id)));
    assert_eq!(focus.down("space", down(Key::Space)), Route::Consume);
    let Route::Activate(release) = focus.up("space", Key::Space) else { return Err("missing menu activation".into()) };
    let id = some(focus.registry.redeem(release), "menu release ID")?;
    let request = ok(menu_view.activate(id, Origin::Keyboard))?;
    ok(menu_view.validate(request))?;
    let menu::Event::Activate(fresh_ticket) = request.event() else { return Err("missing menu command".into()) };
    assert_eq!(menu_gate.dispatch(fresh_ticket, fresh_context, &mut host), Ok(palette::Receipt::Applied));
    assert_eq!(menu_gate.dispatch(fresh_ticket, fresh_context, &mut host), Err(menu::Error::Stale));
    assert_eq!(focus.registry.pointer_or_assistive(focus.registry.stamp(), id, Origin::Keyboard), Route::Consume);
    assert_eq!(host.invocations, [(owner, palette::Target::Key(palette::KeyIntent::Undo))]);
    assert!(port.trace()?.is_empty());
    Ok(())
}

#[test]
fn stale_editor_event_after_close_or_owner_replacement_cannot_publish_query() -> TestResult {
    let (_worker, port, owner) = session()?;
    let (_replacement_worker, _, replacement) = session()?;
    let host = CommandRecorder::new(owner);
    let mut model = palette::Palette::default();
    let open = ok(model.open(owner, ready(), palette::Focus::Canvas))?;
    let p = capture(&model, &host, open, PALETTE, 2, view::SearchEditor::Ready)?;
    let mut focus = FocusFixture::default();
    assert_eq!(focus.install(1, vec![])?, Route::Focus(Some(CANVAS)));
    let canvas = some(focus.actual(), "original canvas")?;
    let _ = focus.registry.open_modal(focus.registry.stamp(), PALETTE, Some(p.search_id()));
    assert_eq!(focus.install(2, p.controls())?, Route::Focus(Some(p.search_id())));
    let handle = some(focus.actual(), "original editor")?;
    let mut buffer = QueryBuffer::new(EditorPermit::new(p.search_id()), "");
    let old_permit = buffer.permit().clone();
    assert_eq!(buffer.replace(None, "paint"), Effect::Committed);
    let queued = buffer.change();
    let stale_stamp = focus.registry.stamp();
    assert_eq!(buffer.select_byte(1, true), Effect::Preview);
    let selection = buffer.selection();
    assert_eq!(buffer.preedit(None, "仮", None), Effect::Preview);
    assert_eq!(buffer.visible_text(), "p仮");
    // The shell can retire the permit before native blur reaches the old entity.
    old_permit.revoke();
    assert!(!buffer.composing(), "retired editor still composing");
    assert_eq!(buffer.visible_text(), queued.query);
    assert_eq!(buffer.selection(), selection);
    assert_eq!(buffer.change(), queued);
    ok(model.cancel(owner, open))?;
    assert_eq!(focus.registry.close_modal(focus.registry.stamp(), PALETTE), Route::Focus(Some(CANVAS)));
    assert_eq!(focus.actual(), Some(canvas));
    ok(model.release(owner, open))?;
    let host = CommandRecorder::new(replacement);
    let next_open = ok(model.open(replacement, ready(), palette::Focus::Canvas))?;
    let next = capture(&model, &host, next_open, NEXT, 3, view::SearchEditor::Ready)?;
    let _ = focus.registry.open_modal(focus.registry.stamp(), NEXT, Some(next.search_id()));
    assert_eq!(focus.install(3, next.controls())?, Route::Focus(Some(next.search_id())));
    assert_ne!(some(focus.actual(), "replacement editor")?, handle);
    let mut fresh = QueryBuffer::new(EditorPermit::new(next.search_id()), model.query());
    assert_eq!(fresh.preedit(None, "新", None), Effect::Preview);
    assert_eq!(buffer.cancel_preedit(), Effect::Preview);
    assert_eq!(fresh.visible_text(), "新");
    assert!(fresh.composing());
    assert!(apply_edit(&buffer, &queued, &focus, &next, &mut model).is_err());
    assert_eq!(buffer.replace(None, "late"), Effect::Rejected);
    assert_eq!(model.query(), "");
    assert_eq!(model.set_query(owner, open, "late", palette::Focus::Search), Err(palette::Reject::Stale));
    assert_eq!(focus.registry.request_focus(stale_stamp, p.search_id(), Origin::Assistive), Route::Consume);
    assert_eq!(next.request_focus(p.search_id(), Origin::Assistive), Err(view::Error::Stale));
    assert!(port.trace()?.is_empty());
    Ok(())
}

fn shortcut_key(key: shortcut::Key, mods: shortcut::Modifiers, repeated: bool) -> shortcut::KeyDown {
    shortcut::KeyDown { platform: shortcut::Platform::Other, key, mods, repeated, prefer_character_input: false }
}

#[test]
fn composing_search_admits_no_hardware_undo_and_old_typing_release_never_reaches_canvas_owner() -> TestResult {
    let (_worker, port, owner) = session()?;
    let mut host = CommandRecorder::new(owner);
    let mut model = palette::Palette::default();
    let ticket = ok(model.open(owner, ready(), palette::Focus::Canvas))?;
    let p = capture(&model, &host, ticket, PALETTE, 2, view::SearchEditor::Ready)?;
    let mut focus = FocusFixture::default();
    let _ = focus.install(1, vec![])?;
    let _ = focus.registry.open_modal(focus.registry.stamp(), PALETTE, Some(p.search_id()));
    let _ = focus.install(2, p.controls())?;
    let mut buffer = QueryBuffer::new(EditorPermit::new(p.search_id()), "");
    assert_eq!(buffer.preedit(None, "日本", None), Effect::Preview);
    let mut keys = shortcut::ShortcutGate::default();
    // The host must observe actual composition, not only the platform's
    // prefer_character_input flag. While composing use Typing/local scope.
    let typing = shortcut::Focus { owner, generation: 2, scope: shortcut::Scope::Typing, ready: false };
    let command = shortcut::Modifiers { control: true, ..Default::default() };
    for key in [shortcut::Key::Enter, shortcut::Key::Escape, shortcut::Key::Down] {
        assert_eq!(
            keys.key_down(typing, shortcut_key(key, shortcut::Modifiers::default(), false), &mut host),
            shortcut::Decision::PassThrough
        );
        assert_eq!(keys.key_up(typing, key, shortcut::Modifiers::default()), shortcut::Decision::PassThrough);
    }
    assert_eq!(
        keys.key_down(typing, shortcut_key(shortcut::Key::Z, command, false), &mut host),
        shortcut::Decision::PassThrough
    );
    let raw = KeyDown {
        key: Key::Other,
        modifiers: Modifiers { other: true, shift: false },
        held: false,
        composing: buffer.composing(),
        shortcut: Some(Shortcut { scope: ShortcutScope::Document, repeatable: true }),
    };
    assert_eq!(focus.down("z", raw), Route::Owner(p.search_id()));
    assert_eq!(buffer.committed_text(), "");
    assert_eq!(model.query(), "");
    buffer.revoke();
    ok(model.cancel(owner, ticket))?;
    assert_eq!(focus.registry.close_modal(focus.registry.stamp(), PALETTE), Route::Focus(Some(CANVAS)));
    ok(model.release(owner, ticket))?;
    let canvas = shortcut::Focus { owner, generation: 3, scope: shortcut::Scope::Canvas, ready: true };
    // The separate shortcut gate's Passed release is not an admission to
    // a new native input owner. The actual focus registry consumes this.
    assert_eq!(keys.key_up(canvas, shortcut::Key::Z, command), shortcut::Decision::PassThrough);
    assert_eq!(focus.up("z", Key::Other), Route::Consume);
    assert_eq!(focus.down("z", KeyDown { held: true, composing: false, ..raw }), Route::Consume);
    assert_eq!(host.plugin_checks, 0);
    assert!(host.hardware.is_empty());
    assert!(host.invocations.is_empty());
    assert!(port.trace()?.is_empty());
    Ok(())
}

#[test]
fn alternative_shortcut_gate_native_click_claim_is_once_and_revoked_across_owners() -> TestResult {
    let (_worker, _, owner) = session()?;
    let (_next_worker, _, next) = session()?;
    let mut host = CommandRecorder::new(owner);
    // This tests the alternative GPUI-keyboard-click custody route separately,
    // not in parallel with the NativeFocus root capture tested above.
    let mut keys = shortcut::ShortcutGate::default();
    let button = shortcut::Focus { owner, generation: 7, scope: shortcut::Scope::PaletteButton, ready: true };
    let plain = shortcut::Modifiers::default();
    assert_eq!(
        keys.key_down(button, shortcut_key(shortcut::Key::Enter, plain, false), &mut host),
        shortcut::Decision::PassThrough
    );
    assert_eq!(keys.key_up(button, shortcut::Key::Enter, plain), shortcut::Decision::PassThrough);
    assert!(keys.claim_keyboard_click(button, shortcut::Key::Enter));
    assert!(!keys.claim_keyboard_click(button, shortcut::Key::Enter));
    assert_eq!(
        keys.key_down(button, shortcut_key(shortcut::Key::Space, plain, false), &mut host),
        shortcut::Decision::PassThrough
    );
    assert_eq!(keys.key_up(button, shortcut::Key::Space, plain), shortcut::Decision::PassThrough);
    let replacement =
        shortcut::Focus { owner: next, generation: 8, scope: shortcut::Scope::PaletteButton, ready: true };
    keys.revoke();
    assert!(!keys.claim_keyboard_click(replacement, shortcut::Key::Space));
    assert!(host.hardware.is_empty());
    assert!(host.invocations.is_empty());
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct WorkerReview {
    token: SessionToken,
    edits: u64,
    saved_sequence: u64,
}

fn review(owner: SessionToken) -> dialog::Review<WorkerReview> {
    dialog::Review { stamp: WorkerReview { token: owner, edits: 5, saved_sequence: 2 }, dirty: true, settled: true }
}

fn decision_spec(save: dialog::Availability) -> TestResult<dialog::Specification> {
    let action = |label: &str, detail: &str| dialog::ActionText { label: label.into(), detail: detail.into() };
    ok(dialog::Specification::dirty_leave(
        dialog::Text {
            title: "Unsaved changes".into(),
            detail: "The current artwork has edits.".into(),
            pending: "Working".into(),
        },
        dialog::DirtyActions {
            cancel: action("Keep editing", "Resume the artwork"),
            save: action("Save changes", "Continue only on success"),
            discard: action("Discard changes", "Unsaved changes will be lost"),
        },
        save,
        dialog::Availability::Enabled,
    ))
}

#[test]
fn real_native_input_and_dispatcher_drain_old_pen_hold_before_editor_and_decision() -> TestResult {
    let (mut worker, port, owner) = session()?;
    let mut input = ok(NativeInput::new(native_input::Route::NativeOnly))?;
    // A synthetic *device-report fixture*, not physical tablet qualification.
    assert!(!input.capabilities().native_pen_qualified);
    let geometry = ok(Geometry::new(
        LogicalRect { left: 10., top: 20., width: 100., height: 100. },
        2.,
        TargetLimits { max_edge: 1024, max_bytes: 1024 * 1024 },
    ))?;
    assert_eq!(input.set_geometry(Some(geometry)), Ok(None));
    assert_eq!(input.set_focus(input_bridge::Focus::Canvas), Ok(None));
    let pen = ok(Pen::appkit(false, Some(0.625), Some((0.3, -0.2))))?;
    let device = Device { slot: ContactKey { device: 3, contact: 8 }, tool: Tool::Pen(pen) };
    let point = Point { x: 25., y: 35., time: Duration::from_millis(8) };
    let old_epoch = input.epoch();
    let (pen_capture, first) = ok(input.down(old_epoch, device, input_bridge::Hit::Canvas, point))?;
    let Command::Down { id: old_id, kind: Kind::Stylus, sample, tilt_known: true } = first else {
        return Err("expected measured stylus admission".into());
    };
    assert_eq!(sample.pressure, Pressure::Measured(0.625));
    assert_eq!(sample.lean, pen.lean);
    assert_eq!((sample.x, sample.y), (30., 30.));
    ok(worker.submit(owner, dispatch::Request::Contact(first)))?;

    let mut palette = palette::Palette::default();
    assert_eq!(
        palette.open(
            owner,
            palette::Readiness {
                input_quiescent: false,
                no_held_or_dragging_input: false,
                commands_drained: false,
                ..ready()
            },
            palette::Focus::Canvas
        ),
        Err(palette::Reject::NotReady)
    );
    assert!(!palette.shields_canvas());
    assert_eq!(input.set_focus(input_bridge::Focus::Interface), Ok(Some(Command::CancelAll)));
    assert_eq!(input.count(), 0);
    assert_eq!(input.set_focus(input_bridge::Focus::Interface), Ok(None));
    // Use mandatory out-of-band cancellation to satisfy the router's cancel,
    // rather than enqueueing BOTH CancelAll and the Dispatcher barrier.
    ok(worker.begin_cancel(owner, AfterCancel::ResumeSameSession))?;
    assert_eq!(worker.advance(owner), Ok(dispatch::Progress::Executed)); // drain accepted pen down
    assert_eq!(worker.advance(owner), Ok(dispatch::Progress::Executed)); // mandatory cancellation
    assert_eq!(worker.advance(owner), Ok(dispatch::Progress::AwaitingQuiescence));
    assert!(matches!(worker.finish_cancel(owner), Err(dispatch::Reject::Busy)));
    // An independent port witness in this fixture; no actual core/OS proof.
    port.quiescent.store(true, Ordering::Release);
    let Transition::Resumed(resumed) = ok(worker.finish_cancel(owner))? else {
        return Err("expected resumed token".into());
    };
    assert_ne!(resumed, owner);
    assert!(matches!(
        worker.submit(owner, dispatch::Request::Contact(first)),
        Err(dispatch::Refused { reason: dispatch::Reject::Stale, .. })
    ));
    assert_eq!(input.up(pen_capture, device, Some(point)), Err(native_input::Reject::Admission(Rejection::StaleEpoch)));
    assert_eq!(
        port.trace()?,
        [Touch::Tilt(true), Touch::Down(old_id, Kind::Stylus, vec![sample.into()]), Touch::Cancel]
    );

    // This is an explicitly fresh open request after drain, not a replay of
    // the original refused/held-key request under the replacement token.
    let host = CommandRecorder::new(resumed);
    let open = ok(palette.open(resumed, ready(), palette::Focus::Canvas))?;
    let p = capture(&palette, &host, open, PALETTE, 2, view::SearchEditor::Ready)?;
    let mut focus = FocusFixture::default();
    let _ = focus.install(1, vec![])?;
    let _ = focus.registry.open_modal(focus.registry.stamp(), PALETTE, Some(p.search_id()));
    let _ = focus.install(2, p.controls())?;
    assert_eq!(
        input.down(input.epoch(), device, input_bridge::Hit::Canvas, point),
        Err(native_input::Reject::Admission(Rejection::NotCanvas))
    );
    let promoted = Device { slot: device.slot, tool: Tool::PromotedMouse };
    assert_eq!(
        input.down(input.epoch(), promoted, input_bridge::Hit::Canvas, point),
        Err(native_input::Reject::Admission(Rejection::CompatibilityMouse))
    );
    let mut buffer = QueryBuffer::new(EditorPermit::new(p.search_id()), "");
    assert_eq!(buffer.preedit(None, "青", None), Effect::Preview);
    assert_eq!(buffer.cancel_preedit(), Effect::Preview);
    buffer.revoke();
    ok(palette.cancel(resumed, open))?;
    assert_eq!(focus.registry.close_modal(focus.registry.stamp(), PALETTE), Route::Focus(Some(CANVAS)));
    ok(palette.release(resumed, open))?;

    let mut modal = dialog::Dialog::default();
    let review = review(resumed);
    let _ = ok(modal.open(DECISION, review.clone(), decision_spec(dialog::Availability::Enabled)?))?;
    let presentation = some(modal.presentation(), "reviewed decision")?;
    let _ = focus.registry.open_modal(focus.registry.stamp(), DECISION, presentation.initial_focus());
    let _ = focus.install(3, presentation.controls())?;
    assert_eq!(
        input.down(input.epoch(), device, input_bridge::Hit::Canvas, point),
        Err(native_input::Reject::Admission(Rejection::NotCanvas))
    );
    assert_eq!(focus.down("enter", down(Key::Enter)), Route::Consume);
    let Route::Activate(activation) = focus.up("enter", Key::Enter) else {
        return Err("missing Cancel receipt".into());
    };
    let cancel = some(focus.registry.redeem(activation), "reviewed Cancel focus")?;
    assert_eq!(Some(cancel), presentation.initial_focus());
    let receipt = ok(modal.respond(presentation.request(dialog::Input::Activate(cancel)), &review))?;
    let (ticket, exact, choice) = ok(receipt.redeem(&review))?.into_parts();
    assert_eq!(exact, review);
    assert_eq!(choice, dialog::Choice::Cancel);
    ok(modal.complete(ticket))?;
    assert_eq!(focus.registry.close_modal(focus.registry.stamp(), DECISION), Route::Focus(Some(CANVAS)));
    assert!(host.invocations.is_empty());
    assert_eq!(
        port.trace()?,
        [Touch::Tilt(true), Touch::Down(old_id, Kind::Stylus, vec![sample.into()]), Touch::Cancel]
    );

    // Restoration admits a fresh explicit down with new capture custody.
    assert_eq!(input.set_focus(input_bridge::Focus::Canvas), Ok(None));
    let (new_capture, new_down) = ok(input.down(input.epoch(), device, input_bridge::Hit::Canvas, point))?;
    assert_ne!(new_capture, pen_capture);
    let Command::Down { id: new_id, .. } = new_down else { return Err("new explicit down absent".into()) };
    assert_ne!(new_id, old_id);
    assert_eq!(input.up(pen_capture, device, None), Err(native_input::Reject::Admission(Rejection::StaleEpoch)));
    assert_eq!(input.count(), 1);
    Ok(())
}

#[test]
fn reviewed_discard_receipt_cannot_be_remapped_to_a_new_document_or_menu_command() -> TestResult {
    let (_old_worker, port, owner) = session()?;
    let (_new_worker, _, replacement) = session()?;
    let mut dialog = dialog::Dialog::default();
    let old = review(owner);
    let _ = ok(dialog.open(
        DECISION,
        old.clone(),
        decision_spec(dialog::Availability::Disabled("No save destination".into()))?,
    ))?;
    let p = some(dialog.presentation(), "decision")?;
    let discard = some(p.buttons().iter().find(|button| button.choice == dialog::Choice::Discard), "discard")?;
    let save = some(p.buttons().iter().find(|button| button.choice == dialog::Choice::Save), "save")?;
    assert!(!save.enabled);
    assert_eq!(dialog.respond(p.request(dialog::Input::Activate(save.id)), &old).err(), Some(dialog::Error::Disabled));
    let receipt = ok(dialog.respond(p.request(dialog::Input::Activate(discard.id)), &old))?;
    assert_eq!(receipt.redeem(&review(replacement)).err(), Some(dialog::Error::StaleReview));
    assert!(port.trace()?.is_empty());
    let mut host = CommandRecorder::new(owner);
    let mut menu = menu::MenuGate::new(frame(9)?);
    let ctx = menu_context(owner, 1, true)?;
    let snapshot = ok(menu.publish(ctx, menu::NativeCapability::StoredOnly, false, &host))?;
    let id = some(palette::CATALOG.iter().find(|c| c.id.as_str() == "history.undo"), "undo catalog entry")?.id;
    let menu_ticket = some(some(snapshot.row(id), "menu row")?.ticket(), "menu ticket")?;
    assert_eq!(menu.dispatch(menu_ticket, menu_context(replacement, 1, true)?, &mut host), Err(menu::Error::Stale));
    assert!(host.invocations.is_empty());
    Ok(())
}

#[test]
fn search_key_down_repeats_tab_escape_and_modal_restore_never_retarget_an_editor_press() -> TestResult {
    // Match the mounted Studio root's present policy: no classified global
    // shortcut and document_ready=false. This drives actual model/port
    // ownership, not the separate dormant ShortcutGate or native OS input.
    fn local_key(focus: &mut FocusFixture, logical: &str, event: KeyDown) -> Route {
        assert!(event.shortcut.is_none());
        let actual = focus.actual();
        focus.registry.key_down(focus.registry.stamp(), actual.as_ref(), logical, event, false)
    }

    let (_worker, port, owner) = session()?;
    let mut host = CommandRecorder::new(owner);
    let mut palette = palette::Palette::default();
    let mut focus = FocusFixture::default();
    assert_eq!(focus.install(1, vec![])?, Route::Focus(Some(CANVAS)));
    let open = ok(palette.open(owner, ready(), palette::Focus::Canvas))?;
    let start = capture(&palette, &host, open, PALETTE, 2, view::SearchEditor::Ready)?;
    assert_eq!(focus.registry.open_modal(focus.registry.stamp(), PALETTE, Some(start.search_id())), Route::Focus(None));
    assert_eq!(focus.install(2, start.controls())?, Route::Focus(Some(start.search_id())));
    let mut buffer = QueryBuffer::new(EditorPermit::new(start.search_id()), palette.query());
    assert_eq!(buffer.replace(None, "nonexistent"), Effect::Committed);
    apply_edit(&buffer, &buffer.change(), &focus, &start, &mut palette)?;
    let empty = capture(&palette, &host, open, PALETTE, 3, view::SearchEditor::Ready)?;
    assert_eq!(focus.install(3, empty.controls())?, Route::Focus(Some(empty.search_id())));
    assert!(empty.rows().is_empty() && palette.selected().is_none());
    let search = empty.search_id();
    let close = empty.close_id();
    let stamp = focus.registry.stamp();
    let search_handle = some(focus.registry.binding(search), "current Search")?.handle;

    // Actual Search route handles Enter on key-down, not as a palette row's
    // release. The typed model refuses an empty query result and stays open.
    assert_eq!(local_key(&mut focus, "enter", down(Key::Enter)), Route::Owner(search));
    let local = some(focus.registry.local_guard(stamp, search), "current local editor event")?;
    assert!(focus.registry.current_local(local));
    assert_eq!(
        palette.handle(
            owner,
            open,
            ready(),
            palette::Focus::Search,
            &[palette::Event::Enter { repeated: false }],
            &mut host
        ),
        palette::Outcome::Refused(palette::Reject::NoSelection)
    );
    assert!(palette.shields_canvas());
    let mut held_guard = local;
    for _ in 0..3 {
        assert_eq!(local_key(&mut focus, "enter", KeyDown { held: true, ..down(Key::Enter) }), Route::Owner(search));
        let current = some(focus.registry.local_guard(stamp, search), "current local repeat")?;
        assert!(focus.registry.current_local(current));
        held_guard = current;
        assert_eq!(
            palette.handle(
                owner,
                open,
                ready(),
                palette::Focus::Search,
                &[palette::Event::Enter { repeated: true }],
                &mut host
            ),
            palette::Outcome::NoAction
        );
    }
    assert!(host.invocations.is_empty());

    // Actual presentation order: Search -> Close. Tab is traversal, not
    // a command, and Enter retained from Search cannot activate Close.
    assert_eq!(local_key(&mut focus, "tab", down(Key::Tab)), Route::Focus(Some(close)));
    assert_eq!(focus.up("tab", Key::Tab), Route::Consume);
    assert!(!focus.registry.current_local(held_guard));
    assert_eq!(local_key(&mut focus, "enter", KeyDown { held: true, ..down(Key::Enter) }), Route::Consume);
    assert_eq!(focus.up("enter", Key::Enter), Route::Consume);
    assert_eq!(focus.registry.focused(), Some(close));
    let shift = Modifiers { shift: true, other: false };
    assert_eq!(
        local_key(&mut focus, "tab", KeyDown { modifiers: shift, ..down(Key::Tab) }),
        Route::Focus(Some(search))
    );
    let actual = focus.actual();
    assert_eq!(focus.registry.key_up(stamp, actual.as_ref(), "tab", Key::Tab, shift), Route::Consume);
    assert_eq!(some(focus.registry.binding(search), "returned Search")?.handle, search_handle);
    assert_eq!(palette.query(), "nonexistent");
    assert!(palette.selected().is_none());

    // Noncomposing Escape on Search is local, not a generic modal row's
    // Dismiss. The actual palette event closes and keeps shielding until release.
    assert_eq!(local_key(&mut focus, "escape", down(Key::Escape)), Route::Owner(search));
    let escape = some(focus.registry.local_guard(stamp, search), "current Search Escape")?;
    assert!(focus.registry.current_local(escape));
    assert_eq!(
        palette.handle(owner, open, ready(), palette::Focus::Search, &[palette::Event::Escape], &mut host),
        palette::Outcome::Closed
    );
    assert!(palette.shields_canvas());
    buffer.revoke();
    assert_eq!(focus.registry.close_modal(stamp, PALETTE), Route::Focus(Some(CANVAS)));
    ok(palette.release(owner, open))?;
    assert!(!focus.registry.current_local(escape));
    assert!(!palette.shields_canvas());
    assert_eq!(local_key(&mut focus, "escape", KeyDown { held: true, ..down(Key::Escape) }), Route::Consume);
    assert_eq!(focus.up("escape", Key::Escape), Route::Consume);
    assert!(host.invocations.is_empty());

    // Reopen with a distinct modal/editor permit. Fresh Search Enter owns
    // exactly one selected typed command at key-down; later orphaned repeat
    // or release must never belong to the restored canvas.
    let fresh = ok(palette.open(owner, ready(), palette::Focus::Canvas))?;
    let start = capture(&palette, &host, fresh, NEXT, 4, view::SearchEditor::Ready)?;
    assert_eq!(focus.registry.open_modal(focus.registry.stamp(), NEXT, Some(start.search_id())), Route::Focus(None));
    assert_eq!(focus.install(4, start.controls())?, Route::Focus(Some(start.search_id())));
    let mut next_buffer = QueryBuffer::new(EditorPermit::new(start.search_id()), palette.query());
    assert_eq!(next_buffer.replace(None, "Undo"), Effect::Committed);
    apply_edit(&next_buffer, &next_buffer.change(), &focus, &start, &mut palette)?;
    let found = capture(&palette, &host, fresh, NEXT, 5, view::SearchEditor::Ready)?;
    assert_eq!(focus.install(5, found.controls())?, Route::Focus(Some(found.search_id())));
    assert_eq!(palette.selected(), Some(row(&found, "history.undo")?.id()));
    assert_eq!(focus.registry.request_focus(stamp, search, Origin::Assistive), Route::Consume);
    let current = focus.registry.stamp();
    assert_eq!(local_key(&mut focus, "enter", down(Key::Enter)), Route::Owner(found.search_id()));
    let enter = some(focus.registry.local_guard(current, found.search_id()), "fresh owned Search Enter")?;
    assert!(focus.registry.current_local(enter));
    assert_eq!(
        palette.handle(
            owner,
            fresh,
            ready(),
            palette::Focus::Search,
            &[palette::Event::Enter { repeated: false }],
            &mut host
        ),
        palette::Outcome::Invoked(palette::Receipt::Applied)
    );
    assert!(palette.shields_canvas());
    next_buffer.revoke();
    assert_eq!(focus.registry.close_modal(current, NEXT), Route::Focus(Some(CANVAS)));
    ok(palette.release(owner, fresh))?;
    assert!(!focus.registry.current_local(enter));
    assert!(!palette.shields_canvas());
    assert_eq!(local_key(&mut focus, "enter", KeyDown { held: true, ..down(Key::Enter) }), Route::Consume);
    assert_eq!(focus.up("enter", Key::Enter), Route::Consume);
    assert_eq!(focus.registry.pointer_or_assistive(current, found.search_id(), Origin::Assistive), Route::Consume);
    assert_eq!(host.invocations, [(owner, palette::Target::Key(palette::KeyIntent::Undo))]);
    assert!(host.hardware.is_empty() && port.trace()?.is_empty());
    Ok(())
}
