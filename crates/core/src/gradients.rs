//! Gradient Map's gradient library, the same in every app: kept in a JSON file the app names
//! (`{"gradients": [{"name", "stops": [[position, 0xAARRGGBB], ...]}]}`), each change written at
//! once; with nothing kept yet it holds ours.

use std::borrow::Cow;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

use crate::storage::{self, Unread};
use crate::two_runs::merged_lists;

/// A gradient's colour stop: where along it (0..1) and its colour, 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct GradientStop {
    pub position: f32,
    pub rgb: u32,
}

/// A gradient to map by: its name and colour stops, in any order (two at least).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GradientInfo {
    pub name: String,
    pub stops: Vec<GradientStop>,
    /// 0 legacy encoded, 1 linear, 2 OKLab/sRGB, 3 OKLab/Display P3.
    #[uniffi(default = 0)]
    pub interpolation: u32,
}

/// ProCraft's own gradients.
fn ours() -> Vec<GradientInfo> {
    let g = |name: &str, stops: &[(f32, u32)]| GradientInfo {
        name: name.to_owned(),
        interpolation: 0,
        stops: stops.iter().map(|&(position, rgb)| GradientStop { position, rgb }).collect(),
    };
    vec![
        g("Ember", &[(0.0, 0x140A1E), (0.45, 0x9C2A1F), (0.8, 0xF29B38), (1.0, 0xFFF4D6)]),
        g("Glacier", &[(0.0, 0x0B1A33), (0.5, 0x3F7FB5), (1.0, 0xE8F6FF)]),
        g("Moss", &[(0.0, 0x101A0C), (0.5, 0x5C7A34), (1.0, 0xE9F0C8)]),
        g("Citrus", &[(0.0, 0x2B1640), (0.5, 0xE0466A), (1.0, 0xFFE15C)]),
        g("Graphite", &[(0.0, 0x000000), (1.0, 0xFFFFFF)]),
        g("Lagoon", &[(0.0, 0x06202A), (0.55, 0x1B9A8E), (1.0, 0xF4F1D0)]),
    ]
}

/// A new gradient: black to white, named "Gradient".
fn fresh() -> GradientInfo {
    let stops = vec![GradientStop { position: 0.0, rgb: 0x000000 }, GradientStop { position: 1.0, rgb: 0xFFFFFF }];
    GradientInfo { name: "Gradient".into(), stops, interpolation: 0 }
}

/// The colour gradient `g` has at `p` (0..1): its stops' colours mixed between them.
pub fn colour_at(g: &GradientInfo, p: f32) -> u32 {
    let mut stops = g.stops.clone();
    stops.sort_by(|a, b| a.position.total_cmp(&b.position));
    colour_at_sorted(&stops, g.interpolation, p)
}

/// A Rust-native, frame-local sampler for repeated positions on one exact gradient.
/// Carry the original stop order through stable sorting (including equal positions),
/// and never change or approximate the original stored RGB or interpolation mode.
pub struct GradientSampler<'a> {
    stops: Cow<'a, [GradientStop]>,
    interpolation: u32,
}

impl<'a> GradientSampler<'a> {
    pub fn new(gradient: &'a GradientInfo) -> Self {
        let stops = if gradient.stops.array_windows::<2>().all(|[a, b]| a.position.total_cmp(&b.position).is_le()) {
            Cow::Borrowed(gradient.stops.as_slice())
        } else {
            let mut ordered = gradient.stops.clone();
            ordered.sort_by(|a, b| a.position.total_cmp(&b.position));
            Cow::Owned(ordered)
        };
        Self { stops, interpolation: gradient.interpolation }
    }

    pub fn colour_at(&self, p: f32) -> u32 {
        colour_at_sorted(&self.stops, self.interpolation, p)
    }
}

fn colour_at_sorted(stops: &[GradientStop], interpolation: u32, p: f32) -> u32 {
    let Some(first) = stops.first() else { return 0 };
    if p <= first.position {
        return first.rgb;
    }
    for pair in stops.windows(2) {
        let &[a, b] = pair else { continue };
        if p <= b.position {
            let t = if b.position > a.position { (p - a.position) / (b.position - a.position) } else { 1.0 };
            if interpolation != 0 {
                let rgb = |v: u32| [16, 8, 0].map(|shift| ((v >> shift) & 255) as f32 / 255.);
                let mode = menrva_engine::tone::GradientInterpolation::from_code(interpolation);
                if mode != menrva_engine::tone::GradientInterpolation::Encoded {
                    let [r, g, b] = menrva_engine::tone::gradient_mix(rgb(a.rgb), rgb(b.rgb), t, mode)
                        .map(|v| (v.clamp(0., 1.) * 255.).round() as u32);
                    return (r << 16) | (g << 8) | b;
                }
            }
            let mix = |shift: u32| {
                let (ca, cb) = (((a.rgb >> shift) & 0xFF) as f32, ((b.rgb >> shift) & 0xFF) as f32);
                ((ca + (cb - ca) * t) as i32).clamp(0, 255) as u32
            };
            return (mix(16) << 16) | (mix(8) << 8) | mix(0);
        }
    }
    stops.last().map_or(0, |s| s.rgb)
}

/// Bounded common encoded preview samples, for real mobile gradient panels.
/// The 257 samples are at k/256 (inclusive endpoints and true midpoint).
/// No calibrated display claim, gamut substitution, or art/document change.
/// Nonlegacy P3 values remain encoded P3; the native frontend displays with
/// the matching declared color space. Legacy mode can keep its old UI strip.
/// Unknown/invalid input has no plausible fallback row.
#[uniffi::export]
pub fn gradient_preview_row(gradient: GradientInfo) -> Option<Vec<u32>> {
    if !(2..=4096).contains(&gradient.stops.len())
        || gradient.interpolation > 3
        || gradient
            .stops
            .iter()
            .any(|s| !s.position.is_finite() || !(0.0..=1.0).contains(&s.position) || s.rgb > 0xFF_FFFF)
    {
        return None;
    }
    let mut stops = gradient.stops;
    stops.sort_by(|a, b| a.position.total_cmp(&b.position));
    Some((0..=256).map(|i| colour_at_sorted(&stops, gradient.interpolation, i as f32 / 256.)).collect())
}

fn read(text: &str) -> Option<Vec<GradientInfo>> {
    let root: serde_json::Value = serde_json::from_str(text).ok()?;
    let list: Vec<GradientInfo> = root
        .get("gradients")?
        .as_array()?
        .iter()
        .filter_map(|g| {
            let name = g.get("name")?.as_str()?.to_owned();
            let stops = g
                .get("stops")?
                .as_array()?
                .iter()
                .filter_map(|s| {
                    let position = s.get(0)?.as_f64()? as f32;
                    let colour = s.get(1)?.as_i64()?;
                    Some(GradientStop { position: position.clamp(0.0, 1.0), rgb: (colour & 0xFF_FFFF) as u32 })
                })
                .collect::<Vec<_>>();
            let interpolation = g
                .get("interpolation")
                .and_then(|v| v.as_u64())
                .and_then(|v| u32::try_from(v).ok())
                .map_or(0, |v| menrva_engine::tone::GradientInterpolation::from_code(v).code());
            (stops.len() >= 2).then_some(GradientInfo { name, stops, interpolation })
        })
        .collect();
    (!list.is_empty()).then_some(list)
}

/// The gradients kept in `file`, or why they can't be had.
fn read_file(file: &std::path::Path) -> Result<Vec<GradientInfo>, Unread> {
    read(&storage::read_text(file)?).ok_or(Unread::Damaged)
}

fn write(list: &[GradientInfo]) -> String {
    let gradients: Vec<serde_json::Value> = list
        .iter()
        .map(|g| {
            let stops: Vec<serde_json::Value> =
                g.stops.iter().map(|s| serde_json::json!([s.position, i64::from(s.rgb) | 0xFF00_0000])).collect();
            if g.interpolation == 0 {
                serde_json::json!({ "name": g.name, "stops": stops })
            } else {
                serde_json::json!({"name":g.name,"stops":stops,"interpolation":g.interpolation})
            }
        })
        .collect();
    serde_json::json!({ "gradients": gradients }).to_string()
}

/// The gradient library.
#[derive(uniffi::Object)]
pub struct Gradients {
    library: Arc<Library>,
}

/// A frame's exact native library revision. Private fields prevent a
/// caller from substituting a different library or revision after rendering.
pub struct GradientEditSnapshot {
    owner: Arc<Library>,
    generation: u64,
    entries: Vec<GradientInfo>,
}

impl GradientEditSnapshot {
    pub fn entries(&self) -> &[GradientInfo] {
        &self.entries
    }

    /// Open a draft for the stop actually displayed by this snapshot.
    pub fn stop_colour_edit(&self, index: u32, stop: u32) -> Option<GradientStopColourEdit> {
        if self.generation == u64::MAX {
            return None;
        }
        let gradient = self.entries.get(index as usize)?;
        let expected = *gradient.stops.get(stop as usize)?;
        if !(0.0..=1.0).contains(&expected.position) || expected.rgb > 0xFF_FFFF || gradient.interpolation > 3 {
            return None;
        }
        Some(GradientStopColourEdit {
            owner: self.owner.clone(),
            generation: self.generation,
            index,
            stop,
            interpolation: gradient.interpolation,
            expected,
        })
    }
}

/// A Rust-native live stop edit, bound to the originating library revision,
/// opening interpolation, exact stop position and expected raw RGB. The
/// checked setter advances it only on an accepted edit.
pub struct GradientStopColourEdit {
    owner: Arc<Library>,
    generation: u64,
    index: u32,
    stop: u32,
    interpolation: u32,
    expected: GradientStop,
}

impl GradientStopColourEdit {
    pub fn index(&self) -> u32 {
        self.index
    }
    pub fn stop(&self) -> u32 {
        self.stop
    }
    pub fn interpolation(&self) -> u32 {
        self.interpolation
    }
    pub fn expected(&self) -> GradientStop {
        self.expected
    }

    fn matches(&self, owner: &Arc<Library>, list: &LibraryList) -> bool {
        Arc::ptr_eq(&self.owner, owner)
            && self.generation != u64::MAX
            && list.generation == self.generation
            && list.entries.get(self.index as usize).is_some_and(|gradient| {
                gradient.interpolation == self.interpolation
                    && gradient.stops.get(self.stop as usize).is_some_and(|s| {
                        s.position.to_bits() == self.expected.position.to_bits() && s.rgb == self.expected.rgb
                    })
            })
    }
}

/// Generation is guarded by the same mutex as the actual list. Never
/// recycle it, even if a duplicate/delete or mode toggling restores the
/// same values. Ordinary edits still work at exhaustion; new tickets refuse.
struct LibraryList {
    entries: Vec<GradientInfo>,
    generation: u64,
}
impl LibraryList {
    fn changed(&mut self) {
        self.generation = self.generation.saturating_add(1);
    }
}

const EMPTY_GRADIENT_MERGE: &str = "concurrent gradient deletions leave no gradient"; // i18n: literal — private I/O diagnosis

/// The gradients and the file they are kept in.
struct Library {
    file: Option<PathBuf>,
    list: Mutex<LibraryList>,
    /// What was kept as the file was last read or written: another run of the app (two windows on a
    /// computer) may have changed it since ([`merged_lists`]).
    held: Mutex<Vec<GradientInfo>>,
    /// A refused durable write leaves the live edit pending; asking for
    /// this status never mistakes an in-memory edit for publication.
    write_failure: Mutex<Option<String>>,
    /// A stop moved since the file was written last, and a thread is at work writing it out.
    moved: AtomicBool,
    keeping: AtomicBool,
}

#[uniffi::export]
impl Gradients {
    /// The gradients kept at `path` (or ours, when none are kept there yet).
    #[uniffi::constructor]
    pub fn open(path: String) -> Arc<Gradients> {
        let file = PathBuf::from(path);
        let mut kept = storage::read_soon(|| read_file(&file));
        if kept.as_ref().is_err_and(|why| *why == Unread::Damaged)
            && let Ok(lock) = gradient_writer_lock(&file)
        {
            // Another library may have repaired it while we waited.
            // Set aside only the actually re-observed damaged source.
            kept = storage::read_soon(|| read_file(&file));
            if kept.as_ref().is_err_and(|why| *why == Unread::Damaged) {
                if let Err(e) = lock.verify().and_then(|()| keep_damaged_gradient(&file)) {
                    log::warn!("keeping unreadable gradients: {e}");
                }
            }
        }
        let kept = kept.unwrap_or_else(|_| ours());
        Arc::new(Gradients { library: Library::holding(Some(file), kept) })
    }

    pub fn list(&self) -> Vec<GradientInfo> {
        self.kept().entries.clone()
    }

    /// The latest refused durable write, if still unresolved. A live
    /// gradient edit may already be displayed even when this is set.
    pub fn save_failure(&self) -> Option<String> {
        self.library.write_failure.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// A localized failure notice for the gradient panel. Raw diagnostic
    /// details remain accessible through save_failure; the specific empty
    /// merge conflict has its own actionable message.
    pub fn save_notice(&self) -> Option<String> {
        self.save_failure().map(|reason| {
            if reason == EMPTY_GRADIENT_MERGE {
                crate::tr("Gradient deletions conflict. Add a gradient to save.").to_owned()
            } else {
                crate::tr("Gradient changes are not saved.").to_owned()
            }
        })
    }

    /// Hosts can observe just the actual background stop-drag write, rather
    /// than continually polling a settled library.
    pub fn save_in_progress(&self) -> bool {
        self.library.keeping.load(SeqCst) || self.library.moved.load(SeqCst)
    }

    /// Retry the actual latest local state, merging with the most recently
    /// published library. True means this write completed (or is in memory).
    pub fn retry_save(&self) -> bool {
        self.library.write_out().is_ok()
    }

    /// The colour gradient `index` has at `p` (0..1), 0xRRGGBB.
    pub fn colour_at(&self, index: u32, p: f32) -> u32 {
        self.kept().entries.get(index as usize).map_or(0, |g| colour_at(g, p))
    }

    /// A new gradient, black to white, just after `after`; returns where it went.
    pub fn add_after(&self, after: u32) -> u32 {
        let mut at = 0;
        self.change(|list| {
            at = (after as usize).saturating_add(1).min(list.len());
            list.insert(at, fresh());
        });
        at as u32
    }

    /// A new gradient, black to white, at the start of the library (where the phone's Add puts
    /// it); returns where it went, 0.
    pub fn add_first(&self) -> u32 {
        self.change(|list| list.insert(0, fresh()));
        0
    }

    /// A copy of gradient `index` just after it; returns where it went.
    pub fn duplicate(&self, index: u32) -> u32 {
        self.change(|list| {
            if let Some(g) = list.get(index as usize).cloned() {
                list.insert(index as usize + 1, g);
            }
        });
        index + 1
    }

    /// Takes gradient `index` out (the library keeps one).
    pub fn delete(&self, index: u32) {
        self.change(|list| {
            if list.len() > 1 && (index as usize) < list.len() {
                list.remove(index as usize);
            }
        });
    }

    /// Renames it (a blank name is ignored).
    pub fn rename(&self, index: u32, name: String) {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        self.change(|list| {
            if let Some(g) = list.get_mut(index as usize) {
                g.name = name;
            }
        });
    }

    /// Change only this gradient's interpolation; following preview,
    /// inserted stops and map use its saved choice. Unknown codes are ignored.
    pub fn set_interpolation(&self, index: u32, interpolation: u32) {
        if interpolation > 3 {
            return;
        }
        self.change(|list| {
            if let Some(g) = list.get_mut(index as usize) {
                g.interpolation = interpolation;
            }
        });
    }

    /// A stop at `position` (0..1), coloured as the gradient was there; returns its index.
    pub fn add_stop(&self, index: u32, position: f32) -> u32 {
        let mut at = 0;
        self.change(|list| {
            if let Some(g) = list.get_mut(index as usize) {
                let position = position.clamp(0.0, 1.0);
                let rgb = colour_at(g, position);
                g.stops.push(GradientStop { position, rgb });
                at = g.stops.len() - 1;
            }
        });
        at as u32
    }

    pub fn move_stop(&self, index: u32, stop: u32, position: f32) {
        let mut kept = self.kept();
        if let Some(s) = kept.entries.get_mut(index as usize).and_then(|g| g.stops.get_mut(stop as usize)) {
            s.position = position.clamp(0.0, 1.0);
            kept.changed();
        }
        drop(kept);
        self.library.keep_soon();
    }

    pub fn set_stop_colour(&self, index: u32, stop: u32, rgb: u32) {
        self.change(|list| {
            if let Some(s) = list.get_mut(index as usize).and_then(|g| g.stops.get_mut(stop as usize)) {
                s.rgb = rgb & 0xFF_FFFF;
            }
        });
    }

    /// Takes a stop out (a gradient keeps two).
    pub fn delete_stop(&self, index: u32, stop: u32) {
        self.change(|list| {
            if let Some(g) = list.get_mut(index as usize)
                && g.stops.len() > 2
                && (stop as usize) < g.stops.len()
            {
                g.stops.remove(stop as usize);
            }
        });
    }
}

impl Gradients {
    /// Exact value snapshot and revision taken together under the list mutex.
    /// No file I/O or additional copy beyond a normal list call.
    pub fn edit_snapshot(&self) -> GradientEditSnapshot {
        let kept = self.kept();
        GradientEditSnapshot { owner: self.library.clone(), generation: kept.generation, entries: kept.entries.clone() }
    }

    /// Close an obsolete popup before using its opening color-space basis.
    pub fn stop_colour_edit_current(&self, edit: &GradientStopColourEdit) -> bool {
        edit.matches(&self.library, &self.kept())
    }

    /// Compare the exact opening owner and expected live coordinate, then
    /// update the stop and advance its ticket under one list mutex. Refused
    /// or same-RGB attempts neither publish nor redraw a different stop.
    /// True admits the live edit, not its disk write. A refused durable
    /// write remains pending via save_failure and retry_save.
    pub fn set_stop_colour_checked(&self, edit: &mut GradientStopColourEdit, rgb: u32) -> bool {
        let mut kept = self.kept();
        if !edit.matches(&self.library, &kept) || rgb > 0xFF_FFFF {
            return false;
        }
        if edit.expected.rgb == rgb {
            return true;
        }
        let Some(stop) =
            kept.entries.get_mut(edit.index as usize).and_then(|gradient| gradient.stops.get_mut(edit.stop as usize))
        else {
            return false;
        };
        stop.rgb = rgb;
        kept.changed();
        edit.expected.rgb = rgb;
        edit.generation = kept.generation;
        drop(kept);
        let _ = self.library.write_out();
        true
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, LibraryList> {
        self.library.list()
    }

    /// Changes the library and writes it out at once.
    fn change(&self, f: impl FnOnce(&mut Vec<GradientInfo>)) {
        let mut kept = self.kept();
        f(&mut kept.entries);
        kept.changed();
        drop(kept);
        let _ = self.library.write_out();
    }

    /// The gradient's stops as Gradient Map takes them: sorted, (position, r, g, b) each, 0..1.
    pub(crate) fn map_stops(g: &GradientInfo) -> Vec<f32> {
        let mut stops = g.stops.clone();
        stops.sort_by(|a, b| a.position.total_cmp(&b.position));
        stops
            .iter()
            .flat_map(|s| {
                let ch = |shift: u32| ((s.rgb >> shift) & 0xFF) as f32 / 255.0;
                [s.position, ch(16), ch(8), ch(0)]
            })
            .collect()
    }
}

impl Library {
    fn holding(file: Option<PathBuf>, list: Vec<GradientInfo>) -> Arc<Library> {
        let held = Mutex::new(list.clone());
        Arc::new(Library {
            file,
            held,
            list: Mutex::new(LibraryList { entries: list, generation: 0 }),
            write_failure: Mutex::default(),
            moved: false.into(),
            keeping: false.into(),
        })
    }

    fn list(&self) -> std::sync::MutexGuard<'_, LibraryList> {
        self.list.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Writes the library out on a thread of its own, the last of the moves made meanwhile with it: a stop
    /// being dragged moves with every touch, and putting each on the disk would hold the drag up.
    fn keep_soon(self: &Arc<Self>) {
        self.moved.store(true, SeqCst);
        if self.keeping.swap(true, SeqCst) {
            return;
        }
        let library = Arc::clone(self);
        let started = std::thread::Builder::new().name("gradients".into()).spawn(move || {
            loop {
                while library.moved.swap(false, SeqCst) {
                    let _ = library.write_out();
                }
                library.keeping.store(false, SeqCst);
                // (one moved since the last look found this thread still at work)
                if !library.moved.load(SeqCst) || library.keeping.swap(true, SeqCst) {
                    return;
                }
            }
        });
        if started.is_err() {
            self.keeping.store(false, SeqCst);
            let _ = self.write_out();
        }
    }

    fn write_out(&self) -> io::Result<()> {
        let Some(file) = &self.file else { return Ok(()) };
        // Keep the original same-instance serialization. Distinct instances
        // (including cooperating processes) also share this persistent
        // per-store lock during read, merge, flush and publication.
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let result = (|| {
            let lock = gradient_writer_lock(file)?;
            let list = self.list().entries.clone();
            // with what another run changed there; not while the file can't be read just now
            let all = match storage::read_soon(|| read_file(file)) {
                Ok(theirs) => merged_lists(&held, &list, &theirs),
                Err(Unread::NotNow) => return Err(io::Error::other("gradient library is unavailable")), // i18n: literal — private I/O diagnosis
                Err(why) => {
                    if why == Unread::Damaged {
                        lock.verify()?;
                        keep_damaged_gradient(file)?;
                    }
                    list.clone()
                }
            };
            // Each instance protects its last local gradient, but opposing
            // deletions can remove both during the cross-instance merge.
            // The reader cannot admit an empty library. Keep the previous
            // bytes and local pending edit, rather than inventing a row.
            if all.is_empty() {
                return Err(io::Error::other(EMPTY_GRADIENT_MERGE));
            }
            write_gradient_file(file, &lock, write(&all))?;
            // This is our own last successfully published local list, not
            // an unacknowledged draft and not someone else's merged view.
            *held = list;
            Ok(())
        })();
        *self.write_failure.lock().unwrap_or_else(|e| e.into_inner()) = result.as_ref().err().map(ToString::to_string);
        if let Err(e) = &result {
            log::warn!("keeping the gradients: {e}");
        }
        result
    }
}

fn keep_damaged_gradient(file: &Path) -> io::Result<()> {
    if storage::holds_something(file) && storage::set_unreadable_aside(file).is_none() {
        return Err(io::Error::other("damaged gradient library could not be preserved")); // i18n: literal — private I/O diagnosis
    }
    Ok(())
}

struct GradientWriterLock {
    _file: std::fs::File,
    owner: storage::OwnedPath,
}

impl GradientWriterLock {
    fn verify(&self) -> io::Result<()> {
        self.owner.verify()
    }
}

fn gradient_lock_path(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_os_string();
    name.push(".lock");
    name.into()
}

/// Lock the stable sibling name rather than the replaced JSON inode, using
/// the same native file locking primitives as the palette library. Keep the
/// sibling permanently; removing it would split future lock owners.
fn gradient_writer_lock(file: &Path) -> io::Result<GradientWriterLock> {
    use std::fs::{File, TryLockError};
    use std::time::{Duration, Instant};
    if let Some(dir) = file.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(storage::noted)?;
    }
    let path = gradient_lock_path(file);
    #[cfg(unix)]
    let lock = {
        use rustix::fs::{Mode, OFlags, open};
        File::from(
            open(
                &path,
                OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            )
            .map_err(|e| storage::noted(e.into()))?,
        )
    };
    #[cfg(windows)]
    let lock = {
        use std::os::windows::fs::OpenOptionsExt as _;
        File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(3)
            .custom_flags(0x0020_0000)
            .open(&path)
            .map_err(storage::noted)?
    };
    #[cfg(any(unix, windows))]
    {
        let meta = lock.metadata()?;
        if !meta.is_file() || meta.len() != 0 {
            return Err(io::Error::other("gradient library lock is not an empty regular file")); // i18n: literal — private I/O diagnosis
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt as _;
            if meta.file_attributes() & 0x400 != 0 {
                return Err(io::Error::other("gradient library lock is a reparse point")); // i18n: literal — private I/O diagnosis
            }
        }
        // A normal overlapping save waits for the exact merge owner, not
        // just its flush. Bound prolonged contention; no endless UI stall
        // on another hung process. The local edit remains retryable.
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(TryLockError::WouldBlock) if Instant::now() < until => {
                    #[cfg(test)]
                    gradient_write_hooks::waiting();
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) => return Err(io::Error::other(e)),
            }
        }
        if lock.metadata()?.len() != 0 {
            return Err(io::Error::other("gradient library lock changed while waiting")); // i18n: literal — private I/O diagnosis
        }
        let owner = storage::OwnedPath::from_open_file(&path, &lock)?;
        owner.verify()?;
        Ok(GradientWriterLock { _file: lock, owner })
    }
    #[cfg(not(any(unix, windows)))]
    Err(io::Error::new(io::ErrorKind::Unsupported, "gradient library locking unavailable")) // i18n: literal — private I/O diagnosis
}

fn write_gradient_file(file: &Path, lock: &GradientWriterLock, text: String) -> io::Result<()> {
    let mut reservation = None;
    for _ in 0..32 {
        let mut name = file.as_os_str().to_os_string();
        name.push(format!(".{}.tmp", crate::gallery::fresh_name()));
        let tmp = PathBuf::from(name);
        // The existing byte writer reserves a new leaf, strictly flushes
        // the held file and returns its exact owner, never a shared path.
        match storage::write_new_export_bytes(&tmp, text.as_bytes()) {
            Ok(payload) => {
                reservation = Some((tmp, payload));
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    let (tmp, payload) = reservation.ok_or_else(|| io::Error::other("gradient temporary reservation unavailable"))?; // i18n: literal — private I/O diagnosis
    #[cfg(test)]
    gradient_write_hooks::flushed(&tmp);
    let result = lock
        .verify()
        .and_then(|()| payload.verify())
        .and_then(|()| std::fs::rename(&tmp, file).map_err(storage::noted));
    if result.is_err() {
        if let Err(e) = payload.discard() {
            log::warn!("leaving changed gradient temporary alone: {e}");
        }
    }
    result
}

#[cfg(test)]
mod gradient_write_hooks {
    use std::cell::Cell;
    use std::path::Path;
    type Flushed = Box<dyn FnOnce(&Path)>;
    type Waiting = Box<dyn FnOnce()>;
    std::thread_local! {
        pub(super) static FLUSHED: Cell<Option<Flushed>> = const { Cell::new(None) };
        pub(super) static WAITING: Cell<Option<Waiting>> = const { Cell::new(None) };
    }
    pub(super) fn flushed(path: &Path) {
        if let Some(callback) = FLUSHED.with(Cell::take) {
            callback(path);
        }
    }
    pub(super) fn waiting() {
        if let Some(callback) = WAITING.with(Cell::take) {
            callback();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_reads_what_the_app_wrote_before() {
        let android = r#"{"gradients":[{"name":"Mine","stops":[[0,4278190080],[0.5,4294901760],[1,4294967295]]},{"name":"Short","stops":[[0,4278190080]]}]}"#;
        let list = read(android).expect("read");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].stops[1].rgb, 0xFF0000);
        assert_eq!(read(&write(&list)), Some(list));
        assert_eq!(read("{}"), None);
    }

    /// Two windows open at once: what each does to the gradients is kept, whichever writes last. A file
    /// that can't be read is set aside, not written over.
    #[test]
    fn gradients_changed_in_two_windows_are_all_kept() {
        let dir = std::env::temp_dir().join(format!("procraft-gradients-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("gradients.json");
        let open = || Gradients::open(file.to_string_lossy().into_owned());
        let names = || open().list().into_iter().map(|g| g.name).collect::<Vec<_>>();
        let (one, two) = (open(), open());
        one.rename(1, "First's".into());
        two.delete(0);
        assert_eq!(names(), ["First's", "Moss", "Citrus", "Graphite", "Lagoon"]);
        // a stop dragged: the last of its moves is what is kept, once the thread writing them is done
        for x in 1..9 {
            one.move_stop(1, 1, x as f32 / 10.0);
        }
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while (one.library.moved.load(SeqCst) || one.library.keeping.load(SeqCst)) && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        two.rename(4, "Second's".into());
        assert_eq!(names(), ["First's", "Moss", "Citrus", "Graphite", "Second's"]);
        let moved = open().list()[0].stops[1].position;
        assert!((moved - 0.8).abs() < 1e-6, "{moved}");

        // on the disk before it takes the last one's place
        storage::FLUSHED.with_borrow_mut(Vec::clear);
        two.rename(4, "Second's".into());
        assert!(
            storage::FLUSHED.with_borrow(|files| files.iter().any(|p| {
                p.parent() == file.parent()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("gradients.json.") && n.ends_with(".tmp"))
                    && !p.exists()
            })),
            "exact new stage not flushed"
        ); // i18n: literal — native fixture diagnostic

        let cut: &[u8] = b"{\"gradients\":[{\"name\":\"Mi";
        std::fs::write(&file, cut).unwrap();
        open().add_first();
        assert_eq!(std::fs::read(dir.join("gradients.json.unreadable")).unwrap(), cut);
        assert_eq!(names().len(), ours().len() + 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn independently_opened_gradient_writers_merge_after_prior_flush_without_touching_sibling() {
        use std::sync::mpsc;
        use std::time::Duration;
        let dir = std::env::temp_dir().join(format!("menrva-gradient-serialized-{}", crate::gallery::fresh_name()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("gradients.json");
        let sibling = file.with_extension("tmp");
        let sentinel = b"unrelated pre-existing gradient sibling";
        std::fs::write(&sibling, sentinel).unwrap();
        std::fs::write(&file, write(&ours())).unwrap();
        let before = std::fs::read(&file).unwrap();
        let open = || Gradients::open(file.to_string_lossy().into_owned());
        let a = open();
        let b = open();
        assert!(!Arc::ptr_eq(&a.library, &b.library));
        let (flushed, at_flush) = mpsc::channel();
        let (resume, resumed) = mpsc::channel();
        let worker_a = {
            let a = a.clone();
            std::thread::spawn(move || {
                gradient_write_hooks::FLUSHED.with(|hook| {
                    hook.set(Some(Box::new(move |path| {
                        flushed.send(path.to_path_buf()).unwrap();
                        resumed.recv_timeout(Duration::from_secs(12)).unwrap();
                    })))
                });
                a.rename(1, "First independent edit".into()); // i18n: literal — native fixture title
                assert_eq!(a.save_failure(), None);
            })
        };
        let stage = at_flush.recv_timeout(Duration::from_secs(12)).unwrap();
        assert_ne!(stage, sibling);
        assert_eq!(read_file(&stage).unwrap()[1].name, "First independent edit"); // i18n: literal — native fixture title
        // Writer A has flushed its own named bytes but has not published.
        assert_eq!(std::fs::read(&file).unwrap(), before);
        let (waiting, waited) = mpsc::channel();
        let (done, completed) = mpsc::channel();
        let worker_b = {
            let b = b.clone();
            std::thread::spawn(move || {
                gradient_write_hooks::WAITING.with(|hook| hook.set(Some(Box::new(move || waiting.send(()).unwrap()))));
                b.rename(4, "Second independent edit".into()); // i18n: literal — native fixture title
                done.send(b.save_failure()).unwrap();
            })
        };
        // Actual B reached the OS lock while A owns the complete
        // read→merge→flush→replace transaction, not just an in-memory mutex.
        waited.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(matches!(completed.try_recv(), Err(mpsc::TryRecvError::Empty)));
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert_eq!(std::fs::read(&sibling).unwrap(), sentinel);
        resume.send(()).unwrap();
        worker_a.join().unwrap();
        assert_eq!(completed.recv_timeout(Duration::from_secs(12)).unwrap(), None);
        worker_b.join().unwrap();
        let mut expected = ours();
        expected[1].name = "First independent edit".into(); // i18n: literal — native fixture title
        expected[4].name = "Second independent edit".into(); // i18n: literal — native fixture title
        assert_eq!(open().list(), expected);
        assert_eq!(std::fs::read(&sibling).unwrap(), sentinel);
        assert!(!stage.exists());
        assert_eq!(std::fs::read(gradient_lock_path(&file)).unwrap(), b"");
        // Both writers' own held list stays local, so subsequent merges
        // must also preserve the other independently published edit.
        a.rename(2, "Third independent edit".into()); // i18n: literal — native fixture title
        expected[2].name = "Third independent edit".into(); // i18n: literal — native fixture title
        assert_eq!(open().list(), expected);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn gradient_late_flush_failure_keeps_local_edit_pending_and_preserves_original_until_retry() {
        let _one = storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        storage::simulated::fresh();
        let dir = std::env::temp_dir().join(format!("menrva-gradient-late-sync-{}", crate::gallery::fresh_name()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("gradients.json");
        let sibling = file.with_extension("tmp");
        let old = ours();
        let bytes = write(&old).into_bytes();
        std::fs::write(&file, &bytes).unwrap();
        std::fs::write(&sibling, b"older independent sibling").unwrap();
        let open = || Gradients::open(file.to_string_lossy().into_owned());
        let owner = open();
        let other = open();
        let disk = storage::FullDisk::at(&dir, 1 << 20);
        disk.refuse_next_sync();
        owner.rename(1, "Local title pending".into()); // i18n: literal — native fixture title
        assert_eq!(disk.refused(), 1);
        assert!(owner.save_failure().is_some());
        assert_eq!(owner.save_notice().as_deref(), Some(crate::tr("Gradient changes are not saved.")));
        assert_eq!(*owner.library.held.lock().unwrap(), old);
        assert_eq!(owner.list()[1].name, "Local title pending"); // i18n: literal — native fixture title
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        assert_eq!(std::fs::read(&sibling).unwrap(), b"older independent sibling");
        assert_eq!(open().list(), old);
        assert!(!std::fs::read_dir(&dir).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with("gradients.json.") && name.ends_with(".tmp"))
        }));
        disk.refuse_next_sync();
        assert!(!owner.retry_save());
        assert_eq!(disk.refused(), 2);
        assert!(owner.save_failure().is_some());
        assert_eq!(*owner.library.held.lock().unwrap(), old);
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        // An independent published edit may arrive while our write is
        // pending; retry must merge it rather than replay a stale snapshot.
        other.rename(4, "Independent while pending".into()); // i18n: literal — native fixture title
        assert!(owner.retry_save());
        assert_eq!(owner.save_failure(), None);
        assert_eq!(owner.save_notice(), None);
        assert!(!owner.save_in_progress());
        let mut expected = old;
        expected[1].name = "Local title pending".into(); // i18n: literal — native fixture title
        expected[4].name = "Independent while pending".into(); // i18n: literal — native fixture title
        assert_eq!(open().list(), expected);
        assert_eq!(std::fs::read(&sibling).unwrap(), b"older independent sibling");
        drop(disk);
        std::fs::remove_dir_all(&dir).unwrap();
        storage::simulated::fresh();
    }

    #[cfg(unix)]
    #[test]
    fn substituted_gradient_stage_refuses_publication_and_does_not_delete_foreign_bytes() {
        let dir = std::env::temp_dir().join(format!("menrva-gradient-stage-owner-{}", crate::gallery::fresh_name()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("gradients.json");
        let before = write(&ours()).into_bytes();
        std::fs::write(&file, &before).unwrap();
        let owner = Gradients::open(file.to_string_lossy().into_owned());
        let displaced = dir.join("displaced-encoded-gradient");
        let moved = displaced.clone();
        let (seen, received) = std::sync::mpsc::channel();
        gradient_write_hooks::FLUSHED.with(|hook| {
            hook.set(Some(Box::new(move |path| {
                std::fs::rename(path, &moved).unwrap();
                std::fs::write(path, b"foreign replacement").unwrap();
                seen.send(path.to_path_buf()).unwrap();
            })))
        });
        owner.rename(1, "Pending after substitution".into()); // i18n: literal — native fixture title
        let foreign = received.recv().unwrap();
        assert!(owner.save_failure().is_some());
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert_eq!(std::fs::read(&foreign).unwrap(), b"foreign replacement");
        assert_eq!(read_file(&displaced).unwrap()[1].name, "Pending after substitution"); // i18n: literal — native fixture title
        assert!(owner.retry_save());
        assert_eq!(read_file(&file).unwrap()[1].name, "Pending after substitution"); // i18n: literal — native fixture title
        assert_eq!(std::fs::read(&foreign).unwrap(), b"foreign replacement");
        assert!(displaced.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn opposing_last_gradient_deletions_refuse_empty_publication_until_explicit_addition() {
        let dir =
            std::env::temp_dir().join(format!("menrva-gradient-opposing-deletions-{}", crate::gallery::fresh_name()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("gradients.json");
        let original = ours().into_iter().take(2).collect::<Vec<_>>();
        assert_eq!(original.len(), 2);
        assert!(read(&write(&[])).is_none());
        std::fs::write(&file, write(&original)).unwrap();
        let open = || Gradients::open(file.to_string_lossy().into_owned());
        let first = open();
        let second = open();
        assert_eq!(first.list(), original);
        assert_eq!(second.list(), original);

        first.delete(0);
        assert_eq!(first.save_failure(), None);
        assert_eq!(first.list(), [original[1].clone()]);
        let valid = std::fs::read(&file).unwrap();
        let inventory = || {
            let mut names =
                std::fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().file_name()).collect::<Vec<_>>();
            names.sort();
            names
        };
        let before = inventory();
        storage::FLUSHED.with_borrow_mut(Vec::clear);

        second.delete(1);
        let conflict = "concurrent gradient deletions leave no gradient"; // i18n: literal — exact private I/O diagnosis
        assert_eq!(second.save_failure().as_deref(), Some(conflict));
        assert_eq!(
            second.save_notice().as_deref(),
            Some(crate::tr("Gradient deletions conflict. Add a gradient to save."))
        );
        assert!(!second.save_in_progress());
        assert_eq!(second.list(), [original[0].clone()]);
        assert_eq!(*second.library.held.lock().unwrap(), original);
        assert_eq!(std::fs::read(&file).unwrap(), valid);
        assert_eq!(open().list(), first.list());
        assert_eq!(inventory(), before);
        assert!(storage::FLUSHED.with_borrow(Vec::is_empty));

        // Retrying alone cannot authorize an unreadable empty library;
        // the last local row is still protected too.
        assert!(!second.retry_save());
        second.delete(0);
        assert_eq!(second.list(), [original[0].clone()]);
        assert_eq!(*second.library.held.lock().unwrap(), original);
        assert_eq!(second.save_failure().as_deref(), Some(conflict));
        assert_eq!(std::fs::read(&file).unwrap(), valid);
        assert_eq!(inventory(), before);
        assert!(storage::FLUSHED.with_borrow(Vec::is_empty));

        // An actual explicit addition supplies the only surviving row of
        // the merged library. No fallback palette or silently restored
        // deleted gradient is needed, and ordinary subsequent edits work.
        assert_eq!(second.add_first(), 0);
        assert_eq!(second.save_failure(), None);
        assert_eq!(open().list(), [fresh()]);
        second.rename(0, "Recovery C".into()); // i18n: literal — native fixture title
        let mut recovered = fresh();
        recovered.name = "Recovery C".into(); // i18n: literal — native fixture title
        assert_eq!(second.save_failure(), None);
        assert_eq!(read_file(&file).unwrap(), [recovered.clone()]);
        assert_eq!(open().list(), [recovered]);
        assert!(!storage::FLUSHED.with_borrow(Vec::is_empty));
        assert_eq!(inventory(), before);
        drop(first);
        drop(second);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn gradient_interpolation_library_reopens_duplicates_and_inserts_actual_colour() {
        let dir = std::env::temp_dir().join(format!("procraft-gradient-modes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("gradients.json");
        let prior = r#"{"gradients":[{"name":"Old","stops":[[0,4278190080],[1,4294967295]]}]}"#;
        std::fs::write(&path, prior).unwrap();
        let lib = Gradients::open(path.to_string_lossy().into_owned());
        assert_eq!(lib.list()[0].interpolation, 0);
        assert_eq!(lib.colour_at(0, 0.5), 0x7F7F7F);
        assert!(!write(&lib.list()).contains("interpolation"));
        for (mode, expected) in [(1, 0xBCBCBC), (2, 0x636363), (3, 0x636363)] {
            lib.set_interpolation(0, mode);
            assert_eq!(lib.colour_at(0, 0.5), expected);
            let again = Gradients::open(path.to_string_lossy().into_owned());
            assert_eq!(again.list(), lib.list());
            assert_eq!(again.colour_at(0, 0.5), expected);
        }
        lib.set_interpolation(0, 99);
        assert_eq!(lib.list()[0].interpolation, 3);
        let duplicate = lib.duplicate(0);
        assert_eq!(lib.list()[duplicate as usize].interpolation, 3);
        let added = lib.add_stop(duplicate, 0.5);
        assert_eq!(lib.list()[duplicate as usize].stops[added as usize].rgb, 0x636363);
        assert_eq!(lib.list()[0].stops.len(), 2);
        lib.set_interpolation(0, 0);
        assert_eq!(lib.colour_at(0, 0.5), 0x7F7F7F);
        assert_eq!(Gradients::open(path.to_string_lossy().into_owned()).list(), lib.list());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn gradient_checked_stop_live_edit_mode_and_duplicate_aba_refuse() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = Scratch(std::env::temp_dir().join(format!("menrva-gradient-ticket-{}-{tick}", std::process::id())));
        std::fs::create_dir(&dir.0).unwrap();
        let path = dir.0.join("gradients.json");
        let open = || Gradients::open(path.to_string_lossy().into_owned());
        let lib = open();
        let index = lib.add_first();
        lib.set_interpolation(index, 3);
        lib.set_stop_colour(index, 0, 0x80A050);
        let snapshot = lib.edit_snapshot();
        let mut edit = snapshot.stop_colour_edit(index, 0).unwrap();
        assert_eq!(edit.interpolation(), 3);
        assert_eq!(edit.expected(), GradientStop { position: 0., rgb: 0x80A050 });
        assert!(lib.stop_colour_edit_current(&edit));
        // Two actual successive edits from the same open picker.
        for rgb in [0xA04040, 0xCC5252] {
            assert!(lib.set_stop_colour_checked(&mut edit, rgb));
            assert!(lib.stop_colour_edit_current(&edit));
            assert_eq!(edit.expected().rgb, rgb);
            assert_eq!(open().list()[index as usize].stops[0].rgb, rgb);
        }
        // Another native setter changes the declared interpolation while
        // this edit is open. It must not mutate either memory or disk.
        lib.set_interpolation(index, 2);
        let after_mode = lib.list();
        let bytes = std::fs::read(&path).unwrap();
        assert!(!lib.stop_colour_edit_current(&edit));
        assert!(!lib.set_stop_colour_checked(&mut edit, 0xDD464D));
        assert_eq!(edit.interpolation(), 3);
        assert_eq!(edit.expected().rgb, 0xCC5252);
        assert_eq!(lib.list(), after_mode);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let mut reopened = lib.edit_snapshot().stop_colour_edit(index, 0).unwrap();
        assert_eq!(reopened.interpolation(), 2);
        assert!(lib.set_stop_colour_checked(&mut reopened, 0xDD464D));
        assert_eq!(open().list(), lib.list());

        // The raw RGB expected by the open editor is also a live witness.
        let mut stale_rgb = lib.edit_snapshot().stop_colour_edit(index, 0).unwrap();
        lib.set_stop_colour(index, 0, 0x31547B);
        let changed = lib.list();
        let bytes = std::fs::read(&path).unwrap();
        assert!(!lib.set_stop_colour_checked(&mut stale_rgb, 0xDD464D));
        assert_eq!(lib.list(), changed);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);

        // Same exact ordered values can disguise a replacement of the
        // gradient with its identical duplicate. Neither a structural ABA
        // nor a mode ABA revalidates a stale ticket.
        let snapshot = lib.edit_snapshot();
        let mut replaced = snapshot.stop_colour_edit(index, 0).unwrap();
        lib.duplicate(index);
        lib.delete(index);
        assert_eq!(lib.list().as_slice(), snapshot.entries());
        assert!(!lib.set_stop_colour_checked(&mut replaced, 0x112233));
        // Delay opening until after the identical replacement. The
        // previously rendered frame cannot mint a current ticket.
        let mut delayed = snapshot.stop_colour_edit(index, 0).unwrap();
        assert!(!lib.stop_colour_edit_current(&delayed));
        assert!(!lib.set_stop_colour_checked(&mut delayed, 0x112233));
        let snapshot = lib.edit_snapshot();
        let mut mode_aba = snapshot.stop_colour_edit(index, 0).unwrap();
        lib.set_interpolation(index, 3);
        lib.set_interpolation(index, 2);
        assert_eq!(lib.list().as_slice(), snapshot.entries());
        assert!(!lib.set_stop_colour_checked(&mut mode_aba, 0x112233));
        assert_eq!(open().list(), lib.list());

        // Even an exact ordered-value snapshot from an independent library
        // object does not confer ownership of this native object.
        let unrelated = open();
        let mut foreign = unrelated.edit_snapshot().stop_colour_edit(index, 0).unwrap();
        assert_eq!(unrelated.list(), lib.list());
        assert!(!lib.set_stop_colour_checked(&mut foreign, 0x123456));
        assert_eq!(open().list(), lib.list());
    }

    #[test]
    fn gradient_checked_stop_same_lock_competing_tickets_and_stop_replacement() {
        let lib = Arc::new(Gradients { library: Library::holding(None, ours()) });
        let index = lib.add_first();
        lib.set_interpolation(index, 3);
        let slot = lib.add_stop(index, 0.5);
        let snapshot = lib.edit_snapshot();
        let mut stale = snapshot.stop_colour_edit(index, slot).unwrap();
        lib.delete_stop(index, slot);
        assert_eq!(lib.add_stop(index, 0.5), slot);
        assert_eq!(lib.list().as_slice(), snapshot.entries());
        assert!(!lib.stop_colour_edit_current(&stale));
        assert!(!lib.set_stop_colour_checked(&mut stale, 0x010203));
        let mut displaced = lib.edit_snapshot().stop_colour_edit(index, slot).unwrap();
        lib.move_stop(index, slot, 0.75);
        assert!(!lib.set_stop_colour_checked(&mut displaced, 0x010203));
        assert_eq!(lib.list()[index as usize].stops[slot as usize].position, 0.75);

        // Both callers begin with the identical revision and expected stop.
        // A one-lock compare+write admits exactly one, not both.
        let snapshot = lib.edit_snapshot();
        let barrier = Arc::new(std::sync::Barrier::new(3));
        let workers: Vec<_> = [0x123456, 0x654321]
            .into_iter()
            .map(|rgb| {
                let mut ticket = snapshot.stop_colour_edit(index, slot).unwrap();
                let library = lib.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    (rgb, library.set_stop_colour_checked(&mut ticket, rgb), ticket.expected().rgb)
                })
            })
            .collect();
        barrier.wait();
        let results: Vec<_> = workers.into_iter().map(|worker| worker.join().unwrap()).collect();
        let winners: Vec<_> = results.iter().filter(|r| r.1).collect();
        assert_eq!(winners.len(), 1);
        assert_eq!(winners[0].0, winners[0].2);
        assert_eq!(lib.list()[index as usize].stops[slot as usize].rgb, winners[0].0);
        assert!(
            results.iter().filter(|r| !r.1).all(|r| r.2 == snapshot.entries()[index as usize].stops[slot as usize].rgb)
        );

        // Conservatively invalidate even if unrelated structure changed;
        // the existing generic edit APIs remain usable.
        let mut draft = lib.edit_snapshot().stop_colour_edit(index, slot).unwrap();
        lib.add_first();
        assert!(!lib.set_stop_colour_checked(&mut draft, 0xABCDEF));
        lib.set_stop_colour(index + 1, slot, 0xABCDEF);
        assert_eq!(lib.list()[(index + 1) as usize].stops[slot as usize].rgb, 0xABCDEF);

        // Revision exhaustion must not recycle a formerly valid ticket.
        lib.kept().generation = u64::MAX - 1;
        let mut last = lib.edit_snapshot().stop_colour_edit(index + 1, slot).unwrap();
        assert!(lib.set_stop_colour_checked(&mut last, 0x102030));
        assert!(!lib.stop_colour_edit_current(&last));
        assert!(lib.edit_snapshot().stop_colour_edit(index + 1, slot).is_none());
    }

    #[test]
    fn mobile_gradient_preview_row_matches_exact_modes_stop_order_and_refuses_invalid() {
        let g = &ours()[4]; // black to white
        for (mode, mid) in [(0, 0x7F7F7F), (1, 0xBCBCBC), (2, 0x636363), (3, 0x636363)] {
            let mut chosen = g.clone();
            chosen.interpolation = mode;
            chosen.stops.reverse();
            let row = gradient_preview_row(chosen.clone()).unwrap();
            assert_eq!(row.len(), 257);
            assert_eq!((row[0], row[128], row[256]), (0, mid, 0xFFFFFF));
            for (i, &c) in row.iter().enumerate() {
                assert_eq!(c, colour_at(&chosen, i as f32 / 256.));
            }
        }
        let mut g = g.clone();
        g.interpolation = 99;
        assert!(gradient_preview_row(g.clone()).is_none());
        g.interpolation = 1;
        g.stops[0].position = f32::NAN;
        assert!(gradient_preview_row(g.clone()).is_none());
        g.stops[0].position = 0.0;
        g.stops[0].rgb = 0x0100_0000;
        assert!(gradient_preview_row(g.clone()).is_none());
        g.stops = vec![GradientStop { position: 0.5, rgb: 0 }; 4097];
        assert!(gradient_preview_row(g).is_none());
    }

    #[test]
    fn native_gradient_sampler_reuses_exact_sorted_stops_and_stable_unsorted_copy() {
        let stop = |position, rgb| GradientStop { position, rgb };
        let authored = vec![
            stop(0.5, 0xCC4010),
            stop(1.0, 0x010203),
            stop(-0.0, 0x123456),
            stop(0.5, 0x81FF09),
            stop(0.0, 0x708090),
            stop(0.25, 0xABCDEF),
        ];
        let raw = |stops: &[GradientStop]| stops.iter().map(|s| (s.position.to_bits(), s.rgb)).collect::<Vec<_>>();
        let mut cases = vec![
            authored.clone(),
            authored.iter().copied().rev().collect(),
            vec![],
            vec![stop(0.5, 0xF70981)],
            vec![stop(f32::from_bits(0x7FC00001), 1), stop(1., 2), stop(f32::NEG_INFINITY, 3)],
        ];
        let mut ordered = authored.clone();
        ordered.sort_by(|a, b| a.position.total_cmp(&b.position));
        cases.push(ordered);
        // Also exercise non-finite total-order keys and fallback interpolation without
        // newly validating or normalizing the legacy scalar's accepted data.
        let positions =
            [-1., -0., 0., 0.25, 0.5, 0.5_f32.next_up(), 1., 2., f32::NEG_INFINITY, f32::INFINITY, f32::NAN];
        for interpolation in [0, 1, 2, 3, 99] {
            for stops in &cases {
                let g = GradientInfo { name: String::new(), stops: stops.clone(), interpolation };
                let before = raw(&g.stops);
                let mut sorted = g.stops.clone();
                sorted.sort_by(|a, b| a.position.total_cmp(&b.position));
                let sampler = GradientSampler::new(&g);
                let pointer = sampler.stops.as_ptr();
                assert_eq!(raw(&sampler.stops), raw(&sorted));
                if before == raw(&sorted) {
                    assert!(matches!(&sampler.stops, Cow::Borrowed(_)));
                    assert_eq!(pointer, g.stops.as_ptr(), "no stop allocation or copy for a sorted gradient");
                } else {
                    assert!(matches!(&sampler.stops, Cow::Owned(_)));
                    assert_ne!(pointer, g.stops.as_ptr(), "one independent stable order for an unsorted gradient");
                }
                for p in positions.into_iter().chain((0..=1024).map(|k| k as f32 / 1024.)) {
                    assert_eq!(sampler.colour_at(p), colour_at(&g, p), "scalar parity mode {interpolation}, p {p}");
                    assert_eq!(sampler.stops.as_ptr(), pointer, "every query uses the same stop storage");
                }
                assert_eq!(raw(&g.stops), before, "the editor's exact persisted stop order and bits remain intact");
            }
        }
    }

    #[test]
    fn colours_between_stops_are_mixed() {
        let g = &ours()[4];
        assert_eq!(colour_at(g, 0.0), 0x000000);
        assert_eq!(colour_at(g, 1.0), 0xFFFFFF);
        assert_eq!(colour_at(g, 0.5), 0x7F7F7F);
        assert_eq!(Gradients::map_stops(g), vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn edits_keep_a_gradient_whole() {
        let dir = std::env::temp_dir().join(format!("procraft-gradients-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("gradients.json");
        let _ = std::fs::remove_file(&path);
        let lib = Gradients::open(path.to_string_lossy().into_owned());
        let at = lib.add_after(0);
        assert_eq!(at, 1);
        let stop = lib.add_stop(at, 0.25);
        assert_eq!(lib.list()[1].stops[stop as usize].rgb, 0x3F3F3F);
        lib.delete_stop(at, 0);
        lib.delete_stop(at, 0);
        assert_eq!(lib.list()[1].stops.len(), 2);
        lib.rename(at, "  ".into());
        assert_eq!(lib.list()[1].name, "Gradient");
        // what was written comes back
        let again = Gradients::open(path.to_string_lossy().into_owned());
        assert_eq!(again.list(), lib.list());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_first_puts_the_new_gradient_at_the_start_and_add_after_still_after() {
        let lib = Gradients { library: Library::holding(None, ours()) };
        let before: Vec<String> = lib.list().iter().map(|g| g.name.clone()).collect();
        assert_eq!(lib.add_first(), 0);
        let list = lib.list();
        assert_eq!(list.len(), before.len() + 1);
        assert_eq!(list[0].name, "Gradient");
        assert_eq!(
            list[0].stops,
            vec![GradientStop { position: 0.0, rgb: 0 }, GradientStop { position: 1.0, rgb: 0xFF_FFFF }]
        );
        // the others keep their order, one place on
        assert_eq!(list[1..].iter().map(|g| g.name.clone()).collect::<Vec<_>>(), before);
        // the tablet's Add is unchanged: just after the chosen one
        assert_eq!(lib.add_after(2), 3);
        assert_eq!(lib.list()[3].name, "Gradient");
        assert_eq!(lib.list()[2].name, before[1]);
    }
}
