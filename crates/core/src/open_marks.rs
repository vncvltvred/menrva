//! Artworks being opened, noted in a file of the app's own until each shows. One whose opening
//! ended the app (it was stopped for memory, or crashed) is noted still when the app next starts,
//! so picking it again tells that rather than opening it at once into the same end: the gallery
//! stays usable, and the artwork can be opened anyway, shared or deleted from there.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// The file the marks are kept in, once the app has said where.
static FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Each durable row remains a legacy run/name pair. Count its live owners in
/// this process, and serialize reading, changing and publishing all rows.
/// A failed publication doesn't acquire an owner.
type MarkKey = (PathBuf, u32, String);
static LIVE: Mutex<BTreeMap<MarkKey, usize>> = Mutex::new(BTreeMap::new());

/// Where the app keeps the marks: a file of its own, outside the gallery. The log of a run before
/// this one that closed while it opened an artwork is kept apart from now on, to share (see
/// `app_log.rs`).
#[uniffi::export]
pub fn set_open_marks_file(path: String) {
    let file = PathBuf::from(path);
    *FILE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(file.clone());
    crate::app_log::keep_log_of_ended_runs(&ended_runs(&file));
}

/// The desktop app's: its log is its own (in the app's folder `dir`, with the names the tablet's
/// has), so the log of a run that closed while it opened an artwork is kept apart from here, as
/// [`set_open_marks_file`] keeps the tablet's. Once the marks' file is set.
pub fn keep_desktop_logs_of_ended_runs(dir: &Path) {
    if let Some(file) = file() {
        crate::app_log::keep_ended_in(dir, &ended_runs(&file));
    }
}

/// The runs whose openings the marks in `file` say closed the app: any but this one.
fn ended_runs(file: &Path) -> Vec<u32> {
    let this_run = std::process::id();
    read(file).into_iter().map(|(run, _)| run).filter(|&run| run != this_run).collect()
}

/// Whether the artwork in folder `dir` was being opened when the app last ended: its opening
/// began in a run of the app that has since ended, and it never showed.
#[uniffi::export]
pub fn opening_ended_app(dir: String) -> bool {
    file().is_some_and(|file| ended_in(&file, Path::new(&dir), std::process::id()))
}

/// The run (process) whose opening of the artwork in folder `dir` closed the app, if one did: for
/// the app to find how that run ended (Android keeps why each of the app's last runs ended).
#[uniffi::export]
pub fn opening_ended_run(dir: String) -> Option<u32> {
    let name = name_of(Path::new(&dir));
    let this_run = std::process::id();
    read(&file()?).into_iter().rev().find(|(run, n)| *n == name && *run != this_run).map(|(run, _)| run)
}

/// The title of what is asked before an artwork whose opening closed the app opens again.
#[uniffi::export]
pub fn opening_ended_app_title() -> String {
    crate::tr("Menrva closed while opening this artwork").to_owned()
}

/// What is asked, by how that run ended: the device short of memory (`low_memory`), when closing
/// other apps may help; else a crash, or not known, when it may close again and its log is wanted.
#[uniffi::export]
pub fn opening_ended_app_said(low_memory: bool) -> String {
    opening_ended_app_said_after(if low_memory { RunEnd::LowMemory } else { RunEnd::Unknown })
}

/// How a run of the app ended, as far as the platform tells.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunEnd {
    /// The system ended it short of memory (Android says so).
    LowMemory,
    /// It crashed (the desktop's log has the crash, or the app stopping itself on an error).
    Crashed,
    /// Nothing says how it ended.
    Unknown,
}

/// What is asked, by how that run ended (`end`): short of memory, closing other apps may help; a
/// crash, it may crash again; not known, it may close again. The log is asked for unless the
/// device ran short of memory.
#[uniffi::export]
pub fn opening_ended_app_said_after(end: RunEnd) -> String {
    match end {
        RunEnd::LowMemory => crate::tr("Your device ran low on memory. Closing other apps first may help."),
        RunEnd::Crashed => {
            crate::tr("It crashed. It may crash again if you open it now. Share the log so the problem can be found.")
        }
        RunEnd::Unknown => {
            crate::tr("It may close again if you open it now. Share the log so the problem can be found.")
        }
    }
    .to_owned()
}

/// Android's reasons for a run that the system ended short of memory, that crashed, and whose
/// native code crashed (`ApplicationExitInfo.REASON_LOW_MEMORY`, `REASON_CRASH` and
/// `REASON_CRASH_NATIVE`).
const ANDROID_LOW_MEMORY: i32 = 3;
const ANDROID_CRASH: i32 = 4;
const ANDROID_CRASH_NATIVE: i32 = 5;

/// How a run Android says ended for `reason` (its `ApplicationExitInfo` reason) ended: short of
/// memory; a crash, of its Kotlin or its native code; anything else (a signal, not responding, the
/// person stopping it...) not known.
#[uniffi::export]
pub fn android_run_end(reason: i32) -> RunEnd {
    match reason {
        ANDROID_LOW_MEMORY => RunEnd::LowMemory,
        ANDROID_CRASH | ANDROID_CRASH_NATIVE => RunEnd::Crashed,
        _ => RunEnd::Unknown,
    }
}

/// Whether a run Android says ended for `reason` (its `ApplicationExitInfo` reason) was ended for
/// want of memory; a crash, one not responding, a signal or anything else isn't.
#[uniffi::export]
pub fn android_run_ended_short_of_memory(reason: i32) -> bool {
    android_run_end(reason) == RunEnd::LowMemory
}

/// Whether the marks in `file` say artwork `dir`'s opening began in a run other than `run`.
fn ended_in(file: &Path, dir: &Path, run: u32) -> bool {
    let name = name_of(dir);
    read(file).iter().any(|(r, n)| *n == name && *r != run)
}

/// An artwork being opened: its mark goes when this is dropped (it showed, its opening failed
/// and was told, or it was let go), so only an opening the app ended in, or a panic, leaves one.
pub(crate) struct Mark {
    key: MarkKey,
}

impl Mark {
    /// The artwork in folder `dir` is being opened by this run of the app (nothing is noted until
    /// the app has said where). Only an editable retry may supersede an earlier failed opening;
    /// read-only export, preview and plugin sessions skip undo history.
    pub(crate) fn new(dir: &Path, editable: bool) -> Option<Mark> {
        Mark::in_file(file()?, dir, std::process::id(), editable)
    }

    /// Notes in `file` that run `run` is opening the artwork in folder `dir`.
    fn in_file(file: PathBuf, dir: &Path, run: u32, editable: bool) -> Option<Mark> {
        let name = name_of(dir);
        if name.is_empty() {
            return None;
        }
        let key = (file, run, name);
        let mut live = LIVE.lock().unwrap_or_else(PoisonError::into_inner);
        let mut marks = read_to_edit(&key.0)?;
        if editable {
            // An explicit retry supersedes earlier ended marks of this artwork,
            // including a caught panic or a failed retirement in this run.
            // Keep every currently live opening: a second opening must not
            // erase the first one's protection or vice versa.
            let mut remaining = live.get(&key).copied().unwrap_or(0);
            marks.retain(|(r, n)| {
                if *n != key.2 {
                    true
                } else if *r == run && remaining != 0 {
                    remaining -= 1;
                    true
                } else {
                    false
                }
            });
        }
        marks.push((run, key.2.clone()));
        if !write(&key.0, &marks) {
            return None;
        }
        *live.entry(key.clone()).or_default() += 1;
        Some(Mark { key })
    }
}

impl Drop for Mark {
    fn drop(&mut self) {
        let mut live = LIVE.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(count) = live.get_mut(&self.key) else { return };
        *count -= 1;
        if *count == 0 {
            live.remove(&self.key);
        }
        // A panic leaves its durable row but no live owner. The next
        // explicit retry may supersede it; a read-only operation may not.
        if std::thread::panicking() {
            return;
        }
        let Some(mut marks) = read_to_edit(&self.key.0) else { return };
        if let Some(at) = marks.iter().rposition(|(run, name)| *run == self.key.1 && *name == self.key.2) {
            marks.remove(at);
            write(&self.key.0, &marks);
        }
    }
}

fn file() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(own) = TEST_FILE.with(|f| f.borrow().clone()) {
        return Some(own);
    }
    FILE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

#[cfg(test)]
thread_local! {
    /// A test's own marks file, on its thread only (tests run side by side).
    static TEST_FILE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Keeps the marks in `file` for what this thread opens (none: as the app says).
#[cfg(test)]
pub(crate) fn use_file_on_this_thread(file: Option<PathBuf>) {
    TEST_FILE.with(|f| *f.borrow_mut() = file);
}

/// An artwork's folder's name: unique in the gallery, and kept as it moves into or out of a stack.
fn name_of(dir: &Path) -> String {
    dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The marks: the run of the app (its process) that began each opening, and the artwork's folder.
/// A line that doesn't read is left out.
fn read(file: &Path) -> Vec<(u32, String)> {
    loaded(file).unwrap_or_default()
}

/// Refuse a change when the old notes could not be read at all. An ordinary
/// absent file starts empty; the existing lenient legacy line parser remains.
fn read_to_edit(file: &Path) -> Option<Vec<(u32, String)>> {
    match loaded(file) {
        Ok(marks) => Some(marks),
        Err(e) => {
            log::warn!("leaving unreadable opening marks unchanged: {e}");
            None
        }
    }
}

fn loaded(file: &Path) -> std::io::Result<Vec<(u32, String)>> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    Ok(text
        .lines()
        .filter_map(|line| {
            let (run, name) = line.split_once(' ')?;
            let name = name.trim();
            (!name.is_empty()).then_some((run.parse().ok()?, name.to_owned()))
        })
        .collect())
}

/// Writes the marks whole (a failure only logged: the marks only help).
/// Returns true only when publication succeeded.
fn write(file: &Path, marks: &[(u32, String)]) -> bool {
    let text: String = marks.iter().map(|(run, name)| format!("{run} {name}\n")).collect();
    let written = crate::project::write_atomically(file, |p| {
        crate::storage::write(p, &text)
            .map_err(|e| crate::project::file_error(crate::message!("noting the artwork being opened"), e))
    });
    if let Err(e) = written {
        log::warn!("{e}");
        return false;
    }
    true
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// How a session being built on this thread ends, for the tests of an opening that ends the
    /// app: by a panic, or by aborting the process (as a stack overflow does).
    #[derive(Clone, Copy)]
    enum Ending {
        Panic,
        Abort,
    }

    thread_local! {
        static BUILDING_ENDS: std::cell::Cell<Option<Ending>> = const { std::cell::Cell::new(None) };
    }

    /// Called as a session is built: ends it as this thread's test asked.
    pub(crate) fn while_building() {
        match BUILDING_ENDS.with(std::cell::Cell::get) {
            Some(Ending::Panic) => panic!("the session ends as it is built"),
            Some(Ending::Abort) => std::process::abort(),
            None => {}
        }
    }

    /// What [`opening_ends_the_process`] is told: "<marks file>|<artwork folder>".
    const ENDING_PROBE: &str = "PROCRAFT_OPENING_ENDS";

    /// Opens an artwork whose session ends the process as it is built, as [`ENDING_PROBE`] says,
    /// in a process of its own (run by the test below). Nothing without it.
    #[test]
    #[ignore = "run by a_crash_while_the_session_is_built_leaves_the_artwork_noted, in a process of its own"]
    fn opening_ends_the_process() {
        let Ok(asked) = std::env::var(ENDING_PROBE) else { return };
        let Some((marks, dir)) = asked.split_once('|') else { return };
        use_file_on_this_thread(Some(PathBuf::from(marks)));
        BUILDING_ENDS.with(|e| e.set(Some(Ending::Abort)));
        let _ = crate::CanvasSession::open(dir.to_owned());
    }

    /// The mark is written before the session is built: an opening that ends the app there (a
    /// stack overflow, an abort, a panic) leaves it, and the artwork is asked about when next
    /// picked.
    #[test]
    fn a_crash_while_the_session_is_built_leaves_the_artwork_noted() {
        let root = std::env::temp_dir().join(format!("procraft-open-building-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let marks = root.join("opening.txt");
        use_file_on_this_thread(Some(marks.clone()));
        let dir = root.join("Artwork");
        let path = dir.to_string_lossy().into_owned();
        let picture = crate::ThumbnailImage { width: 8, height: 6, rgba: vec![200; 8 * 6 * 4] };
        crate::CanvasSession::from_image(picture, "Art".to_owned()).save(path.clone()).unwrap();
        // a panic as the session is built: noted still, by this run
        BUILDING_ENDS.with(|e| e.set(Some(Ending::Panic)));
        let opened = std::panic::catch_unwind(|| crate::CanvasSession::open(path.clone()));
        BUILDING_ENDS.with(|e| e.set(None));
        assert!(opened.is_err());
        let this_run = std::process::id();
        assert_eq!(read(&marks), [(this_run, "Artwork".to_owned())], "a panic as it was built left no mark");
        assert!(!opening_ended_app(path.clone()), "told while this run goes on");
        assert!(ended_in(&marks, &dir, this_run + 1), "not told to the next run");
        std::fs::write(&marks, "").unwrap();
        // the process aborted as the session is built (a run of its own): noted, and told now
        let ended = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "open_marks::tests::opening_ends_the_process", "--test-threads=1", "-q"])
            .env(ENDING_PROBE, format!("{}|{path}", marks.display()))
            .output()
            .unwrap();
        assert!(!ended.status.success(), "the probe didn't end: {}", String::from_utf8_lossy(&ended.stdout));
        let noted = read(&marks);
        println!("noted after the probe's abort: {noted:?}");
        assert!(
            noted.iter().any(|(run, name)| *run != this_run && name == "Artwork"),
            "an abort as it was built left no mark"
        );
        assert!(opening_ended_app(path.clone()));
        // opened anyway: it opens, its mark this run's until it is let go
        let s = crate::CanvasSession::open(path.clone()).unwrap();
        assert!(!opening_ended_app(path.clone()));
        drop(s);
        assert!(read(&marks).is_empty());
        use_file_on_this_thread(None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_opening_the_app_ended_in_is_told_when_it_starts_again_and_one_that_showed_is_not() {
        let root = std::env::temp_dir().join(format!("procraft-open-marks-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("opening.txt");
        let (a, b) = (root.join("ArtworkA"), root.join("ArtworkB"));
        let (this_run, next_run) = (7, 8);
        // being opened by this run: not told while it runs
        let mark = Mark::in_file(file.clone(), &a, this_run, true).unwrap();
        assert!(!ended_in(&file, &a, this_run));
        // the app ended while it opened (no drop): told to the next run, of that artwork only
        std::mem::forget(mark);
        assert!(ended_in(&file, &a, next_run));
        assert!(!ended_in(&file, &b, next_run));
        // opened again anyway, by the next run: its own mark, gone once it shows
        let mark = Mark::in_file(file.clone(), &a, next_run, true).unwrap();
        assert!(!ended_in(&file, &a, next_run));
        drop(mark);
        assert!(!ended_in(&file, &a, next_run));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "");
        // lines that don't read are left out
        std::fs::write(&file, "x ArtworkB\n2\n3 ArtworkB\n").unwrap();
        assert_eq!(read(&file), [(3, "ArtworkB".to_owned())]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn read_only_and_overlapping_editable_opens_keep_their_own_marks() {
        let root = std::env::temp_dir().join(format!("menrva-open-mark-owners-{}", crate::gallery::fresh_name()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("opening.txt");
        let dir = root.join("Artwork");
        let path = dir.to_string_lossy().into_owned();
        let picture = crate::ThumbnailImage { width: 8, height: 6, rgba: vec![200; 8 * 6 * 4] };
        crate::CanvasSession::from_image(picture, "Art".to_owned()).save(path.clone()).unwrap();
        let run = std::process::id();
        let ended = if run == 4242 { 4243 } else { 4242 };
        let row = |r| (r, "Artwork".to_owned());
        let older = if run == 4141 { 4142 } else { 4141 };
        std::fs::write(&file, format!("{older} Artwork\n{ended} Artwork\n")).unwrap();
        use_file_on_this_thread(Some(file.clone()));

        // This is the actual read-only constructor used by Share, previews
        // and plugins, not merely a mark helper. It has not read undo history.
        let preview = crate::CanvasSession::open_to_read(path.clone()).unwrap();
        assert_eq!(read(&file), [row(older), row(ended), row(run)]);
        assert_eq!(opening_ended_run(path.clone()), Some(ended));
        drop(preview);
        assert_eq!(read(&file), [row(older), row(ended)]);
        assert!(opening_ended_app(path.clone()));

        let first = crate::CanvasSession::open(path.clone()).unwrap();
        let second = crate::CanvasSession::open(path.clone()).unwrap();
        let preview = crate::CanvasSession::open_to_read(path.clone()).unwrap();
        assert_eq!(read(&file), [row(run), row(run), row(run)]);
        assert!(!opening_ended_app(path.clone()));
        drop(first);
        assert_eq!(read(&file), [row(run), row(run)]);
        drop(preview);
        assert_eq!(read(&file), [row(run)]);
        assert!(ended_in(&file, &dir, ended), "the latest overlapping open still has a mark");
        drop(second);
        assert!(read(&file).is_empty());

        use_file_on_this_thread(None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn parallel_open_mark_updates_do_not_lose_unrelated_or_live_rows() {
        use std::sync::Barrier;
        const WORKERS: usize = 8;
        let root = std::env::temp_dir().join(format!("menrva-open-mark-parallel-{}", crate::gallery::fresh_name()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("opening.txt");
        let run = std::process::id();
        let ended = if run == 4242 { 4243 } else { 4242 };
        std::fs::write(&file, format!("{ended} Other\n")).unwrap();
        let begun = Barrier::new(WORKERS + 1);
        let release = Barrier::new(WORKERS + 1);
        let rows = std::thread::scope(|scope| {
            for i in 0..WORKERS {
                let (file, dir) = (file.clone(), root.join(format!("Artwork{}", i % 2)));
                let (begun, release) = (&begun, &release);
                scope.spawn(move || {
                    let mark = Mark::in_file(file, &dir, run, true);
                    begun.wait();
                    release.wait();
                    drop(mark);
                });
            }
            begun.wait();
            let rows = read(&file);
            release.wait();
            rows
        });
        assert_eq!(rows.len(), WORKERS + 1);
        for i in 0..2 {
            let name = format!("Artwork{i}");
            assert_eq!(rows.iter().filter(|(r, n)| *r == run && *n == name).count(), WORKERS / 2);
        }
        assert_eq!(read(&file), [(ended, "Other".to_owned())]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unreadable_or_refused_open_mark_updates_never_retire_another_open() {
        let _one = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let root = std::env::temp_dir().join(format!("menrva-open-mark-refused-{}", crate::gallery::fresh_name()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("opening.txt");
        let dir = root.join("Artwork");
        let run = std::process::id();
        let live = Mark::in_file(file.clone(), &dir, run, true).unwrap();
        let previous = std::fs::read(&file).unwrap();
        let disk = crate::storage::FullDisk::at(&root, 0);
        assert!(Mark::in_file(file.clone(), &dir, run, true).is_none());
        assert!(disk.refused() > 0);
        assert_eq!(std::fs::read(&file).unwrap(), previous);
        drop(disk);

        // A read error isn't an empty list. Neither a refused admission nor
        // the already-live Mark's retirement can overwrite unknown bytes.
        let unreadable = [0xff, 0xfe, 0xff];
        std::fs::write(&file, unreadable).unwrap();
        assert!(Mark::in_file(file.clone(), &dir, run, true).is_none());
        drop(live);
        assert_eq!(std::fs::read(&file).unwrap(), unreadable);
        std::fs::write(&file, previous).unwrap();
        let retry = Mark::in_file(file.clone(), &dir, run, true).unwrap();
        assert_eq!(read(&file), [(run, "Artwork".to_owned())]);
        drop(retry);
        assert!(read(&file).is_empty());

        // A caught panic also releases its live owner, not its crash note.
        let crashed = std::panic::catch_unwind(|| {
            let _mark = Mark::in_file(file.clone(), &dir, run, true).unwrap();
            panic!("test panic during opening");
        });
        assert!(crashed.is_err());
        assert_eq!(read(&file), [(run, "Artwork".to_owned())]);
        let preview = Mark::in_file(file.clone(), &dir, run, false).unwrap();
        drop(preview);
        assert_eq!(read(&file), [(run, "Artwork".to_owned())]);
        let retry = Mark::in_file(file.clone(), &dir, run, true).unwrap();
        assert_eq!(read(&file), [(run, "Artwork".to_owned())]);
        drop(retry);
        assert!(read(&file).is_empty());
        crate::storage::simulated::fresh();
        std::fs::remove_dir_all(root).unwrap();
    }

    /// What is asked about an artwork whose opening closed the app says how that run ended: short
    /// of memory, closing other apps may help; a crash, a run not responding, a signal or a reason
    /// not known, the log is asked for. The run is found by the artwork's mark, none for one that
    /// showed or for this run's own.
    #[test]
    fn what_is_asked_after_an_opening_closed_the_app_follows_how_it_ended() {
        let root = std::env::temp_dir().join(format!("procraft-open-ended-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("opening.txt");
        use_file_on_this_thread(Some(file.clone()));
        let (a, b) = (root.join("ArtworkA"), root.join("ArtworkB"));
        let path = |p: &Path| p.to_string_lossy().into_owned();
        std::fs::write(&file, format!("4242 ArtworkA\n{} ArtworkB\n", std::process::id())).unwrap();
        assert_eq!(opening_ended_run(path(&a)), Some(4242));
        assert_eq!(opening_ended_run(path(&b)), None, "this run's own opening");
        assert_eq!(opening_ended_run(path(&root.join("ArtworkC"))), None);
        use_file_on_this_thread(None);
        let _ = std::fs::remove_dir_all(&root);
        // Android's reasons: 3 low memory; 0 unknown, 1 exit itself, 2 signaled, 4 crash, 5 native
        // crash, 6 not responding, 9 excessive resource use, 10 user requested, 13 other
        let said = |reason: i32| opening_ended_app_said(android_run_ended_short_of_memory(reason));
        let memory = "Your device ran low on memory. Closing other apps first may help.";
        let crashed = "It may close again if you open it now. Share the log so the problem can be found.";
        assert_eq!(said(3), memory);
        for reason in [0, 1, 2, 4, 5, 6, 9, 10, 13] {
            assert_eq!(said(reason), crashed, "reason {reason}");
        }
        // nothing known of how it ended (before Android 11, the desktop, the iPad): the log is asked for
        assert_eq!(opening_ended_app_said(false), crashed);
        assert_eq!(opening_ended_app_title(), "Menrva closed while opening this artwork");
    }

    /// The desktop knows a crash from its log: said as one, apart from an end not known; Android's
    /// words stay as they were.
    #[test]
    fn a_run_known_to_have_crashed_is_told_as_a_crash() {
        let said = opening_ended_app_said_after;
        assert_eq!(said(RunEnd::LowMemory), opening_ended_app_said(true));
        assert_eq!(said(RunEnd::Unknown), opening_ended_app_said(false));
        assert_eq!(
            said(RunEnd::Crashed),
            "It crashed. It may crash again if you open it now. Share the log so the problem can be found."
        );
        assert_ne!(said(RunEnd::Crashed), said(RunEnd::Unknown));
    }

    /// Android's reason for how a run ended: short of memory (3), a crash of the app's Kotlin (4) or
    /// of its native code (5), anything else not known; the question says each so.
    #[test]
    fn android_s_reasons_tell_a_crash_a_memory_end_or_neither() {
        assert_eq!(android_run_end(3), RunEnd::LowMemory);
        assert_eq!(android_run_end(4), RunEnd::Crashed);
        assert_eq!(android_run_end(5), RunEnd::Crashed);
        // 0 unknown, 1 exit itself, 2 signaled, 6 not responding, 7 initialization failure, 8
        // permission change, 9 excessive resource use, 10 user requested, 11 user stopped, 12
        // dependency died, 13 other, 14 freezer, 15 package state change, 16 package updated
        for reason in [-1, 0, 1, 2, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 99] {
            assert_eq!(android_run_end(reason), RunEnd::Unknown, "reason {reason}");
        }
        // short of memory still as it was for its callers
        for reason in -1..20 {
            assert_eq!(android_run_ended_short_of_memory(reason), reason == 3, "reason {reason}");
        }
        // a crash asks with the crash's words, the log wanted
        assert_eq!(
            opening_ended_app_said_after(android_run_end(4)),
            "It crashed. It may crash again if you open it now. Share the log so the problem can be found."
        );
        assert_eq!(opening_ended_app_said_after(android_run_end(5)), opening_ended_app_said_after(RunEnd::Crashed));
        assert_eq!(opening_ended_app_said_after(android_run_end(3)), opening_ended_app_said(true));
        assert_eq!(opening_ended_app_said_after(android_run_end(6)), opening_ended_app_said(false));
    }
}
