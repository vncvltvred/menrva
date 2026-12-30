//! Read-only painter's scientific studio, on actual bounded Reference
//! snapshots. No session setters, layer operations, history, export or
//! automatic brush selection. All quantities are display-referred.
use egui::{
    Color32, ColorImage, Context, Id, Order, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui,
    UiBuilder, Vec2, pos2, vec2,
};
use menrva_core::{
    CanvasSession, ScientificSnapshot, ScientificSnapshotError, ScientificSource,
    scientific_analysis::{
        self as analysis, AlphaPolicy, AnalysisOptions, Encoding, Level, Region, RegionContrast, Report,
    },
    tr,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Tab {
    #[default]
    Scale,
    Values,
    Edges,
    Regions,
    Structure,
    Reference,
    Film,
    Paper,
    Ground,
    Pigments,
    Curing,
    WetMaterial,
}
impl Tab {
    const ALL: [Self; 12] = [
        Self::Scale,
        Self::Values,
        Self::Edges,
        Self::Regions,
        Self::Structure,
        Self::Reference,
        Self::Film,
        Self::Paper,
        Self::Ground,
        Self::Pigments,
        Self::Curing,
        Self::WetMaterial,
    ];
    fn uses_snapshot(self) -> bool {
        matches!(self, Self::Scale | Self::Values | Self::Edges | Self::Regions | Self::Structure | Self::Ground)
    }
    fn name(self) -> &'static str {
        match self {
            Self::Scale => tr("Scale"),
            Self::Values => tr("Values"),
            Self::Edges => tr("Edges"),
            Self::Regions => tr("Regions"),
            Self::Structure => tr("Structure"),
            Self::Reference => tr("Reference"),
            Self::Film => tr("Film Lab"),
            Self::Paper => tr("Paper / Tooth"),
            Self::Ground => tr("Backings"),
            Self::Curing => tr("Oil Curing"),
            Self::WetMaterial => tr("Wet Material"),
            Self::Pigments => tr("Pigment Lab"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RegionBox {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}
impl RegionBox {
    fn as_region(self) -> Region {
        Region { x: self.x, y: self.y, width: self.w, height: self.h }
    }
    fn kept(self, w: u32, h: u32) -> Self {
        let x = self.x.min(w.saturating_sub(1));
        let y = self.y.min(h.saturating_sub(1));
        Self { x, y, w: self.w.clamp(1, w.saturating_sub(x).max(1)), h: self.h.clamp(1, h.saturating_sub(y).max(1)) }
    }
    fn defaults(w: u32, h: u32) -> [Self; 2] {
        let split = (w / 2).max(1);
        [
            Self { x: 0, y: 0, w: split, h },
            Self { x: split.min(w.saturating_sub(1)), y: 0, w: w.saturating_sub(split).max(1), h },
        ]
    }
    fn between(rect: Rect, a: Pos2, b: Pos2, w: u32, h: u32) -> Self {
        let x = |p: Pos2| ((p.x - rect.left()) / rect.width().max(1e-6)).clamp(0., 1.) * w as f32;
        let y = |p: Pos2| ((p.y - rect.top()) / rect.height().max(1e-6)).clamp(0., 1.) * h as f32;
        let (left, right) = (x(a).min(x(b)), x(a).max(x(b)));
        let (top, bottom) = (y(a).min(y(b)), y(a).max(y(b)));
        let (i, j) = (left.floor() as u32, top.floor() as u32);
        Self {
            x: i,
            y: j,
            w: (right.ceil() as u32).saturating_sub(i).max(1),
            h: (bottom.ceil() as u32).saturating_sub(j).max(1),
        }
        .kept(w, h)
    }
    fn drawn(self, rect: Rect, w: u32, h: u32) -> Rect {
        let at = |x: u32, y: u32| {
            pos2(
                rect.left() + x as f32 / w.max(1) as f32 * rect.width(),
                rect.top() + y as f32 / h.max(1) as f32 * rect.height(),
            )
        };
        Rect::from_min_max(at(self.x, self.y), at(self.x + self.w, self.y + self.h))
    }
}
#[derive(Clone, Debug)]
struct Config {
    neutral: Option<u8>,
    cuts: Vec<f32>,
    regions: Option<[RegionBox; 2]>,
}
impl Default for Config {
    fn default() -> Self {
        Self { neutral: None, cuts: equal_cuts(5), regions: None }
    }
}
fn equal_cuts(n: u32) -> Vec<f32> {
    (1..n).map(|i| i as f32 / n as f32).collect()
}
/// Fixed interval presets use exactly the previous per-cut f32 division,
/// not multiplication by a rounded reciprocal.
const fn equal_cuts_array<const N: usize>() -> [f32; N] {
    let mut cuts = [0.; N];
    let mut remaining = cuts.as_mut_slice();
    let mut i = 0;
    while let Some((cut, rest)) = remaining.split_first_mut() {
        *cut = (i + 1) as f32 / (N + 1) as f32;
        i += 1;
        remaining = rest;
    }
    cuts
}
const INTERVAL_PRESETS: [(u32, &[f32]); 3] =
    [(3, &equal_cuts_array::<2>()), (5, &equal_cuts_array::<4>()), (11, &equal_cuts_array::<10>())];

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
struct PresetWork {
    vectors: usize,
    controls: [Option<(Id, Rect)>; 3],
}
#[cfg(test)]
std::thread_local! {
    static PRESET_WORK: std::cell::Cell<Option<PresetWork>> = const { std::cell::Cell::new(None) };
}
fn custom_cuts(s: &str) -> Option<Vec<f32>> {
    if s.len() > 160 {
        return None;
    }
    if s.trim().is_empty() {
        return Some(Vec::new());
    }
    let v = s.split(',').map(|x| x.trim().parse::<f32>().ok()).collect::<Option<Vec<_>>>()?;
    if v.len() > 15
        || v.iter().any(|&c| !c.is_finite() || !(0. < c && c < 1.))
        || v.windows(2).any(|p| !matches!(p,[a,b] if a<b))
    {
        return None;
    }
    Some(v)
}
fn options(region: RegionBox, config: &Config) -> AnalysisOptions {
    let mut opts = AnalysisOptions::new(region.as_region());
    opts.alpha = config.neutral.map_or(AlphaPolicy::ExcludeTransparent, AlphaPolicy::CompositeOnNeutral);
    opts.bands = config.cuts.clone();
    opts
}

struct RegionRead {
    n: u32,
    weight: u64,
    mean: f32,
    min: f32,
    max: f32,
    luma: f32,
    chroma: f32,
}
impl RegionRead {
    fn of(r: &analysis::RegionSummary) -> Self {
        Self {
            n: r.included,
            weight: r.contrasts.weight,
            mean: r.contrasts.mean_luminance,
            min: r.contrasts.min_luminance,
            max: r.contrasts.max_luminance,
            luma: r.contrasts.mean_luma_edge,
            chroma: r.contrasts.mean_chroma_edge,
        }
    }
}
struct AnalysisSet {
    full: Result<Arc<Report>, String>,
    full_alpha: AlphaPolicy,
    #[cfg(test)]
    full_analyses: usize,
    regions: [RegionBox; 2],
    a: Result<RegionRead, String>,
    b: Result<RegionRead, String>,
    compare: Option<RegionContrast>,
}
#[cfg(test)]
std::thread_local! {
    static REGION_SUMMARY_ADMISSIONS: std::cell::Cell<Option<(usize, usize)>> = const { std::cell::Cell::new(None) };
}
fn compute(source: &ScientificSnapshot, config: &Config) -> AnalysisSet {
    compute_with_region_reuse::<true>(source, config)
}
/// The false specialization keeps the former two-summary route for native
/// comparison. Reuse belongs only to this immutable source and configuration.
fn compute_with_region_reuse<const REUSE: bool>(source: &ScientificSnapshot, config: &Config) -> AnalysisSet {
    compute_with_full::<REUSE>(source, config, None)
}
/// Only the current immutable admitted full report may be supplied here.
/// Region summaries themselves always use the requested current bounds.
fn compute_with_full<const REUSE: bool>(
    source: &ScientificSnapshot,
    config: &Config,
    reusable: Option<Arc<Report>>,
) -> AnalysisSet {
    let (w, h) = (source.pixels.width, source.pixels.height);
    let regs = config.regions.unwrap_or_else(|| RegionBox::defaults(w, h)).map(|r| r.kept(w, h));
    let whole = RegionBox { x: 0, y: 0, w, h };
    #[cfg(test)]
    let mut full_analyses = 0;
    let full = if let Some(report) = reusable {
        Ok(report)
    } else {
        #[cfg(test)]
        {
            full_analyses += 1;
        }
        analysis::analyze(w, h, &source.pixels.rgba, source.encoding, &options(whole, config))
            .map(Arc::new)
            .map_err(|e| e.to_string())
    };
    let [ra, rb] = regs;
    // Compare one same explicit source and alpha policy. A successful full
    // report already owns the exact base summary for this same rectangle.
    // A failed full report is not an answer for a potentially valid subset.
    let summary = |r: RegionBox| {
        if REUSE
            && r == whole
            && let Ok(report) = &full
        {
            return Ok(analysis::RegionSummary { included: report.included, contrasts: report.contrasts });
        }
        #[cfg(test)]
        REGION_SUMMARY_ADMISSIONS.with(|probe| {
            if let Some((calls, cells)) = probe.get() {
                probe.set(Some((calls + 1, cells + r.w as usize * r.h as usize)));
            }
        });
        analysis::analyze_summary(w, h, &source.pixels.rgba, source.encoding, &options(r, config))
            .map_err(|e| e.to_string())
    };
    let a = summary(ra);
    // Equal *clamped* bounds have identical admission, including errors.
    // Different regions still require separate edge/coverage analysis.
    let b = if REUSE && ra == rb { a.clone() } else { summary(rb) };
    let compare = match (&a, &b) {
        (Ok(a), Ok(b)) => Some(analysis::compare_contrasts(&a.contrasts, &b.contrasts)),
        _ => None,
    };
    AnalysisSet {
        full,
        full_alpha: config.neutral.map_or(AlphaPolicy::ExcludeTransparent, AlphaPolicy::CompositeOnNeutral),
        #[cfg(test)]
        full_analyses,
        regions: regs,
        a: a.as_ref().map(RegionRead::of).map_err(Clone::clone),
        b: b.as_ref().map(RegionRead::of).map_err(Clone::clone),
        compare,
    }
}
struct Work {
    snapshot: Arc<ScientificSnapshot>,
    data: AnalysisSet,
}
impl Work {
    fn matching_full(&self, snapshot: &Arc<ScientificSnapshot>, config: &Config) -> Option<&Arc<Report>> {
        // Pointer ownership proves the exact immutable snapshot, including
        // its encoding and bytes, not just comparable dimensions or metadata.
        if !Arc::ptr_eq(&self.snapshot, snapshot)
            || self.data.full_alpha
                != config.neutral.map_or(AlphaPolicy::ExcludeTransparent, AlphaPolicy::CompositeOnNeutral)
        {
            return None;
        }
        let report = self.data.full.as_ref().ok()?;
        // The admitted report retains each original unrounded cut as its
        // band upper endpoint; compare the exact f32 bits rather than render
        // codes or an inferred preset name. The last band ends at one.
        if report.roi != (Region { x: 0, y: 0, width: snapshot.pixels.width, height: snapshot.pixels.height })
            || config.cuts.len().checked_add(1) != Some(report.bands.len())
            || report.bands.iter().zip(&config.cuts).any(|(band, cut)| band.upper.to_bits() != cut.to_bits())
        {
            return None;
        }
        Some(report)
    }
}
struct Reading {
    generation: u64,
    receiver: mpsc::Receiver<Result<Work, ScientificSnapshotError>>,
}

/// Relative linear luminance to neutral *encoded sRGB*, not raw RGB/HSV.
fn gray(y: f32) -> u8 {
    let y = y.clamp(0., 1.);
    let v = if y <= 0.0031308 { 12.92 * y } else { 1.055 * y.powf(1. / 2.4) - 0.055 };
    (v * 255.).round().clamp(0., 255.) as u8
}
fn coverage(a: f32) -> u8 {
    (a.clamp(0., 1.) * 255.).round() as u8
}
fn source_texture(ctx: &Context, s: &ScientificSnapshot) -> TextureHandle {
    let dims = [s.pixels.width as usize, s.pixels.height as usize];
    let pic = match s.encoding {
        Encoding::SrgbPremultipliedRgba8 => ColorImage::from_rgba_premultiplied(dims, &s.pixels.rgba),
        _ => ColorImage::from_rgba_unmultiplied(dims, &s.pixels.rgba),
    };
    ctx.load_texture("scientific original snapshot", pic, TextureOptions::LINEAR)
}
fn texture_plane(ctx: &Context, name: &str, level: &Level, values: impl Fn(usize) -> f32) -> TextureHandle {
    texture_plane_encoded(ctx, name, level, |i| gray(values(i)))
}
fn texture_plane_encoded(ctx: &Context, name: &str, level: &Level, values: impl Fn(usize) -> u8) -> TextureHandle {
    let n = level.width as usize * level.height as usize;
    let pixels = (0..n)
        .map(|i| {
            let v = values(i);
            let a = coverage(level.coverage.get(i).copied().unwrap_or(0.));
            // Missing coverage is transparent, never black data.
            Color32::from_rgba_unmultiplied(v, v, v, a)
        })
        .collect();
    ctx.load_texture(
        name,
        ColorImage::new([level.width as usize, level.height as usize], pixels),
        TextureOptions::NEAREST,
    )
}
const BAND_TEXTURE_NAME: &str = "scientific value intervals"; // i18n: literal — internal texture label.
#[cfg(test)]
std::thread_local! {
    static BAND_GRAY_ENCODINGS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
fn band_gray(y: f32) -> u8 {
    #[cfg(test)]
    BAND_GRAY_ENCODINGS.with(|n| n.set(n.get() + 1));
    gray(y)
}
fn band_texture_uncached(ctx: &Context, level: &Level, report: &Report) -> TextureHandle {
    texture_plane_encoded(ctx, BAND_TEXTURE_NAME, level, |n| {
        band_gray(
            report
                .band_indices
                .get(n)
                .and_then(|&idx| report.bands.get(usize::from(idx)))
                .map_or(0., |b| (b.lower + b.upper) * 0.5),
        )
    })
}
fn band_texture(ctx: &Context, level: &Level, report: &Report) -> TextureHandle {
    // Analysis admits at most MAX_BAND_CUTS+1 bands. Preserve the former
    // defensive projection rather than truncate an impossible larger report.
    let mut encoded = [0u8; analysis::MAX_BAND_CUTS + 1];
    let Some(codes) = encoded.get_mut(..report.bands.len()) else {
        return band_texture_uncached(ctx, level, report);
    };
    for (code, b) in codes.iter_mut().zip(&report.bands) {
        *code = band_gray((b.lower + b.upper) * 0.5);
    }
    // The index came from unrounded owner luminance, never the display Y.
    // Absent/unknown indices keep exactly the former encoded gray(0)=0
    // fallback. Coverage and nearest sampling are independent of band ID.
    texture_plane_encoded(ctx, BAND_TEXTURE_NAME, level, |i| {
        report.band_indices.get(i).and_then(|&idx| codes.get(usize::from(idx))).copied().unwrap_or(0)
    })
}
struct Textures {
    original: TextureHandle,
    scales: Vec<TextureHandle>,
    bands: Option<TextureHandle>,
    luma: Option<TextureHandle>,
    chroma: Option<TextureHandle>,
    max_chroma: f32,
}
#[cfg(test)]
std::thread_local! {
    static ATELIER_TEXTURE_SET_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
impl Textures {
    fn of(ctx: &Context, w: &Work) -> Self {
        #[cfg(test)]
        ATELIER_TEXTURE_SET_BUILDS.with(|n| n.set(n.get() + 1));
        Self::of_with_band(ctx, w, band_texture)
    }
    fn of_with_band(ctx: &Context, w: &Work, bands: impl FnOnce(&Context, &Level, &Report) -> TextureHandle) -> Self {
        let original = source_texture(ctx, &w.snapshot);
        let mut t = Self { original, scales: Vec::new(), bands: None, luma: None, chroma: None, max_chroma: 0. };
        let Ok(report) = &w.data.full else {
            return t;
        };
        for (i, z) in report.levels.iter().take(4).enumerate() {
            t.scales.push(texture_plane(ctx, &format!("scientific Y scale {i}"), z, |n| {
                z.luminance.get(n).copied().unwrap_or(0.)
            }));
        }
        if let Some(z) = report.levels.first() {
            t.bands = Some(bands(ctx, z, report));
            t.luma = Some(texture_plane(ctx, "scientific luminance edges", z, |n| {
                z.luma_edge.get(n).copied().unwrap_or(0.)
            }));
            t.max_chroma = z.chroma_edge.iter().copied().filter(|v| v.is_finite()).fold(0.0_f32, f32::max);
            let max = t.max_chroma.max(1e-9);
            t.chroma = Some(texture_plane(ctx, "scientific chroma edge relative display scale", z, |n| {
                z.chroma_edge.get(n).copied().unwrap_or(0.) / max
            }));
        }
        t
    }
}
struct Ready {
    work: Work,
    textures: Textures,
}
/// One hidden full report and its exact texture handles during a
/// region-only generation. Never a visible earlier regional answer.
struct RegionReuse {
    generation: u64,
    ready: Ready,
}
#[derive(Clone, Copy)]
enum PickRegion {
    A,
    B,
}
struct Drag {
    start: Pos2,
    end: Pos2,
}

pub(crate) struct Atelier {
    tab: Tab,
    source: ScientificSource,
    config: Config,
    custom: String,
    generation: u64,
    queued: bool,
    fresh: bool,
    read: Option<Reading>,
    snapshot: Option<Arc<ScientificSnapshot>>,
    ready: Option<Ready>,
    region_reuse: Option<RegionReuse>,
    error: Option<String>,
    retry: bool,
    next_try: Instant,
    last_probe: Instant,
    cancel: Arc<AtomicBool>,
    pick: PickRegion,
    drag: Option<Drag>,
    reference: crate::scientific_reference_panel::ReferencePanel,
    structure: crate::scientific_structure_panel::StructurePanel,
    film: crate::scientific_film_panel::FilmPanel,
    paper_tooth: crate::scientific_paper_tooth_panel::PaperToothStudio,
    ground: crate::scientific_ground_panel::GroundPanel,
    curing: crate::oil_curing_panel::CuringPanel,
    wet_material: crate::wet_material_panel::WetMaterialPanel,
    pigment: crate::scientific_pigment_panel::PigmentPanel,
    pigment_preview_allowed: bool,
    pigment_preview: Option<u32>,
    region_palette: Option<(RegionBox, menrva_core::ScientificRegionPalette)>,
    region_palette_status: String,
}
impl Default for Atelier {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            tab: Tab::Scale,
            source: ScientificSource::Canvas,
            config: Config::default(),
            custom: "0.2, 0.4, 0.6, 0.8".into(),
            generation: 1,
            queued: true,
            fresh: true,
            read: None,
            snapshot: None,
            ready: None,
            region_reuse: None,
            error: None,
            retry: false,
            next_try: now,
            last_probe: now,
            cancel: Arc::new(AtomicBool::new(false)),
            pick: PickRegion::A,
            drag: None,
            reference: Default::default(),
            structure: Default::default(),
            film: Default::default(),
            paper_tooth: Default::default(),
            ground: Default::default(),
            curing: Default::default(),
            wet_material: Default::default(),
            pigment: Default::default(),
            pigment_preview_allowed: false,
            pigment_preview: None,
            region_palette: None,
            region_palette_status: String::new(),
        }
    }
}
impl Drop for Atelier {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Atelier {
    fn retire_snapshot(&mut self) {
        self.snapshot = None;
        self.structure.retire_source();
        self.ground.retire_source();
    }
    fn queue(&mut self, fresh: bool) {
        self.generation = self.generation.wrapping_add(1);
        self.queued = true;
        self.fresh |= fresh;
        self.error = None;
        self.retry = false;
        self.next_try = Instant::now();
        if fresh {
            self.retire_snapshot();
        }
        self.ready = None;
        self.region_reuse = None;
        self.region_palette = None;
        self.region_palette_status.clear();
    }
    fn queue_regions(&mut self, session: &CanvasSession) {
        let live = self.ready.as_ref().is_some_and(|ready| {
            session.scientific_stamp(self.source).ok().as_ref() == Some(&ready.work.snapshot.stamp)
        });
        let previous = self.ready.take().filter(|ready| {
            live && !self.fresh
                && self
                    .snapshot
                    .as_ref()
                    .is_some_and(|snapshot| ready.work.matching_full(snapshot, &self.config).is_some())
        });
        self.queue(!live);
        if let Some(ready) = previous {
            self.region_reuse = Some(RegionReuse { generation: self.generation, ready });
        }
    }
    fn take_region_textures(&mut self, work: &Work) -> Option<Textures> {
        let retained = self.region_reuse.take()?;
        if retained.generation != self.generation
            || !Arc::ptr_eq(&retained.ready.work.snapshot, &work.snapshot)
            || retained.ready.work.data.full_alpha != work.data.full_alpha
        {
            return None;
        }
        let old = retained.ready.work.data.full.as_ref().ok()?;
        let new = work.data.full.as_ref().ok()?;
        Arc::ptr_eq(old, new).then_some(retained.ready.textures)
    }
    fn source(&mut self, s: ScientificSource) {
        if s != self.source {
            self.source = s;
            self.config.regions = None;
            self.drag = None;
            self.queue(true);
        }
    }
    fn read(&mut self, ctx: &Context, session: &Arc<CanvasSession>) {
        // Retired children keep their one existing worker admission until
        // it actually terminates, even while their tabs are hidden. Drop
        // any completed obsolete answer without creating/publishing textures.
        let retiring_structure = self.structure.reap_retired();
        let retiring_ground = self.ground.reap_retired();
        if retiring_structure || retiring_ground {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        // Separate source-owning scientific studies must not request
        // an artwork read. Any already-running analysis job remains
        // isolated until the original analysis tab is visited again.
        if !self.tab.uses_snapshot() {
            return;
        }
        if let Some(r) = &self.read {
            match r.receiver.try_recv() {
                Ok(result) => {
                    let current = r.generation == self.generation;
                    self.read = None;
                    if current {
                        match result {
                            Ok(work) => {
                                if !matches!(
                                    work.snapshot.encoding,
                                    Encoding::SrgbStraightRgba8 | Encoding::SrgbPremultipliedRgba8
                                ) {
                                    self.region_reuse = None;
                                    self.error = Some(tr("Unsupported study encoding; no report was shown.").into());
                                } else if session.scientific_stamp(self.source).ok().as_ref()
                                    != Some(&work.snapshot.stamp)
                                {
                                    self.queue(true);
                                } else {
                                    self.config.regions = Some(work.data.regions);
                                    self.snapshot = Some(work.snapshot.clone());
                                    let textures =
                                        self.take_region_textures(&work).unwrap_or_else(|| Textures::of(ctx, &work));
                                    self.ready = Some(Ready { work, textures });
                                    self.error = None;
                                    self.retry = false;
                                }
                            }
                            Err(ScientificSnapshotError::Changed) if !self.retry => {
                                self.retire_snapshot();
                                self.region_reuse = None;
                                self.retry = true;
                                self.fresh = true;
                                self.queued = true;
                                self.next_try = Instant::now() + Duration::from_millis(250);
                            }
                            Err(e) => {
                                self.region_reuse = None;
                                self.error = Some(e.to_string());
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(50));
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let current = r.generation == self.generation;
                    self.read = None;
                    if current {
                        self.region_reuse = None;
                        self.error = Some(tr("The study read stopped. Refresh to try again.").into());
                    }
                }
            }
        }
        // Poll the identity at a bounded rate, not the pixels. No GPU copy
        // occurs unless the exact source actually changed or Refresh is used.
        if self.last_probe.elapsed() >= Duration::from_millis(250) {
            self.last_probe = Instant::now();
            if let Some(snapshot) = &self.snapshot
                && session.scientific_stamp(self.source).ok().as_ref() != Some(&snapshot.stamp)
            {
                self.queue(true);
            }
        }
        if self.queued && Instant::now() >= self.next_try && self.tab.uses_snapshot() {
            let (generation, source, settings) = (self.generation, self.source, self.config.clone());
            let retained = if self.fresh { None } else { self.snapshot.clone() };
            let reusable = retained.as_ref().and_then(|snapshot| {
                self.region_reuse
                    .as_ref()
                    .filter(|reuse| reuse.generation == generation)
                    .and_then(|reuse| reuse.ready.work.matching_full(snapshot, &settings))
                    .cloned()
            });
            if reusable.is_none() {
                self.region_reuse = None;
            }
            let cancel = self.cancel.clone();
            let session = session.clone();
            let (done, receiver) = mpsc::channel();
            let handle = std::thread::Builder::new().name("procraft-scientific-read".into()).spawn(move || {
                if cancel.load(Ordering::Acquire) {
                    return;
                }
                let captured = if let Some(s) = retained {
                    Ok(s)
                } else {
                    // Same desktop serialization owner as the native
                    // Reference window, held only for actual source read.
                    let _one = crate::reference::READS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if cancel.load(Ordering::Acquire) {
                        return;
                    }
                    session.scientific_snapshot(source).map(Arc::new)
                };
                if cancel.load(Ordering::Acquire) {
                    return;
                }
                let answer = captured.map(|snapshot| {
                    let data = if reusable.is_some() {
                        // Retention is admitted only on this same captured Arc,
                        // exact alpha and original band-cut bits at dispatch.
                        compute_with_full::<true>(&snapshot, &settings, reusable)
                    } else {
                        compute(&snapshot, &settings)
                    };
                    Work { snapshot, data }
                });
                if !cancel.load(Ordering::Acquire) {
                    let _ = done.send(answer);
                }
            });
            self.queued = false;
            self.fresh = false;
            if handle.is_ok() {
                self.read = Some(Reading { generation, receiver });
            } else {
                self.region_reuse = None;
                self.error = Some(tr("The study worker could not start.").into());
            }
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    #[cfg(test)]
    pub(crate) fn fixture_pigment_pair(
        &mut self,
        light: &std::path::Path,
        observer: &std::path::Path,
    ) -> Result<(), String> {
        self.tab = Tab::Reference; // Actual tab must still be entered by a click.
        self.pigment.fixture_original_pair(light, observer)
    }
    #[cfg(test)]
    pub(crate) fn fixture_pigment_rgb(&self) -> Option<u32> {
        self.pigment.fixture_rgb()
    }
    #[cfg(test)]
    pub(crate) fn fixture_pigment_apply_rect(&self) -> Option<Rect> {
        self.pigment.fixture_apply_rect()
    }
    #[cfg(test)]
    pub(crate) fn fixture_pigment_calculate_rect(&self) -> Option<Rect> {
        self.pigment.fixture_calculate_rect()
    }

    /// Exact immutable local draft only. A separate native owner must
    /// explicitly admit it on a fresh material layer; no automatic binding.
    pub(crate) fn prepared_spectral_palette(&self) -> Option<Arc<menrva_core::spectral_palette::Palette>> {
        self.pigment.prepared_palette()
    }
    #[cfg(test)]
    pub(crate) fn fixture_pigment_prepare_rect(&self) -> Option<Rect> {
        self.pigment.fixture_prepare_rect()
    }
    pub(crate) fn pigment_tab(&self) -> bool {
        self.tab == Tab::Pigments
    }
    pub(crate) fn allow_pigment_preview(&mut self, allow: bool) {
        self.pigment_preview_allowed = allow;
        self.pigment_preview = None;
    }
    pub(crate) fn take_pigment_preview(&mut self) -> Option<u32> {
        self.pigment_preview.take()
    }

    /// Full-screen native tool; Close returns to the unchanged artwork. An
    /// explicit pigment preview request may set the ordinary brush color.
    pub(crate) fn show(
        &mut self,
        ctx: &Context,
        session: &Arc<CanvasSession>,
        palettes: Option<&menrva_core::Palettes>,
    ) -> bool {
        self.read(ctx, session);
        let screen = ctx.content_rect();
        let mut close = !ctx.egui_wants_keyboard_input() && crate::ui::escape(ctx);
        egui::Area::new(Id::unique("scientific atelier"))
            .fixed_pos(screen.min).order(Order::Foreground).show(ctx,|ui|{
            ui.allocate_rect(screen,Sense::click());
            ui.painter().rect_filled(screen,0.,ui.visuals().panel_fill);
            let short=screen.width().min(screen.height()).max(0.);let pad=(short*0.025).clamp(2.,16.).min(short*0.25);
            let body=screen.shrink(pad);
            ui.scope_builder(UiBuilder::new().max_rect(body),|ui|{
                ui.set_clip_rect(body.intersect(ui.clip_rect()));
                ui.horizontal_wrapped(|ui|{
                    ui.heading(tr("Scientific Atelier"));
                    if ui.button(tr("Close")).clicked(){close=true;}
                });
                ui.small(tr("Scientific and material studies: the artwork stays unchanged except for explicit native Wet Material actions. Pigment Lab may explicitly select the next sRGB brush color."));
                ui.horizontal_wrapped(|ui|for tab in Tab::ALL{
                    if ui.selectable_label(self.tab==tab,tab.name()).clicked(){self.tab=tab;}
                });
                ui.separator();
                egui::ScrollArea::vertical().id_salt(("scientific atelier content",self.tab))
                    .max_height((body.bottom()-ui.cursor().top()).max(1.)).show(ui,|ui|{
                    if self.tab==Tab::Reference{self.reference.show(ui);return;}
                    if self.tab==Tab::Film{self.film.show(ui);return;}
                    if self.tab==Tab::Pigments{
                        self.pigment_preview=self.pigment.show(ui,self.pigment_preview_allowed);
                        return;
                    }
                    if self.tab==Tab::Paper{self.paper_tooth.show(ui,session);return;}
                    if self.tab==Tab::Curing{
                        // CuringPanel is the sole proposal owner.
                        self.curing.show(ui);
                        return;
                    }
                    if self.tab==Tab::WetMaterial{let prepared=self.prepared_spectral_palette();self.wet_material.show(ui,session,&self.curing,prepared);return;}
                    self.source_bar(ui,session);
                    // The paired backing proof has its own explicit alpha model.
                    if self.tab!=Tab::Ground{self.settings(ui);}
                    if self.read.is_some()||self.queued{ui.label(tr("Reading native source / analyzing…"));}
                    if let Some(error)=&self.error{ui.label(error);}
                    let Some(ready)=&self.ready else{return;};
                    let src=&ready.work.snapshot;
                    ui.separator();
                    ui.label(tr(src.stamp.route.label()));
                    if let Some(set)=src.stamp.model_texture_set(){
                        ui.small(format!("{} {}",tr("Texture set"),set+1));
                    }
                    let [sw,sh]=src.source_dimensions;
                    ui.small(format!("{}  ·  {}×{} → {}×{}",
                        src.stamp.profile,sw,sh,src.pixels.width,src.pixels.height));
                    ui.small(tr("Numbers describe the bounded display snapshot, not full-resolution artwork or calibrated physical paint."));
                    match self.tab{
                        Tab::Scale=>self.scale_page(ui),
                        Tab::Values=>self.value_page(ui),
                        Tab::Edges=>self.edge_page(ui),
                        Tab::Regions=>self.region_page(ui,session,palettes),
                        Tab::Structure=>{
                            let source=ready.work.snapshot.clone();
                            let full=options(RegionBox{x:0,y:0,w:source.pixels.width,h:source.pixels.height},&self.config);
                            let [a,b]=ready.work.data.regions;
                            self.structure.show(ui,&source,&full,[a.as_region(),b.as_region()]);
                        }
                        Tab::Ground=>{
                            // Exact live receipt at presentation, in addition to the
                            // bounded parent polling. No stale ground proof can be
                            // shown while the source changes.
                            let source=ready.work.snapshot.clone();
                            if session.scientific_stamp(self.source).ok().as_ref()==Some(&source.stamp){
                                self.ground.show(ui,&source);
                            }else{ui.label(tr("Source changed; refresh before rendering a backing proof."));}
                        }
                        Tab::Reference|Tab::Film|Tab::Paper|Tab::Pigments|Tab::Curing|Tab::WetMaterial=>{}
                    }
                });
            });
        });
        close
    }
    fn source_bar(&mut self, ui: &mut Ui, session: &CanvasSession) {
        ui.horizontal_wrapped(|ui| {
            let model = session.model_info().is_some();
            if ui
                .add_enabled_ui(!model, |ui| ui.selectable_label(self.source == ScientificSource::Canvas, tr("Canvas")))
                .inner
                .clicked()
            {
                self.source(ScientificSource::Canvas);
            }
            if model {
                let src = ScientificSource::ModelAlbedo;
                let admitted = session.scientific_stamp(src).is_ok();
                if ui
                    .add_enabled_ui(admitted, |ui| ui.selectable_label(self.source == src, tr("Model albedo")))
                    .inner
                    .clicked()
                {
                    self.source(src);
                }
                if session.model_channel() != 0 {
                    ui.weak(tr("Select the Color channel to study model albedo."));
                } else {
                    ui.small(tr("Unlit selected texture set; independent of the 3D camera and lights."));
                }
            }
            for i in 0..session.reference_window_count() {
                let src = ScientificSource::Reference(i);
                let admitted = session.scientific_stamp(src).is_ok();
                if ui
                    .add_enabled_ui(admitted, |ui| {
                        ui.selectable_label(self.source == src, format!("{} {}", tr("Reference"), i + 1))
                    })
                    .inner
                    .clicked()
                {
                    self.source(src);
                }
            }
            if ui.button(tr("Refresh source")).clicked() {
                self.queue(true);
            }
        });
    }
    fn settings(&mut self, ui: &mut Ui) {
        self.settings_with_interval_presets::<true>(ui);
    }
    /// The owned route is used only by the same-artifact native comparison.
    fn settings_with_interval_presets<const BORROWED: bool>(&mut self, ui: &mut Ui) {
        let mut neutral = self.config.neutral.is_some();
        let mut value = self.config.neutral.unwrap_or(128);
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            if ui.checkbox(&mut neutral, tr("Composite on a neutral sRGB backing")).changed() {
                changed = true;
            }
            if neutral && ui.add(egui::DragValue::new(&mut value).range(0..=255).prefix("N code ")).changed() {
                changed = true;
            }
        });
        ui.small(if neutral {
            tr("Linear-light source over selected opaque backing.")
        } else {
            tr("Exclude clear pixels; partial alpha contributes proportional sample weight.")
        });
        if changed {
            self.config.neutral = neutral.then_some(value);
            self.queue(false);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Linear-Y intervals (not Munsell value)"));
            #[cfg(test)]
            let mut slots = 0..INTERVAL_PRESETS.len();
            for (n, fixed) in INTERVAL_PRESETS {
                let cuts = if BORROWED {
                    std::borrow::Cow::Borrowed(fixed)
                } else {
                    #[cfg(test)]
                    PRESET_WORK.with(|probe| {
                        if let Some(mut work) = probe.get() {
                            work.vectors += 1;
                            probe.set(Some(work));
                        }
                    });
                    std::borrow::Cow::Owned(equal_cuts(n))
                };
                let response = ui.selectable_label(self.config.cuts.as_slice() == cuts.as_ref(), n.to_string());
                #[cfg(test)]
                PRESET_WORK.with(|probe| {
                    if let Some(mut work) = probe.get() {
                        work.controls[slots.next().unwrap()] = Some((response.id, response.rect));
                        if BORROWED && response.clicked() {
                            work.vectors += 1;
                        }
                        probe.set(Some(work));
                    }
                });
                if response.clicked() {
                    self.config.cuts = cuts.into_owned();
                    self.queue(false);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Custom internal cuts"));
            ui.add(egui::TextEdit::singleline(&mut self.custom).desired_width(190.).char_limit(160));
            let cuts = custom_cuts(&self.custom);
            if ui.add_enabled(cuts.is_some(), egui::Button::new(tr("Apply cuts"))).clicked()
                && let Some(cuts) = cuts
            {
                self.config.cuts = cuts;
                self.queue(false);
            }
        });
    }
    fn scale_page(&self, ui: &mut Ui) {
        let Some(ready) = &self.ready else {
            return;
        };
        ui.heading(tr("Scale ladder"));
        ui.small(tr("Linear luminance Y from snapshot, reduced by exact covered area. Small scales reveal large value masses; this is not a visual acuity prediction."));
        ui.label(tr("Actual source display thumbnail · original RGB and alpha"));
        picture(ui, &ready.textures.original, 560., 250., Sense::hover());
        match &ready.work.data.full {
            Err(e) => {
                ui.label(e);
            }
            Ok(report) => {
                for (i, (z, image)) in report.levels.iter().zip(&ready.textures.scales).enumerate() {
                    ui.label(format!("1/{} · {}×{}", 1u32 << i, z.width, z.height));
                    picture(ui, image, 460., 170., Sense::hover());
                }
            }
        }
    }
    fn value_page(&self, ui: &mut Ui) {
        let Some(ready) = &self.ready else {
            return;
        };
        let r = match &ready.work.data.full {
            Ok(r) => r,
            Err(e) => {
                ui.label(e);
                return;
            }
        };
        ui.heading(tr("Weighted luminance distribution"));
        ui.small(tr("Relative linear sRGB Y, not HSV brightness, CAM16 J or measured reflectance."));
        ui.label(format!(
            "{} {} · {} {}",
            r.included,
            tr("admitted samples"),
            r.contrasts.weight,
            tr("alpha-byte weight")
        ));
        histogram(ui, &r.histogram_weight);
        let [q0, q1, q2, q3, q4] = r.quantiles;
        ui.monospace(format!("Y min/Q1/median/Q3/max: {:.3} / {:.3} / {:.3} / {:.3} / {:.3}", q0, q1, q2, q3, q4));
        ui.label(format!(
            "{} {:.3} · {} {:.3}",
            tr("Mean Y"),
            r.contrasts.mean_luminance,
            tr("RMS contrast"),
            r.contrasts.rms_contrast
        ));
        for (i, band) in r.bands.iter().enumerate() {
            let pct = 100. * band.weight as f64 / r.contrasts.weight.max(1) as f64;
            ui.horizontal_wrapped(|ui| {
                let (swatch, _) = ui.allocate_exact_size(vec2(20., 14.), Sense::hover());
                ui.painter().rect_filled(swatch, 2., Color32::from_gray(gray((band.lower + band.upper) * 0.5)));
                ui.monospace(format!("{}: {:.2}–{:.2} · {:.1}% · {}", i + 1, band.lower, band.upper, pct, band.count));
            });
        }
        if let Some(img) = &ready.textures.bands {
            picture(ui, img, 620., 270., Sense::hover());
        }
        ui.small(tr("Band swatches represent linear-Y midpoints. All changes here are preview only."));
    }
    fn edge_page(&self, ui: &mut Ui) {
        let Some(ready) = &self.ready else {
            return;
        };
        let r = match &ready.work.data.full {
            Ok(r) => r,
            Err(e) => {
                ui.label(e);
                return;
            }
        };
        ui.heading(tr("Separate luminance and chromatic edges"));
        ui.label(format!("{} {:.4}", tr("Luma · mean maximum neighbor |ΔY|"), r.contrasts.mean_luma_edge));
        ui.small(tr(
            "Map display range 0–1 Y; four admitted neighbors. Bright is larger difference, not a focal score.",
        ));
        if let Some(img) = &ready.textures.luma {
            picture(ui, img, 600., 250., Sense::hover());
        }
        ui.separator();
        ui.label(format!(
            "{} {:.4} · {} {:.4}",
            tr("Chroma · mean max OKLab a,b distance"),
            r.contrasts.mean_chroma_edge,
            tr("Map max"),
            ready.textures.max_chroma
        ));
        ui.small(tr("Chroma map is scaled to its own maximum (zero field remains dark), not ΔE00 or a visibility threshold. Absent samples are transparent."));
        if let Some(img) = &ready.textures.chroma {
            picture(ui, img, 600., 250., Sense::hover());
        }
    }
    fn region_page(&mut self, ui: &mut Ui, session: &Arc<CanvasSession>, palettes: Option<&menrva_core::Palettes>) {
        let Some(ready) = &self.ready else {
            return;
        };
        let (w, h) = (ready.work.snapshot.pixels.width, ready.work.snapshot.pixels.height);
        let [mut a, mut b] = self.config.regions.unwrap_or(ready.work.data.regions);
        let mut changed = false;
        let mut picked = None;
        let mut immediate = false;
        ui.heading(tr("Compare two chosen regions"));
        ui.small(tr(
            "Drag on the actual snapshot or enter exact preview pixel bounds. Regions share source and alpha policy.",
        ));
        ui.horizontal_wrapped(|ui| {
            if ui.selectable_label(matches!(self.pick, PickRegion::A), "A").clicked() {
                self.pick = PickRegion::A;
            }
            if ui.selectable_label(matches!(self.pick, PickRegion::B), "B").clicked() {
                self.pick = PickRegion::B;
            }
            if ui.button(tr("Reset regions")).clicked() {
                let [x, y] = RegionBox::defaults(w, h);
                a = x;
                b = y;
                changed = true;
                immediate = true;
            }
        });
        let (rect, response) = picture(ui, &ready.textures.original, 760., 330., Sense::click_and_drag());
        let mark = |p: &egui::Painter, r: RegionBox, label: &str, color: Color32| {
            let at = r.drawn(rect, w, h);
            p.rect_stroke(at, 0., Stroke::new(2., color), StrokeKind::Inside);
            p.text(at.left_top() + vec2(2., 2.), egui::Align2::LEFT_TOP, label, egui::FontId::proportional(16.), color);
        };
        mark(ui.painter(), a, "A", Color32::from_rgb(248, 190, 93));
        mark(ui.painter(), b, "B", Color32::from_rgb(108, 218, 242));
        if response.drag_started()
            && let Some(pos) = response.interact_pointer_pos()
        {
            self.drag = Some(Drag { start: pos, end: pos });
        }
        if let Some(drag) = &mut self.drag {
            if let Some(pos) = response.interact_pointer_pos() {
                drag.end = pos;
            }
            let r = RegionBox::between(rect, drag.start, drag.end, w, h);
            mark(ui.painter(), r, "+", Color32::WHITE);
            if response.drag_stopped() {
                picked = Some(r);
            }
        }
        if let Some(r) = picked {
            self.drag = None;
            match self.pick {
                PickRegion::A => a = r,
                PickRegion::B => b = r,
            }
            changed = true;
            immediate = true;
        }
        changed |= region_inputs(ui, "A", &mut a, w, h);
        changed |= region_inputs(ui, "B", &mut b, w, h);
        // Current report only; changing bounds queues a fresh calculation.
        let read = |ui: &mut Ui, name: &str, r: &Result<RegionRead, String>| match r {
            Ok(x) => {
                ui.label(format!(
                    "{name}: {} samples · weight {} · Y {:.3} [{:.3},{:.3}] · edges Y {:.3}, ab {:.3}",
                    x.n, x.weight, x.mean, x.min, x.max, x.luma, x.chroma
                ));
            }
            Err(e) => {
                ui.label(format!("{name}: {e}"));
            }
        };
        let regs = [a.kept(w, h), b.kept(w, h)];
        let pending = regs != ready.work.data.regions;
        if !pending {
            read(ui, "A", &ready.work.data.a);
            read(ui, "B", &ready.work.data.b);
            if let Some(diff) = &ready.work.data.compare {
                ui.label(format!(
                    "{} {:+.4} · {} {:.4} · {} {:.4}",
                    tr("Mean ΔY B−A"),
                    diff.delta_luminance,
                    tr("Michelson of means"),
                    diff.michelson_mean,
                    tr("Mean OKLab-vector distance"),
                    diff.mean_oklab_distance
                ));
            }
            ui.small(tr("Descriptive metrics for artist-selected areas; not perceptual causation, a score, or a claim about viewer gaze."));
        }
        // Explicit palette draft, tied to the chosen A or B current report.
        let [ra, rb] = regs;
        let chosen = match self.pick {
            PickRegion::A => ra,
            PickRegion::B => rb,
        };
        let alpha = self.config.neutral.map_or(AlphaPolicy::ExcludeTransparent, AlphaPolicy::CompositeOnNeutral);
        if pending
            || self.region_palette.as_ref().is_some_and(|(r, draft)| {
                *r != chosen || draft.alpha_policy() != alpha || draft.source_encoding() != ready.work.snapshot.encoding
            })
        {
            self.region_palette = None;
            self.region_palette_status.clear();
        }
        if !pending && self.drag.is_none() {
            ui.separator();
            ui.small(tr("Region palette: up to 8 interpreted RGB values ranked by effective coverage under the selected alpha policy; no clustering. Atlas matches are exact existing display references."));
            if ui.button(tr("Prepare selected region palette")).clicked() {
                match session.prepare_scientific_region_palette(&ready.work.snapshot, &options(chosen, &self.config)) {
                    Ok(draft) => {
                        self.region_palette = Some((chosen, draft));
                        self.region_palette_status.clear();
                    }
                    Err(e) => {
                        self.region_palette = None;
                        self.region_palette_status = e;
                    }
                }
            }
            if let Some((_, draft)) = &self.region_palette {
                ui.small(match draft.source_encoding() {
                    Encoding::SrgbPremultipliedRgba8 => {
                        tr("Encoded-premultiplied sRGB snapshot; unassociated, quantized RGB is used for analysis.")
                    }
                    Encoding::SrgbStraightRgba8 => tr("Straight sRGB snapshot."),
                    _ => tr("Unsupported study encoding."),
                });
                // Name the actual immutable prepared sample basis, not
                // whichever alpha setting the user is now editing.
                let (rgb_save, atlas_save) = match draft.alpha_policy() {
                    AlphaPolicy::ExcludeTransparent => {
                        ui.small(tr("Interpreted source display RGB; clear pixels excluded, partial coverage ranks the values. Not a raw-file RGB receipt."));
                        (tr("Save source RGB palette"), tr("Save nearest Munsell palette"))
                    }
                    AlphaPolicy::CompositeOnNeutral(v) => {
                        ui.small(menrva_core::trf(
                            "Linear-light composited sRGB over opaque neutral backing #{0}; every sample has full effective coverage. These are composited results, not source RGB.",
                            &[("0", &format!("{v:02X}{v:02X}{v:02X}"))],
                        ));
                        (tr("Save composited RGB palette"), tr("Save Munsell matches of composite"))
                    }
                };
                for entry in draft.entries() {
                    if let Some(c) = menrva_core::munsell::chips().get(entry.nearest) {
                        ui.horizontal_wrapped(|ui| {
                            for rgb in [entry.rgb, c.rgb] {
                                let (rect, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
                                ui.painter().rect_filled(
                                    rect,
                                    2.,
                                    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8),
                                );
                            }
                            ui.label(format!(
                                "#{:06X} · w{} → {} #{:06X} · ΔE00 {:.3}",
                                entry.rgb,
                                entry.weight,
                                menrva_core::munsell::notation(c),
                                c.rgb,
                                entry.delta_e00
                            ));
                        });
                    }
                }
                if let Some(owner) = palettes {
                    ui.horizontal_wrapped(|ui| {
                        for (label, atlas) in [(rgb_save, false), (atlas_save, true)] {
                            if ui.button(label).clicked() {
                                self.region_palette_status =
                                    match session.save_scientific_region_palette(owner, draft, atlas) {
                                        Ok(r) => r
                                            .persistence_notice()
                                            .unwrap_or_else(|| {
                                                if r.added {
                                                    tr("Added to native palettes.")
                                                } else {
                                                    tr("Exact palette already present.")
                                                }
                                            })
                                            .to_owned(),
                                        Err(e) => e,
                                    };
                            }
                        }
                    });
                }
            }
            ui.label(&self.region_palette_status);
        }
        if changed {
            self.config.regions = Some(regs);
        }
        if pending {
            ui.label(tr("Pending region bounds; apply to recompute."));
            if ui.button(tr("Apply regions")).clicked() || immediate {
                self.queue_regions(session);
            }
        }
    }
}

fn picture(ui: &mut Ui, t: &TextureHandle, max_w: f32, max_h: f32, sense: Sense) -> (Rect, egui::Response) {
    let [w, h] = t.size();
    let scale = (ui.available_width().min(max_w).max(1.) / w.max(1) as f32).min(max_h / h.max(1) as f32);
    let size = Vec2::new(w as f32 * scale, h as f32 * scale);
    let (rect, response) = ui.allocate_exact_size(size, sense);
    ui.painter().rect_filled(rect, 0., ui.visuals().extreme_bg_color);
    ui.painter().image(t.id(), rect, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color32::WHITE);
    (rect, response)
}
fn histogram(ui: &mut Ui, weights: &[u64; 256]) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 700.), 100.), Sense::hover());
    let max = weights.iter().copied().max().unwrap_or(0).max(1) as f32;
    let ink = ui.visuals().text_color();
    for (i, &weight) in weights.iter().enumerate() {
        let x = rect.left() + i as f32 / 256. * rect.width();
        let right = rect.left() + (i + 1) as f32 / 256. * rect.width();
        let y = rect.bottom() - weight as f32 / max * rect.height();
        ui.painter().rect_filled(Rect::from_min_max(pos2(x, y), pos2(right, rect.bottom())), 0., ink);
    }
    ui.label("Y: 0 · 0.5 · 1");
}
fn region_inputs(ui: &mut Ui, name: &str, r: &mut RegionBox, w: u32, h: u32) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(name);
        changed |= ui.add(egui::DragValue::new(&mut r.x).range(0..=w.saturating_sub(1)).prefix("x ")).changed();
        changed |= ui.add(egui::DragValue::new(&mut r.y).range(0..=h.saturating_sub(1)).prefix("y ")).changed();
        changed |= ui.add(egui::DragValue::new(&mut r.w).range(1..=w.max(1)).prefix("w ")).changed();
        changed |= ui.add(egui::DragValue::new(&mut r.h).range(1..=h.max(1)).prefix("h ")).changed();
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    fn roi_summary_snapshot(
        session: &Arc<CanvasSession>,
        w: u32,
        h: u32,
        alpha: impl Fn(u32) -> u8,
    ) -> ScientificSnapshot {
        let mut bytes = Vec::with_capacity(w as usize * h as usize * 4);
        for i in 0..w * h {
            bytes.extend_from_slice(&[(i * 29 % 256) as u8, (i * 47 % 256) as u8, (i * 97 % 256) as u8, alpha(i)]);
        }
        let image = image::RgbaImage::from_raw(w, h, bytes.clone()).unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        session.set_reference_picture(png.into_inner());
        let snapshot = session.scientific_snapshot(ScientificSource::Reference(0)).unwrap();
        assert_eq!((snapshot.pixels.width, snapshot.pixels.height), (w, h));
        assert_eq!(snapshot.pixels.rgba, bytes);
        snapshot
    }

    fn roi_contrast_bits(c: &analysis::Contrast) -> [u32; 10] {
        [
            c.mean_luminance,
            c.min_luminance,
            c.max_luminance,
            c.rms_luminance,
            c.rms_contrast,
            c.mean_luma_edge,
            c.mean_chroma_edge,
            c.mean_oklab[0],
            c.mean_oklab[1],
            c.mean_oklab[2],
        ]
        .map(f32::to_bits)
    }

    fn assert_roi_report_bits(a: &Report, b: &Report) {
        assert_eq!(a, b);
        assert_eq!(roi_contrast_bits(&a.contrasts), roi_contrast_bits(&b.contrasts));
        assert_eq!(a.contrasts.weight, b.contrasts.weight);
        assert_eq!(a.quantiles.map(f32::to_bits), b.quantiles.map(f32::to_bits));
        for (x, y) in a.bands.iter().zip(&b.bands) {
            assert_eq!([x.lower, x.upper].map(f32::to_bits), [y.lower, y.upper].map(f32::to_bits));
        }
        for (x, y) in a.levels.iter().zip(&b.levels) {
            for (p, q) in [
                (&x.luminance, &y.luminance),
                (&x.coverage, &y.coverage),
                (&x.luma_edge, &y.luma_edge),
                (&x.chroma_edge, &y.chroma_edge),
            ] {
                assert!(p.iter().zip(q).all(|(p, q)| p.to_bits() == q.to_bits()));
            }
        }
    }
    fn assert_roi_summary_bits(a: &Result<RegionRead, String>, b: &Result<RegionRead, String>) {
        match (a, b) {
            (Ok(a), Ok(b)) => {
                assert_eq!((a.n, a.weight), (b.n, b.weight));
                assert_eq!(
                    [a.mean, a.min, a.max, a.luma, a.chroma].map(f32::to_bits),
                    [b.mean, b.min, b.max, b.luma, b.chroma].map(f32::to_bits)
                );
            }
            (Err(a), Err(b)) => assert_eq!(a, b),
            _ => panic!("region summary admission changed"),
        }
    }
    fn compare_roi_reuse(
        source: &ScientificSnapshot,
        config: &Config,
        old_count: (usize, usize),
        new_count: (usize, usize),
    ) -> AnalysisSet {
        REGION_SUMMARY_ADMISSIONS.with(|probe| probe.set(Some((0, 0))));
        let old = compute_with_region_reuse::<false>(source, config);
        assert_eq!(REGION_SUMMARY_ADMISSIONS.with(|probe| probe.replace(Some((0, 0)))), Some(old_count));
        let new = compute(source, config);
        assert_eq!(REGION_SUMMARY_ADMISSIONS.with(|probe| probe.replace(None)), Some(new_count));
        assert_eq!(old.regions, new.regions);
        match (&old.full, &new.full) {
            (Ok(a), Ok(b)) => assert_roi_report_bits(a, b),
            (Err(a), Err(b)) => assert_eq!(a, b),
            _ => panic!("full report admission changed"),
        }
        assert_roi_summary_bits(&old.a, &new.a);
        assert_roi_summary_bits(&old.b, &new.b);
        let difference_bits =
            |c: RegionContrast| [c.delta_luminance, c.michelson_mean, c.mean_oklab_distance].map(f32::to_bits);
        assert_eq!(old.compare.map(difference_bits), new.compare.map(difference_bits));
        // In addition to visible fields, compare every base contrast bit
        // when a successful full report owns the matching summary.
        if let Ok(report) = &new.full {
            let whole = RegionBox { x: 0, y: 0, w: source.pixels.width, h: source.pixels.height };
            if new.regions.contains(&whole) {
                let summary = analysis::analyze_summary(
                    whole.w,
                    whole.h,
                    &source.pixels.rgba,
                    source.encoding,
                    &options(whole, config),
                )
                .unwrap();
                assert_eq!(report.included, summary.included);
                assert_eq!(report.contrasts.weight, summary.contrasts.weight);
                assert_eq!(roi_contrast_bits(&report.contrasts), roi_contrast_bits(&summary.contrasts));
            }
        }
        new
    }

    #[test]
    fn native_scientific_region_summary_reuses_exact_clamped_regions_and_keeps_failures() {
        let session = CanvasSession::new(16, 16);
        let source = roi_summary_snapshot(&session, 13, 11, |i| [0, 1, 127, 128, 254, 255][(i % 6) as usize]);
        let before = (
            session.edits(),
            session.layers(),
            session.color(),
            session.reference_picture(),
            session.reference_window(),
            source.pixels.clone(),
        );
        let whole = RegionBox { x: 0, y: 0, w: 13, h: 11 };
        let oversized = RegionBox { x: 0, y: 0, w: u32::MAX, h: u32::MAX };
        let half = RegionBox { x: 3, y: 2, w: 10, h: 9 };
        let same_half = RegionBox { x: 3, y: 2, w: u32::MAX, h: u32::MAX };
        let other = RegionBox { x: 0, y: 0, w: 3, h: 2 };
        let transparent = RegionBox { x: 0, y: 0, w: 1, h: 1 };
        for neutral in [None, Some(0), Some(117), Some(255)] {
            let mut config = Config { neutral, ..Default::default() };
            for (pair, former, current) in [
                ([whole, oversized], (2, 286), (0, 0)),
                ([half, same_half], (2, 180), (1, 90)),
                ([whole, half], (2, 233), (1, 90)),
                ([half, whole], (2, 233), (1, 90)),
                ([half, other], (2, 96), (2, 96)),
            ] {
                config.regions = Some(pair);
                let result = compare_roi_reuse(&source, &config, former, current);
                assert!(result.a.is_ok() && result.b.is_ok() && result.compare.is_some());
            }
        }
        let config = Config { regions: Some([transparent, transparent]), ..Default::default() };
        let result = compare_roi_reuse(&source, &config, (2, 2), (1, 1));
        assert!(result.full.is_ok());
        assert_eq!(result.a.err().unwrap(), analysis::AnalysisError::Empty.to_string());
        assert_eq!(result.b.err().unwrap(), analysis::AnalysisError::Empty.to_string());
        assert!(result.compare.is_none());

        // Valid premultiplied numbers exercise the actual canvas encoding
        // path without requiring GPU capture. This copy is not an export receipt.
        let mut premult = source.clone();
        premult.encoding = Encoding::SrgbPremultipliedRgba8;
        for p in premult.pixels.rgba.as_chunks_mut::<4>().0 {
            let alpha = p[3] as u16;
            for code in &mut p[..3] {
                *code = ((u16::from(*code) * alpha + 127) / 255) as u8;
            }
        }
        for neutral in [None, Some(117)] {
            let config = Config { neutral, regions: Some([whole, oversized]), ..Default::default() };
            compare_roi_reuse(&premult, &config, (2, 286), (0, 0));
        }
        // A bad pixel outside the requested subsets must not poison their
        // previously valid results merely because the full report failed.
        premult.pixels.rgba[..4].copy_from_slice(&[250, 0, 0, 1]);
        let config = Config { regions: Some([half, same_half]), ..Default::default() };
        let result = compare_roi_reuse(&premult, &config, (2, 180), (1, 90));
        assert_eq!(result.full.unwrap_err(), analysis::AnalysisError::InvalidPremultiplication.to_string());
        assert!(result.a.is_ok() && result.b.is_ok() && result.compare.is_some());
        let config = Config { regions: Some([half, other]), ..Default::default() };
        let result = compare_roi_reuse(&premult, &config, (2, 96), (2, 96));
        assert!(result.full.is_err() && result.a.is_ok());
        assert_eq!(result.b.err().unwrap(), analysis::AnalysisError::InvalidPremultiplication.to_string());
        assert!(result.compare.is_none());
        let config = Config { regions: Some([whole, oversized]), ..Default::default() };
        let result = compare_roi_reuse(&premult, &config, (2, 286), (1, 143));
        assert_eq!(result.a.err().unwrap(), analysis::AnalysisError::InvalidPremultiplication.to_string());
        assert_eq!(result.b.err().unwrap(), analysis::AnalysisError::InvalidPremultiplication.to_string());
        assert!(result.compare.is_none());
        assert_eq!(
            (
                session.edits(),
                session.layers(),
                session.color(),
                session.reference_picture(),
                session.reference_window(),
                source.pixels.clone()
            ),
            before
        );

        let clear = roi_summary_snapshot(&session, 13, 11, |_| 0);
        let result = compare_roi_reuse(&clear, &config, (2, 286), (1, 143));
        assert_eq!(result.full.unwrap_err(), analysis::AnalysisError::Empty.to_string());
        assert_eq!(result.a.err().unwrap(), analysis::AnalysisError::Empty.to_string());
        assert_eq!(result.b.err().unwrap(), analysis::AnalysisError::Empty.to_string());
        assert!(result.compare.is_none());
        let config = Config { neutral: Some(117), ..config };
        let result = compare_roi_reuse(&clear, &config, (2, 286), (0, 0));
        assert_eq!(result.a.as_ref().unwrap().weight, 143 * 255);

        // An invalid cut remains an admission error even for matching regions.
        let config = Config { cuts: vec![0.7, 0.2], ..config };
        let result = compare_roi_reuse(&clear, &config, (2, 286), (1, 143));
        assert_eq!(result.a.err().unwrap(), analysis::AnalysisError::InvalidBands.to_string());
        assert_eq!(result.b.err().unwrap(), analysis::AnalysisError::InvalidBands.to_string());
        assert!(result.compare.is_none());

        // One-column source defaults naturally describe the same full ROI.
        let one = roi_summary_snapshot(&session, 1, 11, |i| if i == 0 { 0 } else { 127 });
        let result = compare_roi_reuse(&one, &Config::default(), (2, 22), (0, 0));
        assert_eq!(result.regions, [RegionBox { x: 0, y: 0, w: 1, h: 11 }; 2]);
        assert_eq!(result.a.unwrap().n, 10);
        eprintln!("NATIVE SCIENTIFIC ROI EXACT MATCH FULL/PARTIAL/ERROR ADMISSIONS AND ALL CONTRAST BITS");
    }

    #[test]
    fn native_scientific_max_roi_reuse_skips_exact_two_full_summaries() {
        let session = CanvasSession::new(16, 16);
        let source = roi_summary_snapshot(&session, 512, 512, |i| [0, 1, 127, 128, 254, 255][(i % 6) as usize]);
        let full = RegionBox { x: 0, y: 0, w: 512, h: 512 };
        let config = Config { regions: Some([full, full]), ..Default::default() };
        let result = compare_roi_reuse(&source, &config, (2, 524288), (0, 0));
        assert!(result.full.is_ok() && result.a.is_ok() && result.b.is_ok());
        eprintln!("NATIVE SCIENTIFIC MAX ROI EXACT TWO-TO-ZERO SUMMARY ADMISSIONS; FORMER 524288 REQUESTED CELLS");
    }

    fn atelier_texture_ids(r: &Ready) -> Vec<egui::TextureId> {
        let t = &r.textures;
        std::iter::once(&t.original)
            .chain(&t.scales)
            .chain(t.bands.iter())
            .chain(t.luma.iter())
            .chain(t.chroma.iter())
            .map(TextureHandle::id)
            .collect()
    }
    // A painter-free fixture owns the actual upload/free commands alongside the
    // shapes. Retain each ordered update, including the atlas and non-study textures.
    #[derive(PartialEq)]
    struct TextureReceipt {
        set: std::collections::HashMap<egui::TextureId, Vec<egui::epaint::ImageDelta>>,
        free: std::collections::HashSet<egui::TextureId>,
    }

    impl std::fmt::Debug for TextureReceipt {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("TextureReceipt").field("uploads", &self.set.len()).field("free", &self.free).finish()
        }
    }

    struct ObservedFrame {
        output: egui::FullOutput,
        textures_delta: TextureReceipt,
    }

    impl std::ops::Deref for ObservedFrame {
        type Target = egui::FullOutput;

        fn deref(&self) -> &Self::Target {
            &self.output
        }
    }

    impl ObservedFrame {
        fn take(mut output: egui::FullOutput) -> Self {
            let set = std::mem::take(&mut output.textures_delta.set)
                .into_iter()
                .map(|(id, updates)| (id, updates.into_iter().collect()))
                .collect();
            let free = std::mem::take(&mut output.textures_delta.free).into_iter().collect();
            assert!(output.textures_delta.is_empty());
            let textures_delta = TextureReceipt { set, free };
            assert!(textures_delta.set.values().all(|updates| !updates.is_empty()));
            assert!(!textures_delta.free.contains(&egui::TextureId::default()));
            Self { output, textures_delta }
        }

        fn initial_atlas(&self) {
            let updates = &self.textures_delta.set[&egui::TextureId::default()];
            let first = &updates[0];
            assert!(first.is_whole());
            let egui::ImageData::Color(image) = &first.image;
            assert_eq!(image.pixels.first(), Some(&egui::Color32::WHITE));
        }
    }

    fn atelier_read_frame(
        ctx: &Context,
        a: &mut Atelier,
        session: &Arc<CanvasSession>,
        events: Vec<egui::Event>,
        time: &mut f64,
    ) -> ObservedFrame {
        let first = *time == 0.;
        *time += 1. / 60.;
        let out = ObservedFrame::take(ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400., 1800.))),
                time: Some(*time),
                events,
                ..Default::default()
            },
            |ui| {
                assert!(!a.show(ui.ctx(), session, None));
            },
        ));
        if first {
            out.initial_atlas();
        }
        out
    }
    fn atelier_wait(
        ctx: &Context,
        a: &mut Atelier,
        session: &Arc<CanvasSession>,
        time: &mut f64,
        mut seen: impl FnMut(&TextureReceipt),
    ) {
        let start = Instant::now();
        loop {
            let out = atelier_read_frame(ctx, a, session, vec![], time);
            seen(&out.textures_delta);
            if a.read.is_none() && !a.queued && (a.ready.is_some() || a.error.is_some()) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "native analysis worker never settled");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn atelier_find_label(shape: &egui::Shape, label: &str) -> Option<Pos2> {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos + text.galley.size() / 2.),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| atelier_find_label(s, label)),
            _ => None,
        }
    }

    #[test]
    fn native_scientific_region_only_refresh_keeps_full_report_and_all_eight_texture_owners() {
        let session = CanvasSession::new(16, 16);
        let _ = roi_summary_snapshot(&session, 512, 512, |i| [0, 1, 127, 128, 254, 255][(i % 6) as usize]);
        let before = (session.edits(), session.color(), session.layers(), session.reference_picture());
        let mut a = Atelier::default();
        a.tab = Tab::Regions;
        a.source(ScientificSource::Reference(0));
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::new(1).unwrap());
        ATELIER_TEXTURE_SET_BUILDS.with(|n| n.set(0));
        let mut time = 0.;
        let mut uploaded = std::collections::HashMap::new();
        atelier_wait(&ctx, &mut a, &session, &mut time, |delta| {
            for (id, images) in &delta.set {
                if images.len() == 1 && images[0].is_whole() {
                    uploaded.insert(*id, images[0].clone());
                }
            }
        });
        let ready = a.ready.as_ref().expect("current admitted full reference");
        assert_eq!(ready.work.data.full_analyses, 1);
        let report = Arc::clone(ready.work.data.full.as_ref().unwrap());
        let snapshot = Arc::clone(&ready.work.snapshot);
        let ids = atelier_texture_ids(ready);
        assert_eq!(ids.len(), 8);
        assert!(ids.iter().all(|id| uploaded.contains_key(id)));
        let images = ids.iter().map(|id| uploaded.remove(id).unwrap()).collect::<Vec<_>>();
        assert_eq!(ATELIER_TEXTURE_SET_BUILDS.with(std::cell::Cell::get), 1);
        let original_generation = a.generation;
        // The existing region inputs author bounds before Apply. Activate
        // that actual native button rather than bypass its queue owner.
        let target = [RegionBox { x: 11, y: 13, w: 17, h: 19 }, RegionBox { x: 300, y: 201, w: 23, h: 31 }];
        a.config.regions = Some(target);
        let out = atelier_read_frame(&ctx, &mut a, &session, vec![], &mut time);
        let at = out
            .shapes
            .iter()
            .find_map(|s| atelier_find_label(&s.shape, tr("Apply regions")).filter(|p| s.clip_rect.contains(*p)))
            .expect("native Apply regions button");
        let pointer = |pressed| {
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        atelier_read_frame(&ctx, &mut a, &session, pointer(true), &mut time);
        let release = atelier_read_frame(&ctx, &mut a, &session, pointer(false), &mut time);
        assert_eq!(a.generation, original_generation + 1);
        assert!(a.ready.is_none() && a.queued);
        assert_eq!(atelier_texture_ids(&a.region_reuse.as_ref().unwrap().ready), ids);
        assert!(ids.iter().all(|id| !release.textures_delta.free.contains(id)));
        atelier_wait(&ctx, &mut a, &session, &mut time, |delta| {
            for id in &ids {
                assert!(!delta.set.contains_key(id), "region-only refresh uploaded a full display texture again");
                assert!(!delta.free.contains(id), "region-only refresh retired a retained full display texture");
            }
        });
        let now = a.ready.as_ref().unwrap();
        assert!(a.region_reuse.is_none() && !a.fresh);
        assert_eq!(now.work.data.regions, target);
        assert_eq!(now.work.data.full_analyses, 0);
        assert!(Arc::ptr_eq(&report, now.work.data.full.as_ref().unwrap()));
        assert!(Arc::ptr_eq(&snapshot, &now.work.snapshot));
        assert_eq!(atelier_texture_ids(now), ids);
        assert_eq!(ATELIER_TEXTURE_SET_BUILDS.with(std::cell::Cell::get), 1);
        // An ordinary fresh full computation over these same immutable
        // values is the numerical/image oracle. It must be indistinguishable.
        let former = Work { snapshot: Arc::clone(&snapshot), data: compute(&snapshot, &a.config) };
        assert_eq!(former.data.full_analyses, 1);
        assert_roi_report_bits(former.data.full.as_ref().unwrap(), now.work.data.full.as_ref().unwrap());
        assert_roi_summary_bits(&former.data.a, &now.work.data.a);
        assert_roi_summary_bits(&former.data.b, &now.work.data.b);
        let bits = |c: RegionContrast| [c.delta_luminance, c.michelson_mean, c.mean_oklab_distance].map(f32::to_bits);
        assert_eq!(former.data.compare.map(bits), now.work.data.compare.map(bits));
        let fresh_ctx = Context::default();
        let mut fresh = None;
        let frame = ObservedFrame::take(fresh_ctx.run_ui(egui::RawInput::default(), |ui| {
            fresh = Some(Textures::of(ui.ctx(), &former));
        }));
        frame.initial_atlas();
        let delta = &frame.textures_delta;
        let fresh = fresh.unwrap();
        let fresh = Ready { work: former, textures: fresh };
        for (id, initial) in atelier_texture_ids(&fresh).iter().zip(&images) {
            let rebuilt = &delta.set[id][0];
            assert!(
                initial == rebuilt,
                "rebuilding any of the eight native images must preserve exact bytes and filters"
            );
        }
        assert_eq!((session.edits(), session.color(), session.layers(), session.reference_picture()), before);
        eprintln!("NATIVE SCIENTIFIC 512x512 REGION ONLY: ZERO FULL ANALYSES AND ZERO EIGHT-TEXTURE REPLACEMENTS");
    }

    #[test]
    fn native_scientific_full_reuse_refuses_changed_basis_replacement_and_failed_admission() {
        let session = CanvasSession::new(16, 16);
        let _ = roi_summary_snapshot(&session, 13, 11, |i| [0, 1, 127, 128, 254, 255][(i % 6) as usize]);
        let mut a = Atelier::default();
        a.tab = Tab::Regions;
        a.source(ScientificSource::Reference(0));
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::new(1).unwrap());
        let mut time = 0.;
        atelier_wait(&ctx, &mut a, &session, &mut time, |_| {});
        let ready = a.ready.as_ref().unwrap();
        let original = Arc::clone(ready.work.data.full.as_ref().unwrap());
        let snapshot = Arc::clone(&ready.work.snapshot);
        assert!(ready.work.matching_full(&snapshot, &a.config).is_some());
        let another_arc = Arc::new((*snapshot).clone());
        assert!(
            ready.work.matching_full(&another_arc, &a.config).is_none(),
            "equal bytes are not equal immutable owner"
        );
        let mut changed_encoding = (*snapshot).clone();
        changed_encoding.encoding = Encoding::DisplayP3Rgba8;
        let changed_encoding = Arc::new(changed_encoding);
        assert!(ready.work.matching_full(&changed_encoding, &a.config).is_none());
        let mut changed = a.config.clone();
        changed.cuts[0] = f32::from_bits(changed.cuts[0].to_bits() + 1);
        assert!(ready.work.matching_full(&snapshot, &changed).is_none());
        let changed_alpha = Config { neutral: Some(117), ..a.config.clone() };
        assert!(ready.work.matching_full(&snapshot, &changed_alpha).is_none());
        let mut old_ids = atelier_texture_ids(ready);
        let whole = RegionBox { x: 0, y: 0, w: 13, h: 11 };
        let partial = RegionBox { x: 3, y: 2, w: 5, h: 7 };
        a.config.regions = Some([partial, whole]);
        a.queue_regions(&session);
        assert!(a.region_reuse.is_some() && a.ready.is_none());
        // Any actual full-input change invalidates even a waiting retained
        // generation before another analysis result can publish.
        a.config = changed_alpha;
        a.config.regions = Some([partial, whole]);
        a.queue(false);
        assert!(a.region_reuse.is_none());
        let mut freed = Vec::new();
        atelier_wait(&ctx, &mut a, &session, &mut time, |delta| freed.extend(delta.free.iter().copied()));
        assert!(old_ids.iter().all(|id| freed.contains(id)));
        let ready = a.ready.as_ref().unwrap();
        assert_eq!(ready.work.data.full_analyses, 1);
        assert!(!Arc::ptr_eq(&original, ready.work.data.full.as_ref().unwrap()));
        old_ids = atelier_texture_ids(ready);
        a.config.cuts[0] = f32::from_bits(a.config.cuts[0].to_bits() + 1);
        a.queue(false);
        freed.clear();
        atelier_wait(&ctx, &mut a, &session, &mut time, |delta| freed.extend(delta.free.iter().copied()));
        assert!(old_ids.iter().all(|id| freed.contains(id)));
        assert_eq!(a.ready.as_ref().unwrap().work.data.full_analyses, 1);

        // Deterministic delayed worker receipt on the replaced source.
        let old = a.ready.as_ref().unwrap();
        old_ids = atelier_texture_ids(old);
        let old_snapshot = Arc::clone(&old.work.snapshot);
        let old_report = Arc::clone(old.work.data.full.as_ref().unwrap());
        a.config.regions = Some([whole, partial]);
        a.queue_regions(&session);
        assert!(a.region_reuse.is_some());
        let data = compute_with_full::<true>(&old_snapshot, &a.config, Some(old_report));
        let (send, receiver) = mpsc::channel();
        let generation = a.generation;
        a.read = Some(Reading { generation, receiver });
        a.queued = false;
        a.fresh = false;
        session.set_reference_picture(b"invalid reference replacement".to_vec());
        assert!(send.send(Ok(Work { snapshot: old_snapshot, data })).is_ok());
        freed.clear();
        atelier_wait(&ctx, &mut a, &session, &mut time, |delta| {
            freed.extend(delta.free.iter().copied());
        });
        assert!(a.ready.is_none() && a.region_reuse.is_none() && a.error.is_some());
        assert!(old_ids.iter().all(|id| freed.contains(id)));

        // Restore a real new source; no old texture owner can resurrect.
        let _ = roi_summary_snapshot(&session, 13, 11, |i| [0, 1, 127, 128, 254, 255][(i % 6) as usize]);
        a.queue(true);
        atelier_wait(&ctx, &mut a, &session, &mut time, |_| {});
        let ready = a.ready.as_ref().unwrap();
        assert_eq!(ready.work.data.full_analyses, 1);
        let fresh_ids = atelier_texture_ids(ready);
        assert!(fresh_ids.iter().all(|id| !old_ids.contains(id)));

        // A stopped current worker must also retire its hidden handles.
        a.config.regions = Some([partial, partial]);
        a.queue_regions(&session);
        let (send, receiver) = mpsc::channel();
        a.read = Some(Reading { generation: a.generation, receiver });
        a.queued = false;
        drop(send);
        let frame = atelier_read_frame(&ctx, &mut a, &session, vec![], &mut time);
        assert!(a.region_reuse.is_none() && a.ready.is_none() && a.error.is_some());
        assert!(fresh_ids.iter().all(|id| frame.textures_delta.free.contains(id)));

        // Failed full analysis is not an immutable basis, even when the
        // source is available and both requested summary rectangles match.
        let _ = roi_summary_snapshot(&session, 13, 11, |_| 0);
        a.config.neutral = None;
        a.queue(true);
        atelier_wait(&ctx, &mut a, &session, &mut time, |_| {});
        let ready = a.ready.as_ref().unwrap();
        assert!(ready.work.data.full.is_err());
        assert_eq!(ready.work.data.full_analyses, 1);
        assert_eq!(atelier_texture_ids(ready).len(), 1);
        a.config.regions = Some([whole, whole]);
        a.queue_regions(&session);
        assert!(a.region_reuse.is_none());
        atelier_wait(&ctx, &mut a, &session, &mut time, |_| {});
        let ready = a.ready.as_ref().unwrap();
        assert!(ready.work.data.full.is_err());
        assert_eq!(ready.work.data.full_analyses, 1);
        eprintln!("NATIVE SCIENTIFIC ROI CACHE EXACT SOURCE/BASIS REFUSAL AND FAILED OWNER RETIREMENT");
    }

    fn atelier_click_child(ctx: &Context, a: &mut Atelier, session: &Arc<CanvasSession>, time: &mut f64, label: &str) {
        let out = atelier_read_frame(ctx, a, session, vec![], time);
        let at = out
            .shapes
            .iter()
            .find_map(|s| atelier_find_label(&s.shape, label).filter(|p| s.clip_rect.contains(*p)))
            .expect("actual native scientific child Compute control");
        let pointer = |pressed| {
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        let _ = atelier_read_frame(ctx, a, session, pointer(true), time);
        let _ = atelier_read_frame(ctx, a, session, pointer(false), time);
    }
    fn atelier_compute_child(
        ctx: &Context,
        a: &mut Atelier,
        session: &Arc<CanvasSession>,
        time: &mut f64,
        tab: Tab,
    ) -> Vec<egui::TextureId> {
        a.tab = tab;
        let label = match tab {
            Tab::Ground => tr("Compute backing proof"),
            Tab::Structure => tr("Compute structure"),
            _ => panic!("not a source-owned scientific child"),
        };
        atelier_click_child(ctx, a, session, time, label);
        let start = Instant::now();
        loop {
            let _ = atelier_read_frame(ctx, a, session, vec![], time);
            let ids = match tab {
                Tab::Ground => a.ground.fixture_texture_ids(),
                Tab::Structure => a.structure.fixture_texture_ids(),
                _ => panic!("not a source-owned scientific child"),
            };
            if !ids.is_empty() {
                return ids;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "actual native child did not produce its textures");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn native_scientific_fresh_source_retires_hidden_children_and_revokes_same_stamp_pending_workers() {
        let session = CanvasSession::new(16, 16);
        let _ = roi_summary_snapshot(&session, 13, 11, |i| [0, 1, 127, 128, 254, 255][(i % 6) as usize]);
        let origin = ScientificSource::Reference(0);
        assert!(
            session.scientific_stamp(ScientificSource::Canvas).is_err(),
            "unattached canvas is the refused B source"
        );
        let stamp = session.scientific_stamp(origin).unwrap();
        let before = (session.edits(), session.color(), session.layers(), session.reference_picture());
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::new(1).unwrap());
        let mut a = Atelier::default();
        a.tab = Tab::Regions;
        a.source(origin);
        let mut time = 0.;
        atelier_wait(&ctx, &mut a, &session, &mut time, |_| {});
        let ground = atelier_compute_child(&ctx, &mut a, &session, &mut time, Tab::Ground);
        let structure = atelier_compute_child(&ctx, &mut a, &session, &mut time, Tab::Structure);
        assert_eq!((ground.len(), structure.len()), (5, 3));
        // Source is unchanged on a config-only queue. Both exact child
        // owners (including the currently hidden one) may survive it.
        a.tab = Tab::Regions;
        a.queue(false);
        let mut freed = Vec::new();
        atelier_wait(&ctx, &mut a, &session, &mut time, |delta| freed.extend(delta.free.iter().copied()));
        assert_eq!(a.ground.fixture_texture_ids(), ground);
        assert_eq!(a.structure.fixture_texture_ids(), structure);
        assert!(ground.iter().chain(&structure).all(|id| !freed.contains(id)));

        // Fresh source request retires all eight child textures even
        // though neither child is shown and the requested source refuses.
        a.source(ScientificSource::Canvas);
        freed.clear();
        atelier_wait(&ctx, &mut a, &session, &mut time, |delta| freed.extend(delta.free.iter().copied()));
        assert!(a.ready.is_none() && a.error.is_some());
        assert!(ground.iter().chain(&structure).all(|id| freed.contains(id)));
        assert!(a.ground.fixture_texture_ids().is_empty() && a.structure.fixture_texture_ids().is_empty());
        assert_eq!(a.ground.fixture_worker_state(), (false, false, false));
        assert_eq!(a.structure.fixture_worker_state(), (false, false, false));

        a.source(origin);
        atelier_wait(&ctx, &mut a, &session, &mut time, |_| {});
        assert_eq!(a.ready.as_ref().unwrap().work.snapshot.stamp, stamp);

        // Each child separately delivers a successful old result and a
        // disconnect. A -> refused B -> exact same A stamp never restores
        // admission to the earlier explicitly revoked child request.
        for (ground_success, structure_success) in [(true, false), (false, true)] {
            let new_ground = atelier_compute_child(&ctx, &mut a, &session, &mut time, Tab::Ground);
            let new_structure = atelier_compute_child(&ctx, &mut a, &session, &mut time, Tab::Structure);
            assert!(new_ground.iter().all(|id| !ground.contains(id)));
            assert!(new_structure.iter().all(|id| !structure.contains(id)));
            let snapshot = Arc::clone(&a.ready.as_ref().unwrap().work.snapshot);
            let finish_ground = a.ground.fixture_hold_native_answer(&snapshot);
            let finish_structure = a.structure.fixture_hold_native_answer(&snapshot);
            assert_eq!(a.ground.fixture_worker_state(), (true, false, false));
            assert_eq!(a.structure.fixture_worker_state(), (true, false, false));

            a.tab = Tab::Regions;
            a.source(ScientificSource::Canvas);
            atelier_wait(&ctx, &mut a, &session, &mut time, |_| {});
            assert!(a.error.is_some() && a.ready.is_none());
            assert_eq!(a.ground.fixture_worker_state(), (true, true, false));
            assert_eq!(a.structure.fixture_worker_state(), (true, true, false));
            a.source(origin);
            atelier_wait(&ctx, &mut a, &session, &mut time, |_| {});
            assert_eq!(a.ready.as_ref().unwrap().work.snapshot.stamp, stamp);
            assert_eq!(a.ground.fixture_worker_state(), (true, true, false));
            assert_eq!(a.structure.fixture_worker_state(), (true, true, false));

            // Native Compute controls remain disabled until the old
            // physical receiver actually terminates. No overlapping job.
            a.tab = Tab::Ground;
            atelier_click_child(&ctx, &mut a, &session, &mut time, tr("Compute backing proof"));
            assert_eq!(a.ground.fixture_worker_state(), (true, true, false));
            a.tab = Tab::Structure;
            atelier_click_child(&ctx, &mut a, &session, &mut time, tr("Compute structure"));
            assert_eq!(a.structure.fixture_worker_state(), (true, true, false));
            finish_ground(ground_success);
            finish_structure(structure_success);
            a.tab = Tab::Reference; // Neither child shown, no source capture.
            let _ = atelier_read_frame(&ctx, &mut a, &session, vec![], &mut time);
            assert_eq!(a.ground.fixture_worker_state(), (false, false, false));
            assert_eq!(a.structure.fixture_worker_state(), (false, false, false));
            assert!(a.ground.fixture_texture_ids().is_empty());
            assert!(a.structure.fixture_texture_ids().is_empty());
            // Revisiting an exact matching source still requires explicit
            // new compute; the old terminal result cannot appear on show.
            a.tab = Tab::Ground;
            let _ = atelier_read_frame(&ctx, &mut a, &session, vec![], &mut time);
            a.tab = Tab::Structure;
            let _ = atelier_read_frame(&ctx, &mut a, &session, vec![], &mut time);
            assert!(a.ground.fixture_texture_ids().is_empty());
            assert!(a.structure.fixture_texture_ids().is_empty());
        }
        // The actual normal worker can be explicitly admitted again.
        let fresh_ground = atelier_compute_child(&ctx, &mut a, &session, &mut time, Tab::Ground);
        let fresh_structure = atelier_compute_child(&ctx, &mut a, &session, &mut time, Tab::Structure);
        assert_eq!((fresh_ground.len(), fresh_structure.len()), (5, 3));

        // A Changed result causes a fresh retry without the ordinary
        // queue(true) path. It must retire these same hidden children.
        a.tab = Tab::Regions;
        a.queue(false);
        let (send, receiver) = mpsc::channel();
        a.read = Some(Reading { generation: a.generation, receiver });
        a.queued = false;
        assert!(send.send(Err(ScientificSnapshotError::Changed)).is_ok());
        let out = atelier_read_frame(&ctx, &mut a, &session, vec![], &mut time);
        assert!(a.snapshot.is_none() && a.ready.is_none());
        assert!(a.ground.fixture_texture_ids().is_empty() && a.structure.fixture_texture_ids().is_empty());
        assert!(fresh_ground.iter().chain(&fresh_structure).all(|id| out.textures_delta.free.contains(id)));
        assert_eq!((session.edits(), session.color(), session.layers(), session.reference_picture()), before);
        eprintln!(
            "NATIVE SCIENTIFIC SOURCE RETIREMENT: EIGHT HIDDEN TEXTURES; BOTH OLD SUCCESS/DISCONNECT ORDERS; NO OVERLAP OR RESURRECTION"
        );
    }

    #[test]
    fn scientific_atelier_native_region_palette_labels_and_saves_match_alpha_basis() {
        use egui::{Event, Modifiers, PointerButton, RawInput, Shape};
        let session = CanvasSession::new(16, 16);
        let image = image::RgbaImage::from_raw(2, 1, [255u8, 255, 255, 49].repeat(2)).unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        session.set_reference_picture(png.into_inner());
        session.set_color(0.19, 0.27, 0.67);
        let before =
            (session.edits(), session.color(), session.layers(), session.current_brush(), session.reference_picture());
        let path = std::env::temp_dir().join(format!(
            "R87-region-provenance-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir(&path).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let path = Cleanup(path);
        let owner = menrva_core::Palettes::open(path.0.join("palettes.json").to_string_lossy().into_owned());
        let count = owner.list().len();
        let active = owner.default_palette();
        let mut a = Atelier::default();
        a.tab = Tab::Regions;
        a.source(ScientificSource::Reference(0));
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut time = 0.;
        let mut frame = |a: &mut Atelier, events| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400., 1800.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| assert!(!a.show(ui.ctx(), &session, Some(owner.as_ref()))),
            );
            out.textures_delta.clear();
            out
        };
        fn find(shape: &Shape, words: &str) -> Option<Pos2> {
            match shape {
                Shape::Text(t) if t.galley.text() == words => Some(t.pos + t.galley.size() / 2.),
                Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, words)),
                _ => None,
            }
        }
        fn contains(shape: &Shape, words: &str) -> bool {
            match shape {
                Shape::Text(t) => t.galley.text().contains(words),
                Shape::Vec(shapes) => shapes.iter().any(|s| contains(s, words)),
                _ => false,
            }
        }
        let visible = |out: &egui::FullOutput, words: &str| {
            out.shapes.iter().find_map(|s| find(&s.shape, words).filter(|p| s.clip_rect.contains(*p)))
        };
        let click = |a: &mut Atelier, at, run: &mut dyn FnMut(&mut Atelier, Vec<Event>) -> egui::FullOutput| {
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
            run(a, pointer(true));
            run(a, pointer(false));
            run(a, vec![])
        };
        let ready = |a: &mut Atelier, run: &mut dyn FnMut(&mut Atelier, Vec<Event>) -> egui::FullOutput| {
            for _ in 0..200 {
                let out = run(a, vec![]);
                if let Some(at) = visible(&out, tr("Prepare selected region palette")) {
                    return at;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("actual region analysis never settled")
        };
        let at = ready(&mut a, &mut frame);
        let out = click(&mut a, at, &mut frame);
        let (_, draft) = a.region_palette.as_ref().unwrap();
        assert_eq!(draft.alpha_policy(), AlphaPolicy::ExcludeTransparent);
        assert_eq!(draft.source_encoding(), Encoding::SrgbStraightRgba8);
        assert_eq!((draft.entries()[0].rgb, draft.entries()[0].weight), (0xffffff, 49));
        assert!(visible(&out, tr("Save composited RGB palette")).is_none());
        assert!(out.shapes.iter().any(|s| contains(&s.shape, tr("Straight sRGB snapshot."))));
        let at = visible(&out, tr("Save source RGB palette")).unwrap();
        click(&mut a, at, &mut frame);
        assert_eq!(owner.list().len(), count + 1);
        assert_eq!(owner.list()[count].colors[0], Some(0xffffff));
        let out = frame(&mut a, vec![]);
        let at = visible(&out, tr("Composite on a neutral sRGB backing")).expect("native alpha setting");
        let out = click(&mut a, at, &mut frame);
        assert!(a.config.neutral.is_some() && a.region_palette.is_none());
        assert!(visible(&out, tr("Save source RGB palette")).is_none());
        // Exact encoded neutral code used by the real setting owner. Do
        // not approximate it via a mouse-dragging distance in the test.
        a.config.neutral = Some(0);
        a.queue(false);
        let at = ready(&mut a, &mut frame);
        let out = click(&mut a, at, &mut frame);
        let (_, draft) = a.region_palette.as_ref().unwrap();
        assert_eq!(draft.alpha_policy(), AlphaPolicy::CompositeOnNeutral(0));
        assert_eq!((draft.entries()[0].rgb, draft.entries()[0].weight), (0x797979, 255));
        let atlas_rgb = menrva_core::munsell::chips()[draft.entries()[0].nearest].rgb;
        assert!(visible(&out, tr("Save source RGB palette")).is_none());
        assert!(visible(&out, tr("Save nearest Munsell palette")).is_none());
        assert!(out.shapes.iter().any(|s| contains(&s.shape, "#000000")));
        let at = visible(&out, tr("Save composited RGB palette")).expect("actual composite-specific RGB action");
        let out = click(&mut a, at, &mut frame);
        assert_eq!(owner.list().len(), count + 2);
        assert_eq!(owner.list()[count + 1].colors[0], Some(0x797979));
        assert!(owner.list()[count + 1].name.contains("#000000"));
        let at =
            visible(&out, tr("Save Munsell matches of composite")).expect("actual composite-specific atlas action");
        click(&mut a, at, &mut frame);
        assert_eq!(owner.list().len(), count + 3);
        assert_eq!(owner.list()[count + 2].colors[0], Some(atlas_rgb));
        assert_eq!(owner.default_palette(), active);
        assert_eq!(
            (session.edits(), session.color(), session.layers(), session.current_brush(), session.reference_picture()),
            before
        );
        eprintln!("NATIVE ATELIER REGION PALETTE SOURCE AND COMPOSITE ACTION PROVENANCE EXECUTED");
    }

    #[test]
    fn native_scientific_fixed_interval_presets_keep_exact_division_wrapping_focus_and_refresh() {
        use egui::{Event, Key, Modifiers, PointerButton, RawInput};
        for (n, fixed) in INTERVAL_PRESETS {
            let prior = equal_cuts(n);
            assert_eq!(prior.len(), fixed.len());
            assert!(prior.iter().zip(fixed).all(|(x, y)| x.to_bits() == y.to_bits()));
        }
        // The final 11-band preset must use division, not pre-rounded
        // reciprocal multiplication, which differs by one f32 code here.
        assert_eq!(INTERVAL_PRESETS[2].1[8].to_bits(), 0x3f51_745d);
        assert_eq!((9_f32 * (1_f32 / 11.)).to_bits(), 0x3f51_745e);

        let (old_ctx, new_ctx) = (Context::default(), Context::default());
        for ctx in [&old_ctx, &new_ctx] {
            crate::look::install_fonts_now(ctx);
            ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::new(1).unwrap());
            ctx.all_styles_mut(|s| s.animation_time = 0.);
        }
        let (mut old, mut new) = (Atelier::default(), Atelier::default());
        for a in [&mut old, &mut new] {
            a.queued = false;
            a.fresh = false;
            a.custom = ".17, .33, .81".into();
        }
        let draw = |ctx: &Context, a: &mut Atelier, owned: bool, time, width, events| {
            PRESET_WORK.with(|probe| probe.set(Some(PresetWork::default())));
            let output = ObservedFrame::take(ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 400.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    if owned {
                        a.settings_with_interval_presets::<false>(ui);
                    } else {
                        a.settings(ui);
                    }
                },
            ));
            let count = PRESET_WORK.with(|probe| probe.replace(None)).unwrap();
            (output, count)
        };
        let mut time = 0.;
        let mut pair = |old: &mut Atelier, new: &mut Atelier, width: f32, events: Vec<Event>| {
            time += 1. / 60.;
            let (a, wa) = draw(&old_ctx, old, true, time, width, events.clone());
            let (b, wb) = draw(&new_ctx, new, false, time, width, events);
            if time == 1. / 60. {
                a.initial_atlas();
                b.initial_atlas();
            }
            assert_eq!(a.textures_delta, b.textures_delta);
            assert_eq!(wa.controls, wb.controls);
            assert_eq!(
                a.shapes, b.shapes,
                "actual interval preset wrapping, focus, selection and custom settings paint"
            );
            assert_eq!(
                old.config.cuts.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                new.config.cuts.iter().map(|x| x.to_bits()).collect::<Vec<_>>()
            );
            assert_eq!(
                (old.generation, old.queued, old.fresh, old.config.neutral, &old.custom),
                (new.generation, new.queued, new.fresh, new.config.neutral, &new.custom)
            );
            assert_eq!(wa.vectors, 3);
            (wa, wb)
        };
        for width in [560., 180., 74., 560.] {
            for _ in 0..2 {
                let (_, work) = pair(&mut old, &mut new, width, vec![]);
                assert_eq!(work.vectors, 0);
                assert!(work.controls.iter().all(Option::is_some));
            }
        }
        let baseline = new.generation;
        let (mut former_vectors, mut current_vectors) = (0, 0);
        for _ in 0..120 {
            let (a, b) = pair(&mut old, &mut new, 560., vec![]);
            former_vectors += a.vectors;
            current_vectors += b.vectors;
        }
        assert_eq!((former_vectors, current_vectors), (360, 0));
        assert_eq!(new.generation, baseline);
        assert!(!new.queued && !new.fresh);
        let (_, work) = pair(&mut old, &mut new, 560., vec![]);
        let controls = work.controls.map(Option::unwrap);
        let focus = |slot: usize| {
            old_ctx.memory_mut(|m| m.request_focus(controls[slot].0));
            new_ctx.memory_mut(|m| m.request_focus(controls[slot].0));
        };
        let key = |key, pressed| {
            vec![Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE }]
        };
        // Re-select the initial (already active) five-band row. It still
        // queues the same configuration-only generation, not a fresh read.
        focus(1);
        pair(&mut old, &mut new, 560., vec![]);
        let (_, work) = pair(&mut old, &mut new, 560., key(Key::Space, true));
        assert_eq!(work.vectors, 1);
        assert_eq!(new.generation, baseline + 1);
        assert!(new.queued && !new.fresh);
        assert_eq!(new.config.cuts.as_slice(), INTERVAL_PRESETS[1].1);
        pair(&mut old, &mut new, 560., key(Key::Space, false));
        assert_eq!(new.generation, baseline + 1);
        assert_eq!(new_ctx.memory(|m| m.focused()), Some(controls[1].0));
        focus(2);
        pair(&mut old, &mut new, 560., vec![]);
        let (_, work) = pair(&mut old, &mut new, 560., key(Key::Enter, true));
        assert_eq!(work.vectors, 1);
        assert_eq!(new.generation, baseline + 2);
        assert_eq!(new.config.cuts.as_slice(), INTERVAL_PRESETS[2].1);
        pair(&mut old, &mut new, 560., key(Key::Enter, false));
        assert_eq!(new.generation, baseline + 2);
        assert_eq!(new_ctx.memory(|m| m.focused()), Some(controls[2].0));

        // Ordinary pointer activation follows the same stable native widget.
        let at = controls[0].1.center();
        let pointer = |pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        pair(&mut old, &mut new, 560., pointer(true));
        let (_, work) = pair(&mut old, &mut new, 560., pointer(false));
        assert_eq!(work.vectors, 1);
        assert_eq!(new.generation, baseline + 3);
        assert_eq!(new.config.cuts.as_slice(), INTERVAL_PRESETS[0].1);
        assert_eq!(new.custom, ".17, .33, .81");
        assert_eq!(custom_cuts(&new.custom).unwrap(), vec![0.17, 0.33, 0.81]);
        assert!(!new.fresh && new.queued);
        eprintln!("NATIVE SCIENTIFIC INTERVAL PRESET EXACT DIVISION FOCUS/ACTIVATION AND 360-TO-ZERO WARM VECTORS");
    }

    #[test]
    fn scientific_atelier_roi_uses_half_open_actual_proxy_pixels() {
        let rect = Rect::from_min_size(pos2(10., 20.), vec2(200., 100.));
        let r = RegionBox::between(rect, pos2(60., 45.), pos2(160., 95.), 400, 200);
        assert_eq!(r, RegionBox { x: 100, y: 50, w: 200, h: 100 });
        assert_eq!(r.drawn(rect, 400, 200), Rect::from_min_max(pos2(60., 45.), pos2(160., 95.)));
        assert_eq!(
            RegionBox::between(rect, pos2(-10., 0.), pos2(999., 999.), 400, 200),
            RegionBox { x: 0, y: 0, w: 400, h: 200 }
        );
        for invalid in ["0,0.2", "0.2,0.2", "0.8,0.1", "NaN", "1"] {
            assert!(custom_cuts(invalid).is_none());
        }
        assert_eq!(custom_cuts(""), Some(Vec::new()));
        assert_eq!(custom_cuts(".1,.3,.8"), Some(vec![0.1, 0.3, 0.8]));
        assert_eq!(gray(0.5), 188);
    }
    fn paired_band_images(work: &Work, expected_conversions: [usize; 2]) -> std::sync::Arc<ColorImage> {
        let outputs: [(egui::FullOutput, egui::TextureId, usize, Textures); 2] = std::array::from_fn(|i| {
            let ctx = Context::default();
            ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::new(1).unwrap());
            let mut textures = None;
            BAND_GRAY_ENCODINGS.with(|n| n.set(0));
            let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                textures = Some(if i == 0 {
                    Textures::of_with_band(ui.ctx(), work, band_texture_uncached)
                } else {
                    Textures::of(ui.ctx(), work)
                });
            });
            let textures = textures.unwrap();
            let id = textures.bands.as_ref().unwrap().id();
            (out, id, BAND_GRAY_ENCODINGS.with(std::cell::Cell::get), textures)
        });
        let [(mut old, old_id, former_count, _old_owner), (mut now, new_id, new_count, _new_owner)] = outputs;
        assert_eq!([former_count, new_count], expected_conversions);
        assert_eq!(old_id, new_id);
        // Every source/scaled/edge and band texture is exactly the former
        // native image delta, with the same order, alpha and filters.
        assert_eq!(old.textures_delta, now.textures_delta);
        let delta = &now.textures_delta.set[&new_id];
        assert_eq!(delta.len(), 1);
        assert_eq!(delta[0].options, TextureOptions::NEAREST);
        assert!(delta[0].is_whole());
        let egui::ImageData::Color(image) = &delta[0].image;
        let shared = std::sync::Arc::clone(image);
        old.textures_delta.clear();
        now.textures_delta.clear();
        shared
    }

    #[test]
    fn scientific_atelier_actual_band_texture_agrees_with_unrounded_report() {
        let session = CanvasSession::new(4, 4);
        let bytes = vec![128, 128, 128, 255, 129, 129, 129, 255, 128, 128, 128, 127, 129, 129, 129, 1, 199, 5, 229, 0];
        let image = image::RgbaImage::from_raw(5, 1, bytes.clone()).unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        session.set_reference_picture(png.into_inner());
        let snapshot = Arc::new(session.scientific_snapshot(ScientificSource::Reference(0)).unwrap());
        assert_eq!(snapshot.pixels.rgba, bytes);
        let cut = 0.2158605_f32;
        let config = Config { cuts: vec![cut], ..Config::default() };
        let data = compute(&snapshot, &config);
        let report = data.full.as_ref().unwrap();
        assert_eq!(report.levels[0].luminance[0], cut);
        assert_eq!(report.levels[0].luminance[2], cut);
        assert_eq!(report.band_indices, [0, 1, 0, 1, 255]);
        assert_eq!(report.bands.iter().map(|b| b.count).collect::<Vec<_>>(), [2, 2]);
        assert_eq!(report.bands.iter().map(|b| b.weight).collect::<Vec<_>>(), [382, 256]);
        let work = Work { snapshot: Arc::clone(&snapshot), data };
        let actual = paired_band_images(&work, [5, 2]);
        let low = gray(cut * 0.5);
        let high = gray((cut + 1.) * 0.5);
        let expected = [
            Color32::from_gray(low),
            Color32::from_gray(high),
            Color32::from_rgba_unmultiplied(low, low, low, 127),
            Color32::from_rgba_unmultiplied(high, high, high, 1),
            Color32::TRANSPARENT,
        ];
        assert_eq!(actual.size, [5, 1]);
        assert_eq!(
            actual.pixels.as_slice(),
            expected.as_slice(),
            "native band texture uses exact unrounded interval ID and original coverage"
        );

        // Explicit composite policy still uses actual analysis indices and
        // full resulting coverage. No RGB or alpha reinterpretation.
        let config = Config { neutral: Some(37), ..config };
        let data = compute(&snapshot, &config);
        let report = data.full.as_ref().unwrap();
        assert!(report.band_indices.iter().all(|&b| b < 2));
        assert!(report.levels[0].coverage.iter().all(|&a| a == 1.));
        let actual = paired_band_images(&Work { snapshot: Arc::clone(&snapshot), data }, [5, 2]);
        assert!(actual.pixels.iter().all(|c| c.a() == 255));
        let data = compute(&snapshot, &Config { cuts: vec![], ..config });
        assert!(data.full.as_ref().unwrap().band_indices.iter().all(|&b| b == 0));
        let actual = paired_band_images(&Work { snapshot, data }, [5, 1]);
        assert!(actual.pixels.iter().all(|c| *c == Color32::from_gray(gray(0.5))));
    }

    #[test]
    fn native_scientific_max_band_texture_encodes_each_midpoint_once_and_keeps_exact_alpha_and_fallback() {
        let session = CanvasSession::new(4, 4);
        let side = analysis::MAX_ROI_SIDE;
        assert_eq!(side, 512);
        let n = (side * side) as usize;
        let rgba = (0..n)
            .flat_map(|i| {
                let v = i as u8;
                let alpha = [255, 127, 1, 0, 64][(i / 256) % 5];
                [v, v, v, alpha]
            })
            .collect::<Vec<_>>();
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_raw(side, side, rgba.clone())
            .unwrap()
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        session.set_reference_picture(png.into_inner());
        let before =
            (session.edits(), session.color(), session.layers(), session.current_brush(), session.reference_picture());
        let snapshot = Arc::new(session.scientific_snapshot(ScientificSource::Reference(0)).unwrap());
        assert_eq!([snapshot.pixels.width, snapshot.pixels.height], [side; 2]);
        assert_eq!(snapshot.pixels.rgba, rgba);
        let mut cuts = equal_cuts(16);
        let cut = 0.2158605_f32;
        cuts[3] = cut;
        assert_eq!(cuts.len(), analysis::MAX_BAND_CUTS);
        let config = Config { cuts: cuts.clone(), ..Config::default() };
        let data = compute(&snapshot, &config);
        let work = Work { snapshot, data };
        let report = work.data.full.as_ref().unwrap();
        assert_eq!(report.bands.len(), 16);
        assert!(report.bands.iter().all(|band| band.count > 0));
        assert_eq!(report.levels[0].luminance[128].to_bits(), cut.to_bits());
        assert_eq!(report.band_indices[128], 3);
        assert_eq!(report.band_indices[129], 4);
        assert_eq!(report.band_indices[256 + 128], 3);
        assert_eq!(report.band_indices[512 + 129], 4);
        assert_eq!(report.band_indices[768 + 128], 255);
        assert_eq!(coverage(report.levels[0].coverage[256 + 128]), 127);
        assert_eq!(coverage(report.levels[0].coverage[512 + 129]), 1);
        assert_eq!(coverage(report.levels[0].coverage[768 + 128]), 0);
        for (i, band) in report.bands.iter().enumerate() {
            assert_eq!(band.lower.to_bits(), if i == 0 { 0.0_f32.to_bits() } else { cuts[i - 1].to_bits() });
            assert_eq!(band.upper.to_bits(), if i == cuts.len() { 1.0_f32.to_bits() } else { cuts[i].to_bits() });
        }
        let actual = paired_band_images(&work, [262_144, 16]);
        assert_eq!(actual.size, [side as usize; 2]);
        for (i, &texel) in actual.pixels.iter().enumerate() {
            let v =
                report.bands.get(usize::from(report.band_indices[i])).map_or(0, |b| gray((b.lower + b.upper) * 0.5));
            assert_eq!(texel, Color32::from_rgba_unmultiplied(v, v, v, rgba[i * 4 + 3]));
        }
        assert_eq!(
            (session.edits(), session.color(), session.layers(), session.current_brush(), session.reference_picture()),
            before
        );

        // Defensive fallbacks are internal fixture-only edits of a report
        // copy, not fabricated source pixels. A missing/foreign band ID
        // retains its actual coverage and encoded black fallback exactly.
        let opts = AnalysisOptions {
            roi: Region { x: 0, y: 0, width: 4, height: 1 },
            alpha: AlphaPolicy::ExcludeTransparent,
            bands: vec![cut],
        };
        let mut invalid = analysis::analyze(
            4,
            1,
            &[128, 128, 128, 127, 129, 129, 129, 255, 129, 129, 129, 1, 128, 128, 128, 255],
            Encoding::SrgbStraightRgba8,
            &opts,
        )
        .unwrap();
        invalid.band_indices[0] = 254;
        invalid.band_indices[1] = 255;
        invalid.band_indices.truncate(3);
        invalid.levels[0].coverage.truncate(3);
        let compare = |r: &Report, calls: [usize; 2]| {
            let level = r.levels.first().unwrap();
            let output: [(ObservedFrame, egui::TextureId, usize, TextureHandle); 2] = std::array::from_fn(|i| {
                let ctx = Context::default();
                ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::new(1).unwrap());
                let mut texture = None;
                BAND_GRAY_ENCODINGS.with(|n| n.set(0));
                let out = ObservedFrame::take(ctx.run_ui(egui::RawInput::default(), |ui| {
                    texture = Some(if i == 0 {
                        band_texture_uncached(ui.ctx(), level, r)
                    } else {
                        band_texture(ui.ctx(), level, r)
                    });
                }));
                out.initial_atlas();
                let texture = texture.unwrap();
                (out, texture.id(), BAND_GRAY_ENCODINGS.with(std::cell::Cell::get), texture)
            });
            let [(old, a, ac, _a), (now, b, bc, _b)] = output;
            assert_eq!([ac, bc], calls);
            assert_eq!(a, b);
            assert_eq!(old.textures_delta, now.textures_delta);
            let egui::ImageData::Color(image) = &now.textures_delta.set[&b][0].image;
            std::sync::Arc::clone(image)
        };
        let texels = compare(&invalid, [4, 2]);
        assert_eq!(
            texels.pixels,
            [
                Color32::from_rgba_unmultiplied(0, 0, 0, 127),
                Color32::BLACK,
                Color32::from_rgba_unmultiplied(
                    gray((cut + 1.) * 0.5),
                    gray((cut + 1.) * 0.5),
                    gray((cut + 1.) * 0.5),
                    1
                ),
                Color32::TRANSPARENT
            ]
        );
        assert_eq!(gray(0.), 0);
        let saved_bands = std::mem::take(&mut invalid.bands);
        let absent = compare(&invalid, [4, 0]);
        assert_eq!(
            absent.pixels,
            [
                Color32::from_rgba_unmultiplied(0, 0, 0, 127),
                Color32::BLACK,
                Color32::from_rgba_unmultiplied(0, 0, 0, 1),
                Color32::TRANSPARENT
            ]
        );
        invalid.bands = saved_bands;
        // This cannot be admitted by the actual analysis limit, but the
        // old defensive projection remains exact, rather than silently
        // excluding a forged above-bound report's otherwise present band.
        while invalid.bands.len() <= analysis::MAX_BAND_CUTS + 1 {
            invalid.bands.push(analysis::Band { lower: 0.2, upper: 0.8, count: 0, weight: 0 });
        }
        invalid.band_indices[0] = 16;
        let texels = compare(&invalid, [4, 4]);
        assert_eq!(texels.pixels[0], Color32::from_rgba_unmultiplied(gray(0.5), gray(0.5), gray(0.5), 127));
        eprintln!("NATIVE SCIENTIFIC MAX 512X512 TEXTURE EXACT ALPHA AND 16 SHARED BAND MIDPOINT ENCODINGS EXECUTED");
    }
    #[test]
    fn scientific_atelier_reference_tab_is_independent_and_reachable() {
        let session = CanvasSession::new(4, 4);
        let mut a = Atelier::default();
        a.tab = Tab::Reference;
        let ctx = Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(720., 480.))),
                ..Default::default()
            },
            |ui| {
                assert!(!a.show(ui.ctx(), &session, None));
            },
        );
        out.textures_delta.clear();
        assert!(!out.shapes.is_empty());
        assert!(a.read.is_none(), "reference receipt tab does not read canvas source");
    }
    #[test]
    fn scientific_atelier_curing_actual_tab_is_independent_of_artwork_owner() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let session = CanvasSession::new(64, 64);
        let before = session.info();
        let edits = session.edits();
        let layers = session.layers();
        let color = session.color();
        let profile = session.profile();
        let brush = session.current_brush();
        let mut a = Atelier::default();
        a.tab = Tab::Reference;
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut time = 0.;
        let mut frame = |a: &mut Atelier, events: Vec<Event>| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1360., 1000.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| assert!(!a.show(ui.ctx(), &session, None)),
            );
            out.textures_delta.clear();
            out
        };
        fn find(shape: &egui::Shape, words: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == words => Some(t.pos + t.galley.size() / 2.0),
                egui::Shape::Vec(v) => v.iter().find_map(|s| find(s, words)),
                _ => None,
            }
        }
        frame(&mut a, vec![]);
        let out = frame(&mut a, vec![]);
        let at = out.shapes.iter().find_map(|s| find(&s.shape, tr("Oil Curing"))).expect("actual Oil Curing tab");
        let pointer = |pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        frame(&mut a, pointer(true));
        frame(&mut a, pointer(false));
        let out = frame(&mut a, vec![]);
        assert_eq!(a.tab, Tab::Curing);
        assert!(out.shapes.iter().any(|s| find(&s.shape, tr("Oil Curing Studio")).is_some()));
        assert!(a.read.is_none() && a.snapshot.is_none(), "native curing tab requests no painting source");
        let after = session.info();
        assert_eq!(
            (after.revision, after.opacity, after.can_undo, after.can_redo),
            (before.revision, before.opacity, before.can_undo, before.can_redo)
        );
        assert_eq!(session.edits(), edits);
        assert_eq!(session.layers(), layers);
        assert_eq!(session.color(), color);
        assert_eq!(session.profile(), profile);
        assert_eq!(session.current_brush(), brush);
        assert_eq!(session.live_oil_preset(), None);
    }

    #[test]
    fn scientific_atelier_native_curing_proposal_has_one_owner_across_wet_material_tab() {
        use crate::oil_curing_panel::{FixtureAction, Sample, SettingProposal};
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let session = CanvasSession::new(64, 64);
        let before = session.info();
        let edits = session.edits();
        let layers = session.layers();
        let colour = session.color();
        let brush = session.current_brush();
        let mut studio = Atelier::default();
        studio.tab = Tab::Reference;
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1800., 3000.));
        let mut time = 0.;
        let mut frame = |a: &mut Atelier, events: Vec<Event>| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    assert!(!a.show(ui.ctx(), &session, None))
                });
            out.textures_delta.clear();
            out
        };
        fn find(shape: &egui::Shape, words: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == words => Some(t.pos + t.galley.size() / 2.),
                egui::Shape::Vec(v) => v.iter().find_map(|s| find(s, words)),
                _ => None,
            }
        }
        let visible = |out: &egui::FullOutput, words: &str| {
            out.shapes.iter().find_map(|s| find(&s.shape, words).filter(|p| s.clip_rect.contains(*p)))
        };
        let click = |a: &mut Atelier, at: Pos2, frame: &mut dyn FnMut(&mut Atelier, Vec<Event>) -> egui::FullOutput| {
            assert!(screen.contains(at), "tested native control must be inside the actual window");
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
            frame(a, pointer(true));
            frame(a, pointer(false));
            frame(a, vec![])
        };
        let tab =
            |a: &mut Atelier, target: Tab, frame: &mut dyn FnMut(&mut Atelier, Vec<Event>) -> egui::FullOutput| {
                let out = frame(a, vec![]);
                let at = visible(&out, target.name()).expect("actual tab label must be visible");
                let out = click(a, at, frame);
                assert_eq!(a.tab, target);
                out
            };
        let action = |a: &mut Atelier,
                      which: FixtureAction,
                      frame: &mut dyn FnMut(&mut Atelier, Vec<Event>) -> egui::FullOutput| {
            frame(a, vec![]);
            let at = a.curing.fixture_action_rect(which).expect("actual curing widget").center();
            click(a, at, frame);
        };
        let wet_has = |a: &mut Atelier,
                       p: Option<SettingProposal>,
                       frame: &mut dyn FnMut(&mut Atelier, Vec<Event>) -> egui::FullOutput| {
            let out = tab(a, Tab::WetMaterial, frame);
            let apply = tr("Apply model setting target to current material layer");
            assert_eq!(a.curing.prepared_proposal(), p);
            assert_eq!(
                visible(&out, apply).is_some(),
                p.is_some(),
                "real native apply action follows its current study owner"
            );
            if let Some(p) = p {
                assert!(
                    visible(&out, &p.material_target_label()).is_some(),
                    "explicit source A/B, model ticks, model hours and exact fixed fraction must be shown"
                );
            }
            tab(a, Tab::Curing, frame);
        };
        frame(&mut studio, vec![]);
        tab(&mut studio, Tab::Curing, &mut frame);
        for _ in 0..3 {
            action(&mut studio, FixtureAction::Day, &mut frame);
        }
        action(&mut studio, FixtureAction::Prepare(Sample::A), &mut frame);
        let first = studio.curing.prepared_proposal().expect("explicit native sample A proposal");
        assert_eq!(first.sample, Sample::A);
        assert_eq!(first.model_ticks(), 3 * 24 * u64::from(menrva_core::oil_curing::TICKS_PER_MODEL_HOUR));
        assert!(first.target_fixed_q16() > 0);
        wet_has(&mut studio, Some(first), &mut frame);

        action(&mut studio, FixtureAction::Target(Some(Sample::B)), &mut frame);
        action(&mut studio, FixtureAction::Day, &mut frame);
        wet_has(&mut studio, Some(first), &mut frame);
        action(&mut studio, FixtureAction::Reset(Sample::B), &mut frame);
        wet_has(&mut studio, Some(first), &mut frame);

        // Real atomic model rejection, without relying on whether a
        // particular widget clamps a deliberately malformed typed value.
        action(&mut studio, FixtureAction::Target(None), &mut frame);
        studio.curing.fixture_advance(menrva_core::oil_curing::MAX_ADVANCE_TICKS + 1);
        wet_has(&mut studio, Some(first), &mut frame);
        action(&mut studio, FixtureAction::Target(Some(Sample::A)), &mut frame);
        action(&mut studio, FixtureAction::Day, &mut frame);
        wet_has(&mut studio, None, &mut frame);

        action(&mut studio, FixtureAction::Prepare(Sample::A), &mut frame);
        let second = studio.curing.prepared_proposal().expect("new explicit sample target");
        assert_ne!(second, first);
        wet_has(&mut studio, Some(second), &mut frame);
        action(&mut studio, FixtureAction::Clear, &mut frame);
        wet_has(&mut studio, None, &mut frame);
        action(&mut studio, FixtureAction::Prepare(Sample::A), &mut frame);
        wet_has(&mut studio, Some(second), &mut frame);
        action(&mut studio, FixtureAction::Reset(Sample::A), &mut frame);
        wet_has(&mut studio, None, &mut frame);

        // Merely moving between studios never applies the sample or reads
        // actual painting pixels; no explicit material Apply was clicked.
        assert!(studio.read.is_none() && studio.snapshot.is_none());
        let after = session.info();
        assert_eq!(
            (after.revision, after.opacity, after.can_undo, after.can_redo),
            (before.revision, before.opacity, before.can_undo, before.can_redo)
        );
        assert_eq!(session.edits(), edits);
        assert_eq!(session.layers(), layers);
        assert_eq!(session.color(), colour);
        assert_eq!(session.current_brush(), brush);
        assert!(session.wet_material_settings().is_none());
    }

    #[test]
    fn scientific_atelier_film_tab_is_independent_of_native_canvas() {
        let session = CanvasSession::new(4, 4);
        let initial = session.edits();
        let mut a = Atelier::default();
        a.tab = Tab::Film;
        let ctx = Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920., 760.))),
                ..Default::default()
            },
            |ui| {
                assert!(!a.show(ui.ctx(), &session, None));
            },
        );
        out.textures_delta.clear();
        assert!(!out.shapes.is_empty());
        assert!(a.read.is_none(), "hypothetical film lab never requests artwork pixels");
        assert!(a.snapshot.is_none());
        assert_eq!(session.edits(), initial);
    }

    #[test]
    fn scientific_atelier_native_shrinkage_comparison_keeps_canvas_and_curing_proposal_independent() {
        use crate::oil_curing_panel::{FixtureAction, Sample};
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let session = CanvasSession::new(64, 64);
        let before = session.info();
        let edits = session.edits();
        let layers = session.layers();
        let colour = session.color();
        let brush = session.current_brush();
        let mut studio = Atelier::default();
        studio.tab = Tab::Reference;
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1800., 3000.));
        let mut time = 0.;
        let mut frame = |a: &mut Atelier, events: Vec<Event>| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    assert!(!a.show(ui.ctx(), &session, None))
                });
            out.textures_delta.clear();
            out
        };
        fn find(shape: &egui::Shape, words: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == words => Some(t.pos + t.galley.size() / 2.),
                egui::Shape::Vec(v) => v.iter().find_map(|s| find(s, words)),
                _ => None,
            }
        }
        let visible = |out: &egui::FullOutput, words: &str| {
            out.shapes.iter().find_map(|s| find(&s.shape, words).filter(|p| s.clip_rect.contains(*p)))
        };
        let click = |a: &mut Atelier, at: Pos2, frame: &mut dyn FnMut(&mut Atelier, Vec<Event>) -> egui::FullOutput| {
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
            frame(a, pointer(true));
            frame(a, pointer(false));
            frame(a, vec![])
        };
        let click_label =
            |a: &mut Atelier, words: &str, frame: &mut dyn FnMut(&mut Atelier, Vec<Event>) -> egui::FullOutput| {
                let out = frame(a, vec![]);
                let at = visible(&out, words).unwrap_or_else(|| panic!("actual study control not visible: {words}"));
                click(a, at, frame)
            };
        frame(&mut studio, vec![]);
        click_label(&mut studio, Tab::Curing.name(), &mut frame);
        assert_eq!(studio.tab, Tab::Curing);
        studio.curing.fixture_advance(24 * menrva_core::oil_curing::TICKS_PER_MODEL_HOUR);
        frame(&mut studio, vec![]);
        let at = studio.curing.fixture_action_rect(FixtureAction::Prepare(Sample::A)).unwrap().center();
        click(&mut studio, at, &mut frame);
        let proposal = studio.curing.prepared_proposal().expect("actual prepared A");
        click_label(&mut studio, Tab::Film.name(), &mut frame);
        assert_eq!(studio.tab, Tab::Film);
        let initial = studio.film.fixture_shrinkage_evidence();
        let out = click_label(&mut studio, tr("Shrinkage / restraint"), &mut frame);
        for name in [
            "Free film · no backing or frame",
            "Bonded pair · no frame",
            "Bonded pair · compliant frame",
            "Bonded pair · fixed reference",
        ] {
            assert!(visible(&out, tr(name)).is_some(), "actual same-film comparison row {name}");
        }
        assert_eq!(studio.film.fixture_shrinkage_evidence(), initial);
        click_label(&mut studio, tr("Match backing to film"), &mut frame);
        let modified = studio.film.fixture_shrinkage_evidence();
        assert_ne!(modified, initial);
        assert_eq!(modified.1.unwrap().bonded.film.force, 0.);
        click_label(&mut studio, Tab::Curing.name(), &mut frame);
        assert_eq!(studio.curing.prepared_proposal(), Some(proposal));
        click_label(&mut studio, Tab::Film.name(), &mut frame);
        assert_eq!(studio.film.fixture_shrinkage_evidence(), modified);
        click_label(&mut studio, tr("Reset shrinkage example"), &mut frame);
        assert_eq!(studio.film.fixture_shrinkage_evidence(), initial);
        assert_eq!(studio.curing.prepared_proposal(), Some(proposal));
        assert!(studio.read.is_none() && studio.snapshot.is_none(), "no artwork read in a detached comparison");
        let after = session.info();
        assert_eq!(
            (after.revision, after.can_undo, after.can_redo),
            (before.revision, before.can_undo, before.can_redo)
        );
        assert_eq!(session.edits(), edits);
        assert_eq!(session.layers(), layers);
        assert_eq!(session.color(), colour);
        assert_eq!(session.current_brush(), brush);
        assert!(session.wet_material_settings().is_none());
        assert!(session.wet_cure_settings().is_none());
        assert!(session.wet_cohort_receipt().is_none());
        assert!(session.wet_material_receipt().is_none());
    }

    #[test]
    fn scientific_atelier_backings_actual_tab_reads_reference_without_artwork_mutation() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let session = CanvasSession::new(64, 64);
        let image = image::RgbaImage::from_raw(3, 1, vec![128, 128, 128, 255, 99, 240, 72, 0, 255, 0, 0, 128]).unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        session.set_reference_picture(png.into_inner());
        let before = session.info();
        let edits = session.edits();
        let profile = session.profile();
        let mut a = Atelier::default();
        a.tab = Tab::Reference;
        a.source(ScientificSource::Reference(0));
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut time = 0.;
        let mut frame = |a: &mut Atelier, events: Vec<Event>| {
            time += 1. / 60.;
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 900.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    assert!(!a.show(ui.ctx(), &session, None));
                },
            );
            output.textures_delta.clear();
            output
        };
        fn find(shape: &egui::Shape, words: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == words => Some(t.pos + t.galley.size() / 2.0),
                egui::Shape::Vec(v) => v.iter().find_map(|s| find(s, words)),
                _ => None,
            }
        }
        frame(&mut a, vec![]);
        let out = frame(&mut a, vec![]);
        let at = out.shapes.iter().find_map(|s| find(&s.shape, tr("Backings"))).expect("actual native Backings tab");
        let pointer = |pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        frame(&mut a, pointer(true));
        frame(&mut a, pointer(false));
        assert_eq!(a.tab, Tab::Ground);
        let mut shown = false;
        for _ in 0..200 {
            let out = frame(&mut a, vec![]);
            if out.shapes.iter().any(|s| find(&s.shape, tr("Paired backing proof")).is_some()) {
                shown = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(shown, "native selected tab must open current real snapshot, not a synthetic exercise");
        assert_eq!(
            a.snapshot.as_ref().unwrap().stamp,
            session.scientific_stamp(ScientificSource::Reference(0)).unwrap()
        );
        let after = session.info();
        assert_eq!(
            (after.revision, after.opacity, after.can_undo, after.can_redo),
            (before.revision, before.opacity, before.can_undo, before.can_redo)
        );
        assert_eq!(session.edits(), edits);
        assert_eq!(session.profile(), profile);
    }
    #[test]
    fn scientific_atelier_paper_tooth_child_opens_by_actual_tab_without_artwork_snapshot() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let session = CanvasSession::new(64, 64);
        let before = session.info();
        let mut a = Atelier::default();
        a.tab = Tab::Reference;
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let frame = |a: &mut Atelier, events: Vec<Event>| {
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 900.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    assert!(!a.show(ui.ctx(), &session, None));
                },
            );
            output.textures_delta.clear();
            output
        };
        fn find(shape: &egui::Shape, words: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == words => Some(t.pos + t.galley.size() / 2.0),
                egui::Shape::Vec(v) => v.iter().find_map(|s| find(s, words)),
                _ => None,
            }
        }
        frame(&mut a, vec![]);
        let out = frame(&mut a, vec![]);
        let at =
            out.shapes.iter().find_map(|s| find(&s.shape, tr("Paper / Tooth"))).expect("native paper tab is drawn");
        let pointer = |pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        frame(&mut a, pointer(true));
        frame(&mut a, pointer(false));
        let out = frame(&mut a, vec![]);
        assert_eq!(a.tab, Tab::Paper);
        assert!(out.shapes.iter().any(|s| find(&s.shape, tr("Paper / Tooth Studio")).is_some()));
        assert!(
            a.read.is_none() && a.snapshot.is_none(),
            "independent paper study never requests an artwork pixel read"
        );
        let after = session.info();
        assert_eq!(
            (after.revision, after.opacity, after.can_undo, after.can_redo),
            (before.revision, before.opacity, before.can_undo, before.can_redo)
        );
    }
}
