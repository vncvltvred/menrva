//! The GPUI experiment's UI-only workspace preference, independently owned
//! from the shipping desktop's workspaces-v1 and general settings files.

use crate::{
    layout::{Inspector, Layout, Panel, ShellLayout},
    studio_theme::Theme,
    workspace_splitter::{DockSide, DockTarget, SizePreference, SizePreferences},
};
use std::{
    fmt::Write as _,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

const NAME: &str = "gpui-workspace.prefs";
const HEADER_V1: &str = "menrva-gpui-workspace:1";
const HEADER_V2: &str = "menrva-gpui-workspace:2";
const V1_LIMIT: usize = 256;
const LIMIT: usize = 32 * 1024;
const MAX_SIZE_ROWS: usize = Layout::ALL.len() * DockSide::ALL.len() * Panel::ALL.len();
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
    #[cfg(unix)]
    directory_receipt: Option<DirectoryReceipt>,
    previous: Option<Vec<u8>>,
    state: ShellLayout,
    selection: SelectionWire,
    customization: Customization,
    status: RestoreStatus,
}

fn inspector_key(inspector: Inspector) -> &'static str {
    match inspector {
        Inspector::Layers => "layers",
        Inspector::Colour => "colour",
        Inspector::Brush => "brush",
    }
}

/// Store the original known/unknown selection keys separately from the
/// resolved fallback. Saving theme or sizes must not normalize unrelated
/// selection data. Explicit layout save adopts canonical selected keys.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SelectionWire {
    layout: String,
    inspector: String,
}

impl SelectionWire {
    fn from_state(state: ShellLayout) -> Self {
        Self { layout: state.layout.key().to_owned(), inspector: inspector_key(state.inspector).to_owned() }
    }

    fn resolve(&self) -> (ShellLayout, RestoreStatus) {
        let layout = Layout::from_key(&self.layout);
        let inspector = Inspector::ALL.into_iter().find(|&inspector| inspector_key(inspector) == self.inspector);
        let status =
            if layout.is_some() && inspector.is_some() { RestoreStatus::Exact } else { RestoreStatus::Fallback };
        (
            ShellLayout { layout: layout.unwrap_or(Layout::Studio), inspector: inspector.unwrap_or(Inspector::Layers) },
            status,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Customization {
    /// None means no explicit GPUI theme preference; the shell chooses.
    theme: Option<Theme>,
    sizes: [SizePreferences; Layout::ALL.len()],
}

impl Default for Customization {
    fn default() -> Self {
        Self { theme: None, sizes: Layout::ALL.map(SizePreferences::new) }
    }
}

impl Customization {
    fn sizes(&self, layout: Layout) -> SizePreferences {
        self.sizes.iter().find(|sizes| sizes.layout == layout).copied().unwrap_or_else(|| SizePreferences::new(layout))
    }

    fn replace_sizes(&mut self, sizes: SizePreferences) -> Result<(), PrefsError> {
        for preference in sizes.entries() {
            validate_size(sizes.layout, preference)?;
        }
        let current =
            self.sizes.iter_mut().find(|current| current.layout == sizes.layout).ok_or(PrefsError::Invalid)?;
        *current = sizes;
        Ok(())
    }

    fn insert_size(&mut self, layout: Layout, preference: SizePreference) -> Result<(), PrefsError> {
        validate_size(layout, preference)?;
        let sizes = self.sizes.iter_mut().find(|sizes| sizes.layout == layout).ok_or(PrefsError::Invalid)?;
        if sizes.get(preference.target).is_some() {
            return Err(PrefsError::Invalid);
        }
        sizes.set(preference);
        Ok(())
    }
}

#[derive(Debug)]
struct Decoded {
    selection: SelectionWire,
    customization: Customization,
}

fn identifier_valid(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// Persisted semantic keys, independent of translated labels and element IDs.
fn panel_key(panel: Panel) -> &'static str {
    match panel {
        Panel::Tools => "tools",
        Panel::Layers => "layers",
        Panel::Colour => "colour",
        Panel::Brush => "brush",
        Panel::Actions => "actions",
        Panel::Adjustments => "adjustments",
        Panel::Reference => "reference",
        Panel::Guides => "guides",
        Panel::Animation => "animation",
        Panel::TextGraphic => "text-graphic",
        Panel::ModelTexture => "model-texture",
        Panel::ScientificStudy => "scientific-study",
        Panel::PaletteHistory => "palette-history",
        Panel::Library => "library",
        Panel::Files => "files",
        Panel::Settings => "settings",
    }
}

fn validate_size(layout: Layout, preference: SizePreference) -> Result<(), PrefsError> {
    let target = preference.target;
    // Only persist actual built-in dock identities, including all Studio
    // inspector variants; a Drawer or rail is not a saved splitter slot.
    let valid_dock = Inspector::ALL.into_iter().any(|inspector| {
        let plan = ShellLayout { layout, inspector }.plan(u32::MAX, u32::MAX);
        let dock = match target.side {
            DockSide::Left => plan.left,
            DockSide::Right => plan.right,
            DockSide::Bottom => plan.bottom,
        };
        dock.is_some_and(|dock| dock.panel == target.panel)
    });
    let valid_extent = match target.side {
        DockSide::Left | DockSide::Right => (160..=640).contains(&preference.extent),
        DockSide::Bottom => (48..=320).contains(&preference.extent),
    };
    if valid_dock && valid_extent { Ok(()) } else { Err(PrefsError::Invalid) }
}

fn encode(selection: &SelectionWire, customization: &Customization) -> Result<Vec<u8>, PrefsError> {
    let mut wire = format!(
        "{HEADER_V2}\nlayout={}\ninspector={}\ntheme={}\n",
        selection.layout,
        selection.inspector,
        customization.theme.map_or("none", Theme::key)
    );
    for sizes in &customization.sizes {
        for preference in sizes.entries() {
            validate_size(sizes.layout, preference)?;
            writeln!(
                wire,
                "size={}|{}|{}|{}",
                sizes.layout.key(),
                preference.target.side.key(),
                panel_key(preference.target.panel),
                preference.extent
            )
            .map_err(|_| PrefsError::Invalid)?;
        }
    }
    if wire.len() > LIMIT {
        return Err(PrefsError::Invalid);
    }
    Ok(wire.into_bytes())
}

fn decode_size(line: &str) -> Result<(Layout, SizePreference), PrefsError> {
    let mut fields = line.strip_prefix("size=").ok_or(PrefsError::Invalid)?.split('|');
    let layout = fields.next().and_then(Layout::from_key).ok_or(PrefsError::Invalid)?;
    let side_key = fields.next().ok_or(PrefsError::Invalid)?;
    let side = DockSide::ALL.into_iter().find(|side| side.key() == side_key).ok_or(PrefsError::Invalid)?;
    let panel_key_value = fields.next().ok_or(PrefsError::Invalid)?;
    let panel = Panel::ALL.into_iter().find(|&panel| panel_key(panel) == panel_key_value).ok_or(PrefsError::Invalid)?;
    let extent_token = fields.next().ok_or(PrefsError::Invalid)?;
    let extent: u32 = extent_token.parse().map_err(|_| PrefsError::Invalid)?;
    if fields.next().is_some() || extent_token != extent.to_string() {
        return Err(PrefsError::Invalid);
    }
    Ok((layout, SizePreference { target: DockTarget { side, panel }, extent }))
}

fn decode(bytes: &[u8]) -> Result<Decoded, PrefsError> {
    if bytes.len() > LIMIT || !bytes.ends_with(b"\n") {
        return Err(PrefsError::Invalid);
    }
    let wire = std::str::from_utf8(bytes).map_err(|_| PrefsError::Invalid)?;
    let mut lines = wire.split_terminator('\n');
    let v1 = match lines.next() {
        Some(HEADER_V1) if bytes.len() <= V1_LIMIT => true,
        Some(HEADER_V1) => return Err(PrefsError::Invalid),
        Some(HEADER_V2) => false,
        Some(line) if line.starts_with("menrva-gpui-workspace:") => return Err(PrefsError::UnsupportedVersion),
        _ => return Err(PrefsError::Invalid),
    };
    let selection = SelectionWire {
        layout: lines
            .next()
            .and_then(|line| line.strip_prefix("layout="))
            .filter(|key| identifier_valid(key))
            .ok_or(PrefsError::Invalid)?
            .to_owned(),
        inspector: lines
            .next()
            .and_then(|line| line.strip_prefix("inspector="))
            .filter(|key| identifier_valid(key))
            .ok_or(PrefsError::Invalid)?
            .to_owned(),
    };
    let mut customization = Customization::default();
    if v1 {
        if lines.next().is_some() {
            return Err(PrefsError::Invalid);
        }
    } else {
        let theme = lines.next().and_then(|line| line.strip_prefix("theme=")).ok_or(PrefsError::Invalid)?;
        customization.theme = match theme {
            "none" => None,
            key => Some(Theme::from_key(key).ok_or(PrefsError::Invalid)?),
        };
        for (index, line) in lines.enumerate() {
            if index >= MAX_SIZE_ROWS {
                return Err(PrefsError::Invalid);
            }
            let (layout, preference) = decode_size(line)?;
            customization.insert_size(layout, preference)?;
        }
    }
    Ok(Decoded { selection, customization })
}

/// A previously selected Unix directory must still identify the same
/// filesystem object, owner and permissions at publication. Exact file bytes
/// alone do not identify a directory (in particular when the preference is
/// absent). This rejects ordinary directory replacement, not adversarial
/// path races; callers still supply a trusted application directory.
#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DirectoryReceipt {
    device: u64,
    inode: u64,
    owner: u32,
    group: u32,
    mode: u32,
}

#[cfg(unix)]
fn directory_receipt(path: &Path) -> Result<Option<DirectoryReceipt>, PrefsError> {
    use std::os::unix::fs::MetadataExt;
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => Ok(Some(DirectoryReceipt {
            device: m.dev(),
            inode: m.ino(),
            owner: m.uid(),
            group: m.gid(),
            mode: m.mode(),
        })),
        Ok(_) => Err(PrefsError::Invalid),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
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
        #[cfg(unix)]
        let receipt = directory_receipt(directory)?;
        let previous = read_bytes(&directory.join(NAME))?;
        #[cfg(unix)]
        if directory_receipt(directory)? != receipt {
            return Err(PrefsError::Conflict);
        }
        let (selection, customization, status) = match previous.as_deref() {
            Some(bytes) => {
                let decoded = decode(bytes)?;
                let (_, status) = decoded.selection.resolve();
                (decoded.selection, decoded.customization, status)
            }
            None => {
                (SelectionWire::from_state(ShellLayout::default()), Customization::default(), RestoreStatus::Missing)
            }
        };
        let (state, _) = selection.resolve();
        Ok(Self {
            directory: directory.to_owned(),
            #[cfg(unix)]
            directory_receipt: receipt,
            previous,
            state,
            selection,
            customization,
            status,
        })
    }

    pub const fn state(&self) -> ShellLayout {
        self.state
    }

    pub const fn status(&self) -> RestoreStatus {
        self.status
    }

    pub const fn theme(&self) -> Option<Theme> {
        self.customization.theme
    }

    pub fn sizes(&self, layout: Layout) -> SizePreferences {
        self.customization.sizes(layout)
    }

    /// Call only on an explicit preference change. A simple workspace
    /// selection never replaces theme or per-layout sizing preferences.
    pub fn save(&mut self, state: ShellLayout) -> Result<SaveOutcome, PrefsError> {
        self.commit(SelectionWire::from_state(state), self.customization.clone())
    }

    /// Optional no-op-aware selection path for repeated UI actions. Unlike
    /// the existing explicit save API, None means no file was published.
    pub fn save_if_changed(&mut self, state: ShellLayout) -> Result<Option<SaveOutcome>, PrefsError> {
        self.commit_if_changed(SelectionWire::from_state(state), self.customization.clone())
    }

    /// Explicit theme choice (None removes that choice) only; keep selection
    /// keys and all saved dock sizes, including unrelated fallback identity.
    /// An unchanged choice returns Ok(None), not a fabricated sync receipt.
    pub fn save_theme(&mut self, theme: Option<Theme>) -> Result<Option<SaveOutcome>, PrefsError> {
        let mut customization = self.customization.clone();
        customization.theme = theme;
        self.commit_if_changed(self.selection.clone(), customization)
    }

    /// Replace exactly one preset's complete typed size book on a terminal
    /// resize/reset. All other presets, theme and selection remain intact.
    /// An empty book explicitly resets this preset only.
    pub fn save_sizes(&mut self, sizes: SizePreferences) -> Result<Option<SaveOutcome>, PrefsError> {
        let mut customization = self.customization.clone();
        customization.replace_sizes(sizes)?;
        self.commit_if_changed(self.selection.clone(), customization)
    }

    fn commit_if_changed(
        &mut self,
        selection: SelectionWire,
        customization: Customization,
    ) -> Result<Option<SaveOutcome>, PrefsError> {
        if selection == self.selection && customization == self.customization {
            // Even no-op UI choices must not claim a stale owner is current.
            let _lock = LOCK.lock().map_err(|_| io::Error::other("Workspace preference lock poisoned"))?;
            self.check_directory()?;
            if read_bytes(&self.directory.join(NAME))? != self.previous {
                return Err(PrefsError::Conflict);
            }
            return Ok(None);
        }
        self.commit(selection, customization).map(Some)
    }

    fn check_directory(&self) -> Result<(), PrefsError> {
        #[cfg(unix)]
        if directory_receipt(&self.directory)? != self.directory_receipt {
            return Err(PrefsError::Conflict);
        }
        Ok(())
    }

    /// Process-local serialization plus exact previous-byte checks reject
    /// stale windows. No cross-process lock: one GPUI process owns writes.
    fn commit(&mut self, selection: SelectionWire, customization: Customization) -> Result<SaveOutcome, PrefsError> {
        let bytes = encode(&selection, &customization)?;
        let _lock = LOCK.lock().map_err(|_| io::Error::other("Workspace preference lock poisoned"))?;
        let path = self.directory.join(NAME);
        let matches_previous = || {
            self.check_directory()?;
            if read_bytes(&path)? == self.previous { Ok(()) } else { Err(PrefsError::Conflict) }
        };
        matches_previous()?;
        let outcome = publish(&self.directory, &bytes, matches_previous)?;
        self.previous = Some(bytes);
        (self.state, self.status) = selection.resolve();
        self.selection = selection;
        self.customization = customization;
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
                assert_eq!(
                    fs::read(fixture.0.join(NAME))?,
                    encode(&SelectionWire::from_state(state), &Customization::default())?
                );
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
            let bytes = format!("{HEADER_V1}\n{line}");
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
            decode(b"menrva-gpui-workspace:3\nlayout=studio\ninspector=layers\n"),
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
        assert_eq!(fs::read(&path)?, encode(&SelectionWire::from_state(state), &Customization::default())?);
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
        fs::write(&path, encode(&SelectionWire::from_state(state), &Customization::default())?)?;
        let result = publish(
            &fixture.0,
            &encode(&SelectionWire::from_state(ShellLayout::default()), &Customization::default())?,
            || Err(PrefsError::Conflict),
        );
        assert!(matches!(result, Err(PrefsError::Conflict)));
        assert_eq!(fs::read(&path)?, encode(&SelectionWire::from_state(state), &Customization::default())?);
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
        fs::write(&target, encode(&SelectionWire::from_state(ShellLayout::default()), &Customization::default())?)?;
        let path = fixture.0.join(NAME);
        std::os::unix::fs::symlink(&target, &path)?;
        assert!(WorkspacePrefs::load(&fixture.0).is_err());
        assert!(fs::symlink_metadata(&path)?.is_symlink());
        assert_eq!(
            fs::read(&target)?,
            encode(&SelectionWire::from_state(ShellLayout::default()), &Customization::default())?
        );
        Ok(())
    }
    #[cfg(unix)]
    #[test]
    fn replaced_directory_is_not_a_preference_owner_even_with_identical_bytes() -> Result<(), Box<dyn std::error::Error>>
    {
        let fixture = Fixture::make()?;
        for existing in [false, true] {
            let chosen = fixture.0.join(if existing { "existing" } else { "missing" });
            let original = chosen.with_extension("original");
            fs::create_dir(&chosen)?;
            let state = ShellLayout::default();
            if existing {
                WorkspacePrefs::load(&chosen)?.save(state)?;
            }
            let before = read_bytes(&chosen.join(NAME))?;
            let mut prefs = WorkspacePrefs::load(&chosen)?;
            fs::rename(&chosen, &original)?;
            fs::create_dir(&chosen)?;
            if let Some(bytes) = &before {
                fs::write(chosen.join(NAME), bytes)?;
            }
            fs::write(chosen.join("unrelated"), b"another directory")?;
            assert!(matches!(prefs.save_if_changed(state), Err(PrefsError::Conflict)));
            assert!(matches!(prefs.save_theme(Some(Theme::NeutralLight)), Err(PrefsError::Conflict)));
            assert_eq!(read_bytes(&chosen.join(NAME))?, before);
            assert_eq!(read_bytes(&original.join(NAME))?, before);
            assert_eq!(fs::read(chosen.join("unrelated"))?, b"another directory");
            assert_eq!(fs::read_dir(&chosen)?.count(), 1 + usize::from(existing));
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn changed_directory_access_and_newly_created_parent_require_reload() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt;
        let fixture = Fixture::make()?;
        let chosen = fixture.0.join("chosen");
        let mut missing = WorkspacePrefs::load(&chosen)?;
        fs::create_dir(&chosen)?;
        assert!(matches!(missing.save_theme(Some(Theme::NeutralLight)), Err(PrefsError::Conflict)));
        fs::set_permissions(&chosen, fs::Permissions::from_mode(0o700))?;
        let mut prefs = WorkspacePrefs::load(&chosen)?;
        fs::set_permissions(&chosen, fs::Permissions::from_mode(0o755))?;
        assert!(matches!(prefs.save_theme(Some(Theme::NeutralLight)), Err(PrefsError::Conflict)));
        assert!(!chosen.join(NAME).exists());
        assert!(WorkspacePrefs::load(&chosen)?.save_theme(Some(Theme::NeutralLight))?.is_some());
        Ok(())
    }

    fn valid_size_book(layout: Layout) -> SizePreferences {
        let mut sizes = SizePreferences::new(layout);
        for inspector in Inspector::ALL {
            let plan = ShellLayout { layout, inspector }.plan(u32::MAX, u32::MAX);
            for (side, dock) in
                [(DockSide::Left, plan.left), (DockSide::Right, plan.right), (DockSide::Bottom, plan.bottom)]
            {
                if let Some(dock) = dock {
                    sizes.set(SizePreference {
                        target: DockTarget { side, panel: dock.panel },
                        extent: dock.extent + 16,
                    });
                }
            }
        }
        sizes
    }

    #[test]
    fn no_op_choices_preserve_v1_missing_and_stale_receipts() -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::make()?;
        let path = fixture.0.join(NAME);
        let mut missing = WorkspacePrefs::load(&fixture.0)?;
        assert_eq!(missing.save_theme(None)?, None);
        assert_eq!(missing.save_sizes(SizePreferences::new(Layout::Studio))?, None);
        assert_eq!(missing.save_if_changed(ShellLayout::default())?, None);
        assert!(!path.exists());
        let v1 = b"menrva-gpui-workspace:1\nlayout=studio\ninspector=layers\n";
        fs::write(&path, v1)?;
        let mut current = WorkspacePrefs::load(&fixture.0)?;
        assert_eq!(current.save_theme(None)?, None);
        assert_eq!(current.save_sizes(SizePreferences::new(Layout::Studio))?, None);
        assert_eq!(current.save_if_changed(ShellLayout::default())?, None);
        assert_eq!(fs::read(&path)?, v1);
        let mut stale = WorkspacePrefs::load(&fixture.0)?;
        assert!(current.save_theme(Some(Theme::NeutralDark))?.is_some());
        assert!(matches!(stale.save_theme(None), Err(PrefsError::Conflict)));
        assert!(matches!(stale.save_if_changed(ShellLayout::default()), Err(PrefsError::Conflict)));
        assert_eq!(WorkspacePrefs::load(&fixture.0)?.theme(), Some(Theme::NeutralDark));
        Ok(())
    }

    #[test]
    fn v1_restore_is_read_only_and_explicit_save_migrates_without_wiping() -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::make()?;
        let path = fixture.0.join(NAME);
        let v1 = b"menrva-gpui-workspace:1\nlayout=animation\ninspector=brush\n";
        fs::write(&path, v1)?;
        let mut prefs = WorkspacePrefs::load(&fixture.0)?;
        assert_eq!(prefs.state(), ShellLayout { layout: Layout::Animation, inspector: Inspector::Brush });
        assert_eq!(prefs.status(), RestoreStatus::Exact);
        assert_eq!(prefs.theme(), None);
        assert!(Layout::ALL.into_iter().all(|layout| prefs.sizes(layout).entries().next().is_none()));
        assert_eq!(fs::read(&path)?, v1);
        prefs.save_theme(Some(Theme::NeutralLight))?;
        assert!(fs::read(&path)?.starts_with(HEADER_V2.as_bytes()));
        let loaded = WorkspacePrefs::load(&fixture.0)?;
        assert_eq!(loaded.state(), prefs.state());
        assert_eq!(loaded.theme(), Some(Theme::NeutralLight));
        Ok(())
    }

    #[test]
    fn all_ten_size_books_and_theme_survive_simple_and_targeted_saves() -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::make()?;
        let mut prefs = WorkspacePrefs::load(&fixture.0)?;
        for layout in Layout::ALL {
            prefs.save_sizes(valid_size_book(layout))?;
        }
        prefs.save_theme(Some(Theme::NeutralDark))?;
        for layout in Layout::ALL {
            let state = ShellLayout { layout, inspector: Inspector::Colour };
            prefs.save(state)?;
            let loaded = WorkspacePrefs::load(&fixture.0)?;
            assert_eq!(loaded.state(), state);
            assert_eq!(loaded.theme(), Some(Theme::NeutralDark));
            for other in Layout::ALL {
                assert_eq!(loaded.sizes(other), valid_size_book(other));
            }
        }
        let path = fixture.0.join(NAME);
        let bytes = fs::read(&path)?;
        let decoded = decode(&bytes)?;
        assert_eq!(encode(&decoded.selection, &decoded.customization)?, bytes);
        prefs.save_sizes(SizePreferences::new(Layout::Studio))?;
        prefs.save_theme(None)?;
        let loaded = WorkspacePrefs::load(&fixture.0)?;
        assert_eq!(loaded.theme(), None);
        assert_eq!(loaded.sizes(Layout::Studio), SizePreferences::new(Layout::Studio));
        for other in Layout::ALL.into_iter().filter(|layout| *layout != Layout::Studio) {
            assert_eq!(loaded.sizes(other), valid_size_book(other));
        }
        Ok(())
    }

    #[test]
    fn customization_preserves_unknown_selection_identity_until_explicit_selection()
    -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::make()?;
        let path = fixture.0.join(NAME);
        let v1 = b"menrva-gpui-workspace:1\nlayout=future-layout\ninspector=brush\n";
        fs::write(&path, v1)?;
        let mut prefs = WorkspacePrefs::load(&fixture.0)?;
        prefs.save_theme(Some(Theme::NeutralLight))?;
        prefs.save_sizes(valid_size_book(Layout::Colour))?;
        let mut loaded = WorkspacePrefs::load(&fixture.0)?;
        assert_eq!(loaded.status(), RestoreStatus::Fallback);
        assert_eq!(loaded.state(), ShellLayout { layout: Layout::Studio, inspector: Inspector::Brush });
        assert_eq!(loaded.theme(), Some(Theme::NeutralLight));
        assert_eq!(loaded.sizes(Layout::Colour), valid_size_book(Layout::Colour));
        let bytes = fs::read(&path)?;
        assert!(std::str::from_utf8(&bytes)?.contains("layout=future-layout\n"));
        loaded.save(ShellLayout { layout: Layout::Studio, inspector: Inspector::Brush })?;
        assert_eq!(loaded.status(), RestoreStatus::Exact);
        assert_eq!(loaded.theme(), Some(Theme::NeutralLight));
        assert_eq!(loaded.sizes(Layout::Colour), valid_size_book(Layout::Colour));
        Ok(())
    }

    #[test]
    fn v2_rejects_duplicate_unknown_noncanonical_and_out_of_range_rows() -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::make()?;
        let path = fixture.0.join(NAME);
        let prefix = format!("{HEADER_V2}\nlayout=studio\ninspector=layers\ntheme=none\n");
        let rows = [
            "size=studio|right|layers|320\nsize=studio|right|layers|320\n",
            "size=future|right|layers|320\n",
            "size=studio|floating|layers|320\n",
            "size=studio|right|unknown|320\n",
            "size=studio|left|layers|320\n",
            "size=canvas-focus|right|layers|320\n",
            "size=studio|right|tools|320\n",
            "size=studio|right|layers|0\n",
            "size=studio|right|layers|641\n",
            "size=animation|bottom|animation|47\n",
            "size=animation|bottom|animation|321\n",
            "size=studio|right|layers|+320\n",
            "size=studio|right|layers|0320\n",
            "size=studio|right|layers|4294967296\n",
            "size=studio|right|layers|320|extra\n",
            "theme=neutral-light\n",
            "unrecognized=data\n",
        ];
        for row in rows {
            let bytes = format!("{prefix}{row}");
            fs::write(&path, &bytes)?;
            assert!(WorkspacePrefs::load(&fixture.0).is_err());
            assert_eq!(fs::read(&path)?, bytes.as_bytes());
        }
        let unknown_theme = format!("{HEADER_V2}\nlayout=studio\ninspector=layers\ntheme=future-theme\n");
        fs::write(&path, &unknown_theme)?;
        assert!(WorkspacePrefs::load(&fixture.0).is_err());
        assert_eq!(fs::read(&path)?, unknown_theme.as_bytes());
        let over_rows = prefix.clone() + &"size=studio|right|layers|320\n".repeat(MAX_SIZE_ROWS + 1);
        assert!(decode(over_rows.as_bytes()).is_err());
        let over_v1 = format!("{HEADER_V1}\nlayout={}\ninspector=layers\n", "a".repeat(V1_LIMIT));
        assert!(decode(over_v1.as_bytes()).is_err());
        Ok(())
    }

    #[test]
    fn invalid_typed_sizes_and_conflicting_customization_never_replace_bytes() -> Result<(), Box<dyn std::error::Error>>
    {
        let fixture = Fixture::make()?;
        let path = fixture.0.join(NAME);
        let mut first = WorkspacePrefs::load(&fixture.0)?;
        first.save_theme(Some(Theme::NeutralLight))?;
        let before = fs::read(&path)?;
        let mut invalid = SizePreferences::new(Layout::Studio);
        invalid.set(SizePreference { target: DockTarget { side: DockSide::Right, panel: Panel::Layers }, extent: 0 });
        assert!(first.save_sizes(invalid).is_err());
        assert_eq!(fs::read(&path)?, before);
        assert_eq!(first.theme(), Some(Theme::NeutralLight));
        let mut stale = WorkspacePrefs::load(&fixture.0)?;
        first.save_sizes(valid_size_book(Layout::LayersComposite))?;
        let after = fs::read(&path)?;
        assert!(matches!(stale.save_theme(Some(Theme::NeutralDark)), Err(PrefsError::Conflict)));
        assert_eq!(stale.theme(), Some(Theme::NeutralLight));
        assert_eq!(fs::read(&path)?, after);
        let loaded = WorkspacePrefs::load(&fixture.0)?;
        assert_eq!(loaded.sizes(Layout::LayersComposite), valid_size_book(Layout::LayersComposite));
        assert_eq!(loaded.theme(), Some(Theme::NeutralLight));
        Ok(())
    }

    #[test]
    fn v2_failed_publication_keeps_customization_atomic_and_staging_clean() -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::make()?;
        let path = fixture.0.join(NAME);
        let mut prefs = WorkspacePrefs::load(&fixture.0)?;
        prefs.save_sizes(valid_size_book(Layout::Animation))?;
        let before = fs::read(&path)?;
        let mut next = prefs.customization.clone();
        next.theme = Some(Theme::NeutralLight);
        next.replace_sizes(valid_size_book(Layout::Studio))?;
        let changed = encode(&prefs.selection, &next)?;
        assert_ne!(changed, before);
        assert!(matches!(publish(&fixture.0, &changed, || Err(PrefsError::Conflict)), Err(PrefsError::Conflict)));
        assert_eq!(fs::read(&path)?, before);
        assert_eq!(fs::read_dir(&fixture.0)?.count(), 1);
        let loaded = WorkspacePrefs::load(&fixture.0)?;
        assert_eq!(loaded.theme(), None);
        assert_eq!(loaded.sizes(Layout::Animation), valid_size_book(Layout::Animation));
        assert_eq!(loaded.sizes(Layout::Studio), SizePreferences::new(Layout::Studio));
        Ok(())
    }
}
