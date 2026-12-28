//! Optional, read-only geometry of the exact Paper/Tooth height map.
use super::{gray_image, short_hash};
use egui::{Sense, Stroke, TextureHandle, TextureOptions, Ui, pos2, vec2};
use menrva_core::{
    paper_tooth::{
        CELLS, Fingerprint, Map, SIDE,
        surface_partition::{self as study, Comparison, Curve, MAX_CUT, Partition},
    },
    tr,
};

struct Ready {
    key: (Fingerprint, u16),
    result: Comparison,
    actual: TextureHandle,
    control: TextureHandle,
}

pub(super) struct SurfacePartitionPanel {
    enabled: bool,
    cut: u16,
    curve: Option<Curve>,
    ready: Option<Ready>,
    #[cfg(test)]
    rebuilds: [usize; 2],
    #[cfg(test)]
    buttons: [Option<egui::Rect>; 4],
}
impl Default for SurfacePartitionPanel {
    fn default() -> Self {
        Self {
            enabled: false,
            cut: 128,
            curve: None,
            ready: None,
            #[cfg(test)]
            rebuilds: [0, 0],
            #[cfg(test)]
            buttons: [None; 4],
        }
    }
}
impl SurfacePartitionPanel {
    fn refresh(&mut self, ctx: &egui::Context, map: &Map) -> Result<(), menrva_core::paper_tooth::Error> {
        let hash = map.fingerprint();
        if self.curve.as_ref().is_none_or(|c| c.source != hash) {
            self.curve = Some(study::curve(map)?);
            #[cfg(test)]
            {
                self.rebuilds[0] += 1;
            }
        }
        let key = (hash, self.cut);
        if self.ready.as_ref().is_none_or(|r| r.key != key) {
            let result = study::compare(map, self.cut)?;
            let current = gray_image(&result.actual.mask);
            let ranked = gray_image(&result.rank_bands.mask);
            let (actual, control) = if let Some(mut old) = self.ready.take() {
                old.actual.set(current, TextureOptions::NEAREST);
                old.control.set(ranked, TextureOptions::NEAREST);
                (old.actual, old.control)
            } else {
                (
                    ctx.load_texture("paper height partition actual", current, TextureOptions::NEAREST), // i18n: literal
                    ctx.load_texture("paper height partition rank control", ranked, TextureOptions::NEAREST), // i18n: literal
                )
            };
            self.ready = Some(Ready { key, result, actual, control });
            #[cfg(test)]
            {
                self.rebuilds[1] += 1;
            }
        }
        Ok(())
    }

    pub(super) fn show(&mut self, ui: &mut Ui, map: &Map) {
        let toggle = ui.checkbox(&mut self.enabled, tr("Explore surface islands (geometric study)"));
        #[cfg(test)]
        {
            self.buttons[0] = Some(toggle.rect);
        }
        if !self.enabled {
            self.curve = None;
            self.ready = None;
            return;
        }
        ui.small(tr("One rigid numerical height cut through the selected support map, independent of pressure, paint, stroke, absorption and fibers. White means at or above the cut; black means below. No real contact force or physical height is inferred."));
        ui.small(format!("{} · SHA-256 {}…", tr("Study height source"), short_hash(map.fingerprint())));
        ui.add(egui::Slider::new(&mut self.cut, 0..=MAX_CUT).text(tr("Height cut code")));
        ui.horizontal_wrapped(|ui| {
            for (i, (cut, name)) in
                [(0, tr("All upper")), (128, tr("Mid cut")), (MAX_CUT, tr("None upper"))].into_iter().enumerate()
            {
                let r = ui.button(name);
                #[cfg(test)]
                {
                    self.buttons[i + 1] = Some(r.rect);
                }
                #[cfg(not(test))]
                let _ = i;
                if r.clicked() {
                    self.cut = cut;
                }
            }
        });
        if self.refresh(ui.ctx(), map).is_err() {
            self.curve = None;
            self.ready = None;
            ui.colored_label(ui.visuals().warn_fg_color, tr("Invalid surface height source or cut."));
            return;
        }
        let (Some(c), Some(r)) = (&self.curve, &self.ready) else {
            return;
        };
        ui.strong(tr("Cumulative upper-area curve"));
        ui.small(tr("Height cut: 0 to 256 · upper-cell fraction: 0 to 100%. The step at each code includes every tied sample; the endpoint 256 is above all possible codes."));
        chart(ui, c, self.cut);
        ui.label(format!(
            "{}: {} / {} ({:.2}%)",
            tr("Upper area"),
            r.result.actual.upper.cells,
            CELLS,
            f64::from(r.result.actual.upper.cells) * 100. / CELLS as f64
        ));
        ui.small(tr("Both views below have exactly the same complete height histogram and upper-area curve. The second is a synthetic rank arrangement, not a second paper or a modified source."));
        let side = ((ui.available_width() - 12.) / 2.).clamp(64., 192.);
        ui.horizontal_wrapped(|ui| {
            tile(ui, tr("Actual height arrangement"), &r.actual, side);
            tile(ui, tr("Same-height rank bands"), &r.control, side);
        });
        table(ui, &r.result.actual, &r.result.rank_bands);
        ui.small(tr("An island is a four-neighbor region, without diagonal joins or wrapping. Unlike x/y pairs count internal adjacent cells of different classes, not physical perimeter length or fiber direction."));
        ui.small(tr("Identical area can produce very different broken-mark patterns. This is a geometric control, not a scumble or print simulation, material dose, measured porosity, stiffness or paint transfer prediction."));
        ui.hyperlink_to(
            tr("Paper roughness and spatial complexity · Lee et al. (2025)"),
            "https://doi.org/10.3390/fractalfract9020123",
        );
        ui.hyperlink_to(
            tr("Surface-dependent ink transfer · Oittinen and Saarelma (1993)"),
            "https://www.imaging.org/common/uploaded%20files/pdfs/Papers/1996/RP-0-66/2177.pdf",
        );
    }
}

fn chart(ui: &mut Ui, c: &Curve, cut: u16) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 420.), 100.), Sense::hover());
    let painter = ui.painter_at(r);
    painter.rect_filled(r, 1., ui.visuals().extreme_bg_color);
    let x = |h: u16| r.left() + r.width() * f32::from(h) / f32::from(MAX_CUT);
    let y = |count: u32| r.bottom() - r.height() * count as f32 / CELLS as f32;
    let ink = Stroke::new(1., ui.visuals().text_color());
    for h in 0..MAX_CUT {
        let a = y(c.upper[usize::from(h)]);
        let b = y(c.upper[usize::from(h + 1)]);
        painter.line_segment([pos2(x(h), a), pos2(x(h + 1), a)], ink);
        painter.line_segment([pos2(x(h + 1), a), pos2(x(h + 1), b)], ink);
    }
    let cut_x = x(cut);
    let marker = ui.visuals().selection.stroke.color;
    painter.line_segment([pos2(cut_x, r.top()), pos2(cut_x, r.bottom())], Stroke::new(1.5, marker));
    painter.circle_filled(pos2(cut_x, y(c.upper[usize::from(cut)])), 3., marker);
}
fn tile(ui: &mut Ui, label: &str, texture: &TextureHandle, side: f32) {
    ui.vertical(|ui| {
        ui.strong(label);
        ui.add(egui::Image::new((texture.id(), vec2(side, side))));
    });
}

fn table(ui: &mut Ui, a: &Partition, b: &Partition) {
    egui::Grid::new("paper-surface-partition-counts").striped(true).show(ui, |ui| {
        ui.label(tr("Exact tile counts"));
        ui.strong(tr("Actual"));
        ui.strong(tr("Rank bands"));
        ui.end_row();
        for (label, first, second) in [
            (tr("Upper cells"), a.upper.cells, b.upper.cells),
            (tr("Lower cells"), a.lower.cells, b.lower.cells),
            (tr("Upper islands"), a.upper.components, b.upper.components),
            (tr("Lower islands"), a.lower.components, b.lower.components),
            (tr("Largest upper island"), a.upper.largest, b.upper.largest),
            (tr("Largest lower island"), a.lower.largest, b.lower.largest),
            (tr("Unlike x pairs"), a.unlike[0], b.unlike[0]),
            (tr("Unlike y pairs"), a.unlike[1], b.unlike[1]),
        ] {
            ui.label(label);
            ui.monospace(first.to_string());
            ui.monospace(second.to_string());
            ui.end_row();
        }
    });
    ui.small(format!("{} · {} × {}", tr("Fixed finite tile"), SIDE, SIDE));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};
    use menrva_core::paper_tooth::{Field, Preset};

    fn frame(ctx: &Context, panel: &mut SurfacePartitionPanel, map: &Map, events: Vec<Event>) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 1100.))),
            events,
            ..Default::default()
        };
        let mut out = ctx.clone().run_ui(raw, |ui| panel.show(ui, map));
        out.textures_delta.clear();
    }
    fn click(ctx: &Context, panel: &mut SurfacePartitionPanel, map: &Map, index: usize) {
        let pos = panel.buttons[index].unwrap().center();
        frame(ctx, panel, map, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                ctx,
                panel,
                map,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
                ],
            );
        }
        frame(ctx, panel, map, vec![]);
    }
    #[test]
    fn paper_surface_partition_native_opt_in_exact_source_and_cache() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut panel = SurfacePartitionPanel::default();
        let before = Map::synthetic(Preset::Uniform, Field::Height);
        frame(&ctx, &mut panel, &before, vec![]);
        frame(&ctx, &mut panel, &before, vec![]);
        assert!(panel.curve.is_none() && panel.ready.is_none());
        assert_eq!(panel.rebuilds, [0, 0]);
        click(&ctx, &mut panel, &before, 0);
        assert!(panel.enabled);
        assert_eq!(panel.rebuilds, [1, 1]);
        assert_eq!(panel.ready.as_ref().unwrap().result.actual.upper.cells, CELLS as u32);
        let texture_ids = {
            let r = panel.ready.as_ref().unwrap();
            (r.actual.id(), r.control.id())
        };
        click(&ctx, &mut panel, &before, 3);
        assert_eq!(panel.cut, MAX_CUT);
        assert_eq!(panel.ready.as_ref().unwrap().result.actual.upper.cells, 0);
        assert_eq!(panel.rebuilds, [1, 2]);
        click(&ctx, &mut panel, &before, 1);
        assert_eq!(panel.cut, 0);
        assert_eq!(panel.ready.as_ref().unwrap().result.actual.upper.cells, CELLS as u32);
        click(&ctx, &mut panel, &before, 2);
        assert_eq!(panel.cut, 128);
        assert_eq!(panel.rebuilds, [1, 4]);
        let other = Map::synthetic(Preset::Woven, Field::Height);
        frame(&ctx, &mut panel, &other, vec![]);
        assert_eq!(panel.rebuilds, [2, 5]);
        assert_eq!(panel.curve.as_ref().unwrap().source, other.fingerprint());
        let r = panel.ready.as_ref().unwrap();
        assert_eq!(r.key, (other.fingerprint(), 128));
        assert_eq!((r.actual.id(), r.control.id()), texture_ids);
        assert_eq!(r.result, study::compare(&other, 128).unwrap());
        frame(&ctx, &mut panel, &other, vec![]);
        assert_eq!(panel.rebuilds, [2, 5]);
        click(&ctx, &mut panel, &other, 0);
        assert!(!panel.enabled && panel.curve.is_none() && panel.ready.is_none());
        assert_eq!(panel.rebuilds, [2, 5]);
        assert_eq!(before, Map::synthetic(Preset::Uniform, Field::Height));
        assert_eq!(other, Map::synthetic(Preset::Woven, Field::Height));
    }
}
