//! The brush studio, as the Android app's (ui/BrushStudio.kt): the brush's settings page by page
//! (the pages' card on the left in a wide window, a rail of icons when upright), and the drawing
//! pad, a canvas of its own painting with the brush as it is being edited. Cancel puts the brush
//! back as it was; Done keeps the edits.

use menrva_core::tr;

#[path = "stroke_lab.rs"]
mod stroke_lab;

use crate::scroll::ScrollArea;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, Id, Order, Pos2, Rect, Sense, Stroke, TextureHandle, TextureId, Ui, UiBuilder, pos2, vec2,
};
use menrva_core::{CanvasSession, PenSample, PointerKind, SourceKind, slider_extras};

use crate::icons::{self, Icon};
use crate::look::{Look, Themed, Weight, argb, pc, text, text_in};

/// The mouse pointer's id among the pen's pointers (`pen.rs`): a tablet pen moving it keeps its lean
/// there.
const MOUSE_POINTER: u64 = u64::MAX;

const TABS_FILL: Themed = Themed(0xFF272727, 0xFFEBEBEB);
const BACK: Themed = Themed(0xFF1F1F1F, 0xFFF3F3F3);
const LINE: Themed = Themed(0xFF303030, 0xFFCFCFCF);
const HEADER: Themed = Themed(0xFF9C9C9C, 0xFF818181);
const LABEL: Themed = Themed(0xFFEDEDED, 0xFF343434);
const DIM: Themed = Themed(0xFF8E8E8E, 0xFF9A9A9A);
const OFF: Themed = Themed(0xFF505050, 0xFFD5D5D5);
const CARD_EDGE: Themed = Themed(0xFF373737, 0xFFDADADA);
const CARD_TITLE: Themed = Themed(0xFFC1C1C1, 0xFF4A4A4A);
const PAGE_INK: Themed = Themed(0xFF797979, 0xFF3E3E3E);
const SWITCH_FIXED: u32 = 0xFF515153;
const SWITCH_FIXED_KNOB: u32 = 0xFF9B9B9B;
const PILL_OFF: Themed = Themed(0xFF222222, 0xFFEDEDED);
const VALUE_OFF: Themed = Themed(0xFF646464, 0xFFA0A0A0);
const KNOB_OFF: Themed = Themed(0xFF353535, 0xFFD0D0D0);
const LIST: Themed = Themed(0xFF242424, 0xFFFFFFFF);
const LIST_LINE: Themed = Themed(0xFF202020, 0xFFE5E5E5);
const SEGMENTS: Themed = Themed(0xFF3C3C3C, 0xFFDCDCDC);
const MATERIAL: Themed = Themed(0xFF232323, 0xFFECECEC);
const MATERIAL_INK: Themed = Themed(0xFFB1B1B1, 0xFF4A4A4A);
const PILL: Themed = Themed(0xFF292929, 0xFFE5E5E5);
const TRACK: Themed = Themed(0xFF333333, 0xFFE5E5E5);
const TAB_ICON: Themed = Themed(0xFFAAAAAA, 0xFF3D3D3D);
const BUTTON: Themed = Themed(0xFF1C1C1C, 0xFFFBFBFB);
const BUTTON_EDGE: Themed = Themed(0xFF383838, 0xFFE0E0E0);
const BUTTON_INK: Themed = Themed(0xFFAAAAAA, 0xFF585858);
const CARD: Themed = Themed(0xFF313131, 0xFFE5E5E5);
const PREVIEW_FILL: Themed = Themed(0xFF2A2A2A, 0xFFE8E8E8);
const PREVIEW_EDGE: Themed = Themed(0xFF4A4A4A, 0xFFD0D0D0);
const PREVIEW_NAME: Themed = Themed(0xFFC5C5C5, 0xFF3A3A3A);
const DONE: u32 = 0xFF0190FF;
const SETTINGS_WIDTH: f32 = 323.0;
const PAD_HEIGHT: f32 = 510.0;
const TABS_WIDTH: f32 = 81.0;
/// A window wider than tall and wider than this (points) has the studio's pages, settings and pad
/// side by side, as the reference lays it; else the pages are a rail beside the pad over the
/// settings, as upright.
const SIDE_BY_SIDE_PAST: f32 = 1024.0;

/// Whether the studio in a window `width` × `height` (points) lays its pages, settings and pad side
/// by side (see [`SIDE_BY_SIDE_PAST`]).
fn side_by_side(width: f32, height: f32) -> bool {
    width > height && width > SIDE_BY_SIDE_PAST
}

/// How tall the pad over the settings is in a window `height` tall (points), laid upright: as
/// measured, but at most 45% of the window, so the settings under it always have room.
fn upright_pad_height(height: f32) -> f32 {
    PAD_HEIGHT.min(height * 0.45)
}
/// How far in from the track's ends a slider's knob stops.
const KNOB_INSET: f32 = 5.0;
/// The pad's colours to paint with (white the first time, as the pad is dark), and its own grey.
const PAD_COLOURS: [u32; 8] = [0xF83045, 0xFCBD03, 0x85D921, 0x2BB5E6, 0x4956A5, 0xDA3D92, 0xFFFFFF, 0x000000];
const PAD_WHITE: usize = 6;
const PAD_BLACK: usize = 7;
const PAD_BACK: f32 = 31.0 / 255.0;
const PAD_BACK_LIGHT: f32 = 243.0 / 255.0;
/// The sample stroke is drawn again this long after a control stops moving.
const PREVIEW_DELAY: Duration = Duration::from_millis(60);

/// How a slider reads: see `shown_value`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    Percent,
    Both,
    Count,
    Tip,
    Movement,
    Zoom,
    Charge,
    Size,
    Follow,
    Grade,
    Double,
    Twice,
    Metal,
    Gloss,
}

/// One control in the studio.
enum Control {
    /// A slider: its key, name, how it reads, and the choice another control must be on for it
    /// to be used (greyed otherwise).
    Slider(&'static str, &'static str, Shown, Option<(&'static str, i32)>),
    Toggle(&'static str, &'static str, Option<(&'static str, i32)>),
    Choice(&'static str, &'static [&'static str]),
    Kinds(&'static str, &'static [(&'static Icon, &'static str)]),
    /// The taper's two ends on a bar (start, end), with the switch linking them under it.
    TaperBar(&'static str, &'static str, &'static str),
    PressureCurve,
    TiltAngle,
    Roundness,
    Source(&'static str, SourceKind),
    /// A blend mode, picked from a list.
    Picker(&'static str, &'static str),
    /// A card that a tap on its title opens to show its controls.
    Disclosure(&'static str, &'static [Control]),
    PreviewCard,
    StrokeLab,
    About,
}

struct Section {
    title: Option<&'static str>,
    controls: &'static [Control],
}

/// A plugin's row, as the spacing goes by it (its words are its own).
static PLUGIN_ROW: Control = Control::Choice("", &[]);

/// The rows the plugins that are on add to the brush studio's Properties, kept with each brush:
/// each one's label, key and choices.
pub fn plugin_rows(plugins: &menrva_core::Plugins) -> Vec<(String, String, Vec<String>)> {
    let on = plugins.plugins().into_iter().filter(|p| p.on && p.problem.is_none());
    on.flat_map(|p| p.brush_controls).map(|c| (c.label, c.key, c.choices)).collect()
}

/// A page: its name, its icon (shown this wide) and its sections.
struct Page {
    name: &'static str,
    icon: &'static Icon,
    icon_size: f32,
    sections: &'static [Section],
}

const fn slider(key: &'static str, label: &'static str) -> Control {
    Control::Slider(key, label, Shown::Percent, None)
}

const fn shown(key: &'static str, label: &'static str, shown: Shown) -> Control {
    Control::Slider(key, label, shown, None)
}

const fn toggle(key: &'static str, label: &'static str) -> Control {
    Control::Toggle(key, label, None)
}

const FILTERING: &[&str] = &[
    menrva_core::message!("No filtering"),
    menrva_core::message!("Classic filtering"),
    menrva_core::message!("Improved filtering"),
];

/// The pages a dual brush's second has: the first alone has the rest, which go for the pair.
const SECOND_PAGES: &[&str] =
    &["Stroke path", "Stabilization", "Taper", "Shape", "Grain", "Rendering", "Dynamics", "Stylus", "Properties"];
/// A dual brush's two parts head the pages' card: each this tall, this far apart, with a bar this
/// wide by the one shown; the pages start this far under the first.
const PART_HEIGHT: f32 = 61.0;
const PART_PITCH: f32 = 64.0;
const PART_BAR: f32 = 5.0;
const PARTS_HEIGHT: f32 = 150.0;
/// The shown part tapped opens both as cards over the column, how they combine between them.
const PART_CARD: egui::Vec2 = vec2(340.0, 111.0);
const PART_CARD_FILL: u32 = 0xFF212121;
const COMBINE_ROW: f32 = 51.0;
const PART_CARD_GAP: f32 = 3.0;
/// The Uncombine callout a held Secondary card shows: its size, how far under the press it hangs,
/// how long the press is held first (seconds), and its light fill and dark word, as measured.
const CALLOUT: egui::Vec2 = vec2(104.0, 36.0);
const CALLOUT_DROP: f32 = 10.0;
const CALLOUT_HOLD: f64 = 0.5;
const CALLOUT_FILL: u32 = 0xFFE9E9E9;
const CALLOUT_INK: u32 = 0xFF1C1C1C;

const PAGES: &[Page] = &[
    Page {
        name: menrva_core::message!("Stroke path"),
        icon: &icons::STUDIO_STROKE,
        icon_size: 33.0,
        sections: &[Section {
            title: Some(menrva_core::message!("Stroke properties")),
            controls: &[
                slider("spacing", menrva_core::message!("Spacing")),
                slider("spacing_jitter", menrva_core::message!("Spacing Jitter")),
                slider("jitter_lateral", menrva_core::message!("Jitter Lateral")),
                slider("jitter_linear", menrva_core::message!("Jitter Linear")),
                slider("falloff", menrva_core::message!("Fall off")),
            ],
        }],
    },
    Page {
        name: menrva_core::message!("Stabilization"),
        icon: &icons::STUDIO_STABILIZE,
        icon_size: 45.0,
        sections: &[
            Section {
                title: Some(menrva_core::message!("StreamLine")),
                controls: &[
                    slider("streamline", menrva_core::message!("Amount")),
                    slider("streamline_pressure", menrva_core::message!("Pressure")),
                ],
            },
            Section {
                title: Some(menrva_core::message!("Stabilization")),
                controls: &[slider("stabilization", menrva_core::message!("Amount"))],
            },
            Section {
                title: Some(menrva_core::message!("Motion filtering")),
                controls: &[
                    slider("motion_filtering", menrva_core::message!("Amount")),
                    slider("motion_expression", menrva_core::message!("Expression")),
                ],
            },
        ],
    },
    Page {
        name: menrva_core::message!("Taper"),
        icon: &icons::STUDIO_TAPER,
        icon_size: 41.0,
        sections: &[
            Section {
                title: Some(menrva_core::message!("Pressure taper")),
                controls: &[
                    Control::TaperBar("pen_taper_start", "pen_taper_end", "pen_taper_link"),
                    slider("pen_taper_size", menrva_core::message!("Size")),
                    slider("pen_taper_opacity", menrva_core::message!("Opacity")),
                    slider("pen_taper_pressure", menrva_core::message!("Pressure")),
                    shown("pen_taper_tip", menrva_core::message!("Tip"), Shown::Tip),
                    toggle("pen_tip_animation", menrva_core::message!("Tip animation")),
                ],
            },
            Section {
                title: Some(menrva_core::message!("Touch taper")),
                controls: &[
                    Control::TaperBar("touch_taper_start", "touch_taper_end", "touch_taper_link"),
                    slider("touch_taper_size", menrva_core::message!("Size")),
                    slider("touch_taper_opacity", menrva_core::message!("Opacity")),
                    shown("touch_taper_tip", menrva_core::message!("Tip"), Shown::Tip),
                ],
            },
            Section {
                title: Some(menrva_core::message!("Taper properties")),
                controls: &[toggle("classic_taper", menrva_core::message!("Classic taper"))],
            },
        ],
    },
    Page {
        name: menrva_core::message!("Shape"),
        icon: &icons::STUDIO_SHAPE,
        icon_size: 45.0,
        sections: &[
            Section {
                title: None,
                controls: &[Control::Source(menrva_core::message!("Shape Source"), SourceKind::Shape)],
            },
            Section {
                title: Some(menrva_core::message!("Input style")),
                controls: &[
                    Control::Choice(
                        "input_style",
                        &[
                            menrva_core::message!("Touch only"),
                            menrva_core::message!("Azimuth"),
                            menrva_core::message!("Azimuth and barrel roll"),
                        ],
                    ),
                    // only with the barrel roll to follow
                    Control::Toggle(
                        "relative_to_stroke",
                        menrva_core::message!("Relative to stroke"),
                        Some(("input_style", 2)),
                    ),
                ],
            },
            Section {
                title: Some(menrva_core::message!("Touch properties")),
                controls: &[shown("shape_rotation", menrva_core::message!("Rotation"), Shown::Follow)],
            },
            Section {
                title: Some(menrva_core::message!("Shape properties")),
                controls: &[
                    shown("scatter", menrva_core::message!("Scatter"), Shown::Twice),
                    shown("count", menrva_core::message!("Count"), Shown::Count),
                    slider("count_jitter", menrva_core::message!("Count jitter")),
                    toggle("randomized", menrva_core::message!("Randomized")),
                    toggle("flip_x", menrva_core::message!("Flip X")),
                    toggle("flip_y", menrva_core::message!("Flip Y")),
                    Control::Roundness,
                    shown("pressure_roundness", menrva_core::message!("Pressure Roundness"), Shown::Both),
                    shown("tilt_roundness", menrva_core::message!("Tilt roundness"), Shown::Both),
                    slider("roundness_jitter_y", menrva_core::message!("Roundness Vertical Jitter")),
                    slider("roundness_jitter_x", menrva_core::message!("Roundness Horizontal Jitter")),
                ],
            },
            Section {
                title: Some(menrva_core::message!("Shape filtering")),
                controls: &[Control::Choice("shape_filtering", FILTERING)],
            },
        ],
    },
    Page {
        name: menrva_core::message!("Grain"),
        icon: &icons::STUDIO_GRAIN,
        icon_size: 45.0,
        sections: &[
            Section {
                title: None,
                controls: &[Control::Source(menrva_core::message!("Grain Source"), SourceKind::Grain)],
            },
            Section {
                title: Some(menrva_core::message!("Grain behavior")),
                controls: &[
                    Control::Kinds(
                        "grain_behavior",
                        &[
                            (&icons::GRAIN_MOVING, menrva_core::message!("Moving")),
                            (&icons::GRAIN_TEXTURIZED, menrva_core::message!("Texturized")),
                        ],
                    ),
                    shown("grain_movement", menrva_core::message!("Movement"), Shown::Movement),
                    slider("grain_scale", menrva_core::message!("Scale")),
                    shown("grain_zoom", menrva_core::message!("Zoom"), Shown::Zoom),
                    shown("grain_rotation", menrva_core::message!("Rotation"), Shown::Follow),
                    slider("grain_depth", menrva_core::message!("Depth")),
                    slider("grain_depth_min", menrva_core::message!("Depth minimum")),
                    slider("grain_depth_jitter", menrva_core::message!("Depth jitter")),
                    toggle("grain_offset_jitter", menrva_core::message!("Offset jitter")),
                    Control::Picker("grain_blend", menrva_core::message!("Blend mode")),
                    shown("grain_brightness", menrva_core::message!("Brightness"), Shown::Both),
                    shown("grain_contrast", menrva_core::message!("Contrast"), Shown::Both),
                ],
            },
            Section {
                title: Some(menrva_core::message!("Grain filtering")),
                controls: &[Control::Choice("grain_filtering", FILTERING)],
            },
            Section {
                title: Some(menrva_core::message!("3D grain behaviour")),
                controls: &[toggle("grain_follows_camera", menrva_core::message!("Grain follows camera"))],
            },
        ],
    },
    Page {
        name: menrva_core::message!("Rendering"),
        icon: &icons::STUDIO_RENDERING,
        icon_size: 37.0,
        sections: &[
            Section {
                title: Some(menrva_core::message!("Rendering mode")),
                controls: &[Control::Choice(
                    "rendering_mode",
                    &[
                        menrva_core::message!("Light Glaze"),
                        menrva_core::message!("Uniformed Glaze"),
                        menrva_core::message!("Intense Glaze"),
                        menrva_core::message!("Heavy Glaze"),
                        menrva_core::message!("Uniform Blending"),
                        menrva_core::message!("Intense Blending"),
                    ],
                )],
            },
            Section {
                title: Some(menrva_core::message!("Blending")),
                controls: &[
                    slider("flow", menrva_core::message!("Flow")),
                    slider("wet_edges", menrva_core::message!("Wet edges")),
                    slider("burnt_edges", menrva_core::message!("Burnt edges")),
                    Control::Picker("burnt_blend", menrva_core::message!("Burnt edges mode")),
                    Control::Picker("blend_mode", menrva_core::message!("Blend mode")),
                    toggle("luminance_blending", menrva_core::message!("Luminance blending")),
                    toggle("alpha_threshold", menrva_core::message!("Alpha Threshold")),
                    Control::Slider(
                        "alpha_threshold_amount",
                        menrva_core::message!("Threshold Amount"),
                        Shown::Percent,
                        Some(("alpha_threshold", 1)),
                    ),
                    // only for a brush paired with another, which none are yet
                    Control::Toggle(
                        "classic_combine",
                        menrva_core::message!("Classic Normal Combine mode"),
                        Some(("dual_brush", 1)),
                    ),
                ],
            },
        ],
    },
    Page {
        name: menrva_core::message!("Wet Mix"),
        icon: &icons::STUDIO_WET,
        icon_size: 45.0,
        sections: &[Section {
            title: Some(menrva_core::message!("Wet mix")),
            controls: &[
                slider("wet_dilution", menrva_core::message!("Dilution")),
                shown("wet_charge", menrva_core::message!("Charge"), Shown::Charge),
                slider("wet_attack", menrva_core::message!("Attack")),
                slider("wet_pull", menrva_core::message!("Pull")),
                shown("wet_grade", menrva_core::message!("Grade"), Shown::Grade),
                slider("wet_blur", menrva_core::message!("Blur")),
                slider("wet_blur_jitter", menrva_core::message!("Blur jitter")),
                slider("wet_jitter", menrva_core::message!("Wetness jitter")),
            ],
        }],
    },
    Page {
        name: menrva_core::message!("Color dynamics"),
        icon: &icons::STUDIO_COLOR,
        icon_size: 41.0,
        sections: &[
            Section {
                title: Some(menrva_core::message!("Stamp color jitter")),
                controls: &[
                    slider("stamp_hue", menrva_core::message!("Hue")),
                    slider("stamp_saturation", menrva_core::message!("Saturation")),
                    slider("stamp_lightness", menrva_core::message!("Lightness")),
                    slider("stamp_darkness", menrva_core::message!("Darkness")),
                    slider("stamp_secondary", menrva_core::message!("Secondary color")),
                ],
            },
            Section {
                title: Some(menrva_core::message!("Stroke color jitter")),
                controls: &[
                    slider("stroke_hue", menrva_core::message!("Hue")),
                    slider("stroke_saturation", menrva_core::message!("Saturation")),
                    slider("stroke_lightness", menrva_core::message!("Lightness")),
                    slider("stroke_darkness", menrva_core::message!("Darkness")),
                    slider("stroke_secondary", menrva_core::message!("Secondary color")),
                ],
            },
            Section {
                title: Some(menrva_core::message!("Color pressure")),
                controls: &[
                    shown("pressure_hue", menrva_core::message!("Hue"), Shown::Both),
                    shown("pressure_saturation", menrva_core::message!("Saturation"), Shown::Both),
                    shown("pressure_brightness", menrva_core::message!("Brightness"), Shown::Both),
                    slider("pressure_secondary", menrva_core::message!("Secondary Color")),
                ],
            },
            Section {
                title: Some(menrva_core::message!("Color tilt")),
                controls: &[
                    shown("tilt_hue", menrva_core::message!("Hue"), Shown::Both),
                    shown("tilt_saturation", menrva_core::message!("Saturation"), Shown::Both),
                    shown("tilt_brightness", menrva_core::message!("Brightness"), Shown::Both),
                    slider("tilt_secondary", menrva_core::message!("Secondary Color")),
                ],
            },
            Section {
                title: Some(menrva_core::message!("Color barrel roll")),
                controls: &[
                    slider("roll_hue", menrva_core::message!("Hue")),
                    slider("roll_saturation", menrva_core::message!("Saturation")),
                    slider("roll_brightness", menrva_core::message!("Brightness")),
                    slider("roll_secondary", menrva_core::message!("Secondary Color")),
                ],
            },
        ],
    },
    Page {
        name: menrva_core::message!("Dynamics"),
        icon: &icons::STUDIO_DYNAMICS,
        icon_size: 37.0,
        sections: &[
            Section {
                title: Some(menrva_core::message!("Speed")),
                controls: &[
                    shown("speed_size", menrva_core::message!("Size"), Shown::Both),
                    shown("speed_opacity", menrva_core::message!("Opacity"), Shown::Both),
                    slider("speed_spacing", menrva_core::message!("Spacing")),
                ],
            },
            Section {
                title: Some(menrva_core::message!("Jitter")),
                controls: &[
                    slider("jitter_size", menrva_core::message!("Size")),
                    slider("jitter_opacity", menrva_core::message!("Opacity")),
                ],
            },
        ],
    },
    Page {
        name: menrva_core::message!("Stylus"),
        icon: &icons::STUDIO_STYLUS,
        icon_size: 43.0,
        sections: &[
            Section {
                title: Some(menrva_core::message!("Pressure")),
                controls: &[
                    Control::PressureCurve,
                    shown("pressure_size", menrva_core::message!("Size"), Shown::Both),
                    slider("pressure_flow", menrva_core::message!("Opacity")),
                    shown("pressure_opacity", menrva_core::message!("Flow"), Shown::Both),
                    slider("pressure_bleed", menrva_core::message!("Bleed")),
                    toggle("pressure_bleed_preserve", menrva_core::message!("Protect full pressure")),
                ],
            },
            Section {
                title: Some(menrva_core::message!("Tilt")),
                controls: &[
                    Control::TiltAngle,
                    slider("tilt_opacity", menrva_core::message!("Opacity")),
                    slider("tilt_gradation", menrva_core::message!("Gradation")),
                    slider("tilt_bleed", menrva_core::message!("Bleed")),
                    slider("tilt_size", menrva_core::message!("Size")),
                    toggle("tilt_size_compression", menrva_core::message!("Size compression")),
                ],
            },
            Section {
                title: Some(menrva_core::message!("Barrel roll")),
                controls: &[
                    shown("roll_size", menrva_core::message!("Size"), Shown::Both),
                    slider("roll_opacity", menrva_core::message!("Opacity")),
                    slider("roll_bleed", menrva_core::message!("Bleed")),
                ],
            },
            Section {
                title: Some(menrva_core::message!("Cursor outline")),
                controls: &[Control::Choice(
                    "cursor_outline",
                    &[
                        menrva_core::message!("None"),
                        menrva_core::message!("Contrast"),
                        menrva_core::message!("Active color"),
                    ],
                )],
            },
            Section {
                title: Some(menrva_core::message!("Hover")),
                controls: &[slider("hover_pressure", menrva_core::message!("Estimated pressure"))],
            },
            Section {
                title: Some(menrva_core::message!("Hover fill")),
                controls: &[Control::Choice(
                    "hover_fill",
                    &[menrva_core::message!("None"), menrva_core::message!("Shape"), menrva_core::message!("All")],
                )],
            },
        ],
    },
    Page {
        name: menrva_core::message!("Properties"),
        icon: &icons::STUDIO_PROPERTIES,
        icon_size: 49.0,
        sections: &[
            Section {
                title: Some(menrva_core::message!("Brush properties")),
                controls: &[
                    toggle("orient_to_screen", menrva_core::message!("Orient to screen")),
                    slider("smudge_pull", menrva_core::message!("Smudge Pull")),
                ],
            },
            Section {
                title: Some(menrva_core::message!("Brush behavior")),
                controls: &[
                    shown("max_size", menrva_core::message!("Maximum size"), Shown::Size),
                    shown("min_size", menrva_core::message!("Minimum size"), Shown::Size),
                    slider("max_opacity", menrva_core::message!("Maximum opacity")),
                    slider("min_opacity", menrva_core::message!("Minimum opacity")),
                ],
            },
        ],
    },
    Page {
        name: menrva_core::message!("Materials"),
        icon: &icons::STUDIO_MATERIALS,
        icon_size: 29.0,
        sections: &[Section {
            title: Some("3D Materials"),
            controls: &[
                Control::Disclosure(
                    menrva_core::message!("Metallic"),
                    &[
                        shown("metallic_amount", menrva_core::message!("Amount"), Shown::Metal),
                        Control::Source(menrva_core::message!("Metallic Source"), SourceKind::Metallic),
                        slider("metallic_scale", menrva_core::message!("Scale")),
                    ],
                ),
                Control::Disclosure(
                    menrva_core::message!("Roughness"),
                    &[
                        shown("roughness_amount", menrva_core::message!("Amount"), Shown::Gloss),
                        Control::Source(menrva_core::message!("Roughness Source"), SourceKind::Roughness),
                        slider("roughness_scale", menrva_core::message!("Scale")),
                    ],
                ),
            ],
        }],
    },
    Page {
        name: menrva_core::message!("Preview"),
        icon: &icons::STUDIO_PREVIEW,
        icon_size: 45.0,
        sections: &[
            Section {
                title: Some(menrva_core::message!("Preview render")),
                controls: &[Control::PreviewCard, Control::StrokeLab],
            },
            Section {
                title: Some(menrva_core::message!("Preview properties")),
                controls: &[
                    toggle("preview_stamp", menrva_core::message!("Use stamp preview")),
                    slider("preview_size", menrva_core::message!("Size")),
                    slider("preview_pressure_min", menrva_core::message!("Pressure Minimum")),
                    shown("preview_pressure_scale", menrva_core::message!("Pressure Scale"), Shown::Double),
                    toggle("preview_wet_mix", menrva_core::message!("Wet Mix")),
                    shown("preview_tilt_offset", menrva_core::message!("Tilt angle"), Shown::Both),
                ],
            },
        ],
    },
    Page {
        name: menrva_core::message!("About this brush"),
        icon: &icons::STUDIO_ABOUT,
        icon_size: 45.0,
        sections: &[Section { title: None, controls: &[Control::About] }],
    },
];

/// Every key the controls read.
fn studio_keys() -> Vec<String> {
    fn add(c: &Control, keys: &mut Vec<String>) {
        match c {
            Control::Slider(key, ..) => {
                keys.push((*key).to_owned());
                let e = slider_extras((*key).to_owned());
                keys.extend([e.tilt_switch, e.tilt_angle].into_iter().filter(|k| !k.is_empty()));
            }
            Control::Toggle(key, ..) | Control::Choice(key, _) | Control::Kinds(key, _) | Control::Picker(key, _) => {
                keys.push((*key).to_owned());
            }
            Control::TaperBar(a, b, c) => keys.extend([a, b, c].map(|k| (*k).to_owned())),
            Control::TiltAngle => keys.push("tilt_angle".into()),
            Control::Roundness => keys.extend(["roundness".to_owned(), "shape_angle".to_owned()]),
            Control::Disclosure(_, inside) => inside.iter().for_each(|c| add(c, keys)),
            _ => {}
        }
    }
    let mut keys = Vec::new();
    for page in PAGES {
        for section in page.sections {
            section.controls.iter().for_each(|c| add(c, &mut keys));
        }
    }
    keys.push("most_size".into());
    keys.dedup();
    keys
}

/// What a space in the settings column can follow or come before, besides a control.
#[derive(Clone, Copy)]
enum Edge<'a> {
    Top,
    Title,
    Control(&'a Control),
}

/// The space between `above` and `below` (a control, or a title when none). Titles are 23 tall,
/// slider rows 55, switch and picker rows 47, list rows 44 with a line between.
fn gap(above: Edge, below: Option<&Control>) -> f32 {
    let line = |c: &Control| matches!(c, Control::Toggle(..) | Control::Picker(..));
    match (above, below) {
        (Edge::Top, _) => 8.0,
        (Edge::Title, Some(b)) => match b {
            b if line(b) => 7.5,
            Control::PressureCurve | Control::About => 29.0,
            Control::TiltAngle => 28.0,
            Control::Disclosure(..) => 41.0,
            _ => 23.0,
        },
        (Edge::Title, None) => 23.0,
        (Edge::Control(a), None) => match a {
            a if line(a) => 50.5,
            Control::Slider(..) => 46.5,
            Control::PreviewCard => 48.0,
            _ => 47.0,
        },
        (Edge::Control(a), Some(b)) => match a {
            a if line(a) => {
                if line(b) {
                    4.0
                } else {
                    19.5
                }
            }
            Control::Slider(..) | Control::Choice(..) => {
                if line(b) {
                    0.0
                } else {
                    15.5
                }
            }
            Control::Kinds(..) => 16.0,
            Control::TaperBar(..) => 23.5,
            Control::PressureCurve => 24.5,
            Control::TiltAngle => 21.5,
            Control::Roundness => 16.5,
            Control::Disclosure(..) => 29.0,
            _ => 15.5,
        },
    }
}

/// A slider's value as it reads.
fn shown_value(v: f32, shown: Shown, most: f32) -> String {
    let pc = (v * 100.0).round() as i32;
    // between ends that read by name, a value never rounds onto an end (0.996 reads 99%)
    let between = format!("{}%", pc.clamp(1, 99));
    let below_top = format!("{}%", pc.min(99));
    let named = |low: &str, high: &str| {
        if v <= 0.0 {
            low.to_owned()
        } else if v >= 1.0 {
            high.to_owned()
        } else {
            between.clone()
        }
    };
    match shown {
        Shown::Percent => named(tr("None"), tr("Max")),
        Shown::Both => {
            if v >= 1.0 {
                tr("Max").into()
            } else {
                below_top
            }
        }
        Shown::Grade => {
            if v >= 1.0 {
                tr("Smooth").into()
            } else {
                below_top
            }
        }
        Shown::Double => format!("{}%", (v * 200.0).round() as i32),
        Shown::Twice => {
            if v <= 0.0 {
                tr("None").into()
            } else if v >= 1.0 {
                tr("Max").into()
            } else {
                format!("{}%", ((v * 200.0).round() as i32).clamp(1, 199))
            }
        }
        Shown::Follow => {
            if v >= 1.0 {
                tr("Follow stroke").into()
            } else {
                below_top
            }
        }
        Shown::Count => format!("{}", 1 + (v * 15.0).round() as i32),
        Shown::Tip => named(tr("Sharp"), tr("Blunt")),
        Shown::Movement => named(tr("Stamp"), tr("Rolling")),
        Shown::Zoom => named(tr("Follow size"), tr("Cropped")),
        Shown::Charge => named(tr("Disabled"), tr("Max")),
        Shown::Metal => named("Non-Metallic", "Metallic"),
        Shown::Gloss => named("Glossy", "Matte"),
        Shown::Size => {
            let size = most * v.clamp(0.0, 1.0).powf(2.2);
            // Max only at the control's end: a size of more than a unit reads as its percent
            if v >= 1.0 {
                tr("Max").into()
            } else if size <= 0.0 {
                tr("None").into()
            } else {
                format!("{}%", (size * 100.0).round() as i32)
            }
        }
    }
}

fn preview_status(pending: bool) -> &'static str {
    tr(if pending { "Updating…" } else { "Preview unavailable" })
}

fn previous_preview_status(pending: bool) -> String {
    format!("{} · {}", tr("Previous preview"), preview_status(pending))
}

/// A combined Preview card's image slot in this frame only. Reserve its place
/// below the border/name while laying out controls, then paint after all input has
/// potentially advanced the brush revision. Never retain a Painter between frames.
struct PreviewCardPaint {
    painter: egui::Painter,
    image: egui::layers::ShapeIdx,
    card: Rect,
}

impl PreviewCardPaint {
    fn finish(self, texture: Option<&TextureHandle>, pending: bool) {
        if let Some(t) = texture {
            // The stroke fills the card's height, cropped at its sides, exactly as before.
            let [w, h] = t.size().map(|v| v.max(1) as f32);
            let k = self.card.height() / h;
            let shown_w = (self.card.width() / (w * k)).min(1.0);
            let uv = Rect::from_min_max(pos2(0.5 - shown_w / 2.0, 0.0), pos2(0.5 + shown_w / 2.0, 1.0));
            self.painter.set(self.image, egui::Shape::image(t.id(), self.card, uv, Color32::WHITE));
        } else {
            // No old brush result masquerades as a current sample while it is being
            // regenerated. A failed render is distinct from one still pending.
            text_in(
                &self.painter,
                pos2(self.card.center().x, self.card.bottom() - 14.0),
                Align2::CENTER_CENTER,
                preview_status(pending),
                13.0,
                Weight::Regular,
                argb(PREVIEW_NAME),
                (self.card.width() - 16.0).max(0.0),
            );
        }
    }
}

/// What the studio asks of the app.
pub enum Asked {
    /// Closed (kept or not): the library shows the brush as it now is.
    Closed,
}

type PartImages = [egui::ColorImage; 2];

const COMBINED_PREVIEW_ATTEMPTS: u8 = 3;
const COMBINED_PREVIEW_RETRY: Duration = Duration::from_millis(250);
const PART_PREVIEW_ATTEMPTS: u8 = 3;
const PART_PREVIEW_RETRY: Duration = Duration::from_millis(250);

/// The two compact rows and two expanded cards can coexist. Reserve their picture
/// slots on the correct layers, but finish only after all this frame's brush edits
/// and worker receipts. No stale picture can look current for an intervening frame.
type PartPaints = [Option<PartPaint>; 4];

struct PartPaint {
    painter: egui::Painter,
    image: egui::layers::ShapeIdx,
    rect: Rect,
    part: usize,
    ink: Color32,
}

impl PartPaint {
    fn reserve(ui: &Ui, part: usize, rect: Rect, ink: Color32) -> Self {
        let painter = ui.painter().clone();
        let image = painter.add(egui::Shape::Noop);
        Self { painter, image, rect, part, ink }
    }

    fn finish(self, studio: &Studio) {
        let current = studio.parts_presented == Some(studio.preview_generation);
        let texture = studio.part_previews.get(self.part).and_then(Option::as_ref);
        let pending = studio.parts_stale
            || studio.parts_drawing.as_ref().is_some_and(|job| {
                job.generation == studio.preview_generation && !job.cancelled.load(Ordering::SeqCst)
            });
        let mut picture = self.rect;
        if !current {
            // Both cards describe the same last complete revision. The footer is
            // explicit even when a retry is exhausted, not an unlabeled old image.
            picture.max.y -= 18.0;
            let words =
                if texture.is_some() { previous_preview_status(pending) } else { preview_status(pending).to_owned() };
            text_in(
                &self.painter,
                pos2(self.rect.center().x, self.rect.bottom() - 2.0),
                Align2::CENTER_BOTTOM,
                &words,
                11.5,
                Weight::Regular,
                self.ink,
                self.rect.width() - 8.0,
            );
        }
        if let Some(texture) = texture {
            let size = texture.size_vec2();
            let scale = (picture.width() / size.x).min(picture.height() / size.y);
            let at = Rect::from_center_size(picture.center(), size * scale);
            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            self.painter.set(self.image, egui::Shape::image(texture.id(), at, uv, Color32::WHITE));
        } else {
            // The part is still identifiable and its navigation remains available.
            text(
                &self.painter,
                picture.center(),
                Align2::CENTER_CENTER,
                if self.part == 0 { tr("Primary") } else { tr("Secondary") },
                13.0,
                Weight::Regular,
                self.ink,
            );
        }
    }
}

/// One combined preview job. Cancellation is one-way for this generation;
/// the receiver still owns the sole worker slot until the worker finishes.
struct CombinedPreviewJob {
    generation: u64,
    cancelled: Arc<AtomicBool>,
    result: std::sync::mpsc::Receiver<Option<egui::ColorImage>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CombinedPreviewPoint {
    BeforeNative,
    AfterNative,
}
#[cfg(test)]
type CombinedPreviewProbe = Box<dyn FnMut(CombinedPreviewPoint, Option<&menrva_core::ThumbnailImage>) + Send>;

/// One dual preview job. Keep its receiver until the worker actually finishes, even
/// after cancelling it, so a new owner cannot stack more preview work behind it.
struct PartPreviewJob {
    generation: u64,
    cancelled: Arc<AtomicBool>,
    result: std::sync::mpsc::Receiver<Option<PartImages>>,
}

#[cfg(test)]
type PartPreviewProbe = Box<dyn FnMut(bool, Option<&menrva_core::ThumbnailImage>) + Send>;

#[cfg(test)]
enum CombinedPreviewFault {
    SpawnRejected,
    Disconnected,
}

#[cfg(test)]
enum PartPreviewFault {
    SpawnRejected,
    Disconnected,
}

#[derive(Default)]
pub struct Studio {
    pub open: bool,
    /// The rows plugins add to Properties: each one's label, key and choices.
    pub plugin_rows: Vec<(String, String, Vec<String>)>,
    tab: usize,
    name: String,
    /// The name as typed in its field on the About page, and whether the field has been focused.
    renaming: Option<(String, bool)>,
    values: HashMap<String, f32>,
    /// Confirmed by the current Studio view (which may be the ordered provisional desk).
    /// Keep the raw values entry for exactly the previous relative-drag arithmetic.
    spacing_display: Option<f32>,
    /// The accepted max, min and common size scale. Size requests stay raw only
    /// during their own pointer gesture; the other row always sees the coupled result.
    size_display: Option<[f32; 3]>,
    /// A new brush: cancelled, it goes.
    new_brush: Option<u64>,
    /// The drawing pad: its canvas, where it shows (points), its picture, whether its first
    /// frame was drawn, its colour, and a stroke on it.
    pub pad: Option<Arc<CanvasSession>>,
    pub pad_rect: Option<Rect>,
    pub pad_texture: Option<TextureId>,
    pad_ready: bool,
    pad_colour: usize,
    pad_stroke: bool,
    /// The pen painting on the pad, if one is: its pointer and pressure as last given.
    pad_pen: Option<(u64, f32)>,
    pad_menu: bool,
    /// A plugin's Randomise was tapped: the brush is set at random once the frame is drawn.
    randomise_tapped: bool,
    /// The frame the pad menu opened in (the press that opened it doesn't close it).
    pad_menu_frame: u64,
    /// The brush's sample stroke, when it is drawn again, and the one being drawn on a thread of its
    /// own (a plugin's brush engine may take seconds over a brush's first).
    preview: Option<TextureHandle>,
    preview_due: Option<Instant>,
    preview_drawing: Option<CombinedPreviewJob>,
    preview_generation: u64,
    /// Initial admission and bounded retries of this combined generation.
    preview_attempts: u8,
    #[cfg(test)]
    preview_fault: Option<CombinedPreviewFault>,
    #[cfg(test)]
    preview_probe: Option<CombinedPreviewProbe>,
    #[cfg(test)]
    preview_presented: Option<u64>,
    parts_drawing: Option<PartPreviewJob>,
    #[cfg(test)]
    part_preview_probe: Option<PartPreviewProbe>,
    /// Generation of the last *complete* installed pair, never one component alone.
    parts_presented: Option<u64>,
    parts_attempts: u8,
    parts_retry_at: Option<Instant>,
    #[cfg(test)]
    part_preview_fault: Option<PartPreviewFault>,
    stroke_lab: stroke_lab::Panel,
    /// The source images, by kind; the Disclosure cards open.
    sources: HashMap<String, TextureHandle>,
    open_cards: HashSet<&'static str>,
    /// The Stylus page's pressure curve and its editor.
    curve_points: Vec<[f32; 2]>,
    curve: crate::curve::CurveEditor,
    /// A slider's keypad, and a blend mode's list (its key, where its row is, and whether it just
    /// opened), while open.
    keypad: Option<Keypad>,
    blend_list: Option<(&'static str, f32, bool)>,
    /// A dual brush: whether this is one, the second part showing, the page the other part was
    /// on, its parts' sample strokes (and whether to draw them again), and where their cards
    /// are, while open.
    dual: bool,
    second: bool,
    other_tab: usize,
    part_previews: [Option<TextureHandle>; 2],
    parts_stale: bool,
    part_cards: Option<Pos2>,
    /// The Secondary card pressed (when, where), and the Uncombine callout a held press shows
    /// (where the press was).
    part_press: Option<(f64, Pos2)>,
    part_callout: Option<Pos2>,
    /// A wide window (the pages' card, sources as squares); the brush's About; the pad shown as a
    /// sphere (and since when it was told).
    wide: bool,
    /// Loaded only when the current part's About page is actually drawn.
    about: Option<AboutShown>,
    sphere: Option<bool>,
    started: Option<Instant>,
    /// A source's editor, while open.
    source_editor: Option<crate::source_editor::SourceEditor>,
    /// The About page asking before a new reset point (true) or a reset (false).
    reset_alert: crate::alert::Alert,
    reset_asked: Option<bool>,
    /// A dual brush's Uncombine, asking first.
    uncombine_alert: crate::alert::Alert,
}

impl Studio {
    /// Opens the studio on the current tool's brush (`new`: one just made, which Cancel throws
    /// away).
    pub fn begin(&mut self, ctx: &egui::Context, session: &CanvasSession, new: Option<u64>) {
        self.cancel_previews();
        self.preview = None;
        self.part_previews = [None, None];
        self.parts_presented = None;
        self.spacing_display = None;
        self.size_display = None;
        #[cfg(test)]
        {
            self.preview_presented = None;
        }
        self.name = session.studio_begin();
        self.stroke_lab.close();
        self.renaming = None;
        self.dual = session.studio_is_dual();
        self.second = false;
        self.other_tab = 0;
        self.parts_stale = self.dual;
        self.part_cards = None;
        self.part_press = None;
        self.part_callout = None;
        self.new_brush = new;
        // white on the dark pad, black on the light
        self.pad_colour = if crate::look::light() { PAD_BLACK } else { PAD_WHITE };
        self.open = true;
        self.pad_menu = false;
        self.source_editor = None;
        self.open_cards.clear();
        self.started = Some(Instant::now());
        self.read(ctx, session);
    }

    /// Tests: how many pages the studio has, and the page `page` shown.
    #[cfg(test)]
    pub(crate) const PAGE_COUNT: usize = PAGES.len();

    #[cfg(test)]
    pub(crate) fn show_page(&mut self, page: usize) {
        self.tab = page;
    }

    fn read(&mut self, ctx: &egui::Context, session: &CanvasSession) {
        let mut keys = studio_keys();
        keys.extend(self.plugin_rows.iter().map(|(_, key, _)| key.clone()));
        let values = session.studio_settings(keys.clone());
        self.values = keys.into_iter().zip(values).collect();
        self.spacing_display = self.values.get("spacing").copied();
        self.accept_sizes(Some(["max_size", "min_size", "most_size"].map(|key| self.value(key))), None);
        // A full desk read (including a part switch) retires the old About owner.
        // Its author PNGs are not inputs to any of the other Studio pages.
        self.about = None;
        self.read_sources(ctx, session);
        let points = session.studio_curve();
        self.curve_points = points.as_chunks::<2>().0.to_vec();
        if self.curve_points.len() < 2 {
            self.curve_points = crate::curve::straight();
        }
        self.mark_previews(Instant::now());
    }

    fn read_sources(&mut self, ctx: &egui::Context, session: &CanvasSession) {
        self.sources.clear();
        for kind in [SourceKind::Shape, SourceKind::Grain, SourceKind::Metallic, SourceKind::Roughness] {
            let pixels = session.studio_source_picture(kind);
            let n = (pixels.len() as f64).sqrt() as usize;
            if n == 0 || n * n != pixels.len() {
                continue;
            }
            let rgba: Vec<u8> = pixels.iter().flat_map(|&v| [v, v, v, 255]).collect();
            let image = egui::ColorImage::from_rgba_unmultiplied([n, n], &rgba);
            let texture = ctx.load_texture(format!("source {kind:?}"), image, egui::TextureOptions::LINEAR);
            self.sources.insert(format!("{kind:?}"), texture);
        }
    }

    fn value(&self, key: &str) -> f32 {
        self.values.get(key).copied().unwrap_or(0.0)
    }

    /// Keep the active drag's exact fractional arithmetic, but never let a dependent
    /// row retain an impossible requested value. A new gesture starts at its real value.
    fn accept_sizes(&mut self, sizes: Option<[f32; 3]>, raw: Option<(&str, f32)>) {
        self.size_display = sizes;
        if let Some(sizes) = sizes {
            for (key, actual) in ["max_size", "min_size", "most_size"].into_iter().zip(sizes) {
                let value = raw.filter(|(edited, _)| *edited == key).map_or(actual, |(_, v)| v);
                self.values.insert(key.to_owned(), value);
            }
        }
    }

    /// Shows a dual brush's first or `second`, each on the page it was left on.
    fn show_part(&mut self, ctx: &egui::Context, session: &CanvasSession, second: bool) {
        if second != self.second {
            self.second = second;
            std::mem::swap(&mut self.tab, &mut self.other_tab);
            session.studio_show_second(second);
            self.read(ctx, session);
        }
    }

    /// Retire optional preview work as soon as its owner changes. A native
    /// sample already drawing finishes; a queued sample or next part need not.
    fn cancel_previews(&self) {
        if let Some(job) = &self.preview_drawing {
            job.cancelled.store(true, Ordering::SeqCst);
        }
        if let Some(job) = &self.parts_drawing {
            job.cancelled.store(true, Ordering::SeqCst);
        }
    }

    /// All sample textures are secondary views of the current studio brush. They never
    /// block the window, compete with an active pad redraw, or publish an old generation.
    fn mark_previews(&mut self, due: Instant) {
        self.cancel_previews();
        self.preview_generation = self.preview_generation.wrapping_add(1);
        // The installed combined texture is a result of its previous revision too.
        // Worker acceptance alone cannot make that old image fit the new controls.
        self.preview = None;
        #[cfg(test)]
        {
            self.preview_presented = None;
        }
        self.preview_due = Some(due);
        self.preview_attempts = 0;
        self.parts_stale = self.dual;
        self.parts_attempts = 0;
        self.parts_retry_at = None;
    }

    /// Restore only the current combined demand. Its existing visible-page
    /// admission gate decides whether to request the next wake; a hidden
    /// page may retain the due time without repainting anything.
    fn combined_preview_failed(&mut self) {
        self.preview_due =
            (self.preview_attempts < COMBINED_PREVIEW_ATTEMPTS).then(|| Instant::now() + COMBINED_PREVIEW_RETRY);
    }

    fn part_preview_failed(&mut self, ctx: &egui::Context) {
        // A current generation alone may retry, twice after its initial attempt.
        // A new accepted brush edit gets its own budget; an obsolete worker never
        // spends it. There is no perpetual repaint or native loop on failure.
        self.parts_stale = self.parts_attempts < PART_PREVIEW_ATTEMPTS;
        self.parts_retry_at = self.parts_stale.then(|| Instant::now() + PART_PREVIEW_RETRY);
        if self.parts_stale {
            ctx.request_repaint_after(PART_PREVIEW_RETRY);
        }
    }

    fn read_previews(&mut self, ctx: &egui::Context, session: &Arc<CanvasSession>) {
        use std::sync::mpsc::TryRecvError;
        if let Some(job) = &self.preview_drawing {
            let receipt = job.result.try_recv();
            if matches!(&receipt, Err(TryRecvError::Empty)) {
                ctx.request_repaint_after(Duration::from_millis(50));
            } else {
                let generation = job.generation;
                let current = generation == self.preview_generation && !job.cancelled.load(Ordering::SeqCst);
                self.preview_drawing = None;
                if current {
                    if let Ok(Some(i)) = receipt {
                        self.preview = Some(ctx.load_texture("studio preview", i, egui::TextureOptions::LINEAR));
                        #[cfg(test)]
                        {
                            self.preview_presented = Some(generation);
                        }
                    } else {
                        self.combined_preview_failed();
                    }
                }
            }
        }
        if let Some(job) = &self.parts_drawing {
            let receipt = job.result.try_recv();
            if receipt.is_ok() || matches!(&receipt, Err(TryRecvError::Disconnected)) {
                let generation = job.generation;
                let current = generation == self.preview_generation && !job.cancelled.load(Ordering::SeqCst);
                self.parts_drawing = None;
                if current {
                    if let Ok(Some(images)) = receipt {
                        // The worker can return only a complete pair. Make both
                        // handles before replacing the previous coherent revision.
                        let [primary, secondary] = images;
                        let load = |i, image| {
                            ctx.load_texture(format!("studio part {i}"), image, egui::TextureOptions::LINEAR)
                        };
                        let textures = [load(0, primary), load(1, secondary)];
                        self.part_previews = textures.map(Some);
                        self.parts_presented = Some(generation);
                        self.parts_retry_at = None;
                    } else {
                        self.part_preview_failed(ctx);
                    }
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
        // The combined card exists only on Preview; dual part thumbnails only on the
        // named page strip or its actual expanded part cards.
        let screen = ctx.content_rect();
        let combined = PAGES.get(self.tab).is_some_and(|p| p.name == "Preview");
        let parts = self.parts_stale
            && self.dual
            && (self.part_cards.is_some()
                || side_by_side(screen.width(), screen.height())
                || menrva_core::studio_pages_named(screen.width()));
        let due = combined.then_some(self.preview_due).flatten();
        if due.is_none() && !parts {
            return;
        }
        // Keep at most one sample job per studio, even across Close/Begin. A held
        // slider, pad drawing or the real redraw has priority over these samples.
        if self.preview_drawing.is_some()
            || self.parts_drawing.is_some()
            || ctx.input(|i| i.pointer.any_down())
            || self.pad.as_ref().is_some_and(|p| p.pad_syncing())
        {
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        if let Some(due) = due {
            if Instant::now() < due {
                ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
                return;
            }
            self.preview_due = None;
            self.preview_attempts += 1;
            #[cfg(not(test))]
            let job = brush_preview(session, self.preview_generation);
            #[cfg(test)]
            let job = match self.preview_fault.take() {
                Some(CombinedPreviewFault::SpawnRejected) => None,
                Some(CombinedPreviewFault::Disconnected) => {
                    let (sender, result) = std::sync::mpsc::channel();
                    drop(sender);
                    Some(CombinedPreviewJob {
                        generation: self.preview_generation,
                        cancelled: Arc::new(AtomicBool::new(false)),
                        result,
                    })
                }
                None => match self.preview_probe.take() {
                    Some(probe) => brush_preview_observed(session, self.preview_generation, probe),
                    None => brush_preview(session, self.preview_generation),
                },
            };
            self.preview_drawing = job;
            if self.preview_drawing.is_none() {
                self.combined_preview_failed();
                // This branch is admitted only on the visible Preview page.
                // Unlike a completed receipt above, it has already passed
                // the due-time check for this frame.
                if let Some(due) = self.preview_due {
                    ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
                }
            }
        } else if parts {
            // Cards use the same revision, same full sample resolutions and actual native
            // brush renderer, not a synthetic thumbnail. Both are drawn on one worker.
            if let Some(retry_at) = self.parts_retry_at
                && let Some(delay) = retry_at.checked_duration_since(Instant::now())
            {
                ctx.request_repaint_after(delay);
                return;
            }
            self.parts_retry_at = None;
            self.parts_stale = false;
            self.parts_attempts += 1;
            #[cfg(not(test))]
            let job = part_previews(session, self.preview_generation);
            #[cfg(test)]
            let job = match self.part_preview_fault.take() {
                Some(PartPreviewFault::SpawnRejected) => None,
                Some(PartPreviewFault::Disconnected) => {
                    let (sender, result) = std::sync::mpsc::channel();
                    drop(sender);
                    Some(PartPreviewJob {
                        generation: self.preview_generation,
                        cancelled: Arc::new(AtomicBool::new(false)),
                        result,
                    })
                }
                None => match self.part_preview_probe.take() {
                    Some(probe) => part_previews_observed(session, self.preview_generation, probe),
                    None => part_previews(session, self.preview_generation),
                },
            };
            self.parts_drawing = job;
            if self.parts_drawing.is_none() {
                self.part_preview_failed(ctx);
            }
        }
        if self.preview_drawing.is_some() || self.parts_drawing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    /// The two parts, at `top`, the shown one barred: tapped it opens their cards, the other shows.
    fn parts(&mut self, ui: &mut Ui, session: &CanvasSession, card: Rect, top: f32, paint: &mut PartPaints) {
        for (i, second) in [false, true].into_iter().enumerate() {
            let at = pos2(card.left() + 8.0, top + i as f32 * PART_PITCH);
            let row = Rect::from_min_size(at, vec2(card.width() - 16.0, PART_HEIGHT));
            if let Some(slot) = paint.get_mut(i) {
                *slot = Some(PartPaint::reserve(ui, i, row, argb(LABEL)));
            }
            if second == self.second {
                let bar = Rect::from_min_size(row.min, vec2(PART_BAR, PART_HEIGHT - 1.0));
                ui.painter().rect_filled(bar, 2, argb(pc::ACCENT));
            }
            if ui.interact(row, ui.scope_id().with(("part", i)), Sense::click()).clicked() {
                if second == self.second {
                    self.part_cards = Some(pos2(card.left() + 8.0, top));
                } else {
                    self.show_part(ui.ctx(), session, second);
                }
            }
        }
    }

    /// The parts as cards over the column, Combine Mode between them: a card tapped shows that
    /// part and they stay; the Secondary card held offers Uncombine in a callout under the press;
    /// a tap anywhere else closes them.
    fn part_cards_view(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        paint: &mut PartPaints,
    ) {
        let Some(at) = self.part_cards else { return };
        let row_top = at.y + PART_CARD.y + PART_CARD_GAP;
        let row = Rect::from_min_size(pos2(at.x, row_top), vec2(PART_CARD.x, COMBINE_ROW));
        let below = pos2(at.x, row.bottom() + PART_CARD_GAP);
        let whole = Rect::from_min_size(at, vec2(PART_CARD.x, below.y + PART_CARD.y - at.y));
        let now = ctx.input(|i| i.time);
        let callout =
            self.part_callout.map(|p| Rect::from_center_size(pos2(p.x, p.y + CALLOUT_DROP + CALLOUT.y / 2.0), CALLOUT));
        egui::Area::new(Id::unique("studio parts")).fixed_pos(at).order(Order::Foreground).show(ctx, |ui| {
            ui.allocate_rect(whole, Sense::click());
            ui.painter().rect_filled(whole, 12, argb(TABS_FILL));
            for (i, (second, name, top)) in
                [(false, tr("Primary"), at), (true, tr("Secondary"), below)].into_iter().enumerate()
            {
                let card = Rect::from_min_size(top, PART_CARD);
                let on = second == self.second;
                ui.painter().rect_filled(card, 12, if on { argb(pc::ACCENT) } else { argb(PART_CARD_FILL) });
                let label = pos2(card.left() + 11.0, card.top() + 7.0);
                let ink = if on { Color32::WHITE } else { argb(PAGE_INK) };
                text(ui.painter(), label, Align2::LEFT_TOP, name, 12.5, Weight::SemiBold, ink);
                if let Some(slot) = paint.get_mut(2 + i) {
                    *slot = Some(PartPaint::reserve(ui, i, card.shrink2(vec2(30.0, 20.0)), Color32::WHITE));
                }
                let response = ui.interact(card, ui.scope_id().with(("part card", i)), Sense::click_and_drag());
                if second {
                    // held still: the Uncombine callout under the press, the press itself taken
                    if response.is_pointer_button_down_on() && !response.dragged() {
                        let press = *self
                            .part_press
                            .get_or_insert((now, response.interact_pointer_pos().unwrap_or(card.center())));
                        if self.part_callout.is_none() && now - press.0 >= CALLOUT_HOLD {
                            self.part_callout = Some(press.1);
                        } else if self.part_callout.is_none() {
                            ui.ctx().request_repaint();
                        }
                    } else {
                        self.part_press = None;
                    }
                }
                if response.clicked() && self.part_callout.is_none() {
                    self.show_part(ctx, session, second);
                }
            }
            let mode = session.studio_combine_mode();
            let name = menrva_core::combine_blend_modes()
                .into_iter()
                .find(|m| m.id == mode)
                .map_or_else(String::new, |m| m.label);
            let left = pos2(row.left() + 11.0, row.center().y);
            text(ui.painter(), left, Align2::LEFT_CENTER, tr("Combine Mode"), 17.0, Weight::Regular, argb(DIM));
            let right = pos2(row.right() - 42.0, row.center().y);
            text(ui.painter(), right, Align2::RIGHT_CENTER, &name, 15.0, Weight::Regular, argb(pc::ACCENT));
            look.icon(ui, &icons::CHEVRON_RIGHT, pos2(row.right() - 18.0, row.center().y), 24.0, argb(DIM));
            if ui.interact(row, ui.scope_id().with("combine mode"), Sense::click()).clicked() {
                self.blend_list = Some((COMBINE_MODE, row.center().y, true));
            }
        });
        if let Some(rect) = callout {
            egui::Area::new(Id::unique("studio uncombine")).fixed_pos(rect.min).order(Order::Tooltip).show(ctx, |ui| {
                ui.allocate_rect(rect, Sense::click());
                ui.painter().rect_filled(rect, CALLOUT.y / 2.0, argb(CALLOUT_FILL));
                text(
                    ui.painter(),
                    rect.center(),
                    Align2::CENTER_CENTER,
                    tr("Uncombine"),
                    15.0,
                    Weight::Regular,
                    argb(CALLOUT_INK),
                );
                if ui.interact(rect, ui.scope_id().with("uncombine"), Sense::click()).clicked() {
                    self.part_cards = None;
                    self.part_callout = None;
                    self.part_press = None;
                    self.uncombine_alert.ask(crate::alert::Asking {
                        title: tr("Uncombine these brushes?").into(),
                        message: tr("The pair becomes two brushes again, side by side in the set. It can't be undone.")
                            .into(),
                        action: tr("Uncombine").into(),
                        icon: Some(&icons::ALERT_QUESTION),
                        destructive: false,
                        extra: None,
                        first: None,
                        alone: false,
                    });
                }
            });
        }
        // a press outside the callout closes it (one outside the cards, them too)
        let pressed = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        if let Some(p) = pressed {
            if callout.is_some_and(|c| !c.contains(p)) {
                self.part_callout = None;
            }
            if !whole.contains(p) && callout.is_none_or(|c| !c.contains(p)) && self.blend_list.is_none() {
                self.part_cards = None;
                self.part_callout = None;
            }
        }
    }

    fn set(&mut self, session: &Arc<CanvasSession>, key: &str, value: f32) {
        let changed = if key == "spacing" {
            // Confirm the view's actual value and sizes at the same edit. The accepted
            // desk result can be provisional until ordered replay on the canvas.
            let receipt = session.set_studio_spacing_view_changed(value);
            self.spacing_display = receipt.map(|(actual, _, _, _)| actual);
            if receipt.is_some() {
                // Preserve the exact raw request as the next drag's arithmetic origin, even
                // while the real engine is already clamped to the same effective value.
                self.values.insert(key.to_owned(), value);
            }
            self.accept_sizes(receipt.map(|(_, sizes, _, _)| sizes), None);
            receipt.is_some_and(|(_, _, _, changed)| changed)
        } else if matches!(key, "max_size" | "min_size") {
            let receipt = session.set_studio_size_view_changed(key, value);
            self.accept_sizes(receipt.map(|(sizes, _, _)| sizes), Some((key, value)));
            receipt.is_some_and(|(_, _, changed)| changed)
        } else {
            self.values.insert(key.to_owned(), value);
            session.set_studio_setting_changed(key.to_owned(), value)
        };
        if changed {
            self.mark_previews(Instant::now() + PREVIEW_DELAY);
            self.sync_pad(session);
        }
    }

    /// The pad's canvas is made: dark, painting with the brush being edited, keeping its strokes.
    pub fn start_pad(&mut self, pad: Arc<CanvasSession>, session: &Arc<CanvasSession>) {
        let back = if crate::look::light() { PAD_BACK_LIGHT } else { PAD_BACK };
        pad.set_background_color(back, back, back, true);
        pad.keep_strokes();
        self.pad = Some(pad);
        self.pad_ready = false;
        self.sync_pad(session);
    }

    /// The pad paints with the brush as it is now, and what is on it is drawn again that way.
    fn sync_pad(&self, session: &Arc<CanvasSession>) {
        let Some(pad) = &self.pad else { return };
        let c = PAD_COLOURS.get(self.pad_colour).copied().unwrap_or(0xFFFFFF);
        let unit = |shift: u32| ((c >> shift) & 0xFF) as f32 / 255.0;
        // drawn again on the core's own thread: a slider dragged doesn't wait for it
        Arc::clone(pad).sync_pad(Arc::clone(session), unit(16), unit(8), unit(0));
    }

    /// Closes the studio: `keep` keeps the edits, otherwise the brush goes back to how it opened
    /// (a new brush cancelled goes).
    pub fn close(&mut self, session: &CanvasSession, keep: bool) {
        self.cancel_previews();
        session.studio_end(keep);
        if !keep && let Some(brush) = self.new_brush {
            session.delete_brush_by_id(brush);
        }
        self.new_brush = None;
        self.open = false;
        self.spacing_display = None;
        self.size_display = None;
        self.stroke_lab.close();
        self.pad = None;
        self.pad_texture = None;
        self.pad_menu = false;
        self.source_editor = None;
        self.about = None;
        self.preview = None;
        self.part_previews = [None, None];
        self.parts_presented = None;
        self.parts_attempts = 0;
        self.parts_retry_at = None;
        self.preview_generation = self.preview_generation.wrapping_add(1);
        self.preview_due = None;
        self.preview_attempts = 0;
        self.parts_stale = false;
        // Retain pending receivers until they finish so reopening cannot stack workers.
    }

    /// The confirmed new reset point changes the date the About page displays. Read
    /// its complete current owner only if the page is drawn, just as on a fresh desk.
    fn new_reset_point(&mut self, session: &CanvasSession) {
        session.studio_new_reset_point();
        self.about = None;
    }

    /// Shows the studio over everything while open.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &Arc<CanvasSession>,
        prefs: &mut crate::prefs::Prefs,
    ) -> Option<Asked> {
        if !self.open {
            return None;
        }
        if self.stroke_lab.is_open() {
            self.stroke_lab.show(ctx, session);
            return None;
        }
        // End the relative size request with its gesture. A fresh drag from a
        // clamped knob must not start at an invisible request beyond the bound.
        if !ctx.input(|i| i.pointer.any_down()) {
            for (key, actual) in ["max_size", "min_size"].into_iter().zip(self.size_display.into_iter().flatten()) {
                if self.value(key).to_bits() != actual.to_bits() {
                    self.values.insert(key.to_owned(), actual);
                }
            }
        }
        self.plugin_rows = plugin_rows(&prefs.plugins);
        let screen = ctx.content_rect();
        let wide = side_by_side(screen.width(), screen.height());
        self.wide = wide;
        // a sphere showing the brush's materials on their page, or on every page with the 3D
        // preview on
        let sphere = PAGES.get(self.tab).is_some_and(|p| p.name == "Materials") || prefs.pad_3d;
        if self.pad_ready
            && self.sphere != Some(sphere)
            && let Some(pad) = &self.pad
        {
            pad.show_sphere(sphere);
            self.sphere = Some(sphere);
        }
        // the About page's question, answered
        if self.reset_alert.show(ctx, look) == Some(crate::alert::Answer::Action) {
            match self.reset_asked.take() {
                Some(true) => self.new_reset_point(session),
                Some(false) => {
                    session.studio_reset();
                    self.read(ctx, session);
                    self.sync_pad(session);
                }
                None => {}
            }
        }
        let mut asked = None;
        let mut preview_paint = None;
        let mut parts_paint: PartPaints = std::array::from_fn(|_| None);
        egui::Area::new(Id::unique("brush studio")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            ui.allocate_rect(screen, Sense::click_and_drag());
            ui.painter().rect_filled(screen, 0, argb(BACK));
            // a wide window upright lists the pages by name, as side by side
            let named = wide || menrva_core::studio_pages_named(screen.width());
            let (pages, settings, pad) = if wide {
                let card = Rect::from_min_max(
                    screen.min + vec2(10.0, 10.0),
                    pos2(screen.left() + 330.0, screen.bottom() - 10.0),
                );
                let settings = Rect::from_min_max(
                    pos2(card.right(), screen.top()),
                    pos2(card.right() + SETTINGS_WIDTH, screen.bottom()),
                );
                let line = Rect::from_min_max(
                    pos2(settings.right(), screen.top()),
                    pos2(settings.right() + 1.0, screen.bottom()),
                );
                ui.painter().rect_filled(line, 0, argb(LINE));
                (card, settings, Rect::from_min_max(pos2(line.right(), screen.top()), screen.max))
            } else {
                let rail = if named {
                    Rect::from_min_max(
                        screen.min + vec2(10.0, 10.0),
                        pos2(screen.left() + 330.0, screen.bottom() - 10.0),
                    )
                } else {
                    Rect::from_min_max(screen.min, pos2(screen.left() + TABS_WIDTH, screen.bottom()))
                };
                let pad = Rect::from_min_max(
                    pos2(rail.right(), screen.top()),
                    pos2(screen.right(), screen.top() + upright_pad_height(screen.height())),
                );
                let line =
                    Rect::from_min_max(pos2(rail.right(), pad.bottom()), pos2(screen.right(), pad.bottom() + 1.0));
                ui.painter().rect_filled(line, 0, argb(LINE));
                (rail, Rect::from_min_max(pos2(rail.right(), line.bottom()), screen.max), pad)
            };
            if named {
                self.pages_card(ui, look, session, pages, &mut parts_paint);
            } else {
                self.rail(ui, look, pages);
            }
            preview_paint = self.settings(ui, look, session, settings);
            let randomises = prefs.plugins.randomises_brushes();
            if let Some(done) = self.pad_view(ui, look, pad, randomises) {
                self.close(session, done);
                asked = Some(Asked::Closed);
            }
        });
        if std::mem::take(&mut self.randomise_tapped) && session.studio_randomise() {
            self.read(ctx, session);
            self.sync_pad(session);
        }
        if self.pad_menu {
            self.pad_menu(ctx, session, prefs);
        }
        if let Some(mut keypad) = self.keypad.take()
            && keypad.show(ctx, look, session, self)
        {
            self.keypad = Some(keypad);
        }
        self.part_cards_view(ctx, look, session, &mut parts_paint);
        // uncombined: the studio closes keeping its edits, then the pair parts in the library
        if self.uncombine_alert.show(ctx, look) == Some(crate::alert::Answer::Action) {
            let brush = session.current_brush();
            self.close(session, true);
            session.uncombine_brush_by_id(brush.id);
            asked = Some(Asked::Closed);
        }
        self.blend_list_view(ctx, look, session);
        let mut curve = std::mem::take(&mut self.curve_points);
        if self.curve.menu(ctx, &mut curve) {
            session.set_studio_curve(curve.iter().flatten().copied().collect());
            self.mark_previews(Instant::now() + PREVIEW_DELAY);
            self.sync_pad(session);
        }
        self.curve_points = curve;
        if let Some(editor) = self.source_editor.as_mut()
            && let Some(changed) = editor.show(ctx, look, session, wide)
        {
            self.source_editor = None;
            if changed {
                self.read_sources(ctx, session);
                // Source editing is not the slider hot path. Refresh the displayed
                // owner, without round-tripping the raw drag origin through a label.
                let confirmed = session
                    .studio_settings(["spacing", "max_size", "min_size", "most_size"].map(str::to_owned).to_vec());
                self.spacing_display = confirmed.first().copied();
                // Shape source changes can change size_unit (round tip versus image).
                self.accept_sizes(confirmed.get(1..4).and_then(|values| values.try_into().ok()), None);
                self.changed(session);
            }
        }
        if self.open {
            self.read_previews(ctx, session);
            // This includes settings, pad menu, keypad, reset, parts and source
            // editor input. A result invalidated anywhere in this frame cannot
            // have already emitted an image mesh for its old generation.
            if let Some(card) = preview_paint {
                card.finish(self.preview.as_ref(), self.preview_due.is_some() || self.preview_drawing.is_some());
            }
            for card in parts_paint.into_iter().flatten() {
                card.finish(self);
            }
        }
        asked
    }

    /// Wide: the pages by icon and name on a card headed "Brush Studio".
    fn pages_card(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &CanvasSession,
        card: Rect,
        paint: &mut PartPaints,
    ) {
        ui.painter().rect_filled(card, 20, argb(TABS_FILL));
        ui.painter().rect_stroke(card, 20, Stroke::new(1.0, argb(CARD_EDGE)), egui::StrokeKind::Inside);
        let at = pos2(card.left() + 24.0, card.top() + 19.0);
        text(ui.painter(), at, Align2::LEFT_TOP, tr("Brush Studio"), 23.0, Weight::Bold, argb(CARD_TITLE));
        let mut y = card.top() + 19.0 + 29.0 + 17.0;
        if self.dual {
            self.parts(ui, session, card, y, paint);
            y += PARTS_HEIGHT;
        }
        for (i, page) in PAGES.iter().enumerate() {
            if self.second && !SECOND_PAGES.contains(&page.name) {
                continue;
            }
            let row = Rect::from_min_size(pos2(card.left() + 8.0, y), vec2(card.width() - 16.0, 44.0));
            let on = self.tab == i;
            if on {
                ui.painter().rect_filled(row, 22, argb(pc::ACCENT));
            }
            let ink = if on { Color32::WHITE } else { argb(TAB_ICON) };
            look.icon(ui, page.icon, pos2(row.left() + 26.0, row.center().y), page.icon_size, ink);
            let ink = if on { Color32::WHITE } else { argb(PAGE_INK) };
            let at = pos2(row.left() + 52.0, row.center().y);
            let room = row.right() - 12.0 - at.x;
            text_in(ui.painter(), at, Align2::LEFT_CENTER, tr(page.name), 15.5, Weight::Regular, ink, room);
            if ui.interact(row, ui.scope_id().with(("page", i)), Sense::click()).clicked() {
                self.tab = i;
            }
            y += 44.0 + 4.0;
        }
    }

    /// Upright: the pages as icons down the left.
    fn rail(&mut self, ui: &mut Ui, look: &mut Look, rail: Rect) {
        ui.painter().rect_filled(rail, 0, argb(TABS_FILL));
        let mut y = rail.top() + 46.0;
        for (i, page) in PAGES.iter().enumerate() {
            let cell = Rect::from_min_size(pos2(rail.left() + 8.0, y), vec2(65.0, 45.0));
            let on = self.tab == i;
            if on {
                ui.painter().rect_filled(cell, 22.5, argb(pc::ACCENT));
            }
            let ink = if on { Color32::WHITE } else { argb(TAB_ICON) };
            look.icon(ui, page.icon, cell.center(), page.icon_size, ink);
            if ui.interact(cell, ui.scope_id().with(("page", i)), Sense::click()).clicked() {
                self.tab = i;
            }
            y += 45.0 + 3.0;
        }
    }

    /// The open page's settings, in sections, spaced as the Android app spaces them.
    fn settings(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &Arc<CanvasSession>,
        area: Rect,
    ) -> Option<PreviewCardPaint> {
        let page = PAGES.get(self.tab)?;
        let mut preview_paint = None;
        // another page ends a name being typed, as it was typed
        if page.sections.iter().any(|s| matches!(s.controls.first(), Some(Control::About))) {
            // Load the correct part's complete metadata and textures before laying out its
            // controls: the reset date also determines a row's height. Ordinary tab visits
            // thereafter reuse this exact owner until a desk read or close invalidates it.
            self.about.get_or_insert_with(|| AboutShown::read(ui.ctx(), session));
        } else {
            self.renaming = None;
        }
        let column = Rect::from_min_max(pos2(area.left() + 20.0, area.top()), pos2(area.right() - 20.0, area.bottom()));
        ui.scope_builder(UiBuilder::new().max_rect(column), |ui| {
            ScrollArea::vertical()
                .id_salt(("studio page", self.tab))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let width = ui.available_width();
                    let mut above = Edge::Top;
                    for (k, section) in page.sections.iter().enumerate() {
                        // the About page is headed by the brush's name
                        let about = matches!(section.controls.first(), Some(Control::About));
                        let title = section
                            .title
                            .map(|title| tr(title).to_owned())
                            .or_else(|| about.then(|| self.name.clone()));
                        if let Some(title) = title {
                            ui.add_space(if k == 0 { 25.0 } else { gap(above, None) });
                            let (row, _) = ui.allocate_exact_size(vec2(width, 23.0), Sense::hover());
                            let at = pos2(row.left() + 8.0, row.center().y);
                            if about {
                                self.name_heading(ui, session, row);
                            } else {
                                let (ink, room) = (argb(HEADER), row.width() - 16.0);
                                text_in(ui.painter(), at, Align2::LEFT_CENTER, &title, 21.0, Weight::Bold, ink, room);
                            }
                            above = Edge::Title;
                        }
                        for control in section.controls {
                            ui.add_space(gap(above, Some(control)));
                            self.control(ui, look, session, control, width, &mut preview_paint);
                            above = Edge::Control(control);
                        }
                    }
                    // the rows plugins that are on add to Properties, each under its own label
                    if page.name == "Properties" {
                        for (label, key, choices) in self.plugin_rows.clone() {
                            ui.add_space(gap(above, None));
                            let (row, _) = ui.allocate_exact_size(vec2(width, 23.0), Sense::hover());
                            let at = pos2(row.left() + 8.0, row.center().y);
                            text(ui.painter(), at, Align2::LEFT_CENTER, &label, 21.0, Weight::Bold, argb(HEADER));
                            ui.add_space(gap(Edge::Title, Some(&PLUGIN_ROW)));
                            let options: Vec<&str> = choices.iter().map(String::as_str).collect();
                            self.choice_rows(ui, look, session, &key, &options, width);
                            above = Edge::Control(&PLUGIN_ROW);
                        }
                    }
                    ui.add_space(77.0);
                });
        });
        preview_paint
    }

    /// The About page's heading: the brush's name, clicked to change it there. Named as it is
    /// typed, so that Done with the field open keeps it; Cancel puts the old name back.
    fn name_heading(&mut self, ui: &mut Ui, session: &CanvasSession, row: Rect) {
        let left = row.left() + 8.0;
        let Some((typed, focused)) = self.renaming.as_mut() else {
            let at = pos2(left, row.center().y);
            let name = text(ui.painter(), at, Align2::LEFT_CENTER, &self.name, 21.0, Weight::Bold, argb(HEADER));
            if ui.interact(name, ui.scope_id().with("brush name"), Sense::click()).clicked() {
                self.renaming = Some((self.name.clone(), false));
            }
            return;
        };
        let field = Rect::from_min_max(pos2(left, row.top()), row.max);
        let mut output = egui::TextEdit::singleline(typed)
            .font(Weight::Bold.font(21.0))
            .text_color(argb(HEADER))
            .frame(egui::Frame::NONE)
            .margin(vec2(0.0, 0.0))
            .desired_width(field.width())
            .show(&mut ui.new_child(UiBuilder::new().max_rect(field)));
        if output.response.changed() {
            self.name = session.set_studio_name(typed.clone());
        }
        if !*focused {
            // the whole name chosen, to type over
            output.response.request_focus();
            let chars = egui::text::CCursor::new(typed.chars().count());
            let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), chars);
            output.state.cursor.set_char_range(Some(all));
            output.state.store(ui.ctx(), output.response.id);
            *focused = true;
        } else if output.response.lost_focus() {
            self.renaming = None;
        }
    }

    /// Whether `enabled_by` lets a control be used: the control it names is on that choice.
    fn enabled(&self, by: Option<(&str, i32)>) -> bool {
        by.is_none_or(|(key, choice)| self.value(key).round() as i32 == choice)
    }

    /// A choice as a list of rows, the chosen one lit with a tick: `key` set to the row's place.
    fn choice_rows(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &Arc<CanvasSession>,
        key: &str,
        options: &[&str],
        width: f32,
    ) {
        let chosen = self.value(key).round() as i32;
        let height = 44.0 * options.len() as f32 + options.len().saturating_sub(1) as f32;
        let (group, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        ui.painter().rect_filled(group, 22, argb(LIST));
        let mut y = group.top();
        for (i, label) in options.iter().enumerate() {
            if i > 0 {
                ui.painter().rect_filled(
                    Rect::from_min_size(pos2(group.left(), y), vec2(width, 1.0)),
                    0,
                    argb(LIST_LINE),
                );
                y += 1.0;
            }
            let row = Rect::from_min_size(pos2(group.left(), y), vec2(width, 44.0));
            let on = i as i32 == chosen;
            if on {
                let corner = |at: bool| if at { 22 } else { 0 };
                let corners = egui::CornerRadius {
                    nw: corner(i == 0),
                    ne: corner(i == 0),
                    sw: corner(i + 1 == options.len()),
                    se: corner(i + 1 == options.len()),
                };
                ui.painter().rect_filled(row, corners, argb(pc::ACCENT));
                look.icon(ui, &icons::MENU_TICK, pos2(row.right() - 14.0 - 17.0, row.center().y), 34.0, Color32::WHITE);
            }
            let ink = if on { Color32::WHITE } else { argb(DIM) };
            // (the tick's 34 at 14 in from the right)
            text_in(
                ui.painter(),
                pos2(row.left() + 16.0, row.center().y),
                Align2::LEFT_CENTER,
                tr(label),
                17.0,
                Weight::Regular,
                ink,
                row.width() - 16.0 - 14.0 - 34.0 - 8.0,
            );
            if ui.interact(row, ui.scope_id().with(("choice", key, i)), Sense::click()).clicked() {
                self.set(session, key, i as f32);
            }
            y += 44.0;
        }
    }

    fn control(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &Arc<CanvasSession>,
        c: &'static Control,
        width: f32,
        preview_paint: &mut Option<PreviewCardPaint>,
    ) {
        match c {
            Control::Slider(key, label, how, by) => {
                let enabled = self.enabled(*by);
                let most = if *how == Shown::Size { self.value("most_size") } else { 16.0 };
                let (row, _) = ui.allocate_exact_size(vec2(width, 55.0), Sense::hover());
                let typing = self.keypad.as_ref().is_some_and(|k| k.key == *key);
                let value = self.value(key);
                let spacing = *key == "spacing";
                let size = match *key {
                    "max_size" => Some(0),
                    "min_size" => Some(1),
                    _ => None,
                };
                let display = if spacing {
                    self.spacing_display
                } else if let Some(i) = size {
                    self.size_display.and_then(|sizes| sizes.get(i).copied())
                } else {
                    Some(value)
                };
                let hit = studio_slider(ui, row, tr(label), value, display, *how, most, enabled, key, typing, |v| {
                    if spacing || size.is_some() {
                        self.set(session, key, v);
                        if spacing {
                            self.spacing_display
                        } else {
                            size.and_then(|i| self.size_display.and_then(|sizes| sizes.get(i).copied()))
                        }
                    } else {
                        // Unchanged rendering/edit ordering for every other control.
                        display
                    }
                });
                if !spacing
                    && size.is_none()
                    && let Some(v) = hit.set
                {
                    self.set(session, key, v);
                }
                if let Some(pill) = hit.pill {
                    self.keypad = Some(Keypad::open(ui.ctx(), session, key, tr(label), *how, most, pill));
                }
            }
            Control::Toggle(key, label, by) => {
                let enabled = self.enabled(*by);
                let (row, _) = ui.allocate_exact_size(vec2(width, 47.0), Sense::hover());
                let ink = if enabled { argb(DIM) } else { argb(OFF) };
                let at = pos2(row.right() - 6.0 - 63.0, row.center().y - 14.0);
                text_in(
                    ui.painter(),
                    pos2(row.left() + 8.0, row.center().y),
                    Align2::LEFT_CENTER,
                    tr(label),
                    17.0,
                    Weight::Regular,
                    ink,
                    at.x - 12.0 - (row.left() + 8.0),
                );
                let on = self.value(key) >= 0.5;
                if enabled {
                    crate::transform::switch(ui, at, on, key);
                    let hit = Rect::from_min_size(at, vec2(63.0, 28.0));
                    let response = ui.interact(hit, ui.scope_id().with(("toggle", key)), Sense::click());
                    let response = if *key == "pressure_bleed_preserve" {
                        response.on_hover_text(tr(menrva_core::message!("Off keeps Reference bleed. On retains full-pressure coverage and soft rims in ordinary native Paint/Erase, including wet paint. Does not change Smudge, plugin brushes or separate material transport.")))
                    } else {
                        response
                    };
                    if response.clicked() {
                        self.set(session, key, if on { 0.0 } else { 1.0 });
                    }
                } else {
                    let track = Rect::from_min_size(at, vec2(63.0, 28.0));
                    ui.painter().rect_filled(track, 14, argb(SWITCH_FIXED));
                    let knob = Rect::from_min_size(at + vec2(2.0 + if on { 22.0 } else { 0.0 }, 2.0), vec2(37.0, 24.0));
                    ui.painter().rect_filled(knob, 12, argb(SWITCH_FIXED_KNOB));
                }
            }
            Control::Choice(key, options) => self.choice_rows(ui, look, session, key, options, width),
            Control::Kinds(key, options) => {
                let chosen = self.value(key).round() as i32;
                let (band, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
                let track = band.shrink2(vec2(8.0, 0.0));
                ui.painter().rect_filled(track, 17, argb(SEGMENTS));
                let n = options.len().max(1) as f32;
                let item = (track.width() - 4.0 - 11.0 * (n - 1.0)) / n;
                for (i, (icon, label)) in options.iter().enumerate() {
                    let cell =
                        Rect::from_min_size(track.min + vec2(2.0 + (item + 11.0) * i as f32, 2.0), vec2(item, 30.0));
                    let on = i as i32 == chosen;
                    if on {
                        ui.painter().rect_filled(cell, 15, argb(pc::ACCENT));
                    }
                    let ink = if on { Color32::WHITE } else { argb(DIM) };
                    // the name beside its 30 icon, 6 in from the cell's ends
                    let room = cell.width() - 12.0 - 32.0;
                    let face = (13.0, Weight::Regular, 0.0);
                    let (galley, cut) = crate::look::fitted(ui.painter(), tr(label), face, ink, room);
                    let size = galley.size();
                    let left = cell.center().x - (30.0 + 2.0 + size.x) / 2.0;
                    look.icon(ui, icon, pos2(left + 15.0, cell.center().y), 30.0, ink);
                    let at = pos2(left + 32.0, cell.center().y - size.y / 2.0);
                    crate::look::draw_layout(ui.painter(), at, galley, ink);
                    if cut {
                        crate::look::whole_in_a_tip(ui.painter(), Rect::from_min_size(at, size), tr(label));
                    }
                    if ui.interact(cell, ui.scope_id().with(("kind", key, i)), Sense::click()).clicked() {
                        self.set(session, key, i as f32);
                    }
                }
            }
            Control::Source(label, kind) => {
                let image = self.sources.get(&format!("{kind:?}")).map(|t| t.id());
                let material = matches!(kind, SourceKind::Metallic | SourceKind::Roughness);
                if self.wide {
                    // a title with an Edit button over a square of its image as wide as the rows
                    let (head, _) = ui.allocate_exact_size(vec2(width, 8.5 + 45.0), Sense::hover());
                    let at = pos2(head.left() + 8.0, head.top() + 8.5 + 9.5);
                    let edit = Rect::from_min_size(pos2(head.right() + 4.0 - 54.0, head.top() + 8.5), vec2(54.0, 45.0));
                    let room = edit.left() - 12.0 - at.x;
                    text_in(ui.painter(), at, Align2::LEFT_TOP, tr(label), 21.0, Weight::Bold, argb(HEADER), room);
                    let mut open =
                        ui.interact(edit, ui.scope_id().with(("edit source", label)), Sense::click()).clicked();
                    ui.painter().rect_filled(edit, 22.5, argb(BUTTON));
                    text_in(
                        ui.painter(),
                        edit.center(),
                        Align2::CENTER_CENTER,
                        tr("Edit"),
                        17.0,
                        Weight::Regular,
                        argb(BUTTON_INK),
                        edit.width() - 12.0,
                    );
                    ui.add_space(12.5);
                    let (square, response) = ui.allocate_exact_size(vec2(width, width), Sense::click());
                    open |= response.clicked();
                    let white = image.is_none() && material;
                    ui.painter().rect_filled(square, 22, if white { Color32::WHITE } else { argb(BUTTON) });
                    match image {
                        Some(id) => {
                            let shape = egui::epaint::RectShape::filled(square, 22, Color32::WHITE);
                            ui.painter().add(shape.with_texture(id, unit_uv()));
                        }
                        // the round tip: a white disc
                        None if !white => _ = ui.painter().circle_filled(square.center(), width * 0.35, Color32::WHITE),
                        None => {}
                    }
                    if open {
                        self.source_editor = Some(crate::source_editor::SourceEditor::new(*kind, session));
                    }
                } else {
                    let (row, response) = ui.allocate_exact_size(vec2(width, 60.0), Sense::click());
                    if response.clicked() {
                        self.source_editor = Some(crate::source_editor::SourceEditor::new(*kind, session));
                    }
                    ui.painter().rect_filled(row, 12, argb(CARD));
                    let at = pos2(row.left() + 16.0, row.center().y);
                    let picture =
                        Rect::from_min_size(pos2(row.right() - 8.0 - 44.0, row.center().y - 22.0), vec2(44.0, 44.0));
                    let room = picture.left() - 12.0 - at.x;
                    text_in(ui.painter(), at, Align2::LEFT_CENTER, tr(label), 21.0, Weight::Bold, argb(HEADER), room);
                    match image {
                        Some(id) => _ = ui.painter().image(id, picture, unit_uv(), Color32::WHITE),
                        // the round tip a white disc; a material's amount all over white
                        None if material => _ = ui.painter().rect_filled(picture, 10, Color32::WHITE),
                        None => _ = ui.painter().circle_filled(picture.center(), 22.0, Color32::WHITE),
                    }
                }
            }
            Control::Picker(key, label) => {
                let (row, _) = ui.allocate_exact_size(vec2(width, 47.0), Sense::hover());
                let mode = blend_name(key, self.value(key));
                let at = pos2(row.right() - 8.0, row.center().y);
                let shown =
                    text(ui.painter(), at, Align2::RIGHT_CENTER, &mode, 17.0, Weight::Regular, argb(pc::ACCENT));
                text_in(
                    ui.painter(),
                    pos2(row.left() + 8.0, row.center().y),
                    Align2::LEFT_CENTER,
                    tr(label),
                    17.0,
                    Weight::Regular,
                    argb(DIM),
                    shown.left() - 12.0 - (row.left() + 8.0),
                );
                if ui.interact(shown.expand(6.0), ui.scope_id().with(("blend", key)), Sense::click()).clicked() {
                    self.blend_list = Some((key, row.center().y, true));
                }
            }
            Control::Disclosure(label, inside) => {
                let open = self.open_cards.contains(label);
                let inner_height = if open {
                    let mut h = 12.0 + 8.0;
                    let mut above: Option<&Control> = None;
                    for c in inside.iter() {
                        if let Some(a) = above {
                            h += gap(Edge::Control(a), Some(c));
                        }
                        h += self.control_height(c, width - 16.0);
                        above = Some(c);
                    }
                    h
                } else {
                    0.0
                };
                let (card, _) = ui.allocate_exact_size(vec2(width, 60.0 + inner_height), Sense::hover());
                ui.painter().rect_filled(card, 20, argb(MATERIAL));
                let head = Rect::from_min_size(card.min, vec2(width, 60.0));
                let at = pos2(head.left() + 16.0, head.center().y);
                let disc = pos2(head.right() - 16.0 - 15.0, head.center().y);
                let (ink, room) = (argb(MATERIAL_INK), disc.x - 15.0 - 12.0 - at.x);
                text_in(ui.painter(), at, Align2::LEFT_CENTER, tr(label), 17.0, Weight::SemiBold, ink, room);
                ui.painter().circle_filled(disc, 15.0, argb(BACK));
                let chevron = if open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT };
                look.icon(ui, chevron, disc, 16.0, Color32::WHITE);
                if ui.interact(head, ui.scope_id().with(("card", label)), Sense::click()).clicked() {
                    if open {
                        self.open_cards.remove(label);
                    } else {
                        self.open_cards.insert(label);
                    }
                }
                if open {
                    let inner = Rect::from_min_max(
                        pos2(card.left() + 8.0, head.bottom() + 12.0),
                        pos2(card.right() - 8.0, card.bottom() - 8.0),
                    );
                    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        let mut above: Option<&Control> = None;
                        for c in inside.iter() {
                            if let Some(a) = above {
                                ui.add_space(gap(Edge::Control(a), Some(c)));
                            }
                            self.control(ui, look, session, c, inner.width(), preview_paint);
                            above = Some(c);
                        }
                    });
                }
            }
            Control::StrokeLab => {
                let (row, hit) = ui.allocate_exact_size(vec2(width, 46.0), Sense::click());
                ui.painter().rect_filled(row, 12, argb(BUTTON));
                text_in(
                    ui.painter(),
                    row.center(),
                    Align2::CENTER_CENTER,
                    tr("Stroke Conformance Lab"),
                    16.0,
                    Weight::Regular,
                    argb(BUTTON_INK),
                    row.width() - 12.0,
                );
                if hit.clicked() {
                    self.stroke_lab.open();
                }
            }
            Control::PreviewCard => {
                let (card, _) = ui.allocate_exact_size(vec2(width, width * 91.5 / 278.5), Sense::hover());
                ui.painter().rect_filled(card, 12, argb(PREVIEW_FILL));
                *preview_paint = Some(PreviewCardPaint {
                    painter: ui.painter().clone(),
                    image: ui.painter().add(egui::Shape::Noop),
                    card,
                });
                ui.painter().rect_stroke(card, 12, Stroke::new(1.0, argb(PREVIEW_EDGE)), egui::StrokeKind::Inside);
                let galley = crate::look::layout_no_wrap(
                    ui.painter(),
                    self.name.clone(),
                    Weight::Bold.font(20.0),
                    argb(PREVIEW_NAME),
                );
                let patch = Rect::from_min_size(card.min + vec2(15.5, 14.5), vec2(galley.size().x + 34.0, 37.0));
                ui.painter().rect_filled(patch, 10, argb(PREVIEW_FILL));
                crate::look::draw_layout(
                    ui.painter(),
                    pos2(patch.left() + 17.0, patch.center().y - galley.size().y / 2.0),
                    galley,
                    argb(PREVIEW_NAME),
                );
            }
            Control::TaperBar(start, end, link) => {
                let (bar, _) = ui.allocate_exact_size(vec2(width, 72.0), Sense::hover());
                // linked, the two ends move together
                let linked = self.value(link) >= 0.5;
                let (s0, e0) = (self.value(start), self.value(end));
                if let Some((at_start, v)) = taper_bar(ui, bar, s0, e0, start) {
                    let (key, other) = if at_start { (start, end) } else { (end, start) };
                    if linked {
                        // One real linked gesture sets the two endpoints in one native desk
                        // admission, then asks for one preview/pad update of that whole pair.
                        self.values.insert((*key).to_owned(), v);
                        self.values.insert((*other).to_owned(), v);
                        if session.set_studio_linked_taper_changed(key, v) {
                            self.changed(session);
                        }
                    } else {
                        self.set(session, key, v);
                    }
                }
                ui.add_space(4.5);
                if let Some(link) = LINK_TIPS.get(usize::from(*start == "touch_taper_start")) {
                    self.control(ui, look, session, link, width, preview_paint);
                }
            }
            Control::PressureCurve => {
                let (band, _) = ui.allocate_exact_size(vec2(width, width - 16.0), Sense::hover());
                let square = band.shrink2(vec2(8.0, 0.0));
                let mut curve = std::mem::take(&mut self.curve_points);
                if self.curve.show(ui, square, &mut curve, &crate::curve::STUDIO, "studio") {
                    session.set_studio_curve(curve.iter().flatten().copied().collect());
                    self.mark_previews(Instant::now() + PREVIEW_DELAY);
                    self.sync_pad(session);
                }
                self.curve_points = curve;
            }
            Control::TiltAngle => {
                let (band, _) = ui.allocate_exact_size(vec2(width, (width - 10.0) * 221.0 / 271.5), Sense::hover());
                if let Some(v) =
                    tilt_angle(ui, band.shrink2(vec2(5.0, 0.0)), self.value("tilt_angle"), &DARK_TILT, true)
                {
                    self.set(session, "tilt_angle", v);
                }
            }
            Control::Roundness => {
                let (graph, _) = ui.allocate_exact_size(vec2(width, width * 231.5 / 283.0), Sense::hover());
                let (round, angle) = (self.value("roundness"), self.value("shape_angle"));
                match roundness_graph(ui, graph, round, angle) {
                    Some(Turned::Round(v)) => self.set(session, "roundness", v),
                    Some(Turned::Angle(v)) => self.set(session, "shape_angle", v),
                    None => {}
                }
            }
            Control::About => self.about_view(ui, look, session, width),
        }
    }

    /// The drawing pad with its buttons: Drawing Pad (its menu), Cancel and Done, and a plugin's
    /// Randomise where `randomises`. Returns whether Done (true) or Cancel (false) was tapped.
    fn pad_view(&mut self, ui: &mut Ui, look: &mut Look, area: Rect, randomises: bool) -> Option<bool> {
        self.pad_rect = Some(area);
        ui.painter().rect_filled(area, 0, argb(BACK));
        if let Some(id) = self.pad_texture {
            ui.painter().image(id, area, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        // the pad's first frame drawn: its sample scribble
        if !self.pad_ready
            && let Some(pad) = &self.pad
            && self.pad_texture.is_some()
            && pad.info().frames > 0
        {
            let sphere = PAGES.get(self.tab).is_some_and(|p| p.name == "Materials");
            pad.show_sphere(sphere || self.sphere == Some(true));
            pad.draw_sample_scribble();
            self.pad_ready = true;
            self.sphere = None;
        }
        let response = ui.interact(area, ui.scope_id().with("pad"), Sense::click_and_drag());
        self.pad_input(ui, &response, area);
        // Drawing Pad
        let galley = crate::look::layout_no_wrap(
            ui.painter(),
            tr("Drawing Pad").to_owned(),
            Weight::SemiBold.font(16.0),
            argb(BUTTON_INK),
        );
        let button =
            Rect::from_min_size(area.min + vec2(21.0, 21.0), vec2(9.0 + 26.0 + 6.0 + galley.size().x + 13.0, 43.0));
        ui.painter().rect_filled(button, 21.5, argb(BUTTON));
        ui.painter().rect_stroke(button, 21.5, Stroke::new(1.0, argb(BUTTON_EDGE)), egui::StrokeKind::Inside);
        look.icon(ui, &icons::STUDIO_PAD, pos2(button.left() + 9.0 + 13.0, button.center().y), 26.0, argb(BUTTON_INK));
        crate::look::draw_layout(
            ui.painter(),
            pos2(button.left() + 41.0, button.center().y - galley.size().y / 2.0),
            galley,
            argb(BUTTON_INK),
        );
        if ui.interact(button, ui.scope_id().with("pad menu"), Sense::click()).clicked() {
            self.pad_menu = !self.pad_menu;
            self.pad_menu_frame = ui.ctx().cumulative_frame_nr();
        }
        // Cancel and Done at the top right
        let done = Rect::from_min_size(pos2(area.right() - 20.0 - 44.0, area.top() + 20.0), vec2(44.0, 44.0));
        let cancel = Rect::from_min_size(pos2(done.left() - 13.0 - 73.0, done.top()), vec2(73.0, 43.0));
        ui.painter().rect_filled(cancel, 21.5, argb(BUTTON));
        ui.painter().rect_stroke(cancel, 21.5, Stroke::new(1.0, argb(BUTTON_EDGE)), egui::StrokeKind::Inside);
        text_in(
            ui.painter(),
            cancel.center(),
            Align2::CENTER_CENTER,
            tr("Cancel"),
            17.0,
            Weight::Regular,
            argb(BUTTON_INK),
            cancel.width() - 16.0,
        );
        // a plugin's: the brush set at random
        if randomises {
            let galley = crate::look::layout_no_wrap(
                ui.painter(),
                tr("Randomize").to_owned(),
                Weight::Regular.font(17.0),
                argb(BUTTON_INK),
            );
            let width = galley.size().x + 32.0;
            let button = Rect::from_min_size(pos2(cancel.left() - 13.0 - width, cancel.top()), vec2(width, 43.0));
            ui.painter().rect_filled(button, 21.5, argb(BUTTON));
            ui.painter().rect_stroke(button, 21.5, Stroke::new(1.0, argb(BUTTON_EDGE)), egui::StrokeKind::Inside);
            crate::look::draw_layout(ui.painter(), button.center() - galley.size() / 2.0, galley, argb(BUTTON_INK));
            if ui.interact(button, ui.scope_id().with("randomise"), Sense::click()).clicked() {
                self.randomise_tapped = true;
            }
        }
        ui.painter().circle_filled(done.center(), 22.0, argb(DONE));
        look.icon(ui, &icons::DONE_TICK, done.center(), 40.0, Color32::WHITE);
        if ui.interact(cancel, ui.scope_id().with("cancel"), Sense::click()).clicked() {
            return Some(false);
        }
        if ui.interact(done, ui.scope_id().with("done"), Sense::click()).clicked() {
            return Some(true);
        }
        None
    }

    /// A drag on the pad paints on it (the first stroke of one's own taking the sample
    /// scribble's place).
    fn pad_input(&mut self, ui: &Ui, response: &egui::Response, area: Rect) {
        let Some(pad) = &self.pad else { return };
        let ppp = ui.ctx().pixels_per_point();
        let ms = self.started.map_or(0.0, |s| s.elapsed().as_secs_f64() * 1000.0);
        // a pen paints on the pad as on the canvas: its pressure, lean, roll and eraser end (a
        // pen's touches carry a force; under X11 a tablet's pen moves the mouse pointer), and every
        // one of its moves, not only where it is once a frame (a brush that turns with the pen
        // would turn in steps)
        let mut moves = Vec::new();
        ui.input(|i| {
            for event in &i.events {
                // (a pen landing may come without a force: its own pressure is taken)
                if let egui::Event::Touch { id, force, phase, pos, .. } = event
                    && matches!(phase, egui::TouchPhase::Start | egui::TouchPhase::Move)
                    && crate::pen::is_pen(id.0) != Some(false)
                    && let Some(force) = force.or_else(|| crate::pen::pressure(id.0))
                {
                    self.pad_pen = Some((id.0, force));
                    moves.push((*pos, force));
                }
            }
        });
        let pen = self.pad_pen.or_else(|| crate::pen::mouse_pen().map(|m| (MOUSE_POINTER, m.pressure)));
        let sample = |p: Pos2, pressure: Option<f32>| {
            let local = (p - area.min) * ppp;
            let (pressure, (tilt, orientation), roll) = pen.map_or((1.0, (0.0, 0.0), 0.0), |(id, given)| {
                let lean = crate::pen::lean(id).unwrap_or((0.0, 0.0));
                (pressure.unwrap_or(given), lean, crate::pen::roll(id).unwrap_or(0.0))
            });
            PenSample { x: local.x, y: local.y, pressure, tilt, orientation, time_ms: ms, roll }
        };
        let kind = match pen {
            Some((MOUSE_POINTER, _)) if crate::pen::mouse_pen().is_some_and(|m| m.eraser) => PointerKind::StylusEraser,
            Some((id, _)) if id != MOUSE_POINTER && crate::pen::eraser_end(id) => PointerKind::StylusEraser,
            Some(_) => PointerKind::Stylus,
            None => PointerKind::Mouse,
        };
        let Some(p) = response.interact_pointer_pos() else { return };
        if response.drag_started() {
            self.pad_menu = false;
            pad.begin_own_stroke();
            if let Some((id, _)) = pen {
                pad.set_pen_tilt_known(crate::pen::lean(id).is_some());
            }
            pad.stroke_begin(kind, vec![sample(p, None)]);
            self.pad_stroke = true;
        } else if self.pad_stroke && response.dragged() {
            let samples: Vec<PenSample> = if moves.is_empty() {
                vec![sample(p, None)]
            } else {
                moves.iter().map(|&(at, force)| sample(at, Some(force))).collect()
            };
            pad.stroke_add(samples);
        }
        if self.pad_stroke && response.drag_stopped() {
            pad.stroke_end(vec![sample(p, None)]);
            self.pad_stroke = false;
        }
        if !self.pad_stroke {
            self.pad_pen = None;
        }
        if self.pad_stroke {
            ui.ctx().request_repaint();
        }
    }

    /// The pad's menu: the pad's colour, clearing it, and resetting the brush.
    fn pad_menu(&mut self, ctx: &egui::Context, session: &Arc<CanvasSession>, prefs: &mut crate::prefs::Prefs) {
        let screen = ctx.content_rect();
        // under the Drawing Pad button, centred on it but kept 14 in from the screen's sides
        let centre = self.pad_rect.map_or(screen.left(), |r| r.left() + 21.0 + 70.0);
        let left = (centre - 160.0).clamp(screen.left() + 14.0, (screen.right() - 334.0).max(screen.left() + 14.0));
        let height = 17.0 + 27.0 + 18.0 + 20.0 + 28.0 + 18.0 + 37.0 + 18.0 + 91.0 + 10.0 + 83.0 + 10.0;
        let menu = Rect::from_min_size(pos2(left, screen.top() + 79.0), vec2(320.0, height));
        let ink = argb(0xFF393939);
        egui::Area::new(Id::unique("pad menu")).fixed_pos(menu.min).order(Order::Tooltip).show(ctx, |ui| {
            ui.allocate_rect(menu, Sense::click());
            ui.painter().rect_filled(menu, 26, argb(0xFFC1C1C1));
            let (left, right) = (menu.left() + 10.0, menu.right() - 10.0);
            let mut y = menu.top() + 17.0;
            text(ui.painter(), pos2(left + 12.0, y), Align2::LEFT_TOP, tr("Settings"), 22.0, Weight::Bold, ink);
            y += 27.0 + 18.0;
            // the preview's size: a thin slider, jumping to the press
            let size = self.value("preview_size");
            text(
                ui.painter(),
                pos2(left + 10.0, y + 10.0),
                Align2::LEFT_CENTER,
                tr("Preview size"),
                16.0,
                Weight::Regular,
                ink,
            );
            let shown = format!("{}%", (size * 100.0).round() as i32);
            text(ui.painter(), pos2(right - 10.0, y + 10.0), Align2::RIGHT_CENTER, &shown, 16.0, Weight::Regular, ink);
            y += 20.0;
            let bar = Rect::from_min_max(pos2(left + 10.0, y), pos2(right - 10.0, y + 28.0));
            let (cy, x) = (bar.center().y, bar.left() + bar.width() * size.clamp(0.0, 1.0));
            ui.painter()
                .line_segment([pos2(bar.left(), cy), pos2(bar.right(), cy)], Stroke::new(3.0, argb(0xFFA9A9A9)));
            ui.painter().line_segment([pos2(bar.left(), cy), pos2(x, cy)], Stroke::new(3.0, argb(pc::ACCENT)));
            let kx = crate::panel::within(x, bar.left() + 14.0, bar.right() - 14.0);
            let knob = Rect::from_center_size(pos2(kx, cy), vec2(28.0, 17.0));
            ui.painter().rect_filled(knob.translate(vec2(0.0, 1.0)), 8.5, Color32::from_black_alpha(0x33));
            ui.painter().rect_filled(knob, 8.5, Color32::WHITE);
            let response = ui.interact(bar, ui.scope_id().with("preview size"), Sense::click_and_drag());
            if (response.is_pointer_button_down_on() || response.clicked())
                && let Some(p) = response.interact_pointer_pos()
            {
                self.set(session, "preview_size", ((p.x - bar.left()) / bar.width()).clamp(0.0, 1.0));
            }
            y = bar.bottom() + 18.0;
            // the pad's colours
            let step = (right - left - 37.0) / (PAD_COLOURS.len() - 1) as f32;
            for (i, c) in PAD_COLOURS.iter().enumerate() {
                let centre = pos2(left + 18.5 + step * i as f32, y + 18.5);
                if self.pad_colour == i {
                    ui.painter().circle_filled(centre, 18.5, argb(0xFFEBEBEB));
                }
                ui.painter().circle_filled(centre, 9.5, argb(0xFF000000 | c));
                let hit = Rect::from_center_size(centre, vec2(37.0, 37.0));
                if ui.interact(hit, ui.scope_id().with(("pad colour", i)), Sense::click()).clicked() {
                    self.pad_colour = i;
                    self.sync_pad(session);
                }
            }
            y += 37.0 + 18.0;
            // Stylus, and the 3D preview
            let group = Rect::from_min_max(pos2(left, y), pos2(right, y + 91.0));
            ui.painter().rect_filled(group, 16, argb(0xFFD3D3D3));
            let line = Rect::from_min_size(pos2(group.left(), group.top() + 45.0), vec2(group.width(), 1.0));
            ui.painter().rect_filled(line, 0, argb(0xFFBDBDBD));
            let at = pos2(group.left() + 16.0, group.top() + 22.5);
            text(ui.painter(), at, Align2::LEFT_CENTER, tr("Stylus"), 17.0, Weight::Regular, ink);
            let row = Rect::from_min_max(pos2(group.left(), line.bottom()), group.max);
            text(
                ui.painter(),
                pos2(row.left() + 16.0, row.center().y),
                Align2::LEFT_CENTER,
                tr("3D preview"),
                17.0,
                Weight::Regular,
                ink,
            );
            crate::transform::switch(
                ui,
                pos2(row.right() - 8.0 - 63.0, row.center().y - 14.0),
                prefs.pad_3d,
                "3d preview",
            );
            if ui.interact(row, ui.scope_id().with("3d preview"), Sense::click()).clicked() {
                prefs.pad_3d = !prefs.pad_3d;
                prefs.keep();
            }
            y = group.bottom() + 10.0;
            // Clear, and Reset all
            let group = Rect::from_min_max(pos2(left, y), pos2(right, y + 83.0));
            ui.painter().rect_filled(group, 16, argb(0xFFD3D3D3));
            let line = Rect::from_min_size(pos2(group.left(), group.top() + 41.0), vec2(group.width(), 1.0));
            ui.painter().rect_filled(line, 0, argb(0xFFBDBDBD));
            for (k, label) in [tr("Clear drawing pad"), tr("Reset all brush settings")].into_iter().enumerate() {
                let row =
                    Rect::from_min_size(pos2(group.left(), group.top() + 42.0 * k as f32), vec2(group.width(), 41.0));
                text(
                    ui.painter(),
                    pos2(row.left() + 16.0, row.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    17.0,
                    Weight::Regular,
                    ink,
                );
                if ui.interact(row, ui.scope_id().with(("pad row", k)), Sense::click()).clicked() {
                    if k == 0 {
                        if let Some(pad) = &self.pad {
                            pad.forget_strokes();
                            pad.clear_layer();
                        }
                    } else {
                        session.studio_reset();
                        self.read(ctx, session);
                        self.sync_pad(session);
                    }
                    self.pad_menu = false;
                }
            }
        });
        let pressed_elsewhere =
            ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !menu.contains(p)));
        if pressed_elsewhere && ctx.cumulative_frame_nr() != self.pad_menu_frame {
            self.pad_menu = false;
        }
    }

    /// The brush's About page: a card with its maker's picture, name and signature, then making a
    /// new reset point and resetting to it, with when it was made.
    fn about_view(&mut self, ui: &mut Ui, look: &mut Look, _session: &Arc<CanvasSession>, width: f32) {
        let Some(about) = &self.about else { return };
        let (card, _) = ui.allocate_exact_size(vec2(width, 295.0), Sense::hover());
        ui.painter().rect_filled(card, 20, argb(ABOUT_CARD));
        let face = pos2(card.center().x, card.top() + 30.0 + 48.0);
        ui.painter().circle_filled(face, 48.0, argb(ABOUT_FACE));
        match &about.picture {
            Some(t) => circle_image(ui, t.id(), face, 48.0),
            None => look.icon(ui, &icons::BRUSH, face, 56.0, argb(DIM)),
        }
        let author = if about.author.trim().is_empty() { tr("Menrva") } else { about.author.trim() };
        let name = menrva_core::trf("Made by {0}", &[("0", &author)]);
        let at = pos2(card.center().x, face.y + 48.0 + 21.0 + 12.0);
        let room = card.width() - 32.0;
        text_in(ui.painter(), at, Align2::CENTER_CENTER, &name, 20.0, Weight::Regular, argb(ABOUT_NAME), room);
        // the signature in grey, whatever its own colour
        if let Some(t) = &about.signature {
            let room = Rect::from_center_size(pos2(card.center().x, at.y + 12.0 + 25.0 + 32.0), vec2(300.0, 64.0));
            let [w, h] = t.size().map(|v| v.max(1) as f32);
            let k = (room.width() / w).min(room.height() / h);
            let shown = Rect::from_center_size(room.center(), vec2(w * k, h * k));
            ui.painter().image(t.id(), shown, unit_uv(), argb(ABOUT_SIGNATURE));
        }
        let made = about.reset_made;
        ui.add_space(25.0);
        let (row, response) = ui.allocate_exact_size(vec2(width, 44.0), Sense::click());
        ui.painter().rect_filled(row, 22, argb(ABOUT_CARD));
        let at = pos2(row.left() + 15.0, row.center().y);
        text_in(
            ui.painter(),
            at,
            Align2::LEFT_CENTER,
            tr("Create new reset point"),
            17.0,
            Weight::Regular,
            argb(ABOUT_ROW_INK),
            row.width() - 30.0,
        );
        let new_point = response.clicked();
        ui.add_space(11.0);
        let (row, response) =
            ui.allocate_exact_size(vec2(width, if made.is_some() { 69.0 } else { 44.0 }), Sense::click());
        ui.painter().rect_filled(row, 22, argb(ABOUT_CARD));
        if let Some(when) = made {
            let at = pos2(row.left() + 15.0, row.center().y - 10.5);
            let (ink, room) = (argb(ABOUT_ROW_INK), row.width() - 30.0);
            text_in(ui.painter(), at, Align2::LEFT_CENTER, tr("Reset brush"), 17.0, Weight::Regular, ink, room);
            let tick = pos2(row.left() + 15.0 + 8.5, row.center().y + 13.0);
            ui.painter().circle_filled(tick, 8.5, argb(pc::ACCENT));
            look.icon(ui, &icons::MENU_TICK, tick, 20.0, Color32::WHITE);
            // the short date and time with a comma between
            let day = {
                use chrono::TimeZone;
                chrono::Local
                    .timestamp_opt(when, 0)
                    .single()
                    .map_or_else(String::new, |t| t.format("%-m/%-d/%y, %-I:%M %p").to_string())
            };
            let at = pos2(tick.x + 8.5 + 6.0, tick.y);
            text_in(
                ui.painter(),
                at,
                Align2::LEFT_CENTER,
                &menrva_core::trf("Last reset point: {0}", &[("0", &day)]),
                13.0,
                Weight::Regular,
                argb(ABOUT_ROW_INK),
                row.right() - 15.0 - at.x,
            );
        } else {
            let at = pos2(row.left() + 15.0, row.center().y);
            let (ink, room) = (argb(ABOUT_ROW_INK), row.width() - 30.0);
            text_in(ui.painter(), at, Align2::LEFT_CENTER, tr("Reset brush"), 17.0, Weight::Regular, ink, room);
        }
        let reset = response.clicked();
        // each asks first: neither can be undone
        let asking = |title: &str, message: &str, action: &str, destructive: bool| crate::alert::Asking {
            title: title.into(),
            message: message.into(),
            action: action.into(),
            icon: None,
            destructive,
            extra: None,
            first: None,
            alone: false,
        };
        if new_point {
            self.reset_asked = Some(true);
            self.reset_alert.ask(asking(
                tr("New reset point?"),
                tr("Resetting the brush will bring it back to how it is now. It can't be undone."),
                tr("Make"),
                false,
            ));
        }
        if reset {
            self.reset_asked = Some(false);
            self.reset_alert.ask(asking(
                tr("Reset this brush?"),
                tr("It goes back to its last reset point, or to how it came. It can't be undone."),
                tr("Reset"),
                true,
            ));
        }
    }
}

impl Studio {
    /// How tall a control is, `width` wide (for a card's height before it is drawn).
    fn control_height(&self, c: &Control, width: f32) -> f32 {
        if let (Control::Source(..), true) = (c, self.wide) {
            return 8.5 + 45.0 + 12.5 + width;
        }
        if let Control::About = c {
            let made = self.about.as_ref().is_some_and(|a| a.reset_made.is_some());
            return 295.0 + 25.0 + 44.0 + 11.0 + if made { 69.0 } else { 44.0 };
        }
        control_height(c, width)
    }
}

/// How tall a control is, `width` wide (for a card's height before it is drawn).
fn control_height(c: &Control, width: f32) -> f32 {
    match c {
        Control::Slider(..) => 55.0,
        Control::Toggle(..) | Control::Picker(..) => 47.0,
        Control::Choice(_, options) => 44.0 * options.len() as f32 + options.len().saturating_sub(1) as f32,
        Control::Kinds(..) => 34.0,
        Control::Source(..) => 60.0,
        Control::TaperBar(..) => 72.0 + 4.5 + 47.0,
        Control::PressureCurve => width - 16.0,
        Control::TiltAngle => (width - 10.0) * 221.0 / 271.5,
        Control::Roundness => width * 231.5 / 283.0,
        Control::Disclosure(..) => 60.0,
        Control::PreviewCard => width * 91.5 / 278.5,
        Control::StrokeLab => 46.0,
        Control::About => 300.0,
    }
}

/// The brush's sample stroke for the Preview page's card, drawn on a thread of its own: the
/// interface never waits on it (a plugin's brush engine may take seconds over a brush's first).
fn brush_preview(session: &Arc<CanvasSession>, generation: u64) -> Option<CombinedPreviewJob> {
    brush_preview_observed(session, generation, |_, _| {})
}

fn brush_preview_observed(
    session: &Arc<CanvasSession>,
    generation: u64,
    mut observe: impl FnMut(CombinedPreviewPoint, Option<&menrva_core::ThumbnailImage>) + Send + 'static,
) -> Option<CombinedPreviewJob> {
    let (done, result) = std::sync::mpsc::channel();
    let session = Arc::clone(session);
    let cancelled = Arc::new(AtomicBool::new(false));
    let worker_cancelled = Arc::clone(&cancelled);
    let thread = std::thread::Builder::new().name("studio preview".into());
    let started = thread.spawn(move || {
        // The open studio brush's exact current settings, not the library's potentially
        // imported/cached thumbnail or a brush selected after this worker was launched.
        observe(CombinedPreviewPoint::BeforeNative, None);
        let native = session.studio_preview_cancellable(1060, 324, &worker_cancelled);
        observe(CombinedPreviewPoint::AfterNative, native.as_ref());
        let retired = || worker_cancelled.load(Ordering::SeqCst);
        let image = native
            .filter(|_| !retired())
            .map(|t| egui::ColorImage::from_rgba_premultiplied([t.width as usize, t.height as usize], &t.rgba));
        let _ = done.send(image.filter(|_| !retired()));
    });
    started.ok().map(|_| CombinedPreviewJob { generation, cancelled, result })
}

fn part_previews(session: &Arc<CanvasSession>, generation: u64) -> Option<PartPreviewJob> {
    part_previews_observed(session, generation, |_, _| {})
}

/// Each component still uses the actual native full-resolution renderer and its
/// serialized turn. The observer is a no-op outside the deterministic native test.
fn part_previews_observed(
    session: &Arc<CanvasSession>,
    generation: u64,
    mut after_part: impl FnMut(bool, Option<&menrva_core::ThumbnailImage>) + Send + 'static,
) -> Option<PartPreviewJob> {
    let (done, result) = std::sync::mpsc::channel();
    let session = Arc::clone(session);
    let cancelled = Arc::new(AtomicBool::new(false));
    let worker_cancelled = Arc::clone(&cancelled);
    std::thread::Builder::new()
        .name("studio parts preview".into())
        .spawn(move || {
            let retired = || worker_cancelled.load(Ordering::SeqCst);
            let mut render = |second| {
                if retired() {
                    return None;
                }
                let native = session.studio_part_preview_cancellable(second, 680, 222, &worker_cancelled);
                after_part(second, native.as_ref());
                if retired() {
                    return None;
                }
                native
            };
            // A failed component makes its partner unusable as the current revision.
            // Do not start a second sample after a failed primary, or convert either
            // successful image until there is a complete, still-current pair.
            let complete = (|| Some([render(false)?, render(true)?]))();
            let images = complete.filter(|_| !retired()).map(|native| {
                native
                    .map(|t| egui::ColorImage::from_rgba_premultiplied([t.width as usize, t.height as usize], &t.rgba))
            });
            let _ = done.send(images.filter(|_| !retired()));
        })
        .ok()
        .map(|_| PartPreviewJob { generation, cancelled, result })
}

/// A blend mode's name, as the picker shows it (a file may give the grain a layer mode its list
/// leaves out).
fn blend_name(key: &str, value: f32) -> String {
    let modes = if key == "grain_blend" { menrva_core::grain_blend_modes() } else { menrva_core::brush_blend_modes() };
    let n = value.round() as u32;
    modes
        .into_iter()
        .chain(menrva_core::blend_modes())
        .find(|m| m.id == n)
        .map_or_else(|| tr("Normal").to_owned(), |m| m.label)
}

/// A studio slider in `row` (55 tall): its name and value (in a pill) on top, the bar under them;
/// dragged, the knob follows the drag as far as it travels. Returns the value set, while held.
#[allow(clippy::too_many_arguments)]
fn studio_slider(
    ui: &Ui,
    row: Rect,
    label: &str,
    value: f32,
    display: Option<f32>,
    how: Shown,
    most: f32,
    enabled: bool,
    id: &str,
    typing: bool,
    confirmed: impl FnOnce(f32) -> Option<f32>,
) -> SliderHit {
    let both = matches!(how, Shown::Both | Shown::Follow | Shown::Grade);
    let line = Rect::from_min_size(pos2(row.left() + 10.0, row.top() + 2.0), vec2(row.width() - 13.5, 28.0));
    let ink_for = |enabled| {
        if typing {
            Color32::WHITE
        } else if enabled {
            argb(LABEL)
        } else {
            argb(VALUE_OFF)
        }
    };
    let layout = |v: Option<f32>| {
        let shown = v.map_or_else(|| "—".to_owned(), |v| shown_value(v, how, most));
        let galley = crate::look::layout_no_wrap(
            ui.painter(),
            shown,
            Weight::Regular.font(16.0),
            ink_for(enabled && v.is_some()),
        );
        let pill_w = (galley.size().x + 26.0).max(73.0);
        let pill = Rect::from_min_size(pos2(line.right() - pill_w, line.top()), vec2(pill_w, 28.0));
        (galley, pill)
    };
    // Register the pill against the value actually displayed before this input, and
    // register it before the expanded drag bar, in exactly the previous order.
    let (galley, hit_pill) = layout(display);
    let active = enabled && display.is_some();
    let tapped = active && ui.interact(hit_pill, ui.scope_id().with(("pill", id)), Sense::click()).clicked();
    let bar = Rect::from_min_max(
        pos2(row.left() + 10.0, row.top() + 2.0 + 28.0 + 3.5),
        pos2(row.right() - 10.5, row.top() + 2.0 + 28.0 + 23.5),
    );
    let set = if active {
        let response =
            ui.interact(bar.expand2(vec2(0.0, 6.0)), ui.scope_id().with(("studio slider", id)), Sense::drag());
        let dx = response.drag_delta().x;
        if response.dragged() && dx != 0.0 {
            // Exactly the same relative drag request, without using its rounded label
            // or the engine's inverse-converted display value as the drag origin.
            let span = if both { 2.0 } else { 1.0 };
            let travel = (bar.width() - 2.0 * KNOB_INSET).max(1.0);
            Some((value + dx / travel * span).clamp(if both { -1.0 } else { 0.0 }, 1.0))
        } else {
            None
        }
    } else {
        None
    };
    // Spacing or Size's edit has now returned an actual active-view receipt. Other
    // sliders return their original display and edit after drawing as before.
    let shown = set.map_or(display, confirmed);
    let (galley, pill) =
        if shown.map(f32::to_bits) == display.map(f32::to_bits) { (galley, hit_pill) } else { layout(shown) };
    let enabled = enabled && shown.is_some();
    let ink = ink_for(enabled);
    let fill = if typing {
        argb(pc::ACCENT)
    } else if enabled {
        argb(PILL)
    } else {
        argb(PILL_OFF)
    };
    ui.painter().rect_filled(pill, 14, fill);
    crate::look::draw_layout(ui.painter(), pill.center() - galley.size() / 2.0, galley, ink);
    let room = pill.left() - 12.0 - line.left();
    let at = pos2(line.left(), line.center().y);
    text_in(ui.painter(), at, Align2::LEFT_CENTER, label, 17.0, Weight::Regular, argb(LABEL), room);
    let y = bar.center().y;
    if both {
        let mid = bar.center().x;
        ui.painter().line_segment([pos2(mid, y - 10.0), pos2(mid, y + 10.0)], Stroke::new(1.0, argb(TRACK)));
    }
    ui.painter().line_segment([pos2(bar.left(), y), pos2(bar.right(), y)], Stroke::new(3.0, argb(TRACK)));
    // Missing owner is no longer a speculative or stale knob/pill value.
    if let Some(value) = shown {
        let t = (if both { (value + 1.0) / 2.0 } else { value }).clamp(0.0, 1.0);
        let x = bar.left() + KNOB_INSET + (bar.width() - 2.0 * KNOB_INSET) * t;
        if enabled {
            let from = if both { bar.center().x } else { bar.left() };
            ui.painter().line_segment([pos2(from, y), pos2(x, y)], Stroke::new(3.0, argb(pc::ACCENT)));
        }
        let knob = Rect::from_center_size(pos2(x, y), vec2(16.0, 10.0));
        ui.painter().rect_filled(knob, 5, if enabled { Color32::WHITE } else { argb(KNOB_OFF) });
    }
    SliderHit { set, pill: (tapped && shown.is_some()).then_some(hit_pill) }
}

/// What a slider did: the value set (while held), and its pill tapped (where it is).
struct SliderHit {
    set: Option<f32>,
    pill: Option<Rect>,
}

/// The taper bars' switch linking their ends.
static LINK_TIPS: [Control; 2] = [
    Control::Toggle("pen_taper_link", menrva_core::message!("Link tip sizes"), None),
    Control::Toggle("touch_taper_link", menrva_core::message!("Link tip sizes"), None),
];

/// How far in from the row's ends the taper handles stop: where the sliders' knobs do.
const TAPER_TRAVEL: f32 = 15.0;
const TAPER_BOX: Themed = Themed(0xFF212121, 0xFFEBEBEB);
const TAPER_BAR: Themed = Themed(0xFF363636, 0xFFDCDCDC);
const TILT_BOX: Themed = Themed(0xFF1B1B1B, 0xFFFFFFFF);
const TILT_LABEL: Themed = Themed(0xFF8E8E8E, 0xFF808080);

/// How the tilt angle's graph is coloured: its box (rounded, or square in a keypad), the quarter
/// disc, the arc, the line, the angle's label, and its handle's middle while the tilt is off.
struct TiltLook {
    box_fill: u32,
    rounded: bool,
    quarter: u32,
    arc: u32,
    line: u32,
    label: u32,
    off: u32,
}

const DARK_TILT: TiltLook = TiltLook {
    box_fill: 0xFF1B1B1B,
    rounded: true,
    quarter: 0xFF262626,
    arc: 0xFF4A4A4A,
    line: 0xFF6E6E6E,
    label: 0xFF8E8E8E,
    off: 0xFF6E6E6E,
};

/// In the keypads: the disc darker than the box round it.
const LIGHT_TILT: TiltLook = TiltLook {
    box_fill: 0xFFE6E6E6,
    rounded: false,
    quarter: 0xFFDADADA,
    arc: 0xFFABABAB,
    line: 0xFF797979,
    label: 0xFFAAAAAA,
    off: 0xFFAAAAAA,
};
const ROUND_GREEN: u32 = 0xFF42E347;
const ROUND_CROSS: Themed = Themed(0xFF4C4C4C, 0xFFC0C0C0);
const ROUND_FILL: Themed = Themed(0xD6232323, 0xD6F0F0F0);
const ROUND_EDGE: Themed = Themed(0xFF565656, 0xFFC8C8C8);

/// The taper bar in `rect`: a box inset as far as the sliders' knobs travel, the bar across it
/// thinning to points at its ends as the start and end handles (on lines across the box) move in,
/// each up to half way. Returns the handle dragged (true: the start) and where to, while held.
fn taper_bar(ui: &Ui, rect: Rect, start: f32, end: f32, id: &str) -> Option<(bool, f32)> {
    let from = rect.left() + TAPER_TRAVEL;
    let to = rect.right() - TAPER_TRAVEL;
    let half = (to - from) / 2.0;
    let start_x = from + start * half;
    let end_x = to - end * half;
    let (left, right) = (from - 1.0, to + 1.0);
    let painter = ui.painter();
    painter.rect_filled(Rect::from_min_max(pos2(left, rect.top()), pos2(right, rect.bottom())), 5, argb(TAPER_BOX));
    let (y, thick) = (rect.center().y, 7.0);
    let bar = vec![
        pos2(left, y),
        pos2(start_x, y - thick),
        pos2(end_x, y - thick),
        pos2(right, y),
        pos2(end_x, y + thick),
        pos2(start_x, y + thick),
    ];
    painter.add(egui::Shape::convex_polygon(bar, argb(TAPER_BAR), Stroke::NONE));
    for x in [start_x, end_x] {
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(2.0, Color32::WHITE));
        painter.circle_filled(pos2(x, y), 6.5, Color32::WHITE);
        painter.circle_filled(pos2(x, y), 4.0, argb(pc::ACCENT));
    }
    let response = ui.interact(rect, ui.scope_id().with(("taper", id)), Sense::drag());
    let p = response.interact_pointer_pos().filter(|_| response.dragged())?;
    // the handle nearer where the drag began
    let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
    let at_start = (origin.x - start_x).abs() <= (origin.x - end_x).abs();
    let v = if at_start { (p.x - from) / half } else { (to - p.x) / half };
    Some((at_start, v.clamp(0.0, 1.0)))
}

/// The tilt angle in `rect`: a quarter disc from the bottom-left corner with a line at the angle
/// (0 flat, 1 upright) and its handle on the arc; a drag anywhere turns it. Returns the angle set.
fn tilt_angle(ui: &Ui, rect: Rect, value: f32, look: &TiltLook, active: bool) -> Option<f32> {
    let painter = ui.painter();
    painter.rect_filled(rect, if look.rounded { 6.0 } else { 0.0 }, argb(look.box_fill));
    let corner = rect.left_bottom();
    let r = rect.height();
    let clipped = ui.painter_at(rect);
    clipped.circle_filled(corner, r, argb(look.quarter));
    clipped.circle_stroke(corner, r, Stroke::new(1.0, argb(look.arc)));
    let a = value.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    let dir = vec2(a.cos(), -a.sin());
    // the line runs on to the box's edge; the handle sits on the arc
    let reach = (if dir.x > 1e-4 { rect.width() / dir.x } else { f32::MAX }).min(if dir.y < -1e-4 {
        rect.height() / -dir.y
    } else {
        f32::MAX
    });
    painter.line_segment([corner, corner + dir * reach], Stroke::new(1.0, argb(look.line)));
    painter.circle_filled(corner + dir * r, 5.5, Color32::WHITE);
    painter.circle_filled(corner + dir * r, 3.5, if active { argb(pc::ACCENT) } else { argb(look.off) });
    let degrees = (value.clamp(0.0, 1.0) * 90.0).round() as i32;
    let at = pos2(rect.right() - 9.0, rect.top() + 7.0);
    text(painter, at, Align2::RIGHT_TOP, &format!("{degrees}\u{b0}"), 17.0, Weight::Regular, argb(look.label));
    let response = ui.interact(rect, ui.scope_id().with(("tilt angle", look.rounded)), Sense::click_and_drag());
    let p = response.interact_pointer_pos().filter(|_| response.is_pointer_button_down_on() || response.clicked())?;
    // the angle of the press from the bottom-left corner, a quarter turn at most
    let angle = (corner.y - p.y).atan2(p.x - corner.x) / std::f32::consts::FRAC_PI_2;
    Some(angle.clamp(0.0, 1.0))
}

/// What the roundness graph changed.
enum Turned {
    Round(f32),
    Angle(f32),
}

/// The shape's roundness and angle in `rect`: an ellipse on crossed lines, its blue handles (the
/// ends of its short axis) dragged in and out for the roundness, its green handle (the end of its
/// long axis) dragged round for the angle, shown in degrees.
fn roundness_graph(ui: &Ui, rect: Rect, roundness: f32, angle: f32) -> Option<Turned> {
    let round = roundness.clamp(0.05, 1.0);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6, argb(TILT_BOX));
    let c = rect.center();
    let r = rect.height() * 78.0 / 231.5;
    // the crossed lines show dimly through the ellipse's fill
    painter.line_segment([pos2(rect.left(), c.y), pos2(rect.right(), c.y)], Stroke::new(1.0, argb(ROUND_CROSS)));
    painter.line_segment([pos2(c.x, rect.top()), pos2(c.x, rect.bottom())], Stroke::new(1.0, argb(ROUND_CROSS)));
    let a = angle.clamp(0.0, 1.0) * std::f32::consts::TAU;
    let long = vec2(a.cos(), -a.sin());
    let short = vec2(-long.y, long.x);
    let outline: Vec<Pos2> = (0..96)
        .map(|i| {
            let t = i as f32 / 96.0 * std::f32::consts::TAU;
            c + long * (r * t.cos()) + short * (r * round * t.sin())
        })
        .collect();
    painter.add(egui::Shape::convex_polygon(outline.clone(), argb(ROUND_FILL), Stroke::NONE));
    painter.add(egui::Shape::closed_line(outline, Stroke::new(1.0, argb(ROUND_EDGE))));
    for end in [c + short * (r * round), c - short * (r * round)] {
        painter.circle_filled(end, 5.6, Color32::WHITE);
        painter.circle_filled(end, 3.7, argb(pc::ACCENT));
    }
    painter.circle_filled(c + long * r, 5.6, Color32::WHITE);
    painter.circle_filled(c + long * r, 3.7, argb(ROUND_GREEN));
    let degrees = ((angle.clamp(0.0, 1.0) * 360.0).round() as i32) % 360;
    let at = pos2(rect.right() - 14.0, rect.top() + 12.0);
    text(&painter, at, Align2::RIGHT_TOP, &format!("{degrees}\u{b0}"), 17.0, Weight::Regular, argb(TILT_LABEL));
    let response = ui.interact(rect, ui.scope_id().with("roundness"), Sense::drag());
    let p = response.interact_pointer_pos().filter(|_| response.dragged())?;
    let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
    // the green handle turns it; anything else squashes it
    let d = p - c;
    if (origin - (c + long * r)).length() < 28.0 {
        let t = (-d.y).atan2(d.x) / std::f32::consts::TAU;
        Some(Turned::Angle(if t < 0.0 { t + 1.0 } else { t }))
    } else {
        let along = (d.x * short.x + d.y * short.y).abs();
        Some(Turned::Round((along / r).clamp(0.05, 1.0)))
    }
}

const KEYPAD_FILL: u32 = 0xFFD5D5D5;
const KEYPAD_KEY: u32 = 0xFFE6E6E6;
const KEYPAD_INK: u32 = 0xFF1D1D1D;
const KEYPAD_TABS: u32 = 0xFFC1C1C1;
const KEYPAD_TAB_CHOSEN: u32 = 0xFF0A8CFD;
const KEYPAD_TAB_INK: u32 = 0xFF393939;
const KEYPAD_SWITCH_OFF: u32 = 0xFFC2C1C5;
const KEYPAD_WIDTH: f32 = 275.0;
/// The keypad's curve: a light grid, an edge, the curve in blue.
const KEYPAD_CURVE: crate::curve::CurveLook = crate::curve::CurveLook {
    fill: Themed(0xFFE2E2E2, 0xFFE2E2E2),
    grid: Themed(0xFFD0D0D0, 0xFFD0D0D0),
    edge: Themed(0xFF999999, 0xFF999999),
    corner: 0.0,
    line: Themed(pc::ACCENT, pc::ACCENT),
    line_width: 1.5,
    handle: (7.0, 5.0),
};

/// A slider keypad's pages: typing the value, the slider's own pressure curve, its own tilt.
#[derive(Clone, Copy, PartialEq, Eq)]
enum KeypadPage {
    Numeric,
    Pressure,
    Tilt,
}

/// A slider's keypad while it is open: the slider (its key, name, how it reads, the most a size
/// may be), its value's pill, the digits typed so far, the page shown, and what it offers besides
/// typing (its own pressure curve; its own tilt, with its switch and angle's keys).
struct Keypad {
    key: &'static str,
    label: &'static str,
    how: Shown,
    most: f32,
    pill: Rect,
    text: String,
    page: KeypadPage,
    pages: Vec<KeypadPage>,
    tilt_switch: String,
    tilt_angle: String,
    curve: Option<Vec<[f32; 2]>>,
    editor: crate::curve::CurveEditor,
    frame: u64,
}

/// How a slider's value is typed: the largest number, whether it may be negative, and what a
/// number makes of the value.
fn typed(how: Shown, most: f32) -> (i32, bool) {
    match how {
        Shown::Double | Shown::Twice => (200, false),
        Shown::Both | Shown::Follow | Shown::Grade => (100, true),
        Shown::Count => (16, false),
        Shown::Size => ((most * 100.0).round() as i32, false),
        _ => (100, false),
    }
}

fn typed_value(how: Shown, most: f32, n: i32) -> f32 {
    match how {
        Shown::Double | Shown::Twice => n as f32 / 200.0,
        Shown::Count => (n.max(1) - 1) as f32 / 15.0,
        Shown::Size => ((n as f32 / 100.0) / most.max(1e-3)).clamp(0.0, 1.0).powf(1.0 / 2.2),
        _ => n as f32 / 100.0,
    }
}

impl Keypad {
    fn open(
        ctx: &egui::Context,
        session: &CanvasSession,
        key: &'static str,
        label: &'static str,
        how: Shown,
        most: f32,
        pill: Rect,
    ) -> Keypad {
        let e = slider_extras(key.to_owned());
        let mut pages = vec![KeypadPage::Numeric];
        if e.pressure {
            pages.push(KeypadPage::Pressure);
        }
        if e.tilt {
            pages.push(KeypadPage::Tilt);
        }
        let points = session.studio_slider_curve(key.to_owned());
        let curve = (points.len() >= 4).then(|| points.as_chunks::<2>().0.to_vec());
        Keypad {
            key,
            label,
            how,
            most,
            pill,
            text: String::new(),
            page: KeypadPage::Numeric,
            pages,
            tilt_switch: e.tilt_switch,
            tilt_angle: e.tilt_angle,
            curve,
            editor: crate::curve::CurveEditor::default(),
            frame: ctx.cumulative_frame_nr(),
        }
    }

    /// The digits typed so far set the value at once (beyond the most, the most); a sign alone
    /// waits for its digits.
    fn kind(&mut self, next: String, studio: &mut Studio, session: &Arc<CanvasSession>) {
        if next == "-" {
            self.text = next;
            return;
        }
        let (most, _) = typed(self.how, self.most);
        let n = next.parse::<i32>().map_or(0, |n| n.clamp(-most, most));
        self.text = if next.is_empty() { String::new() } else { n.to_string() };
        studio.set(session, self.key, typed_value(self.how, self.most, n));
    }

    /// The keypad, a light popover to the right of the value's pill, its arrow at the value: the
    /// slider's name, its pages' tabs (when it has more than typing), then the page. False once
    /// closed (a press outside it).
    fn show(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &Arc<CanvasSession>,
        studio: &mut Studio,
    ) -> bool {
        let screen = ctx.content_rect();
        let tabs = self.pages.len();
        let height = match tabs {
            1 => 360.0,
            2 => 410.0,
            _ => 386.0,
        };
        let key_height = if tabs > 1 { 64.0 } else { 66.0 };
        let middle = self.pill.center().y;
        let top =
            (middle - height / 2.0).clamp(screen.top() + 2.0, (screen.bottom() - height - 2.0).max(screen.top() + 2.0));
        let arrow = crate::panel::ARROW_HEIGHT;
        // the arrow's tip a little into the pill, the body 3 past its end
        let rect = Rect::from_min_size(pos2(self.pill.right() - (arrow - 3.0), top), vec2(KEYPAD_WIDTH, height));
        let body = Rect::from_min_max(pos2(rect.left() + arrow, rect.top()), rect.max);
        let mut typed_key = None;
        egui::Area::new(Id::unique("slider keypad")).fixed_pos(rect.min).order(Order::Tooltip).show(ctx, |ui| {
            ui.allocate_rect(rect, Sense::click_and_drag());
            let painter = ui.painter();
            painter.rect_filled(body, 22, argb(KEYPAD_FILL));
            let tip = pos2(rect.left(), middle);
            let arrow_shape =
                vec![tip, pos2(body.left() + 0.5, middle - arrow), pos2(body.left() + 0.5, middle + arrow)];
            painter.add(egui::Shape::convex_polygon(arrow_shape, argb(KEYPAD_FILL), Stroke::NONE));
            let at = pos2(body.left() + 25.0, body.top() + 19.0);
            text(painter, at, Align2::LEFT_TOP, self.label, 22.0, Weight::Bold, argb(KEYPAD_INK));
            let mut y = body.top() + 19.0 + if tabs > 1 { 43.0 } else { 51.0 };
            if tabs > 1 {
                let row = Rect::from_min_size(pos2(body.left() + 12.0, y), vec2(251.0, 30.0));
                ui.painter().rect_filled(row, 9, argb(KEYPAD_TABS));
                let cell_w = (row.width() - 4.0) / tabs as f32;
                for (i, page) in self.pages.clone().into_iter().enumerate() {
                    let cell = Rect::from_min_size(
                        pos2(row.left() + 2.0 + cell_w * i as f32, row.top() + 2.0),
                        vec2(cell_w, 26.0),
                    );
                    let on = page == self.page;
                    if on {
                        ui.painter().rect_filled(cell, 7, argb(KEYPAD_TAB_CHOSEN));
                    }
                    let icon = match page {
                        KeypadPage::Numeric => &icons::KEYPAD,
                        KeypadPage::Pressure => &icons::PEN_PRESSURE,
                        KeypadPage::Tilt => &icons::PEN_TILT,
                    };
                    look.icon(ui, icon, cell.center(), 30.0, if on { Color32::WHITE } else { argb(KEYPAD_TAB_INK) });
                    if ui.interact(cell, ui.scope_id().with(("keypad page", i)), Sense::click()).clicked() {
                        self.page = page;
                    }
                }
                y = row.bottom() + 12.0;
            }
            match self.page {
                KeypadPage::Numeric => {
                    let (_, signed) = typed(self.how, self.most);
                    let left = body.left() + 12.0;
                    let rows: [&[(&str, f32)]; 4] = [
                        &[("7", 81.0), ("8", 81.0), ("9", 81.0)],
                        &[("4", 81.0), ("5", 81.0), ("6", 81.0)],
                        &[("1", 81.0), ("2", 81.0), ("3", 81.0)],
                        if signed { &[("-", 81.0), ("0", 81.0), ("<", 81.0)] } else { &[("0", 166.0), ("<", 81.0)] },
                    ];
                    for (r, row) in rows.iter().enumerate() {
                        let mut x = left;
                        for (label, w) in row.iter() {
                            let key =
                                Rect::from_min_size(pos2(x, y + (key_height + 5.0) * r as f32), vec2(*w, key_height));
                            ui.painter().rect_filled(key, 12, argb(KEYPAD_KEY));
                            if *label == "<" {
                                look.icon(ui, &icons::BACKSPACE, key.center(), 26.0, argb(KEYPAD_INK));
                            } else {
                                text(
                                    ui.painter(),
                                    key.center(),
                                    Align2::CENTER_CENTER,
                                    label,
                                    29.0,
                                    Weight::Regular,
                                    argb(KEYPAD_INK),
                                );
                            }
                            if ui.interact(key, ui.scope_id().with(("key", r, *label)), Sense::click()).clicked() {
                                typed_key = Some(*label);
                            }
                            x += w + 4.0;
                        }
                    }
                }
                KeypadPage::Pressure => {
                    y += 6.0;
                    let row = Rect::from_min_max(pos2(body.left() + 18.0, y), pos2(body.right() - 8.0, y + 28.0));
                    if switch_row(ui, row, "Pressure", self.curve.is_some()) {
                        self.curve = if self.curve.is_some() { None } else { Some(crate::curve::straight()) };
                        let points: Vec<f32> = self.curve.iter().flatten().flatten().copied().collect();
                        session.set_studio_slider_curve(self.key.to_owned(), points);
                        studio.changed(session);
                    }
                    let graph = Rect::from_min_size(pos2(body.left() + 18.0, row.bottom() + 12.0), vec2(239.0, 219.0));
                    let mut points = self.curve.clone().unwrap_or_default();
                    if self.editor.show(ui, graph, &mut points, &KEYPAD_CURVE, self.key) && self.curve.is_some() {
                        session
                            .set_studio_slider_curve(self.key.to_owned(), points.iter().flatten().copied().collect());
                        self.curve = Some(points);
                        studio.changed(session);
                    }
                }
                KeypadPage::Tilt => {
                    y += 6.0;
                    let on = (!self.tilt_switch.is_empty()).then(|| studio.value(&self.tilt_switch) >= 0.5);
                    if let Some(now) = on {
                        let row = Rect::from_min_max(pos2(body.left() + 18.0, y), pos2(body.right() - 8.0, y + 28.0));
                        if switch_row(ui, row, "Tilt", now) {
                            let key = self.tilt_switch.clone();
                            studio.set(session, &key, if now { 0.0 } else { 1.0 });
                        }
                        y = row.bottom();
                    }
                    let graph = Rect::from_min_size(pos2(body.left() + 10.0, y + 8.0), vec2(255.0, 209.0)).shrink(5.0);
                    let angle_key = self.tilt_angle.clone();
                    if let Some(v) = tilt_angle(ui, graph, studio.value(&angle_key), &LIGHT_TILT, on.unwrap_or(true)) {
                        studio.set(session, &angle_key, v);
                    }
                }
            }
        });
        if let Some(label) = typed_key {
            let next = match label {
                "<" => {
                    let mut t = self.text.clone();
                    t.pop();
                    t
                }
                "-" => {
                    if let Some(rest) = self.text.strip_prefix('-') {
                        rest.to_owned()
                    } else {
                        format!("-{}", self.text)
                    }
                }
                digit => format!("{}{digit}", self.text),
            };
            self.kind(next, studio, session);
        }
        let mut points = self.curve.clone().unwrap_or_default();
        if self.editor.menu(ctx, &mut points) && self.curve.is_some() {
            session.set_studio_slider_curve(self.key.to_owned(), points.iter().flatten().copied().collect());
            self.curve = Some(points);
            studio.changed(session);
        }
        // a press outside it (and its node menu) closes it
        let outside =
            ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p)));
        !(outside && !self.editor.menu_open() && ctx.cumulative_frame_nr() != self.frame)
    }
}

/// A page's name and its switch, in a row across the keypad; true when tapped.
fn switch_row(ui: &Ui, row: Rect, label: &str, on: bool) -> bool {
    text(
        ui.painter(),
        pos2(row.left(), row.center().y),
        Align2::LEFT_CENTER,
        label,
        17.0,
        Weight::Regular,
        argb(KEYPAD_INK),
    );
    let at = pos2(row.right() - 63.0, row.center().y - 14.0);
    let track = Rect::from_min_size(at, vec2(63.0, 28.0));
    ui.painter().rect_filled(track, 14, if on { argb(pc::ACCENT) } else { argb(KEYPAD_SWITCH_OFF) });
    let knob = Rect::from_min_size(at + vec2(2.0 + if on { 22.0 } else { 0.0 }, 2.0), vec2(37.0, 24.0));
    ui.painter().rect_filled(knob, 12, Color32::WHITE);
    ui.interact(row, ui.scope_id().with(("switch row", label)), Sense::click()).clicked()
}

const MODE_ROW: f32 = 38.0;
const MODE_LIST_WIDTH: f32 = 250.0;
const MODE_ROWS_SHOWN: usize = 11;
/// The list of how a dual brush's parts combine: its key, and how far in it opens.
const COMBINE_MODE: &str = "combine mode";
const COMBINE_LIST_LEFT: f32 = 368.0;
const MODE_LIST_FILL: u32 = 0xFFE1E1E1;
const MODE_LIST_LINE: u32 = 0xFFCDCDCD;
const MODE_LIST_INK: u32 = 0xFF393939;
const MODE_LIST_GLYPH: u32 = 0xFF7F7F7F;

impl Studio {
    /// Something changed the brush outside a control's own value: the sample stroke and the pad
    /// follow it.
    fn changed(&mut self, session: &Arc<CanvasSession>) {
        self.mark_previews(Instant::now() + PREVIEW_DELAY);
        self.sync_pad(session);
    }

    /// A blend mode's list, while open: the modes in the studio's order as a light list 10 from
    /// the window's right, the current one over its row (11 rows show, the rest scroll); a tap
    /// picks one, a tap outside closes it.
    fn blend_list_view(&mut self, ctx: &egui::Context, look: &mut Look, session: &Arc<CanvasSession>) {
        let Some((key, centre, fresh)) = self.blend_list else { return };
        let combining = key == COMBINE_MODE;
        let modes = match key {
            "grain_blend" => menrva_core::grain_blend_modes(),
            COMBINE_MODE => menrva_core::combine_blend_modes(),
            _ => menrva_core::brush_blend_modes(),
        };
        let current = if combining { session.studio_combine_mode() } else { self.value(key).round() as u32 };
        let chosen = modes.iter().position(|m| m.id == current).unwrap_or(0);
        let shown = MODE_ROWS_SHOWN.min(modes.len());
        let first = chosen.saturating_sub(shown / 2).min(modes.len().saturating_sub(shown));
        let pitch = MODE_ROW + 1.0;
        let height = MODE_ROW * shown as f32 + (shown.saturating_sub(1)) as f32;
        let screen = ctx.content_rect();
        let top = (centre - (chosen - first) as f32 * pitch - pitch / 2.0)
            .clamp(screen.top() + 10.0, (screen.bottom() - 10.0 - height).max(screen.top() + 10.0));
        // the Combine Mode's beside its row, the others' over the settings
        let left = if combining { screen.left() + COMBINE_LIST_LEFT } else { screen.right() - 10.0 - MODE_LIST_WIDTH };
        let rect = Rect::from_min_size(pos2(left, top), vec2(MODE_LIST_WIDTH, height));
        let mut picked = None;
        egui::Area::new(Id::unique("blend list")).fixed_pos(rect.min).order(Order::Tooltip).show(ctx, |ui| {
            let shadow =
                egui::epaint::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(0x60) };
            ui.painter().add(shadow.as_shape(rect, 13.0));
            ui.painter().rect_filled(rect, 13, argb(MODE_LIST_FILL));
            ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                let mut area = ScrollArea::vertical()
                    .id_salt("blend list")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
                if fresh {
                    area = area.vertical_scroll_offset(first as f32 * pitch);
                }
                area.show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    for (i, m) in modes.iter().enumerate() {
                        if i > 0 {
                            let (line, _) = ui.allocate_exact_size(vec2(MODE_LIST_WIDTH, 1.0), Sense::hover());
                            ui.painter().rect_filled(line, 0, argb(MODE_LIST_LINE));
                        }
                        let (row, response) = ui.allocate_exact_size(vec2(MODE_LIST_WIDTH, MODE_ROW), Sense::click());
                        let on = i == chosen;
                        if on {
                            ui.painter().rect_filled(row, 0, argb(pc::ACCENT));
                        }
                        let ink = if on { Color32::WHITE } else { argb(MODE_LIST_INK) };
                        let at = pos2(row.left() + 12.0, row.center().y);
                        text(ui.painter(), at, Align2::LEFT_CENTER, &m.label, 14.5, Weight::Regular, ink);
                        if let Some((_, glyph)) = icons::BLEND_GLYPHS.iter().find(|(name, _)| *name == m.name) {
                            let tint = if on { Color32::WHITE } else { argb(MODE_LIST_GLYPH) };
                            // its 26 frame centred 31 in from the right
                            look.icon(ui, glyph, pos2(row.right() - 31.0, row.center().y), 26.0, tint);
                        }
                        if response.clicked() {
                            picked = Some(m.id);
                        }
                    }
                });
            });
        });
        if let Some(id) = picked {
            if combining {
                session.set_studio_combine_mode(id);
                self.mark_previews(Instant::now() + PREVIEW_DELAY);
                self.sync_pad(session);
            } else {
                self.set(session, key, id as f32);
            }
            self.blend_list = None;
            return;
        }
        let outside =
            ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p)));
        self.blend_list = if outside && !fresh { None } else { Some((key, centre, false)) };
    }
}

const ABOUT_CARD: Themed = Themed(0xFF252525, 0xFFEBEBEB);
const ABOUT_FACE: Themed = Themed(0xFF3A3A3A, 0xFFD8D8D8);
const ABOUT_NAME: Themed = Themed(0xFFE0E0E0, 0xFF2A2A2A);
const ABOUT_ROW_INK: Themed = Themed(0xFFBBBBBB, 0xFF4A4A4A);
const ABOUT_SIGNATURE: Themed = Themed(0xFF595959, 0xFFA8A8A8);

/// The whole of a picture.
fn unit_uv() -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
}

/// Who made the studio's brush (their picture and signature as pictures) and when its reset point
/// was made.
struct AboutShown {
    author: String,
    picture: Option<TextureHandle>,
    signature: Option<TextureHandle>,
    reset_made: Option<i64>,
}

// The core StudioAbout owner returns newly copied PNG Vecs. Count those actual returned
// payloads, decoder calls and texture-manager uploads, not unrelated source/preview images.
#[cfg(test)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct AboutWork {
    reads: usize,
    png_copies: usize,
    png_bytes: usize,
    decodes: usize,
    texture_sets: usize,
}

#[cfg(test)]
thread_local! {
    static ABOUT_WORK: std::cell::Cell<AboutWork> = std::cell::Cell::new(AboutWork::default());
}

#[cfg(test)]
fn note_about_work(f: impl FnOnce(&mut AboutWork)) {
    ABOUT_WORK.with(|counts| {
        let mut work = counts.get();
        f(&mut work);
        counts.set(work);
    });
}

impl AboutShown {
    fn read(ctx: &egui::Context, session: &CanvasSession) -> AboutShown {
        let a = session.studio_about();
        #[cfg(test)]
        note_about_work(|work| {
            work.reads += 1;
            for png in [&a.picture, &a.signature].into_iter().flatten() {
                work.png_copies += 1;
                work.png_bytes += png.len();
            }
        });
        let picture = |png: Option<Vec<u8>>, name: &str| {
            let png = png?;
            #[cfg(test)]
            note_about_work(|work| work.decodes += 1);
            let rgba = image::load_from_memory(&png).ok()?.to_rgba8();
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            );
            let texture = ctx.load_texture(name, image, egui::TextureOptions::LINEAR);
            #[cfg(test)]
            note_about_work(|work| work.texture_sets += 1);
            Some(texture)
        };
        AboutShown {
            author: a.author,
            picture: picture(a.picture, "brush maker"),
            signature: picture(a.signature, "brush signature"),
            reset_made: a.reset_made,
        }
    }
}

/// `texture` cropped to a circle of radius `r` about `centre` (filling it).
fn circle_image(ui: &Ui, texture: TextureId, centre: Pos2, r: f32) {
    let mut mesh = egui::Mesh::with_texture(texture);
    mesh.vertices.push(egui::epaint::Vertex { pos: centre, uv: pos2(0.5, 0.5), color: Color32::WHITE });
    let n = 64u32;
    for i in 0..=n {
        let t = i as f32 / n as f32 * std::f32::consts::TAU;
        let (sin, cos) = t.sin_cos();
        mesh.vertices.push(egui::epaint::Vertex {
            pos: centre + vec2(cos, sin) * r,
            uv: pos2(0.5 + cos * 0.5, 0.5 + sin * 0.5),
            color: Color32::WHITE,
        });
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    ui.painter().add(mesh);
}

#[cfg(test)]
mod tests {
    use egui::{Event, PointerButton, RawInput};

    use super::*;

    /// The studio open on a wide window, frame by frame.
    struct Open {
        ctx: egui::Context,
        look: Look,
        prefs: crate::prefs::Prefs,
        studio: Studio,
        session: Arc<CanvasSession>,
        time: f64,
    }

    impl Open {
        /// A frame, and what it drew.
        fn frame_output(&mut self, events: Vec<Event>) -> egui::FullOutput {
            self.time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 700.0))),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let Open { ctx, look, prefs, studio, session, .. } = self;
            ctx.clone().run_ui(raw, |ui| {
                studio.show(ui.ctx(), look, session, prefs);
            })
        }

        fn frame(&mut self, events: Vec<Event>) -> Vec<egui::epaint::ClippedShape> {
            let mut output = self.frame_output(events);
            output.textures_delta.clear();
            output.shapes
        }

        fn click(&mut self, at: Pos2) {
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![Event::PointerMoved(at), button(true)]);
            self.frame(vec![button(false)]);
        }
    }

    /// Where `words` were drawn among a frame's `shapes` (their top left), if they were.
    fn drawn(shapes: &[egui::epaint::ClippedShape], words: &str) -> Option<Pos2> {
        fn find(shape: &egui::Shape, words: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == words => Some(t.pos),
                egui::Shape::Vec(all) => all.iter().find_map(|s| find(s, words)),
                _ => None,
            }
        }
        shapes.iter().find_map(|c| find(&c.shape, words))
    }

    fn take_about_work() -> AboutWork {
        ABOUT_WORK.with(|counts| counts.replace(AboutWork::default()))
    }

    struct MakerImage {
        png: Vec<u8>,
        rgba: Vec<u8>,
        size: [usize; 2],
    }

    impl MakerImage {
        fn new(w: usize, h: usize, seed: u8) -> Self {
            use image::ImageEncoder as _;
            let rgba: Vec<u8> = (0..w * h)
                .flat_map(|i| {
                    let i = i as u8;
                    [
                        seed.wrapping_add(i.wrapping_mul(7)),
                        seed.wrapping_mul(3).wrapping_add(i.wrapping_mul(5)),
                        233u8.wrapping_sub(i.wrapping_mul(11)),
                        [0, 127, 255, 191][usize::from(i % 4)],
                    ]
                })
                .collect();
            let mut png = Vec::new();
            image::codecs::png::PngEncoder::new(&mut png)
                .write_image(&rgba, w as u32, h as u32, image::ColorType::Rgba8.into())
                .unwrap();
            Self { png, rgba, size: [w, h] }
        }

        fn check_upload(&self, output: &egui::FullOutput, id: TextureId) {
            let deltas = output.textures_delta.set.get(&id).expect("actual About texture upload");
            assert_eq!(deltas.len(), 1);
            assert!(deltas[0].is_whole());
            assert_eq!(deltas[0].options, egui::TextureOptions::LINEAR);
            let egui::ImageData::Color(image) = &deltas[0].image;
            assert_eq!(image.size, self.size);
            let expected: Vec<_> = self
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
                .collect();
            assert_eq!(image.pixels, expected);
        }
    }

    fn maker_work(images: &[&MakerImage]) -> AboutWork {
        AboutWork {
            reads: 1,
            png_copies: images.len(),
            png_bytes: images.iter().map(|i| i.png.len()).sum(),
            decodes: images.len(),
            texture_sets: images.len(),
        }
    }

    /// The real Studio::settings path, on a native egui context. Unlike a synthetic widget
    /// or isolated decode, this executes the actual page, layout, painter and texture-manager
    /// owners. It leaves unrelated dual stroke-preview GPU workers out of the copy counts.
    fn about_settings_frame(open: &mut Open) -> egui::FullOutput {
        open.time += 1.0 / 60.0;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 700.0))),
            time: Some(open.time),
            ..RawInput::default()
        };
        let Open { ctx, look, studio, session, .. } = open;
        ctx.clone().run_ui(raw, |ui| {
            studio.settings(ui, look, session, Rect::from_min_max(pos2(330.0, 0.0), pos2(680.0, 700.0)));
        })
    }

    type AboutMesh = (Rect, Vec<([u32; 2], [u32; 2], [u8; 4])>, Vec<u32>);

    fn about_meshes(output: &egui::FullOutput, texture: TextureId) -> Vec<AboutMesh> {
        fn collect(shape: &egui::Shape, clip: Rect, texture: TextureId, meshes: &mut Vec<AboutMesh>) {
            match shape {
                egui::Shape::Vec(all) => {
                    for shape in all {
                        collect(shape, clip, texture, meshes);
                    }
                }
                egui::Shape::Mesh(mesh) if mesh.texture_id == texture => {
                    let vertices = mesh
                        .vertices
                        .iter()
                        .map(|v| {
                            (
                                [v.pos.x.to_bits(), v.pos.y.to_bits()],
                                [v.uv.x.to_bits(), v.uv.y.to_bits()],
                                v.color.to_array(),
                            )
                        })
                        .collect();
                    meshes.push((clip, vertices, mesh.indices.clone()));
                }
                _ => {}
            }
        }
        let mut meshes = Vec::new();
        for s in &output.shapes {
            collect(&s.shape, s.clip_rect, texture, &mut meshes);
        }
        meshes
    }

    fn maker_ids(studio: &Studio) -> [TextureId; 2] {
        let about = studio.about.as_ref().expect("loaded About owner");
        [about.picture.as_ref().unwrap().id(), about.signature.as_ref().unwrap().id()]
    }

    fn maker_geometry(output: &egui::FullOutput, ids: [TextureId; 2]) -> [Vec<AboutMesh>; 2] {
        let meshes = ids.map(|id| about_meshes(output, id));
        assert_eq!(meshes[0].len(), 1, "actual circular author mesh");
        assert_eq!(meshes[0][0].1.len(), 66);
        assert_eq!(meshes[0][0].2.len(), 192);
        assert_eq!(meshes[1].len(), 1, "actual signature image");
        assert_eq!(meshes[1][0].1.len(), 4);
        assert_eq!(meshes[1][0].2.len(), 6);
        meshes
    }

    #[test]
    fn native_studio_about_loads_only_the_drawn_owner_and_preserves_exact_pixels_and_layout() {
        use menrva_engine::brush::Brush;
        use menrva_engine::brushfile::{self, Pictures};

        let primary = MakerImage::new(17, 11, 21);
        let primary_sign = MakerImage::new(13, 5, 74);
        let secondary = MakerImage::new(17, 11, 153);
        let secondary_sign = MakerImage::new(13, 5, 91);
        let other = MakerImage::new(17, 11, 220);
        let shape = MakerImage::new(4, 4, 166);
        let a = Brush { name: "Primary About fixture".into(), ..Brush::round_pen() };
        let b = Brush { name: "Secondary About fixture".into(), ..Brush::round_pen() };
        let c = Brush { name: "Other About fixture".into(), ..Brush::round_pen() };
        fn pictures<'a>(shape: &'a MakerImage, face: &'a MakerImage, sign: Option<&'a MakerImage>) -> Pictures<'a> {
            // Same native brushfile path as Gallery/import, not fabricated StudioAbout data.
            Pictures {
                shape_png: &shape.png,
                grain_png: None,
                metallic_png: None,
                roughness_png: None,
                thumbnail_png: &shape.png,
                author_png: Some(face.png.as_slice()),
                signature_png: sign.map(|s| s.png.as_slice()),
                secondary: None,
            }
        }
        // Distinct authors are imported in the same set, then combined through the real
        // library owner. The third remains an independent owner for the close/reopen test.
        let bytes = brushfile::write_set(
            "About fixtures",
            &[
                (&a, "Primary Maker", pictures(&shape, &primary, Some(&primary_sign))),
                (&b, "Secondary Maker", pictures(&shape, &secondary, Some(&secondary_sign))),
                (&c, "Other Maker", pictures(&shape, &other, None)),
            ],
            |n| format!("brush-{n}"),
        );
        let session = CanvasSession::new(64, 64);
        let set = session.import_brushes(bytes).expect("native brush set importer") as usize;
        let ids: Vec<_> = session.brush_library()[set].brushes.iter().map(|b| b.id).collect();
        assert_eq!(ids.len(), 3);
        assert!(session.combine_brushes_by_id(ids[0], ids[1]));
        assert!(session.select_brush_by_id(ids[0]));
        let mut open = Open {
            ctx: egui::Context::default(),
            look: Look::default(),
            prefs: crate::prefs::Prefs::default(),
            studio: Studio::default(),
            session,
            time: 0.0,
        };
        crate::look::install_fonts(&open.ctx);
        take_about_work();
        open.studio.begin(&open.ctx, &open.session, None);
        assert!(open.studio.dual);
        open.studio.show_page(0);
        about_settings_frame(&mut open);
        assert!(open.studio.about.is_none());
        assert_eq!(take_about_work(), AboutWork::default(), "no eager brush maker copy on opening");

        open.studio.show_part(&open.ctx, &open.session, true);
        assert!(open.session.studio_shows_second());
        about_settings_frame(&mut open);
        assert!(open.studio.about.is_none());
        assert_eq!(take_about_work(), AboutWork::default(), "an unrelated secondary step does no About work");

        // The former eager read was this exact call from read(), even when the part has no
        // About page. Execute it in the same native product and verify its real wasted payload.
        let former_secondary = AboutShown::read(&open.ctx, &open.session);
        assert_eq!(former_secondary.author, "Secondary Maker");
        assert!(former_secondary.reset_made.is_none());
        let former_ids =
            [former_secondary.picture.as_ref().unwrap().id(), former_secondary.signature.as_ref().unwrap().id()];
        assert_eq!(take_about_work(), maker_work(&[&secondary, &secondary_sign]));
        let unwitnessed = about_settings_frame(&mut open);
        secondary.check_upload(&unwitnessed, former_ids[0]);
        secondary_sign.check_upload(&unwitnessed, former_ids[1]);
        for id in former_ids {
            assert!(about_meshes(&unwitnessed, id).is_empty(), "secondary maker was never drawn");
        }
        drop(former_secondary);
        let freed = about_settings_frame(&mut open);
        assert!(former_ids.into_iter().all(|id| freed.textures_delta.free.contains(&id)));

        open.studio.show_part(&open.ctx, &open.session, false);
        about_settings_frame(&mut open);
        assert_eq!(take_about_work(), AboutWork::default());
        assert!(open.studio.about.is_none());
        let about_page = PAGES
            .iter()
            .position(|p| p.sections.iter().any(|s| matches!(s.controls.first(), Some(Control::About))))
            .unwrap();
        open.studio.show_page(about_page);
        assert!(open.studio.about.is_none(), "changing the page alone is not a load");
        let first = about_settings_frame(&mut open);
        assert_eq!(take_about_work(), maker_work(&[&primary, &primary_sign]));
        let first_ids = maker_ids(&open.studio);
        assert_eq!(open.studio.about.as_ref().unwrap().author, "Primary Maker");
        let reset_made = open.studio.about.as_ref().unwrap().reset_made.unwrap();
        assert!(reset_made > 0);
        primary.check_upload(&first, first_ids[0]);
        primary_sign.check_upload(&first, first_ids[1]);
        let first_geometry = maker_geometry(&first, first_ids);
        let row = |out: &egui::FullOutput, words: &str| drawn(&out.shapes, words).expect("actual About row");
        let first_rows = [row(&first, tr("Create new reset point")), row(&first, tr("Reset brush"))];
        assert_eq!(open.studio.control_height(&Control::About, 310.0), 444.0);

        // Same owner, different Studio tab and source-editor refresh. The actual native brush
        // source changes, but none of the source textures can become an author's picture.
        open.studio.show_page(0);
        about_settings_frame(&mut open);
        let n = menrva_core::source_size() as usize;
        let source: Vec<u8> = (0..n * n).map(|i| if (i % n + i / n).is_multiple_of(2) { 0 } else { 255 }).collect();
        assert!(open.session.set_studio_source(SourceKind::Shape, source));
        open.studio.read_sources(&open.ctx, &open.session);
        assert!(open.studio.sources.values().all(|t| !first_ids.contains(&t.id())));
        open.studio.show_page(about_page);
        let revisit = about_settings_frame(&mut open);
        assert_eq!(take_about_work(), AboutWork::default());
        assert_eq!(maker_ids(&open.studio), first_ids);
        assert!(first_ids.into_iter().all(|id| !revisit.textures_delta.set.contains_key(&id)));
        assert_eq!(maker_geometry(&revisit, first_ids), first_geometry);
        assert_eq!([row(&revisit, tr("Create new reset point")), row(&revisit, tr("Reset brush"))], first_rows);

        // The primary's About page is remembered as the other part's page is shown. The
        // retired texture handles are actually freed; jumping back does not decode until
        // that page is drawn. Emulate the old eager read for an identical native layout
        // and exact texture/mesh comparison in the same artifact.
        open.studio.show_part(&open.ctx, &open.session, true);
        assert!(open.studio.about.is_none());
        let freed = about_settings_frame(&mut open);
        assert!(first_ids.into_iter().all(|id| freed.textures_delta.free.contains(&id)));
        assert_eq!(take_about_work(), AboutWork::default());
        open.studio.show_part(&open.ctx, &open.session, false);
        assert_eq!(open.studio.tab, about_page);
        assert!(open.studio.about.is_none());
        assert_eq!(take_about_work(), AboutWork::default());
        let returned = about_settings_frame(&mut open);
        assert_eq!(take_about_work(), maker_work(&[&primary, &primary_sign]));
        let returned_ids = maker_ids(&open.studio);
        primary.check_upload(&returned, returned_ids[0]);
        primary_sign.check_upload(&returned, returned_ids[1]);
        assert_eq!(maker_geometry(&returned, returned_ids), first_geometry);
        assert_eq!([row(&returned, tr("Create new reset point")), row(&returned, tr("Reset brush"))], first_rows);

        open.studio.show_part(&open.ctx, &open.session, true);
        let retired = about_settings_frame(&mut open);
        assert!(returned_ids.into_iter().all(|id| retired.textures_delta.free.contains(&id)));
        open.studio.show_part(&open.ctx, &open.session, false);
        assert_eq!(open.studio.tab, about_page);
        assert!(open.studio.about.is_none());
        assert_eq!(take_about_work(), AboutWork::default());
        open.studio.about = Some(AboutShown::read(&open.ctx, &open.session)); // former eager owner
        assert_eq!(take_about_work(), maker_work(&[&primary, &primary_sign]));
        let eager = about_settings_frame(&mut open);
        assert_eq!(take_about_work(), AboutWork::default());
        let eager_ids = maker_ids(&open.studio);
        primary.check_upload(&eager, eager_ids[0]);
        primary_sign.check_upload(&eager, eager_ids[1]);
        assert_eq!(maker_geometry(&eager, eager_ids), first_geometry);
        assert_eq!([row(&eager, tr("Create new reset point")), row(&eager, tr("Reset brush"))], first_rows);

        // New reset point's real confirmed-action owner refreshes the timestamp on the next
        // drawn About page, never while a different page is shown.
        open.studio.show_page(0);
        open.studio.new_reset_point(&open.session);
        let hidden = about_settings_frame(&mut open);
        assert!(open.studio.about.is_none());
        assert_eq!(take_about_work(), AboutWork::default());
        assert!(eager_ids.into_iter().all(|id| hidden.textures_delta.free.contains(&id)));
        open.studio.show_page(about_page);
        let reset = about_settings_frame(&mut open);
        assert_eq!(take_about_work(), maker_work(&[&primary, &primary_sign]));
        let reset_ids = maker_ids(&open.studio);
        // Independent core receipt after the measured UI step (no assumption about clock drift).
        assert_eq!(open.studio.about.as_ref().unwrap().reset_made, open.session.studio_about().reset_made);
        primary.check_upload(&reset, reset_ids[0]);
        primary_sign.check_upload(&reset, reset_ids[1]);
        assert_eq!(maker_geometry(&reset, reset_ids), first_geometry);
        assert_eq!([row(&reset, tr("Create new reset point")), row(&reset, tr("Reset brush"))], first_rows);

        // Discarding this Studio retires both textures. Reopening a different actual brush
        // cannot reuse their pixels, even at the same dimensions. A missing signature stays
        // missing, and still reserves the original card and reset control layout.
        open.studio.close(&open.session, false);
        assert!(open.studio.about.is_none());
        assert!(open.session.select_brush_by_id(ids[2]));
        open.studio.show_page(0);
        open.studio.begin(&open.ctx, &open.session, None);
        let closed = about_settings_frame(&mut open);
        assert!(reset_ids.into_iter().all(|id| closed.textures_delta.free.contains(&id)));
        assert_eq!(take_about_work(), AboutWork::default());
        open.studio.show_page(about_page);
        let other_out = about_settings_frame(&mut open);
        assert_eq!(take_about_work(), maker_work(&[&other]));
        let own = open.studio.about.as_ref().unwrap();
        assert_eq!(own.author, "Other Maker");
        assert!(own.signature.is_none());
        other.check_upload(&other_out, own.picture.as_ref().unwrap().id());
        assert_eq!(open.studio.control_height(&Control::About, 310.0), 444.0);
        assert_eq!([row(&other_out, tr("Create new reset point")), row(&other_out, tr("Reset brush"))], first_rows);
        open.studio.close(&open.session, false);
        println!("NATIVE STUDIO ABOUT LAZY OWNER EXACT PNG TEXTURES AND RESET ROWS EXECUTED");
    }

    #[test]
    fn actual_studio_spacing_drag_draws_the_confirmed_value_in_that_frame() {
        let session = CanvasSession::new(64, 64);
        let gpu = menrva_gpu::Gpu::headless().expect("native GPU required");
        session.use_gpu(gpu.clone());
        let plain = session
            .brush_library()
            .into_iter()
            .flat_map(|s| s.brushes)
            .find(|b| b.name == "Round Pen")
            .expect("actual stock Round Pen");
        assert!(session.select_brush_by_id(plain.id));
        session.studio_begin();
        let (seed, _, deferred) = session.set_studio_spacing_view(0.35).expect("free owner");
        assert!(!deferred);
        let (unchanged, _, deferred) = session.set_studio_spacing_view(f32::NAN).expect("free owner");
        assert!(!deferred);
        assert_eq!(seed.to_bits(), unchanged.to_bits(), "nonfinite request is not the displayed value");
        session.studio_end(true);
        let mut open = Open {
            ctx: egui::Context::default(),
            look: Look::default(),
            prefs: crate::prefs::Prefs::default(),
            studio: Studio::default(),
            session,
            time: 0.0,
        };
        crate::look::install_fonts(&open.ctx);
        open.studio.begin(&open.ctx, &open.session, None);
        // Stroke Path is the first actual Studio page. Use its rendered label/track,
        // not an estimated pointer location or the slider helper in isolation.
        open.studio.tab = 0;
        // egui Areas fade in for the configured animation duration. Advance
        // the fixture's virtual clock through that ordinary fade before
        // comparing exact paint colors; do not alter the production UI.
        fn settled_frame(open: &mut Open) -> Vec<egui::epaint::ClippedShape> {
            let frames = (open.ctx.global_style().animation_time * 60.0).ceil() as usize + 3;
            for _ in 0..frames {
                open.frame(Vec::new());
            }
            open.frame(Vec::new())
        }
        let before = settled_frame(&mut open);
        let label = drawn(&before, tr("Spacing")).expect("actual visible Spacing label");
        fn visit(s: &egui::Shape, f: &mut impl FnMut(&egui::Shape)) {
            if let egui::Shape::Vec(all) = s {
                for child in all {
                    visit(child, f);
                }
            } else {
                f(s);
            }
        }
        fn track(shapes: &[egui::epaint::ClippedShape], label: Pos2) -> (Pos2, Pos2) {
            let mut found = None;
            for clipped in shapes {
                visit(&clipped.shape, &mut |s| {
                    if let egui::Shape::LineSegment { points, stroke } = s
                        && stroke.width == 3.0
                        && stroke.color == argb(TRACK)
                        && points[0].y > label.y
                        && points[0].y < label.y + 55.0
                        && points[1].x - points[0].x > 180.0
                        && clipped.clip_rect.contains(points[0])
                    {
                        found = Some((points[0], points[1]));
                    }
                });
            }
            found.unwrap_or_else(|| {
                let mut lines = Vec::new();
                for clipped in shapes {
                    visit(&clipped.shape, &mut |s| {
                        if let egui::Shape::LineSegment { points, stroke } = s
                            && (points[0].y - label.y).abs() < 55.0
                        {
                            lines.push((*points, *stroke, clipped.clip_rect));
                        }
                    });
                }
                panic!("actual Spacing track near {label:?}, expected {:?}, lines {lines:?}", argb(TRACK))
            })
        }
        fn knob_at(shapes: &[egui::epaint::ClippedShape], y: f32) -> Option<Rect> {
            let mut found = None;
            for clipped in shapes {
                visit(&clipped.shape, &mut |s| {
                    if let egui::Shape::Rect(r) = s
                        && r.fill == Color32::WHITE
                        && r.rect.size() == vec2(16.0, 10.0)
                        && (r.rect.center().y - y).abs() < 0.01
                        && clipped.clip_rect.contains(r.rect.center())
                    {
                        found = Some(r.rect);
                    }
                });
            }
            found
        }
        fn knob(shapes: &[egui::epaint::ClippedShape], y: f32) -> Rect {
            knob_at(shapes, y).expect("actual Spacing knob")
        }
        fn pill(shapes: &[egui::epaint::ClippedShape], label: Pos2, value: f32) -> Pos2 {
            let wanted = shown_value(value, Shown::Percent, 16.0);
            let mut found = None;
            for clipped in shapes {
                visit(&clipped.shape, &mut |s| {
                    if let egui::Shape::Text(t) = s
                        && t.galley.text() == wanted
                        && (t.pos.y - label.y).abs() < 8.0
                        && t.pos.x > label.x + 90.0
                        && clipped.clip_rect.contains(t.pos)
                    {
                        found = Some(t.pos + t.galley.size() / 2.0);
                    }
                });
            }
            found.expect("actual Spacing pill text")
        }
        let (a, b) = track(&before, label);
        let travel = (b.x - a.x - 2.0 * KNOB_INSET).max(1.0);
        let mut point = knob(&before, a.y).center();
        let button = |at, pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let initial = open.studio.value("spacing");
        let initial_display = open.studio.spacing_display.unwrap();
        assert_eq!(initial_display.to_bits(), seed.to_bits());
        open.frame(vec![Event::PointerMoved(point), button(point, true)]);
        let mut last_raw = initial;
        // Actual relative drag, then both clamps while the original pointer owns the track.
        for x in [point.x + 32.0, b.x + 30.0, a.x - 30.0] {
            let next = pos2(x, point.y);
            let requested = (last_raw + (next.x - point.x) / travel * 1.0).clamp(0.0, 1.0);
            let shapes = open.frame(vec![Event::PointerMoved(next)]);
            let raw = open.studio.value("spacing");
            assert_eq!(raw.to_bits(), requested.to_bits(), "original exact relative request");
            let actual = open.session.studio_settings(vec!["spacing".into()])[0];
            assert_eq!(open.studio.spacing_display.unwrap().to_bits(), actual.to_bits());
            assert_ne!(raw.to_bits(), last_raw.to_bits(), "fixture must move");
            let expected =
                Rect::from_center_size(pos2(a.x + KNOB_INSET + travel * actual.clamp(0.0, 1.0), a.y), vec2(16.0, 10.0));
            assert_eq!(knob(&shapes, a.y), expected, "same generated frame, not next or speculative paint");
            pill(&shapes, label, actual);
            point = next;
            last_raw = raw;
        }
        assert_eq!(last_raw.to_bits(), 0.0f32.to_bits());
        let released = open.frame(vec![button(point, false)]);
        let actual = open.studio.spacing_display.unwrap();
        open.click(pill(&released, label, actual));
        assert!(open.studio.keypad.as_ref().is_some_and(|k| k.key == "spacing"), "original value-pill click");
        open.click(pos2(1180.0, 680.0));
        assert!(open.studio.keypad.is_none(), "ordinary outside click closes keypad");
        open.studio.close(&open.session, false);
        assert!(open.studio.spacing_display.is_none());
        assert!(open.session.set_studio_spacing_view(0.5).is_none(), "no speculative receipt after close");
        open.studio.begin(&open.ctx, &open.session, None);
        assert_eq!(open.studio.spacing_display.unwrap().to_bits(), seed.to_bits(), "Cancel/reopen owner");
        open.studio.set(&open.session, "spacing", 0.61);
        let kept = open.studio.spacing_display.unwrap();
        open.studio.close(&open.session, true);
        assert!(open.studio.spacing_display.is_none());
        open.studio.begin(&open.ctx, &open.session, None);
        assert_eq!(open.studio.spacing_display.unwrap().to_bits(), kept.to_bits(), "Done/reopen owner");

        // An actual owner disappears before another input: do not paint a guessed
        // value or the previous owner's knob after the native edit refuses it.
        open.studio.tab = 0;
        let ready = settled_frame(&mut open);
        let label = drawn(&ready, tr("Spacing")).expect("reopened Spacing");
        let (a, _) = track(&ready, label);
        let start = knob(&ready, a.y).center();
        open.session.studio_end(false);
        open.frame(vec![Event::PointerMoved(start), button(start, true)]);
        let end = pos2(start.x + 25.0, start.y);
        let rejected = open.frame(vec![Event::PointerMoved(end)]);
        assert!(open.studio.spacing_display.is_none(), "no stale display receipt");
        assert!(knob_at(&rejected, a.y).is_none(), "no speculative or stale knob");
        assert!(drawn(&rejected, "—").is_some(), "unavailable value is explicit");
        open.frame(vec![button(end, false)]);
        open.studio.close(&open.session, false);
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn actual_studio_size_drag_draws_both_confirmed_controls_and_rebases_after_clamp() {
        let gpu = menrva_gpu::Gpu::headless().expect("native GPU required");
        let session = CanvasSession::new(64, 64);
        session.use_gpu(gpu.clone());
        let plain = session
            .brush_library()
            .into_iter()
            .flat_map(|s| s.brushes)
            .find(|b| b.name == "Round Pen")
            .expect("actual stock Round Pen");
        assert!(session.select_brush_by_id(plain.id));
        session.add_layer();
        session.add_layer();
        session.undo();
        // Query the actual public native undo/redo route, not core-private
        // counters. This fixture has deliberately distinct layer states at
        // every history step. Replay both directions and return to the exact
        // current document; compare the complete sequences after Studio exits.
        type LayerHistory = Vec<Vec<(u64, bool)>>;
        fn history(session: &CanvasSession) -> (LayerHistory, LayerHistory) {
            let state = || session.layers().iter().map(|l| (l.id, l.current)).collect::<Vec<_>>();
            let current = state();
            let mut past = Vec::new();
            while session.info().can_undo {
                assert!(past.len() < 16, "unexpectedly long layer-add history");
                let before = state();
                session.undo();
                let after = state();
                assert_ne!(before, after, "undo must move the actual layer document");
                past.push(after);
            }
            for _ in 0..past.len() {
                assert!(session.info().can_redo);
                session.redo();
            }
            assert_eq!(state(), current);
            let mut future = Vec::new();
            while session.info().can_redo {
                assert!(future.len() < 16, "unexpectedly long layer-add redo history");
                let before = state();
                session.redo();
                let after = state();
                assert_ne!(before, after, "redo must move the actual layer document");
                future.push(after);
            }
            for _ in 0..future.len() {
                assert!(session.info().can_undo);
                session.undo();
            }
            assert_eq!(state(), current);
            (past, future)
        }
        let original_history = history(&session);
        assert!(!original_history.0.is_empty() && !original_history.1.is_empty());
        session.studio_begin();
        for (key, value) in [("spacing", 0.35), ("max_size", 0.8), ("min_size", 0.6)] {
            session.set_studio_setting(key.into(), value);
        }
        session.studio_end(true);
        let mut open = Open {
            ctx: egui::Context::default(),
            look: Look::default(),
            prefs: crate::prefs::Prefs::default(),
            studio: Studio::default(),
            session,
            time: 0.0,
        };
        crate::look::install_fonts(&open.ctx);
        open.studio.begin(&open.ctx, &open.session, None);
        open.studio.tab = PAGES.iter().position(|p| p.name == "Properties").unwrap();
        let before = open.session.saved_brush_library();
        const KEYS: [&str; 3] = ["max_size", "min_size", "most_size"];
        let engine = |open: &Open| -> [f32; 3] {
            open.session.studio_settings(KEYS.map(str::to_owned).to_vec()).try_into().unwrap()
        };
        let initial = engine(&open);
        assert!(initial[0] > 0.7 && initial[1] > 0.5);
        fn visit(s: &egui::Shape, f: &mut impl FnMut(&egui::Shape)) {
            if let egui::Shape::Vec(all) = s {
                for child in all {
                    visit(child, f);
                }
            } else {
                f(s);
            }
        }
        fn settled(open: &mut Open) -> Vec<egui::epaint::ClippedShape> {
            let frames = (open.ctx.global_style().animation_time * 60.0).ceil() as usize + 3;
            for _ in 0..frames {
                open.frame(Vec::new());
            }
            open.frame(Vec::new())
        }
        fn track(shapes: &[egui::epaint::ClippedShape], label: Pos2) -> (Pos2, Pos2) {
            let mut found = None;
            for clipped in shapes {
                visit(&clipped.shape, &mut |s| {
                    if let egui::Shape::LineSegment { points, stroke } = s
                        && stroke.width == 3.0
                        && stroke.color == argb(TRACK)
                        && points[0].y > label.y
                        && points[0].y < label.y + 55.0
                        && points[1].x - points[0].x > 180.0
                        && clipped.clip_rect.contains(points[0])
                    {
                        found = Some((points[0], points[1]));
                    }
                });
            }
            found.expect("actual visible size track")
        }
        fn knob_at(shapes: &[egui::epaint::ClippedShape], y: f32) -> Option<Rect> {
            let mut found = None;
            for clipped in shapes {
                visit(&clipped.shape, &mut |s| {
                    if let egui::Shape::Rect(r) = s
                        && r.fill == Color32::WHITE
                        && r.rect.size() == vec2(16.0, 10.0)
                        && (r.rect.center().y - y).abs() < 0.01
                        && clipped.clip_rect.contains(r.rect.center())
                    {
                        found = Some(r.rect);
                    }
                });
            }
            found
        }
        fn pill_at(shapes: &[egui::epaint::ClippedShape], label: Pos2, wanted: &str) -> Option<Pos2> {
            let mut found = None;
            for clipped in shapes {
                visit(&clipped.shape, &mut |s| {
                    if let egui::Shape::Text(t) = s
                        && t.galley.text() == wanted
                        && (t.pos.y - label.y).abs() < 8.0
                        && t.pos.x > label.x + 90.0
                        && clipped.clip_rect.contains(t.pos)
                    {
                        found = Some(t.pos + t.galley.size() / 2.0);
                    }
                });
            }
            found
        }
        let shapes = settled(&mut open);
        let labels = [tr("Maximum size"), tr("Minimum size")]
            .map(|label| drawn(&shapes, label).expect("actual visible size label"));
        let tracks = labels.map(|label| track(&shapes, label));
        let travels = tracks.map(|(a, b)| b.x - a.x - 2.0 * KNOB_INSET);
        let check = |open: &Open, shapes: &[egui::epaint::ClippedShape]| {
            let sizes = engine(open);
            assert_eq!(open.studio.size_display.unwrap().map(f32::to_bits), sizes.map(f32::to_bits));
            assert!(sizes[1] <= sizes[0]);
            for i in 0..2 {
                let (a, _) = tracks[i];
                let expected = Rect::from_center_size(
                    pos2(a.x + KNOB_INSET + travels[i] * sizes[i].clamp(0.0, 1.0), a.y),
                    vec2(16.0, 10.0),
                );
                assert_eq!(knob_at(shapes, a.y), Some(expected), "same-frame real knob: {}", KEYS[i]);
                assert!(
                    pill_at(shapes, labels[i], &shown_value(sizes[i], Shown::Size, sizes[2])).is_some(),
                    "same-frame real pill: {}",
                    KEYS[i]
                );
            }
            sizes
        };
        check(&open, &shapes);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };

        // Move Maximum below Minimum; both actual rows must change in that frame.
        let mut point = knob_at(&shapes, tracks[0].0.y).unwrap().center();
        open.frame(vec![Event::PointerMoved(point)]);
        open.frame(vec![button(point, true)]);
        let mut raw = initial[0];
        let mut previous_min = initial[1];
        for (i, x) in [point.x - 0.60 * travels[0], point.x - 0.60 * travels[0] + 0.375, tracks[0].0.x - 30.0]
            .into_iter()
            .enumerate()
        {
            let next = pos2(x, point.y);
            raw = (raw + (next.x - point.x) / travels[0]).clamp(0.0, 1.0);
            let shapes = open.frame(vec![Event::PointerMoved(next)]);
            assert_eq!(open.studio.value("max_size").to_bits(), raw.to_bits(), "exact fractional drag request");
            let sizes = check(&open, &shapes);
            // Lowering maximum clamps minimum; a fractional reversal raises
            // maximum without raising the already-clamped minimum.
            assert_eq!(sizes[1].to_bits(), previous_min.min(sizes[0]).to_bits());
            if i == 1 {
                assert!(sizes[0] > sizes[1], "fractional reversal leaves minimum at previous cap");
            } else {
                assert_eq!(sizes[0].to_bits(), sizes[1].to_bits());
            }
            assert_eq!(open.studio.value("min_size").to_bits(), sizes[1].to_bits());
            previous_min = sizes[1];
            point = next;
        }
        assert_eq!(raw.to_bits(), 0.0f32.to_bits());
        assert!(engine(&open)[0] > 0.0, "engine's half-pixel floor is visible, not raw zero");
        let shapes = open.frame(vec![button(point, false)]);
        let sizes = check(&open, &shapes);
        assert_eq!(open.studio.value("max_size").to_bits(), sizes[0].to_bits());

        // A new gesture starts at the visible floor; raise max without raising min.
        let point = knob_at(&shapes, tracks[0].0.y).unwrap().center();
        open.frame(vec![Event::PointerMoved(point)]);
        open.frame(vec![button(point, true)]);
        let next = pos2(point.x + travels[0] * 0.4, point.y);
        let shapes = open.frame(vec![Event::PointerMoved(next)]);
        let raised = check(&open, &shapes);
        assert!(raised[0] > raised[1]);
        assert_eq!(raised[1].to_bits(), sizes[1].to_bits());
        let shapes = open.frame(vec![button(next, false)]);

        // Push Minimum beyond Maximum. It paints its actual cap, then a fresh
        // reverse gesture starts at that cap rather than an invisible excess.
        let point = knob_at(&shapes, tracks[1].0.y).unwrap().center();
        open.frame(vec![Event::PointerMoved(point)]);
        open.frame(vec![button(point, true)]);
        let next = pos2(tracks[1].1.x + 25.0, point.y);
        let shapes = open.frame(vec![Event::PointerMoved(next)]);
        let capped = check(&open, &shapes);
        assert_eq!(capped[0].to_bits(), capped[1].to_bits());
        assert!(open.studio.value("min_size") > capped[1]);
        // The raw gesture keeps moving while the actual coupled minimum is
        // unchanged. Neither the installed-generation owner nor pending due
        // time may be invalidated again. Reversal above the cap stays a no-op.
        let at_cap = open.studio.preview_generation;
        let due = open.studio.preview_due;
        let mut point = next;
        let mut raw = open.studio.value("min_size");
        for dx in [12.0, -3.0, -4.0] {
            let next = point + vec2(dx, 0.0);
            raw = (raw + dx / travels[1]).clamp(0.0, 1.0);
            let shapes = open.frame(vec![Event::PointerMoved(next)]);
            assert_eq!(open.studio.value("min_size").to_bits(), raw.to_bits());
            assert_eq!(check(&open, &shapes).map(f32::to_bits), capped.map(f32::to_bits));
            assert_eq!(open.studio.preview_generation, at_cap, "effective no-op",);
            assert_eq!(open.studio.preview_due, due);
            point = next;
        }
        let shapes = open.frame(vec![button(point, false)]);
        let point = knob_at(&shapes, tracks[1].0.y).unwrap().center();
        open.frame(vec![Event::PointerMoved(point)]);
        open.frame(vec![button(point, true)]);
        let next = pos2(point.x - travels[1] * 0.07, point.y);
        let shapes = open.frame(vec![Event::PointerMoved(next)]);
        let lowered = check(&open, &shapes);
        assert!(lowered[1] < capped[1]);
        assert_eq!(lowered[0].to_bits(), capped[0].to_bits());
        let shapes = open.frame(vec![button(next, false)]);
        let pill = pill_at(&shapes, labels[1], &shown_value(lowered[1], Shown::Size, lowered[2])).unwrap();
        open.click(pill);
        assert!(open.studio.keypad.as_ref().is_some_and(|k| k.key == "min_size"));
        open.click(pos2(1180.0, 680.0));
        assert!(open.studio.keypad.is_none());

        // No owner can claim another value; the maximum edit rejects both shown sizes.
        let ready = settled(&mut open);
        let point = knob_at(&ready, tracks[0].0.y).unwrap().center();
        open.session.studio_end(false);
        open.frame(vec![Event::PointerMoved(point)]);
        open.frame(vec![button(point, true)]);
        let next = pos2(point.x + 25.0, point.y);
        let rejected = open.frame(vec![Event::PointerMoved(next)]);
        assert!(open.studio.size_display.is_none());
        for i in 0..2 {
            assert!(knob_at(&rejected, tracks[i].0.y).is_none());
            assert!(pill_at(&rejected, labels[i], "—").is_some());
        }
        open.frame(vec![button(next, false)]);
        open.studio.close(&open.session, false);
        assert_eq!(open.session.saved_brush_library(), before);
        assert_eq!(history(&open.session), original_history);
        open.studio.begin(&open.ctx, &open.session, None);
        assert_eq!(engine(&open).map(f32::to_bits), initial.map(f32::to_bits));
        open.studio.set(&open.session, "max_size", 0.3);
        let kept = engine(&open);
        open.studio.close(&open.session, true);
        open.studio.begin(&open.ctx, &open.session, None);
        assert_eq!(engine(&open).map(f32::to_bits), kept.map(f32::to_bits));
        open.studio.close(&open.session, false);
        assert_eq!(history(&open.session), original_history);
        assert_eq!(gpu.errors(), 0);
    }

    type NativePartReceipt = (bool, u32, u32, Vec<u8>);
    type PartTexels = ([usize; 2], Vec<Color32>);

    fn native_part_receipt(second: bool, image: Option<&menrva_core::ThumbnailImage>) -> NativePartReceipt {
        let t = image.expect("actual native part renderer");
        (second, t.width, t.height, t.rgba.clone())
    }

    fn installed_part_ids(studio: &Studio) -> [TextureId; 2] {
        [0, 1].map(|i| studio.part_previews[i].as_ref().expect("installed complete pair").id())
    }

    fn wait_installed_parts(open: &mut Open, generation: u64) -> [PartTexels; 2] {
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            let output = open.frame_output(Vec::new());
            if let Some(job) = &open.studio.parts_drawing {
                assert_eq!(job.generation, generation);
            }
            if open.studio.parts_presented == Some(generation) && open.studio.parts_drawing.is_none() {
                return installed_part_ids(&open.studio).map(|id| {
                    let deltas = output.textures_delta.set.get(&id).expect("actual current part texture upload");
                    assert_eq!(deltas.len(), 1);
                    assert!(deltas[0].is_whole());
                    assert_eq!(deltas[0].options, egui::TextureOptions::LINEAR);
                    let egui::ImageData::Color(image) = &deltas[0].image;
                    assert_eq!(image.size, [680, 222]);
                    (image.size, image.pixels.clone())
                });
            }
            assert!(Instant::now() < until, "current native pair did not finish");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The test pauses after the actual native first part returned and before converting
    /// its pixels or attempting the next independent component. The real read_previews
    /// scheduler launches this otherwise identical worker; no mock result is published.
    fn hold_first_part(open: &mut Open) -> (std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<NativePartReceipt>) {
        let (reported, reports) = std::sync::mpsc::channel();
        let (release, resume) = std::sync::mpsc::channel();
        open.studio.part_preview_probe = Some(Box::new(move |second, image| {
            reported.send(native_part_receipt(second, image)).unwrap();
            if !second {
                resume.recv_timeout(Duration::from_secs(60)).expect("resume held native primary");
            }
        }));
        (release, reports)
    }

    // Consume an actual completed obsolete receiver while a held pointer suppresses
    // scheduling another worker, exactly as read_previews does during a slider drag.
    // This lets the test inspect the preceding complete installed pair separately.
    fn poll_parts(open: &mut Open, events: Vec<Event>) {
        open.time += 1.0 / 60.0;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 700.0))),
            time: Some(open.time),
            events,
            ..RawInput::default()
        };
        let Open { ctx, studio, session, .. } = open;
        let mut output = ctx.clone().run_ui(raw, |ui| studio.read_previews(ui.ctx(), session));
        output.textures_delta.clear();
    }

    fn drain_cancelled_parts(open: &mut Open) {
        let at = pos2(4.0, 4.0);
        let mut events = vec![
            Event::PointerMoved(at),
            Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            poll_parts(open, std::mem::take(&mut events));
            assert!(open.ctx.input(|i| i.pointer.any_down()));
            if open.studio.parts_drawing.is_none() {
                return;
            }
            assert!(Instant::now() < until, "cancelled worker still pending");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn release_parts_gate(open: &mut Open) {
        let pos = pos2(4.0, 4.0);
        open.time += 1.0 / 60.0;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 700.0))),
            time: Some(open.time),
            events: vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..RawInput::default()
        };
        // Only release the pointer here: the subsequent actual Studio frame launches
        // the next pair and collects all of its texture deltas even if it is fast.
        let mut output = open.ctx.clone().run_ui(raw, |_| {});
        output.textures_delta.clear();
        assert!(!open.ctx.input(|i| i.pointer.any_down()));
    }

    /// Deliver an already scheduled worker receipt without racing on a future
    /// generation. A current failure installs the backoff in this very frame.
    fn wait_part_receipt(open: &mut Open) -> egui::FullOutput {
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            let output = open.frame_output(Vec::new());
            if open.studio.parts_drawing.is_none() {
                return output;
            }
            assert!(Instant::now() < until, "actual part receiver never settled");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Advance only the retry deadline, not the generation or ownership. The
    /// scheduler must refuse a not-yet-due retry and later accept the same owner.
    fn allow_part_retry(open: &mut Open, attempts: u8) {
        assert_eq!(open.studio.parts_attempts, attempts);
        assert!(open.studio.parts_stale && open.studio.parts_drawing.is_none());
        assert!(open.studio.parts_retry_at.is_some());
        open.studio.parts_retry_at = Some(Instant::now() + Duration::from_secs(30));
        open.frame(Vec::new());
        assert_eq!(open.studio.parts_attempts, attempts);
        assert!(open.studio.parts_drawing.is_none());
        open.studio.parts_retry_at = Some(Instant::now() - Duration::from_secs(1));
    }

    #[test]
    fn native_studio_dual_preview_complete_publication_retries_and_never_mixes_generations() {
        let gpu = menrva_gpu::Gpu::headless().expect("actual native Studio pair GPU required");
        let session = CanvasSession::new(64, 64);
        session.use_gpu(gpu.clone());
        session.show_in(200, 200);
        let at = |x: f32, t: f64| PenSample {
            x,
            y: 100.0,
            pressure: 1.0,
            tilt: 0.0,
            orientation: 0.0,
            roll: 0.0,
            time_ms: t,
        };
        session.stroke_begin(PointerKind::Stylus, vec![at(60.0, 0.0)]);
        session.stroke_add(vec![at(100.0, 8.0)]);
        session.stroke_end(vec![at(140.0, 16.0)]);
        let set = session.brush_library().last().unwrap().id;
        let [secondary, primary] = [(); 2].map(|()| session.new_brush_by_id(set).unwrap());
        assert!(session.select_brush_by_id(primary) && session.combine_brushes_by_id(primary, secondary));
        session.studio_begin();
        for second in [false, true] {
            session.studio_show_second(second);
            session.set_studio_setting("preview_stamp".into(), 1.0);
            session.set_studio_setting("max_size".into(), 0.30);
            session.set_studio_setting("min_size".into(), 0.02);
            session.set_studio_setting("preview_size".into(), if second { 0.45 } else { 0.16 });
        }
        session.studio_end(true);

        let mut open = Open {
            ctx: egui::Context::default(),
            look: Look::default(),
            prefs: crate::prefs::Prefs::default(),
            studio: Studio::default(),
            session,
            time: 0.0,
        };
        crate::look::install_fonts(&open.ctx);
        open.studio.begin(&open.ctx, &open.session, None);
        open.studio.tab = 0;
        let layer = open.session.layers()[0].id;
        let canvas = open.session.copy_layer_contents(layer).expect("actual artwork pixels");
        assert!(canvas.rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0));
        let edits = open.session.edits();
        let undo = open.session.info().can_undo;
        let saved = open.session.saved_brush_library();

        let original_generation = open.studio.preview_generation;
        let original = wait_installed_parts(&mut open, original_generation);
        let original_ids = installed_part_ids(&open.studio);
        assert_eq!(open.studio.parts_attempts, 1);
        assert!(drawn(&open.frame(Vec::new()), &previous_preview_status(true)).is_none());

        // Hold after the real changed primary renders. Make the core's current
        // secondary request refuse because its actual native Studio has ended.
        // The UI owner intentionally remains current to exercise a genuine partial
        // failure rather than the obsolete-generation path.
        let (reported, reports) = std::sync::mpsc::channel();
        let (release, resume) = std::sync::mpsc::channel();
        open.studio.part_preview_probe = Some(Box::new(move |second, image| {
            reported.send((second, image.map(|t| native_part_receipt(second, Some(t))))).unwrap();
            if !second {
                resume.recv_timeout(Duration::from_secs(60)).expect("resume current primary");
            }
        }));
        open.studio.set(&open.session, "preview_size", 0.33);
        let generation = open.studio.preview_generation;
        assert_ne!(generation, original_generation);
        let pending = open.frame(Vec::new());
        assert!(drawn(&pending, &previous_preview_status(true)).is_some());
        let (second, primary_receipt) = reports.recv_timeout(Duration::from_secs(60)).unwrap();
        assert!(!second);
        let primary_receipt = primary_receipt.expect("actual rendered current primary");
        assert_eq!((primary_receipt.1, primary_receipt.2), (680, 222));
        let primary_image = egui::ColorImage::from_rgba_premultiplied([680, 222], &primary_receipt.3);
        assert_ne!(primary_image.pixels, original[0].1);

        open.session.studio_end(false);
        release.send(()).unwrap();
        let (second, failed) = reports.recv_timeout(Duration::from_secs(60)).unwrap();
        assert!(second && failed.is_none(), "actual missing secondary owner must refuse");
        let refused = wait_part_receipt(&mut open);
        assert_eq!(open.studio.preview_generation, generation);
        assert_eq!(open.studio.parts_presented, Some(original_generation));
        assert_eq!(installed_part_ids(&open.studio), original_ids);
        assert!(original_ids.iter().all(|id| !refused.textures_delta.set.contains_key(id)));
        assert!(original_ids.iter().all(|id| !refused.textures_delta.free.contains(id)));
        assert!(drawn(&refused.shapes, &previous_preview_status(true)).is_some());

        // Re-admit exactly the requested native setup, still the same UI owner.
        // A retry must return both actual pixels, not only the missing secondary.
        open.session.studio_begin();
        open.session.set_studio_setting("preview_size".into(), 0.33);
        allow_part_retry(&mut open, 1);
        let retried = wait_installed_parts(&mut open, generation);
        assert_eq!(open.studio.parts_attempts, 2);
        assert!(!open.studio.parts_stale && open.studio.parts_retry_at.is_none());
        assert_eq!(retried[0], (primary_image.size, primary_image.pixels));
        assert_eq!(retried[1], original[1]);
        let retried_ids = installed_part_ids(&open.studio);
        assert_ne!(retried_ids[0], original_ids[0]);
        assert_ne!(retried_ids[1], original_ids[1]);

        // Current worker launch refusal, then an actual disconnected receiver,
        // then a successful third attempt. Neither failure may change either
        // installed handle or retry the preceding generation.
        open.studio.set(&open.session, "preview_size", 0.51);
        let generation = open.studio.preview_generation;
        open.studio.part_preview_fault = Some(PartPreviewFault::SpawnRejected);
        assert!(drawn(&open.frame(Vec::new()), &previous_preview_status(true)).is_some());
        assert_eq!(installed_part_ids(&open.studio), retried_ids);
        allow_part_retry(&mut open, 1);
        open.studio.part_preview_fault = Some(PartPreviewFault::Disconnected);
        open.frame(Vec::new());
        if let Some(worker) = &open.studio.parts_drawing {
            assert_eq!(worker.generation, generation);
            wait_part_receipt(&mut open);
        }
        assert_eq!(open.studio.preview_generation, generation);
        assert_eq!(installed_part_ids(&open.studio), retried_ids);
        allow_part_retry(&mut open, 2);
        let actual = wait_installed_parts(&mut open, generation);
        assert_eq!(open.studio.parts_attempts, PART_PREVIEW_ATTEMPTS);
        for (i, (size, pixels)) in actual.into_iter().enumerate() {
            let native = open.session.studio_part_preview(i == 1, 680, 222).expect("actual ordinary native renderer");
            let direct = egui::ColorImage::from_rgba_premultiplied([680, 222], &native.rgba);
            assert_eq!((size, pixels), (direct.size, direct.pixels));
        }

        // A stale held worker does not consume the latest generation's allowance.
        let coherent = installed_part_ids(&open.studio);
        let (release, reports) = hold_first_part(&mut open);
        open.studio.set(&open.session, "preview_size", 0.62);
        open.frame(Vec::new());
        assert!(!reports.recv_timeout(Duration::from_secs(60)).unwrap().0);
        open.studio.set(&open.session, "preview_size", 0.73);
        let latest = open.studio.preview_generation;
        assert_eq!(open.studio.parts_attempts, 0);
        assert!(drawn(&open.frame(Vec::new()), &previous_preview_status(true)).is_some());
        release.send(()).unwrap();
        drain_cancelled_parts(&mut open);
        assert_eq!(open.studio.parts_attempts, 0);
        assert!(open.studio.parts_retry_at.is_none());
        assert_eq!(installed_part_ids(&open.studio), coherent);
        release_parts_gate(&mut open);

        // All three synthetic launch refusals exhaust this generation. The real
        // native pair is kept, labeled unavailable as current, and no fourth job
        // is admitted. A real new edit gets a fresh budget and succeeds.
        for attempt in 1..=PART_PREVIEW_ATTEMPTS {
            open.studio.part_preview_fault = Some(PartPreviewFault::SpawnRejected);
            let output = open.frame(Vec::new());
            assert_eq!(open.studio.parts_attempts, attempt);
            assert_eq!(open.studio.preview_generation, latest);
            assert_eq!(installed_part_ids(&open.studio), coherent);
            assert!(drawn(&output, &previous_preview_status(attempt < PART_PREVIEW_ATTEMPTS)).is_some());
            if attempt < PART_PREVIEW_ATTEMPTS {
                allow_part_retry(&mut open, attempt);
            }
        }
        assert!(!open.studio.parts_stale && open.studio.parts_retry_at.is_none());
        assert!(drawn(&open.frame(Vec::new()), &previous_preview_status(false)).is_some());
        assert!(open.studio.parts_drawing.is_none());
        assert_eq!(open.studio.parts_attempts, PART_PREVIEW_ATTEMPTS);

        open.studio.set(&open.session, "preview_size", 0.84);
        assert_eq!(open.studio.parts_attempts, 0);
        let latest = open.studio.preview_generation;
        wait_installed_parts(&mut open, latest);
        assert_eq!(open.studio.parts_attempts, 1);
        assert!(drawn(&open.frame(Vec::new()), &previous_preview_status(false)).is_none());

        // Both the compact strip and expanded part cards reserve their slots in
        // the same actual frame. Clicking the other part advances the revision
        // during that frame, after the compact slots were reserved. All four
        // pictures must therefore be identified as previous on this very frame.
        let at = pos2(8.0, 46.0);
        open.studio.part_cards = Some(at);
        open.frame(Vec::new());
        open.frame(Vec::new());
        let (release, reports) = hold_first_part(&mut open);
        let second = pos2(at.x + 170.0, at.y + PART_CARD.y + PART_CARD_GAP + COMBINE_ROW + PART_CARD_GAP + 55.0);
        let button = |pressed| Event::PointerButton {
            pos: second,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        open.frame(vec![Event::PointerMoved(second), button(true)]);
        let actual = open.frame_output(vec![button(false)]);
        assert!(open.studio.second);
        assert_ne!(open.studio.preview_generation, latest);
        fn words_in(shape: &egui::Shape, words: &str) -> usize {
            match shape {
                egui::Shape::Text(t) => usize::from(t.galley.text() == words),
                egui::Shape::Vec(all) => all.iter().map(|s| words_in(s, words)).sum(),
                _ => 0,
            }
        }
        let words = previous_preview_status(true);
        assert_eq!(actual.shapes.iter().map(|s| words_in(&s.shape, &words)).sum::<usize>(), 4);
        assert!(!reports.recv_timeout(Duration::from_secs(60)).unwrap().0);
        release.send(()).unwrap();
        let generation = open.studio.preview_generation;
        wait_installed_parts(&mut open, generation);
        open.studio.close(&open.session, false);
        assert_eq!(open.session.saved_brush_library(), saved);
        assert_eq!(open.session.edits(), edits);
        assert_eq!(open.session.info().can_undo, undo);
        assert_eq!(open.session.copy_layer_contents(layer).unwrap().rgba, canvas.rgba);
        assert_eq!(gpu.errors(), 0);
        println!("NATIVE STUDIO COMPLETE PAIR FAILURE RETRY AND STALE OWNER EXECUTED");
    }

    #[test]
    fn native_studio_obsolete_dual_preview_stops_before_secondary_and_preserves_committed_stroke() {
        let gpu = menrva_gpu::Gpu::headless().expect("actual Studio dual preview GPU required");
        let session = CanvasSession::new(64, 64);
        session.use_gpu(gpu.clone());
        session.show_in(200, 200);
        // An actual previously committed artwork stroke must not be changed by any
        // sample-renderer cancellation, brush edit, or Studio's private canvas.
        let layer = session.layers()[0].id;
        let at = |x: f32, t: f64| PenSample {
            x,
            y: 100.0,
            pressure: 1.0,
            tilt: 0.0,
            orientation: 0.0,
            roll: 0.0,
            time_ms: t,
        };
        session.stroke_begin(PointerKind::Stylus, vec![at(60.0, 0.0)]);
        session.stroke_add(vec![at(100.0, 8.0)]);
        session.stroke_end(vec![at(140.0, 16.0)]);
        let committed = session.copy_layer_contents(layer).expect("committed native artwork layer");
        assert!(committed.rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 0));

        // Two genuine user brushes combined through the library. Their simple
        // single-stamp samples are deterministic, with distinguishable sizes.
        let set = session.brush_library().last().unwrap().id;
        let [second, first] = [(); 2].map(|()| session.new_brush_by_id(set).unwrap());
        assert!(session.select_brush_by_id(first) && session.combine_brushes_by_id(first, second));
        session.studio_begin();
        for second in [false, true] {
            session.studio_show_second(second);
            session.set_studio_setting("preview_stamp".into(), 1.0);
            session.set_studio_setting("max_size".into(), 0.30);
            session.set_studio_setting("min_size".into(), 0.02);
            session.set_studio_setting("preview_size".into(), if second { 0.45 } else { 0.16 });
        }
        session.studio_end(true);
        let mut open = Open {
            ctx: egui::Context::default(),
            look: Look::default(),
            prefs: crate::prefs::Prefs::default(),
            studio: Studio::default(),
            session,
            time: 0.0,
        };
        crate::look::install_fonts(&open.ctx);
        open.studio.begin(&open.ctx, &open.session, None);
        open.studio.tab = 0;
        assert!(open.studio.dual && !open.studio.second);
        let library = open.session.saved_brush_library();
        let edits = open.session.edits();
        let undo = open.session.info().can_undo;
        let layers = open.session.layers();
        let prior_generation = open.studio.preview_generation;
        let prior_pixels = wait_installed_parts(&mut open, prior_generation);
        let prior_ids = installed_part_ids(&open.studio);

        let (release, reports) = hold_first_part(&mut open);
        open.studio.set(&open.session, "preview_size", 0.33);
        let obsolete_gen = open.studio.preview_generation;
        assert_ne!(obsolete_gen, prior_generation);
        open.frame(Vec::new());
        let job = open.studio.parts_drawing.as_ref().expect("actual launched dual worker");
        assert_eq!(job.generation, obsolete_gen);
        let old_token = Arc::clone(&job.cancelled);
        assert!(!old_token.load(Ordering::SeqCst));
        let first_receipt = reports.recv_timeout(Duration::from_secs(60)).expect("first actual native part completed");
        assert!(!first_receipt.0);
        assert_eq!((first_receipt.1, first_receipt.2), (680, 222));

        // A real accepted newer Studio setting while that first native result is held
        // makes the other independent render unnecessary. The old worker still owns
        // the one receiver until it exits; another frame must not stack work.
        open.studio.set(&open.session, "preview_size", 0.66);
        let newest_gen = open.studio.preview_generation;
        assert_ne!(newest_gen, obsolete_gen);
        assert!(old_token.load(Ordering::SeqCst));
        open.frame(Vec::new());
        assert_eq!(open.studio.parts_drawing.as_ref().unwrap().generation, obsolete_gen);
        assert_eq!(installed_part_ids(&open.studio), prior_ids);
        assert_eq!(open.studio.parts_presented, Some(prior_generation));
        release.send(()).unwrap();
        drain_cancelled_parts(&mut open);
        assert!(
            matches!(
                reports.recv_timeout(Duration::from_secs(10)),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
            ),
            "obsolete worker must never invoke the secondary native component"
        );
        assert!(open.studio.parts_stale);
        assert_eq!(installed_part_ids(&open.studio), prior_ids, "obsolete partial result never mixes generations");
        assert_eq!(open.studio.parts_presented, Some(prior_generation));

        // Releasing the ordinary scheduling admission allows exactly the latest pair.
        let (reported, latest_reports) = std::sync::mpsc::channel();
        open.studio.part_preview_probe = Some(Box::new(move |second, image| {
            reported.send(native_part_receipt(second, image)).unwrap();
        }));
        release_parts_gate(&mut open);
        assert!(open.studio.parts_drawing.is_none());
        assert_eq!(open.studio.preview_generation, newest_gen);
        let latest_pixels = wait_installed_parts(&mut open, newest_gen);
        let latest_ids = installed_part_ids(&open.studio);
        assert_ne!(latest_ids[0], prior_ids[0]);
        assert_ne!(latest_ids[1], prior_ids[1]);
        let primary = latest_reports.recv_timeout(Duration::from_secs(60)).expect("latest primary receipt");
        let secondary = latest_reports.recv_timeout(Duration::from_secs(60)).expect("latest secondary receipt");
        assert!(!primary.0 && secondary.0);
        assert_ne!(primary.3, first_receipt.3, "real accepted edit changes the native primary sample");
        for (i, actual) in [primary, secondary].into_iter().enumerate() {
            let image = egui::ColorImage::from_rgba_premultiplied([actual.1 as usize, actual.2 as usize], &actual.3);
            assert_eq!(latest_pixels[i], (image.size, image.pixels));
            // Same native artifact, independently rendered through the ordinary legacy
            // API: the cancellable admission has not changed valid sample output.
            let former = open.session.studio_part_preview(i == 1, actual.1, actual.2).expect("legacy native part");
            assert_eq!(actual.3, former.rgba);
        }
        assert_eq!(latest_pixels[1], prior_pixels[1], "unchanged secondary exact pixels");
        assert_eq!(open.studio.parts_presented, Some(newest_gen));

        // Close and reopen before another held optional pair completes. The cancelled job
        // is still the sole receiver until its actual worker leaves; neither cancelled
        // component can install a picture into the newly opened owner.
        let (release, reports) = hold_first_part(&mut open);
        open.studio.set(&open.session, "preview_size", 0.24);
        open.frame(Vec::new());
        let closing_job = open.studio.parts_drawing.as_ref().unwrap();
        let closing_gen = closing_job.generation;
        let closing_token = Arc::clone(&closing_job.cancelled);
        assert!(!reports.recv_timeout(Duration::from_secs(60)).expect("first actual closing part").0);
        open.studio.close(&open.session, false);
        assert!(closing_token.load(Ordering::SeqCst));
        assert!(open.studio.part_previews.iter().all(Option::is_none));
        assert_eq!(open.studio.parts_presented, None);
        assert_eq!(open.session.saved_brush_library(), library);
        open.studio.begin(&open.ctx, &open.session, None);
        open.studio.tab = 0;
        open.frame(Vec::new());
        assert_eq!(open.studio.parts_drawing.as_ref().unwrap().generation, closing_gen);
        release.send(()).unwrap();
        drain_cancelled_parts(&mut open);
        assert!(matches!(
            reports.recv_timeout(Duration::from_secs(10)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        ));
        assert!(open.studio.parts_stale);
        assert!(open.studio.part_previews.iter().all(Option::is_none));
        assert_eq!(open.studio.parts_presented, None);
        open.studio.close(&open.session, false);

        assert_eq!(open.session.saved_brush_library(), library);
        assert_eq!(open.session.layers(), layers);
        assert_eq!(open.session.edits(), edits);
        assert_eq!(open.session.info().can_undo, undo);
        let still_committed = open.session.copy_layer_contents(layer).expect("native artwork layer after cancellation");
        assert_eq!(
            (committed.width, committed.height, committed.rgba),
            (still_committed.width, still_committed.height, still_committed.rgba)
        );
        assert_eq!(gpu.errors(), 0);
        println!("NATIVE STUDIO DUAL CANCELLED BETWEEN PARTS LATEST PAIR AND COMMITTED STROKE EXECUTED");
    }

    #[test]
    fn native_studio_combined_retired_worker_drains_before_latest_exact_publication() {
        let gpu = menrva_gpu::Gpu::headless().expect("native combined owner GPU required");
        let session = CanvasSession::new(64, 64);
        session.use_gpu(gpu.clone());
        session.show_in(180, 180);
        let plain =
            session.brush_library().into_iter().flat_map(|s| s.brushes).find(|b| b.name == "Round Pen").unwrap();
        assert!(session.select_brush_by_id(plain.id));
        let layer = session.layers()[0].id;
        session.set_color(0.72, 0.31, 0.13);
        assert!(session.fill_layer(layer));
        let original = session.copy_layer_contents(layer).unwrap();
        let edits = session.edits();
        let undo = session.info().can_undo;
        let ctx = egui::Context::default();
        crate::look::install_fonts(&ctx);
        let mut studio = Studio::default();
        studio.begin(&ctx, &session, None);
        let saved = session.saved_brush_library();
        let page = PAGES.iter().position(|p| p.name == "Preview").unwrap();
        studio.tab = page;
        let time = std::cell::Cell::new(0.);
        let tick = |studio: &mut Studio| {
            time.set(time.get() + 1. / 60.);
            ctx.clone().run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 700.))),
                    time: Some(time.get()),
                    ..Default::default()
                },
                |ui| studio.read_previews(ui.ctx(), &session),
            )
        };
        let hold = |studio: &mut Studio| {
            let (event, events) = std::sync::mpsc::channel();
            let (release, go) = std::sync::mpsc::channel();
            studio.preview_probe = Some(Box::new(move |point, image| {
                event.send((point, image.is_some())).unwrap();
                if point == CombinedPreviewPoint::BeforeNative {
                    go.recv_timeout(Duration::from_secs(60)).unwrap();
                }
            }));
            (release, events)
        };
        let drain = |studio: &mut Studio| {
            let until = Instant::now() + Duration::from_secs(60);
            loop {
                let output = tick(studio);
                if studio.preview_drawing.is_none() {
                    return output;
                }
                assert!(Instant::now() < until, "retained worker did not drain");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let (release, events) = hold(&mut studio);
        studio.preview_due = Some(Instant::now() - Duration::from_secs(1));
        tick(&mut studio);
        let old = studio.preview_generation;
        let old_job = studio.preview_drawing.as_ref().unwrap();
        assert_eq!(old_job.generation, old);
        let token = Arc::clone(&old_job.cancelled);
        assert_eq!(events.recv_timeout(Duration::from_secs(60)).unwrap(), (CombinedPreviewPoint::BeforeNative, false));
        assert_eq!(studio.preview_attempts, 1);
        assert!(!token.load(Ordering::SeqCst));

        // A genuine accepted edit retires A while it holds the only slot.
        let prior = studio.value("preview_size");
        studio.set(&session, "preview_size", if prior > 0.5 { prior - 0.1 } else { prior + 0.1 });
        let latest = studio.preview_generation;
        assert_ne!(latest, old);
        assert!(token.load(Ordering::SeqCst));
        assert_eq!(studio.preview_attempts, 0);
        tick(&mut studio);
        assert_eq!(studio.preview_drawing.as_ref().unwrap().generation, old);
        assert_eq!(studio.preview_attempts, 0);
        assert!(studio.preview.is_none());

        // Continue to retain exactly A until completion; the real core
        // cancellable request refuses before queueing. The separate core
        // lock fixture proves the same behavior once it is already waiting.
        let deferred = Instant::now() + Duration::from_secs(30);
        studio.preview_due = Some(deferred);
        release.send(()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(60)).unwrap(), (CombinedPreviewPoint::AfterNative, false));
        drain(&mut studio);
        assert_eq!(studio.preview_due, Some(deferred));
        assert_eq!(studio.preview_attempts, 0);
        assert!(studio.preview.is_none() && studio.preview_presented.is_none());
        studio.preview_due = Some(Instant::now() - Duration::from_secs(1));
        let first = tick(&mut studio);
        let output = if studio.preview_drawing.is_some() { drain(&mut studio) } else { first };
        assert_eq!(studio.preview_generation, latest);
        assert_eq!(studio.preview_attempts, 1);
        assert_eq!(studio.preview_presented, Some(latest));
        assert!(studio.preview_due.is_none() && studio.preview_drawing.is_none());
        let texture = studio.preview.as_ref().unwrap();
        let deltas = output.textures_delta.set.get(&texture.id()).unwrap();
        assert_eq!(deltas.len(), 1);
        let egui::ImageData::Color(image) = &deltas[0].image;
        let current = session.studio_preview(1060, 324).unwrap();
        let exact =
            egui::ColorImage::from_rgba_premultiplied([current.width as usize, current.height as usize], &current.rgba);
        assert_eq!((image.size, &image.pixels), (exact.size, &exact.pixels));

        // Close/Begin is a different owner even before the old worker
        // completes. No overlapping replacement or old texture publication.
        let (release, events) = hold(&mut studio);
        let prior = studio.value("preview_size");
        studio.set(&session, "preview_size", if prior > 0.5 { prior - 0.1 } else { prior + 0.1 });
        studio.preview_due = Some(Instant::now() - Duration::from_secs(1));
        tick(&mut studio);
        let closing = studio.preview_drawing.as_ref().unwrap();
        let closing_generation = closing.generation;
        let token = Arc::clone(&closing.cancelled);
        assert_eq!(events.recv_timeout(Duration::from_secs(60)).unwrap(), (CombinedPreviewPoint::BeforeNative, false));
        studio.close(&session, false);
        assert!(token.load(Ordering::SeqCst));
        studio.begin(&ctx, &session, None);
        studio.tab = page;
        let reopened = studio.preview_generation;
        assert_ne!(reopened, closing_generation);
        tick(&mut studio);
        assert_eq!(studio.preview_drawing.as_ref().unwrap().generation, closing_generation);
        assert_eq!(studio.preview_attempts, 0);
        studio.preview_due = Some(Instant::now() + Duration::from_secs(30));
        release.send(()).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(60)).unwrap(), (CombinedPreviewPoint::AfterNative, false));
        drain(&mut studio);
        assert!(studio.preview.is_none() && studio.preview_presented.is_none());
        assert_eq!(studio.preview_attempts, 0);
        studio.close(&session, false);
        assert!(studio.preview_due.is_none());
        assert_eq!(session.saved_brush_library(), saved);
        assert_eq!(session.edits(), edits);
        assert_eq!(session.info().can_undo, undo);
        assert_eq!(session.copy_layer_contents(layer).unwrap().rgba, original.rgba);
        assert_eq!(gpu.errors(), 0);
        println!("NATIVE STUDIO COMBINED RETIRED WORKER LATEST EXACT PUBLICATION EXECUTED");
    }

    #[test]
    fn native_studio_combined_preview_current_failures_retry_with_bounded_visible_demand() {
        let gpu = menrva_gpu::Gpu::headless().expect("native combined preview GPU");
        let session = CanvasSession::new(64, 64);
        session.use_gpu(gpu.clone());
        session.show_in(180, 180);
        let plain = session
            .brush_library()
            .into_iter()
            .flat_map(|s| s.brushes)
            .find(|b| b.name == "Round Pen")
            .expect("actual stock brush");
        assert!(session.select_brush_by_id(plain.id));
        let at =
            |x: f32, t: f64| PenSample { x, y: 90., pressure: 1., tilt: 0., orientation: 0., roll: 0., time_ms: t };
        session.stroke_begin(PointerKind::Stylus, vec![at(65., 0.)]);
        session.stroke_add(vec![at(90., 8.)]);
        session.stroke_end(vec![at(115., 16.)]);
        let layer = session.layers()[0].id;
        let original = session.copy_layer_contents(layer).expect("actual committed artwork");
        assert!(original.rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
        let edits = session.edits();
        let undo = session.info().can_undo;

        let ctx = egui::Context::default();
        crate::look::install_fonts(&ctx);
        // Observe every repaint call made by this scheduler invocation, not
        // the aggregate window repaint (other controls may animate).
        let repaint = Arc::new(std::sync::Mutex::new(Vec::<Duration>::new()));
        ctx.set_repaint_observer({
            let repaint = repaint.clone();
            move |info| repaint.lock().unwrap().push(info.delay)
        });
        let mut studio = Studio::default();
        studio.begin(&ctx, &session, None);
        assert!(!studio.dual);
        let saved = session.saved_brush_library();
        let page = PAGES.iter().position(|p| p.name == "Preview").unwrap();
        let hidden = PAGES.iter().position(|p| p.name == "Stroke Path").unwrap();
        studio.tab = page;

        let time = std::cell::Cell::new(0.);
        let tick = |studio: &mut Studio| {
            time.set(time.get() + 1.0 / 60.0);
            let mut requested = Vec::new();
            let output = ctx.clone().run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 700.))),
                    time: Some(time.get()),
                    ..Default::default()
                },
                |ui| {
                    repaint.lock().unwrap().clear();
                    // Actual same scheduler, without another UI's pad/animation
                    // repaint requests or a wall-clock retry deadline race.
                    studio.read_previews(ui.ctx(), &session);
                    requested = repaint.lock().unwrap().clone();
                    if studio.tab == page {
                        let painter = ui.painter().clone();
                        let card = Rect::from_min_size(pos2(10., 10.), vec2(360., 110.));
                        let image = painter.add(egui::Shape::Noop);
                        PreviewCardPaint { painter, image, card }.finish(
                            studio.preview.as_ref(),
                            studio.preview_due.is_some() || studio.preview_drawing.is_some(),
                        );
                    }
                },
            );
            (output, requested)
        };
        let allow_retry = |studio: &mut Studio, attempts: u8| {
            assert_eq!(studio.preview_attempts, attempts);
            assert!(studio.preview_due.is_some() && studio.preview_drawing.is_none());
            studio.preview_due = Some(Instant::now() + Duration::from_secs(30));
            let (_, requested) = tick(studio);
            assert_eq!(studio.preview_attempts, attempts);
            assert!(studio.preview_drawing.is_none());
            assert!(requested.iter().any(|delay| *delay > Duration::from_secs(20)));
            studio.preview_due = Some(Instant::now() - Duration::from_secs(1));
        };
        let settle = |studio: &mut Studio| {
            let deadline = Instant::now() + Duration::from_secs(60);
            loop {
                let output = tick(studio);
                if studio.preview_drawing.is_none() {
                    return output;
                }
                assert!(Instant::now() < deadline, "actual combined worker did not finish");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let generation = studio.preview_generation;
        studio.preview_fault = Some(CombinedPreviewFault::SpawnRejected);
        let (failed, requested) = tick(&mut studio);
        assert_eq!(studio.preview_generation, generation);
        assert_eq!(studio.preview_attempts, 1);
        assert!(studio.preview.is_none());
        assert!(drawn(&failed.shapes, tr("Updating…")).is_some());
        assert!(requested.iter().any(|delay| !delay.is_zero() && *delay <= COMBINED_PREVIEW_RETRY));
        allow_retry(&mut studio, 1);
        studio.preview_fault = Some(CombinedPreviewFault::Disconnected);
        tick(&mut studio);
        assert_eq!(studio.preview_attempts, 2);
        assert_eq!(studio.preview_drawing.as_ref().map(|job| job.generation), Some(generation));
        studio.tab = hidden;
        let (_, requested) = settle(&mut studio);
        assert!(requested.is_empty(), "a current failure received on a hidden page requested a wake");
        assert_eq!(studio.preview_attempts, 2);
        assert!(studio.preview_due.is_some());
        // The same demand is visibly pending when we return, without
        // admitting another native job before its retry deadline.
        studio.tab = page;
        studio.preview_due = Some(Instant::now() + Duration::from_secs(30));
        let (failed, requested) = tick(&mut studio);
        assert!(drawn(&failed.shapes, tr("Updating…")).is_some());
        assert!(requested.iter().any(|delay| *delay > Duration::from_secs(20)));
        assert_eq!(studio.preview_attempts, 2);

        // A pending retry on another page is not work and must not keep the
        // window awake. Returning to Preview resumes the very same demand.
        studio.tab = hidden;
        studio.preview_due = Some(Instant::now() - Duration::from_secs(1));
        for _ in 0..4 {
            let (_, requested) = tick(&mut studio);
            assert!(requested.is_empty(), "hidden retry scheduled a repaint");
            assert_eq!(studio.preview_attempts, 2);
            assert!(studio.preview_due.is_some() && studio.preview_drawing.is_none());
        }
        studio.tab = page;

        // Genuine native current None: temporarily end only the core Studio
        // desk, retaining the window's same current-generation retry owner.
        session.studio_end(false);
        assert!(session.studio_preview(1060, 324).is_none());
        tick(&mut studio);
        assert_eq!(studio.preview_attempts, COMBINED_PREVIEW_ATTEMPTS);
        let (exhausted, requested) = settle(&mut studio);
        assert_eq!(studio.preview_generation, generation);
        assert!(studio.preview_due.is_none() && studio.preview_drawing.is_none() && studio.preview.is_none());
        assert!(drawn(&exhausted.shapes, tr("Preview unavailable")).is_some());
        assert!(requested.is_empty(), "current terminal failure scheduled another wake");
        for _ in 0..5 {
            let (out, requested) = tick(&mut studio);
            assert!(requested.is_empty(), "exhausted combined demand repainted forever");
            assert_eq!(studio.preview_attempts, COMBINED_PREVIEW_ATTEMPTS);
            assert!(studio.preview_drawing.is_none() && studio.preview_due.is_none());
            assert!(drawn(&out.shapes, tr("Preview unavailable")).is_some());
        }

        // A true edit gets a new owner and its full allowance. A completed
        // stale disconnected channel cannot spend that owner's retry budget.
        session.studio_begin();
        let prior = studio.value("preview_size");
        studio.set(&session, "preview_size", if prior > 0.5 { prior - 0.1 } else { prior + 0.1 });
        let obsolete = studio.preview_generation;
        assert_ne!(obsolete, generation);
        assert_eq!(studio.preview_attempts, 0);
        studio.preview_due = Some(Instant::now() - Duration::from_secs(1));
        studio.preview_fault = Some(CombinedPreviewFault::Disconnected);
        tick(&mut studio);
        assert_eq!(studio.preview_drawing.as_ref().map(|job| job.generation), Some(obsolete));
        let prior = studio.value("preview_size");
        studio.set(&session, "preview_size", if prior > 0.5 { prior - 0.1 } else { prior + 0.1 });
        let latest = studio.preview_generation;
        assert_ne!(latest, obsolete);
        assert_eq!(studio.preview_attempts, 0);
        let due = Instant::now() + Duration::from_secs(30);
        studio.preview_due = Some(due);
        tick(&mut studio);
        assert_eq!(studio.preview_attempts, 0);
        assert_eq!(studio.preview_due, Some(due));
        assert!(studio.preview_drawing.is_none() && studio.preview.is_none());
        studio.preview_due = Some(Instant::now() - Duration::from_secs(1));
        let (launched, _) = tick(&mut studio);
        let actual = if studio.preview_drawing.is_some() { settle(&mut studio).0 } else { launched };
        assert_eq!(studio.preview_attempts, 1);
        assert_eq!(studio.preview_presented, Some(latest));
        assert!(studio.preview_due.is_none() && studio.preview_drawing.is_none());
        let texture = studio.preview.as_ref().expect("actual complete latest combined preview");
        let deltas = actual.textures_delta.set.get(&texture.id()).expect("actual native texture upload");
        assert_eq!(deltas.len(), 1);
        assert!(deltas[0].is_whole());
        assert_eq!(deltas[0].options, egui::TextureOptions::LINEAR);
        let egui::ImageData::Color(image) = &deltas[0].image;
        assert_eq!(image.size, [1060, 324]);
        let native = session.studio_preview(1060, 324).expect("independent unchanged current renderer");
        let expected =
            egui::ColorImage::from_rgba_premultiplied([native.width as usize, native.height as usize], &native.rgba);
        assert_eq!(image.pixels, expected.pixels);
        studio.close(&session, false);
        assert_eq!(studio.preview_attempts, 0);
        assert!(studio.preview_due.is_none());
        let (_, requested) = tick(&mut studio);
        assert!(requested.is_empty());
        assert_eq!(session.saved_brush_library(), saved);
        assert_eq!(session.edits(), edits);
        assert_eq!(session.info().can_undo, undo);
        let after = session.copy_layer_contents(layer).expect("actual artwork after all sample retries");
        assert_eq!((after.width, after.height, after.rgba), (original.width, original.height, original.rgba));
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_studio_sample_workers_only_visible_and_stale_generation_never_published() {
        let gpu = menrva_gpu::Gpu::headless().expect("native GPU required");
        let session = CanvasSession::new(64, 64);
        session.use_gpu(gpu.clone());
        let plain = session
            .brush_library()
            .into_iter()
            .flat_map(|s| s.brushes)
            .find(|b| b.name == "Round Pen")
            .expect("actual ordinary stock brush");
        assert!(session.select_brush_by_id(plain.id));
        let mut open = Open {
            ctx: egui::Context::default(),
            look: Look::default(),
            prefs: crate::prefs::Prefs::default(),
            studio: Studio::default(),
            session,
            time: 0.0,
        };
        crate::look::install_fonts(&open.ctx);
        open.studio.begin(&open.ctx, &open.session, None);
        // Opening Studio itself creates a legitimate reset point on first entry.
        // Capture the exact owner after that explicit transition, before any edit.
        let before = open.session.saved_brush_library();
        assert!(!open.studio.dual);
        open.studio.tab = PAGES.iter().position(|p| p.name == "Stroke Path").unwrap_or(0);
        assert_ne!(PAGES[open.studio.tab].name, "Preview");
        // A pending preview revision on any other page must not launch a combined raster.
        for _ in 0..4 {
            open.frame(Vec::new());
        }
        assert!(open.studio.preview_due.is_some());
        assert!(open.studio.preview_drawing.is_none());
        open.studio.tab = PAGES.iter().position(|p| p.name == "Preview").unwrap();
        open.frame(Vec::new());
        let old = open.studio.preview_generation;
        assert_eq!(open.studio.preview_drawing.as_ref().map(|job| job.generation), Some(old));
        // A real Studio edit occurs before the window receives the old result.
        let spacing = open.studio.value("spacing");
        open.studio.set(&open.session, "spacing", if spacing > 0.5 { spacing - 0.1 } else { spacing + 0.1 });
        let new = open.studio.preview_generation;
        assert_ne!(old, new);
        let began = Instant::now();
        while open.studio.preview_presented != Some(new) && began.elapsed() < Duration::from_secs(60) {
            open.frame(Vec::new());
            assert_ne!(open.studio.preview_presented, Some(old), "obsolete real sample cannot publish");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(open.studio.preview_presented, Some(new));
        assert_eq!(open.studio.preview.as_ref().unwrap().size(), [1060, 324]);
        open.studio.close(&open.session, false);
        assert!(
            open.session.saved_brush_library() == before,
            "Cancel or preview changed the exact post-open saved brush owner"
        );
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_studio_properties_repeated_endpoint_keeps_native_sample_and_pad_request_until_reversal() {
        let gpu = menrva_gpu::Gpu::headless().expect("native GPU required");
        let session = CanvasSession::new(64, 64);
        session.use_gpu(gpu.clone());
        let plain = session
            .brush_library()
            .into_iter()
            .flat_map(|s| s.brushes)
            .find(|b| b.name == "Round Pen")
            .expect("actual stock Round Pen");
        assert!(session.select_brush_by_id(plain.id));
        session.studio_begin();
        session.set_studio_setting("max_size".into(), 0.4);
        session.set_studio_setting("min_size".into(), 0.05);
        session.studio_end(true);
        let mut open = Open {
            ctx: egui::Context::default(),
            look: Look::default(),
            prefs: crate::prefs::Prefs::default(),
            studio: Studio::default(),
            session,
            time: 0.0,
        };
        crate::look::install_fonts(&open.ctx);
        open.studio.begin(&open.ctx, &open.session, None);
        let before = open.session.saved_brush_library();
        let pad = CanvasSession::new(320, 240);
        pad.use_gpu(gpu.clone());
        pad.show_in(320, 240);
        open.studio.start_pad(Arc::clone(&pad), &open.session);
        let preview_page = PAGES.iter().position(|p| p.name == "Preview").unwrap();
        let properties_page = PAGES.iter().position(|p| p.name == "Properties").unwrap();
        let wait_current = |open: &mut Open| {
            open.studio.tab = preview_page;
            let start = Instant::now();
            loop {
                open.frame(Vec::new());
                if let Some(texture) = open.studio.preview.as_ref()
                    && open.studio.preview_presented == Some(open.studio.preview_generation)
                    && !pad.pad_syncing()
                {
                    assert_eq!(texture.size(), [1060, 324]);
                    assert!(open.studio.preview_due.is_none());
                    assert!(open.studio.preview_drawing.is_none());
                    return texture.id();
                }
                assert!(start.elapsed() < Duration::from_secs(60), "current native sample/pad request did not settle");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let initial_id = wait_current(&mut open);
        // A real retained sample stroke makes the later asks actual replay work.
        pad.draw_sample_scribble();
        let initial_generation = open.studio.preview_generation;
        let initial_asks = pad.studio_pad_sync_requests();
        open.studio.tab = properties_page;
        open.studio.set(&open.session, "min_size", 1.0);
        assert_eq!(open.studio.preview_generation, initial_generation + 1);
        assert_eq!(pad.studio_pad_sync_requests(), initial_asks + 1);
        assert!(open.studio.preview.is_none());
        let cap = open.studio.size_display.expect("actual coupled size receipt");
        assert_eq!(cap[0].to_bits(), cap[1].to_bits());
        let cap_id = wait_current(&mut open);
        assert_ne!(cap_id, initial_id);
        let generation = open.studio.preview_generation;
        let asks = pad.studio_pad_sync_requests();
        open.studio.tab = properties_page;
        for raw in [1.0, 0.95, 0.8, 0.75] {
            open.studio.set(&open.session, "min_size", raw);
            assert_eq!(open.studio.value("min_size").to_bits(), raw.to_bits());
            open.frame(Vec::new());
            assert_eq!(open.studio.size_display.unwrap().map(f32::to_bits), cap.map(f32::to_bits));
            assert_eq!(open.studio.preview_generation, generation);
            assert_eq!(open.studio.preview_presented, Some(generation));
            assert_eq!(
                open.studio.preview.as_ref().unwrap().id(),
                cap_id,
                "same actual full-quality installed sample, not a regenerated replacement"
            );
            assert!(open.studio.preview_due.is_none() && open.studio.preview_drawing.is_none());
            assert_eq!(pad.studio_pad_sync_requests(), asks, "no duplicate native pad replay");
        }
        open.studio.set(&open.session, "min_size", 0.1);
        assert!(open.studio.size_display.unwrap()[1] < cap[1]);
        assert_eq!(open.studio.preview_generation, generation + 1);
        assert_eq!(pad.studio_pad_sync_requests(), asks + 1);
        assert!(open.studio.preview.is_none());
        assert_ne!(wait_current(&mut open), cap_id, "real reversal gets a new native sample");
        open.studio.close(&open.session, false);
        assert_eq!(open.session.saved_brush_library(), before);
        assert_eq!(gpu.errors(), 0);
        println!("NATIVE STUDIO PROPERTIES SAME SAMPLE PAD REQUEST CLAMP AND REAL REVERSAL EXECUTED");
    }

    #[test]
    fn native_studio_linked_taper_drag_admits_one_pad_request_and_keeps_full_preview_bytes() {
        let gpu = menrva_gpu::Gpu::headless().expect("native GPU required");
        let session = CanvasSession::new(64, 64);
        session.use_gpu(gpu.clone());
        let plain = session
            .brush_library()
            .into_iter()
            .flat_map(|s| s.brushes)
            .find(|b| b.name == "Round Pen")
            .expect("actual stock Round Pen");
        assert!(session.select_brush_by_id(plain.id));
        session.studio_begin();
        for (key, value) in [
            ("pen_taper_start", 0.15),
            ("pen_taper_end", 0.15),
            ("pen_taper_link", 1.0),
            ("pen_taper_size", 1.0),
            ("pen_taper_opacity", 1.0),
            ("preview_stamp", 0.0),
            ("max_size", 0.55),
            ("min_size", 0.05),
            ("preview_size", 0.6),
        ] {
            session.set_studio_setting(key.into(), value);
        }
        session.studio_end(true);
        let mut open = Open {
            ctx: egui::Context::default(),
            look: Look::default(),
            prefs: crate::prefs::Prefs::default(),
            studio: Studio::default(),
            session,
            time: 0.0,
        };
        crate::look::install_fonts(&open.ctx);
        open.studio.begin(&open.ctx, &open.session, None);
        let before = open.session.saved_brush_library();
        assert!(!open.studio.dual);
        let taper_page = PAGES.iter().position(|p| p.name == "Taper").unwrap();
        open.studio.tab = taper_page;

        fn wait_pad(pad: &CanvasSession) {
            let began = Instant::now();
            while pad.pad_syncing() {
                assert!(began.elapsed() < Duration::from_secs(60), "actual pad replay never settled");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let pad = CanvasSession::new(320, 240);
        pad.use_gpu(gpu.clone());
        pad.show_in(320, 240);
        open.studio.start_pad(Arc::clone(&pad), &open.session);
        wait_pad(&pad);
        // Actual retained stylus samples, with changing pressure, lean and roll. No smoothing,
        // resolution or event sampling is changed by this edit to the linked control itself.
        let point = |x, y, pressure, time_ms, tilt, orientation, roll| PenSample {
            x,
            y,
            pressure,
            time_ms,
            tilt,
            orientation,
            roll,
        };
        pad.begin_own_stroke();
        pad.stroke_begin(PointerKind::Stylus, vec![point(32.0, 100.0, 0.22, 0.0, 0.15, 0.2, 0.1)]);
        pad.stroke_add(vec![
            point(85.0, 90.0, 0.48, 16.0, 0.3, 0.4, 0.2),
            point(150.0, 106.0, 0.92, 32.0, 0.5, 0.8, 0.4),
            point(215.0, 118.0, 0.68, 48.0, 0.35, 0.9, 0.6),
        ]);
        pad.stroke_end(vec![point(288.0, 104.0, 0.3, 64.0, 0.2, 1.0, 0.7)]);
        open.studio.sync_pad(&open.session);
        wait_pad(&pad);

        // Find the actual rendered Pressure taper bar, not a guessed coordinate.
        fn visit(shape: &egui::Shape, f: &mut impl FnMut(&egui::Shape)) {
            if let egui::Shape::Vec(all) = shape {
                for s in all {
                    visit(s, f);
                }
            } else {
                f(shape);
            }
        }
        let taper_box = |open: &mut Open| {
            for _ in 0..(open.ctx.global_style().animation_time * 60.0).ceil() as usize + 3 {
                open.frame(Vec::new());
            }
            let shapes = open.frame(Vec::new());
            let title = drawn(&shapes, tr("Pressure taper")).expect("actual Pressure taper section");
            let mut found = None;
            for clipped in &shapes {
                visit(&clipped.shape, &mut |shape| {
                    if let egui::Shape::Rect(r) = shape
                        && r.fill == argb(TAPER_BOX)
                        && (r.rect.height() - 72.0).abs() < 0.01
                        && r.rect.top() > title.y
                        && r.rect.top() < title.y + 65.0
                        && clipped.clip_rect.contains(r.rect.center())
                    {
                        found = Some(r.rect);
                    }
                });
            }
            found.expect("visible rendered taper bar")
        };
        let bar = taper_box(&mut open);
        // taper_bar paints its background one point beyond the real handle travel.
        let from = bar.left() + 1.0;
        let half = (bar.right() - 1.0 - from) / 2.0;
        assert!(half > 60.0);
        let at = |v: f32| pos2(from + half * v, bar.center().y);
        let button = |p, pressed| Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let baseline_preview = open.session.studio_preview(1060, 324).expect("native initial full preview");
        assert!(baseline_preview.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        let press = at(open.studio.value("pen_taper_start"));
        open.frame(vec![Event::PointerMoved(press)]);
        open.frame(vec![button(press, true)]);
        // Sense::drag may start on press; compare sustained varying input after that
        // admission, not the separately conservative stationary/endpoint contract.
        let asks = pad.studio_pad_sync_requests();
        let generation = open.studio.preview_generation;
        let mut last = press;
        let mut accepted = Vec::new();
        for (i, v) in [0.38, 0.49, 0.63, 0.57, 0.42, 0.27, 0.51, 0.72].into_iter().enumerate() {
            last = at(v);
            let want = ((last.x - from) / half).clamp(0.0, 1.0);
            assert_ne!(want.to_bits(), open.studio.value("pen_taper_start").to_bits());
            open.frame(vec![Event::PointerMoved(last)]);
            assert_eq!(open.studio.value("pen_taper_start").to_bits(), want.to_bits());
            assert_eq!(open.studio.value("pen_taper_end").to_bits(), want.to_bits());
            assert_eq!(
                open.session.studio_settings(vec!["pen_taper_start".into(), "pen_taper_end".into()]),
                [want, want].to_vec()
            );
            assert_eq!(open.studio.preview_generation - generation, i as u64 + 1);
            assert_eq!(
                pad.studio_pad_sync_requests() - asks,
                i as u64 + 1,
                "one pad redraw request for each real linked pointer motion"
            );
            accepted.push(want);
        }
        open.frame(vec![button(last, false)]);
        assert_eq!(pad.studio_pad_sync_requests() - asks, accepted.len() as u64);
        wait_pad(&pad);
        let linked = open.session.studio_preview(1060, 324).expect("native paired full preview");
        assert_eq!((linked.width, linked.height), (1060, 324));
        assert_ne!(linked.rgba, baseline_preview.rgba, "real taper motion must affect the native sample");
        open.studio.close(&open.session, false);
        assert_eq!(open.session.saved_brush_library(), before);

        // Same artifact and full-quality renderer, same prior brush and every accepted pointer
        // value: the old actual per-control Studio::set path, not an invented work counter.
        open.studio.begin(&open.ctx, &open.session, None);
        open.studio.tab = taper_page;
        open.studio.start_pad(Arc::clone(&pad), &open.session);
        wait_pad(&pad);
        let asks = pad.studio_pad_sync_requests();
        let generation = open.studio.preview_generation;
        for value in &accepted {
            open.studio.set(&open.session, "pen_taper_start", *value);
            open.studio.set(&open.session, "pen_taper_end", *value);
        }
        assert_eq!(pad.studio_pad_sync_requests() - asks, 2 * accepted.len() as u64);
        assert_eq!(open.studio.preview_generation - generation, 2 * accepted.len() as u64);
        wait_pad(&pad);
        let sequential = open.session.studio_preview(1060, 324).expect("native old-sequence full preview");
        assert_eq!(
            linked.rgba, sequential.rgba,
            "same exact full-resolution native render for identical accepted brush states"
        );

        // Unlink and use the same live control; an ordinary single-ended move still updates
        // only its near endpoint with one redraw request.
        open.studio.set(&open.session, "pen_taper_link", 0.0);
        let far = open.studio.value("pen_taper_end");
        let bar = taper_box(&mut open);
        let from = bar.left() + 1.0;
        let half = (bar.right() - 1.0 - from) / 2.0;
        let at = |v: f32| pos2(from + half * v, bar.center().y);
        let press = at(open.studio.value("pen_taper_start"));
        open.frame(vec![Event::PointerMoved(press)]);
        open.frame(vec![button(press, true)]);
        let asks = pad.studio_pad_sync_requests();
        let generation = open.studio.preview_generation;
        let end = at(0.36);
        open.frame(vec![Event::PointerMoved(end)]);
        open.frame(vec![button(end, false)]);
        assert_ne!(open.studio.value("pen_taper_start"), far);
        assert_eq!(open.studio.value("pen_taper_end").to_bits(), far.to_bits());
        assert_eq!(pad.studio_pad_sync_requests() - asks, 1);
        assert_eq!(open.studio.preview_generation - generation, 1);
        wait_pad(&pad);
        open.studio.close(&open.session, false);
        assert_eq!(open.session.saved_brush_library(), before);
        assert_eq!(gpu.errors(), 0);
        println!("NATIVE LINKED TAPER REAL POINTER DRAG 8 VS 16 REQUESTS FULL PREVIEW BYTES EXECUTED");
    }

    #[test]
    fn native_studio_preview_card_rejects_installed_and_completed_old_sample_on_size_input_frame() {
        let gpu = menrva_gpu::Gpu::headless().expect("native GPU required");
        let session = CanvasSession::new(64, 64);
        session.use_gpu(gpu.clone());
        let plain = session
            .brush_library()
            .into_iter()
            .flat_map(|s| s.brushes)
            .find(|b| b.name == "Round Pen")
            .expect("actual stock Round Pen");
        assert!(session.select_brush_by_id(plain.id));
        let mut open = Open {
            ctx: egui::Context::default(),
            look: Look::default(),
            prefs: crate::prefs::Prefs::default(),
            studio: Studio::default(),
            session,
            time: 0.0,
        };
        crate::look::install_fonts(&open.ctx);
        open.studio.begin(&open.ctx, &open.session, None);
        let before = open.session.saved_brush_library();
        open.studio.tab = PAGES.iter().position(|p| p.name == "Preview").unwrap();
        fn visit(s: &egui::Shape, f: &mut impl FnMut(&egui::Shape)) {
            if let egui::Shape::Vec(all) = s {
                for child in all {
                    visit(child, f);
                }
            } else {
                f(s);
            }
        }
        fn image_present(shapes: &[egui::epaint::ClippedShape], id: TextureId) -> bool {
            let mut found = false;
            for clipped in shapes {
                visit(&clipped.shape, &mut |s| {
                    if let egui::Shape::Mesh(mesh) = s
                        && mesh.texture_id == id
                        && mesh.vertices.iter().any(|v| clipped.clip_rect.contains(v.pos))
                    {
                        found = true;
                    }
                });
            }
            found
        }
        let wait_for_current = |open: &mut Open| {
            let began = Instant::now();
            loop {
                let shapes = open.frame(Vec::new());
                if let Some(texture) = open.studio.preview.as_ref()
                    && open.studio.preview_presented == Some(open.studio.preview_generation)
                    && image_present(&shapes, texture.id())
                {
                    assert_eq!(texture.size(), [1060, 324], "unchanged native full sample");
                    break (texture.id(), shapes);
                }
                assert!(began.elapsed() < Duration::from_secs(60), "real current sample never painted");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let (old_id, _) = wait_for_current(&mut open);
        let old_generation = open.studio.preview_generation;
        // Complete ordinary fade before extracting the real slider's track and knob.
        for _ in 0..(open.ctx.global_style().animation_time * 60.0).ceil() as usize + 3 {
            open.frame(Vec::new());
        }
        let shapes = open.frame(Vec::new());
        assert!(image_present(&shapes, old_id));
        let label = drawn(&shapes, tr("Size")).expect("actual Preview size row");
        let mut track = None;
        for clipped in &shapes {
            visit(&clipped.shape, &mut |s| {
                if let egui::Shape::LineSegment { points, stroke } = s
                    && stroke.width == 3.0
                    && stroke.color == argb(TRACK)
                    && points[0].y > label.y
                    && points[0].y < label.y + 55.0
                    && points[1].x - points[0].x > 180.0
                    && clipped.clip_rect.contains(points[0])
                {
                    track = Some(*points);
                }
            });
        }
        let [a, b] = track.expect("actual visible Preview size track");
        let travel = b.x - a.x - 2.0 * KNOB_INSET;
        let previous = open.studio.value("preview_size");
        let point = pos2(a.x + KNOB_INSET + travel * previous, a.y);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        open.frame(vec![Event::PointerMoved(point)]);
        let pressed = open.frame(vec![button(point, true)]);
        assert!(image_present(&pressed, old_id), "press without motion does not invalidate");
        assert!(open.studio.preview_drawing.is_none());
        // A completed, genuinely rendered old sample is waiting for delivery in
        // this very input frame. No worker timing or synthetic image is needed.
        let old = open.session.studio_preview(1060, 324).expect("native old preview");
        let image = egui::ColorImage::from_rgba_premultiplied([old.width as usize, old.height as usize], &old.rgba);
        let (done, rx) = std::sync::mpsc::channel();
        done.send(Some(image)).unwrap();
        open.studio.preview_drawing = Some(CombinedPreviewJob {
            generation: old_generation,
            cancelled: Arc::new(AtomicBool::new(false)),
            result: rx,
        });
        let next = point + vec2(if previous > 0.5 { -25.0 } else { 25.0 }, 0.0);
        let edited = open.frame(vec![Event::PointerMoved(next)]);
        assert_ne!(open.studio.value("preview_size").to_bits(), previous.to_bits(), "actual pointer caused edit");
        assert_ne!(open.studio.preview_generation, old_generation);
        assert!(open.studio.preview.is_none() && open.studio.preview_presented.is_none());
        assert!(open.studio.preview_drawing.is_none(), "obsolete completed channel consumed, not published");
        assert!(!image_present(&edited, old_id), "already installed old image not drawn on the input frame");
        assert!(drawn(&edited, tr("Updating…")).is_some());
        open.frame(vec![button(next, false)]);
        let (new_id, current) = wait_for_current(&mut open);
        assert_ne!(new_id, old_id);
        assert!(!image_present(&current, old_id));
        assert!(image_present(&current, new_id));
        assert!(drawn(&current, tr("Updating…")).is_none());
        open.studio.close(&open.session, false);
        assert_eq!(open.session.saved_brush_library(), before);
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn issue_64_native_stylus_studio_toggle_explicit_keep_cancel() {
        let session = CanvasSession::new(64, 64);
        let plain = session
            .brush_library()
            .into_iter()
            .flat_map(|s| s.brushes)
            .find(|b| b.name == "Round Pen")
            .expect("actual stock Round Pen");
        assert!(session.select_brush_by_id(plain.id));
        let mut open = Open {
            ctx: egui::Context::default(),
            look: Look::default(),
            prefs: crate::prefs::Prefs::default(),
            studio: Studio::default(),
            session,
            time: 0.0,
        };
        crate::look::install_fonts(&open.ctx);
        let stylus = PAGES.iter().position(|p| p.name == "Stylus").unwrap();
        let key = || vec!["pressure_bleed_preserve".to_owned()];
        let hit = |open: &mut Open| {
            open.studio.tab = stylus;
            open.frame(Vec::new());
            let shapes = open.frame(Vec::new());
            fn find(shape: &egui::Shape, clip: Rect) -> Option<Pos2> {
                match shape {
                    egui::Shape::Text(t) if t.galley.text() == tr("Protect full pressure") => {
                        let center = t.pos + t.galley.size() / 2.0;
                        clip.contains(center).then_some(center)
                    }
                    egui::Shape::Vec(all) => all.iter().find_map(|s| find(s, clip)),
                    _ => None,
                }
            }
            let label =
                shapes.iter().find_map(|s| find(&s.shape, s.clip_rect)).expect("actual visible Stylus pressure toggle");
            // Wide Studio uses its exact named settings column; the switch
            // occupies its rightmost 63 points, beside the drawn label.
            pos2(330.0 + SETTINGS_WIDTH - 20.0 - 6.0 - 31.5, label.y)
        };
        open.studio.begin(&open.ctx, &open.session, None);
        assert_eq!(open.session.studio_settings(key()), vec![0.0]);
        let before = open.session.saved_brush_library();
        let at = hit(&mut open);
        open.click(at);
        assert_eq!(open.session.studio_settings(key()), vec![1.0], "actual pointer changes the owner");
        open.studio.close(&open.session, false);
        assert_eq!(open.session.saved_brush_library(), before);
        open.studio.begin(&open.ctx, &open.session, None);
        assert_eq!(open.session.studio_settings(key()), vec![0.0]);
        let at = hit(&mut open);
        open.click(at);
        assert_eq!(open.session.studio_settings(key()), vec![1.0]);
        open.studio.close(&open.session, true);
        open.studio.begin(&open.ctx, &open.session, None);
        assert_eq!(open.session.studio_settings(key()), vec![1.0], "explicit Keep owns the selected mode");
        let at = hit(&mut open);
        open.click(at);
        assert_eq!(open.session.studio_settings(key()), vec![0.0]);
        open.studio.close(&open.session, false);
        open.studio.begin(&open.ctx, &open.session, None);
        assert_eq!(open.session.studio_settings(key()), vec![1.0], "Cancel does not drop the committed mode");
        open.studio.close(&open.session, false);
    }

    #[test]
    fn stroke_lab_native_preview_page_route_opens_without_brush_edits() {
        let mut open = Open {
            ctx: egui::Context::default(),
            look: Look::default(),
            prefs: crate::prefs::Prefs::default(),
            studio: Studio::default(),
            session: CanvasSession::new(64, 64),
            time: 0.0,
        };
        open.studio.begin(&open.ctx.clone(), &open.session, None);
        open.studio.tab = PAGES.iter().position(|p| p.name == "Preview").unwrap();
        let before = open.session.saved_brush_library();
        open.frame(Vec::new());
        let shapes = open.frame(Vec::new());
        let button = drawn(&shapes, "Stroke Conformance Lab").expect("actual Preview page control");
        open.click(button + vec2(12.0, 8.0));
        assert!(open.studio.stroke_lab.is_open());
        // egui Area's first pass is deliberately invisible while sizing.
        // Observe the presented frame, then use only painted and unclipped text
        // centres for real native pointer clicks.
        fn visible(shapes: &[egui::epaint::ClippedShape], words: &str) -> Option<Pos2> {
            fn find(shape: &egui::Shape, words: &str, clip: Rect) -> Option<Pos2> {
                match shape {
                    egui::Shape::Text(t) if t.galley.text() == words => {
                        Some(t.pos + t.galley.size() / 2.0).filter(|&p| clip.contains(p))
                    }
                    egui::Shape::Vec(all) => all.iter().find_map(|s| find(s, words, clip)),
                    _ => None,
                }
            }
            shapes.iter().find_map(|s| find(&s.shape, words, s.clip_rect))
        }
        open.frame(Vec::new());
        let modal = open.frame(Vec::new());
        assert!(visible(&modal, "Run comparison").is_some());
        assert_eq!(open.session.saved_brush_library(), before);
        // The actual ComboBox menu must be above the modal shield, not merely
        // built behind it. Change to an independent recipe via its drawn option.
        open.click(visible(&modal, "Pressure ramp").expect("visible current trace selector"));
        open.frame(Vec::new());
        let recipes = open.frame(Vec::new());
        open.click(visible(&recipes, "Single tap").expect("visible native recipe popup"));
        open.frame(Vec::new());
        let changed = open.frame(Vec::new());
        assert!(visible(&changed, "One contact sample and immediate lift.").is_some());
        assert!(visible(&changed, "Run comparison").is_some());
        let close = visible(&changed, "Close lab").expect("visible close button");
        open.click(close);
        assert!(!open.studio.stroke_lab.is_open());
        assert_eq!(open.session.saved_brush_library(), before);
        open.studio.close(&open.session, false);
    }

    #[test]
    fn the_pad_goes_beside_the_settings_only_in_a_window_wider_than_tall_and_past_1024() {
        for (w, h) in [(1133.0, 744.0), (1200.0, 700.0), (1280.0, 800.0), (1366.0, 1024.0), (1025.0, 768.0)] {
            assert!(side_by_side(w, h), "{w} x {h}");
        }
        // the reference's cut: 1024 across on its side is laid as upright, as is a narrower window
        // on its side, and any window taller than wide
        for (w, h) in
            [(1024.0, 768.0), (1000.0, 600.0), (900.0, 500.0), (744.0, 1133.0), (1200.0, 1300.0), (1100.0, 1100.0)]
        {
            assert!(!side_by_side(w, h), "{w} x {h}");
        }
        // upright, the pad is as measured, but at most 45% of a short window
        assert!((upright_pad_height(1400.0) - 510.0).abs() < 1e-3);
        assert!((upright_pad_height(700.0) - 315.0).abs() < 1e-3);
    }

    #[test]
    fn a_page_scrolls_with_a_pen_dragged_up_it_as_a_touch_or_as_the_mouse_pointer() {
        let open = || {
            let mut open = Open {
                ctx: egui::Context::default(),
                look: Look::default(),
                prefs: crate::prefs::Prefs::default(),
                studio: Studio::default(),
                session: CanvasSession::new(64, 64),
                time: 0.0,
            };
            open.studio.begin(&open.ctx.clone(), &open.session, None);
            // a page longer than the window
            open.studio.tab = PAGES.iter().position(|p| p.name == "Color dynamics").unwrap();
            open.frame(Vec::new());
            open.frame(Vec::new());
            open
        };
        let heading = "Stroke color jitter";
        // How far a 200 point drag on the heading takes it, with or without a detected
        // touch screen.
        let scrolled = |touches: bool, told: bool| {
            let mut open = open();
            if told {
                let mut raw = RawInput::default();
                crate::input::PenTouchScreen::default().tell(&mut raw, true);
                open.frame(raw.events);
            }
            let from = drawn(&open.frame(Vec::new()), heading).unwrap();
            let mut last = Vec::new();
            for events in crate::input::pen_drag(from + vec2(10.0, 8.0), vec2(0.0, -200.0), touches) {
                last = open.frame(events);
            }
            from.y - drawn(&last, heading).unwrap().y
        };
        // the system's pen, which has touched before: its touches drag the page
        let by_touch = scrolled(true, true);
        assert!(by_touch > 150.0, "{by_touch}");
        let by_mouse = scrolled(false, false);
        assert!(by_mouse > 150.0, "mouse drag only moved the page {by_mouse} points");
        let by_pointer = scrolled(false, true);
        assert!(by_pointer > 150.0, "{by_pointer}");
    }

    #[test]
    fn a_dual_brush_s_secondary_card_held_offers_uncombine_which_asks_first() {
        let session = CanvasSession::new(64, 64);
        // in the set of ours from before, whose brushes are no dual brushes
        let ours = session.brush_library().last().unwrap().id;
        // two new brushes of the user's own at its top (ones the app comes with don't combine)
        let [second, first] = [(); 2].map(|()| session.new_brush_by_id(ours).unwrap());
        assert!(session.select_brush_by_id(first) && session.combine_brushes_by_id(first, second));
        let mut open = Open {
            ctx: egui::Context::default(),
            look: Look::default(),
            prefs: crate::prefs::Prefs::default(),
            studio: Studio::default(),
            session,
            time: 0.0,
        };
        open.studio.begin(&open.ctx.clone(), &open.session, None);
        assert!(open.studio.dual);
        open.frame(Vec::new());
        // the cards opened over the studio, as tapping the shown part does
        let at = pos2(8.0, 46.0);
        open.studio.part_cards = Some(at);
        open.frame(Vec::new());
        open.frame(Vec::new());
        // the cards: the first, Combine Mode, the second; no Uncombine row under them
        let second = pos2(at.x + 170.0, at.y + PART_CARD.y + PART_CARD_GAP + COMBINE_ROW + PART_CARD_GAP + 55.0);
        let button = |pressed| Event::PointerButton {
            pos: second,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        open.frame(vec![Event::PointerMoved(second), button(true)]);
        for _ in 0..12 {
            open.frame(Vec::new());
        }
        assert!(open.studio.part_callout.is_none(), "a short hold is still a tap");
        for _ in 0..30 {
            open.frame(Vec::new());
        }
        assert_eq!(open.studio.part_callout, Some(second), "held, the callout comes under the press");
        open.frame(vec![button(false)]);
        assert!(!open.studio.second, "letting go of the hold doesn't show the second");
        // the callout hangs under the press; tapped, it asks before parting the pair
        open.click(pos2(second.x, second.y + CALLOUT_DROP + CALLOUT.y / 2.0));
        assert!(open.studio.uncombine_alert.is_open());
        assert!(open.studio.part_cards.is_none() && open.studio.part_callout.is_none());
        assert!(open.session.studio_is_dual(), "nothing parted before the answer");
    }

    #[test]
    fn a_brush_is_renamed_by_clicking_its_name_on_its_about_page_and_typing() {
        let session = CanvasSession::new(64, 64);
        let mut open = Open {
            ctx: egui::Context::default(),
            look: Look::default(),
            prefs: crate::prefs::Prefs::default(),
            studio: Studio::default(),
            session,
            time: 0.0,
        };
        open.studio.begin(&open.ctx.clone(), &open.session, None);
        let before = open.studio.name.clone();
        assert!(!before.is_empty());
        open.studio.tab = PAGES.len() - 1;
        open.frame(Vec::new());
        open.frame(Vec::new());
        // the name heads the page: its column 20 points in from the settings beside the pages'
        // card, its row 25 down
        let name_at = pos2(330.0 + 20.0 + 8.0 + 12.0, 25.0 + 11.5);
        open.click(name_at);
        assert!(open.studio.renaming.is_some(), "clicking the name opens it for typing");
        open.frame(Vec::new());
        // typed over: the whole name was chosen
        open.frame(vec![Event::Text("Mine".to_owned())]);
        assert_eq!(open.studio.name, "Mine");
        open.frame(vec![Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        open.frame(Vec::new());
        assert!(open.studio.renaming.is_none(), "Return ends the typing");
        open.studio.close(&open.session, true);
        assert_eq!(open.session.current_brush().name, "Mine", "kept with Done (it was {before})");
    }
}
