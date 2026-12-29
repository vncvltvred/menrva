//! Discrete artist-designed trajectories through the published renotation atlas.
//! Coordinate ranking is an explicit chart ruler, not a perceptual metric.
use super::{MunsellChip, chips, notation};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Flat,
    Cylindrical,
    Conical,
    Circuit,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Flat => "Flat spiral",
            Self::Cylindrical => "Cylindrical spiral",
            Self::Conical => "Conical spiral",
            Self::Circuit => "Inclined circuit",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    pub anchor: usize,
    pub kind: Kind,
    pub steps: u8,
    /// Signed quarter-family steps (2.5 Munsell hue units each).
    pub hue_travel: i8,
    /// Endpoint for open paths; signed excursions in a closed circuit.
    pub value: i8,
    pub chroma: i8,
    pub displayable: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Request {
    pub hue: Option<f64>,
    pub value: f64,
    pub chroma: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub requested: Request,
    pub nearest: usize,
    pub selected: usize,
    pub hue_delta: Option<f64>,
    pub value_delta: f64,
    pub chroma_delta: f64,
    pub repeated: bool,
    pub exact: bool,
}
fn delta_h(a: f64, b: f64) -> f64 {
    (a - b + 50.).rem_euclid(100.) - 50.
}
fn hue_units(page: u8) -> f64 {
    ((f64::from(page) + 1.) * 2.5).rem_euclid(100.)
}
fn difference(req: Request, c: &MunsellChip) -> (Option<f64>, f64, f64) {
    (
        req.hue.zip(c.hue).map(|(h, a)| delta_h(hue_units(a), h)),
        f64::from(c.value_tenths) / 10. - req.value,
        f64::from(c.chroma) - req.chroma,
    )
}
fn rank(req: Request, displayable: bool) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (i, c) in chips().iter().enumerate() {
        if c.hue.is_none() != req.hue.is_none() || (displayable && !c.in_gamut) {
            continue;
        }
        let (h, v, ch) = difference(req, c);
        // One published lattice step on each axis contributes equally:
        // 2.5 H, 1 V, 2 C. Never interpreted as equal perceptual distance.
        let d = (h.unwrap_or(0.) / 2.5).powi(2) + v.powi(2) + (ch / 2.).powi(2);
        if best.is_none_or(|(_, old)| d < old) {
            best = Some((i, d))
        }
    }
    best.map(|(i, _)| i)
}
pub fn compose(s: Spec) -> Option<Vec<Step>> {
    let a = chips().get(s.anchor)?;
    let h = hue_units(a.hue?);
    let av = f64::from(a.value_tenths) / 10.;
    let ac = f64::from(a.chroma);
    if !(3..=24).contains(&s.steps)
        || !(-40..=40).contains(&s.hue_travel)
        || s.hue_travel == 0
        || !(-10..=10).contains(&s.value)
        || !(-38..=38).contains(&s.chroma)
    {
        return None;
    }
    if s.kind == Kind::Circuit {
        if s.hue_travel.abs() != 40 {
            return None;
        }
        // Admit the complete requested circuit, not only its sampled points.
        // A three-chip circuit otherwise samples zero sine at closure and
        // midpoint, hiding out-of-bounds excursions between those samples.
        let excursion = f64::from(s.value).abs();
        let end_chroma = ac + f64::from(s.chroma);
        if av - excursion < 0. || av + excursion > 10. || !(0.0..=38.).contains(&end_chroma) {
            return None;
        }
    }
    let mut out: Vec<Step> = Vec::with_capacity(s.steps.into());
    for n in 0..s.steps {
        let t = f64::from(n) / f64::from(s.steps - 1);
        let (v, c) = match s.kind {
            Kind::Flat => (av, ac + (f64::from(s.chroma) - ac) * t),
            Kind::Cylindrical => (av + (f64::from(s.value) - av) * t, ac),
            Kind::Conical => (av + (f64::from(s.value) - av) * t, ac + (f64::from(s.chroma) - ac) * t),
            Kind::Circuit => {
                // Exact repeat at closure, without floating-point sin(2π) noise.
                let (sin, cos) =
                    if n == 0 || n == s.steps - 1 { (0., 1.) } else { (t * std::f64::consts::TAU).sin_cos() };
                (av + f64::from(s.value) * sin, ac + f64::from(s.chroma) * (1. - cos) * 0.5)
            }
        };
        if !(0.0..=10.).contains(&v) || !(0.0..=38.).contains(&c) {
            return None;
        }
        let req = Request {
            hue: (c > 0.).then_some((h + f64::from(s.hue_travel) * 2.5 * t).rem_euclid(100.)),
            value: v,
            chroma: c,
        };
        let nearest = rank(req, false)?;
        let selected = if s.displayable { rank(req, true)? } else { nearest };
        let (hd, vd, cd) = difference(req, chips().get(selected)?);
        let exact = hd.unwrap_or(0.).abs() < 1e-9 && vd.abs() < 1e-9 && cd.abs() < 1e-9;
        let repeated = out.iter().any(|p| p.selected == selected);
        out.push(Step {
            requested: req,
            nearest,
            selected,
            hue_delta: hd,
            value_delta: vd,
            chroma_delta: cd,
            repeated,
            exact,
        });
    }
    Some(out)
}
/// The exact authored controls as a receipt: inactive axes are the fixed
/// anchor coordinates, never a hidden slider's last value. The real atlas
/// admits chromatic value_tenths only in whole steps (10, 20, ..., 90).
/// This does not alter the editable Spec, validation, or composed requests.
pub(crate) fn receipt_controls(s: Spec) -> (i8, i8) {
    let Some(anchor) = chips().get(s.anchor) else { return (s.value, s.chroma) };
    match s.kind {
        Kind::Flat => ((anchor.value_tenths / 10) as i8, s.chroma),
        Kind::Cylindrical => (s.value, anchor.chroma as i8),
        Kind::Conical | Kind::Circuit => (s.value, s.chroma),
    }
}

pub fn study_receipt(s: Spec, steps: &[Step]) -> String {
    let Some(anchor) = chips().get(s.anchor) else { return String::new() };
    let (value, chroma) = receipt_controls(s);
    let fixed_axis = match s.kind {
        Kind::Flat => " (V fixed by anchor)", // i18n: literal — canonical source receipt.
        Kind::Cylindrical => " (C fixed by anchor)", // i18n: literal — canonical source receipt.
        _ => "",
    };
    let mut out = format!(
        "Munsell {}\nanchor: {} | hue travel: {} | V/C controls: {}/{}{} | in-gamut only: {}\n", // i18n: literal — canonical source receipt.
        s.kind.label(),
        notation(anchor),
        s.hue_travel,
        value,
        chroma,
        fixed_axis,
        s.displayable
    );
    for p in steps {
        let Some(c) = chips().get(p.selected) else { return String::new() };
        out.push_str(&format!(
            "{}{}{}\n",
            notation(c),
            if !c.in_gamut { " [outside sRGB]" } else { "" },
            if p.repeated { " [repeat]" } else { "" }
        ));
    }
    out
}
/// Historical nominal V×C weight: not a physical, perceptual, or beauty law.
/// Neutral/zero-weight cases have no inverse-weight result.
pub fn inverse_area(a: usize, b: usize) -> Option<f64> {
    let (a, b) = (chips().get(a)?, chips().get(b)?);
    let wa = f64::from(a.value_tenths) * f64::from(a.chroma);
    let wb = f64::from(b.value_tenths) * f64::from(b.chroma);
    (wa > 0. && wb > 0.).then_some(100. * wb / (wa + wb))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::munsell::lookup_notation;
    #[test]
    fn path_receipt_canonical_fixed_axes_and_signed_authored_controls() {
        let anchor = lookup_notation("5R 5/2").unwrap();
        let flat = Spec { anchor, kind: Kind::Flat, steps: 3, hue_travel: 2, value: 9, chroma: 2, displayable: true };
        let same_flat = Spec { value: -4, ..flat };
        let p = compose(flat).unwrap();
        assert_eq!(compose(same_flat), Some(p.clone()));
        assert_eq!(receipt_controls(flat), (5, 2));
        let receipt = study_receipt(flat, &p);
        assert!(receipt.contains("V/C controls: 5/2 (V fixed by anchor)"));
        assert_eq!(receipt, study_receipt(same_flat, &p));
        assert_eq!(flat.value, 9);
        assert_eq!(same_flat.value, -4);

        let cyl = Spec { kind: Kind::Cylindrical, value: 7, chroma: 38, ..flat };
        let same_cyl = Spec { chroma: -9, ..cyl };
        let p = compose(cyl).unwrap();
        assert_eq!(compose(same_cyl), Some(p.clone()));
        assert_eq!(receipt_controls(cyl), (7, 2));
        let receipt = study_receipt(cyl, &p);
        assert!(receipt.contains("V/C controls: 7/2 (C fixed by anchor)"));
        assert_eq!(receipt, study_receipt(same_cyl, &p));
        assert_eq!(cyl.chroma, 38);

        // Three steps on a full turn can sample identical references at
        // the start, opposite and closure despite opposite authored travel
        // or signed excursions. Neither active control is canonicalized.
        let circuit = Spec { kind: Kind::Circuit, hue_travel: 40, value: 1, chroma: 0, ..flat };
        let reversed = Spec { hue_travel: -40, ..circuit };
        let inverse = Spec { value: -1, ..circuit };
        let p = compose(circuit).unwrap();
        let ids = |steps: &[Step]| steps.iter().map(|s| s.selected).collect::<Vec<_>>();
        for changed in [reversed, inverse] {
            let q = compose(changed).unwrap();
            assert_eq!(ids(&p), ids(&q));
            assert_ne!(study_receipt(circuit, &p), study_receipt(changed, &q));
        }
        assert_eq!(receipt_controls(circuit), (1, 0));
        assert_eq!(receipt_controls(inverse), (-1, 0));
    }

    #[test]
    fn native_path_exact_wrap_sparse_repeat_and_visible_fallback() {
        let anchor = lookup_notation("10RP 5/4").unwrap();
        let spec = Spec { anchor, kind: Kind::Flat, steps: 3, hue_travel: 2, value: 5, chroma: 4, displayable: false };
        let p = compose(spec).unwrap();
        assert_eq!(p[0].selected, anchor);
        assert_eq!(p[0].requested.hue, Some(0.));
        assert_eq!(p[1].requested.hue, Some(2.5));
        assert_eq!(p[2].requested.hue, Some(5.));
        assert!(p.iter().all(|s| s.exact));
        let p = compose(Spec { chroma: 0, steps: 4, ..spec }).unwrap();
        assert_eq!(p.last().unwrap().requested.hue, None);
        assert_eq!(p.last().unwrap().hue_delta, None);
        assert!(chips()[p.last().unwrap().selected].hue.is_none());
        assert!(p[1..3].iter().any(|s| !s.exact));
        let repeated = compose(Spec { steps: 24, hue_travel: 1, ..spec }).unwrap();
        assert_eq!(repeated.len(), 24);
        assert!(repeated.iter().any(|s| s.repeated));
        let circuit =
            compose(Spec { kind: Kind::Circuit, hue_travel: -40, value: 1, chroma: 2, steps: 8, ..spec }).unwrap();
        assert_eq!(circuit[0].selected, circuit[7].selected);
        assert!(circuit[7].repeated);
        assert!(compose(Spec { kind: Kind::Circuit, hue_travel: 40, value: 10, ..spec }).is_none());
        assert!(compose(Spec { kind: Kind::Circuit, hue_travel: 40, value: -10, steps: 24, ..spec }).is_none());
        assert!(
            compose(Spec { kind: Kind::Circuit, hue_travel: 40, value: 1, chroma: -8, steps: 3, ..spec }).is_none()
        );
        let outside = chips().iter().position(|c| c.hue.is_some() && !c.in_gamut).unwrap();
        let a = &chips()[outside];
        let spec = Spec {
            anchor: outside,
            kind: Kind::Flat,
            steps: 3,
            hue_travel: 2,
            value: 5,
            chroma: a.chroma as i8,
            displayable: true,
        };
        let p = compose(spec).unwrap();
        assert_eq!(p[0].nearest, outside);
        assert_ne!(p[0].selected, outside);
        assert!(p.iter().all(|p| chips()[p.selected].in_gamut));
        assert!(inverse_area(anchor, lookup_notation("N 5/").unwrap()).is_none());
        assert_eq!(inverse_area(anchor, anchor), Some(50.));
    }
}
