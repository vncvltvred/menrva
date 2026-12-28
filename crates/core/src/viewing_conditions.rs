//! Forward CAM16 for hypothetical related-color viewing conditions.
//! Li et al. (2017), doi:10.1002/col.22131; CIE 248:2022.
//! The display entry uses decoded sRGB D65. The spectral owner may supply
//! verified CIE 1931 sampled XYZ and its own reference white. Neither
//! calibrates a display. Results are model correlates, not new RGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surround {
    Average,
    Dim,
    Dark,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewingConditions {
    /// Adapting field luminance LA, cd/m². Supported app range 1–1000.
    pub adapting_luminance: f64,
    /// Background Yb, relative reference white Yw=100. App range 1–100.
    pub background_luminance: f64,
    pub surround: Surround,
    /// True sets full chromatic adaptation D=1.
    pub discount_illuminant: bool,
}
impl Default for ViewingConditions {
    fn default() -> Self {
        Self {
            adapting_luminance: 64.0,
            background_luminance: 20.0,
            surround: Surround::Average,
            discount_illuminant: false,
        }
    }
}
impl ViewingConditions {
    pub fn valid(self) -> bool {
        (1.0..=1000.0).contains(&self.adapting_luminance) && (1.0..=100.0).contains(&self.background_luminance)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Appearance {
    pub j: f64,         // lightness relative to white
    pub c: f64,         // chroma
    pub h: Option<f64>, // hue angle in degrees; None for zero chroma
    pub q: f64,         // brightness
    pub m: f64,         // colorfulness
    pub s: f64,         // saturation
}
impl Appearance {
    fn finite(self) -> bool {
        [self.j, self.c, self.q, self.m, self.s].iter().all(|&v| v.is_finite() && v >= 0.0)
            && self.h.is_none_or(|h| (0.0..360.0).contains(&h))
    }
}
/// Compact numerical display for an appearance correlate (not a hue
/// angle). Preserve ordinary two-decimal presentation, except when a
/// nonzero value would round to zero. This is not a visibility threshold.
pub fn compact_correlate(value: f64) -> String {
    crate::munsell::measurement::displayed_rounded(value, 2, false)
}
type Triple = [f64; 3];
fn cat16([x, y, z]: Triple) -> Triple {
    [
        0.401288 * x + 0.650173 * y - 0.051461 * z,
        -0.250268 * x + 1.204414 * y + 0.045854 * z,
        -0.002079 * x + 0.048952 * y + 0.953127 * z,
    ]
}
fn srgb_xyz(rgb: u32) -> Triple {
    let decode = |v: u32| {
        let c = f64::from(v & 255) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let r = decode(rgb >> 16);
    let g = decode(rgb >> 8);
    let b = decode(rgb);
    [
        100.0 * (0.4123907992659595 * r + 0.3575843393838780 * g + 0.1804807884018343 * b),
        100.0 * (0.2126390058715104 * r + 0.7151686787677560 * g + 0.0721923153607337 * b),
        100.0 * (0.0193308187155919 * r + 0.1191947797946260 * g + 0.9505321522496607 * b),
    ]
}
/// Exact nominal model adopted white used by the display-code entry,
/// in relative XYZ with nominal Yw=100. This is decoded sRGB white, not
/// an ICC PCS/media white or measured display output.
pub fn display_adopted_white_xyz() -> [f64; 3] {
    srgb_xyz(0xFFFFFF)
}
/// Compute forward CAM16 on packed 0xRRGGBB. Alpha/high bits ignored.
/// None on unsupported settings or invalid numerical domain. No RGB mutation.
pub fn appearance(rgb: u32, conditions: ViewingConditions) -> Option<Appearance> {
    forward(srgb_xyz(rgb), display_adopted_white_xyz(), conditions)
}

/// Crate-internal entry for the spectral owner after its exact observer,
/// scope, common-grid integration and matched diffuser-white checks.
/// Never reinterpret RGB under a different white. The public spectral API
/// accepts typed admitted inputs instead of arbitrary tristimulus triples.
pub(crate) fn appearance_sampled_cie1931(
    sample: [f64; 3],
    white: [f64; 3],
    conditions: ViewingConditions,
) -> Option<Appearance> {
    forward(sample, white, conditions)
}

fn forward(sample: Triple, white: Triple, p: ViewingConditions) -> Option<Appearance> {
    let [wx, wy, wz] = white;
    if !p.valid()
        || !white.iter().all(|v| v.is_finite() && *v > 0.0)
        || (wy - 100.0).abs() > 1e-9
        || !sample.iter().all(|v| v.is_finite() && *v >= 0.0)
    {
        return None;
    }
    // Related-color ideal black is the zero endpoint; hue is undefined.
    if sample == [0.0; 3] {
        return Some(Appearance { j: 0.0, c: 0.0, h: None, q: 0.0, m: 0.0, s: 0.0 });
    }
    let (f, c, nc) = match p.surround {
        Surround::Average => (1.0, 0.69, 1.0),
        Surround::Dim => (0.9, 0.59, 0.9),
        Surround::Dark => (0.8, 0.525, 0.8),
    };
    let la = p.adapting_luminance;
    let d = if p.discount_illuminant { 1.0 } else { (f * (1.0 - ((-la - 42.0) / 92.0).exp() / 3.6)).clamp(0.0, 1.0) };
    let k = (5.0 * la + 1.0).recip();
    let k4 = k.powi(4);
    let fl = 0.2 * k4 * (5.0 * la) + 0.1 * (1.0 - k4).powi(2) * (5.0 * la).cbrt();
    let n = p.background_luminance / wy;
    let nbb = 0.725 * (1.0 / n).powf(0.2);
    let z = 1.48 + n.sqrt();
    let [rw, gw, bw] = cat16([wx, wy, wz]);
    if [rw, gw, bw].iter().any(|v| *v <= 0.0 || !v.is_finite()) {
        return None;
    }
    let dr = d * wy / rw + 1.0 - d;
    let dg = d * wy / gw + 1.0 - d;
    let db = d * wy / bw + 1.0 - d;
    // Li et al. Appendix A: keep response minus its common 0.1 offset.
    // In A/aw and the opponent signals that offset cancels algebraically;
    // adding and subtracting it numerically erases near-black responses.
    let compress = |v: f64, scale: f64| {
        let base = fl * v.abs() / 100.0 * scale;
        let a = if v != 0.0 && base.is_finite() && !base.is_normal() {
            // The power of a positive subnormal product is representable
            // even when the product itself would round to zero. Apply the
            // factors' powers separately, without inventing a brightness floor.
            (fl / 100.0).powf(0.42) * v.abs().powf(0.42) * scale.powf(0.42)
        } else {
            base.powf(0.42)
        };
        v.signum() * 400.0 * a / (a + 27.13)
    };
    let response =
        |[r, g, b]: Triple, scale| [compress(r * dr, scale), compress(g * dg, scale), compress(b * db, scale)];
    let [raw, gaw, baw] = response([rw, gw, bw], 1.0);
    let scale = sample.into_iter().fold(0.0_f64, f64::max);
    let [r, g, b] = if scale < f64::MIN_POSITIVE / f64::EPSILON {
        // When the sample's ordinary relative roundoff scale can be
        // subnormal, normalize before CAT16 and carry the positive scale
        // into the cone power. All original XYZ and white remain unchanged.
        response(cat16(sample.map(|v| v / scale)), scale)
    } else {
        response(cat16(sample), 1.0)
    };
    let achrom = |[rr, gg, bb]: Triple| (2.0 * rr + gg + 0.05 * bb) * nbb;
    let aw = achrom([raw, gaw, baw]);
    let a = achrom([r, g, b]);
    if !aw.is_finite() || aw <= 0.0 || !a.is_finite() || a < 0.0 {
        return None;
    }
    let j = 100.0 * (a / aw).powf(c * z);
    let fl4 = fl.powf(0.25);
    let q = (4.0 / c) * (j / 100.0).sqrt() * (aw + 4.0) * fl4;
    let oa = (r - g) + (b - g) / 11.0;
    let ob = ((r - b) + (g - b)) / 9.0;
    let h = ob.atan2(oa).to_degrees().rem_euclid(360.0);
    let et = 0.25 * ((h.to_radians() + 2.0).cos() + 3.8);
    // Unlike A and the opponent signals, t's denominator retains the
    // original common-offset contribution: 0.1*(1+1+21/20)=0.305.
    let denom = r + g + 21.0 * b / 20.0 + 0.305;
    if denom <= 0.0 || !denom.is_finite() {
        return None;
    }
    let opponent = oa.hypot(ob);
    // Suppress only cancellation at the relative floating-point response
    // resolution (a few roundoffs across the CAT and compression), not
    // small absolute chroma. Tiny chromatic stimuli can have defined hue.
    // This is numerical, not a perceptual or instrument tolerance.
    let resolution = 8.0 * f64::EPSILON * r.abs().max(g.abs()).max(b.abs());
    let opponent = if opponent <= resolution { 0.0 } else { opponent };
    let t = (50000.0 / 13.0) * nc * nbb * et * opponent / denom;
    let chroma = t.powf(0.9) * (j / 100.0).sqrt() * (1.64 - 0.29f64.powf(n)).powf(0.73);
    let m = chroma * fl4;
    let s = if q > 0.0 {
        100.0 * (m / q).sqrt()
    } else if m == 0.0 {
        0.0
    } else {
        return None;
    };
    let out = Appearance {
        j,
        c: chroma,
        h: if chroma == 0.0 { None } else { Some(if h == 360.0 { 0.0 } else { h }) },
        q,
        m,
        s,
    };
    out.finite().then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(got: f64, want: f64) {
        assert!((got - want).abs() < 1e-6, "{got} != {want}");
    }
    #[test]
    fn published_colour_cam16_reference_vectors() {
        // Colour v0.4.6, colour/appearance/tests/test_cam16.py.
        // Numeric expected vectors independent of application fixtures.
        for (xyz, w, la, want) in [
            (
                [19.01, 20.0, 21.78],
                [95.05, 100.0, 108.88],
                318.31,
                [41.73120791, 0.10335574, 217.06795977, 195.37170899, 0.10743677, 2.34501507],
            ),
            (
                [57.06, 43.06, 31.96],
                [95.05, 100.0, 108.88],
                31.83,
                [65.42828069, 49.67956420, 17.48659243, 152.06985268, 42.62473321, 52.94308868],
            ),
            (
                [3.53, 6.56, 2.14],
                [109.85, 100.0, 35.58],
                318.31,
                [21.36052893, 50.99381895, 178.86724266, 139.78582768, 53.00732582, 61.57953092],
            ),
        ] {
            let got = forward(xyz, w, ViewingConditions { adapting_luminance: la, ..Default::default() }).unwrap();
            for (value, want) in [got.j, got.c, got.h.unwrap(), got.q, got.m, got.s].into_iter().zip(want) {
                close(value, want);
            }
        }
    }
    #[test]
    fn explicit_viewing_conditions_and_neutral_endpoints() {
        let p = ViewingConditions::default();
        let black = appearance(0, p).unwrap();
        assert_eq!(black, Appearance { j: 0.0, c: 0.0, h: None, q: 0.0, m: 0.0, s: 0.0 });
        close(appearance(0xFFFFFF, p).unwrap().j, 100.0);
        let original = appearance(0xC37A39, p).unwrap();
        let bright = appearance(0xC37A39, ViewingConditions { adapting_luminance: 300.0, ..p }).unwrap();
        assert!(bright.q > original.q && bright.m > original.m);
        assert_eq!(appearance(0xFF_C37A39, p), Some(original));
        let dark = appearance(0xC37A39, ViewingConditions { surround: Surround::Dark, ..p }).unwrap();
        assert!((dark.j - original.j).abs() > 1.0);
        let altered = appearance(0xC37A39, ViewingConditions { background_luminance: 70.0, ..p }).unwrap();
        assert!((altered.j - original.j).abs() > 1.0);
        let full = appearance(0x808080, ViewingConditions { discount_illuminant: true, ..p }).unwrap();
        assert!(full.c == 0.0 && full.m == 0.0 && full.s == 0.0 && full.h.is_none());
        // Incomplete adaptation can yield a small nonzero chroma even for gray.
        let partial = appearance(0x808080, p).unwrap();
        assert!(partial.c > full.c && partial.h.is_some());
    }
    #[test]
    fn cam16_compact_correlate_preserves_small_positive_values_without_visibility_claim() {
        // Actual sRGB input with almost complete (but not exact) adaptation:
        // independent 90-digit Appendix A reference predicts C=1.75261589706864e-5.
        let p = ViewingConditions { adapting_luminance: 1000., ..Default::default() };
        let small = appearance(0x010101, p).unwrap();
        assert!((small.c - 1.752615897068644e-5).abs() < 1e-10);
        assert!((small.m - 2.0041685694916936e-5).abs() < 1e-10);
        assert_eq!(compact_correlate(small.c), "1.75e-5");
        assert_eq!(compact_correlate(small.m), "2.00e-5");
        assert_eq!(compact_correlate(small.j), "1.15");
        assert_eq!(compact_correlate(small.q), "41.12");
        assert_eq!(compact_correlate(small.s), "0.07");
        assert!(small.h.is_some());
        let neutral = appearance(0x010101, ViewingConditions { discount_illuminant: true, ..p }).unwrap();
        assert_eq!((neutral.c, neutral.m, neutral.s, neutral.h), (0.0, 0.0, 0.0, None));
        assert_eq!(compact_correlate(neutral.c), "0.00");
        assert_eq!(compact_correlate(appearance(0, p).unwrap().j), "0.00");
        assert_eq!(compact_correlate(0.0049), "4.90e-3");
        assert_eq!(compact_correlate(0.0051), "0.01");
        assert_eq!(compact_correlate(1e-300), "1.00e-300");
        assert_eq!(compact_correlate(-0.0), "0.00");
        eprintln!("NATIVE CAM16 COMPACT NONZERO CORRELATE EXECUTED");
    }

    #[test]
    fn cam16_centered_response_near_black_and_subnormal_independent_controls() {
        let p = ViewingConditions::default();
        let white = [95.05, 100., 108.88];
        let tiny = f64::from_bits(1);
        // Independent 250-decimal-place calculation of Li et al. Appendix A
        // with its original +0.1 offsets (including the t denominator).
        // Compare relative errors: an absolute ordinary-scale tolerance would
        // incorrectly accept the former false black floor or all zeros.
        for (xyz, w, conditions, expected) in [
            (
                [1e-70, 2e-70, 3e-70],
                white,
                p,
                [
                    8.89498772483466e-39,
                    6.096072094529917e-44,
                    194.59331743116021,
                    2.046997500700136e-18,
                    5.543864329895693e-44,
                    1.645688523840968e-11,
                ],
            ),
            (
                [1e-300, 2e-300, 3e-300],
                white,
                p,
                [
                    3.109212167812532e-167,
                    4.138115395833785e-195,
                    194.59331743116021,
                    1.2102352970706653e-82,
                    3.763267556586233e-195,
                    5.576319391288627e-55,
                ],
            ),
            (
                [tiny, 2. * tiny, 4. * tiny],
                white,
                p,
                [
                    2.9789487415843395e-180,
                    2.2867399176782066e-210,
                    204.7176625050471,
                    3.7460722653096607e-89,
                    2.079597430079673e-210,
                    2.35614253995958e-59,
                ],
            ),
            (
                [1e-300, 2e-300, 3e-300],
                [109.85, 100., 35.58],
                ViewingConditions {
                    adapting_luminance: 1.,
                    background_luminance: 1.,
                    surround: Surround::Dark,
                    discount_illuminant: true,
                },
                [
                    7.606882425494354e-104,
                    2.2750976465789703e-163,
                    228.75307467697898,
                    5.730724087852275e-51,
                    1.4640958214755662e-163,
                    5.054520949387934e-55,
                ],
            ),
            (
                [1e-200, 2e-200, 3e-200],
                [95.047, 100., 108.883],
                ViewingConditions {
                    adapting_luminance: 1000.,
                    background_luminance: 100.,
                    surround: Surround::Dim,
                    discount_illuminant: false,
                },
                [
                    1.1193513134681796e-122,
                    6.6393633631969645e-135,
                    194.61980379264318,
                    3.529028495322790e-60,
                    7.592310098413512e-135,
                    4.6383058906890366e-36,
                ],
            ),
        ] {
            let got = appearance_sampled_cie1931(xyz, w, conditions).expect("finite admitted near-black model");
            let actual = [got.j, got.c, got.h.expect("resolved nonzero chromatic direction"), got.q, got.m, got.s];
            for (i, (v, want)) in actual.into_iter().zip(expected).enumerate() {
                assert!(v.is_finite() && v > 0., "nonzero correlate {i}");
                if i == 2 {
                    assert!((v - want).abs() < 1e-8, "h {v}, expected {want}");
                } else {
                    assert!((v / want - 1.).abs() < 5e-12, "correlate {i}: {v:e}, expected {want:e}");
                }
            }
        }
        let black = appearance_sampled_cie1931([0.; 3], white, p).unwrap();
        assert_eq!(black, Appearance { j: 0., c: 0., h: None, q: 0., m: 0., s: 0. });
        // Near-black nonzero XYZ outside the related-color model can
        // still have a negative A. Do not clamp into a false black.
        assert!(appearance_sampled_cie1931([0., 0., 1e-300], white, p).is_none());
    }

    #[test]
    fn cam16_achromatic_response_guard_is_relative_not_chroma_threshold() {
        let p = ViewingConditions::default();
        let white = [95.05, 100., 108.88];
        let sample = white.map(|v| v * 1e-300);
        let full =
            appearance_sampled_cie1931(sample, white, ViewingConditions { discount_illuminant: true, ..p }).unwrap();
        assert!(full.j > 0. && full.q > 0.);
        assert_eq!((full.c, full.h, full.m, full.s), (0., None, 0., 0.));
        let partial = appearance_sampled_cie1931(sample, white, p).unwrap();
        assert!(partial.c > 0. && partial.c < 1e-8 && partial.h.is_some() && partial.m > 0. && partial.s > 0.);
        for surround in [Surround::Average, Surround::Dim, Surround::Dark] {
            for la in [1., 64., 1000.] {
                for yb in [1., 20., 100.] {
                    let conditions = ViewingConditions {
                        surround,
                        adapting_luminance: la,
                        background_luminance: yb,
                        discount_illuminant: true,
                    };
                    for gray in 0..=255u32 {
                        let a = appearance(gray * 0x010101, conditions).unwrap();
                        assert_eq!((a.c, a.h, a.m, a.s), (0., None, 0., 0.), "gray {gray}, {conditions:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn finite_on_display_cube_and_reject_invalid_conditions() {
        let p = ViewingConditions::default();
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, 1001.0] {
            assert!(appearance(0x123456, ViewingConditions { adapting_luminance: bad, ..p }).is_none());
        }
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, 101.0] {
            assert!(appearance(0x123456, ViewingConditions { background_luminance: bad, ..p }).is_none());
        }
        for surround in [Surround::Average, Surround::Dim, Surround::Dark] {
            for la in [1.0, 64.0, 1000.0] {
                for yb in [1.0, 20.0, 100.0] {
                    for discount_illuminant in [false, true] {
                        let v = ViewingConditions {
                            adapting_luminance: la,
                            background_luminance: yb,
                            surround,
                            discount_illuminant,
                        };
                        for r in [0, 1, 64, 128, 192, 255] {
                            for g in [0, 1, 64, 128, 192, 255] {
                                for b in [0, 1, 64, 128, 192, 255] {
                                    assert!(appearance((r << 16) | (g << 8) | b, v).is_some());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
