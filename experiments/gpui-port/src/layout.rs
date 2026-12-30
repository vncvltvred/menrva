//! Interface-only state. Does not own artwork, documents, or tool settings.
//! Panel requests express workspace chrome, never permission to change a
//! document mode or manufacture controls that have not been ported.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Studio,
    Canvas,
    Colour,
    BrushMaterial,
    LayersComposite,
    ReferencePerspective,
    Animation,
    TypeGraphic,
    Texture3d,
    ScientificStudy,
}

impl Layout {
    pub const ALL: [Self; 10] = [
        Self::Studio,
        Self::Canvas,
        Self::Colour,
        Self::BrushMaterial,
        Self::LayersComposite,
        Self::ReferencePerspective,
        Self::Animation,
        Self::TypeGraphic,
        Self::Texture3d,
        Self::ScientificStudy,
    ];

    /// Compatible with shipping desktop built-in workspace identifiers.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Studio => "studio",
            Self::Canvas => "canvas-focus",
            Self::Colour => "color",
            Self::BrushMaterial => "brush-material",
            Self::LayersComposite => "layers-composite",
            Self::ReferencePerspective => "reference-perspective",
            Self::Animation => "animation",
            Self::TypeGraphic => "type-graphic",
            Self::Texture3d => "3d-texture",
            Self::ScientificStudy => "scientific-study",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Studio => "Studio",
            Self::Canvas => "Canvas only",
            Self::Colour => "Colour & Munsell",
            Self::BrushMaterial => "Brush & material",
            Self::LayersComposite => "Layers & composite",
            Self::ReferencePerspective => "Reference & perspective",
            Self::Animation => "Animation & pages",
            Self::TypeGraphic => "Type & graphic",
            Self::Texture3d => "Model & texture",
            Self::ScientificStudy => "Scientific study",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|preset| preset.key() == key)
    }

    /// Unknown persisted identities fall back safely; the caller decides
    /// whether/when to write a replacement preference.
    pub fn restored(key: &str) -> Self {
        Self::from_key(key).unwrap_or(Self::Studio)
    }

    /// Stable chooser navigation, not a global input handler.
    pub fn step(self, backwards: bool) -> Self {
        cycle(&Self::ALL, self, backwards)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inspector {
    Layers,
    Colour,
    Brush,
}

impl Inspector {
    pub const ALL: [Self; 3] = [Self::Layers, Self::Colour, Self::Brush];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Layers => "Layers",
            Self::Colour => "Colour",
            Self::Brush => "Brush",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Layers => "Document layer controls will live here.",
            Self::Colour => "Munsell, palettes and colour studies will live here.",
            Self::Brush => "Brush library and material settings will live here.",
        }
    }

    pub const fn panel(self) -> Panel {
        match self {
            Self::Layers => Panel::Layers,
            Self::Colour => Panel::Colour,
            Self::Brush => Panel::Brush,
        }
    }
}

/// Semantic destinations, deliberately independent of actual native control
/// availability. A document-specific command must still consult its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Tools,
    Layers,
    Colour,
    Brush,
    Actions,
    Adjustments,
    Reference,
    Guides,
    Animation,
    TextGraphic,
    ModelTexture,
    ScientificStudy,
    PaletteHistory,
    Library,
    Files,
    Settings,
}

impl Panel {
    /// Always-available discovery order, including in Canvas-only mode.
    pub const ALL: [Self; 16] = [
        Self::Tools,
        Self::Layers,
        Self::Colour,
        Self::Brush,
        Self::Actions,
        Self::Adjustments,
        Self::Reference,
        Self::Guides,
        Self::Animation,
        Self::TextGraphic,
        Self::ModelTexture,
        Self::ScientificStudy,
        Self::PaletteHistory,
        Self::Library,
        Self::Files,
        Self::Settings,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Tools => "Tools",
            Self::Layers => "Layers",
            Self::Colour => "Colour",
            Self::Brush => "Brush & material",
            Self::Actions => "Canvas actions",
            Self::Adjustments => "Adjustments",
            Self::Reference => "Reference",
            Self::Guides => "Guides & perspective",
            Self::Animation => "Animation & pages",
            Self::TextGraphic => "Text & graphic",
            Self::ModelTexture => "Model & texture",
            Self::ScientificStudy => "Scientific study",
            Self::PaletteHistory => "Palette history",
            Self::Library => "Library",
            Self::Files => "Gallery & files",
            Self::Settings => "Settings",
        }
    }

    /// Pure navigation for a focused feature chooser (arrow keys). This does
    /// not open a panel, steal focus, or dispatch an artwork command.
    pub fn step(self, backwards: bool) -> Self {
        cycle(&Self::ALL, self, backwards)
    }
}

fn cycle<T: Copy + PartialEq>(items: &[T], current: T, backwards: bool) -> T {
    // Callers provide a non-empty closed enum inventory containing current.
    // Avoid a potentially unbounded iterator even if future callers change.
    if backwards {
        items
            .iter()
            .copied()
            .zip(items.iter().copied().cycle().skip(1))
            .find_map(|(previous, next)| (next == current).then_some(previous))
            .unwrap_or(current)
    } else {
        items
            .iter()
            .copied()
            .zip(items.iter().copied().cycle().skip(1))
            .find_map(|(previous, next)| (previous == current).then_some(next))
            .unwrap_or(current)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellLayout {
    pub layout: Layout,
    pub inspector: Inspector,
}

impl Default for ShellLayout {
    fn default() -> Self {
        Self { layout: Layout::Studio, inspector: Inspector::Layers }
    }
}

impl ShellLayout {
    pub fn set_layout(&mut self, layout: Layout) {
        self.layout = layout;
    }

    pub fn set_inspector(&mut self, inspector: Inspector) {
        self.inspector = inspector;
    }

    pub const fn panels_visible(self) -> bool {
        !matches!(self.layout, Layout::Canvas)
    }

    /// The workspace preference persists only layout identity. Inspector
    /// selection, document mode, tools and artwork are orthogonal state.
    pub fn restore_layout(&mut self, key: &str) {
        self.set_layout(Layout::restored(key));
    }

    /// Pure layout for the available logical body extent, excluding title,
    /// status, and any other caller-owned chrome. Drawers are explicit
    /// destinations in the common feature chooser, not permanent overlays.
    pub fn plan(self, width: u32, height: u32) -> LayoutPlan {
        use Panel::{
            Adjustments, Animation, Brush, Colour, Guides, Layers, ModelTexture, PaletteHistory, Reference,
            ScientificStudy, TextGraphic,
        };
        let dock = |panel, extent| Some(DockedPanel { panel, extent });
        let (rail, primary, secondary, bottom) = match self.layout {
            Layout::Studio => (56, (Side::Right, dock(self.inspector.panel(), 320)), None, None),
            Layout::Canvas => (0, (Side::Right, None), None, None),
            Layout::Colour => (56, (Side::Right, dock(Colour, 360)), None, dock(PaletteHistory, 72)),
            Layout::BrushMaterial => (56, (Side::Left, dock(Brush, 340)), None, None),
            Layout::LayersComposite => (56, (Side::Right, dock(Layers, 400)), dock(Adjustments, 280), None),
            Layout::ReferencePerspective => (56, (Side::Left, dock(Reference, 340)), dock(Guides, 240), None),
            Layout::Animation => (56, (Side::Right, dock(Layers, 288)), None, dock(Animation, 148)),
            Layout::TypeGraphic => (56, (Side::Right, dock(TextGraphic, 348)), None, None),
            Layout::Texture3d => (56, (Side::Right, dock(ModelTexture, 376)), dock(Brush, 280), None),
            Layout::ScientificStudy => (56, (Side::Right, dock(ScientificStudy, 400)), dock(Colour, 280), None),
        };

        let mut plan = LayoutPlan {
            rail_width: 0,
            left: None,
            right: None,
            bottom: None,
            canvas_width: width,
            canvas_height: height,
        };
        if self.layout == Layout::Canvas {
            return plan;
        }
        // Preserve at least a 600×400 logical drawing area whenever the
        // available body allows it; tiny bodies reserve no panel extents.
        // Primary yields only after the secondary, bottom independently.
        let horizontal_budget = width.saturating_sub(600);
        if horizontal_budget >= rail && height >= 400 {
            plan.rail_width = rail;
            let remaining = horizontal_budget - rail;
            if let Some(primary_panel) = primary.1
                && primary_panel.extent <= remaining
            {
                match primary.0 {
                    Side::Left => plan.left = Some(primary_panel),
                    Side::Right => plan.right = Some(primary_panel),
                }
                if let Some(secondary_panel) = secondary
                    && secondary_panel.extent <= remaining - primary_panel.extent
                {
                    match primary.0 {
                        Side::Left => plan.right = Some(secondary_panel),
                        Side::Right => plan.left = Some(secondary_panel),
                    }
                }
            }
        }
        if let Some(deck) = bottom
            && width >= 600
            && deck.extent <= height.saturating_sub(400)
        {
            plan.bottom = Some(deck);
        }
        plan.canvas_width =
            width - plan.rail_width - plan.left.map_or(0, |p| p.extent) - plan.right.map_or(0, |p| p.extent);
        plan.canvas_height = height - plan.bottom.map_or(0, |p| p.extent);
        plan
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DockedPanel {
    pub panel: Panel,
    /// Width for side docks; height for bottom dock. Logical points.
    pub extent: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Rail,
    Left,
    Right,
    Bottom,
    /// Reachable via the same feature chooser, irrespective of workspace.
    Drawer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutPlan {
    pub rail_width: u32,
    pub left: Option<DockedPanel>,
    pub right: Option<DockedPanel>,
    pub bottom: Option<DockedPanel>,
    pub canvas_width: u32,
    pub canvas_height: u32,
}

impl LayoutPlan {
    pub fn placement(self, panel: Panel) -> Placement {
        if panel == Panel::Tools && self.rail_width > 0 {
            Placement::Rail
        } else if self.left.is_some_and(|dock| dock.panel == panel) {
            Placement::Left
        } else if self.right.is_some_and(|dock| dock.panel == panel) {
            Placement::Right
        } else if self.bottom.is_some_and(|dock| dock.panel == panel) {
            Placement::Bottom
        } else {
            Placement::Drawer
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_mode_hides_panels_but_retains_selection() {
        let mut shell = ShellLayout::default();
        shell.set_inspector(Inspector::Colour);
        shell.set_layout(Layout::Canvas);
        assert!(!shell.panels_visible());
        assert_eq!(shell.inspector, Inspector::Colour);
        shell.set_layout(Layout::Studio);
        assert!(shell.panels_visible());
        assert_eq!(shell.inspector, Inspector::Colour);
    }

    #[test]
    fn selecting_an_inspector_is_orthogonal_to_layout() {
        for layout in Layout::ALL {
            let mut shell = ShellLayout::default();
            shell.set_layout(layout);
            for inspector in Inspector::ALL {
                shell.set_inspector(inspector);
                assert_eq!(shell.layout, layout);
                assert_eq!(shell.inspector, inspector);
                assert!(!inspector.label().is_empty());
                assert!(!inspector.description().is_empty());
            }
        }
    }

    #[test]
    fn exact_shipping_keys_roundtrip_and_chooser_wraps() {
        let keys = [
            "studio",
            "canvas-focus",
            "color",
            "brush-material",
            "layers-composite",
            "reference-perspective",
            "animation",
            "type-graphic",
            "3d-texture",
            "scientific-study",
        ];
        for (preset, key) in Layout::ALL.into_iter().zip(keys) {
            assert_eq!(preset.key(), key);
            assert_eq!(Layout::from_key(key), Some(preset));
            assert_eq!(Layout::restored(key), preset);
            assert!(!preset.label().is_empty());
            assert_eq!(preset.step(false).step(true), preset);
            assert_eq!(preset.step(true).step(false), preset);
        }
        assert_eq!(Layout::Studio.step(true), Layout::ScientificStudy);
        assert_eq!(Layout::ScientificStudy.step(false), Layout::Studio);
        let mut shell = ShellLayout { layout: Layout::Animation, inspector: Inspector::Brush };
        for key in ["", "Studio", "custom:42", "legacy", "color\n", "unrecognized"] {
            assert_eq!(Layout::from_key(key), None);
            shell.restore_layout(key);
            assert_eq!(shell.layout, Layout::Studio);
            assert_eq!(shell.inspector, Inspector::Brush);
        }
    }

    #[test]
    fn wide_presets_have_distinct_meaningful_geometry() {
        let mut previous = Vec::new();
        for layout in Layout::ALL {
            let shell = ShellLayout { layout, ..ShellLayout::default() };
            let plan = shell.plan(1600, 800);
            assert!(!previous.contains(&plan));
            previous.push(plan);
            let wanted = match layout {
                Layout::Studio => (Panel::Layers, Placement::Right),
                Layout::Canvas => (Panel::Layers, Placement::Drawer),
                Layout::Colour => (Panel::Colour, Placement::Right),
                Layout::BrushMaterial => (Panel::Brush, Placement::Left),
                Layout::LayersComposite => (Panel::Adjustments, Placement::Left),
                Layout::ReferencePerspective => (Panel::Reference, Placement::Left),
                Layout::Animation => (Panel::Animation, Placement::Bottom),
                Layout::TypeGraphic => (Panel::TextGraphic, Placement::Right),
                Layout::Texture3d => (Panel::ModelTexture, Placement::Right),
                Layout::ScientificStudy => (Panel::ScientificStudy, Placement::Right),
            };
            assert_eq!(plan.placement(wanted.0), wanted.1);
        }
    }

    #[test]
    fn every_inspector_survives_all_layout_transitions_and_restore() {
        for inspector in Inspector::ALL {
            for from in Layout::ALL {
                for to in Layout::ALL {
                    let mut shell = ShellLayout { layout: from, inspector };
                    let original = shell.plan(1600, 800);
                    shell.set_layout(to);
                    assert_eq!(shell.inspector, inspector);
                    shell.restore_layout(from.key());
                    assert_eq!(shell.inspector, inspector);
                    assert_eq!(shell.plan(1600, 800), original);
                }
            }
        }
    }

    #[test]
    fn narrow_body_prioritizes_canvas_at_every_boundary() {
        let widths = [
            0,
            1,
            320,
            599,
            600,
            655,
            656,
            943,
            944,
            975,
            976,
            995,
            996,
            1015,
            1016,
            1055,
            1056,
            1057,
            1335,
            1336,
            1600,
            u32::MAX,
        ];
        let heights = [0, 1, 399, 400, 471, 472, 547, 548, 800, u32::MAX];
        for layout in Layout::ALL {
            for inspector in Inspector::ALL {
                let shell = ShellLayout { layout, inspector };
                for width in widths {
                    for height in heights {
                        let plan = shell.plan(width, height);
                        assert_eq!(
                            plan.canvas_width
                                + plan.rail_width
                                + plan.left.map_or(0, |p| p.extent)
                                + plan.right.map_or(0, |p| p.extent),
                            width
                        );
                        assert_eq!(plan.canvas_height + plan.bottom.map_or(0, |p| p.extent), height);
                        assert!(plan.canvas_width >= width.min(600));
                        assert!(plan.canvas_height >= height.min(400));
                        if layout == Layout::Canvas {
                            assert_eq!(plan.canvas_width, width);
                            assert_eq!(plan.canvas_height, height);
                        }
                        assert_eq!(plan, shell.plan(width, height));
                        assert_eq!(shell, ShellLayout { layout, inspector });
                        for panel in Panel::ALL {
                            let occurrences = usize::from(panel == Panel::Tools && plan.rail_width > 0)
                                + usize::from(plan.left.is_some_and(|p| p.panel == panel))
                                + usize::from(plan.right.is_some_and(|p| p.panel == panel))
                                + usize::from(plan.bottom.is_some_and(|p| p.panel == panel));
                            assert!(occurrences <= 1);
                            assert_eq!(plan.placement(panel) == Placement::Drawer, occurrences == 0);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn primary_dock_yields_after_secondary_and_does_not_change_selection() {
        let shell = ShellLayout { layout: Layout::LayersComposite, inspector: Inspector::Colour };
        let wide = shell.plan(1336, 800);
        assert_eq!(wide.placement(Panel::Layers), Placement::Right);
        assert_eq!(wide.placement(Panel::Adjustments), Placement::Left);
        let one_dock = shell.plan(1335, 800);
        assert_eq!(one_dock.placement(Panel::Layers), Placement::Right);
        assert_eq!(one_dock.placement(Panel::Adjustments), Placement::Drawer);
        let narrow = shell.plan(1055, 800);
        assert_eq!(narrow.placement(Panel::Layers), Placement::Drawer);
        assert_eq!(shell.inspector, Inspector::Colour);
        assert_eq!(shell.plan(1336, 800), wide);
    }

    #[test]
    fn feature_discovery_visits_every_destination_even_in_canvas_only() {
        let mut seen = Vec::new();
        let mut panel = Panel::Tools;
        let shell = ShellLayout { layout: Layout::Canvas, inspector: Inspector::Colour };
        let plan = shell.plan(1600, 800);
        for _ in Panel::ALL {
            assert!(!seen.contains(&panel));
            assert!(!panel.label().is_empty());
            assert_eq!(plan.placement(panel), Placement::Drawer);
            assert_eq!(panel.step(false).step(true), panel);
            assert_eq!(panel.step(true).step(false), panel);
            seen.push(panel);
            panel = panel.step(false);
        }
        assert_eq!(seen, Panel::ALL);
        assert_eq!(panel, Panel::Tools);
        assert_eq!(panel.step(true), Panel::Settings);
        assert_eq!(shell.inspector, Inspector::Colour);
    }
}
