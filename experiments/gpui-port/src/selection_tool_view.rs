//! Automatic selection options, not a second selection or fill engine.
//! All display state comes from the document owner. A click cannot change
//! a mask, threshold, layer, or option until the worker accepts one request.

use crate::focus_accessibility::{Control, FocusId, Origin, OwnerEpoch, Role as FocusRole, Scope};
use std::num::NonZeroU64;

pub const MAX_GAP: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Automatic,
    ActiveLayer,
    ReferenceLayer,
}

impl Source {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::ActiveLayer, Self::ReferenceLayer];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::ActiveLayer => "Active layer",
            Self::ReferenceLayer => "Reference layer",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub source: Source,
    gap: u32,
}
impl Options {
    pub fn new(source: Source, gap: u32) -> Result<Self, Refusal> {
        if gap > MAX_GAP {
            return Err(Refusal::InvalidGap);
        }
        Ok(Self { source, gap })
    }
    pub fn gap(self) -> u32 {
        self.gap
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The actual host has opened Automatic selection and owns its touches.
    Automatic,
    OtherSelection,
    ContinueFill,
    Closed,
    Unknown,
}

/// Owner is the actual full worker document Stamp (including artwork edits,
/// recovery and phase), not merely a document name or stable session token.
/// Supplied by the real document owner, not inferred from paint ToolKind,
/// last pressed toolbar button or a GPUI local preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation<Owner> {
    pub owner: Owner,
    /// Non-repeating worker read sequence associated with its document stamp.
    pub sequence: NonZeroU64,
    pub options: Options,
    pub has_reference: bool,
    pub mode: Mode,
    /// Owner has settled input and other editors, and qualified this action.
    pub ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoObservation,
    Stale,
    Busy,
    NotAutomatic,
    Unqualified,
    NoReference,
    InvalidGap,
    NoChange,
    Disabled,
    WrongOrigin,
    NoAction,
    Exhausted,
}

impl Refusal {
    pub const fn reason(self) -> &'static str {
        match self {
            Self::NoObservation => "Awaiting artwork options",
            Self::Stale => "Artwork or selection options changed",
            Self::Busy => "Waiting for the document worker",
            Self::NotAutomatic => "Open Automatic selection",
            Self::Unqualified => "Selection controls are not ready",
            Self::NoReference => "No reference layer designated",
            Self::InvalidGap => "Choose a gap from 0 to 8 canvas px",
            Self::NoChange => "Already at this value",
            Self::Disabled => "Control unavailable",
            Self::WrongOrigin => "Activation must come from the focus owner",
            Self::NoAction => "Focus is not an option change",
            Self::Exhausted => "Option request sequence exhausted",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    Source(Source),
    Gap(u32),
}

fn desired<Owner>(observed: &Observation<Owner>, intent: Intent) -> Result<Options, Refusal> {
    if observed.mode != Mode::Automatic {
        return Err(Refusal::NotAutomatic);
    }
    if !observed.ready {
        return Err(Refusal::Unqualified);
    }
    let current = observed.options;
    let next = match intent {
        Intent::Source(source) => Options::new(source, current.gap())?,
        Intent::Gap(gap) => Options::new(current.source, gap)?,
    };
    if next.source == Source::ReferenceLayer && !observed.has_reference {
        return Err(Refusal::NoReference);
    }
    if next == current {
        return Err(Refusal::NoChange);
    }
    Ok(next)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Widget {
    Automatic,
    Active,
    Reference,
    GapDown,
    GapUp,
}

impl Widget {
    pub const ALL: [Self; 5] = [Self::Automatic, Self::Active, Self::Reference, Self::GapDown, Self::GapUp];
    const fn id(self) -> u64 {
        match self {
            Self::Automatic => 1,
            Self::Active => 2,
            Self::Reference => 3,
            Self::GapDown => 4,
            Self::GapUp => 5,
        }
    }
    const fn label_key(self) -> &'static str {
        match self {
            Self::Automatic => "wand-source-automatic",
            Self::Active => "wand-source-active",
            Self::Reference => "wand-source-reference",
            Self::GapDown => "wand-gap-decrease",
            Self::GapUp => "wand-gap-increase",
        }
    }
    pub const fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Active => "Active layer",
            Self::Reference => "Reference layer",
            Self::GapDown => "Decrease gap",
            Self::GapUp => "Increase gap",
        }
    }
    fn source(self) -> Option<Source> {
        match self {
            Self::Automatic => Some(Source::Automatic),
            Self::Active => Some(Source::ActiveLayer),
            Self::Reference => Some(Source::ReferenceLayer),
            _ => None,
        }
    }
    fn intent(self, options: Options) -> Result<Intent, Refusal> {
        if let Some(source) = self.source() {
            return Ok(Intent::Source(source));
        }
        let gap = match self {
            Self::GapDown => options.gap().checked_sub(1),
            Self::GapUp => options.gap().checked_add(1).filter(|g| *g <= MAX_GAP),
            _ => None,
        };
        gap.map(Intent::Gap).ok_or(Refusal::InvalidGap)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Activate,
    Focus,
}

/// Cloneable only for native callbacks. It is not executable: Gate admits
/// at most one of all callbacks from the current publication.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request<Owner> {
    publication: NonZeroU64,
    observation: Observation<Owner>,
    focus: FocusId,
    widget: Widget,
    event: Event,
    origin: Origin,
}
impl<Owner: Copy> Request<Owner> {
    pub fn control(self) -> FocusId {
        self.focus
    }
    pub fn origin(self) -> Origin {
        self.origin
    }
    pub fn is_focus(self) -> bool {
        self.event == Event::Focus
    }
}

/// Non-cloneable request moved through the document worker queue.
#[must_use]
pub struct Accepted<Owner> {
    publication: NonZeroU64,
    observation: Observation<Owner>,
    intent: Intent,
}
impl<Owner: Copy + Eq> Accepted<Owner> {
    pub fn publication(&self) -> NonZeroU64 {
        self.publication
    }
    pub fn observation(&self) -> Observation<Owner> {
        self.observation
    }
    /// Re-read the live worker options/mode/reference, compare exact prior
    /// observation, then release the bounded next pair. No core call here.
    pub fn redeem(self, current: Observation<Owner>) -> Result<Options, Refusal> {
        if current != self.observation {
            return Err(Refusal::Stale);
        }
        desired(&current, self.intent)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub widget: Widget,
    pub id: FocusId,
    pub selected: bool,
    pub availability: Result<(), Refusal>,
}

pub struct View<Owner> {
    publication: NonZeroU64,
    observed: Option<Observation<Owner>>,
    focus: OwnerEpoch,
    scope: Scope,
    rows: [Row; 5],
}
impl<Owner: Copy> View<Owner> {
    pub fn focus_owner(&self) -> OwnerEpoch {
        self.focus
    }
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    pub fn observation(&self) -> Option<Observation<Owner>> {
        self.observed
    }
    pub fn controls(&self) -> Vec<Control> {
        self.rows
            .iter()
            .map(|row| Control {
                id: row.id,
                scope: self.scope,
                role: if row.widget.source().is_some() { FocusRole::Toggle } else { FocusRole::Button },
                label_key: row.widget.label_key(),
                label: row.widget.label().to_owned(),
                tab_order: row.widget.id() as u32,
                visible: true,
                enabled: row.availability.is_ok(),
            })
            .collect()
    }
    fn event(&self, id: FocusId, origin: Origin, event: Event) -> Result<Request<Owner>, Refusal> {
        if origin == Origin::Programmatic {
            return Err(Refusal::WrongOrigin);
        }
        let row = self.rows.iter().find(|row| row.id == id).ok_or(Refusal::Stale)?;
        row.availability?;
        let observation = self.observed.ok_or(Refusal::NoObservation)?;
        Ok(Request { publication: self.publication, observation, focus: id, widget: row.widget, event, origin })
    }
    pub fn activate(&self, id: FocusId, origin: Origin) -> Result<Request<Owner>, Refusal> {
        self.event(id, origin, Event::Activate)
    }
    pub fn request_focus(&self, id: FocusId, origin: Origin) -> Result<Request<Owner>, Refusal> {
        self.event(id, origin, Event::Focus)
    }
}

pub struct Gate<Owner> {
    sequence: u64,
    current: Option<(NonZeroU64, Observation<Owner>, OwnerEpoch)>,
    pending: Option<(NonZeroU64, Owner, NonZeroU64)>,
    retired: Option<(Owner, NonZeroU64)>,
}
impl<Owner> Default for Gate<Owner> {
    fn default() -> Self {
        Self { sequence: 0, current: None, pending: None, retired: None }
    }
}
impl<Owner: Copy + Eq> Gate<Owner> {
    /// Expected ownership comes independently from shell's active document.
    /// Do not manufacture it by copying the returned observation's owner.
    pub fn project(
        &mut self,
        expected: Option<(Owner, NonZeroU64)>,
        observed: Option<Observation<Owner>>,
        focus: OwnerEpoch,
        scope: Scope,
    ) -> Result<View<Owner>, Refusal> {
        let publication = self.sequence.checked_add(1).and_then(NonZeroU64::new).ok_or(Refusal::Exhausted)?;
        self.sequence = publication.get();
        let observation = observed.filter(|o| {
            expected == Some((o.owner, o.sequence))
                && self.retired.is_none_or(|(owner, old)| owner != o.owner || o.sequence > old)
        });
        self.current = observation.map(|o| (publication, o, focus));
        let rows = Widget::ALL.map(|widget| {
            let id = FocusId { owner: focus, control: widget.id() };
            let selected = observation.is_some_and(|o| widget.source() == Some(o.options.source));
            let availability = (|| {
                let o = observation.ok_or(Refusal::NoObservation)?;
                if self.pending.is_some() {
                    return Err(Refusal::Busy);
                }
                desired(&o, widget.intent(o.options)?)?;
                Ok(())
            })();
            Row { widget, id, selected, availability }
        });
        Ok(View { publication, observed: observation, focus, scope, rows })
    }

    /// Shell first redeems the shared native focus activation ticket, then
    /// supplies its exact redeemed FocusId. No synthesized keyboard click is
    /// accepted as a second activation.
    pub fn admit(
        &mut self,
        request: Request<Owner>,
        redeemed: FocusId,
        current: Observation<Owner>,
    ) -> Result<Accepted<Owner>, Refusal> {
        if request.event != Event::Activate {
            return Err(Refusal::NoAction);
        }
        if self.pending.is_some() {
            return Err(Refusal::Busy);
        }
        if request.focus != redeemed
            || request.origin == Origin::Programmatic
            || self.current != Some((request.publication, current, redeemed.owner))
            || request.observation != current
            || request.focus.control != request.widget.id()
        {
            return Err(Refusal::Stale);
        }
        let intent = request.widget.intent(current.options)?;
        desired(&current, intent)?;
        self.pending = Some((request.publication, current.owner, current.sequence));
        self.current = None;
        Ok(Accepted { publication: request.publication, observation: current, intent })
    }

    /// Called only on the terminal worker reply (including refusal/cancel),
    /// never on queue acceptance. Invalidate the render publication; caller
    /// must observe the actual worker state again before selecting a value.
    pub fn finish(&mut self, publication: NonZeroU64, owner: Owner) -> bool {
        let Some((id, pending_owner, sequence)) = self.pending else { return false };
        if id != publication || pending_owner != owner {
            return false;
        }
        self.retired = Some((owner, sequence));
        self.pending = None;
        self.current = None;
        true
    }

    /// Close/replacement invalidates display callbacks, but cannot forget an
    /// in-flight request whose worker terminal reply remains outstanding.
    pub fn revoke(&mut self) {
        self.current = None;
    }
}

#[cfg(feature = "core-adapter")]
pub mod core_adapter {
    use super::{MAX_GAP, Mode, Observation, Options, Refusal, Source};
    use menrva_core::{CanvasSession, WandOptions, WandSource};
    use std::num::NonZeroU64;

    fn source(value: WandSource) -> Source {
        match value {
            WandSource::Automatic => Source::Automatic,
            WandSource::ActiveLayer => Source::ActiveLayer,
            WandSource::ReferenceLayer => Source::ReferenceLayer,
        }
    }
    pub fn options(value: Options) -> WandOptions {
        let source = match value.source {
            Source::Automatic => WandSource::Automatic,
            Source::ActiveLayer => WandSource::ActiveLayer,
            Source::ReferenceLayer => WandSource::ReferenceLayer,
        };
        WandOptions { source, gap: value.gap() }
    }
    /// Only the serialized document owner reads here. The two core reads
    /// aren't atomic; bracket them and use the surrounding worker document
    /// Stamp/read sequence. Mode + readiness must come from the real host,
    /// since core exposes no getter for current SelectTouch.
    pub fn read<Owner: Copy>(
        session: &CanvasSession,
        owner: Owner,
        sequence: NonZeroU64,
        mode: Mode,
        ready: bool,
    ) -> Result<Observation<Owner>, Refusal> {
        let before = session.wand_options();
        let has_reference = session.wand_has_reference();
        let after = session.wand_options();
        if before != after || session.wand_has_reference() != has_reference {
            return Err(Refusal::Stale);
        }
        if after.gap > MAX_GAP {
            return Err(Refusal::InvalidGap);
        }
        Ok(Observation {
            owner,
            sequence,
            options: Options::new(source(after.source), after.gap)?,
            has_reference,
            mode,
            ready,
        })
    }
}

/// Native presentation of the same detached rows. The shell owns focus and
/// dispatch, and supplies the real registry handles; there is no keymap.
pub mod native {
    use super::*;
    use crate::panel_chrome::PanelTokens;
    use gpui::{
        AccessibleAction, ClickEvent, Context as GpuiContext, Div, FocusHandle, Role, Stateful, Toggled, Window, div,
        prelude::*, px, rgb,
    };
    use std::rc::Rc;

    pub type Dispatch<T, Owner> = Rc<dyn Fn(&mut T, Request<Owner>, &mut Window, &mut GpuiContext<T>)>;
    pub struct Parts<'a, Owner> {
        pub view: &'a View<Owner>,
        pub handles: &'a [(FocusId, FocusHandle)],
        pub focused: Option<FocusId>,
        pub tokens: PanelTokens,
        pub width: u32,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RenderError {
        BodyTooSmall,
        MissingFocus(FocusId),
        DuplicateFocus(FocusId),
        InvalidRequest,
    }

    fn handle(handles: &[(FocusId, FocusHandle)], id: FocusId) -> Result<&FocusHandle, RenderError> {
        let mut matching = handles.iter().filter(|(other, _)| *other == id);
        let (_, handle) = matching.next().ok_or(RenderError::MissingFocus(id))?;
        if matching.next().is_some() || handles.iter().any(|(other, h)| *other != id && h == handle) {
            return Err(RenderError::DuplicateFocus(id));
        }
        Ok(handle)
    }

    fn row<T: 'static, Owner: Copy + 'static>(
        parts: &Parts<'_, Owner>,
        row: Row,
        dispatch: Dispatch<T, Owner>,
        cx: &GpuiContext<T>,
    ) -> Result<Stateful<Div>, RenderError> {
        let c = parts.tokens;
        let stable = format!("selection-wand-{}-{}", row.id.owner.0.get(), row.id.control);
        let mut element = div()
            .id(stable.clone())
            .accessibility_id(stable)
            .role(Role::Button)
            .aria_label(row.widget.label())
            .min_h(px(44.))
            .min_w(px(44.))
            .w_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .justify_center()
            .px_2()
            .py_1()
            .rounded_md()
            .border_2()
            .border_color(rgb(if parts.focused == Some(row.id) { c.focus } else { c.divider }))
            .bg(rgb(c.recessed))
            .text_sm()
            .text_color(rgb(if row.availability.is_ok() || row.selected { c.text } else { c.secondary }))
            .child(if row.selected {
                format!("{} · selected", row.widget.label())
            } else {
                row.widget.label().to_owned()
            });
        if row.widget.source().is_some() {
            element = element.aria_toggled(if row.selected { Toggled::True } else { Toggled::False });
        }
        if let Err(reason) = row.availability {
            // No click, keyboard bind or accessibility action on disabled rows.
            return Ok(element
                .aria_description(reason.reason())
                .child(div().text_xs().text_color(rgb(c.secondary)).child(reason.reason())));
        }
        let pointer = parts.view.activate(row.id, Origin::Pointer).map_err(|_| RenderError::InvalidRequest)?;
        let assistive = parts.view.activate(row.id, Origin::Assistive).map_err(|_| RenderError::InvalidRequest)?;
        let focus = parts.view.request_focus(row.id, Origin::Assistive).map_err(|_| RenderError::InvalidRequest)?;
        let weak = cx.weak_entity();
        let weak_focus = cx.weak_entity();
        let pointer_dispatch = Rc::clone(&dispatch);
        let focus_dispatch = Rc::clone(&dispatch);
        Ok(element
            .track_focus(handle(parts.handles, row.id)?)
            .cursor_pointer()
            .focus_visible(move |style| style.border_color(rgb(c.focus)))
            .on_click(cx.listener(move |shell, event: &ClickEvent, window, cx| {
                if matches!(event, ClickEvent::Mouse(_) | ClickEvent::Touch(_)) {
                    pointer_dispatch(shell, pointer, window, cx);
                }
                cx.stop_propagation(); // shared native focus owns keyboard activation
            }))
            .on_a11y_action(AccessibleAction::Click, move |_, window, app| {
                let _ = weak.update(app, |shell, cx| dispatch(shell, assistive, window, cx));
            })
            .on_a11y_action(AccessibleAction::Focus, move |_, window, app| {
                let _ = weak_focus.update(app, |shell, cx| focus_dispatch(shell, focus, window, cx));
            }))
    }

    /// Mount as a narrow vertical, scrollable inspector body. At small sizes
    /// the shell retains its existing overflow/dock navigation.
    pub fn render<T: 'static, Owner: Copy + 'static>(
        parts: Parts<'_, Owner>,
        dispatch: Dispatch<T, Owner>,
        cx: &GpuiContext<T>,
    ) -> Result<Stateful<Div>, RenderError> {
        if parts.width < 180 {
            return Err(RenderError::BodyTooSmall);
        }
        let v = parts.view;
        let c = parts.tokens;
        let stable = format!("selection-wand-{}", v.focus_owner().0.get());
        let mut root = div()
            .id(stable.clone())
            .accessibility_id(stable)
            .role(Role::Group)
            .aria_label("Automatic selection options")
            .w(px(parts.width as f32))
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .bg(rgb(c.surface))
            .text_color(rgb(c.text))
            .child(div().text_sm().child("Automatic selection"))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(c.secondary))
                    .child("Gap closure is measured in canvas pixels; it does not paint or close ColorDrop gaps."),
            );
        let gap = v.observation().map_or_else(
            || "Awaiting artwork options".into(),
            |o| {
                if o.options.gap() == 0 {
                    "Close gaps: None".into()
                } else {
                    format!("Close gaps: {} px", o.options.gap())
                }
            },
        );
        root = root.child(div().text_sm().child(gap));
        for item in v.rows().iter().copied().filter(|r| r.widget.source().is_none()) {
            root = root.child(row(&parts, item, Rc::clone(&dispatch), cx)?);
        }
        root = root.child(div().text_sm().child("Sample layer"));
        for item in v.rows().iter().copied().filter(|r| r.widget.source().is_some()) {
            root = root.child(row(&parts, item, Rc::clone(&dispatch), cx)?);
        }
        Ok(root.child(div().text_xs().text_color(rgb(c.secondary)).child(
            "Automatic uses the reference layer when designated; otherwise it uses the active layer."
        )).child(div().text_xs().text_color(rgb(c.secondary)).child(
            "Threshold and Continue Fill controls require the separate selection gesture owner and are not available here."
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn focus() -> OwnerEpoch {
        OwnerEpoch(NonZeroU64::MIN)
    }
    fn observed(
        owner: u64,
        sequence: NonZeroU64,
        source: Source,
        gap: u32,
        has_reference: bool,
    ) -> Result<Observation<u64>, Refusal> {
        Ok(Observation {
            owner,
            sequence,
            options: Options::new(source, gap)?,
            has_reference,
            mode: Mode::Automatic,
            ready: true,
        })
    }
    fn view(gate: &mut Gate<u64>, o: Observation<u64>) -> Result<View<u64>, Refusal> {
        gate.project(Some((o.owner, o.sequence)), Some(o), focus(), Scope::Workspace)
    }
    fn control(v: &View<u64>, widget: Widget) -> Result<FocusId, Refusal> {
        v.rows().iter().find(|r| r.widget == widget).map(|r| r.id).ok_or(Refusal::Disabled)
    }
    #[test]
    fn exact_gap_and_source_boundaries() -> Result<(), Refusal> {
        for source in Source::ALL {
            for gap in 0..=MAX_GAP {
                assert_eq!(Options::new(source, gap)?.gap(), gap);
            }
            assert_eq!(Options::new(source, MAX_GAP + 1), Err(Refusal::InvalidGap));
            assert_eq!(Options::new(source, u32::MAX), Err(Refusal::InvalidGap));
        }
        let o = observed(7, NonZeroU64::MIN, Source::Automatic, 0, false)?;
        assert_eq!(desired(&o, Intent::Source(Source::ReferenceLayer)), Err(Refusal::NoReference));
        assert_eq!(desired(&o, Intent::Source(Source::ActiveLayer))?, Options::new(Source::ActiveLayer, 0)?);
        assert_eq!(desired(&o, Intent::Gap(8))?, Options::new(Source::Automatic, 8)?);
        assert_eq!(desired(&o, Intent::Gap(9)), Err(Refusal::InvalidGap));
        assert_eq!(desired(&o, Intent::Gap(0)), Err(Refusal::NoChange));
        let explicit = observed(7, NonZeroU64::MIN, Source::ReferenceLayer, 2, false)?;
        assert_eq!(desired(&explicit, Intent::Gap(3)), Err(Refusal::NoReference));
        assert_eq!(desired(&explicit, Intent::Source(Source::Automatic))?, Options::new(Source::Automatic, 2)?);
        Ok(())
    }

    #[test]
    fn stale_or_nonautomatic_state_is_not_invented() -> Result<(), Refusal> {
        let mut gate = Gate::default();
        let seq = NonZeroU64::MIN;
        let o = observed(7, seq, Source::ActiveLayer, 4, true)?;
        let stale = gate.project(Some((8, seq)), Some(o), focus(), Scope::Workspace)?;
        assert_eq!(stale.observation(), None);
        assert!(stale.controls().iter().all(|c| !c.enabled));
        for mode in [Mode::OtherSelection, Mode::ContinueFill, Mode::Closed, Mode::Unknown] {
            let v = view(&mut gate, Observation { mode, ..o })?;
            assert!(v.controls().iter().all(|c| !c.enabled));
        }
        let v = view(&mut gate, Observation { ready: false, ..o })?;
        assert!(v.controls().iter().all(|c| !c.enabled));
        Ok(())
    }

    #[test]
    fn one_focus_ticket_and_worker_reply_without_optimistic_update() -> Result<(), Refusal> {
        let mut gate = Gate::default();
        let seq = NonZeroU64::MIN;
        let o = observed(7, seq, Source::ActiveLayer, 4, true)?;
        let v = view(&mut gate, o)?;
        let id = control(&v, Widget::GapUp)?;
        let request = v.activate(id, Origin::Pointer)?;
        assert_eq!(v.activate(id, Origin::Programmatic), Err(Refusal::WrongOrigin));
        let focus_request = v.request_focus(id, Origin::Assistive)?;
        assert_eq!(gate.admit(focus_request, id, o).err(), Some(Refusal::NoAction));
        let wrong = control(&v, Widget::GapDown)?;
        assert_eq!(gate.admit(request, wrong, o).err(), Some(Refusal::Stale));
        let accepted = gate.admit(request, id, o)?;
        let publication = accepted.publication();
        assert_eq!(gate.admit(request, id, o).err(), Some(Refusal::Busy));
        let waiting = view(&mut gate, o)?;
        assert_eq!(waiting.observation(), Some(o));
        assert!(waiting.controls().iter().all(|c| !c.enabled));
        assert_eq!(accepted.redeem(o)?, Options::new(Source::ActiveLayer, 5)?);
        assert!(!gate.finish(publication, 8));
        assert!(gate.finish(publication, 7));
        assert!(!gate.finish(publication, 7));
        let old = view(&mut gate, o)?;
        assert_eq!(old.observation(), None);
        let newer = observed(7, NonZeroU64::new(2).ok_or(Refusal::Exhausted)?, Source::ActiveLayer, 5, true)?;
        let fresh = view(&mut gate, newer)?;
        assert_eq!(fresh.observation(), Some(newer));
        assert_eq!(gate.admit(request, id, newer).err(), Some(Refusal::Stale));
        Ok(())
    }

    #[test]
    fn reference_disappears_and_revoked_focus_cannot_act() -> Result<(), Refusal> {
        let mut gate = Gate::default();
        let o = observed(7, NonZeroU64::MIN, Source::Automatic, 3, true)?;
        let v = view(&mut gate, o)?;
        let id = control(&v, Widget::Reference)?;
        let request = v.activate(id, Origin::Keyboard)?;
        let accepted = gate.admit(request, id, o)?;
        assert_eq!(accepted.redeem(Observation { has_reference: false, ..o }), Err(Refusal::Stale));
        let waiting = view(&mut gate, o)?;
        assert!(waiting.controls().iter().all(|c| !c.enabled));
        gate.revoke();
        assert_eq!(gate.admit(request, id, o).err(), Some(Refusal::Busy));
        Ok(())
    }
}
