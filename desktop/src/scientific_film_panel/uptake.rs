//! Independent hypothetical porous ground trials. No canvas/material/brush
//! owner is accessible here; loaded controls are frozen until explicit load.
use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::uptake::{self, Comparison, Ground, Receipt, Surface},
    tr,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Draft {
    surface: Surface,
    grounds: [Ground; 2],
}
impl Default for Draft {
    fn default() -> Self {
        let a = Ground::default();
        Self { surface: Surface::default(), grounds: [a, Ground { permeability: 8, ..a }] }
    }
}
impl Draft {
    fn load(self) -> Result<Comparison, uptake::Error> {
        Comparison::new(self.surface, self.grounds)
    }
}

/// The built-in example is admitted by the same checked core constructor as user drafts.
pub(super) struct UptakePanel(Result<LoadedUptakePanel, uptake::Error>);

impl Default for UptakePanel {
    fn default() -> Self {
        Self(LoadedUptakePanel::try_new())
    }
}

impl UptakePanel {
    pub(super) fn show(&mut self, ui: &mut Ui) {
        match &mut self.0 {
            Ok(panel) => panel.show(ui),
            Err(error) => {
                ui.colored_label(ui.visuals().warn_fg_color, error.to_string());
            }
        }
    }

    #[cfg(test)]
    pub(super) fn evidence(&self) -> Comparison {
        self.0.as_ref().unwrap().evidence()
    }
}

struct LoadedUptakePanel {
    draft: Draft,
    loaded: Draft,
    current: Comparison,
    status: Option<String>,
    #[cfg(test)]
    advance_rect: Option<Rect>,
    #[cfg(test)]
    load_rect: Option<Rect>,
    #[cfg(test)]
    reset_rect: Option<Rect>,
    #[cfg(test)]
    copy_rect: Option<Rect>,
    #[cfg(test)]
    ground_ids: [Option<[egui::Id; 6]>; 2],
}
impl LoadedUptakePanel {
    fn try_new() -> Result<Self, uptake::Error> {
        let draft = Draft::default();
        Ok(Self {
            draft,
            loaded: draft,
            current: draft.load()?,
            status: None,
            #[cfg(test)]
            advance_rect: None,
            #[cfg(test)]
            load_rect: None,
            #[cfg(test)]
            reset_rect: None,
            #[cfg(test)]
            copy_rect: None,
            #[cfg(test)]
            ground_ids: [None; 2],
        })
    }
}
impl LoadedUptakePanel {
    #[cfg(test)]
    fn evidence(&self) -> Comparison {
        self.current
    }
    fn load(&mut self) {
        match self.draft.load() {
            Ok(model) => {
                self.current = model;
                self.loaded = self.draft;
                self.status = Some(tr("Loaded both virtual trials from the same surface stock.").into());
            }
            Err(e) => self.status = Some(format!("{}: {e}", tr("Neither loaded trial changed"))),
        }
    }
    fn advance(&mut self, delta: u32) {
        match self.current.advance(delta) {
            Ok(_) => self.status = None,
            Err(e) => self.status = Some(format!("{}: {e}", tr("Neither virtual trial advanced"))),
        }
    }
    fn reset(&mut self) {
        self.current.reset();
        self.status = None;
    }
    fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Ground uptake · finite capillary supply"));
        ui.small(tr("Compare two ideal porous ground columns under the same finite eligible mobile vehicle and immobile surface stock. All parameters are dimensionless; no measured grounds, pigment migration, calibrated real time or artwork changes."));
        ui.separator();
        ui.strong(tr("Setup draft · identical surface for A and B"));
        ui.horizontal_wrapped(|ui| {
            knob(ui, tr("Eligible mobile vehicle"), &mut self.draft.surface.mobile_vehicle, 0, uptake::MAX_STOCK);
            knob(ui, tr("Fixed surface stock"), &mut self.draft.surface.fixed, 0, uptake::MAX_STOCK);
        });
        ui.small(tr(
            "1024 volume quanta = one virtual unit; the two trials each receive a separate copy of this stock.",
        ));
        let _a = ui.push_id("uptake-a-draft", |ui| {
            egui::CollapsingHeader::new(tr("Ground A · draft"))
                .default_open(true)
                .show(ui, |ui| ground_knobs(ui, &mut self.draft.grounds[0]))
        });
        let _b = ui.push_id("uptake-b-draft", |ui| {
            egui::CollapsingHeader::new(tr("Ground B · draft"))
                .default_open(true)
                .show(ui, |ui| ground_knobs(ui, &mut self.draft.grounds[1]))
        });
        #[cfg(test)]
        {
            self.ground_ids = [_a.inner.body_returned, _b.inner.body_returned];
        }
        ui.horizontal_wrapped(|ui| {
            let load = ui.button(tr("Load both virtual grounds"));
            #[cfg(test)]
            {
                self.load_rect = Some(load.rect);
            }
            if load.clicked() {
                self.load();
            }
            let reset = ui.button(tr("Reset loaded trials to tick 0"));
            #[cfg(test)]
            {
                self.reset_rect = Some(reset.rect);
            }
            if reset.clicked() {
                self.reset();
            }
        });
        if self.draft != self.loaded {
            ui.small(tr("Draft differs from loaded trials. Load explicitly to replace both; advancing still uses the prior parameters."));
        }
        ui.separator();
        ui.strong(tr("Loaded trials · exact virtual time"));
        ui.horizontal_wrapped(|ui| {
            let step = ui.button(tr("Advance 1 tick"));
            #[cfg(test)]
            {
                self.advance_rect = Some(step.rect);
            }
            if step.clicked() {
                self.advance(1);
            }
            if ui.button(tr("Advance 4 ticks")).clicked() {
                self.advance(4);
            }
            if ui.button(tr("Advance 16 ticks")).clicked() {
                self.advance(16);
            }
            if ui.button(tr("Advance 64 ticks")).clicked() {
                self.advance(64);
            }
            if ui.button(tr("Advance 256 ticks")).clicked() {
                self.advance(256);
            }
            ui.monospace(format!("{} {} / {}", tr("Ticks"), self.current.ticks(), uptake::MAX_TICKS));
            let copy = ui.button(tr("Copy loaded trials data (TSV)"));
            #[cfg(test)]
            {
                self.copy_rect = Some(copy.rect);
            }
            if copy.clicked() {
                ui.ctx().copy_text(loaded_receipt(self.current));
            }
        });
        if let Some(status) = &self.status {
            ui.label(status);
        }
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(VEHICLE, tr("Vehicle from surface"));
            ui.colored_label(FIXED, tr("Fixed surface stock"));
            ui.colored_label(PREFILL, tr("Initial pore liquid"));
        });
        ui.small(tr("Surface amount bars use a common loaded-stock scale; pore sections use each actual loaded depth, with the front fraction drawn from the surface downward. Colors identify inventory, not pigment color."));
        ui.small(tr("Whole-quantum pore capacity can be reached before the front fills the geometric depth."));
        let model = self.current;
        let surface = model.surface();
        let [a, b] = model.current();
        let grounds = model.grounds();
        receipt(ui, tr("Ground A"), grounds[0], a, surface);
        ui.separator();
        receipt(ui, tr("Ground B"), grounds[1], b, surface);
        ui.separator();
        ui.label(format!(
            "{} {:+}",
            tr("Difference in absorbed vehicle · A minus B"),
            i64::from(a.ground_from_surface) - i64::from(b.ground_from_surface)
        ));
        curve(ui, model);
        ui.small(tr("Darcy/Washburn sharp-front illustration: absorbed amount grows with a square-root law until finite supply or pore capacity intervenes. No evaporation, gravity, swelling, viscosity changes, permeability evolution, real sizing recipe or deeper support transport."));
    }
}
fn knob(ui: &mut Ui, label: &str, value: &mut u32, min: u32, max: u32) -> egui::Id {
    ui.label(label);
    ui.add(egui::DragValue::new(value).range(min..=max).speed(1.)).id
}
fn ground_knobs(ui: &mut Ui, g: &mut Ground) -> [egui::Id; 6] {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Illustrative presets"));
        if ui.small_button(tr("Open")).clicked() {
            *g = Ground::default();
        }
        if ui.small_button(tr("Resistive size")).clicked() {
            *g = Ground { permeability: 8, ..Ground::default() };
        }
        if ui.small_button(tr("Closed size")).clicked() {
            *g = Ground { permeability: 0, ..Ground::default() };
        }
        if ui.small_button(tr("Low suction")).clicked() {
            *g = Ground { suction: 64, ..Ground::default() };
        }
        if ui.small_button(tr("Prefilled")).clicked() {
            *g = Ground { prefill: 512, ..Ground::default() };
        }
    });
    let [depth, porosity, permeability] = ui
        .horizontal_wrapped(|ui| {
            [
                knob(ui, tr("Depth × 1024"), &mut g.thickness, uptake::MIN_THICKNESS, uptake::MAX_THICKNESS),
                knob(ui, tr("Porosity × 1024"), &mut g.porosity, uptake::MIN_POROSITY, uptake::ONE),
                knob(ui, tr("Permeability × 1024"), &mut g.permeability, 0, uptake::ONE),
            ]
        })
        .inner;
    let [suction, viscosity, prefill] = ui
        .horizontal_wrapped(|ui| {
            [
                knob(ui, tr("Capillary suction × 1024"), &mut g.suction, 0, uptake::ONE),
                knob(ui, tr("Viscosity × 1024"), &mut g.viscosity, uptake::MIN_VISCOSITY, uptake::MAX_VISCOSITY),
                knob(ui, tr("Initial pore liquid"), &mut g.prefill, 0, uptake::MAX_THICKNESS),
            ]
        })
        .inner;
    match g.capacity() {
        Ok(c) => {
            ui.small(format!(
                "{} {} · {}",
                tr("Whole-quantum pore capacity"),
                c,
                tr("Presets are virtual, not measured substrate types.")
            ));
        }
        Err(e) => {
            ui.small(format!("{}: {e}", tr("Invalid draft")));
        }
    }
    [depth, porosity, permeability, suction, viscosity, prefill]
}

/// Exact loaded setup and current stocks only, not the editable draft or
/// plotted future horizon. Preserve the unreduced integer ratios so whole
/// volume-quantum capacity and geometric front depth cannot be conflated.
fn loaded_receipt(model: Comparison) -> String {
    let surface = model.surface();
    let mut out = format!(
        "Ground uptake loaded snapshot (virtual quantities)\nTicks\t{}\nStarting eligible mobile vehicle\t{}\nStarting fixed surface stock\t{}\nVolume quanta per virtual unit\t{}\nGround\tDepth Q10\tPorosity Q10\tPermeability Q10\tSuction Q10\tViscosity Q10\tInitial pore liquid\tNominal capacity numerator\tNominal capacity denominator\tWhole-quantum capacity\tSurface mobile\tFixed surface stock\tAbsorbed surface vehicle\tTotal pore liquid\tVehicle total\tFront Q10 depth numerator\tFront Q10 depth denominator\tFront fraction numerator\tFront fraction denominator\tWhole-quantum capacity reached\tSurface supply exhausted\tNo capillary drive\n", // i18n: literal — canonical receipt headings.
        model.ticks(),
        surface.mobile_vehicle,
        surface.fixed,
        uptake::ONE,
    );
    for ((name, g), r) in ["A", "B"].into_iter().zip(model.grounds()).zip(model.current()) {
        let nominal_capacity_numerator = g.thickness * g.porosity;
        let front_numerator = r.ground_total() * uptake::ONE;
        // All products fit u32 by the existing admitted 4096×1024 bounds.
        out.push_str(name);
        for value in [
            g.thickness,
            g.porosity,
            g.permeability,
            g.suction,
            g.viscosity,
            r.ground_initial,
            nominal_capacity_numerator,
            uptake::ONE,
            r.ground_capacity,
            r.surface_mobile,
            r.surface_fixed,
            r.ground_from_surface,
            r.ground_total(),
            r.vehicle_total(),
            front_numerator,
            g.porosity,
            front_numerator,
            nominal_capacity_numerator,
        ] {
            out.push('\t');
            out.push_str(&value.to_string());
        }
        out.push_str(&format!("\t{}\t{}\t{}\n", r.pore_full(), r.source_empty(), r.no_capillary_drive));
    }
    out
}

const VEHICLE: Color32 = Color32::from_rgb(222, 164, 84);
const FIXED: Color32 = Color32::from_rgb(140, 147, 163);
const PREFILL: Color32 = Color32::from_rgb(116, 156, 205);
const CURVE_A: Color32 = Color32::from_rgb(225, 155, 77);
const CURVE_B: Color32 = Color32::from_rgb(107, 190, 169);
fn receipt(ui: &mut Ui, label: &str, g: Ground, r: Receipt, s: Surface) {
    ui.strong(label);
    ui.small(format!(
        "{} {:.3} · {} {:.3} · {} {:.3} · {} {:.3} · {} {:.3}",
        tr("Loaded depth"),
        f64::from(g.thickness) / 1024.,
        tr("φ"),
        f64::from(g.porosity) / 1024.,
        tr("k"),
        f64::from(g.permeability) / 1024.,
        tr("P"),
        f64::from(g.suction) / 1024.,
        tr("μ"),
        f64::from(g.viscosity) / 1024.
    ));
    ui.monospace(format!(
        "{} {} · {} {} · {} {}",
        tr("Surface mobile"),
        r.surface_mobile,
        tr("Fixed"),
        r.surface_fixed,
        tr("Absorbed"),
        r.ground_from_surface
    ));
    ui.monospace(format!(
        "{} {} · {} {} / {}",
        tr("Initial pore liquid"),
        r.ground_initial,
        tr("Pore filled"),
        r.ground_total(),
        r.ground_capacity
    ));
    ui.label(format!(
        "{} {:.4} · {} {} / {}",
        tr("Virtual front depth"),
        r.front_depth_q() / 1024.,
        tr("Vehicle total"),
        r.vehicle_total(),
        s.mobile_vehicle + r.ground_initial
    ));
    ui.horizontal_wrapped(|ui| {
        if r.no_capillary_drive {
            ui.label(tr("No capillary drive"));
        }
        if r.source_empty() {
            ui.label(tr("Surface supply exhausted"));
        }
        if r.pore_full() {
            ui.label(tr("Whole-quantum capacity reached"));
        }
        if !r.no_capillary_drive && !r.source_empty() && !r.pore_full() {
            ui.label(tr("Remaining mobile supply and pore room"));
        }
    });
    let width = ui.available_width().clamp(1., 480.);
    let (bar, _) = ui.allocate_exact_size(vec2(width, 12.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(bar, 1., ui.visuals().extreme_bg_color);
    let initial_surface = (s.mobile_vehicle + s.fixed).max(1) as f32;
    let x = bar.left() + bar.width() * r.surface_fixed as f32 / initial_surface;
    let x2 = (x + bar.width() * r.surface_mobile as f32 / initial_surface).min(bar.right());
    if r.surface_fixed > 0 {
        painter.rect_filled(Rect::from_min_max(bar.min, pos2(x, bar.bottom())), 0., FIXED);
    }
    if r.surface_mobile > 0 {
        painter.rect_filled(Rect::from_min_max(pos2(x, bar.top()), pos2(x2, bar.bottom())), 0., VEHICLE);
    }
    let (section, response) = ui.allocate_exact_size(vec2(width, 65.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(section, 2., ui.visuals().extreme_bg_color);
    let initial_fraction =
        (f64::from(r.ground_initial) * 1024. / f64::from(g.porosity) / f64::from(g.thickness)) as f32;
    let initial_y = section.top() + section.height() * initial_fraction;
    let front_y = (section.top() + section.height() * r.front_fraction() as f32).min(section.bottom());
    if r.ground_initial > 0 {
        painter.rect_filled(Rect::from_min_max(section.min, pos2(section.right(), initial_y)), 0., PREFILL);
    }
    if r.ground_from_surface > 0 {
        painter.rect_filled(
            Rect::from_min_max(pos2(section.left(), initial_y), pos2(section.right(), front_y)),
            0.,
            VEHICLE,
        );
    }
    painter.line_segment(
        [pos2(section.left(), front_y), pos2(section.right(), front_y)],
        Stroke::new(1., ui.visuals().text_color()),
    );
    response.on_hover_text(format!(
        "{} {:.3}% · {} {:.4}",
        tr("Front fraction of loaded depth"),
        100. * r.front_fraction(),
        tr("Loaded depth"),
        f64::from(g.thickness) / 1024.
    ));
}
fn curve(ui: &mut Ui, model: Comparison) {
    let horizon = model.ticks().max(64);
    let max = model.surface().mobile_vehicle.max(1) as f32;
    ui.strong(tr("Calculated square-root uptake paths"));
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(CURVE_A, tr("Ground A"));
        ui.colored_label(CURVE_B, tr("Ground B"));
        ui.label(tr("Vertical line: current trial tick"));
    });
    ui.small(format!(
        "{} 0–{} · {} 0–{}",
        tr("Model ticks"),
        horizon,
        tr("Absorbed surface quanta"),
        model.surface().mobile_vehicle
    ));
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 480.), 95.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 2., ui.visuals().extreme_bg_color);
    let plot = |tick: u32, q: u32| {
        pos2(rect.left() + rect.width() * tick as f32 / horizon as f32, rect.bottom() - rect.height() * q as f32 / max)
    };
    let mut prior = [plot(0, 0); 2];
    for i in 1..=64u32 {
        let t = horizon * i / 64;
        let Ok(values) = model.at(t) else { return };
        for ((previous, value), color) in prior.iter_mut().zip(values).zip([CURVE_A, CURVE_B]) {
            let next = plot(t, value.ground_from_surface);
            painter.line_segment([*previous, next], Stroke::new(1.5, color));
            *previous = next;
        }
    }
    let tick = model.ticks();
    let x = plot(tick, 0).x;
    painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1., ui.visuals().text_color()));
    for (r, color) in model.current().into_iter().zip([CURVE_A, CURVE_B]) {
        painter.circle_filled(plot(tick, r.ground_from_surface), 2.5, color);
    }
    ui.small(tr("The plot includes a calculated reference horizon and never advances the loaded trials. Current numbers above are exact whole quanta."));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_ground_uptake_exact_127_128_capacity_front_copy_and_atomic_refusal() {
        use egui::accesskit::{Action, ActionData, ActionRequest, TreeId};
        use egui::{Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput};
        let mut panel = LoadedUptakePanel::try_new().unwrap();
        let ctx = egui::Context::default();
        crate::look::install_fonts_now(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1300., 1800.));
        let mut time = 0.;
        let mut frame = |p: &mut LoadedUptakePanel, events: Vec<Event>| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click = |p: &mut LoadedUptakePanel,
                     which: fn(&LoadedUptakePanel) -> Option<Rect>,
                     frame: &mut dyn FnMut(&mut LoadedUptakePanel, Vec<Event>) -> FullOutput| {
            frame(p, vec![]);
            let at = which(p).expect("actual uptake widget").center();
            assert!(screen.contains(at));
            let pointer = |pressed| {
                vec![
                    Event::PointerMoved(at),
                    Event::PointerButton {
                        pos: at,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]
            };
            frame(p, pointer(true));
            frame(p, pointer(false))
        };
        let set = |p: &mut LoadedUptakePanel,
                   ground: usize,
                   field: usize,
                   value: u32,
                   frame: &mut dyn FnMut(&mut LoadedUptakePanel, Vec<Event>) -> FullOutput| {
            frame(p, vec![]);
            let id = p.ground_ids[ground].expect("actual expanded ground numeric controls")[field];
            frame(
                p,
                vec![Event::AccessKitActionRequest(ActionRequest {
                    action: Action::SetValue,
                    target_tree: TreeId::ROOT,
                    target_node: id.accesskit_id(),
                    data: Some(ActionData::NumericValue(f64::from(value))),
                })],
            );
        };
        let copy = |p: &mut LoadedUptakePanel,
                    frame: &mut dyn FnMut(&mut LoadedUptakePanel, Vec<Event>) -> FullOutput| {
            let out = click(p, |p| p.copy_rect, frame);
            let copied: Vec<_> = out
                .platform_output
                .commands
                .into_iter()
                .filter_map(|c| match c {
                    OutputCommand::CopyText(text) => Some(text),
                    _ => None,
                })
                .collect();
            assert_eq!(copied.len(), 1, "actual native Copy emits one receipt");
            assert_eq!(copied[0], loaded_receipt(p.current));
            copied.into_iter().next().unwrap()
        };
        // Independent exact receipt rows: nominal pore volume numerator is
        // depth*16, denominator 1024; front Q10 is m*1024/16, not capacity
        // ratio or visually rounded depth. Equality drive admits a second
        // quantum on the 128 column alone after the first tick.
        let check_receipt = |text: &str, tick: u32, depths: [u32; 2]| {
            let mut lines = text.lines();
            assert_eq!(lines.next(), Some("Ground uptake loaded snapshot (virtual quantities)"));
            assert_eq!(lines.next(), Some(format!("Ticks\t{tick}").as_str()));
            assert_eq!(lines.next(), Some("Starting eligible mobile vehicle\t800"));
            assert_eq!(lines.next(), Some("Starting fixed surface stock\t400"));
            assert_eq!(lines.next(), Some("Volume quanta per virtual unit\t1024"));
            let headings = lines.next().unwrap().split('\t').collect::<Vec<_>>();
            assert_eq!(headings.len(), 22);
            assert_eq!(
                &headings[7..10],
                ["Nominal capacity numerator", "Nominal capacity denominator", "Whole-quantum capacity"]
            );
            assert_eq!(
                &headings[15..19],
                [
                    "Front Q10 depth numerator",
                    "Front Q10 depth denominator",
                    "Front fraction numerator",
                    "Front fraction denominator"
                ]
            );
            for (name, depth) in ["A", "B"].into_iter().zip(depths) {
                let row = lines.next().unwrap().split('\t').collect::<Vec<_>>();
                assert_eq!(row.len(), headings.len());
                assert_eq!(row[0], name);
                let (capacity, absorbed) = if depth == 127 { (1, 0) } else { (2, u32::from(tick != 0)) };
                let pore = 1 + absorbed;
                assert_eq!(
                    row[1..19].iter().map(|s| s.parse::<u32>().unwrap()).collect::<Vec<_>>(),
                    [
                        depth,
                        16,
                        1,
                        96,
                        1024,
                        1,
                        depth * 16,
                        1024,
                        capacity,
                        800 - absorbed,
                        400,
                        absorbed,
                        pore,
                        801,
                        pore * 1024,
                        16,
                        pore * 1024,
                        depth * 16,
                    ]
                );
                assert_eq!(row[19], if pore == capacity { "true" } else { "false" });
                assert_eq!(&row[20..], ["false", "false"]);
            }
            assert!(lines.next().is_none());
        };
        fn inspect(shape: &egui::Shape, clip: Rect, pre: &mut Vec<Rect>, vehicle: &mut Vec<Rect>) {
            match shape {
                egui::Shape::Rect(r) if clip.contains_rect(r.rect) => {
                    if r.fill == PREFILL {
                        pre.push(r.rect);
                    }
                    if r.fill == VEHICLE {
                        vehicle.push(r.rect);
                    }
                }
                egui::Shape::Vec(v) => {
                    for s in v {
                        inspect(s, clip, pre, vehicle);
                    }
                }
                _ => {}
            }
        }
        let sections = |out: &FullOutput| {
            let (mut pre, mut vehicle) = (Vec::new(), Vec::new());
            for s in &out.shapes {
                inspect(&s.shape, s.clip_rect, &mut pre, &mut vehicle);
            }
            pre.sort_by(|a, b| a.top().total_cmp(&b.top()));
            (pre, vehicle)
        };
        for _ in 0..4 {
            frame(&mut panel, vec![]);
        }
        for (ground, depth) in [127_u32, 128].into_iter().enumerate() {
            for (field, value) in [depth, 16, 1, 96, 1024, 1].into_iter().enumerate() {
                set(&mut panel, ground, field, value, &mut frame);
            }
        }
        let a = Ground { thickness: 127, porosity: 16, permeability: 1, suction: 96, viscosity: 1024, prefill: 1 };
        let b = Ground { thickness: 128, ..a };
        assert_eq!(panel.draft.grounds, [a, b]);
        click(&mut panel, |p| p.load_rect, &mut frame);
        assert_eq!(panel.current.grounds(), [a, b]);
        assert_eq!(panel.current.ticks(), 0);
        let seed = panel.current;
        let zero = copy(&mut panel, &mut frame);
        check_receipt(&zero, 0, [127, 128]);
        let out = frame(&mut panel, vec![]);
        let (prefill, vehicle) = sections(&out);
        assert_eq!(prefill.len(), 2);
        assert!((prefill[0].height() - 65. * 64. / 127.).abs() < 0.001);
        assert!((prefill[1].height() - 32.5).abs() < 0.001);
        assert!(vehicle.iter().all(|r| r.height() <= 20.), "no source-origin pore liquid at tick zero");

        let out = click(&mut panel, |p| p.advance_rect, &mut frame);
        assert_eq!(panel.current.ticks(), 1);
        assert_eq!(panel.current.current().map(|r| r.ground_from_surface), [0, 1]);
        assert_eq!(panel.current.current().map(|r| r.front_depth_q()), [64., 128.]);
        let (prefill, vehicle) = sections(&out);
        assert_eq!(prefill.len(), 2);
        assert!((prefill[0].height() - 65. * 64. / 127.).abs() < 0.001);
        assert!((prefill[1].height() - 32.5).abs() < 0.001);
        let source_contact: Vec<_> = vehicle.iter().filter(|r| r.height() > 20.).collect();
        assert_eq!(source_contact.len(), 1, "only B receives a visible pore-origin segment");
        assert!((source_contact[0].top() - prefill[1].bottom()).abs() < 0.001);
        assert!((source_contact[0].height() - 32.5).abs() < 0.001);
        let one = copy(&mut panel, &mut frame);
        check_receipt(&one, 1, [127, 128]);

        // Real native draft input/refusal: 2 prefill fits 128 but not
        // 127. Neither current trial nor its exact receipt may be replaced.
        set(&mut panel, 0, 5, 2, &mut frame);
        assert_eq!(panel.draft.grounds[0].prefill, 2);
        let loaded = panel.current;
        click(&mut panel, |p| p.load_rect, &mut frame);
        assert!(panel.status.as_deref().unwrap().contains(tr("Neither loaded trial changed")));
        assert_eq!(panel.current, loaded);
        assert_eq!(panel.loaded.grounds, [a, b]);
        assert_eq!(copy(&mut panel, &mut frame), one);
        click(&mut panel, |p| p.advance_rect, &mut frame);
        assert_eq!(panel.current.current(), loaded.current());
        check_receipt(&copy(&mut panel, &mut frame), 2, [127, 128]);

        // Reset uses the admitted seed even while the draft is refused.
        click(&mut panel, |p| p.reset_rect, &mut frame);
        assert_eq!(panel.current, seed);
        assert_eq!(copy(&mut panel, &mut frame), zero);
        // Correct draft and swap only the loaded depths. Real Load followed
        // by Advance exchanges the actual recipient, not merely the labels.
        set(&mut panel, 0, 5, 1, &mut frame);
        set(&mut panel, 0, 0, 128, &mut frame);
        set(&mut panel, 1, 0, 127, &mut frame);
        click(&mut panel, |p| p.load_rect, &mut frame);
        assert_eq!(panel.current.grounds(), [b, a]);
        assert_eq!(panel.current.ticks(), 0);
        check_receipt(&copy(&mut panel, &mut frame), 0, [128, 127]);
        click(&mut panel, |p| p.advance_rect, &mut frame);
        assert_eq!(panel.current.current().map(|r| r.ground_from_surface), [1, 0]);
        check_receipt(&copy(&mut panel, &mut frame), 1, [128, 127]);
    }

    #[test]
    fn actual_ground_uptake_panel_native_click_keeps_loaded_inputs_and_refuses_invalid_pair() {
        let mut panel = LoadedUptakePanel::try_new().unwrap();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(820., 1600.));
        let mut time = 0.;
        let mut run = |panel: &mut LoadedUptakePanel, events: Vec<egui::Event>| {
            time += 1. / 60.;
            let mut output = ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() },
                |ui| panel.show(ui),
            );
            // This input-only fixture intentionally has no GPU painter.
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
        };
        let click = |panel: &mut LoadedUptakePanel,
                     which: fn(&LoadedUptakePanel) -> Option<Rect>,
                     run: &mut dyn FnMut(&mut LoadedUptakePanel, Vec<egui::Event>)| {
            let at = which(panel).unwrap().center();
            let pointer = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            run(panel, vec![egui::Event::PointerMoved(at)]);
            run(panel, vec![pointer(true)]);
            run(panel, vec![pointer(false)]);
        };
        run(&mut panel, vec![]);
        run(&mut panel, vec![]);
        let initial = panel.current;
        click(&mut panel, |p| p.advance_rect, &mut run);
        assert_eq!(panel.current.ticks(), 1);
        assert_eq!(panel.current.current().map(|r| r.ground_from_surface), [256, 64]);
        panel.draft.grounds[0].permeability = 0;
        run(&mut panel, vec![]);
        click(&mut panel, |p| p.advance_rect, &mut run);
        assert_eq!(panel.current.current(), initial.at(2).unwrap());
        let advanced = panel.current;
        panel.draft.grounds[1].prefill = 1025;
        run(&mut panel, vec![]);
        click(&mut panel, |p| p.load_rect, &mut run);
        assert!(panel.status.as_deref().unwrap().contains("Neither loaded trial changed"));
        assert_eq!(panel.current, advanced);
        assert_eq!(panel.loaded, Draft::default());
        panel.draft.grounds[1].prefill = 300;
        panel.draft.grounds[1].permeability = 128;
        run(&mut panel, vec![]);
        click(&mut panel, |p| p.load_rect, &mut run);
        assert_eq!(panel.current.ticks(), 0);
        let loaded = panel.current;
        click(&mut panel, |p| p.advance_rect, &mut run);
        let [a, b] = panel.current.current();
        assert!(a.no_capillary_drive);
        assert_eq!(a.surface_mobile, 800);
        assert_eq!(b.ground_initial, 300);
        assert_eq!(b.ground_from_surface, 94);
        assert_eq!(b.surface_fixed, 400);
        assert_eq!(b.vehicle_total(), 1100);
        click(&mut panel, |p| p.reset_rect, &mut run);
        assert_eq!(panel.current, loaded);
    }
}
