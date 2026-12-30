//! A destructive cleanup receipt is separate from lenient playback/header
//! recovery. Every actual decoded frame must be accepted in order, with
//! successful EOF, before the particular captured stills can be removed.

use super::{FRAME_SIDE, TIME_LAPSE_FORMAT, TimeLapse, TimeLapseClip, frame_index, mp4_frames_from, renumber};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

const CELLS: usize = 16;
const POINTS: usize = 6;
const GRID: usize = CELLS * POINTS;
const CELL_BYTES: usize = CELLS * CELLS * 3;
const MAX_EDGE: u32 = 3840; // the current 4K setting, never a rescale of the video
const MAX_NOTE: u64 = 1 << 20;
const MAX_STILL: u64 = 16 << 20;
const MAX_STILLS: usize = 32_768; // bounded capture, especially Windows handles
fn changed() -> io::Error {
    io::Error::other("time-lapse cleanup owner or source changed")
}
fn refused() -> io::Error {
    io::Error::other("time-lapse cleanup source could not be admitted")
}

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: SystemTime,
    #[cfg(unix)]
    unix: (u64, u64, i64, i64),
}
impl Stamp {
    fn of(m: fs::Metadata) -> io::Result<Self> {
        if !m.is_file() {
            return Err(refused());
        }
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        #[cfg(unix)]
        if m.ino() == 0 {
            return Err(refused());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 {
                return Err(refused());
            }
        }
        #[cfg(not(any(unix, windows)))]
        return Err(refused());
        #[cfg(any(unix, windows))]
        Ok(Self {
            len: m.len(),
            modified: m.modified()?,
            #[cfg(unix)]
            unix: (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()),
        })
    }
}
/// Can't block on a substituted FIFO or open a redirected symlink/reparse
/// point. Each receipt uses the actual successfully opened regular fd.
fn regular(path: &Path, write: bool) -> io::Result<fs::File> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(refused());
    }
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags, open};
        let access = if write { OFlags::RDWR } else { OFlags::RDONLY };
        Ok(fs::File::from(
            open(path, access | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty())
                .map_err(io::Error::from)?,
        ))
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new().read(true).write(write).custom_flags(0x0020_0000).open(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = write;
        Err(refused())
    }
}
pub(super) struct ExactFile {
    pub(super) path: PathBuf,
    stamp: Stamp,
    #[cfg(windows)]
    identity: same_file::Handle,
}
impl ExactFile {
    pub(super) fn capture(path: PathBuf) -> io::Result<Self> {
        let file = regular(&path, false)?;
        let pinned = Self {
            path,
            stamp: Stamp::of(file.metadata()?)?,
            #[cfg(windows)]
            identity: same_file::Handle::from_file(file.try_clone()?)?,
        };
        pinned.check_file(&file)?;
        pinned.verify()?;
        Ok(pinned)
    }
    pub(super) fn check_file(&self, file: &fs::File) -> io::Result<()> {
        if Stamp::of(file.metadata()?)? != self.stamp {
            return Err(changed());
        }
        #[cfg(windows)]
        if same_file::Handle::from_file(file.try_clone()?)? != self.identity {
            return Err(changed());
        }
        Ok(())
    }
    pub(super) fn opened(&self, write: bool) -> io::Result<fs::File> {
        let file = regular(&self.path, write)?;
        self.check_file(&file)?;
        Ok(file)
    }
    pub(super) fn verify(&self) -> io::Result<()> {
        self.opened(false).map(drop)
    }
    pub(super) fn len(&self) -> u64 {
        self.stamp.len
    }
    pub(super) fn bytes(&self, limit: u64) -> io::Result<Vec<u8>> {
        if self.stamp.len > limit {
            return Err(refused());
        }
        let mut file = self.opened(false)?;
        let mut bytes = Vec::new();
        (&mut file).take(limit + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != self.stamp.len {
            return Err(changed());
        }
        self.check_file(&file)?;
        self.verify()?;
        Ok(bytes)
    }
    pub(super) fn digest(&self, sync: bool) -> io::Result<[u8; 32]> {
        let mut file = self.opened(sync)?;
        let mut hash = Sha256::new();
        let mut block = [0u8; 64 * 1024];
        let mut read = 0u64;
        loop {
            let n = file.read(&mut block)?;
            if n == 0 {
                break;
            }
            read = read.checked_add(n as u64).ok_or_else(changed)?;
            if read > self.stamp.len {
                return Err(changed());
            }
            hash.update(block.get(..n).ok_or_else(changed)?);
        }
        if read != self.stamp.len {
            return Err(changed());
        }
        if sync {
            file.sync_all()?;
        }
        self.check_file(&file)?;
        self.verify()?;
        Ok(hash.finalize().into())
    }
}
pub(super) struct Directory {
    requested: PathBuf,
    pub(super) path: PathBuf,
    file: fs::File,
    #[cfg(windows)]
    identity: same_file::Handle,
}
impl Directory {
    pub(super) fn capture(requested: &Path) -> io::Result<Self> {
        if !fs::symlink_metadata(requested)?.is_dir() {
            return Err(refused());
        }
        let path = fs::canonicalize(requested)?;
        #[cfg(unix)]
        let file = {
            use rustix::fs::{Mode, OFlags, open};
            fs::File::from(
                open(&path, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty())
                    .map_err(io::Error::from)?,
            )
        };
        #[cfg(windows)]
        let file = {
            use std::os::windows::fs::OpenOptionsExt;
            fs::File::options().access_mode(1).share_mode(7).custom_flags(0x0220_0000).open(&path)?
        };
        #[cfg(not(any(unix, windows)))]
        return Err(refused());
        #[cfg(any(unix, windows))]
        {
            let dir = Self {
                requested: std::path::absolute(requested)?,
                path,
                #[cfg(windows)]
                identity: same_file::Handle::from_file(file.try_clone()?)?,
                file,
            };
            dir.verify()?;
            Ok(dir)
        }
    }
    pub(super) fn verify(&self) -> io::Result<()> {
        if fs::canonicalize(&self.requested)? != self.path {
            return Err(changed());
        }
        let m = fs::symlink_metadata(&self.path)?;
        if !m.is_dir() || !self.file.metadata()?.is_dir() {
            return Err(changed());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let actual = self.file.metadata()?;
            if actual.ino() == 0 || (m.dev(), m.ino()) != (actual.dev(), actual.ino()) {
                return Err(changed());
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 || same_file::Handle::from_path(&self.path)? != self.identity {
                return Err(changed());
            }
        }
        Ok(())
    }
    pub(super) fn sync(&self) -> io::Result<()> {
        self.verify()?;
        #[cfg(unix)]
        self.file.sync_all()?;
        Ok(())
    }
    /// Same-directory exclusive native rename. No hard-link/unlink
    /// fallback here: a recovery rename must not invent an ambiguous
    /// two-name state if interrupted between link and unlink.
    #[cfg_attr(windows, allow(unsafe_code))]
    pub(super) fn move_exclusive(&self, source: &ExactFile, destination: &Path) -> io::Result<()> {
        self.verify()?;
        source.verify()?;
        if source.path.parent() != Some(self.path.as_path()) || destination.parent() != Some(self.path.as_path()) {
            return Err(refused());
        }
        let from = source.path.file_name().ok_or_else(refused)?;
        let to = destination.file_name().ok_or_else(refused)?;
        #[cfg(any(target_os = "linux", target_os = "android", target_os = "macos", target_os = "ios"))]
        {
            use rustix::fs::{RenameFlags, renameat_with};
            renameat_with(&self.file, from, &self.file, to, RenameFlags::NOREPLACE).map_err(io::Error::from)?;
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
            }
            let wide = |leaf: &std::ffi::OsStr| -> io::Result<Vec<u16>> {
                let mut p: Vec<u16> = self.path.join(leaf).as_os_str().encode_wide().collect();
                if p.contains(&0) {
                    return Err(refused());
                }
                p.push(0);
                Ok(p)
            };
            let a = wide(from)?;
            let b = wide(to)?;
            self.verify()?;
            // SAFETY: live NUL-terminated paths, synchronous same-volume
            // rename, flags 0 prohibit replacing or copying a destination.
            if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 0) } == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        #[cfg(not(any(
            target_os = "linux",
            target_os = "android",
            target_os = "macos",
            target_os = "ios",
            windows
        )))]
        return Err(refused());
        self.verify()
    }
    pub(super) fn remove(&self, picture: &ExactFile) -> io::Result<()> {
        self.verify()?;
        picture.verify()?;
        let leaf = picture.path.file_name().ok_or_else(refused)?;
        if picture.path.parent() != Some(self.path.as_path()) {
            return Err(refused());
        }
        #[cfg(unix)]
        {
            // A changed directory cannot redirect the unlink. The leaf's
            // identity recheck is not a hostile-race-atomic unlink.
            rustix::fs::unlinkat(&self.file, leaf, rustix::fs::AtFlags::empty()).map_err(io::Error::from)
        }
        #[cfg(not(unix))]
        {
            let _ = leaf;
            fs::remove_file(&picture.path)
        }
    }
}

/// The admitted clip's native dimensions and its exact timeline range.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct TimeLapseCleanupClip {
    pub clip: TimeLapseClip,
    pub width: u32,
    pub height: u32,
}
struct Clip {
    item: TimeLapseCleanupClip,
    file: ExactFile,
    digest: [u8; 32],
    seen: u32,
    complete: bool,
}
struct Picture {
    file: ExactFile,
    checked: Option<[u8; 32]>,
}
struct Plan {
    directory: Directory,
    note: ExactFile,
    note_digest: [u8; 32],
    clips: Vec<Clip>,
    pictures: BTreeMap<u32, Picture>,
    failed: bool,
}

#[derive(uniffi::Object)]
pub struct TimeLapseCleanup {
    noting: Arc<Mutex<()>>,
    plan: Mutex<Option<Plan>>,
}

/// Common 16x16 cells with 6x6 samples each, identical to Android's
/// existing comparison. This is a conservative lossy visual plausibility
/// check, not a proof of identical lossless pixels.
fn cells(width: u32, height: u32, mut at: impl FnMut(usize, usize) -> Option<[u8; 3]>) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || width > MAX_EDGE || height > MAX_EDGE {
        return None;
    }
    let point = |i: usize, size: u32| ((2 * i + 1) * size as usize / (2 * GRID)).min(size as usize - 1);
    let mut sums = [0u32; CELL_BYTES];
    for j in 0..GRID {
        let y = point(j, height);
        for i in 0..GRID {
            let cell = (j / POINTS * CELLS + i / POINTS) * 3;
            for (sum, c) in sums.get_mut(cell..cell + 3)?.iter_mut().zip(at(point(i, width), y)?) {
                *sum += u32::from(c);
            }
        }
    }
    Some(sums.into_iter().map(|v| (v / (POINTS * POINTS) as u32) as u8).collect())
}
pub fn time_lapse_verification_cells(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    if rgba.len() != (width as usize).checked_mul(height as usize)?.checked_mul(4)? {
        return None;
    }
    cells(width, height, |x, y| {
        let at = (y * width as usize + x) * 4;
        rgba.get(at..at + 3)?.try_into().ok()
    })
}
fn still_cells(bytes: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let mut reader = image::ImageReader::with_format(io::Cursor::new(bytes), image::ImageFormat::Jpeg);
    let mut bounds = image::Limits::default();
    bounds.max_image_width = Some(FRAME_SIDE);
    bounds.max_image_height = Some(FRAME_SIDE);
    bounds.max_alloc = Some(32 << 20);
    reader.limits(bounds);
    let pic = reader.decode().ok()?.to_rgb8();
    let (sw, sh) = pic.dimensions();
    if sw == 0 || sh == 0 || w == 0 || h == 0 || w > MAX_EDGE || h > MAX_EDGE {
        return None;
    }
    // Same on-white triangle fit as the desktop encoder without allocating
    // a second full output canvas. Recorded JPEG long sides are at most 1280.
    let k = (w as f32 / sw as f32).min(h as f32 / sh as f32);
    let dw = ((sw as f32 * k) as u32).max(1).min(w);
    let dh = ((sh as f32 * k) as u32).max(1).min(h);
    let fitted = image::imageops::resize(&pic, dw, dh, image::imageops::FilterType::Triangle);
    let (x0, y0) = (((w - dw) / 2) as usize, ((h - dh) / 2) as usize);
    cells(w, h, |x, y| {
        Some(if x >= x0 && x - x0 < dw as usize && y >= y0 && y - y0 < dh as usize {
            fitted.get_pixel((x - x0) as u32, (y - y0) as u32).0
        } else {
            [255; 3]
        })
    })
}
fn apart(a: &[u8], b: &[u8]) -> bool {
    if a.len() != CELL_BYTES || b.len() != CELL_BYTES {
        return true;
    }
    let (mut sum, mut off) = (0usize, 0usize);
    for (a, b) in a.as_chunks::<3>().0.iter().zip(b.as_chunks::<3>().0) {
        let mut most = 0u8;
        for (&a, &b) in a.iter().zip(b) {
            let d = a.abs_diff(b);
            sum += usize::from(d);
            most = most.max(d);
        }
        if most > 48 {
            off += 1;
        }
    }
    sum > 10 * CELL_BYTES || off * 100 > 2 * CELLS * CELLS
}

fn no_renumbering(dir: &Directory) -> io::Result<()> {
    if renumber::unresolved(&dir.path) { Err(refused()) } else { Ok(()) }
}

/// Snapshot the actual note, every canonical retained still, and just the
/// clips containing those stills. Full hashing/decoding later runs outside
/// the common noting lock; all receipts are rechecked before deletion.
fn capture(lapse: &TimeLapse) -> io::Result<Option<Plan>> {
    let _noting = lapse.noting.lock();
    {
        let state = lapse.state.lock();
        if state.taking.is_some() || state.recovery_blocked {
            return Err(refused());
        }
    }
    let directory = Directory::capture(&lapse.dir)?;
    no_renumbering(&directory)?;
    let note = match ExactFile::capture(directory.path.join("segments.json")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let bytes = note.bytes(MAX_NOTE)?;
    let raw: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| refused())?;
    // Playback may tolerate a partial/future note, but that is not
    // authority to delete originals. Require exact rising integer ends.
    let version = match raw.get("version") {
        None => 1,
        Some(v) => v.as_u64().ok_or_else(refused)?,
    };
    if version == 0 || version > u64::from(TIME_LAPSE_FORMAT) {
        return Err(refused());
    }
    let mut ends = Vec::new();
    let mut last = 0u32;
    for v in raw.get("ends").and_then(|v| v.as_array()).ok_or_else(refused)? {
        let end = v.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|&n| n > last).ok_or_else(refused)?;
        ends.push(end);
        last = end;
    }
    let mut pictures = BTreeMap::new();
    for entry in fs::read_dir(&directory.path)? {
        let path = entry?.path();
        let Some(i) = frame_index(&path) else {
            continue;
        };
        if i >= last || path.file_name() != Some(std::ffi::OsStr::new(&format!("frame-{i:06}.jpg"))) {
            continue;
        }
        if pictures.len() >= MAX_STILLS {
            return Err(refused());
        }
        pictures.insert(i, Picture { file: ExactFile::capture(path)?, checked: None });
    }
    if pictures.is_empty() {
        return Ok(None);
    }
    let mut clips = Vec::new();
    let mut first = 0u32;
    for (i, end) in ends.into_iter().enumerate() {
        if pictures.range(first..end).next().is_some() {
            let path = directory.path.join(format!("segment-{}.mp4", i + 1));
            let file = ExactFile::capture(path.clone())?;
            let mut opened = file.opened(false)?;
            let m = mp4_frames_from(&mut opened).ok_or_else(refused)?;
            file.check_file(&opened)?;
            file.verify()?;
            if m.frames != end - first || m.width == 0 || m.height == 0 || m.width > MAX_EDGE || m.height > MAX_EDGE {
                return Err(refused());
            }
            let item = TimeLapseCleanupClip {
                clip: TimeLapseClip { path: path.to_str().ok_or_else(refused)?.to_owned(), first, frames: m.frames },
                width: m.width,
                height: m.height,
            };
            clips.push(Clip { item, file, digest: [0; 32], seen: 0, complete: false });
        }
        first = end;
    }
    directory.verify()?;
    note.verify()?;
    Ok(Some(Plan { directory, note, note_digest: Sha256::digest(bytes).into(), clips, pictures, failed: false }))
}

impl TimeLapse {
    pub(super) fn prepare_cleanup(&self) -> io::Result<Option<Arc<TimeLapseCleanup>>> {
        let Some(mut plan) = capture(self)? else {
            return Ok(None);
        };
        // Stream exact bytes without holding the note lock or allocating
        // the whole video. Final proof also includes a fresh digest/sync.
        for clip in &mut plan.clips {
            clip.digest = clip.file.digest(false)?;
        }
        plan.directory.verify()?;
        plan.note.verify()?;
        Ok(Some(Arc::new(TimeLapseCleanup { noting: Arc::clone(&self.noting), plan: Mutex::new(Some(plan)) })))
    }
}

#[uniffi::export]
impl TimeLapseCleanup {
    pub fn clips(&self) -> Vec<TimeLapseCleanupClip> {
        self.plan.lock().as_ref().map(|p| p.clips.iter().map(|c| c.item.clone()).collect()).unwrap_or_default()
    }
    /// One actual next decoded frame's common cells. A captured still
    /// must also agree visually with the decoded frame.
    pub fn verify_frame(&self, clip: u32, width: u32, height: u32, actual: Vec<u8>) -> bool {
        let mut held = self.plan.lock();
        let Some(p) = held.as_mut() else {
            return false;
        };
        if p.failed {
            return false;
        }
        let accepted = (|| {
            let c = p.clips.get_mut(clip as usize)?;
            if c.complete
                || c.seen >= c.item.clip.frames
                || width != c.item.width
                || height != c.item.height
                || actual.len() != CELL_BYTES
            {
                return None;
            }
            let index = c.item.clip.first.checked_add(c.seen)?;
            if let Some(picture) = p.pictures.get_mut(&index) {
                let bytes = picture.file.bytes(MAX_STILL).ok()?;
                if apart(&actual, &still_cells(&bytes, width, height)?) {
                    return None;
                }
                picture.checked = Some(Sha256::digest(bytes).into());
            }
            c.seen += 1;
            Some(())
        })()
        .is_some();
        if !accepted {
            p.failed = true;
        }
        accepted
    }
    /// Host calls this only after actual decoder EOF/completed status, not
    /// merely when N samples arrived or a callback requested early stop.
    pub fn finish_clip(&self, clip: u32) -> bool {
        let mut held = self.plan.lock();
        let Some(p) = held.as_mut() else {
            return false;
        };
        if p.failed {
            return false;
        }
        let success = p.clips.get_mut(clip as usize).is_some_and(|c| {
            if c.complete || c.seen != c.item.clip.frames {
                return false;
            }
            c.complete = true;
            true
        });
        if !success {
            p.failed = true;
        }
        success
    }
    /// One-shot destructive publication. All full decoder proofs and all
    /// retained-picture matches must be present. Reread actual digests and
    /// sync the clip/note files before final shared-lock ownership checks.
    pub fn commit(&self) -> u32 {
        let Some(p) = self.plan.lock().take() else {
            return 0;
        };
        if p.failed
            || p.clips.is_empty()
            || p.clips.iter().any(|c| !c.complete || c.seen != c.item.clip.frames)
            || p.pictures.values().any(|v| v.checked.is_none())
        {
            return 0;
        }
        let validated = (|| -> io::Result<()> {
            p.directory.verify()?;
            if p.note.digest(true)? != p.note_digest {
                return Err(changed());
            }
            for c in &p.clips {
                if c.file.digest(true)? != c.digest {
                    return Err(changed());
                }
            }
            for picture in p.pictures.values() {
                if picture.file.digest(false)? != picture.checked.ok_or_else(refused)? {
                    return Err(changed());
                }
            }
            Ok(())
        })();
        if let Err(e) = validated {
            log::warn!("time-lapse cleanup retained pictures: {e}");
            return 0;
        }
        let _noting = self.noting.lock();
        let ready = (|| -> io::Result<()> {
            p.directory.verify()?;
            p.note.verify()?;
            no_renumbering(&p.directory)?;
            for c in &p.clips {
                c.file.verify()?;
            }
            for picture in p.pictures.values() {
                picture.file.verify()?;
            }
            p.directory.sync()?;
            Ok(())
        })();
        if let Err(e) = ready {
            log::warn!("time-lapse cleanup retained pictures: {e}");
            return 0;
        }
        let mut gone = 0u32;
        let mut ci = 0usize;
        for (&index, picture) in &p.pictures {
            while p.clips.get(ci).is_some_and(|c| index >= c.item.clip.first.saturating_add(c.item.clip.frames)) {
                ci += 1;
            }
            let Some(c) = p.clips.get(ci).filter(|c| index >= c.item.clip.first) else {
                break;
            };
            // Only this still's verified clip, captured note and directory
            // may authorize its unlink. No newly appeared still is removed.
            let removed = (|| -> io::Result<()> {
                p.note.verify()?;
                c.file.verify()?;
                p.directory.remove(&picture.file)
            })();
            match removed {
                Ok(()) => gone += 1,
                Err(e) => {
                    log::warn!("time-lapse cleanup stopped: {e}");
                    break;
                }
            }
        }
        gone
    }
}

/// Old layout/count tests deliberately use fake MP4 headers, not decoded
/// frames. Explicitly mark their synthetic facts; never call the old
/// public cleanup API or represent this as a native decoder witness.
#[cfg(test)]
pub(super) fn header_fixture_cleanup(lapse: &TimeLapse) -> u32 {
    let Ok(Some(receipt)) = lapse.prepare_cleanup() else {
        return 0;
    };
    {
        let mut held = receipt.plan.lock();
        let p = held.as_mut().unwrap();
        for c in &mut p.clips {
            c.seen = c.item.clip.frames;
            c.complete = true;
        }
        for v in p.pictures.values_mut() {
            v.checked = Some(v.file.digest(false).unwrap());
        }
    }
    receipt.commit()
}
