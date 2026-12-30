//! Optional, read-only geometry of the exact Paper/Tooth height map.
use super::{gray_image, short_hash};
use egui::{Sense, Stroke, TextureHandle, TextureOptions, Ui, pos2, vec2};
use menrva_core::{
    paper_tooth::{
        CELLS, Error, Field, Fingerprint, Map, SIDE,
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
    #[cfg(test)]
    chart_rect: Option<egui::Rect>,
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
            #[cfg(test)]
            chart_rect: None,
        }
    }
}
impl SurfacePartitionPanel {
    #[cfg(test)]
    pub(super) fn fixture_toggle(&self) -> Option<egui::Rect> {
        self.buttons[0]
    }
    #[cfg(test)]
    pub(super) fn fixture_owner(&self) -> Option<(&Curve, &Comparison, [egui::TextureId; 2], u16)> {
        let (Some(c), Some(r)) = (&self.curve, &self.ready) else {
            return None;
        };
        Some((c, &r.result, [r.actual.id(), r.control.id()], r.key.1))
    }
    fn refresh(&mut self, ctx: &egui::Context, map: &Map) -> Result<(), Error> {
        // The digest identifies the scalar samples, not their authored
        // field. Uniform Height and Absorption can have identical bytes.
        // Validate the field before either warmed numerical/texture key.
        if map.field() != Field::Height {
            return Err(Error::Field);
        }
        let hash = map.fingerprint();
        if self.curve.as_ref().is_none_or(|c| c.source != hash) {
            self.curve = Some(study::curve(map)?);
            #[cfg(test)]
            {
                self.rebuilds[0] += 1;
            }
        }
        let key = (hash, self.cut);
        let upper =
            self.curve.as_ref().and_then(|c| c.upper.get(usize::from(self.cut))).copied().ok_or(Error::Controls)?;
        // Inclusive thresholds form nested sets of cells. On the exact
        // same validated scalar source, equal upper counts imply identical
        // masks, hence identical regions, adjacency and rank control.
        if let Some(r) = self.ready.as_mut().filter(|r| r.key.0 == hash && r.result.actual.upper.cells == upper) {
            r.key = key;
            return Ok(());
        }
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
        Ok(())
    }

    pub(super) fn show(&mut self, ui: &mut Ui, map: &Map) {
        self.show_with_refresh(ui, map, Self::refresh);
    }
    fn show_with_refresh(
        &mut self,
        ui: &mut Ui,
        map: &Map,
        refresh: impl FnOnce(&mut Self, &egui::Context, &Map) -> Result<(), Error>,
    ) {
        #[cfg(test)]
        {
            self.chart_rect = None;
        }
        let _toggle = ui.checkbox(&mut self.enabled, tr("Explore surface islands (geometric study)"));
        #[cfg(test)]
        {
            self.buttons[0] = Some(_toggle.rect);
        }
        if !self.enabled {
            self.curve = None;
            self.ready = None;
            return;
        }
        ui.small(tr("One rigid numerical height cut through the selected support map, independent of pressure, paint, stroke, absorption and fibers. White means at or above the cut; black means below. No real contact force or physical height is inferred."));
        if map.field() == Field::Height {
            ui.small(format!("{} · SHA-256 {}…", tr("Study height source"), short_hash(map.fingerprint())));
        }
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
        if refresh(self, ui.ctx(), map).is_err() {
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
        let _chart_rect = chart(ui, c, self.cut);
        #[cfg(test)]
        {
            self.chart_rect = Some(_chart_rect);
        }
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

fn chart(ui: &mut Ui, c: &Curve, cut: u16) -> egui::Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 420.), 100.), Sense::hover());
    let painter = ui.painter_at(r);
    painter.rect_filled(r, 1., ui.visuals().extreme_bg_color);
    let x = |h: u16| r.left() + r.width() * f32::from(h) / f32::from(MAX_CUT);
    let y = |count: u32| r.bottom() - r.height() * count as f32 / CELLS as f32;
    let ink = Stroke::new(1., ui.visuals().text_color());
    for (h, &[left, right]) in (0..MAX_CUT).zip(c.upper.array_windows::<2>()) {
        let a = y(left);
        let b = y(right);
        painter.line_segment([pos2(x(h), a), pos2(x(h + 1), a)], ink);
        painter.line_segment([pos2(x(h + 1), a), pos2(x(h + 1), b)], ink);
    }
    let Some(&count) = c.upper.get(usize::from(cut)) else { return r };
    let cut_x = x(cut);
    let marker = ui.visuals().selection.stroke.color;
    painter.line_segment([pos2(cut_x, r.top()), pos2(cut_x, r.bottom())], Stroke::new(1.5, marker));
    painter.circle_filled(pos2(cut_x, y(count)), 3., marker);
    r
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
    use menrva_core::paper_tooth::{Maps, Preset};

    fn frame_output(
        ctx: &Context,
        panel: &mut SurfacePartitionPanel,
        map: &Map,
        events: Vec<Event>,
    ) -> egui::FullOutput {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 1100.))),
            events,
            ..Default::default()
        };
        ctx.clone().run_ui(raw, |ui| panel.show(ui, map))
    }

    fn frame(ctx: &Context, panel: &mut SurfacePartitionPanel, map: &Map, events: Vec<Event>) {
        let mut out = frame_output(ctx, panel, map, events);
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

    fn former_refresh(panel: &mut SurfacePartitionPanel, ctx: &egui::Context, map: &Map) -> Result<(), Error> {
        // The digest identifies the scalar samples, not their authored
        // field. Uniform Height and Absorption can have identical bytes.
        // Validate the field before either warmed numerical/texture key.
        if map.field() != Field::Height {
            return Err(Error::Field);
        }
        let hash = map.fingerprint();
        if panel.curve.as_ref().is_none_or(|c| c.source != hash) {
            panel.curve = Some(study::curve(map)?);
            #[cfg(test)]
            {
                panel.rebuilds[0] += 1;
            }
        }
        let key = (hash, panel.cut);
        if panel.ready.as_ref().is_none_or(|r| r.key != key) {
            let result = study::compare(map, panel.cut)?;
            let current = gray_image(&result.actual.mask);
            let ranked = gray_image(&result.rank_bands.mask);
            let (actual, control) = if let Some(mut old) = panel.ready.take() {
                old.actual.set(current, TextureOptions::NEAREST);
                old.control.set(ranked, TextureOptions::NEAREST);
                (old.actual, old.control)
            } else {
                (
                    ctx.load_texture("paper height partition actual", current, TextureOptions::NEAREST), // i18n: literal
                    ctx.load_texture("paper height partition rank control", ranked, TextureOptions::NEAREST), // i18n: literal
                )
            };
            panel.ready = Some(Ready { key, result, actual, control });
            #[cfg(test)]
            {
                panel.rebuilds[1] += 1;
            }
        }
        Ok(())
    }

    #[test]
    fn native_paper_partition_same_source_nested_threshold_plateaux_reuse_exact_geometry_and_marker() {
        use super::super::texture_receipts::ObservedFrame;
        use egui::{Color32, ImageData, Shape, TextureId};
        let make = |field, raw: &[u8]| {
            let mut bytes = vec![];
            {
                let mut enc = png::Encoder::new(&mut bytes, SIDE as u32, SIDE as u32);
                enc.set_color(png::ColorType::Grayscale);
                enc.set_depth(png::BitDepth::Eight);
                let mut writer = enc.write_header().unwrap();
                writer.write_image_data(raw).unwrap();
                writer.finish().unwrap();
            }
            Map::declared_png(field, &bytes).unwrap()
        };
        let checker =
            (0..CELLS).map(|i| if (i / SIDE + i % SIDE).is_multiple_of(2) { 192 } else { 32 }).collect::<Vec<_>>();
        let stripes = (0..CELLS).map(|i| if i / SIDE < SIDE / 2 { 32 } else { 192 }).collect::<Vec<_>>();
        let [height, rows, wrong] =
            [make(Field::Height, &checker), make(Field::Height, &stripes), make(Field::Absorption, &checker)];
        let expected_curve = study::curve(&height).unwrap();
        assert_eq!(study::curve(&rows).unwrap().upper, expected_curve.upper);
        assert_ne!(height.fingerprint(), rows.fingerprint());
        assert_eq!(height.fingerprint(), wrong.fingerprint());
        let contexts = [Context::default(), Context::default()];
        for ctx in &contexts {
            crate::look::install_fonts_now(ctx);
        }
        let mut panels = [SurfacePartitionPanel::default(), SurfacePartitionPanel::default()];
        for p in &mut panels {
            p.enabled = true;
        }
        fn ids(r: &Ready) -> [TextureId; 2] {
            [r.actual.id(), r.control.id()]
        }
        fn masks(r: &Ready) -> [*const u8; 2] {
            [r.result.actual.mask.as_ptr(), r.result.rank_bands.mask.as_ptr()]
        }
        fn marker(shape: &Shape, at: Pos2, ink: Color32) -> bool {
            match shape {
                Shape::Circle(c) => c.center == at && c.radius == 3. && c.fill == ink,
                Shape::Vec(children) => children.iter().any(|shape| marker(shape, at, ink)),
                _ => false,
            }
        }
        fn upload(out: &ObservedFrame, id: TextureId, mask: &[u8]) -> usize {
            let Some(deltas) = out.textures_delta.set.get(&id) else {
                return 0;
            };
            assert_eq!(deltas.len(), 1);
            let delta = &deltas[0];
            assert!(delta.is_whole());
            assert_eq!(delta.options, TextureOptions::NEAREST);
            let ImageData::Color(image) = &delta.image;
            assert_eq!(image.size, [SIDE; 2]);
            assert_eq!(image.pixels.len(), mask.len());
            assert!(image.pixels.iter().zip(mask).all(|(c, &v)| *c == Color32::from_gray(v)));
            image.pixels.len() * 4
        }
        let time = std::cell::Cell::new(0.);
        let frame_pair = |panels: &mut [SurfacePartitionPanel; 2], map: &Map| {
            time.set(time.get() + 1. / 60.);
            let output: [ObservedFrame; 2] = std::array::from_fn(|i| {
                let ctx = &contexts[i];
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 1100.))),
                    time: Some(time.get()),
                    ..Default::default()
                };
                let out = ObservedFrame::take(ctx.run_ui(raw, |ui| {
                    if i == 0 {
                        panels[i].show_with_refresh(ui, map, former_refresh);
                    } else {
                        panels[i].show(ui, map);
                    }
                }));
                if time.get() == 1. / 60. {
                    out.initial_atlas();
                }
                out
            });
            assert_eq!(output[0].shapes, output[1].shapes);
            let [old, now] = panels.each_ref().map(|p| p.ready.as_ref().unwrap());
            assert_eq!(old.key, now.key);
            assert_eq!(old.result, now.result);
            assert_eq!(ids(old), ids(now));
            assert_eq!(panels[0].curve, panels[1].curve);
            let cut = panels[1].cut;
            assert_eq!(now.key, (map.fingerprint(), cut));
            let curve = panels[1].curve.as_ref().unwrap();
            let count = curve.upper[usize::from(cut)];
            assert_eq!(now.result.actual.upper.cells, count);
            assert_eq!(now.result.rank_bands.upper.cells, count);
            assert!(
                map.pixels()
                    .iter()
                    .zip(&now.result.actual.mask)
                    .all(|(&v, &m)| m == if u16::from(v) >= cut { 255 } else { 0 })
            );
            let lower = CELLS - count as usize;
            assert!(now.result.rank_bands.mask.iter().enumerate().all(|(i, &m)| m == if i < lower { 0 } else { 255 }));
            let rect = panels[1].chart_rect.unwrap();
            assert_eq!(panels[0].chart_rect, Some(rect));
            let at = pos2(
                rect.left() + rect.width() * f32::from(cut) / f32::from(MAX_CUT),
                rect.bottom() - rect.height() * count as f32 / CELLS as f32,
            );
            let ink = contexts[1].global_style().visuals.selection.stroke.color;
            assert!(output[1].shapes.iter().any(|s| marker(&s.shape, at, ink)));
            let [a, b] = ids(now);
            let bytes = output
                .each_ref()
                .map(|out| upload(out, a, &now.result.actual.mask) + upload(out, b, &now.result.rank_bands.mask));
            assert!(output.iter().all(|out| ids(now).into_iter().all(|id| !out.textures_delta.free.contains(&id))));
            (bytes, at)
        };
        let bytes_per_pair = 2 * CELLS * 4;
        let mut total = [0, 0];
        let mut previous = None;
        let mut owners = None;
        for cut in 0..=MAX_CUT {
            for p in &mut panels {
                p.cut = cut;
            }
            let (bytes, at) = frame_pair(&mut panels, &height);
            let r = panels[1].ready.as_ref().unwrap();
            let [actual, rank] = [&r.result.actual, &r.result.rank_bands];
            let count = expected_curve.upper[usize::from(cut)];
            let changed = matches!(cut, 0 | 33 | 193);
            assert_eq!(bytes, [bytes_per_pair, if changed { bytes_per_pair } else { 0 }]);
            if let Some((key, pointers)) = owners {
                assert_eq!(ids(r), key);
                if !changed {
                    assert_eq!(masks(r), pointers);
                }
            }
            owners = Some((ids(r), masks(r)));
            if let Some(prev) = previous {
                assert!(at.x > prev);
            }
            previous = Some(at.x);
            match cut {
                0..=32 => {
                    assert_eq!(count as usize, CELLS);
                    assert_eq!(actual.upper.components, 1);
                    assert_eq!(actual.upper.largest as usize, CELLS);
                    assert_eq!(actual.lower.cells, 0);
                    assert_eq!(actual.unlike, [0, 0]);
                    assert_eq!(actual, rank);
                }
                33..=192 => {
                    assert_eq!(count as usize, CELLS / 2);
                    assert_eq!(actual.upper, actual.lower);
                    assert_eq!(actual.upper.components as usize, CELLS / 2);
                    assert_eq!(actual.upper.largest, 1);
                    assert_eq!(actual.unlike, [(SIDE * (SIDE - 1)) as u32; 2]);
                    assert_eq!(rank.upper.components, 1);
                    assert_eq!(rank.upper.largest as usize, CELLS / 2);
                    assert_eq!(rank.unlike, [0, SIDE as u32]);
                }
                _ => {
                    assert_eq!(count, 0);
                    assert_eq!(actual.lower.components, 1);
                    assert_eq!(actual.lower.largest as usize, CELLS);
                    assert_eq!(actual.upper.cells, 0);
                    assert_eq!(actual.unlike, [0, 0]);
                    assert_eq!(actual, rank);
                }
            }
            total[0] += bytes[0];
            total[1] += bytes[1];
        }
        assert_eq!(panels[0].rebuilds, [1, 257]);
        assert_eq!(panels[1].rebuilds, [1, 3]);
        assert_eq!(total, [33_685_504, 393_216]);
        assert_eq!(total[0] - total[1], 33_292_288);
        assert_eq!(2 * CELLS * (panels[0].rebuilds[1] - panels[1].rebuilds[1]), 8_323_072);
        // Back into the middle plateau, then replace the complete scalar
        // source with equal-histogram spatial stripes at this exact count.
        for p in &mut panels {
            p.cut = 122;
        }
        frame_pair(&mut panels, &height);
        let r = panels[1].ready.as_ref().unwrap();
        let [a, b] = ids(r);
        let former_actual = r.result.actual.clone();
        let former_rank = r.result.rank_bands.clone();
        let rebuilds = panels[1].rebuilds;
        let (bytes, _) = frame_pair(&mut panels, &rows);
        assert_eq!(bytes, [bytes_per_pair; 2]);
        let r = panels[1].ready.as_ref().unwrap();
        assert_eq!(ids(r), [a, b]);
        assert_eq!(panels[1].rebuilds, [rebuilds[0] + 1, rebuilds[1] + 1]);
        assert_eq!(r.result.rank_bands, former_rank);
        assert_ne!(r.result.actual, former_actual);
        assert_eq!(r.result.actual.upper.components, 1);
        assert_eq!(r.result.actual.unlike, [0, SIDE as u32]);

        // A digest match in the wrong field is never a cache hit, even
        // across different cut codes on an otherwise equal-count plateau.
        frame_pair(&mut panels, &height);
        let r = panels[1].ready.as_ref().unwrap();
        let key = r.key;
        let result = r.result.clone();
        let owners = (ids(r), masks(r));
        let rebuilds = panels[1].rebuilds;
        panels[1].cut = 123;
        assert!(matches!(panels[1].refresh(&contexts[1], &wrong), Err(Error::Field)));
        panels[1].cut = MAX_CUT + 1;
        assert!(matches!(panels[1].refresh(&contexts[1], &height), Err(Error::Controls)));
        let r = panels[1].ready.as_ref().unwrap();
        assert_eq!(r.key, key);
        assert_eq!(r.result, result);
        assert_eq!((ids(r), masks(r)), owners);
        assert_eq!(panels[1].rebuilds, rebuilds);
        let mut out = contexts[1].run_ui(RawInput::default(), |_| {});
        assert!(owners.0.into_iter().all(|id| !out.textures_delta.set.contains_key(&id)));
        out.textures_delta.clear();
        eprintln!(
            "NATIVE PAPER PARTITION 257 EXACT CUTS, THREE COMPLETE PARTITIONS, ACTUAL LIVE MARKERS AND SPATIAL SOURCE REFUSAL EXECUTED"
        );
    }

    #[test]
    fn paper_surface_partition_native_warm_equal_digest_wrong_field_refusal_and_recovery() {
        use egui::{Color32, FullOutput, ImageData, Shape, TextureId};
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut panel = SurfacePartitionPanel::default();
        let height = Map::synthetic(Preset::Uniform, Field::Height);
        let wrong = Map::synthetic(Preset::Uniform, Field::Absorption);
        assert_eq!(height.field(), Field::Height);
        assert_eq!(wrong.field(), Field::Absorption);
        assert_ne!(height, wrong);
        assert_eq!(height.pixels(), wrong.pixels());
        assert_eq!(height.pixels(), &[128; CELLS]);
        assert_eq!(height.fingerprint(), wrong.fingerprint());
        assert_eq!(height.fingerprint().hex(), "9febfa442e392f042ed554036318921c8bbeb3192d4c4f23d5fa6c6ddb22aeb8");
        assert!(matches!(study::curve(&wrong), Err(Error::Field)));
        assert!(matches!(study::compare(&wrong, 128), Err(Error::Field)));
        // Today's production PaperToothStudio always passes its Height
        // slot, and Maps rejects cross-field replacement independently.
        let mut maps = Maps::synthetic(Preset::Uniform);
        let original = maps.clone();
        assert!(matches!(maps.replace(Field::Height, wrong.clone()), Err(Error::Field)));
        assert_eq!(maps, original);
        assert_eq!(maps.get(Field::Height), &height);

        fn draws(shape: &Shape, id: TextureId) -> bool {
            match shape {
                Shape::Mesh(mesh) => mesh.texture_id == id,
                Shape::Rect(rect) => rect.fill_texture_id() == id,
                Shape::Vec(children) => children.iter().any(|s| draws(s, id)),
                _ => false,
            }
        }
        fn text(shape: &Shape, query: &str) -> bool {
            match shape {
                Shape::Text(t) => t.galley.text().contains(query),
                Shape::Vec(children) => children.iter().any(|s| text(s, query)),
                _ => false,
            }
        }
        let shows = |out: &FullOutput, id: TextureId| out.shapes.iter().any(|s| draws(&s.shape, id));
        let has_label = |out: &FullOutput, query: &str| out.shapes.iter().any(|s| text(&s.shape, query));
        let check_upload = |out: &FullOutput, id: TextureId, mask: &[u8]| {
            let deltas = out.textures_delta.set.get(&id).expect("actual paper partition texture upload");
            assert_eq!(deltas.len(), 1);
            let d = &deltas[0];
            let ImageData::Color(image) = &d.image;
            assert_eq!(d.pos, None);
            assert_eq!(d.options, TextureOptions::NEAREST);
            assert_eq!(image.size, [SIDE; 2]);
            assert_eq!(image.pixels, mask.iter().copied().map(Color32::from_gray).collect::<Vec<_>>());
        };
        frame(&ctx, &mut panel, &height, vec![]);
        frame(&ctx, &mut panel, &height, vec![]);
        let at = panel.buttons[0].unwrap().center();
        frame(&ctx, &mut panel, &height, vec![Event::PointerMoved(at)]);
        let pointer = |pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        frame(&ctx, &mut panel, &height, pointer(true));
        let mut admitted = frame_output(&ctx, &mut panel, &height, pointer(false));
        assert!(panel.enabled);
        assert_eq!(panel.rebuilds, [1, 1]);
        let curve = panel.curve.as_ref().unwrap().clone();
        let ready = panel.ready.as_ref().unwrap();
        let ids = [ready.actual.id(), ready.control.id()];
        let comparison = ready.result.clone();
        assert_eq!(ready.key, (height.fingerprint(), 128));
        assert_eq!(comparison, study::compare(&height, 128).unwrap());
        assert_eq!(comparison.actual.upper.cells, CELLS as u32);
        check_upload(&admitted, ids[0], &comparison.actual.mask);
        check_upload(&admitted, ids[1], &comparison.rank_bands.mask);
        assert!(ids.into_iter().all(|id| shows(&admitted, id)));
        admitted.textures_delta.clear();

        // The former warmed cache had both exact digest/cut keys, so
        // neither validating core calculation ran at all for Absorption.
        assert_eq!(curve.source, wrong.fingerprint());
        assert_eq!(panel.ready.as_ref().unwrap().key, (wrong.fingerprint(), 128));
        assert!(matches!(panel.refresh(&ctx, &wrong), Err(Error::Field)));
        assert_eq!(panel.curve.as_ref(), Some(&curve));
        assert_eq!(panel.ready.as_ref().unwrap().result, comparison);
        assert_eq!([panel.ready.as_ref().unwrap().actual.id(), panel.ready.as_ref().unwrap().control.id()], ids);
        assert_eq!(panel.rebuilds, [1, 1]);
        let mut unchanged = frame_output(&ctx, &mut panel, &height, vec![]);
        assert!(ids.into_iter().all(|id| shows(&unchanged, id)
            && !unchanged.textures_delta.set.contains_key(&id)
            && !unchanged.textures_delta.free.contains(&id)));
        assert_eq!(panel.rebuilds, [1, 1]);
        unchanged.textures_delta.clear();

        // Invoke the real panel UI with the invalid typed source. Refusal
        // does not present the warmed Height result or a false height
        // source digest. The pre-existing error path clears hidden cache.
        let mut refused = frame_output(&ctx, &mut panel, &wrong, vec![]);
        assert!(panel.enabled);
        assert!(panel.curve.is_none() && panel.ready.is_none());
        assert_eq!(panel.rebuilds, [1, 1]);
        assert!(has_label(&refused, tr("Invalid surface height source or cut.")));
        assert!(!has_label(&refused, tr("Study height source")));
        assert!(ids.into_iter().all(|id| !shows(&refused, id) && !refused.textures_delta.set.contains_key(&id)));
        refused.textures_delta.clear();

        // Return to the original, exact, unchanged valid map. Recover
        // both numerical products and actual nearest texture masks.
        let mut recovered = frame_output(&ctx, &mut panel, &height, vec![]);
        assert_eq!(panel.rebuilds, [2, 2]);
        assert_eq!(panel.curve.as_ref(), Some(&curve));
        let ready = panel.ready.as_ref().unwrap();
        assert_eq!(ready.result, comparison);
        let recovered_ids = [ready.actual.id(), ready.control.id()];
        check_upload(&recovered, recovered_ids[0], &comparison.actual.mask);
        check_upload(&recovered, recovered_ids[1], &comparison.rank_bands.mask);
        assert!(recovered_ids.into_iter().all(|id| shows(&recovered, id)));
        assert!(has_label(&recovered, tr("Study height source")));
        assert!(!has_label(&recovered, tr("Invalid surface height source or cut.")));
        recovered.textures_delta.clear();
        assert_eq!(&height, maps.get(Field::Height));
        assert_eq!(&wrong, maps.get(Field::Absorption));
        eprintln!(
            "NATIVE PAPER PARTITION IDENTICAL-DIGEST FIELD GUARD, UNCHANGED CACHED TEXTURES AND EXACT RECOVERY EXECUTED"
        );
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
        assert_eq!(panel.rebuilds, [1, 3]);
        let other = Map::synthetic(Preset::Woven, Field::Height);
        frame(&ctx, &mut panel, &other, vec![]);
        assert_eq!(panel.rebuilds, [2, 4]);
        assert_eq!(panel.curve.as_ref().unwrap().source, other.fingerprint());
        let r = panel.ready.as_ref().unwrap();
        assert_eq!(r.key, (other.fingerprint(), 128));
        assert_eq!((r.actual.id(), r.control.id()), texture_ids);
        assert_eq!(r.result, study::compare(&other, 128).unwrap());
        frame(&ctx, &mut panel, &other, vec![]);
        assert_eq!(panel.rebuilds, [2, 4]);
        click(&ctx, &mut panel, &other, 0);
        assert!(!panel.enabled && panel.curve.is_none() && panel.ready.is_none());
        assert_eq!(panel.rebuilds, [2, 4]);
        assert_eq!(before, Map::synthetic(Preset::Uniform, Field::Height));
        assert_eq!(other, Map::synthetic(Preset::Woven, Field::Height));
    }
}
