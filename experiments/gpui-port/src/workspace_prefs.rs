//! The GPUI experiment's UI-only workspace preference, independently owned
//! from the shipping desktop's workspaces-v1 and general settings files.

use crate::layout::{Inspector, Layout, ShellLayout};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

const NAME: &str = "gpui-workspace.prefs";
const HEADER: &str = "menrva-gpui-workspace:1";
const LIMIT: usize = 256;
static LOCK: Mutex<()> = Mutex::new(());
static TEMP_NONCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub enum PrefsError {
    Io(io::Error),
    Invalid,
    UnsupportedVersion,
    Conflict,
}

impl From<io::Error> for PrefsError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl std::fmt::Display for PrefsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(err) => write!(f, "Workspace preference I/O: {err}"),
            Self::Invalid => f.write_str("Invalid workspace preference; saved file left untouched"),
            Self::UnsupportedVersion => {
                f.write_str("Unsupported workspace preference version; saved file left untouched")
            }
            Self::Conflict => f.write_str("Workspace preference changed; reload before saving"),
        }
    }
}

impl std::error::Error for PrefsError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreStatus {
    Missing,
    Exact,
    /// Unknown layout and/or inspector IDs were restored to safe defaults.
    /// The original bytes remain intact until a successful explicit save.
    Fallback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveOutcome {
    /// File and containing directory were synchronized.
    Synced,
    /// Rename succeeded, but directory sync could not be established.
    Published,
}

#[derive(Debug)]
pub struct WorkspacePrefs {
    directory: PathBuf,
    previous: Option<Vec<u8>>,
    state: ShellLayout,
    status: RestoreStatus,
}

fn inspector_key(inspector: Inspector) -> &'static str {
    match inspector {
        Inspector::Layers => "layers",
        Inspector::Colour => "colour",
        Inspector::Brush => "brush",
    }
}

fn encode(state: ShellLayout) -> Vec<u8> {
    format!("{HEADER}\nlayout={}\ninspector={}\n", state.layout.key(), inspector_key(state.inspector)).into_bytes()
}

fn identifier_valid(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn decode(bytes: &[u8]) -> Result<(ShellLayout, RestoreStatus), PrefsError> {
    if bytes.len() > LIMIT || !bytes.ends_with(b"\n") {
        return Err(PrefsError::Invalid);
    }
    let wire = std::str::from_utf8(bytes).map_err(|_| PrefsError::Invalid)?;
    let mut lines = wire.split_terminator('\n');
    match lines.next() {
        Some(HEADER) => {}
        Some(line) if line.starts_with("menrva-gpui-workspace:") => return Err(PrefsError::UnsupportedVersion),
        _ => return Err(PrefsError::Invalid),
    }
    let layout_key = lines
        .next()
        .and_then(|line| line.strip_prefix("layout="))
        .filter(|key| identifier_valid(key))
        .ok_or(PrefsError::Invalid)?;
    let inspector_key_value = lines
        .next()
        .and_then(|line| line.strip_prefix("inspector="))
        .filter(|key| identifier_valid(key))
        .ok_or(PrefsError::Invalid)?;
    if lines.next().is_some() {
        return Err(PrefsError::Invalid);
    }
    let layout = Layout::from_key(layout_key);
    let inspector = Inspector::ALL.into_iter().find(|&inspector| inspector_key(inspector) == inspector_key_value);
    let status = if layout.is_some() && inspector.is_some() { RestoreStatus::Exact } else { RestoreStatus::Fallback };
    Ok((
        ShellLayout { layout: layout.unwrap_or(Layout::Studio), inspector: inspector.unwrap_or(Inspector::Layers) },
        status,
    ))
}

fn read_bytes(path: &Path) -> Result<Option<Vec<u8>>, PrefsError> {
    // An explicit caller-owned, trusted application directory is required.
    // Reject accidental symlinks/nonregular targets; not an adversarial
    // filesystem traversal primitive.
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Err(PrefsError::Invalid),
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    }
    let file = File::open(path)?;
    let mut bytes = Vec::new();
    file.take((LIMIT + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT {
        return Err(PrefsError::Invalid);
    }
    Ok(Some(bytes))
}

struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// The final check is deliberately after staging and before rename. A failed
/// check or prepublication I/O leaves the last complete final file intact.
fn publish(
    directory: &Path,
    bytes: &[u8],
    check: impl FnOnce() -> Result<(), PrefsError>,
) -> Result<SaveOutcome, PrefsError> {
    let (mut file, temporary) = (0..32)
        .find_map(|_| {
            let nonce = TEMP_NONCE.fetch_add(1, Ordering::Relaxed);
            let path = directory.join(format!(".{NAME}.{}.{nonce}.tmp", std::process::id()));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => Some(Ok((file, Temporary(path)))),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => None,
                Err(err) => Some(Err(PrefsError::Io(err))),
            }
        })
        .ok_or_else(|| io::Error::new(io::ErrorKind::AlreadyExists, "Workspace staging names occupied"))??;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    check()?;
    fs::rename(&temporary.0, directory.join(NAME))?;
    // Do not report an already-visible commit as an uncommitted error if
    // the platform cannot sync directory metadata.
    #[cfg(unix)]
    if File::open(directory).and_then(|file| file.sync_all()).is_ok() {
        return Ok(SaveOutcome::Synced);
    }
    Ok(SaveOutcome::Published)
}

impl WorkspacePrefs {
    /// The caller supplies an existing (for writes), trusted application
    /// config directory. Loading is read-only and never repairs corruption.
    pub fn load(directory: &Path) -> Result<Self, PrefsError> {
        let previous = read_bytes(&directory.join(NAME))?;
        let (state, status) = match previous.as_deref() {
            Some(bytes) => decode(bytes)?,
            None => (ShellLayout::default(), RestoreStatus::Missing),
        };
        Ok(Self { directory: directory.to_owned(), previous, state, status })
    }

    pub const fn state(&self) -> ShellLayout {
        self.state
    }

    pub const fn status(&self) -> RestoreStatus {
        self.status
    }

    /// Call only for explicit preference changes. Process-local serialization
    /// plus exact previous-byte checks reject stale in-process windows. There
    /// is no cross-process lock; a single GPUI process must own writes.
    pub fn save(&mut self, state: ShellLayout) -> Result<SaveOutcome, PrefsError> {
        let _lock = LOCK.lock().map_err(|_| io::Error::other("Workspace preference lock poisoned"))?;
        let path = self.directory.join(NAME);
        let matches_previous = || {
            if read_bytes(&path)? == self.previous { Ok(()) } else { Err(PrefsError::Conflict) }
        };
        matches_previous()?;
        let bytes = encode(state);
        let outcome = publish(&self.directory, &bytes, matches_previous)?;
        self.previous = Some(bytes);
        self.state = state;
        self.status = RestoreStatus::Exact;
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);
    impl Fixture {
        fn make() -> io::Result<Self> {
            let path = std::env::temp_dir().join(format!(
                "menrva-gpui-prefs-test-{}-{}",
                std::process::id(),
                TEMP_NONCE.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path)?;
            Ok(Self(path))
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn all_presets_and_inspectors_roundtrip_on_disk() -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::make()?;
        let mut prefs = WorkspacePrefs::load(&fixture.0)?;
        assert_eq!(prefs.state(), ShellLayout::default());
        assert_eq!(prefs.status(), RestoreStatus::Missing);
        assert!(!fixture.0.join(NAME).exists());
        for layout in Layout::ALL {
            for inspector in Inspector::ALL {
                let state = ShellLayout { layout, inspector };
                prefs.save(state)?;
                let reread = WorkspacePrefs::load(&fixture.0)?;
                assert_eq!(reread.state(), state);
                assert_eq!(reread.status(), RestoreStatus::Exact);
                assert_eq!(fs::read(fixture.0.join(NAME))?, encode(state));
                assert_eq!(prefs.state(), state);
            }
        }
        Ok(())
    }

    #[test]
    fn unknown_identity_preserves_other_valid_field_and_raw_bytes() -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::make()?;
        let path = fixture.0.join(NAME);
        for (line, expected) in [
            (
                "layout=future-layout\ninspector=brush\n",
                ShellLayout { layout: Layout::Studio, inspector: Inspector::Brush },
            ),
            (
                "layout=animation\ninspector=future-inspector\n",
                ShellLayout { layout: Layout::Animation, inspector: Inspector::Layers },
            ),
        ] {
            let bytes = format!("{HEADER}\n{line}");
            fs::write(&path, &bytes)?;
            let loaded = WorkspacePrefs::load(&fixture.0)?;
            assert_eq!(loaded.status(), RestoreStatus::Fallback);
            assert_eq!(loaded.state(), expected);
            assert_eq!(fs::read(&path)?, bytes.as_bytes());
        }
        Ok(())
    }

    #[test]
    fn malformed_old_future_and_oversized_never_rewritten() -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::make()?;
        let path = fixture.0.join(NAME);
        let cases = [
            b"workspaces-v1\n".to_vec(),
            b"menrva-gpui-workspace:0\nlayout=studio\ninspector=layers\n".to_vec(),
            b"menrva-gpui-workspace:2\nlayout=studio\ninspector=layers\n".to_vec(),
            b"menrva-gpui-workspace:1\nlayout=studio\ninspector=layers".to_vec(),
            b"menrva-gpui-workspace:1\nlayout=studio\ninspector=layers\nlayout=color\n".to_vec(),
            b"menrva-gpui-workspace:1\nlayout=\ninspector=layers\n".to_vec(),
            b"\xff\n".to_vec(),
            vec![b'x'; LIMIT + 1],
        ];
        for bytes in cases {
            fs::write(&path, &bytes)?;
            assert!(WorkspacePrefs::load(&fixture.0).is_err());
            assert_eq!(fs::read(&path)?, bytes);
        }
        assert!(matches!(
            decode(b"menrva-gpui-workspace:2\nlayout=studio\ninspector=layers\n"),
            Err(PrefsError::UnsupportedVersion)
        ));
        Ok(())
    }

    #[test]
    fn unrelated_shipping_prefs_and_interrupted_stage_are_not_touched() -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::make()?;
        let shipping = fixture.0.join("workspaces-v1");
        let interrupted = fixture.0.join(".gpui-workspace.prefs.0.0.tmp");
        fs::write(&shipping, b"shipping data")?;
        fs::write(&interrupted, b"partial staging")?;
        let mut prefs = WorkspacePrefs::load(&fixture.0)?;
        assert_eq!(prefs.status(), RestoreStatus::Missing);
        prefs.save(ShellLayout::default())?;
        assert_eq!(fs::read(&shipping)?, b"shipping data");
        assert_eq!(fs::read(&interrupted)?, b"partial staging");
        assert_eq!(WorkspacePrefs::load(&fixture.0)?.status(), RestoreStatus::Exact);
        Ok(())
    }

    #[test]
    fn stale_window_and_external_corruption_cannot_replace_current_bytes() -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::make()?;
        let mut first = WorkspacePrefs::load(&fixture.0)?;
        let mut second = WorkspacePrefs::load(&fixture.0)?;
        let state = ShellLayout { layout: Layout::Colour, inspector: Inspector::Brush };
        first.save(state)?;
        assert!(matches!(second.save(ShellLayout::default()), Err(PrefsError::Conflict)));
        assert_eq!(second.status(), RestoreStatus::Missing);
        let path = fixture.0.join(NAME);
        assert_eq!(fs::read(&path)?, encode(state));
        fs::write(&path, b"future or corrupt")?;
        assert!(first.save(ShellLayout::default()).is_err());
        assert_eq!(first.state(), state);
        assert_eq!(fs::read(&path)?, b"future or corrupt");
        Ok(())
    }

    #[test]
    fn failed_prepublication_check_preserves_final_and_removes_owned_stage() -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::make()?;
        let state = ShellLayout { layout: Layout::Animation, inspector: Inspector::Colour };
        let path = fixture.0.join(NAME);
        fs::write(&path, encode(state))?;
        let result = publish(&fixture.0, &encode(ShellLayout::default()), || Err(PrefsError::Conflict));
        assert!(matches!(result, Err(PrefsError::Conflict)));
        assert_eq!(fs::read(&path)?, encode(state));
        assert_eq!(fs::read_dir(&fixture.0)?.count(), 1);
        Ok(())
    }

    #[test]
    fn missing_parent_and_nonregular_destinations_fail_without_publication() -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::make()?;
        let absent = fixture.0.join("absent");
        let mut prefs = WorkspacePrefs::load(&absent)?;
        assert_eq!(prefs.status(), RestoreStatus::Missing);
        assert!(prefs.save(ShellLayout::default()).is_err());
        assert!(!absent.exists());
        let path = fixture.0.join(NAME);
        fs::create_dir(&path)?;
        assert!(WorkspacePrefs::load(&fixture.0).is_err());
        assert!(path.is_dir());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn symlink_final_is_never_followed_or_replaced() -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::make()?;
        let target = fixture.0.join("other-owner");
        fs::write(&target, encode(ShellLayout::default()))?;
        let path = fixture.0.join(NAME);
        std::os::unix::fs::symlink(&target, &path)?;
        assert!(WorkspacePrefs::load(&fixture.0).is_err());
        assert!(fs::symlink_metadata(&path)?.is_symlink());
        assert_eq!(fs::read(&target)?, encode(ShellLayout::default()));
        Ok(())
    }
}
