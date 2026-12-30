//! Layer controls contributed to the shell's one native focus registry.
//! The publication is presentation data; only original layer tickets can
//! cross the actual serialized document owner. No second focus universe.

use crate::{
    focus_accessibility::{Control, EventStamp, FocusId, OwnerEpoch, Role, Scope},
    layer_inspector_view::{self as view, Ticket},
    layer_property_editor::{self as property, EditHandle, PropertyPlan},
    layout::Panel,
    panel_focus_contribution::{self as contribution, Activated, Contribution, Entry, PanelStamp},
    search_editor::EditorPermit,
};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU64,
    rc::{Rc, Weak},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Domain {
    Artwork,
    Material,
}
impl Domain {
    fn matches(self, ticket: &Ticket) -> bool {
        matches!((self, ticket), (Self::Artwork, Ticket::Artwork(_)) | (Self::Material, Ticket::Material(_)))
    }
    fn target(self, target: property::Target) -> bool {
        matches!(
            (self, target),
            (Self::Artwork, property::Target::Artwork { .. }) | (Self::Material, property::Target::Material { .. })
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Stale,
    ForeignDomain,
    DuplicateIdentity,
    MissingTarget,
    Exhausted,
    NotMounted,
    Spent,
    NoAction,
    Property(property::Refusal),
    Contribution(contribution::Error),
}

/// Exact visual mount supplied by the shell, not a second focus state.
pub struct Surface<'a> {
    pub namespace: &'a str,
    pub geometry: view::Geometry,
    pub scope: Scope,
    pub tab_base: u32,
    pub visible: bool,
    pub blend_expanded: bool,
}

/// Stable, collision-free IDs for this shell-allocated panel owner, never
/// hashed from a translated name or calculated from a row's visual position.
/// Create a different owner for a different document/pane/material role.
pub struct LayerFocusIds {
    owner: OwnerEpoch,
    domain: Domain,
    keys: BTreeMap<String, u64>,
    next: u64,
    publication: Rc<Cell<Option<NonZeroU64>>>,
    last: Option<NonZeroU64>,
    active_gate: Option<Weak<Gate>>,
    retired: bool,
    material_scope: Option<crate::model_layers_panel::Scope>,
}

impl LayerFocusIds {
    pub fn new(owner: OwnerEpoch, domain: Domain) -> Self {
        Self {
            owner,
            domain,
            keys: BTreeMap::new(),
            next: 1,
            publication: Rc::new(Cell::new(None)),
            last: None,
            active_gate: None,
            retired: false,
            material_scope: None,
        }
    }
    fn id(&mut self, key: &str) -> Result<FocusId, Error> {
        let control = if let Some(id) = self.keys.get(key) {
            *id
        } else {
            let id = self.next;
            self.next = self.next.checked_add(1).ok_or(Error::Exhausted)?;
            self.keys.insert(key.to_owned(), id);
            id
        };
        Ok(FocusId { owner: self.owner, control })
    }
    /// Hidden/detached/retiring panel. Old callbacks, including a locally
    /// held opacity gesture, cannot spend an original ticket afterwards.
    pub fn retire(&mut self) {
        self.invalidate_previous();
        self.retired = true;
    }
    fn invalidate_previous(&mut self) {
        self.publication.set(None);
        if let Some(gate) = self.active_gate.take().and_then(|gate| gate.upgrade())
            && let Some(handle) = gate.property.as_ref()
        {
            handle.cancel();
        }
    }
    fn check_publication(&self, stamp: PanelStamp) -> Result<(), Error> {
        if self.retired || stamp.owner != self.owner || self.last.is_some_and(|last| stamp.publication <= last) {
            return Err(Error::Stale);
        }
        Ok(())
    }

    /// A publication represents an actual new layer-view receipt, not an
    /// animation frame or mouse move. Keep its mounted contribution on
    /// ordinary rerenders; never regenerate an already-issued bank.
    pub fn artwork(
        &mut self,
        stamp: PanelStamp,
        surface: Surface<'_>,
        snapshot: &crate::layers_panel::Snapshot,
        detached: Option<property::DetachedPropertyPlan>,
    ) -> Result<Prepared, Error> {
        self.artwork_with_rename(stamp, surface, snapshot, detached, false)
    }

    /// Only the actual shell with a qualified editor/commit-cancel route
    /// may offer the local rename launcher. Old hosts remain unchanged.
    pub fn artwork_with_rename(
        &mut self,
        stamp: PanelStamp,
        surface: Surface<'_>,
        snapshot: &crate::layers_panel::Snapshot,
        detached: Option<property::DetachedPropertyPlan>,
        rename_host: bool,
    ) -> Result<Prepared, Error> {
        self.check_publication(stamp)?;
        if self.domain != Domain::Artwork || snapshot.model_unsupported() {
            self.retire();
            return Err(Error::ForeignDomain);
        }
        let properties = detached.map(property::DetachedPropertyPlan::attach);
        if properties.as_ref().is_some_and(|p| !p.follow_artwork(snapshot)) {
            self.retire();
            return Err(Error::Stale);
        }
        let rename = rename_host
            && properties.as_ref().is_some_and(|plan| plan.rename_disabled.is_none())
            && snapshot.rows().any(|row| {
                row.data.current
                    && row.data.kind == crate::layers_panel::Kind::Paint
                    && !row.data.locked
                    && !row.data.text
                    && row.data.plugin_kind.is_none()
                    && row.data.filter.is_none()
            });
        let rows = view::artwork_view(surface.namespace, surface.geometry, snapshot);
        self.prepare(stamp, surface, rows, properties, rename)
    }
    /// Build the material property bank from this exact original model
    /// snapshot. Its private role/part stamp is never reconstructed.
    pub fn material(
        &mut self,
        stamp: PanelStamp,
        surface: Surface<'_>,
        snapshot: &crate::model_layers_panel::Snapshot,
        include_properties: bool,
    ) -> Result<Prepared, Error> {
        self.check_publication(stamp)?;
        if self.domain != Domain::Material || self.material_scope.is_some_and(|scope| scope != snapshot.scope()) {
            self.retire();
            return Err(Error::ForeignDomain);
        }
        self.material_scope = Some(snapshot.scope());
        let properties = if include_properties {
            match property::material(surface.namespace, snapshot) {
                Ok(plan) => Some(plan),
                Err(reason) => {
                    self.invalidate_previous();
                    return Err(Error::Property(reason));
                }
            }
        } else {
            None
        };
        let rows = view::model_view(surface.namespace, surface.geometry, snapshot);
        self.prepare(stamp, surface, rows, properties, false)
    }
    fn prepare(
        &mut self,
        stamp: PanelStamp,
        surface: Surface<'_>,
        mut rows: view::ViewPlan,
        properties: Option<PropertyPlan>,
        rename_qualified: bool,
    ) -> Result<Prepared, Error> {
        let Surface { scope, tab_base, visible, blend_expanded, .. } = surface;
        self.check_publication(stamp)?;
        // Fail closed on malformed replacement; the old bank cannot remain live.
        self.invalidate_previous();
        self.last = Some(stamp.publication);
        let expected_suffix = match self.domain {
            Domain::Artwork => "-artwork-layer-inspector",
            Domain::Material => "-model-layer-inspector",
        };
        if !rows.id.ends_with(expected_suffix) {
            return Err(Error::ForeignDomain);
        }
        if let Some(plan) = properties.as_ref() {
            if !self.domain.target(plan.target) {
                return Err(Error::ForeignDomain);
            }
            let target = format!("-{}", plan.target.element_id());
            if !has_target(&rows.blocks, &target) {
                return Err(Error::MissingTarget);
            }
            property::suppress_mounted_properties(&mut rows, plan.target, blend_expanded);
        }
        let interactive = visible && rows.geometry.interactive;
        let gate = Rc::new(Gate {
            current: Rc::clone(&self.publication),
            publication: stamp.publication,
            domain: self.domain,
            spent: Cell::new(false),
            property: properties.as_ref().map(|p| p.handle.clone()),
        });
        if !interactive {
            self.retired = true;
            if let Some(plan) = properties.as_ref() {
                plan.handle.cancel();
            }
            // No hidden or narrow controls in the actual native tree.
            return Ok(Prepared {
                mount: LayerMount {
                    stamp,
                    rows: rows.mounted_visual(),
                    properties,
                    blend_expanded,
                    visible,
                    interactive,
                    elements: BTreeMap::new(),
                    track: None,
                    rename: None,
                    gate,
                },
                contribution: None,
            });
        }
        let mut build = Build {
            ids: self,
            scope,
            gate: Rc::clone(&gate),
            interactive,
            entries: Vec::new(),
            elements: BTreeMap::new(),
            seen: BTreeSet::new(),
        };
        for section in &mut rows.blocks {
            build.rows(section)?;
        }
        let rename = if let Some(plan) = properties.as_ref().filter(|_| rename_qualified) {
            let id = build.entry(
                &format!("{}-rename-open", plan.id),
                Role::Button,
                "layers.rename.open",
                format!("Rename layer: {}", plan.name),
                true,
                Some(Action::BeginRename { stamp, target: plan.target }),
            )?;
            Some((id, plan.target))
        } else {
            None
        };
        let track = if let Some(plan) = properties.as_ref() { build.properties(plan, blend_expanded)? } else { None };
        let Build { entries, elements, .. } = build;
        let contribution =
            Contribution::new(Panel::Layers, stamp, scope, tab_base, entries).map_err(Error::Contribution)?;
        self.active_gate = Some(Rc::downgrade(&gate));
        self.publication.set(Some(stamp.publication));
        Ok(Prepared {
            mount: LayerMount {
                stamp,
                rows,
                properties,
                blend_expanded,
                visible,
                interactive,
                elements,
                track,
                rename,
                gate,
            },
            contribution: Some(contribution),
        })
    }
}

fn has_target(blocks: &[view::Block], target: &str) -> bool {
    blocks.iter().any(|b| b.id.ends_with(target) || has_target(&b.children, target))
}

struct Gate {
    current: Rc<Cell<Option<NonZeroU64>>>,
    publication: NonZeroU64,
    domain: Domain,
    spent: Cell<bool>,
    property: Option<EditHandle>,
}
impl Gate {
    fn check(&self) -> Result<(), Error> {
        if self.current.get() != Some(self.publication) {
            return Err(Error::Stale);
        }
        if self.spent.get() {
            return Err(Error::Spent);
        }
        Ok(())
    }
    fn finish(&self, ticket: Ticket) -> Result<Ticket, Error> {
        self.check()?;
        if !self.domain.matches(&ticket) {
            return Err(Error::ForeignDomain);
        }
        self.claim()?;
        Ok(ticket)
    }
    fn claim(&self) -> Result<(), Error> {
        self.check()?;
        self.spent.set(true);
        if let Some(handle) = self.property.as_ref() {
            handle.cancel();
        }
        Ok(())
    }
}

/// Stored only in the root contribution. `activate` is called after the
/// shell redeems a current native activation. No input handler mints a new
/// row ticket or resolves a new/current snapshot by its numeric layer ID.
pub struct LayerActivation {
    action: Action,
    gate: Rc<Gate>,
}
enum Action {
    Ticket(Ticket),
    Step(EditHandle, i8),
    Blend(EditHandle, u32),
    BeginRename { stamp: PanelStamp, target: property::Target },
}

/// Actual local launcher receipt, not a fabricated mutation or a row ID
/// to resolve later. Only the matching retired-on-open layer gate can
/// qualify it for a new editor owner.
#[must_use = "send the original launcher receipt to the originating layer controller"]
pub struct RenameOpen {
    stamp: PanelStamp,
    target: property::Target,
    gate: Rc<Gate>,
}
impl RenameOpen {
    pub fn stamp(&self) -> PanelStamp {
        self.stamp
    }
}

pub enum LayerIntent {
    Edit(Ticket),
    BeginRename(RenameOpen),
}

impl LayerActivation {
    /// Existing worker-only hosts never interpret opening an editor as a
    /// document mutation. Use `intent` only when both routes are installed.
    pub fn activate(self) -> Result<Ticket, Error> {
        if matches!(self.action, Action::BeginRename { .. }) {
            return Err(Error::NoAction);
        }
        match self.intent()? {
            LayerIntent::Edit(ticket) => Ok(ticket),
            LayerIntent::BeginRename(_) => Err(Error::NoAction),
        }
    }

    pub fn intent(self) -> Result<LayerIntent, Error> {
        self.gate.check()?;
        let ticket = match self.action {
            Action::Ticket(ticket) => ticket,
            Action::Step(handle, by) => handle.step(by).map_err(Error::Property)?,
            Action::Blend(handle, id) => handle.choose_blend(id).map_err(Error::Property)?,
            Action::BeginRename { stamp, target } => {
                if !self.gate.domain.target(target) || self.gate.domain != Domain::Artwork {
                    return Err(Error::ForeignDomain);
                }
                self.gate.claim()?;
                return Ok(LayerIntent::BeginRename(RenameOpen { stamp, target, gate: self.gate }));
            }
        };
        self.gate.finish(ticket).map(LayerIntent::Edit)
    }
}

struct Build<'a> {
    ids: &'a mut LayerFocusIds,
    scope: Scope,
    gate: Rc<Gate>,
    interactive: bool,
    entries: Vec<Entry<LayerActivation>>,
    elements: BTreeMap<String, FocusId>,
    seen: BTreeSet<String>,
}
impl Build<'_> {
    fn entry(
        &mut self,
        key: &str,
        role: Role,
        label_key: &'static str,
        label: String,
        available: bool,
        action: Option<Action>,
    ) -> Result<FocusId, Error> {
        if !self.seen.insert(key.to_owned()) {
            return Err(Error::DuplicateIdentity);
        }
        let id = self.ids.id(key)?;
        let enabled = self.interactive && available;
        let activation =
            enabled.then_some(action).flatten().map(|action| LayerActivation { action, gate: Rc::clone(&self.gate) });
        self.entries.push(Entry {
            control: Control {
                id,
                scope: self.scope,
                role,
                label_key,
                label,
                tab_order: u32::try_from(self.entries.len()).map_err(|_| Error::Exhausted)?,
                visible: self.interactive,
                enabled,
            },
            activation,
        });
        self.elements.insert(key.to_owned(), id);
        Ok(id)
    }
    fn rows(&mut self, block: &mut view::Block) -> Result<(), Error> {
        for control in &mut block.controls {
            let ticket = control.take();
            if ticket.as_ref().is_some_and(|t| !self.gate.domain.matches(t)) {
                return Err(Error::ForeignDomain);
            }
            let available = control.disabled.is_none() && ticket.is_some();
            self.entry(
                &control.id,
                if control.toggled.is_some() { Role::Toggle } else { Role::Button },
                "layers.control",
                control.accessible.clone(),
                available,
                ticket.map(Action::Ticket),
            )?;
        }
        for child in &mut block.children {
            self.rows(child)?;
        }
        Ok(())
    }
    fn properties(&mut self, plan: &PropertyPlan, expanded: bool) -> Result<Option<FocusId>, Error> {
        let id = self.entry(
            &format!("{}-opacity-track", plan.id),
            Role::Composite,
            "layers.opacity",
            "Layer opacity".into(),
            plan.opacity_disabled.is_none(),
            None,
        )?;
        // Exactly the two mounted step controls from the existing property
        // surface. A boundary has no ticket even though its label remains.
        if plan.opacity_disabled.is_none() {
            for (by, suffix, label) in property::OPACITY_STEPS {
                self.entry(
                    &format!("{}-opacity-{suffix}", plan.id),
                    Role::Button,
                    "layers.opacity.step",
                    label.into(),
                    plan.step_disabled(by).is_none(),
                    Some(Action::Step(plan.handle.clone(), by)),
                )?;
            }
        }
        // The text editor has its own mounted contribution, not a duplicate
        // rename button. Collapsed blend lists have no focus registrations.
        if expanded {
            for choice in &plan.blend_choices {
                self.entry(
                    &format!("{}-blend-{}", plan.id, choice.id),
                    Role::Button,
                    "layers.blend",
                    choice.label.clone(),
                    choice.disabled.is_none(),
                    Some(Action::Blend(plan.handle.clone(), choice.id)),
                )?;
            }
        }
        Ok((self.interactive && plan.opacity_disabled.is_none()).then_some(id))
    }
}

pub struct Prepared {
    pub mount: LayerMount,
    pub contribution: Option<Contribution<LayerActivation>>,
}

/// Owns original visual plans with their row tickets removed, and the local
/// property editor for the one current publication. The contribution owns
/// the button actions. No alternative click path remains on mounted rows.
pub struct LayerMount {
    stamp: PanelStamp,
    rows: view::ViewPlan,
    properties: Option<PropertyPlan>,
    blend_expanded: bool,
    visible: bool,
    interactive: bool,
    elements: BTreeMap<String, FocusId>,
    track: Option<FocusId>,
    rename: Option<(FocusId, property::Target)>,
    gate: Rc<Gate>,
}
/// Identity of the actual current binding, not a roster ordinal.
#[derive(Clone, Copy)]
struct BlendBinding {
    panel: Panel,
    stamp: PanelStamp,
    scope: Scope,
    event: EventStamp,
}

/// One native render's exact current focused property address. Creating
/// this receipt never claims an action or a document ticket.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PropertyMeasureRequest {
    stamp: PanelStamp,
    event: EventStamp,
    focus: FocusId,
    layout_geometry: [u64; 2],
    target: property::MeasureTarget,
}

impl PropertyMeasureRequest {
    pub fn stamp(self) -> PanelStamp {
        self.stamp
    }
    pub fn event_stamp(self) -> EventStamp {
        self.event
    }
    pub fn focus_id(self) -> FocusId {
        self.focus
    }
    pub fn layout_geometry(self) -> [u64; 2] {
        self.layout_geometry
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeasuredProperty {
    pub request: PropertyMeasureRequest,
    pub geometry: property::MeasuredPropertyGeometry,
}

impl LayerMount {
    pub fn stamp(&self) -> PanelStamp {
        self.stamp
    }
    pub fn id(&self, element: &str) -> Option<FocusId> {
        self.elements.get(element).copied()
    }
    pub fn opacity_id(&self) -> Option<FocusId> {
        self.track
    }

    /// The exact direct children of the expanded blend choice scroll list.
    /// Disabled choices have no focus target but retain their child ordinal.
    /// This declaration alone is not proof of a current native binding:
    /// the root uses native::blend_reveal_roster before scrolling.
    pub fn blend_direct_children(&self) -> Option<Vec<Option<FocusId>>> {
        self.blend_children(|_, _| true)
    }

    fn blend_children(&self, matches: impl Fn(FocusId, bool) -> bool) -> Option<Vec<Option<FocusId>>> {
        if !self.visible || !self.interactive || !self.blend_expanded || self.gate.check().is_err() {
            return None;
        }
        let plan = self.properties.as_ref()?;
        plan.blend_choices
            .iter()
            .map(|choice| {
                let id = self.id(&format!("{}-blend-{}", plan.id, choice.id))?;
                let enabled = choice.disabled.is_none();
                matches(id, enabled).then_some(enabled.then_some(id))
            })
            .collect()
    }

    fn bound_blend_children(
        &self,
        binding: Option<BlendBinding>,
        current_event: EventStamp,
        current_scope: Scope,
        matches: impl Fn(FocusId, bool) -> bool,
    ) -> Option<Vec<Option<FocusId>>> {
        if !self.current_property_binding(binding?, current_event, current_scope) {
            return None;
        }
        self.blend_children(matches)
    }

    fn current_property_binding(&self, binding: BlendBinding, event: EventStamp, scope: Scope) -> bool {
        binding.panel == Panel::Layers
            && binding.stamp == self.stamp
            && binding.scope == Scope::Workspace
            && scope == binding.scope
            && event == binding.event
    }

    fn measure_target(&self, focus: FocusId) -> Option<property::MeasureTarget> {
        if !self.visible || !self.interactive || self.gate.domain != Domain::Artwork || self.gate.check().is_err() {
            return None;
        }
        let plan = self.properties.as_ref()?;
        if !plan.handle.opacity_gesture_idle() {
            return None;
        }
        if plan.opacity_disabled.is_none() {
            if self.opacity_id() == Some(focus) {
                return Some(property::MeasureTarget::OpacityTrack);
            }
            for (ordinal, (delta, suffix, _)) in property::OPACITY_STEPS.into_iter().enumerate() {
                if plan.step_disabled(delta).is_none()
                    && self.id(&format!("{}-opacity-{suffix}", plan.id)) == Some(focus)
                {
                    return Some(property::MeasureTarget::OpacityStep(ordinal));
                }
            }
        }
        if self.blend_expanded {
            for (ordinal, choice) in plan.blend_choices.iter().enumerate() {
                if choice.disabled.is_none() && self.id(&format!("{}-blend-{}", plan.id, choice.id)) == Some(focus) {
                    return Some(property::MeasureTarget::BlendChoice {
                        ordinal,
                        mode: choice.id,
                        count: plan.blend_choices.len(),
                    });
                }
            }
        }
        None
    }

    fn measure_request(
        &self,
        binding: Option<BlendBinding>,
        event: EventStamp,
        scope: Scope,
        focus: FocusId,
        layout_geometry: [u64; 2],
    ) -> Option<PropertyMeasureRequest> {
        if !self.current_property_binding(binding?, event, scope) {
            return None;
        }
        Some(PropertyMeasureRequest {
            stamp: self.stamp,
            event,
            focus,
            layout_geometry,
            target: self.measure_target(focus)?,
        })
    }

    pub fn rename_id(&self) -> Option<FocusId> {
        self.rename.map(|(id, _)| id)
    }
    pub fn accepts_rename(&self, request: &RenameOpen) -> bool {
        self.publication_live()
            && self.stamp == request.stamp
            && Rc::ptr_eq(&self.gate, &request.gate)
            && self.gate.spent.get()
            && self.rename.is_some_and(|(_, target)| target == request.target)
    }
    /// Whether this interactive publication is still mounted. A redeemed
    /// action spends its bank but does not retire the publication until
    /// the controller accepts the original ticket. N5 unmount/fail_closed
    /// retires the publication itself, even with other Rc references alive.
    pub fn publication_live(&self) -> bool {
        self.interactive && self.gate.current.get() == Some(self.stamp.publication)
    }
    pub fn retire(&self) {
        if self.gate.current.get() == Some(self.stamp.publication) {
            self.gate.current.set(None);
        }
        if let Some(plan) = self.properties.as_ref() {
            plan.handle.cancel();
        }
    }
    /// Caller supplies a native local-owner receipt from the shell registry,
    /// never a translated key/action string as proof of focus.
    fn track_handle(&self, id: FocusId) -> Result<&EditHandle, Error> {
        self.gate.check()?;
        if !self.interactive || self.track != Some(id) {
            return Err(Error::NotMounted);
        }
        self.properties.as_ref().map(|p| &p.handle).ok_or(Error::NotMounted)
    }
    fn owns_opacity_release(
        &self,
        focused: Option<FocusId>,
        native_focused: bool,
        bounds: property::TrackBounds,
    ) -> bool {
        native_focused
            && focused.is_some_and(|id| self.track_handle(id).is_ok_and(|handle| handle.owns_opacity_gesture(bounds)))
    }
    pub fn opacity_key(&self, admission: &contribution::LocalAdmission, key: OpacityKey) -> Result<Ticket, Error> {
        let id = self.qualify(admission)?;
        let handle = self.track_handle(id)?;
        let ticket = match key {
            OpacityKey::Decrease => handle.step(-1),
            OpacityKey::Increase => handle.step(1),
            OpacityKey::Minimum => handle.set_percent(property::Percent::new(0).map_err(Error::Property)?),
            OpacityKey::Maximum => handle.set_percent(property::Percent::new(100).map_err(Error::Property)?),
        }
        .map_err(Error::Property)?;
        self.gate.finish(ticket)
    }
    pub fn begin_opacity(
        &self,
        admission: &contribution::LocalAdmission,
        bounds: property::TrackBounds,
        x: f32,
        y: f32,
    ) -> Result<(), Error> {
        self.track_handle(self.qualify(admission)?)?.begin_opacity(bounds, x, y).map_err(Error::Property)
    }
    pub fn release_opacity(
        &self,
        admission: &contribution::LocalAdmission,
        bounds: property::TrackBounds,
        x: f32,
        y: f32,
    ) -> Result<Ticket, Error> {
        let ticket =
            self.track_handle(self.qualify(admission)?)?.release_opacity(bounds, x, y).map_err(Error::Property)?;
        self.gate.finish(ticket)
    }
    pub fn cancel_gesture(&self) {
        if let Some(plan) = self.properties.as_ref() {
            plan.handle.cancel_gesture();
        }
    }
    fn qualify(&self, admission: &contribution::LocalAdmission) -> Result<FocusId, Error> {
        // Exact panel/publication and local owner, not an inferred selected layer.
        let id = admission.control();
        if admission.panel() != Panel::Layers || admission.stamp() != self.stamp || self.track != Some(id) {
            return Err(Error::Stale);
        }
        Ok(id)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OpacityKey {
    Decrease,
    Increase,
    Minimum,
    Maximum,
}

/// Editor-only local intent. Typing never creates one of these, nor does
/// opening the old layer launcher manufacture a worker operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RenameAction {
    Commit,
    Cancel,
}

struct RenameGate {
    permit: EditorPermit,
    live: Cell<bool>,
    spent: Cell<bool>,
}

pub struct LayerRenameActivation {
    kind: RenameAction,
    gate: Rc<RenameGate>,
}

/// Consumed by the actual controller only after the shell validates the
/// committed editor readback. The gate/stamp cannot be reconstructed from a
/// numeric FocusId or from the editor text.
#[must_use = "route the original local rename receipt"]
pub struct RenameReceipt {
    kind: RenameAction,
    gate: Rc<RenameGate>,
}
impl RenameReceipt {
    pub fn kind(&self) -> RenameAction {
        self.kind
    }
}

/// Fresh inline editor-only contribution. One original editor permit can
/// survive corrected draft retries, but each display bank is one-shot.
/// True omission or lifecycle retirement revokes the permit as well.
pub struct RenameMount {
    stamp: PanelStamp,
    commit: FocusId,
    cancel: FocusId,
    gate: Rc<RenameGate>,
}
impl RenameMount {
    #[cfg(any(test, feature = "core-adapter"))]
    pub(crate) fn prepare(
        permit: EditorPermit,
        publication: NonZeroU64,
        tab_base: u32,
    ) -> Result<(Rc<Self>, Contribution<LayerRenameActivation>), Error> {
        if !permit.is_live() {
            return Err(Error::Stale);
        }
        let text = permit.id();
        let commit = FocusId { owner: text.owner, control: text.control.checked_add(1).ok_or(Error::Exhausted)? };
        let cancel = FocusId { owner: text.owner, control: text.control.checked_add(2).ok_or(Error::Exhausted)? };
        let stamp = PanelStamp { owner: text.owner, publication };
        let gate = Rc::new(RenameGate { permit, live: Cell::new(true), spent: Cell::new(false) });
        let entry = |id, role, label_key, label: &str, tab_order, kind: Option<RenameAction>| Entry {
            control: Control {
                id,
                scope: Scope::Workspace,
                role,
                label_key,
                label: label.into(),
                tab_order,
                visible: true,
                enabled: true,
            },
            activation: kind.map(|kind| LayerRenameActivation { kind, gate: Rc::clone(&gate) }),
        };
        let contribution = Contribution::new(
            Panel::Layers,
            stamp,
            Scope::Workspace,
            tab_base,
            vec![
                entry(text, Role::TextField, "layers.rename.text", "Layer name", 0, None),
                entry(commit, Role::Button, "layers.rename.commit", "Apply rename", 1, Some(RenameAction::Commit)),
                entry(cancel, Role::Button, "layers.rename.cancel", "Cancel rename", 2, Some(RenameAction::Cancel)),
            ],
        )
        .map_err(Error::Contribution)?;
        Ok((Rc::new(Self { stamp, commit, cancel, gate }), contribution))
    }
    pub fn stamp(&self) -> PanelStamp {
        self.stamp
    }
    pub fn editor_id(&self) -> FocusId {
        self.gate.permit.id()
    }
    pub fn permit(&self) -> &EditorPermit {
        &self.gate.permit
    }
    pub fn commit_id(&self) -> FocusId {
        self.commit
    }
    pub fn cancel_id(&self) -> FocusId {
        self.cancel
    }
    pub fn publication_live(&self) -> bool {
        self.gate.live.get() && self.gate.permit.is_live()
    }
    pub fn same_editor(&self, other: &Self) -> bool {
        self.stamp.owner == other.stamp.owner
            && self.editor_id() == other.editor_id()
            && self.permit().same_instance(other.permit())
    }
    /// Keep the exact original editor permit for a corrected draft retry.
    /// An old display action cannot become live again.
    pub fn supersede(&self) {
        self.gate.live.set(false);
    }
    pub fn retire(&self) {
        self.supersede();
        self.gate.permit.revoke();
    }
    #[cfg(any(test, feature = "core-adapter"))]
    pub(crate) fn spent(&self) -> bool {
        self.gate.spent.get()
    }

    pub fn intent(&self, activated: Activated<LayerRenameActivation>) -> Result<RenameReceipt, Error> {
        let kind = activated.action.kind;
        let id = match kind {
            RenameAction::Commit => self.commit,
            RenameAction::Cancel => self.cancel,
        };
        if !self.publication_live()
            || activated.panel != Panel::Layers
            || activated.stamp != self.stamp
            || activated.control != id
            || !Rc::ptr_eq(&activated.action.gate, &self.gate)
        {
            return Err(Error::Stale);
        }
        if self.gate.spent.replace(true) {
            return Err(Error::Spent);
        }
        Ok(RenameReceipt { kind, gate: Rc::clone(&self.gate) })
    }

    pub fn accepts(&self, receipt: &RenameReceipt, kind: RenameAction) -> bool {
        self.publication_live()
            && self.gate.spent.get()
            && receipt.kind == kind
            && Rc::ptr_eq(&self.gate, &receipt.gate)
    }
}

/// Actual native widget mounting. The root retains the admitted BoundPanel and
/// calls `LayerActivation::intent` only on its redeemed button receipt.
pub mod native {
    use super::*;
    use crate::{
        focus_accessibility::Origin,
        native_focus::{Access, Dispatch, FocusColours, NativeFocus, Presentation},
        panel_focus_contribution::{BoundPanel, LocalAdmission, native as mounted},
    };
    use gpui::{
        AnyElement, Context, Div, FocusHandle, Role as NativeRole, ScrollHandle, Stateful, Window, div, prelude::*, px,
        rgb,
    };

    /// Revalidate the central Frame (current scope/event/focus) after native
    /// focus_local has notified the host. This callback is not layer authority.
    pub type ValidateLocal<T> = Rc<dyn Fn(&mut T, LocalAdmission, &mut Window, &mut Context<T>) -> bool>;
    /// The shell routes this exact original ticket together with the worker
    /// stamp retained from this publication; it must not reissue a request.
    pub type Deliver<T> = Rc<dyn Fn(&mut T, Ticket, &mut Window, &mut Context<T>)>;

    fn decoration<'a, T: 'static>(
        mount: &'a LayerMount,
        bound: Option<&'a BoundPanel<FocusHandle>>,
        tokens: view::Tokens,
        access: Access<T>,
        dispatch: &'a Dispatch<T>,
        cx: &'a Context<T>,
    ) -> impl Fn(Div, &str, NativeRole, &str, Option<bool>, Option<&str>) -> Stateful<Div> + 'a {
        move |base, key, role, label, selected, disabled| {
            let matching = bound.filter(|b| b.panel() == Panel::Layers && b.stamp() == mount.stamp);
            if let Some((bound, id)) = matching.zip(mount.id(key))
                && bound.binding(id).is_some()
            {
                // The base is the original visual element BEFORE .id().
                // We use the real shell handle/registry callbacks, not an
                // independent focus handle or synthetic coordinate click.
                return match mounted::decorate(
                    base,
                    bound,
                    id,
                    Presentation {
                        role,
                        selected,
                        disabled_description: disabled,
                        colours: FocusColours { normal_edge: tokens.edge, focused_edge: tokens.focus },
                    },
                    access,
                    Rc::clone(dispatch),
                    cx,
                ) {
                    Ok(element) => element,
                    Err(_) => gpui::div()
                        .id(key.to_owned())
                        .role(NativeRole::Group)
                        .aria_label(label.to_owned())
                        .aria_description("Layer focus unavailable"),
                };
            }
            // A covered/stale/unmounted control remains noninteractive. No
            // native fallback tab stop, mouse activation, or action receipt.
            base.id(key.to_owned())
                .accessibility_id(key.to_owned())
                .role(NativeRole::Group)
                .aria_label(label.to_owned())
                .aria_description(disabled.unwrap_or("Layer focus unavailable").to_owned())
        }
    }

    pub fn rows<T: 'static>(
        mount: &LayerMount,
        bound: Option<&BoundPanel<FocusHandle>>,
        tokens: view::Tokens,
        access: Access<T>,
        dispatch: &Dispatch<T>,
        cx: &Context<T>,
    ) -> Option<Stateful<Div>> {
        if !mount.visible || (mount.interactive && mount.gate.current.get() != Some(mount.stamp.publication)) {
            return None;
        }
        let decorate = decoration(mount, bound, tokens, access, dispatch, cx);
        Some(view::native::render_mounted(mount.rows.mounted_visual(), tokens, &decorate))
    }

    /// Root-only reveal mapping for this exact current expanded blend list.
    /// A missing or stale native binding (including a disabled child's
    /// identity) invalidates the roster rather than guessing its position.
    pub fn blend_reveal_roster(
        mount: &LayerMount,
        bound: Option<&BoundPanel<FocusHandle>>,
        focus: &NativeFocus,
    ) -> Option<Vec<Option<FocusId>>> {
        let binding = bound.map(|bound| BlendBinding {
            panel: bound.panel(),
            stamp: bound.stamp(),
            scope: bound.scope(),
            event: bound.event_stamp(),
        });
        mount.bound_blend_children(binding, focus.stamp(), focus.scope(), |id, enabled| {
            let Some((registered, current)) = bound.and_then(|bound| bound.binding(id)).zip(focus.binding(id)) else {
                return false;
            };
            registered.stamp == focus.stamp()
                && current.stamp == registered.stamp
                && current.control == registered.control
                && current.handle == registered.handle
                && registered.control.role == Role::Button
                && registered.control.visible
                && registered.control.enabled == enabled
                && registered.handle.is_some() == enabled
        })
    }

    /// Select only the exact currently bound enabled opacity or blend
    /// control. A semantic focus is required here; the root revalidates
    /// the actual native rendered/focused handle when consuming geometry.
    pub fn property_measure_request(
        mount: &LayerMount,
        bound: Option<&BoundPanel<FocusHandle>>,
        focus: &NativeFocus,
        layout_geometry: [u64; 2],
    ) -> Option<PropertyMeasureRequest> {
        let bound = bound?;
        let id = bound.focused_id(focus.stamp(), focus.scope(), focus.focused()).ok()??;
        let request = mount.measure_request(
            Some(BlendBinding {
                panel: bound.panel(),
                stamp: bound.stamp(),
                scope: bound.scope(),
                event: bound.event_stamp(),
            }),
            focus.stamp(),
            focus.scope(),
            id,
            layout_geometry,
        )?;
        let registered = bound.binding(id)?;
        let current = focus.binding(id)?;
        let role = match request.target {
            property::MeasureTarget::OpacityTrack => Role::Composite,
            _ => Role::Button,
        };
        (registered.stamp == focus.stamp()
            && current.stamp == registered.stamp
            && current.control == registered.control
            && current.handle == registered.handle
            && registered.control.role == role
            && registered.control.visible
            && registered.control.enabled
            && registered.handle.is_some())
        .then_some(request)
    }

    /// Root supplies a separate current outer scroll handle and a
    /// read-only sink capturing its own per-render/handle lifecycle token.
    pub struct PropertyMeasureRoute<'a> {
        pub request: PropertyMeasureRequest,
        pub outer_scroll: &'a ScrollHandle,
        pub record: Rc<dyn Fn(MeasuredProperty)>,
    }

    #[allow(clippy::too_many_arguments)]
    pub fn properties<T: 'static>(
        mount: &Rc<LayerMount>,
        bound: &BoundPanel<FocusHandle>,
        tokens: view::Tokens,
        rename_editor: Option<AnyElement>,
        access: Access<T>,
        dispatch: Dispatch<T>,
        validate: ValidateLocal<T>,
        deliver: Deliver<T>,
        cx: &Context<T>,
    ) -> Option<Stateful<Div>> {
        properties_with_blend_scroll(mount, bound, tokens, rename_editor, None, access, dispatch, validate, deliver, cx)
    }

    /// Same renderer and original activation bank; only the root can
    /// supply an optional current inner-scroll handle.
    #[allow(clippy::too_many_arguments)]
    pub fn properties_with_blend_scroll<T: 'static>(
        mount: &Rc<LayerMount>,
        bound: &BoundPanel<FocusHandle>,
        tokens: view::Tokens,
        rename_editor: Option<AnyElement>,
        blend_scroll: Option<&ScrollHandle>,
        access: Access<T>,
        dispatch: Dispatch<T>,
        validate: ValidateLocal<T>,
        deliver: Deliver<T>,
        cx: &Context<T>,
    ) -> Option<Stateful<Div>> {
        properties_with_measurement(
            mount,
            bound,
            tokens,
            rename_editor,
            blend_scroll,
            None,
            access,
            dispatch,
            validate,
            deliver,
            cx,
        )
    }

    /// The same actual renderer and action route, optionally recording a
    /// single read-only measured descendant for the root's outer scroll.
    #[allow(clippy::too_many_arguments)]
    pub fn properties_with_measurement<T: 'static>(
        mount: &Rc<LayerMount>,
        bound: &BoundPanel<FocusHandle>,
        tokens: view::Tokens,
        rename_editor: Option<AnyElement>,
        blend_scroll: Option<&ScrollHandle>,
        measure: Option<PropertyMeasureRoute<'_>>,
        access: Access<T>,
        dispatch: Dispatch<T>,
        validate: ValidateLocal<T>,
        deliver: Deliver<T>,
        cx: &Context<T>,
    ) -> Option<Stateful<Div>> {
        if !mount.interactive
            || mount.gate.current.get() != Some(mount.stamp.publication)
            || bound.panel() != Panel::Layers
            || bound.stamp() != mount.stamp
        {
            return None;
        }
        let plan = mount.properties.as_ref()?;
        let measure = measure.and_then(|route| {
            let request = route.request;
            if request.stamp != mount.stamp()
                || request.event != bound.event_stamp()
                || bound.scope() != Scope::Workspace
                || bound.handle(request.focus).is_none()
                || mount.measure_target(request.focus) != Some(request.target)
                || (matches!(request.target, property::MeasureTarget::BlendChoice { .. }) && blend_scroll.is_none())
            {
                return None;
            }
            let record = route.record;
            Some(property::native::MeasureRoute {
                target: request.target,
                outer: route.outer_scroll.clone(),
                record: Rc::new(move |geometry| record(MeasuredProperty { request, geometry })),
            })
        });
        let decorate = decoration(mount, Some(bound), tokens, access, &dispatch, cx);
        let rename_editor = if mount.rename_id().is_some() {
            // This is the original registered local launcher, not a raw
            // click handler or editable text child in the old layer pane.
            let label = format!("Rename layer: {}", plan.name);
            let base = div()
                .min_h(px(44.0))
                .min_w(px(44.0))
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(rgb(tokens.edge))
                .bg(rgb(tokens.button))
                .text_sm()
                .text_color(rgb(tokens.ink))
                .child("Rename layer");
            Some(
                decorate(base, &format!("{}-rename-open", plan.id), NativeRole::Button, &label, None, None)
                    .into_any_element(),
            )
        } else {
            rename_editor
        };
        // All pointer/AT events are stamped by NativeFocus, and validated by
        // the central Frame BEFORE the original property bank sees them.
        let local_mount = Rc::clone(mount);
        let local_bound = bound.clone();
        let local_dispatch = Rc::clone(&dispatch);
        let weak = cx.weak_entity();
        let local: property::native::LocalOpacity = Rc::new(move |event, window, app| {
            use property::native::OpacityEvent;
            if matches!(event, OpacityEvent::Cancel) {
                local_mount.cancel_gesture();
                return;
            }
            let Some(id) = local_mount.opacity_id() else {
                return;
            };
            let _ = weak.update(app, |entity, cx| {
                // GPUI delivers mouse-up to the hovered track even when the press
                // belonged elsewhere. A release cannot acquire or restore focus.
                if let OpacityEvent::Release(bounds, ..) = event
                    && !local_mount.owns_opacity_release(
                        access(entity).focused(),
                        local_bound.handle(id).is_some_and(|h| h.is_rendered(window) && h.is_focused(window)),
                        bounds,
                    )
                {
                    local_mount.cancel_gesture();
                    return;
                }
                let origin = match event {
                    OpacityEvent::Step(_) => Origin::Assistive,
                    _ => Origin::Pointer,
                };
                let Ok(admission) = mounted::focus_local(
                    entity,
                    &local_bound,
                    id,
                    origin,
                    mounted::LocalRoute { access, dispatch: &local_dispatch },
                    window,
                    cx,
                ) else {
                    local_mount.cancel_gesture();
                    return;
                };
                if !validate(entity, admission, window, cx) {
                    local_mount.cancel_gesture();
                    return;
                }
                let ticket = match event {
                    OpacityEvent::Begin(bounds, x, y) => {
                        let _ = local_mount.begin_opacity(&admission, bounds, x, y);
                        return;
                    }
                    OpacityEvent::Release(bounds, x, y) => local_mount.release_opacity(&admission, bounds, x, y),
                    OpacityEvent::Step(-1) => local_mount.opacity_key(&admission, OpacityKey::Decrease),
                    OpacityEvent::Step(1) => local_mount.opacity_key(&admission, OpacityKey::Increase),
                    _ => return,
                };
                if let Ok(ticket) = ticket {
                    deliver(entity, ticket, window, cx);
                }
            });
        });
        Some(property::native::render_mounted_with_measurement(
            plan,
            tokens,
            rename_editor,
            mount.blend_expanded,
            blend_scroll,
            measure.as_ref(),
            &property::native::Mounted { decorate: &decorate, local },
        ))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
    use super::*;
    use crate::{layers_panel as flat, model_layers_panel as model};
    use std::sync::{Arc, Mutex};

    fn row(id: u64, current: bool) -> flat::LayerRow {
        flat::LayerRow {
            id,
            name: "Same name".into(),
            kind: flat::Kind::Paint,
            parent: None,
            depth: 0,
            collapsed: false,
            current,
            picked: false,
            visible: true,
            soloed_out: false,
            locked: false,
            opacity: 0.75,
            blend: 3,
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
    fn modes() -> Vec<flat::BlendChoice> {
        vec![flat::BlendChoice { id: 3, label: "Normal".into() }, flat::BlendChoice { id: 17, label: "Screen".into() }]
    }
    struct Flat(Mutex<flat::ReadState>, Mutex<Vec<flat::CoreCall>>);
    impl flat::LayerSource for Flat {
        fn read_layers(&self) -> Result<flat::ReadState, flat::Disabled> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn apply(&self, c: flat::CoreCall) -> Result<(), flat::Disabled> {
            self.1.lock().unwrap().push(c);
            Ok(())
        }
    }
    fn flat_source() -> Arc<Flat> {
        Arc::new(Flat(
            Mutex::new(flat::ReadState {
                revision: 1,
                model: false,
                rows: vec![row(2, false), row(1, true)],
                modes: modes(),
                solo: None,
                background_visible: true,
                can_add: true,
                can_undo: true,
                can_redo: false,
            }),
            Mutex::new(Vec::new()),
        ))
    }
    fn owner(raw: u64) -> OwnerEpoch {
        OwnerEpoch(NonZeroU64::new(raw).unwrap())
    }
    fn stamp(owner: OwnerEpoch, pubn: u64) -> PanelStamp {
        PanelStamp { owner, publication: NonZeroU64::new(pubn).unwrap() }
    }
    fn surface(width: f32, visible: bool, expanded: bool) -> Surface<'static> {
        Surface {
            namespace: "layers",
            geometry: view::Geometry::new(width),
            scope: Scope::Workspace,
            tab_base: 20,
            visible,
            blend_expanded: expanded,
        }
    }
    fn find<'a>(blocks: &'a [view::Block], key: &str, suffix: &str) -> Option<&'a view::Control> {
        blocks.iter().find_map(|b| {
            if b.id.ends_with(key) {
                b.controls.iter().find(|c| c.id.ends_with(suffix))
            } else {
                find(&b.children, key, suffix)
            }
        })
    }
    fn current_opacity_id(mount: &LayerMount) -> String {
        format!("{}-opacity-track", mount.properties.as_ref().unwrap().id)
    }

    #[test]
    fn stable_row_ids_and_only_real_present_controls_contribute() {
        let source = flat_source();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        inspector.refresh(flat::Context::Ready).unwrap();
        let first = inspector.shared_snapshot().unwrap();
        let owner = owner(70);
        let mut ids = LayerFocusIds::new(owner, Domain::Artwork);
        let prep = ids
            .artwork(
                stamp(owner, 1),
                surface(320.0, true, true),
                &first,
                Some(property::artwork_detached("layers", &first).unwrap()),
            )
            .unwrap();
        let other = first.rows().find(|r| r.key.layer() == 2).unwrap().key.element_id();
        let key = find(&prep.mount.rows.blocks, &other, "-select").unwrap().id.clone();
        let control = prep.mount.id(&key).unwrap();
        let old_track = prep.mount.opacity_id().unwrap();
        let contribution = prep.contribution.unwrap();
        // Actual central combined registration, not a second tab model.
        let frame = contribution::Frame::assemble(Scope::Workspace, Vec::new(), vec![contribution]).unwrap();
        let controls = frame.controls().unwrap();
        assert!(controls.iter().any(|c| c.id == control && c.enabled && c.role == Role::Toggle));
        assert!(controls.iter().any(|c| c.id == old_track && c.enabled && c.role == Role::Composite));
        assert!(!prep.mount.elements.keys().any(|k| k.ends_with("-reorder-status")));
        assert!(!prep.mount.elements.keys().any(|k| k.ends_with("-opacity-down") || k.ends_with("-opacity-up")));
        // No visual publication can recreate an extracted row ticket.
        let mut visuals = prep.mount.rows.mounted_visual();
        let select = visuals.blocks[0]
            .children
            .iter_mut()
            .find(|b| b.id.ends_with(&other))
            .unwrap()
            .controls
            .iter_mut()
            .find(|c| c.id.ends_with("-select"))
            .unwrap();
        assert!(select.take().is_none());
        source.0.lock().unwrap().rows[0].name = "Renamed externally".into();
        inspector.refresh(flat::Context::Ready).unwrap();
        let second = inspector.shared_snapshot().unwrap();
        // A different layout and renamed row retain the exact semantic ID,
        // not the ordinal occupied by that row on the new layout.
        let next = ids
            .artwork(
                stamp(owner, 2),
                surface(190.0, true, false),
                &second,
                Some(property::artwork_detached("layers", &second).unwrap()),
            )
            .unwrap();
        assert_eq!(next.mount.id(&key), Some(control));
        assert_eq!(next.mount.id(&current_opacity_id(&next.mount)), Some(old_track));
        assert!(next.mount.elements.keys().all(|k| !k.contains("-blend-17")));
        let current = second.rows().find(|r| r.data.current).unwrap().key.element_id();
        let prior = find(&next.mount.rows.blocks, &current, "-blend-prev").unwrap();
        let forward = find(&next.mount.rows.blocks, &current, "-blend-next").unwrap();
        let previous_id = next.mount.id(&prior.id).unwrap();
        let next_id = next.mount.id(&forward.id).unwrap();
        let controls = next.contribution.as_ref().unwrap().controls().collect::<Vec<_>>();
        assert!(controls.iter().any(|c| c.id == previous_id && !c.enabled));
        assert!(controls.iter().any(|c| c.id == next_id && c.enabled));
        assert!(matches!(prep.mount.track_handle(old_track), Err(Error::Stale)));
        // Unmounted and narrow paths omit the entire native contribution.
        let hidden = ids.artwork(stamp(owner, 3), surface(320.0, false, false), &second, None).unwrap();
        assert!(hidden.contribution.is_none());
        assert!(hidden.mount.opacity_id().is_none());
        assert!(matches!(next.mount.track_handle(old_track), Err(Error::Stale)));
        assert!(matches!(ids.artwork(stamp(owner, 4), surface(90.0, true, false), &second, None), Err(Error::Stale)));
        let another = super::tests::owner(79);
        let mut remounted = LayerFocusIds::new(another, Domain::Artwork);
        let narrow = remounted.artwork(stamp(another, 1), surface(90.0, true, false), &second, None).unwrap();
        assert!(narrow.contribution.is_none());
        assert!(source.1.lock().unwrap().is_empty());
    }

    // Move the actual selected contribution action for a renderer-free
    // test of the post-redeem layer route. The real Frame redemption is
    // qualified separately by its own registry tests and the native shell.
    fn take_action<A>(contribution: Contribution<A>, id: FocusId) -> A {
        let at = contribution.controls().filter(|c| c.enabled && c.role.activates()).position(|c| c.id == id).unwrap();
        let mut index = 0;
        let mut receipt = None;
        let _ = contribution.map_activation(|action| {
            if index == at {
                receipt = Some(action);
            }
            index += 1;
        });
        receipt.unwrap()
    }

    #[test]
    fn ordinary_rename_launcher_is_explicit_host_qualified_and_one_shot() {
        let source = flat_source();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        inspector.refresh(flat::Context::Ready).unwrap();
        let snapshot = inspector.shared_snapshot().unwrap();
        let owner = owner(81);
        let mut ids = LayerFocusIds::new(owner, Domain::Artwork);
        let existing = ids
            .artwork(
                stamp(owner, 1),
                surface(300.0, true, true),
                &snapshot,
                Some(property::artwork_detached("layers", &snapshot).unwrap()),
            )
            .unwrap();
        assert!(existing.mount.rename_id().is_none());
        let prepared = ids
            .artwork_with_rename(
                stamp(owner, 2),
                surface(300.0, true, true),
                &snapshot,
                Some(property::artwork_detached("layers", &snapshot).unwrap()),
                true,
            )
            .unwrap();
        let id = prepared.mount.rename_id().unwrap();
        let contribution = prepared.contribution.unwrap();
        assert!(
            contribution.controls().any(|control| control.id == id && control.enabled && control.role == Role::Button)
        );
        let action = take_action(contribution, id);
        let LayerIntent::BeginRename(open) = action.intent().unwrap() else { panic!("not a local launcher") };
        assert_eq!(open.stamp(), prepared.mount.stamp());
        assert!(prepared.mount.accepts_rename(&open));
        assert!(source.1.lock().unwrap().is_empty());
        prepared.mount.retire();
        assert!(!prepared.mount.accepts_rename(&open));

        source.0.lock().unwrap().rows[1].locked = true;
        inspector.refresh(flat::Context::Ready).unwrap();
        let locked = inspector.shared_snapshot().unwrap();
        let prep = ids
            .artwork_with_rename(
                stamp(owner, 3),
                surface(300.0, true, true),
                &locked,
                Some(property::artwork_detached("layers", &locked).unwrap()),
                true,
            )
            .unwrap();
        assert!(prep.mount.rename_id().is_none());
    }

    #[test]
    fn rename_editor_bank_commit_cancel_and_same_permit_retry_are_exclusive() {
        let owner = owner(82);
        let editor_id = FocusId { owner, control: 1 };
        let permit = EditorPermit::new(editor_id);
        let (old, contribution) = RenameMount::prepare(permit.clone(), NonZeroU64::MIN, 20).unwrap();
        assert_eq!(old.editor_id(), editor_id);
        assert!(!old.spent());
        let controls = contribution.controls().collect::<Vec<_>>();
        assert_eq!(controls.len(), 3);
        assert!(controls.iter().any(|c| c.id == editor_id && c.role == Role::TextField && c.enabled));
        // Capture both actual button actions from the same contribution.
        let mut actions = Vec::new();
        let _ = contribution.map_activation(|action| actions.push(action));
        assert_eq!(actions.len(), 2);
        let commit = actions.remove(0);
        let cancel = actions.remove(0);
        let receipt = old
            .intent(Activated { panel: Panel::Layers, stamp: old.stamp(), control: old.commit_id(), action: commit })
            .unwrap();
        assert_eq!(receipt.kind(), RenameAction::Commit);
        assert!(old.accepts(&receipt, RenameAction::Commit));
        assert!(old.spent());
        assert!(matches!(
            old.intent(Activated {
                panel: Panel::Layers,
                stamp: old.stamp(),
                control: old.cancel_id(),
                action: cancel
            }),
            Err(Error::Spent)
        ));
        assert!(old.publication_live()); // synchronous readback still uses it
        old.supersede();
        let (next, contribution) = RenameMount::prepare(permit.clone(), NonZeroU64::new(2).unwrap(), 20).unwrap();
        assert!(old.same_editor(&next) && next.permit().is_live());
        assert!(!next.spent());
        assert!(!old.publication_live() && !next.accepts(&receipt, RenameAction::Commit));
        let action = take_action(contribution, next.cancel_id());
        let cancel = next
            .intent(Activated { panel: Panel::Layers, stamp: next.stamp(), control: next.cancel_id(), action })
            .unwrap();
        assert!(next.accepts(&cancel, RenameAction::Cancel));
        assert!(next.spent());
        next.retire();
        assert!(!permit.is_live());
        assert!(matches!(RenameMount::prepare(permit, NonZeroU64::new(3).unwrap(), 20), Err(Error::Stale)));
    }

    #[test]
    fn opacity_release_requires_original_gesture_and_both_focus_owners_before_routing() {
        let source = flat_source();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let pane = owner(83);
        let mut ids = LayerFocusIds::new(pane, Domain::Artwork);
        let prepared = ids
            .artwork(
                stamp(pane, 1),
                surface(300.0, true, true),
                snap,
                Some(property::artwork_detached("layers", snap).unwrap()),
            )
            .unwrap();
        let mount = prepared.mount;
        let track = mount.opacity_id().unwrap();
        let other = prepared.contribution.unwrap().controls().find(|c| c.enabled && c.id != track).unwrap().id;
        let handle = mount.track_handle(track).unwrap();
        let bounds = property::TrackBounds { left: 10.0, top: 20.0, width: 100.0, height: 44.0 };
        assert!(!mount.owns_opacity_release(Some(track), true, bounds));
        handle.begin_opacity(bounds, 15.0, 30.0).unwrap();
        assert!(!mount.owns_opacity_release(Some(other), true, bounds));
        assert!(!mount.owns_opacity_release(Some(track), false, bounds));
        assert!(!mount.owns_opacity_release(Some(track), true, property::TrackBounds { top: 21.0, ..bounds }));
        assert!(mount.owns_opacity_release(Some(track), true, bounds));
        mount.cancel_gesture();
        assert!(!mount.owns_opacity_release(Some(track), true, bounds));
        handle.begin_opacity(bounds, 15.0, 30.0).unwrap();
        mount.retire();
        assert!(!mount.owns_opacity_release(Some(track), true, bounds));
        assert!(source.1.lock().unwrap().is_empty());
    }

    #[test]
    fn held_opacity_mouse_gesture_refuses_reveal_after_same_focus_key_without_canceling_drag() {
        use crate::focus_accessibility::{Decision, FocusModel, Key, KeyDown, Modifiers, Origin};
        let source = flat_source();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        inspector.refresh(flat::Context::Ready).unwrap();
        let snapshot = inspector.shared_snapshot().unwrap();
        let owner = owner(80);
        let mut ids = LayerFocusIds::new(owner, Domain::Artwork);
        let prepared = ids
            .artwork(
                stamp(owner, 1),
                surface(300.0, true, true),
                &snapshot,
                Some(property::artwork_detached("layers", &snapshot).unwrap()),
            )
            .unwrap();
        let mount = prepared.mount;
        let plan = mount.properties.as_ref().unwrap();
        let track = mount.opacity_id().unwrap();
        let controls = prepared.contribution.unwrap().controls().cloned().collect::<Vec<_>>();
        let mut focus = FocusModel::default();
        focus.replace_controls(1, controls).unwrap();
        let event = focus.stamp();
        let binding = BlendBinding { panel: Panel::Layers, stamp: mount.stamp(), scope: focus.scope(), event };
        let bounds = property::TrackBounds { left: 10.0, top: 20.0, width: 100.0, height: 44.0 };
        assert_eq!(focus.request_focus(event, track, Origin::Keyboard), Decision::Focus(Some(track)));
        let prior = mount.measure_request(Some(binding), event, focus.scope(), track, [4, 8]).unwrap();
        for modifiers in [Modifiers { shift: false, other: false }, Modifiers { shift: true, other: false }] {
            assert_eq!(focus.request_focus(event, track, Origin::Pointer), Decision::Focus(Some(track)));
            assert!(!focus.focus_visible(track));
            plan.handle.begin_opacity(bounds, 15.0, 30.0).unwrap();
            // Unrelated key, including modified input: the existing native
            // focus model can show keyboard focus without changing owner.
            // The actual Studio classifier has no opacity command here.
            assert_eq!(
                focus.key_down(
                    KeyDown { key: Key::Other, modifiers, held: false, composing: false, shortcut: None },
                    true
                ),
                Decision::Owner(track)
            );
            assert!(focus.focus_visible(track));
            assert_eq!(focus.focused(), Some(track));
            assert_eq!(focus.stamp(), event);
            // Blocks both a newly attempted measurement and the exact
            // previous measurement's finish recheck at unchanged identity.
            let current = mount.measure_request(Some(binding), event, focus.scope(), track, [4, 8]);
            assert!(current.is_none());
            assert_ne!(current, Some(prior));
            assert!(source.1.lock().unwrap().is_empty());
            mount.cancel_gesture();
            assert_eq!(mount.measure_request(Some(binding), event, focus.scope(), track, [4, 8]), Some(prior));
        }
        plan.handle.begin_opacity(bounds, 15.0, 30.0).unwrap();
        assert!(mount.measure_request(Some(binding), event, focus.scope(), track, [4, 8]).is_none());
        // Read-only admission did not cancel or move the user's original
        // gesture; its matching measured release still yields exactly
        // the existing sealed opacity ticket, once.
        let ticket = plan.handle.release_opacity(bounds, 30.0, 30.0).unwrap();
        let Ticket::Artwork(request) = mount.gate.finish(ticket).unwrap() else { panic!("wrong domain") };
        assert_eq!(inspector.execute(request, flat::Context::Ready), flat::Outcome::Applied);
        assert_eq!(*source.1.lock().unwrap(), [flat::CoreCall::Opacity(1, 0.2)]);
    }

    #[test]
    fn measured_property_request_keeps_exact_current_focus_and_bounds_generation_only() {
        use crate::focus_accessibility::FocusModel;
        let source = flat_source();
        source.0.lock().unwrap().modes = vec![
            flat::BlendChoice { id: 17, label: "Screen".into() },
            flat::BlendChoice { id: 3, label: "Normal".into() },
            flat::BlendChoice { id: 29, label: "Multiply".into() },
        ];
        let mut inspector = flat::Inspector::new(&source).unwrap();
        inspector.refresh(flat::Context::Ready).unwrap();
        let snapshot = inspector.shared_snapshot().unwrap();
        let owner = owner(79);
        let mut ids = LayerFocusIds::new(owner, Domain::Artwork);
        let prepared = ids
            .artwork(
                stamp(owner, 1),
                surface(300.0, true, true),
                &snapshot,
                Some(property::artwork_detached("layers", &snapshot).unwrap()),
            )
            .unwrap();
        let mount = prepared.mount;
        let plan = mount.properties.as_ref().unwrap();
        let mut focus = FocusModel::default();
        let controls = prepared.contribution.as_ref().unwrap().controls().cloned().collect::<Vec<_>>();
        focus.replace_controls(1, controls.clone()).unwrap();
        let binding =
            BlendBinding { panel: Panel::Layers, stamp: mount.stamp(), scope: focus.scope(), event: focus.stamp() };
        let track = mount.opacity_id().unwrap();
        let step = mount.id(&format!("{}-opacity-increase", plan.id)).unwrap();
        let blend = mount.id(&format!("{}-blend-29", plan.id)).unwrap();
        let disabled = mount.id(&format!("{}-blend-3", plan.id)).unwrap();
        for (id, target) in [
            (track, property::MeasureTarget::OpacityTrack),
            (step, property::MeasureTarget::OpacityStep(1)),
            (blend, property::MeasureTarget::BlendChoice { ordinal: 2, mode: 29, count: 3 }),
        ] {
            let request = mount.measure_request(Some(binding), focus.stamp(), focus.scope(), id, [4, 8]).unwrap();
            assert_eq!(request.target, target);
            assert_eq!(request.stamp(), mount.stamp());
            assert_eq!(request.event_stamp(), focus.stamp());
            assert_eq!(request.focus_id(), id);
            assert_eq!(request.layout_geometry(), [4, 8]);
        }
        assert_eq!(mount.measure_request(Some(binding), focus.stamp(), focus.scope(), disabled, [4, 8]), None);
        let unrelated = controls.iter().find(|control| control.role == Role::Toggle).unwrap().id;
        assert_eq!(mount.measure_request(Some(binding), focus.stamp(), focus.scope(), unrelated, [4, 8]), None);
        assert_eq!(mount.measure_request(None, focus.stamp(), focus.scope(), track, [4, 8]), None);
        assert_eq!(
            mount.measure_request(
                Some(BlendBinding { stamp: stamp(owner, 2), ..binding }),
                focus.stamp(),
                focus.scope(),
                track,
                [4, 8],
            ),
            None
        );
        focus.replace_controls(2, controls).unwrap();
        assert_eq!(mount.measure_request(Some(binding), focus.stamp(), focus.scope(), track, [4, 8]), None);
        let next = BlendBinding { event: focus.stamp(), ..binding };
        focus.open_modal(OwnerEpoch(NonZeroU64::new(999).unwrap()), None);
        assert_eq!(mount.measure_request(Some(next), focus.stamp(), focus.scope(), track, [4, 8]), None);
        // None of those receipts consumes the original worker ticket.
        let action = take_action(prepared.contribution.unwrap(), blend);
        let Ticket::Artwork(request) = action.activate().unwrap() else { panic!("wrong domain") };
        assert_eq!(inspector.execute(request, flat::Context::Ready), flat::Outcome::Applied);
        assert_eq!(mount.measure_target(track), None);
        assert_eq!(*source.1.lock().unwrap(), [flat::CoreCall::Blend(1, 29)]);
    }

    #[test]
    fn blend_reveal_keeps_actual_direct_ordinals_across_disabled_choices_and_binding_changes() {
        use crate::focus_accessibility::FocusModel;

        let source = flat_source();
        source.0.lock().unwrap().modes = vec![
            flat::BlendChoice { id: 17, label: "Screen".into() },
            flat::BlendChoice { id: 3, label: "Normal".into() },
            flat::BlendChoice { id: 29, label: "Multiply".into() },
        ];
        let mut inspector = flat::Inspector::new(&source).unwrap();
        inspector.refresh(flat::Context::Ready).unwrap();
        let snapshot = inspector.shared_snapshot().unwrap();
        let owner = owner(75);
        let mut ids = LayerFocusIds::new(owner, Domain::Artwork);
        let prepared = ids
            .artwork(
                stamp(owner, 1),
                surface(300.0, true, true),
                &snapshot,
                Some(property::artwork_detached("layers", &snapshot).unwrap()),
            )
            .unwrap();
        let mount = prepared.mount;
        let property = mount.properties.as_ref().unwrap();
        let blend_ids = [17, 3, 29].map(|choice| mount.id(&format!("{}-blend-{choice}", property.id)).unwrap());
        let expected = vec![Some(blend_ids[0]), None, Some(blend_ids[2])];
        assert_eq!(mount.blend_direct_children(), Some(expected.clone()));

        // Actual original contribution and pure focus model; native
        // binding validation uses the same declared IDs and boundary.
        let contribution = prepared.contribution.unwrap();
        let controls = contribution.controls().cloned().collect::<Vec<_>>();
        let mut focus = FocusModel::default();
        focus.replace_controls(1, controls.clone()).unwrap();
        let current =
            BlendBinding { panel: Panel::Layers, stamp: mount.stamp(), scope: focus.scope(), event: focus.stamp() };
        let matches = |id, enabled| {
            controls.iter().any(|control| control.id == id && control.visible && control.enabled == enabled)
        };
        assert!(matches(blend_ids[1], false)); // rendered disabled middle child
        assert_eq!(
            mount.bound_blend_children(Some(current), focus.stamp(), focus.scope(), matches),
            Some(expected.clone())
        );
        assert_eq!(mount.bound_blend_children(None, focus.stamp(), focus.scope(), matches), None);
        assert_eq!(
            mount.bound_blend_children(
                Some(BlendBinding { stamp: stamp(owner, 2), ..current }),
                focus.stamp(),
                focus.scope(),
                matches,
            ),
            None
        );
        assert_eq!(
            mount.bound_blend_children(Some(current), focus.stamp(), focus.scope(), |id, enabled| {
                id != blend_ids[1] && matches(id, enabled)
            }),
            None
        );
        focus.replace_controls(2, controls.clone()).unwrap();
        assert_eq!(mount.bound_blend_children(Some(current), focus.stamp(), focus.scope(), matches), None);
        let next = BlendBinding { event: focus.stamp(), ..current };
        assert_eq!(mount.bound_blend_children(Some(next), focus.stamp(), focus.scope(), matches), Some(expected));
        focus.open_modal(OwnerEpoch(NonZeroU64::new(999).unwrap()), None);
        assert_eq!(mount.bound_blend_children(Some(next), focus.stamp(), focus.scope(), matches), None);

        // Reveal qualification was read-only: the original enabled
        // choice's one-shot ticket remains the same and unspent.
        let action = take_action(contribution, blend_ids[2]);
        let Ticket::Artwork(request) = action.activate().unwrap() else { panic!("wrong domain") };
        assert_eq!(inspector.execute(request, flat::Context::Ready), flat::Outcome::Applied);
        assert_eq!(*source.1.lock().unwrap(), [flat::CoreCall::Blend(1, 29)]);
        assert_eq!(mount.blend_direct_children(), None); // spent
    }

    #[test]
    fn blend_reveal_is_absent_for_compact_hidden_narrow_and_replaced_mounts() {
        let source = flat_source();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        inspector.refresh(flat::Context::Ready).unwrap();
        let snapshot = inspector.shared_snapshot().unwrap();
        let owner_id = owner(76);
        let mut ids = LayerFocusIds::new(owner_id, Domain::Artwork);
        let build = |ids: &mut LayerFocusIds, owner, publication, width, visible, expanded| {
            ids.artwork(
                stamp(owner, publication),
                surface(width, visible, expanded),
                &snapshot,
                Some(property::artwork_detached("layers", &snapshot).unwrap()),
            )
            .unwrap()
            .mount
        };
        let first = build(&mut ids, owner_id, 1, 300.0, true, true);
        assert!(first.blend_direct_children().is_some());
        let compact = build(&mut ids, owner_id, 2, 190.0, true, false);
        assert_eq!(first.blend_direct_children(), None);
        assert_eq!(compact.blend_direct_children(), None);
        let hidden = build(&mut ids, owner_id, 3, 300.0, false, true);
        assert_eq!(hidden.blend_direct_children(), None);
        assert!(matches!(
            ids.artwork(stamp(owner_id, 4), surface(300.0, true, true), &snapshot, None),
            Err(Error::Stale)
        ));
        let narrow_id = owner(77);
        let mut narrow_ids = LayerFocusIds::new(narrow_id, Domain::Artwork);
        let narrow = build(&mut narrow_ids, narrow_id, 1, 40.0, true, true);
        assert_eq!(narrow.blend_direct_children(), None);
        let next_id = owner(78);
        let mut next_ids = LayerFocusIds::new(next_id, Domain::Artwork);
        let next = build(&mut next_ids, next_id, 1, 300.0, true, true);
        assert!(next.blend_direct_children().is_some());
        next.retire();
        assert_eq!(next.blend_direct_children(), None);
        assert!(source.1.lock().unwrap().is_empty());
    }

    #[test]
    fn collapsed_and_expanded_blend_are_mutually_exclusive_exact_focus_routes() {
        let source = flat_source();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        inspector.refresh(flat::Context::Ready).unwrap();
        let snapshot = inspector.shared_snapshot().unwrap();
        let owner = owner(73);
        let mut ids = LayerFocusIds::new(owner, Domain::Artwork);
        let current = snapshot.rows().find(|row| row.data.current).unwrap().key;
        let collapsed = ids
            .artwork(
                stamp(owner, 1),
                surface(300.0, true, false),
                &snapshot,
                Some(property::artwork_detached("layers", &snapshot).unwrap()),
            )
            .unwrap();
        let next = find(&collapsed.mount.rows.blocks, &current.element_id(), "-blend-next").unwrap();
        let next_id = collapsed.mount.id(&next.id).unwrap();
        assert!(collapsed.contribution.as_ref().unwrap().controls().any(|c| c.id == next_id && c.enabled));
        let old_handle = collapsed.mount.track_handle(collapsed.mount.opacity_id().unwrap()).unwrap().clone();
        // The row's original blend route and local opacity composite share
        // the exact same gate. A second purported activation must refuse.
        let row = LayerActivation {
            action: Action::Ticket(Ticket::Artwork(snapshot.row_request(current, flat::RowAction::Blend(17)).unwrap())),
            gate: Rc::clone(&collapsed.mount.gate),
        };
        let stale_opacity =
            LayerActivation { action: Action::Step(old_handle, 1), gate: Rc::clone(&collapsed.mount.gate) };
        let Ticket::Artwork(request) = row.activate().unwrap() else { panic!("wrong domain") };
        assert_eq!(inspector.execute(request, flat::Context::Ready), flat::Outcome::Applied);
        assert!(matches!(stale_opacity.activate(), Err(Error::Spent)));
        assert_eq!(*source.1.lock().unwrap(), vec![flat::CoreCall::Blend(1, 17)]);

        inspector.refresh(flat::Context::Ready).unwrap();
        let fresh = inspector.shared_snapshot().unwrap();
        let expanded = ids
            .artwork(
                stamp(owner, 2),
                surface(300.0, true, true),
                &fresh,
                Some(property::artwork_detached("layers", &fresh).unwrap()),
            )
            .unwrap();
        assert!(!expanded.mount.elements.keys().any(|k| k.ends_with("-blend-prev") || k.ends_with("-blend-next")));
        let props = expanded.mount.properties.as_ref().unwrap();
        let id = expanded.mount.id(&format!("{}-blend-17", props.id)).unwrap();
        assert!(expanded.contribution.as_ref().unwrap().controls().any(|c| c.id == id && c.enabled));
        assert!(!collapsed.mount.publication_live());
    }

    #[test]
    fn one_publication_cannot_activate_two_original_layer_tickets() {
        let source = flat_source();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        inspector.refresh(flat::Context::Ready).unwrap();
        let snapshot = inspector.shared_snapshot().unwrap();
        let owner = owner(71);
        let mut ids = LayerFocusIds::new(owner, Domain::Artwork);
        let prep = ids
            .artwork(
                stamp(owner, 1),
                surface(300.0, true, true),
                &snapshot,
                Some(property::artwork_detached("layers", &snapshot).unwrap()),
            )
            .unwrap();
        // These are the same exact bank values as the central contribution;
        // real Frame redemption is separately exercised by its own tests.
        let current = snapshot.rows().find(|r| r.data.current).unwrap().key;
        let original = snapshot.row_request(current, flat::RowAction::Opacity(0.37)).unwrap();
        let extra = snapshot.panel_request(flat::PanelAction::AddPaint).unwrap();
        let activation =
            LayerActivation { action: Action::Ticket(Ticket::Artwork(original)), gate: Rc::clone(&prep.mount.gate) };
        let duplicate =
            LayerActivation { action: Action::Ticket(Ticket::Artwork(extra)), gate: Rc::clone(&prep.mount.gate) };
        assert!(prep.mount.publication_live());
        let Ticket::Artwork(request) = activation.activate().unwrap() else { panic!("wrong domain") };
        // A spent-but-not-retired publication may still hand its original
        // ticket to the actual controller. Only externally retired is stale.
        assert!(prep.mount.publication_live());
        assert_eq!(inspector.execute(request, flat::Context::Ready), flat::Outcome::Applied);
        assert!(matches!(duplicate.activate(), Err(Error::Spent)));
        assert_eq!(*source.1.lock().unwrap(), vec![flat::CoreCall::Opacity(1, 0.37)]);
        assert!(matches!(prep.mount.track_handle(prep.mount.opacity_id().unwrap()), Err(Error::Spent)));
        assert!(matches!(ids.artwork(stamp(owner, 1), surface(300.0, true, true), &snapshot, None), Err(Error::Stale)));
        prep.mount.retire();
        assert!(!prep.mount.publication_live());
    }

    #[test]
    fn original_property_step_and_row_selection_share_one_gate() {
        let source = flat_source();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        inspector.refresh(flat::Context::Ready).unwrap();
        let snapshot = inspector.shared_snapshot().unwrap();
        let panel_owner = owner(75);
        let mut ids = LayerFocusIds::new(panel_owner, Domain::Artwork);
        let prep = ids
            .artwork(
                stamp(panel_owner, 1),
                surface(300.0, true, true),
                &snapshot,
                Some(property::artwork_detached("layers", &snapshot).unwrap()),
            )
            .unwrap();
        let on_track = prep.mount.track_handle(prep.mount.opacity_id().unwrap()).unwrap().clone();
        let step = LayerActivation { action: Action::Step(on_track, 1), gate: Rc::clone(&prep.mount.gate) };
        let other = snapshot.rows().find(|r| r.key.layer() == 2).unwrap().key;
        let row = LayerActivation {
            action: Action::Ticket(Ticket::Artwork(snapshot.row_request(other, flat::RowAction::Select).unwrap())),
            gate: Rc::clone(&prep.mount.gate),
        };
        let Ticket::Artwork(request) = step.activate().unwrap() else { panic!("wrong domain") };
        assert_eq!(inspector.execute(request, flat::Context::Ready), flat::Outcome::Applied);
        assert!(matches!(row.activate(), Err(Error::Spent)));
        assert_eq!(*source.1.lock().unwrap(), vec![flat::CoreCall::Opacity(1, 0.76)]);
    }

    #[test]
    fn old_property_selection_cannot_mount_against_new_worker_snapshot() {
        let source = flat_source();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        inspector.refresh(flat::Context::Ready).unwrap();
        let before = inspector.shared_snapshot().unwrap();
        let stale = property::artwork_detached("layers", &before).unwrap();
        {
            let mut state = source.0.lock().unwrap();
            state.rows[0].current = true;
            state.rows[1].current = false;
        }
        inspector.refresh(flat::Context::Ready).unwrap();
        let after = inspector.shared_snapshot().unwrap();
        let owner = owner(72);
        let mut ids = LayerFocusIds::new(owner, Domain::Artwork);
        assert!(matches!(
            ids.artwork(stamp(owner, 1), surface(300.0, true, true), &after, Some(stale)),
            Err(Error::Stale)
        ));
        assert!(source.1.lock().unwrap().is_empty());
    }

    struct Model(Mutex<model::ReadModel>);
    impl model::ModelSource for Model {
        fn read_model(&self) -> Result<model::ReadModel, model::Refusal> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn apply_model(&self, _: model::ModelCall) -> Result<(), model::Refusal> {
            panic!("model focus witness never applies core work")
        }
    }
    #[test]
    fn role_and_material_identity_cannot_alias_flat_or_another_channel() {
        let source = Arc::new(Model(Mutex::new(model::ReadModel {
            revision: 1,
            scope: model::Scope { part: 0, channel: model::Channel::Color },
            parts: vec![model::Part { name: "Same".into(), hidden: false, locked: false }],
            meshes: vec![model::Mesh { name: "Same".into(), part: 0, hidden: false, locked: false }],
            active_meshes: vec![0],
            layers: vec![row(1, true)],
            blends: modes(),
            solo: None,
            tile_chosen: false,
            flat: false,
            placing: false,
            can_add: true,
            can_undo: true,
            can_redo: false,
        })));
        let mut inspector = model::Inspector::new(&source).unwrap();
        inspector.refresh(flat::Context::Ready).unwrap();
        let before = inspector.snapshot().unwrap();
        let owner = owner(73);
        let mut ids = LayerFocusIds::new(owner, Domain::Material);
        let prep = ids.material(stamp(owner, 1), surface(300.0, true, true), before, true).unwrap();
        let color = prep.mount.opacity_id().unwrap();
        source.0.lock().unwrap().scope.channel = model::Channel::Roughness;
        inspector.refresh(flat::Context::Ready).unwrap();
        let after = inspector.snapshot().unwrap();
        assert!(matches!(
            ids.material(stamp(owner, 2), surface(300.0, true, true), after, true),
            Err(Error::ForeignDomain)
        ));
        let next_owner = super::tests::owner(74);
        let mut remounted = LayerFocusIds::new(next_owner, Domain::Material);
        let next = remounted.material(stamp(next_owner, 1), surface(300.0, true, true), after, true).unwrap();
        assert_ne!(color, next.mount.opacity_id().unwrap());
        assert!(matches!(prep.mount.track_handle(color), Err(Error::Stale)));
        let mut wrong = LayerFocusIds::new(owner, Domain::Artwork);
        assert!(matches!(
            wrong.material(stamp(owner, 1), surface(300.0, true, true), after, true),
            Err(Error::ForeignDomain)
        ));
    }
}
