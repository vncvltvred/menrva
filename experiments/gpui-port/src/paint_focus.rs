//! Per-control registration for mounted paint studies. Both passes use
//! the real child builders. Only the shell owns handles and redemption.
use super::{Action, Error, Host, Presentation, State, Widgets, inactive};
use crate::{
    focus_accessibility::{Control, FocusId, Role, Scope},
    layout::Panel,
    native_focus::{Access, Dispatch, FocusColours, NativeFocus, Presentation as Appearance},
    paint_controls::{Buttons, Group},
    panel_focus_contribution::{self as frame, Activated, BoundPanel, Contribution, Entry, PanelStamp},
    science_studio::Action as StudyAction,
};
use gpui::{App, Context, Div, FocusHandle, Stateful, div, prelude::*, rgb};
use std::{
    cell::{Cell, RefCell},
    hash::{DefaultHasher, Hash, Hasher},
    rc::{Rc, Weak},
};

#[derive(Debug)]
pub enum FocusError {
    Host(Error),
    Registry(frame::Error),
    Stale,
}

pub(crate) type Builder<'a> = dyn Fn(Div, String, String, Choice) -> Stateful<Div> + 'a;

// A Choice is constructed inside the original widget, never from a label,
// array index, key event, swatch code, or currently active document.
pub(crate) struct Choice(Payload);
enum Payload {
    Inspect(Action),
    Science(StudyAction),
}

impl Choice {
    pub(in crate::paint_controls) fn inspect(action: Action) -> Self {
        Self(Payload::Inspect(action))
    }
    pub(crate) fn study(action: StudyAction) -> Self {
        Self(Payload::Science(action))
    }

    fn target(&self) -> Option<Panel> {
        match &self.0 {
            Payload::Science(_) => Some(Panel::ScientificStudy),
            Payload::Inspect(a) if inactive(a) => None,
            Payload::Inspect(
                Action::Toggle(
                    Group::Library | Group::Dynamics | Group::Shape | Group::Grain | Group::Oil | Group::Wet,
                )
                | Action::LibraryPage(_)
                | Action::Textures(_),
            ) => Some(Panel::Brush),
            Payload::Inspect(_) => Some(Panel::Colour),
        }
    }

    fn identity(&self, stamp: PanelStamp, key: &str) -> (FocusId, &'static str) {
        let family = match &self.0 {
            Payload::Inspect(Action::Toggle(_)) => "paint.group",
            Payload::Inspect(_) => "paint.preview",
            Payload::Science(StudyAction::Fold(_)) => "study.group",
            Payload::Science(StudyAction::Areas(_)) => "study.area",
            Payload::Science(StudyAction::Ground(_)) => "study.ground",
            Payload::Science(StudyAction::ReferenceMode(_)) => "study.reference_mode",
            Payload::Science(StudyAction::ContextGrounds(_)) => "study.context_grounds",
            Payload::Science(StudyAction::ContextSize(_)) => "study.context_size",
            Payload::Science(StudyAction::Read(_)) => "study.sample",
        };
        // For focus continuity only. A duplicate key/hash rejects the
        // entire contribution. Neither this ID nor a label grants authority.
        let mut hash = DefaultHasher::new();
        (family, key).hash(&mut hash);
        (FocusId { owner: stamp.owner, control: hash.finish() }, family)
    }
}

/// Move through the shell's heterogeneous Action and Routed variants.
/// No public constructor, cloning, or late resolution of a domain action.
pub struct PaintActivation {
    view: Weak<View>,
    id: FocusId,
    choice: Choice,
}

pub struct Mounted {
    pub view: Rc<View>,
    pub contribution: Contribution<PaintActivation>,
}

/// These two slots live on the exact presentation, not the document.
/// A same-document remount must also invalidate a retained old callback.
#[derive(Default)]
pub(super) struct Publications {
    inspector: RefCell<Weak<View>>,
    science: RefCell<Weak<View>>,
}

impl Publications {
    fn slot(&self, panel: Panel) -> Option<&RefCell<Weak<View>>> {
        match panel {
            Panel::Colour | Panel::Brush => Some(&self.inspector),
            Panel::ScientificStudy => Some(&self.science),
            _ => None,
        }
    }
}

pub struct View {
    panel: Panel,
    stamp: PanelStamp,
    retired: Cell<bool>,
    count: usize,
}

impl View {
    pub fn panel(&self) -> Panel {
        self.panel
    }
    pub fn stamp(&self) -> PanelStamp {
        self.stamp
    }

    fn build(
        panel: Panel,
        stamp: PanelStamp,
        tab_base: u32,
        publications: &Publications,
        buttons: Vec<(String, String, Choice)>,
    ) -> Result<Mounted, FocusError> {
        let slot = publications.slot(panel).ok_or(FocusError::Stale)?;
        slot.take();
        let view = Rc::new(Self { panel, stamp, retired: Cell::new(false), count: buttons.len() });
        let mut entries = Vec::with_capacity(buttons.len());
        for (order, (key, label, choice)) in buttons.into_iter().enumerate() {
            if choice.target() != Some(panel) || key.is_empty() {
                return Err(FocusError::Stale);
            }
            let (id, label_key) = choice.identity(stamp, &key);
            let tab_order = u32::try_from(order).map_err(|_| FocusError::Registry(frame::Error::OrderExhausted(id)))?;
            entries.push(Entry {
                control: Control {
                    id,
                    scope: Scope::Workspace,
                    role: Role::Button,
                    label_key,
                    label,
                    tab_order,
                    visible: true,
                    enabled: true,
                },
                activation: Some(PaintActivation { view: Rc::downgrade(&view), id, choice }),
            });
        }
        let contribution =
            Contribution::new(panel, stamp, Scope::Workspace, tab_base, entries).map_err(FocusError::Registry)?;
        slot.replace(Rc::downgrade(&view));
        Ok(Mounted { view, contribution })
    }

    /// Called on actual removal or final disposal, including externally
    /// retained views. A modal cover by itself does not retire a panel.
    pub fn retire(&self) {
        self.retired.set(true);
    }

    fn issued(&self, publications: &Publications) -> bool {
        !self.retired.get()
            && publications.slot(self.panel).is_some_and(|slot| std::ptr::eq(slot.borrow().as_ptr(), self))
    }

    fn take(&self, publications: &Publications, activated: Activated<PaintActivation>) -> Result<Payload, FocusError> {
        let Activated { panel, stamp, control, action } = activated;
        if !self.issued(publications)
            || !std::ptr::eq(action.view.as_ptr(), self)
            || panel != self.panel
            || stamp != self.stamp
            || control != action.id
            || action.choice.target() != Some(panel)
        {
            return Err(FocusError::Stale);
        }
        Ok(action.choice.0)
    }
}

impl Presentation {
    fn ready(&self, host: &mut Host<'_>, panel: Panel, app: &App) -> Result<&Widgets, FocusError> {
        self.verify(host).map_err(FocusError::Host)?;
        let widgets = self.widgets.as_ref().ok_or(FocusError::Stale)?;
        let inspector = widgets.inspector.read(app);
        if !self.supports(panel)
            || self.state != State::Idle
            || !inspector.preview_only
            || inspector.pending
            || widgets.studio.read(app).pending()
        {
            return Err(FocusError::Stale);
        }
        Ok(widgets)
    }

    /// Publish once for each changed, visible panel. Retain the contribution
    /// and exact View for ordinary repaints so held keys survive unchanged.
    pub fn prepare(
        &self,
        mut host: Host<'_>,
        panel: Panel,
        stamp: PanelStamp,
        tab_base: u32,
        app: &App,
    ) -> Result<Mounted, FocusError> {
        let widgets = self.ready(&mut host, panel, app)?;
        let buttons = RefCell::new(Vec::new());
        // Collect from this exact fold/page, without installing handlers.
        let _ = widgets.content(panel, app, &|base, key, label, choice| {
            let placeholder = base.id(key.clone());
            buttons.borrow_mut().push((key, label, choice));
            placeholder
        });
        View::build(panel, stamp, tab_base, &self.publications, buttons.into_inner())
    }
}

impl Widgets {
    fn content(&self, panel: Panel, app: &App, build: &Builder<'_>) -> Stateful<Div> {
        if panel == Panel::ScientificStudy {
            self.studio.read(app).content(div().id("science-studio"), &Buttons::Shared(build))
        } else {
            self.inspector.read(app).content(div().id("paint-inspector"), &Buttons::Shared(build))
        }
    }
}

pub struct Route<'a, 'cx, T> {
    pub focus: &'a NativeFocus,
    pub access: Access<T>,
    pub dispatch: Dispatch<T>,
    pub cx: &'a Context<'cx, T>,
}

impl View {
    /// Retention hint only. Admission always verifies the live driver.
    pub fn current(&self, presentation: &Presentation) -> bool {
        self.issued(&presentation.publications)
            && presentation.state == State::Idle
            && presentation.owner.attached()
            && presentation.binding.live(presentation.stamp.token())
    }

    pub fn render<T: 'static>(
        &self,
        presentation: &Presentation,
        mut host: Host<'_>,
        bound: &BoundPanel<FocusHandle>,
        route: Route<'_, '_, T>,
    ) -> Result<Div, FocusError> {
        let widgets = presentation.ready(&mut host, self.panel, route.cx)?;
        if !self.current(presentation)
            || bound.stamp() != self.stamp
            || bound.panel() != self.panel
            || bound.scope() != Scope::Workspace
            || route.focus.scope() != Scope::Workspace
            || bound.event_stamp() != route.focus.stamp()
            || bound.focus_handles().len() != self.count
        {
            return Err(FocusError::Stale);
        }
        let colors = presentation.colors;
        let count = Cell::new(0);
        let failure = Cell::new(None);
        let body = widgets.content(self.panel, route.cx, &|base, key, label, choice| {
            let (id, family) = choice.identity(self.stamp, &key);
            let draw = || {
                let binding = bound.binding(id).ok_or(frame::Error::MissingBinding(id))?;
                let live = route.focus.binding(id).ok_or(frame::Error::MissingBinding(id))?;
                if choice.target() != Some(self.panel)
                    || binding.control.label_key != family
                    || binding.control.label != label
                    || binding.handle.is_none()
                    || binding.handle != live.handle
                    || binding.stamp != live.stamp
                    || binding.control != live.control
                {
                    return Err(frame::Error::WrongBinding(id));
                }
                let appearance = Appearance {
                    role: gpui::Role::Button,
                    selected: None,
                    disabled_description: None,
                    colours: FocusColours { normal_edge: colors.divider, focused_edge: colors.focus },
                };
                frame::native::decorate(base, bound, id, appearance, route.access, route.dispatch.clone(), route.cx)
            };
            match draw() {
                Ok(button) => {
                    count.set(count.get() + 1);
                    button
                }
                Err(error) => {
                    failure.set(Some(error));
                    div().id(key)
                }
            }
        });
        if let Some(error) = failure.get() {
            return Err(FocusError::Registry(error));
        }
        if count.get() != self.count {
            return Err(FocusError::Stale);
        }
        let container = div().flex().flex_col().h_full().min_h_0().min_w_0().bg(rgb(colors.surface));
        Ok(if self.panel == Panel::ScientificStudy {
            container.child(body)
        } else {
            container
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(colors.secondary))
                        .child("Read-only study · brush and paint changes unavailable"),
                )
                .child(div().flex_1().min_h_0().child(body))
        })
    }

    /// Called only with the original action moved from the central frame.
    /// Invalidate both contributions even on local navigation (e.g. folds).
    pub fn activate(
        &self,
        presentation: &mut Presentation,
        mut host: Host<'_>,
        activated: Activated<PaintActivation>,
        cx: &mut Context<Presentation>,
    ) -> Result<(), FocusError> {
        let payload = self.take(&presentation.publications, activated)?;
        let widgets = presentation.ready(&mut host, self.panel, cx)?;
        match payload {
            Payload::Inspect(action) => widgets.inspector.update(cx, |view, cx| view.act(&action, cx)),
            Payload::Science(action) => widgets.studio.update(cx, |view, cx| {
                view.act(action, cx);
                cx.notify();
            }),
        }
        presentation.publications = Publications::default();
        cx.notify();
        Ok(())
    }
}

#[cfg(test)]
mod widget_tests {
    use super::*;
    use crate::{
        brush_panel::BrushPanel,
        canvas_adapter::CanvasInputOwner,
        colour_panel::{Channel, ColourIntent, ColourPanel},
        paint_controls::{BrushReadout, Inspector, Pane},
        panel_chrome::PanelTokens,
        science_studio::{Host as StudyHost, Inputs, ScienceStudio},
    };
    use std::sync::mpsc::sync_channel;

    #[test]
    fn real_widget_builders_offer_only_preview_navigation_and_readings() -> Result<(), String> {
        let session = menrva_core::CanvasSession::new(8, 8);
        let (_owner, token) = CanvasInputOwner::new(session.clone(), 8, 16).map_err(|e| format!("{e:?}"))?;
        let before = (session.color(), session.edits(), session.current_brush());
        let mut colour = ColourPanel::read(&session, None).map_err(|e| e.to_string())?;
        colour.apply(&session, ColourIntent::Channel(Channel::Red, 100)).map_err(|e| e.to_string())?;
        let brush = BrushReadout::new(&BrushPanel::read(&session), Vec::new().into());
        let seen = RefCell::new(Vec::new());
        let build = |base: Div, key: String, label: String, choice: Choice| {
            seen.borrow_mut().push((label, choice));
            base.id(key)
        };
        for (panel, pane, group, expected) in [
            (Panel::Colour, Pane::Colour(Box::new(colour.view().clone())), Group::Channels, "Discard"),
            (Panel::Brush, Pane::Brush(Box::new(brush)), Group::Oil, "Live oil"),
        ] {
            let (send, recv) = sync_channel(1);
            let mut inspector = Inspector::new(token, 1, pane, send);
            inspector.preview_only = true;
            inspector.group = Some(group);
            let _ = inspector.content(div().id("paint-inspector"), &Buttons::Shared(&build));
            let entries = seen.take();
            assert!(entries.iter().any(|(label, _)| label == expected));
            assert!(entries.iter().all(|(label, choice)| !label.is_empty() && choice.target() == Some(panel)));
            assert!(recv.try_recv().is_err());
        }
        let (_host, port) = StudyHost::open(Inputs {
            session: &session,
            token,
            colour: Some(&colour),
            reference_index: 0,
            chosen_pixel: None,
        });
        let studio = ScienceStudio::new(port, PanelTokens::DARK);
        let _ = studio.content(div().id("science-studio"), &Buttons::Shared(&build));
        let entries = seen.take();
        assert!(entries.iter().any(|(label, _)| label == "Value and contrast"));
        assert!(entries.iter().all(|(_, choice)| choice.target() == Some(Panel::ScientificStudy)));
        assert!(!studio.pending());
        assert_eq!(before, (session.color(), session.edits(), session.current_brush()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        brush_panel::BrushIntent, colour_panel::ColourIntent, focus_accessibility::OwnerEpoch, science_studio::Study,
    };
    use std::num::NonZeroU64;

    fn stamp() -> PanelStamp {
        PanelStamp { owner: OwnerEpoch(NonZeroU64::MIN), publication: NonZeroU64::MIN }
    }

    fn colour(choice: Choice, publications: &Publications) -> Result<Mounted, FocusError> {
        View::build(
            Panel::Colour,
            stamp(),
            42,
            publications,
            vec![("swatch-0-2-128".into(), "Earth swatch 3 · RGB #000080".into(), choice)],
        )
    }

    #[test]
    fn refuse_authoring_cross_panel_and_duplicate_keys_before_registration() {
        let publications = Publications::default();
        for action in [
            Action::from(ColourIntent::Apply),
            Action::from(ColourIntent::ApplyClipped),
            Action::from(BrushIntent::BeginStudio),
            Action::from(BrushIntent::LiveOil(None)),
            Action::from(BrushIntent::Size(1.)),
            Action::from(BrushIntent::Wet(None)),
        ] {
            assert!(Choice::inspect(action).target().is_none());
        }
        assert!(colour(Choice::inspect(Action::LibraryPage(2)), &publications).is_err());
        assert!(colour(Choice::study(StudyAction::Read(Study::Cell([1, 2]))), &publications).is_err());
        let fold = || ("grain".into(), "Grain".into(), Choice::inspect(Action::Toggle(Group::Grain)));
        assert!(matches!(
            View::build(Panel::Brush, stamp(), 0, &publications, vec![fold(), fold()]),
            Err(FocusError::Registry(frame::Error::DuplicateIdentity(_)))
        ));
    }

    #[test]
    fn registration_keeps_accessible_names_and_is_bound_to_the_exact_pair() -> Result<(), FocusError> {
        let publications = Publications::default();
        let mount = || colour(Choice::inspect(Action::from(ColourIntent::Swatch(2))), &publications);
        for case in 0..6 {
            let Mounted { view, contribution } = mount()?;
            let id = {
                let control = contribution.controls().next().ok_or(FocusError::Stale)?;
                assert_eq!(control.label, "Earth swatch 3 · RGB #000080");
                assert_eq!(control.tab_order, 42);
                control.id
            };
            // Inspect the original moved value independently of window dispatch.
            let mut slot = None;
            let _wrapped = contribution.map_activation(|action| slot = Some(action));
            let mut receipt =
                Activated { panel: Panel::Colour, stamp: stamp(), control: id, action: slot.ok_or(FocusError::Stale)? };
            match case {
                0 => assert!(mount()?.view.take(&publications, receipt).is_err()),
                1 => assert!(view.take(&Publications::default(), receipt).is_err()),
                2 => {
                    receipt.control.control ^= 1;
                    assert!(view.take(&publications, receipt).is_err());
                }
                3 => {
                    let _replacement = mount()?;
                    assert!(view.take(&publications, receipt).is_err());
                }
                4 => {
                    view.retire();
                    assert!(view.take(&publications, receipt).is_err());
                }
                _ => assert!(matches!(
                    view.take(&publications, receipt)?,
                    Payload::Inspect(Action::Send(crate::paint_controls::Intent::Colour(ColourIntent::Swatch(2))))
                )),
            }
        }
        Ok(())
    }

    #[test]
    fn all_reference_modes_have_distinct_receipts_and_reject_replaced_views() -> Result<(), FocusError> {
        use menrva_core::ViewStudy;
        let bank = Publications::default();
        let make = || {
            let entries = ViewStudy::ALL
                .into_iter()
                .map(|mode| {
                    (
                        format!("reference-mode-{}", mode as u8),
                        mode.label().to_owned(),
                        Choice::study(StudyAction::ReferenceMode(mode)),
                    )
                })
                .collect();
            View::build(Panel::ScientificStudy, stamp(), 10, &bank, entries)
        };
        let Mounted { view, contribution } = make()?;
        let ids: Vec<_> = contribution.controls().map(|c| c.id).collect();
        assert_eq!(ids.len(), ViewStudy::ALL.len());
        let mut receipts = Vec::new();
        let _wrapped = contribution.map_activation(|action| receipts.push(action));
        let mut pairs = ids.into_iter().zip(receipts).zip(ViewStudy::ALL);
        let ((id, action), mode) = pairs.next().ok_or(FocusError::Stale)?;
        let event = |control, action| Activated { panel: Panel::ScientificStudy, stamp: stamp(), control, action };
        assert!(
            matches!(view.take(&bank,event(id,action))?,Payload::Science(StudyAction::ReferenceMode(m)) if m==mode)
        );
        let _replacement = make()?;
        for ((id, action), _) in pairs {
            assert!(view.take(&bank, event(id, action)).is_err());
        }
        Ok(())
    }

    #[test]
    fn distinct_study_controls_keep_their_meaning_when_folds_change() -> Result<(), FocusError> {
        use crate::science_studio::Areas;
        let area = || ("Centre".into(), "Centre".into(), Choice::study(StudyAction::Areas(Areas::Centre)));
        let sample =
            || ("Centre".into(), "Read Centre · 0, 0".into(), Choice::study(StudyAction::Read(Study::Cell([0, 0]))));
        let make = |buttons| View::build(Panel::ScientificStudy, stamp(), 0, &Publications::default(), buttons);
        let a = make(vec![sample(), area()])?;
        let b = make(vec![area()])?;
        assert_eq!(a.contribution.controls().nth(1).map(|c| c.id), b.contribution.controls().next().map(|c| c.id));
        Ok(())
    }
}
