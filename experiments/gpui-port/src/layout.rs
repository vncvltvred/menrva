//! Interface-only state. Does not own artwork, documents, or tool settings.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Studio,
    Canvas,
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
        matches!(self.layout, Layout::Studio)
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
        for layout in [Layout::Studio, Layout::Canvas] {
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
}
