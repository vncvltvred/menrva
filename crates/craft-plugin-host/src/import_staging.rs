//! Private, operation-owned source staging for Gallery imports. A platform provider receives an
//! absent leaf in a freshly reserved directory and may legitimately replace it by rename.
//! The resulting file is admitted only after a successful provider return. Unknown or changed
//! contents are never recursively removed. This is transient custody, not a durable sync journal.

use std::fs::{self, File};
use std::io::{self, Seek as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const SOURCE: &str = "source";

fn changed() -> io::Error {
    // i18n: literal — plugin protocol I/O diagnostic.
    io::Error::other("the private import stage changed")
}

#[cfg(not(any(unix, windows)))]
fn unsupported() -> io::Error {
    // i18n: literal — plugin protocol I/O diagnostic.
    io::Error::new(io::ErrorKind::Unsupported, "private import identity unavailable")
}

fn real_kind(meta: &fs::Metadata, directory: bool) -> io::Result<()> {
    if (directory && !meta.is_dir()) || (!directory && !meta.is_file()) {
        return Err(changed());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if meta.ino() == 0 {
            return Err(changed());
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(changed()); // FILE_ATTRIBUTE_REPARSE_POINT
        }
    }
    Ok(())
}

fn open_directory(path: &Path) -> io::Result<File> {
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags, open};
        Ok(File::from(open(
            path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )?))
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        // BACKUP_SEMANTICS | OPEN_REPARSE_POINT, normal share-delete access.
        File::options().read(true).custom_flags(0x0220_0000).open(path)
    }
    #[cfg(not(any(unix, windows)))]
    Err(unsupported())
}

struct Directory {
    path: PathBuf,
    identity: same_file::Handle,
}

impl Directory {
    fn from_open(path: PathBuf, file: File) -> io::Result<Self> {
        real_kind(&file.metadata()?, true)?;
        Ok(Self { path, identity: same_file::Handle::from_file(file)? })
    }

    fn open(path: &Path) -> io::Result<Self> {
        let pin = Self::from_open(path.to_path_buf(), open_directory(path)?)?;
        pin.verify()?;
        Ok(pin)
    }

    fn verify(&self) -> io::Result<()> {
        let current = open_directory(&self.path)?;
        real_kind(&current.metadata()?, true)?;
        if self.identity != same_file::Handle::from_file(current)? {
            return Err(changed());
        }
        Ok(())
    }

    fn create_child(&self, name: &str) -> io::Result<Self> {
        self.verify()?;
        let path = self.path.join(name);
        #[cfg(unix)]
        let file = {
            use rustix::fs::{Mode, OFlags, mkdirat, openat};
            mkdirat(self.identity.as_file(), name, Mode::from_bits_truncate(0o700))?;
            File::from(openat(
                self.identity.as_file(),
                name,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )?)
        };
        #[cfg(windows)]
        let file = {
            fs::create_dir(&path)?;
            open_directory(&path)?
        };
        #[cfg(not(any(unix, windows)))]
        let file: File = Err(unsupported())?;
        let pin = Self::from_open(path, file)?;
        self.verify()?;
        pin.verify()?;
        Ok(pin)
    }

    fn open_source(&self, create: bool) -> io::Result<File> {
        #[cfg(unix)]
        {
            use rustix::fs::{Mode, OFlags, openat};
            let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
            let (flags, mode) = if create {
                (flags | OFlags::RDWR | OFlags::EXCL | OFlags::CREATE, Mode::RUSR | Mode::WUSR)
            } else {
                (flags | OFlags::RDONLY, Mode::empty())
            };
            Ok(File::from(openat(self.identity.as_file(), SOURCE, flags, mode)?))
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt as _;
            self.verify()?;
            File::options()
                .read(true)
                .write(create)
                .create_new(create)
                .custom_flags(0x0020_0000)
                .open(self.path.join(SOURCE))
        }
        #[cfg(not(any(unix, windows)))]
        Err(unsupported())
    }

    fn remove_source(&self) -> io::Result<()> {
        #[cfg(unix)]
        {
            rustix::fs::unlinkat(self.identity.as_file(), SOURCE, rustix::fs::AtFlags::empty())?;
            Ok(())
        }
        #[cfg(windows)]
        {
            fs::remove_file(self.path.join(SOURCE))
        }
        #[cfg(not(any(unix, windows)))]
        Err(unsupported())
    }

    fn remove_empty_child(&self, name: &str) -> io::Result<()> {
        #[cfg(unix)]
        {
            rustix::fs::unlinkat(self.identity.as_file(), name, rustix::fs::AtFlags::REMOVEDIR)?;
            Ok(())
        }
        #[cfg(windows)]
        {
            fs::remove_dir(self.path.join(name))
        }
        #[cfg(not(any(unix, windows)))]
        Err(unsupported())
    }
}

#[derive(PartialEq, Eq)]
struct FileStamp {
    size: u64,
    modified: SystemTime,
    #[cfg(unix)]
    change: (i64, i64),
}

impl FileStamp {
    fn read(meta: &fs::Metadata) -> io::Result<Self> {
        real_kind(meta, false)?;
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt as _;
        Ok(Self {
            size: meta.len(),
            modified: meta.modified()?,
            #[cfg(unix)]
            change: (meta.ctime(), meta.ctime_nsec()),
        })
    }
}

struct OwnedSource {
    identity: same_file::Handle,
    stamp: FileStamp,
}

impl OwnedSource {
    fn capture(file: File) -> io::Result<Self> {
        let stamp = FileStamp::read(&file.metadata()?)?;
        Ok(Self { identity: same_file::Handle::from_file(file)?, stamp })
    }

    fn verify(&self, dir: &Directory) -> io::Result<()> {
        let current = dir.open_source(false)?;
        if self.stamp != FileStamp::read(&self.identity.as_file().metadata()?)?
            || self.stamp != FileStamp::read(&current.metadata()?)?
            || self.identity != same_file::Handle::from_file(current)?
        {
            return Err(changed());
        }
        Ok(())
    }
}

/// An exclusively reserved directory in the app's scratch space. The pathname of its source is
/// not a receipt until the actual opened file has been admitted.
pub(crate) struct PrivatePassing {
    root: Directory,
    dir: Directory,
    name: String,
    path: PathBuf,
    source: Option<OwnedSource>,
}

impl PrivatePassing {
    pub(crate) fn reserve(scratch: &Path) -> io::Result<Self> {
        fs::create_dir_all(scratch)?;
        let root = Directory::open(scratch)?;
        for _ in 0..32 {
            let name = format!(".import-{}", crate::folders::generation_token());
            match root.create_child(&name) {
                Ok(dir) => {
                    let path = dir.path.join(SOURCE);
                    return Ok(Self { root, dir, name, path, source: None });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        // i18n: literal — plugin protocol I/O diagnostic.
        Err(io::Error::new(io::ErrorKind::AlreadyExists, "no unused private import stage"))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    fn verify_directory(&self) -> io::Result<()> {
        self.root.verify()?;
        self.dir.verify()?;
        self.root.verify()
    }

    /// Do not hand a provider an existing file. Its read contract allows publishing by rename.
    pub(crate) fn absent_source(&self) -> io::Result<()> {
        self.verify_directory()?;
        match fs::symlink_metadata(&self.path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => self.verify_directory(),
            _ => Err(changed()),
        }
    }

    /// Called only after the actual provider reports successful completion.
    pub(crate) fn admit(&mut self) -> io::Result<()> {
        self.verify_directory()?;
        if self.source.is_some() {
            return Err(changed());
        }
        self.source = Some(OwnedSource::capture(self.dir.open_source(false)?)?);
        self.verify()
    }

    /// Direct bytes are written through an exclusively opened file, not a reusable pathname.
    pub(crate) fn write_bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.absent_source()?;
        if self.source.is_some() {
            return Err(changed());
        }
        let mut file = self.dir.open_source(true)?;
        let written = file.write_all(bytes);
        // Even on a write failure this is our actual opened file, so it can be cleaned if intact.
        self.source = Some(OwnedSource::capture(file)?);
        written?;
        self.verify()
    }

    pub(crate) fn verify(&self) -> io::Result<()> {
        self.verify_directory()?;
        self.source.as_ref().ok_or_else(changed)?.verify(&self.dir)?;
        self.verify_directory()
    }

    /// Fingerprint the already admitted open source, not a later occupant of its name.
    pub(crate) fn fingerprint(&self) -> io::Result<(u64, String)> {
        self.verify()?;
        let source = self.source.as_ref().ok_or_else(changed)?;
        let mut file = source.identity.as_file().try_clone()?;
        file.rewind()?;
        let fingerprint = crate::digest::reader_sha256(file)?;
        if fingerprint.0 != source.stamp.size {
            return Err(changed());
        }
        self.verify()?;
        Ok(fingerprint)
    }
}

impl Drop for PrivatePassing {
    fn drop(&mut self) {
        if self.verify_directory().is_err() {
            log::warn!("private import stage owner changed; leaving uncertain paths alone: {}", self.path.display());
            return;
        }
        // No admitted file on a producer failure means no authority to delete an unknown leaf,
        // partial, link or sibling. In every case remove only the verified named file, then an
        // empty verified directory. These are conservative checks, not atomic hostile-race CAS.
        if self.source.is_some() && (self.verify().is_err() || self.dir.remove_source().is_err()) {
            log::warn!("private import source retained: {}", self.path.display());
            return;
        }
        if self.verify_directory().is_ok() && self.root.remove_empty_child(&self.name).is_err() {
            log::warn!("private import directory retained: {}", self.dir.path.display());
        }
    }
}
