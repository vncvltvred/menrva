//! Read-only scientific inspector for the experimental GPUI host.
//! Capture is explicit on the serialized canvas owner. The GPUI entity never
//! receives an artwork, pixel buffer, live palette or authority to paint.

mod evidence {
    use menrva_core::{
        colour_education::{self, HarmonyPattern, LayerComparison},
        munsell::{self, SourceMetrics},
        scientific_analysis::{
            self as analysis, AlphaPolicy, AnalysisError, AnalysisOptions, Encoding, Region, RegionContrast,
            RegionSummary,
        },
        spectral_palette::{Slot as SpectralSlot, SlotSource},
        wet_optics::CapturedCell,
    };
    use std::sync::Arc;

    // A distinct inspector incarnation, even if a tab reopens on the same document.
    #[derive(Clone, Debug)]
    pub(super) struct Edition {
        origin: Arc<()>,
        pub number: u64,
    }
    impl Edition {
        pub fn first() -> Self {
            Self { origin: Arc::new(()), number: 0 }
        }
        pub fn next(&self) -> Option<Self> {
            Some(Self { origin: self.origin.clone(), number: self.number.checked_add(1)? })
        }
        pub fn matches(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.origin, &other.origin) && self.number == other.number
        }
        pub fn supersedes(&self, prior: &Self) -> bool {
            Arc::ptr_eq(&self.origin, &prior.origin) && self.number > prior.number
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Areas {
        Full,
        LeftRight,
        TopBottom,
        Centre,
    }
    impl Areas {
        pub fn label(self) -> &'static str {
            match self {
                Self::Full => "Whole sample",
                Self::LeftRight => "Left / right",
                Self::TopBottom => "Top / bottom",
                Self::Centre => "Centre",
            }
        }
        fn regions(self, width: u32, height: u32) -> Result<(Region, Option<Region>), AnalysisError> {
            if width == 0 || height == 0 {
                return Err(AnalysisError::InvalidDimensions);
            }
            if width.max(height) > analysis::MAX_ROI_SIDE {
                return Err(AnalysisError::RegionTooLarge);
            }
            let full = Region { x: 0, y: 0, width, height };
            Ok(match self {
                Self::Full => (full, None),
                Self::LeftRight if width >= 2 => {
                    let x = width / 2;
                    (Region { width: x, ..full }, Some(Region { x, width: width - x, ..full }))
                }
                Self::TopBottom if height >= 2 => {
                    let y = height / 2;
                    (Region { height: y, ..full }, Some(Region { y, height: height - y, ..full }))
                }
                Self::Centre => {
                    let (x, y) = (width / 4, height / 4);
                    (Region { x, y, width: width - 2 * x, height: height - 2 * y }, None)
                }
                _ => return Err(AnalysisError::InvalidRegion),
            })
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Ground {
        Coverage,
        Black,
        MidGrey,
        White,
    }
    impl Ground {
        pub fn label(self) -> &'static str {
            match self {
                Self::Coverage => "Alpha weighted",
                Self::Black => "Black",
                Self::MidGrey => "Grey 128",
                Self::White => "White",
            }
        }
        fn policy(self) -> AlphaPolicy {
            match self {
                Self::Coverage => AlphaPolicy::ExcludeTransparent,
                Self::Black => AlphaPolicy::CompositeOnNeutral(0),
                Self::MidGrey => AlphaPolicy::CompositeOnNeutral(128),
                Self::White => AlphaPolicy::CompositeOnNeutral(255),
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum PalettePart {
        A,
        B,
    }

    impl PalettePart {
        pub(super) fn options(
            self,
            areas: Areas,
            ground: Ground,
            [w, h]: [u32; 2],
        ) -> Result<AnalysisOptions, AnalysisError> {
            let (a, b) = areas.regions(w, h)?;
            let roi = match self {
                Self::A => a,
                Self::B => b.ok_or(AnalysisError::InvalidRegion)?,
            };
            let mut options = AnalysisOptions::new(roi);
            options.alpha = ground.policy();
            Ok(options)
        }
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct Regional {
        pub pixels: [u32; 2],
        pub encoding: Encoding,
        pub areas: Areas,
        pub ground: Ground,
        pub a: (Region, RegionSummary),
        pub comparison: Option<(Region, RegionSummary, RegionContrast)>,
    }
    impl Regional {
        pub(super) fn read(
            [w, h]: [u32; 2],
            rgba: &[u8],
            encoding: Encoding,
            areas: Areas,
            ground: Ground,
        ) -> Result<Self, AnalysisError> {
            let (a, b) = areas.regions(w, h)?;
            let summarize = |roi| {
                let mut options = AnalysisOptions::new(roi);
                options.alpha = ground.policy();
                analysis::analyze_summary(w, h, rgba, encoding, &options)
            };
            let first = summarize(a)?;
            let comparison = if let Some(second) = b {
                let other = summarize(second)?;
                Some((second, other, analysis::compare_contrasts(&first.contrasts, &other.contrasts)))
            } else {
                None
            };
            Ok(Self { pixels: [w, h], encoding, areas, ground, a: (a, first), comparison })
        }
    }

    /// Atlas evidence always starts with an exact index from the host's staged
    /// selection. A displayed colour alone has no such identity.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Atlas {
        pub index: usize,
        pub notation: String,
        pub source: SourceMetrics,
        pub in_gamut: bool,
        pub context: [LayerComparison; 2],
        pub opposite: Option<(String, Option<usize>)>,
    }
    impl Atlas {
        pub(super) fn read(index: usize) -> Option<Self> {
            let chip = munsell::chips().get(index)?;
            let source = munsell::source_metrics(index)?;
            let opposite = colour_education::harmony_targets(index, HarmonyPattern::Complementary)
                .and_then(|targets| targets.first().map(|t| (t.target_notation(), t.sample)));
            Some(Self {
                index,
                notation: munsell::notation(chip),
                source,
                in_gamut: chip.in_gamut,
                opposite,
                context: [
                    colour_education::compare_over(chip.rgb, 0, 50)?,
                    colour_education::compare_over(chip.rgb, 0xffffff, 50)?,
                ],
            })
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum SourceBasis {
        Csv { bytes: usize, sha256: String },
        VirtualSnapshotV1 { profile: u8 },
    }
    impl std::fmt::Display for SourceBasis {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Self::Csv { bytes, sha256 } => write!(f, "Retained K and S CSV · {bytes} bytes\nSHA-256\n{sha256}"),
                Self::VirtualSnapshotV1 { profile } => {
                    write!(f, "Retained virtual snapshot V1 · authored profile index {profile}")
                }
            }
        }
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct Slot {
        pub name: String,
        pub origin: SourceBasis,
        pub k_550: f64,
        pub s_550: f64,
        pub mobile: u32,
        pub fixed: u32,
    }
    #[derive(Clone, Debug, PartialEq)]
    pub struct OpticalReturn {
        pub backing: f64,
        pub relative_y: [f64; 4],
        pub rgb: u32,
        pub in_gamut: bool,
        pub max_balance_error: f64,
    }
    #[derive(Clone, Debug, PartialEq)]
    pub struct Material {
        pub at: [u32; 2],
        pub extent: [u32; 2],
        pub layer: u64,
        pub revision: u64,
        pub clock: Option<u64>,
        pub palette_id: menrva_core::spectral_palette::PaletteId,
        pub depth_scale: f64,
        pub thickness: f64,
        pub protocol: menrva_core::pigment_mixture::Protocol,
        pub light: munsell::spectral::Receipt,
        pub observer: munsell::spectral::Receipt,
        pub slots: Vec<Slot>,
        pub binder: [u32; 2],
        pub returns: [OpticalReturn; 2],
    }

    fn slot_details(slots: &[SpectralSlot; 4], mobile: [u32; 5], fixed: [u32; 5]) -> Result<Vec<Slot>, String> {
        let band = menrva_core::pigment_mixture::wavelengths()
            .iter()
            .position(|&nm| nm == 550)
            .ok_or("The 550 nm coefficient band is unavailable.")?;
        slots
            .iter()
            .zip(mobile)
            .zip(fixed)
            .map(|((s, mobile), fixed)| {
                let c = s.coefficients();
                let origin = match s.source() {
                    // Read the exact retained bytes once on the study worker.
                    // Equal coefficients can have distinct admitted sources.
                    SlotSource::Csv(bytes) => SourceBasis::Csv {
                        bytes: bytes.len(),
                        sha256: menrva_core::pigment_mixture::backing_layers::csv_source_sha256(s)
                            .ok_or("Retained coefficient CSV identity unavailable.")?,
                    },
                    SlotSource::VirtualSnapshotV1 { profile } => SourceBasis::VirtualSnapshotV1 { profile: *profile },
                };
                Ok(Slot {
                    name: s.name().to_owned(),
                    origin,
                    mobile,
                    fixed,
                    k_550: *c.absorption().get(band).ok_or("Missing K at 550 nm.")?,
                    s_550: *c.scattering().get(band).ok_or("Missing S at 550 nm.")?,
                })
            })
            .collect()
    }
    impl Material {
        pub(super) fn read(cell: &CapturedCell) -> Result<Self, String> {
            let palette = cell.palette();
            let protocol = palette.protocol();
            let mobile = cell.cell().mobile().units();
            let fixed = cell.cell().fixed().units();
            let [.., binder_mobile] = mobile;
            let [.., binder_fixed] = fixed;
            let slots = slot_details(palette.slots(), mobile, fixed)?;
            // No invented second film. These are two declared opaque neutral
            // reflectances under the same captured mobile and fixed inventory.
            let solve = |backing| -> Result<(OpticalReturn, f64), String> {
                let study = cell.study([0; 5], backing).map_err(|e| e.to_string())?;
                let r = study.only;
                Ok((
                    OpticalReturn {
                        backing: study.neutral_backing,
                        relative_y: r.relative_y,
                        rgb: r.display.rgb,
                        in_gamut: r.display.in_gamut,
                        max_balance_error: r.max_balance_error,
                    },
                    study.actual.thickness,
                ))
            };
            let (black, thickness) = solve(0.)?;
            let (white, _) = solve(1.)?;
            Ok(Self {
                at: cell.at(),
                extent: cell.extent(),
                layer: cell.layer(),
                revision: cell.revision(),
                clock: cell.age_clock(),
                palette_id: palette.id(),
                depth_scale: palette.depth_scale(),
                thickness,
                protocol: protocol.clone(),
                light: palette.light().receipt().clone(),
                observer: palette.observer().receipt().clone(),
                slots,
                binder: [binder_mobile, binder_fixed],
                returns: [black, white],
            })
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn every_split_partitions_an_odd_or_even_extent_exactly_once() -> Result<(), AnalysisError> {
            for n in 2..=512 {
                let (a, Some(b)) = Areas::LeftRight.regions(n, 3)? else { return Err(AnalysisError::InvalidRegion) };
                assert_eq!((a.x, a.width, b.x, b.x + b.width, a.height, b.height), (0, n / 2, n / 2, n, 3, 3));
                let (a, Some(b)) = Areas::TopBottom.regions(3, n)? else { return Err(AnalysisError::InvalidRegion) };
                assert_eq!((a.y, a.height, b.y, b.y + b.height, a.width, b.width), (0, n / 2, n / 2, n, 3, 3));
                let (c, other) = Areas::Centre.regions(n, n)?;
                assert!(other.is_none());
                assert_eq!((c.width + 2 * c.x, c.height + 2 * c.y), (n, n));
            }
            assert!(Areas::LeftRight.regions(1, 4).is_err());
            assert!(Areas::TopBottom.regions(2, 1).is_err());
            assert!(Areas::Centre.regions(u32::MAX, 2).is_err());
            Ok(())
        }

        #[test]
        fn no_partial_comparison_when_one_side_is_absent() -> Result<(), AnalysisError> {
            let rgba = [255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0];
            let sample = |ground| Regional::read([3, 1], &rgba, Encoding::SrgbStraightRgba8, Areas::LeftRight, ground);
            assert_eq!(sample(Ground::Coverage), Err(AnalysisError::Empty));
            let result = sample(Ground::Black)?;
            let (b, summary, delta) = result.comparison.ok_or(AnalysisError::Empty)?;
            assert_eq!((result.ground, result.a.1.included, b.x, summary.included), (Ground::Black, 1, 1, 2));
            assert_eq!(delta.delta_luminance, -1.);
            assert_eq!(sample(Ground::White)?.comparison.map(|(_, _, d)| d.delta_luminance), Some(0.));
            assert_eq!(sample(Ground::Black)?, result);
            Ok(())
        }

        #[test]
        fn display_receipt_keeps_encoding_and_origin_through_centre_crop() -> Result<(), AnalysisError> {
            let mut bytes = [0; 4 * 4 * 4];
            for (i, pixel) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                if matches!(i, 5 | 6 | 9 | 10) {
                    *pixel = [20, 30, 40, 90];
                }
            }
            let r = Regional::read([4, 4], &bytes, Encoding::SrgbPremultipliedRgba8, Areas::Centre, Ground::Coverage)?;
            assert_eq!(r.encoding, Encoding::SrgbPremultipliedRgba8);
            assert_eq!(r.a.0, Region { x: 1, y: 1, width: 2, height: 2 });
            assert_eq!((r.a.1.included, r.a.1.contrasts.weight), (4, 360));
            assert!(r.comparison.is_none());
            Ok(())
        }

        #[test]
        fn atlas_context_keeps_the_exact_row_and_a_real_missing_opposite() -> Result<(), &'static str> {
            let black = Atlas::read(munsell::lookup_notation("N 0/").ok_or("missing N0")?).ok_or("neutral")?;
            assert_eq!(black.opposite, None);
            assert!(black.source.illuminant_c_sample_xy().is_none() && black.source.raw_y_percent_mgo.is_none());
            let gap = munsell::chips()
                .iter()
                .enumerate()
                .filter(|(_, c)| !c.in_gamut)
                .filter_map(|(i, _)| Atlas::read(i))
                .find(|a| matches!(a.opposite, Some((_, None))))
                .ok_or("missing sparse control")?;
            assert!(gap.source.raw_y_percent_mgo.is_some());
            let [black, white] = gap.context;
            assert_eq!(
                (black.background, white.background, black.opacity_percent, white.opacity_percent),
                (0, 0xffffff, 50, 50)
            );
            assert_eq!(black.foreground, white.foreground);
            assert_eq!(Atlas::read(munsell::lookup_notation(&gap.notation).ok_or("lookup")?), Some(gap));
            assert!(Atlas::read(usize::MAX).is_none());
            Ok(())
        }

        #[test]
        fn receipt_samples_exact_550_nm_slot_order_and_excludes_binder() -> Result<(), String> {
            use menrva_core::pigment_mixture::{Origin, Protocol, Units};
            use std::fmt::Write as _;
            let units = Units::VirtualInverseLength;
            let p = Protocol::new(units, Origin::Model, "Virtual", "Test coefficients").map_err(|e| e.to_string())?;
            let mut csv = format!("{}\n", units.csv_header());
            for nm in (380..=780).step_by(5) {
                writeln!(csv, "{nm},{nm},{}", 800 - nm).map_err(|e| e.to_string())?;
            }
            let v = |i| SpectralSlot::virtual_snapshot(i, p.clone()).map_err(|e| e.to_string());
            let slots = [
                v(2)?,
                SpectralSlot::csv("Model ramp", p.clone(), csv.as_bytes()).map_err(|e| e.to_string())?,
                v(1)?,
                v(0)?,
            ];
            let rows = slot_details(&slots, [1, 2, 3, 4, 500], [41, 42, 43, 44, 600])?;
            assert_eq!(
                rows.iter().map(|s| (s.mobile, s.fixed)).collect::<Vec<_>>(),
                [(1, 41), (2, 42), (3, 43), (4, 44)]
            );
            let ramp = rows.get(1).ok_or("No ramp")?;
            assert_eq!((ramp.k_550, ramp.s_550), (550., 250.));
            assert_eq!(ramp.name, "Model ramp");
            let hash = "dd513b7af8fa12bf9825240ee240beeeb7d0be00652a33da352bf0a0eaf9ff09";
            assert_eq!(ramp.origin, SourceBasis::Csv { bytes: csv.len(), sha256: hash.into() });
            assert!(ramp.origin.to_string().ends_with(hash));
            let first = rows.first().ok_or("Missing virtual slot")?;
            assert_eq!(first.origin, SourceBasis::VirtualSnapshotV1 { profile: 2 });
            assert_eq!(first.origin.to_string(), "Retained virtual snapshot V1 · authored profile index 2");

            // Change the byte sequence without changing the size or any
            // coefficient. The two hashes were checked independently.
            let shifted = csv.trim_end().replacen("\n380,", "\n 380,", 1);
            assert_eq!(shifted.len(), csv.len());
            let [virtual_slot, original, one, zero] = slots;
            assert!(menrva_core::pigment_mixture::backing_layers::csv_source_sha256(&virtual_slot).is_none());
            let other = SpectralSlot::csv("Shifted", p, shifted.as_bytes()).map_err(|e| e.to_string())?;
            assert_eq!(other.coefficients(), original.coefficients());
            let second = slot_details(&[other, original, one, zero], [0; 5], [0; 5])?;
            assert_eq!(second.len(), 4);
            assert_eq!(
                second.first().ok_or("Missing shifted source")?.origin,
                SourceBasis::Csv {
                    bytes: shifted.len(),
                    sha256: "5681c0bba32c3ec0bb0c19c24ac4a7730265e576b15fd988d7486bc03aabd8fb".into(),
                }
            );
            assert_eq!(second.get(1).ok_or("Missing original source")?.origin, ramp.origin);
            Ok(())
        }

        #[test]
        fn same_number_never_reopens_an_unrelated_inspector() -> Result<(), &'static str> {
            let a = Edition::first();
            let b = a.next().ok_or("next")?;
            let other = Edition::first();
            assert!(a.matches(&a.clone()) && b.supersedes(&a));
            assert!(!a.matches(&other) && !b.supersedes(&other) && !b.supersedes(&b) && !a.supersedes(&b));
            let mut last = b;
            last.number = u64::MAX;
            assert!(last.next().is_none());
            Ok(())
        }
    }
}

// BEGIN HOST
use crate::{colour_panel::ColourPanel, dispatch::SessionToken};
use evidence::Edition;
pub use evidence::{Areas, Atlas, Ground, Material, OpticalReturn, PalettePart, Regional, Slot, SourceBasis};
use menrva_core::{
    CanvasSession, NativeAtlasTarget, ScientificSnapshotError, ScientificSource, ScientificStamp,
    material_status::{MaterialCustodyStatus, MaterialOwnerKind},
    wet_optics::CapturedCell,
};
use std::sync::{Arc, OnceLock, Weak};

/// The host supplies its active paint panel and an optional explicit canvas
/// coordinate. A display-space pointer or a reference-window point is invalid.
#[derive(Clone, Copy)]
pub struct Inputs<'a> {
    pub session: &'a Arc<CanvasSession>,
    pub token: SessionToken,
    pub colour: Option<&'a ColourPanel>,
    pub reference_index: u32,
    pub chosen_pixel: Option<[u32; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub title: String,
    pub profile: String,
    pub size: [u32; 2],
    pub edits: u64,
    pub revision: u64,
    pub material: MaterialCustodyStatus,
}
impl Document {
    fn read(s: &CanvasSession) -> Self {
        let info = s.info();
        Self {
            title: s.display_name(),
            profile: s.profile(),
            size: [info.width, info.height],
            edits: s.edits(),
            revision: info.revision,
            material: s.material_custody_status(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputSource {
    pub source: ScientificSource,
    pub stamp: Result<ScientificStamp, ScientificSnapshotError>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Available {
    pub document: Document,
    pub sources: [InputSource; 3],
    pub atlas: Option<Atlas>,
    pub extent: Option<[u32; 2]>,
    pub chosen_pixel: Option<[u32; 2]>,
}
impl Available {
    fn read(input: Inputs<'_>) -> Self {
        let s = input.session;
        let document = Document::read(s);
        let extent = match document.material.kind {
            MaterialOwnerKind::BoundSpectral | MaterialOwnerKind::BoundAged if document.material.revision.is_some() => {
                s.wet_optical_extent().filter(|&[w, h]| w > 0 && h > 0 && [w, h] == document.size)
            }
            _ => None,
        };
        let chosen_pixel = input.chosen_pixel.filter(|&[x, y]| extent.is_some_and(|[w, h]| x < w && y < h));
        let sources = [
            ScientificSource::Canvas,
            ScientificSource::ModelAlbedo,
            ScientificSource::Reference(input.reference_index),
        ]
        .map(|source| InputSource { source, stamp: s.scientific_stamp(source) });
        let atlas = input.colour.and_then(|c| c.staged_atlas(s)).and_then(Atlas::read);
        Self { document, sources, atlas, extent, chosen_pixel }
    }

    fn centre(&self) -> Option<[u32; 2]> {
        self.extent.map(|[w, h]| [w / 2, h / 2])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Study {
    Regions { source: ScientificSource, areas: Areas, ground: Ground },
    Palette { source: ScientificSource, areas: Areas, ground: Ground, part: PalettePart },
    Shadow { light: usize, percent: u8 },
    NeutralShadow { light: usize },
    Cell([u32; 2]),
}

#[derive(Clone, Debug)]
pub enum Reading {
    Regions {
        stamp: ScientificStamp,
        source_dimensions: [u32; 2],
        sample: Box<Regional>,
    },
    Palette {
        stamp: ScientificStamp,
        source_dimensions: [u32; 2],
        pixels: [u32; 2],
        areas: Areas,
        part: PalettePart,
        roi: Region,
        ground: Ground,
        alpha: AlphaPolicy,
        encoding: Encoding,
        entries: Box<[RegionSwatch]>,
        luminance: Arc<Luminance>,
    },
    Shadow(Box<menrva_core::munsell::shadow::RatioRow>),
    NeutralShadow {
        anchor: menrva_core::munsell::shadow::RatioAnchor,
        row: Box<menrva_core::munsell::shadow::RatioRow>,
    },
    Cell(Box<Material>),
}

// A refusal has no Reading to identify its source. Keep the original
// typed request and its outcome together across worker delivery.
#[derive(Clone, Debug)]
struct Completion {
    study: Study,
    result: Result<Reading, String>,
}

#[derive(Clone, Debug)]
pub struct Publication {
    edition: Edition,
    inbox: Weak<OnceLock<Request>>,
    available: Available,
    completed: Option<Completion>,
}
impl Publication {
    pub fn available(&self) -> &Available {
        &self.available
    }
    pub fn result(&self) -> Option<Result<&Reading, &str>> {
        self.completed.as_ref().map(|c| c.result.as_ref().map_err(String::as_str))
    }
    fn refusal_label(&self) -> Option<String> {
        let Completion { study, result: Err(reason) } = self.completed.as_ref()? else {
            return None;
        };
        let name = match *study {
            Study::Regions { source, areas, ground } => {
                format!("Value and contrast · {} · {} · {}", source_name(source), areas.label(), ground.label())
            }
            Study::Palette { source, areas, ground, part } => {
                format!("Palette {part:?} · {} · {} · {}", source_name(source), areas.label(), ground.label())
            }
            Study::Shadow { light, percent } => format!("Shadow · atlas index {light} · {percent}% light"),
            Study::NeutralShadow { light } => format!("Shadow · atlas index {light} · N 8/ to N 5/"),
            Study::Cell([x, y]) => format!("Spectral cell · x {x} y {y}"),
        };
        Some(format!("Last request · {name}\n{reason}"))
    }
    pub fn number(&self) -> u64 {
        self.edition.number
    }
}
struct Request {
    edition: Edition,
    study: Study,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostError {
    Detached,
    Closed,
    Exhausted,
}

/// Keep on the serialized document owner. Never poll on a GPUI render pass.
pub struct Host {
    session: Weak<CanvasSession>,
    token: SessionToken,
    target: NativeAtlasTarget,
    edition: Edition,
    available: Available,
    inbox: Arc<OnceLock<Request>>,
    port: Weak<()>,
    cell: Option<CapturedCell>,
}

fn input_settled(session: &CanvasSession) -> bool {
    session.touch_input_quiescent() && session.touch_deadline().is_none()
}

impl Host {
    pub fn open(input: Inputs<'_>) -> (Self, Port) {
        let lease = Arc::new(());
        let inbox = Arc::new(OnceLock::new());
        let edition = Edition::first();
        let available = Available::read(input);
        let host = Self {
            session: Arc::downgrade(input.session),
            token: input.token,
            target: input.session.native_atlas_target(),
            edition: edition.clone(),
            available: available.clone(),
            inbox,
            port: Arc::downgrade(&lease),
            cell: None,
        };
        let published = Publication { edition, inbox: Arc::downgrade(&host.inbox), available, completed: None };
        (host, Port { _lease: lease, published, pending: false })
    }

    fn attached(&self, input: Inputs<'_>) -> Result<(), HostError> {
        if input.token != self.token || !self.session.ptr_eq(&Arc::downgrade(input.session)) {
            return Err(HostError::Detached);
        }
        Ok(())
    }

    /// Check again before presentation if completion crosses another host turn.
    pub fn current(&self, input: Inputs<'_>, publication: &Publication) -> bool {
        self.attached(input).is_ok()
            && self.edition.matches(&publication.edition)
            && (!matches!(publication.result(), Some(Ok(_))) || input_settled(input.session))
            && self.target == input.session.native_atlas_target()
            && self.available == Available::read(input)
            && self.cell.as_ref().is_none_or(|cell| input.session.wet_optical_capture_current(cell))
    }

    /// Call on edits, focus/owner changes, reference replacement or a different
    /// staged row. A fresh issue clears every detached result and earlier request.
    pub fn invalidate(&mut self, input: Inputs<'_>) -> Result<Publication, HostError> {
        self.attached(input)?;
        self.publish(input, None, None)
    }

    fn publish(
        &mut self,
        input: Inputs<'_>,
        mut completed: Option<Completion>,
        cell: Option<CapturedCell>,
    ) -> Result<Publication, HostError> {
        let target = input.session.native_atlas_target();
        let available = Available::read(input);
        if let Some(c) = &mut completed
            && c.result.is_ok()
            && (self.target != target
                || self.available != available
                || cell.as_ref().is_some_and(|c| !input.session.wet_optical_capture_current(c))
                || !input_settled(input.session))
        {
            c.result = Err("The document or study source changed. Sample again.".into());
        }
        self.edition = self.edition.next().ok_or(HostError::Exhausted)?;
        self.target = target;
        self.available = available;
        self.cell =
            if matches!(&completed, Some(Completion { result: Ok(Reading::Cell(_)), .. })) { cell } else { None };
        // A reset can reach the port before the old wake reaches the host.
        // Even a send racing this reset can fill only the previous edition's slot.
        self.inbox = Arc::new(OnceLock::new());
        Ok(Publication {
            edition: self.edition.clone(),
            inbox: Arc::downgrade(&self.inbox),
            available: self.available.clone(),
            completed,
        })
    }

    /// One bounded request. `settled` must also cover the host's queues,
    /// returned actions, active editors, exports and document transitions.
    pub fn poll(&mut self, input: Inputs<'_>, settled: bool) -> Result<Option<Publication>, HostError> {
        self.attached(input)?;
        // Observe the offer first. Upgrading the sole port's lease claims only
        // that offer, even if the port submits and closes during this poll.
        let pending = self.inbox.get();
        let _claim = self.port.upgrade().ok_or(HostError::Closed)?;
        let Some(request) = pending else { return Ok(None) };
        if !request.edition.matches(&self.edition) {
            return Ok(None);
        }
        // A terminal edition cannot issue a receipt. Retire the offer now,
        // before sampling, since publish cannot rotate this slot on error.
        if self.edition.number == u64::MAX {
            self.inbox = Arc::default();
            return Err(HostError::Exhausted);
        }
        let study = request.study;
        let session = input.session;
        let mut capture = None;
        let result = if !settled || !input_settled(session) {
            Err("Finish the current action before sampling.".into())
        } else if self.target != session.native_atlas_target() || self.available != Available::read(input) {
            Err("The study source changed. Review the new source and sample again.".into())
        } else {
            self.measure(session, study, &mut capture)
        };
        self.publish(input, Some(Completion { study, result }), capture).map(Some)
    }

    fn measure(
        &self,
        s: &Arc<CanvasSession>,
        study: Study,
        capture: &mut Option<CapturedCell>,
    ) -> Result<Reading, String> {
        match study {
            Study::Regions { source, areas, ground } | Study::Palette { source, areas, ground, .. } => {
                let expected = self
                    .available
                    .sources
                    .iter()
                    .find(|p| p.source == source)
                    .ok_or("That reference window is no longer active.")?
                    .stamp
                    .as_ref()
                    .map_err(|e| e.to_string())?;
                if matches!(study, Study::Palette { .. }) && palette_source(source, expected.route).is_none() {
                    return Err("Only stored references and unlit model albedo support region palettes.".into());
                }
                let snapshot = s.scientific_snapshot(source).map_err(|e| e.to_string())?;
                if snapshot.stamp != *expected {
                    return Err("The source changed during capture.".into());
                }
                let p = &snapshot.pixels;
                if let Study::Palette { part, .. } = study {
                    let options = part.options(areas, ground, [p.width, p.height]).map_err(|e| e.to_string())?;
                    if Some(snapshot.encoding) != palette_source(source, snapshot.stamp.route) {
                        return Err("The palette source encoding changed.".into());
                    }
                    let prepared = s.prepare_scientific_region_palette(&snapshot, &options)?;
                    let entries = prepared.entries();
                    if prepared.source_encoding() != snapshot.encoding
                        || prepared.alpha_policy() != options.alpha
                        || !(1..=8).contains(&entries.len())
                        || entries.iter().any(|e| palette_chip(e).is_none())
                    {
                        return Err("The prepared palette has no complete display receipt.".into());
                    }
                    // Only the sealed, admitted palette snapshot reaches this path. No
                    // second capture and no approximation from the top eight colours.
                    let luminance = Luminance::read([p.width, p.height], &p.rgba, snapshot.encoding, &options)?;
                    return Ok(Reading::Palette {
                        stamp: snapshot.stamp,
                        source_dimensions: snapshot.source_dimensions,
                        pixels: [p.width, p.height],
                        areas,
                        part,
                        roi: options.roi,
                        ground,
                        alpha: prepared.alpha_policy(),
                        encoding: prepared.source_encoding(),
                        entries: entries.into(),
                        luminance: Arc::new(luminance),
                    });
                }
                let sample = Regional::read([p.width, p.height], &p.rgba, snapshot.encoding, areas, ground)
                    .map_err(|e| e.to_string())?;
                Ok(Reading::Regions {
                    stamp: snapshot.stamp,
                    source_dimensions: snapshot.source_dimensions,
                    sample: Box::new(sample),
                })
            }
            Study::Shadow { light, percent } => {
                // Read only the atlas row admitted by this host and request edition.
                let staged = self.available.atlas.as_ref().map(|a| a.index);
                shadow_row(staged, light, percent).map(|r| Reading::Shadow(Box::new(r)))
            }
            Study::NeutralShadow { light } => {
                let (anchor, row) = neutral_shadow(self.available.atlas.as_ref().map(|a| a.index), light)?;
                Ok(Reading::NeutralShadow { anchor, row: Box::new(row) })
            }
            Study::Cell(at) => {
                if self.available.extent.is_none()
                    || (Some(at) != self.available.chosen_pixel && Some(at) != self.available.centre())
                {
                    return Err("Select an admitted spectral layer and an in-bounds sample.".into());
                }
                let selected = &self.available.document.material;
                let cell = s.capture_wet_optical_cell(at)?;
                if cell.at() != at
                    || cell.layer() != selected.layer
                    || Some(cell.revision()) != selected.revision
                    || Some(cell.extent()) != self.available.extent
                    || cell.age_clock().is_some() != (selected.kind == MaterialOwnerKind::BoundAged)
                    || !s.wet_optical_capture_current(&cell)
                {
                    return Err("The selected spectral cell changed.".into());
                }
                let reading = Material::read(&cell)?;
                *capture = Some(cell);
                Ok(Reading::Cell(Box::new(reading)))
            }
        }
    }
}

/// The UI can ask for a reading. Only a later publication from this exact
/// inspector can acknowledge an operation or replace the visible receipt.
pub struct Port {
    _lease: Arc<()>,
    published: Publication,
    pending: bool,
}
impl Port {
    pub fn published(&self) -> &Publication {
        &self.published
    }
    pub fn pending(&self) -> bool {
        self.pending
    }
    pub fn request(&mut self, study: Study) -> Result<(), &'static str> {
        if self.pending {
            return Err("A study is already pending.");
        }
        let inbox = self.published.inbox.upgrade().ok_or("Study expired. Wait for an update or reopen the studio.")?;
        inbox
            .set(Request { edition: self.published.edition.clone(), study })
            .map_err(|_| "Study queue busy. Try again.")?;
        self.pending = true;
        Ok(())
    }
    pub fn acknowledge(&mut self, next: Publication) -> bool {
        if !next.edition.supersedes(&self.published.edition) {
            return false;
        }
        self.published = next;
        self.pending = false;
        true
    }
}

// BEGIN GPUI
use crate::paint_controls::Buttons;
use crate::panel_chrome::PanelTokens;
use crate::view_study_reference::REFERENCE_PAIR_BASIS;
use gpui::{Div, Role, ScrollHandle, Stateful, Window, div, prelude::*, rgb};
use menrva_core::ViewStudy;
use menrva_core::scientific_analysis::{AlphaPolicy, Encoding, Region, RegionSummary, RegionSwatch};
use reference::ReferenceStudy;

/// The desktop study's independent starting pair. Mounted paint controls
/// have button receipts only. Keep the source read-only, with no text or
/// clipboard route, and never read an artwork or brush as an implicit input.
mod reference {
    use crate::view_study_reference::{ReferencePair, ReferencePairError};
    use menrva_core::ViewStudy;

    const INPUT: [&str; 2] = ["A84636", "506F3E"];

    pub(super) struct ReferenceStudy {
        pub mode: ViewStudy,
        pub result: Result<ReferencePair, ReferencePairError>,
    }
    impl ReferenceStudy {
        pub fn new(mode: ViewStudy) -> Self {
            let [first, second] = INPUT;
            Self { mode, result: ReferencePair::parse(mode, first, second) }
        }
        pub fn select(&mut self, mode: ViewStudy) {
            if self.mode != mode {
                *self = Self::new(mode);
            }
        }
    }

    pub(super) fn neutral(mode: ViewStudy, index: usize) -> Option<(String, u32)> {
        let (value, byte) = mode.reference(index)?;
        let label = if value.fract() == 0. { format!("N{value:.0}") } else { format!("N{value:.1}") };
        Some((label, u32::from_be_bytes([0, byte, byte, byte])))
    }

    pub(super) fn comparison(pair: ReferencePair) -> [String; 2] {
        [
            format!("Before · Display ΔE00 {}", pair.before_delta_e00),
            format!("After · Display ΔE00 {}", pair.after_delta_e00),
        ]
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn neutral_legend_uses_the_selected_scale_and_its_nominal_codes() {
            for mode in ViewStudy::ALL {
                let expected: &[(&str, u8)] = match mode {
                    ViewStudy::Value3 => &[("N0", 0), ("N5", 121), ("N10", 255)],
                    ViewStudy::Value5 => &[("N0", 0), ("N2.5", 60), ("N5", 121), ("N7.5", 187), ("N10", 255)],
                    ViewStudy::Value11 => &[
                        ("N0", 0),
                        ("N1", 28),
                        ("N2", 49),
                        ("N3", 72),
                        ("N4", 96),
                        ("N5", 121),
                        ("N6", 147),
                        ("N7", 173),
                        ("N8", 200),
                        ("N9", 227),
                        ("N10", 255),
                    ],
                    _ => {
                        assert_eq!(mode.bands(), None);
                        assert_eq!(neutral(mode, 0), None);
                        continue;
                    }
                };
                assert_eq!(mode.bands(), Some(expected.len()));
                for (index, &(label, byte)) in expected.iter().enumerate() {
                    assert_eq!(neutral(mode, index), Some((label.to_owned(), u32::from(byte) * 0x010101)));
                }
                assert_eq!(neutral(mode, expected.len()), None);
            }
        }

        #[test]
        fn mode_changes_always_start_from_the_original_desktop_codes() -> Result<(), ReferencePairError> {
            let mut study = ReferenceStudy::new(ViewStudy::Off);
            for mode in ViewStudy::ALL.into_iter().chain(ViewStudy::ALL.into_iter().rev()) {
                study.select(mode);
                let pair = study.result?;
                assert_eq!(study.mode, mode);
                assert_eq!(pair, ReferencePair::parse(mode, "A84636", "506F3E")?);
                assert_eq!(pair.original_srgb, [0xa84636, 0x506f3e]);
                let [before, after] = comparison(pair);
                assert_eq!(before, format!("Before · Display ΔE00 {}", pair.before_delta_e00));
                assert_eq!(after, format!("After · Display ΔE00 {}", pair.after_delta_e00));
            }
            let normal = study.result?;
            assert_eq!(normal.mode, ViewStudy::Off);
            assert_eq!(normal.model_srgb, normal.original_srgb);
            assert_eq!(normal.after_delta_e00, normal.before_delta_e00);
            Ok(())
        }
    }
}

/// A spatial comparison of the staged source chip, independent of both
/// source-over compositing and the detached View Study reference pair.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextGrounds {
    Split,
    SameA,
    Neutral,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ContextField {
    center: u32,
    ground: u32,
    notation: &'static str,
}

impl ContextField {
    fn ground_label(self, side: &str) -> String {
        format!("Ground {side} · {}\n#{:06X}", self.notation, self.ground)
    }
}

impl ContextGrounds {
    const OPTIONS: [(Self, &'static str, &'static str); 3] = [
        (Self::Split, "context-split", "Split grounds"),
        (Self::SameA, "context-common", "Same ground A"),
        (Self::Neutral, "context-isolate", "Isolate N 5/"),
    ];

    fn fields(self, index: usize) -> Option<[ContextField; 2]> {
        use menrva_core::munsell;
        let center = munsell::chips().get(index)?.rgb;
        let field = |notation: &'static str| {
            let id = munsell::lookup_notation(notation)?;
            let chip = munsell::chips().get(id)?;
            (chip.in_gamut && chip.hue.is_none() && chip.chroma == 0 && munsell::notation(chip) == notation)
                .then_some(ContextField { center, ground: chip.rgb, notation })
        };
        match self {
            Self::Split => Some([field("N 3/")?, field("N 8/")?]),
            Self::SameA => Some([field("N 3/")?; 2]),
            Self::Neutral => Some([field("N 5/")?; 2]),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextSize {
    Small,
    Medium,
    Large,
}
impl ContextSize {
    const OPTIONS: [(Self, &'static str, &'static str); 3] = [
        (Self::Small, "context-small", "Small center"),
        (Self::Medium, "context-medium", "Medium center"),
        (Self::Large, "context-large", "Large center"),
    ];

    fn center_label(self, code: u32, in_gamut: bool) -> String {
        let preview = if in_gamut { "Nominal sRGB" } else { "Clipped sRGB" };
        format!(
            "Identical opaque centers\n{preview} #{code:06X}\nCenter diameter {:.0}% of ground diameter",
            self.ratio() * 100.
        )
    }

    fn ratio(self) -> f32 {
        match self {
            Self::Small => 0.25,
            Self::Medium => 0.44,
            Self::Large => 0.65,
        }
    }
}

#[cfg(test)]
mod context_tests {
    use super::{ContextGrounds, ContextSize};
    use menrva_core::munsell;

    #[test]
    fn context_labels_follow_the_staged_preview_and_local_geometry() -> Result<(), &'static str> {
        let index = munsell::lookup_notation("10RP 1/12").ok_or("missing clipped row")?;
        let chip = munsell::chips().get(index).ok_or("missing chip")?;
        let [a, b] = ContextGrounds::Split.fields(index).ok_or("missing grounds")?;
        assert_eq!(a.ground_label("A"), "Ground A · N 3/\n#484848");
        assert_eq!(b.ground_label("B"), "Ground B · N 8/\n#C8C8C8");
        let text = ContextSize::Medium.center_label(a.center, chip.in_gamut);
        assert!(text.contains("Clipped sRGB #52002F") && text.contains("44% of ground diameter"));
        let [left, right] = ContextGrounds::SameA.fields(index).ok_or("missing common ground")?;
        assert_eq!(left, right);
        assert_ne!(left.ground_label("A"), right.ground_label("B"));
        Ok(())
    }

    #[test]
    fn exact_neutral_grounds_preserve_even_a_clipped_candidate() -> Result<(), &'static str> {
        let rows = munsell::chips();
        let clipped = rows.iter().position(|chip| !chip.in_gamut).ok_or("missing clipped target")?;
        let neutral = munsell::lookup_notation("N 5/").ok_or("missing N5")?;
        for (grounds, expected) in [
            (ContextGrounds::Split, [("N 3/", 0x484848), ("N 8/", 0xc8c8c8)]),
            (ContextGrounds::SameA, [("N 3/", 0x484848); 2]),
            (ContextGrounds::Neutral, [("N 5/", 0x797979); 2]),
        ] {
            assert_eq!(grounds.fields(usize::MAX), None);
            for index in [clipped, neutral] {
                let pair = grounds.fields(index).ok_or("missing grounds")?;
                assert_eq!(pair.map(|f| f.center), [rows.get(index).ok_or("missing chip")?.rgb; 2]);
                assert_eq!(pair.map(|f| (f.notation, f.ground)), expected);
            }
        }
        assert_eq!(ContextSize::OPTIONS.map(|(size, _, _)| size.ratio()), [0.25, 0.44, 0.65]);
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    Value,
    Reference,
    Atlas,
    Material,
}
impl Section {
    fn title(self) -> &'static str {
        match self {
            Self::Value => "Value and contrast",
            Self::Reference => "View study · sRGB pair",
            Self::Atlas => "Munsell source",
            Self::Material => "Spectral cell",
        }
    }
}
#[derive(Clone, Copy)]
pub(crate) enum Action {
    Fold(Section),
    ReferenceMode(ViewStudy),
    ContextGrounds(ContextGrounds),
    ContextSize(ContextSize),
    Areas(Areas),
    Ground(Ground),
    Read(Study),
}

/// Wake the serialized host after a successful enqueue, including idle windows.
/// This carries no artwork, input samples or authorization for a write.
#[derive(Clone, Copy, Debug)]
pub struct StudyRequested;

impl gpui::EventEmitter<StudyRequested> for ScienceStudio {}

pub struct ScienceStudio {
    port: Port,
    section: Option<Section>,
    reference: ReferenceStudy,
    context_grounds: ContextGrounds,
    context_size: ContextSize,
    areas: Areas,
    ground: Ground,
    notice: Option<&'static str>,
    scroll: ScrollHandle,
    colors: PanelTokens,
}

fn column() -> Div {
    div().flex().flex_col().min_w_0().flex_shrink_0().gap_2()
}
fn row() -> Div {
    div().flex().flex_wrap().flex_shrink_0().gap_1()
}
// The regional stamp describes a rendered RGB readback. Its legacy
// press admission is insufficient evidence of a verified ICC proof.
fn regional_route(route: menrva_core::ScientificRoute) -> &'static str {
    match route {
        menrva_core::ScientificRoute::PressProofP3ToSrgb => {
            "Rendered RGB · Display P3 → sRGB · press capability unverified"
        }
        other => other.label(),
    }
}

/// The flat canvas cache cannot yet attest that the presented composite
/// is fresh. Admit only the two independently captured study sources.
fn palette_source(source: ScientificSource, route: menrva_core::ScientificRoute) -> Option<Encoding> {
    use menrva_core::ScientificRoute;
    match (source, route) {
        (ScientificSource::Reference(_), ScientificRoute::ReferenceProxySrgb) => Some(Encoding::SrgbStraightRgba8),
        (ScientificSource::ModelAlbedo, ScientificRoute::ModelAlbedoSrgb) => Some(Encoding::SrgbPremultipliedRgba8),
        _ => None,
    }
}

fn atlas_metrics(m: &menrva_core::munsell::SourceMetrics) -> String {
    let basis = m.raw_y_percent_mgo.map_or_else(
        || "Ideal neutral · hue undefined\nRaw MgO Y not applicable".into(),
        |y| format!("Renotation · raw MgO Y {y:.6}%"),
    );
    let sample = m.illuminant_c_sample_xy().map_or_else(
        || "Illuminant C · sample xy undefined".into(),
        |[x, y]| format!("Illuminant C · x {x:.6} · y {y:.6}"),
    );
    let [x, y, z] = m.d65_xyz;
    let [l, a, b] = m.d65_lab;
    format!(
        "{basis}\nNormalized Y {:.6}%\n{sample}\nBradford D65 · Yw 100\nXYZ  {x:.5}  {y:.5}  {z:.5}\nLab  {l:.5}  {a:.5}  {b:.5}",
        m.normalized_y_percent
    )
}

#[test]
fn staged_metrics_distinguish_raw_y_normalization_and_undefined_xy() -> Result<(), &'static str> {
    use menrva_core::munsell::{lookup_notation, source_metrics};
    let read = |name| lookup_notation(name).and_then(source_metrics).map(|m| atlas_metrics(&m)).ok_or("missing row");
    let black = read("N 0/")?;
    assert!(black.contains("sample xy undefined") && !black.contains("0.310060"));
    assert!(black.contains("Raw MgO Y not applicable") && black.contains("Normalized Y 0.000000%"));
    let neutral = read("N 8/")?;
    assert!(neutral.contains("x 0.310060 · y 0.316160") && neutral.contains("Normalized Y 57.619628%"));
    let red = read("5R 5/4")?;
    assert!(red.contains("raw MgO Y 19.770000%\nNormalized Y 19.275750%"));
    assert!(red.contains("x 0.374000 · y 0.322000") && red.contains("Bradford D65 · Yw 100"));
    Ok(())
}

const SHADOW_LEVELS: [u8; 4] = [25, 50, 75, 100];

fn shadow_row(
    staged: Option<usize>,
    light: usize,
    percent: u8,
) -> Result<menrva_core::munsell::shadow::RatioRow, String> {
    if staged != Some(light) {
        return Err("Stage the lit Munsell chip again.".into());
    }
    if !SHADOW_LEVELS.contains(&percent) {
        return Err("Choose a listed light level.".into());
    }
    menrva_core::munsell::shadow::ratio_row(light, f64::from(percent) / 100.).map_err(|e| e.to_string())
}

// Desktop shadow planner's default neutral anchors. They determine only
// the common intensity factor, never the staged subject or its hue.
fn neutral_shadow(
    staged: Option<usize>,
    light: usize,
) -> Result<(menrva_core::munsell::shadow::RatioAnchor, menrva_core::munsell::shadow::RatioRow), String> {
    use menrva_core::munsell::{lookup_notation, shadow};
    if staged != Some(light) {
        return Err("Stage the lit Munsell chip again.".into());
    }
    let lit = lookup_notation("N 8/").ok_or("Missing N 8/ light reference.")?;
    let dark = lookup_notation("N 5/").ok_or("Missing N 5/ shadow reference.")?;
    let anchor = shadow::anchor_ratio(lit, dark).map_err(|e| e.to_string())?;
    let row = shadow::ratio_row(light, anchor.ratio).map_err(|e| e.to_string())?;
    Ok((anchor, row))
}

fn shadow_summary(
    r: &menrva_core::munsell::shadow::RatioRow,
    anchor: Option<menrva_core::munsell::shadow::RatioAnchor>,
) -> Option<String> {
    use menrva_core::munsell;
    let chips = munsell::chips();
    let name = munsell::notation(chips.get(r.light)?);
    let level = if let Some(pair) = anchor {
        if pair.ratio.to_bits() != r.ratio.to_bits() {
            return None;
        }
        let lit = munsell::notation(chips.get(pair.light)?);
        let dark = munsell::notation(chips.get(pair.shadow)?);
        format!(
            "{:.4}% light remaining\nNeutral anchors {lit} → {dark}\nLinear Y ratio {:.9}",
            r.ratio * 100.,
            pair.ratio
        )
    } else {
        format!("{:.0}% light remaining", r.ratio * 100.)
    };
    let preview = r.ideal_srgb.map_or_else(
        || "Outside sRGB · preview unavailable".into(),
        |code| format!("Synthetic sRGB preview #{code:06X}"),
    );
    let nearest = chips.get(r.closest.index)?;
    let in_gamut = chips.get(r.closest_in_gamut.index).filter(|c| c.in_gamut)?;
    let matches = if r.closest.index == r.closest_in_gamut.index {
        format!("Closest atlas chip (in sRGB) · {} · {:.3}", munsell::notation(nearest), r.closest.source_delta_e00)
    } else {
        format!(
            "Closest atlas chip · {} · {:.3}\nClosest in-gamut chip · {} · {:.3}",
            munsell::notation(nearest),
            r.closest.source_delta_e00,
            munsell::notation(in_gamut),
            r.closest_in_gamut.source_delta_e00,
        )
    };
    Some(format!(
        "{name} · {level}\nNormalized Y {:.4}% → {:.4}%\nNeutral-equivalent Munsell V {:.3}\n{preview}\nSource ΔE00 · unquantized D65 Lab\n{matches}",
        r.light_normalized_y_percent, r.shadow_normalized_y_percent, r.neutral_equivalent_value
    ))
}

#[test]
fn shadow_is_a_source_ratio_with_no_clipped_fallback() -> Result<(), String> {
    use menrva_core::munsell;
    let light = munsell::lookup_notation("10RP 1/12").ok_or("missing source")?;
    let black = munsell::lookup_notation("N 0/").ok_or("missing black")?;
    assert!(shadow_row(None, light, 50).is_err());
    assert!(shadow_row(Some(black), light, 50).is_err());
    for percent in [0, 1, 99, 101, 255] {
        assert!(shadow_row(Some(light), light, percent).is_err());
    }
    let unity = shadow_row(Some(light), light, 100)?;
    let source = munsell::source_metrics(light).ok_or("missing metrics")?;
    assert_eq!(unity.d65_lab.map(f64::to_bits), source.d65_lab.map(f64::to_bits));
    assert_eq!(unity.ideal_srgb, None);
    assert_ne!(unity.closest.index, unity.closest_in_gamut.index);
    let text = shadow_summary(&unity, None).ok_or("missing alternatives")?;
    assert!(text.contains("Outside sRGB") && !text.contains('#') && text.contains("Closest in-gamut chip"));
    let dark = shadow_row(Some(black), black, 25)?;
    assert_eq!((dark.illuminant_c_xy, dark.ideal_srgb), (None, Some(0)));
    let label = shadow_summary(&dark, None).ok_or("missing neutral")?;
    assert!(label.contains("#000000") && !label.contains("Closest in-gamut chip"));
    Ok(())
}

#[test]
fn neutral_anchors_scale_the_staged_source_without_rounding() -> Result<(), String> {
    use menrva_core::munsell::{lookup_notation, shadow};
    let lit = lookup_notation("N 8/").ok_or("missing N8")?;
    let dark = lookup_notation("N 5/").ok_or("missing N5")?;
    let chip = lookup_notation("5R 5/4").ok_or("missing red")?;
    assert!(neutral_shadow(None, chip).is_err());
    assert!(neutral_shadow(Some(lit), chip).is_err());
    let (anchor, row) = neutral_shadow(Some(chip), chip)?;
    assert_eq!((anchor.light, anchor.shadow), (lit, dark));
    assert_eq!(anchor.ratio.to_bits(), row.ratio.to_bits());
    assert_eq!(row, shadow::ratio_row(chip, anchor.ratio).map_err(|e| e.to_string())?);
    assert_ne!(row.closest.index, dark);
    let text = shadow_summary(&row, Some(anchor)).ok_or("missing anchor receipt")?;
    assert!(text.contains("5R 5/4 · 33.4467% light remaining"));
    assert!(text.contains("N 8/ → N 5/") && text.contains("Linear Y ratio 0.334466649"));
    let different = shadow_row(Some(chip), chip, 50)?;
    assert!(shadow_summary(&different, Some(anchor)).is_none());
    let (_, neutral) = neutral_shadow(Some(lit), lit)?;
    assert_eq!(neutral.closest.index, dark);
    Ok(())
}

fn palette_chip(entry: &RegionSwatch) -> Option<&'static menrva_core::munsell::MunsellChip> {
    menrva_core::munsell::chips().get(entry.nearest).filter(|chip| chip.in_gamut)
}

fn palette_labels(entry: &RegionSwatch, alpha: AlphaPolicy) -> Option<(u32, String, String)> {
    let chip = palette_chip(entry)?;
    let basis = match alpha {
        AlphaPolicy::ExcludeTransparent => "source alpha weight",
        AlphaPolicy::CompositeOnNeutral(_) => "effective weight",
    };
    let sample = format!("#{:06X} · {} px · {basis} {}", entry.rgb, entry.count, entry.weight);
    let reference =
        format!("{} · #{:06X} · Display ΔE00 {:.3}", menrva_core::munsell::notation(chip), chip.rgb, entry.delta_e00);
    Some((chip.rgb, sample, reference))
}

fn retained_clock(clock: Option<u64>) -> String {
    let Some(ticks) = clock else {
        return "Palette only · no retained age book. Model time unknown.".into();
    };
    let hours = ticks as f64 / f64::from(menrva_core::oil_curing::TICKS_PER_MODEL_HOUR);
    format!(
        "Retained layer clock · {ticks} ticks ({hours:.3} model hours)\n\
        Age-book check covers the selected cell. Time progresses only through explicit model advances. \
        Painting and idle time do not advance it. Undo/redo can restore a different retained clock. \
        Individual cohort times are not reported by this capture. Actual drying time is unknown."
    )
}

#[cfg(test)]
mod palette_tests {
    use super::*;
    use menrva_core::ScientificRoute;

    #[test]
    fn absent_age_book_is_distinct_from_a_retained_zero_clock() {
        assert!(retained_clock(None).contains("Model time unknown"));
        assert!(!retained_clock(None).contains("ticks"));
        for (ticks, expected) in [(0, "0.000"), (1, "0.125"), (8, "1.000"), (13, "1.625"), (192, "24.000")] {
            let label = retained_clock(Some(ticks));
            assert!(label.contains(&format!("{ticks} ticks ({expected} model hours)")));
            assert!(label.contains("selected cell") && label.contains("Individual cohort times are not reported"));
            assert!(label.contains("Undo/redo can restore a different retained clock."));
            assert!(label.contains("Painting and idle time do not advance it."));
            assert!(label.contains("Actual drying time is unknown."));
        }
    }

    #[test]
    fn palette_admission_excludes_flat_canvas_and_mismatched_routes() {
        use ScientificRoute::*;
        for route in [BuiltinSrgb, PressProofP3ToSrgb, ModelAlbedoSrgb, P3ToSrgb, ReferenceProxySrgb] {
            assert_eq!(palette_source(ScientificSource::Canvas, route), None);
            assert_eq!(
                palette_source(ScientificSource::Reference(0), route),
                (route == ReferenceProxySrgb).then_some(Encoding::SrgbStraightRgba8)
            );
            assert_eq!(
                palette_source(ScientificSource::ModelAlbedo, route),
                (route == ModelAlbedoSrgb).then_some(Encoding::SrgbPremultipliedRgba8)
            );
        }
    }

    #[test]
    fn palette_options_keep_the_reviewed_side_and_ground() -> Result<(), String> {
        use menrva_core::scientific_analysis::region_swatches;
        let options = PalettePart::B.options(Areas::LeftRight, Ground::Coverage, [3, 1]).map_err(|e| e.to_string())?;
        assert_eq!(options.roi, Region { x: 1, y: 0, width: 2, height: 1 });
        assert_eq!(options.alpha, AlphaPolicy::ExcludeTransparent);
        assert!(PalettePart::B.options(Areas::Centre, Ground::Coverage, [3, 1]).is_err());
        let pixels = [0, 255, 0, 255, 121, 121, 121, 128, 255, 0, 0, 0];
        let read = |options| {
            region_swatches(3, 1, &pixels, Encoding::SrgbStraightRgba8, options, 8).map_err(|e| e.to_string())
        };
        let rows = read(&options)?;
        let row = rows.first().ok_or("empty coverage")?;
        assert_eq!((rows.len(), row.rgb, row.count, row.weight), (1, 0x797979, 1, 128));
        let chip = palette_chip(row).ok_or("missing display match")?;
        assert_eq!(menrva_core::munsell::notation(chip), "N 5/");
        assert_eq!((chip.rgb, row.delta_e00), (0x797979, 0.));
        let (display, sample, reference) = palette_labels(row, options.alpha).ok_or("missing labels")?;
        assert_eq!(display, chip.rgb);
        assert_eq!(sample, "#797979 · 1 px · source alpha weight 128");
        assert_eq!(reference, "N 5/ · #797979 · Display ΔE00 0.000");
        let mut invalid = row.clone();
        invalid.nearest = usize::MAX;
        assert!(palette_labels(&invalid, options.alpha).is_none());
        let composite = PalettePart::B.options(Areas::LeftRight, Ground::White, [3, 1]).map_err(|e| e.to_string())?;
        assert_eq!(composite.alpha, AlphaPolicy::CompositeOnNeutral(255));
        let opaque = read(&composite)?;
        assert_eq!(opaque.len(), 2);
        assert!(opaque.iter().all(|e| e.weight == 255));
        for entry in &opaque {
            let (_, sample, _) = palette_labels(entry, composite.alpha).ok_or("missing label")?;
            assert!(sample.contains("effective weight 255"));
        }
        assert!(opaque.iter().any(|e| e.rgb == 0xffffff));
        Ok(())
    }
}

/// Bounded evidence for the exact region used by the prepared palette.
/// Keep the core's weights and ranks. Pixel maps and pyramid levels stay
/// on the worker and are dropped before this receipt crosses the channel.
#[derive(Clone, Debug)]
pub struct Luminance {
    included: u32,
    weight: u64,
    histogram: [u64; 256],
    quantiles: [f32; 5],
    bands: Vec<menrva_core::scientific_analysis::Band>,
}

impl Luminance {
    fn read(
        [width, height]: [u32; 2],
        rgba: &[u8],
        encoding: Encoding,
        options: &menrva_core::scientific_analysis::AnalysisOptions,
    ) -> Result<Self, String> {
        let report = menrva_core::scientific_analysis::analyze(width, height, rgba, encoding, options)
            .map_err(|e| e.to_string())?;
        let weight = report.contrasts.weight;
        if report.roi != options.roi
            || weight == 0
            || report.histogram_weight.iter().sum::<u64>() != weight
            || report.bands.iter().map(|b| b.weight).sum::<u64>() != weight
        {
            return Err("The luminance report does not cover the prepared region.".into());
        }
        Ok(Self {
            included: report.included,
            weight,
            histogram: report.histogram_weight,
            quantiles: report.quantiles,
            bands: report.bands,
        })
    }

    /// Combine adjacent bins for the narrow panel only. Never infer a
    /// quantile or band assignment from bin centres or rounded Y values.
    fn columns(&self) -> [u64; 16] {
        let mut columns = [0; 16];
        for (column, bins) in columns.iter_mut().zip(self.histogram.as_chunks::<16>().0) {
            *column = bins.iter().sum();
        }
        columns
    }

    fn share(&self, weight: u64) -> String {
        let percent = 100. * weight as f64 / self.weight as f64;
        if weight > 0 && percent < 0.01 {
            "<0.01%".into()
        } else if weight < self.weight && percent > 99.99 {
            ">99.99%".into()
        } else {
            format!("{percent:.2}%")
        }
    }

    fn ranks(&self, alpha: AlphaPolicy) -> String {
        let [min, q1, median, q3, max] = self.quantiles;
        let basis = match alpha {
            AlphaPolicy::ExcludeTransparent => "source alpha-byte sum",
            AlphaPolicy::CompositeOnNeutral(_) => "effective weight after backing",
        };
        format!(
            "Relative Y · linear sRGB\n{} samples · {basis} {}\nWeighted nearest ranks\nMin {min:.4}   P25 {q1:.4}   P50 {median:.4}\nP75 {q3:.4}   Max {max:.4}",
            self.included, self.weight
        )
    }

    fn band_shares(&self) -> String {
        use std::fmt::Write;
        let mut text = "Linear Y bands · coverage share".to_owned();
        for b in &self.bands {
            let end = if b.upper == 1. { ']' } else { ')' };
            let _ = write!(text, "\n[{}, {}{end}   {} · weight {}", b.lower, b.upper, self.share(b.weight), b.weight);
        }
        text
    }
}

#[cfg(test)]
mod luminance_tests {
    use super::{Areas, Encoding, Ground, Luminance, PalettePart};

    #[test]
    fn right_region_keeps_coverage_ranks_and_last_endpoint() -> Result<(), String> {
        let bytes = [127, 127, 127, 255, 127, 127, 127, 255, 0, 0, 0, 255, 255, 255, 255, 128, 33, 33, 33, 0];
        let read = |ground| {
            let o = PalettePart::B.options(Areas::LeftRight, ground, [5, 1]).map_err(|e| e.to_string())?;
            Luminance::read([5, 1], &bytes, Encoding::SrgbStraightRgba8, &o)
        };
        let r = read(Ground::Coverage)?;
        assert_eq!((r.included, r.weight), (2, 383));
        assert_eq!(r.quantiles, [0., 0., 0., 1., 1.]);
        assert_eq!((r.histogram.first(), r.histogram.last()), (Some(&255), Some(&128)));
        assert_eq!(r.columns(), [255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128]);
        assert!(r.band_shares().contains("[0.8, 1]   33.42% · weight 128"));
        let backed = read(Ground::White)?;
        assert_eq!((backed.included, backed.weight), (3, 765));
        assert_eq!(backed.quantiles, [0., 0., 1., 1., 1.]);
        assert_eq!(backed.histogram.last(), Some(&510));
        Ok(())
    }

    #[test]
    fn bands_follow_unrounded_luminance_and_refuse_bad_inputs() -> Result<(), String> {
        let mut o = PalettePart::A.options(Areas::Full, Ground::Coverage, [2, 1]).map_err(|e| e.to_string())?;
        let cut = 0.2158605_f32;
        o.bands = vec![cut];
        let r = Luminance::read([2, 1], &[128, 128, 128, 255, 129, 129, 129, 128], Encoding::SrgbStraightRgba8, &o)?;
        assert_eq!(r.quantiles.first(), Some(&cut));
        assert_eq!(r.bands.iter().map(|b| b.weight).collect::<Vec<_>>(), [255, 128]);
        assert!(Luminance::read([2, 1], &[0; 8], Encoding::SrgbStraightRgba8, &o).is_err());
        assert!(Luminance::read([2, 1], &[255; 8], Encoding::DisplayP3Rgba8, &o).is_err());
        assert!(
            Luminance::read([2, 1], &[0, 0, 0, 255, 200, 0, 0, 128], Encoding::SrgbPremultipliedRgba8, &o).is_err()
        );
        Ok(())
    }

    #[test]
    fn premultiplied_half_coverage_and_rare_values_stay_visible() -> Result<(), String> {
        let o = PalettePart::A.options(Areas::Full, Ground::Coverage, [4, 1]).map_err(|e| e.to_string())?;
        let r = Luminance::read(
            [4, 1],
            &[0, 0, 0, 128, 128, 128, 128, 128, 0, 0, 0, 0, 0, 0, 0, 0],
            Encoding::SrgbPremultipliedRgba8,
            &o,
        )?;
        assert_eq!(r.quantiles, [0., 0., 0., 1., 1.]);
        assert_eq!(r.share(128), "50.00%");
        assert!(r.ranks(o.alpha).contains("source alpha-byte sum 256"));
        let o = PalettePart::A.options(Areas::Full, Ground::Coverage, [64, 1]).map_err(|e| e.to_string())?;
        let mut many = [255; 256];
        if let Some(pixel) = many.first_chunk_mut::<4>() {
            *pixel = [0, 0, 0, 1];
        }
        let r = Luminance::read([64, 1], &many, Encoding::SrgbStraightRgba8, &o)?;
        assert_eq!(r.share(1), "<0.01%");
        assert_eq!(r.share(63 * 255), ">99.99%");
        Ok(())
    }
}

fn source_name(source: ScientificSource) -> String {
    match source {
        ScientificSource::Canvas => "Canvas".into(),
        ScientificSource::ModelAlbedo => "Model albedo".into(),
        ScientificSource::Reference(i) => format!("Stored reference {}", u64::from(i) + 1),
    }
}
fn region_line(label: &str, r: Region, s: RegionSummary, ground: Ground) -> String {
    let c = s.contrasts;
    let weight = match ground {
        Ground::Coverage => "Source alpha-byte sum",
        Ground::Black | Ground::MidGrey | Ground::White => "Effective weight after backing · 255 per pixel",
    };
    let edges = if s.included == 1 {
        "One included sample · no adjacent comparison".to_owned()
    } else {
        format!(
            "Weighted mean of local maxima\nY {} · ab {}",
            region_number(c.mean_luma_edge),
            region_number(c.mean_chroma_edge)
        )
    };
    format!(
        "{label} · x {}  y {} · {} × {} px\n{} samples\n{weight} · {}\n\
         Mean Y {} · weighted population σ {}\nRange {} – {}\n{edges}",
        r.x,
        r.y,
        r.width,
        r.height,
        s.included,
        c.weight,
        region_number(c.mean_luminance),
        region_number(c.rms_contrast),
        region_number(c.min_luminance),
        region_number(c.max_luminance)
    )
}

// A dim nonzero mean and black can have full Michelson contrast.
fn region_number(value: f32) -> String {
    if value != 0. && value.abs() < 0.0001 { format!("{value:.3e}") } else { format!("{value:.4}") }
}

fn contrast_line(a: f32, b: f32, d: menrva_core::scientific_analysis::RegionContrast) -> String {
    let contrast = if a == 0. && b == 0. {
        "Michelson undefined · both means zero (model convention 0)".to_owned()
    } else {
        format!("Michelson of means {}", region_number(d.michelson_mean))
    };
    let sign = if d.delta_luminance.is_sign_negative() { "" } else { "+" };
    format!(
        "Mean Y · B − A {sign}{}\n{contrast}\nDistance between mean Oklab vectors {}",
        region_number(d.delta_luminance),
        region_number(d.mean_oklab_distance)
    )
}

fn backing_only(slots: impl Iterator<Item = (u32, u32)>, binder: [u32; 2]) -> Option<&'static str> {
    if !slots.eq([(0, 0); 4]) {
        return None;
    }
    Some(if binder == [0, 0] {
        "No pigment or binder stock. Only the declared backing contributes."
    } else {
        "No pigment stock. The ideal binder is transparent. Only the declared backing contributes."
    })
}

#[cfg(test)]
mod reading_tests {
    use super::*;
    use menrva_core::scientific_analysis::{AnalysisError, AnalysisOptions, analyze_summary, compare_contrasts};

    #[test]
    fn black_means_are_undefined_but_rounded_black_can_have_defined_contrast() -> Result<(), AnalysisError> {
        let options = AnalysisOptions::new(Region { x: 0, y: 0, width: 1, height: 1 });
        let read = |b| analyze_summary(1, 1, &[0, 0, b, 255], Encoding::SrgbStraightRgba8, &options);
        let black = read(0)?;
        let dim = read(1)?;
        let line = |a: RegionSummary, b: RegionSummary| {
            contrast_line(
                a.contrasts.mean_luminance,
                b.contrasts.mean_luminance,
                compare_contrasts(&a.contrasts, &b.contrasts),
            )
        };
        assert!(line(black, black).contains("undefined"));
        assert!(dim.contrasts.mean_luminance > 0.);
        assert_eq!(format!("{:.4}", dim.contrasts.mean_luminance), "0.0000");
        let value = format!("{:.3e}", dim.contrasts.mean_luminance);
        assert!(region_line("B", options.roi, dim, Ground::Coverage).contains(&format!("Mean Y {value}")));
        assert!(line(black, dim).contains(&format!("B − A +{value}")));
        assert!(line(dim, black).contains(&format!("B − A -{value}")));
        assert!(line(dim, dim).contains("B − A +0.0000"));
        assert!(line(dim, dim).contains("Michelson of means 0.0000"));
        assert!(line(black, dim).contains("Michelson of means 1.0000"));
        assert!(line(black, dim).contains("Distance between mean Oklab vectors"));
        assert!(region_line("A", options.roi, black, Ground::Coverage).contains("no adjacent comparison"));
        Ok(())
    }

    #[test]
    fn disconnected_samples_and_opaque_backing_keep_different_weights() -> Result<(), AnalysisError> {
        let roi = Region { x: 0, y: 0, width: 3, height: 1 };
        let mut options = AnalysisOptions::new(roi);
        let read = |rgba: &[u8], o: &AnalysisOptions| analyze_summary(3, 1, rgba, Encoding::SrgbStraightRgba8, o);
        let pixels = [0, 0, 0, 255, 0, 0, 0, 0, 255, 255, 255, 128];
        let source = read(&pixels, &options)?;
        assert_eq!((source.included, source.contrasts.weight), (2, 383));
        assert_eq!(source.contrasts.mean_luma_edge, 0.);
        assert!(source.contrasts.rms_contrast > 0.);
        assert!(region_line("A", roi, source, Ground::Coverage).contains("Source alpha-byte sum · 383"));
        assert!(matches!(read(&[0; 12], &options), Err(AnalysisError::Empty)));
        options.alpha = AlphaPolicy::CompositeOnNeutral(128);
        let covered = read(&pixels, &options)?;
        assert_eq!(covered.contrasts.weight, 765);
        assert!(region_line("A", roi, covered, Ground::MidGrey).contains("255 per pixel · 765"));
        assert!((read(&[0; 12], &options)?.contrasts.mean_luminance - 0.21586).abs() < 1e-5);
        Ok(())
    }

    #[test]
    fn backing_only_requires_zero_stock_in_every_actual_pigment_slot() {
        let blank = [(0, 0); 4];
        assert!(backing_only(blank.into_iter(), [0, 0]).is_some_and(|m| m.contains("No pigment or binder")));
        for binder in [[1, 0], [0, 1], [1, 1]] {
            assert!(backing_only(blank.into_iter(), binder).is_some_and(|m| m.contains("transparent")));
        }
        assert_eq!(backing_only(std::iter::empty(), [0, 0]), None);
        for at in 0..4 {
            for stock in [(1, 0), (0, 1)] {
                let mut slots = blank;
                if let Some(place) = slots.get_mut(at) {
                    *place = stock;
                }
                assert_eq!(backing_only(slots.into_iter(), [1, 1]), None);
            }
        }
    }
}

impl ScienceStudio {
    pub fn new(port: Port, colors: PanelTokens) -> Self {
        Self {
            port,
            section: Some(Section::Value),
            reference: ReferenceStudy::new(ViewStudy::Off),
            context_grounds: ContextGrounds::Split,
            context_size: ContextSize::Medium,
            areas: Areas::Full,
            ground: Ground::Coverage,
            notice: None,
            scroll: ScrollHandle::new(),
            colors,
        }
    }
    pub fn publish(&mut self, next: Publication, cx: &mut Context<Self>) -> bool {
        if !self.port.acknowledge(next) {
            return false;
        }
        self.notice = None;
        cx.notify();
        true
    }
    pub fn set_colors(&mut self, colors: PanelTokens, cx: &mut Context<Self>) {
        self.colors = colors;
        cx.notify();
    }
    #[cfg(feature = "native-viewport")]
    pub(crate) fn pending(&self) -> bool {
        self.port.pending()
    }
    pub(crate) fn act(&mut self, a: Action, cx: &mut Context<Self>) {
        match a {
            Action::Fold(section) => self.section = (self.section != Some(section)).then_some(section),
            Action::ReferenceMode(mode) => self.reference.select(mode),
            Action::ContextGrounds(grounds) => self.context_grounds = grounds,
            Action::ContextSize(size) => self.context_size = size,
            Action::Areas(areas) => self.areas = areas,
            Action::Ground(ground) => self.ground = ground,
            Action::Read(study) => {
                self.notice = self.port.request(study).err();
                if self.notice.is_none() {
                    cx.emit(StudyRequested);
                }
            }
        }
    }
    fn note(&self, text: impl Into<String>) -> Div {
        let label: String = text.into();
        div().text_xs().text_color(rgb(self.colors.secondary)).flex_shrink_0().child(label)
    }
    fn button(
        &self,
        key: impl Into<String>,
        title: impl Into<String>,
        action: Action,
        selected: bool,
        cx: &Buttons<'_, '_, Self>,
    ) -> Stateful<Div> {
        let id: String = key.into();
        let label: String = title.into();
        let c = self.colors;
        let issue = self.port.published.edition.clone();
        let name = match action {
            Action::Fold(section) => section.title().to_owned(),
            _ => label.clone(),
        };
        let base = div()
            .text_sm()
            .px_2()
            .py_1()
            .rounded_sm()
            .border_1()
            .border_color(rgb(c.divider))
            .cursor_pointer()
            .bg(rgb(c.recessed))
            .hover(move |s| s.border_color(rgb(c.focus)));
        match cx {
            #[cfg(feature = "native-viewport")]
            Buttons::Shared(build) => {
                build(base, id, name, crate::paint_controls::study_view::focus::Choice::study(action))
            }
            Buttons::Local(cx) => base
                .id(id)
                .role(Role::Button)
                .tab_index(0)
                .aria_label(name)
                .focus_visible(move |s| s.border_color(rgb(c.focus)).bg(rgb(c.surface)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if this.port.published.edition.matches(&issue) {
                        this.act(action, cx);
                        cx.notify();
                    }
                })),
        }
        .aria_selected(selected)
        .child(if selected { format!("✓ {label}") } else { label })
    }

    fn reference_pair(&self, cx: &Buttons<'_, '_, Self>) -> Div {
        let mut modes = row();
        for mode in ViewStudy::ALL {
            modes = modes.child(self.button(
                format!("reference-mode-{}", mode as u8),
                mode.label(),
                Action::ReferenceMode(mode),
                self.reference.mode == mode,
                cx,
            ));
        }
        let mut pane =
            column().child(self.note("Read-only desktop example. The mode affects this pair only.")).child(modes);
        let pair = match self.reference.result {
            Ok(pair) => pair,
            Err(reason) => return pane.child(self.note(reason.to_string()).text_color(rgb(self.colors.error))),
        };
        let swatches = |[a, b]: [u32; 2]| {
            let mut line = row();
            for (label, code) in [("A", a), ("B", b)] {
                line = line.child(
                    row()
                        .child(
                            div()
                                .w(gpui::px(20.))
                                .h(gpui::px(20.))
                                .border_1()
                                .border_color(rgb(self.colors.divider))
                                .bg(rgb(code)),
                        )
                        .child(format!("{label} #{code:06X}")),
                );
            }
            line
        };
        let [before, after] = reference::comparison(pair);
        pane = pane
            .child("Original · sRGB")
            .child(swatches(pair.original_srgb))
            .child(self.note(before))
            .child(format!("Model · {} · sRGB", pair.mode.label()))
            .child(swatches(pair.model_srgb))
            .child(self.note(after));
        if matches!(pair.mode, ViewStudy::Tritan50 | ViewStudy::Tritan100) {
            pane = pane.child(self.note("Tritan anomaly is approximate at both severities."));
        }
        pane = pane.child(self.note(REFERENCE_PAIR_BASIS));
        if let Some(bands) = pair.mode.bands() {
            // Fit the eleven-step run in the standard Study dock. In a
            // narrower dock let the last two chips wrap together.
            let width = if bands == 11 { 28. } else { 32. };
            let mut scale = row();
            let mut end = div().flex().min_w_0().flex_wrap().gap_1();
            for i in 0..bands {
                let Some((label, code)) = reference::neutral(pair.mode, i) else {
                    return pane.child(self.note("Neutral scale unavailable for this pair."));
                };
                let chip = column()
                    .gap_1()
                    .child(
                        div()
                            .w(gpui::px(width))
                            .h(gpui::px(16.))
                            .border_1()
                            .border_color(rgb(self.colors.divider))
                            .bg(rgb(code)),
                    )
                    .child(self.note(label));
                if i < bands.saturating_sub(2) {
                    scale = scale.child(chip);
                } else {
                    end = end.child(chip);
                }
            }
            let limits =
                "Boundaries lie halfway between Munsell values. RGB steps are uneven. No surface value was measured.";
            pane = pane
                .child(self.note("Pair only · approximate Munsell neutral model · nominal sRGB"))
                .child(scale.child(end))
                .child(self.note(limits));
        }
        pane
    }

    fn luminance(&self, sample: &Luminance, alpha: AlphaPolicy) -> Div {
        use std::fmt::Write;
        let label = |id: &'static str, text: String| self.note(text.clone()).id(id).role(Role::Label).aria_label(text);
        let columns = sample.columns();
        let Some(&peak) = columns.iter().max().filter(|&&weight| weight > 0) else {
            return self.note("Luminance distribution unavailable.");
        };
        let caption = format!("Y 0 → 1 · 256 bins grouped by 16\nTallest column · {} of weight", sample.share(peak));
        let mut description = caption.clone();
        let mut bars = div().flex().w_full().gap_1().h(gpui::px(48.)).flex_shrink_0().bg(rgb(self.colors.recessed));
        for (i, weight) in columns.into_iter().enumerate() {
            let lower = i as f32 / 16.;
            let upper = (i + 1) as f32 / 16.;
            let end = if i == 15 { ']' } else { ')' };
            let _ = write!(description, "\nY [{lower}, {upper}{end} · weight {weight} · {}", sample.share(weight));
            let height = 48. * weight as f32 / peak as f32;
            bars = bars.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(div().flex_1())
                    .child(div().w_full().h(gpui::px(height)).flex_shrink_0().bg(rgb(self.colors.text))),
            );
        }
        column()
            .child(label("study-y-ranks", sample.ranks(alpha)))
            .child(bars.id("study-y-histogram").role(Role::Label).aria_label(description))
            .child(self.note(caption))
            .child(label("study-y-bands", sample.band_shares()))
    }

    fn regions(&self, v: &Available, cx: &Buttons<'_, '_, Self>) -> Div {
        let mut areas = row();
        for a in [Areas::Full, Areas::LeftRight, Areas::TopBottom, Areas::Centre] {
            areas = areas.child(self.button(a.label(), a.label(), Action::Areas(a), self.areas == a, cx));
        }
        let mut grounds = row();
        for g in [Ground::Coverage, Ground::Black, Ground::MidGrey, Ground::White] {
            grounds = grounds.child(self.button(g.label(), g.label(), Action::Ground(g), self.ground == g, cx));
        }
        let mut pane = column()
            .child(areas)
            .child(self.note("Background · linear-light composite on an sRGB neutral, or weight by alpha."))
            .child(grounds);
        for input in &v.sources {
            let name = source_name(input.source);
            pane = match &input.stamp {
                Ok(stamp) => {
                    let study = Study::Regions { source: input.source, areas: self.areas, ground: self.ground };
                    let mut block = column().child(self.note(regional_route(stamp.route))).child(self.button(
                        name.clone(),
                        format!("Study {name}"),
                        Action::Read(study),
                        false,
                        cx,
                    ));
                    if palette_source(input.source, stamp.route).is_some() {
                        let mut picks = row();
                        for part in [PalettePart::A, PalettePart::B] {
                            if part == PalettePart::B && !matches!(self.areas, Areas::LeftRight | Areas::TopBottom) {
                                continue;
                            }
                            let request =
                                Study::Palette { source: input.source, areas: self.areas, ground: self.ground, part };
                            let label = format!("Prepare {name} palette · {part:?}");
                            picks = picks.child(self.button(label.clone(), label, Action::Read(request), false, cx));
                        }
                        block = block.child(picks).child(self.note("Includes the region’s linear Y distribution."));
                    } else {
                        block = block.child(self.note("Region palette unavailable · source freshness unverified."));
                    }
                    block
                }
                Err(e) => pane.child(self.note(format!("{name} unavailable · {e}"))),
            };
        }
        if let Some(Ok(Reading::Palette {
            stamp,
            source_dimensions: [sw, sh],
            pixels: [w, h],
            areas,
            part,
            roi,
            ground,
            alpha,
            encoding,
            entries,
            luminance,
        })) = self.port.published.result()
        {
            let interpretation = match alpha {
                AlphaPolicy::ExcludeTransparent => format!("{} · transparent pixels excluded", ground.label()),
                AlphaPolicy::CompositeOnNeutral(y) => {
                    format!("{} · linear-light composite · neutral sRGB {y}", ground.label())
                }
            };
            let encoding = match encoding {
                Encoding::SrgbStraightRgba8 => "straight sRGB8",
                Encoding::SrgbPremultipliedRgba8 => "premultiplied sRGB8",
                _ => return pane.child(self.note("Unknown palette encoding.")),
            };
            let extent = match stamp.source {
                ScientificSource::Reference(_) => "Stored proxy",
                ScientificSource::ModelAlbedo => "Base colour",
                ScientificSource::Canvas => return pane.child(self.note("Canvas distribution unavailable.")),
            };
            let mut receipt = format!(
                "Last prepared region · read-only\n{} · {}\n{extent} {sw} × {sh} → sample {w} × {h} · {encoding}\n\
                 {} · {part:?}\nx {} y {} · {} × {} px\n{interpretation}",
                source_name(stamp.source),
                regional_route(stamp.route),
                areas.label(),
                roi.x,
                roi.y,
                roi.width,
                roi.height
            );
            if let Some(set) = stamp.model_texture_set() {
                use std::fmt::Write;
                let _ = write!(receipt, "\nTexture set {set} · edits {} · composite {}", stamp.edits, stamp.composite);
            }
            pane = pane.child(self.note(receipt.clone()).id("study-y-region").role(Role::Label).aria_label(receipt));
            pane = pane
                .child(self.luminance(luminance, *alpha))
                .child(self.note("Coverage-ranked sRGB8. Weight sums alpha bytes. Each composited pixel weighs 255."))
                .child(
                    self.note(
                        "Nearest in-gamut Munsell display HEX by CIEDE2000. No pigment or paint match is implied.",
                    ),
                );
            for (rank, entry) in entries.iter().enumerate() {
                let Some((display, sample, reference)) = palette_labels(entry, *alpha) else {
                    return pane.child(self.note("Atlas display row unavailable."));
                };
                let swatch = |code| {
                    div()
                        .w(gpui::px(20.))
                        .h(gpui::px(20.))
                        .border_1()
                        .border_color(rgb(self.colors.divider))
                        .bg(rgb(code))
                };
                pane = pane.child(
                    column()
                        .id(format!("study-palette-row-{rank}"))
                        .role(Role::Label)
                        .aria_label(format!("{sample}\n{reference}"))
                        .child(row().child(swatch(entry.rgb)).child(sample))
                        .child(row().child(swatch(display)).child(self.note(reference))),
                );
            }
        }
        if let Some(Ok(Reading::Regions { stamp, source_dimensions: [sw, sh], sample })) = self.port.published.result()
        {
            use std::fmt::Write;
            let label =
                |id: &'static str, text: String| self.note(text.clone()).id(id).role(Role::Label).aria_label(text);
            let [w, h] = sample.pixels;
            let encoding = match sample.encoding {
                Encoding::SrgbPremultipliedRgba8 => "Premultiplied sRGB8",
                Encoding::SrgbStraightRgba8 => "Straight sRGB8",
                _ => {
                    return pane
                        .child(label("study-regions-encoding-unavailable", "Unrecognized study encoding.".into()));
                }
            };
            let extent = match stamp.source {
                ScientificSource::Reference(_) => "Retained proxy",
                ScientificSource::ModelAlbedo => "Base colour",
                ScientificSource::Canvas => "Source",
            };
            let policy = match sample.ground {
                Ground::Coverage => "transparent pixels excluded",
                _ => "linear-light composite on an opaque sRGB neutral",
            };
            let mut receipt = format!(
                "Last reading · {}\n{}\n{}\n{extent} {sw} × {sh}\nSample {w} × {h} · {encoding}\n{} · {}\n{policy}",
                source_name(stamp.source),
                stamp.profile,
                regional_route(stamp.route),
                sample.areas.label(),
                sample.ground.label()
            );
            if let Some(set) = stamp.model_texture_set() {
                let _ = write!(receipt, "\nTexture set {set}");
            }
            if !matches!(stamp.source, ScientificSource::Reference(_)) {
                let _ = write!(receipt, "\nEdits {} · composite {}", stamp.edits, stamp.composite);
            }
            pane = pane
                .child(label("study-regions-source", receipt))
                .child(label(
                    "study-regions-basis",
                    "Sample coordinates start at 0. Relative linear Y runs from 0 to 1. Chroma edges use Oklab a,b.\n\
                     Each sample uses its largest difference among four direct neighbors. Zero-weight pairs are skipped. \
                     Isolated samples contribute zero. A zero edge score can also mean no comparable neighbors.".into(),
                ))
                .child(label("study-region-a", region_line("A", sample.a.0, sample.a.1, sample.ground)));
            if let Some((r, b, d)) = sample.comparison {
                pane = pane.child(label("study-region-b", region_line("B", r, b, sample.ground))).child(label(
                    "study-region-comparison",
                    contrast_line(sample.a.1.contrasts.mean_luminance, b.contrasts.mean_luminance, d),
                ));
            }
        }
        pane
    }

    fn context_pair(&self, a: &Atlas, cx: &Buttons<'_, '_, Self>) -> Div {
        let label = |id: &'static str, text: String| self.note(text.clone()).id(id).role(Role::Label).aria_label(text);
        let title = format!("Surrounding contrast\nStaged {} · atlas index {}", a.notation, a.index);
        let pane =
            column().child(div().id("study-context-source").role(Role::Label).aria_label(title.clone()).child(title));
        let Some(fields) = self.context_grounds.fields(a.index) else {
            return pane.child(label("study-context-unavailable", "Atlas context references unavailable.".into()));
        };
        let mut grounds = row();
        for (choice, key, label) in ContextGrounds::OPTIONS {
            grounds = grounds.child(self.button(
                key,
                label,
                Action::ContextGrounds(choice),
                self.context_grounds == choice,
                cx,
            ));
        }
        let mut sizes = row();
        for (choice, key, label) in ContextSize::OPTIONS {
            sizes = sizes.child(self.button(key, label, Action::ContextSize(choice), self.context_size == choice, cx));
        }
        let disc = |diameter: f32, code| {
            div()
                .flex_shrink_0()
                .w(gpui::px(diameter))
                .h(gpui::px(diameter))
                .rounded(gpui::px(diameter * 0.5))
                .bg(rgb(code))
        };
        let diameter = 100.;
        let mut pair = row();
        for ((side, id), field) in [("A", "study-ground-a"), ("B", "study-ground-b")].into_iter().zip(fields) {
            let center = disc(diameter * self.context_size.ratio(), field.center);
            let ground = disc(diameter, field.ground).flex().items_center().justify_center().child(center);
            pair = pair.child(column().gap_1().child(ground).child(label(id, field.ground_label(side))));
        }
        let [first, _] = fields;
        let centers = self.context_size.center_label(first.center, a.in_gamut);
        pane.child(grounds).child(sizes).child(pair).child(label("study-context-centers", centers)).child(label(
            "study-context-scope",
            "Compare the surrounds by eye. No CAM16 prediction or measured effect.".into(),
        ))
    }

    fn shadow(&self, a: &Atlas, cx: &Buttons<'_, '_, Self>) -> Div {
        let light = a.index;
        let mut levels = row();
        for percent in SHADOW_LEVELS {
            levels = levels.child(self.button(
                format!("shadow-{light}-{percent}"),
                format!("Shadow · {percent}% light"),
                Action::Read(Study::Shadow { light, percent }),
                false,
                cx,
            ));
        }
        levels = levels.child(self.button(
            format!("shadow-neutral-{light}"),
            "Use light ratio from N 8/ to N 5/",
            Action::Read(Study::NeutralShadow { light }),
            false,
            cx,
        ));
        let basis = "Munsell shadow study · light remaining. 100% is the lit chip. The model holds the light’s spectral shape, matte reflectance and reference white fixed.";
        let mut pane =
            column().child(self.note(basis).id("study-shadow-basis").role(Role::Label).aria_label(basis)).child(levels);
        let (r, anchor) = match self.port.published.result() {
            Some(Ok(Reading::Shadow(row))) => (row, None),
            Some(Ok(Reading::NeutralShadow { anchor, row })) => (row, Some(*anchor)),
            _ => return pane,
        };
        if !self.port.pending()
            && r.light == light
            && let Some(text) = shadow_summary(r, anchor)
        {
            if let Some(code) = r.ideal_srgb {
                pane = pane.child(
                    div().h(gpui::px(20.)).w_full().border_1().border_color(rgb(self.colors.divider)).bg(rgb(code)),
                );
            }
            pane = pane.child(self.note(text.clone()).id("study-shadow-result").role(Role::Status).aria_label(text));
        }
        pane
    }

    fn atlas(&self, v: &Available, cx: &Buttons<'_, '_, Self>) -> Div {
        let Some(a) = &v.atlas else {
            // The measured workspace can retain Study after its secondary
            // Colour dock collapses. An inspector kind alone cannot prove visibility.
            let help = match cx {
                Buttons::Local(_) => "Stage a Munsell row in Colour to inspect its source here.",
                #[cfg(feature = "native-viewport")]
                Buttons::Shared(_) => {
                    "No staged chip available. If Colour is hidden, widen the window until both docks fit. In Colour, open Munsell atlas to stage a chip."
                }
            };
            return column().child(self.note(help).id("study-atlas-guidance").role(Role::Label).aria_label(help));
        };
        let label = |id: &'static str, text: String| self.note(text.clone()).id(id).role(Role::Label).aria_label(text);
        let [lit, _] = a.context;
        let preview = if a.in_gamut { "Nominal sRGB" } else { "Clipped sRGB" };
        let title = format!("Staged {} · atlas index {}\n{preview} #{:06X}", a.notation, a.index, lit.foreground);
        let mut pane = column()
            .child(div().id("study-atlas-source").role(Role::Label).aria_label(title.clone()).child(title))
            .child(label("study-atlas-metrics", atlas_metrics(&a.source)));
        if let Some((notation, opposite)) = &a.opposite {
            let target = opposite
                .map_or_else(|| "No exact same-value, same-chroma row".into(), |i| format!("Exact atlas index {i}"));
            pane = pane.child(label("study-atlas-opposite", format!("Opposite page · {notation}\n{target}")));
        }
        pane = pane.child(self.shadow(a, cx));
        // The overlays always use the lit chip, even when a shadow has no preview.
        let comparisons = a
            .context
            .map(|c| {
                format!(
                    "#{:06X} over #{:06X}\nEncoded #{:06X} · linear #{:06X}",
                    c.foreground, c.background, c.encoded, c.linear
                )
            })
            .join("\n");
        let overlay = format!(
            "Staged {} · {preview}\n50% source-over on an opaque ground. Hypothetical display comparison only.\n{comparisons}",
            a.notation
        );
        pane = pane.child(label("study-atlas-overlays", overlay));
        pane.child(self.context_pair(a, cx))
    }

    fn identifier(&self, text: &str) -> Div {
        // Keep full hexadecimal identities legible in the narrow inspector.
        let mut wrapped = String::new();
        let mut run = 0;
        for c in text.chars() {
            if c.is_ascii_hexdigit() {
                if run == 16 {
                    wrapped.push('\n');
                    run = 0;
                }
                run += 1;
            } else {
                run = 0;
            }
            wrapped.push(c);
        }
        self.note(wrapped)
    }

    fn material(&self, v: &Available, cx: &Buttons<'_, '_, Self>) -> Div {
        let status = &v.document.material;
        let mut pane = column()
            .child(self.note("One settled cell of the selected layer. A prepared palette alone supplies no cell."));
        if status.current_material_refused || status.history_refused || status.unavailable_layers > 0 {
            pane = pane.child(self.note(format!(
                "Prior restore · {} unavailable layers · this layer refused {} · history refused {}",
                status.unavailable_layers, status.current_material_refused, status.history_refused
            )));
        }
        let Some(centre) = v.centre() else {
            return pane.child(self.note(match status.kind {
                MaterialOwnerKind::Waiting => "Waiting for a canvas.",
                MaterialOwnerKind::Ordinary => "Ordinary colour has no spectral inventory.",
                MaterialOwnerKind::Relief => "Relief has no bound pigment spectra.",
                MaterialOwnerKind::VirtualWet => "Virtual wet stock has no bound spectral palette.",
                MaterialOwnerKind::InvalidBinding => "The material binding is invalid.",
                _ => "The spectral owner is unavailable or unsettled. Finish the current edit.",
            }));
        };
        for (label, point) in [("Centre", Some(centre)), ("Chosen pixel", v.chosen_pixel.filter(|p| *p != centre))] {
            if let Some([x, y]) = point {
                pane = pane.child(self.button(
                    label,
                    format!("Read {label} · {x}, {y}"),
                    Action::Read(Study::Cell([x, y])),
                    false,
                    cx,
                ));
            }
        }
        let Some(Ok(Reading::Cell(m))) = self.port.published.result() else {
            return pane;
        };
        let [x, y] = m.at;
        let [w, h] = m.extent;
        let clock = format!("Layer {} · binding revision {}\n{}", m.layer, m.revision, retained_clock(m.clock));
        let thickness = format!(
            "Model film thickness {:.6e} · scale {}\nProtocol · {}\nMeasured height and curing depth are unavailable.",
            m.thickness,
            m.depth_scale,
            m.protocol.units().label()
        );
        pane = pane
            .child(format!("Cell {x}, {y} · {w} × {h}"))
            .child(self.note(clock.clone()).id("study-layer-clock").role(Role::Label).aria_label(clock))
            .child(self.note("Diffuse model · D65 / CIE 1931 2° · 380–780 nm in 5 nm steps."))
            .child(self.note("Opaque test grounds. No added film or assumed canvas backing."))
            .child(self.note(thickness.clone()).id("study-film-thickness").role(Role::Label).aria_label(thickness))
            .child(self.note(format!(
                "{}\n{} · {}",
                m.protocol.origin().label(),
                m.protocol.medium_state(),
                m.protocol.method_id()
            )));
        if let Some(message) = backing_only(m.slots.iter().map(|s| (s.mobile, s.fixed)), m.binder) {
            pane = pane.child(self.note(message));
        }
        pane = pane
            .child(self.note("Shares use luminance weighting. Radiant energy is not reported."))
            .child(self.note("Band closure checks numerical balance. It does not estimate measurement uncertainty."));
        for side in &m.returns {
            let [y, film, _, base] = side.relative_y;
            let gamut = if side.in_gamut { "sRGB" } else { "clipped sRGB" };
            pane = pane
                .child(format!("Backing R {:.0} · #{:06X}", side.backing, side.rgb))
                .child(self.note(format!("{gamut} · relative Y shares\nReturn {y:.3}% · film loss {film:.3}%")))
                .child(self.note(format!(
                    "Backing loss {base:.3}%\nMax band closure residual · fraction {:.2e}",
                    side.max_balance_error
                )));
        }
        let [mobile, fixed] = m.binder;
        pane = pane.child(self.note(format!(
            "Stock in model units · mobile / fixed\nBinder {mobile} / {fixed}\nK and S sampled at 550 nm"
        )));
        pane = pane.child(self.note("All four retained slots are shown, including zero stock. Source records do not verify pigment identity or measurements."));
        for (i, s) in m.slots.iter().enumerate() {
            let label = format!(
                "Slot {} · {} · {} / {}\n{}\nK {:.5e} · S {:.5e}",
                i + 1,
                s.name,
                s.mobile,
                s.fixed,
                s.origin,
                s.k_550,
                s.s_550
            );
            pane = pane.child(
                self.identifier(&label).id(format!("study-material-slot-{i}")).role(Role::Label).aria_label(label),
            );
        }
        pane.child(self.identifier(&format!("Palette ID\n{}", m.palette_id.hex())))
            .child(self.identifier(&m.light.description()))
            .child(self.identifier(&m.observer.description()))
    }
}

impl Render for ScienceStudio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().id("science-studio").key_context("ScienceStudio").tab_group().on_key_down(cx.listener(
            |this, event: &gpui::KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                let m = &key.modifiers;
                if key.key == "tab" && !(m.control || m.alt || m.platform || m.function) {
                    cx.stop_propagation();
                    window.prevent_default();
                    if m.shift { window.focus_prev(cx) } else { window.focus_next(cx) }
                } else if matches!(key.key.as_str(), "pageup" | "pagedown") && !m.modified() {
                    cx.stop_propagation();
                    window.prevent_default();
                    let mut at = this.scroll.offset();
                    let page = this.scroll.bounds().size.height * 0.8;
                    at.y += if key.key == "pageup" { page } else { -page };
                    this.scroll.set_offset(at);
                    cx.notify();
                } else if matches!(key.key.as_str(), "enter" | "space") && !m.modified() {
                    // GPUI generates one click on release.
                    cx.stop_propagation();
                }
            },
        ));
        self.content(root, &Buttons::Local(cx))
    }
}
impl ScienceStudio {
    pub(crate) fn content(&self, root: Stateful<Div>, cx: &Buttons<'_, '_, Self>) -> Stateful<Div> {
        let v = &self.port.published.available;
        let doc = &v.document;
        let [w, h] = doc.size;
        let mut body = column()
            .child("Scientific studies")
            .child(self.note(format!(
                "{} · {}\n{w} × {h} · layer {}\nEdits {} · revision {}",
                doc.title, doc.profile, doc.material.layer, doc.edits, doc.revision
            )))
            .child(self.note("Read-only · no calibration or physical measurement."));
        for section in [Section::Value, Section::Reference, Section::Atlas, Section::Material] {
            let open = self.section == Some(section);
            let title = section.title();
            body = body.child(
                self.button(
                    title,
                    format!("{} {title}", if open { "−" } else { "+" }),
                    Action::Fold(section),
                    false,
                    cx,
                )
                .aria_expanded(open)
                .w_full(),
            );
            if open {
                body = body.child(match section {
                    Section::Value => self.regions(v, cx),
                    Section::Reference => self.reference_pair(cx),
                    Section::Atlas => self.atlas(v, cx),
                    Section::Material => self.material(v, cx),
                });
            }
        }
        let mut panel = root
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .h_full()
            .text_color(rgb(self.colors.text))
            .bg(rgb(self.colors.surface))
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(
                div().id("science-body").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.scroll).child(body),
            );
        if self.port.pending() {
            let waiting = "Waiting for a settled sample…";
            panel = panel.child(self.note(waiting).id("study-status").role(Role::Status).aria_label(waiting));
        } else if let Some(reason) = self.notice.map(str::to_owned).or_else(|| self.port.published.refusal_label()) {
            panel = panel.child(
                self.note(reason.clone())
                    .text_color(rgb(self.colors.error))
                    .id("study-status")
                    .role(Role::Status)
                    .aria_label(reason),
            );
        }
        panel
    }
}

#[cfg(test)]
mod session_tests {
    use super::*;
    use crate::canvas_adapter::CanvasInputOwner;

    #[cfg(feature = "native-viewport")]
    #[test]
    fn reference_widgets_are_shared_buttons_without_worker_requests() -> Result<(), String> {
        let s = CanvasSession::new(8, 8);
        let (_owner, token) = CanvasInputOwner::new(s.clone(), 8, 16).map_err(|e| format!("{e:?}"))?;
        let input = Inputs { session: &s, token, colour: None, reference_index: 0, chosen_pixel: None };
        let before = (s.color(), s.edits(), s.current_brush());
        let (mut host, port) = Host::open(input);
        let mut studio = ScienceStudio::new(port, PanelTokens::DARK);
        studio.section = Some(Section::Reference);
        let labels = std::cell::RefCell::new(Vec::new());
        let _ = studio.content(
            div().id("science-studio"),
            &Buttons::Shared(&|base, key, label, _| {
                labels.borrow_mut().push(label);
                base.id(key)
            }),
        );
        let labels = labels.into_inner();
        for mode in ViewStudy::ALL {
            assert_eq!(labels.iter().filter(|label| label.as_str() == mode.label()).count(), 1);
        }
        assert!(!studio.pending());
        assert!(host.poll(input, true).map_err(|e| format!("{e:?}"))?.is_none());
        assert_eq!(before, (s.color(), s.edits(), s.current_brush()));
        Ok(())
    }

    #[cfg(feature = "native-viewport")]
    #[test]
    fn context_choices_need_a_local_staged_chip_and_never_request_samples() -> Result<(), String> {
        use crate::colour_panel::ColourIntent;
        let s = CanvasSession::new(8, 8);
        let other = CanvasSession::new(8, 8);
        let (_owner, token) = CanvasInputOwner::new(s.clone(), 8, 16).map_err(|e| format!("{e:?}"))?;
        let before = (s.color(), s.edits(), s.current_brush());
        let mut local = ColourPanel::read(&s, None).map_err(|e| e.to_string())?;
        let mut foreign = ColourPanel::read(&other, None).map_err(|e| e.to_string())?;
        let index = menrva_core::munsell::lookup_notation("N 5/").ok_or("missing N5")?;
        local.apply(&s, ColourIntent::Atlas(index)).map_err(|e| e.to_string())?;
        foreign.apply(&other, ColourIntent::Atlas(index)).map_err(|e| e.to_string())?;
        for (colour, count) in [(None, 0), (Some(&foreign), 0), (Some(&local), 6)] {
            let input = Inputs { session: &s, token, colour, reference_index: 0, chosen_pixel: None };
            let (mut host, port) = Host::open(input);
            let mut studio = ScienceStudio::new(port, PanelTokens::DARK);
            studio.section = Some(Section::Atlas);
            let keys = std::cell::RefCell::new(std::collections::BTreeSet::new());
            let shadows = std::cell::RefCell::new(std::collections::BTreeSet::new());
            let _ = studio.content(
                div().id("science-studio"),
                &Buttons::Shared(&|base, key, _, _| {
                    if key.starts_with("shadow-") {
                        assert!(shadows.borrow_mut().insert(key.clone()));
                    }
                    if key.starts_with("context-") {
                        assert!(keys.borrow_mut().insert(key.clone()));
                    }
                    base.id(key)
                }),
            );
            assert_eq!(keys.into_inner().len(), count);
            let expected = SHADOW_LEVELS
                .into_iter()
                .map(|p| format!("shadow-{index}-{p}"))
                .chain([format!("shadow-neutral-{index}")])
                .filter(|_| count != 0);
            assert_eq!(shadows.into_inner(), expected.collect());
            assert!(!studio.pending());
            assert!(host.poll(input, true).map_err(|e| format!("{e:?}"))?.is_none());
            assert_eq!(before, (s.color(), s.edits(), s.current_brush()));
        }
        Ok(())
    }

    #[test]
    fn regional_press_readback_does_not_claim_a_verified_proof() {
        use menrva_core::ScientificRoute::*;
        assert_eq!(
            regional_route(PressProofP3ToSrgb),
            "Rendered RGB · Display P3 → sRGB · press capability unverified"
        );
        for route in [BuiltinSrgb, ModelAlbedoSrgb, P3ToSrgb, ReferenceProxySrgb] {
            assert_eq!(regional_route(route), route.label());
        }
    }

    #[test]
    fn shadow_stays_with_the_staged_row_and_original_issue() -> Result<(), String> {
        use crate::colour_panel::ColourIntent;
        use menrva_core::munsell;
        let s = CanvasSession::new(8, 8);
        let (_owner, token) = CanvasInputOwner::new(s.clone(), 8, 16).map_err(|e| format!("{e:?}"))?;
        let before = (s.color(), s.edits(), s.current_brush());
        let profile = s.native_atlas_target();
        let light = munsell::lookup_notation("10RP 1/12").ok_or("missing lit chip")?;
        let neutral = munsell::lookup_notation("N 8/").ok_or("missing neutral")?;
        let mut local = ColourPanel::read(&s, None).map_err(|e| e.to_string())?;
        let mut changed = ColourPanel::read(&s, None).map_err(|e| e.to_string())?;
        local.apply(&s, ColourIntent::Atlas(light)).map_err(|e| e.to_string())?;
        changed.apply(&s, ColourIntent::Atlas(neutral)).map_err(|e| e.to_string())?;
        let input = Inputs { session: &s, token, colour: Some(&local), reference_index: 0, chosen_pixel: None };
        let other = Inputs { colour: Some(&changed), ..input };
        let (mut host, mut port) = Host::open(input);
        let ask = Study::Shadow { light, percent: 50 };
        port.request(ask)?;
        let reply = host.poll(input, true).map_err(|e| format!("{e:?}"))?.ok_or("missing shadow")?;
        assert!(host.current(input, &reply) && !host.current(other, &reply));
        let Some(Ok(Reading::Shadow(r))) = reply.result() else { return Err("expected a shadow row".into()) };
        assert_eq!(**r, munsell::shadow::ratio_row(light, 0.5).map_err(|e| e.to_string())?);
        assert!(port.acknowledge(reply.clone()));
        port.request(ask)?;
        let stale = host.poll(other, true).map_err(|e| format!("{e:?}"))?.ok_or("missing stale refusal")?;
        assert!(matches!(stale.result(), Some(Err(_))));
        assert!(port.acknowledge(stale) && !port.acknowledge(reply));
        port.request(ask)?;
        let wrong = host.poll(other, true).map_err(|e| format!("{e:?}"))?.ok_or("missing row refusal")?;
        assert!(matches!(wrong.result(), Some(Err(_))));
        assert!(port.acknowledge(wrong));
        let ratio = Study::NeutralShadow { light: neutral };
        port.request(ratio)?;
        let measured = host.poll(other, true).map_err(|e| format!("{e:?}"))?.ok_or("missing neutral reading")?;
        let Some(Ok(Reading::NeutralShadow { anchor, row })) = measured.result() else {
            return Err("expected neutral anchors".into());
        };
        assert_eq!((*anchor, **row), neutral_shadow(Some(neutral), neutral)?);
        assert!(port.acknowledge(measured.clone()));
        let (mut new_host, mut reopened) = Host::open(other);
        reopened.request(ratio)?;
        assert!(!reopened.acknowledge(measured.clone()) && reopened.published().result().is_none());
        assert!(reopened.pending());
        let fresh = new_host.poll(other, true).map_err(|e| format!("{e:?}"))?.ok_or("missing fresh reading")?;
        assert!(matches!(fresh.result(), Some(Ok(Reading::NeutralShadow { row, .. })) if row.light == neutral));
        assert!(new_host.current(other, &fresh) && reopened.acknowledge(fresh.clone()));
        changed.apply(&s, ColourIntent::Atlas(light)).map_err(|e| e.to_string())?;
        let restaged = Inputs { colour: Some(&changed), ..input };
        assert!(!new_host.current(restaged, &fresh));
        let reset = new_host.invalidate(restaged).map_err(|e| format!("{e:?}"))?;
        assert_eq!(reset.available().atlas.as_ref().map(|a| a.index), Some(light));
        assert!(reopened.acknowledge(reset) && reopened.published().result().is_none());
        assert!(!reopened.acknowledge(fresh));
        port.request(ratio)?;
        let next = host.invalidate(input).map_err(|e| format!("{e:?}"))?;
        assert!(port.acknowledge(next) && port.published().result().is_none());
        assert!(!port.acknowledge(measured));
        assert!(host.poll(input, true).map_err(|e| format!("{e:?}"))?.is_none());
        assert_eq!(before, (s.color(), s.edits(), s.current_brush()));
        assert!(profile == s.native_atlas_target());
        Ok(())
    }

    #[test]
    fn only_the_matching_host_can_acknowledge_a_request() -> Result<(), String> {
        let s = CanvasSession::new(8, 8);
        let other = CanvasSession::new(8, 8);
        let (_owner, token) = CanvasInputOwner::new(s.clone(), 8, 16).map_err(|e| format!("{e:?}"))?;
        let input = Inputs { session: &s, token, colour: None, reference_index: 0, chosen_pixel: None };
        let start = (s.color(), s.edits(), s.current_brush());
        let (mut host, mut port) = Host::open(input);
        let (_another, other_port) = Host::open(input);
        assert!(port.published().available().extent.is_none());
        port.request(Study::Cell([0, 0]))?;
        assert!(port.pending() && port.request(Study::Cell([0, 0])).is_err());
        assert!(!port.acknowledge(other_port.published().clone()));
        assert!(matches!(host.poll(Inputs { session: &other, ..input }, true), Err(HostError::Detached)));
        let refusal = host.poll(input, true).map_err(|e| format!("{e:?}"))?.ok_or("no reply")?;
        assert!(matches!(refusal.result(), Some(Err(_))));
        assert!(port.acknowledge(refusal.clone()));
        assert!(!port.pending() && !port.acknowledge(refusal));
        port.request(Study::Regions {
            source: ScientificSource::Canvas,
            areas: Areas::Full,
            ground: Ground::Coverage,
        })?;
        let reset = host.invalidate(input).map_err(|e| format!("{e:?}"))?;
        assert!(port.acknowledge(reset));
        assert!(host.poll(input, true).map_err(|e| format!("{e:?}"))?.is_none());
        assert!(port.published().result().is_none());
        assert_eq!(start, (s.color(), s.edits(), s.current_brush()));
        Ok(())
    }

    #[test]
    fn resetting_a_queued_cell_allows_immediate_reissue_without_an_old_wake() -> Result<(), String> {
        let s = CanvasSession::new(8, 8);
        let (_owner, token) = CanvasInputOwner::new(s.clone(), 8, 16).map_err(|e| format!("{e:?}"))?;
        let input = Inputs { session: &s, token, colour: None, reference_index: 0, chosen_pixel: None };
        let (mut host, mut port) = Host::open(input);
        let cell = Study::Cell([4, 4]);
        port.request(cell)?;
        let reset = host.invalidate(input).map_err(|e| format!("{e:?}"))?;
        assert!(port.acknowledge(reset) && !port.pending());
        port.request(cell)?;
        let reply = host.poll(input, false).map_err(|e| format!("{e:?}"))?.ok_or("missing fresh request")?;
        assert!(matches!(reply.result(), Some(Err("Finish the current action before sampling."))));
        assert!(port.acknowledge(reply));
        let later = host.invalidate(input).map_err(|e| format!("{e:?}"))?;
        assert!(port.request(cell).is_err() && !port.pending());
        assert!(port.acknowledge(later));
        assert!(port.published().refusal_label().is_none());
        port.request(cell)?;
        assert!(port.pending());
        drop(port);
        assert!(matches!(host.poll(input, false), Err(HostError::Closed)));
        Ok(())
    }

    #[test]
    fn exhausted_cell_request_is_retired_on_the_first_poll() -> Result<(), String> {
        let s = CanvasSession::new(8, 8);
        let (_owner, token) = CanvasInputOwner::new(s.clone(), 8, 16).map_err(|e| format!("{e:?}"))?;
        let input = Inputs { session: &s, token, colour: None, reference_index: 0, chosen_pixel: None };
        let (mut host, mut port) = Host::open(input);
        host.edition.number = u64::MAX - 1;
        let last = host.invalidate(input).map_err(|e| format!("{e:?}"))?;
        assert!(port.acknowledge(last) && port.published().number() == u64::MAX);
        port.request(Study::Cell([4, 4]))?;
        assert!(matches!(host.poll(input, true), Err(HostError::Exhausted)));
        assert!(matches!(host.poll(input, true), Ok(None)));
        assert!(port.published().result().is_none());
        Ok(())
    }

    #[test]
    fn reference_replacement_between_click_and_capture_refuses_the_old_request() -> Result<(), String> {
        let session = CanvasSession::new(16, 16);
        let (_owner, token) = CanvasInputOwner::new(session.clone(), 8, 16).map_err(|e| format!("{e:?}"))?;
        let set = |grey: u8| -> Result<(), String> {
            let image = menrva_core::ThumbnailImage { width: 3, height: 1, rgba: [grey, grey, grey, 255].repeat(3) };
            session.set_reference_picture(menrva_core::picture_png(&image, &[]).ok_or("PNG encode")?);
            Ok(())
        };
        set(50)?;
        let input = Inputs { session: &session, token, colour: None, reference_index: 0, chosen_pixel: None };
        let (mut host, mut port) = Host::open(input);
        let ask = Study::Regions {
            source: ScientificSource::Reference(0),
            areas: Areas::LeftRight,
            ground: Ground::Coverage,
        };
        port.request(ask)?;
        set(200)?;
        let changed = host.poll(input, true).map_err(|e| format!("{e:?}"))?.ok_or("no refusal")?;
        assert!(matches!(changed.result(), Some(Err(_))));
        assert!(port.acknowledge(changed));
        let before = (session.color(), session.edits(), session.reference_picture());
        // A one-row proxy gives the same core refusal for both visible
        // requests. A later change of layout or ground cannot identify it.
        let source = ScientificSource::Reference(0);
        let areas = Areas::TopBottom;
        let ground = Ground::White;
        let reason = menrva_core::scientific_analysis::AnalysisError::InvalidRegion.to_string();
        for (study, operation) in [
            (Study::Regions { source, areas, ground }, "Value and contrast"),
            (Study::Palette { source, areas, ground, part: PalettePart::B }, "Palette B"),
        ] {
            port.request(study)?;
            let denied = host.poll(input, true).map_err(|e| format!("{e:?}"))?.ok_or("missing split refusal")?;
            assert!(matches!(denied.result(), Some(Err(e)) if e == reason.as_str()));
            assert!(host.current(input, &denied) && port.acknowledge(denied));
            assert_eq!(
                port.published().refusal_label(),
                Some(format!("Last request · {operation} · Stored reference 1 · Top / bottom · White\n{reason}"))
            );
        }
        port.request(ask)?;
        let next = host.poll(input, true).map_err(|e| format!("{e:?}"))?.ok_or("no result")?;
        assert!(host.current(input, &next));
        let Some(Ok(Reading::Regions { stamp, sample, .. })) = next.result() else {
            return Err("expected region study".into());
        };
        assert_eq!(stamp.source, ScientificSource::Reference(0));
        assert_eq!((sample.pixels, sample.a.1.included), ([3, 1], 1));
        assert!(port.acknowledge(next));
        assert!(port.published().refusal_label().is_none());
        assert_eq!(before, (session.color(), session.edits(), session.reference_picture()));
        let palette = Study::Palette {
            source: ScientificSource::Reference(0),
            areas: Areas::LeftRight,
            ground: Ground::Coverage,
            part: PalettePart::B,
        };
        port.request(palette)?;
        let prepared = host.poll(input, true).map_err(|e| format!("{e:?}"))?.ok_or("no palette result")?;
        let Some(Ok(Reading::Palette { areas, roi, ground, alpha, encoding, entries, luminance, .. })) =
            prepared.result()
        else {
            return Err("expected a stored reference palette".into());
        };
        assert_eq!(*areas, Areas::LeftRight);
        assert_eq!(*roi, Region { x: 1, y: 0, width: 2, height: 1 });
        assert_eq!((*alpha, *encoding), (AlphaPolicy::ExcludeTransparent, Encoding::SrgbStraightRgba8));
        let row = entries.first().ok_or("empty palette")?;
        assert_eq!((entries.len(), row.rgb, row.count, row.weight), (1, 0xc8c8c8, 2, 510));
        assert_eq!(*ground, Ground::Coverage);
        assert_eq!((luminance.included, luminance.weight), (2, 510));
        assert_eq!(luminance.histogram.get(147), Some(&510));
        assert!(luminance.quantiles.iter().all(|y| (*y - 0.57758).abs() < 0.00001));
        assert_eq!(luminance.bands.get(2).map(|b| b.weight), Some(510));
        assert_eq!(palette_chip(row).map(menrva_core::munsell::notation).as_deref(), Some("N 8/"));
        assert!(port.acknowledge(prepared));
        assert_eq!(before, (session.color(), session.edits(), session.reference_picture()));
        port.request(palette)?;
        set(201)?;
        assert!(!host.current(input, port.published()));
        let refused = host.poll(input, true).map_err(|e| format!("{e:?}"))?.ok_or("missing refusal")?;
        assert!(matches!(refused.result(), Some(Err(_))));
        Ok(())
    }
}
