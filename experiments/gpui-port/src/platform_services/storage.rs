//! Worker-only path checks and an unpublished, privately staged package.
//! The caller must supply an existing application-private scratch directory.
use super::{admission::Error, paths::Destination};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

fn failure(e: io::Error) -> Error {
    Error::Storage(e.to_string())
}

pub fn regular(path: &Path, max_bytes: u64) -> Result<(), Error> {
    let meta = fs::symlink_metadata(path).map_err(failure)?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > max_bytes {
        return Err(Error::Unsupported);
    }
    Ok(())
}

/// Dropping a rejected or stale worker result cleans up only its own stage.
/// The host owns publication, overwrite consent and a durable save receipt.
#[derive(Debug)]
pub struct StagedPackage {
    directory: PathBuf,
    file: PathBuf,
    destination: Destination,
}

impl StagedPackage {
    pub fn file(&self) -> &Path {
        &self.file
    }
    pub fn destination(&self) -> &Path {
        self.destination.path()
    }

    pub(super) fn prepare(destination: Destination, private_root: &Path) -> Result<Self, Error> {
        let selected = destination.path();
        let parent = selected.parent().ok_or(Error::Unsupported)?;
        let scratch = private_root.canonicalize().map_err(failure)?;
        let parent = parent.canonicalize().map_err(failure)?;
        if !private_root.is_absolute() || !scratch.is_dir() || !parent.is_dir() || parent.starts_with(&scratch) {
            return Err(Error::Unsupported);
        }
        match fs::symlink_metadata(selected) {
            Ok(existing) if !existing.is_file() => return Err(Error::Unsupported),
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(failure(e)),
            _ => {}
        }

        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            builder.mode(0o700);
        }
        for _ in 0..32 {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let directory = scratch.join(format!("menrva-stage-{}-{id}", std::process::id()));
            match builder.create(&directory) {
                Ok(()) => {
                    let file = directory.join("artwork.procraft");
                    return Ok(Self { directory, file, destination });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(failure(e)),
            }
        }
        Err(Error::Busy)
    }
}

impl Drop for StagedPackage {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.file);
        let _ = fs::remove_dir(&self.directory);
    }
}

#[cfg(test)]
mod tests {
    use super::super::admission::{Gate, Revision, Stale};
    use super::*;

    #[test]
    fn stale_stage_is_cleaned_and_existing_destination_is_untouched() -> Result<(), Error> {
        let root = std::env::temp_dir().join(format!("menrva-stage-test-{}", std::process::id()));
        fs::create_dir(&root).map_err(failure)?;
        let private = root.join("private");
        fs::create_dir(&private).map_err(failure)?;
        let user = root.join("user.procraft");
        fs::write(&user, b"before").map_err(failure)?;
        let mut gate = Gate::default();
        let state = Revision::Canvas { session: 9, edits: 1, saved: None };
        let pending = gate.begin(state).ok_or(Error::Busy)?;
        let stage = StagedPackage::prepare(Destination::new(user.clone())?, &private)?;
        let path = stage.file().to_path_buf();
        fs::write(&path, b"stage").map_err(failure)?;
        regular(&path, 5)?;
        assert!(regular(&path, 4).is_err());
        assert!(regular(&private, 99).is_err());
        assert_eq!(stage.destination(), user);
        let held = pending.with(stage);
        gate.cancel();
        assert_eq!(held.finish(&gate, &state, |_| ()), Err(Stale));
        assert!(!path.try_exists().map_err(failure)?);
        assert_eq!(fs::read(&user).map_err(failure)?, b"before");
        assert!(StagedPackage::prepare(Destination::new(user.clone())?, &root).is_err());
        #[cfg(unix)]
        {
            let link = root.join("link.procraft");
            std::os::unix::fs::symlink(&user, &link).map_err(failure)?;
            assert!(regular(&link, 99).is_err());
            assert!(StagedPackage::prepare(Destination::new(link.clone())?, &private).is_err());
            fs::remove_file(link).map_err(failure)?;
        }
        fs::remove_file(user).map_err(failure)?;
        fs::remove_dir(private).map_err(failure)?;
        fs::remove_dir(root).map_err(failure)
    }
}
