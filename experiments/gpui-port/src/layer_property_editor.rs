//! Discrete, owner-admitted layer properties. No live document preview;
//! a purposeful gesture consumes at most one ticket from its actual
//! presented snapshot. Rename input remains the separate text-editor host.

use crate::{
    layer_inspector_view::{Disabled, Ticket},
    layers_panel as flat, model_layers_panel as model,
};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoCurrentRow,
    Missing,
    WrongSelection,
    Stale,
    InvalidValue,
    EmptyName,
    NameTooLong,
    ControlCharacter,
    NoChange,
    Cancelled,
    AlreadySubmitted,
    NoGesture,
    GeometryChanged,
    Outside,
    Admission(Disabled),
}

impl Refusal {
    pub fn reason(self) -> &'static str {
        match self {
            Self::NoCurrentRow => "Select a visible layer first",
            Self::Missing => "The row is no longer shown",
            Self::WrongSelection => "The selected layer changed",
            Self::Stale => "The document or material changed",
            Self::InvalidValue => "Choose a value between 0 and 100",
            Self::EmptyName => "Enter a layer name",
            Self::NameTooLong => "Layer names support up to 256 characters",
            Self::ControlCharacter => "Layer names cannot contain control characters here",
            Self::NoChange => "Already at this value",
            Self::Cancelled => "The edit was cancelled",
            Self::AlreadySubmitted => "Wait for the document to refresh",
            Self::NoGesture => "No active opacity gesture",
            Self::GeometryChanged => "The opacity control moved; try again",
            Self::Outside => "Release inside the opacity track",
            Self::Admission(reason) => reason.reason(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Percent(u8);

impl Percent {
    pub const ALL_MIN: Self = Self(0);
    pub const ALL_MAX: Self = Self(100);

    pub fn new(value: u8) -> Result<Self, Refusal> {
        if value <= 100 { Ok(Self(value)) } else { Err(Refusal::InvalidValue) }
    }

    pub fn value(self) -> u8 {
        self.0
    }

    pub fn opacity(self) -> f32 {
        f32::from(self.0) / 100.0
    }

    fn from_opacity(value: f32) -> Result<Self, Refusal> {
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err(Refusal::InvalidValue);
        }
        Self::new((value * 100.0).round() as u8)
    }

    fn shifted(self, by: i8) -> Result<Self, Refusal> {
        let after = (i16::from(self.0) + i16::from(by)).clamp(0, 100) as u8;
        Self::new(after)
    }
}

/// The registered native controls and the visible property surface must
/// describe the same existing whole-percent step policy.
pub(crate) const OPACITY_STEPS: [(i8, &str, &str); 2] =
    [(-1, "decrease", "Decrease opacity"), (1, "increase", "Increase opacity")];

#[derive(Debug, PartialEq)]
struct OpacityReadout {
    label: String,
    percent: f64,
    whole_percent: bool,
}

/// Show the committed float, not the bank's nearest editable whole percent.
/// Shift its shortest round-trippable decimal by two places to avoid both
/// false precision from binary float expansion and hiding a fractional
/// committed value. A numeric AT value is parsed from that same decimal.
fn opacity_readout(opacity: f32) -> Option<OpacityReadout> {
    let rounded = Percent::from_opacity(opacity).ok()?;
    let whole_percent = opacity == rounded.opacity();
    let decimal = if opacity == 0.0 {
        "0".to_owned()
    } else if opacity == 1.0 {
        "100".to_owned()
    } else {
        let fraction = opacity.to_string();
        let shifted = fraction.strip_prefix("0.").and_then(|digits| {
            let mut digits = digits.to_owned();
            while digits.len() < 2 {
                digits.push('0');
            }
            let (integer, rest) = digits.split_at_checked(2)?;
            let integer = integer.trim_start_matches('0');
            let integer = if integer.is_empty() { "0" } else { integer };
            let rest = rest.trim_end_matches('0');
            Some(if rest.is_empty() { integer.to_owned() } else { format!("{integer}.{rest}") })
        });
        // All valid finite f32 values have an exact f64 percent product.
        // Keep that fallback for any exotic representation that would
        // otherwise fail to round-trip through the percentage.
        shifted
            .filter(|value| value.parse::<f64>().is_ok_and(|n| (n / 100.0) as f32 == opacity))
            .unwrap_or_else(|| (f64::from(opacity) * 100.0).to_string())
    };
    let percent = decimal.parse::<f64>().ok()?;
    Some(OpacityReadout { label: format!("{decimal}%"), percent, whole_percent })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackBounds {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl TrackBounds {
    fn valid(self) -> bool {
        [self.left, self.top, self.width, self.height].into_iter().all(f32::is_finite)
            && self.width >= 1.0
            && self.height >= 1.0
    }

    pub fn value_at(self, x: f32, y: f32) -> Result<Percent, Refusal> {
        if !self.valid() || !x.is_finite() || !y.is_finite() {
            return Err(Refusal::InvalidValue);
        }
        // Convert before arithmetic so extreme finite F32 coordinates cannot overflow.
        let horizontal = (f64::from(x) - f64::from(self.left)) / f64::from(self.width);
        let vertical = (f64::from(y) - f64::from(self.top)) / f64::from(self.height);
        if !(0.0..=1.0).contains(&horizontal) || !(0.0..=1.0).contains(&vertical) {
            return Err(Refusal::Outside);
        }
        Percent::new((horizontal * 100.0).round() as u8)
    }
}

/// Presentation-only address of one currently admitted property child.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MeasureTarget {
    OpacityTrack,
    OpacityStep(usize),
    BlendChoice { ordinal: usize, mode: u32, count: usize },
}

/// Actual measured native scroll geometry in window logical pixels. This
/// is a receipt, not a scroll command.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollGeometry {
    pub bounds: TrackBounds,
    pub offset: [f32; 2],
    pub max_offset: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeasuredPropertyGeometry {
    pub target: TrackBounds,
    pub viewport: TrackBounds,
    pub outer: ScrollGeometry,
    pub inner: Option<ScrollGeometry>,
}

fn positive_rect(rect: TrackBounds) -> Option<TrackBounds> {
    let right = rect.left + rect.width;
    let bottom = rect.top + rect.height;
    ([rect.left, rect.top, rect.width, rect.height, right, bottom].into_iter().all(f32::is_finite)
        && right > rect.left
        && bottom > rect.top)
        .then_some(rect)
}

fn intersect_rect(a: TrackBounds, b: TrackBounds) -> Option<TrackBounds> {
    let (a, b) = (positive_rect(a)?, positive_rect(b)?);
    let left = a.left.max(b.left);
    let top = a.top.max(b.top);
    positive_rect(TrackBounds {
        left,
        top,
        width: (a.left + a.width).min(b.left + b.width) - left,
        height: (a.top + a.height).min(b.top + b.height) - top,
    })
}

impl ScrollGeometry {
    fn valid(self) -> bool {
        positive_rect(self.bounds).is_some()
            && self.offset.into_iter().zip(self.max_offset).all(|(offset, max)| {
                offset.is_finite() && max.is_finite() && max >= 0.0 && offset >= -max && offset <= 0.0
            })
    }
}

fn clipped_inner_child(child: TrackBounds, inner: ScrollGeometry, snapped_delta: [f32; 2]) -> Option<TrackBounds> {
    if !inner.valid() {
        return None;
    }
    let mut child = positive_rect(child)?;
    child.left += snapped_delta[0];
    child.top += snapped_delta[1];
    // Clip only the inner viewport. The outer target must remain
    // measurable even when it is completely outside the outer viewport.
    intersect_rect(child, inner.bounds)
}

fn measured_property(
    target: TrackBounds,
    outer: ScrollGeometry,
    content_mask: TrackBounds,
    inner: Option<ScrollGeometry>,
) -> Option<MeasuredPropertyGeometry> {
    if !outer.valid() || inner.is_some_and(|geometry| !geometry.valid()) {
        return None;
    }
    Some(MeasuredPropertyGeometry {
        target: positive_rect(target)?,
        viewport: intersect_rect(outer.bounds, content_mask)?,
        outer,
        inner,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BodySlot {
    Other,
    OpacityTrack,
    BlendChoices,
}

fn measured_body_index(slots: &[BodySlot], actual_count: usize, target: MeasureTarget) -> Option<usize> {
    if slots.len() != actual_count {
        return None;
    }
    let slot = match target {
        MeasureTarget::OpacityTrack => BodySlot::OpacityTrack,
        MeasureTarget::BlendChoice { .. } => BodySlot::BlendChoices,
        MeasureTarget::OpacityStep(_) => return None,
    };
    let mut indices = slots.iter().enumerate().filter(|(_, candidate)| **candidate == slot);
    let index = indices.next()?.0;
    indices.next().is_none().then_some(index)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Artwork {
        key: flat::RowKey,
        generation: flat::SnapshotKey,
    },
    /// The displayed witness is not a substitute for the private model
    /// stamp: every bank ticket contains that exact original stamp.
    Material {
        key: model::RowKey,
        scope: model::Scope,
        revision: u64,
    },
}
impl Target {
    pub fn element_id(self) -> String {
        match self {
            Self::Artwork { key, .. } => key.element_id(),
            Self::Material { key, .. } => key.element_id(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlendChoice {
    pub id: u32,
    pub label: String,
    pub selected: bool,
    pub disabled: Option<Refusal>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PropertyAction {
    Opacity(Percent),
    Blend(u32),
}

struct Bank {
    // Exact immutable-snapshot tickets, not a second document. Only one
    // ticket across this property surface can be used.
    opacity: Vec<Option<Ticket>>,
    blends: BTreeMap<u32, Ticket>,
    current_opacity: f32,
    current_blend: u32,
    opacity_error: Option<Refusal>,
    blend_errors: BTreeMap<u32, Refusal>,
    gesture: Option<TrackBounds>,
    state: BankState,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BankState {
    Ready,
    Cancelled,
    Submitted,
}

impl Bank {
    fn available(&self) -> Result<(), Refusal> {
        match self.state {
            BankState::Ready => Ok(()),
            BankState::Cancelled => Err(Refusal::Cancelled),
            BankState::Submitted => Err(Refusal::AlreadySubmitted),
        }
    }
    fn finish(&mut self, ticket: Ticket) -> Ticket {
        self.state = BankState::Submitted;
        self.gesture = None;
        self.opacity.clear();
        self.blends.clear();
        ticket
    }
    fn opacity(&mut self, value: Percent) -> Result<Ticket, Refusal> {
        self.available()?;
        if let Some(refused) = self.opacity_error {
            return Err(refused);
        }
        if self.current_opacity == value.opacity() {
            return Err(Refusal::NoChange);
        }
        let ticket =
            self.opacity.get_mut(usize::from(value.value())).and_then(Option::take).ok_or(Refusal::InvalidValue)?;
        Ok(self.finish(ticket))
    }
    fn blend(&mut self, id: u32) -> Result<Ticket, Refusal> {
        self.available()?;
        if let Some(reason) = self.blend_errors.get(&id) {
            return Err(*reason);
        }
        if id == self.current_blend {
            return Err(Refusal::NoChange);
        }
        let ticket = self.blends.remove(&id).ok_or(Refusal::InvalidValue)?;
        Ok(self.finish(ticket))
    }
    fn cancel(&mut self) {
        if self.state == BankState::Ready {
            self.state = BankState::Cancelled;
            self.gesture = None;
            self.opacity.clear();
            self.blends.clear();
        }
    }
}

/// Clone to the native owner for cancellation on focus/selection changes.
/// Clones share the same one-commit bank, not a live session.
#[derive(Clone)]
pub struct EditHandle(Rc<RefCell<Bank>>);
impl EditHandle {
    pub fn cancel(&self) {
        self.0.borrow_mut().cancel();
    }
    pub fn cancel_gesture(&self) {
        self.0.borrow_mut().gesture = None;
    }

    /// A reveal must never move the track underneath the bank's actual
    /// local pointer gesture. Native hitbox capture is not this receipt.
    /// If the bank is currently borrowed, do not admit a measurement.
    pub(crate) fn opacity_gesture_idle(&self) -> bool {
        self.0.try_borrow().is_ok_and(|bank| bank.gesture.is_none())
    }

    pub(crate) fn owns_opacity_gesture(&self, bounds: TrackBounds) -> bool {
        self.0.try_borrow().is_ok_and(|bank| bank.gesture == Some(bounds))
    }

    /// Pointer-down is only a local gesture receipt; no core mutation.
    pub fn begin_opacity(&self, bounds: TrackBounds, x: f32, y: f32) -> Result<(), Refusal> {
        let mut bank = self.0.borrow_mut();
        bank.available()?;
        if let Some(reason) = bank.opacity_error {
            return Err(reason);
        }
        bank.gesture = None;
        bounds.value_at(x, y)?;
        bank.gesture = Some(bounds);
        Ok(())
    }
    pub fn release_opacity(&self, bounds: TrackBounds, x: f32, y: f32) -> Result<Ticket, Refusal> {
        let mut bank = self.0.borrow_mut();
        bank.available()?;
        let start = bank.gesture.take().ok_or(Refusal::NoGesture)?;
        if start != bounds {
            return Err(Refusal::GeometryChanged);
        }
        let value = bounds.value_at(x, y)?;
        bank.opacity(value)
    }
    pub fn set_percent(&self, value: Percent) -> Result<Ticket, Refusal> {
        let mut bank = self.0.borrow_mut();
        bank.gesture = None;
        bank.opacity(value)
    }
    pub fn step(&self, by: i8) -> Result<Ticket, Refusal> {
        let mut bank = self.0.borrow_mut();
        bank.available()?;
        bank.gesture = None;
        let value = Percent::from_opacity(bank.current_opacity)?.shifted(by)?;
        bank.opacity(value)
    }
    pub fn choose_blend(&self, id: u32) -> Result<Ticket, Refusal> {
        let mut bank = self.0.borrow_mut();
        bank.gesture = None;
        bank.blend(id)
    }
}

/// Use before mounting the fully expanded property surface beside its
/// layer list. Remove only the replaced inline property controls on that
/// exact scoped row; the expanded blend bank owns all blend choices.
pub fn suppress_inline_properties(view: &mut crate::layer_inspector_view::ViewPlan, target: Target) -> usize {
    suppress_mounted_properties(view, target, true)
}

/// A collapsed property chooser has no blend action controls in the
/// registered tree. Retain the original inline previous/next tickets in
/// that presentation, rather than making blend editing disappear. The
/// opacity and rename properties still replace their inline controls.
pub(crate) fn suppress_mounted_properties(
    view: &mut crate::layer_inspector_view::ViewPlan,
    target: Target,
    blend_expanded: bool,
) -> usize {
    fn visit(block: &mut crate::layer_inspector_view::Block, owner: &str, blend_expanded: bool) -> usize {
        let mut removed = 0;
        if block.id.ends_with(owner) {
            let before = block.controls.len();
            block.controls.retain(|control| {
                let replaced =
                    ["-rename", "-opacity-down", "-opacity-up"].iter().any(|suffix| control.id.ends_with(suffix));
                let expanded_blend =
                    blend_expanded && ["-blend-prev", "-blend-next"].iter().any(|suffix| control.id.ends_with(suffix));
                !replaced && !expanded_blend
            });
            removed += before - block.controls.len();
        }
        removed + block.children.iter_mut().map(|child| visit(child, owner, blend_expanded)).sum::<usize>()
    }
    let owner = format!("-{}", target.element_id());
    view.blocks.iter_mut().map(|block| visit(block, &owner, blend_expanded)).sum()
}

/// Immutable, owned transport from the serialized inspector worker to
/// the GPUI thread. The private bank already contains the original
/// snapshot's sealed tickets. It contains no session, live edit handle,
/// shared pointer, pending gesture or callback, and is intentionally not
/// Clone. The worker can discard a refused or stale delivery without
/// performing any core operation.
#[must_use]
pub struct DetachedPropertyPlan {
    id: String,
    target: Target,
    name: String,
    opacity: f32,
    opacity_disabled: Option<Refusal>,
    blend: Option<String>,
    blend_choices: Vec<BlendChoice>,
    rename_disabled: Option<Refusal>,
    bank: Bank,
}

impl DetachedPropertyPlan {
    /// Presentation identity, not an additional authorization credential.
    /// The worker reply's existing session/sequence envelope must also
    /// still be current before the UI mounts this payload.
    pub fn target(&self) -> Target {
        self.target
    }

    /// Consume exactly once on the receiving UI owner. No ticket is copied
    /// or recreated and no source is reread; the original sealed epochs
    /// remain inside the moved bank. Only now is the UI-local Rc created.
    pub fn attach(self) -> PropertyPlan {
        let Self { id, target, name, opacity, opacity_disabled, blend, blend_choices, rename_disabled, bank } = self;
        PropertyPlan {
            id,
            target,
            name,
            opacity,
            opacity_disabled,
            blend,
            blend_choices,
            rename_disabled,
            handle: EditHandle(Rc::new(RefCell::new(bank))),
        }
    }

    /// Drop the exact unmounted bank, e.g. a stale worker reply rejected
    /// before mounting. No command, gesture or document commit exists yet.
    pub fn discard(self) {}
}

pub struct PropertyPlan {
    pub id: String,
    pub target: Target,
    pub name: String,
    pub opacity: f32,
    pub opacity_disabled: Option<Refusal>,
    pub blend: Option<String>,
    pub blend_choices: Vec<BlendChoice>,
    pub rename_disabled: Option<Refusal>,
    pub handle: EditHandle,
}

impl PropertyPlan {
    /// The exact step-control admission used by both standalone and mounted focus views.
    pub fn step_disabled(&self, delta: i8) -> Option<Refusal> {
        if let Some(reason) = self.opacity_disabled {
            return Some(reason);
        }
        match Percent::from_opacity(self.opacity).and_then(|value| value.shifted(delta)) {
            Ok(value) if value.opacity() == self.opacity => Some(Refusal::NoChange),
            Ok(_) => None,
            Err(reason) => Some(reason),
        }
    }
    /// Exact 2D generation/selection check on owner publications. A change
    /// permanently retires the bank; the caller must build a new plan.
    pub fn follow_artwork(&self, snap: &flat::Snapshot) -> bool {
        let same = match self.target {
            Target::Artwork { key, generation } => {
                generation == snap.key() && snap.current_visible_row().is_some_and(|(current, _)| current == key)
            }
            _ => false,
        };
        if !same {
            self.handle.cancel();
        }
        same
    }

    /// Model scope + selection readback for UI cancellation only. It is
    /// not an epoch receipt; the sealed bank tickets still qualify against
    /// the private model stamp on execution. Cancel unconditionally when
    /// the host invalidates/replaces the snapshot, even on identical data.
    pub fn follow_material(&self, snap: &model::Snapshot) -> bool {
        let same = match self.target {
            Target::Material { key, scope, revision } if scope == snap.scope() && revision == snap.revision() => {
                snap.current_visible_row().is_some_and(|(current, row)| {
                    current == key
                        && row.name == self.name
                        && row.opacity == self.opacity
                        && row.blend == self.handle.0.borrow().current_blend
                })
            }
            _ => false,
        };
        if !same {
            self.handle.cancel();
        }
        same
    }
}

fn plan(
    namespace: &str,
    target: Target,
    data: &flat::LayerRow,
    modes: &[flat::BlendChoice],
    rename_disabled: Option<Refusal>,
    mut request: impl FnMut(PropertyAction) -> Result<Ticket, Refusal>,
) -> DetachedPropertyPlan {
    let mut opacity: Vec<Option<Ticket>> = std::iter::repeat_with(|| None).take(101).collect();
    let mut opacity_error = Percent::from_opacity(data.opacity).err();
    if opacity_error.is_none() {
        // A bounded 101-choice ticket bank avoids 101 core calls: these
        // are just values carrying the original exact scope and epoch.
        for raw in 0..=100 {
            let value = Percent(raw);
            if data.opacity == value.opacity() {
                continue;
            }
            match request(PropertyAction::Opacity(value)) {
                Ok(ticket) => {
                    if let Some(slot) = opacity.get_mut(usize::from(raw)) {
                        *slot = Some(ticket);
                    }
                }
                Err(refused) => {
                    opacity_error = Some(refused);
                    opacity.clear();
                    break;
                }
            }
        }
    }
    let mut blends = BTreeMap::new();
    let mut blend_errors = BTreeMap::new();
    let mut blend_choices = Vec::with_capacity(modes.len());
    for mode in modes {
        let selected = data.blend == mode.id;
        let disabled = if selected {
            Some(Refusal::NoChange)
        } else {
            match request(PropertyAction::Blend(mode.id)) {
                Ok(ticket) => {
                    blends.insert(mode.id, ticket);
                    None
                }
                Err(refused) => {
                    blend_errors.insert(mode.id, refused);
                    Some(refused)
                }
            }
        };
        blend_choices.push(BlendChoice { id: mode.id, label: mode.label.clone(), selected, disabled });
    }
    let blend = modes.iter().find(|mode| mode.id == data.blend).map(|mode| mode.label.clone());
    let bank = Bank {
        opacity,
        blends,
        current_opacity: data.opacity,
        current_blend: data.blend,
        opacity_error,
        blend_errors,
        gesture: None,
        state: BankState::Ready,
    };
    DetachedPropertyPlan {
        id: format!("{namespace}-properties-{}", target.element_id()),
        target,
        name: data.name.clone(),
        opacity: data.opacity,
        opacity_disabled: opacity_error,
        blend,
        blend_choices,
        rename_disabled,
        bank,
    }
}

/// Build on the serialized document owner without a GPUI-local Rc.
pub fn artwork_detached(namespace: &str, snap: &flat::Snapshot) -> Result<DetachedPropertyPlan, Refusal> {
    let (key, row) = snap.current_visible_row().ok_or(Refusal::NoCurrentRow)?;
    let target = Target::Artwork { key, generation: snap.key() };
    let rename_disabled = snap
        .row_enabled(key, &flat::RowAction::Rename("New name".into()))
        .err()
        .map(|reason| Refusal::Admission(Disabled::Artwork(reason)));
    Ok(plan(namespace, target, row, snap.blend_choices(), rename_disabled, |action| {
        let action = match action {
            PropertyAction::Opacity(value) => flat::RowAction::Opacity(value.opacity()),
            PropertyAction::Blend(mode) => flat::RowAction::Blend(mode),
        };
        snap.row_request(key, action)
            .map(Ticket::Artwork)
            .map_err(|reason| Refusal::Admission(Disabled::Artwork(reason)))
    }))
}

/// The current artwork layer may be inside a collapsed group. Leave the
/// properties absent in that case, but keep the group/row controls available
/// so the artist can reveal or select a layer. Never retarget the property
/// bank to a different visible row.
#[cfg(any(test, feature = "core-adapter"))]
pub(crate) fn artwork_visible_detached(
    namespace: &str,
    snap: &flat::Snapshot,
) -> Result<Option<DetachedPropertyPlan>, Refusal> {
    match artwork_detached(namespace, snap) {
        Ok(plan) => Ok(Some(plan)),
        Err(Refusal::NoCurrentRow) => Ok(None),
        Err(reason) => Err(reason),
    }
}

/// Build on the serialized document owner; sealed role/part stamps
/// remain in the original bank during cross-thread transport.
pub fn material_detached(namespace: &str, snap: &model::Snapshot) -> Result<DetachedPropertyPlan, Refusal> {
    let (key, row) = snap.current_visible_row().ok_or(Refusal::NoCurrentRow)?;
    let target = Target::Material { key, scope: snap.scope(), revision: snap.revision() };
    let rename_disabled = snap
        .row_enabled(key, &model::RowAction::Rename("New name".into()))
        .err()
        .map(|reason| Refusal::Admission(Disabled::Material(reason)));
    Ok(plan(namespace, target, row, snap.blends(), rename_disabled, |action| {
        let action = match action {
            PropertyAction::Opacity(value) => model::RowAction::Opacity(value.opacity()),
            PropertyAction::Blend(mode) => model::RowAction::Blend(mode),
        };
        snap.row_request(key, action)
            .map(Ticket::Material)
            .map_err(|reason| Refusal::Admission(Disabled::Material(reason)))
    }))
}

/// Same-owner convenience. Worker/UI split hosts must use the detached
/// constructors instead of attempting to ferry a local edit handle.
pub fn artwork(namespace: &str, snap: &flat::Snapshot) -> Result<PropertyPlan, Refusal> {
    artwork_detached(namespace, snap).map(DetachedPropertyPlan::attach)
}

pub fn material(namespace: &str, snap: &model::Snapshot) -> Result<PropertyPlan, Refusal> {
    material_detached(namespace, snap).map(DetachedPropertyPlan::attach)
}

fn checked_name(value: &str, before: &str) -> Result<String, Refusal> {
    // Preserve the original bytes of an untouched artwork or material draft.
    // Trimming a legacy name here could otherwise create a rename on confirm.
    if value == before {
        return Err(Refusal::NoChange);
    }
    let name = value.trim();
    if name.is_empty() {
        return Err(Refusal::EmptyName);
    }
    if name.chars().count() > 256 {
        return Err(Refusal::NameTooLong);
    }
    if name.chars().any(char::is_control) {
        return Err(Refusal::ControlCharacter);
    }
    if name == before {
        return Err(Refusal::NoChange);
    }
    Ok(name.to_owned())
}

/// Asynchronous 2D editor offer: the exact public snapshot key is
/// checked at completion; no finished text means no core mutation.
pub struct ArtworkRename {
    target: flat::RowKey,
    stamp: flat::SnapshotKey,
    initial: String,
}
impl ArtworkRename {
    pub fn begin(snap: &flat::Snapshot, key: flat::RowKey) -> Result<Self, Refusal> {
        let row = snap.rows().find(|row| row.key == key).ok_or(Refusal::Missing)?;
        if !row.data.current {
            return Err(Refusal::WrongSelection);
        }
        snap.row_enabled(key, &flat::RowAction::Rename("New name".into()))
            .map_err(|reason| Refusal::Admission(Disabled::Artwork(reason)))?;
        Ok(Self { target: key, stamp: snap.key(), initial: row.data.name.clone() })
    }
    pub fn initial(&self) -> &str {
        &self.initial
    }
    /// Check the same original offer without consuming it, allowing a
    /// qualified editor to correct invalid text before explicit commit.
    pub(crate) fn validate(&self, snap: &flat::Snapshot, text: &str) -> Result<String, Refusal> {
        if snap.key() != self.stamp {
            return Err(Refusal::Stale);
        }
        let row = snap.rows().find(|row| row.key == self.target).ok_or(Refusal::Missing)?;
        if !row.data.current || row.data.name != self.initial {
            return Err(Refusal::WrongSelection);
        }
        checked_name(text, &self.initial)
    }
    pub fn commit(self, snap: &flat::Snapshot, text: &str) -> Result<Ticket, Refusal> {
        let name = self.validate(snap, text)?;
        snap.row_request(self.target, flat::RowAction::Rename(name))
            .map(Ticket::Artwork)
            .map_err(|reason| Refusal::Admission(Disabled::Artwork(reason)))
    }
    pub fn cancel(self) {}
}

/// No public model snapshot stamp accessor exists. A model rename
/// borrows the exact original snapshot, never reconstructs authority from
/// revision and local ID. An asynchronous host must keep this exact
/// immutable snapshot lease alive or await an explicit stamp API.
pub struct MaterialRename<'s> {
    snap: &'s model::Snapshot,
    target: model::RowKey,
    initial: String,
}
impl<'s> MaterialRename<'s> {
    pub fn begin(snap: &'s model::Snapshot, key: model::RowKey) -> Result<Self, Refusal> {
        let owner = snap.materials().find(|part| part.active).ok_or(Refusal::NoCurrentRow)?.key;
        let row = snap
            .rows(owner)
            .map_err(|reason| Refusal::Admission(Disabled::Material(reason)))?
            .find(|row| row.key == key)
            .ok_or(Refusal::Missing)?;
        if !row.layer.current {
            return Err(Refusal::WrongSelection);
        }
        snap.row_enabled(key, &model::RowAction::Rename("New name".into()))
            .map_err(|reason| Refusal::Admission(Disabled::Material(reason)))?;
        Ok(Self { snap, target: key, initial: row.layer.name.clone() })
    }
    pub fn initial(&self) -> &str {
        &self.initial
    }
    pub fn commit(self, text: &str) -> Result<Ticket, Refusal> {
        let name = checked_name(text, &self.initial)?;
        self.snap
            .row_request(self.target, model::RowAction::Rename(name))
            .map(Ticket::Material)
            .map_err(|reason| Refusal::Admission(Disabled::Material(reason)))
    }
    pub fn cancel(self) {}
}

pub mod native {
    use super::*;
    use crate::layer_inspector_view::{Tokens, native::Dispatch};
    use gpui::{
        AccessibleAction, AnyElement, App, Bounds, Div, MouseButton, Pixels, Role, ScrollHandle, Stateful, Window,
        canvas, div, fill, point, prelude::*, px, rgb, size,
    };

    fn read_bounds(bounds: Bounds<Pixels>) -> TrackBounds {
        TrackBounds {
            left: bounds.origin.x.as_f32(),
            top: bounds.origin.y.as_f32(),
            width: bounds.size.width.as_f32(),
            height: bounds.size.height.as_f32(),
        }
    }

    fn dispatch_result(result: Result<Ticket, Refusal>, dispatch: &Dispatch, window: &mut Window, cx: &mut App) {
        if let Ok(ticket) = result {
            dispatch(ticket, window, cx);
        }
    }

    /// Local composite events from the actual measured opacity track.
    /// Mounted hosts must obtain a current focus admission for these.
    #[derive(Clone, Copy, Debug)]
    pub enum OpacityEvent {
        Begin(TrackBounds, f32, f32),
        Release(TrackBounds, f32, f32),
        Cancel,
        Step(i8),
    }
    pub type LocalOpacity = Rc<dyn Fn(OpacityEvent, &mut Window, &mut App)>;
    pub struct Mounted<'a> {
        pub decorate: &'a crate::layer_inspector_view::native::Decoration<'a>,
        pub local: LocalOpacity,
    }
    #[derive(Clone)]
    pub(crate) struct MeasureRoute {
        pub target: MeasureTarget,
        pub outer: ScrollHandle,
        pub record: Rc<dyn Fn(MeasuredPropertyGeometry)>,
    }

    fn scroll_geometry(handle: &ScrollHandle) -> ScrollGeometry {
        let offset = handle.offset();
        let max = handle.max_offset();
        ScrollGeometry {
            bounds: read_bounds(handle.bounds()),
            offset: [offset.x.as_f32(), offset.y.as_f32()],
            max_offset: [max.x.as_f32(), max.y.as_f32()],
        }
    }

    fn record_measurement(route: &MeasureRoute, target: TrackBounds, inner: Option<ScrollGeometry>, window: &Window) {
        // The actual outer property scroller has one editor child.
        // Its tracked handle has already clamped this frame's offset.
        if route.outer.children_count() != 1 {
            return;
        }
        if let Some(measured) =
            measured_property(target, scroll_geometry(&route.outer), read_bounds(window.content_mask().bounds), inner)
        {
            (route.record)(measured);
        }
    }

    type BodySlots = Rc<RefCell<Vec<BodySlot>>>;

    fn body_child(
        body: Stateful<Div>,
        child: impl IntoElement,
        slots: Option<&BodySlots>,
        role: BodySlot,
    ) -> Stateful<Div> {
        if let Some(slots) = slots {
            slots.borrow_mut().push(role);
        }
        body.child(child)
    }

    fn measure_body(
        mut body: Div,
        route: Option<&MeasureRoute>,
        inner: Option<&ScrollHandle>,
    ) -> (Div, Option<BodySlots>) {
        let Some(route) = route.filter(|route| !matches!(route.target, MeasureTarget::OpacityStep(_))) else {
            return (body, None);
        };
        let slots = Rc::new(RefCell::new(Vec::new()));
        let capture = Rc::clone(&slots);
        let route = route.clone();
        let inner = inner.cloned();
        // Non-scroll body listener: all of its actual children have
        // prepainted, including the tracked inner scroll if expanded.
        body = body.on_children_prepainted(move |bounds, window, _| {
            let Some(index) = measured_body_index(&capture.borrow(), bounds.len(), route.target) else { return };
            let Some(body_child) = bounds.get(index).copied() else { return };
            match route.target {
                MeasureTarget::OpacityTrack => record_measurement(&route, read_bounds(body_child), None, window),
                MeasureTarget::BlendChoice { ordinal, count, .. } => {
                    let Some(inner) = inner.as_ref() else { return };
                    if inner.children_count() != count || inner.bounds() != body_child {
                        return;
                    }
                    let Some(child) = inner.bounds_for_item(ordinal) else { return };
                    let geometry = scroll_geometry(inner);
                    // GPUI layout_bounds includes the snapped ancestor
                    // offset, but tracked child_bounds precede the inner
                    // scroll offset. Match the window's pixel snapping for
                    // the complete displaced offset, not a guessed delta.
                    let base = window.element_offset();
                    let delta = window.pixel_snap_point(base + inner.offset()) - window.pixel_snap_point(base);
                    let Some(rect) =
                        clipped_inner_child(read_bounds(child), geometry, [delta.x.as_f32(), delta.y.as_f32()])
                    else {
                        return;
                    };
                    record_measurement(&route, rect, Some(geometry), window);
                }
                MeasureTarget::OpacityStep(_) => {}
            }
        });
        (body, Some(slots))
    }

    fn measure_steps(steps: Div, route: Option<&MeasureRoute>) -> Div {
        let Some(route) = route else { return steps };
        let MeasureTarget::OpacityStep(index) = route.target else { return steps };
        let route = route.clone();
        steps.on_children_prepainted(move |bounds, window, _| {
            if bounds.len() == OPACITY_STEPS.len()
                && let Some(child) = bounds.get(index).copied()
            {
                record_measurement(&route, read_bounds(child), None, window);
            }
        })
    }

    const OPACITY_HELP: &str = "Choose a whole percent on the track or use arrows for whole-percent steps from the nearest whole percent. Home and End set limits.";

    fn opacity_accessible_value(
        element: Stateful<Div>,
        readout: Option<&OpacityReadout>,
        enabled: bool,
    ) -> Stateful<Div> {
        let Some(readout) = readout else {
            return element;
        };
        let element = element
            .aria_value(readout.label.clone())
            .aria_numeric_value(readout.percent)
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(100.0);
        // A fractional committed value has no fixed one-percentage-point
        // increment/decrement: the bank rounds first. Do not advertise
        // such a step to AT until its committed value is on the grid.
        if enabled && readout.whole_percent { element.aria_numeric_value_step(1.0) } else { element }
    }

    fn opacity_track(
        plan: &PropertyPlan,
        tokens: Tokens,
        dispatch: Option<&Dispatch>,
        mounted: Option<&Mounted<'_>>,
    ) -> Stateful<Div> {
        let id = format!("{}-opacity-track", plan.id);
        let enabled = plan.opacity_disabled.is_none();
        let role = if enabled { Role::Slider } else { Role::Group };
        let readout = opacity_readout(plan.opacity);
        let value = if readout.is_some() { plan.opacity } else { 0.0 };
        let mut base = div().min_h(px(44.0)).w_full().border_1().border_color(rgb(tokens.edge)).bg(rgb(tokens.button));
        let bounds = Rc::new(RefCell::new(None));
        let painted = Rc::clone(&bounds);
        // Actual measured layout bounds; paint only the committed value,
        // never simulate a live adjustment or canvas preview.
        let bar = canvas(
            move |bounds, _, _| {
                *painted.borrow_mut() = Some(read_bounds(bounds));
            },
            move |bounds, (), window, _| {
                if !read_bounds(bounds).valid() {
                    return;
                }
                let h = px(bounds.size.height.as_f32().min(10.0));
                let y = bounds.origin.y + (bounds.size.height - h) * 0.5;
                let origin = point(bounds.origin.x, y);
                window.paint_quad(fill(Bounds::new(origin, size(bounds.size.width, h)), rgb(tokens.edge)));
                if value > 0.0 {
                    window.paint_quad(fill(Bounds::new(origin, size(bounds.size.width * value, h)), rgb(tokens.focus)));
                }
            },
        )
        .w_full()
        .h(px(44.0));
        base = base.child(bar);
        if let Some(mount) = mounted {
            let disabled = plan.opacity_disabled.map(Refusal::reason);
            let element = opacity_accessible_value(
                (mount.decorate)(base, &id, role, "Layer opacity", None, disabled),
                readout.as_ref(),
                enabled,
            );
            if disabled.is_some() {
                return element;
            }
            let down = Rc::clone(&mount.local);
            let up = Rc::clone(&mount.local);
            let out = Rc::clone(&mount.local);
            let increment = Rc::clone(&mount.local);
            let decrement = Rc::clone(&mount.local);
            let down_bounds = Rc::clone(&bounds);
            let up_bounds = Rc::clone(&bounds);
            return element
                .cursor_pointer()
                .aria_description(OPACITY_HELP)
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    cx.stop_propagation();
                    let event = if !event.modifiers.modified() {
                        (*down_bounds.borrow())
                            .map(|bounds| {
                                OpacityEvent::Begin(bounds, event.position.x.as_f32(), event.position.y.as_f32())
                            })
                            .unwrap_or(OpacityEvent::Cancel)
                    } else {
                        OpacityEvent::Cancel
                    };
                    down(event, window, cx);
                })
                .on_mouse_up(MouseButton::Left, move |event, window, cx| {
                    cx.stop_propagation();
                    let event = if !event.modifiers.modified() {
                        (*up_bounds.borrow())
                            .map(|bounds| {
                                OpacityEvent::Release(bounds, event.position.x.as_f32(), event.position.y.as_f32())
                            })
                            .unwrap_or(OpacityEvent::Cancel)
                    } else {
                        OpacityEvent::Cancel
                    };
                    up(event, window, cx);
                })
                .on_mouse_up_out(MouseButton::Left, move |_, window, cx| out(OpacityEvent::Cancel, window, cx))
                // Root capture owns keyboard; only explicit numeric AT events here.
                .on_a11y_action(AccessibleAction::Increment, move |_, window, cx| {
                    increment(OpacityEvent::Step(1), window, cx)
                })
                .on_a11y_action(AccessibleAction::Decrement, move |_, window, cx| {
                    decrement(OpacityEvent::Step(-1), window, cx)
                });
        }
        let element = opacity_accessible_value(
            base.id(id.clone()).accessibility_id(id).role(role).aria_label("Layer opacity"),
            readout.as_ref(),
            enabled,
        );
        if let Some(refused) = plan.opacity_disabled {
            return element.aria_description(refused.reason());
        }
        let Some(dispatch) = dispatch else {
            return element;
        };
        let dispatch = Rc::clone(dispatch);
        let on_down = plan.handle.clone();
        let down_bounds = Rc::clone(&bounds);
        let on_up = plan.handle.clone();
        let up_bounds = Rc::clone(&bounds);
        let on_out = plan.handle.clone();
        let key_handle = plan.handle.clone();
        let key_dispatch = Rc::clone(&dispatch);
        let up_dispatch = Rc::clone(&dispatch);
        let increment = plan.handle.clone();
        let increment_dispatch = Rc::clone(&dispatch);
        let decrement = plan.handle.clone();
        let focus = tokens.focus;
        element
            .aria_description(OPACITY_HELP)
            .tab_index(0)
            .focus_visible(move |style| style.border_color(rgb(focus)))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                cx.stop_propagation();
                if !event.modifiers.modified() {
                    if let Some(bounds) = *down_bounds.borrow() {
                        let _ = on_down.begin_opacity(bounds, event.position.x.as_f32(), event.position.y.as_f32());
                    }
                } else {
                    on_down.cancel_gesture();
                }
            })
            .on_mouse_up(MouseButton::Left, move |event, window, cx| {
                cx.stop_propagation();
                if !event.modifiers.modified() {
                    if let Some(bounds) = *up_bounds.borrow() {
                        dispatch_result(
                            on_up.release_opacity(bounds, event.position.x.as_f32(), event.position.y.as_f32()),
                            &up_dispatch,
                            window,
                            cx,
                        );
                    } else {
                        on_up.cancel_gesture();
                    }
                } else {
                    on_up.cancel_gesture();
                }
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, _| on_out.cancel_gesture())
            .on_key_down(move |event, window, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let key = event.keystroke.key.as_str();
                if !matches!(key, "left" | "right" | "up" | "down" | "home" | "end") {
                    return;
                }
                cx.stop_propagation();
                window.prevent_default();
                if event.is_held {
                    return;
                }
                let result = match key {
                    "left" | "down" => key_handle.step(-1),
                    "right" | "up" => key_handle.step(1),
                    "home" => key_handle.set_percent(Percent::ALL_MIN),
                    "end" => key_handle.set_percent(Percent::ALL_MAX),
                    _ => return,
                };
                dispatch_result(result, &key_dispatch, window, cx);
            })
            // Increment/Decrement are real AccessKit actions. No SetValue
            // parser for ActionData (not reexported by this GPUI surface).
            .on_a11y_action(AccessibleAction::Increment, move |_, window, cx| {
                dispatch_result(increment.step(1), &increment_dispatch, window, cx);
            })
            .on_a11y_action(AccessibleAction::Decrement, move |_, window, cx| {
                dispatch_result(decrement.step(-1), &dispatch, window, cx);
            })
    }

    fn button(
        id: String,
        title: String,
        disabled: Option<Refusal>,
        selected: bool,
        tokens: Tokens,
        action: impl Fn() -> Result<Ticket, Refusal> + 'static,
        routes: (Option<&Dispatch>, Option<&Mounted<'_>>),
    ) -> Stateful<Div> {
        let (dispatch, mounted) = routes;
        let role = if disabled.is_none() { Role::Button } else { Role::Group };
        let mut base = div()
            .min_h(px(44.0))
            .min_w(px(44.0))
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(rgb(tokens.edge))
            .bg(rgb(if selected { tokens.selected } else { tokens.button }))
            .text_sm()
            .text_color(rgb(if disabled.is_none() { tokens.ink } else { tokens.muted }))
            .child(title.clone());
        if let Some(reason) = disabled {
            base = base.child(div().text_xs().child(reason.reason()));
        }
        let mut element = if let Some(mount) = mounted {
            (mount.decorate)(base, &id, role, &title, Some(selected), disabled.map(Refusal::reason))
        } else {
            base.id(id.clone()).accessibility_id(id).role(role).aria_label(title).aria_selected(selected)
        };
        if let Some(reason) = disabled {
            element = element.aria_description(reason.reason());
        }
        if mounted.is_some() {
            return element;
        }
        if let (None, Some(dispatch)) = (disabled, dispatch) {
            let action = Rc::new(action);
            let click = Rc::clone(&action);
            let click_dispatch = Rc::clone(dispatch);
            let dispatch = Rc::clone(dispatch);
            let focus = tokens.focus;
            element = element
                .tab_index(0)
                .focus_visible(move |style| style.border_color(rgb(focus)))
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    dispatch_result(click(), &click_dispatch, window, cx);
                })
                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                    dispatch_result(action(), &dispatch, window, cx);
                });
        }
        element
    }

    /// The separate N5 editor host supplies a correctly bound element,
    /// not a callback which guesses the current layer on text submission.
    /// Retain/cancel the handle on focus, selection, owner or channel
    /// change. Do not mount the old row +/-/neighbor blend controls at
    /// the same time as this expanded property editor.
    pub fn render(
        plan: &PropertyPlan,
        tokens: Tokens,
        rename_editor: Option<AnyElement>,
        blend_expanded: bool,
        dispatch: Dispatch,
    ) -> Stateful<Div> {
        render_inner(plan, tokens, rename_editor, blend_expanded, Some(&dispatch), None, (None, None))
    }
    /// Render the same property controls through the shell's contributed
    /// focus handles, without duplicate button callbacks or local keys.
    pub fn render_mounted(
        plan: &PropertyPlan,
        tokens: Tokens,
        rename_editor: Option<AnyElement>,
        blend_expanded: bool,
        mounted: &Mounted<'_>,
    ) -> Stateful<Div> {
        render_mounted_with_blend_scroll(plan, tokens, rename_editor, blend_expanded, None, mounted)
    }

    /// Same rendered direct children and original callbacks. The optional
    /// root-owned handle belongs only to the inner blend-choice scroll,
    /// never to the enclosing property pane.
    pub fn render_mounted_with_blend_scroll(
        plan: &PropertyPlan,
        tokens: Tokens,
        rename_editor: Option<AnyElement>,
        blend_expanded: bool,
        blend_scroll: Option<&ScrollHandle>,
        mounted: &Mounted<'_>,
    ) -> Stateful<Div> {
        render_mounted_with_measurement(plan, tokens, rename_editor, blend_expanded, blend_scroll, None, mounted)
    }

    pub(crate) fn render_mounted_with_measurement(
        plan: &PropertyPlan,
        tokens: Tokens,
        rename_editor: Option<AnyElement>,
        blend_expanded: bool,
        blend_scroll: Option<&ScrollHandle>,
        measure: Option<&MeasureRoute>,
        mounted: &Mounted<'_>,
    ) -> Stateful<Div> {
        render_inner(plan, tokens, rename_editor, blend_expanded, None, Some(mounted), (blend_scroll, measure))
    }

    fn render_inner(
        plan: &PropertyPlan,
        tokens: Tokens,
        rename_editor: Option<AnyElement>,
        blend_expanded: bool,
        dispatch: Option<&Dispatch>,
        mounted: Option<&Mounted<'_>>,
        geometry: (Option<&ScrollHandle>, Option<&MeasureRoute>),
    ) -> Stateful<Div> {
        let (blend_scroll, measure) = geometry;
        let (base, slots) = measure_body(div(), measure, blend_scroll);
        let slots = slots.as_ref();
        let mut body = base
            .id(plan.id.clone())
            .accessibility_id(plan.id.clone())
            .role(Role::Group)
            .aria_label(format!("Properties: {}", plan.name))
            .tab_group()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .bg(rgb(tokens.surface))
            .text_color(rgb(tokens.ink));
        body = body_child(body, div().text_sm().child(plan.name.clone()), slots, BodySlot::Other);
        match (plan.rename_disabled, rename_editor) {
            (None, Some(editor)) => body = body_child(body, editor, slots, BodySlot::Other),
            (Some(reason), _) => {
                body = body_child(
                    body,
                    div()
                        .text_xs()
                        .text_color(rgb(tokens.muted))
                        .child(format!("Rename unavailable: {}", reason.reason())),
                    slots,
                    BodySlot::Other,
                )
            }
            _ => {
                body = body_child(
                    body,
                    div().text_xs().text_color(rgb(tokens.muted)).child("Rename requires the bound text editor"),
                    slots,
                    BodySlot::Other,
                )
            }
        }
        let current = opacity_readout(plan.opacity)
            .map_or_else(|| "Opacity unavailable".to_owned(), |value| format!("Opacity {}", value.label));
        body = body_child(body, div().text_sm().child(current), slots, BodySlot::Other);
        body = body_child(body, opacity_track(plan, tokens, dispatch, mounted), slots, BodySlot::OpacityTrack);
        if let Some(reason) = plan.opacity_disabled {
            body = body_child(
                body,
                div().text_xs().text_color(rgb(tokens.muted)).child(reason.reason()),
                slots,
                BodySlot::Other,
            );
        } else {
            body = body_child(
                body,
                div().text_xs().text_color(rgb(tokens.muted)).child("Whole-percent steps"),
                slots,
                BodySlot::Other,
            );
            let mut steps = measure_steps(div().flex().flex_wrap().gap_1(), measure);
            for (delta, suffix, title) in OPACITY_STEPS {
                let handle = plan.handle.clone();
                let disabled = plan.step_disabled(delta);
                steps = steps.child(button(
                    format!("{}-opacity-{suffix}", plan.id),
                    title.into(),
                    disabled,
                    false,
                    tokens,
                    move || handle.step(delta),
                    (dispatch, mounted),
                ));
            }
            body = body_child(body, steps, slots, BodySlot::Other);
        }
        body = body_child(
            body,
            div().text_sm().child(format!("Blend: {}", plan.blend.as_deref().unwrap_or("Unknown"))),
            slots,
            BodySlot::Other,
        );
        // Host owns disclosure state and real focus lifecycle.
        if blend_expanded {
            let mut choices = div()
                .id(format!("{}-blend-choices", plan.id))
                .role(Role::Group)
                .aria_label("Blend mode choices")
                .min_w_0()
                .min_h_0()
                .max_h(px(260.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_1();
            if let Some(scroll) = blend_scroll {
                choices = choices.track_scroll(scroll);
            }
            for choice in &plan.blend_choices {
                let handle = plan.handle.clone();
                let id = choice.id;
                choices = choices.child(button(
                    format!("{}-blend-{id}", plan.id),
                    choice.label.clone(),
                    choice.disabled,
                    choice.selected,
                    tokens,
                    move || handle.choose_blend(id),
                    (dispatch, mounted),
                ));
            }
            body = body_child(body, choices, slots, BodySlot::BlendChoices);
        }
        body
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
    use super::*;
    use crate::layer_inspector_view::{Geometry, artwork_view};
    use std::sync::{Arc, Mutex};

    fn layer(id: u64, kind: flat::Kind, current: bool) -> flat::LayerRow {
        flat::LayerRow {
            id,
            name: "Layer".into(),
            kind,
            parent: (kind == flat::Kind::Mask).then_some(1),
            depth: 0,
            collapsed: false,
            current,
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

    #[test]
    fn measured_descendant_keeps_outer_target_and_clips_only_actual_inner_viewport() {
        let rect = |left, top, width, height| TrackBounds { left, top, width, height };
        let outer =
            ScrollGeometry { bounds: rect(10.0, 20.0, 300.0, 100.0), offset: [0.0, -24.0], max_offset: [0.0, 400.0] };
        let inner =
            ScrollGeometry { bounds: rect(20.0, 200.0, 220.0, 60.0), offset: [0.0, -18.25], max_offset: [0.0, 800.0] };
        // These are already measured window coordinates and the snapped
        // ancestor-to-inner offset delta, not a row-height assumption.
        let target = clipped_inner_child(rect(21.0, 199.0, 200.0, 44.0), inner, [0.0, -18.4]).unwrap();
        assert_eq!(target.left, 21.0);
        assert_eq!(target.top, 200.0);
        assert_eq!(target.width, 200.0);
        assert!((target.height - 24.6).abs() < 0.0001);
        let measured = measured_property(target, outer, rect(10.0, 30.0, 300.0, 80.0), Some(inner)).unwrap();
        assert_eq!(measured.target, target); // entirely beyond outer viewport, still reachable
        assert_eq!(measured.viewport, rect(10.0, 30.0, 300.0, 80.0));
        assert_eq!(measured.outer, outer);
        assert_eq!(measured.inner, Some(inner));
        assert!(clipped_inner_child(rect(21.0, 300.0, 200.0, 20.0), inner, [0.0, -18.4]).is_none());
        assert!(clipped_inner_child(rect(21.0, 202.0, 200.0, 44.0), inner, [0.0, f32::NAN]).is_none());
        assert!(measured_property(rect(1.0, 2.0, 0.0, 1.0), outer, outer.bounds, None).is_none());
        assert!(measured_property(rect(f32::MAX, 2.0, 1.0, 1.0), outer, outer.bounds, None).is_none());
        assert!(measured_property(target, outer, rect(1000.0, 1000.0, 1.0, 1.0), None).is_none());
        let stale_offset = ScrollGeometry { offset: [0.0, -900.0], ..outer };
        assert!(measured_property(target, stale_offset, outer.bounds, None).is_none());
    }

    #[test]
    fn measured_body_routing_counts_actual_children_and_never_guesses_missing_positions() {
        use BodySlot::{BlendChoices, OpacityTrack, Other};
        let enabled = [Other, Other, Other, OpacityTrack, Other, Other, Other, BlendChoices];
        let disabled = [Other, Other, Other, OpacityTrack, Other, Other, BlendChoices];
        let blend = MeasureTarget::BlendChoice { ordinal: 2, mode: 33, count: 3 };
        assert_eq!(measured_body_index(&enabled, enabled.len(), blend), Some(7));
        assert_eq!(measured_body_index(&disabled, disabled.len(), blend), Some(6));
        assert_eq!(measured_body_index(&enabled, enabled.len(), MeasureTarget::OpacityTrack), Some(3));
        assert_eq!(measured_body_index(&enabled, enabled.len() - 1, blend), None);
        assert_eq!(measured_body_index(&enabled[..7], 7, blend), None);
        assert_eq!(measured_body_index(&[OpacityTrack, OpacityTrack], 2, MeasureTarget::OpacityTrack), None);
        assert_eq!(measured_body_index(&enabled, enabled.len(), MeasureTarget::OpacityStep(0)), None);
    }

    fn modes() -> Vec<flat::BlendChoice> {
        vec![
            flat::BlendChoice { id: 7, label: "Normal".into() },
            flat::BlendChoice { id: 91, label: "Screen".into() },
            flat::BlendChoice { id: 33, label: "Multiply".into() },
        ]
    }

    struct Artwork {
        state: Mutex<flat::ReadState>,
        calls: Mutex<Vec<flat::CoreCall>>,
    }
    impl Artwork {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                state: Mutex::new(flat::ReadState {
                    revision: 3,
                    model: false,
                    rows: vec![layer(2, flat::Kind::Paint, false), layer(1, flat::Kind::Paint, true)],
                    modes: modes(),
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
    impl flat::LayerSource for Artwork {
        fn read_layers(&self) -> Result<flat::ReadState, flat::Disabled> {
            Ok(self.state.lock().unwrap().clone())
        }
        fn apply(&self, call: flat::CoreCall) -> Result<(), flat::Disabled> {
            self.calls.lock().unwrap().push(call);
            Ok(())
        }
    }
    struct Model {
        state: Mutex<model::ReadModel>,
        calls: Mutex<Vec<model::ModelCall>>,
    }
    impl Model {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                state: Mutex::new(model::ReadModel {
                    revision: 3,
                    scope: model::Scope { part: 0, channel: model::Channel::Color },
                    parts: vec![
                        model::Part { name: "Same".into(), hidden: false, locked: false },
                        model::Part { name: "Same".into(), hidden: false, locked: false },
                    ],
                    meshes: vec![
                        model::Mesh { name: "Same".into(), part: 0, hidden: false, locked: false },
                        model::Mesh { name: "Same".into(), part: 1, hidden: false, locked: false },
                    ],
                    active_meshes: vec![0],
                    layers: vec![layer(1, flat::Kind::Paint, true)],
                    blends: modes(),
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
    impl model::ModelSource for Model {
        fn read_model(&self) -> Result<model::ReadModel, model::Refusal> {
            Ok(self.state.lock().unwrap().clone())
        }
        fn apply_model(&self, call: model::ModelCall) -> Result<(), model::Refusal> {
            self.calls.lock().unwrap().push(call);
            Ok(())
        }
    }
    fn bounds() -> TrackBounds {
        TrackBounds { left: 10.0, top: 20.0, width: 200.0, height: 44.0 }
    }

    /// Real validated snapshot shape: many structural rows, a deep
    /// group chain, and a mask immediately before its paint owner.
    /// No cap, truncation, or simulated native layout.
    fn large_current_fixture(current: flat::Kind, collapsed: bool) -> (Vec<flat::LayerRow>, Vec<u64>) {
        let mut rows = Vec::new();
        let mut shown = Vec::new();
        for i in 0..4096 {
            let id = 10_000 + i;
            let mut group = layer(id, flat::Kind::Group, false);
            group.picked = i == 12;
            rows.push(group);
            shown.push(id);
        }
        for depth in 0..64 {
            let id = 20_000 + u64::from(depth);
            let mut group = layer(id, flat::Kind::Group, current == flat::Kind::Group && depth == 63);
            group.parent = (depth > 0).then_some(id - 1);
            group.depth = depth;
            group.collapsed = collapsed && depth == 20;
            rows.push(group);
            if !collapsed || depth <= 20 {
                shown.push(id);
            }
        }
        let mut mask = layer(2, flat::Kind::Mask, current == flat::Kind::Mask);
        mask.depth = 64;
        mask.private = true;
        mask.visible = false; // inspector visibility is not compositing visibility
        rows.push(mask);
        let mut paint = layer(1, flat::Kind::Paint, current == flat::Kind::Paint);
        paint.parent = Some(20_063);
        paint.depth = 64;
        paint.alpha_lock = true;
        paint.soloed_out = true;
        rows.push(paint);
        if !collapsed {
            shown.extend([2, 1]);
        }
        rows.push(layer(3, flat::Kind::Paint, false));
        shown.push(3);
        (rows, shown)
    }

    #[test]
    fn indexed_current_lookup_matches_complete_flat_and_material_hierarchy() {
        let artwork = Artwork::new();
        let material = Model::new();
        let mut flat_owner = flat::Inspector::new(&artwork).unwrap();
        let mut model_owner = model::Inspector::new(&material).unwrap();
        for kind in [flat::Kind::Paint, flat::Kind::Mask, flat::Kind::Group] {
            for collapsed in [false, true] {
                let (rows, shown) = large_current_fixture(kind, collapsed);
                artwork.state.lock().unwrap().rows = rows.clone();
                let flat = flat_owner.refresh(flat::Context::Ready).unwrap();
                let old_flat = flat.rows().find(|row| row.data.current).map(|row| (row.key, row.data));
                assert_eq!(flat.current_visible_row(), old_flat);
                assert_eq!(flat.rows().map(|row| row.key.layer()).collect::<Vec<_>>(), shown);
                let old_key = old_flat.map(|(key, _)| key);
                match artwork_detached("dock", flat) {
                    Ok(plan) => {
                        let plan = plan.attach();
                        assert_eq!(
                            Some(plan.target),
                            old_key.map(|key| Target::Artwork { key, generation: flat.key() })
                        );
                        assert!(plan.follow_artwork(flat));
                    }
                    Err(reason) => {
                        assert!(collapsed);
                        assert_eq!(reason, Refusal::NoCurrentRow);
                    }
                }

                // Same complete tree under the active material and each
                // real channel; the inactive material remains foreign.
                for channel in model::Channel::ALL {
                    {
                        let mut state = material.state.lock().unwrap();
                        state.scope = model::Scope { part: 1, channel };
                        state.active_meshes = vec![1];
                        state.layers = rows.clone();
                    }
                    let snap = model_owner.refresh(flat::Context::Ready).unwrap();
                    let active = snap.materials().find(|part| part.active).unwrap().key;
                    let inactive = snap.materials().find(|part| !part.active).unwrap().key;
                    assert_eq!(snap.rows(inactive).err(), Some(model::Refusal::WrongScope));
                    let old = snap.rows(active).unwrap().find(|row| row.layer.current).map(|row| (row.key, row.layer));
                    assert_eq!(snap.current_visible_row(), old);
                    assert_eq!(snap.rows(active).unwrap().map(|row| row.key.layer()).collect::<Vec<_>>(), shown);
                    match material_detached("dock", snap) {
                        Ok(plan) => {
                            let plan = plan.attach();
                            assert_eq!(
                                Some(plan.target),
                                old.map(|(key, _)| Target::Material {
                                    key,
                                    scope: snap.scope(),
                                    revision: snap.revision()
                                })
                            );
                            assert!(plan.follow_material(snap));
                        }
                        Err(reason) => {
                            assert!(collapsed);
                            assert_eq!(reason, Refusal::NoCurrentRow);
                        }
                    }
                }
            }
        }
        artwork.state.lock().unwrap().model = true;
        let model = flat_owner.refresh(flat::Context::Ready).unwrap();
        assert_eq!(model.current_visible_row(), None);
        assert!(model.rows().next().is_none());
        assert!(artwork.calls.lock().unwrap().is_empty());
        assert!(material.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn indexed_current_lookup_keeps_original_property_ticket_and_avoids_prefix_projection() {
        use std::{hint::black_box, time::Instant};
        let (rows, shown) = large_current_fixture(flat::Kind::Paint, false);
        let artwork = Artwork::new();
        artwork.state.lock().unwrap().rows = rows.clone();
        let mut flat_owner = flat::Inspector::new(&artwork).unwrap();
        let flat = flat_owner.refresh(flat::Context::Ready).unwrap();
        let expected = flat.rows().find(|row| row.data.current).map(|row| (row.key, row.data)).unwrap();
        const REPEATS: usize = 64;
        let mut projected = 0;
        let start = Instant::now();
        for _ in 0..REPEATS {
            let old = black_box(flat)
                .rows()
                .inspect(|_| projected += 1)
                .find(|row| row.data.current)
                .map(|row| (row.key, row.data));
            assert_eq!(black_box(old), Some(expected));
        }
        let old = start.elapsed();
        let start = Instant::now();
        for _ in 0..REPEATS {
            assert_eq!(black_box(black_box(flat).current_visible_row()), Some(expected));
        }
        let indexed = start.elapsed();
        assert_eq!(projected, REPEATS * (shown.len() - 1));
        println!(
            "flat {} iterations, legacy {} projected labels {:?}, indexed raw {:?}",
            REPEATS, projected, old, indexed
        );
        let plan = artwork_detached("dock", flat).unwrap().attach();
        let Ticket::Artwork(request) = plan.handle.set_percent(Percent::new(37).unwrap()).unwrap() else { panic!() };
        assert_eq!(flat_owner.execute(request, flat::Context::Ready), flat::Outcome::Applied);
        assert_eq!(*artwork.calls.lock().unwrap(), [flat::CoreCall::Opacity(1, 0.37)]);

        let material = Model::new();
        material.state.lock().unwrap().layers = rows;
        let mut model_owner = model::Inspector::new(&material).unwrap();
        let snap = model_owner.refresh(flat::Context::Ready).unwrap();
        let material_key = snap.materials().find(|part| part.active).unwrap().key;
        let expected =
            snap.rows(material_key).unwrap().find(|row| row.layer.current).map(|row| (row.key, row.layer)).unwrap();
        let mut projected = 0;
        let start = Instant::now();
        for _ in 0..REPEATS {
            let view = black_box(snap);
            let owner = view.materials().find(|part| part.active).unwrap().key;
            let old = view
                .rows(owner)
                .unwrap()
                .inspect(|_| projected += 1)
                .find(|row| row.layer.current)
                .map(|row| (row.key, row.layer));
            assert_eq!(black_box(old), Some(expected));
        }
        let old = start.elapsed();
        let start = Instant::now();
        for _ in 0..REPEATS {
            assert_eq!(black_box(black_box(snap).current_visible_row()), Some(expected));
        }
        let indexed = start.elapsed();
        assert_eq!(projected, REPEATS * (shown.len() - 1));
        println!(
            "model {} iterations, legacy {} projected labels {:?}, indexed raw {:?}",
            REPEATS, projected, old, indexed
        );
        let plan = material_detached("dock", snap).unwrap().attach();
        let Ticket::Material(request) = plan.handle.set_percent(Percent::new(37).unwrap()).unwrap() else { panic!() };
        let result = model_owner.execute(request, flat::Context::Ready);
        // Existing bool layer call qualification is exact surviving
        // model scope, unlike the void mesh/tile readback path. This spy
        // records the request; it is not an actual core pixel effect.
        assert_eq!(result, model::Outcome::Applied);
        assert_eq!(*material.calls.lock().unwrap(), [model::ModelCall::Layer(flat::CoreCall::Opacity(1, 0.37))]);
    }

    #[test]
    fn collapsed_current_omits_properties_without_retargeting_or_hiding_rows() {
        let source = Artwork::new();
        {
            let mut state = source.state.lock().unwrap();
            let mut group = layer(3, flat::Kind::Group, false);
            group.collapsed = true;
            let mut current = layer(1, flat::Kind::Paint, true);
            current.parent = Some(3);
            current.depth = 1;
            state.rows = vec![layer(2, flat::Kind::Paint, false), group, current];
        }
        let mut owner = flat::Inspector::new(&source).unwrap();
        let snapshot = owner.refresh(flat::Context::Ready).unwrap();
        // Shipping Document::set_collapsed changes the group flag, not current.
        assert!(!snapshot.rows().any(|row| row.data.current));
        assert!(matches!(artwork_detached("dock", snapshot), Err(Refusal::NoCurrentRow)));
        assert!(artwork_visible_detached("dock", snapshot).unwrap().is_none());
        let group = snapshot.rows().find(|row| row.key.layer() == 3).unwrap().key;
        assert!(snapshot.row_request(group, flat::RowAction::Fold(false)).is_ok());
        assert!(source.calls.lock().unwrap().is_empty());

        // The newly visible current row receives its own original property bank.
        source.state.lock().unwrap().rows[1].collapsed = false;
        let snapshot = owner.refresh(flat::Context::Ready).unwrap();
        let plan = artwork_visible_detached("dock", snapshot).unwrap().unwrap();
        let Target::Artwork { key, generation } = plan.target() else { panic!("wrong owner") };
        assert_eq!(key.layer(), 1);
        assert_eq!(generation, snapshot.key());
    }

    #[test]
    fn detached_worker_artwork_tickets_cross_thread_once_without_rebuilding() {
        fn send<T: Send>() {}
        send::<DetachedPropertyPlan>();
        use std::{sync::mpsc, thread, time::Duration};
        let timeout = Duration::from_secs(5);
        let (published, ui) = mpsc::sync_channel(1);
        let (actions, worker) = mpsc::sync_channel(1);
        let run = thread::spawn(move || {
            // Construct the non-Send actual inspector on the final worker.
            let source = Artwork::new();
            let mut owner = flat::Inspector::new(&source).unwrap();
            let snap = owner.refresh(flat::Context::Ready).unwrap();
            // Two deliveries from the exact same scope/epoch exercise the
            // underlying owner's duplicate guard as well as local sharing.
            let one = artwork_detached("dock", snap).unwrap();
            let two = artwork_detached("drawer", snap).unwrap();
            published.send((one, two)).unwrap();
            let mut outcomes = Vec::new();
            for _ in 0..2 {
                let Ticket::Artwork(ticket) = worker.recv_timeout(timeout).unwrap() else { panic!("wrong route") };
                outcomes.push(owner.execute(ticket, flat::Context::Ready));
            }
            let calls = source.calls.lock().unwrap().clone();
            (outcomes, calls)
        });
        let (one, two) = ui.recv_timeout(timeout).unwrap();
        assert_eq!(one.target(), two.target());
        // Only now construct the UI-thread-local one-use Rc bank.
        let plan = one.attach();
        assert_eq!(plan.opacity, 0.5);
        let alias = plan.handle.clone();
        actions.send(plan.handle.step(1).unwrap()).unwrap();
        assert_eq!(alias.choose_blend(91).err(), Some(Refusal::AlreadySubmitted));
        actions.send(two.attach().handle.choose_blend(91).unwrap()).unwrap();
        let (outcomes, calls) = run.join().unwrap();
        assert_eq!(outcomes, [flat::Outcome::Applied, flat::Outcome::Refused(flat::Disabled::Stale)]);
        assert_eq!(calls, [flat::CoreCall::Opacity(1, 0.51)]);
    }

    #[test]
    fn detached_model_role_stamp_stays_original_and_unmounted_reply_discard_is_inert() {
        use std::{sync::mpsc, thread, time::Duration};
        let timeout = Duration::from_secs(5);
        let (published, ui) = mpsc::sync_channel(1);
        let (actions, worker) = mpsc::sync_channel(1);
        let run = thread::spawn(move || {
            let source = Model::new();
            let mut owner = model::Inspector::new(&source).unwrap();
            let snap = owner.refresh(flat::Context::Ready).unwrap();
            let old = material_detached("dock", snap).unwrap();
            let discard = material_detached("drawer", snap).unwrap();
            published.send((old, discard)).unwrap();
            // Actual owner read changes role with the same numerical row
            // ID/revision; transport must not reconstruct a new stamp.
            source.state.lock().unwrap().scope.channel = model::Channel::Roughness;
            let Ticket::Material(ticket) = worker.recv_timeout(timeout).unwrap() else { panic!("wrong route") };
            let outcome = owner.execute(ticket, flat::Context::Ready);
            let calls = source.calls.lock().unwrap().clone();
            (outcome, calls)
        });
        let (old, discard) = ui.recv_timeout(timeout).unwrap();
        discard.discard();
        let plan = old.attach();
        let target = plan.target;
        assert!(matches!(target, Target::Material { scope: model::Scope { channel: model::Channel::Color, .. }, .. }));
        actions.send(plan.handle.choose_blend(91).unwrap()).unwrap();
        assert_eq!(plan.handle.step(-1).err(), Some(Refusal::AlreadySubmitted));
        let (outcome, calls) = run.join().unwrap();
        assert_eq!(outcome, model::Outcome::Refused(model::Refusal::Stale));
        assert!(calls.is_empty());
    }

    #[test]
    fn transported_ui_cancel_retires_entire_original_bank() {
        let source = Artwork::new();
        let mut owner = flat::Inspector::new(&source).unwrap();
        let snap = owner.refresh(flat::Context::Ready).unwrap();
        let plan = artwork_detached("dock", snap).unwrap().attach();
        plan.handle.begin_opacity(bounds(), 110.0, 42.0).unwrap();
        let alias = plan.handle.clone();
        alias.cancel();
        assert_eq!(plan.handle.release_opacity(bounds(), 160.0, 42.0).err(), Some(Refusal::Cancelled));
        assert_eq!(alias.choose_blend(91).err(), Some(Refusal::Cancelled));
        assert!(source.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn bounded_percent_track_and_name_validation() {
        assert_eq!(Percent::new(101), Err(Refusal::InvalidValue));
        for (x, want) in [(10.0, 0), (11.0, 1), (110.0, 50), (210.0, 100)] {
            assert_eq!(bounds().value_at(x, 42.0).unwrap().value(), want);
        }
        assert_eq!(bounds().value_at(9.0, 42.0), Err(Refusal::Outside));
        assert_eq!(bounds().value_at(100.0, 65.0), Err(Refusal::Outside));
        assert_eq!(bounds().value_at(f32::NAN, 42.0), Err(Refusal::InvalidValue));
        assert_eq!(TrackBounds { width: 0.0, ..bounds() }.value_at(10.0, 20.0), Err(Refusal::InvalidValue));
        assert_eq!(checked_name("  ", "old"), Err(Refusal::EmptyName));
        assert_eq!(checked_name("a\nb", "old"), Err(Refusal::ControlCharacter));
        assert_eq!(checked_name(&"界".repeat(257), "old"), Err(Refusal::NameTooLong));
        assert!(checked_name(&"界".repeat(256), "old").is_ok());
        assert_eq!(checked_name(" old ", "old"), Err(Refusal::NoChange));
        assert_eq!(checked_name("  New name  ", "old").unwrap(), "New name");
    }

    #[test]
    fn fractional_opacity_readout_matches_accessible_value_and_original_whole_percent_bank() {
        // Fractional values move from the rounded whole percent, not
        // necessarily by a one-percentage-point delta. Even near the
        // endpoints the admitted bank remains unchanged.
        for (opacity, shown, whole, down, up) in [
            (0.754, "75.4%", false, Some(74u8), Some(76u8)),
            (0.004, "0.4%", false, Some(0), Some(1)),
            (0.996, "99.6%", false, Some(99), Some(100)),
            (0.5, "50%", true, Some(49), Some(51)),
            (0.0, "0%", true, None, Some(1)),
            (1.0, "100%", true, Some(99), None),
        ] {
            for (delta, expected) in [(-1, down), (1, up)] {
                let src = Artwork::new();
                src.state.lock().unwrap().rows.iter_mut().find(|row| row.current).unwrap().opacity = opacity;
                let mut owner = flat::Inspector::new(&src).unwrap();
                let plan = artwork("dock", owner.refresh(flat::Context::Ready).unwrap()).unwrap();
                let display = opacity_readout(plan.opacity).unwrap();
                assert_eq!(display.label, shown);
                assert_eq!(display.whole_percent, whole);
                assert_eq!(display.label.strip_suffix('%').unwrap().parse::<f64>().unwrap(), display.percent);
                assert_eq!((display.percent / 100.0) as f32, opacity);
                assert!(src.calls.lock().unwrap().is_empty());
                let ticket = plan.handle.step(delta);
                if let Some(expected) = expected {
                    assert_eq!(plan.step_disabled(delta), None);
                    let Ticket::Artwork(request) = ticket.unwrap() else { panic!("wrong owner") };
                    assert_eq!(owner.execute(request, flat::Context::Ready), flat::Outcome::Applied);
                    assert_eq!(
                        src.calls.lock().unwrap().as_slice(),
                        &[flat::CoreCall::Opacity(1, f32::from(expected) / 100.0)]
                    );
                    assert_eq!(plan.handle.step(delta).err(), Some(Refusal::AlreadySubmitted));
                } else {
                    assert_eq!(plan.step_disabled(delta), Some(Refusal::NoChange));
                    assert_eq!(ticket.err(), Some(Refusal::NoChange));
                    assert!(src.calls.lock().unwrap().is_empty());
                }
                assert_eq!(plan.opacity, opacity);
            }
        }
        assert_eq!(OPACITY_STEPS, [(-1, "decrease", "Decrease opacity"), (1, "increase", "Increase opacity")]);
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.01, 1.01] {
            assert_eq!(opacity_readout(invalid), None);
        }
        assert_eq!(opacity_readout(-0.0).unwrap().label, "0%");
        // Deterministic finite coverage including tiny positive fractions
        // and near-one representable values, never display them as zero
        // or silently use the quantized bank value.
        let mut bits = 0x1234_5678u32;
        let mut values = vec![f32::from_bits(1), f32::from_bits(0x3f7f_ffff)];
        for _ in 0..4096 {
            bits = bits.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            values.push(f32::from_bits(bits % 0x3f80_0001));
        }
        for opacity in values {
            let readout = opacity_readout(opacity).unwrap();
            assert_eq!((readout.percent / 100.0) as f32, opacity);
            assert_eq!(readout.label.strip_suffix('%').unwrap().parse::<f64>().unwrap(), readout.percent);
        }
    }

    #[test]
    fn one_release_one_core_opacity_ticket_no_drift_or_preview_and_no_second_action() {
        let src = Artwork::new();
        let mut owner = flat::Inspector::new(&src).unwrap();
        let plan = artwork("dock", owner.refresh(flat::Context::Ready).unwrap()).unwrap();
        assert_eq!(plan.opacity, 0.5);
        let handle = plan.handle.clone();
        assert_eq!(handle.release_opacity(bounds(), 160.0, 42.0).err(), Some(Refusal::NoGesture));
        handle.begin_opacity(bounds(), 110.0, 42.0).unwrap();
        assert!(src.calls.lock().unwrap().is_empty());
        assert_eq!(plan.opacity, 0.5);
        let Ticket::Artwork(ticket) = handle.release_opacity(bounds(), 160.0, 42.0).unwrap() else { panic!() };
        assert_eq!(owner.execute(ticket, flat::Context::Ready), flat::Outcome::Applied);
        assert_eq!(src.calls.lock().unwrap().as_slice(), &[flat::CoreCall::Opacity(1, 0.75)]);
        assert_eq!(handle.step(1).err(), Some(Refusal::AlreadySubmitted));
        assert_eq!(handle.choose_blend(91).err(), Some(Refusal::AlreadySubmitted));
        assert_eq!(handle.release_opacity(bounds(), 160.0, 42.0).err(), Some(Refusal::AlreadySubmitted));
    }

    #[test]
    fn moved_track_outside_release_and_focus_cancellation_never_submit() {
        let src = Artwork::new();
        let mut owner = flat::Inspector::new(&src).unwrap();
        let plan = artwork("dock", owner.refresh(flat::Context::Ready).unwrap()).unwrap();
        let handle = plan.handle;
        handle.begin_opacity(bounds(), 110.0, 42.0).unwrap();
        assert_eq!(
            handle.release_opacity(TrackBounds { left: 11.0, ..bounds() }, 160.0, 42.0).err(),
            Some(Refusal::GeometryChanged)
        );
        handle.begin_opacity(bounds(), 110.0, 42.0).unwrap();
        assert_eq!(handle.release_opacity(bounds(), 211.0, 42.0).err(), Some(Refusal::Outside));
        handle.begin_opacity(bounds(), 110.0, 42.0).unwrap();
        handle.cancel_gesture();
        assert_eq!(handle.release_opacity(bounds(), 160.0, 42.0).err(), Some(Refusal::NoGesture));
        handle.begin_opacity(bounds(), 110.0, 42.0).unwrap();
        handle.cancel();
        assert_eq!(handle.release_opacity(bounds(), 160.0, 42.0).err(), Some(Refusal::Cancelled));
        assert_eq!(handle.choose_blend(91).err(), Some(Refusal::Cancelled));
        assert!(src.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn blend_order_exact_ids_no_change_and_invalid_ids_no_mutation() {
        let src = Artwork::new();
        let mut owner = flat::Inspector::new(&src).unwrap();
        let plan = artwork("dock", owner.refresh(flat::Context::Ready).unwrap()).unwrap();
        assert_eq!(plan.blend_choices.iter().map(|r| r.id).collect::<Vec<_>>(), [7, 91, 33]);
        assert_eq!(plan.blend.as_deref(), Some("Normal"));
        assert_eq!(plan.handle.choose_blend(7).err(), Some(Refusal::NoChange));
        assert_eq!(plan.handle.choose_blend(8).err(), Some(Refusal::InvalidValue));
        let Ticket::Artwork(ticket) = plan.handle.choose_blend(91).unwrap() else { panic!() };
        assert_eq!(owner.execute(ticket, flat::Context::Ready), flat::Outcome::Applied);
        assert_eq!(src.calls.lock().unwrap().as_slice(), &[flat::CoreCall::Blend(1, 91)]);
        assert_eq!(plan.handle.step(-1).err(), Some(Refusal::AlreadySubmitted));
    }

    #[test]
    fn stale_selection_or_model_role_and_part_no_matching_local_id_overwrite() {
        let src = Artwork::new();
        let mut owner = flat::Inspector::new(&src).unwrap();
        let plan = artwork("dock", owner.refresh(flat::Context::Ready).unwrap()).unwrap();
        {
            let mut state = src.state.lock().unwrap();
            state.rows[0].current = true;
            state.rows[1].current = false;
        }
        let Ticket::Artwork(stale) = plan.handle.step(1).unwrap() else { panic!() };
        assert_eq!(owner.execute(stale, flat::Context::Ready), flat::Outcome::Refused(flat::Disabled::Stale));
        assert!(src.calls.lock().unwrap().is_empty());
        let src = Model::new();
        let mut owner = model::Inspector::new(&src).unwrap();
        let plan = material("dock", owner.refresh(flat::Context::Ready).unwrap()).unwrap();
        src.state.lock().unwrap().scope.channel = model::Channel::Roughness;
        let Ticket::Material(stale) = plan.handle.step(1).unwrap() else { panic!() };
        assert_eq!(owner.execute(stale, flat::Context::Ready), model::Outcome::Refused(model::Refusal::Stale));
        let plan = material("dock", owner.refresh(flat::Context::Ready).unwrap()).unwrap();
        {
            let mut state = src.state.lock().unwrap();
            state.scope.part = 1;
            state.active_meshes = vec![1];
        }
        let Ticket::Material(stale) = plan.handle.choose_blend(91).unwrap() else { panic!() };
        assert_eq!(owner.execute(stale, flat::Context::Ready), model::Outcome::Refused(model::Refusal::Stale));
        assert!(src.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn owner_publication_reconciles_and_cancels_old_property_drafts() {
        let source = Artwork::new();
        let mut owner = flat::Inspector::new(&source).unwrap();
        let snap = owner.refresh(flat::Context::Ready).unwrap();
        let plan = artwork("dock", snap).unwrap();
        assert!(plan.follow_artwork(snap));
        owner.invalidate();
        assert!(!plan.follow_artwork(owner.refresh(flat::Context::Ready).unwrap()));
        assert_eq!(plan.handle.step(1).err(), Some(Refusal::Cancelled));
        let source = Model::new();
        let mut owner = model::Inspector::new(&source).unwrap();
        let snap = owner.refresh(flat::Context::Ready).unwrap();
        let plan = material("dock", snap).unwrap();
        assert!(plan.follow_material(snap));
        source.state.lock().unwrap().scope.channel = model::Channel::Roughness;
        assert!(!plan.follow_material(owner.refresh(flat::Context::Ready).unwrap()));
        assert_eq!(plan.handle.choose_blend(91).err(), Some(Refusal::Cancelled));
    }

    #[test]
    fn exact_rename_lease_artwork_model_and_cancel_without_core_touch() {
        let src = Artwork::new();
        let mut owner = flat::Inspector::new(&src).unwrap();
        let snap = owner.refresh(flat::Context::Ready).unwrap();
        let key = snap.rows().find(|r| r.data.current).unwrap().key;
        ArtworkRename::begin(snap, key).unwrap().cancel();
        let old = ArtworkRename::begin(snap, key).unwrap();
        owner.invalidate();
        let snap = owner.refresh(flat::Context::Ready).unwrap();
        assert_eq!(old.commit(snap, "New").err(), Some(Refusal::Stale));
        let draft = ArtworkRename::begin(snap, key).unwrap();
        assert_eq!(draft.initial(), "Layer");
        let Ticket::Artwork(ticket) = draft.commit(snap, "New title").unwrap() else { panic!() };
        assert_eq!(owner.execute(ticket, flat::Context::Ready), flat::Outcome::Applied);
        assert_eq!(src.calls.lock().unwrap().as_slice(), &[flat::CoreCall::Rename(1, "New title".into())]);
        let src = Model::new();
        let mut owner = model::Inspector::new(&src).unwrap();
        let snap = owner.refresh(flat::Context::Ready).unwrap();
        let part = snap.materials().find(|m| m.active).unwrap().key;
        let key = snap.rows(part).unwrap().find(|r| r.layer.current).unwrap().key;
        let lease = MaterialRename::begin(snap, key).unwrap();
        let Ticket::Material(stale) = lease.commit("Wrong role").unwrap() else { panic!() };
        src.state.lock().unwrap().scope.channel = model::Channel::Metallic;
        assert_eq!(owner.execute(stale, flat::Context::Ready), model::Outcome::Refused(model::Refusal::Stale));
        assert!(src.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn rename_preserves_unchanged_legacy_whitespace_without_normalizing_it() {
        let source = Artwork::new();
        source.state.lock().unwrap().rows[1].name = "  Legacy name  ".into();
        let mut owner = flat::Inspector::new(&source).unwrap();
        let snap = owner.refresh(flat::Context::Ready).unwrap();
        let key = snap.rows().find(|r| r.data.current).unwrap().key;
        let lease = ArtworkRename::begin(snap, key).unwrap();
        assert_eq!(lease.initial(), "  Legacy name  ");
        assert_eq!(lease.validate(snap, lease.initial()), Err(Refusal::NoChange));
        assert_eq!(lease.commit(snap, "  Legacy name  ").err(), Some(Refusal::NoChange));
        assert!(source.calls.lock().unwrap().is_empty());
        // An explicitly changed name still follows the actual core's trim
        // semantics, and only a valid explicit commit issues its ticket.
        let lease = ArtworkRename::begin(snap, key).unwrap();
        let Ticket::Artwork(ticket) = lease.commit(snap, "Changed name").unwrap() else { panic!("wrong domain") };
        assert_eq!(owner.execute(ticket, flat::Context::Ready), flat::Outcome::Applied);
        assert_eq!(source.calls.lock().unwrap().as_slice(), &[flat::CoreCall::Rename(1, "Changed name".into())]);
    }

    #[test]
    fn unchanged_material_rename_preserves_original_whitespace_and_lease() {
        let source = Model::new();
        source.state.lock().unwrap().layers[0].name = "  Legacy name  ".into();
        let mut owner = model::Inspector::new(&source).unwrap();
        let snap = owner.refresh(flat::Context::Ready).unwrap();
        let key = snap.current_visible_row().unwrap().0;
        let lease = MaterialRename::begin(snap, key).unwrap();
        assert_eq!(lease.initial(), "  Legacy name  ");
        assert_eq!(lease.commit("  Legacy name  ").err(), Some(Refusal::NoChange));
        assert!(source.calls.lock().unwrap().is_empty());

        let lease = MaterialRename::begin(snap, key).unwrap();
        let Ticket::Material(ticket) = lease.commit("  Changed  ").unwrap() else { panic!("wrong domain") };
        assert_eq!(owner.execute(ticket, flat::Context::Ready), model::Outcome::Applied);
        assert_eq!(
            *source.calls.lock().unwrap(),
            [model::ModelCall::Layer(flat::CoreCall::Rename(1, "Changed".into()))]
        );
    }

    #[test]
    fn collapsed_chooser_keeps_original_inline_blend_without_duplicate_property_controls() {
        let source = Artwork::new();
        let mut owner = flat::Inspector::new(&source).unwrap();
        let snapshot = owner.refresh(flat::Context::Ready).unwrap();
        let plan = artwork("dock", snapshot).unwrap();
        let mut collapsed = artwork_view("dock", Geometry::new(300.0), snapshot);
        assert_eq!(suppress_mounted_properties(&mut collapsed, plan.target, false), 3);
        assert_eq!(suppress_mounted_properties(&mut collapsed, plan.target, false), 0);
        let current = &mut collapsed.blocks[0].children[1];
        assert!(current.controls.iter().any(|c| c.id.ends_with("-blend-prev")));
        assert!(!current.controls.iter().any(|c| c.id.ends_with("-opacity-up")));
        let inline = current.controls.iter_mut().find(|c| c.id.ends_with("-blend-next")).unwrap();
        let Some(Ticket::Artwork(next)) = inline.take() else { panic!("collapsed blend lost its original ticket") };
        assert!(inline.take().is_none());
        let mut expanded = artwork_view("dock", Geometry::new(300.0), snapshot);
        assert_eq!(suppress_inline_properties(&mut expanded, plan.target), 5);
        assert!(
            !expanded.blocks[0].children[1]
                .controls
                .iter()
                .any(|c| c.id.ends_with("-blend-next") || c.id.ends_with("-blend-prev"))
        );
        // The previous/next command and property chooser use the original
        // exact engine blend ID (not the displayed ordinal). Even if a
        // second local bank were held, the worker's snapshot is one-shot.
        let Ticket::Artwork(other) = plan.handle.choose_blend(33).unwrap() else { panic!("wrong domain") };
        assert_eq!(owner.execute(next, flat::Context::Ready), flat::Outcome::Applied);
        assert_eq!(owner.execute(other, flat::Context::Ready), flat::Outcome::Refused(flat::Disabled::Stale));
        assert_eq!(source.calls.lock().unwrap().as_slice(), &[flat::CoreCall::Blend(1, 91)]);
    }

    #[test]
    fn mask_busy_locked_and_collapsed_current_fail_closed_and_remove_only_replaced_inline_controls() {
        let src = Artwork::new();
        let mut owner = flat::Inspector::new(&src).unwrap();
        let snap = owner.refresh(flat::Context::Ready).unwrap();
        let plan = artwork("dock", snap).unwrap();
        let mut view = artwork_view("dock", Geometry::new(300.0), snap);
        assert_eq!(suppress_inline_properties(&mut view, plan.target), 5);
        assert_eq!(suppress_inline_properties(&mut view, plan.target), 0);
        assert!(view.blocks[0].children[1].controls.iter().any(|c| c.id.ends_with("-visibility")));
        plan.handle.cancel();
        let busy = artwork("dock", owner.refresh(flat::Context::Busy).unwrap()).unwrap();
        assert_eq!(busy.handle.step(1).err(), Some(Refusal::Admission(Disabled::Artwork(flat::Disabled::Busy))));
        {
            let mut state = src.state.lock().unwrap();
            state.rows[1].locked = true;
        }
        let locked = artwork("dock", owner.refresh(flat::Context::Ready).unwrap()).unwrap();
        assert_eq!(locked.rename_disabled, Some(Refusal::Admission(Disabled::Artwork(flat::Disabled::Locked))));
        {
            let mut state = src.state.lock().unwrap();
            state.rows = vec![layer(3, flat::Kind::Mask, true), layer(1, flat::Kind::Paint, false)];
        }
        let mask = artwork("dock", owner.refresh(flat::Context::Ready).unwrap()).unwrap();
        assert_eq!(mask.handle.step(1).err(), Some(Refusal::Admission(Disabled::Artwork(flat::Disabled::WrongKind))));
        assert_eq!(
            mask.handle.choose_blend(91).err(),
            Some(Refusal::Admission(Disabled::Artwork(flat::Disabled::WrongKind)))
        );
        {
            let mut state = src.state.lock().unwrap();
            let mut group = layer(2, flat::Kind::Group, false);
            group.collapsed = true;
            let mut child = layer(1, flat::Kind::Paint, true);
            child.parent = Some(2);
            child.depth = 1;
            state.rows = vec![group, child];
        }
        assert_eq!(artwork("dock", owner.refresh(flat::Context::Ready).unwrap()).err(), Some(Refusal::NoCurrentRow));
        assert!(src.calls.lock().unwrap().is_empty());
    }
}
