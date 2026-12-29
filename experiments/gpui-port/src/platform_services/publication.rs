//! Fresh local Linux package publication. See PUBLICATION.md for owner and filesystem requirements.
use super::{
    admission::{Held, Revision, Stale},
    paths::Destination,
    storage::StagedPackage,
};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{self, ErrorKind, Read},
    os::{
        fd::AsRawFd,
        unix::fs::{FileExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

const MAX_PACKAGE: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    OverwriteUnsupported,
    Unqualified,
    Occupied,
    Changed,
    InvalidPackage,
    Stale,
    Busy,
    Io(ErrorKind),
}

impl From<Stale> for Refusal {
    fn from(_: Stale) -> Self {
        Self::Stale
    }
}

impl From<io::Error> for Refusal {
    fn from(e: io::Error) -> Self {
        Self::Io(e.kind())
    }
}

/// Only Refused rules out a publication effect. Never retry Uncertain automatically.
#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum Outcome {
    Refused(Refusal),
    Published {
        path: PathBuf,
        bytes: u64,
    },
    Uncertain {
        path: PathBuf,
        /// Advisory only. The reviewed directory may have moved during the link.
        observed_parent: Option<PathBuf>,
        link_acknowledged: bool,
        reason: Refusal,
    },
}

/// Keep the original payload and admission through effect reporting and disposal.
/// A callback already stale at handoff follows the normal rejected-stage cleanup.
pub struct Retained<K> {
    stage: StagedPackage,
    at_handoff: Result<(File, Metadata), Refusal>,
    permit: Held<K, ()>,
    attempted: bool,
}

impl<K: Eq> Retained<K> {
    pub fn take(pending: Held<K, StagedPackage>, current: &Revision<K>) -> Result<Self, Stale> {
        let mut stage = None;
        let permit = pending.process(current, |package| {
            stage = Some(package);
            Ok::<_, Stale>(())
        })?;
        let stage = stage.ok_or(Stale)?;
        // Pin the producer's file across any wait between acceptance and preparation.
        let at_handoff = pin_source(stage.file());
        Ok(Self { stage, at_handoff, permit, attempted: false })
    }

    pub fn destination(&self) -> &Path {
        self.stage.destination()
    }

    fn prepare_copy(&self, target: Target) -> Result<Plan, Refusal> {
        let (file, identity) = self.at_handoff.as_ref().map_err(|e| *e)?;
        if !unchanged(identity, &file.metadata()?) {
            return Err(Refusal::Changed);
        }
        let plan = Plan::copy(target, &self.stage)?;
        if !unchanged(identity, &plan.original) {
            return Err(Refusal::Changed);
        }
        Ok(plan)
    }

    fn authorize(&mut self, current: &Revision<K>) -> Result<(), Refusal> {
        self.permit.check(current)?;
        if std::mem::replace(&mut self.attempted, true) {
            return Err(Refusal::Stale);
        }
        Ok(())
    }
}

fn pin_source(path: &Path) -> Result<(File, Metadata), Refusal> {
    let original = path.symlink_metadata()?;
    if !original.is_file() || original.nlink() != 1 {
        return Err(Refusal::Unqualified);
    }
    let source = File::open(path)?;
    if !unchanged(&original, &source.metadata()?) {
        return Err(Refusal::Changed);
    }
    Ok((source, original))
}

fn same(a: &Metadata, b: &Metadata) -> bool {
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

fn unchanged(a: &Metadata, b: &Metadata) -> bool {
    same(a, b)
        && a.len() == b.len()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
        && a.ctime() == b.ctime()
        && a.ctime_nsec() == b.ctime_nsec()
        && a.nlink() == b.nlink()
}

// Pin both sides of the link. Joining just a validated basename avoids resolving a
// mutable user-selected ancestor again during the actual no-replace operation.
struct Directory {
    path: PathBuf,
    handle: File,
    anchor: PathBuf,
}

impl Directory {
    fn pin(path: &Path) -> Result<Self, Refusal> {
        let before = path.symlink_metadata()?;
        if !before.is_dir() || !path.is_absolute() {
            return Err(Refusal::Unqualified);
        }
        let handle = File::open(path)?;
        let anchor = PathBuf::from(format!("/proc/self/fd/{}", handle.as_raw_fd()));
        let dir = Self { path: path.to_owned(), handle, anchor };
        if !same(&before, &dir.handle.metadata()?) {
            return Err(Refusal::Changed);
        }
        dir.check()?;
        Ok(dir)
    }

    fn mount(&self) -> Result<u64, Refusal> {
        let info = fs::read_to_string(format!("/proc/self/fdinfo/{}", self.handle.as_raw_fd()))?;
        info.lines().find_map(|line| line.strip_prefix("mnt_id:")?.trim().parse().ok()).ok_or(Refusal::Unqualified)
    }

    fn check(&self) -> Result<(), Refusal> {
        let pinned = self.handle.metadata()?;
        if !pinned.is_dir()
            || self.path.canonicalize()?.as_os_str() != self.path.as_os_str()
            || !same(&pinned, &self.path.symlink_metadata()?)
            || !same(&pinned, &self.anchor.metadata()?)
        {
            return Err(Refusal::Changed);
        }
        Ok(())
    }
}

struct Target {
    selected: PathBuf,
    leaf: PathBuf,
    parent: Directory,
    scratch: Directory,
    gallery: Directory,
}

impl Target {
    fn capture(selected: &Path, scratch: &Path, gallery: &Path) -> Result<Self, Refusal> {
        Destination::new(selected.to_owned()).map_err(|_| Refusal::Unqualified)?;
        let parent = Directory::pin(selected.parent().ok_or(Refusal::Unqualified)?)?;
        let name = selected.file_name().ok_or(Refusal::Unqualified)?;
        let scratch = Directory::pin(scratch)?;
        let gallery = Directory::pin(gallery)?;
        if parent.path.join(name).as_os_str() != selected.as_os_str()
            || parent.path.starts_with(&scratch.path)
            || parent.path.starts_with(&gallery.path)
            || scratch.path.starts_with(&gallery.path)
            || gallery.path.starts_with(&scratch.path)
            || scratch.handle.metadata()?.dev() != parent.handle.metadata()?.dev()
        {
            return Err(Refusal::Unqualified);
        }
        let leaf = parent.anchor.join(name);
        let target = Self { selected: selected.to_owned(), leaf, parent, scratch, gallery };
        target.check()?;
        Ok(target)
    }

    // Avoid ambiguous retries on remote mounts and cross-mount publication.
    // The filesystem type is a necessary condition, not a durability guarantee.
    fn qualify_local(&self) -> Result<(), Refusal> {
        let mount = self.parent.mount()?;
        if mount != self.scratch.mount()? {
            return Err(Refusal::Unqualified);
        }
        let mut mounts = String::new();
        File::open("/proc/self/mountinfo")?.take(2 * 1024 * 1024).read_to_string(&mut mounts)?;
        let kind = mounts.split_terminator('\n').find_map(|line| {
            let (fields, fs) = line.split_once(" - ")?;
            let id: u64 = fields.split_ascii_whitespace().next()?.parse().ok()?;
            if id != mount {
                return None;
            }
            fs.split_ascii_whitespace().next()
        });
        if matches!(kind, Some("ext4" | "xfs" | "btrfs")) { Ok(()) } else { Err(Refusal::Unqualified) }
    }

    fn check(&self) -> Result<(), Refusal> {
        self.parent.check()?;
        self.scratch.check()?;
        self.gallery.check()?;
        if self.scratch.handle.metadata()?.mode() & 0o077 != 0 {
            return Err(Refusal::Unqualified);
        }
        match self.leaf.symlink_metadata() {
            Ok(_) => Err(Refusal::Occupied),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

// The held descriptor prevents inode reuse. Never unlink a replacement or a public name.
struct Candidate {
    file: File,
    path: PathBuf,
    removed: bool,
}

impl Candidate {
    fn create(dir: &Directory) -> Result<Self, Refusal> {
        let path = dir.anchor.join("publish.procraft");
        let file = OpenOptions::new().create_new(true).read(true).write(true).mode(0o600).open(&path)?;
        Ok(Self { file, path, removed: false })
    }

    fn remove(&mut self) -> Result<(), Refusal> {
        if !self.removed {
            if !same(&self.file.metadata()?, &self.path.symlink_metadata()?) {
                return Err(Refusal::Changed);
            }
            fs::remove_file(&self.path)?;
            self.removed = true;
        }
        Ok(())
    }
}

impl Drop for Candidate {
    fn drop(&mut self) {
        let _ = self.remove();
    }
}

// Reject a short or truncated writer envelope before asking the real core to
// reopen the copy. Both ZIP and ZIP64 output end in an uncommented EOCD.
fn envelope(file: &File, len: u64) -> Result<(), Refusal> {
    if !(98..=MAX_PACKAGE).contains(&len) {
        return Err(Refusal::InvalidPackage);
    }
    let mut start = [0; 4];
    let mut end = [0; 22];
    file.read_exact_at(&mut start, 0)?;
    file.read_exact_at(&mut end, len - 22)?;
    if &start != b"PK\x03\x04" || !end.starts_with(b"PK\x05\x06") || !end.ends_with(&[0, 0]) {
        return Err(Refusal::InvalidPackage);
    }
    Ok(())
}

struct Plan {
    // Drop the private candidate while its directory descriptor is still held.
    candidate: Candidate,
    copied: Metadata,
    source: File,
    original: Metadata,
    source_path: PathBuf,
    directory: Directory,
    target: Target,
}

impl Plan {
    fn copy(target: Target, stage: &StagedPackage) -> Result<Self, Refusal> {
        target.check()?;
        let dir = stage.file().parent().ok_or(Refusal::Unqualified)?;
        if target.selected.as_os_str() != stage.destination().as_os_str()
            || dir.parent() != Some(target.scratch.path.as_path())
        {
            return Err(Refusal::Unqualified);
        }
        let directory = Directory::pin(dir)?;
        if directory.handle.metadata()?.mode() & 0o077 != 0 {
            return Err(Refusal::Unqualified);
        }
        let source_path = directory.anchor.join(stage.file().file_name().ok_or(Refusal::Unqualified)?);
        let (source, original) = pin_source(&source_path)?;
        envelope(&source, original.len())?;
        let mut candidate = Candidate::create(&directory)?;
        let bytes = io::copy(&mut (&source).take(MAX_PACKAGE + 1), &mut candidate.file)?;
        candidate.file.sync_all()?;
        let copied = candidate.file.metadata()?;
        if bytes != original.len() || copied.len() != bytes || copied.nlink() != 1 || same(&original, &copied) {
            return Err(Refusal::Changed);
        }
        let plan = Self { candidate, copied, source, original, source_path, directory, target };
        plan.check()?;
        Ok(plan)
    }

    fn check(&self) -> Result<(), Refusal> {
        self.directory.check()?;
        if self.directory.handle.metadata()?.mode() & 0o077 != 0
            || !unchanged(&self.original, &self.source.metadata()?)
            || !unchanged(&self.original, &self.source_path.symlink_metadata()?)
            || !unchanged(&self.copied, &self.candidate.file.metadata()?)
            || !unchanged(&self.copied, &self.candidate.path.symlink_metadata()?)
        {
            return Err(Refusal::Changed);
        }
        self.target.check()
    }

    fn publish(mut self, authorize: impl FnOnce() -> Result<(), Refusal>) -> Outcome {
        if let Err(reason) = self.check().and_then(|()| authorize()) {
            return Outcome::Refused(reason);
        }
        // Sole public mutation. Never fall back to a copy, truncate, unlink or rename.
        match fs::hard_link(&self.candidate.path, &self.target.leaf) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Outcome::Refused(Refusal::Occupied),
            Err(e) => self.uncertain(false, e.into()),
            Ok(()) => self.observe(),
        }
    }

    fn uncertain(&self, link_acknowledged: bool, reason: Refusal) -> Outcome {
        Outcome::Uncertain {
            path: self.target.selected.clone(),
            observed_parent: fs::read_link(&self.target.parent.anchor).ok(),
            link_acknowledged,
            reason,
        }
    }

    fn observe(&mut self) -> Outcome {
        match self.confirm() {
            Ok(()) => Outcome::Published { path: self.target.selected.clone(), bytes: self.copied.len() },
            Err(reason) => self.uncertain(true, reason),
        }
    }

    fn confirm(&mut self) -> Result<(), Refusal> {
        self.candidate.remove()?;
        self.directory.handle.sync_all()?;
        self.candidate.file.sync_all()?;
        self.target.parent.handle.sync_all()?;
        // A successful link is public before we can observe it. Even a same-length
        // rewrite with restored mtime must not be certified as the staged bytes.
        let linked = self.candidate.file.metadata()?;
        let mut source = [0; 16 * 1024];
        let mut result = [0; 16 * 1024];
        let mut offset = 0;
        while offset < self.original.len() {
            let n = (self.original.len() - offset).min(source.len() as u64) as usize;
            let a = source.get_mut(..n).ok_or(Refusal::Changed)?;
            let b = result.get_mut(..n).ok_or(Refusal::Changed)?;
            self.source.read_exact_at(a, offset)?;
            self.candidate.file.read_exact_at(b, offset)?;
            if a != b {
                return Err(Refusal::Changed);
            }
            offset += n as u64;
        }
        self.target.parent.check()?;
        let now = self.target.leaf.symlink_metadata()?;
        if !unchanged(&self.original, &self.source.metadata()?)
            || !unchanged(&linked, &now)
            || !same(&self.copied, &now)
            || now.nlink() != 1
            || now.len() != self.copied.len()
            || now.modified()? != self.copied.modified()?
        {
            return Err(Refusal::Changed);
        }
        Ok(())
    }
}

#[cfg(feature = "core-adapter")]
pub use owner::{Prepared, Review};

#[cfg(feature = "core-adapter")]
mod owner {
    use super::*;
    use crate::{
        dispatch::SessionToken,
        document_session::{DocumentSession, HostWork, PackageTarget, Phase, Stamp},
        platform_services::{Document, Pending},
    };
    use menrva_core::{ArtworkStore, CanvasSession, ZipKind};

    pub(super) fn validate(path: &Path) -> Result<(), Refusal> {
        let path = path.to_str().ok_or(Refusal::Unqualified)?.to_owned();
        if !matches!(menrva_core::zip_file_kind(path.clone()), ZipKind::Other)
            || CanvasSession::open_package(path).map_err(|_| Refusal::InvalidPackage)?.model_info().is_some()
        {
            return Err(Refusal::InvalidPackage);
        }
        Ok(())
    }

    pub struct Review {
        target: Target,
        stamp: Stamp,
    }

    /// Capture the chosen parent before staging. Prior overwrite consent cannot
    /// make an identity-conditional replacement atomic.
    impl Review {
        /// Bind the Services::save_as choice without consuming its window reservation.
        pub fn from_choice(
            choice: Pending<Destination>,
            current: Document,
            stamp: Stamp,
            store: &ArtworkStore,
            private_root: &Path,
        ) -> Result<(Self, Pending<Destination>), Refusal> {
            if !matches!(current, Document::Canvas { session, edits, .. }
                if session == stamp.token() && edits == stamp.edits())
            {
                return Err(Refusal::Stale);
            }
            let mut review = None;
            let choice = choice.process(&current, |destination| {
                let target = PackageTarget::Create(destination.path().to_owned());
                review = Some(Self::capture(&target, stamp, store, private_root)?);
                Ok::<_, Refusal>(destination)
            })?;
            Ok((review.ok_or(Refusal::Stale)?, choice))
        }

        pub fn capture(
            target: &PackageTarget,
            stamp: Stamp,
            store: &ArtworkStore,
            private_root: &Path,
        ) -> Result<Self, Refusal> {
            let PackageTarget::Create(path) = target else {
                return Err(Refusal::OverwriteUnsupported);
            };
            let target = Target::capture(path, private_root, Path::new(&store.root()))?;
            target.qualify_local()?;
            Ok(Self { target, stamp })
        }

        pub fn prepare(
            self,
            retained: &mut Retained<SessionToken>,
            current: Document,
        ) -> Result<Prepared<'_>, Refusal> {
            retained.permit.check(&current)?;
            if retained.attempted
                || !matches!(current, Document::Canvas { session, edits, .. }
                if session == self.stamp.token() && edits == self.stamp.edits())
            {
                return Err(Refusal::Stale);
            }
            let plan = retained.prepare_copy(self.target)?;
            validate(&plan.candidate.path)?;
            plan.check()?;
            Ok(Prepared { plan, retained, stamp: self.stamp })
        }
    }

    #[must_use]
    pub struct Prepared<'stage> {
        plan: Plan,
        retained: &'stage mut Retained<SessionToken>,
        stamp: Stamp,
    }

    impl Prepared<'_> {
        /// Hold the serialized worker barrier through the result. A publication
        /// receipt never advances the Gallery save revision or clears dirty state.
        pub fn publish(self, owner: &DocumentSession, current: Document, host: HostWork) -> Outcome {
            let Ok(state) = owner.snapshot(self.stamp.token()) else {
                return Outcome::Refused(Refusal::Stale);
            };
            if state.stamp != self.stamp || state.phase != Phase::Active {
                return Outcome::Refused(Refusal::Stale);
            }
            let busy = state.busy;
            if host != HostWork::Settled
                || !state.canvas_made
                || state.private_material
                || busy.queued.0 != 0
                || busy.returned_actions != 0
                || busy.input_unsettled
                || busy.editor_open
                || !busy.export_stage.is_empty()
                || busy.canvas_error.is_some()
            {
                return Outcome::Refused(Refusal::Busy);
            }
            self.plan.publish(|| self.retained.authorize(&current))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform_services::admission::Gate;
    use std::{
        os::unix::fs::{DirBuilderExt, symlink},
        sync::atomic::{AtomicU64, Ordering},
    };

    // One stored file ("a", "fixture"). This exercises the filesystem layer
    // only. The production package reader must reject this ordinary ZIP.
    const ZIP: &[u8] = b"PK\x03\x04\x14\0\0\0\0\0\0\0!\0\xee@\xe5\x05\x07\0\0\0\x07\0\0\0\x01\0\0\0afixture\
        PK\x01\x02\x14\x03\x14\0\0\0\0\0\0\0!\0\xee@\xe5\x05\x07\0\0\0\x07\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0\x80\x01\0\0\0\0a\
        PK\x05\x06\0\0\0\0\x01\0\x01\0/\0\0\0&\0\0\0\0\0";
    const CURRENT: Revision<u32> = Revision::Canvas { session: 7, edits: 1, saved: None };

    struct Fixture {
        root: PathBuf,
        scratch: PathBuf,
        gallery: PathBuf,
        output: PathBuf,
        path: PathBuf,
    }

    impl Fixture {
        fn new() -> Result<Self, Refusal> {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir().canonicalize()?.join(format!("menrva-publish-{}-{id}", std::process::id()));
            fs::DirBuilder::new().mode(0o700).create(&root)?;
            let scratch = root.join("scratch");
            let gallery = root.join("gallery");
            let output = root.join("external");
            let path = output.join("new.procraft");
            let fixture = Self { root, scratch, gallery, output, path };
            for dir in [&fixture.scratch, &fixture.gallery, &fixture.output] {
                fs::DirBuilder::new().mode(0o700).create(dir)?;
            }
            Ok(fixture)
        }

        fn capture(&self) -> Result<Target, Refusal> {
            Target::capture(&self.path, &self.scratch, &self.gallery)
        }

        fn stage(&self) -> Result<StagedPackage, Refusal> {
            let destination = Destination::new(self.path.clone()).map_err(|_| Refusal::Unqualified)?;
            let stage = StagedPackage::prepare(destination, &self.scratch).map_err(|_| Refusal::Unqualified)?;
            fs::write(stage.file(), ZIP)?;
            Ok(stage)
        }

        fn retain(&self, gate: &mut Gate<u32>) -> Result<Retained<u32>, Refusal> {
            let pending = gate.begin(CURRENT).ok_or(Refusal::Busy)?.with(self.stage()?);
            Retained::take(pending, &CURRENT).map_err(|_| Refusal::Stale)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn fresh_link_publishes_independent_bytes_and_retains_admission() -> Result<(), Refusal> {
        let f = Fixture::new()?;
        let mut gate = Gate::default();
        let mut held = f.retain(&mut gate)?;
        let plan = held.prepare_copy(f.capture()?)?;
        assert!(!f.path.try_exists()?);
        assert_eq!(held.destination(), f.path);
        assert_eq!(
            plan.publish(|| held.authorize(&CURRENT)),
            Outcome::Published { path: f.path.clone(), bytes: ZIP.len() as u64 }
        );
        assert_eq!(fs::read(&f.path)?, ZIP);
        assert_eq!(f.path.metadata()?.nlink(), 1);
        assert_eq!(f.path.metadata()?.mode() & 0o077, 0);
        assert_ne!(held.stage.file().metadata()?.ino(), f.path.metadata()?.ino());
        fs::write(&f.path, b"edited externally")?;
        assert_eq!(fs::read(held.stage.file())?, ZIP);
        assert_eq!(held.authorize(&CURRENT), Err(Refusal::Stale));
        assert!(gate.begin(CURRENT).is_none());
        drop(held);
        assert!(!gate.busy());
        assert_eq!(fs::read_dir(&f.scratch)?.count(), 0);
        assert_eq!(fs::read(&f.path)?, b"edited externally");
        Ok(())
    }

    #[test]
    fn local_admission_requires_private_scratch_on_the_same_mount() -> Result<(), Refusal> {
        use std::os::unix::fs::PermissionsExt;
        let f = Fixture::new()?;
        let target = f.capture()?;
        assert_eq!(target.parent.mount()?, target.scratch.mount()?);
        fs::set_permissions(&f.scratch, fs::Permissions::from_mode(0o755))?;
        assert_eq!(target.check(), Err(Refusal::Unqualified));
        Ok(())
    }

    #[test]
    #[ignore = "requires TMPDIR on a local ext4, XFS or Btrfs mount"]
    fn qualified_local_filesystem_allows_one_complete_link() -> Result<(), Refusal> {
        let f = Fixture::new()?;
        let target = f.capture()?;
        target.qualify_local()?;
        let stage = f.stage()?;
        let plan = Plan::copy(target, &stage)?;
        assert!(matches!(plan.publish(|| Ok(())), Outcome::Published { .. }));
        assert_eq!(fs::read(&f.path)?, ZIP);
        Ok(())
    }

    #[test]
    fn missing_candidate_at_effect_reports_unacknowledged_link_and_preserves_source() -> Result<(), Refusal> {
        let f = Fixture::new()?;
        let stage = f.stage()?;
        let plan = Plan::copy(f.capture()?, &stage)?;
        let path = plan.candidate.path.clone();
        let result = plan.publish(|| {
            fs::remove_file(path)?;
            Ok(())
        });
        assert!(matches!(result, Outcome::Uncertain { link_acknowledged: false, .. }));
        assert_eq!(fs::read(stage.file())?, ZIP);
        assert!(!f.path.try_exists()?);
        Ok(())
    }

    #[test]
    fn replaced_at_handoff_cannot_be_accepted_as_the_original_stage() -> Result<(), Refusal> {
        let f = Fixture::new()?;
        let mut gate = Gate::default();
        let held = f.retain(&mut gate)?;
        let old = f.root.join("held");
        fs::rename(held.stage.file(), &old)?;
        fs::write(held.stage.file(), ZIP)?;
        assert!(matches!(held.prepare_copy(f.capture()?), Err(Refusal::Changed)));
        assert!(!f.path.try_exists()?);
        fs::rename(&old, held.stage.file())?;
        Ok(())
    }

    #[test]
    fn cancellation_or_stale_revision_never_starts_a_link() -> Result<(), Refusal> {
        for cancel in [false, true] {
            let f = Fixture::new()?;
            let mut gate = Gate::default();
            let mut held = f.retain(&mut gate)?;
            let plan = held.prepare_copy(f.capture()?)?;
            let ready = plan.candidate.path.clone();
            let result = plan.publish(|| {
                assert!(ready.is_file());
                assert!(gate.begin(CURRENT).is_none());
                if cancel {
                    gate.cancel();
                    held.authorize(&CURRENT)
                } else {
                    held.authorize(&Revision::Canvas { session: 7, edits: 2, saved: None })
                }
            });
            assert_eq!(result, Outcome::Refused(Refusal::Stale));
            assert!(!f.path.try_exists()?);
            assert_eq!(fs::read(held.stage.file())?, ZIP);
            assert_eq!(fs::read_dir(held.stage.file().parent().ok_or(Refusal::Unqualified)?)?.count(), 1);
            assert!(gate.begin(CURRENT).is_none());
            drop(held);
            assert_eq!(fs::read_dir(&f.scratch)?.count(), 0);
            assert!(gate.begin(CURRENT).is_some());
        }
        Ok(())
    }

    #[test]
    fn collisions_at_the_link_even_same_bytes_never_replace_the_winner() -> Result<(), Refusal> {
        for symlink_wins in [false, true] {
            let f = Fixture::new()?;
            let stage = f.stage()?;
            let winner = f.root.join("winner");
            fs::write(&winner, ZIP)?;
            let plan = Plan::copy(f.capture()?, &stage)?;
            let result = plan.publish(|| {
                if symlink_wins {
                    symlink(&winner, &f.path)?;
                } else {
                    fs::hard_link(&winner, &f.path)?;
                }
                Ok(())
            });
            assert_eq!(result, Outcome::Refused(Refusal::Occupied));
            assert_eq!(f.path.symlink_metadata()?.is_symlink(), symlink_wins);
            assert!(same(&winner.metadata()?, &f.path.metadata()?));
            assert_eq!(fs::read(&winner)?, ZIP);
            assert_eq!(fs::read(stage.file())?, ZIP);
        }
        Ok(())
    }

    #[test]
    fn existing_and_dangling_names_gallery_private_and_redirects_are_refused() -> Result<(), Refusal> {
        let f = Fixture::new()?;
        let stage = f.stage()?;
        fs::write(&f.path, b"previous")?;
        assert!(matches!(f.capture(), Err(Refusal::Occupied)));
        assert_eq!(fs::read(&f.path)?, b"previous");
        fs::remove_file(&f.path)?;
        symlink(f.root.join("missing"), &f.path)?;
        assert!(matches!(f.capture(), Err(Refusal::Occupied)));
        fs::remove_file(&f.path)?;
        let alias = f.root.join("alias");
        symlink(&f.output, &alias)?;
        for dir in [&f.gallery, &f.scratch, &alias] {
            assert!(Target::capture(&dir.join("new.procraft"), &f.scratch, &f.gallery).is_err());
        }
        let other = Target::capture(&f.output.join("other.procraft"), &f.scratch, &f.gallery)?;
        assert!(matches!(Plan::copy(other, &stage), Err(Refusal::Unqualified)));
        let plan = Plan::copy(f.capture()?, &stage)?;
        fs::rename(&f.output, f.root.join("old"))?;
        fs::create_dir(&f.output)?;
        assert_eq!(plan.publish(|| Ok(())), Outcome::Refused(Refusal::Changed));
        assert!(!f.path.try_exists()?);
        Ok(())
    }

    #[test]
    fn symlink_hard_link_malformed_partial_and_oversize_stages_are_refused() -> Result<(), Refusal> {
        let f = Fixture::new()?;
        let stage = f.stage()?;
        let source = stage.file();
        let alias = f.root.join("alias");
        fs::hard_link(source, &alias)?;
        assert!(matches!(Plan::copy(f.capture()?, &stage), Err(Refusal::Unqualified)));
        fs::remove_file(source)?;
        symlink(&alias, source)?;
        assert!(matches!(Plan::copy(f.capture()?, &stage), Err(Refusal::Unqualified)));
        fs::remove_file(source)?;
        fs::write(source, ZIP)?;
        File::options().write(true).open(source)?.set_len(ZIP.len() as u64 - 1)?;
        assert!(matches!(Plan::copy(f.capture()?, &stage), Err(Refusal::InvalidPackage)));
        fs::write(source, [0; 120])?;
        assert!(matches!(Plan::copy(f.capture()?, &stage), Err(Refusal::InvalidPackage)));
        File::create(source)?.set_len(MAX_PACKAGE + 1)?;
        assert!(matches!(Plan::copy(f.capture()?, &stage), Err(Refusal::InvalidPackage)));
        assert_eq!(fs::read(alias)?, ZIP);
        assert!(!f.path.try_exists()?);
        Ok(())
    }

    #[test]
    fn same_byte_source_or_candidate_replacement_fails_closed() -> Result<(), Refusal> {
        for replace_candidate in [false, true] {
            let f = Fixture::new()?;
            let stage = f.stage()?;
            let plan = Plan::copy(f.capture()?, &stage)?;
            let source = stage.file();
            let candidate = source.with_file_name("publish.procraft");
            let selected = if replace_candidate { &candidate } else { source };
            fs::rename(selected, f.root.join("original"))?;
            fs::write(selected, ZIP)?;
            let replacement = selected.metadata()?;
            assert_eq!(plan.publish(|| Ok(())), Outcome::Refused(Refusal::Changed));
            assert!(!f.path.try_exists()?);
            assert!(same(&replacement, &selected.metadata()?));
            assert_eq!(fs::read(selected)?, ZIP);
            // Private scratch is exclusive in production. Restore the fixture before stage disposal.
            fs::remove_file(selected)?;
            if !replace_candidate {
                fs::rename(f.root.join("original"), source)?;
            }
        }
        Ok(())
    }

    #[test]
    fn concurrent_preparation_cannot_claim_or_dispose_another_candidate() -> Result<(), Refusal> {
        let f = Fixture::new()?;
        let stage = f.stage()?;
        let plan = Plan::copy(f.capture()?, &stage)?;
        assert!(matches!(Plan::copy(f.capture()?, &stage), Err(Refusal::Io(ErrorKind::AlreadyExists))));
        assert_eq!(fs::read(&plan.candidate.path)?, ZIP);
        drop(plan);
        assert!(!stage.file().with_file_name("publish.procraft").try_exists()?);
        assert_eq!(fs::read(stage.file())?, ZIP);
        Ok(())
    }

    #[test]
    fn after_link_same_byte_replacement_reports_uncertainty_without_rollback() -> Result<(), Refusal> {
        let f = Fixture::new()?;
        let stage = f.stage()?;
        let mut plan = Plan::copy(f.capture()?, &stage)?;
        fs::hard_link(&plan.candidate.path, &plan.target.leaf)?;
        fs::remove_file(&f.path)?;
        fs::write(&f.path, ZIP)?;
        let winner = f.path.metadata()?;
        assert_eq!(
            plan.observe(),
            Outcome::Uncertain {
                path: f.path.clone(),
                observed_parent: Some(f.output.clone()),
                link_acknowledged: true,
                reason: Refusal::Changed
            }
        );
        drop(plan);
        assert!(same(&winner, &f.path.metadata()?));
        assert_eq!(fs::read(&f.path)?, ZIP);
        assert_eq!(fs::read(stage.file())?, ZIP);
        Ok(())
    }

    #[test]
    fn same_length_in_place_edit_after_link_is_not_a_confirmed_copy() -> Result<(), Refusal> {
        let f = Fixture::new()?;
        let stage = f.stage()?;
        let mut plan = Plan::copy(f.capture()?, &stage)?;
        fs::hard_link(&plan.candidate.path, &plan.target.leaf)?;
        let writer = File::options().write(true).open(&f.path)?;
        writer.write_all_at(b"ZZ", 0)?;
        writer.set_modified(plan.copied.modified()?)?;
        assert!(matches!(plan.observe(), Outcome::Uncertain { link_acknowledged: true, .. }));
        assert!(fs::read(&f.path)?.starts_with(b"ZZ"));
        assert_eq!(fs::read(stage.file())?, ZIP);
        Ok(())
    }

    #[test]
    fn parent_swap_at_effect_cannot_redirect_link_and_is_not_confirmed() -> Result<(), Refusal> {
        let f = Fixture::new()?;
        let stage = f.stage()?;
        let plan = Plan::copy(f.capture()?, &stage)?;
        let old = f.root.join("old");
        let result = plan.publish(|| {
            fs::rename(&f.output, &old)?;
            fs::create_dir(&f.output)?;
            fs::write(&f.path, b"another user's file")?;
            Ok(())
        });
        assert!(
            matches!(result, Outcome::Uncertain { link_acknowledged: true, observed_parent: Some(path), .. } if path == old)
        );
        assert_eq!(fs::read(&f.path)?, b"another user's file");
        assert_eq!(fs::read(old.join("new.procraft"))?, ZIP);
        assert_eq!(fs::read(stage.file())?, ZIP);
        Ok(())
    }

    #[cfg(feature = "core-adapter")]
    #[test]
    fn non_art_zip_does_not_pass_core_validation() -> Result<(), Refusal> {
        let f = Fixture::new()?;
        let stage = f.stage()?;
        let plan = Plan::copy(f.capture()?, &stage)?;
        assert_eq!(owner::validate(&plan.candidate.path), Err(Refusal::InvalidPackage));
        assert!(!f.path.try_exists()?);
        Ok(())
    }

    #[cfg(feature = "core-adapter")]
    #[test]
    fn previously_confirmed_overwrite_is_unsupported_even_for_a_missing_file() -> Result<(), Refusal> {
        use crate::document_session::{DocumentSession, PackageTarget, Start};
        use menrva_core::ArtworkStore;
        let f = Fixture::new()?;
        let store = ArtworkStore::for_reading(f.gallery.to_str().ok_or(Refusal::Unqualified)?.to_owned());
        let owner =
            DocumentSession::new(store.clone(), f.root.join("locks"), 2, 2, Start::New { width: 64, height: 64 })
                .map_err(|_| Refusal::Busy)?;
        let stamp = owner.snapshot(owner.token().ok_or(Refusal::Stale)?).map_err(|_| Refusal::Stale)?.stamp;
        let target = PackageTarget::ReplaceConfirmed(f.path.clone());
        assert!(matches!(Review::capture(&target, stamp, &store, &f.scratch), Err(Refusal::OverwriteUnsupported)));
        assert!(!f.path.try_exists()?);
        Ok(())
    }

    #[cfg(feature = "core-adapter")]
    #[test]
    #[ignore = "requires a qualified local filesystem and real offscreen GPU"]
    fn real_package_reopens_before_and_after_fresh_publication() -> Result<(), Refusal> {
        use menrva_core::CanvasSession;
        let f = Fixture::new()?;
        let target = f.capture()?;
        target.qualify_local()?;
        let destination = Destination::new(f.path.clone()).map_err(|_| Refusal::Unqualified)?;
        let stage = StagedPackage::prepare(destination, &f.scratch).map_err(|_| Refusal::Unqualified)?;
        let session = CanvasSession::new(64, 64);
        assert!(session.prepare_offscreen());
        let result = session.export_package(stage.file().to_str().ok_or(Refusal::Unqualified)?.to_owned(), 59, None);
        session.release_canvas();
        result.map_err(|_| Refusal::InvalidPackage)?;
        let plan = Plan::copy(target, &stage)?;
        owner::validate(&plan.candidate.path)?;
        assert!(matches!(plan.publish(|| Ok(())), Outcome::Published { .. }));
        assert_eq!(fs::read(&f.path)?, fs::read(stage.file())?);
        owner::validate(&f.path)
    }
}
