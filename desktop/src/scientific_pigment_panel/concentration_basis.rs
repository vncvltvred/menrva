//! Independent mass-coordinate / declared bulk-volume comparison.
//! Both conditions use the same existing volume-basis K/S film.
use super::{EvaluatedSource, SLOTS, receipt_number};
#[cfg(test)]
use egui::Rect;
use egui::{Color32, Sense, Shape, Stroke, Ui, pos2, vec2};
use menrva_core::{
    pigment_mixture::{
        self as mix, Pigment, Units,
        concentration_basis::{self as lab, Error, Input, Study},
    },
    spectral_palette::Slot,
    tr,
};
use std::fmt::Write;

const PROXY: Color32 = Color32::from_rgb(220, 164, 91);
const VOLUME: Color32 = Color32::from_rgb(88, 172, 178);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Example,
    Slots,
}
struct Declaration {
    indices: [usize; 2],
    density: [u32; 2],
    slots: [Slot; 2],
}
impl Declaration {
    fn matches(&self, indices: [usize; 2], density: [u32; 2], slots: [&Slot; 2]) -> bool {
        self.indices == indices && self.density == density && self.slots.iter().zip(slots).all(|(a, b)| a == b)
    }
}
enum Source {
    Example([Pigment; 2]),
    Slots { slots: [Slot; 2], receipts: [EvaluatedSource; 2] },
}
impl Source {
    fn pigments(&self) -> [&Pigment; 2] {
        match self {
            Self::Example(p) => [&p[0], &p[1]],
            Self::Slots { slots, .. } => [slots[0].pigment(), slots[1].pigment()],
        }
    }
    fn receipts(&self) -> [Option<&EvaluatedSource>; 2] {
        match self {
            Self::Example(_) => [None, None],
            Self::Slots { receipts, .. } => receipts.each_ref().map(Some),
        }
    }
    fn current(&self, mode: Mode, indices: [usize; 2], pair: Option<[&Slot; 2]>) -> bool {
        match self {
            Self::Example(_) => mode == Mode::Example,
            Self::Slots { slots, receipts } => {
                mode == Mode::Slots
                    && [receipts[0].slot, receipts[1].slot] == indices
                    && pair.is_some_and(|p| slots.iter().zip(p).all(|(a, b)| a == b))
            }
        }
    }
}
struct Loaded {
    source: Source,
    study: Study,
}
impl Loaded {
    fn new(source: Source, input: Input) -> Result<Self, Error> {
        let study = lab::compare(input, source.pigments())?;
        Ok(Self { source, study })
    }
    fn text(&self) -> Result<String, std::fmt::Error> {
        let r = &self.study;
        let i = r.input;
        let p = self.source.pigments();
        let protocol = p[0].protocol();
        let mut t = String::new();
        writeln!(&mut t, "menrva_declared_mass_vs_volume_coefficients_v1")?;
        writeln!(
            &mut t,
            "scope\tadditive_whole_constituent_volume_KS_model_not_calibrated_mass_fit\ndensity_source\tuser_authored_whole_constituent_bulk_density_not_authenticated\n{}\n{}\nMedium/state: {}\nProtocol: {}",
            protocol.origin().label(),
            protocol.units().label(),
            protocol.medium_state(),
            protocol.method_id()
        )?;
        for ((label, pigment), receipt) in ["A", "B"].into_iter().zip(p).zip(self.source.receipts()) {
            writeln!(&mut t, "Constituent {}: {}", label, pigment.name())?;
            match receipt {
                None => writeln!(&mut t, "Original authored uniform optical control (no CSV)")?,
                Some(receipt) => t.push_str(&receipt.text()),
            }
        }
        writeln!(
            &mut t,
            "constituent\tmass_mg\tdeclared_bulk_density_mg_per_ml\tnominal_volume_ml_exact\tnominal_volume_ml_f64"
        )?;
        for (((label, mass), density), nominal) in
            ["A", "B"].into_iter().zip(i.mass_mg).zip(i.density_mg_ml).zip(r.nominal_volume_ml)
        {
            writeln!(&mut t, "{}\t{}\t{}\t{}/{}\t{}", label, mass, density, mass, density, receipt_number(nominal))?;
        }
        writeln!(
            &mut t,
            "common_depth_milli_declared_length\t{}\ncommon_uniform_backing_permille\t{}",
            i.depth_milli, i.backing_permille
        )?;
        writeln!(&mut t, "basis\texact_relative_part_a\texact_relative_part_b\tvolume_fraction_a\tvolume_fraction_b")?;
        for (basis, c) in [
            ("mass_numbers_as_volume_proxy", &r.mass_as_volume_proxy),
            ("density_converted_volume", &r.density_converted),
        ] {
            let [a, b] = c.parts.values();
            let [fa, fb] = c.parts.fractions();
            writeln!(&mut t, "{basis}\t{a}\t{b}\t{}\t{}", receipt_number(fa), receipt_number(fb))?;
        }
        writeln!(
            &mut t,
            "nm\tA_K\tA_S\tB_K\tB_S\tmass_proxy_K\tmass_proxy_S\tmass_proxy_R\tmass_proxy_film_loss\tmass_proxy_backing_loss\tconverted_K\tconverted_S\tconverted_R\tconverted_film_loss\tconverted_backing_loss"
        )?;
        for (j, nm) in mix::wavelengths().into_iter().enumerate() {
            write!(&mut t, "{nm}")?;
            for pigment in p {
                let c = pigment.coefficients();
                for v in
                    [*c.absorption().get(j).ok_or(std::fmt::Error)?, *c.scattering().get(j).ok_or(std::fmt::Error)?]
                {
                    write!(&mut t, "\t{}", receipt_number(v))?;
                }
            }
            for c in [&r.mass_as_volume_proxy, &r.density_converted] {
                let k = c.mixture.coefficients();
                for v in [
                    *k.absorption().get(j).ok_or(std::fmt::Error)?,
                    *k.scattering().get(j).ok_or(std::fmt::Error)?,
                    *c.film.reflectance.get(j).ok_or(std::fmt::Error)?,
                    *c.film.film_absorption.get(j).ok_or(std::fmt::Error)?,
                    *c.film.backing_absorption.get(j).ok_or(std::fmt::Error)?,
                ] {
                    write!(&mut t, "\t{}", receipt_number(v))?;
                }
            }
            t.push('\n');
        }
        Ok(t)
    }
}

#[cfg(test)]
#[derive(Default)]
struct Hits {
    enable: Option<Rect>,
    example: Option<Rect>,
    slots: Option<Rect>,
    confirm: Option<Rect>,
    fields: [Option<egui::Id>; 6],
    evaluate: Option<Rect>,
    copy: Option<Rect>,
}
pub(super) struct BasisPanel {
    enabled: bool,
    mode: Mode,
    indices: [usize; 2],
    draft: Input,
    declaration: Option<Declaration>,
    loaded: Option<Loaded>,
    notice: Option<String>,
    #[cfg(test)]
    hits: Hits,
}
impl Default for BasisPanel {
    fn default() -> Self {
        let input = Input::default();
        let result = lab::example().and_then(|p| Loaded::new(Source::Example(p), input));
        Self::with_initial(input, result)
    }
}
impl BasisPanel {
    fn with_initial(input: Input, result: Result<Loaded, Error>) -> Self {
        let (loaded, notice) = match result {
            Ok(loaded) => (Some(loaded), None),
            Err(error) => (None, Some(Self::error(error))),
        };
        Self {
            enabled: false,
            mode: Mode::Example,
            indices: [0, 1],
            draft: input,
            declaration: None,
            loaded,
            notice,
            #[cfg(test)]
            hits: Hits::default(),
        }
    }
}
impl BasisPanel {
    #[cfg(test)]
    pub(super) fn fixture_enable_rect(&self) -> Option<Rect> {
        self.hits.enable
    }
    #[cfg(test)]
    pub(super) fn fixture_study(&self) -> &Study {
        &self.loaded.as_ref().expect("admitted test study").study // i18n: literal — test diagnostic.
    }
    fn pair<'a>(&self, admitted: bool, slots: &'a [Option<Slot>; SLOTS]) -> Option<[&'a Slot; 2]> {
        if !admitted || self.indices[0] == self.indices[1] {
            return None;
        }
        Some([slots.get(self.indices[0])?.as_ref()?, slots.get(self.indices[1])?.as_ref()?])
    }
    fn error(error: Error) -> String {
        match error {
            Error::Mass => tr("Use nonnegative bounded mass integers, at least one positive"),
            Error::Density => tr("Both whole-constituent densities must be positive and bounded"),
            Error::Conditions => tr("Shared thickness or backing outside study bounds"),
            Error::Incompatible => tr("Both source protocols must be exactly compatible"),
            Error::Optical(e) => return e.to_string(),
        }
        .into()
    }
    fn evaluate(&mut self, admitted: bool, slots: &[Option<Slot>; SLOTS]) {
        let result = (|| {
            let source = match self.mode {
                Mode::Example => Source::Example(lab::example().map_err(Self::error)?),
                Mode::Slots => {
                    let pair = self
                        .pair(admitted, slots)
                        .ok_or_else(|| tr("Select two distinct admitted coefficient slots.").to_owned())?;
                    if !self
                        .declaration
                        .as_ref()
                        .is_some_and(|d| d.matches(self.indices, self.draft.density_mg_ml, pair))
                    {
                        return Err(
                            tr("Confirm the actual source pair and declared whole-constituent densities.").into()
                        );
                    }
                    Source::Slots {
                        slots: pair.map(Clone::clone),
                        receipts: [
                            EvaluatedSource::capture(self.indices[0], pair[0])?,
                            EvaluatedSource::capture(self.indices[1], pair[1])?,
                        ],
                    }
                }
            };
            Loaded::new(source, self.draft).map_err(Self::error)
        })();
        match result {
            Ok(loaded) => {
                self.loaded = Some(loaded);
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui, admitted: bool, slots: &[Option<Slot>; SLOTS]) {
        let enable = ui.checkbox(&mut self.enabled, tr("Explore mass and volume mixture basis"));
        #[cfg(test)]
        {
            self.hits = Hits::default();
            self.hits.enable = Some(enable.rect);
        }
        #[cfg(not(test))]
        let _ = enable;
        if !self.enabled {
            return;
        }
        ui.small(tr("Compare the same mass numbers used directly as proxy volume parts with volume parts converted using declared whole-constituent bulk densities. Both use the same existing volume-additive K/S model, shared thickness and uniform opaque backing. This comparison is not a fitted mass-specific pigment model."));
        let before = self.mode;
        ui.horizontal_wrapped(|ui| {
            let ex = ui.selectable_value(&mut self.mode, Mode::Example, tr("Authored optical control"));
            let sl = ui.selectable_value(&mut self.mode, Mode::Slots, tr("Use two admitted coefficient slots"));
            #[cfg(test)]
            {
                self.hits.example = Some(ex.rect);
                self.hits.slots = Some(sl.rect);
            }
            #[cfg(not(test))]
            let _ = (ex, sl);
        });
        if before != self.mode {
            self.declaration = None;
        }
        if self.mode == Mode::Example {
            ui.small(tr("Original virtual example: constituent A has K=S=0, B has K=0 and S=3 on all 81 bands. Densities are hypothetical, not nominated real pigments."));
        } else {
            for (j, (label, selected)) in
                [tr("Source slot A"), tr("Source slot B")].into_iter().zip(&mut self.indices).enumerate()
            {
                let before = *selected;
                let caption = slots
                    .get(before)
                    .and_then(Option::as_ref)
                    .map(|s| format!("{} · {}", before + 1, s.name()))
                    .unwrap_or_else(|| tr("Unavailable source slot").into());
                ui.horizontal_wrapped(|ui| {
                    ui.label(label);
                    egui::ComboBox::from_id_salt(("concentration-basis-source", j)).selected_text(caption).show_ui(
                        ui,
                        |ui| {
                            for (index, slot) in slots.iter().enumerate() {
                                if let Some(slot) = slot {
                                    ui.selectable_value(selected, index, format!("{} · {}", index + 1, slot.name()));
                                }
                            }
                        },
                    );
                });
                if before != *selected {
                    self.declaration = None;
                }
            }
            if !admitted {
                ui.small(tr(
                    "The parent coefficient protocol is not currently admitted. Reapply it before selecting sources.",
                ));
            }
        }
        ui.strong(tr("Declared basis and shared film (draft)"));
        for (((_j, label), mass), density) in [(0, tr("Constituent A")), (1, tr("Constituent B"))]
            .into_iter()
            .zip(&mut self.draft.mass_mg)
            .zip(&mut self.draft.density_mg_ml)
        {
            ui.horizontal_wrapped(|ui| {
                ui.label(label);
                ui.label(tr("Mass (mg)"));
                let _m = ui.add(egui::DragValue::new(mass).range(0..=lab::MAX_MASS_MG));
                ui.label(tr("Bulk density (mg/mL)"));
                let _d = ui.add(egui::DragValue::new(density).range(0..=lab::MAX_DENSITY_MG_ML));
                #[cfg(test)]
                {
                    self.hits.fields[2 * _j] = Some(_m.id);
                    self.hits.fields[2 * _j + 1] = Some(_d.id);
                }
            });
        }
        let candidate = self.pair(admitted, slots);
        if self.mode == Mode::Slots {
            if !self
                .declaration
                .as_ref()
                .is_some_and(|d| candidate.is_some_and(|s| d.matches(self.indices, self.draft.density_mg_ml, s)))
            {
                self.declaration = None;
            }
            let mut confirmed = self.declaration.is_some();
            let check=ui.add_enabled(candidate.is_some(),egui::Checkbox::new(&mut confirmed,tr("Confirm densities refer to these exact whole coefficient constituents and an additive volume basis")));
            #[cfg(test)]
            {
                self.hits.confirm = Some(check.rect);
            }
            if check.changed() {
                self.declaration = if confirmed {
                    candidate.map(|pair| Declaration {
                        indices: self.indices,
                        density: self.draft.density_mg_ml,
                        slots: pair.map(Clone::clone),
                    })
                } else {
                    None
                };
            }
            ui.small(tr("For declared physical inputs, use the density of the same complete prepared paint whose K/S coefficients were admitted, not the raw dry pigment density. No material density is inferred or supplied by the app. Replacing sources or changing density requires fresh confirmation."));
        }
        let units =
            if self.mode == Mode::Slots && candidate.is_some_and(|p| p[0].protocol().units() == Units::PerMillimeter) {
                tr("mm")
            } else {
                tr("virtual length")
            };
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{} ({units} / 1000)", tr("Shared film depth integer")));
            let _d = ui.add(egui::DragValue::new(&mut self.draft.depth_milli).range(0..=lab::MAX_DEPTH_MILLI));
            ui.label(tr("Shared uniform backing fraction (per 1000)"));
            let _g =
                ui.add(egui::DragValue::new(&mut self.draft.backing_permille).range(0..=lab::MAX_BACKING_PERMILLE));
            #[cfg(test)]
            {
                self.hits.fields[4] = Some(_d.id);
                self.hits.fields[5] = Some(_g.id);
            }
        });
        ui.small(tr("Allowed authored masses: 0–100,000 mg, at least one positive; densities 1–10,000 mg/mL each. Depth 0–64 declared lengths, backing 0–1. The bounded integer controls are study limits, not typical paint specifications."));
        let run = ui.button(tr("Evaluate mass and volume basis"));
        #[cfg(test)]
        {
            self.hits.evaluate = Some(run.rect);
        }
        if run.clicked() {
            self.evaluate(admitted, slots);
        }
        if let Some(e) = &self.notice {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                if self.loaded.is_some() { format!("{}: {e}", tr("Evaluated basis unchanged")) } else { e.clone() },
            );
        }
        let Some(loaded) = &self.loaded else { return };
        if self.draft != loaded.study.input || !loaded.source.current(self.mode, self.indices, candidate) {
            ui.small(tr("Draft or current source changed. Chart and Copy retain the last admitted evaluated conditions; calculate again to use the new draft."));
        }
        ui.separator();
        ui.strong(tr("Evaluated concentration basis (frozen)"));
        let r = &loaded.study;
        let i = r.input;
        let p = loaded.source.pigments();
        let protocol = p[0].protocol();
        ui.small(protocol.origin().label());
        ui.small(protocol.units().label());
        let constituents = [tr("Evaluated constituent A"), tr("Evaluated constituent B")]
            .into_iter()
            .zip(p)
            .zip(loaded.source.receipts())
            .zip(i.mass_mg)
            .zip(i.density_mg_ml)
            .zip(r.nominal_volume_ml);
        for (((((label, pigment), receipt), mass), density), nominal) in constituents {
            ui.strong(label);
            ui.small(pigment.name());
            if let Some(receipt) = receipt {
                receipt.show(ui);
            }
            ui.monospace(format!("{} {} mg · {} {} mg/mL", tr("Mass"), mass, tr("Declared bulk density"), density));
            ui.monospace(format!("{} {}/{} mL ≈ {:.8e} mL", tr("Nominal volume"), mass, density, nominal));
        }
        ui.monospace(format!(
            "{} {}/1000 · {} {}/1000",
            tr("Evaluated shared film depth"),
            i.depth_milli,
            tr("Evaluated uniform backing"),
            i.backing_permille
        ));
        for (label, c, color) in [
            (tr("Mass numbers as proxy volume parts"), &r.mass_as_volume_proxy, PROXY),
            (tr("Density-converted volume parts"), &r.density_converted, VOLUME),
        ] {
            let [a, b] = c.parts.values();
            let [fa, fb] = c.parts.fractions();
            ui.horizontal_wrapped(|ui| {
                let (key, _) = ui.allocate_exact_size(vec2(14., 7.), Sense::hover());
                ui.painter().rect_filled(key, 0., color);
                ui.label(label);
            });
            ui.monospace(format!(
                "{} {a}:{b} · {} {:.8e} / {:.8e}",
                tr("Exact reduced parts A:B"),
                tr("Fractions A / B"),
                fa,
                fb
            ));
        }
        if r.mass_as_volume_proxy.parts == r.density_converted.parts {
            ui.small(tr("Both normalized ratios are exactly identical; the model films coincide."));
        }
        diagram(ui, r);
        ui.small(tr("Full 81-band backed reflectance, shared linear 0–1 scale. These curves are not color-matched or measured spectra; compare only the effect of the two weighting assumptions while all model conditions are fixed."));
        let copy = ui.button(tr("Copy evaluated mass and volume basis (TSV)"));
        #[cfg(test)]
        {
            self.hits.copy = Some(copy.rect);
        }
        if copy.clicked() {
            match loaded.text() {
                Ok(text) => ui.ctx().copy_text(text),
                Err(error) => {
                    ui.colored_label(ui.visuals().warn_fg_color, error.to_string());
                }
            }
        }
        ui.small(tr("Constituent volumes are assumed additive; concentrations, binder content, packing, oil absorption, interactions and empirical coefficient fits can invalidate that assumption for real paint. Dichter's particular opaque paint study refit coefficients for each concentration proxy and did not find a significant improvement from density normalization. This controlled comparison does not establish which basis is more accurate for a real paint. No material or color is applied."));
        ui.hyperlink_to(
            tr("Dichter · oil colour mixing and concentration proxy comparison"),
            "https://doi.org/10.82019/JAIC.3207",
        );
        ui.hyperlink_to(
            tr("Reconstruction of Van Gogh's palette · optical model and calibration limits"),
            "https://doi.org/10.1186/s40494-018-0181-6",
        );
    }
}
fn diagram(ui: &mut Ui, r: &Study) {
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(0., 560.), 156.), Sense::hover());
    let rect = outer.shrink(8.);
    if !rect.is_positive() {
        return;
    }
    let p = ui.painter().with_clip_rect(outer);
    p.line_segment([rect.left_bottom(), rect.right_bottom()], ui.visuals().widgets.noninteractive.fg_stroke);
    for (c, color) in [(&r.mass_as_volume_proxy, PROXY), (&r.density_converted, VOLUME)] {
        let points = c
            .film
            .reflectance
            .iter()
            .enumerate()
            .map(|(j, v)| {
                pos2(
                    rect.left() + rect.width() * j as f32 / (mix::N - 1) as f32,
                    rect.bottom() - rect.height() * (*v as f32),
                )
            })
            .collect::<Vec<_>>();
        p.add(Shape::line(points, Stroke::new(2., color)));
    }
    ui.monospace(format!("{} 380–780 nm · {} 0–1", tr("Wavelength"), tr("Backed reflectance fraction")));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput,
        accesskit::{Action, ActionData, ActionRequest, TreeId},
    };
    struct Native {
        ctx: egui::Context,
        panel: BasisPanel,
        slots: [Option<Slot>; SLOTS],
        admitted: bool,
        time: f64,
    }
    impl Default for Native {
        fn default() -> Self {
            Self {
                ctx: egui::Context::default(),
                panel: BasisPanel::default(),
                slots: Default::default(),
                admitted: true,
                time: 0.,
            }
        }
    }
    impl Native {
        fn frame(&mut self, events: Vec<Event>) -> FullOutput {
            self.time += 1. / 60.;
            let panel = &mut self.panel;
            let admitted = self.admitted;
            let slots = &self.slots;
            let mut out = self.ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 2200.))),
                    time: Some(self.time),
                    events,
                    ..Default::default()
                },
                |ui| panel.show(ui, admitted, slots),
            );
            out.textures_delta.clear();
            out
        }
        fn click(&mut self, r: Rect) -> FullOutput {
            let at = r.center();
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
            let _ = self.frame(pointer(true));
            let out = self.frame(pointer(false));
            let _ = self.frame(vec![]);
            out
        }
        fn set(&mut self, field: usize, value: u32) {
            let id = self.panel.hits.fields[field].unwrap();
            let _ = self.frame(vec![Event::AccessKitActionRequest(ActionRequest {
                action: Action::SetValue,
                target_tree: TreeId::ROOT,
                target_node: id.accesskit_id(),
                data: Some(ActionData::NumericValue(f64::from(value))),
            })]);
            let _ = self.frame(vec![]);
        }
        fn enable(&mut self) {
            let _ = self.frame(vec![]);
            let _ = self.click(self.panel.hits.enable.unwrap());
        }
        fn run(&mut self) {
            let _ = self.click(self.panel.hits.evaluate.unwrap());
        }
        fn copy(&mut self) -> String {
            self.click(self.panel.hits.copy.unwrap())
                .platform_output
                .commands
                .into_iter()
                .find_map(|c| match c {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("native concentration basis clipboard")
        }
    }
    fn paths(out: &FullOutput) -> Vec<&egui::epaint::PathShape> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Path(p) if p.points.len() == mix::N => Some(p),
                _ => None,
            })
            .collect()
    }
    #[test]
    fn native_mass_volume_basis_curves_exact_copy_and_refused_density() {
        let mut n = Native::default();
        n.enable();
        let out = n.frame(vec![]);
        let p = paths(&out);
        assert_eq!(p.len(), 2);
        assert!(p[0].points.iter().zip(&p[1].points).all(|(a, b)| a.x == b.x && a.y < b.y));
        let first = n.copy();
        assert!(first.contains("A\t1000\t1000\t1000/1000\t1\n"));
        assert!(first.contains("B\t1000\t2000\t1000/2000\t0.5\n"));
        assert!(first.contains("mass_numbers_as_volume_proxy\t1\t1\t0.5\t0.5\n"));
        assert!(first.contains("density_converted_volume\t2\t1\t"));
        let row = first.lines().find(|l| l.starts_with("380\t")).unwrap();
        let fields = row.split('\t').collect::<Vec<_>>();
        assert_eq!(fields.len(), 15);
        assert!((fields[7].parse::<f64>().unwrap() - 0.6).abs() < 1e-14);
        assert_eq!(fields[12].parse::<f64>().unwrap(), 0.5);
        n.set(3, 1000);
        assert_eq!(n.copy(), first);
        n.run();
        let equal = n.copy();
        let out = n.frame(vec![]);
        let p = paths(&out);
        assert_eq!(p[0].points, p[1].points);
        assert_eq!(
            n.panel.loaded.as_ref().unwrap().study.mass_as_volume_proxy,
            n.panel.loaded.as_ref().unwrap().study.density_converted
        );
        n.set(3, 0);
        n.run();
        assert!(n.panel.notice.is_some());
        assert_eq!(n.copy(), equal);
        n.set(3, 2000);
        n.run();
        assert_eq!(n.panel.notice, None);
        assert_eq!(n.copy(), first);
    }
    #[test]
    fn native_mass_volume_basis_exact_source_declaration_and_replacement() {
        let mut n = Native::default();
        let p = mix::Protocol::new(
            Units::VirtualInverseLength,
            mix::Origin::Model,
            "Same common model",
            "Same additive volume basis",
        )
        .unwrap();
        let csv = |k: &str, s: &str| {
            let mut t = String::from("wavelength_nm,k_virtual,s_virtual\n");
            for nm in mix::wavelengths() {
                t.push_str(&format!("{nm},{k},{s}\n"));
            }
            t
        };
        let a = csv("1", "3");
        let b = csv("1.0", "3.0");
        n.slots[0] = Some(Slot::csv("Same.csv", p.clone(), a.as_bytes()).unwrap());
        n.slots[1] = Some(Slot::csv("Other.csv", p.clone(), csv("0", "1").as_bytes()).unwrap());
        n.enable();
        let _ = n.click(n.panel.hits.slots.unwrap());
        n.run();
        assert!(n.panel.notice.is_some());
        assert!(matches!(&n.panel.loaded.as_ref().unwrap().source, Source::Example(_)));
        let _ = n.click(n.panel.hits.confirm.unwrap());
        n.run();
        assert!(n.panel.notice.is_none());
        let first = n.copy();
        let sha_a = "378755005a7be8d5ceb7d45ad2f2f60ea40e243ccf566e367b771420c35aa364";
        let sha_b = "f3fbb9c30f582f0c83c2868d36c4e8693c012c4b710640c66adcd34401415df7";
        assert!(first.contains(sha_a));
        let optical = n.panel.loaded.as_ref().unwrap().study.clone();
        // New raw source under identical label, protocol and numeric K/S:
        // old declaration must no longer allow calculation.
        n.slots[0] = Some(Slot::csv("Same.csv", p.clone(), b.as_bytes()).unwrap());
        let _ = n.frame(vec![]);
        assert!(n.panel.declaration.is_none());
        n.run();
        assert!(n.panel.notice.is_some());
        assert_eq!(n.copy(), first);
        assert_eq!(n.panel.loaded.as_ref().unwrap().study, optical);
        let _ = n.click(n.panel.hits.confirm.unwrap());
        n.run();
        let second = n.copy();
        assert!(second.contains(sha_b) && !second.contains(sha_a));
        assert_eq!(n.panel.loaded.as_ref().unwrap().study, optical);
        // Editing the declared density also invalidates the old declaration.
        n.set(3, 1500);
        assert!(n.panel.declaration.is_none());
        n.run();
        assert_eq!(n.copy(), second);
        let _ = n.click(n.panel.hits.confirm.unwrap());
        n.run();
        assert_ne!(n.copy(), second);
        assert!(n.panel.notice.is_none());
        n.admitted = false;
        let _ = n.frame(vec![]);
        assert!(n.panel.declaration.is_none());
    }

    #[test]
    fn default_failure_recovery_retention() {
        let i = Input::default();
        let p = BasisPanel::default();
        let expected = Loaded::new(Source::Example(lab::example().unwrap()), i).unwrap();
        assert_eq!(p.loaded.as_ref().unwrap().study, expected.study);
        assert_eq!(p.loaded.as_ref().unwrap().text().unwrap(), expected.text().unwrap());
        assert!(p.notice.is_none());
        let mut q = BasisPanel::with_initial(i, Err(Error::Mass));
        assert!(q.loaded.is_none());
        assert_eq!(q.notice, Some(BasisPanel::error(Error::Mass)));
        let slots = [None, None, None, None];
        q.enabled = true;
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| q.show(ui, true, &slots));
        assert!(q.hits.evaluate.is_some() && q.hits.copy.is_none());
        q.draft.mass_mg = [0, 0];
        q.evaluate(true, &slots);
        assert!(q.loaded.is_none());
        q.draft = i;
        q.evaluate(true, &slots);
        assert_eq!(q.loaded.as_ref().unwrap().text().unwrap(), expected.text().unwrap());
        assert!(q.notice.is_none());
        q.draft.density_mg_ml[0] = 0;
        q.evaluate(true, &slots);
        assert!(q.notice.is_some());
        assert_eq!(q.loaded.as_ref().unwrap().text().unwrap(), expected.text().unwrap());
    }
}
