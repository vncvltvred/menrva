//! The model inspector is a material-scoped view of the existing model
//! session. Meshes sharing one texture set share the same layer stack.

use crate::layers_panel::{BlendChoice, Context, CoreCall, Disabled as LayerError, Kind, LayerRow};
use std::{
    collections::{HashMap, HashSet},
    marker::PhantomData,
    rc::Rc,
    sync::{
        Arc, Weak,
        atomic::{AtomicU64, Ordering},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Channel {
    Color,
    Roughness,
    Metallic,
}

impl Channel {
    pub const ALL: [Self; 3] = [Self::Color, Self::Roughness, Self::Metallic];

    pub fn id(self) -> u32 {
        match self {
            Self::Color => 0,
            Self::Roughness => 1,
            Self::Metallic => 2,
        }
    }

    pub fn from_id(id: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|channel| channel.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Color => "Color",
            Self::Roughness => "Roughness",
            Self::Metallic => "Metallic",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Scope {
    pub part: u32,
    pub channel: Channel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MaterialKey {
    owner: u64,
    part: u32,
}

impl MaterialKey {
    pub fn part(self) -> u32 {
        self.part
    }

    pub fn element_id(self) -> String {
        format!("model-material-{}-{}", self.owner, self.part)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MeshKey {
    material: MaterialKey,
    index: u32,
}

impl MeshKey {
    pub fn index(self) -> u32 {
        self.index
    }

    pub fn material(self) -> MaterialKey {
        self.material
    }

    pub fn element_id(self) -> String {
        format!("model-mesh-{}-{}-{}", self.material.owner, self.material.part, self.index)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RowKey {
    material: MaterialKey,
    channel: Channel,
    row: u64,
}

impl RowKey {
    pub fn scope(self) -> Scope {
        Scope { part: self.material.part, channel: self.channel }
    }

    pub fn layer(self) -> u64 {
        self.row
    }

    /// Includes the active material and role, not just the local layer ID.
    pub fn element_id(self) -> String {
        format!("model-layer-{}-{}-{}-{}", self.material.owner, self.material.part, self.channel.id(), self.row)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    pub hidden: bool,
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mesh {
    pub name: String,
    pub part: u32,
    pub hidden: bool,
    pub locked: bool,
}

/// Only the actively owned channel's real layer metadata is read. Other
/// materials have names/mesh flags, not manufactured layer lists or pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadModel {
    pub revision: u64,
    pub scope: Scope,
    pub parts: Vec<Part>,
    pub meshes: Vec<Mesh>,
    pub active_meshes: Vec<u32>,
    pub layers: Vec<LayerRow>,
    pub blends: Vec<BlendChoice>,
    pub solo: Option<u64>,
    pub tile_chosen: bool,
    pub flat: bool,
    pub placing: bool,
    pub can_add: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostRoute {
    TextureSetSwitch,
    ChannelSwitch,
    SelectThenChooseTile,
    LeaveTilesForRow,
    ModelFlatTransition,
    History,
    SharedDeleteReview,
    DeleteOrClear,
    DragOrMerge,
    Duplicate,
    ReplaceMaterialMap,
    Clipboard,
    PluginTextFilter,
    LiveOpacityBlend,
    MaterialBrush,
    NativePreview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Busy,
    NoModel,
    Stale,
    Inconsistent,
    ForeignOwner,
    WrongScope,
    Missing,
    Collapsed,
    LastPick,
    WrongKind,
    Locked,
    MaskExists,
    Capacity,
    InvalidValue,
    NoChange,
    NoHistory,
    HostRequired(HostRoute),
    Core(LayerError),
    Exhausted,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MeshAction {
    PickOnly,
    PickMore,
    SetLocked(bool),
    SetHidden(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub enum MaterialAction {
    SetLocked(bool),
    SetHidden(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowAction {
    Select,
    Pick,
    ChooseTile(Channel),
    LeaveTile,
    TapVisibility,
    HoldVisibility,
    Fold(bool),
    Rename(String),
    Opacity(f32),
    Blend(u32),
    ToggleLock,
    AddMask,
    Ungroup,
    Host(HostRoute),
}

#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    AddPaint,
    PickAllLayers,
    GroupPicked,
    Undo,
    Redo,
    Host(HostRoute),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModelCall {
    PickMesh(u32),
    PickMore(u32),
    MeshLocked(u32, bool),
    MeshHidden(u32, bool),
    MaterialLocked(u32, bool),
    MaterialHidden(u32, bool),
    ChooseCurrentTile(Channel),
    LeaveCurrentTile,
    Layer(CoreCall),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Applied,
    Refused(Refusal),
    /// A void core call did not produce the exact promised readback, or the
    /// post-call read failed. Never retry automatically or invent rollback.
    Uncertain,
    Cancelled,
}

pub trait ModelSource {
    fn read_model(&self) -> Result<ReadModel, Refusal>;
    fn apply_model(&self, call: ModelCall) -> Result<(), Refusal>;
}

pub struct MaterialView<'a> {
    pub key: MaterialKey,
    pub part: &'a Part,
    pub active: bool,
    pub mesh_count: usize,
    pub label: String,
}

pub struct MeshView<'a> {
    pub key: MeshKey,
    pub mesh: &'a Mesh,
    pub picked: bool,
    /// Empty pick set means all meshes in the active texture set are meant,
    /// but hidden or locked meshes still cannot receive paint.
    pub intended: bool,
    pub effectively_hidden: bool,
    pub effectively_locked: bool,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowParent {
    Material(MaterialKey),
    Group(RowKey),
    MaskOf(RowKey),
}

pub struct ModelRowView<'a> {
    pub key: RowKey,
    pub parent: RowParent,
    pub level: u32,
    pub expanded: Option<bool>,
    pub layer: &'a LayerRow,
    pub checked: bool,
    pub selected: bool,
    pub material_shared: bool,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileView {
    pub channel: Channel,
    pub selected: bool,
    pub enable: Result<(), Refusal>,
    /// The row's active channel is authoritatively known. This is not an
    /// assertion that a render/thumbnail for this tile exists.
    pub label: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    owner: u64,
    epoch: u64,
}

pub struct Request {
    stamp: Stamp,
    call: ModelCall,
}

impl Request {
    pub fn cancel(self) -> Outcome {
        Outcome::Cancelled
    }
}

pub struct Snapshot {
    stamp: Stamp,
    state: ReadModel,
    context: Context,
    indices: HashMap<u64, usize>,
    hidden_rows: HashSet<u64>,
    masked: HashSet<u64>,
    mesh_counts: Vec<usize>,
    current_index: Option<usize>,
}

fn valid_index(index: u32) -> Result<usize, Refusal> {
    usize::try_from(index).map_err(|_| Refusal::Inconsistent)
}

impl Snapshot {
    fn new(stamp: Stamp, state: ReadModel, context: Context) -> Result<Self, Refusal> {
        let active_part = valid_index(state.scope.part)?;
        if state.parts.get(active_part).is_none() {
            return Err(Refusal::Inconsistent);
        }
        let mut mesh_counts = vec![0; state.parts.len()];
        for mesh in &state.meshes {
            let count = mesh_counts.get_mut(valid_index(mesh.part)?).ok_or(Refusal::Inconsistent)?;
            *count += 1;
        }
        let mut picked = HashSet::new();
        for &index in &state.active_meshes {
            let mesh = state.meshes.get(valid_index(index)?).ok_or(Refusal::Inconsistent)?;
            if mesh.part != state.scope.part || !picked.insert(index) {
                return Err(Refusal::Inconsistent);
            }
        }
        let mut indices = HashMap::new();
        let mut hidden_rows = HashSet::new();
        let mut masked = HashSet::new();
        let mut groups: Vec<(u64, bool)> = Vec::new();
        let mut current = 0;
        let mut current_index = None;
        for (at, row) in state.layers.iter().enumerate() {
            if row.id == 0 || indices.insert(row.id, at).is_some() || !row.opacity.is_finite() {
                return Err(Refusal::Inconsistent);
            }
            current += usize::from(row.current);
            if row.current {
                current_index = Some(at);
            }
            if row.current && row.picked {
                return Err(Refusal::Inconsistent);
            }
            let depth = valid_index(row.depth)?;
            if depth > groups.len() {
                return Err(Refusal::Inconsistent);
            }
            groups.truncate(depth);
            let group = groups.last().map(|&(id, _)| id);
            let under_closed = groups.last().is_some_and(|&(_, hidden)| hidden);
            if row.kind == Kind::Mask {
                let paint = state.layers.get(at + 1).ok_or(Refusal::Inconsistent)?;
                if paint.kind != Kind::Paint
                    || row.parent != Some(paint.id)
                    || paint.parent != group
                    || paint.depth != row.depth
                    || !masked.insert(paint.id)
                {
                    return Err(Refusal::Inconsistent);
                }
            } else if row.parent != group {
                return Err(Refusal::Inconsistent);
            }
            if under_closed {
                hidden_rows.insert(row.id);
            }
            if row.kind == Kind::Group {
                groups.push((row.id, row.collapsed || under_closed));
            }
        }
        if current != 1 || state.solo.is_some_and(|id| !indices.contains_key(&id)) {
            return Err(Refusal::Inconsistent);
        }
        Ok(Self { stamp, state, context, indices, hidden_rows, masked, mesh_counts, current_index })
    }

    pub fn scope(&self) -> Scope {
        self.state.scope
    }

    pub fn revision(&self) -> u64 {
        self.state.revision
    }

    pub fn flat(&self) -> bool {
        self.state.flat
    }

    pub fn active_meshes(&self) -> &[u32] {
        &self.state.active_meshes
    }

    pub fn blends(&self) -> &[BlendChoice] {
        &self.state.blends
    }

    fn material_key(&self, part: u32) -> MaterialKey {
        MaterialKey { owner: self.stamp.owner, part }
    }

    fn active_material(&self) -> MaterialKey {
        self.material_key(self.state.scope.part)
    }

    fn row_key(&self, row: u64) -> RowKey {
        RowKey { material: self.active_material(), channel: self.state.scope.channel, row }
    }

    pub fn materials(&self) -> impl Iterator<Item = MaterialView<'_>> {
        self.state.parts.iter().zip(&self.mesh_counts).enumerate().filter_map(|(index, (part, &mesh_count))| {
            let i = u32::try_from(index).ok()?;
            let active = self.state.scope.part == i;
            let mut label = format!("{}, texture set {}, {} meshes", part.name, i.saturating_add(1), mesh_count);
            if active {
                label.push_str(", active");
            }
            if part.hidden {
                label.push_str(", hidden");
            }
            if part.locked {
                label.push_str(", locked");
            }
            Some(MaterialView { key: self.material_key(i), part, active, mesh_count, label })
        })
    }

    pub fn meshes(&self, material: MaterialKey) -> Result<impl Iterator<Item = MeshView<'_>>, Refusal> {
        let part = self.part(material)?;
        Ok(self.state.meshes.iter().enumerate().filter_map(move |(index, mesh)| {
            if mesh.part != material.part {
                return None;
            }
            let index = u32::try_from(index).ok()?;
            let picked = self.state.active_meshes.contains(&index);
            let intended = material.part == self.state.scope.part && (self.state.active_meshes.is_empty() || picked);
            let effectively_hidden = part.hidden || mesh.hidden;
            let effectively_locked = part.locked || mesh.locked;
            let mut label = format!("{}, mesh {}, material {}", mesh.name, index.saturating_add(1), part.name);
            for (flag, suffix) in [
                (picked, ", picked"),
                (intended, ", intended for painting"),
                (effectively_hidden, ", hidden"),
                (effectively_locked, ", locked"),
            ] {
                if flag {
                    label.push_str(suffix);
                }
            }
            Some(MeshView {
                key: MeshKey { material, index },
                mesh,
                picked,
                intended,
                effectively_hidden,
                effectively_locked,
                label,
            })
        }))
    }

    /// Current property owner is already qualified by the active
    /// material/channel snapshot and its validated ordered tree. Do not
    /// synthesize another material's current row or format the stack.
    pub(crate) fn current_visible_row(&self) -> Option<(RowKey, &LayerRow)> {
        let row = self.state.layers.get(self.current_index?)?;
        (row.current && !self.hidden_rows.contains(&row.id)).then_some((self.row_key(row.id), row))
    }

    /// Layer rows appear under the active material exactly once, not once
    /// per alias mesh. Requesting another material displays no shadow rows.
    pub fn rows(&self, key: MaterialKey) -> Result<impl Iterator<Item = ModelRowView<'_>>, Refusal> {
        self.part(key)?;
        if key != self.active_material() {
            return Err(Refusal::WrongScope);
        }
        let shared = self.mesh_counts.get(valid_index(key.part)?).is_some_and(|&count| count > 1);
        Ok(self.state.layers.iter().filter(|row| !self.hidden_rows.contains(&row.id)).map(move |row| {
            let parent = match (row.kind, row.parent) {
                (Kind::Mask, Some(id)) => RowParent::MaskOf(self.row_key(id)),
                (_, Some(id)) => RowParent::Group(self.row_key(id)),
                _ => RowParent::Material(key),
            };
            let level = row.depth.saturating_add(1).saturating_add(u32::from(row.kind == Kind::Mask));
            let kind = match row.kind {
                Kind::Group => "group",
                Kind::Mask => "mask",
                Kind::Paint if row.has_mixed_content() => "Mixed content layer",
                Kind::Paint if row.text => "text layer",
                Kind::Paint if row.filter.is_some() => "filter layer",
                Kind::Paint if row.plugin_kind.is_some() => "plugin layer",
                Kind::Paint => "paint layer",
            };
            let checked = row.visible && !row.soloed_out;
            let mut label =
                format!("{}, {}, {} channel, level {}", row.name, kind, self.state.scope.channel.label(), level);
            if let Some(owner) =
                row.parent.and_then(|id| self.indices.get(&id)).and_then(|&at| self.state.layers.get(at))
            {
                label.push_str(if row.kind == Kind::Mask { ", mask of " } else { ", in group " });
                label.push_str(&owner.name);
            }
            for (flag, suffix) in [
                (shared, ", shared by meshes"),
                (row.current, ", current"),
                (row.picked, ", picked"),
                (row.locked, ", locked"),
                (row.visible, ", visibility set on"),
                (!row.visible, ", visibility set off"),
                (row.soloed_out, ", excluded by solo"),
                (row.kind == Kind::Group && row.collapsed, ", collapsed"),
                (row.kind == Kind::Group && !row.collapsed, ", expanded"),
                (row.private, ", private"),
            ] {
                if flag {
                    label.push_str(suffix);
                }
            }
            ModelRowView {
                key: self.row_key(row.id),
                parent,
                level,
                expanded: (row.kind == Kind::Group).then_some(!row.collapsed),
                layer: row,
                checked,
                selected: row.current || row.picked,
                material_shared: shared,
                label,
            }
        }))
    }

    pub fn tiles(&self, key: RowKey) -> Result<[TileView; 3], Refusal> {
        let row = self.row(key)?;
        if row.kind == Kind::Group {
            return Err(Refusal::WrongKind);
        }
        Ok(Channel::ALL.map(|channel| TileView {
            channel,
            selected: row.current && self.state.tile_chosen && self.state.scope.channel == channel,
            enable: self.row_call(key, &RowAction::ChooseTile(channel)).map(|_| ()),
            label: channel.label(),
        }))
    }

    fn base(&self) -> Result<(), Refusal> {
        if self.context != Context::Ready || self.state.placing {
            return Err(Refusal::Busy);
        }
        Ok(())
    }

    fn part(&self, key: MaterialKey) -> Result<&Part, Refusal> {
        if key.owner != self.stamp.owner {
            return Err(Refusal::ForeignOwner);
        }
        self.state.parts.get(valid_index(key.part)?).ok_or(Refusal::Missing)
    }

    fn mesh(&self, key: MeshKey) -> Result<&Mesh, Refusal> {
        self.part(key.material)?;
        self.state
            .meshes
            .get(valid_index(key.index)?)
            .filter(|mesh| mesh.part == key.material.part)
            .ok_or(Refusal::Missing)
    }

    fn row(&self, key: RowKey) -> Result<&LayerRow, Refusal> {
        self.part(key.material)?;
        if key.scope() != self.state.scope {
            return Err(Refusal::WrongScope);
        }
        let row = self.indices.get(&key.row).and_then(|&at| self.state.layers.get(at)).ok_or(Refusal::Missing)?;
        if self.hidden_rows.contains(&key.row) {
            return Err(Refusal::Collapsed);
        }
        Ok(row)
    }

    fn mesh_call(&self, key: MeshKey, action: MeshAction) -> Result<ModelCall, Refusal> {
        self.base()?;
        let mesh = self.mesh(key)?;
        let same = mesh.part == self.state.scope.part;
        Ok(match action {
            MeshAction::PickOnly if !same => return Err(Refusal::HostRequired(HostRoute::TextureSetSwitch)),
            MeshAction::PickOnly if self.state.active_meshes.as_slice() == [key.index] => {
                return Err(Refusal::NoChange);
            }
            MeshAction::PickOnly => ModelCall::PickMesh(key.index),
            MeshAction::PickMore if !same => return Err(Refusal::WrongScope),
            MeshAction::PickMore if self.state.active_meshes.as_slice() == [key.index] => {
                return Err(Refusal::LastPick);
            }
            MeshAction::PickMore => ModelCall::PickMore(key.index),
            MeshAction::SetLocked(on) if mesh.locked == on => return Err(Refusal::NoChange),
            MeshAction::SetLocked(on) => ModelCall::MeshLocked(key.index, on),
            MeshAction::SetHidden(on) if mesh.hidden == on => return Err(Refusal::NoChange),
            MeshAction::SetHidden(on) => ModelCall::MeshHidden(key.index, on),
        })
    }

    pub fn mesh_enabled(&self, key: MeshKey, action: MeshAction) -> Result<(), Refusal> {
        self.mesh_call(key, action).map(|_| ())
    }

    pub fn mesh_request(&self, key: MeshKey, action: MeshAction) -> Result<Request, Refusal> {
        Ok(Request { stamp: self.stamp, call: self.mesh_call(key, action)? })
    }

    fn material_call(&self, key: MaterialKey, action: MaterialAction) -> Result<ModelCall, Refusal> {
        self.base()?;
        let part = self.part(key)?;
        Ok(match action {
            MaterialAction::SetLocked(on) if part.locked == on => return Err(Refusal::NoChange),
            MaterialAction::SetLocked(on) => ModelCall::MaterialLocked(key.part, on),
            MaterialAction::SetHidden(on) if part.hidden == on => return Err(Refusal::NoChange),
            MaterialAction::SetHidden(on) => ModelCall::MaterialHidden(key.part, on),
        })
    }

    pub fn material_enabled(&self, key: MaterialKey, action: MaterialAction) -> Result<(), Refusal> {
        self.material_call(key, action).map(|_| ())
    }

    pub fn material_request(&self, key: MaterialKey, action: MaterialAction) -> Result<Request, Refusal> {
        Ok(Request { stamp: self.stamp, call: self.material_call(key, action)? })
    }

    fn row_call(&self, key: RowKey, action: &RowAction) -> Result<ModelCall, Refusal> {
        self.base()?;
        let row = self.row(key)?;
        let id = row.id;
        Ok(ModelCall::Layer(match action {
            RowAction::Select if self.state.tile_chosen && row.kind != Kind::Group => {
                return Err(Refusal::HostRequired(HostRoute::LeaveTilesForRow));
            }
            RowAction::Select => CoreCall::Select(id),
            RowAction::Pick if row.current => return Err(Refusal::NoChange),
            RowAction::Pick => CoreCall::Pick(id),
            RowAction::ChooseTile(_) | RowAction::LeaveTile if row.kind == Kind::Group => {
                return Err(Refusal::WrongKind);
            }
            RowAction::ChooseTile(_) if !row.current => {
                return Err(Refusal::HostRequired(HostRoute::SelectThenChooseTile));
            }
            RowAction::ChooseTile(channel) if *channel != self.state.scope.channel => {
                return Err(Refusal::HostRequired(HostRoute::ChannelSwitch));
            }
            RowAction::ChooseTile(_) if self.state.tile_chosen => return Err(Refusal::NoChange),
            RowAction::ChooseTile(channel) => return Ok(ModelCall::ChooseCurrentTile(*channel)),
            RowAction::LeaveTile if !row.current => return Err(Refusal::HostRequired(HostRoute::LeaveTilesForRow)),
            RowAction::LeaveTile if self.state.scope.channel != Channel::Color => {
                return Err(Refusal::HostRequired(HostRoute::ChannelSwitch));
            }
            RowAction::LeaveTile if !self.state.tile_chosen => return Err(Refusal::NoChange),
            RowAction::LeaveTile => return Ok(ModelCall::LeaveCurrentTile),
            RowAction::TapVisibility => CoreCall::TapVisibility(id),
            RowAction::HoldVisibility => CoreCall::HoldVisibility(id),
            RowAction::Fold(_) if row.kind != Kind::Group => return Err(Refusal::WrongKind),
            RowAction::Fold(closed) => CoreCall::Fold(id, *closed),
            RowAction::Rename(_) | RowAction::Ungroup if row.locked => return Err(Refusal::Locked),
            RowAction::Rename(name) if name.trim().is_empty() => return Err(Refusal::InvalidValue),
            RowAction::Rename(name) => CoreCall::Rename(id, name.clone()),
            RowAction::Ungroup if row.kind != Kind::Group => return Err(Refusal::WrongKind),
            RowAction::Ungroup => CoreCall::Ungroup(id),
            RowAction::Opacity(_) | RowAction::Blend(_) if row.kind == Kind::Mask => return Err(Refusal::WrongKind),
            RowAction::Opacity(value) if !value.is_finite() || !(0.0..=1.0).contains(value) => {
                return Err(Refusal::InvalidValue);
            }
            RowAction::Opacity(value) => CoreCall::Opacity(id, *value),
            RowAction::Blend(blend) if !self.state.blends.iter().any(|m| m.id == *blend) => {
                return Err(Refusal::InvalidValue);
            }
            RowAction::Blend(blend) => CoreCall::Blend(id, *blend),
            RowAction::ToggleLock => CoreCall::Lock(id, !row.locked),
            RowAction::AddMask if row.kind != Kind::Paint => return Err(Refusal::WrongKind),
            RowAction::AddMask if self.masked.contains(&id) => return Err(Refusal::MaskExists),
            RowAction::AddMask if !self.state.can_add => return Err(Refusal::Capacity),
            RowAction::AddMask => CoreCall::AddMask(id),
            RowAction::Host(route) => return Err(Refusal::HostRequired(*route)),
        }))
    }

    pub fn row_enabled(&self, key: RowKey, action: &RowAction) -> Result<(), Refusal> {
        self.row_call(key, action).map(|_| ())
    }

    pub fn row_request(&self, key: RowKey, action: RowAction) -> Result<Request, Refusal> {
        Ok(Request { stamp: self.stamp, call: self.row_call(key, &action)? })
    }

    pub fn panel_enabled(&self, action: PanelAction) -> Result<(), Refusal> {
        self.panel_request(action).map(|_| ())
    }

    pub fn panel_request(&self, action: PanelAction) -> Result<Request, Refusal> {
        self.base()?;
        let call = match action {
            PanelAction::AddPaint if !self.state.can_add => return Err(Refusal::Capacity),
            PanelAction::AddPaint => CoreCall::AddPaint,
            PanelAction::PickAllLayers => CoreCall::PickAll,
            PanelAction::GroupPicked if !self.state.layers.iter().any(|r| r.picked) => return Err(Refusal::NoChange),
            PanelAction::GroupPicked => CoreCall::GroupPicked,
            PanelAction::Undo if !self.state.can_undo => return Err(Refusal::NoHistory),
            PanelAction::Redo if !self.state.can_redo => return Err(Refusal::NoHistory),
            PanelAction::Undo | PanelAction::Redo => return Err(Refusal::HostRequired(HostRoute::History)),
            PanelAction::Host(route) => return Err(Refusal::HostRequired(route)),
        };
        Ok(Request { stamp: self.stamp, call: ModelCall::Layer(call) })
    }
}

static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);

pub struct Inspector<S: ModelSource> {
    source: Weak<S>,
    owner: u64,
    epoch: u64,
    snapshot: Option<Arc<Snapshot>>,
    _thread_affinity: PhantomData<Rc<()>>,
}

impl<S: ModelSource> Inspector<S> {
    pub fn new(source: &Arc<S>) -> Result<Self, Refusal> {
        let owner = loop {
            let old = NEXT_OWNER.load(Ordering::Relaxed);
            let next = old.checked_add(1).ok_or(Refusal::Exhausted)?;
            if NEXT_OWNER.compare_exchange_weak(old, next, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                break old;
            }
        };
        Ok(Self { source: Arc::downgrade(source), owner, epoch: 0, snapshot: None, _thread_affinity: PhantomData })
    }

    pub fn invalidate(&mut self) {
        self.snapshot = None;
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_deref()
    }

    /// Immutable presentation receipt only. The scoped model source, its
    /// thread-affine Inspector and execution authority stay on the document
    /// owner. A request issued from this receipt still needs the original
    /// inspector's exact epoch and fresh scope/readback.
    pub fn shared_snapshot(&self) -> Option<Arc<Snapshot>> {
        self.snapshot.clone()
    }

    pub fn refresh(&mut self, context: Context) -> Result<&Snapshot, Refusal> {
        let state = self.source.upgrade().ok_or(Refusal::Stale).and_then(|source| source.read_model());
        let state = match state {
            Ok(value) => value,
            Err(refused) => {
                self.invalidate();
                return Err(refused);
            }
        };
        if self.snapshot.as_ref().is_none_or(|snap| snap.state != state || snap.context != context) {
            self.invalidate();
            self.epoch = self.epoch.checked_add(1).ok_or(Refusal::Exhausted)?;
            self.snapshot =
                Some(Arc::new(Snapshot::new(Stamp { owner: self.owner, epoch: self.epoch }, state, context)?));
        }
        self.snapshot.as_deref().ok_or(Refusal::Stale)
    }

    pub fn execute(&mut self, request: Request, context: Context) -> Outcome {
        self.execute_guarded(request, context, |_, _| Ok(()))
    }

    /// One borrowed check after the exact reread and immediately before
    /// the original call. A refusal consumes the review without an effect.
    pub(crate) fn execute_guarded(
        &mut self,
        request: Request,
        context: Context,
        admit: impl FnOnce(&ReadModel, &ModelCall) -> Result<(), Refusal>,
    ) -> Outcome {
        if context != Context::Ready {
            self.invalidate();
            return Outcome::Refused(Refusal::Busy);
        }
        let Some(source) = self.source.upgrade() else {
            self.invalidate();
            return Outcome::Refused(Refusal::Stale);
        };
        let Some(snap) = self.snapshot.as_ref().filter(|snap| snap.stamp == request.stamp) else {
            return Outcome::Refused(Refusal::Stale);
        };
        let before = match source.read_model() {
            Ok(value) if value == snap.state && !value.placing => value,
            other => {
                self.invalidate();
                return Outcome::Refused(other.err().unwrap_or(Refusal::Stale));
            }
        };
        self.invalidate();
        // Calls that change only a mesh/look/tile have void APIs in the
        // core. They need exact readback to qualify as applied. For bool
        // layer commands we still verify the same material owner survives.
        let call = request.call.clone();
        if let Err(refused) = admit(&before, &call) {
            return Outcome::Refused(refused);
        }
        if let Err(refused) = source.apply_model(call) {
            return Outcome::Refused(refused);
        }
        match source.read_model() {
            Ok(after) if verified(&before, &after, &request.call) => Outcome::Applied,
            _ => Outcome::Uncertain,
        }
    }
}

fn verified(before: &ReadModel, after: &ReadModel, call: &ModelCall) -> bool {
    if before.scope != after.scope || before.flat != after.flat || after.placing {
        return false;
    }
    let mesh = |index| usize::try_from(index).ok().and_then(|i| after.meshes.get(i));
    let part = |index| usize::try_from(index).ok().and_then(|i| after.parts.get(i));
    match *call {
        ModelCall::PickMesh(index) => after.active_meshes.as_slice() == [index],
        ModelCall::PickMore(index) => {
            let mut wanted = before.active_meshes.clone();
            if wanted.contains(&index) {
                wanted.retain(|&i| i != index);
            } else {
                wanted.push(index);
            }
            after.active_meshes == wanted
        }
        ModelCall::MeshLocked(index, on) => mesh(index).is_some_and(|m| m.locked == on),
        ModelCall::MeshHidden(index, on) => mesh(index).is_some_and(|m| m.hidden == on),
        ModelCall::MaterialLocked(index, on) => part(index).is_some_and(|m| m.locked == on),
        ModelCall::MaterialHidden(index, on) => part(index).is_some_and(|m| m.hidden == on),
        ModelCall::ChooseCurrentTile(channel) => {
            channel == after.scope.channel
                && after.tile_chosen
                && before.layers.iter().find(|r| r.current).map(|r| r.id)
                    == after.layers.iter().find(|r| r.current).map(|r| r.id)
        }
        ModelCall::LeaveCurrentTile => !after.tile_chosen && after.scope.channel == Channel::Color,
        ModelCall::Layer(_) => true,
    }
}

#[cfg(feature = "core-adapter")]
mod actual {
    use super::*;
    use crate::layers_panel::LayerSource;
    use menrva_core::{CanvasSession, blend_modes};

    fn scope(session: &CanvasSession) -> Result<Scope, Refusal> {
        Ok(Scope {
            part: session.texture_set(),
            channel: Channel::from_id(session.model_channel()).ok_or(Refusal::Inconsistent)?,
        })
    }

    impl ModelSource for CanvasSession {
        fn read_model(&self) -> Result<ReadModel, Refusal> {
            let before = self.info();
            let active = scope(self)?;
            let model = self.model_info().ok_or(Refusal::NoModel)?;
            let active_meshes = self.active_submeshes();
            let tile_chosen = self.channel_tile_chosen();
            let flat = self.model_flat();
            let placing = self.model_picture_box().is_some();
            let hidden_parts = self.texture_sets_hidden();
            let locked_parts = self.texture_sets_locked();
            let hidden_meshes = self.submeshes_hidden();
            let locked_meshes = self.submeshes_locked();
            let capacity = self.texture_set_stats();
            if [hidden_parts.len(), locked_parts.len(), capacity.len()]
                .into_iter()
                .any(|len| len != model.texture_sets.len())
                || [hidden_meshes.len(), locked_meshes.len()].into_iter().any(|len| len != model.submeshes.len())
            {
                return Err(Refusal::Inconsistent);
            }
            let layers: Vec<LayerRow> = self.layers().into_iter().map(LayerRow::from).collect();
            let max = capacity.get(valid_index(active.part)?).ok_or(Refusal::Inconsistent)?.maximum;
            let count = layers.iter().filter(|row| row.kind != Kind::Group).count();
            let can_add = u32::try_from(count).is_ok_and(|count| count < max);
            let solo = self.solo();
            let after = self.info();
            if before.revision != after.revision
                || before.can_undo != after.can_undo
                || before.can_redo != after.can_redo
                || scope(self)? != active
                || self.active_submeshes() != active_meshes
                || self.channel_tile_chosen() != tile_chosen
                || self.model_flat() != flat
                || self.model_picture_box().is_some() != placing
                || self.model_info().as_ref() != Some(&model)
            {
                return Err(Refusal::Stale);
            }
            Ok(ReadModel {
                revision: after.revision,
                scope: active,
                parts: model
                    .texture_sets
                    .into_iter()
                    .zip(hidden_parts)
                    .zip(locked_parts)
                    .map(|((name, hidden), locked)| Part { name, hidden, locked })
                    .collect(),
                meshes: model
                    .submeshes
                    .into_iter()
                    .zip(hidden_meshes)
                    .zip(locked_meshes)
                    .map(|((m, hidden), locked)| Mesh { name: m.name, part: m.texture_set, hidden, locked })
                    .collect(),
                active_meshes,
                layers,
                blends: blend_modes().into_iter().map(|m| BlendChoice { id: m.id, label: m.label }).collect(),
                solo,
                tile_chosen,
                flat,
                placing,
                can_add,
                can_undo: after.can_undo,
                can_redo: after.can_redo,
            })
        }

        fn apply_model(&self, call: ModelCall) -> Result<(), Refusal> {
            // This method is only called by the serialized Inspector after
            // fresh exact scope admission. No use of set_model_texture,
            // replace_material_map, channel switching or independent pixel
            // copies. The normal layer adapter keeps the actual core's menu
            // checks and history behavior.
            match call {
                ModelCall::PickMesh(index) => self.pick_submesh(index),
                ModelCall::PickMore(index) => {
                    if !self.pick_more_submeshes(index) {
                        return Err(Refusal::Core(LayerError::CoreRefused));
                    }
                }
                ModelCall::MeshLocked(index, on) => self.set_submesh_locked(index, on),
                ModelCall::MeshHidden(index, on) => self.set_submesh_hidden(index, on),
                ModelCall::MaterialLocked(index, on) => self.set_texture_set_locked(index, on),
                ModelCall::MaterialHidden(index, on) => self.set_texture_set_hidden(index, on),
                ModelCall::ChooseCurrentTile(channel) => self.choose_channel_tile(channel.id()),
                ModelCall::LeaveCurrentTile => self.leave_channel_tiles(),
                ModelCall::Layer(call) => LayerSource::apply(self, call).map_err(Refusal::Core)?,
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
    use super::*;
    use std::sync::Mutex;

    fn layer(id: u64, kind: Kind, parent: Option<u64>, depth: u32) -> LayerRow {
        LayerRow {
            id,
            name: "identical".into(),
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

    fn model() -> ReadModel {
        ReadModel {
            revision: 5,
            scope: Scope { part: 0, channel: Channel::Color },
            parts: vec![
                Part { name: "material".into(), hidden: false, locked: false },
                Part { name: "material".into(), hidden: false, locked: false },
            ],
            meshes: vec![
                Mesh { name: "mesh".into(), part: 0, hidden: false, locked: false },
                Mesh { name: "mesh".into(), part: 1, hidden: false, locked: false },
                Mesh { name: "mesh".into(), part: 0, hidden: false, locked: false },
            ],
            active_meshes: vec![0],
            layers: vec![
                layer(4, Kind::Group, None, 0),
                layer(3, Kind::Mask, Some(2), 1),
                layer(2, Kind::Paint, Some(4), 1),
                layer(1, Kind::Paint, None, 0),
            ],
            blends: vec![BlendChoice { id: 7, label: "Normal".into() }],
            solo: None,
            tile_chosen: false,
            flat: false,
            placing: false,
            can_add: true,
            can_undo: true,
            can_redo: false,
        }
    }

    struct Spy {
        model: Mutex<ReadModel>,
        calls: Mutex<Vec<ModelCall>>,
        unchanged: Mutex<bool>,
        refuse: Mutex<bool>,
    }

    impl Spy {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                model: Mutex::new(model()),
                calls: Mutex::new(Vec::new()),
                unchanged: Mutex::new(false),
                refuse: Mutex::new(false),
            })
        }
    }

    impl ModelSource for Spy {
        fn read_model(&self) -> Result<ReadModel, Refusal> {
            Ok(self.model.lock().unwrap().clone())
        }

        fn apply_model(&self, call: ModelCall) -> Result<(), Refusal> {
            self.calls.lock().unwrap().push(call.clone());
            if *self.refuse.lock().unwrap() {
                return Err(Refusal::Core(LayerError::CoreRefused));
            }
            if *self.unchanged.lock().unwrap() {
                return Ok(());
            }
            let mut s = self.model.lock().unwrap();
            match call {
                ModelCall::PickMesh(index) => s.active_meshes = vec![index],
                ModelCall::PickMore(index) => {
                    if s.active_meshes.contains(&index) {
                        s.active_meshes.retain(|&i| i != index);
                    } else {
                        s.active_meshes.push(index);
                    }
                }
                ModelCall::MeshLocked(i, on) => s.meshes[i as usize].locked = on,
                ModelCall::MeshHidden(i, on) => s.meshes[i as usize].hidden = on,
                ModelCall::MaterialLocked(i, on) => s.parts[i as usize].locked = on,
                ModelCall::MaterialHidden(i, on) => s.parts[i as usize].hidden = on,
                ModelCall::ChooseCurrentTile(_) => s.tile_chosen = true,
                ModelCall::LeaveCurrentTile => s.tile_chosen = false,
                ModelCall::Layer(_) => (),
            }
            Ok(())
        }
    }

    fn material(s: &Snapshot, part: u32) -> MaterialKey {
        s.materials().find(|m| m.key.part() == part).unwrap().key
    }

    fn mesh(s: &Snapshot, part: u32, index: u32) -> MeshKey {
        s.meshes(material(s, part)).unwrap().find(|row| row.key.index() == index).unwrap().key
    }

    fn row(s: &Snapshot, id: u64) -> RowKey {
        s.rows(material(s, s.scope().part)).unwrap().find(|row| row.key.layer() == id).unwrap().key
    }

    #[test]
    fn shared_model_receipt_transports_only_immutable_snapshot_and_original_request() {
        fn send<T: Send>() {}
        fn send_sync<T: Send + Sync>() {}
        send::<Request>();
        send_sync::<Snapshot>();

        let src = Spy::new();
        let mut owner = Inspector::new(&src).unwrap();
        owner.refresh(Context::Ready).unwrap();
        let published = owner.shared_snapshot().unwrap();
        owner.refresh(Context::Ready).unwrap();
        assert!(Arc::ptr_eq(&published, &owner.shared_snapshot().unwrap()));

        // A separate presentation thread sees the exact originally issued
        // immutable scope, not the source or a freshly resolved row/mesh.
        let receipt = Arc::clone(&published);
        let (request, duplicate) = std::thread::spawn(move || {
            assert_eq!(receipt.scope(), Scope { part: 0, channel: Channel::Color });
            let key = mesh(&receipt, 0, 2);
            (
                receipt.mesh_request(key, MeshAction::PickMore).unwrap(),
                receipt.mesh_request(key, MeshAction::PickMore).unwrap(),
            )
        })
        .join()
        .unwrap();

        assert_eq!(owner.execute(request, Context::Ready), Outcome::Applied);
        assert!(owner.shared_snapshot().is_none());
        assert_eq!(owner.execute(duplicate, Context::Ready), Outcome::Refused(Refusal::Stale));
        assert_eq!(published.active_meshes(), &[0]);
        owner.refresh(Context::Ready).unwrap();
        let fresh = owner.shared_snapshot().unwrap();
        assert!(!Arc::ptr_eq(&published, &fresh));
        assert_eq!(fresh.active_meshes(), &[0, 2]);
        assert_eq!(src.calls.lock().unwrap().as_slice(), &[ModelCall::PickMore(2)]);
    }

    #[test]
    fn losing_admission_during_identical_model_reread_spends_review_without_effect() -> Result<(), Refusal> {
        use std::sync::atomic::AtomicBool;
        struct Observed {
            source: Arc<Spy>,
            reread: AtomicBool,
        }
        impl ModelSource for Observed {
            fn read_model(&self) -> Result<ReadModel, Refusal> {
                let state = self.source.read_model()?;
                self.reread.store(true, Ordering::Release);
                Ok(state)
            }
            fn apply_model(&self, call: ModelCall) -> Result<(), Refusal> {
                self.source.apply_model(call)
            }
        }
        let observed = Arc::new(Observed { source: Spy::new(), reread: AtomicBool::new(false) });
        let mut owner = Inspector::new(&observed)?;
        let s = owner.refresh(Context::Ready)?;
        let key = material(s, 0);
        let first = s.material_request(key, MaterialAction::SetHidden(true))?;
        let duplicate = s.material_request(key, MaterialAction::SetHidden(true))?;
        observed.reread.store(false, Ordering::Release);
        let mut checked = 0;
        let result = owner.execute_guarded(first, Context::Ready, |state, call| {
            checked += 1;
            assert_eq!(state.scope.part, 0);
            assert_eq!(call, &ModelCall::MaterialHidden(0, true));
            if observed.reread.load(Ordering::Acquire) { Err(Refusal::Busy) } else { Ok(()) }
        });
        assert_eq!(checked, 1);
        assert_eq!(result, Outcome::Refused(Refusal::Busy));
        assert!(owner.shared_snapshot().is_none());
        assert_eq!(owner.execute(duplicate, Context::Ready), Outcome::Refused(Refusal::Stale));
        assert!(observed.source.calls.lock().map_err(|_| Refusal::Busy)?.is_empty());
        Ok(())
    }

    #[test]
    fn claimed_model_effect_with_lost_readback_is_uncertain_and_never_retried() {
        use std::sync::atomic::AtomicBool;

        // The existing pure source fixture records the admitted effect. A
        // lost readback AFTER that call is different from a pre-call refusal.
        struct LostReadback {
            source: Arc<Spy>,
            available: AtomicBool,
        }
        impl ModelSource for LostReadback {
            fn read_model(&self) -> Result<ReadModel, Refusal> {
                if !self.available.load(Ordering::Relaxed) {
                    return Err(Refusal::Stale);
                }
                self.source.read_model()
            }
            fn apply_model(&self, call: ModelCall) -> Result<(), Refusal> {
                self.source.apply_model(call)?;
                self.available.store(false, Ordering::Relaxed);
                Ok(())
            }
        }
        let source = Arc::new(LostReadback { source: Spy::new(), available: AtomicBool::new(true) });
        let mut owner = Inspector::new(&source).unwrap();
        owner.refresh(Context::Ready).unwrap();
        let old = owner.shared_snapshot().unwrap();
        let key = mesh(&old, 0, 2);
        let (request, duplicate) = std::thread::spawn({
            let old = Arc::clone(&old);
            move || {
                (
                    old.mesh_request(key, MeshAction::SetHidden(true)).unwrap(),
                    old.mesh_request(key, MeshAction::SetHidden(true)).unwrap(),
                )
            }
        })
        .join()
        .unwrap();

        assert_eq!(owner.execute(request, Context::Ready), Outcome::Uncertain);
        assert!(owner.shared_snapshot().is_none());
        assert_eq!(owner.execute(duplicate, Context::Ready), Outcome::Refused(Refusal::Stale));
        assert!(matches!(owner.refresh(Context::Ready), Err(Refusal::Stale)));
        assert!(owner.shared_snapshot().is_none());
        assert_eq!(source.source.calls.lock().unwrap().as_slice(), &[ModelCall::MeshHidden(2, true)]);

        source.available.store(true, Ordering::Relaxed);
        owner.refresh(Context::Ready).unwrap();
        let fresh = owner.shared_snapshot().unwrap();
        assert!(!Arc::ptr_eq(&old, &fresh));
        assert_eq!(fresh.scope(), old.scope());
        assert!(!old.mesh(key).unwrap().hidden);
        assert!(fresh.mesh(key).unwrap().hidden);
        assert_eq!(fresh.mesh_enabled(key, MeshAction::SetHidden(true)), Err(Refusal::NoChange));
        assert_eq!(source.source.calls.lock().unwrap().as_slice(), &[ModelCall::MeshHidden(2, true)]);
    }

    #[test]
    fn detached_model_receipt_cannot_reauthorize_after_changed_scope_or_explicit_invalidation() {
        let src = Spy::new();
        let mut owner = Inspector::new(&src).unwrap();
        owner.refresh(Context::Ready).unwrap();
        let old = owner.shared_snapshot().unwrap();
        let request = std::thread::spawn({
            let receipt = Arc::clone(&old);
            move || receipt.row_request(row(&receipt, 1), RowAction::Rename("old channel".into())).unwrap()
        })
        .join()
        .unwrap();
        // Real channel changes can keep local layer IDs and revision intact.
        src.model.lock().unwrap().scope.channel = Channel::Roughness;
        assert_eq!(owner.execute(request, Context::Ready), Outcome::Refused(Refusal::Stale));
        assert!(owner.shared_snapshot().is_none());
        assert_eq!(old.scope().channel, Channel::Color);
        owner.refresh(Context::Ready).unwrap();
        let current = owner.shared_snapshot().unwrap();
        assert_eq!(current.scope().channel, Channel::Roughness);
        assert_ne!(row(&old, 1), row(&current, 1));

        // Even with no further metadata change a revoked publication's
        // delayed return is not authority for the freshly issued epoch.
        owner.invalidate();
        owner.refresh(Context::Ready).unwrap();
        let fresh = owner.shared_snapshot().unwrap();
        assert!(!Arc::ptr_eq(&current, &fresh));
        let delayed = current.row_request(row(&current, 1), RowAction::Opacity(0.4)).unwrap();
        assert_eq!(owner.execute(delayed, Context::Ready), Outcome::Refused(Refusal::Stale));
        assert!(src.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn duplicate_labels_and_shared_material_keep_real_mesh_indices_one_stack_and_semantic_owners() {
        let src = Spy::new();
        let mut panel = Inspector::new(&src).unwrap();
        let snap = panel.refresh(Context::Ready).unwrap();
        let shared = material(snap, 0);
        let different = material(snap, 1);
        assert_ne!(shared, different);
        let meshes: Vec<_> = snap.meshes(shared).unwrap().collect();
        assert_eq!(meshes.iter().map(|m| m.key.index()).collect::<Vec<_>>(), [0, 2]);
        assert_ne!(meshes[0].key, meshes[1].key);
        assert!(meshes[0].picked && meshes[0].intended && !meshes[1].intended);
        let rows: Vec<_> = snap.rows(shared).unwrap().collect();
        assert_eq!(rows.iter().map(|r| r.key.layer()).collect::<Vec<_>>(), [4, 3, 2, 1]);
        assert!(rows.iter().all(|r| r.material_shared && r.label.contains("shared by meshes")));
        assert_eq!(rows[0].parent, RowParent::Material(shared));
        assert_eq!(rows[1].parent, RowParent::MaskOf(rows[2].key));
        assert_eq!(rows[2].parent, RowParent::Group(rows[0].key));
        assert_eq!(snap.rows(different).err(), Some(Refusal::WrongScope));
        assert_eq!(rows[1].level, 3);
        let stable = rows[2].key;
        src.model.lock().unwrap().layers[0].collapsed = true;
        let snap = panel.refresh(Context::Ready).unwrap();
        assert_eq!(snap.rows(shared).unwrap().count(), 2);
        assert_eq!(snap.row_request(stable, RowAction::Select).err(), Some(Refusal::Collapsed));
    }

    #[test]
    fn foreign_mesh_material_and_same_local_layer_id_in_another_part_are_never_authority() {
        let src = Spy::new();
        let mut first = Inspector::new(&src).unwrap();
        let mut second = Inspector::new(&src).unwrap();
        let a = first.refresh(Context::Ready).unwrap();
        let m = mesh(a, 0, 2);
        let r = row(a, 1);
        let request = a.mesh_request(m, MeshAction::PickOnly).unwrap();
        let b = second.refresh(Context::Ready).unwrap();
        assert_eq!(b.mesh_request(m, MeshAction::PickOnly).err(), Some(Refusal::ForeignOwner));
        assert_eq!(b.row_request(r, RowAction::Rename("wrong".into())).err(), Some(Refusal::ForeignOwner));
        assert_eq!(second.execute(request, Context::Ready), Outcome::Refused(Refusal::Stale));
        let before = first.snapshot().unwrap();
        let stale = before.row_request(r, RowAction::Rename("old part".into())).unwrap();
        {
            let mut state = src.model.lock().unwrap();
            state.scope.part = 1;
            state.active_meshes = vec![1];
        }
        assert_eq!(first.execute(stale, Context::Ready), Outcome::Refused(Refusal::Stale));
        let now = first.refresh(Context::Ready).unwrap();
        assert_ne!(row(now, 1), r);
        assert_eq!(now.row_request(r, RowAction::Select).err(), Some(Refusal::WrongScope));
        assert!(src.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn channel_change_without_revision_change_and_model_flat_transition_invalidate_pending_actions() {
        let src = Spy::new();
        let mut panel = Inspector::new(&src).unwrap();
        let snap = panel.refresh(Context::Ready).unwrap();
        let color = row(snap, 1);
        let stale = snap.row_request(color, RowAction::Opacity(0.4)).unwrap();
        src.model.lock().unwrap().scope.channel = Channel::Roughness;
        assert_eq!(panel.execute(stale, Context::Ready), Outcome::Refused(Refusal::Stale));
        let snap = panel.refresh(Context::Ready).unwrap();
        let rough = row(snap, 1);
        assert_ne!(color.element_id(), rough.element_id());
        assert_eq!(snap.row_request(color, RowAction::Select).err(), Some(Refusal::WrongScope));
        let stale = snap.row_request(rough, RowAction::TapVisibility).unwrap();
        src.model.lock().unwrap().flat = true;
        assert_eq!(panel.execute(stale, Context::Ready), Outcome::Refused(Refusal::Stale));
        assert!(src.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn only_current_active_tile_is_a_direct_action_other_roles_require_the_real_color_host() {
        let src = Spy::new();
        let mut panel = Inspector::new(&src).unwrap();
        let snap = panel.refresh(Context::Ready).unwrap();
        let active = row(snap, 1);
        let other = row(snap, 2);
        let tiles = snap.tiles(active).unwrap();
        assert_eq!(tiles[0].enable, Ok(()));
        assert_eq!(tiles[1].enable, Err(Refusal::HostRequired(HostRoute::ChannelSwitch)));
        assert!(!tiles.iter().any(|t| t.selected));
        assert_eq!(
            snap.row_request(other, RowAction::ChooseTile(Channel::Color)).err(),
            Some(Refusal::HostRequired(HostRoute::SelectThenChooseTile))
        );
        let request = snap.row_request(active, RowAction::ChooseTile(Channel::Color)).unwrap();
        assert_eq!(panel.execute(request, Context::Ready), Outcome::Applied);
        let snap = panel.refresh(Context::Ready).unwrap();
        assert!(snap.tiles(active).unwrap()[0].selected);
        assert_eq!(
            snap.row_request(other, RowAction::Select).err(),
            Some(Refusal::HostRequired(HostRoute::LeaveTilesForRow))
        );
        let request = snap.row_request(active, RowAction::LeaveTile).unwrap();
        assert_eq!(panel.execute(request, Context::Ready), Outcome::Applied);
        assert_eq!(
            src.calls.lock().unwrap().as_slice(),
            &[ModelCall::ChooseCurrentTile(Channel::Color), ModelCall::LeaveCurrentTile]
        );
    }

    #[test]
    fn same_part_mesh_selection_and_real_flag_changes_acknowledge_only_verified_readback() {
        let src = Spy::new();
        let mut panel = Inspector::new(&src).unwrap();
        let snap = panel.refresh(Context::Ready).unwrap();
        let chosen = mesh(snap, 0, 0);
        let more = mesh(snap, 0, 2);
        let other = mesh(snap, 1, 1);
        assert_eq!(snap.mesh_request(chosen, MeshAction::PickMore).err(), Some(Refusal::LastPick));
        assert_eq!(snap.mesh_request(other, MeshAction::PickMore).err(), Some(Refusal::WrongScope));
        assert_eq!(
            snap.mesh_request(other, MeshAction::PickOnly).err(),
            Some(Refusal::HostRequired(HostRoute::TextureSetSwitch))
        );
        let request = snap.mesh_request(more, MeshAction::PickMore).unwrap();
        assert_eq!(panel.execute(request, Context::Ready), Outcome::Applied);
        let snap = panel.refresh(Context::Ready).unwrap();
        assert_eq!(snap.active_meshes(), &[0, 2]);
        let lock = snap.mesh_request(more, MeshAction::SetLocked(true)).unwrap();
        assert_eq!(panel.execute(lock, Context::Ready), Outcome::Applied);
        let snap = panel.refresh(Context::Ready).unwrap();
        let part = material(snap, 0);
        let hide = snap.material_request(part, MaterialAction::SetHidden(true)).unwrap();
        assert_eq!(panel.execute(hide, Context::Ready), Outcome::Applied);
        let snap = panel.refresh(Context::Ready).unwrap();
        assert!(snap.meshes(part).unwrap().all(|m| m.effectively_hidden));
        let refused = snap.mesh_request(chosen, MeshAction::SetHidden(true)).unwrap();
        *src.unchanged.lock().unwrap() = true;
        assert_eq!(panel.execute(refused, Context::Ready), Outcome::Uncertain);
        assert_eq!(src.calls.lock().unwrap().len(), 4);
        assert!(panel.snapshot().is_none());
    }

    #[test]
    fn destructive_map_write_history_native_preview_and_cancel_never_dispatch() {
        let src = Spy::new();
        let mut panel = Inspector::new(&src).unwrap();
        let snap = panel.refresh(Context::Ready).unwrap();
        let key = row(snap, 1);
        for route in [
            HostRoute::SharedDeleteReview,
            HostRoute::DeleteOrClear,
            HostRoute::ReplaceMaterialMap,
            HostRoute::DragOrMerge,
            HostRoute::Duplicate,
            HostRoute::MaterialBrush,
            HostRoute::NativePreview,
            HostRoute::LiveOpacityBlend,
            HostRoute::ModelFlatTransition,
            HostRoute::PluginTextFilter,
            HostRoute::Clipboard,
        ] {
            assert_eq!(snap.row_request(key, RowAction::Host(route)).err(), Some(Refusal::HostRequired(route)));
        }
        assert_eq!(snap.panel_request(PanelAction::Undo).err(), Some(Refusal::HostRequired(HostRoute::History)));
        assert_eq!(snap.panel_request(PanelAction::Redo).err(), Some(Refusal::NoHistory));
        let cancellation = snap.row_request(key, RowAction::Rename("don't save".into())).unwrap();
        assert_eq!(cancellation.cancel(), Outcome::Cancelled);
        let request = snap.row_request(key, RowAction::Opacity(0.2)).unwrap();
        assert_eq!(panel.execute(request, Context::Busy), Outcome::Refused(Refusal::Busy));
        let snap = panel.refresh(Context::Ready).unwrap();
        let old = snap.row_request(key, RowAction::Rename("stale row".into())).unwrap();
        src.model.lock().unwrap().layers[3].id = 8;
        assert_eq!(panel.execute(old, Context::Ready), Outcome::Refused(Refusal::Stale));
        assert!(src.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn actual_scoped_layer_calls_are_not_optimistic_and_single_use() {
        let src = Spy::new();
        let mut panel = Inspector::new(&src).unwrap();
        let snap = panel.refresh(Context::Ready).unwrap();
        let id = row(snap, 1);
        let one = snap.row_request(id, RowAction::Rename("specific".into())).unwrap();
        let two = snap.row_request(id, RowAction::Rename("specific".into())).unwrap();
        assert_eq!(panel.execute(one, Context::Ready), Outcome::Applied);
        assert_eq!(panel.execute(two, Context::Ready), Outcome::Refused(Refusal::Stale));
        let snap = panel.refresh(Context::Ready).unwrap();
        let opacity = snap.row_request(id, RowAction::Opacity(0.42)).unwrap();
        *src.refuse.lock().unwrap() = true;
        assert_eq!(panel.execute(opacity, Context::Ready), Outcome::Refused(Refusal::Core(LayerError::CoreRefused)));
        assert_eq!(
            src.calls.lock().unwrap().as_slice(),
            &[ModelCall::Layer(CoreCall::Rename(1, "specific".into())), ModelCall::Layer(CoreCall::Opacity(1, 0.42))]
        );
        let snap = panel.refresh(Context::Ready).unwrap();
        assert_eq!(snap.row_request(id, RowAction::Opacity(f32::NAN)).err(), Some(Refusal::InvalidValue));
        assert_eq!(snap.row_request(row(snap, 2), RowAction::AddMask).err(), Some(Refusal::MaskExists));
    }

    #[test]
    fn inconsistent_model_scope_fails_closed_and_placement_blocks_actual_authority() {
        let src = Spy::new();
        let mut panel = Inspector::new(&src).unwrap();
        panel.refresh(Context::Ready).unwrap();
        src.model.lock().unwrap().active_meshes = vec![1];
        assert_eq!(panel.refresh(Context::Ready).err(), Some(Refusal::Inconsistent));
        assert!(panel.snapshot().is_none());
        src.model.lock().unwrap().active_meshes = vec![0];
        src.model.lock().unwrap().placing = true;
        let snap = panel.refresh(Context::Ready).unwrap();
        assert_eq!(snap.panel_request(PanelAction::AddPaint).err(), Some(Refusal::Busy));
        assert!(src.calls.lock().unwrap().is_empty());
    }
}

/// Real optional-core tests share a tiny unshown three-mesh OBJ. No renderer
/// or GPU is attached, so these are metadata/admission, not history tests.
#[cfg(all(test, feature = "core-adapter"))]
#[allow(clippy::unwrap_used)]
fn actual_three_mesh_model() -> Arc<menrva_core::CanvasSession> {
    use menrva_core::CanvasSession;
    let obj = b"v 0 0 0\nv 1 0 0\nv 0 1 0\n\
        v 2 0 0\nv 3 0 0\nv 2 1 0\n\
        v 4 0 0\nv 5 0 0\nv 4 1 0\n\
        vt 0 0\nvt 1 0\nvt 0 1\n\
        o Twin\nusemtl Shared\nf 1/1 2/2 3/3\n\
        o Peer\nf 4/1 5/2 6/3\n\
        o Twin\nusemtl Separate\nf 7/1 8/2 9/3\n";
    CanvasSession::open_model(obj.to_vec(), "owners.obj".into(), Vec::new(), "Owners".into(), 64).unwrap()
}

#[cfg(all(test, feature = "core-adapter"))]
#[test]
#[allow(clippy::unwrap_used)]
fn actual_model_same_numeric_row_is_not_same_material_or_channel() {
    let session = actual_three_mesh_model();
    session.pick_submesh(0);
    let mut inspector = Inspector::new(&session).unwrap();
    inspector.refresh(Context::Ready).unwrap();
    let receipt = inspector.shared_snapshot().unwrap();
    assert_eq!(receipt.scope(), Scope { part: 0, channel: Channel::Color });
    let part = receipt.materials().find(|m| m.active).unwrap().key;
    let more = std::thread::spawn({
        let receipt = Arc::clone(&receipt);
        move || {
            let other_mesh = receipt.meshes(part).unwrap().find(|m| m.key.index() == 1).unwrap().key;
            receipt.mesh_request(other_mesh, MeshAction::PickMore).unwrap()
        }
    })
    .join()
    .unwrap();
    assert_eq!(inspector.execute(more, Context::Ready), Outcome::Applied);
    assert_eq!(receipt.active_meshes(), &[0]);
    assert_eq!(session.active_submeshes(), [0, 1]);
    let snap = inspector.refresh(Context::Ready).unwrap();
    let first = snap.rows(part).unwrap().find(|r| r.layer.current).unwrap().key;
    let stale = snap.row_request(first, RowAction::Rename("Wrong channel".into())).unwrap();
    session.set_model_channel(1);
    assert_eq!(inspector.execute(stale, Context::Ready), Outcome::Refused(Refusal::Stale));
    let snap = inspector.refresh(Context::Ready).unwrap();
    let roughness = snap.rows(part).unwrap().find(|r| r.layer.current).unwrap().key;
    assert_eq!(roughness.layer(), first.layer());
    assert_ne!(roughness, first);
    let stale = snap.row_request(roughness, RowAction::Rename("Wrong material".into())).unwrap();
    session.pick_submesh(2);
    assert_eq!(session.texture_set(), 1);
    assert_eq!(session.model_channel(), 0);
    assert_eq!(inspector.execute(stale, Context::Ready), Outcome::Refused(Refusal::Stale));
    let snap = inspector.refresh(Context::Ready).unwrap();
    let other = snap.materials().find(|m| m.active).unwrap().key;
    let second = snap.rows(other).unwrap().find(|r| r.layer.current).unwrap().key;
    assert_eq!(second.layer(), first.layer());
    assert_ne!(second, first);
    assert!(session.layers().iter().all(|row| row.name != "Wrong channel" && row.name != "Wrong material"));
}

/// Only the already-qualified same-material look/tile actions: exact original
/// shared snapshot is used to create a request off the document thread, then
/// the same inspector gates the actual core call. No fake history or viewport.
#[cfg(all(test, feature = "core-adapter"))]
#[test]
#[allow(clippy::unwrap_used)]
fn actual_model_same_set_hidden_and_color_tile_readback_revoke_original_receipts() {
    let session = actual_three_mesh_model();
    session.pick_submesh(0);
    let mut inspector = Inspector::new(&session).unwrap();
    inspector.refresh(Context::Ready).unwrap();
    let prior = inspector.shared_snapshot().unwrap();
    let scope = Scope { part: 0, channel: Channel::Color };
    assert_eq!(prior.scope(), scope);
    let active = prior.materials().find(|m| m.active).unwrap().key;
    let foreign = prior.materials().find(|m| !m.active).unwrap().key;
    let foreign_mesh = prior.meshes(foreign).unwrap().next().unwrap().key;
    assert_eq!(
        prior.mesh_enabled(foreign_mesh, MeshAction::PickOnly),
        Err(Refusal::HostRequired(HostRoute::TextureSetSwitch))
    );
    assert_eq!(prior.mesh_enabled(foreign_mesh, MeshAction::PickMore), Err(Refusal::WrongScope));
    let current = prior.rows(active).unwrap().find(|row| row.layer.current).unwrap().key;
    assert_eq!(
        prior.row_enabled(current, &RowAction::ChooseTile(Channel::Roughness)),
        Err(Refusal::HostRequired(HostRoute::ChannelSwitch))
    );

    let (hide, stale_tile) = std::thread::spawn({
        let prior = Arc::clone(&prior);
        move || {
            let peer = prior.meshes(active).unwrap().find(|m| m.key.index() == 1).unwrap().key;
            (
                prior.mesh_request(peer, MeshAction::SetHidden(true)).unwrap(),
                prior.row_request(current, RowAction::ChooseTile(Channel::Color)).unwrap(),
            )
        }
    })
    .join()
    .unwrap();
    assert_eq!(session.submeshes_hidden(), [false, false, false]);
    assert_eq!(inspector.execute(hide, Context::Ready), Outcome::Applied);
    assert_eq!(inspector.execute(stale_tile, Context::Ready), Outcome::Refused(Refusal::Stale));
    assert_eq!(session.submeshes_hidden(), [false, true, false]);
    assert_eq!(session.texture_sets_hidden(), [false, false]);
    assert_eq!(session.active_submeshes(), [0]);
    assert!(!session.channel_tile_chosen());
    assert!(inspector.shared_snapshot().is_none());
    assert!(!prior.meshes(active).unwrap().any(|m| m.mesh.hidden));

    inspector.refresh(Context::Ready).unwrap();
    let fresh = inspector.shared_snapshot().unwrap();
    assert_eq!(fresh.scope(), scope);
    let choose = fresh.row_request(current, RowAction::ChooseTile(Channel::Color)).unwrap();
    assert_eq!(inspector.execute(choose, Context::Ready), Outcome::Applied);
    assert_eq!((session.texture_set(), session.model_channel(), session.channel_tile_chosen()), (0, 0, true));
    inspector.refresh(Context::Ready).unwrap();
    let tile = inspector.shared_snapshot().unwrap();
    assert!(tile.tiles(current).unwrap().iter().any(|t| t.channel == Channel::Color && t.selected));
    let leave = tile.row_request(current, RowAction::LeaveTile).unwrap();
    assert_eq!(inspector.execute(leave, Context::Ready), Outcome::Applied);
    assert_eq!((session.texture_set(), session.model_channel(), session.channel_tile_chosen()), (0, 0, false));
    assert_eq!(session.submeshes_hidden(), [false, true, false]);
    assert_eq!(session.active_submeshes(), [0]);
}
