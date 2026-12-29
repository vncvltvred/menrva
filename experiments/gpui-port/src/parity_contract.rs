//! Qualification declaration checker for the isolated desktop port.
//!
//! A successful declaration check is not a native test run. Review the actual
//! retained artifacts named by the receipts before promoting any launcher.

use std::collections::BTreeSet;

/// Exact shipping comparison tree. Update the inventory and rerun comparisons
/// if the shipping source changes; don't silently qualify against a new oracle.
pub const SHIPPING_TREE: &str = "d50048b7ac60c95b6b689991c2b41ea0143e9b2b";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum FeatureId {
    Viewport,
    NativePen,
    TouchNavigation,
    CommandsFocus,
    Workspaces,
    Paint,
    Brushes,
    Layers,
    History,
    Gallery,
    Documents,
    ImportExport,
    Clipboard,
    Selection,
    TransformCrop,
    Adjustments,
    Colour,
    ScientificStudies,
    WetOil,
    Model3d,
    TextGraphics,
    Animation,
    ReferencesGuides,
    Plugins,
    Accessibility,
    Preferences,
    NativeWindows,
    RecoveryPerformance,
    ReleasePackages,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Target {
    LinuxX64Wayland,
    LinuxX64X11,
    LinuxArm64Wayland,
    LinuxArm64X11,
    WindowsX64,
    WindowsArm64,
    MacIntel,
    MacArm64,
}

pub const TARGETS: &[Target] = &[
    Target::LinuxX64Wayland,
    Target::LinuxX64X11,
    Target::LinuxArm64Wayland,
    Target::LinuxArm64X11,
    Target::WindowsX64,
    Target::WindowsArm64,
    Target::MacIntel,
    Target::MacArm64,
];

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Check {
    NativeRoute,
    FramePixels,
    PressureTiltEraser,
    CaptureCancellation,
    HistoryRoundTrip,
    DocumentCustody,
    ExportArtifacts,
    IndependentOracle,
    OwnedFocus,
    AccessibleNative,
    NativeIntegration,
    DeviceLoss,
    Performance,
    InstalledPackage,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvidenceKind {
    ContractOrSourceOnly,
    NativeApplication,
    PhysicalTablet,
    NativeGpu,
    InstalledArtifact,
}

impl Check {
    pub const fn required_kind(self) -> EvidenceKind {
        match self {
            Self::PressureTiltEraser => EvidenceKind::PhysicalTablet,
            Self::FramePixels | Self::DeviceLoss | Self::Performance => EvidenceKind::NativeGpu,
            Self::InstalledPackage => EvidenceKind::InstalledArtifact,
            _ => EvidenceKind::NativeApplication,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Blocker {
    NativeHostMissing,
    DeviceIdentityUnavailable,
    NativeRendererMissing,
    PlatformIntegrationMissing,
    EvidenceMissing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Build<'a> {
    pub target: Target,
    pub shipping_tree: &'a str,
    pub candidate_tree: &'a str,
    /// Digest of the exact executable (or installed payload) exercised.
    pub artifact_sha256: &'a str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Passed,
    Failed,
    Skipped,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Receipt<'a> {
    pub feature: FeatureId,
    pub build: Build<'a>,
    pub check: Check,
    pub kind: EvidenceKind,
    pub outcome: Outcome,
    /// Digest of retained actual run evidence, not an assertion boolean.
    pub report_sha256: &'a str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Readiness<'a> {
    NotPorted { reason: Blocker },
    ExplicitUnsupported { reason: Blocker, limitation: &'a str },
    WiredUnverified { entry: &'a str, reason: Blocker },
    NativeVerified { entry: &'a str, receipts: &'a [Receipt<'a>] },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FeatureSpec {
    pub id: FeatureId,
    pub shipping: &'static str,
    /// Source anchor only; contracts and placeholders do not imply a live route.
    pub prototype: &'static str,
    pub checks: &'static [Check],
    pub initial: Readiness<'static>,
}

use Blocker::*;
use Check::*;
use FeatureId::*;

const NOT_PORTED: Readiness<'static> = Readiness::NotPorted { reason: NativeHostMissing };
const UNSUPPORTED_PEN: Readiness<'static> = Readiness::ExplicitUnsupported {
    reason: DeviceIdentityUnavailable,
    limitation: "Stock GPUI events cannot establish physical tablet identity, pressure/tilt/eraser and capture; no native tablet host in this baseline.",
};
const NOT_RENDERED: Readiness<'static> = Readiness::NotPorted { reason: NativeRendererMissing };
const NOT_PLATFORM: Readiness<'static> = Readiness::NotPorted { reason: PlatformIntegrationMissing };

macro_rules! feature {
    ($id:ident, $shipping:literal, $prototype:literal, $initial:expr, [$($check:ident),+ $(,)?]) => {
        FeatureSpec {
            id: $id, shipping: $shipping, prototype: $prototype,
            checks: &[$($check),+], initial: $initial,
        }
    };
}

/// The feature set is intentionally broader than the core TouchCommand enum:
/// menus, documents, package installation and keyboard-only routes also matter.
pub const FEATURES: &[FeatureSpec] = &[
    feature!(
        Viewport,
        "desktop/src/screen.rs::Screen::draw; main.rs::App::frame",
        "viewport::Viewport; staging::StagingPool; main::Studio::canvas_placeholder",
        NOT_RENDERED,
        [NativeRoute, FramePixels, DeviceLoss]
    ),
    feature!(
        NativePen,
        "desktop/src/pen.rs::{pressure,lean,roll,eraser_end,is_pen}; input.rs::Input::on_event",
        "input_bridge::CaptureRouter; canvas_adapter::CanvasInputOwner",
        UNSUPPORTED_PEN,
        [NativeRoute, PressureTiltEraser, CaptureCancellation, HistoryRoundTrip]
    ),
    feature!(
        TouchNavigation,
        "desktop/src/input.rs::{Input::on_touch,Input::tick}; ui.rs::Interface::commands",
        "input_bridge::CaptureRouter; dispatch::Dispatcher",
        NOT_PORTED,
        [NativeRoute, CaptureCancellation, FramePixels]
    ),
    feature!(
        CommandsFocus,
        "desktop/src/ui/command_palette.rs::Interface::request_command_palette; ui.rs::Interface::{shortcuts,key_shortcut}",
        "app_actions::plan; layout::Panel::Actions",
        NOT_PORTED,
        [NativeRoute, OwnedFocus, CaptureCancellation]
    ),
    feature!(
        Workspaces,
        "desktop/src/workspace.rs::{Preset::ALL,Workspaces::show}; actions.rs::Act::{Workspaces,EditLayout,SideBar}",
        "layout::Layout::ALL; layout::ShellLayout; main::Studio::layout_button",
        Readiness::WiredUnverified { entry: "main::Studio::layout_button", reason: EvidenceMissing },
        [NativeRoute, OwnedFocus, NativeIntegration]
    ),
    feature!(
        Paint,
        "desktop/src/ui.rs::Interface::{commands,key_shortcut}; input.rs::Input::on_event",
        "canvas_adapter::CanvasInputOwner; app_actions::plan",
        NOT_PORTED,
        [NativeRoute, FramePixels, PressureTiltEraser, HistoryRoundTrip]
    ),
    feature!(
        Brushes,
        "desktop/src/library.rs::Library::show; studio.rs::{Studio::begin,Studio::show}; actions.rs::Act::TipAttachment",
        "layout::Panel::Brush; main::Studio::inspector_panel",
        NOT_PORTED,
        [NativeRoute, FramePixels, DocumentCustody, HistoryRoundTrip]
    ),
    feature!(
        Layers,
        "desktop/src/layers.rs::Layers::show; ui.rs::Interface::{key_shortcut,commands}",
        "layout::Panel::Layers; app_actions::Route::Document",
        NOT_PORTED,
        [NativeRoute, FramePixels, HistoryRoundTrip, DocumentCustody]
    ),
    feature!(
        History,
        "desktop/src/ui.rs::Interface::{undo,redo,undo_by_person,redo_by_person}",
        "app_actions::Route::History; dispatch::ActionResult",
        NOT_PORTED,
        [NativeRoute, HistoryRoundTrip, DocumentCustody]
    ),
    feature!(
        Gallery,
        "desktop/src/gallery.rs::{Gallery::show,Asked,ReviewedOpen,ReviewedShare}; main.rs::App::gallery_frame",
        "",
        NOT_PORTED,
        [NativeRoute, DocumentCustody, ExportArtifacts, NativeIntegration]
    ),
    feature!(
        Documents,
        "desktop/src/ui.rs::Action::{New,Open,Save,SaveAs}; main.rs::App::{open_artwork,keep_artwork,leave_artwork}",
        "app_actions::Route::Document (layer commands only)",
        NOT_PORTED,
        [NativeRoute, DocumentCustody, HistoryRoundTrip, DeviceLoss]
    ),
    feature!(
        ImportExport,
        "desktop/src/files.rs::Format; main.rs::App::{import,act}; gallery.rs::Asked::{Share,SharePdf,NativeBackup}",
        "",
        NOT_PORTED,
        [NativeRoute, DocumentCustody, ExportArtifacts, NativeIntegration]
    ),
    feature!(
        Clipboard,
        "desktop/src/ui.rs::Interface::run_action; actions.rs::Act::{Cut,Copy,CopyCanvas,Paste,PastePrivate}; system_clipboard.rs",
        "app_actions::plan (CopyPaste is Panels, not clipboard implementation)",
        NOT_PORTED,
        [NativeRoute, DocumentCustody, HistoryRoundTrip, NativeIntegration]
    ),
    feature!(
        Selection,
        "desktop/src/selection.rs::{Selection::open,Selection::show}; ui.rs::Interface::commands",
        "app_actions::Route::{Selection,Fill}",
        NOT_PORTED,
        [NativeRoute, FramePixels, HistoryRoundTrip]
    ),
    feature!(
        TransformCrop,
        "desktop/src/transform.rs::{Transform::begin,Transform::show}; transform_numeric.rs; actions.rs::Act::{Crop,Flip}",
        "app_actions::Route::Transform; app_actions::plan (CropChanged)",
        NOT_PORTED,
        [NativeRoute, FramePixels, HistoryRoundTrip, DocumentCustody]
    ),
    feature!(
        Adjustments,
        "desktop/src/adjustments.rs::{menu,Adjustments::show}; ui.rs::Interface::{commands,key_shortcut}",
        "app_actions::Route::Adjustment",
        NOT_PORTED,
        [NativeRoute, FramePixels, HistoryRoundTrip]
    ),
    feature!(
        Colour,
        "desktop/src/colours.rs::{Colours::show,Mode::Munsell}; colours/reference_lab.rs::ReferenceLab::show; colours/munsell_picker.rs",
        "layout::Panel::Colour; app_actions::Route::Eyedropper",
        NOT_PORTED,
        [NativeRoute, IndependentOracle, FramePixels, DocumentCustody]
    ),
    feature!(
        ScientificStudies,
        "desktop/src/scientific_atelier.rs::{Atelier::show,Tab::ALL}; actions.rs::Act::ScientificAtelier; scientific_*_panel.rs",
        "layout::Panel::ScientificStudy",
        NOT_PORTED,
        [NativeRoute, IndependentOracle, OwnedFocus, DocumentCustody]
    ),
    feature!(
        WetOil,
        "desktop/src/wet_material_panel.rs::WetMaterialPanel::show; oil_curing_panel.rs::CuringPanel::show; scientific_pigment_panel.rs::PigmentPanel::show",
        "layout::Panel::Brush; layout::Panel::ScientificStudy (placeholders)",
        NOT_PORTED,
        [
            NativeRoute,
            IndependentOracle,
            PressureTiltEraser,
            FramePixels,
            HistoryRoundTrip,
            DocumentCustody,
            DeviceLoss
        ]
    ),
    feature!(
        Model3d,
        "desktop/src/actions.rs::Act::{ModelFlat,PaintThrough,LightingStudio,ModelAnimated}; lighting.rs; model_picture.rs; files.rs::Format::ModelObj",
        "layout::Panel::ModelTexture",
        NOT_PORTED,
        [NativeRoute, FramePixels, HistoryRoundTrip, DocumentCustody, ExportArtifacts]
    ),
    feature!(
        TextGraphics,
        "desktop/src/text.rs::TextEditor::show; actions.rs::Act::AddText; ui.rs::Interface::add_text",
        "app_actions::Route::Text; layout::Panel::TextGraphic",
        NOT_PORTED,
        [NativeRoute, OwnedFocus, FramePixels, DocumentCustody, HistoryRoundTrip]
    ),
    feature!(
        Animation,
        "desktop/src/animation.rs::AnimationBar::show; timelapse.rs::TimeLapseUi::show; actions.rs::Act::{AnimationAssist,PageAssist,TimeLapseReplay,AnimatedExport}",
        "layout::Panel::Animation",
        NOT_PORTED,
        [NativeRoute, FramePixels, HistoryRoundTrip, ExportArtifacts, DocumentCustody]
    ),
    feature!(
        ReferencesGuides,
        "desktop/src/actions.rs::Act::{Reference,DrawingGuide,EditGuide,Study}; ui.rs::Interface::run_action; reference.rs; guide_editor.rs",
        "app_actions::Route::Guide; layout::Panel::{Reference,Guides}",
        NOT_PORTED,
        [NativeRoute, FramePixels, HistoryRoundTrip, DocumentCustody]
    ),
    feature!(
        Plugins,
        "desktop/src/actions.rs::{Act::PluginAction,Act::PluginExport,plugin_panel,plugin_ring}; ui.rs::Interface::run_plugin_action",
        "app_actions::Route::Plugin (host not implemented)",
        NOT_PORTED,
        [NativeRoute, OwnedFocus, DocumentCustody, ExportArtifacts, NativeIntegration]
    ),
    feature!(
        Accessibility,
        "desktop/src/ui.rs::Interface::{shortcuts,key_shortcut}; actions.rs::Act::{Shortcuts,LightInterface,RightHanded}; locale.rs; touch_keyboard.rs",
        "main::Studio::layout_button (click only); layout::Layout::step",
        NOT_PLATFORM,
        [NativeRoute, OwnedFocus, AccessibleNative, NativeIntegration]
    ),
    feature!(
        Preferences,
        "desktop/src/prefs.rs; settings.rs; actions.rs::Act::{Prefs,AdvancedSettings,GestureControls,ResetInput}",
        "layout::Layout::restored (key validation only)",
        NOT_PORTED,
        [NativeRoute, NativeIntegration, DocumentCustody]
    ),
    feature!(
        NativeWindows,
        "desktop/src/main.rs::App::{window_event,sync_projection,projection_event}; projection.rs; companion.rs; startup.rs",
        "main::main (independent experimental window only)",
        NOT_PLATFORM,
        [NativeRoute, NativeIntegration, CaptureCancellation, OwnedFocus]
    ),
    feature!(
        RecoveryPerformance,
        "desktop/src/main.rs::App::{gpu_lost,canvases_made,frame_paced}; frame_pace.rs::FramePace",
        "viewport::Viewport; staging::StagingPool; dispatch::Dispatcher",
        NOT_RENDERED,
        [NativeRoute, FramePixels, DeviceLoss, Performance, DocumentCustody]
    ),
    feature!(
        ReleasePackages,
        ".github/workflows/{ci,release,linux-arch,linux-flatpak,linux-rpm,linux-snap}.yml; packaging/",
        "isolated experiment Cargo.toml; no release workflow integration",
        NOT_PLATFORM,
        [NativeRoute, InstalledPackage, DocumentCustody, NativeIntegration]
    ),
];

impl FeatureId {
    /// Independent closed inventory: forgetting a row in FEATURES is a test
    /// failure and a release gate failure, not an implicit waiver.
    pub const ALL: &[Self] = &[
        Viewport,
        NativePen,
        TouchNavigation,
        CommandsFocus,
        Workspaces,
        Paint,
        Brushes,
        Layers,
        History,
        Gallery,
        Documents,
        ImportExport,
        Clipboard,
        Selection,
        TransformCrop,
        Adjustments,
        Colour,
        ScientificStudies,
        WetOil,
        Model3d,
        TextGraphics,
        Animation,
        ReferencesGuides,
        Plugins,
        Accessibility,
        Preferences,
        NativeWindows,
        RecoveryPerformance,
        ReleasePackages,
    ];
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Row<'a> {
    pub feature: FeatureId,
    pub target: Target,
    pub readiness: Readiness<'a>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Problem {
    BadInventory(FeatureId),
    MissingBuild(Target),
    DuplicateBuild(Target),
    InvalidBuild(Target),
    MissingRow(FeatureId, Target),
    DuplicateRow(FeatureId, Target),
    NotQualified(FeatureId, Target, Blocker),
    MissingEntry(FeatureId, Target),
    MissingBlockerDetail(FeatureId, Target),
    MissingReceipt(FeatureId, Target, Check),
    DuplicateReceipt(FeatureId, Target, Check),
    UnexpectedReceipt(FeatureId, Target, Check),
    WrongReceiptScope(FeatureId, Target, Check),
    WrongEvidenceKind(FeatureId, Target, Check),
    InvalidReceiptDigest(FeatureId, Target, Check),
    NonPassingReceipt(FeatureId, Target, Check),
    InvalidTransition(FeatureId, Target),
}

fn digest(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn valid_build(build: Build<'_>) -> bool {
    build.shipping_tree == SHIPPING_TREE
        && digest(build.candidate_tree, 40)
        && build.candidate_tree != build.shipping_tree
        && digest(build.artifact_sha256, 64)
}

fn check_inventory(specs: &[FeatureSpec]) -> Vec<Problem> {
    let mut errors = Vec::new();
    for &id in FeatureId::ALL {
        let mut found = specs.iter().filter(|spec| spec.id == id);
        if let Some(spec) = found.next() {
            let checks: BTreeSet<_> = spec.checks.iter().collect();
            if found.next().is_some()
                || spec.shipping.trim().is_empty()
                || !checks.contains(&NativeRoute)
                || checks.len() != spec.checks.len()
            {
                errors.push(Problem::BadInventory(id));
            }
        } else {
            errors.push(Problem::BadInventory(id));
        }
    }
    errors
}

fn check_receipts(feature: FeatureId, build: Build<'_>, entry: &str, receipts: &[Receipt<'_>]) -> Vec<Problem> {
    let target = build.target;
    let mut errors = Vec::new();
    if entry.trim().is_empty() {
        errors.push(Problem::MissingEntry(feature, target));
    }
    if !valid_build(build) {
        errors.push(Problem::InvalidBuild(target));
    }
    let Some(spec) = FEATURES.iter().find(|spec| spec.id == feature) else {
        errors.push(Problem::BadInventory(feature));
        return errors;
    };
    let mut seen = BTreeSet::new();
    for receipt in receipts {
        let check = receipt.check;
        if !seen.insert(check) {
            errors.push(Problem::DuplicateReceipt(feature, target, check));
        }
        if !spec.checks.contains(&check) {
            errors.push(Problem::UnexpectedReceipt(feature, target, check));
        }
        if receipt.feature != feature || receipt.build != build {
            errors.push(Problem::WrongReceiptScope(feature, target, check));
        }
        if receipt.kind != check.required_kind() {
            errors.push(Problem::WrongEvidenceKind(feature, target, check));
        }
        if !digest(receipt.report_sha256, 64) {
            errors.push(Problem::InvalidReceiptDigest(feature, target, check));
        }
        if receipt.outcome != Outcome::Passed {
            errors.push(Problem::NonPassingReceipt(feature, target, check));
        }
    }
    for &check in spec.checks {
        if !seen.contains(&check) {
            errors.push(Problem::MissingReceipt(feature, target, check));
        }
    }
    errors
}

/// A port implementation must acquire a real entry before qualification. A
/// change in tree, binary, platform or failed native case invalidates old
/// receipts; restart from WiredUnverified with the new exact scope.
impl<'a> Row<'a> {
    pub fn promote(self, build: Build<'a>, receipts: &'a [Receipt<'a>]) -> Result<Self, Vec<Problem>> {
        let Readiness::WiredUnverified { entry, .. } = self.readiness else {
            return Err(vec![Problem::InvalidTransition(self.feature, self.target)]);
        };
        if self.target != build.target {
            return Err(vec![Problem::InvalidTransition(self.feature, self.target)]);
        }
        let errors = check_receipts(self.feature, build, entry, receipts);
        if errors.is_empty() {
            Ok(Self { readiness: Readiness::NativeVerified { entry, receipts }, ..self })
        } else {
            Err(errors)
        }
    }
}

/// Re-evaluate every feature/target pair against the exact requested binaries.
/// No "unsupported", skipped, missing or merely wired feature is waived.
/// A caller must separately inspect real reports, package identities and
/// signatures; this checker validates their structured declarations only.
pub fn release_problems(builds: &[Build<'_>], rows: &[Row<'_>]) -> Vec<Problem> {
    let mut errors = check_inventory(FEATURES);
    for &target in TARGETS {
        let mut target_builds = builds.iter().copied().filter(|build| build.target == target);
        let build = target_builds.next();
        if target_builds.next().is_some() {
            errors.push(Problem::DuplicateBuild(target));
        }
        match build {
            None => errors.push(Problem::MissingBuild(target)),
            Some(build) if !valid_build(build) => errors.push(Problem::InvalidBuild(target)),
            Some(_) => {}
        }
        for &feature in FeatureId::ALL {
            let mut matched = rows.iter().filter(|row| row.feature == feature && row.target == target);
            let Some(row) = matched.next() else {
                errors.push(Problem::MissingRow(feature, target));
                continue;
            };
            if matched.next().is_some() {
                errors.push(Problem::DuplicateRow(feature, target));
            }
            match row.readiness {
                Readiness::NotPorted { reason } => errors.push(Problem::NotQualified(feature, target, reason)),
                Readiness::ExplicitUnsupported { reason, limitation } => {
                    if limitation.trim().is_empty() {
                        errors.push(Problem::MissingBlockerDetail(feature, target));
                    }
                    errors.push(Problem::NotQualified(feature, target, reason));
                }
                Readiness::WiredUnverified { entry, reason } => {
                    if entry.trim().is_empty() {
                        errors.push(Problem::MissingEntry(feature, target));
                    }
                    errors.push(Problem::NotQualified(feature, target, reason));
                }
                Readiness::NativeVerified { entry, receipts } => {
                    if let Some(build) = build {
                        errors.extend(check_receipts(feature, build, entry, receipts));
                    }
                }
            }
        }
    }
    // A release cannot mix candidate source trees, even with otherwise
    // internally consistent per-target receipts.
    if let Some(first) = builds.first() {
        for build in builds {
            if build.candidate_tree != first.candidate_tree {
                errors.push(Problem::InvalidBuild(build.target));
            }
        }
    }
    errors
}

pub fn baseline_rows() -> Vec<Row<'static>> {
    TARGETS
        .iter()
        .flat_map(|&target| FEATURES.iter().map(move |spec| Row { target, feature: spec.id, readiness: spec.initial }))
        .collect()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TouchRoute {
    pub command: &'static str,
    pub host_route: &'static str,
    pub feature: FeatureId,
}

macro_rules! touch_routes {
    ($($command:ident => $host:ident / $feature:ident),+ $(,)?) => {
        &[$(TouchRoute {
            command: stringify!($command),
            host_route: stringify!($host),
            feature: $feature,
        }),+]
    };
}

/// Primary qualification owner for each action returned by the actual shared
/// core. This is not a second dispatcher. app_actions::plan remains the
/// exhaustive runtime match; this cross-check catches omitted qualification.
pub const TOUCH_ROUTES: &[TouchRoute] = touch_routes![
    Undo => History / History,
    Redo => History / History,
    Run => QuickMenu / CommandsFocus,
    RunPlugin => Plugin / Plugins,
    ClearLayer => Document / Layers,
    ToggleBars => Panels / Workspaces,
    Fit => DirectCore / TouchNavigation,
    CopyPaste => Panels / Clipboard,
    QuickMenu => QuickMenu / CommandsFocus,
    QuickMenuAim => QuickMenu / CommandsFocus,
    QuickMenuLetGo => QuickMenu / CommandsFocus,
    LayerSelect => Document / Layers,
    QuickShapeLast => Shape / Paint,
    Pick => Eyedropper / Colour,
    PickDone => Eyedropper / Colour,
    PickCancel => Eyedropper / Colour,
    ShapeSnapped => Shape / Paint,
    ShapeChanged => Shape / Paint,
    ShapeEnded => Shape / Paint,
    StrokeEnded => StrokeNotice / Paint,
    ViewMoved => FrameRead / Viewport,
    ViewSettles => FrameRead / Viewport,
    Cursor => Cursor / NativePen,
    CursorGone => Cursor / NativePen,
    PenHovers => Cursor / NativePen,
    TextLayer => Text / TextGraphics,
    TextTouched => Text / TextGraphics,
    BrushChanged => FrameRead / Brushes,
    ToolChanged => Tool / Paint,
    StrokeTool => FrameRead / Paint,
    StrokeTurned => StrokeNotice / Paint,
    RecolorMoved => DirectCore / Colour,
    RecolorTapped => DirectCore / Colour,
    PourAt => Fill / Selection,
    FillThreshold => Fill / Selection,
    PourEnd => Fill / Selection,
    Filled => Fill / Selection,
    TransformTouched => Transform / TransformCrop,
    TransformMoved => Transform / TransformCrop,
    TransformHeld => Transform / TransformCrop,
    TransformLetGo => Transform / TransformCrop,
    TransformNumeric => Transform / TransformCrop,
    SelectionDrag => Selection / Selection,
    SelectionThreshold => Selection / Selection,
    FreehandChanged => FrameRead / Selection,
    SelectionChanged => Selection / Selection,
    AdjustChanged => Adjustment / Adjustments,
    AdjustMenu => Adjustment / Adjustments,
    ShowColours => Panels / Colour,
    ShowBrushes => Panels / Brushes,
    PanelFades => Panels / Workspaces,
    PanelTapped => Panels / Workspaces,
    GuideTouched => Guide / ReferencesGuides,
    GuideChanged => FrameRead / ReferencesGuides,
    GuideNodeTapped => Guide / ReferencesGuides,
    CropChanged => FrameRead / TransformCrop,
    PicturesArranged => FrameRead / ReferencesGuides,
];

#[cfg(test)]
mod tests {
    use super::*;

    const TREE: &str = "78faf928675e86dc0e588e90f8dcf98e3a678078";
    const OTHER_TREE: &str = "046ffbccce0e5d1a8321d316567bb8ef7b2fcab3";
    const ARTIFACT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const REPORT: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const ENTRY: &str = "fixture::simulated_entry";

    // Deliberately synthetic declarations for negative/positive gate tests;
    // never persist these fake receipts as evidence of native acceptance.
    fn build(target: Target) -> Build<'static> {
        Build { target, shipping_tree: SHIPPING_TREE, candidate_tree: TREE, artifact_sha256: ARTIFACT }
    }

    fn fake_receipts(id: FeatureId, build: Build<'static>) -> Vec<Receipt<'static>> {
        FEATURES
            .iter()
            .find(|spec| spec.id == id)
            .unwrap()
            .checks
            .iter()
            .map(|&check| Receipt {
                feature: id,
                build,
                check,
                kind: check.required_kind(),
                outcome: Outcome::Passed,
                report_sha256: REPORT,
            })
            .collect()
    }

    fn wired(feature: FeatureId, target: Target) -> Row<'static> {
        Row { feature, target, readiness: Readiness::WiredUnverified { entry: ENTRY, reason: EvidenceMissing } }
    }

    #[test]
    fn inventory_is_complete_unique_and_has_native_entry_check() {
        assert!(check_inventory(FEATURES).is_empty());
        assert_eq!(FEATURES.len(), 29);
        assert_eq!(FeatureId::ALL.iter().copied().collect::<BTreeSet<_>>().len(), 29);
        assert_eq!(TARGETS.iter().copied().collect::<BTreeSet<_>>().len(), 8);
        assert_eq!(baseline_rows().len(), 232);
    }

    #[test]
    fn missing_duplicate_and_duplicate_check_inventory_rows_fail() {
        let mut broken = FEATURES.to_vec();
        let removed = broken.remove(0);
        broken.push(broken[0]);
        assert!(check_inventory(&broken).contains(&Problem::BadInventory(removed.id)));
        assert!(check_inventory(&broken).contains(&Problem::BadInventory(broken[0].id)));
        let mut broken = FEATURES.to_vec();
        broken[0].checks = &[NativeRoute, NativeRoute];
        assert!(check_inventory(&broken).contains(&Problem::BadInventory(broken[0].id)));
    }

    #[test]
    fn baseline_blocks_every_feature_target_without_promoting_shell() {
        let builds: Vec<_> = TARGETS.iter().copied().map(build).collect();
        let rows = baseline_rows();
        assert_eq!(rows.iter().filter(|r| matches!(r.readiness, Readiness::WiredUnverified { .. })).count(), 8);
        assert_eq!(rows.iter().filter(|r| matches!(r.readiness, Readiness::ExplicitUnsupported { .. })).count(), 8);
        assert_eq!(rows.iter().filter(|r| matches!(r.readiness, Readiness::NativeVerified { .. })).count(), 0);
        let errors = release_problems(&builds, &rows);
        assert_eq!(errors.iter().filter(|p| matches!(p, Problem::NotQualified(..))).count(), rows.len());
    }

    #[test]
    fn transition_requires_wiring_real_feature_complete_receipts_and_scope() {
        let target = Target::LinuxX64Wayland;
        let b = build(target);
        let receipts = fake_receipts(Paint, b);
        assert!(wired(Paint, target).promote(b, &receipts).is_ok());
        let not_ported = Row { readiness: NOT_PORTED, ..wired(Paint, target) };
        assert_eq!(not_ported.promote(b, &receipts), Err(vec![Problem::InvalidTransition(Paint, target)]));
        let unsupported = Row { readiness: UNSUPPORTED_PEN, ..wired(NativePen, target) };
        let pen = fake_receipts(NativePen, b);
        assert!(unsupported.promote(b, &pen).is_err());
        assert!(wired(Paint, target).promote(build(Target::LinuxX64X11), &receipts).is_err());
        assert!(wired(Paint, target).promote(b, &pen).is_err());
        assert!(wired(Paint, target).promote(b, &[]).is_err());
    }

    #[test]
    fn duplicate_missing_and_extra_case_receipts_are_rejected() {
        let target = Target::WindowsArm64;
        let b = build(target);
        let mut receipts = fake_receipts(Viewport, b);
        let absent = receipts.pop().unwrap();
        receipts.push(receipts[0]);
        receipts.push(Receipt { check: InstalledPackage, kind: EvidenceKind::InstalledArtifact, ..absent });
        let errors = wired(Viewport, target).promote(b, &receipts).unwrap_err();
        assert!(errors.contains(&Problem::MissingReceipt(Viewport, target, absent.check)));
        assert!(errors.contains(&Problem::DuplicateReceipt(Viewport, target, receipts[0].check)));
        assert!(errors.contains(&Problem::UnexpectedReceipt(Viewport, target, InstalledPackage)));
    }

    #[test]
    fn contract_tests_do_not_qualify_physical_pen_native_gpu_or_package() {
        for (id, check) in
            [(NativePen, PressureTiltEraser), (Viewport, FramePixels), (ReleasePackages, InstalledPackage)]
        {
            let target = Target::MacArm64;
            let b = build(target);
            let mut receipts = fake_receipts(id, b);
            let receipt = receipts.iter_mut().find(|r| r.check == check).unwrap();
            receipt.kind = EvidenceKind::ContractOrSourceOnly;
            assert!(
                wired(id, target)
                    .promote(b, &receipts)
                    .unwrap_err()
                    .contains(&Problem::WrongEvidenceKind(id, target, check))
            );
        }
    }

    #[test]
    fn failed_skipped_invalid_digest_stale_artifact_and_tree_are_rejected() {
        let target = Target::MacIntel;
        let b = build(target);
        let mut receipts = fake_receipts(Paint, b);
        receipts[0].outcome = Outcome::Skipped;
        receipts[1].outcome = Outcome::Failed;
        receipts[2].report_sha256 = "missing";
        receipts[3].build.artifact_sha256 = REPORT;
        let errors = wired(Paint, target).promote(b, &receipts).unwrap_err();
        assert!(errors.contains(&Problem::NonPassingReceipt(Paint, target, receipts[0].check)));
        assert!(errors.contains(&Problem::NonPassingReceipt(Paint, target, receipts[1].check)));
        assert!(errors.contains(&Problem::InvalidReceiptDigest(Paint, target, receipts[2].check)));
        assert!(errors.contains(&Problem::WrongReceiptScope(Paint, target, receipts[3].check)));
        let receipts = fake_receipts(Paint, b);
        assert!(wired(Paint, target).promote(Build { candidate_tree: OTHER_TREE, ..b }, &receipts).is_err());
        assert!(wired(Paint, target).promote(Build { shipping_tree: OTHER_TREE, ..b }, &receipts).is_err());
    }

    #[test]
    fn release_gate_detects_missing_duplicate_target_rows_and_explicit_blockers() {
        let mut builds: Vec<_> = TARGETS.iter().copied().map(build).collect();
        let omitted = builds.remove(0);
        builds.push(builds[0]);
        let mut rows = baseline_rows();
        let missing = rows.remove(0);
        rows.push(rows[0]);
        let pen = rows.iter_mut().find(|r| r.feature == NativePen).unwrap();
        let pen_target = pen.target;
        pen.readiness = Readiness::ExplicitUnsupported { reason: DeviceIdentityUnavailable, limitation: " " };
        let errors = release_problems(&builds, &rows);
        assert!(errors.contains(&Problem::MissingBuild(omitted.target)));
        assert!(errors.contains(&Problem::DuplicateBuild(builds[0].target)));
        assert!(errors.contains(&Problem::MissingRow(missing.feature, missing.target)));
        assert!(errors.contains(&Problem::DuplicateRow(rows[0].feature, rows[0].target)));
        assert!(errors.contains(&Problem::MissingBlockerDetail(NativePen, pen_target)));
        assert!(errors.contains(&Problem::NotQualified(NativePen, pen_target, DeviceIdentityUnavailable)));
    }

    #[test]
    fn all_synthetic_declarations_pass_only_when_scope_and_every_case_match() {
        let builds: Vec<_> = TARGETS.iter().copied().map(build).collect();
        let baseline = baseline_rows();
        let evidence: Vec<_> = baseline.iter().map(|r| fake_receipts(r.feature, build(r.target))).collect();
        let mut rows: Vec<_> = baseline
            .iter()
            .zip(&evidence)
            .map(|(r, receipts)| wired(r.feature, r.target).promote(build(r.target), receipts).unwrap())
            .collect();
        assert!(release_problems(&builds, &rows).is_empty());
        // Even a directly constructed NativeVerified is checked again.
        rows[0].readiness = Readiness::NativeVerified { entry: ENTRY, receipts: &[] };
        assert!(release_problems(&builds, &rows).contains(&Problem::MissingReceipt(
            rows[0].feature,
            rows[0].target,
            NativeRoute
        )));
    }

    #[test]
    fn internally_matching_but_mixed_candidate_trees_fail_release() {
        let mut builds: Vec<_> = TARGETS.iter().copied().map(build).collect();
        builds[0].candidate_tree = OTHER_TREE;
        let errors = release_problems(&builds, &baseline_rows());
        assert!(errors.iter().any(|p| matches!(p, Problem::InvalidBuild(_))));
    }

    #[test]
    fn qualification_map_matches_actual_exhaustive_app_action_names_and_host_routes() {
        // A source cross-check, not an actual core/native integration test. The
        // exhaustive typed core match in app_actions::plan catches new enum
        // variants at core-adapter compile time. This checks its independently
        // maintained qualification map even without building GPUI or wgpu.
        let text = include_str!("app_actions.rs");
        let plan = text.split_once("pub fn plan(").unwrap().1.split_once("Plan { name, route }").unwrap().0;
        let mut actual = BTreeSet::new();
        for arm in plan.split("=>").skip(1) {
            let tuple = arm.trim_start();
            let Some((_, after)) = tuple.split_once("(\"") else { continue };
            let (command, after) = after.split_once('"').unwrap();
            let (_, route) = after.split_once(',').unwrap();
            let (route, _) = route.split_once(')').unwrap();
            let route = route.trim().strip_prefix("Route::").unwrap_or(route.trim());
            assert!(actual.insert((command, route)), "duplicate source arm: {command}");
        }
        let declared: BTreeSet<_> = TOUCH_ROUTES.iter().map(|r| (r.command, r.host_route)).collect();
        let unique_commands: BTreeSet<_> = TOUCH_ROUTES.iter().map(|r| r.command).collect();
        assert_eq!(unique_commands.len(), TOUCH_ROUTES.len());
        assert_eq!(declared.len(), TOUCH_ROUTES.len());
        assert_eq!(actual, declared);
        assert_eq!(actual.len(), 57);
        assert!(TOUCH_ROUTES.iter().all(|r| FeatureId::ALL.contains(&r.feature)));
    }
}
