//! Artworks on disk: new, open (ProCraft packages, PSDs and PNGs), save as .procraft, export,
//! and asking before unsaved changes are lost.

use menrva_core::tr;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use menrva_core::{
    CanvasPreset, CanvasSession, KeptGestures, ModelFile, PagesOutcome, PsdOutcome, ThumbnailImage, export_file_name,
    import_pages, import_psd, preset_height, preset_width,
};
use rfd::{FileDialog, MessageDialog, MessageLevel};

use crate::ui::Interface;

/// What an artwork is shared as (the Actions panel's Share tab): written to a file the user picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// The layered package, as .procraft or with the other app's extension.
    Procraft,
    Package,
    Psd,
    Ora,
    Pdf,
    Png,
    Jpeg,
    Tiff,
    /// Each layer a page, or a PNG file in a folder.
    LayersPdf,
    LayerPngs,
    /// The current and picked layers, each a PNG file in a folder.
    ChosenLayerPngs,
    /// A model: as an OBJ zipped with its material file and textures, or as a USDZ; as shown, as
    /// a PNG, a JPEG or a TIFF; its texture sets, a PNG each in a folder.
    ModelObj,
    ModelUsdz,
    ModelRender,
    ModelJpeg,
    ModelTiff,
    ModelTextures,
    ModelArtwork,
    /// A plugin's artwork, its shapes kept.
    Svg,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::Procraft | Format::ModelArtwork => "Menrva",
            Format::Package => "Procreate",
            Format::Psd => "PSD",
            Format::Ora => "OpenRaster",
            Format::Pdf | Format::LayersPdf => "PDF",
            Format::Png | Format::LayerPngs | Format::ChosenLayerPngs | Format::ModelRender | Format::ModelTextures => {
                "PNG"
            }
            Format::Tiff | Format::ModelTiff => "TIFF",
            Format::Jpeg | Format::ModelJpeg => "JPEG",
            Format::ModelObj => "OBJ",
            Format::ModelUsdz => "USDZ",
            Format::Svg => "SVG",
        }
    }

    /// A layered package: its file's name has underscores for spaces.
    fn package(self) -> bool {
        matches!(self, Format::Procraft | Format::Package | Format::ModelArtwork)
    }

    fn extension(self) -> &'static str {
        match self {
            Format::Procraft | Format::ModelArtwork => "procraft",
            Format::Package => "procreate",
            Format::Psd => "psd",
            Format::Ora => "ora",
            Format::Pdf | Format::LayersPdf => "pdf",
            Format::Png | Format::LayerPngs | Format::ChosenLayerPngs | Format::ModelRender | Format::ModelTextures => {
                "png"
            }
            Format::Tiff | Format::ModelTiff => "tiff",
            Format::Jpeg | Format::ModelJpeg => "jpg",
            Format::ModelObj => "zip",
            Format::Svg => "svg",
            Format::ModelUsdz => "usdz",
        }
    }
}

/// One data root per process. All gallery, preferences, caches and open-artwork locks
/// must resolve to the same root before any of them are opened.
static APP_DATA_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

fn candidate_app_dirs() -> (PathBuf, PathBuf) {
    // Keep exactly the old platform base and fallback; only the fresh install's leaf changes.
    let home = || std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let (base, legacy, current) = if cfg!(windows) {
        (std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(home), "ProCraft", "Menrva")
    } else if cfg!(target_os = "macos") {
        (home().join("Library/Application Support"), "ProCraft", "Menrva")
    } else {
        (
            std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share")),
            "procraft",
            "menrva",
        )
    };
    (base.join(legacy), base.join(current))
}

/// A dangling link, a file or an inaccessible root is not an absent installation.
fn existing_data_dir(dir: &Path) -> std::io::Result<bool> {
    use std::io::{Error, ErrorKind};
    let at = |e: Error| Error::new(e.kind(), format!("{}: {e}", dir.display()));
    match std::fs::symlink_metadata(dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(at(e)),
        Ok(_) => (),
    }
    if !std::fs::metadata(dir).map_err(at)?.is_dir() {
        return Err(Error::new(ErrorKind::InvalidData, format!("{} is not a directory", dir.display())));
    }
    Ok(true)
}

/// A brand change is not an artwork move: reuse an existing root in place, preserving
/// its locks, absolute paths and every file. Never merge or hide two distinct roots.
fn choose_app_dir(legacy: &Path, current: &Path) -> std::io::Result<PathBuf> {
    use std::io::{Error, ErrorKind};
    match (existing_data_dir(legacy)?, existing_data_dir(current)?) {
        (false, _) => Ok(current.to_owned()),
        (true, false) => Ok(legacy.to_owned()),
        (true, true) => {
            if std::fs::canonicalize(legacy)? == std::fs::canonicalize(current)? {
                // Two names for the same physical root: keep the existing lexical path.
                return Ok(legacy.to_owned());
            }
            Err(Error::new(
                ErrorKind::AlreadyExists,
                format!(
                    "Two different application data folders exist:\n{}\n{}\nNeither has been modified. Close other copies of the app and resolve which data folder to retain before starting Menrva.",
                    legacy.display(),
                    current.display()
                ),
            ))
        }
    }
}

/// Run once, before the language preference or startup log is opened. No data is moved,
/// deleted, copied or created by root selection itself.
pub(crate) fn init_app_dir() -> std::io::Result<()> {
    if cfg!(test) || APP_DATA_DIR.get().is_some() {
        return Ok(());
    }
    let (legacy, current) = candidate_app_dirs();
    let selected = choose_app_dir(&legacy, &current)?;
    let _ = APP_DATA_DIR.set(selected);
    Ok(())
}

/// Where the app keeps what it keeps between runs (palettes and the like): the platform's place
/// for an app's data, either the existing compatible root or the fresh Menrva root.
pub fn app_dir() -> PathBuf {
    // (a test's own: the files of the app installed here are its user's)
    if cfg!(test) {
        return std::env::temp_dir().join(format!("menrva-desktop-tests-{}", std::process::id()));
    }
    if let Some(root) = APP_DATA_DIR.get() {
        root.clone()
    } else {
        eprintln!("Menrva: application data directory has not been selected; refusing to open data");
        std::process::exit(2)
    }
}

/// Shows a passing message with an OK button.
pub fn say(text: &str) {
    message().set_level(MessageLevel::Info).set_title(tr("Menrva")).set_description(text).show();
}

/// Whether the file at `path` holds brushes, by its name (a zip by what it holds): ours (a brush,
/// a set or a library) or another app's.
pub fn is_brush_file(path: &Path) -> bool {
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    ["brush", "brushset", "brushlibrary"].contains(&extension.as_str())
        || menrva_core::OTHER_BRUSH_EXTENSIONS.contains(&extension.as_str())
        // a brush or a set sent on as a plain zip (told by its names, not read whole)
        || (extension == "zip"
            && menrva_core::zip_file_kind(path.to_string_lossy().into_owned()) == menrva_core::ZipKind::Brushes)
}

/// Where brush files given while no canvas is open wait for one.
pub fn pending_brushes_dir() -> PathBuf {
    app_dir().join("pending-brushes")
}

/// Brush files given while no canvas is open, kept until one opens; says so, and says when any
/// couldn't be kept (the disk full, say): their brushes won't come in.
pub fn keep_pending_brushes(paths: &[PathBuf]) {
    let lost = keep_pending_in(&pending_brushes_dir(), paths);
    if lost < paths.len() {
        say(tr("Brushes will be added to the library when a canvas opens."));
    }
    match lost {
        0 => {}
        1 => tell(tr("Can't import"), tr("A file couldn't be imported.")),
        lost => {
            tell(tr("Can't import"), &menrva_core::trf("{0} files couldn't be imported.", &[("0", &lost)]));
        }
    }
}

/// Copies the brush files `paths` into folder `dir` under their own names, after a number that keeps
/// their order, each whole or not at all; how many couldn't be.
fn keep_pending_in(dir: &Path, paths: &[PathBuf]) -> usize {
    if let Err(e) = std::fs::create_dir_all(dir) {
        log::warn!("making the folder of brushes waiting for a canvas: {e}");
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let lost = paths.iter().enumerate().filter(|(i, path)| {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let kept = copy_whole(path, &dir.join(format!("{stamp}-{i}-{name}")));
        if let Err(e) = &kept {
            log::warn!("keeping a brush file until a canvas opens: {e}");
        }
        kept.is_err()
    });
    lost.count()
}

/// The brush files kept while no canvas was open, oldest first, each with its own name, to be
/// read where they are and then taken out of the folder.
pub fn take_pending_brushes() -> Vec<crate::library::BrushFileIn> {
    let Ok(read) = std::fs::read_dir(pending_brushes_dir()) else { return Vec::new() };
    let mut paths: Vec<PathBuf> = read.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    paths
        .into_iter()
        .filter_map(|path| {
            let kept = path.file_name()?.to_string_lossy().into_owned();
            // the name it came with, after the stamp and the number
            let name = kept.splitn(3, '-').nth(2).unwrap_or(&kept).to_owned();
            Some(crate::library::BrushFileIn { path, name, taken: true })
        })
        .collect()
}

/// Shows a message with an OK button; it reaches the log and the terminal as well, for a system
/// with no way of showing it.
pub fn tell(title: &str, text: &str) {
    log::error!("{title}: {text}");
    eprintln!("{title}: {text}");
    if cfg!(target_os = "linux") && !has_program("zenity") {
        // what shows the app's dialogs on Linux isn't there: the first that is of the others
        let shown = other_dialogs(title, text).iter().any(|(program, args)| {
            std::process::Command::new(program).args(args).status().is_ok_and(|done| done.success())
        });
        if shown {
            return;
        }
    }
    message().set_level(MessageLevel::Error).set_title(title).set_description(text).show();
}

/// Whether `program` can be run here.
fn has_program(program: &str) -> bool {
    std::process::Command::new(program)
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok()
}

/// The programs that can show a message where the app's own dialogs can't, in the order to try
/// them, each with its arguments.
fn other_dialogs(title: &str, text: &str) -> [(&'static str, Vec<String>); 3] {
    let (title, text) = (title.to_owned(), text.to_owned());
    [
        ("kdialog", vec!["--title".to_owned(), title.clone(), "--error".to_owned(), text.clone()]),
        ("xmessage", vec!["-center".to_owned(), format!("{title}\n\n{text}")]),
        ("notify-send", vec!["--urgency=critical".to_owned(), title, text]),
    ]
}

/// Files being written on threads of their own (exports, shares, Save As): since when, whether
/// from the artwork open (which takes no input meanwhile, so nothing the export would end is
/// started), and the thread, waited for before the app ends so none is cut short. And what they
/// had to say, shown on the window's thread (some systems show dialogs only from there).
type Writing = (std::time::Instant, bool, std::thread::JoinHandle<()>);
static WRITING: std::sync::Mutex<Vec<Writing>> = std::sync::Mutex::new(Vec::new());
static TOLD: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// Runs `write` on a thread of its own, among those the app waits for as it ends; `from_canvas`
/// when it writes the artwork open.
pub fn write_meanwhile(from_canvas: bool, write: impl FnOnce() + Send + 'static) {
    let started = std::thread::spawn(write);
    let mut writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    writing.retain(|(.., w)| !w.is_finished());
    writing.push((std::time::Instant::now(), from_canvas, started));
}

/// Whether a file is still being written.
pub fn still_writing() -> bool {
    WRITING.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(.., w)| !w.is_finished())
}

/// Since when the artwork open has been written, if it still is.
pub fn exporting_since() -> Option<std::time::Instant> {
    let writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    writing.iter().filter(|(_, from_canvas, w)| *from_canvas && !w.is_finished()).map(|(since, ..)| *since).min()
}

/// Keeps `session`'s brushes on a thread of their own (a library with many brushes brought in is
/// tens of megabytes), among the writes the app waits for as it ends: closed meanwhile, the
/// library is written whole, not cut short and left as it was before.
pub fn keep_brushes_meanwhile(session: &Arc<menrva_core::CanvasSession>) {
    let kept = Arc::clone(session);
    let thread = std::thread::Builder::new().name("procraft-keep-brushes".to_owned());
    match thread.spawn(move || keep_brushes(&kept)) {
        Ok(started) => {
            let mut writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
            writing.retain(|(.., w)| !w.is_finished());
            writing.push((std::time::Instant::now(), false, started));
        }
        Err(e) => {
            log::warn!("keeping the brushes on a thread of their own: {e}");
            keep_brushes(session);
        }
    }
}

/// Waits for the files still being written.
pub fn finish_writing() {
    let writing = std::mem::take(&mut *WRITING.lock().unwrap_or_else(|e| e.into_inner()));
    for (.., w) in writing {
        let _ = w.join();
    }
}

/// A message from a thread of its own (writing, reading), to show on the window's
/// ([`tell_what_was_told`]).
pub fn tell_later(title: &str, text: &str) {
    TOLD.lock().unwrap_or_else(|e| e.into_inner()).push((title.to_owned(), text.to_owned()));
}

/// Opens the brush library in `session`, saying so if it couldn't be read ([`open_brushes_in`]).
pub fn open_brushes(session: &CanvasSession) {
    let text = match open_brushes_in(session, Path::new(&brushes_dir())) {
        BrushesRead::Read => return,
        BrushesRead::Aside(kept) => menrva_core::trf(
            "The brush library couldn't be read, so the one Menrva comes with is in its place. What was there is kept in {0}.",
            &[("0", &kept.display())],
        ),
        BrushesRead::Empty => {
            tr("The brush library couldn't be read, so the one Menrva comes with is in its place.").to_owned()
        }
        BrushesRead::Left => tr("The brush library can't be read right now, so the one Menrva comes with is shown. \
             Yours stays as it is, and changes made to this one aren't kept. Open an artwork again to try once more.")
        .to_owned(),
    };
    tell_later(tr("Can't open the brush library"), &text);
}

/// How the brush library was read.
#[derive(Debug, PartialEq)]
enum BrushesRead {
    /// As it was kept, or a first start with none.
    Read,
    /// It is damaged (as a power cut can leave its file): set aside as this file, the shipped one in
    /// its place.
    Aside(PathBuf),
    /// It had nothing in it: the shipped one is in its place.
    Empty,
    /// It can't be read just now: left as it is, the shipped one only standing in for it.
    Left,
}

/// Opens the brush library in folder `dir` in `session`.
fn open_brushes_in(session: &CanvasSession, dir: &Path) -> BrushesRead {
    let set_aside = || -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
        let paths = entries.flatten().map(|e| e.path());
        let aside = |p: &PathBuf| {
            p.file_name().is_some_and(|n| {
                let name = n.to_string_lossy();
                name.contains(".unreadable") && !name.starts_with("libraries.")
            })
        };
        paths.filter(aside).collect()
    };
    // (none there: a first start)
    let (there, before) = (dir.join("library.json").is_file(), set_aside());
    if session.open_brushes(dir.to_string_lossy().into_owned()) {
        return BrushesRead::Read;
    }
    if session.brushes_stand_in() {
        return BrushesRead::Left;
    }
    match set_aside().into_iter().find(|p| !before.contains(p)) {
        Some(kept) => BrushesRead::Aside(kept),
        None if there => BrushesRead::Empty,
        None => BrushesRead::Read,
    }
}

/// Keeps `session`'s brushes in their folder. One that can't (the disk full, say) is told once,
/// from the window's thread, and not again until they are kept once more (that those standing in for
/// the person's own aren't was told as they were opened).
pub fn keep_brushes(session: &menrva_core::CanvasSession) {
    static FAILING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if session.keep_brushes(brushes_dir()) {
        FAILING.store(false, std::sync::atomic::Ordering::Relaxed);
    } else if !session.brushes_stand_in() && !FAILING.swap(true, std::sync::atomic::Ordering::Relaxed) {
        tell_later(
            tr("Can't keep the brushes"),
            tr("The brush library couldn't be kept. The disk may be full: brushes brought in or changed \
             since are lost when Menrva closes, unless some room is made."),
        );
    }
}

/// Shows the messages the writing threads left.
pub fn tell_what_was_told() {
    let told = std::mem::take(&mut *TOLD.lock().unwrap_or_else(|e| e.into_inner()));
    for (title, text) in told {
        tell(&title, &text);
    }
}

/// Asks where to keep a file called `name` (ending `extension`, a `kind` of file) and writes
/// `bytes` there.
pub fn save_file(bytes: &[u8], name: &str, extension: &str, kind: &str) {
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || " _-".contains(c) { c } else { '_' }).collect();
    let safe = if safe.trim().is_empty() { "Brush".to_owned() } else { safe };
    let Some(path) = dialog()
        .set_title(menrva_core::trf("Share {0}", &[("0", &kind)]))
        .add_filter(kind, &[extension])
        .set_file_name(format!("{safe}.{extension}"))
        .save_file()
    else {
        return;
    };
    // The exact path chosen in this picker, without changing its suffix. No other
    // byte export (including one with the same stem) owns this operation's stage.
    if let Err(e) = stage_selected_byte_export(ExportTarget::chosen(path), bytes).and_then(StagedByteExport::publish) {
        tell(tr("Can't share"), &e.to_string());
    }
}

/// A sound the user picks (titled `title`): a WAV file, read whole, with its name.
pub fn pick_sound(title: &str) -> Option<(Vec<u8>, String)> {
    let path = dialog().set_title(title).add_filter(tr("Sounds"), &["wav", "wave"]).pick_file()?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match std::fs::read(&path) {
        Ok(bytes) => Some((bytes, name)),
        Err(_) => {
            say(tr("This file could not be read."));
            None
        }
    }
}

/// A folder the user picks (titled `title`) for a plugin's folder control: where it is, and its
/// name.
pub fn pick_plugin_folder(title: &str) -> Option<(String, String)> {
    let path = dialog().set_title(title).pick_folder()?;
    let name =
        path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
    Some((path.to_string_lossy().into_owned(), name))
}

/// A picture the user picks (titled `title`), a PNG or a JPEG, read whole, with its name.
pub fn pick_control_picture(title: &str) -> Option<(Vec<u8>, String)> {
    let path = dialog().set_title(title).add_filter(tr("Pictures"), &["png", "jpg", "jpeg"]).pick_file()?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match std::fs::read(&path) {
        Ok(bytes) => Some((bytes, name)),
        Err(_) => {
            say(tr("This file could not be read."));
            None
        }
    }
}

/// A file the user picks (titled `title`), read whole, with its name.
/// A file the user picks, and its name; none if they pick none.
pub fn pick_path(title: &str) -> Option<(PathBuf, String)> {
    let path = dialog().set_title(title).pick_file()?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Some((path, name))
}

pub fn pick_file(title: &str) -> Option<(Vec<u8>, String)> {
    let path = dialog().set_title(title).pick_file()?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match std::fs::read(&path) {
        Ok(bytes) => Some((bytes, name)),
        Err(_) => {
            say(tr("This file could not be read."));
            None
        }
    }
}

/// Says the canvas holds no more layers, and how many it holds.
pub fn no_room(session: &CanvasSession) {
    tell(tr("No room"), &no_room_said(session));
}

/// [`no_room`], shown once the window's thread looks next.
pub fn no_room_later(session: &CanvasSession) {
    tell_later(tr("No room"), &no_room_said(session));
}

fn no_room_said(session: &CanvasSession) -> String {
    menrva_core::trf("This canvas holds at most {0} layers.", &[("0", &session.layer_stats().maximum)])
}

/// The brush library as this run has it: held for it, or a copy of another run's.
fn brushes_held() -> &'static crate::held_artwork::Brushes {
    static HELD: std::sync::OnceLock<crate::held_artwork::Brushes> = std::sync::OnceLock::new();
    HELD.get_or_init(|| {
        let (dir, locks) = (app_dir().join("brushes"), crate::held_artwork::locks());
        crate::held_artwork::Brushes::take(dir, &locks, &std::env::temp_dir())
    })
}

/// Where the brush library, the brushes' choices and their sliders are kept.
pub fn brushes_dir() -> String {
    brushes_held().dir.to_string_lossy().into_owned()
}

/// Brushes were brought in or changed: said once that they won't stay, where another ProCraft has the
/// brush library.
pub fn brushes_changed() {
    static TOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if brushes_held().copied && !TOLD.swap(true, std::sync::atomic::Ordering::Relaxed) {
        tell_later(
            tr("Can't keep the brushes"),
            tr("The brush library is open in another Menrva window. Brushes brought in or changed here are \
                gone once this window closes."),
        );
    }
}

/// The gesture settings kept: a line for each switch (`EYEDROPPER.HOLD true`) and each page's
/// delay (`EYEDROPPER.delay 0.4`).
pub fn kept_gestures() -> KeptGestures {
    let mut kept = KeptGestures::default();
    let text = crate::kept_files::read("gestures").unwrap_or_default();
    for line in text.lines() {
        let Some((name, value)) = line.split_once(' ') else { continue };
        if name.ends_with(".delay") {
            if let Ok(v) = value.parse() {
                kept.delays.insert(name.to_owned(), v);
            }
        } else if let Ok(v) = value.parse() {
            kept.switches.insert(name.to_owned(), v);
        }
    }
    // (every one of them, those never kept as they come: what is changed here is told by it)
    let all = menrva_core::GestureSettings::new(kept.clone()).kept();
    crate::kept_files::hold_lines("gestures", gesture_lines(&all));
    kept
}

pub fn keep_gestures(kept: &KeptGestures) {
    crate::kept_files::keep_lines("gestures", &gesture_lines(kept));
}

/// `kept` as the `gestures` file holds them, a line each.
fn gesture_lines(kept: &KeptGestures) -> String {
    let mut lines: Vec<String> = kept.switches.iter().map(|(name, on)| format!("{name} {on}")).collect();
    lines.extend(kept.delays.iter().map(|(name, s)| format!("{name} {s}")));
    lines.sort();
    lines.join("\n") + "\n"
}

/// The QuickMenu's buttons kept, as the core writes them.
pub fn kept_quick_menu() -> Option<String> {
    crate::kept_files::read("quick_menu").map(|s| s.trim().to_owned())
}

/// The QuickMenu's menus and which is active, as the core writes them (with none, the one kept
/// before there were several, by [`kept_quick_menu`]).
pub fn kept_quick_menus() -> (Option<String>, usize) {
    let menus = crate::kept_files::read("quick_menus");
    let active = crate::kept_files::read("quick_menu_active");
    (menus, active.and_then(|s| s.trim().parse().ok()).unwrap_or(0))
}

pub fn keep_quick_menus(saved: &str, active: usize) {
    crate::kept_files::keep("quick_menus", saved);
    crate::kept_files::keep("quick_menu_active", &active.to_string());
}

/// Writes `bytes` to the file `path` whole or not at all (the core's [`menrva_core::write_whole`]).
pub fn write_whole(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    menrva_core::write_whole(path, bytes)
}

/// The file `from` copied to `to` whole or not at all: beside it first, then renamed over it, so
/// a copy cut short (the disk full) leaves nothing (or what was there) rather than a file that
/// looks made.
pub fn copy_whole(from: &Path, to: &Path) -> std::io::Result<()> {
    let staged = StagedExport::single(ExportTarget::chosen(to.to_path_buf()))?;
    std::fs::copy(from, staged.single_path()?)?;
    staged.publish()
}

/// A new artwork as `preset` says: its size, DPI, background and colour profile.
pub fn new_from_preset(preset: &CanvasPreset) -> Arc<CanvasSession> {
    let rgb = [16, 8, 0].map(|shift| ((preset.background >> shift) & 0xFF) as f32 / 255.0).to_vec();
    let (w, h) = (preset_width(preset.clone()), preset_height(preset.clone()));
    let session = CanvasSession::new_custom(w, h, preset.dpi, rgb, !preset.background_hidden, String::new());
    session.set_new_profile(preset.profile.clone());
    session
}

/// The time-lapse settings `preset` gives a new artwork, kept in its folder `dir` before it opens.
pub fn keep_preset_time_lapse(preset: &CanvasPreset, dir: &str) {
    menrva_core::TimeLapse::new(dir.to_owned()).set_settings(menrva_core::TimeLapseSettings {
        resolution: preset.time_lapse_resolution,
        quality: preset.time_lapse_quality,
        hevc: preset.time_lapse_hevc,
    });
}

/// Test the same first-publication owner used by the desktop window and the tablets.
#[cfg(test)]
pub(crate) fn await_initial_artwork(session: &Arc<CanvasSession>, dir: &str) {
    Arc::clone(session).start_autosave(dir.to_owned());
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while session.edits_saved() != Some(session.edits()) && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    session.stop_autosave();
    assert_eq!(session.edits_saved(), Some(session.edits()), "first artwork publication");
    assert!(Path::new(dir).join("artwork.json").is_file());
}

/// A colour profile the user picks (an .icc file), added to those a canvas can be in; its name, or
/// none (said so) if it isn't one.
pub fn import_profile() -> Option<String> {
    let path = dialog().set_title(tr("Import")).add_filter(tr("Color profiles"), &["icc", "icm"]).pick_file()?;
    let name = std::fs::read(path).ok().and_then(menrva_core::import_profile);
    if name.is_none() {
        tell(tr("Can't import"), tr("This file isn't a color profile."));
    }
    name
}

/// What a plugin file's name ends with: `.craft-plugin`, the names the other Craft apps gave it
/// (read as the same), and ProCraft's old one.
const PLUGIN_EXTENSIONS: [&str; 4] = ["craft-plugin", "procraft-plugin", "tooncraft-plugin", "procraftplugin"];

/// Whether the file at `path` is a plugin, by its name.
pub fn is_plugin_file(path: &Path) -> bool {
    // (the format's every name, and the old one from before the hyphen)
    path.extension().is_some_and(|e| PLUGIN_EXTENSIONS.iter().any(|ext| e.eq_ignore_ascii_case(ext)))
}

/// A plugin file the user picks.
pub fn pick_plugin() -> Option<PathBuf> {
    dialog().set_title(tr("Import")).add_filter(tr("Menrva plugins"), &PLUGIN_EXTENSIONS).pick_file()
}

/// A picture the user picks (PNG, JPEG, WebP, GIF, BMP or TIFF), to make a new artwork of
/// ([`picture_artwork`]).
pub fn pick_picture() -> Option<PathBuf> {
    dialog()
        .set_title(tr("Photo"))
        .add_filter(tr("Pictures"), &["png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff"])
        .pick_file()
}

/// The picture at `path` as a new one-layer artwork its size, named after the file; why not if
/// it can't be read.
pub fn picture_artwork(path: &Path) -> Result<Arc<CanvasSession>, String> {
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let picture = menrva_core::open_upright(path).map_err(|e| e.to_string())?;
    let rgba = picture.to_rgba8();
    let image = ThumbnailImage { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() };
    Ok(CanvasSession::from_image(image, name))
}

/// What a model to paint on can be: an OBJ, a USD (packaged or not), or a zip holding one with
/// its files.
const MODEL_EXTENSIONS: [&str; 5] = ["obj", "usdz", "usdc", "usda", "usd"];

/// The actual model format, including the model named in a ZIP's bounded
/// central directory. A brush/palette/whole artwork ZIP is not a model
/// source merely because its extension is .zip.
fn model_extension(path: &Path) -> Option<String> {
    let ext = extension_of(path);
    if ext == "zip" {
        if let menrva_core::ZipKind::Model { name } = menrva_core::zip_file_kind(path.to_string_lossy().into_owned()) {
            let inner = extension_of(Path::new(&name));
            return MODEL_EXTENSIONS.contains(&inner.as_str()).then_some(inner);
        }
        return None;
    }
    MODEL_EXTENSIONS.contains(&ext.as_str()).then_some(ext)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImportSource {
    Model { pictures: bool, libraries: bool },
    MaterialLibrary,
    Picture,
    Artwork,
}

/// The existing model owner accepts external pictures except for USDZ,
/// whose images are packed, and accepts external material libraries only
/// for OBJ. Ordinary pictures also stand independently as artworks.
pub(crate) fn import_source(path: &Path) -> ImportSource {
    if let Some(ext) = model_extension(path) {
        return ImportSource::Model { pictures: ext != "usdz", libraries: ext == "obj" };
    }
    match extension_of(path).as_str() {
        "mtl" => ImportSource::MaterialLibrary,
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tif" | "tiff" => ImportSource::Picture,
        _ => ImportSource::Artwork,
    }
}

fn extension_of(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// What a palette's file can be: Swatches, Adobe Swatch Exchange and Photoshop's colour swatches.
const PALETTE_EXTENSIONS: [&str; 3] = ["swatches", "ase", "aco"];

/// Whether `path` is a palette's file, by its recognized extension or actual ZIP contents.
pub fn is_palette_file(path: &Path) -> bool {
    let extension = extension_of(path);
    PALETTE_EXTENSIONS.contains(&extension.as_str())
        || (extension == "zip"
            && menrva_core::zip_file_kind(path.to_string_lossy().into_owned()) == menrva_core::ZipKind::Swatches)
}

/// The files the gallery's Import brings in, as the user picks them: an artwork or a model (as
/// [`pick_artwork`] takes), palettes and brushes.
pub fn pick_import() -> Option<Vec<PathBuf>> {
    let brushes: Vec<&str> =
        ["brush", "brushset", "brushlibrary"].into_iter().chain(menrva_core::OTHER_BRUSH_EXTENSIONS).collect();
    let more: Vec<&str> = PALETTE_EXTENSIONS.into_iter().chain(brushes).collect();
    pick_artwork_files(&more)
}

/// Artworks, models and the files with extensions `more`, as the user picks them.
pub fn pick_artwork_files(more: &[&str]) -> Option<Vec<PathBuf>> {
    let artworks = [
        "procraft",
        "procreate",
        "pcbak",
        "ora",
        "psd",
        "psb",
        "pdf",
        "png",
        "obj",
        "usdz",
        "usdc",
        "usda",
        "usd",
        "zip",
        "mtl",
        "jpg",
        "jpeg",
        "webp",
        "gif",
        "bmp",
        "tif",
        "tiff",
    ];
    let all: Vec<&str> = artworks.iter().chain(more).copied().collect();
    dialog().set_title(tr("Import")).add_filter(tr("Artworks and models"), &all).pick_files()
}

/// The artwork in the files `paths` (picked, or dropped on the gallery): a layered package, a
/// PSD, a PDF, a picture as a one-layer artwork, or a model to paint on with the other files
/// beside it.
pub fn open_artwork_files(paths: Vec<PathBuf>) -> Option<(Arc<CanvasSession>, Option<PathBuf>)> {
    // A planned model job contains exactly one root and explicit
    // compatible companions. This worker also refuses a malformed caller
    // instead of opening only its first file or swallowing another artwork.
    let sources: Vec<_> = paths.iter().map(|p| import_source(p)).collect();
    if let Some((i, ImportSource::Model { pictures, libraries })) =
        sources.iter().copied().enumerate().find(|(_, k)| matches!(k, ImportSource::Model { .. }))
    {
        if sources.iter().copied().enumerate().any(|(j, k)| {
            let compatible = match k {
                ImportSource::Picture => pictures,
                ImportSource::MaterialLibrary => libraries,
                _ => false,
            };
            j != i && !compatible
        }) {
            tell_later(
                tr("Can't open the model"),
                tr("Select exactly one model with only its compatible companion files."),
            );
            return None;
        }
        return open_model(paths.get(i)?, &paths)
            .map(|s| (s, None))
            .map_err(|e| tell_later(tr("Can't open the model"), &e))
            .ok();
    }
    if paths.len() != 1 || sources.first() == Some(&ImportSource::MaterialLibrary) {
        if !paths.is_empty() {
            tell_later(
                tr("Can't open the file"),
                tr("An artwork import job must have one artwork; a material library requires its OBJ model."),
            );
        }
        return None;
    }
    let path = paths.into_iter().next()?;
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // An explicitly selected ORA has one layered-raster owner. Do not
    // reclassify a malformed .ora as a model or another compatible package.
    if extension == "ora" {
        return menrva_core::openraster::open(&path, &name)
            .map(|s| (s, None))
            .map_err(|e| tell_later(tr("Can't open OpenRaster"), &e))
            .ok();
    }
    // a model's artwork opens from where it is unpacked, and is kept as any new artwork is
    if menrva_core::zip_file_kind(path.to_string_lossy().into_owned()) == menrva_core::ZipKind::ModelArtwork {
        let opened = open_model_artwork(&path).map(|s| (s, None));
        return opened.map_err(|e| tell_later(tr("Can't open the model"), &e)).ok();
    }
    let opened = match extension.as_str() {
        "psd" | "psb" => open_psd(&path, &name),
        "pdf" => open_pdf(&path, &name),
        "png" => menrva_core::tagged_png::open(&path, &name),
        "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tif" | "tiff" => menrva_core::open_upright(&path)
            .map(|picture| {
                let rgba = picture.to_rgba8();
                let image = ThumbnailImage { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() };
                CanvasSession::from_image(image, name)
            })
            .map_err(|e| e.to_string()),
        _ => CanvasSession::open_package(path.to_string_lossy().into_owned()).map_err(|e| e.to_string()),
    };
    // a package brings its time-lapse too
    // A ZIP which reached and successfully opened the layered-package
    // decoder is also its original time-lapse source. Raw model ZIPs and
    // whole model artworks already returned through their own routes.
    let package = matches!(extension.as_str(), "procraft" | "procreate" | "zip").then_some(path);
    opened.map(|s| (s, package)).map_err(|e| tell_later(tr("Can't open the file"), &e)).ok()
}

/// The model's artwork in file `path`, unpacked beside the other things opened from files.
fn open_model_artwork(path: &Path) -> Result<Arc<CanvasSession>, String> {
    let work = std::env::temp_dir().join(format!("procraft-model-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let dir = work.to_string_lossy().into_owned();
    if !menrva_core::unpack_model_artwork(path.to_string_lossy().into_owned(), dir.clone()) {
        return Err(tr("This file can't be opened.").to_owned());
    }
    let opened = CanvasSession::open(dir).map_err(|e| e.to_string());
    // its layers' files read before their folder goes (they are read as the canvas is made)
    if let Ok(session) = &opened {
        session.hold_opened_files();
    }
    let _ = std::fs::remove_dir_all(&work);
    opened
}

/// The PDF in file `path` as a new artwork named `name`: each page a layer ("Page 1" at the
/// bottom), drawn on white at 300 dpi and fitted to the first page's size, with Page Assist on.
fn open_pdf(path: &Path, name: &str) -> Result<Arc<CanvasSession>, String> {
    let work = std::env::temp_dir().join(format!("procraft-pdf-{}", std::process::id()));
    let (pages, artwork) = (work.join("pages"), work.join("artwork"));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&pages).map_err(|e| e.to_string())?;
    let unreadable = || tr("This PDF can't be opened.").to_owned();
    let opened = crate::pdf::draw_pages(path, &pages)
        .map_err(|e| {
            log::error!("drawing a PDF's pages: {e}");
            if e.to_string() == crate::pdf::NO_POPPLER { tr(crate::pdf::NO_POPPLER).to_owned() } else { unreadable() }
        })
        .and_then(|(count, w, h)| {
            let dir = artwork.to_string_lossy().into_owned();
            match import_pages(
                pages.to_string_lossy().into_owned(),
                count,
                w,
                h,
                crate::pdf::DPI,
                dir.clone(),
                name.to_owned(),
            ) {
                PagesOutcome::Imported => CanvasSession::open(dir).map_err(|e| e.to_string()).inspect(|s| {
                    // its layers' files read before their folder goes
                    s.hold_opened_files();
                }),
                PagesOutcome::TooManyPages { most } => Err(menrva_core::trf(
                    "This PDF has more pages than a canvas its size can hold as layers ({0}).",
                    &[("0", &most)],
                )),
                PagesOutcome::Unreadable => Err(unreadable()),
            }
        });
    // the session holds what it read
    let _ = std::fs::remove_dir_all(&work);
    opened
}

/// The model in file `path` to paint on, with the other files `picked` along with it; its own
/// textures in its texture sets.
fn open_model(path: &Path, picked: &[PathBuf]) -> Result<Arc<CanvasSession>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let file_name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut names = std::collections::HashSet::new();
    let files = picked
        .iter()
        .filter(|p| p.as_path() != path)
        .map(|p| {
            let name = file_name(p);
            // The shared model resolver compares companion base names ignoring
            // case. Distinct chosen files with the same name must not silently
            // choose the first one. Read every explicitly selected input or fail.
            if name.is_empty() || !names.insert(name.to_lowercase()) {
                return Err(
                    tr("Two selected model companion files have the same name, or a file has no name.").to_owned()
                );
            }
            let bytes = std::fs::read(p)
                .map_err(|e| menrva_core::trf("Can't read companion file {0}: {1}", &[("0", &name), ("1", &e)]))?;
            Ok(ModelFile { name, bytes })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).filter(|n| !n.trim().is_empty());
    let session = CanvasSession::open_model(bytes, file_name(path), files, name.unwrap_or_default(), 0)
        .map_err(|e| e.to_string())?;
    session.load_model_textures();
    Ok(session)
}

/// A PSD made an artwork in a folder of its own, then opened from there.
fn open_psd(path: &Path, name: &str) -> Result<Arc<CanvasSession>, String> {
    let dir = std::env::temp_dir().join(format!("procraft-psd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let outcome = import_psd(path.to_string_lossy().into_owned(), dir.to_string_lossy().into_owned(), name.to_owned());
    let opened = match outcome {
        PsdOutcome::Imported => {
            CanvasSession::open(dir.to_string_lossy().into_owned()).map_err(|e| e.to_string()).inspect(|s| {
                // its layers' files read before their folder goes (they are read as the canvas is made)
                s.hold_opened_files();
            })
        }
        PsdOutcome::TooManyLayers { most } => {
            Err(menrva_core::trf("It has more layers than a canvas its size holds ({0}).", &[("0", &most)]))
        }
        PsdOutcome::TooLarge => Err(tr("Its canvas is larger than this computer can hold.").into()),
        // The parser admits bitmap, indexed, Lab and 32-bit samples. Use
        // the established translated mobile refusal for the kinds it cannot read.
        PsdOutcome::Unsupported => Err(tr("This kind of PSD can't be opened.").into()),
        PsdOutcome::Unreadable => Err(tr("It isn't a PSD, or it's damaged.").into()),
    };
    // the opened artwork holds its layers' files by now
    let _ = std::fs::remove_dir_all(&dir);
    opened
}

/// A picture's pixels (in `bytes`: a PNG, JPEG, WebP, GIF, BMP or TIFF) as 0xAARRGGBB, for its
/// colours; none if it isn't one.
pub fn picture_pixels(bytes: &[u8]) -> Option<Vec<u32>> {
    let rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
    let argb = |&[r, g, b, a]: &[u8; 4]| u32::from(a) << 24 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
    Some(rgba.as_raw().as_chunks::<4>().0.iter().map(argb).collect())
}

/// Maximum decoded pixels for the opt-in perceptual palette tool.
const PALETTE_PIXELS_MAX: u64 = 32_000_000;
const PALETTE_ENCODED_MAX: usize = 128 * 1024 * 1024;

fn palette_dimensions_allowed((w, h): (u32, u32)) -> bool {
    w > 0 && h > 0 && u64::from(w) * u64::from(h) <= PALETTE_PIXELS_MAX
}

/// Borrow the first classic TIFF IFD's ICC bytes from the immutable input.
/// `None` means malformed metadata; `Some(None)` means genuinely untagged.
/// image 0.25.10's TIFF profile accessor hides errors caused by its pixel
/// buffer budget (even a valid profile on a 1×1 image becomes untagged).
fn tiff_palette_icc(bytes: &[u8]) -> Option<Option<&[u8]>> {
    let little = match bytes.get(..4)? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let short = |v: &[u8]| {
        let v: [u8; 2] = v.try_into().ok()?;
        Some(if little { u16::from_le_bytes(v) } else { u16::from_be_bytes(v) })
    };
    let long = |v: &[u8]| {
        let v: [u8; 4] = v.try_into().ok()?;
        usize::try_from(if little { u32::from_le_bytes(v) } else { u32::from_be_bytes(v) }).ok()
    };
    let ifd = long(bytes.get(4..8)?)?;
    if ifd < 8 {
        return None;
    }
    let start = ifd.checked_add(2)?;
    let count = usize::from(short(bytes.get(ifd..start)?)?);
    let end = start.checked_add(count.checked_mul(12)?)?;
    let directory_end = end.checked_add(4)?;
    bytes.get(ifd..directory_end)?;
    let mut profile = None;
    for entry in bytes.get(start..end)?.chunks_exact(12) {
        if short(entry.get(..2)?)? != 34675 {
            continue;
        }
        // ICC bytes may be UNDEFINED (as our exporter writes) or BYTE
        // (as image's TIFF encoder writes). Reject duplicate/ambiguous tags.
        if profile.is_some() || !matches!(short(entry.get(2..4)?)?, 1 | 7) {
            return None;
        }
        let size = long(entry.get(4..8)?)?;
        // Same admitted profile byte bounds as the strict core RGB parser.
        if !(132..=1024 * 1024).contains(&size) {
            return None;
        }
        let offset = long(entry.get(8..12)?)?;
        let limit = offset.checked_add(size)?;
        if offset < 8 || (offset < directory_end && ifd < limit) {
            return None;
        }
        profile = Some(bytes.get(offset..limit)?);
    }
    Some(profile)
}

/// Opt-in perceptual-palette source: original dimensions, interpreted
/// straight sRGB code/alpha. Samples and ICC come from the same immutable
/// image and first image directory; no implicit resize or subsampling. Ordinary
/// untagged RGB interpretations and the legacy alpha cutoff stay intact.
pub fn picture_pixels_bounded(bytes: &[u8]) -> Result<Vec<u32>, String> {
    use image::ImageDecoder as _;
    use menrva_core::PaletteImageColorError;
    let too_large =
        || tr("Image exceeds the perceptual palette size limit (32 million pixels or 128 MiB encoded).").to_owned();
    let unreadable = || tr("This picture can't be read.").to_owned();
    let unsupported =
        || tr("The embedded color profile cannot be converted to sRGB for a perceptual palette.").to_owned();
    if bytes.len() > PALETTE_ENCODED_MAX {
        return Err(too_large());
    }
    let mut reader =
        image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|_| unreadable())?;
    let format = reader.format();
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(32_000_000);
    limits.max_image_height = Some(32_000_000);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().map_err(|_| unreadable())?;
    let dims = decoder.dimensions();
    if !palette_dimensions_allowed(dims) {
        return Err(too_large());
    }
    // Retain ImageReader::decode's actual decoded-buffer reservation
    // before passing this same decoder to DynamicImage::from_decoder.
    limits.reserve(decoder.total_bytes()).map_err(|_| too_large())?;
    decoder.set_limits(limits).map_err(|_| unreadable())?;
    let icc = if format == Some(image::ImageFormat::Tiff) {
        tiff_palette_icc(bytes).ok_or_else(unsupported)?.map(std::borrow::Cow::Borrowed)
    } else {
        decoder.icc_profile().map_err(|_| unsupported())?.map(std::borrow::Cow::Owned)
    };
    let picture = image::DynamicImage::from_decoder(decoder).map_err(|_| unreadable())?;
    if (picture.width(), picture.height()) != dims {
        return Err(unreadable());
    }
    // PNG, WebP and GIF yield unassociated RGB/alpha; JPEG has no
    // alpha. Do not promote another alpha-bearing codec's interpreted
    // bytes through a nonlinear attached profile without that proof.
    let straight_alpha_verified =
        matches!(format, Some(image::ImageFormat::Png | image::ImageFormat::WebP | image::ImageFormat::Gif));
    let rgba = menrva_core::palette_image_srgb(picture, icc.as_deref(), straight_alpha_verified).map_err(|e| match e {
        PaletteImageColorError::UnsupportedProfile => unsupported(),
        PaletteImageColorError::UnverifiedStraightAlpha => tr("This tagged picture has unverified straight alpha. Export a straight-alpha sRGB PNG before extracting a perceptual palette.").to_owned(),
        PaletteImageColorError::InvalidImage => unreadable(),
        PaletteImageColorError::TooLarge => too_large(),
    })?;
    if !palette_dimensions_allowed(rgba.dimensions()) || rgba.dimensions() != dims {
        return Err(too_large());
    }
    let argb = |&[r, g, b, a]: &[u8; 4]| u32::from(a) << 24 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
    Ok(rgba.as_raw().as_chunks::<4>().0.iter().map(argb).collect())
}

#[cfg(test)]
mod perceptual_palette_decode_tests {
    use super::*;
    use menrva_engine::{icc::icc, profile::Profile};

    fn tagged_rgba(pixels: &[[u8; 4]], profile: Option<&[u8]>) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut info = png::Info::with_size(pixels.len() as u32, 1);
        info.color_type = png::ColorType::Rgba;
        info.bit_depth = png::BitDepth::Eight;
        info.icc_profile = profile.map(std::borrow::Cow::Borrowed);
        {
            let mut writer = png::Encoder::with_info(&mut bytes, info).unwrap().write_header().unwrap();
            writer.write_image_data(pixels.as_flattened()).unwrap();
        }
        bytes
    }

    #[test]
    fn perceptual_palette_tagged_rgb_exact_bytes_and_alpha_profile_boundary() {
        let raw = [[128, 160, 80, 255], [255, 128, 0, 129], [0, 255, 0, 128], [0, 0, 255, 0], [64, 128, 192, 255]];
        let srgb = icc(Profile::Srgb);
        let p3 = icc(Profile::DisplayP3);
        let nominal = vec![0xFF80A050, 0x81FF8000, 0x8000FF00, 0x000000FF, 0xFF4080C0];
        for profile in [None, Some(srgb.as_slice())] {
            assert_eq!(picture_pixels_bounded(&tagged_rgba(&raw, profile)).unwrap(), nominal);
        }
        let wide = tagged_rgba(&raw, Some(&p3));
        assert_eq!(picture_pixels(&wide).unwrap(), nominal);
        // Independent fixed-point ICC D50 matrix/TRC and target half-code
        // thresholds. These are interpreted sRGB bytes, not input codes.
        assert_eq!(
            picture_pixels_bounded(&wide).unwrap(),
            [0xFF77A143, 0x81FF7700, 0x8000FF00, 0x000000FF, 0xFF2082C5]
        );
        // Actual custom RGB matrix profile with exactly same display name,
        // valid header and tag sizes; swap its R/G primary column tags.
        // The profile's white stays the same, while its device red/green
        // coordinates intentionally mean something different.
        let mut custom = p3.clone();
        let count = u32::from_be_bytes(custom[128..132].try_into().unwrap()) as usize;
        let tag = |sig: &[u8; 4]| (0..count).map(|i| 132 + 12 * i).find(|&at| &custom[at..at + 4] == sig).unwrap();
        let (red, green) = (tag(b"rXYZ"), tag(b"gXYZ"));
        let red_offset: [u8; 4] = custom[red + 4..red + 8].try_into().unwrap();
        let green_offset: [u8; 4] = custom[green + 4..green + 8].try_into().unwrap();
        custom[red + 4..red + 8].copy_from_slice(&green_offset);
        custom[green + 4..green + 8].copy_from_slice(&red_offset);
        let admitted = menrva_engine::cms::IccProfile::parse_embedded_matrix_rgb(&custom).unwrap();
        assert_eq!(admitted.name, Profile::DisplayP3.name());
        assert_ne!(custom, p3);
        assert_eq!(
            picture_pixels_bounded(&tagged_rgba(&raw, Some(&custom))).unwrap(),
            [0xFFA67E48, 0x8138FF00, 0x80FF0000, 0x000000FF, 0xFF8A3BC7]
        );
        let mut unsupported = p3.clone();
        unsupported[16..20].copy_from_slice(b"CMYK");
        let unsupported_file = tagged_rgba(&raw, Some(&unsupported));
        use image::ImageDecoder as _;
        let mut decoder = image::codecs::png::PngDecoder::new(std::io::Cursor::new(&unsupported_file)).unwrap();
        assert_eq!(decoder.icc_profile().unwrap().as_deref(), Some(unsupported.as_slice()));
        assert!(picture_pixels_bounded(&unsupported_file).is_err());

        // Original 16-bit RGB before target conversion; 33024 and 33025
        // straddle the prior RGBA8 alpha 128 / 129 admission boundary.
        let mut png16 = Vec::new();
        let mut info = png::Info::with_size(2, 1);
        info.color_type = png::ColorType::Rgba;
        info.bit_depth = png::BitDepth::Sixteen;
        info.icc_profile = Some(std::borrow::Cow::Borrowed(&p3));
        {
            let mut writer = png::Encoder::with_info(&mut png16, info).unwrap().write_header().unwrap();
            let data: Vec<u8> = [32768u16, 40992, 20633, 33024, 32768, 40992, 20633, 33025]
                .into_iter()
                .flat_map(u16::to_be_bytes)
                .collect();
            writer.write_image_data(&data).unwrap();
        }
        assert_eq!(picture_pixels(&png16).unwrap(), [0x8080A050, 0x8180A050]);
        assert_eq!(picture_pixels_bounded(&png16).unwrap(), [0x8077A144, 0x8177A144]);
        eprintln!("NATIVE PERCEPTUAL PALETTE RGB ICC ORIGINAL DEPTH AND ALPHA EXECUTED");
    }

    #[test]
    fn perceptual_palette_tagged_tiff_refuses_unknown_alpha_without_rejecting_ordinary_sources() {
        use image::{ImageDecoder as _, ImageEncoder as _};
        let tiff = |data: &[u8], color, profile: Option<&[u8]>| {
            let mut file = std::io::Cursor::new(Vec::new());
            let mut encoder = image::codecs::tiff::TiffEncoder::new(&mut file);
            if let Some(profile) = profile {
                encoder.set_icc_profile(profile.to_vec()).unwrap();
            }
            encoder.write_image(data, 1, 1, color).unwrap();
            file.into_inner()
        };
        let p3 = icc(Profile::DisplayP3);
        let srgb = icc(Profile::Srgb);
        for profile in [None, Some(srgb.as_slice())] {
            let file = tiff(&[128, 160, 80, 129], image::ExtendedColorType::Rgba8, profile);
            assert_eq!(tiff_palette_icc(&file), Some(profile));
            assert_eq!(picture_pixels_bounded(&file).unwrap(), picture_pixels(&file).unwrap());
        }
        let tagged = tiff(&[128, 160, 80, 129], image::ExtendedColorType::Rgba8, Some(&p3));
        let mut decoder = image::codecs::tiff::TiffDecoder::new(std::io::Cursor::new(&tagged)).unwrap();
        assert_eq!(decoder.icc_profile().unwrap().as_deref(), Some(p3.as_slice()));
        assert!(decoder.color_type().has_alpha());
        assert_eq!(
            picture_pixels_bounded(&tagged).unwrap_err(),
            tr(
                "This tagged picture has unverified straight alpha. Export a straight-alpha sRGB PNG before extracting a perceptual palette."
            )
        );
        let opaque = tiff(&[128, 160, 80], image::ExtendedColorType::Rgb8, Some(&p3));
        assert_eq!(tiff_palette_icc(&opaque), Some(Some(p3.as_slice())));
        assert_eq!(picture_pixels_bounded(&opaque).unwrap(), [0xFF77A143]);
        let own = menrva_engine::formats::tiff(1, 1, 300., &srgb, &[128, 160, 80, 129]);
        assert_eq!(tiff_palette_icc(&own), Some(Some(srgb.as_slice())));
        assert_eq!(picture_pixels_bounded(&own).unwrap(), picture_pixels(&own).unwrap());
        // Real TIFF data with a different field type, count, offset or duplicate tag
        // must not quietly become an untagged input. The encoder uses native byte order.
        let ifd = u32::from_ne_bytes(tagged[4..8].try_into().unwrap()) as usize;
        let count = usize::from(u16::from_ne_bytes(tagged[ifd..ifd + 2].try_into().unwrap()));
        let entries = tagged[ifd + 2..ifd + 2 + 12 * count].chunks_exact(12);
        let slot =
            entries.clone().position(|entry| u16::from_ne_bytes(entry[..2].try_into().unwrap()) == 34675).unwrap();
        assert_ne!(slot, 0);
        let at = ifd + 2 + slot * 12;
        for (offset, invalid) in [
            (at + 2, 3u16.to_ne_bytes().to_vec()),
            (at + 2, u16::MAX.to_ne_bytes().to_vec()),
            (at + 4, 0u32.to_ne_bytes().to_vec()),
            (at + 4, (1024u32 * 1024 + 1).to_ne_bytes().to_vec()),
            (at + 8, u32::MAX.to_ne_bytes().to_vec()),
            (at + 8, (ifd as u32).to_ne_bytes().to_vec()),
            (ifd + 2, 34675u16.to_ne_bytes().to_vec()),
        ] {
            let mut malformed = tagged.clone();
            malformed[offset..offset + invalid.len()].copy_from_slice(&invalid);
            assert!(tiff_palette_icc(&malformed).is_none());
            assert!(picture_pixels_bounded(&malformed).is_err());
        }
        // A present, bounded ICC still needs the original strict core profile admission.
        let mut invalid_icc = p3.clone();
        invalid_icc[16..20].copy_from_slice(b"CMYK");
        let malformed = tiff(&[128, 160, 80], image::ExtendedColorType::Rgb8, Some(&invalid_icc));
        assert_eq!(tiff_palette_icc(&malformed), Some(Some(invalid_icc.as_slice())));
        assert!(picture_pixels_bounded(&malformed).is_err());
    }

    #[test]
    fn perceptual_palette_tagged_jpeg_uses_exact_profile_of_decoded_pixels() {
        use image::ImageEncoder as _;
        let rgb = image::RgbImage::from_pixel(8, 8, image::Rgb([64, 128, 192]));
        let target = menrva_engine::cms::builtin(Profile::Srgb);
        for source in [Profile::Srgb, Profile::DisplayP3] {
            let mut jpeg = vec![];
            let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100);
            encoder.set_icc_profile(icc(source)).unwrap();
            encoder.write_image(rgb.as_raw(), 8, 8, image::ExtendedColorType::Rgb8).unwrap();
            let raw = picture_pixels(&jpeg).unwrap();
            let profile = menrva_engine::cms::builtin(source);
            let expected = if source == Profile::Srgb {
                raw.clone()
            } else {
                raw.iter()
                    .map(|&p| {
                        let [_, r, g, b] = p.to_be_bytes();
                        let xyz = profile.to_xyz(&[r, g, b].map(|v| f64::from(v) / 255.));
                        let bytes: Vec<u8> =
                            target.from_xyz(xyz).into_iter().map(|v| (v * 255.).round() as u8).collect();
                        u32::from_be_bytes([255, bytes[0], bytes[1], bytes[2]])
                    })
                    .collect()
            };
            let actual = picture_pixels_bounded(&jpeg).unwrap();
            assert_eq!(actual, expected);
            assert_eq!(actual.len(), 64);
            if source == Profile::DisplayP3 {
                assert_ne!(actual, raw);
            }
        }
    }

    #[test]
    fn palette_decode_bounds_and_exact_alpha() {
        assert!(palette_dimensions_allowed((8000, 4000)));
        assert!(!palette_dimensions_allowed((8001, 4000)));
        assert!(!palette_dimensions_allowed((0, 1)));
        assert!(!palette_dimensions_allowed((u32::MAX, u32::MAX)));
        assert!(picture_pixels_bounded(b"not an image").is_err());
        let mut bytes = Vec::new();
        {
            let mut e = png::Encoder::new(&mut bytes, 2, 1);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            let mut writer = e.write_header().unwrap();
            writer.write_image_data(&[17, 34, 51, 255, 210, 120, 80, 0]).unwrap();
        }
        assert_eq!(picture_pixels_bounded(&bytes).unwrap(), vec![0xFF112233, 0x00D27850]);
        assert_eq!(picture_pixels_bounded(&bytes).ok(), picture_pixels(&bytes));
    }
}

/// A PNG's size and pixels (in `bytes`), straight RGBA; none if it isn't one.
pub fn png_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buf).ok()?;
    let data = buf.get(..frame.buffer_size())?;
    let rgba = match frame.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::GrayscaleAlpha => data.as_chunks::<2>().0.iter().flat_map(|&[g, a]| [g, g, g, a]).collect(),
        _ => return None,
    };
    Some((frame.width, frame.height, rgba))
}

/// A PNG's pixels, straight RGBA.
#[cfg(test)]
pub fn read_png(path: &Path) -> Result<ThumbnailImage, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("too large")?];
    let frame = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let bytes = buf.get(..frame.buffer_size()).ok_or("short image")?;
    let rgba = match frame.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::GrayscaleAlpha => bytes.as_chunks::<2>().0.iter().flat_map(|&[g, a]| [g, g, g, a]).collect(),
        other => return Err(format!("PNG colours not read: {other:?}")),
    };
    Ok(ThumbnailImage { width: frame.width, height: frame.height, rgba })
}

/// Shows the app's name and version.
pub fn about() {
    message()
        .set_level(MessageLevel::Info)
        .set_title(tr("Menrva"))
        .set_description(format!("Version {}", env!("PROCRAFT_VERSION")))
        .show();
}

/// Saves the artwork as a .procraft package, where it was last saved unless `ask` (or it never
/// was): written on a thread of its own (a large one takes seconds), the interface told when it
/// is ([`Interface::saved_as`]).
pub fn save(session: &Arc<CanvasSession>, ui: &mut Interface, ask: bool) {
    if session.has_private_oil_material_for_export() && !confirm_compatible_material_copy() {
        return;
    }
    let path = match ui.path.clone().filter(|_| !ask) {
        Some(p) => p,
        None => {
            let Some(p) = dialog()
                .set_title(tr("Save"))
                .add_filter(tr("Menrva artwork"), &["procraft"])
                .set_file_name(format!("{}.procraft", session.name()))
                .save_file()
            else {
                return;
            };
            with_extension(p, "procraft")
        }
    };
    let edits = session.edits();
    let time_lapse = ui.artwork_dir.as_deref().map(crate::timelapse::for_package);
    let (session, (done, saved)) = (Arc::clone(session), std::sync::mpsc::channel());
    write_meanwhile(true, move || {
        let written = session.export_package(path.to_string_lossy().into_owned(), seed(), time_lapse);
        let _ = done.send(written.map(|()| (path, edits)).map_err(|e| e.to_string()));
    });
    ui.saving = Some(saved);
}

/// Writes the artwork as `format` where the user picks, its card showing how far it has come;
/// cancelled, nothing is left there.
/// The app's window, which the file dialogs belong to, and the thread that runs it.
static DIALOG_PARENT: std::sync::OnceLock<(Arc<winit::window::Window>, std::thread::ThreadId)> =
    std::sync::OnceLock::new();

/// The app's `window`, once it is made (on its own thread): the file dialogs open over it from
/// then on.
pub fn dialogs_over(window: &Arc<winit::window::Window>) {
    let _ = DIALOG_PARENT.set((Arc::clone(window), std::thread::current().id()));
}

/// The app's window, if this is the thread that runs it: a dialog owned by it from any other
/// thread could wait on that thread while it waits on the dialog.
#[cfg(windows)]
fn dialog_parent() -> Option<&'static winit::window::Window> {
    let (window, thread) = DIALOG_PARENT.get()?;
    if *thread != std::thread::current().id() {
        // unowned, it may open behind the window (full screen most of all): said, to be found
        log::warn!("a dialog opened off the window's thread belongs to no window");
        return None;
    }
    Some(&**window)
}

/// The app's window as Windows names it, if this is the thread that runs it: what a shell
/// operation asks (the Recycle Bin's, see `trash.rs`) opens over it.
#[cfg(windows)]
pub fn dialog_window() -> Option<windows::Win32::Foundation::HWND> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let window = dialog_parent()?;
    let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else { return None };
    Some(windows::Win32::Foundation::HWND(handle.hwnd.get() as *mut core::ffi::c_void))
}

/// A file dialog. On Windows it belongs to the app's window, so it opens in front of it (full
/// screen too) and the window waits behind it, never left blocked on a dialog that opened unseen
/// behind it.
pub fn dialog() -> FileDialog {
    let dialog = FileDialog::new();
    #[cfg(windows)]
    if let Some(window) = dialog_parent() {
        return dialog.set_parent(window);
    }
    dialog
}

/// The name the log to share is saved under to begin with.
const SHARED_LOG: &str = "procraft-log.txt";

/// What is said when the log couldn't be made ready to share (the storage full, say).
const LOG_NOT_READY: &str = menrva_core::message!("The log couldn't be made ready to share.");

/// Share log, as the tablet's (Help's, and the one in the question about an artwork whose opening
/// closed the app): this run's log and the run before's, with the GPU start record, saved as one
/// text file where the person picks in the save dialog (`procraft-log.txt` in the Downloads folder
/// to begin with), then shown in its folder to send on; said once if it couldn't be saved.
pub fn share_log() {
    let app = app_dir();
    let home = if cfg!(windows) { std::env::var_os("USERPROFILE") } else { std::env::var_os("HOME") };
    let picked = dialog()
        .set_title(menrva_core::tr("Share Log"))
        .set_directory(log_share_folder(&app, home.as_deref().map(Path::new)))
        .set_file_name(SHARED_LOG)
        .add_filter(menrva_core::tr("Text"), &["txt"])
        .save_file();
    let Some(to) = picked else { return };
    if save_log_to_share(&app, &to) {
        log::info!("the log to share saved");
        reveal(&to);
    } else {
        say(menrva_core::tr(LOG_NOT_READY));
    }
}

/// Where the save dialog of the log to share begins: the Downloads folder in `home`, if there is
/// one, else `app` (the app's folder, beside the logs).
fn log_share_folder(app: &Path, home: Option<&Path>) -> PathBuf {
    home.map(|home| home.join("Downloads")).filter(|d| d.is_dir()).unwrap_or_else(|| app.to_path_buf())
}

/// Saves the log to share from the logs in `app` (the app's folder) whole at `to`; whether it was.
fn save_log_to_share(app: &Path, to: &Path) -> bool {
    menrva_core::write_log_to_share(app.to_string_lossy().into_owned(), to.to_string_lossy().into_owned())
}

/// Shows the file at `path` in the system's file manager (its folder, on Linux), for the person to
/// send it on.
pub fn reveal(path: &Path) {
    let shown = if cfg!(windows) {
        std::process::Command::new("explorer").arg("/select,").arg(path).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg("-R").arg(path).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn()
    };
    if let Err(e) = shown {
        log::warn!("showing the log: {e}");
    }
}

/// A message box, belonging to the app's window as [`dialog`]s do.
fn message() -> MessageDialog {
    let message = MessageDialog::new();
    #[cfg(windows)]
    if let Some(window) = dialog_parent() {
        return message.set_parent(window);
    }
    message
}

/// Explicit user intent for raster files selected with external model
/// sources. Standard portable buttons; the text explains both alternatives.
/// The calling picker is synchronous already, and no import runs before
/// this decision. Other layered artworks are always separate jobs.
pub(crate) fn choose_import_pictures(several: bool) -> Option<bool> {
    use rfd::{MessageButtons, MessageDialogResult};
    let words = if several {
        tr(
            "Several selected models can use external pictures. Import these pictures as separate artworks, without attaching them to a model? Yes: import separately. No or Cancel: stop this artwork/model import and select one model with its companions.",
        )
    } else {
        tr(
            "A selected model can use the selected picture files. Use these pictures only as model companion textures? Yes: attach them to the model. No: open each picture as its own artwork. Cancel: stop this artwork/model import. Layered artwork and PDF files always stay separate.",
        )
    };
    match message()
        .set_title(tr("Import model companions"))
        .set_level(MessageLevel::Info)
        .set_description(words)
        .set_buttons(MessageButtons::YesNoCancel)
        .show()
    {
        MessageDialogResult::Yes => Some(!several),
        MessageDialogResult::No if !several => Some(false),
        _ => None,
    }
}

/// Explicit visual-exchange terms. Never label this as a native backup
/// or claim it retains an unsupported private/physical owner.
fn confirm_openraster_exchange() -> bool {
    use rfd::{MessageButtons, MessageDialogResult};
    message().set_title(tr("OpenRaster layered copy")).set_level(MessageLevel::Info)
        .set_description(tr("This interoperable copy supports ordinary 8-bit sRGB raster layers, Normal blending and isolated groups. Masks, clipping, private or material layers, non-sRGB, models, and other unsupported structures are refused. Visible canvas background becomes a bottom raster. Undo history, references, guides, brush settings, time-lapse and project metadata are not part of this exchange; use native project backup where supported. Low-alpha RGB is subject to the app's ordinary 8-bit premultiplication. Your source is unchanged."))
        .set_buttons(MessageButtons::OkCancel).show()==MessageDialogResult::Ok
}

pub fn export(
    session: &Arc<CanvasSession>,
    format: Format,
    dir: Option<&str>,
    pdf_quality: u8,
    card: &mut crate::export_card::ExportCard,
) {
    if card.busy() {
        return;
    }
    if compatible_layers(format) && session.has_private_oil_material_for_export() && !confirm_compatible_material_copy()
    {
        return;
    }
    if format == Format::Ora && !confirm_openraster_exchange() {
        return;
    }
    // each layer (or a model's texture set) a PNG file, in a folder the user picks
    if matches!(format, Format::LayerPngs | Format::ChosenLayerPngs | Format::ModelTextures) {
        let title = if format == Format::ModelTextures {
            tr("Share textures as PNG files")
        } else {
            tr("Share layers as PNG files")
        };
        let Some(dir) = dialog().set_title(title).pick_folder() else { return };
        writing(session, card, "Can't share", move |session| {
            pngs_into(&dir, |dir| match format {
                Format::LayerPngs => session.export_layer_pngs(dir),
                Format::ModelTextures => session.export_model_textures(dir),
                _ => session.export_chosen_pngs(dir),
            })
        });
        return;
    }
    let Some(path) = dialog()
        .set_title(menrva_core::trf("Export {0}", &[("0", &format.name())]))
        .add_filter(format.name(), &[format.extension()])
        .set_file_name(format!("{}.{}", export_file_name(session.name(), format.package()), format.extension()))
        .save_file()
    else {
        return;
    };
    let target = ExportTarget::picked(path, format.extension());
    let artwork = dir.map(str::to_owned);
    writing(session, card, "Can't export", move |session| {
        // The core may make another temporary file beside its export. Give it an
        // exclusively reserved directory, rather than an unowned destination suffix.
        let staged = StagedExport::single(target).map_err(export_io_error)?;
        let at = staged.single_path().map_err(export_io_error)?.to_string_lossy().into_owned();
        match format {
            Format::ModelArtwork => session.export_model_artwork(artwork.unwrap_or_default(), at),
            Format::Procraft | Format::Package => {
                let time_lapse = artwork.as_deref().map(crate::timelapse::for_package);
                session.export_package(at, seed(), time_lapse)
            }
            Format::Psd => session.export_psd(at),
            Format::Ora => session.export_openraster(at),
            Format::Pdf => session.export_pdf(at, false, pdf_quality),
            Format::LayersPdf => session.export_pdf(at, true, pdf_quality),
            Format::Png => session.export_png(at),
            Format::Tiff => session.export_tiff(at),
            Format::Jpeg => session.export_jpeg(at),
            Format::ModelJpeg => session.export_model_jpeg(at),
            Format::ModelObj => session.export_model_obj(at),
            Format::ModelUsdz => session.export_model_usdz(at),
            Format::ModelRender => session.export_model_render(at, false),
            Format::ModelTiff => session.export_model_tiff(at),
            Format::Svg => session.export_svg(at),
            Format::LayerPngs | Format::ChosenLayerPngs | Format::ModelTextures => Ok(()),
        }?;
        Ok(staged)
    });
}

/// The PNGs are written into an exclusively owned folder and remain there until
/// the entire export has completed and cancellation has been checked.
fn pngs_into(
    dir: &Path,
    export: impl FnOnce(String) -> Result<Vec<String>, menrva_core::MobileError>,
) -> Result<StagedExport, menrva_core::MobileError> {
    let area = ExportStaging::reserve(dir).map_err(export_io_error)?;
    let files = export(area.0.to_string_lossy().into_owned())?;
    let mut sources = Vec::new();
    let mut names = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for file in files {
        let from = PathBuf::from(file);
        if from.parent() != Some(area.0.as_path())
            || !seen.insert(from.clone())
            || !std::fs::symlink_metadata(&from).map_err(export_io_error)?.is_file()
        {
            return Err(export_io_error(std::io::Error::other("export returned a file outside its staging ownership")));
        }
        let name = from
            .file_stem()
            .ok_or_else(|| export_io_error(std::io::Error::other("export returned an unnamed file")))?;
        names.push(name.to_string_lossy().into_owned());
        sources.push(from);
    }
    let files = sources
        .into_iter()
        .zip(free_names(dir, names, "png"))
        .map(|(from, path)| (from, ExportTarget { path, replace: None }))
        .collect();
    Ok(StagedExport { _area: area, files })
}

fn export_io_error(e: std::io::Error) -> menrva_core::MobileError {
    menrva_core::MobileError::File { reason: e.to_string() }
}

/// The exact file the user picked can replace that existing file. Automatically
/// chosen names (including an extension the dialog did not supply) have no such consent.
struct ExportTarget {
    path: PathBuf,
    replace: Option<ExistingExportTarget>,
}

/// Evidence captured before starting work. Recheck immediately before replacing
/// a chosen file: an unrelated replacement or edit since the dialog refuses.
/// No-follow metadata deliberately excludes symlinks and non-regular files.
#[derive(PartialEq, Eq)]
struct ExistingExportTarget {
    length: u64,
    modified: std::time::SystemTime,
    created: Option<std::time::SystemTime>,
    #[cfg(unix)]
    unix: (u64, u64, i64, i64), // device, inode, change time and nanoseconds
    #[cfg(windows)]
    windows: (u32, u64, u64), // attributes, creation and write ticks
}

impl ExistingExportTarget {
    fn read(path: &Path) -> std::io::Result<Self> {
        let meta = std::fs::symlink_metadata(path)?;
        if !meta.is_file() {
            return Err(std::io::Error::other("export destination is not a regular file"));
        }
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        #[cfg(windows)]
        use std::os::windows::fs::MetadataExt;
        Ok(Self {
            length: meta.len(),
            modified: meta.modified()?,
            created: meta.created().ok(),
            #[cfg(unix)]
            unix: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
            #[cfg(windows)]
            windows: (meta.file_attributes(), meta.creation_time(), meta.last_write_time()),
        })
    }
}

impl ExportTarget {
    fn chosen(path: PathBuf) -> Self {
        let replace = ExistingExportTarget::read(&path).ok();
        Self { path, replace }
    }

    fn picked(picked: PathBuf, extension: &str) -> Self {
        let path = with_extension(picked.clone(), extension);
        if path == picked { Self::chosen(path) } else { Self { path, replace: None } }
    }
}

/// Successfully creating a new directory is the ownership boundary. Never
/// reuse a candidate that already exists, and never clean up outside this area.
/// The directory also contains the core's own adjacent temporary writes.
struct ExportStaging(PathBuf, ExportDirectoryIdentity, ExportCleanup);

enum ExportCleanup {
    WriterSubtree,
    CheckedBytePayload,
}

/// The directory's identity (not modification times, which our writer changes).
/// If an external actor substitutes the path, do not publish from or clean it up.
#[derive(PartialEq, Eq)]
struct ExportDirectoryIdentity {
    #[cfg(unix)]
    unix: (u64, u64),
    #[cfg(not(unix))]
    created: std::time::SystemTime,
}

impl ExportDirectoryIdentity {
    fn read(path: &Path) -> std::io::Result<Self> {
        let meta = std::fs::symlink_metadata(path)?;
        if !meta.is_dir() {
            return Err(std::io::Error::other("export staging is not a directory"));
        }
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Ok(Self {
            #[cfg(unix)]
            unix: (meta.dev(), meta.ino()),
            #[cfg(not(unix))]
            created: meta.created()?,
        })
    }
}

impl ExportStaging {
    fn reserve(parent: &Path) -> std::io::Result<Self> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        for _ in 0..128 {
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = parent.join(format!(".procraft-export-{}-{}-{n}", std::process::id(), seed()));
            match builder.create(&path) {
                Ok(()) => {
                    let owner = ExportDirectoryIdentity::read(&path)?;
                    return Ok(Self(path, owner, ExportCleanup::WriterSubtree));
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "export staging namespace exhausted"))
    }

    fn verify(&self) -> std::io::Result<()> {
        if ExportDirectoryIdentity::read(&self.0).ok().as_ref() == Some(&self.1) {
            Ok(())
        } else {
            Err(std::io::Error::other("export staging ownership changed"))
        }
    }
}

impl Drop for ExportStaging {
    fn drop(&mut self) {
        if self.verify().is_err() {
            log::warn!("leaving export staging alone: directory ownership changed or disappeared");
            return;
        }
        // The direct byte writer retains an actual opened-file receipt.
        // Its caller removes only that exact payload; never recurse into
        // unknown contents merely because the enclosing directory is ours.
        // Legacy multi-file encoders still own their private writer subtree.
        let removed = match self.2 {
            ExportCleanup::WriterSubtree => std::fs::remove_dir_all(&self.0),
            ExportCleanup::CheckedBytePayload => std::fs::remove_dir(&self.0),
        };
        if let Err(e) = removed
            && e.kind() != std::io::ErrorKind::NotFound
        {
            log::warn!("cleaning owned export staging: {e}");
        }
    }
}

struct StagedExport {
    _area: ExportStaging,
    files: Vec<(PathBuf, ExportTarget)>,
}

impl StagedExport {
    fn single(target: ExportTarget) -> std::io::Result<Self> {
        let name = target.path.file_name().ok_or_else(|| std::io::Error::other("unnamed export destination"))?;
        let parent = target.path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let area = ExportStaging::reserve(parent)?;
        let from = area.0.join(name);
        Ok(Self { _area: area, files: vec![(from, target)] })
    }

    fn single_path(&self) -> std::io::Result<&Path> {
        self.files.first().map(|(from, _)| from.as_path()).ok_or_else(|| std::io::Error::other("empty staged export"))
    }

    fn publish(&self) -> std::io::Result<()> {
        self._area.verify()?;
        for (from, _) in &self.files {
            if !std::fs::symlink_metadata(from)?.is_file() {
                return Err(std::io::Error::other("staged export is not a regular file"));
            }
        }
        for (from, target) in &self.files {
            if let Some(expected) = &target.replace {
                if ExistingExportTarget::read(&target.path).ok().as_ref() != Some(expected) {
                    return Err(std::io::Error::other("selected export destination changed; choose it again"));
                }
                std::fs::rename(from, &target.path)?;
            } else {
                publish_new_export(from, &target.path).map_err(|e| {
                    std::io::Error::new(
                        e.kind(),
                        format!("cannot publish export without replacing an existing file: {e}"),
                    )
                })?;
            }
        }
        Ok(())
    }
}

/// A complete byte export retained separately from its final picked path. The actual core
/// opened-file receipt shares the private stage's lifetime. It drops before stage cleanup.
struct StagedByteExport {
    receipt: menrva_core::NewExportBytes,
    stage: StagedExport,
}

impl StagedByteExport {
    fn publish(self) -> std::io::Result<()> {
        self.receipt.verify()?;
        self.stage.publish()?;
        // Exclusive rename removes the staged name. Hard-link fallback
        // leaves that link, and changes the inode's ctime. It is safe to
        // retire only while the complete published and staged names still
        // identify the same original held file.
        self.cleanup_published_link();
        Ok(())
    }

    fn cleanup_published_link(&self) {
        if self.stage._area.verify().is_err() {
            return;
        }
        let Some((from, target)) = self.stage.files.first() else { return };
        match std::fs::symlink_metadata(from) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => log::warn!("leaving unverified byte-export link alone: {e}"),
            Ok(_) => {
                if let Err(e) = self.receipt.discard_published_link(&target.path) {
                    log::warn!("leaving unverified byte-export link alone: {e}");
                }
            }
        }
    }
}

impl Drop for StagedByteExport {
    fn drop(&mut self) {
        if self.stage._area.verify().is_ok()
            && let Err(e) = self.receipt.discard()
            && e.kind() != std::io::ErrorKind::NotFound
        {
            log::warn!("leaving unverified byte-export payload alone: {e}");
        }
        // Drop the receipt before the enclosing directory's empty-only
        // cleanup. A refused or substituted payload remains recoverable.
    }
}

fn stage_selected_byte_export(target: ExportTarget, bytes: &[u8]) -> std::io::Result<StagedByteExport> {
    let mut stage = StagedExport::single(target)?;
    stage._area.2 = ExportCleanup::CheckedBytePayload;
    // This path is a newly named leaf inside an exclusive directory. The core writes
    // directly through its own create_new handle, never through a shared ".next" name.
    let receipt = menrva_core::write_new_export_bytes(stage.single_path()?, bytes)?;
    Ok(StagedByteExport { receipt, stage })
}

/// Explicit reference-study output, not ordinary artwork or a project backup.
/// The first capsule format is intentionally create-only: even a file chosen
/// in the save dialog is not overwritten. Reuse native staging and exclusive
/// publication, preserving every unrelated destination and .part file.
pub(crate) fn write_reference_study_capsule(picked: PathBuf, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if bytes.len() as u64 > menrva_core::scientific_reference::capsule::MAX_STUDY_CAPSULE_BYTES {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "reference study capsule exceeds its limit"));
    }
    let path = with_extension(picked, "json");
    let staged = StagedExport::single(ExportTarget { path, replace: None })?;
    let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(staged.single_path()?)?;
    out.write_all(bytes)?;
    out.sync_all()?;
    drop(out);
    staged.publish()
}

/// Publish a newly chosen name with a platform-exclusive rename whenever the
/// filesystem supports it. Both operations request no-clobber publication
/// of a complete staged file, never a user-space check-then-rename or copy.
fn publish_new_export(from: &Path, to: &Path) -> std::io::Result<()> {
    finish_new_export(from, to, exclusive_export_rename(from, to))
}

fn finish_new_export(from: &Path, to: &Path, renamed: std::io::Result<bool>) -> std::io::Result<()> {
    if renamed? {
        return Ok(());
    }
    // Only an unavailable exclusive-rename primitive reaches this fallback.
    // A filesystem with neither operation still fails safely, not via copy.
    std::fs::hard_link(from, to)
}

/// Ok(true) means the file was renamed; Ok(false) means that the native
/// exclusive operation/flag is unavailable. All ordinary I/O errors propagate.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn exclusive_export_rename(from: &Path, to: &Path) -> std::io::Result<bool> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use rustix::io::Errno;
    // Linux RENAME_NOREPLACE; macOS RENAME_EXCL. The pinned rustix handles
    // older libc symbols without downgrading nonempty flags to plain rename.
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(true),
        Err(e)
            if e == Errno::NOSYS || e == Errno::NOTSUP || e == Errno::OPNOTSUPP
            // Linux documents EINVAL for an unsupported flag on a filesystem.
            // We always supply the known, single valid NOREPLACE flag.
            || (cfg!(target_os = "linux") && e == Errno::INVAL) =>
        {
            Ok(false)
        }
        Err(e) => Err(e.into()),
    }
}

#[cfg(windows)]
#[allow(unsafe_code)] // narrowly scoped call to the native file move API
fn exclusive_export_rename(from: &Path, to: &Path) -> std::io::Result<bool> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{ERROR_CALL_NOT_IMPLEMENTED, ERROR_NOT_SUPPORTED};
    use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
    use windows::core::PCWSTR;

    fn wide_file_path(path: &Path) -> std::io::Result<Vec<u16>> {
        let leaf = path.file_name().ok_or_else(|| std::io::Error::other("unnamed export file"))?;
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        // Rust's Windows canonicalize returns extended-length paths. Resolve
        // only the parent: the destination leaf generally doesn't exist and
        // resolving a pre-existing link leaf would be the wrong operation.
        let full = std::fs::canonicalize(parent)?.join(leaf);
        let mut wide: Vec<u16> = full.as_os_str().encode_wide().collect();
        if wide.contains(&0) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "NUL in export path"));
        }
        wide.push(0);
        Ok(wide)
    }
    let from = wide_file_path(from)?;
    let to = wide_file_path(to)?;
    // SAFETY: both UTF-16 buffers are NUL-terminated, contain no interior NUL,
    // and remain live for the synchronous call. Zero deliberately excludes
    // REPLACE_EXISTING, COPY_ALLOWED and delayed-operation flags.
    match unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), MOVE_FILE_FLAGS(0)) } {
        Ok(()) => Ok(true),
        Err(e) => {
            // windows-result represents Win32 failures as HRESULTs. Recover
            // the original Win32 code, not the signed HRESULT-as-errno.
            let hr = e.code().0 as u32;
            if hr & 0xffff0000 == 0x80070000 {
                let raw = hr & 0xffff;
                if raw == ERROR_NOT_SUPPORTED.0 || raw == ERROR_CALL_NOT_IMPLEMENTED.0 {
                    Ok(false)
                } else {
                    Err(std::io::Error::from_raw_os_error(raw as i32))
                }
            } else {
                Err(std::io::Error::other(e.to_string()))
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn exclusive_export_rename(_from: &Path, _to: &Path) -> std::io::Result<bool> {
    Ok(false)
}

/// Writes the file plugin export `key` makes of the artwork's layers where the user picks, as
/// [`export`] writes the app's own.
pub fn export_plugin(session: &Arc<CanvasSession>, key: &str, card: &mut crate::export_card::ExportCard) {
    if card.busy() {
        return;
    }
    let Some(export) = session.plugin_exports().into_iter().find(|e| e.key == key) else { return };
    let extension = export.extension.clone();
    let Some(path) = dialog()
        .set_title(menrva_core::trf("Export {0}", &[("0", &export.label)]))
        .add_filter(export.label.as_str(), &[extension.as_str()])
        .set_file_name(format!("{}.{extension}", export_file_name(session.name(), false)))
        .save_file()
    else {
        return;
    };
    let target = ExportTarget::picked(path, &extension);
    let key = key.to_owned();
    writing(session, card, "Can't export", move |session| {
        let staged = StagedExport::single(target).map_err(export_io_error)?;
        session.export_plugin(key, staged.single_path().map_err(export_io_error)?.to_string_lossy().into_owned())?;
        Ok(staged)
    });
}

/// Writes an export on a thread of its own (a large one takes seconds, the window drawing on
/// meanwhile, as the tablet's does), `card` showing how far it has come; telling `failed` with the
/// reason if it can't. The writer returns owned staging with explicit destinations;
/// cancellation drops the staging instead of guessing which destination files belong to the job.
fn writing(
    session: &Arc<CanvasSession>,
    card: &mut crate::export_card::ExportCard,
    failed: &'static str,
    write: impl FnOnce(&CanvasSession) -> Result<StagedExport, menrva_core::MobileError> + Send + 'static,
) {
    session.reset_export_progress();
    let following = Arc::clone(session);
    let stopping = Arc::clone(session);
    let exporting = card.start_stopping(move || following.export_progress(), move || stopping.cancel_export());
    let session = Arc::clone(session);
    write_meanwhile(true, move || {
        // a panic on the way (the GPU's driver, or wgpu on a device lost) is said as any failure,
        // the card let go, not left turning
        let written =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| write(&session))).unwrap_or_else(|panic| {
                let reason = format!("it stopped: {}", menrva_gpu::panic_message(panic.as_ref()));
                Err(menrva_core::MobileError::File { reason })
            });
        let placed =
            written.map_err(|e| e.to_string()).and_then(|stage| place_written(vec![stage], exporting.cancelled()));
        match placed {
            Ok(made) => exporting.ended(made),
            Err(e) => {
                exporting.ended(false);
                if !exporting.cancelled() {
                    tell_later(failed, &e);
                }
            }
        }
    });
}

/// Cancellation is checked before publication begins. Dropping a stage removes
/// only its reserved directory, never a final path or an arbitrary suffix file.
fn place_written(stages: Vec<StagedExport>, cancelled: bool) -> Result<bool, String> {
    if cancelled {
        return Ok(false);
    }
    for stage in &stages {
        stage.publish().map_err(|e| e.to_string())?;
    }
    Ok(true)
}

/// Where files called `names` go in folder `dir`, each ending in `.extension`: a number after a name
/// that a file there has already, or one before it here (big and small letters alike, as they are to
/// Windows and a Mac), so that none is written over.
fn free_names(dir: &Path, names: Vec<String>, extension: &str) -> Vec<PathBuf> {
    let mut used = std::collections::HashSet::new();
    names
        .into_iter()
        .map(|base| {
            let (mut name, mut n) = (base.clone(), 2);
            loop {
                let path = dir.join(format!("{name}.{extension}"));
                if used.insert(name.to_lowercase()) && std::fs::symlink_metadata(&path).is_err() {
                    break path;
                }
                name = format!("{base} {n}");
                n += 1;
            }
        })
        .collect()
}

fn compatible_layers(format: Format) -> bool {
    matches!(format, Format::Procraft | Format::Package)
}

/// True only for an ordinary compatible layer package with actual retained
/// private oil source headers in its selected closed Gallery artwork(s).
pub(crate) fn gallery_package_needs_material_notice(list: &[menrva_core::GalleryArtwork], format: Format) -> bool {
    compatible_layers(format) && list.iter().any(|a| menrva_core::saved_artwork_has_oil_store(&a.dir))
}

fn confirm_compatible_material_copy() -> bool {
    use rfd::{MessageButtons, MessageDialogResult};
    message().set_title(tr("Export compatible layer copy")).set_level(MessageLevel::Warning)
        .set_description(tr("This compatible layered package keeps the visible layer pixels but not native oil relief, Wet Material, spectral pigment or curing records, or undo history. Your original Gallery files are not changed. Continue exporting this pixel-layer copy?"))
        .set_buttons(MessageButtons::OkCancel).show()==MessageDialogResult::Ok
}

/// The native backup worker owns the exact selected saved-row review and
/// its real closed-artwork lease through final archive publication.
struct ReviewedNativeBackup {
    source: crate::gallery::ReviewedArtwork,
    _lease: std::fs::File,
}

impl ReviewedNativeBackup {
    fn hold(source: crate::gallery::ReviewedArtwork, locks: &Path) -> Result<Self, String> {
        if !source.still_current() {
            return Err(changed_gallery_share().to_owned());
        }
        let lease = crate::held_artwork::hold_native_backup(&source.artwork().dir, locks)?;
        if !source.still_current() {
            return Err(changed_gallery_share().to_owned());
        }
        Ok(Self { source, _lease: lease })
    }

    fn write(
        self,
        path: &Path,
        cancelled: &dyn Fn() -> bool,
        progress: &dyn Fn(f32),
    ) -> Result<menrva_core::NativeBackupReceipt, menrva_core::NativeBackupError> {
        menrva_core::export_reviewed_saved_native_backup(
            Path::new(&self.source.artwork().dir),
            path,
            cancelled,
            progress,
            &|| self.source.still_current(),
        )
    }
}

/// Native saved-project backup is distinct from a compatible image or
/// layered package. It includes the exact saved private material and active
/// undo files, plus saved embedded references and About pictures. The first
/// version explicitly excludes time-lapse and previous-version copies.
pub fn share_native_backup(source: crate::gallery::ReviewedArtwork, card: &mut crate::export_card::ExportCard) {
    if card.busy() {
        return;
    }
    if !source.still_current() {
        tell(tr("Can't make native backup"), changed_gallery_share());
        return;
    }
    use rfd::{MessageButtons, MessageDialogResult};
    let accepted=message().set_title(tr("Native project backup"))
        .set_level(MessageLevel::Info).set_buttons(MessageButtons::OkCancel)
        .set_description(tr("A native backup keeps the saved 2D project, its active undo/redo history, private material data, and any embedded references or About pictures. Time-lapse and previous versions are not included. Unsupported or damaged projects are refused. The source remains unchanged and an existing destination is never overwritten."))
        .show()==MessageDialogResult::Ok;
    if !accepted {
        return;
    }
    if !source.still_current() {
        tell(tr("Can't make native backup"), changed_gallery_share());
        return;
    }
    let Some(path) = dialog()
        .set_title(tr("Share native project backup"))
        .add_filter(tr("Native project backup"), &["pcbak"])
        .set_file_name(format!("{}.pcbak", export_file_name(source.artwork().name.clone(), false)))
        .save_file()
    else {
        return;
    };
    let path = with_extension(path, "pcbak");
    // Both the informative warning and the file picker can take time.
    // Acquire the actual saved-owner guard on the original review, not a
    // fresh path selection, before sending the worker away.
    let source = match ReviewedNativeBackup::hold(source, &crate::held_artwork::locks()) {
        Ok(source) => source,
        Err(e) => {
            tell(tr("Can't make native backup"), &e);
            return;
        }
    };
    let progress = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let following = Arc::clone(&progress);
    let exporting = card.start(move || f32::from_bits(following.load(std::sync::atomic::Ordering::Relaxed)));
    write_meanwhile(false, move || {
        let result = source.write(&path, &|| exporting.cancelled(), &|v| {
            progress.store(v.to_bits(), std::sync::atomic::Ordering::Relaxed)
        });
        exporting.ended(result.is_ok());
        if let Err(e) = result
            && !exporting.cancelled()
        {
            tell_later(tr("Can't make native backup"), &e.to_string());
        }
    });
}

pub(crate) fn is_native_backup_file(path: &Path) -> bool {
    extension_of(path) == "pcbak"
}

/// Artworks from the gallery written as `format`: one where the user picks, several into a folder
/// the user picks, each named by its name (a number after it when two share one). Each is opened
/// on a GPU device of its own, never shown. `card` shows them made, an artwork at a time;
/// cancelled, none is left where it was going.
pub fn share_artworks(
    reviewed: crate::gallery::ReviewedShare,
    format: Format,
    pdf_quality: u8,
    card: &mut crate::export_card::ExportCard,
) {
    if card.busy() {
        return;
    }
    if !reviewed.still_current() {
        tell(tr("Can't share"), changed_gallery_share());
        return;
    }
    let list = reviewed.artworks();
    if gallery_package_needs_material_notice(list, format) && !confirm_compatible_material_copy() {
        return;
    }
    if format == Format::Ora && !confirm_openraster_exchange() {
        return;
    }
    let extension = format.extension();
    let file_name = |name: &str| export_file_name(name.to_owned(), false);
    let destinations: Vec<ExportTarget> = if let [one] = list {
        let Some(path) = dialog()
            .set_title(menrva_core::trf("Share {0}", &[("0", &format.name())]))
            .add_filter(format.name(), &[extension])
            .set_file_name(format!("{}.{extension}", file_name(&one.name)))
            .save_file()
        else {
            return;
        };
        vec![ExportTarget::picked(path, extension)]
    } else {
        let Some(dir) = dialog().set_title(menrva_core::trf("Share as {0}", &[("0", &format.name())])).pick_folder()
        else {
            return;
        };
        gallery_share_targets(list, &dir, extension)
    };
    // A long compatibility warning or destination picker is not a new source selection.
    if !reviewed.still_current() {
        tell(tr("Can't share"), changed_gallery_share());
        return;
    }
    let targets: Vec<_> = reviewed.into_artworks().zip(destinations).collect();
    let locks = crate::held_artwork::locks();
    // written on a thread of their own (each opened on a device of its own takes seconds), the
    // window drawing on meanwhile; each beside where it goes until all are made
    let done = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let following = Arc::clone(&done);
    let open = OpenToExport::default();
    let stopping = open.clone();
    let exporting = card.start_stopping(
        move || f32::from_bits(following.load(std::sync::atomic::Ordering::Relaxed)),
        move || stopping.cancel(),
    );
    let count = targets.len().max(1);
    write_meanwhile(false, move || {
        let result = write_gallery_artworks(
            targets,
            format,
            pdf_quality,
            &open,
            &locks,
            || exporting.cancelled(),
            |completed| done.store((completed as f32 / count as f32).to_bits(), std::sync::atomic::Ordering::Relaxed),
        );
        match result {
            Ok(made) => exporting.ended(made),
            Err(e) => {
                exporting.ended(false);
                if !exporting.cancelled() {
                    tell_later(tr("Can't share"), &e);
                }
            }
        }
    });
}

fn gallery_share_targets(list: &[menrva_core::GalleryArtwork], dir: &Path, extension: &str) -> Vec<ExportTarget> {
    let names = list.iter().map(|a| export_file_name(a.name.clone(), false)).collect();
    free_names(dir, names, extension).into_iter().map(|path| ExportTarget { path, replace: None }).collect()
}

fn changed_gallery_share() -> &'static str {
    tr("The selected artwork changed or couldn't be checked. Select it again to share.")
}

/// Hold the same strict saved-artwork lock that excludes other desktop windows. Check the
/// admitted source just before opening and after the actual encoder has finished reading it,
/// not just before the possibly long destination picker. A failed read never publishes.
fn read_reviewed_gallery_artwork<T>(
    source: &crate::gallery::ReviewedArtwork,
    locks: &Path,
    read: impl FnOnce(&menrva_core::GalleryArtwork) -> Result<T, String>,
) -> Result<T, String> {
    let artwork = source.artwork();
    let _lease =
        crate::held_artwork::hold_for_delete(std::iter::once(artwork.dir.as_str()), locks).map_err(
            |why| match why {
                crate::held_artwork::DeleteLockFailure::Busy => {
                    tr("It is open in another Menrva window. Close it there first.").to_owned()
                }
                crate::held_artwork::DeleteLockFailure::Unavailable => changed_gallery_share().to_owned(),
            },
        )?;
    if !source.still_current() {
        return Err(changed_gallery_share().to_owned());
    }
    let result = read(artwork)?;
    if !source.still_current() {
        return Err(changed_gallery_share().to_owned());
    }
    Ok(result)
}

/// The same saved-artwork worker is used by the Gallery share UI and native
/// regression fixture. Keep earlier successes on a non-cancelled write error,
/// as before; never publish any of them when Cancel stops the batch.
fn write_gallery_artworks(
    targets: Vec<(crate::gallery::ReviewedArtwork, ExportTarget)>,
    format: Format,
    pdf_quality: u8,
    open: &OpenToExport,
    locks: &Path,
    cancelled: impl Fn() -> bool,
    mut completed: impl FnMut(usize),
) -> Result<bool, String> {
    let mut written = Vec::new();
    for (i, (source, target)) in targets.into_iter().enumerate() {
        if cancelled() {
            break;
        }
        let a = source.artwork();
        let made = read_reviewed_gallery_artwork(&source, locks, |a| -> Result<StagedExport, String> {
            let staged = StagedExport::single(target).map_err(|e| e.to_string())?;
            write_artwork_open(
                a,
                format,
                &staged.single_path().map_err(|e| e.to_string())?.to_string_lossy(),
                pdf_quality,
                open,
            )?;
            Ok(staged)
        });
        match made {
            Ok(staged) => written.push(staged),
            Err(e) => {
                let stopping = cancelled();
                if let Err(placed) = place_written(written, stopping) {
                    log::warn!(
                        "sharing from the gallery: what was made before {} couldn't be put in place: {placed}",
                        a.name
                    );
                }
                return if stopping { Ok(false) } else { Err(format!("{}: {e}", a.name)) };
            }
        }
        completed(i + 1);
    }
    place_written(written, cancelled())
}

/// Artworks from the gallery as one PDF where the user picks (first named `group`): a page for
/// each in their order, each its artwork's picture at its own size, kept at `quality`. One alone
/// is shared as [`share_artworks`] shares it. `card` shows the pages made, an artwork at a time;
/// cancelled, nothing is left where it was going.
pub fn share_pdf(
    reviewed: crate::gallery::ReviewedShare,
    quality: u8,
    group: &str,
    card: &mut crate::export_card::ExportCard,
) {
    if reviewed.artworks().len() < 2 {
        share_artworks(reviewed, Format::Pdf, quality, card);
        return;
    }
    if card.busy() {
        return;
    }
    if !reviewed.still_current() {
        tell(tr("Can't share"), changed_gallery_share());
        return;
    }
    let Some(path) = dialog()
        .set_title(menrva_core::trf("Share {0}", &[("0", &Format::Pdf.name())]))
        .add_filter(Format::Pdf.name(), &["pdf"])
        .set_file_name(format!("{}.pdf", export_file_name(group.to_owned(), false)))
        .save_file()
    else {
        return;
    };
    let target = ExportTarget::picked(path, "pdf");
    if !reviewed.still_current() {
        tell(tr("Can't share"), changed_gallery_share());
        return;
    }
    let locks = crate::held_artwork::locks();
    // written on a thread of its own (each artwork opened on a device of its own takes seconds),
    // a page at a time beside where it goes until all are in
    let done = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let following = Arc::clone(&done);
    let open = OpenToExport::default();
    let stopping = open.clone();
    let exporting = card.start_stopping(
        move || f32::from_bits(following.load(std::sync::atomic::Ordering::Relaxed)),
        move || stopping.cancel(),
    );
    write_meanwhile(false, move || {
        let count = reviewed.artworks().len() as f32;
        let written = write_gallery_pdf(
            reviewed,
            target,
            quality,
            &open,
            &locks,
            || exporting.cancelled(),
            |completed| {
                done.store((completed as f32 / count).to_bits(), std::sync::atomic::Ordering::Relaxed);
            },
        );
        match written {
            Ok(made) => exporting.ended(made),
            Err(e) => {
                exporting.ended(false);
                if !exporting.cancelled() {
                    tell_later(tr("Can't share"), &e);
                }
            }
        }
    });
}

/// The actual multi-page Gallery PDF worker. A refused later source must not replace an old PDF
/// with a partial book, and Cancel retains its established no-publication behavior.
fn write_gallery_pdf(
    reviewed: crate::gallery::ReviewedShare,
    target: ExportTarget,
    quality: u8,
    open: &OpenToExport,
    locks: &Path,
    cancelled: impl Fn() -> bool,
    mut completed: impl FnMut(usize),
) -> Result<bool, String> {
    let staged = StagedExport::single(target).map_err(|e| e.to_string())?;
    let book = menrva_core::PdfBook::create(
        staged.single_path().map_err(|e| e.to_string())?.to_string_lossy().into_owned(),
        quality,
    )
    .map_err(|e| e.to_string())?;
    for (i, source) in reviewed.into_artworks().enumerate() {
        if cancelled() {
            return Ok(false);
        }
        read_reviewed_gallery_artwork(&source, locks, |a| {
            let s = CanvasSession::open(a.dir.clone()).map_err(|e| e.to_string())?;
            open.opened(Some(&s));
            let added = if s.prepare_offscreen() {
                book.add(Arc::clone(&s)).map_err(|e| e.to_string())
            } else {
                Err(tr("There's no GPU device to draw it with.").to_owned())
            };
            open.opened(None);
            added
        })
        .map_err(|e| format!("{}: {e}", source.artwork().name))?;
        completed(i + 1);
    }
    if cancelled() {
        return Ok(false);
    }
    book.finish().map_err(|e| e.to_string())?;
    place_written(vec![staged], cancelled())
}

#[cfg(test)]
type ExportOpenedHook = Arc<dyn Fn(&OpenToExport) + Send + Sync>;

/// The gallery's artwork being written for a share, opened just for it, so the card's Cancel
/// reaches it (it stopped only between artworks, the one being written going on to its end).
#[derive(Clone, Default)]
struct OpenToExport(Arc<std::sync::Mutex<(Option<Arc<CanvasSession>>, bool)>>, #[cfg(test)] Option<ExportOpenedHook>);

impl OpenToExport {
    /// The artwork being written now (none: it is closed); one opened after a Cancel stops at once.
    fn opened(&self, s: Option<&Arc<CanvasSession>>) {
        let mut open = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        open.0 = s.cloned();
        if let Some(s) = s {
            // (made ready first: a Cancel from here stops it as it begins)
            s.reset_export_progress();
            if open.1 {
                s.cancel_export();
            }
        }
        #[cfg(test)]
        {
            drop(open);
            if s.is_some()
                && let Some(hook) = &self.1
            {
                hook(self);
            }
        }
    }

    fn cancel(&self) {
        let mut open = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        open.1 = true;
        if let Some(s) = &open.0 {
            s.cancel_export();
        }
    }
}

/// The artwork `a` from the gallery written as `format` at `path` (a PDF's pictures at
/// `pdf_quality`), opened on a GPU device of its own, never shown.
pub fn write_artwork(
    a: &menrva_core::GalleryArtwork,
    format: Format,
    path: &str,
    pdf_quality: u8,
) -> Result<(), String> {
    write_artwork_open(a, format, path, pdf_quality, &OpenToExport::default())
}

/// [`write_artwork`], the artwork told to `open` while it is written (for Cancel).
fn write_artwork_open(
    a: &menrva_core::GalleryArtwork,
    format: Format,
    path: &str,
    pdf_quality: u8,
    open: &OpenToExport,
) -> Result<(), String> {
    let path = path.to_owned();
    // a model's artwork whole, as sharing it open does: a package would leave the model out
    if format == Format::Procraft
        && menrva_core::share_model_artwork(a.dir.clone(), path.clone()).map_err(|e| e.to_string())?
    {
        return Ok(());
    }
    let s = CanvasSession::open(a.dir.clone()).map_err(|e| e.to_string())?;
    open.opened(Some(&s));
    let written = (|| {
        if !s.prepare_offscreen() {
            return Err(tr("There's no GPU device to draw it with.").to_owned());
        }
        match format {
            Format::Procraft | Format::Package => {
                s.export_package(path, seed(), Some(crate::timelapse::for_package(&a.dir)))
            }
            Format::Psd => s.export_psd(path),
            Format::Ora => s.export_openraster(path),
            Format::Pdf | Format::LayersPdf => s.export_pdf(path, false, pdf_quality),
            Format::Tiff => s.export_tiff(path),
            Format::Jpeg => s.export_jpeg(path),
            _ => s.export_png(path),
        }
        .map_err(|e| e.to_string())
    })();
    open.opened(None);
    written
}

/// What an artwork dragged out of the gallery becomes, by Drag and Drop export's preferred file
/// format ([`crate::prefs::DRAG_FORMATS`]).
pub const DRAG_FORMATS: [Format; 5] = [Format::Procraft, Format::Psd, Format::Jpeg, Format::Png, Format::Tiff];

type DragKey = ((u64, [u8; 16]), (i64, i64));

/// Exact local identity of a drag's reserved directory or completed file. Keep handles alive
/// until cancellation or hand-off so their underlying identifiers cannot be recycled meanwhile.
#[derive(PartialEq, Eq)]
struct DragStamp {
    key: (u64, [u8; 16]),
    changed: (i64, i64),
    modified: std::time::SystemTime,
    len: u64,
}

fn drag_metadata(meta: &std::fs::Metadata, directory: bool) -> std::io::Result<()> {
    if (directory && !meta.file_type().is_dir()) || (!directory && !meta.file_type().is_file()) {
        return Err(std::io::Error::other("drag owner has the wrong file type")); // i18n: literal — internal custody diagnostic
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(std::io::Error::other("drag owner is a reparse point")); // i18n: literal — internal custody diagnostic
        }
    }
    Ok(())
}

fn open_drag_owner(path: &Path, directory: bool) -> std::io::Result<std::fs::File> {
    let before = std::fs::symlink_metadata(path)?;
    drag_metadata(&before, directory)?;
    let mut options = std::fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | if directory { libc::O_DIRECTORY } else { 0 });
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        use windows::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
            FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        let flags = FILE_FLAG_OPEN_REPARSE_POINT.0 | if directory { FILE_FLAG_BACKUP_SEMANTICS.0 } else { 0 };
        // Completed animation payloads must be copied through the retained file handle.
        // A directory still needs only its metadata handle.
        if directory {
            options.access_mode(FILE_READ_ATTRIBUTES.0);
        }
        options.share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0).custom_flags(flags);
    }
    let file = options.open(path)?;
    drag_metadata(&file.metadata()?, directory)?;
    Ok(file)
}

impl DragStamp {
    fn opened(file: &std::fs::File, directory: bool) -> std::io::Result<Self> {
        let meta = file.metadata()?;
        drag_metadata(&meta, directory)?;
        let (key, changed) = drag_key(file)?;
        Ok(Self { key, changed, modified: meta.modified()?, len: meta.len() })
    }
}

#[cfg(unix)]
fn drag_key(file: &std::fs::File) -> std::io::Result<DragKey> {
    use std::os::unix::fs::MetadataExt as _;
    let meta = file.metadata()?;
    if meta.ino() == 0 {
        return Err(std::io::Error::other("drag identity unavailable")); // i18n: literal — internal custody diagnostic
    }
    Ok(((meta.dev(), u128::from(meta.ino()).to_le_bytes()), (meta.ctime(), meta.ctime_nsec())))
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn drag_key(file: &std::fs::File) -> std::io::Result<DragKey> {
    use std::os::windows::io::AsRawHandle as _;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        FILE_BASIC_INFO, FILE_ID_INFO, FileBasicInfo, FileIdInfo, GetFileInformationByHandleEx,
    };
    let mut id = FILE_ID_INFO::default();
    let mut basic = FILE_BASIC_INFO::default();
    // SAFETY: the original File keeps its handle live; the two records are writable,
    // initialized, and each call has that record's exact size.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileIdInfo,
            (&mut id as *mut FILE_ID_INFO).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
        .map_err(|e| std::io::Error::other(e.to_string()))?;
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileBasicInfo,
            (&mut basic as *mut FILE_BASIC_INFO).cast(),
            std::mem::size_of::<FILE_BASIC_INFO>() as u32,
        )
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    }
    if id.FileId.Identifier == [0; 16] {
        return Err(std::io::Error::other("drag identity unavailable")); // i18n: literal — internal custody diagnostic
    }
    Ok(((id.VolumeSerialNumber, id.FileId.Identifier), (basic.ChangeTime, 0)))
}

#[cfg(not(any(unix, windows)))]
fn drag_key(_: &std::fs::File) -> std::io::Result<DragKey> {
    Err(std::io::Error::other("drag identity unavailable")) // i18n: literal — internal custody diagnostic
}

struct DragOwner {
    path: PathBuf,
    file: std::fs::File,
    stamp: DragStamp,
    directory: bool,
}

impl DragOwner {
    fn capture(path: PathBuf, directory: bool) -> std::io::Result<Self> {
        let file = open_drag_owner(&path, directory)?;
        let owner = Self { stamp: DragStamp::opened(&file, directory)?, path, file, directory };
        owner.verify()?;
        Ok(owner)
    }

    fn verify(&self) -> std::io::Result<()> {
        let expected = |observed: DragStamp| {
            if self.directory { observed.key == self.stamp.key } else { observed == self.stamp }
        };
        let held = DragStamp::opened(&self.file, self.directory)?;
        let named = DragStamp::opened(&open_drag_owner(&self.path, self.directory)?, self.directory)?;
        if !expected(held) || !expected(named) {
            return Err(std::io::Error::other("temporary export file or folder changed")); // i18n: literal — internal custody diagnostic
        }
        Ok(())
    }
}

/// A private new directory is reserved per operation. We never remove a subtree of a
/// handed-out drag or recursively clean this directory, even when the writer failed.
struct DragDirectory {
    owner: DragOwner,
    handed_off: bool,
}

impl DragDirectory {
    fn reserve(parent: &Path, kind: TransientExportKind) -> std::io::Result<Self> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        // Native drags require absolute paths; both drivers resolve their existing temp parent only.
        let parent = std::fs::canonicalize(parent)?;
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            builder.mode(0o700);
        }
        for _ in 0..128 {
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = parent.join(format!("menrva-{}-{}-{}-{n}", kind.tag(), std::process::id(), seed()));
            match builder.create(&path) {
                Ok(()) => return Ok(Self { owner: DragOwner::capture(path, true)?, handed_off: false }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "temporary export directory namespace exhausted")) // i18n: literal — internal custody diagnostic
    }
}

impl Drop for DragDirectory {
    fn drop(&mut self) {
        if !self.handed_off && self.owner.verify().is_ok() {
            // Only an empty, still-owned directory. Unknown contents never follow a failed drag.
            let _ = std::fs::remove_dir(&self.owner.path);
        }
    }
}

/// Completed immutable drag output until the native path is handed to the system.
/// Drop before hand-off cancels just this owned file. Drop after hand-off never
/// removes a recipient's backing path, even if that recipient reads it later.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub(crate) struct DraggedFile {
    // Drop the file handle before the enclosing directory attempts empty removal on Windows.
    file: DragOwner,
    directory: DragDirectory,
}

#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
impl DraggedFile {
    pub(crate) fn hand_off(mut self) -> std::io::Result<PathBuf> {
        self.directory.owner.verify()?;
        self.file.verify()?;
        self.directory.handed_off = true;
        Ok(self.file.path.clone())
    }
}

impl Drop for DraggedFile {
    fn drop(&mut self) {
        if self.directory.handed_off {
            return;
        }
        if self.directory.owner.verify().is_ok() && self.file.verify().is_ok() {
            let _ = std::fs::remove_file(&self.file.path);
        } else {
            log::warn!("leaving unverified temporary export output alone");
        }
    }
}

#[derive(Clone, Copy)]
enum TransientExportKind {
    Drag,
    Animation,
}

impl TransientExportKind {
    fn tag(self) -> &'static str {
        match self {
            Self::Drag => "drag",
            Self::Animation => "animation",
        }
    }
}

fn prepare_drag_file(
    parent: &Path,
    name: &str,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<DraggedFile, String> {
    prepare_transient_export(parent, TransientExportKind::Drag, name, write)
}

fn prepare_transient_export(
    parent: &Path,
    kind: TransientExportKind,
    name: &str,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<DraggedFile, String> {
    let mut components = Path::new(name).components();
    if !matches!((components.next(), components.next()), (Some(std::path::Component::Normal(_)), None)) {
        return Err("invalid drag file name".to_owned()); // i18n: literal — internal custody diagnostic
    }
    let directory = DragDirectory::reserve(parent, kind).map_err(|e| e.to_string())?;
    let path = directory.owner.path.join(name);
    // Use the same exclusive no-clobber publication as Gallery exports. The nested staging
    // directory owns only its writer's incomplete files, not this completed output's directory.
    let staged = StagedExport::single(ExportTarget { path: path.clone(), replace: None }).map_err(|e| e.to_string())?;
    write(staged.single_path().map_err(|e| e.to_string())?)?;
    directory.owner.verify().map_err(|e| e.to_string())?;
    staged.publish().map_err(|e| e.to_string())?;
    // Hard-link fallback can change the file's ctime when its staging link goes away.
    // Capture the completed named file only after that cleanup is finished.
    drop(staged);
    directory.owner.verify().map_err(|e| e.to_string())?;
    let file = DragOwner::capture(path, false).map_err(|e| e.to_string())?;
    directory.owner.verify().map_err(|e| e.to_string())?;
    Ok(DraggedFile { file, directory })
}

/// A particular completed animation job's privately retained file, never handed to a
/// platform path-backed recipient. Reuse the drag owner, whose unhanded drop cleans only
/// its exact completed file and empty owned folder.
pub(crate) struct CompletedAnimationFile(DraggedFile);

impl CompletedAnimationFile {
    pub(crate) fn name(&self) -> String {
        self.0.file.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.0.file.stamp.len
    }

    pub(crate) fn verify(&self) -> std::io::Result<()> {
        self.0.directory.owner.verify()?;
        self.0.file.verify()
    }

    #[cfg(test)]
    pub(crate) fn path(&self) -> &Path {
        &self.0.file.path
    }

    /// Copy the particular completed export, through its own held source handle, after
    /// the destination picker. No whole-video allocation and no second read by an old path.
    /// The caller supplies the still-current canvas/settings decision across the copy.
    pub(crate) fn publish_to(&self, picked: PathBuf, reviewed: impl Fn() -> bool) -> std::io::Result<()> {
        use std::io::{Seek as _, SeekFrom};
        self.verify()?;
        if !reviewed() {
            return Err(std::io::Error::other(tr("The animation source changed. Export it again.")));
        }
        // Do not turn the owned temporary itself into a user-selected output that its
        // later cancellation/drop could clean. A true alias also refuses.
        if picked == self.0.file.path || std::fs::canonicalize(&picked).is_ok_and(|path| path == self.0.file.path) {
            return Err(std::io::Error::other(tr("Choose a different destination from the temporary animation.")));
        }
        let stage = StagedExport::single(ExportTarget::chosen(picked))?;
        let mut from = self.0.file.file.try_clone()?;
        from.seek(SeekFrom::Start(0))?;
        let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(stage.single_path()?)?;
        let copied = std::io::copy(&mut from, &mut out)?;
        if copied != self.bytes() {
            return Err(std::io::Error::other("completed animation length changed")); // i18n: literal — internal custody diagnostic
        }
        out.sync_all()?;
        drop(out);
        self.verify()?;
        if !reviewed() {
            return Err(std::io::Error::other(tr("The animation source changed. Export it again.")));
        }
        stage.publish()
    }
}

pub(crate) fn prepare_animation_file(
    parent: &Path,
    name: &str,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<CompletedAnimationFile, String> {
    let file = CompletedAnimationFile(prepare_transient_export(parent, TransientExportKind::Animation, name, write)?);
    if file.bytes() == 0 {
        return Err("animation encoder produced an empty file".to_owned()); // i18n: literal — internal custody diagnostic
    }
    Ok(file)
}

/// One fully written, exact owned file and its optional preview acquired
/// while the original saved artwork was checked and leased. Its consumer
/// never reopens the source by pathname; the output is an immutable snapshot.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub(crate) struct CompletedGalleryDrag {
    pub(crate) file: DraggedFile,
    pub(crate) picture: Vec<u8>,
}

#[cfg(test)]
std::thread_local! {
    static NATIVE_DRAG_ENCODED: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

fn drag_file_in(
    source: &crate::gallery::ReviewedDragOut,
    format: Format,
    parent: &Path,
    locks: &Path,
) -> Result<CompletedGalleryDrag, String> {
    let a = source.artwork();
    let changed = || crate::gallery::changed_gallery_drag().to_owned();
    let _lease =
        crate::held_artwork::hold_for_delete(std::iter::once(a.dir.as_str()), locks).map_err(|why| match why {
            crate::held_artwork::DeleteLockFailure::Busy => {
                tr("It is open in another Menrva window. Close it there first.").to_owned()
            }
            crate::held_artwork::DeleteLockFailure::Unavailable => changed(),
        })?;
    if !source.still_current() {
        return Err(changed());
    }
    // A modal during the native drag would lose its pointer gesture. Use
    // Share for explicit compatible material-copy approval; check under
    // the actual original source lease, not a newly retrieved pathname.
    if gallery_package_needs_material_notice(std::slice::from_ref(a), format) {
        return Err(tr("This artwork has native material store data. Use Share to confirm exporting a compatible pixel-layer copy; the Gallery files are unchanged.").to_owned());
    }
    let name = export_file_name(a.name.clone(), false);
    let file = prepare_drag_file(parent, &format!("{name}.{}", format.extension()), |path| {
        if !source.still_current() {
            return Err(changed());
        }
        let path = path.to_str().ok_or_else(|| "drag destination name is not UTF-8".to_owned())?; // i18n: literal — internal custody diagnostic
        write_artwork(a, format, path, 100)?;
        #[cfg(test)]
        if let Some(after_encode) = NATIVE_DRAG_ENCODED.with(std::cell::Cell::take) {
            after_encode();
        }
        if !source.still_current() {
            return Err(changed());
        }
        Ok(())
    })?;
    let picture = drag_picture(a, 256).unwrap_or_default();
    if !source.still_current() {
        // The unhanded completed file still owns only its exact private
        // output and will remove that on drop, never the Gallery source.
        return Err(changed());
    }
    Ok(CompletedGalleryDrag { file, picture })
}

/// Two artworks may share names; two native drag operations must never
/// share the same path, while keeping the correct filename at the leaf.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub(crate) fn drag_file(
    source: &crate::gallery::ReviewedDragOut,
    format: Format,
) -> Result<CompletedGalleryDrag, String> {
    drag_file_in(source, format, &std::env::temp_dir(), &crate::held_artwork::locks())
}

/// A dragged artwork's reviewed thumbnail fitted in `side` pixels, on white, as a PNG.
fn drag_picture(artwork: &menrva_core::GalleryArtwork, side: u32) -> Option<Vec<u8>> {
    let decoded = crate::gallery::drag_thumbnail(artwork)?;
    let [w, h] = decoded.size;
    let rgba: Vec<u8> = decoded.pixels.into_iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
    let pixels = image::RgbaImage::from_raw(u32::try_from(w).ok()?, u32::try_from(h).ok()?, rgba)?;
    let thumbnail = image::DynamicImage::ImageRgba8(pixels).thumbnail(side, side).to_rgba8();
    let mut on_white =
        image::RgbaImage::from_pixel(thumbnail.width(), thumbnail.height(), image::Rgba([255, 255, 255, 255]));
    image::imageops::overlay(&mut on_white, &thumbnail, 0, 0);
    let mut png = Vec::new();
    on_white.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some(png)
}

/// `path`, ending in `.extension`. A name typed without it (not every system's dialog puts it on)
/// has it after all of it, "Cat v1.2" never made "Cat v1", and a number where a file is called that
/// already: the dialog asked nothing about writing over that one.
fn with_extension(path: PathBuf, extension: &str) -> PathBuf {
    let typed = extension_of(&path);
    // (a picture's, spelt its other way, is its own)
    if typed == extension.to_lowercase() || matches!((extension, typed.as_str()), ("jpg", "jpeg") | ("tiff", "tif")) {
        return path;
    }
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { return path };
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    free_names(&dir, vec![name], extension).pop().unwrap_or(path)
}

/// A new number for a package's layer ids.
fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebrand_data_root_preserves_existing_legacy_and_refuses_conflict() {
        let dir = folder("menrva-data-root");
        let legacy = dir.join("procraft");
        let current = dir.join("menrva");
        assert_eq!(choose_app_dir(&legacy, &current).unwrap(), current);
        assert!(!legacy.exists() && !current.exists(), "root selection creates nothing");
        std::fs::create_dir_all(&current).unwrap();
        std::fs::write(current.join("interface"), "new preference").unwrap();
        assert_eq!(choose_app_dir(&legacy, &current).unwrap(), current);
        assert!(!legacy.exists());
        std::fs::remove_dir_all(&current).unwrap();

        for name in ["artworks/stack/a/layers", "open", "plugins/data", "brushes"] {
            std::fs::create_dir_all(legacy.join(name)).unwrap();
        }
        let files = [
            ("artworks/stack/a/artwork.json", b"legacy format and identity".as_slice()),
            ("artworks/stack/a/layers/1.png", b"paint bytes"),
            ("artworks/stack/a/undo-history", b"undo bytes"),
            ("open/stack-a.lock", b"lock identity"),
            ("plugins/data/kept", b"plugin bytes"),
            ("brushes/library", b"brush bytes"),
            ("interface", b"legacy preference"),
            ("workspaces-v1", b"workspace bytes"),
        ];
        for (name, bytes) in files {
            std::fs::write(legacy.join(name), bytes).unwrap();
        }
        assert_eq!(choose_app_dir(&legacy, &current).unwrap(), legacy);
        assert!(!current.exists(), "do not move or duplicate existing gallery");
        std::fs::create_dir_all(&current).unwrap();
        std::fs::write(current.join("interface"), b"distinct new preference").unwrap();
        assert_eq!(choose_app_dir(&legacy, &current).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        for (name, bytes) in files {
            assert_eq!(std::fs::read(legacy.join(name)).unwrap(), bytes);
        }
        assert_eq!(std::fs::read(current.join("interface")).unwrap(), b"distinct new preference");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rebrand_data_root_refuses_non_directory_instead_of_hiding_it() {
        let dir = folder("menrva-root-file");
        let legacy = dir.join("ProCraft");
        let current = dir.join("Menrva");
        std::fs::write(&legacy, b"not a directory").unwrap();
        assert_eq!(choose_app_dir(&legacy, &current).unwrap_err().kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(std::fs::read(&legacy).unwrap(), b"not a directory");
        assert!(!current.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn rebrand_data_root_handles_alias_without_moving_and_refuses_dangling_link() {
        use std::os::unix::fs::symlink;
        let dir = folder("menrva-root-alias");
        let legacy = dir.join("procraft");
        let current = dir.join("menrva");
        std::fs::create_dir(&legacy).unwrap();
        std::fs::write(legacy.join("interface"), b"kept").unwrap();
        symlink(&legacy, &current).unwrap();
        assert_eq!(choose_app_dir(&legacy, &current).unwrap(), legacy);
        assert_eq!(std::fs::read(current.join("interface")).unwrap(), b"kept");
        std::fs::remove_file(&current).unwrap();
        symlink(dir.join("absent"), &current).unwrap();
        assert!(choose_app_dir(&legacy, &current).is_err(), "dangling alias is not absent");
        assert!(std::fs::symlink_metadata(&current).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(legacy.join("interface")).unwrap(), b"kept");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Several artworks shared into a folder leave the files there alone, and each other's.
    #[test]
    fn native_brush_set_and_brush_byte_exports_same_stem_preserve_existing_sibling_and_exact_readback() {
        let root = folder("brush-set-byte-export");
        let session = CanvasSession::new(48, 48);
        assert!(session.prepare_offscreen(), "actual native brush renderer required");
        let i = session.new_brush_set();
        let set = session.brush_library()[i as usize].id;
        assert!(session.rename_brush_set_by_id(set, "Export study".to_owned())); // i18n: literal — synthetic set name
        let brush = session.new_brush_by_id(set).unwrap();
        assert!(session.rename_brush_by_id(brush, "Selected brush".to_owned())); // i18n: literal — synthetic brush name
        let set_bytes = session.brush_set_as_file_by_id(set).expect("actual brush set exporter");
        let brush_bytes = session.brush_as_file_by_id(brush).expect("actual brush exporter");
        assert_ne!(set_bytes, brush_bytes);
        session.release_canvas();
        drop(session);

        // Both are legitimate chosen paths. The historical write_whole called with_extension
        // ("next") on either, thereby truncating the same unrelated Study.next.
        let set_path = root.join("Study.brushset");
        let brush_path = root.join("Study.brush");
        let sibling = root.join("Study.next");
        std::fs::write(&set_path, b"previous chosen brush set").unwrap();
        std::fs::write(&brush_path, b"previous chosen brush").unwrap();
        std::fs::write(&sibling, b"unrelated same-stem sibling").unwrap();

        // Stage two operations on independent threads, with both complete reservations kept
        // alive before either publishing. Confirm there is no shared staging path.
        let (set_out, brush_out) = std::thread::scope(|scope| {
            let a = scope.spawn(|| stage_selected_byte_export(ExportTarget::chosen(set_path.clone()), &set_bytes));
            let b = scope.spawn(|| stage_selected_byte_export(ExportTarget::chosen(brush_path.clone()), &brush_bytes));
            (a.join().unwrap().unwrap(), b.join().unwrap().unwrap())
        });
        assert_ne!(set_out.stage.single_path().unwrap(), brush_out.stage.single_path().unwrap());
        assert_eq!(std::fs::read(set_out.stage.single_path().unwrap()).unwrap(), set_bytes);
        assert_eq!(std::fs::read(brush_out.stage.single_path().unwrap()).unwrap(), brush_bytes);
        assert_eq!(std::fs::read(&set_path).unwrap(), b"previous chosen brush set");
        assert_eq!(std::fs::read(&brush_path).unwrap(), b"previous chosen brush");
        assert_eq!(std::fs::read(&sibling).unwrap(), b"unrelated same-stem sibling");
        std::thread::scope(|scope| {
            let a = scope.spawn(move || set_out.publish());
            let b = scope.spawn(move || brush_out.publish());
            a.join().unwrap().unwrap();
            b.join().unwrap().unwrap();
        });
        assert_eq!(std::fs::read(&set_path).unwrap(), set_bytes);
        assert_eq!(std::fs::read(&brush_path).unwrap(), brush_bytes);
        assert_eq!(std::fs::read(&sibling).unwrap(), b"unrelated same-stem sibling");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 3);

        // The actual saved set is accepted by the native brush importer, with its
        // authored set and brush titles, not merely a plausible file extension.
        let reopened = CanvasSession::new(16, 16);
        let imported = reopened.import_brushes(std::fs::read(&set_path).unwrap()).expect("native set readback");
        let library = reopened.brush_library();
        let study = &library[imported as usize];
        assert_eq!(study.name, "Export study"); // i18n: literal — synthetic set name
        assert_eq!(study.brushes.len(), 1);
        assert_eq!(study.brushes[0].name, "Selected brush"); // i18n: literal — synthetic brush name
        reopened.release_canvas();
        drop(reopened);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn selected_byte_export_drop_and_destination_refusal_leave_real_old_files() {
        let root = folder("selected-byte-export-refusal");
        let chosen = root.join("Study.brushset");
        let sibling = root.join("Study.next");
        std::fs::write(&chosen, b"previous chosen file").unwrap();
        std::fs::write(&sibling, b"unrelated sibling").unwrap();

        // The native picker cancel never creates a stage. Dropping any uncommitted
        // result also leaves both old files and no staging directory.
        let declined = stage_selected_byte_export(ExportTarget::chosen(chosen.clone()), b"new encoded data").unwrap();
        let staged_path = declined.stage.single_path().unwrap().to_path_buf();
        assert_eq!(std::fs::read(&staged_path).unwrap(), b"new encoded data");
        drop(declined);
        assert!(!staged_path.exists());
        assert_eq!(std::fs::read(&chosen).unwrap(), b"previous chosen file");
        assert_eq!(std::fs::read(&sibling).unwrap(), b"unrelated sibling");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);

        // The file picker approved this particular existing file. A new writer at the
        // chosen name after staging isn't that approved file, and must remain whole.
        let old = stage_selected_byte_export(ExportTarget::chosen(chosen.clone()), b"our complete bytes").unwrap();
        std::fs::write(&chosen, b"new unrelated destination").unwrap();
        assert!(old.publish().is_err());
        assert_eq!(std::fs::read(&chosen).unwrap(), b"new unrelated destination");
        assert_eq!(std::fs::read(&sibling).unwrap(), b"unrelated sibling");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);

        // Absent destination collision is independently create-only. Both exporters
        // choose it while absent, but only one completed file can be published.
        let absent = root.join("Untitled.brushset");
        let first = stage_selected_byte_export(ExportTarget::chosen(absent.clone()), b"first bytes").unwrap();
        let second = stage_selected_byte_export(ExportTarget::chosen(absent.clone()), b"second bytes").unwrap();
        std::thread::scope(|scope| {
            let a = scope.spawn(move || first.publish());
            let b = scope.spawn(move || second.publish());
            let (a, b) = (a.join().unwrap(), b.join().unwrap());
            assert_ne!(a.is_ok(), b.is_ok());
            assert_eq!(
                std::fs::read(&absent).unwrap(),
                if a.is_ok() { b"first bytes".as_slice() } else { b"second bytes".as_slice() }
            );
        });
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 3);

        // Exact picker semantics: a user may choose a filename ending in .next or no
        // extension. Don't append, replace its suffix, or touch another same-stem file.
        let typed = root.join("Exact.next");
        std::fs::write(&typed, b"approved exact file").unwrap();
        stage_selected_byte_export(ExportTarget::chosen(typed.clone()), b"exact selected bytes")
            .unwrap()
            .publish()
            .unwrap();
        assert_eq!(std::fs::read(&typed).unwrap(), b"exact selected bytes");
        let plain = root.join("Exact");
        stage_selected_byte_export(ExportTarget::chosen(plain.clone()), b"plain selected bytes")
            .unwrap()
            .publish()
            .unwrap();
        assert_eq!(std::fs::read(&plain).unwrap(), b"plain selected bytes");
        assert_eq!(std::fs::read(&typed).unwrap(), b"exact selected bytes");
        assert_eq!(std::fs::read(&sibling).unwrap(), b"unrelated sibling");

        // The ordinary directory error is also a refusal; do not recreate ancestors
        // or touch an unrelated same-stem file in the existing root.
        let missing_parent = root.join("absent-folder").join("Study.brushset");
        assert!(stage_selected_byte_export(ExportTarget::chosen(missing_parent), b"no directory").is_err());
        assert!(!root.join("absent-folder").exists());
        assert_eq!(std::fs::read(&sibling).unwrap(), b"unrelated sibling");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 5);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn selected_byte_export_refusal_and_cancel_do_not_remove_replaced_or_unknown_stage_payloads() {
        let root = folder("selected-byte-export-foreign-stage");
        let destination = root.join("Study.brushset");
        let previous = b"previous chosen file";
        let bytes = b"our complete encoded bytes";
        let foreign = vec![0x5a; bytes.len()];
        std::fs::write(&destination, previous).unwrap();

        let mut preserved = Vec::new();
        for publish in [false, true] {
            let staged = stage_selected_byte_export(ExportTarget::chosen(destination.clone()), bytes).unwrap();
            let path = staged.stage.single_path().unwrap().to_path_buf();
            let area = path.parent().unwrap().to_path_buf();
            let displaced = area.join("displaced-original");
            std::fs::rename(&path, &displaced).unwrap();
            std::fs::write(&path, &foreign).unwrap();
            if publish {
                assert!(staged.publish().is_err());
            } else {
                drop(staged);
            }
            assert_eq!(std::fs::read(&destination).unwrap(), previous);
            assert_eq!(std::fs::read(&path).unwrap(), foreign);
            assert_eq!(std::fs::read(&displaced).unwrap(), bytes);
            preserved.push((path, displaced));
        }

        // An unrelated sibling, even inside the admitted directory, does not
        // prevent an unchanged original payload from being cleaned on cancel.
        let staged = stage_selected_byte_export(ExportTarget::chosen(destination.clone()), bytes).unwrap();
        let path = staged.stage.single_path().unwrap().to_path_buf();
        let unknown = path.parent().unwrap().join("unrelated-sibling");
        std::fs::write(&unknown, &foreign).unwrap();
        drop(staged);
        assert!(!path.exists());
        assert_eq!(std::fs::read(&unknown).unwrap(), foreign);
        assert_eq!(std::fs::read(&destination).unwrap(), previous);

        // A fresh explicit retry still succeeds and leaves every unverified
        // earlier byte alone, including both substituted payloads.
        stage_selected_byte_export(ExportTarget::chosen(destination.clone()), bytes).unwrap().publish().unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), bytes);
        assert_eq!(std::fs::read(&unknown).unwrap(), foreign);
        for (path, original) in preserved {
            assert_eq!(std::fs::read(path).unwrap(), foreign);
            assert_eq!(std::fs::read(original).unwrap(), bytes);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn selected_byte_export_hard_link_fallback_retires_only_actual_published_source_link() {
        let root = folder("selected-byte-export-hard-link-cleanup");
        let target = root.join("Study.brushset");
        let bytes = b"complete encoded bytes";
        let staged = stage_selected_byte_export(ExportTarget::chosen(target.clone()), bytes).unwrap();
        let source = staged.stage.single_path().unwrap().to_path_buf();
        let area = source.parent().unwrap().to_path_buf();
        // Exercise the actual existing no-clobber fallback independently of
        // the native exclusive-rename availability on the test filesystem.
        if finish_new_export(&source, &target, Ok(false)).is_err() {
            // A filesystem without hard links may refuse. Never fall back to copy.
            assert!(!target.exists());
            drop(staged);
            assert!(!area.exists());
            std::fs::remove_dir_all(root).unwrap();
            return;
        }
        assert_eq!(std::fs::read(&target).unwrap(), bytes);
        staged.cleanup_published_link();
        assert!(!source.exists());
        drop(staged);
        assert!(!area.exists());
        assert_eq!(std::fs::read(&target).unwrap(), bytes);

        // A replacement following the successful hard link is no longer
        // the held file. Neither normal drop nor special link cleanup can
        // remove the unrelated owner, while the published bytes survive.
        let next = root.join("Another.brushset");
        let staged = stage_selected_byte_export(ExportTarget::chosen(next.clone()), bytes).unwrap();
        let source = staged.stage.single_path().unwrap().to_path_buf();
        finish_new_export(&source, &next, Ok(false)).unwrap();
        std::fs::remove_file(&source).unwrap();
        let unrelated = vec![0x6a; bytes.len()];
        std::fs::write(&source, &unrelated).unwrap();
        staged.cleanup_published_link();
        drop(staged);
        assert_eq!(std::fs::read(&source).unwrap(), unrelated);
        assert_eq!(std::fs::read(&next).unwrap(), bytes);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn files_shared_into_a_folder_replace_none_there() {
        let dir = std::env::temp_dir().join(format!("procraft-desk-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        std::fs::write(dir.join("Cat.png"), "there").expect("a file");
        std::fs::write(dir.join("Dog.psd"), "there").expect("a file");
        let names = ["Cat", "cat", "Dog", "Dog"].map(String::from).to_vec();
        let named: Vec<String> = free_names(&dir, names, "png")
            .iter()
            .map(|p| p.file_name().expect("named").to_string_lossy().into_owned())
            .collect();
        assert_eq!(named, ["Cat 2.png", "cat 3.png", "Dog.png", "Dog 2.png"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_import_role_uses_actual_directory_names_and_explicit_companion_reads_fail_closed() {
        let dir = folder("import-role-zip-companions");
        let zip = |name: &str, entries: &[&str]| {
            let path = dir.join(name);
            let mut writer = menrva_engine::zip::ZipWriter::new();
            for entry in entries {
                writer.add(entry, b"x");
            }
            std::fs::write(&path, writer.finish()).unwrap();
            path
        };
        let model_zip = zip("actual-model.zip", &["mesh/mesh.obj", "mesh/mesh.mtl"]);
        assert_eq!(import_source(&model_zip), ImportSource::Model { pictures: true, libraries: true });
        let whole = zip("model-artwork.zip", &["artwork.json", "model.obj"]);
        assert_eq!(
            menrva_core::zip_file_kind(whole.to_string_lossy().into_owned()),
            menrva_core::ZipKind::ModelArtwork
        );
        assert_eq!(import_source(&whole), ImportSource::Artwork, "whole native model artwork is never a raw mesh");
        let ordinary = zip("ordinary-art.zip", &["Document.archive", "random.obj"]);
        assert_eq!(import_source(&ordinary), ImportSource::Artwork);
        let swatches = zip("palette.zip", &["Swatches.json"]);
        assert!(is_palette_file(&swatches));
        assert_eq!(import_source(&dir.join("packed.usdz")), ImportSource::Model { pictures: false, libraries: false });

        let model = dir.join("model.obj");
        std::fs::write(&model, b"v 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nf 1/1 2/2 3/3\n").unwrap();
        let absent = dir.join("missing.mtl");
        assert!(
            open_model(&model, &[model.clone(), absent]).is_err(),
            "explicit missing companion must not silently vanish"
        );
        let d1 = dir.join("one");
        let d2 = dir.join("two");
        std::fs::create_dir_all(&d1).unwrap();
        std::fs::create_dir_all(&d2).unwrap();
        let a = d1.join("Texture.PNG");
        let b = d2.join("texture.png");
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        assert!(open_model(&model, &[model.clone(), a, b]).is_err(), "case-insensitive basename collision must refuse");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn actual_desktop_psd_refusal_does_not_claim_supported_modes_are_unsupported() {
        use menrva_engine::psd::{self, PsdError};
        // Independent minimal PSD/PSB header, zero image resources and layer
        // section, genuine uncompressed planar merged picture, 2x1. No
        // writer that assumes RGB can accidentally validate the wrong header.
        fn raw(big: bool, mode: u16, depth: u16, channels: u16, table: &[u8], planes: &[u8]) -> Vec<u8> {
            let mut out = b"8BPS".to_vec();
            out.extend_from_slice(&(if big { 2u16 } else { 1 }).to_be_bytes());
            out.extend_from_slice(&[0; 6]);
            out.extend_from_slice(&channels.to_be_bytes());
            out.extend_from_slice(&1u32.to_be_bytes());
            out.extend_from_slice(&2u32.to_be_bytes());
            out.extend_from_slice(&depth.to_be_bytes());
            out.extend_from_slice(&mode.to_be_bytes());
            out.extend_from_slice(&(table.len() as u32).to_be_bytes());
            out.extend_from_slice(table);
            out.extend_from_slice(&0u32.to_be_bytes()); // image resources
            if big {
                out.extend_from_slice(&0u64.to_be_bytes());
            } else {
                out.extend_from_slice(&0u32.to_be_bytes());
            }
            out.extend_from_slice(&0u16.to_be_bytes()); // raw compression
            out.extend_from_slice(planes);
            out
        }
        let root = folder("psd-actual-supported-refusal");
        let mut table = vec![0; 768];
        (table[5], table[256 + 5], table[512 + 5]) = (10, 20, 30);
        (table[9], table[256 + 9], table[512 + 9]) = (80, 90, 100);
        let f32s = [1.0f32, 0.0, 0.0, 1.0, 0.0, 0.0].into_iter().flat_map(f32::to_be_bytes).collect::<Vec<_>>();
        let gallery = menrva_core::ArtworkStore::open(root.join("gallery").to_string_lossy().into_owned());
        for big in [false, true] {
            let cases: [(&str, Vec<u8>, [u8; 8]); 5] = [
                ("bitmap", raw(big, 0, 1, 1, &[], &[0b1000_0000]), [0, 0, 0, 255, 255, 255, 255, 255]),
                ("grey", raw(big, 1, 8, 1, &[], &[19, 197]), [19, 19, 19, 255, 197, 197, 197, 255]),
                ("indexed", raw(big, 2, 8, 1, &table, &[5, 9]), [10, 20, 30, 255, 80, 90, 100, 255]),
                ("lab", raw(big, 9, 8, 3, &[], &[0, 255, 128, 128, 128, 128]), [0, 0, 0, 255, 255, 255, 255, 255]),
                ("rgb-f32", raw(big, 3, 32, 3, &[], &f32s), [255, 0, 0, 255, 0, 255, 0, 255]),
            ];
            let ext = if big { "psb" } else { "psd" };
            for (name, bytes, expected) in cases {
                let path = root.join(format!("{name}.{ext}"));
                std::fs::write(&path, &bytes).unwrap();
                let parsed = psd::read(&bytes).expect("supported real planar sample");
                assert_eq!(parsed.pixels.len(), 1);
                assert_eq!(parsed.pixels[0].1, expected);
                let (session, package) =
                    open_artwork_files(vec![path.clone()]).expect("actual desktop import accepts its supported modes");
                assert!(package.is_none(), "opened PSD is an independent editable native artwork");
                assert_eq!((session.info().width, session.info().height), (2, 1));
                assert!(session.layers().iter().any(|l| l.name == "Layer 1"));
                drop(session);
                assert_eq!(std::fs::read(&path).unwrap(), bytes);
            }
            for (name, bytes, reason) in [
                ("multichannel", raw(big, 7, 8, 3, &[], &[1, 2, 3, 4, 5, 6]), "colour mode"),
                ("bad-depth", raw(big, 3, 4, 3, &[], &[1, 2, 3]), "bit depth"),
            ] {
                let path = root.join(format!("{name}.{ext}"));
                std::fs::write(&path, &bytes).unwrap();
                assert_eq!(psd::read(&bytes).err(), Some(PsdError::Unsupported(reason)));
                let message = open_psd(&path, name).err().expect("actual desktop refusal");
                // This is the exact reason forwarded through open_artwork_files'
                // existing error dialog, shared with Android and iOS.
                assert_eq!(message, tr("This kind of PSD can't be opened."));
                let target = gallery.new_folder(None);
                assert_eq!(
                    import_psd(path.to_string_lossy().into_owned(), target.clone(), name.into()),
                    PsdOutcome::Unsupported
                );
                assert!(!Path::new(&target).join("artwork.json").exists());
                assert!(!Path::new(&target).join("layers").exists());
                assert!(gallery.list(None).is_empty());
                assert_eq!(std::fs::read(&path).unwrap(), bytes);
            }
        }
        let damaged = root.join("damaged.psd");
        std::fs::write(&damaged, b"not a PSD").unwrap();
        assert_eq!(open_psd(&damaged, "damaged").err().unwrap(), tr("It isn't a PSD, or it's damaged."));
        assert_eq!(std::fs::read(damaged).unwrap(), b"not a PSD");
        drop(gallery);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn actual_desktop_openraster_import_is_independent_layered_artwork() {
        let dir = folder("openraster-desktop");
        let source = dir.join("exchange.ora");
        let mut picture = Vec::new();
        {
            let mut e = png::Encoder::new(&mut picture, 2, 3);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            let mut out = e.write_header().unwrap();
            out.write_image_data(&[31, 63, 127, 255].repeat(6)).unwrap();
            out.finish().unwrap();
        }
        let mut zip = menrva_engine::zip::ZipWriter::new();
        zip.add_aligned("mimetype", b"image/openraster", 1);
        zip.add("stack.xml",br#"<image version="0.0.6" w="2" h="3"><stack><layer name="Real ORA source" src="data/layer.png"/></stack></image>"#);
        zip.add("data/layer.png", &picture);
        zip.add("mergedimage.png", &picture);
        zip.add("Thumbnails/thumbnail.png", &picture);
        std::fs::write(&source, zip.finish()).unwrap();
        let bytes = std::fs::read(&source).unwrap();
        assert_eq!(import_source(&source), ImportSource::Artwork);
        assert_eq!(Format::Ora.name(), "OpenRaster");
        assert_eq!(Format::Ora.extension(), "ora");
        let (session, package) = open_artwork_files(vec![source.clone()]).expect("real ORA desktop import");
        assert!(package.is_none(), "ORA is neither a model nor a compatible time-lapse package");
        assert_eq!((session.info().width, session.info().height), (2, 3));
        assert!(session.layers().iter().any(|l| l.name == "Real ORA source"));
        assert_eq!(std::fs::read(source).unwrap(), bytes);
        drop(session);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Every file dialog and message box the app opens is made by `dialog()` or `message`, so
    /// each belongs to the app's window: opened from anywhere else (an export's Save dialog in
    /// full screen above all), one could open behind the window, unseen, the app waiting on it.
    #[test]
    fn every_dialog_is_made_where_it_is_given_the_window() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![src];
        let mut made = Vec::new();
        while let Some(at) = files.pop() {
            for entry in std::fs::read_dir(&at).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    files.push(path);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
                // the app's code, not its tests (this one names them)
                let code = text.split("\n#[cfg(test)]\nmod tests").next().unwrap_or("");
                for (n, line) in code.lines().enumerate() {
                    let code = line.split("//").next().unwrap_or("");
                    let names = ["FileDialog::new", "MessageDialog::new", "AsyncFileDialog", "AsyncMessageDialog"];
                    if names.iter().any(|name| code.contains(name)) {
                        made.push(format!("{}:{}", path.file_name().unwrap().to_string_lossy(), n + 1));
                    }
                }
            }
        }
        made.sort();
        // the two in this file: `dialog()`'s and `message()`'s
        assert_eq!(made.len(), 2, "{made:?}");
        assert!(made.iter().all(|m| m.starts_with("files.rs:")), "{made:?}");
        let here = include_str!("files.rs").replace("\r\n", "\n");
        for (made_by, name) in [
            ("pub fn dialog() -> FileDialog {", "FileDialog::new()"),
            ("fn message() -> MessageDialog {", "MessageDialog::new()"),
        ] {
            let body = here.split(made_by).nth(1).expect(made_by);
            let body = &body[..body.find("\n}").expect("its end")];
            assert!(body.contains(name) && body.contains(".set_parent(window)"), "{made_by}");
        }
    }

    /// A file made copied where the person picks is there whole, or not at all: a copy that can't
    /// be put in place leaves nothing begun beside it (it wrote straight over the place before,
    /// and one cut short looked made).
    #[test]
    fn a_copy_is_whole_or_leaves_nothing() {
        let dir = folder("copy-whole");
        let from = dir.join("made.mp4");
        std::fs::write(&from, [1u8, 2, 3]).unwrap();
        let to = dir.join("picked.mp4");
        copy_whole(&from, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), [1, 2, 3]);
        // a place that can't take it (a folder there): nothing left beside it
        let taken = dir.join("a folder.mp4");
        std::fs::create_dir_all(taken.join("inside")).unwrap();
        assert!(copy_whole(&from, &taken).is_err());
        let left: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!left.iter().any(|n| n.ends_with(".part")), "{left:?}");
    }

    #[test]
    fn a_new_artwork_records_its_time_lapse_as_its_preset_says() {
        let dir = folder("preset-time-lapse");
        let mut preset = menrva_core::standard_presets().remove(0);
        (preset.time_lapse_resolution, preset.time_lapse_quality, preset.time_lapse_hevc) = (2, 3, true);
        keep_preset_time_lapse(&preset, &dir.to_string_lossy());
        let settings = menrva_core::TimeLapse::new(dir.to_string_lossy().into_owned()).settings();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(settings, menrva_core::TimeLapseSettings { resolution: 2, quality: 3, hevc: true });
    }

    /// A new artwork is in the gallery from the moment it is made, with nothing painted yet (the
    /// app ended before a change is kept loses nothing of it); one already saved isn't saved again.
    #[test]
    fn a_new_artwork_is_in_the_gallery_from_the_start() {
        let root = folder("new-artwork");
        let store = menrva_core::ArtworkStore::open(root.to_string_lossy().into_owned());
        let mut made = Vec::new();
        for n in 0..5 {
            let session = CanvasSession::new(64 + n, 48);
            let dir = store.new_folder(None);
            await_initial_artwork(&session, &dir);
            let doc = Path::new(&dir).join("artwork.json");
            let bytes = std::fs::read(&doc).unwrap();
            // Starting the real keeper again, with an exact whole receipt, remains idle.
            let before = session.activity().autosave_looks;
            Arc::clone(&session).start_autosave(dir.clone());
            std::thread::sleep(std::time::Duration::from_millis(200));
            session.stop_autosave();
            assert_eq!(session.activity().autosave_looks, before, "saved once");
            assert_eq!(std::fs::read(doc).unwrap(), bytes);
            made.push(dir);
        }
        let shown: Vec<String> = store
            .list(None)
            .into_iter()
            .filter_map(|e| match e {
                menrva_core::GalleryEntry::Artwork { artwork } => Some(artwork.dir),
                menrva_core::GalleryEntry::Stack { .. } => None,
            })
            .collect();
        let _ = std::fs::remove_dir_all(&root);
        println!("new artworks made: {}, in the gallery: {}", made.len(), shown.len());
        made.sort();
        let mut shown = shown;
        shown.sort();
        assert_eq!(shown, made);
    }

    #[test]
    fn a_message_has_other_ways_of_showing_with_its_words_in_each() {
        let ways = other_dialogs("No drawing", "no GPU");
        assert_eq!(ways.map(|(program, _)| program), ["kdialog", "xmessage", "notify-send"]);
        for (_, args) in other_dialogs("No drawing", "no GPU") {
            assert!(args.iter().any(|a| a.contains("no GPU")), "{args:?}");
        }
    }

    /// Share log saves both runs' logs and the GPU start record whole into one file, its dialog
    /// beginning in the Downloads folder (beside the logs when there is none), and it says so when
    /// it can't be saved.
    #[test]
    fn share_log_saves_both_logs_and_the_gpu_start_record_in_one_file() {
        let app = folder("share-log-app");
        std::fs::write(
            app.join("procraft.log"),
            "this run's line
",
        )
        .unwrap();
        std::fs::write(
            app.join("procraft-previous.log"),
            "the run before's line
",
        )
        .unwrap();
        std::fs::write(
            app.join("gpu-start.txt"),
            "3 drew
",
        )
        .unwrap();
        let home = folder("share-log-home");
        // no Downloads folder: beside the logs; then the Downloads folder
        assert_eq!(log_share_folder(&app, Some(&home)), app);
        assert_eq!(log_share_folder(&app, None), app);
        let downloads = home.join("Downloads");
        std::fs::create_dir(&downloads).unwrap();
        assert_eq!(log_share_folder(&app, Some(&home)), downloads);
        let to = downloads.join(SHARED_LOG);
        assert!(save_log_to_share(&app, &to));
        let text = std::fs::read_to_string(&to).unwrap();
        for part in [
            "GPU start record (gpu-start.txt): 3 drew",
            "===== This run (procraft.log) =====
this run's line
",
            "===== The run before (procraft-previous.log) =====
the run before's line
",
        ] {
            assert!(text.contains(part), "{part:?} not in {text}");
        }
        // saved whole: nothing left beside it
        assert_eq!(std::fs::read_dir(&downloads).unwrap().count(), 1);
        // saved again over the last one
        std::fs::write(
            app.join("procraft.log"),
            "a later line
",
        )
        .unwrap();
        assert!(save_log_to_share(&app, &to));
        assert!(std::fs::read_to_string(&to).unwrap().contains("a later line"));
        // a place it can't be saved (a file where its folder goes): not saved, to be said
        let blocked = home.join("a file");
        std::fs::write(&blocked, "").unwrap();
        assert!(!save_log_to_share(&app, &blocked.join(SHARED_LOG)));
        for dir in [app, home] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("procraft-place-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Two artworks' layers shared as PNGs into one folder: "Layer 1.png" of the second went over the
    /// first's, unasked. One that fails, or is cancelled, leaves the folder as it was.
    #[test]
    fn layers_shared_into_a_folder_write_over_none_there() {
        let dir = folder("layer-pngs");
        std::fs::write(dir.join("Layer 1.png"), b"the first artwork's").unwrap();
        let write = |into: String, names: &[&str]| -> Vec<String> {
            std::fs::create_dir_all(&into).unwrap();
            let paths = names.iter().map(|n| Path::new(&into).join(n));
            paths
                .map(|p| {
                    std::fs::write(&p, b"the second's").unwrap();
                    p.to_string_lossy().into_owned()
                })
                .collect()
        };
        let there = || {
            let mut names: Vec<String> = std::fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        let made = pngs_into(&dir, |into| Ok(write(into, &["Layer 1.png", "Layer 2.png"]))).unwrap();
        assert!(!dir.join("Layer 1 2.png").exists() && !dir.join("Layer 2.png").exists());
        assert_eq!(place_written(vec![made], true), Ok(false));
        assert_eq!(there(), ["Layer 1.png"]);
        let made = pngs_into(&dir, |into| Ok(write(into, &["Layer 1.png", "Layer 2.png"]))).unwrap();
        assert_eq!(place_written(vec![made], false), Ok(true));
        assert_eq!(there(), ["Layer 1 2.png", "Layer 1.png", "Layer 2.png"]);
        assert_eq!(std::fs::read(dir.join("Layer 1.png")).unwrap(), b"the first artwork's");
        std::fs::remove_file(dir.join("Layer 1 2.png")).unwrap();
        std::fs::remove_file(dir.join("Layer 2.png")).unwrap();
        let failed = pngs_into(&dir, |into| {
            write(into, &["Layer 1.png"]);
            Err(menrva_core::MobileError::File { reason: "the disk is full".into() })
        });
        let left = there();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(failed.is_err());
        assert_eq!(left, ["Layer 1.png"]);
    }

    /// A brush library whose file can't be read is told of, with where it was set aside: the shipped one
    /// was in its place with nothing said, as if all brushes brought in were gone.
    #[test]
    fn a_brush_library_that_cant_be_read_is_told_of() {
        let dir = folder("unread-brushes");
        let open = || open_brushes_in(&CanvasSession::new(64, 64), &dir);
        assert_eq!(open(), BrushesRead::Read, "a first start");
        let library = dir.join("library.json");
        let mut told = Vec::new();
        // (as a power cut leaves it, twice: each has a file of its own; then with nothing in it)
        for left in [vec![0u8; 64], vec![0u8; 32], Vec::new()] {
            std::fs::write(&library, left).unwrap();
            told.push(match open() {
                BrushesRead::Aside(kept) => Ok(std::fs::read(kept).unwrap()),
                other => Err(other),
            });
        }
        // the shipped one kept in its place reads
        assert!(CanvasSession::new(64, 64).keep_brushes(dir.to_string_lossy().into_owned()));
        let read = open();
        // one another program has open (it lets nobody read it) is left where it is (its file longer
        // than when it was last read: as it was then, the app holds it still and needn't read it)
        let mut longer = std::fs::read(&library).unwrap();
        longer.push(b'\n');
        std::fs::write(&library, longer).unwrap();
        #[cfg(windows)]
        let left = {
            use std::os::windows::fs::OpenOptionsExt;
            let _shut = std::fs::OpenOptions::new().read(true).share_mode(4).open(&library).unwrap();
            open()
        };
        #[cfg(not(windows))]
        let left = BrushesRead::Left;
        let there = library.is_file();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(told, [Ok(vec![0u8; 64]), Ok(vec![0u8; 32]), Err(BrushesRead::Empty)]);
        assert_eq!(read, BrushesRead::Read, "told of one that reads");
        assert_eq!((left, there), (BrushesRead::Left, true));
    }

    /// Brush files given on the gallery that can't be kept until a canvas opens are counted, to be told
    /// of: nothing was said, and their brushes never came.
    #[test]
    fn brush_files_that_cant_wait_for_a_canvas_are_counted() {
        let dir = folder("brushes-waiting");
        let (brush, gone) = (dir.join("Ink.brush"), dir.join("Gone.brush"));
        std::fs::write(&brush, b"a brush").unwrap();
        let waiting = dir.join("waiting");
        assert_eq!(keep_pending_in(&waiting, &[brush.clone(), gone]), 1);
        let kept: Vec<PathBuf> = std::fs::read_dir(&waiting).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert!(kept[0].to_string_lossy().ends_with("-0-Ink.brush"), "{kept:?}");
        assert_eq!(std::fs::read(&kept[0]).unwrap(), b"a brush");
        // no folder to be had for them
        let blocked = dir.join("blocked");
        std::fs::write(&blocked, b"not a folder").unwrap();
        let lost = keep_pending_in(&blocked, &[brush.clone(), brush]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(lost, 2);
    }

    /// A name picked without its extension has it after all of it: "Cat v1.2" went over "Cat v1", and
    /// "Cat" over the "Cat.procraft" there, neither asked about.
    #[test]
    fn a_name_picked_without_its_extension_writes_over_nothing() {
        let dir = folder("extension");
        for there in ["Cat v1.procraft", "Cat.procraft"] {
            std::fs::write(dir.join(there), b"there").unwrap();
        }
        let named = |typed: &str, extension: &str| {
            let path = with_extension(dir.join(typed), extension);
            path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        };
        let names = [named("Cat v1.2", "procraft"), named("Cat", "procraft"), named("Cat v1.procraft", "procraft")];
        let pictures = [named("Dog.JPEG", "jpg"), named("Dog.tif", "tiff"), named("Dog 1.5", "png")];
        let _ = std::fs::remove_dir_all(&dir);
        // (one picked with it is the one the dialog asked about)
        assert_eq!(names, ["Cat v1.2.procraft", "Cat 2.procraft", "Cat v1.procraft"]);
        assert_eq!(pictures, ["Dog.JPEG", "Dog.tif", "Dog 1.5.png"]);
    }

    #[test]
    fn a_made_export_replaces_only_the_exact_existing_picker_target() {
        let dir = folder("made");
        let target = dir.join("art.psd");
        let part = dir.join("art.psd.part");
        std::fs::write(&target, b"old").unwrap();
        std::fs::write(&part, b"unrelated").unwrap();
        let made = StagedExport::single(ExportTarget::picked(target.clone(), "psd")).unwrap();
        std::fs::write(made.single_path().unwrap(), b"new").unwrap();
        assert_eq!(place_written(vec![made], false), Ok(true));
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert_eq!(std::fs::read(&part).unwrap(), b"unrelated");
        let staged = StagedExport::single(ExportTarget::picked(target.clone(), "psd")).unwrap();
        std::fs::write(staged.single_path().unwrap(), b"would overwrite").unwrap();
        std::fs::remove_file(&target).unwrap();
        std::fs::write(&target, b"different owner after picker").unwrap();
        assert!(place_written(vec![staged], false).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"different owner after picker");
        // With a missing extension, the dialog's exact path was different.
        // Even an occupied target which appears after naming gets no overwrite consent.
        let chosen = ExportTarget::picked(dir.join("new"), "psd");
        let late = chosen.path.clone();
        let staged = StagedExport::single(chosen).unwrap();
        std::fs::write(staged.single_path().unwrap(), b"new").unwrap();
        std::fs::write(&late, b"late unrelated").unwrap();
        assert!(place_written(vec![staged], false).is_err());
        assert_eq!(std::fs::read(&late).unwrap(), b"late unrelated");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cancelled_export_leaves_what_was_there_as_it_was() {
        let dir = folder("cancelled");
        let target = dir.join("art.psd");
        let part = dir.join("art.psd.part");
        std::fs::write(&target, b"old").unwrap();
        std::fs::write(&part, b"someone else's unfinished file").unwrap();
        let made = StagedExport::single(ExportTarget::picked(target.clone(), "psd")).unwrap();
        let staging = made._area.0.clone();
        std::fs::write(made.single_path().unwrap(), b"new").unwrap();
        assert_eq!(place_written(vec![made], true), Ok(false));
        assert_eq!(std::fs::read(&target).unwrap(), b"old");
        assert_eq!(std::fs::read(&part).unwrap(), b"someone else's unfinished file");
        assert!(!staging.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn export_staging_substitution_is_neither_published_nor_cleaned() {
        let dir = folder("staging-substitution");
        let final_path = dir.join("new.png");
        let stage = StagedExport::single(ExportTarget::picked(final_path.clone(), "png")).unwrap();
        std::fs::write(stage.single_path().unwrap(), b"ours").unwrap();
        let owned = stage._area.0.clone();
        let moved = dir.join("moved-original-owner");
        std::fs::rename(&owned, &moved).unwrap();
        std::fs::create_dir(&owned).unwrap();
        std::fs::write(owned.join("new.png"), b"foreign directory").unwrap();
        assert!(place_written(vec![stage], false).is_err());
        assert!(!final_path.exists());
        assert_eq!(std::fs::read(owned.join("new.png")).unwrap(), b"foreign directory");
        assert_eq!(std::fs::read(moved.join("new.png")).unwrap(), b"ours");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The native path must never replace an existing file or directory.
    #[test]
    fn exclusive_export_publication_refuses_occupied_names_and_publishes_whole_file() {
        let dir = folder("exclusive-export-publish");
        let source = dir.join("complete-encoded.png");
        let occupied = dir.join("existing.png");
        let occupied_directory = dir.join("directory.png");
        let fresh = dir.join("fresh.png");
        std::fs::write(&source, b"complete pixels").unwrap();
        std::fs::write(&occupied, b"another application").unwrap();
        std::fs::create_dir(&occupied_directory).unwrap();
        let conflict = publish_new_export(&source, &occupied).unwrap_err();
        assert_eq!(conflict.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&occupied).unwrap(), b"another application");
        assert!(publish_new_export(&source, &occupied_directory).is_err());
        assert!(occupied_directory.is_dir());
        assert_eq!(std::fs::read(&source).unwrap(), b"complete pixels");
        publish_new_export(&source, &fresh).unwrap();
        assert_eq!(std::fs::read(&fresh).unwrap(), b"complete pixels");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn exclusive_export_publication_preserves_an_occupied_dangling_link() {
        let dir = folder("exclusive-export-link");
        let source = dir.join("complete.png");
        let target = dir.join("chosen.png");
        let absent = dir.join("absent-referent.png");
        std::fs::write(&source, b"ours").unwrap();
        std::os::unix::fs::symlink(&absent, &target).unwrap();
        assert!(publish_new_export(&source, &target).is_err());
        assert_eq!(std::fs::read_link(&target).unwrap(), absent);
        assert!(!absent.exists());
        assert_eq!(std::fs::read(&source).unwrap(), b"ours");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Exercise the two safe publisher branches independently: unavailability
    /// can fall back to a hard link; an ordinary error must not try another op.
    #[test]
    fn exclusive_export_fallback_is_no_clobber_and_only_for_unavailability() {
        let dir = folder("exclusive-export-fallback");
        let source = dir.join("encoded.png");
        let target = dir.join("occupied.png");
        let fresh = dir.join("fresh.png");
        std::fs::write(&source, b"ours").unwrap();
        std::fs::write(&target, b"other bytes").unwrap();
        assert!(finish_new_export(&source, &target, Ok(false)).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"other bytes");
        let denied = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "refused move");
        let err = finish_new_export(&source, &fresh, Err(denied)).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
        assert!(!fresh.exists());
        let linked = finish_new_export(&source, &fresh, Ok(false));
        if linked.is_ok() {
            assert_eq!(std::fs::read(&fresh).unwrap(), b"ours");
        } else {
            assert!(!fresh.exists(), "unsupported hard link cannot leave a partial destination");
        }
        assert_eq!(std::fs::read(&source).unwrap(), b"ours");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Race two actual stage owners to the same absent final name. The only
    /// success is complete and the loser cannot publish, replace or clean it.
    #[test]
    fn exclusive_export_concurrent_publication_has_one_intact_winner() {
        let dir = folder("exclusive-export-races");
        let red = vec![17u8; 16 * 1024];
        let blue = vec![231u8; 16 * 1024];
        for i in 0..16 {
            let target = dir.join(format!("shared-{i}.png"));
            let first = StagedExport::single(ExportTarget::picked(target.clone(), "png")).unwrap();
            let second = StagedExport::single(ExportTarget::picked(target.clone(), "png")).unwrap();
            std::fs::write(first.single_path().unwrap(), &red).unwrap();
            std::fs::write(second.single_path().unwrap(), &blue).unwrap();
            let barrier = std::sync::Barrier::new(2);
            let (a, b) = std::thread::scope(|scope| {
                let a = scope.spawn(|| {
                    barrier.wait();
                    first.publish()
                });
                let b = scope.spawn(|| {
                    barrier.wait();
                    second.publish()
                });
                (a.join().unwrap(), b.join().unwrap())
            });
            let expected = match (a, b) {
                (Ok(()), Err(e)) => {
                    assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
                    &red
                }
                (Err(e), Ok(())) => {
                    assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
                    &blue
                }
                pair => panic!("expected exactly one successful atomic publisher: {pair:?}"),
            };
            drop(first);
            drop(second);
            assert_eq!(&std::fs::read(&target).unwrap(), expected);
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 16, "staging left behind");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn exclusive_export_windows_long_unicode_path_preserves_existing_name() {
        use std::os::windows::ffi::OsStrExt;
        let root = folder("exclusive-export-long-windows");
        let parent = root.join("a".repeat(100)).join("b".repeat(100)).join("c".repeat(100));
        assert!(parent.as_os_str().encode_wide().count() > 260);
        std::fs::create_dir_all(&parent).unwrap();
        let source = parent.join("草稿.png");
        let destination = parent.join("微光🖌.png");
        std::fs::write(&source, b"new pixels").unwrap();
        std::fs::write(&destination, b"existing pixels").unwrap();
        assert!(publish_new_export(&source, &destination).is_err());
        assert_eq!(std::fs::read(&destination).unwrap(), b"existing pixels");
        let fresh = parent.join("新しい絵.png");
        publish_new_export(&source, &fresh).unwrap();
        assert_eq!(std::fs::read(&fresh).unwrap(), b"new pixels");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn native_gallery_drag_equal_titles_have_independent_immutable_files_until_handoff() {
        let root = folder("native-drag-custody");
        let store = menrva_core::ArtworkStore::open(root.join("gallery").to_string_lossy().into_owned());
        let temp = root.join("temporary");
        std::fs::create_dir(&temp).unwrap();
        // An old flat drag path may still be in use by a native recipient.
        let legacy = temp.join("ProCraft drags");
        std::fs::create_dir(&legacy).unwrap();
        let old = legacy.join("Same.png");
        std::fs::write(&old, b"older handed-off bytes").unwrap();

        let colors = [("red", [255u8, 0, 0, 255]), ("blue", [0u8, 0, 255, 255])];
        let mut artworks = Vec::new();
        for (sub, rgba) in colors {
            let input = root.join(sub);
            std::fs::create_dir(&input).unwrap();
            let source = input.join("Same.png");
            image::RgbaImage::from_pixel(32, 32, image::Rgba(rgba)).save(&source).unwrap();
            let (session, _) = open_artwork_files(vec![source]).expect("actual Gallery PNG import");
            assert!(session.prepare_offscreen(), "actual native offscreen device required");
            let dir = store.new_folder(None);
            session.save(dir.clone()).unwrap();
            drop(session);
            let artwork = store.published_artwork_at(&dir).expect("actual saved Gallery artwork");
            assert_eq!(artwork.name, "Same"); // i18n: literal — fixture title
            artworks.push(artwork);
        }
        let gallery = crate::gallery::Gallery::with_store(store.clone());
        let locks = root.join("fixture-locks");
        let red = gallery.reviewed_drag_fixture(&artworks[0].dir).unwrap();
        let blue = gallery.reviewed_drag_fixture(&artworks[1].dir).unwrap();
        let first = drag_file_in(&red, Format::Png, &temp, &locks).unwrap().file.hand_off().unwrap();
        let first_bytes = std::fs::read(&first).unwrap();
        let cancelled = drag_file_in(&blue, Format::Png, &temp, &locks).unwrap();
        let pending = cancelled.file.file.path.clone();
        let pending_directory = cancelled.file.directory.owner.path.clone();
        assert_ne!(first, pending);
        assert_eq!(first.file_name(), pending.file_name());
        assert_eq!(std::fs::read(&first).unwrap(), first_bytes);
        drop(cancelled); // Native mouse released before the file was handed to the OS.
        assert!(!pending.exists());
        assert!(!pending_directory.exists());
        assert_eq!(std::fs::read(&first).unwrap(), first_bytes);
        let second = drag_file_in(&blue, Format::Png, &temp, &locks).unwrap().file.hand_off().unwrap();
        assert_ne!(first, second);
        assert_eq!(first.file_name(), second.file_name());
        assert_eq!(first.file_name().unwrap().to_str(), Some("Same.png"));
        for (path, rgba) in [(&first, colors[0].1), (&second, colors[1].1)] {
            let image = image::open(path).unwrap().to_rgba8();
            assert_eq!(image.dimensions(), (32, 32));
            assert!(image.pixels().all(|p| p.0 == rgba));
        }
        assert_eq!(std::fs::read(&first).unwrap(), first_bytes);
        assert_eq!(std::fs::read(&old).unwrap(), b"older handed-off bytes");
        assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 3);
        drop((red, blue, gallery, store));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_gallery_drag_review_refuses_replaced_source_and_keeps_completed_file_preview_snapshot() {
        use std::fs;
        let root = folder("native-drag-reviewed-source");
        let store = menrva_core::ArtworkStore::open(root.join("gallery").to_string_lossy().into_owned());
        let alternate = menrva_core::ArtworkStore::open(root.join("alternate").to_string_lossy().into_owned());
        let temp = root.join("temporary");
        let locks = root.join("fixture-locks");
        fs::create_dir(&temp).unwrap();
        let seed = |store: &menrva_core::ArtworkStore, color: [u8; 4]| {
            let canvas = CanvasSession::from_image(
                menrva_core::ThumbnailImage { width: 16, height: 12, rgba: color.repeat(192) },
                "Same".to_owned(),
            );
            assert!(canvas.prepare_offscreen(), "actual native drag source required");
            let dir = store.new_folder(None);
            canvas.save(dir.clone()).unwrap();
            dir
        };
        let red = seed(&store, [255, 0, 0, 255]);
        let blue = seed(&alternate, [0, 0, 255, 255]);
        let path = Path::new(&red);
        let document = path.join("artwork.json");
        let blue_doc = Path::new(&blue).join("artwork.json");
        let red_bytes = fs::read(&document).unwrap();
        let blue_bytes = fs::read(&blue_doc).unwrap();
        let modified = fs::metadata(&document).unwrap().modified().unwrap();
        fs::File::options().write(true).open(&blue_doc).unwrap().set_modified(modified).unwrap();
        let displayed = store.published_artwork_at(&red).unwrap();
        let mut gallery = crate::gallery::Gallery::with_store(store.clone());
        let stale = gallery.reviewed_drag_fixture(&red).unwrap();
        let retained_red = root.join("retained-red");
        fs::rename(path, &retained_red).unwrap();
        fs::rename(&blue, path).unwrap();
        assert_eq!(store.published_artwork_at(&red), Some(displayed));
        assert!(drag_file_in(&stale, Format::Png, &temp, &locks).is_err());
        assert_eq!(fs::read_dir(&temp).unwrap().count(), 0);
        assert_eq!(fs::read(retained_red.join("artwork.json")).unwrap(), red_bytes);
        assert_eq!(fs::read(&document).unwrap(), blue_bytes);
        drop(stale);

        // An unavailable lock directory never permits a fail-open worker.
        gallery.refresh();
        let source = gallery.reviewed_drag_fixture(&red).unwrap();
        let obstructed = root.join("foreign-lock-path");
        fs::write(&obstructed, b"foreign lock path").unwrap();
        assert!(drag_file_in(&source, Format::Png, &temp, &obstructed).is_err());
        assert_eq!(fs::read(&obstructed).unwrap(), b"foreign lock path");
        let mut other = crate::held_artwork::Held::default();
        assert!(other.take(&red, &locks));
        assert!(drag_file_in(&source, Format::Png, &temp, &locks).is_err());
        assert_eq!(fs::read_dir(&temp).unwrap().count(), 0);
        other.keep_only(&[]);

        // The actual native renderer finishes encoding before this fixture
        // changes the saved marker. The old output still must not publish
        // to a native recipient or leave an unowned path behind.
        let marker = document.clone();
        let retained_marker = root.join("retained-blue-marker.json");
        let old_marker = retained_marker.clone();
        let exact = blue_bytes.clone();
        let stamp = fs::metadata(&document).unwrap().modified().unwrap();
        NATIVE_DRAG_ENCODED.with(|hook| {
            hook.set(Some(Box::new(move || {
                fs::rename(&marker, &old_marker).unwrap();
                fs::write(&marker, &exact).unwrap();
                fs::File::options().write(true).open(&marker).unwrap().set_modified(stamp).unwrap();
            })))
        });
        assert!(drag_file_in(&source, Format::Png, &temp, &locks).is_err());
        assert!(NATIVE_DRAG_ENCODED.with(|hook| hook.take().is_none()), "actual native writer ran");
        assert_eq!(fs::read_dir(&temp).unwrap().count(), 0);
        assert_eq!(fs::read(&document).unwrap(), blue_bytes);
        assert_eq!(fs::read(&retained_marker).unwrap(), blue_bytes);
        drop(source);

        gallery.refresh();
        let fresh = gallery.reviewed_drag_fixture(&red).unwrap();
        let completed = drag_file_in(&fresh, Format::Png, &temp, &locks).expect("actual original drag snapshot");
        let picture = completed.picture.clone();
        let preview = image::load_from_memory(&picture).unwrap().to_rgba8();
        assert!(preview.pixels().all(|p| p.0 == [0, 0, 255, 255]));
        let file_bytes = fs::read(&completed.file.file.path).unwrap();

        // The completed output no longer needs to reread the saved artwork
        // or thumbnail by path at hand-off. Subsequent source changes must
        // not swap either the original blue file or its matching preview.
        let retained_blue = root.join("retained-blue");
        fs::rename(path, &retained_blue).unwrap();
        fs::rename(&retained_red, path).unwrap();
        assert!(!fresh.still_current());
        assert_eq!(fs::read(&document).unwrap(), red_bytes);
        assert_eq!(fs::read(retained_blue.join("artwork.json")).unwrap(), blue_bytes);
        assert_eq!(completed.picture, picture);
        let handed = completed.file.hand_off().unwrap();
        assert_eq!(fs::read(&handed).unwrap(), file_bytes);
        let encoded = image::open(&handed).unwrap().to_rgba8();
        assert!(encoded.pixels().all(|p| p.0 == [0, 0, 255, 255]));
        assert_eq!(fs::read_dir(&temp).unwrap().count(), 1);
        drop((fresh, other, gallery, alternate, store));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn drag_writer_refusal_and_cancel_preserve_only_verified_owned_paths() {
        let root = folder("drag-writer-custody");
        let name = "Same.png";
        // A failed actual staging operation never leaves a handed-off file.
        let failed = prepare_drag_file(&root, name, |stage| {
            std::fs::write(stage, b"incomplete output").unwrap();
            Err("encoder refused".into()) // i18n: literal — synthetic encoder failure
        });
        assert!(failed.is_err());
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);

        // Another writer occupies the destination while the producer makes its private bytes.
        // The existing exclusive publisher refuses; the foreign file must not be swept.
        let mut occupied = None;
        let collision = prepare_drag_file(&root, name, |stage| {
            let target = stage.parent().unwrap().parent().unwrap().join(name);
            std::fs::write(stage, b"our completed bytes").unwrap();
            std::fs::write(&target, b"foreign completed bytes").unwrap();
            occupied = Some(target);
            Ok(())
        });
        assert!(collision.is_err());
        let occupied = occupied.unwrap();
        assert_eq!(std::fs::read(&occupied).unwrap(), b"foreign completed bytes");
        assert_eq!(std::fs::read_dir(occupied.parent().unwrap()).unwrap().count(), 1);

        // A valid same-byte substitute cannot take over an old cancellation or hand-off.
        let pending =
            prepare_drag_file(&root, name, |stage| std::fs::write(stage, b"ours").map_err(|e| e.to_string())).unwrap();
        let path = pending.file.path.clone();
        let kept = path.with_file_name("kept-owner.png");
        std::fs::rename(&path, &kept).unwrap();
        std::fs::write(&path, b"ours").unwrap();
        assert!(pending.hand_off().is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"ours");
        assert_eq!(std::fs::read(&kept).unwrap(), b"ours");

        let pending =
            prepare_drag_file(&root, name, |stage| std::fs::write(stage, b"cancel me").map_err(|e| e.to_string()))
                .unwrap();
        let directory = pending.directory.owner.path.clone();
        let foreign = directory.join("unrelated.txt");
        std::fs::write(&foreign, b"never owned by the drag").unwrap();
        let path = pending.file.path.clone();
        drop(pending);
        assert!(!path.exists());
        assert_eq!(std::fs::read(&foreign).unwrap(), b"never owned by the drag");
        assert!(directory.is_dir(), "unknown sibling prevents empty-folder cleanup");

        // The operation directory itself may have been moved. A new directory at the old
        // name cannot become the old operation's cleanup owner, even with the same filename.
        let pending = prepare_drag_file(&root, name, |stage| {
            std::fs::write(stage, b"original ready bytes").map_err(|e| e.to_string())
        })
        .unwrap();
        let owned_directory = pending.directory.owner.path.clone();
        let retained_directory = root.join("retained-drag-directory");
        std::fs::rename(&owned_directory, &retained_directory).unwrap();
        std::fs::create_dir(&owned_directory).unwrap();
        std::fs::write(owned_directory.join(name), b"new directory bytes").unwrap();
        drop(pending);
        assert_eq!(std::fs::read(owned_directory.join(name)).unwrap(), b"new directory bytes");
        assert_eq!(std::fs::read(retained_directory.join(name)).unwrap(), b"original ready bytes");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_gallery_backup_retains_review_and_lease_through_exact_archive_publication() {
        use crate::gallery::ReviewedShare;
        use menrva_core::NativeBackupError;
        use std::cell::Cell;
        let root = folder("gallery-reviewed-native-backup");
        let store = menrva_core::ArtworkStore::open(root.join("gallery").to_string_lossy().into_owned());
        let locks = root.join("fixture-locks");
        let destination = root.join("destination");
        std::fs::create_dir(&destination).unwrap();
        let seed = |rgba: [u8; 4]| {
            let session = CanvasSession::new(12, 10);
            assert!(session.prepare_offscreen());
            let id = session
                .insert_image(menrva_core::ThumbnailImage { width: 12, height: 10, rgba: rgba.repeat(120) }, false)
                .unwrap();
            let dir = store.new_folder(None);
            assert!(session.save_if_idle(dir.clone()).unwrap());
            (dir, id)
        };
        let (red, red_layer) = seed([255, 0, 0, 255]);
        let (blue, blue_layer) = seed([0, 0, 255, 255]);
        let reviewed = |dir: &str| {
            ReviewedShare::capture(vec![store.published_artwork_at(dir).unwrap()])
                .unwrap()
                .into_artworks()
                .next()
                .unwrap()
        };
        let doc = |dir: &str| Path::new(dir).join("artwork.json");
        let pixels = |dir: &str, id: u64| Path::new(dir).join(format!("layers/{id}.png"));
        let red_pixels = std::fs::read(pixels(&red, red_layer)).unwrap();
        let blue_pixels = std::fs::read(pixels(&blue, blue_layer)).unwrap();
        let blue_doc = std::fs::read(doc(&blue)).unwrap();
        let picked = destination.join("Chosen.pcbak");
        let existing = destination.join("Previous.pcbak");
        std::fs::write(&existing, b"earlier chosen destination").unwrap();
        let unchanged_destination = || {
            assert_eq!(std::fs::read_dir(&destination).unwrap().count(), 1, "no archive or staging artifact published");
            assert_eq!(std::fs::read(&existing).unwrap(), b"earlier chosen destination");
            assert!(!picked.exists());
        };

        // The actual saved artwork has been reviewed. A normal edit/save
        // by another editor while the information dialog or picker waits
        // cannot be treated as that original selected project.
        let selected = reviewed(&red);
        let edit = CanvasSession::open(red.clone()).unwrap();
        assert!(edit.prepare_offscreen());
        assert!(edit.set_name("Revised after picker".to_owned()));
        assert!(edit.save_if_idle(red.clone()).unwrap());
        drop(edit);
        let updated_doc = std::fs::read(doc(&red)).unwrap();
        assert!(!selected.still_current());
        assert_eq!(ReviewedNativeBackup::hold(selected, &locks).err().unwrap(), changed_gallery_share());
        unchanged_destination();

        // A fresh source selection cannot acquire the real lease while
        // another desktop window owns it, or without an actual lock folder.
        let mut other = crate::held_artwork::Held::default();
        assert!(other.take(&red, &locks));
        assert!(ReviewedNativeBackup::hold(reviewed(&red), &locks).is_err());
        other.keep_only(&[]);
        let bad_locks = root.join("not-a-lock-folder");
        std::fs::write(&bad_locks, b"unrelated file").unwrap();
        assert!(ReviewedNativeBackup::hold(reviewed(&red), &bad_locks).is_err());
        assert_eq!(std::fs::read(&bad_locks).unwrap(), b"unrelated file");
        unchanged_destination();

        // The worker owns the original review even between acquisition
        // and its first plan, and refuses a new valid saved metadata file.
        let job = ReviewedNativeBackup::hold(reviewed(&red), &locks).unwrap();
        assert!(!other.take(&red, &locks));
        let mut newer = updated_doc.clone();
        newer.push(b' ');
        std::fs::write(doc(&red), &newer).unwrap();
        assert!(matches!(job.write(&picked, &|| false, &|_| {}), Err(NativeBackupError::Changed)));
        unchanged_destination();
        assert!(other.take(&red, &locks), "a refused job released its lease");
        other.keep_only(&[]);

        // A vanished saved source after acquiring the lease is also a
        // clear stale-selection refusal, even before path resolution.
        let job = ReviewedNativeBackup::hold(reviewed(&red), &locks).unwrap();
        let away = root.join("temporarily-away");
        std::fs::rename(&red, &away).unwrap();
        assert!(matches!(job.write(&picked, &|| false, &|_| {}), Err(NativeBackupError::Changed)));
        assert_eq!(std::fs::read(away.join("artwork.json")).unwrap(), newer);
        std::fs::rename(&away, &red).unwrap();
        unchanged_destination();

        // This is the actual worker and independent core archive verifier.
        // At 0.95 all source and archive bytes were already checked. A
        // different entirely valid saved project at the same name must
        // still refuse before publishing, leaving both original trees.
        let job = ReviewedNativeBackup::hold(reviewed(&red), &locks).unwrap();
        let retained = root.join("retained-original");
        let observed = Cell::new(false);
        let late = job.write(&picked, &|| false, &|fraction| {
            if fraction == 0.95 {
                assert!(!observed.replace(true));
                let mut contender = crate::held_artwork::Held::default();
                assert!(!contender.take(&red, &locks), "strict lease holds through archive verification");
                std::fs::rename(&red, &retained).unwrap();
                std::fs::rename(&blue, &red).unwrap();
            }
        });
        assert!(observed.get());
        assert!(matches!(late, Err(NativeBackupError::Changed)));
        unchanged_destination();
        assert_eq!(std::fs::read(retained.join("artwork.json")).unwrap(), newer);
        assert_eq!(std::fs::read(retained.join(format!("layers/{red_layer}.png"))).unwrap(), red_pixels);
        assert_eq!(std::fs::read(doc(&red)).unwrap(), blue_doc);
        assert_eq!(std::fs::read(pixels(&red, blue_layer)).unwrap(), blue_pixels);
        std::fs::rename(&red, &blue).unwrap();
        std::fs::rename(&retained, &red).unwrap();
        assert!(other.take(&red, &locks));
        other.keep_only(&[]);

        // Existing exact destination refusal and late Cancel are unchanged.
        let refused = ReviewedNativeBackup::hold(reviewed(&red), &locks).unwrap();
        assert!(matches!(refused.write(&existing, &|| false, &|_| {}), Err(NativeBackupError::Exists)));
        unchanged_destination();
        let cancelled = Cell::new(false);
        let job = ReviewedNativeBackup::hold(reviewed(&red), &locks).unwrap();
        assert!(matches!(
            job.write(&picked, &|| cancelled.get(), &|fraction| {
                if fraction == 0.95 {
                    cancelled.set(true);
                }
            }),
            Err(NativeBackupError::Cancelled)
        ));
        unchanged_destination();

        // Only a fresh explicit review and retry can publish to that same
        // picked path. Restore the actual portable archive and verify its
        // editable native document, exact layer bytes and rendered pixels.
        let job = ReviewedNativeBackup::hold(reviewed(&red), &locks).unwrap();
        let receipt = job.write(&picked, &|| false, &|_| {}).unwrap();
        let archive = std::fs::read(&picked).unwrap();
        let restored_store =
            menrva_core::ArtworkStore::open(root.join("restored-gallery").to_string_lossy().into_owned());
        let (restored, verified) = restored_store.restore_native_backup(&picked, None, &|| false, &|_| {}).unwrap();
        assert_eq!(receipt, verified);
        assert_eq!(std::fs::read(doc(&restored)).unwrap(), newer);
        assert_eq!(std::fs::read(pixels(&restored, red_layer)).unwrap(), red_pixels);
        let reopened = CanvasSession::open(restored).unwrap();
        assert!(reopened.prepare_offscreen());
        let picture = root.join("restored.png");
        reopened.export_png(picture.to_string_lossy().into_owned()).unwrap();
        assert!(image::open(&picture).unwrap().to_rgba8().pixels().all(|p| p.0 == [255, 0, 0, 255]));
        drop(reopened);
        assert_eq!(std::fs::read(&picked).unwrap(), archive);
        assert_eq!(std::fs::read(&existing).unwrap(), b"earlier chosen destination");
        assert_eq!(std::fs::read(doc(&red)).unwrap(), newer);
        assert_eq!(std::fs::read(pixels(&red, red_layer)).unwrap(), red_pixels);
        assert_eq!(std::fs::read(doc(&blue)).unwrap(), blue_doc);
        assert_eq!(std::fs::read(pixels(&blue, blue_layer)).unwrap(), blue_pixels);
        assert_eq!(std::fs::read_dir(&destination).unwrap().count(), 2);
        drop((store, restored_store, other));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_gallery_still_and_pdf_share_keep_original_receipts_across_dialog_and_later_artwork() {
        use crate::gallery::ReviewedShare;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let root = folder("gallery-reviewed-export");
        let store = menrva_core::ArtworkStore::open(root.join("gallery").to_string_lossy().into_owned());
        let locks = root.join("fixture-locks");
        let dest = root.join("destination");
        std::fs::create_dir(&dest).unwrap();
        let colors = [("Cat", [255u8, 0, 0, 255]), ("Dog", [0u8, 0, 255, 255])];
        let mut dirs = Vec::new();
        for (name, rgba) in colors {
            let source = root.join(format!("{name}.png"));
            image::RgbaImage::from_pixel(32, 32, image::Rgba(rgba)).save(&source).unwrap();
            let (session, _) = open_artwork_files(vec![source]).expect("actual Gallery PNG import");
            assert!(session.prepare_offscreen(), "actual offscreen renderer required");
            let dir = store.new_folder(None);
            session.save(dir.clone()).unwrap();
            drop(session);
            dirs.push(dir);
        }
        let current = |index: usize| store.published_artwork_at(&dirs[index]).expect("actual saved artwork");
        let edit = |index: usize, title: &str| {
            let session = CanvasSession::open(dirs[index].clone()).unwrap();
            assert!(session.prepare_offscreen());
            assert!(session.set_name(title.to_owned()));
            session.save(dirs[index].clone()).unwrap();
            drop(session);
        };
        let count = Arc::new(AtomicUsize::new(0));
        let mut open = OpenToExport::default();
        let opened = Arc::clone(&count);
        open.1 = Some(Arc::new(move |_| {
            opened.fetch_add(1, Ordering::SeqCst);
        }));
        let picked = dest.join("Chosen.png");
        std::fs::write(&picked, b"existing picker destination").unwrap();

        // The format popup already admitted this row. A normal save by another editor
        // while the destination picker waits is not authorized by that old receipt.
        let review = ReviewedShare::capture(vec![current(0)]).unwrap();
        edit(0, "Cat revised while choosing"); // i18n: literal — fixture title
        assert!(!review.still_current());
        let targets = review.into_artworks().zip([ExportTarget::chosen(picked.clone())]).collect();
        let result = write_gallery_artworks(targets, Format::Png, 100, &open, &locks, || false, |_| {});
        assert!(result.unwrap_err().contains(changed_gallery_share()));
        assert_eq!(count.load(Ordering::SeqCst), 0, "stale source must not open");
        assert_eq!(std::fs::read(&picked).unwrap(), b"existing picker destination");
        assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 1);

        // Even a still-current closed source may be held by another desktop window.
        let review = ReviewedShare::capture(vec![current(0)]).unwrap();
        let mut held = crate::held_artwork::Held::default();
        assert!(held.take(&dirs[0], &locks));
        let targets = review.into_artworks().zip([ExportTarget::chosen(picked.clone())]).collect();
        assert!(write_gallery_artworks(targets, Format::Png, 100, &open, &locks, || false, |_| {}).is_err());
        assert_eq!(count.load(Ordering::SeqCst), 0);
        assert_eq!(std::fs::read(&picked).unwrap(), b"existing picker destination");
        drop(held);

        // The same source receipts move to the batch worker. A second artwork can change
        // while the first real encoder runs. Keep only the already-completed admitted first.
        let list = vec![current(0), current(1)];
        let review = ReviewedShare::capture(list.clone()).unwrap();
        let destinations = gallery_share_targets(&list, &dest, "png");
        let first = destinations[0].path.clone();
        let second = destinations[1].path.clone();
        let mut done = 0;
        let result = write_gallery_artworks(
            review.into_artworks().zip(destinations).collect(),
            Format::Png,
            100,
            &open,
            &locks,
            || false,
            |n| {
                done = n;
                if n == 1 {
                    edit(1, "Dog revised during earlier export"); // i18n: literal — fixture title
                }
            },
        );
        assert!(result.unwrap_err().contains(changed_gallery_share()));
        assert_eq!(done, 1);
        assert_eq!(count.load(Ordering::SeqCst), 1, "changed second source never opened");
        assert!(!second.exists());
        assert!(image::open(&first).unwrap().to_rgba8().pixels().all(|p| p.0 == colors[0].1));
        assert_eq!(std::fs::read(&picked).unwrap(), b"existing picker destination");
        assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 2);

        // The same exact saved-revision rule applies to each page, but a book is all-or-none.
        let pdf = dest.join("Reviewed.pdf");
        std::fs::write(&pdf, b"previous complete PDF").unwrap();
        let review = ReviewedShare::capture(vec![current(0), current(1)]).unwrap();
        let result = write_gallery_pdf(
            review,
            ExportTarget::chosen(pdf.clone()),
            100,
            &open,
            &locks,
            || false,
            |n| {
                if n == 1 {
                    edit(1, "Dog revised during first PDF page"); // i18n: literal — fixture title
                }
            },
        );
        assert!(result.unwrap_err().contains(changed_gallery_share()));
        assert_eq!(count.load(Ordering::SeqCst), 2, "only first reviewed PDF page opened");
        assert_eq!(std::fs::read(&pdf).unwrap(), b"previous complete PDF");
        assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 3);

        // A freshly reviewed operation succeeds at the same destination with both real pages.
        let review = ReviewedShare::capture(vec![current(0), current(1)]).unwrap();
        assert_eq!(
            write_gallery_pdf(review, ExportTarget::chosen(pdf.clone()), 100, &open, &locks, || false, |_| {}),
            Ok(true)
        );
        let two_pages = std::fs::read(&pdf).unwrap();
        assert!(two_pages.starts_with(b"%PDF-"));
        assert!(String::from_utf8_lossy(&two_pages).contains("/Count 2"));
        assert_eq!(count.load(Ordering::SeqCst), 4);
        assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 3);
        assert_eq!(std::fs::read(&picked).unwrap(), b"existing picker destination");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_gallery_share_rechecks_reviewed_metadata_after_real_encoder_read() {
        use crate::gallery::ReviewedShare;
        let root = folder("gallery-reviewed-late-read");
        let store = menrva_core::ArtworkStore::open(root.join("gallery").to_string_lossy().into_owned());
        let input = root.join("Drawing.png");
        image::RgbaImage::from_pixel(32, 32, image::Rgba([22, 71, 98, 255])).save(&input).unwrap();
        let (session, _) = open_artwork_files(vec![input]).expect("actual Gallery PNG import");
        assert!(session.prepare_offscreen(), "actual offscreen renderer required");
        let dir = store.new_folder(None);
        session.save(dir.clone()).unwrap();
        drop(session);
        let artwork = store.published_artwork_at(&dir).unwrap();
        let review = ReviewedShare::capture(vec![artwork]).unwrap();
        let output = root.join("Chosen.png");
        std::fs::write(&output, b"old destination").unwrap();

        // The test deliberately models a separate writer that bypasses the desktop lease:
        // a valid new saved metadata title arrives during the real opened encoder, not a
        // fabricated file-open error. Our encoder's staged output must still be discarded.
        let marker = PathBuf::from(&dir).join("artwork.json");
        let mut different: serde_json::Value = serde_json::from_slice(&std::fs::read(&marker).unwrap()).unwrap();
        different["name"] = "New saved metadata".into(); // i18n: literal — fixture title
        let bytes = serde_json::to_vec(&different).unwrap();
        let written = bytes.clone();
        let changed = marker.clone();
        let open =
            OpenToExport(Default::default(), Some(Arc::new(move |_| std::fs::write(&changed, &written).unwrap())));
        let result = write_gallery_artworks(
            review.into_artworks().zip([ExportTarget::chosen(output.clone())]).collect(),
            Format::Png,
            100,
            &open,
            &root.join("fixture-locks"),
            || false,
            |_| {},
        );
        assert!(result.unwrap_err().contains(changed_gallery_share()));
        assert_eq!(std::fs::read(&output).unwrap(), b"old destination");
        assert_eq!(std::fs::read(&marker).unwrap(), bytes);
        assert!(
            !std::fs::read_dir(&root)
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with(".procraft-export-"))
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Actual Gallery PNG import/saved owner and offscreen native encoder, exercising the
    /// very same worker that the Share dialog dispatches. No fake exporter or timed sleeps.
    #[test]
    fn native_gallery_share_preserves_unrelated_part_and_cancels_after_first_artwork() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let root = folder("gallery-export-custody");
        let store = menrva_core::ArtworkStore::open(root.join("gallery").to_string_lossy().into_owned());
        let originals = root.join("originals");
        std::fs::create_dir(&originals).unwrap();
        let colors = [("Cat", [255u8, 0, 0, 255]), ("Dog", [0u8, 0, 255, 255])];
        let mut list = Vec::new();
        for (name, rgba) in colors {
            let file = originals.join(format!("{name}.png"));
            image::RgbaImage::from_pixel(32, 32, image::Rgba(rgba)).save(&file).unwrap();
            let (session, _) = open_artwork_files(vec![file]).expect("actual Gallery PNG import");
            assert!(session.prepare_offscreen(), "actual native offscreen device required");
            let folder = store.new_folder(None);
            session.save(folder.clone()).unwrap();
            drop(session);
            let artwork = store
                .list(None)
                .into_iter()
                .find_map(|entry| match entry {
                    menrva_core::GalleryEntry::Artwork { artwork } if artwork.dir == folder => Some(artwork),
                    _ => None,
                })
                .expect("real saved Gallery artwork");
            assert_eq!(artwork.name, name);
            list.push(artwork);
        }
        let inventory = |dir: &Path| {
            let mut files = std::collections::BTreeMap::new();
            for entry in std::fs::read_dir(dir).unwrap() {
                let entry = entry.unwrap();
                assert!(entry.file_type().unwrap().is_file(), "staging leaked: {:?}", entry.path());
                files.insert(entry.file_name(), std::fs::read(entry.path()).unwrap());
            }
            files
        };
        for cancel in [false, true] {
            let dir = root.join(if cancel { "cancel" } else { "success" });
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("Cat.png"), b"original final name").unwrap();
            std::fs::write(dir.join("Cat 2.png.part"), b"an unrelated application's partial file").unwrap();
            let before = inventory(&dir);
            let stopped = Arc::new(AtomicBool::new(false));
            let opened = Arc::new(AtomicUsize::new(0));
            let mut open = OpenToExport::default();
            // Fire on the real second CanvasSession after reset_export_progress, before encoding.
            let (flag, count) = (Arc::clone(&stopped), Arc::clone(&opened));
            open.1 = Some(Arc::new(move |opened| {
                if count.fetch_add(1, Ordering::SeqCst) == 1 && cancel {
                    flag.store(true, Ordering::SeqCst);
                    opened.cancel();
                }
            }));
            let mut completed = 0;
            let reviewed = crate::gallery::ReviewedShare::capture(list.clone()).unwrap();
            let targets = reviewed.into_artworks().zip(gallery_share_targets(&list, &dir, "png")).collect();
            let result = write_gallery_artworks(
                targets,
                Format::Png,
                100,
                &open,
                &root.join("fixture-locks"),
                || stopped.load(Ordering::SeqCst),
                |n| completed = n,
            );
            assert_eq!(opened.load(Ordering::SeqCst), 2);
            let after = inventory(&dir);
            if cancel {
                assert_eq!(result, Ok(false));
                assert_eq!(completed, 1, "first encoded, second cancelled in its real writer");
                assert_eq!(after, before);
            } else {
                assert_eq!(result, Ok(true));
                assert_eq!(completed, 2);
                assert_eq!(after.len(), before.len() + 2);
                for (name, data) in before {
                    assert_eq!(after.get(&name), Some(&data));
                }
                for (name, rgba) in [("Cat 2.png", colors[0].1), ("Dog.png", colors[1].1)] {
                    let png = image::open(dir.join(name)).unwrap().to_rgba8();
                    assert_eq!(png.dimensions(), (32, 32));
                    assert!(png.pixels().all(|p| p.0 == rgba));
                }
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
