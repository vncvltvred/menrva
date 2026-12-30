//! Opaque display-referred chrome tokens only. No artwork pixel, document
//! profile, proof transform, brush colour, neutral study or renderer input.

use crate::panel_chrome::PanelTokens;

/// A private 24-bit token. Public construction is intentionally limited to
/// the palette so callers cannot slip an artwork RGBA value into this type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChromeRgb(u32);

impl ChromeRgb {
    pub const fn hex(self) -> u32 {
        self.0
    }

    /// WCAG 2.x sRGB relative luminance (opaque colour, normalized to 0..1).
    /// This is a chrome contrast check, not calibrated display luminance.
    pub fn luminance(self) -> f64 {
        let [_, r, g, b] = self.0.to_be_bytes();
        let linear = |channel: u8| {
            let value = f64::from(channel) / 255.0;
            if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }

    pub fn contrast(self, other: Self) -> f64 {
        let a = self.luminance();
        let b = other.luminance();
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    NeutralDark,
    NeutralLight,
}

impl Theme {
    pub const ALL: [Self; 2] = [Self::NeutralDark, Self::NeutralLight];

    /// Stable application-shell identity only, not a preferences writer.
    pub const fn key(self) -> &'static str {
        match self {
            Self::NeutralDark => "neutral-dark",
            Self::NeutralLight => "neutral-light",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::NeutralDark => "Neutral dark",
            Self::NeutralLight => "Neutral light",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.key() == key)
    }

    pub const fn tokens(self) -> ChromeTokens {
        match self {
            Self::NeutralDark => ChromeTokens {
                chrome: ChromeRgb(0x19181a),
                panel: ChromeRgb(0x222124),
                recessed: ChromeRgb(0x19181a),
                selected: ChromeRgb(0x51282f),
                hover: ChromeRgb(0x2b2a2d),
                selected_hover: ChromeRgb(0x49232a),
                text: ChromeRgb(0xece7e2),
                secondary: ChromeRgb(0xbbb2b5),
                disabled: ChromeRgb(0xb3a8ac),
                focus: ChromeRgb(0x50b8aa),
                selected_edge: ChromeRgb(0xe1828c),
                control_edge: ChromeRgb(0x848184),
                decorative_line: ChromeRgb(0x343136),
                error: ChromeRgb(0xf09b9f),
            },
            Self::NeutralLight => ChromeTokens {
                chrome: ChromeRgb(0xf1f1f1),
                panel: ChromeRgb(0xe8e8e8),
                recessed: ChromeRgb(0xffffff),
                selected: ChromeRgb(0xead2d7),
                hover: ChromeRgb(0xe3e0e1),
                selected_hover: ChromeRgb(0xf1dce0),
                text: ChromeRgb(0x262326),
                secondary: ChromeRgb(0x51494d),
                disabled: ChromeRgb(0x62585b),
                focus: ChromeRgb(0x176961),
                selected_edge: ChromeRgb(0x8f3648),
                control_edge: ChromeRgb(0x817579),
                decorative_line: ChromeRgb(0xb6b6b6),
                error: ChromeRgb(0x9b3039),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceRole {
    Chrome,
    Panel,
    Recessed,
    Selected,
}

impl SurfaceRole {
    pub const ALL: [Self; 4] = [Self::Chrome, Self::Panel, Self::Recessed, Self::Selected];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextRole {
    Primary,
    Secondary,
    Disabled,
    Error,
}

impl TextRole {
    pub const ALL: [Self; 4] = [Self::Primary, Self::Secondary, Self::Disabled, Self::Error];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeRole {
    /// Required control boundary.
    Control,
    /// Actual keyboard focus, independent from selected state.
    Focus,
    /// Explicit selection marker, not merely the coloured fill.
    Selected,
    /// Nonessential decoration only, not an interactivity/state boundary.
    Decorative,
}

impl EdgeRole {
    pub const REQUIRED: [Self; 3] = [Self::Control, Self::Focus, Self::Selected];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChromeTokens {
    chrome: ChromeRgb,
    panel: ChromeRgb,
    recessed: ChromeRgb,
    selected: ChromeRgb,
    hover: ChromeRgb,
    selected_hover: ChromeRgb,
    text: ChromeRgb,
    secondary: ChromeRgb,
    disabled: ChromeRgb,
    focus: ChromeRgb,
    selected_edge: ChromeRgb,
    control_edge: ChromeRgb,
    decorative_line: ChromeRgb,
    error: ChromeRgb,
}

impl ChromeTokens {
    pub const fn surface(self, role: SurfaceRole) -> ChromeRgb {
        match role {
            SurfaceRole::Chrome => self.chrome,
            SurfaceRole::Panel => self.panel,
            SurfaceRole::Recessed => self.recessed,
            SurfaceRole::Selected => self.selected,
        }
    }

    /// Opaque button hover surface. Selection keeps its crimson identity.
    /// Decorative divider colours are not qualified control backgrounds.
    pub const fn hover_surface(self, selected: bool) -> ChromeRgb {
        if selected { self.selected_hover } else { self.hover }
    }

    pub const fn text(self, role: TextRole) -> ChromeRgb {
        match role {
            TextRole::Primary => self.text,
            TextRole::Secondary => self.secondary,
            TextRole::Disabled => self.disabled,
            TextRole::Error => self.error,
        }
    }

    pub const fn edge(self, role: EdgeRole) -> ChromeRgb {
        match role {
            EdgeRole::Control => self.control_edge,
            EdgeRole::Focus => self.focus,
            EdgeRole::Selected => self.selected_edge,
            EdgeRole::Decorative => self.decorative_line,
        }
    }

    /// Existing panel/status/toolbar consumers use one divider token for both
    /// decoration and functional button boundaries. Supply the qualified
    /// boundary rather than the quieter nonessential decorative line.
    pub const fn panel_tokens(self) -> PanelTokens {
        PanelTokens {
            surface: self.panel.hex(),
            recessed: self.recessed.hex(),
            divider: self.control_edge.hex(),
            text: self.text.hex(),
            secondary: self.secondary.hex(),
            focus: self.focus.hex(),
            error: self.error.hex(),
        }
    }

    pub const fn control(self, state: ControlState) -> ControlPaint {
        ControlPaint {
            surface: if state.selected { self.selected } else { self.recessed },
            text: if state.enabled { self.text } else { self.disabled },
            boundary: self.control_edge,
            indicator: if state.selected { Some(self.selected_edge) } else { None },
            focus_ring: if state.enabled && state.focused { Some(self.focus) } else { None },
            state_label: match (state.enabled, state.selected) {
                (true, false) => "Available",
                (true, true) => "Selected",
                (false, false) => "Unavailable",
                (false, true) => "Selected, unavailable",
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlState {
    pub selected: bool,
    pub enabled: bool,
    pub focused: bool,
}

/// Semantic state is not encoded by tint alone. Consumers must render the
/// indicator/outline/label where appropriate and preserve actual a11y state;
/// this palette does not install focus, roles, disabled actions or keymaps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlPaint {
    pub surface: ChromeRgb,
    pub text: ChromeRgb,
    pub boundary: ChromeRgb,
    pub indicator: Option<ChromeRgb>,
    pub focus_ring: Option<ChromeRgb>,
    pub state_label: &'static str,
}

/// Logical GPUI points (not physical pixels or print points). Theme changes
/// never alter the layout planner or target size. No canvas/brush geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChromeMetrics {
    pub target_min: u32,
    pub padding: u32,
    pub group_gap: u32,
    pub corner: u32,
    pub border: u32,
    pub focus_ring: u32,
    pub selected_marker: u32,
    pub title_text: u32,
    pub body_text: u32,
    pub secondary_text: u32,
}

impl ChromeMetrics {
    pub const STANDARD: Self = Self {
        target_min: 44,
        padding: 8,
        group_gap: 8,
        corner: 6,
        border: 1,
        focus_ring: 2,
        selected_marker: 2,
        title_text: 16,
        body_text: 14,
        secondary_text: 12,
    };
}

// --- Native adapters, compiled by the GPUI experiment ---
pub mod native {
    use super::*;
    use crate::{native_focus::FocusColours, workspace_controls::native::WorkspaceColours};

    /// GPUI rgb consumes 0xRRGGBB and sets alpha to 1.0; do not use rgba
    /// (which interprets the low byte as alpha) or premultiplication.
    pub fn colour(token: ChromeRgb) -> gpui::Rgba {
        gpui::rgb(token.hex())
    }

    pub const fn workspace_colours(tokens: ChromeTokens) -> WorkspaceColours {
        WorkspaceColours {
            panel: tokens.panel.hex(),
            edge: tokens.control_edge.hex(),
            ink: tokens.text.hex(),
            muted: tokens.secondary.hex(),
            selected: tokens.selected.hex(),
            cursor_edge: tokens.focus.hex(),
        }
    }

    pub const fn focus_colours(tokens: ChromeTokens) -> FocusColours {
        FocusColours { normal_edge: tokens.control_edge.hex(), focused_edge: tokens.focus.hex() }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn native_adapter_maps_opaque_rgb_and_existing_consumer_tokens() {
            for theme in Theme::ALL {
                let tokens = theme.tokens();
                for surface in SurfaceRole::ALL {
                    let token = tokens.surface(surface);
                    let value = colour(token);
                    let [_, r, g, b] = token.hex().to_be_bytes();
                    assert_eq!(value.a, 1.0);
                    assert_eq!(value.r, f32::from(r) / 255.0);
                    assert_eq!(value.g, f32::from(g) / 255.0);
                    assert_eq!(value.b, f32::from(b) / 255.0);
                }
                let workspace = workspace_colours(tokens);
                let focus = focus_colours(tokens);
                let panel = tokens.panel_tokens();
                assert_eq!(workspace.panel, panel.surface);
                assert_eq!(workspace.ink, panel.text);
                assert_eq!(workspace.muted, panel.secondary);
                assert_eq!(workspace.selected, tokens.surface(SurfaceRole::Selected).hex());
                assert_eq!(workspace.edge, panel.divider);
                assert_eq!(workspace.cursor_edge, panel.focus);
                assert_eq!(focus.normal_edge, panel.divider);
                assert_eq!(focus.focused_edge, panel.focus);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_identity_is_stable_and_unknown_keys_are_not_invented() {
        assert_eq!(Theme::ALL.map(Theme::key), ["neutral-dark", "neutral-light"]);
        for theme in Theme::ALL {
            assert_eq!(Theme::from_key(theme.key()), Some(theme));
            assert!(!theme.label().is_empty());
        }
        for key in ["", "dark", "light", "NeutralDark", "neutral-dark\n"] {
            assert_eq!(Theme::from_key(key), None);
        }
        assert_ne!(Theme::NeutralDark.tokens(), Theme::NeutralLight.tokens());
    }

    #[test]
    fn wcag_luminance_matches_known_reference_and_contrast_symmetry() {
        let black = ChromeRgb(0x000000);
        let white = ChromeRgb(0xffffff);
        let mid = ChromeRgb(0x808080);
        assert_eq!(black.luminance(), 0.0);
        assert!((white.luminance() - 1.0).abs() < 1e-12);
        assert!((mid.luminance() - 0.2158605001).abs() < 1e-9);
        assert!((white.contrast(black) - 21.0).abs() < 1e-12);
        assert_eq!(mid.contrast(mid), 1.0);
        assert_eq!(mid.contrast(white), white.contrast(mid));
    }

    #[test]
    fn all_text_roles_meet_normal_text_contrast_on_all_surfaces() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            for surface in SurfaceRole::ALL {
                let bg = tokens.surface(surface);
                assert!(bg.hex() <= 0xffffff);
                for role in TextRole::ALL {
                    let ink = tokens.text(role);
                    assert!(ink.hex() <= 0xffffff);
                    assert!(ink.contrast(bg) >= 4.5, "{theme:?} {role:?} / {surface:?}: {}", ink.contrast(bg));
                }
            }
        }
    }

    #[test]
    fn required_edges_meet_nontext_contrast_and_decorative_lines_are_not_boundaries() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            for surface in SurfaceRole::ALL {
                let bg = tokens.surface(surface);
                for edge in EdgeRole::REQUIRED {
                    assert!(
                        tokens.edge(edge).contrast(bg) >= 3.0,
                        "{theme:?} {edge:?} / {surface:?}: {}",
                        tokens.edge(edge).contrast(bg)
                    );
                }
                // Deliberately quiet separation does not substitute for an
                // interaction boundary or selected/focused state marker.
                assert!(tokens.edge(EdgeRole::Decorative).contrast(bg) < 3.0);
            }
            assert_ne!(tokens.edge(EdgeRole::Focus), tokens.edge(EdgeRole::Selected));
        }
    }

    #[test]
    fn actual_button_hover_surfaces_preserve_selection_and_qualified_edges() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let plain = tokens.hover_surface(false);
            let selected = tokens.hover_surface(true);
            assert_ne!(plain, tokens.surface(SurfaceRole::Chrome));
            assert_ne!(selected, tokens.surface(SurfaceRole::Selected));
            assert_ne!(selected, plain);
            let [_, r, g, b] = selected.hex().to_be_bytes();
            assert!(r > g && r > b, "selected hover retains crimson");
            for bg in [plain, selected] {
                for role in TextRole::ALL {
                    assert!(tokens.text(role).contrast(bg) >= 4.5, "{theme:?} {role:?} hover");
                }
                for role in EdgeRole::REQUIRED {
                    assert!(tokens.edge(role).contrast(bg) >= 3.0, "{theme:?} {role:?} hover");
                }
            }
        }
    }

    #[test]
    fn selected_disabled_and_focused_are_independent_and_readable() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            for selected in [false, true] {
                for enabled in [false, true] {
                    for focused in [false, true] {
                        let paint = tokens.control(ControlState { selected, enabled, focused });
                        assert_eq!(paint.indicator.is_some(), selected);
                        assert_eq!(paint.focus_ring.is_some(), enabled && focused);
                        assert!(paint.text.contrast(paint.surface) >= 4.5);
                        assert!(paint.boundary.contrast(paint.surface) >= 3.0);
                        assert_eq!(
                            paint.text,
                            tokens.text(if enabled { TextRole::Primary } else { TextRole::Disabled })
                        );
                        if let Some(indicator) = paint.indicator {
                            assert!(indicator.contrast(paint.surface) >= 3.0);
                        }
                        if let Some(ring) = paint.focus_ring {
                            assert!(ring.contrast(paint.surface) >= 3.0);
                        }
                        assert_eq!(
                            paint.state_label.contains("unavailable") || paint.state_label == "Unavailable",
                            !enabled
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn actual_panel_consumer_receives_opaque_qualified_roles() {
        assert_eq!(PanelTokens::DARK, Theme::NeutralDark.tokens().panel_tokens());
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let panel = tokens.panel_tokens();
            assert_eq!(panel.surface, tokens.surface(SurfaceRole::Panel).hex());
            assert_eq!(panel.recessed, tokens.surface(SurfaceRole::Recessed).hex());
            assert_eq!(panel.divider, tokens.edge(EdgeRole::Control).hex());
            assert_eq!(panel.text, tokens.text(TextRole::Primary).hex());
            assert_eq!(panel.secondary, tokens.text(TextRole::Secondary).hex());
            assert_eq!(panel.focus, tokens.edge(EdgeRole::Focus).hex());
            assert_eq!(panel.error, tokens.text(TextRole::Error).hex());
        }
    }

    #[test]
    fn geometry_and_all_ten_workspace_presets_are_theme_independent() {
        use crate::layout::{Layout, ShellLayout};
        let metrics = ChromeMetrics::STANDARD;
        assert_eq!(metrics.target_min, 44);
        assert!(metrics.focus_ring > metrics.border);
        assert!(metrics.selected_marker > metrics.border);
        assert!(metrics.title_text > metrics.body_text && metrics.body_text > metrics.secondary_text);
        for layout in Layout::ALL {
            let shell = ShellLayout { layout, ..ShellLayout::default() };
            let prior = shell.plan(1280, 720);
            for theme in Theme::ALL {
                let tokens = theme.tokens();
                let _chrome = tokens.panel_tokens();
                assert_eq!(shell.plan(1280, 720), prior);
                assert_eq!(shell.layout, layout);
            }
        }
        assert_eq!(Layout::ALL.len(), 10);
    }
}
