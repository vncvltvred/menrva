//! Proposed desktop-only studio shell geometry and quiet chrome tokens.
//! Pure logical-point planning; no artwork, plugin, named layout or input state.
/// Stable workspace intent is separate from the persisted layout snapshots.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelIntent {
    Layers,
    Color,
    Brushes,
    Reference,
    ModelLayers,
    StudyActions,
    TextAndShape,
    None,
}
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BottomIntent {
    None,
    PaletteHistory,
    AnimationTimeline,
}
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Descriptor {
    pub key: &'static str,
    pub title: &'static str,
    pub primary: PanelIntent,
    pub secondary: PanelIntent,
    pub bottom: BottomIntent,
    /// Logical points at UI scale 1. Wide means content width >=1500 points.
    pub header: f32,
    pub context: f32,
    pub status: f32,
    pub left_rail: f32,
    pub right_rail: f32,
    pub left_dock: (f32, f32),
    pub right_dock: (f32, f32),
    pub bottom_deck: (f32, f32),
}
#[cfg(test)]
pub const DESCRIPTORS: [Descriptor; 10] = [
    Descriptor {
        key: "studio",
        title: "Studio", // i18n: literal (internal geometry descriptor; visible names are owned by workspace.rs)
        primary: PanelIntent::Layers,
        secondary: PanelIntent::None,
        bottom: BottomIntent::None,
        header: 48.,
        context: 44.,
        status: 26.,
        left_rail: 56.,
        right_rail: 0.,
        left_dock: (0., 0.),
        right_dock: (400., 448.),
        bottom_deck: (0., 0.),
    },
    Descriptor {
        key: "canvas-focus",
        title: "Canvas Focus", // i18n: literal (internal geometry descriptor; visible names are owned by workspace.rs)
        primary: PanelIntent::None,
        secondary: PanelIntent::None,
        bottom: BottomIntent::None,
        header: 44.,
        context: 0.,
        status: 24.,
        left_rail: 48.,
        right_rail: 40.,
        left_dock: (0., 0.),
        right_dock: (0., 0.),
        bottom_deck: (0., 0.),
    },
    Descriptor {
        key: "color",
        title: "Color & Munsell", // i18n: literal (internal geometry descriptor; visible names are owned by workspace.rs)
        primary: PanelIntent::Color,
        secondary: PanelIntent::None,
        bottom: BottomIntent::PaletteHistory,
        header: 48.,
        context: 44.,
        status: 26.,
        left_rail: 56.,
        right_rail: 0.,
        left_dock: (0., 0.),
        right_dock: (448., 480.),
        bottom_deck: (60., 60.),
    },
    Descriptor {
        key: "brush-material",
        title: "Brush & Material", // i18n: literal (internal geometry descriptor; visible names are owned by workspace.rs)
        primary: PanelIntent::Brushes,
        secondary: PanelIntent::None,
        bottom: BottomIntent::None,
        header: 48.,
        context: 44.,
        status: 26.,
        left_rail: 56.,
        right_rail: 40.,
        left_dock: (400., 448.),
        right_dock: (0., 0.),
        bottom_deck: (0., 0.),
    },
    Descriptor {
        key: "layers-composite",
        title: "Layers & Composite", // i18n: literal (internal geometry descriptor; visible names are owned by workspace.rs)
        primary: PanelIntent::Layers,
        secondary: PanelIntent::None,
        bottom: BottomIntent::None,
        header: 48.,
        context: 40.,
        status: 26.,
        left_rail: 56.,
        right_rail: 0.,
        left_dock: (0., 0.),
        right_dock: (488., 544.),
        bottom_deck: (0., 0.),
    },
    Descriptor {
        key: "reference-perspective",
        title: "Reference & Perspective", // i18n: literal (internal geometry descriptor; visible names are owned by workspace.rs)
        primary: PanelIntent::Reference,
        secondary: PanelIntent::None,
        bottom: BottomIntent::None,
        header: 48.,
        context: 40.,
        status: 26.,
        left_rail: 56.,
        right_rail: 40.,
        left_dock: (424., 480.),
        right_dock: (0., 0.),
        bottom_deck: (0., 0.),
    },
    Descriptor {
        key: "animation",
        title: "Animation & Pages", // i18n: literal (internal geometry descriptor; visible names are owned by workspace.rs)
        primary: PanelIntent::Layers,
        secondary: PanelIntent::None,
        bottom: BottomIntent::AnimationTimeline,
        header: 48.,
        context: 40.,
        status: 26.,
        left_rail: 56.,
        right_rail: 0.,
        left_dock: (0., 0.),
        right_dock: (336., 400.),
        bottom_deck: (128., 136.),
    },
    Descriptor {
        key: "type-graphic",
        title: "Type & Graphic", // i18n: literal (internal geometry descriptor; visible names are owned by workspace.rs)
        primary: PanelIntent::TextAndShape,
        secondary: PanelIntent::None,
        bottom: BottomIntent::None,
        header: 48.,
        context: 56.,
        status: 26.,
        left_rail: 56.,
        right_rail: 0.,
        left_dock: (0., 0.),
        right_dock: (384., 424.),
        bottom_deck: (0., 0.),
    },
    Descriptor {
        key: "3d-texture",
        title: "Model & Texture", // i18n: literal (internal geometry descriptor; visible names are owned by workspace.rs)
        primary: PanelIntent::ModelLayers,
        secondary: PanelIntent::Reference,
        bottom: BottomIntent::None,
        header: 48.,
        context: 44.,
        status: 30.,
        left_rail: 56.,
        right_rail: 0.,
        left_dock: (288., 320.),
        right_dock: (376., 416.),
        bottom_deck: (0., 0.),
    },
    Descriptor {
        key: "scientific-study",
        title: "Scientific Study", // i18n: literal (internal geometry descriptor; visible names are owned by workspace.rs)
        primary: PanelIntent::StudyActions,
        secondary: PanelIntent::None,
        bottom: BottomIntent::None,
        header: 48.,
        context: 44.,
        status: 26.,
        left_rail: 56.,
        right_rail: 0.,
        left_dock: (0., 0.),
        right_dock: (520., 560.),
        bottom_deck: (0., 0.),
    },
];
#[cfg(test)]
pub fn descriptor(key: &str) -> Option<Descriptor> {
    DESCRIPTORS.iter().copied().find(|d| d.key == key)
}

/// Native caller supplies actual visible/admitted owners, never just selected
/// workspace id. No timeline, reference or palette shelf is assumed present.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenContext {
    pub primary_open: bool,
    pub reference_open: bool,
    pub animation_or_pages: bool,
    pub palette_history_open: bool,
    pub model_open: bool,
}
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
#[cfg(test)]
impl Rect {
    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    fn mirror(self, width: f32) -> Self {
        Self { x: width - self.right(), ..self }
    }
}
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub requested: &'static str,
    pub effective: &'static str,
    /// Actual unavailable context (a 2D document in Model & Texture).
    pub unavailable: bool,
    /// At small effective width/height, all panels become explicit drawers.
    pub compact: bool,
    pub primary_drawer: bool,
    pub reference_drawer: bool,
    pub bottom_drawer: bool,
    pub header: Rect,
    pub context: Option<Rect>,
    pub status: Rect,
    pub left_rail: Option<Rect>,
    pub right_rail: Option<Rect>,
    pub left_dock: Option<Rect>,
    pub right_dock: Option<Rect>,
    pub bottom_deck: Option<Rect>,
    pub canvas: Rect,
}
#[cfg(test)]
impl Plan {
    /// Logical-point geometry only; translate origin to actual content_rect
    /// and multiply by pixels_per_point exactly once at the native boundary.
    pub fn room_insets(self, width: f32, height: f32) -> [f32; 4] {
        [self.canvas.x, self.canvas.y, width - self.canvas.right(), height - self.canvas.bottom()]
    }
}
#[cfg(test)]
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}
#[cfg(test)]
fn area(x: f32, y: f32, w: f32, h: f32) -> Option<Rect> {
    (w > 0. && h > 0.).then_some(rect(x, y, w, h))
}
/// Closed logical-point partition with no overlapping reserved panels. This is
/// a proposed built-in shell, not an encoder of legacy/plugin layouts. For
/// custom docks, use the actual PanelLayout insets instead (never double count).
#[cfg(test)]
pub fn plan(key: &str, width: f32, height: f32, ui_scale: f32, mirrored: bool, open: OpenContext) -> Option<Plan> {
    if !width.is_finite()
        || !height.is_finite()
        || !ui_scale.is_finite()
        || !(0.75..=1.5).contains(&ui_scale)
        || width / ui_scale < 320.
        || height / ui_scale < 240.
        || width > 16384.
        || height > 16384.
    {
        return None;
    }
    let original = descriptor(key)?;
    let unavailable = key == "3d-texture" && !open.model_open;
    let d = if unavailable { descriptor("studio")? } else { original };
    let w = width / ui_scale;
    let h = height / ui_scale;
    let wide = w >= 1500.;
    let choose = |(narrow, large): (f32, f32)| if wide { large } else { narrow };
    let compact = w < 1100. || h < 600.;
    let primary = open.primary_open
        && d.primary != PanelIntent::None
        && (d.primary != PanelIntent::Reference || open.reference_open);
    let secondary = d.secondary == PanelIntent::Reference && open.reference_open;
    let bottom = match d.bottom {
        BottomIntent::PaletteHistory => open.palette_history_open,
        BottomIntent::AnimationTimeline => open.animation_or_pages,
        BottomIntent::None => false,
    };
    let (head, context, status, mut left_rail, mut right_rail) =
        if compact { (44., 0., 24., 48., 40.) } else { (d.header, d.context, d.status, d.left_rail, d.right_rail) };
    let left_is_secondary = d.secondary == PanelIntent::Reference;
    let mut left =
        if !compact && (if left_is_secondary { secondary } else { primary }) { choose(d.left_dock) } else { 0. };
    let mut right = if !compact && primary { choose(d.right_dock) } else { 0. };
    let mut deck = if !compact && bottom { choose(d.bottom_deck) } else { 0. };
    let mut reference_drawer = compact && secondary;
    let mut primary_drawer = compact && primary;
    let mut bottom_drawer = compact && bottom;
    // A second panel yields first. Keep a 640pt drawing width in full desk
    // mode, but allow a smaller normal canvas at the actual minimum window.
    if !compact && w - left_rail - right_rail - left - right < 640. && left_is_secondary && left > 0. {
        left = 0.;
        reference_drawer = true;
    }
    if !compact && w - left_rail - right_rail - left - right < 640. {
        if primary {
            primary_drawer = true;
        }
        if secondary {
            reference_drawer = true;
        }
        left = 0.;
        right = 0.;
        left_rail = 48.;
        right_rail = 40.;
    }
    // A deck is re-homed as an explicit drawer if it would crowd the image.
    if h - head - context - status - deck < 420. && deck > 0. {
        deck = 0.;
        bottom_drawer = true;
    }
    let body_top = (head + context) * ui_scale;
    let status_y = height - status * ui_scale;
    let body_h = status_y - body_top;
    let lr = left_rail * ui_scale;
    let rr = right_rail * ui_scale;
    let ld = left * ui_scale;
    let rd = right * ui_scale;
    let x = lr + ld;
    let right_x = width - rr - rd;
    let cw = right_x - x;
    let bh = deck * ui_scale;
    let canvas = rect(x, body_top, cw, body_h - bh);
    if canvas.w <= 0. || canvas.h <= 0. {
        return None;
    }
    let mut result = Plan {
        requested: original.key,
        effective: d.key,
        unavailable,
        compact,
        primary_drawer,
        reference_drawer,
        bottom_drawer,
        header: rect(0., 0., width, head * ui_scale),
        context: area(0., head * ui_scale, width, context * ui_scale),
        status: rect(0., status_y, width, status * ui_scale),
        left_rail: area(0., body_top, lr, body_h),
        right_rail: area(width - rr, body_top, rr, body_h),
        left_dock: area(lr, body_top, ld, body_h),
        right_dock: area(right_x, body_top, rd, body_h),
        bottom_deck: area(x, status_y - bh, cw, bh),
        canvas,
    };
    if mirrored {
        let mp = |r: Option<Rect>| r.map(|r| r.mirror(width));
        (result.left_rail, result.right_rail) = (mp(result.right_rail), mp(result.left_rail));
        (result.left_dock, result.right_dock) = (mp(result.right_dock), mp(result.left_dock));
        result.bottom_deck = mp(result.bottom_deck);
        result.canvas = result.canvas.mirror(width);
    }
    Some(result)
}

/// Opaque shell palette only; never reinterpret painted pixels, color
/// samples or ICC diagnostics. Neutral study surrounds remain unchanged when
/// an optional warm paper/charcoal chrome mood or accent is selected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mood {
    Neutral,
    Weathered,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Accent {
    Neutral,
    Oxblood,
    Ochre,
    Cool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tokens {
    pub chrome: u32,
    pub panel: u32,
    pub recessed: u32,
    pub line: u32,
    pub text: u32,
    pub secondary: u32,
    pub quiet_text: u32,
    pub focus: u32,
    pub accent: u32,
    pub canvas_surround: u32,
    pub study_neutral: u32,
}
pub fn tokens(light: bool, mood: Mood, accent: Accent) -> Tokens {
    let (chrome, panel, recessed) = match (light, mood) {
        (false, Mood::Neutral) => (0xff202020, 0xff292929, 0xff1c1c1c),
        (false, Mood::Weathered) => (0xff222120, 0xff2a2826, 0xff1e1d1c),
        (true, Mood::Neutral) => (0xfff1f1f1, 0xffe8e8e8, 0xffffffff),
        (true, Mood::Weathered) => (0xffefece5, 0xffe8e4dd, 0xfffaf7ef),
    };
    let (line, text, secondary, quiet_text, focus, canvas_surround) = if light {
        (0xffb6b6b6, 0xff202020, 0xff515151, 0xff5c5c5c, 0xff545454, 0xffd3d3d3)
    } else {
        (0xff484848, 0xffe8e8e8, 0xffb8b8b8, 0xffa0a0a0, 0xffb8b8b8, 0xff242424)
    };
    let accent = match (light, accent) {
        (false, Accent::Neutral) => 0xffdedede,
        (true, Accent::Neutral) => 0xff303030,
        (false, Accent::Oxblood) => 0xffe1828c,
        (true, Accent::Oxblood) => 0xff8f3648,
        (false, Accent::Ochre) => 0xffc5a36d,
        (true, Accent::Ochre) => 0xff735626,
        (false, Accent::Cool) => 0xff76a8db,
        (true, Accent::Cool) => 0xff2b6296,
    };
    Tokens {
        chrome,
        panel,
        recessed,
        line,
        text,
        secondary,
        quiet_text,
        focus,
        accent,
        canvas_surround,
        study_neutral: 0xff808080,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: OpenContext = OpenContext {
        primary_open: true,
        reference_open: true,
        animation_or_pages: true,
        palette_history_open: true,
        model_open: true,
    };
    fn checked(plan: Plan, width: f32, height: f32) {
        let boxes = [
            Some(plan.header),
            plan.context,
            Some(plan.status),
            plan.left_rail,
            plan.right_rail,
            plan.left_dock,
            plan.right_dock,
            plan.bottom_deck,
            Some(plan.canvas),
        ];
        let boxes: Vec<_> = boxes.into_iter().flatten().collect();
        let mut sum = 0.;
        for (i, r) in boxes.iter().enumerate() {
            assert!(
                r.w > 0.
                    && r.h > 0.
                    && r.x >= 0.
                    && r.y >= 0.
                    && r.right() <= width + 0.01
                    && r.bottom() <= height + 0.01
            );
            sum += r.w * r.h;
            for s in boxes.iter().skip(i + 1) {
                let x = (r.right().min(s.right()) - r.x.max(s.x)).max(0.);
                let y = (r.bottom().min(s.bottom()) - r.y.max(s.y)).max(0.);
                assert!(x * y < 0.01, "overlapping {r:?} and {s:?}");
            }
        }
        assert!((sum - width * height).abs() < 1.0);
        let [l, t, r, b] = plan.room_insets(width, height);
        assert!((l + plan.canvas.w + r - width).abs() < 0.01 && (t + plan.canvas.h + b - height).abs() < 0.01);
    }
    #[test]
    fn ten_distinct_native_layout_targets_measured_at_both_sizes() {
        let expected = [
            ("studio", (56., 92., 904., 712.), (56., 92., 1096., 882.)),
            ("canvas-focus", (48., 44., 1272., 762.), (48., 44., 1512., 932.)),
            ("color", (56., 92., 856., 652.), (56., 92., 1064., 822.)),
            ("brush-material", (456., 92., 864., 712.), (504., 92., 1056., 882.)),
            ("layers-composite", (56., 88., 816., 716.), (56., 88., 1000., 886.)),
            ("reference-perspective", (480., 88., 840., 716.), (536., 88., 1024., 886.)),
            ("animation", (56., 88., 968., 588.), (56., 88., 1144., 750.)),
            ("type-graphic", (56., 104., 920., 700.), (56., 104., 1120., 870.)),
            ("3d-texture", (344., 92., 640., 708.), (376., 92., 808., 878.)),
            ("scientific-study", (56., 92., 784., 712.), (56., 92., 984., 882.)),
        ];
        for (key, s, w) in expected {
            for (width, height, expected) in [(1360., 830., s), (1600., 1000., w)] {
                let plan = plan(key, width, height, 1., false, ALL).unwrap();
                assert_eq!((plan.canvas.x, plan.canvas.y, plan.canvas.w, plan.canvas.h), expected, "{key}");
                checked(plan, width, height);
                let mirror = super::plan(key, width, height, 1., true, ALL).unwrap();
                assert_eq!(mirror.canvas, plan.canvas.mirror(width));
                checked(mirror, width, height);
            }
        }
        assert!(descriptor("legacy").is_none());
        assert!(plan("not-a-workspace", 1360., 830., 1., false, ALL).is_none());
    }
    #[test]
    fn compact_and_context_gates_preserve_canvas_and_do_not_reserve_nonexistent_panels() {
        for d in DESCRIPTORS {
            for (w, h, scale) in [(640., 480., 1.), (800., 1000., 1.), (1360., 830., 1.25)] {
                let p = plan(d.key, w, h, scale, false, ALL).unwrap();
                checked(p, w, h);
                assert!(p.compact);
                assert!(p.left_dock.is_none() && p.right_dock.is_none() && p.bottom_deck.is_none());
            }
        }
        let still =
            plan("animation", 1360., 830., 1., false, OpenContext { animation_or_pages: false, ..ALL }).unwrap();
        assert!(still.bottom_deck.is_none());
        assert_eq!(still.canvas.h, 716.);
        let absent = plan("3d-texture", 1360., 830., 1., false, OpenContext { model_open: false, ..ALL }).unwrap();
        assert!(absent.unavailable && absent.requested == "3d-texture" && absent.effective == "studio");
        let ref_closed =
            plan("reference-perspective", 1360., 830., 1., false, OpenContext { reference_open: false, ..ALL })
                .unwrap();
        assert!(ref_closed.left_dock.is_none());
        let palette_closed =
            plan("color", 1360., 830., 1., false, OpenContext { palette_history_open: false, ..ALL }).unwrap();
        assert!(palette_closed.bottom_deck.is_none());
        let squeezed = plan("3d-texture", 1200., 770., 1., false, ALL).unwrap();
        assert!(squeezed.reference_drawer && squeezed.canvas.w >= 640.);
        assert!(plan("studio", f32::NAN, 830., 1., false, ALL).is_none());
    }
    fn linear(c: u8) -> f64 {
        let v = f64::from(c) / 255.;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    }
    fn luminance(c: u32) -> f64 {
        let [_, r, g, b] = c.to_be_bytes();
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }
    fn contrast(a: u32, b: u32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    #[test]
    fn neutral_color_study_surround_and_nominal_text_contrast() {
        for light in [false, true] {
            for mood in [Mood::Neutral, Mood::Weathered] {
                for accent in [Accent::Neutral, Accent::Oxblood, Accent::Ochre, Accent::Cool] {
                    let t = tokens(light, mood, accent);
                    for chrome in [t.chrome, t.panel, t.recessed] {
                        for ink in [t.text, t.secondary, t.quiet_text, t.accent] {
                            assert!(contrast(ink, chrome) >= 4.5, "nominal RGB contrast {ink:x} / {chrome:x}");
                        }
                    }
                    let base = tokens(light, Mood::Neutral, Accent::Neutral);
                    assert_eq!(t.canvas_surround, base.canvas_surround);
                    assert_eq!(t.study_neutral, base.study_neutral);
                    let [_, r, g, b] = t.study_neutral.to_be_bytes();
                    assert_eq!(r, g);
                    assert_eq!(g, b);
                }
            }
        }
    }
}
