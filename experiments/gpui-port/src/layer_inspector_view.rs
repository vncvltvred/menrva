//! Reusable concrete GPUI inspector content. Only sealed snapshot tickets
//! leave this view. The native host owns focus lifecycle, session dispatch,
//! history, editor modals, preview rendering, and snapshot refresh.

use crate::{layers_panel as flat, model_layers_panel as model};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

pub enum Ticket {
    Artwork(flat::Request),
    Material(model::Request),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disabled {
    Artwork(flat::Disabled),
    Material(model::Refusal),
    Narrow,
    Boundary,
    ClippingBase,
    EditorHost,
}

impl Disabled {
    pub fn reason(self) -> &'static str {
        use flat::Disabled as A;
        use model::Refusal as M;
        match self {
            Self::Narrow => "Widen the panel to activate controls",
            Self::Boundary => "Already at the limit",
            Self::ClippingBase => "Requires a paint layer below in the same group",
            Self::EditorHost => "Requires the native text editor",
            Self::Artwork(A::Busy) | Self::Material(M::Busy) => "Finish the current edit first",
            Self::Artwork(A::ModelRequiresScope) | Self::Material(M::WrongScope | M::ForeignOwner) => {
                "This control belongs to another material or document"
            }
            Self::Artwork(A::Stale | A::Missing) | Self::Material(M::Stale | M::Missing) => "The document changed",
            Self::Artwork(A::HiddenByGroup) | Self::Material(M::Collapsed) => "Expand the owning group first",
            Self::Artwork(A::InvalidTree) | Self::Material(M::Inconsistent) => "Layer information is inconsistent",
            Self::Artwork(A::InvalidValue) | Self::Material(M::InvalidValue) => "The value is invalid",
            Self::Artwork(A::WrongKind) | Self::Material(M::WrongKind) => "Not available for this layer type",
            Self::Artwork(A::Locked) | Self::Material(M::Locked) => "The layer is locked",
            Self::Artwork(A::AlreadyCurrent) => "This is already the current layer",
            Self::Artwork(A::NoPicks) => "Pick additional layers first",
            Self::Artwork(A::AllSelected) => "All layers are already selected",
            Self::Artwork(A::Capacity) | Self::Material(M::Capacity) => "Layer capacity reached",
            Self::Artwork(A::MaskExists) | Self::Material(M::MaskExists) => "This layer already has a mask",
            Self::Artwork(A::CoreMenu | A::CoreRefused) | Self::Material(M::Core(_)) => "The core refused this action",
            Self::Artwork(A::NoHistory) | Self::Material(M::NoHistory) => "No history step is available",
            Self::Artwork(A::HostRequired(flat::HostRoute::History))
            | Self::Material(M::HostRequired(model::HostRoute::History)) => "Requires the application's history host",
            Self::Artwork(A::HostRequired(flat::HostRoute::DragReorder)) => {
                "This move requires the structural reorder host"
            }
            Self::Artwork(A::HostRequired(_)) => "Requires another application editor",
            Self::Material(M::HostRequired(model::HostRoute::TextureSetSwitch)) => {
                "Switching sets requires the material transition host"
            }
            Self::Material(M::HostRequired(model::HostRoute::ChannelSwitch)) => {
                "Switching channels requires the channel-colour host"
            }
            Self::Material(M::HostRequired(model::HostRoute::SelectThenChooseTile)) => {
                "Select the row through the channel host first"
            }
            Self::Material(M::HostRequired(model::HostRoute::LeaveTilesForRow)) => {
                "Leave the material tile through the channel host first"
            }
            Self::Material(M::HostRequired(_)) => "Requires another model editor",
            Self::Artwork(A::Exhausted) | Self::Material(M::Exhausted) => "Reopen the inspector",
            Self::Material(M::NoModel) => "There is no model open",
            Self::Material(M::LastPick) => "The last mesh pick stays selected",
            Self::Material(M::NoChange) => "Already in this state",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    /// Logical points. Buttons target >=44 points in both axes.
    pub width: u16,
    pub compact: bool,
    pub interactive: bool,
}

impl Geometry {
    pub const TARGET: u16 = 44;

    pub fn new(width: f32) -> Self {
        let width = if width.is_finite() { width.clamp(0.0, f32::from(u16::MAX)) as u16 } else { 0 };
        Self { width, compact: width < 220, interactive: width >= 144 }
    }

    /// Group and mask nesting never squeezes out a 44pt control or a
    /// substantial readable label. The full level lives in semantic text.
    pub fn indent(self, level: u32) -> u16 {
        let max = self.width.saturating_sub(144).min(48);
        u16::try_from(level.saturating_mul(12)).unwrap_or(u16::MAX).min(max)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tokens {
    pub surface: u32,
    pub row: u32,
    pub selected: u32,
    pub picked: u32,
    pub ink: u32,
    pub muted: u32,
    pub edge: u32,
    pub focus: u32,
    pub button: u32,
}

impl Tokens {
    pub const DARK: Self = Self {
        surface: 0x222124,
        row: 0x29272a,
        selected: 0x62323b,
        picked: 0x353b3b,
        ink: 0xece7e2,
        muted: 0xc3b9bc,
        edge: 0x494347,
        focus: 0x50b8aa,
        button: 0x19181a,
    };
}

pub struct Control {
    pub id: String,
    pub title: String,
    pub accessible: String,
    pub disabled: Option<Disabled>,
    pub expanded: Option<bool>,
    pub toggled: Option<bool>,
    ticket: Option<Ticket>,
}

impl Control {
    /// Mouse, keyboard and assistive activation share this same ticket.
    pub fn take(&mut self) -> Option<Ticket> {
        self.ticket.take()
    }
}

fn control(
    geometry: Geometry,
    prefix: &str,
    suffix: &str,
    title: impl Into<String>,
    accessible: impl Into<String>,
    ticket: Result<Ticket, Disabled>,
) -> Control {
    let (ticket, disabled) = if !geometry.interactive {
        (None, Some(Disabled::Narrow))
    } else {
        match ticket {
            Ok(ticket) => (Some(ticket), None),
            Err(reason) => (None, Some(reason)),
        }
    };
    Control {
        id: format!("{prefix}-{suffix}"),
        title: title.into(),
        accessible: accessible.into(),
        disabled,
        expanded: None,
        toggled: None,
        ticket,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Emphasis {
    Normal,
    Picked,
    Current,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Section,
    Row,
}

pub struct Block {
    pub id: String,
    pub title: String,
    pub accessible: String,
    pub details: String,
    pub badges: Vec<&'static str>,
    pub indent: u16,
    pub emphasis: Emphasis,
    pub expanded: Option<bool>,
    pub kind: BlockKind,
    pub controls: Vec<Control>,
    pub children: Vec<Block>,
}

impl Block {
    fn section(id: impl Into<String>, title: impl Into<String>, details: impl Into<String>) -> Self {
        let title = title.into();
        Self {
            id: id.into(),
            accessible: title.clone(),
            title,
            details: details.into(),
            badges: Vec::new(),
            indent: 0,
            emphasis: Emphasis::Normal,
            expanded: None,
            kind: BlockKind::Section,
            controls: Vec::new(),
            children: Vec::new(),
        }
    }
}

pub struct ViewPlan {
    pub id: String,
    pub geometry: Geometry,
    pub blocks: Vec<Block>,
}

impl ViewPlan {
    /// Presentation-only copy for mounted rerenders. Never copy or rebuild
    /// a request: the original contribution already owns those tickets.
    pub fn mounted_visual(&self) -> Self {
        fn copy(block: &Block) -> Block {
            Block {
                id: block.id.clone(),
                title: block.title.clone(),
                accessible: block.accessible.clone(),
                details: block.details.clone(),
                badges: block.badges.clone(),
                indent: block.indent,
                emphasis: block.emphasis,
                expanded: block.expanded,
                kind: block.kind,
                controls: block
                    .controls
                    .iter()
                    .map(|control| Control {
                        id: control.id.clone(),
                        title: control.title.clone(),
                        accessible: control.accessible.clone(),
                        disabled: control.disabled,
                        expanded: control.expanded,
                        toggled: control.toggled,
                        ticket: None,
                    })
                    .collect(),
                children: block.children.iter().map(copy).collect(),
            }
        }
        Self { id: self.id.clone(), geometry: self.geometry, blocks: self.blocks.iter().map(copy).collect() }
    }
}

fn row_title(kind: flat::Kind, data: &flat::LayerRow) -> &'static str {
    match kind {
        flat::Kind::Group => "Group",
        flat::Kind::Mask => "Mask",
        flat::Kind::Paint if data.has_mixed_content() => "Mixed content layer",
        flat::Kind::Paint if data.text => "Text",
        flat::Kind::Paint if data.plugin_kind.is_some() => "Plugin",
        flat::Kind::Paint if data.filter.is_some() => "Filter",
        flat::Kind::Paint => "Paint",
    }
}

/// The artist's own visibility setting is not the effective compositing
/// result. A visible mask can belong to hidden paint, and a visible row
/// can be under a hidden group. Use only already-presented row links;
/// the validated top-first stack places groups before descendants and
/// each mask immediately before its paint owner.
#[derive(Clone, Copy, Default)]
struct HiddenBy {
    group: bool,
    mask_owner: bool,
}

impl HiddenBy {
    fn reasons(self) -> impl Iterator<Item = (&'static str, &'static str)> {
        [
            (self.group, "Hidden by group", ", hidden by group"),
            (self.mask_owner, "Hidden by mask owner", ", hidden by mask owner"),
        ]
        .into_iter()
        .filter_map(|(known, badge, spoken)| known.then_some((badge, spoken)))
    }

    fn describe_control(self, control: &mut Control, data: &flat::LayerRow) {
        control.accessible.push_str(if data.visible { ", visibility set on" } else { ", visibility set off" });
        if data.soloed_out {
            control.accessible.push_str(", excluded by solo");
        }
        for (_, spoken) in self.reasons() {
            control.accessible.push_str(spoken);
        }
    }
}

fn inherited_visibility<'a>(rows: impl Iterator<Item = &'a flat::LayerRow>) -> HashMap<u64, HiddenBy> {
    let mut rows = rows.peekable();
    let mut hidden_groups = HashMap::new();
    let mut inherited = HashMap::new();
    while let Some(row) = rows.next() {
        let owner = if row.kind == flat::Kind::Mask {
            rows.peek().copied().filter(|owner| owner.kind == flat::Kind::Paint && row.parent == Some(owner.id))
        } else {
            None
        };
        let group = if row.kind == flat::Kind::Mask { owner.and_then(|owner| owner.parent) } else { row.parent };
        let hidden = HiddenBy {
            group: group.is_some_and(|id| hidden_groups.get(&id) == Some(&true)),
            mask_owner: owner.is_some_and(|owner| !owner.visible),
        };
        if row.kind == flat::Kind::Group {
            hidden_groups.insert(row.id, !row.visible || hidden.group);
        }
        if hidden.group || hidden.mask_owner {
            inherited.insert(row.id, hidden);
        }
    }
    inherited
}

struct RowVisual<'a> {
    level: u32,
    expanded: Option<bool>,
    hidden_by: HiddenBy,
    data: &'a flat::LayerRow,
    blend: Option<&'a str>,
}

fn row_block(geometry: Geometry, id: String, mut accessible: String, visual: RowVisual<'_>) -> Block {
    let RowVisual { level, expanded, hidden_by, data, blend } = visual;
    let mut badges = Vec::new();
    if data.current {
        badges.push("Current");
    } else if data.picked {
        badges.push("Picked");
    }
    badges.push(if data.visible { "Visibility on" } else { "Visibility off" });
    for (badge, spoken) in hidden_by.reasons() {
        badges.push(badge);
        accessible.push_str(spoken);
    }
    if data.soloed_out {
        badges.push("Solo excluded");
    }
    if data.locked {
        badges.push("Locked");
    }
    if data.private {
        badges.push("Private");
    }
    if data.clipped {
        badges.push("Clipping");
    }
    if data.alpha_lock {
        badges.push("Alpha lock");
    }
    if data.reference {
        badges.push("Reference");
    }
    let mut details = row_title(data.kind, data).to_owned();
    if data.kind != flat::Kind::Mask {
        details.push_str(&format!(" · {:.0}% · {}", data.opacity * 100.0, blend.unwrap_or("Unknown blend")));
    }
    Block {
        id,
        title: data.name.clone(),
        accessible,
        details,
        badges,
        indent: geometry.indent(level),
        emphasis: if data.current {
            Emphasis::Current
        } else if data.picked {
            Emphasis::Picked
        } else {
            Emphasis::Normal
        },
        expanded,
        kind: BlockKind::Row,
        controls: Vec::new(),
        children: Vec::new(),
    }
}

/// The shipped vector plugin's exact stored kind identity (manifest id plus
/// layer_kinds key). This does not prove the plugin is installed or running,
/// and a similarly named third-party kind is not that vector layer.
const VECTOR_LAYER_KIND: &str = "io.github.artcraftandroid.vector-layers.vector";

/// Current flat layer metadata only: no text contents, stroke items, shape
/// attributes, font, pixels, or plugin calls. QuickShape is not a layer kind.
/// Ordinary layers (even ones named "Vector" or "Shape") must not inherit
/// capabilities inferred from their display name.
fn selected_content_summary(row: &flat::LayerRow) -> Option<String> {
    if !row.current || row.kind != flat::Kind::Paint {
        return None;
    }
    Some(match (row.text, row.plugin_kind.as_deref(), row.filter.as_deref()) {
        (false, None, None) => return None,
        (true, None, None) => "Text data retained; text editor unavailable".into(),
        (false, Some(kind), None) if kind == VECTOR_LAYER_KIND => {
            format!("Vector layer (kind: {kind}); vector item editing unavailable")
        }
        (false, Some(kind), None) if !kind.is_empty() => {
            format!("Plugin kind: {kind}; plugin item editing unavailable")
        }
        (false, Some(_), None) => "Plugin kind unnamed; plugin item editing unavailable".into(),
        (false, None, Some(label)) if !label.is_empty() => {
            format!("Filter: {label}; filter settings unavailable")
        }
        (false, None, Some(_)) => "Filter unnamed; filter settings unavailable".into(),
        _ => "Multiple stored content types; content editing unavailable".into(),
    })
}

fn opacity_step(value: f32, direction: i8) -> Option<f32> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return None;
    }
    let target = (value + f32::from(direction) * 0.05).clamp(0.0, 1.0);
    (target != value).then_some(target)
}

fn blend_neighbor(modes: &[flat::BlendChoice], id: u32, next: bool) -> Option<u32> {
    let index = modes.iter().position(|mode| mode.id == id)?;
    let target = if next { index.checked_add(1)? } else { index.checked_sub(1)? };
    modes.get(target).map(|mode| mode.id)
}

fn flat_row(
    geometry: Geometry,
    namespace: &str,
    snap: &flat::Snapshot,
    row: flat::RowPresentation<'_>,
    hidden_by: HiddenBy,
) -> Block {
    let data = row.data;
    let id = format!("{namespace}-{}", row.key.element_id());
    let mut block = row_block(
        geometry,
        id.clone(),
        row.label,
        RowVisual { level: row.level, expanded: row.expanded, hidden_by, data, blend: row.blend_label },
    );
    if let Some(summary) = selected_content_summary(data) {
        // Same original row, same control bank. Both the visual and
        // accessible metadata survive display-only mounted projections.
        block.details.push_str(" · ");
        block.details.push_str(&summary);
        block.accessible.push_str(", ");
        block.accessible.push_str(&summary);
    }
    let action = |suffix, title: &str, label: &str, action| {
        control(
            geometry,
            &id,
            suffix,
            title,
            format!("{label}: {}", data.name),
            snap.row_request(row.key, action).map(Ticket::Artwork).map_err(Disabled::Artwork),
        )
    };
    let mut select = action("select", "Select", "Select only this layer", flat::RowAction::Select);
    select.toggled = Some(data.current);
    let mut pick = action(
        "pick",
        if data.picked { "Unpick" } else { "Pick" },
        "Toggle additional layer pick",
        flat::RowAction::Pick,
    );
    pick.toggled = Some(data.picked);
    let mut visibility =
        action("visibility", "Visibility", "Toggle visibility or leave solo", flat::RowAction::TapVisibility);
    visibility.toggled = Some(row.checked);
    hidden_by.describe_control(&mut visibility, data);
    block.controls.extend([select, pick, visibility]);
    if let Some(expanded) = row.expanded {
        let mut fold = action(
            "fold",
            if expanded { "Collapse" } else { "Expand" },
            "Group disclosure",
            flat::RowAction::Fold(expanded),
        );
        fold.expanded = Some(expanded);
        block.controls.push(fold);
    }
    if data.current {
        let mut lock = action(
            "lock",
            if data.locked { "Unlock" } else { "Lock" },
            "Toggle layer lock",
            flat::RowAction::ToggleLock,
        );
        lock.accessible.push_str(if data.locked { ", currently locked" } else { ", currently unlocked" });
        block.controls.push(lock);
        block.controls.push(action("solo", "Solo", "Toggle solo visibility", flat::RowAction::HoldVisibility));
        if data.kind == flat::Kind::Paint {
            // The real layer menu offers Alpha Lock only for ordinary
            // raster paint, and only when the row is unlocked. The
            // original snapshot already owns that exact predicate/ticket;
            // no brush, guide, selection or preview state is changed here.
            if !data.text && data.plugin_kind.is_none() && data.filter.is_none() {
                let mut alpha = action("alpha-lock", "Alpha lock", "Toggle alpha lock", flat::RowAction::AlphaLock);
                alpha.toggled = Some(data.alpha_lock);
                block.controls.push(alpha);
            }
            // The core offers Reference on non-filter paint, including locked,
            // text and plugin layers. Only the current row owns this control.
            if data.filter.is_none() {
                let mut reference =
                    action("reference", "Reference layer", "Toggle reference layer", flat::RowAction::Reference);
                reference.toggled = Some(data.reference);
                block.controls.push(reference);
            }
            block.controls.push(action(
                "mask",
                "Add mask",
                "Add mask to current paint layer",
                flat::RowAction::AddMask,
            ));
            // Preserve the actual core's adjacency/menu decision. Unlike
            // an attached mask, clipping changes a paint row's existing
            // compositing flag; no raster, group or material is invented.
            // The core intentionally permits this on locked paint rows.
            let clipping =
                snap.row_request(row.key, flat::RowAction::ClippingMask).map(Ticket::Artwork).map_err(|reason| {
                    if reason == flat::Disabled::WrongKind && !data.can_clip {
                        Disabled::ClippingBase
                    } else {
                        Disabled::Artwork(reason)
                    }
                });
            let mut clip = control(
                geometry,
                &id,
                "clipping-mask",
                "Clipping mask",
                format!("Toggle clipping to paint below: {}", data.name),
                clipping,
            );
            clip.toggled = Some(data.clipped);
            block.controls.push(clip);
            // Keep controls on the current layer, not every row. Each
            // proposed move owns the original snapshot's adjacent sibling
            // ticket, with no separately generated row-index mutation.
            if geometry.interactive {
                let move_ticket = |direction| {
                    snap.sibling_move_request(row.key, direction).map(Ticket::Artwork).map_err(|reason| {
                        if reason == flat::Disabled::InvalidValue {
                            Disabled::Boundary
                        } else {
                            Disabled::Artwork(reason)
                        }
                    })
                };
                let up = move_ticket(flat::SiblingDirection::Up);
                let down = move_ticket(flat::SiblingDirection::Down);
                // Do not clutter an unqualified stack with a move toolbar.
                // If one direction is valid, show the opposite disposition
                // too, without a ticket or focus stop when refused.
                if up.is_ok() || down.is_ok() {
                    for (suffix, title, ticket) in [("move-up", "Move up", up), ("move-down", "Move down", down)] {
                        block.controls.push(control(
                            geometry,
                            &id,
                            suffix,
                            title,
                            format!("{title} one paint sibling: {}", data.name),
                            ticket,
                        ));
                    }
                }
            }
        }
        if data.kind == flat::Kind::Group {
            block.controls.push(action("ungroup", "Ungroup", "Ungroup current group", flat::RowAction::Ungroup));
        }
        block.controls.push(control(
            geometry,
            &id,
            "rename",
            "Rename",
            format!("Rename {}", data.name),
            Err(Disabled::EditorHost),
        ));
        if data.kind != flat::Kind::Mask {
            for (direction, suffix, title) in [(-1, "opacity-down", "Opacity −5%"), (1, "opacity-up", "Opacity +5%")]
            {
                let ticket = opacity_step(data.opacity, direction).ok_or(Disabled::Boundary).and_then(|value| {
                    snap.row_request(row.key, flat::RowAction::Opacity(value))
                        .map(Ticket::Artwork)
                        .map_err(Disabled::Artwork)
                });
                block.controls.push(control(geometry, &id, suffix, title, format!("{title}: {}", data.name), ticket));
            }
            for (next, suffix, title) in [(false, "blend-prev", "Previous blend"), (true, "blend-next", "Next blend")] {
                let ticket =
                    blend_neighbor(snap.blend_choices(), data.blend, next).ok_or(Disabled::Boundary).and_then(|mode| {
                        snap.row_request(row.key, flat::RowAction::Blend(mode))
                            .map(Ticket::Artwork)
                            .map_err(Disabled::Artwork)
                    });
                block.controls.push(control(geometry, &id, suffix, title, format!("{title}: {}", data.name), ticket));
            }
        }
    }
    block
}

/// Artwork-only inspector. The host selects model_view for a model, even
/// when the model's texture is currently displayed flat.
pub fn artwork_view(namespace: &str, geometry: Geometry, snap: &flat::Snapshot) -> ViewPlan {
    let id = format!("{namespace}-artwork-layer-inspector");
    let mut header = Block::section(format!("{id}-stack"), "Layers", "Top of stack first · Drag reorder unavailable");
    if snap.model_unsupported() {
        header.details = "This artwork is a model; open the material layer inspector".into();
        return ViewPlan { id, geometry, blocks: vec![header] };
    }
    let rows: Vec<_> = snap.rows().collect();
    let owner_anchor = rows.iter().min_by_key(|row| row.key.layer()).map(|row| row.key.element_id());
    let panel_prefix = format!("{id}-{}", owner_anchor.as_deref().unwrap_or("empty"));
    for (suffix, title, action) in [
        ("add", "Add paint", flat::PanelAction::AddPaint),
        ("pick-all", "Pick all", flat::PanelAction::PickAll),
        ("group", "Group picked", flat::PanelAction::GroupPicked),
    ] {
        header.controls.push(control(
            geometry,
            &panel_prefix,
            suffix,
            title,
            title,
            snap.panel_request(action).map(Ticket::Artwork).map_err(Disabled::Artwork),
        ));
    }
    let inherited = inherited_visibility(rows.iter().map(|row| row.data));
    header.children.extend(rows.into_iter().map(|row| {
        let hidden_by = inherited.get(&row.data.id).copied().unwrap_or_default();
        flat_row(geometry, &id, snap, row, hidden_by)
    }));
    let mut background = Block::section(
        format!("{id}-background"),
        "Background",
        if snap.background_visible() { "Visible" } else { "Hidden" },
    );
    let mut toggle = control(
        geometry,
        &format!("{panel_prefix}-background"),
        "visibility",
        "Background visibility",
        "Toggle background visibility",
        snap.panel_request(flat::PanelAction::BackgroundVisibility).map(Ticket::Artwork).map_err(Disabled::Artwork),
    );
    toggle.toggled = Some(snap.background_visible());
    background.controls.push(toggle);
    ViewPlan { id, geometry, blocks: vec![header, background] }
}

fn model_row(
    geometry: Geometry,
    namespace: &str,
    snap: &model::Snapshot,
    row: model::ModelRowView<'_>,
    hidden_by: HiddenBy,
) -> Block {
    let data = row.layer;
    let id = format!("{namespace}-{}", row.key.element_id());
    let blend = snap.blends().iter().find(|m| m.id == data.blend).map(|m| m.label.as_str());
    let mut block = row_block(
        geometry,
        id.clone(),
        row.label,
        RowVisual { level: row.level, expanded: row.expanded, hidden_by, data, blend },
    );
    if row.material_shared {
        block.badges.push("Shared material");
    }
    let action = |suffix, title: &str, label: &str, action| {
        control(
            geometry,
            &id,
            suffix,
            title,
            format!("{label}: {}", data.name),
            snap.row_request(row.key, action).map(Ticket::Material).map_err(Disabled::Material),
        )
    };
    let mut select = action("select", "Select", "Select only this material layer", model::RowAction::Select);
    select.toggled = Some(data.current);
    let mut pick = action(
        "pick",
        if data.picked { "Unpick" } else { "Pick" },
        "Toggle additional layer pick",
        model::RowAction::Pick,
    );
    pick.toggled = Some(data.picked);
    let mut visibility =
        action("visibility", "Visibility", "Toggle visibility or leave solo", model::RowAction::TapVisibility);
    visibility.toggled = Some(row.checked);
    hidden_by.describe_control(&mut visibility, data);
    block.controls.extend([select, pick, visibility]);
    if let Some(expanded) = row.expanded {
        let mut fold = action(
            "fold",
            if expanded { "Collapse" } else { "Expand" },
            "Group disclosure",
            model::RowAction::Fold(expanded),
        );
        fold.expanded = Some(expanded);
        block.controls.push(fold);
    }
    if data.current {
        block.controls.push(action(
            "lock",
            if data.locked { "Unlock" } else { "Lock" },
            "Toggle layer lock",
            model::RowAction::ToggleLock,
        ));
        block.controls.push(action("solo", "Solo", "Toggle solo visibility", model::RowAction::HoldVisibility));
        if data.kind == flat::Kind::Paint {
            block.controls.push(action(
                "mask",
                "Add mask",
                "Add mask to current paint layer",
                model::RowAction::AddMask,
            ));
        }
        if data.kind == flat::Kind::Group {
            block.controls.push(action("ungroup", "Ungroup", "Ungroup current group", model::RowAction::Ungroup));
        }
        block.controls.push(control(
            geometry,
            &id,
            "rename",
            "Rename",
            format!("Rename {}", data.name),
            Err(Disabled::EditorHost),
        ));
        if data.kind != flat::Kind::Mask {
            for (direction, suffix, title) in [(-1, "opacity-down", "Opacity −5%"), (1, "opacity-up", "Opacity +5%")]
            {
                let ticket = opacity_step(data.opacity, direction).ok_or(Disabled::Boundary).and_then(|value| {
                    snap.row_request(row.key, model::RowAction::Opacity(value))
                        .map(Ticket::Material)
                        .map_err(Disabled::Material)
                });
                block.controls.push(control(geometry, &id, suffix, title, format!("{title}: {}", data.name), ticket));
            }
            for (next, suffix, title) in [(false, "blend-prev", "Previous blend"), (true, "blend-next", "Next blend")] {
                let ticket =
                    blend_neighbor(snap.blends(), data.blend, next).ok_or(Disabled::Boundary).and_then(|mode| {
                        snap.row_request(row.key, model::RowAction::Blend(mode))
                            .map(Ticket::Material)
                            .map_err(Disabled::Material)
                    });
                block.controls.push(control(geometry, &id, suffix, title, format!("{title}: {}", data.name), ticket));
            }
        }
        if let Ok(tiles) = snap.tiles(row.key) {
            let mut tray =
                Block::section(format!("{id}-roles"), "Paint channels", "Actual channel choice; no preview read");
            for tile in tiles {
                let mut button = action(
                    match tile.channel {
                        model::Channel::Color => "tile-color",
                        model::Channel::Roughness => "tile-roughness",
                        model::Channel::Metallic => "tile-metallic",
                    },
                    tile.label,
                    &format!("Choose {} paint channel", tile.label),
                    model::RowAction::ChooseTile(tile.channel),
                );
                button.toggled = Some(tile.selected);
                tray.controls.push(button);
            }
            if tiles.iter().any(|t| t.selected) {
                tray.controls.push(action(
                    "leave-tile",
                    "Leave tile",
                    "Return to layer row",
                    model::RowAction::LeaveTile,
                ));
            }
            block.children.push(tray);
        }
    }
    block
}

/// A shared material stack appears once under its active material. Mesh
/// aliases do not become another layer owner. Unsupported transitions
/// remain labelled, unfocusable and unclickable.
pub fn model_view(namespace: &str, geometry: Geometry, snap: &model::Snapshot) -> ViewPlan {
    let id = format!("{namespace}-model-layer-inspector");
    let mut header = Block::section(
        format!("{id}-header"),
        "Model materials",
        format!(
            "Material {} · {} · {}",
            snap.scope().part.saturating_add(1),
            snap.scope().channel.label(),
            if snap.flat() { "Flat texture" } else { "Model" }
        ),
    );
    let scope = snap.scope();
    let active = snap.materials().find(|part| part.active).map(|part| part.key.element_id());
    let panel_prefix = format!("{id}-{}-role-{}", active.as_deref().unwrap_or("empty"), scope.channel.id());
    for (suffix, title, action) in [
        ("add", "Add paint", model::PanelAction::AddPaint),
        ("pick-all", "Pick all layers", model::PanelAction::PickAllLayers),
        ("group", "Group picked", model::PanelAction::GroupPicked),
    ] {
        header.controls.push(control(
            geometry,
            &panel_prefix,
            suffix,
            title,
            title,
            snap.panel_request(action).map(Ticket::Material).map_err(Disabled::Material),
        ));
    }
    let mut blocks = vec![header];
    for part in snap.materials() {
        let part_id = format!("{id}-{}", part.key.element_id());
        let mut block = Block::section(
            part_id.clone(),
            part.part.name.clone(),
            format!("Texture set {} · {} meshes", part.key.part().saturating_add(1), part.mesh_count),
        );
        block.accessible = part.label;
        if part.active {
            block.emphasis = Emphasis::Current;
            block.badges.push("Active material");
        }
        block.badges.push(if part.part.hidden { "Hidden" } else { "Visible" });
        if part.part.locked {
            block.badges.push("Locked");
        }
        for (suffix, title, action) in [
            (
                "visibility",
                if part.part.hidden { "Show set" } else { "Hide set" },
                model::MaterialAction::SetHidden(!part.part.hidden),
            ),
            (
                "lock",
                if part.part.locked { "Unlock set" } else { "Lock set" },
                model::MaterialAction::SetLocked(!part.part.locked),
            ),
        ] {
            block.controls.push(control(
                geometry,
                &format!("{part_id}-scope-{}-{}", scope.part, scope.channel.id()),
                suffix,
                title,
                format!("{title}: {}", part.part.name),
                snap.material_request(part.key, action).map(Ticket::Material).map_err(Disabled::Material),
            ));
        }
        if let Ok(meshes) = snap.meshes(part.key) {
            for mesh in meshes {
                let mesh_id = format!("{id}-{}", mesh.key.element_id());
                let mut row = Block::section(
                    mesh_id.clone(),
                    mesh.mesh.name.clone(),
                    format!("Mesh {}", mesh.key.index().saturating_add(1)),
                );
                row.kind = BlockKind::Row;
                row.accessible = mesh.label;
                row.indent = geometry.indent(1);
                row.emphasis = if mesh.picked { Emphasis::Picked } else { Emphasis::Normal };
                if mesh.picked {
                    row.badges.push("Picked");
                }
                if mesh.intended {
                    row.badges.push("Intended");
                }
                row.badges.push(if mesh.effectively_hidden { "Hidden" } else { "Visible" });
                if mesh.effectively_locked {
                    row.badges.push("Locked");
                }
                if !mesh.mesh.hidden && part.part.hidden {
                    row.badges.push("Hidden by set");
                }
                if !mesh.mesh.locked && part.part.locked {
                    row.badges.push("Locked by set");
                }
                for (suffix, title, action) in [
                    ("select", "Pick only", model::MeshAction::PickOnly),
                    ("pick-more", "Toggle pick", model::MeshAction::PickMore),
                    (
                        "visibility",
                        if mesh.mesh.hidden { "Show mesh" } else { "Hide mesh" },
                        model::MeshAction::SetHidden(!mesh.mesh.hidden),
                    ),
                    (
                        "lock",
                        if mesh.mesh.locked { "Unlock mesh" } else { "Lock mesh" },
                        model::MeshAction::SetLocked(!mesh.mesh.locked),
                    ),
                ] {
                    row.controls.push(control(
                        geometry,
                        &format!("{mesh_id}-scope-{}-{}", scope.part, scope.channel.id()),
                        suffix,
                        title,
                        format!("{title}: {}", mesh.mesh.name),
                        snap.mesh_request(mesh.key, action).map(Ticket::Material).map_err(Disabled::Material),
                    ));
                }
                block.children.push(row);
            }
        }
        if part.active {
            let mut stack =
                Block::section(format!("{part_id}-stack"), "Material layers", "One stack shared by its meshes");
            if let Ok(rows) = snap.rows(part.key) {
                let rows: Vec<_> = rows.collect();
                let inherited = inherited_visibility(rows.iter().map(|row| row.layer));
                stack.children.extend(rows.into_iter().map(|row| {
                    let hidden_by = inherited.get(&row.layer.id).copied().unwrap_or_default();
                    model_row(geometry, &id, snap, row, hidden_by)
                }));
            }
            block.children.push(stack);
        }
        blocks.push(block);
    }
    ViewPlan { id, geometry, blocks }
}

/// This slot is not an action store: only one already-sealed ticket, with
/// one lifetime shared by the concrete element's input modalities.
type Activation = Rc<RefCell<Option<Ticket>>>;

fn take_activation(slot: &Activation) -> Option<Ticket> {
    slot.borrow_mut().take()
}

pub mod native {
    use super::*;
    use gpui::{AccessibleAction, App, Div, Role, Stateful, Toggled, Window, div, prelude::*, px, rgb};

    /// Dispatch must enqueue to (or already be on) the serialized actual
    /// inspector owner. It must validate the original ticket, never derive
    /// a new ticket from a later document or reinterpret its ID.
    pub type Dispatch = Rc<dyn Fn(Ticket, &mut Window, &mut App)>;

    /// The shell decorates this exact existing visual control with its
    /// admitted binding. It owns activation; no standalone action is added.
    pub type Decoration<'a> = dyn Fn(Div, &str, Role, &str, Option<bool>, Option<&str>) -> Stateful<Div> + 'a;

    fn button(
        mut control: Control,
        geometry: Geometry,
        tokens: Tokens,
        dispatch: Option<&Dispatch>,
        mounted: Option<&Decoration<'_>>,
    ) -> Stateful<Div> {
        let ticket = control.take();
        let enabled = if mounted.is_some() { control.disabled.is_none() } else { ticket.is_some() };
        let mut base = div()
            .min_h(px(f32::from(Geometry::TARGET)))
            .min_w(px(f32::from(Geometry::TARGET)))
            .max_w_full()
            .px_2()
            .py_1()
            .flex()
            .flex_col()
            .justify_center()
            .rounded_md()
            .border_1()
            .border_color(rgb(tokens.edge))
            .bg(rgb(tokens.button))
            .text_color(rgb(if enabled { tokens.ink } else { tokens.muted }))
            .text_sm()
            .child(control.title);
        if geometry.compact {
            base = base.w_full();
        } else {
            base = base.min_w(px(f32::from(Geometry::TARGET)));
        }
        let disabled = control.disabled.map(Disabled::reason);
        if let Some(reason) = disabled {
            base = base.child(div().text_xs().child(format!("Unavailable: {reason}")));
        }
        let role = if enabled { Role::Button } else { Role::Group };
        let mut element = if let Some(mount) = mounted {
            // The original ticket was transferred into the contribution.
            // No direct handler is installed on the mounted visual.
            mount(base, &control.id, role, &control.accessible, None, disabled)
        } else {
            base.id(control.id.clone()).accessibility_id(control.id).role(role).aria_label(control.accessible)
        };
        // GPUI's ARIA methods require a Stateful element (AFTER .id/decoration).
        if let Some(expanded) = control.expanded {
            element = element.aria_expanded(expanded);
        }
        if let Some(toggled) = control.toggled {
            element = element.aria_toggled(if toggled { Toggled::True } else { Toggled::False });
        }
        if let Some(reason) = disabled {
            element = element.aria_description(format!("Unavailable: {reason}"));
        }
        if mounted.is_some() {
            return element;
        }
        if let (true, Some(dispatch)) = (enabled, dispatch) {
            let slot = Rc::new(RefCell::new(ticket));
            let click_slot = Rc::clone(&slot);
            let click_dispatch = Rc::clone(dispatch);
            let dispatch = Rc::clone(dispatch);
            let focus = tokens.focus;
            element = element
                .tab_index(0)
                .focus_visible(move |style| style.border_color(rgb(focus)))
                .cursor_pointer()
                // GPUI maps focused Enter/Space release to on_click.
                .on_click(move |_, window, cx| {
                    // A repeated activation before a new snapshot is not
                    // permission to bubble into a canvas or parent action.
                    cx.stop_propagation();
                    if let Some(ticket) = take_activation(&click_slot) {
                        click_dispatch(ticket, window, cx);
                    }
                })
                // No synthesized click by coordinates; activation belongs
                // to this exact stateful node and consumes the same ticket.
                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                    if let Some(ticket) = take_activation(&slot) {
                        dispatch(ticket, window, cx);
                    }
                });
        }
        element
    }

    fn block(
        block: Block,
        geometry: Geometry,
        tokens: Tokens,
        dispatch: Option<&Dispatch>,
        mounted: Option<&Decoration<'_>>,
    ) -> Stateful<Div> {
        let mut row = div()
            .id(block.id.clone())
            .accessibility_id(block.id)
            .role(Role::Group)
            .aria_label(block.accessible)
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .ml(px(f32::from(block.indent)))
            .p_2()
            .border_b_1()
            .border_color(rgb(tokens.edge))
            .bg(rgb(match block.emphasis {
                Emphasis::Current => tokens.selected,
                Emphasis::Picked => tokens.picked,
                Emphasis::Normal if block.kind == BlockKind::Row => tokens.row,
                Emphasis::Normal => tokens.surface,
            }))
            .text_color(rgb(tokens.ink))
            .child(div().text_sm().min_w_0().child(block.title))
            .child(div().text_xs().text_color(rgb(tokens.muted)).child(block.details));
        if let Some(expanded) = block.expanded {
            row = row.aria_expanded(expanded);
        }
        if block.emphasis != Emphasis::Normal {
            row = row.aria_selected(true);
        }
        if !block.badges.is_empty() {
            let mut badges = div().flex().flex_wrap().gap_1().min_w_0();
            for badge in block.badges {
                badges = badges.child(div().px_1().py_1().rounded_md().bg(rgb(tokens.button)).text_xs().child(badge));
            }
            row = row.child(badges);
        }
        if geometry.interactive && !block.controls.is_empty() {
            let mut controls = div().min_w_0().flex().gap_1();
            controls = if geometry.compact { controls.flex_col() } else { controls.flex_wrap() };
            for control in block.controls {
                controls = controls.child(button(control, geometry, tokens, dispatch, mounted));
            }
            row = row.child(controls);
        }
        for child in block.children {
            row = row.child(self::block(child, geometry, tokens, dispatch, mounted));
        }
        row
    }

    /// Place in a bounded flex region owned by the shell. No thumbnails;
    /// the rendered names, badges and descriptions are genuine metadata.
    pub fn render(plan: ViewPlan, tokens: Tokens, dispatch: Dispatch) -> Stateful<Div> {
        render_inner(plan, tokens, Some(&dispatch), None)
    }

    /// Mount the same row elements using the shell's exact shared focus
    /// contributions. No independent tab stop, mouse or AT activation.
    pub fn render_mounted(plan: ViewPlan, tokens: Tokens, decoration: &Decoration<'_>) -> Stateful<Div> {
        render_inner(plan, tokens, None, Some(decoration))
    }

    fn render_inner(
        plan: ViewPlan,
        tokens: Tokens,
        dispatch: Option<&Dispatch>,
        mounted: Option<&Decoration<'_>>,
    ) -> Stateful<Div> {
        let geometry = plan.geometry;
        let mut content = div()
            .id(plan.id.clone())
            .accessibility_id(plan.id)
            .role(Role::Group)
            .aria_label("Layer inspector")
            .tab_group()
            .min_h_0()
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .bg(rgb(tokens.surface));
        if !geometry.interactive {
            content = content.child(
                div().p_2().text_sm().text_color(rgb(tokens.muted)).child("Widen the panel to activate layer controls"),
            );
        }
        for section in plan.blocks {
            content = content.child(block(section, geometry, tokens, dispatch, mounted));
        }
        content
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]
    use super::*;
    use std::{
        collections::HashSet,
        sync::{Arc, Mutex},
    };

    fn layer(id: u64, name: &str, kind: flat::Kind, depth: u32, parent: Option<u64>) -> flat::LayerRow {
        flat::LayerRow {
            id,
            name: name.into(),
            kind,
            depth,
            parent,
            collapsed: false,
            current: id == 1,
            picked: id == 2,
            visible: true,
            soloed_out: false,
            locked: id == 2,
            opacity: 0.5,
            blend: 7,
            alpha_lock: false,
            clipped: false,
            can_clip: kind == flat::Kind::Paint,
            reference: false,
            assisted: false,
            private: false,
            text: false,
            plugin_kind: None,
            filter: None,
            label: None,
        }
    }

    fn rows() -> Vec<flat::LayerRow> {
        vec![
            layer(3, "Same", flat::Kind::Group, 0, None),
            layer(2, "Same", flat::Kind::Paint, 1, Some(3)),
            layer(1, "Same", flat::Kind::Paint, 0, None),
        ]
    }

    fn modes() -> Vec<flat::BlendChoice> {
        vec![
            flat::BlendChoice { id: 7, label: "Normal".into() },
            flat::BlendChoice { id: 19, label: "Multiply".into() },
        ]
    }

    struct ArtworkSpy {
        state: Mutex<flat::ReadState>,
        calls: Mutex<u32>,
        requests: Mutex<Vec<flat::CoreCall>>,
    }

    impl ArtworkSpy {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                state: Mutex::new(flat::ReadState {
                    revision: 1,
                    model: false,
                    rows: rows(),
                    modes: modes(),
                    solo: None,
                    background_visible: true,
                    can_add: true,
                    can_undo: false,
                    can_redo: false,
                }),
                calls: Mutex::new(0),
                requests: Mutex::new(Vec::new()),
            })
        }
    }

    impl flat::LayerSource for ArtworkSpy {
        fn read_layers(&self) -> Result<flat::ReadState, flat::Disabled> {
            Ok(self.state.lock().unwrap().clone())
        }
        fn apply(&self, call: flat::CoreCall) -> Result<(), flat::Disabled> {
            self.requests.lock().unwrap().push(call);
            *self.calls.lock().unwrap() += 1;
            Ok(())
        }
    }

    struct ModelSpy {
        state: Mutex<model::ReadModel>,
        calls: Mutex<u32>,
    }

    impl ModelSpy {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                state: Mutex::new(model::ReadModel {
                    revision: 1,
                    scope: model::Scope { part: 0, channel: model::Channel::Color },
                    parts: vec![
                        model::Part { name: "Same".into(), hidden: false, locked: false },
                        model::Part { name: "Same".into(), hidden: false, locked: false },
                    ],
                    meshes: vec![
                        model::Mesh { name: "Twin".into(), part: 0, hidden: false, locked: false },
                        model::Mesh { name: "Twin".into(), part: 0, hidden: false, locked: false },
                        model::Mesh { name: "Twin".into(), part: 1, hidden: false, locked: false },
                    ],
                    active_meshes: vec![0],
                    layers: rows(),
                    blends: modes(),
                    solo: None,
                    tile_chosen: false,
                    flat: false,
                    placing: false,
                    can_add: true,
                    can_undo: true,
                    can_redo: false,
                }),
                calls: Mutex::new(0),
            })
        }
    }

    impl model::ModelSource for ModelSpy {
        fn read_model(&self) -> Result<model::ReadModel, model::Refusal> {
            Ok(self.state.lock().unwrap().clone())
        }
        fn apply_model(&self, _: model::ModelCall) -> Result<(), model::Refusal> {
            *self.calls.lock().unwrap() += 1;
            Ok(())
        }
    }

    fn control_by<'a>(block: &'a mut Block, suffix: &str) -> &'a mut Control {
        block.controls.iter_mut().find(|c| c.id.ends_with(suffix)).unwrap()
    }

    fn visit_ids(block: &Block, ids: &mut HashSet<String>) {
        assert!(ids.insert(block.id.clone()));
        for control in &block.controls {
            assert!(ids.insert(control.id.clone()));
        }
        for child in &block.children {
            visit_ids(child, ids);
        }
    }

    #[test]
    fn bounded_geometry_and_discrete_controls_never_overflow_or_invent_blends() {
        for width in [f32::NAN, f32::INFINITY, -3.0, 0.0, 90.0, 143.9] {
            assert!(!Geometry::new(width).interactive);
        }
        assert_eq!(Geometry::new(144.0).indent(u32::MAX), 0);
        assert!(Geometry::new(175.0).compact);
        assert_eq!(Geometry::new(175.0).indent(u32::MAX), 31);
        assert!(!Geometry::new(264.0).compact);
        assert_eq!(Geometry::new(264.0).indent(u32::MAX), 48);
        assert_eq!(Geometry::TARGET, 44);
        assert_eq!(opacity_step(0.0, -1), None);
        assert_eq!(opacity_step(1.0, 1), None);
        assert_eq!(opacity_step(f32::NAN, 1), None);
        assert_eq!(opacity_step(0.98, 1), Some(1.0));
        assert_eq!(blend_neighbor(&modes(), 7, false), None);
        assert_eq!(blend_neighbor(&modes(), 7, true), Some(19));
        assert_eq!(blend_neighbor(&modes(), 99, true), None);
    }

    fn nested_visibility_rows() -> Vec<flat::LayerRow> {
        let mut outer = layer(3, "Outer", flat::Kind::Group, 0, None);
        outer.visible = false;
        let inner = layer(4, "Inner", flat::Kind::Group, 1, Some(3));
        let mut mask = layer(5, "Mask", flat::Kind::Mask, 2, Some(6));
        mask.private = true;
        let mut owner = layer(6, "Masked paint", flat::Kind::Paint, 2, Some(4));
        owner.visible = false;
        let picked = layer(2, "Picked paint", flat::Kind::Paint, 2, Some(4));
        let current = layer(1, "Current paint", flat::Kind::Paint, 0, None);
        vec![outer, inner, mask, owner, picked, current]
    }

    fn assert_visibility_stack(stack: &mut [Block], outer_hidden: bool, solo: bool) {
        for (name, raw_on, inherited_group, inherited_mask) in [
            ("Outer", !outer_hidden, false, false),
            ("Inner", true, outer_hidden, false),
            ("Mask", true, outer_hidden, true),
            ("Masked paint", false, outer_hidden, false),
            ("Picked paint", true, outer_hidden, false),
            ("Current paint", true, false, false),
        ] {
            let row = stack.iter_mut().find(|row| row.title == name).unwrap();
            let solo_excluded = solo && name != "Current paint";
            let spoken = if raw_on { "visibility set on" } else { "visibility set off" };
            assert_eq!(row.badges.contains(&"Visibility on"), raw_on);
            assert_eq!(row.badges.contains(&"Visibility off"), !raw_on);
            assert_eq!(row.badges.contains(&"Hidden by group"), inherited_group);
            assert_eq!(row.badges.contains(&"Hidden by mask owner"), inherited_mask);
            assert_eq!(row.badges.contains(&"Solo excluded"), solo_excluded);
            assert_eq!(row.badges.contains(&"Private"), name == "Mask");
            assert_eq!(row.emphasis == Emphasis::Current, name == "Current paint");
            assert_eq!(row.emphasis == Emphasis::Picked, name == "Picked paint");
            assert!(row.accessible.contains(spoken));
            assert_eq!(row.accessible.contains("hidden by group"), inherited_group);
            assert_eq!(row.accessible.contains("hidden by mask owner"), inherited_mask);
            assert_eq!(row.accessible.contains("excluded by solo"), solo_excluded);

            // Existing checkbox semantics and one original ticket remain
            // intact. The additional wording does not simulate a toggle.
            let visibility = control_by(row, "-visibility");
            assert_eq!(visibility.toggled, Some(raw_on && !solo_excluded));
            assert!(visibility.accessible.contains(spoken));
            assert_eq!(visibility.accessible.contains("hidden by group"), inherited_group);
            assert_eq!(visibility.accessible.contains("hidden by mask owner"), inherited_mask);
            assert_eq!(visibility.accessible.contains("excluded by solo"), solo_excluded);
            assert!(visibility.take().is_some());
            assert!(visibility.take().is_none());
        }
    }

    #[test]
    fn artwork_visibility_labels_distinguish_raw_group_mask_and_solo_without_hidden_rows() {
        let source = ArtworkSpy::new();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        source.state.lock().unwrap().rows = nested_visibility_rows();
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut view = artwork_view("dock", Geometry::new(300.0), snap);
        assert_visibility_stack(&mut view.blocks[0].children, true, false);

        {
            let mut state = source.state.lock().unwrap();
            state.rows[0].visible = true;
            state.solo = Some(1);
            for row in &mut state.rows {
                row.soloed_out = row.id != 1;
            }
        }
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut view = artwork_view("dock", Geometry::new(300.0), snap);
        assert_visibility_stack(&mut view.blocks[0].children, false, true);

        source.state.lock().unwrap().rows[0].collapsed = true;
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let view = artwork_view("dock", Geometry::new(300.0), snap);
        let stack = &view.blocks[0].children;
        assert_eq!(stack.iter().map(|row| row.title.as_str()).collect::<Vec<_>>(), ["Outer", "Current paint"]);
        assert!(stack.iter().all(|row| !row.accessible.contains("Masked paint")));
        assert!(stack.iter().all(|row| !row.badges.contains(&"Hidden by mask owner")));
        assert!(source.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn material_visibility_labels_use_the_same_known_ancestry_in_its_active_stack() {
        let source = ModelSpy::new();
        let mut inspector = model::Inspector::new(&source).unwrap();
        {
            let mut state = source.state.lock().unwrap();
            state.layers = nested_visibility_rows();
            state.solo = Some(1);
            for row in &mut state.layers {
                row.soloed_out = row.id != 1;
            }
        }
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut view = model_view("dock", Geometry::new(300.0), snap);
        assert_visibility_stack(&mut view.blocks[1].children[2].children, true, true);
        assert_eq!(view.blocks[2].children.len(), 1); // no duplicate material stack
        assert_eq!(*source.calls.lock().unwrap(), 0);
    }

    #[test]
    fn artwork_rows_preserve_stack_identity_and_textual_selection_visibility_and_lock() {
        let source = ArtworkSpy::new();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut plan = artwork_view("dock", Geometry::new(264.0), snap);
        let mut ids = HashSet::new();
        for block in &plan.blocks {
            visit_ids(block, &mut ids);
        }
        let stack = &mut plan.blocks[0].children;
        assert_eq!(stack.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["Same", "Same", "Same"]);
        assert_eq!(
            stack.iter().map(|r| r.emphasis).collect::<Vec<_>>(),
            [Emphasis::Normal, Emphasis::Picked, Emphasis::Current]
        );
        assert_eq!(stack[1].indent, 12);
        assert!(stack[1].badges.contains(&"Picked") && stack[1].badges.contains(&"Locked"));
        assert!(stack[2].badges.contains(&"Current") && stack[2].badges.contains(&"Visibility on"));
        assert_eq!(stack[0].expanded, Some(true));
        assert_eq!(
            control_by(&mut stack[2], "-pick").disabled,
            Some(Disabled::Artwork(flat::Disabled::AlreadyCurrent))
        );
        assert_eq!(control_by(&mut stack[2], "-rename").disabled, Some(Disabled::EditorHost));
        assert_eq!(control_by(&mut stack[2], "-blend-prev").disabled, Some(Disabled::Boundary));
        let mut plan2 = artwork_view("dock", Geometry::new(400.0), snap);
        let again = &mut plan2.blocks[0].children;
        assert_eq!(stack[2].id, again[2].id);
        assert_eq!(control_by(&mut stack[2], "-select").id, control_by(&mut again[2], "-select").id);
    }

    #[test]
    fn selected_data_layer_summary_is_detached_read_only_and_exact_kind_not_name() {
        let source = ArtworkSpy::new();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        let cases = [
            (true, None, None, Some("Text data retained; text editor unavailable")),
            (
                false,
                Some(VECTOR_LAYER_KIND),
                None,
                Some(
                    "Vector layer (kind: io.github.artcraftandroid.vector-layers.vector); vector item editing unavailable",
                ),
            ),
            (
                false,
                Some("org.example.vector"),
                None,
                Some("Plugin kind: org.example.vector; plugin item editing unavailable"),
            ),
            (false, None, Some("Film grain"), Some("Filter: Film grain; filter settings unavailable")),
            (false, Some(""), None, Some("Plugin kind unnamed; plugin item editing unavailable")),
            (false, None, Some(""), Some("Filter unnamed; filter settings unavailable")),
            (true, Some(VECTOR_LAYER_KIND), None, Some("Multiple stored content types; content editing unavailable")),
            // A display name alone is never evidence for a text, vector or
            // shape data owner. The kind remains ordinary Paint.
            (false, None, None, None),
        ];
        let mut retained = None;
        for (text, kind, filter, expected) in cases {
            let mut current = layer(1, "Text Vector Shape", flat::Kind::Paint, 0, None);
            current.text = text;
            current.plugin_kind = kind.map(str::to_owned);
            current.filter = filter.map(str::to_owned);
            let mut other = layer(2, "Same", flat::Kind::Paint, 0, None);
            other.plugin_kind = Some(VECTOR_LAYER_KIND.into());
            source.state.lock().unwrap().rows = vec![other, current];
            inspector.refresh(flat::Context::Ready).unwrap();
            let snapshot = inspector.shared_snapshot().unwrap();
            assert!(!snapshot.model_unsupported());
            let plan = artwork_view("dock", Geometry::new(264.0), &snapshot);
            let visible = &plan.blocks[0].children;
            let selected = visible.iter().find(|block| block.emphasis == Emphasis::Current).unwrap();
            let unselected = visible.iter().find(|block| block.emphasis != Emphasis::Current).unwrap();
            assert!(!unselected.details.contains("item editing"));
            match expected {
                Some(summary) => {
                    assert!(selected.details.ends_with(summary), "{}", selected.details);
                    assert!(selected.accessible.ends_with(summary));
                    assert!(!selected.controls.iter().any(|c| {
                        c.id.ends_with("-text-edit")
                            || c.id.ends_with("-vector-edit")
                            || c.id.ends_with("-shape-edit")
                            || c.id.ends_with("-filter-edit")
                    }));
                    assert!(selected.controls.iter().any(|c| c.id.ends_with("-rename") && c.disabled.is_some()));
                }
                None => assert_eq!(selected.details, "Paint · 50% · Normal"),
            }
            // This is genuinely detached display metadata, not another
            // control or reconstruction of an original action.
            let mut passive = plan.mounted_visual();
            let passive_row =
                passive.blocks[0].children.iter_mut().find(|block| block.emphasis == Emphasis::Current).unwrap();
            assert_eq!(passive_row.id, selected.id);
            assert_eq!(passive_row.details, selected.details);
            assert_eq!(passive_row.accessible, selected.accessible);
            assert!(passive_row.controls.iter_mut().all(|control| control.take().is_none()));
            if text && kind.is_none() {
                retained = Some((snapshot, plan.mounted_visual()));
            }
        }
        // Later owner publications do not rewrite a retained immutable
        // snapshot or its projected selected-row summary.
        let (original, mounted) = retained.unwrap();
        let selected = original.rows().find(|row| row.data.current).unwrap();
        assert!(selected.data.text);
        let retained_row = mounted.blocks[0].children.iter().find(|b| b.emphasis == Emphasis::Current).unwrap();
        assert!(retained_row.details.ends_with("Text data retained; text editor unavailable"));
        assert_eq!(*source.calls.lock().unwrap(), 0);
        assert!(source.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn visual_and_semantic_kind_agree_for_every_stored_content_combination() {
        let artwork = ArtworkSpy::new();
        let meshes = ModelSpy::new();
        let mut flat = flat::Inspector::new(&artwork).unwrap();
        let mut material = model::Inspector::new(&meshes).unwrap();
        for bits in 0u8..8 {
            let mut row = layer(1, "Text Vector Shape", flat::Kind::Paint, 0, None);
            row.text = bits & 1 != 0;
            row.plugin_kind = (bits & 2 != 0).then_some(VECTOR_LAYER_KIND.into());
            row.filter = (bits & 4 != 0).then_some("Actual filter".into());
            assert_eq!(row.has_mixed_content(), bits.count_ones() > 1);
            artwork.state.lock().unwrap().rows = vec![row.clone()];
            meshes.state.lock().unwrap().layers = vec![row];
            let (visible, semantic) = match bits {
                0 => ("Paint", "Paint layer"),
                1 => ("Text", "Text layer"),
                2 => ("Plugin", "Plugin layer"),
                4 => ("Filter", "Filter layer"),
                _ => ("Mixed content layer", "Mixed content layer"),
            };
            let flat_plan = artwork_view("dock", Geometry::new(264.0), flat.refresh(flat::Context::Ready).unwrap());
            let selected = flat_plan.blocks[0].children.iter().find(|b| b.emphasis == Emphasis::Current).unwrap();
            assert!(selected.details.starts_with(&format!("{visible} · ")));
            assert!(selected.accessible.contains(&format!(", {semantic}, level ")));
            if bits.count_ones() > 1 {
                assert!(selected.details.ends_with("Multiple stored content types; content editing unavailable"));
                assert!(selected.accessible.ends_with("Multiple stored content types; content editing unavailable"));
            }
            // Existing shared model row renderer must agree with its own
            // semantic row label too, without changing material admission.
            let model_plan = model_view("dock", Geometry::new(264.0), material.refresh(flat::Context::Ready).unwrap());
            let selected = model_plan
                .blocks
                .iter()
                .flat_map(|part| &part.children)
                .flat_map(|stack| &stack.children)
                .find(|b| b.emphasis == Emphasis::Current)
                .unwrap();
            let semantic = if bits.count_ones() > 1 { semantic.to_owned() } else { semantic.to_ascii_lowercase() };
            assert!(selected.details.starts_with(&format!("{visible} · ")));
            assert!(selected.accessible.contains(&format!(", {semantic}, Color channel")));
            assert!(selected.controls.iter().any(|c| c.id.ends_with("-rename") && c.disabled.is_some()));
        }
        assert!(artwork.requests.lock().unwrap().is_empty());
        assert_eq!(*meshes.calls.lock().unwrap(), 0);
    }

    #[test]
    fn current_data_summary_is_absent_for_hidden_current_and_nonartwork() {
        let source = ArtworkSpy::new();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        {
            let mut state = source.state.lock().unwrap();
            state.rows[0].collapsed = true;
            state.rows[1].picked = false;
            state.rows[1].current = true;
            state.rows[1].text = true;
            state.rows[2].current = false;
        }
        let hidden = inspector.refresh(flat::Context::Ready).unwrap();
        let plan = artwork_view("dock", Geometry::new(264.0), hidden);
        assert!(plan.blocks[0].children.iter().all(|row| !row.details.contains("Text data retained")));
        {
            let mut state = source.state.lock().unwrap();
            state.model = true;
        }
        let model = inspector.refresh(flat::Context::Ready).unwrap();
        let plan = artwork_view("dock", Geometry::new(264.0), model);
        assert!(plan.blocks[0].children.is_empty());
        assert!(!plan.blocks[0].details.contains("Text data retained"));
        assert_eq!(*source.calls.lock().unwrap(), 0);
    }

    fn sibling_rows() -> Vec<flat::LayerRow> {
        let mut above = layer(2, "Same", flat::Kind::Paint, 0, None);
        above.locked = false;
        above.picked = false;
        vec![above, layer(1, "Same", flat::Kind::Paint, 0, None), layer(4, "Same", flat::Kind::Paint, 0, None)]
    }

    fn move_controls(block: &Block) -> impl Iterator<Item = &Control> {
        block.controls.iter().filter(|control| control.id.ends_with("-move-up") || control.id.ends_with("-move-down"))
    }

    #[test]
    fn current_artwork_lock_button_names_the_observed_state_and_keeps_its_ticket() {
        let source = ArtworkSpy::new();
        source.state.lock().unwrap().rows = sibling_rows();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        for (locked, title, label) in [
            (false, "Lock", "Toggle layer lock: Same, currently unlocked"),
            (true, "Unlock", "Toggle layer lock: Same, currently locked"),
        ] {
            source.state.lock().unwrap().rows[1].locked = locked;
            let snap = inspector.refresh(flat::Context::Ready).unwrap();
            let mut view = artwork_view("studio", Geometry::new(304.0), snap);
            let mut painted = view.mounted_visual();
            let key = format!("{}-lock", view.blocks[0].children[1].id);
            let button = control_by(&mut view.blocks[0].children[1], &key);
            assert_eq!(button.title, title);
            assert_eq!(button.accessible, label);
            assert_eq!(button.toggled, None);
            let Some(Ticket::Artwork(request)) = button.take() else { panic!("missing original lock ticket") };
            assert!(button.take().is_none());
            let copy = control_by(&mut painted.blocks[0].children[1], &key);
            assert_eq!(copy.accessible, label);
            assert!(copy.take().is_none());
            assert_eq!(inspector.execute(request, flat::Context::Ready), flat::Outcome::Applied);
        }
        assert_eq!(*source.requests.lock().unwrap(), [flat::CoreCall::Lock(1, true), flat::CoreCall::Lock(1, false)]);
    }

    #[test]
    fn reference_toggle_uses_only_the_current_non_filter_paint_ticket() {
        let source = ArtworkSpy::new();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        for marked in [false, true] {
            let mut rows = sibling_rows();
            rows[1].locked = true;
            rows[1].text = true;
            rows[1].reference = marked;
            rows[2].reference = !marked;
            source.state.lock().unwrap().rows = rows;
            let snap = inspector.refresh(flat::Context::Ready).unwrap();
            let mut view = artwork_view("dock", Geometry::new(300.0), snap);
            let stack = &mut view.blocks[0].children;
            assert_eq!(stack.iter().flat_map(|b| &b.controls).filter(|c| c.id.ends_with("-reference")).count(), 1);
            let toggle = control_by(&mut stack[1], "-reference");
            assert_eq!(toggle.accessible, "Toggle reference layer: Same");
            assert_eq!(toggle.toggled, Some(marked));
            let Some(Ticket::Artwork(ticket)) = toggle.take() else { panic!("missing reference ticket") };
            assert!(toggle.take().is_none());
            assert_eq!(inspector.execute(ticket, flat::Context::Ready), flat::Outcome::Applied);
        }
        assert_eq!(
            *source.requests.lock().unwrap(),
            [flat::CoreCall::Reference(1, true), flat::CoreCall::Reference(1, false)]
        );
        let mut rows = sibling_rows();
        rows[1].filter = Some("Film grain".into());
        source.state.lock().unwrap().rows = rows;
        let view = artwork_view("dock", Geometry::new(300.0), inspector.refresh(flat::Context::Ready).unwrap());
        assert!(!view.blocks[0].children.iter().flat_map(|b| &b.controls).any(|c| c.id.ends_with("-reference")));
    }

    #[cfg(feature = "core-adapter")]
    #[test]
    fn actual_reference_toggle_transfers_then_clears_the_reference_without_changing_selection() {
        use menrva_core::{CanvasSession, LayerOption};
        let session = CanvasSession::new(32, 32);
        let bottom = session.layers().into_iter().find(|row| row.current).unwrap().id;
        let top = session.add_layer();
        assert!(session.set_layer_reference(bottom, true));
        assert!(session.set_layer_locked(top, true));
        let mut inspector = flat::Inspector::new(&session).unwrap();
        for on in [true, false] {
            let menu = session.layer_options(top).into_iter().find(|row| row.option == LayerOption::Reference).unwrap();
            assert!(menu.enabled);
            let snap = inspector.refresh(flat::Context::Ready).unwrap();
            let mut view = artwork_view("dock", Geometry::new(300.0), snap);
            let toggle = control_by(&mut view.blocks[0].children[0], "-reference");
            assert_eq!(toggle.toggled, menu.switch_on);
            let Some(Ticket::Artwork(ticket)) = toggle.take() else { panic!("missing reference ticket") };
            assert_eq!(inspector.execute(ticket, flat::Context::Ready), flat::Outcome::Applied);
            let rows = session.layers();
            assert!(rows.iter().any(|row| row.id == top && row.current && row.locked));
            assert!(rows.iter().all(|row| row.reference == (on && row.id == top)));
        }
    }

    #[test]
    fn alpha_lock_switch_is_original_current_raster_request_with_exact_toggle_state() {
        use crate::{
            focus_accessibility::{OwnerEpoch, Role as FocusRole, Scope},
            layer_focus_bridge::{Domain, LayerFocusIds, Surface},
            panel_focus_contribution::PanelStamp,
        };
        use std::num::NonZeroU64;
        let source = ArtworkSpy::new();
        source.state.lock().unwrap().rows = sibling_rows();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut view = artwork_view("dock", Geometry::new(300.0), snap);
        assert!(!view.blocks[0].children[0].controls.iter().any(|c| c.id.ends_with("-alpha-lock")));
        let row = &mut view.blocks[0].children[1];
        let alpha = control_by(row, "-alpha-lock");
        let key = alpha.id.clone();
        assert_eq!(alpha.toggled, Some(false));
        assert_eq!(alpha.disabled, None);
        assert!(alpha.accessible.contains("Same"));
        let Some(Ticket::Artwork(original)) = alpha.take() else { panic!("missing original alpha lock ticket") };
        assert!(alpha.take().is_none());
        let mut copy = view.mounted_visual();
        assert!(control_by(&mut copy.blocks[0].children[1], "-alpha-lock").take().is_none());

        let owner = OwnerEpoch(NonZeroU64::MIN);
        let mut ids = LayerFocusIds::new(owner, Domain::Artwork);
        let surface = |width| Surface {
            namespace: "dock",
            geometry: Geometry::new(width),
            scope: Scope::Workspace,
            tab_base: 20,
            visible: true,
            blend_expanded: false,
        };
        let prep = ids.artwork(PanelStamp { owner, publication: NonZeroU64::MIN }, surface(300.0), snap, None).unwrap();
        let id = prep.mount.id(&key).unwrap();
        assert!(prep.contribution.unwrap().controls().any(|c| c.id == id && c.enabled && c.role == FocusRole::Toggle));
        let mut compact = artwork_view("dock", Geometry::new(175.0), snap);
        let alpha = control_by(&mut compact.blocks[0].children[1], "-alpha-lock");
        assert_eq!(alpha.id, key);
        let Some(Ticket::Artwork(duplicate)) = alpha.take() else { panic!("missing render ticket") };
        assert_eq!(inspector.execute(original, flat::Context::Ready), flat::Outcome::Applied);
        assert_eq!(inspector.execute(duplicate, flat::Context::Ready), flat::Outcome::Refused(flat::Disabled::Stale));
        assert_eq!(*source.requests.lock().unwrap(), [flat::CoreCall::AlphaLock(1, true)]);

        // Owner readback changes the displayed toggle; rendering the new
        // state doesn't itself mutate the document.
        source.state.lock().unwrap().rows[1].alpha_lock = true;
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut view = artwork_view("dock", Geometry::new(300.0), snap);
        let alpha = control_by(&mut view.blocks[0].children[1], "-alpha-lock");
        assert_eq!(alpha.toggled, Some(true));
        let Some(Ticket::Artwork(off)) = alpha.take() else { panic!("missing unalpha-lock ticket") };
        assert_eq!(inspector.execute(off, flat::Context::Ready), flat::Outcome::Applied);
        assert_eq!(
            *source.requests.lock().unwrap(),
            [flat::CoreCall::AlphaLock(1, true), flat::CoreCall::AlphaLock(1, false)]
        );
    }

    #[test]
    fn alpha_lock_refuses_locked_busy_narrow_and_data_owned_layers() {
        use crate::{
            focus_accessibility::{OwnerEpoch, Role as FocusRole, Scope},
            layer_focus_bridge::{Domain, LayerFocusIds, Surface},
            panel_focus_contribution::PanelStamp,
        };
        use std::num::NonZeroU64;
        let source = ArtworkSpy::new();
        source.state.lock().unwrap().rows = sibling_rows();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        let mut view = artwork_view("dock", Geometry::new(300.0), inspector.refresh(flat::Context::Ready).unwrap());
        let Some(Ticket::Artwork(old)) = control_by(&mut view.blocks[0].children[1], "-alpha-lock").take() else {
            panic!("missing original ticket")
        };
        source.state.lock().unwrap().rows[1].locked = true;
        assert_eq!(inspector.execute(old, flat::Context::Ready), flat::Outcome::Refused(flat::Disabled::Stale));
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut view = artwork_view("dock", Geometry::new(300.0), snap);
        let alpha = control_by(&mut view.blocks[0].children[1], "-alpha-lock");
        assert_eq!(alpha.disabled, Some(Disabled::Artwork(flat::Disabled::Locked)));
        assert!(alpha.take().is_none());
        let key = alpha.id.clone();
        let owner = OwnerEpoch(NonZeroU64::MIN);
        let mut ids = LayerFocusIds::new(owner, Domain::Artwork);
        let prep = ids
            .artwork(
                PanelStamp { owner, publication: NonZeroU64::MIN },
                Surface {
                    namespace: "dock",
                    geometry: Geometry::new(300.0),
                    scope: Scope::Workspace,
                    tab_base: 20,
                    visible: true,
                    blend_expanded: false,
                },
                snap,
                None,
            )
            .unwrap();
        let id = prep.mount.id(&key).unwrap();
        assert!(prep.contribution.unwrap().controls().any(|c| c.id == id && !c.enabled && c.role == FocusRole::Toggle));
        let busy = inspector.refresh(flat::Context::Busy).unwrap();
        let mut view = artwork_view("dock", Geometry::new(300.0), busy);
        assert_eq!(
            control_by(&mut view.blocks[0].children[1], "-alpha-lock").disabled,
            Some(Disabled::Artwork(flat::Disabled::Busy))
        );
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut narrow = artwork_view("dock", Geometry::new(100.0), snap);
        let alpha = control_by(&mut narrow.blocks[0].children[1], "-alpha-lock");
        assert_eq!(alpha.disabled, Some(Disabled::Narrow));
        assert!(alpha.take().is_none());

        let other_kinds: [fn(&mut flat::LayerRow); 3] = [
            |row| row.text = true,
            |row| row.plugin_kind = Some("layer.plugin".into()),
            |row| row.filter = Some("filter".into()),
        ];
        for change in other_kinds {
            let mut rows = sibling_rows();
            change(&mut rows[1]);
            source.state.lock().unwrap().rows = rows;
            let view = artwork_view("dock", Geometry::new(300.0), inspector.refresh(flat::Context::Ready).unwrap());
            assert!(!view.blocks[0].children[1].controls.iter().any(|c| c.id.ends_with("-alpha-lock")));
        }
        let group = layer(1, "Group", flat::Kind::Group, 0, None);
        source.state.lock().unwrap().rows = vec![group, layer(4, "Paint", flat::Kind::Paint, 1, Some(1))];
        let view = artwork_view("dock", Geometry::new(300.0), inspector.refresh(flat::Context::Ready).unwrap());
        assert!(view.blocks[0].children.iter().all(|row| !row.controls.iter().any(|c| c.id.ends_with("-alpha-lock"))));
        let mut mask = layer(5, "Mask", flat::Kind::Mask, 0, Some(4));
        mask.current = true;
        source.state.lock().unwrap().rows = vec![mask, layer(4, "Paint", flat::Kind::Paint, 0, None)];
        let view = artwork_view("dock", Geometry::new(300.0), inspector.refresh(flat::Context::Ready).unwrap());
        assert!(view.blocks[0].children.iter().all(|row| !row.controls.iter().any(|c| c.id.ends_with("-alpha-lock"))));
        let model_source = ModelSpy::new();
        let mut material = model::Inspector::new(&model_source).unwrap();
        let view = model_view("dock", Geometry::new(300.0), material.refresh(flat::Context::Ready).unwrap());
        let mut all = HashSet::new();
        for block in &view.blocks {
            visit_ids(block, &mut all);
        }
        assert!(!all.iter().any(|id| id.ends_with("-alpha-lock")));
        assert_eq!(*source.calls.lock().unwrap(), 0);
    }

    #[cfg(feature = "core-adapter")]
    #[test]
    fn actual_alpha_lock_switch_updates_only_the_real_current_raster_flag() {
        use menrva_core::{CanvasSession, LayerOption};
        let session = CanvasSession::new(32, 32);
        let bottom = session.layers().into_iter().find(|row| row.current).unwrap().id;
        let top = session.add_layer();
        let mut inspector = flat::Inspector::new(&session).unwrap();
        let real = |id| session.layers().into_iter().find(|row| row.id == id).unwrap();
        assert!(session.layer_options(top).iter().any(|row| row.option == LayerOption::AlphaLock && row.enabled));
        for on in [true, false] {
            let snap = inspector.refresh(flat::Context::Ready).unwrap();
            let before = snap.revision();
            let mut view = artwork_view("dock", Geometry::new(300.0), snap);
            let alpha = control_by(&mut view.blocks[0].children[0], "-alpha-lock");
            assert_eq!(alpha.toggled, Some(!on));
            let Some(Ticket::Artwork(ticket)) = alpha.take() else { panic!("qualified core ticket missing") };
            assert_eq!(inspector.execute(ticket, flat::Context::Ready), flat::Outcome::Applied);
            assert_eq!(session.info().revision, before + 1);
            assert_eq!(real(top).alpha_lock, on);
            assert!(real(top).current);
            assert!(!real(bottom).alpha_lock && !real(bottom).current);
        }
        assert!(session.set_layer_locked(top, true));
        assert!(!session.layer_options(top).iter().any(|row| row.option == LayerOption::AlphaLock && row.enabled));
        let mut view = artwork_view("dock", Geometry::new(300.0), inspector.refresh(flat::Context::Ready).unwrap());
        let disabled = control_by(&mut view.blocks[0].children[0], "-alpha-lock");
        assert_eq!(disabled.disabled, Some(Disabled::Artwork(flat::Disabled::Locked)));
        assert!(disabled.take().is_none());
    }

    #[test]
    fn clipping_switch_uses_exact_current_paint_row_and_actual_core_admission() {
        use crate::{
            focus_accessibility::{OwnerEpoch, Role as FocusRole, Scope},
            layer_focus_bridge::{Domain, LayerFocusIds, Surface},
            panel_focus_contribution::PanelStamp,
        };
        use std::num::NonZeroU64;
        let source = ArtworkSpy::new();
        let mut current = layer(1, "Upper", flat::Kind::Paint, 0, None);
        current.locked = true; // Shipping core permits clipping on a locked paint row.
        let mut below = layer(4, "Lower", flat::Kind::Paint, 0, None);
        below.can_clip = false;
        source.state.lock().unwrap().rows = vec![current, below];
        let mut inspector = flat::Inspector::new(&source).unwrap();
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut plan = artwork_view("dock", Geometry::new(300.0), snap);
        let row = &mut plan.blocks[0].children[0];
        let clip = control_by(row, "-clipping-mask");
        let clip_key = clip.id.clone();
        assert_eq!(clip.toggled, Some(false));
        assert_eq!(clip.disabled, None);
        assert!(clip.accessible.contains("Upper"));
        let Some(Ticket::Artwork(original)) = clip.take() else { panic!("missing original clip ticket") };
        assert!(clip.take().is_none());
        assert!(!plan.blocks[0].children[1].controls.iter().any(|c| c.id.ends_with("-clipping-mask")));
        let owner = OwnerEpoch(NonZeroU64::MIN);
        let mut ids = LayerFocusIds::new(owner, Domain::Artwork);
        let surface = Surface {
            namespace: "dock",
            geometry: Geometry::new(300.0),
            scope: Scope::Workspace,
            tab_base: 20,
            visible: true,
            blend_expanded: false,
        };
        let mounted = ids.artwork(PanelStamp { owner, publication: NonZeroU64::MIN }, surface, snap, None).unwrap();
        let clip_id = mounted.mount.id(&clip_key).unwrap();
        assert!(
            mounted
                .contribution
                .unwrap()
                .controls()
                .any(|c| c.id == clip_id && c.enabled && c.role == FocusRole::Toggle)
        );
        assert_eq!(inspector.execute(original, flat::Context::Ready), flat::Outcome::Applied);
        assert_eq!(*source.requests.lock().unwrap(), [flat::CoreCall::Clip(1, true)]);

        // Project a later owner readback, not an optimistic mutation of the
        // original visual or its ticket bank. The actual core test below
        // verifies the real readback flags.
        source.state.lock().unwrap().rows[0].clipped = true;
        let next = inspector.refresh(flat::Context::Ready).unwrap();
        let mut plan = artwork_view("dock", Geometry::new(300.0), next);
        let clip = control_by(&mut plan.blocks[0].children[0], "-clipping-mask");
        assert_eq!(clip.toggled, Some(true));
        assert_eq!(clip.id, clip_key);
        let mut copy = plan.mounted_visual();
        let copy_clip = control_by(&mut copy.blocks[0].children[0], "-clipping-mask");
        assert_eq!(copy_clip.toggled, Some(true));
        assert!(copy_clip.take().is_none());
        let Some(Ticket::Artwork(original)) = control_by(&mut plan.blocks[0].children[0], "-clipping-mask").take()
        else {
            panic!("missing original unclip ticket")
        };
        assert_eq!(inspector.execute(original, flat::Context::Ready), flat::Outcome::Applied);
        assert_eq!(*source.requests.lock().unwrap(), [flat::CoreCall::Clip(1, true), flat::CoreCall::Clip(1, false)]);
    }

    #[test]
    fn clipping_boundary_and_stale_target_do_not_create_live_actions() {
        use crate::{
            focus_accessibility::{OwnerEpoch, Role as FocusRole, Scope},
            layer_focus_bridge::{Domain, LayerFocusIds, Surface},
            panel_focus_contribution::PanelStamp,
        };
        use std::num::NonZeroU64;
        let source = ArtworkSpy::new();
        let mut base = layer(1, "Bottom", flat::Kind::Paint, 0, None);
        base.can_clip = false;
        source.state.lock().unwrap().rows = vec![base];
        let mut inspector = flat::Inspector::new(&source).unwrap();
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut view = artwork_view("dock", Geometry::new(300.0), snap);
        let clip = control_by(&mut view.blocks[0].children[0], "-clipping-mask");
        let clip_key = clip.id.clone();
        assert_eq!(clip.disabled, Some(Disabled::ClippingBase));
        assert_eq!(clip.toggled, Some(false));
        assert!(clip.take().is_none());
        let owner = OwnerEpoch(NonZeroU64::MIN);
        let mut ids = LayerFocusIds::new(owner, Domain::Artwork);
        let prep = ids
            .artwork(
                PanelStamp { owner, publication: NonZeroU64::MIN },
                Surface {
                    namespace: "dock",
                    geometry: Geometry::new(300.0),
                    scope: Scope::Workspace,
                    tab_base: 20,
                    visible: true,
                    blend_expanded: false,
                },
                snap,
                None,
            )
            .unwrap();
        let id = prep.mount.id(&clip_key).unwrap();
        assert!(prep.contribution.unwrap().controls().any(|c| c.id == id && !c.enabled && c.role == FocusRole::Toggle));

        let mut layers = sibling_rows();
        layers[1].can_clip = true;
        source.state.lock().unwrap().rows = layers;
        let mut view = artwork_view("dock", Geometry::new(300.0), inspector.refresh(flat::Context::Ready).unwrap());
        let Some(Ticket::Artwork(old)) = control_by(&mut view.blocks[0].children[1], "-clipping-mask").take() else {
            panic!("missing original ticket")
        };
        source.state.lock().unwrap().rows[1].can_clip = false;
        assert_eq!(inspector.execute(old, flat::Context::Ready), flat::Outcome::Refused(flat::Disabled::Stale));
        let busy = inspector.refresh(flat::Context::Busy).unwrap();
        let mut view = artwork_view("dock", Geometry::new(300.0), busy);
        assert_eq!(
            control_by(&mut view.blocks[0].children[1], "-clipping-mask").disabled,
            Some(Disabled::Artwork(flat::Disabled::Busy))
        );
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut narrow = artwork_view("dock", Geometry::new(100.0), snap);
        let clip = control_by(&mut narrow.blocks[0].children[1], "-clipping-mask");
        assert_eq!(clip.disabled, Some(Disabled::Narrow));
        assert!(clip.take().is_none());

        // A group or attached mask cannot become the paint-row clipping switch.
        let group = layer(1, "Group", flat::Kind::Group, 0, None);
        let paint = layer(4, "Paint", flat::Kind::Paint, 1, Some(1));
        source.state.lock().unwrap().rows = vec![group, paint];
        let view = artwork_view("dock", Geometry::new(300.0), inspector.refresh(flat::Context::Ready).unwrap());
        assert!(
            view.blocks[0].children.iter().all(|row| !row.controls.iter().any(|c| c.id.ends_with("-clipping-mask")))
        );
        let mut mask = layer(5, "Mask", flat::Kind::Mask, 0, Some(4));
        mask.current = true;
        source.state.lock().unwrap().rows = vec![mask, layer(4, "Paint", flat::Kind::Paint, 0, None)];
        let view = artwork_view("dock", Geometry::new(300.0), inspector.refresh(flat::Context::Ready).unwrap());
        assert!(
            view.blocks[0].children.iter().all(|row| !row.controls.iter().any(|c| c.id.ends_with("-clipping-mask")))
        );
        let source_model = ModelSpy::new();
        let mut model = model::Inspector::new(&source_model).unwrap();
        let view = model_view("dock", Geometry::new(300.0), model.refresh(flat::Context::Ready).unwrap());
        let mut all = HashSet::new();
        for block in &view.blocks {
            visit_ids(block, &mut all);
        }
        assert!(!all.iter().any(|id| id.ends_with("-clipping-mask")));
        assert_eq!(*source.calls.lock().unwrap(), 0);
    }

    #[cfg(feature = "core-adapter")]
    #[test]
    fn actual_clipping_switch_reads_back_only_the_real_core_flag() {
        use menrva_core::{CanvasSession, LayerOption};
        let session = CanvasSession::new(32, 32);
        let bottom = session.layers().into_iter().find(|row| row.current).unwrap().id;
        let top = session.add_layer();
        let mut inspector = flat::Inspector::new(&session).unwrap();
        let real = |id| session.layers().into_iter().find(|row| row.id == id).unwrap();
        assert!(real(top).can_clip);
        assert!(!real(bottom).can_clip);
        assert!(session.set_layer_locked(top, true));
        assert!(session.layer_options(top).iter().any(|row| row.option == LayerOption::ClippingMask && row.enabled));
        for on in [true, false] {
            let snap = inspector.refresh(flat::Context::Ready).unwrap();
            let before = snap.revision();
            let mut view = artwork_view("dock", Geometry::new(300.0), snap);
            let clip = control_by(&mut view.blocks[0].children[0], "-clipping-mask");
            assert_eq!(clip.toggled, Some(!on));
            let Some(Ticket::Artwork(ticket)) = clip.take() else { panic!("qualified core ticket missing") };
            assert_eq!(inspector.execute(ticket, flat::Context::Ready), flat::Outcome::Applied);
            assert_eq!(session.info().revision, before + 1);
            assert_eq!(real(top).clipped, on);
            assert!(real(top).locked && real(top).current);
            assert!(!real(bottom).clipped && !real(bottom).current);
        }
        assert!(session.select_layer(bottom));
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut view = artwork_view("dock", Geometry::new(300.0), snap);
        let disabled = control_by(&mut view.blocks[0].children[1], "-clipping-mask");
        assert_eq!(disabled.disabled, Some(Disabled::ClippingBase));
        assert!(disabled.take().is_none());
    }

    #[test]
    fn adjacent_controls_are_current_row_only_and_redeem_original_direction_once() {
        let source = ArtworkSpy::new();
        source.state.lock().unwrap().rows = sibling_rows();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut wide = artwork_view("dock", Geometry::new(300.0), snap);
        let rows = &mut wide.blocks[0].children;
        assert_eq!(move_controls(&rows[0]).count(), 0);
        assert_eq!(move_controls(&rows[2]).count(), 0);
        assert_eq!(move_controls(&rows[1]).count(), 2);
        let up = control_by(&mut rows[1], "-move-up");
        let up_id = up.id.clone();
        assert!(up.accessible.contains("Move up one paint sibling"));
        assert_eq!(up.disabled, None);
        let Some(Ticket::Artwork(ticket)) = up.take() else { panic!("original up ticket missing") };
        assert!(up.take().is_none());
        let down = control_by(&mut rows[1], "-move-down");
        assert_eq!(down.disabled, None);
        let down_id = down.id.clone();
        let Some(Ticket::Artwork(other)) = down.take() else { panic!("original down ticket missing") };
        assert_ne!(up_id, down_id);
        let compact = artwork_view("dock", Geometry::new(175.0), snap);
        let ids: Vec<_> = move_controls(&compact.blocks[0].children[1]).map(|c| c.id.clone()).collect();
        assert_eq!(ids, [up_id, down_id]);
        assert_eq!(inspector.execute(ticket, flat::Context::Ready), flat::Outcome::Applied);
        assert_eq!(inspector.execute(other, flat::Context::Ready), flat::Outcome::Refused(flat::Disabled::Stale));
        assert_eq!(*source.requests.lock().unwrap(), [flat::CoreCall::MoveSibling(1, 2, flat::SiblingDirection::Up)]);
    }

    #[test]
    fn adjacent_controls_are_mountable_only_on_a_qualified_flat_row() {
        use crate::{
            focus_accessibility::{OwnerEpoch, Role as FocusRole, Scope},
            layer_focus_bridge::{Domain, LayerFocusIds, Surface},
            panel_focus_contribution::PanelStamp,
        };
        use std::num::NonZeroU64;
        let source = ArtworkSpy::new();
        let mut eligible = sibling_rows();
        eligible.pop(); // current is bottom; move down is unavailable
        source.state.lock().unwrap().rows = eligible;
        let mut inspector = flat::Inspector::new(&source).unwrap();
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut view = artwork_view("dock", Geometry::new(300.0), snap);
        let row = &mut view.blocks[0].children[1];
        let up = control_by(row, "-move-up");
        let up_key = up.id.clone();
        assert_eq!(up.disabled, None);
        let down = control_by(row, "-move-down");
        let down_key = down.id.clone();
        assert_eq!(down.disabled, Some(Disabled::Boundary));
        assert!(down.take().is_none());
        assert!(view.blocks[0].details.contains("Drag reorder unavailable"));
        // Mounted visual copies cannot install another action bank.
        let mut copy = view.mounted_visual();
        assert!(control_by(&mut copy.blocks[0].children[1], "-move-up").take().is_none());

        let owner = OwnerEpoch(NonZeroU64::MIN);
        let mut ids = LayerFocusIds::new(owner, Domain::Artwork);
        let surface = |width| Surface {
            namespace: "dock",
            geometry: Geometry::new(width),
            scope: Scope::Workspace,
            tab_base: 20,
            visible: true,
            blend_expanded: false,
        };
        let prep = ids.artwork(PanelStamp { owner, publication: NonZeroU64::MIN }, surface(300.0), snap, None).unwrap();
        let up_id = prep.mount.id(&up_key).unwrap();
        let down_id = prep.mount.id(&down_key).unwrap();
        let contribution = prep.contribution.unwrap();
        assert!(contribution.controls().any(|c| c.id == up_id && c.enabled && c.role == FocusRole::Button));
        assert!(contribution.controls().any(|c| c.id == down_id && !c.enabled && c.role == FocusRole::Button));
        // Another worker read can rename a layer without changing its
        // underlying row identity or its registered directional controls.
        source.state.lock().unwrap().rows[1].name = "Renamed".into();
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let next = ids
            .artwork(PanelStamp { owner, publication: NonZeroU64::new(2).unwrap() }, surface(175.0), snap, None)
            .unwrap();
        assert_eq!(next.mount.id(&up_key), Some(up_id));
        assert_eq!(next.mount.id(&down_key), Some(down_id));
        assert!(next.contribution.unwrap().controls().any(|c| c.id == up_id && c.label.contains("Renamed")));

        let narrow = artwork_view("dock", Geometry::new(100.0), snap);
        assert!(narrow.blocks[0].children.iter().all(|row| move_controls(row).next().is_none()));
        let busy = inspector.refresh(flat::Context::Busy).unwrap();
        assert!(
            artwork_view("dock", Geometry::new(300.0), busy).blocks[0]
                .children
                .iter()
                .all(|row| move_controls(row).next().is_none())
        );
        source.state.lock().unwrap().rows[0].picked = true;
        let picked = inspector.refresh(flat::Context::Ready).unwrap();
        assert!(
            artwork_view("dock", Geometry::new(300.0), picked).blocks[0]
                .children
                .iter()
                .all(|row| move_controls(row).next().is_none())
        );
        let model = ModelSpy::new();
        let mut material = model::Inspector::new(&model).unwrap();
        let view = model_view("dock", Geometry::new(300.0), material.refresh(flat::Context::Ready).unwrap());
        let mut all = HashSet::new();
        for block in &view.blocks {
            visit_ids(block, &mut all);
        }
        assert!(!all.iter().any(|id| id.ends_with("-move-up") || id.ends_with("-move-down")));
        assert_eq!(*source.calls.lock().unwrap(), 0);
    }

    #[test]
    fn adjacent_control_refuses_if_target_changes_after_presentation() {
        let source = ArtworkSpy::new();
        source.state.lock().unwrap().rows = sibling_rows();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        let mut view = artwork_view("dock", Geometry::new(300.0), inspector.refresh(flat::Context::Ready).unwrap());
        let Some(Ticket::Artwork(ticket)) = control_by(&mut view.blocks[0].children[1], "-move-up").take() else {
            panic!("original up ticket missing")
        };
        source.state.lock().unwrap().rows[0].locked = true;
        assert_eq!(inspector.execute(ticket, flat::Context::Ready), flat::Outcome::Refused(flat::Disabled::Stale));
        assert_eq!(*source.calls.lock().unwrap(), 0);
        let mut view = artwork_view("dock", Geometry::new(300.0), inspector.refresh(flat::Context::Ready).unwrap());
        let row = &mut view.blocks[0].children[1];
        let up = control_by(row, "-move-up");
        assert_eq!(up.disabled, Some(Disabled::Artwork(flat::Disabled::Locked)));
        assert!(up.take().is_none());
        assert_eq!(control_by(row, "-move-down").disabled, None);
    }

    #[test]
    fn sealed_tickets_are_one_shot_and_stale_snapshot_does_not_retarget() {
        let source = ArtworkSpy::new();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        let mut plan = artwork_view("dock", Geometry::new(300.0), inspector.refresh(flat::Context::Ready).unwrap());
        let select = control_by(&mut plan.blocks[0].children[1], "-select");
        let slot = Rc::new(RefCell::new(select.take()));
        let same_slot = Rc::clone(&slot);
        assert!(select.take().is_none());
        let Some(Ticket::Artwork(ticket)) = take_activation(&slot) else { panic!("missing sealed ticket") };
        assert!(take_activation(&same_slot).is_none());
        source.state.lock().unwrap().rows[1].name = "Changed elsewhere".into();
        assert_eq!(inspector.execute(ticket, flat::Context::Ready), flat::Outcome::Refused(flat::Disabled::Stale));
        assert_eq!(*source.calls.lock().unwrap(), 0);
    }

    #[test]
    fn narrow_and_busy_disabled_controls_have_no_activation_ticket() {
        let source = ArtworkSpy::new();
        let mut inspector = flat::Inspector::new(&source).unwrap();
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut plan = artwork_view("drawer", Geometry::new(100.0), snap);
        let control = control_by(&mut plan.blocks[0], "-add");
        assert_eq!(control.disabled, Some(Disabled::Narrow));
        assert!(control.take().is_none());
        let busy = inspector.refresh(flat::Context::Busy).unwrap();
        let mut plan = artwork_view("drawer", Geometry::new(300.0), busy);
        let control = control_by(&mut plan.blocks[0], "-add");
        assert_eq!(control.disabled, Some(Disabled::Artwork(flat::Disabled::Busy)));
        assert!(control.take().is_none());
        assert_eq!(*source.calls.lock().unwrap(), 0);
    }

    #[test]
    fn model_channel_tile_names_identify_original_channel_even_when_not_enabled() {
        let source = ModelSpy::new();
        let mut inspector = model::Inspector::new(&source).unwrap();
        for active in model::Channel::ALL {
            for chosen in [false, true] {
                {
                    let mut state = source.state.lock().unwrap();
                    state.scope.channel = active;
                    state.tile_chosen = chosen;
                }
                let snap = inspector.refresh(flat::Context::Ready).unwrap();
                let mut view = model_view("dock", Geometry::new(300.0), snap);
                let row = &mut view.blocks[1].children[2].children[2];
                let tray = &mut row.children[0];
                let mut names = HashSet::new();
                for (channel, suffix) in [
                    (model::Channel::Color, "-tile-color"),
                    (model::Channel::Roughness, "-tile-roughness"),
                    (model::Channel::Metallic, "-tile-metallic"),
                ] {
                    let tile = control_by(tray, suffix);
                    assert_eq!(tile.title, channel.label());
                    assert_eq!(tile.accessible, format!("Choose {} paint channel: Same", channel.label()));
                    assert!(names.insert(tile.accessible.clone()));
                    assert_eq!(tile.toggled, Some(active == channel && chosen));
                    let expected = if active != channel {
                        Some(Disabled::Material(model::Refusal::HostRequired(model::HostRoute::ChannelSwitch)))
                    } else if chosen {
                        Some(Disabled::Material(model::Refusal::NoChange))
                    } else {
                        None
                    };
                    assert_eq!(tile.disabled, expected);
                    assert_eq!(tile.take().is_some(), expected.is_none());
                    assert!(tile.take().is_none());
                }
                assert_eq!(names.len(), 3);
                assert_eq!(tray.controls.iter().any(|c| c.id.ends_with("-leave-tile")), chosen);
            }
        }
        assert_eq!(*source.calls.lock().unwrap(), 0);
    }

    #[test]
    fn model_rows_render_once_and_inactive_part_or_channel_controls_really_refuse() {
        let source = ModelSpy::new();
        let mut inspector = model::Inspector::new(&source).unwrap();
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut view = model_view("dock", Geometry::new(300.0), snap);
        let mut ids = HashSet::new();
        for block in &view.blocks {
            visit_ids(block, &mut ids);
        }
        let active = &mut view.blocks[1];
        assert!(active.badges.contains(&"Active material"));
        assert_eq!(active.children.len(), 3); // two mesh aliases, one stack
        assert_eq!(active.children[2].children.len(), 3);
        let row = &mut active.children[2].children[2];
        assert!(row.badges.contains(&"Shared material"));
        let tray = &mut row.children[0];
        let roughness = control_by(tray, "-tile-roughness");
        assert_eq!(
            roughness.disabled,
            Some(Disabled::Material(model::Refusal::HostRequired(model::HostRoute::ChannelSwitch)))
        );
        assert!(roughness.take().is_none());
        let other = &mut view.blocks[2];
        assert_eq!(other.children.len(), 1); // mesh only, no invented layer stack
        let cross_part = control_by(&mut other.children[0], "-select");
        assert_eq!(
            cross_part.disabled,
            Some(Disabled::Material(model::Refusal::HostRequired(model::HostRoute::TextureSetSwitch)))
        );
        assert!(cross_part.take().is_none());
        assert_eq!(*source.calls.lock().unwrap(), 0);
    }

    #[test]
    fn panel_controls_scope_identity_even_when_labels_and_local_layer_ids_match() {
        let one = ArtworkSpy::new();
        let two = ArtworkSpy::new();
        let mut first = flat::Inspector::new(&one).unwrap();
        let mut second = flat::Inspector::new(&two).unwrap();
        let geometry = Geometry::new(264.0);
        let mut a = artwork_view("dock", geometry, first.refresh(flat::Context::Ready).unwrap());
        let mut b = artwork_view("dock", geometry, second.refresh(flat::Context::Ready).unwrap());
        assert_ne!(control_by(&mut a.blocks[0], "-add").id, control_by(&mut b.blocks[0], "-add").id);
        let model = ModelSpy::new();
        let mut inspector = model::Inspector::new(&model).unwrap();
        let mut first = model_view("dock", geometry, inspector.refresh(flat::Context::Ready).unwrap());
        let header = control_by(&mut first.blocks[0], "-add").id.clone();
        let mesh_row = first.blocks[1].children[0].id.clone();
        let mesh_control = control_by(&mut first.blocks[1].children[0], "-lock").id.clone();
        model.state.lock().unwrap().scope.channel = model::Channel::Metallic;
        let mut next = model_view("dock", geometry, inspector.refresh(flat::Context::Ready).unwrap());
        assert_ne!(control_by(&mut next.blocks[0], "-add").id, header);
        assert_eq!(next.blocks[1].children[0].id, mesh_row);
        assert_ne!(control_by(&mut next.blocks[1].children[0], "-lock").id, mesh_control);
    }

    #[test]
    fn model_ticket_scope_survives_view_rerender_not_core_channel_or_part_change() {
        let source = ModelSpy::new();
        let mut inspector = model::Inspector::new(&source).unwrap();
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut view = model_view("dock", Geometry::new(300.0), snap);
        let row = &mut view.blocks[1].children[2].children[2];
        let color_id = row.id.clone();
        let Some(Ticket::Material(stale)) = control_by(row, "-visibility").take() else {
            panic!("missing model ticket")
        };
        source.state.lock().unwrap().scope.channel = model::Channel::Roughness;
        assert_eq!(inspector.execute(stale, flat::Context::Ready), model::Outcome::Refused(model::Refusal::Stale));
        let snap = inspector.refresh(flat::Context::Ready).unwrap();
        let mut view = model_view("dock", Geometry::new(300.0), snap);
        let row = &mut view.blocks[1].children[2].children[2];
        assert_ne!(row.id, color_id);
        let Some(Ticket::Material(stale)) = control_by(row, "-visibility").take() else {
            panic!("missing model ticket")
        };
        {
            let mut state = source.state.lock().unwrap();
            state.scope.part = 1;
            state.active_meshes = vec![2];
        }
        assert_eq!(inspector.execute(stale, flat::Context::Ready), model::Outcome::Refused(model::Refusal::Stale));
        assert_eq!(*source.calls.lock().unwrap(), 0);
    }
}
