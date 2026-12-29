//! A host-captured, advisory layer placement view. It does not acquire
//! pointer capture, move the document, synthesize an undo step, or offer
//! a direct structural action. Native core placement remains its owner.

use crate::{layers_panel as flat, model_layers_panel as model};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKey {
    Artwork(flat::RowKey),
    Material(model::RowKey),
}

impl RowKey {
    pub fn element_id(self) -> String {
        match self {
            Self::Artwork(key) => key.element_id(),
            Self::Material(key) => key.element_id(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Artwork(flat::HostRoute),
    Material(model::HostRoute),
}

#[derive(Clone, Copy)]
pub enum Snapshot<'s> {
    Artwork(&'s flat::Snapshot),
    Material(&'s model::Snapshot),
}

impl Snapshot<'_> {
    fn same(self, other: Snapshot<'_>) -> bool {
        match (self, other) {
            (Self::Artwork(a), Snapshot::Artwork(b)) => a.key() == b.key(),
            // The original immutable model snapshot remains borrowed. It
            // cannot be replaced in its owner while the lease is alive.
            // Pointer equality here is exact object identity, not a
            // recyclable numerical ID or an ownership guess from revision.
            (Self::Material(a), Snapshot::Material(b)) => std::ptr::eq(a, b),
            _ => false,
        }
    }

    fn host_route(self, row: RowKey) -> Result<Route, Refusal> {
        match (self, row) {
            (Self::Artwork(snap), RowKey::Artwork(key)) => {
                let route = flat::HostRoute::DragReorder;
                match snap.row_enabled(key, &flat::RowAction::Host(route)) {
                    Err(flat::Disabled::HostRequired(actual)) if actual == route => Ok(Route::Artwork(route)),
                    Err(error) => Err(Refusal::ArtworkAdmission(error)),
                    Ok(()) => Err(Refusal::Unqualified),
                }
            }
            (Self::Material(snap), RowKey::Material(key)) => {
                let route = model::HostRoute::DragOrMerge;
                match snap.row_enabled(key, &model::RowAction::Host(route)) {
                    Err(model::Refusal::HostRequired(actual)) if actual == route => Ok(Route::Material(route)),
                    Err(error) => Err(Refusal::MaterialAdmission(error)),
                    Ok(()) => Err(Refusal::Unqualified),
                }
            }
            _ => Err(Refusal::ForeignScope),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Stale,
    ForeignScope,
    Missing,
    MaskSource,
    MaskOnto,
    Locked,
    IncompleteSubtree,
    MultipleOrHiddenSelection,
    OwnUnit,
    Privacy,
    WrongKind,
    NoChange,
    Empty,
    InvalidGeometry,
    MissingGeometry,
    Outside,
    WrongCapture,
    WrongInput,
    Cancelled,
    Released,
    NoPreview,
    LayoutChanged,
    PlacementChanged,
    Unqualified,
    ArtworkAdmission(flat::Disabled),
    MaterialAdmission(model::Refusal),
}

impl Refusal {
    pub fn reason(self) -> &'static str {
        match self {
            Self::Stale => "The original layer snapshot was replaced",
            Self::ForeignScope => "This row belongs to another document, material or channel",
            Self::Missing => "The row is not in the original visible stack",
            Self::MaskSource => "Move the paint owner; a mask stays with it",
            Self::MaskOnto => "A mask is not an independent group destination",
            Self::Locked => "The row or visible unit is locked",
            Self::IncompleteSubtree => "Expand the group to review its complete units",
            Self::MultipleOrHiddenSelection => "The actual chosen units require the structural host",
            Self::OwnUnit => "A layer cannot move into or beside its own unit",
            Self::Privacy => "A public layer cannot enter private ancestry",
            Self::WrongKind => "That placement does not apply to this row type",
            Self::NoChange => "Already at this position",
            Self::Empty => "No layer rows are available",
            Self::InvalidGeometry => "No valid current row geometry",
            Self::MissingGeometry => "The destination is outside laid-out rows",
            Self::Outside => "Release inside the layer inspector",
            Self::WrongCapture => "This event belongs to a different input capture",
            Self::WrongInput => "This action needs the corresponding captured input",
            Self::Cancelled => "The placement was cancelled",
            Self::Released => "The proposal was already released",
            Self::NoPreview => "There is no current insertion proposal",
            Self::LayoutChanged => "The list scrolled or moved; review the new insertion point",
            Self::PlacementChanged => "The exact destination changed; review it first",
            Self::Unqualified => "No structural layer action is qualified",
            Self::ArtworkAdmission(_) | Self::MaterialAdmission(_) => "The original inspector refused this row",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub key: RowKey,
    pub name: String,
    pub kind: flat::Kind,
    /// Group parent for group/paint; paint owner for mask.
    pub parent: Option<RowKey>,
    pub depth: u32,
    pub collapsed: bool,
    pub locked: bool,
    pub private: bool,
    pub current: bool,
    pub picked: bool,
}

pub struct Tree<'s> {
    snapshot: Snapshot<'s>,
    rows: Vec<Row>,
    indices: HashMap<RowKey, usize>,
}

fn project(key: RowKey, parent: Option<RowKey>, data: &flat::LayerRow) -> Row {
    Row {
        key,
        parent,
        name: data.name.clone(),
        kind: data.kind,
        depth: data.depth,
        collapsed: data.collapsed,
        locked: data.locked,
        private: data.private,
        current: data.current,
        picked: data.picked,
    }
}

impl<'s> Tree<'s> {
    pub fn new(snapshot: Snapshot<'s>) -> Result<Self, Refusal> {
        let rows: Vec<Row> = match snapshot {
            Snapshot::Artwork(snap) => snap
                .rows()
                .map(|row| {
                    let parent = match row.parent {
                        flat::Parent::Root => None,
                        flat::Parent::Group(key) | flat::Parent::MaskOwner(key) => Some(RowKey::Artwork(key)),
                    };
                    project(RowKey::Artwork(row.key), parent, row.data)
                })
                .collect(),
            Snapshot::Material(snap) => {
                let part = snap.materials().find(|part| part.active).ok_or(Refusal::Empty)?;
                snap.rows(part.key)
                    .map_err(Refusal::MaterialAdmission)?
                    .map(|row| {
                        let parent = match row.parent {
                            model::RowParent::Material(_) => None,
                            model::RowParent::Group(key) | model::RowParent::MaskOf(key) => Some(RowKey::Material(key)),
                        };
                        project(RowKey::Material(row.key), parent, row.layer)
                    })
                    .collect()
            }
        };
        if rows.is_empty() {
            return Err(Refusal::Empty);
        }
        let mut indices = HashMap::with_capacity(rows.len());
        for (index, row) in rows.iter().enumerate() {
            if indices.insert(row.key, index).is_some() {
                return Err(Refusal::InvalidGeometry);
            }
        }
        Ok(Self { snapshot, rows, indices })
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    fn check_snapshot(&self, current: Snapshot<'_>) -> Result<(), Refusal> {
        if self.snapshot.same(current) { Ok(()) } else { Err(Refusal::Stale) }
    }

    fn row(&self, key: RowKey) -> Result<&Row, Refusal> {
        self.snapshot.host_route(key)?;
        self.indices.get(&key).and_then(|&index| self.rows.get(index)).ok_or(Refusal::Missing)
    }

    fn raw(&self, key: RowKey) -> Option<&Row> {
        self.indices.get(&key).and_then(|&index| self.rows.get(index))
    }

    fn unit_owner(&self, key: RowKey) -> Result<RowKey, Refusal> {
        let row = self.row(key)?;
        if row.kind == flat::Kind::Mask {
            let owner = row.parent.ok_or(Refusal::Missing)?;
            if self.row(owner)?.kind != flat::Kind::Paint {
                return Err(Refusal::WrongKind);
            }
            Ok(owner)
        } else {
            Ok(key)
        }
    }

    fn inside(&self, row: RowKey, group: RowKey) -> bool {
        let mut cursor = self.raw(row).and_then(|r| r.parent);
        // Snapshot projection already validates the hierarchy. Bound even
        // a malformed chain so a hostile/stale view cannot loop.
        for _ in 0..self.rows.len() {
            let Some(parent) = cursor else { return false };
            if parent == group {
                return true;
            }
            cursor = self.raw(parent).and_then(|r| r.parent);
        }
        false
    }

    fn unit(&self, key: RowKey) -> Result<Vec<RowKey>, Refusal> {
        let owner = self.unit_owner(key)?;
        let root = self.row(owner)?;
        Ok(self
            .rows
            .iter()
            .filter(|r| {
                r.key == owner
                    || (r.kind == flat::Kind::Mask && r.parent == Some(owner))
                    || (root.kind == flat::Kind::Group && self.inside(r.key, owner))
            })
            .map(|r| r.key)
            .collect())
    }

    fn private(&self, row: RowKey) -> bool {
        let mut cursor = Some(row);
        for _ in 0..self.rows.len() {
            let Some(key) = cursor else { return false };
            let Some(row) = self.raw(key) else { return false };
            if row.private {
                return true;
            }
            cursor = row.parent;
        }
        false
    }

    /// Only a single visible complete unit is previewable. The shipping
    /// engine expands chosen roots/masks and hidden selected descendants;
    /// this projection deliberately refuses to guess those moving units.
    fn source(&self, key: RowKey) -> Result<&Row, Refusal> {
        let row = self.row(key)?;
        if row.kind == flat::Kind::Mask {
            return Err(Refusal::MaskSource);
        }
        if row.locked {
            return Err(Refusal::Locked);
        }
        if (row.current || row.picked) && self.rows.iter().any(|r| r.picked || r.collapsed) {
            return Err(Refusal::MultipleOrHiddenSelection);
        }
        for key in self.unit(key)? {
            let row = self.row(key)?;
            if row.locked {
                return Err(Refusal::Locked);
            }
            if row.kind == flat::Kind::Group && row.collapsed {
                return Err(Refusal::IncompleteSubtree);
            }
        }
        Ok(row)
    }

    fn siblings(&self, parent: Option<RowKey>) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(move |row| row.kind != flat::Kind::Mask && row.parent == parent)
    }

    fn placement(&self, source: RowKey, position: Position) -> Result<Placement, Refusal> {
        let row = self.source(source)?;
        let (position, parent) = match position {
            Position::Stays => return Err(Refusal::NoChange),
            Position::Bottom => (Position::Bottom, None),
            Position::Above(target) | Position::Below(target) => {
                // Core slot maps a mask's row to its actual paint unit.
                let target = self.unit_owner(target)?;
                let target_row = self.row(target)?;
                if target_row.locked {
                    return Err(Refusal::Locked);
                }
                let canonical = if matches!(position, Position::Above(_)) {
                    Position::Above(target)
                } else {
                    Position::Below(target)
                };
                (canonical, target_row.parent)
            }
            Position::OntoGroup(target) | Position::OntoPaint(target) => {
                let target_row = self.row(target)?;
                if target_row.kind == flat::Kind::Mask {
                    return Err(Refusal::MaskOnto);
                }
                if target_row.locked {
                    return Err(Refusal::Locked);
                }
                if matches!(position, Position::OntoGroup(_)) {
                    if target_row.kind != flat::Kind::Group {
                        return Err(Refusal::WrongKind);
                    }
                    if target_row.collapsed {
                        return Err(Refusal::IncompleteSubtree);
                    }
                    (position, Some(target))
                } else {
                    if target_row.kind != flat::Kind::Paint {
                        return Err(Refusal::WrongKind);
                    }
                    (position, target_row.parent)
                }
            }
        };
        let unit = self.unit(source)?;
        if position.target().is_some_and(|target| unit.contains(&target))
            || parent.is_some_and(|p| p == source || self.inside(p, source))
        {
            return Err(Refusal::OwnUnit);
        }
        if parent.is_some_and(|group| self.row(group).is_ok_and(|r| r.locked)) {
            return Err(Refusal::Locked);
        }
        if parent.is_some_and(|group| self.private(group)) && !self.private(source) {
            return Err(Refusal::Privacy);
        }

        // A small read-only adjacency check, not a trial move or copied
        // document. The actual core alone decides whether a nontrivial
        // placement changes topology, clipping or privacy.
        if parent == row.parent {
            let siblings: Vec<_> = self.siblings(parent).map(|r| r.key).collect();
            let at = siblings.iter().position(|&key| key == source).ok_or(Refusal::Missing)?;
            let next = at.checked_add(1).and_then(|i| siblings.get(i)).copied();
            let prior = at.checked_sub(1).and_then(|i| siblings.get(i)).copied();
            let unchanged = match position {
                Position::Above(target) => next == Some(target),
                Position::Below(target) => prior == Some(target),
                Position::Bottom => next.is_none(),
                Position::OntoGroup(_) => prior.is_none(),
                Position::OntoPaint(_) | Position::Stays => false,
            };
            if unchanged {
                return Err(Refusal::NoChange);
            }
        }
        Ok(Placement { position, parent, route: self.snapshot.host_route(source)? })
    }

    fn keyboard_position(&self, source: RowKey, direction: Direction) -> Result<Position, Refusal> {
        let row = self.source(source)?;
        let mut siblings = self.siblings(row.parent).peekable();
        let mut prior = None;
        while let Some(candidate) = siblings.next() {
            if candidate.key == source {
                return match direction {
                    Direction::Up => prior.map(Position::Above).ok_or(Refusal::NoChange),
                    Direction::Down => siblings.peek().map(|next| Position::Below(next.key)).ok_or(Refusal::NoChange),
                };
            }
            prior = Some(candidate.key);
        }
        Err(Refusal::Missing)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    Stays,
    Above(RowKey),
    Below(RowKey),
    /// Real core Onto semantics, not a new merge/rasterization operation.
    OntoGroup(RowKey),
    OntoPaint(RowKey),
    Bottom,
}

impl Position {
    pub fn target(self) -> Option<RowKey> {
        match self {
            Self::Above(key) | Self::Below(key) | Self::OntoGroup(key) | Self::OntoPaint(key) => Some(key),
            Self::Stays | Self::Bottom => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Placement {
    position: Position,
    parent: Option<RowKey>,
    route: Route,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    fn valid(self) -> bool {
        [self.left, self.top, self.right, self.bottom].into_iter().all(f32::is_finite)
            && self.right > self.left
            && self.bottom > self.top
            && (self.right - self.left).is_finite()
            && (self.bottom - self.top).is_finite()
    }
    fn contains(self, point: Point) -> bool {
        point.x >= self.left && point.x < self.right && point.y >= self.top && point.y < self.bottom
    }
    fn intersection(self, other: Self) -> Option<Self> {
        let rect = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        rect.valid().then_some(rect)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaidRow {
    pub key: RowKey,
    pub rect: Rect,
}

pub struct Layout<'s> {
    snapshot: Snapshot<'s>,
    epoch: u64,
    viewport: Rect,
    rows: Vec<LaidRow>,
}

/// Host supplies current measured window-coordinate rows and its layout
/// generation. This validates rather than synthesizes row rectangles; the
/// actual scroll/clip/input owner remains with the host.
impl<'s> Layout<'s> {
    pub fn new(tree: &Tree<'s>, epoch: u64, viewport: Rect, rows: Vec<LaidRow>) -> Result<Self, Refusal> {
        if epoch == 0 || !viewport.valid() || rows.is_empty() {
            return Err(Refusal::InvalidGeometry);
        }
        let mut seen = HashSet::new();
        let mut previous: Option<(usize, f32)> = None;
        for row in &rows {
            let index = *tree.indices.get(&row.key).ok_or(Refusal::ForeignScope)?;
            if !seen.insert(row.key) || !row.rect.valid() || row.rect.intersection(viewport).is_none() {
                return Err(Refusal::InvalidGeometry);
            }
            if previous
                .is_some_and(|(old_index, bottom)| old_index.checked_add(1) != Some(index) || bottom > row.rect.top)
            {
                return Err(Refusal::InvalidGeometry);
            }
            previous = Some((index, row.rect.bottom));
        }
        Ok(Self { snapshot: tree.snapshot, epoch, viewport, rows })
    }

    fn rect(&self, key: RowKey) -> Result<Rect, Refusal> {
        self.rows.iter().find(|row| row.key == key).map(|row| row.rect).ok_or(Refusal::MissingGeometry)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Marker {
    Insertion(Rect),
    GroupTarget(Rect),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Indicator {
    pub marker: Marker,
    pub text: String,
}

fn indicator(tree: &Tree<'_>, layout: &Layout<'_>, place: Placement) -> Result<Indicator, Refusal> {
    if !tree.snapshot.same(layout.snapshot) {
        return Err(Refusal::Stale);
    }
    let boundary = |key: RowKey, top: bool| -> Result<Rect, Refusal> {
        let unit = tree.unit(key)?;
        let boundary = if top { unit.first() } else { unit.last() }.ok_or(Refusal::Missing)?;
        layout.rect(*boundary)
    };
    let line = |rect: Rect, y: f32| -> Result<Marker, Refusal> {
        let bar = Rect { left: rect.left, top: y - 1.0, right: rect.right, bottom: y + 1.0 };
        bar.intersection(layout.viewport).map(Marker::Insertion).ok_or(Refusal::MissingGeometry)
    };
    let (marker, target) = match place.position {
        Position::Above(key) => {
            let r = boundary(key, true)?;
            (line(r, r.top)?, format!("Above {}", tree.row(key)?.name))
        }
        Position::Below(key) => {
            let r = boundary(key, false)?;
            (line(r, r.bottom)?, format!("Below {}", tree.row(key)?.name))
        }
        Position::Bottom => {
            let last = tree.rows.last().ok_or(Refusal::Empty)?;
            let r = layout.rect(last.key)?;
            (line(r, r.bottom)?, "At root bottom".into())
        }
        Position::OntoGroup(key) | Position::OntoPaint(key) => {
            let r = layout.rect(key)?.intersection(layout.viewport).ok_or(Refusal::MissingGeometry)?;
            let label = if matches!(place.position, Position::OntoGroup(_)) { "Into group" } else { "New group with" };
            (Marker::GroupTarget(r), format!("{label} {}", tree.row(key)?.name))
        }
        Position::Stays => return Err(Refusal::NoChange),
    };
    Ok(Indicator { marker, text: format!("{target} · Structural reorder host required") })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Input {
    Pointer,
    Keyboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Active,
    Cancelled,
    Released,
}

/// Existing capture token (or keyboard focus lease) comes from the
/// application; this type neither mints nor acquires another capture.
pub struct CapturedDrag<'s, C> {
    tree: Tree<'s>,
    source: RowKey,
    capture: C,
    input: Input,
    state: State,
    latest: Option<(u64, Placement, Indicator)>,
}

impl<'s, C: Copy + Eq> CapturedDrag<'s, C> {
    pub fn begin_pointer(
        tree: Tree<'s>,
        source: RowKey,
        capture: C,
        layout: &Layout<'s>,
        down: Point,
    ) -> Result<Self, Refusal> {
        tree.source(source)?;
        if !tree.snapshot.same(layout.snapshot) {
            return Err(Refusal::Stale);
        }
        if !layout.viewport.contains(down) || !layout.rect(source)?.contains(down) {
            return Err(Refusal::Outside);
        }
        Ok(Self { tree, source, capture, input: Input::Pointer, state: State::Active, latest: None })
    }

    pub fn begin_keyboard(tree: Tree<'s>, source: RowKey, capture: C) -> Result<Self, Refusal> {
        tree.source(source)?;
        Ok(Self { tree, source, capture, input: Input::Keyboard, state: State::Active, latest: None })
    }

    fn active(&self, capture: C, input: Input) -> Result<(), Refusal> {
        if self.capture != capture {
            return Err(Refusal::WrongCapture);
        }
        if self.input != input {
            return Err(Refusal::WrongInput);
        }
        match self.state {
            State::Active => Ok(()),
            State::Cancelled => Err(Refusal::Cancelled),
            State::Released => Err(Refusal::Released),
        }
    }

    fn preview(
        &mut self,
        capture: C,
        input: Input,
        current: Snapshot<'_>,
        layout: &Layout<'_>,
        position: Position,
    ) -> Result<&Indicator, Refusal> {
        self.active(capture, input)?;
        self.latest = None;
        if let Err(refused) = self.tree.check_snapshot(current) {
            self.state = State::Cancelled;
            return Err(refused);
        }
        if !self.tree.snapshot.same(layout.snapshot) {
            self.state = State::Cancelled;
            return Err(Refusal::Stale);
        }
        let place = self.tree.placement(self.source, position)?;
        let marker = indicator(&self.tree, layout, place)?;
        self.latest = Some((layout.epoch, place, marker));
        self.latest.as_ref().map(|(_, _, indicator)| indicator).ok_or(Refusal::NoPreview)
    }

    /// Position is the explicit semantic proposal from the host's measured
    /// hit bands or actual RowDragging route. This adapter does not
    /// duplicate desktop dwell, gap-opening, scroll or pointer capture.
    pub fn pointer_preview(
        &mut self,
        capture: C,
        current: Snapshot<'_>,
        layout: &Layout<'_>,
        at: Point,
        position: Position,
    ) -> Result<&Indicator, Refusal> {
        self.active(capture, Input::Pointer)?;
        if !layout.viewport.contains(at) {
            self.latest = None;
            return Err(Refusal::Outside);
        }
        self.preview(capture, Input::Pointer, current, layout, position)
    }

    pub fn keyboard_preview(
        &mut self,
        capture: C,
        current: Snapshot<'_>,
        layout: &Layout<'_>,
        direction: Direction,
    ) -> Result<&Indicator, Refusal> {
        self.active(capture, Input::Keyboard)?;
        self.latest = None;
        if let Err(refused) = self.tree.check_snapshot(current) {
            self.state = State::Cancelled;
            return Err(refused);
        }
        let position = self.tree.keyboard_position(self.source, direction)?;
        self.preview(capture, Input::Keyboard, current, layout, position)
    }

    /// Additional explicit accessible target selection, e.g. choose "Into
    /// group", "New group with" or "Bottom"; never auto-merge on arrow.
    pub fn keyboard_target(
        &mut self,
        capture: C,
        current: Snapshot<'_>,
        layout: &Layout<'_>,
        position: Position,
    ) -> Result<&Indicator, Refusal> {
        self.preview(capture, Input::Keyboard, current, layout, position)
    }

    pub fn cancel(&mut self, capture: C) -> Result<(), Refusal> {
        if self.capture != capture {
            return Err(Refusal::WrongCapture);
        }
        if self.state != State::Active {
            return Err(if self.state == State::Cancelled { Refusal::Cancelled } else { Refusal::Released });
        }
        self.state = State::Cancelled;
        self.latest = None;
        Ok(())
    }

    pub fn current_indicator(&self) -> Option<&Indicator> {
        self.latest.as_ref().map(|(_, _, indicator)| indicator)
    }

    fn release(
        &mut self,
        capture: C,
        input: Input,
        current: Snapshot<'_>,
        layout: &Layout<'_>,
        position: Position,
    ) -> Result<HostRequired<'s>, Refusal> {
        self.active(capture, input)?;
        // A release attempt with the proper capture is terminal, including
        // refusal. A fresh capture is required to try again.
        self.state = State::Released;
        let (epoch, preview, shown) = self.latest.take().ok_or(Refusal::NoPreview)?;
        self.tree.check_snapshot(current)?;
        if epoch != layout.epoch {
            return Err(Refusal::LayoutChanged);
        }
        let place = self.tree.placement(self.source, position)?;
        if place != preview || indicator(&self.tree, layout, place)? != shown {
            return Err(Refusal::PlacementChanged);
        }
        Ok(HostRequired { snapshot: self.tree.snapshot, source: self.source, place })
    }

    pub fn pointer_release(
        &mut self,
        capture: C,
        current: Snapshot<'_>,
        layout: &Layout<'_>,
        at: Point,
        position: Position,
    ) -> Result<HostRequired<'s>, Refusal> {
        self.active(capture, Input::Pointer)?;
        if !layout.viewport.contains(at) {
            self.state = State::Released;
            self.latest = None;
            return Err(Refusal::Outside);
        }
        self.release(capture, Input::Pointer, current, layout, position)
    }

    pub fn keyboard_release(
        &mut self,
        capture: C,
        current: Snapshot<'_>,
        layout: &Layout<'_>,
    ) -> Result<HostRequired<'s>, Refusal> {
        self.active(capture, Input::Keyboard)?;
        let position = self.latest.as_ref().map(|(_, placement, _)| placement.position).unwrap_or(Position::Stays);
        self.release(capture, Input::Keyboard, current, layout, position)
    }
}

/// A sealed original-snapshot proposal for the future structural host.
/// This is deliberately NOT an ActionRequest/Applied/undo receipt.
pub struct HostRequired<'s> {
    snapshot: Snapshot<'s>,
    source: RowKey,
    place: Placement,
}

impl HostRequired<'_> {
    pub fn source(&self) -> RowKey {
        self.source
    }
    pub fn destination(&self) -> Position {
        self.place.position
    }
    pub fn parent(&self) -> Option<RowKey> {
        self.place.parent
    }
    pub fn route(&self) -> Route {
        self.place.route
    }
    /// Pure exact origin requalification, not authorization to mutate
    /// or an implementation of the unavailable core structural route.
    pub fn still_original(&self, current: Snapshot<'_>) -> bool {
        self.snapshot.same(current)
    }
}

pub mod native {
    use super::*;
    use crate::layer_inspector_view::Tokens;
    use gpui::{Bounds, Canvas, Div, Role, Stateful, canvas, div, fill, point, prelude::*, px, rgb, size};

    /// Paint-only overlay inside the existing inspector capture/window.
    /// The measured coordinates are absolute window positions, as in the
    /// core row geometry. No on_drag, on_drop, or separate pointer capture.
    pub fn insertion(indicator: Indicator, tokens: Tokens) -> Canvas<()> {
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let rect = match indicator.marker {
                    Marker::Insertion(rect) | Marker::GroupTarget(rect) => rect,
                };
                if !rect.valid() {
                    return;
                }
                let paint = |window: &mut gpui::Window, rect: Rect| {
                    window.paint_quad(fill(
                        Bounds::new(
                            point(px(rect.left), px(rect.top)),
                            size(px(rect.right - rect.left), px(rect.bottom - rect.top)),
                        ),
                        rgb(tokens.focus),
                    ));
                };
                match indicator.marker {
                    Marker::Insertion(_) => paint(window, rect),
                    Marker::GroupTarget(_) => {
                        let t = 2.0_f32.min((rect.right - rect.left) * 0.5).min((rect.bottom - rect.top) * 0.5);
                        for line in [
                            Rect { bottom: rect.top + t, ..rect },
                            Rect { top: rect.bottom - t, ..rect },
                            Rect { right: rect.left + t, ..rect },
                            Rect { left: rect.right - t, ..rect },
                        ] {
                            paint(window, line);
                        }
                    }
                }
            },
        )
        .size_full()
    }

    /// Mount beside the proposed marker as visible/accessible status.
    /// No button or actionable route is fabricated.
    pub fn status(
        namespace: &str,
        indicator: Option<&Indicator>,
        refused: Option<Refusal>,
        tokens: Tokens,
    ) -> Stateful<Div> {
        let id = format!("{namespace}-layer-reorder-status");
        let text = refused
            .map(|error| error.reason().to_owned())
            .or_else(|| indicator.map(|value| value.text.clone()))
            .unwrap_or_else(|| "Structural reordering is not connected".into());
        div()
            .id(id.clone())
            .accessibility_id(id)
            .role(Role::Status)
            .aria_label(text.clone())
            .p_2()
            .text_sm()
            .text_color(rgb(tokens.muted))
            .child(text)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
    use super::*;
    use std::sync::{Arc, Mutex};

    fn item(id: u64, kind: flat::Kind, parent: Option<u64>, depth: u32) -> flat::LayerRow {
        flat::LayerRow {
            id,
            name: "Duplicate".into(),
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
    fn rows() -> Vec<flat::LayerRow> {
        // group 9 contains subgroup 8 and paint 4; mask 6 belongs to paint 5.
        vec![
            item(9, flat::Kind::Group, None, 0),
            item(8, flat::Kind::Group, Some(9), 1),
            item(6, flat::Kind::Mask, Some(5), 2),
            item(5, flat::Kind::Paint, Some(8), 2),
            item(4, flat::Kind::Paint, Some(9), 1),
            item(3, flat::Kind::Paint, None, 0),
            item(2, flat::Kind::Paint, None, 0),
            item(1, flat::Kind::Paint, None, 0),
        ]
    }
    struct Source {
        state: Mutex<flat::ReadState>,
        calls: Mutex<Vec<flat::CoreCall>>,
    }
    impl Source {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                state: Mutex::new(flat::ReadState {
                    revision: 1,
                    model: false,
                    rows: rows(),
                    modes: vec![flat::BlendChoice { id: 7, label: "Normal".into() }],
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
    impl flat::LayerSource for Source {
        fn read_layers(&self) -> Result<flat::ReadState, flat::Disabled> {
            Ok(self.state.lock().unwrap().clone())
        }
        fn apply(&self, call: flat::CoreCall) -> Result<(), flat::Disabled> {
            self.calls.lock().unwrap().push(call);
            Ok(())
        }
    }
    struct ModelSource {
        state: Mutex<model::ReadModel>,
        calls: Mutex<Vec<model::ModelCall>>,
    }
    impl ModelSource {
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
                        model::Mesh { name: "Twin".into(), part: 1, hidden: false, locked: false },
                    ],
                    active_meshes: vec![0],
                    layers: rows(),
                    blends: vec![flat::BlendChoice { id: 7, label: "Normal".into() }],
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
    impl model::ModelSource for ModelSource {
        fn read_model(&self) -> Result<model::ReadModel, model::Refusal> {
            Ok(self.state.lock().unwrap().clone())
        }
        fn apply_model(&self, call: model::ModelCall) -> Result<(), model::Refusal> {
            self.calls.lock().unwrap().push(call);
            Ok(())
        }
    }
    fn key(tree: &Tree<'_>, id: u64) -> RowKey {
        tree.rows()
            .iter()
            .find(|row| match row.key {
                RowKey::Artwork(key) => key.layer() == id,
                RowKey::Material(key) => key.layer() == id,
            })
            .unwrap()
            .key
    }
    fn viewport() -> Rect {
        Rect { left: 0.0, top: 0.0, right: 220.0, bottom: 440.0 }
    }
    fn laid(tree: &Tree<'_>) -> Vec<LaidRow> {
        tree.rows()
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let top = 10.0 + i as f32 * 44.0;
                LaidRow {
                    key: row.key,
                    rect: Rect { left: 12.0 + row.depth as f32 * 10.0, top, right: 210.0, bottom: top + 40.0 },
                }
            })
            .collect()
    }
    fn layout<'s>(tree: &Tree<'s>, epoch: u64) -> Layout<'s> {
        Layout::new(tree, epoch, viewport(), laid(tree)).unwrap()
    }

    #[test]
    fn top_first_mask_whole_units_and_nested_group_positions_are_advisory_exact_route() {
        let src = Source::new();
        let mut owner = flat::Inspector::new(&src).unwrap();
        let snap = owner.refresh(flat::Context::Ready).unwrap();
        let tree = Tree::new(Snapshot::Artwork(snap)).unwrap();
        assert_eq!(tree.unit(key(&tree, 5)).unwrap(), [key(&tree, 6), key(&tree, 5)]);
        assert_eq!(
            tree.unit(key(&tree, 9)).unwrap(),
            [key(&tree, 9), key(&tree, 8), key(&tree, 6), key(&tree, 5), key(&tree, 4)]
        );
        assert_eq!(tree.source(key(&tree, 6)).err(), Some(Refusal::MaskSource));
        let lay = layout(&tree, 7);
        let source = key(&tree, 2);
        let group = key(&tree, 8);
        let mask = key(&tree, 6);
        let paint = key(&tree, 5);
        let root = key(&tree, 3);
        let lower = key(&tree, 1);
        let place = tree.placement(source, Position::Above(mask)).unwrap();
        assert_eq!(place.position, Position::Above(paint));
        assert_eq!(place.parent, Some(group));
        let marker = indicator(&tree, &lay, place).unwrap();
        assert!(matches!(marker.marker,Marker::Insertion(r) if r.top==lay.rect(mask).unwrap().top-1.0));
        let place = tree.placement(source, Position::Below(group)).unwrap();
        let marker = indicator(&tree, &lay, place).unwrap();
        assert!(matches!(marker.marker,Marker::Insertion(r) if r.top==lay.rect(paint).unwrap().bottom-1.0));
        assert_eq!(tree.placement(source, Position::OntoGroup(group)).unwrap().parent, Some(group));
        assert_eq!(tree.placement(source, Position::OntoPaint(root)).unwrap().parent, None);
        assert_eq!(tree.placement(source, Position::Bottom).unwrap().parent, None);
        assert_eq!(tree.placement(source, Position::Above(lower)).err(), Some(Refusal::NoChange));
        assert_eq!(tree.placement(source, Position::Below(root)).err(), Some(Refusal::NoChange));
        assert_eq!(tree.placement(source, Position::OntoGroup(root)).err(), Some(Refusal::WrongKind));
        assert_eq!(tree.placement(source, Position::OntoPaint(mask)).err(), Some(Refusal::MaskOnto));
        assert!(src.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn cycle_locked_private_collapsed_chosen_and_noop_refuse_before_marker() {
        let src = Source::new();
        let mut owner = flat::Inspector::new(&src).unwrap();
        {
            let snap = owner.refresh(flat::Context::Ready).unwrap();
            let tree = Tree::new(Snapshot::Artwork(snap)).unwrap();
            assert_eq!(tree.placement(key(&tree, 9), Position::OntoGroup(key(&tree, 8))).err(), Some(Refusal::OwnUnit));
            assert_eq!(tree.placement(key(&tree, 8), Position::Above(key(&tree, 6))).err(), Some(Refusal::OwnUnit));
            assert_eq!(tree.placement(key(&tree, 1), Position::Bottom).err(), Some(Refusal::NoChange));
            assert_eq!(tree.placement(key(&tree, 8), Position::Stays).err(), Some(Refusal::NoChange));
        }
        src.state.lock().unwrap().rows[3].locked = true;
        {
            let tree = Tree::new(Snapshot::Artwork(owner.refresh(flat::Context::Ready).unwrap())).unwrap();
            assert_eq!(tree.source(key(&tree, 9)).err(), Some(Refusal::Locked));
            assert_eq!(tree.placement(key(&tree, 2), Position::Above(key(&tree, 5))).err(), Some(Refusal::Locked));
        }
        src.state.lock().unwrap().rows[3].locked = false;
        src.state.lock().unwrap().rows[0].private = true;
        {
            let tree = Tree::new(Snapshot::Artwork(owner.refresh(flat::Context::Ready).unwrap())).unwrap();
            assert_eq!(tree.placement(key(&tree, 2), Position::OntoGroup(key(&tree, 8))).err(), Some(Refusal::Privacy));
        }
        src.state.lock().unwrap().rows[0].private = false;
        src.state.lock().unwrap().rows[1].collapsed = true;
        {
            let tree = Tree::new(Snapshot::Artwork(owner.refresh(flat::Context::Ready).unwrap())).unwrap();
            assert_eq!(tree.source(key(&tree, 9)).err(), Some(Refusal::IncompleteSubtree));
            assert_eq!(
                tree.placement(key(&tree, 2), Position::OntoGroup(key(&tree, 8))).err(),
                Some(Refusal::IncompleteSubtree)
            );
            assert_eq!(tree.source(key(&tree, 1)).err(), Some(Refusal::MultipleOrHiddenSelection));
        }
        src.state.lock().unwrap().rows[1].collapsed = false;
        src.state.lock().unwrap().rows[6].picked = true;
        let tree = Tree::new(Snapshot::Artwork(owner.refresh(flat::Context::Ready).unwrap())).unwrap();
        assert_eq!(tree.source(key(&tree, 2)).err(), Some(Refusal::MultipleOrHiddenSelection));
        assert!(src.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn host_captured_pointer_reviewed_semantics_and_one_host_required_release() {
        let src = Source::new();
        let mut owner = flat::Inspector::new(&src).unwrap();
        let snap = Snapshot::Artwork(owner.refresh(flat::Context::Ready).unwrap());
        let tree = Tree::new(snap).unwrap();
        let source = key(&tree, 2);
        let target = key(&tree, 9);
        let lay = layout(&tree, 7);
        let down = Point { x: 50.0, y: lay.rect(source).unwrap().top + 5.0 };
        let up = Point { x: 60.0, y: lay.rect(target).unwrap().top + 5.0 };
        let mut drag = CapturedDrag::begin_pointer(tree, source, 123, &lay, down).unwrap();
        assert_eq!(
            drag.pointer_preview(999, snap, &lay, up, Position::Above(target)).err(),
            Some(Refusal::WrongCapture)
        );
        assert!(drag.current_indicator().is_none());
        let wanted = Position::Above(target);
        let marker = drag.pointer_preview(123, snap, &lay, up, wanted).unwrap();
        assert!(marker.text.contains("Structural reorder host required"));
        let handoff = drag.pointer_release(123, snap, &lay, up, wanted).unwrap();
        assert_eq!(handoff.source(), source);
        assert_eq!(handoff.destination(), wanted);
        assert_eq!(handoff.route(), Route::Artwork(flat::HostRoute::DragReorder));
        assert!(handoff.still_original(snap));
        assert_eq!(drag.pointer_release(123, snap, &lay, up, wanted).err(), Some(Refusal::Released));
        assert!(drag.current_indicator().is_none());
        assert!(src.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn layout_epoch_outside_pointer_and_cancel_clear_without_proposal() {
        let src = Source::new();
        let mut owner = flat::Inspector::new(&src).unwrap();
        let snap = Snapshot::Artwork(owner.refresh(flat::Context::Ready).unwrap());
        let tree = Tree::new(snap).unwrap();
        let source = key(&tree, 2);
        let target = key(&tree, 9);
        let lay = layout(&tree, 7);
        let moved = layout(&tree, 8);
        let down = Point { x: 50.0, y: lay.rect(source).unwrap().top + 5.0 };
        let up = Point { x: 60.0, y: lay.rect(target).unwrap().top + 5.0 };
        let mut drag = CapturedDrag::begin_pointer(tree, source, 42, &lay, down).unwrap();
        let wanted = Position::Above(target);
        drag.pointer_preview(42, snap, &lay, up, wanted).unwrap();
        assert_eq!(drag.pointer_release(42, snap, &moved, up, wanted).err(), Some(Refusal::LayoutChanged));
        let tree = Tree::new(snap).unwrap();
        let mut drag = CapturedDrag::begin_pointer(tree, source, 43, &lay, down).unwrap();
        drag.pointer_preview(43, snap, &lay, up, wanted).unwrap();
        assert_eq!(
            drag.pointer_preview(43, snap, &lay, Point { x: -5.0, y: up.y }, wanted).err(),
            Some(Refusal::Outside)
        );
        assert!(drag.current_indicator().is_none());
        assert_eq!(drag.cancel(42), Err(Refusal::WrongCapture)); // stale earlier press cannot cancel current
        drag.cancel(43).unwrap();
        assert_eq!(drag.pointer_release(43, snap, &lay, up, wanted).err(), Some(Refusal::Cancelled));
        let tree = Tree::new(snap).unwrap();
        let mut drag = CapturedDrag::begin_pointer(tree, source, 44, &lay, down).unwrap();
        drag.pointer_preview(44, snap, &lay, up, wanted).unwrap();
        assert_eq!(
            drag.pointer_release(44, snap, &lay, up, Position::OntoGroup(target)).err(),
            Some(Refusal::PlacementChanged)
        );
        assert!(src.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn keyboard_sibling_step_and_explicit_group_choice_do_not_change_stack_history() {
        let src = Source::new();
        let mut owner = flat::Inspector::new(&src).unwrap();
        let snap = Snapshot::Artwork(owner.refresh(flat::Context::Ready).unwrap());
        let tree = Tree::new(snap).unwrap();
        let source = key(&tree, 2);
        let above = key(&tree, 3);
        let below = key(&tree, 1);
        let group = key(&tree, 8);
        let lay = layout(&tree, 1);
        assert_eq!(tree.keyboard_position(source, Direction::Up).unwrap(), Position::Above(above));
        assert_eq!(tree.keyboard_position(source, Direction::Down).unwrap(), Position::Below(below));
        let mut drag = CapturedDrag::begin_keyboard(tree, source, 33).unwrap();
        assert!(drag.keyboard_preview(33, snap, &lay, Direction::Up).is_ok());
        assert!(drag.keyboard_target(33, snap, &lay, Position::OntoGroup(group)).is_ok());
        let handoff = drag.keyboard_release(33, snap, &lay).unwrap();
        assert_eq!(handoff.destination(), Position::OntoGroup(group));
        assert_eq!(handoff.parent(), Some(group));
        assert!(src.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn old_snapshot_and_foreign_model_channel_part_even_with_same_ids_cannot_retarget() {
        let src = Source::new();
        let other = Source::new();
        let mut a = flat::Inspector::new(&src).unwrap();
        let mut b = flat::Inspector::new(&other).unwrap();
        let original = Snapshot::Artwork(a.refresh(flat::Context::Ready).unwrap());
        let foreign = Snapshot::Artwork(b.refresh(flat::Context::Ready).unwrap());
        let tree = Tree::new(original).unwrap();
        let source = key(&tree, 2);
        let target = key(&tree, 9);
        let lay = layout(&tree, 1);
        let mut drag = CapturedDrag::begin_keyboard(tree, source, 1).unwrap();
        assert_eq!(drag.keyboard_target(1, foreign, &lay, Position::Above(target)).err(), Some(Refusal::Stale));
        assert_eq!(drag.keyboard_release(1, original, &lay).err(), Some(Refusal::Cancelled));
        let src = ModelSource::new();
        // Separate inspectors are deliberately used even for identical
        // source values. The old immutable lease remains borrowed while
        // the new read sees another actual role/part.
        let mut first = model::Inspector::new(&src).unwrap();
        let mut second = model::Inspector::new(&src).unwrap();
        let original = Snapshot::Material(first.refresh(flat::Context::Ready).unwrap());
        let tree = Tree::new(original).unwrap();
        let source = key(&tree, 2);
        let target = key(&tree, 9);
        let lay = layout(&tree, 1);
        let mut drag = CapturedDrag::begin_keyboard(tree, source, 2).unwrap();
        drag.keyboard_target(2, original, &lay, Position::Above(target)).unwrap();
        {
            let mut s = src.state.lock().unwrap();
            s.scope.part = 1;
            s.scope.channel = model::Channel::Metallic;
            s.active_meshes = vec![1];
        }
        let changed = Snapshot::Material(second.refresh(flat::Context::Ready).unwrap());
        assert_eq!(drag.keyboard_release(2, changed, &lay).err(), Some(Refusal::Stale));
        assert!(src.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn invalid_zero_duplicate_missing_geometry_and_unlaid_target_refuse() {
        let src = Source::new();
        let mut owner = flat::Inspector::new(&src).unwrap();
        let snap = Snapshot::Artwork(owner.refresh(flat::Context::Ready).unwrap());
        let tree = Tree::new(snap).unwrap();
        assert_eq!(Layout::new(&tree, 0, viewport(), laid(&tree)).err(), Some(Refusal::InvalidGeometry));
        assert_eq!(
            Layout::new(&tree, 1, Rect { right: 0.0, ..viewport() }, laid(&tree)).err(),
            Some(Refusal::InvalidGeometry)
        );
        let mut duplicate = laid(&tree);
        duplicate[1].key = duplicate[0].key;
        assert_eq!(Layout::new(&tree, 1, viewport(), duplicate).err(), Some(Refusal::InvalidGeometry));
        let mut partial = laid(&tree);
        partial.truncate(2);
        let lay = Layout::new(&tree, 1, viewport(), partial).unwrap();
        let place = tree.placement(key(&tree, 2), Position::Below(key(&tree, 9))).unwrap();
        assert_eq!(indicator(&tree, &lay, place).err(), Some(Refusal::MissingGeometry));
    }

    #[test]
    fn actual_route_refuses_busy_snapshot_and_same_model_scope_is_not_executable() {
        let src = Source::new();
        let mut owner = flat::Inspector::new(&src).unwrap();
        let snap = Snapshot::Artwork(owner.refresh(flat::Context::Busy).unwrap());
        let tree = Tree::new(snap).unwrap();
        assert_eq!(tree.source(key(&tree, 2)).err(), Some(Refusal::ArtworkAdmission(flat::Disabled::Busy)));
        let src = ModelSource::new();
        let mut owner = model::Inspector::new(&src).unwrap();
        let snap = Snapshot::Material(owner.refresh(flat::Context::Ready).unwrap());
        let tree = Tree::new(snap).unwrap();
        let source = key(&tree, 2);
        let target = key(&tree, 9);
        let lay = layout(&tree, 1);
        let mut drag = CapturedDrag::begin_keyboard(tree, source, 42).unwrap();
        drag.keyboard_target(42, snap, &lay, Position::Above(target)).unwrap();
        let handoff = drag.keyboard_release(42, snap, &lay).unwrap();
        assert_eq!(handoff.route(), Route::Material(model::HostRoute::DragOrMerge));
        assert!(handoff.still_original(snap));
        assert!(src.calls.lock().unwrap().is_empty());
    }
}
