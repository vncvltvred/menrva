//! Signed wavelength attribution within Spectral Pair Lab. No new source
//! import, pigment/color generation, metameric correction or artwork action.
use super::*;
use menrva_core::munsell::spectral::{
    mismatch_attribution::{self as math, Attribution, Balance, BandAttribution},
    sampled_metric_text,
};
use std::fmt::Write as _;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum View {
    Reference,
    Alternate,
    #[default]
    Reweight,
}
impl View {
    fn label(self) -> &'static str {
        match self {
            Self::Reference => "Reference",
            Self::Alternate => "Alternate",
            Self::Reweight => "Illumination reweighting",
        }
    }
    fn vector(self, b: &BandAttribution) -> [f64; 3] {
        match self {
            Self::Reference => b.reference,
            Self::Alternate => b.alternate,
            Self::Reweight => b.reweight,
        }
    }
}
struct Report {
    a: Reflectance,
    b: Reflectance,
    reference: Illuminant,
    alternate: Illuminant,
    observer: Observer,
    result: Attribution,
}
impl Report {
    fn current(
        &self,
        a: Option<&Reflectance>,
        b: Option<&Reflectance>,
        r: Option<&Illuminant>,
        t: Option<&Illuminant>,
        o: Option<&Observer>,
    ) -> bool {
        a == Some(&self.a)
            && b == Some(&self.b)
            && r == Some(&self.reference)
            && t == Some(&self.alternate)
            && o == Some(&self.observer)
    }
    fn triple([a, b, c]: [f64; 3]) -> String {
        format!("{a:.17e}\t{b:.17e}\t{c:.17e}")
    }
    fn text(&self) -> String {
        let p = &self.result;
        let mut s = format!(
            "Paired-illuminant signed spectral mismatch attribution (not a standard metamerism index)\nReflectance A (B−A is signed):\n{}\nReflectance B:\n{}\nReference SPD:\n{}\nAlternate SPD:\n{}\nOne unchanged observer:\n{}\nReference within its own white:\n{}\nAlternate within its own white:\n{}\nAlternate-minus-reference signed pair-response vector: {:?}\nDirect compensated reweight contributions include the change in each SPD normalization, not subtraction of rounded weights or pair responses. The normalized middle-channel total is independently integrated by paired differences; rounded band sums are a separate closure check.\nRaw peak-normalized SPD shape max difference {:.17e}\nNormalized weight L1 changes {:?}\nMaximum arithmetic closure residual {:.17e}; per-component combined closure bounds {:?}\n", // i18n: literal — canonical scientific clipboard receipt.
            self.a.description(),
            self.b.description(),
            self.reference.receipt().description(),
            self.alternate.receipt().description(),
            self.observer.receipt().description(),
            p.reference.description(),
            p.alternate.description(),
            p.delta_change,
            p.spd_shape_max,
            p.weight_change_l1,
            p.max_closure_error,
            p.closure_bound
        );
        let _ = writeln!(
            s,
            "Raw sampled reference white/delta: {:?} / {:?}; alternate white/delta {:?} / {:?}",
            p.reference.white, p.reference.delta, p.alternate.white, p.alternate.delta
        );
        s.push_str(
            "condition\tcomponent\tpositive\tnegative magnitude\tnet\tactivity\talgebraic cancellation fraction\n",
        );
        for (label, balances) in
            [("reference", p.reference_balance), ("alternate", p.alternate_balance), ("reweight", p.reweight_balance)]
        {
            for (i, b) in balances.into_iter().enumerate() {
                let c = b.cancellation.map(|x| format!("{x:.17e}")).unwrap_or_else(|| "undefined/no activity".into());
                let _ = writeln!(
                    s,
                    "{label}\t{}\t{:.17e}\t{:.17e}\t{:.17e}\t{:.17e}\t{c}",
                    i + 1,
                    b.positive,
                    b.negative_magnitude,
                    b.net,
                    b.activity
                );
            }
        }
        s.push_str("nm\tB−A reflectance\treference weights 1\t2\t3\talternate weights 1\t2\t3\treference contributions 1\t2\t3\talternate contributions 1\t2\t3\treweight contributions 1\t2\t3\n");
        for b in &p.bands {
            let _ = writeln!(
                s,
                "{}\t{:.17e}\t{}\t{}\t{}\t{}\t{}",
                b.nm,
                b.reflectance_delta,
                Self::triple(b.reference_weight),
                Self::triple(b.alternate_weight),
                Self::triple(b.reference),
                Self::triple(b.alternate),
                Self::triple(b.reweight)
            );
        }
        s.push_str("Different diffuser whites remain explicit. Only linear within-condition B−A response vectors are decomposed. No cross-white Lab subtraction, metameric correction, calibrated uncertainty, or perceptual cancellation claim.");
        s
    }
}
pub(super) struct MismatchPanel {
    view: View,
    channel: usize,
    band: usize,
    report: Option<Report>,
    notice: Option<String>,
    #[cfg(test)]
    pub(super) evaluate_rect: Option<Rect>,
    #[cfg(test)]
    pub(super) copy_rect: Option<Rect>,
}
impl Default for MismatchPanel {
    fn default() -> Self {
        Self {
            view: View::Reweight,
            channel: 1,
            band: 0,
            report: None,
            notice: None,
            #[cfg(test)]
            evaluate_rect: None,
            #[cfg(test)]
            copy_rect: None,
        }
    }
}
impl MismatchPanel {
    pub(super) fn source_changed(&mut self, slot: Slot) {
        if slot != Slot::AlternateObserver {
            self.report = None;
            self.notice = None;
        }
    }
    fn evaluate(
        &mut self,
        a: Option<&Reflectance>,
        b: Option<&Reflectance>,
        r: Option<&Illuminant>,
        t: Option<&Illuminant>,
        o: Option<&Observer>,
    ) {
        self.report = None;
        let outcome = (|| -> Result<Report, String> {
            let a = a.ok_or("Admit reflectance A")?;
            let b = b.ok_or("Admit reflectance B")?;
            let r = r.ok_or("Admit reference SPD")?;
            let t = t.ok_or("Admit alternate SPD")?;
            let o = o.ok_or("Admit reference observer")?;
            let result = math::analyze(a, b, r, t, o).map_err(|e| e.message().to_owned())?;
            Ok(Report {
                a: a.clone(),
                b: b.clone(),
                reference: r.clone(),
                alternate: t.clone(),
                observer: o.clone(),
                result,
            })
        })();
        match outcome {
            Ok(v) => {
                self.report = Some(v);
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    #[cfg(test)]
    pub(super) fn fixture_result(&self) -> Option<&Attribution> {
        self.report.as_ref().map(|r| &r.result)
    }
    #[cfg(test)]
    pub(super) fn fixture_text(&self) -> Option<String> {
        self.report.as_ref().map(Report::text)
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        a: Option<&Reflectance>,
        b: Option<&Reflectance>,
        reference: Option<&Illuminant>,
        alternate: Option<&Illuminant>,
        observer: Option<&Observer>,
    ) {
        #[cfg(test)]
        {
            self.evaluate_rect = None;
            self.copy_rect = None;
        }
        ui.label("Which recorded wavelengths cancel in the reference comparison, and which contribute to the mismatch change under a second explicitly admitted illuminant?");
        ui.small("Uses the same admitted A/B surfaces and one reference observer. Each SPD gets its own actual sampled diffuser white (Y=100). The alternate observer is not used. No physical light, pigment, reflectance or correction is inferred.");
        let ready = a.is_some() && b.is_some() && reference.is_some() && alternate.is_some() && observer.is_some();
        if !ready {
            ui.small("Admit both passive reflectances, reference and alternate SPD, and the same reference observer.");
        }
        let eval = ui.add_enabled(ready, egui::Button::new("Attribute mismatch by wavelength"));
        #[cfg(test)]
        {
            self.evaluate_rect = Some(eval.rect);
        }
        if eval.clicked() {
            self.evaluate(a, b, reference, alternate, observer);
        }
        if let Some(e) = &self.notice {
            ui.label(e);
        }
        let Some(report) = &self.report else {
            return;
        };
        if !report.current(a, b, reference, alternate, observer) {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Detached prior result; current admitted inputs differ. Calculate again for current sources.",
            );
        }
        let p = &report.result;
        ui.strong("Initial residual and alternate condition remain separate");
        for (label, source, result) in
            [("Reference", &report.reference, p.reference), ("Alternate", &report.alternate, p.alternate)]
        {
            let [wx, wy, wz] = result.white;
            let [dx, dy, dz] = result.delta;
            ui.small(format!(
                "{label} · {} · white [{wx:.6}, {wy:.6}, {wz:.6}] · B−A [{}, {}, {}]",
                source.receipt().name(),
                signed_number(dx, 7),
                signed_number(dy, 7),
                signed_number(dz, 7)
            ));
            if let Some(c) = result.cie {
                ui.small(format!("Within this actual white: ΔE00 {:.7}; ΔE76 {:.7}", c.de00, c.de76));
            } else {
                ui.small("No standardized CIE Lab/ΔE for this condition.");
            }
        }
        ui.small(format!("Signed alternate minus reference pair response: {:?}", p.delta_change));
        ui.small(tr(
            "Direct reweight contributions retain both SPD normalization changes even when rounded weights and pair responses coincide.",
        ));
        ui.small(tr("The normalized middle-channel total uses paired differences, preserving a constant-reflectance difference's exact invariance. Rounded band sums are checked separately."));
        if report.reference.receipt().sha256() == report.alternate.receipt().sha256() {
            ui.small("Both SPD records have identical original byte digests.");
        }
        ui.small(format!(
            "Peak-normalized SPD shape max difference {:.7}; normalized observer weight L1 changes {:?}",
            p.spd_shape_max, p.weight_change_l1
        ));
        ui.small("A change of source label or raw intensity scale need not change normalized spectral weights. A nonzero initial residual is not certified as a metameric match.");
        let channels = if report.observer.verified_cie().is_some() {
            ["X", "Y", "Z"]
        } else {
            ["Component 1", "Component 2", "Component 3"]
        };
        ui.horizontal_wrapped(|ui| {
            for (i, label) in channels.into_iter().enumerate() {
                ui.selectable_value(&mut self.channel, i, label);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for view in [View::Reference, View::Alternate, View::Reweight] {
                ui.selectable_value(&mut self.view, view, view.label());
            }
        });
        for (name, balances) in [
            ("Reference", p.reference_balance),
            ("Alternate", p.alternate_balance),
            ("Reweighting", p.reweight_balance),
        ] {
            if let Some(b) = balances.get(self.channel) {
                balance_ui(ui, name, *b);
            }
        }
        plot_contributions(ui, p, self.view, self.channel, self.band);
        ui.add(egui::Slider::new(&mut self.band, 0..=N - 1).text("5 nm band index (0 = 380 nm)"));
        if let Some(b) = p.bands.get(self.band) {
            if let (Some(r), Some(t), Some(cr), Some(ct), Some(cs)) = (
                b.reference_weight.get(self.channel),
                b.alternate_weight.get(self.channel),
                b.reference.get(self.channel),
                b.alternate.get(self.channel),
                b.reweight.get(self.channel),
            ) {
                ui.strong(format!("{} nm · {} {}", b.nm, tr("B−A reflectance"), signed_number(b.reflectance_delta, 8))); // i18n: literal — numeric nm and translated label.
                ui.small(format!(
                    "{} {} / {}",
                    tr("Normalized reference/alternate weights"),
                    sampled_metric_text(*r, 8),
                    sampled_metric_text(*t, 8)
                ));
                ui.small(format!(
                    "{} {} · {} {} · {} {}",
                    tr("Reference contribution"),
                    signed_number(*cr, 8),
                    tr("alternate"),
                    signed_number(*ct, 8),
                    tr("reweighting"),
                    signed_number(*cs, 8)
                ));
            }
        }
        ui.small(format!("Maximum arithmetic closure residual {:.3e}. Signed reweighting sums to the change in the within-condition pair-response vectors; it is not a cross-white Lab distance.",p.max_closure_error));
        ui.small("Cancellation is algebraic positive/negative balance within one linear component, not a human observer metric or an official metamerism index. Neither source is adjusted to force a match.");
        let copy = ui.button("Copy wavelength attribution receipt");
        #[cfg(test)]
        {
            self.copy_rect = Some(copy.rect);
        }
        if copy.clicked() {
            ui.ctx().copy_text(report.text());
        }
    }
}

fn signed_number(value: f64, decimals: u8) -> String {
    let text = sampled_metric_text(value, decimals);
    if value >= 0. { format!("+{text}") } else { text }
}
fn balance_ui(ui: &mut Ui, name: &str, b: Balance) {
    let cancellation =
        b.cancellation.map(|x| format!("{:.2}%", 100. * x)).unwrap_or_else(|| "undefined (no activity)".into());
    ui.small(format!(
        "{name}: +{}, −{}, {} {}; {} {cancellation}",
        sampled_metric_text(b.positive, 7),
        sampled_metric_text(b.negative_magnitude, 7),
        tr("net"),
        signed_number(b.net, 7),
        tr("algebraic cancellation")
    ));
}
fn plot_contributions(ui: &mut Ui, p: &Attribution, view: View, channel: usize, band: usize) {
    let (frame, _) = ui.allocate_exact_size(vec2(ui.available_width().max(80.), 112.), Sense::hover());
    ui.painter().rect_filled(frame, 3., Color32::from_rgb(32, 37, 42));
    let r = frame.shrink(8.);
    let center = r.center().y;
    let scale = p
        .bands
        .iter()
        .flat_map(|b| [b.reference, b.alternate, b.reweight])
        .filter_map(|v| v.get(channel).copied())
        .map(f64::abs)
        .fold(0., f64::max);
    let width = r.width() / N as f32;
    ui.painter().line_segment([pos2(r.left(), center), pos2(r.right(), center)], Stroke::new(1., Color32::GRAY));
    if scale > 0. {
        for (i, b) in p.bands.iter().enumerate() {
            let Some(v) = view.vector(b).get(channel).copied() else {
                continue;
            };
            let x = r.left() + (i as f32 + 0.5) * width;
            let y = center - (r.height() / 2.) * (v / scale) as f32;
            let c = if v >= 0. { colors(1) } else { colors(0) };
            ui.painter().rect_filled(
                Rect::from_min_max(pos2(x - width * 0.4, y.min(center)), pos2(x + width * 0.4, y.max(center))),
                0.,
                c,
            );
        }
    }
    let chosen = r.left() + (band as f32 + 0.5) * width;
    ui.painter().line_segment([pos2(chosen, r.top()), pos2(chosen, r.bottom())], Stroke::new(1., Color32::WHITE));
    ui.small(format!(
        "{} · common component scale ±{scale:.7} · 380 → 780 nm; positive above / negative below zero.",
        view.label()
    ));
}
