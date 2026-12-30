//! Canvas toolbar projection and explicit intent only. The underlying app
//! command owner executes once; this module does not synthesize key events,
//! change tool state, or invoke any command or core method.

use crate::{
    command_palette_model::{self as palette, CommandId, Disabled, Host, KeyIntent, Target},
    studio_status::{StatusStamp, Tool},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarAction {
    Paint,
    Erase,
    Smudge,
    Undo,
    Redo,
    Fit,
    Selection,
    Transform,
}

impl ToolbarAction {
    pub const ALL: [Self; 8] =
        [Self::Paint, Self::Erase, Self::Smudge, Self::Undo, Self::Redo, Self::Fit, Self::Selection, Self::Transform];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Paint => "paint",
            Self::Erase => "erase",
            Self::Smudge => "smudge",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::Fit => "fit",
            Self::Selection => "selection",
            Self::Transform => "transform",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Paint => "Paint",
            Self::Erase => "Erase",
            Self::Smudge => "Smudge",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::Fit => "Fit",
            Self::Selection => "Selection",
            Self::Transform => "Transform",
        }
    }

    /// Exact existing command catalogue identity and expected typed target.
    /// Shipping Smudge has no KeyIntent/catalogue entry. Its separately
    /// qualified toolbar host route must implement actual desktop semantics.
    fn catalog(self) -> Option<(&'static str, Target)> {
        let (id, key) = match self {
            Self::Paint => ("tool.paint", KeyIntent::Paint),
            Self::Erase => ("tool.erase", KeyIntent::Erase),
            Self::Undo => ("history.undo", KeyIntent::Undo),
            Self::Redo => ("history.redo", KeyIntent::Redo),
            Self::Fit => ("view.fit", KeyIntent::FitView),
            Self::Selection => ("tool.selection", KeyIntent::Selection),
            Self::Transform => ("tool.transform", KeyIntent::Transform),
            Self::Smudge => return None,
        };
        Some((id, Target::Key(key)))
    }

    pub fn selected(self, tool: Option<Tool>) -> bool {
        matches!(
            (self, tool),
            (Self::Paint, Some(Tool::Paint)) | (Self::Erase, Some(Tool::Erase)) | (Self::Smudge, Some(Tool::Smudge))
        )
    }

    fn route(self) -> Result<ToolbarTarget, ToolbarDisabled> {
        match self.catalog() {
            Some((id, target)) => {
                let row = palette::CATALOG
                    .iter()
                    .find(|row| row.id.as_str() == id && row.target == target)
                    .ok_or(ToolbarDisabled::CatalogMismatch)?;
                Ok(ToolbarTarget::Catalog { id: row.id, target })
            }
            None => Ok(ToolbarTarget::Smudge),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarTarget {
    Catalog {
        id: CommandId,
        target: Target,
    },
    /// Host must finish/keep the previous mode, choose real Smudge and apply
    /// the associated library/feedback semantics. No direct set_tool fallback.
    Smudge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarDisabled {
    NoDocument,
    AwaitingObservation,
    Stale,
    NotReady,
    CatalogMismatch,
    Palette(Disabled),
    SmudgeRouteUnavailable,
}

impl ToolbarDisabled {
    pub fn label(self) -> &'static str {
        match self {
            Self::NoDocument => "No artwork open",
            Self::AwaitingObservation => "Awaiting artwork state",
            Self::Stale => "Artwork state changed",
            Self::NotReady => "Canvas input or another mode owns the commands",
            Self::CatalogMismatch => "Exact command identity unavailable",
            Self::Palette(reason) => reason.label(),
            Self::SmudgeRouteUnavailable => "Native Smudge route not qualified",
        }
    }
}

/// Real toolbar route qualification only, separate from execution. The
/// default Smudge route is unavailable, since the existing palette does
/// not provide it. A host implements this only once it owns actual Smudge.
pub trait ToolbarHost<Owner>: Host<Owner> {
    fn supports_smudge(&self, _owner: Owner) -> bool {
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolbarObservation {
    pub stamp: StatusStamp,
    /// Actual active tool/mode, not last requested button.
    pub tool: Option<Tool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolbarIntent {
    pub stamp: StatusStamp,
    pub action: ToolbarAction,
    pub target: ToolbarTarget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolbarRow {
    pub action: ToolbarAction,
    pub selected: bool,
    pub availability: Result<ToolbarIntent, ToolbarDisabled>,
}

#[derive(Debug, Clone, Copy)]
pub struct Admission {
    /// Current active document generation/request identity. Never copy the
    /// stamp from a returned observation as the expected identity.
    pub expected: Option<StatusStamp>,
    pub observed: Option<ToolbarObservation>,
    /// Owner-qualified canvas input/command/modal/focus readiness; use the
    /// existing native coordinator rather than inventing a parallel gate.
    pub ready: bool,
}

impl Admission {
    fn current(self) -> Result<ToolbarObservation, ToolbarDisabled> {
        let expected = self.expected.ok_or(ToolbarDisabled::NoDocument)?;
        let observed = self.observed.ok_or(ToolbarDisabled::AwaitingObservation)?;
        if expected != observed.stamp {
            return Err(ToolbarDisabled::Stale);
        }
        Ok(observed)
    }

    pub fn row<Owner: Copy>(self, action: ToolbarAction, owner: Owner, host: &impl ToolbarHost<Owner>) -> ToolbarRow {
        let selected = self.current().ok().is_some_and(|sample| action.selected(sample.tool));
        let availability = self.current().and_then(|sample| {
            if !self.ready {
                return Err(ToolbarDisabled::NotReady);
            }
            let target = action.route()?;
            match target {
                ToolbarTarget::Catalog { id, .. } => {
                    let command = palette::command(id).ok_or(ToolbarDisabled::CatalogMismatch)?;
                    palette::availability(host, owner, command).map_err(ToolbarDisabled::Palette)?;
                }
                ToolbarTarget::Smudge if !host.supports_smudge(owner) => {
                    return Err(ToolbarDisabled::SmudgeRouteUnavailable);
                }
                ToolbarTarget::Smudge => {}
            }
            Ok(ToolbarIntent { stamp: sample.stamp, action, target })
        });
        ToolbarRow { action, selected, availability }
    }

    pub fn rows<Owner: Copy>(
        self,
        owner: Owner,
        host: &impl ToolbarHost<Owner>,
    ) -> [ToolbarRow; ToolbarAction::ALL.len()] {
        ToolbarAction::ALL.map(|action| self.row(action, owner, host))
    }

    /// At activation, reproject the *current* owner observations and command
    /// availability. This deliberately returns a target only; the shared
    /// host/focus event gate owns one-shot dispatch and its action receipt.
    pub fn admit<Owner: Copy>(
        self,
        captured: ToolbarIntent,
        owner: Owner,
        host: &impl ToolbarHost<Owner>,
    ) -> Result<ToolbarTarget, ToolbarDisabled> {
        let fresh = self.row(captured.action, owner, host).availability?;
        if fresh != captured {
            return Err(ToolbarDisabled::Stale);
        }
        Ok(fresh.target)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarEvent {
    Activate(ToolbarIntent),
    OpenOverflow,
    DismissOverflow,
}

/// Logical-width planning. Keep a single explicit overflow destination for
/// the rest of the same command inventory instead of duplicating buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolbarGeometry {
    pub width: u32,
    pub inline_count: usize,
    pub overflow: bool,
}

impl ToolbarGeometry {
    pub const SLOT: u32 = 100;
    pub const OVERFLOW_MIN: u32 = 44;

    pub fn for_width(width: u32) -> Self {
        let all = ToolbarAction::ALL.len();
        let reserved = Self::SLOT.saturating_mul(u32::try_from(all).unwrap_or(u32::MAX));
        if width >= reserved {
            Self { width, inline_count: all, overflow: false }
        } else {
            let available = width.saturating_sub(Self::OVERFLOW_MIN) / Self::SLOT;
            Self { width, inline_count: usize::try_from(available).unwrap_or(0).min(all), overflow: true }
        }
    }

    pub fn inline(self, rows: &[ToolbarRow]) -> impl Iterator<Item = &ToolbarRow> {
        rows.iter().take(self.inline_count)
    }

    pub fn hidden(self, rows: &[ToolbarRow]) -> impl Iterator<Item = &ToolbarRow> {
        rows.iter().skip(self.inline_count)
    }

    pub const fn trigger_fits(self) -> bool {
        self.overflow && self.width >= Self::OVERFLOW_MIN
    }
}

// --- Native presentation, compiled by the GPUI experiment ---
pub mod native {
    use super::*;
    use crate::panel_chrome::PanelTokens;
    use gpui::{Context, Role, Toggled, Window, div, prelude::*, px, rgb};
    use std::rc::Rc;

    pub type Dispatch<T> = Rc<dyn Fn(&mut T, ToolbarEvent, &mut Window, &mut Context<T>)>;

    fn button<T: 'static>(
        row: ToolbarRow,
        tokens: PanelTokens,
        inline: bool,
        dispatch: Dispatch<T>,
        cx: &Context<T>,
    ) -> impl IntoElement {
        let id = format!("canvas-toolbar-{}", row.action.key());
        let mut element = div()
            .id(id.clone())
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(row.action.label())
            .min_h(px(44.0))
            .min_w(px(44.0))
            .flex()
            .flex_col()
            .justify_center()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(rgb(if row.selected { tokens.focus } else { tokens.divider }))
            .bg(rgb(tokens.recessed))
            .text_color(rgb(if row.availability.is_ok() { tokens.text } else { tokens.secondary }))
            .child(div().text_sm().child(row.action.label()));
        if matches!(row.action, ToolbarAction::Paint | ToolbarAction::Erase | ToolbarAction::Smudge) {
            element = element.aria_toggled(if row.selected { Toggled::True } else { Toggled::False });
        }
        if inline {
            // Allow measured labels/reasons to wrap; width reservation comes
            // from the same geometry that partitions visible and overflow.
            element = element.w(px(ToolbarGeometry::SLOT as f32)).flex_shrink_0();
        } else {
            element = element.w_full().flex_shrink_0();
        }
        match row.availability {
            Ok(intent) => {
                element = element.cursor_pointer().on_click(cx.listener(move |view, _, window, cx| {
                    dispatch(view, ToolbarEvent::Activate(intent), window, cx);
                }));
            }
            Err(reason) => {
                element = element
                    .aria_description(reason.label())
                    .child(div().text_xs().text_color(rgb(tokens.secondary)).child(reason.label()));
            }
        }
        element
    }

    /// No native keymap or focus installation: the native focus owner
    /// routes local events into the same single callback and revalidation.
    pub fn toolbar<T: 'static>(
        rows: &[ToolbarRow],
        geometry: ToolbarGeometry,
        overflow_open: bool,
        tokens: PanelTokens,
        dispatch: Dispatch<T>,
        cx: &Context<T>,
    ) -> impl IntoElement {
        let mut bar = div()
            .id("canvas-toolbar")
            .role(Role::Toolbar)
            .accessibility_id("canvas-toolbar")
            .aria_label("Canvas tools and commands")
            .min_w_0()
            .flex()
            .items_start()
            .bg(rgb(tokens.surface));
        for &row in geometry.inline(rows) {
            bar = bar.child(button(row, tokens, true, Rc::clone(&dispatch), cx));
        }
        if geometry.trigger_fits() {
            bar = bar.child(
                div()
                    .id("canvas-toolbar-more")
                    .role(Role::Button)
                    .accessibility_id("canvas-toolbar-more")
                    .aria_label("More canvas tools")
                    .aria_expanded(overflow_open)
                    .w(px(ToolbarGeometry::OVERFLOW_MIN as f32))
                    .min_h(px(44.0))
                    .flex_shrink_0()
                    .flex()
                    .justify_center()
                    .items_center()
                    .text_sm()
                    .text_color(rgb(tokens.text))
                    .cursor_pointer()
                    .on_click(cx.listener(move |view, _, window, cx| {
                        dispatch(
                            view,
                            if overflow_open { ToolbarEvent::DismissOverflow } else { ToolbarEvent::OpenOverflow },
                            window,
                            cx,
                        );
                    }))
                    .child("More"),
            );
        }
        bar
    }

    /// Mount only while overflow is opened by the owner. Caller bounds this
    /// temporary surface by actual available logical body width/height.
    pub fn overflow<T: 'static>(
        rows: &[ToolbarRow],
        geometry: ToolbarGeometry,
        overlay_size: (u32, u32),
        tokens: PanelTokens,
        dispatch: Dispatch<T>,
        cx: &Context<T>,
    ) -> impl IntoElement {
        let mut list = div()
            .id("canvas-toolbar-overflow")
            .role(Role::Group)
            .accessibility_id("canvas-toolbar-overflow")
            .aria_label("More canvas tools")
            .w(px(overlay_size.0.min(320) as f32))
            .max_h(px(overlay_size.1.min(480) as f32))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1()
            .bg(rgb(tokens.surface))
            .border_1()
            .border_color(rgb(tokens.divider));
        for &row in geometry.hidden(rows) {
            list = list.child(button(row, tokens, false, Rc::clone(&dispatch), cx));
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeHost {
        context: palette::Context,
        supports: bool,
        smudge: bool,
        invokes: usize,
    }

    impl Host<u8> for FakeHost {
        fn context(&self, _: u8) -> palette::Context {
            self.context
        }
        fn supports(&self, _: u8, _: Target) -> bool {
            self.supports
        }
        fn invoke(&mut self, _: u8, _: Target) -> palette::Receipt {
            self.invokes += 1;
            palette::Receipt::Applied
        }
    }

    impl ToolbarHost<u8> for FakeHost {
        fn supports_smudge(&self, _: u8) -> bool {
            self.smudge
        }
    }

    fn ready(tool: Option<Tool>) -> Admission {
        let stamp = StatusStamp { generation: 1, sequence: 2 };
        Admission { expected: Some(stamp), observed: Some(ToolbarObservation { stamp, tool }), ready: true }
    }

    #[test]
    fn actual_catalog_inventory_and_uncatalogued_smudge_route() {
        let host = FakeHost {
            supports: true,
            smudge: true,
            context: palette::Context { can_undo: true, can_redo: true, ..Default::default() },
            ..Default::default()
        };
        let rows = ready(Some(Tool::Smudge)).rows(1, &host);
        let mut seen = std::collections::BTreeSet::new();
        for row in rows {
            assert!(seen.insert(row.action.key()));
            let expected = row.action.route();
            assert_eq!(row.availability.map(|intent| intent.target), expected);
            assert_eq!(row.selected, row.action == ToolbarAction::Smudge);
            if let Ok(ToolbarTarget::Catalog { id, target }) = expected {
                assert_eq!(palette::command(id).map(|command| command.target), Some(target));
            }
        }
        assert_eq!(seen.len(), ToolbarAction::ALL.len());
        assert_eq!(ToolbarAction::Smudge.route(), Ok(ToolbarTarget::Smudge));
        assert_eq!(host.invokes, 0);
    }

    #[test]
    fn host_and_history_conditions_are_authoritative() {
        let state = ready(Some(Tool::Erase));
        let mut host = FakeHost::default();
        assert!(state.row(ToolbarAction::Erase, 1, &host).selected);
        assert_eq!(
            state.row(ToolbarAction::Erase, 1, &host).availability,
            Err(ToolbarDisabled::Palette(Disabled::HostUnavailable))
        );
        assert_eq!(
            state.row(ToolbarAction::Smudge, 1, &host).availability,
            Err(ToolbarDisabled::SmudgeRouteUnavailable)
        );
        host.supports = true;
        assert_eq!(
            state.row(ToolbarAction::Undo, 1, &host).availability,
            Err(ToolbarDisabled::Palette(Disabled::NoUndo))
        );
        assert_eq!(
            state.row(ToolbarAction::Redo, 1, &host).availability,
            Err(ToolbarDisabled::Palette(Disabled::NoRedo))
        );
        host.context.can_undo = true;
        assert!(state.row(ToolbarAction::Undo, 1, &host).availability.is_ok());
        assert_eq!(host.invokes, 0);
    }

    #[test]
    fn selected_tool_is_observed_only_never_optimistic_or_inferred() {
        let host = FakeHost { supports: true, smudge: true, ..Default::default() };
        for tool in [Some(Tool::Paint), Some(Tool::Erase), Some(Tool::Smudge), Some(Tool::HostMode("Selection")), None]
        {
            let state = ready(tool);
            let rows = state.rows(1, &host);
            let selected = rows.into_iter().filter(|row| row.selected).map(|row| row.action).collect::<Vec<_>>();
            let expected = match tool {
                Some(Tool::Paint) => vec![ToolbarAction::Paint],
                Some(Tool::Erase) => vec![ToolbarAction::Erase],
                Some(Tool::Smudge) => vec![ToolbarAction::Smudge],
                _ => Vec::new(),
            };
            assert_eq!(selected, expected);
            if let Ok(intent) = state.row(ToolbarAction::Paint, 1, &host).availability {
                assert_eq!(state.admit(intent, 1, &host), Ok(intent.target));
                assert_eq!(state.observed.and_then(|observed| observed.tool), tool);
            }
        }
    }

    #[test]
    fn stale_no_document_not_ready_and_changed_host_refuse() -> Result<(), ToolbarDisabled> {
        let mut host = FakeHost { supports: true, ..Default::default() };
        let state = ready(Some(Tool::Paint));
        let intent = state.row(ToolbarAction::Erase, 1, &host).availability?;
        let changed = Admission { expected: Some(StatusStamp { generation: 2, sequence: 2 }), ..state };
        assert_eq!(changed.admit(intent, 1, &host), Err(ToolbarDisabled::Stale));
        assert!(!changed.row(ToolbarAction::Paint, 1, &host).selected);
        let no_document = Admission { expected: None, ..state };
        assert_eq!(no_document.admit(intent, 1, &host), Err(ToolbarDisabled::NoDocument));
        let awaiting = Admission { observed: None, ..state };
        assert_eq!(awaiting.admit(intent, 1, &host), Err(ToolbarDisabled::AwaitingObservation));
        let busy = Admission { ready: false, ..state };
        assert_eq!(busy.admit(intent, 1, &host), Err(ToolbarDisabled::NotReady));
        host.supports = false;
        assert_eq!(state.admit(intent, 1, &host), Err(ToolbarDisabled::Palette(Disabled::HostUnavailable)));
        assert_eq!(host.invokes, 0);
        Ok(())
    }

    #[test]
    fn overflow_partition_contains_each_action_exactly_once_and_handles_extremes() {
        let host = FakeHost::default();
        let rows = ready(None).rows(1, &host);
        for width in [0, 1, 43, 44, 63, 64, 99, 100, 143, 144, 320, 743, 744, 799, 800, 1600, u32::MAX] {
            let geometry = ToolbarGeometry::for_width(width);
            let inline = geometry.inline(&rows).map(|row| row.action).collect::<Vec<_>>();
            let hidden = geometry.hidden(&rows).map(|row| row.action).collect::<Vec<_>>();
            assert_eq!(inline.len() + hidden.len(), ToolbarAction::ALL.len());
            assert_eq!(inline.into_iter().chain(hidden).collect::<Vec<_>>(), ToolbarAction::ALL);
            assert_eq!(geometry.trigger_fits(), (ToolbarGeometry::OVERFLOW_MIN..800).contains(&width));
            if geometry.trigger_fits() {
                assert!(geometry.inline_count as u32 * ToolbarGeometry::SLOT + ToolbarGeometry::OVERFLOW_MIN <= width);
            }
        }
    }

    #[test]
    fn forged_target_or_replaced_identity_is_not_admitted() -> Result<(), ToolbarDisabled> {
        let host = FakeHost { supports: true, smudge: true, ..Default::default() };
        let state = ready(Some(Tool::Paint));
        let mut intent = state.row(ToolbarAction::Paint, 1, &host).availability?;
        intent.target = ToolbarTarget::Smudge;
        assert_eq!(state.admit(intent, 1, &host), Err(ToolbarDisabled::Stale));
        intent = state.row(ToolbarAction::Paint, 1, &host).availability?;
        let newer = StatusStamp { generation: 1, sequence: 3 };
        let replaced = Admission {
            expected: Some(newer),
            observed: Some(ToolbarObservation { stamp: newer, tool: Some(Tool::Erase) }),
            ready: true,
        };
        assert_eq!(replaced.admit(intent, 1, &host), Err(ToolbarDisabled::Stale));
        Ok(())
    }
}
