//! Read-only layer inspector projection and session-bound requests.
//!
//! The host must serialize this with all core input and actions. A GPUI view
//! renders a snapshot; it never owns a second mutable document or history.

use std::{
    collections::{HashMap, HashSet},
    marker::PhantomData,
    rc::Rc,
    sync::{
        Arc, Weak,
        atomic::{AtomicU64, Ordering},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Paint,
    Group,
    Mask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RowKey {
    panel: u64,
    layer: u64,
}

impl RowKey {
    pub fn layer(self) -> u64 {
        self.layer
    }

    /// GPUI element identity, independent of name, row index and view epoch.
    pub fn element_id(self) -> String {
        format!("layers-{}-{}", self.panel, self.layer)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotKey {
    panel: u64,
    epoch: u64,
}

/// The real core's display metadata, not an editable row or a pixel cache.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerRow {
    pub id: u64,
    pub name: String,
    pub kind: Kind,
    pub parent: Option<u64>,
    pub depth: u32,
    pub collapsed: bool,
    pub current: bool,
    pub picked: bool,
    pub visible: bool,
    pub soloed_out: bool,
    pub locked: bool,
    pub opacity: f32,
    pub blend: u32,
    pub alpha_lock: bool,
    pub clipped: bool,
    pub can_clip: bool,
    pub reference: bool,
    pub assisted: bool,
    pub private: bool,
    pub text: bool,
    pub plugin_kind: Option<String>,
    pub filter: Option<String>,
    pub label: Option<u32>,
}

impl LayerRow {
    /// Stored paint-layer content flags are not a priority list. A row
    /// reporting multiple data owners gets one explicit ambiguous label;
    /// this method never changes the layer or its existing admission.
    pub(crate) fn has_mixed_content(&self) -> bool {
        self.kind == Kind::Paint
            && u8::from(self.text) + u8::from(self.plugin_kind.is_some()) + u8::from(self.filter.is_some()) > 1
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlendChoice {
    pub id: u32,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReadState {
    pub revision: u64,
    pub model: bool,
    pub rows: Vec<LayerRow>,
    pub modes: Vec<BlendChoice>,
    pub solo: Option<u64>,
    pub background_visible: bool,
    pub can_add: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// Host has confirmed the active 2D document and no conflicting input,
    /// live slider, modal editor, pending action, or transition.
    Ready,
    Busy,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostRoute {
    History,
    DragReorder,
    DeleteOrClear,
    Duplicate,
    MergeOrFlatten,
    Share,
    ContentsSelection,
    Clipboard,
    PaintOperations,
    Text,
    Filter,
    Plugin,
    Model,
    LivePreview,
    BackgroundColour,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disabled {
    Busy,
    ModelRequiresScope,
    Stale,
    Missing,
    HiddenByGroup,
    InvalidTree,
    InvalidValue,
    WrongKind,
    Locked,
    AlreadyCurrent,
    NoPicks,
    AllSelected,
    Capacity,
    MaskExists,
    CoreMenu,
    NoHistory,
    HostRequired(HostRoute),
    CoreRefused,
    Exhausted,
}

/// Discrete one-sibling movement in the actual top-first 2D stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiblingDirection {
    Up,
    Down,
}

impl SiblingDirection {
    fn neighbor(self, index: usize) -> Option<usize> {
        match self {
            Self::Up => index.checked_sub(1),
            Self::Down => index.checked_add(1),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowAction {
    Select,
    Pick,
    TapVisibility,
    HoldVisibility,
    Fold(bool),
    Rename(String),
    Opacity(f32),
    Blend(u32),
    ToggleLock,
    AddMask,
    Ungroup,
    AlphaLock,
    ClippingMask,
    Reference,
    /// Only a qualified ordinary adjacent sibling; the destination is the
    /// original inspector's sealed RowKey, not a current numeric row index.
    MoveSibling {
        target: RowKey,
        direction: SiblingDirection,
    },
    Host(HostRoute),
}

#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    AddPaint,
    PickAll,
    GroupPicked,
    BackgroundVisibility,
    Undo,
    Redo,
    Host(HostRoute),
}

#[derive(Clone, Debug, PartialEq)]
enum Intent {
    Row(RowKey, RowAction),
    Panel(PanelAction),
}

/// An unsubmitted edit. Dropping/cancelling this value changes nothing in core.
/// The snapshot key is deliberately sealed; draft fields cannot be used to
/// retarget a row or attach an old control to a new session.
pub struct Request {
    key: SnapshotKey,
    intent: Intent,
}

impl Request {
    pub fn cancel(self) -> Outcome {
        Outcome::Cancelled
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Applied,
    Refused(Disabled),
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parent {
    Root,
    Group(RowKey),
    MaskOwner(RowKey),
}

/// GPUI can use key for stable row/control identities and parent/level for
/// semantic grouping. The visual order is the core's stack order, not an
/// alphabetically sorted or recursively reconstructed list.
pub struct RowPresentation<'a> {
    pub key: RowKey,
    pub parent: Parent,
    pub level: u32,
    pub expanded: Option<bool>,
    pub checked: bool,
    pub selected: bool,
    pub data: &'a LayerRow,
    pub blend_label: Option<&'a str>,
    pub label: String,
}

pub struct Snapshot {
    key: SnapshotKey,
    state: ReadState,
    context: Context,
    indices: HashMap<u64, usize>,
    hidden: HashSet<u64>,
    masked: HashSet<u64>,
    current_index: Option<usize>,
}

impl Snapshot {
    fn new(key: SnapshotKey, state: ReadState, context: Context) -> Result<Self, Disabled> {
        let mut indices = HashMap::with_capacity(state.rows.len());
        let mut masked = HashSet::new();
        let mut hidden = HashSet::new();
        let mut current_index = None;
        if state.model {
            return Ok(Self { key, state, context, indices, hidden, masked, current_index });
        }
        let mut groups = Vec::<u64>::new();
        let mut closed_ancestor = Vec::<bool>::new();
        let mut current = 0;
        for (at, row) in state.rows.iter().enumerate() {
            if row.id == 0 || indices.insert(row.id, at).is_some() || !row.opacity.is_finite() {
                return Err(Disabled::InvalidTree);
            }
            current += usize::from(row.current);
            if row.current {
                current_index = Some(at);
            }
            if row.current && row.picked {
                // Core's picked set excludes the current layer.
                return Err(Disabled::InvalidTree);
            }
            let depth = usize::try_from(row.depth).map_err(|_| Disabled::InvalidTree)?;
            if depth > groups.len() {
                return Err(Disabled::InvalidTree);
            }
            groups.truncate(depth);
            closed_ancestor.truncate(depth);
            let inside_closed = closed_ancestor.last().copied().unwrap_or(false);
            let group = groups.last().copied();
            if row.kind == Kind::Mask {
                let owner = state.rows.get(at + 1).ok_or(Disabled::InvalidTree)?;
                // A mask immediately precedes its actual paint owner in
                // top-first order. Its depth is the owner's GROUP depth.
                if owner.kind != Kind::Paint
                    || row.parent != Some(owner.id)
                    || owner.parent != group
                    || owner.depth != row.depth
                    || !masked.insert(owner.id)
                {
                    return Err(Disabled::InvalidTree);
                }
            } else if row.parent != group {
                return Err(Disabled::InvalidTree);
            }
            if inside_closed {
                hidden.insert(row.id);
            }
            if row.kind == Kind::Group {
                groups.push(row.id);
                closed_ancestor.push(inside_closed || row.collapsed);
            }
        }
        if current != 1 || state.solo.is_some_and(|id| !indices.contains_key(&id)) {
            return Err(Disabled::InvalidTree);
        }
        Ok(Self { key, state, context, indices, hidden, masked, current_index })
    }

    pub fn key(&self) -> SnapshotKey {
        self.key
    }

    pub fn model_unsupported(&self) -> bool {
        self.state.model
    }

    pub fn revision(&self) -> u64 {
        self.state.revision
    }

    pub fn blend_choices(&self) -> &[BlendChoice] {
        &self.state.modes
    }

    pub fn background_visible(&self) -> bool {
        self.state.background_visible
    }

    /// Current property owner from the already validated immutable
    /// stack, without formatting every preceding row's presentation.
    /// Like rows(), a collapsed ancestor or flat-in-model view exposes
    /// no current row; never retarget to a different visible layer.
    pub(crate) fn current_visible_row(&self) -> Option<(RowKey, &LayerRow)> {
        let row = self.state.rows.get(self.current_index?)?;
        (!self.state.model && row.current && !self.hidden.contains(&row.id))
            .then_some((RowKey { panel: self.key.panel, layer: row.id }, row))
    }

    pub fn rows(&self) -> impl Iterator<Item = RowPresentation<'_>> {
        self.state.rows.iter().filter(move |row| !self.state.model && !self.hidden.contains(&row.id)).map(|row| {
            let key = |layer| RowKey { panel: self.key.panel, layer };
            let parent = match (row.kind, row.parent) {
                (Kind::Mask, Some(id)) => Parent::MaskOwner(key(id)),
                (_, Some(id)) => Parent::Group(key(id)),
                _ => Parent::Root,
            };
            let level = row.depth.saturating_add(u32::from(row.kind == Kind::Mask));
            let blend_label = self.state.modes.iter().find(|m| m.id == row.blend).map(|m| m.label.as_str());
            let kind = match row.kind {
                Kind::Group => "Group",
                Kind::Mask => "Mask",
                Kind::Paint if row.has_mixed_content() => "Mixed content layer",
                Kind::Paint if row.text => "Text layer",
                Kind::Paint if row.filter.is_some() => "Filter layer",
                Kind::Paint if row.plugin_kind.is_some() => "Plugin layer",
                Kind::Paint => "Paint layer",
            };
            let checked = row.visible && !row.soloed_out;
            let mut label = format!("{}, {}, level {}", row.name, kind, level.saturating_add(1),);
            if let Some(parent_id) =
                row.parent.and_then(|id| self.indices.get(&id)).and_then(|&at| self.state.rows.get(at))
            {
                label.push_str(if row.kind == Kind::Mask { ", mask of " } else { ", in group " });
                label.push_str(&parent_id.name);
            }
            for (when, text) in [
                (row.current, ", current"),
                (row.picked, ", picked"),
                (row.locked, ", locked"),
                (row.visible, ", visibility set on"),
                (!row.visible, ", visibility set off"),
                (row.soloed_out, ", excluded by solo"),
                (self.state.solo == Some(row.id), ", solo"),
                (row.kind == Kind::Group && row.collapsed, ", collapsed"),
                (row.kind == Kind::Group && !row.collapsed, ", expanded"),
                (row.private, ", private"),
                (row.clipped, ", clipping mask"),
                (row.alpha_lock, ", alpha locked"),
                (row.reference, ", reference"),
                (row.assisted, ", drawing assisted"),
            ] {
                if when {
                    label.push_str(text);
                }
            }
            if row.kind != Kind::Mask {
                label.push_str(&format!(", opacity {:.0}%", row.opacity * 100.0));
                label.push_str(", blend ");
                label.push_str(blend_label.unwrap_or("unknown"));
            }
            RowPresentation {
                key: key(row.id),
                parent,
                level,
                expanded: (row.kind == Kind::Group).then_some(!row.collapsed),
                checked,
                selected: row.current || row.picked,
                data: row,
                blend_label,
                label,
            }
        })
    }

    fn base(&self) -> Result<(), Disabled> {
        if self.context != Context::Ready {
            return Err(Disabled::Busy);
        }
        if self.state.model {
            return Err(Disabled::ModelRequiresScope);
        }
        Ok(())
    }

    fn row(&self, key: RowKey) -> Result<&LayerRow, Disabled> {
        self.base()?;
        if key.panel != self.key.panel {
            return Err(Disabled::Stale);
        }
        let row = self.indices.get(&key.layer).and_then(|&at| self.state.rows.get(at)).ok_or(Disabled::Missing)?;
        if self.hidden.contains(&key.layer) {
            return Err(Disabled::HiddenByGroup);
        }
        Ok(row)
    }

    /// Derive an exact one-sibling request from the immutable original
    /// stack, for a discrete button or keyboard alternative. No row drag,
    /// grouping, reparenting, or automatic move across an unsupported unit.
    pub fn sibling_move_request(&self, key: RowKey, direction: SiblingDirection) -> Result<Request, Disabled> {
        self.row(key)?;
        let at = *self.indices.get(&key.layer).ok_or(Disabled::Missing)?;
        let target = direction.neighbor(at).and_then(|next| self.state.rows.get(next)).ok_or(Disabled::InvalidValue)?;
        self.row_request(
            key,
            RowAction::MoveSibling { target: RowKey { panel: self.key.panel, layer: target.id }, direction },
        )
    }

    /// The same predicate gates displayed controls and issued requests.
    /// The actual core still owns all final admission and history.
    pub fn row_enabled(&self, key: RowKey, action: &RowAction) -> Result<(), Disabled> {
        let row = self.row(key)?;
        let paint = row.kind == Kind::Paint;
        match action {
            RowAction::Select | RowAction::TapVisibility | RowAction::HoldVisibility | RowAction::ToggleLock => (),
            RowAction::Pick if row.current => return Err(Disabled::AlreadyCurrent),
            RowAction::Pick => (),
            RowAction::Fold(_) if row.kind != Kind::Group => return Err(Disabled::WrongKind),
            RowAction::Fold(_) => (),
            RowAction::Rename(_) | RowAction::Ungroup if row.locked => return Err(Disabled::Locked),
            RowAction::Rename(name) if name.trim().is_empty() => return Err(Disabled::InvalidValue),
            RowAction::Rename(_) => (),
            RowAction::Ungroup if row.kind != Kind::Group => return Err(Disabled::WrongKind),
            RowAction::Ungroup => (),
            RowAction::Opacity(_) | RowAction::Blend(_) if row.kind == Kind::Mask => return Err(Disabled::WrongKind),
            RowAction::Opacity(value) if !value.is_finite() || !(0.0..=1.0).contains(value) => {
                return Err(Disabled::InvalidValue);
            }
            RowAction::Opacity(_) => (),
            RowAction::Blend(mode) if !self.state.modes.iter().any(|m| m.id == *mode) => {
                return Err(Disabled::InvalidValue);
            }
            RowAction::Blend(_) => (),
            RowAction::AddMask if !paint => return Err(Disabled::WrongKind),
            RowAction::AddMask if self.masked.contains(&row.id) => return Err(Disabled::MaskExists),
            RowAction::AddMask if !self.state.can_add => return Err(Disabled::Capacity),
            RowAction::AddMask => (),
            RowAction::AlphaLock if row.locked => return Err(Disabled::Locked),
            RowAction::AlphaLock if !paint || row.text || row.plugin_kind.is_some() || row.filter.is_some() => {
                return Err(Disabled::WrongKind);
            }
            RowAction::AlphaLock => (),
            RowAction::ClippingMask if !paint || !row.can_clip => return Err(Disabled::WrongKind),
            RowAction::ClippingMask => (),
            RowAction::Reference if !paint || row.filter.is_some() => return Err(Disabled::WrongKind),
            RowAction::Reference => (),
            RowAction::MoveSibling { target, direction } => {
                self.row(*target)?;
                check_sibling_move(&self.state, key.layer, target.layer, *direction)?;
            }
            RowAction::Host(route) => return Err(Disabled::HostRequired(*route)),
        }
        Ok(())
    }

    pub fn panel_enabled(&self, action: &PanelAction) -> Result<(), Disabled> {
        self.base()?;
        match action {
            PanelAction::AddPaint if !self.state.can_add => Err(Disabled::Capacity),
            // Match CanvasSession::pick_all_layers, including collapsed descendants, groups and masks.
            PanelAction::PickAll if self.state.rows.iter().all(|r| r.current || r.picked) => Err(Disabled::AllSelected),
            PanelAction::GroupPicked if !self.state.rows.iter().any(|r| r.picked) => Err(Disabled::NoPicks),
            PanelAction::Undo if !self.state.can_undo => Err(Disabled::NoHistory),
            PanelAction::Redo if !self.state.can_redo => Err(Disabled::NoHistory),
            PanelAction::Undo | PanelAction::Redo => Err(Disabled::HostRequired(HostRoute::History)),
            PanelAction::Host(route) => Err(Disabled::HostRequired(*route)),
            _ => Ok(()),
        }
    }

    pub fn row_request(&self, key: RowKey, action: RowAction) -> Result<Request, Disabled> {
        self.row_enabled(key, &action)?;
        Ok(Request { key: self.key, intent: Intent::Row(key, action) })
    }

    pub fn panel_request(&self, action: PanelAction) -> Result<Request, Disabled> {
        self.panel_enabled(&action)?;
        Ok(Request { key: self.key, intent: Intent::Panel(action) })
    }
}

// Deliberately narrower than CanvasSession::drop_row. The shipping core's
// moving unit may contain a mask, group or all picked roots. Until the actual
// drag/structural host owns that whole unit, only two immediate ordinary
// paint siblings are qualified. The raw adapter repeats this same predicate.
fn check_sibling_move(
    state: &ReadState,
    source: u64,
    target: u64,
    direction: SiblingDirection,
) -> Result<(), Disabled> {
    const STRUCTURAL: Disabled = Disabled::HostRequired(HostRoute::DragReorder);
    if state.model {
        return Err(Disabled::ModelRequiresScope);
    }
    let (source_at, from) = state.rows.iter().enumerate().find(|(_, row)| row.id == source).ok_or(Disabled::Missing)?;
    let (target_at, to) = state.rows.iter().enumerate().find(|(_, row)| row.id == target).ok_or(Disabled::Missing)?;
    if source == target || direction.neighbor(target_at) == Some(source_at) {
        // Self or already on that side of the named adjacent row.
        return Err(Disabled::InvalidValue);
    }
    if from.kind != Kind::Paint || to.kind != Kind::Paint {
        return Err(Disabled::WrongKind);
    }
    if from.locked || to.locked {
        return Err(Disabled::Locked);
    }
    if direction.neighbor(source_at) != Some(target_at)
        || from.parent != to.parent
        || from.depth != to.depth
        || state.rows.iter().any(|row| row.picked)
        || state
            .rows
            .iter()
            .any(|row| row.kind == Kind::Mask && matches!(row.parent, Some(id) if id == source || id == target))
        || state.rows.iter().any(|row| row.parent == from.parent && row.clipped)
    {
        return Err(STRUCTURAL);
    }
    let ordinary = |row: &LayerRow| {
        row.kind == Kind::Paint && !row.private && !row.text && row.plugin_kind.is_none() && row.filter.is_none()
    };
    if !ordinary(from) || !ordinary(to) {
        return Err(STRUCTURAL);
    }
    // Hidden/collapsed/private/locked ancestors, or a hidden current
    // selection, cannot be turned into structurally meaningful movement.
    let visible_scope = |row: &LayerRow| -> Result<(), Disabled> {
        if !row.visible || row.soloed_out || row.private {
            return Err(STRUCTURAL);
        }
        let mut parent = row.parent;
        for _ in 0..=state.rows.len() {
            let Some(id) = parent else { return Ok(()) };
            let group = state.rows.iter().find(|row| row.id == id).ok_or(Disabled::InvalidTree)?;
            if group.kind != Kind::Group {
                return Err(Disabled::InvalidTree);
            }
            if group.collapsed {
                return Err(Disabled::HiddenByGroup);
            }
            if group.locked {
                return Err(Disabled::Locked);
            }
            if !group.visible || group.soloed_out || group.private {
                return Err(STRUCTURAL);
            }
            parent = group.parent;
        }
        Err(Disabled::InvalidTree)
    };
    let mut current = state.rows.iter().filter(|row| row.current);
    let selected = current.next().ok_or(Disabled::InvalidTree)?;
    if current.next().is_some() {
        return Err(Disabled::InvalidTree);
    }
    if selected.kind != Kind::Paint {
        return Err(STRUCTURAL);
    }
    visible_scope(selected)?;
    visible_scope(from)?;
    visible_scope(to)?;
    Ok(())
}

/// Exact supported mutations. No 'success' fallback, host route or historical
/// store exists in this interface. Production implementation below dispatches
/// to the shipping core APIs; tests record calls rather than simulate painting.
#[derive(Clone, Debug, PartialEq)]
pub enum CoreCall {
    Select(u64),
    Pick(u64),
    TapVisibility(u64),
    HoldVisibility(u64),
    Fold(u64, bool),
    Rename(u64, String),
    Opacity(u64, f32),
    Blend(u64, u32),
    Lock(u64, bool),
    AddMask(u64),
    Ungroup(u64),
    AlphaLock(u64, bool),
    Clip(u64, bool),
    Reference(u64, bool),
    MoveSibling(u64, u64, SiblingDirection),
    AddPaint,
    PickAll,
    GroupPicked,
    BackgroundVisibility(bool),
}

pub trait LayerSource {
    /// Must sample the owning actual session; no mutable frontend row state.
    fn read_layers(&self) -> Result<ReadState, Disabled>;
    fn apply(&self, call: CoreCall) -> Result<(), Disabled>;
}

static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);

/// Weak session binding plus a non-reusable presentation epoch. Only the
/// serialized application owner may construct/use this; UI events carry
/// requests, not a session Arc.
pub struct Inspector<S: LayerSource> {
    source: Weak<S>,
    owner: u64,
    epoch: u64,
    snapshot: Option<Arc<Snapshot>>,
    _thread_affinity: PhantomData<Rc<()>>,
}

impl<S: LayerSource> Inspector<S> {
    pub fn new(source: &Arc<S>) -> Result<Self, Disabled> {
        let owner = loop {
            let current = NEXT_OWNER.load(Ordering::Relaxed);
            let next = current.checked_add(1).ok_or(Disabled::Exhausted)?;
            if NEXT_OWNER.compare_exchange_weak(current, next, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                break current;
            }
        };
        Ok(Self { source: Arc::downgrade(source), owner, epoch: 0, snapshot: None, _thread_affinity: PhantomData })
    }

    /// Call before any outside document/history action or owner transition,
    /// including ones that do not change the core's layer revision.
    pub fn invalidate(&mut self) {
        self.snapshot = None;
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_deref()
    }

    /// Immutable presentation only. The source and its mutation authority
    /// stay inside this thread-affine Inspector.
    pub fn shared_snapshot(&self) -> Option<Arc<Snapshot>> {
        self.snapshot.clone()
    }

    /// Even on a failed read, an obsolete snapshot is not left actionable.
    pub fn refresh(&mut self, context: Context) -> Result<&Snapshot, Disabled> {
        let result = self.source.upgrade().ok_or(Disabled::Stale).and_then(|source| source.read_layers());
        let state = match result {
            Ok(state) => state,
            Err(error) => {
                self.invalidate();
                return Err(error);
            }
        };
        let unchanged = self.snapshot.as_ref().is_some_and(|snap| snap.state == state && snap.context == context);
        if !unchanged {
            self.invalidate();
            self.epoch = self.epoch.checked_add(1).ok_or(Disabled::Exhausted)?;
            self.snapshot =
                Some(Arc::new(Snapshot::new(SnapshotKey { panel: self.owner, epoch: self.epoch }, state, context)?));
        }
        self.snapshot.as_deref().ok_or(Disabled::Stale)
    }

    pub fn execute(&mut self, request: Request, context: Context) -> Outcome {
        let result = self.execute_inner(request, context);
        result.map_or_else(Outcome::Refused, |_| Outcome::Applied)
    }

    fn execute_inner(&mut self, request: Request, context: Context) -> Result<(), Disabled> {
        if context != Context::Ready {
            self.invalidate();
            return Err(Disabled::Busy);
        }
        let Some(source) = self.source.upgrade() else {
            self.invalidate();
            return Err(Disabled::Stale);
        };
        let snapshot = self.snapshot.as_ref().filter(|snap| snap.key == request.key).ok_or(Disabled::Stale)?;
        let call = match request.intent {
            Intent::Row(key, action) => {
                snapshot.row_enabled(key, &action)?;
                let row = snapshot.row(key)?;
                let id = row.id;
                match action {
                    RowAction::Select => CoreCall::Select(id),
                    RowAction::Pick => CoreCall::Pick(id),
                    RowAction::TapVisibility => CoreCall::TapVisibility(id),
                    RowAction::HoldVisibility => CoreCall::HoldVisibility(id),
                    RowAction::Fold(closed) => CoreCall::Fold(id, closed),
                    RowAction::Rename(name) => CoreCall::Rename(id, name),
                    RowAction::Opacity(value) => CoreCall::Opacity(id, value),
                    RowAction::Blend(mode) => CoreCall::Blend(id, mode),
                    RowAction::ToggleLock => CoreCall::Lock(id, !row.locked),
                    RowAction::AddMask => CoreCall::AddMask(id),
                    RowAction::Ungroup => CoreCall::Ungroup(id),
                    RowAction::AlphaLock => CoreCall::AlphaLock(id, !row.alpha_lock),
                    RowAction::ClippingMask => CoreCall::Clip(id, !row.clipped),
                    RowAction::Reference => CoreCall::Reference(id, !row.reference),
                    RowAction::MoveSibling { target, direction } => CoreCall::MoveSibling(id, target.layer, direction),
                    RowAction::Host(route) => return Err(Disabled::HostRequired(route)),
                }
            }
            Intent::Panel(action) => {
                snapshot.panel_enabled(&action)?;
                match action {
                    PanelAction::AddPaint => CoreCall::AddPaint,
                    PanelAction::PickAll => CoreCall::PickAll,
                    PanelAction::GroupPicked => CoreCall::GroupPicked,
                    PanelAction::BackgroundVisibility => {
                        CoreCall::BackgroundVisibility(!snapshot.state.background_visible)
                    }
                    PanelAction::Undo | PanelAction::Redo => return Err(Disabled::HostRequired(HostRoute::History)),
                    PanelAction::Host(route) => return Err(Disabled::HostRequired(route)),
                }
            }
        };
        // Re-read before submitting, under the same serialized owner. This
        // catches core changes even if a UI refresh has not yet arrived.
        let live = source.read_layers();
        let agrees = live.as_ref().is_ok_and(|live| live == &snapshot.state);
        self.invalidate(); // no queued duplicate or follow-on stale request
        live?;
        if !agrees {
            return Err(Disabled::Stale);
        }
        source.apply(call)
    }
}

#[cfg(feature = "core-adapter")]
mod actual {
    use super::{
        BlendChoice, CoreCall, Disabled, HostRoute, Kind, LayerRow, LayerSource, ReadState, SiblingDirection,
        check_sibling_move,
    };
    use menrva_core::{CanvasSession, LayerInfo, LayerOption, LayerType, RowDrop, blend_modes};

    impl From<LayerInfo> for LayerRow {
        fn from(row: LayerInfo) -> Self {
            Self {
                id: row.id,
                name: row.name,
                kind: match row.kind {
                    LayerType::Paint => Kind::Paint,
                    LayerType::Group => Kind::Group,
                    LayerType::Mask => Kind::Mask,
                },
                parent: row.parent,
                depth: row.depth,
                collapsed: row.collapsed,
                current: row.current,
                picked: row.picked,
                visible: row.visible,
                soloed_out: row.soloed_out,
                locked: row.locked,
                opacity: row.opacity,
                blend: row.blend,
                alpha_lock: row.alpha_lock,
                clipped: row.clipped,
                can_clip: row.can_clip,
                reference: row.reference,
                assisted: row.assisted,
                private: row.private,
                text: row.text,
                plugin_kind: row.plugin_kind,
                filter: row.filter,
                label: row.label,
            }
        }
    }

    fn menu(s: &CanvasSession, id: u64, option: LayerOption) -> Result<(), Disabled> {
        if s.layer_options(id).iter().any(|row| row.option == option && row.enabled) {
            Ok(())
        } else {
            Err(Disabled::CoreMenu)
        }
    }

    impl LayerSource for CanvasSession {
        fn read_layers(&self) -> Result<ReadState, Disabled> {
            let before = self.info();
            // A model has document-local IDs scoped by texture set and
            // channel; flat 2D rows would identify the wrong owner's data.
            let model = self.model_info().is_some();
            let (rows, modes, solo, background_visible, can_add) = if model {
                (Vec::new(), Vec::new(), None, false, false)
            } else {
                let stats = self.layer_stats();
                (
                    self.layers().into_iter().map(LayerRow::from).collect(),
                    blend_modes().into_iter().map(|mode| BlendChoice { id: mode.id, label: mode.label }).collect(),
                    self.solo(),
                    self.background().visible,
                    stats.used < stats.maximum,
                )
            };
            let after = self.info();
            if before.revision != after.revision
                || before.can_undo != after.can_undo
                || before.can_redo != after.can_redo
            {
                return Err(Disabled::Stale);
            }
            Ok(ReadState {
                revision: after.revision,
                model,
                rows,
                modes,
                solo,
                background_visible,
                can_add,
                can_undo: after.can_undo,
                can_redo: after.can_redo,
            })
        }

        fn apply(&self, call: CoreCall) -> Result<(), Disabled> {
            // Menu-backed calls are also checked against the real current
            // menu (plugins, locks and document-specific restrictions).
            let applied = match call {
                CoreCall::Select(id) => self.select_layer(id),
                CoreCall::Pick(id) => self.pick_layer(id),
                CoreCall::TapVisibility(id) => self.tap_visibility(id).is_some(),
                CoreCall::HoldVisibility(id) => self.hold_visibility(id).is_some(),
                CoreCall::Fold(id, closed) => self.set_group_collapsed(id, closed),
                CoreCall::Rename(id, name) => {
                    menu(self, id, LayerOption::Rename)?;
                    self.rename_layer(id, name)
                }
                // Commit a chosen value once; this never starts a live
                // slider edit that could survive cancellation/focus loss.
                CoreCall::Opacity(id, value) => self.set_layer_opacity(id, value, true),
                CoreCall::Blend(id, mode) => self.set_layer_blend(id, mode),
                CoreCall::Lock(id, on) => self.set_layer_locked(id, on),
                CoreCall::AddMask(id) => {
                    menu(self, id, LayerOption::Mask)?;
                    self.add_mask(id).is_some()
                }
                CoreCall::Ungroup(id) => {
                    menu(self, id, LayerOption::Ungroup)?;
                    self.ungroup(id)
                }
                CoreCall::AlphaLock(id, on) => {
                    menu(self, id, LayerOption::AlphaLock)?;
                    self.set_layer_alpha_lock(id, on)
                }
                CoreCall::Clip(id, on) => {
                    menu(self, id, LayerOption::ClippingMask)?;
                    self.set_layer_clipped(id, on)
                }
                CoreCall::Reference(id, on) => {
                    menu(self, id, LayerOption::Reference)?;
                    self.set_layer_reference(id, on)
                }
                CoreCall::MoveSibling(id, target, direction) => {
                    // The serialized inspector already compared the full
                    // original snapshot. Recheck raw adapter admission as
                    // well (including non-model) and the actual core unit.
                    check_sibling_move(&self.read_layers()?, id, target, direction)?;
                    if self.moving_with(id).as_slice() != [id] {
                        return Err(Disabled::HostRequired(HostRoute::DragReorder));
                    }
                    let place = match direction {
                        SiblingDirection::Up => RowDrop::Above { target },
                        SiblingDirection::Down => RowDrop::Below { target },
                    };
                    // Core owns the trial, real history step and mutation.
                    // The caller waits for the new actual layer readback.
                    self.drop_row(id, place)
                }
                CoreCall::AddPaint => self.add_layer() != 0,
                CoreCall::PickAll => self.pick_all_layers(),
                CoreCall::GroupPicked => self.group_picked() != 0,
                CoreCall::BackgroundVisibility(visible) => self.set_background_visible(visible),
            };
            if applied { Ok(()) } else { Err(Disabled::CoreRefused) }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

    use super::*;
    use std::sync::{Mutex, MutexGuard, atomic::AtomicBool};

    fn locked<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
        value.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn row(id: u64, kind: Kind, parent: Option<u64>, depth: u32) -> LayerRow {
        LayerRow {
            id,
            name: "Same name".into(),
            kind,
            parent,
            depth,
            collapsed: false,
            current: id == 1,
            picked: false,
            visible: true,
            soloed_out: false,
            locked: false,
            opacity: 1.0,
            blend: 7,
            alpha_lock: false,
            clipped: false,
            can_clip: kind == Kind::Paint,
            reference: false,
            assisted: false,
            private: false,
            text: false,
            plugin_kind: None,
            filter: None,
            label: None,
        }
    }

    fn state() -> ReadState {
        ReadState {
            revision: 17,
            model: false,
            rows: vec![
                row(7, Kind::Group, None, 0),
                row(6, Kind::Group, Some(7), 1),
                row(5, Kind::Mask, Some(4), 2),
                row(4, Kind::Paint, Some(6), 2),
                row(3, Kind::Paint, Some(7), 1),
                row(2, Kind::Paint, None, 0),
                row(1, Kind::Paint, None, 0),
            ],
            modes: vec![
                BlendChoice { id: 7, label: "Normal".into() },
                BlendChoice { id: 19, label: "Multiply".into() },
            ],
            solo: None,
            background_visible: true,
            can_add: true,
            can_undo: true,
            can_redo: false,
        }
    }

    struct Spy {
        state: Mutex<ReadState>,
        calls: Mutex<Vec<CoreCall>>,
        refusal: Mutex<Option<Disabled>>,
        broken_read: AtomicBool,
    }

    impl Spy {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                state: Mutex::new(state()),
                calls: Mutex::new(Vec::new()),
                refusal: Mutex::new(None),
                broken_read: AtomicBool::new(false),
            })
        }
    }

    impl LayerSource for Spy {
        fn read_layers(&self) -> Result<ReadState, Disabled> {
            if self.broken_read.load(Ordering::Relaxed) {
                return Err(Disabled::Stale);
            }
            Ok(locked(&self.state).clone())
        }

        fn apply(&self, call: CoreCall) -> Result<(), Disabled> {
            locked(&self.calls).push(call);
            (*locked(&self.refusal)).map_or(Ok(()), Err)
        }
    }

    fn key(snap: &Snapshot, layer: u64) -> RowKey {
        snap.rows().find(|row| row.key.layer == layer).unwrap().key
    }

    #[test]
    fn sibling_movement_issues_one_exact_top_first_drop_without_optimistic_state() {
        let source = Spy::new();
        let mut panel = Inspector::new(&source).unwrap();
        let snap = panel.refresh(Context::Ready).unwrap();
        let first = key(snap, 1);
        let second = key(snap, 2);
        // Root layer 1 is under root layer 2: one upward swap only.
        let move_up = snap.sibling_move_request(first, SiblingDirection::Up).unwrap();
        let duplicate = snap.sibling_move_request(first, SiblingDirection::Up).unwrap();
        assert!(matches!(snap.sibling_move_request(first, SiblingDirection::Down), Err(Disabled::InvalidValue)));
        let already_above = RowAction::MoveSibling { target: first, direction: SiblingDirection::Up };
        assert_eq!(snap.row_enabled(second, &already_above), Err(Disabled::InvalidValue));
        let self_drop = RowAction::MoveSibling { target: second, direction: SiblingDirection::Down };
        assert_eq!(snap.row_enabled(second, &self_drop), Err(Disabled::InvalidValue));
        let host = RowAction::Host(HostRoute::DragReorder);
        assert_eq!(snap.row_enabled(first, &host), Err(Disabled::HostRequired(HostRoute::DragReorder)));
        assert_eq!(panel.execute(move_up, Context::Ready), Outcome::Applied);
        assert_eq!(panel.execute(duplicate, Context::Ready), Outcome::Refused(Disabled::Stale));
        assert_eq!(*locked(&source.calls), vec![CoreCall::MoveSibling(1, 2, SiblingDirection::Up)]);
        // The spy records only the actual request; it never simulates the
        // resulting stack. Fresh metadata must come from the real owner.
        let snap = panel.refresh(Context::Ready).unwrap();
        let move_down = snap.sibling_move_request(key(snap, 2), SiblingDirection::Down).unwrap();
        assert_eq!(panel.execute(move_down, Context::Ready), Outcome::Applied);
        assert_eq!(
            *locked(&source.calls),
            vec![
                CoreCall::MoveSibling(1, 2, SiblingDirection::Up),
                CoreCall::MoveSibling(2, 1, SiblingDirection::Down)
            ]
        );
    }

    #[test]
    fn sibling_movement_refuses_foreign_keys_and_changed_selection_even_without_revision() {
        let source = Spy::new();
        let mut panel = Inspector::new(&source).unwrap();
        let mut foreign = Inspector::new(&source).unwrap();
        let foreign_target = key(foreign.refresh(Context::Ready).unwrap(), 2);
        let snap = panel.refresh(Context::Ready).unwrap();
        let first = key(snap, 1);
        assert_eq!(
            snap.row_enabled(
                first,
                &RowAction::MoveSibling { target: foreign_target, direction: SiblingDirection::Up }
            ),
            Err(Disabled::Stale)
        );
        let request = snap.sibling_move_request(first, SiblingDirection::Up).unwrap();
        // Exact complete stack readback detects selection effects before
        // entering drop_row, which otherwise moves the whole chosen unit.
        {
            let mut state = locked(&source.state);
            state.rows.iter_mut().find(|row| row.id == 2).unwrap().picked = true;
        }
        assert_eq!(panel.execute(request, Context::Ready), Outcome::Refused(Disabled::Stale));
        assert!(locked(&source.calls).is_empty());
        let snap = panel.refresh(Context::Ready).unwrap();
        assert!(matches!(
            snap.sibling_move_request(key(snap, 1), SiblingDirection::Up),
            Err(Disabled::HostRequired(HostRoute::DragReorder))
        ));
    }

    #[test]
    fn sibling_movement_qualifies_only_ordinary_single_visible_siblings() {
        const STRUCTURAL: Disabled = Disabled::HostRequired(HostRoute::DragReorder);
        let source = Spy::new();
        let mut panel = Inspector::new(&source).unwrap();
        let ordinary = || {
            let mut state = state();
            state.rows = vec![
                row(6, Kind::Group, None, 0),
                row(3, Kind::Paint, Some(6), 1),
                row(2, Kind::Paint, Some(6), 1),
                row(1, Kind::Paint, None, 0),
            ];
            state
        };
        type RefusalCase = (fn(&mut ReadState), Disabled);
        let cases: [RefusalCase; 13] = [
            (|s| s.rows[1].locked = true, Disabled::Locked),
            (|s| s.rows[0].locked = true, Disabled::Locked),
            (|s| s.rows[1].private = true, STRUCTURAL),
            (|s| s.rows[0].private = true, STRUCTURAL),
            (|s| s.rows[1].text = true, STRUCTURAL),
            (|s| s.rows[2].filter = Some("filter".into()), STRUCTURAL),
            (|s| s.rows[1].plugin_kind = Some("plugin.layer".into()), STRUCTURAL),
            (|s| s.rows[1].clipped = true, STRUCTURAL),
            (|s| s.rows[2].visible = false, STRUCTURAL),
            (|s| s.rows[0].visible = false, STRUCTURAL),
            (|s| s.rows[1].soloed_out = true, STRUCTURAL),
            (|s| s.rows[2].picked = true, STRUCTURAL),
            (
                |s| {
                    s.rows[3].kind = Kind::Group;
                    s.rows[3].can_clip = false;
                },
                STRUCTURAL,
            ),
        ];
        for (change, expected) in cases {
            let mut current = ordinary();
            change(&mut current);
            *locked(&source.state) = current;
            let snap = panel.refresh(Context::Ready).unwrap();
            let result = snap.sibling_move_request(key(snap, 2), SiblingDirection::Up);
            assert_eq!(result.err(), Some(expected));
        }
        *locked(&source.state) = ordinary();
        let snap = panel.refresh(Context::Ready).unwrap();
        let nested = snap.sibling_move_request(key(snap, 2), SiblingDirection::Up).unwrap();
        assert_eq!(nested.cancel(), Outcome::Cancelled);
        // Adjacent at the group boundary but in different parents.
        assert!(matches!(
            snap.sibling_move_request(key(snap, 1), SiblingDirection::Up),
            Err(Disabled::HostRequired(HostRoute::DragReorder))
        ));
        assert_eq!(snap.sibling_move_request(key(snap, 3), SiblingDirection::Up).err(), Some(Disabled::WrongKind));
        // Both moving and destination owners with a real mask are refused,
        // including a mask above its owner outside the requested crossing.
        let mut masked = ordinary();
        masked.rows.insert(1, row(5, Kind::Mask, Some(3), 1));
        *locked(&source.state) = masked;
        let snap = panel.refresh(Context::Ready).unwrap();
        assert_eq!(snap.sibling_move_request(key(snap, 2), SiblingDirection::Up).err(), Some(STRUCTURAL));
        let mut masked = ordinary();
        masked.rows.insert(2, row(5, Kind::Mask, Some(2), 1));
        *locked(&source.state) = masked;
        let snap = panel.refresh(Context::Ready).unwrap();
        assert_eq!(snap.sibling_move_request(key(snap, 2), SiblingDirection::Up).err(), Some(Disabled::WrongKind));
        assert_eq!(snap.sibling_move_request(key(snap, 2), SiblingDirection::Down).err(), Some(STRUCTURAL));
        // A current descendant of another collapsed group is not surfaced
        // as a visible current choice, but still must block movement.
        let mut hidden = ordinary();
        hidden.rows[3].current = false;
        let mut folded = row(7, Kind::Group, None, 0);
        folded.collapsed = true;
        let mut selected = row(8, Kind::Paint, Some(7), 1);
        selected.current = true;
        hidden.rows.extend([folded, selected]);
        *locked(&source.state) = hidden;
        let snap = panel.refresh(Context::Ready).unwrap();
        assert_eq!(snap.sibling_move_request(key(snap, 2), SiblingDirection::Up).err(), Some(Disabled::HiddenByGroup));
        assert!(locked(&source.calls).is_empty());
    }

    #[test]
    fn shared_snapshot_is_detached_data_and_cannot_rearm_an_invalidated_request() -> Result<(), Disabled> {
        fn send<T: Send + 'static>() {}
        send::<Arc<Snapshot>>();
        send::<Request>();
        let source = Spy::new();
        let mut inspector = Inspector::new(&source)?;
        inspector.refresh(Context::Ready)?;
        let old = inspector.shared_snapshot().ok_or(Disabled::Missing)?;
        let previous = old.key();
        assert!(matches!(
            old.panel_request(PanelAction::Host(HostRoute::History)),
            Err(Disabled::HostRequired(HostRoute::History))
        ));
        let ticket = std::thread::spawn(move || old.panel_request(PanelAction::AddPaint))
            .join()
            .map_err(|_| Disabled::Stale)??;
        inspector.invalidate();
        let fresh = inspector.refresh(Context::Ready)?;
        assert_ne!(fresh.key(), previous);
        assert_eq!(inspector.execute(ticket, Context::Ready), Outcome::Refused(Disabled::Stale));
        assert!(locked(&source.calls).is_empty());
        Ok(())
    }

    #[test]
    fn top_first_masks_and_nested_groups_have_exact_semantic_owners_and_order() {
        let source = Spy::new();
        let mut panel = Inspector::new(&source).unwrap();
        let snap = panel.refresh(Context::Ready).unwrap();
        let rows: Vec<_> = snap.rows().collect();
        assert_eq!(rows.iter().map(|r| r.key.layer).collect::<Vec<_>>(), [7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(rows.iter().map(|r| r.level).collect::<Vec<_>>(), [0, 1, 3, 2, 1, 0, 0]);
        assert_eq!(rows[1].parent, Parent::Group(rows[0].key));
        assert_eq!(rows[2].parent, Parent::MaskOwner(rows[3].key));
        assert_eq!(rows[3].parent, Parent::Group(rows[1].key));
        assert_eq!(rows[0].expanded, Some(true));
        assert!(rows[2].label.contains("mask of Same name"));
        assert!(rows[6].selected && rows[6].label.contains("current"));
        assert_eq!(rows[3].blend_label, Some("Normal"));
        let mask = rows[2].key;
        let owner = rows[3].key;
        let group = rows[1].key;
        locked(&source.state).rows[1].collapsed = true;
        let collapsed = panel.refresh(Context::Ready).unwrap();
        assert_eq!(collapsed.rows().map(|r| r.key.layer).collect::<Vec<_>>(), [7, 6, 3, 2, 1]);
        assert_eq!(collapsed.row_enabled(mask, &RowAction::Select), Err(Disabled::HiddenByGroup));
        assert_eq!(collapsed.row_enabled(owner, &RowAction::Select), Err(Disabled::HiddenByGroup));
        assert_eq!(key(collapsed, 6), group);
        locked(&source.state).rows[0].collapsed = true;
        assert_eq!(panel.refresh(Context::Ready).unwrap().rows().map(|r| r.key.layer).collect::<Vec<_>>(), [7, 2, 1]);
    }

    #[test]
    fn snapshots_fail_closed_on_duplicate_nonadjacent_or_cyclic_rows_and_wrong_depth() {
        for damage in 0..5 {
            let source = Spy::new();
            let mut panel = Inspector::new(&source).unwrap();
            panel.refresh(Context::Ready).unwrap();
            let mut data = locked(&source.state);
            match damage {
                0 => data.rows[5].id = 7,
                1 => data.rows[2].parent = Some(6),
                2 => data.rows[1].parent = Some(6),
                3 => data.rows[3].depth = 9,
                _ => data.rows[6].current = false,
            }
            drop(data);
            assert_eq!(panel.refresh(Context::Ready).err(), Some(Disabled::InvalidTree));
            assert!(panel.snapshot().is_none());
        }
    }

    #[test]
    fn stable_repaint_identity_and_epoch_disallow_replay_revision_change_and_other_panel() {
        let source = Spy::new();
        let mut panel = Inspector::new(&source).unwrap();
        let first = panel.refresh(Context::Ready).unwrap();
        let id = key(first, 4);
        let stamp = first.key();
        let old = first.row_request(id, RowAction::Select).unwrap();
        assert_eq!(panel.refresh(Context::Ready).unwrap().key(), stamp);
        locked(&source.state).revision += 1;
        let second = panel.refresh(Context::Ready).unwrap();
        assert_ne!(second.key(), stamp);
        assert_eq!(key(second, 4), id);
        assert_eq!(panel.execute(old, Context::Ready), Outcome::Refused(Disabled::Stale));
        let mut other = Inspector::new(&source).unwrap();
        let snap = other.refresh(Context::Ready).unwrap();
        assert_ne!(key(snap, 4), id);
        assert_eq!(snap.row_enabled(id, &RowAction::Select), Err(Disabled::Stale));
        let new = panel.snapshot().unwrap().row_request(id, RowAction::Select).unwrap();
        assert_eq!(other.execute(new, Context::Ready), Outcome::Refused(Disabled::Stale));
        assert!(locked(&source.calls).is_empty());
    }

    #[test]
    fn core_changes_between_refresh_and_click_are_detected_even_without_revision_change() {
        let source = Spy::new();
        let mut panel = Inspector::new(&source).unwrap();
        let snap = panel.refresh(Context::Ready).unwrap();
        let request = snap.row_request(key(snap, 4), RowAction::Rename("Wanted".into())).unwrap();
        locked(&source.state).rows[3].name = "Changed elsewhere".into();
        assert_eq!(panel.execute(request, Context::Ready), Outcome::Refused(Disabled::Stale));
        assert!(panel.snapshot().is_none());
        assert!(locked(&source.calls).is_empty());
    }

    #[test]
    fn submitted_actions_invalidate_and_keep_exact_selection_group_and_visibility_semantics() {
        let source = Spy::new();
        let mut panel = Inspector::new(&source).unwrap();
        locked(&source.state).rows[5].picked = true;
        for (id, action, expected) in [
            (2, RowAction::Select, CoreCall::Select(2)),
            (4, RowAction::Pick, CoreCall::Pick(4)),
            (4, RowAction::TapVisibility, CoreCall::TapVisibility(4)),
            (7, RowAction::HoldVisibility, CoreCall::HoldVisibility(7)),
            (6, RowAction::Fold(true), CoreCall::Fold(6, true)),
            (3, RowAction::AddMask, CoreCall::AddMask(3)),
            (7, RowAction::Ungroup, CoreCall::Ungroup(7)),
            (5, RowAction::Rename("Mask".into()), CoreCall::Rename(5, "Mask".into())),
            (4, RowAction::Opacity(0.37), CoreCall::Opacity(4, 0.37)),
            (7, RowAction::Blend(19), CoreCall::Blend(7, 19)),
            (3, RowAction::ToggleLock, CoreCall::Lock(3, true)),
            (4, RowAction::AlphaLock, CoreCall::AlphaLock(4, true)),
            (4, RowAction::ClippingMask, CoreCall::Clip(4, true)),
            (4, RowAction::Reference, CoreCall::Reference(4, true)),
        ] {
            let snap = panel.refresh(Context::Ready).unwrap();
            let request = snap.row_request(key(snap, id), action.clone()).unwrap();
            let duplicate = snap.row_request(key(snap, id), action).unwrap();
            assert_eq!(panel.execute(request, Context::Ready), Outcome::Applied);
            assert_eq!(locked(&source.calls).last(), Some(&expected));
            assert!(panel.snapshot().is_none());
            assert_eq!(panel.execute(duplicate, Context::Ready), Outcome::Refused(Disabled::Stale));
        }
        for (action, expected) in [
            (PanelAction::AddPaint, CoreCall::AddPaint),
            (PanelAction::PickAll, CoreCall::PickAll),
            (PanelAction::GroupPicked, CoreCall::GroupPicked),
            (PanelAction::BackgroundVisibility, CoreCall::BackgroundVisibility(false)),
        ] {
            let request = panel.refresh(Context::Ready).unwrap().panel_request(action).unwrap();
            assert_eq!(panel.execute(request, Context::Ready), Outcome::Applied);
            assert_eq!(locked(&source.calls).last(), Some(&expected));
        }
        assert_eq!(locked(&source.calls).len(), 18);
    }

    #[test]
    fn pick_all_counts_hidden_layers_and_stops_when_every_layer_is_selected() {
        let source = Spy::new();
        let mut panel = Inspector::new(&source).unwrap();
        locked(&source.state).rows = vec![row(1, Kind::Paint, None, 0)];
        let single = panel.refresh(Context::Ready).unwrap();
        assert_eq!(single.panel_request(PanelAction::PickAll).err(), Some(Disabled::AllSelected));

        let mut group = row(2, Kind::Group, None, 0);
        group.collapsed = true;
        group.picked = true;
        locked(&source.state).rows = vec![group, row(3, Kind::Mask, Some(1), 1), row(1, Kind::Paint, Some(2), 1)];
        let snap = panel.refresh(Context::Ready).unwrap();
        assert!(snap.current_visible_row().is_none());
        assert!(snap.rows().all(|row| row.selected));
        // Only the hidden mask remains to pick.
        let request = snap.panel_request(PanelAction::PickAll).unwrap();
        assert_eq!(panel.execute(request, Context::Ready), Outcome::Applied);
        assert_eq!(locked(&source.calls).as_slice(), &[CoreCall::PickAll]);

        locked(&source.state).rows[1].picked = true;
        let full = panel.refresh(Context::Ready).unwrap();
        assert_eq!(full.panel_request(PanelAction::PickAll).err(), Some(Disabled::AllSelected));
        assert!(full.panel_request(PanelAction::GroupPicked).is_ok());
        let busy = panel.refresh(Context::Busy).unwrap();
        assert_eq!(busy.panel_request(PanelAction::PickAll).err(), Some(Disabled::Busy));
    }

    #[test]
    fn cancelling_drafts_and_conflicting_context_never_mutate_the_document() {
        let source = Spy::new();
        let mut panel = Inspector::new(&source).unwrap();
        let snap = panel.refresh(Context::Ready).unwrap();
        let draft = snap.row_request(key(snap, 4), RowAction::Opacity(0.61)).unwrap();
        assert_eq!(draft.cancel(), Outcome::Cancelled);
        let draft = snap.row_request(key(snap, 4), RowAction::Rename("Discarded".into())).unwrap();
        drop(draft);
        let click = snap.row_request(key(snap, 4), RowAction::Select).unwrap();
        assert_eq!(panel.execute(click, Context::Busy), Outcome::Refused(Disabled::Busy));
        let after = panel.refresh(Context::Unknown).unwrap();
        assert_eq!(after.panel_enabled(&PanelAction::AddPaint), Err(Disabled::Busy));
        assert!(locked(&source.calls).is_empty());
    }

    #[test]
    fn unavailable_and_invalid_operations_fail_explicitly_without_calling_core() {
        let source = Spy::new();
        locked(&source.state).rows[5].locked = true;
        locked(&source.state).rows[3].soloed_out = true;
        let mut panel = Inspector::new(&source).unwrap();
        let snap = panel.refresh(Context::Ready).unwrap();
        assert!(
            snap.rows().find(|r| r.key.layer == 4).is_some_and(|r| !r.checked && r.label.contains("excluded by solo"))
        );
        let cases = [
            (2, RowAction::Rename("Denied".into()), Disabled::Locked),
            (3, RowAction::Rename("  ".into()), Disabled::InvalidValue),
            (5, RowAction::Blend(7), Disabled::WrongKind),
            (4, RowAction::Blend(999), Disabled::InvalidValue),
            (3, RowAction::Opacity(f32::NAN), Disabled::InvalidValue),
            (3, RowAction::Opacity(1.01), Disabled::InvalidValue),
            (4, RowAction::AddMask, Disabled::MaskExists),
            (1, RowAction::Pick, Disabled::AlreadyCurrent),
            (4, RowAction::Fold(false), Disabled::WrongKind),
        ];
        for (id, action, reason) in cases {
            assert_eq!(snap.row_request(key(snap, id), action).err(), Some(reason));
        }
        for route in [
            HostRoute::DragReorder,
            HostRoute::DeleteOrClear,
            HostRoute::Duplicate,
            HostRoute::MergeOrFlatten,
            HostRoute::Share,
            HostRoute::ContentsSelection,
            HostRoute::Clipboard,
            HostRoute::PaintOperations,
            HostRoute::Text,
            HostRoute::Filter,
            HostRoute::Plugin,
            HostRoute::Model,
            HostRoute::LivePreview,
            HostRoute::BackgroundColour,
        ] {
            assert_eq!(snap.row_enabled(key(snap, 4), &RowAction::Host(route)), Err(Disabled::HostRequired(route)));
        }
        assert_eq!(snap.panel_enabled(&PanelAction::Undo), Err(Disabled::HostRequired(HostRoute::History)));
        assert_eq!(snap.panel_enabled(&PanelAction::Redo), Err(Disabled::NoHistory));
        assert_eq!(snap.panel_enabled(&PanelAction::GroupPicked), Err(Disabled::NoPicks));
        locked(&source.state).can_add = false;
        let full = panel.refresh(Context::Ready).unwrap();
        assert_eq!(full.panel_enabled(&PanelAction::AddPaint), Err(Disabled::Capacity));
        assert_eq!(full.row_enabled(key(full, 3), &RowAction::AddMask), Err(Disabled::Capacity));
        locked(&source.state).model = true;
        let model = panel.refresh(Context::Ready).unwrap();
        assert!(model.model_unsupported());
        assert_eq!(model.rows().count(), 0);
        assert_eq!(model.panel_enabled(&PanelAction::AddPaint), Err(Disabled::ModelRequiresScope));
        assert!(locked(&source.calls).is_empty());
    }

    #[test]
    fn exact_core_refusal_is_not_success_and_read_failure_or_dropped_owner_remove_authority() {
        let source = Spy::new();
        let mut panel = Inspector::new(&source).unwrap();
        let request = panel.refresh(Context::Ready).unwrap().panel_request(PanelAction::AddPaint).unwrap();
        *locked(&source.refusal) = Some(Disabled::CoreRefused);
        assert_eq!(panel.execute(request, Context::Ready), Outcome::Refused(Disabled::CoreRefused));
        assert!(panel.snapshot().is_none());
        assert_eq!(locked(&source.calls).as_slice(), &[CoreCall::AddPaint]);
        let request = panel.refresh(Context::Ready).unwrap().panel_request(PanelAction::AddPaint).unwrap();
        source.broken_read.store(true, Ordering::Relaxed);
        assert_eq!(panel.execute(request, Context::Ready), Outcome::Refused(Disabled::Stale));
        assert!(panel.snapshot().is_none());
        assert_eq!(locked(&source.calls).len(), 1);
        source.broken_read.store(false, Ordering::Relaxed);
        panel.refresh(Context::Ready).unwrap();
        drop(source);
        assert_eq!(panel.refresh(Context::Ready).err(), Some(Disabled::Stale));
        assert!(panel.snapshot().is_none());
    }
}

/// Runs with the real optional core, with no window or GPU attached. Unlike
/// the spy tests this verifies actual document metadata after real calls.
/// The shown-canvas GPU/history test belongs to the later native gate.
#[cfg(all(test, feature = "core-adapter"))]
#[test]
#[allow(clippy::unwrap_used)]
fn actual_unshown_core_metadata_and_request_identity() {
    use menrva_core::{CanvasSession, LayerType};

    let session = CanvasSession::new(32, 32);
    let first = session.layers().into_iter().find(|r| r.current).unwrap().id;
    let mut inspector = Inspector::new(&session).unwrap();
    let add = inspector.refresh(Context::Ready).unwrap().panel_request(PanelAction::AddPaint).unwrap();
    assert_eq!(inspector.execute(add, Context::Ready), Outcome::Applied);
    let second = session.layers().into_iter().find(|r| r.current).unwrap().id;
    assert_ne!(first, second);
    let snap = inspector.refresh(Context::Ready).unwrap();
    let first_key = snap.rows().find(|r| r.key.layer() == first).unwrap().key;
    let choose = snap.row_request(first_key, RowAction::Pick).unwrap();
    assert_eq!(inspector.execute(choose, Context::Ready), Outcome::Applied);
    let group = inspector.refresh(Context::Ready).unwrap().panel_request(PanelAction::GroupPicked).unwrap();
    assert_eq!(inspector.execute(group, Context::Ready), Outcome::Applied);
    let actual = session.layers();
    let group = actual.iter().find(|r| r.kind == LayerType::Group).unwrap().id;
    let snap = inspector.refresh(Context::Ready).unwrap();
    let second_key = snap.rows().find(|r| r.key.layer() == second).unwrap().key;
    let rename = snap.row_request(second_key, RowAction::Rename("  New title  ".into())).unwrap();
    assert_eq!(inspector.execute(rename, Context::Ready), Outcome::Applied);
    assert_eq!(session.layers().into_iter().find(|r| r.id == second).unwrap().name, "New title");
    let snap = inspector.refresh(Context::Ready).unwrap();
    let opacity = snap.row_request(second_key, RowAction::Opacity(0.25)).unwrap();
    assert_eq!(inspector.execute(opacity, Context::Ready), Outcome::Applied);
    let snap = inspector.refresh(Context::Ready).unwrap();
    let canceled = snap.row_request(second_key, RowAction::Opacity(0.75)).unwrap();
    assert_eq!(canceled.cancel(), Outcome::Cancelled);
    assert_eq!(session.layers().into_iter().find(|r| r.id == second).unwrap().opacity, 0.25);
    let add_mask = snap.row_request(second_key, RowAction::AddMask).unwrap();
    assert_eq!(inspector.execute(add_mask, Context::Ready), Outcome::Applied);
    let snap = inspector.refresh(Context::Ready).unwrap();
    let mask = snap.rows().find(|r| r.data.kind == Kind::Mask).unwrap();
    assert_eq!(mask.parent, Parent::MaskOwner(second_key));
    let group_key = snap.rows().find(|r| r.key.layer() == group).unwrap().key;
    let fold = snap.row_request(group_key, RowAction::Fold(true)).unwrap();
    assert_eq!(inspector.execute(fold, Context::Ready), Outcome::Applied);
    let snap = inspector.refresh(Context::Ready).unwrap();
    assert_eq!(snap.row_enabled(second_key, &RowAction::Select), Err(Disabled::HiddenByGroup));
    let unfold = snap.row_request(group_key, RowAction::Fold(false)).unwrap();
    assert_eq!(inspector.execute(unfold, Context::Ready), Outcome::Applied);
    let snap = inspector.refresh(Context::Ready).unwrap();
    let stale = snap.row_request(second_key, RowAction::TapVisibility).unwrap();
    assert!(session.rename_layer(second, "External core edit".into()));
    assert_eq!(inspector.execute(stale, Context::Ready), Outcome::Refused(Disabled::Stale));
    assert!(session.layers().into_iter().find(|r| r.id == second).unwrap().visible);
}

/// Actual unshown core readback; no GPU or native window needed.
#[cfg(all(test, feature = "core-adapter"))]
#[test]
#[allow(clippy::unwrap_used)]
fn actual_sibling_move_preserves_order_selection_and_rejects_stale_original_request() {
    use menrva_core::CanvasSession;
    let session = CanvasSession::new(32, 32);
    let first = session.layers().into_iter().find(|row| row.current).unwrap().id;
    let second = session.add_layer();
    let third = session.add_layer();
    let get = |session: &CanvasSession| session.layers().into_iter().map(|row| row.id).collect::<Vec<_>>();
    assert_eq!(get(&session), [third, second, first]);
    let mut panel = Inspector::new(&session).unwrap();
    let snap = panel.refresh(Context::Ready).unwrap();
    let key = snap.rows().find(|r| r.key.layer() == first).unwrap().key;
    let before = snap.revision();
    let request = snap.sibling_move_request(key, SiblingDirection::Up).unwrap();
    let delayed = snap.sibling_move_request(key, SiblingDirection::Up).unwrap();
    assert_eq!(panel.execute(request, Context::Ready), Outcome::Applied);
    assert_eq!(get(&session), [third, first, second]);
    assert_eq!(session.info().revision, before + 1);
    assert_eq!(session.layers().into_iter().find(|r| r.current).unwrap().id, third);
    assert_eq!(panel.execute(delayed, Context::Ready), Outcome::Refused(Disabled::Stale));
    let snap = panel.refresh(Context::Ready).unwrap();
    let first = snap.rows().find(|r| r.key.layer() == first).unwrap().key;
    let reverse = snap.sibling_move_request(first, SiblingDirection::Down).unwrap();
    assert_eq!(panel.execute(reverse, Context::Ready), Outcome::Applied);
    assert_eq!(get(&session), [third, second, first.layer()]);
}

/// The exact new request path, not independent history modeling. One actual
/// editable canvas undo/redo must return precisely the readback layer states.
#[cfg(all(test, feature = "native-viewport"))]
#[test]
#[allow(clippy::unwrap_used)]
fn actual_sibling_move_has_one_native_history_step() {
    use menrva_core::CanvasSession;
    let session = CanvasSession::new(32, 32);
    let first = session.layers().into_iter().find(|row| row.current).unwrap().id;
    let second = session.add_layer();
    let gpu = menrva_gpu::Gpu::headless().unwrap();
    session.use_gpu(gpu.clone());
    session.show_in(32, 32);
    session.fit_view();
    struct Release(Arc<CanvasSession>);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.release_canvas();
        }
    }
    let _release = Release(Arc::clone(&session));
    assert!(session.info().error.is_none());
    assert!(session.canvas_thumbnail(16).is_some());
    assert!(!session.info().can_undo);
    let before = session.layers();
    let mut panel = Inspector::new(&session).unwrap();
    let snap = panel.refresh(Context::Ready).unwrap();
    let key = snap.rows().find(|r| r.key.layer() == first).unwrap().key;
    let move_up = snap.sibling_move_request(key, SiblingDirection::Up).unwrap();
    assert_eq!(panel.execute(move_up, Context::Ready), Outcome::Applied);
    let after = session.layers();
    assert_eq!(after.iter().map(|row| row.id).collect::<Vec<_>>(), [first, second]);
    assert!(session.info().can_undo);
    panel.invalidate();
    let _ = session.undo();
    assert_eq!(session.layers(), before);
    assert!(!session.info().can_undo, "the new move must own exactly one history step");
    assert!(session.info().can_redo);
    panel.invalidate();
    let _ = session.redo();
    assert_eq!(session.layers(), after);
    assert!(!session.info().can_redo);
}
