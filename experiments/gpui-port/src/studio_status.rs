//! Read-only studio status, never an engine, renderer, save or document owner.
//! A host supplies one identity-qualified sample; unavailable and stale
//! observations are not silently replaced with plausible-looking defaults.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusStamp {
    /// Host's active document/session generation (not a file name or path).
    pub generation: u64,
    /// Host's current status request sequence within that generation.
    pub sequence: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanvasDimensions {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Paint,
    Erase,
    Smudge,
    /// Only supply a named mode if the host actually owns and observes it.
    HostMode(&'static str),
}

impl Tool {
    pub fn label(self) -> Option<&'static str> {
        match self {
            Self::Paint => Some("Paint"),
            Self::Erase => Some("Erase"),
            Self::Smudge => Some("Smudge"),
            Self::HostMode(mode) if !mode.trim().is_empty() && !mode.chars().any(char::is_control) => Some(mode),
            Self::HostMode(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveActivity {
    /// No specific activity receipt was provided; not evidence of idle.
    Unknown,
    /// Owner actually observed an outstanding save.
    Saving,
    /// Owner actually observed a failed save; details stay with that owner.
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveRead {
    /// Bracket the receipt read with the actual CanvasSession::edits calls.
    /// If edits changed, the receipt cannot certify the current snapshot.
    pub edits_before: u64,
    pub edits_after: u64,
    pub edits_saved: Option<u64>,
    /// Optional baseline independently verified as the loaded on-disk
    /// revision by the application owner, not inferred from can_undo.
    pub loaded_saved_baseline: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveState {
    Unknown,
    Saved,
    Changed,
    NotConfirmed,
    Saving,
    Failed,
}

impl SaveState {
    pub fn from_read(read: Option<SaveRead>, activity: SaveActivity) -> Self {
        match activity {
            SaveActivity::Failed => return Self::Failed,
            SaveActivity::Saving => return Self::Saving,
            SaveActivity::Unknown => {}
        }
        let Some(read) = read else { return Self::Unknown };
        if read.edits_before != read.edits_after {
            return Self::NotConfirmed;
        }
        let receipt = read.edits_saved.or(read.loaded_saved_baseline);
        match receipt {
            Some(saved) if saved == read.edits_after => Self::Saved,
            Some(_) => Self::Changed,
            None => Self::NotConfirmed,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Save status unavailable",
            Self::Saved => "Saved",
            Self::Changed => "Unsaved changes",
            Self::NotConfirmed => "Save not confirmed",
            Self::Saving => "Saving…",
            Self::Failed => "Save failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasHealth {
    /// Host supplied a current CanvasInfo and it contained no draw error.
    NoDrawErrorReported,
    DrawErrorReported,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatusSample {
    pub stamp: StatusStamp,
    pub dimensions: Option<CanvasDimensions>,
    /// Real admitted viewport zoom ratio (1.0 means 100%), not display scale
    /// or CanvasInfo's fallback 1.0 when no view exists.
    pub zoom: Option<f32>,
    pub tool: Option<Tool>,
    pub save_read: Option<SaveRead>,
    pub save_activity: SaveActivity,
    pub health: CanvasHealth,
}

#[cfg(feature = "core-adapter")]
impl StatusSample {
    /// Only the serialized host reads CanvasSession; this adapter consumes
    /// its already-observed CanvasInfo. view_admitted must be independently
    /// known because CanvasInfo::zoom defaults to 1.0 before a view exists.
    pub fn from_canvas_info(
        stamp: StatusStamp,
        info: &menrva_core::CanvasInfo,
        view_admitted: bool,
        host_mode: Option<&'static str>,
        save_read: Option<SaveRead>,
        save_activity: SaveActivity,
    ) -> Self {
        let tool = host_mode.map(Tool::HostMode).unwrap_or(match info.tool {
            menrva_core::ToolKind::Paint => Tool::Paint,
            menrva_core::ToolKind::Erase => Tool::Erase,
            menrva_core::ToolKind::Smudge => Tool::Smudge,
        });
        Self {
            stamp,
            dimensions: Some(CanvasDimensions { width: info.width, height: info.height }),
            zoom: view_admitted.then_some(info.zoom),
            tool: Some(tool),
            save_read,
            save_activity,
            health: if info.error.is_some() {
                CanvasHealth::DrawErrorReported
            } else {
                CanvasHealth::NoDrawErrorReported
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    NoDocument,
    Awaiting,
    Stale,
    Current,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StudioStatus {
    pub freshness: Freshness,
    pub save: SaveState,
    pub dimensions: Option<String>,
    pub zoom: Option<String>,
    pub tool: Option<&'static str>,
    pub health: CanvasHealth,
}

impl StudioStatus {
    /// The caller supplies the *current* expected stamp, not the stamp from
    /// a returned async sample. Reject previous generations and request
    /// sequences rather than painting old document/save data as current.
    pub fn present(expected: Option<StatusStamp>, sample: Option<StatusSample>) -> Self {
        let freshness = match (expected, sample) {
            (None, _) => Freshness::NoDocument,
            (Some(_), None) => Freshness::Awaiting,
            (Some(expected), Some(sample)) if expected == sample.stamp => Freshness::Current,
            (Some(_), Some(_)) => Freshness::Stale,
        };
        let mut status = Self {
            freshness,
            save: SaveState::Unknown,
            dimensions: None,
            zoom: None,
            tool: None,
            health: CanvasHealth::Unknown,
        };
        if freshness == Freshness::Current
            && let Some(sample) = sample
        {
            status.save = SaveState::from_read(sample.save_read, sample.save_activity);
            status.dimensions = sample.dimensions.and_then(format_dimensions);
            status.zoom = sample.zoom.and_then(format_zoom);
            status.tool = sample.tool.and_then(Tool::label);
            status.health = sample.health;
        }
        status
    }

    pub fn fields(&self) -> Vec<StatusField> {
        match self.freshness {
            Freshness::NoDocument => return vec![StatusField::new("document", "Document", "No document", false)],
            Freshness::Awaiting => {
                return vec![StatusField::new("document", "Document", "Awaiting canvas status", false)];
            }
            Freshness::Stale => return vec![StatusField::new("document", "Document", "Updating canvas status", false)],
            Freshness::Current => {}
        }
        let unavailable = "Unavailable";
        let mut fields = vec![
            StatusField::new("save", "Save", self.save.label(), self.save == SaveState::Failed),
            StatusField::new("canvas", "Canvas", self.dimensions.as_deref().unwrap_or(unavailable), false),
            StatusField::new("zoom", "Zoom", self.zoom.as_deref().unwrap_or(unavailable), false),
            StatusField::new("tool", "Tool", self.tool.unwrap_or(unavailable), false),
        ];
        // Do not announce "Healthy" merely because no draw error was reported.
        if self.health == CanvasHealth::DrawErrorReported {
            fields.insert(0, StatusField::new("draw", "Canvas rendering", "Draw error reported", true));
        }
        fields
    }
}

pub fn format_dimensions(dimensions: CanvasDimensions) -> Option<String> {
    (dimensions.width > 0 && dimensions.height > 0).then(|| format!("{} × {} px", dimensions.width, dimensions.height))
}

pub fn format_zoom(zoom: f32) -> Option<String> {
    if !zoom.is_finite() || zoom <= 0.0 {
        return None;
    }
    let percent = f64::from(zoom) * 100.0;
    // Compact but never round a small positive zoom to zero or saturate a
    // huge value into a false number. Scientific format for extreme ratios.
    Some(if !(0.1..1_000_000.0).contains(&percent) {
        format!("{percent:.2e}%")
    } else if percent < 10.0 {
        format!("{percent:.1}%")
    } else {
        format!("{percent:.0}%")
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusField {
    pub key: &'static str,
    pub label: &'static str,
    pub value: String,
    pub warning: bool,
}

impl StatusField {
    fn new(key: &'static str, label: &'static str, value: &str, warning: bool) -> Self {
        Self { key, label, value: value.to_owned(), warning }
    }

    pub fn accessible_label(&self) -> String {
        format!("{}: {}", self.label, self.value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusGeometry {
    pub width: u32,
    pub compact: bool,
    pub details_fit: bool,
}

impl StatusGeometry {
    pub fn new(width: u32) -> Self {
        Self { width, compact: width < 720, details_fit: width >= 160 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusIntent {
    /// Owner-supplied real document/canvas details surface, not a synthetic
    /// command that claims to save, change zoom or activate a tool.
    OpenDetails,
}

// --- Native presentation, compiled by the GPUI experiment ---
pub mod native {
    use super::*;
    use crate::panel_chrome::PanelTokens;
    use gpui::{Context, Role, Window, div, prelude::*, px, rgb};
    use std::rc::Rc;

    pub type Dispatch<T> = Rc<dyn Fn(&mut T, StatusIntent, &mut Window, &mut Context<T>)>;

    /// Information first. Scrollable field strip retains every field even on
    /// narrow widths; a real optional details action is independent of it.
    /// The shell owns the measured status strip height, focus/scroll routing,
    /// and actual details surface. No fake zoom or save buttons.
    pub fn strip<T: 'static>(
        status: &StudioStatus,
        geometry: StatusGeometry,
        tokens: PanelTokens,
        open_details: Option<Dispatch<T>>,
        cx: &Context<T>,
    ) -> impl IntoElement {
        let mut content = div()
            .id("studio-status-fields")
            .role(Role::Group)
            .accessibility_id("studio-status-fields")
            .aria_label("Canvas status")
            .min_w_0()
            .flex_1()
            .flex()
            .items_center()
            .gap_3()
            .overflow_x_scroll();
        for field in status.fields() {
            let visible = if geometry.compact && !field.warning && field.value != "Unavailable" {
                field.value.clone()
            } else {
                field.accessible_label()
            };
            let id = format!("studio-status-{}", field.key);
            content = content.child(
                div()
                    .id(id.clone())
                    .role(if field.warning || field.key == "save" { Role::Status } else { Role::Label })
                    .accessibility_id(id)
                    .aria_label(field.accessible_label())
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(rgb(if field.warning { tokens.error } else { tokens.secondary }))
                    .child(visible),
            );
        }
        let mut strip = div()
            .id("studio-status-strip")
            .role(Role::Group)
            .accessibility_id("studio-status-strip")
            .aria_label("Studio status")
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .border_t_1()
            .border_color(rgb(tokens.divider))
            .bg(rgb(tokens.recessed))
            .child(content);
        if geometry.details_fit
            && let Some(dispatch) = open_details
        {
            strip = strip.child(
                div()
                    .id("studio-status-details")
                    .role(Role::Button)
                    .accessibility_id("studio-status-details")
                    .aria_label("Canvas status details")
                    .min_w(px(44.0))
                    .min_h(px(44.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(tokens.text))
                    .cursor_pointer()
                    .on_click(
                        cx.listener(move |view, _, window, cx| dispatch(view, StatusIntent::OpenDetails, window, cx)),
                    )
                    .child("Details"),
            );
        }
        strip
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(generation: u64, sequence: u64) -> StatusStamp {
        StatusStamp { generation, sequence }
    }

    fn sample(stamp: StatusStamp) -> StatusSample {
        StatusSample {
            stamp,
            dimensions: Some(CanvasDimensions { width: 2048, height: 1024 }),
            zoom: Some(1.25),
            tool: Some(Tool::Paint),
            save_read: Some(SaveRead {
                edits_before: 7,
                edits_after: 7,
                edits_saved: Some(7),
                loaded_saved_baseline: None,
            }),
            save_activity: SaveActivity::Unknown,
            health: CanvasHealth::NoDrawErrorReported,
        }
    }

    #[cfg(feature = "core-adapter")]
    #[test]
    fn core_info_adapter_does_not_use_unadmitted_zoom_or_revision_as_save_receipt() {
        let mut info = menrva_core::CanvasInfo {
            width: 32,
            height: 64,
            dpi: 300.0,
            tool: menrva_core::ToolKind::Smudge,
            size: 0.5,
            opacity: 1.0,
            brush_diameter: 12.0,
            can_undo: true,
            can_redo: false,
            zoom: 1.0,
            frames: 12,
            frame_interval_ms: 16.0,
            error: Some("draw failed".into()),
            revision: 999,
        };
        let expected = stamp(2, 2);
        let pending = StatusSample::from_canvas_info(expected, &info, false, None, None, SaveActivity::Unknown);
        assert_eq!(pending.zoom, None);
        assert_eq!(pending.tool, Some(Tool::Smudge));
        assert_eq!(pending.save_read, None);
        assert_eq!(pending.health, CanvasHealth::DrawErrorReported);
        assert_eq!(StudioStatus::present(Some(expected), Some(pending)).save, SaveState::Unknown);
        info.zoom = 2.0;
        info.error = None;
        let admitted =
            StatusSample::from_canvas_info(expected, &info, true, Some("Selection"), None, SaveActivity::Unknown);
        assert_eq!(admitted.zoom, Some(2.0));
        assert_eq!(admitted.tool, Some(Tool::HostMode("Selection")));
        assert_eq!(admitted.health, CanvasHealth::NoDrawErrorReported);
    }

    #[test]
    fn checked_current_sample_reports_only_observed_values() {
        let expected = stamp(1, 3);
        let status = StudioStatus::present(Some(expected), Some(sample(expected)));
        assert_eq!(status.freshness, Freshness::Current);
        assert_eq!(status.save, SaveState::Saved);
        assert_eq!(status.dimensions.as_deref(), Some("2048 × 1024 px"));
        assert_eq!(status.zoom.as_deref(), Some("125%"));
        assert_eq!(status.tool, Some("Paint"));
        assert_eq!(status.fields().len(), 4);
        assert!(status.fields().iter().any(|field| field.accessible_label() == "Zoom: 125%"));
        assert!(!status.fields().iter().any(|field| field.label == "Canvas rendering"));
    }

    #[test]
    fn stale_or_missing_session_never_displays_previous_document_values() {
        let stale = sample(stamp(1, 4));
        for (expected, observed, freshness) in [
            (None, Some(stale), Freshness::NoDocument),
            (Some(stamp(2, 4)), Some(stale), Freshness::Stale),
            (Some(stamp(1, 5)), Some(stale), Freshness::Stale),
            (Some(stamp(1, 3)), Some(stale), Freshness::Stale),
            (Some(stamp(1, 4)), None, Freshness::Awaiting),
        ] {
            let status = StudioStatus::present(expected, observed);
            assert_eq!(status.freshness, freshness);
            assert_eq!(status.dimensions, None);
            assert_eq!(status.zoom, None);
            assert_eq!(status.tool, None);
            assert_eq!(status.save, SaveState::Unknown);
            assert_eq!(status.health, CanvasHealth::Unknown);
            assert_eq!(status.fields().len(), 1);
        }
    }

    #[test]
    fn save_receipts_distinguish_pending_failure_stale_and_loaded_baseline() {
        let mut observed =
            SaveRead { edits_before: 8, edits_after: 8, edits_saved: Some(7), loaded_saved_baseline: Some(8) };
        assert_eq!(SaveState::from_read(Some(observed), SaveActivity::Unknown), SaveState::Changed);
        observed.edits_saved = None;
        assert_eq!(SaveState::from_read(Some(observed), SaveActivity::Unknown), SaveState::Saved);
        observed.loaded_saved_baseline = None;
        assert_eq!(SaveState::from_read(Some(observed), SaveActivity::Unknown), SaveState::NotConfirmed);
        observed.edits_saved = Some(8);
        observed.edits_after = 9;
        assert_eq!(SaveState::from_read(Some(observed), SaveActivity::Unknown), SaveState::NotConfirmed);
        assert_eq!(SaveState::from_read(Some(observed), SaveActivity::Saving), SaveState::Saving);
        assert_eq!(SaveState::from_read(Some(observed), SaveActivity::Failed), SaveState::Failed);
        assert_eq!(SaveState::from_read(None, SaveActivity::Unknown), SaveState::Unknown);
    }

    #[test]
    fn unknown_fields_and_present_failures_are_honest() {
        let expected = stamp(3, 8);
        let status = StudioStatus::present(
            Some(expected),
            Some(StatusSample {
                stamp: expected,
                dimensions: Some(CanvasDimensions { width: 0, height: 400 }),
                zoom: None,
                tool: Some(Tool::HostMode("\n")),
                save_read: None,
                save_activity: SaveActivity::Failed,
                health: CanvasHealth::DrawErrorReported,
            }),
        );
        assert_eq!(status.dimensions, None);
        assert_eq!(status.zoom, None);
        assert_eq!(status.tool, None);
        let fields = status.fields();
        assert_eq!(fields.len(), 5);
        assert_eq!(fields.iter().filter(|field| field.warning).count(), 2);
        assert_eq!(fields.iter().filter(|field| field.value == "Unavailable").count(), 3);
        assert!(fields.iter().any(|field| field.value == "Draw error reported"));
        assert!(fields.iter().any(|field| field.value == "Save failed"));
    }

    #[test]
    fn formatting_preserves_positive_extremes_and_rejects_invalid_numeric_data() {
        for value in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(format_zoom(value), None);
        }
        assert_eq!(format_zoom(1.0).as_deref(), Some("100%"));
        assert_eq!(format_zoom(0.0125).as_deref(), Some("1.3%"));
        for positive in [f32::from_bits(1), f32::MIN_POSITIVE, 1.0e-6, f32::MAX] {
            let text = format_zoom(positive).unwrap_or_default();
            assert!(text.ends_with('%'));
            assert!(text.contains('e'));
            assert_ne!(text, "0%");
            assert!(text.len() <= 18);
        }
        assert_eq!(
            format_dimensions(CanvasDimensions { width: u32::MAX, height: u32::MAX }).as_deref(),
            Some("4294967295 × 4294967295 px")
        );
        assert_eq!(format_dimensions(CanvasDimensions { width: 1, height: 0 }), None);
        assert_eq!(Tool::Erase.label(), Some("Erase"));
        assert_eq!(Tool::Smudge.label(), Some("Smudge"));
        assert_eq!(Tool::HostMode("Selection").label(), Some("Selection"));
    }

    #[test]
    fn compact_geometry_keeps_read_only_status_priority_and_details_budget() {
        for width in [0, 1, 43, 44, 159, 160, 719, 720, 1600, u32::MAX] {
            let geometry = StatusGeometry::new(width);
            assert_eq!(geometry.width, width);
            assert_eq!(geometry.compact, width < 720);
            assert_eq!(geometry.details_fit, width >= 160);
            let expected = stamp(1, 1);
            let status = StudioStatus::present(Some(expected), Some(sample(expected)));
            assert_eq!(status.fields().first().map(|field| field.key), Some("save"));
            assert_eq!(status.fields().len(), 4);
        }
    }
}
