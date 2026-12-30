//! Toolkit-independent command search and one-shot action admission.
//!
//! The host owns focus, the session and execution. This model only owns the
//! modal search/revision and an explicit catalog of shipping desktop intents.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CommandId(&'static str);

impl CommandId {
    pub fn as_str(self) -> &'static str {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Window,
    Artwork,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyIntent {
    Undo,
    Redo,
    FitView,
    Paint,
    Erase,
    Colours,
    Layers,
    Selection,
    Transform,
    HueSaturationBrightness,
    ColourBalance,
    SwapColours,
    Actions,
}

impl KeyIntent {
    /// Do not emulate this by synthesizing a key press, whose binding a plugin
    /// may have changed. The desktop palette dispatches this exact AppCommand.
    #[cfg(feature = "core-adapter")]
    pub fn app_command(self) -> menrva_core::AppCommand {
        use menrva_core::KeyShortcut as K;
        let shortcut = match self {
            Self::Undo => K::Undo,
            Self::Redo => K::Redo,
            Self::FitView => K::FitView,
            Self::Paint => K::Paint,
            Self::Erase => K::Erase,
            Self::Colours => K::Colours,
            Self::Layers => K::Layers,
            Self::Selection => K::Selection,
            Self::Transform => K::Transform,
            Self::HueSaturationBrightness => K::HueSaturationBrightness,
            Self::ColourBalance => K::ColourBalance,
            Self::SwapColours => K::SwapColours,
            Self::Actions => K::Actions,
        };
        menrva_core::AppCommand::Key { shortcut }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelIntent {
    Munsell,
    Palette,
    Brushes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileIntent {
    Save,
    SaveAs,
    New,
    Open,
    Gallery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageIntent {
    ViewStudy,
    Cursor,
    PenButtons,
    Pressure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimatedFormat {
    Gif,
    Png,
    Mp4,
    Hevc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareFormat {
    Procraft,
    Package,
    Psd,
    Ora,
    Pdf,
    Jpeg,
    Png,
    Tiff,
    Svg,
    LayersPdf,
    LayerPngs,
    ModelArtwork,
    ModelUsdz,
    ModelObj,
    ModelJpeg,
    ModelRender,
    ModelTiff,
    ModelTextures,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudyIntent {
    Off,
    Value3,
    Value5,
    Value11,
    Protan50,
    Protan100,
    Deutan50,
    Deutan100,
    Tritan50,
    Tritan100,
}

impl StudyIntent {
    #[cfg(feature = "core-adapter")]
    pub fn core_study(self) -> menrva_core::ViewStudy {
        use menrva_core::ViewStudy as S;
        match self {
            Self::Off => S::Off,
            Self::Value3 => S::Value3,
            Self::Value5 => S::Value5,
            Self::Value11 => S::Value11,
            Self::Protan50 => S::Protan50,
            Self::Protan100 => S::Protan100,
            Self::Deutan50 => S::Deutan50,
            Self::Deutan100 => S::Deutan100,
            Self::Tritan50 => S::Tritan50,
            Self::Tritan100 => S::Tritan100,
        }
    }
}

/// Desktop Act payloads, not strings identifying a plugin command. These
/// must be handled by a qualified host; none is an implicit core-only call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuIntent {
    InsertFile,
    InsertPhoto,
    InsertPrivateFile,
    InsertPrivatePhoto,
    AddText,
    Cut,
    Copy,
    CopyCanvas,
    Paste,
    PastePrivate,
    Workspaces,
    Crop,
    AnimationAssist,
    PageAssist,
    DrawingGuide,
    EditGuide,
    Reference,
    Flip { horizontal: bool },
    CanvasInfo,
    Page(PageIntent),
    RotateView { clockwise: bool },
    ResetViewRotation,
    EditLayout,
    Share(ShareFormat),
    AnimatedExport(AnimatedFormat),
    ModelAnimated(AnimatedFormat),
    TimeLapseReplay,
    TimeLapseRecording,
    ExportTimeLapse,
    ModelFlat,
    PaintThrough,
    LightingStudio,
    GestureControls,
    SideBar,
    Shortcuts,
    AdvancedSettings,
    ScientificAtelier,
    Study(StudyIntent),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Key(KeyIntent),
    Panel(PanelIntent),
    File(FileIntent),
    Menu(MenuIntent),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Condition {
    Always,
    Undo,
    Redo,
    Flat,
    Model,
    ModelShown,
    Clipboard,
    FlatClipboard,
    FlatGuide,
    FlatLayout,
    FlatRecorded,
    FlatSvg,
    Study,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub id: CommandId,
    pub category: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub scope: Scope,
    pub target: Target,
    /// Default desktop shortcut, never a claim about a current user binding.
    pub shortcut: &'static str,
    aliases: &'static str,
    condition: Condition,
}

/// Only explicit, non-indexed shipping command palette actions. Dynamic
/// plugin controls and commands needing a pointer position are not catalogued.
pub const CATALOG: &[Command] = &[
    Command {
        id: CommandId("history.undo"),
        category: "History",
        label: "Undo",
        description: "Revert the last available edit.",
        scope: Scope::Artwork,
        target: Target::Key(KeyIntent::Undo),
        condition: Condition::Undo,
        shortcut: "Ctrl/⌘ Z",
        aliases: "",
    },
    Command {
        id: CommandId("history.redo"),
        category: "History",
        label: "Redo",
        description: "Restore the last undone edit.",
        scope: Scope::Artwork,
        target: Target::Key(KeyIntent::Redo),
        condition: Condition::Redo,
        shortcut: "Ctrl/⌘ Shift Z",
        aliases: "",
    },
    Command {
        id: CommandId("view.fit"),
        category: "View",
        label: "Fit canvas",
        description: "Fit the whole artwork in the viewport.",
        scope: Scope::Artwork,
        target: Target::Key(KeyIntent::FitView),
        condition: Condition::Always,
        shortcut: "Ctrl/⌘ 0",
        aliases: "",
    },
    Command {
        id: CommandId("tool.paint"),
        category: "Tools",
        label: "Paint tool",
        description: "Select the painting tool.",
        scope: Scope::Artwork,
        target: Target::Key(KeyIntent::Paint),
        condition: Condition::Always,
        shortcut: "B",
        aliases: "",
    },
    Command {
        id: CommandId("tool.erase"),
        category: "Tools",
        label: "Erase tool",
        description: "Select the erasing tool.",
        scope: Scope::Artwork,
        target: Target::Key(KeyIntent::Erase),
        condition: Condition::Always,
        shortcut: "E",
        aliases: "",
    },
    Command {
        id: CommandId("panel.color"),
        category: "Color",
        label: "Color panel",
        description: "Show or hide the color panel.",
        scope: Scope::Artwork,
        target: Target::Key(KeyIntent::Colours),
        condition: Condition::Always,
        shortcut: "C",
        aliases: "",
    },
    Command {
        id: CommandId("panel.layers"),
        category: "Panels",
        label: "Layers panel",
        description: "Show or hide layers.",
        scope: Scope::Artwork,
        target: Target::Key(KeyIntent::Layers),
        condition: Condition::Always,
        shortcut: "L",
        aliases: "",
    },
    Command {
        id: CommandId("tool.selection"),
        category: "Tools",
        label: "Selection",
        description: "Open or close selection mode.",
        scope: Scope::Artwork,
        target: Target::Key(KeyIntent::Selection),
        condition: Condition::Always,
        shortcut: "S",
        aliases: "",
    },
    Command {
        id: CommandId("tool.transform"),
        category: "Tools",
        label: "Transform",
        description: "Open or close transform mode.",
        scope: Scope::Artwork,
        target: Target::Key(KeyIntent::Transform),
        condition: Condition::Always,
        shortcut: "V",
        aliases: "",
    },
    Command {
        id: CommandId("adjust.hsb"),
        category: "Color",
        label: "Hue saturation brightness",
        description: "Open the HSB adjustment.",
        scope: Scope::Artwork,
        target: Target::Key(KeyIntent::HueSaturationBrightness),
        condition: Condition::Always,
        shortcut: "U",
        aliases: "",
    },
    Command {
        id: CommandId("adjust.balance"),
        category: "Color",
        label: "Color balance",
        description: "Open the color balance adjustment.",
        scope: Scope::Artwork,
        target: Target::Key(KeyIntent::ColourBalance),
        condition: Condition::Always,
        shortcut: "Ctrl/⌘ B",
        aliases: "",
    },
    Command {
        id: CommandId("color.swap"),
        category: "Color",
        label: "Swap colors",
        description: "Swap the active and secondary colors.",
        scope: Scope::Artwork,
        target: Target::Key(KeyIntent::SwapColours),
        condition: Condition::Always,
        shortcut: "X",
        aliases: "",
    },
    Command {
        id: CommandId("panel.actions"),
        category: "Panels",
        label: "Actions panel",
        description: "Show or hide the actions panel.",
        scope: Scope::Artwork,
        target: Target::Key(KeyIntent::Actions),
        condition: Condition::Always,
        shortcut: "K",
        aliases: "",
    },
    Command {
        id: CommandId("panel.munsell"),
        category: "Color",
        label: "Munsell atlas and color solid",
        description: "Open the Munsell color view.",
        scope: Scope::Artwork,
        target: Target::Panel(PanelIntent::Munsell),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("panel.palette"),
        category: "Color",
        label: "Palette library",
        description: "Open stored color palettes.",
        scope: Scope::Artwork,
        target: Target::Panel(PanelIntent::Palette),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("panel.brush"),
        category: "Panels",
        label: "Brush library",
        description: "Open the brush library.",
        scope: Scope::Artwork,
        target: Target::Panel(PanelIntent::Brushes),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("file.save"),
        category: "Files",
        label: "Save artwork",
        description: "Save the current artwork.",
        scope: Scope::Window,
        target: Target::File(FileIntent::Save),
        condition: Condition::Always,
        shortcut: "Ctrl/⌘ S",
        aliases: "",
    },
    Command {
        id: CommandId("file.save-as"),
        category: "Files",
        label: "Save artwork as",
        description: "Choose a new save destination.",
        scope: Scope::Window,
        target: Target::File(FileIntent::SaveAs),
        condition: Condition::Always,
        shortcut: "Ctrl/⌘ Shift S",
        aliases: "",
    },
    Command {
        id: CommandId("file.new"),
        category: "Files",
        label: "New artwork",
        description: "Open new artwork setup.",
        scope: Scope::Window,
        target: Target::File(FileIntent::New),
        condition: Condition::Always,
        shortcut: "Ctrl/⌘ N",
        aliases: "",
    },
    Command {
        id: CommandId("file.open"),
        category: "Files",
        label: "Open artwork",
        description: "Choose an artwork to open.",
        scope: Scope::Window,
        target: Target::File(FileIntent::Open),
        condition: Condition::Always,
        shortcut: "Ctrl/⌘ O",
        aliases: "",
    },
    Command {
        id: CommandId("file.gallery"),
        category: "Files",
        label: "Gallery",
        description: "Return to the gallery, keeping artwork.",
        scope: Scope::Window,
        target: Target::File(FileIntent::Gallery),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("insert.file"),
        category: "Add",
        label: "Insert a file",
        description: "Choose a file to insert.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::InsertFile),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("insert.photo"),
        category: "Add",
        label: "Insert a photo",
        description: "Choose a photo to insert.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::InsertPhoto),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("insert.private-file"),
        category: "Add",
        label: "Insert a private file",
        description: "Insert a file on a private layer.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::InsertPrivateFile),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("insert.private-photo"),
        category: "Add",
        label: "Insert a private photo",
        description: "Insert a photo on a private layer.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::InsertPrivatePhoto),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("insert.text"),
        category: "Add",
        label: "Add text",
        description: "Create a text layer.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::AddText),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("edit.cut"),
        category: "Add",
        label: "Cut",
        description: "Cut the current layer or selection.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Cut),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("edit.copy"),
        category: "Add",
        label: "Copy",
        description: "Copy the current layer or selection.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Copy),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("edit.copy-canvas"),
        category: "Add",
        label: "Copy canvas",
        description: "Copy the visible canvas.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::CopyCanvas),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("edit.paste"),
        category: "Add",
        label: "Paste",
        description: "Paste clipboard content.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Paste),
        condition: Condition::Clipboard,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("edit.paste-private"),
        category: "Add",
        label: "Paste private",
        description: "Paste on a private layer.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::PastePrivate),
        condition: Condition::FlatClipboard,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("workspace.layouts"),
        category: "Canvas",
        label: "Workspace layouts",
        description: "Choose a workspace layout.",
        scope: Scope::Window,
        target: Target::Menu(MenuIntent::Workspaces),
        condition: Condition::Always,
        shortcut: "",
        aliases: "switch layout workspace picker change layout workspaces chooser",
    },
    Command {
        id: CommandId("canvas.crop"),
        category: "Canvas",
        label: "Crop & Resize",
        description: "Open canvas crop and resize.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Crop),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("canvas.animation"),
        category: "Canvas",
        label: "Animation Assist",
        description: "Toggle Animation Assist.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::AnimationAssist),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("canvas.pages"),
        category: "Canvas",
        label: "Page Assist",
        description: "Toggle Page Assist.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::PageAssist),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("canvas.guide"),
        category: "Canvas",
        label: "Drawing Guide",
        description: "Toggle the drawing guide.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::DrawingGuide),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("canvas.edit-guide"),
        category: "Canvas",
        label: "Edit Drawing Guide",
        description: "Edit the active drawing guide.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::EditGuide),
        condition: Condition::FlatGuide,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("canvas.reference"),
        category: "Canvas",
        label: "Reference",
        description: "Toggle the reference panel.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Reference),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("canvas.flip-horizontal"),
        category: "Canvas",
        label: "Flip horizontal",
        description: "Flip canvas pixels horizontally.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Flip { horizontal: true }),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("canvas.flip-vertical"),
        category: "Canvas",
        label: "Flip vertical",
        description: "Flip canvas pixels vertically.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Flip { horizontal: false }),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("canvas.info"),
        category: "Canvas",
        label: "Canvas information",
        description: "Open artwork information.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::CanvasInfo),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("view.study-menu"),
        category: "Canvas",
        label: "View study",
        description: "Open the view study settings page.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Page(PageIntent::ViewStudy)),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("view.rotate-clockwise"),
        category: "Canvas",
        label: "Rotate view clockwise 15°",
        description: "Rotate only the viewport clockwise.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::RotateView { clockwise: true }),
        condition: Condition::Flat,
        shortcut: "R",
        aliases: "",
    },
    Command {
        id: CommandId("view.rotate-counterclockwise"),
        category: "Canvas",
        label: "Rotate view anticlockwise 15°",
        description: "Rotate only the viewport anticlockwise.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::RotateView { clockwise: false }),
        condition: Condition::Flat,
        shortcut: "Shift R",
        aliases: "",
    },
    Command {
        id: CommandId("view.reset-rotation"),
        category: "Canvas",
        label: "Reset view rotation",
        description: "Reset viewport rotation.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::ResetViewRotation),
        condition: Condition::Flat,
        shortcut: "Ctrl/⌘ Shift 0",
        aliases: "",
    },
    Command {
        id: CommandId("workspace.edit-layout"),
        category: "Canvas",
        label: "Edit Layout",
        description: "Edit the current layout when allowed.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::EditLayout),
        condition: Condition::FlatLayout,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.artwork"),
        category: "Export",
        label: "Menrva artwork",
        description: "Open the export workflow for Menrva artwork.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::Procraft)),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.package"),
        category: "Export",
        label: "Procreate artwork",
        description: "Open the export workflow for Procreate artwork.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::Package)),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.psd"),
        category: "Export",
        label: "PSD image",
        description: "Open the export workflow for PSD image.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::Psd)),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.ora"),
        category: "Export",
        label: "OpenRaster image",
        description: "Open the export workflow for OpenRaster image.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::Ora)),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.pdf"),
        category: "Export",
        label: "PDF image",
        description: "Open the export workflow for PDF image.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::Pdf)),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.jpeg"),
        category: "Export",
        label: "JPEG image",
        description: "Open the export workflow for JPEG image.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::Jpeg)),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.png"),
        category: "Export",
        label: "PNG image",
        description: "Open the export workflow for PNG image.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::Png)),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.tiff"),
        category: "Export",
        label: "TIFF image",
        description: "Open the export workflow for TIFF image.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::Tiff)),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.svg"),
        category: "Export",
        label: "SVG image",
        description: "Open the export workflow for SVG image.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::Svg)),
        condition: Condition::FlatSvg,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.layers-pdf"),
        category: "Export",
        label: "PDF layers",
        description: "Open the export workflow for PDF layers.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::LayersPdf)),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.layers-png"),
        category: "Export",
        label: "PNG layer files",
        description: "Open the export workflow for PNG layer files.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::LayerPngs)),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.model-artwork"),
        category: "Export",
        label: "Menrva model",
        description: "Open the export workflow for Menrva model.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::ModelArtwork)),
        condition: Condition::Model,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.model-usdz"),
        category: "Export",
        label: "USDZ model",
        description: "Open the export workflow for USDZ model.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::ModelUsdz)),
        condition: Condition::Model,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.model-obj"),
        category: "Export",
        label: "OBJ model",
        description: "Open the export workflow for OBJ model.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::ModelObj)),
        condition: Condition::Model,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.model-jpeg"),
        category: "Export",
        label: "JPEG model render",
        description: "Open the export workflow for JPEG model render.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::ModelJpeg)),
        condition: Condition::Model,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.model-png"),
        category: "Export",
        label: "PNG model render",
        description: "Open the export workflow for PNG model render.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::ModelRender)),
        condition: Condition::Model,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.model-tiff"),
        category: "Export",
        label: "TIFF model render",
        description: "Open the export workflow for TIFF model render.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::ModelTiff)),
        condition: Condition::Model,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.model-textures"),
        category: "Export",
        label: "PNG model textures",
        description: "Open the export workflow for PNG model textures.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Share(ShareFormat::ModelTextures)),
        condition: Condition::Model,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.animated-gif"),
        category: "Export",
        label: "Animated GIF",
        description: "Open the animation export settings.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::AnimatedExport(AnimatedFormat::Gif)),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.animated-png"),
        category: "Export",
        label: "Animated PNG",
        description: "Open the animation export settings.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::AnimatedExport(AnimatedFormat::Png)),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.animated-mp4"),
        category: "Export",
        label: "Animated MP4",
        description: "Open the animation export settings.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::AnimatedExport(AnimatedFormat::Mp4)),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.animated-hevc"),
        category: "Export",
        label: "Animated HEVC",
        description: "Open the animation export settings.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::AnimatedExport(AnimatedFormat::Hevc)),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.model-animated-gif"),
        category: "Export",
        label: "Model turntable GIF",
        description: "Open the animation export settings.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::ModelAnimated(AnimatedFormat::Gif)),
        condition: Condition::Model,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.model-animated-png"),
        category: "Export",
        label: "Model turntable PNG",
        description: "Open the animation export settings.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::ModelAnimated(AnimatedFormat::Png)),
        condition: Condition::Model,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.model-animated-mp4"),
        category: "Export",
        label: "Model turntable MP4",
        description: "Open the animation export settings.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::ModelAnimated(AnimatedFormat::Mp4)),
        condition: Condition::Model,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("export.model-animated-hevc"),
        category: "Export",
        label: "Model turntable HEVC",
        description: "Open the animation export settings.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::ModelAnimated(AnimatedFormat::Hevc)),
        condition: Condition::Model,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("timelapse.replay"),
        category: "Time-lapse",
        label: "Time-lapse Replay",
        description: "Replay recorded time-lapse.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::TimeLapseReplay),
        condition: Condition::FlatRecorded,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("timelapse.record"),
        category: "Time-lapse",
        label: "Time-lapse Recording",
        description: "Toggle time-lapse recording.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::TimeLapseRecording),
        condition: Condition::Flat,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("timelapse.export"),
        category: "Time-lapse",
        label: "Export time-lapse video",
        description: "Open time-lapse export settings.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::ExportTimeLapse),
        condition: Condition::FlatRecorded,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("model.flat"),
        category: "Model",
        label: "Show 2D texture",
        description: "Toggle the model's flat texture view.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::ModelFlat),
        condition: Condition::Model,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("model.paint-through"),
        category: "Model",
        label: "Paint through mesh",
        description: "Toggle paint-through for the model.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::PaintThrough),
        condition: Condition::ModelShown,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("model.lighting"),
        category: "Model",
        label: "Edit lighting & environment",
        description: "Open the model lighting studio.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::LightingStudio),
        condition: Condition::ModelShown,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("prefs.cursor"),
        category: "Preferences",
        label: "Advanced cursor settings",
        description: "Open cursor preferences.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Page(PageIntent::Cursor)),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("prefs.pen-buttons"),
        category: "Preferences",
        label: "Pen buttons",
        description: "Open pen-button preferences.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Page(PageIntent::PenButtons)),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("prefs.pressure"),
        category: "Preferences",
        label: "Pressure and Smoothing",
        description: "Open pressure and smoothing preferences.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Page(PageIntent::Pressure)),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("prefs.gestures"),
        category: "Preferences",
        label: "Gesture controls",
        description: "Open gesture controls.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::GestureControls),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("prefs.sidebar"),
        category: "Preferences",
        label: "Size & Opacity sidebar",
        description: "Toggle the size and opacity sidebar.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::SideBar),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("prefs.shortcuts"),
        category: "Help",
        label: "Keyboard shortcuts",
        description: "Open the shortcut list.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Shortcuts),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("prefs.advanced"),
        category: "Help",
        label: "Advanced settings",
        description: "Open advanced settings.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::AdvancedSettings),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("color.atelier"),
        category: "Scientific color",
        label: "Scientific Atelier",
        description: "Open the scientific color workspace.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::ScientificAtelier),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("study.off"),
        category: "View study",
        label: "Normal",
        description: "Change only the artwork's view study.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Study(StudyIntent::Off)),
        condition: Condition::Always,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("study.value3"),
        category: "View study",
        label: "Munsell • 3 values",
        description: "Change only the artwork's view study.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Study(StudyIntent::Value3)),
        condition: Condition::Study,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("study.value5"),
        category: "View study",
        label: "Munsell • 5 values",
        description: "Change only the artwork's view study.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Study(StudyIntent::Value5)),
        condition: Condition::Study,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("study.value11"),
        category: "View study",
        label: "Munsell • 11 values",
        description: "Change only the artwork's view study.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Study(StudyIntent::Value11)),
        condition: Condition::Study,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("study.protan50"),
        category: "View study",
        label: "Protan 0.5",
        description: "Change only the artwork's view study.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Study(StudyIntent::Protan50)),
        condition: Condition::Study,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("study.protan100"),
        category: "View study",
        label: "Protan 1.0",
        description: "Change only the artwork's view study.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Study(StudyIntent::Protan100)),
        condition: Condition::Study,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("study.deutan50"),
        category: "View study",
        label: "Deutan 0.5",
        description: "Change only the artwork's view study.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Study(StudyIntent::Deutan50)),
        condition: Condition::Study,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("study.deutan100"),
        category: "View study",
        label: "Deutan 1.0",
        description: "Change only the artwork's view study.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Study(StudyIntent::Deutan100)),
        condition: Condition::Study,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("study.tritan50"),
        category: "View study",
        label: "Tritan anomaly 0.5",
        description: "Change only the artwork's view study.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Study(StudyIntent::Tritan50)),
        condition: Condition::Study,
        shortcut: "",
        aliases: "",
    },
    Command {
        id: CommandId("study.tritan100"),
        category: "View study",
        label: "Tritan anomaly 1.0",
        description: "Change only the artwork's view study.",
        scope: Scope::Artwork,
        target: Target::Menu(MenuIntent::Study(StudyIntent::Tritan100)),
        condition: Condition::Study,
        shortcut: "",
        aliases: "",
    },
];

pub fn command(id: CommandId) -> Option<&'static Command> {
    CATALOG.iter().find(|row| row.id == id)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context {
    pub can_undo: bool,
    pub can_redo: bool,
    pub model: bool,
    pub model_flat: bool,
    pub can_paste: bool,
    pub guide: bool,
    pub edit_layout: bool,
    pub time_lapse_recorded: bool,
    pub svg: bool,
    pub study_available: bool,
}

/// Visible refusal reasons, never a silent no-op or a hidden operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disabled {
    HostUnavailable,
    NoUndo,
    NoRedo,
    RequiresCanvas,
    RequiresModel,
    RequiresShownModel,
    EmptyClipboard,
    EnableDrawingGuide,
    LayoutNotAllowed,
    NoRecording,
    NoSvg,
    NoStudy,
}

impl Disabled {
    pub fn label(self) -> &'static str {
        match self {
            Self::HostUnavailable => "Not available in this native host",
            Self::NoUndo => "Nothing to undo",
            Self::NoRedo => "Nothing to redo",
            Self::RequiresCanvas => "Requires a 2D artwork",
            Self::RequiresModel => "Requires a 3D artwork",
            Self::RequiresShownModel => "Leave the flat texture view first",
            Self::EmptyClipboard => "No pasteable clipboard content",
            Self::EnableDrawingGuide => "Enable the drawing guide first",
            Self::LayoutNotAllowed => "Layout editing is unavailable",
            Self::NoRecording => "No time-lapse recording",
            Self::NoSvg => "This artwork has no SVG export",
            Self::NoStudy => "View study is unavailable",
        }
    }
}

fn condition(c: &Command, ctx: Context) -> Result<(), Disabled> {
    use Condition as C;
    use Disabled as D;
    match c.condition {
        C::Flat | C::FlatClipboard | C::FlatGuide | C::FlatLayout | C::FlatRecorded | C::FlatSvg if ctx.model => {
            Err(D::RequiresCanvas)
        }
        C::Model | C::ModelShown if !ctx.model => Err(D::RequiresModel),
        C::ModelShown if ctx.model_flat => Err(D::RequiresShownModel),
        C::Undo if !ctx.can_undo => Err(D::NoUndo),
        C::Redo if !ctx.can_redo => Err(D::NoRedo),
        C::Clipboard | C::FlatClipboard if !ctx.can_paste => Err(D::EmptyClipboard),
        C::FlatGuide if !ctx.guide => Err(D::EnableDrawingGuide),
        C::FlatLayout if !ctx.edit_layout => Err(D::LayoutNotAllowed),
        C::FlatRecorded if !ctx.time_lapse_recorded => Err(D::NoRecording),
        C::FlatSvg if !ctx.svg => Err(D::NoSvg),
        C::Study if !ctx.study_available => Err(D::NoStudy),
        _ => Ok(()),
    }
}

/// The authoritative host qualifies each exact target. All routes are
/// unavailable until the host explicitly implements them, including FitView
/// (the keyboard action must preserve plugin interception semantics).
pub trait Host<Owner> {
    fn context(&self, owner: Owner) -> Context;
    fn supports(&self, owner: Owner, target: Target) -> bool;
    /// A synchronous receipt. Refused means no effect; Uncertain must never be
    /// retried automatically. The owner must be checked here, too.
    fn invoke(&mut self, owner: Owner, target: Target) -> Receipt;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Receipt {
    Applied,
    Refused,
    Uncertain,
}

pub fn availability<Owner: Copy>(host: &impl Host<Owner>, owner: Owner, c: &Command) -> Result<(), Disabled> {
    condition(c, host.context(owner))?;
    if !host.supports(owner, c.target) {
        return Err(Disabled::HostUnavailable);
    }
    Ok(())
}

const MAX_QUERY_CHARS: usize = 100;

fn normalize(query: &str) -> String {
    query.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn rank(c: &Command, q: &str) -> Option<u8> {
    let name = c.label.to_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let haystack = format!(
        "{name} {} {} {} {} {}",
        c.category.to_lowercase(),
        c.shortcut.to_lowercase(),
        c.aliases,
        c.description.to_lowercase(),
        c.id.as_str()
    );
    if !q.split_whitespace().all(|word| haystack.contains(word)) {
        return None;
    }
    Some(if name == q || normalize(c.shortcut) == q {
        0
    } else if name.starts_with(q) {
        1
    } else if name.contains(q) {
        2
    } else {
        3
    })
}

/// Stable catalog-order tie breaking, including disabled results. There is
/// only one identity per row; translated titles are not action identities.
pub fn matches(query: &str) -> Vec<&'static Command> {
    let query = normalize(&query.chars().take(MAX_QUERY_CHARS).collect::<String>());
    let mut ranked: Vec<_> = CATALOG.iter().enumerate().filter_map(|(i, c)| Some((rank(c, &query)?, i, c))).collect();
    ranked.sort_by_key(|&(score, index, _)| (score, index));
    ranked.into_iter().map(|(_, _, c)| c).collect()
}

/// Snapshot supplied by the actual serialized owner. False-by-default;
/// opening and invoking both require a live, idle owner. The focus owner
/// checks opening separately from focus *inside* this modal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Readiness {
    pub canvas_shown: bool,
    pub input_quiescent: bool,
    pub commands_drained: bool,
    pub no_other_modal_or_mode: bool,
    pub no_held_or_dragging_input: bool,
    pub no_plugin_key_capture: bool,
}

impl Readiness {
    fn ready(self) -> bool {
        self.canvas_shown
            && self.input_quiescent
            && self.commands_drained
            && self.no_other_modal_or_mode
            && self.no_held_or_dragging_input
            && self.no_plugin_key_capture
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Canvas,
    Search,
    Row(RowTicket),
    Close,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenTicket {
    epoch: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowTicket {
    open: OpenTicket,
    revision: u64,
    id: CommandId,
}

impl RowTicket {
    pub fn id(self) -> CommandId {
        self.id
    }

    pub(crate) fn query_revision(self) -> u64 {
        self.revision
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Up,
    Down,
    Enter { repeated: bool },
    Escape,
    Click(RowTicket),
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    Busy,
    NotReady,
    WrongFocus,
    Stale,
    Exhausted,
    NoSelection,
    Disabled(Disabled),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    NoAction,
    Closed,
    Invoked(Receipt),
    Refused(Reject),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Modal<Owner> {
    Closed,
    Open { owner: Owner, ticket: OpenTicket },
    Closing { owner: Owner, ticket: OpenTicket },
}

/// One long-lived model per native focus owner. Use the dispatcher's opaque
/// generation/session token as Owner; never reset an epoch while old GPUI
/// callbacks can still arrive. The Closing state shields the entire close
/// turn until the host acknowledges focus and input release.
pub struct Palette<Owner> {
    epoch: u64,
    revision: u64,
    modal: Modal<Owner>,
    query: String,
    selected: Option<CommandId>,
}

impl<Owner: Copy + Eq> Default for Palette<Owner> {
    fn default() -> Self {
        Self { epoch: 0, revision: 0, modal: Modal::Closed, query: String::new(), selected: None }
    }
}

impl<Owner: Copy + Eq> Palette<Owner> {
    pub fn shields_canvas(&self) -> bool {
        self.modal != Modal::Closed
    }

    pub fn open(&mut self, owner: Owner, ready: Readiness, focus: Focus) -> Result<OpenTicket, Reject> {
        if self.shields_canvas() {
            return Err(Reject::Busy);
        }
        if !ready.ready() {
            return Err(Reject::NotReady);
        }
        if focus != Focus::Canvas {
            return Err(Reject::WrongFocus);
        }
        self.epoch = self.epoch.checked_add(1).ok_or(Reject::Exhausted)?;
        let ticket = OpenTicket { epoch: self.epoch };
        self.revision = 0;
        self.modal = Modal::Open { owner, ticket };
        self.query.clear();
        self.selected = CATALOG.first().map(|c| c.id);
        Ok(ticket)
    }

    fn check(&self, owner: Owner, ticket: OpenTicket) -> Result<(), Reject> {
        if self.modal == (Modal::Open { owner, ticket }) { Ok(()) } else { Err(Reject::Stale) }
    }

    pub fn query(&self) -> &str {
        &self.query
    }
    pub fn selected(&self) -> Option<CommandId> {
        self.selected
    }

    pub fn set_query(&mut self, owner: Owner, ticket: OpenTicket, query: &str, focus: Focus) -> Result<(), Reject> {
        self.check(owner, ticket)?;
        if focus != Focus::Search {
            return Err(Reject::WrongFocus);
        }
        let query: String = query.chars().take(MAX_QUERY_CHARS).collect();
        if query == self.query {
            return Ok(());
        }
        self.revision = self.revision.checked_add(1).ok_or(Reject::Exhausted)?;
        self.query = query;
        let rows = matches(&self.query);
        if !rows.iter().any(|c| Some(c.id) == self.selected) {
            self.selected = rows.first().map(|c| c.id);
        }
        Ok(())
    }

    pub fn rows(&self, owner: Owner, ticket: OpenTicket) -> Result<Vec<RowTicket>, Reject> {
        self.check(owner, ticket)?;
        Ok(matches(&self.query)
            .into_iter()
            .map(|c| RowTicket { open: ticket, revision: self.revision, id: c.id })
            .collect())
    }

    fn check_row(&self, ticket: OpenTicket, row: RowTicket) -> Result<CommandId, Reject> {
        if row.open != ticket || row.revision != self.revision || !matches(&self.query).iter().any(|c| c.id == row.id) {
            return Err(Reject::Stale);
        }
        Ok(row.id)
    }

    fn step(&mut self, down: bool) {
        let rows = matches(&self.query);
        let current = rows.iter().position(|c| Some(c.id) == self.selected).unwrap_or(0);
        let next =
            if down { current.saturating_add(1).min(rows.len().saturating_sub(1)) } else { current.saturating_sub(1) };
        self.selected = rows.get(next).map(|c| c.id);
    }

    fn close(&mut self, owner: Owner, ticket: OpenTicket) -> Outcome {
        self.modal = Modal::Closing { owner, ticket };
        Outcome::Closed
    }

    /// Modal input events for one host turn. Escape always wins over an Enter
    /// or click in the same event batch; Enter on another focused button
    /// never invokes the search selection. At most one command can execute.
    pub fn handle(
        &mut self,
        owner: Owner,
        ticket: OpenTicket,
        ready: Readiness,
        focus: Focus,
        events: &[Event],
        host: &mut impl Host<Owner>,
    ) -> Outcome {
        if let Err(e) = self.check(owner, ticket) {
            return Outcome::Refused(e);
        }
        if matches!(focus, Focus::Canvas | Focus::Other) {
            return Outcome::Refused(Reject::WrongFocus);
        }
        if events.contains(&Event::Escape) || events.contains(&Event::Close) {
            return self.close(owner, ticket);
        }
        if !ready.ready() {
            return Outcome::Refused(Reject::NotReady);
        }
        for event in events {
            let candidate = match *event {
                Event::Up | Event::Down if focus == Focus::Search => {
                    self.step(*event == Event::Down);
                    continue;
                }
                Event::Enter { repeated: false } => match focus {
                    Focus::Close => return self.close(owner, ticket),
                    Focus::Search => self.selected.ok_or(Reject::NoSelection),
                    Focus::Row(row) => self.check_row(ticket, row),
                    _ => Err(Reject::WrongFocus),
                },
                Event::Click(row) => self.check_row(ticket, row),
                _ => continue,
            };
            let target = match candidate.and_then(|id| command(id).ok_or(Reject::Stale)) {
                Ok(c) => c,
                Err(e) => return Outcome::Refused(e),
            };
            if let Err(reason) = availability(host, owner, target) {
                return Outcome::Refused(Reject::Disabled(reason));
            }
            // Consume the modal before the host receives anything. The old
            // callback can neither activate another row nor replay this one,
            // regardless of Applied/Refused/Uncertain.
            self.modal = Modal::Closing { owner, ticket };
            return Outcome::Invoked(host.invoke(owner, target.target));
        }
        Outcome::NoAction
    }

    /// Parent cancellation on real focus loss/session eviction. Invalid
    /// generations cannot release another owner's modal. Never invoke.
    pub fn cancel(&mut self, owner: Owner, ticket: OpenTicket) -> Result<(), Reject> {
        self.check(owner, ticket)?;
        self.close(owner, ticket);
        Ok(())
    }

    /// Called only after the native owner completes input/focus transfer
    /// (including a cancelled or lost window). No implicit restoration to a
    /// different session; the host owns the actual generation-bound focus.
    pub fn release(&mut self, owner: Owner, ticket: OpenTicket) -> Result<(), Reject> {
        if self.modal != (Modal::Closing { owner, ticket }) {
            return Err(Reject::Stale);
        }
        self.modal = Modal::Closed;
        self.query.clear();
        self.selected = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[derive(Default)]
    struct RecordingHost {
        ctx: Context,
        ready: Vec<Target>,
        seen: Vec<(u64, Target)>,
        owner: u64,
        result: Option<Receipt>,
    }
    impl Host<u64> for RecordingHost {
        fn context(&self, _: u64) -> Context {
            self.ctx
        }
        fn supports(&self, owner: u64, target: Target) -> bool {
            owner == self.owner && self.ready.contains(&target)
        }
        fn invoke(&mut self, owner: u64, target: Target) -> Receipt {
            if !self.supports(owner, target) {
                return Receipt::Refused;
            }
            self.seen.push((owner, target));
            self.result.unwrap_or(Receipt::Applied)
        }
    }

    fn ready() -> Readiness {
        Readiness {
            canvas_shown: true,
            input_quiescent: true,
            commands_drained: true,
            no_other_modal_or_mode: true,
            no_held_or_dragging_input: true,
            no_plugin_key_capture: true,
        }
    }

    fn find(id: &str) -> Result<&'static Command, Reject> {
        CATALOG.iter().find(|c| c.id.as_str() == id).ok_or(Reject::Stale)
    }

    fn row(p: &Palette<u64>, t: OpenTicket, id: &str) -> Result<RowTicket, Reject> {
        p.rows(7, t)?.into_iter().find(|r| r.id.as_str() == id).ok_or(Reject::Stale)
    }

    #[test]
    fn unique_stable_ids_and_targets_with_real_payloads() -> Result<(), Reject> {
        let mut ids = HashSet::new();
        let mut targets = Vec::new();
        for c in CATALOG {
            assert!(ids.insert(c.id));
            assert!(!c.label.is_empty() && !c.description.is_empty() && !c.category.is_empty());
            assert!(
                c.id.as_str().bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
            );
            assert!(!targets.contains(&c.target));
            targets.push(c.target);
            assert_eq!(command(c.id), Some(c));
        }
        assert_eq!(CATALOG.len(), 96);
        assert_eq!(find("history.undo")?.target, Target::Key(KeyIntent::Undo));
        assert_eq!(find("file.save-as")?.target, Target::File(FileIntent::SaveAs));
        assert_eq!(find("panel.palette")?.target, Target::Panel(PanelIntent::Palette));
        assert_eq!(find("view.rotate-clockwise")?.target, Target::Menu(MenuIntent::RotateView { clockwise: true }));
        assert_eq!(find("canvas.flip-vertical")?.target, Target::Menu(MenuIntent::Flip { horizontal: false }));
        assert_eq!(find("export.model-png")?.target, Target::Menu(MenuIntent::Share(ShareFormat::ModelRender)));
        assert_eq!(find("export.layers-pdf")?.target, Target::Menu(MenuIntent::Share(ShareFormat::LayersPdf)));
        assert_eq!(
            find("export.model-animated-hevc")?.target,
            Target::Menu(MenuIntent::ModelAnimated(AnimatedFormat::Hevc))
        );
        assert_eq!(find("study.tritan100")?.target, Target::Menu(MenuIntent::Study(StudyIntent::Tritan100)));
        Ok(())
    }

    #[test]
    fn ranking_search_and_bounded_input_are_deterministic() -> Result<(), Reject> {
        let first = |q: &str| matches(q).first().map(|r| r.id);
        assert_eq!(first("  coLoR   balance "), Some(find("adjust.balance")?.id));
        assert_eq!(first("switch layout"), Some(find("workspace.layouts")?.id));
        assert_eq!(first("Edit Layout"), Some(find("workspace.edit-layout")?.id));
        assert_eq!(first("ctrl/⌘ shift s"), Some(find("file.save-as")?.id));
        assert!(matches("fictitious nonexisting").is_empty());
        assert_eq!(matches(""), CATALOG.iter().collect::<Vec<_>>());
        assert_eq!(matches("png"), matches("PNG"));
        let mut p = Palette::default();
        let t = p.open(7, ready(), Focus::Canvas)?;
        p.set_query(7, t, &"é".repeat(150), Focus::Search)?;
        assert_eq!(p.query().chars().count(), 100);
        Ok(())
    }

    #[test]
    fn workspace_destination_names_find_the_existing_command_without_granting_access() -> Result<(), Reject> {
        let chooser = find("workspace.layouts")?;
        assert_eq!(chooser.target, Target::Menu(MenuIntent::Workspaces));
        let mut host = RecordingHost { owner: 7, ..RecordingHost::default() };
        let mut p = Palette::default();
        let ticket = p.open(7, ready(), Focus::Canvas)?;
        for query in ["Workspaces", "Workspace chooser"] {
            assert_eq!(matches(query), [chooser], "{query}");
            p.set_query(7, ticket, query, Focus::Search)?;
            assert_eq!(p.selected(), Some(chooser.id));
            assert_eq!(
                p.handle(7, ticket, ready(), Focus::Search, &[Event::Enter { repeated: false }], &mut host),
                Outcome::Refused(Reject::Disabled(Disabled::HostUnavailable))
            );
        }
        assert!(p.shields_canvas() && host.seen.is_empty());
        Ok(())
    }

    #[test]
    fn every_command_is_explicitly_unavailable_without_a_host_and_conditions_match() -> Result<(), Reject> {
        let mut host = RecordingHost {
            owner: 7,
            ctx: Context {
                can_paste: true,
                guide: true,
                edit_layout: true,
                time_lapse_recorded: true,
                svg: true,
                study_available: true,
                can_undo: true,
                can_redo: true,
                ..Context::default()
            },
            ..RecordingHost::default()
        };
        for model in [false, true] {
            host.ctx.model = model;
            for c in CATALOG {
                assert!(availability(&host, 7, c).is_err());
            }
        }
        let check = |host: &mut RecordingHost, id: &str, expected| -> Result<(), Reject> {
            let c = find(id)?;
            host.ready.push(c.target);
            assert_eq!(availability(host, 7, c), expected);
            Ok(())
        };
        host.ctx = Context::default();
        check(&mut host, "history.undo", Err(Disabled::NoUndo))?;
        check(&mut host, "history.redo", Err(Disabled::NoRedo))?;
        check(&mut host, "edit.paste", Err(Disabled::EmptyClipboard))?;
        check(&mut host, "canvas.edit-guide", Err(Disabled::EnableDrawingGuide))?;
        check(&mut host, "workspace.edit-layout", Err(Disabled::LayoutNotAllowed))?;
        check(&mut host, "timelapse.replay", Err(Disabled::NoRecording))?;
        check(&mut host, "export.svg", Err(Disabled::NoSvg))?;
        check(&mut host, "study.value3", Err(Disabled::NoStudy))?;
        check(&mut host, "study.off", Ok(()))?;
        check(&mut host, "export.model-obj", Err(Disabled::RequiresModel))?;
        host.ctx.model = true;
        host.ctx.model_flat = true;
        check(&mut host, "model.paint-through", Err(Disabled::RequiresShownModel))?;
        check(&mut host, "canvas.crop", Err(Disabled::RequiresCanvas))?;
        check(&mut host, "edit.paste-private", Err(Disabled::RequiresCanvas))?;
        check(&mut host, "file.save-as", Ok(()))?;
        host.ctx.model_flat = false;
        check(&mut host, "model.paint-through", Ok(()))?;
        Ok(())
    }

    #[test]
    fn selection_identity_survives_query_changes_and_old_rows_never_activate() -> Result<(), Reject> {
        let mut p = Palette::default();
        let t = p.open(7, ready(), Focus::Canvas)?;
        p.set_query(7, t, "canvas", Focus::Search)?;
        let first = p.selected();
        let mut h = RecordingHost { owner: 7, ..RecordingHost::default() };
        assert_eq!(p.handle(7, t, ready(), Focus::Search, &[Event::Down], &mut h), Outcome::NoAction);
        assert_ne!(p.selected(), first);
        let selected = p.selected().ok_or(Reject::NoSelection)?;
        let stale = row(&p, t, selected.as_str())?;
        p.set_query(7, t, "", Focus::Search)?;
        assert_eq!(p.selected(), Some(selected));
        assert_eq!(
            p.handle(7, t, ready(), Focus::Search, &[Event::Click(stale)], &mut h),
            Outcome::Refused(Reject::Stale)
        );
        p.set_query(7, t, "save artwork as", Focus::Search)?;
        assert_eq!(p.selected(), Some(find("file.save-as")?.id));
        p.set_query(7, t, "nonexistent", Focus::Search)?;
        assert_eq!(p.selected(), None);
        assert_eq!(
            p.handle(7, t, ready(), Focus::Search, &[Event::Enter { repeated: false }], &mut h),
            Outcome::Refused(Reject::NoSelection)
        );
        assert!(p.shields_canvas() && h.seen.is_empty());
        p.set_query(7, t, "save artwork as", Focus::Search)?;
        assert_eq!(p.selected(), Some(find("file.save-as")?.id));
        Ok(())
    }

    #[test]
    fn stale_owner_readiness_and_availability_are_checked_again_at_invocation() -> Result<(), Reject> {
        let mut p = Palette::default();
        let mut h = RecordingHost { owner: 7, ..RecordingHost::default() };
        assert_eq!(p.open(7, Readiness::default(), Focus::Canvas), Err(Reject::NotReady));
        assert_eq!(p.open(7, ready(), Focus::Other), Err(Reject::WrongFocus));
        let t = p.open(7, ready(), Focus::Canvas)?;
        let save = find("file.save")?;
        p.set_query(7, t, "save artwork", Focus::Search)?;
        let r = row(&p, t, "file.save")?;
        h.ready.push(save.target);
        assert_eq!(p.handle(8, t, ready(), Focus::Search, &[Event::Click(r)], &mut h), Outcome::Refused(Reject::Stale));
        assert_eq!(
            p.handle(7, t, Readiness::default(), Focus::Search, &[Event::Click(r)], &mut h),
            Outcome::Refused(Reject::NotReady)
        );
        h.ready.clear();
        assert_eq!(
            p.handle(7, t, ready(), Focus::Search, &[Event::Click(r)], &mut h),
            Outcome::Refused(Reject::Disabled(Disabled::HostUnavailable))
        );
        assert!(h.seen.is_empty() && p.shields_canvas());
        h.ready.push(save.target);
        assert_eq!(
            p.handle(7, t, ready(), Focus::Search, &[Event::Click(r)], &mut h),
            Outcome::Invoked(Receipt::Applied)
        );
        assert_eq!(h.seen, [(7, save.target)]);
        Ok(())
    }

    #[test]
    fn escape_close_repeat_and_focus_do_not_activate_canvas_or_selected_row() -> Result<(), Reject> {
        let mut p = Palette::default();
        let target = find("file.save")?.target;
        let mut h = RecordingHost { owner: 7, ready: vec![target], ..RecordingHost::default() };
        let t = p.open(7, ready(), Focus::Canvas)?;
        p.set_query(7, t, "save artwork", Focus::Search)?;
        let r = row(&p, t, "file.save")?;
        assert_eq!(
            p.handle(7, t, ready(), Focus::Search, &[Event::Enter { repeated: true }], &mut h),
            Outcome::NoAction
        );
        assert_eq!(
            p.handle(7, t, ready(), Focus::Other, &[Event::Click(r)], &mut h),
            Outcome::Refused(Reject::WrongFocus)
        );
        assert_eq!(
            p.handle(7, t, ready(), Focus::Row(r), &[Event::Enter { repeated: false }, Event::Escape], &mut h),
            Outcome::Closed
        );
        assert!(p.shields_canvas() && h.seen.is_empty());
        assert_eq!(p.open(7, ready(), Focus::Canvas), Err(Reject::Busy));
        assert_eq!(p.release(8, t), Err(Reject::Stale));
        p.release(7, t)?;
        assert!(!p.shields_canvas());
        let next = p.open(7, ready(), Focus::Canvas)?;
        assert_ne!(next, t);
        assert_eq!(
            p.handle(7, next, ready(), Focus::Close, &[Event::Enter { repeated: false }], &mut h),
            Outcome::Closed
        );
        assert!(h.seen.is_empty());
        Ok(())
    }

    #[test]
    fn exactly_once_invocation_even_for_refused_and_uncertain_receipts() -> Result<(), Reject> {
        let mut p = Palette::default();
        let target = find("file.save")?.target;
        for result in [Receipt::Applied, Receipt::Refused, Receipt::Uncertain] {
            let mut h =
                RecordingHost { owner: 7, ready: vec![target], result: Some(result), ..RecordingHost::default() };
            let t = p.open(7, ready(), Focus::Canvas)?;
            p.set_query(7, t, "save artwork", Focus::Search)?;
            let r = row(&p, t, "file.save")?;
            assert_eq!(
                p.handle(7, t, ready(), Focus::Row(r), &[Event::Enter { repeated: false }, Event::Click(r)], &mut h),
                Outcome::Invoked(result)
            );
            assert_eq!(
                p.handle(7, t, ready(), Focus::Row(r), &[Event::Click(r)], &mut h),
                Outcome::Refused(Reject::Stale)
            );
            assert_eq!(h.seen, [(7, target)]);
            p.release(7, t)?;
            let next = p.open(7, ready(), Focus::Canvas)?;
            assert_eq!(
                p.handle(7, next, ready(), Focus::Search, &[Event::Click(r)], &mut h),
                Outcome::Refused(Reject::Stale)
            );
            p.cancel(7, next)?;
            p.release(7, next)?;
        }
        Ok(())
    }

    #[cfg(feature = "core-adapter")]
    #[test]
    fn key_and_view_study_mapping_use_the_actual_core_types() {
        use menrva_core::{AppCommand, KeyShortcut as K, ViewStudy as S};
        for (intent, key) in [
            (KeyIntent::Undo, K::Undo),
            (KeyIntent::Redo, K::Redo),
            (KeyIntent::FitView, K::FitView),
            (KeyIntent::Paint, K::Paint),
            (KeyIntent::Erase, K::Erase),
            (KeyIntent::Colours, K::Colours),
            (KeyIntent::Layers, K::Layers),
            (KeyIntent::Selection, K::Selection),
            (KeyIntent::Transform, K::Transform),
            (KeyIntent::HueSaturationBrightness, K::HueSaturationBrightness),
            (KeyIntent::ColourBalance, K::ColourBalance),
            (KeyIntent::SwapColours, K::SwapColours),
            (KeyIntent::Actions, K::Actions),
        ] {
            assert_eq!(intent.app_command(), AppCommand::Key { shortcut: key });
        }
        let studies = [
            StudyIntent::Off,
            StudyIntent::Value3,
            StudyIntent::Value5,
            StudyIntent::Value11,
            StudyIntent::Protan50,
            StudyIntent::Protan100,
            StudyIntent::Deutan50,
            StudyIntent::Deutan100,
            StudyIntent::Tritan50,
            StudyIntent::Tritan100,
        ];
        assert_eq!(studies.map(StudyIntent::core_study), S::ALL);
    }
}
