//! Contract tests for the mounted shell's real navigation, focus registry,
//! frame admission, input dispatch and platform reviewed-exit model. No GPUI
//! window, GPU draw, OS prompt, real document or device is accessed. Opaque
//! handle identities, a synthetic pen report and an observing SessionPort are
//! the only fixtures; no substitute native widget or command owner.

use super::state as registry;
use crate::focus_accessibility;
use crate::studio_shell as shell;

use crate::{
    dispatch::{
        self, AfterCancel, CoreMove, CoreSample, Dispatcher, Progress, Reject, SessionPort, SessionToken, Transition,
    },
    input_bridge::{Command, ContactKey, Focus, Hit, Kind, Pressure, Rejection},
    layout::{Inspector, Layout, Panel, ShellLayout},
    native_focus::{workspace_choice_id, workspace_intent, workspace_trigger_id},
    native_input::{self, Device, NativeInput, Point, Tool, platform_pen::Pen},
    platform_services::{
        Document,
        admission::{Gate as ServiceGate, Stale},
        exit::{Exit, confirmed},
    },
    viewport::{
        FrameTicket, Geometry, LogicalRect, Presentation, Route as FrameRoute, TargetFormat, TargetLimits, Viewport,
    },
    workspace_controls::{Availability, Choice, ControlIntent},
};
use focus_accessibility::{FocusId, Key, KeyDown, Modifiers, Origin, OwnerEpoch, Scope};
use registry::{Registry, Route};
use shell::{Gate, Navigation, Page, Status};
use std::{
    fmt::Debug,
    num::NonZeroU64,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

type Check<T = ()> = Result<T, String>;

fn okay<T, E: Debug>(value: Result<T, E>) -> Check<T> {
    value.map_err(|err| format!("{err:?}"))
}

fn present<T>(value: Option<T>, name: &str) -> Check<T> {
    value.ok_or_else(|| format!("missing {name}"))
}

const FIRST: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN);
const FIRST_MODAL: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(1));
const CONNECTED: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(2));
const CONNECTED_MODAL: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(3));
const NEW_MODAL: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(4));

/// The development fixture's Bridge::panel returns None. Settings alone has
/// an actual controller in Studio::availability; don't invent a panel owner.
fn availability(panel: Panel) -> Availability {
    if panel == Panel::Settings { Availability::Available } else { Availability::Unavailable("No native controller") }
}

#[derive(Default)]
struct FocusHarness {
    registry: Registry<u64>,
    frame: u64,
    next_handle: u64,
}

impl FocusHarness {
    fn reconcile(&mut self, nav: &Navigation, owner: OwnerEpoch, status: Status) -> Check<Route> {
        self.frame += 1;
        let plan = nav.plan(1280., 800.).0;
        let controls = nav.controls(owner, self.registry.scope(), plan, status == Status::Connected, &[], availability);
        let mut sorted: Vec<_> = controls.iter().map(|c| c.id).collect();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), controls.len());
        okay(self.registry.replace_frame(self.frame, controls, |_| {
            self.next_handle += 1;
            self.next_handle
        }))
    }

    /// The executable's reset_owner replaces NativeFocus but retains Studio's
    /// monotonically increasing rendered frame. Handles here are opaque IDs.
    fn reset(&mut self) {
        self.registry = Registry::default();
    }

    fn move_to(&mut self, id: FocusId) -> Check {
        let route = self.registry.request_focus(self.registry.stamp(), id, Origin::Keyboard);
        assert_eq!(route, Route::Focus(Some(id)));
        Ok(())
    }

    fn key(&mut self, release: bool) -> Route {
        let actual = self.registry.focused_handle().copied();
        let stamp = self.registry.stamp();
        if release {
            self.registry.key_up(stamp, actual.as_ref(), "enter", Key::Enter, Modifiers::default())
        } else {
            self.registry.key_down(
                stamp,
                actual.as_ref(),
                "enter",
                KeyDown {
                    key: Key::Enter,
                    modifiers: Modifiers::default(),
                    held: false,
                    composing: false,
                    shortcut: None,
                },
                false,
            )
        }
    }

    fn redeem(&mut self, route: Route) -> Check<FocusId> {
        if let Route::Activate(ticket) = route {
            let id = present(self.registry.redeem(ticket), "activation")?;
            assert_eq!(self.registry.redeem(ticket), None);
            Ok(id)
        } else {
            Err(format!("expected activation, got {route:?}"))
        }
    }

    fn open(
        &mut self,
        nav: &mut Navigation,
        owner: OwnerEpoch,
        modal: OwnerEpoch,
        presets: bool,
        status: Status,
    ) -> Check {
        let trigger = workspace_trigger_id(owner, presets);
        let stamp = self.registry.stamp();
        let route = self.registry.pointer_or_assistive(stamp, trigger, Origin::Assistive);
        let admitted = self.redeem(route)?;
        let intent = present(workspace_intent(admitted, owner, None, nav.chooser, availability), "chooser opener")?;
        assert!(nav.apply(intent, availability));
        let initial = nav.chooser.cursor.map(|c| workspace_choice_id(modal, c));
        let _ = self.registry.open_modal(stamp, modal, initial);
        assert_eq!(self.registry.scope(), Scope::Modal(modal));
        self.reconcile(nav, owner, status)?;
        Ok(())
    }
}

fn geometry() -> Check<Geometry> {
    okay(Geometry::new(
        LogicalRect { left: 32., top: 52., width: 200., height: 160. },
        1.5,
        TargetLimits { max_edge: 1024, max_bytes: 4 * 1024 * 1024 },
    ))
}

fn frame_ticket() -> Check<FrameTicket> {
    // Actual Viewport owner/generation/serial, not a manually forged ticket.
    let mut viewport = okay(Viewport::<(), ()>::new(Presentation {
        format: TargetFormat::Rgba8UnormSrgb,
        route: FrameRoute::StagedReadback,
    }))?;
    okay(viewport.attach(Some(Arc::new(()))))?;
    okay(viewport.set_geometry(Some(geometry()?)))?;
    Ok(present(okay(viewport.begin())?, "frame request")?.ticket())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Touch {
    Tilt(bool),
    Down,
    Up,
    Move,
    Cancel,
    Other,
}

#[derive(Default)]
struct Port {
    trace: Mutex<Vec<Touch>>,
    quiescent: AtomicBool,
}

impl Port {
    fn note(&self, event: Touch) -> Vec<()> {
        if let Ok(mut trace) = self.trace.lock() {
            trace.push(event);
        }
        Vec::new()
    }
    fn trace(&self) -> Check<Vec<Touch>> {
        self.trace.lock().map(|v| v.clone()).map_err(|_| "recording port poisoned".to_owned())
    }
}

impl SessionPort for Port {
    type Action = ();
    fn set_pen_tilt_known(&self, known: bool) {
        self.note(Touch::Tilt(known));
    }
    fn touch_down(&self, _: u64, _: Kind, _: Vec<CoreSample>) -> Vec<()> {
        self.note(Touch::Down)
    }
    fn touch_move(&self, _: u64, _: Vec<CoreSample>) -> Vec<()> {
        self.note(Touch::Move)
    }
    fn touch_moves(&self, _: Vec<CoreMove>) -> Vec<()> {
        self.note(Touch::Move)
    }
    fn touch_up(&self, _: u64, _: Vec<CoreSample>) -> Vec<()> {
        self.note(Touch::Up)
    }
    fn touch_cancel_one(&self, _: u64) -> Vec<()> {
        self.note(Touch::Other)
    }
    fn touch_cancel(&self) -> Vec<()> {
        self.note(Touch::Cancel)
    }
    fn touch_pointers(&self, _: Vec<u64>) -> Vec<()> {
        self.note(Touch::Other)
    }
    fn touch_tick(&self, _: f64) -> Vec<()> {
        self.note(Touch::Other)
    }
    fn touch_deadline(&self) -> Option<f64> {
        None
    }
    fn cancellation_quiescent(&self) -> bool {
        self.quiescent.load(Ordering::Acquire)
    }
}

fn worker() -> Check<(Dispatcher<Port>, Arc<Port>, SessionToken)> {
    let port = Arc::new(Port::default());
    let mut dispatch = okay(Dispatcher::new(16, 16))?;
    let token = okay(dispatch.attach(Arc::clone(&port)))?;
    Ok((dispatch, port, token))
}

#[test]
fn connected_owner_reset_retires_old_chooser_keyboard_and_preserves_workspace() -> Check {
    let mut nav = Navigation::new(ShellLayout { layout: Layout::Animation, inspector: Inspector::Brush });
    let original = nav.layout;
    let mut focus = FocusHarness::default();
    focus.reconcile(&nav, FIRST, Status::Disconnected)?;
    focus.open(&mut nav, FIRST, FIRST_MODAL, true, Status::Disconnected)?;
    let stale_id = workspace_choice_id(FIRST_MODAL, Choice::Preset(Layout::Canvas));
    focus.move_to(stale_id)?;
    let stale_stamp = focus.registry.stamp();
    assert!(focus.registry.active());
    let focused = present(focus.registry.binding(stale_id), "old focused choice")?;
    assert_eq!(focused.stamp, stale_stamp);
    assert!(focused.focus_visible);
    assert!(focus.key(false).consumed());
    // Exact Studio::connect/reset_owner ordering: old transient and focus
    // owner are retired. The new Gate begins waiting for the real scene.
    nav.reset_transient();
    focus.reset();
    let mut gate = Gate::default();
    focus.reconcile(&nav, CONNECTED, gate.status())?;
    assert_eq!(nav.page(), Page::Work);
    assert_eq!(nav.layout, original);
    assert!(focus.registry.binding(shell::canvas(CONNECTED)).is_none());
    assert_eq!(focus.registry.pointer_or_assistive(stale_stamp, stale_id, Origin::Assistive), Route::Consume);
    assert_eq!(focus.key(true), Route::Consume);
    assert_eq!(workspace_intent(stale_id, CONNECTED, None, nav.chooser, availability), None);
    gate.measured(Ok(Some(geometry()?)));
    assert_eq!(gate.admission(true, true).focus, Focus::Inactive);
    // A successful scene callback is an input to this Gate test; there is no
    // actual renderer or GPUI acceptance claimed here.
    assert!(gate.painted());
    focus.reconcile(&nav, CONNECTED, gate.status())?;
    let id = shell::canvas(CONNECTED);
    assert!(present(focus.registry.binding(id), "connected canvas")?.handle.is_some());
    assert!(focus.registry.binding(shell::canvas(FIRST)).is_none());
    focus.move_to(id)?;
    assert_eq!(gate.admission(true, true).focus, Focus::Canvas);
    assert_eq!(nav.layout, original);
    Ok(())
}

#[test]
fn workspace_switch_revokes_pen_and_requires_fresh_worker_and_scene_witnesses() -> Check {
    let mut nav = Navigation::default();
    let mut focus = FocusHarness::default();
    let mut gate = Gate::default();
    let (mut dispatch, port, token) = worker()?;
    let mut input = okay(NativeInput::new(native_input::Route::NativeOnly))?;
    gate.measured(Ok(Some(geometry()?)));
    assert_eq!(gate.admission(true, true).install(&mut input), Ok(None));
    assert!(gate.painted());
    focus.reconcile(&nav, CONNECTED, gate.status())?;
    focus.move_to(shell::canvas(CONNECTED))?;
    assert_eq!(gate.admission(true, true).install(&mut input), Ok(None));
    let pen = okay(Pen::appkit(false, Some(0.625), Some((0.25, -0.1))))?;
    let device = Device { slot: ContactKey { device: 7, contact: 2 }, tool: Tool::Pen(pen) };
    let point = Point { x: 50., y: 70., time: Duration::from_millis(10) };
    let (capture, command) = okay(input.down(input.epoch(), device, Hit::Canvas, point))?;
    let Command::Down { sample, kind: Kind::Stylus, tilt_known: true, .. } = command else {
        return Err("expected real input-adapter down command".to_owned());
    };
    assert_eq!(sample.pressure, Pressure::Measured(0.625));
    okay(dispatch.submit(token, dispatch::Request::Contact(command)))?;

    // Assistive activation moves focus to launcher before the workspace
    // transition, as native_focus::deliver emits FocusChanged first. That
    // direct focus loss may produce a FIFO cancellation before invalidation.
    let trigger = workspace_trigger_id(CONNECTED, true);
    let route = focus.registry.pointer_or_assistive(focus.registry.stamp(), trigger, Origin::Assistive);
    let id = focus.redeem(route)?;
    assert_eq!(id, trigger);
    assert_eq!(gate.admission(true, false).install(&mut input), Ok(Some(Command::CancelAll)));
    // The frame-only development Bridge has no pen source. For the future real
    // host, this FIFO cancellation must enter the same serialized input owner.
    okay(dispatch.submit(token, dispatch::Request::Contact(Command::CancelAll)))?;
    let intent = present(workspace_intent(id, CONNECTED, None, nav.chooser, availability), "preset opener")?;
    assert!(nav.apply(intent, availability));
    let initial = nav.chooser.cursor.map(|c| workspace_choice_id(CONNECTED_MODAL, c));
    let _ = focus.registry.open_modal(focus.registry.stamp(), CONNECTED_MODAL, initial);
    assert_eq!(nav.page(), Page::Chooser);
    assert!(gate.invalidate());
    assert_eq!(gate.admission(false, false).install(&mut input), Ok(None));
    assert_eq!(input.count(), 0);
    okay(dispatch.begin_cancel(token, AfterCancel::ResumeSameSession))?;
    assert_eq!(dispatch.advance(token), Ok(Progress::Executed)); // accepted stylus down
    assert_eq!(dispatch.advance(token), Ok(Progress::Executed)); // admitted FIFO cancel
    assert_eq!(dispatch.advance(token), Ok(Progress::Executed)); // mandatory retire barrier
    assert_eq!(dispatch.advance(token), Ok(Progress::AwaitingQuiescence));
    assert!(matches!(dispatch.finish_cancel(token), Err(Reject::Busy)));
    port.quiescent.store(true, Ordering::Release); // independently controlled fixture witness
    let Transition::Resumed(fresh) = okay(dispatch.finish_cancel(token))? else {
        return Err("expected fresh session token".into());
    };
    assert_ne!(fresh, token);
    assert_eq!(port.trace()?, [Touch::Tilt(true), Touch::Down, Touch::Cancel, Touch::Cancel]);
    // No duplicate contact cancellation from geometry/focus setters. The two
    // worker cancel calls above are distinct FIFO and mandatory barrier calls.
    assert!(gate.resumed());
    focus.reconcile(&nav, CONNECTED, gate.status())?;
    assert!(focus.registry.binding(shell::canvas(CONNECTED)).is_none());
    let choice = workspace_choice_id(CONNECTED_MODAL, Choice::Preset(Layout::Canvas));
    focus.move_to(choice)?;
    assert_eq!(focus.key(false), Route::Consume);
    let route = focus.key(true);
    let action = focus.redeem(route)?;
    assert_eq!(action, choice);
    let intent =
        present(workspace_intent(action, CONNECTED, Some(CONNECTED_MODAL), nav.chooser, availability), "preset")?;
    let modal_stamp = focus.registry.stamp();
    assert!(nav.apply(intent, availability));
    assert!(matches!(focus.registry.close_modal(modal_stamp, CONNECTED_MODAL), Route::Focus(_)));
    assert_eq!(nav.layout.layout, Layout::Canvas);
    assert_eq!(nav.page(), Page::Work);
    assert_eq!(focus.registry.pointer_or_assistive(modal_stamp, choice, Origin::Assistive), Route::Consume);
    assert_eq!(focus.key(true), Route::Consume);
    assert!(!gate.can_paint());
    assert_eq!(gate.admission(true, true).install(&mut input), Ok(None));
    gate.measured(Ok(Some(geometry()?)));
    assert_eq!(gate.status(), Status::Waiting);
    assert_eq!(gate.admission(true, true).focus, Focus::Inactive);
    assert!(gate.painted());
    focus.reconcile(&nav, CONNECTED, gate.status())?;
    focus.move_to(shell::canvas(CONNECTED))?;
    assert_eq!(gate.admission(true, true).install(&mut input), Ok(None));
    assert_eq!(input.up(capture, device, Some(point)), Err(native_input::Reject::Admission(Rejection::StaleEpoch)));
    assert!(matches!(
        dispatch.submit(token, dispatch::Request::Contact(command)),
        Err(dispatch::Refused { reason: Reject::Stale, .. })
    ));
    assert_eq!(port.trace()?, [Touch::Tilt(true), Touch::Down, Touch::Cancel, Touch::Cancel]);
    Ok(())
}

#[test]
fn fixture_features_refuse_unmounted_owners_and_settings_traps_only_real_focus() -> Check {
    let mut nav = Navigation::default();
    let mut focus = FocusHarness::default();
    focus.reconcile(&nav, CONNECTED, Status::Connected)?;
    focus.open(&mut nav, CONNECTED, CONNECTED_MODAL, false, Status::Connected)?;
    let stamp = focus.registry.stamp();
    for panel in Panel::ALL {
        let id = workspace_choice_id(CONNECTED_MODAL, Choice::Feature(panel));
        let binding = present(focus.registry.binding(id), "visible feature row")?;
        if panel == Panel::Settings {
            assert!(binding.handle.is_some());
        } else {
            assert!(!binding.control.enabled && binding.handle.is_none());
            assert_eq!(focus.registry.request_focus(stamp, id, Origin::Assistive), Route::Consume);
            assert_eq!(focus.registry.pointer_or_assistive(stamp, id, Origin::Pointer), Route::Consume);
            assert_eq!(workspace_intent(id, CONNECTED, Some(CONNECTED_MODAL), nav.chooser, availability), None);
        }
    }
    assert!(focus.registry.binding(shell::canvas(CONNECTED)).is_none());
    let settings = workspace_choice_id(CONNECTED_MODAL, Choice::Feature(Panel::Settings));
    focus.move_to(settings)?;
    assert_eq!(focus.key(false), Route::Consume);
    let route = focus.key(true);
    let id = focus.redeem(route)?;
    assert_eq!(id, settings);
    let intent =
        present(workspace_intent(id, CONNECTED, Some(CONNECTED_MODAL), nav.chooser, availability), "settings")?;
    assert!(nav.apply(intent, availability));
    assert!(matches!(focus.registry.close_modal(stamp, CONNECTED_MODAL), Route::Focus(_)));
    assert_eq!(nav.page(), Page::Drawer(Panel::Settings));
    focus.reconcile(&nav, CONNECTED, Status::Waiting)?;
    assert!(focus.registry.binding(shell::canvas(CONNECTED)).is_none());
    assert!(focus.registry.binding(shell::back(CONNECTED)).is_some());
    let drawer_stamp = focus.registry.stamp();
    assert!(nav.apply(ControlIntent::Dismiss, availability));
    focus.reconcile(&nav, CONNECTED, Status::Waiting)?;
    assert_eq!(nav.page(), Page::Work);
    focus.open(&mut nav, CONNECTED, NEW_MODAL, false, Status::Waiting)?;
    assert_eq!(focus.registry.pointer_or_assistive(stamp, settings, Origin::Assistive), Route::Consume);
    assert_eq!(
        focus.registry.pointer_or_assistive(drawer_stamp, shell::back(CONNECTED), Origin::Pointer),
        Route::Consume
    );
    assert_ne!(settings, workspace_choice_id(NEW_MODAL, Choice::Feature(Panel::Settings)));
    assert_eq!(nav.page(), Page::Chooser);
    Ok(())
}

#[test]
fn close_during_resize_cannot_overtake_frame_release_or_accept_foreign_review() -> Check {
    let mut gate = Gate::default();
    gate.measured(Ok(Some(geometry()?)));
    assert!(gate.painted());
    let pending = frame_ticket()?;
    let foreign = frame_ticket()?;
    assert_ne!(pending, foreign);
    gate.submitted(pending);
    let (mut dispatch, port, token) = worker()?;
    assert!(gate.invalidate());
    okay(dispatch.begin_cancel(token, AfterCancel::ResumeSameSession))?;
    assert!(!gate.start_close()); // resizing worker owns the first transition
    assert!(gate.closing());
    assert!(!gate.start_close()); // repeated native close is not a second request
    assert!(!gate.can_detach());
    assert!(!gate.returned(foreign));
    assert_eq!(dispatch.advance(token), Ok(Progress::Executed));
    assert_eq!(dispatch.advance(token), Ok(Progress::AwaitingQuiescence));
    assert!(matches!(dispatch.finish_cancel(token), Err(Reject::Busy)));
    port.quiescent.store(true, Ordering::Release);
    let Transition::Resumed(next) = okay(dispatch.finish_cancel(token))? else {
        return Err("expected resume before close".into());
    };
    assert!(gate.returned(pending));
    assert!(!gate.can_detach()); // still waiting for resumed receipt at UI owner
    assert!(gate.resumed());
    assert!(gate.closing() && gate.can_detach());
    // This is the same token transfer/order as Studio::resumed, which in a
    // pending close immediately asks the host to retire the fresh token.
    assert_ne!(token, next);
    port.quiescent.store(false, Ordering::Release);
    okay(dispatch.begin_cancel(next, AfterCancel::Detach))?;
    assert_eq!(dispatch.advance(next), Ok(Progress::Executed));
    assert_eq!(dispatch.advance(next), Ok(Progress::AwaitingQuiescence));
    assert!(matches!(dispatch.finish_cancel(next), Err(Reject::Busy)));
    port.quiescent.store(true, Ordering::Release);
    let Transition::Detached(old) = okay(dispatch.finish_cancel(next))? else {
        return Err("expected detached session for review".into());
    };
    assert!(Arc::ptr_eq(&old, &port));
    let current = Document::Canvas { session: next, edits: 1, saved: None };
    let stale = Document::Canvas { session: token, edits: 1, saved: None };
    let changed = Document::Canvas { session: next, edits: 2, saved: None };
    let mut review_gate = ServiceGate::default();
    assert!(current.dirty());
    for answer in [None, Some(0), Some(2)] {
        let review = present(review_gate.begin(current), "close reservation")?;
        let rejected = review.process(&current, |()| confirmed(current.dirty(), answer));
        assert!(rejected.is_err());
        assert!(!review_gate.busy());
    }
    let review = present(review_gate.begin(current), "close reservation")?;
    let answer = okay(review.process(&current, |()| confirmed(current.dirty(), Some(1)).map(|()| Exit::CloseWindow)))?;
    assert!(review_gate.begin(current).is_none());
    assert_eq!(answer.check(&stale), Err(Stale));
    assert_eq!(answer.check(&changed), Err(Stale));
    let mut closed = false;
    assert_eq!(answer.finish(&review_gate, &changed, |_| closed = true), Err(Stale));
    assert!(!closed);
    let review = present(review_gate.begin(current), "fresh reviewed close")?;
    let answer = okay(review.process(&current, |()| confirmed(current.dirty(), Some(1)).map(|()| Exit::CloseWindow)))?;
    assert_eq!(answer.finish(&review_gate, &current, |action| action), Ok(Exit::CloseWindow));
    assert!(!gate.can_paint());
    assert_eq!(gate.admission(true, true).focus, Focus::Inactive);
    assert_eq!(port.trace()?, [Touch::Cancel, Touch::Cancel]);
    // No real Services::Clearance, worker DocumentSession commit, or window
    // closure was fabricated; those remain the native acceptance tests.
    Ok(())
}

// The real Gallery pane exists only in the Unix native-viewport host. This
// contract exercises its shared shell header/navigation and focus ownership,
// not a fabricated Gallery row, artwork selection, picker, window or launch.
#[cfg(unix)]
#[test]
fn gallery_header_chooser_cancel_and_back_restore_before_a_fresh_editor_owner() -> Check {
    use shell::launch::Action;

    let original = ShellLayout { layout: Layout::Animation, inspector: Inspector::Brush };
    let mut nav = Navigation::new(original);
    let mut focus = FocusHarness::default();

    // Match Studio::availability and its actual launch controls for the
    // disconnected native Unix host, with an independently supplied Gallery
    // availability observation. No Gallery row or private artwork is created.
    fn publish_header(
        focus: &mut FocusHarness,
        nav: &Navigation,
        owner: OwnerEpoch,
        status: Status,
        gallery_present: bool,
    ) -> Check<Route> {
        let available = |panel| {
            if panel == Panel::Settings || (panel == Panel::Files && gallery_present && status == Status::Disconnected)
            {
                Availability::Available
            } else {
                Availability::Unavailable("No native controller")
            }
        };
        let plan = nav.plan(1280., 800.).0;
        let retained = focus.registry.binding(shell::canvas(owner)).is_some_and(|b| b.handle.is_some());
        let canvas_target = nav.canvas_target(status, focus.registry.scope(), plan, retained);
        let mut controls = nav.controls(owner, focus.registry.scope(), plan, canvas_target, &[], available);
        if status == Status::Disconnected && nav.feature.is_none() {
            controls.extend(Action::ALL.map(|action| action.control(owner)));
        }
        focus.frame += 1;
        okay(focus.registry.replace_frame(focus.frame, controls, |_| {
            focus.next_handle += 1;
            focus.next_handle
        }))
    }

    publish_header(&mut focus, &nav, FIRST, Status::Disconnected, false)?;
    let browse = Action::Browse.control(FIRST).id;
    focus.move_to(browse)?;
    assert_eq!(focus.key(false), Route::Consume);
    let route = focus.key(true);
    assert_eq!(Action::resolve(FIRST, focus.redeem(route)?, nav.page(), Status::Disconnected), Some(Action::Browse));
    let browse_stamp = focus.registry.stamp();

    // Model the actual successful Ready::Gallery branch. The source makes
    // this drawer read-only; its selection does not itself start a document.
    nav.feature = Some(Panel::Files);
    publish_header(&mut focus, &nav, FIRST, Status::Disconnected, true)?;
    assert_eq!(nav.page(), Page::Drawer(Panel::Files));
    assert!(focus.registry.binding(browse).is_none());
    assert!(focus.registry.binding(shell::canvas(FIRST)).is_none());
    assert_eq!(Action::resolve(FIRST, browse, nav.page(), Status::Disconnected), None);
    assert_eq!(focus.registry.pointer_or_assistive(browse_stamp, browse, Origin::Assistive), Route::Consume);
    let back = shell::back(FIRST);
    focus.move_to(back)?;
    let back_stamp = focus.registry.stamp();
    assert_eq!(focus.key(false), Route::Consume);

    // A real Features header intent covers the Gallery before the held Back
    // key is released. The modal's current selection is not yet a commit.
    let launcher = workspace_trigger_id(FIRST, false);
    let before = present(focus.registry.binding(launcher), "Gallery header launcher")?;
    let route = focus.registry.pointer_or_assistive(focus.registry.stamp(), launcher, Origin::Assistive);
    let admitted = focus.redeem(route)?;
    let intent = present(workspace_intent(admitted, FIRST, None, nav.chooser, availability), "feature chooser opener")?;
    assert!(nav.apply(intent, availability));
    let initial = nav.chooser.cursor.map(|choice| workspace_choice_id(FIRST_MODAL, choice));
    let _ = focus.registry.open_modal(focus.registry.stamp(), FIRST_MODAL, initial);
    publish_header(&mut focus, &nav, FIRST, Status::Disconnected, true)?;
    assert_eq!(nav.page(), Page::Chooser);
    assert_eq!(focus.registry.scope(), Scope::Modal(FIRST_MODAL));
    let gallery_choice = workspace_choice_id(FIRST_MODAL, Choice::Feature(Panel::Files));
    assert_eq!(focus.registry.focused(), Some(gallery_choice));
    assert!(focus.registry.binding(back).is_none());
    assert_eq!(focus.key(true), Route::Consume);
    assert_eq!(nav.layout, original);

    let alternate = workspace_choice_id(FIRST_MODAL, Choice::Feature(Panel::Settings));
    focus.move_to(alternate)?;
    let chooser_stamp = focus.registry.stamp();
    assert_eq!(focus.key(false), Route::Consume);
    let actual = focus.registry.focused_handle().copied();
    let dismiss = focus.registry.key_down(
        chooser_stamp,
        actual.as_ref(),
        "escape",
        KeyDown { key: Key::Escape, modifiers: Modifiers::default(), held: false, composing: false, shortcut: None },
        false,
    );
    assert_eq!(dismiss, Route::Dismiss(FIRST_MODAL));
    assert!(nav.apply(ControlIntent::Dismiss, availability));
    assert_eq!(focus.registry.close_modal(chooser_stamp, FIRST_MODAL), Route::Focus(Some(launcher)));
    publish_header(&mut focus, &nav, FIRST, Status::Disconnected, true)?;
    assert_eq!(nav.page(), Page::Drawer(Panel::Files));
    assert_eq!(nav.layout, original);
    let restored = present(focus.registry.binding(launcher), "restored exact Gallery header")?;
    assert_eq!(restored.handle, before.handle);
    assert_eq!(restored.stable_id(), before.stable_id());
    assert_ne!(restored.native_element_id(), before.native_element_id());
    assert_eq!(focus.key(true), Route::Consume);
    assert_eq!(focus.registry.pointer_or_assistive(chooser_stamp, alternate, Origin::Assistive), Route::Consume);
    assert_eq!(focus.registry.pointer_or_assistive(back_stamp, back, Origin::Assistive), Route::Consume);

    // A fresh real Back closes the drawer; only the Work page can now admit a
    // separate import route. Do not treat a Gallery row as an editor opener.
    focus.move_to(back)?;
    assert_eq!(focus.key(false), Route::Consume);
    let route = focus.key(true);
    assert_eq!(focus.redeem(route)?, back);
    assert!(nav.apply(ControlIntent::Dismiss, availability));
    publish_header(&mut focus, &nav, FIRST, Status::Disconnected, true)?;
    assert_eq!(nav.page(), Page::Work);
    assert!(focus.registry.binding(back).is_none());
    assert_eq!(focus.registry.focused(), Some(workspace_trigger_id(FIRST, true)));
    let import = Action::Open.control(FIRST).id;
    focus.move_to(import)?;
    assert_eq!(focus.key(false), Route::Consume);
    let route = focus.key(true);
    assert_eq!(Action::resolve(FIRST, focus.redeem(route)?, nav.page(), Status::Disconnected), Some(Action::Open));
    let import_stamp = focus.registry.stamp();

    // Independently supplied successful editor attachment, matching actual
    // reset_owner order. No import or renderer result is manufactured here.
    nav.reset_transient();
    focus.reset();
    let mut gate = Gate::default();
    publish_header(&mut focus, &nav, CONNECTED, gate.status(), true)?;
    let editor_launcher = workspace_trigger_id(CONNECTED, true);
    assert_eq!(focus.registry.focused(), Some(editor_launcher));
    assert!(focus.registry.binding(import).is_none());
    assert!(focus.registry.binding(back).is_none());
    assert!(focus.registry.binding(shell::canvas(CONNECTED)).is_none());
    assert_eq!(focus.registry.pointer_or_assistive(import_stamp, import, Origin::Assistive), Route::Consume);
    assert_eq!(focus.key(true), Route::Consume);
    gate.measured(Ok(Some(geometry()?)));
    assert_eq!(gate.admission(true, false).focus, Focus::Inactive);
    // Treat painted as an explicit test witness, never a real GPUI scene.
    assert!(gate.painted());
    publish_header(&mut focus, &nav, CONNECTED, gate.status(), true)?;
    assert_eq!(focus.registry.focused(), Some(editor_launcher));
    assert_eq!(gate.admission(true, false).focus, Focus::Interface);
    focus.move_to(shell::canvas(CONNECTED))?;
    assert_eq!(gate.admission(true, true).focus, Focus::Canvas);
    assert_eq!(nav.layout, original);
    Ok(())
}
