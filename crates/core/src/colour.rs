//! Colour profiles by name: the built-in RGB ones, ProCraft's own CMYK profile and those the user
//! imported (kept as .icc files in a folder the app names), and colours moved between them for
//! the colour panel.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};

use menrva_engine::cms::{CanvasIcc, IccProfile, Space};
use menrva_engine::document::Document;
use menrva_engine::profile::Profile;

use crate::CanvasSession;

/// The profiles the user imported, and the folder they are kept in.
struct Imported {
    folder: Option<PathBuf>,
    profiles: Vec<Arc<IccProfile>>,
}

static IMPORTED: Mutex<Imported> = Mutex::new(Imported { folder: None, profiles: Vec::new() });

fn imported() -> Vec<Arc<IccProfile>> {
    IMPORTED.lock().map(|i| i.profiles.clone()).unwrap_or_default()
}

/// ProCraft's own CMYK profile, read once.
fn generic_cmyk() -> Option<Arc<IccProfile>> {
    static READ: std::sync::OnceLock<Option<Arc<IccProfile>>> = std::sync::OnceLock::new();
    READ.get_or_init(|| IccProfile::parse(&menrva_engine::cmyk::profile()).map(Arc::new)).clone()
}

/// What a profile name puts a canvas in: a built-in profile, and a profile of its own if any.
pub(crate) fn resolve(name: &str) -> Option<(Profile, Option<CanvasIcc>)> {
    if let Some(p) = Profile::from_name(name) {
        return Some((p, None));
    }
    let icc = std::iter::once(generic_cmyk()).flatten().chain(imported()).find(|p| p.name == name)?;
    Some(placed(icc))
}

/// The built-in profile beside `icc`: Display P3 for a CMYK profile (its canvas's pixels are in
/// it), else the one nearest an RGB profile's name.
fn placed(icc: Arc<IccProfile>) -> (Profile, Option<CanvasIcc>) {
    let near = if icc.space == Space::Cmyk || icc.name.contains("P3") { Profile::DisplayP3 } else { Profile::Srgb };
    (near, Some(CanvasIcc(icc)))
}

/// The RGB profile named `name` (a canvas's own when it is the one named), if any.
fn rgb_named(name: &str, doc: Option<&Document>) -> Option<Arc<IccProfile>> {
    if let Some(d) = doc.filter(|d| d.profile_name() == name) {
        return Some(d.rgb_profile());
    }
    let (profile, icc) = resolve(name)?;
    let mut probe = Document::new(1, 1);
    probe.change_to(profile, icc);
    Some(probe.rgb_profile())
}

/// The table taking a canvas's colours to the screen's (as a press would print them, for a CMYK
/// canvas), for a canvas with a profile of its own; none for the built-in profiles, which the
/// display moves by matrix.
pub(crate) fn display_table(doc: &Document, screen: Profile) -> Option<menrva_engine::cms::Lut> {
    doc.icc.as_ref()?;
    use menrva_engine::cms;
    Some(cms::Lut::build(&doc.rgb_profile(), &cms::builtin(screen), doc.press().as_deref(), 33))
}

/// What [`display_table`] depends on, to know when to make it again.
pub(crate) fn table_key(doc: &Document, screen: Profile) -> Option<(usize, Profile)> {
    doc.icc.as_ref().map(|i| (Arc::as_ptr(&i.0) as usize, screen))
}

/// 0xRRGGBB as 0..1 values.
fn unpack(rgb: u32) -> [f64; 3] {
    [16, 8, 0].map(|s| f64::from((rgb >> s) & 0xFF) / 255.0)
}

/// 0..1 values as 0xRRGGBB.
fn pack(v: &[f64]) -> u32 {
    let byte = |k: usize| (v.get(k).copied().unwrap_or(0.0).clamp(0.0, 1.0) * 255.0).round() as u32;
    (byte(0) << 16) | (byte(1) << 8) | byte(2)
}

/// Tells where imported profiles are kept, and reads those already there.
#[uniffi::export]
pub fn set_profile_folder(dir: String) {
    let folder = PathBuf::from(dir);
    let mut profiles = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&folder) {
        // not one a write cut short left beside its profile
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_none_or(|e| !e.eq_ignore_ascii_case("tmp")))
            .collect();
        paths.sort();
        for path in paths {
            if let Some(p) = std::fs::read(&path).ok().and_then(|b| IccProfile::parse(&b)).filter(|p| p.can_receive()) {
                profiles.push(Arc::new(p));
            }
        }
    }
    if let Ok(mut i) = IMPORTED.lock() {
        *i = Imported { folder: Some(folder), profiles };
    }
}

/// Adds the profile in `bytes` (an .icc file) to those a canvas can be in, keeping a copy; its
/// name, or none if it isn't an RGB or CMYK profile colours can be turned into. A profile with the
/// name of one there already takes its place.
#[uniffi::export]
pub fn import_profile(bytes: Vec<u8>) -> Option<String> {
    let p = IccProfile::parse(&bytes).filter(|p| p.can_receive() && p.space != Space::Gray && !p.name.is_empty())?;
    if Profile::from_name(&p.name).is_some() || generic_cmyk().is_some_and(|g| g.name == p.name) {
        return Some(p.name);
    }
    let mut i = IMPORTED.lock().ok()?;
    if let Some(folder) = &i.folder {
        let safe: String =
            p.name.chars().map(|c| if c.is_alphanumeric() || " -_.".contains(c) { c } else { '_' }).collect();
        let _ = std::fs::create_dir_all(folder);
        // one of the same name is replaced only once this is written whole
        let file = folder.join(format!("{}.icc", safe.trim()));
        if let Err(e) = crate::project::write_atomically(&file, |f| {
            crate::storage::write(f, &bytes)
                .map_err(|e| crate::project::file_error(crate::message!("keeping a profile"), e))
        }) {
            log::error!("keeping an imported profile: {e}");
        }
    }
    let name = p.name.clone();
    i.profiles.retain(|q| q.name != name);
    i.profiles.push(Arc::new(p));
    Some(name)
}

/// The CMYK profiles a canvas can print to, by name, in the order lists show them.
#[uniffi::export]
pub fn cmyk_profiles() -> Vec<String> {
    let ours = generic_cmyk().map(|p| p.name.clone());
    ours.into_iter().chain(imported().iter().filter(|p| p.space == Space::Cmyk).map(|p| p.name.clone())).collect()
}

/// The RGB profiles a canvas can be in, by name, in the order lists show them: the built-in ones,
/// then those imported.
#[uniffi::export]
pub fn color_profiles() -> Vec<String> {
    Profile::ALL
        .iter()
        .map(|p| p.name().to_owned())
        .chain(imported().iter().filter(|p| p.space == Space::Rgb).map(|p| p.name.clone()))
        .collect()
}

/// Whether `name` is one of the built-in RGB profiles (whose colours the screen shows by matrix).
#[uniffi::export]
pub fn profile_is_built_in(name: String) -> bool {
    Profile::from_name(&name).is_some()
}

/// Whether a canvas in the profile named `profile` takes the colour panel's Display P3 colours
/// (Harmony's wheel) as they are: a P3 canvas, a CMYK one (shown in P3) and one in an imported
/// profile. A built-in sRGB one has them turned into sRGB.
#[uniffi::export]
pub fn colours_in_p3(profile: String) -> bool {
    Profile::from_name(&profile).is_none_or(|p| p == Profile::DisplayP3)
}

/// Whether the profile named `name` is a CMYK one.
#[uniffi::export]
pub fn is_cmyk_profile(name: String) -> bool {
    resolve(&name).is_some_and(|(_, icc)| icc.is_some_and(|i| i.0.space == Space::Cmyk))
}

/// An 8-bit colour (0xRRGGBB) in the RGB profile named `from` (a CMYK profile's: Display P3), as it
/// is in `to`; unchanged if either name isn't a profile.
#[uniffi::export]
pub fn convert_color(rgb: u32, from: String, to: String) -> u32 {
    match (Profile::from_name(&from), Profile::from_name(&to)) {
        (Some(from), Some(to)) => from.convert_rgb(rgb & 0xFF_FFFF, to),
        _ => match (rgb_named(&from, None), rgb_named(&to, None)) {
            (Some(a), Some(b)) => pack(&a.convert(&unpack(rgb), &b)),
            _ => rgb,
        },
    }
}

/// Read-only single-color diagnostic. All RGB integers are encoded bytes in
/// the field's explicitly documented color space, never interchangeable HEX.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileProof {
    pub source_profile: String,
    pub source_encoding: String,
    pub target_profile: String,
    pub input_rgb: u32,
    /// Target's actual encoded RGB sample after conversion; absent for CMYK.
    pub converted_rgb: Option<u32>,
    /// Actual native press pipeline's four device values (0..1), not a recipe.
    pub inks: Option<[f64; 4]>,
    /// CMYK target's round-trip encoded original canvas RGB sample.
    pub returned_rgb: Option<u32>,
    /// Both common sRGB display references (may be clipped).
    pub before_srgb: u32,
    pub after_srgb: u32,
    pub display_delta_e00: f64,
    /// RGB-only sample if assigning target encoding without changing numbers.
    pub assigned_srgb: Option<u32>,
}
fn proof_pack(rgb: &[f64]) -> Option<u32> {
    if rgb.len() != 3 || !rgb.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)) {
        return None;
    }
    Some(pack(rgb))
}
fn proof_convert(
    rgb: u32,
    from: &IccProfile,
    to: &IccProfile,
    from_builtin: Option<Profile>,
    to_builtin: Option<Profile>,
) -> Option<u32> {
    if let (Some(a), Some(b)) = (from_builtin, to_builtin) {
        return Some(a.convert_rgb(rgb, b));
    }
    if from == to {
        return Some(rgb & 0xFF_FFFF);
    }
    proof_pack(&from.convert(&unpack(rgb), to))
}
fn proof_sample(doc: &Document, rgb: u32, target: &str) -> Option<ProfileProof> {
    let rgb = rgb & 0xFF_FFFF;
    let source_name = doc.profile_name();
    let source = doc.rgb_profile();
    let source_builtin = if doc.press().is_some() {
        Some(Profile::DisplayP3)
    } else if doc.icc.is_none() {
        Some(doc.profile)
    } else {
        None
    };
    // Exact currently owned profile beats a newly imported same-name profile.
    let (to, to_builtin, target_press) = if source_name == target {
        (source.clone(), source_builtin, doc.press())
    } else {
        let (p, icc) = resolve(target)?;
        match icc {
            Some(i) if i.0.space == Space::Cmyk => {
                (menrva_engine::cms::builtin(Profile::DisplayP3), Some(Profile::DisplayP3), Some(i.0))
            }
            Some(i) if i.0.space == Space::Rgb => (i.0, None, None),
            None => (menrva_engine::cms::builtin(p), Some(p), None),
            _ => return None,
        }
    };
    let srgb = menrva_engine::cms::builtin(Profile::Srgb);
    let common = |v: u32, profile: &IccProfile, builtin| proof_convert(v, profile, &srgb, builtin, Some(Profile::Srgb));
    let before = common(rgb, &source, source_builtin)?;
    let (converted, inks, returned, after, assigned) = if let Some(press) = target_press {
        if !press.can_receive() {
            return None;
        }
        // Exact existing proof_color chain: source RGB -> press -> source RGB.
        // Report native values, not a separate white/ink recipe.
        let device = source.convert(&unpack(rgb), &press);
        let [c, m, y, k] = device.as_slice() else {
            return None;
        };
        if !device.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)) {
            return None;
        }
        let returned = proof_pack(&press.convert(&device, &source))?;
        (None, Some([*c, *m, *y, *k]), Some(returned), common(returned, &source, source_builtin)?, None)
    } else {
        if !to.can_receive() {
            return None;
        }
        let converted = proof_convert(rgb, &source, &to, source_builtin, to_builtin)?;
        (Some(converted), None, None, common(converted, &to, to_builtin)?, Some(common(rgb, &to, to_builtin)?))
    };
    Some(ProfileProof {
        source_profile: source_name,
        source_encoding: source_builtin.map_or_else(|| source.name.clone(), |p| p.name().to_owned()),
        target_profile: target.to_owned(),
        input_rgb: rgb,
        converted_rgb: converted,
        inks,
        returned_rgb: returned,
        before_srgb: before,
        after_srgb: after,
        display_delta_e00: crate::munsell::display_difference(before, after),
        assigned_srgb: assigned,
    })
}
/// Separate read-only diagnostic of the actual source encoding and
/// selected target. Matrix proof is admitted only for known built-in
/// RGB encodings. A custom ICC, press LUT or display round-trip is not
/// silently treated as an exact gamut.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileCapabilityProof {
    pub source_profile: String,
    pub source_encoding: String,
    pub target_profile: String,
    pub target_encoding: String,
    pub route: &'static str,
    pub matrix: Option<menrva_engine::profile::MatrixGamutProof>,
    pub source_rgb: menrva_engine::cms::IccCapability,
    pub source_press: Option<menrva_engine::cms::IccCapability>,
    pub target: menrva_engine::cms::IccCapability,
}
fn capability_sample(doc: &Document, rgb: u32, target: &str) -> Option<ProfileCapabilityProof> {
    let source_name = doc.profile_name();
    let source = doc.rgb_profile();
    let source_press = doc.press();
    let source_builtin = if source_press.is_some() {
        Some(Profile::DisplayP3)
    } else if doc.icc.is_none() {
        Some(doc.profile)
    } else {
        None
    };
    // Same ownership as the existing single-color proof; no temporary
    // document conversion, assignment, brush or history mutation.
    let (to, to_builtin, target_press) = if source_name == target {
        if let Some(p) = &source_press { (p.clone(), None, true) } else { (source.clone(), source_builtin, false) }
    } else {
        let (p, icc) = resolve(target)?;
        match icc {
            Some(i) if i.0.space == Space::Cmyk => (i.0, None, true),
            Some(i) if i.0.space == Space::Rgb => (i.0, None, false),
            None => (menrva_engine::cms::builtin(p), Some(p), false),
            _ => return None,
        }
    };
    let encoded = [16, 8, 0].map(|shift| ((rgb >> shift) & 255) as f32 / 255.);
    let matrix = source_builtin.zip(to_builtin).and_then(|(a, b)| a.preclip_gamut(encoded, b));
    let target_encoding = if target_press {
        "CMYK device channels".to_owned()
    } else {
        to_builtin.map_or_else(|| to.name.clone(), |p| p.name().to_owned())
    };
    let route = if target_press {
        "Native ICC PCS D50 press round-trip; no device gamut proof"
    } else if matrix.is_some() {
        "Built-in D65 matrix path; embedded ICC tables not used"
    } else {
        "Native ICC PCS D50 transform; no exact gamut proof"
    };
    Some(ProfileCapabilityProof {
        source_profile: source_name,
        source_encoding: source_builtin.map_or_else(|| source.name.clone(), |p| p.name().to_owned()),
        target_profile: target.to_owned(),
        target_encoding,
        route,
        matrix,
        source_rgb: source.capability(),
        source_press: source_press.as_ref().map(|p| p.capability()),
        target: to.capability(),
    })
}
/// The native atlas's paint destination. A displayed profile name and an
/// encoded RGB value do not establish the destination: two documents or
/// two owned ICC profiles can have the same numbers and name.
pub struct NativeAtlasTarget {
    canvas: Weak<CanvasSession>,
    profile: Profile,
    icc: Option<CanvasIcc>,
}

/// Provenance for a detached, nominal sRGB study of the current paint.
/// Built-in matrix gamut is a known encoding cube; ICC transformations
/// do not establish an actual device or destination gamut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeAtlasStudyRoute {
    BuiltinRgb { outside_srgb: bool },
    OwnedRgbIcc,
    PressIcc,
}
/// The exact owned ICC bytes and whites at the successful sample boundary.
/// Metadata comes from the same parsed profile, never a registry lookup.
/// Equality is exact source bytes; the white metadata is derived from them.
#[derive(Clone)]
struct NativeAtlasStudyIcc {
    bytes: Arc<Vec<u8>>,
    pcs_white: [f64; 3],
    media_white: Option<[f64; 3]>,
}
impl PartialEq for NativeAtlasStudyIcc {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}
impl Eq for NativeAtlasStudyIcc {}
impl std::fmt::Debug for NativeAtlasStudyIcc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeAtlasStudyIcc")
            .field("byte_count", &self.bytes.len())
            .field("pcs_white", &self.pcs_white)
            .field("media_white", &self.media_white)
            .finish()
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeAtlasStudyReference {
    pub encoded_rgb: u32,
    pub srgb: u32,
    pub profile: String,
    pub route: NativeAtlasStudyRoute,
    icc: Option<NativeAtlasStudyIcc>,
}
impl NativeAtlasStudyReference {
    /// Theoretical D50 XYZ (Y=1), and an optional raw media-white XYZ tag.
    /// Neither is the CAM16 display model's adopted white or a measured
    /// screen/paper white. No ICC was traversed by the built-in matrix route.
    pub fn icc_whites(&self) -> Option<([f64; 3], Option<[f64; 3]>)> {
        let icc = self.icc.as_ref()?;
        Some((icc.pcs_white, icc.media_white))
    }

    /// Exact immutable source-byte identity, calculated only on request
    /// (e.g. Copy), without re-reading a path or hashing every paint color.
    pub fn icc_sha256(&self) -> Option<String> {
        use sha2::{Digest, Sha256};
        self.icc.as_ref().map(|icc| format!("{:x}", Sha256::digest(icc.bytes.as_slice())))
    }

    /// The existing compositor's nominal display-white exception, not
    /// the profile's raw media-white tag or converted PCS output.
    pub fn uses_white_override(&self) -> bool {
        self.icc.is_some() && self.encoded_rgb == 0xff_ffff
    }
}
impl NativeAtlasTarget {
    /// Read-only reference sample from the same exact owned encoding
    /// snapshot as the atlas destination. This transforms a code, not a
    /// painted/composited pixel, and never assigns or converts the canvas.
    pub fn study_reference(&self, rgb: u32) -> Option<NativeAtlasStudyReference> {
        use menrva_engine::cms::{IccPath, builtin};
        let encoded_rgb = rgb & 0xff_ffff;
        let (srgb, profile, route, icc) = if let Some(owned) = &self.icc {
            let icc = &owned.0;
            let cap = icc.capability();
            if cap.generated_fallback || cap.directory_limited {
                return None;
            }
            // Direct native D50 PCS path, as sampled by the display LUT
            // (not claiming its interpolated screen pixels). Source white
            // keeps the native compositor's explicit paper-white rule.
            let (xyz, route) = match icc.space {
                Space::Rgb
                    if matches!(cap.to_pcs, IccPath::MatrixTrc | IccPath::Table { .. })
                        && cap.from_pcs != IccPath::MatrixIdentityFallback =>
                {
                    (icc.to_xyz(&unpack(encoded_rgb)), NativeAtlasStudyRoute::OwnedRgbIcc)
                }
                Space::Cmyk
                    if matches!(cap.to_pcs, IccPath::Table { .. }) && matches!(cap.from_pcs, IccPath::Table { .. }) =>
                {
                    let xyz = builtin(Profile::DisplayP3).to_xyz(&unpack(encoded_rgb));
                    if !xyz.into_iter().all(f64::is_finite) {
                        return None;
                    }
                    let inks = icc.from_xyz(xyz);
                    if inks.len() != 4 || !inks.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)) {
                        return None;
                    }
                    (icc.to_xyz(&inks), NativeAtlasStudyRoute::PressIcc)
                }
                _ => return None,
            };
            if !xyz.into_iter().all(f64::is_finite) {
                return None;
            }
            let shown =
                if encoded_rgb == 0xffffff { 0xffffff } else { proof_pack(&builtin(Profile::Srgb).from_xyz(xyz))? };
            (
                shown,
                icc.name.clone(),
                route,
                Some(NativeAtlasStudyIcc {
                    bytes: icc.bytes.clone(),
                    pcs_white: cap.pcs_white,
                    media_white: cap.media_white,
                }),
            )
        } else {
            let normalized = [16, 8, 0].map(|s| ((encoded_rgb >> s) & 255) as f32 / 255.);
            let gamut = self.profile.preclip_gamut(normalized, Profile::Srgb)?;
            (
                self.profile.convert_rgb(encoded_rgb, Profile::Srgb),
                self.profile.name().to_owned(),
                NativeAtlasStudyRoute::BuiltinRgb { outside_srgb: gamut.outside() },
                None,
            )
        };
        Some(NativeAtlasStudyReference { encoded_rgb, srgb, profile, route, icc })
    }
}
impl PartialEq for NativeAtlasTarget {
    fn eq(&self, other: &Self) -> bool {
        self.canvas.ptr_eq(&other.canvas)
            && self.profile == other.profile
            && match (&self.icc, &other.icc) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(&a.0, &b.0) || a == b,
                _ => false,
            }
    }
}

impl CanvasSession {
    /// Native Rust only. Capture the actual document encoding under its
    /// lock, not the registry's possibly replaced profile of the same name.
    /// The weak session identity does not hold an artwork open.
    pub fn native_atlas_target(&self) -> NativeAtlasTarget {
        let st = self.shared.lock();
        NativeAtlasTarget { canvas: self.me.clone(), profile: st.doc.profile, icc: st.doc.icc.clone() }
    }

    /// A straight displayed sRGB reference sample in this artwork's
    /// actual paint RGB encoding. Read-only; the picker calls it on
    /// explicit release. A press uses its underlying Display P3 RGB,
    /// not an inverse of the printed appearance. Custom RGB profiles
    /// use the document's own ICC, never a same-name registry lookup.
    pub fn reference_display_rgb_to_canvas(&self, rgb: u32) -> Option<u32> {
        let st = self.shared.lock();
        let doc = &st.doc;
        if doc.press().is_some() {
            return Some(Profile::Srgb.convert_rgb(rgb & 0xff_ffff, Profile::DisplayP3));
        }
        if doc.icc.is_none() {
            return Some(Profile::Srgb.convert_rgb(rgb & 0xff_ffff, doc.profile));
        }
        let target = doc.rgb_profile();
        if target.space != Space::Rgb || !target.can_receive() {
            return None;
        }
        proof_convert(rgb & 0xff_ffff, &menrva_engine::cms::builtin(Profile::Srgb), &target, Some(Profile::Srgb), None)
    }

    /// Native Rust inspector only, independent of the existing proof
    /// conversion and UniFFI binding surface.
    pub fn profile_capability_proof(&self, rgb: u32, target: &str) -> Option<ProfileCapabilityProof> {
        capability_sample(&self.shared.lock().doc, rgb, target)
    }

    /// Does not change the canvas, brush, history or pending profile choice.
    pub fn profile_proof(&self, rgb: u32, target: &str) -> Option<ProfileProof> {
        proof_sample(&self.shared.lock().doc, rgb, target)
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Whether the canvas prints to a CMYK profile.
    pub fn is_cmyk(&self) -> bool {
        self.shared.lock().doc.press().is_some()
    }

    /// The canvas colour `rgb` (0xRRGGBB) as the canvas shows it: as its press would print it on a
    /// CMYK canvas, else unchanged.
    pub fn proof_color(&self, rgb: u32) -> u32 {
        let st = self.shared.lock();
        let Some(press) = st.doc.press() else { return rgb & 0xFF_FFFF };
        let rgb_profile = st.doc.rgb_profile();
        pack(&press.convert(&rgb_profile.convert(&unpack(rgb), &press), &rgb_profile))
    }

    /// The inks (cyan, magenta, yellow, black; 0..1) a CMYK canvas prints canvas colour `rgb` with;
    /// empty on an RGB canvas.
    pub fn cmyk_of(&self, rgb: u32) -> Vec<f32> {
        let st = self.shared.lock();
        let Some(press) = st.doc.press() else { return Vec::new() };
        // white is the paper
        if rgb & 0xFF_FFFF == 0xFF_FFFF {
            return vec![0.0; 4];
        }
        st.doc.rgb_profile().convert(&unpack(rgb), &press).iter().map(|&v| v as f32).collect()
    }

    /// The canvas colour (0xRRGGBB) inks `cmyk` (0..1 each) print as on a CMYK canvas; black on an
    /// RGB canvas.
    pub fn rgb_of_cmyk(&self, cmyk: Vec<f32>) -> u32 {
        let st = self.shared.lock();
        let Some(press) = st.doc.press() else { return 0 };
        let inks: Vec<f64> = (0..4).map(|k| f64::from(cmyk.get(k).copied().unwrap_or(0.0)).clamp(0.0, 1.0)).collect();
        pack(&press.convert(&inks, &st.doc.rgb_profile()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_atlas_target_history_profile_assignment_undo_redo() {
        let s = crate::tests::session(32, 32).expect("native GPU session required for profile history");
        s.set_color(0.5, 0.5, 0.5);
        let original = s.native_atlas_target();
        let color = s.color();
        assert!(s.change_profile(Profile::DisplayP3.name().to_owned()));
        let changed = s.native_atlas_target();
        assert!(changed != original);
        assert_eq!(s.color(), color);
        assert!(s.undo().is_some());
        assert!(s.native_atlas_target() == original);
        assert_eq!(s.color(), color);
        assert!(s.redo().is_some());
        assert!(s.native_atlas_target() == changed);
        assert_eq!(s.color(), color);
        eprintln!("NATIVE ATLAS TARGET ACTUAL PROFILE HISTORY EXECUTED");
    }

    #[test]
    fn native_atlas_target_distinguishes_document_and_exact_owned_profile() {
        let a = CanvasSession::new(8, 8);
        let b = CanvasSession::new(8, 8);
        for s in [&a, &b] {
            assert!(s.set_new_profile(Profile::Srgb.name().to_owned()));
            s.set_color(0.5, 0.5, 0.5);
        }
        let target = a.native_atlas_target();
        assert!(target == a.native_atlas_target());
        assert!(target != b.native_atlas_target());
        assert_eq!(a.color(), b.color());
        assert_eq!(a.profile(), b.profile());

        assert!(a.change_profile(Profile::DisplayP3.name().to_owned()));
        assert_eq!(a.color(), b.color());
        assert!(target != a.native_atlas_target());

        // Actual distinct ICC matrix data under one description. Compare
        // the documents' owned profiles, never the registry or name.
        let bytes = named("Imported A");
        let first = Arc::new(IccProfile::parse(&bytes).unwrap());
        let mut changed = bytes.clone();
        let count = u32::from_be_bytes(changed[128..132].try_into().unwrap()) as usize;
        let red = changed[132..132 + count * 12].as_chunks::<12>().0.iter().find(|tag| &tag[..4] == b"rXYZ").unwrap();
        let offset = u32::from_be_bytes(red[4..8].try_into().unwrap()) as usize + 8;
        let x = i32::from_be_bytes(changed[offset..offset + 4].try_into().unwrap());
        changed[offset..offset + 4].copy_from_slice(&(x + 256).to_be_bytes());
        let second = Arc::new(IccProfile::parse(&changed).unwrap());
        assert_eq!(first.name, second.name);
        let srgb = menrva_engine::cms::builtin(Profile::Srgb);
        assert_ne!(first.convert(&[0.6, 0.3, 0.2], &srgb), second.convert(&[0.6, 0.3, 0.2], &srgb));
        a.shared.lock().doc.assign_profile(Profile::DisplayP3, Some(CanvasIcc(first)));
        let owned = a.native_atlas_target();
        // Re-reading identical bytes in a different allocation is still
        // the same encoding. Replacing the bytes under that name is not.
        a.shared
            .lock()
            .doc
            .assign_profile(Profile::DisplayP3, Some(CanvasIcc(Arc::new(IccProfile::parse(&bytes).unwrap()))));
        assert!(owned == a.native_atlas_target());
        let name = a.profile();
        a.shared.lock().doc.assign_profile(Profile::DisplayP3, Some(CanvasIcc(second)));
        assert_eq!(a.profile(), name);
        assert!(owned != a.native_atlas_target());
        let weak = Arc::downgrade(&a);
        drop(a);
        assert!(weak.upgrade().is_none(), "native atlas receipts cannot retain a document");
        eprintln!("NATIVE ATLAS TARGET SESSION AND EXACT OWNED ICC IDENTITY EXECUTED");
    }

    #[test]
    fn native_atlas_study_reference_uses_exact_rgb_and_press_routes() {
        use menrva_engine::cms::{IccPath, Lut, builtin};
        let s = CanvasSession::new(8, 8);
        let raw = 0xA06040;
        s.set_color(160. / 255., 96. / 255., 64. / 255.);
        for (profile, want) in [(Profile::Srgb, raw), (Profile::DisplayP3, 0xAA5C38), (Profile::SrgbV4Appearance, raw)]
        {
            assert!(s.set_new_profile(profile.name().to_owned()));
            let before = (s.color(), s.edits(), s.profile());
            let target = s.native_atlas_target();
            let q = target.study_reference(raw).unwrap();
            assert_eq!((q.encoded_rgb, q.srgb, q.profile.as_str()), (raw, want, profile.name()));
            assert_eq!(q.route, NativeAtlasStudyRoute::BuiltinRgb { outside_srgb: false });
            assert!(q.icc_whites().is_none() && q.icc_sha256().is_none() && !q.uses_white_override());
            let primary = target.study_reference(0xff0000).unwrap();
            assert_eq!(primary.srgb, 0xff0000);
            assert_eq!(
                primary.route,
                NativeAtlasStudyRoute::BuiltinRgb { outside_srgb: profile == Profile::DisplayP3 }
            );
            assert_eq!((s.color(), s.edits(), s.profile()), before);
        }
        // Exact document-owned RGB bytes override the nearest built-in
        // P3 profile and do not depend on a registry name.
        let icc = Arc::new(IccProfile::parse(&menrva_engine::icc::icc(Profile::Srgb)).unwrap());
        s.shared.lock().doc.assign_profile(Profile::DisplayP3, Some(CanvasIcc(icc.clone())));
        let q = s.native_atlas_target().study_reference(raw).unwrap();
        assert_eq!((q.srgb, q.route), (raw, NativeAtlasStudyRoute::OwnedRgbIcc));
        assert_eq!(q.profile, icc.name);
        assert_eq!(q.icc_whites(), Some((menrva_engine::cms::D50, icc.capability().media_white)));
        assert_ne!(q.srgb, Profile::DisplayP3.convert_rgb(raw, Profile::Srgb));
        assert!(!q.uses_white_override());

        // Native display-LUT grid point independently checks the exact
        // PCS press round trip. It is not the inverse RGB picker or gamut proof.
        assert!(s.set_new_profile(menrva_engine::cmyk::NAME.to_owned()));
        let press = generic_cmyk().unwrap();
        let before = (s.color(), s.edits(), s.profile());
        let q = s.native_atlas_target().study_reference(0xff0000).unwrap();
        let grid = Lut::build(&builtin(Profile::DisplayP3), &builtin(Profile::Srgb), Some(&press), 2);
        let oracle = grid.apply([1., 0., 0.]).into_iter().map(f64::from).collect::<Vec<_>>();
        let grid_code = proof_pack(&oracle).unwrap();
        for shift in [16, 8, 0] {
            // LUT stores f32; direct PCS calculation retains f64 until the
            // final RGB8 quantization. A half-code tie may differ by one.
            assert!(((q.srgb >> shift) & 255).abs_diff((grid_code >> shift) & 255) <= 1);
        }
        let direct_pcs = builtin(Profile::DisplayP3).to_xyz(&[1., 0., 0.]);
        let direct = builtin(Profile::Srgb).from_xyz(press.to_xyz(&press.from_xyz(direct_pcs)));
        assert_eq!(q.srgb, proof_pack(&direct).unwrap());
        assert_eq!(q.route, NativeAtlasStudyRoute::PressIcc);
        assert_eq!(q.profile, press.name);
        // The generated press's modeled paper Lab [95,0,-2] is distinct
        // from theoretical PCS D50. Independent s15Fixed16 tag values.
        let paper = [55366., 57422., 48868.].map(|v| v / 65536.);
        assert_eq!(q.icc_whites(), Some((menrva_engine::cms::D50, Some(paper))));
        assert!(!q.uses_white_override());
        let white = s.native_atlas_target().study_reference(0xffffff).unwrap();
        assert_eq!(white.srgb, 0xffffff);
        assert!(white.uses_white_override());
        assert_eq!(white.icc_whites(), q.icc_whites());
        assert_eq!(white.icc_sha256(), q.icc_sha256());
        assert_eq!((s.color(), s.edits(), s.profile()), before);

        // The legacy ICC parser accepts a singular inverse. The new
        // reference must not label that fallback as a managed sample.
        let mut bytes = menrva_engine::icc::icc(Profile::Srgb);
        let count = u32::from_be_bytes(bytes[128..132].try_into().unwrap()) as usize;
        let offset = |b: &[u8], tag: &[u8; 4]| {
            let row = b[132..132 + count * 12].as_chunks::<12>().0.iter().find(|r| &r[..4] == tag).unwrap();
            u32::from_be_bytes(row[4..8].try_into().unwrap()) as usize
        };
        let at = offset(&bytes, b"rXYZ");
        let red = bytes[at + 8..at + 20].to_vec();
        for tag in [b"gXYZ", b"bXYZ"] {
            let at = offset(&bytes, tag);
            bytes[at + 8..at + 20].copy_from_slice(&red);
        }
        let invalid = Arc::new(IccProfile::parse(&bytes).unwrap());
        assert_eq!(invalid.capability().from_pcs, IccPath::MatrixIdentityFallback);
        s.shared.lock().doc.assign_profile(Profile::Srgb, Some(CanvasIcc(invalid)));
        assert!(s.native_atlas_target().study_reference(raw).is_none());
        eprintln!("NATIVE ATLAS STUDY EXACT PROFILE, CLIPPING, ICC PRESS AND REFUSAL EXECUTED");
    }

    #[test]
    fn native_atlas_study_same_name_same_rgb_owns_exact_icc_white_and_digest() {
        use menrva_engine::cms::D50;
        use sha2::{Digest, Sha256};
        let s = CanvasSession::new(8, 8);
        let bytes = named("Imported A");
        let count = u32::from_be_bytes(bytes[128..132].try_into().unwrap()) as usize;
        let directory = bytes[132..132 + count * 12].as_chunks::<12>().0.iter();
        let at = 132 + 12 * directory.clone().position(|r| &r[..4] == b"wtpt").unwrap();
        let xyz = u32::from_be_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize + 8;
        let x = i32::from_be_bytes(bytes[xyz..xyz + 4].try_into().unwrap());
        let mut changed = bytes.clone();
        changed[xyz..xyz + 4].copy_from_slice(&(x + 256).to_be_bytes());
        let mut without_tag = bytes.clone();
        without_tag[at..at + 4].copy_from_slice(b"zzzz");
        let raw = 0xA06040;
        let profile = |b: &[u8]| Arc::new(IccProfile::parse(b).unwrap());

        s.shared.lock().doc.assign_profile(Profile::DisplayP3, Some(CanvasIcc(profile(&bytes))));
        let first = s.native_atlas_target().study_reference(raw).unwrap();
        s.shared.lock().doc.assign_profile(Profile::DisplayP3, Some(CanvasIcc(profile(&changed))));
        let second = s.native_atlas_target().study_reference(raw).unwrap();
        s.shared.lock().doc.assign_profile(Profile::DisplayP3, Some(CanvasIcc(profile(&without_tag))));
        let third = s.native_atlas_target().study_reference(raw).unwrap();
        // Same RGB matrix/curve and display code: only actual source bytes
        // and raw white metadata differ, so neither code nor name is identity.
        assert_eq!(
            (first.encoded_rgb, first.srgb, &first.profile, first.route),
            (second.encoded_rgb, second.srgb, &second.profile, second.route)
        );
        assert_eq!((first.srgb, &first.profile, first.route), (third.srgb, &third.profile, third.route));
        assert_ne!(first, second);
        assert_ne!(first, third);
        let raw_white =
            [0, 4, 8].map(|i| f64::from(i32::from_be_bytes(bytes[xyz + i..xyz + i + 4].try_into().unwrap())) / 65536.);
        let mut other_white = raw_white;
        other_white[0] += 256. / 65536.;
        assert_eq!(first.icc_whites(), Some((D50, Some(raw_white))));
        assert_eq!(second.icc_whites(), Some((D50, Some(other_white))));
        assert_eq!(third.icc_whites(), Some((D50, None)));
        for (receipt, source) in [(&first, &bytes), (&second, &changed), (&third, &without_tag)] {
            assert_eq!(receipt.icc_sha256(), Some(format!("{:x}", Sha256::digest(source))));
            assert!(!receipt.uses_white_override());
        }
        // Exact admitted bytes remain owned by the detached result even when
        // the original document is closed/replaced under that same profile name.
        let weak = Arc::downgrade(&s);
        drop(s);
        assert!(weak.upgrade().is_none());
        assert_eq!(first.icc_whites(), Some((D50, Some(raw_white))));
        assert_ne!(first.icc_sha256(), second.icc_sha256());
    }

    #[test]
    fn reference_display_rgb_uses_owned_document_encoding_without_mutation() {
        for (profile, want) in
            [(Profile::Srgb, 0xff0000), (Profile::DisplayP3, 0xea3323), (Profile::SrgbV4Appearance, 0xff0000)]
        {
            let s = CanvasSession::new(8, 8);
            assert!(s.set_new_profile(profile.name().to_owned()));
            s.set_color(0.2, 0.4, 0.6);
            let (color, edits, profile) = (s.color(), s.edits(), s.profile());
            assert_eq!(s.reference_display_rgb_to_canvas(0xff0000), Some(want));
            assert_eq!(s.reference_display_rgb_to_canvas(0x121212), Some(0x121212));
            assert_eq!((s.color(), s.edits(), s.profile()), (color, edits, profile));
        }
        // A real owned custom RGB ICC (sRGB primaries but a distinct
        // document profile) must not use the nearest P3 built-in.
        let s = CanvasSession::new(8, 8);
        let custom = Arc::new(IccProfile::parse(&menrva_engine::icc::icc(Profile::Srgb)).unwrap());
        s.shared.lock().doc.assign_profile(Profile::DisplayP3, Some(CanvasIcc(custom.clone())));
        let common = menrva_engine::cms::builtin(Profile::Srgb);
        let expected = proof_pack(&common.convert(&unpack(0xdead37), &custom)).unwrap();
        assert_eq!(expected, 0xdead37);
        assert_ne!(expected, Profile::Srgb.convert_rgb(0xdead37, Profile::DisplayP3));
        let before = s.color();
        assert_eq!(s.reference_display_rgb_to_canvas(0xdead37), Some(expected));
        assert_eq!(s.color(), before);
        // Press route is explicitly underlying RGB, not inverse proof.
        let p = CanvasSession::new(8, 8);
        assert!(p.set_new_profile(menrva_engine::cmyk::NAME.to_owned()));
        assert_eq!(p.reference_display_rgb_to_canvas(0xff0000), Some(0xea3323));
        eprintln!("NATIVE REFERENCE DISPLAY SAMPLE DOCUMENT COLOR ENCODING EXECUTED");
    }

    #[test]
    fn actual_profile_capability_proof_uses_owned_encoding_and_never_changes_document() {
        let session = CanvasSession::new(8, 8);
        assert!(session.set_new_profile(Profile::DisplayP3.name().to_owned()));
        session.set_color(1., 0., 0.);
        let (profile, color) = (session.profile(), session.color());
        let r = session.profile_capability_proof(0xff0000, Profile::Srgb.name()).unwrap();
        assert_eq!(r.source_encoding, Profile::DisplayP3.name());
        let matrix = r.matrix.unwrap();
        assert!(matrix.outside() && matrix.target_linear[0] > 1. && matrix.target_linear[1] < 0.);
        assert_eq!(r.target.pcs_white, menrva_engine::cms::D50);
        assert!(r.source_press.is_none());
        assert!(session.profile_capability_proof(0, "no actual profile").is_none());
        let print = session.profile_capability_proof(0xff0000, menrva_engine::cmyk::NAME).unwrap();
        assert!(print.matrix.is_none());
        assert_eq!(print.target.device, Space::Cmyk);
        assert_eq!(session.profile(), profile);
        assert_eq!(session.color(), color);
        // An imported RGB ICC uses its exact allocated profile bytes, even
        // if it has a similar matrix or label to a known encoding.
        let mut doc = Document::new(2, 2);
        let custom = Arc::new(IccProfile::parse(&named("Imported 3")).unwrap());
        doc.assign_profile(Profile::DisplayP3, Some(CanvasIcc(custom)));
        let raw = capability_sample(&doc, 0xff0000, Profile::Srgb.name()).unwrap();
        assert!(raw.matrix.is_none());
        assert_eq!(raw.source_encoding, "Imported 3");
        assert_eq!(raw.source_rgb.to_pcs, menrva_engine::cms::IccPath::MatrixTrc);
        // Actual press canvas stores RGB numbers in Display P3; target
        // RGB preclip is explicitly only that encoding, not the press gamut.
        assert!(session.set_new_profile(menrva_engine::cmyk::NAME.to_owned()));
        let p = session.profile_capability_proof(0xff0000, Profile::Srgb.name()).unwrap();
        assert_eq!(p.source_encoding, Profile::DisplayP3.name());
        assert!(p.source_press.is_some() && p.matrix.is_some());
        let same = session.profile_capability_proof(0xff0000, menrva_engine::cmyk::NAME).unwrap();
        assert!(same.matrix.is_none() && same.source_press.is_some());
    }
    #[test]
    fn profile_proof_distinguishes_assignment_conversion_and_press_without_mutation() {
        let session = CanvasSession::new(8, 8);
        assert!(session.set_new_profile(Profile::Srgb.name().to_owned()));
        session.set_color(1.0, 0.0, 0.0);
        let before_profile = session.profile();
        let before_color = session.color();
        let report = session.profile_proof(0xFF0000, Profile::DisplayP3.name()).unwrap();
        assert_eq!(report.source_profile, before_profile);
        assert_eq!(report.source_encoding, Profile::Srgb.name());
        assert_eq!(report.converted_rgb, Some(Profile::Srgb.convert_rgb(0xFF0000, Profile::DisplayP3)));
        assert_eq!(report.assigned_srgb, Some(Profile::DisplayP3.convert_rgb(0xFF0000, Profile::Srgb)));
        // A less extreme color demonstrates assignment and conversion differ in common display.
        let color = 0xB54A25;
        let distinct = session.profile_proof(color, Profile::DisplayP3.name()).unwrap();
        assert_ne!(distinct.assigned_srgb, Some(distinct.after_srgb));
        assert_eq!(distinct.before_srgb, color);
        assert!(distinct.display_delta_e00.is_finite());
        let identity = session.profile_proof(color, Profile::Srgb.name()).unwrap();
        assert_eq!(identity.converted_rgb, Some(color));
        assert_eq!(identity.display_delta_e00, 0.0);
        assert!(session.profile_proof(color, "no actual profile").is_none());
        let press = session.profile_proof(color, menrva_engine::cmyk::NAME).unwrap();
        assert!(press.converted_rgb.is_none() && press.assigned_srgb.is_none());
        assert!(press.inks.unwrap().iter().all(|v| (0.0..=1.0).contains(v)));
        assert!(press.returned_rgb.is_some());
        assert_eq!(session.profile(), before_profile);
        assert_eq!(session.color(), before_color);
        // Actual CMYK canvas uses the same native press proof_color route.
        assert!(session.set_new_profile(menrva_engine::cmyk::NAME.to_owned()));
        let current = session.profile_proof(0x00FF00, menrva_engine::cmyk::NAME).unwrap();
        assert_eq!(current.source_encoding, Profile::DisplayP3.name());
        assert_eq!(current.returned_rgb, Some(session.proof_color(0x00FF00)));
        assert_eq!(
            current.display_delta_e00,
            crate::munsell::display_difference(current.before_srgb, current.after_srgb)
        );
    }
    #[test]
    fn our_cmyk_profile_is_offered_and_resolves() {
        assert_eq!(cmyk_profiles().first().map(String::as_str), Some(menrva_engine::cmyk::NAME));
        let (profile, icc) = resolve(menrva_engine::cmyk::NAME).unwrap();
        assert_eq!(profile, Profile::DisplayP3);
        assert_eq!(icc.unwrap().0.space, Space::Cmyk);
        assert!(is_cmyk_profile(menrva_engine::cmyk::NAME.to_owned()));
        assert!(!is_cmyk_profile("Display P3".to_owned()));
        assert_eq!(resolve("sRGB IEC61966-2.1"), Some((Profile::Srgb, None)));
        assert!(resolve("no such profile").is_none());
    }

    #[test]
    fn a_cmyk_canvas_shows_through_a_table() {
        let mut doc = Document::new(4, 4);
        assert!(display_table(&doc, Profile::Srgb).is_none() && table_key(&doc, Profile::Srgb).is_none());
        let (profile, icc) = resolve(menrva_engine::cmyk::NAME).unwrap();
        doc.change_to(profile, icc);
        let table = display_table(&doc, Profile::DisplayP3).unwrap();
        // the press dulls a pure green; white stays white
        let green = table.apply([0.0, 1.0, 0.0]);
        assert!(green[0] > 0.2 && green[1] < 0.9, "{green:?}");
        assert_eq!(table.apply([1.0, 1.0, 1.0]), vec![1.0, 1.0, 1.0]);
        assert_eq!(table_key(&doc, Profile::DisplayP3), table_key(&doc.clone(), Profile::DisplayP3));
    }

    #[test]
    fn colours_move_between_profiles_by_name() {
        // built in: the matrices
        let p3_red = convert_color(0xFF0000, "sRGB IEC61966-2.1".to_owned(), "Display P3".to_owned());
        assert_eq!(p3_red, Profile::Srgb.convert_rgb(0xFF0000, Profile::DisplayP3));
        // a CMYK profile's colours are Display P3's
        let same = convert_color(0x12AB34, "Display P3".to_owned(), menrva_engine::cmyk::NAME.to_owned());
        assert!((same >> 16).abs_diff(0x12) <= 1 && ((same >> 8) & 0xFF).abs_diff(0xAB) <= 1, "{same:06x}");
        assert_eq!(convert_color(0x123456, "nothing".to_owned(), "Display P3".to_owned()), 0x123456);
    }

    #[test]
    fn the_panel_s_p3_colours_go_into_srgb_canvases_only() {
        assert!(colours_in_p3("Display P3".to_owned()));
        assert!(colours_in_p3(menrva_engine::cmyk::NAME.to_owned()));
        assert!(!colours_in_p3("sRGB IEC61966-2.1".to_owned()));
    }

    /// Display P3's profile under another name of as many letters (so no offset moves).
    fn named(name: &str) -> Vec<u8> {
        let utf16 = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
        let (from, to) = (utf16("Display P3"), utf16(name));
        assert_eq!(from.len(), to.len());
        let mut icc = menrva_engine::icc::icc(Profile::DisplayP3);
        let at = icc.windows(from.len()).position(|w| w == from).unwrap();
        icc[at..at + to.len()].copy_from_slice(&to);
        icc
    }

    #[test]
    fn an_imported_profile_is_kept_and_read_again_but_not_a_write_cut_short() {
        let dir = std::env::temp_dir().join(format!("procraft-profiles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // what a write cut short before its rename left
        std::fs::write(dir.join("Leftover 3.0.tmp"), named("Leftover 3")).unwrap();
        set_profile_folder(dir.to_string_lossy().into_owned());
        assert!(!color_profiles().iter().any(|p| p == "Leftover 3"));
        assert_eq!(import_profile(named("Imported 3")).as_deref(), Some("Imported 3"));
        assert!(color_profiles().iter().any(|p| p == "Imported 3"));
        let mut files: Vec<String> =
            std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        files.sort();
        assert_eq!(files, ["Imported 3.icc", "Leftover 3.0.tmp"]);
        // the app started again: the kept one is there, the leftover still not
        set_profile_folder(dir.to_string_lossy().into_owned());
        let names = color_profiles();
        assert!(names.iter().any(|p| p == "Imported 3") && !names.iter().any(|p| p == "Leftover 3"), "{names:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
