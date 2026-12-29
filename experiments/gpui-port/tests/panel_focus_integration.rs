//! Exact model contracts from the panel owners. The plugin view actually
//! exposes FocusIds; the legacy layer/property/paint/science renderers do not.
//! Do not invent a focus bridge to call those unmounted widgets "integrated".

pub use menrva_gpui_experiment::focus_accessibility;
#[path = "../src/native_focus/state.rs"]
pub mod registry;
#[path = "../src/studio_shell.rs"]
pub mod shell;

use focus_accessibility::{
    Control, FocusId, Key, KeyDown, Modifiers, Origin, OwnerEpoch, Role, Scope, Shortcut, ShortcutScope,
};
use menrva_gpui_experiment::{
    command_palette_model as palette,
    input_bridge::{ContactKey, Focus, Hit, Rejection},
    layer_inspector_view as layers_view, layer_property_editor as property, layer_reorder_view as reorder,
    layers_panel as layers,
    layout::Panel,
    model_layers_panel as model,
    native_focus::workspace_trigger_id,
    native_input::{self, Device, NativeInput, Point, Tool, platform_pen::Pen},
    plugin_inspector_view as plugin,
    search_editor::{EditorPermit, Effect, QueryBuffer},
    studio_status::{StatusStamp, Tool as ObservedTool},
    studio_toolbar::{self as toolbar, ToolbarAction, ToolbarDisabled, ToolbarHost, ToolbarObservation, ToolbarTarget},
    viewport::{Geometry, LogicalRect, TargetLimits},
    workspace_controls::Availability,
};
use palette::Host as _;
use registry::{Registry, Route};
use std::{
    collections::BTreeSet,
    fmt::Debug,
    num::NonZeroU64,
    sync::{Arc, Mutex},
    time::Duration,
};

type Check<T = ()> = Result<T, String>;
fn good<T, E: Debug>(value: Result<T, E>) -> Check<T> {
    value.map_err(|e| format!("{e:?}"))
}
fn some<T>(value: Option<T>, what: &str) -> Check<T> {
    value.ok_or_else(|| format!("missing {what}"))
}
const STUDIO: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN);
const PLUGINS: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(1));
const NEXT_PLUGINS: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(2));

#[derive(Default)]
struct FocusFixture {
    registry: Registry<u64>,
    frame: u64,
    handle: u64,
}
impl FocusFixture {
    fn publish(&mut self, controls: Vec<Control>) -> Check {
        self.frame += 1;
        assert_eq!(controls.iter().map(|c| c.id).collect::<BTreeSet<_>>().len(), controls.len());
        good(self.registry.replace_frame(self.frame, controls, |_| {
            self.handle += 1;
            self.handle
        }))?;
        Ok(())
    }
    fn focus(&mut self, id: FocusId) -> Check {
        assert_eq!(self.registry.request_focus(self.registry.stamp(), id, Origin::Keyboard), Route::Focus(Some(id)));
        Ok(())
    }
    fn key(&mut self, release: bool, key: Key, logical: &str, composing: bool, shortcut: Option<Shortcut>) -> Route {
        let handle = self.registry.focused_handle().copied();
        let stamp = self.registry.stamp();
        if release {
            self.registry.key_up(stamp, handle.as_ref(), logical, key, Modifiers::default())
        } else {
            self.registry.key_down(
                stamp,
                handle.as_ref(),
                logical,
                KeyDown { key, modifiers: Modifiers::default(), held: false, composing, shortcut },
                true,
            )
        }
    }
}

struct Host {
    qualification: plugin::Qualification,
    commands: Vec<palette::Target>,
}
impl Host {
    fn new() -> Self {
        Self { qualification: plugin::Qualification::Ready, commands: Vec::new() }
    }
}
impl plugin::Host<u64> for Host {
    fn qualification(&self, owner: u64, _: &plugin::ActionIdentity) -> plugin::Qualification {
        if owner == 7 { self.qualification } else { plugin::Qualification::Refused }
    }
}
impl palette::Host<u64> for Host {
    fn context(&self, _: u64) -> palette::Context {
        palette::Context { can_undo: true, ..Default::default() }
    }
    fn supports(&self, owner: u64, target: palette::Target) -> bool {
        owner == 7
            && matches!(
                target,
                palette::Target::Key(
                    palette::KeyIntent::Undo | palette::KeyIntent::Paint | palette::KeyIntent::FitView
                )
            )
    }
    fn invoke(&mut self, owner: u64, target: palette::Target) -> palette::Receipt {
        if self.supports(owner, target) {
            self.commands.push(target);
            palette::Receipt::Applied
        } else {
            palette::Receipt::Refused
        }
    }
}
impl ToolbarHost<u64> for Host {}

fn inventory(generation: u64, registration: u64) -> Check<plugin::Inventory> {
    let action = |key: &str, label: &str, place: plugin::Place| plugin::ActionDescription {
        key: format!("art.example.{key}"),
        label: label.into(),
        place,
    };
    let card = action("card", "Card action", plugin::Place::Card);
    let layer = action("layer", "Layer action", plugin::Place::Layer);
    let cached = action("cached", "Cached action", plugin::Place::Card);
    let plugin = plugin::Installed {
        id: "art.example".into(),
        name: "Example art".into(),
        description: "Fixture metadata".into(),
        version: "1.0.0".into(),
        publisher: "Example".into(),
        source: plugin::Source::File,
        parts: vec![plugin::Part::Hooks],
        api: 1,
        experimental: false,
        on: true,
        held_back: false,
        problem: None,
        permissions: vec![],
        network: plugin::Network::NotReported,
        settings: 0,
        brush_controls: 0,
        features: 0,
        artwork_kinds: 0,
        layer_kinds: 0,
        actions: vec![card.clone(), layer.clone(), cached],
    };
    good(plugin::Inventory::from_readout(plugin::Readout {
        before: generation,
        after: generation,
        restricted: false,
        safe_mode_pending: false,
        plugins: vec![plugin],
        commands: vec![],
        live: vec![
            plugin::LiveAction {
                description: card,
                evidence: plugin::Evidence::Registered(plugin::Registration { menu: registration, command: 99 }),
            },
            plugin::LiveAction {
                description: layer,
                evidence: plugin::Evidence::Registered(plugin::Registration { menu: 88, command: 11 }),
            },
        ],
    }))
}
fn projection(
    inv: &plugin::Inventory,
    owner: OwnerEpoch,
    editor: plugin::SearchEditor,
    ready: bool,
) -> plugin::Projection<u64> {
    plugin::Projection {
        context: plugin::Context {
            owner: 7,
            generation: inv.generation(),
            document_open: true,
            editor_open: false,
            ready,
        },
        focus_owner: owner,
        scope: Scope::Workspace,
        geometry: plugin::Geometry::for_body(800, 700),
        editor,
    }
}
fn plugin_view(
    gate: &mut plugin::Gate<u64>,
    inv: &plugin::Inventory,
    owner: OwnerEpoch,
    host: &Host,
) -> Check<plugin::View<u64>> {
    let mut state = plugin::State::default();
    state.navigate(plugin::Navigation::Detail(plugin::Detail::Actions));
    good(gate.project(inv, &mut state, projection(inv, owner, plugin::SearchEditor::Ready, true), host))
}
fn action_control(view: &plugin::View<u64>) -> Check<FocusId> {
    some(
        view.controls().iter().find(|c| c.label_key == "plugin-inspector.registered-action").map(|c| c.id),
        "registered card control",
    )
}
fn action_ticket(view: &plugin::View<u64>, id: FocusId, origin: Origin) -> Check<plugin::Ticket<u64>> {
    let request = good(view.activate(id, origin))?;
    good(view.validate(&request))?;
    if let plugin::Event::Action(ticket) = request.event() {
        Ok(ticket.clone())
    } else {
        Err("not a registered action".to_owned())
    }
}
fn toolbar_admission(sequence: u64, ready: bool) -> toolbar::Admission {
    let stamp = StatusStamp { generation: 1, sequence };
    toolbar::Admission {
        expected: Some(stamp),
        observed: Some(ToolbarObservation { stamp, tool: Some(ObservedTool::Paint) }),
        ready,
    }
}
fn studio_controls(nav: &shell::Navigation, tools: &[toolbar::ToolbarRow]) -> Vec<Control> {
    nav.controls(STUDIO, Scope::Workspace, nav.plan(1280., 800.).0, true, tools, |panel| {
        if panel == Panel::Settings {
            Availability::Available
        } else {
            Availability::Unavailable("No native controller")
        }
    })
}

#[test]
fn real_toolbar_and_plugin_controls_have_disjoint_owner_epochs_and_one_activation() -> Check {
    let mut host = Host::new();
    let mut gate = plugin::Gate::default();
    let inv = inventory(3, 11)?;
    let view = plugin_view(&mut gate, &inv, PLUGINS, &host)?;
    let nav = shell::Navigation::default();
    let toolbar = toolbar_admission(1, true);
    let rows = toolbar.rows(7, &host);
    let mut controls = studio_controls(&nav, &rows);
    // Identical numeric control keys are intentional across DISTINCT owners.
    let trigger = workspace_trigger_id(STUDIO, true);
    assert_eq!(trigger.control, view.search_id().control);
    assert_ne!(trigger, view.search_id());
    controls.extend(view.controls());
    let mut focus = FocusFixture::default();
    focus.publish(controls)?;
    let id = shell::tool_id(STUDIO, ToolbarAction::Undo);
    let unavailable = shell::tool_id(STUDIO, ToolbarAction::Smudge);
    let binding = some(focus.registry.binding(unavailable), "unqualified smudge")?;
    assert!(!binding.control.enabled && binding.handle.is_none());
    focus.focus(id)?;
    assert_eq!(focus.key(false, Key::Enter, "enter", false, None), Route::Consume);
    let Route::Activate(ticket) = focus.key(true, Key::Enter, "enter", false, None) else {
        return Err("no toolbar activation".into());
    };
    assert_eq!(focus.registry.redeem(ticket), Some(id));
    assert_eq!(focus.registry.redeem(ticket), None);
    let captured = good(toolbar.row(ToolbarAction::Undo, 7, &host).availability)?;
    let ToolbarTarget::Catalog { target, .. } = good(toolbar.admit(captured, 7, &host))? else {
        return Err("not catalog".into());
    };
    assert_eq!(host.invoke(7, target), palette::Receipt::Applied);
    assert_eq!(focus.key(true, Key::Enter, "enter", false, None), Route::Consume);
    assert_eq!(host.commands, [palette::Target::Key(palette::KeyIntent::Undo)]);
    assert_eq!(toolbar_admission(2, true).admit(captured, 7, &host), Err(ToolbarDisabled::Stale));
    assert_eq!(toolbar_admission(1, false).admit(captured, 7, &host), Err(ToolbarDisabled::NotReady));
    // Removing the mounted panel is a real registry reconciliation, not an
    // unscoped fallback to GPUI tab_index controls or stale action labels.
    let stale = focus.registry.stamp();
    let old_id = view.search_id();
    let old_handle = some(some(focus.registry.binding(old_id), "search binding")?.handle, "search handle")?;
    gate.revoke();
    focus.publish(studio_controls(&nav, &rows))?;
    assert!(focus.registry.binding(old_id).is_none());
    assert_eq!(focus.registry.request_focus(stale, old_id, Origin::Assistive), Route::Consume);
    let unknown = focus.registry.key_down(
        focus.registry.stamp(),
        Some(&old_handle),
        "tab",
        KeyDown { key: Key::Tab, modifiers: Modifiers::default(), held: false, composing: false, shortcut: None },
        true,
    );
    assert_eq!(unknown, Route::Consume); // exactly why opaque native panel handles cannot simply be embedded
    assert_eq!(host.commands.len(), 1);
    Ok(())
}

#[test]
fn plugin_registration_replacement_cancels_held_key_and_old_one_shot_ticket() -> Check {
    let host = Host::new();
    let mut gate = plugin::Gate::default();
    let before = inventory(3, 11)?;
    let first = plugin_view(&mut gate, &before, PLUGINS, &host)?;
    let id = action_control(&first)?;
    assert_eq!(first.controls().iter().filter(|c| c.label_key == "plugin-inspector.registered-action").count(), 1);
    assert!(first.actions.iter().any(|r| r.ticket == Err(plugin::Disabled::ContextualPlace)));
    assert!(first.actions.iter().any(|r| r.ticket == Err(plugin::Disabled::NoLiveReceipt)));
    let stale = action_ticket(&first, id, Origin::Keyboard)?;
    let mut focus = FocusFixture::default();
    focus.publish(first.controls())?;
    focus.focus(id)?;
    assert_eq!(focus.key(false, Key::Enter, "enter", false, None), Route::Consume);
    // Same text, plugin version, and displayed key: the registered receipt
    // changes, hence the actual FocusId and admission must change as well.
    let after = inventory(4, 55)?;
    let second = plugin_view(&mut gate, &after, PLUGINS, &host)?;
    let fresh_id = action_control(&second)?;
    assert_ne!(id, fresh_id);
    focus.publish(second.controls())?;
    assert!(focus.registry.binding(id).is_none());
    assert_eq!(focus.key(true, Key::Enter, "enter", false, None), Route::Consume);
    assert!(matches!(
        gate.admit(stale, &after, projection(&after, PLUGINS, plugin::SearchEditor::Ready, true).context, &host),
        Err(plugin::Error::Stale)
    ));
    focus.focus(fresh_id)?;
    assert_eq!(focus.key(false, Key::Enter, "enter", false, None), Route::Consume);
    let Route::Activate(ticket) = focus.key(true, Key::Enter, "enter", false, None) else {
        return Err("no activation".into());
    };
    let admitted = some(focus.registry.redeem(ticket), "plugin activation")?;
    assert_eq!(admitted, fresh_id);
    assert_eq!(focus.registry.redeem(ticket), None);
    let pointer_echo = action_ticket(&second, admitted, Origin::Pointer)?;
    let action = action_ticket(&second, admitted, Origin::Keyboard)?;
    let context = projection(&after, PLUGINS, plugin::SearchEditor::Ready, true).context;
    let accepted = good(gate.admit(action, &after, context, &host))?;
    assert_eq!(accepted.identity().registration.menu, 55);
    assert!(matches!(gate.admit(pointer_echo, &after, context, &host), Err(plugin::Error::Stale)));
    // This is only an admitted registered identity; no plugin or callback ran.
    assert!(host.commands.is_empty());
    Ok(())
}

#[test]
fn query_editor_owns_ime_and_blocks_pen_while_panel_qualification_is_absent() -> Check {
    let mut host = Host::new();
    host.qualification = plugin::Qualification::Unqualified;
    let mut gate = plugin::Gate::default();
    let inv = inventory(3, 11)?;
    let view = plugin_view(&mut gate, &inv, PLUGINS, &host)?;
    assert!(view.controls().iter().all(|c| c.label_key != "plugin-inspector.registered-action"));
    assert!(view.actions.iter().any(|r| r.ticket == Err(plugin::Disabled::HostUnqualified)));
    let id = view.search_id();
    assert_eq!(some(view.controls().iter().find(|c| c.id == id), "search role")?.role, Role::TextField);
    let permit = EditorPermit::new(id);
    let mut query = QueryBuffer::new(permit.clone(), "");
    let mut focus = FocusFixture::default();
    focus.publish(view.controls())?;
    focus.focus(id)?;
    let doc = Some(Shortcut { scope: ShortcutScope::Document, repeatable: false });
    assert_eq!(query.preedit(None, "仮", None), Effect::Preview);
    assert_eq!(query.committed_text(), "");
    assert_eq!(focus.key(false, Key::Other, "z", true, doc), Route::Owner(id));
    assert_eq!(focus.key(true, Key::Other, "z", true, doc), Route::Owner(id));
    assert_eq!(query.replace(None, "字"), Effect::Committed);
    let committed = good(view.edit_query(query.committed_text()))?;
    assert!(matches!(committed.event(), plugin::Event::Navigate(plugin::Navigation::Query(s)) if s == "字"));
    good(view.validate(&committed))?;
    let mut input = good(NativeInput::new(native_input::Route::NativeOnly))?;
    good(input.set_geometry(Some(good(Geometry::new(
        LogicalRect { left: 0., top: 0., width: 100., height: 100. },
        1.,
        TargetLimits { max_edge: 512, max_bytes: 1024 * 1024 },
    ))?)))?;
    good(input.set_focus(Focus::Interface))?;
    let pen = Device {
        slot: ContactKey { device: 2, contact: 1 },
        tool: Tool::Pen(good(Pen::appkit(false, Some(0.5), None))?),
    };
    assert_eq!(
        input.down(input.epoch(), pen, Hit::Canvas, Point { x: 20., y: 20., time: Duration::from_millis(1) }),
        Err(native_input::Reject::Admission(Rejection::NotCanvas))
    );
    // Reopening with the same document allocates a new owner and immediately
    // revokes the prior editor. A late native IME/clipboard completion is inert.
    permit.revoke();
    gate.revoke();
    let mut state = plugin::State::default();
    let reopened = good(gate.project(
        &inv,
        &mut state,
        projection(&inv, NEXT_PLUGINS, plugin::SearchEditor::Unavailable("No native editor"), false),
        &host,
    ))?;
    focus.publish(reopened.controls())?;
    assert!(focus.registry.binding(id).is_none());
    assert!(focus.registry.binding(reopened.search_id()).is_none());
    assert_eq!(query.replace(None, "late"), Effect::Rejected);
    assert_eq!(reopened.validate(&committed), Err(plugin::Error::Stale));
    assert!(matches!(reopened.edit_query("late"), Err(plugin::Error::Hidden)));
    assert!(host.commands.is_empty());
    assert_eq!(input.count(), 0);
    Ok(())
}

fn layer(id: u64) -> layers::LayerRow {
    layers::LayerRow {
        id,
        name: "Same label".into(),
        kind: layers::Kind::Paint,
        parent: None,
        depth: 0,
        collapsed: false,
        current: id == 1,
        picked: false,
        visible: true,
        soloed_out: false,
        locked: false,
        opacity: 0.5,
        blend: 7,
        alpha_lock: false,
        clipped: false,
        can_clip: true,
        reference: false,
        assisted: false,
        private: false,
        text: false,
        plugin_kind: None,
        filter: None,
        label: None,
    }
}
struct LayerPort {
    state: Mutex<layers::ReadState>,
    calls: Mutex<Vec<layers::CoreCall>>,
}
impl LayerPort {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(layers::ReadState {
                revision: 1,
                model: false,
                rows: vec![layer(2), layer(1)],
                modes: vec![
                    layers::BlendChoice { id: 7, label: "Normal".into() },
                    layers::BlendChoice { id: 19, label: "Screen".into() },
                ],
                solo: None,
                background_visible: true,
                can_add: true,
                can_undo: true,
                can_redo: false,
            }),
            calls: Mutex::new(Vec::new()),
        })
    }
}
impl layers::LayerSource for LayerPort {
    fn read_layers(&self) -> Result<layers::ReadState, layers::Disabled> {
        self.state.lock().map(|s| s.clone()).map_err(|_| layers::Disabled::CoreRefused)
    }
    fn apply(&self, call: layers::CoreCall) -> Result<(), layers::Disabled> {
        self.calls.lock().map_err(|_| layers::Disabled::CoreRefused)?.push(call);
        Ok(())
    }
}
fn collect(blocks: &[layers_view::Block]) -> Vec<&layers_view::Control> {
    let mut all = Vec::new();
    for block in blocks {
        all.extend(block.controls.iter());
        all.extend(collect(&block.children));
    }
    all
}

#[test]
fn detached_layer_property_and_reorder_never_gain_authority_from_panel_focus() -> Check {
    let port = LayerPort::new();
    let mut inspector = good(layers::Inspector::new(&port))?;
    good(inspector.refresh(layers::Context::Ready))?;
    let original = some(inspector.shared_snapshot(), "current layer snapshot")?;
    let key = some(original.rows().find(|r| r.data.current).map(|r| r.key), "layer owner")?;
    let other = some(original.rows().find(|r| r.key != key).map(|r| r.key), "other row")?;
    let mut plan = layers_view::artwork_view("layers", layers_view::Geometry::new(400.), &original);
    let controls = collect(&plan.blocks);
    assert_eq!(controls.iter().map(|c| c.id.as_str()).collect::<BTreeSet<_>>().len(), controls.len());
    let mut narrow = layers_view::artwork_view("layers", layers_view::Geometry::new(100.), &original);
    fn no_ticket(blocks: &mut [layers_view::Block]) -> bool {
        blocks.iter_mut().all(|b| {
            b.controls.iter_mut().all(|c| c.disabled.is_some() && c.take().is_none()) && no_ticket(&mut b.children)
        })
    }
    assert!(no_ticket(&mut narrow.blocks));
    let detached = good(property::artwork_detached("layers", &original))?;
    let target = detached.target();
    assert!(property::suppress_inline_properties(&mut plan, target) > 0);
    assert_eq!(property::suppress_inline_properties(&mut plan, target), 0);
    let edit = detached.attach();
    assert_eq!(edit.target, target);
    assert!(edit.follow_artwork(&original));
    let ticket = good(edit.handle.set_percent(good(property::Percent::new(80))?))?;
    assert!(matches!(edit.handle.choose_blend(19), Err(property::Refusal::AlreadySubmitted)));
    // Reorder geometry is just measured-row test data and an opaque host
    // capture identity. The returned proposal is explicitly not a core call.
    let snap = reorder::Snapshot::Artwork(&original);
    let tree = good(reorder::Tree::new(snap))?;
    let laid = tree
        .rows()
        .iter()
        .enumerate()
        .map(|(i, r)| reorder::LaidRow {
            key: r.key,
            rect: reorder::Rect { left: 0., top: i as f32 * 44., right: 120., bottom: (i + 1) as f32 * 44. },
        })
        .collect();
    let layout =
        good(reorder::Layout::new(&tree, 1, reorder::Rect { left: 0., top: 0., right: 120., bottom: 100. }, laid))?;
    let source = reorder::RowKey::Artwork(key);
    let dest = reorder::RowKey::Artwork(other);
    let mut drag = good(reorder::CapturedDrag::begin_keyboard(tree, source, 7_u64))?;
    good(drag.keyboard_target(7, snap, &layout, reorder::Position::Above(dest)))?;
    let proposal = good(drag.keyboard_release(7, snap, &layout))?;
    assert!(proposal.still_original(snap));
    assert_eq!(proposal.route(), reorder::Route::Artwork(layers::HostRoute::DragReorder));
    assert!(matches!(drag.keyboard_release(7, snap, &layout), Err(reorder::Refusal::Released)));
    // Actual inspector ownership invalidation, even when displayed rows and
    // the core revision remain unchanged, rejects both pending UI payloads.
    inspector.invalidate();
    good(inspector.refresh(layers::Context::Ready))?;
    let updated = some(inspector.shared_snapshot(), "replacement snapshot")?;
    assert_ne!(original.key(), updated.key());
    assert!(!proposal.still_original(reorder::Snapshot::Artwork(&updated)));
    assert!(!edit.follow_artwork(&updated));
    let layers_view::Ticket::Artwork(ticket) = ticket else { return Err("wrong ticket scope".into()) };
    assert_eq!(inspector.execute(ticket, layers::Context::Ready), layers::Outcome::Refused(layers::Disabled::Stale));
    // A delayed detached presentation can be discarded without making an
    // EditHandle or mutating a layer. It must never be rebound by row name.
    good(property::artwork_detached("layers", &original))?.discard();
    assert!(port.calls.lock().map_err(|_| "trace poisoned".to_owned())?.is_empty());
    Ok(())
}

struct ModelPort {
    state: Mutex<model::ReadModel>,
    calls: Mutex<Vec<model::ModelCall>>,
}
impl ModelPort {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(model::ReadModel {
                revision: 1,
                scope: model::Scope { part: 0, channel: model::Channel::Color },
                parts: vec![model::Part { name: "Same material".into(), hidden: false, locked: false }],
                meshes: vec![model::Mesh { name: "Same mesh".into(), part: 0, hidden: false, locked: false }],
                active_meshes: vec![0],
                layers: vec![layer(2), layer(1)],
                blends: vec![
                    layers::BlendChoice { id: 7, label: "Normal".into() },
                    layers::BlendChoice { id: 19, label: "Screen".into() },
                ],
                solo: None,
                tile_chosen: false,
                flat: false,
                placing: false,
                can_add: true,
                can_undo: true,
                can_redo: false,
            }),
            calls: Mutex::new(Vec::new()),
        })
    }
}
impl model::ModelSource for ModelPort {
    fn read_model(&self) -> Result<model::ReadModel, model::Refusal> {
        self.state.lock().map(|s| s.clone()).map_err(|_| model::Refusal::Stale)
    }
    fn apply_model(&self, call: model::ModelCall) -> Result<(), model::Refusal> {
        self.calls.lock().map_err(|_| model::Refusal::Stale)?.push(call);
        Ok(())
    }
}

#[test]
fn material_channel_replacement_rejects_old_property_despite_same_row_number_and_label() -> Check {
    let source = ModelPort::new();
    let mut inspector = good(model::Inspector::new(&source))?;
    let snap = good(inspector.refresh(layers::Context::Ready))?;
    let prior = good(property::material_detached("material", snap))?.attach();
    let prior_target = prior.target;
    let prior_plan = layers_view::model_view("material", layers_view::Geometry::new(400.), snap);
    let ids: BTreeSet<_> = collect(&prior_plan.blocks).iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids.len(), collect(&prior_plan.blocks).len());
    let ticket = good(prior.handle.set_percent(good(property::Percent::new(80))?))?;
    // External read fixture, not a simulated apply. Same numeric layer ID,
    // labels, opacity, blend and revision, but a different scoped material.
    source.state.lock().map_err(|_| "model state poisoned".to_owned())?.scope.channel = model::Channel::Roughness;
    let new = good(inspector.refresh(layers::Context::Ready))?;
    assert!(!prior.follow_material(new));
    let new_plan = good(property::material_detached("material", new))?.attach();
    assert_ne!(prior_target, new_plan.target);
    assert_ne!(prior.id, new_plan.id);
    assert_eq!(prior.name, new_plan.name);
    assert_eq!(prior.opacity, new_plan.opacity);
    let layers_view::Ticket::Material(ticket) = ticket else { return Err("wrong ticket scope".into()) };
    assert_eq!(inspector.execute(ticket, layers::Context::Ready), model::Outcome::Refused(model::Refusal::Stale));
    assert!(source.calls.lock().map_err(|_| "model trace poisoned".to_owned())?.is_empty());
    Ok(())
}
